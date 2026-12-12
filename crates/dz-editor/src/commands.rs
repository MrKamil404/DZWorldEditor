//! The list of all commands (F1): a field to type in and everything that fits it. It holds what
//! the keyboard and the menus do, recent projects, places of the map (as Go to) and the models
//! on the map, which it selects. A command with a key runs through the same code as its key.
use crate::app::{App, Dialog, Pick};
use crate::exporting::{self, Part};
use crate::i18n::t;
use crate::icons;
use crate::keys::Action;
use crate::theme;
use dz_core::find::TextFilter;
use eframe::egui::{self, Key, Modifiers};
use std::path::PathBuf;

/// A command of the menus that has no key.
pub struct Command {
    pub group: &'static str,
    pub name: &'static str,
    icon: &'static str,
    can: fn(&App) -> bool,
    pub run: fn(&mut App),
}

const fn command(group: &'static str, icon: &'static str, name: &'static str, can: fn(&App) -> bool, run: fn(&mut App)) -> Command {
    Command { group, name, icon, can, run }
}

fn always(_: &App) -> bool { true }
fn project(app: &App) -> bool { app.doc.is_some() }
fn idle(app: &App) -> bool { app.doc.is_some() && app.task.is_none() }
fn selected(app: &App) -> bool { !app.selection.is_empty() && app.whole.is_none() }

/// What a project can import into itself; the Import menu shows the same list.
pub const IMPORTS: &[Command] = &[
    command("Import", icons::DOWNLOAD_SIMPLE, "Heightmap (ASC)...", project, |a| a.import_heightmap()),
    command("Import", icons::DOWNLOAD_SIMPLE, "Satellite image...", project, |a| a.import_satellite()),
    command("Import", icons::DOWNLOAD_SIMPLE, "Mask image...", project, |a| a.import_mask()),
    command("Import", icons::DOWNLOAD_SIMPLE, "layers.cfg...", project, |a| a.import_layers_cfg()),
    command("Import", icons::DOWNLOAD_SIMPLE, "Terrain Builder layers (TV4L)...", project, |a| a.import_tv4l()),
    command("Import", icons::DOWNLOAD_SIMPLE, "Terrain Builder objects (TXT)...", project, |a| a.import_objects_txt()),
    command("Import", icons::DOWNLOAD_SIMPLE, "DayZ Editor / Object Spawner (.dze, .json)...", project, |a| a.import_dayz_objects()),
    command("Import", icons::DOWNLOAD_SIMPLE, "DayZ objects of a mission folder...", project, |a| a.import_dayz_mission_folder()),
    command("Import", icons::DOWNLOAD_SIMPLE, "DayZ objects of the project's mission", |a| a.doc.as_ref().is_some_and(|d| d.world.mission.is_some()), |a| a.import_project_mission_objects()),
    command("Import", icons::DOWNLOAD_SIMPLE, "DayZForests project...", project, |a| a.import_forest()),
    command("Import", icons::DOWNLOAD_SIMPLE, "Road Studio project...", project, |a| a.import_road_project()),
    command("Import", icons::DOWNLOAD_SIMPLE, "Roads from TV4P...", project, |a| a.import_tv4p()),
    command("Import", icons::DOWNLOAD_SIMPLE, "Shapes (SHP, TV4S)...", project, |a| a.import_shapes()),
];

