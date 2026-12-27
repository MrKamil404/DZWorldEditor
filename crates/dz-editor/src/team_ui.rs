//! Team work: everyone works on their own copy of the map and the changes are
//! merged at the end of the day through a shared folder; see `dz_core::team`.
use crate::app::{App, Finish};
use crate::i18n::{t, tf};
use crate::icons;
use dz_core::project;
use dz_core::team::{self, BatchStep, Choice, ConflictKey, ConflictKind, Incoming, MergeBatch, Merged, PatchHeader, Prepared, Summary, TeamState};
use dz_core::world::World;
use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often the team folder is looked at for new changes.
const SCAN_EVERY: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct TeamUi {
    pub open: bool,
    /// The project the state below belongs to.
    dir: Option<PathBuf>,
    state: TeamState,
    incoming: Incoming,
    last_scan: Option<Instant>,
    merge: Option<Box<MergeView>>,
    /// A team task runs: the project on disk is being read or written.
    busy: bool,
    /// The outliner shows only what this person made or owns; `None` shows everything.
    pub filter: Option<String>,
    /// People named in this session who have nothing of their own yet.
    extra_people: Vec<String>,
    /// A name being typed in a menu of people.
    new_person: String,
    /// The merge itself runs: the project is about to be replaced, so editing waits.
    merging: bool,
    /// Visual diff of an incoming patch currently highlighted on the 2D/3D map.
    pub diff_overlay: Option<team::PatchMapDiff>,
}

enum MergeMode {
    Single(Prepared),
    Batch { batch: MergeBatch, index: usize, total: usize },
}

struct MergeView {
    mode: MergeMode,
    header: PatchHeader,
    merged: Merged,
    choices: HashMap<ConflictKey, Choice>,
}

impl TeamUi {
    /// Changes of others waiting to be merged.
    pub fn waiting(&self) -> usize {
        self.incoming.ready.len()
    }
    /// A team task reads or writes the project now; autosave waits for it.
    pub fn busy(&self) -> bool {
        self.busy
    }
    /// Changes of others are being merged into the project; editing waits for it.
    pub fn merging(&self) -> bool {
        self.merging
    }
}

/// Starts a team task in the background.
fn spawn_team(app: &mut App, title: String, merging: bool, f: impl FnOnce() -> anyhow::Result<Finish> + Send + 'static) {
    if app.task.is_some() {
        app.warn(t("Another task is still running"));
        return;
    }
    app.spawn(title, move |_| f());
    app.team.busy = app.task.is_some();
    app.team.merging = merging && app.team.busy;
}

/// The oldest ready changes of others waiting to be merged.
pub fn first_waiting(app: &App) -> Option<(PathBuf, PatchHeader)> {
    app.team.incoming.ready.first().cloned()
}

fn project_dir(app: &App) -> Option<PathBuf> {
    app.doc.as_ref()?.dir.clone()
}

/// Reads the team state and the waiting changes again.
pub fn refresh(app: &mut App) {
    let dir = project_dir(app);
    if dir != app.team.dir {
        app.team.diff_overlay = None;
    }
    app.team.last_scan = Some(Instant::now());
    app.team.dir = dir.clone();
    match (&dir, &app.doc) {
        (Some(d), Some(doc)) => {
            app.team.state = TeamState::load(d);
            app.team.incoming = team::incoming_ordered(d, &doc.world.meta.map_id);
        }
        _ => {
            app.team.state = TeamState::default();
            app.team.incoming = Incoming::default();
        }
    }
}

/// Keeps the state current: after another project is opened and now and then for new changes.
fn watch(app: &mut App) {
    // A task that ended in an error leaves no one else to say so.
    if app.task.is_none() {
        app.team.busy = false;
        app.team.merging = false;
    }
    let dir = project_dir(app);
    if dir != app.team.dir || app.team.last_scan.is_none_or(|t| t.elapsed() > SCAN_EVERY) {
        refresh(app);
        app.ctx.request_repaint_after(SCAN_EVERY);
    }
    // Who works on this copy: new layers, modifiers, roads and generators are theirs.
    let me = if app.team.state.started() { author(app) } else { String::new() };
    set_me(app, me);
}

/// Sets the person working on the open project, and notes what they made.
fn set_me(app: &mut App, me: String) {
    let Some(doc) = &mut app.doc else { return };
    if doc.world.team_me != me {
        doc.world.set_team_me(me);
        doc.world.objects.revision += 1;
    }
    doc.world.note_authors();
}

/// Team work is on for the open project.
pub fn active(app: &App) -> bool {
    app.doc.as_ref().is_some_and(|d| !d.world.team_me.is_empty())
}

/// A name in the outliner, with who made it in team work.
pub fn with_author(team: bool, name: &str, author: &str) -> String {
    if team && !author.is_empty() { format!("{name}  · {author}") } else { name.to_string() }
}

/// Whether the outliner shows something made or owned by `who`.
pub fn shown(app: &App, who: &str) -> bool {
    app.team.filter.as_deref().is_none_or(|f| f == who)
}

