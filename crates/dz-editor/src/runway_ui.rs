//! Standalone Runway generator in the editor: works on a point or on a line/road.
//! The generation logic lives in [`dz_core::runway`].
use super::*;
use dz_core::runway::{self, RunwayFrame, RunwayGen, RunwaySurface, TaxiwaySide};
use dz_core::town;

pub(super) struct PanelContext {
    pub from_line: bool,
    pub line_length: f32,
    pub line_heading: f32,
}

pub(super) fn resolve_target(w: &World, target: &GenTarget, g: &RunwayGen) -> Option<([f32; 2], f32, f32, bool)> {
    match target {
        GenTarget::Point(p) => Some((*p, g.length.clamp(240.0, 2200.0), g.heading.unwrap_or(0.0), false)),
        GenTarget::Map => {
            let s = w.meta.size_m() * 0.5;
            Some(([s, s], g.length.clamp(240.0, 2200.0), g.heading.unwrap_or(0.0), false))
        }
        _ => {
            let lines = target_lines(w, target);
            let pts = lines.first()?;
            let (c, len, hdg) = runway::resolve_line(pts)?;
            Some((c, len.clamp(240.0, 2200.0), hdg, true))
        }
    }
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Runway(rw) = kind else { return None };
    let target = id.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)).map(|g| &g.target);
    if let (Some(doc), Some(tgt)) = (&app.doc, target) {
        if let Some((_, len, hdg, true)) = resolve_target(&doc.world, tgt, rw) {
            return Some(PanelContext { from_line: true, line_length: len, line_heading: hdg });
        }
    }
    Some(PanelContext { from_line: false, line_length: rw.length, line_heading: rw.heading.unwrap_or(0.0) })
}

/// Draws the runway rectangle and optional taxiway/connectors over the viewport.
pub fn outlines(app: &App) -> Vec<(Vec<[f32; 2]>, f32)> {
    let Some(doc) = &app.doc else { return Vec::new() };
    let Some(g) = app.selected_generator.and_then(|id| doc.world.generators.iter().find(|g| g.id == id)) else { return Vec::new() };
    let GeneratorKind::Runway(rw) = &g.kind else { return Vec::new() };
    let Some((centre, l, hdg, _)) = resolve_target(&doc.world, &g.target, rw) else { return Vec::new() };
    let frame = RunwayFrame::new(centre, hdg, rw.taxiway_side.sign());
    let hw = rw.width.clamp(15.0, 60.0) * 0.5;
    let hl = l * 0.5;
    let closed = |u0: f32, v0: f32, u1: f32, v1: f32| {
        vec![frame.world(u0, v0), frame.world(u1, v0), frame.world(u1, v1), frame.world(u0, v1), frame.world(u0, v0)]
    };
    let mut out = vec![(closed(-hl, -hw, hl, hw), 1.0)];
    if rw.taxiway && rw.surface != RunwaySurface::GrassDirt {
        let td = rw.taxiway_dist.max(hw + 30.0);
        let tw = rw.taxiway_width.clamp(10.0, 30.0) * 0.5;
        let ts = (l * rw.taxiway_span_ratio.clamp(0.2, 1.0)).min(l - 20.0).max(60.0) * 0.5;
        out.push((closed(-ts, td - tw, ts, td + tw), 0.7));
    }
    out
}

