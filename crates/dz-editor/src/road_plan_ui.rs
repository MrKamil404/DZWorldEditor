//! The road network in the editor: its settings, the list of its roads, and the roads drawn over
//! the map, where they are left out, added and made bigger or smaller before anything is built.
//! The network itself is worked out in [`dz_core::road_plan`].
use super::town_ui::{choice, kind_of, road_type, share, Kits};
use super::*;
use crate::camera::View;
use dz_core::road_net::{bridge, kit, tunnel};
use dz_core::town::TownSize;
use dz_core::road_plan::{self, AddedRoad, End, Plan, Road, RoadClass, RoadsGen, Survey};
use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the editor keeps about road networks.
#[derive(Default)]
pub struct Roads {
    /// The network is drawn over the map while its generator is chosen.
    pub show: bool,
    /// A network being laid out: for which generator, and for what.
    waiting: Option<(u64, u64, Receiver<anyhow::Result<Plan>>)>,
    laid: Option<Laid>,
    /// What gave no network, not tried again, and why.
    failed: Option<(u64, String)>,
    looked: Option<Instant>,
    /// Clicks on the map add a road of this class, from the first click on.
    pub adding: Option<(RoadClass, Option<[f32; 2]>)>,
    /// The road under the pointer in the list.
    pointed: Cell<Option<usize>>,
    pressed: Option<egui::Pos2>,
}

impl Roads {
    pub fn forget_layout(&mut self) {
        self.waiting = None;
        self.laid = None;
        self.failed = None;
        self.looked = None;
    }
}

/// A network laid out last.
struct Laid {
    id: u64,
    key: u64,
    /// Without what was changed by hand.
    plan: Plan,
    /// With it, and the settings it was made with.
    shown: Arc<Plan>,
    of: String,
}

/// What the panel needs to know besides the settings.
#[derive(Default)]
pub(super) struct PanelContext {
    placed: bool,
    families: Vec<String>,
    /// The kits of the user's own models for bridges and for tunnels.
    bridges: Kits,
    tunnels: Kits,
    manifests: Vec<(String, kit::Manifest)>,
    show: bool,
    working: bool,
    adding: Option<RoadClass>,
    plan: Option<Arc<Plan>>,
    /// Kilometres on the map by now.
    lengths: [f32; 4],
    note: Option<String>,
    acts: RefCell<Vec<Act>>,
}

enum Act {
    Show(bool),
    Rebuild,
    Add(Option<RoadClass>),
    GoTo(usize),
    Point(usize),
    Off(usize),
    Class(usize, RoadClass),
    Remove(usize),
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Roads(g) = kind else { return None };
    let all: Vec<_> = crate::kits_ui::choices(app);
    let kits = |of: &str| all.iter().filter(|k| k.1.kind() == of).map(|(file, m, kept)| (file.clone(), m.name.clone(), *kept)).collect();
    Some(PanelContext {
        placed: id.is_some(),
        families: app.road_families.iter().filter(|f| !dz_core::road_net::rail::is_rail(f)).cloned().collect(),
        bridges: kits("bridge"),
        tunnels: kits("tunnel"),
        manifests: all.iter().filter(|k| k.1.kind() == "tunnel").map(|k| (k.0.clone(), k.1.clone())).collect(),
        show: app.roads.show,
        working: app.roads.waiting.is_some(),
        adding: app.roads.adding.map(|a| a.0),
        plan: app.roads.laid.as_ref().filter(|l| Some(l.id) == id).map(|l| l.shown.clone()),
        lengths: id.zip(app.doc.as_ref()).map_or([0.0; 4], |(id, d)| road_plan::store::lengths(&d.world, g, id)),
        note: app.roads.failed.as_ref().filter(|_| id.is_some()).map(|f| f.1.clone()),
        acts: Default::default(),
    })
}

fn gen_mut(app: &mut App, id: u64) -> Option<&mut RoadsGen> {
    let g = app.doc.as_mut()?.world.generators.iter_mut().find(|g| g.id == id)?;
    if let GeneratorKind::Roads(g) = &mut g.kind { Some(g) } else { None }
}