/// The names the outliner can show the work of: this person first, then the others.
pub fn people(app: &App) -> Vec<String> {
    let Some(doc) = &app.doc else { return Vec::new() };
    let mut out = vec![doc.world.team_me.clone()];
    let others = doc.world.object_layers.iter().filter(|l| !l.deleted).map(|l| l.owner.clone())
        .chain(doc.world.authors.iter().flat_map(|a| a.values().cloned()))
        .chain(app.team.incoming.ready.iter().chain(&app.team.incoming.missing_base).map(|(_, h)| h.author.clone()))
        .chain(app.team.extra_people.iter().cloned());
    for n in others {
        if !n.is_empty() && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// A menu of the people of the team, with no one and a field for someone new. Gives the one
/// clicked: a name, or empty for no one.
pub fn person_menu(app: &mut App, ui: &mut egui::Ui, current: &str) -> Option<String> {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let people = people(app);
    let me = people.first().cloned().unwrap_or_default();
    let mut pick = None;
    for p in &people {
        let label = if *p == me { tf("Me ({0})", &[p]) } else { p.clone() };
        if ui.add(egui::Button::new(icons::with(icons::USER, &label)).selected(current == p)).clicked() {
            pick = Some(p.clone());
        }
    }
    if ui.add(egui::Button::new(t("No one")).selected(current.is_empty())).on_hover_text(t("Anyone may work on it without unlocking it.")).clicked() {
        pick = Some(String::new());
    }
    ui.separator();
    ui.horizontal(|ui| {
        let edit = ui.add(egui::TextEdit::singleline(&mut app.team.new_person).hint_text(t("Someone else...")).desired_width(130.0));
        let name = app.team.new_person.trim().to_string();
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.add_enabled(!name.is_empty(), egui::Button::new(t("Choose"))).clicked() || enter) && !name.is_empty() {
            if !app.team.extra_people.contains(&name) {
                app.team.extra_people.push(name.clone());
            }
            app.team.new_person.clear();
            pick = Some(name);
        }
    });
    if pick.is_some() {
        ui.close_menu();
    }
    pick
}

/// Makes `name` the author of the things under `keys`, so it can be undone.
pub fn set_author(app: &mut App, keys: &[u64], name: String) {
    let Some(doc) = &mut app.doc else { return };
    if keys.iter().all(|k| doc.world.author(*k) == name) {
        return;
    }
    let before = doc.world.authors.clone();
    for k in keys {
        doc.world.set_author(*k, &name);
    }
    doc.history.push(t("Author"), dz_core::edit::Change::Authors(before));
}

/// The Author submenu of a modifier, road or generator in the outliner, in team work.
pub fn author_menu(app: &mut App, ui: &mut egui::Ui, key: u64) {
    author_menu_of(app, ui, &[key]);
}

/// The same for a thing made of several parts, each with its author.
pub fn author_menu_of(app: &mut App, ui: &mut egui::Ui, keys: &[u64]) {
    if !active(app) {
        return;
    }
    let current = app.doc.as_ref().zip(keys.first()).map(|(d, k)| d.world.author(*k).to_string()).unwrap_or_default();
    let mut pick = None;
    ui.menu_button(icons::with(icons::USER, &t("Author")), |ui| pick = person_menu(app, ui, &current));
    if let Some(p) = pick {
        set_author(app, keys, p);
    }
}

/// Moves the selected objects to a layer of `person`, made when they have none; empty gives
/// them to a layer of no one.
pub fn give_selection(app: &mut App, person: String) {
    let Some(doc) = &mut app.doc else { return };
    if app.selection.is_empty() {
        app.warn(t("Select objects first"));
        return;
    }
    let count = app.selection.len();
    let layers = &doc.world.object_layers;
    let found = layers.iter().enumerate().position(|(i, l)| !l.deleted && l.owner == person && (i > 0 || person.is_empty()));
    let (layer, made) = match found {
        Some(i) => (i as u16, false),
        None => {
            let before = doc.world.object_layers.clone();
            let name = if person.is_empty() { t("Shared") } else { person.clone() };
            let n = doc.world.add_object_layer(&name);
            doc.world.object_layers[n as usize].owner = person.clone();
            doc.history.push(t("New layer"), dz_core::edit::Change::ObjectLayers(before));
            (n, true)
        }
    };
    app.layer_action(crate::app::LayerAction::MoveSelection(layer));
    if let Some(doc) = &mut app.doc {
        if made {
            doc.history.group_last(2, t("Give objects"));
        }
        let to = doc.world.object_layers[layer as usize].name.clone();
        app.info(tf("{0} objects moved to the layer {1}", &[&count.to_string(), &to]));
    }
}

/// The choice of whose work the outliner shows, in the bar over it, left of the fold button.
pub fn filter_ui(app: &mut App, ui: &mut egui::Ui) {
    if !active(app) {
        app.team.filter = None;
        return;
    }
    let people = people(app);
    let me = people[0].clone();
    let name = |n: &Option<String>| match n {
        None => t("Everyone"),
        Some(n) if *n == me => tf("Mine ({0})", &[n]),
        Some(n) => n.clone(),
    };
    // Laid out right to left, in the bar over the outliner: the list, then its icon before it.
    egui::ComboBox::from_id_salt("team_filter").width(110.0).selected_text(name(&app.team.filter)).show_ui(ui, |ui| {
        ui.selectable_value(&mut app.team.filter, None, name(&None));
        for p in &people {
            ui.selectable_value(&mut app.team.filter, Some(p.clone()), name(&Some(p.clone())));
        }
    });
    ui.label(egui::RichText::new(icons::USERS).color(crate::theme::pal().text_dim)).on_hover_text(t("Whose work the outliner shows: layers by their owner, modifiers, roads and generators by who made them."));
}

/// A copy of the world without the pixels of the satellite image, which team work leaves out.
fn lite_copy(app: &mut App) -> Option<World> {
    let doc = app.doc.as_mut()?;
    let image = doc.world.satellite.take();
    let mut copy = doc.world.clone();
    if let Some(s) = &image {
        copy.satellite = Some(dz_core::terrain::RgbImage { width: s.width, height: s.height, data: Vec::new() });
    }
    doc.world.satellite = image;
    Some(copy)
}

/// Saves the project; team work starts from what is on disk.
fn save_first(app: &mut App) -> Option<PathBuf> {
    let Some(dir) = project_dir(app) else {
        app.warn(t("Save the project first"));
        return None;
    };
    crate::mission_ui::flush(app);
    // The objects are always written: a project from before team work has no lasting
    // identities on disk yet, and they must match the ones the shared version has.
    if let Some(doc) = &mut app.doc {
        doc.dirty.objects = true;
    }
    app.save(None).then_some(dir)
}

pub fn start(app: &mut App, folder: String) {
    app.ensure_mod_layers();
    let Some(dir) = save_first(app) else { return };
    let Some(copy) = lite_copy(app) else { return };
    spawn_team(app, t("Setting up team work"), false, move || {
        team::start(&dir, &copy, &folder)?;
        Ok(Box::new(|app: &mut App| {
            refresh(app);
            app.info(t("Team work is set up. Send a full copy to the others."));
        }) as Finish)
    });
}

fn author(app: &App) -> String {
    let n = app.settings.team_name.trim();
    if n.is_empty() { std::env::var("USERNAME").unwrap_or_else(|_| "?".into()) } else { n.to_string() }
}

pub fn send(app: &mut App) {
    app.ensure_mod_layers();
    let Some(dir) = save_first(app) else { return };
    let Some(copy) = lite_copy(app) else { return };
    let (who, time) = (author(app), crate::settings::timestamp());
    spawn_team(app, t("Sending my changes"), false, move || {
        let (file, summary) = team::send(&dir, &copy, &who, &time)?;
        Ok(Box::new(move |app: &mut App| {
            refresh(app);
            let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if summary.is_empty() {
                app.info(tf("Sent {0}: no changes since the last shared version", &[&name]));
            } else {
                app.info(tf("Sent {0}: {1}", &[&name, &summary_text(&summary)]));
            }
        }) as Finish)
    });
}

fn send_full(app: &mut App) {
    let Some(dir) = save_first(app) else { return };
    let map = app.doc.as_ref().map(|d| d.world.meta.map_id.clone()).unwrap_or_default();
    let time = crate::settings::timestamp();
    spawn_team(app, t("Copying the project to the team folder"), false, move || {
        let to = team::send_full(&dir, &map, &time)?;
        Ok(Box::new(move |app: &mut App| {
            app.info(tf("Full copy written to {0}", &[&to.display().to_string()]));
        }) as Finish)
    });
}

/// Copies a full copy of a project from the team folder to this computer and opens it.
pub fn take_full(app: &mut App) {
    let start = Path::new(&app.team.state.folder).join("full");
    let mut pick = rfd::FileDialog::new().set_title(t("Choose the full copy in the team folder"));
    if start.is_dir() {
        pick = pick.set_directory(&start);
    }
    let Some(from) = pick.pick_folder() else { return };
    if !project::is_project(&from) {
        app.warn(t("This folder holds no project"));
        return;
    }
    let mut place = rfd::FileDialog::new().set_title(t("Choose where to keep your copy"));
    let projects = app.settings.projects_dir();
    if projects.is_dir() {
        place = place.set_directory(projects);
    }
    let Some(parent) = place.pick_folder() else { return };
    let to = parent.join(from.file_name().unwrap_or_default());
    app.leave_project(move |app| app.spawn(t("Copying the project"), move |_| {
        team::take_full(&from, &to)?;
        let w = project::load(&to)?;
        Ok(Box::new(move |app: &mut App| {
            app.open_world(w, Some(to));
            refresh(app);
            app.team.open = true;
            app.info(t("Your copy is ready. The team folder is the one it came from."));
        }) as Finish)
    }));
}

pub fn begin_merge(app: &mut App, file: PathBuf) {
    app.ensure_mod_layers();
    let Some(dir) = save_first(app) else { return };
    spawn_team(app, t("Reading the changes"), false, move || {
        let (prepared, merged) = team::prepare(&dir, &file)?;
        let header = prepared.header.clone();
        Ok(Box::new(move |app: &mut App| {
            app.team.merge = Some(Box::new(MergeView { mode: MergeMode::Single(prepared), header, merged, choices: HashMap::new() }));
        }) as Finish)
    });
}

/// Merges all ready incoming patches in dependency order, pausing only on patches with conflicts.
pub fn begin_merge_all(app: &mut App) {
    app.ensure_mod_layers();
    let files: Vec<PathBuf> = app.team.incoming.ready.iter().map(|(p, _)| p.clone()).collect();
    if files.is_empty() {
        return;
    }
    if files.len() == 1 {
        begin_merge(app, files[0].clone());
        return;
    }
    let Some(dir) = save_first(app) else { return };
    let time = crate::settings::timestamp();
    spawn_team(app, t("Merging the changes"), true, move || {
        let batch = MergeBatch::start(&dir, files)?;
        step_batch(dir, batch, time)
    });
}

/// Advances a merge batch until it pauses on conflicts or finishes and reloads the world.
fn step_batch(dir: PathBuf, mut batch: MergeBatch, time: String) -> anyhow::Result<Finish> {
    match batch.advance()? {
        BatchStep::Conflicts(c) => Ok(Box::new(move |app: &mut App| {
            app.team.merge = Some(Box::new(MergeView {
                mode: MergeMode::Batch { batch, index: c.index, total: c.total },
                header: c.header,
                merged: c.merged,
                choices: HashMap::new(),
            }));
        }) as Finish),
        BatchStep::Done => {
            let result = batch.commit(&time)?;
            let w = project::load(&dir)?;
            Ok(Box::new(move |app: &mut App| {
                let (camera, center, mpp) = (app.camera, app.top_center, app.top_mpp);
                app.open_world(w, Some(dir));
                (app.camera, app.top_center, app.top_mpp) = (camera, center, mpp);
                app.team.diff_overlay = None;
                refresh(app);
                let mut authors: Vec<String> = Vec::new();
                for r in &result.patches {
                    if !authors.contains(&r.header.author) {
                        authors.push(r.header.author.clone());
                    }
                }
                let mut text = if result.patches.len() == 1 {
                    tf("Merged the changes of {0}: {1}", &[&result.patches[0].header.author, &summary_text(&result.taken)])
                } else {
                    tf("Merged {0} patches ({1}): {2}", &[&result.patches.len().to_string(), &authors.join(", "), &summary_text(&result.taken)])
                };
                if result.conflicts_decided > 0 {
                    text += &format!(" · {}", tf("{0} conflicts decided", &[&result.conflicts_decided.to_string()]));
                }
                app.info(text);
                if !result.skipped.is_empty() {
                    let names: Vec<String> = result.skipped.iter().map(|n| part_name(n)).collect();
                    app.warn(tf("Not merged: {0}", &[&names.join(", ")]));
                }
                if !result.not_carried.is_empty() {
                    let names: Vec<String> = result.not_carried.iter().map(|n| part_name(n)).collect();
                    app.warn(tf("Changed but not carried over: {0}", &[&names.join(", ")]));
                }
            }) as Finish)
        }
    }
}

pub fn finish_merge(app: &mut App) {
    let Some(view) = app.team.merge.take() else { return };
    let MergeView { mode, header, choices, .. } = *view;
    let time = crate::settings::timestamp();
    match mode {
        MergeMode::Single(prepared) => {
            let Some(dir) = save_first(app) else {
                app.team.merge = Some(Box::new(MergeView { mode: MergeMode::Single(prepared), header, merged: view.merged, choices }));
                return;
            };
            let who = header.author;
            spawn_team(app, t("Merging the changes"), true, move || {
                let merged = team::finish(&dir, prepared, &choices, &time)?;
                let w = project::load(&dir)?;
                Ok(Box::new(move |app: &mut App| {
                    // The view stays where it was.
                    let (camera, center, mpp) = (app.camera, app.top_center, app.top_mpp);
                    app.open_world(w, Some(dir));
                    (app.camera, app.top_center, app.top_mpp) = (camera, center, mpp);
                    app.team.diff_overlay = None;
                    refresh(app);
                    let mut text = tf("Merged the changes of {0}: {1}", &[&who, &summary_text(&merged.taken)]);
                    if !merged.conflicts.is_empty() {
                        text += &format!(" · {}", tf("{0} conflicts decided", &[&merged.conflicts.len().to_string()]));
                    }
                    app.info(text);
                    if !merged.skipped.is_empty() {
                        let names: Vec<String> = merged.skipped.iter().map(|n| part_name(n)).collect();
                        app.warn(tf("Not merged: {0}", &[&names.join(", ")]));
                    }
                }) as Finish)
            });
        }
        MergeMode::Batch { mut batch, .. } => {
            let Some(dir) = project_dir(app) else {
                batch.cancel();
                return;
            };
            spawn_team(app, t("Merging the changes"), true, move || {
                batch.resolve(&choices)?;
                step_batch(dir, batch, time)
            });
        }
    }
}

fn part_name(name: &str) -> String {
    t(match name {
        "surfaces" => "Surface layers",
        "shapes" => "Shapes",
        "keypoints" => "Key points",
        "holes" => "Terrain holes",
        "ground_parts" => "Ground for models",
        "road_parts" => "Road catalog",
        "mask_modifiers" => "Mask modifiers",
        "modifiers" => "Terrain modifiers",
        "routes" => "Roads",
        "road_net" => "Generated roads",
        "generators" => "Generators",
        "satellite" => "Satellite image",
        "sat_modifiers" => "Satellite modifiers",
        "satellite_size" => "Satellite image of another size (send a full copy)",
        "mission" => "Mission",
        "layer_owners" => "Owners of layers",
        "authors" => "Authors",
        "map_settings" => "Map settings",
        "map_id" => "Map class name or terrain size (send a full copy)",
        other => other,
    })
}

pub fn summary_text(s: &Summary) -> String {
    let mut parts = Vec::new();
    if s.height_tiles > 0 {
        parts.push(tf("terrain in {0} places", &[&s.height_tiles.to_string()]));
    }
    if s.mask_tiles > 0 {
        parts.push(tf("surfaces in {0} places", &[&s.mask_tiles.to_string()]));
    }
    if s.satellite_tiles > 0 {
        parts.push(tf("satellite image in {0} places", &[&s.satellite_tiles.to_string()]));
    }
    if s.objects_added + s.objects_changed + s.objects_removed > 0 {
        parts.push(tf("objects: +{0} ~{1} -{2}", &[&s.objects_added.to_string(), &s.objects_changed.to_string(), &s.objects_removed.to_string()]));
    }
    for o in &s.other {
        parts.push(part_name(o));
    }
    if parts.is_empty() { t("nothing") } else { parts.join(", ") }
}

fn show_at(app: &mut App, p: [f32; 2]) {
    let Some(doc) = &app.doc else { return };
    let y = doc.world.height.sample(p[0], p[1]);
    let f = app.camera.forward();
    app.camera.pos = [p[0] - f[0] * 120.0, (y - f[1] * 120.0).max(y + 20.0), p[1] - f[2] * 120.0];
    app.top_center = p;
    app.top_mpp = app.top_mpp.min(1.0);
}

/// The Team menu of the menu bar.
pub fn menu(app: &mut App, ui: &mut egui::Ui) {
    let n = app.team.waiting();
    let title = if n > 0 { format!("{} ({n})", t("Team")) } else { t("Team") };
    ui.menu_button(title, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let ready = app.doc.is_some() && app.team.state.started();
        if ui.button(icons::with(icons::USERS, &t("Team work..."))).clicked() {
            app.team.open = true;
            refresh(app);
            ui.close_menu();
        }
        ui.separator();
        if ui.add_enabled(ready, egui::Button::new(icons::with(icons::UPLOAD_SIMPLE, &t("Send my changes")))).clicked() {
            ui.close_menu();
            send(app);
        }
        ui.add_enabled_ui(active(app) && !app.selection.is_empty(), |ui| {
            ui.menu_button(icons::with(icons::HAND_ARROW_UP, &t("Give the selected objects")), |ui| {
                if let Some(p) = person_menu(app, ui, "") {
                    give_selection(app, p);
                }
            }).response.on_hover_text(t("Moves them to a layer of the one you choose, made when they have none. Select an area of the map to give it."));
        });
        let label = if n > 1 {
            tf("Merge all changes ({0})", &[&n.to_string()])
        } else if n == 1 {
            tf("Merge changes of others ({0})", &[&n.to_string()])
        } else {
            t("Merge changes of others")
        };
        if ui.add_enabled(ready && n > 0, egui::Button::new(icons::with(icons::GIT_MERGE, &label))).clicked() {
            ui.close_menu();
            begin_merge_all(app);
        }
    });
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    watch(app);
    // While the merge writes the project, what would be done in the editor would be lost.
    if app.team.merging {
        egui::Modal::new(egui::Id::new("team_merging")).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("Merging the changes"));
            });
            ui.weak(t("Editing waits until the merge is done."));
        });
    }
    if app.team.open {
        let mut open = true;
        let title = icons::with(icons::USERS, &t("Team work"));
        crate::theme::PopupWindow::new(egui::Id::new("team_work_window"), &title)
            .default_size([480.0, 420.0])
            .min_size([380.0, 260.0])
            .vscroll(true)
            .show(ctx, &mut open, |ui| team_window(app, ui));
        app.team.open = open;
    }
    if app.team.merge.is_some() {
        merge_window(app, ctx);
    }
}