pub(super) fn run(app: &mut App, id: u64) {
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let Some(inst) = w.generators.iter().find(|g| g.id == id) else { return };
    let GeneratorKind::Runway(g) = &inst.kind else { return };
    let mut g = (**g).clone();
    let Some((centre, len, hdg, from_line)) = resolve_target(w, &inst.target, &g) else {
        app.warn(t("The line this runway works on is missing or shorter than 40 m"));
        return;
    };
    if app.ground_locked() {
        (g.flatten, g.paint) = (false, false);
    }
    let label = inst.name.clone();
    let area = town::Area::round(centre, len * 0.5 + 120.0);
    let mut copy = town::copy_for(w, id, &area);
    let db = app.db.clone();
    let start = doc.history.revision;
    let len_ov = from_line.then_some(len);
    let hdg_ov = from_line.then_some(hdg);
    app.spawn(label.clone(), move |job| {
        let mut res = runway::build(&mut copy, centre, len_ov, hdg_ov, &g, job)?;
        let models = model_list(&copy);
        prewarm_models(&db, &models);
        job.stage("Painting the runway grounds");
        let paint: Vec<(u8, &[Vec<[f32; 2]>])> = res.town.paint.iter().map(|p| (p.layer, p.polygons.as_slice())).collect();
        let mut tiles = dz_core::landscape::polygon_tiles(&copy, &paint);
        let dropped = dz_core::maskmod::keep_tile_limit(&copy, &mut tiles);
        res.town.paint.clear();
        let (total, des, rlen) = (res.town.objects.len(), res.designators, res.length);
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = a.doc.as_mut() else { return };
            if !d.world.generators.iter().any(|g| g.id == id) { return; }
            let same = d.history.revision == start;
            let before_mods = d.world.modifiers.clone();
            let put = town::put(&mut d.world, &db, id, res.town, &models);
            let mut changes = put.changes;
            let mut mod_rect = put.area;
            if let Some(mut m) = res.plateau {
                if let Some(anchor) = d.world.generators.iter().find(|g| g.id == id).and_then(|g| g.objects.first().copied()) {
                    m.attached = Some(anchor);
                }
                if let Some(r) = d.world.modifier_rect(&m) {
                    d.world.modifiers.push(m);
                    d.world.recompose(Some(r));
                    mod_rect = Some(match mod_rect { Some(old) => old.union(r), None => r });
                } else {
                    d.world.modifiers.push(m);
                }
                changes.push(Change::Modifiers(before_mods));
            }
            d.history.push(label.clone(), Change::Group(changes));
            d.dirty.objects = true;
            a.selection.retain(|i| d.world.objects.get(*i).is_some());
            a.selection_rev += 1;
            if let Some(r) = mod_rect { a.height_changed(r); }
            let earlier = a.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).and_then(|g| g.mask_modifier);
            let painted = if tiles.is_empty() {
                if let Some(m) = earlier { crate::maskmods::remove(a, m, &label); }
                earlier.is_some()
            } else {
                crate::maskmods::store_checked(a, Some(id), dz_core::maskmod::MaskKind::Paint, label.clone(), tiles, same.then_some(dropped)).is_some()
            };
            if let Some(d) = a.doc.as_mut().filter(|_| painted) { d.history.group_last(2, label.clone()); }
            let (d0, d1) = (format!("{:02}", des.0), format!("{:02}", des.1));
            a.info(tf("{0}: RWY {1}/{2}, {3} m, {4} objects", &[&label, &d0, &d1, &format!("{rlen:.0}"), &total.to_string()]));
        }) as Finish)
    });
}

fn share_slider(ui: &mut egui::Ui, label: String, v: &mut f32) {
    let mut p = (*v * 100.0).round();
    if crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(&mut p, 0.0..=100.0).suffix(" %")).changed() {
        *v = p / 100.0;
    }
}

