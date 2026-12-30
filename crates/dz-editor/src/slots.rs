//! Fields that hold a model or a preset, laid out alike everywhere, as the asset fields of
//! Unreal: in the row of their name, a picture on the left (larger under the pointer) that
//! takes what is dragged from the Content Browser, and on the right the name or a list to
//! choose from with a search field, over small buttons to take what is selected in the
//! Content Browser, show it there, or clear the field.
use crate::asset_browser::{Dragged, Pick};
use crate::i18n::t;
use crate::library_ui::LibDrag;
use crate::models::ThumbPeek;
use crate::theme::{self, PickItem};
use eframe::egui::{self, Color32, Stroke};

/// Side of the picture of a field: matches the 16px header + 4px gap + 22px control on the right.
const PICTURE: f32 = 42.0;

/// Where the Content Browser is asked to show something; read by it each frame.
fn reveal_id() -> egui::Id {
    egui::Id::new("slots_reveal")
}

/// Asks the Content Browser to show `pick` and select it.
pub fn request_reveal(ctx: &egui::Context, pick: Pick) {
    ctx.data_mut(|d| d.insert_temp(reveal_id(), Some(pick)));
}

/// What a field asked the Content Browser to show, once.
pub fn take_reveal(ctx: &egui::Context) -> Option<Pick> {
    ctx.data_mut(|d| d.remove_temp::<Option<Pick>>(reveal_id())).flatten()
}

/// The things dragged now, when they come from the Content Browser or a library.
fn dragged(ctx: &egui::Context) -> Vec<Pick> {
    if let Some(m) = egui::DragAndDrop::payload::<String>(ctx) {
        return vec![Pick::Model((*m).clone())];
    }
    if let Some(d) = egui::DragAndDrop::payload::<Dragged>(ctx) {
        return d.0.clone();
    }
    match egui::DragAndDrop::payload::<LibDrag>(ctx).as_deref() {
        Some(LibDrag::ObjectPreset(id)) => vec![Pick::Preset(*id)],
        Some(LibDrag::Prefab(id)) => vec![Pick::Prefab(*id)],
        Some(LibDrag::ForestPreset(n)) => vec![Pick::Forest(n.clone())],
        Some(LibDrag::SurfaceBiome(i)) => vec![Pick::Biome(*i)],
        _ => Vec::new(),
    }
}

/// What was dropped on `resp` this frame.
fn dropped(resp: &egui::Response) -> Vec<Pick> {
    if let Some(m) = theme::take::<String>(resp) {
        return vec![Pick::Model((*m).clone())];
    }
    if let Some(d) = theme::take::<Dragged>(resp) {
        return d.0.clone();
    }
    match theme::take::<LibDrag>(resp).as_deref() {
        Some(LibDrag::ObjectPreset(id)) => vec![Pick::Preset(*id)],
        Some(LibDrag::Prefab(id)) => vec![Pick::Prefab(*id)],
        Some(LibDrag::ForestPreset(n)) => vec![Pick::Forest(n.clone())],
        Some(LibDrag::SurfaceBiome(i)) => vec![Pick::Biome(*i)],
        _ => Vec::new(),
    }
}

/// The picture of a field: the model's, or an empty square; larger with its name under the
/// pointer. It takes what is dragged when `takes` says it would.
fn picture(ui: &mut egui::Ui, model: Option<&str>, thumbs: &ThumbPeek, takes: bool, hover: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(PICTURE, PICTURE), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, theme::pal().well);
    let tex = model.and_then(|m| thumbs.get(m));
    match tex {
        Some(tex) => {
            p.image(tex, rect.shrink(1.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.text(rect.center(), egui::Align2::CENTER_CENTER, crate::icons::CUBE, egui::FontId::proportional(16.0), theme::pal().text_dim);
        }
    }
    p.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, theme::pal().border), egui::StrokeKind::Inside);
    theme::drop_zone(&resp, takes);
    match tex {
        Some(tex) => resp.on_hover_ui(|ui| {
            ui.image((tex, egui::vec2(192.0, 192.0)));
            if !hover.is_empty() { ui.label(hover); }
        }),
        None if !hover.is_empty() => resp.on_hover_text(hover),
        None => resp,
    }
}

/// A small picture of a model in a list, larger under the pointer.
pub fn small_picture(ui: &mut egui::Ui, model: &str, thumbs: &ThumbPeek) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 2.0, theme::pal().well);
    if let Some(tex) = thumbs.get(model) {
        ui.painter().image(tex, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        resp.on_hover_ui(|ui| { ui.image((tex, egui::vec2(192.0, 192.0))); ui.label(model); });
    }
}

/// A compact borderless icon button in the slot's top header bar.
fn tool(ui: &mut egui::Ui, icon: &str, tip: String, enabled: bool, danger: bool) -> bool {
    let pal = theme::pal();
    let color = if !enabled {
        pal.text_dim.gamma_multiply(0.4)
    } else if danger {
        pal.danger
    } else {
        pal.text_dim
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(icon).size(11.5).color(color))
            .frame(false)
            .min_size(egui::vec2(18.0, 14.0)),
    )
    .on_hover_text(tip)
    .clicked()
}

/// The buttons in the slot's header bar, and a delete button when `remove` is given.
struct Tools {
    /// Something is selected in the Content Browser that the field can take.
    selected: bool,
    /// What "show in the Content Browser" shows.
    reveal: Option<Pick>,
    /// The field holds something to clear.
    clear: bool,
}

