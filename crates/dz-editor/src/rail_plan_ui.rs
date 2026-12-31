//! The railway network in the editor: its settings, stop selector (by settlement type or
//! explicit list), station configuration, line-side details, planned corridor overlay, and
//! interactive editing (toggle lines off/on, draw custom lines on the map).
use super::town_ui::kind_of;
use super::*;
use crate::camera::View;
use dz_core::rail_plan::{self, AddedRail, RailEnd, RailLine, RailPlan, RailStopMode, RailSurvey, RailwaysGen};
use dz_core::road_net::{bridge, kit, rail, tunnel};
use dz_core::town::TownSize;
use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Editor state for railway network previews and interactive editing.
#[derive(Default)]
pub struct Rails {
    /// Draw the planned network over the map while its generator is selected.
    pub show: bool,
    /// Background layout worker: `(generator_id, layout_key, receiver)`.
    waiting: Option<(u64, u64, Receiver<anyhow::Result<RailPlan>>)>,
    laid: Option<Laid>,
    /// Last failed layout key and error message.
    failed: Option<(u64, String)>,
    looked: Option<Instant>,
    /// Click-click mode to add a custom track line on the map.
    pub adding: Option<Option<[f32; 2]>>,
    /// Line index currently hovered in the list.
    pointed: Cell<Option<usize>>,
    pressed: Option<egui::Pos2>,
    /// Settlement name currently being dragged to reposition its stop/station.
    dragging_stop: Option<String>,
}

impl Rails {
    pub fn forget_layout(&mut self) {
        self.waiting = None;
        self.laid = None;
        self.failed = None;
        self.looked = None;
    }
}

struct Laid {
    id: u64,
    key: u64,
    plan: RailPlan,
    shown: Arc<RailPlan>,
    of: String,
}

#[derive(Default)]
pub(super) struct PanelContext {
    placed: bool,
    families: Vec<String>,
    bridges: super::town_ui::Kits,
    tunnels: super::town_ui::Kits,
    manifests: Vec<(String, kit::Manifest)>,
    places: Vec<(String, TownSize)>,
    show: bool,
    working: bool,
    adding: bool,
    plan: Option<Arc<RailPlan>>,
    track_km: f32,
    station_count: usize,
    note: Option<String>,
    acts: RefCell<Vec<Act>>,
}

enum Act {
    Show(bool),
    Rebuild,
    Add(bool),
    GoTo(usize),
    Point(usize),
    Off(usize),
    Remove(usize),
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Railways(_) = kind else { return None };
    let all: Vec<_> = crate::kits_ui::choices(app);
    let kits = |of: &str| {
        all.iter()
            .filter(|k| k.1.kind() == of)
            .map(|(file, m, kept)| (file.clone(), m.name.clone(), *kept))
            .collect()
    };
    let mut families: Vec<String> = app
        .road_families
        .iter()
        .filter(|f| rail::is_rail(f))
        .cloned()
        .collect();
    if families.is_empty() {
        families = vec!["Rail_Track".into(), "Rail_TrackE".into(), "Rail_TrackSmall".into()];
    }
    let mut places: Vec<(String, TownSize)> = app
        .doc
        .as_ref()
        .map(|d| dz_core::places::everywhere(&d.world).into_iter().map(|s| (s.name, s.size)).collect())
        .unwrap_or_default();
    places.sort_by(|a, b| (b.1 as u8).cmp(&(a.1 as u8)).then(a.0.cmp(&b.0)));

    let (track_km, station_count) = id
        .zip(app.doc.as_ref())
        .map_or((0.0, 0), |(id, d)| {
            (
                rail_plan::store::lengths(&d.world, id),
                rail_plan::store::station_count(&d.world, id),
            )
        });

    Some(PanelContext {
        placed: id.is_some(),
        families,
        bridges: kits("bridge"),
        tunnels: kits("tunnel"),
        manifests: all
            .iter()
            .filter(|k| k.1.kind() == "tunnel")
            .map(|k| (k.0.clone(), k.1.clone()))
            .collect(),
        places,
        show: app.rails.show,
        working: app.rails.waiting.is_some(),
        adding: app.rails.adding.is_some(),
        plan: app.rails.laid.as_ref().filter(|l| Some(l.id) == id).map(|l| l.shown.clone()),
        track_km,
        station_count,
        note: app.rails.failed.as_ref().filter(|_| id.is_some()).map(|f| f.1.clone()),
        acts: Default::default(),
    })
}

fn gen_mut(app: &mut App, id: u64) -> Option<&mut RailwaysGen> {
    let g = app.doc.as_mut()?.world.generators.iter_mut().find(|g| g.id == id)?;
    if let GeneratorKind::Railways(r) = &mut g.kind {
        Some(r)
    } else {
        None
    }
}

fn shown(app: &App) -> Option<(u64, &RailwaysGen)> {
    let id = app.selected_generator.filter(|_| app.mode != Mode::Mission && app.rails.show)?;
    Some((id, rail_plan::gen_of(&app.doc.as_ref()?.world, id)?))
}

