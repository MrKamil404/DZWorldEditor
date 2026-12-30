//! The Medieval Castle generator in the editor: settings, ward outlines and run.
//! The generation logic lives in [`dz_core::castle`].
use super::*;
use dz_core::castle::{self, CastleGen, CastleSize, CastleStyle};
use dz_core::town::{self, Area};

pub(super) struct PanelContext {
    by_point: bool,
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Castle(_) = kind else { return None };
    let target = id.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)).map(|g| &g.target);
    Some(PanelContext {
        by_point: target.is_none_or(|t| matches!(t, GenTarget::Point(_) | GenTarget::Map)),
    })
}

fn area_of(w: &World, target: &GenTarget, g: &CastleGen) -> Option<Area> {
    match target {
        GenTarget::Point(p) => Some(Area::round(*p, g.radius + 30.0)),
        GenTarget::Map => {
            let s = w.meta.size_m() * 0.5;
            Some(Area::round([s, s], g.radius + 30.0))
        }
        _ => Area::of(target.shapes(w, ShapeKind::Polygon).into_iter().map(|s| s.points).collect()),
    }
}

/// Draws the inner ward, optional outer bailey, and gate direction arrow over the viewport.
pub fn outlines(app: &App) -> Vec<(Vec<[f32; 2]>, f32)> {
    let Some(doc) = &app.doc else { return Vec::new() };
    let Some(g) = app.selected_generator.and_then(|id| doc.world.generators.iter().find(|g| g.id == id)) else { return Vec::new() };
    let GeneratorKind::Castle(cs) = &g.kind else { return Vec::new() };
    let Some(area) = area_of(&doc.world, &g.target, cs) else { return Vec::new() };
    let ring = |cx: f32, cz: f32, r: f32| -> Vec<[f32; 2]> {
        (0..=48)
            .map(|k| {
                let (s, c) = (k as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
                [cx + s * r, cz + c * r]
            })
            .collect()
    };
    let mut out = vec![(ring(area.centre[0], area.centre[1], cs.radius), 1.0)];
    let deg = cs.heading.unwrap_or(0.0);
    let (s, c) = deg.to_radians().sin_cos();
    if cs.outer_bailey || cs.size == CastleSize::Citadel {
        out.push((ring(area.centre[0] + s * cs.radius * 0.92, area.centre[1] + c * cs.radius * 0.92, cs.radius * 0.82), 0.7));
    }
    out.push((
        vec![
            [area.centre[0] + s * cs.radius * 0.9, area.centre[1] + c * cs.radius * 0.9],
            [area.centre[0] + s * cs.radius * 1.45, area.centre[1] + c * cs.radius * 1.45],
        ],
        0.9,
    ));
    out
}

pub(super) fn run(app: &mut App, id: u64) {
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let Some(inst) = w.generators.iter().find(|g| g.id == id) else { return };
    let GeneratorKind::Castle(g) = &inst.kind else { return };
    let mut g = (**g).clone();
    let Some(area) = area_of(w, &inst.target, &g) else {
        app.warn(t("The shape this generator works on no longer exists"));
        return;
    };
    if app.ground_locked() {
        g.hill_shaping = 0.0;
        g.paint = false;
    }
    let (label, db) = (inst.name.clone(), app.db.clone());
    let mut copy = town::copy_for(w, id, &area);
    let start = doc.history.revision;
    app.spawn(label.clone(), move |job| {
        let mut res = castle::build(&mut copy, &db, &area, &g, job)?;
        let models = model_list(&copy);
        prewarm_models(&db, &models);
        job.stage("Painting the castle courtyard");
        let paint: Vec<(u8, &[Vec<[f32; 2]>])> = res.town.paint.iter().map(|p| (p.layer, p.polygons.as_slice())).collect();
        let mut tiles = dz_core::landscape::polygon_tiles(&copy, &paint);
        let dropped = dz_core::maskmod::keep_tile_limit(&copy, &mut tiles);
        res.town.paint.clear();
        let (pieces, total, gate) = (res.town.homes, res.town.objects.len(), res.gate_heading);
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = a.doc.as_mut() else { return };
            if !d.world.generators.iter().any(|g| g.id == id) { return; }
            let same = d.history.revision == start;
            let before_mods = d.world.modifiers.clone();
            let put = town::put(&mut d.world, &db, id, res.town, &models);
            let mut changes = put.changes;
            let mut mod_rect = put.area;
            if let Some(mut m) = res.hill {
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
            if let Some(kp) = res.keypoint {
                let before_kp = d.world.keypoints.clone();
                dz_core::keypoints::merge(&mut d.world, vec![kp]);
                changes.push(Change::KeyPoints(before_kp));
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
            let gate_s = format!("{gate:.0}");
            a.info(tf("{0}: {1} castle structures, gate at {2} deg, {3} objects", &[&label, &pieces.to_string(), &gate_s, &total.to_string()]));
        }) as Finish)
    });
}