/// The road network whose roads are drawn over the map.
fn shown(app: &App) -> Option<(u64, &RoadsGen)> {
    let id = app.selected_generator.filter(|_| app.mode != Mode::Mission && app.roads.show)?;
    Some((id, road_plan::gen_of(&app.doc.as_ref()?.world, id)?))
}

fn shown_plan(app: &App) -> Option<(u64, &Arc<Plan>)> {
    let (id, _) = shown(app)?;
    Some((id, &app.roads.laid.as_ref().filter(|l| l.id == id)?.shown))
}

/// Changes a network as a step to undo.
fn change(app: &mut App, id: u64, label: String, f: impl FnOnce(&mut RoadsGen)) {
    let Some(before) = app.doc.as_ref().map(|d| d.world.generators.clone()) else { return };
    let Some(g) = gen_mut(app, id) else { return };
    f(g);
    if let Some(d) = &mut app.doc { d.history.push(label, Change::Generators(before)); }
}

/// Changes the road with this number of the network drawn on the map.
fn change_road(app: &mut App, id: u64, n: usize, label: String, f: impl FnOnce(&mut road_plan::RoadEdit)) {
    let Some(line) = app.roads.laid.as_ref().filter(|l| l.id == id).and_then(|l| l.shown.roads.get(n)).map(|r| r.line.clone()) else { return };
    change(app, id, label, |g| g.edit(&line, f));
}

/// Leaves a road out, or brings it back.
fn switch(app: &mut App, id: u64, n: usize) {
    let Some(g) = app.doc.as_ref().and_then(|d| road_plan::gen_of(&d.world, id)) else { return };
    let Some((class, over)) = app.roads.laid.as_ref().and_then(|l| l.shown.roads.get(n)).map(|r| (r.class, r.over.is_some())) else { return };
    if over || class == RoadClass::Motorway {
        app.info(t("Motorways and the roads over them are changed in the settings of the network."));
        return;
    }
    if !g.kind(class).on {
        app.info(tf("Roads of the kind {0} are switched off in the settings of the network.", &[&t(class.name())]));
        return;
    }
    change_road(app, id, n, t("Leave a road out"), |e| e.off = !e.off);
}

/// Lays the network out again when its settings or the map changed.
pub fn keep(app: &mut App) {
    let ready = app.roads.waiting.as_ref().and_then(|w| match w.2.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Empty) => None,
        Err(_) => Some(Err(anyhow::anyhow!(t("Internal error")))),
    });
    if let Some(made) = ready {
        let Some((id, key, _)) = app.roads.waiting.take() else { return };
        match made {
            Err(e) => (app.roads.failed, app.roads.laid) = (Some((key, t(&format!("{e:#}")))), None),
            Ok(plan) => (app.roads.failed, app.roads.laid) = (None, Some(Laid { id, key, plan, shown: Default::default(), of: String::new() })),
        }
    }
    let Some((id, g)) = shown(app) else { app.roads.adding = None; return };
    // What was changed by hand goes on top at once.
    if let Some(l) = app.roads.laid.as_ref().filter(|l| l.id == id) {
        let of = serde_json::to_string(&(&g.edits, RoadClass::ALL.map(|c| g.kind(c).on))).unwrap_or_default();
        if l.of != of {
            let shown = Arc::new(road_plan::edited(l.plan.clone(), g));
            if let Some(l) = &mut app.roads.laid { (l.shown, l.of) = (shown, of); }
        }
    }
    // Not in the middle of a change: a value being dragged goes through many.
    if app.roads.waiting.is_some() || app.task.is_some() || app.ctx.input(|i| i.pointer.any_down()) { return; }
    const PAUSE: Duration = Duration::from_millis(300);
    if app.roads.looked.is_some_and(|l| l.elapsed() < PAUSE) {
        if app.ctx.input(|i| !i.events.is_empty()) { app.ctx.request_repaint_after(PAUSE); }
        return;
    }
    let (Some(d), Some((id, g))) = (&app.doc, shown(app)) else { return };
    let key = road_plan::layout_key(&d.world, id, g);
    let known = app.roads.laid.as_ref().is_some_and(|l| (l.id, l.key) == (id, key)) || app.roads.failed.as_ref().is_some_and(|f| f.0 == key);
    if known {
        app.roads.looked = Some(Instant::now());
        return;
    }
    let (g, land) = (g.clone(), Survey::of(&d.world, &app.db, Some(id)));
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(App::bg_pool().install(|| road_plan::lay_out(&land, &g, &dz_core::Job::default())));
        ctx.request_repaint();
    });
    (app.roads.looked, app.roads.waiting) = (Some(Instant::now()), Some((id, key, rx)));
}

