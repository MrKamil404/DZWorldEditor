//! The Military base generator in the editor: its settings, map outline, and running it.
//! The generation logic itself lives in [`dz_core::military`].
use super::*;
use dz_core::military::{self, MilitaryGen, MilitaryLayout, MilitaryPurpose, MilitarySize, MilitaryStyle};
use dz_core::town::{self, Area};

/// What the panel needs to know besides the generator's own settings.
pub(super) struct PanelContext {
    /// Road types to choose from.
    families: Vec<String>,
    /// The base is placed at a point, so its size is given by its radius.
    by_point: bool,
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Military(_) = kind else { return None };
    let target = id.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)).map(|g| &g.target);
    Some(PanelContext {
        families: app.road_families.clone(),
        by_point: target.is_none_or(|t| matches!(t, GenTarget::Point(_) | GenTarget::Map)),
    })
}

fn area_of(w: &World, target: &GenTarget, g: &MilitaryGen) -> Option<Area> {
    match target {
        GenTarget::Point(p) => Some(Area::round(*p, g.radius)),
        GenTarget::Map => {
            let s = w.meta.size_m() * 0.5;
            Some(Area::round([s, s], g.radius))
        }
        _ => Area::of(target.shapes(w, ShapeKind::Polygon).into_iter().map(|s| s.points).collect()),
    }
}

/// The outline of the selected military base when placed at a point, drawn over the map.
pub fn outlines(app: &App) -> Vec<(Vec<[f32; 2]>, f32)> {
    let Some(g) = app.selected_generator.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)) else { return Vec::new() };
    let GeneratorKind::Military(m) = &g.kind else { return Vec::new() };
    if !m.fitted_perimeter.is_empty() && !g.objects.is_empty() {
        let mut ring = m.fitted_perimeter.clone();
        if let Some(&first) = ring.first() {
            ring.push(first);
        }
        return vec![(ring, 1.0)];
    }
    let GenTarget::Point(p) = &g.target else { return Vec::new() };
    let ring = |r: f32| {
        (0..=72)
            .map(|k| {
                let (s, co) = (k as f32 / 72.0 * std::f32::consts::TAU).sin_cos();
                [p[0] + s * r, p[1] + co * r]
            })
            .collect()
    };
    vec![(ring(m.radius), 1.0)]
}

pub(super) fn run(app: &mut App, id: u64) {
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let Some(inst) = w.generators.iter().find(|g| g.id == id) else { return };
    let GeneratorKind::Military(g) = &inst.kind else { return };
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
        let mut made = military::build(&mut copy, &db, &catalog, &area, &g, job)?;
        let models = model_list(&copy);
        prewarm_models(&db, &models);
        job.stage("Painting the base grounds");
        let paint: Vec<(u8, &[Vec<[f32; 2]>])> = made.paint.iter().map(|p| (p.layer, p.polygons.as_slice())).collect();
        let mut tiles = dz_core::landscape::polygon_tiles(&copy, &paint);
        let dropped = dz_core::maskmod::keep_tile_limit(&copy, &mut tiles);
        made.paint.clear();
        let perimeter = std::mem::take(&mut made.perimeter);
        let (buildings, forts, total) = (made.homes, made.others, made.objects.len());
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = a.doc.as_mut() else { return };
            if !d.world.generators.iter().any(|g| g.id == id) { return; }
            let same = d.history.revision == start;
            let put = town::put(&mut d.world, &db, id, made, &models);
            if let Some(GeneratorKind::Military(m)) = d.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                m.fitted_perimeter = perimeter;
            }
            d.history.push(label.clone(), Change::Group(put.changes));
            d.dirty.objects = true;
            a.selection.retain(|i| d.world.objects.get(*i).is_some());
            a.selection_rev += 1;
            (a.line.selected_route, a.line.selected_point) = (None, None);
            if let Some(r) = put.area { a.height_changed(r); }
            let earlier = a.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).and_then(|g| g.mask_modifier);
            let painted = if tiles.is_empty() {
                if let Some(m) = earlier { crate::maskmods::remove(a, m, &label); }
                earlier.is_some()
            } else {
                crate::maskmods::store_checked(a, Some(id), dz_core::maskmod::MaskKind::Paint, label.clone(), tiles, same.then_some(dropped)).is_some()
            };
            if let Some(d) = a.doc.as_mut().filter(|_| painted) { d.history.group_last(2, label.clone()); }
            if buildings == 0 {
                a.warn(t("No building fits here. Try flatter ground, a larger area or a higher slope limit."));
            } else {
                a.info(tf("{0}: {1} military buildings, {2} fortifications, {3} objects", &[&label, &buildings.to_string(), &forts.to_string(), &total.to_string()]));
            }
        }) as Finish)
    });
}