fn shown_plan(app: &App) -> Option<(u64, &Arc<RailPlan>)> {
    let (id, _) = shown(app)?;
    Some((id, &app.rails.laid.as_ref().filter(|l| l.id == id)?.shown))
}

fn change(app: &mut App, id: u64, label: String, f: impl FnOnce(&mut RailwaysGen)) {
    let Some(before) = app.doc.as_ref().map(|d| d.world.generators.clone()) else { return };
    let Some(g) = gen_mut(app, id) else { return };
    f(g);
    if let Some(d) = &mut app.doc {
        d.history.push(label, Change::Generators(before));
    }
}

fn switch(app: &mut App, id: u64, n: usize) {
    let Some(line) = app
        .rails
        .laid
        .as_ref()
        .filter(|l| l.id == id)
        .and_then(|l| l.shown.lines.get(n))
        .map(|l| l.line.clone())
    else {
        return;
    };
    change(app, id, t("Leave a track out"), |g| g.edit(&line, |e| e.off = !e.off));
}

/// Recomputes the coarse railway layout in the background whenever settings or map change.
pub fn keep(app: &mut App) {
    let ready = app.rails.waiting.as_ref().and_then(|w| match w.2.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Empty) => None,
        Err(_) => Some(Err(anyhow::anyhow!(t("Internal error")))),
    });
    if let Some(made) = ready {
        let Some((id, key, _)) = app.rails.waiting.take() else { return };
        match made {
            Err(e) => (app.rails.failed, app.rails.laid) = (Some((key, t(&format!("{e:#}")))), None),
            Ok(plan) => {
                (app.rails.failed, app.rails.laid) = (
                    None,
                    Some(Laid {
                        id,
                        key,
                        plan,
                        shown: Default::default(),
                        of: String::new(),
                    }),
                )
            }
        }
    }
    let Some((id, g)) = shown(app) else {
        app.rails.adding = None;
        return;
    };
    if let Some(l) = app.rails.laid.as_ref().filter(|l| l.id == id) {
        let of = serde_json::to_string(&(&g.edits, g.stations.enabled, g.stations.hamlet_stations)).unwrap_or_default();
        if l.of != of {
            let shown = Arc::new(rail_plan::edited(l.plan.clone(), g));
            if let Some(l) = &mut app.rails.laid {
                (l.shown, l.of) = (shown, of);
            }
        }
    }
    if app.rails.waiting.is_some() || app.task.is_some() || app.ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    const PAUSE: Duration = Duration::from_millis(300);
    if app.rails.looked.is_some_and(|l| l.elapsed() < PAUSE) {
        if app.ctx.input(|i| !i.events.is_empty()) {
            app.ctx.request_repaint_after(PAUSE);
        }
        return;
    }
    let (Some(d), Some((id, g))) = (&app.doc, shown(app)) else { return };
    let key = rail_plan::layout_key(&d.world, id, g);
    let known = app.rails.laid.as_ref().is_some_and(|l| (l.id, l.key) == (id, key))
        || app.rails.failed.as_ref().is_some_and(|f| f.0 == key);
    if known {
        app.rails.looked = Some(Instant::now());
        return;
    }
    let (g, survey) = (g.clone(), RailSurvey::of(&d.world, &app.db, Some(id)));
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(App::bg_pool().install(|| rail_plan::lay_out(&survey, &g, &dz_core::Job::default())));
        ctx.request_repaint();
    });
    (app.rails.looked, app.rails.waiting) = (Some(Instant::now()), Some((id, key, rx)));
}

