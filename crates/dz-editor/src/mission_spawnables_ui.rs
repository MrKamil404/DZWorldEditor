//! Dedicated DayZ 1.30 `cfgspawnabletypes.xml` and `cfgrandompresets.xml` editor (`Tab::Spawnable`).

use super::*;
use dz_core::mission::spawnables::{
    self, BlockKind, DamageRange, SpwBlock, SpwBulkOp, SpwItem, SpwRow,
};
use std::collections::HashSet;

struct ListItem {
    file: String,
    idx: usize,
    name: String,
    kind: Option<BlockKind>,
    blocks_n: usize,
    overridden: bool,
}

fn collect_list_items(m: &Mission, presets_mode: bool) -> Vec<ListItem> {
    if presets_mode {
        let raw = spawnables::all_preset_rows(m);
        let mut seen: HashSet<(BlockKind, String)> = HashSet::new();
        raw.into_iter()
            .map(|(file, idx, b)| {
                let first = seen.insert((b.kind, b.name.to_ascii_lowercase()));
                ListItem {
                    file,
                    idx,
                    name: b.name,
                    kind: Some(b.kind),
                    blocks_n: b.items.len(),
                    overridden: !first,
                }
            })
            .collect()
    } else {
        let raw = spawnables::all_spawnable_rows(m);
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (_, _, r) in &raw {
            *counts.entry(r.name.to_ascii_lowercase()).or_default() += 1;
        }
        raw.into_iter()
            .map(|(file, idx, r)| {
                let overridden = counts.get(&r.name.to_ascii_lowercase()).copied().unwrap_or(0) > 1;
                ListItem {
                    file,
                    idx,
                    name: r.name,
                    kind: None,
                    blocks_n: r.blocks.len(),
                    overridden,
                }
            })
            .collect()
    }
}

pub fn open_for_name(app: &mut App, name: &str, presets_mode: bool) {
    app.mission.spw_mode_presets = presets_mode;
    app.mission.spw_filter = name.to_string();
    app.mission.spw_file = None;
    app.mission.spw_merged = false;
    app.mission.spw_roll.clear();
    if let Some(m) = mission(app) {
        if presets_mode {
            app.mission.spw_sel = spawnables::all_preset_rows(m)
                .into_iter()
                .find(|(_, _, b)| b.name.eq_ignore_ascii_case(name))
                .map(|(f, i, _)| (f, i));
        } else {
            app.mission.spw_sel = spawnables::all_spawnable_rows(m)
                .into_iter()
                .find(|(_, _, r)| r.name.eq_ignore_ascii_case(name))
                .map(|(f, i, _)| (f, i));
        }
    }
    app.mission.tab = Tab::Spawnable;
    app.mission.open = true;
}