// ---------------------------------------------------------------- settings UI

fn share(ui: &mut egui::Ui, label: String, v: &mut f32) {
    let mut p = (*v * 100.0).round();
    row(ui, &label, |ui| {
        if ui.add(crate::theme::ValueField::new(&mut p, 0.0..=100.0).suffix(" %")).changed() {
            *v = p / 100.0;
        }
    });
}

fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, salt: impl std::hash::Hash, value: &mut T, all: &[T], name: impl Fn(T) -> &'static str) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(salt).selected_text(t(name(*value))).show_ui(ui, |ui| {
        for v in all {
            ui.selectable_value(value, *v, t(name(*v)));
        }
    });
    *value != before
}

pub(super) fn panel(ui: &mut egui::Ui, g: &mut MilitaryGen, cx: &KindContext) {
    let Some(p) = &cx.military else { return };
    let before_geom = (g.style, g.size, g.purpose, g.layout, g.seed, g.radius.to_bits());
    let (mut style, mut size, mut purpose) = (g.style, g.size, g.purpose);
    let mut changed = false;
    row(ui, &t("Base role"), |ui| {
        changed |= choice(ui, "mil_purpose", &mut purpose, &MilitaryPurpose::ALL, MilitaryPurpose::name);
    });
    row(ui, &t("Base size"), |ui| {
        changed |= choice(ui, "mil_size", &mut size, &MilitarySize::ALL, MilitarySize::name);
    });
    row(ui, &t("Built like on"), |ui| {
        changed |= choice(ui, "mil_style", &mut style, &MilitaryStyle::ALL, MilitaryStyle::name);
    });
    let reset = ui
        .small_button(crate::icons::with(crate::icons::ARROW_COUNTER_CLOCKWISE, &t("Default settings")))
        .on_hover_text(t("Fills in all settings below as for a new military base of this role and size."))
        .clicked();
    if changed || reset {
        let seed = g.seed;
        *g = MilitaryGen::preset(style, size, purpose);
        g.seed = seed;
    }
    row(ui, &t("Layout"), |ui| {
        choice(ui, "mil_layout", &mut g.layout, &MilitaryLayout::ALL, MilitaryLayout::name);
    });
    if !cx.hide_seed {
        row(ui, &t("Seed"), |ui| {
            ui.add(egui::DragValue::new(&mut g.seed));
            if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Another seed")).clicked() {
                g.seed = g.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16;
            }
        });
    }
    if p.by_point {
        number(ui, t("Radius"), &mut g.radius, 36.0..=260.0);
    }
    count_row(ui, t("Main buildings"), &mut g.buildings, 2..=28);

    let mut fixed = g.heading.is_some();
    if crate::theme::check(ui, &mut fixed, t("Fixed entrance direction")).changed() {
        g.heading = fixed.then_some(0.0);
    }
    if let Some(h) = &mut g.heading {
        row(ui, &t("Direction °"), |ui| {
            ui.add(crate::theme::ValueField::new(h, 0.0..=360.0).suffix(" °"));
        });
    }

    group(ui, "mil_defences", t("Perimeter and defences"), true, |ui| {
        crate::theme::check(ui, &mut g.perimeter, t("Perimeter wall or Hesco ring"));
        if g.perimeter {
            crate::theme::slider_field(ui, &t("Fence spacing"), crate::theme::ValueField::new(&mut g.fence_spacing, -2.0..=10.0).suffix(" m"))
                .on_hover_text(t("Gap between wall or fence pieces; negative values overlap them."));
        }
        crate::theme::check(ui, &mut g.watchtowers, t("Corner watchtowers"));
        ui.scope(|ui| share(ui, t("Fortifications"), &mut g.fortifications))
            .response
            .on_hover_text(t("Hesco barriers, sandbag nests, razorwire, dragon's teeth, concrete blocks and hedgehogs."));
        ui.scope(|ui| share(ui, t("Tents and camo nets"), &mut g.tents_and_camo))
            .response
            .on_hover_text(t("Military tents, field medical tents and camouflage netting."));
    });

    let pal = crate::theme::pal();
    let n_presets = g.presets.count();
    let badge_presets = if n_presets == 0 { t("Default") } else { tf("{0} custom", &[&n_presets.to_string()]) };
    crate::theme::section_badge(ui, &t("Element prefabs"), false, Some((&badge_presets, pal.text_dim)), |ui| {
        prefab_slot(ui, &t("HQ and command"), "mil_preset_hq", &mut g.presets.hq, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Barracks"), "mil_preset_barracks", &mut g.presets.barracks, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Tents and camo"), "mil_preset_tents", &mut g.presets.tents, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Watchtowers"), "mil_preset_watchtowers", &mut g.presets.watchtowers, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Fortifications"), "mil_preset_forts", &mut g.presets.fortifications, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Military vehicles"), "mil_preset_vehicles", &mut g.presets.vehicles, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Supply containers"), "mil_preset_containers", &mut g.presets.containers, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        prefab_slot(ui, &t("Base details"), "mil_preset_details", &mut g.presets.details, &cx.prefab_items, &cx.thumbs, cx.selected_prefab);
        object_preset_slot(ui, &t("Perimeter fence"), "mil_preset_fence", &mut g.presets.perimeter_fence, &cx.object_items, &cx.thumbs, cx.selected_preset);
    });

    group(ui, "mil_equipment", t("Vehicles, containers and details"), false, |ui| {
        share(ui, t("Military vehicles"), &mut g.vehicles);
        share(ui, t("Supply containers"), &mut g.containers);
        ui.scope(|ui| share(ui, t("Base details"), &mut g.details))
            .response
            .on_hover_text(t("Supply crates, pallets, gun racks, portable toilets, fuel tanks, floodlights, oil stains and weeds."));
        share(ui, t("Trees and bushes"), &mut g.foliage);
    });

    group(ui, "mil_road", t("Access road"), false, |ui| {
        crate::theme::check(ui, &mut g.road, t("Access road"));
        if g.road {
            if !p.families.is_empty() {
                row(ui, &t("Road type"), |ui| {
                    egui::ComboBox::from_id_salt("mil_road_family")
                        .selected_text(g.road_family.clone())
                        .truncate()
                        .show_ui(ui, |ui| {
                            for f in &p.families {
                                ui.selectable_value(&mut g.road_family, f.clone(), f);
                            }
                        });
                });
            }
            number(ui, t("Join road within m"), &mut g.link_road, 0.0..=600.0);
        }
    });

    group(ui, "mil_ground", t("Ground"), false, |ui| {
        number(ui, t("Max slope"), &mut g.max_slope, 2.0..=30.0);
        crate::theme::check(ui, &mut g.flatten, t("Level the ground under buildings"));
        crate::theme::check(ui, &mut g.clear, t("Clear trees and bushes"));
        crate::theme::check(ui, &mut g.paint, t("Paint surfaces"));
        if g.paint {
            layer_pick(ui, "mil_conc_surf", t("Concrete and aprons"), &mut g.concrete_surface, &cx.layers, &cx.layer_pics);
            layer_pick(ui, "mil_yard_surf", t("Dirt and gravel"), &mut g.yard_surface, &cx.layers, &cx.layer_pics);
        }
    });
    if (g.style, g.size, g.purpose, g.layout, g.seed, g.radius.to_bits()) != before_geom {
        g.fitted_perimeter.clear();
    }
}