/// Searches the way of every road and lays them.
pub(super) fn run(app: &mut App, id: u64) {
    app.roads.adding = None;
    let Some(d) = &mut app.doc else { return };
    let Some((label, mut g)) = d.world.generators.iter().find(|x| x.id == id).and_then(|x| if let GeneratorKind::Roads(g) = &x.kind { Some((x.name.clone(), (**g).clone())) } else { None }) else { return };
    if !super::town_ui::copy_kits(d, &[g.bridge.kind.clone(), g.tunnel.kind.clone()]) {
        app.warn(t("The kit chosen for the bridges could not be loaded"));
        return;
    }
    if RoadClass::ALL.iter().any(|c| g.kind(*c).on && g.kind(*c).game_parts) && app.road_catalog.is_empty() {
        app.warn(t("Roads of game parts need the game's road models from the work drive"));
        return;
    }
    if let Some(f) = RoadClass::ALL.iter().map(|c| g.kind(*c)).filter(|k| k.on && k.game_parts).map(|k| &k.family).find(|f| !app.road_catalog.iter().any(|p| p.family == **f)) {
        app.warn(tf("The game has no parts of the road type {0}", &[f]));
        return;
    }
    if app.ground_locked() {
        // The ground of a map of the game stays as the game has it: no embankments to lead roads
        // over a motorway either.
        g.motorway.on = false;
        for c in RoadClass::ALL {
            let k = g.kind_mut(c);
            (k.earthworks, k.tunnel) = (0.0, 0.0);
        }
    }
    let Some(d) = &app.doc else { return };
    let (land, survey) = (d.world.lite_land(), Survey::of(&d.world, &app.db, Some(id)));
    let (db, catalog) = (app.db.clone(), app.road_catalog.clone());
    app.spawn(label.clone(), move |job| {
        let plan = road_plan::plan(&survey, &g, job)?;
        let made = road_plan::build::build(land, &survey, &plan, &g, &db, &catalog, job)?;
        prewarm_models(&db, &made.models);
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = a.doc.as_mut() else { return };
            if !d.world.generators.iter().any(|x| x.id == id) { return; }
            let missing = made.missing.len();
            let first = made.missing.first().map(|m| m.0);
            let put = road_plan::store::put(&mut d.world, id, &g, made);
            let long = road_plan::store::lengths(&d.world, &g, id).iter().sum::<f32>();
            if put.changes.iter().any(|c| matches!(c, Change::Objects(_))) { d.dirty.objects = true; }
            d.history.push(label.clone(), Change::Group(put.changes));
            a.selection.retain(|i| d.world.objects.get(*i).is_some());
            a.selection_rev += 1;
            // The roads are counted anew.
            (a.line.selected_route, a.line.selected_point) = (None, None);
            if a.net.selected_edge.is_some_and(|e| d.world.road_net.edge(e).is_none()) {
                a.net.selected_edge = None;
                a.net.mark(None);
            }
            if let Some(r) = put.area { a.height_changed(r); }
            a.info(tf("{0}: {1} km of roads", &[&label, &format!("{long:.1}")]));
            if let Some(p) = first {
                a.warn(tf("{0} roads found no way within their slope and curves, the first near {1}, {2}. Allow steeper roads, tighter curves or longer bridges.", &[&missing.to_string(), &format!("{:.0}", p[0]), &format!("{:.0}", p[1])]));
            }
        }) as Finish)
    });
}

// ---------------------------------------------------------------- settings

fn many(class: RoadClass) -> String {
    match class {
        RoadClass::Motorway => t("Motorways"),
        RoadClass::Main => t("Main roads"),
        RoadClass::Local => t("Local roads"),
        RoadClass::Field => t("Tracks"),
    }
}

