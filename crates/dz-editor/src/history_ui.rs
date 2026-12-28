//! The History tab beside the Outliner: every step of the project that Undo can take back,
//! oldest at the top. A click goes to the state right after a step; the steps undone that way
//! stay below, dimmed, and a click on one brings it back. A new change takes their place, as
//! after Undo.
use crate::app::App;
use crate::i18n::{t, tf};
use crate::{icons, theme};
use dz_core::edit::Change;
use eframe::egui::{self, RichText};

const ROW: f32 = 22.0;

/// The icon of what a step changed.
fn icon(c: &Change) -> &'static str {
    match c {
        Change::Height(_) | Change::WholeHeight(_) | Change::Modifiers(_) => icons::MOUNTAINS,
        Change::Mask(_) | Change::WholeMask(_) | Change::MaskMods(_) | Change::SurfaceLayers(_) => icons::PAINT_BRUSH,
        Change::Objects(_) | Change::GroundParts(_) => icons::CUBE,
        Change::ObjectLayers(_) => icons::STACK,
        Change::Shapes(_) => icons::POLYGON,
        Change::Routes(_) | Change::RoadNet(_) => icons::ROAD_HORIZON,
        Change::KeyPoints(_) => icons::MAP_PIN,
        Change::Mission(_) => icons::HARD_DRIVES,
        Change::Generators(_) | Change::Planner(_) => icons::MAGIC_WAND,
        Change::Satellite(_) => icons::GLOBE_HEMISPHERE_WEST,
        Change::Holes(_) => icons::SELECTION_SLASH,
        Change::Authors(_) => icons::USERS,
        // A step of several parts is known by its most telling one: a generator moves objects and
        // terrain too, and a road does.
        Change::Group(list) => {
            let telling = |c: &&Change| match c {
                // The whole terrain moved, and all that has a height with it.
                Change::WholeHeight(_) => 0,
                Change::Generators(_) => 1,
                Change::Routes(_) | Change::RoadNet(_) => 2,
                Change::Objects(o) if !o.is_empty() => 3,
                _ => 4,
            };
            list.iter().min_by_key(telling).map_or(icons::STACK, icon)
        }
    }
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let Some(doc) = &app.doc else { return };
    let (done, all) = doc.history.steps();
    let mut go = None;
    if all == 0 {
        ui.add_space(16.0);
        ui.vertical_centered(|ui| ui.add(egui::Label::new(RichText::new(t("Nothing was changed yet. Every change you make is listed here.")).color(theme::pal().text_dim)).wrap()));
        return;
    }
    ui.horizontal(|ui| {
        if ui.add_enabled(done > 0, egui::Button::new(icons::ARROW_U_UP_LEFT)).on_hover_text(t("Undo")).clicked() { go = Some(done - 1); }
        if ui.add_enabled(done < all, egui::Button::new(icons::ARROW_U_UP_RIGHT)).on_hover_text(t("Redo")).clicked() { go = Some(done + 1); }
        let count = if done < all { tf("{0} steps, {1} undone", &[&all.to_string(), &(all - done).to_string()]) } else { tf("{0} steps", &[&all.to_string()]) };
        ui.add(egui::Label::new(RichText::new(count).small().color(theme::pal().text_dim)).truncate());
    });
    ui.add_space(2.0);
    // The current step comes into view when it changes, by a click elsewhere or a new change.
    let seen = egui::Id::new("history_seen");
    let now = (done, all, doc.history.pushed);
    let moved = ui.data(|d| d.get_temp::<(usize, usize, u64)>(seen)) != Some(now);
    ui.data_mut(|d| d.insert_temp(seen, now));
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut area = egui::ScrollArea::vertical().id_salt("history").auto_shrink([false, false]);
    if moved {
        let last = ui.data(|d| d.get_temp::<(f32, f32)>(seen.with("scroll")));
        let (offset, height) = last.unwrap_or((0.0, ui.available_height()));
        let top = done as f32 * ROW;
        if top < offset || top + ROW > offset + height {
            area = area.vertical_scroll_offset((top - (height - ROW) * 0.5).max(0.0));
        }
    }
    // Row 0 is the state before the first step, row `k` the one right after step `k - 1`.
    let out = area.show_rows(ui, ROW, all + 1, |ui, range| {
        for k in range {
            let undone = k > done;
            let (glyph, name) = match k.checked_sub(1).and_then(|i| doc.history.step(i)) {
                Some((label, change)) => (icon(change), label.to_string()),
                None => (icons::FLAG, t("Before the first step")),
            };
            let dim = |c: egui::Color32| if undone { c.gamma_multiply(0.45) } else { c };
            let mut text = RichText::new(name);
            if undone { text = text.color(dim(theme::pal().text)); }
            let number = if k > 0 { k.to_string() } else { String::new() };
            let r = theme::list_row(ui, k == done, glyph, dim(theme::pal().text_dim), text, &number);
            let tip = if undone { t("Undone. Click to do the steps again up to this one; a new change takes their place.") } else if k == done { t("The project is at this step.") } else { t("Click to go back to right after this step. The later ones stay listed until you change something.") };
            if r.on_hover_text(tip).clicked() && k != done { go = Some(k); }
        }
    });
    ui.data_mut(|d| d.insert_temp(seen.with("scroll"), (out.state.offset.y, out.inner_rect.height())));
    if let Some(step) = go {
        app.go_to_step(step);
        ui.ctx().request_repaint();
    }
}
