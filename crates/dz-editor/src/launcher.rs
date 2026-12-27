//! The start window: the projects on this computer with pictures of their maps, ways to make a new
//! one, what is new in this version and whether the tools of the game are found. It takes the place
//! of the whole editor while no project is open, in a smaller window that fills the screen once one is.
use crate::app::{App, Finish};
use crate::i18n::{t, tf};
use crate::settings::{data_dir, folder_key, local_time, ProjectOrder};
use crate::{icons, theme};
use dz_core::project;
use dz_core::projects::{self, Card, VIEW_FILE};
use dz_core::Job;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

/// Size of the start window, and the least it can be made, at the interface scale of 1.
pub const SIZE: [f32; 2] = [1120.0, 720.0];
pub const MIN_SIZE: [f32; 2] = [760.0, 480.0];
/// Size of the editor's window when it does not fill the screen, and the least it can be made.
pub const EDITOR_SIZE: [f32; 2] = [1600.0, 950.0];
pub const EDITOR_MIN_SIZE: [f32; 2] = [1000.0, 600.0];

/// Side of the pictures of projects, in pixels.
const PICTURE: usize = 384;
/// Bump when the pictures are drawn in another way, so that the kept ones are made again.
const PICTURE_VERSION: u64 = 1;
/// Projects shown as recent at most; the others follow with the rest.
const RECENT: usize = 8;
const GAP: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Projects,
    New,
    News,
}

/// Why a project of the list cannot be opened.
#[derive(Clone, Debug)]
enum Trouble {
    /// Its drive is not there, such as a work drive that is not mounted.
    NoDrive(String),
    Gone,
    Broken(String),
}

#[derive(Clone, Debug)]
struct Entry {
    dir: PathBuf,
    /// The folder as [`folder_key`] writes it.
    key: String,
    card: Result<Card, Trouble>,
}

impl Entry {
    fn read(dir: PathBuf) -> Entry {
        let card = if project::is_project(&dir) {
            Card::read(&dir).map_err(|e| Trouble::Broken(format!("{e:#}")))
        } else {
            let drive = dir.components().next().map(|c| PathBuf::from(c.as_os_str()).join("\\"));
            match drive {
                Some(d) if !d.exists() => Err(Trouble::NoDrive(d.display().to_string().trim_end_matches('\\').to_string())),
                _ => Err(Trouble::Gone),
            }
        };
        Entry { key: folder_key(&dir), dir, card }
    }
    fn name(&self) -> String {
        match &self.card {
            Ok(c) if !c.name.trim().is_empty() => c.name.clone(),
            _ => self.dir.file_name().unwrap_or(self.dir.as_os_str()).to_string_lossy().into_owned(),
        }
    }
    fn fits(&self, search: &str) -> bool {
        let text = format!("{} {}", self.name(), self.key).to_lowercase();
        search.to_lowercase().split_whitespace().all(|w| text.contains(w))
    }
}

/// Reads the projects: the ones named first, in their order, and those found in the folders after
/// them. One project reached by two ways (`P:\Map` and the folder mounted there) comes once.
fn read_projects(named: Vec<PathBuf>, folders: Vec<PathBuf>, job: &Job, mut send: impl FnMut(Vec<Entry>, bool)) {
    let mut seen = std::collections::HashSet::new();
    let mut fresh = |d: &PathBuf| seen.insert(d.canonicalize().map_or_else(|_| folder_key(d), |p| folder_key(&p)));
    let mut out: Vec<Entry> = named.into_iter().filter(|d| fresh(d)).map(Entry::read).collect();
    send(out.clone(), false);
    for folder in folders {
        let found = projects::find_in(&folder, job);
        out.extend(found.into_iter().filter(|d| fresh(d)).map(Entry::read));
    }
    if !job.cancelled() {
        send(out, true);
    }
}

/// The pictures of a project: its map from above and its last 3D view.
#[derive(Default)]
struct Picture {
    map: Option<TextureHandle>,
    view: Option<TextureHandle>,
    /// What the files looked like when the pictures were made.
    stamps: (u64, u64),
    asked: bool,
    /// There is nothing to draw a map from.
    none: bool,
}

struct Wanted {
    key: String,
    dir: PathBuf,
    stamps: (u64, u64),
}
struct Made {
    key: String,
    stamps: (u64, u64),
    /// `None` when it did not change.
    map: Option<Option<egui::ColorImage>>,
    view: Option<Option<egui::ColorImage>>,
}

/// The copies of a project, listed in a window of their own.
struct Backups {
    dir: PathBuf,
    name: String,
    list: Vec<PathBuf>,
}

pub struct Launcher {
    pub page: Page,
    pub window: Window,
    /// The project used last is being opened at the start of the editor.
    pub opening_last: bool,
    search: String,
    entries: Vec<Entry>,
    scan: Option<(Receiver<(Vec<Entry>, bool)>, Job)>,
    /// All folders were looked through since the start.
    complete: bool,
    /// The folders the list was read from.
    folders: Vec<PathBuf>,
    looked: Option<Instant>,
    focused: bool,
    pictures: HashMap<String, Picture>,
    worker: Option<(Sender<Wanted>, Receiver<Made>)>,
    backups: Option<Backups>,
    /// The folder of the project being opened.
    opening: Option<String>,
}

impl Default for Launcher {
    fn default() -> Self {
        Self { page: Page::Projects, window: Window::default(), opening_last: false, search: String::new(), entries: Vec::new(), scan: None, complete: false, folders: Vec::new(), looked: None, focused: true, pictures: HashMap::new(), worker: None, backups: None, opening: None }
    }
}

impl Launcher {
    /// Reads the list of projects again, and the pictures of those that changed.
    pub fn refresh(&mut self) {
        self.looked = None;
    }