/// Runs the full railway build on a worker thread and commits it with undo.
pub(super) fn run(app: &mut App, id: u64) {
    app.rails.adding = None;
    let Some(d) = &mut app.doc else { return };
    let Some((label, mut g)) = d.world.generators.iter().find(|x| x.id == id).and_then(|x| {
        if let GeneratorKind::Railways(r) = &x.kind {
            Some((x.name.clone(), (**r).clone()))
        } else {
            None
        }
    }) else {
        return;
    };
    if !super::town_ui::copy_kits(d, &[g.bridge_style.kind.clone(), g.tunnel_style.kind.clone()]) {
        app.warn(t("The kit chosen for the bridges could not be loaded"));
        return;
    }
    if g.game_parts && app.road_catalog.is_empty() {
        app.warn(t("Tracks of game parts need the game's rail models from the work drive"));
        return;
    }
    if g.game_parts && !app.road_catalog.iter().any(|p| p.family.eq_ignore_ascii_case(&g.family)) {
        app.warn(tf("The game has no parts of the track type {0}", &[&g.family]));
        return;
    }
    let ground_locked = app.ground_locked();
    if ground_locked {
        g.earthworks = 0.0;
        g.tunnel = 0.0;
        g.stations.flatten_pad = false;
    }
    let Some(d) = &app.doc else { return };
    let (land, survey) = (d.world.lite_land(), RailSurvey::of(&d.world, &app.db, Some(id)));
    let (db, catalog) = (app.db.clone(), app.road_catalog.clone());
    app.spawn(label.clone(), move |job| {
        let plan = rail_plan::plan(&survey, &g, job)?;
        let made = rail_plan::build::build(land, &survey, &plan, &g, &db, &catalog, ground_locked, job)?;
        prewarm_models(&db, &made.models);
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = a.doc.as_mut() else { return };
            if !d.world.generators.iter().any(|x| x.id == id) {
                return;
            }
            let missing = made.missing.len();
            let first = made.missing.first().map(|m| m.0);
            let st_count = made.station_count;
            let put = rail_plan::store::put(&mut d.world, id, &g, made);
            let km = rail_plan::store::lengths(&d.world, id);
            if put.changes.iter().any(|c| matches!(c, Change::Objects(_))) {
                d.dirty.objects = true;
            }
            d.history.push(label.clone(), Change::Group(put.changes));
            a.selection.retain(|i| d.world.objects.get(*i).is_some());
            a.selection_rev += 1;
            if a.net.selected_edge.is_some_and(|e| d.world.road_net.edge(e).is_none()) {
                a.net.selected_edge = None;
                a.net.mark(None);
            }
            if let Some(r) = put.area {
                a.height_changed(r);
            }
            a.info(tf(
                "{0}: {1} km of railway, {2} stations",
                &[&label, &format!("{km:.1}"), &st_count.to_string()],
            ));
            if let Some(p) = first {
                a.warn(tf(
                    "{0} tracks found no way within their slope and curves, the first near {1}, {2}. Allow steeper tracks, tighter curves or longer bridges.",
                    &[&missing.to_string(), &format!("{:.0}", p[0]), &format!("{:.0}", p[1])],
                ));
            }
        }) as Finish)
    });
}

// ---------------------------------------------------------------- settings UI

fn segmented_mode(ui: &mut egui::Ui, mode: &mut RailStopMode) {
    let p = crate::theme::pal();
    egui::Frame::NONE
        .fill(p.plate)
        .corner_radius(egui::CornerRadius::same(crate::theme::round().widget as u8))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let w = (ui.available_width() - 2.0) * 0.5;
                for m in RailStopMode::ALL {
                    let active = *mode == m;
                    let fill = if active { p.accent } else { egui::Color32::TRANSPARENT };
                    let text_col = if active { p.on_accent } else { p.text_dim };
                    let btn = egui::Button::new(egui::RichText::new(t(m.name())).small().color(text_col))
                        .fill(fill)
                        .stroke(egui::Stroke::NONE)
                        .min_size(egui::vec2(w, 22.0));
                    if ui.add(btn).clicked() {
                        *mode = m;
                    }
                }
            });
        });
}

fn preset_combo(ui: &mut egui::Ui, id: &str, label: &str, value: &mut String, list: &[(&str, &str)]) {
    let current = list
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(value))
        .map_or(list[0].1, |(_, l)| *l);
    row(ui, label, |ui| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(t(current))
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                for (k, l) in list {
                    ui.selectable_value(value, (*k).to_string(), t(l));
                }
            });
    });
}

fn model_slot_row(ui: &mut egui::Ui, label: &str, path: &mut String, cx: &KindContext) {
    crate::slots::model_slot(ui, label, path, cx.model.as_deref(), &cx.thumbs, None);
}

