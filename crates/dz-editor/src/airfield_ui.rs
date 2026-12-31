//! The Airfield generator (civilian and military) in the editor: settings, runway outline and run.
//! The generation logic lives in [`dz_core::airfield`].
use super::*;
use dz_core::airfield::{self, AirfieldGen, AirfieldKind, AirfieldSize, AirfieldStyle, AirfieldSurface};
use dz_core::town::{self, Area};

pub(super) struct PanelContext {
    families: Vec<String>,
    by_point: bool,
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Airfield(_) = kind else { return None };
    let target = id.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)).map(|g| &g.target);
    Some(PanelContext {
        families: app.road_families.clone(),
        by_point: target.is_none_or(|t| matches!(t, GenTarget::Point(_) | GenTarget::Map)),
    })
}

fn area_of(w: &World, target: &GenTarget, g: &AirfieldGen) -> Option<Area> {
    let r = (g.runway_length * 0.5 + 140.0).max(260.0);
    match target {
        GenTarget::Point(p) => Some(Area::round(*p, r)),
        GenTarget::Map => {
            let s = w.meta.size_m() * 0.5;
            Some(Area::round([s, s], r))
        }
        _ => Area::of(target.shapes(w, ShapeKind::Polygon).into_iter().map(|s| s.points).collect()),
    }
}

/// Draws the oriented runway and apron footprint over the viewport for the selected airfield.
pub fn outlines(app: &App) -> Vec<(Vec<[f32; 2]>, f32)> {
    let Some(doc) = &app.doc else { return Vec::new() };
    let Some(g) = app.selected_generator.and_then(|id| doc.world.generators.iter().find(|g| g.id == id)) else { return Vec::new() };
    let GeneratorKind::Airfield(af) = &g.kind else { return Vec::new() };
    let Some(area) = area_of(&doc.world, &g.target, af) else { return Vec::new() };
    let heading = af.heading.unwrap_or(0.0);
    let side = af.apron_side_sign();
    let (s, c) = heading.to_radians().sin_cos();
    let world = |u: f32, v: f32| {
        let sv = v * side;
        [area.centre[0] + u * s + sv * c, area.centre[1] + u * c - sv * s]
    };
    let mut perim = if !af.fitted_perimeter.is_empty() && !g.objects.is_empty() {
        af.fitted_perimeter.clone()
    } else {
        af.keepout_polygon(area.centre, heading, 0.0)
    };
    if let Some(&first) = perim.first() {
        perim.push(first);
    }
    let rl = af.runway_length * 0.5;
    let rw = af.runway_width * 0.5;
    let runway = vec![world(-rl, -rw), world(rl, -rw), world(rl, rw), world(-rl, rw), world(-rl, -rw)];
    vec![(runway, 1.0), (perim, 0.55)]
}