fn team_window(app: &mut App, ui: &mut egui::Ui) {
    ui.label(t("Everyone works on their own copy of the map. At the end of the day one person sends their changes, the other merges them and sends the result back."));
    ui.add_space(6.0);
    egui::Grid::new("team_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(t("Your name"));
        if ui.text_edit_singleline(&mut app.settings.team_name).lost_focus() {
            app.settings.save();
        }
        ui.end_row();
        ui.label(t("Team folder"));
        ui.horizontal(|ui| {
            let folder = if app.team.state.folder.is_empty() { t("(none)") } else { app.team.state.folder.clone() };
            ui.label(folder).on_hover_text(t("A folder that Dropbox, Google Drive, OneDrive or Syncthing keeps the same on every computer. Keep the project itself outside it."));
            if ui.button(t("Choose...")).clicked() {
                if let Some(f) = rfd::FileDialog::new().set_title(t("Choose the team folder")).pick_folder() {
                    app.team.state.folder = f.display().to_string();
                    if let Some(d) = project_dir(app).filter(|_| app.team.state.started()) {
                        if let Err(e) = app.team.state.save(&d) {
                            app.error(format!("{e:#}"));
                        }
                    }
                    refresh_keep_folder(app);
                }
            }
        });
        ui.end_row();
    });
    ui.separator();
    let Some(dir) = project_dir(app) else {
        ui.label(t("Save the project first"));
        ui.separator();
        take_full_button(app, ui);
        return;
    };
    let busy = app.task.is_some();
    if !app.team.state.started() {
        ui.label(t("This project is not shared yet. Starting remembers its current state as the version everyone starts from."));
        let folder = app.team.state.folder.clone();
        if ui.add_enabled(!folder.is_empty() && !busy, egui::Button::new(icons::with(icons::USERS, &t("Start team work")))).clicked() {
            start(app, folder);
        }
        ui.separator();
        take_full_button(app, ui);
        return;
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(!busy, egui::Button::new(icons::with(icons::UPLOAD_SIMPLE, &t("Send my changes")))).on_hover_text(t("Writes what you changed since the last shared version to the team folder.")).clicked() {
            send(app);
        }
        if ui.add_enabled(!busy, egui::Button::new(icons::with(icons::FOLDER_SIMPLE_PLUS, &t("Send a full copy")))).on_hover_text(t("Copies the whole project to the team folder, for someone who joins.")).clicked() {
            send_full(app);
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.strong(t("Changes of others"));
        if ui.small_button(icons::ARROWS_CLOCKWISE).on_hover_text(t("Look again")).clicked() {
            refresh(app);
        }
        if app.team.incoming.ready.len() > 1 {
            let label = tf("Merge all ({0})", &[&app.team.incoming.ready.len().to_string()]);
            if ui.add_enabled(!busy && app.team.merge.is_none(), egui::Button::new(icons::with(icons::GIT_MERGE, &label)))
                .on_hover_text(t("Merges all ready changes in order. Patches without conflicts are applied automatically; you are only asked where changes clash."))
                .clicked()
            {
                begin_merge_all(app);
            }
        }
    });
    if app.team.incoming.ready.is_empty() && app.team.incoming.missing_base.is_empty() {
        ui.weak(t("Nothing new in the team folder."));
    }
    if let Some(active) = app.team.diff_overlay.clone() {
        ui.horizontal(|ui| {
            ui.colored_label(crate::theme::pal().warn, tf("Map preview: {0}", &[&active.author]));
            if let Some(c) = active.center() {
                if ui.small_button(icons::with(icons::CROSSHAIR, &t("Jump to area"))).clicked() {
                    show_at(app, c);
                }
            }
            if ui.small_button(icons::with(icons::X, &t("Clear preview"))).clicked() {
                app.team.diff_overlay = None;
            }
        });
    }
    let mut merge = None;
    let mut toggle_diff_file: Option<PathBuf> = None;
    let active_file = app.team.diff_overlay.as_ref().map(|d| d.file.clone());
    for (file, h) in &app.team.incoming.ready {
        let direct = team::has_version(&dir, h.base);
        let shown = active_file.as_ref() == Some(file);
        ui.horizontal(|ui| {
            let btn = ui.add_enabled(!busy && app.team.merge.is_none() && direct, egui::Button::new(icons::with(icons::GIT_MERGE, &t("Merge"))));
            if !direct {
                btn.on_disabled_hover_text(t("Needs earlier changes on the list to be merged first. Use Merge all."));
            } else if btn.clicked() {
                merge = Some(file.clone());
            }
            let eye_tip = if shown { t("Hide changes on the map") } else { t("Show changes on the map") };
            if ui.add(egui::Button::new(if shown { icons::EYE_SLASH } else { icons::EYE }).selected(shown).small()).on_hover_text(eye_tip).clicked() {
                toggle_diff_file = Some(file.clone());
            }
            ui.vertical(|ui| {
                ui.label(format!("{} · {}", h.author, h.time.replace('_', " ")));
                ui.weak(summary_text(&h.summary));
            });
        });
    }
    if !app.team.incoming.missing_base.is_empty() {
        ui.add_space(4.0);
        ui.colored_label(ui.visuals().warn_fg_color, t("Waiting for an earlier version"))
            .on_hover_text(t("Its starting version is not here yet. Wait for the team folder to finish syncing, or ask for a full copy."));
        for (file, h) in &app.team.incoming.missing_base {
            let shown = active_file.as_ref() == Some(file);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                let eye_tip = if shown { t("Hide changes on the map") } else { t("Show changes on the map") };
                if ui.add(egui::Button::new(if shown { icons::EYE_SLASH } else { icons::EYE }).selected(shown).small()).on_hover_text(eye_tip).clicked() {
                    toggle_diff_file = Some(file.clone());
                }
                ui.vertical(|ui| {
                    ui.weak(format!("{} · {}", h.author, h.time.replace('_', " ")));
                    ui.weak(summary_text(&h.summary));
                });
            });
        }
    }
    if let Some(f) = toggle_diff_file {
        toggle_diff(app, f);
    }
    if let Some(f) = merge {
        begin_merge(app, f);
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.weak(t("Before every merge the project is copied to .team/before-merge."));
        if ui.small_button(t("Open")).clicked() {
            let p = dir.join(team::TEAM_DIR).join("before-merge");
            let _ = std::fs::create_dir_all(&p);
            app.open_folder(&p);
        }
    });
    take_full_button(app, ui);
}