pub(super) fn panel(ui: &mut egui::Ui, g: &mut RoadsGen, cx: &KindContext) {
    let Some(p) = &cx.roads else { return };
    ui.weak(t("Joins the places of the map with roads: main roads between towns, local roads to villages and tracks to hamlets."));
    if p.placed {
        ui.horizontal(|ui| {
            let mut show = p.show;
            if crate::theme::check(ui, &mut show, t("Show the roads on the map")).on_hover_text(t("Draws the network over the map as it would be laid out, before anything is made.")).changed() { p.acts.borrow_mut().push(Act::Show(show)); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(crate::icons::with(crate::icons::ARROWS_CLOCKWISE, &t("Rebuild"))).min_size(egui::vec2(0.0, 24.0))).on_hover_text(t("Recomputes the preview layout from scratch.")).clicked() {
                    p.acts.borrow_mut().push(Act::Rebuild);
                }
            });
        });
    }
    for (n, class) in RoadClass::ALL.into_iter().enumerate() {
        let title = if p.lengths[n] > 0.0 { format!("{} ({} km)", many(class), format_args!("{:.1}", p.lengths[n])) } else { many(class) };
        group(ui, ["roads_motorway", "roads_main", "roads_local", "roads_field"][n], title, class != RoadClass::Motorway || g.motorway.on, |ui| ui.push_id(n, |ui| kind_rows(ui, g, class, p)).inner);
    }
    group(ui, "roads_net", t("Network"), true, |ui| {
        ui.scope(|ui| number(ui, t("Longest way round"), &mut g.detour, 1.1..=6.0)).response.on_hover_text(t("Another road joins two places when the way round is longer than this many times the straight line. Less makes a denser network."));
        ui.scope(|ui| share(ui, t("Shared roads"), &mut g.together)).response.on_hover_text(t("How far roads go out of their way to run along one another. Little makes many straight roads, much makes few that branch."));
        ui.scope(|ui| count_row(ui, t("Roads out of the map"), &mut g.exits, 0..=12)).response.on_hover_text(t("How many main roads run on to the edge of the map."));
    });
    let kinds = |c: &dyn Fn(&road_plan::RoadKind) -> bool| RoadClass::ALL.into_iter().any(|k| g.kind(k).on && c(g.kind(k)));
    let (bridges, tunnels, classic) = (kinds(&|k| k.bridge > 0.0 && !(k.game_parts && g.game_bridges)), kinds(&|k| k.tunnel > 0.0), kinds(&|k| k.game_parts && k.bridge > 0.0));
    if bridges || tunnels || classic {
        group(ui, "roads_built", t("Bridges and tunnels"), true, |ui| {
            if classic {
                crate::theme::check(ui, &mut g.game_bridges, t("Bridges of the game on roads of game parts")).on_hover_text(t("Off: those roads cross on generated bridges too, which are as long as they have to be. A bridge of the game comes in pieces of one length."));
            }
            if bridges {
                ui.weak(t("Bridges"));
                let builtin: Vec<(&str, &str)> = bridge::KINDS.iter().map(|k| (k.id, k.name)).collect();
                let mut kind = g.bridge.kind.clone();
                ui.push_id("bridge", |ui| kind_of(ui, &mut kind, &builtin, &p.bridges));
                if kind != g.bridge.kind { g.bridge = bridge::Bridge { walk: g.bridge.walk, ..bridge::Bridge::new(&kind) }; }
                ui.push_id("walk_b", |ui| number(ui, t("Walkways m"), &mut g.bridge.walk, 0.0..=8.0));
            }
            if tunnels {
                ui.weak(t("Tunnels"));
                let builtin: Vec<(&str, &str)> = tunnel::KINDS.iter().map(|k| (k.id, k.name)).collect();
                let mut kind = g.tunnel.kind.clone();
                ui.push_id("tunnel", |ui| kind_of(ui, &mut kind, &builtin, &p.tunnels));
                if kind != g.tunnel.kind {
                    match kit::name_in(&kind).and_then(|f| p.manifests.iter().find(|m| m.0 == f)) {
                        Some((f, m)) => g.tunnel.take_kit(f, m),
                        None => (g.tunnel.kind, g.tunnel.shape) = (kind, Vec::new()),
                    }
                }
                let portal = tunnel::PORTALS.iter().find(|x| x.0 == g.tunnel.portal).unwrap_or(&tunnel::PORTALS[0]);
                row(ui, &t("Entrance"), |ui| {
                    egui::ComboBox::from_id_salt("portal").selected_text(t(portal.1)).width(ui.available_width()).truncate().show_ui(ui, |ui| {
                        for (id, name) in tunnel::PORTALS { ui.selectable_value(&mut g.tunnel.portal, id.to_string(), t(name)); }
                    });
                });
                number(ui, t("Lamps every"), &mut g.tunnel.lamps, 0.0..=100.0);
            }
        });
    }
    if p.placed { list(ui, p); }
}