    /// The editor starts with the project used last: the window is large from the first frame.
    pub fn open_last(&mut self) {
        self.opening_last = true;
        self.window.editor = true;
    }

    /// The pictures kept in memory are let go of once a project is open.
    pub fn put_away(&mut self) {
        if let Some((_, job)) = self.scan.take() {
            job.cancel();
        }
        self.worker = None;
        self.pictures.clear();
        self.backups = None;
        self.opening = None;
        self.opening_last = false;
        self.search.clear();
        self.looked = None;
    }
}

// ---- the window

/// The window is small while the start window shows and fills the screen with a project open.
pub struct Window {
    /// The window is left as it is otherwise, in scripted runs.
    pub follows: bool,
    editor: bool,
    /// Frames left to wait for Windows to end filling the screen, and where the middle of the
    /// window goes then.
    shrink: Option<(u8, Option<egui::Pos2>)>,
}

impl Default for Window {
    fn default() -> Self {
        Self { follows: true, editor: false, shrink: None }
    }
}

/// Makes the window as large as what it shows needs.
pub fn keep_window(app: &mut App, ctx: &egui::Context) {
    use egui::ViewportCommand as C;
    let editor = app.doc.is_some() || app.launcher.opening_last;
    let w = &mut app.launcher.window;
    if !w.follows {
        return;
    }
    let (outer, monitor, maximized) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().monitor_size, i.viewport().maximized.unwrap_or(false)));
    // Never larger than the screen has room for.
    let fit = |s: Vec2| monitor.map_or(s, |m| s.min(m * 0.92));
    // The start window grows with the scale of the interface; the editor takes what there is.
    let as_is = |s: [f32; 2]| fit(Vec2::from(s) / ctx.zoom_factor());
    if editor != w.editor {
        w.editor = editor;
        if editor {
            w.shrink = None;
            // The size it takes when the user makes it smaller again.
            let size = as_is(EDITOR_SIZE);
            ctx.send_viewport_cmd(C::MinInnerSize(as_is(EDITOR_MIN_SIZE)));
            if !maximized {
                ctx.send_viewport_cmd(C::InnerSize(size));
                if let Some(o) = outer {
                    ctx.send_viewport_cmd(C::OuterPosition(o.center() - size / 2.0));
                }
            }
            ctx.send_viewport_cmd(C::Maximized(true));
        } else {
            // It stays on the screen it is on: the middle does not move.
            ctx.send_viewport_cmd(C::Maximized(false));
            w.shrink = Some((20, outer.map(|o| o.center())));
        }
    }
    if let Some((left, middle)) = w.shrink {
        if maximized && left > 0 {
            w.shrink = Some((left - 1, middle));
        } else {
            w.shrink = None;
            let size = fit(SIZE.into());
            ctx.send_viewport_cmd(C::MinInnerSize(fit(MIN_SIZE.into())));
            ctx.send_viewport_cmd(C::InnerSize(size));
            if let Some(m) = middle {
                ctx.send_viewport_cmd(C::OuterPosition(m - size / 2.0));
            }
        }
        ctx.request_repaint();
    }
}

// ---- the list and its pictures

/// Keeps the list up to date: at the start, when the user comes back to the window and when the
/// folders or the work drive change.
fn keep_list(app: &mut App, ctx: &egui::Context) {
    let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
    let folders = app.settings.all_project_dirs();
    let l = &mut app.launcher;
    if focused && !l.focused && l.looked.is_some_and(|at| at.elapsed() > Duration::from_secs(3)) {
        l.refresh();
    }
    l.focused = focused;
    if folders != l.folders {
        l.refresh();
    }
    if l.looked.is_none() {
        if let Some((_, job)) = l.scan.take() {
            job.cancel();
        }
        (l.looked, l.folders) = (Some(Instant::now()), folders.clone());
        for p in l.pictures.values_mut() {
            p.asked = false;
        }
        let named: Vec<PathBuf> = app.settings.pinned_projects.iter().chain(&app.settings.recent).cloned().collect();
        let (job, (tx, rx), ctx) = (Job::default(), channel(), ctx.clone());
        l.scan = Some((rx, job.clone()));
        std::thread::spawn(move || {
            read_projects(named, folders, &job, |list, all| {
                let _ = tx.send((list, all));
                ctx.request_repaint();
            });
        });
    }
    let mut done = false;
    if let Some((rx, _)) = &l.scan {
        while let Ok((list, all)) = rx.try_recv() {
            // The first part is shown only until there is a whole list, which it would cut short.
            if all || !l.complete {
                l.entries = list;
            }
            l.complete |= all;
            done |= all;
        }
    }
    if done {
        l.scan = None;
    }
    if let Some((_, rx)) = &l.worker {
        while let Ok(made) = rx.try_recv() {
            let p = l.pictures.entry(made.key.clone()).or_default();
            p.stamps = made.stamps;
            let load = |name: &str, image: Option<egui::ColorImage>| image.map(|i| ctx.load_texture(format!("{name} {}", made.key), i, egui::TextureOptions::LINEAR));
            if let Some(map) = made.map {
                p.none = map.is_none();
                p.map = load("project map", map);
            }
            if let Some(view) = made.view {
                p.view = load("project view", view);
            }
        }
    }
}

/// Asks for the pictures of a project that shows, once after each reading of the list.
fn ask_picture(l: &mut Launcher, ctx: &egui::Context, e: &Entry) {
    if e.card.is_err() {
        return;
    }
    let p = l.pictures.entry(e.key.clone()).or_default();
    if std::mem::replace(&mut p.asked, true) {
        return;
    }
    let (to, _) = l.worker.get_or_insert_with(|| picture_worker(ctx.clone()));
    let _ = to.send(Wanted { key: e.key.clone(), dir: e.dir.clone(), stamps: p.stamps });
}

