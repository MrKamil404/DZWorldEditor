//! The Sea Ice generator in the editor: settings and running it (Sakhal `Ice_Sea` kit).
//! The generation logic lives in [`dz_core::sea_ice`].
use super::*;
use dz_core::sea_ice::{self, SeaIceGen, SeaIcePreset};

pub(super) fn run(app: &mut App, id: u64, label: String, g: SeaIceGen, polygons: Vec<MapShape>) {
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    let mut land = world.lite_land();
    land.objects = objects_but(world, id);
    let (area, bounds) = area_bounds(&polygons, world.meta.size_m());
    app.spawn(label, move |job| {
        let objects = sea_ice::build(&mut land, &g, area.as_ref(), Some(bounds), job)?;
        let models = model_list(&land);
        Ok(Box::new(move |a: &mut App| {
            let n = objects.len();
            store_generated(a, id, models, objects);
            if n == 0 {
                a.warn(t("No open water fits sea ice here. Place over the sea or widen the area."));
            }
        }) as Finish)
    });
}

fn share_slider(ui: &mut egui::Ui, label: String, v: &mut f32) {
    let mut p = (*v * 100.0).round();
    if crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(&mut p, 0.0..=100.0).suffix(" %")).changed() {
        *v = p / 100.0;
    }
}

pub(super) fn panel(ui: &mut egui::Ui, g: &mut SeaIceGen, cx: &KindContext) {
    let before = g.preset;
    row(ui, &t("Ice pattern"), |ui| {
        egui::ComboBox::from_id_salt("ice_preset")
            .width(ui.available_width().max(80.0))
            .truncate()
            .selected_text(t(g.preset.name()))
            .show_ui(ui, |ui| {
                for p in SeaIcePreset::ALL {
                    ui.selectable_value(&mut g.preset, p, t(p.name()));
                }
            });
    });
    if g.preset != before {
        let seed = g.seed;
        *g = SeaIceGen::preset(g.preset);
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

    let dim = crate::theme::pal().text_dim;
    let badge_zones = format!("{:.0} / {:.0} m", g.fast_ice_width, g.pack_ice_width);
    crate::theme::section_badge(ui, &t("Ice zones and leads"), true, Some((&badge_zones, dim)), |ui| {
        crate::theme::slider_field(ui, &t("Fast ice shelf width"), crate::theme::ValueField::new(&mut g.fast_ice_width, 0.0..=350.0).suffix(" m"));
        crate::theme::slider_field(ui, &t("Pack ice belt width"), crate::theme::ValueField::new(&mut g.pack_ice_width, 50.0..=600.0).suffix(" m"));
        share_slider(ui, t("Ice coverage"), &mut g.coverage);
        share_slider(ui, t("Open water leads"), &mut g.lead_intensity);
        crate::theme::slider_field(ui, &t("Drift wind angle"), crate::theme::ValueField::new(&mut g.drift_angle, 0.0..=359.0).suffix(" °"));
    });

    let badge_bridge = if g.navigable_bridges { format!("{:.1} m", g.max_jump_m) } else { t("Off") };
    crate::theme::section_badge(ui, &t("Bridges and safety"), false, Some((&badge_bridge, dim)), |ui| {
        crate::theme::check_row(ui, &mut g.navigable_bridges, &t("Navigable ice bridges"));
        if g.navigable_bridges {
            crate::theme::slider_field(ui, &t("Max jump gap"), crate::theme::ValueField::new(&mut g.max_jump_m, 1.5..=3.5).suffix(" m"));
        }
        crate::theme::slider_field(ui, &t("Min water depth"), crate::theme::ValueField::new(&mut g.min_water_depth, 0.3..=4.0).suffix(" m"));
        crate::theme::slider_field(ui, &t("Harbor clearance"), crate::theme::ValueField::new(&mut g.harbor_clearance, 0.0..=100.0).suffix(" m"));
        share_slider(ui, t("Stranded boat wrecks"), &mut g.poi_wrecks);
    });

    let badge_phys = format!("{:+.2} m", g.sea_level_offset);
    crate::theme::section_badge(ui, &t("Height and tilt"), false, Some((&badge_phys, dim)), |ui| {
        crate::theme::slider_field(ui, &t("Sea level offset"), crate::theme::ValueField::new(&mut g.sea_level_offset, -0.5..=0.5).suffix(" m"));
        crate::theme::slider_field(ui, &t("Floe tilt"), crate::theme::ValueField::new(&mut g.tilt_deg, 0.0..=5.0).suffix(" °"));
        ui.columns(2, |cols| {
            crate::theme::slider_field(&mut cols[0], &t("Min scale"), crate::theme::ValueField::new(&mut g.scale_min, 0.6..=1.2));
            crate::theme::slider_field(&mut cols[1], &t("Max scale"), crate::theme::ValueField::new(&mut g.scale_max, 0.8..=1.6));
        });
    });
}
