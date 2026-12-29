//! Terrain stamps in the editor: the forms that come with it and the user's own, kept as grey
//! pictures in `%LOCALAPPDATA%\DZWorldEditor\stamps` (as brushes are in `brushes`), with a
//! `.json` beside a picture for the size and height it is laid with. A click on a stamp and
//! then on the map lays it as a terrain modifier.
use crate::app::App;
use crate::i18n::{t, tf};
use crate::icons;
use dz_core::edit::Stamp;
use dz_core::terrain_stamps::{self, StampForm, StampInfo};
use dz_core::world::{ModMode, ModShape, TerrainModifier};
use eframe::egui;
use std::path::{Path, PathBuf};

const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "tga", "tif"];

pub struct UserStamp {
    pub name: String,
    pub path: PathBuf,
    pub stamp: Stamp,
    pub info: StampInfo,
}

/// The stamp a click on the map lays next.
#[derive(Clone, Copy, PartialEq)]
pub enum StampPick {
    Form(StampForm),
    Own(usize),
}

#[derive(Default)]
pub struct StampTool {
    pub own: Vec<UserStamp>,
    loaded: bool,
    pub armed: Option<StampPick>,
    /// When true, clicking a stamp selects it as the Sculpt brush tip instead of arming a terrain modifier.
    pub as_brush: bool,
    thumbs: std::collections::HashMap<String, egui::TextureHandle>,
}

/// Loads user stamps from disk once and ensures thumbnail textures exist for all built-in and user stamps.
pub fn ensure_loaded_with_thumbs(ctx: &egui::Context, stamps: &mut StampTool) {
    if !stamps.loaded {
        stamps.own = load_all();
        stamps.loaded = true;
    }
    for form in StampForm::ALL {
        let _ = thumb(ctx, &mut stamps.thumbs, form.name(), terrain_stamps::builtin(form));
    }
    for k in 0..stamps.own.len() {
        let key = format!("own_{}", stamps.own[k].path.display());
        let _ = thumb(ctx, &mut stamps.thumbs, &key, &stamps.own[k].stamp);
    }
}

/// Cached thumbnail texture ids for all built-in and user stamps: `(brush_key, display_name, texture_id)`.
pub fn brush_stamp_previews(stamps: &StampTool) -> Vec<(String, String, egui::TextureId)> {
    let mut out = Vec::with_capacity(StampForm::ALL.len() + stamps.own.len());
    for form in StampForm::ALL {
        if let Some(t) = stamps.thumbs.get(form.name()) {
            out.push((crate::brushes::builtin_stamp_key(form), crate::i18n::t(form.name()), t.id()));
        }
    }
    for u in &stamps.own {
        let key = format!("own_{}", u.path.display());
        if let Some(t) = stamps.thumbs.get(&key) {
            out.push((crate::brushes::user_stamp_key(&u.name), u.name.clone(), t.id()));
        }
    }
    out
}

pub fn folder() -> PathBuf {
    crate::settings::data_dir().join("stamps")
}

fn info_path(picture: &Path) -> PathBuf {
    picture.with_extension("json")
}

fn load(path: &Path) -> Option<UserStamp> {
    let stamp = terrain_stamps::from_picture(path).ok()?;
    let info = std::fs::read(info_path(path)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let name = path.file_stem()?.to_string_lossy().into_owned();
    Some(UserStamp { name, path: path.to_path_buf(), stamp, info })
}

fn load_all() -> Vec<UserStamp> {
    let Ok(rd) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut out: Vec<UserStamp> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| EXTENSIONS.contains(&x.to_string_lossy().to_lowercase().as_str()))).filter_map(|p| load(&p)).collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

/// A small picture of a stamp: light high, dark low.
fn thumb(ctx: &egui::Context, cache: &mut std::collections::HashMap<String, egui::TextureHandle>, key: &str, stamp: &Stamp) -> egui::TextureHandle {
    if let Some(t) = cache.get(key) {
        return t.clone();
    }
    const N: usize = 48;
    let mut px = Vec::with_capacity(N * N);
    for y in 0..N {
        for x in 0..N {
            let v = stamp.sample((x as f32 + 0.5) / N as f32 * 2.0 - 1.0, (y as f32 + 0.5) / N as f32 * 2.0 - 1.0);
            let g = ((v * 0.5 + 0.5) * 230.0 + 15.0) as u8;
            px.push(egui::Color32::from_rgb(g, (g as f32 * 0.95) as u8, (g as f32 * 0.85) as u8));
        }
    }
    let tex = ctx.load_texture(format!("stamp_{key}"), egui::ColorImage { size: [N, N], pixels: px }, egui::TextureOptions::LINEAR);
    cache.insert(key.to_string(), tex.clone());
    tex
}