fn kind_rows(ui: &mut egui::Ui, g: &mut RoadsGen, class: RoadClass, p: &PanelContext) {
    let game_bridges = g.game_bridges;
    let k = g.kind_mut(class);
    let fast = class == RoadClass::Motorway;
    let lay = crate::theme::check(ui, &mut k.on, if fast { t("Lay a motorway") } else { t("Lay these roads") });
    if fast { lay.on_hover_text(t("It crosses the map past the biggest towns. Other roads go over it on viaducts, and interchanges with slip roads join them to it.")); }
    if !k.on { return; }
    row(ui, &t("Made as"), |ui| {
        let name = |game: bool| if game { t("Parts of the game") } else { t("Generated road") };
        egui::ComboBox::from_id_salt("made").selected_text(name(k.game_parts)).show_ui(ui, |ui| {
            for game in [false, true] { ui.selectable_value(&mut k.game_parts, game, name(game)); }
        });
    });
    if !fast { road_type(ui, t("Road type"), &mut k.family, &p.families); }
    number(ui, t("Steepest %"), &mut k.max_grade, 2.0..=25.0);
    number(ui, t("Tightest curve m"), &mut k.min_radius, 8.0..=500.0);
    ui.scope(|ui| number(ui, t("Earthworks m"), &mut k.earthworks, 0.0..=15.0)).response.on_hover_text(t("How deep the road may be cut into the land and how high it may be built up."));
    ui.scope(|ui| number(ui, t("Longest bridge m"), &mut k.bridge, 0.0..=600.0)).response.on_hover_text(if k.game_parts && game_bridges { t("0 for no bridges. Bridges of the game may be shorter than this.") } else { t("0 for no bridges.") });
    ui.scope(|ui| number(ui, t("Longest tunnel m"), &mut k.tunnel, 0.0..=1500.0)).response.on_hover_text(t("0 for no tunnels. A road goes through a hill only where the way over or round it is much longer. Roads of game parts can have them too."));
    if fast {
        crate::panels::motorway_fields(ui, &mut g.carriageways);
        row(ui, &t("Interchanges at"), |ui| {
            choice(ui, "interchanges", &mut g.interchanges, &TownSize::ALL[1..], TownSize::name);
        });
        ui.weak(t("Towns of this size and bigger get an interchange. Elsewhere roads only go over the motorway."));
    }
}

/// What a road is called in the list: the places it joins.
fn name_of(plan: &Plan, r: &Road) -> String {
    let end = |e: End| match e {
        End::Stop(n) => match plan.stops.get(n) {
            Some(s) if s.size.is_none() => match plan.crossing_at(n) {
                Some(c) if c.interchange => t("interchange"),
                Some(_) => t("viaduct"),
                None => t("edge of the map"),
            },
            Some(s) => s.name.clone(),
            None => String::new(),
        },
        End::Road(_) | End::Standing(_) => t("junction"),
        End::Open => t("open land"),
    };
    format!("{} - {}", end(r.ends[0]), end(r.ends[1]))
}