/// One thread that makes the pictures, one after another, until nothing asks for them any more.
fn picture_worker(ctx: egui::Context) -> (Sender<Wanted>, Receiver<Made>) {
    let (to, wanted) = channel::<Wanted>();
    let (made, from) = channel();
    std::thread::spawn(move || {
        let kept = data_dir().join("projects");
        // Threads of its own: those shared by the program are busy with the models of the work
        // drive for the first seconds, and the pictures would wait for them.
        let pool = rayon::ThreadPoolBuilder::new().num_threads(3).build().ok();
        for w in wanted {
            let stamps = (map_stamp(&w.dir), stamp(1, &[w.dir.join(VIEW_FILE)]));
            let map = (stamps.0 != w.stamps.0).then(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let make = || map_picture(&kept, &w.dir, stamps.0);
                pool.as_ref().map_or_else(make, |p| p.install(make))
            })).ok().flatten());
            let view = (stamps.1 != w.stamps.1).then(|| view_picture(&w.dir));
            if made.send(Made { key: w.key, stamps, map, view }).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
    (to, from)
}

/// A number that changes with the length or the time of any of the files; never 0.
fn stamp(seed: u64, files: &[PathBuf]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut mix = |v: u64| h = (h ^ v).wrapping_mul(0x100000001b3);
    mix(seed);
    for f in files {
        let m = f.metadata().ok();
        mix(m.as_ref().map_or(1, |m| m.len()));
        mix(m.and_then(|m| m.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(1, |d| d.as_nanos() as u64));
    }
    h | 1
}

fn map_stamp(dir: &Path) -> u64 {
    stamp(PICTURE_VERSION, &[project::PROJECT_FILE, "height.f32", "mask.u8", "satellite.rgb"].map(|f| dir.join(f)))
}

/// The picture of the map kept from before, or a new one, kept for the next time.
fn map_picture(kept: &Path, dir: &Path, stamp: u64) -> Option<egui::ColorImage> {
    let of_project = format!("{:016x}_", folder_key(dir).bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)));
    let file = kept.join(format!("{of_project}{stamp:016x}.png"));
    let color = |img: &image::RgbImage| egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw());
    if let Ok(img) = image::open(&file) {
        return Some(color(&img.to_rgb8()));
    }
    let made = projects::map_picture(dir, PICTURE).ok()?;
    let img = image::RgbImage::from_raw(made.width as u32, made.height as u32, made.data)?;
    // The one of an earlier state of the project is not needed any more.
    for e in std::fs::read_dir(kept).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&of_project) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let _ = std::fs::create_dir_all(kept);
    let _ = img.save(&file);
    Some(color(&img))
}

/// The middle of the last 3D view, as a square like the map.
fn view_picture(dir: &Path) -> Option<egui::ColorImage> {
    let img = image::open(dir.join(VIEW_FILE)).ok()?;
    let side = img.width().min(img.height());
    let img = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let img = img.resize_exact(PICTURE as u32, PICTURE as u32, image::imageops::FilterType::Triangle).to_rgb8();
    Some(egui::ColorImage::from_rgb([PICTURE, PICTURE], img.as_raw()))
}

// ---- drawing

/// The whole start window.
pub fn show(app: &mut App, ctx: &egui::Context) {
    if app.task.is_none() {
        app.launcher.opening = None;
        app.launcher.opening_last = false;
    }
    crate::viewport::start_shortcuts(app, ctx);
    crate::panels::start_title_bar(app, ctx);
    crate::panels::status_bar(app, ctx);
    if app.launcher.opening_last {
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::pal().bg)).show(ctx, |ui| last_project(app, ui));
        return;
    }
    crate::path_notices::keep(app, ctx, true);
    keep_list(app, ctx);
    let frame = egui::Frame::new().fill(theme::pal().panel).inner_margin(egui::Margin::symmetric(10, 12));
    egui::SidePanel::left("start_pages").exact_width(200.0).resizable(false).frame(frame).show(ctx, |ui| side(app, ui));
    let frame = egui::Frame::new().fill(theme::pal().bg).inner_margin(egui::Margin { left: 18, right: 6, top: 14, bottom: 0 });
    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
        ui.painter().add(crate::render::let_go_callback(app.renderer.clone(), ui.max_rect()));
        match app.launcher.page {
            Page::Projects => projects_page(app, ui),
            Page::New => new_page(app, ui),
            Page::News => news_page(app, ui),
        }
    });
    backups_window(app, ctx);
}

/// Shown while the project used last is opened at the start, in place of the list of projects.
fn last_project(app: &App, ui: &mut egui::Ui) {
    let name = app.settings.recent.first().and_then(|d| d.file_name()).unwrap_or_default().to_string_lossy();
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.4);
        ui.add(egui::Spinner::new().size(34.0));
        ui.add_space(8.0);
        ui.label(RichText::new(name).font(icons::strong(20.0)).color(theme::pal().text_bright));
        ui.label(RichText::new(t("Opening project")).color(theme::pal().text_dim));
    });
}