/// Paints a single stamp tile matching the Surface layers tile style.
fn stamp_tile(ui: &mut egui::Ui, tex: &egui::TextureHandle, name: &str, tip: String, side: f32, active: bool) -> bool {
    use crate::theme;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side + 8.0, side + 22.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if active {
            theme::pal().accent_soft
        } else if resp.hovered() {
            theme::pal().hover
        } else {
            theme::pal().tile
        };
        p.rect_filled(rect, 3.0, bg);
        if active {
            p.rect_stroke(rect, 3.0, egui::Stroke::new(1.0_f32, theme::pal().accent), egui::StrokeKind::Inside);
        }
        let art = egui::Rect::from_min_size(rect.min + egui::vec2(4.0, 4.0), egui::vec2(side, side));
        p.image(tex.id(), art, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        p.rect_stroke(art, 2.0, egui::Stroke::new(1.0_f32, egui::Color32::from_black_alpha(110)), egui::StrokeKind::Inside);
        let mut job = egui::text::LayoutJob::simple_singleline(
            name.to_string(),
            egui::FontId::proportional(11.0),
            if active { theme::pal().text_bright } else { theme::pal().text },
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 6.0).max(16.0));
        let galley = p.layout_job(job);
        p.galley(egui::pos2(rect.center().x - galley.size().x * 0.5, rect.bottom() - 9.0 - galley.size().y * 0.5), galley, theme::pal().text);
    }
    resp.on_hover_text(tip).clicked()
}

/// Computes a responsive square thumbnail side so tiles fill the available width without overflowing.
fn responsive_tile_side(avail_width: f32) -> f32 {
    const GAP: f32 = 4.0;
    const PAD: f32 = 8.0;
    let w = avail_width.max(64.0);
    let per_row = ((w + GAP) / 68.0).floor().max(1.0);
    let tile_w = ((w + GAP) / per_row - GAP).floor();
    (tile_w - PAD).clamp(44.0, 74.0)
}