/// The other commands of the menus and panels.
pub const MENUS: &[Command] = &[
    command("File", icons::GLOBE_HEMISPHERE_EAST, "New project from a real place...", always, |a| a.dialog = crate::panels::real_place_dialog()),
    command("File", icons::SLIDERS_HORIZONTAL, "Project settings...", project, |a| a.dialog = Dialog::ProjectSettings),
    command("File", icons::FILE_CODE, "Map config...", project, |a| a.dialog = Dialog::MapConfig),
    command("File", icons::FOLDER_OPEN, "Open project folder", |a| a.doc.as_ref().is_some_and(|d| d.dir.is_some()), |a| a.open_project_folder()),
    command("Import", icons::DOWNLOAD_SIMPLE, "Terrain Builder or built map folder...", always, |a| a.import_folder()),
    command("Import", icons::DOWNLOAD_SIMPLE, "WRP world...", always, |a| a.import_wrp()),
    command("Export", icons::EXPORT, "All files...", project, |a| exporting::open(a, None)),
    command("Export", icons::EXPORT, "Heightmap (ASC)...", project, |a| exporting::open(a, Some(Part::Heightmap))),
    command("Export", icons::EXPORT, "Satellite image...", |a| a.doc.as_ref().is_some_and(|d| d.world.satellite.is_some()), |a| exporting::open(a, Some(Part::Satellite))),
    command("Export", icons::EXPORT, "Mask image...", project, |a| exporting::open(a, Some(Part::Mask))),
    command("Export", icons::EXPORT, "layers.cfg...", project, |a| exporting::open(a, Some(Part::Layers))),
    command("Export", icons::EXPORT, "Terrain Builder objects (TXT)...", project, |a| exporting::open(a, Some(Part::Objects))),
    command("Export", icons::EXPORT, "DayZ Editor / Object Spawner (.dze, .json)...", project, |a| exporting::open(a, Some(Part::DayzObjects))),
    command("Export", icons::EXPORT, "2D player map (PNG)...", project, |a| exporting::open(a, Some(Part::Map2d))),
    command("Export", icons::EXPORT, "Shapes (SHP)...", |a| a.doc.as_ref().is_some_and(|d| d.world.shape_layers.iter().any(|l| !l.shapes.is_empty())), |a| exporting::open(a, Some(Part::Shapes))),
    command("Export", icons::EXPORT, "Server mission...", |a| a.doc.as_ref().is_some_and(|d| d.world.mission.is_some()), |a| exporting::open(a, Some(Part::Mission))),
    command("Build", icons::EXPORT, "Export files for the PBO", idle, |a| a.export_map(false)),
    command("Build", icons::EXPORT, "Export with Terrain Builder sources", idle, |a| a.export_map(true)),
    command("Build", icons::LIST_CHECKS, "Check the map", idle, |a| crate::map_check::run(a, None)),
    command("Build", icons::PERSON_SIMPLE_WALK, "Generate navmesh...", idle, |a| a.generate_navmesh()),
    command("Selection", icons::ARROW_LINE_DOWN, "Align to the ground", selected, |a| a.align_selection_to_ground()),
    command("Selection", icons::ARROWS_IN, "Reset scale", selected, |a| a.reset_selection_scale()),
    command("Selection", icons::PACKAGE, "Create prefab", selected, |a| { a.create_prefab(); }),
    command("Selection", icons::SHUFFLE, "Randomize", selected, crate::find_ui::randomize_selection),
    command("View", icons::RULER, "Measure", project, |a| a.measure = crate::app::Measure { active: !a.measure.active, points: Vec::new() }),
    command("View", icons::CORNERS_OUT, "Full screen", project, |a| {
        let (ctx, on) = (a.ctx.clone(), !a.fullscreen);
        crate::panels::set_fullscreen(a, &ctx, on)
    }),
    command("View", icons::ARROW_SQUARE_OUT, "View in a separate window", project, |a| a.detached = !a.detached),
    command("View", icons::LAYOUT, "Default layout", always, crate::layout::reset),
    command("View", icons::GRID_FOUR, "Land grid", project, |a| a.show_land_grid = !a.show_land_grid),
    command("View", icons::GRID_FOUR, "Texture tiles", project, |a| a.show_tile_grid = !a.show_tile_grid),
    command("View", icons::WAVES, "Contour lines", project, |a| a.show_contours = !a.show_contours),
    command("View", icons::MAP_TRIFOLD, "Minimap", project, |a| {
        a.settings.minimap = !a.settings.minimap;
        a.settings.save()
    }),
    command("View", icons::SUN, "Shadows", project, |a| a.show_shadows = !a.show_shadows),
    command("View", icons::DROP, "Water", project, |a| a.show_water = !a.show_water),
    command("Help", icons::INFO, "About", always, |a| a.dialog = Dialog::About),
];

/// Whether the list offers an action, and whether it would do something now. Those that need the
/// pointer over the map or are held down are left to their keys.
fn offered(app: &App, a: Action) -> Option<bool> {
    use crate::app::Mode;
    use Action::*;
    let selection = !app.selection.is_empty();
    Some(match a {
        Commands | PasteHere | PasteLast | BrushSmaller | BrushBigger | BrushWeaker | BrushStronger | RoadPieceAdd | RoadPiecePrev | RoadPieceNext | RoadPieceSide => return None,
        CameraForward | CameraBack | CameraLeft | CameraRight | CameraUp | CameraDown => return None,
        ModeMission if !app.mode_enabled(Mode::Mission) => return None,
        NewProject | Open | Settings | Shortcuts | SearchAssets | ToggleHints => true,
        Build | Play => idle(app),
        Undo => app.doc.as_ref().is_some_and(|d| d.history.undo_label().is_some()),
        Redo => app.doc.as_ref().is_some_and(|d| d.history.redo_label().is_some()),
        Deselect => selection && app.mode == Mode::Select,
        Delete => selection && !matches!(app.mode, Mode::Shapes | Mode::KeyPoints | Mode::Mission),
        CopyAhead | CopyBehind | JoinNeighbour | DropOnSurface => selection && matches!(app.mode, Mode::Select | Mode::Place),
        Duplicate | HideSelected | Underground => selection,
        IsolateSelection => selection || !app.hidden_objects.is_empty(),
        ShowHidden => !app.hidden_objects.is_empty(),
        _ => app.doc.is_some(),
    })
}