fn list(ui: &mut egui::Ui, p: &PanelContext) {
    ui.separator();
    let none = Arc::default();
    let plan = p.plan.as_ref().unwrap_or(&none);
    ui.horizontal(|ui| {
        ui.strong(format!("{} ({})", t("Roads"), plan.roads.iter().filter(|r| !r.off).count()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut adding = p.adding.is_some();
            if ui.toggle_value(&mut adding, crate::icons::with(crate::icons::PLUS, &t("Add"))).on_hover_text(t("Two clicks on the map add a road from the first to the second. Its way is found by itself.")).changed() { p.acts.borrow_mut().push(Act::Add(adding.then_some(RoadClass::Local))); }
            if let Some(mut class) = p.adding { if choice(ui, "roads_adding", &mut class, &RoadClass::ROADS, RoadClass::name) { p.acts.borrow_mut().push(Act::Add(Some(class))); } }
        });
    });
    if p.working { ui.weak(t("Laying out the network...")); }
    if let Some(n) = &p.note { ui.colored_label(crate::theme::pal().warn, n); }
    if !plan.cut_off.is_empty() {
        let names: Vec<&str> = plan.cut_off.iter().filter_map(|n| plan.stops.get(*n)).map(|s| s.name.as_str()).collect();
        ui.colored_label(crate::theme::pal().warn, tf("No road can reach: {0}", &[&names.join(", ")]));
    }
    ui.weak(t("Click a road on the map to leave it out or bring it back. The lines show about where the roads run; Generate finds the exact way."));
    let height = ui.spacing().interact_size.y;
    let mut acts = p.acts.borrow_mut();
    egui::ScrollArea::vertical().id_salt("roads_list").max_height(height * 14.0).auto_shrink([false, true]).show_rows(ui, height, plan.roads.len(), |ui, range| {
        for n in range {
            let r = &plan.roads[n];
            let line = ui.push_id(n, |ui| ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                // A motorway and the ways over it are settled in the settings.
                let own = r.class == RoadClass::Motorway || r.over.is_some();
                if own {
                    ui.weak(match r.over.and_then(|c| plan.crossings.get(c)) { Some(c) if c.interchange => t("Interchange"), Some(_) => t("Viaduct"), None => t(r.class.name()) });
                }
                let eye = if r.off { crate::icons::EYE_SLASH } else { crate::icons::EYE };
                if !own && ui.small_button(eye).on_hover_text(if r.off { t("Left out. Click to bring it back.") } else { t("Click to leave it out.") }).clicked() { acts.push(Act::Off(n)); }
                let mut class = r.class;
                if !own && choice(ui, "class", &mut class, &RoadClass::ROADS, RoadClass::name) { acts.push(Act::Class(n, class)); }
                if r.added.is_some() && ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() { acts.push(Act::Remove(n)); }
                let text = egui::RichText::new(format!("{:.1} km  {}", r.length() / 1000.0, name_of(plan, r)));
                let text = if r.off { text.weak() } else { text };
                if ui.add(egui::Label::new(text).truncate().sense(egui::Sense::click())).on_hover_text(t("Show on the map")).clicked() { acts.push(Act::GoTo(n)); }
            }).response).inner;
            if ui.rect_contains_pointer(line.rect) { acts.push(Act::Point(n)); }
        }
    });
}

/// Does what was clicked in the panel.
pub(super) fn apply(app: &mut App, id: u64, cx: &KindContext) {
    let Some(p) = &cx.roads else { return };
    for act in p.acts.take() {
        match act {
            Act::Show(on) => app.roads.show = on,
            Act::Rebuild => {
                app.roads.show = true;
                app.roads.waiting = None;
                app.roads.laid = None;
                app.roads.failed = None;
                app.roads.looked = None;
            }
            Act::Add(class) => {
                let from = app.roads.adding.and_then(|a| a.1);
                app.roads.adding = class.map(|c| (c, from));
                app.roads.show |= class.is_some();
            }
            Act::GoTo(n) => {
                let Some(r) = p.plan.as_ref().and_then(|p| p.roads.get(n)) else { continue };
                let long = r.length();
                let at = dz_core::gen::point_along(&r.line, long * 0.5);
                crate::goto::fly_to(app, dz_core::goto::Spot { x: at[0], z: at[1], radius: (long * 0.5).max(100.0) });
            }
            Act::Point(n) => app.roads.pointed.set(Some(n)),
            Act::Off(n) => switch(app, id, n),
            Act::Class(n, class) => {
                let added = p.plan.as_ref().and_then(|p| p.roads.get(n)).and_then(|r| r.added);
                change_road(app, id, n, t("Change the kind of a road"), |e| e.class = Some(class));
                // One drawn by hand simply is of that class.
                if let Some(a) = added.and_then(|k| gen_mut(app, id)?.added.get_mut(k)) { a.class = class; }
            }
            Act::Remove(n) => {
                let Some(k) = p.plan.as_ref().and_then(|p| p.roads.get(n)).and_then(|r| r.added) else { continue };
                change(app, id, t("Delete a road"), |g| if k < g.added.len() { g.added.remove(k); });
            }
        }
    }
}

