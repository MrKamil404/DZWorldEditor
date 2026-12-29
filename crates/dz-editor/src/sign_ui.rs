//! Styles of the signs with the names of places (`dz_core::town_signs`): which one is chosen,
//! and the window that makes styles of one's own. Those are kept in the library as kits
//! (`dz_core::road_net::kit`, kind `sign`) and shown in the Content Browser beside the styles
//! everyone has.
use crate::app::{App, Dialog, Mode};
use crate::asset_browser::{Pick, Preview3d};
use crate::i18n::t;
use crate::theme::row;
use dz_core::road_net::kit;
use dz_core::town_signs::{self, OwnLook, SignLook, SignPictures, SignSettings};
use eframe::egui;
use forest_core::model3d::ModelMesh;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// How the browser names a style everyone has: `sign:<id>`; kits go by `kit:<file>`.
pub const SIGN: &str = "sign:";

/// The style as the settings name it, from what the browser calls it.
pub fn style_of(kind: &str) -> &str {
    kind.strip_prefix(SIGN).unwrap_or(kind)
}

/// The look a kit of the library gives the signs, with its pictures, if `style` names one.
fn look_of(style: &str) -> Option<OwnLook> {
    let file = kit::name_in(style)?;
    let bytes = std::fs::read(crate::kits_ui::library_dir().join(file)).ok()?;
    OwnLook::read(Arc::new(bytes)).ok()
}

/// The style as it is used now. A kit that is gone leaves it to the letters of the names.
pub fn style_now(app: &App) -> String {
    let style = &app.settings.town_signs.style;
    match kit::name_in(style) {
        Some(file) if !app.kits.library().iter().any(|(f, m)| f == file && m.sign.is_some()) => SignSettings::default().style,
        _ => style.clone(),
    }
}

/// The settings of the signs with the look of the chosen kit, to make signs with: it reads the
/// file of the kit.
pub fn settings(app: &App) -> SignSettings {
    let mut s = SignSettings { style: style_now(app), ..app.settings.town_signs.clone() };
    s.own = look_of(&s.style).map(Arc::new);
    if kit::name_in(&s.style).is_some() && s.own.is_none() {
        s.style = SignSettings::default().style;
    }
    s
}

/// What a style is called: `style` as the settings have it.
pub fn style_name(app: &App, style: &str) -> String {
    match kit::name_in(style) {
        Some(_) => crate::kits_ui::kind_name(app, style),
        None => t(town_signs::styles().into_iter().find(|s| s.0 == style).map_or("By the letters of the names", |s| s.1)),
    }
}

/// Takes a style for the signs of the map and shows the panel that makes them.
pub fn choose(app: &mut App, style: &str) {
    app.settings.town_signs.style = style.to_string();
    app.settings.save();
    app.mode = Mode::KeyPoints;
    app.status = crate::i18n::tf("Place-name signs will look like this: {0}", &[&style_name(app, style)]);
}

type Shown = (SignLook, SignPictures, String);

/// Whether the same signs were shown; pictures are the same when they are the same in memory.
fn same(a: &Shown, b: &Shown) -> bool {
    a.0 == b.0 && a.2 == b.2 && a.1.len() == b.1.len() && a.1.iter().zip(&b.1).all(|(x, y)| x.0 == y.0 && Arc::ptr_eq(x.1, y.1))
}

/// The style being made in the window.
#[derive(Default)]
pub struct Editor {
    name: String,
    /// The name on the signs that show it.
    text: String,
    look: SignLook,
    pictures: SignPictures,
    /// The library file being changed, if it is not a new style.
    editing: Option<String>,
    error: Option<String>,
    preview: Preview3d,
    /// What the shown signs were made of, and the ones being made.
    shown: Option<Shown>,
    job: Option<Receiver<Option<Arc<ModelMesh>>>>,
    made: u64,
}

/// Opens the window: for the kit `file` of the library, or for a new style that starts from
/// `style`.
pub fn open_window(app: &mut App, file: Option<&str>, style: &str) {
    let text = app.doc.as_ref().and_then(|d| town_signs::names(&d.world, &SignSettings::default(), app.shape.keypoint).into_iter().next()).unwrap_or_else(|| "Krypinki".into());
    let mut ed = Editor { text, ..Editor::default() };
    match file {
        Some(f) => {
            let Some((_, m)) = app.kits.library().into_iter().find(|(x, _)| x == f) else { return };
            ed.name = m.name;
            match look_of(&format!("{}{f}", kit::PREFIX)) {
                Some(own) => (ed.look, ed.pictures) = (own.look, own.pictures),
                None => ed.look = m.sign.unwrap_or_default(),
            }
            ed.editing = Some(f.to_string());
        }
        None => match look_of(style) {
            Some(own) => (ed.look, ed.pictures) = (own.look, own.pictures),
            None => ed.look = town_signs::looks().into_iter().find(|l| l.0 == style).map(|l| l.3).unwrap_or_default(),
        },
    }
    app.kits.signs = ed;
    app.dialog = Dialog::SignKit;
}