/// The stamps section of the Sculpt tab.
pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    use crate::theme;
    if !app.stamps.loaded {
        app.stamps.own = load_all();
        app.stamps.loaded = true;
    }
    let pal = theme::pal();
    let own_count = app.stamps.own.len();
    let tab_id = ui.make_persistent_id("stamps_active_tab");
    let mut show_own: bool = ui.data(|d| d.get_temp(tab_id).unwrap_or(false));
    let fold_id = ui.make_persistent_id("stamps_section_open");
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), fold_id, true);

    // Custom header bar with inline icon actions (+ Add pictures, Open folder, Keep polygon terrain)
    {
        let rect = ui.available_rect_before_wrap();
        let (bar, _) = ui.allocate_exact_size(egui::vec2(rect.width(), 26.0), egui::Sense::hover());
        let clip = ui.clip_rect();
        let wide = if bar.left() - clip.left() <= 10.0 && clip.right() - bar.right() <= 10.0 { egui::Rect::from_x_y_ranges(clip.x_range(), bar.y_range()) } else { bar };
        let p = ui.painter();
        p.rect_filled(wide, 0.0, pal.section);
        p.hline(wide.x_range(), bar.top(), egui::Stroke::new(1.0_f32, pal.strip));
        p.hline(wide.x_range(), bar.bottom() - 0.5, egui::Stroke::new(1.0_f32, pal.strip));

        let left_rect = egui::Rect::from_min_max(bar.min, egui::pos2(bar.right() - 78.0, bar.bottom()));
        let fold_resp = ui.interact(left_rect, fold_id.with("bar"), egui::Sense::click());
        let c = egui::pos2(bar.left() + 11.0, bar.center().y);
        let arrow = if state.is_open() { vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(4.0, -2.0), c + egui::vec2(0.0, 3.0)] } else { vec![c + egui::vec2(-2.0, -4.0), c + egui::vec2(3.0, 0.0), c + egui::vec2(-2.0, 4.0)] };
        p.add(egui::Shape::convex_polygon(arrow, pal.text_dim, egui::Stroke::NONE));
        p.text(egui::pos2(bar.left() + 21.0, bar.center().y), egui::Align2::LEFT_CENTER, icons::with(icons::STAMP, &t("Terrain stamps")), icons::strong(13.0), pal.text_bright);
        if fold_resp.clicked() { state.toggle(ui); }

        let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(egui::vec2(6.0, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        right_ui.spacing_mut().item_spacing.x = 2.0;
        let icon_btn = |ui: &mut egui::Ui, ic: &str, tip: String| -> bool {
            let b = egui::Button::new(egui::RichText::new(ic).size(12.5).color(pal.text_dim))
                .fill(egui::Color32::TRANSPARENT)
                .stroke(egui::Stroke::NONE)
                .min_size(egui::vec2(22.0, 20.0));
            ui.add(b).on_hover_text(tip).clicked()
        };
        if icon_btn(&mut right_ui, icons::FLOPPY_DISK, format!("{}\n{}", t("Keep the terrain of the selected polygon"), t("Saves the ground inside the square round the selected polygon as a stamp of your own."))) {
            keep_terrain(app);
        }
        if icon_btn(&mut right_ui, icons::FOLDER_OPEN, t("Open folder")) {
            let _ = std::fs::create_dir_all(folder());
            app.open_folder(&folder());
        }
        if icon_btn(&mut right_ui, icons::PLUS, t("Add pictures…")) {
            add_pictures(app);
        }
    }

    state.show_body_unindented(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 8 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            // Compact row: [Forms (14) | Yours (N)] on left + [Mod. | Brush] on right
            ui.horizontal(|ui| {
                egui::Frame::new().fill(pal.plate).stroke(egui::Stroke::new(1.0_f32, pal.plate_edge)).corner_radius(theme::round().widget).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.horizontal(|ui| {
                        let f_lbl = format!("{} ({})", t("Forms"), StampForm::ALL.len());
                        let fb = egui::Button::new(egui::RichText::new(f_lbl).size(11.0).color(if !show_own { pal.toggle_on_text } else { pal.text }))
                            .fill(if !show_own { pal.toggle_on } else { egui::Color32::TRANSPARENT })
                            .stroke(egui::Stroke::NONE)
                            .min_size(egui::vec2(0.0, 20.0));
                        if ui.add(fb).clicked() { show_own = false; }
                        let o_lbl = format!("{} ({own_count})", t("Yours"));
                        let ob = egui::Button::new(egui::RichText::new(o_lbl).size(11.0).color(if show_own { pal.toggle_on_text } else { pal.text }))
                            .fill(if show_own { pal.toggle_on } else { egui::Color32::TRANSPARENT })
                            .stroke(egui::Stroke::NONE)
                            .min_size(egui::vec2(0.0, 20.0));
                        if ui.add(ob).clicked() { show_own = true; }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut as_brush = app.stamps.as_brush;
                    egui::Frame::new().fill(pal.plate).stroke(egui::Stroke::new(1.0_f32, pal.plate_edge)).corner_radius(theme::round().widget).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.horizontal(|ui| {
                            let mb = egui::Button::new(egui::RichText::new(t("Mod.")).size(10.5).color(if !as_brush { pal.on_accent } else { pal.text }))
                                .fill(if !as_brush { pal.accent } else { egui::Color32::TRANSPARENT })
                                .stroke(egui::Stroke::NONE)
                                .min_size(egui::vec2(0.0, 20.0));
                            if ui.add(mb).on_hover_text(t("Click a stamp, then on the map, to lay it as a movable terrain modifier.")).clicked() { as_brush = false; }
                            let bb = egui::Button::new(egui::RichText::new(t("Brush")).size(10.5).color(if as_brush { pal.on_accent } else { pal.text }))
                                .fill(if as_brush { pal.accent } else { egui::Color32::TRANSPARENT })
                                .stroke(egui::Stroke::NONE)
                                .min_size(egui::vec2(0.0, 20.0));
                            if ui.add(bb).on_hover_text(t("Click a stamp to use it as the sculpt brush tip.")).clicked() { as_brush = true; }
                        });
                    });
                    if as_brush != app.stamps.as_brush {
                        app.stamps.as_brush = as_brush;
                        if as_brush {
                            if let Some(armed) = app.stamps.armed.take() {
                                app.sculpt.picture = match armed {
                                    StampPick::Form(f) => Some(crate::brushes::builtin_stamp_key(f)),
                                    StampPick::Own(k) => app.stamps.own.get(k).map(|u| crate::brushes::user_stamp_key(&u.name)),
                                };
                            }
                        }
                    }
                });
            });
            ui.data_mut(|d| d.insert_temp(tab_id, show_own));

            let ctx = ui.ctx().clone();
            let mut chosen = None;
            if !show_own {
                let side = responsive_tile_side(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    for form in StampForm::ALL {
                        let tex = thumb(&ctx, &mut app.stamps.thumbs, form.name(), terrain_stamps::builtin(form));
                        let (sz, h) = form.defaults();
                        let label = t(form.name());
                        let tip = format!("{label}\n{sz:.0} m · {h:+.0} m");
                        let active = if app.stamps.as_brush {
                            app.sculpt.picture.as_deref() == Some(crate::brushes::builtin_stamp_key(form).as_str())
                        } else {
                            app.stamps.armed == Some(StampPick::Form(form))
                        };
                        if stamp_tile(ui, &tex, &label, tip, side, active) {
                            chosen = Some(StampPick::Form(form));
                        }
                    }
                });
            } else {
                let search_id = ui.make_persistent_id("stamps_search");
                let mut query: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
                if own_count > 8 {
                    let w = ui.available_width();
                    theme::search_field(ui, &mut query, &t("Search..."), w);
                    ui.data_mut(|d| d.insert_temp(search_id, query.clone()));
                } else if !query.is_empty() {
                    query.clear();
                    ui.data_mut(|d| d.insert_temp(search_id, query.clone()));
                }
                if own_count == 0 {
                    theme::card(ui, pal.border, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(t("None yet: add grey pictures (white high, black low), or keep a piece of the terrain.")).small().color(pal.text_dim)).wrap());
                    });
                } else {
                    let needle = query.trim().to_ascii_lowercase();
                    let own_side = responsive_tile_side((ui.available_width() - 12.0).max(64.0));
                    egui::ScrollArea::vertical().id_salt("user_stamps").max_height(210.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                            for k in 0..app.stamps.own.len() {
                                let name = app.stamps.own[k].name.clone();
                                if !needle.is_empty() && !name.to_ascii_lowercase().contains(&needle) {
                                    continue;
                                }
                                let key = format!("own_{}", app.stamps.own[k].path.display());
                                let (sz, h) = (app.stamps.own[k].info.size, app.stamps.own[k].info.height);
                                let tex = thumb(&ctx, &mut app.stamps.thumbs, &key, &app.stamps.own[k].stamp);
                                let tip = format!("{name}\n{sz:.0} m · {h:+.0} m");
                                let active = if app.stamps.as_brush {
                                    app.sculpt.picture.as_deref() == Some(crate::brushes::user_stamp_key(&name).as_str())
                                } else {
                                    app.stamps.armed == Some(StampPick::Own(k))
                                };
                                if stamp_tile(ui, &tex, &name, tip, own_side, active) {
                                    chosen = Some(StampPick::Own(k));
                                }
                            }
                        });
                    });
                }
            }

            if let Some(c) = chosen {
                if app.stamps.as_brush {
                    let key = match c {
                        StampPick::Form(f) => Some(crate::brushes::builtin_stamp_key(f)),
                        StampPick::Own(k) => app.stamps.own.get(k).map(|u| crate::brushes::user_stamp_key(&u.name)),
                    };
                    app.sculpt.picture = if app.sculpt.picture == key { None } else { key };
                    app.stamps.armed = None;
                } else {
                    app.stamps.armed = if app.stamps.armed == Some(c) { None } else { Some(c) };
                }
            }
            if app.stamps.armed.is_some() {
                theme::card(ui, pal.warn.gamma_multiply(0.75), |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(pal.warn, icons::STAMP);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(icons::X).frame(false).min_size(egui::vec2(20.0, 20.0))).on_hover_text(t("Cancel")).clicked() {
                                app.stamps.armed = None;
                            }
                            ui.add(egui::Label::new(egui::RichText::new(t("Click on the map to lay the stamp; Esc cancels.")).small().color(pal.warn)).wrap());
                        });
                    });
                });
            }
        });
    });
}