/// A row of the side of the window: an icon and a name over its whole width.
fn side_row(ui: &mut egui::Ui, on: bool, icon: &str, name: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let pal = theme::pal();
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 4.0, pal.accent_soft);
        p.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 7.0), vec2(3.0, 18.0)), 1.5, pal.accent);
    } else if resp.hovered() || resp.has_focus() {
        p.rect_filled(rect, 4.0, pal.hover);
    }
    let color = if on { pal.selected_text } else { pal.text };
    p.text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, icon, FontId::proportional(17.0), if on { pal.accent } else { pal.text_dim });
    p.text(rect.left_center() + vec2(38.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(14.0), color);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn side(app: &mut App, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 4.0;
    for (page, icon, name) in [(Page::Projects, icons::FOLDERS, t("Projects")), (Page::New, icons::FILE_PLUS, t("New project")), (Page::News, icons::MEGAPHONE, t("What's new"))] {
        if side_row(ui, app.launcher.page == page, icon, &name).clicked() {
            app.launcher.page = page;
        }
    }
    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        if side_row(ui, false, icons::GEAR, &t("Settings")).clicked() {
            app.dialog = crate::app::Dialog::Settings;
        }
        ui.add_space(4.0);
        ui.separator();
        // Drawn upwards, so its rows come in their order inside one block.
        let id = ui.id().with("tools height");
        let height = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(90.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let mut block = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::LEFT)));
        crate::path_notices::rows(app, &mut block);
        let used = block.min_rect().height();
        if (used - height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_repaint();
        }
        ui.add_space(6.0);
        app.updater.bar(ui);
    });
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(icons::strong(20.0)).color(theme::pal().text_bright));
}
fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(icons::strong(13.5)).color(theme::pal().text_dim));
    ui.add_space(2.0);
}

/// What the user did with a tile.
enum Did {
    Open(PathBuf),
    Pin(PathBuf, bool),
    Folder(PathBuf),
    Backups(PathBuf, String),
    Forget(PathBuf),
}

fn projects_page(app: &mut App, ui: &mut egui::Ui) {
    let mut enter = false;
    ui.horizontal(|ui| {
        title(ui, &t("Projects"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.0);
            let open = egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Open from disk..."))).min_size(vec2(0.0, 26.0));
            if ui.add_enabled(app.task.is_none(), open).on_hover_text(app.settings.keys.text(crate::keys::Action::Open)).clicked() {
                app.pick_and_open();
            }
            if app.launcher.scan.is_some() {
                ui.add_sized(vec2(26.0, 26.0), egui::Spinner::new().size(16.0));
            } else if ui.add(egui::Button::new(icons::ARROWS_CLOCKWISE).min_size(vec2(26.0, 26.0))).on_hover_text(t("Look for projects again")).clicked() {
                app.launcher.refresh();
            }
            let orders = [(ProjectOrder::Saved, t("Last saved")), (ProjectOrder::Name, t("Name")), (ProjectOrder::Size, t("Size"))];
            let before = app.settings.project_order;
            let now = orders.iter().find(|o| o.0 == before).map(|o| o.1.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("project_order").width(110.0).selected_text(now).show_ui(ui, |ui| {
                for (order, name) in orders {
                    ui.selectable_value(&mut app.settings.project_order, order, name);
                }
            });
            if app.settings.project_order != before {
                app.settings.save();
            }
            let width = ui.available_width().min(260.0);
            if width > 90.0 {
                let r = theme::search_field(ui, &mut app.launcher.search, &t("Search projects"), width);
                enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            }
        });
    });
    ui.add_space(4.0);

    let entries = std::mem::take(&mut app.launcher.entries);
    let groups = groups(app, &entries);
    let mut did = None;
    if enter {
        did = groups.iter().flat_map(|g| &g.1).map(|k| &entries[*k]).find(|e| e.card.is_ok()).map(|e| Did::Open(e.dir.clone()));
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if groups.iter().all(|g| g.1.is_empty()) {
            nothing(app, ui);
        }
        let wide = ui.available_width() - 12.0;
        let columns = ((wide + GAP) / (172.0 + GAP)).floor().max(1.0);
        let side = ((wide - GAP * (columns - 1.0)) / columns).min(230.0);
        for (name, list) in &groups {
            if list.is_empty() {
                continue;
            }
            heading(ui, name);
            for row in list.chunks(columns as usize) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for k in row {
                        tile(app, ui, &entries[*k], side, &mut did);
                    }
                });
                ui.add_space(GAP - 4.0);
            }
        }
        ui.add_space(8.0);
    });
    app.launcher.entries = entries;
    match did {
        Some(Did::Open(dir)) => open(app, dir),
        Some(Did::Pin(dir, on)) => app.settings.pin(&dir, on),
        Some(Did::Folder(dir)) => app.open_folder(&dir),
        Some(Did::Backups(dir, name)) => {
            let mut list = project::backups_in(&app.backup_root_of(&dir));
            list.reverse();
            app.launcher.backups = Some(Backups { dir, name, list });
        }
        Some(Did::Forget(dir)) => {
            app.settings.forget_recent(&dir);
            app.launcher.refresh();
        }
        None => {}
    }
}

fn open(app: &mut App, dir: PathBuf) {
    app.launcher.opening = Some(folder_key(&dir));
    app.open_project(dir);
}

/// The entries in the groups they are shown in: those pinned, the recent ones and the rest; all
/// that fit in one while something is searched for.
fn groups(app: &App, entries: &[Entry]) -> Vec<(String, Vec<usize>)> {
    let l = &app.launcher;
    let mut all: Vec<usize> = (0..entries.len()).collect();
    match app.settings.project_order {
        ProjectOrder::Saved => all.sort_by_key(|k| std::cmp::Reverse(entries[*k].card.as_ref().ok().and_then(|c| c.saved))),
        ProjectOrder::Name => all.sort_by_cached_key(|k| entries[*k].name().to_lowercase()),
        ProjectOrder::Size => all.sort_by(|a, b| {
            let size = |k: &usize| entries[*k].card.as_ref().map_or(0.0, |c| c.size_m);
            size(b).total_cmp(&size(a))
        }),
    }
    if !l.search.trim().is_empty() {
        all.retain(|k| entries[*k].fits(&l.search));
        return vec![(tf("Found: {0}", &[&all.len().to_string()]), all)];
    }
    let mut take = |dirs: &[PathBuf], most: usize| -> Vec<usize> {
        let mut out = Vec::new();
        for key in dirs.iter().map(|d| folder_key(d)) {
            if out.len() == most {
                break;
            }
            if let Some(at) = all.iter().position(|k| entries[*k].key == key) {
                out.push(all.remove(at));
            }
        }
        out
    };
    let pinned = take(&app.settings.pinned_projects, usize::MAX);
    let recent = take(&app.settings.recent, RECENT);
    let rest = if pinned.is_empty() && recent.is_empty() { t("Projects on this computer") } else { t("Other projects") };
    vec![(t("Pinned"), pinned), (t("Recent projects"), recent), (rest, all)]
}

