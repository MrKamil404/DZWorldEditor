//! Notices shown when the editor starts without DayZ Tools, the game or the work drive. Each goes
//! away by itself once what it tells about is there, and the work drive can be mounted from it.
use crate::app::App;
use crate::i18n::{t, tf};
use crate::{icons, theme};
use dz_core::build::ToolPaths;
use eframe::egui::{self, vec2, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// How often it looks whether what was missing is there now.
const LOOK_EVERY: Duration = Duration::from_secs(2);

pub struct PathNotices {
    /// The notice about DayZ Tools and the game is open.
    programs: bool,
    /// The notice about the work drive is open.
    drive: bool,
    has_tools: bool,
    has_game: bool,
    /// The work drive is there.
    mounted: bool,
    /// What would be mounted as the work drive.
    folder: Option<PathBuf>,
    looked: Instant,
    mounting: Option<Receiver<bool>>,
    /// The folder the user chose for the mount that runs; kept for the next start if it works.
    chosen: Option<PathBuf>,
    failed: bool,
}

impl PathNotices {
    pub fn at_start(tools: &ToolPaths) -> Self {
        let mounted = tools.work_drive_mounted();
        let mut n = Self { programs: true, drive: !mounted, has_tools: false, has_game: false, mounted, folder: None, looked: Instant::now(), mounting: None, chosen: None, failed: false };
        n.look(tools);
        n
    }

    fn look(&mut self, tools: &ToolPaths) {
        self.looked = Instant::now();
        self.has_tools = tools.has_tools();
        self.has_game = tools.has_game();
        self.mounted = tools.work_drive_mounted();
        self.programs &= !(self.has_tools && self.has_game);
        self.folder = if !self.mounted && self.has_tools && tools.can_mount() { tools.mount_folder() } else { None };
    }
}

/// Looks now and then whether what was missing is there; `always` also when no notice is open.
pub fn keep(app: &mut App, ctx: &egui::Context, always: bool) {
    if !always && !app.path_notices.programs && !app.path_notices.drive && app.path_notices.mounting.is_none() {
        return;
    }
    let mounted = app.path_notices.mounting.as_ref().and_then(|rx| rx.try_recv().ok());
    if let Some(ok) = mounted {
        app.path_notices.mounting = None;
        app.path_notices.failed = !ok;
        if let (Some(folder), true) = (app.path_notices.chosen.take(), ok) {
            app.settings.tools.work_folder = folder;
            app.settings.save();
        }
    }
    if mounted.is_some() || app.path_notices.looked.elapsed() >= LOOK_EVERY {
        let (tools, missing) = (&app.settings.tools, !app.path_notices.mounted);
        app.path_notices.look(tools);
        // Mounted from here or in DayZ Tools: what is read from the drive is read now.
        if missing && app.path_notices.mounted {
            app.path_notices.drive = false;
            let drive = tools.work_drive.display().to_string();
            app.work_drive_changed();
            app.info(tf("Work drive {0} is mounted", &[&drive]));
        }
    }
    ctx.request_repaint_after(LOOK_EVERY);
}

/// The notices over the corner of the editor.
pub fn show(app: &mut App, ctx: &egui::Context) {
    keep(app, ctx, false);
    if !app.path_notices.programs && !app.path_notices.drive {
        return;
    }
    let (mut settings, mut folder) = (false, None);
    egui::Area::new(egui::Id::new("path_notices"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-12.0, -36.0))
        .show(ctx, |ui| {
            ui.set_width(380.0);
            if app.path_notices.programs {
                programs(&mut app.path_notices, ui, &mut settings);
            }
            if app.path_notices.drive {
                drive(&mut app.path_notices, &app.settings.tools, ui, &mut settings, &mut folder);
            }
        });
    if settings {
        crate::panels::open_settings(app, ctx, "paths");
    }
    if let Some(folder) = folder {
        mount(app, ctx, folder);
    }
}

/// Mounts the folder as the work drive, in the background.
fn mount(app: &mut App, ctx: &egui::Context, folder: PathBuf) {
    let (tx, rx) = channel();
    let (tools, ctx) = (app.settings.tools.clone(), ctx.clone());
    std::thread::spawn(move || {
        let _ = tx.send(tools.mount(&folder).is_ok());
        ctx.request_repaint();
    });
    app.path_notices.failed = false;
    app.path_notices.mounting = Some(rx);
}

/// A folder the user picks for the work drive, kept for the next start once it is mounted.
fn choose_folder(n: &mut PathNotices) -> Option<PathBuf> {
    n.chosen = rfd::FileDialog::new().pick_folder();
    n.chosen.clone()
}

/// What the editor needs from the game, one short row each: found or not. A click on what is
/// missing leads to the settings, and the work drive is mounted by its button.
pub fn rows(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let n = &app.path_notices;
    let letter = app.settings.tools.work_drive.display().to_string();
    let letter = letter.trim_end_matches(['\\', '/']);
    let drive = if n.mounted { tf("Work drive {0}", &[letter]) } else { tf("No work drive {0}", &[letter]) };
    let (busy, folder, can_mount) = (n.mounting.is_some(), n.folder.clone(), !n.mounted && n.has_tools && app.settings.tools.can_mount());
    let without_drive = if n.failed { t("Windows could not mount this folder. Another drive may have this letter.") } else { t("Without it the editor has no models and textures of the game and cannot build the map.") };
    let list = [
        (n.has_tools, if n.has_tools { "DayZ Tools".into() } else { t("No DayZ Tools") }, t("Without DayZ Tools the editor cannot build the map.")),
        (n.has_game, if n.has_game { "DayZ".into() } else { t("No DayZ") }, t("Without DayZ the editor cannot start the map in the game.")),
        (n.mounted, drive, without_drive),
    ];
    let (mut settings, mut press) = (false, false);
    for (k, (there, name, missing)) in list.into_iter().enumerate() {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let (icon, color) = if there { (icons::CHECK_CIRCLE, theme::pal().ok) } else { (icons::WARNING, theme::pal().warn) };
            ui.add_space(4.0);
            ui.label(RichText::new(icon).color(color).size(16.0));
            if there {
                ui.label(RichText::new(name).color(theme::pal().text_dim));
            } else {
                let tip = format!("{missing}\n{}", t("Click to choose its folder in the settings."));
                settings |= ui.add(egui::Button::new(RichText::new(name).color(theme::pal().text_bright)).frame(false)).on_hover_text(tip).clicked();
            }
            if k == 2 && (busy || can_mount) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if busy {
                        ui.spinner();
                        return;
                    }
                    let tip = folder.as_ref().map_or_else(|| t("Choose a folder and mount..."), |f| tf("Folder to mount: {0}", &[&f.display().to_string()]));
                    press = ui.add(main_button(t("Mount")).small()).on_hover_text(tip).clicked();
                });
            }
        });
    }
    if press {
        if let Some(f) = folder.or_else(|| choose_folder(&mut app.path_notices)) {
            mount(app, &ctx, f);
        }
    }
    if settings {
        crate::panels::open_settings(app, &ctx, "paths");
    }
}