pub(super) fn panel(ui: &mut egui::Ui, g: &mut RailwaysGen, cx: &KindContext) {
    let Some(p) = &cx.rails else { return };
    let pal = crate::theme::pal();

    // Top bar: preview toggle + rebuild + live summary.
    ui.horizontal(|ui| {
        if p.placed {
            let mut show = p.show;
            if crate::theme::check(ui, &mut show, t("Show railways on the map"))
                .on_hover_text(t("Draws the planned railway lines and stations over the map before building."))
                .changed()
            {
                p.acts.borrow_mut().push(Act::Show(show));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(crate::icons::with(crate::icons::ARROWS_CLOCKWISE, &t("Rebuild"))).min_size(egui::vec2(0.0, 24.0)))
                    .on_hover_text(t("Recomputes the preview layout from scratch."))
                    .clicked()
                {
                    p.acts.borrow_mut().push(Act::Rebuild);
                }
                if p.track_km > 0.0 || p.station_count > 0 {
                    ui.label(
                        egui::RichText::new(format!("{:.1} km · {}", p.track_km, p.station_count))
                            .small()
                            .color(pal.accent),
                    );
                }
            });
        }
    });

    // 1. Settlements targeting
    let matched_count = p.places.iter().filter(|(name, sz)| g.matches_place(name, *sz)).count();
    let stop_badge = format!("{matched_count}");
    crate::theme::section_badge(ui, &t("Settlements"), true, Some((&stop_badge, pal.accent)), |ui| {
        segmented_mode(ui, &mut g.stop_mode);
        ui.add_space(4.0);
        match g.stop_mode {
            RailStopMode::ByType => {
                ui.columns(2, |cols| {
                    crate::theme::check_row(&mut cols[0], &mut g.cities, &t("Cities"));
                    crate::theme::check_row(&mut cols[1], &mut g.towns, &t("Small towns"));
                    crate::theme::check_row(&mut cols[0], &mut g.villages, &t("Villages"));
                    crate::theme::check_row(&mut cols[1], &mut g.hamlets, &t("Hamlets"));
                });
            }
            RailStopMode::CustomList => {
                if p.places.is_empty() {
                    ui.weak(t("No settlements on the map yet."));
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui.button(t("All")).clicked() {
                            g.selected_places = p.places.iter().map(|(n, _)| n.clone()).collect();
                        }
                        if ui.button(t("Cities & towns")).clicked() {
                            g.selected_places = p
                                .places
                                .iter()
                                .filter(|(_, sz)| matches!(sz, TownSize::City | TownSize::SmallTown))
                                .map(|(n, _)| n.clone())
                                .collect();
                        }
                        if ui.button(t("None")).clicked() {
                            g.selected_places.clear();
                        }
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("rail_places_list")
                        .max_height(180.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (name, sz) in &p.places {
                                let mut on = g.selected_places.iter().any(|n| n.eq_ignore_ascii_case(name));
                                ui.horizontal(|ui| {
                                    if crate::theme::check(ui, &mut on, name.as_str()).changed() {
                                        if on {
                                            if !g.selected_places.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                                                g.selected_places.push(name.clone());
                                            }
                                        } else {
                                            g.selected_places.retain(|n| !n.eq_ignore_ascii_case(name));
                                        }
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(egui::RichText::new(t(sz.name())).small().color(pal.text_dim));
                                    });
                                });
                            }
                        });
                }
            }
        }
        crate::theme::check_row(ui, &mut g.through_center, &t("Route through town center"))
            .on_hover_text(t("Off: tracks skirt the edge of each settlement on flat ground so stations fit cleanly."));
        crate::theme::check_row(ui, &mut g.to_edges, &t("Extend to map edges"))
            .on_hover_text(t("Runs tracks out to dry, gently sloped borders when the map allows it. Skipped on islands."));
        if g.to_edges {
            crate::theme::slider_field(ui, &t("Rail exits"), crate::theme::ValueField::new(&mut g.exits, 0..=8));
        }
    });

    // 2. Track & routing
    let track_badge = if g.game_parts { t("Game parts") } else { t("Generated") };
    crate::theme::section_badge(ui, &t("Track and routing"), true, Some((&track_badge, pal.text_dim)), |ui| {
        row(ui, &t("Made as"), |ui| {
            let name = |game: bool| if game { t("Parts of the game") } else { t("Generated track") };
            egui::ComboBox::from_id_salt("rail_made_as")
                .selected_text(name(g.game_parts))
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for game in [false, true] {
                        ui.selectable_value(&mut g.game_parts, game, name(game));
                    }
                });
        });
        row(ui, &t("Track type"), |ui| {
            egui::ComboBox::from_id_salt("rail_family")
                .selected_text(g.family.as_str())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for f in &p.families {
                        if ui.selectable_value(&mut g.family, f.clone(), f.as_str()).changed() {
                            g.rail = rail::Rail::for_family(f);
                        }
                    }
                });
        });
        ui.columns(2, |cols| {
            crate::theme::slider_field(&mut cols[0], &t("Max grade %"), crate::theme::ValueField::new(&mut g.max_grade, 1.0..=12.0));
            crate::theme::slider_field(&mut cols[1], &t("Min radius m"), crate::theme::ValueField::new(&mut g.min_radius, 30.0..=400.0));
            crate::theme::slider_field(&mut cols[0], &t("Earthworks m"), crate::theme::ValueField::new(&mut g.earthworks, 0.0..=15.0));
            crate::theme::slider_field(&mut cols[1], &t("Max bridge m"), crate::theme::ValueField::new(&mut g.bridge, 0.0..=600.0));
            crate::theme::slider_field(&mut cols[0], &t("Max tunnel m"), crate::theme::ValueField::new(&mut g.tunnel, 0.0..=1500.0));
            crate::theme::slider_field(&mut cols[1], &t("Longest way round"), crate::theme::ValueField::new(&mut g.detour, 1.1..=6.0));
            crate::theme::slider_field(&mut cols[0], &t("Shared corridors"), crate::theme::ValueField::new(&mut g.together, 0.0..=1.0));
            crate::theme::slider_field(&mut cols[1], &t("Avoid roads"), crate::theme::ValueField::new(&mut g.avoid_roads, 0.0..=1.0));
        });

        if !g.game_parts {
            let look_badge = format!("{:.2} m", g.rail.gauge);
            crate::theme::section_badge(ui, &t("Track appearance"), false, Some((&look_badge, pal.text_dim)), |ui| {
                preset_combo(ui, "rail_ballast", &t("Ballast"), &mut g.rail.ballast, rail::BALLASTS);
                preset_combo(ui, "rail_sleepers", &t("Sleepers"), &mut g.rail.sleepers, rail::SLEEPERS);
                preset_combo(ui, "rail_finish", &t("Rail steel"), &mut g.rail.rails, rail::RAIL_FINISHES);
                ui.columns(2, |cols| {
                    crate::theme::slider_field(&mut cols[0], &t("Gauge m"), crate::theme::ValueField::new(&mut g.rail.gauge, 0.6..=2.2));
                    crate::theme::slider_field(&mut cols[1], &t("Sleeper spacing m"), crate::theme::ValueField::new(&mut g.rail.sleeper_spacing, 0.42..=1.6));
                    crate::theme::slider_field(&mut cols[0], &t("Ballast height m"), crate::theme::ValueField::new(&mut g.rail.ballast_height, 0.0..=1.0));
                    crate::theme::slider_field(&mut cols[1], &t("Ballast width m"), crate::theme::ValueField::new(&mut g.rail.ballast_width, 1.6..=10.0));
                });
                crate::theme::check_row(ui, &mut g.rail.buffer_stop, &t("Buffer stops at dead ends"));
            });
        }
    });

    // 3. Stations and line-side details
    let st_badge = if g.stations.enabled { t("On") } else { t("Off") };
    crate::theme::section_badge(ui, &t("Stations and details"), true, Some((&st_badge, if g.stations.enabled { pal.accent } else { pal.text_dim })), |ui| {
        crate::theme::check_row(ui, &mut g.stations.enabled, &t("Build stations"));
        if g.stations.enabled {
            ui.columns(2, |cols| {
                crate::theme::slider_field(&mut cols[0], &t("Village platform m"), crate::theme::ValueField::new(&mut g.stations.village_platform_m, 20.0..=100.0));
                crate::theme::slider_field(&mut cols[1], &t("Town platform m"), crate::theme::ValueField::new(&mut g.stations.town_platform_m, 30.0..=150.0));
                crate::theme::slider_field(&mut cols[0], &t("City platform m"), crate::theme::ValueField::new(&mut g.stations.city_platform_m, 40.0..=220.0));
                crate::theme::slider_field(&mut cols[1], &t("Station offset m"), crate::theme::ValueField::new(&mut g.stations.station_offset_m, 8.0..=28.0));
                crate::theme::slider_field(&mut cols[0], &t("Platform offset m"), crate::theme::ValueField::new(&mut g.stations.platform_offset_m, 2.0..=8.0));
            });
            ui.columns(2, |cols| {
                crate::theme::check_row(&mut cols[0], &mut g.stations.hamlet_stations, &t("Hamlet halts"));
                crate::theme::check_row(&mut cols[1], &mut g.stations.warehouses, &t("Warehouses and ramps"));
                crate::theme::check_row(&mut cols[0], &mut g.stations.sidings, &t("City sidings"));
                crate::theme::check_row(&mut cols[1], &mut g.stations.flatten_pad, &t("Flatten station ground"));
            });
        }
        ui.separator();
        ui.columns(2, |cols| {
            crate::theme::check_row(&mut cols[0], &mut g.stations.signals, &t("Railway signals"));
            if g.stations.signals {
                crate::theme::slider_field(&mut cols[1], &t("Signal spacing m"), crate::theme::ValueField::new(&mut g.stations.signal_spacing_m, 0.0..=2500.0));
            }
        });
        ui.columns(2, |cols| {
            crate::theme::check_row(&mut cols[0], &mut g.stations.poles, &t("Telegraph poles"));
            if g.stations.poles {
                crate::theme::slider_field(&mut cols[1], &t("Pole spacing m"), crate::theme::ValueField::new(&mut g.stations.pole_spacing_m, 20.0..=150.0));
            }
        });
        crate::theme::check_row(ui, &mut g.stations.crossings, &t("Road crossing barriers"));

        crate::theme::section_badge(ui, &t("Station models"), false, None, |ui| {
            model_slot_row(ui, &t("Big station"), &mut g.stations.models.station_big, cx);
            model_slot_row(ui, &t("Small station"), &mut g.stations.models.station_small, cx);
            model_slot_row(ui, &t("Warehouse"), &mut g.stations.models.warehouse, cx);
            model_slot_row(ui, &t("Loading ramp"), &mut g.stations.models.ramp, cx);
            model_slot_row(ui, &t("Platform start"), &mut g.stations.models.platform_start, cx);
            model_slot_row(ui, &t("Platform segment"), &mut g.stations.models.platform_segment, cx);
            model_slot_row(ui, &t("Signal"), &mut g.stations.models.signal, cx);
            model_slot_row(ui, &t("Telegraph pole"), &mut g.stations.models.pole, cx);
            model_slot_row(ui, &t("Crossing barrier"), &mut g.stations.models.crossing_barrier, cx);
            model_slot_row(ui, &t("Buffer stop"), &mut g.stations.models.buffer_stop, cx);
        });
    });

    // 4. Bridges and tunnels
    if g.bridge > 0.0 || g.tunnel > 0.0 {
        crate::theme::section_badge(ui, &t("Bridges and tunnels"), false, None, |ui| {
            if g.game_parts && g.bridge > 0.0 {
                crate::theme::check_row(ui, &mut g.game_bridges, &t("Bridges of the game on tracks of game parts"));
            }
            if g.bridge > 0.0 && !(g.game_parts && g.game_bridges) {
                let builtin: Vec<(&str, &str)> = bridge::KINDS.iter().map(|k| (k.id, k.name)).collect();
                let mut kind = g.bridge_style.kind.clone();
                ui.push_id("rail_bridge", |ui| kind_of(ui, &mut kind, &builtin, &p.bridges));
                if kind != g.bridge_style.kind {
                    g.bridge_style = bridge::Bridge::new(&kind);
                }
            }
            if g.tunnel > 0.0 {
                let builtin: Vec<(&str, &str)> = tunnel::KINDS.iter().map(|k| (k.id, k.name)).collect();
                let mut kind = g.tunnel_style.kind.clone();
                ui.push_id("rail_tunnel", |ui| kind_of(ui, &mut kind, &builtin, &p.tunnels));
                if kind != g.tunnel_style.kind {
                    match kit::name_in(&kind).and_then(|f| p.manifests.iter().find(|m| m.0 == f)) {
                        Some((f, m)) => g.tunnel_style.take_kit(f, m),
                        None => (g.tunnel_style.kind, g.tunnel_style.shape) = (kind, Vec::new()),
                    }
                }
                let portal = tunnel::PORTALS
                    .iter()
                    .find(|x| x.0 == g.tunnel_style.portal)
                    .unwrap_or(&tunnel::PORTALS[0]);
                row(ui, &t("Entrance"), |ui| {
                    egui::ComboBox::from_id_salt("rail_portal")
                        .selected_text(t(portal.1))
                        .width(ui.available_width())
                        .truncate()
                        .show_ui(ui, |ui| {
                            for (id, name) in tunnel::PORTALS {
                                ui.selectable_value(&mut g.tunnel_style.portal, id.to_string(), t(name));
                            }
                        });
                });
                crate::theme::slider_field(ui, &t("Lamps every"), crate::theme::ValueField::new(&mut g.tunnel_style.lamps, 0.0..=100.0));
            }
        });
    }

    if p.placed {
        list(ui, p);
    }
}

