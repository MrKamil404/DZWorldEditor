//! Ground for a 3D model, in the Holes tool: writes the ground round a hole for Blender and puts
//! the finished model back in its place. The work is done by `dz_core::ground_parts`.
use crate::app::App;
use crate::i18n::{t, tf};
use crate::icons;
use crate::theme::{self, row, section};
use dz_core::edit::Change;
use dz_core::ground_parts::GroundPart;
use eframe::egui;

/// Holes shown in the list at most; the rest are counted.
const LISTED: usize = 30;

pub struct State {
    /// Metres of ground written round the hole.
    pub margin: f32,
    /// The touching hole cells, worked out again when the holes change.
    groups: Vec<Vec<[u32; 2]>>,
    groups_rev: Option<u32>,
    /// The chosen hole, and the chosen exported ground.
    hole: Option<usize>,
    part: Option<usize>,
    /// The list of exported ground as it was when an edit of a name began, for undo.
    before: Option<Vec<GroundPart>>,
}

impl Default for State {
    fn default() -> State {
        State { margin: 20.0, groups: Vec::new(), groups_rev: None, hole: None, part: None, before: None }
    }
}

/// The middle of the cells, in metres.
fn middle(cells: &[[u32; 2]], cell: f32) -> [f32; 2] {
    let n = cells.len().max(1) as f32;
    let s = cells.iter().fold([0.0f32; 2], |s, c| [s[0] + c[0] as f32 + 0.5, s[1] + c[1] as f32 + 0.5]);
    [s[0] / n * cell, s[1] / n * cell]
}

fn go_to(app: &mut App, at: [f32; 2], radius: f32) {
    crate::goto::fly_to(app, dz_core::goto::Spot { x: at[0], z: at[1], radius });
}

/// The section of the Holes tool.
pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let Some(d) = &app.doc else { return };
    if app.ground_parts.groups_rev != Some(d.world.holes_rev) {
        app.ground_parts.groups = dz_core::holes::groups(&d.world.holes);
        app.ground_parts.groups_rev = Some(d.world.holes_rev);
        app.ground_parts.hole = app.ground_parts.hole.filter(|h| *h < app.ground_parts.groups.len());
    }
    section(ui, &icons::with(icons::CUBE, &t("Ground for a 3D model")), true, |ui| {
        crate::panels::about(ui, &t("Export the ground round a hole, make a cave or the mouth of a tunnel on it in Blender, then put the finished model back in the same place."));
        row(ui, &t("Ground round the hole"), |ui| {
            ui.add(theme::ValueField::new(&mut app.ground_parts.margin, 2.0..=200.0).logarithmic(true).suffix(" m"));
        });
        holes_list(app, ui);
        parts_list(app, ui);
    });
}

fn holes_list(app: &mut App, ui: &mut egui::Ui) {
    let Some(d) = &app.doc else { return };
    let cell = d.world.height.cell;
    if app.ground_parts.groups.is_empty() {
        crate::panels::hint(ui, &t("Paint a hole first, then choose it here."));
        return;
    }
    ui.add_space(2.0);
    let mut chosen = None;
    for (k, g) in app.ground_parts.groups.iter().enumerate().take(LISTED) {
        let name = tf("Hole {0}", &[&(k + 1).to_string()]);
        if theme::list_row(ui, app.ground_parts.hole == Some(k), icons::GRID_FOUR, theme::pal().accent, name, &tf("{0} cells", &[&g.len().to_string()])).clicked() {
            chosen = Some(k);
        }
    }
    if app.ground_parts.groups.len() > LISTED {
        ui.weak(tf("and {0} more", &[&(app.ground_parts.groups.len() - LISTED).to_string()]));
    }
    if let Some(k) = chosen {
        app.ground_parts.hole = Some(k);
        let at = middle(&app.ground_parts.groups[k], cell);
        go_to(app, at, app.ground_parts.margin + 20.0);
    }
    ui.add_space(2.0);
    let enabled = app.ground_parts.hole.is_some();
    let button = egui::Button::new(icons::with(icons::EXPORT, &t("Export the ground (OBJ)...")));
    let resp = ui.add_enabled(enabled, button).on_hover_text(t("Writes the ground round the chosen hole as an OBJ with its picture, for Blender, and keeps where it came from."));
    if resp.clicked() {
        if let Some(cells) = app.ground_parts.hole.and_then(|k| app.ground_parts.groups.get(k)).cloned() {
            export_hole(app, &cells);
        }
    }
    if !enabled {
        crate::panels::hint(ui, &t("Click a hole in the list to choose it."));
    }
}