/// What stands in place of the tiles when there are none.
fn nothing(app: &mut App, ui: &mut egui::Ui) {
    if !app.launcher.search.trim().is_empty() {
        ui.add_space(20.0);
        ui.weak(t("No project has this in its name or folder."));
        return;
    }
    if !app.launcher.complete {
        return;
    }
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.24);
        ui.label(RichText::new(icons::MOUNTAINS).size(54.0).color(theme::pal().text_dim));
        ui.label(RichText::new(t("No projects yet")).font(icons::strong(18.0)).color(theme::pal().text_bright));
        ui.label(RichText::new(tf("Projects in {0} show here by themselves.", &[&app.settings.projects_dir().display().to_string()])).color(theme::pal().text_dim));
        ui.add_space(10.0);
        let make = egui::Button::new(RichText::new(icons::with(icons::FILE_PLUS, &t("New project"))).color(theme::pal().on_accent)).fill(theme::pal().accent).min_size(vec2(180.0, 30.0));
        if ui.add(make).clicked() {
            app.launcher.page = Page::New;
        }
    });
}

/// A path the way Windows writes it, however it was typed.
fn shown(dir: &Path) -> String {
    dir.display().to_string().replace('/', "\\")
}

/// The end of a text that fits in `width`, for paths: their last folders tell the most.
fn tail(ui: &egui::Ui, text: &str, font: &FontId, width: f32) -> String {
    ui.fonts(|f| {
        let size = |c: char| f.glyph_width(font, c);
        if text.chars().map(size).sum::<f32>() <= width {
            return text.to_string();
        }
        let mut left = width - size('…');
        let kept: Vec<char> = text.chars().rev().take_while(|c| { left -= size(*c); left >= 0.0 }).collect();
        std::iter::once('…').chain(kept.into_iter().rev()).collect()
    })
}

/// The start of a text that fits in `width`.
fn head(ui: &egui::Ui, text: &str, font: &FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font.clone(), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.fonts(|f| f.layout_job(job))
}

/// When something was saved, near times in words.
fn when(at: SystemTime) -> String {
    let day = |t: SystemTime| local_time(t).date();
    let (now, then) = (SystemTime::now(), local_time(at));
    let clock = then.clock();
    if then.date() == day(now) {
        tf("today at {0}", &[&clock])
    } else if now.checked_sub(Duration::from_secs(86400)).is_some_and(|y| then.date() == day(y)) {
        tf("yesterday at {0}", &[&clock])
    } else {
        then.date()
    }
}