// ---------------------------------------------------------------- on the map

/// The road under the pointer.
fn road_at(app: &App, v: &View, mouse: egui::Pos2, hit: Option<[f32; 3]>) -> Option<usize> {
    let (_, plan) = shown_plan(app)?;
    let h = hit?;
    let w = &app.doc.as_ref()?.world;
    let near = plan.roads.iter().enumerate().filter_map(|(n, r)| {
        let (_, along, ..) = dz_core::gen::nearest_along(&r.line, [h[0], h[2]])?;
        let p = dz_core::gen::point_along(&r.line, along);
        Some((v.project([p[0], w.height.sample(p[0], p[1]), p[1]])?.distance(mouse), n))
    });
    near.filter(|(d, _)| *d < 9.0).min_by(|a, b| a.0.total_cmp(&b.0)).map(|r| r.1)
}

/// Leaving roads out with a click and drawing new ones. True when the pointer was taken.
pub fn map_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<[f32; 3]>, mouse: egui::Pos2) -> bool {
    if !biomes_ui::takes_clicks(app) { return false; }
    let Some((id, _)) = shown(app) else { return false };
    if let Some((class, from)) = app.roads.adding {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            // Esc first lets go of the first point.
            app.roads.adding = from.map(|_| (class, None));
            return true;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        if let Some(h) = hit.filter(|_| resp.clicked()) {
            let at = [h[0], h[2]];
            match from {
                None => app.roads.adding = Some((class, Some(at))),
                Some(from) => {
                    change(app, id, t("Add a road"), |g| g.added.push(AddedRoad { from, to: at, class }));
                    app.roads.adding = Some((class, None));
                }
            }
        }
        return true;
    }
    if ctx.input(|i| i.modifiers.any()) { return false; }
    let Some(n) = road_at(app, v, mouse, hit) else { app.roads.pressed = None; return false };
    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    if ctx.input(|i| i.pointer.primary_pressed()) && resp.is_pointer_button_down_on() { app.roads.pressed = Some(mouse); }
    if ctx.input(|i| i.pointer.primary_released()) && app.roads.pressed.take().is_some_and(|p| p.distance(mouse) < 5.0) { switch(app, id, n); }
    true
}

fn color(class: RoadClass) -> egui::Color32 {
    match class {
        RoadClass::Motorway => egui::Color32::from_rgb(235, 60, 90),
        RoadClass::Main => egui::Color32::from_rgb(255, 120, 70),
        RoadClass::Local => egui::Color32::from_rgb(255, 214, 90),
        RoadClass::Field => egui::Color32::from_rgb(196, 158, 112),
    }
}