/// The work drive, when there is one.
fn root(app: &App) -> Option<std::path::PathBuf> {
    let r = app.settings.tools.work_drive.clone();
    r.is_dir().then_some(r)
}

fn export_hole(app: &mut App, cells: &[[u32; 2]]) {
    let Some(d) = &app.doc else { return };
    let w = &d.world;
    let n = (1..).find(|n| !w.ground_parts.iter().any(|p| p.name == format!("ground_{n}"))).unwrap_or(1);
    let Some(mut part) = GroundPart::round(w, cells, app.ground_parts.margin, &format!("ground_{n}")) else { return };
    let mut dialog = rfd::FileDialog::new().set_title(t("Choose a folder for the ground"));
    if let Some(start) = w.ground_parts.last().map(|p| p.folder.clone()).filter(|f| f.is_dir()).or_else(|| root(app).map(|r| r.join(&w.meta.map_id)).filter(|f| f.is_dir())) {
        dialog = dialog.set_directory(start);
    }
    let Some(folder) = dialog.pick_folder() else { return };
    part.folder = folder;
    write(app, part, None);
}

/// Exports the ground round the hole `cells` into `folder`, as the button does, without asking.
pub fn export_into(app: &mut App, cells: &[[u32; 2]], folder: std::path::PathBuf) {
    let Some(d) = &app.doc else { return };
    let name = format!("ground_{}", d.world.ground_parts.len() + 1);
    if let Some(mut part) = GroundPart::round(&d.world, cells, app.ground_parts.margin, &name) {
        part.folder = folder;
        write(app, part, None);
    }
}

/// Writes the files of `part`, and keeps it in the list (in place of number `at`).
fn write(app: &mut App, part: GroundPart, at: Option<usize>) {
    let root = root(app);
    let Some(d) = &mut app.doc else { return };
    match part.write(&d.world, root.as_deref()) {
        Ok(files) => {
            let before = d.world.ground_parts.clone();
            let i = match at {
                Some(i) if i < d.world.ground_parts.len() => {
                    d.world.ground_parts[i] = part.clone();
                    i
                }
                _ => {
                    d.world.ground_parts.push(part.clone());
                    d.world.ground_parts.len() - 1
                }
            };
            if before != d.world.ground_parts {
                d.history.push(t("Export the ground"), Change::GroundParts(before));
            }
            app.ground_parts.part = Some(i);
            let obj = files.first().map(|f| f.display().to_string()).unwrap_or_default();
            app.info(tf("The ground went into {0}", &[&obj]));
        }
        Err(e) => app.warn(tf("Could not export the ground: {0}", &[&format!("{e:#}")])),
    }
}

fn parts_list(app: &mut App, ui: &mut egui::Ui) {
    let Some(d) = &app.doc else { return };
    if d.world.ground_parts.is_empty() {
        return;
    }
    let cell = d.world.height.cell;
    ui.add_space(6.0);
    ui.label(egui::RichText::new(t("Exported ground")).strong());
    let mut chosen = None;
    for (i, p) in d.world.ground_parts.iter().enumerate() {
        let model = p.model.rsplit('\\').next().unwrap_or("").trim_end_matches(".p3d");
        let right = if model.is_empty() { t("no model yet") } else { model.to_string() };
        if theme::list_row(ui, app.ground_parts.part == Some(i), icons::CUBE, theme::pal().accent, p.name.clone(), &right).clicked() {
            chosen = Some(i);
        }
    }
    if let Some(i) = chosen {
        app.ground_parts.part = Some(i);
        let p = &d.world.ground_parts[i];
        let (lo, hi) = p.bounds(cell);
        let at = [((lo[0] + hi[0]) * 0.5) as f32, ((lo[1] + hi[1]) * 0.5) as f32];
        let radius = ((hi[0] - lo[0]).max(hi[1] - lo[1]) * 0.5) as f32;
        go_to(app, at, radius);
    }
    let Some(i) = app.ground_parts.part.filter(|i| app.doc.as_ref().is_some_and(|d| *i < d.world.ground_parts.len())) else {
        app.ground_parts.part = None;
        return;
    };
    ui.add_space(4.0);
    part_ui(app, ui, i);
}

