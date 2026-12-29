//! Brush tips of the user's own: grey pictures kept in `%LOCALAPPDATA%\DZWorldEditor\brushes`.
use crate::i18n::{t, tf};
use eframe::egui;
use dz_core::edit::{BrushShape, Stamp};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Pictures larger than this are scaled down; a brush needs no more detail.
const MAX_SIDE: u32 = 256;
const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "tga", "webp"];

pub struct CustomBrush {
    pub name: String,
    pub path: PathBuf,
    pub stamp: Arc<Stamp>,
    preview: image::RgbaImage,
    thumb: Option<egui::TextureHandle>,
}

pub fn folder() -> PathBuf {
    crate::settings::data_dir().join("brushes")
}

pub fn load(path: &Path) -> Result<CustomBrush, String> {
    let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let img = if img.width().max(img.height()) > MAX_SIDE { img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle) } else { img };
    let la = img.to_luma_alpha8();
    let pixels: Vec<[u8; 2]> = la.pixels().map(|p| p.0).collect();
    let stamp = Stamp::from_luma_alpha(la.width() as usize, la.height() as usize, &pixels);
    // White on a dark tile, the way it works on the ground.
    let preview = image::RgbaImage::from_fn(la.width(), la.height(), |x, y| {
        let v = (stamp.data[(y * la.width() + x) as usize] * 255.0) as u8;
        image::Rgba([v.max(28), v.max(30), v.max(34), 255])
    });
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(CustomBrush { name, path: path.to_path_buf(), stamp: Arc::new(stamp), preview, thumb: None })
}

/// Every picture in the brush folder, by name.
pub fn load_all() -> Vec<CustomBrush> {
    let Ok(rd) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut out: Vec<CustomBrush> = rd.flatten().map(|e| e.path()).filter(|p| is_picture(p)).filter_map(|p| load(&p).ok()).collect();
    out.sort_by_key(|b| b.name.to_lowercase());
    out
}

fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|x| EXTENSIONS.contains(&x.to_string_lossy().to_lowercase().as_str()))
}

/// Prefix in `picture: Option<String>` for a built-in terrain stamp used as a brush tip.
pub const BUILTIN_STAMP_PREFIX: &str = "stamp:";
/// Prefix in `picture: Option<String>` for a user terrain stamp used as a brush tip.
pub const USER_STAMP_PREFIX: &str = "user_stamp:";

pub fn builtin_stamp_key(form: dz_core::terrain_stamps::StampForm) -> String {
    format!("{BUILTIN_STAMP_PREFIX}{}", form.name())
}

pub fn user_stamp_key(name: &str) -> String {
    format!("{USER_STAMP_PREFIX}{name}")
}

/// Ensures GPU preview textures are uploaded for all loaded custom brushes.
pub fn ensure_thumbs(ctx: &egui::Context, brushes: &mut [CustomBrush]) {
    for b in brushes.iter_mut() {
        b.thumb.get_or_insert_with(|| {
            let size = [b.preview.width() as usize, b.preview.height() as usize];
            ctx.load_texture(format!("brush-{}", b.path.display()), egui::ColorImage::from_rgba_unmultiplied(size, b.preview.as_raw()), egui::TextureOptions::LINEAR)
        });
    }
}

/// Preview texture id of a custom brush, once uploaded.
pub fn thumb_id(b: &CustomBrush) -> Option<egui::TextureId> {
    b.thumb.as_ref().map(|t| t.id())
}

/// The picture of a brush chosen by name.
pub fn stamp(brushes: &[CustomBrush], name: &Option<String>) -> Option<Arc<Stamp>> {
    let name = name.as_ref()?;
    brushes.iter().find(|b| &b.name == name).map(|b| b.stamp.clone())
}