pub fn window(app: &mut App, ctx: &egui::Context, open: &mut bool) {
    let root = app.settings.tools.work_drive.clone();
    let db = app.db.clone();
    let mut save = false;
    crate::theme::PopupWindow::new(egui::Id::new("sign_kit"), &t("Style of place-name signs")).default_size([760.0, 560.0]).min_size([560.0, 400.0]).show(ctx, open, |ui| {
        let ed = &mut app.kits.signs;
        if let Some(mesh) = ed.job.as_ref().and_then(|j| j.try_recv().ok()) {
            ed.job = None;
            if let Some(m) = mesh {
                ed.made += 1;
                ed.preview.show_mesh(&format!("sign-kit:{}", ed.made), m);
            }
        }
        let now: Shown = (ed.look.clone(), ed.pictures.clone(), ed.text.clone());
        if ed.job.is_none() && !ed.shown.as_ref().is_some_and(|s| same(s, &now)) {
            let (tx, rx) = channel();
            let own = OwnLook { look: now.0.clone(), pictures: now.1.clone(), file: Default::default() };
            let (text, root, ctx) = (now.2.clone(), root.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(crate::models::pieces_mesh(&town_signs::sample("", Some(&own), Some(&text)), &root).map(Arc::new));
                ctx.request_repaint();
            });
            ed.shown = Some(now);
            ed.job = Some(rx);
        }
        ui.columns(2, |cols| {
            egui::ScrollArea::vertical().id_salt("sign_look").auto_shrink([false, false]).show(&mut cols[0], |ui| {
                row(ui, &t("Name"), |ui| { ui.add(egui::TextEdit::singleline(&mut ed.name).hint_text(t("My signs")).desired_width(ui.available_width())); });
                row(ui, &t("Shown with"), |ui| { ui.add(egui::TextEdit::singleline(&mut ed.text).desired_width(ui.available_width())).on_hover_text(t("A name to see the style with. It is not kept.")); });
                row(ui, &t("Start from"), |ui| {
                    egui::ComboBox::from_id_salt("sign_from").width(ui.available_width()).selected_text(t("Choose a style...")).show_ui(ui, |ui| {
                        for (_, name, _, look) in town_signs::looks() {
                            if ui.selectable_label(false, t(name)).clicked() {
                                ed.look = look;
                                ed.pictures.clear();
                            }
                        }
                    });
                });
                look_rows(ui, &mut ed.look);
                picture_rows(ui, ed);
                ui.add_space(6.0);
                if let Some(e) = &ed.error {
                    ui.colored_label(crate::theme::pal().warn, crate::icons::with(crate::icons::WARNING, e));
                }
                save = ui.add_enabled(!ed.name.trim().is_empty(), egui::Button::new(crate::icons::with(crate::icons::FLOPPY_DISK, &t("Save to the library")))).on_disabled_hover_text(t("Give the style a name first.")).clicked();
            });
            let ui = &mut cols[1];
            if ed.made > 0 {
                ed.preview.view(ui, &format!("sign-kit:{}", ed.made), &db, None);
            }
            ui.weak(t("Above the sign for those who come in, below the one for those who leave."));
        });
    });
    if save {
        self::save(app);
    }
}

/// The pictures of the style: what is on the board, its back and its posts.
fn picture_rows(ui: &mut egui::Ui, ed: &mut Editor) {
    crate::theme::subsection(ui, &t("Pictures"), true, |ui| {
        ui.weak(t("The name is written over the picture of the front. Without pictures the sign is painted in the colours above."));
        for (role, name) in town_signs::PICTURES {
            row(ui, &t(name), |ui| {
                if ui.button(t("Choose...")).clicked() {
                    if let Some(f) = rfd::FileDialog::new().add_filter("Image", &["png", "tga", "jpg", "bmp", "tif", "paa"]).pick_file() {
                        match town_signs::read_picture(&f) {
                            Ok(i) => {
                                ed.pictures.insert(role.to_string(), i);
                                ed.error = None;
                            }
                            Err(e) => ed.error = Some(format!("{e:#}")),
                        }
                    }
                }
                if let Some(i) = ed.pictures.get(role).map(|i| format!("{} × {}", i.width, i.height)) {
                    ui.weak(i);
                    if ui.small_button(crate::icons::X).on_hover_text(t("Remove the picture")).clicked() { ed.pictures.remove(role); }
                }
            });
        }
        if ed.pictures.contains_key("normal") {
            crate::theme::check_row(ui, &mut ed.look.normal_directx, t("Normal maps made for DirectX (Unreal)"));
        }
    });
}

