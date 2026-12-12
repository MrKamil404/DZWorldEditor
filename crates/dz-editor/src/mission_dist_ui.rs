//! Loot distribution analyzer & map overlay (`Tab::Distribution`).

use super::*;
use dz_core::mission::dist::{self, DistLayer, DistReport};

pub fn layer_label(layer: DistLayer) -> String {
    match layer {
        DistLayer::Buildings => t("Buildings"),
        DistLayer::EventObjects => t("Event objects"),
        DistLayer::EventChild => t("Event children"),
        DistLayer::Infected => t("Infected"),
        DistLayer::Clusters => t("Clusters"),
        DistLayer::Dispatch => t("Dispatch"),
        DistLayer::Containers => t("Containers"),
    }
}

pub fn layer_color(layer: DistLayer) -> Color32 {
    match layer {
        DistLayer::Buildings => Color32::from_rgb(70, 210, 125),
        DistLayer::EventObjects => Color32::from_rgb(245, 190, 65),
        DistLayer::EventChild => Color32::from_rgb(245, 115, 55),
        DistLayer::Infected => Color32::from_rgb(230, 70, 85),
        DistLayer::Clusters => Color32::from_rgb(70, 200, 235),
        DistLayer::Dispatch => Color32::from_rgb(185, 125, 240),
        DistLayer::Containers => Color32::from_rgb(175, 195, 215),
    }
}

/// Keeps the GPU terrain loot distribution heatmap texture synced when enabled.
pub fn sync_heatmap(app: &mut App) {
    let want = app.mission.dist_overlay && app.mission.dist_heatmap;
    let r = rev(app);
    let next_key = want.then(|| {
        app.mission.dist_report.as_ref().map(|rep| {
            (r, rep.type_name.clone(), app.mission.dist_layers, app.mission.dist_tiers)
        })
    }).flatten();
    if app.mission.dist_heat_key == next_key {
        return;
    }
    match (&next_key, &app.mission.dist_report) {
        (Some(_), Some(rep)) => {
            let (cols, rows, data) = rep.heatmap_u8(&app.mission.dist_layers, app.mission.dist_tiers);
            app.renderer.lock().unwrap().set_loot_heat(cols, rows, data);
        }
        _ => {
            app.renderer.lock().unwrap().set_loot_heat(0, 0, Vec::new());
        }
    }
    app.mission.dist_heat_key = next_key;
}

/// Computes distribution for `type_name`, switches to `Tab::Distribution`, and turns on the overlay.
pub fn open_for_type(app: &mut App, type_name: &str) {
    app.mission.dist_type = type_name.to_string();
    recompute(app);
    app.mission.dist_overlay = true;
    app.mission.tab = Tab::Distribution;
    app.mission.open = true;
}

pub fn recompute(app: &mut App) {
    let name = app.mission.dist_type.trim().to_string();
    let Some(doc) = &app.doc else { return };
    let Some(m) = doc.world.mission.as_deref() else { return };
    if name.is_empty() {
        app.mission.dist_report = None;
        app.mission.dist_heat_key = None;
        return;
    }
    let size = doc.world.meta.size_m();
    let rep = dist::compute_distribution(m, &name, size);
    app.mission.dist_report = Some(rep);
    app.mission.dist_heat_key = None;
    app.mission.dist_focus_pos = None;
    app.mission.dist_focus_idx = 0;
}