fn tile(app: &mut App, ui: &mut egui::Ui, e: &Entry, side: f32, did: &mut Option<Did>) {
    let pal = theme::pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side + 58.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    ask_picture(&mut app.launcher, ui.ctx(), e);
    let busy = app.task.is_some();
    let ok = e.card.is_ok();
    let menu = ui.id().with(("project menu", &e.key));
    let menu_open = ui.memory(|m| m.is_popup_open(menu));
    let over = ui.rect_contains_pointer(rect) || resp.has_focus() || menu_open;
    let p = ui.painter().clone();
    p.rect_filled(rect, 5.0, if over && ok { pal.hover } else { pal.card });
    let image = Rect::from_min_size(rect.min, Vec2::splat(side)).shrink(1.0);
    let round = egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 };
    p.rect_filled(image, round, pal.field);

    let picture = app.launcher.pictures.get(&e.key);
    let map = picture.and_then(|p| p.map.as_ref()).map(|t| t.id());
    let view = picture.and_then(|p| p.view.as_ref()).map(|t| t.id());
    // The 3D view comes over the map while the pointer rests on the tile.
    let turn = ui.ctx().animate_bool_with_time(resp.id.with("view"), over && view.is_some(), 0.18);
    let draw = |id: egui::TextureId, alpha: f32| {
        egui::Image::new((id, image.size())).corner_radius(round).tint(Color32::WHITE.gamma_multiply(alpha)).paint_at(ui, image);
    };
    if let Some(id) = map {
        draw(id, 1.0);
    }
    if let (Some(id), true) = (view, turn > 0.0) {
        draw(id, turn);
    }
    let middle = |icon: &str, color: Color32| { p.text(image.center(), Align2::CENTER_CENTER, icon, FontId::proportional(38.0), color); };
    if app.launcher.opening.as_ref() == Some(&e.key) && busy {
        p.rect_filled(image, round, Color32::from_black_alpha(130));
        egui::Spinner::new().size(34.0).color(Color32::WHITE).paint_at(ui, Rect::from_center_size(image.center(), Vec2::splat(34.0)));
    } else if !ok {
        middle(icons::WARNING, pal.warn);
    } else if map.is_none() {
        middle(icons::MOUNTAINS, pal.border);
    }
    // The map of the game the project is on.
    if let Some(world) = e.card.as_ref().ok().and_then(|c| c.game_world.as_ref()) {
        let text = p.layout_no_wrap(dz_core::game_map::title(world), FontId::proportional(11.5), Color32::WHITE);
        let plate = Rect::from_min_size(pos2(image.left() + 6.0, image.bottom() - 24.0), text.size() + vec2(12.0, 4.0));
        p.rect_filled(plate, 3.0, Color32::from_black_alpha(170));
        p.galley(plate.min + vec2(6.0, 2.0), text, Color32::WHITE);
    }

    let (left, width) = (rect.left() + 9.0, side - 18.0);
    let name = head(ui, &e.name(), &icons::strong(14.0), if ok { pal.text_bright } else { pal.text_dim }, width);
    p.galley(pos2(left, image.bottom() + 5.0), name, pal.text);
    let small = FontId::proportional(11.5);
    let (under, color) = match &e.card {
        Ok(c) => {
            let size = format!("{} km", (c.size_m / 10.0).round() / 100.0);
            (match c.saved { Some(at) => format!("{size}  ·  {}", when(at)), None => size }, pal.text)
        }
        Err(Trouble::NoDrive(d)) => (tf("Drive {0} is not mounted", &[d]), pal.warn),
        Err(Trouble::Gone) => (t("The folder is not there"), pal.warn),
        Err(Trouble::Broken(_)) => (t("The project file cannot be read"), pal.warn),
    };
    p.galley(pos2(left, image.bottom() + 24.0), head(ui, &under, &small, color, width), color);
    let folder = tail(ui, &shown(&e.dir), &small, width);
    p.text(pos2(left, image.bottom() + 40.0), Align2::LEFT_TOP, folder, small, pal.text_dim);
    let edge = if over { pal.accent } else { pal.border };
    p.rect_stroke(rect, 5.0, Stroke::new(if over { 1.5_f32 } else { 1.0 }, edge), StrokeKind::Inside);

    // The pin and the menu, over the picture.
    let pinned = app.settings.is_pinned(&e.dir);
    let corner = |ui: &mut egui::Ui, at: Rect, id: &str, icon: &str, color: Color32, tip: String| -> egui::Response {
        let r = ui.interact(at, resp.id.with(id), Sense::click()).on_hover_text(tip);
        ui.painter().rect_filled(at, 4.0, Color32::from_black_alpha(if r.hovered() { 220 } else { 150 }));
        ui.painter().text(at.center(), Align2::CENTER_CENTER, icon, FontId::proportional(15.0), color);
        r
    };
    let square = Vec2::splat(25.0);
    let mut on_corner = false;
    if pinned || over {
        let at = Rect::from_min_size(image.left_top() + vec2(6.0, 6.0), square);
        let tip = if pinned { t("Do not keep at the top") } else { t("Keep at the top") };
        let r = corner(ui, at, "pin", icons::PUSH_PIN, if pinned { Color32::from_rgb(240, 200, 70) } else { Color32::WHITE }, tip);
        on_corner |= r.hovered();
        if r.clicked() {
            *did = Some(Did::Pin(e.dir.clone(), !pinned));
        }
    }
    let dots = Rect::from_min_size(image.right_top() + vec2(-31.0, 6.0), square);
    let mut anchor = None;
    if over {
        let r = corner(ui, dots, "menu", icons::DOTS_THREE_VERTICAL, Color32::WHITE, t("More"));
        on_corner |= r.hovered();
        if r.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        anchor = Some(r);
    }
    if resp.secondary_clicked() {
        ui.memory_mut(|m| m.open_popup(menu));
    }
    let items = |ui: &mut egui::Ui, did: &mut Option<Did>| {
        ui.set_min_width(210.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let item = |ui: &mut egui::Ui, on: bool, icon: &str, name: String| ui.add_enabled(on, egui::Button::new(icons::with(icon, &name)).frame(false)).clicked();
        if item(ui, ok && !busy, icons::FOLDER_OPEN, t("Open")) { *did = Some(Did::Open(e.dir.clone())); }
        if item(ui, true, if pinned { icons::PUSH_PIN_SLASH } else { icons::PUSH_PIN }, if pinned { t("Do not keep at the top") } else { t("Keep at the top") }) { *did = Some(Did::Pin(e.dir.clone(), !pinned)); }
        if item(ui, e.dir.is_dir(), icons::FOLDER, t("Open project folder")) { *did = Some(Did::Folder(e.dir.clone())); }
        if item(ui, true, icons::CLOCK_COUNTER_CLOCKWISE, t("Backups...")) { *did = Some(Did::Backups(e.dir.clone(), e.name())); }
        if app.settings.recent.iter().any(|r| folder_key(r) == e.key) {
            ui.separator();
            if item(ui, true, icons::X, t("Remove from recent projects")) { *did = Some(Did::Forget(e.dir.clone())); }
        }
    };
    if menu_open || resp.secondary_clicked() {
        let at = anchor.unwrap_or_else(|| ui.interact(dots, resp.id.with("menu"), Sense::hover()));
        egui::popup::popup_below_widget(ui, menu, &at, egui::PopupCloseBehavior::CloseOnClick, |ui| items(ui, did));
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ok, e.name()));
    if on_corner || menu_open {
        return;
    }
    let resp = if ok { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    if resp.clicked() && ok && !busy {
        *did = Some(Did::Open(e.dir.clone()));
    }
    resp.on_hover_ui(|ui| {
        ui.strong(e.name());
        ui.label(shown(&e.dir));
        match &e.card {
            Ok(c) => {
                ui.label(format!("{} km  |  {} {}", c.size_m / 1000.0, c.objects.unwrap_or(0), t("objects")));
                if let Some(at) = c.saved {
                    let at = local_time(at);
                    ui.label(tf("Saved {0}", &[&format!("{} {}", at.date(), at.clock())]));
                }
            }
            Err(Trouble::NoDrive(_)) => { ui.label(t("Mount the drive and the project opens again.")); }
            Err(Trouble::Gone) => { ui.label(t("It was moved, renamed or deleted.")); }
            Err(Trouble::Broken(why)) => { ui.label(why); }
        }
    });
}