fn look_rows(ui: &mut egui::Ui, l: &mut SignLook) {
    let metres = |ui: &mut egui::Ui, label: String, v: &mut f32, r: std::ops::RangeInclusive<f32>, step: f64| {
        crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, r).step_by(step).suffix(" m"));
    };
    crate::theme::subsection(ui, &t("Colours"), true, |ui| {
        row(ui, &t("Board"), |ui| { ui.color_edit_button_srgb(&mut l.board); });
        row(ui, &t("Letters"), |ui| { ui.color_edit_button_srgb(&mut l.letters); });
        row(ui, &t("Border"), |ui| { ui.color_edit_button_srgb(&mut l.border); });
        row(ui, &t("Bar across the name"), |ui| { ui.color_edit_button_srgb(&mut l.bar); });
        crate::theme::slider_field(ui, &t("Wear"), crate::theme::ValueField::new(&mut l.wear, 0.0..=1.0).step_by(0.05));
    });
    crate::theme::subsection(ui, &t("Letters"), true, |ui| {
        row(ui, &t("Font"), |ui| {
            egui::ComboBox::from_id_salt("sign_font").width(ui.available_width()).selected_text(l.font.clone()).show_ui(ui, |ui| {
                for (name, _) in dz_core::map2d::system_fonts() { ui.selectable_value(&mut l.font, name.clone(), name); }
            });
        });
        crate::theme::slider_field(ui, &t("Size"), crate::theme::ValueField::new(&mut l.size, 0.1..=0.8).step_by(0.02)).on_hover_text(t("Height of the capitals as a share of the height of the board."));
        crate::theme::check_row(ui, &mut l.capitals, t("All in capitals"));
    });
    crate::theme::subsection(ui, &t("Board"), true, |ui| {
        metres(ui, t("Height"), &mut l.height, 0.2..=1.5, 0.05);
        metres(ui, t("Length"), &mut l.width, 0.4..=3.2, 0.1);
        crate::theme::check_row(ui, &mut l.fit, t("Longer for long names")).on_hover_text(t("Off, long names are written in narrower letters."));
        metres(ui, t("Round corners"), &mut l.corner, 0.0..=0.3, 0.01);
        metres(ui, t("Width of the border"), &mut l.edge, 0.0..=0.2, 0.005);
        metres(ui, t("Border from the edge"), &mut l.inset, 0.0..=0.2, 0.005);
        metres(ui, t("Thickness"), &mut l.thick, 0.003..=0.2, 0.005);
        metres(ui, t("Height over the ground"), &mut l.under, 0.3..=4.0, 0.05);
        let mut two = l.posts != 1;
        crate::theme::check_row(ui, &mut two, t("Two posts"));
        l.posts = if two { 2 } else { 1 };
        metres(ui, t("Thickness of the posts"), &mut l.post, 0.02..=0.3, 0.005);
        crate::theme::check_row(ui, &mut l.square_posts, t("Square posts"));
    });
}

/// Saves the style of the window to the library, in place of the one it was opened from.
fn save(app: &mut App) {
    let ed = &mut app.kits.signs;
    let dir = crate::kits_ui::library_dir();
    match kit::save_to_library(&kit::Kit::of_signs(&ed.name, ed.look.clone(), &ed.pictures), &dir) {
        Ok(file) => {
            ed.error = None;
            let old = ed.editing.replace(file.clone()).filter(|o| *o != file);
            let kind = format!("{}{file}", kit::PREFIX);
            if let Some(old) = old {
                let _ = std::fs::remove_file(dir.join(&old));
                if app.settings.town_signs.style == format!("{}{old}", kit::PREFIX) {
                    app.settings.town_signs.style = kind.clone();
                    app.settings.save();
                }
            }
            app.kits.reread();
            app.browser.selected = vec![Pick::Bridge(kind)];
            app.status = t("The style was saved to the library.");
        }
        Err(e) => ed.error = Some(format!("{e:#}")),
    }
}

/// Saves a style named `name` as the window has it (for scripts).
pub fn save_as(app: &mut App, name: &str) {
    app.kits.signs.name = name.to_string();
    save(app);
    eprintln!("KIT saved {:?}", app.kits.signs.editing);
}