/// Compact header row: muted field label on the left, subtle icon actions on the right.
/// Returns `(use_selected, clear)`.
fn slot_header(ui: &mut egui::Ui, label: &str, t_: Tools, remove: Option<&mut bool>) -> (bool, bool) {
    let pal = theme::pal();
    let mut out = (false, false);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), 16.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().interact_size.y = 14.0;
            let btn_count = 2 + usize::from(t_.clear) + usize::from(remove.is_some());
            let btns_w = btn_count as f32 * 20.0;
            let label_w = (ui.available_width() - btns_w - 4.0).max(40.0);
            ui.allocate_ui_with_layout(egui::vec2(label_w, 16.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(label).size(11.0).color(pal.text_dim)).truncate());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if let Some(r) = remove {
                    if tool(ui, crate::icons::TRASH, t("Delete"), true, true) {
                        *r = true;
                    }
                }
                if t_.clear {
                    out.1 = tool(ui, crate::icons::X, t("Clear"), true, false);
                }
                if tool(ui, crate::icons::MAGNIFYING_GLASS, t("Show in the Content Browser"), t_.reveal.is_some(), false) {
                    if let Some(p) = t_.reveal {
                        request_reveal(ui.ctx(), p);
                    }
                }
                out.0 = tool(ui, crate::icons::ARROW_LEFT, t("Use the one selected in the Content Browser"), t_.selected, false);
            });
        },
    );
    out
}

/// Compact modern card wrapper shared by `model_slot` and `preset_slot`.
fn slot_frame<R>(ui: &mut egui::Ui, active: bool, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let pal = theme::pal();
    let stroke = if active { pal.accent.gamma_multiply(0.55) } else { pal.border };
    egui::Frame::new()
        .fill(pal.card)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(theme::round().widget)
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui)
        })
        .inner
}

/// A field holding the path of a model. `selected` is the model selected in the Content
/// Browser. Returns true when it changed.
pub fn model_slot(ui: &mut egui::Ui, label: &str, value: &mut String, selected: Option<&str>, thumbs: &ThumbPeek, remove: Option<&mut bool>) -> bool {
    let before = value.clone();
    let takes = dragged(ui.ctx()).iter().any(|p| matches!(p, Pick::Model(_)));
    let has = !value.is_empty();
    slot_frame(ui, has, |ui| {
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), PICTURE), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let model = has.then(|| value.clone());
            let pic = picture(ui, model.as_deref(), thumbs, takes, value);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), PICTURE), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let (use_it, clear) = slot_header(
                    ui,
                    label,
                    Tools { selected: selected.is_some(), reveal: has.then(|| Pick::Model(value.clone())), clear: has },
                    remove,
                );
                let name = value.rsplit('\\').next().unwrap_or("").trim_end_matches(".p3d").to_string();
                let shown = if name.is_empty() { t("Drop a model here") } else { name };
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
                let pal = theme::pal();
                ui.painter().rect_filled(rect, 3.0, pal.well);
                ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
                let colour = if value.is_empty() { pal.text_dim } else { pal.text_bright };
                let galley = ui.painter().layout_no_wrap(shown, egui::FontId::proportional(12.0), colour);
                ui.painter().with_clip_rect(rect.shrink(3.0)).galley(rect.left_center() + egui::vec2(6.0, -galley.size().y * 0.5), galley, colour);
                theme::drop_zone(&resp, takes);
                if !value.is_empty() { resp.clone().on_hover_text(value.as_str()); }
                for r in [&pic, &resp] {
                    if let Some(Pick::Model(m)) = dropped(r).into_iter().find(|p| matches!(p, Pick::Model(_))) {
                        *value = m;
                    }
                }
                if use_it {
                    if let Some(m) = selected { *value = m.to_string(); }
                }
                if clear { value.clear(); }
            });
        });
    });
    *value != before
}

/// A field holding a preset, chosen from `items` (each with the model its picture is of) in a
/// list with a search field, or dropped from the Content Browser. `none` is the choice of
/// nothing; `from_pick` turns what is dragged or selected in the Content Browser into a
/// choice, and `to_pick` a choice into what the Content Browser shows. Returns true when it
/// changed.
#[allow(clippy::too_many_arguments)]
pub fn preset_slot<K: PartialEq + Clone>(ui: &mut egui::Ui, label: &str, id: impl std::hash::Hash, value: &mut K, none: Option<(K, String)>, items: &[PickItem<K>], thumbs: &ThumbPeek, from_pick: &dyn Fn(&Pick) -> Option<K>, to_pick: &dyn Fn(&K) -> Option<Pick>, selected: Option<K>, remove: Option<&mut bool>) -> bool {
    let before = value.clone();
    let takes = dragged(ui.ctx()).iter().any(|p| from_pick(p).is_some());
    let is_none = none.as_ref().is_some_and(|n| n.0 == *value);
    slot_frame(ui, !is_none, |ui| {
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), PICTURE), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let current = items.iter().find(|i| i.key == *value);
            let model = current.and_then(|i| i.model.clone());
            let hover = current.map(|i| i.name.clone()).unwrap_or_default();
            let pic = picture(ui, model.as_deref(), thumbs, takes, &hover);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), PICTURE), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let (use_it, clear) = slot_header(
                    ui,
                    label,
                    Tools { selected: selected.is_some(), reveal: to_pick(value), clear: none.is_some() && !is_none },
                    remove,
                );
                let w = ui.available_width();
                theme::search_pick(ui, &id, value, none.clone(), items, &|m| thumbs.get(m), w);
                if let Some(k) = dropped(&pic).iter().find_map(|p| from_pick(p)) {
                    *value = k;
                }
                if use_it {
                    if let Some(k) = selected.clone() { *value = k; }
                }
                if clear {
                    if let Some((k, _)) = &none { *value = k.clone(); }
                }
            });
        });
    });
    *value != before
}