fn add_pictures(app: &mut App) {
    let Some(files) = rfd::FileDialog::new().add_filter("Image", &EXTENSIONS).pick_files() else { return };
    let dir = folder();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        app.warn(format!("{e:#}"));
        return;
    }
    for f in files {
        let Some(name) = f.file_name() else { continue };
        if let Err(e) = std::fs::copy(&f, dir.join(name)) {
            app.warn(format!("{}: {e}", f.display()));
        }
    }
    reload(app);
}

fn reload(app: &mut App) {
    app.stamps.own = load_all();
    app.stamps.thumbs.retain(|k, _| !k.starts_with("own_"));
    app.stamps.armed = None;
}

/// Saves the ground of the square round the first selected polygon as a stamp of the user's.
fn keep_terrain(app: &mut App) {
    let Some(d) = &app.doc else { return };
    let poly = app.shape.selection.iter().filter_map(|(l, s)| d.world.shape_layers.get(*l)?.shapes.get(*s)).find(|s| s.kind == dz_core::shapes::ShapeKind::Polygon);
    let Some(poly) = poly else {
        app.warn(t("Select a polygon in the Shapes tool round the ground to keep"));
        return;
    };
    let b = poly.points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let size = (b[2] - b[0]).max(b[3] - b[1]).max(4.0);
    let (x, z) = ((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
    let (stamp, height) = terrain_stamps::from_terrain(&d.world.height, x, z, size, 0.0);
    let dir = folder();
    let _ = std::fs::create_dir_all(&dir);
    let n = (1..).find(|n| !dir.join(format!("{} {n}.png", t("Terrain"))).exists()).unwrap_or(1);
    let path = dir.join(format!("{} {n}.png", t("Terrain")));
    let info = StampInfo { size, height };
    let saved = terrain_stamps::to_png16(&stamp, &path).and_then(|_| Ok(std::fs::write(info_path(&path), serde_json::to_vec_pretty(&info)?)?));
    match saved {
        Ok(()) => {
            reload(app);
            app.info(tf("Kept as the stamp {0}", &[&path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()]));
        }
        Err(e) => app.warn(format!("{e:#}")),
    }
}

/// The name, raster, size and height of the stamp to lay.
fn picked(app: &App, pick: StampPick) -> Option<(String, Stamp, f32, f32)> {
    match pick {
        StampPick::Form(f) => {
            let (size, height) = f.defaults();
            Some((t(f.name()), terrain_stamps::builtin(f).clone(), size, height))
        }
        StampPick::Own(k) => app.stamps.own.get(k).map(|s| (s.name.clone(), s.stamp.clone(), s.info.size, s.info.height)),
    }
}

/// The side of the armed stamp, for the outline under the cursor.
pub fn armed_size(app: &App) -> Option<f32> {
    picked(app, app.stamps.armed?).map(|p| p.2)
}

/// Lays the armed stamp at a point of the map, as one undo step.
pub fn lay(app: &mut App, x: f32, z: f32) {
    let Some(pick) = app.stamps.armed else { return };
    let Some((name, stamp, size, height)) = picked(app, pick) else { return };
    let Some(doc) = app.doc.as_mut() else { return };
    let id = doc.world.new_modifier_id();
    let m = TerrainModifier { id, name, enabled: true, x, z, yaw: 0.0, shape: ModShape::Stamp { stamp, size, height }, mode: ModMode::Offset, target: None, amount: 0.0, falloff: 0.0, attached: None, follow: false };
    let reach = m.reach();
    app.set_modifiers(&t("Lay a terrain stamp"), |list| list.push(m));
    app.select_one_modifier(id);
    // Roads over it follow the new ground.
    app.regrade_routes_in([x - reach, z - reach, x + reach, z + reach]);
}

/// The size, height and turn of a stamp, in the details of its modifier.
pub fn details(ui: &mut egui::Ui, size: &mut f32, height: &mut f32, yaw: &mut f32) {
    crate::theme::slider_field(ui, &t("Size m"), crate::theme::ValueField::new(size, 4.0..=4000.0).logarithmic(true));
    crate::theme::slider_field(ui, &t("Height m"), crate::theme::ValueField::new(height, -300.0..=300.0)).on_hover_text(t("How high the highest part of the stamp rises; less than 0 turns it upside down."));
    crate::theme::slider_field(ui, &t("Turn"), crate::theme::ValueField::new(yaw, -180.0..=180.0).suffix("°"));
}