fn name_of(plan: &RailPlan, r: &RailLine) -> String {
    let end = |e: RailEnd| match e {
        RailEnd::Stop(n) => match plan.stops.get(n) {
            Some(s) if s.size.is_none() => t("edge of the map"),
            Some(s) => s.name.clone(),
            None => String::new(),
        },
        RailEnd::Line(_) => t("junction"),
        RailEnd::Open => t("open land"),
    };
    format!("{} - {}", end(r.ends[0]), end(r.ends[1]))
}

fn list(ui: &mut egui::Ui, p: &PanelContext) {
    ui.separator();
    let none = Arc::default();
    let plan = p.plan.as_ref().unwrap_or(&none);
    ui.horizontal(|ui| {
        ui.strong(format!("{} ({})", t("Rail lines"), plan.lines.iter().filter(|l| !l.off).count()));
        if plan.edge_count > 0 {
            ui.weak(format!("· {} {}", plan.edge_count, t("edge exits")));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut adding = p.adding;
            if ui
                .toggle_value(&mut adding, crate::icons::with(crate::icons::PLUS, &t("Add")))
                .on_hover_text(t("Two clicks on the map add a railway line from the first to the second."))
                .changed()
            {
                p.acts.borrow_mut().push(Act::Add(adding));
            }
        });
    });
    if p.working {
        ui.weak(t("Laying out the railways..."));
    }
    if let Some(n) = &p.note {
        ui.colored_label(crate::theme::pal().warn, n);
    }
    if !plan.cut_off.is_empty() {
        let names: Vec<&str> = plan
            .cut_off
            .iter()
            .filter_map(|n| plan.stops.get(*n))
            .map(|s| s.name.as_str())
            .collect();
        ui.colored_label(crate::theme::pal().warn, tf("No railway can reach: {0}", &[&names.join(", ")]));
    }
    let height = ui.spacing().interact_size.y;
    let mut acts = p.acts.borrow_mut();
    egui::ScrollArea::vertical()
        .id_salt("rails_list")
        .max_height(height * 10.0)
        .auto_shrink([false, true])
        .show_rows(ui, height, plan.lines.len(), |ui, range| {
            for n in range {
                let r = &plan.lines[n];
                let resp = ui
                    .push_id(n, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let eye = if r.off { crate::icons::EYE_SLASH } else { crate::icons::EYE };
                            if ui
                                .small_button(eye)
                                .on_hover_text(if r.off {
                                    t("Left out. Click to bring it back.")
                                } else {
                                    t("Click to leave it out.")
                                })
                                .clicked()
                            {
                                acts.push(Act::Off(n));
                            }
                            if r.added.is_some() && ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() {
                                acts.push(Act::Remove(n));
                            }
                            let text = egui::RichText::new(format!("{:.1} km  {}", r.length() / 1000.0, name_of(plan, r)));
                            let text = if r.off { text.weak() } else { text };
                            if ui
                                .add(egui::Label::new(text).truncate().sense(egui::Sense::click()))
                                .on_hover_text(t("Show on the map"))
                                .clicked()
                            {
                                acts.push(Act::GoTo(n));
                            }
                        })
                        .response
                    })
                    .inner;
                if ui.rect_contains_pointer(resp.rect) {
                    acts.push(Act::Point(n));
                }
            }
        });
}