/// Draws loot spawn markers and infected zones over the 2D/3D map view (the smooth 100 m
/// heatmap itself is drawn on the terrain in the GPU terrain shader, matching `Shading::Density`).
pub fn draw_overlay(app: &App, painter: &egui::Painter, v: &crate::camera::View) {
    if !app.mission.dist_overlay || !app.mission.dist_markers {
        return;
    }
    let Some(rep) = &app.mission.dist_report else { return };
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    let tier_filter = app.mission.dist_tiers;
    let pos_of = |x: f32, z: f32| if v.ortho { [x, 0.0, z] } else { ground(world, x, z) };

    let half_x = if v.ortho { (v.rect.width() * 0.5 + rep.cell_size) * v.mpp } else { 0.0 };
    let half_z = if v.ortho { (v.rect.height() * 0.5 + rep.cell_size) * v.mpp } else { 0.0 };

    if app.mission.dist_layers[DistLayer::Infected as usize] {
        let col = layer_color(DistLayer::Infected);
        let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 35);
        for z in &rep.zones {
            let Some(s) = v.project(pos_of(z.x, z.z)) else { continue };
            if v.ortho {
                let r_px = (z.radius / v.mpp.max(1e-4)).max(3.0);
                painter.circle(s, r_px, fill, Stroke::new(1.4_f32, col));
            } else {
                let pts = ring(world, v, z.x, z.z, z.radius);
                painter.add(egui::Shape::line(pts, Stroke::new(1.5_f32, col)));
            }
        }
    }

    let detail = !v.ortho || v.mpp < 4.0;
    for pt in &rep.points {
        if !app.mission.dist_layers[pt.layer as usize] {
            continue;
        }
        if tier_filter != 0 && pt.tier_mask != 0 && (pt.tier_mask & tier_filter) == 0 {
            continue;
        }
        if v.ortho {
            if (pt.x - v.eye[0]).abs() > half_x || (pt.z - v.eye[2]).abs() > half_z {
                continue;
            }
        } else {
            let dx = pt.x - v.eye[0];
            let dz = pt.z - v.eye[2];
            let lim = app.settings.mission_draw_distance;
            if dx * dx + dz * dz > lim * lim {
                continue;
            }
        }
        let Some(s) = v.project(pos_of(pt.x, pt.z)) else { continue };
        let col = layer_color(pt.layer);
        let is_focus = app.mission.dist_focus_pos.is_some_and(|[fx, fz]| (fx - pt.x).abs() < 0.5 && (fz - pt.z).abs() < 0.5);
        let r = if is_focus { 6.0 } else if detail { 3.5 } else { 2.5 };
        painter.circle_filled(s, r, col);
        painter.circle_stroke(s, r, Stroke::new(1.0_f32, Color32::from_black_alpha(180)));
        if is_focus {
            painter.circle_stroke(s, 10.0, Stroke::new(2.0_f32, Color32::WHITE));
        }
    }
}