/// After choosing a folder before team work starts, the choice is kept until it does.
fn refresh_keep_folder(app: &mut App) {
    let folder = app.team.state.folder.clone();
    refresh(app);
    if !app.team.state.started() {
        app.team.state.folder = folder;
    }
}

fn take_full_button(app: &mut App, ui: &mut egui::Ui) {
    if ui.add_enabled(app.task.is_none(), egui::Button::new(icons::with(icons::DOWNLOAD_SIMPLE, &t("Take a full copy...")))).on_hover_text(t("Copies a project someone sent to the team folder to your computer and opens it.")).clicked() {
        take_full(app);
    }
}

fn conflict_text(c: &team::Conflict, who: &str) -> String {
    let kind = match c.kind {
        ConflictKind::Terrain => t("Both of you changed the terrain here"),
        ConflictKind::Surface => t("Both of you painted different surfaces here"),
        ConflictKind::Satellite => t("Both of you changed the satellite image here"),
        ConflictKind::Lines => t("Both of you changed the same lines"),
        ConflictKind::Changed if matches!(c.key, ConflictKey::ModTile(..)) => t("Both of you changed this part of it"),
        ConflictKind::Changed => t("Both of you changed it differently"),
        ConflictKind::DeletedHere => tf("You deleted it, {0} changed it", &[who]),
        ConflictKind::DeletedThere => tf("{0} deleted it, you changed it", &[who]),
    };
    let what = match c.key {
        ConflictKey::Element(list, _) | ConflictKey::ModTile(list, ..) => format!("{}: {}", part_name(list), c.what),
        ConflictKey::Part(p) => part_name(p),
        ConflictKey::Mission(_) => format!("{}: {}", t("Mission"), c.what),
        ConflictKey::Setting(_) => format!("{}: {}", t("Map settings"), c.what),
        _ => c.what.rsplit('\\').next().unwrap_or_default().to_string(),
    };
    if what.trim().is_empty() || what.ends_with(": ") { kind } else { format!("{what} — {kind}") }
}