pub(super) fn run(app: &mut App, id: u64) {
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let Some(inst) = w.generators.iter().find(|g| g.id == id) else { return };
    let GeneratorKind::Airfield(g) = &inst.kind else { return };
    let mut g = (**g).clone();
    let Some(area) = area_of(w, &inst.target, &g) else {
        app.warn(t("The shape this generator works on no longer exists"));
        return;
    };
    if app.ground_locked() {
        (g.flatten, g.paint) = (false, false);
    }
    let all_prefabs: Vec<_> = app.library.prefabs.iter().chain(&app.built_in_prefabs).cloned().collect();
    g.presets.resolve_prefabs(&all_prefabs, &app.all_object_presets());
    let (label, db, catalog) = (inst.name.clone(), app.db.clone(), app.road_catalog.clone());
    let mut copy = town::copy_for(w, id, &area);
    let start = doc.history.revision;
    app.spawn(label.clone(), move |job| {
        let mut res = airfield::build(&mut copy, &db, &catalog, &area, &g, job)?;
        let models = model_list(&copy);
        prewarm_models(&db, &models);
        job.stage("Painting the airfield grounds");
        let paint: Vec<(u8, &[Vec<[f32; 2]>])> = res.town.paint.iter().map(|p| (p.layer, p.polygons.as_slice())).collect();
        let mut tiles = dz_core::landscape::polygon_tiles(&copy, &paint);
        let dropped = dz_core::maskmod::keep_tile_limit(&copy, &mut tiles);
        res.town.paint.clear();
        let (buildings, total, des, perimeter) = (res.town.homes, res.town.objects.len(), res.runway_designators, res.perimeter);
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = a.doc.as_mut() else { return };
            if !d.world.generators.iter().any(|g| g.id == id) { return; }
            let same = d.history.revision == start;
            let before_mods = d.world.modifiers.clone();
            let put = town::put(&mut d.world, &db, id, res.town, &models);
            if let Some(GeneratorKind::Airfield(af)) = d.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                af.fitted_perimeter = perimeter;
            }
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
            let (d0, d1) = (format!("{:02}", des.0), format!("{:02}", des.1));
            a.info(tf("{0}: RWY {1}/{2}, {3} buildings, {4} objects", &[&label, &d0, &d1, &buildings.to_string(), &total.to_string()]));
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

pub(super) fn panel(ui: &mut egui::Ui, g: &mut AirfieldGen, cx: &KindContext) {
    let Some(p) = &cx.airfield else { return };
    let before_geom = (g.kind, g.size, g.surface, g.seed, g.heading, g.runway_length, g.runway_width);
    let (mut kind, mut style, mut size) = (g.kind, g.style, g.size);
    let mut changed = false;

    // Segmented Civilian | Military switch in pal().plate
    let pal = crate::theme::pal();
    egui::Frame::new()
        .fill(pal.plate)
        .corner_radius(crate::theme::round().widget)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.columns(2, |cols| {
                for (i, k) in AirfieldKind::ALL.into_iter().enumerate() {
                    let active = kind == k;
                    let text = egui::RichText::new(t(if k == AirfieldKind::Civilian { "Civilian" } else { "Military" }))
                        .color(if active { pal.on_accent } else { pal.text });
                    let btn = egui::Button::new(text)
                        .fill(if active { pal.accent } else { egui::Color32::TRANSPARENT })
                        .frame(false)
                        .min_size(egui::vec2(cols[i].available_width(), 22.0));
                    if cols[i].add(btn).clicked() && !active {
                        kind = k;
                        changed = true;
                    }
                }
            });
        });

    row(ui, &t("Airfield size"), |ui| {
        changed |= choice(ui, "af_size", &mut size, &AirfieldSize::ALL, AirfieldSize::name);
    });
    row(ui, &t("Built like on"), |ui| {
        changed |= choice(ui, "af_style", &mut style, &AirfieldStyle::ALL, AirfieldStyle::name);
    });
    row(ui, &t("Runway surface"), |ui| {
        choice(ui, "af_surface", &mut g.surface, &AirfieldSurface::ALL, AirfieldSurface::name);
    });
    if ui
        .add_sized([ui.available_width(), 24.0], egui::Button::new(crate::icons::with(crate::icons::ARROW_COUNTER_CLOCKWISE, &t("Default settings"))))
        .on_hover_text(t("Fills in all settings below as for a new airfield of this kind and size."))
        .clicked()
        || changed
    {
        let seed = g.seed;
        *g = AirfieldGen::preset(kind, style, size);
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

    let badge_rwy = format!("{:.0} × {:.0} m", g.runway_length, g.runway_width);
    crate::theme::section_badge(ui, &t("Runway and lighting"), true, Some((&badge_rwy, pal.text_dim)), |ui| {
        crate::theme::slider_field(ui, &t("Runway length"), crate::theme::ValueField::new(&mut g.runway_length, 380.0..=1800.0).suffix(" m"));
        crate::theme::slider_field(ui, &t("Runway width"), crate::theme::ValueField::new(&mut g.runway_width, 15.0..=60.0).suffix(" m"));
        let mut fixed = g.heading.is_some();
        if crate::theme::check_row(ui, &mut fixed, &t("Fixed runway heading")).changed() {
            g.heading = fixed.then_some(0.0);
        }
        if let Some(h) = &mut g.heading {
            crate::theme::slider_field(ui, &t("Heading"), crate::theme::ValueField::new(h, 0.0..=359.0).suffix(" °"));
        }
        if g.surface != AirfieldSurface::GrassDirt {
            let eff_hdg = g.heading.unwrap_or(0.0);
            let mut custom_num = g.runway_number.is_some() || g.runway_number_end.is_some();
            if crate::theme::check_row(ui, &mut custom_num, &t("Custom runway number")).changed() {
                if custom_num {
                    let (a, b) = dz_core::runway::designators(eff_hdg);
                    g.runway_number = Some(a);
                    g.runway_number_end = Some(b);
                } else {
                    g.runway_number = None;
                    g.runway_number_end = None;
                }
            }
            if custom_num {
                let (mut a, mut b) = dz_core::runway::designators_for(eff_hdg, g.runway_number, g.runway_number_end);
                ui.columns(2, |cols| {
                    if crate::theme::slider_field(&mut cols[0], &t("Threshold A"), crate::theme::ValueField::new(&mut a, 0..=99)).changed() {
                        g.runway_number = Some(a);
                    }
                    if crate::theme::slider_field(&mut cols[1], &t("Threshold B"), crate::theme::ValueField::new(&mut b, 0..=99)).changed() {
                        g.runway_number_end = Some(b);
                    }
                });
                let (d0, d1) = dz_core::runway::designators_for(eff_hdg, g.runway_number, g.runway_number_end);
                ui.weak(format!("RWY {d0:02} / {d1:02}"));
            }
        }
        share_slider(ui, t("Surface decay and grass"), &mut g.decay);
        if g.surface != AirfieldSurface::GrassDirt {
            crate::theme::check_row(ui, &mut g.lights, &t("Runway edge and PAPI lights"));
        }
    });

    let badge_bld = if g.perimeter { t("Fenced") } else { t("Open") };
    crate::theme::section_badge(ui, &t("Buildings and perimeter"), false, Some((&badge_bld, pal.text_dim)), |ui| {
        share_slider(ui, t(if g.kind == AirfieldKind::Military { "HAS shelters and tents" } else { "Extra hangars" }), &mut g.shelters);
        share_slider(ui, t("Medical evacuation camp"), &mut g.medical_evac);
        crate::theme::check_row(ui, &mut g.perimeter, &t("Perimeter fence and gate"));
        if g.perimeter {
            crate::theme::slider_field(ui, &t("Fence spacing"), crate::theme::ValueField::new(&mut g.fence_spacing, -2.0..=10.0).suffix(" m"))
                .on_hover_text(t("Gap between fence pieces; negative values overlap them."));
        }
        crate::theme::check_row(ui, &mut g.add_keypoint, &t("Add map Airport keypoint"));
    });

    let n_presets = g.presets.count();
    let badge_presets = if n_presets == 0 { t("Default") } else { tf("{0} custom", &[&n_presets.to_string()]) };
    crate::theme::section_badge(ui, &t("Element prefabs"), false, Some((&badge_presets, pal.text_dim)), |ui| {
        prefab_slot(ui, &t("Hangars"), "af_preset_hangars", &mut g.presets.hangars, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Shelters"), "af_preset_shelters", &mut g.presets.shelters, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Barracks"), "af_preset_barracks", &mut g.presets.barracks, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Camps and tents"), "af_preset_camps", &mut g.presets.camps, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Vehicles and wrecks"), "af_preset_vehicles", &mut g.presets.vehicles, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Airfield details"), "af_preset_details", &mut g.presets.details, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        object_preset_slot(ui, &t("Perimeter fence"), "af_preset_fence", &mut g.presets.perimeter_fence, &cx.object_items, &cx.thumbs, cx.selected_preset);
    });

    let badge_gnd = if g.flatten { t("Levelled") } else { t("Natural") };
    crate::theme::section_badge(ui, &t("Ground and access"), false, Some((&badge_gnd, pal.text_dim)), |ui| {
        crate::theme::check_row(ui, &mut g.flatten, &t("Level runway plateau"));
        crate::theme::check_row(ui, &mut g.clear, &t("Clear trees and approach paths"));
        crate::theme::check_row(ui, &mut g.paint, &t("Paint concrete and grass"));
        if g.paint {
            layer_pick(ui, "af_conc_surf", t("Concrete and aprons"), &mut g.concrete_surface, &cx.layers, &cx.layer_pics);
            layer_pick(ui, "af_yard_surf", t("Airfield ground (grass)"), &mut g.yard_surface, &cx.layers, &cx.layer_pics);
        }
        crate::theme::check_row(ui, &mut g.road, &t("Access road"));
        if g.road && !p.families.is_empty() {
            row(ui, &t("Road type"), |ui| {
                egui::ComboBox::from_id_salt("af_road_family")
                    .width(ui.available_width().max(80.0))
                    .selected_text(g.road_family.clone())
                    .truncate()
                    .show_ui(ui, |ui| {
                        for f in &p.families {
                            ui.selectable_value(&mut g.road_family, f.clone(), f);
                        }
                    });
            });
            crate::theme::slider_field(ui, &t("Join road within"), crate::theme::ValueField::new(&mut g.link_road, 0.0..=800.0).suffix(" m"));
        }
    });
    if (g.kind, g.size, g.surface, g.seed, g.heading, g.runway_length, g.runway_width) != before_geom {
        g.fitted_perimeter.clear();
    }
    let _ = p.by_point;
}