/// The fields and buttons of the chosen exported ground.
fn part_ui(app: &mut App, ui: &mut egui::Ui, i: usize) {
    let thumbs = app.thumbs.handle();
    let selected = app.place.model.clone();
    let Some(d) = &mut app.doc else { return };
    let mut p = d.world.ground_parts[i].clone();
    row(ui, &t("Name"), |ui| {
        ui.add_sized([ui.available_width(), 22.0], egui::TextEdit::singleline(&mut p.name));
    });
    crate::slots::model_slot(ui, &t("Finished model"), &mut p.model, selected.as_deref(), &thumbs, None);
    let o = p.origin;
    ui.weak(tf("Origin: {0}, {1}, height {2} m", &[&format!("{:.2}", o[0]), &format!("{:.2}", o[2]), &format!("{:.2}", o[1])]));
    let edited = p != d.world.ground_parts[i];
    if edited {
        app.ground_parts.before.get_or_insert_with(|| d.world.ground_parts.clone());
        d.world.ground_parts[i] = p.clone();
    } else if !ui.ctx().wants_keyboard_input() {
        // A whole edit is one undo step.
        if let Some(before) = app.ground_parts.before.take().filter(|b| *b != d.world.ground_parts) {
            d.history.push(t("Edit the exported ground"), Change::GroundParts(before));
        }
    }
    let model = d.world.objects.models.iter().position(|m| !p.model.is_empty() && m.path.eq_ignore_ascii_case(&p.model)).map(|m| m as u32);
    let in_place = model.is_some_and(|m| d.world.objects.iter().any(|(_, o)| o.model == m && p.is_in_place(o)));
    ui.add_space(4.0);
    let (mut put, mut again, mut open, mut delete) = (false, false, false, false);
    theme::button_columns(ui, 2, |cols| {
        let tip = if p.model.is_empty() { t("Choose the model made from this ground first.") } else if in_place { t("The model already stands in its place.") } else { t("Puts the model where the ground came from, unturned and under the terrain.") };
        let w = cols[0].available_width();
        put = cols[0].add_enabled(!p.model.is_empty() && !in_place, egui::Button::new(icons::with(icons::MAP_PIN, &t("Put the model in place"))).min_size(egui::vec2(w, 24.0))).on_hover_text(&tip).on_disabled_hover_text(&tip).clicked();
        again = cols[1].add_sized([cols[1].available_width(), 24.0], egui::Button::new(icons::with(icons::ARROWS_CLOCKWISE, &t("Export again")))).on_hover_text(t("Writes the files again from the same place, with the holes and the ground as they are now.")).clicked();
    });
    theme::button_columns(ui, 2, |cols| {
        open = cols[0].add_sized([cols[0].available_width(), 24.0], egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Open the folder")))).clicked();
        delete = cols[1].add_sized([cols[1].available_width(), 24.0], egui::Button::new(icons::with(icons::TRASH, &t("Remove from the list")))).on_hover_text(t("The files and the model stay where they are.")).clicked();
    });
    if put {
        put_in_place(app, &p);
    }
    if again {
        write(app, p.clone(), Some(i));
    }
    if open {
        app.open_folder(&p.folder);
    }
    if delete {
        let Some(d) = &mut app.doc else { return };
        let before = d.world.ground_parts.clone();
        d.world.ground_parts.remove(i);
        d.history.push(t("Remove the exported ground"), Change::GroundParts(before));
        app.ground_parts.part = None;
    }
}

/// Places the finished model of `p` where its ground came from and selects it.
pub fn put_in_place(app: &mut App, p: &GroundPart) {
    if p.model.is_empty() {
        return;
    }
    let ids = app.merge_generated(&t("Put the model in place"), vec![p.model.clone()], vec![p.object(0)]);
    if !ids.is_empty() {
        app.selection = ids.into_iter().collect();
        app.selection_rev += 1;
    }
}