fn merge_window(app: &mut App, ctx: &egui::Context) {
    let mut open = true;
    let mut cancel = false;
    let mut go = false;
    let mut show = None;
    let mut toggle_merge_diff = false;
    let diff_active = app.team.diff_overlay.is_some();
    let busy = app.task.is_some();
    {
        let Some(view) = app.team.merge.as_mut() else { return };
        let h = view.header.clone();
        let (title, go_label) = match &view.mode {
            MergeMode::Single(_) => (tf("Merge the changes of {0}", &[&h.author]), t("Merge")),
            MergeMode::Batch { index, total, .. } => {
                let title = tf("Merge the changes of {0} ({1}/{2})", &[&h.author, &(index + 1).to_string(), &total.to_string()]);
                let label = if index + 1 < *total { t("Merge and continue") } else { t("Merge") };
                (title, label)
            }
        };
        let win_title = icons::with(icons::GIT_MERGE, &title);
        crate::theme::PopupWindow::new(egui::Id::new("team_merge_window"), &win_title)
            .default_size([540.0, 460.0])
            .min_size([400.0, 300.0])
            .vscroll(true)
            .show(ctx, &mut open, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{} · {}", h.author, h.time.replace('_', " ")));
                let lbl = if diff_active { icons::with(icons::EYE_SLASH, &t("Hide changes on the map")) } else { icons::with(icons::EYE, &t("Show changes on the map")) };
                if ui.add(egui::Button::new(lbl).selected(diff_active).small()).clicked() {
                    toggle_merge_diff = true;
                }
            });
            ui.label(tf("Brings: {0}", &[&summary_text(&h.summary)]));
            if !h.summary.not_carried.is_empty() {
                let names: Vec<String> = h.summary.not_carried.iter().map(|n| part_name(n)).collect();
                ui.colored_label(ui.visuals().warn_fg_color, tf("Changed but not carried over: {0}", &[&names.join(", ")]));
            }
            ui.separator();
            let conflicts = &view.merged.conflicts;
            if conflicts.is_empty() {
                ui.label(t("No conflicts: everything can be merged as it is."));
            } else {
                ui.label(tf("{0} places where both of you changed the same thing. Choose what stays:", &[&conflicts.len().to_string()]));
                ui.horizontal(|ui| {
                    if ui.small_button(t("All mine")).clicked() {
                        for c in conflicts { view.choices.insert(c.key, Choice::Mine); }
                    }
                    if ui.small_button(t("All theirs")).clicked() {
                        for c in conflicts { view.choices.insert(c.key, Choice::Theirs); }
                    }
                    if ui.small_button(t("As suggested")).clicked() {
                        view.choices.clear();
                    }
                });
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for c in conflicts {
                        ui.horizontal(|ui| {
                            let enabled = c.at.is_some();
                            if ui.add_enabled(enabled, egui::Button::new(icons::CROSSHAIR).small()).on_hover_text(t("Show on the map")).clicked() {
                                show = c.at;
                            }
                            ui.label(conflict_text(c, &h.author));
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            let cur = view.choices.get(&c.key).copied().unwrap_or(c.default);
                            let mut pick = cur;
                            ui.radio_value(&mut pick, Choice::Mine, t("Keep mine"));
                            ui.radio_value(&mut pick, Choice::Theirs, t("Take theirs"));
                            if c.kind == ConflictKind::Terrain {
                                ui.radio_value(&mut pick, Choice::Both, t("Add both")).on_hover_text(t("Both height changes are added together."));
                            }
                            if pick != cur {
                                view.choices.insert(c.key, pick);
                            }
                        });
                    }
                });
            }
            ui.separator();
            ui.weak(t("Your work is saved first and the project is copied to .team/before-merge. Undo starts anew after merging."));
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, egui::Button::new(icons::with(icons::GIT_MERGE, &go_label))).clicked() {
                    go = true;
                }
                if ui.button(t("Cancel")).clicked() {
                    cancel = true;
                }
            });
        });
    }
    if toggle_merge_diff {
        if app.team.diff_overlay.is_some() {
            app.team.diff_overlay = None;
        } else if let (Some(doc), Some(view)) = (&app.doc, &app.team.merge) {
            let diff = match &view.mode {
                MergeMode::Single(p) => Some(p.map_diff(&doc.world)),
                MergeMode::Batch { batch, .. } => batch.pending_diff(&doc.world),
            };
            if let Some(d) = diff {
                if d.is_empty() {
                    app.info(t("This patch has no map area changes to highlight."));
                } else {
                    let center = d.center();
                    app.team.diff_overlay = Some(d);
                    if let Some(c) = center {
                        show_at(app, c);
                    }
                }
            }
        }
    }
    if let Some(p) = show {
        show_at(app, p);
    }
    if go {
        finish_merge(app);
    } else if !open || cancel {
        if let Some(view) = app.team.merge.take() {
            if let MergeMode::Batch { batch, .. } = view.mode {
                batch.cancel();
            }
        }
    }
}