/// The ways to make a project, each a card.
fn new_page(app: &mut App, ui: &mut egui::Ui) {
    title(ui, &t("New project"));
    ui.add_space(8.0);
    let ready = app.task.is_none();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let wide = ui.available_width() - 12.0;
        let columns = ((wide + GAP) / (250.0 + GAP)).floor().clamp(1.0, 3.0);
        let size = vec2((wide - GAP * (columns - 1.0)) / columns, 136.0);
        let cards = [
            (icons::SQUARE, t("Flat ground"), t("An empty map at one height, in the size you choose.")),
            (icons::GLOBE_HEMISPHERE_EAST, t("Real place"), t("The satellite picture, heights and OpenStreetMap shapes of a real place.")),
            (icons::MAP_TRIFOLD, t("Map of the game"), t("Place objects for a server on Chernarus, Livonia or another map of the game.")),
            (icons::DOWNLOAD_SIMPLE, t("Import a map"), t("A Terrain Builder project or the folder of a built map.")),
            (icons::FILE_ARROW_DOWN, t("Import a WRP"), t("The terrain and objects of a WRP file.")),
            (icons::USERS_THREE, t("Join a team"), t("Take the full copy of a project from the team folder.")),
        ];
        let worlds = ui.make_persistent_id("start_game_worlds");
        for (row, list) in cards.chunks(columns as usize).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (k, (icon, name, about)) in list.iter().enumerate() {
                    let r = ui.add_enabled_ui(ready, |ui| way(ui, size, icon, name, about)).inner;
                    let which = row * columns as usize + k;
                    if which == 2 {
                        egui::popup::popup_below_widget(ui, worlds, &r, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                            ui.set_min_width(size.x - 16.0);
                            crate::panels::game_world_items(app, ui);
                        });
                    }
                    if !r.clicked() {
                        continue;
                    }
                    match which {
                        0 => app.dialog = crate::panels::new_project_dialog(&app.settings),
                        1 => app.dialog = crate::panels::real_place_dialog(&app.settings),
                        2 => ui.memory_mut(|m| m.toggle_popup(worlds)),
                        3 => app.import_folder(),
                        4 => app.import_wrp(),
                        _ => crate::team_ui::take_full(app),
                    }
                }
            });
            ui.add_space(GAP - 4.0);
        }
        ui.add_space(4.0);
        ui.label(RichText::new(t("You can also drop a project, a Terrain Builder file (TV4P), a WRP or a map folder on this window.")).color(theme::pal().text_dim));
    });
}

/// A card with a way to make a project.
fn way(ui: &mut egui::Ui, size: Vec2, icon: &str, name: &str, about: &str) -> egui::Response {
    let pal = theme::pal();
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let on = ui.is_enabled();
    let over = on && (resp.hovered() || resp.has_focus());
    let p = ui.painter();
    p.rect(rect, 5.0, if over { pal.hover } else { pal.card }, Stroke::new(if over { 1.5_f32 } else { 1.0 }, if over { pal.accent } else { pal.border }), StrokeKind::Inside);
    p.text(rect.min + vec2(14.0, 12.0), Align2::LEFT_TOP, icon, FontId::proportional(28.0), if on { pal.accent } else { pal.disabled });
    p.text(rect.min + vec2(14.0, 50.0), Align2::LEFT_TOP, name, icons::strong(15.0), if on { pal.text_bright } else { pal.disabled });
    let text = p.layout(about.to_string(), FontId::proportional(12.5), pal.text_dim, size.x - 28.0);
    p.galley(rect.min + vec2(14.0, 72.0), text, pal.text_dim);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

const GUIDES: &str = "https://mrkamil404.github.io/DZWorldEditor";

fn news_page(app: &mut App, ui: &mut egui::Ui) {
    let version = crate::updater::version();
    ui.horizontal(|ui| {
        title(ui, &tf("What's new in {0}", &[version]));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.0);
            crate::panels::coffee_button(ui);
        });
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let link = |ui: &mut egui::Ui, icon: &str, name: String, url: String| {
            if ui.add(egui::Button::new(icons::with(icon, &name)).min_size(vec2(0.0, 26.0))).on_hover_text(&url).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        };
        link(ui, icons::BOOK_OPEN, t("Guides"), GUIDES.into());
        link(ui, icons::BUG, t("Report a problem"), format!("{}/issues", crate::panels::REPOSITORY));
        if ui.add(egui::Button::new(icons::with(icons::KEYBOARD, &t("Keyboard shortcuts..."))).min_size(vec2(0.0, 26.0))).clicked() {
            app.dialog = crate::app::Dialog::Shortcuts;
        }
        if ui.add(egui::Button::new(icons::with(icons::INFO, &t("About"))).min_size(vec2(0.0, 26.0))).clicked() {
            app.dialog = crate::app::Dialog::About;
        }
    });
    ui.add_space(6.0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width((ui.available_width() - 12.0).min(860.0));
        crate::updater::notes(ui, news(version));
        ui.add_space(12.0);
    });
}

/// The changes of a version as `CHANGELOG.md` has them, or of the newest one it knows.
fn news(version: &str) -> &'static str {
    const ALL: &str = include_str!("../../../CHANGELOG.md");
    let mut parts = ALL.split("\n## ").skip(1);
    let newest = parts.clone().next().unwrap_or_default();
    let part = parts.find(|p| p.lines().next().is_some_and(|l| l.trim() == version)).unwrap_or(newest);
    part.split_once('\n').map_or("", |p| p.1).trim()
}