/// A card with a title and a button that closes it.
fn notice(ui: &mut egui::Ui, open: &mut bool, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(theme::pal().panel)
        .stroke(egui::Stroke::new(1.5_f32, theme::pal().warn))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .corner_radius(theme::round().card)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::WARNING).color(theme::pal().warn));
                    ui.label(RichText::new(title).strong().color(theme::pal().text_bright));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(icons::X).frame(false)).on_hover_text(t("Close")).clicked() {
                            *open = false;
                        }
                    });
                });
                add(ui);
            });
        });
    ui.add_space(6.0);
}

fn main_button(text: String) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(theme::pal().on_accent)).fill(theme::pal().accent)
}

fn programs(n: &mut PathNotices, ui: &mut egui::Ui, settings: &mut bool) {
    let title = match (n.has_tools, n.has_game) {
        (false, false) => t("DayZ Tools and DayZ were not found"),
        (false, true) => t("DayZ Tools were not found"),
        _ => t("DayZ was not found"),
    };
    let (has_tools, has_game) = (n.has_tools, n.has_game);
    notice(ui, &mut n.programs, &title, |ui| {
        if !has_tools {
            ui.label(t("Without DayZ Tools the editor cannot build the map."));
        }
        if !has_game {
            ui.label(t("Without DayZ the editor cannot start the map in the game."));
        }
        ui.label(RichText::new(t("Install what is missing from Steam, or choose its folder in the settings.")).color(theme::pal().text_dim));
        ui.add_space(4.0);
        ui.horizontal(|ui| *settings |= ui.add(main_button(icons::with(icons::GEAR, &t("Settings...")))).clicked());
    });
}

fn drive(n: &mut PathNotices, tools: &ToolPaths, ui: &mut egui::Ui, settings: &mut bool, mount: &mut Option<PathBuf>) {
    let title = tf("Work drive {0} is not mounted", &[&tools.work_drive.display().to_string()]);
    let (folder, busy, failed) = (n.folder.clone(), n.mounting.is_some(), n.failed);
    let can_mount = n.has_tools && tools.can_mount();
    let mut choose = false;
    notice(ui, &mut n.drive, &title, |ui| {
        ui.label(t("Without it the editor has no models and textures of the game and cannot build the map."));
        if let Some(f) = &folder {
            ui.label(RichText::new(tf("Folder to mount: {0}", &[&f.display().to_string()])).color(theme::pal().text_dim));
        } else if can_mount {
            ui.label(RichText::new(t("Choose the folder with the unpacked files of the game.")).color(theme::pal().text_dim));
        }
        if failed {
            ui.colored_label(theme::pal().danger, t("Windows could not mount this folder. Another drive may have this letter."));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if let Some(f) = folder {
                if ui.add_enabled(!busy, main_button(icons::with(icons::HARD_DRIVE, &t("Mount")))).clicked() {
                    *mount = Some(f);
                }
                choose = ui.add_enabled(!busy, egui::Button::new(t("Another folder..."))).clicked();
            } else if can_mount {
                choose = ui.add_enabled(!busy, main_button(icons::with(icons::FOLDER_OPEN, &t("Choose a folder and mount...")))).clicked();
            }
            *settings |= ui.button(icons::with(icons::GEAR, &t("Settings..."))).clicked();
            if busy {
                ui.spinner();
            }
        });
    });
    if choose {
        *mount = choose_folder(n);
    }
}