pub(super) fn apply(app: &mut App, id: u64, cx: &KindContext) {
    let Some(p) = &cx.rails else { return };
    for act in p.acts.take() {
        match act {
            Act::Show(on) => app.rails.show = on,
            Act::Rebuild => {
                app.rails.show = true;
                app.rails.waiting = None;
                app.rails.laid = None;
                app.rails.failed = None;
                app.rails.looked = None;
            }
            Act::Add(on) => {
                let from = app.rails.adding.flatten();
                app.rails.adding = on.then_some(from);
                app.rails.show |= on;
            }
            Act::GoTo(n) => {
                let Some(r) = p.plan.as_ref().and_then(|p| p.lines.get(n)) else { continue };
                let long = r.length();
                let at = dz_core::gen::point_along(&r.line, long * 0.5);
                crate::goto::fly_to(app, dz_core::goto::Spot { x: at[0], z: at[1], radius: (long * 0.5).max(120.0) });
            }
            Act::Point(n) => app.rails.pointed.set(Some(n)),
            Act::Off(n) => switch(app, id, n),
            Act::Remove(n) => {
                let Some(k) = p.plan.as_ref().and_then(|p| p.lines.get(n)).and_then(|r| r.added) else { continue };
                change(app, id, t("Delete a track"), |g| {
                    if k < g.added.len() {
                        g.added.remove(k);
                    }
                });
            }
        }
    }
}

