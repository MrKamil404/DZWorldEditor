//! The map's lists of models left out of a whole-map job: baking objects into the satellite image
//! (`WorldMeta::bake_skip`) and the generator "Snow on buildings" (`WorldMeta::snow_skip`). An entry
//! is a whole model path or a part of one (`\wrecks\`); `dz_core::world::model_listed` matches them.

use crate::app::App;
use crate::i18n::{t, tf};
use eframe::egui;

/// Which list of left-out models.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SkipList {
    /// Baking objects into the satellite image.
    Bake,
    /// The generator "Snow on buildings".
    Snow,
    /// The generator "Ivy on buildings".
    Ivy,
}

impl SkipList {
    fn list(self, meta: &dz_core::world::WorldMeta) -> &Vec<String> {
        match self {
            SkipList::Bake => &meta.bake_skip,
            SkipList::Snow => &meta.snow_skip,
            SkipList::Ivy => &meta.ivy_skip,
        }
    }
    fn list_mut(self, meta: &mut dz_core::world::WorldMeta) -> &mut Vec<String> {
        match self {
            SkipList::Bake => &mut meta.bake_skip,
            SkipList::Snow => &mut meta.snow_skip,
            SkipList::Ivy => &mut meta.ivy_skip,
        }
    }
    /// Whether every one of `models` is on the list by its whole path.
    pub fn holds_all(self, app: &App, models: &[String]) -> bool {
        app.doc.as_ref().is_some_and(|d| {
            let list = self.list(&d.world.meta);
            models.iter().all(|m| list.iter().any(|s| s.eq_ignore_ascii_case(m)))
        })
    }
    /// Its name in the menu Leave out, and what it does.
    fn menu_text(self) -> (String, String) {
        match self {
            SkipList::Bake => (t("Satellite bake"), t("Baking objects into the satellite image skips these models.")),
            SkipList::Snow => (t("Snow"), t("The generator Snow on buildings puts no snow on these models. They still keep snow off what is under them.")),
            SkipList::Ivy => (t("Ivy"), t("The generator Ivy on buildings puts no ivy on these models.")),
        }
    }
}

/// The menu Leave out of a context menu of models: a tick for each list, on when all `models`
/// are on it. Gives the list to change and whether they go on it.
pub fn leave_out_menu(app: &App, ui: &mut egui::Ui, models: &[String]) -> Option<(SkipList, bool)> {
    let mut out = None;
    ui.menu_button(t("Leave out"), |ui| {
        for which in [SkipList::Bake, SkipList::Snow, SkipList::Ivy] {
            let on = which.holds_all(app, models);
            let (text, hover) = which.menu_text();
            let mut tick = on;
            if ui.checkbox(&mut tick, text).on_hover_text(hover).clicked() {
                out = Some((which, !on));
                ui.close_menu();
            }
        }
    });
    out
}

/// Puts models on `which` list, or takes them off it.
pub fn set(app: &mut App, which: SkipList, models: &[String], skip: bool) {
    let Some(d) = &mut app.doc else { return };
    let list = which.list_mut(&mut d.world.meta);
    for m in models {
        list.retain(|s| !s.eq_ignore_ascii_case(m));
        if skip {
            list.push(m.clone());
        }
    }
    let count = list.len().to_string();
    d.history.revision += 1;
    app.info(match which {
        SkipList::Bake => tf("{0} models on the list left out of the satellite bake", &[&count]),
        SkipList::Snow => tf("{0} models on the list left out of the snow", &[&count]),
        SkipList::Ivy => tf("{0} models on the list left out of the ivy", &[&count]),
    });
}

/// The list of models and path parts left out, with quick chips for common folders and a field
/// to add one.
pub fn list_ui(app: &mut App, ui: &mut egui::Ui, which: SkipList) {
    let Some(d) = &app.doc else { return };
    let list = which.list(&d.world.meta).clone();
    let name = match which {
        SkipList::Bake => t("Left out when baking the whole map"),
        SkipList::Snow => t("Left out of the snow"),
        SkipList::Ivy => t("Left out of the ivy"),
    };
    let title = if list.is_empty() { name } else { format!("{name} ({})", list.len()) };
    crate::theme::subsection(ui, &title, false, |ui| {
        // Quick toggle chips for common folders.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for (name, part) in [("Wrecks", "\\wrecks\\"), ("Fences and walls", "\\walls\\"), ("Signs", "\\signs\\"), ("Furniture", "\\furniture\\")] {
                let on = list.iter().any(|s| s == part);
                if crate::theme::tool_button(ui, on, &t(name)).on_hover_text(tf("Leaves out every model whose path holds {0}", &[part])).clicked() {
                    set(app, which, &[part.to_string()], !on);
                }
            }
        });
        if !list.is_empty() {
            ui.add_space(4.0);
            let mut remove = None;
            let back = match which {
                SkipList::Bake => t("Bake it again"),
                SkipList::Snow => t("Put snow on it again"),
                SkipList::Ivy => t("Put ivy on it again"),
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for (i, s) in list.iter().enumerate() {
                    let chip = egui::Button::new(egui::RichText::new(format!("{s}  {}", crate::icons::X)).small())
                        .fill(crate::theme::pal().section)
                        .stroke(egui::Stroke::new(1.0_f32, crate::theme::pal().border))
                        .corner_radius(3.0);
                    if ui.add(chip).on_hover_text(&back).clicked() {
                        remove = Some(i);
                    }
                }
            });
            if let Some(i) = remove {
                set(app, which, &[list[i].clone()], false);
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let id = egui::Id::new(("skip_list_text", which as u8));
            let mut text: String = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
            let edit = ui.add_sized(
                [(ui.available_width() - 28.0).max(80.0), 22.0],
                egui::TextEdit::singleline(&mut text).hint_text(t("Part of a model path")),
            );
            let add = ui.add_sized([24.0, 22.0], egui::Button::new(crate::icons::PLUS))
                .on_hover_text(t("Leave out the models whose path holds this text."))
                .clicked()
                || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if add && !text.trim().is_empty() {
                set(app, which, &[text.trim().to_string()], true);
                text.clear();
            }
            ui.data_mut(|d| d.insert_temp(id, text));
        });
    });
}