/// Toggles the map visual diff overlay for a `.dzpatch` file.
pub fn toggle_diff(app: &mut App, file: PathBuf) {
    if app.team.diff_overlay.as_ref().is_some_and(|d| d.file == file) {
        app.team.diff_overlay = None;
        return;
    }
    let Some(doc) = &app.doc else { return };
    match team::inspect_diff(&file, &doc.world) {
        Ok(diff) => {
            if diff.is_empty() {
                app.info(t("This patch has no map area changes to highlight."));
                app.team.diff_overlay = None;
            } else {
                let center = diff.center();
                app.team.diff_overlay = Some(diff);
                if let Some(c) = center {
                    show_at(app, c);
                }
            }
        }
        Err(e) => app.error(format!("{e:#}")),
    }
}

/// Draws the active Team Work patch diff overlay on the 2D or 3D viewport.
pub fn draw_diff_overlay(app: &App, painter: &egui::Painter, v: &crate::camera::View) {
    let (Some(diff), Some(doc)) = (&app.team.diff_overlay, &app.doc) else { return };
    let world = &doc.world;
    use egui::{Color32, Pos2, Rect, Stroke, Vec2};

    let draw_rects = |rects: &[[f32; 4]], fill: Color32, line: Color32| {
        for &[x0, z0, x1, z1] in rects {
            if v.ortho {
                if let (Some(a), Some(b)) = (v.project([x0, 0.0, z1]), v.project([x1, 0.0, z0])) {
                    let r = Rect::from_two_pos(a, b);
                    if r.intersects(v.rect) {
                        painter.rect(r, 0.0, fill, Stroke::new(1.2_f32, line), egui::StrokeKind::Inside);
                    }
                }
            } else {
                let corners = [[x0, z0], [x1, z0], [x1, z1], [x0, z1]];
                let pts: Vec<Option<Pos2>> = corners.iter().map(|&[x, z]| v.project([x, world.height.sample(x, z) + 0.5, z])).collect();
                for i in 0..4 {
                    if let (Some(a), Some(b)) = (pts[i], pts[(i + 1) % 4]) {
                        if v.rect.expand(400.0).contains(a) || v.rect.expand(400.0).contains(b) {
                            painter.line_segment([a, b], Stroke::new(1.8_f32, line));
                        }
                    }
                }
            }
        }
    };

    draw_rects(&diff.sat_tiles, Color32::from_rgba_unmultiplied(185, 115, 255, 34), Color32::from_rgb(190, 120, 255));
    draw_rects(&diff.mask_tiles, Color32::from_rgba_unmultiplied(60, 210, 235, 38), Color32::from_rgb(60, 210, 235));
    draw_rects(&diff.height_tiles, Color32::from_rgba_unmultiplied(255, 150, 45, 42), Color32::from_rgb(255, 155, 50));

    let draw_points = |pts: &[[f32; 2]], col: Color32, cross: bool| {
        let step = (pts.len() / 4000).max(1);
        for p in pts.iter().step_by(step) {
            let y = if v.ortho { 0.0 } else { world.height.sample(p[0], p[1]) + 1.0 };
            let Some(s) = v.project([p[0], y, p[1]]).filter(|s| v.rect.contains(*s)) else { continue };
            if cross {
                let r = 4.0_f32;
                painter.line_segment([s - Vec2::splat(r), s + Vec2::splat(r)], Stroke::new(1.6_f32, col));
                painter.line_segment([Pos2::new(s.x - r, s.y + r), Pos2::new(s.x + r, s.y - r)], Stroke::new(1.6_f32, col));
            } else {
                painter.circle_filled(s, 3.2, col);
                painter.circle_stroke(s, 3.2, Stroke::new(0.8_f32, Color32::BLACK));
            }
        }
    };

    draw_points(&diff.objects_added, Color32::from_rgb(80, 230, 110), false);
    draw_points(&diff.objects_changed, Color32::from_rgb(255, 220, 70), false);
    draw_points(&diff.objects_removed, Color32::from_rgb(240, 80, 80), true);

    for (p, label) in &diff.elements {
        let y = if v.ortho { 0.0 } else { world.height.sample(p[0], p[1]) + 1.5 };
        let Some(s) = v.project([p[0], y, p[1]]).filter(|s| v.rect.contains(*s)) else { continue };
        let d = 5.5_f32;
        let diamond = vec![Pos2::new(s.x, s.y - d), Pos2::new(s.x + d, s.y), Pos2::new(s.x, s.y + d), Pos2::new(s.x - d, s.y)];
        painter.add(egui::Shape::convex_polygon(diamond, Color32::from_rgb(255, 240, 120), Stroke::new(1.2_f32, Color32::BLACK)));
        if !v.ortho || v.mpp < 4.0 {
            painter.text(s + Vec2::new(8.0, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(11.0), Color32::WHITE);
        }
    }

    // Compact visual diff legend pill in the bottom-left corner of the viewport.
    let mut parts: Vec<(Color32, String)> = Vec::new();
    if !diff.height_tiles.is_empty() {
        parts.push((Color32::from_rgb(255, 155, 50), format!("{} ({})", t("Terrain"), diff.height_tiles.len())));
    }
    if !diff.mask_tiles.is_empty() {
        parts.push((Color32::from_rgb(60, 210, 235), format!("{} ({})", t("Surfaces"), diff.mask_tiles.len())));
    }
    if !diff.sat_tiles.is_empty() {
        parts.push((Color32::from_rgb(190, 120, 255), format!("{} ({})", t("Satellite"), diff.sat_tiles.len())));
    }
    if !diff.objects_added.is_empty() {
        parts.push((Color32::from_rgb(80, 230, 110), format!("+{}", diff.objects_added.len())));
    }
    if !diff.objects_changed.is_empty() {
        parts.push((Color32::from_rgb(255, 220, 70), format!("~{}", diff.objects_changed.len())));
    }
    if !diff.objects_removed.is_empty() {
        parts.push((Color32::from_rgb(240, 80, 80), format!("-{}", diff.objects_removed.len())));
    }
    let font = egui::FontId::proportional(11.5);
    let title = tf("Diff: {0}", &[&diff.author]);
    let title_g = painter.layout_no_wrap(title, font.clone(), Color32::WHITE);
    let mut total_w = 14.0 + title_g.size().x;
    let mut galleys = Vec::with_capacity(parts.len());
    for (col, text) in parts {
        let g = painter.layout_no_wrap(text, font.clone(), Color32::from_gray(230));
        total_w += 18.0 + g.size().x;
        galleys.push((col, g));
    }
    // Compact visual diff legend pill centered below the viewport top bar (clear of minimap and compass).
    let pill_x = (v.rect.center().x - total_w * 0.5).max(v.rect.left() + 10.0);
    let pill = Rect::from_min_size(Pos2::new(pill_x, v.rect.top() + 38.0), Vec2::new(total_w, 24.0));
    painter.rect(pill, 4.0, Color32::from_rgba_unmultiplied(18, 20, 24, 215), Stroke::new(1.0_f32, Color32::from_gray(75)), egui::StrokeKind::Inside);
    let mut x = pill.left() + 8.0;
    let cy = pill.center().y;
    painter.galley(Pos2::new(x, cy - title_g.size().y * 0.5), title_g.clone(), Color32::WHITE);
    x += title_g.size().x + 10.0;
    for (col, g) in galleys {
        painter.circle_filled(Pos2::new(x + 3.0, cy), 3.8, col);
        x += 10.0;
        let w = g.size().x;
        painter.galley(Pos2::new(x, cy - g.size().y * 0.5), g, Color32::WHITE);
        x += w + 8.0;
    }
}