// ---------------------------------------------------------------- settings UI

fn share_slider(ui: &mut egui::Ui, label: String, v: &mut f32) {
    let mut p = (*v * 100.0).round();
    if crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(&mut p, 0.0..=100.0).suffix(" %")).changed() {
        *v = p / 100.0;
    }
}

fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, salt: impl std::hash::Hash, value: &mut T, all: &[T], name: impl Fn(T) -> &'static str) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(salt)
        .width(ui.available_width().max(80.0))
        .truncate()
        .selected_text(t(name(*value)))
        .show_ui(ui, |ui| {
            for v in all {
                ui.selectable_value(value, *v, t(name(*v)));
            }
        });
    *value != before
}

pub(super) fn panel(ui: &mut egui::Ui, g: &mut CastleGen, cx: &KindContext) {
    let Some(p) = &cx.castle else { return };
    let (mut style, mut size) = (g.style, g.size);
    let mut changed = false;

    row(ui, &t("Castle size"), |ui| {
        changed |= choice(ui, "cs_size", &mut size, &CastleSize::ALL, CastleSize::name);
    });
    row(ui, &t("Built like on"), |ui| {
        changed |= choice(ui, "cs_style", &mut style, &CastleStyle::ALL, CastleStyle::name);
    });
    if ui
        .add_sized([ui.available_width(), 24.0], egui::Button::new(crate::icons::with(crate::icons::ARROW_COUNTER_CLOCKWISE, &t("Default settings"))))
        .on_hover_text(t("Fills in all settings below as for a new castle of this style and size."))
        .clicked()
        || changed
    {
        let seed = g.seed;
        *g = CastleGen::preset(style, size);
        g.seed = seed;
    }
    if !cx.hide_seed {
        row(ui, &t("Seed"), |ui| {
            ui.add(egui::DragValue::new(&mut g.seed));
            if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Another seed")).clicked() {
                g.seed = g.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16;
            }
        });
    }

    if p.by_point {
        crate::theme::slider_field(ui, &t("Castle radius"), crate::theme::ValueField::new(&mut g.radius, 24.0..=90.0).suffix(" m"));
    }

    let dim = crate::theme::pal().text_dim;
    let badge_walls = format!("{:.0}%", g.ruination * 100.0);
    crate::theme::section_badge(ui, &t("Walls and layout"), true, Some((&badge_walls, dim)), |ui| {
        share_slider(ui, t("Ruination and breaches"), &mut g.ruination);
        crate::theme::check_row(ui, &mut g.outer_bailey, &t("Outer bailey ring"));
        let mut fixed = g.heading.is_some();
        if crate::theme::check_row(ui, &mut fixed, &t("Fixed gate direction")).changed() {
            g.heading = fixed.then_some(0.0);
        }
        if let Some(h) = &mut g.heading {
            crate::theme::slider_field(ui, &t("Gate heading"), crate::theme::ValueField::new(h, 0.0..=359.0).suffix(" °"));
        }
        crate::theme::check_row(ui, &mut g.tourist_trail, &t("Tourist trail and shelter"));
        crate::theme::check_row(ui, &mut g.add_keypoint, &t("Add map Ruin keypoint"));
    });

    let badge_land = format!("{:.0}%", g.hill_shaping * 100.0);
    crate::theme::section_badge(ui, &t("Hilltop and foliage"), false, Some((&badge_land, dim)), |ui| {
        share_slider(ui, t("Hilltop shaping"), &mut g.hill_shaping);
        share_slider(ui, t("Courtyard trees and bushes"), &mut g.courtyard_trees);
        share_slider(ui, t("Slope rock outcrops"), &mut g.rock_outcrops);
        crate::theme::check_row(ui, &mut g.clear, &t("Clear trees inside courtyard"));
        crate::theme::check_row(ui, &mut g.paint, &t("Paint courtyard ground"));
        if g.paint {
            layer_pick(ui, "cs_stone_surf", t("Courtyard surface"), &mut g.stone_surface, &cx.layers, &cx.layer_pics);
        }
    });
}