/// Resolves a brush tip name: a custom brush picture, a built-in terrain stamp (`stamp:...`),
/// or a user terrain stamp (`user_stamp:...`).
pub fn resolve_stamp(brushes: &[CustomBrush], stamps: &crate::stamps_ui::StampTool, name: &Option<String>) -> Option<Arc<Stamp>> {
    let key = name.as_ref()?;
    if let Some(form_name) = key.strip_prefix(BUILTIN_STAMP_PREFIX) {
        let form = dz_core::terrain_stamps::StampForm::ALL.into_iter().find(|f| f.name() == form_name)?;
        return Some(Arc::new(dz_core::terrain_stamps::builtin(form).clone()));
    }
    if let Some(stamp_name) = key.strip_prefix(USER_STAMP_PREFIX) {
        return stamps.own.iter().find(|u| u.name == stamp_name).map(|u| Arc::new(u.stamp.clone()));
    }
    stamp(brushes, name)
}

/// Copies pictures into the brush folder; returns the name of the last one and any problems.
fn add(brushes: &mut Vec<CustomBrush>, files: Vec<PathBuf>) -> (Option<String>, Vec<String>) {
    let dir = folder();
    let mut problems = Vec::new();
    let mut last = None;
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return (None, vec![format!("{}: {e}", dir.display())]);
    }
    for f in files {
        let Some(file) = f.file_name() else { continue };
        let mut target = dir.join(file);
        // A brush of the same name is kept; the new one gets a number.
        let mut n = 2;
        while target.exists() && target != f {
            let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let ext = f.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            target = dir.join(format!("{stem} {n}.{ext}"));
            n += 1;
        }
        // Read first, so a file that is no picture is not copied.
        match load(&f) {
            Ok(_) => {}
            Err(e) => {
                problems.push(e);
                continue;
            }
        }
        if let Err(e) = std::fs::copy(&f, &target) {
            problems.push(format!("{}: {e}", target.display()));
            continue;
        }
        match load(&target) {
            Ok(b) => {
                last = Some(b.name.clone());
                brushes.retain(|x| x.name != b.name);
                brushes.push(b);
            }
            Err(e) => problems.push(e),
        }
    }
    brushes.sort_by_key(|b| b.name.to_lowercase());
    (last, problems)
}

/// What the user did in the row of brush tips.
pub enum TipAction {
    None,
    Problems(Vec<String>),
}

/// The built-in outlines and the user's pictures, with a button to add pictures.
#[allow(dead_code)]
pub fn tip_row(ui: &mut egui::Ui, brushes: &mut Vec<CustomBrush>, shape: &mut BrushShape, picture: &mut Option<String>) -> TipAction {
    use dz_core::edit::BrushShape as B;
    let mut action = TipAction::None;
    // The tips side by side in the value column of a row named Shape, all of one size.
    crate::theme::row(ui, &t("Shape"), |ui| { ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
        for (s, icon, name) in [(B::Circle, crate::tool_icons::Glyph::Circle, "Round"), (B::Square, crate::tool_icons::Glyph::Square, "Square"), (B::Diamond, crate::tool_icons::Glyph::Diamond, "Diamond")] {
            if crate::theme::choice(ui, picture.is_none() && *shape == s, t(name), |p, r, on| crate::tool_icons::draw(p, r, icon, on)).clicked() {
                *shape = s;
                *picture = None;
            }
        }
        let mut remove = None;
        for (i, b) in brushes.iter_mut().enumerate() {
            let tex = b.thumb.get_or_insert_with(|| {
                let size = [b.preview.width() as usize, b.preview.height() as usize];
                ui.ctx().load_texture(format!("brush-{}", b.path.display()), egui::ColorImage::from_rgba_unmultiplied(size, b.preview.as_raw()), egui::TextureOptions::LINEAR)
            });
            let id = tex.id();
            let chosen = picture.as_deref() == Some(b.name.as_str());
            let r = crate::theme::choice(ui, chosen, b.name.as_str(), |p, r, _| {
                let side = r.height() + 2.0;
                p.image(id, egui::Rect::from_center_size(r.center(), egui::vec2(side, side)), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            });
            if r.clicked() {
                *picture = Some(b.name.clone());
            }
            r.context_menu(|ui| {
                if ui.button(t("Remove brush")).on_hover_text(b.path.display().to_string()).clicked() {
                    remove = Some(i);
                    ui.close_menu();
                }
            });
        }
        if let Some(i) = remove {
            let b = brushes.remove(i);
            if picture.as_deref() == Some(b.name.as_str()) {
                *picture = None;
            }
            if let Err(e) = std::fs::remove_file(&b.path) {
                action = TipAction::Problems(vec![format!("{}: {e}", b.path.display())]);
            }
        }
        let add_tip = tf("Add your own brushes: grey pictures, white works fully, black not at all. They are copied to {0}", &[&folder().display().to_string()]);
        if crate::theme::choice(ui, false, add_tip, |p, r, _| { p.text(r.center(), egui::Align2::CENTER_CENTER, crate::icons::PLUS, egui::FontId::proportional(14.0), crate::theme::pal().text); }).clicked() {
            if let Some(files) = rfd::FileDialog::new().set_title(t("Choose brush pictures")).add_filter(t("Pictures"), &EXTENSIONS).pick_files() {
                let (last, problems) = add(brushes, files);
                if last.is_some() {
                    *picture = last;
                }
                if !problems.is_empty() {
                    action = TipAction::Problems(problems);
                }
            }
        }
    }); });
    action
}