pub fn tab(app: &mut App, ui: &mut egui::Ui) {
    let classes = class_index(app);
    let thumbs = app.thumbs.handle();
    let presets_mode = app.mission.spw_mode_presets;
    let (files, presets_lookup, preset_names_cargo, preset_names_att, items_list) = {
        let Some(m) = mission(app) else { return };
        let files = m.ce_files(if presets_mode { "randompresets" } else { "spawnabletypes" });
        if files.is_empty() {
            let missing = if presets_mode { "cfgrandompresets.xml" } else { "cfgspawnabletypes.xml" };
            let _ = m;
            if missing_file_card(ui, missing, &t("Make it")) {
                let root_tag = if presets_mode { "randompresets" } else { "spawnabletypes" };
                let ce_kind = if presets_mode { "randompresets" } else { "spawnabletypes" };
                edit_file(app, &t("Spawnable types"), missing, |m| {
                    m.put(missing, mission::FileData::Xml(mission::xml::XmlDoc::new(Element::new(root_tag))));
                    mission::ce::add_ce_file(m, "", missing, ce_kind, root_tag);
                });
                flush(app);
            }
            return;
        }
        let presets_lookup = spawnables::preset_map(m);
        let preset_names_cargo: Vec<String> = {
            let mut v: Vec<String> = presets_lookup
                .iter()
                .filter(|((k, _), _)| *k == BlockKind::Cargo)
                .map(|(_, (_, b))| b.name.clone())
                .collect();
            v.sort();
            v
        };
        let preset_names_att: Vec<String> = {
            let mut v: Vec<String> = presets_lookup
                .iter()
                .filter(|((k, _), _)| *k == BlockKind::Attachments)
                .map(|(_, (_, b))| b.name.clone())
                .collect();
            v.sort();
            v
        };
        let items_list = collect_list_items(m, presets_mode);
        (files, presets_lookup, preset_names_cargo, preset_names_att, items_list)
    };

    // Toolbar.
    theme::card(ui, theme::pal().border, |ui| {
        ui.horizontal_wrapped(|ui| {
            let before_mode = app.mission.spw_mode_presets;
            theme::segmented(
                ui,
                &mut app.mission.spw_mode_presets,
                &[
                    (false, t("Spawnable types"), icons::BACKPACK.to_string()),
                    (true, t("Random presets"), icons::DICE_FIVE.to_string()),
                ],
            );
            if app.mission.spw_mode_presets != before_mode {
                app.mission.spw_sel = None;
                app.mission.spw_file = None;
                app.mission.spw_merged = false;
                app.mission.spw_roll.clear();
            }
            ui.add(
                egui::TextEdit::singleline(&mut app.mission.spw_filter)
                    .hint_text(format!("{} {}", icons::MAGNIFYING_GLASS, t("Search...")))
                    .desired_width(180.0),
            );
            if files.len() > 1 {
                egui::ComboBox::from_id_salt("spw_file_filter")
                    .selected_text(app.mission.spw_file.clone().unwrap_or_else(|| t("All files")))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut app.mission.spw_file, None, t("All files"));
                        for f in &files {
                            ui.selectable_value(&mut app.mission.spw_file, Some(f.clone()), f);
                        }
                    });
            }
            if !app.mission.spw_filter.is_empty() || app.mission.spw_file.is_some() {
                if ui.add(egui::Button::new(icons::with(icons::X, &t("Reset"))).min_size(vec2(0.0, 22.0))).clicked() {
                    app.mission.spw_filter.clear();
                    app.mission.spw_file = None;
                }
            }
        });
    });

    ui.add_space(6.0);

    let needle = app.mission.spw_filter.to_ascii_lowercase();
    let shown: Vec<usize> = items_list
        .iter()
        .enumerate()
        .filter(|(_, it)| {
            if !needle.is_empty() && !it.name.to_ascii_lowercase().contains(&needle) {
                return false;
            }
            if app.mission.spw_file.as_ref().is_some_and(|f| f != &it.file) {
                return false;
            }
            true
        })
        .map(|(i, _)| i)
        .collect();

    let mut add_new: Option<(String, Element)> = None;
    let mut del_entry: Option<(String, usize)> = None;
    let mut bulk_op: Option<SpwBulkOp> = None;
    let mut row_edit: Option<(String, usize, Element)> = None;
    let mut extract_req: Option<(usize, String)> = None;
    let mut inline_req: Option<usize> = None;
    let mut rename_preset_req: Option<(BlockKind, String, String)> = None;
    let mut roll_trigger: Option<SpwRow> = None;

    ui.columns(2, |cols| {
        let ui = &mut cols[0];

        theme::card(ui, theme::pal().border, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.mission.spw_new_name)
                        .hint_text(if presets_mode { t("Preset name") } else { t("Class name") })
                        .desired_width(130.0),
                );
                if presets_mode {
                    egui::ComboBox::from_id_salt("spw_new_kind")
                        .width(95.0)
                        .selected_text(app.mission.spw_new_kind.tag())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut app.mission.spw_new_kind, BlockKind::Cargo, "cargo");
                            ui.selectable_value(&mut app.mission.spw_new_kind, BlockKind::Attachments, "attachments");
                        });
                }
                let can_add = !app.mission.spw_new_name.trim().is_empty();
                let target_file = app.mission.spw_file.clone().unwrap_or_else(|| files[0].clone());
                if ui.add_enabled_ui(can_add, |ui| accent_button(ui, icons::with(icons::PLUS, &t("Add")))).inner.clicked() {
                    let name = app.mission.spw_new_name.trim().to_string();
                    let el = if presets_mode {
                        SpwBlock {
                            kind: app.mission.spw_new_kind,
                            name: name.clone(),
                            preset: String::new(),
                            chance: Some(1.0),
                            items: Vec::new(),
                        }
                        .to_element(true)
                    } else {
                        SpwRow {
                            name: name.clone(),
                            ..Default::default()
                        }
                        .to_element()
                    };
                    add_new = Some((target_file, el));
                    app.mission.spw_new_name.clear();
                }
            });
        });
        ui.add_space(4.0);

        let list_h = (ui.available_height() - 165.0).max(120.0);
        dark_box(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("spw_list")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show_rows(ui, 22.0, shown.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for pos in range {
                        let it = &items_list[shown[pos]];
                        let active = app.mission.spw_sel.as_ref() == Some(&(it.file.clone(), it.idx));
                        let mut tag = format!("{}", it.blocks_n);
                        if it.overridden {
                            tag.push_str(" *");
                        }
                        if let Some(k) = it.kind {
                            tag = format!("{} · {}", k.tag(), tag);
                        }
                        let tint = if it.overridden { theme::pal().warn } else { theme::pal().kind_model };
                        let model = (!presets_mode).then(|| model_of_class(classes.as_deref(), &app.assets, &it.name)).flatten();
                        ui.horizontal(|ui| {
                            if !presets_mode {
                                type_thumb(ui, 20.0, model.as_deref(), &thumbs);
                            } else {
                                let icon = if it.kind == Some(BlockKind::Cargo) { icons::PACKAGE } else { icons::LINK };
                                ui.label(RichText::new(icon).color(theme::pal().kind_model));
                            }
                            if theme::list_row(ui, active, "", tint, &it.name, &tag).clicked() {
                                app.mission.spw_sel = Some((it.file.clone(), it.idx));
                                app.mission.spw_roll.clear();
                                app.mission.spw_rename_to = it.name.clone();
                            }
                        });
                    }
                });
        });

        ui.add_space(4.0);
        section(ui, &icons::with(icons::SLIDERS_HORIZONTAL, &t("Bulk edit")), false, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("Chance ×")).small().color(theme::pal().text_dim));
                ui.add(egui::DragValue::new(&mut app.mission.spw_bulk_factor).range(0.0..=10.0).speed(0.05).max_decimals(2));
                if std_button(ui, t("Apply")).clicked() {
                    bulk_op = Some(SpwBulkOp::ScaleChance(app.mission.spw_bulk_factor));
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.mission.spw_bulk_old).hint_text(t("Old item")).desired_width(88.0));
                ui.add(egui::TextEdit::singleline(&mut app.mission.spw_bulk_new).hint_text(t("New item")).desired_width(88.0));
                let ok = !app.mission.spw_bulk_old.trim().is_empty() && !app.mission.spw_bulk_new.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new(t("Replace")).min_size(vec2(0.0, 22.0))).clicked() {
                    bulk_op = Some(SpwBulkOp::ReplaceItem {
                        old_name: app.mission.spw_bulk_old.trim().to_string(),
                        new_name: app.mission.spw_bulk_new.trim().to_string(),
                    });
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(!app.mission.spw_bulk_old.trim().is_empty(), egui::Button::new(t("Remove item")).min_size(vec2(0.0, 22.0))).clicked() {
                    bulk_op = Some(SpwBulkOp::RemoveItem(app.mission.spw_bulk_old.trim().to_string()));
                }
                if !presets_mode && std_button(ui, t("Clear damage")).clicked() {
                    bulk_op = Some(SpwBulkOp::ClearDamage);
                }
            });
        });
        let ui = &mut cols[1];

        let (sel_el, sel_merged, sel_default_dmg, sel_warnings) = {
            let Some(m) = mission(app) else { return };
            let sel_el = app.mission.spw_sel.as_ref().and_then(|(sf, si)| {
                m.xml(sf).and_then(|d| d.root.children.get(*si)).and_then(|n| match n {
                    Node::Element(e) => Some((sf.clone(), *si, e.clone())),
                    _ => None,
                })
            });
            let (sel_merged, sel_default_dmg, sel_warnings) = match &sel_el {
                Some((_sf, _, e)) if presets_mode => {
                    let w = SpwBlock::try_read(e)
                        .map(|b| {
                            let as_row = SpwRow { name: b.name.clone(), blocks: vec![b.clone()], ..Default::default() };
                            spawnables::row_checks(m, &as_row, Some(b.kind), classes.as_deref())
                        })
                        .unwrap_or_default();
                    (None, None, w)
                }
                Some((sf, _, e)) => {
                    let r = SpwRow::read(e);
                    let merged = if app.mission.spw_merged {
                        spawnables::merge_spawnable_type(m, &r.name)
                    } else {
                        None
                    };
                    let dmg = spawnables::file_default_damage(m, sf);
                    let w = spawnables::row_checks(m, merged.as_ref().unwrap_or(&r), None, classes.as_deref());
                    (merged, dmg, w)
                }
                None => (None, None, Vec::new()),
            };
            (sel_el, sel_merged, sel_default_dmg, sel_warnings)
        };

        let Some((sel_file, sel_idx, el)) = sel_el else {
            empty_card(ui, icons::BACKPACK, &t("Pick a spawnable type or preset."));
            return;
        };

        if presets_mode {
            let Some(orig_block) = SpwBlock::try_read(&el) else {
                empty_card(ui, icons::DICE_FIVE, &t("Pick a spawnable type or preset."));
                return;
            };
            let mut block = orig_block.clone();
            egui::ScrollArea::vertical().id_salt("spw_detail").auto_shrink([false, false]).show(ui, |ui| {
                theme::card(ui, theme::pal().border, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        theme::details_head(ui, icons::DICE_FIVE, theme::pal().kind_model, &block.name, &sel_file);
                        if std_button(ui, icons::with(icons::COPY, &t("Duplicate"))).clicked() {
                            let mut c = block.clone();
                            c.name = format!("{}_copy", block.name);
                            add_new = Some((sel_file.clone(), c.to_element(true)));
                        }
                        if danger_button(ui, icons::with(icons::TRASH, &t("Delete"))).clicked() {
                            del_entry = Some((sel_file.clone(), sel_idx));
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("Rename with refs")).small().color(theme::pal().text_dim));
                        if app.mission.spw_rename_to.is_empty() {
                            app.mission.spw_rename_to = block.name.clone();
                        }
                        ui.add(egui::TextEdit::singleline(&mut app.mission.spw_rename_to).desired_width(170.0));
                        let new_n = app.mission.spw_rename_to.trim().to_string();
                        if ui.add_enabled(!new_n.is_empty() && new_n != orig_block.name, egui::Button::new(t("Rename")).min_size(vec2(0.0, 22.0))).clicked() {
                            rename_preset_req = Some((orig_block.kind, orig_block.name.clone(), new_n));
                        }
                    });
                });

                ui.add_space(4.0);
                show_warnings(ui, &sel_warnings);

                let (_, items_resolved) = spawnables::resolve_block(&block, &presets_lookup);
                let odds = spawnables::item_odds(&items_resolved, block.chance.unwrap_or(1.0));
                section(ui, &icons::with(icons::DICE_FIVE, &format!("<{} name=\"{}\">", block.kind.tag(), block.name)), true, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("kind").small().color(theme::pal().text_dim));
                        theme::segmented(ui, &mut block.kind, &[
                            (BlockKind::Cargo, "cargo".into(), String::new()),
                            (BlockKind::Attachments, "attachments".into(), String::new()),
                        ]);
                        chance_field(ui, &mut block.chance, "chance", 1.0);
                    });
                    ui.add_space(4.0);
                    items_editor(ui, "", &mut block.items, &odds, block.kind, classes.as_deref(), &app.assets, &thumbs, &mut app.mission.spw_slot_pick, &preset_names_cargo, &preset_names_att, 0);
                });

                if block != orig_block {
                    let mut updated = el.clone();
                    block.write(&mut updated, true);
                    row_edit = Some((sel_file.clone(), sel_idx, updated));
                }
            });
        } else {
            let orig_row = SpwRow::read(&el);
            let mut row = orig_row.clone();
            let merged_row = sel_merged;
            let default_dmg = sel_default_dmg;

            egui::ScrollArea::vertical().id_salt("spw_detail").auto_shrink([false, false]).show(ui, |ui| {
                let model = model_of_class(classes.as_deref(), &app.assets, &row.name);
                ui.horizontal(|ui| {
                    type_thumb(ui, 54.0, model.as_deref(), &thumbs);
                    ui.vertical(|ui| {
                        theme::details_head(ui, icons::BACKPACK, theme::pal().kind_model, &row.name, &sel_file);
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut app.mission.spw_merged, t("Merged view"));
                            if accent_button(ui, icons::with(icons::DICE_FIVE, &t("Preview (Roll)"))).clicked() {
                                roll_trigger = Some(merged_row.clone().unwrap_or_else(|| row.clone()));
                            }
                            if std_button(ui, icons::with(icons::COPY, &t("Duplicate"))).clicked() {
                                let mut c = row.clone();
                                c.name = format!("{}_copy", row.name);
                                add_new = Some((sel_file.clone(), c.to_element()));
                            }
                            if danger_button(ui, icons::with(icons::TRASH, &t("Delete"))).clicked() {
                                del_entry = Some((sel_file.clone(), sel_idx));
                            }
                        });
                    });
                });

                ui.add_space(4.0);
                show_warnings(ui, &sel_warnings);

                if !app.mission.spw_roll.is_empty() {
                    ui.add_space(4.0);
                    theme::card(ui, theme::pal().accent.gamma_multiply(0.75), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icons::with(icons::DICE_FIVE, &t("Roll simulation"))).strong().color(theme::pal().text_bright));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button(icons::X).clicked() {
                                    app.mission.spw_roll.clear();
                                }
                            });
                        });
                        for hit in &app.mission.spw_roll {
                            let indent = "  ".repeat(hit.depth);
                            let mut line = format!("{indent}[{}] {}", hit.kind.tag(), hit.name);
                            if hit.equip {
                                line.push_str(" (equip)");
                            }
                            if let Some((q0, q1)) = hit.quant {
                                line.push_str(&format!(" ({:.0}-{:.0}%)", q0, q1));
                            }
                            ui.label(RichText::new(line).small().monospace().color(theme::pal().text));
                        }
                    });
                }

                ui.add_space(4.0);
                if let Some(mr) = merged_row {
                    theme::card(ui, theme::pal().border, |ui| {
                        ui.label(RichText::new(t("Merged across all spawnabletypes files (read-only preview).")).small().color(theme::pal().text_dim));
                        ui.label(RichText::new(format!(
                            "hoarder={} · unique={} · blocks={}",
                            mr.hoarder,
                            mr.unique,
                            mr.blocks.len()
                        )).small().monospace());
                        for (bi, b) in mr.blocks.iter().enumerate() {
                            let (bc, eff) = spawnables::resolve_block(b, &presets_lookup);
                            let odds = spawnables::item_odds(&eff, bc);
                            ui.add_space(2.0);
                            ui.label(RichText::new(format!("#{} <{}> chance={:.2} preset={:?}", bi + 1, b.kind.tag(), bc, b.preset)).small().strong());
                            for (it, odd) in eff.iter().zip(odds.iter()) {
                                ui.label(RichText::new(format!("  {}  ({})", it.name, spawnables::format_percent(*odd))).small().monospace().color(theme::pal().text_dim));
                            }
                        }
                    });
                } else {
                    section(ui, &icons::with(icons::SLIDERS_HORIZONTAL, &t("Settings")), true, |ui| {
                        theme::row(ui, &t("Name"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut row.name).desired_width(f32::INFINITY));
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut row.hoarder, "hoarder");
                            ui.checkbox(&mut row.unique, "unique");
                        });
                        damage_editor(ui, &mut row.damage, default_dmg.as_ref());
                        ui.horizontal(|ui| {
                            let mut has_bind = row.bind.is_some();
                            if ui.checkbox(&mut has_bind, "bind").changed() {
                                row.bind = if has_bind { Some(String::new()) } else { None };
                            }
                            if let Some(b) = &mut row.bind {
                                ui.add(egui::TextEdit::singleline(b).hint_text("TypeName").desired_width(140.0));
                            }
                            let mut has_batch = row.spawn_batch.is_some();
                            if ui.checkbox(&mut has_batch, "spawn batch").changed() {
                                row.spawn_batch = if has_batch { Some(1) } else { None };
                            }
                            if let Some(batch) = &mut row.spawn_batch {
                                ui.add(egui::DragValue::new(batch).range(1..=100));
                            }
                        });
                        ui.horizontal(|ui| {
                            let mut has_sub = row.subcounter.is_some();
                            if ui.checkbox(&mut has_sub, "subcounter").changed() {
                                row.subcounter = if has_sub { Some((Some(1), Some(3))) } else { None };
                            }
                            if let Some((mn, mx)) = &mut row.subcounter {
                                let mut a = mn.unwrap_or(0);
                                let mut b = mx.unwrap_or(0);
                                ui.label("min");
                                if ui.add(egui::DragValue::new(&mut a).range(0..=100)).changed() {
                                    *mn = Some(a);
                                }
                                ui.label("max");
                                if ui.add(egui::DragValue::new(&mut b).range(0..=100)).changed() {
                                    *mx = Some(b);
                                }
                            }
                        });
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if std_button(ui, icons::with(icons::PLUS, &t("Add cargo block"))).clicked() {
                            row.blocks.push(SpwBlock {
                                kind: BlockKind::Cargo,
                                ..Default::default()
                            });
                        }
                        if std_button(ui, icons::with(icons::PLUS, &t("Add attachments block"))).clicked() {
                            row.blocks.push(SpwBlock {
                                kind: BlockKind::Attachments,
                                ..Default::default()
                            });
                        }
                    });
                    ui.add_space(4.0);

                    let mut del_blk = None;
                    let mut move_blk: Option<(usize, isize)> = None;
                    let holder_name = row.name.clone();
                    let blk_count = row.blocks.len();
                    for (bi, blk) in row.blocks.iter_mut().enumerate() {
                        let (eff_c, eff_items) = spawnables::resolve_block(blk, &presets_lookup);
                        let odds = spawnables::item_odds(&eff_items, eff_c);
                        let preset_opts = if blk.kind == BlockKind::Cargo { &preset_names_cargo } else { &preset_names_att };
                        let title = if blk.preset.is_empty() {
                            format!("#{} <{}> · {} items", bi + 1, blk.kind.tag(), blk.items.len())
                        } else {
                            format!("#{} <{} preset=\"{}\"> · {} items", bi + 1, blk.kind.tag(), blk.preset, eff_items.len())
                        };
                        section(ui, &title, true, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                chance_field(ui, &mut blk.chance, "chance", 1.0);
                                ui.label(RichText::new("preset").small().color(theme::pal().text_dim));
                                egui::ComboBox::from_id_salt(("blk_pre", bi))
                                    .width(140.0)
                                    .selected_text(if blk.preset.is_empty() { t("(none)") } else { blk.preset.clone() })
                                    .height(260.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut blk.preset, String::new(), t("(none)"));
                                        for pn in preset_opts {
                                            ui.selectable_value(&mut blk.preset, pn.clone(), pn);
                                        }
                                    });
                                if !blk.items.is_empty() && blk.preset.is_empty() {
                                    ui.add(egui::TextEdit::singleline(&mut app.mission.spw_extract_name).hint_text(t("New preset name")).desired_width(110.0));
                                    if ui.add_enabled(!app.mission.spw_extract_name.trim().is_empty(), egui::Button::new(t("Extract")).min_size(vec2(0.0, 22.0))).clicked() {
                                        extract_req = Some((bi, app.mission.spw_extract_name.trim().to_string()));
                                        app.mission.spw_extract_name.clear();
                                    }
                                }
                                if !blk.preset.is_empty() && std_button(ui, t("Inline")).clicked() {
                                    inline_req = Some(bi);
                                }
                                if bi > 0 && ui.small_button(icons::CARET_UP).clicked() {
                                    move_blk = Some((bi, -1));
                                }
                                if bi + 1 < blk_count && ui.small_button(icons::CARET_DOWN).clicked() {
                                    move_blk = Some((bi, 1));
                                }
                                if ui.small_button(icons::TRASH).on_hover_text(t("Delete")).clicked() {
                                    del_blk = Some(bi);
                                }
                            });
                            ui.add_space(2.0);
                            if !blk.preset.is_empty() {
                                if let Some((pf, pre)) = presets_lookup.get(&(blk.kind, blk.preset.to_ascii_lowercase())) {
                                    ui.label(RichText::new(tf("From {0}: {1} preset items", &[pf, &pre.items.len().to_string()])).small().color(theme::pal().text_dim));
                                }
                            }
                            let inline_offset = eff_items.len().saturating_sub(blk.items.len());
                            let inline_odds = &odds[inline_offset..];
                            items_editor(ui, &holder_name, &mut blk.items, inline_odds, blk.kind, classes.as_deref(), &app.assets, &thumbs, &mut app.mission.spw_slot_pick, preset_opts, &preset_names_att, bi);
                        });
                    }
                    if let Some((bi, dir)) = move_blk {
                        let dst = (bi as isize + dir) as usize;
                        row.blocks.swap(bi, dst);
                    }
                    if let Some(bi) = del_blk {
                        row.blocks.remove(bi);
                    }

                    if row != orig_row {
                        let mut updated = el.clone();
                        row.write(&mut updated);
                        row_edit = Some((sel_file.clone(), sel_idx, updated));
                    }
                }
            });
        }
    });

    // Apply edits / refactorings outside immutable mission borrow.
    if let Some(r) = roll_trigger {
        if let Some(m) = mission(app) {
            let mut rng = rand::thread_rng();
            app.mission.spw_roll = spawnables::roll_preview(m, &r, &mut rng);
        }
    }
    if let Some((f, i, updated)) = row_edit {
        edit_el(app, &t("Edit spawnable"), &f, &[i], move |e| *e = updated);
    }
    if let Some((f, e)) = add_new {
        let root_tag = if presets_mode { "randompresets" } else { "spawnabletypes" };
        if let Some(m) = mission_mut(app) {
            m.ensure_xml(&f, root_tag);
        }
        let edits: Vec<_> = mission_mut(app)
            .and_then(|m| mission::insert_child(m, &f, &[], None, e))
            .into_iter()
            .collect();
        push(app, &t("New spawnable"), edits);
        let n = mission(app).and_then(|m| m.xml(&f)).map(|d| d.root.children.len() - 1);
        app.mission.spw_sel = n.map(|n| (f, n));
    }
    if let Some((f, i)) = del_entry {
        let edits: Vec<_> = mission_mut(app)
            .and_then(|m| mission::remove_child(m, &f, &[], i))
            .into_iter()
            .collect();
        push(app, &t("Delete spawnable"), edits);
        app.mission.spw_sel = None;
    }
    if let Some((bi, pname)) = extract_req {
        if let Some((spw_f, row_i)) = app.mission.spw_sel.clone() {
            let p_file = mission(app)
                .and_then(|m| m.ce_files("randompresets").into_iter().next())
                .unwrap_or_else(|| "cfgrandompresets.xml".into());
            let edits = mission_mut(app)
                .map(|m| spawnables::extract_block_to_preset(m, &spw_f, row_i, bi, &p_file, &pname))
                .unwrap_or_default();
            push(app, &t("Extract preset"), edits);
        }
    }
    if let Some(bi) = inline_req {
        if let Some((spw_f, row_i)) = app.mission.spw_sel.clone() {
            let edits = mission_mut(app)
                .map(|m| spawnables::inline_preset_in_block(m, &spw_f, row_i, bi))
                .unwrap_or_default();
            push(app, &t("Inline preset"), edits);
        }
    }
    if let Some((kind, old_n, new_n)) = rename_preset_req {
        let edits = mission_mut(app)
            .map(|m| spawnables::rename_preset_with_refs(m, kind, &old_n, &new_n))
            .unwrap_or_default();
        push(app, &t("Rename preset"), edits);
    }
    if let Some(op) = bulk_op {
        let scope = app.mission.spw_file.clone();
        let edits = mission_mut(app)
            .map(|m| spawnables::bulk_spawnables(m, presets_mode, scope.as_deref(), &op))
            .unwrap_or_default();
        let n = edits.len();
        push(app, &t("Bulk spawnables"), edits);
        app.info(tf("{0} files updated", &[&n.to_string()]));
    }
}