pub fn tab(app: &mut App, ui: &mut egui::Ui) {
    let classes = class_index(app);
    let thumbs = app.thumbs.handle();
    let Some(m) = mission(app) else { return };
    let value_names = m.limits("valueflags");

    // Search & overlay toolbar card.
    let mut run = false;
    theme::card(ui, theme::pal().border, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t("Type")).small().color(theme::pal().text_dim));
            let edit = ui.add(
                egui::TextEdit::singleline(&mut app.mission.dist_type)
                    .hint_text(format!("{} {}", icons::MAGNIFYING_GLASS, t("Type class name...")))
                    .desired_width(260.0),
            );
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                run = true;
            }
            if accent_button(ui, icons::with(icons::MAGNIFYING_GLASS, &t("Analyze"))).clicked() {
                run = true;
            }
            if (app.mission.dist_report.is_some() || !app.mission.dist_type.is_empty())
                && std_button(ui, icons::with(icons::X, &t("Clear"))).clicked()
            {
                app.mission.dist_type.clear();
                app.mission.dist_report = None;
                app.mission.dist_heat_key = None;
                app.mission.dist_focus_pos = None;
                app.mission.dist_overlay = false;
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut app.mission.dist_overlay, t("Show on map"));
            ui.checkbox(&mut app.mission.dist_heatmap, t("Heatmap (25 m)"));
            ui.checkbox(&mut app.mission.dist_markers, t("Markers"));
            if ui.add_enabled(
                app.mission.dist_report.as_ref().is_some_and(|r| !r.points.is_empty()),
                egui::Button::new(icons::with(icons::CROSSHAIR, &t("Next instance"))).min_size(vec2(0.0, 22.0)),
            ).clicked() {
                jump_next_point(app);
            }
        });
    });

    if run {
        recompute(app);
        app.mission.dist_overlay = true;
    }

    let typing_new = app
        .mission
        .dist_report
        .as_ref()
        .is_none_or(|rep| !app.mission.dist_type.trim().eq_ignore_ascii_case(&rep.type_name));

    if typing_new {
        let type_entries: Vec<(String, String, Option<i64>)> = {
            let mut seen = std::collections::HashSet::new();
            let mut v: Vec<(String, String, Option<i64>)> = type_rows(app)
                .iter()
                .filter_map(|(_, _, r)| {
                    let low = r.name.to_ascii_lowercase();
                    if seen.insert(low) {
                        Some((r.name.clone(), r.category.first().cloned().unwrap_or_default(), r.nominal))
                    } else {
                        None
                    }
                })
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        let needle = app.mission.dist_type.trim().to_ascii_lowercase();
        let mut prefix_hits: Vec<&(String, String, Option<i64>)> = Vec::new();
        let mut sub_hits: Vec<&(String, String, Option<i64>)> = Vec::new();
        for entry in &type_entries {
            let low = entry.0.to_ascii_lowercase();
            if needle.is_empty() || low.starts_with(&needle) {
                prefix_hits.push(entry);
            } else if low.contains(&needle) {
                sub_hits.push(entry);
            }
        }
        let filtered: Vec<&(String, String, Option<i64>)> = prefix_hits.into_iter().chain(sub_hits).collect();
        ui.add_space(6.0);
        ui.label(RichText::new(tf("{0} matching sources", &[&filtered.len().to_string()])).small().color(theme::pal().text_dim));
        ui.add_space(3.0);
        let mut pick_name: Option<String> = None;
        dark_box(ui, |ui| {
            let list_h = (ui.available_height() - 6.0).max(140.0);
            egui::ScrollArea::vertical()
                .id_salt("dist_type_list")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show_rows(ui, 24.0, filtered.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for pos in range {
                        let (name, cat, nom) = filtered[pos];
                        let model = model_of_class(classes.as_deref(), &app.assets, name);
                        let right = match (cat.is_empty(), nom) {
                            (false, Some(n)) => format!("{cat} · {n}"),
                            (false, None) => cat.clone(),
                            (true, Some(n)) => n.to_string(),
                            (true, None) => String::new(),
                        };
                        ui.horizontal(|ui| {
                            type_thumb(ui, 20.0, model.as_deref(), &thumbs);
                            if theme::list_row(ui, false, "", theme::pal().kind_model, name, &right).clicked() {
                                pick_name = Some(name.clone());
                            }
                        });
                    }
                });
        });
        if let Some(name) = pick_name {
            app.mission.dist_type = name;
            recompute(app);
            app.mission.dist_overlay = true;
        }
        return;
    }

    let Some(rep) = app.mission.dist_report.clone() else {
        return;
    };

    ui.add_space(4.0);
    status_cards(ui, &rep);
    ui.add_space(6.0);

    let mut jump_to: Option<[f32; 2]> = None;
    let avail = ui.available_rect_before_wrap();
    let total_w = avail.width().max(1.0);
    let total_h = avail.height().max(180.0);
    const GAP: f32 = 8.0;
    let left_w = 270.0_f32.min((total_w * 0.38).max(210.0));
    let right_w = (total_w - left_w - GAP).max(200.0);
    let body_rect = egui::Rect::from_min_size(avail.min, vec2(total_w, total_h));
    ui.allocate_rect(body_rect, egui::Sense::hover());
    let left_rect = egui::Rect::from_min_size(body_rect.min, vec2(left_w, total_h));
    let right_rect = egui::Rect::from_min_size(Pos2::new(left_rect.right() + GAP, body_rect.top()), vec2(right_w, total_h));

    {
        let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        left_ui.set_clip_rect(left_rect.intersect(ui.clip_rect()));
        let ui = &mut left_ui;
        egui::ScrollArea::vertical().id_salt("dist_filters").auto_shrink([false, false]).show(ui, |ui| {
            section(ui, &icons::with(icons::STACK, &t("Layers")), true, |ui| {
                for layer in DistLayer::ALL {
                    let idx = layer as usize;
                    let cnt = rep.layer_counts[idx];
                    let cells = rep.layer_cells[idx];
                    let col = layer_color(layer);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(10.0, 16.0), egui::Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.5, if app.mission.dist_layers[idx] { col } else { col.gamma_multiply(0.35) });
                        ui.checkbox(&mut app.mission.dist_layers[idx], layer_label(layer));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let info = if cells > 0 { format!("{cnt} · {cells}c") } else { cnt.to_string() };
                            ui.label(RichText::new(info).small().monospace().color(if cnt > 0 { theme::pal().text_bright } else { theme::pal().text_dim }));
                        });
                    });
                }
            });
            if !value_names.is_empty() {
                section(ui, &icons::with(icons::TAG, &t("Value tiers")), true, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if theme::tool_button(ui, app.mission.dist_tiers == 0, &t("All")).clicked() {
                            app.mission.dist_tiers = 0;
                        }
                        for (bit, name) in value_names.iter().enumerate().take(32) {
                            let mask = 1u32 << bit;
                            let on = (app.mission.dist_tiers & mask) != 0;
                            if theme::tool_button(ui, on, name).clicked() {
                                app.mission.dist_tiers ^= mask;
                            }
                        }
                    });
                });
            }
            if !rep.player_events.is_empty() {
                section(ui, &icons::with(icons::PERSON_SIMPLE_WALK, &t("Player events")), true, |ui| {
                    for ev in &rep.player_events {
                        ui.label(RichText::new(ev).small().monospace().color(theme::pal().text_dim));
                    }
                });
            }
        });
    }

    {
        let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(right_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        right_ui.set_clip_rect(right_rect.intersect(ui.clip_rect()));
        let ui = &mut right_ui;
        let filtered: Vec<&dist::DistBreakdownRow> = rep.rows.iter().filter(|r| {
            if !app.mission.dist_layers[r.layer as usize] {
                return false;
            }
            if app.mission.dist_tiers != 0 && r.tier_mask != 0 && (r.tier_mask & app.mission.dist_tiers) == 0 {
                return false;
            }
            true
        }).collect();

        ui.horizontal(|ui| {
            ui.label(RichText::new(tf("{0} matching sources", &[&filtered.len().to_string()])).small().color(theme::pal().text_dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(tf("{0} points, {1} heatmap cells", &[&rep.points.len().to_string(), &rep.cells.len().to_string()])).small().color(theme::pal().text_dim));
            });
        });
        ui.add_space(4.0);
        dark_box(ui, |ui| {
            const ROW_H: f32 = 24.0;
            let list_h = (ui.available_height() - 4.0).max(80.0);
            egui::ScrollArea::vertical().id_salt("dist_breakdown").max_height(list_h).auto_shrink([false, false]).show_rows(ui, ROW_H, filtered.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for pos in range {
                    let row = filtered[pos];
                    let bg = if pos % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                    let col = layer_color(row.layer);
                    egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(5, 2)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(8.0, 16.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 3.5, col);
                            ui.label(RichText::new(layer_label(row.layer)).small().color(col).strong());
                            ui.add(egui::Label::new(RichText::new(&row.label).color(theme::pal().text)).truncate());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let has_pos = row.x != 0.0 || row.z != 0.0;
                                if has_pos && ui.small_button(icons::CROSSHAIR).on_hover_text(t("Move the camera here")).clicked() {
                                    jump_to = Some([row.x, row.z]);
                                }
                                ui.label(RichText::new(format!("{} · {} pts", row.count, row.points)).small().monospace().color(theme::pal().text_dim));
                                if !row.detail.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(&row.detail).small().color(theme::pal().text_dim)).truncate());
                                }
                            });
                        });
                    });
                }
            });
        });
    }

    if let Some([x, z]) = jump_to {
        focus_map_at(app, x, z);
    }
}