/// The spray switch and its density.
#[allow(dead_code)]
pub fn spray_row(ui: &mut egui::Ui, on: &mut bool, density: &mut f32) {
    // A switch named Spray; while on, its density fills the rest of the row.
    crate::theme::row(ui, &t("Spray"), |ui| {
        let tip = t("Sprays scattered dots that fill in while the button is held, instead of covering the whole brush.");
        if crate::theme::choice(ui, *on, tip, |p, r, active| crate::tool_icons::draw(p, r, crate::tool_icons::Glyph::Spray, active)).clicked() { *on = !*on; }
        if *on {
            ui.add(crate::theme::ValueField::new(density, 0.01..=0.6).logarithmic(true).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|s| s.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0))).on_hover_text(t("Density"));
        }
    });
}

/// Compact single-row brush tip strip + spray toggle (+ inline density slider on the same row when spray is on).
pub fn tip_and_spray_bar(ui: &mut egui::Ui, brushes: &mut Vec<CustomBrush>, shape: &mut BrushShape, picture: &mut Option<String>, spray: &mut bool, density: &mut f32) -> TipAction {
    use dz_core::edit::BrushShape as B;
    let mut action = TipAction::None;
    let pal = crate::theme::pal();
    let plate = || egui::Frame::new()
        .fill(pal.plate)
        .stroke(egui::Stroke::new(1.0_f32, pal.plate_edge))
        .corner_radius(crate::theme::round().widget)
        .inner_margin(egui::Margin::same(2));
    let seg_btn = |ui: &mut egui::Ui, w: f32, active: bool, tip: String, draw: &dyn Fn(&egui::Painter, egui::Rect, bool)| -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 22.0), egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let fill = if active { pal.accent } else if resp.hovered() { pal.hover } else { egui::Color32::TRANSPARENT };
            if fill != egui::Color32::TRANSPARENT {
                p.rect_filled(rect, crate::theme::round().row as f32, fill);
            }
            draw(p, rect.shrink2(egui::vec2(5.0, 3.0)), active);
        }
        resp.on_hover_text(tip)
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        plate().show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (s, icon, name) in [(B::Circle, crate::tool_icons::Glyph::Circle, "Round"), (B::Square, crate::tool_icons::Glyph::Square, "Square"), (B::Diamond, crate::tool_icons::Glyph::Diamond, "Diamond")] {
                    let active = picture.is_none() && *shape == s;
                    if seg_btn(ui, 26.0, active, t(name), &|p, r, on| crate::tool_icons::draw(p, r, icon, on)).clicked() {
                        *shape = s;
                        *picture = None;
                    }
                }
                let add_tip = tf("Add your own brushes: grey pictures, white works fully, black not at all. They are copied to {0}", &[&folder().display().to_string()]);
                if seg_btn(ui, 22.0, false, add_tip, &|p, r, _| {
                    p.text(r.center(), egui::Align2::CENTER_CENTER, crate::icons::PLUS, egui::FontId::proportional(13.0), pal.text_dim);
                }).clicked() {
                    if let Some(files) = rfd::FileDialog::new().set_title(t("Choose brush pictures")).add_filter(t("Pictures"), &EXTENSIONS).pick_files() {
                        let (last, problems) = add(brushes, files);
                        if last.is_some() { *picture = last; }
                        if !problems.is_empty() { action = TipAction::Problems(problems); }
                    }
                }
            });
        });
        // Vertical separator matching prototype
        let (sep, _) = ui.allocate_exact_size(egui::vec2(1.0, 16.0), egui::Sense::hover());
        ui.painter().vline(sep.center().x, sep.y_range(), egui::Stroke::new(1.0_f32, pal.border));
        plate().show(ui, |ui| {
            let tip = t("Sprays scattered dots that fill in while the button is held, instead of covering the whole brush.");
            if seg_btn(ui, 26.0, *spray, tip, &|p, r, on| crate::tool_icons::draw(p, r, crate::tool_icons::Glyph::Spray, on)).clicked() {
                *spray = !*spray;
            }
        });
        if *spray {
            ui.spacing_mut().interact_size.y = 26.0;
            ui.add(
                crate::theme::ValueField::new(density, 0.01..=0.6)
                    .logarithmic(true)
                    .inline_label(t("Density"))
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                    .custom_parser(|s| s.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0)),
            ).on_hover_text(t("Density"));
        }
    });
    // Custom brush pictures appear in a neat strip below only when the user has added any.
    if !brushes.is_empty() {
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
            for (i, b) in brushes.iter_mut().enumerate() {
                let tex = b.thumb.get_or_insert_with(|| {
                    let size = [b.preview.width() as usize, b.preview.height() as usize];
                    ui.ctx().load_texture(format!("brush-{}", b.path.display()), egui::ColorImage::from_rgba_unmultiplied(size, b.preview.as_raw()), egui::TextureOptions::LINEAR)
                });
                let id = tex.id();
                let chosen = picture.as_deref() == Some(b.name.as_str());
                let r = crate::theme::choice(ui, chosen, b.name.as_str(), |p, r, _| {
                    let side = r.height() + 2.0;
                    p.image(id, egui::Rect::from_center_size(r.center(), egui::vec2(side, side)), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                });
                if r.clicked() { *picture = Some(b.name.clone()); }
                r.context_menu(|ui| {
                    if ui.button(t("Remove brush")).on_hover_text(b.path.display().to_string()).clicked() {
                        remove = Some(i);
                        ui.close_menu();
                    }
                });
            }
        });
        if let Some(i) = remove {
            let b = brushes.remove(i);
            if picture.as_deref() == Some(b.name.as_str()) { *picture = None; }
            if let Err(e) = std::fs::remove_file(&b.path) {
                action = TipAction::Problems(vec![format!("{}: {e}", b.path.display())]);
            }
        }
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_added_and_read_back() {
        let dir = std::env::temp_dir().join(format!("dzwe-brush-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("spot.png");
        image::GrayImage::from_fn(8, 8, |x, _| image::Luma([if x < 4 { 255 } else { 0 }])).save(&src).unwrap();
        let b = load(&src).unwrap();
        assert_eq!((b.stamp.width, b.stamp.height), (8, 8));
        assert!(b.stamp.sample(-0.5, 0.0) > 0.9 && b.stamp.sample(0.5, 0.0) < 0.1);
        assert!(!is_picture(&dir.join("notes.txt")));
        std::fs::remove_dir_all(&dir).ok();
    }
}