#[derive(Default)]
pub struct Palette {
    open: bool,
    text: String,
    /// The field takes the keyboard when the window opens.
    focus: bool,
    /// The row that Enter runs.
    row: usize,
    /// Models on the map with their numbers, for this revision of the objects.
    models: (u64, Vec<(u32, usize)>),
}

#[derive(Clone)]
enum Run {
    Key(Action),
    Menu(fn(&mut App)),
    Project(PathBuf),
    Place(dz_core::goto::Spot),
    Model(u32),
    Find,
}

struct Entry {
    icon: &'static str,
    group: String,
    name: String,
    right: String,
    can: bool,
    /// What it is remembered by among the recent commands.
    id: String,
    run: Run,
}

impl Entry {
    fn new(icon: &'static str, group: String, name: String, run: Run) -> Self {
        Self { icon, group, name, right: String::new(), can: true, id: String::new(), run }
    }
}

pub fn open(app: &mut App, text: &str) {
    app.palette = Palette { open: true, focus: true, text: text.into(), ..Default::default() };
}

/// How well a command fits the words typed: 0 best, `None` not at all. `all` is everything the
/// words may be in.
fn rank(words: &[String], name: &str, all: &str) -> Option<u8> {
    let (name, all) = (name.to_lowercase(), all.to_lowercase());
    if !words.iter().all(|w| all.contains(w)) {
        return None;
    }
    let Some(first) = words.first() else { return Some(0) };
    let starts_a_word = || name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(first));
    Some(if name.starts_with(&words.join(" ")) { 0 } else if starts_a_word() { 1 } else { 2 })
}

/// What fits the text, best first.
fn entries(app: &mut App) -> Vec<Entry> {
    let text = app.palette.text.trim().to_string();
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(str::to_string).collect();
    let recent = &app.settings.recent_commands;
    let mut list: Vec<(u8, usize, Entry)> = Vec::new();
    let mut add = |group: &str, name: &str, icon: &'static str, right: String, can: bool, run: Run| {
        let (g, n) = (t(group), t(name));
        // The English name counts too, so a command of the guide is found in any language.
        let Some(r) = rank(&words, &n, &format!("{g} {n} {group} {name}")) else { return };
        let id = format!("{group}: {name}");
        let used = recent.iter().position(|c| *c == id);
        // The clock shows why these are on top before anything is typed.
        let icon = if used.is_some() && words.is_empty() { icons::CLOCK_COUNTER_CLOCKWISE } else { icon };
        // What cannot run now comes last.
        let r = if can { r } else { r + 10 };
        list.push((r, used.unwrap_or(usize::MAX), Entry { right, can, id, ..Entry::new(icon, g, n, run) }));
    };
    for a in Action::ALL {
        if let Some(can) = offered(app, a) {
            add(a.group(), a.name(), crate::keys::group_icon(a.group()), app.settings.keys.text(a), can, Run::Key(a));
        }
    }
    for c in MENUS.iter().chain(IMPORTS) {
        add(c.group, c.name, c.icon, String::new(), (c.can)(app), Run::Menu(c.run));
    }
    list.sort_by_key(|(rank, used, _)| (*rank, *used));
    let mut out: Vec<Entry> = list.into_iter().map(|(_, _, e)| e).collect();
    if text.is_empty() {
        return out;
    }
    for dir in &app.settings.recent {
        let shown = dir.display().to_string();
        if words.iter().all(|w| shown.to_lowercase().contains(w)) {
            out.push(Entry::new(icons::FOLDER_OPEN, t("Open project"), shown, Run::Project(dir.clone())));
        }
    }
    let Some(d) = &app.doc else { return out };
    for f in dz_core::goto::find(&d.world, &text) {
        out.push(Entry::new(icons::CROSSHAIR, t("Go to"), crate::goto::describe(&f), Run::Place(f.spot)));
    }
    out.push(Entry::new(icons::BINOCULARS, t("Find objects"), text.clone(), Run::Find));
    // Shorter texts would fit nearly every model.
    if text.chars().count() >= 3 {
        let objects = &d.world.objects;
        if app.palette.models.0 != objects.revision || app.palette.models.1.is_empty() {
            app.palette.models = (objects.revision, objects.histogram());
        }
        let filter = TextFilter::new(&text);
        for (m, n) in app.palette.models.1.iter().filter(|(m, _)| filter.fits(&objects.models[*m as usize].path)).take(6) {
            let path = &objects.models[*m as usize].path;
            let name = path.rsplit('\\').next().unwrap_or(path).trim_end_matches(".p3d").to_string();
            out.push(Entry { right: n.to_string(), ..Entry::new(icons::CUBE, t("Select objects"), name, Run::Model(*m)) });
        }
    }
    out
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.palette.open {
        return;
    }
    // Read before the field sees them, which would move its cursor or give up the keyboard.
    let press = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let (up, down, enter, esc) = (press(Key::ArrowUp), press(Key::ArrowDown), press(Key::Enter), press(Key::Escape));
    if esc || app.settings.keys.pressed(ctx, Action::Commands) {
        app.palette.open = false;
        return;
    }
    let opened = app.palette.focus;
    let list = entries(app);
    let last = list.len().saturating_sub(1);
    let mut row = app.palette.row.min(last);
    if down { row = if row == last { 0 } else { row + 1 }; }
    if up { row = if row == 0 { last } else { row - 1 }; }
    let mut run = enter.then_some(row);
    let width = (ctx.screen_rect().width() - 40.0).clamp(260.0, 600.0);
    let shown = egui::Window::new("commands").id(egui::Id::new("commands")).title_bar(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 60.0]).show(ctx, |ui| {
        ui.set_width(width);
        let hint = if app.doc.is_some() { t("Command, place or model on the map") } else { t("Command") };
        let field = theme::search_field(ui, &mut app.palette.text, &hint, width);
        if std::mem::take(&mut app.palette.focus) {
            field.request_focus();
        }
        if field.changed() {
            row = 0;
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, e) in list.iter().enumerate() {
                let mut name = egui::text::LayoutJob::default();
                let font = egui::TextStyle::Body.resolve(ui.style());
                let part = |color| egui::TextFormat { font_id: font.clone(), color, ..Default::default() };
                name.append(&format!("{}: ", e.group), 0.0, part(theme::pal().text_dim));
                name.append(&e.name, 0.0, part(if e.can { egui::Color32::PLACEHOLDER } else { theme::pal().text_dim }));
                let r = ui.add_enabled_ui(e.can, |ui| theme::list_row(ui, i == row, e.icon, theme::pal().text, name, &e.right)).inner;
                if i == row && (up || down) {
                    r.scroll_to_me(None);
                }
                if r.clicked() {
                    run = Some(i);
                }
            }
            if list.is_empty() {
                ui.weak(t("Nothing found"));
            }
        });
    });
    app.palette.row = row;
    // The click that opened the list from a menu is not a click beside it.
    if !opened && shown.is_some_and(|w| w.response.clicked_elsewhere()) {
        app.palette.open = false;
    }
    if let Some(e) = run.and_then(|i| list.into_iter().nth(i)).filter(|e| e.can) {
        start(app, e);
    }
}