// ---------------------------------------------------------------- viewport overlay & input

fn line_at(app: &App, v: &View, mouse: egui::Pos2, hit: Option<[f32; 3]>) -> Option<usize> {
    let (_, plan) = shown_plan(app)?;
    let h = hit?;
    let w = &app.doc.as_ref()?.world;
    plan.lines
        .iter()
        .enumerate()
        .filter_map(|(n, r)| {
            let (_, along, ..) = dz_core::gen::nearest_along(&r.line, [h[0], h[2]])?;
            let p = dz_core::gen::point_along(&r.line, along);
            Some((v.project([p[0], w.height.sample(p[0], p[1]), p[1]])?.distance(mouse), n))
        })
        .filter(|(d, _)| *d < 9.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|r| r.1)
}

fn stop_at(app: &App, v: &View, mouse: egui::Pos2) -> Option<String> {
    let (_, plan) = shown_plan(app)?;
    let w = &app.doc.as_ref()?.world;
    plan.stations
        .iter()
        .filter_map(|st| {
            let p = v.project([st.pos[0], w.height.sample(st.pos[0], st.pos[1]) + 2.0, st.pos[1]])?;
            let d = p.distance(mouse);
            (d < 13.0).then_some((d, st.name.clone()))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1)
}

pub fn map_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<[f32; 3]>, mouse: egui::Pos2) -> bool {
    if !biomes_ui::takes_clicks(app) {
        return false;
    }
    let Some((id, _)) = shown(app) else { return false };
    if let Some(from) = app.rails.adding {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.rails.adding = from.map(|_| None);
            return true;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        if let Some(h) = hit.filter(|_| resp.clicked()) {
            let at = [h[0], h[2]];
            match from {
                None => app.rails.adding = Some(Some(at)),
                Some(from) => {
                    change(app, id, t("Add a track"), |g| g.added.push(AddedRail { from, to: at }));
                    app.rails.adding = Some(None);
                }
            }
        }
        return true;
    }
    // Drag a station marker to shift where the railway passes/stops at a settlement.
    if let Some(name) = app.rails.dragging_stop.clone() {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(h) = hit {
            let pos = [h[0], h[2]];
            if let Some(g) = gen_mut(app, id) {
                g.stop_moves.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
                g.stop_moves.push((name.clone(), pos));
            }
        }
        if ctx.input(|i| i.pointer.primary_released()) {
            app.rails.dragging_stop = None;
            if let Some(d) = &mut app.doc {
                d.history.revision += 1;
            }
        }
        return true;
    }
    if ctx.input(|i| i.modifiers.any()) {
        return false;
    }
    if let Some(name) = stop_at(app, v, mouse) {
        ctx.set_cursor_icon(egui::CursorIcon::Grab);
        if ctx.input(|i| i.pointer.primary_pressed()) && resp.is_pointer_button_down_on() {
            app.rails.dragging_stop = Some(name);
            return true;
        }
        return true;
    }
    let Some(n) = line_at(app, v, mouse, hit) else {
        app.rails.pressed = None;
        return false;
    };
    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    if ctx.input(|i| i.pointer.primary_pressed()) && resp.is_pointer_button_down_on() {
        app.rails.pressed = Some(mouse);
    }
    if ctx.input(|i| i.pointer.primary_released()) && app.rails.pressed.take().is_some_and(|p| p.distance(mouse) < 5.0) {
        switch(app, id, n);
    }
    true
}

