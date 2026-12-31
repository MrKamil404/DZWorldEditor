//! Window layout modelled on the Unreal editor: menu and toolbar on top, modes on the left,
//! outliner and details on the right, content browser and log at the bottom.
use crate::road_draw::RoadDraw;
use crate::app::*;
use crate::details_search;
use crate::i18n::{t, tf};
use crate::icons;
use crate::keys::{Action, Hold};
use crate::theme::{self, row, section, tool_button};
use crate::viewport;
use dz_core::edit::SculptTool;
use dz_core::objects::{FLAG_ABSOLUTE, FLAG_UNDERGROUND};
use dz_core::world::{ModMode, ModShape};
use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText};

pub fn new_project_dialog(settings: &crate::settings::Settings) -> Dialog {
    let mut p = NewProject { name: "NewMap".into(), preset: 4, base: 60.0, folder: settings.projects_dir().display().to_string(), real: false, place: Default::default(), layers_preset: Default::default(), config_preset: Default::default() };
    p.name = p.free_name();
    Dialog::NewProject(p)
}

/// The worlds of the game on the work drive, looked for again when the drive changes or none
/// were found.
pub fn game_worlds(app: &App) -> Vec<dz_core::game_map::GameWorld> {
    static FOUND: std::sync::Mutex<Option<(std::path::PathBuf, Vec<dz_core::game_map::GameWorld>)>> = std::sync::Mutex::new(None);
    let drive = app.settings.tools.work_drive.clone();
    let mut found = FOUND.lock().unwrap();
    if found.as_ref().is_none_or(|(d, w)| *d != drive || w.is_empty()) {
        *found = Some((drive.clone(), dz_core::game_map::find(&drive)));
    }
    found.as_ref().map(|(_, w)| w.clone()).unwrap_or_default()
}

/// The mods of the DayZ Editor Loader among the mods of DayZ, looked for again every few seconds.
fn loader_mods(app: &App) -> dz_core::game_map::LoaderMods {
    static FOUND: std::sync::Mutex<Option<(std::path::PathBuf, std::time::Instant, dz_core::game_map::LoaderMods)>> = std::sync::Mutex::new(None);
    let dayz = app.settings.tools.dayz.clone();
    let mut found = FOUND.lock().unwrap();
    if found.as_ref().is_none_or(|(d, at, _)| *d != dayz || at.elapsed().as_secs() > 5) {
        *found = Some((dayz.clone(), std::time::Instant::now(), dz_core::game_map::LoaderMods::find(&dayz)));
    }
    found.as_ref().map(|(_, _, m)| m.clone()).unwrap_or_default()
}

/// The choice of how the server puts the objects of a project on a map of the game.
fn server_objects_choice(app: &mut App, ui: &mut egui::Ui) {
    use dz_core::game_map::ServerObjects;
    let Some(now) = app.doc.as_ref().and_then(|d| d.world.meta.game_map.as_ref()).map(|g| g.server) else { return };
    let mut pick = now;
    ui.radio_value(&mut pick, ServerObjects::ObjectSpawner, t("Object Spawner of the game")).on_hover_text(t("The game's own way: the objects are listed in a file of the mission named in cfggameplay.json. No mod is needed, but objects of the game cannot be hidden."));
    ui.radio_value(&mut pick, ServerObjects::DayzEditor, t("DayZ Editor Loader (.dze)")).on_hover_text(t("A DayZ Editor file in the EditorFiles folder of the mission, placed by the DayZ Editor Loader mod with the Dabs Framework. It can hide objects of the game; then players need both mods too."));
    if pick != now { app.set_server_objects(pick); }
    if pick == ServerObjects::DayzEditor {
        let now = app.doc.as_ref().and_then(|d| d.world.meta.game_map.as_ref()).is_some_and(|g| g.dze_binary);
        let mut binary = now;
        ui.checkbox(&mut binary, t("Binary, as the DayZ Editor saves")).on_hover_text(t("Half the size of JSON, and the DayZ Editor reads all of it. The DayZ Editor Loader reads both; JSON can be read and changed in a text editor."));
        if binary != now { app.set_dze_binary(binary); }
    }
    // How the objects are split into files.
    use dz_core::game_map::FileSplit;
    let Some((split, size)) = app.doc.as_ref().and_then(|d| d.world.meta.game_map.as_ref()).map(|g| (g.split, g.part_size)) else { return };
    ui.separator();
    ui.label(RichText::new(t("Files")).small().color(theme::pal().text_dim));
    let (mut pick, mut part) = (split, size);
    ui.radio_value(&mut pick, FileSplit::One, t("One file")).on_hover_text(t("All objects in one file, dzwe_objects."));
    ui.radio_value(&mut pick, FileSplit::Layers, t("A file for each layer")).on_hover_text(t("Each layer in a file of its own, named after it: dzwe_<layer>. A layer read from such a file keeps its name."));
    ui.horizontal(|ui| {
        ui.radio_value(&mut pick, FileSplit::Parts, t("Parts of")).on_hover_text(t("Files of at most this many objects each: dzwe_objects_01, dzwe_objects_02..."));
        ui.add_enabled(pick == FileSplit::Parts, egui::DragValue::new(&mut part).range(100..=100000).speed(50.0));
        ui.label(t("objects"));
    });
    if (pick, part) != (split, size) { app.set_server_split(pick, part); }
}

/// Keeps the counts of the objects in each layer up to date with the objects.
pub(crate) fn refresh_outliner_cache(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    let revision = doc.world.objects.revision;
    let layer_total = doc.world.object_layers.len();
    if app.outliner_cache.as_ref().is_none_or(|c| c.revision != revision || c.layers != layer_total) {
        app.outliner_cache = Some(OutlinerCache { revision, layers: layer_total, histogram: doc.world.objects.histogram(), layer_counts: doc.world.objects.layer_counts(layer_total) });
    }
}

/// Gathers the objects of the object layers opened in the outliner, by model name, again when
/// the objects changed.
fn refresh_layer_objects(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    let revision = doc.world.objects.revision;
    app.layer_objects.retain(|l, _| app.layer_open.contains(l));
    for &l in &app.layer_open {
        if app.layer_objects.get(&l).is_some_and(|(r, _)| *r == revision) {
            continue;
        }
        let objects = &doc.world.objects;
        let mut ids: Vec<(&str, u32)> = objects.iter().filter(|(_, o)| o.layer() == l).map(|(id, o)| {
            let path = objects.model_path(o);
            (path.rsplit('\\').next().unwrap_or(path), id)
        }).collect();
        ids.sort_unstable();
        app.layer_objects.insert(l, (revision, ids.into_iter().map(|(_, id)| id).collect()));
    }
}

/// What to do with an object listed under its layer in the outliner.
enum LayerObjectAction {
    Select(u32, bool),
    Fly(dz_core::goto::Spot),
    Hide(u32, bool),
    MoveTo(u32, u16),
    Delete(u32),
    Reveal(String),
}

/// A list inside the outliner: as tall as its rows, up to `max`. A scroll area inside another
/// takes only the room left down to the bottom of the panel, so a list opened near the bottom
/// showed three rows; this one keeps its height and the outliner scrolls instead.
fn outliner_list(id: impl std::hash::Hash, rows_height: f32, max: f32) -> egui::ScrollArea {
    egui::ScrollArea::vertical().id_salt(id).max_height(max).min_scrolled_height(rows_height.min(max)).auto_shrink([false, true])
}

/// The objects of an opened object layer, under it in the outliner: a list that draws only the
/// rows in sight, so a layer of the game with many thousands of objects stays quick.
fn layer_object_list(app: &App, ui: &mut egui::Ui, layer: u16, action: &mut Option<LayerObjectAction>) {
    let (Some(doc), Some((_, ids))) = (&app.doc, app.layer_objects.get(&layer)) else { return };
    let w = &doc.world;
    let Some(l) = w.object_layers.get(layer as usize) else { return };
    if ids.is_empty() {
        ui.weak(t("No objects"));
        return;
    }
    let editable = !l.game && w.layer_interactive(layer);
    // Layers a listed object can move to: the project's own, not this one.
    let targets: Vec<(u16, &str)> = w.object_layers.iter().enumerate().filter(|(i, t)| *i as u16 != layer && !t.deleted && !t.game).map(|(i, t)| (i as u16, t.name.as_str())).collect();
    const ROW_H: f32 = 22.0;
    let stride = ROW_H + ui.spacing().item_spacing.y;
    outliner_list(("layer_objects", layer), ids.len() as f32 * stride, stride * 16.0).show_rows(ui, ROW_H, ids.len(), |ui, rows| {
        for &id in &ids[rows] {
            let Some(o) = w.objects.get(id) else { continue };
            let path = w.objects.model_path(o);
            let name = path.rsplit('\\').next().unwrap_or(path);
            let lit = app.selection.contains(&id);
            let row = theme::list_row(ui, lit, icons::CUBE, theme::pal().kind_model, name, &format!("{:.0}, {:.0}", o.x, o.z))
                .on_hover_text(format!("{path}\n{}", t("Click: select. Double-click: move the camera here.")));
            let spot = dz_core::goto::Spot { x: o.x, z: o.z, radius: 20.0 };
            if row.double_clicked() {
                *action = Some(LayerObjectAction::Fly(spot));
            } else if row.clicked() {
                *action = Some(if editable { LayerObjectAction::Select(id, ui.input(|i| i.modifiers.shift)) } else { LayerObjectAction::Fly(spot) });
            }
            row.context_menu(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                ui.label(RichText::new(name).weak()).on_hover_text(path);
                if let Some(s) = crate::goto::menu(ui, Some(spot)) { *action = Some(LayerObjectAction::Fly(s)); }
                if editable && ui.button(t("Select")).clicked() { *action = Some(LayerObjectAction::Select(id, false)); ui.close_menu(); }
                if l.game {
                    let (icon, label) = if l.hidden { (icons::EYE, t("Show on the server again")) } else { (icons::EYE_SLASH, t("Hide on the server")) };
                    if ui.button(icons::with(icon, &label)).clicked() { *action = Some(LayerObjectAction::Hide(id, !l.hidden)); ui.close_menu(); }
                }
                if editable && !targets.is_empty() {
                    ui.menu_button(icons::with(icons::STACK, &t("Move to layer")), |ui| {
                        for (to, to_name) in &targets {
                            if ui.button(*to_name).clicked() { *action = Some(LayerObjectAction::MoveTo(id, *to)); ui.close_menu(); }
                        }
                    });
                }
                if ui.button(icons::with(icons::FOLDER_OPEN, &t("Show in asset browser"))).clicked() { *action = Some(LayerObjectAction::Reveal(path.to_string())); ui.close_menu(); }
                if editable {
                    ui.separator();
                    if ui.button(icons::with(icons::TRASH, &t("Delete"))).clicked() { *action = Some(LayerObjectAction::Delete(id)); ui.close_menu(); }
                }
            });
        }
    });
}

/// What Build gives the server: how many objects from which layers, and how many of the game's
/// are hidden.
fn server_objects_summary(app: &mut App, ui: &mut egui::Ui) {
    use dz_core::game_map::ServerObjects;
    refresh_outliner_cache(app);
    let (Some(doc), Some(cache)) = (&app.doc, &app.outliner_cache) else { return };
    let Some(game) = doc.world.meta.game_map.as_ref() else { return };
    let s = dz_core::game_map::server_summary(&doc.world, &cache.layer_counts);
    let dim = |ui: &mut egui::Ui, text: String| { ui.label(RichText::new(text).small().color(theme::pal().text_dim)); };
    ui.add_space(2.0);
    // The layers fold away under the line, closed at first: a map may have many.
    let id = ui.make_persistent_id("server_objects_layers");
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
        .show_header(ui, |ui| {
            ui.label(RichText::new(icons::with(icons::CLOUD_ARROW_UP, &tf("Build gives the server {0} objects from {1} layers", &[&s.placed.to_string(), &s.layers.len().to_string()]))).small())
                .on_hover_text(t("Every layer marked for export goes to the server, in one file. Turn Include in export off in the menu of a layer to keep it out."));
        })
        .body(|ui| {
            egui::ScrollArea::vertical().id_salt("server_objects_layers").max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
                for (layer, n) in &s.layers {
                    let name = doc.world.object_layers.get(*layer as usize).map(|l| l.name.as_str()).unwrap_or_default();
                    dim(ui, format!("{name}: {n}"));
                }
            });
        });
    let files = dz_core::game_map::file_count(&doc.world, s.layers.len(), s.placed);
    if files > 1 {
        dim(ui, tf("In {0} files", &[&files.to_string()]));
    }
    if s.hidden > 0 {
        match game.server {
            ServerObjects::DayzEditor => dim(ui, tf("{0} objects of the game hidden", &[&s.hidden.to_string()])),
            ServerObjects::ObjectSpawner => { ui.label(RichText::new(icons::with(icons::WARNING, &tf("{0} objects of the game are hidden here, but stay on the server: the Object Spawner cannot hide them.", &[&s.hidden.to_string()]))).small().color(theme::pal().warn)); }
        }
    }
}

/// How the server puts the objects on the map, in words, and whether the mods for it are there.
/// Returns true if anything needs the user's attention (a missing mod).
fn server_objects_status(app: &App, ui: &mut egui::Ui) -> bool {
    use dz_core::game_map::ServerObjects;
    let Some(server) = app.doc.as_ref().and_then(|d| d.world.meta.game_map.as_ref()).map(|g| g.server) else { return false };
    let dim = |ui: &mut egui::Ui, text: String| { ui.add(egui::Label::new(RichText::new(text).small().color(theme::pal().text_dim)).wrap()); };
    match server {
        ServerObjects::ObjectSpawner => {
            dim(ui, tf("The server places the objects with the Object Spawner of the game, from {0} listed in cfggameplay.json. Objects of the game cannot be hidden this way.", &[dz_core::game_map::SPAWNER_FILE]));
            false
        }
        ServerObjects::DayzEditor => {
            dim(ui, tf("The server places the objects and hides the objects of the game listed in {0}, with the DayZ Editor Loader mod. Write and play starts it with the mod.", &[dz_core::game_map::DZE_FILE]));
            let mods = loader_mods(app);
            let mut missing = false;
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (name, path) in [("DayZ Editor Loader", &mods.loader), ("Dabs Framework", &mods.framework)] {
                    if let Some(p) = path {
                        let mut job = egui::text::LayoutJob::default();
                        job.append(icons::CHECK_CIRCLE, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(12.0), color: theme::pal().ok, ..Default::default() });
                        job.append(name, 4.0, egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: theme::pal().text, ..Default::default() });
                        ui.label(job).on_hover_text(p.display().to_string());
                    } else {
                        missing = true;
                    }
                }
            });
            for (name, path) in [("DayZ Editor Loader", &mods.loader), ("Dabs Framework", &mods.framework)] {
                if path.is_none() {
                    ui.add(egui::Label::new(RichText::new(icons::with(icons::WARNING, &tf("{0}: not among the mods of DayZ. Subscribe to it on the Steam Workshop and start the DayZ launcher once.", &[name]))).small().color(theme::pal().warn)).wrap());
                }
            }
            missing
        }
    }
}

/// Server objects controls laid out with segmented controls and a summary card for the Build tab.
fn server_objects_section(app: &mut App, ui: &mut egui::Ui) {
    use dz_core::game_map::{FileSplit, ServerObjects};
    let Some((now, binary_now, split, size)) = app.doc.as_ref()
        .and_then(|d| d.world.meta.game_map.as_ref())
        .map(|g| (g.server, g.dze_binary, g.split, g.part_size))
    else { return };

    let mut pick = now;
    row(ui, &t("Format"), |ui| {
        theme::segmented(ui, &mut pick, &[
            (ServerObjects::ObjectSpawner, t("Object Spawner"), t("The game's own way: the objects are listed in a file of the mission named in cfggameplay.json. No mod is needed, but objects of the game cannot be hidden.")),
            (ServerObjects::DayzEditor, t("DayZ Editor (.dze)"), t("A DayZ Editor file in the EditorFiles folder of the mission, placed by the DayZ Editor Loader mod with the Dabs Framework. It can hide objects of the game; then players need both mods too.")),
        ]);
    });
    if pick != now { app.set_server_objects(pick); }

    if pick == ServerObjects::DayzEditor {
        let mut binary = binary_now;
        theme::check_row(ui, &mut binary, t("Binary, as the DayZ Editor saves"))
            .on_hover_text(t("Half the size of JSON, and the DayZ Editor reads all of it. The DayZ Editor Loader reads both; JSON can be read and changed in a text editor."));
        if binary != binary_now { app.set_dze_binary(binary); }
    }

    let (mut split_pick, mut part) = (split, size);
    row(ui, &t("Files"), |ui| {
        theme::segmented(ui, &mut split_pick, &[
            (FileSplit::One, t("One file"), t("All objects in one file, dzwe_objects.")),
            (FileSplit::Layers, t("Each layer"), t("Each layer in a file of its own, named after it: dzwe_<layer>. A layer read from such a file keeps its name.")),
            (FileSplit::Parts, t("Parts"), t("Files of at most this many objects each: dzwe_objects_01, dzwe_objects_02...")),
        ]);
    });
    if split_pick == FileSplit::Parts {
        row(ui, &t("Parts of"), |ui| {
            ui.add(egui::DragValue::new(&mut part).range(100..=100000).speed(50.0));
            ui.weak(t("objects"));
        });
    }
    if (split_pick, part) != (split, size) { app.set_server_split(split_pick, part); }

    ui.add_space(4.0);
    refresh_outliner_cache(app);
    let warn_hidden = app.doc.as_ref().zip(app.outliner_cache.as_ref()).is_some_and(|(doc, cache)| {
        let s = dz_core::game_map::server_summary(&doc.world, &cache.layer_counts);
        pick == ServerObjects::ObjectSpawner && s.hidden > 0
    });
    let warn_mods = pick == ServerObjects::DayzEditor && {
        let m = loader_mods(app);
        m.loader.is_none() || m.framework.is_none()
    };
    let stroke = if warn_hidden || warn_mods { theme::pal().warn.gamma_multiply(0.75) } else { theme::pal().border };
    theme::card(ui, stroke, |ui| {
        server_objects_status(app, ui);
        ui.add_space(2.0);
        server_objects_summary(app, ui);
    });
}

/// The items of "New project on a game map": one for each world of the game found.
pub fn game_world_items(app: &mut App, ui: &mut egui::Ui) {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let worlds = game_worlds(app);
    if worlds.is_empty() {
        ui.weak(t("No worlds of the game found on the work drive."));
        return;
    }
    ui.weak(t("Place objects for a server on a map of the game. Its ground and its own objects stay as they are."));
    for g in worlds {
        if ui.button(g.title()).on_hover_text(g.wrp.display().to_string()).clicked() {
            ui.close_menu();
            app.open_game_world(g);
        }
    }
}

/// The New project window set to make the map of a real place.
pub fn real_place_dialog(settings: &crate::settings::Settings) -> Dialog {
    let mut d = new_project_dialog(settings);
    if let Dialog::NewProject(p) = &mut d {
        p.real = true;
        p.name = "RealMap".into();
        p.name = p.free_name();
    }
    d
}

pub fn ui(app: &mut App, ctx: &egui::Context) {
    guard_close(app, ctx);
    app.reveal_asked(ctx);
    app.finish_grading_edit(ctx);
    app.finish_layer_colour_edit(ctx);
    crate::library_ui::handle_file_drop(app, ctx);
    crate::launcher::keep_window(app, ctx);
    if app.lib_dirty && !ctx.input(|i| i.pointer.any_down()) {
        app.lib_dirty = false;
        if let Err(e) = app.library.save(&crate::library_ui::library_path()) { app.error(format!("{e:#}")); }
    }
    if let Some((target_fs, wait)) = app.fullscreen_step {
        let ready = if target_fs {
            !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) || wait == 0
        } else {
            !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) || wait == 0
        };
        if ready {
            app.fullscreen_step = None;
            if target_fs {
                if app.fullscreen {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                }
            } else if !app.fullscreen && app.fullscreen_was_maximized {
                app.fullscreen_was_maximized = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        } else {
            app.fullscreen_step = Some((target_fs, wait.saturating_sub(1)));
            ctx.request_repaint();
        }
    }
    if app.fullscreen && (app.doc.is_none() || app.detached) {
        set_fullscreen(app, ctx, false);
    }
    if !ctx.wants_keyboard_input() {
        let (f11_plain, f11_shift, esc) = ctx.input(|i| (
            i.key_pressed(egui::Key::F11) && i.modifiers.is_none(),
            i.key_pressed(egui::Key::F11) && i.modifiers.shift_only(),
            i.key_pressed(egui::Key::Escape),
        ));
        if f11_plain && (app.fullscreen || (app.doc.is_some() && !app.detached)) {
            set_fullscreen(app, ctx, !app.fullscreen);
        } else if f11_shift && app.fullscreen {
            set_fullscreen_clean(app, !app.fullscreen_clean);
        } else if esc && app.fullscreen && app.fullscreen_clean && matches!(app.dialog, Dialog::None) && !ctx.memory(|m| m.any_popup_open()) {
            set_fullscreen_clean(app, false);
        }
    }
    if app.doc.is_none() {
        crate::launcher::show(app, ctx);
        dialogs(app, ctx);
        crate::commands::window(app, ctx);
        crate::team_ui::window(app, ctx);
        app.updater.window(ctx);
        crate::crash::window(app, ctx);
        saving_overlay(app, ctx);
        return;
    }
    if app.fullscreen && !app.detached {
        // Compute insets before drawing the viewport so view_header and minimap shift out of the way.
        app.fullscreen_insets = crate::layout::fullscreen_insets(app, ctx);
        // The view takes the whole screen; the panels slide in over it at the edges.
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::pal().card)).show(ctx, |ui| viewport::central(app, ui));
        edge_panels(app, ctx);
    } else {
        app.fullscreen_insets = [0.0; 4];
        menu_bar(app, ctx);
        toolbar(app, ctx);
        status_bar(app, ctx);
        crate::layout::docked(app, ctx);
    }
    if app.detached {
        detached_view(app, ctx);
    }
    dialogs(app, ctx);
    crate::mission_ui::window(app, ctx);
    crate::loot_proto_ui::window(app, ctx);
    crate::map_check::window(app, ctx);
    crate::goto::window(app, ctx);
    crate::find_ui::window(app, ctx);
    crate::library_ui::planner_ui::window(app, ctx);
    crate::commands::window(app, ctx);
    crate::team_ui::window(app, ctx);
    app.updater.window(ctx);
    crate::path_notices::show(app, ctx);
    crate::crash::window(app, ctx);
    saving_overlay(app, ctx);
    crate::asset_browser::drag_ghost(app, ctx);
}

/// Floating notice shown just before a synchronous project save or autosave writes to disk,
/// so the user knows a brief pause is normal saving rather than a hang.
fn saving_overlay(app: &App, ctx: &egui::Context) {
    let autosave = if let Some(p) = &app.pending_save {
        p.autosave
    } else if let Some(j) = &app.save_job {
        j.autosave
    } else {
        return;
    };
    let screen = ctx.screen_rect();
    let title = if autosave { t("Autosaving project...") } else { t("Saving project...") };
    let note = t("Writing project files, please wait...");
    let frame = egui::Frame::new()
        .fill(theme::pal().panel)
        .stroke(egui::Stroke::new(1.5_f32, theme::pal().accent))
        .inner_margin(egui::Margin::symmetric(16, 10))
        .corner_radius(6.0);
    egui::Area::new(egui::Id::new("saving_project_overlay"))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_TOP, vec2(0.0, (screen.top() + 44.0).max(44.0)))
        .interactable(false)
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).strong().color(theme::pal().text_bright));
                        ui.label(RichText::new(note).small().color(theme::pal().text_dim));
                    });
                });
            });
        });
    ctx.request_repaint();
}

/// Turns the full screen view on or off, for the window as well.
pub fn set_fullscreen(app: &mut App, ctx: &egui::Context, on: bool) {
    let on = on && app.doc.is_some() && !app.detached;
    app.fullscreen = on;
    app.edge_open = [false; 4];
    app.fullscreen_clean = false;
    app.fullscreen_clean_at = None;
    app.edge_timers = [(None, None); 4];
    app.fullscreen_insets = [0.0; 4];
    if on {
        let was_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        app.fullscreen_was_maximized = was_max;
        if was_max {
            // Un-maximise first: on Windows, entering borderless fullscreen directly from a
            // maximised borderless window leaves the client area clipped to the work area above
            // the taskbar (showing a black strip at the bottom).
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
            app.fullscreen_step = Some((true, 2));
            ctx.request_repaint();
        } else {
            app.fullscreen_step = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        }
    } else {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        if app.fullscreen_was_maximized {
            app.fullscreen_step = Some((false, 2));
            ctx.request_repaint();
        } else {
            app.fullscreen_step = None;
        }
    }
}

/// Turns clean view on or off while in full screen, hiding all interface overlays for an unobstructed 3D view.
pub fn set_fullscreen_clean(app: &mut App, on: bool) {
    if !app.fullscreen {
        return;
    }
    app.fullscreen_clean = on;
    app.fullscreen_clean_at = on.then(std::time::Instant::now);
    app.edge_timers = [(None, None); 4];
}

/// The full screen view's panels (see [`crate::layout::edge_panels`]), background task progress,
/// and the brief fading hint when clean view is enabled.
fn edge_panels(app: &mut App, ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    crate::layout::edge_panels(app, ctx);
    if app.fullscreen_clean {
        if let Some(at) = app.fullscreen_clean_at {
            let elapsed = at.elapsed().as_secs_f32();
            const TOTAL: f32 = 2.8;
            if elapsed < TOTAL {
                let alpha = if elapsed > TOTAL - 1.0 { (TOTAL - elapsed).clamp(0.0, 1.0) } else { 1.0 };
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("clean_view_hint")));
                let text = t("Clean view · Shift+F11 or Esc to show UI");
                let fg = Color32::from_white_alpha((220.0 * alpha) as u8);
                let bg = Color32::from_black_alpha((160.0 * alpha) as u8);
                let galley = p.layout_no_wrap(text, egui::FontId::proportional(12.0), fg);
                let pill = egui::Rect::from_center_size(pos2(screen.center().x, screen.top() + 20.0), galley.size() + vec2(20.0, 10.0));
                p.rect_filled(pill, 12.0, bg);
                p.galley(pill.center() - galley.size() * 0.5, galley, fg);
                ctx.request_repaint();
            } else {
                app.fullscreen_clean_at = None;
            }
        }
        return;
    }
    let frame = egui::Frame::new()
        .fill(theme::pal().panel)
        .stroke(egui::Stroke::new(1.0_f32, theme::pal().edge))
        .inner_margin(egui::Margin::same(6))
        .corner_radius(4.0);
    let bottom_clear = if app.fullscreen_insets[3] > 0.0 { app.fullscreen_insets[3] + 40.0 } else { 64.0 };
    // Work going on in the background, which the hidden status bar would show.
    if let Some(task) = &app.task {
        let (text, stopping, progress) = (task_text(task), task.job.cancelled(), task.job.progress());
        let mut cancel = false;
        let at = pos2(screen.center().x - 200.0, screen.bottom() - bottom_clear);
        egui::Area::new(egui::Id::new("fullscreen_task")).order(egui::Order::Middle).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(400.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add(egui::ProgressBar::new(progress).desired_width(300.0).text(text));
                    cancel = ui.add_enabled(!stopping, egui::Button::new(t("Cancel")).small()).on_hover_text(cancel_tip(app)).clicked();
                });
                waiting_generators(app, ui);
            });
        });
        if cancel { app.cancel_task(); }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    } else if let Some((progress, stage)) = crate::road_net_ui::building(app) {
        let at = pos2(screen.center().x - 200.0, screen.bottom() - bottom_clear);
        egui::Area::new(egui::Id::new("fullscreen_task")).order(egui::Order::Middle).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(400.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add(egui::ProgressBar::new(progress).desired_width(360.0).text(format!("{}: {stage}", t("Making the generated roads"))));
                });
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    } else if app.loader.pending() > 0 {
        let pending = app.loader.pending();
        let at = pos2(screen.center().x - 110.0, screen.bottom() - bottom_clear);
        egui::Area::new(egui::Id::new("fullscreen_task")).order(egui::Order::Middle).fixed_pos(at).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tf("Loading models: {0}", &[&pending.to_string()])).small().color(theme::pal().warn));
                });
            });
        });
    }
}

/// What stands in the main window while the view is in a window of its own.
pub(crate) fn detached_placeholder(app: &mut App, ui: &mut egui::Ui) {
    ui.centered_and_justified(|ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.4);
            ui.label(t("The view is in a window of its own."));
            if ui.button(t("Bring it back")).clicked() { app.detached = false; }
        });
    });
}

/// The view in a window of its own, sized and placed at will.
fn detached_view(app: &mut App, ctx: &egui::Context) {
    let id = egui::ViewportId::from_hash_of("dzwe_view");
    let builder = egui::ViewportBuilder::default().with_title(format!("DZ World Editor – {}", t("View"))).with_inner_size([1280.0, 800.0]).with_min_inner_size([320.0, 240.0]).with_icon(crate::icons::window_icon());
    ctx.show_viewport_immediate(id, builder, |ctx, _class| {
        if ctx.input(|i| i.viewport().close_requested()) {
            app.detached = false;
            return;
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::pal().card)).show(ctx, |ui| viewport::central(app, ui));
        app.handle_screenshots(ctx);
    });
}

/// What the viewports draw; shared by the View menu and the viewport toolbar.
pub fn visibility_toggles(app: &mut App, ui: &mut egui::Ui) {
    let keys = app.settings.keys.clone();
    ui.checkbox(&mut app.show_objects, t("Objects")).on_hover_text(keys.tip(Action::ToggleObjects));
    ui.checkbox(&mut app.show_grass, t("Grass")).on_hover_text(keys.tip(Action::ToggleGrass));
    ui.add_enabled(app.show_grass, egui::Checkbox::new(&mut app.grass_under_objects, t("Grass under objects")));
    ui.add_enabled(app.show_objects, egui::Checkbox::new(&mut app.show_proxies, t("Proxies in buildings"))).on_hover_text(t("Furniture and fittings that buildings place in their visual LOD, as the game shows them. Proxies of the geometry, fire, memory and roadway LODs are not drawn."));
    ui.checkbox(&mut app.show_shadows, t("Shadows"));
    ui.checkbox(&mut app.show_water, t("Water"));
    if app.settings.sea_source == crate::settings::PreviewSource::MapConfig {
        if let Some(d) = &app.doc {
            if !d.world.meta.config.has_ocean {
                ui.weak(t("Ocean is turned off in Map config (hasOcean = 0)."));
            }
        }
    }
    let outside_active = app.settings.terrain_look_source == crate::settings::PreviewSource::MapConfig;
    if ui.add_enabled(outside_active, egui::Checkbox::new(&mut app.settings.show_outside_terrain, t("Outside terrain")))
        .on_hover_text(t("Terrain beyond the edges of the map from File > Map config > Terrain look. Active when Camera > Terrain look uses Map config."))
        .changed()
    {
        app.settings.save();
    }
    ui.checkbox(&mut app.show_lines, t("Roads and lines")).on_hover_text(keys.tip(Action::ToggleShapes));
    ui.checkbox(&mut app.show_road_markers, t("Road terrain markers"))
        .on_hover_text(format!("{}\n{}", t("Circles at the terrain modifiers that level the ground under roads."), keys.tip(Action::ToggleShapes)));
    ui.checkbox(&mut app.show_modifier_markers, t("Terrain modifier markers"))
        .on_hover_text(format!("{}\n{}", t("Circles at the other terrain modifiers: under objects, of generators and stamps. A selected one always shows."), keys.tip(Action::ToggleShapes)));
    ui.checkbox(&mut app.show_shapes, t("Shapes")).on_hover_text(keys.tip(Action::ToggleShapes));
    if app.show_shapes || app.show_lines || app.show_road_markers || app.show_modifier_markers {
        shape_distance_row(app, ui);
    }
    ui.checkbox(&mut app.show_keypoints, t("Key points"));
    if ui.checkbox(&mut app.settings.minimap, t("Minimap")).changed() { app.settings.save(); }
    if ui.checkbox(&mut app.settings.show_fps, t("Frames per second")).changed() { app.settings.save(); }
    ui.checkbox(&mut app.show_contours, t("Contour lines"));
    if app.show_contours {
        row(ui, &t("Interval"), |ui| { ui.add(egui::DragValue::new(&mut app.contour_interval).speed(0.5).range(1.0..=200.0).suffix(" m")); });
    }
}

fn guard_close(app: &mut App, ctx: &egui::Context) {
    if !ctx.input(|i| i.viewport().close_requested()) {
        return;
    }
    if !app.close_confirmed && app.autoscript.is_none() {
        let prompt = if app.is_saving() {
            Some(t("A save or backup is still in progress. Close anyway?"))
        } else if app.is_busy() {
            Some(t("A background task is still running. Close anyway?"))
        } else {
            None
        };
        let close = |a: &mut App| {
            a.close_confirmed = true;
            a.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        };
        if let Some(text) = prompt {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            app.dialog = Dialog::Confirm { text, action: close };
            return;
        }
        if app.unsaved() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            app.leave_project(close);
            return;
        }
    }
    // Hide the window as soon as close is accepted so teardown never looks frozen.
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
}

/// True while the editor draws its own title bar: set so, and not in full screen.
pub(crate) fn own_title_bar(app: &App) -> bool {
    app.settings.own_title_bar && !app.fullscreen
}

/// The title bar of the start window: the name of the program and the buttons of the window.
/// With the title bar of Windows there is nothing to add to it.
pub(crate) fn start_title_bar(app: &mut App, ctx: &egui::Context) {
    if !own_title_bar(app) { return; }
    top_bar(app, ctx, |_, ui| {
        title_icon(ui);
        ui.label(RichText::new(format!("DZ World Editor {}", crate::updater::version())).color(theme::pal().text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), window_buttons);
    });
    // The window has no frame of its own and would melt into what is under it.
    if !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        let edge = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("window_edge")));
        edge.rect_stroke(ctx.screen_rect(), 0.0, egui::Stroke::new(1.0_f32, theme::pal().border), egui::StrokeKind::Inside);
    }
}

fn menu_bar(app: &mut App, ctx: &egui::Context) {
    top_bar(app, ctx, menu_contents);
}

/// The bar at the top of the window. As the editor's own title bar it also moves the window when
/// dragged, and a double click fills the screen.
fn top_bar(app: &mut App, ctx: &egui::Context, contents: impl FnOnce(&mut App, &mut egui::Ui)) {
    let own = own_title_bar(app);
    let panel = egui::TopBottomPanel::top("menu").frame(egui::Frame::new().fill(theme::pal().strip).inner_margin(egui::Margin::symmetric(6, if own { 0 } else { 3 })));
    let panel = if own { panel.exact_height(34.0) } else { panel };
    panel.show(ctx, |ui| {
        if own {
            // Under everything else of the bar, so the menus and buttons still take their clicks.
            let bar = ui.max_rect();
            let r = ui.interact(bar, egui::Id::new("title_drag"), egui::Sense::click_and_drag());
            if r.double_clicked() {
                let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            } else if r.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            ui.add_space(5.0);
        }
        // Everything of the bar in the middle of its height.
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| contents(app, ui));
    });
    if own { resize_edges(ctx); }
}

/// Without the Windows frame, the edges of the window are grabbed here to make it bigger.
fn resize_edges(ctx: &egui::Context) {
    use egui::viewport::ResizeDirection as D;
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) { return; }
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let r = ctx.screen_rect();
    const E: f32 = 5.0;
    let (l, rt, t, b) = (p.x - r.left() < E, r.right() - p.x < E, p.y - r.top() < E, r.bottom() - p.y < E);
    let dir = match (l, rt, t, b) {
        (true, _, true, _) => D::NorthWest,
        (_, true, true, _) => D::NorthEast,
        (true, _, _, true) => D::SouthWest,
        (_, true, _, true) => D::SouthEast,
        (true, ..) => D::West,
        (_, true, ..) => D::East,
        (_, _, true, _) => D::North,
        (.., true) => D::South,
        _ => return,
    };
    ctx.set_cursor_icon(match dir {
        D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
        D::NorthEast | D::SouthWest => egui::CursorIcon::ResizeNeSw,
        D::West | D::East => egui::CursorIcon::ResizeHorizontal,
        _ => egui::CursorIcon::ResizeVertical,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

/// The program's icon at the left of the title bar.
fn title_icon(ui: &mut egui::Ui) {
    let id = egui::Id::new("app_icon_texture");
    let tex = ui.ctx().data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)).unwrap_or_else(|| {
        let t = crate::icons::app_icon_png(48).and_then(|png| image::load_from_memory(png).ok()).map(|img| {
            let img = img.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            ui.ctx().load_texture("app_icon", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR)
        });
        ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    if let Some(tex) = tex {
        ui.add(egui::Image::new((tex.id(), vec2(18.0, 18.0))));
        ui.add_space(6.0);
    }
}

/// The buttons of the window at the right of the title bar, drawn as Windows draws them:
/// minimise, maximise or restore, and close, red under the pointer.
fn window_buttons(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    // As high as the row of the menus; the colour under the pointer fills the bar's height.
    let h = ui.available_height();
    let full = ui.clip_rect().y_range();
    let button = |ui: &mut egui::Ui, icon: &str, tip: String, close: bool| -> bool {
        let (rect, resp) = ui.allocate_exact_size(vec2(46.0, h), egui::Sense::click());
        let p = ui.painter();
        if resp.hovered() { p.rect_filled(egui::Rect::from_x_y_ranges(rect.x_range(), full), 0.0, if close { Color32::from_rgb(196, 43, 28) } else { theme::pal().hover }); }
        p.text(rect.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(14.0), if resp.hovered() && close { Color32::WHITE } else { theme::pal().text });
        resp.on_hover_text(tip).clicked()
    };
    ui.spacing_mut().item_spacing.x = 0.0;
    // Right to left: close first.
    if button(ui, icons::X, t("Close"), true) { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
    if button(ui, if max { icons::COPY_SIMPLE } else { icons::SQUARE }, if max { t("Restore") } else { t("Maximise") }, false) { ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max)); }
    if button(ui, icons::MINUS, t("Minimise"), false) { ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)); }
    ui.add_space(6.0);
}

pub(crate) fn menu_contents(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    let _ = ctx;
        egui::menu::bar(ui, |ui| {
            if own_title_bar(app) { title_icon(ui); }
            let has = app.doc.is_some();
            let keys = app.settings.keys.clone();
            ui.menu_button(t("File"), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); 
                if ui.add(egui::Button::new(icons::with(icons::FILE_PLUS, &t("New project..."))).shortcut_text(keys.text(Action::NewProject))).clicked() { app.dialog = new_project_dialog(&app.settings); ui.close_menu(); }
                if ui.button(icons::with(icons::GLOBE_HEMISPHERE_EAST, &t("New project from a real place..."))).clicked() { app.dialog = real_place_dialog(&app.settings); ui.close_menu(); }
                ui.menu_button(icons::with(icons::MAP_TRIFOLD, &t("New project on a game map")), |ui| game_world_items(app, ui));
                if ui.add(egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Open project..."))).shortcut_text(keys.text(Action::Open))).clicked() { ui.close_menu(); app.pick_and_open(); }
                ui.menu_button(icons::with(icons::CLOCK, &t("Recent projects")), |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let list = app.settings.recent.clone();
                    if list.is_empty() {
                        ui.weak(t("No recent projects"));
                    } else {
                        for d in list {
                            ui.horizontal(|ui| {
                                if ui.button(d.display().to_string()).clicked() {
                                    ui.close_menu();
                                    app.open_project(d.clone());
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button(icons::X).on_hover_text(t("Remove from recent projects")).clicked() {
                                        app.settings.forget_recent(&d);
                                    }
                                });
                            });
                        }
                        ui.separator();
                        if ui.button(icons::with(icons::TRASH, &t("Clear recent projects"))).clicked() {
                            app.settings.clear_recent();
                        }
                    }
                });
                ui.separator();
                if ui.add_enabled(has, egui::Button::new(icons::with(icons::FLOPPY_DISK, &t("Save"))).shortcut_text(keys.text(Action::Save))).clicked() { ui.close_menu(); app.request_save(None, false); }
                if ui.add_enabled(has, egui::Button::new(icons::with(icons::FLOPPY_DISK_BACK, &t("Save as..."))).shortcut_text(keys.text(Action::SaveAs))).clicked() { ui.close_menu(); app.save_as(); }
                let has_dir = app.doc.as_ref().is_some_and(|d| d.dir.is_some());
                if ui.add_enabled(has_dir, egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Open project folder")))).clicked() { ui.close_menu(); app.open_project_folder(); }
                if ui.add_enabled(has, egui::Button::new(icons::with(icons::X_SQUARE, &t("Close project")))).on_hover_text(t("Goes back to the start window with your projects.")).clicked() { ui.close_menu(); app.close_project(); }
                ui.separator();
                ui.menu_button(icons::with(icons::DOWNLOAD_SIMPLE, &t("Import")), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); 
                    if ui.button(t("Terrain Builder or built map folder...")).clicked() { ui.close_menu(); app.import_folder(); }
                    if ui.button(t("WRP world...")).clicked() { ui.close_menu(); app.import_wrp(); }
                    ui.separator();
                    ui.add_enabled_ui(has, |ui| {
                        for c in crate::commands::IMPORTS {
                            if ui.button(t(c.name)).clicked() { ui.close_menu(); (c.run)(app); }
                        }
                    });
                });
                ui.add_enabled_ui(has, |ui| {
                    ui.menu_button(icons::with(icons::EXPORT, &t("Export")), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); crate::exporting::menu(app, ui); });
                });
                ui.separator();
                if ui.button(icons::with(icons::SLIDERS_HORIZONTAL, &t("Project settings..."))).clicked() { app.dialog = Dialog::ProjectSettings; ui.close_menu(); }
                if ui.add_enabled(app.doc.is_some(), egui::Button::new(icons::with(icons::FILE_CODE, &t("Map config...")))).on_hover_text(t("The world config (CfgWorlds) of the map, written to config.cpp on export.")).clicked() { app.dialog = Dialog::MapConfig; ui.close_menu(); }
                if ui.button(icons::with(icons::SIGN_OUT, &t("Exit"))).clicked() { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
            });
            ui.menu_button(t("Edit"), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); 
                let (u, r) = crate::drawing::labels(app);
                if ui.add_enabled(u.is_some(), egui::Button::new(icons::with(icons::ARROW_COUNTER_CLOCKWISE, &format!("{} {}", t("Undo"), u.unwrap_or_default()))).shortcut_text(keys.text(Action::Undo))).clicked() { app.undo(); ui.close_menu(); }
                if ui.add_enabled(r.is_some(), egui::Button::new(icons::with(icons::ARROW_CLOCKWISE, &format!("{} {}", t("Redo"), r.unwrap_or_default()))).shortcut_text(keys.text(Action::Redo))).clicked() { app.redo(); ui.close_menu(); }
                ui.separator();
                if ui.add(egui::Button::new(icons::with(icons::COPY, &t("Duplicate"))).shortcut_text(keys.text(Action::Duplicate))).clicked() { app.duplicate_selection(); ui.close_menu(); }
                if ui.add_enabled(!app.selection.is_empty(), egui::Button::new(icons::with(icons::ARROW_DOWN, &t("Drop onto surface"))).shortcut_text(keys.text(Action::DropOnSurface))).clicked() { crate::viewport::drop_selection_on_surface(app); ui.close_menu(); }
                if ui.add(egui::Button::new(icons::with(icons::TRASH, &t("Delete"))).shortcut_text(keys.text(Action::Delete))).clicked() { app.delete_selection(); ui.close_menu(); }
                ui.separator();
                if ui.add_enabled(has, egui::Button::new(icons::with(icons::BINOCULARS, &t("Find objects..."))).shortcut_text(keys.text(Action::FindObjects))).on_hover_text(t("Select objects by model, layer, ground, size and more.")).clicked() { crate::find_ui::open(app, None); ui.close_menu(); }
                if ui.add_enabled(has, egui::Button::new(icons::with(icons::MAP_TRIFOLD, &t("Planner...")))).on_hover_text(t("Makes a whole map step by step: terrain, water, settlements, roads, buildings, fields and forests.")).clicked() { crate::library_ui::planner_ui::open(app); ui.close_menu(); }
                ui.separator();
                if ui.add(egui::Button::new(icons::with(icons::GEAR, &t("Settings..."))).shortcut_text(keys.text(Action::Settings))).clicked() { app.dialog = Dialog::Settings; ui.close_menu(); }
                if ui.add(egui::Button::new(icons::with(icons::KEYBOARD, &t("Keyboard shortcuts..."))).shortcut_text(keys.text(Action::Shortcuts))).clicked() { app.dialog = Dialog::Shortcuts; ui.close_menu(); }
            });
            ui.menu_button(t("View"), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                if ui.add_enabled(app.doc.is_some(), egui::Button::new(icons::with(icons::RULER, &t("Measure"))).selected(app.measure.active)).on_hover_text(t("Clicks on the map measure lengths, the climb along them and the area they close.")).clicked() {
                    app.measure = crate::app::Measure { active: !app.measure.active, points: Vec::new() };
                    ui.close_menu();
                }
                if ui.add_enabled(app.doc.is_some(), egui::Button::new(icons::with(icons::CROSSHAIR, &t("Go to..."))).shortcut_text(keys.text(Action::GoTo))).on_hover_text(t("Fly the camera to a key point, a position or a square of the game's map grid.")).clicked() {
                    crate::goto::open(app);
                    ui.close_menu();
                }
                saved_views_menu(app, ui);
                ui.separator();
                if ui.add_enabled(app.fullscreen || (app.doc.is_some() && !app.detached), egui::Button::new(icons::with(if app.fullscreen { icons::CORNERS_IN } else { icons::CORNERS_OUT }, &t("Full screen"))).shortcut_text("F11")).on_hover_text(t("The view takes the whole screen; use the edge handles or hover an edge for the panels.")).clicked() {
                    let on = !app.fullscreen;
                    set_fullscreen(app, ctx, on);
                    ui.close_menu();
                }
                if app.fullscreen {
                    if ui.add(egui::Button::new(icons::with(icons::EYE_SLASH, &t("Clean view"))).shortcut_text("Shift+F11").selected(app.fullscreen_clean)).on_hover_text(t("Hide all overlays, handles and panels for an unobstructed 3D view.")).clicked() {
                        set_fullscreen_clean(app, !app.fullscreen_clean);
                        ui.close_menu();
                    }
                    if ui.checkbox(&mut app.settings.layout.edge_hover, t("Open panels on edge hover")).on_hover_text(t("Slide panels open when resting the pointer on a screen edge in full screen.")).changed() {
                        app.settings.save();
                    }
                }
                if ui.add_enabled(app.doc.is_some(), egui::Button::new(icons::with(icons::ARROW_SQUARE_OUT, &if app.detached { t("Bring the view back") } else { t("View in a separate window") }))).clicked() {
                    app.detached = !app.detached;
                    ui.close_menu();
                }
                crate::layout::menu(app, ui);
                ui.separator();
                visibility_toggles(app, ui);
                ui.separator();
                if ui.add_enabled(!app.selection.is_empty(), egui::Button::new(icons::with(icons::EYE_SLASH, &t("Hide selected"))).shortcut_text(keys.text(Action::HideSelected))).clicked() { app.hide_selection(); ui.close_menu(); }
                if ui.add_enabled(!app.selection.is_empty() || !app.hidden_objects.is_empty(), egui::Button::new(icons::with(icons::EYE, &t("Isolate selection"))).shortcut_text(keys.text(Action::IsolateSelection))).clicked() { app.isolate_selection(); ui.close_menu(); }
                let hidden_n = app.hidden_objects.len();
                let show_label = if hidden_n > 0 { tf("Show hidden objects ({0})", &[&hidden_n.to_string()]) } else { t("Show hidden objects") };
                if ui.add_enabled(hidden_n > 0, egui::Button::new(icons::with(icons::EYE, &show_label)).shortcut_text(keys.text(Action::ShowHidden))).clicked() { app.show_hidden_objects(); ui.close_menu(); }
                ui.separator();
                ui.checkbox(&mut app.camera_under, t("Camera below the terrain")).on_hover_text(keys.tip(Action::CameraBelow));
                ui.separator();
                ui.checkbox(&mut app.show_land_grid, t("Land grid"));
                ui.checkbox(&mut app.show_tile_grid, t("Texture tiles"));
            });
            ui.menu_button(t("Build"), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); 
                ui.add_enabled_ui(has, |ui| {
                    // A world of the game is not built: the placed objects go into the server mission.
                    let game = app.doc.as_ref().is_some_and(|d| d.world.meta.game_map.is_some());
                    ui.add_enabled_ui(!game, |ui| {
                        if ui.button(t("Export files for the PBO")).clicked() { ui.close_menu(); app.export_map(false); }
                        if ui.button(t("Export with Terrain Builder sources")).clicked() { ui.close_menu(); app.export_map(true); }
                    });
                    let (build, play) = if game { (t("Write the server mission"), t("Write the mission and play")) } else { (t("Build PBO"), t("Build and play")) };
                    if ui.add(egui::Button::new(icons::with(icons::HAMMER, &build)).shortcut_text(keys.text(Action::Build))).clicked() { ui.close_menu(); app.build(false); }
                    if ui.add(egui::Button::new(icons::with(icons::PLAY, &play)).shortcut_text(keys.text(Action::Play))).clicked() { ui.close_menu(); app.build(true); }
                    if ui.add(egui::Button::new(icons::with(icons::PERSON_SIMPLE_WALK, &t("Quick preview"))).shortcut_text(keys.text(Action::WalkQuickPreview))).on_hover_text(t("Walk on the map in the editor, starting at Player start.")).clicked() { ui.close_menu(); app.start_walk_at_player_start(); }
                    if game {
                        ui.menu_button(icons::with(icons::CUBE, &t("Server objects")), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); server_objects_choice(app, ui); });
                    }
                    ui.separator();
                    ui.add_enabled_ui(!game, |ui| {
                        if ui.button(icons::with(icons::LIST_CHECKS, &t("Check the map"))).clicked() { ui.close_menu(); crate::map_check::run(app, None); }
                        if ui.button(t("Generate navmesh...")).clicked() { ui.close_menu(); app.generate_navmesh(); }
                    });
                });
            });
            crate::team_ui::menu(app, ui);
            ui.menu_button(t("Language"), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); 
                let cur = crate::i18n::current();
                for (code, name) in crate::i18n::languages() {
                    if ui.selectable_label(cur == code, name).clicked() { app.sync_language(&code); ui.close_menu(); }
                }
                ui.separator();
                if ui.button(t("Open language folder")).clicked() {
                    let dir = crate::settings::data_dir().join("lang");
                    let _ = std::fs::create_dir_all(&dir);
                    app.open_folder(&dir);
                    ui.close_menu();
                }
            });
            ui.menu_button(t("Help"), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); 
                if ui.add(egui::Button::new(icons::with(icons::KEYBOARD, &t("Keyboard shortcuts..."))).shortcut_text(keys.text(Action::Shortcuts))).clicked() { app.dialog = Dialog::Shortcuts; ui.close_menu(); }
                if ui.add(egui::Button::new(icons::with(icons::TERMINAL_WINDOW, &t("All commands..."))).shortcut_text(keys.text(Action::Commands))).on_hover_text(t("Type to find any command, place or model on the map.")).clicked() { crate::commands::open(app, ""); ui.close_menu(); }
                if ui.button(icons::with(icons::INFO, &t("About"))).clicked() { app.dialog = Dialog::About; ui.close_menu(); }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if own_title_bar(app) { window_buttons(ui); }
                if app.fullscreen {
                    if ui.add(egui::Button::new(RichText::new(icons::CORNERS_IN).color(theme::pal().text_bright)).small()).on_hover_text(t("Exit full screen (F11)")).clicked() {
                        set_fullscreen(app, ctx, false);
                    }
                    let pinned = app.settings.layout.pinned[0];
                    let pin_icon = if pinned { icons::PUSH_PIN } else { icons::PUSH_PIN_SLASH };
                    let pin_tip = if pinned { t("Pinned: stays on screen. Click to let it slide away again.") } else { t("Pin: keep this panel on screen.") };
                    if ui.add(egui::Button::new(RichText::new(pin_icon).color(if pinned { theme::pal().accent } else { theme::pal().text_dim })).small().frame(pinned)).on_hover_text(pin_tip).clicked() {
                        app.settings.layout.pinned[0] = !pinned;
                        app.settings.save();
                    }
                    if ui.add(egui::Button::new(RichText::new(icons::EYE_SLASH).color(theme::pal().text_dim)).small().frame(false)).on_hover_text(t("Clean view (Shift+F11): hides all overlays, handles and panels.")).clicked() {
                        set_fullscreen_clean(app, true);
                    }
                    let hover = app.settings.layout.edge_hover;
                    let hover_tip = if hover { t("Edge hover on: resting at a screen edge opens its panel. Click to use edge handles only.") } else { t("Edge hover off: click edge handles to open panels. Click to re-enable edge hover.") };
                    if ui.add(egui::Button::new(RichText::new(icons::CURSOR_CLICK).color(if hover { theme::pal().accent } else { theme::pal().text_dim })).small().frame(hover)).on_hover_text(hover_tip).clicked() {
                        app.settings.layout.edge_hover = !hover;
                        app.settings.save();
                    }
                    ui.add_space(4.0);
                }
                app.updater.bar(ui);
                ui.add_space(6.0);
                coffee_button(ui);
            });
        });
    // The name of the project in the middle of the bar, with a dot while it has unsaved changes.
    if let Some(d) = &app.doc {
        let bar = ui.min_rect();
        let mut job = egui::text::LayoutJob::default();
        job.append(&d.world.meta.name, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: theme::pal().text_dim, ..Default::default() });
        if d.history.dirty() { job.append("\u{25cf}", 6.0, egui::TextFormat { font_id: egui::FontId::proportional(10.0), color: theme::pal().focus, valign: egui::Align::Center, ..Default::default() }); }
        let galley = ui.painter().layout_job(job);
        let at = pos2(bar.center().x - galley.size().x * 0.5, bar.center().y - galley.size().y * 0.5);
        // Only where the menus and the buttons at the right leave room for it.
        if ui.ctx().screen_rect().width() > 1100.0 { ui.painter().galley(at, galley, theme::pal().text_dim); }
    }
}

/// Where the project lives, and where it can be supported.
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// The original project and its licence terms, shown in the About window. Kept as written here,
/// not taken from `Cargo.toml`, because the NOTICE file asks changed versions to keep them.
pub const ORIGINAL_REPOSITORY: &str = "https://github.com/MrKamil404/DZWorldEditor";
const NOTICE_URL: &str = "https://github.com/MrKamil404/DZWorldEditor/blob/main/NOTICE";
pub const BUY_ME_A_COFFEE: &str = "https://buymeacoffee.com/mrkamil404";

/// A small button that opens the Buy Me a Coffee page.
pub(crate) fn coffee_button(ui: &mut egui::Ui) {
    // Yellow text on the dark bar: easy to find, but not louder than the tools.
    let text = egui::RichText::new(icons::with(icons::COFFEE, &t("Buy me a coffee"))).color(egui::Color32::from_rgb(240, 200, 70));
    let b = egui::Button::new(text).fill(egui::Color32::from_rgb(43, 36, 16)).stroke(egui::Stroke::NONE).small();
    if ui.add(b).on_hover_text(BUY_ME_A_COFFEE).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(BUY_ME_A_COFFEE));
    }
}

/// A flat icon button for the plates of the toolbar: no frame until the pointer is over it,
/// blue-tinted while on.
fn flat_tool(ui: &mut egui::Ui, active: bool, icon: &str, label: Option<&str>, tip: String) -> egui::Response {
    let text = match label { Some(l) => format!("{icon}  {l}"), None => icon.to_string() };
    let enabled = ui.is_enabled();
    let galley = ui.painter().layout_no_wrap(text, egui::FontId::proportional(if label.is_some() { 13.5 } else { 16.0 }), Color32::WHITE);
    let (rect, resp) = ui.allocate_exact_size(vec2((galley.size().x + 14.0).max(30.0), 30.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let fill = if active { theme::pal().toggle_on } else if resp.hovered() && enabled { theme::pal().hover } else { Color32::TRANSPARENT };
        p.rect_filled(rect, 4.0, fill);
        let color = if !enabled { theme::pal().disabled } else if active { theme::pal().toggle_on_text } else if resp.hovered() { theme::pal().text_bright } else { theme::pal().text };
        p.galley_with_override_text_color(rect.center() - galley.size() * 0.5, galley, color);
    }
    resp.on_hover_text(tip)
}

/// A mode of the mode switcher: the icon over its name, or the icon alone when room is short.
fn mode_button(ui: &mut egui::Ui, active: bool, icon: &str, name: Option<&str>, tip: String) -> egui::Response {
    let icon_font = egui::FontId::proportional(16.0);
    let name_font = egui::FontId::proportional(10.5);
    let width = (name.map(|n| ui.fonts(|f| f.layout_no_wrap(n.to_string(), name_font.clone(), Color32::WHITE).size().x)).unwrap_or(0.0).max(22.0) + 20.0).max(if name.is_some() { 52.0 } else { 32.0 });
    let (rect, resp) = ui.allocate_exact_size(vec2(width, theme::TOOL_H), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let fill = if active { theme::pal().accent } else if resp.hovered() { theme::pal().hover } else { Color32::TRANSPARENT };
        p.rect_filled(rect, 4.0, fill);
        let color = if active { theme::pal().on_accent } else if resp.hovered() { theme::pal().text_bright } else { theme::pal().label };
        match name {
            Some(n) => {
                p.text(pos2(rect.center().x, rect.top() + 11.0), egui::Align2::CENTER_CENTER, icon, icon_font, color);
                p.text(pos2(rect.center().x, rect.bottom() - 8.0), egui::Align2::CENTER_CENTER, n, name_font, color);
            }
            None => { p.text(rect.center(), egui::Align2::CENTER_CENTER, icon, icon_font, color); }
        }
    }
    resp.on_hover_text(tip)
}

/// The modes with their icons and keys.
pub const MODES: [(Mode, &str, &str, Action); 10] = [
    (Mode::Select, icons::CURSOR, "Select", Action::ModeSelect),
    (Mode::Landscape, icons::MOUNTAINS, "Sculpt", Action::ModeSculpt),
    (Mode::Paint, icons::PAINT_BRUSH, "Paint", Action::ModePaint),
    (Mode::Place, icons::CUBE, "Place", Action::ModePlace),
    (Mode::Forest, icons::TREE_EVERGREEN, "Forest", Action::ModeForest),
    (Mode::Lines, icons::ROAD_HORIZON, "Roads", Action::ModeRoads),
    (Mode::Shapes, icons::POLYGON, "Shapes", Action::ModeShapes),
    (Mode::KeyPoints, icons::MAP_PIN, "Key points", Action::ModeKeyPoints),
    (Mode::Satellite, icons::GLOBE_HEMISPHERE_WEST, "Satellite", Action::ModeSatellite),
    (Mode::Mission, icons::FLAG_BANNER, "Mission", Action::ModeMission),
];

fn toolbar(app: &mut App, ctx: &egui::Context) {
    egui::TopBottomPanel::top("toolbar").frame(egui::Frame::new().fill(theme::pal().panel).inner_margin(egui::Margin::symmetric(8, 5)).stroke(egui::Stroke::new(1.0_f32, theme::pal().gap))).show(ctx, |ui| toolbar_contents(app, ui));
}

/// The toolbar, in groups as in Unreal: the file, the modes, the gizmo, snapping, the view,
/// and building at the right.
pub(crate) fn toolbar_contents(app: &mut App, ui: &mut egui::Ui) {
    // One row of a fixed height; every group is put in the middle of it (see `centred`).
    ui.allocate_ui_with_layout(vec2(ui.available_width(), TOOLBAR_ROW), egui::Layout::left_to_right(egui::Align::Min), |ui| {
        ui.set_min_height(TOOLBAR_ROW);
        ui.spacing_mut().item_spacing.x = 10.0;
        let keys = app.settings.keys.clone();
        let has = app.doc.is_some();
        let wide = ui.available_width();
        // How much is left out so that everything fits, from the widths the steps took when they
        // were last drawn with the same words in them.
        let words = (crate::i18n::current(), app.settings.snap.preset as u8, app.gizmo_local, app.session.is_some(), keys.text(Action::Build), MODES.iter().filter(|m| app.mode_locked(m.0).is_some() || app.mode_enabled(m.0)).count());
        let step_key = |step: usize| egui::Id::new(("toolbar_needs", step, &words));
        let step = toolbar_step(wide, |step| ui.data(|d| d.get_temp::<f32>(step_key(step))));
        let start = ui.cursor().left();
        // The file: plain icons, no plate.
        centred(ui, "file", |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_enabled_ui(has, |ui| {
                if flat_tool(ui, false, icons::FLOPPY_DISK, None, keys.tip(Action::Save)).clicked() { app.request_save(None, false); }
                let (u, r) = crate::drawing::labels(app);
                let undo = format!("{}: {}", keys.tip(Action::Undo), u.clone().unwrap_or_default());
                if ui.add_enabled_ui(u.is_some(), |ui| flat_tool(ui, false, icons::ARROW_COUNTER_CLOCKWISE, None, undo)).inner.clicked() { app.undo(); }
                let redo = format!("{}: {}", keys.tip(Action::Redo), r.clone().unwrap_or_default());
                if ui.add_enabled_ui(r.is_some(), |ui| flat_tool(ui, false, icons::ARROW_CLOCKWISE, None, redo)).inner.clicked() { app.redo(); }
            });
        });
        centred(ui, "divider", tool_divider);
        // The modes on a plate, their names under them while there is room.
        let named = step == 0;
        centred(ui, "modes", |ui| theme::tool_group(ui, |ui| {
            for (m, icon, name, action) in MODES {
                // Modes a map of the game cannot use stay in sight, greyed, with the reason.
                if let Some(why) = app.mode_locked(m) {
                    ui.add_enabled_ui(false, |ui| mode_button(ui, false, icon, named.then(|| t(name)).as_deref(), String::new())).inner.on_disabled_hover_text(format!("{}\n{why}", t(name)));
                    continue;
                }
                if !app.mode_enabled(m) { continue; }
                if mode_button(ui, app.mode == m, icon, named.then(|| t(name)).as_deref(), format!("{}\n{}", t(name), keys.tip(action))).clicked() { app.mode = m; }
            }
        }));
        centred(ui, "divider", tool_divider);
        // The gizmo: plain icons, the chosen one tinted, then World or Local.
        centred(ui, "gizmo", |ui| ui.add_enabled_ui(app.mode == Mode::Select, |ui| {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (g, icon, action) in [(Gizmo::Move, icons::ARROWS_OUT_CARDINAL, Action::GizmoMove), (Gizmo::Rotate, icons::ARROWS_CLOCKWISE, Action::GizmoRotate), (Gizmo::Scale, icons::ARROWS_OUT, Action::GizmoScale), (Gizmo::Copy, icons::ARROW_FAT_LINES_RIGHT, Action::GizmoCopy)] {
                    if flat_tool(ui, app.gizmo == g, icon, None, keys.tip(action)).clicked() { app.gizmo = g; }
                }
                let (icon, name) = if app.gizmo_local { (icons::CUBE_FOCUS, t("Local")) } else { (icons::GLOBE_SIMPLE, t("World")) };
                if flat_tool(ui, false, icon, (step < 3 && wide > 1100.0).then_some(name.as_str()), format!("{}\n{}", keys.tip(Action::GizmoSpace), t("World: the gizmo follows the axes of the map. Local: those of the selected object."))).clicked() { app.gizmo_local = !app.gizmo_local; }
            });
        }));
        // Unified snapping pill (magnet toggle + full Snap Popover).
        centred(ui, "snapping", |ui| snapping(app, ui, &keys, step));
        // Walk-mode character button right of snapping: click to walk near camera or drag onto viewport to drop.
        centred(ui, "walk", |ui| walk_drop_button(app, ui, has));
        let left = ui.cursor().left() - start;
        let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let word = |icon: &str, name: String| if step >= 4 { icon.to_string() } else { format!("{icon}  {name}") };
            let free = has && app.task.is_none();
            let game = app.doc.as_ref().is_some_and(|d| d.world.meta.game_map.is_some());
            let (build_tip, play_tip) = if game {
                (t("Write the server mission with the placed objects"), t("Write the server mission and start the game on it"))
            } else {
                (t("Export and binarise the PBO"), t("Start the map in DayZ. It is built first when it was never built, and you are asked when it changed since its last build."))
            };
            let size = vec2(0.0, 32.0);
            let wr = theme::round().window;
            centred(ui, "play", |ui| if app.session.is_some() {
                if ui.add(egui::Button::new(RichText::new(word(icons::STOP, t("Stop"))).size(13.5).color(Color32::WHITE)).fill(theme::pal().error).stroke(egui::Stroke::NONE).min_size(size).corner_radius(wr)).clicked() { app.stop_session(); }
            } else {
                play_split_button(app, ui, free, game, &word(icons::PLAY, t("Play")), format!("{}\n{}", keys.tip(Action::Play), play_tip), wr);
            });
            // The key of Build, faint after its name.
            let mut text = egui::text::LayoutJob::default();
            text.append(&word(icons::HAMMER, t("Build")), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: theme::pal().text_bright, ..Default::default() });
            let key = keys.text(Action::Build);
            if !key.is_empty() && step < 4 { text.append(&key, 8.0, egui::TextFormat { font_id: egui::FontId::proportional(12.0), color: theme::pal().text_dim, valign: egui::Align::Center, ..Default::default() }); }
            let build = egui::Button::new(text).fill(theme::pal().control_fill).stroke(egui::Stroke::new(1.0_f32, theme::pal().control)).min_size(size).corner_radius(wr);
            centred(ui, "build", |ui| if ui.add_enabled(free, build).on_hover_text(format!("{}\n{}", keys.tip(Action::Build), build_tip)).clicked() { app.build(false); });
            // The views: words on a plate, the chosen one grey.
            centred(ui, "views", |ui| view_switch(app, ui, &keys));
        }).response.rect.width();
        let needs = left + right;
        if ui.data(|d| d.get_temp::<f32>(step_key(step))).is_none_or(|n| (n - needs).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(step_key(step), needs));
            ui.ctx().request_repaint();
        }
    });
}

/// Walk-mode button to the right of the snapping pill: click to walk near the camera
/// (or exit if already walking), or drag directly onto a viewport to drop the character there.
fn walk_drop_button(app: &mut App, ui: &mut egui::Ui, enabled: bool) {
    let active = app.walk.is_some() || app.walk_drop_drag;
    let wr = theme::round().window;
    let tip = format!(
        "{}\n{}",
        app.settings.keys.tip(Action::WalkMode),
        t("Walk on the map: click to walk here, or drag onto the viewport to drop the character at a chosen spot."),
    );
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), egui::Sense::click_and_drag());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let fill = if active {
                theme::pal().toggle_on
            } else if resp.hovered() && enabled {
                theme::pal().hover
            } else {
                Color32::TRANSPARENT
            };
            let stroke = if active {
                egui::Stroke::new(1.0_f32, theme::pal().accent)
            } else {
                egui::Stroke::new(1.0_f32, theme::pal().plate_edge)
            };
            p.rect(rect, egui::CornerRadius::same(wr), fill, stroke, egui::StrokeKind::Inside);
            let col = if !enabled {
                theme::pal().disabled
            } else if active {
                theme::pal().toggle_on_text
            } else if resp.hovered() {
                theme::pal().text_bright
            } else {
                theme::pal().text
            };
            p.text(rect.center(), egui::Align2::CENTER_CENTER, icons::PERSON_SIMPLE_WALK, egui::FontId::proportional(15.5), col);
        }
        if resp.drag_started() {
            app.walk_drop_drag = true;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if resp.clicked() {
            if app.walk.is_some() {
                app.stop_walk();
            } else {
                app.start_walk_near_camera();
            }
        }
        resp.on_hover_text(tip);
    });
}

/// Split Play button: left side runs DayZ as before, right caret opens a menu with DayZ launch
/// options and in-editor Quick preview (spawning at Player start).
fn play_split_button(app: &mut App, ui: &mut egui::Ui, free: bool, game: bool, label: &str, tip: String, wr: u8) {
    let pal = theme::pal();
    let fill = if free { pal.play } else { pal.control_fill };
    let text_col = if free { Color32::WHITE } else { pal.disabled };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(wr))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // Laid out right-to-left so it fits cleanly inside the toolbar's right-to-left strip:
            // caret menu on the right, thin divider, then the main Play button on the left.
            ui.allocate_ui_with_layout(vec2(0.0, 32.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.set_min_height(32.0);
                // Dropdown caret for Play modes + Quick preview (right side)
                ui.scope(|ui| {
                    let w = &mut ui.visuals_mut().widgets;
                    for s in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                        s.weak_bg_fill = Color32::TRANSPARENT;
                        s.bg_fill = Color32::TRANSPARENT;
                        s.bg_stroke = egui::Stroke::NONE;
                    }
                    ui.spacing_mut().button_padding = vec2(7.0, 0.0);
                    ui.add_enabled_ui(app.doc.is_some(), |ui| {
                        let caret = RichText::new(icons::CARET_DOWN).size(11.0).color(text_col);
                        ui.menu_button(caret, |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            let play_lbl = if game { t("Write the mission and play") } else { t("Build and play") };
                            if ui.add_enabled(free, egui::Button::new(icons::with(icons::PLAY, &play_lbl))).clicked() {
                                ui.close_menu();
                                app.build(true);
                            }
                            if !game {
                                if ui.add_enabled(free, egui::Button::new(icons::with(icons::PLAY_CIRCLE, &t("Play without building")))).clicked() {
                                    ui.close_menu();
                                    app.play_without_build();
                                }
                            }
                            ui.separator();
                            let active = app.walk.is_some();
                            let qp_lbl = if active { t("Exit quick preview") } else { t("Quick preview") };
                            if ui
                                .add(egui::Button::new(icons::with(icons::PERSON_SIMPLE_WALK, &qp_lbl)).shortcut_text(app.settings.keys.text(Action::WalkQuickPreview)))
                                .on_hover_text(t("Walk on the map in the editor, starting at Player start."))
                                .clicked()
                            {
                                ui.close_menu();
                                if active {
                                    app.stop_walk();
                                } else {
                                    app.start_walk_at_player_start();
                                }
                            }
                        }).response.on_hover_text(t("Play options"));
                    });
                });
                // Subtle vertical divider
                let (div, _) = ui.allocate_exact_size(vec2(1.0, 18.0), egui::Sense::hover());
                ui.painter().rect_filled(div, 0.0, Color32::from_white_alpha(if free { 55 } else { 20 }));
                // Main Play action (left side)
                let main = egui::Button::new(RichText::new(label).size(13.5).strong().color(text_col))
                    .fill(Color32::TRANSPARENT)
                    .stroke(egui::Stroke::NONE)
                    .min_size(vec2(0.0, 32.0))
                    .corner_radius(egui::CornerRadius { nw: wr, sw: wr, ne: 0, se: 0 });
                if ui.add_enabled(free, main).on_hover_text(tip).clicked() {
                    app.build(true);
                }
            });
        });
}

/// Unified snapping pill: one magnet toggle (`K`) plus a popover holding presets, composable 3D
/// targets, grid/angle steps, ground/surface placement and base-point options.
fn snapping(app: &mut App, ui: &mut egui::Ui, keys: &crate::keys::KeyMap, step: usize) {
    use dz_core::snap::{SnapBase, SnapPreset};
    let mut changed = false;
    let obj_snap = app.settings.object_snap;
    let any_on = obj_snap || app.settings.grid_snap || app.settings.align_to_ground || app.place.snap_surface;
    let preset_name = match app.settings.snap.preset {
        SnapPreset::Auto => t("Auto"),
        SnapPreset::Walls => t("Walls"),
        SnapPreset::Props => t("Props"),
        SnapPreset::Grid => t("Grid"),
        SnapPreset::Custom => t("Custom"),
    };
    let tip = format!(
        "{}\n{}",
        keys.tip(Action::ToggleObjectSnap),
        t("Toggle 3D snapping. Hold Ctrl while moving or placing to temporarily invert snap; press Tab to cycle targets.")
    );
    if snap_pill(ui, any_on, false, icons::MAGNET, tip, |ui| {
        let mut label_job = egui::text::LayoutJob::default();
        if step < 3 {
            let summary = if obj_snap {
                preset_name.clone()
            } else if app.settings.grid_snap {
                format!("{} m", short_number(app.settings.grid_step as f64))
            } else {
                t("Snap")
            };
            label_job.append(&summary, 0.0, egui::TextFormat {
                font_id: egui::FontId::proportional(13.0),
                color: if any_on { theme::pal().text } else { theme::pal().text_dim },
                ..Default::default()
            });
        }
        label_job.append(icons::CARET_DOWN, 4.0, egui::TextFormat {
            font_id: egui::FontId::proportional(10.0),
            color: theme::pal().text_dim,
            valign: egui::Align::Center,
            ..Default::default()
        });
        ui.menu_button(label_job, |ui| {
            ui.set_min_width(250.0);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);

            // 1. Quick presets bar
            ui.label(RichText::new(t("Presets")).small().color(theme::pal().text_dim));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (preset, name) in [
                    (SnapPreset::Auto, t("Auto")),
                    (SnapPreset::Walls, t("Walls")),
                    (SnapPreset::Props, t("Props")),
                    (SnapPreset::Grid, t("Grid")),
                ] {
                    let active = app.settings.snap.preset == preset && (if preset == SnapPreset::Grid { app.settings.grid_snap } else { app.settings.object_snap });
                    if ui.selectable_label(active, name).clicked() {
                        app.settings.snap.apply_preset(preset);
                        app.settings.snap_faces = app.settings.snap.align_rotation;
                        if preset == SnapPreset::Grid {
                            app.settings.grid_snap = true;
                            app.settings.object_snap = false;
                        } else {
                            app.settings.object_snap = true;
                            app.settings.grid_snap = app.settings.snap.targets.grid;
                        }
                        changed = true;
                    }
                }
            });

            ui.separator();
            // 2. Composable targets
            ui.label(RichText::new(t("Snap to")).small().color(theme::pal().text_dim));
            let before_targets = app.settings.snap.targets;
            if ui.checkbox(&mut app.settings.snap.targets.vertices, t("Vertices and corners")).changed() { changed = true; }
            if ui.checkbox(&mut app.settings.snap.targets.edges, t("Edges and midpoints")).changed() { changed = true; }
            if ui.checkbox(&mut app.settings.snap.targets.faces, t("Faces and surfaces")).changed() { changed = true; }
            if ui.checkbox(&mut app.settings.snap.targets.guides, t("Smart guides")).changed() { changed = true; }
            ui.horizontal(|ui| {
                if ui.checkbox(&mut app.settings.grid_snap, t("Grid")).changed() {
                    app.settings.snap.targets.grid = app.settings.grid_snap;
                    changed = true;
                }
                changed |= ui.add(
                    egui::DragValue::new(&mut app.settings.grid_step)
                        .range(0.05..=100.0)
                        .speed(0.05)
                        .custom_formatter(|v, _| format!("{} m", short_number(v)))
                        .custom_parser(|s| s.trim().trim_end_matches('m').trim().replace(',', ".").parse().ok()),
                ).changed();
            });
            if app.settings.snap.targets != before_targets {
                app.settings.snap.preset = SnapPreset::Custom;
                if app.settings.snap.targets.vertices || app.settings.snap.targets.edges || app.settings.snap.targets.faces || app.settings.snap.targets.guides {
                    app.settings.object_snap = true;
                }
            }

            ui.separator();
            // 3. Options: Align rotation, Angle step, Snap Base, Reach
            ui.label(RichText::new(t("Options")).small().color(theme::pal().text_dim));
            if ui.checkbox(&mut app.settings.snap.align_rotation, t("Align rotation to target")).changed() {
                app.settings.snap_faces = app.settings.snap.align_rotation;
                app.settings.snap.preset = SnapPreset::Custom;
                changed = true;
            }
            ui.horizontal(|ui| {
                let key = app.settings.keys.hold(Hold::AngleSnap).name().to_string();
                ui.label(tf("Angle step ({0})", &[&key]));
                changed |= ui.add(
                    egui::DragValue::new(&mut app.settings.angle_step)
                        .range(1.0..=90.0)
                        .speed(0.5)
                        .custom_formatter(|v, _| format!("{}°", short_number(v)))
                        .custom_parser(|s| s.trim().trim_end_matches('°').trim().replace(',', ".").parse().ok()),
                ).changed();
            });
            ui.horizontal(|ui| {
                ui.label(t("Snap base"));
                for (base, name) in [
                    (SnapBase::Closest, t("Closest")),
                    (SnapBase::Origin, t("Origin")),
                    (SnapBase::Center, t("Center")),
                ] {
                    if ui.selectable_label(app.settings.snap.base == base, name).clicked() {
                        app.settings.snap.base = base;
                        changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(t("Snap reach"));
                changed |= ui.add(
                    egui::DragValue::new(&mut app.settings.snap.reach_px)
                        .range(6.0..=36.0)
                        .speed(0.5)
                        .suffix(" px"),
                ).changed();
            });

            ui.separator();
            // 4. Ground tilt & 3D surface placement
            if ui.checkbox(&mut app.settings.align_to_ground, t("Stick to the ground")).changed() { changed = true; }
            ui.checkbox(&mut app.place.snap_surface, t("Place on top of objects"));

            ui.separator();
            ui.label(RichText::new(t("Ctrl: hold to toggle · Tab: next target · Shift+B: pick base point")).small().color(theme::pal().text_dim));
        }).response.on_hover_text(t("Snapping"));
    }) {
        app.settings.object_snap = !obj_snap;
        changed = true;
    }
    if changed { app.settings.save(); }
}

/// How much the toolbar leaves out in a window `wide` wide: 0 nothing, 1 the names of the modes,
/// 2 also the words of the snapping switches, 3 also those of the axes and of the magnet, 4 also
/// those of Build and Play, 5 also the snapping switches, which go into a menu. `needs` tells how wide a step is, once it was drawn.
fn toolbar_step(wide: f32, needs: impl Fn(usize) -> Option<f32>) -> usize {
    let first = if wide > 1700.0 { 0 } else { 1 };
    (first..5).find(|s| needs(*s).is_none_or(|n| n <= wide)).unwrap_or(5)
}

/// A number with no zeros at its end: 1, 1.5, 0.25.
fn short_number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The height of the row of the toolbar.
const TOOLBAR_ROW: f32 = 36.0;

/// Puts a group of the toolbar in the middle of its row. A plate or a group starts where it is
/// put, so it is moved down by half of what its height (as last drawn) leaves of the row.
fn centred<R>(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let key = egui::Id::new(("toolbar_height", name));
    let h = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(TOOLBAR_ROW);
    let pad = ((TOOLBAR_ROW - h) * 0.5).max(0.0).round();
    let right = ui.layout().main_dir() == egui::Direction::RightToLeft;
    let cross = if right { egui::Align::Max } else { egui::Align::Min };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), TOOLBAR_ROW), egui::Layout::top_down(cross), |ui| {
        ui.add_space(pad);
        // As high as the group, with the text of its buttons in their middle.
        let row = if right { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
        let r = ui.allocate_ui_with_layout(vec2(ui.available_width(), h.min(TOOLBAR_ROW - pad)), row, add);
        let used = r.response.rect.height();
        if (used - h).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(key, used));
            ui.ctx().request_repaint();
        }
        r.inner
    }).inner
}

/// A thin upright line between groups of the toolbar.
fn tool_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 26.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::pal().control);
}

/// A snapping setting as a pill: its switch (an icon, tinted while on) and its value, in one
/// outline; `bare` leaves the switch alone. True when the switch was clicked.
fn snap_pill(ui: &mut egui::Ui, on: bool, bare: bool, icon: &str, tip: String, value: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut clicked = false;
    let wr = theme::round().window;
    egui::Frame::new().stroke(egui::Stroke::new(1.0_f32, theme::pal().plate_edge)).corner_radius(wr).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(vec2(0.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_height(26.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 26.0), egui::Sense::click());
            let p = ui.painter();
            let fill = if on { theme::pal().toggle_on } else if resp.hovered() { theme::pal().hover } else { Color32::TRANSPARENT };
            let far = if bare { wr } else { 0 };
            p.rect_filled(rect, egui::CornerRadius { nw: wr, sw: wr, ne: far, se: far }, fill);
            p.text(rect.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(14.0), if on { theme::pal().toggle_on_text } else { theme::pal().text_dim });
            clicked = resp.on_hover_text(tip).clicked();
            if bare { return; }
            ui.add_space(6.0);
            // The value without a box of its own: the pill is its box.
            let w = &mut ui.visuals_mut().widgets;
            for s in [&mut w.inactive, &mut w.hovered, &mut w.active] { s.weak_bg_fill = Color32::TRANSPARENT; s.bg_fill = Color32::TRANSPARENT; s.bg_stroke = egui::Stroke::NONE; }
            ui.spacing_mut().interact_size.x = 0.0;
            value(ui);
            ui.add_space(8.0);
        });
    });
    clicked
}

/// The views as words on a plate: 3D, 2D and both, the chosen one on grey.
fn view_switch(app: &mut App, ui: &mut egui::Ui, keys: &crate::keys::KeyMap) {
    let cr = theme::round();
    egui::Frame::new().fill(theme::pal().plate).stroke(egui::Stroke::new(1.0_f32, theme::pal().plate_edge)).corner_radius(cr.card).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 1.0;
        // As tight as its buttons; laid out right to left, so the last first.
        ui.allocate_ui_with_layout(vec2(0.0, 26.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (v, name, action) in [(ViewMode::Split, "3D | 2D", Action::ViewSplit), (ViewMode::Top, "2D", Action::View2d), (ViewMode::Perspective, "3D", Action::View3d)] {
                let on = app.view_mode == v;
                let b = egui::Button::new(RichText::new(name).color(if on { theme::pal().text_bright } else { theme::pal().text_dim })).fill(if on { theme::pal().control } else { Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).min_size(vec2(0.0, 26.0)).corner_radius(cr.window);
                if ui.add(b).on_hover_text(keys.tip(action)).clicked() { app.view_mode = v; }
            }
        });
    });
}

/// Keys shown next to what they do, as small key caps.
/// The angle step lines and turns snap to, and the key that does it.
fn angle_snap_ui(app: &mut App, ui: &mut egui::Ui) {
    let key = app.settings.keys.hold(Hold::AngleSnap).name().to_string();
    let before = app.settings.angle_step;
    theme::slider_field(
        ui,
        &tf("Angle step with {0}", &[&key]),
        crate::theme::ValueField::new(&mut app.settings.angle_step, 1.0..=90.0).suffix("°").step_by(1.0),
    );
    if app.settings.angle_step != before { app.settings.save(); }
}

/// Whether key help shows, set from the settings every frame.
pub static HINTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn hints_on() -> bool {
    HINTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// A line telling what clicks and keys do, hidden with the rest of the key help.
pub fn hint(ui: &mut egui::Ui, text: &str) {
    if hints_on() { ui.weak(text); }
}

pub fn key_hints(ui: &mut egui::Ui, rows: &[(String, String)]) {
    if !hints_on() { return; }
    egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing(vec2(8.0, 3.0)).show(ui, |ui| {
        for (keys, what) in rows {
            if keys.is_empty() { continue; }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (n, k) in keys.split(" / ").enumerate() {
                    if n > 0 { ui.weak("/"); }
                    egui::Frame::new().fill(theme::pal().keycap).stroke(egui::Stroke::new(1.0f32, theme::pal().keycap_edge)).corner_radius(theme::round().widget).inner_margin(egui::Margin::symmetric(4, 1)).show(ui, |ui| {
                        ui.label(RichText::new(k).monospace().size(11.0).color(theme::pal().keycap_text));
                    });
                }
            });
            ui.label(RichText::new(what).small().color(theme::pal().text_dim));
            ui.end_row();
        }
    });
}

/// The keys of the brush of the current tool, from the key map.
pub fn brush_hints(app: &App, ui: &mut egui::Ui, invert: Option<&str>, smooth: bool, strength: bool, noise: bool) {
    let k = &app.settings.keys;
    let wheel = |h: Hold| format!("{}+{}", k.hold(h).name(), t("wheel"));
    let both = |a: Action, b: Action| [k.text(a), k.text(b)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let mut rows = vec![(format!("{} / {}", both(Action::BrushSmaller, Action::BrushBigger), wheel(Hold::WheelSize)), t("Brush size"))];
    if strength { rows.push((format!("{} / {}", both(Action::BrushWeaker, Action::BrushStronger), wheel(Hold::WheelStrength)), t("Strength"))); }
    if noise { rows.push((wheel(Hold::WheelNoise), t("Edge noise"))); }
    if let Some(what) = invert { rows.push((k.hold(Hold::Invert).name().to_string(), t(what))); }
    if smooth { rows.push((k.hold(Hold::Smooth).name().to_string(), t("Smooth"))); }
    key_hints(ui, &rows);
}

/// What the running task does, or that it is being stopped.
fn task_text(task: &crate::app::Task) -> String {
    if task.job.cancelled() { return tf("Stopping: {0}", &[&task.title]); }
    format!("{}: {}", task.title, task.job.current_stage())
}

fn cancel_tip(app: &App) -> String {
    t(if app.gen_queue.is_empty() { "Stops this task" } else { "Stops this task and takes the waiting generators out of the queue" })
}

/// The generators that run once the current task is done: how many, and a list to take some out.
fn waiting_generators(app: &mut App, ui: &mut egui::Ui) {
    let Some(d) = &app.doc else { return };
    let waiting: Vec<(u64, String)> = app.gen_queue.iter().filter_map(|id| d.world.generators.iter().find(|g| g.id == *id)).map(|g| (g.id, g.name.clone())).collect();
    if waiting.is_empty() { return; }
    let label = RichText::new(icons::with(icons::CLOCK, &tf("Waiting: {0}", &[&waiting.len().to_string()]))).small();
    ui.menu_button(label, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.label(RichText::new(t("Generators run in this order")).small().color(theme::pal().text_dim));
        for (n, (id, name)) in waiting.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(icons::X).frame(false)).on_hover_text(t("Take out of the queue")).clicked() {
                    app.gen_queue.retain(|q| q != id);
                }
                ui.label(format!("{}. {name}", n + 1));
            });
        }
    }).response.on_hover_text(t("Generators that start by themselves once the current task is done. Click for the list."));
}

pub(crate) fn status_bar(app: &mut App, ctx: &egui::Context) {
    egui::TopBottomPanel::bottom("status").exact_height(24.0).frame(egui::Frame::new().fill(theme::pal().strip).inner_margin(egui::Margin::symmetric(8, 0))).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            let mut cancel = false;
            if let Some(p) = &app.pending_save {
                ui.spinner();
                let msg = if p.autosave { t("Autosaving project...") } else { t("Saving project...") };
                ui.label(RichText::new(msg).small().strong().color(theme::pal().accent));
            } else if let Some(task) = &app.task {
                ui.spinner();
                ui.add(egui::ProgressBar::new(task.job.progress()).desired_width(220.0).text(task_text(task)));
                cancel = ui.add_enabled(!task.job.cancelled(), egui::Button::new(t("Cancel")).small()).on_hover_text(cancel_tip(app)).clicked();
            } else if let Some((at, stage)) = crate::road_net_ui::building(app) {
                ui.spinner();
                ui.add(egui::ProgressBar::new(at).desired_width(340.0).text(format!("{}: {stage}", t("Making the generated roads"))));
            } else {
                // One line: the first of the message, cut to the room left; all of it under the pointer.
                let first = app.status.lines().next().unwrap_or_default();
                let start = app.doc.is_none();
                let room = ui.available_width() * if start { 1.0 } else { 0.5 };
                // The start window has no Output Log, so what went wrong stands out here.
                let level = app.log.last().filter(|l| start && l.text == app.status).map_or(0, |l| l.level);
                let text = RichText::new(first).small();
                let text = match level { 0 => text, 1 => text.color(theme::pal().warn), _ => text.color(theme::pal().danger) };
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(text).truncate()).on_hover_text(&app.status);
                });
            }
            if cancel { app.cancel_task(); }
            waiting_generators(app, ui);
            if app.doc.is_none() { return; }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // The figures of the main view: the 3D one, or the top view when it is alone; the
                // minimap is drawn last and would otherwise stand in for them.
                let stats = app.renderer.lock().unwrap().view_stats[usize::from(app.view_mode == crate::app::ViewMode::Top)];
                ui.label(RichText::new(format!("{:.1} ms  |  {} kT  |  {} DC  |  {} / {}", app.frame_ms, stats.triangles / 1000, stats.draw_calls, stats.mesh_instances, stats.impostors)).small().color(theme::pal().text_dim))
                    .on_hover_text(tf("Drawing the view: {0} ms a frame, {1} thousand triangles, {2} draw calls, {3} models drawn in full and {4} as distant pictures.", &[&format!("{:.1}", app.frame_ms), &(stats.triangles / 1000).to_string(), &stats.draw_calls.to_string(), &stats.mesh_instances.to_string(), &stats.impostors.to_string()]));
                if let (Some(d), Some(at)) = (&app.doc, app.saved_at) {
                    let mins = at.elapsed().as_secs() / 60;
                    let when = if mins == 0 { t("Saved just now") } else { tf("Saved {0} min ago", &[&mins.to_string()]) };
                    let color = if d.history.dirty() { theme::pal().text_dim } else { theme::pal().ok };
                    ui.label(RichText::new(format!("{}  {when}", icons::CHECK_CIRCLE)).small().color(color));
                    ui.add_space(8.0);
                }
                if let Some(d) = &app.doc {
                    let mark = if d.history.dirty() { "*" } else { "" };
                    ui.label(RichText::new(format!("{}{}  |  {} km  |  {} {}", d.world.meta.name, mark, d.world.meta.size_m() / 1000.0, d.world.objects.len(), t("objects"))).small());
                }
                if app.loader.pending() > 0 {
                    ui.label(RichText::new(tf("Loading models: {0}", &[&app.loader.pending().to_string()])).small().color(theme::pal().warn));
                }
                if let Some(port) = app.mcp.port() {
                    let badge = icons::with(icons::PLUGS_CONNECTED, &tf("MCP: 127.0.0.1:{0}", &[&port.to_string()]));
                    let tip = tf("AI / MCP server is running on 127.0.0.1:{0}. Click to open MCP settings.", &[&port.to_string()]);
                    if ui.add(egui::Button::new(RichText::new(badge).small().color(theme::pal().ok)).frame(false)).on_hover_text(tip).clicked() {
                        open_settings(app, ctx, "mcp");
                    }
                    ui.add_space(8.0);
                }
            });
        });
    });
}

fn slider(ui: &mut egui::Ui, label: &str, v: &mut f32, r: std::ops::RangeInclusive<f32>, log: bool) {
    crate::theme::slider_field(ui, label, crate::theme::ValueField::new(v, r).logarithmic(log));
}

fn slider_changed(ui: &mut egui::Ui, label: &str, v: &mut f32, r: std::ops::RangeInclusive<f32>, log: bool) -> bool {
    crate::theme::slider_field(ui, label, crate::theme::ValueField::new(v, r).logarithmic(log)).changed()
}

pub(crate) fn modes_panel(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match app.mode {
        Mode::Select => select_mode(app, ui),
        Mode::Landscape => sculpt_mode(app, ui),
        Mode::Paint => paint_mode(app, ui),
        Mode::Place => place_mode(app, ui),
        Mode::Forest => forest_mode(app, ui),
        Mode::Lines => lines_mode(app, ui),
        Mode::Generate => {}
        Mode::Shapes => shapes_mode(app, ui),
        Mode::KeyPoints => keypoints_mode(app, ui),
        Mode::Satellite => crate::satellite::panel(app, ui),
        Mode::Mission => crate::mission_ui::panel(app, ui),
    });
}

/// One line on what the chosen tool does; shown whether hints are on or not.
/// What a section or tool does: a quiet line cut to the width of the panel, all of it under
/// the pointer, so the panels stay short. With key help on, it shows in full.
pub(crate) fn about(ui: &mut egui::Ui, text: &str) {
    if hints_on() {
        ui.label(RichText::new(text).small().color(theme::pal().text_dim));
    } else {
        ui.add(egui::Label::new(RichText::new(format!("{}  {text}", icons::INFO)).small().color(theme::pal().text_dim)).truncate()).on_hover_text(text);
    }
}

/// The keys of a tool, folded away at the bottom of its panel.
pub(crate) fn shortcuts(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    if hints_on() {
        section(ui, &icons::with(icons::KEYBOARD, &t("Shortcuts")), false, add);
    }
}

fn select_mode(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let n = app.selection.len();
    let mods_n = app.selected_modifiers.len();
    let has_any = n > 0 || mods_n > 0;

    // 1. HERO CARD: selection status + quick Align to ground button
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 6 }).show(ui, |ui| {
        let stroke = if has_any { pal.accent.gamma_multiply(0.75) } else { pal.border };
        egui::Frame::new()
            .fill(pal.card)
            .stroke(egui::Stroke::new(1.0f32, stroke))
            .corner_radius(theme::round().window)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
                    if ui.is_rect_visible(icon_rect) {
                        let p = ui.painter();
                        p.rect_filled(icon_rect, theme::round().widget as f32, if has_any { pal.toggle_on } else { pal.section });
                        p.text(
                            icon_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            if has_any { icons::CHECK_CIRCLE } else { icons::CURSOR_CLICK },
                            egui::FontId::proportional(15.0),
                            if has_any { pal.toggle_on_text } else { pal.text_dim },
                        );
                    }
                    let title = if n > 0 {
                        selected_text(n)
                    } else if mods_n == 1 {
                        t("1 terrain modifier selected")
                    } else if mods_n > 1 {
                        tf("{0} terrain modifiers selected", &[&mods_n.to_string()])
                    } else {
                        t("Nothing selected")
                    };
                    let center_w = (ui.available_width() - 34.0).max(60.0);
                    ui.allocate_ui_with_layout(vec2(center_w, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(title).font(icons::strong(13.0)).color(if has_any { pal.text_bright } else { pal.text_dim })).truncate())
                            .on_hover_text(t("Click selects, a drag selects all inside. Shift+click adds, Shift+Alt+drag adds all inside, Ctrl+drag takes it out."));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let align_btn = egui::Button::new(RichText::new(icons::ARROW_LINE_DOWN).size(14.0).color(if n > 0 { pal.text } else { pal.disabled }))
                            .fill(pal.section)
                            .stroke(egui::Stroke::new(1.0f32, pal.border))
                            .min_size(vec2(28.0, 28.0));
                        if ui.add_enabled(n > 0, align_btn)
                            .on_hover_text(format!("{}\n{}", t("Align to the ground"), t("Tilts the selected objects to the ground under them now.")))
                            .clicked()
                        {
                            app.align_selection_to_ground();
                        }
                    });
                });
            });
    });

    // 2. CORE SELECTION & TRANSFORM CONTROLS
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 8 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        // Row 1: Selection mode plate | Pivot mode plate
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut how = if app.settings.select_brush { 2u8 } else if app.settings.lasso { 1 } else { 0 };
            if theme::icon_segmented(ui, &mut how, &[
                (0, icons::SELECTION, t("Box")),
                (1, icons::LASSO, format!("{}\n{}", t("Lasso"), t("Draw an outline round what to select."))),
                (2, icons::PAINT_BRUSH, format!("{}\n{}", t("Brush"), t("Selects what the brush passes over while the button is held."))),
            ]) {
                (app.settings.lasso, app.settings.select_brush) = (how == 1, how == 2);
                app.settings.save();
            }
            let (sep, _) = ui.allocate_exact_size(vec2(1.0, 16.0), egui::Sense::hover());
            ui.painter().vline(sep.center().x, sep.y_range(), egui::Stroke::new(1.0f32, pal.border));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                use crate::settings::PivotMode;
                if theme::icon_segmented(ui, &mut app.settings.pivot_mode, &[
                    (PivotMode::Middle, icons::ARROWS_IN_CARDINAL, format!("{}\n{}", t("Average"), t("The average of the positions of the selected objects."))),
                    (PivotMode::Bounds, icons::BOUNDING_BOX, format!("{}\n{}", t("Box centre"), t("The middle of the box that holds the positions of the selected objects."))),
                    (PivotMode::First, icons::NUMBER_ONE, format!("{}\n{}", t("First object"), t("The position of the first selected object."))),
                ]) {
                    app.settings.save();
                }
                ui.label(RichText::new(t("Pivot")).size(11.0).color(pal.text_dim))
                    .on_hover_text(t("Gizmo and turn centre"));
            });
        });
        if app.settings.select_brush {
            let before = app.settings.select_brush_radius;
            theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut app.settings.select_brush_radius, 0.5..=500.0).logarithmic(true).suffix(" m"));
            if app.settings.select_brush_radius != before { app.settings.save(); }
        }
        angle_snap_ui(app, ui);
        theme::check_row(ui, &mut app.select_whole, t("Select whole roads and generators"));
        if theme::check_row(ui, &mut app.settings.drag_by_body, t("Move objects by dragging them")).on_hover_text(t("An object held by its shape slides over the ground, as with the dot of the gizmo.")).changed() { app.settings.save(); }
        if theme::check_row(ui, &mut app.settings.align_to_ground, t("Stick to the ground")).on_hover_text(t("Moved and turned objects tilt with the ground under them.")).changed() { app.settings.save(); }
        if theme::check_row(ui, &mut app.settings.turn_about_press, t("Shift and drag turns about the press")).on_hover_text(t("The selection turns about the spot of the ground where the button went down, not about its own centre.")).changed() { app.settings.save(); }
    });

    // 3. COLLAPSIBLE SECONDARY SECTIONS
    rows_section(app, ui);
    if !app.ground_locked() { terrain_under_section(app, ui); }
    shortcuts(ui, |ui| {
        let k = &app.settings.keys;
        key_hints(ui, &[
            (format!("{} / {} / {}", k.text(Action::GizmoMove), k.text(Action::GizmoRotate), k.text(Action::GizmoScale)), t("Move, rotate, scale")),
            (k.text(Action::GizmoCopy), t("Copy in a row: drag an arrow, aside to turn, Ctrl by steps; the ring turns about the joint")),
            (format!("{} ({})", k.hold(Hold::Precise).name(), t("during a drag")), t("Move and turn slowly")),
            (k.text(Action::Focus), t(Action::Focus.name())),
            (k.text(Action::Duplicate), t(Action::Duplicate.name())),
            (k.text(Action::CopyAhead), t(Action::CopyAhead.name())),
            (k.text(Action::CopyBehind), t(Action::CopyBehind.name())),
            (k.text(Action::JoinNeighbour), t(Action::JoinNeighbour.name())),
            (k.text(Action::PasteHere), t(Action::PasteHere.name())),
            (k.text(Action::PasteLast), t(Action::PasteLast.name())),
            ("Shift".to_string(), t("Drag: turn")),
            ("Ctrl+Shift".to_string(), t("Drag: turn by steps")),
            ("Alt".to_string(), t("Drag: scale")),
            ("Shift+Alt".to_string(), t("Drag: add to the selection")),
            ("Ctrl".to_string(), t("Drag: take out of the selection")),
            (k.text(Action::Underground), t(Action::Underground.name())),
            (k.text(Action::CameraBelow), t(Action::CameraBelow.name())),
        ]);
    });
}

/// Walls and fences laid end to end: copies of the selection in a row, joining it to the
/// object next to it, taking a direction, and the gap between them.
fn rows_section(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let copy_on = app.gizmo == Gizmo::Copy;
    let badge = if copy_on { t("Active") } else { format!("{:.0}°", app.settings.row_angle) };
    let badge_col = if copy_on { pal.toggle_on_text } else { pal.text_dim };
    theme::section_badge(ui, &icons::with(icons::ARROW_FAT_LINES_RIGHT, &t("Rows of walls and fences")), true, Some((&badge, badge_col)), |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let objects = !app.selection.is_empty() && app.whole.is_none();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (back, ahead) = (app.settings.keys.tip(Action::CopyBehind), app.settings.keys.tip(Action::CopyAhead));
                if ui.add_enabled(objects, egui::Button::new(icons::ARROW_LINE_RIGHT).min_size(vec2(28.0, 24.0))).on_hover_text(format!("{ahead}\n{}", t("A copy of the selection goes right ahead of it, along its long side, and is selected, so pressing again lays a row."))).clicked() { app.copy_selection_along(true); }
                if ui.add_enabled(objects, egui::Button::new(icons::ARROW_LINE_LEFT).min_size(vec2(28.0, 24.0))).on_hover_text(format!("{back}\n{}", t("A copy of the selection goes right behind it, along its long side, and is selected, so pressing again lays a row."))).clicked() { app.copy_selection_along(false); }
                let (fill, col) = if copy_on { (pal.accent, pal.on_accent) } else { (pal.section, pal.text) };
                let w = ui.available_width();
                if ui.add(egui::Button::new(RichText::new(icons::with(icons::ARROW_FAT_LINES_RIGHT, &t("Copy in a row"))).color(col)).fill(fill).min_size(vec2(w, 24.0))).on_hover_text(format!("{}\n{}", app.settings.keys.tip(Action::GizmoCopy), t("The gizmo shows arrows at the ends of the selection: drag one out to lay copies, aside to turn the row. The green ring turns the selection about where it joins its neighbour."))).clicked() {
                    app.gizmo = if copy_on { Gizmo::Move } else { Gizmo::Copy };
                }
            });
        });
        let w = ui.available_width();
        if ui.add_enabled(objects, egui::Button::new(icons::with(icons::LINK_SIMPLE, &t("Join to the neighbour"))).min_size(vec2(w, 24.0))).on_hover_text(format!("{}\n{}", app.settings.keys.tip(Action::JoinNeighbour), t("Moves the selection so its end meets the end of the wall or fence next to it, as after turning it."))).clicked() { app.join_selection_to_neighbour(); }
        let items = crate::library_ui::preset_items(app);
        let mut preset = app.settings.row_preset;
        let (thumbs, selected) = (app.thumbs.handle(), app.browser.presets().first().copied());
        {
            use crate::asset_browser::Pick;
            crate::slots::preset_slot(ui, &t("Copies of"), "row_preset", &mut preset, Some((None, t("The selected objects"))), &items, &thumbs, &|p| if let Pick::Preset(id) = p { Some(Some(*id)) } else { None }, &|k| k.map(Pick::Preset), selected.map(Some), None);
        }
        if preset != app.settings.row_preset {
            app.settings.row_preset = preset;
            app.settings.save();
            app.intern_row_preset();
        }
        let before = (app.settings.row_gap, app.settings.row_angle, app.settings.row_flip, app.settings.row_turn);
        ui.columns(2, |cols| {
            cols[0].add(theme::ValueField::new(&mut app.settings.row_gap, -3.0..=3.0).suffix(" m").inline_label(t("Gap")))
                .on_hover_text(t("Metres between copies and between joined neighbours. Negative values overlap them."));
            cols[1].add(theme::ValueField::new(&mut app.settings.row_turn, 0.0..=45.0).suffix("°").inline_label(t("Turn ±")));
        });
        // Row direction inline slider + 0°/90°/180°/-90° quick plate on the SAME row
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let plate_w = 132.0;
            let field_w = (ui.available_width() - plate_w - 5.0).max(70.0);
            ui.allocate_ui(vec2(field_w, 24.0), |ui| {
                ui.add(theme::ValueField::new(&mut app.settings.row_angle, -180.0..=180.0).suffix("°").step_by(1.0).inline_label(t("Direction")))
                    .on_hover_text(t("The way the row goes, turned from the long side of the first object. For models whose copies belong another way, such as posts or gates."));
            });
            egui::Frame::new()
                .fill(pal.plate)
                .stroke(egui::Stroke::new(1.0_f32, pal.plate_edge))
                .corner_radius(theme::round().widget)
                .inner_margin(egui::Margin::same(2))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.spacing_mut().button_padding = vec2(4.0, 2.0);
                    ui.horizontal(|ui| {
                        for a in [0.0f32, 90.0, 180.0, -90.0] {
                            let on = (app.settings.row_angle - a).abs() < 0.5
                                || (a == 180.0 && (app.settings.row_angle + 180.0).abs() < 0.5);
                            let b = egui::Button::new(RichText::new(format!("{a:.0}°")).size(10.5).color(if on { pal.on_accent } else { pal.text }))
                                .fill(if on { pal.accent } else { Color32::TRANSPARENT })
                                .stroke(egui::Stroke::NONE)
                                .min_size(vec2(0.0, 20.0));
                            if ui.add(b).clicked() { app.settings.row_angle = a; }
                        }
                    });
                });
        });
        theme::check_row(ui, &mut app.settings.row_flip, t("Turn copies by 180° at random")).on_hover_text(t("About half of the copies face the other way, so both sides of a wall or fence show along it."));
        if (app.settings.row_gap, app.settings.row_angle, app.settings.row_flip, app.settings.row_turn) != before { app.settings.save(); }
    });
}

/// The terrain modifiers under the selected objects, in the Select tool and in the Details.
fn terrain_under_section(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    app.read_selected_pads();
    let (with, all) = (app.selected_pads(), app.selection.len());
    let badge = format!("{with} / {all}");
    let badge_col = if with > 0 { pal.toggle_on_text } else { pal.text_dim };
    theme::section_badge(ui, &icons::with(icons::STACK, &t("Terrain under objects")), false, Some((&badge, badge_col)), |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let mut changed = pad_sliders(app, ui);
        if theme::check_row(ui, &mut app.place.pad_follow, t("The ground follows the height of the object")).on_hover_text(t("The ground is levelled to the height the object stands at and comes up or down with it. The object keeps a height of its own, so lifting the ground does not lift it again.")).changed() {
            let (ids, on): (Vec<u32>, bool) = (app.selection.iter().copied().collect(), app.place.pad_follow);
            app.set_pad_follow(&ids, on);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let del_w = if with > 0 { 28.0 + 4.0 } else { 0.0 };
            let add_w = (ui.available_width() - del_w).max(60.0);
            if details_search::widget(ui, icons::with(icons::PLUS, &t("Add modifier to selection")), |ui, name| ui.add_enabled(with < all, egui::Button::new(name).min_size(vec2(add_w, 24.0)))).clicked() {
                let f = app.place.pad_falloff;
                app.add_pads_for_selection(f);
                changed = false;
            }
            if with > 0 && details_search::widget(ui, icons::with(icons::TRASH, &t("Remove modifiers from selection")), |ui, _| ui.add(egui::Button::new(RichText::new(icons::TRASH).color(pal.danger)).min_size(vec2(28.0, 24.0)))).on_hover_text(t("The ground under the selected objects goes back to how it was.")).clicked() {
                app.remove_selected_pads();
                changed = false;
            }
        });
        if changed { app.update_selected_pads(); }
    });
}

/// Width and blend of the ground levelled under objects.
fn pad_sliders(app: &mut App, ui: &mut egui::Ui) -> bool {
    let before = (app.place.pad_margin, app.place.pad_falloff);
    ui.columns(2, |cols| {
        cols[0].add(theme::ValueField::new(&mut app.place.pad_margin, 0.0..=40.0).suffix(" m").inline_label(t("Margin")));
        cols[1].add(theme::ValueField::new(&mut app.place.pad_falloff, 0.0..=60.0).suffix(" m").inline_label(t("Blend")));
    });
    before != (app.place.pad_margin, app.place.pad_falloff)
}

/// The sides, level and height profile of the ground under a road.
pub(crate) fn grading_ui(ui: &mut egui::Ui, g: &mut dz_core::world::RoadGrading, width: &mut f32, blend: &mut f32, designed: bool) {
    ui.columns(2, |cols| {
        cols[0].add(theme::ValueField::new(width, 1.0..=80.0).suffix(" m").inline_label(t("Width")));
        cols[1].add(theme::ValueField::new(&mut g.shoulder, 0.0..=12.0).suffix(" m").inline_label(t("Shoulder")));
    });
    theme::check_row(ui, &mut g.embankment, t("Embankments and cuttings"));
    if g.embankment {
        ui.columns(2, |cols| {
            cols[0].add(theme::ValueField::new(&mut g.fill_slope, 10.0..=70.0).suffix("°").inline_label(t("Embankment slope")));
            cols[1].add(theme::ValueField::new(&mut g.cut_slope, 10.0..=80.0).suffix("°").inline_label(t("Cutting slope")));
        });
        ui.columns(2, |cols| {
            cols[0].add(theme::ValueField::new(&mut g.max_bank, 2.0..=200.0).suffix(" m").inline_label(t("Bank reach")));
            cols[1].add(theme::ValueField::new(&mut g.ditch_depth, 0.0..=4.0).suffix(" m").inline_label(t("Ditch depth")));
        });
        if g.ditch_depth > 0.0 {
            theme::slider_field(ui, &t("Ditch width"), theme::ValueField::new(&mut g.ditch_width, 0.5..=8.0).suffix(" m"));
        }
    } else {
        theme::slider_field(ui, &t("Blend"), theme::ValueField::new(blend, 0.0..=120.0).suffix(" m"));
    }
    if designed {
        about(ui, &t("Heights along this route follow its grade, cut and fill limits. Change them in the route settings and fit again."));
    } else {
        ui.columns(2, |cols| {
            cols[0].add(theme::ValueField::new(&mut g.smooth, 0.0..=200.0).inline_label(t("Height smoothing")));
            cols[1].add(theme::ValueField::new(&mut g.max_grade, 0.0..=30.0).suffix("%").inline_label(t("Max. climb %")));
        });
    }
    theme::slider_field(ui, &t("Raise the bed"), theme::ValueField::new(&mut g.raise, -6.0..=12.0).suffix(" m"));
}

/// Raises or lowers the whole map.
fn terrain_level(app: &mut App, ui: &mut egui::Ui) {
    let Some([low, high]) = app.doc.as_ref().map(|d| d.height_range) else { return };
    let pal = theme::pal();
    let badge = format!("{low:.0}..{high:.0} m");
    theme::section_badge(ui, &icons::with(icons::MOUNTAINS, &t("Raise or lower the terrain")), false, Some((&badge, pal.text_dim)), |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        theme::card(ui, pal.warn.gamma_multiply(0.6), |ui| {
            ui.label(RichText::new(t("It is written into the terrain itself, not laid over it like a terrain modifier. You can undo it only until the project is closed.")).small().color(pal.warn));
        });
        theme::slider_field(ui, &t("Change by"), crate::theme::ValueField::new(&mut app.sculpt.level_by, 0.1..=2000.0).suffix(" m"));
        let by = app.sculpt.level_by;
        let tip = |by: f32| tf("The lowest point will be at {0} m and the highest at {1} m.", &[&format!("{:.1}", low + by), &format!("{:.1}", high + by)]);
        let mut go = None;
        ui.add_enabled_ui(app.task.is_none(), |ui| {
            ui.columns(2, |c| {
                if c[0].add_sized([c[0].available_width(), 24.0], egui::Button::new(icons::with(icons::ARROW_UP, &t("Raise")))).on_hover_text(tip(by)).clicked() { go = Some(by); }
                if c[1].add_sized([c[1].available_width(), 24.0], egui::Button::new(icons::with(icons::ARROW_DOWN, &t("Lower")))).on_hover_text(tip(-by)).clicked() { go = Some(-by); }
            });
        });
        if let Some(by) = go { app.shift_terrain(by); }
    });
}

fn sculpt_mode(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let ground_locked = app.ground_locked();
    if ground_locked {
        app.hole_tool = true;
    }
    // 1. COMPACT 5x2 SCULPT TOOL GRID + CONTEXTUAL TOOL PARAMS (no redundant top section header!)
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 6 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        use crate::tool_icons::Glyph as G;
        let tools = [
            (SculptTool::Raise, G::Raise, "Raise", "Raises the ground under the brush."),
            (SculptTool::Lower, G::Lower, "Lower", "Lowers the ground under the brush."),
            (SculptTool::Smooth, G::Smooth, "Smooth", "Evens out bumps and edges."),
            (SculptTool::Flatten, G::Flatten, "Flatten", "Levels the ground to the height where the stroke starts."),
            (SculptTool::Noise, G::Noise, "Noise", "Roughens the ground with random bumps."),
            (SculptTool::Ramp, G::Ramp, "Ramp", "An even slope from where the stroke starts to the cursor."),
            (SculptTool::SetHeight, G::SetHeight, "Set height", "Paints the ground to a height copied from the map: right click or Alt+click the terrain to copy it."),
            (SculptTool::HydraulicErosion, G::Rain, "Rain", "Hydraulic erosion: rain washes gullies into the slopes under the brush and lays what it carries below them. Strength sets how hard it rains."),
            (SculptTool::ThermalErosion, G::Slide, "Landslide", "Thermal erosion: ground steeper than the slope limit slides down under the brush. Strength sets how fast."),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            let opacity = ui.opacity();
            if ground_locked { ui.set_opacity(opacity * 0.4); }
            for (tool, icon, name, what) in tools {
                if crate::tool_icons::tile(ui, app.sculpt.tool == tool && !app.hole_tool, icon, &t(name), t(what)).clicked() && !ground_locked { app.sculpt.tool = tool; app.hole_tool = false; }
            }
            ui.set_opacity(opacity);
            if crate::tool_icons::tile(ui, app.hole_tool, G::Holes, &t("Holes"), t("Paints the cells the game does not draw, for entrances under the ground.")).clicked() && !ground_locked { app.hole_tool = !app.hole_tool; }
        });
        if !app.hole_tool && app.sculpt.tool == SculptTool::HydraulicErosion {
            ui.columns(2, |cols| {
                cols[0].add(theme::ValueField::new(&mut app.sculpt.erode, 0.05..=0.9).inline_label(t("Erosion rate")));
                cols[1].add(theme::ValueField::new(&mut app.sculpt.deposit, 0.05..=0.9).inline_label(t("Deposition")));
            });
        }
        if !app.hole_tool && app.sculpt.tool == SculptTool::ThermalErosion {
            theme::slider_field(ui, &t("Slope limit"), theme::ValueField::new(&mut app.sculpt.talus, 10.0..=70.0).suffix("°"));
        }
        if !app.hole_tool && app.sculpt.tool == SculptTool::SetHeight {
            let mut height = app.sculpt.height.unwrap_or(0.0);
            if theme::slider_field(ui, &t("Copied height"), crate::theme::ValueField::new(&mut height, -500.0..=5000.0).suffix(" m")).changed() {
                app.sculpt.height = Some(height);
            }
            if app.sculpt.height.is_none() {
                theme::card(ui, pal.border, |ui| {
                    ui.label(RichText::new(icons::with(icons::EYEDROPPER, &t("Nothing copied yet"))).small().color(pal.text_dim));
                });
            }
        }
    });
    if app.hole_tool {
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 8 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some(d) = &app.doc {
                let any = !d.world.holes.is_empty();
                theme::card(ui, if any { pal.accent.gamma_multiply(0.7) } else { pal.border }, |ui| {
                    let mut job = egui::text::LayoutJob::default();
                    job.append(icons::GRID_FOUR, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: if any { pal.accent } else { pal.text_dim }, ..Default::default() });
                    job.append(&tf("{0} cells", &[&d.world.holes.len().to_string()]), 6.0, egui::TextFormat { font_id: icons::strong(12.5), color: if any { pal.text_bright } else { pal.text_dim }, ..Default::default() });
                    ui.label(job);
                });
            }
            // Cut | Eraser mode plate (matches Place tab's segmented plate style)
            egui::Frame::new()
                .fill(pal.plate)
                .stroke(egui::Stroke::new(1.0_f32, pal.border))
                .corner_radius(egui::CornerRadius::same(theme::round().widget))
                .inner_margin(egui::Margin::same(2))
                .show(ui, |ui| {
                    ui.columns(2, |cols| {
                        let mode_btn = |ui: &mut egui::Ui, on: bool, icon: &str, label: &str, tip: &str| -> bool {
                            let (fill, text_col) = if on {
                                (pal.toggle_on, pal.toggle_on_text)
                            } else {
                                (Color32::TRANSPARENT, pal.text_dim)
                            };
                            let b = egui::Button::new(RichText::new(icons::with(icon, label)).color(text_col))
                                .fill(fill)
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(egui::CornerRadius::same(theme::round().widget.saturating_sub(1)))
                                .min_size(vec2(ui.available_width(), 24.0));
                            ui.add(b).on_hover_text(tip).clicked()
                        };
                        if mode_btn(&mut cols[0], !app.hole_erase, icons::GRID_FOUR, &t("Cut holes"), &t("Cut holes in the terrain.")) {
                            app.hole_erase = false;
                        }
                        if mode_btn(&mut cols[1], app.hole_erase, icons::ERASER, &t("Eraser"), &t("Restore previously cut terrain hole cells.")) {
                            app.hole_erase = true;
                        }
                    });
                });
            theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut app.hole_radius, 0.5..=100.0).logarithmic(true).suffix(" m"))
                .on_hover_text(t("Objects under the terrain need the underground flag, and holes cost performance."));
            theme::check_row(ui, &mut app.hole_show_grid, &t("Show cell grid"))
                .on_hover_text(t("Shows the terrain cell grid while cutting or restoring holes."));
        });
        crate::ground_ui::panel(app, ui);
        let hint_text = if app.hole_erase { "Cut holes instead" } else { "Remove the holes" };
        shortcuts(ui, |ui| brush_hints(app, ui, Some(hint_text), false, false, false));
        return;
    }

    // 2. COMPACT BRUSH CONTROLS (exact same tip+spray strip as Paint + 1-col inline sliders)
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 8 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let tip_act = crate::brushes::tip_and_spray_bar(ui, &mut app.brushes, &mut app.sculpt.shape, &mut app.sculpt.picture, &mut app.sculpt.spray, &mut app.sculpt.spray_density);
        if let crate::brushes::TipAction::Problems(p) = tip_act {
            for e in p { app.error(e); }
        }
        theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut app.sculpt.radius, 2.0..=3000.0).logarithmic(true).suffix(" m"));
        slider(ui, &t("Strength"), &mut app.sculpt.strength, 0.5..=200.0, true);
        slider(ui, &t("Falloff"), &mut app.sculpt.falloff, 0.0..=1.0, false);
        slider(ui, &t("Edge noise"), &mut app.sculpt.noise, 0.0..=1.0, false);
    });

    // 3. STAMPS + COLLAPSIBLE TERRAIN LEVEL & RESOLUTION
    crate::stamps_ui::panel(app, ui);
    terrain_level(app, ui);
    let cur = app.doc.as_ref().map(|d| (d.world.meta.terrain_size, d.world.meta.terrain_cell, d.world.meta.size_m()));
    if let Some((cur_size, cur_cell, size_m)) = cur {
        let badge = format!("{cur_size} · {cur_cell:.2} m");
        theme::section_badge(ui, &icons::with(icons::GRID_FOUR, &t("Terrain resolution")), false, Some((&badge, pal.text_dim)), |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if !matches!(app.sculpt.resize_size, 512 | 1024 | 2048 | 4096) {
                app.sculpt.resize_size = cur_size;
            }
            let target_cell = size_m / app.sculpt.resize_size as f32;
            egui::ComboBox::from_id_salt("terrain_resize_target")
                .width(ui.available_width())
                .selected_text(format!("{} × {} ({:.2} m)", app.sculpt.resize_size, app.sculpt.resize_size, target_cell))
                .show_ui(ui, |ui| {
                    for n in [512u32, 1024, 2048, 4096] {
                        let c = size_m / n as f32;
                        if ui.selectable_value(&mut app.sculpt.resize_size, n, format!("{n} × {n} ({c:.2} m)")).changed() {
                            app.sculpt.resize_confirm = false;
                        }
                    }
                });
            theme::check_row(ui, &mut app.sculpt.resize_smooth, t("Smooth (bicubic)")).on_hover_text(t("Uses cubic interpolation when resampling; turn off for linear sampling of the existing triangles."));
            let same = app.sculpt.resize_size == cur_size;
            if app.sculpt.resize_confirm && !same {
                ui.columns(2, |c| {
                    if c[0].add_sized([c[0].available_width(), 24.0], egui::Button::new(RichText::new(t("Confirm resize")).color(pal.on_accent)).fill(pal.accent)).clicked() {
                        let (n, sm) = (app.sculpt.resize_size, app.sculpt.resize_smooth);
                        app.resize_terrain(n, sm);
                    }
                    if c[1].add_sized([c[1].available_width(), 24.0], egui::Button::new(t("Cancel"))).clicked() {
                        app.sculpt.resize_confirm = false;
                    }
                });
            } else {
                let w = ui.available_width();
                if ui.add_enabled(!same, egui::Button::new(t("Resize terrain grid")).min_size(vec2(w, 24.0)))
                    .on_hover_text(t("Keeps the map size in metres and reapplies terrain modifiers. Clears undo history — make a backup first."))
                    .clicked()
                {
                    app.sculpt.resize_confirm = true;
                }
            }
        });
    }
    let invert = (!matches!(app.sculpt.tool, SculptTool::HydraulicErosion | SculptTool::ThermalErosion)).then_some("Lower instead of raise");
    shortcuts(ui, |ui| brush_hints(app, ui, invert, true, true, true));
}

/// The surface layers in the Paint panel: compact list (default) or 4-column tile grid,
/// with quick search, game surface status, inline mask colour picker and hover material button.
fn layer_list(app: &mut App, ui: &mut egui::Ui) {
    let root = app.settings.tools.work_drive.clone();
    let grid_mode = app.settings.paint_layers_grid;
    let needle = app.paint.layer_search.trim().to_ascii_lowercase();
    let cat = app.surface_catalog.clone();
    let mut copy_in = None;
    let mut material = None;
    let mut delete = None;
    let Some(doc) = &mut app.doc else { return };
    let id = doc.world.meta.map_id.clone();
    let layers_len = doc.world.layers.len();
    let mut changed = false;
    let mut chosen = None;
    let mut recolour = None;
    let pal = theme::pal();
    let own_surfaces = &doc.world.meta.config.surfaces;
    let game_names: Vec<Option<String>> = doc.world.layers.iter().map(|l| {
        let (mine, game) = dz_core::surfaces::surface_of(&l.texture, own_surfaces, &cat);
        match (mine, game) {
            (Some(m), _) => Some(if m.replaces { m.base.clone() } else { m.name.clone() }),
            (None, Some(g)) => Some(g.class.clone()),
            (None, None) => None,
        }
    }).collect();

    egui::ScrollArea::vertical().id_salt("surface_tiles").max_height(280.0).auto_shrink([false, true]).show(ui, |ui| {
        if !grid_mode {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut shown_idx = 0usize;
            for (i, l) in doc.world.layers.iter_mut().enumerate() {
                let gname = game_names[i].as_deref();
                if !needle.is_empty()
                    && !l.name.to_ascii_lowercase().contains(&needle)
                    && !gname.is_some_and(|g| g.to_ascii_lowercase().contains(&needle))
                {
                    continue;
                }
                let selected = app.paint.layer == i;
                let row_h = 30.0;
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), egui::Sense::click());
                let row_hovered = resp.hovered() || ui.rect_contains_pointer(rect);
                if ui.is_rect_visible(rect) {
                    let p = ui.painter();
                    let bg = if selected {
                        pal.accent_soft
                    } else if row_hovered {
                        pal.row_hover
                    } else if shown_idx % 2 == 1 {
                        pal.row_alt
                    } else {
                        Color32::TRANSPARENT
                    };
                    let r = theme::round().widget as f32;
                    if bg != Color32::TRANSPARENT {
                        p.rect_filled(rect, r, bg);
                    }
                    if selected {
                        let bar = Rect::from_min_size(pos2(rect.left(), rect.top() + 4.0), vec2(3.0, rect.height() - 8.0));
                        p.rect_filled(bar, 1.5, pal.accent);
                    }
                    let thumb = Rect::from_min_size(pos2(rect.left() + 7.0, rect.center().y - 10.0), vec2(20.0, 20.0));
                    match app.layer_thumbs.get(i).and_then(|t| t.as_ref()) {
                        Some(tex) => { p.image(tex.id(), thumb, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                        None => {
                            let a = app.layer_averages.get(i).copied().unwrap_or([70, 70, 70]);
                            p.rect_filled(thumb, 3.0, Color32::from_rgb(a[0], a[1], a[2]));
                        }
                    }
                    p.rect_stroke(thumb, 3.0, egui::Stroke::new(1.0f32, pal.border), egui::StrokeKind::Inside);
                    let swatch = Rect::from_min_size(pos2(thumb.right() + 7.0, rect.center().y - 5.0), vec2(10.0, 10.0));
                    p.rect_filled(swatch, 2.0, Color32::from_rgb(l.color[0], l.color[1], l.color[2]));
                    p.rect_stroke(swatch, 2.0, egui::Stroke::new(1.0f32, Color32::from_black_alpha(200)), egui::StrokeKind::Outside);

                    let right_edge = rect.right() - 6.0;
                    let code_w = 24.0;
                    let mat_rect = Rect::from_center_size(pos2(right_edge - 10.0, rect.center().y), vec2(20.0, 20.0));
                    if row_hovered {
                        let mat_resp = ui.interact(mat_rect, ui.id().with(("layer_mat", i)), egui::Sense::click());
                        if mat_resp.hovered() {
                            p.rect_filled(mat_rect, theme::round().row as f32, pal.hover);
                        }
                        p.text(mat_rect.center(), egui::Align2::CENTER_CENTER, icons::SLIDERS_HORIZONTAL, egui::FontId::proportional(13.0), pal.text_bright);
                        if mat_resp.on_hover_text(t("Material...")).clicked() {
                            material = Some(i);
                        }
                    } else {
                        let code_col = if selected { pal.selected_note } else { pal.text_dim };
                        p.text(pos2(right_edge, rect.center().y), egui::Align2::RIGHT_CENTER, format!("L{i:02}"), egui::FontId::monospace(10.0), code_col);
                    }
                    let (g_text, g_col) = match gname {
                        Some(g) => (g.to_string(), if selected { pal.selected_note } else { pal.text_dim }),
                        None => (t("none"), pal.warn),
                    };
                    let mut g_job = egui::text::LayoutJob::simple_singleline(g_text, egui::FontId::proportional(10.5), g_col);
                    g_job.wrap = egui::text::TextWrapping::truncate_at_width(82.0);
                    let g_galley = p.layout_job(g_job);
                    let g_x = right_edge - code_w - 6.0 - g_galley.size().x;
                    p.galley(pos2(g_x, rect.center().y - g_galley.size().y * 0.5), g_galley, g_col);

                    let name_x = swatch.right() + 7.0;
                    let name_avail = (g_x - 6.0 - name_x).max(24.0);
                    let name_font = if selected { icons::strong(12.5) } else { egui::FontId::proportional(12.5) };
                    let name_col = if selected { pal.selected_text } else { pal.text_bright };
                    let mut n_job = egui::text::LayoutJob::simple_singleline(l.name.clone(), name_font, name_col);
                    n_job.wrap = egui::text::TextWrapping::truncate_at_width(name_avail);
                    let n_galley = p.layout_job(n_job);
                    p.galley(pos2(name_x, rect.center().y - n_galley.size().y * 0.5), n_galley, name_col);
                }
                let swatch = Rect::from_min_size(pos2(rect.left() + 34.0, rect.center().y - 5.0), vec2(10.0, 10.0));
                let swatch_id = ui.id().with(("layer_swatch", i));
                let swatch_resp = ui.interact(swatch.expand(2.0), swatch_id, egui::Sense::click()).on_hover_text(t("Mask colour"));
                if swatch_resp.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(swatch_id));
                }
                egui::popup_below_widget(ui, swatch_id, &swatch_resp, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                    let mut c = Color32::from_rgb(l.color[0], l.color[1], l.color[2]);
                    if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
                        recolour = Some((i, [c.r(), c.g(), c.b()]));
                    }
                });

                let resp = resp.on_hover_text(format!("{}\n{}\n{}\n{}", l.name, l.texture, l.material, t("Right click: colour and material of the surface")));
                if resp.clicked() && !swatch_resp.clicked() && material != Some(i) {
                    chosen = Some(i);
                }
                resp.context_menu(|ui| {
                    ui.label(RichText::new(&l.name).strong());
                    if ui.button(icons::with(icons::PAINT_BRUSH, &t("Material..."))).on_hover_text(t("Its textures, relief, repeats and lighting (.rvmat)")).clicked() {
                        material = Some(i);
                        ui.close_menu();
                    }
                    if ui.add_enabled(layers_len > 1, egui::Button::new(icons::with(icons::TRASH, &t("Delete layer...")))).clicked() {
                        delete = Some(i);
                        ui.close_menu();
                    }
                    let lower = l.texture.to_ascii_lowercase();
                    if !lower.starts_with("dz\\") && !lower.starts_with(&format!("{}\\", id.to_ascii_lowercase())) && ui.button(t("Copy the textures into the map")).on_hover_text(t("Into the map's folder of surfaces, which the build packs")).clicked() {
                        copy_in = Some(i);
                        ui.close_menu();
                    }
                    let mut title = egui::text::LayoutJob::default();
                    title.append("\u{25a0}", 0.0, egui::TextFormat { font_id: egui::FontId::proportional(14.0), color: Color32::from_rgb(l.color[0], l.color[1], l.color[2]), ..Default::default() });
                    title.append(&t("Mask colour"), 6.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: pal.text, ..Default::default() });
                    ui.menu_button(title, |ui| {
                        let mut c = Color32::from_rgb(l.color[0], l.color[1], l.color[2]);
                        if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
                            recolour = Some((i, [c.r(), c.g(), c.b()]));
                        }
                    });
                });
                shown_idx += 1;
            }
        } else {
            let avail = (ui.available_width() - 4.0).max(64.0);
            let per_row = ((avail + 6.0) / 68.0).floor().max(1.0);
            let side = ((avail + 6.0) / per_row - 6.0).floor().clamp(48.0, 78.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (i, l) in doc.world.layers.iter_mut().enumerate() {
                    let gname = game_names[i].as_deref();
                    if !needle.is_empty()
                        && !l.name.to_ascii_lowercase().contains(&needle)
                        && !gname.is_some_and(|g| g.to_ascii_lowercase().contains(&needle))
                    {
                        continue;
                    }
                    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), egui::Sense::click());
                    let selected = app.paint.layer == i;
                    let p = ui.painter();
                    let r = 4.0;
                    match app.layer_thumbs.get(i).and_then(|t| t.as_ref()) {
                        Some(tex) => { p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                        None => {
                            let a = app.layer_averages.get(i).copied().unwrap_or([70, 70, 70]);
                            p.rect_filled(rect, r, Color32::from_rgb(a[0], a[1], a[2]));
                        }
                    }
                    let scrim = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 18.0), rect.max);
                    p.rect_filled(scrim, egui::CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }, Color32::from_black_alpha(175));
                    let mut n_job = egui::text::LayoutJob::simple_singleline(l.name.clone(), egui::FontId::proportional(10.5), Color32::WHITE);
                    n_job.wrap = egui::text::TextWrapping::truncate_at_width(side - 6.0);
                    let n_galley = p.layout_job(n_job);
                    p.galley(pos2(rect.center().x - n_galley.size().x * 0.5, scrim.center().y - n_galley.size().y * 0.5), n_galley, Color32::WHITE);
                    let mark = Rect::from_min_size(pos2(rect.right() - 13.0, rect.top() + 3.0), vec2(10.0, 10.0));
                    p.rect_filled(mark, 2.0, Color32::from_rgb(l.color[0], l.color[1], l.color[2]));
                    p.rect_stroke(mark, 2.0, egui::Stroke::new(1.0f32, Color32::BLACK), egui::StrokeKind::Outside);
                    if selected || resp.hovered() {
                        let badge = Rect::from_min_size(pos2(rect.left() + 3.0, rect.top() + 3.0), vec2(23.0, 12.0));
                        p.rect_filled(badge, 2.0, Color32::from_black_alpha(165));
                        p.text(badge.center(), egui::Align2::CENTER_CENTER, format!("L{i:02}"), egui::FontId::proportional(9.5), Color32::WHITE);
                    }
                    let stroke = if selected {
                        egui::Stroke::new(2.0f32, pal.accent)
                    } else if resp.hovered() {
                        egui::Stroke::new(1.0f32, pal.hover_edge)
                    } else {
                        egui::Stroke::new(1.0f32, pal.border)
                    };
                    p.rect_stroke(rect, r, stroke, egui::StrokeKind::Inside);

                    let resp = resp.on_hover_text(format!("{}\n{}\n{}\n{}", l.name, l.texture, l.material, t("Right click: colour and material of the surface")));
                    if resp.clicked() { chosen = Some(i); }
                    resp.context_menu(|ui| {
                        ui.label(RichText::new(&l.name).strong());
                        if ui.button(icons::with(icons::PAINT_BRUSH, &t("Material..."))).on_hover_text(t("Its textures, relief, repeats and lighting (.rvmat)")).clicked() {
                            material = Some(i);
                            ui.close_menu();
                        }
                        if ui.add_enabled(layers_len > 1, egui::Button::new(icons::with(icons::TRASH, &t("Delete layer...")))).clicked() {
                            delete = Some(i);
                            ui.close_menu();
                        }
                        let lower = l.texture.to_ascii_lowercase();
                        if !lower.starts_with("dz\\") && !lower.starts_with(&format!("{}\\", id.to_ascii_lowercase())) && ui.button(t("Copy the textures into the map")).on_hover_text(t("Into the map's folder of surfaces, which the build packs")).clicked() {
                            copy_in = Some(i);
                            ui.close_menu();
                        }
                        let mut title = egui::text::LayoutJob::default();
                        title.append("\u{25a0}", 0.0, egui::TextFormat { font_id: egui::FontId::proportional(14.0), color: Color32::from_rgb(l.color[0], l.color[1], l.color[2]), ..Default::default() });
                        title.append(&t("Mask colour"), 6.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: pal.text, ..Default::default() });
                        ui.menu_button(title, |ui| {
                            let mut c = Color32::from_rgb(l.color[0], l.color[1], l.color[2]);
                            if egui::color_picker::color_picker_color32(ui, &mut c, egui::color_picker::Alpha::Opaque) {
                                recolour = Some((i, [c.r(), c.g(), c.b()]));
                            }
                        });
                    });
                }
            });
        }
    });
    if let Some(i) = chosen { app.paint.layer = i; }
    if let Some((i, c)) = recolour { app.set_layer_colour(i, c); }
    let Some(doc) = &mut app.doc else { return };
    if let Some(i) = copy_in {
        let source = root.join(doc.world.layers[i].texture.replace('\\', "/"));
        match dz_core::surfaces::import_layer_texture(&root, &id, &source) {
            Ok((texture, material)) => {
                let l = &mut doc.world.layers[i];
                (l.texture, l.material) = (texture, material);
                changed = true;
                app.reload_layer_textures();
            }
            Err(e) => app.error(format!("{}: {e:#}", t("The texture could not be copied into the map"))),
        }
    }
    if let Some(i) = material {
        crate::material_ui::open(app, i);
    }
    if let Some(i) = delete {
        app.dialog = Dialog::DeleteLayer { layer: i, into: if i == 0 { 1 } else { 0 } };
    }
    let Some(doc) = &mut app.doc else { return };
    if changed {
        doc.history.revision += 1;
        app.push_palette();
    }
}

/// Menu of the surfaces of the game, with a search, that adds one as a layer.
fn add_layer_menu(app: &mut App, ui: &mut egui::Ui, label: &str) {
    let surfaces = app.surfaces.clone();
    ui.menu_button(label, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let id = ui.make_persistent_id("surface_search");
        let mut search: String = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
        ui.add(egui::TextEdit::singleline(&mut search).hint_text(t("Search...")).desired_width(240.0));
        ui.data_mut(|d| d.insert_temp(id, search.clone()));
        let needle = search.to_ascii_lowercase();
        if surfaces.is_empty() {
            ui.weak(t("No surfaces of the game were found on the work drive"));
        }
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for s in surfaces.iter().filter(|s| needle.is_empty() || s.contains(&needle)) {
                let name = s.rsplit('\\').next().unwrap_or(s).trim_end_matches("_ca.paa").to_string();
                let folder = s.split('\\').nth(1).unwrap_or("");
                if ui.button(format!("{name}   ({folder})")).on_hover_text(s).clicked() {
                    add_surface_layer(app, name, s.clone(), s.replace("_ca.paa", ".rvmat"));
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        if ui.button(t("From a file...")).on_hover_text(t("A colour texture (_ca or _co) of the map's own surface, from anywhere: it is copied into the map's folder with its relief and material")).clicked() {
            ui.close_menu();
            let root = app.settings.tools.work_drive.clone();
            if let Some(f) = rfd::FileDialog::new().add_filter(t("Textures and images"), &["paa", "png", "tga", "jpg", "jpeg", "bmp", "tif"]).set_directory(&root).pick_file() {
                add_texture_layer(app, &f);
            }
        }
    });
}

/// Adds a layer of a colour texture chosen anywhere: those of the game stay where they are,
/// others are copied into the map's folder of surfaces with their material. Returns the
/// layer's texture.
pub(crate) fn add_texture_layer(app: &mut App, file: &std::path::Path) -> Option<String> {
    let root = app.settings.tools.work_drive.clone();
    let id = app.doc.as_ref()?.world.meta.map_id.clone();
    let vanilla = file.strip_prefix(&root).ok().filter(|r| r.components().next().is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("dz")));
    let (texture, material) = match vanilla {
        Some(rel) => {
            let texture = rel.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
            let stem = dz_core::surfaces::layer_stem(&texture);
            let dir = texture.rsplit_once('\\').map_or(String::new(), |d| format!("{}\\", d.0));
            (texture, format!("{dir}{stem}.rvmat"))
        }
        None => match dz_core::surfaces::import_layer_texture(&root, &id, file) {
            Ok(v) => v,
            Err(e) => {
                app.error(format!("{}: {e:#}", t("The texture could not be copied into the map")));
                return None;
            }
        },
    };
    let name = dz_core::surfaces::layer_stem(&texture);
    add_surface_layer(app, name, texture.clone(), material);
    Some(texture)
}

/// What is wrong with the layers as a whole: colours the mask cannot tell apart, with a button
/// that gives each layer one of its own, and layers that are one surface in the game.
fn layer_warnings(app: &mut App, ui: &mut egui::Ui) {
    let Some(d) = &app.doc else { return };
    let layers = &d.world.layers;
    let same_colour = layers.iter().enumerate().filter(|(i, l)| layers[..*i].iter().any(|o| o.color == l.color)).count();
    let twins: Vec<String> = dz_core::world::shared_textures(layers).iter().map(|g| g.iter().map(|i| layers[*i].name.clone()).collect::<Vec<_>>().join(" = ")).collect();
    if same_colour == 0 && twins.is_empty() {
        return;
    }
    ui.add_space(4.0);
    let mut fix = false;
    theme::card(ui, theme::pal().warn.gamma_multiply(0.8), |ui| {
        if same_colour > 0 {
            ui.label(RichText::new(tf("{0} layers have the colour of another layer", &[&same_colour.to_string()])).small().color(theme::pal().warn));
            fix = ui.button(t("Give each layer a colour of its own")).on_hover_text(t("The mask of the map tells the surfaces apart by their colours. Only the colours change, the painted ground stays.")).clicked();
        }
        if !twins.is_empty() {
            ui.label(RichText::new(t("Layers with the same texture:")).small().color(theme::pal().warn))
                .on_hover_text(t("The game knows a surface by its texture, so it sees these layers as one surface. Generators and forests take the first of them."));
            for g in &twins {
                ui.add(egui::Label::new(RichText::new(g).small()).wrap());
            }
        }
    });
    if fix {
        let Some(d) = &mut app.doc else { return };
        let before = d.world.layers.clone();
        if dz_core::world::separate_layer_colours(&mut d.world.layers) > 0 {
            d.history.push(t("Give each layer a colour of its own"), dz_core::edit::Change::SurfaceLayers(before));
            app.push_palette();
        }
    }
}

pub(crate) fn add_surface_layer(app: &mut App, name: String, texture: String, material: String) {
    let Some(d) = &mut app.doc else { return };
    let Some(n) = d.world.add_surface_layer(name, texture, material) else {
        app.warn(t("A project holds at most 255 surfaces"));
        return;
    };
    d.history.revision += 1;
    app.paint.layer = n;
    app.push_palette();
    app.reload_layer_textures();
}

fn paint_mode(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let names: Vec<String> = app.doc.as_ref().map(|d| d.world.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
    let layer = app.paint.layer;
    let has_layer = layer < names.len();

    // 1. HERO CARD: active layer texture + mask colour + game surface status + Material & Eyedropper
    let mut colour = app.doc.as_ref().and_then(|d| d.world.layers.get(layer)).map(|l| l.color);
    let before = colour;
    let shared = colour.is_some_and(|c| app.doc.as_ref().is_some_and(|d| d.world.layers.iter().enumerate().any(|(i, l)| i != layer && l.color == c)));
    let twin = app.doc.as_ref().and_then(|d| dz_core::world::shared_textures(&d.world.layers).into_iter().find(|g| g.contains(&layer)))
        .map(|g| g.iter().filter(|i| **i != layer).filter_map(|i| names.get(*i).cloned()).collect::<Vec<_>>().join(", "));
    let game_info: Option<(Option<usize>, Option<String>)> = app.doc.as_ref().and_then(|d| {
        let l = d.world.layers.get(layer)?;
        let own = &d.world.meta.config.surfaces;
        let (mine, game) = dz_core::surfaces::surface_of(&l.texture, own, &app.surface_catalog);
        let mine_idx = mine.and_then(|m| own.iter().position(|o| std::ptr::eq(o, m)));
        let label = match (mine, game) {
            (Some(m), _) => Some(if m.replaces { m.base.clone() } else { m.name.clone() }),
            (None, Some(g)) => Some(g.class.clone()),
            (None, None) => None,
        };
        Some((mine_idx, label))
    });
    let unmapped_surface = matches!(game_info, Some((None, None)));
    let mut click_surface_link = false;

    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 6 }).show(ui, |ui| {
        let border = if shared || unmapped_surface { pal.warn.gamma_multiply(0.75) } else { pal.border };
        egui::Frame::new()
            .fill(pal.card)
            .stroke(egui::Stroke::new(1.0f32, border))
            .corner_radius(theme::round().window)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 44.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (thumb, _) = ui.allocate_exact_size(vec2(44.0, 44.0), egui::Sense::hover());
                    if ui.is_rect_visible(thumb) {
                        let p = ui.painter();
                        match app.layer_thumbs.get(layer).and_then(|t| t.as_ref()) {
                            Some(tex) => { p.image(tex.id(), thumb, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                            None => {
                                let a = app.layer_averages.get(layer).copied().unwrap_or([70, 70, 70]);
                                p.rect_filled(thumb, 4.0, Color32::from_rgb(a[0], a[1], a[2]));
                            }
                        }
                        p.rect_stroke(thumb, 4.0, egui::Stroke::new(1.0f32, pal.border), egui::StrokeKind::Inside);
                        if let Some(c) = colour {
                            let dot = Rect::from_min_size(pos2(thumb.right() - 14.0, thumb.top() + 3.0), vec2(11.0, 11.0));
                            p.rect_filled(dot, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
                            p.rect_stroke(dot, 2.0, egui::Stroke::new(1.0f32, Color32::BLACK), egui::StrokeKind::Outside);
                        }
                        if has_layer {
                            let badge = Rect::from_min_size(pos2(thumb.left() + 2.0, thumb.bottom() - 14.0), vec2(24.0, 12.0));
                            p.rect_filled(badge, 2.0, Color32::from_black_alpha(180));
                            p.text(badge.center(), egui::Align2::CENTER_CENTER, format!("L{layer:02}"), egui::FontId::proportional(9.5), Color32::WHITE);
                        }
                    }
                    if let Some(c) = colour.as_mut() {
                        let dot = Rect::from_min_size(pos2(thumb.right() - 15.0, thumb.top() + 2.0), vec2(13.0, 13.0));
                        let pid = ui.id().with("hero_mask_color");
                        let dr = ui.interact(dot, pid, egui::Sense::click()).on_hover_text(t("Mask colour"));
                        if dr.clicked() { ui.memory_mut(|m| m.toggle_popup(pid)); }
                        egui::popup_below_widget(ui, pid, &dr, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                            let mut col = Color32::from_rgb(c[0], c[1], c[2]);
                            if egui::color_picker::color_picker_color32(ui, &mut col, egui::color_picker::Alpha::Opaque) {
                                *c = [col.r(), col.g(), col.b()];
                            }
                        });
                    }

                    let actions_w = 60.0;
                    let center_w = (ui.available_width() - actions_w - 8.0).max(60.0);
                    ui.allocate_ui_with_layout(vec2(center_w, 36.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        match names.get(layer) {
                            Some(n) => {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.add(egui::Label::new(RichText::new(n).font(icons::strong(13.5)).color(pal.text_bright)).truncate());
                                    if shared {
                                        ui.colored_label(pal.warn, icons::WARNING)
                                            .on_hover_text(t("Another layer has this colour"));
                                    } else if let Some(tw) = &twin {
                                        ui.colored_label(pal.warn, icons::WARNING)
                                            .on_hover_text(tf("Same texture as {0}", &[tw]));
                                    }
                                });
                                let (s_text, s_col) = match &game_info {
                                    Some((_, Some(cls))) => (format!("{}  {cls} ↗", icons::FOOTPRINTS), pal.text_dim),
                                    Some((_, None)) => (format!("{}  {}", icons::FOOTPRINTS, t("No game surface — create")), pal.warn),
                                    None => (String::new(), pal.text_dim),
                                };
                                if !s_text.is_empty() {
                                    let link = ui.add(
                                        egui::Label::new(RichText::new(s_text).size(11.0).color(s_col))
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                    ).on_hover_cursor(egui::CursorIcon::PointingHand)
                                     .on_hover_text(t("Surfaces in the game"));
                                    if link.clicked() { click_surface_link = true; }
                                }
                            }
                            None => { ui.label(RichText::new(t("Choose a surface below")).color(pal.text_dim)); }
                        }
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let eye_btn = egui::Button::new(RichText::new(icons::EYEDROPPER).size(14.0).color(if app.paint.picking { pal.on_accent } else { pal.text }))
                            .fill(if app.paint.picking { pal.accent } else { pal.section })
                            .stroke(egui::Stroke::new(1.0f32, if app.paint.picking { pal.accent } else { pal.border }))
                            .min_size(vec2(28.0, 28.0));
                        if ui.add(eye_btn).on_hover_text(format!("{}\n{}", t("Eyedropper"), t("Takes the surface under the cursor."))).clicked() {
                            app.paint.picking = !app.paint.picking;
                        }
                        let mat_btn = egui::Button::new(RichText::new(icons::SLIDERS_HORIZONTAL).size(14.0).color(pal.text))
                            .fill(pal.section)
                            .stroke(egui::Stroke::new(1.0f32, pal.border))
                            .min_size(vec2(28.0, 28.0));
                        if ui.add_enabled(has_layer, mat_btn).on_hover_text(t("Its textures, relief, repeats and lighting (.rvmat)")).clicked() {
                            crate::material_ui::open(app, layer);
                        }
                    });
                });
            });
    });
    if colour != before {
        if let Some(c) = colour { app.set_layer_colour(layer, c); }
    }
    if click_surface_link {
        if let Some((Some(idx), _)) = game_info {
            app.surface_edit = Some(idx);
        } else if let Some((None, None)) = game_info {
            if let Some(d) = &mut app.doc {
                if let Some(l) = d.world.layers.get(layer) {
                    let s = crate::surfaces_ui::new_for_layer(&l.texture, "en_grass1");
                    d.world.meta.config.surfaces.push(s);
                    app.surface_edit = Some(d.world.meta.config.surfaces.len() - 1);
                    d.history.revision += 1;
                }
            }
        } else {
            let id = ui.make_persistent_id(icons::with(icons::FOOTPRINTS, &t("Surfaces in the game")));
            let mut st = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            st.set_open(true);
            st.store(ui.ctx());
        }
    }

    // 2. COMPACT BRUSH CONTROLS (1-column inline sliders by default, matching prototype)
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 8 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let tip_act = crate::brushes::tip_and_spray_bar(ui, &mut app.brushes, &mut app.paint.shape, &mut app.paint.picture, &mut app.paint.spray, &mut app.paint.spray_density);
        if let crate::brushes::TipAction::Problems(p) = tip_act {
            for e in p { app.error(e); }
        }
        theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut app.paint.radius, 0.5..=2000.0).logarithmic(true).suffix(" m"));
        theme::slider_field(ui, &t("Edge noise"), theme::ValueField::new(&mut app.paint.scatter, 0.0..=0.8));

        let cond_count = crate::brush_ground::active_count(&app.paint.conditions);
        let cond_label = if cond_count > 0 { format!("{} · {cond_count}", t("Conditions")) } else { t("Conditions") };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let cond_w = ui.fonts(|f| f.layout_no_wrap(format!("{}  {cond_label}", icons::FUNNEL), egui::FontId::proportional(11.5), pal.text).size().x) + 18.0;
            let pick_w = (ui.available_width() - cond_w - 6.0).max(80.0);
            let pics: Vec<_> = app.layer_thumbs.iter().map(|t| t.as_ref().map(|t| t.id())).collect();
            theme::surface_pick(ui, "only_on", &mut app.paint.only_on, Some((None, t("On: Any"))), &names, &pics, |i, _| Some(i), pick_w);
            let cond_active = cond_count > 0 || app.paint.conditions_open;
            if theme::pill_toggle(ui, cond_active, Some(icons::FUNNEL), &cond_label, vec2(cond_w, 24.0))
                .on_hover_text(t("Paint only where"))
                .clicked()
            {
                app.paint.conditions_open = !app.paint.conditions_open;
            }
        });
        if app.paint.conditions_open {
            theme::card(ui, pal.border, |ui| {
                let mut conditions = std::mem::take(&mut app.paint.conditions);
                crate::brush_ground::conditions(app, ui, &mut conditions);
                if !conditions.is_empty() {
                    theme::slider_field(ui, &t("Ragged edges"), theme::ValueField::new(&mut conditions.edge_noise, 0.0..=50.0).suffix(" m"));
                }
                app.paint.conditions = conditions;
            });
        }

        ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mod_on = app.paint.into_modifier;
            let mut mod_job = egui::text::LayoutJob::default();
            mod_job.append("●", 0.0, egui::TextFormat { font_id: egui::FontId::proportional(9.0), color: if mod_on { pal.accent } else { pal.text_dim }, valign: egui::Align::Center, ..Default::default() });
            mod_job.append(&t("Modifier"), 5.0, egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: if mod_on { pal.toggle_on_text } else { pal.text }, valign: egui::Align::Center, ..Default::default() });
            let mod_btn = egui::Button::new(mod_job)
                .fill(if mod_on { pal.toggle_on } else { pal.section })
                .stroke(egui::Stroke::new(1.0f32, if mod_on { pal.accent.gamma_multiply(0.55) } else { pal.border }))
                .corner_radius(theme::round().widget)
                .min_size(vec2(0.0, 24.0));
            if ui.add(mod_btn)
                .on_hover_text(t("Strokes go into a mask modifier, which can be hidden, erased from or deleted, and which merges cleanly in team work when each person paints in their own. Off: strokes go straight onto the mask, under the modifiers."))
                .clicked()
            {
                app.paint.into_modifier = !app.paint.into_modifier;
            }
            let target_name = app.doc.as_ref().and_then(|d| app.paint.target.and_then(|id| d.world.mask_mods.modifiers.iter().find(|m| m.id == id && m.kind == dz_core::maskmod::MaskKind::Strokes)).map(|m| m.name.clone()));
            let box_w = ui.available_width().max(40.0);
            let (rect, _) = ui.allocate_exact_size(vec2(box_w, 24.0), egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                ui.painter().rect(rect, theme::round().widget, pal.card, egui::Stroke::new(1.0f32, pal.border), egui::StrokeKind::Inside);
            }
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(7.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let shown = if !app.paint.into_modifier {
                t("Directly on mask")
            } else {
                target_name.clone().unwrap_or_else(|| t("A new modifier"))
            };
            let col = if app.paint.into_modifier && target_name.is_some() { pal.text_bright } else { pal.text_dim };
            let has_new_btn = app.paint.into_modifier && target_name.is_some();
            inner.add(egui::Label::new(RichText::new(shown).size(11.5).color(col)).truncate());
            if has_new_btn {
                inner.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(icons::PLUS).size(11.0).color(pal.text_dim)).frame(false).min_size(vec2(16.0, 16.0)))
                        .on_hover_text(t("The next stroke starts a new modifier"))
                        .clicked()
                    {
                        app.paint.target = None;
                    }
                });
            }
        });
    });

    // 3. SURFACE LAYERS HEADER BAR WITH INLINE ACTIONS + LIST / GRID
    {
        let rect = ui.available_rect_before_wrap();
        let (bar, _) = ui.allocate_exact_size(vec2(rect.width(), 26.0), egui::Sense::hover());
        let clip = ui.clip_rect();
        let wide = if bar.left() - clip.left() <= 10.0 && clip.right() - bar.right() <= 10.0 { Rect::from_x_y_ranges(clip.x_range(), bar.y_range()) } else { bar };
        let p = ui.painter();
        p.rect_filled(wide, 0.0, pal.section);
        p.hline(wide.x_range(), bar.top(), egui::Stroke::new(1.0f32, pal.strip));
        p.hline(wide.x_range(), bar.bottom() - 0.5, egui::Stroke::new(1.0f32, pal.strip));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        child.spacing_mut().item_spacing.x = 4.0;
        let mut title_job = egui::text::LayoutJob::default();
        title_job.append(icons::STACK, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: pal.text_dim, ..Default::default() });
        title_job.append(&t("Layers"), 5.0, egui::TextFormat { font_id: icons::strong(12.5), color: pal.text_bright, ..Default::default() });
        title_job.append(&format!("({})", names.len()), 5.0, egui::TextFormat { font_id: egui::FontId::proportional(11.0), color: pal.text_dim, ..Default::default() });
        child.label(title_job);
        child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().button_padding = vec2(5.0, 1.0);
                add_layer_menu(app, ui, &format!("{} {}", icons::PLUS, t("Add")));
            });
            let tile_on = app.paint.tile_debug;
            let tile_btn = egui::Button::new(RichText::new(icons::GRID_FOUR).size(12.5).color(if tile_on { pal.on_accent } else { pal.text_dim }))
                .fill(if tile_on { pal.accent } else { Color32::TRANSPARENT })
                .stroke(egui::Stroke::NONE)
                .min_size(vec2(22.0, 20.0));
            if ui.add(tile_btn)
                .on_hover_text(format!("{}\n{}", t("Show the texture tile under the brush"), t("The brush will not add a surface to a tile that already has as many as the project allows.")))
                .clicked()
            {
                app.paint.tile_debug = !app.paint.tile_debug;
            }
            let search_on = app.paint.layer_search_open || !app.paint.layer_search.is_empty();
            let search_btn = egui::Button::new(RichText::new(icons::MAGNIFYING_GLASS).size(12.5).color(if search_on { pal.toggle_on_text } else { pal.text_dim }))
                .fill(if search_on { pal.accent_soft } else { Color32::TRANSPARENT })
                .stroke(egui::Stroke::NONE)
                .min_size(vec2(22.0, 20.0));
            if ui.add(search_btn).on_hover_text(t("Filter layers")).clicked() {
                app.paint.layer_search_open = !app.paint.layer_search_open;
                if !app.paint.layer_search_open { app.paint.layer_search.clear(); }
            }
            let view_icon = if app.settings.paint_layers_grid { icons::LIST } else { icons::SQUARES_FOUR };
            let view_btn = egui::Button::new(RichText::new(view_icon).size(12.5).color(pal.text_dim))
                .fill(Color32::TRANSPARENT)
                .stroke(egui::Stroke::NONE)
                .min_size(vec2(22.0, 20.0));
            if ui.add(view_btn).on_hover_text(t("Switch between list and tiles")).clicked() {
                app.settings.paint_layers_grid = !app.settings.paint_layers_grid;
                app.settings.save();
            }
        });
    }
    egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 6, top: 6, bottom: 8 }).show(ui, |ui| {
        if app.paint.layer_search_open {
            let w = ui.available_width();
            theme::search_field(ui, &mut app.paint.layer_search, &t("Search..."), w);
            ui.add_space(4.0);
        }
        layer_list(app, ui);
        layer_warnings(app, ui);
    });

    // 4. COLLAPSIBLE SECONDARY SECTIONS
    crate::surfaces_ui::panel(app, ui);
    crate::satellite::classify_section(app, ui);
    crate::maskmods::panel(app, ui);
    shortcuts(ui, |ui| {
        let pick = app.settings.keys.hold(Hold::Pick).name().to_string();
        brush_hints(app, ui, app.paint.into_modifier.then_some("Erase from the chosen modifier"), false, false, true);
        key_hints(ui, &[(format!("{pick}+{}", t("click")), t("Take the surface under the cursor"))]);
    });
}

fn place_mode(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let eraser_on = app.place.eraser.on;
    let preset = app.place.preset.and_then(|id| app.object_preset(id)).map(|p| app.object_preset_name(p));
    let (badge_icon, badge_text, active) = if eraser_on {
        (icons::ERASER, t("Object eraser"), true)
    } else {
        match (&preset, &app.place.model) {
            (Some(p), _) => (icons::PACKAGE, p.clone(), true),
            (None, Some(m)) => (icons::CUBE, m.rsplit('\\').next().unwrap_or(m).to_string(), true),
            (None, None) => (icons::TREE_EVERGREEN, t("Choose a model in the Content Browser"), false),
        }
    };

    // 1. HERO CARD
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 6 }).show(ui, |ui| {
        let stroke = if eraser_on { pal.warn.gamma_multiply(0.75) } else if active { pal.accent.gamma_multiply(0.75) } else { pal.border };
        egui::Frame::new()
            .fill(pal.card)
            .stroke(egui::Stroke::new(1.0f32, stroke))
            .corner_radius(theme::round().window)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
                    if ui.is_rect_visible(icon_rect) {
                        let p = ui.painter();
                        let (bg, col) = if eraser_on {
                            (pal.warn_soft, pal.warn)
                        } else if active {
                            (pal.toggle_on, pal.toggle_on_text)
                        } else {
                            (pal.section, pal.text_dim)
                        };
                        p.rect_filled(icon_rect, theme::round().widget as f32, bg);
                        p.text(icon_rect.center(), egui::Align2::CENTER_CENTER, badge_icon, egui::FontId::proportional(15.0), col);
                    }
                    ui.add(egui::Label::new(RichText::new(&badge_text).font(icons::strong(13.0)).color(if active { pal.text_bright } else { pal.text_dim })).truncate())
                        .on_hover_text(t("Click on the terrain to place it; models can also be dragged onto the map."));
                });
            });
    });

    // 2. UNIFIED 3-MODE PLATE: One | Brush | Eraser + contextual controls
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 8 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let cur_mode = if app.place.eraser.on { 2u8 } else if app.place.brush { 1 } else { 0 };
        egui::Frame::new()
            .fill(pal.plate)
            .stroke(egui::Stroke::new(1.0f32, pal.plate_edge))
            .corner_radius(theme::round().widget)
            .inner_margin(egui::Margin::same(2))
            .show(ui, |ui| {
                ui.columns(3, |cols| {
                    let mode_btn = |ui: &mut egui::Ui, on: bool, icon: &str, text: &str, tip: &str| -> bool {
                        let w = ui.available_width();
                        let b = egui::Button::new(RichText::new(icons::with(icon, text)).size(11.5).color(if on { pal.on_accent } else { pal.text }))
                            .fill(if on { pal.accent } else { Color32::TRANSPARENT })
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(theme::round().row)
                            .min_size(vec2(w, 22.0));
                        ui.add(b).on_hover_text(tip).clicked()
                    };
                    if mode_btn(&mut cols[0], cur_mode == 0, icons::CURSOR_CLICK, &t("Single"), &t("Places one")) {
                        app.place.eraser.on = false;
                        app.place.brush = false;
                    }
                    if mode_btn(&mut cols[1], cur_mode == 1, icons::PAINT_BRUSH, &t("Brush"), &t("Hold the button to paint objects.")) {
                        app.place.eraser.on = false;
                        app.place.brush = true;
                    }
                    let eraser_tip = format!("{}\n{}", app.settings.keys.tip(Action::ObjectEraser), t("While it is on, the button takes objects off the map instead of placing objects."));
                    if mode_btn(&mut cols[2], cur_mode == 2, icons::ERASER, &t("Eraser"), &eraser_tip) {
                        app.place.eraser.on = true;
                    }
                });
            });

        if app.place.eraser.on {
            // Mode C: Object Eraser
            let e = &mut app.place.eraser;
            theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut e.radius, 0.5..=500.0).logarithmic(true).suffix(" m"));
            let mut pct = e.share * 100.0;
            if theme::slider_field(ui, &t("Share taken away"), theme::ValueField::new(&mut pct, 2.0..=100.0).suffix(" %"))
                .on_hover_text(t("100 % takes away everything under the brush. Less thins the objects out: each object is weighed once a stroke."))
                .changed()
            {
                e.share = pct / 100.0;
            }
            theme::check_row(ui, &mut e.same_model, t("Only the model under the brush")).on_hover_text(t("The stroke takes away only objects of the model nearest the middle of the brush where it began."));
            let game_map = app.doc.as_ref().is_some_and(|d| d.world.meta.game_map.is_some());
            let e = &mut app.place.eraser;
            if game_map {
                theme::check_row(ui, &mut e.game, t("Hide objects of the game")).on_hover_text(t("The brush hides the objects of the game under it on the server, with the DayZ Editor Loader, instead of taking your own objects away. With the invert key it shows hidden ones again: turn on the layer of hidden objects first."));
            }
            let game = game_map && e.game;
            if !game {
                theme::check_row(ui, &mut e.keep_owned, t("Keep objects of roads and generators")).on_hover_text(t("Objects made by a road or a generator stay. They would come back when it is made again."));
            }
            shortcuts(ui, |ui| brush_hints(app, ui, game.then_some("Show on the server again"), false, true, false));
            return;
        }

        // Preset slot + multi-model pool notice
        let items = crate::library_ui::preset_items(app);
        let (thumbs, selected) = (app.thumbs.handle(), app.browser.presets().first().copied());
        crate::library_ui::object_preset_slot(ui, &t("Object preset"), "place_preset", &mut app.place.preset, &items, &thumbs, selected);
        let pool = app.place.pool.len();
        if app.place.preset.is_none() && pool > 1 && app.place.model.as_ref().is_some_and(|m| app.place.pool.contains(m)) {
            theme::card(ui, pal.border, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(t("Only one")).min_size(vec2(0.0, 22.0))).clicked() { app.place.pool.clear(); }
                        ui.add(egui::Label::new(RichText::new(tf("One of the {0} models selected in the Content Browser is placed at random.", &[&pool.to_string()])).small().color(pal.text_dim)).wrap());
                    });
                });
            });
        }

        if !app.place.brush {
            let snap_key = app.settings.keys.text(Action::TogglePlaceOnSurface);
            let mut tip = t("Clicks in the 3D view place the object on the roof, floor or deck under the cursor instead of on the terrain.");
            if !snap_key.is_empty() {
                tip.push_str(&format!(" ({snap_key})"));
            }
            theme::check_row(ui, &mut app.place.snap_surface, t("Place on top of objects"))
                .on_hover_text(tip);
        } else {
            ui.columns(2, |cols| {
                cols[0].add(theme::ValueField::new(&mut app.place.brush_radius, 1.0..=300.0).logarithmic(true).suffix(" m").inline_label(t("Radius")));
                cols[1].add(theme::ValueField::new(&mut app.place.brush_spacing, 0.3..=60.0).logarithmic(true).suffix(" m").inline_label(t("Spacing")));
            });
            ui.columns(2, |cols| {
                cols[0].add(theme::ValueField::new(&mut app.place.brush_density, 0.0..=40.0).inline_label(t("Density"))
                    .custom_formatter(|v, _| if v <= 0.0 { t("no limit") } else { format!("{v:.1}") })
                    .custom_parser(|s| s.trim().parse::<f64>().ok()))
                    .on_hover_text(t("Objects put in 100 m² of the zone you paint while the button is held. Holding still adds nothing."));
                cols[1].add(theme::ValueField::new(&mut app.place.brush_max_slope, 5.0..=90.0).inline_label(t("Max slope"))
                    .custom_formatter(|v, _| if v >= 90.0 { t("any") } else { format!("{v:.0}°") })
                    .custom_parser(|s| s.trim().trim_end_matches('°').trim().replace(',', ".").parse::<f64>().ok()))
                    .on_hover_text(t("The brush leaves out ground steeper than this, as the forest generator does. 90 places on any slope."));
            });
            let room = 115.0 / (app.place.brush_spacing * app.place.brush_spacing).max(0.09);
            if app.place.brush_density > room {
                theme::card(ui, pal.warn.gamma_multiply(0.75), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(pal.warn, icons::WARNING);
                        ui.add(egui::Label::new(RichText::new(tf("The spacing leaves room for about {0} per 100 m²", &[&format!("{room:.1}")])).small().color(pal.warn)).wrap());
                    });
                });
            }
            theme::check_row(ui, &mut app.place.brush_avoid, t("Skip spots taken by other objects")).on_hover_text(t("Leaves out the places where buildings and other larger objects stand, so nothing is put inside them."));
        }
    });

    // 3. ROTATION AND SIZE
    let own_preset = app.place.preset.and_then(|id| app.library.objects.iter().position(|p| p.id == id));
    let built_in_preset = if own_preset.is_none() {
        app.place.preset.and_then(|id| app.built_in_objects.iter().find(|p| p.id == id)).cloned()
    } else {
        None
    };
    let (mut random, mut align, mut lo, mut hi) = match (own_preset, &built_in_preset) {
        (Some(i), _) => { let p = &app.library.objects[i]; (p.random_yaw, p.align, p.scale_min, p.scale_max) }
        (None, Some(p)) => (p.random_yaw, p.align, p.scale_min, p.scale_max),
        (None, None) => (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max),
    };
    let rot_badge = if random && !app.place.turned { format!("{} · {lo:.2}", t("Random")) } else { format!("{:.0}° · {lo:.2}", app.place.yaw) };
    theme::section_badge(ui, &icons::with(icons::ARROWS_CLOCKWISE, &t("Rotation and size")), true, Some((&rot_badge, pal.text_dim)), |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let random_now = random && !app.place.turned;
        let mut ticked = random_now;
        ui.add_enabled_ui(built_in_preset.is_none() || app.place.turned, |ui| {
            theme::check_row(ui, &mut ticked, t("Random rotation"));
        });
        if ticked != random_now {
            if ticked { app.place.turned = false; }
            random = ticked;
        }
        if !(random && !app.place.turned) {
            let mut yaw = app.place.yaw;
            let field = theme::ValueField::new(&mut yaw, 0.0..=360.0).step_by(0.1).inline_label(t("Rotation"))
                .custom_formatter(|v, _| format!("{v:.1}°"))
                .custom_parser(|s| s.trim().trim_end_matches('°').trim().replace(',', ".").parse::<f64>().ok());
            if ui.add(field).on_hover_text(tf("The turn objects are placed with. Hold Shift and move the mouse in the view to turn the object before placing it; {0} as well turns it slowly.", &[app.settings.keys.hold(Hold::Precise).name()])).changed() {
                app.place.yaw = yaw.rem_euclid(360.0);
            }
        }
        ui.add_enabled_ui(built_in_preset.is_none(), |ui| {
            theme::check_row(ui, &mut align, t("Align to slope"));
            let tip = t("Each placed object gets a random size in this range.");
            ui.columns(2, |c| {
                c[0].add(theme::ValueField::new(&mut lo, 0.1..=4.0).step_by(0.01).inline_label(t("Scale from"))).on_hover_text(&tip);
                c[1].add(theme::ValueField::new(&mut hi, 0.1..=4.0).step_by(0.01).inline_label(t("Scale to"))).on_hover_text(&tip);
            });
        });
        if hi < lo { hi = lo; }
        match (own_preset, built_in_preset.is_some()) {
            (Some(i), _) => {
                let p = &mut app.library.objects[i];
                if (p.random_yaw, p.align, p.scale_min, p.scale_max) != (random, align, lo, hi) {
                    (p.random_yaw, p.align, p.scale_min, p.scale_max) = (random, align, lo, hi);
                    app.lib_dirty = true;
                }
            }
            (None, true) => {}
            (None, false) => (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max) = (random, align, lo, hi),
        }
    });

    // 4. TERRAIN UNDER OBJECTS (collapsed with On/Off badge)
    if !app.ground_locked() {
        let pad_badge = if app.place.auto_pad { format!("{} · {:.1} m", t("On"), app.place.pad_falloff) } else { t("Off") };
        let pad_col = if app.place.auto_pad { pal.toggle_on_text } else { pal.text_dim };
        theme::section_badge(ui, &icons::with(icons::STACK, &t("Terrain under objects")), false, Some((&pad_badge, pad_col)), |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            theme::check_row(ui, &mut app.place.auto_pad, t("Level the ground when placing"));
            theme::slider_field(ui, &t("Blend"), theme::ValueField::new(&mut app.place.pad_falloff, 0.0..=60.0).suffix(" m"));
        });
    }
    if app.place.brush {
        shortcuts(ui, |ui| brush_hints(app, ui, Some("Remove objects"), false, true, false));
    } else {
        shortcuts(ui, |ui| {
            let k = &app.settings.keys;
            key_hints(ui, &[
                (k.hold(Hold::Precise).name().to_string(), t("Move and turn slowly")),
                ("Shift".to_string(), t("Hold and move the mouse to turn the object; a click places it")),
                (format!("Shift+{}", k.hold(Hold::Precise).name()), t("Turn it slowly")),
                (format!("Shift+{}", k.hold(Hold::AngleSnap).name()), t("Turn it by angle steps")),
                (k.text(Action::ToggleObjectSnap), t(Action::ToggleObjectSnap.name())),
            ]);
        });
    }
}

/// The Forest tab: active preset Hero Card, compact brush, Forest Presets (List/Grid) right
/// below the brush, and collapsible accordions for On the map & advanced generator options.
fn forest_mode(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let active_preset = app.forest_tool.preset().map(str::to_string);
    let seed = app.forest_tool.gen.project.seed;

    // 1. HERO CARD: Active forest preset + Seed reroll
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 6 }).show(ui, |ui| {
        let has = active_preset.is_some();
        egui::Frame::new()
            .fill(pal.card)
            .stroke(egui::Stroke::new(1.0f32, if has { pal.accent.gamma_multiply(0.7) } else { pal.border }))
            .corner_radius(theme::round().window)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(32.0, 32.0), egui::Sense::hover());
                    if ui.is_rect_visible(icon_rect) {
                        let p = ui.painter();
                        p.rect_filled(icon_rect, theme::round().widget as f32, if has { pal.toggle_on } else { pal.section });
                        p.text(icon_rect.center(), egui::Align2::CENTER_CENTER, icons::TREE_EVERGREEN, egui::FontId::proportional(16.0), if has { pal.toggle_on_text } else { pal.text_dim });
                    }
                    let center_w = (ui.available_width() - 34.0).max(60.0);
                    ui.allocate_ui_with_layout(vec2(center_w, 34.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let title = active_preset.as_deref().map(str::to_string).unwrap_or_else(|| t("Choose a forest preset below"));
                        ui.add(egui::Label::new(RichText::new(title).font(icons::strong(13.0)).color(if has { pal.text_bright } else { pal.text_dim })).truncate());
                        ui.label(RichText::new(format!("{} {seed}", t("Seed"))).size(11.0).color(pal.text_dim));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let dice_btn = egui::Button::new(RichText::new(icons::DICE_FIVE).size(14.0).color(pal.text))
                            .fill(pal.section)
                            .stroke(egui::Stroke::new(1.0f32, pal.border))
                            .min_size(vec2(28.0, 28.0));
                        if ui.add(dice_btn).on_hover_text(t("New random seed")).clicked() {
                            app.forest_tool.gen.project.seed = app.forest_tool.gen.project.seed.wrapping_mul(1664525).wrapping_add(1013904223) % 100_000;
                        }
                    });
                });
            });
    });

    // 2. COMPACT FOREST BRUSH CONTROLS
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 8 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let f = &mut app.forest_tool;
        theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut f.radius, 1.0..=300.0).logarithmic(true).suffix(" m"));
        ui.columns(2, |cols| {
            cols[0].add(theme::ValueField::new(&mut f.spacing, 0.3..=60.0).logarithmic(true).suffix(" m").inline_label(t("Spacing")));
            cols[1].add(theme::ValueField::new(&mut f.density, 0.0..=40.0).inline_label(t("Density"))
                .custom_formatter(|v, _| if v <= 0.0 { t("no limit") } else { format!("{v:.1}") })
                .custom_parser(|s| s.trim().parse::<f64>().ok()))
                .on_hover_text(t("Trees put in 100 m² of the zone you paint while the button is held. Choosing a forest sets it from the trees per hectare of its preset."));
        });
        theme::check_row(ui, &mut f.avoid, t("Skip spots taken by other objects"))
            .on_hover_text(t("Leaves out the places where buildings and other larger objects stand, so nothing is put inside them."));
        if let Some(missing) = crate::forest_tool::forest_brush(app).map(|b| b.missing.len()).filter(|n| *n > 0) {
            theme::card(ui, pal.warn.gamma_multiply(0.75), |ui| {
                ui.label(RichText::new(tf("{0} trees of this forest were not found on the work drive and are left out.", &[&missing.to_string()])).small().color(pal.warn));
            });
        }
    });

    // 3. FOREST PRESETS (MOVED UP! List/Grid toggle + quick filter, matching Paint Layers!)
    let search_open_id = ui.make_persistent_id("forest_search_open");
    let search_text_id = ui.make_persistent_id("forest_search_text");
    let mut search_open: bool = ui.data(|d| d.get_temp(search_open_id).unwrap_or(false));
    let mut search_text: String = ui.data(|d| d.get_temp(search_text_id).unwrap_or_default());
    let total_presets = {
        let own: Vec<&str> = app.library.forest_presets.iter().map(|p| p.name.as_str()).collect();
        own.len() + dz_core::gen::forest_preset_names().into_iter().filter(|n| !own.contains(&n.as_str())).count()
    };
    {
        let rect = ui.available_rect_before_wrap();
        let (bar, _) = ui.allocate_exact_size(vec2(rect.width(), 26.0), egui::Sense::hover());
        let clip = ui.clip_rect();
        let wide = if bar.left() - clip.left() <= 10.0 && clip.right() - bar.right() <= 10.0 { Rect::from_x_y_ranges(clip.x_range(), bar.y_range()) } else { bar };
        let p = ui.painter();
        p.rect_filled(wide, 0.0, pal.section);
        p.hline(wide.x_range(), bar.top(), egui::Stroke::new(1.0f32, pal.strip));
        p.hline(wide.x_range(), bar.bottom() - 0.5, egui::Stroke::new(1.0f32, pal.strip));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let mut title_job = egui::text::LayoutJob::default();
        title_job.append(icons::TREE, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: pal.text_dim, ..Default::default() });
        title_job.append(&t("Forest presets"), 5.0, egui::TextFormat { font_id: icons::strong(12.5), color: pal.text_bright, ..Default::default() });
        title_job.append(&format!("({total_presets})"), 5.0, egui::TextFormat { font_id: egui::FontId::proportional(11.0), color: pal.text_dim, ..Default::default() });
        child.label(title_job).on_hover_text(t("Drag one onto a shape to grow a forest generator there; click one to paint with it."));
        child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let search_on = search_open || !search_text.is_empty();
            let search_btn = egui::Button::new(RichText::new(icons::MAGNIFYING_GLASS).size(12.5).color(if search_on { pal.toggle_on_text } else { pal.text_dim }))
                .fill(if search_on { pal.accent_soft } else { Color32::TRANSPARENT })
                .stroke(egui::Stroke::NONE)
                .min_size(vec2(22.0, 20.0));
            if ui.add(search_btn).on_hover_text(t("Filter presets")).clicked() {
                search_open = !search_open;
                if !search_open { search_text.clear(); }
            }
            let view_icon = if app.settings.forest_presets_grid { icons::LIST } else { icons::SQUARES_FOUR };
            let view_btn = egui::Button::new(RichText::new(view_icon).size(12.5).color(pal.text_dim))
                .fill(Color32::TRANSPARENT)
                .stroke(egui::Stroke::NONE)
                .min_size(vec2(22.0, 20.0));
            if ui.add(view_btn).on_hover_text(t("Switch between list and tiles")).clicked() {
                app.settings.forest_presets_grid = !app.settings.forest_presets_grid;
                app.settings.save();
            }
        });
    }
    egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 6, top: 6, bottom: 8 }).show(ui, |ui| {
        if search_open {
            let w = ui.available_width();
            theme::search_field(ui, &mut search_text, &t("Search..."), w);
            ui.add_space(4.0);
        }
        crate::asset_browser::forest_presets_view(app, ui, &search_text, app.settings.forest_presets_grid);
    });
    ui.data_mut(|d| {
        d.insert_temp(search_open_id, search_open);
        d.insert_temp(search_text_id, search_text);
    });

    // 4. COLLAPSIBLE ACCORDIONS: On the map + Forest brush advanced options
    let forests: Vec<(u64, String, &'static str, usize)> = app.doc.as_ref().map(|d| d.world.generators.iter().filter(|g| matches!(g.kind, dz_core::library::GeneratorKind::Forest(_))).map(|g| (g.id, g.name.clone(), g.kind.type_name(), g.objects.len())).collect()).unwrap_or_default();
    let total_trees: usize = forests.iter().map(|f| f.3).sum();
    let map_badge = if forests.is_empty() { t("none") } else { total_trees.to_string() };
    theme::section_badge(ui, &icons::with(icons::MAGIC_WAND, &tf("On the map ({0})", &[&forests.len().to_string()])), false, Some((&map_badge, pal.text_dim)), |ui| {
        if forests.is_empty() {
            about(ui, &t("No forest generators on the map yet."));
        } else {
            crate::library_ui::outliner_rows(app, ui, &forests, "");
        }
    });
    let opts_badge = app.forest_tool.gen.project.max_slope_deg.map(|s| format!("≤ {s:.0}°"));
    theme::section_badge(ui, &icons::with(icons::SLIDERS_HORIZONTAL, &t("Forest settings")), false, opts_badge.as_deref().map(|b| (b, pal.text_dim)), |ui| {
        crate::library_ui::forest_brush_options(app, ui);
    });
    shortcuts(ui, |ui| brush_hints(app, ui, Some("Remove trees"), false, true, false));
}

/// Keeps where the camera is as a saved view of the project.
pub(crate) fn keep_view(app: &mut App) {
    if let Some(d) = app.doc.as_mut() {
        let n = d.world.meta.views.len() + 1;
        let c = &app.camera;
        d.world.meta.views.push(dz_core::world::SavedView { name: tf("View {0}", &[&n.to_string()]), pos: c.pos, yaw: c.yaw, pitch: c.pitch });
        d.history.revision += 1;
    }
}

/// Takes the camera back to a saved view.
pub(crate) fn go_to_view(app: &mut App, view: &dz_core::world::SavedView) {
    app.camera.pos = view.pos;
    app.camera.yaw = view.yaw;
    app.camera.pitch = view.pitch;
    app.top_center = [view.pos[0], view.pos[2]];
}

/// Places of the camera kept in the project, to go back to.
fn saved_views_menu(app: &mut App, ui: &mut egui::Ui) {
    ui.add_enabled_ui(app.doc.is_some(), |ui| ui.menu_button(icons::with(icons::BOOKMARKS, &t("Saved views")), |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        if ui.button(icons::with(icons::BOOKMARK_SIMPLE, &t("Keep this view"))).clicked() {
            keep_view(app);
            ui.close_menu();
        }
        let views = app.doc.as_ref().map(|d| d.world.meta.views.clone()).unwrap_or_default();
        if !views.is_empty() { ui.separator(); }
        let mut remove = None;
        for (k, view) in views.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.button(&view.name).clicked() {
                    go_to_view(app, view);
                    ui.close_menu();
                }
                if ui.small_button(icons::TRASH).on_hover_text(t("Delete")).clicked() { remove = Some(k); }
            });
        }
        if let (Some(k), Some(d)) = (remove, app.doc.as_mut()) {
            d.world.meta.views.remove(k);
            d.history.revision += 1;
        }
    }));
}

/// How far from the camera the 3D view draws shapes, road lines and modifier markers; saved
/// with the settings at once.
fn shape_distance_row(app: &mut App, ui: &mut egui::Ui) {
    let before = app.settings.shape_draw_distance;
    theme::slider_field(ui, &t("3D view distance"), theme::ValueField::new(&mut app.settings.shape_draw_distance, 100.0..=crate::settings::SHAPE_DISTANCE_MAX).logarithmic(true).suffix(" m"))
        .on_hover_text(t("How far from the camera shapes, road lines and terrain modifier markers are drawn in the 3D view. Selected ones always show; at the largest value everything is drawn."));
    if app.settings.shape_draw_distance != before {
        app.settings.save();
    }
}

fn shapes_mode(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 6 }).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            use crate::tool_icons::Glyph as G;
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            for (tool, glyph, name, what) in [
                (ShapeTool::Edit, G::ShapeEdit, "Edit", "Click selects a shape. Drag a dot to move a point, a + to add one, the square to move the whole shape; right click or Delete removes a point."),
                (ShapeTool::Polygon, G::ShapePolygon, "Polygon", "A closed area, for forests, fields or places to keep free."),
                (ShapeTool::Polyline, G::ShapePolyline, "Polyline", "An open line, for roads, rivers, fences and power lines to follow."),
                (ShapeTool::Point, G::ShapePoint, "Point", "A single point; a click places it."),
            ] {
                if crate::tool_icons::tile(ui, app.shape.tool == tool, glyph, &t(name), t(what)).clicked() {
                    app.shape.tool = tool;
                    app.shape.points.clear();
                    app.shape.draw_heights.clear();
                }
            }
        });
        if !matches!(app.shape.tool, ShapeTool::Edit | ShapeTool::Point) {
            ui.add_space(4.0);
            let n = app.shape.points.len();
            let text = if n == 0 { t("Click on the map where the shape starts.") } else { tf("{0} points · Enter or a double click finishes · Backspace takes the last back · Esc cancels", &[&n.to_string()]) };
            theme::card(ui, if n > 0 { pal.accent.gamma_multiply(0.75) } else { pal.border }, |ui| {
                let mut job = egui::text::LayoutJob::default();
                job.append(icons::POLYGON, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: if n > 0 { pal.accent } else { pal.text_dim }, ..Default::default() });
                job.append(&text, 6.0, egui::TextFormat { font_id: egui::FontId::proportional(12.0), color: if n > 0 { pal.text_bright } else { pal.text }, ..Default::default() });
                ui.add(egui::Label::new(job).wrap());
            });
            ui.add_space(2.0);
            theme::check_row(ui, &mut app.shape.draw_spline, t("Smooth curve (spline)"))
                .on_hover_text(t("Draws a rounded Catmull-Rom curve through the points you place; edit only the control points afterwards."));
            if app.shape.draw_spline {
                theme::slider_field(ui, &t("Curve detail"), crate::theme::ValueField::new(&mut app.shape.spline_steps, 2..=24));
            }
            angle_snap_ui(app, ui);
        }
        ui.add_space(2.0);
        theme::check_row(ui, &mut app.shape.snap_to_ground, t("Place on ground"))
            .on_hover_text(t("When off, points keep a 3D height and can be sunk below the terrain for underground passages."));
        if !app.shape.snap_to_ground {
            theme::slider_field(ui, &t("Height offset m"), crate::theme::ValueField::new(&mut app.shape.draw_offset, -50.0..=50.0).suffix(" m"))
                .on_hover_text(t("Offset from the ground when placing new points (negative sinks below ground)."));
        }
        shape_distance_row(app, ui);
    });
    let sel_badge = match app.shape.selection.len() {
        0 => None,
        1 => app.doc.as_ref().and_then(|d| {
            let first = *app.shape.selection.iter().next()?;
            let s = d.world.shape_layers.get(first.0)?.shapes.get(first.1)?;
            let pts = s.edit_points().len();
            Some(tf("{0} pts", &[&pts.to_string()]))
        }),
        n => Some(n.to_string()),
    };
    theme::section_badge(ui, &icons::with(icons::POLYGON, &t("Selected shape")), true, sel_badge.as_deref().map(|b| (b, pal.text_dim)), |ui| shape_details(app, ui));
    let water_badge = format!("{:.2} · {:.0} m", app.shape.course_wetness, app.shape.course_length);
    theme::section_badge(ui, &icons::with(icons::WAVES, &t("Water courses from the terrain")), false, Some((&water_badge, pal.text_dim)), |ui| {
        ui.columns(2, |cols| {
            cols[0].add(crate::theme::ValueField::new(&mut app.shape.course_wetness, 0.3..=0.95).inline_label(t("Wetness")))
                .on_hover_text(t("How much water must gather for a course to start: higher gives fewer, larger ones."));
            cols[1].add(crate::theme::ValueField::new(&mut app.shape.course_length, 20.0..=5000.0).logarithmic(true).suffix(" m").inline_label(t("Shortest m")));
        });
        ui.add_space(4.0);
        let w = ui.available_width();
        let btn = egui::Button::new(RichText::new(icons::with(icons::WAVES, &t("Find water courses"))).color(pal.on_accent))
            .fill(pal.accent)
            .stroke(egui::Stroke::NONE)
            .min_size(vec2(w, 24.0));
        if ui.add(btn)
            .on_hover_text(t("Lines along which water runs down the terrain, in a new shape layer: drop the River or Stream generator on them. The Water flow shading of the view shows the same."))
            .clicked()
        {
            app.find_water_courses();
        }
    });
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 6 }).show(ui, |ui| {
        theme::button_columns(ui, 2, |c| {
            let w0 = c[0].available_width();
            if c[0].add(egui::Button::new(icons::with(icons::DOWNLOAD_SIMPLE, &t("Import..."))).min_size(vec2(w0, 24.0))).on_hover_text("SHP, TV4S").clicked() { app.import_shapes(); }
            let w1 = c[1].available_width();
            if c[1].add(egui::Button::new(icons::with(icons::UPLOAD_SIMPLE, &t("Export..."))).min_size(vec2(w1, 24.0))).on_hover_text("SHP").clicked() { app.export_shapes(); }
        });
    });
}

fn keypoints_mode(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 6 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let import_w = 88.0;
            let plate_w = (ui.available_width() - import_w - 6.0).max(110.0);
            egui::Frame::new()
                .fill(pal.plate)
                .stroke(egui::Stroke::new(1.0_f32, pal.border))
                .corner_radius(4)
                .inner_margin(egui::Margin::same(2))
                .show(ui, |ui| {
                    ui.set_width((plate_w - 6.0).max(100.0));
                    ui.columns(2, |cols| {
                        for (idx, (adding, label, tip)) in [
                            (false, icons::with(icons::CURSOR, &t("Edit")), "Click selects a key point. Drag moves it, Delete removes it."),
                            (true, icons::with(icons::PLUS, &t("Add")), "A click on the map adds a key point."),
                        ].into_iter().enumerate() {
                            let on = app.shape.keypoint_adding == adding;
                            let btn = egui::Button::new(RichText::new(label).size(11.5).color(if on { pal.on_accent } else { pal.text }))
                                .fill(if on { pal.accent } else { Color32::TRANSPARENT })
                                .stroke(egui::Stroke::NONE)
                                .min_size(vec2(cols[idx].available_width(), 20.0));
                            if cols[idx].add(btn).on_hover_text(t(tip)).clicked() {
                                app.shape.keypoint_adding = adding;
                            }
                        }
                    });
                });
            if ui.add(egui::Button::new(icons::with(icons::DOWNLOAD_SIMPLE, &t("Import..."))).min_size(vec2(import_w, 26.0)))
                .on_hover_text("TV4P, HPP")
                .clicked()
            {
                app.import_keypoints();
            }
        });
    });
    let total = app.doc.as_ref().map(|d| d.world.keypoints.len()).unwrap_or(0);
    let total_badge = total.to_string();
    theme::section_badge(ui, &icons::with(icons::LIST_BULLETS, &t("Key points")), true, Some((&total_badge, pal.text_dim)), |ui| keypoints_list_ui(app, ui));
    let sel_badge = app.shape.keypoint.and_then(|i| app.doc.as_ref()?.world.keypoints.get(i).map(|k| k.kind.clone()));
    theme::section_badge(ui, &icons::with(icons::CROSSHAIR, &t("Selected key point")), true, sel_badge.as_deref().map(|b| (b, pal.text_dim)), |ui| keypoint_details_ui(app, ui));
    let style_now = crate::sign_ui::style_now(app);
    let style_badge = crate::sign_ui::style_name(app, &style_now);
    theme::section_badge(ui, &icons::with(icons::SIGNPOST, &t("Place-name signs")), false, Some((&style_badge, pal.text_dim)), |ui| town_signs_ui(app, ui));
}

/// How the place-name signs look and which places get them; the planner shows it too.
pub(crate) fn town_sign_settings(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let mut s = app.settings.town_signs.clone();
    s.style = crate::sign_ui::style_now(app);
    let own = dz_core::road_net::kit::name_in(&s.style).map(str::to_string);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui.add(egui::Button::new(icons::with(icons::PLUS, &t("New..."))).min_size(vec2(0.0, 22.0)))
                .on_hover_text(t("Makes a style of your own, starting from the chosen one. It is kept in the library as a kit and can be shared."))
                .clicked()
            {
                crate::sign_ui::open_window(app, None, &s.style);
            }
            if own.is_some() && ui.add(egui::Button::new(t("Edit")).min_size(vec2(0.0, 22.0))).clicked() {
                crate::sign_ui::open_window(app, own.as_deref(), "");
            }
            let combo_w = (ui.available_width() - 4.0).max(80.0);
            egui::ComboBox::from_id_salt("town sign style").width(combo_w).selected_text(crate::sign_ui::style_name(app, &s.style)).show_ui(ui, |ui| {
                for (id, name) in dz_core::town_signs::styles() { ui.selectable_value(&mut s.style, id.to_string(), t(name)); }
                let own_list: Vec<String> = crate::kits_ui::kinds(app, "sign").into_iter().filter(|k| dz_core::road_net::kit::name_in(k).is_some()).collect();
                if !own_list.is_empty() { ui.separator(); }
                for k in own_list { let name = crate::kits_ui::kind_name(app, &k); ui.selectable_value(&mut s.style, k, name); }
            }).response.on_hover_text(t("By the letters: names in Latin letters get the signs of Livonia, names in Cyrillic those of Chernarus."));
        });
    });
    ui.add_space(2.0);
    egui::Frame::new()
        .fill(pal.plate)
        .stroke(egui::Stroke::new(1.0_f32, pal.border))
        .corner_radius(4)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.columns(3, |cols| {
                for (idx, (val, label, tip)) in [
                    (&mut s.cities, t("Cities"), "NameCityCapital, NameCity"),
                    (&mut s.villages, t("Villages"), "NameVillage"),
                    (&mut s.local, t("Local places"), "NameLocal"),
                ].into_iter().enumerate() {
                    let on = *val;
                    let w = (cols[idx].available_width() - 2.0).max(40.0);
                    let btn = egui::Button::new(RichText::new(label).size(11.0).color(if on { pal.text_bright } else { pal.text_dim }))
                        .fill(if on { pal.toggle_on } else { Color32::TRANSPARENT })
                        .stroke(egui::Stroke::NONE)
                        .min_size(vec2(w, 22.0));
                    if cols[idx].add(btn).on_hover_text(tip).clicked() {
                        *val = !*val;
                    }
                }
            });
        });
    ui.add_space(2.0);
    theme::check_row(ui, &mut s.leaving, t("Signs for those who leave"));
    theme::check_row(ui, &mut s.dirt_roads, t("On dirt roads too")).on_hover_text(t("Off, dirt and gravel roads get signs only where no paved road leads out of the place."));
    if s != app.settings.town_signs {
        app.settings.town_signs = s;
        app.settings.save();
    }
}

/// The signs with the names of places at the roads into them.
fn town_signs_ui(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    town_sign_settings(app, ui);
    let s = app.settings.town_signs.clone();
    ui.add_space(4.0);
    let any = app.doc.as_ref().is_some_and(|d| d.world.keypoints.iter().any(|k| s.takes(k)));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let right_w = 28.0 + 4.0 + 28.0;
        let gen_w = (ui.available_width() - right_w - 4.0).max(90.0);
        let gen_btn = egui::Button::new(RichText::new(icons::with(icons::SIGNPOST, &t("Generate signs"))).color(if any { pal.on_accent } else { pal.text_dim }))
            .fill(if any { pal.accent } else { pal.well })
            .stroke(egui::Stroke::NONE)
            .min_size(vec2(gen_w, 24.0));
        if ui.add_enabled(any, gen_btn)
            .on_hover_text(t("Signs generated before are replaced. Those placed by hand stay, and a road that has them gets no more."))
            .on_disabled_hover_text(t("There are no key points of the chosen kinds."))
            .clicked()
        {
            app.make_town_signs(None);
        }
        if ui.add_enabled(any, egui::Button::new(icons::CUBE).min_size(vec2(28.0, 24.0)))
            .on_hover_text(t("Makes the signs without placing them and shows them in the Content Browser, to place them by hand."))
            .on_disabled_hover_text(t("There are no key points of the chosen kinds."))
            .clicked()
        {
            app.make_sign_models(None);
        }
        if ui.add(egui::Button::new(RichText::new(icons::TRASH).color(pal.danger)).min_size(vec2(28.0, 24.0)))
            .on_hover_text(t("Remove generated signs"))
            .clicked()
        {
            app.remove_town_signs(None);
        }
    });
    let unused = app.doc.as_ref().map_or(0, |d| dz_core::town_signs::unused(&d.world));
    if unused > 0 {
        ui.add_space(2.0);
        let w = ui.available_width();
        if ui.add(egui::Button::new(icons::with(icons::BROOM, &t("Delete unused sign models"))).min_size(vec2(w, 24.0)))
            .on_hover_text(t("Deletes the models made without placing them that nothing on the map uses."))
            .clicked()
        {
            app.drop_sign_models();
        }
    }
}

/// Filterable list of map key points styled with native `theme::list_row` widgets.
fn keypoints_list_ui(app: &mut App, ui: &mut egui::Ui) {
    ui.add(egui::TextEdit::singleline(&mut app.shape.keypoint_filter)
        .hint_text(format!("{} {}", icons::MAGNIFYING_GLASS, t("Search...")))
        .desired_width(f32::INFINITY));
    ui.add_space(2.0);
    let filter = app.shape.keypoint_filter.to_lowercase();
    let Some(doc) = &app.doc else { return };
    let items: Vec<(usize, String, String, bool, f32, f32)> = doc.world.keypoints.iter().enumerate()
        .filter(|(_, k)| k.name.to_lowercase().contains(&filter) || k.text.to_lowercase().contains(&filter) || k.kind.to_lowercase().contains(&filter))
        .map(|(i, k)| (i, k.name.clone(), k.kind.clone(), k.show, k.x, k.z))
        .collect();
    let has_selected = app.shape.keypoint.is_some_and(|i| i < doc.world.keypoints.len());
    let max_h = if has_selected { 170.0 } else { (ui.available_height() - 120.0).clamp(160.0, 380.0) };
    let mut jump: Option<(f32, f32)> = None;
    egui::ScrollArea::vertical().id_salt("keypoints").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
        for (i, name, kind, show, x, z) in items {
            let tint = if show { theme::pal().kind_point } else { theme::pal().text_dim };
            let r = theme::list_row(ui, app.shape.keypoint == Some(i), icons::MAP_PIN, tint, name.as_str(), &kind);
            if r.clicked() { app.shape.keypoint = Some(i); }
            if r.double_clicked() { jump = Some((x, z)); }
        }
    });
    if let Some((x, z)) = jump {
        let ground = app.doc.as_ref().map(|d| d.world.height.sample(x, z)).unwrap_or(0.0);
        app.camera.pos = [x, ground + 80.0, z - 120.0];
        app.camera.look_at([x, ground, z]);
        app.top_center = [x, z];
    }
}

/// Selected key point inspector styled with native `theme` rows, `ValueField`, and `vector_row`.
fn keypoint_details_ui(app: &mut App, ui: &mut egui::Ui) {
    use dz_core::keypoints::TYPES;
    let pal = theme::pal();
    let Some(i) = app.shape.keypoint.filter(|i| app.doc.as_ref().is_some_and(|d| *i < d.world.keypoints.len())) else {
        app.shape.keypoint = None;
        ui.weak(t("Nothing selected"));
        return;
    };
    let mut jump: Option<(f32, f32)> = None;
    let mut delete = false;
    let mut signs = false; let mut models = false;
    {
        let doc = app.doc.as_mut().unwrap();
        let mut k = doc.world.keypoints[i].clone();
        let (kx, kz) = (k.x, k.z);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let name_w = (ui.available_width() - 56.0).max(90.0);
            ui.add_sized([name_w, 22.0], egui::TextEdit::singleline(&mut k.name).hint_text(t("Name")));
            if ui.add(egui::Button::new(icons::CROSSHAIR).min_size(vec2(24.0, 22.0))).on_hover_text(t("Go to")).clicked() {
                jump = Some((kx, kz));
            }
            if ui.add(egui::Button::new(RichText::new(icons::TRASH).color(pal.danger)).min_size(vec2(24.0, 22.0))).on_hover_text(t("Delete")).clicked() {
                delete = true;
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let half = ((ui.available_width() - 32.0) * 0.5).max(70.0);
            egui::ComboBox::from_id_salt("keypoint type").width(half).selected_text(k.kind.clone()).show_ui(ui, |ui| {
                for n in TYPES { ui.selectable_value(&mut k.kind, n.to_string(), n); }
            });
            ui.add_sized([half, 22.0], egui::TextEdit::singleline(&mut k.text).hint_text(t("Text")));
            let eye_ic = if k.show { icons::EYE } else { icons::EYE_SLASH };
            let eye_btn = egui::Button::new(RichText::new(eye_ic).color(if k.show { pal.text_bright } else { pal.text_dim }))
                .fill(if k.show { pal.toggle_on } else { pal.well })
                .min_size(vec2(24.0, 22.0));
            if ui.add(eye_btn).on_hover_text(t("Show on map")).clicked() {
                k.show = !k.show;
            }
        });
        theme::vector_row(ui, &t("Position"), &mut [
            (&mut k.x, 1.0, theme::AXIS[0], "X".into()),
            (&mut k.z, 1.0, theme::AXIS[2], "Y".into()),
        ]);
        theme::slider_field(ui, &t("Angle"), theme::ValueField::new(&mut k.angle, -360.0..=360.0).step_by(0.5).suffix("°"));
        ui.columns(2, |cols| {
            cols[0].add(theme::ValueField::new(&mut k.width, 0.0..=5000.0).step_by(1.0).suffix(" m").inline_label(t("Width")));
            cols[1].add(theme::ValueField::new(&mut k.height, 0.0..=5000.0).step_by(1.0).suffix(" m").inline_label(t("Height")));
        });
        theme::subsection(ui, &t("Properties"), !k.properties.trim().is_empty(), |ui| {
            ui.add(egui::TextEdit::multiline(&mut k.properties).desired_rows(3).desired_width(f32::INFINITY));
        });
        if dz_core::keypoints::is_town(&k.kind) || dz_core::keypoints::tb_kind(&k.kind) == "NameLocal" {
            ui.add_space(4.0);
            theme::button_columns(ui, 2, |cols| {
                let w0 = cols[0].available_width();
                signs = cols[0].add(egui::Button::new(icons::with(icons::SIGNPOST, &t("Signs of this place"))).min_size(vec2(w0, 24.0)))
                    .on_hover_text(t("Puts the signs with its name at the roads into this place. Those it had are replaced."))
                    .clicked();
                let w1 = cols[1].available_width();
                models = cols[1].add(egui::Button::new(icons::with(icons::CUBE, &t("Models of its signs only"))).min_size(vec2(w1, 24.0)))
                    .on_hover_text(t("Makes the signs without placing them and shows them in the Content Browser, to place them by hand."))
                    .clicked();
            });
        }
        let edited = k != doc.world.keypoints[i];
        if edited {
            let before = doc.world.keypoints.clone();
            app.shape.keypoints_before.get_or_insert(before);
            doc.world.keypoints[i] = k;
        } else if !ui.ctx().wants_keyboard_input() && !ui.ctx().input(|p| p.pointer.any_down()) {
            // A whole edit is one undo step.
            if !app.shape.keypoint_moving {
                if let Some(before) = app.shape.keypoints_before.take().filter(|b| *b != doc.world.keypoints) {
                    doc.history.push(t("Edit key point"), dz_core::edit::Change::KeyPoints(before));
                }
            }
        }
    }
    if let Some((x, z)) = jump {
        let ground = app.doc.as_ref().map(|d| d.world.height.sample(x, z)).unwrap_or(0.0);
        app.camera.pos = [x, ground + 80.0, z - 120.0];
        app.camera.look_at([x, ground, z]);
        app.top_center = [x, z];
    }
    if signs {
        app.make_town_signs(Some(i));
    }
    if models {
        app.make_sign_models(Some(i));
    }
    if delete {
        app.delete_keypoint(i);
    }
}

/// Vertices, attributes and layer of the selected shapes.
fn shape_details(app: &mut App, ui: &mut egui::Ui) {
    use dz_core::shapes::ShapeKind;
    let count = app.shape.selection.len();
    if count == 0 {
        theme::card(ui, theme::pal().border, |ui| {
            let mut job = egui::text::LayoutJob::default();
            job.append(icons::POLYGON, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: theme::pal().text_dim, ..Default::default() });
            job.append(&t("Nothing selected"), 6.0, egui::TextFormat { font_id: icons::strong(13.0), color: theme::pal().text_dim, ..Default::default() });
            ui.label(job);
        });
        return;
    }
    let Some(doc) = &app.doc else { return };
    let previous = doc.world.shape_layers.clone();
    let mut layers = previous.clone();
    let names: Vec<String> = layers.iter().map(|l| l.name.clone()).collect();
    let first = *app.shape.selection.iter().next().unwrap();
    let Some(mut shape) = layers.get(first.0).and_then(|l| l.shapes.get(first.1)).cloned() else {
        app.shape.selection.clear();
        return;
    };
    let mut target = first.0;
    let mut changed = false;
    let mut remove = false;
    let mut to_line = None;
    let pal = theme::pal();
    if count > 1 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let w = (ui.available_width() - 28.0).max(100.0);
            ui.allocate_ui(vec2(w, 24.0), |ui| {
                details_search::keep(ui, |ui| theme::details_head(ui, icons::POLYGON, pal.kind_shape, &tf("{0} shapes selected", &[&count.to_string()]), names.get(target).map(String::as_str).unwrap_or("")));
            });
            if details_search::keep(ui, |ui| ui.add(egui::Button::new(RichText::new(icons::TRASH).color(pal.danger)).min_size(vec2(24.0, 24.0)))).on_hover_text(t("Delete shape")).clicked() {
                remove = true;
            }
        });
        row(ui, &t("Layer"), |ui| {
            let w = ui.available_width();
            egui::ComboBox::from_id_salt("shape_layer").width(w).selected_text(names.get(target).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() { ui.selectable_value(&mut target, i, n); }
            });
        });
    } else {
        let kind_name = match shape.kind { ShapeKind::Point => t("Point"), ShapeKind::Polyline => t("Polyline"), ShapeKind::Polygon => t("Polygon") };
        let mut sname = shape.name().to_string();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let name_w = (ui.available_width() - 28.0).max(90.0);
            if ui.add_sized([name_w, 22.0], egui::TextEdit::singleline(&mut sname).hint_text(&kind_name)).changed() {
                shape.set_name(sname.clone());
                changed = true;
            }
            if details_search::keep(ui, |ui| ui.add(egui::Button::new(RichText::new(icons::TRASH).color(pal.danger)).min_size(vec2(24.0, 22.0)))).on_hover_text(t("Delete shape")).clicked() {
                remove = true;
            }
        });
        if shape.kind != ShapeKind::Point {
            let mut kind = shape.kind;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                theme::segmented(ui, &mut kind, &[
                    (ShapeKind::Polygon, t("Polygon"), String::new()),
                    (ShapeKind::Polyline, t("Polyline"), String::new()),
                ]);
                let w = ui.available_width().max(64.0);
                egui::ComboBox::from_id_salt("shape_layer").width(w).selected_text(names.get(target).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() { ui.selectable_value(&mut target, i, n); }
                });
            });
            if kind != shape.kind && shape.edit_points().len() >= kind.min_points() {
                shape.kind = kind;
                shape.rebuild_spline();
                changed = true;
            }
            if let Some(sp) = &mut shape.spline {
                let mut steps = sp.steps;
                if theme::slider_field(ui, &t("Curve detail"), crate::theme::ValueField::new(&mut steps, 2..=24)).changed() {
                    sp.steps = steps;
                    changed = true;
                }
                if changed {
                    shape.rebuild_spline();
                }
            }
        } else {
            row(ui, &t("Layer"), |ui| {
                let w = ui.available_width();
                egui::ComboBox::from_id_salt("shape_layer").width(w).selected_text(names.get(target).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() { ui.selectable_value(&mut target, i, n); }
                });
            });
        }
    }
    if count == 1 {
        let height_ref = &doc.world.height;
        let names = [t("All points"), t("Whole shape"), t("Reset handles"), t("Bake to vertices"), t("Smooth (spline)"), t("Snap to ground")];
        details_search::item(ui, &names.each_ref().map(String::as_str), |ui| ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            if ui.small_button(t("All points")).on_hover_text(t("Select every point of this shape (Ctrl+A).")).clicked() {
                app.shape.vertices = (0..shape.edit_points().len()).collect();
            }
            if !app.shape.vertices.is_empty() && ui.small_button(t("Whole shape")).on_hover_text(t("Move the whole shape with one gizmo.")).clicked() {
                app.shape.vertices.clear();
            }
            if shape.kind != ShapeKind::Point {
                if shape.is_spline() {
                    if shape.spline.as_ref().is_some_and(|sp| !sp.handles.is_empty())
                        && ui.small_button(t("Reset handles")).on_hover_text(t("Restores automatic smooth curves on every control point.")).clicked()
                    {
                        shape.reset_spline_handles();
                        changed = true;
                    }
                    if ui.small_button(t("Bake to vertices")).on_hover_text(t("Turns the smooth spline into ordinary editable vertices.")).clicked() {
                        shape.bake_spline();
                        app.shape.vertices.clear();
                        changed = true;
                    }
                } else if ui.small_button(t("Smooth (spline)")).on_hover_text(t("Rounds this shape into a smooth Catmull-Rom spline using its current points as control points.")).clicked() {
                    shape.convert_to_spline(app.shape.spline_steps);
                    app.shape.vertices.clear();
                    changed = true;
                }
            }
            if shape.has_heights() && ui.small_button(t("Snap to ground")).on_hover_text(t("Drop every point back onto the terrain surface.")).clicked() {
                shape.snap_to_ground();
                changed = true;
            }
        }));
        let edit_count = shape.edit_points().len();
        let list_title = if shape.is_spline() {
            tf("{0} control points", &[&edit_count.to_string()])
        } else {
            tf("{0} points", &[&edit_count.to_string()])
        };
        theme::subsection(ui, &list_title, false, |ui| {
            egui::Frame::new()
                .fill(theme::pal().card)
                .stroke(egui::Stroke::new(1.0_f32, theme::pal().border))
                .corner_radius(4)
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("shape_point_list").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let shift = ui.input(|i| i.modifiers.shift);
                        for i in 0..edit_count {
                            let is_marked = app.shape.vertices.contains(&i);
                            let bg = if is_marked { theme::pal().accent_soft } else if i % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                            egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(3, 1)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if ui.add_sized([22.0, 20.0], egui::SelectableLabel::new(is_marked, RichText::new(format!("{}", i + 1)).monospace().small())).clicked() {
                                        if shift {
                                            if !app.shape.vertices.remove(&i) {
                                                app.shape.vertices.insert(i);
                                            }
                                        } else {
                                            app.shape.vertices.clear();
                                            app.shape.vertices.insert(i);
                                        }
                                    }
                                    let field_w = ((ui.available_width() - 6.0) / 3.0).max(42.0);
                                    let mut p = shape.edit_points()[i];
                                    let mut pt_changed = false;
                                    pt_changed |= ui.add_sized([field_w, 20.0], egui::DragValue::new(&mut p[0]).speed(0.1).prefix("X ")).changed();
                                    let mut y = shape.edit_point_y(i, height_ref);
                                    if ui.add_sized([field_w, 20.0], egui::DragValue::new(&mut y).speed(0.1).prefix("Y ")).changed() {
                                        shape.set_edit_height(i, y, height_ref);
                                        changed = true;
                                    }
                                    pt_changed |= ui.add_sized([field_w, 20.0], egui::DragValue::new(&mut p[1]).speed(0.1).prefix("Z ")).changed();
                                    if pt_changed {
                                        shape.set_edit_point(i, p);
                                        changed = true;
                                    }
                                });
                            });
                        }
                    });
                });
        });
        changed |= crate::library_ui::biomes_ui::shape_field(ui, &doc.world, &app.library.biomes, &mut shape);
        for (k, v) in shape.attributes.iter_mut().filter(|(k, _)| !k.eq_ignore_ascii_case(dz_core::biomes::SHAPE_ATTRIBUTE)) {
            row(ui, k, |ui| { changed |= ui.add(egui::TextEdit::singleline(v).desired_width(f32::INFINITY)).changed(); });
        }
    }
    let mut select_inside = None;
    let show_line = count == 1 && shape.kind != ShapeKind::Point;
    let show_inside = app.selected_areas() > 0;
    if show_line && show_inside {
        ui.add_space(4.0);
        theme::button_columns(ui, 2, |c| {
            let w0 = c[0].available_width();
            if details_search::keep(&mut c[0], |ui| ui.add(egui::Button::new(icons::with(icons::PATH, &t("As road line"))).min_size(vec2(w0, 24.0)))).on_hover_text(t("Opens the Roads tool with these points.")).clicked() {
                to_line = Some(shape.points.clone());
            }
            let w1 = c[1].available_width();
            let r = details_search::keep(&mut c[1], |ui| ui.add(egui::Button::new(icons::with(icons::SELECTION_ALL, &t("Select inside"))).min_size(vec2(w1, 24.0)))).on_hover_text(t("Selects the objects inside the selected areas and opens the Select tool. Hold Shift to add them to what is already selected."));
            if r.clicked() { select_inside = Some(c[1].input(|i| i.modifiers.shift)); }
        });
    } else if show_line {
        ui.add_space(4.0);
        let w = ui.available_width();
        if details_search::keep(ui, |ui| ui.add(egui::Button::new(icons::with(icons::PATH, &t("Use as a road or object line"))).min_size(vec2(w, 24.0)))).on_hover_text(t("Opens the Roads tool with these points.")).clicked() {
            to_line = Some(shape.points.clone());
        }
    } else if show_inside {
        ui.add_space(4.0);
        let w = ui.available_width();
        let r = details_search::keep(ui, |ui| ui.add(egui::Button::new(icons::with(icons::SELECTION_ALL, &t("Select objects inside"))).min_size(vec2(w, 24.0)))).on_hover_text(t("Selects the objects inside the selected areas and opens the Select tool. Hold Shift to add them to what is already selected."));
        if r.clicked() { select_inside = Some(ui.input(|i| i.modifiers.shift)); }
    }
    if changed {
        layers[first.0].shapes[first.1] = shape;
        let doc = app.doc.as_mut().unwrap();
        doc.world.shape_layers = layers;
        // One undo step for a whole drag or a typed value.
        app.shape.drag_before.get_or_insert(previous);
    }
    let settled = !ui.ctx().input(|i| i.pointer.any_down()) && !ui.ctx().wants_keyboard_input() && app.shape.boxing.is_none();
    if settled {
        if let Some(before) = app.shape.drag_before.take() {
            app.shape.move_from = None;
            app.shape.gizmo_drag = None;
            app.shape.handle_drag = None;
            app.doc.as_mut().unwrap().history.push(t("Edit shape"), dz_core::edit::Change::Shapes(before));
        }
    }
    if target != first.0 {
        let doc = app.doc.as_mut().unwrap();
        let before = doc.world.shape_layers.clone();
        let mut moved = Vec::new();
        for (l, s) in app.shape.selection.iter().rev() {
            if let Some(list) = doc.world.shape_layers.get_mut(*l).map(|x| &mut x.shapes) {
                if *s < list.len() { moved.push(list.remove(*s)); }
            }
        }
        let dest = &mut doc.world.shape_layers[target];
        let start = dest.shapes.len();
        let n = moved.len();
        dest.shapes.extend(moved);
        // Removing from the same layer earlier shifts what is left, so indices come from the end.
        let end = dest.shapes.len();
        app.shape.selection = (end - n.min(end)..end.max(start)).map(|i| (target, i)).collect();
        app.shape.vertices.clear();
        doc.history.push(t("Edit shape"), dz_core::edit::Change::Shapes(before));
    }
    if let Some(points) = to_line {
        app.line.points = points;
        app.mode = Mode::Lines;
    }
    if remove {
        app.shape.vertices.clear();
        app.delete_shape_part();
    } else if let Some(add) = select_inside {
        app.select_inside_shapes(add);
    }
    if count == 1 && !remove {
        let links = app.doc.as_ref().and_then(|d| {
            let layer_name = d.world.shape_layers.get(first.0)?.name.as_str();
            Some(linked_for_shape(&d.world, layer_name, first.1))
        }).unwrap_or_default();
        linked_section(app, ui, &links);
    }
}

/// The road bridges that can be chosen, read from the work drive once.
fn bridge_models() -> &'static [String] {
    // Read again when another work drive is chosen.
    static MODELS: std::sync::Mutex<Option<(std::path::PathBuf, &'static [String])>> = std::sync::Mutex::new(None);
    let drive = dayz_road_tool::drive::work_drive();
    let mut cached = MODELS.lock().unwrap();
    if cached.as_ref().is_none_or(|(d, _)| *d != drive) {
        let list: &'static [String] = Vec::leak(dayz_road_tool::rails::BridgeKit::road_models(&drive));
        *cached = Some((drive, list));
    }
    cached.as_ref().unwrap().1
}

/// The bridge of the game a road goes over: one from the work drive, or by the width of the road.
pub(crate) fn bridge_model_slot(ui: &mut egui::Ui, model: &mut String, thumbs: &crate::models::ThumbPeek) -> bool {
    use crate::asset_browser::Pick;
    let name = |m: &str| m.rsplit(['\\', '/']).next().unwrap_or(m).trim_end_matches(".p3d").to_string();
    let items: Vec<crate::theme::PickItem<String>> = bridge_models().iter().map(|m| crate::theme::PickItem { key: m.clone(), name: name(m), note: m.clone(), model: Some(m.clone()), picture: None }).collect();
    let known = |m: &str| bridge_models().iter().any(|b| b.eq_ignore_ascii_case(m));
    crate::slots::preset_slot(ui, &t("Bridge model"), "bridge_model", model, Some((String::new(), t("By road width"))), &items, thumbs, &|p| if let Pick::Model(m) = p { known(m).then(|| m.clone()) } else { None }, &|m| (!m.is_empty()).then(|| Pick::Model(m.clone())), None, None)
}

fn routing_fields(ui: &mut egui::Ui, r: &mut dayz_road_tool::document::RoutingSettings, thumbs: &crate::models::ThumbPeek) -> bool {
    let mut changed = routing_search_fields(ui, r);
    changed |= routing_bridge_fields(ui, r);
    changed |= bridge_model_slot(ui, &mut r.bridge_model, thumbs);
    row(ui, &t("Deck height"), |ui| {
        let shown = t(if r.deck_fixed { "Fixed" } else { "Between the banks" });
        egui::ComboBox::from_id_salt("deck_height").selected_text(shown).width(ui.available_width()).show_ui(ui, |ui| {
            changed |= ui.selectable_value(&mut r.deck_fixed, false, t("Between the banks")).changed();
            changed |= ui.selectable_value(&mut r.deck_fixed, true, t("Fixed")).changed();
        });
    });
    if r.deck_fixed {
        changed |= crate::theme::slider_field(ui, &t("Deck at m"), crate::theme::ValueField::new(&mut r.deck_height, -50.0..=2000.0).suffix(" m")).on_hover_text(t("Height of the driving surface above sea level. The road on both banks rises or falls to it.")).changed();
    } else {
        changed |= crate::theme::slider_field(ui, &t("Raise deck m"), crate::theme::ValueField::new(&mut r.deck_raise, -5.0..=20.0)).on_hover_text(t("Lifts the deck above the middle of its two banks; the road on both banks rises to it.")).changed();
    }
    changed
}

/// How a route is searched across the terrain.
pub(crate) fn routing_search_fields(ui: &mut egui::Ui, r: &mut dayz_road_tool::document::RoutingSettings) -> bool {
    let mut changed = false;
    let mut field = |ui: &mut egui::Ui, label: String, v: &mut f64, range: std::ops::RangeInclusive<f64>| {
        changed |= crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, range)).changed();
    };
    field(ui, t("Minimum radius"), &mut r.min_radius, 5.0..=1000.0);
    field(ui, t("Max. grade %"), &mut r.max_grade, 1.0..=30.0);
    field(ui, t("Slope weight"), &mut r.slope_weight, 0.0..=20.0);
    field(ui, t("Search step m"), &mut r.cell, 5.0..=60.0);
    field(ui, t("Tolerance m"), &mut r.tolerance, 0.5..=20.0);
    field(ui, t("Max. cut m"), &mut r.max_cut, 0.0..=20.0);
    field(ui, t("Max. fill m"), &mut r.max_fill, 0.0..=20.0);
    field(ui, t("Earthwork penalty"), &mut r.earth_weight, 0.0..=5.0);
    changed
}

/// Which gaps a route bridges.
pub(crate) fn routing_bridge_fields(ui: &mut egui::Ui, r: &mut dayz_road_tool::document::RoutingSettings) -> bool {
    let mut changed = false;
    let mut field = |ui: &mut egui::Ui, label: String, v: &mut f64, range: std::ops::RangeInclusive<f64>| {
        changed |= crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, range)).changed();
    };
    field(ui, t("Max. bridge height m"), &mut r.bridge_height, 0.0..=60.0);
    field(ui, t("Max. bridge length m"), &mut r.bridge_max, 0.0..=600.0);
    changed |= crate::theme::slider_field(ui, &t("Bridge cost"), crate::theme::ValueField::new(&mut r.bridge_weight, 0.5..=10.0)).on_hover_text(t("A metre of bridge counts as this many metres of road. Lower it when cheap earthworks lead the road down into valleys instead of over them.")).changed();
    changed |= theme::check_row(ui, &mut r.bridge_over_forbidden, t("Bridges may cross forbidden areas and water")).changed();
    changed
}
/// Everything about the route being edited.
/// The selected route in sections: what it is and the main actions first, then how it goes
/// on at its ends, its points, a crossroad, and the ground under it, the last ones folded.
fn route_details(app: &mut App, ui: &mut egui::Ui) {
    let Some(index) = app.line.selected_route.filter(|i| app.doc.as_ref().is_some_and(|d| *i < d.world.routes.len())) else {
        section(ui, &icons::with(icons::ROAD_HORIZON, &t("Selected route")), true, |ui| {
            theme::card(ui, theme::pal().border, |ui| {
                let mut job = egui::text::LayoutJob::default();
                job.append(icons::ROAD_HORIZON, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: theme::pal().text_dim, ..Default::default() });
                job.append(&t("Click a route on the map to edit it."), 6.0, egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: theme::pal().text_dim, ..Default::default() });
                ui.add(egui::Label::new(job).wrap());
            });
        });
        return;
    };
    let before = app.doc.as_ref().unwrap().world.routes[index].points.clone();
    let mut action = 0;
    let mut regrade = false;
    section(ui, &icons::with(icons::ROAD_HORIZON, &t("Selected route")), true, |ui| {
        let families = app.road_families.clone();
        let route = &mut app.doc.as_mut().unwrap().world.routes[index];
        row(ui, &t("Name"), |ui| { ui.add(egui::TextEdit::singleline(&mut route.name).desired_width(f32::INFINITY)); });
        about(ui, &tf("{0} models · {1} points", &[&route.objects.len().to_string(), &route.points.len().to_string()]));
        row(ui, &t("Road type"), |ui| {
            let w = ui.available_width();
            egui::ComboBox::from_id_salt("route_family").selected_text(route.family.clone()).width(w).truncate().show_ui(ui, |ui| {
                for f in families { ui.selectable_value(&mut route.family, f.clone(), f); }
            });
        });
        let mut method = route.method;
        let motorway = route.motorway.is_some();
        if let Some(m) = &mut route.motorway {
            // Laid anew with Fit again, as the type and settings are.
            let width = dz_core::road_net::RoadStyle::builtin(&route.family).width;
            let mut make = dz_core::road_net::motorway::Make::of(m, width);
            if motorway_fields(ui, &mut make) {
                let gap = m.gap;
                *m = make.motorway(m.pair, width);
                route.grade_width += m.gap - gap;
            }
        }
        ui.add_space(2.0);
        if !motorway { ui.label(RichText::new(t("Edit as")).small().color(theme::pal().text_dim)); }
        if !motorway { ui.horizontal_wrapped(|ui| {
            for (m, g, n, tip) in draw_methods() {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                if crate::tool_icons::tile(ui, method == m, g, &t(n), t(tip)).clicked() { method = m; }
            }
        }); }
        if method != route.method {
            route.method = method;
            // Live editing shows the fit along the points, which the route then keeps.
            if method == RoadDraw::Live { route.terrain_route = false; }
        }
        if method == RoadDraw::Points { theme::check_row(ui, &mut route.terrain_route, t("Route across terrain")); }
        if method != RoadDraw::Parts && !motorway {
            theme::check_row(ui, &mut app.line.live_keep, t("Keep the pieces already laid")).on_hover_text(t("On: changing a point fits the route again only from that point on; the pieces before it stay as they are. Off: the whole route is fitted again."));
        }
        let route = &mut app.doc.as_mut().unwrap().world.routes[index];
        let thumbs = app.thumbs.handle();
        theme::subsection(ui, &t("Route settings"), false, |ui| { routing_fields(ui, &mut route.settings, &thumbs); });
        ui.add_space(4.0);
        if method != RoadDraw::Parts {
            theme::button_columns(ui, 2, |c| {
                let w0 = c[0].available_width();
                if c[0].add(egui::Button::new(icons::with(icons::ARROWS_CLOCKWISE, &t("Fit again"))).min_size(vec2(w0, 24.0))).on_hover_text(t("Applies the type, settings and typed points.")).clicked() { action = 1; }
                let w1 = c[1].available_width();
                if c[1].add(egui::Button::new(icons::with(icons::ARROWS_LEFT_RIGHT, &t("Reverse"))).min_size(vec2(w1, 24.0))).on_hover_text(t("The road runs the other way: its start becomes its end.")).clicked() { action = 2; }
            });
        }
        let w = ui.available_width();
        if ui.add(egui::Button::new(RichText::new(icons::with(icons::TRASH, &t("Delete route"))).color(theme::pal().danger)).min_size(vec2(w, 24.0))).clicked() { action = 4; }
    });
    if app.doc.as_ref().unwrap().world.routes[index].method == RoadDraw::Parts {
        section(ui, &icons::with(icons::PUZZLE_PIECE, &t("Pieces")), true, |ui| {
            let route = &app.doc.as_ref().unwrap().world.routes[index];
            let now = crate::road_draw::stamp(&route.parts);
            let taken = app.road_parts.target.filter(|t| t.0 == index && app.road_parts.stamp == now);
            if taken.is_none() { crate::road_draw::load_route(app, index, app.road_parts.target.is_some_and(|t| t.0 == index && t.1)); }
            let mut at_start = app.road_parts.target.is_some_and(|t| t.1);
            row(ui, &t("Change the pieces at the"), |ui| {
                use crate::tool_icons::Glyph as G;
                if crate::tool_icons::segmented(ui, &mut at_start, &[
                    (true, G::EndStart, t("start")),
                    (false, G::EndEnd, t("end")),
                ]) {
                    crate::road_draw::load_route(app, index, at_start);
                }
            });
            if app.road_parts.open.is_some() {
                parts_panel(app, ui);
            } else {
                theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(theme::pal().warn, icons::WARNING);
                        ui.add(egui::Label::new(RichText::new(t("This route keeps no pieces to go on from. Fit it again with points first.")).small().color(theme::pal().warn)).wrap());
                    });
                });
            }
        });
    } else {
        if app.road_parts.target.is_some() {
            app.road_parts = crate::road_draw::PartsDraw { next: app.road_parts.next.take(), left: app.road_parts.left, ..Default::default() };
        }
        section(ui, &icons::with(icons::ARROWS_OUT_LINE_HORIZONTAL, &t("Extend")), true, |ui| {
            theme::button_columns(ui, 2, |c| {
                let start_on = app.line.extend == Some(true);
                let end_on = app.line.extend == Some(false);
                let w0 = c[0].available_width();
                if c[0].add(egui::Button::new(RichText::new(icons::with(icons::ARROW_LINE_LEFT, &t("Extend start"))).color(if start_on { theme::pal().on_accent } else { theme::pal().text })).fill(if start_on { theme::pal().accent } else { theme::pal().section }).min_size(vec2(w0, 24.0))).clicked() {
                    app.line.extend = if start_on { None } else { Some(true) };
                    app.line.join_armed = false;
                }
                let w1 = c[1].available_width();
                if c[1].add(egui::Button::new(RichText::new(icons::with(icons::ARROW_LINE_RIGHT, &t("Extend end"))).color(if end_on { theme::pal().on_accent } else { theme::pal().text })).fill(if end_on { theme::pal().accent } else { theme::pal().section }).min_size(vec2(w1, 24.0))).clicked() {
                    app.line.extend = if end_on { None } else { Some(false) };
                    app.line.join_armed = false;
                }
            });
            ui.add_space(2.0);
            about(ui, &t("Then click on the map beyond that end; Ctrl+click picks the nearer end itself."));
            theme::check_row(ui, &mut app.line.extend_only, t("Fit only the new stretch when extending")).on_hover_text(t("A route lengthened at its start or end keeps its models; Fit again lays models only from the old end to the new points. Moving other points still fits the whole route."));
        });
        let mut typed = false;
        let mut remove: Option<usize> = None;
        let count = app.doc.as_ref().unwrap().world.routes[index].points.len();
        section(ui, &icons::with(icons::DOTS_THREE, &t("Points")), false, |ui| {
            about(ui, &tf("{0} points; typed values wait for Fit again.", &[&count.to_string()]));
            ui.add_space(2.0);
            let marked = app.line.selected_point;
            let route = &mut app.doc.as_mut().unwrap().world.routes[index];
            let removable = route.points.len() > 2;
            egui::Frame::new()
                .fill(theme::pal().card)
                .stroke(egui::Stroke::new(1.0_f32, theme::pal().border))
                .corner_radius(4)
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("route_point_list").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (i, p) in route.points.iter_mut().enumerate() {
                            let is_marked = marked == Some(i);
                            let bg = if is_marked { theme::pal().accent_soft } else if i % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                            egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(3, 1)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if ui.add_sized([22.0, 20.0], egui::SelectableLabel::new(is_marked, RichText::new(format!("{}", i + 1)).monospace().small())).clicked() {
                                        app.line.selected_point = Some(i);
                                    }
                                    let field_w = ((ui.available_width() - 28.0) * 0.5).max(46.0);
                                    typed |= ui.add_sized([field_w, 20.0], egui::DragValue::new(&mut p[0]).speed(0.5).prefix("X ")).changed();
                                    typed |= ui.add_sized([field_w, 20.0], egui::DragValue::new(&mut p[1]).speed(0.5).prefix("Z ")).changed();
                                    if ui.add_enabled(removable, egui::Button::new(icons::X).frame(false).min_size(vec2(20.0, 20.0))).on_hover_text(t("Delete the point (Delete or Backspace)")).clicked() {
                                        remove = Some(i);
                                    }
                                });
                            });
                        }
                    });
                });
        });
        if let Some(i) = remove {
            app.delete_route_point(index, i);
            return;
        }
        if typed && app.line.typed.as_ref().is_none_or(|t| t.0 != index) { app.line.typed = Some((index, before.clone())); }
        if app.doc.as_ref().is_some_and(|d| d.world.routes[index].motorway.is_none()) {
            section(ui, &icons::with(icons::GIT_FORK, &t("Crossroad")), false, |ui| crossroad_fields(app, ui, index));
        }
    }
    let track = app.doc.as_ref().is_some_and(|d| dayz_road_tool::rails::is_track_family(&d.world.routes[index].family) || d.world.routes[index].motorway.is_some());
    if !track { section(ui, &icons::with(icons::GIT_MERGE, &t("Join with another road")), true, |ui| join_fields(app, ui)); }
    section(ui, &icons::with(icons::MOUNTAINS, &t("Terrain under the road")), false, |ui| {
        let road_width = {
            let d = app.doc.as_ref().unwrap();
            d.world.routes[index].objects.iter().take(24).filter_map(|id| d.world.objects.get(*id)).map(|o| app.db.get(d.world.objects.model_path(o))).filter(|i| i.known).map(|i| (i.max[0] - i.min[0]).min(i.max[2] - i.min[2])).fold(0.0f32, f32::max)
        };
        let route = &mut app.doc.as_mut().unwrap().world.routes[index];
        let grading = (route.grade, route.grade_width, route.grade_falloff, route.grading);
        theme::check_row(ui, &mut route.grade, t("Grade the terrain under the road"));
        ui.add_enabled_ui(route.grade, |ui| {
            let w = ui.available_width();
            if ui.add_enabled(road_width > 0.5, egui::Button::new(icons::with(icons::RULER, &t("Take the width from the road model"))).min_size(vec2(w, 24.0))).clicked() { route.grade_width = road_width + route.motorway.as_ref().map_or(0.0, |m| m.gap); }
            ui.add_space(2.0);
            grading_ui(ui, &mut route.grading, &mut route.grade_width, &mut route.grade_falloff, !route.profile.is_empty());
        });
        regrade = grading != (route.grade, route.grade_width, route.grade_falloff, route.grading);
        if regrade {
            // The route as it was before this change, for one undo step of the whole drag.
            let mut previous = app.doc.as_ref().unwrap().world.routes.clone();
            let r = &mut previous[index];
            (r.grade, r.grade_width, r.grade_falloff, r.grading) = grading;
            app.begin_grading_edit(previous);
        }
    });
    // Typed values wait for "Fit again", which fits from the points before the typing.
    let typed_before = if action == 1 || action == 2 { app.line.typed.take().filter(|t| t.0 == index).map(|t| t.1) } else { None };
    match action {
        1 => app.fit_route_again(index, typed_before.unwrap_or(before)),
        2 => {
            if let Some(d) = &mut app.doc { d.world.routes[index].points.reverse(); }
            app.line.selected_point = None;
            app.fit_route_again(index, typed_before.unwrap_or(before));
        }
        4 => {
            if let Some(id) = app.doc.as_ref().and_then(|d| d.world.routes.get(index)).map(|r| r.id) { crate::deleting::request(app, crate::deleting::Target::Route(id)); }
        }
        _ if regrade => app.route_grading_changed(index),
        _ => {}
    }
}

/// Joining the selected route to another one with a click on its end.
fn join_fields(app: &mut App, ui: &mut egui::Ui) {
    let armed = app.line.join_armed;
    let w = ui.available_width();
    let btn = egui::Button::new(RichText::new(icons::with(icons::GIT_MERGE, &t("Join to a road"))).color(if armed { theme::pal().on_accent } else { theme::pal().text }))
        .fill(if armed { theme::pal().accent } else { theme::pal().section })
        .min_size(vec2(w, 24.0));
    if ui.add(btn).on_hover_text(t("The two roads become one, without end pieces between them. A few pieces next to the gap may be laid again so that it closes. Both roads must be of the same type.")).clicked() {
        app.line.join_armed = !armed;
        app.line.extend = None;
        app.line.crossroad_armed = false;
    }
    if armed {
        ui.add_space(4.0);
        theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(theme::pal().warn, icons::GIT_MERGE);
                ui.add(egui::Label::new(RichText::new(t("Click the end of the other road, marked with a blue ring (Esc cancels).")).small().color(theme::pal().warn)).wrap());
            });
        });
    }
}

/// Choosing a crossroad and putting it into the selected route with a click on it.
fn crossroad_fields(app: &mut App, ui: &mut egui::Ui, index: usize) {
    let Some(family) = app.doc.as_ref().and_then(|d| d.world.routes.get(index)).map(|r| r.family.clone()) else { return };
    if dayz_road_tool::rails::is_track_family(&family) {
        return;
    }
    let list = crate::crossroads::choices(&app.road_catalog, &family);
    if list.is_empty() {
        return;
    }
    if !list.iter().any(|c| c.path == app.line.crossroad_model) {
        app.line.crossroad_model = list[0].path.clone();
    }
    let chosen = list.iter().find(|c| c.path == app.line.crossroad_model).map(crate::crossroads::label).unwrap_or_default();
    row(ui, &t("Crossroad"), |ui| {
        let w = ui.available_width();
        egui::ComboBox::from_id_salt("route_crossroad").selected_text(chosen).width(w).truncate().show_ui(ui, |ui| {
            for c in &list {
                ui.selectable_value(&mut app.line.crossroad_model, c.path.clone(), crate::crossroads::label(c));
            }
        });
    });
    ui.add_space(4.0);
    let armed = app.line.crossroad_armed;
    let w = ui.available_width();
    let btn = egui::Button::new(RichText::new(icons::with(icons::GIT_FORK, &t("Put in a crossroad"))).color(if armed { theme::pal().on_accent } else { theme::pal().text }))
        .fill(if armed { theme::pal().accent } else { theme::pal().section })
        .min_size(vec2(w, 24.0));
    if ui.add(btn).on_hover_text(t("Click on the route where the crossroad goes; its side arm faces the side you click. The route is laid again as two roads leaving the crossroad.")).clicked() {
        app.line.crossroad_armed = !armed;
        app.line.extend = None;
        app.line.join_armed = false;
    }
    if armed {
        ui.add_space(4.0);
        theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(theme::pal().warn, icons::GIT_FORK);
                ui.add(egui::Label::new(RichText::new(t("Click on the route where the crossroad goes (Esc cancels).")).small().color(theme::pal().warn)).wrap());
            });
        });
    }
}

fn lines_mode(app: &mut App, ui: &mut egui::Ui) {
    if crate::road_net_ui::offered(app) {
        crate::road_net_ui::system_switch(app, ui);
        if crate::road_net_ui::active(app) {
            crate::road_net_ui::panel(app, ui);
            return;
        }
    }
    lines_tool_panel(app, ui);
    if app.line.action == LineAction::Edit {
        route_details(app, ui);
    }
}

/// The pieces of the road type to lay one after another, and the road laid so far.
fn parts_panel(app: &mut App, ui: &mut egui::Ui) {
    let k = &app.settings.keys;
    let d = &app.road_parts;
    let editing = d.target.is_some();
    let stage = if editing { t("Lay pieces at the open end or take them away, then apply.") } else if d.open.is_some() { t("Choose a piece and click on the map (or press its key) to lay it.") } else if d.start.is_some() { t("Click where the road heads.") } else { t("Click where the road starts.") };
    theme::card(ui, if d.open.is_some() { theme::pal().accent.gamma_multiply(0.75) } else { theme::pal().border }, |ui| {
        let mut job = egui::text::LayoutJob::default();
        job.append(icons::PUZZLE_PIECE, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: if d.open.is_some() { theme::pal().accent } else { theme::pal().text_dim }, ..Default::default() });
        job.append(&stage, 6.0, egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: if d.open.is_some() { theme::pal().text_bright } else { theme::pal().text }, ..Default::default() });
        ui.add(egui::Label::new(job).wrap());
    });
    key_hints(ui, &[
        (k.text(Action::RoadPieceAdd), t(Action::RoadPieceAdd.name())),
        (format!("{} / {}", k.text(Action::RoadPiecePrev), k.text(Action::RoadPieceNext)), t("Previous or next piece")),
        (k.text(Action::RoadPieceSide), t(Action::RoadPieceSide.name())),
        ("Backspace".into(), t("Take the last piece away")),
        ("Enter".into(), if editing { t("Apply") } else { t("Finish the road") }),
        ("Esc".into(), if editing { t("Discard the changes") } else { t("Cancel") }),
    ]);
    ui.add_space(2.0);
    row(ui, &t("Curves bend"), |ui| {
        use crate::tool_icons::Glyph as G;
        crate::tool_icons::segmented(ui, &mut app.road_parts.left, &[
            (true, G::BendLeft, t("Left")),
            (false, G::BendRight, t("Right")),
        ]);
    });
    let list = crate::road_draw::choices(&app.road_catalog, &crate::road_draw::family_of(app));
    if list.is_empty() {
        theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(theme::pal().warn, icons::WARNING);
                ui.add(egui::Label::new(RichText::new(t("No pieces of this road type are loaded")).small().color(theme::pal().warn)).wrap());
            });
        });
    } else {
        egui::Frame::new()
            .fill(theme::pal().card)
            .stroke(egui::Stroke::new(1.0_f32, theme::pal().border))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(3))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("road_pieces").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                    for c in &list {
                        let name = c.path.rsplit(['\\', '/']).next().unwrap_or(&c.path).trim_end_matches(".p3d").to_string();
                        let turn = crate::road_draw::turn_of(c).abs();
                        let right = if c.category == 4 { format!("{turn:.1}°  {:.1} m", c.model.length) } else { format!("{:.1} m", c.model.length) };
                        let chosen = app.road_parts.next.as_ref() == Some(&c.path);
                        let r = theme::list_row(ui, chosen, icons::PUZZLE_PIECE, theme::pal().kind_road, name.as_str(), &right);
                        if r.clicked() { app.road_parts.next = Some(c.path.clone()); }
                        if r.double_clicked() { crate::road_draw::add_piece(app); }
                    }
                });
            });
    }
    let laid = app.road_parts.parts.iter().filter(|p| !dayz_road_tool::roads::is_cap(p, &app.road_catalog)).count();
    ui.add_space(2.0);
    ui.label(RichText::new(tf("{0} pieces laid", &[&laid.to_string()])).small().color(theme::pal().text_dim));
    theme::button_columns(ui, 2, |c| {
        let w0 = c[0].available_width();
        if c[0].add_enabled(app.road_parts.open.is_some(), egui::Button::new(icons::with(icons::PLUS, &t("Lay"))).min_size(vec2(w0, 24.0))).clicked() { crate::road_draw::add_piece(app); }
        let w1 = c[1].available_width();
        if c[1].add_enabled(laid > 0, egui::Button::new(icons::with(icons::ARROW_COUNTER_CLOCKWISE, &t("Take the last away"))).min_size(vec2(w1, 24.0))).clicked() { crate::road_draw::parts_back(app); }
    });
    let finish = if editing { t("Apply") } else { t("Finish the road") };
    let w = ui.available_width();
    let finish_btn = if laid > 0 {
        egui::Button::new(RichText::new(icons::with(icons::CHECK, &finish)).color(theme::pal().on_accent)).fill(theme::pal().accent).stroke(egui::Stroke::NONE).min_size(vec2(w, 24.0))
    } else {
        egui::Button::new(icons::with(icons::CHECK, &finish)).min_size(vec2(w, 24.0))
    };
    if ui.add_enabled(laid > 0, finish_btn).clicked() { crate::road_draw::parts_finish(app, app.line.grade); }
}

/// What the road tool does: a new road, a new motorway, or changing those there are. True when
/// another one was picked.
pub(crate) fn road_action_tiles(app: &mut App, ui: &mut egui::Ui) -> bool {
    use crate::tool_icons::Glyph as G;
    let now = (app.line.action, app.line.motorway && app.line.action == LineAction::Road);
    let mut next = now;
    for (a, motorway, glyph, n, tip) in [
        (LineAction::Road, false, G::RoadNew, "New road", "New road"),
        (LineAction::Road, true, G::Motorway, "Motorway", "Two carriageways with a strip of grass and crash barriers between them, along the line you draw."),
        (LineAction::Edit, false, G::RoadEdit, "Edit routes", "Edit routes"),
    ] {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        if crate::tool_icons::tile(ui, now == (a, motorway), glyph, &t(n), t(tip)).clicked() { next = (a, motorway); }
    }
    if next.0 == LineAction::Road { app.line.motorway = next.1; }
    app.line.action = next.0;
    next != now
}

/// How the two carriageways of a motorway stand.
pub(crate) fn motorway_fields(ui: &mut egui::Ui, m: &mut dz_core::road_net::motorway::Make) -> bool {
    use dz_core::road_net::motorway::Make;
    let before = m.clone();
    slider(ui, &t("Grass strip m"), &mut m.strip, Make::LEAST..=30.0, false);
    theme::check_row(ui, &mut m.middle, t("Barriers in the middle"));
    theme::check_row(ui, &mut m.sides, t("Barriers at the sides"));
    if m.sides {
        slider(ui, &t("Barrier at drops m"), &mut m.bank, 0.0..=6.0, false);
    }
    *m != before
}

fn lines_tool_panel(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 4, bottom: 8 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.horizontal_wrapped(|ui| {
            road_action_tiles(app, ui);
            let other = matches!(app.line.action, LineAction::Fence | LineAction::Plain);
            let label = match app.line.action {
                LineAction::Fence => t("Objects along a line"),
                LineAction::Plain => t("Line to shapes"),
                _ => t("More"),
            };
            let button = egui::Button::new(egui::RichText::new(format!("{label} ⏷")).color(if other { pal.on_accent } else { pal.text })).fill(if other { pal.accent } else { pal.section }).min_size(vec2(56.0, 50.0)).corner_radius(4);
            egui::menu::menu_custom_button(ui, button, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                if ui.selectable_label(app.line.action == LineAction::Fence, t("Objects along a line")).on_hover_text(t("Places one model at even spacing along a clicked line, once. The Line generators do the same with more options and can be run again.")).clicked() { app.line.action = LineAction::Fence; ui.close_menu(); }
                if ui.selectable_label(app.line.action == LineAction::Plain, t("Line to shapes")).on_hover_text(t("A clicked line becomes a polyline on the active shape layer, as the Shapes tool draws it.")).clicked() { app.line.action = LineAction::Plain; ui.close_menu(); }
            });
        });
        match app.line.action {
            LineAction::Road => road_draw_fields(app, ui),
            LineAction::Edit => {
                hint(ui, &t("Click a route to edit it. Drag its points; the + between two points adds one; Ctrl+click beyond an end extends it; Delete or Backspace removes the marked point."));
            }
            LineAction::Fence => {
                let thumbs = app.thumbs.handle();
                crate::slots::model_slot(ui, &t("Model"), &mut app.line.fence_model, app.place.model.as_deref(), &thumbs, None);
                slider(ui, &t("Spacing"), &mut app.line.fence_spacing, 0.5..=100.0, true);
                drawing_status(app, ui);
            }
            LineAction::Plain => drawing_status(app, ui),
        }
    });
    if app.line.action == LineAction::Road && app.line.draw != RoadDraw::Parts && !app.line.motorway {
        let rb_badge = format!("Ø {:.0} m", app.line.roundabout_diameter);
        theme::section_badge(ui, &icons::with(icons::CIRCLE_DASHED, &t("Roundabout")), false, Some((&rb_badge, pal.text_dim)), |ui| crate::roundabouts::fields(app, ui));
    }
    if app.line.action == LineAction::Road {
        new_road_grading(app, ui);
    }
}

/// How the terrain under new roads is shaped.
pub(crate) fn new_road_grading(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let badge = if app.line.grade { format!("{} · {:.0} m", t("On"), app.line.grade_width) } else { t("Off") };
    let badge_col = if app.line.grade { pal.toggle_on_text } else { pal.text_dim };
    theme::section_badge(ui, &icons::with(icons::MOUNTAINS, &t("Terrain under the road")), false, Some((&badge, badge_col)), |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        theme::check_row(ui, &mut app.line.grade, t("Grade the terrain under the road"));
        if app.line.grade {
            grading_ui(ui, &mut app.line.grading, &mut app.line.grade_width, &mut app.line.grade_falloff, false);
        }
    });
}

/// Whether a road is searched across the terrain, and the areas it keeps out of.
pub(crate) fn route_across_fields(app: &mut App, ui: &mut egui::Ui) {
    theme::check_row(ui, &mut app.line.route, t("Route across terrain")).on_hover_text(t("Finds the road through the clicked points within the grade limits, around water and forbidden areas, with bridges. Off: road parts follow the clicked line."));
    if app.line.route {
        let shapes: Vec<String> = app.doc.as_ref().map(|d| d.world.shape_layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
        if app.line.forbidden.is_some_and(|i| i >= shapes.len()) { app.line.forbidden = None; }
        row(ui, &t("Forbidden areas"), |ui| {
            let shown = app.line.forbidden.map(|i| shapes[i].clone()).unwrap_or_else(|| t("(none)"));
            let w = ui.available_width();
            egui::ComboBox::from_id_salt("forbidden").width(w).selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut app.line.forbidden, None, t("(none)"));
                for (i, n) in shapes.iter().enumerate() { ui.selectable_value(&mut app.line.forbidden, Some(i), n); }
            });
        });
    }
}

/// How many points are set, the keys, and the angle step, while a line is drawn.
pub(crate) fn drawing_status(app: &mut App, ui: &mut egui::Ui) {
    let n = app.line.points.len();
    let text = if n == 0 { t(if app.line.action == LineAction::Road { "Click on the map where the road starts." } else { "Click on the map where the line starts." }) } else { tf("{0} points · Enter finishes · Backspace takes the last back · Esc cancels", &[&n.to_string()]) };
    theme::card(ui, if n > 0 { theme::pal().accent.gamma_multiply(0.75) } else { theme::pal().border }, |ui| {
        let mut job = egui::text::LayoutJob::default();
        job.append(icons::PATH, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: if n > 0 { theme::pal().accent } else { theme::pal().text_dim }, ..Default::default() });
        job.append(&text, 6.0, egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: if n > 0 { theme::pal().text_bright } else { theme::pal().text }, ..Default::default() });
        ui.add(egui::Label::new(job).wrap());
    });
    ui.add_space(2.0);
    angle_snap_ui(app, ui);
}

/// The ways to lay a road: how each is drawn, its name and what it does.
fn draw_methods() -> [(RoadDraw, crate::tool_icons::Glyph, &'static str, &'static str); 3] {
    use crate::tool_icons::Glyph as G;
    [
        (RoadDraw::Points, G::DrawPoints, "By points", "Click the points of the road; Enter fits the models along them."),
        (RoadDraw::Live, G::DrawLive, "Live", "The models follow the mouse: green where they fit, red where they cannot. A click keeps the road up to there."),
        (RoadDraw::Parts, G::DrawParts, "Piece by piece", "Lay the road one chosen piece after another, as Terrain Builder's Road Tool does."),
    ]
}

/// A new road: its type, how it is laid, and how it is fitted.
fn road_draw_fields(app: &mut App, ui: &mut egui::Ui) {
    let families = app.road_families.clone();
    let motorway = app.line.motorway;
    // Both carriageways are fitted along the points at once.
    if motorway { app.line.draw = RoadDraw::Points; }
    row(ui, &t("Road type"), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(icons::FOLDER_OPEN).min_size(vec2(26.0, 22.0))).on_hover_text(t("Road types from TV4P...")).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Terrain Builder", &["tv4p"]).pick_file() { app.load_road_types(p); }
            }
            let w = ui.available_width();
            let family = if motorway { &mut app.line.motorway_family } else { &mut app.line.family };
            egui::ComboBox::from_id_salt("family").selected_text(family.clone()).width(w).truncate().show_ui(ui, |ui| {
                for f in families.into_iter().filter(|f| !motorway || !dayz_road_tool::rails::is_track_family(f)) { ui.selectable_value(family, f.clone(), f); }
            });
        });
    });
    if motorway {
        motorway_fields(ui, &mut app.line.motorway_make);
        ui.add_space(4.0);
        drawing_status(app, ui);
        route_across_fields(app, ui);
        let thumbs = app.thumbs.handle();
        let name = t(if app.line.route { "Route settings" } else { "Fit settings" });
        theme::subsection(ui, &name, false, |ui| { routing_fields(ui, &mut app.line.motorway_routing, &thumbs); });
        return;
    }
    // Compact 3-segment plate for drawing method (no truncated tile labels!)
    let pal = theme::pal();
    egui::Frame::new()
        .fill(pal.plate)
        .stroke(egui::Stroke::new(1.0f32, pal.plate_edge))
        .corner_radius(theme::round().widget)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.columns(3, |cols| {
                for (idx, (d, _, n, tip)) in draw_methods().into_iter().enumerate() {
                    let on = app.line.draw == d;
                    let w = cols[idx].available_width();
                    let b = egui::Button::new(RichText::new(t(n)).size(11.0).color(if on { pal.on_accent } else { pal.text }))
                        .fill(if on { pal.accent } else { Color32::TRANSPARENT })
                        .stroke(egui::Stroke::NONE)
                        .corner_radius(theme::round().row)
                        .min_size(vec2(w, 22.0));
                    if cols[idx].add(b).on_hover_text(t(tip)).clicked() {
                        app.line.draw = d;
                    }
                }
            });
        });
    if app.line.draw == RoadDraw::Parts {
        parts_panel(app, ui);
        return;
    }
    drawing_status(app, ui);
    hint(ui, &t("A road begun or ended by a free arm of a crossroad starts from that arm."));
    let rail = dayz_road_tool::rails::is_track_family(&app.line.family);
    match app.line.draw {
        RoadDraw::Live => {
            theme::check_row(ui, &mut app.line.live_keep, t("Keep the pieces already laid")).on_hover_text(t("On: the pieces up to the points already clicked stay as they are, and only the stretch to the new point is fitted. Off: every new point fits the whole road again, so earlier pieces may shift."));
        }
        _ => {
            route_across_fields(app, ui);
        }
    }
    let searched = app.line.draw == RoadDraw::Points && app.line.route;
    let r = if rail { &mut app.line.rail_routing } else { &mut app.line.routing };
    let thumbs = app.thumbs.handle();
    theme::subsection(ui, &t(if searched { "Route settings" } else { "Fit settings" }), false, |ui| { routing_fields(ui, r, &thumbs); });
}

/// The outliner as a tab of its own.
pub(crate) fn outliner_tab(app: &mut App, ui: &mut egui::Ui) {
    outliner(app, ui);
}

/// The details as a tab of its own.
pub(crate) fn details_tab(app: &mut App, ui: &mut egui::Ui) {
    details(app, ui);
}

/// The content browser as a tab of its own.
pub(crate) fn content_tab(app: &mut App, ui: &mut egui::Ui) {
    crate::asset_browser::ui(app, ui);
}

pub(crate) fn right_panel(app: &mut App, ui: &mut egui::Ui) {
    let h = ui.available_height();
    egui::TopBottomPanel::top("outliner").resizable(true).default_height(h * 0.42).height_range(120.0..=(h - 160.0).max(120.0)).frame(egui::Frame::new()).show_inside(ui, |ui| {
        // The Outliner and the History share the place, as their tabs do outside full screen.
        let key = egui::Id::new("edge_history");
        let mut history = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut history, false, icons::with(icons::TREE_STRUCTURE, &t("Outliner")));
            ui.selectable_value(&mut history, true, icons::with(icons::CLOCK_COUNTER_CLOCKWISE, &t("History")));
        });
        ui.data_mut(|d| d.insert_temp(key, history));
        if history && app.doc.is_some() { crate::history_ui::ui(app, ui); } else { outliner(app, ui); }
    });
    egui::CentralPanel::default().frame(egui::Frame::new()).show_inside(ui, |ui| details(app, ui));
}

/// A section of the outliner; the fold button in its title opens or closes all of them.
/// An empty one is folded and dimmed; it keeps its own open state, so it opens again by itself
/// once something is in it.
pub(crate) fn outliner_section(fold: Option<bool>, salt: &str, title: String, empty: bool) -> egui::CollapsingHeader {
    let text = RichText::new(title).family(egui::FontFamily::Name(icons::STRONG.into()));
    let text = if empty { text.color(theme::pal().text_dim) } else { text.color(theme::pal().text_bright) };
    egui::CollapsingHeader::new(text).id_salt(("outliner", salt, empty)).default_open(!empty).open(fold)
}

/// Same as [`outliner_section`], with compact icon buttons aligned to the right of the header.
/// Returns the collapsing state and header response so the caller can show the body without
/// overlapping mutable borrows between header actions and body.
fn outliner_section_header(
    ui: &mut egui::Ui,
    fold: Option<bool>,
    salt: &str,
    title: String,
    empty: bool,
    actions: impl FnOnce(&mut egui::Ui),
) -> (egui::collapsing_header::CollapsingState, egui::Response) {
    let id = ui.make_persistent_id(("outliner", salt, empty));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, !empty);
    if let Some(open) = fold { state.set_open(open); }
    let text = RichText::new(title).family(egui::FontFamily::Name(icons::STRONG.into()));
    let text = if empty { text.color(theme::pal().text_dim) } else { text.color(theme::pal().text_bright) };
    let header = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let caret = state.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
        let label = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
        if label.clicked() && !caret.clicked() { state.toggle(ui); }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            actions(ui);
        });
    }).response;
    (state, header)
}

fn header_icon_btn(ui: &mut egui::Ui, icon: &str, tip: String) -> bool {
    ui.add_sized([20.0, 18.0], egui::Button::new(RichText::new(icon).size(13.0).color(theme::pal().text_dim)).frame(false))
        .on_hover_text(tip)
        .clicked()
}

fn outliner(app: &mut App, ui: &mut egui::Ui) {
    let fold = app.outliner_fold.take();
    // The search and the button that folds or opens every section, over the list.
    ui.horizontal(|ui| {
        let (icon, tip) = if app.outliner_unfolded { (icons::ARROWS_IN_LINE_VERTICAL, t("Collapse all")) } else { (icons::ARROWS_OUT_LINE_VERTICAL, t("Expand all")) };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // One height for the search, the team filter and the button, so their edges meet.
            const H: f32 = 24.0;
            ui.spacing_mut().interact_size.y = H;
            if ui.add_sized([H, H], egui::Button::new(RichText::new(icon).size(14.0))).on_hover_text(tip).clicked() {
                app.outliner_unfolded = !app.outliner_unfolded;
                app.outliner_fold = Some(app.outliner_unfolded);
            }
            crate::team_ui::filter_ui(app, ui);
            ui.add(egui::TextEdit::singleline(&mut app.outliner_filter).hint_text(format!("{} {}", icons::MAGNIFYING_GLASS, t("Search..."))).desired_width(f32::INFINITY).min_size(vec2(0.0, H)).vertical_align(egui::Align::Center));
        });
    });
    refresh_outliner_cache(app);
    refresh_layer_objects(app);
    let Some(doc) = &app.doc else { return };
    let filter = app.outliner_filter.to_ascii_lowercase();
    let Some(cache) = app.outliner_cache.as_ref() else { return };
    let hist = cache.histogram.clone();
    let counts = cache.layer_counts.clone();
    let layers = doc.world.object_layers.clone();
    let game_project = doc.world.meta.game_map.is_some();
    let active = doc.world.target_layer();
    let has_selection = !app.selection.is_empty();
    let mut layer_action = None;
    let mut show_hidden_layer = None;
    let mut toggle_layer_open: Option<u16> = None;
    let mut object_action: Option<LayerObjectAction> = None;
    // In team work: whose things are shown, and who made each.
    let team = crate::team_ui::active(app);
    let by = |who: &str| if team && !who.is_empty() { format!("  · {who}") } else { String::new() };
    let mods: Vec<(usize, u64, String, bool)> = doc.world.modifiers.iter().enumerate().filter(|(_, m)| crate::team_ui::shown(app, doc.world.author(m.id))).map(|(vec_idx, m)| (vec_idx, m.id, format!("{}{}", m.name, by(doc.world.author(m.id))), m.enabled)).collect();
    let foreign: Vec<bool> = (0..doc.world.object_layers.len()).map(|i| doc.world.layer_foreign(i as u16)).collect();
    let unlocked: Vec<bool> = doc.world.object_layers.iter().map(|l| doc.world.team_unlocked.contains(&l.name)).collect();
    let layer_open: Vec<bool> = (0..doc.world.object_layers.len()).map(|i| doc.world.layer_interactive(i as u16)).collect();
    let visible_objs: Vec<(u32, usize)> = hist
        .iter()
        .filter(|(m, _)| {
            if filter.is_empty() {
                return true;
            }
            let p = &doc.world.objects.models[*m as usize].path;
            let name = p.rsplit('\\').next().unwrap_or(p);
            name.contains(&filter)
        })
        .copied()
        .collect();
    let shape_rows: Vec<(usize, String, bool, usize)> = doc.world.shape_layers.iter().enumerate().map(|(i, l)| (i, l.name.clone(), l.visible, l.shapes.len())).collect();
    let active_shape = doc.world.active_shape_layer;
    let total_objects = doc.world.objects.len();
    // Models of the selected objects, lit in the list; a new selection scrolls to them.
    let selected_models: std::collections::HashSet<u32> = app.selection.iter().filter_map(|id| doc.world.objects.get(*id).map(|o| o.model)).collect();
    let scroll = app.outliner_rev != app.selection_rev;
    let mut reveal: Option<String> = None;
    let generators: Vec<(u64, String, &'static str, usize)> = doc.world.generators.iter().filter(|g| crate::team_ui::shown(app, doc.world.author(g.id))).map(|g| (g.id, format!("{}{}", g.name, by(doc.world.author(g.id))), g.kind.type_name(), g.objects.len())).collect();
    let open_shapes: Vec<(usize, Vec<(usize, dz_core::shapes::ShapeKind, String, usize, Vec<LinkedGen>)>)> = app.shape_open.iter().filter_map(|l| {
        let layer = doc.world.shape_layers.get(*l)?;
        Some((*l, layer.shapes.iter().enumerate().map(|(i, s)| {
            let links = linked_for_shape(&doc.world, &layer.name, i);
            (i, s.kind, s.name().to_string(), s.points.len(), links)
        }).collect()))
    }).collect();
    let mut toggle_shape_item_open: Option<(usize, usize)> = None;
    let mut start_shape_item_rename: Option<(usize, usize, String)> = None;
    let mut commit_shape_item_rename: Option<(usize, usize, String)> = None;
    let mut cancel_shape_item_rename = false;
    let mut select_linked_gen: Option<u64> = None;
    let mut select_linked_mod: Option<LinkedModKind> = None;
    let mut shape_pick: Option<(usize, usize, bool)> = None;
    let mut shape_move: Option<(usize, usize, usize)> = None;
    let mut toggle_open: Option<usize> = None;
    let route_ids: Vec<u64> = doc.world.routes.iter().map(|r| r.id).collect();
    let routes: Vec<(usize, String, String)> = doc.world.routes.iter().enumerate().filter(|(_, r)| crate::team_ui::shown(app, doc.world.author(r.id))).map(|(i, r)| (i, r.name.clone(), format!("{}{}", r.family, by(doc.world.author(r.id))))).collect();
    let mut select_route = None;
    let mut delete_route = None;
    let mut shape_action = None;
    let mut start_shape_rename = None;
    let mut select_model = None;
    let mut start_rename = None;
    let mut select_modifier: Option<(u64, bool)> = None;
    let mut toggle_modifier: Option<(u64, bool)> = None;
    let mut move_modifier: Option<(u64, usize)> = None;
    let mut delete_modifier: Option<u64> = None;
    let mut rename_modifier: Option<(u64, String)> = None;
    let mut rename_route: Option<(usize, String)> = None;
    let mut start_outliner_rename: Option<(crate::app::OutlinerRenameTarget, String)> = None;
    let mut cancel_outliner_rename = false;
    let mut move_shape_layer: Option<(usize, usize)> = None;
    let mut fly: Option<dz_core::goto::Spot> = None;
    let mut select_keypoint = None;
    let keypoints: Vec<(usize, String)> = doc.world.keypoints.iter().enumerate().map(|(i, k)| (i, k.name.clone())).collect();
    let total_mods = doc.world.modifiers.len();
    let total_shapes = doc.world.shape_layers.len();
    let graded = crate::road_net_ui::graded_roads(app);
    egui::ScrollArea::vertical().id_salt("outl").auto_shrink([false, false]).show(ui, |ui| {
        // Rows start close to their section's arrow, so names get the width of the panel.
        ui.spacing_mut().indent = 8.0;
        outliner_section(fold, "Terrain modifiers", icons::with(icons::MOUNTAINS, &tf("Terrain modifiers ({0})", &[&(mods.len() + graded).to_string()])), mods.len() + graded == 0).show(ui, |ui| {
            // Generated roads lie on top of every modifier.
            if let Some(s) = crate::road_net_ui::outliner(app, ui, &filter, true) { fly = Some(s); }
            // Top of the list is the top of the stack (applied last, on top of modifiers below).
            for (vec_idx, id, name, enabled) in mods.iter().rev().filter(|(_, _, n, _)| n.to_ascii_lowercase().contains(&filter)) {
                let renamed = app.outliner_rename.as_ref().is_some_and(|(t, _)| *t == crate::app::OutlinerRenameTarget::TerrainMod(*id));
                if !renamed && theme::row_out_of_sight(ui) { continue; }
                let vec_idx = *vec_idx;
                let disp_idx = total_mods.saturating_sub(1).saturating_sub(vec_idx);
                let row_resp = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if filter.is_empty() && total_mods > 1 {
                        theme::drag_grip(ui, theme::OutlinerDrag::TerrainMod(*id), &t("Drag to reorder"));
                    }
                    if theme::row_switch(ui, *enabled, icons::EYE, icons::EYE_SLASH, t("Visible")).clicked() {
                        toggle_modifier = Some((*id, !*enabled));
                    }
                    if let Some((_, text)) = app.outliner_rename.as_mut().filter(|(t, _)| *t == crate::app::OutlinerRenameTarget::TerrainMod(*id)) {
                        let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                        edit.request_focus();
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            cancel_outliner_rename = true;
                        } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            rename_modifier = Some((*id, text.clone()));
                        }
                        return;
                    }
                    let label = if *enabled { RichText::new(name.as_str()) } else { RichText::new(name.as_str()).weak() };
                    let row = theme::list_row(ui, app.selected_modifiers.contains(id), icons::MOUNTAINS, if *enabled { theme::pal().kind_terrain } else { theme::pal().text_dim }, label, "");
                    if row.clicked() { select_modifier = Some((*id, ui.input(|i| i.modifiers.shift || i.modifiers.command))); }
                    row.context_menu(|ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let spot = app.doc.as_ref().and_then(|d| d.world.modifiers.iter().find(|m| m.id == *id)).map(dz_core::goto::modifier_spot);
                        if let Some(s) = crate::goto::menu(ui, spot) { fly = Some(s); }
                        if ui.button(icons::with(icons::PENCIL_SIMPLE, &t("Rename"))).clicked() {
                            let raw = app.doc.as_ref().and_then(|d| d.world.modifiers.iter().find(|m| m.id == *id)).map(|m| m.name.clone()).unwrap_or_default();
                            start_outliner_rename = Some((crate::app::OutlinerRenameTarget::TerrainMod(*id), raw));
                            ui.close_menu();
                        }
                        if total_mods > 1 {
                            if ui.add_enabled(vec_idx + 1 < total_mods, egui::Button::new(icons::with(icons::ARROW_UP, &t("Move up")))).clicked() {
                                move_modifier = Some((*id, vec_idx + 1));
                                ui.close_menu();
                            }
                            if ui.add_enabled(vec_idx > 0, egui::Button::new(icons::with(icons::ARROW_DOWN, &t("Move down")))).clicked() {
                                move_modifier = Some((*id, vec_idx - 1));
                                ui.close_menu();
                            }
                        }
                        if ui.button(icons::with(icons::TRASH, &t("Delete"))).clicked() {
                            delete_modifier = Some(*id);
                            ui.close_menu();
                        }
                        if team { crate::team_ui::author_menu(app, ui, *id); }
                    });
                }).response;
                if filter.is_empty() && total_mods > 1 {
                    if let Some((theme::OutlinerDrag::TerrainMod(drag_id), after)) = theme::dnd_reorder_slot(ui, row_resp.rect, |p| matches!(p, theme::OutlinerDrag::TerrainMod(_))) {
                        if drag_id != *id {
                            if let Some(from_vec) = app.doc.as_ref().and_then(|d| d.world.modifiers.iter().position(|m| m.id == drag_id)) {
                                let from_disp = total_mods.saturating_sub(1).saturating_sub(from_vec);
                                let to_vec = theme::reorder_target(from_disp, disp_idx, after, total_mods, true);
                                move_modifier = Some((drag_id, to_vec));
                            }
                        }
                    }
                }
            }
        });
        crate::maskmods::outliner(app, ui, &filter, fold);
        crate::satellite::outliner(app, ui, &filter, fold);
        outliner_section(fold, "Generators", icons::with(icons::MAGIC_WAND, &tf("Generators ({0})", &[&generators.len().to_string()])), generators.len() == 0).show(ui, |ui| {
            crate::library_ui::outliner_rows(app, ui, &generators, &filter);
        });
        outliner_section(fold, "Routes", icons::with(icons::ROAD_HORIZON, &tf("Routes ({0})", &[&(routes.len() + app.net.roads.len()).to_string()])), routes.len() + app.net.roads.len() == 0).show(ui, |ui| {
            for (i, name, family) in routes.iter().filter(|(_, n, _)| n.to_ascii_lowercase().contains(&filter)) {
                if let Some((_, text)) = app.outliner_rename.as_mut().filter(|(t, _)| *t == crate::app::OutlinerRenameTarget::Route(*i)) {
                    let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    edit.request_focus();
                    if ui.input(|k| k.key_pressed(egui::Key::Escape)) {
                        cancel_outliner_rename = true;
                    } else if edit.lost_focus() || ui.input(|k| k.key_pressed(egui::Key::Enter)) {
                        rename_route = Some((*i, text.clone()));
                    }
                    continue;
                }
                let row = theme::list_row(ui, app.line.selected_route == Some(*i), icons::ROAD_HORIZON, theme::pal().kind_road, name.as_str(), family);
                if row.clicked() { select_route = Some(*i); }
                row.context_menu(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let spot = app.doc.as_ref().and_then(|d| d.world.routes.get(*i)).and_then(dz_core::goto::route_spot);
                    if let Some(s) = crate::goto::menu(ui, spot) { fly = Some(s); }
                    if ui.button(icons::with(icons::PENCIL_SIMPLE, &t("Rename"))).clicked() {
                        start_outliner_rename = Some((crate::app::OutlinerRenameTarget::Route(*i), name.clone()));
                        ui.close_menu();
                    }
                    if ui.button(t("Delete route")).clicked() { delete_route = Some(*i); ui.close_menu(); }
                    crate::team_ui::author_menu(app, ui, route_ids[*i]);
                });
            }
            if let Some(s) = crate::road_net_ui::outliner(app, ui, &filter, false) { fly = Some(s); }
        });
        outliner_section(fold, "Key points", icons::with(icons::MAP_PIN, &tf("Key points ({0})", &[&keypoints.len().to_string()])), keypoints.is_empty()).show(ui, |ui| {
            for (i, name) in keypoints.iter().filter(|(_, n)| n.to_ascii_lowercase().contains(&filter)) {
                let row = theme::list_row(ui, app.shape.keypoint == Some(*i), icons::MAP_PIN, theme::pal().kind_point, name.as_str(), "");
                if row.clicked() { select_keypoint = Some(*i); }
                row.context_menu(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let spot = app.doc.as_ref().and_then(|d| d.world.keypoints.get(*i)).map(dz_core::goto::keypoint_spot);
                    if let Some(s) = crate::goto::menu(ui, spot) { fly = Some(s); }
                });
            }
        });
        let (mut shape_sec, shape_hdr) = outliner_section_header(
            ui, fold, "Shape layers",
            icons::with(icons::POLYGON, &tf("Shape layers ({0})", &[&shape_rows.len().to_string()])),
            false,
            |ui| {
                if header_icon_btn(ui, icons::PLUS, t("New layer")) { shape_action = Some(ShapeAction::New); }
            },
        );
        shape_sec.show_body_indented(&shape_hdr, ui, |ui| {
            for (i, name, visible, count) in shape_rows.iter().filter(|(_, n, _, _)| n.to_ascii_lowercase().contains(&filter)) {
                let row_resp = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if filter.is_empty() && total_shapes > 1 {
                        theme::drag_grip(ui, theme::OutlinerDrag::ShapeLayer(*i), &t("Drag to reorder"));
                    }
                    let opened = open_shapes.iter().any(|(l, _)| l == i);
                    if theme::row_switch(ui, true, if opened { icons::CARET_DOWN } else { icons::CARET_RIGHT }, "", String::new()).clicked() { toggle_open = Some(*i); }
                    if theme::row_switch(ui, *visible, icons::EYE, icons::EYE_SLASH, t("Visible")).clicked() { shape_action = Some(ShapeAction::Visible(*i)); }
                    if let Some((_, text)) = app.shape_rename.as_mut().filter(|(r, _)| r == i) {
                        let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                        edit.request_focus();
                        edit.scroll_to_me(Some(egui::Align::Center));
                        if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) { shape_action = Some(ShapeAction::Rename(*i, text.clone())); }
                        return;
                    }
                    let label = RichText::new(name);
                    let row = theme::list_row(ui, active_shape == *i, icons::POLYGON, theme::pal().kind_shape, if *visible { label } else { label.weak() }, &count.to_string());
                    if row.clicked() { shape_action = Some(ShapeAction::Active(*i)); }
                    if let Some(p) = row.dnd_release_payload::<(usize, usize)>() { shape_move = Some((p.0, p.1, *i)); }
                    row.context_menu(|ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let spot = app.doc.as_ref().and_then(|d| d.world.shape_layers.get(*i)).and_then(dz_core::goto::layer_spot);
                        if let Some(s) = crate::goto::menu(ui, spot) { fly = Some(s); }
                        if total_shapes > 1 {
                            if ui.add_enabled(*i > 0, egui::Button::new(icons::with(icons::ARROW_UP, &t("Move up")))).clicked() { move_shape_layer = Some((*i, *i - 1)); ui.close_menu(); }
                            if ui.add_enabled(*i + 1 < total_shapes, egui::Button::new(icons::with(icons::ARROW_DOWN, &t("Move down")))).clicked() { move_shape_layer = Some((*i, *i + 1)); ui.close_menu(); }
                        }
                        if ui.button(t("Rename")).clicked() { start_shape_rename = Some((*i, name.clone())); ui.close_menu(); }
                        if ui.button(t("Delete layer")).clicked() { shape_action = Some(ShapeAction::Delete(*i)); ui.close_menu(); }
                    });
                }).response;
                if filter.is_empty() && total_shapes > 1 {
                    if let Some((theme::OutlinerDrag::ShapeLayer(from), after)) = theme::dnd_reorder_slot(ui, row_resp.rect, |p| matches!(p, theme::OutlinerDrag::ShapeLayer(_))) {
                        if from != *i {
                            let to = theme::reorder_target(from, *i, after, total_shapes, false);
                            move_shape_layer = Some((from, to));
                        }
                    }
                }
                if let Some((_, list)) = open_shapes.iter().find(|(l, _)| l == i) {
                    ui.indent(("shapes", *i), |ui| {
                        let rows = list.len() as f32 * (22.0 + ui.spacing().item_spacing.y);
                        outliner_list(("shape_list", *i), rows, 360.0).show(ui, |ui| {
                            for (s, kind, custom_name, n, links) in list {
                                let kind_label = match kind { dz_core::shapes::ShapeKind::Point => t("Point"), dz_core::shapes::ShapeKind::Polyline => t("Polyline"), dz_core::shapes::ShapeKind::Polygon => t("Polygon") };
                                let shown_name = if custom_name.is_empty() { kind_label.clone() } else { custom_name.clone() };
                                let selected = app.shape.selection.contains(&(*i, *s));
                                let has_links = !links.is_empty();
                                let item_opened = has_links && app.shape_item_open.contains(&(*i, *s));
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    if has_links {
                                        if theme::row_switch(ui, true, if item_opened { icons::CARET_DOWN } else { icons::CARET_RIGHT }, "", String::new()).clicked() {
                                            toggle_shape_item_open = Some((*i, *s));
                                        }
                                    } else {
                                        ui.add_space(18.0);
                                    }
                                    if let Some((_, _, text)) = app.shape_item_rename.as_mut().filter(|(rl, rs, _)| rl == i && rs == s) {
                                        let edit = ui.add(egui::TextEdit::singleline(text).hint_text(&kind_label).desired_width(f32::INFINITY));
                                        edit.request_focus();
                                        edit.scroll_to_me(Some(egui::Align::Center));
                                        if ui.input(|inp| inp.key_pressed(egui::Key::Escape)) {
                                            cancel_shape_item_rename = true;
                                        } else if edit.lost_focus() || ui.input(|inp| inp.key_pressed(egui::Key::Enter)) {
                                            commit_shape_item_rename = Some((*i, *s, text.clone()));
                                        }
                                        return;
                                    }
                                    let r = theme::list_row(ui, selected, "", theme::pal().kind_shape, format!("{}  {shown_name}", s + 1), &n.to_string()).interact(egui::Sense::click_and_drag());
                                    if r.double_clicked() {
                                        start_shape_item_rename = Some((*i, *s, custom_name.clone()));
                                    } else if r.clicked() {
                                        shape_pick = Some((*i, *s, ui.input(|i| i.modifiers.shift || i.modifiers.command)));
                                    }
                                    r.dnd_set_drag_payload((*i, *s));
                                    r.context_menu(|ui| {
                                        let spot = app.doc.as_ref().and_then(|d| d.world.shape_layers.get(*i)?.shapes.get(*s)).and_then(dz_core::goto::shape_spot);
                                        if let Some(sp) = crate::goto::menu(ui, spot) { fly = Some(sp); }
                                        if ui.button(icons::with(icons::PENCIL_SIMPLE, &t("Rename"))).clicked() {
                                            start_shape_item_rename = Some((*i, *s, custom_name.clone()));
                                            ui.close_menu();
                                        }
                                    });
                                });
                                if item_opened {
                                    ui.indent(("shape_links", *i, *s), |ui| {
                                        for g in links {
                                            let gr = theme::list_row(ui, app.selected_generator == Some(g.id), icons::MAGIC_WAND, theme::pal().kind_generator, g.name.as_str(), &t(g.kind_name));
                                            if gr.clicked() { select_linked_gen = Some(g.id); }
                                            if !g.mods.is_empty() {
                                                ui.indent(("shape_link_mods", *i, *s, g.id), |ui| {
                                                    for m in &g.mods {
                                                        let (icon, color, mlbl, tip) = match m.kind {
                                                            LinkedModKind::Terrain(_) => (icons::MOUNTAINS, theme::pal().kind_terrain, t("Terrain modifier"), None),
                                                            LinkedModKind::StreamBed(_) => (icons::MOUNTAINS, theme::pal().kind_terrain, t("Stream bed modifier"), None),
                                                            LinkedModKind::Mask(_) => (icons::PAINT_BRUSH, theme::pal().kind_shape, t("Mask modifier"), Some(t("Show mask modifiers in the Paint tab"))),
                                                            LinkedModKind::Satellite(_) => (icons::GLOBE, theme::pal().kind_model, t("Satellite modifier"), Some(t("Show satellite modifiers in the Satellite tab"))),
                                                        };
                                                        let mr = theme::list_row(ui, false, icon, color, m.name.as_str(), &mlbl);
                                                        let mr = if let Some(tip) = tip { mr.on_hover_text(tip) } else { mr };
                                                        if mr.clicked() { select_linked_mod = Some(m.kind.clone()); }
                                                    }
                                                });
                                            }
                                        }
                                    });
                                }
                            }
                        });
                    });
                }
            }
        });
        let live = layers.iter().filter(|l| !l.deleted).count();
        let (mut layer_sec, layer_hdr) = outliner_section_header(
            ui, fold, "Object layers",
            icons::with(icons::STACK, &tf("Object layers ({0})", &[&live.to_string()])),
            false,
            |ui| {
                if header_icon_btn(ui, icons::EYE, t("Show all")) { layer_action = Some(LayerAction::ShowAll); }
                if header_icon_btn(ui, icons::PENCIL_SIMPLE, t("Edit all")) { layer_action = Some(LayerAction::EditAll); }
                if header_icon_btn(ui, icons::PLUS, t("New layer")) { layer_action = Some(LayerAction::New); }
            },
        );
        layer_sec.show_body_indented(&layer_hdr, ui, |ui| {
            for (i, l) in layers.iter().enumerate().filter(|(_, l)| !l.deleted) {
                if !filter.is_empty() && !l.name.to_ascii_lowercase().contains(&filter) { continue; }
                if team && !crate::team_ui::shown(app, &l.owner) { continue; }
                let id = i as u16;
                let opened = app.layer_open.contains(&id);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if theme::row_switch(ui, true, if opened { icons::CARET_DOWN } else { icons::CARET_RIGHT }, "", t("Show the objects of the layer")).clicked() { toggle_layer_open = Some(id); }
                    if theme::row_switch(ui, l.visible, icons::EYE, icons::EYE_SLASH, t("Visible")).clicked() { layer_action = Some(LayerAction::Visible(id)); }
                    if l.game && l.hidden {
                        ui.add_sized(vec2(18.0, 18.0), egui::Label::new(RichText::new(icons::PROHIBIT).color(theme::pal().warn))).on_hover_text(t("Objects of the game the server hides, with the DayZ Editor Loader. Show the layer to see them; right-click one in the view to put it back."));
                    } else if l.game {
                        // The objects of the game's own world: never changed or exported.
                        ui.add_sized(vec2(18.0, 18.0), egui::Label::new(RichText::new(icons::LOCK_SIMPLE).color(theme::pal().text_dim))).on_hover_text(t("Objects of the game. They stay as the game has them and are not exported."));
                    } else if theme::row_switch(ui, l.editable, icons::PENCIL_SIMPLE, icons::PENCIL_SIMPLE_SLASH, t("Editable")).clicked() { layer_action = Some(LayerAction::Editable(id)); }
                    // On a world of the game: what Build gives the server.
                    if game_project && !l.game {
                        let (color, tip) = if l.export {
                            (theme::pal().accent, t("Goes to the server at Build, with every other layer marked for export. Right-click: Include in export."))
                        } else {
                            (theme::pal().text_dim, t("Stays out of the server: not marked for export. Right-click: Include in export."))
                        };
                        let icon = if l.export { icons::CLOUD_ARROW_UP } else { icons::CLOUD_SLASH };
                        ui.add_sized(vec2(18.0, 18.0), egui::Label::new(RichText::new(icon).color(color))).on_hover_text(tip);
                    }
                    // A layer of someone else in team work: locked until unlocked here.
                    if foreign[i] || unlocked[i] {
                        let (icon, tip) = if foreign[i] {
                            (icons::LOCK_SIMPLE, tf("The layer of {0}. Click to work on it anyway.", &[&l.owner]))
                        } else {
                            (icons::LOCK_SIMPLE_OPEN, tf("The layer of {0}, unlocked. Click to leave it again.", &[&l.owner]))
                        };
                        if ui.add(egui::Button::new(icon).small().selected(foreign[i])).on_hover_text(tip).clicked() { layer_action = Some(LayerAction::Unlock(id)); }
                    }
                    if let Some((_, name)) = app.layer_rename.as_mut().filter(|(r, _)| *r == id) {
                        let edit = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                        edit.request_focus();
                        edit.scroll_to_me(Some(egui::Align::Center));
                        if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            layer_action = Some(LayerAction::Rename(id, name.clone()));
                        }
                        return;
                    }
                    let mut text = RichText::new(format!("{}{}", l.name, by(&l.owner)));
                    if !layer_open[i] { text = text.weak(); }
                    if !l.export { text = text.italics(); }
                    let row = theme::list_row(ui, active == id, icons::STACK, theme::pal().kind_layer, text, &counts.get(i).copied().unwrap_or(0).to_string()).on_hover_text(t("Click: active layer (new objects go here). Ctrl+click: turn editing on or off."));
                    if row.clicked() && !l.game {
                        layer_action = Some(if ui.input(|i| i.modifiers.command) { LayerAction::Editable(id) } else { LayerAction::Active(id) });
                    }
                    row.context_menu(|ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        if l.game {
                            if l.hidden {
                                ui.weak(t("Objects of the game the server hides, with the DayZ Editor Loader."));
                                if ui.button(icons::with(icons::EYE, &t("Show all on the server again"))).clicked() { show_hidden_layer = Some(id); ui.close_menu(); }
                            } else {
                                ui.weak(t("Objects of the game. They stay as the game has them and are not exported."));
                            }
                            if ui.button(t("Rename")).clicked() { start_rename = Some((id, l.name.clone())); ui.close_menu(); }
                            return;
                        }
                        if ui.button(t("Edit only this layer")).clicked() { layer_action = Some(LayerAction::Solo(id)); ui.close_menu(); }
                        if ui.button(t("Select objects")).clicked() { layer_action = Some(LayerAction::Select(id)); ui.close_menu(); }
                        if ui.add_enabled(has_selection, egui::Button::new(t("Move selection here"))).clicked() { layer_action = Some(LayerAction::MoveSelection(id)); ui.close_menu(); }
                        let mut export = l.export;
                        if ui.checkbox(&mut export, t("Include in export")).clicked() { layer_action = Some(LayerAction::Export(id)); ui.close_menu(); }
                        let mut satellite = l.satellite;
                        if ui.checkbox(&mut satellite, t("Bake into the satellite")).on_hover_text(t("Turn it off for a layer of wrecks, rubbish or fences, so baking objects into the satellite image leaves them out.")).clicked() { layer_action = Some(LayerAction::Satellite(id)); ui.close_menu(); }
                        let mut snow = l.snow;
                        if ui.checkbox(&mut snow, t("Snow on its objects")).on_hover_text(t("Turn it off so the generator Snow on buildings puts no snow on the objects of this layer. They still keep snow off what is under them.")).clicked() { layer_action = Some(LayerAction::Snow(id)); ui.close_menu(); }
                        if team {
                            ui.separator();
                            ui.menu_button(icons::with(icons::USER, &t("Owner")), |ui| {
                                if let Some(p) = crate::team_ui::person_menu(app, ui, &l.owner) { layer_action = Some(LayerAction::Owner(id, p)); }
                            });
                        }
                        ui.separator();
                        if ui.button(t("Rename")).clicked() { start_rename = Some((id, l.name.clone())); ui.close_menu(); }
                        if ui.add_enabled(id != 0, egui::Button::new(t("Delete layer, keep objects"))).clicked() { layer_action = Some(LayerAction::Delete(id)); ui.close_menu(); }
                        if ui.add_enabled(id != 0, egui::Button::new(t("Delete layer and objects"))).clicked() { layer_action = Some(LayerAction::DeleteWithObjects(id)); ui.close_menu(); }
                    });
                });
                if opened {
                    ui.indent(("layer_objects_indent", id), |ui| layer_object_list(app, ui, id, &mut object_action));
                }
            }
        });
        outliner_section(fold, "Objects", icons::with(icons::CUBE, &tf("Objects ({0})", &[&total_objects.to_string()])), total_objects == 0).show(ui, |ui| {
            const ROW_H: f32 = 22.0;
            let spacing = ui.spacing().item_spacing.y;
            let stride = ROW_H + spacing;
            let n = visible_objs.len();
            if n == 0 {
                return;
            }
            let start_y = ui.cursor().top();
            let clip = ui.clip_rect();
            if scroll {
                if let Some(pos) = visible_objs.iter().position(|(m, _)| selected_models.contains(m)) {
                    let y = start_y + pos as f32 * stride;
                    let rect = egui::Rect::from_min_size(egui::pos2(ui.cursor().left(), y), egui::vec2(ui.available_width(), ROW_H));
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
            }
            // During a collapse/expand animation, egui can clip an out-of-view body to an empty or
            // inverted Rect::NOTHING (top = +inf, bottom = -inf). Guard against first > last so
            // slicing `visible_objs[first..last]` can never panic while keeping total height intact.
            let (first, last) = if !clip.is_positive() {
                (0, 0)
            } else {
                let first = (((clip.top() - start_y) / stride).floor() as isize - 1).clamp(0, n as isize) as usize;
                let last = (((clip.bottom() - start_y) / stride).ceil() as isize + 1).clamp(first as isize, n as isize) as usize;
                (first, last)
            };
            if first > 0 {
                ui.add_space((first as f32 * stride - spacing).max(0.0));
            }
            for &(m, count) in &visible_objs[first..last] {
                let path = app.doc.as_ref().map(|d| d.world.objects.models[m as usize].path.clone()).unwrap_or_default();
                let name = path.rsplit('\\').next().unwrap_or(&path);
                let lit = selected_models.contains(&m);
                let row = theme::list_row(ui, lit, icons::CUBE, theme::pal().kind_model, name, &format!("×{count}")).on_hover_text(&path);
                if row.clicked() { select_model = Some(m); }
                row.context_menu(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    // The nearest object of the model to the camera.
                    let spot = app.doc.as_ref().and_then(|d| {
                        let c = app.camera.pos;
                        d.world.objects.iter().filter(|(_, o)| o.model == m).min_by(|(_, a), (_, b)| {
                            let dist = |o: &dz_core::objects::Obj| (o.x - c[0]).powi(2) + (o.z - c[2]).powi(2);
                            dist(a).total_cmp(&dist(b))
                        }).map(|(_, o)| dz_core::goto::Spot { x: o.x, z: o.z, radius: 20.0 })
                    });
                    if let Some(s) = crate::goto::menu(ui, spot) { fly = Some(s); }
                    if let Some((which, skip)) = crate::skip_lists::leave_out_menu(app, ui, std::slice::from_ref(&path)) { crate::skip_lists::set(app, which, std::slice::from_ref(&path), skip); }
                    if ui.button(icons::with(icons::FOLDER_OPEN, &t("Show in asset browser"))).clicked() { reveal = Some(path.clone()); ui.close_menu(); }
                    if ui.button(t("Select objects")).clicked() { select_model = Some(m); ui.close_menu(); }
                });
            }
            if last < n {
                ui.add_space(((n - last) as f32 * stride - spacing).max(0.0));
            }
        });
    });
    app.outliner_rev = app.selection_rev;
    if let Some(p) = reveal { app.show_in_browser(&p); }
    if let Some(s) = fly { crate::goto::fly_to(app, s); }
    if let Some(i) = select_keypoint {
        app.shape.keypoint = Some(i);
        app.mode = Mode::KeyPoints;
    }
    if select_model.is_some() || shape_pick.is_some() || select_route.is_some() || select_modifier.is_some() {
        app.leave_browser();
    }
    if let Some(m) = select_model {
        let shift = ui.input(|i| i.modifiers.shift);
        app.select_model(m, if shift { crate::app::Pick::Add } else { crate::app::Pick::Replace });
    }
    if let Some(l) = toggle_layer_open {
        if !app.layer_open.remove(&l) { app.layer_open.insert(l); }
    }
    match object_action {
        Some(LayerObjectAction::Select(id, add)) => app.pick_objects(vec![id], if add { crate::app::Pick::Add } else { crate::app::Pick::Replace }),
        Some(LayerObjectAction::Fly(s)) => crate::goto::fly_to(app, s),
        Some(LayerObjectAction::Hide(id, hide)) => app.hide_game_objects(&[id], hide),
        Some(LayerObjectAction::MoveTo(id, to)) => {
            app.pick_objects(vec![id], crate::app::Pick::Replace);
            app.layer_action(LayerAction::MoveSelection(to));
        }
        Some(LayerObjectAction::Delete(id)) => {
            app.pick_objects(vec![id], crate::app::Pick::Replace);
            app.delete_selection();
        }
        Some(LayerObjectAction::Reveal(p)) => app.show_in_browser(&p),
        None => {}
    }
    if let Some(l) = show_hidden_layer {
        let ids: Vec<u32> = app.doc.as_ref().map(|d| d.world.objects.iter().filter(|(_, o)| o.layer() == l).map(|(id, _)| id).collect()).unwrap_or_default();
        app.hide_game_objects(&ids, false);
    }
    if let Some(a) = layer_action {
        if matches!(a, LayerAction::Rename(..)) { app.layer_rename = None; }
        app.layer_action(a);
    }
    if start_rename.is_some() { app.layer_rename = start_rename; }
    if let Some(i) = toggle_open { if !app.shape_open.remove(&i) { app.shape_open.insert(i); } }
    if let Some((l, s, add)) = shape_pick {
        if !add { app.shape.selection.clear(); }
        app.shape.vertices.clear();
        if !app.shape.selection.remove(&(l, s)) { app.shape.selection.insert((l, s)); }
        app.selected_generator = None;
    }
    if let Some((from, shape, to)) = shape_move {
        if from != to {
            if let Some(d) = &mut app.doc {
                let before = d.world.shape_layers.clone();
                if shape < d.world.shape_layers[from].shapes.len() {
                    let moved = d.world.shape_layers[from].shapes.remove(shape);
                    d.world.shape_layers[to].shapes.push(moved);
                    d.history.push(t("Edit shape"), dz_core::edit::Change::Shapes(before));
                    app.shape.selection.clear();
                }
            }
        }
    }
    if let Some(id) = delete_route.and_then(|i| app.doc.as_ref().and_then(|d| d.world.routes.get(i)).map(|r| r.id)) { crate::deleting::request(app, crate::deleting::Target::Route(id)); }
    if select_route.is_some() {
        app.line.selected_route = select_route;
        app.line.selected_point = None;
        app.line.action = LineAction::Edit;
        app.mode = Mode::Lines;
    }
    if let Some(a) = shape_action {
        if matches!(a, ShapeAction::Rename(..)) { app.shape_rename = None; }
        app.shape_action(a);
    }
    if start_shape_rename.is_some() { app.shape_rename = start_shape_rename; }
    if let Some(key) = toggle_shape_item_open {
        if !app.shape_item_open.remove(&key) { app.shape_item_open.insert(key); }
    }
    if cancel_shape_item_rename { app.shape_item_rename = None; }
    if let Some((l, s, name)) = commit_shape_item_rename {
        app.shape_item_rename = None;
        if let Some(d) = &mut app.doc {
            let trimmed = name.trim().to_string();
            if d.world.shape_layers.get(l).and_then(|sl| sl.shapes.get(s)).is_some_and(|sh| sh.name() != trimmed) {
                let before = d.world.shape_layers.clone();
                d.world.shape_layers[l].shapes[s].set_name(trimmed);
                d.history.push(t("Rename"), dz_core::edit::Change::Shapes(before));
            }
        }
    }
    if start_shape_item_rename.is_some() { app.shape_item_rename = start_shape_item_rename; }
    if let Some(id) = select_linked_gen {
        app.selected_modifiers.clear();
        app.selected_generator = Some(id);
    }
    if let Some(kind) = select_linked_mod {
        app.selected_generator = None;
        match kind {
            LinkedModKind::Terrain(id) | LinkedModKind::StreamBed(id) => {
                app.selection.clear();
                app.whole = None;
                app.select_one_modifier(id);
            }
            LinkedModKind::Mask(_) => { app.selected_modifiers.clear(); app.mode = Mode::Paint; }
            LinkedModKind::Satellite(_) => { app.selected_modifiers.clear(); app.mode = Mode::Satellite; }
        }
    }
    if let Some((id, add)) = select_modifier {
        app.selection.clear();
        app.whole = None;
        app.selected_generator = None;
        if add {
            if !app.selected_modifiers.remove(&id) { app.selected_modifiers.insert(id); }
        } else {
            app.select_one_modifier(id);
        }
    }
    if let Some((id, on)) = toggle_modifier {
        if let Some(d) = &mut app.doc {
            let before = d.world.modifiers.clone();
            if let Some(at) = d.world.modifiers.iter().position(|m| m.id == id) {
                d.world.modifiers[at].enabled = on;
                let area = d.world.modifier_rect(&d.world.modifiers[at].clone());
                if let Some(r) = area {
                    d.world.recompose(Some(r));
                    d.history.push(t("Terrain modifier"), dz_core::edit::Change::Modifiers(before));
                    app.height_changed(r);
                } else {
                    d.history.push(t("Terrain modifier"), dz_core::edit::Change::Modifiers(before));
                }
            }
        }
    }
    if let Some((id, to_idx)) = move_modifier {
        if let Some(d) = &mut app.doc {
            let before = d.world.modifiers.clone();
            let area = d.world.move_modifier(id, to_idx);
            if d.world.modifiers != before {
                d.history.push(t("Reorder terrain modifiers"), dz_core::edit::Change::Modifiers(before));
                if let Some(r) = area {
                    app.height_changed(r);
                }
            }
        }
    }
    if let Some(id) = delete_modifier {
        let targets = if app.selected_modifiers.contains(&id) && app.selected_modifiers.len() > 1 {
            app.selected_modifiers.iter().copied().collect()
        } else {
            vec![id]
        };
        crate::deleting::request(app, crate::deleting::Target::Modifiers(targets));
    }
    if let Some((from, to)) = move_shape_layer {
        if let Some(d) = &mut app.doc {
            let before = d.world.shape_layers.clone();
            if d.world.move_shape_layer(from, to) {
                d.history.push(t("Reorder shape layers"), dz_core::edit::Change::Shapes(before));
                app.shape.selection = app.shape.selection.iter().map(|&(l, s)| (dz_core::world::remap_moved_index(l, from, to), s)).collect();
                app.shape_open = app.shape_open.iter().map(|&l| dz_core::world::remap_moved_index(l, from, to)).collect();
            }
        }
    }
    if cancel_outliner_rename {
        app.outliner_rename = None;
    }
    if let Some((id, new_name)) = rename_modifier {
        app.outliner_rename = None;
        let trimmed = new_name.trim();
        if !trimmed.is_empty() {
            if let Some(d) = &mut app.doc {
                let before = d.world.modifiers.clone();
                if let Some(m) = d.world.modifiers.iter_mut().find(|m| m.id == id) {
                    if m.name != trimmed {
                        m.name = trimmed.to_string();
                        d.history.push(t("Rename"), dz_core::edit::Change::Modifiers(before));
                    }
                }
            }
        }
    }
    if let Some((idx, new_name)) = rename_route {
        app.outliner_rename = None;
        let trimmed = new_name.trim();
        if !trimmed.is_empty() {
            if let Some(d) = &mut app.doc {
                let before = d.world.routes.clone();
                if let Some(r) = d.world.routes.get_mut(idx) {
                    if r.name != trimmed {
                        r.name = trimmed.to_string();
                        d.history.push(t("Rename"), dz_core::edit::Change::Routes(before));
                    }
                }
            }
        }
    }
    if start_outliner_rename.is_some() {
        app.outliner_rename = start_outliner_rename;
    }
}

/// Whether the Details show something with settings, not just the summary of the map.
fn has_details(app: &App) -> bool {
    !app.selected_modifiers.is_empty() || crate::library_ui::searchable(app).unwrap_or(!app.selection.is_empty() || (app.mode != Mode::Shapes && !app.shape.selection.is_empty()))
}

fn details(app: &mut App, ui: &mut egui::Ui) {
    let mut wanted = String::new();
    if has_details(app) {
        let w = ui.available_width();
        theme::search_field(ui, &mut app.details_filter, &t("Search settings..."), w).on_hover_text(t("Shows only the settings and groups whose names hold these words. The main buttons stay."));
        ui.add_space(2.0);
        wanted.clone_from(&app.details_filter);
    }
    if !(app.selection.is_empty() && !app.selected_modifiers.is_empty()) {
        if let Some(id) = app.selected_generator {
            crate::library_ui::instance_pinned_bar(app, ui, id);
        }
    }
    egui::ScrollArea::vertical().id_salt("det").auto_shrink([false, false]).show(ui, |ui| {
        if !details_search::scope(ui, &wanted, |ui| details_body(app, ui)) {
            ui.add_space(4.0);
            ui.weak(tf("No setting or group here is called {0}.", &[wanted.trim()]));
        }
    });
}

fn details_body(app: &mut App, ui: &mut egui::Ui) {
    if app.selection.is_empty() && !app.selected_modifiers.is_empty() {
        if let Some(id) = app.selected_modifier() {
            modifier_details(app, ui, id);
        } else {
            modifiers_details(app, ui);
        }
        return;
    }
    if crate::library_ui::details(app, ui) { return; }
    if app.mode != Mode::Shapes && app.selection.is_empty() && !app.shape.selection.is_empty() { shape_details(app, ui); return; }
    if app.selection.len() == 1 {
        let obj_id = *app.selection.iter().next().unwrap();
        object_details(app, ui);
        placement_section(app, ui, false);
        ground_sections(app, ui);
        replace_section(app, ui);
        let links = app.doc.as_ref().map(|d| linked_for_object(&d.world, obj_id)).unwrap_or_default();
        linked_section(app, ui, &links);
    } else if app.selection.len() > 1 {
        details_search::keep(ui, |ui| theme::details_head(ui, icons::SELECTION, theme::pal().kind_model, &selected_text(app.selection.len()), ""));
        if app.whole.is_none() { multi_transform_section(app, ui); }
        placement_section(app, ui, true);
        ground_sections(app, ui);
        crate::find_ui::bulk_section(app, ui);
        replace_section(app, ui);
    } else {
        map_summary(app, ui);
    }
}

/// The terrain and the surface under the selected objects, one or many. The ground of a map of
/// the game stays as the game has it.
fn ground_sections(app: &mut App, ui: &mut egui::Ui) {
    if app.ground_locked() { return; }
    terrain_under_section(app, ui);
    crate::maskmods::selection_section(app, ui);
}

/// The flags of several selected objects, each shown as set, cleared or mixed; changing one
/// sets it on all of them.
fn selection_flags(app: &mut App, ui: &mut egui::Ui) {
    let Some(doc) = &app.doc else { return };
    let objects: Vec<u32> = app.selection.iter().filter_map(|id| doc.world.objects.get(*id)).map(|o| o.flags).collect();
    if objects.is_empty() {
        return;
    }
    let mut set = None;
    let flags = [
        (FLAG_UNDERGROUND, t("Underground"), String::new()),
        (FLAG_ABSOLUTE, t("Fixed height, ignores the terrain"), t("The elevation is then measured from sea level")),
    ];
    for (flag, label, hint) in flags {
        let on = objects.iter().filter(|f| *f & flag != 0).count();
        let (all, mixed) = (on == objects.len(), on > 0 && on < objects.len());
        let mut shown = all;
        let r = details_search::widget(ui, &label, |ui, label| ui.add(egui::Checkbox::new(&mut shown, label).indeterminate(mixed)));
        let r = if hint.is_empty() { r } else { r.on_hover_text(hint) };
        if r.clicked() {
            // A mixed selection turns the flag on for all.
            set = Some((flag, !all, label));
        }
    }
    if let Some((flag, on, label)) = set {
        app.set_selection_flag(flag, on, &label);
    }
}

/// What the Details show with nothing selected: the map in a few lines, and where to click.
fn map_summary(app: &App, ui: &mut egui::Ui) {
    about(ui, &t("Click an object, a route, a generator or a modifier to see and change it here."));
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    ui.add_space(6.0);
    ui.label(RichText::new(&w.meta.name).strong().color(theme::pal().text_bright));
    let km = w.meta.size_m() / 1000.0;
    egui::Grid::new("map_summary").num_columns(2).spacing(vec2(12.0, 3.0)).show(ui, |ui| {
        let mut line = |label: String, value: String| { ui.label(RichText::new(label).color(theme::pal().text_dim)); ui.label(value); ui.end_row(); };
        line(t("Size"), format!("{km:.2} × {km:.2} km"));
        line(t("Objects"), w.objects.len().to_string());
        line(t("Routes"), w.routes.len().to_string());
        line(t("Generators"), w.generators.len().to_string());
        line(t("Surfaces"), w.layers.len().to_string());
        line(t("Terrain modifiers"), w.modifiers.len().to_string());
    });
}

/// Putting another model in place of the selected objects: dropped here from the Content
/// Browser, or the one chosen there. Where they stand, how they turn and their size stay.
/// The model or models chosen in the Content Browser, or else the one the Place tool places.
pub(crate) fn chosen_models(app: &App) -> Vec<String> {
    let mut chosen: Vec<String> = app.browser.selected.iter().filter_map(|p| if let crate::asset_browser::Pick::Model(m) = p { Some(m.clone()) } else { None }).collect();
    if chosen.is_empty() { chosen.extend(app.place.model.clone()); }
    chosen
}

fn replace_section(app: &mut App, ui: &mut egui::Ui) {
    // A whole road or generator is changed through its own settings, not model by model.
    if app.whole.is_some() {
        return;
    }
    let n = app.selection.len();
    section(ui, &icons::with(icons::SWAP, &t("Replace model")), false, |ui| {
        about(ui, &t("Puts another model in place of the selected objects; where they stand, how they are turned and their size stay."));
        let (_, dropped) = theme::model_drop_box(ui, vec2(ui.available_width(), 44.0), &tf("Drop a model here to replace {0} objects", &[&n.to_string()]), &t("Drop to replace"));
        let dropped: Vec<String> = dropped.iter().map(|m| (**m).clone()).collect();
        let chosen = chosen_models(app);
        let label = match chosen.len() {
            0 => t("Choose a model in the Content Browser"),
            1 => tf("Use {0}", &[chosen[0].rsplit('\\').next().unwrap_or(&chosen[0]).trim_end_matches(".p3d")]),
            k => tf("Use the {0} models chosen, at random", &[&k.to_string()]),
        };
        let use_chosen = ui.add_enabled(!chosen.is_empty(), egui::Button::new(icons::with(icons::SWAP, &label))).on_hover_text(t("The models selected in the Content Browser; with several, each object takes one of them.")).clicked();
        theme::check(ui, &mut app.replace_keep_ground, t("Rest on the ground as the old model did")).on_hover_text(t("A model whose bottom lies higher or lower than the old one's is raised or lowered so that it stands on the ground the same way. Objects at a fixed height keep it."));
        if !dropped.is_empty() {
            app.replace_selection(&dropped);
        } else if use_chosen {
            app.replace_selection(&chosen);
        }
    });
}

/// Tilting the selected objects with the slope under them, now or as they are moved.
/// "1 object selected" or "5 objects selected".
pub(crate) fn selected_text(n: usize) -> String {
    if n == 1 { t("1 object selected") } else { tf("{0} objects selected", &[&n.to_string()]) }
}

/// Where the selected objects belong and how they sit on the ground: their layer, the flags
/// of several (one object shows its own in Transform) and tilting them to the ground.
fn placement_section(app: &mut App, ui: &mut egui::Ui, flags: bool) {
    section(ui, &icons::with(icons::STACK, &t("Placement")), true, |ui| {
        selection_layer(app, ui);
        if flags { selection_flags(app, ui); }
        ground_fit(app, ui);
    });
}

fn ground_fit(app: &mut App, ui: &mut egui::Ui) {
    details_search::item(ui, &[&t("Align to the ground"), &t("Stick to the ground")], |ui| ui.horizontal_wrapped(|ui| {
        if ui.button(t("Align to the ground")).on_hover_text(t("Tilts the selected objects to the ground under them now.")).clicked() { app.align_selection_to_ground(); }
        if ui.checkbox(&mut app.settings.align_to_ground, t("Stick to the ground")).on_hover_text(t("Moved and turned objects tilt with the ground under them.")).changed() { app.settings.save(); }
    }));
}

/// Layer of the selected objects, with a way to move them to another one.
fn selection_layer(app: &mut App, ui: &mut egui::Ui) {
    let Some(doc) = &app.doc else { return };
    let Some(first) = app.selection.iter().next().and_then(|id| doc.world.objects.get(*id)) else { return };
    let mut chosen = first.layer();
    let current = chosen;
    let layers: Vec<(u16, String)> = doc.world.object_layers.iter().enumerate().filter(|(_, l)| !l.deleted).map(|(i, l)| (i as u16, l.name.clone())).collect();
    row(ui, &t("Layer"), |ui| {
        let shown = layers.iter().find(|(i, _)| *i == current).map(|(_, n)| n.clone()).unwrap_or_default();
        egui::ComboBox::from_id_salt("sel_layer").selected_text(shown).show_ui(ui, |ui| {
            for (i, n) in &layers { ui.selectable_value(&mut chosen, *i, n); }
        });
    });
    if chosen != current { app.layer_action(LayerAction::MoveSelection(chosen)); }
}

#[derive(Clone)]
enum LinkedModKind {
    Terrain(u64),
    StreamBed(u64),
    Mask(u32),
    Satellite(u32),
}

#[derive(Clone)]
struct LinkedMod {
    kind: LinkedModKind,
    name: String,
    enabled: bool,
}

#[derive(Clone)]
struct LinkedGen {
    id: u64,
    name: String,
    kind_name: &'static str,
    mods: Vec<LinkedMod>,
}

fn collect_linked_gen(w: &dz_core::world::World, g: &dz_core::library::GeneratorInstance) -> LinkedGen {
    let mut mods = Vec::new();
    if let Some(id) = g.modifier {
        if let Some(m) = w.modifiers.iter().find(|m| m.id == id) {
            mods.push(LinkedMod { kind: LinkedModKind::Terrain(id), name: m.name.clone(), enabled: m.enabled });
        }
    }
    if let Some(id) = g.river_modifier {
        if let Some(m) = w.modifiers.iter().find(|m| m.id == id) {
            mods.push(LinkedMod { kind: LinkedModKind::StreamBed(id), name: m.name.clone(), enabled: m.enabled });
        }
    }
    if let Some(id) = g.mask_modifier {
        if let Some(m) = w.mask_mods.modifiers.iter().find(|m| m.id == id) {
            mods.push(LinkedMod { kind: LinkedModKind::Mask(id), name: m.name.clone(), enabled: m.enabled });
        }
    }
    if let Some(id) = g.sat_modifier {
        if let Some(m) = w.sat.modifiers.iter().find(|m| m.id == id) {
            mods.push(LinkedMod { kind: LinkedModKind::Satellite(id), name: m.name.clone(), enabled: m.enabled });
        }
    }
    LinkedGen { id: g.id, name: g.name.clone(), kind_name: g.kind.type_name(), mods }
}

fn linked_for_object(w: &dz_core::world::World, obj_id: u32) -> Vec<LinkedGen> {
    w.generators.iter().filter(|g| g.objects.contains(&obj_id)).map(|g| collect_linked_gen(w, g)).collect()
}

fn linked_for_shape(w: &dz_core::world::World, layer_name: &str, shape_idx: usize) -> Vec<LinkedGen> {
    use dz_core::library::GenTarget;
    w.generators.iter().filter(|g| match &g.target {
        GenTarget::Shape { layer, index } => layer == layer_name && *index == shape_idx,
        GenTarget::Layer(layer) => layer == layer_name,
        _ => false,
    }).map(|g| collect_linked_gen(w, g)).collect()
}

fn toggle_linked_mod(app: &mut App, kind: &LinkedModKind, on: bool) {
    match *kind {
        LinkedModKind::Terrain(id) | LinkedModKind::StreamBed(id) => {
            if let Some(d) = &mut app.doc {
                let before = d.world.modifiers.clone();
                if let Some(at) = d.world.modifiers.iter().position(|m| m.id == id) {
                    d.world.modifiers[at].enabled = on;
                    let area = d.world.modifier_rect(&d.world.modifiers[at].clone());
                    if let Some(r) = area {
                        d.world.recompose(Some(r));
                        d.history.push(t("Terrain modifier"), dz_core::edit::Change::Modifiers(before));
                        app.height_changed(r);
                    } else {
                        d.history.push(t("Terrain modifier"), dz_core::edit::Change::Modifiers(before));
                    }
                }
            }
        }
        LinkedModKind::Mask(id) => {
            app.ensure_mod_layers();
            let Some(d) = app.doc.as_mut() else { return };
            let before = d.world.mask_mods.modifiers.clone();
            let touched = d.world.mask_set_enabled(id, on);
            d.history.push(t("Mask modifier"), dz_core::edit::Change::MaskMods(before));
            if let Some(r) = touched { app.mask_recomposed(r); }
        }
        LinkedModKind::Satellite(id) => {
            app.ensure_mod_layers();
            let Some(d) = app.doc.as_mut() else { return };
            let before = d.world.sat.modifiers.clone();
            let touched = d.world.sat_set_enabled(id, on);
            d.history.push(t("Satellite modifier"), dz_core::edit::Change::Satellite(before));
            if let Some(r) = touched { app.satellite_changed(r); }
        }
    }
}

fn delete_linked_mod(app: &mut App, kind: &LinkedModKind) {
    match *kind {
        LinkedModKind::Terrain(id) | LinkedModKind::StreamBed(id) => {
            crate::deleting::request(app, crate::deleting::Target::Modifiers(vec![id]));
        }
        LinkedModKind::Mask(id) => {
            crate::deleting::request(app, crate::deleting::Target::MaskModifier(id));
        }
        LinkedModKind::Satellite(id) => {
            crate::satellite::remove_tiles(app, id, &t("Delete satellite modifier"));
        }
    }
}

fn linked_mod_inline(app: &mut App, ui: &mut egui::Ui, m: &LinkedMod) {
    let (icon, color, kind_label, terrain_id) = match m.kind {
        LinkedModKind::Terrain(id) => (icons::MOUNTAINS, theme::pal().kind_terrain, t("Terrain modifier"), Some(id)),
        LinkedModKind::StreamBed(id) => (icons::MOUNTAINS, theme::pal().kind_terrain, t("Stream bed modifier"), Some(id)),
        LinkedModKind::Mask(_) => (icons::PAINT_BRUSH, theme::pal().kind_shape, t("Mask modifier"), None),
        LinkedModKind::Satellite(_) => (icons::GLOBE, theme::pal().kind_model, t("Satellite modifier"), None),
    };
    let mut toggle = false;
    let mut delete = false;
    if details_search::active() {
        // Found by its name or by a setting in it; what is found is shown without the switches.
        let head = |ui: &mut egui::Ui| { theme::list_row(ui, false, icon, color, m.name.as_str(), &kind_label); };
        details_search::under(ui, &[&m.name, &kind_label], 22.0, 12.0, head, |ui| {
            if let Some(id) = terrain_id { details_search::quietly(ui, |ui| { ui.push_id(("inline_mod_body", id), |ui| modifier_details(app, ui, id)); }); }
        });
        return;
    }
    if let Some(mod_id) = terrain_id {
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), ui.make_persistent_id(("inline_mod", mod_id)), false);
        let header = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if theme::row_switch(ui, true, if state.is_open() { icons::CARET_DOWN } else { icons::CARET_RIGHT }, "", String::new()).clicked() {
                state.toggle(ui);
            }
            if theme::row_switch(ui, m.enabled, icons::EYE, icons::EYE_SLASH, t("Visible")).clicked() {
                toggle = true;
            }
            let label = if m.enabled { RichText::new(m.name.as_str()) } else { RichText::new(m.name.as_str()).weak() };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_sized([20.0, 20.0], egui::Button::new(RichText::new(icons::TRASH).size(12.0)).frame(false)).on_hover_text(t("Delete")).clicked() {
                    delete = true;
                }
                if theme::list_row(ui, false, icon, if m.enabled { color } else { theme::pal().text_dim }, label, &kind_label).clicked() {
                    state.toggle(ui);
                }
            });
        }).response;
        state.show_body_indented(&header, ui, |ui| {
            ui.push_id(("inline_mod_body", mod_id), |ui| modifier_details(app, ui, mod_id));
        });
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(18.0);
            if theme::row_switch(ui, m.enabled, icons::EYE, icons::EYE_SLASH, t("Visible")).clicked() {
                toggle = true;
            }
            let label = if m.enabled { RichText::new(m.name.as_str()) } else { RichText::new(m.name.as_str()).weak() };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_sized([20.0, 20.0], egui::Button::new(RichText::new(icons::TRASH).size(12.0)).frame(false)).on_hover_text(t("Delete")).clicked() {
                    delete = true;
                }
                theme::list_row(ui, false, icon, if m.enabled { color } else { theme::pal().text_dim }, label, &kind_label);
            });
        });
    }
    if toggle { toggle_linked_mod(app, &m.kind, !m.enabled); }
    if delete { delete_linked_mod(app, &m.kind); }
}

fn linked_section(app: &mut App, ui: &mut egui::Ui, links: &[LinkedGen]) {
    if links.is_empty() { return; }
    section(ui, &icons::with(icons::MAGIC_WAND, &t("Generators and modifiers")), true, |ui| {
        let default_open = links.len() == 1;
        for (idx, g) in links.iter().enumerate() {
            if idx > 0 {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);
            }
            if details_search::active() {
                let head = |ui: &mut egui::Ui| { theme::list_row(ui, false, icons::MAGIC_WAND, theme::pal().kind_generator, RichText::new(g.name.as_str()).strong(), &t(g.kind_name)); };
                details_search::under(ui, &[&g.name], 22.0, 0.0, head, |ui| {
                    for m in &g.mods { linked_mod_inline(app, ui, m); }
                    crate::library_ui::instance_details(app, ui, g.id);
                });
                continue;
            }
            let mut run = false;
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), ui.make_persistent_id(("inline_gen", g.id)), default_open);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if theme::row_switch(ui, true, if state.is_open() { icons::CARET_DOWN } else { icons::CARET_RIGHT }, "", String::new()).clicked() {
                    state.toggle(ui);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_sized([22.0, 22.0], egui::Button::new(RichText::new(icons::PLAY).color(theme::pal().on_accent).size(11.0)).fill(theme::pal().accent)).on_hover_text(t("Generate")).clicked() {
                        run = true;
                    }
                    if theme::list_row(ui, false, icons::MAGIC_WAND, theme::pal().kind_generator, RichText::new(g.name.as_str()).strong(), &t(g.kind_name)).clicked() {
                        state.toggle(ui);
                    }
                });
            });
            if !g.mods.is_empty() {
                ui.add_space(2.0);
                for m in &g.mods {
                    linked_mod_inline(app, ui, m);
                }
            }
            state.show_body_unindented(ui, |ui| {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);
                crate::library_ui::instance_details(app, ui, g.id);
            });
            if run { crate::library_ui::run_generator(app, g.id); }
        }
    });
}

fn multi_transform_section(app: &mut App, ui: &mut egui::Ui) {
    let Some(doc) = &app.doc else { return };
    let Some(first) = app.selection.iter().find_map(|id| doc.world.objects.get(*id)).copied() else { return };
    let (mut yaw, mut pitch, mut roll, mut scale) = (first.yaw, first.pitch, first.roll, first.scale);
    let (y0, p0, r0, s0) = (yaw, pitch, roll, scale);
    let (mut done, mut scale_changed, mut reset_scale) = (false, false, false);
    let has_scale = (scale - 1.0).abs() > 1e-4;
    section(ui, &icons::with(icons::ARROWS_OUT_CARDINAL, &t("Transform")), true, |ui| {
        let [x, y, z] = theme::AXIS;
        done |= theme::vector_row(ui, &t("Rotation"), &mut [(&mut yaw, 0.5, y, t("Yaw")), (&mut pitch, 0.25, x, t("Pitch")), (&mut roll, 0.25, z, t("Roll"))]);
        let scale_tip = format!("{}\n{}", t("Reset scale"), t("Sets the selected objects back to their own size."));
        let (sc, sd, sr) = theme::scalar_row_with_action(ui, &t("Scale"), &mut scale, 0.01, theme::pal().text_dim, icons::ARROW_COUNTER_CLOCKWISE, &scale_tip, has_scale);
        scale_changed = sc;
        done |= sd;
        reset_scale = sr;
    });
    if reset_scale { app.reset_selection_scale(); return; }

    let (dy, dp, dr, ds) = ((yaw - y0).abs() > 1e-5, (pitch - p0).abs() > 1e-5, (roll - r0).abs() > 1e-5, scale_changed || (scale - s0).abs() > 1e-5);
    let drag_id = ui.id().with("multi_xform_before");
    if dy || dp || dr || ds {
        let Some(doc) = &mut app.doc else { return };
        if ui.data(|d| d.get_temp::<Vec<(u32, dz_core::objects::Obj)>>(drag_id)).is_none() {
            let before: Vec<_> = app.selection.iter().filter_map(|id| doc.world.objects.get(*id).map(|o| (*id, *o))).collect();
            ui.data_mut(|d| d.insert_temp(drag_id, before));
        }
        let mut area: Option<dz_core::terrain::Rect> = None;
        for id in app.selection.iter().copied() {
            let Some(mut o) = doc.world.objects.get(id).copied() else { continue };
            if dy { o.yaw = yaw; }
            if dp { o.pitch = pitch; }
            if dr { o.roll = roll; }
            if ds { o.scale = scale; }
            doc.world.objects.update(id, o);
            if let Some(r) = doc.world.sync_attached(id) {
                area = Some(area.map_or(r, |a| a.union(r)));
            }
        }
        doc.dirty.objects = true;
        if let Some(r) = area { app.height_changed(r); }
        app.selection_rev += 1;
    }
    if done {
        if let (Some(before), Some(doc)) = (ui.data_mut(|d| d.remove_temp::<Vec<(u32, dz_core::objects::Obj)>>(drag_id)), &mut app.doc) {
            let change: Vec<_> = before.into_iter().filter_map(|(id, b)| {
                let n = doc.world.objects.get(id).copied()?;
                (n != b).then_some((id, Some(b), Some(n)))
            }).collect();
            if !change.is_empty() {
                doc.history.push(t("Transform objects"), dz_core::edit::Change::Objects(change));
            }
        }
    }
}

fn object_details(app: &mut App, ui: &mut egui::Ui) {
    let id = *app.selection.iter().next().unwrap();
    let Some(doc) = &mut app.doc else { return };
    let Some(before) = doc.world.objects.get(id).copied() else { return };
    let mut o = before;
    let path = doc.world.objects.model_path(&o).to_string();
    let mut done = false;
    let mut free_variant = false;
    let file = path.rsplit('\\').next().unwrap_or(&path).to_string();
    let folder = path[..path.len() - file.len()].trim_end_matches('\\').to_string();
    details_search::keep(ui, |ui| theme::details_head(ui, icons::CUBE, theme::pal().kind_model, &file, &folder));
    section(ui, &icons::with(icons::ARROWS_OUT_CARDINAL, &t("Transform")), true, |ui| {
        let [x, y, z] = theme::AXIS;
        done |= theme::vector_row(ui, &t("Location"), &mut [(&mut o.x, 0.1, x, "X".into()), (&mut o.elevation, 0.02, y, t("Elevation")), (&mut o.z, 0.1, z, "Z".into())]);
        done |= theme::vector_row(ui, &t("Rotation"), &mut [(&mut o.yaw, 0.5, y, t("Yaw")), (&mut o.pitch, 0.25, x, t("Pitch")), (&mut o.roll, 0.25, z, t("Roll"))]);
        let has_scale = (o.scale - 1.0).abs() > 1e-4;
        let scale_tip = format!("{}\n{}", t("Reset scale"), t("Sets the selected objects back to their own size."));
        let (_, scale_done, reset_scale) = theme::scalar_row_with_action(ui, &t("Scale"), &mut o.scale, 0.01, theme::pal().text_dim, icons::ARROW_COUNTER_CLOCKWISE, &scale_tip, has_scale);
        done |= scale_done;
        if reset_scale {
            o.scale = 1.0;
            done = true;
        }
        ui.add_space(2.0);
        let mut under = o.flags & FLAG_UNDERGROUND != 0;
        if theme::check(ui, &mut under, t("Underground")).changed() { o.flags ^= FLAG_UNDERGROUND; done = true; }
        let mut abs = o.flags & FLAG_ABSOLUTE != 0;
        if theme::check(ui, &mut abs, t("Fixed height, ignores the terrain")).on_hover_text(t("The elevation is then measured from sea level")).changed() {
            let ground = doc.world.height.sample(o.x, o.z);
            o.elevation += if abs { ground } else { -ground };
            o.flags ^= FLAG_ABSOLUTE;
            done = true;
        }
        // The game sets the height of these from the ground under their land contact points.
        let info = app.db.get(&path);
        if dz_core::model_info::stands_on_contacts(&info) && o.flags & FLAG_ABSOLUTE == 0 {
            ui.add_space(2.0);
            ui.colored_label(theme::pal().warn, icons::with(icons::INFO, &t("Stands on the ground")))
                .on_hover_text(t("This model has placement = slopelandcontact: the game puts its land contact points on the ground and does not use the elevation, so it cannot be raised or sunk. Its copy without land contact (_nolc) keeps the elevation it is given."));
            if let Some(free) = app.db.free_variant(&path) {
                let name = free.rsplit('\\').next().unwrap_or(&free).trim_end_matches(".p3d").to_string();
                if ui.button(tf("Use {0}, which can be raised", &[&name])).on_hover_text(t("Puts the copy without land contact in place of the selected objects of this kind. They stay where they are shown.")).clicked() {
                    free_variant = true;
                }
            }
        }
    });
    if free_variant {
        app.use_free_variants();
        return;
    }
    if o != before {
        doc.world.objects.update(id, o);
        doc.dirty.objects = true;
        if let Some(r) = doc.world.sync_attached(id) { app.height_changed(r); }
        app.selection_rev += 1;
    }
    if done {
        let d = app.doc.as_mut().unwrap();
        if let Some(now) = d.world.objects.get(id).copied() {
            if now != before {
                d.history.push(t("Transform objects"), dz_core::edit::Change::Objects(vec![(id, Some(before), Some(now))]));
            }
        }
    }
}

fn modifier_details(app: &mut App, ui: &mut egui::Ui, id: u64) {
    let Some(doc) = &mut app.doc else { return };
    let Some(index) = doc.world.modifiers.iter().position(|m| m.id == id) else { app.selected_modifiers.remove(&id); return };
    let mut m = doc.world.modifiers[index].clone();
    let mut remove = false;
    let mut follow: Option<(u32, bool)> = None;
    section(ui, &icons::with(icons::MOUNTAINS, &t("Terrain modifier")), true, |ui| {
        row(ui, &t("Name"), |ui| { ui.text_edit_singleline(&mut m.name); });
        theme::check(ui, &mut m.enabled, t("Enabled"));
        row(ui, &t("Effect"), |ui| {
            egui::ComboBox::from_id_salt("mm").selected_text(match m.mode { ModMode::Flatten => t("Flatten"), ModMode::Offset => t("Offset"), ModMode::Fill => t("Fill"), ModMode::Cut => t("Cut") }).show_ui(ui, |ui| {
                ui.selectable_value(&mut m.mode, ModMode::Flatten, t("Flatten"));
                ui.selectable_value(&mut m.mode, ModMode::Offset, t("Offset"));
                ui.selectable_value(&mut m.mode, ModMode::Fill, t("Fill"));
                ui.selectable_value(&mut m.mode, ModMode::Cut, t("Cut"));
            });
        });
        match &mut m.shape {
            ModShape::Circle { radius } => slider(ui, &t("Radius"), radius, 1.0..=500.0, true),
            ModShape::Pond { depth, blend, bank, .. } => {
                slider(ui, &t("Depth"), depth, 0.3..=30.0, false);
                slider(ui, &t("Blend"), blend, 0.0..=80.0, false);
                slider(ui, &t("Bank width m"), bank, 0.0..=100.0, false);
            }
            ModShape::Line { half_width, .. } => {
                let mut width = *half_width * 2.0;
                slider(ui, &t("Width"), &mut width, 1.0..=80.0, false);
                *half_width = width * 0.5;
            }
            ModShape::Rect { half_x, half_z } => {
                slider(ui, "X", half_x, 0.5..=300.0, true);
                slider(ui, "Z", half_z, 0.5..=300.0, true);
            }
            ModShape::Stamp { size, height, .. } => crate::stamps_ui::details(ui, size, height, &mut m.yaw),
        }
        slider(ui, &t("Blend"), &mut m.falloff, 0.0..=120.0, false);
        slider(ui, &t("Height offset"), &mut m.amount, -50.0..=50.0, false);
        if let Some(object) = m.attached {
            let mut on = m.follow;
            if theme::check(ui, &mut on, t("The ground follows the height of the object")).changed() { follow = Some((object, on)); }
        }
        if m.follow {
            if let Some(v) = m.target { ui.weak(tf("Levelled to {0} m, the height of the object", &[&format!("{v:.2}")])); }
        } else {
            let mut fixed = m.target.is_some();
            if theme::check(ui, &mut fixed, t("Fixed target height")).changed() { m.target = if fixed { Some(0.0) } else { None }; }
            if let Some(v) = &mut m.target { row(ui, &t("Height"), |ui| { ui.add(egui::DragValue::new(v).speed(0.1)); }); }
        }
        if m.attached.is_none() {
            slider(ui, "X", &mut m.x, 0.0..=30000.0, false);
            slider(ui, "Z", &mut m.z, 0.0..=30000.0, false);
        }
        remove = details_search::keep(ui, |ui| ui.button(t("Remove modifier"))).clicked();
    });
    if remove {
        crate::deleting::request(app, crate::deleting::Target::Modifiers(vec![id]));
        return;
    }
    if let Some((object, on)) = follow {
        app.set_pad_follow(&[object], on);
        return;
    }
    if m != doc.world.modifiers[index] {
        let (old, new) = (doc.world.modifiers[index].clone(), m.clone());
        doc.world.modifiers[index] = m;
        let area = [doc.world.modifier_rect(&old), doc.world.modifier_rect(&new)].into_iter().flatten().reduce(|a, b| a.union(b));
        doc.history.revision += 1;
        doc.dirty.objects = true;
        if let Some(r) = area {
            doc.world.recompose(Some(r));
            app.height_changed(r);
        }
        // A stamp changes the ground roads are laid on: those over it are graded again.
        if old.is_form() || new.is_form() {
            let square = |m: &dz_core::world::TerrainModifier| { let r = m.reach(); [m.x - r, m.z - r, m.x + r, m.z + r] };
            let (a, b) = (square(&old), square(&new));
            app.regrade_routes_in([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
        }
    }
}

fn modifiers_details(app: &mut App, ui: &mut egui::Ui) {
    let Some(doc) = &app.doc else { return };
    let selected: Vec<dz_core::world::TerrainModifier> = doc.world.modifiers.iter().filter(|m| app.selected_modifiers.contains(&m.id)).cloned().collect();
    if selected.is_empty() {
        app.selected_modifiers.clear();
        return;
    }
    let ids: Vec<u64> = selected.iter().map(|m| m.id).collect();
    let mode_name = |m: ModMode| match m {
        ModMode::Flatten => t("Flatten"),
        ModMode::Offset => t("Offset"),
        ModMode::Fill => t("Fill"),
        ModMode::Cut => t("Cut"),
    };
    let first_f32 = |iter: &mut dyn Iterator<Item = f32>| -> f32 { iter.next().unwrap_or(0.0) };
    let on = selected.iter().filter(|m| m.enabled).count();
    let (all_enabled, mixed_enabled) = (on == selected.len(), on > 0 && on < selected.len());
    let first_mode = selected[0].mode;
    let same_mode = selected.iter().all(|m| m.mode == first_mode);

    let all_circle = selected.iter().all(|m| matches!(m.shape, ModShape::Circle { .. }));
    let all_pond = selected.iter().all(|m| matches!(m.shape, ModShape::Pond { .. }));
    let all_line = selected.iter().all(|m| matches!(m.shape, ModShape::Line { .. }));
    let all_rect = selected.iter().all(|m| matches!(m.shape, ModShape::Rect { .. }));
    let all_stamp = selected.iter().all(|m| matches!(m.shape, ModShape::Stamp { .. }));

    let mut circle_r = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Circle { radius } => Some(radius), _ => None }));
    let mut pond_d = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Pond { depth, .. } => Some(depth), _ => None }));
    let mut pond_b = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Pond { blend, .. } => Some(blend), _ => None }));
    let mut pond_bank = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Pond { bank, .. } => Some(bank), _ => None }));
    let mut line_w = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Line { half_width, .. } => Some(half_width * 2.0), _ => None }));
    let mut rect_x = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Rect { half_x, .. } => Some(half_x), _ => None }));
    let mut rect_z = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Rect { half_z, .. } => Some(half_z), _ => None }));
    let mut stamp_size = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Stamp { size, .. } => Some(size), _ => None }));
    let mut stamp_height = first_f32(&mut selected.iter().filter_map(|m| match m.shape { ModShape::Stamp { height, .. } => Some(height), _ => None }));
    let mut stamp_yaw = selected[0].yaw;

    let mut falloff = selected[0].falloff;
    let mut amount = selected[0].amount;
    let attached_objs: Vec<u32> = selected.iter().filter_map(|m| m.attached).collect();
    let follow_on = selected.iter().filter(|m| m.attached.is_some() && m.follow).count();
    let (all_follow, mixed_follow) = (!attached_objs.is_empty() && follow_on == attached_objs.len(), follow_on > 0 && follow_on < attached_objs.len());
    let non_follow: Vec<&dz_core::world::TerrainModifier> = selected.iter().filter(|m| !m.follow).collect();
    let fixed_on = non_follow.iter().filter(|m| m.target.is_some()).count();
    let (all_fixed, mixed_fixed) = (!non_follow.is_empty() && fixed_on == non_follow.len(), fixed_on > 0 && fixed_on < non_follow.len());
    let mut target_h = non_follow.iter().find_map(|m| m.target).unwrap_or(0.0);

    details_search::keep(ui, |ui| theme::details_head(ui, icons::MOUNTAINS, theme::pal().kind_terrain, &tf("{0} terrain modifiers selected", &[&selected.len().to_string()]), ""));

    let mut toggle: Option<bool> = None;
    let mut set_mode: Option<ModMode> = None;
    let mut set_circle_r = None;
    let mut set_pond_d = None;
    let mut set_pond_b = None;
    let mut set_pond_bank = None;
    let mut set_line_w = None;
    let mut set_rect_x = None;
    let mut set_rect_z = None;
    let mut set_stamp_size = None;
    let mut set_stamp_height = None;
    let mut set_stamp_yaw = None;
    let mut set_falloff = None;
    let mut set_amount = None;
    let mut set_follow: Option<bool> = None;
    let mut set_fixed: Option<bool> = None;
    let mut set_target_h: Option<f32> = None;
    let mut remove = false;

    section(ui, &icons::with(icons::MOUNTAINS, &t("Terrain modifiers")), true, |ui| {
        let mut shown = all_enabled;
        let label = t("Enabled");
        if details_search::widget(ui, &label, |ui, label| ui.add(egui::Checkbox::new(&mut shown, label).indeterminate(mixed_enabled))).clicked() {
            toggle = Some(!all_enabled);
        }
        let mode_label = if same_mode { mode_name(first_mode) } else { t("Mixed") };
        row(ui, &t("Effect"), |ui| {
            let mut chosen = if same_mode { Some(first_mode) } else { None };
            egui::ComboBox::from_id_salt("mm_multi").selected_text(mode_label).show_ui(ui, |ui| {
                for m in [ModMode::Flatten, ModMode::Offset, ModMode::Fill, ModMode::Cut] {
                    if ui.selectable_value(&mut chosen, Some(m), mode_name(m)).clicked() {
                        set_mode = Some(m);
                    }
                }
            });
        });
        if all_circle {
            if slider_changed(ui, &t("Radius"), &mut circle_r, 1.0..=500.0, true) { set_circle_r = Some(circle_r); }
        } else if all_pond {
            if slider_changed(ui, &t("Depth"), &mut pond_d, 0.3..=30.0, false) { set_pond_d = Some(pond_d); }
            if slider_changed(ui, &t("Blend"), &mut pond_b, 0.0..=80.0, false) { set_pond_b = Some(pond_b); }
            if slider_changed(ui, &t("Bank width m"), &mut pond_bank, 0.0..=100.0, false) { set_pond_bank = Some(pond_bank); }
        } else if all_line {
            if slider_changed(ui, &t("Width"), &mut line_w, 1.0..=80.0, false) { set_line_w = Some(line_w * 0.5); }
        } else if all_rect {
            if slider_changed(ui, "X", &mut rect_x, 0.5..=300.0, true) { set_rect_x = Some(rect_x); }
            if slider_changed(ui, "Z", &mut rect_z, 0.5..=300.0, true) { set_rect_z = Some(rect_z); }
        } else if all_stamp {
            let changed_size = crate::theme::slider_field(ui, &t("Size m"), crate::theme::ValueField::new(&mut stamp_size, 4.0..=4000.0).logarithmic(true)).changed();
            let changed_h = crate::theme::slider_field(ui, &t("Height m"), crate::theme::ValueField::new(&mut stamp_height, -300.0..=300.0)).changed();
            let changed_yaw = crate::theme::slider_field(ui, &t("Turn"), crate::theme::ValueField::new(&mut stamp_yaw, -180.0..=180.0).suffix("°")).changed();
            if changed_size { set_stamp_size = Some(stamp_size); }
            if changed_h { set_stamp_height = Some(stamp_height); }
            if changed_yaw { set_stamp_yaw = Some(stamp_yaw); }
        } else {
            ui.weak(t("Mixed shapes; shared settings below apply to all."));
        }
        if slider_changed(ui, &t("Blend"), &mut falloff, 0.0..=120.0, false) { set_falloff = Some(falloff); }
        if slider_changed(ui, &t("Height offset"), &mut amount, -50.0..=50.0, false) { set_amount = Some(amount); }
        if !attached_objs.is_empty() {
            let mut on = all_follow;
            let flabel = t("The ground follows the height of the object");
            if details_search::widget(ui, &flabel, |ui, label| ui.add(egui::Checkbox::new(&mut on, label).indeterminate(mixed_follow))).clicked() {
                set_follow = Some(!all_follow);
            }
        }
        if !non_follow.is_empty() {
            let mut fixed = all_fixed;
            let hlabel = t("Fixed target height");
            if details_search::widget(ui, &hlabel, |ui, label| ui.add(egui::Checkbox::new(&mut fixed, label).indeterminate(mixed_fixed))).clicked() {
                set_fixed = Some(!all_fixed);
            }
            if fixed_on > 0 {
                row(ui, &t("Height"), |ui| {
                    if ui.add(egui::DragValue::new(&mut target_h).speed(0.1)).changed() {
                        set_target_h = Some(target_h);
                    }
                });
            }
        }
        remove = details_search::keep(ui, |ui| ui.button(t("Remove modifiers"))).clicked();
    });
    if remove {
        crate::deleting::request(app, crate::deleting::Target::Modifiers(ids));
        return;
    }
    if let Some(on) = set_follow {
        app.set_pad_follow(&attached_objs, on);
        return;
    }
    let any_discrete = toggle.is_some() || set_mode.is_some() || set_fixed.is_some();
    let any_change = any_discrete
        || set_circle_r.is_some() || set_pond_d.is_some() || set_pond_b.is_some() || set_pond_bank.is_some()
        || set_line_w.is_some() || set_rect_x.is_some() || set_rect_z.is_some()
        || set_stamp_size.is_some() || set_stamp_height.is_some() || set_stamp_yaw.is_some()
        || set_falloff.is_some() || set_amount.is_some() || set_target_h.is_some();
    if !any_change { return; }

    if let Some(doc) = &mut app.doc {
        let before = doc.world.modifiers.clone();
        let mut area: Option<dz_core::terrain::Rect> = None;
        let mut form_bounds: Option<[f32; 4]> = None;
        let mut grow_bounds = |m: &dz_core::world::TerrainModifier| {
            if m.is_form() {
                let reach = m.reach();
                let b = [m.x - reach, m.z - reach, m.x + reach, m.z + reach];
                form_bounds = Some(match form_bounds {
                    Some(a) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
                    None => b,
                });
            }
        };
        for i in 0..doc.world.modifiers.len() {
            if !app.selected_modifiers.contains(&doc.world.modifiers[i].id) { continue; }
            let old = doc.world.modifiers[i].clone();
            let m = &mut doc.world.modifiers[i];
            if let Some(v) = toggle { m.enabled = v; }
            if let Some(v) = set_mode { m.mode = v; }
            if let (Some(v), ModShape::Circle { radius }) = (set_circle_r, &mut m.shape) { *radius = v; }
            if let (Some(v), ModShape::Pond { depth, .. }) = (set_pond_d, &mut m.shape) { *depth = v; }
            if let (Some(v), ModShape::Pond { blend, .. }) = (set_pond_b, &mut m.shape) { *blend = v; }
            if let (Some(v), ModShape::Pond { bank, .. }) = (set_pond_bank, &mut m.shape) { *bank = v; }
            if let (Some(v), ModShape::Line { half_width, .. }) = (set_line_w, &mut m.shape) { *half_width = v; }
            if let (Some(v), ModShape::Rect { half_x, .. }) = (set_rect_x, &mut m.shape) { *half_x = v; }
            if let (Some(v), ModShape::Rect { half_z, .. }) = (set_rect_z, &mut m.shape) { *half_z = v; }
            if let (Some(v), ModShape::Stamp { size, .. }) = (set_stamp_size, &mut m.shape) { *size = v; }
            if let (Some(v), ModShape::Stamp { height, .. }) = (set_stamp_height, &mut m.shape) { *height = v; }
            if let Some(v) = set_stamp_yaw { m.yaw = v; }
            if let Some(v) = set_falloff { m.falloff = v; }
            if let Some(v) = set_amount { m.amount = v; }
            if !m.follow {
                if let Some(fixed) = set_fixed {
                    m.target = if fixed { Some(m.target.unwrap_or(0.0)) } else { None };
                }
                if let Some(v) = set_target_h {
                    if m.target.is_some() { m.target = Some(v); }
                }
            }
            if *m != old {
                let new_m = m.clone();
                if let Some(r) = [doc.world.modifier_rect(&old), doc.world.modifier_rect(&new_m)].into_iter().flatten().reduce(|a, b| a.union(b)) {
                    area = Some(area.map_or(r, |a| a.union(r)));
                }
                grow_bounds(&old);
                grow_bounds(&new_m);
            }
        }
        if doc.world.modifiers != before {
            if any_discrete {
                doc.history.push(t("Terrain modifier"), dz_core::edit::Change::Modifiers(before));
            } else {
                doc.history.revision += 1;
            }
            doc.dirty.objects = true;
            if let Some(r) = area {
                doc.world.recompose(Some(r));
                app.height_changed(r);
            }
            if let Some(b) = form_bounds {
                app.regrade_routes_in(b);
            }
        }
    }
}

#[allow(dead_code)]
pub(crate) fn bottom_panel(app: &mut App, ui: &mut egui::Ui) {
    bottom_panel_with_right(app, ui, |_, _| {});
}

pub(crate) fn bottom_panel_with_right(app: &mut App, ui: &mut egui::Ui, right_actions: impl FnOnce(&mut App, &mut egui::Ui)) {
    ui.horizontal(|ui| {
        // What the log took in while it was not open is read once it is.
        if app.bottom == BottomTab::Output { app.log_seen = app.log.len(); }
        let unseen = &app.log[app.log_seen.min(app.log.len())..];
        let (errors, warnings) = (unseen.iter().filter(|l| l.level >= 2).count(), unseen.iter().filter(|l| l.level == 1).count());
        let latest = unseen.iter().rev().find(|l| l.level >= 1).map(|l| l.text.clone());
        for (tab, icon, name) in [(BottomTab::Content, icons::SQUARES_FOUR, "Content Browser"), (BottomTab::Output, icons::TERMINAL_WINDOW, "Output Log"), (BottomTab::Build, icons::HAMMER, "Build")] {
            let r = tool_button(ui, app.bottom == tab, &icons::with(icon, &t(name)));
            if tab == BottomTab::Output && errors + warnings > 0 {
                // A mark on the button: red for errors, amber for warnings, with how many.
                let (n, color, glyph) = if errors > 0 { (errors, theme::pal().error, icons::X_CIRCLE) } else { (warnings, theme::pal().warn, icons::WARNING) };
                let text = format!("{glyph} {n}");
                let galley = ui.painter().layout_no_wrap(text, egui::FontId::proportional(11.0), Color32::BLACK);
                let pill = egui::Rect::from_min_size(egui::pos2(r.rect.right() - galley.size().x * 0.5 - 6.0, r.rect.top() - 7.0), vec2(galley.size().x + 8.0, 15.0));
                let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.id().with("log_badge")));
                p.rect_filled(pill, 7.5, color);
                p.galley(pill.center() - galley.size() * 0.5, galley, Color32::BLACK);
                let mut tip = tf("{0} errors, {1} warnings since the log was last open", &[&errors.to_string(), &warnings.to_string()]);
                if let Some(l) = &latest { tip = format!("{tip}\n{l}"); }
                let r = r.on_hover_text(tip);
                if r.clicked() { app.bottom = tab; }
            } else if r.clicked() {
                app.bottom = tab;
            }
        }
        if app.bottom == BottomTab::Content {
            ui.separator();
            ui.add(crate::theme::ValueField::new(&mut app.settings.library_tile, 48.0..=240.0).show_value(false).text(icons::MAGNIFYING_GLASS_PLUS));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            right_actions(app, ui);
        });
    });
    match app.bottom {
        BottomTab::Content => crate::asset_browser::ui(app, ui),
        BottomTab::Output => output_log(app, ui),
        BottomTab::Build => build_tab(app, ui),
    }
}

pub(crate) fn output_log(app: &mut App, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show_rows(ui, 15.0, app.log.len(), |ui, range| {
        for l in &app.log[range] {
            let c = match l.level { 2 => theme::pal().error, 1 => theme::pal().warn, _ => theme::pal().text };
            ui.label(RichText::new(&l.text).monospace().color(c));
        }
    });
}

/// The key the built PBOs are signed with.
fn sign_key_row(app: &mut App, ui: &mut egui::Ui) {
    let key = app.settings.tools.sign_key.clone();
    let mut changed = false;
    row(ui, &t("Key"), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !key.as_os_str().is_empty() && ui.small_button(icons::X).on_hover_text(t("Do not sign")).clicked() {
                app.settings.tools.sign_key = Default::default();
                changed = true;
            }
            if ui.button(t("Choose key...")).on_hover_text(t("A private key (.biprivatekey) made with DSUtils of DayZ Tools")).clicked() {
                let start = key.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| app.settings.tools.dayz_tools.join("Bin").join("DsUtils"));
                if let Some(f) = rfd::FileDialog::new().add_filter("BI private key", &["biprivatekey"]).set_directory(start).pick_file() {
                    app.settings.tools.sign_key = f;
                    changed = true;
                }
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if key.as_os_str().is_empty() {
                    ui.weak(t("Not signed"));
                } else {
                    let ok = key.is_file();
                    let shown = key.display().to_string();
                    let lbl = ui.add(egui::Label::new(RichText::new(&shown).color(if ok { theme::pal().text } else { theme::pal().warn })).truncate());
                    lbl.on_hover_text(if ok { shown } else { t("The file is not there") });
                }
            });
        });
    });
    if !key.as_os_str().is_empty() {
        let public = dz_core::build::public_key(&key);
        let pub_name = public.file_name().unwrap_or_default().to_string_lossy();
        ui.add_space(2.0);
        if public.is_file() {
            let mut job = egui::text::LayoutJob::default();
            job.append(icons::CHECK_CIRCLE, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(12.0), color: theme::pal().ok, ..Default::default() });
            job.append(&tf("Every PBO gets its .bisign; {0} goes into Keys of the mod for servers.", &[&pub_name]), 5.0, egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: theme::pal().text_dim, ..Default::default() });
            ui.add(egui::Label::new(job).wrap());
        } else {
            ui.add(egui::Label::new(RichText::new(icons::with(icons::WARNING, &tf("No {0} next to the key: servers need the public key to let the mod in.", &[&pub_name]))).small().color(theme::pal().warn)).wrap());
        }
    }
    if changed {
        app.settings.save();
    }
}

/// Folders of the work drive built into the map's mod besides the map: buildings and other
/// content, each its own PBO.
fn build_folders(app: &mut App, ui: &mut egui::Ui) {
    use dz_core::build::BuildFolder;
    let root = app.settings.tools.work_drive.clone();
    let Some(doc) = &mut app.doc else { return };
    let id = doc.world.meta.map_id.clone();
    let before = doc.world.meta.build_folders.clone();
    let list = &mut doc.world.meta.build_folders;
    // Folders in the map's folder not listed yet, offered switched off.
    for f in dz_core::build::mod_folders(&root, &id) {
        if !list.iter().any(|b| b.folder.eq_ignore_ascii_case(&f)) {
            list.push(BuildFolder { enabled: false, ..BuildFolder::new(&f) });
        }
    }
    let mut remove = None;
    let mut warn = None;
    if !list.is_empty() {
        egui::Frame::new()
            .fill(theme::pal().card)
            .stroke(egui::Stroke::new(1.0_f32, theme::pal().border))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, b) in list.iter_mut().enumerate() {
                    let bg = if i % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                    ui.push_id(("build_folder", i), |ui| {
                        egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(5, 2)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut b.enabled, "").on_hover_text(t("Build this folder"));
                                let missing = !root.join(&b.folder).is_dir();
                                let text = format!("{}.pbo  ←  {}", b.pbo_name(&id), b.folder);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button(icons::X).on_hover_text(t("Remove from the list")).clicked() { remove = Some(i); }
                                    ui.checkbox(&mut b.binarize, t("Binarise")).on_hover_text(t("Off packs the files as they are, for models that are binarised already"));
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        let col = if missing { theme::pal().warn } else if b.enabled { theme::pal().text } else { theme::pal().text_dim };
                                        ui.add(egui::Label::new(RichText::new(text).color(col)).truncate())
                                            .on_hover_text(if missing { t("The folder is not on the work drive") } else { b.folder.clone() });
                                    });
                                });
                            });
                        });
                    });
                }
            });
        ui.add_space(4.0);
    }
    if let Some(i) = remove { list.remove(i); }
    ui.horizontal(|ui| {
        if ui.button(icons::with(icons::FOLDER_SIMPLE_PLUS, &t("Add folder..."))).clicked() {
            for dir in rfd::FileDialog::new().set_title(t("Add folder...")).set_directory(&root).pick_folders().unwrap_or_default() {
                match dir.strip_prefix(&root) {
                    Ok(rel) => {
                        let f = BuildFolder::new(&rel.to_string_lossy());
                        if !f.folder.is_empty() && !list.iter().any(|b| b.folder.eq_ignore_ascii_case(&f.folder)) { list.push(f); }
                    }
                    Err(_) => warn = Some(t("The folder has to be on the work drive")),
                }
            }
        }
    });
    about(ui, &t("Each folder becomes a PBO of its own, with its path on the work drive as the prefix, so models keep the paths the map uses."));
    if doc.world.meta.build_folders != before {
        // Folders only offered, not chosen, do not count as a change.
        let chosen = |l: &[BuildFolder]| l.iter().filter(|b| b.enabled || !b.binarize).cloned().collect::<Vec<_>>();
        if chosen(&doc.world.meta.build_folders) != chosen(&before) || doc.world.meta.build_folders.len() < before.len() {
            doc.history.revision += 1;
        }
    }
    if let Some(w) = warn { app.warn(w); }
}

/// Controls column of the Build tab: environment status, build actions and options in collapsible sections.
fn build_controls(app: &mut App, ui: &mut egui::Ui) {
    let problems = app.settings.tools.check();
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 6 }).show(ui, |ui| {
        let stroke = if problems.is_empty() { theme::pal().ok.gamma_multiply(0.55) } else { theme::pal().warn.gamma_multiply(0.75) };
        theme::card(ui, stroke, |ui| {
            if problems.is_empty() {
                let mut job = egui::text::LayoutJob::default();
                job.append(icons::CHECK_CIRCLE, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: theme::pal().ok, ..Default::default() });
                job.append(&t("DayZ Tools, game and work drive found"), 6.0, egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: theme::pal().text, ..Default::default() });
                ui.add(egui::Label::new(job).wrap());
            } else {
                for p in &problems {
                    ui.add(egui::Label::new(RichText::new(icons::with(icons::WARNING, p)).color(theme::pal().warn)).wrap());
                }
            }
        });
    });

    let free = app.doc.is_some() && app.task.is_none();
    let game = app.doc.as_ref().is_some_and(|d| d.world.meta.game_map.is_some());

    section(ui, &icons::with(icons::HAMMER, &t("Build")), true, |ui| {
        // The steps in order; a later step does the earlier ones too.
        if game {
            theme::button_columns(ui, 2, |c| {
                let steps = [
                    (icons::FLOPPY_DISK, "1. Write the mission", "Writes the server mission of this world with the placed objects, as chosen under Server objects.", 1u8),
                    (icons::PLAY, "2. Write and play", "Writes the mission, then starts a server on it, and the game if chosen below.", 2u8),
                ];
                for (i, &(icon, name, what, k)) in steps.iter().enumerate() {
                    let w = c[i].available_width();
                    let label = icons::with(icon, &t(name));
                    let button = if k == 2 {
                        egui::Button::new(RichText::new(label).color(theme::pal().on_accent))
                            .fill(theme::pal().accent)
                            .stroke(egui::Stroke::NONE)
                    } else {
                        egui::Button::new(label)
                    };
                    if c[i].add_enabled(free, button.min_size(vec2(w, 28.0))).on_hover_text(t(what)).clicked() {
                        match k { 1 => app.build(false), _ => app.build(true) }
                    }
                }
            });
        } else {
            theme::button_columns(ui, 3, |c| {
                let steps = [
                    (icons::EXPORT, "1. Export files", "Writes the terrain, surfaces, objects and config the PBO is made of.", 0u8),
                    (icons::PACKAGE, "2. Build PBO", "Exports, then packs the map with DayZ Tools.", 1u8),
                    (icons::PLAY, "3. Build and play", "Builds, then starts a server with the map, and the game if chosen below.", 2u8),
                ];
                for (i, &(icon, name, what, k)) in steps.iter().enumerate() {
                    let w = c[i].available_width();
                    let label = icons::with(icon, &t(name));
                    let button = if k == 2 {
                        egui::Button::new(RichText::new(label).color(theme::pal().on_accent))
                            .fill(theme::pal().accent)
                            .stroke(egui::Stroke::NONE)
                    } else {
                        egui::Button::new(label)
                    };
                    if c[i].add_enabled(free, button.min_size(vec2(w, 28.0))).on_hover_text(t(what)).clicked() {
                        match k { 0 => app.export_map(false), 1 => app.build(false), _ => app.build(true) }
                    }
                }
            });
        }
        ui.add_space(4.0);
        theme::check_row(ui, &mut app.settings.check_before_build, t("Check the map before building"))
            .on_hover_text(t("Errors, such as models or surface textures missing from the work drive, stop the build until they are fixed or you build anyway."));
        if !game && app.doc.as_ref().is_some_and(|d| !d.world.road_net.edges.is_empty()) {
            theme::check_row(ui, &mut app.settings.rebuild_roads_on_build, t("Rebuild generated roads"))
                .on_hover_text(t("Makes the models of generated roads, bridges, tunnels and railways fresh before packing. Leave off to pack the models already saved in the project, so an editor update does not change them on its own."));
        }
        ui.add_space(4.0);
        let folder = app.doc.as_ref().map(|d| app.settings.tools.work_drive.join(&d.world.meta.map_id));
        let cols = if folder.is_some() { 3 } else { 2 };
        theme::button_columns(ui, cols, |c| {
            let w0 = c[0].available_width();
            if c[0].add_enabled(free, egui::Button::new(icons::with(icons::LIST_CHECKS, &t("Check the map"))).min_size(vec2(w0, 24.0))).clicked() {
                crate::map_check::run(app, None);
            }
            let w1 = c[1].available_width();
            if c[1].add_enabled(free, egui::Button::new(icons::with(icons::PATH, &t("Generate navmesh..."))).min_size(vec2(w1, 24.0))).clicked() {
                app.generate_navmesh();
            }
            if let Some(dir) = folder {
                let w2 = c[2].available_width();
                if c[2].add(egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Open map folder"))).min_size(vec2(w2, 24.0))).clicked() {
                    app.open_folder(&dir);
                }
            }
        });
    });

    if game {
        section(ui, &icons::with(icons::CUBE, &t("Server objects")), true, |ui| {
            server_objects_section(app, ui);
        });
    }

    section(ui, &icons::with(icons::GAME_CONTROLLER, &t("Playing")), true, |ui| {
        theme::check_row(ui, &mut app.settings.with_client, t("Start the game client too"));
        theme::check_row(ui, &mut app.settings.use_player_start, t("Spawn at Player start"))
            .on_hover_text(t("Teleports the player to the editor's Player start point on every join. Leave off to use the vanilla or mission spawn points."));
        ui.add_space(4.0);
        let mut mods: Vec<String> = app.settings.extra_mods.split(';').map(str::trim).filter(|m| !m.is_empty()).map(String::from).collect();
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tf("Additional mods ({0})", &[&mods.len().to_string()])).color(theme::pal().label));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(icons::with(icons::FOLDER_SIMPLE_PLUS, &t("Add mod folder"))).clicked() {
                    for dir in rfd::FileDialog::new().set_title(t("Add mod folder")).pick_folders().unwrap_or_default() {
                        let path = dir.display().to_string();
                        if !mods.contains(&path) { mods.push(path); changed = true; }
                    }
                }
            });
        });
        if !mods.is_empty() {
            let mut remove = None;
            egui::Frame::new()
                .fill(theme::pal().card)
                .stroke(egui::Stroke::new(1.0_f32, theme::pal().border))
                .corner_radius(4)
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (i, m) in mods.iter().enumerate() {
                        let bg = if i % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                        ui.push_id(("mod", i), |ui| {
                            egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(5, 2)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(icons::FOLDER).color(theme::pal().text_dim));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button(icons::X).on_hover_text(t("Remove from the list")).clicked() { remove = Some(i); }
                                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                            ui.add(egui::Label::new(m).truncate()).on_hover_text(m);
                                        });
                                    });
                                });
                            });
                        });
                    }
                });
            if let Some(i) = remove { mods.remove(i); changed = true; }
        }
        if changed { app.settings.extra_mods = mods.join(";"); }
    });

    section(ui, &icons::with(icons::PACKAGE, &t("Also built into the mod")), true, |ui| {
        build_folders(app, ui);
    });

    section(ui, &icons::with(icons::SHIELD_CHECK, &t("Signing")), true, |ui| {
        sign_key_row(app, ui);
    });
}

/// Framed log output inside the Build tab.
fn build_output_list(app: &mut App, ui: &mut egui::Ui, max_height: Option<f32>) {
    egui::Frame::new()
        .fill(theme::pal().field)
        .stroke(egui::Stroke::new(1.0_f32, theme::pal().border))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            if app.log.is_empty() {
                ui.set_min_size(vec2(ui.available_width(), max_height.unwrap_or(ui.available_height()).max(40.0)));
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(t("No output yet.")).small().color(theme::pal().text_dim));
                });
                return;
            }
            let mut scroll = egui::ScrollArea::vertical().id_salt("b").stick_to_bottom(true).auto_shrink([false, false]);
            if let Some(h) = max_height { scroll = scroll.max_height(h); }
            scroll.show_rows(ui, 15.0, app.log.len(), |ui, range| {
                for l in &app.log[range] {
                    let c = match l.level { 2 => theme::pal().error, 1 => theme::pal().warn, _ => theme::pal().text };
                    ui.label(RichText::new(&l.text).small().monospace().color(c));
                }
            });
        });
}

/// Right-hand output column of the Build tab.
fn build_output_pane(app: &mut App, ui: &mut egui::Ui) {
    let errors = app.log.iter().filter(|l| l.level >= 2).count();
    let warnings = app.log.iter().filter(|l| l.level == 1).count();
    egui::Frame::new().inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let mut job = egui::text::LayoutJob::default();
            job.append(icons::TERMINAL_WINDOW, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: theme::pal().text_dim, ..Default::default() });
            job.append(&t("Latest output"), 6.0, egui::TextFormat { font_id: icons::strong(13.0), color: theme::pal().text_bright, ..Default::default() });
            ui.label(job);
            if errors > 0 {
                ui.label(RichText::new(format!("{} {errors}", icons::X_CIRCLE)).small().color(theme::pal().error));
            }
            if warnings > 0 {
                ui.label(RichText::new(format!("{} {warnings}", icons::WARNING)).small().color(theme::pal().warn));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(t("Full log")).on_hover_text(t("The Output Log tab, with errors and warnings marked.")).clicked() {
                    app.bottom = BottomTab::Output;
                }
            });
        });
        ui.add_space(4.0);
        build_output_list(app, ui, None);
    });
}

pub(crate) fn build_tab(app: &mut App, ui: &mut egui::Ui) {
    let avail = ui.available_size();
    if avail.x < 660.0 {
        egui::ScrollArea::vertical().id_salt("build_steps").auto_shrink([false, false]).show(ui, |ui| {
            build_controls(app, ui);
            section(ui, &icons::with(icons::TERMINAL_WINDOW, &t("Latest output")), true, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(t("Full log")).on_hover_text(t("The Output Log tab, with errors and warnings marked.")).clicked() {
                            app.bottom = BottomTab::Output;
                        }
                    });
                });
                ui.add_space(2.0);
                build_output_list(app, ui, Some(200.0));
            });
        });
        return;
    }
    let gap = 1.0;
    let left_w = ((avail.x - gap) * 0.56).clamp(380.0, 680.0).min(avail.x - 240.0);
    let right_w = (avail.x - left_w - gap).max(180.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(vec2(left_w, avail.y), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.set_min_size(vec2(left_w, avail.y));
            egui::ScrollArea::vertical().id_salt("build_steps").auto_shrink([false, false]).show(ui, |ui| {
                build_controls(app, ui);
            });
        });
        let (sep, _) = ui.allocate_exact_size(vec2(gap, avail.y), egui::Sense::hover());
        ui.painter().rect_filled(sep, 0.0, theme::pal().strip);
        ui.allocate_ui_with_layout(vec2(right_w, avail.y), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.set_min_size(vec2(right_w, avail.y));
            build_output_pane(app, ui);
        });
    });
}

fn path_choice(ui: &mut egui::Ui, label: &str, value: &mut Option<std::path::PathBuf>, choices: &[std::path::PathBuf], pick: impl FnOnce() -> Option<std::path::PathBuf>) {
    row(ui, label, |ui| {
        let shown = value.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| t("(none)"));
        egui::ComboBox::from_id_salt(label).width(ui.available_width() - 36.0).truncate().selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(value, None, t("(none)"));
            for c in choices { ui.selectable_value(value, Some(c.clone()), c.display().to_string()); }
        });
        if ui.button("…").clicked() {
            if let Some(p) = pick() { *value = Some(p); }
        }
    });
}

fn import_window(app: &mut App, ui: &mut egui::Ui, d: &mut ImportDialog, close: &mut bool) {
    let ImportDialog { plan, scan } = d;
    let file = |name: &'static str, ext: &'static [&'static str]| move || rfd::FileDialog::new().add_filter(name, ext).pick_file();
    let folder = || rfd::FileDialog::new().pick_folder();
    row(ui, &t("Name"), |ui| { ui.text_edit_singleline(&mut plan.name); });
    ui.add_space(4.0);
    path_choice(ui, &t("Heightmap"), &mut plan.asc, &scan.asc, file("ASC", &["asc"]));
    path_choice(ui, &t("Built world (WRP)"), &mut plan.wrp, &scan.wrp, file("WRP", &["wrp"]));
    let tiles: Vec<_> = scan.tile_dir.iter().cloned().collect();
    path_choice(ui, &t("Generated tiles"), &mut plan.tile_dir, &tiles, folder);
    path_choice(ui, &t("Satellite"), &mut plan.satellite, &scan.satellite, file("Image", &["bmp", "png", "tif"]));
    path_choice(ui, &t("Mask"), &mut plan.mask, &scan.mask, file("Image", &["bmp", "png", "tif"]));
    path_choice(ui, &t("Surfaces (layers.cfg)"), &mut plan.layers_cfg, &scan.layers_cfg, file("layers.cfg", &["cfg"]));
    path_choice(ui, &t("Terrain holes (holes.cfg)"), &mut plan.holes_cfg, &scan.holes_cfg, file("holes.cfg", &["cfg"]));
    path_choice(ui, &t("Surfaces of the map (CfgSurfaces)"), &mut plan.surfaces_cfg, &scan.surfaces_cfg, file("config.cpp", &["cpp", "hpp"]));
    if plan.surfaces_cfg.is_none() {
        ui.weak(t("No config of the map's own surfaces was found. A map with layers of its own textures needs one: choose it, or the layers get the surface of the game whose files they match, if any."));
    }
    path_choice(ui, &t("Roads (TV4P)"), &mut plan.tv4p, &scan.tv4p, file("Terrain Builder", &["tv4p"]));
    ui.weak(if plan.asc.is_some() { t("Terrain comes from the heightmap.") } else if plan.wrp.is_some() { t("Terrain comes from the WRP.") } else { t("Choose a heightmap or a WRP.") });
    crate::theme::slider_field(ui, &t("Surfaces per tile"), crate::theme::ValueField::new(&mut plan.max_tile_surfaces, 1..=6));
    ui.separator();
    ui.add_enabled(plan.wrp.is_some(), egui::Checkbox::new(&mut plan.objects_from_wrp, t("Objects from the WRP")));
    ui.horizontal(|ui| {
        ui.strong(t("Terrain Builder layers"));
        if ui.small_button(t("All")).clicked() { plan.layers.iter_mut().for_each(|l| l.import = true); }
        if ui.small_button(t("Visible only")).clicked() { plan.layers.iter_mut().for_each(|l| l.import = l.info.visible && l.info.objects > 0); }
        if ui.small_button(t("None")).clicked() { plan.layers.iter_mut().for_each(|l| l.import = false); }
        if ui.small_button(t("Add layers...")).clicked() {
            for p in rfd::FileDialog::new().add_filter("Terrain Builder", &["tv4l"]).pick_files().unwrap_or_default() {
                if plan.layers.iter().any(|l| l.path == p) { continue; }
                if let Ok(info) = dz_core::tv4l::read_info(&p) { plan.layers.push(dz_core::import::LayerFile { path: p, info, import: true }); }
            }
        }
    });
    ui.weak(t("Objects of the layers stand on the chosen heightmap, and models that follow the ground (path panels, barriers) come in level when tilted by less than 10°. A built world (WRP) has them as the game shows them."));
    if plan.objects_from_wrp && plan.wrp.is_some() && plan.layers.iter().any(|l| l.import) {
        ui.colored_label(theme::pal().warn, t("Objects from the WRP and from layers are both chosen; the same objects would come in twice."));
    }
    egui::ScrollArea::vertical().id_salt("import_layers").max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
        for l in &mut plan.layers {
            ui.horizontal(|ui| {
                ui.checkbox(&mut l.import, &l.info.name).on_hover_text(l.path.display().to_string());
                ui.weak(l.info.objects.to_string());
                if !l.info.visible { ui.weak(t("hidden in Terrain Builder")); }
            });
        }
    });
    if !plan.shapes.is_empty() {
        ui.strong(t("Shapes"));
        egui::ScrollArea::vertical().id_salt("import_shapes").max_height(110.0).auto_shrink([false, true]).show(ui, |ui| {
            for f in &mut plan.shapes {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut f.import, &f.name).on_hover_text(f.path.display().to_string());
                    ui.weak(format!("{}  {}", f.shapes, f.path.extension().map(|e| e.to_string_lossy().to_ascii_uppercase()).unwrap_or_default()));
                });
            }
        });
    }
    let chosen: u64 = plan.layers.iter().filter(|l| l.import).map(|l| l.info.objects as u64).sum();
    row(ui, &t("Template libraries"), |ui| {
        ui.label(tf("{0} files", &[&plan.libraries.len().to_string()]));
        if ui.button("…").clicked() {
            if let Some(d) = rfd::FileDialog::new().pick_folder() { plan.libraries = dz_core::tv4l::libraries_in(&d); }
        }
    });
    if chosen > 0 && plan.libraries.is_empty() {
        ui.colored_label(theme::pal().warn, t("Without template libraries the layers cannot be matched to models."));
    }
    if !plan.lists.is_empty() {
        ui.strong(t("Object lists (TXT)"));
        egui::ScrollArea::vertical().id_salt("import_lists").max_height(100.0).auto_shrink([false, true]).show(ui, |ui| {
            for (p, on) in &mut plan.lists {
                ui.checkbox(on, p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).on_hover_text(p.display().to_string());
            }
        });
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.add_enabled(plan.can_import(), egui::Button::new(t("Import"))).clicked() {
            app.run_import(plan.clone());
            *close = true;
        }
        if ui.button(t("Cancel")).clicked() { *close = true; }
        if chosen > 0 { ui.weak(tf("{0} objects will be imported", &[&chosen.to_string()])); }
    });
}

/// The folder of a new project and what will be in it; false while another project is there.
fn new_project_folder(ui: &mut egui::Ui, p: &mut NewProject) -> bool {
    row(ui, &t("Folder"), |ui| {
        ui.add(egui::TextEdit::singleline(&mut p.folder).desired_width(260.0));
        if ui.button("…").clicked() {
            let now = std::path::PathBuf::from(p.folder.trim());
            let mut pick = rfd::FileDialog::new();
            if now.is_dir() { pick = pick.set_directory(now); }
            if let Some(d) = pick.pick_folder() { p.folder = d.display().to_string(); }
        }
    });
    let taken = p.taken();
    row(ui, "", |ui| {
        ui.vertical(|ui| {
            ui.set_max_width(300.0);
            let Some(dir) = p.dir() else {
                ui.weak(t("Without a folder the project is not saved until you save it."));
                return;
            };
            ui.add(egui::Label::new(RichText::new(dir.display().to_string()).small().color(if taken { theme::pal().warn } else { theme::pal().text_dim })).truncate());
            if taken {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(theme::pal().warn, t("There is already a project in this folder."));
                    let free = p.free_name();
                    if ui.small_button(tf("Use {0}", &[&free])).clicked() { p.name = free; }
                });
            }
        });
    });
    !taken
}

fn new_project_presets(ui: &mut egui::Ui, p: &mut NewProject) {
    use dz_core::world::VanillaMap;
    let prev_layers = p.layers_preset;
    row(ui, &t("Surface layers"), |ui| {
        egui::ComboBox::from_id_salt("new_layers_preset").width(220.0).selected_text(p.layers_preset.label()).show_ui(ui, |ui| {
            for m in VanillaMap::ALL {
                ui.selectable_value(&mut p.layers_preset, m, m.label());
            }
        }).response.on_hover_text(t("Starting terrain surface textures and materials from this vanilla map. You can add or change layers later."));
    });
    if p.layers_preset != prev_layers {
        let layers = p.layers_preset.layers();
        p.place.shape_mask = dz_core::real_terrain::ShapeMask::for_layers(&layers);
        p.place.classify = dz_core::satgen::SatClassify::natural(&layers);
    }
    row(ui, &t("Map config"), |ui| {
        egui::ComboBox::from_id_salt("new_config_preset").width(220.0).selected_text(p.config_preset.label()).show_ui(ui, |ui| {
            for m in VanillaMap::ALL {
                ui.selectable_value(&mut p.config_preset, m, m.label());
            }
        }).response.on_hover_text(t("Base world class (CfgWorlds) this map inherits weather, lighting, sounds, and Central Economy defaults from."));
    });
}

fn dialogs(app: &mut App, ctx: &egui::Context) {
    crate::material_ui::window(app, ctx);
    let mut dialog = std::mem::replace(&mut app.dialog, Dialog::None);
    let mut open = true;
    let mut close = false;
    match &mut dialog {
        Dialog::None => {}
        Dialog::NewProject(p) => {
            egui::Window::new(t("New project")).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                theme::segmented(ui, &mut p.real, &[
                    (false, crate::icons::with(crate::icons::SQUARE, &t("Flat ground")), t("An empty map at one height.")),
                    (true, crate::icons::with(crate::icons::GLOBE_HEMISPHERE_EAST, &t("Real place")), t("The satellite picture, heights and OpenStreetMap shapes of a real place.")),
                ]);
                ui.add_space(4.0);
                if p.real {
                    row(ui, &t("Name"), |ui| { ui.text_edit_singleline(&mut p.name); });
                    new_project_presets(ui, p);
                    let free = new_project_folder(ui, p);
                    ui.add_space(4.0);
                    let families = app.road_families.clone();
                    crate::real_terrain_ui::ui(ui, p, &families);
                    ui.add_space(6.0);
                    let ready = crate::real_terrain_ui::ready(p);
                    let r = ui.add_enabled(ready.is_ok() && free && app.task.is_none(), egui::Button::new(crate::icons::with(crate::icons::DOWNLOAD_SIMPLE, &t("Download and create"))));
                    let r = match &ready { Err(e) => r.on_disabled_hover_text(e), Ok(()) => r };
                    if r.clicked() {
                        crate::real_terrain_ui::create(app, p);
                        close = true;
                    }
                    return;
                }
                row(ui, &t("Name"), |ui| { ui.text_edit_singleline(&mut p.name); });
                row(ui, &t("Size"), |ui| {
                    let text = |i: usize| { let (n, c) = SIZE_PRESETS[i]; format!("{n} × {c} m  =  {} m", n as f32 * c) };
                    egui::ComboBox::from_id_salt("size").width(220.0).selected_text(text(p.preset)).show_ui(ui, |ui| {
                        for i in 0..SIZE_PRESETS.len() { ui.selectable_value(&mut p.preset, i, text(i)); }
                    });
                });
                row(ui, &t("Base height"), |ui| { ui.add(egui::DragValue::new(&mut p.base).speed(1.0).suffix(" m")); });
                new_project_presets(ui, p);
                let free = new_project_folder(ui, p);
                ui.add_space(6.0);
                if ui.add_enabled(free && app.task.is_none(), egui::Button::new(t("Create"))).clicked() {
                    app.create_project(p);
                    close = true;
                }
            });
        }
        Dialog::Import(d) => {
            egui::Window::new(t("Import map")).collapsible(false).resizable(true).default_width(760.0).open(&mut open).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| import_window(app, ui, d, &mut close));
        }
        Dialog::RoadCatalog => crate::library_ui::road_catalog_window(app, ctx, &mut open),
        Dialog::BridgeKit => crate::kits_ui::window(app, ctx, &mut open),
        Dialog::SignKit => crate::sign_ui::window(app, ctx, &mut open),
        Dialog::Settings => settings_window(app, ctx, &mut open),
        Dialog::Delete(plan) => {
            if crate::deleting::window(app, ctx, plan, &mut open) { close = true; }
        }
        Dialog::Shortcuts => {
            let mut keys = app.settings.keys.clone();
            crate::keys::window(ctx, &mut keys, &mut app.key_capture, &mut open);
            if keys != app.settings.keys {
                app.settings.keys = keys;
                app.settings.save();
            }
        }
        Dialog::ProjectSettings => project_window(app, ctx, &mut open),
        Dialog::MapConfig => map_config_window(app, ctx, &mut open),
        Dialog::Export(only) => {
            if crate::exporting::window(app, ctx, *only, &mut open) { close = true; }
        }
        Dialog::About => {
            egui::Window::new(t("About")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
                ui.heading("DZ World Editor");
                ui.label(format!("{} {}", t("Version"), crate::updater::version()));
                ui.label(t("Built on the DayZForests and DayZ Road Studio engines."));
                ui.add_space(6.0);
                ui.label("Copyright (C) 2026 MrKamil404");
                ui.hyperlink_to(ORIGINAL_REPOSITORY, ORIGINAL_REPOSITORY);
                ui.label(t("Free software under the GNU GPL version 3, with no warranty."));
                ui.hyperlink_to(t("License and terms for changed versions"), NOTICE_URL).on_hover_text(NOTICE_URL);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(icons::GITHUB_LOGO);
                    ui.hyperlink_to(t("Source code on GitHub"), REPOSITORY).on_hover_text(REPOSITORY);
                });
                ui.horizontal(|ui| {
                    ui.label(icons::COFFEE);
                    ui.hyperlink_to(t("Buy me a coffee"), BUY_ME_A_COFFEE).on_hover_text(BUY_ME_A_COFFEE);
                });
            });
        }
        Dialog::LinkRepair { report, backups, result } => {
            let report = report.clone();
            let backups = backups.clone();
            let result = result.clone();
            let mut run = false;
            let mut open_backups = false;
            let pal = theme::pal();
            egui::Window::new(icons::with(icons::WRENCH, &t("Repair object links")))
                .collapsible(false)
                .resizable(false)
                .min_width(440.0)
                .max_width(520.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(RichText::new(t("Earlier versions had a background-save bug.")).strong());
                    ui.add_space(2.0);
                    ui.label(t("Saving without changing objects could disconnect generators, classic roads and attached modifiers from their objects. The objects stay on the map, but their links were cleared."));
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(pal.card)
                        .stroke(egui::Stroke::new(1.0_f32, pal.border))
                        .corner_radius(4)
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(t("Current project")).strong());
                            ui.add_space(2.0);
                            let line = |ui: &mut egui::Ui, label: String, ok: usize, total: usize| {
                                let color = if total > 0 && ok < total { pal.warn } else { pal.text };
                                ui.colored_label(color, tf("{0}: {1} / {2} linked", &[&label, &ok.to_string(), &total.to_string()]));
                            };
                            line(ui, t("Classic roads"), report.routes_with_objects, report.routes_total);
                            let mod_ok = report.modifiers_attached + report.modifiers_owned;
                            line(ui, t("Terrain modifiers"), mod_ok, report.modifiers_total);
                            line(ui, t("Generators"), report.generators_with_objects, report.generators_total);
                            if report.has_broken_links() {
                                ui.add_space(4.0);
                                ui.colored_label(pal.warn, t("Missing links detected. Auto-repair restores most road, modifier and shape/route generator links from geometry, but cannot guarantee every object."));
                            } else {
                                ui.add_space(4.0);
                                ui.colored_label(pal.ok, t("No missing object links detected."));
                            }
                        });
                    if let Some(res) = &result {
                        ui.add_space(6.0);
                        egui::Frame::new()
                            .fill(pal.plate)
                            .stroke(egui::Stroke::new(1.0_f32, pal.border))
                            .corner_radius(4)
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.colored_label(
                                    pal.ok,
                                    tf("Auto-repair restored {0} modifier link(s), {1} road(s) ({2} objects) and {3} generator(s) ({4} objects). Save the project to keep these changes.", &[
                                        &res.modifiers_linked.to_string(),
                                        &res.routes_linked.to_string(),
                                        &res.route_objects_linked.to_string(),
                                        &res.generators_linked.to_string(),
                                        &res.generator_objects_linked.to_string(),
                                    ]),
                                );
                            });
                    }
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(pal.card)
                        .stroke(egui::Stroke::new(1.0_f32, pal.border))
                        .corner_radius(4)
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(t("Backups check")).strong());
                            ui.add_space(2.0);
                            if backups.is_empty() {
                                ui.label(RichText::new(t("No backups found for this project.")).color(pal.text_dim));
                            } else {
                                let healthy = backups.iter().find(|b| b.report.is_healthy());
                                if let Some(h) = healthy {
                                    ui.colored_label(pal.ok, tf("Healthy backup found: {0}", &[&h.name]));
                                } else {
                                    ui.colored_label(pal.warn, t("No backup with all links intact was found."));
                                }
                                ui.add_space(2.0);
                                egui::ScrollArea::vertical().id_salt("link_repair_backups").max_height(110.0).show(ui, |ui| {
                                    for b in backups.iter().take(10) {
                                        let r = &b.report;
                                        let color = if r.is_healthy() { pal.ok } else { pal.text_dim };
                                        let mod_ok = r.modifiers_attached + r.modifiers_owned;
                                        ui.colored_label(
                                            color,
                                            tf("{0}: roads {1}/{2}, mods {3}/{4}, gens {5}/{6}", &[
                                                &b.name,
                                                &r.routes_with_objects.to_string(),
                                                &r.routes_total.to_string(),
                                                &mod_ok.to_string(),
                                                &r.modifiers_total.to_string(),
                                                &r.generators_with_objects.to_string(),
                                                &r.generators_total.to_string(),
                                            ]),
                                        );
                                    }
                                });
                            }
                        });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let can_repair = report.has_broken_links() && result.is_none();
                        let btn = egui::Button::new(RichText::new(icons::with(icons::WRENCH, &t("Auto-repair links"))).color(if can_repair { pal.on_accent } else { pal.text_dim }))
                            .fill(if can_repair { pal.accent } else { pal.plate })
                            .min_size(egui::vec2(0.0, 24.0));
                        if ui.add_enabled(can_repair, btn).clicked() {
                            run = true;
                        }
                        if ui.add_enabled(!backups.is_empty(), egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Open backups folder"))).min_size(egui::vec2(0.0, 24.0))).clicked() {
                            open_backups = true;
                        }
                        if ui.add(egui::Button::new(t("Close")).min_size(egui::vec2(0.0, 24.0))).clicked() {
                            close = true;
                        }
                    });
                });
            if open_backups {
                app.open_backups_folder();
            }
            if run {
                app.run_link_repair();
            }
        }
        Dialog::Confirm { text, action } => {
            let action = *action;
            let text = text.clone();
            egui::Window::new(t("Confirm")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.label(text);
                ui.horizontal(|ui| {
                    if ui.button(t("Yes")).clicked() { action(app); close = true; }
                    if ui.button(t("No")).clicked() { close = true; }
                });
            });
        }
        Dialog::Unsaved(then) => {
            let name = app.doc.as_ref().map(|d| d.world.meta.name.clone()).unwrap_or_default();
            let never = app.doc.as_ref().is_some_and(|d| d.dir.is_none());
            let mut choice = None;
            egui::Window::new(icons::with(icons::FLOPPY_DISK, &t("Save the project?")))
                .collapsible(false)
                .resizable(false)
                .min_width(360.0)
                .max_width(420.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(RichText::new(if never { tf("{0} was never saved.", &[&name]) } else { tf("{0} has changes that are not saved.", &[&name]) }).strong());
                    ui.add_space(4.0);
                    ui.label(if never { t("Without saving it is lost.") } else { t("Without saving they are lost.") });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let save = egui::Button::new(RichText::new(icons::with(icons::FLOPPY_DISK, &t("Save"))).color(theme::pal().on_accent)).fill(theme::pal().accent);
                        if ui.add(save).clicked() { choice = Some(true); }
                        if ui.button(t("Don't save")).clicked() { choice = Some(false); }
                        if ui.button(t("Cancel")).clicked() { close = true; }
                    });
                });
            if let (Some(save), Some(then)) = (choice, choice.and_then(|_| then.take())) {
                close = true;
                if save { app.save_and(then); } else { then(app); }
            }
        }
        Dialog::ReplaceProject(dir) => {
            let mut replace = false;
            egui::Window::new(icons::with(icons::FLOPPY_DISK_BACK, &t("Save as"))).collapsible(false).resizable(false).min_width(360.0).max_width(420.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(ctx, |ui| {
                ui.label(RichText::new(t("Another project is in this folder:")).strong());
                ui.add(egui::Label::new(RichText::new(dir.display().to_string()).monospace()).wrap());
                ui.add_space(4.0);
                ui.label(t("Saving here replaces it, and it cannot be brought back."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(t("Replace it")).clicked() { replace = true; }
                    if ui.button(t("Cancel")).clicked() { close = true; }
                });
            });
            if replace {
                close = true;
                app.request_save(Some(dir.clone()), false);
            }
        }
        Dialog::BuildBeforePlay { unknown } => {
            let unknown = *unknown;
            let mut choice = None;
            egui::Window::new(icons::with(icons::PLAY, &t("Play")))
                .collapsible(false)
                .resizable(false)
                .min_width(360.0)
                .max_width(420.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    let text = if unknown {
                        t("The editor cannot tell whether the last build of the map has your latest changes.")
                    } else {
                        t("The map has changed since its last build.")
                    };
                    ui.label(RichText::new(text).strong());
                    ui.add_space(4.0);
                    ui.label(t("Build it before playing? Without building, the game starts on the last build, with only the mission written again."));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let build = egui::Button::new(RichText::new(icons::with(icons::HAMMER, &t("Build and play"))).color(theme::pal().on_accent)).fill(theme::pal().accent);
                        if ui.add(build).clicked() {
                            choice = Some(true);
                            close = true;
                        }
                        if ui.button(icons::with(icons::PLAY, &t("Play without building"))).clicked() {
                            choice = Some(false);
                            close = true;
                        }
                        if ui.button(t("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            match choice {
                Some(true) => app.build_first(true),
                Some(false) => app.play_without_build(),
                None => {}
            }
        }
        Dialog::PlantFloorStyle => {
            let mut apply = false;
            egui::Window::new(t("Forest floor style"))
                .collapsible(false)
                .resizable(false)
                .min_width(360.0)
                .max_width(440.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(t("Choose which map style of forest floors to assign to trees, bushes, stumps and fallen trunks:"));
                    ui.add_space(6.0);
                    let layers = app.doc.as_ref().map(|d| d.world.layers.as_slice()).unwrap_or(&[]);
                    for style in dz_core::plant_ground::PlantFloorStyle::ALL {
                        let missing = if style == dz_core::plant_ground::PlantFloorStyle::ByPlantOrigin {
                            let floors = dz_core::plant_ground::kind_floors_for_style(layers, &[], "", style);
                            app.plant_floor_models.iter().any(|m| matches!(floors.of(m), Some(Err(_))))
                        } else {
                            style.materials().is_some_and(|(con, dec)| {
                                dz_core::world::find_surface(layers, con).is_none()
                                    || (dec != con && dz_core::world::find_surface(layers, dec).is_none())
                            })
                        };
                        ui.radio_value(&mut app.plant_floor_style, style, t(style.name()));
                        ui.indent(("plant_floor_style_desc", style as usize), |ui| {
                            let summary = if matches!(
                                style,
                                dz_core::plant_ground::PlantFloorStyle::Project
                                    | dz_core::plant_ground::PlantFloorStyle::ByPlantOrigin
                            ) {
                                t(style.summary())
                            } else {
                                style.summary().to_string()
                            };
                            ui.weak(summary);
                            if missing {
                                ui.weak(t("(missing layers will be offered to add)"));
                            }
                        });
                        ui.add_space(2.0);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(t("Apply")).clicked() {
                            apply = true;
                            close = true;
                        }
                        if ui.button(t("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            if apply {
                crate::maskmods::apply_plant_floors_style(app);
            }
        }
        Dialog::BiomeLayers(dlg) => {
            let target = dlg.target.clone();
            let name = dlg.name.clone();
            let mut apply_choice: Option<(Vec<dz_core::biomes::MissingSurface>, Vec<(String, String)>)> = None;
            let mut cancelled = false;
            let layer_names: Vec<String> = app
                .doc
                .as_ref()
                .map(|d| d.world.layers.iter().map(|l| l.name.clone()).collect())
                .unwrap_or_default();
            let layer_pics: Vec<Option<egui::TextureId>> = app
                .layer_thumbs
                .iter()
                .map(|t| t.as_ref().map(|t| t.id()))
                .collect();
            egui::Window::new(t("Missing surface layers"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(480.0);
                    ui.set_max_width(580.0);
                    ui.label(tf("{0} uses surface layers that are not in this project. Choose which ones to add:", &[&name]));
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        for (i, item) in dlg.items.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                let can_add = item.exists && item.replace.is_empty();
                                ui.add_enabled_ui(can_add, |ui| {
                                    ui.checkbox(&mut item.add, format!("{}  ({})", t(&item.missing.role), item.missing.name))
                                        .on_hover_text(&item.missing.material);
                                });
                                if !item.exists && item.replace.is_empty() {
                                    ui.weak(t("(not found on the work drive)"));
                                }
                                if !layer_names.is_empty() {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let before = item.replace.clone();
                                        let picked = crate::theme::surface_pick(
                                            ui,
                                            ("biome_replace", i),
                                            &mut item.replace,
                                            Some((String::new(), t("Add new"))),
                                            &layer_names,
                                            &layer_pics,
                                            |_, n| n.to_string(),
                                            175.0,
                                        );
                                        if picked && !item.replace.is_empty() && before != item.replace {
                                            item.add = false;
                                        }
                                        ui.weak(t("Replace with")).on_hover_text(t("Use an existing surface layer from this project instead of adding a new one."));
                                    });
                                }
                            });
                        }
                    });
                    ui.add_space(8.0);
                    let any_action = dlg.items.iter().any(|it| (it.add && it.exists && it.replace.is_empty()) || !it.replace.is_empty());
                    ui.horizontal(|ui| {
                        if ui.add_enabled(any_action, egui::Button::new(t("Apply selected")).min_size(egui::vec2(0.0, 24.0))).clicked() {
                            let to_add = dlg
                                .items
                                .iter()
                                .filter(|it| it.add && it.exists && it.replace.is_empty())
                                .map(|it| it.missing.clone())
                                .collect();
                            let remaps = dlg
                                .items
                                .iter()
                                .filter(|it| !it.replace.is_empty())
                                .map(|it| (it.missing.material.clone(), it.replace.clone()))
                                .collect();
                            apply_choice = Some((to_add, remaps));
                            close = true;
                        }
                        if ui.add(egui::Button::new(t("Apply without adding")).min_size(egui::vec2(0.0, 24.0))).clicked() {
                            apply_choice = Some((Vec::new(), Vec::new()));
                            close = true;
                        }
                        if ui.add(egui::Button::new(t("Cancel")).min_size(egui::vec2(0.0, 24.0))).clicked() {
                            cancelled = true;
                            close = true;
                        }
                    });
                });
            if cancelled {
                match target {
                    crate::app::BiomeApplyTarget::Plan(_) => crate::library_ui::planner_ui::stop(app),
                    crate::app::BiomeApplyTarget::PlantFloors => {
                        app.plant_floor_models.clear();
                        app.plant_floor_remaps.clear();
                    }
                    _ => {
                        if crate::library_ui::planner_ui::at_work(app) {
                            crate::library_ui::planner_ui::stop(app);
                        }
                    }
                }
            } else if let Some((to_add, remaps)) = apply_choice {
                crate::library_ui::finish_biome_apply(app, target, to_add, remaps);
            }
        }
        Dialog::ConvertToBrush { kind, id, name } => {
            let (kind, id, name) = (*kind, *id, name.clone());
            let mut confirmed = false;
            egui::Window::new(icons::with(icons::PAINT_BRUSH, &t("Convert to brush")))
                .collapsible(false)
                .resizable(false)
                .min_width(360.0)
                .max_width(420.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(RichText::new(tf("Convert {0} to a brush modifier?", &[&name])).strong());
                    ui.add_space(4.0);
                    ui.label(t("You will be able to paint and erase it like a hand-painted brush layer, and merge it with neighbouring brush layers."));
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(230, 170, 50, 22))
                        .stroke(egui::Stroke::new(1.0_f32, theme::pal().warn))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.colored_label(theme::pal().warn, icons::with(icons::WARNING, &t("After converting, you will no longer be able to adjust it through its original settings (such as generator, stamp, or colour correction parameters).")));
                        });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let btn = egui::Button::new(RichText::new(icons::with(icons::PAINT_BRUSH, &t("Convert to brush"))).color(theme::pal().on_accent))
                            .fill(theme::pal().accent);
                        if ui.add(btn).clicked() {
                            confirmed = true;
                            close = true;
                        }
                        if ui.button(t("Cancel")).clicked() {
                            close = true;
                        }
                    });
                });
            if confirmed {
                match kind {
                    crate::app::ConvertKind::Mask => {
                        if let Some(d) = app.doc.as_mut() {
                            let before_mods = d.world.mask_mods.modifiers.clone();
                            let detached_gen = d.world.generators.iter().any(|g| g.mask_modifier == Some(id));
                            let before_gens = detached_gen.then(|| d.world.generators.clone());
                            if d.world.mask_convert_to_brush(id) {
                                if let Some(gens) = before_gens {
                                    d.history.push(t("Convert to brush"), dz_core::edit::Change::Group(vec![
                                        dz_core::edit::Change::MaskMods(before_mods),
                                        dz_core::edit::Change::Generators(gens),
                                    ]));
                                } else {
                                    d.history.push(t("Convert to brush"), dz_core::edit::Change::MaskMods(before_mods));
                                }
                                app.paint.target = Some(id);
                                app.paint.into_modifier = true;
                                app.info(tf("{0} converted to a brush modifier", &[&name]));
                            }
                        }
                    }
                    crate::app::ConvertKind::Satellite => {
                        if let Some(d) = app.doc.as_mut() {
                            let before = d.world.sat.modifiers.clone();
                            let (ok, touched) = d.world.sat_convert_to_brush(id);
                            if ok {
                                d.history.push(t("Convert to brush"), dz_core::edit::Change::Satellite(before));
                                d.dirty.satellite = true;
                                app.sat.active = Some(id);
                                if let Some(r) = touched {
                                    app.satellite_changed(r);
                                }
                                app.info(tf("{0} converted to a brush modifier", &[&name]));
                            }
                        }
                    }
                }
            }
        }
        Dialog::DeleteLayer { layer, into } => {
            let names: Vec<String> = app.doc.as_ref().map(|d| d.world.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
            let (layer, mut into_now) = (*layer, *into);
            let mut confirmed = false;
            if layer >= names.len() || names.len() < 2 {
                close = true;
            } else {
                egui::Window::new(t("Delete layer")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).open(&mut open).show(ctx, |ui| {
                    ui.label(RichText::new(tf("Delete the layer {0}?", &[&names[layer]])).strong());
                    row(ui, &t("Its ground becomes"), |ui| {
                        let pics: Vec<_> = app.layer_thumbs.iter().map(|t| t.as_ref().map(|t| t.id())).collect();
                        let items: Vec<_> = theme::surface_items(&names, &pics, |k, _| k).into_iter().filter(|i| i.key != layer).collect();
                        theme::search_pick(ui, "delete_layer_into", &mut into_now, None, &items, &|_| None, 200.0);
                    });
                    ui.colored_label(theme::pal().warn, t("The removal itself cannot be undone; earlier steps still can. The files of its texture stay on the disk."));
                    ui.horizontal(|ui| {
                        if ui.button(icons::with(icons::TRASH, &t("Delete"))).clicked() { confirmed = true; close = true; }
                        if ui.button(t("Cancel")).clicked() { close = true; }
                    });
                });
            }
            *into = into_now;
            if confirmed {
                delete_layer(app, layer, into_now);
            }
        }
    }
    if open && !close && matches!(app.dialog, Dialog::None) {
        app.dialog = dialog;
    }
}

/// Removes surface layer `layer`, its ground becoming layer `into`.
fn delete_layer(app: &mut App, layer: usize, into: usize) {
    let Some(doc) = &mut app.doc else { return };
    if !doc.world.remove_surface_layer(layer, into) {
        return;
    }
    doc.history.remap_mask(&dz_core::maskmod::layer_remap(layer, into));
    let shift = |i: usize| if i == layer { if into > layer { into - 1 } else { into } } else if i > layer { i - 1 } else { i };
    app.paint.layer = shift(app.paint.layer);
    app.paint.only_on = app.paint.only_on.filter(|i| *i != layer).map(shift);
    if app.material_edit.as_ref().is_some_and(|m| m.layer >= layer) {
        app.material_edit = None;
    }
    if layer < app.layer_thumbs.len() { app.layer_thumbs.remove(layer); }
    if layer < app.layer_averages.len() { app.layer_averages.remove(layer); }
    app.whole_mask_changed();
    app.push_palette();
    app.reload_layer_textures();
}

/// The pages of the settings window.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum SettingsPage {
    Paths,
    Display,
    Graphics,
    General,
    Backups,
    Shortcuts,
    Mcp,
}

impl SettingsPage {
    const ALL: [SettingsPage; 7] = [
        SettingsPage::Paths,
        SettingsPage::Display,
        SettingsPage::Graphics,
        SettingsPage::General,
        SettingsPage::Backups,
        SettingsPage::Shortcuts,
        SettingsPage::Mcp,
    ];
    fn title(self) -> (&'static str, &'static str) {
        match self {
            SettingsPage::Paths => (icons::FOLDER_OPEN, "Paths"),
            SettingsPage::Display => (icons::EYE, "Display"),
            SettingsPage::Graphics => (icons::SUN, "Graphics"),
            SettingsPage::General => (icons::GEAR, "General"),
            SettingsPage::Backups => (icons::CLOCK, "Backups"),
            SettingsPage::Shortcuts => (icons::KEYBOARD, "Shortcuts"),
            SettingsPage::Mcp => (icons::PLUGS_CONNECTED, "AI / MCP"),
        }
    }
}

/// Opens the settings at a page by its name, for scripted checks.
pub(crate) fn open_settings(app: &mut App, ctx: &egui::Context, page: &str) {
    let p = match page {
        "display" => SettingsPage::Display,
        "graphics" => SettingsPage::Graphics,
        "general" => SettingsPage::General,
        "backups" => SettingsPage::Backups,
        "shortcuts" => SettingsPage::Shortcuts,
        "mcp" => SettingsPage::Mcp,
        _ => SettingsPage::Paths,
    };
    ctx.data_mut(|d| d.insert_persisted(egui::Id::new("settings_page"), p));
    app.dialog = Dialog::Settings;
}

/// Draws a full-width frame without expanding the parent window (prevents egui resize feedback).
fn fit_frame(ui: &mut egui::Ui, frame: egui::Frame, add: impl FnOnce(&mut egui::Ui)) {
    frame.show(ui, |ui| {
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), add);
    });
}

/// Settings as a window of pages: the pages on the left, the chosen one on the right.
fn settings_window(app: &mut App, ctx: &egui::Context, open: &mut bool) {
    let id = egui::Id::new("settings_page");
    let mut page: SettingsPage = ctx.data_mut(|d| d.get_persisted(id)).unwrap_or(SettingsPage::Paths);
    let title = icons::with(icons::GEAR, &t("Settings"));
    theme::PopupWindow::new(egui::Id::new("settings_popup"), &title)
        .default_size([760.0, 560.0])
        .min_size([580.0, 400.0])
        .show(ctx, open, |ui| {
        let path_warn = !app.settings.tools.check().is_empty();
        let key_warn = !app.settings.keys.clashes().is_empty();
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(176.0, 0.0), egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for p in SettingsPage::ALL {
                    let (icon, name) = p.title();
                    let warn = (p == SettingsPage::Paths && path_warn) || (p == SettingsPage::Shortcuts && key_warn);
                    let label = t(name);
                    let mut row = theme::SideRow::new(page == p, icon, &label);
                    if warn {
                        row = row.icon_color(theme::pal().warn).text_color(theme::pal().warn);
                    }
                    if row.show(ui).clicked() {
                        if page == SettingsPage::Shortcuts && p != SettingsPage::Shortcuts {
                            app.key_capture = None;
                        }
                        page = p;
                    }
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                if page == SettingsPage::Shortcuts {
                    crate::keys::panel(ctx, ui, &mut app.settings.keys, &mut app.key_capture);
                } else {
                    egui::ScrollArea::vertical().id_salt(("settings_page_body", page as u8)).auto_shrink([false, false]).show(ui, |ui| {
                        match page {
                            SettingsPage::Paths => settings_paths(app, ui),
                            SettingsPage::Display => settings_display(app, ui, ctx),
                            SettingsPage::Graphics => settings_graphics(app, ui),
                            SettingsPage::General => settings_general(app, ui),
                            SettingsPage::Backups => settings_backups(app, ui),
                            SettingsPage::Shortcuts => {}
                            SettingsPage::Mcp => settings_mcp(app, ui, ctx),
                        }
                    });
                }
            });
        });
    });
    ctx.data_mut(|d| d.insert_persisted(id, page));
    if !*open {
        app.key_capture = None;
        app.settings.save();
    }
}

fn settings_paths(app: &mut App, ui: &mut egui::Ui) {
    use egui::Stroke;
    let mut changed = false;
    let drive_before = app.settings.tools.work_drive.clone();
    section(ui, &icons::with(icons::FOLDER_OPEN, &t("Paths")), true, |ui| {
        about(ui, &t("Where the work drive, DayZ Tools and the game are; the editor reads models and builds the map with them."));
        ui.add_space(4.0);
        let path_row = |ui: &mut egui::Ui, label: String, p: &mut std::path::PathBuf| {
            row(ui, &label, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(icons::FOLDER_OPEN).min_size(egui::vec2(26.0, 22.0))).on_hover_text(t("Choose...")).clicked() {
                        if let Some(d) = rfd::FileDialog::new().pick_folder() {
                            *p = d;
                        }
                    }
                    let mut s = p.display().to_string();
                    if ui.add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY)).changed() {
                        *p = s.into();
                    }
                });
            });
        };
        path_row(ui, t("Work drive"), &mut app.settings.tools.work_drive);
        path_row(ui, t("DayZ Tools"), &mut app.settings.tools.dayz_tools);
        path_row(ui, t("DayZ"), &mut app.settings.tools.dayz);
        ui.add_space(6.0);
        let problems = app.settings.tools.check();
        let detect_btn = if !problems.is_empty() {
            egui::Button::new(RichText::new(icons::with(icons::MAGNIFYING_GLASS, &t("Detect automatically"))).color(theme::pal().on_accent))
                .fill(theme::pal().accent)
                .stroke(Stroke::NONE)
                .min_size(egui::vec2(0.0, 24.0))
        } else {
            egui::Button::new(icons::with(icons::MAGNIFYING_GLASS, &t("Detect automatically")))
                .min_size(egui::vec2(0.0, 24.0))
        };
        if ui.add(detect_btn).clicked() {
            app.settings.tools.detect_again();
            changed = true;
        }
        if changed || app.settings.tools.work_drive != drive_before {
            app.work_drive_changed();
        }
        let problems = app.settings.tools.check();
        ui.add_space(6.0);
        let col = if problems.is_empty() { theme::pal().ok } else { theme::pal().warn };
        fit_frame(
            ui,
            egui::Frame::new()
                .fill(theme::pal().card)
                .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.7)))
                .corner_radius(theme::round().window)
                .inner_margin(egui::Margin::symmetric(8, 6)),
            |ui| {
                if problems.is_empty() {
                    ui.horizontal(|ui| {
                        ui.colored_label(theme::pal().ok, icons::CHECK_CIRCLE);
                        ui.colored_label(theme::pal().ok, t("All paths found."));
                    });
                } else {
                    for p in problems {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(theme::pal().warn, icons::WARNING);
                            ui.colored_label(theme::pal().warn, p);
                        });
                    }
                }
            },
        );
    });
}

fn settings_display(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    section(ui, &icons::with(icons::EYE, &t("Interface")), true, |ui| {
        row(ui, &t("Language"), |ui| {
            let cur = crate::i18n::current();
            let names = crate::i18n::languages();
            let label = names.iter().find(|(c, _)| *c == cur).map(|(_, n)| n.clone()).unwrap_or_default();
            let mut pick = None;
            egui::ComboBox::from_id_salt("lang").width(ui.available_width().min(220.0)).selected_text(label).show_ui(ui, |ui| {
                for (c, n) in names { if ui.selectable_label(c == cur, n).clicked() { pick = Some(c); } }
            });
            if let Some(c) = pick { app.sync_language(&c); }
        });
        let before = (app.settings.ui_scale, app.settings.theme.clone());
        crate::theme::slider_field(ui, &t("Interface scale"), crate::theme::ValueField::new(&mut app.settings.ui_scale, 0.75..=2.0));
        theme_rows(&mut app.settings.theme, ui);
        if before != (app.settings.ui_scale, app.settings.theme.clone()) { theme::apply(ctx, app.settings.ui_scale, &app.settings.theme); }
        let hints = format!("{} ({})", t("Show key help"), app.settings.keys.text(crate::keys::Action::ToggleHints));
        if theme::check_row(ui, &mut app.settings.own_title_bar, t("Own title bar"))
            .on_hover_text(t("The menus sit in the title bar, which the editor draws itself. Off, Windows draws its usual title bar."))
            .changed()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!app.settings.own_title_bar));
            app.settings.save();
        }
        if theme::check_row(ui, &mut app.settings.show_hints, hints)
            .on_hover_text(t("The key tables and the lines telling what clicks and keys do, in all panels."))
            .changed()
        {
            app.settings.save();
        }
        row(ui, &t("Radial menu size"), |ui| {
            if ui.add_enabled(app.settings.radial_context_menu, crate::theme::ValueField::new(&mut app.settings.radial_menu_scale, 0.7..=1.5)).changed() {
                app.settings.save();
            }
        });
    });
    section(ui, &icons::with(icons::LAYOUT, &t("Layout")), true, |ui| {
        about(ui, &t("Puts every panel back where it was at first, at its first size."));
        ui.add_space(4.0);
        if ui.add(egui::Button::new(icons::with(icons::LAYOUT, &t("Default layout"))).min_size(egui::vec2(0.0, 24.0))).clicked() {
            crate::layout::reset(app);
        }
    });
}

/// The choice of the theme, its own colours and the accent.
fn theme_rows(look: &mut crate::palette::ThemeSettings, ui: &mut egui::Ui) {
    use crate::palette::{windows_look, THEMES};
    row(ui, &t("Theme"), |ui| {
        let name = THEMES.iter().find(|(key, _)| *key == look.name).map_or(THEMES[0].1, |th| th.1);
        egui::ComboBox::from_id_salt("theme").width(ui.available_width().min(220.0)).selected_text(t(name)).show_ui(ui, |ui| {
            for (key, name) in THEMES {
                if ui.selectable_label(look.name == key, t(name)).clicked() {
                    look.choose(key, windows_look());
                }
            }
        });
    });
    if look.name == "custom" {
        row(ui, &t("Background"), |ui| { ui.color_edit_button_srgb(&mut look.background); });
        row(ui, &t("Text colour"), |ui| { ui.color_edit_button_srgb(&mut look.text); })
    }
    row(ui, &t("Accent colour"), |ui| {
        let choices = [("theme", t("Of the theme")), ("windows", t("Of Windows")), ("own", t("Own"))].map(|(key, name)| (key.to_string(), name, String::new()));
        let before = look.accent_from.clone();
        if theme::segmented(ui, &mut look.accent_from, &choices) && before != "own" && look.accent_from == "own" {
            // Starts from the accent that was in use.
            let a = theme::pal().accent;
            look.accent = [a.r(), a.g(), a.b()];
        }
        if look.accent_from == "own" {
            ui.color_edit_button_srgb(&mut look.accent);
        }
    });
    row(ui, &t("Corner rounding"), |ui| {
        let choices: Vec<(String, String, String)> = crate::palette::ROUNDINGS
            .iter()
            .map(|(key, name)| ((*key).to_string(), t(name), String::new()))
            .collect();
        theme::segmented(ui, &mut look.rounding, &choices);
    });
}

fn settings_graphics(app: &mut App, ui: &mut egui::Ui) {
    let seg_u32 = |ui: &mut egui::Ui, label: &str, value: &mut u32, options: &[(u32, String)]| {
        let items: Vec<(u32, String, String)> = options.iter().map(|(v, n)| (*v, n.clone(), String::new())).collect();
        row(ui, label, |ui| { theme::segmented(ui, value, &items); });
    };
    section(ui, &icons::with(icons::GAUGE, &t("Smoothness")), true, |ui| {
        seg_u32(ui, &t("Frame limit (FPS)"), &mut app.settings.fps_limit, &[(0, t("No limit")), (30, "30".into()), (60, "60".into()), (90, "90".into()), (120, "120".into()), (144, "144".into())]);
        about(ui, &t("The editor draws at most this many frames a second, so the graphics card runs cooler and quieter and leaves more for other programs. The whole window is drawn together with the views, so the limit is for all of it. Without a limit, the screen's refresh rate is the most."));
    });
    section(ui, &icons::with(icons::SPARKLE, &t("Quality")), true, |ui| {
        let mut current = app.settings.graphics_preset();
        let choices: Vec<(Option<crate::settings::GraphicsPreset>, String, String)> = crate::settings::GraphicsPreset::ALL
            .iter()
            .map(|&p| (Some(p), t(p.name()), String::new()))
            .collect();
        row(ui, &t("Quality"), |ui| {
            ui.horizontal(|ui| {
                if theme::segmented(ui, &mut current, &choices) {
                    if let Some(p) = current {
                        app.settings.apply_graphics(p);
                    }
                }
                if current.is_none() {
                    ui.label(RichText::new(t("Custom")).small().color(theme::pal().text_dim));
                }
            });
        });
        about(ui, &t("A quality sets everything below; changing any of it makes it Custom."));
    });
    section(ui, &icons::with(icons::RULER, &t("Distances")), true, |ui| {
        slider(ui, &t("Terrain detail"), &mut app.settings.terrain_quality, 0.6..=3.0, false);
        slider(ui, &t("Object draw distance"), &mut app.settings.draw_distance, 300.0..=8000.0, true);
        slider(ui, &t("Object full detail distance"), &mut app.settings.near_detail, 20.0..=5000.0, true);
        slider(ui, &t("Surface texture range m"), &mut app.settings.surface_range, 60.0..=5000.0, true);
        if app.settings.terrain_look_source == crate::settings::PreviewSource::MapConfig {
            let (full, no) = app.doc.as_ref().map(|d| {
                let r = dz_core::world_preview::ResolvedMapConfig::of(&d.world.meta);
                (r.full_detail_dist, r.no_detail_dist)
            }).unwrap_or((10.0, 65.0));
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(theme::pal().warn, tf("Currently overridden by Map config ({0}–{1} m).", &[&format!("{full:.0}"), &format!("{no:.0}")]));
                if ui.small_button(t("Use Editor slider")).clicked() {
                    app.settings.terrain_look_source = crate::settings::PreviewSource::Editor;
                    app.settings.save();
                }
            });
        }
        theme::check_row(ui, &mut app.settings.occlusion, t("Leave out objects hidden behind the terrain or buildings"))
            .on_hover_text(t("Objects behind a hill, or behind the solid walls of a building or rock, are not drawn. Glass, fences and leaves never hide anything."));
    });
    section(ui, &icons::with(icons::IMAGE, &t("Textures")), true, |ui| {
        seg_u32(ui, &t("Texture detail"), &mut app.settings.texture_size, &[(512, "512".into()), (1024, "1024".into()), (2048, "2048".into()), (4096, t("Full"))]);
        let mem = app.renderer.lock().unwrap().memory_stats();
        let card_mb = (mem.card_memory_bytes >> 20) as u32;
        let mut mem_opts = vec![(0, t("Auto")), (1024, "1 GB".into()), (2048, "2 GB".into()), (4096, "4 GB".into()), (8192, "8 GB".into())];
        for (mb, lbl) in [(10240, "10 GB"), (12288, "12 GB"), (16384, "16 GB")] {
            if card_mb == 0 || mb < card_mb || app.settings.model_memory == mb {
                mem_opts.push((mb, lbl.into()));
            }
        }
        seg_u32(ui, &t("Memory for models"), &mut app.settings.model_memory, &mem_opts);
        if mem.card_memory_bytes > 0 {
            let auto_gb = format!("{:.1}", mem.budget_bytes as f64 / (1u64 << 30) as f64);
            let card_gb = format!("{:.1}", mem.card_memory_bytes as f64 / (1u64 << 30) as f64);
            about(ui, &tf("Detected {0} GB VRAM (current limit: {1} GB). Older models are released past this limit.", &[&card_gb, &auto_gb]));
        } else {
            about(ui, &t("Models and textures not seen for a while are let go past this, and load again when the camera comes back. Less keeps the editor's memory down; more reloads less often."));
        }
        seg_u32(ui, &t("Texture filtering"), &mut app.settings.anisotropy, &[(1, t("Off")), (2, "2x".into()), (4, "4x".into()), (8, "8x".into()), (16, "16x".into())]);
        slider(ui, &t("Surface parallax cm"), &mut app.settings.surface_parallax, 0.0..=15.0, false);
        slider(ui, &t("Surface blend by relief"), &mut app.settings.surface_blend, 0.0..=1.0, false);
        theme::check_row(ui, &mut app.settings.game_surfaces, t("Surfaces as the game shows them"))
            .on_hover_text(t("The ground shows the surfaces the built map will have: at most the surfaces a texture tile may hold, and two in each block of 4 metres, as the game's compressed masks keep them. Specks of a third surface at an edge go, as in the game. The Mask shading shows the same."));
        theme::check_row(ui, &mut app.settings.surface_pixels, t("Hard mask pixels"))
            .on_hover_text(t("The ground shows each pixel of the mask as one surface, with hard edges and no blending: to see exactly what is painted where."));
        slider(ui, &t("Ground colour on grass"), &mut app.settings.grass_ground_color, 0.0..=1.0, false);
    });
    section(ui, &icons::with(icons::SUN, &t("Shadows and effects")), true, |ui| {
        seg_u32(ui, &t("Shadow detail"), &mut app.settings.shadow_map, &[(2048, "2048".into()), (4096, "4096".into()), (8192, "8192".into())]);
        slider(ui, &t("Shadow range"), &mut app.settings.lighting.shadow_range, 60.0..=2000.0, true);
        seg_u32(ui, &t("Antialiasing"), &mut app.settings.edge_smoothing, &[(0, t("Off")), (1, "FXAA".into()), (2, "FXAA + 1.5x".into()), (3, "FXAA + 2x".into())]);
        seg_u32(ui, &t("Ambient occlusion"), &mut app.settings.ambient_occlusion, &[(0, t("Off")), (8, t("Low")), (12, t("Medium")), (20, t("High"))]);
        theme::check_row(ui, &mut app.settings.game_lighting, t("DayZ game lighting (HDR)"))
            .on_hover_text(t("Uses DayZ's lighting table and filmic tonemapping for a match with the game."));
        if app.settings.game_lighting {
            theme::check_row(ui, &mut app.settings.auto_exposure, t("Auto exposure"))
                .on_hover_text(t("Adapts brightness to bright sky and dark shadow areas like the game."));
        }
        theme::check_row(ui, &mut app.settings.bloom, t("Bloom"))
            .on_hover_text(t("Adds soft HDR glow around the sun, bright sky and water highlights."));
        theme::check_row(ui, &mut app.settings.godrays, t("Sun shafts"))
            .on_hover_text(t("Draws volumetric light shafts streaming past terrain and trees when facing the sun."));
        theme::check_row(ui, &mut app.settings.project_roads, t("Project roads onto terrain"))
            .on_hover_text(t("Projects road and ground decal meshes directly onto terrain depth so hills never poke through."));
    });
}

/// Where projects are kept and looked for.
fn settings_projects(app: &mut App, ui: &mut egui::Ui) {
    section(ui, &icons::with(icons::FOLDERS, &t("Projects")), true, |ui| {
        let default = app.settings.projects_folder.trim().is_empty();
        row(ui, &t("New projects in"), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(icons::FOLDER_OPEN).min_size(egui::vec2(26.0, 22.0))).on_hover_text(t("Choose...")).clicked() {
                    if let Some(d) = rfd::FileDialog::new().pick_folder() { app.settings.projects_folder = d.display().to_string(); }
                }
                if !default && ui.add(egui::Button::new(icons::ARROW_COUNTER_CLOCKWISE).min_size(egui::vec2(26.0, 22.0))).on_hover_text(t("Use the default folder")).clicked() {
                    app.settings.projects_folder.clear();
                }
                let hint = app.settings.projects_dir().display().to_string();
                ui.add(egui::TextEdit::singleline(&mut app.settings.projects_folder).hint_text(if default { hint } else { String::new() }).desired_width(f32::INFINITY));
            });
        });
        about(ui, &t("The start window lists the projects of this folder and of the folders below it."));
        ui.add_space(4.0);
        let mut gone = None;
        for (k, d) in app.settings.project_folders.iter().enumerate() {
            row(ui, &if k == 0 { t("Also look in") } else { String::new() }, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(icons::X).min_size(egui::vec2(26.0, 22.0))).on_hover_text(t("Take this folder off the list; its files stay.")).clicked() { gone = Some(k); }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(d.display().to_string()).color(theme::pal().text_bright)).truncate());
                    });
                });
            });
        }
        if let Some(k) = gone { app.settings.project_folders.remove(k); }
        if ui.add(egui::Button::new(icons::with(icons::FOLDER_PLUS, &t("Add a folder..."))).min_size(egui::vec2(0.0, 24.0))).clicked() {
            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                if !app.settings.project_folders.contains(&d) { app.settings.project_folders.push(d); }
            }
        }
        ui.add_space(4.0);
        theme::check_row(ui, &mut app.settings.open_last_project, t("Open the last project at start"))
            .on_hover_text(t("The editor opens the project you worked on last at once. File > Close project shows the start window."));
    });
}

fn settings_general(app: &mut App, ui: &mut egui::Ui) {
    settings_projects(app, ui);
    section(ui, &icons::with(icons::FLOPPY_DISK, &t("Saving")), true, |ui| {
        crate::theme::slider_field(ui, &t("Autosave every"), crate::theme::ValueField::new(&mut app.settings.autosave_minutes, 0..=60).suffix(" min"));
        about(ui, &t("0 turns autosave off."));
        ui.add_space(4.0);
        let has_doc = app.doc.is_some();
        if ui.add_enabled(has_doc, egui::Button::new(icons::with(icons::WRENCH, &t("Check and repair object links..."))).min_size(egui::vec2(0.0, 24.0))).clicked() {
            app.open_link_repair();
        }
    });
    section(ui, &icons::with(icons::GEAR, &t("Application")), true, |ui| {
        theme::check_row(ui, &mut app.settings.check_updates, t("Check for updates at start"));
        theme::check_row(ui, &mut app.settings.radial_context_menu, t("Use radial context menu in viewport"))
            .on_hover_text(t("Right-clicking in the 3D or top view opens a circular radial menu with quick actions and object variants. Turn off for the classic list menu."));
        theme::check_row(ui, &mut app.settings.experimental, t("Show experimental features"))
            .on_hover_text(t("Features still being worked on, which may change or not work fully yet."));
        about(ui, &t("For now: the mission editor, generated roads and model kits."));
    });
    section(ui, &icons::with(icons::IMAGE, &t("Thumbnails")), true, |ui| {
        theme::check_row(ui, &mut app.settings.regenerate_thumbnails_on_start, t("Regenerate thumbnails on startup"))
            .on_hover_text(t("Clears saved object thumbnails each time the editor starts, so updated models on P: get fresh previews."));
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::new(icons::with(icons::TRASH, &t("Clear thumbnail cache"))).min_size(egui::vec2(0.0, 24.0))).clicked() {
                app.clear_thumbnail_cache();
            }
        });
        about(ui, &t("Object thumbnails are cached on disk so the Content Browser opens faster. Clear the cache if you replaced models on P:."));
    });
}

fn settings_backups(app: &mut App, ui: &mut egui::Ui) {
    use egui::Stroke;
    section(ui, &icons::with(icons::CLOCK_COUNTER_CLOCKWISE, &t("Automatic backups")), true, |ui| {
        theme::check_row(ui, &mut app.settings.backup_enabled, t("Make backups automatically"));
        ui.add_enabled_ui(app.settings.backup_enabled, |ui| {
            crate::theme::slider_field(ui, &t("Back up every"), crate::theme::ValueField::new(&mut app.settings.backup_minutes, 5..=240).suffix(" min"));
            crate::theme::slider_field(ui, &t("Backups to keep"), crate::theme::ValueField::new(&mut app.settings.backup_keep, 1..=100));
        });
        about(ui, &t("A backup is only made when the project has changed. Files that did not change are shared between backups, so they take no extra space."));
    });
    section(ui, &icons::with(icons::FOLDER, &t("Folder")), true, |ui| {
        let shown = if app.settings.backup_folder.is_empty() { t("backups in the project folder") } else { app.settings.backup_folder.clone() };
        fit_frame(
            ui,
            egui::Frame::new()
                .fill(theme::pal().card)
                .stroke(Stroke::new(1.0_f32, theme::pal().border))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(8, 6)),
            |ui| {
                ui.add(egui::Label::new(RichText::new(shown).monospace().color(theme::pal().text_bright)).truncate());
            },
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Choose..."))).min_size(egui::vec2(0.0, 24.0))).clicked() {
                if let Some(d) = rfd::FileDialog::new().pick_folder() { app.settings.backup_folder = d.display().to_string(); }
            }
            if ui.add_enabled(!app.settings.backup_folder.is_empty(), egui::Button::new(icons::with(icons::ARROW_COUNTER_CLOCKWISE, &t("Use the project folder"))).min_size(egui::vec2(0.0, 24.0))).clicked() {
                app.settings.backup_folder.clear();
            }
        });
    });
    section(ui, &icons::with(icons::ARCHIVE, &t("Now")), true, |ui| {
        ui.horizontal_wrapped(|ui| {
            let saved = app.doc.as_ref().is_some_and(|d| d.dir.is_some());
            if ui.add_enabled(saved && app.backup_job.is_none(), egui::Button::new(icons::with(icons::FLOPPY_DISK, &t("Back up now"))).min_size(egui::vec2(0.0, 24.0))).clicked() {
                app.start_backup(true);
            }
            if ui.add_enabled(saved, egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Open backups folder"))).min_size(egui::vec2(0.0, 24.0))).clicked() {
                app.open_backups_folder();
            }
        });
        ui.add_space(4.0);
        about(ui, &t("To restore a backup, open the project.dzwe inside it and use Save as."));
    });
}

fn settings_mcp(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
    let mut changed = false;
    section(ui, &icons::with(icons::PLUGS_CONNECTED, &t("AI / MCP")), true, |ui| {
        about(ui, &t("Connect an AI assistant (Claude, Cursor, Antigravity, VS Code) to the live editor over the Model Context Protocol. Listens only on 127.0.0.1 with a per-session token."));
        if theme::check_row(ui, &mut app.settings.mcp.enabled, t("Enable MCP server")).changed() {
            changed = true;
        }
        row(ui, &t("Access level"), |ui| {
            let label = match app.settings.mcp.permission {
                dz_mcp::McpPermission::ReadOnly => t("Read-only"),
                dz_mcp::McpPermission::Edit => t("Edit (with Undo)"),
                dz_mcp::McpPermission::Full => t("Full (includes Save)"),
            };
            egui::ComboBox::from_id_salt("mcp_permission")
                .selected_text(label)
                .width(180.0)
                .show_ui(ui, |ui| {
                    if ui.selectable_value(&mut app.settings.mcp.permission, dz_mcp::McpPermission::ReadOnly, t("Read-only")).changed() {
                        changed = true;
                    }
                    if ui.selectable_value(&mut app.settings.mcp.permission, dz_mcp::McpPermission::Edit, t("Edit (with Undo)")).changed() {
                        changed = true;
                    }
                    if ui.selectable_value(&mut app.settings.mcp.permission, dz_mcp::McpPermission::Full, t("Full (includes Save)")).changed() {
                        changed = true;
                    }
                });
        });
        row(ui, &t("Port"), |ui| {
            let mut port = app.settings.mcp.port as u32;
            if ui.add(egui::DragValue::new(&mut port).range(1024..=65535)).changed() {
                app.settings.mcp.port = port as u16;
                changed = true;
            }
        });
        ui.add_space(4.0);
        if let Some(port) = app.mcp.port() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::with(icons::CHECK_CIRCLE, &tf("Running on 127.0.0.1:{0}", &[&port.to_string()]))).color(theme::pal().ok));
                ui.add_space(12.0);
                ui.weak(tf("Requests handled: {0}", &[&app.mcp.requests_handled.to_string()]));
            });
        } else if let Some(err) = &app.mcp.last_error {
            ui.colored_label(theme::pal().danger, err);
        } else {
            ui.weak(t("Stopped"));
        }
    });
    if changed {
        app.mcp.sync_with_settings(ctx, app.settings.mcp.enabled, app.settings.mcp.port);
        app.settings.save();
    }
    section(ui, &t("Client setup"), true, |ui| {
        about(ui, &t("Paste this into your AI client's MCP configuration file (uses dzwe-mcp.exe to talk to the running editor)."));
        let snippet = app.mcp.client_config_snippet();
        let mut preview = snippet.clone();
        ui.add(egui::TextEdit::multiline(&mut preview).code_editor().desired_rows(7).desired_width(f32::INFINITY).interactive(false));
        ui.add_space(4.0);
        if ui.button(icons::with(icons::COPY, &t("Copy MCP config"))).clicked() {
            ctx.copy_text(snippet);
            app.info(t("MCP configuration copied to clipboard"));
        }
    });
}

/// The settings of the world config of the map, beside the config.cpp they make.
/// What the base world has for a setting the map config can override, shown as a hint.
fn base_value(base: &dz_core::world::BaseWorld, key: &str) -> &'static str {
    dz_core::world_preview::base_value(base, key)
}

/// A text setting of the config: empty keeps the value of the base world, shown greyed.
fn config_text(ui: &mut egui::Ui, label: &str, value: &mut String, inherited: &str) {
    row(ui, label, |ui| {
        let hint = if inherited.is_empty() { t("(from the base world)") } else { inherited.to_string() };
        ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(f32::INFINITY));
    });
}

/// A number setting of the config: off keeps the value of the base world.
fn config_number(ui: &mut egui::Ui, label: &str, value: &mut Option<f32>, inherited: &str, range: std::ops::RangeInclusive<f32>, suffix: &str) {
    row(ui, label, |ui| {
        let mut on = value.is_some();
        if ui.checkbox(&mut on, "").changed() {
            *value = on.then(|| inherited.parse().unwrap_or(*range.start()));
        }
        match value {
            Some(v) => { ui.add(egui::DragValue::new(v).speed(1.0).range(range).suffix(suffix)); }
            None => { ui.weak(tf("{0} (base world)", &[inherited])); }
        }
    });
}

fn map_config_window(app: &mut App, ctx: &egui::Context, open: &mut bool) {
    use dz_core::world::BaseWorld;
    let camera = [app.camera.pos[0], app.camera.pos[2]];
    let (cam_pos, cam_fwd, cam_fov) = (app.camera.pos, app.camera.forward(), app.camera.fov);
    let mut go_to: Option<dz_core::world::CharacterScene> = None;
    let mut preview_action: Option<bool> = None;
    let all_cfg_preview = app.settings.is_all_map_config();
    let Some(doc) = &mut app.doc else { *open = false; return };
    let before = doc.world.meta.clone();
    let size = doc.world.meta.size_m();
    let mut copied = false;
    let preview_key = (
        doc.history.revision,
        doc.world.holes_rev,
        doc.world.keypoints.len(),
        doc.world.layers.len(),
        doc.world.mission.is_some(),
        doc.world.road_net.edges.len(),
    );
    if app.map_cfg_preview.as_ref().is_none_or(|(k, _, _, _)| *k != preview_key) {
        let text = dz_core::export::world_config_text(&doc.world, Some(app.db.root()), false);
        let braces = text.matches('{').count() as i64 - text.matches('}').count() as i64;
        let lines: Vec<String> = text.lines().map(|l| l.replace('\t', "    ")).collect();
        app.map_cfg_preview = Some((preview_key, lines, text, braces));
    }
    let map_cfg_preview = &app.map_cfg_preview;
    let title = t("Map config");
    crate::theme::PopupWindow::new(egui::Id::new("map_config_window"), &title)
        .default_size([980.0, 620.0])
        .min_size([640.0, 420.0])
        .show(ctx, open, |ui| {
        ui.horizontal_wrapped(|ui| {
            if all_cfg_preview {
                ui.colored_label(theme::pal().ok, t("3D view is previewing all Map config settings live."));
                if ui.small_button(t("Back to Editor preview")).clicked() {
                    preview_action = Some(false);
                }
            } else {
                ui.weak(t("Visual settings here preview live in the 3D view when Camera / Lighting sources are set to Map config."));
                if ui.small_button(icons::with(icons::EYE, &t("Preview all from Map config"))).clicked() {
                    preview_action = Some(true);
                }
            }
        });
        ui.separator();
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            egui::ScrollArea::vertical().id_salt("cfg_form").auto_shrink([false, false]).show(ui, |ui| {
                let height = &doc.world.height;
                let doc_height = |x: f32, z: f32| height.sample(x, z);
                let m = &mut doc.world.meta;
                section(ui, &t("World"), true, |ui| {
                    row(ui, &t("Description"), |ui| { ui.add(egui::TextEdit::singleline(&mut m.config.description).hint_text(m.name.clone()).desired_width(f32::INFINITY)); });
                    ui.weak(t("The name the game shows; empty takes the name of the project."));
                    row(ui, &t("Map ID"), |ui| { ui.text_edit_singleline(&mut m.map_id); });
                    row(ui, &t("Author"), |ui| { ui.text_edit_singleline(&mut m.author); });
                    let kind = match &m.config.base {
                        BaseWorld::Enoch => 0,
                        BaseWorld::ChernarusPlus => 1,
                        b if b.is_sakhal() => 2,
                        b if b.is_nasdara() => 3,
                        BaseWorld::Custom { .. } => 4,
                    };
                    let mut pick = kind;
                    row(ui, &t("Built on"), |ui| {
                        egui::ComboBox::from_id_salt("cfg_base").selected_text(match kind {
                            0 => "Enoch (Livonia)".to_string(),
                            1 => "ChernarusPlus".to_string(),
                            2 => "Sakhal".to_string(),
                            3 => "Nasdara (Takistan)".to_string(),
                            _ => t("Another world"),
                        }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut pick, 0, "Enoch (Livonia)");
                            ui.selectable_value(&mut pick, 1, "ChernarusPlus");
                            ui.selectable_value(&mut pick, 2, "Sakhal");
                            ui.selectable_value(&mut pick, 3, "Nasdara (Takistan)");
                            ui.selectable_value(&mut pick, 4, t("Another world"));
                        });
                    });
                    if pick != kind {
                        m.config.base = match pick {
                            0 => BaseWorld::Enoch,
                            1 => BaseWorld::ChernarusPlus,
                            2 => BaseWorld::sakhal(),
                            3 => BaseWorld::nasdara(),
                            _ => BaseWorld::Custom { class: "Enoch".into(), addon: "DZ_Worlds_Enoch".into() },
                        };
                    }
                    if pick == 4 {
                        if let BaseWorld::Custom { class, addon } = &mut m.config.base {
                            row(ui, &t("World class"), |ui| { ui.text_edit_singleline(class); });
                            row(ui, &t("Its addon"), |ui| { ui.text_edit_singleline(addon); });
                        }
                    }
                    ui.weak(t("The map takes over the settings of this world: its weather, light, sounds and the rest the config does not set."));
                    ui.checkbox(&mut m.config.has_ocean, t("Sea around the map (hasOcean)"));
                });
                section(ui, &t("Position"), true, |ui| {
                    let mut own = m.config.center.is_some();
                    if ui.checkbox(&mut own, t("Own map centre")).on_hover_text(t("Where the game's map opens; without it the middle of the terrain.")).changed() {
                        m.config.center = own.then_some([size * 0.5, size * 0.5]);
                    }
                    if let Some(c) = &mut m.config.center {
                        row(ui, "X", |ui| { ui.add(egui::DragValue::new(&mut c[0]).speed(5.0).range(0.0..=size).suffix(" m")); });
                        row(ui, "Z", |ui| { ui.add(egui::DragValue::new(&mut c[1]).speed(5.0).range(0.0..=size).suffix(" m")); });
                        if ui.button(t("Where the camera is")).clicked() { *c = [camera[0].clamp(0.0, size), camera[1].clamp(0.0, size)]; }
                    }
                    row(ui, &t("Latitude"), |ui| { ui.add(egui::DragValue::new(&mut m.latitude).speed(0.1).range(-90.0..=90.0).suffix("°")); });
                    row(ui, &t("Longitude"), |ui| { ui.add(egui::DragValue::new(&mut m.longitude).speed(0.1).range(-180.0..=180.0).suffix("°")); });
                    ui.weak(t("Latitude and longitude set where the sun and the stars stand."));
                });
                section(ui, &t("Map grid"), false, |ui| {
                    for (k, name) in ["Close up", "Middle", "Far out"].iter().enumerate() {
                        row(ui, &t(name), |ui| { ui.add(egui::DragValue::new(&mut m.config.grid_steps[k]).speed(10.0).range(10..=100000).suffix(" m")); });
                    }
                    ui.weak(t("Steps of the grid on the in-game map at its three zoom levels."));
                });
                section(ui, &t("Main menu scenes"), false, |ui| {
                    ui.weak(t("Places the main menu shows behind the character. Set one from where the 3D camera stands and looks; without any the base world's are used."));
                    let ground = |x: f32, z: f32| doc_height(x, z);
                    let from_camera = |s: &mut dz_core::world::CharacterScene| {
                        s.position = [cam_pos[0], cam_pos[2], (cam_pos[1] - ground(cam_pos[0], cam_pos[2])).max(0.2)];
                        let reach = 60.0;
                        s.target = [cam_pos[0] + cam_fwd[0] * reach, cam_pos[2] + cam_fwd[2] * reach, cam_pos[1] + cam_fwd[1] * reach];
                        s.fov = cam_fov.clamp(0.1, 2.5);
                    };
                    let mut remove = None;
                    let count = m.config.scenes.len();
                    for (k, s) in m.config.scenes.iter_mut().enumerate() {
                        egui::CollapsingHeader::new(format!("{}  {}", k + 1, s.name)).id_salt(("scene", k)).default_open(k + 1 == count).show(ui, |ui| {
                            row(ui, &t("Name"), |ui| { ui.text_edit_singleline(&mut s.name); });
                            row(ui, &t("Camera"), |ui| {
                                ui.add(egui::DragValue::new(&mut s.position[0]).speed(1.0).prefix("X "));
                                ui.add(egui::DragValue::new(&mut s.position[1]).speed(1.0).prefix("Z "));
                                ui.add(egui::DragValue::new(&mut s.position[2]).speed(0.1).prefix("↑ ").suffix(" m"));
                            });
                            row(ui, &t("Looks at"), |ui| {
                                ui.add(egui::DragValue::new(&mut s.target[0]).speed(1.0).prefix("X "));
                                ui.add(egui::DragValue::new(&mut s.target[1]).speed(1.0).prefix("Z "));
                                ui.add(egui::DragValue::new(&mut s.target[2]).speed(0.5).prefix("Y "));
                            });
                            let mut deg = s.fov.to_degrees();
                            row(ui, &t("Field of view"), |ui| { if ui.add(crate::theme::ValueField::new(&mut deg, 10.0..=120.0).suffix("°")).changed() { s.fov = deg.to_radians(); } });
                            row(ui, &t("Date and time"), |ui| {
                                ui.add(egui::DragValue::new(&mut s.date[2]).range(1..=31).prefix(""));
                                ui.label(".");
                                ui.add(egui::DragValue::new(&mut s.date[1]).range(1..=12));
                                ui.label(".");
                                ui.add(egui::DragValue::new(&mut s.date[0]).range(1900..=2100));
                                ui.add(egui::DragValue::new(&mut s.date[3]).range(0..=23));
                                ui.label(":");
                                ui.add(egui::DragValue::new(&mut s.date[4]).range(0..=59));
                            });
                            crate::theme::slider_field(ui, &t("Overcast"), crate::theme::ValueField::new(&mut s.overcast, 0.0..=1.0));
                            crate::theme::slider_field(ui, &t("Rain"), crate::theme::ValueField::new(&mut s.rain, 0.0..=1.0));
                            crate::theme::slider_field(ui, &t("Fog"), crate::theme::ValueField::new(&mut s.fog, 0.0..=1.0));
                            ui.horizontal(|ui| {
                                if ui.button(icons::with(icons::CAMERA, &t("From the camera"))).on_hover_text(t("Where the 3D camera stands and what it looks at.")).clicked() { from_camera(s); }
                                if ui.button(icons::with(icons::EYE, &t("Look from here"))).on_hover_text(t("Takes the 3D camera to this scene and applies its FOV, date/time, overcast and fog.")).clicked() { go_to = Some(s.clone()); }
                                if ui.button(icons::with(icons::TRASH, &t("Delete"))).clicked() { remove = Some(k); }
                            });
                        });
                    }
                    if let Some(k) = remove { m.config.scenes.remove(k); }
                    if ui.button(icons::with(icons::PLUS, &t("Add a scene from the camera"))).clicked() {
                        let mut s = dz_core::world::CharacterScene { name: format!("loc{}", m.config.scenes.len() + 1), ..Default::default() };
                        from_camera(&mut s);
                        m.config.scenes.push(s);
                    }
                });
                section(ui, &t("Start and intro"), false, |ui| {
                    let base = m.config.base.clone();
                    let mut list = m.config.cutscenes.join(", ");
                    row(ui, &t("Intro (cutscenes)"), |ui| {
                        if ui.add(egui::TextEdit::singleline(&mut list).hint_text(base_value(&base, "cutscenes")).desired_width(f32::INFINITY)).changed() {
                            m.config.cutscenes = list.split(',').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect();
                        }
                    });
                    ui.weak(t("Names of the intro missions, separated by commas; the base world's intro shows its own map."));
                    config_text(ui, &t("Start time"), &mut m.config.start_time, base_value(&base, "startTime"));
                    config_text(ui, &t("Start date"), &mut m.config.start_date, base_value(&base, "startDate"));
                    config_text(ui, &t("Central Economy folder (ceFiles)"), &mut m.config.ce_files, base_value(&base, "ceFiles"));
                    if ui.small_button(t("This map's ce folder")).clicked() { m.config.ce_files = format!("{}\\ce", m.map_id); }
                });
                section(ui, &t("Map item"), false, |ui| {
                    let base = m.config.base.clone();
                    ui.weak(t("The paper map players carry and the tourist boards; empty fields keep those of the base world."));
                    config_text(ui, &t("Name key"), &mut m.config.map_display_name_key, base_value(&base, "mapDisplayNameKey"));
                    config_text(ui, &t("Description key"), &mut m.config.map_description_key, base_value(&base, "mapDescriptionKey"));
                    config_text(ui, &t("Folded map texture"), &mut m.config.map_texture_closed, base_value(&base, "mapTextureClosed"));
                    config_text(ui, &t("Open map texture"), &mut m.config.map_texture_opened, base_value(&base, "mapTextureOpened"));
                    config_text(ui, &t("Legend texture"), &mut m.config.map_texture_legend, base_value(&base, "mapTextureLegend"));
                    config_text(ui, &t("User map folder"), &mut m.config.user_map_path, base_value(&base, "userMapPath"));
                });
                section(ui, &t("Terrain look"), false, |ui| {
                    let base = m.config.base.clone();
                    ui.label(t("Beyond the edge of the map"));
                    config_text(ui, &t("Satellite"), &mut m.config.outside_satellite, base_value(&base, "satellite"));
                    row(ui, &t("Terrain synthesis"), |ui| {
                        egui::ComboBox::from_id_salt("cfg_synth").selected_text(match m.config.outside_synth { None => t("(from the base world)"), Some(true) => t("On"), Some(false) => t("Off") }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut m.config.outside_synth, None, t("(from the base world)"));
                            ui.selectable_value(&mut m.config.outside_synth, Some(true), t("On"));
                            ui.selectable_value(&mut m.config.outside_synth, Some(false), t("Off"));
                        });
                    });
                    config_text(ui, &t("Surface texture"), &mut m.config.outside_texture, base_value(&base, "texture"));
                    config_text(ui, &t("Surface relief (nopx)"), &mut m.config.outside_nopx, base_value(&base, "nopx"));
                    ui.separator();
                    config_text(ui, &t("Middle distance texture"), &mut m.config.mid_detail_texture, base_value(&base, "midDetailTexture"));
                    config_text(ui, &t("Terrain normal map"), &mut m.config.terrain_normal_texture, base_value(&base, "terrainNormalTexture"));
                    config_number(ui, &t("Normal blend start"), &mut m.config.satellite_normal_blend_start, base_value(&base, "satNormStart"), 0.0..=5000.0, " m");
                    config_number(ui, &t("Normal blend end"), &mut m.config.satellite_normal_blend_end, base_value(&base, "satNormEnd"), 0.0..=10000.0, " m");
                    config_number(ui, &t("Terrain normal power"), &mut m.config.terrain_normal_power, base_value(&base, "terrainNormalPower"), 0.0..=10.0, "");
                    for (label, id_salt, flag) in [
                        (t("Height blending"), "cfg_hblend", &mut m.config.height_blending_mode),
                        (t("Bicubic filtering"), "cfg_bicubic", &mut m.config.bicubic_mode),
                    ] {
                        row(ui, &label, |ui| {
                            egui::ComboBox::from_id_salt(id_salt).selected_text(match flag { None => t("(from the base world)"), Some(true) => t("On"), Some(false) => t("Off") }).show_ui(ui, |ui| {
                                ui.selectable_value(flag, None, t("(from the base world)"));
                                ui.selectable_value(flag, Some(true), t("On"));
                                ui.selectable_value(flag, Some(false), t("Off"));
                            });
                        });
                    }
                    ui.weak(t("The textures of the base world show its own terrain; a map of its own needs its own."));
                });
                section(ui, &t("Sea and waves"), false, |ui| {
                    let base = m.config.base.clone();
                    config_text(ui, &t("Sea material"), &mut m.config.ocean_material, base_value(&base, "oceanMaterial"));
                    config_text(ui, &t("Calm sea material"), &mut m.config.ocean_nice_material, base_value(&base, "oceanMaterial"));
                    config_text(ui, &t("Storm sea material"), &mut m.config.ocean_storm_material, base_value(&base, "oceanMaterial"));
                    ui.weak(t("Leave empty to reuse Sea material for calm and storm weather too."));
                    config_number(ui, &t("Max tide"), &mut m.config.max_tide, base_value(&base, "maxTide"), 0.0..=10.0, " m");
                    config_number(ui, &t("Max wave"), &mut m.config.max_wave, base_value(&base, "maxWave"), 0.0..=5.0, " m");
                    config_number(ui, &t("Wave amplitude"), &mut m.config.wave_amplitude, base_value(&base, "waveAmplitude"), 0.0..=2.0, "");
                    config_number(ui, &t("Wave frequency"), &mut m.config.wave_frequency, base_value(&base, "waveFrequency"), 0.0..=50.0, "");
                    let mut oct = m.config.wave_octaves.map(|v| v as f32);
                    config_number(ui, &t("Wave octaves"), &mut oct, base_value(&base, "waveOctaves"), 1.0..=12.0, "");
                    m.config.wave_octaves = oct.map(|v| v.round() as u32);
                    config_number(ui, &t("Wave persistence"), &mut m.config.wave_persistence, base_value(&base, "wavePersistence"), 0.0..=2.0, "");
                });
                section(ui, &t("Atmosphere and sky"), false, |ui| {
                    let base = m.config.base.clone();
                    config_text(ui, &t("Environment map (envTexture)"), &mut m.config.env_texture, base_value(&base, "envTexture"));
                    config_text(ui, &t("Atmosphere texture"), &mut m.config.atmosphere_texture, base_value(&base, "atmosphereTexture"));
                    config_number(ui, &t("Stars intensity"), &mut m.config.stars_intensity, base_value(&base, "starsIntensity"), 0.0..=2.0, "");
                    config_number(ui, &t("Haze distance coef"), &mut m.config.haze_dist_coef, base_value(&base, "hazeDistCoef"), 0.0..=5.0, "");
                    config_number(ui, &t("Haze fog coef"), &mut m.config.haze_fog_coef, base_value(&base, "hazeFogCoef"), 0.0..=5.0, "");
                    config_number(ui, &t("Volumetric fog offset"), &mut m.config.vol_fog_offset, base_value(&base, "volFogOffset"), -500.0..=500.0, " m");
                });
                section(ui, &t("Ambient sound map"), false, |ui| {
                    let base = m.config.base.clone();
                    config_number(ui, &t("Sound map attenuation"), &mut m.config.sound_map_atten_coef, base_value(&base, "soundMapAttenCoef"), 0.0..=1.0, "");
                    let mut own_sm = m.config.sound_map.is_some();
                    if ui.checkbox(&mut own_sm, t("Override SoundMapValues")).changed() {
                        m.config.sound_map = own_sm.then(Default::default);
                    }
                    if let Some(sm) = &mut m.config.sound_map {
                        for (label, val) in [
                            (t("Hard trees"), &mut sm.treehard),
                            (t("Soft trees"), &mut sm.treesoft),
                            (t("Hard bushes"), &mut sm.bushhard),
                            (t("Soft bushes"), &mut sm.bushsoft),
                            (t("Forest weight"), &mut sm.forest),
                            (t("Houses weight"), &mut sm.house),
                            (t("Church weight"), &mut sm.church),
                        ] {
                            row(ui, &label, |ui| { ui.add(egui::DragValue::new(val).speed(0.01).range(0.0..=5.0)); });
                        }
                    }
                });
                section(ui, &t("Navmesh settings"), false, |ui| {
                    let base = m.config.base.clone();
                    row(ui, &t("Filter isolated islands"), |ui| {
                        egui::ComboBox::from_id_salt("cfg_nm_islands").selected_text(match m.config.navmesh_filter_islands { None => t("(from the base world)"), Some(true) => t("On"), Some(false) => t("Off") }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut m.config.navmesh_filter_islands, None, t("(from the base world)"));
                            ui.selectable_value(&mut m.config.navmesh_filter_islands, Some(true), t("On"));
                            ui.selectable_value(&mut m.config.navmesh_filter_islands, Some(false), t("Off"));
                        });
                    });
                    config_number(ui, &t("Tile width"), &mut m.config.navmesh_tile_width, base_value(&base, "tileWidth"), 10.0..=200.0, " m");
                    config_number(ui, &t("Agent max slope"), &mut m.config.navmesh_max_slope, base_value(&base, "maxSlope"), 10.0..=85.0, "°");
                    config_number(ui, &t("Agent max step"), &mut m.config.navmesh_max_step, base_value(&base, "maxStep"), 0.1..=2.0, " m");
                });
                section(ui, &t("Detail distances"), false, |ui| {
                    let base = m.config.base.clone();
                    config_number(ui, &t("Grass distance"), &mut m.config.clutter_dist, base_value(&base, "clutterDist"), 10.0..=500.0, " m");
                    config_number(ui, &t("Grass grid"), &mut m.config.clutter_grid, base_value(&base, "clutterGrid"), 0.25..=10.0, " m");
                    config_number(ui, &t("Surface detail distance"), &mut m.config.no_detail_dist, base_value(&base, "noDetailDist"), 5.0..=500.0, " m");
                    config_number(ui, &t("Full detail distance"), &mut m.config.full_detail_dist, base_value(&base, "fullDetailDist"), 1.0..=200.0, " m");
                    let mut trees = m.config.min_trees_in_forest_square.map(|v| v as f32);
                    config_number(ui, &t("Trees for a forest square"), &mut trees, base_value(&base, "minTrees"), 1.0..=100.0, "");
                    m.config.min_trees_in_forest_square = trees.map(|v| v.round() as u32);
                    let mut rocks = m.config.min_rocks_in_rock_square.map(|v| v as f32);
                    config_number(ui, &t("Rocks for a rock square"), &mut rocks, base_value(&base, "minRocks"), 1.0..=100.0, "");
                    m.config.min_rocks_in_rock_square = rocks.map(|v| v.round() as u32);
                });
                section(ui, &t("Addons and extra lines"), false, |ui| {
                    ui.label(t("Required addons, one per line"));
                    let mut text = m.config.required_addons.join("\n");
                    if ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_rows(3).desired_width(f32::INFINITY).hint_text("MyMod_Data")).changed() {
                        m.config.required_addons = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
                    }
                    ui.weak(t("DZ_Data and the addon of the base world are always there."));
                    ui.label(t("Lines in the world class"));
                    ui.add(egui::TextEdit::multiline(&mut m.config.extra_world).code_editor().desired_rows(5).desired_width(f32::INFINITY).hint_text("minTreesInForestSquare=10;"));
                    ui.label(t("Lines at the end of the file"));
                    ui.add(egui::TextEdit::multiline(&mut m.config.extra_file).code_editor().desired_rows(4).desired_width(f32::INFINITY));
                    ui.weak(t("Written as they are; locations come from the key points."));
                });
                ui.add_space(6.0);
                ui.separator();
                if ui.button(icons::with(icons::ARROW_COUNTER_CLOCKWISE, &t("Back to the defaults"))).on_hover_text(t("Clears every setting of this window, so the values of the base world apply again.")).clicked() { m.config = dz_core::world::MapConfig { surfaces: std::mem::take(&mut m.config.surfaces), ..Default::default() }; }
            });
            let ui = &mut cols[1];
            ui.horizontal(|ui| {
                ui.strong("world\\config.cpp");
                if ui.button(icons::with(icons::COPY, &t("Copy"))).clicked() { copied = true; }
            });
            if let Some((_, lines, full_text, braces)) = map_cfg_preview {
                if copied { ui.ctx().copy_text(full_text.clone()); }
                if *braces != 0 {
                    ui.colored_label(theme::pal().danger, tf("The braces do not pair up ({0}); check the extra lines.", &[&braces.to_string()]));
                }
                let row_h = ui.text_style_height(&egui::TextStyle::Monospace).max(14.0);
                egui::ScrollArea::both().id_salt("cfg_preview").auto_shrink([false, false]).show_rows(ui, row_h, lines.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for i in range {
                        ui.add(egui::Label::new(egui::RichText::new(&lines[i]).monospace()).wrap_mode(egui::TextWrapMode::Extend));
                    }
                });
            }
        });
    });
    if doc.world.meta != before {
        doc.history.revision += 1;
        app.map_cfg_preview = None;
    }
    if let Some(use_cfg) = preview_action {
        if use_cfg {
            app.settings.all_from_map_config();
            app.apply_map_config_lighting();
        } else {
            app.settings.all_from_editor();
        }
        app.settings.save();
    }
    if copied {
        app.status = t("The config is on the clipboard");
    }
    if let Some(s) = go_to {
        let (ground, lat) = app.doc.as_ref().map_or((0.0, 50.0), |d| (d.world.height.sample(s.position[0], s.position[1]), d.world.meta.latitude));
        let pos = [s.position[0], ground + s.position[2], s.position[1]];
        let d = [s.target[0] - pos[0], s.target[2] - pos[1], s.target[1] - pos[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-3);
        app.camera.pos = pos;
        app.camera.yaw = d[0].atan2(d[2]);
        app.camera.pitch = (d[1] / len).asin();
        app.camera.fov = s.fov;
        app.settings.fov = s.fov.to_degrees().clamp(20.0, 120.0);
        let hour = (s.date[3].clamp(0, 23) as f32 + s.date[4].clamp(0, 59) as f32 / 60.0).clamp(0.0, 24.0);
        let day = dz_core::world_preview::day_of_year(s.date[2], s.date[1]);
        app.time_of_day = hour;
        app.overcast = s.overcast.clamp(0.0, 1.0);
        let shadow_range = app.settings.lighting.shadow_range;
        let exposure = app.settings.lighting.exposure;
        let mut l = crate::settings::Lighting::at(hour, app.overcast, lat, day);
        l.fog = (l.fog + s.fog.clamp(0.0, 1.0) * 4.0).clamp(0.0, 6.0);
        l.shadow_range = shadow_range;
        l.exposure = exposure;
        app.settings.lighting = l;
        app.view_mode = crate::app::ViewMode::Perspective;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum ProjectPage {
    #[default]
    General,
    TileSurfaces,
}

impl ProjectPage {
    const ALL: [Self; 2] = [Self::General, Self::TileSurfaces];
    fn title(self) -> (&'static str, &'static str) {
        match self {
            Self::General => (icons::GEAR, "General"),
            Self::TileSurfaces => (icons::SQUARES_FOUR, "Tile surfaces"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayerRule {
    Auto,
    Protect,
    RemoveFirst,
}

fn draw_surface_swatch(ui: &mut egui::Ui, size: f32, thumb: Option<egui::TextureId>, color: [u8; 3]) {
    use egui::Stroke;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    match thumb {
        Some(tex) => {
            ui.painter().image(tex, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0_f32, theme::pal().border), egui::StrokeKind::Inside);
        }
        None => {
            ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(color[0], color[1], color[2]));
            ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0_f32, Color32::from_black_alpha(120)), egui::StrokeKind::Inside);
        }
    }
}

fn project_window(app: &mut App, ctx: &egui::Context, open: &mut bool) {
    use dz_core::mask_limit::{FixScope, ReplaceMode};
    use egui::Stroke;
    let layer_pics: Vec<Option<egui::TextureId>> = app.layer_thumbs.iter().map(|t| t.as_ref().map(|t| t.id())).collect();
    let Some(doc) = &mut app.doc else { *open = false; return };
    let before = doc.world.meta.clone();
    let layers: Vec<(String, [u8; 3])> = doc.world.layers.iter().map(|l| (l.name.clone(), l.color)).collect();
    let layer_names: Vec<String> = layers.iter().map(|(n, _)| n.clone()).collect();
    let mask_w = doc.world.mask.width.max(1) as f32;
    let mask_h = doc.world.mask.height.max(1) as f32;
    let size_m = doc.world.meta.size_m();
    let mut tile_limit = app.tile_limit.clone();
    let opts_before = tile_limit.options.clone();
    let (mut check, mut clear_marks, mut fix) = (false, false, false);
    let mut fly_target: Option<(u32, u32, [f32; 2])> = None;
    let mut open_config = false;
    let m = &mut doc.world.meta;
    let page_id = egui::Id::new("project_settings_page");
    let mut page: ProjectPage = ctx.data_mut(|d| d.get_temp(page_id)).unwrap_or_default();
    let title = icons::with(icons::SLIDERS_HORIZONTAL, &t("Project settings"));
    crate::theme::PopupWindow::new(egui::Id::new("project_settings_window"), &title)
        .default_size([740.0, 560.0])
        .min_size([560.0, 400.0])
        .show(ctx, open, |ui| {
        ui.horizontal_top(|ui| {
            // Left navigation column, matching the editor Settings window.
            ui.allocate_ui_with_layout(egui::vec2(160.0, 0.0), egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                for p in ProjectPage::ALL {
                    let (icon, name) = p.title();
                    let label = if p == ProjectPage::TileSurfaces && !tile_limit.issues.is_empty() {
                        format!("{} ({})", icons::with(icon, &t(name)), tile_limit.issues.len())
                    } else {
                        icons::with(icon, &t(name))
                    };
                    let color = if p == ProjectPage::TileSurfaces && tile_limit.needs_check {
                        theme::pal().warn
                    } else if p == ProjectPage::TileSurfaces && !tile_limit.issues.is_empty() {
                        theme::pal().error
                    } else if page == p {
                        theme::pal().selected_text
                    } else {
                        theme::pal().text
                    };
                    if ui.add(egui::SelectableLabel::new(page == p, RichText::new(label).color(color))).clicked() {
                        page = p;
                    }
                    ui.add_space(2.0);
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                egui::ScrollArea::vertical().id_salt(("project_page_body", page as u8)).auto_shrink([false, false]).show(ui, |ui| {
                    match page {
                        ProjectPage::General => {
                            section(ui, &icons::with(icons::FOLDER, &t("Project")), true, |ui| {
                                row(ui, &t("Name"), |ui| { ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(f32::INFINITY)); });
                                row(ui, &t("Map ID"), |ui| { ui.add(egui::TextEdit::singleline(&mut m.map_id).desired_width(f32::INFINITY)); });
                                row(ui, &t("Author"), |ui| { ui.add(egui::TextEdit::singleline(&mut m.author).desired_width(f32::INFINITY)); });
                            });
                            section(ui, &icons::with(icons::GLOBE, &t("World")), true, |ui| {
                                row(ui, &t("Sea level"), |ui| { ui.add_sized([ui.available_width(), 22.0], egui::DragValue::new(&mut m.sea_level).speed(0.1).suffix(" m")); });
                                row(ui, &t("Easting offset"), |ui| { ui.add_sized([ui.available_width(), 22.0], egui::DragValue::new(&mut m.easting).speed(100.0)); });
                                row(ui, &t("Latitude"), |ui| { ui.add_sized([ui.available_width(), 22.0], egui::DragValue::new(&mut m.latitude).speed(0.1).range(-90.0..=90.0).suffix("°")); });
                                row(ui, &t("Longitude"), |ui| { ui.add_sized([ui.available_width(), 22.0], egui::DragValue::new(&mut m.longitude).speed(0.1).range(-180.0..=180.0).suffix("°")); });
                            });
                            section(ui, &icons::with(icons::EXPORT, &t("Export")), true, |ui| {
                                theme::check_row(ui, &mut m.write_underground_flag, t("Write the newer WRP format with underground flag"));
                                ui.add_space(4.0);
                                if ui.button(icons::with(icons::FILE_CODE, &t("Map config..."))).on_hover_text(t("The world config (CfgWorlds) of the map, written to config.cpp on export.")).clicked() {
                                    open_config = true;
                                }
                            });
                            section(ui, &icons::with(icons::INFO, &t("Terrain summary")), true, |ui| {
                                fit_frame(
                                    ui,
                                    egui::Frame::new()
                                        .fill(theme::pal().card)
                                        .stroke(Stroke::new(1.0_f32, theme::pal().border))
                                        .corner_radius(4)
                                        .inner_margin(egui::Margin::symmetric(10, 8)),
                                    |ui| {
                                        ui.label(RichText::new(tf("Terrain {0} × {0}, cell {1} m, map {2} m", &[&m.terrain_size.to_string(), &m.terrain_cell.to_string(), &m.size_m().to_string()])).color(theme::pal().text_bright));
                                        ui.label(RichText::new(tf("Land grid {0}, cell {1} m, {2} tiles per side", &[&m.land_size().to_string(), &m.land_cell().to_string(), &m.tiles().to_string()])).color(theme::pal().text_dim));
                                    },
                                );
                            });
                        }
                        ProjectPage::TileSurfaces => {
                            section(ui, &icons::with(icons::GRID_FOUR, &t("Tile grid")), true, |ui| {
                                row(ui, &t("Tile size"), |ui| {
                                    theme::segmented(ui, &mut m.tile_px, &[
                                        (256u32, "256".to_string(), String::new()),
                                        (512, "512".to_string(), String::new()),
                                        (1024, "1024".to_string(), String::new()),
                                        (2048, "2048".to_string(), String::new()),
                                    ]);
                                });
                                row(ui, &t("Land cells per tile"), |ui| {
                                    // Automatic first, then the sizes near it that divide the land grid.
                                    let auto = m.auto_tile_cells();
                                    let tip = |n: u32| tf("{0} × {0} tiles, {1} m each", &[&(m.land_size() / n).to_string(), &format!("{:.0}", m.land_cell() * n as f32)]);
                                    let mut choices = vec![(0u32, tf("Auto ({0})", &[&auto.to_string()]), tip(auto))];
                                    for n in m.tile_cell_choices().into_iter().filter(|&n| n * 4 >= auto && n <= auto * 4) {
                                        choices.push((n, n.to_string(), tip(n)));
                                    }
                                    if m.tile_cells != 0 && !choices.iter().any(|c| c.0 == m.tile_cells) {
                                        m.tile_cells = 0;
                                    }
                                    theme::segmented(ui, &mut m.tile_cells, &choices);
                                });
                                row(ui, &t("Surfaces per tile"), |ui| {
                                    theme::segmented(ui, &mut m.max_tile_surfaces, &[
                                        (1u8, "1".to_string(), String::new()),
                                        (2, "2".to_string(), String::new()),
                                        (3, "3".to_string(), String::new()),
                                        (4, "4".to_string(), String::new()),
                                        (5, "5".to_string(), String::new()),
                                        (6, "6".to_string(), String::new()),
                                    ]);
                                });
                                ui.add_space(2.0);
                                about(ui, &t("Land cells per tile sets how much ground one satellite and mask tile covers. Bigger tiles mean fewer files and fewer terrain materials."));
                                about(ui, &t("Changing this does not modify the mask; run Check tiles afterwards."));
                                about(ui, &t("When a tile really uses 6, the whole map is exported like Terrain Builder's 6-material mode (TerrainX), without satellite normal maps."));
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let check_btn = if tile_limit.needs_check {
                                        egui::Button::new(RichText::new(icons::with(icons::MAGNIFYING_GLASS, &t("Check tiles"))).color(theme::pal().on_accent))
                                            .fill(theme::pal().accent)
                                            .stroke(Stroke::NONE)
                                            .min_size(egui::vec2(0.0, 24.0))
                                    } else {
                                        egui::Button::new(icons::with(icons::MAGNIFYING_GLASS, &t("Check tiles")))
                                            .min_size(egui::vec2(0.0, 24.0))
                                    };
                                    if ui.add(check_btn).clicked() {
                                        check = true;
                                    }
                                    if !tile_limit.issues.is_empty() {
                                        let on = tile_limit.show_pixels;
                                        let eye_btn = egui::Button::new(
                                            RichText::new(icons::with(icons::EYE, &t("Highlight excess pixels")))
                                                .color(if on { theme::pal().toggle_on_text } else { theme::pal().text }),
                                        )
                                        .fill(if on { theme::pal().toggle_on } else { theme::pal().section })
                                        .min_size(egui::vec2(0.0, 24.0));
                                        if ui.add(eye_btn).clicked() {
                                            tile_limit.show_pixels = !tile_limit.show_pixels;
                                        }
                                        if ui.add(egui::Button::new(icons::with(icons::X, &t("Clear marks"))).min_size(egui::vec2(0.0, 24.0))).clicked() {
                                            clear_marks = true;
                                        }
                                    }
                                });
                                // Status banner card
                                let banner: Option<(Color32, &str, String)> = if tile_limit.needs_check {
                                    Some((theme::pal().warn, icons::WARNING, t("Surface limit changed. Run Check tiles to find tiles over the limit.")))
                                } else if !tile_limit.issues.is_empty() {
                                    let total_px: u64 = tile_limit.issues.iter().map(|i| i.excess_pixels as u64).sum();
                                    Some((theme::pal().error, icons::WARNING_CIRCLE, tf("{0} tiles over the limit ({1} excess pixels)", &[&tile_limit.issues.len().to_string(), &total_px.to_string()])))
                                } else if let Some(rep) = tile_limit.last_report {
                                    if rep.remaining_over == 0 {
                                        Some((theme::pal().ok, icons::CHECK_CIRCLE, tf("Fixed {0} tiles ({1} pixels changed).", &[&rep.tiles_fixed.to_string(), &rep.pixels_changed.to_string()])))
                                    } else {
                                        Some((theme::pal().warn, icons::WARNING, tf("Fixed {0} tiles ({1} pixels changed), {2} tiles still over the limit.", &[&rep.tiles_fixed.to_string(), &rep.pixels_changed.to_string(), &rep.remaining_over.to_string()])))
                                    }
                                } else {
                                    None
                                };
                                if let Some((col, icon, msg)) = banner {
                                    ui.add_space(4.0);
                                    fit_frame(
                                        ui,
                                        egui::Frame::new()
                                            .fill(theme::pal().card)
                                            .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.7)))
                                            .corner_radius(4)
                                            .inner_margin(egui::Margin::symmetric(8, 6)),
                                        |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.colored_label(col, icon);
                                                ui.colored_label(col, msg);
                                            });
                                        },
                                    );
                                }
                            });

                            if !tile_limit.issues.is_empty() {
                                let limit = m.max_tile_surfaces.max(1) as usize;
                                section(ui, &icons::with(icons::LIST_CHECKS, &t("Tiles over the limit")), true, |ui| {
                                    let avail_w = ui.available_width();
                                    let left_w = (avail_w * 0.42).clamp(170.0, 230.0);
                                    // What the two frames add round their contents (margins and border) and the
                                    // gap between them. Leaving it out made the row wider than the window, which
                                    // then grew by that much every frame.
                                    let frames = (4.0 + 1.0) * 2.0 + (6.0 + 1.0) * 2.0 + ui.spacing().item_spacing.x;
                                    let right_w = (avail_w - left_w - frames).floor().max(120.0);
                                    ui.horizontal_top(|ui| {
                                        // Left pane: scrollable tile list with alternating rows.
                                        egui::Frame::new()
                                            .fill(theme::pal().card)
                                            .stroke(Stroke::new(1.0_f32, theme::pal().border))
                                            .corner_radius(4)
                                            .inner_margin(egui::Margin::same(4))
                                            .show(ui, |ui| {
                                                ui.set_width(left_w);
                                                // The frame takes the row layout of `horizontal_top`: put the list back in a column.
                                                ui.vertical(|ui| {
                                                egui::ScrollArea::vertical().id_salt("tile_issues_list").max_height(190.0).auto_shrink([false, false]).show(ui, |ui| {
                                                    ui.spacing_mut().item_spacing.y = 1.0;
                                                    for (idx, issue) in tile_limit.issues.iter().enumerate() {
                                                        let is_sel = tile_limit.selected == Some((issue.col, issue.row));
                                                        let bg = if is_sel { theme::pal().accent_soft } else if idx % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                                                        fit_frame(ui, egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(4, 2)), |ui| {
                                                            ui.horizontal(|ui| {
                                                                if ui.add(egui::Button::new(RichText::new(icons::CROSSHAIR).color(if is_sel { theme::pal().selected_text } else { theme::pal().text_dim })).frame(false))
                                                                    .on_hover_text(t("Go to the excess pixels on this tile"))
                                                                    .clicked()
                                                                {
                                                                    fly_target = Some((issue.col, issue.row, issue.focus_px));
                                                                }
                                                                let name = format!("{:03}_{:03}", issue.col, issue.row);
                                                                let r = ui.add(egui::Label::new(RichText::new(name).monospace().color(if is_sel { theme::pal().selected_text } else { theme::pal().text_bright })).sense(egui::Sense::click()));
                                                                if r.clicked() {
                                                                    tile_limit.selected = Some((issue.col, issue.row));
                                                                }
                                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                    let right_txt = format!("({}/{})  {} px", issue.surfaces.len(), limit, issue.excess_pixels);
                                                                    let r2 = ui.add(egui::Label::new(RichText::new(right_txt).small().monospace().color(if is_sel { theme::pal().selected_note } else { theme::pal().text_dim })).sense(egui::Sense::click()));
                                                                    if r2.clicked() {
                                                                        tile_limit.selected = Some((issue.col, issue.row));
                                                                    }
                                                                });
                                                            });
                                                        });
                                                    }
                                                });
                                                });
                                            });
                                        // Right pane: surfaces on the selected tile.
                                        egui::Frame::new()
                                            .fill(theme::pal().card)
                                            .stroke(Stroke::new(1.0_f32, theme::pal().border))
                                            .corner_radius(4)
                                            .inner_margin(egui::Margin::same(6))
                                            .show(ui, |ui| {
                                                ui.set_width(right_w);
                                                ui.vertical(|ui| {
                                                let chosen_issue = tile_limit.selected
                                                    .and_then(|(sc, sr)| tile_limit.issues.iter().find(|i| i.col == sc && i.row == sr))
                                                    .or_else(|| tile_limit.issues.first())
                                                    .cloned();
                                                if let Some(issue) = chosen_issue {
                                                    let tile_name = format!("{:03}_{:03}", issue.col, issue.row);
                                                    ui.label(RichText::new(tf("Tile {0} surfaces", &[&tile_name])).font(icons::strong(12.5)).color(theme::pal().text_bright));
                                                    ui.add_space(4.0);
                                                    egui::ScrollArea::vertical().id_salt("tile_selected_surfaces").max_height(166.0).auto_shrink([false, false]).show(ui, |ui| {
                                                        ui.spacing_mut().item_spacing.y = 1.0;
                                                        for (idx, &(layer, count)) in issue.surfaces.iter().enumerate() {
                                                            let (lname, lcol) = layers.get(layer as usize).map(|(n, c)| (n.as_str(), *c)).unwrap_or(("?", [128, 128, 128]));
                                                            let thumb = layer_pics.get(layer as usize).copied().flatten();
                                                            let is_excess = issue.excess_layers.contains(&layer);
                                                            let is_prot = tile_limit.options.protected.contains(&layer);
                                                            let is_rem = tile_limit.options.remove_first.contains(&layer);
                                                            let bg = if idx % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                                                            fit_frame(ui, egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(4, 3)), |ui| {
                                                                ui.horizontal(|ui| {
                                                                    draw_surface_swatch(ui, 16.0, thumb, lcol);
                                                                    ui.add(egui::Label::new(RichText::new(lname).color(if is_excess { theme::pal().text_bright } else { theme::pal().text })).truncate());
                                                                    ui.label(RichText::new(format!("{count} px")).small().monospace().color(theme::pal().text_dim));
                                                                    if is_excess {
                                                                        ui.colored_label(theme::pal().error, RichText::new(t("to remove")).small());
                                                                    } else if is_prot {
                                                                        ui.colored_label(theme::pal().ok, RichText::new(t("protected")).small());
                                                                    }
                                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                        let rem_btn = egui::Button::new(RichText::new(icons::TRASH).color(if is_rem { Color32::WHITE } else { theme::pal().text_dim }))
                                                                            .fill(if is_rem { theme::pal().error } else { theme::pal().section })
                                                                            .min_size(egui::vec2(22.0, 20.0));
                                                                        if ui.add(rem_btn).on_hover_text(t("Remove first")).clicked() {
                                                                            tile_limit.options.protected.retain(|&x| x != layer);
                                                                            if is_rem { tile_limit.options.remove_first.retain(|&x| x != layer); } else { tile_limit.options.remove_first.push(layer); }
                                                                        }
                                                                        let prot_btn = egui::Button::new(RichText::new(icons::SHIELD_CHECK).color(if is_prot { Color32::WHITE } else { theme::pal().text_dim }))
                                                                            .fill(if is_prot { theme::pal().ok } else { theme::pal().section })
                                                                            .min_size(egui::vec2(22.0, 20.0));
                                                                        if ui.add(prot_btn).on_hover_text(t("Protect")).clicked() {
                                                                            tile_limit.options.remove_first.retain(|&x| x != layer);
                                                                            if is_prot { tile_limit.options.protected.retain(|&x| x != layer); } else { tile_limit.options.protected.push(layer); }
                                                                        }
                                                                    });
                                                                });
                                                            });
                                                        }
                                                    });
                                                }
                                                });
                                            });
                                    });
                                });
                            }

                            section(ui, &icons::with(icons::WRENCH, &t("Fix options")), true, |ui| {
                                let mut replace_kind = match tile_limit.options.replace {
                                    ReplaceMode::Nearest => 0u8,
                                    ReplaceMode::MostUsed => 1,
                                    ReplaceMode::Layer(_) => 2,
                                };
                                row(ui, &t("Replace with"), |ui| {
                                    if theme::segmented(ui, &mut replace_kind, &[
                                        (0, t("Nearest"), t("Nearest kept surface")),
                                        (1, t("Most used"), t("Most used surface on tile")),
                                        (2, t("Chosen surface"), String::new()),
                                    ]) {
                                        tile_limit.options.replace = match replace_kind {
                                            0 => ReplaceMode::Nearest,
                                            1 => ReplaceMode::MostUsed,
                                            _ => ReplaceMode::Layer(match tile_limit.options.replace { ReplaceMode::Layer(l) => l, _ => 0 }),
                                        };
                                    }
                                });
                                if let ReplaceMode::Layer(mut chosen) = tile_limit.options.replace {
                                    row(ui, &t("Target surface"), |ui| {
                                        let mut idx = chosen as usize;
                                        let w = ui.available_width();
                                        if theme::surface_pick(ui, "fix_target_surface", &mut idx, None, &layer_names, &layer_pics, |i, _| i, w) {
                                            chosen = idx as u8;
                                        }
                                    });
                                    tile_limit.options.replace = ReplaceMode::Layer(chosen);
                                }
                                let mut is_single = matches!(tile_limit.options.scope, FixScope::SingleTile(_, _));
                                row(ui, &t("Fix scope"), |ui| {
                                    if theme::segmented(ui, &mut is_single, &[
                                        (false, t("All tiles over the limit"), String::new()),
                                        (true, t("Selected tile only"), String::new()),
                                    ]) {
                                        tile_limit.options.scope = if is_single {
                                            let (c, r) = tile_limit.selected.unwrap_or((0, 0));
                                            FixScope::SingleTile(c, r)
                                        } else {
                                            FixScope::AllOverLimit
                                        };
                                    }
                                });
                                if matches!(tile_limit.options.scope, FixScope::SingleTile(_, _)) {
                                    if let Some((c, r)) = tile_limit.selected {
                                        tile_limit.options.scope = FixScope::SingleTile(c, r);
                                    }
                                }
                                ui.add_space(4.0);
                                theme::subsection(ui, &t("Surface priority"), false, |ui| {
                                    about(ui, &t("Protect surfaces you want to keep, or mark surfaces to remove first."));
                                    ui.add_space(2.0);
                                    fit_frame(
                                        ui,
                                        egui::Frame::new()
                                            .fill(theme::pal().card)
                                            .stroke(Stroke::new(1.0_f32, theme::pal().border))
                                            .corner_radius(4)
                                            .inner_margin(egui::Margin::same(4)),
                                        |ui| {
                                            egui::ScrollArea::vertical().id_salt("fix_surface_priority").max_height(160.0).auto_shrink([false, false]).show(ui, |ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                for (idx, (lname, lcol)) in layers.iter().enumerate() {
                                                    let id = idx as u8;
                                                    let thumb = layer_pics.get(idx).copied().flatten();
                                                    let mut rule = if tile_limit.options.protected.contains(&id) {
                                                        LayerRule::Protect
                                                    } else if tile_limit.options.remove_first.contains(&id) {
                                                        LayerRule::RemoveFirst
                                                    } else {
                                                        LayerRule::Auto
                                                    };
                                                    let bg = if idx % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                                                    fit_frame(ui, egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(6, 2)), |ui| {
                                                        ui.horizontal(|ui| {
                                                            draw_surface_swatch(ui, 16.0, thumb, *lcol);
                                                            ui.add(egui::Label::new(lname).truncate());
                                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                if theme::segmented(ui, &mut rule, &[
                                                                    (LayerRule::Auto, t("Auto"), String::new()),
                                                                    (LayerRule::Protect, t("Protect"), String::new()),
                                                                    (LayerRule::RemoveFirst, t("Remove first"), String::new()),
                                                                ]) {
                                                                    tile_limit.options.protected.retain(|&x| x != id);
                                                                    tile_limit.options.remove_first.retain(|&x| x != id);
                                                                    match rule {
                                                                        LayerRule::Protect => tile_limit.options.protected.push(id),
                                                                        LayerRule::RemoveFirst => tile_limit.options.remove_first.push(id),
                                                                        LayerRule::Auto => {}
                                                                    }
                                                                }
                                                            });
                                                        });
                                                    });
                                                }
                                            });
                                        });
                                });
                                ui.add_space(6.0);
                                let single_ready = !matches!(tile_limit.options.scope, FixScope::SingleTile(_, _)) || tile_limit.selected.is_some();
                                let preview_px: u64 = match tile_limit.options.scope {
                                    FixScope::AllOverLimit => tile_limit.issues.iter().map(|i| i.excess_pixels as u64).sum(),
                                    FixScope::SingleTile(c, r) => tile_limit.issues.iter().find(|i| i.col == c && i.row == r).map_or(0, |i| i.excess_pixels as u64),
                                };
                                let fix_label = if tile_limit.issues.is_empty() {
                                    t("Fix tiles")
                                } else if matches!(tile_limit.options.scope, FixScope::SingleTile(_, _)) {
                                    tf("Fix selected tile ({0} px)", &[&preview_px.to_string()])
                                } else {
                                    tf("Fix tiles ({0} px)", &[&preview_px.to_string()])
                                };
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let btn = egui::Button::new(
                                        RichText::new(icons::with(icons::WRENCH, &fix_label))
                                            .color(if single_ready { theme::pal().on_accent } else { theme::pal().text_dim }),
                                    )
                                    .fill(if single_ready { theme::pal().accent } else { theme::pal().section })
                                    .stroke(Stroke::NONE)
                                    .min_size(egui::vec2(140.0, 26.0));
                                    let resp = ui.add_enabled(single_ready, btn);
                                    if !single_ready {
                                        resp.on_disabled_hover_text(t("Choose a tile from the list above first."));
                                    } else if resp.clicked() {
                                        fix = true;
                                    }
                                });
                            });
                        }
                    }
                });
            });
        });
    });
    ctx.data_mut(|d| d.insert_temp(page_id, page));

    let limit_changed = doc.world.meta.max_tile_surfaces != before.max_tile_surfaces || doc.world.meta.tile_px != before.tile_px || doc.world.meta.tile_cells != before.tile_cells;
    if doc.world.meta != before {
        doc.history.revision += 1;
    }
    if limit_changed {
        // Changing the surface limit must NOT alter mask pixels; prompt the user to run Check tiles.
        tile_limit.issues.clear();
        tile_limit.selected = None;
        tile_limit.last_report = None;
        tile_limit.needs_check = true;
    } else if clear_marks {
        tile_limit.issues.clear();
        tile_limit.selected = None;
        tile_limit.last_report = None;
    } else if !tile_limit.issues.is_empty() && tile_limit.options != opts_before {
        // Live-update excess pixel highlights whenever the user changes fix options.
        tile_limit.issues = dz_core::mask_limit::scan_detailed(&doc.world, &tile_limit.options);
    }
    app.tile_limit = tile_limit;
    if limit_changed {
        app.info(t("Surface limit changed. Run Check tiles to find tiles over the limit."));
    }
    if open_config {
        app.dialog = Dialog::MapConfig;
        return;
    }
    if let Some((col, row, focus_px)) = fly_target {
        app.tile_limit.selected = Some((col, row));
        let wx = (focus_px[0] / mask_w * size_m).clamp(0.0, size_m);
        let wz = ((1.0 - focus_px[1] / mask_h) * size_m).clamp(0.0, size_m);
        crate::goto::fly_to(app, dz_core::goto::Spot { x: wx, z: wz, radius: 60.0 });
    }
    if check {
        let Some(doc) = &app.doc else { return };
        app.tile_limit.needs_check = false;
        app.tile_limit.last_report = None;
        app.tile_limit.issues = dz_core::mask_limit::scan_detailed(&doc.world, &app.tile_limit.options);
        if let Some(sel) = app.tile_limit.selected {
            if !app.tile_limit.issues.iter().any(|i| (i.col, i.row) == sel) {
                app.tile_limit.selected = app.tile_limit.issues.first().map(|i| (i.col, i.row));
            }
        } else {
            app.tile_limit.selected = app.tile_limit.issues.first().map(|i| (i.col, i.row));
        }
        let n = app.tile_limit.issues.len();
        if n == 0 {
            app.info(t("All tiles are within the surface limit."));
        } else {
            let total_px: u64 = app.tile_limit.issues.iter().map(|i| i.excess_pixels as u64).sum();
            app.info(tf("{0} tiles over the limit ({1} excess pixels)", &[&n.to_string(), &total_px.to_string()]));
        }
    }
    if fix {
        let Some(doc) = &app.doc else { return };
        let opts = app.tile_limit.options.clone();
        let mut w = doc.world.lite();
        let report = dz_core::mask_limit::enforce_with(&mut w, &opts);
        let data = w.mask.data;
        if report.pixels_changed > 0 {
            app.apply_mask(&t("Fix tiles"), data);
        }
        app.tile_limit.needs_check = false;
        app.tile_limit.last_report = Some(report);
        if let Some(doc) = &app.doc {
            app.tile_limit.issues = dz_core::mask_limit::scan_detailed(&doc.world, &app.tile_limit.options);
            if let Some(sel) = app.tile_limit.selected {
                if !app.tile_limit.issues.iter().any(|i| (i.col, i.row) == sel) {
                    app.tile_limit.selected = app.tile_limit.issues.first().map(|i| (i.col, i.row));
                }
            }
        }
        if report.remaining_over == 0 {
            app.info(tf("Fixed {0} tiles ({1} pixels changed).", &[&report.tiles_fixed.to_string(), &report.pixels_changed.to_string()]));
        } else {
            app.info(tf("Fixed {0} tiles ({1} pixels changed), {2} tiles still over the limit.", &[&report.tiles_fixed.to_string(), &report.pixels_changed.to_string(), &report.remaining_over.to_string()]));
        }
    }
}

#[cfg(test)]
mod toolbar_tests {
    use super::toolbar_step;

    #[test]
    fn the_toolbar_leaves_out_only_what_does_not_fit() {
        let needs = |s: usize| Some([1800.0, 1500.0, 1350.0, 1250.0, 1100.0, 900.0][s]);
        assert_eq!(toolbar_step(1900.0, needs), 0);
        assert_eq!(toolbar_step(1750.0, needs), 1, "names that do not fit are left out");
        assert_eq!(toolbar_step(1500.0, needs), 1);
        assert_eq!(toolbar_step(1400.0, needs), 2);
        assert_eq!(toolbar_step(1300.0, needs), 3);
        assert_eq!(toolbar_step(1150.0, needs), 4);
        assert_eq!(toolbar_step(800.0, needs), 5);
        assert_eq!(toolbar_step(900.0, |s| (s < 2).then_some(1500.0)), 2, "a step not drawn yet is tried");
    }
}