pub(super) fn panel(ui: &mut egui::Ui, g: &mut RunwayGen, cx: &KindContext) {
    let pal = crate::theme::pal();
    let from_line = cx.runway.as_ref().is_some_and(|p| p.from_line);

    row(ui, &t("Runway surface"), |ui| {
        egui::ComboBox::from_id_salt("rw_surface")
            .width(ui.available_width().max(80.0))
            .truncate()
            .selected_text(t(g.surface.name()))
            .show_ui(ui, |ui| {
                for s in RunwaySurface::ALL {
                    ui.selectable_value(&mut g.surface, s, t(s.name()));
                }
            });
    });

    if !cx.hide_seed {
        row(ui, &t("Seed"), |ui| {
            ui.add(egui::DragValue::new(&mut g.seed));
            if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Another seed")).clicked() {
                g.seed = g.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16;
            }
        });
    }

    if let Some(p) = &cx.runway {
        if p.from_line {
            let (d0, d1) = runway::designators_for(p.line_heading, g.runway_number, g.runway_number_end);
            let info = tf("From line: {0} m · RWY {1}/{2}", &[&format!("{:.0}", p.line_length), &format!("{d0:02}"), &format!("{d1:02}")]);
            ui.weak(info);
        }
    }

    let eff_hdg = if from_line { cx.runway.as_ref().map(|p| p.line_heading).unwrap_or(0.0) } else { g.heading.unwrap_or(0.0) };
    let badge_rwy = format!("{:.0} × {:.0} m", if from_line { cx.runway.as_ref().map(|p| p.line_length).unwrap_or(g.length) } else { g.length }, g.width);
    crate::theme::section_badge(ui, &t("Runway and lighting"), true, Some((&badge_rwy, pal.text_dim)), |ui| {
        if !from_line {
            crate::theme::slider_field(ui, &t("Runway length"), crate::theme::ValueField::new(&mut g.length, 240.0..=2200.0).suffix(" m"));
        }
        crate::theme::slider_field(ui, &t("Runway width"), crate::theme::ValueField::new(&mut g.width, 15.0..=60.0).suffix(" m"));
        if !from_line {
            let mut fixed = g.heading.is_some();
            if crate::theme::check_row(ui, &mut fixed, &t("Fixed runway heading")).changed() {
                g.heading = fixed.then_some(0.0);
            }
            if let Some(h) = &mut g.heading {
                crate::theme::slider_field(ui, &t("Heading"), crate::theme::ValueField::new(h, 0.0..=359.0).suffix(" °"));
            }
        }
        if g.surface != RunwaySurface::GrassDirt {
            let mut custom_num = g.runway_number.is_some() || g.runway_number_end.is_some();
            if crate::theme::check_row(ui, &mut custom_num, &t("Custom runway number")).changed() {
                if custom_num {
                    let (a, b) = runway::designators(eff_hdg);
                    g.runway_number = Some(a);
                    g.runway_number_end = Some(b);
                } else {
                    g.runway_number = None;
                    g.runway_number_end = None;
                }
            }
            if custom_num {
                let (mut a, mut b) = runway::designators_for(eff_hdg, g.runway_number, g.runway_number_end);
                ui.columns(2, |cols| {
                    if crate::theme::slider_field(&mut cols[0], &t("Threshold A"), crate::theme::ValueField::new(&mut a, 0..=99)).changed() {
                        g.runway_number = Some(a);
                    }
                    if crate::theme::slider_field(&mut cols[1], &t("Threshold B"), crate::theme::ValueField::new(&mut b, 0..=99)).changed() {
                        g.runway_number_end = Some(b);
                    }
                });
                let (d0, d1) = runway::designators_for(eff_hdg, g.runway_number, g.runway_number_end);
                ui.weak(format!("RWY {d0:02} / {d1:02}"));
            }
        }
        share_slider(ui, t("Surface decay and grass"), &mut g.decay);
        if g.surface != RunwaySurface::GrassDirt {
            crate::theme::check_row(ui, &mut g.lights, &t("Runway edge and PAPI lights"));
            if g.lights {
                crate::theme::check_row(ui, &mut g.dense_lights, &t("Dense 20 m edge lights"));
            }
        }
    });

    if g.surface != RunwaySurface::GrassDirt {
        let badge_taxi = if g.taxiway { t(g.taxiway_side.name()) } else { t("Off") };
        crate::theme::section_badge(ui, &t("Taxiway"), false, Some((&badge_taxi, pal.text_dim)), |ui| {
            crate::theme::check_row(ui, &mut g.taxiway, &t("Parallel taxiway"));
            if g.taxiway {
                row(ui, &t("Taxiway side"), |ui| {
                    egui::ComboBox::from_id_salt("rw_taxi_side")
                        .width(ui.available_width().max(80.0))
                        .truncate()
                        .selected_text(t(g.taxiway_side.name()))
                        .show_ui(ui, |ui| {
                            for s in TaxiwaySide::ALL {
                                ui.selectable_value(&mut g.taxiway_side, s, t(s.name()));
                            }
                        });
                });
                crate::theme::slider_field(ui, &t("Taxiway offset"), crate::theme::ValueField::new(&mut g.taxiway_dist, 45.0..=180.0).suffix(" m"));
                crate::theme::slider_field(ui, &t("Taxiway width"), crate::theme::ValueField::new(&mut g.taxiway_width, 10.0..=30.0).suffix(" m"));
                share_slider(ui, t("Taxiway span"), &mut g.taxiway_span_ratio);
                crate::theme::slider_field(ui, &t("Connectors"), crate::theme::ValueField::new(&mut g.connectors, 0..=6));
            }
        });
    }

    let badge_gnd = if g.flatten { t("Levelled") } else { t("Natural") };
    crate::theme::section_badge(ui, &t("Ground"), false, Some((&badge_gnd, pal.text_dim)), |ui| {
        crate::theme::check_row(ui, &mut g.flatten, &t("Level runway plateau"));
        crate::theme::check_row(ui, &mut g.clear, &t("Clear trees and approach paths"));
        crate::theme::check_row(ui, &mut g.paint, &t("Paint concrete and grass"));
        if g.paint {
            layer_pick(ui, "rw_conc_surf", t("Concrete and aprons"), &mut g.concrete_surface, &cx.layers, &cx.layer_pics);
            layer_pick(ui, "rw_grass_surf", t("Airfield ground (grass)"), &mut g.grass_surface, &cx.layers, &cx.layer_pics);
        }
    });
}