pub fn draw(app: &App, painter: &egui::Painter, v: &View) {
    let Some((_, plan)) = shown_plan(app) else { return };
    let Some(w) = app.doc.as_ref().map(|d| &d.world) else { return };
    let hover = painter.ctx().pointer_hover_pos().filter(|p| painter.clip_rect().contains(*p));
    let hit = hover.and_then(|p| {
        let (o, d) = v.ray(p);
        crate::viewport::pick_terrain(&w.height, o, d, v.ortho)
    });
    let marked = app.rails.pointed.take().or_else(|| hover.and_then(|p| line_at(app, v, p, hit)));
    let steel = egui::Color32::from_rgb(130, 195, 255);
    let polyline = |l: &[[f32; 2]], width: f32, c: egui::Color32| {
        crate::viewport::draw_polyline(painter, v, w, l, egui::Stroke::new(width, c))
    };
    for (n, r) in plan.lines.iter().enumerate() {
        let wide = 3.2 + if marked == Some(n) { 2.0 } else { 0.0 };
        if r.off {
            polyline(&r.line, wide * 0.6, egui::Color32::from_rgba_unmultiplied(160, 170, 185, 110));
            continue;
        }
        polyline(&r.line, wide + 2.4, egui::Color32::from_black_alpha(180));
        polyline(&r.line, wide, steel);
        polyline(&r.line, 1.0, egui::Color32::from_rgb(240, 246, 255));
        for tun in &r.tunnels {
            let inside = dz_core::gen::cut_line(&r.line, tun[0], tun[1]);
            polyline(&inside, wide + 2.0, egui::Color32::from_black_alpha(230));
            polyline(&inside, wide * 0.45, egui::Color32::from_rgb(255, 185, 80));
        }
    }
    // Draw sized station markers.
    for st in &plan.stations {
        let Some(p) = v.project([st.pos[0], w.height.sample(st.pos[0], st.pos[1]) + 2.0, st.pos[1]]) else {
            continue;
        };
        let (rad, fill) = match st.size {
            TownSize::City => (8.0, egui::Color32::from_rgb(255, 196, 70)),
            TownSize::SmallTown => (6.5, egui::Color32::from_rgb(130, 210, 255)),
            TownSize::Village => (5.0, egui::Color32::from_rgb(160, 230, 160)),
            TownSize::Hamlet => (3.8, egui::Color32::from_rgb(210, 215, 225)),
        };
        painter.circle(p, rad, fill, egui::Stroke::new(1.5_f32, egui::Color32::BLACK));
    }
    if let Some(Some(from)) = app.rails.adding {
        if let Some(h) = hit {
            polyline(&[from, [h[0], h[2]]], 2.2, steel);
        }
        if let Some(p) = v.project([from[0], w.height.sample(from[0], from[1]), from[1]]) {
            painter.circle(p, 5.0, steel, egui::Stroke::new(1.5_f32, egui::Color32::BLACK));
        }
    }
}

/// Scripted command `rails`: `add`, `select`, `set {...}`, `off N`, `new X Z X Z`, `state`.
pub fn script(app: &mut App, arg: &str) {
    let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
    let found = |app: &App| {
        app.doc
            .as_ref()
            .and_then(|d| d.world.generators.iter().find(|g| matches!(g.kind, GeneratorKind::Railways(_))))
            .map(|g| g.id)
    };
    let id = shown(app).map(|s| s.0).or_else(|| found(app)).unwrap_or(0);
    let nums: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    match what {
        "add" => add_kind(app, GeneratorKind::Railways(Box::default()), t("Railway network"), None),
        "select" => (app.selected_generator, app.rails.show) = (Some(id), true),
        "set" => {
            if let Some(g) = gen_mut(app, id) {
                set_json(g, rest, "RAILS");
            }
        }
        "off" => {
            if let Some(n) = nums.first() {
                switch(app, id, *n as usize);
            }
        }
        "new" => {
            if let [a, b, c, d] = nums[..] {
                change(app, id, t("Add a track"), |g| g.added.push(AddedRail { from: [a, b], to: [c, d] }));
            }
        }
        _ => {
            let current = shown(app).zip(app.doc.as_ref()).is_some_and(|((id, g), d)| {
                app.rails.failed.is_some()
                    || app.rails.laid.as_ref().is_some_and(|l| l.key == rail_plan::layout_key(&d.world, id, g))
            });
            if shown(app).is_some() && (app.rails.waiting.is_some() || !current) {
                if let Some(s) = app.autoscript.as_mut() {
                    s.steps.insert(0, "rails state".into());
                }
                return;
            }
            if let Some(f) = &app.rails.failed {
                eprintln!("RAILS failed {}", f.1);
            }
            let Some((_, plan)) = shown_plan(app) else {
                return eprintln!("RAILS none");
            };
            eprintln!(
                "RAILS {} lines, {} stations, {} edge exits",
                plan.lines.len(),
                plan.stations.len(),
                plan.edge_count
            );
        }
    }
}