fn show_warnings(ui: &mut egui::Ui, warnings: &[String]) {
    if warnings.is_empty() {
        return;
    }
    theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
        for w in warnings.iter().take(6) {
            ui.colored_label(theme::pal().warn, icons::with(icons::WARNING, w));
        }
    });
}

fn chance_field(ui: &mut egui::Ui, val: &mut Option<f32>, label: &str, default: f32) {
    let mut on = val.is_some();
    if ui.checkbox(&mut on, label).changed() {
        *val = if on { Some(default) } else { None };
    }
    if let Some(v) = val {
        ui.add(egui::DragValue::new(v).range(0.0..=1.0).speed(0.02).max_decimals(3));
    }
}

fn damage_editor(ui: &mut egui::Ui, dmg: &mut Option<DamageRange>, file_default: Option<&DamageRange>) {
    ui.horizontal_wrapped(|ui| {
        let mut on = dmg.is_some();
        if ui.checkbox(&mut on, "damage").changed() {
            *dmg = if on { Some(DamageRange { min: Some(0.0), max: Some(0.5) }) } else { None };
        }
        if let Some(d) = dmg {
            let mut mn = d.min.unwrap_or(0.0);
            let mut mx = d.max.unwrap_or(1.0);
            ui.label("min");
            if ui.add(egui::DragValue::new(&mut mn).range(0.0..=1.0).speed(0.02).max_decimals(2)).changed() {
                d.min = Some(mn);
            }
            ui.label("max");
            if ui.add(egui::DragValue::new(&mut mx).range(0.0..=1.0).speed(0.02).max_decimals(2)).changed() {
                d.max = Some(mx);
            }
        } else if let Some(def) = file_default {
            ui.label(
                RichText::new(format!("(default {:.2}..{:.2})", def.min.unwrap_or(0.0), def.max.unwrap_or(1.0)))
                    .small()
                    .color(theme::pal().text_dim),
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn items_editor(
    ui: &mut egui::Ui,
    holder_name: &str,
    items: &mut Vec<SpwItem>,
    odds: &[f32],
    kind: BlockKind,
    classes: Option<&mission::classes::ClassIndex>,
    assets: &dz_core::assets::AssetIndex,
    thumbs: &crate::models::ThumbPeek,
    slot_picks: &mut HashMap<String, String>,
    _cargo_presets: &[String],
    att_presets: &[String],
    salt_base: usize,
) {
    let mut del_item = None;
    let mut move_item: Option<(usize, isize)> = None;
    let count = items.len();
    for (ii, it) in items.iter_mut().enumerate() {
        let odd_txt = odds.get(ii).map(|o| spawnables::format_percent(*o)).unwrap_or_default();
        let fits = if kind == BlockKind::Attachments && !holder_name.is_empty() {
            classes.and_then(|c| c.item_fits_holder(holder_name, &it.name))
        } else {
            None
        };
        let bg = if ii % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
        egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(4, 3)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let model = model_of_class(classes, assets, &it.name);
                type_thumb(ui, 20.0, model.as_deref(), thumbs);
                ui.add(egui::TextEdit::singleline(&mut it.name).hint_text(t("Class name")).desired_width(145.0));
                if let Some(false) = fits {
                    ui.colored_label(theme::pal().warn, icons::WARNING).on_hover_text(t("Does not fit any attachment or magazine slot of holder"));
                }
                chance_field(ui, &mut it.chance, "chance", 0.5);
                if !odd_txt.is_empty() {
                    ui.label(RichText::new(odd_txt).small().monospace().color(theme::pal().accent));
                }
                let mut has_q = it.quantmin.is_some() || it.quantmax.is_some();
                if ui.checkbox(&mut has_q, "quant").changed() {
                    if has_q {
                        it.quantmin = Some(20.0);
                        it.quantmax = Some(80.0);
                    } else {
                        it.quantmin = None;
                        it.quantmax = None;
                    }
                }
                if has_q {
                    let mut q0 = it.quantmin.unwrap_or(-1.0);
                    let mut q1 = it.quantmax.unwrap_or(-1.0);
                    if ui.add(egui::DragValue::new(&mut q0).range(-1.0..=100.0).speed(1.0).max_decimals(0)).changed() {
                        it.quantmin = Some(q0);
                    }
                    ui.label("..");
                    if ui.add(egui::DragValue::new(&mut q1).range(-1.0..=100.0).speed(1.0).max_decimals(0)).changed() {
                        it.quantmax = Some(q1);
                    }
                }
                ui.checkbox(&mut it.equip, "equip");
                if ii > 0 && ui.small_button(icons::CARET_UP).clicked() {
                    move_item = Some((ii, -1));
                }
                if ii + 1 < count && ui.small_button(icons::CARET_DOWN).clicked() {
                    move_item = Some((ii, 1));
                }
                if ui.small_button(icons::TRASH).clicked() {
                    del_item = Some(ii);
                }
            });
            damage_editor(ui, &mut it.damage, None);
            if !it.blocks.is_empty() {
                ui.indent(("sub_blks", salt_base, ii), |ui| {
                    let sub_holder = it.name.clone();
                    for (sbi, sub) in it.blocks.iter_mut().enumerate() {
                        let sub_odds = spawnables::item_odds(&sub.items, sub.chance.unwrap_or(1.0));
                        ui.label(RichText::new(format!("  ↳ <{}> ({})", sub.kind.tag(), tf("{0} items", &[&sub.items.len().to_string()]))).small().color(theme::pal().text_dim));
                        items_editor(ui, &sub_holder, &mut sub.items, &sub_odds, sub.kind, classes, assets, thumbs, slot_picks, _cargo_presets, att_presets, salt_base * 31 + sbi + 1);
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui.small_button(icons::with(icons::PLUS, "sub-cargo")).clicked() {
                    it.blocks.push(SpwBlock { kind: BlockKind::Cargo, ..Default::default() });
                }
                if ui.small_button(icons::with(icons::PLUS, "sub-attachments")).clicked() {
                    it.blocks.push(SpwBlock { kind: BlockKind::Attachments, ..Default::default() });
                }
            });
        });
    }
    if let Some((ii, dir)) = move_item {
        items.swap(ii, (ii as isize + dir) as usize);
    }
    if let Some(ii) = del_item {
        items.remove(ii);
    }
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        if std_button(ui, icons::with(icons::PLUS, &t("Add item"))).clicked() {
            items.push(SpwItem { chance: Some(0.5), ..Default::default() });
        }
        if kind == BlockKind::Attachments && !holder_name.is_empty() {
            if let Some(idx) = classes {
                let slots = idx.holder_slots(holder_name);
                let mags = idx.weapon_magazines(holder_name);
                if !slots.is_empty() || !mags.is_empty() {
                    let pick_key = format!("{salt_base}:{holder_name}");
                    let sel_slot = slot_picks.entry(pick_key.clone()).or_insert_with(|| {
                        if !mags.is_empty() { "Magazines".into() } else { slots[0].clone() }
                    });
                    egui::ComboBox::from_id_salt(("slot_pick", salt_base))
                        .width(120.0)
                        .selected_text(sel_slot.clone())
                        .show_ui(ui, |ui| {
                            if !mags.is_empty() {
                                ui.selectable_value(sel_slot, "Magazines".to_string(), "Magazines");
                            }
                            for s in &slots {
                                ui.selectable_value(sel_slot, s.clone(), s);
                            }
                        });
                    let candidates: Vec<String> = if sel_slot == "Magazines" {
                        mags
                    } else {
                        idx.classes_for_slot(sel_slot)
                    };
                    let mut picked: Option<String> = None;
                    egui::ComboBox::from_id_salt(("slot_cls", salt_base))
                        .width(150.0)
                        .selected_text(t("Add by slot..."))
                        .height(260.0)
                        .show_ui(ui, |ui| {
                            for c in candidates.iter().take(150) {
                                if ui.selectable_label(false, c).clicked() {
                                    picked = Some(c.clone());
                                }
                            }
                        });
                    if let Some(cname) = picked {
                        items.push(SpwItem { name: cname, chance: Some(0.5), ..Default::default() });
                    }
                }
            }
        }
    });
}