/// Draws the chosen network: each road in the colour of its class, with its tunnels.
pub fn draw(app: &App, painter: &egui::Painter, v: &View) {
    let Some((_, plan)) = shown_plan(app) else { return };
    let Some(w) = app.doc.as_ref().map(|d| &d.world) else { return };
    let hover = painter.ctx().pointer_hover_pos().filter(|p| painter.clip_rect().contains(*p));
    let hit = hover.and_then(|p| { let (o, d) = v.ray(p); crate::viewport::pick_terrain(&w.height, o, d, v.ortho) });
    let marked = app.roads.pointed.take().or_else(|| hover.and_then(|p| road_at(app, v, p, hit)));
    let polyline = |l: &[[f32; 2]], width: f32, c: egui::Color32| crate::viewport::draw_polyline(painter, v, w, l, egui::Stroke::new(width, c));
    // The small ones first, so the main roads lie on top.
    for class in RoadClass::ALL.into_iter().rev() {
        for (n, r) in plan.roads.iter().enumerate().filter(|(_, r)| r.class == class) {
            let wide = match class { RoadClass::Motorway => 6.0, RoadClass::Main => 3.6, RoadClass::Local => 2.6, RoadClass::Field => 1.8 } + if marked == Some(n) { 2.0 } else { 0.0 };
            if r.off {
                polyline(&r.line, wide * 0.6, egui::Color32::from_rgba_unmultiplied(170, 170, 170, 120));
                continue;
            }
            polyline(&r.line, wide + 1.8, egui::Color32::from_black_alpha(150));
            polyline(&r.line, wide, color(class));
            for t in &r.tunnels {
                let inside = dz_core::gen::cut_line(&r.line, t[0], t[1]);
                polyline(&inside, wide + 1.8, egui::Color32::from_black_alpha(220));
                polyline(&inside, wide * 0.4, color(class));
            }
        }
    }
    if let Some((class, Some(from))) = app.roads.adding {
        if let Some(h) = hit { polyline(&[from, [h[0], h[2]]], 2.0, color(class)); }
        if let Some(p) = v.project([from[0], w.height.sample(from[0], from[1]), from[1]]) { painter.circle(p, 5.0, color(class), egui::Stroke::new(1.5f32, egui::Color32::BLACK)); }
    }
}

/// The command `roads` of scripted runs: `add` puts a network on the map, `set {...}` changes its
/// settings, `off N`, `class N main|local|field` and `new X Z X Z` change roads, `state` writes
/// them.
pub fn script(app: &mut App, arg: &str) {
    let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
    let found = |app: &App| app.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| matches!(g.kind, GeneratorKind::Roads(_)))).map(|g| g.id);
    let id = shown(app).map(|s| s.0).or_else(|| found(app)).unwrap_or(0);
    let nums: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    match what {
        "add" => add_kind(app, GeneratorKind::Roads(Box::default()), t("Road network"), None),
        "select" => (app.selected_generator, app.roads.show) = (Some(id), true),
        "set" => if let Some(g) = gen_mut(app, id) { set_json(g, rest, "ROADS"); },
        "off" => if let Some(n) = nums.first() { switch(app, id, *n as usize); },
        "class" => if let Some(n) = nums.first() {
            let class = if rest.ends_with("main") { RoadClass::Main } else if rest.ends_with("field") { RoadClass::Field } else { RoadClass::Local };
            change_road(app, id, *n as usize, t("Change the kind of a road"), |e| e.class = Some(class));
        },
        "new" => if let [a, b, c, d] = nums[..] { change(app, id, t("Add a road"), |g| g.added.push(AddedRoad { from: [a, b], to: [c, d], class: RoadClass::Local })); },
        _ => {
            // The network may still be worked out.
            let current = shown(app).zip(app.doc.as_ref()).is_some_and(|((id, g), d)| app.roads.failed.is_some() || app.roads.laid.as_ref().is_some_and(|l| l.key == road_plan::layout_key(&d.world, id, g)));
            if shown(app).is_some() && (app.roads.waiting.is_some() || !current) {
                if let Some(s) = app.autoscript.as_mut() { s.steps.insert(0, "roads state".into()); }
                return;
            }
            if let Some(f) = &app.roads.failed { eprintln!("ROADS failed {}", f.1); }
            let Some((_, plan)) = shown_plan(app) else { return eprintln!("ROADS none") };
            for (k, r) in plan.roads.iter().enumerate() {
                let at = dz_core::gen::point_along(&r.line, r.length() * 0.5);
                eprintln!("ROAD {k} {:?} {:.0} m {} off={} tunnels={} at {:.0} {:.0}", r.class, r.length(), name_of(plan, r), r.off, r.tunnels.len(), at[0], at[1]);
            }
            eprintln!("ROADS {} undo={:?}", plan.roads.len(), app.doc.as_ref().and_then(|d| d.history.undo_label()));
        }
    }
}