fn status_cards(ui: &mut egui::Ui, rep: &DistReport) {
    let mut notes: Vec<(Color32, String)> = Vec::new();
    if !rep.found {
        notes.push((theme::pal().warn, tf("{0} was not found in types.xml.", &[&rep.type_name])));
    } else if rep.nominal_zero {
        notes.push((theme::pal().warn, t("nominal is 0 (CE spawns none organically).")));
    }
    if rep.deloot {
        notes.push((theme::pal().accent, t("deloot=1 (dynamic events only; building spawns skipped).")));
    }
    if rep.ignored {
        notes.push((theme::pal().error, t("Listed in cfgignorelist.xml (blocked from spawning).")));
    }
    if !rep.areaflags_ok {
        notes.push((theme::pal().warn, t("No areaflags.map in mission: usage/tier filtering on buildings could not be verified.")));
    }
    if notes.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (col, msg) in notes {
            theme::card(ui, col.gamma_multiply(0.7), |ui| {
                ui.colored_label(col, icons::with(icons::WARNING, &msg));
            });
        }
    });
}

fn jump_next_point(app: &mut App) {
    let Some(rep) = &app.mission.dist_report else { return };
    let pts: Vec<[f32; 2]> = rep.points.iter().filter(|p| {
        app.mission.dist_layers[p.layer as usize]
            && (app.mission.dist_tiers == 0 || p.tier_mask == 0 || (p.tier_mask & app.mission.dist_tiers) != 0)
    }).map(|p| [p.x, p.z]).collect();
    if pts.is_empty() {
        return;
    }
    let idx = app.mission.dist_focus_idx % pts.len();
    app.mission.dist_focus_idx = idx + 1;
    let [x, z] = pts[idx];
    focus_map_at(app, x, z);
}

fn focus_map_at(app: &mut App, x: f32, z: f32) {
    app.mission.dist_focus_pos = Some([x, z]);
    app.mission.dist_overlay = true;
    app.mode = Mode::Mission;
    crate::goto::fly_to(app, dz_core::goto::Spot { x, z, radius: 110.0 });
}