fn backups_window(app: &mut App, ctx: &egui::Context) {
    let Some(b) = app.launcher.backups.take() else { return };
    let (mut open, mut chosen, mut folder) = (true, None, false);
    egui::Window::new(icons::with(icons::CLOCK_COUNTER_CLOCKWISE, &tf("Backups of {0}", &[&b.name])))
        .id(egui::Id::new("project_backups"))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(430.0);
            if b.list.is_empty() {
                ui.label(t("This project has no backups."));
            } else {
                ui.label(t("A backup opens as a copy, a project of its own. The project and its backups stay as they are."));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for dir in &b.list {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icons::ARCHIVE).color(theme::pal().text_dim));
                            ui.label(RichText::new(backup_time(dir)).color(theme::pal().text_bright));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_space(10.0);
                                if ui.add_enabled(app.task.is_none(), egui::Button::new(t("Open a copy"))).clicked() {
                                    chosen = Some(dir.clone());
                                }
                            });
                        });
                    }
                });
                ui.add_space(6.0);
                folder = ui.button(icons::with(icons::FOLDER_OPEN, &t("Open backups folder"))).clicked();
            }
        });
    if folder {
        app.open_folder(&app.backup_root_of(&b.dir));
    }
    if let Some(backup) = chosen {
        open_backup(app, &b.dir, backup);
    } else if open {
        app.launcher.backups = Some(b);
    }
}

/// `2026-11-09 18:30` of a backup in the folder `2026-11-09_18-30-05`.
fn backup_time(dir: &Path) -> String {
    let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match (name.get(..10), name.get(11..13), name.get(14..16)) {
        (Some(day), Some(h), Some(m)) => format!("{day}  {h}:{m}"),
        _ => name,
    }
}

/// Copies a backup among the projects and opens the copy.
fn open_backup(app: &mut App, project: &Path, backup: PathBuf) {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let to = projects::free_dir(&app.settings.projects_dir(), &format!("{}_{}", name(project), name(&backup)));
    app.spawn(t("Copying the backup"), move |job| {
        std::fs::create_dir_all(to.parent().unwrap_or(&to))?;
        projects::open_copy(&backup, &to, job)?;
        Ok(Box::new(move |app: &mut App| open(app, to)) as Finish)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dz_core::project::{save, SaveParts};
    use dz_core::world::{World, WorldMeta};

    fn make(dir: &Path) {
        save(&World::new(WorldMeta::new("Isle", 64, 10.0), 5.0), dir, SaveParts::ALL).unwrap();
    }

    #[test]
    fn the_list_has_each_project_once_and_tells_what_is_wrong() {
        let d = tempfile::tempdir().unwrap();
        let at = |n: &str| d.path().join(n);
        make(&at("maps/One"));
        make(&at("maps/Two"));
        make(&at("maps/Bad"));
        std::fs::write(at("maps/Bad/project.dzwe"), "{").unwrap();
        make(&at("Away"));
        let named = vec![at("Away"), at("maps/Two"), at("AWAY"), at("Lost")];
        let mut sent = Vec::new();
        read_projects(named, vec![at("maps"), at("maps")], &Job::default(), |l, all| sent.push((l, all)));
        assert_eq!(sent.len(), 2, "the ones named come first, on their own");
        let names = |l: &[Entry]| l.iter().map(|e| e.dir.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!((names(&sent[0].0), sent[0].1), (vec!["Away".to_string(), "Two".into(), "Lost".into()], false));
        assert_eq!((names(&sent[1].0), sent[1].1), (vec!["Away".to_string(), "Two".into(), "Lost".into(), "Bad".into(), "One".into()], true));
        let last = &sent[1].0;
        assert!(last[0].card.is_ok());
        assert!(matches!(last[2].card, Err(Trouble::Gone)));
        assert!(matches!(last[3].card, Err(Trouble::Broken(_))));
        assert!(last[4].fits("isle MAPS") && !last[4].fits("two"));
    }

    #[test]
    fn a_picture_is_kept_until_the_project_changes() {
        let d = tempfile::tempdir().unwrap();
        let (dir, kept) = (d.path().join("Isle"), d.path().join("kept"));
        make(&dir);
        let first = map_stamp(&dir);
        assert_eq!(map_picture(&kept, &dir, first).unwrap().size, [PICTURE, PICTURE]);
        assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 1);
        std::fs::write(dir.join("mask.u8"), vec![0u8; 3]).unwrap();
        let then = map_stamp(&dir);
        assert_ne!(first, then);
        assert!(map_picture(&kept, &dir, then).is_none(), "the mask is broken now");
        make(&dir);
        let again = map_stamp(&dir);
        assert!(map_picture(&kept, &dir, again).is_some());
        assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 1, "the earlier one is gone");
        assert_eq!(stamp(1, &[dir.join("none")]), stamp(1, &[dir.join("none")]));
    }

    #[test]
    fn the_news_are_those_of_the_version() {
        assert!(news("0.9.3").contains("###"));
        assert_ne!(news("0.9.3"), news("0.9.2"));
        assert!(!news("0.9.3").contains("\n## "), "only one version");
        assert!(!news("no such version").is_empty(), "the newest one is shown instead");
    }

    #[test]
    fn backups_tell_their_time() {
        assert_eq!(backup_time(Path::new("x/2026-11-09_18-30-05")), "2026-11-09  18:30");
        assert_eq!(backup_time(Path::new("x/odd")), "odd");
    }
}