fn start(app: &mut App, e: Entry) {
    app.palette.open = false;
    if !e.id.is_empty() {
        let recent = &mut app.settings.recent_commands;
        recent.retain(|c| *c != e.id);
        recent.insert(0, e.id);
        recent.truncate(8);
        app.settings.save();
    }
    match e.run {
        // Run where the keys are read, in the next frame.
        Run::Key(a) => {
            app.asked_action = Some(a);
            app.ctx.request_repaint();
        }
        Run::Menu(f) => f(app),
        Run::Project(dir) => app.open_project(dir),
        Run::Place(spot) => crate::goto::fly_to(app, spot),
        Run::Model(m) => app.select_model(m, Pick::Replace),
        Run::Find => {
            let text = app.palette.text.trim().to_string();
            crate::find_ui::open(app, Some(text));
        }
    }
}

/// Runs the first command that fits the text, for automatic checks.
pub fn run_first(app: &mut App, text: &str) {
    open(app, text);
    if let Some(e) = entries(app).into_iter().find(|e| e.can) {
        eprintln!("COMMAND {}: {}", e.group, e.name);
        start(app, e);
    }
}

/// Every name the list shows, for the check of the translations.
#[cfg(test)]
pub fn names() -> impl Iterator<Item = &'static str> {
    MENUS.iter().chain(IMPORTS).flat_map(|c| [c.group, c.name]).chain(Action::ALL.into_iter().flat_map(|a| [a.group(), a.name()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_of_a_name_comes_first() {
        let words = |s: &str| s.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        assert_eq!(rank(&words("save"), "Save as", "General Save as"), Some(0));
        assert_eq!(rank(&words("as"), "Save as", "General Save as"), Some(1));
        assert_eq!(rank(&words("general"), "Save as", "General Save as"), Some(2));
        assert_eq!(rank(&words("save all"), "Save as", "General Save as"), None);
        assert_eq!(rank(&[], "Save as", "General Save as"), Some(0));
    }

    #[test]
    fn no_command_is_listed_twice() {
        let mut seen = std::collections::HashSet::new();
        for c in MENUS.iter().chain(IMPORTS) {
            assert!(seen.insert((c.group, c.name)), "{}: {}", c.group, c.name);
        }
    }
}
