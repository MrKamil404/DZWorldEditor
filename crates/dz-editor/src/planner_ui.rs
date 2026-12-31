//! The window of the planner: the steps of a whole map, each done by a generator of the project.
//!
//! The settings of a step are the panel of its generator, the same as in the Details, and the
//! pictures over the map are those of the chosen generator, so choosing a step chooses its
//! generator. The steps to make run one after another: a step starts when nothing else is at
//! work, so the queue of generators, their progress and Cancel are those of the editor.
use super::town_ui::share;
use super::*;
use dz_core::biomes::BiomeGen;
use dz_core::landscape::BendLineGen;
use dz_core::planner::{airfields, camps, castles, clear_override, digs, fields, find_override, military, plan_of, put_airfields, put_camps, put_castles, put_digs, put_fields, put_military, set_edit, set_override, BakePart, Planner, SiteEdit, State, Step};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct PreviewSite {
    label: String,
    subtitle: String,
    pos: [f32; 2],
    orig: [f32; 2],
    outline: Vec<[f32; 2]>,
    line: Option<Vec<[f32; 2]>>,
    off: bool,
    color: egui::Color32,
    default_kind: GeneratorKind,
}

#[derive(Clone)]
enum SitePreview {
    Sites(Step, Vec<PreviewSite>),
    Power(Vec<(Vec<[f32; 2]>, bool)>, Vec<[f32; 2]>),
}

#[derive(Clone, Debug, PartialEq)]
enum SelectedItem {
    Existing(u64),
    Planned(Step, [f32; 2]),
    PlannedPlace(u64),
}

#[derive(Default)]
pub struct PlannerView {
    pub open: bool,
    chosen: Option<Step>,
    selected_item: Option<SelectedItem>,
    run: Option<Run>,
    /// How the steps stand at this revision of the project.
    seen: Option<(u64, Planner, Vec<State>)>,
    /// How many tasks ended well, and whether the last one did not.
    ended: u64,
    failed: bool,
    /// The generator whose task runs.
    pub started: Option<u64>,
    /// When a scripted run presses Cancel: scripts stand still while a task runs.
    cancel_at: Option<std::time::Instant>,
    /// Background preview for Airfields, Castles, Military, Camps, Caves and Power.
    preview_waiting: Option<(Step, u64, Receiver<SitePreview>)>,
    preview_key: Option<(Step, u64)>,
    preview_looked: Option<Instant>,
    preview: Option<SitePreview>,
    /// Site currently being dragged on the map: `(step, orig_pos)`.
    drag_site: Option<(Step, [f32; 2])>,
    /// Pending click to distinguish click (toggle off/on) from drag (move).
    pressed_site: Option<(Step, [f32; 2], egui::Pos2)>,
}

impl PlannerView {
    /// Another project was opened: only the window stays.
    pub fn forget(&mut self) {
        *self = Self { open: self.open, ..Default::default() };
    }
}

/// Steps being made.
struct Run {
    left: VecDeque<Step>,
    /// The step at work, and the tasks that had ended when it began.
    now: Option<(Step, u64)>,
    /// What these steps made before is still to be cleared away.
    clear: bool,
}

pub fn open(app: &mut App) {
    app.planner.open = true;
}

fn icon(s: Step) -> &'static str {
    use crate::icons::*;
    match s {
        Step::Terrain => MOUNTAINS,
        Step::Water => WAVES,
        Step::Places => MAP_PIN,
        Step::Roads => ROAD_HORIZON,
        Step::Railways => TRAIN,
        Step::Buildings => HOUSE,
        Step::Airfields => AIRPLANE,
        Step::Castles => SHIELD,
        Step::Military => CROSSHAIR,
        Step::Camps => TENT,
        Step::Fields => GRAINS,
        Step::Biomes => TREE_EVERGREEN,
        Step::SeaIce => SNOWFLAKE,
        Step::Power => LIGHTNING,
        Step::Caves => SHOVEL,
        Step::Signs => SIGNPOST,
        Step::Barriers => BARRICADE,
        Step::TownDamage | Step::VillageDamage | Step::RoadDamage => CAR,
        Step::Stands => BINOCULARS,
        Step::Snow => SNOWFLAKE,
        Step::Ivy => LEAF,
        Step::Bake => IMAGE,
    }
}

fn about_step(s: Step) -> &'static str {
    match s {
        Step::Terrain => "Shapes the land with mountains, valleys and coasts. Leave it off on a map that has its terrain.",
        Step::Water => "Finds where rivers run and lakes stand, so that towns and roads know the water. The biomes decide how much of it there is.",
        Step::Places => "Chooses where cities, towns, villages and hamlets lie and names them. Move, rename or leave them out on the map before you go on.",
        Step::Roads => "Joins the settlements with motorways, main roads, local roads and tracks. They are drawn on the map before they are made.",
        Step::Railways => "Joins chosen settlements (by type or from a list) and reachable map edges with railways, size-dependent stations, sidings, signals and crossing barriers.",
        Step::Buildings => "Builds every settlement along the roads that lead through it.",
        Step::Airfields => "Finds flat ground clear of water, settlements and roads for military and civilian airfields, each as a generator you can move or edit.",
        Step::Castles => "Finds prominent hilltops clear of settlements and airfields for castles and ruins, each as a generator you can move or edit.",
        Step::Military => "Finds flat ground outside settlements for military bases, outposts and radar complexes, each as a generator you can move or edit.",
        Step::Camps => "Finds flat clearings outside settlements for pioneer and woodland summer camps, each as a generator you can move or edit.",
        Step::Fields => "Lays fields round the settlements, off roads, water, buildings and steep ground.",
        Step::Biomes => "Plants forests, places rocks and paints the ground and the satellite image round all that was built.",
        Step::SeaIce => "Lays Sakhal sea-ice shelves, pack ice with open water leads, and optional navigable bridges off the coast.",
        Step::Power => "Joins the towns with high voltage lines and transformer stations. Forests later leave a strip free under them.",
        Step::Caves => "Finds hillsides for caves and mine adits and digs them out. Each becomes a generator with a line you can change.",
        Step::Signs => "Puts signs with the names of the places at the roads into them.",
        Step::Barriers => "Puts crash barriers on the outer side of sharp bends of paved roads between the settlements.",
        Step::TownDamage => "Cracks, wrecks and rubble on the streets of small towns and cities.",
        Step::VillageDamage => "Cracks, wrecks and rubble on the roads through villages and hamlets.",
        Step::RoadDamage => "Cracks, wrecks and rubble on the roads between the settlements.",
        Step::Stands => "Puts deer stands at the edges of the forests and feeders inside them.",
        Step::Snow => "Lays snow on the roofs of the buildings.",
        Step::Ivy => "Grows ivy on the walls of the buildings.",
        Step::Bake => "Draws what stands on the map into the satellite image as seen from above. Each part is a layer of its own, so one can be made again, faded or hidden without the others.",
    }
}

fn state_name(s: State) -> (&'static str, &'static str, egui::Color32) {
    let p = crate::theme::pal();
    match s {
        State::Off => (crate::icons::MINUS, "Left out", p.text_dim),
        State::New => (crate::icons::CIRCLE, "Not made yet", p.text_dim),
        State::Done => (crate::icons::CHECK_CIRCLE, "Made", p.accent),
        State::Old => (crate::icons::WARNING, "Out of date: its settings or an earlier step changed", p.warn),
    }
}

fn world(app: &App) -> Option<&World> {
    app.doc.as_ref().map(|d| &d.world)
}

/// Whether the ground can be shaped, painted and laid with roads: a map of the game keeps its own.
fn allowed(app: &App, s: Step) -> bool {
    !(app.ground_locked() && matches!(s, Step::Terrain | Step::Water | Step::Airfields | Step::Fields | Step::Caves | Step::Bake))
}

/// The steps with how they stand, worked out again when the project changed.
fn look(app: &mut App) -> Option<(Planner, Vec<State>)> {
    let d = app.doc.as_ref()?;
    let revision = d.history.revision;
    if let Some((_, p, s)) = app.planner.seen.as_ref().filter(|s| s.0 == revision) {
        return Some((p.clone(), s.clone()));
    }
    let p = plan_of(&d.world);
    let states: Vec<State> = Step::ALL.iter().map(|s| if allowed(app, *s) { p.state(&d.world, *s) } else { State::Off }).collect();
    app.planner.seen = Some((revision, p.clone(), states.clone()));
    Some((p, states))
}

/// Changes the plan, as a step to undo when it has a label.
fn change(app: &mut App, label: Option<String>, f: impl FnOnce(&mut Planner, &mut World)) {
    let Some(d) = &mut app.doc else { return };
    let mut p = plan_of(&d.world);
    f(&mut p, &mut d.world);
    let before = d.world.meta.planner.replace(p);
    match label {
        Some(l) => d.history.push(l, Change::Planner(before.map(Box::new))),
        None => d.history.revision += 1,
    }
}

/// Makes sure a step has its generator, and gives it.
fn generator(app: &mut App, s: Step) -> Option<u64> {
    let name = t(match s {
        Step::Terrain => "Realistic terrain",
        Step::Water | Step::Biomes => "Biomes",
        Step::Places => "Settlement network",
        Step::Roads => "Road network",
        Step::Railways => "Railway network",
        Step::Fields => "Fields",
        s if s.has_generator() => s.name(),
        _ => return None,
    });
    let p = plan_of(world(app)?);
    if p.generator(s).is_none() {
        let before = world(app)?.generators.clone();
        // Not everyone has the barriers of the newest map unpacked on the work drive.
        let plain = s == Step::Barriers && app.assets.resolve(&BendLineGen::crash_barriers().model).is_none();
        change(app, Some(t("Add generator")), |p, w| {
            p.ensure(w, s, &name);
            let id = p.generator(s);
            if let Some(g) = w.generators.iter_mut().find(|g| plain && Some(g.id) == id) { g.kind = GeneratorKind::BendLine(BendLineGen::plain_barriers()); }
        });
        let d = app.doc.as_mut()?;
        d.history.push(t("Add generator"), Change::Generators(before));
        d.history.group_last(2, t("Add generator"));
    }
    plan_of(world(app)?).generator(s)
}

/// Shows a step: its settings in the window and what it would make on the map.
fn choose(app: &mut App, s: Step) {
    if app.planner.chosen != Some(s) {
        app.planner.selected_item = None;
    }
    app.planner.chosen = Some(s);
    if let Some(id) = generator(app, s) {
        app.selected_generator = Some(id);
        app.selected_modifiers.clear();
    }
    (app.biomes.show, app.biomes.show_water) = (s == Step::Biomes, s == Step::Water);
    // Beside roads that are there, those the preview would lay round the houses only confuse.
    app.roads.show = s == Step::Roads && look(app).is_some_and(|(_, states)| states[Step::ALL.iter().position(|x| *x == s).unwrap_or(0)] != State::Done);
    app.rails.show = s == Step::Railways && look(app).is_some_and(|(_, states)| states[Step::ALL.iter().position(|x| *x == s).unwrap_or(0)] != State::Done);
}

// ---------------------------------------------------------------- making the steps

/// Whether the planner lets the generators run now, one after another.
pub fn at_work(app: &App) -> bool {
    app.planner.run.is_some()
}

/// The step generator `id` is run for.
pub(super) fn step_of(app: &App, id: u64) -> Option<Step> {
    let s = app.planner.run.as_ref()?.now?.0;
    (plan_of(world(app)?).generator(s) == Some(id)).then_some(s)
}

/// How the biomes run for a step: for their water alone, or for the rest round it.
pub(super) fn biomes_for(app: &App, id: u64, g: BiomeGen) -> BiomeGen {
    match step_of(app, id) {
        Some(Step::Water) => g.only_water(),
        Some(Step::Biomes) => {
            let water = world(app).is_some_and(|w| plan_of(w).water.on);
            BiomeGen { keep_water: g.keep_water || water, ..g }
        }
        _ => g,
    }
}

/// Makes these steps, after asking about the surfaces the biomes lack: at the end of a long run
/// nobody may be there to answer.
fn start(app: &mut App, steps: Vec<Step>) {
    let steps: VecDeque<Step> = steps.into_iter().filter(|s| allowed(app, *s)).collect();
    if steps.is_empty() || at_work(app) { return; }
    app.planner.run = Some(Run { clear: steps.len() > 1, left: steps, now: None });
    if app.planner.run.as_ref().is_some_and(|r| r.left.contains(&Step::Biomes)) {
        if let Some(id) = generator(app, Step::Biomes) { biomes_ui::ask_surfaces(app, id, crate::app::BiomeApplyTarget::Plan(id)); }
    }
}

/// Lets go of the steps still to be made. What is made stays.
pub fn stop(app: &mut App) {
    if let Some(Run { now: Some((s, _)), .. }) = app.planner.run.take() {
        if let Some(d) = &mut app.doc { d.history.end_group(t(s.name())); }
    }
}

/// Said by the editor when a task ended. `pushed` are the steps to undo there were before.
pub fn task_ended(app: &mut App, title: &str, well: bool, pushed: u64) {
    // Scripted runs write how long each piece of the work took.
    if app.autoscript.is_some() && at_work(app) { eprintln!("PLANTASK {title} well={well} at {:.0} s", app.ctx.input(|i| i.time)); }
    let started = app.planner.started.take();
    (app.planner.ended, app.planner.failed) = (app.planner.ended + u64::from(well), !well);
    // A generator run by its own button is noted in the plan too.
    let planned = world(app).is_some_and(|w| w.meta.planner.is_some());
    let Some(id) = started.filter(|_| well && planned && !at_work(app)) else { return };
    let new = app.doc.as_ref().is_some_and(|d| d.history.pushed > pushed);
    let label = app.doc.as_ref().and_then(|d| d.history.undo_label()).map(str::to_string).filter(|_| new);
    change(app, label.clone(), |p, w| p.ran(w, id));
    if let (Some(l), Some(d)) = (label, &mut app.doc) { d.history.group_last(2, l); }
}

/// Goes on with the next step once the one before it is made.
pub fn keep(app: &mut App) {
    if app.planner.cancel_at.is_some_and(|t| t <= std::time::Instant::now()) {
        app.planner.cancel_at = None;
        app.cancel_task();
    }
    let Some(run) = &app.planner.run else { return };
    let busy = app.task.is_some() || !app.gen_queue.is_empty() || !matches!(app.dialog, Dialog::None) || app.assets_rx.is_some() || app.road_rx.is_some();
    if app.doc.is_none() { app.planner.run = None; return; }
    if let Some((s, ended)) = run.now {
        if app.planner.failed {
            stop(app);
            app.warn(tf("The planner stopped at the step {0}", &[&t(s.name())]));
            return;
        }
        if busy { return; }
        if app.planner.ended == ended {
            // Nothing was started: what is wrong has been said. What later steps are built on
            // has to be there; the others are passed over.
            if matches!(s, Step::Terrain | Step::Water | Step::Places | Step::Roads | Step::Buildings | Step::Fields | Step::Biomes) { return stop(app); }
            if let Some(d) = &mut app.doc { d.history.end_group(t(s.name())); }
            if let Some(r) = &mut app.planner.run { r.now = None; }
        } else {
            finish(app, s);
        }
    }
    if busy { return; }
    let Some(next) = app.planner.run.as_mut().and_then(|r| r.left.pop_front()) else {
        app.planner.run = None;
        app.info(t("The planner made all its steps"));
        return;
    };
    let ended = app.planner.ended;
    app.planner.failed = false;
    if let Some(r) = &mut app.planner.run { r.now = Some((next, ended)); }
    choose(app, next);
    if let Some(d) = &mut app.doc { d.history.begin_group(); }
    if app.planner.run.as_mut().is_some_and(|r| std::mem::take(&mut r.clear)) { clear(app, next); }
    make(app, next);
    app.ctx.request_repaint();
}

/// Whether a generator has made anything that is on the map.
fn has_run(w: &World, id: u64) -> bool {
    w.generators.iter().any(|g| g.id == id && !(g.objects.is_empty() && g.routes.is_empty() && g.net_roads.is_empty() && g.modifier.is_none() && g.river_modifier.is_none() && g.mask_modifier.is_none() && g.sat_modifier.is_none()))
}

/// Clears away what the steps of this run made before, so that the first of them do not go
/// round what the later ones are about to replace. The same settings then give the same map.
fn clear(app: &mut App, first: Step) {
    let (Some(w), Some(run)) = (world(app), &app.planner.run) else { return };
    let p = plan_of(w);
    let again: Vec<Step> = std::iter::once(first).chain(run.left.iter().copied()).collect();
    let (forests, others): (Vec<Step>, Vec<Step>) = again.iter().partition(|s| **s == Step::Biomes && !again.contains(&Step::Water));
    let mut ids: Vec<u64> = others.iter().filter_map(|s| p.generator(*s)).collect();
    // Their water belongs to a step that is not made again.
    let but_water: Vec<u64> = forests.iter().filter_map(|s| p.generator(*s)).filter(|id| has_run(w, *id)).collect();
    if again.contains(&Step::Buildings) { ids.extend(p.towns(w)); }
    if again.contains(&Step::Airfields) { ids.extend(&p.airfield_plan.made); }
    if again.contains(&Step::Castles) { ids.extend(&p.castle_plan.made); }
    if again.contains(&Step::Military) { ids.extend(&p.military_plan.made); }
    if again.contains(&Step::Camps) { ids.extend(&p.camps_plan.made); }
    if again.contains(&Step::Caves) { ids.extend(&p.digs.made); }
    ids.retain(|id| has_run(w, *id));
    ids.dedup();
    if let Some(plan) = crate::deleting::plan(app, crate::deleting::Target::Results(ids, but_water)) { crate::deleting::execute(app, &plan); }
    if again.contains(&Step::Bake) { crate::satellite::drop_bakes(app); }
    if again.contains(&Step::Signs) {
        let settings = app.settings.town_signs.clone();
        if let Some(d) = &mut app.doc {
            let gone = dz_core::town_signs::place(&mut d.world, &settings, &Default::default(), None);
            if !gone.is_empty() {
                d.history.push(t("Remove place-name signs"), Change::Objects(gone));
                d.dirty.objects = true;
            }
        }
    }
    if again.contains(&Step::Fields) && !p.farmland.keep {
        let Some(d) = app.doc.as_mut() else { return };
        let before = d.world.shape_layers.clone();
        if let Some(l) = d.world.shape_layers.iter_mut().find(|l| l.name == p.farmland.layer && !l.shapes.is_empty()) {
            l.shapes.clear();
            d.history.push(t("Fields"), Change::Shapes(before));
            app.shape.selection.clear();
            app.shape.vertices.clear();
        }
    }
}

fn finish(app: &mut App, s: Step) {
    change(app, Some(t(s.name())), |p, w| p.done(w, s));
    if let Some(d) = &mut app.doc { d.history.end_group(t(s.name())); }
    if let Some(r) = &mut app.planner.run { r.now = None; }
    // The roads themselves are there now.
    if s == Step::Roads { app.roads.show = false; }
    if s == Step::Railways { app.rails.show = false; }
}

fn make(app: &mut App, s: Step) {
    match s {
        Step::Buildings => {
            let sync_put = if let Some(d) = app.doc.as_mut() {
                let p = plan_of(&d.world);
                let places_id = p.generator(Step::Places);
                places_id.and_then(|places_id| {
                    let needs_sync = d.world.generators.iter().find(|g| g.id == places_id).is_some_and(|g| {
                        if let GeneratorKind::Places(pg) = &g.kind {
                            pg.on().any(|pl| {
                                let Some(town_id) = pl.town else { return true };
                                d.world.generators.iter().find(|x| x.id == town_id).is_none_or(|x| {
                                    x.target != GenTarget::Point(pl.pos)
                                })
                            })
                        } else {
                            false
                        }
                    });
                    if !needs_sync { return None; }
                    let put = dz_core::places::put(&mut d.world, places_id, None);
                    if put.changes.iter().any(|c| matches!(c, Change::Objects(_))) {
                        d.dirty.objects = true;
                    }
                    if !put.changes.is_empty() {
                        d.history.push(t(Step::Buildings.name()), Change::Group(put.changes));
                    }
                    Some((put.height, put.mask))
                })
            } else {
                None
            };
            if let Some((height, mask)) = sync_put {
                if let Some(d) = &app.doc {
                    app.selection.retain(|i| d.world.objects.get(*i).is_some());
                }
                app.selection_rev += 1;
                (app.line.selected_route, app.line.selected_point) = (None, None);
                if let Some(r) = height { app.height_changed(r); }
                if let Some(r) = mask { app.mask_recomposed(r); }
            }
            let towns = world(app).map(|w| plan_of(w).towns(w)).unwrap_or_default();
            if towns.is_empty() {
                app.info(t("There are no settlements to build"));
                app.planner.ended += 1;
            } else if towns.len() > 1 {
                super::town_ui::run_batch(app, towns);
            } else {
                super::town_ui::run(app, towns[0]);
            }
        }
        Step::Airfields => make_airfields(app),
        Step::Castles => make_castles(app),
        Step::Military => make_military(app),
        Step::Camps => make_camps(app),
        Step::Fields => make_fields(app),
        Step::Caves => make_digs(app),
        Step::Signs => app.make_town_signs(None),
        Step::Bake => {
            crate::satellite::ensure_image(app);
            let parts = world(app).map(|w| plan_of(w).bakes.chosen()).unwrap_or_default();
            if parts.is_empty() { app.warn(t("Nothing chosen to paint")); } else { crate::satellite::bake_parts(app, parts); }
        }
        _ if no_roads_for(app, s) => {
            app.info(tf("{0}: there are no such roads on the map", &[&t(s.name())]));
            app.planner.ended += 1;
        }
        _ => if let Some(id) = generator(app, s) { super::run_generator(app, id); },
    }
}

/// Whether a step follows a kind of road that the map does not have, as a map without villages.
fn no_roads_for(app: &App, s: Step) -> bool {
    let Some(w) = world(app) else { return false };
    let id = plan_of(w).generator(s);
    match w.generators.iter().find(|g| Some(g.id) == id).map(|g| &g.kind) {
        Some(GeneratorKind::Wrecks(g)) => dz_core::dressing::road_work(w, 0, &GenTarget::Map, g.follow, g.place).lines.is_empty(),
        Some(GeneratorKind::BendLine(g)) => dz_core::landscape::bend_roads(w, g).is_empty(),
        _ => false,
    }
}

/// The land with its roads, water and buildings, but without what `later` steps made.
fn survey(app: &App, w: &World, later: &std::collections::HashSet<u32>) -> (fields::Survey, RawBuildings) {
    (fields::Survey::of(w, &app.db), buildings_raw_without(w, later))
}

/// Finds hillsides for the caves and adits and lets a generator dig each of them.
fn make_digs(app: &mut App) {
    if !app.settings.tools.work_drive.is_dir() { return app.warn(t("Set the work drive in the settings first")); }
    let Some(w) = world(app) else { return };
    let p = plan_of(w);
    let there: Vec<u64> = p.digs.made.iter().copied().filter(|id| w.generators.iter().any(|g| g.id == *id)).collect();
    if p.digs.keep && !there.is_empty() { return there.into_iter().for_each(|id| app.queue_generator(id)); }
    if let Some(plan) = crate::deleting::plan(app, crate::deleting::Target::Results(there, Vec::new())) { crate::deleting::execute(app, &plan); }
    let Some(w) = world(app) else { return };
    let later: std::collections::HashSet<u32> = w.generators.iter().filter(|g| p.generator(Step::Biomes) == Some(g.id)).flat_map(|g| g.objects.iter().copied()).collect();
    let ((mut land, raw), db, corridors) = (survey(app, w, &later), app.db.clone(), dz_core::power_net::corridors(w).cloned().collect::<Vec<_>>());
    app.spawn(t(Step::Caves.name()), move |job| {
        land.keep_out.buildings = resolve_buildings(&raw, &db);
        (land.keep_out.road_margin, land.keep_out.building_margin) = (12.0, 15.0);
        land.keep_out.areas.extend(corridors);
        let found = digs::sites(&land, &p.digs, job)?;
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = &a.doc else { return };
            let (shapes, generators) = (d.world.shape_layers.clone(), d.world.generators.clone());
            let mut made = Vec::new();
            change(a, Some(t(Step::Caves.name())), |p, w| made = put_digs(w, p, &found, |mine, k| tf(if mine { "Mine adit {0}" } else { "Cave {0}" }, &[&k.to_string()])));
            if let Some(d) = &mut a.doc {
                d.history.push(t(Step::Caves.name()), Change::Group(vec![Change::Shapes(shapes), Change::Generators(generators)]));
                d.history.group_last(2, t(Step::Caves.name()));
            }
            a.shape.selection.clear();
            a.shape.vertices.clear();
            if made.is_empty() { a.warn(t("No hillside here is fit for a cave or an adit")); }
            made.into_iter().for_each(|id| a.queue_generator(id));
        }) as Finish)
    });
}

/// Finds flat land for airfields and queues each generator.
fn make_airfields(app: &mut App) {
    let Some(w) = world(app) else { return };
    let p = plan_of(w);
    let there: Vec<u64> = p.airfield_plan.made.iter().copied().filter(|id| w.generators.iter().any(|g| g.id == *id)).collect();
    if p.airfield_plan.keep && !there.is_empty() { return there.into_iter().for_each(|id| app.queue_generator(id)); }
    if let Some(plan) = crate::deleting::plan(app, crate::deleting::Target::Results(there, Vec::new())) { crate::deleting::execute(app, &plan); }
    let Some(w) = world(app) else { return };
    let later: std::collections::HashSet<u32> = w.generators.iter().filter(|g| p.generator(Step::Biomes) == Some(g.id)).flat_map(|g| g.objects.iter().copied()).collect();
    let ((mut land, raw), db) = (survey(app, w, &later), app.db.clone());
    app.spawn(t(Step::Airfields.name()), move |job| {
        land.keep_out.buildings = resolve_buildings(&raw, &db);
        (land.keep_out.road_margin, land.keep_out.building_margin) = (35.0, 60.0);
        let found = airfields::sites(&land, &p.airfield_plan, job)?;
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = &a.doc else { return };
            let (shapes, generators) = (d.world.shape_layers.clone(), d.world.generators.clone());
            let mut made = Vec::new();
            change(a, Some(t(Step::Airfields.name())), |p, w| {
                made = put_airfields(w, p, &found, |k, n| tf(if k == dz_core::airfield::AirfieldKind::Military { "Military airfield {0}" } else { "Civilian airfield {0}" }, &[&n.to_string()]));
            });
            if let Some(d) = &mut a.doc {
                d.history.push(t(Step::Airfields.name()), Change::Group(vec![Change::Shapes(shapes), Change::Generators(generators)]));
                d.history.group_last(2, t(Step::Airfields.name()));
            }
            if made.is_empty() { a.warn(t("No ground here is flat and clear enough for an airfield")); }
            made.into_iter().for_each(|id| a.queue_generator(id));
        }) as Finish)
    });
}

/// Finds prominent hilltops for castles and ruins and queues each generator.
fn make_castles(app: &mut App) {
    let Some(w) = world(app) else { return };
    let p = plan_of(w);
    let there: Vec<u64> = p.castle_plan.made.iter().copied().filter(|id| w.generators.iter().any(|g| g.id == *id)).collect();
    if p.castle_plan.keep && !there.is_empty() { return there.into_iter().for_each(|id| app.queue_generator(id)); }
    if let Some(plan) = crate::deleting::plan(app, crate::deleting::Target::Results(there, Vec::new())) { crate::deleting::execute(app, &plan); }
    let Some(w) = world(app) else { return };
    let later: std::collections::HashSet<u32> = w.generators.iter().filter(|g| p.generator(Step::Biomes) == Some(g.id)).flat_map(|g| g.objects.iter().copied()).collect();
    let ((mut land, raw), db) = (survey(app, w, &later), app.db.clone());
    land.keep_out.areas.extend(airfields::keep_out_areas(w, &p.airfield_plan));
    app.spawn(t(Step::Castles.name()), move |job| {
        land.keep_out.buildings = resolve_buildings(&raw, &db);
        (land.keep_out.road_margin, land.keep_out.building_margin) = (25.0, 40.0);
        let found = castles::sites(&land, &p.castle_plan, job)?;
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = &a.doc else { return };
            let (shapes, generators) = (d.world.shape_layers.clone(), d.world.generators.clone());
            let mut made = Vec::new();
            change(a, Some(t(Step::Castles.name())), |p, w| {
                made = put_castles(w, p, &found, |sz, n| tf(match sz {
                    dz_core::castle::CastleSize::Citadel => "Citadel {0}",
                    dz_core::castle::CastleSize::Keep => "Castle {0}",
                    dz_core::castle::CastleSize::Ruin => "Castle ruin {0}",
                }, &[&n.to_string()]));
            });
            if let Some(d) = &mut a.doc {
                d.history.push(t(Step::Castles.name()), Change::Group(vec![Change::Shapes(shapes), Change::Generators(generators)]));
                d.history.group_last(2, t(Step::Castles.name()));
            }
            if made.is_empty() { a.warn(t("No hilltop here is high enough for a castle")); }
            made.into_iter().for_each(|id| a.queue_generator(id));
        }) as Finish)
    });
}

/// Finds flat land for military bases, outposts and radar complexes.
fn make_military(app: &mut App) {
    let Some(w) = world(app) else { return };
    let p = plan_of(w);
    let there: Vec<u64> = p.military_plan.made.iter().copied().filter(|id| w.generators.iter().any(|g| g.id == *id)).collect();
    if p.military_plan.keep && !there.is_empty() { return there.into_iter().for_each(|id| app.queue_generator(id)); }
    if let Some(plan) = crate::deleting::plan(app, crate::deleting::Target::Results(there, Vec::new())) { crate::deleting::execute(app, &plan); }
    let Some(w) = world(app) else { return };
    let later: std::collections::HashSet<u32> = w.generators.iter().filter(|g| p.generator(Step::Biomes) == Some(g.id)).flat_map(|g| g.objects.iter().copied()).collect();
    let ((mut land, raw), db) = (survey(app, w, &later), app.db.clone());
    land.keep_out.areas.extend(airfields::keep_out_areas(w, &p.airfield_plan));
    land.keep_out.areas.extend(castles::keep_out_areas(w, &p.castle_plan));
    app.spawn(t(Step::Military.name()), move |job| {
        land.keep_out.buildings = resolve_buildings(&raw, &db);
        (land.keep_out.road_margin, land.keep_out.building_margin) = (25.0, 45.0);
        let found = military::sites(&land, &p.military_plan, job)?;
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = &a.doc else { return };
            let (shapes, generators) = (d.world.shape_layers.clone(), d.world.generators.clone());
            let mut made = Vec::new();
            change(a, Some(t(Step::Military.name())), |p, w| {
                made = put_military(w, p, &found, |sz, n| tf(match sz {
                    dz_core::military::MilitarySize::Outpost => "Military outpost {0}",
                    dz_core::military::MilitarySize::Base => "Military base {0}",
                    dz_core::military::MilitarySize::Complex => "Military complex {0}",
                }, &[&n.to_string()]));
            });
            if let Some(d) = &mut a.doc {
                d.history.push(t(Step::Military.name()), Change::Group(vec![Change::Shapes(shapes), Change::Generators(generators)]));
                d.history.group_last(2, t(Step::Military.name()));
            }
            if made.is_empty() { a.warn(t("No ground here is flat and clear enough for a military base")); }
            made.into_iter().for_each(|id| a.queue_generator(id));
        }) as Finish)
    });
}

/// Finds flat clearings for summer camps.
fn make_camps(app: &mut App) {
    let Some(w) = world(app) else { return };
    let p = plan_of(w);
    let there: Vec<u64> = p.camps_plan.made.iter().copied().filter(|id| w.generators.iter().any(|g| g.id == *id)).collect();
    if p.camps_plan.keep && !there.is_empty() { return there.into_iter().for_each(|id| app.queue_generator(id)); }
    if let Some(plan) = crate::deleting::plan(app, crate::deleting::Target::Results(there, Vec::new())) { crate::deleting::execute(app, &plan); }
    let Some(w) = world(app) else { return };
    let later: std::collections::HashSet<u32> = w.generators.iter().filter(|g| p.generator(Step::Biomes) == Some(g.id)).flat_map(|g| g.objects.iter().copied()).collect();
    let ((mut land, raw), db) = (survey(app, w, &later), app.db.clone());
    land.keep_out.areas.extend(airfields::keep_out_areas(w, &p.airfield_plan));
    land.keep_out.areas.extend(castles::keep_out_areas(w, &p.castle_plan));
    land.keep_out.areas.extend(military::keep_out_areas(w, &p.military_plan));
    app.spawn(t(Step::Camps.name()), move |job| {
        land.keep_out.buildings = resolve_buildings(&raw, &db);
        (land.keep_out.road_margin, land.keep_out.building_margin) = (25.0, 45.0);
        let found = camps::sites(&land, &p.camps_plan, job)?;
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = &a.doc else { return };
            let (shapes, generators) = (d.world.shape_layers.clone(), d.world.generators.clone());
            let mut made = Vec::new();
            change(a, Some(t(Step::Camps.name())), |p, w| {
                made = put_camps(w, p, &found, |n| tf("Summer camp {0}", &[&n.to_string()]));
            });
            if let Some(d) = &mut a.doc {
                d.history.push(t(Step::Camps.name()), Change::Group(vec![Change::Shapes(shapes), Change::Generators(generators)]));
                d.history.group_last(2, t(Step::Camps.name()));
            }
            if made.is_empty() { a.warn(t("No clearing here is fit for a summer camp")); }
            made.into_iter().for_each(|id| a.queue_generator(id));
        }) as Finish)
    });
}

/// Finds land for the fields and lets their generator sow it.
fn make_fields(app: &mut App) {
    let Some(id) = generator(app, Step::Fields) else { return };
    // Fields are painted on an image that is there; the biomes paint the rest of it later.
    if world(app).is_some_and(|w| plan_of(w).biomes.on) { crate::satellite::ensure_image(app); }
    let Some(w) = world(app) else { return };
    let p = plan_of(w);
    if p.farmland.keep && w.shape_layers.iter().any(|l| l.name == p.farmland.layer && !l.shapes.is_empty()) {
        return super::run_generator(app, id);
    }
    // The bales of the fields and the rocks of the biomes make way: they come later.
    let later: std::collections::HashSet<u32> = w.generators.iter().filter(|g| g.id == id || p.generator(Step::Biomes) == Some(g.id)).flat_map(|g| g.objects.iter().copied()).collect();
    let ((mut land, raw), db) = (survey(app, w, &later), app.db.clone());
    land.keep_out.areas.extend(digs::mouths(w, &p.digs));
    land.keep_out.areas.extend(airfields::keep_out_areas(w, &p.airfield_plan));
    land.keep_out.areas.extend(castles::keep_out_areas(w, &p.castle_plan));
    app.spawn(t("Fields"), move |job| {
        land.keep_out.buildings = resolve_buildings(&raw, &db);
        let shapes = fields::outlines(&land, &p.farmland, job)?;
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = &mut a.doc else { return };
            let n = shapes.len();
            let (layers, generators) = (d.world.shape_layers.clone(), d.world.generators.clone());
            let p = plan_of(&d.world);
            put_fields(&mut d.world, &p, shapes);
            d.history.push(t("Fields"), Change::Group(vec![Change::Shapes(layers), Change::Generators(generators)]));
            a.shape.selection.clear();
            a.shape.vertices.clear();
            if n == 0 {
                a.warn(t("There is no land for fields round the settlements"));
            } else {
                a.queue_generator(id);
            }
        }) as Finish)
    });
}

// ---------------------------------------------------------------- the window

enum Act {
    General,
    Choose(Step),
    Switch(Step),
    Make(Vec<Step>),
    Bake(BakePart),
    Stop,
    SelectItem(Option<SelectedItem>),
    TogglePlanned(Step, [f32; 2]),
    ToggleExisting(Step, u64),
    FlyTo([f32; 2], f32),
    RunOne(u64),
    ResetOverride(Step, [f32; 2], Option<u64>),
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.planner.open || app.doc.is_none() { return; }
    let mut open = true;
    let title = crate::icons::with(crate::icons::MAP_TRIFOLD, &t("Planner"));
    crate::theme::PopupWindow::new(egui::Id::new("planner"), &title).default_size([800.0, 720.0]).min_size([560.0, 360.0]).vscroll(false).show(ctx, &mut open, |ui| content(app, ui));
    app.planner.open = open;
}

fn content(app: &mut App, ui: &mut egui::Ui) {
    let Some((plan, states)) = look(app) else { return };
    let mut act = None;
    let left = 270.0f32.min(ui.available_width() * 0.45);
    let height = ui.available_height();
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(left, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(left);
            egui::ScrollArea::vertical().id_salt("planner_steps").auto_shrink([false, false]).show(ui, |ui| steps(app, ui, &plan, &states, &mut act));
        });
        ui.separator();
        let right = (ui.available_width() - 6.0).max(200.0);
        ui.allocate_ui_with_layout(egui::vec2(right, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(right);
            egui::ScrollArea::vertical().id_salt("planner_settings").auto_shrink([false, false]).show(ui, |ui| {
                match app.planner.chosen {
                    None => general_settings(app, ui, &plan),
                    Some(s) => settings(app, ui, s, &plan, &mut act),
                }
            });
        });
    });
    match act {
        Some(Act::General) => {
            app.planner.chosen = None;
            app.planner.selected_item = None;
            (app.biomes.show, app.biomes.show_water, app.roads.show, app.rails.show) = (false, false, false, false);
        }
        Some(Act::Choose(s)) => choose(app, s),
        Some(Act::Switch(s)) => change(app, Some(t("Planner")), |p, _| { let on = &mut p.step_mut(s).on; *on = !*on; }),
        Some(Act::Make(steps)) => start(app, steps),
        Some(Act::Bake(p)) => { crate::satellite::ensure_image(app); crate::satellite::bake_parts(app, vec![p]); }
        Some(Act::Stop) => app.cancel_task(),
        Some(Act::SelectItem(sel)) => {
            if let Some(SelectedItem::Existing(id)) = sel {
                app.selected_generator = Some(id);
            }
            app.planner.selected_item = sel;
        }
        Some(Act::TogglePlanned(s, orig)) => {
            change(app, Some(t("Planner")), |p, _| {
                if let Some(edits) = edits_of_mut(p, s) {
                    set_edit(edits, orig, |e| e.off = !e.off);
                }
            });
            app.planner.preview_key = None;
        }
        Some(Act::ToggleExisting(s, id)) => {
            change(app, Some(t("Planner")), |p, w| {
                let Some(pos) = w.generators.iter().find(|g| g.id == id).and_then(|g| generator_pos(w, g)) else { return };
                if let Some(edits) = edits_of_mut(p, s) {
                    let orig = edits
                        .iter()
                        .find(|e| {
                            let cur = e.moved.unwrap_or(e.orig);
                            (cur[0] - pos[0]).hypot(cur[1] - pos[1]) <= 80.0
                        })
                        .or_else(|| edits.iter().find(|e| (e.orig[0] - pos[0]).hypot(e.orig[1] - pos[1]) <= 80.0))
                        .map(|e| e.orig)
                        .unwrap_or(pos);
                    set_edit(edits, orig, |e| e.off = !e.off);
                }
            });
            app.planner.preview_key = None;
        }
        Some(Act::FlyTo(pos, radius)) => crate::goto::fly_to(app, dz_core::goto::Spot { x: pos[0], z: pos[1], radius }),
        Some(Act::RunOne(id)) => super::run_generator(app, id),
        Some(Act::ResetOverride(s, orig, maybe_id)) => {
            change(app, Some(t("Planner")), |p, w| {
                match s {
                    Step::Airfields => {
                        clear_override(&mut p.airfield_plan.overrides, orig);
                        if let Some(id) = maybe_id {
                            if let Some(g) = w.generators.iter_mut().find(|g| g.id == id) {
                                if let GeneratorKind::Airfield(af) = &mut g.kind {
                                    let mut fresh = dz_core::airfield::AirfieldGen::preset(af.kind, p.airfield_plan.style, af.size);
                                    fresh.heading = af.heading;
                                    fresh.seed = af.seed;
                                    **af = fresh;
                                }
                            }
                        }
                    }
                    Step::Castles => {
                        clear_override(&mut p.castle_plan.overrides, orig);
                        if let Some(id) = maybe_id {
                            if let Some(g) = w.generators.iter_mut().find(|g| g.id == id) {
                                if let GeneratorKind::Castle(cs) = &mut g.kind {
                                    let mut fresh = dz_core::castle::CastleGen::preset(p.castle_plan.style, cs.size);
                                    fresh.heading = cs.heading;
                                    fresh.seed = cs.seed;
                                    **cs = fresh;
                                }
                            }
                        }
                    }
                    Step::Military => {
                        clear_override(&mut p.military_plan.overrides, orig);
                        if let Some(id) = maybe_id {
                            if let Some(g) = w.generators.iter_mut().find(|g| g.id == id) {
                                if let GeneratorKind::Military(mil) = &mut g.kind {
                                    let mut fresh = dz_core::military::MilitaryGen::preset(p.military_plan.style, mil.size, mil.purpose);
                                    fresh.seed = mil.seed;
                                    **mil = fresh;
                                }
                            }
                        }
                    }
                    Step::Camps => {
                        clear_override(&mut p.camps_plan.overrides, orig);
                        if let Some(id) = maybe_id {
                            if let Some(g) = w.generators.iter_mut().find(|g| g.id == id) {
                                if let GeneratorKind::SummerCamp(cp) = &mut g.kind {
                                    let mut fresh = dz_core::camp::CampGen::preset(p.camps_plan.style);
                                    fresh.seed = cp.seed;
                                    **cp = fresh;
                                }
                            }
                        }
                    }
                    Step::Caves => {
                        clear_override(&mut p.digs.overrides, orig);
                        if let Some(id) = maybe_id {
                            if let Some(g) = w.generators.iter_mut().find(|g| g.id == id) {
                                if let GeneratorKind::Underground(ug) = &mut g.kind {
                                    let base = if ug.style == dz_core::underground::UndergroundStyle::Mine {
                                        dz_core::underground::UndergroundGen::mine()
                                    } else {
                                        dz_core::underground::UndergroundGen::cave()
                                    };
                                    *ug = dz_core::underground::UndergroundGen { seed: ug.seed, ..base };
                                }
                            }
                        }
                    }
                    Step::Buildings => {
                        if let Some(places_id) = p.generator(Step::Places) {
                            if let Some(GeneratorKind::Places(pg)) = w.generators.iter_mut().find(|g| g.id == places_id).map(|g| &mut g.kind) {
                                if let Some(pl) = pg.places.iter_mut().find(|pl| Some(pl.id) == maybe_id) {
                                    pl.settings = None;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            });
            app.planner.preview_key = None;
        }
        None => {}
    }
}

/// The list of steps and the buttons for all of them.
fn steps(app: &App, ui: &mut egui::Ui, plan: &Planner, states: &[State], act: &mut Option<Act>) {
    let scope_badge = match &plan.general.target {
        GenTarget::Map => String::new(),
        GenTarget::Layer(l) => l.clone(),
        GenTarget::Shape { layer, index } => format!("{layer} #{}", index + 1),
        _ => String::new(),
    };
    if crate::theme::list_row(
        ui,
        app.planner.chosen.is_none(),
        crate::icons::SLIDERS_HORIZONTAL,
        crate::theme::pal().accent,
        t("General"),
        &scope_badge,
    )
    .clicked()
    {
        *act = Some(Act::General);
    }
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
    let running = app.planner.run.as_ref();
    let mut part = None;
    for (k, s) in Step::ALL.into_iter().enumerate() {
        let state = states[k];
        if part.replace(s.part()) != Some(s.part()) {
            if k > 0 { ui.add_space(6.0); }
            ui.label(egui::RichText::new(t(s.part().name())).small().strong().color(crate::theme::pal().text_dim));
        }
        ui.horizontal(|ui| {
            let mut on = state != State::Off;
            let hint = if allowed(app, s) { t("Whether this step is made") } else { t("A map of the game keeps its ground, so this step is not made") };
            if ui.add_enabled(running.is_none() && allowed(app, s), egui::Checkbox::without_text(&mut on)).on_hover_text(&hint).on_disabled_hover_text(&hint).changed() { *act = Some(Act::Switch(s)); }
            let now = running.is_some_and(|r| r.now.is_some_and(|n| n.0 == s));
            let waits = running.is_some_and(|r| r.left.contains(&s));
            let (mark, tip, tint) = if now { (crate::icons::PLAY, "Being made", crate::theme::pal().accent) } else if waits { (crate::icons::CLOCK, "Waits for its turn", crate::theme::pal().text_dim) } else { state_name(state) };
            ui.label(egui::RichText::new(mark).color(tint)).on_hover_text(t(tip));
            let text = egui::RichText::new(t(s.name()));
            let (text, color) = if on { (text, crate::theme::pal().kind_generator) } else { (text.color(crate::theme::pal().text_dim), crate::theme::pal().text_dim) };
            if crate::theme::list_row(ui, app.planner.chosen == Some(s), icon(s), color, text, "").clicked() { *act = Some(Act::Choose(s)); }
        });
    }
    ui.add_space(8.0);
    if running.is_some() {
        if let Some(task) = &app.task {
            ui.add(egui::ProgressBar::new(task.job.progress()).text(task.job.current_stage()));
        }
        if ui.add_sized([ui.available_width(), 28.0], egui::Button::new(crate::icons::with(crate::icons::X, &t("Cancel")))).on_hover_text(t("Stops this step and those after it. The steps already made stay.")).clicked() { *act = Some(Act::Stop); }
        return;
    }
    let left = dz_core::planner::left(states);
    let all: Vec<Step> = (0..states.len()).filter(|k| states[*k] != State::Off).map(|k| Step::ALL[k]).collect();
    let free = app.task.is_none();
    let main = egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::PLAY, &t(if left.len() == all.len() { "Generate all" } else { "Generate the rest" }))).color(crate::theme::pal().on_accent)).fill(crate::theme::pal().accent).min_size(egui::vec2(ui.available_width(), 28.0));
    let tip = if left.is_empty() { t("Every step is made and up to date") } else { left.iter().map(|s| t(s.name())).collect::<Vec<_>>().join("\n") };
    if ui.add_enabled(free && !left.is_empty(), main).on_hover_text(&tip).on_disabled_hover_text(if free { tip.clone() } else { t("Another task is still running") }).clicked() { *act = Some(Act::Make(left.clone())); }
    if left.len() < all.len() && ui.add_enabled(free, egui::Button::new(crate::icons::with(crate::icons::ARROWS_CLOCKWISE, &t("Generate all again"))).min_size(egui::vec2(ui.available_width(), 24.0))).clicked() { *act = Some(Act::Make(all)); }
}

fn general_settings(app: &mut App, ui: &mut egui::Ui, plan: &Planner) {
    ui.strong(crate::icons::with(crate::icons::SLIDERS_HORIZONTAL, &t("General")));
    ui.add(egui::Label::new(egui::RichText::new(t("Makes a whole map step by step with the generators of the editor. Choose whether the planner works on the whole map or only inside a shape.")).color(crate::theme::pal().text_dim)).wrap());
    ui.add_space(4.0);
    ui.separator();

    let mut cfg = plan.general.clone();
    let (shape_layers, selected_shape, has_polys) = match app.doc.as_ref() {
        Some(d) => {
            let layers: Vec<String> = d.world.shape_layers.iter().map(|l| l.name.clone()).collect();
            let sel = app
                .shape
                .selection
                .iter()
                .next()
                .copied()
                .and_then(|(l, s)| Some((d.world.shape_layers.get(l)?.name.clone(), s)));
            let polys = matches!(cfg.target, GenTarget::Map) || !dz_core::planner::target_polygons(&d.world, &cfg.target).is_empty();
            (layers, sel, polys)
        }
        None => (Vec::new(), None, true),
    };
    let shown = match &cfg.target {
        GenTarget::Map => t("Whole map"),
        GenTarget::Layer(l) => l.clone(),
        GenTarget::Shape { layer, index } => format!("{layer} #{}", index + 1),
        _ => t("Whole map"),
    };
    row(ui, &t("Works on"), |ui| {
        egui::ComboBox::from_id_salt("planner_target")
            .selected_text(shown)
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut cfg.target, GenTarget::Map, t("Whole map"));
                for l in &shape_layers {
                    ui.selectable_value(&mut cfg.target, GenTarget::Layer(l.clone()), l);
                }
            });
    });
    if ui
        .add_enabled(
            selected_shape.is_some(),
            egui::Button::new(t("Use selected shape")).min_size(egui::vec2(0.0, 24.0)),
        )
        .clicked()
    {
        if let Some((layer, index)) = selected_shape {
            cfg.target = GenTarget::Shape { layer, index };
        }
    }
    if !matches!(cfg.target, GenTarget::Map) {
        if !has_polys {
            ui.colored_label(
                crate::theme::pal().warn,
                t("The chosen target has no polygons yet. Draw a polygon on that layer or select a polygon shape."),
            );
        }
        ui.add_space(4.0);
        crate::theme::check_row(
            ui,
            &mut cfg.connect_outside,
            &t("Connect roads and railways to existing ones outside the shape"),
        )
        .on_hover_text(t("When enabled, roads and railways built inside the shape can connect to nearby existing roads and tracks outside its border."));
    }
    if cfg != plan.general {
        change(app, Some(t("Planner")), |p, w| {
            p.general = cfg;
            p.sync_targets(w);
        });
        app.planner.preview_key = None;
        app.roads.forget_layout();
        app.rails.forget_layout();
    }
    ui.add_space(8.0);
    ui.weak(t("What every step made is a generator in the project and can be changed there as always."));
}

fn settings(app: &mut App, ui: &mut egui::Ui, s: Step, plan: &Planner, act: &mut Option<Act>) {
    ui.strong(crate::icons::with(icon(s), &t(s.name())));
    ui.add(egui::Label::new(egui::RichText::new(t(about_step(s))).color(crate::theme::pal().text_dim)).wrap());
    ui.add_space(4.0);
    let ready = plan.step(s).on && app.task.is_none() && !at_work(app) && allowed(app, s);
    if ui.add_enabled(ready, egui::Button::new(crate::icons::with(crate::icons::PLAY, &t("Generate this step")))).on_hover_text(t("Replaces what this step made before. The steps after it are then out of date.")).clicked() { *act = Some(Act::Make(vec![s])); }
    ui.separator();
    match s {
        Step::Buildings => {
            if world(app).is_none_or(|_| plan.generator(Step::Places).is_none()) {
                ui.weak(t("Make the settlements first."));
                return;
            }
            multi_site_lists_and_editor(app, ui, s, plan, act);
        }
        Step::Airfields => {
            airfield_plan_settings(app, ui, plan);
            multi_site_lists_and_editor(app, ui, s, plan, act);
        }
        Step::Castles => {
            castle_plan_settings(app, ui, plan);
            multi_site_lists_and_editor(app, ui, s, plan, act);
        }
        Step::Military => {
            military_plan_settings(app, ui, plan);
            multi_site_lists_and_editor(app, ui, s, plan, act);
        }
        Step::Camps => {
            camps_plan_settings(app, ui, plan);
            multi_site_lists_and_editor(app, ui, s, plan, act);
        }
        Step::Caves => {
            dig_settings(app, ui, plan);
            multi_site_lists_and_editor(app, ui, s, plan, act);
        }
        Step::Signs => crate::panels::town_sign_settings(app, ui),
        Step::Bake => {
            let mut b = plan.bakes.clone();
            for part in BakePart::ALL {
                ui.horizontal(|ui| {
                    crate::theme::check(ui, b.on(part), t(part.name()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let free = app.task.is_none() && !at_work(app) && allowed(app, s);
                        if ui.add_enabled(free, egui::Button::new(crate::icons::with(crate::icons::PLAY, &t("Bake"))).small()).on_hover_text(t("Bakes this part alone, now. It replaces the layer it had.")).clicked() { *act = Some(Act::Bake(part)); }
                        let there = plan.bakes.layer(part).is_some_and(|id| world(app).is_some_and(|w| w.sat.position(id).is_some()));
                        if there { ui.label(egui::RichText::new(crate::icons::CHECK_CIRCLE).color(crate::theme::pal().accent)).on_hover_text(t("Baked. Its layer is in the list of the Satellite tool.")); }
                    });
                });
            }
            ui.add_space(4.0);
            ui.weak(t("The biomes already paint the ground of forests, rivers and lakes, so trees and water are off to begin with."));
            if b != plan.bakes { change(app, None, |p, _| p.bakes = b); }
        }
        _ => {
            if s == Step::Fields { farmland(app, ui, plan); }
            let Some(id) = plan.generator(s) else { return };
            super::step_details(app, ui, id, s);
        }
    }
}

/// Whether a generator belongs to the "On the map" list for step `s`.
fn is_step_generator(g: &GeneratorInstance, s: Step) -> bool {
    match s {
        Step::Buildings => matches!(g.kind, GeneratorKind::Town(_)),
        Step::Airfields => matches!(g.kind, GeneratorKind::Airfield(_)),
        Step::Castles => matches!(g.kind, GeneratorKind::Castle(_)),
        Step::Military => matches!(g.kind, GeneratorKind::Military(_)),
        Step::Camps => matches!(g.kind, GeneratorKind::SummerCamp(_)),
        Step::Caves => matches!(g.kind, GeneratorKind::Underground(_)),
        _ => false,
    }
}

fn made_list(plan: &Planner, s: Step) -> &[u64] {
    match s {
        Step::Airfields => &plan.airfield_plan.made,
        Step::Castles => &plan.castle_plan.made,
        Step::Military => &plan.military_plan.made,
        Step::Camps => &plan.camps_plan.made,
        Step::Caves => &plan.digs.made,
        _ => &[],
    }
}

fn edits_of(plan: &Planner, s: Step) -> &[SiteEdit] {
    match s {
        Step::Airfields => &plan.airfield_plan.edits,
        Step::Castles => &plan.castle_plan.edits,
        Step::Military => &plan.military_plan.edits,
        Step::Camps => &plan.camps_plan.edits,
        Step::Caves => &plan.digs.edits,
        _ => &[],
    }
}

fn has_override(plan: &Planner, s: Step, orig: [f32; 2]) -> bool {
    match s {
        Step::Airfields => find_override(&plan.airfield_plan.overrides, orig).is_some(),
        Step::Castles => find_override(&plan.castle_plan.overrides, orig).is_some(),
        Step::Military => find_override(&plan.military_plan.overrides, orig).is_some(),
        Step::Camps => find_override(&plan.camps_plan.overrides, orig).is_some(),
        Step::Caves => find_override(&plan.digs.overrides, orig).is_some(),
        _ => false,
    }
}

fn orig_for_existing(plan: &Planner, s: Step, pos: [f32; 2]) -> [f32; 2] {
    let edits = edits_of(plan, s);
    edits
        .iter()
        .find(|e| {
            let cur = e.moved.unwrap_or(e.orig);
            (cur[0] - pos[0]).hypot(cur[1] - pos[1]) <= 80.0
        })
        .or_else(|| edits.iter().find(|e| (e.orig[0] - pos[0]).hypot(e.orig[1] - pos[1]) <= 80.0))
        .map(|e| e.orig)
        .unwrap_or(pos)
}

fn is_existing_off(plan: &Planner, s: Step, pos: [f32; 2]) -> bool {
    let edits = edits_of(plan, s);
    edits
        .iter()
        .find(|e| {
            let cur = e.moved.unwrap_or(e.orig);
            (cur[0] - pos[0]).hypot(cur[1] - pos[1]) <= 80.0
        })
        .or_else(|| edits.iter().find(|e| (e.orig[0] - pos[0]).hypot(e.orig[1] - pos[1]) <= 80.0))
        .is_some_and(|e| e.off)
}

fn generator_pos(w: &World, g: &GeneratorInstance) -> Option<[f32; 2]> {
    match &g.target {
        GenTarget::Point(p) => Some(*p),
        GenTarget::Shape { layer, index } => w
            .shape_layers
            .iter()
            .find(|l| l.name == *layer)
            .and_then(|l| l.shapes.get(*index))
            .and_then(|sh| sh.points.first().copied()),
        _ => None,
    }
}

fn fly_radius_of(s: Step) -> f32 {
    match s {
        Step::Airfields => 450.0,
        Step::Buildings => 280.0,
        Step::Military => 220.0,
        Step::Castles | Step::Camps => 180.0,
        _ => 150.0,
    }
}

fn item_salt(s: Step, orig: [f32; 2]) -> u64 {
    ((s as u64) << 56) ^ ((orig[0].to_bits() as u64) << 28) ^ (orig[1].to_bits() as u64)
}

/// Renders separate "On the map" and "Planned" lists plus an inline full generator editor
/// for whichever item is selected.
fn multi_site_lists_and_editor(app: &mut App, ui: &mut egui::Ui, s: Step, plan: &Planner, act: &mut Option<Act>) {
    let pal = crate::theme::pal();
    let made = made_list(plan, s);
    let town_ids = if s == Step::Buildings { world(app).map(|w| plan.towns(w)).unwrap_or_default() } else { Vec::new() };
    let existing_rows: Vec<(u64, String, String, Option<[f32; 2]>, bool, bool, bool)> = world(app)
        .map(|w| {
            w.generators
                .iter()
                .filter(|g| is_step_generator(g, s))
                .map(|g| {
                    let pos = generator_pos(w, g);
                    let in_made = if s == Step::Buildings { town_ids.contains(&g.id) } else { made.contains(&g.id) };
                    let off = in_made && s != Step::Buildings && pos.is_some_and(|p| is_existing_off(plan, s, p));
                    let custom = in_made && s != Step::Buildings && pos.is_some_and(|p| has_override(plan, s, orig_for_existing(plan, s, p)));
                    let meta = if !g.objects.is_empty() {
                        g.objects.len().to_string()
                    } else if custom {
                        t("Custom")
                    } else if !in_made {
                        t("Manual")
                    } else {
                        String::new()
                    };
                    (g.id, g.name.clone(), meta, pos, in_made, off, custom)
                })
                .collect()
        })
        .unwrap_or_default();

    let existing_made_positions: Vec<[f32; 2]> = existing_rows
        .iter()
        .filter(|r| r.4)
        .filter_map(|r| r.3)
        .collect();

    // Planned items for this step.
    #[derive(Clone)]
    struct PlannedRow {
        label: String,
        meta: String,
        pos: [f32; 2],
        orig: [f32; 2],
        off: bool,
        place_id: Option<u64>,
    }
    let mut planned_rows: Vec<PlannedRow> = Vec::new();
    let mut waiting = false;
    if s == Step::Buildings {
        if let Some(w) = world(app) {
            if let Some(GeneratorKind::Places(pg)) = plan.generator(Step::Places).and_then(|id| w.generators.iter().find(|g| g.id == id)).map(|g| &g.kind) {
                for pl in &pg.places {
                    if pl.town.is_some() && w.generators.iter().any(|g| Some(g.id) == pl.town) {
                        continue;
                    }
                    let custom = pl.settings.is_some();
                    planned_rows.push(PlannedRow {
                        label: pl.name.clone(),
                        meta: if custom { t("Custom") } else { t(pl.size.name()) },
                        pos: pl.pos,
                        orig: pl.pos,
                        off: pl.off,
                        place_id: Some(pl.id),
                    });
                }
            }
        }
    } else {
        waiting = app.planner.preview_waiting.as_ref().is_some_and(|w| w.0 == s);
        if let Some(SitePreview::Sites(ps, items)) = &app.planner.preview {
            if *ps == s {
                for it in items {
                    let already_on_map = !it.off
                        && existing_made_positions.iter().any(|ep| {
                            (ep[0] - it.pos[0]).hypot(ep[1] - it.pos[1]) <= 80.0
                                || (ep[0] - it.orig[0]).hypot(ep[1] - it.orig[1]) <= 80.0
                        });
                    if already_on_map {
                        continue;
                    }
                    let custom = has_override(plan, s, it.orig);
                    planned_rows.push(PlannedRow {
                        label: it.label.clone(),
                        meta: if custom { t("Custom") } else { it.subtitle.clone() },
                        pos: it.pos,
                        orig: it.orig,
                        off: it.off,
                        place_id: None,
                    });
                }
            }
        }
    }

    ui.add_space(4.0);
    // 1. On the map
    let existing_badge = existing_rows.len().to_string();
    crate::theme::section_badge(ui, &t("On the map"), !existing_rows.is_empty(), Some((&existing_badge, pal.accent)), |ui| {
        if existing_rows.is_empty() {
            ui.weak(t("None on the map yet."));
        } else {
            let can_run = app.task.is_none() && !at_work(app);
            for (id, name, meta, pos, in_made, off, _custom) in &existing_rows {
                let selected = app.planner.selected_item == Some(SelectedItem::Existing(*id));
                ui.push_id(("on_map", *id), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if *in_made && s != Step::Buildings {
                            let eye = if *off { crate::icons::EYE_SLASH } else { crate::icons::EYE };
                            let tip = if *off { t("Left out. Click to bring it back.") } else { t("Click to leave it out.") };
                            if ui.small_button(eye).on_hover_text(tip).clicked() {
                                *act = Some(Act::ToggleExisting(s, *id));
                            }
                        }
                        let tint = if *off { pal.text_dim } else { pal.kind_generator };
                        let text = if *off { egui::RichText::new(name).color(pal.text_dim) } else { egui::RichText::new(name) };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_enabled(can_run, egui::Button::new(crate::icons::PLAY).small()).on_hover_text(t("Generate this item")).clicked() {
                                *act = Some(Act::RunOne(*id));
                            }
                            if let Some(p) = *pos {
                                if ui.small_button(crate::icons::CROSSHAIR).on_hover_text(t("Show on the map")).clicked() {
                                    *act = Some(Act::FlyTo(p, fly_radius_of(s)));
                                }
                            }
                            if crate::theme::list_row(ui, selected, icon(s), tint, text, meta).on_hover_text(t("Click an item to edit its full generator settings.")).clicked() {
                                *act = Some(Act::SelectItem(if selected { None } else { Some(SelectedItem::Existing(*id)) }));
                            }
                        });
                    });
                });
            }
        }
    });

    // 2. Planned
    let planned_badge = planned_rows.len().to_string();
    crate::theme::section_badge(ui, &t("Planned"), !planned_rows.is_empty() || waiting, Some((&planned_badge, pal.text_dim)), |ui| {
        if waiting && planned_rows.is_empty() {
            ui.weak(t("Finding sites..."));
        } else if planned_rows.is_empty() {
            ui.weak(t("No additional planned items."));
        } else {
            for row in &planned_rows {
                let sel_key = if let Some(pid) = row.place_id {
                    SelectedItem::PlannedPlace(pid)
                } else {
                    SelectedItem::Planned(s, row.orig)
                };
                let selected = app.planner.selected_item == Some(sel_key.clone());
                let salt = row.place_id.unwrap_or_else(|| item_salt(s, row.orig));
                ui.push_id(("planned", salt), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if row.place_id.is_none() {
                            let eye = if row.off { crate::icons::EYE_SLASH } else { crate::icons::EYE };
                            let tip = if row.off { t("Left out. Click to bring it back.") } else { t("Click to leave it out.") };
                            if ui.small_button(eye).on_hover_text(tip).clicked() {
                                *act = Some(Act::TogglePlanned(s, row.orig));
                            }
                        }
                        let tint = if row.off { pal.text_dim } else { pal.accent };
                        let text = if row.off { egui::RichText::new(&row.label).color(pal.text_dim) } else { egui::RichText::new(&row.label) };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(crate::icons::CROSSHAIR).on_hover_text(t("Show on the map")).clicked() {
                                *act = Some(Act::FlyTo(row.pos, fly_radius_of(s)));
                            }
                            if crate::theme::list_row(ui, selected, icon(s), tint, text, &row.meta).on_hover_text(t("Click an item to edit its full generator settings.")).clicked() {
                                *act = Some(Act::SelectItem(if selected { None } else { Some(sel_key) }));
                            }
                        });
                    });
                });
            }
        }
    });

    // 3. Inline full generator settings editor for the selected item
    let Some(sel) = app.planner.selected_item.clone() else { return };
    let matches_step = match &sel {
        SelectedItem::Existing(id) => world(app).and_then(|w| w.generators.iter().find(|g| g.id == *id)).is_some_and(|g| is_step_generator(g, s)),
        SelectedItem::Planned(ps, _) => *ps == s,
        SelectedItem::PlannedPlace(_) => s == Step::Buildings,
    };
    if !matches_step {
        return;
    }

    ui.add_space(6.0);
    egui::Frame::NONE
        .fill(pal.plate)
        .corner_radius(egui::CornerRadius::same(crate::theme::round().card as u8))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| match sel {
            SelectedItem::Existing(id) => {
                let Some((name, mut kind, pos, in_made)) = world(app).and_then(|w| {
                    let g = w.generators.iter().find(|g| g.id == id)?;
                    let pos = generator_pos(w, g);
                    let in_made = if s == Step::Buildings { town_ids.contains(&g.id) } else { made.contains(&g.id) };
                    Some((g.name.clone(), g.kind.clone(), pos, in_made))
                }) else { return };
                let orig = pos.map(|p| orig_for_existing(plan, s, p)).unwrap_or([0.0; 2]);
                let custom = in_made && s != Step::Buildings && pos.is_some() && has_override(plan, s, orig);
                ui.horizontal(|ui| {
                    ui.strong(crate::icons::with(icon(s), &name));
                    ui.weak(format!("· {}", t("On the map")));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(crate::icons::X).on_hover_text(t("Close")).clicked() {
                            *act = Some(Act::SelectItem(None));
                        }
                        if custom && ui.small_button(crate::icons::ARROW_COUNTER_CLOCKWISE).on_hover_text(t("Reset custom settings")).clicked() {
                            *act = Some(Act::ResetOverride(s, orig, Some(id)));
                        }
                    });
                });
                ui.separator();
                let changed = ui.push_id(("edit_existing", id), |ui| super::edit_kind_inline(app, ui, &mut kind, Some(id))).inner;
                if changed {
                    if let Some(d) = &mut app.doc {
                        if let Some(g) = d.world.generators.iter_mut().find(|g| g.id == id) {
                            g.kind = kind;
                        }
                        dz_core::planner::sync_edited_generator(&mut d.world, id);
                        d.history.revision += 1;
                    }
                    app.planner.preview_key = None;
                }
            }
            SelectedItem::Planned(ps, orig) => {
                let Some((label, default_kind)) = (match &app.planner.preview {
                    Some(SitePreview::Sites(pps, items)) if *pps == ps => items
                        .iter()
                        .find(|it| (it.orig[0] - orig[0]).hypot(it.orig[1] - orig[1]) <= 80.0)
                        .map(|it| (it.label.clone(), it.default_kind.clone())),
                    _ => None,
                }) else { return };
                let mut kind = match ps {
                    Step::Airfields => find_override(&plan.airfield_plan.overrides, orig)
                        .map(|o| GeneratorKind::Airfield(Box::new(o.settings.clone())))
                        .unwrap_or(default_kind),
                    Step::Castles => find_override(&plan.castle_plan.overrides, orig)
                        .map(|o| GeneratorKind::Castle(Box::new(o.settings.clone())))
                        .unwrap_or(default_kind),
                    Step::Military => find_override(&plan.military_plan.overrides, orig)
                        .map(|o| GeneratorKind::Military(Box::new(o.settings.clone())))
                        .unwrap_or(default_kind),
                    Step::Camps => find_override(&plan.camps_plan.overrides, orig)
                        .map(|o| GeneratorKind::SummerCamp(Box::new(o.settings.clone())))
                        .unwrap_or(default_kind),
                    Step::Caves => find_override(&plan.digs.overrides, orig)
                        .map(|o| GeneratorKind::Underground(o.settings.clone()))
                        .unwrap_or(default_kind),
                    _ => default_kind,
                };
                let custom = has_override(plan, ps, orig);
                ui.horizontal(|ui| {
                    ui.strong(crate::icons::with(icon(ps), &label));
                    ui.weak(format!("· {}", t("Planned")));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(crate::icons::X).on_hover_text(t("Close")).clicked() {
                            *act = Some(Act::SelectItem(None));
                        }
                        if custom && ui.small_button(crate::icons::ARROW_COUNTER_CLOCKWISE).on_hover_text(t("Reset custom settings")).clicked() {
                            *act = Some(Act::ResetOverride(ps, orig, None));
                        }
                    });
                });
                ui.separator();
                let salt = item_salt(ps, orig);
                let changed = ui.push_id(("edit_planned", salt), |ui| super::edit_kind_inline(app, ui, &mut kind, None)).inner;
                if changed {
                    change(app, None, |p, _| match (ps, kind) {
                        (Step::Airfields, GeneratorKind::Airfield(af)) => set_override(&mut p.airfield_plan.overrides, orig, None, *af),
                        (Step::Castles, GeneratorKind::Castle(cs)) => set_override(&mut p.castle_plan.overrides, orig, None, *cs),
                        (Step::Military, GeneratorKind::Military(mil)) => set_override(&mut p.military_plan.overrides, orig, None, *mil),
                        (Step::Camps, GeneratorKind::SummerCamp(cp)) => set_override(&mut p.camps_plan.overrides, orig, None, *cp),
                        (Step::Caves, GeneratorKind::Underground(ug)) => set_override(&mut p.digs.overrides, orig, None, ug),
                        _ => {}
                    });
                    app.planner.preview_key = None;
                }
            }
            SelectedItem::PlannedPlace(place_id) => {
                let Some(places_id) = plan.generator(Step::Places) else { return };
                let Some((label, mut town, custom)) = world(app).and_then(|w| {
                    let GeneratorKind::Places(pg) = &w.generators.iter().find(|g| g.id == places_id)?.kind else { return None };
                    let pl = pg.places.iter().find(|pl| pl.id == place_id)?;
                    let custom = pl.settings.is_some();
                    let town = pl.settings.clone().map(|b| *b).unwrap_or_else(|| dz_core::town::TownGen::preset(pg.region, pl.size));
                    Some((pl.name.clone(), town, custom))
                }) else { return };
                ui.horizontal(|ui| {
                    ui.strong(crate::icons::with(icon(Step::Buildings), &label));
                    ui.weak(format!("· {}", t("Planned")));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(crate::icons::X).on_hover_text(t("Close")).clicked() {
                            *act = Some(Act::SelectItem(None));
                        }
                        if custom && ui.small_button(crate::icons::ARROW_COUNTER_CLOCKWISE).on_hover_text(t("Reset custom settings")).clicked() {
                            *act = Some(Act::ResetOverride(Step::Buildings, [0.0; 2], Some(place_id)));
                        }
                    });
                });
                ui.separator();
                let mut kind = GeneratorKind::Town(Box::new(town));
                let changed = ui.push_id(("edit_planned_place", place_id), |ui| super::edit_kind_inline(app, ui, &mut kind, None)).inner;
                if changed {
                    if let GeneratorKind::Town(t) = kind {
                        town = *t;
                        if let Some(d) = &mut app.doc {
                            if let Some(GeneratorKind::Places(pg)) = d.world.generators.iter_mut().find(|g| g.id == places_id).map(|g| &mut g.kind) {
                                if let Some(pl) = pg.places.iter_mut().find(|pl| pl.id == place_id) {
                                    pl.size = town.size;
                                    pl.kept = true;
                                    pl.settings = Some(Box::new(town));
                                }
                            }
                            d.history.revision += 1;
                        }
                    }
                }
            }
        });
}

/// Where the fields go; how they look is up to their generator.
fn farmland(app: &mut App, ui: &mut egui::Ui, plan: &Planner) {
    let mut f = plan.farmland.clone();
    group(ui, "farmland", t("Where they lie"), true, |ui| {
        number(ui, t("Reach from places m"), &mut f.reach, 50.0..=2000.0);
        share(ui, t("Share of the good land"), &mut f.amount);
        number(ui, t("Max slope"), &mut f.max_slope, 1.0..=30.0);
        number(ui, t("Distance from roads m"), &mut f.road_gap, 0.0..=60.0);
        number(ui, t("Distance from buildings m"), &mut f.building_gap, 0.0..=100.0);
        row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut f.seed)); });
        crate::theme::check(ui, &mut f.keep, t("Keep the outlines there are")).on_hover_text(t("The fields are shapes of a layer of their own. After you changed them by hand, switch this on, so that they are sown again as they are."));
    });
    if f != plan.farmland { change(app, None, |p, _| p.farmland = f); }
}

fn airfield_plan_settings(app: &mut App, ui: &mut egui::Ui, plan: &Planner) {
    let mut cfg = plan.airfield_plan.clone();
    crate::theme::slider_field(ui, &t("Military airfields"), crate::theme::ValueField::new(&mut cfg.military, 0..=6));
    crate::theme::slider_field(ui, &t("Civilian airfields"), crate::theme::ValueField::new(&mut cfg.civilian, 0..=8));
    row(ui, &t("Built like on"), |ui| {
        egui::ComboBox::from_id_salt("plan_af_style").selected_text(t(cfg.style.name())).show_ui(ui, |ui| {
            for s in dz_core::airfield::AirfieldStyle::ALL { ui.selectable_value(&mut cfg.style, s, t(s.name())); }
        });
    });
    number(ui, t("Distance between them m"), &mut cfg.apart, 800.0..=8000.0);
    number(ui, t("Max slope"), &mut cfg.max_slope, 1.0..=12.0);
    row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut cfg.seed)); });
    crate::theme::check_row(ui, &mut cfg.keep, &t("Keep those there are"));
    if !cfg.edits.is_empty() && ui.button(t("Reset map edits")).on_hover_text(t("Drag markers on the map to move them or click to switch them off.")).clicked() { cfg.edits.clear(); }
    if cfg != plan.airfield_plan { change(app, None, |p, _| p.airfield_plan = cfg); }
}

fn castle_plan_settings(app: &mut App, ui: &mut egui::Ui, plan: &Planner) {
    let mut cfg = plan.castle_plan.clone();
    crate::theme::slider_field(ui, &t("Citadels"), crate::theme::ValueField::new(&mut cfg.citadels, 0..=6));
    crate::theme::slider_field(ui, &t("Keeps"), crate::theme::ValueField::new(&mut cfg.keeps, 0..=10));
    crate::theme::slider_field(ui, &t("Hilltop ruins"), crate::theme::ValueField::new(&mut cfg.ruins, 0..=12));
    row(ui, &t("Built like on"), |ui| {
        egui::ComboBox::from_id_salt("plan_cs_style").selected_text(t(cfg.style.name())).show_ui(ui, |ui| {
            for s in dz_core::castle::CastleStyle::ALL { ui.selectable_value(&mut cfg.style, s, t(s.name())); }
        });
    });
    number(ui, t("Min hill height m"), &mut cfg.min_prominence, 3.0..=40.0);
    number(ui, t("Distance between them m"), &mut cfg.apart, 400.0..=5000.0);
    row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut cfg.seed)); });
    crate::theme::check_row(ui, &mut cfg.keep, &t("Keep those there are"));
    if !cfg.edits.is_empty() && ui.button(t("Reset map edits")).on_hover_text(t("Drag markers on the map to move them or click to switch them off.")).clicked() { cfg.edits.clear(); }
    if cfg != plan.castle_plan { change(app, None, |p, _| p.castle_plan = cfg); }
}

fn military_plan_settings(app: &mut App, ui: &mut egui::Ui, plan: &Planner) {
    let mut cfg = plan.military_plan.clone();
    crate::theme::slider_field(ui, &t("Military bases"), crate::theme::ValueField::new(&mut cfg.bases, 0..=6));
    crate::theme::slider_field(ui, &t("Military outposts"), crate::theme::ValueField::new(&mut cfg.outposts, 0..=10));
    crate::theme::slider_field(ui, &t("Military complexes"), crate::theme::ValueField::new(&mut cfg.complexes, 0..=4));
    row(ui, &t("Built like on"), |ui| {
        egui::ComboBox::from_id_salt("plan_mil_style").selected_text(t(cfg.style.name())).show_ui(ui, |ui| {
            for s in dz_core::military::MilitaryStyle::ALL { ui.selectable_value(&mut cfg.style, s, t(s.name())); }
        });
    });
    number(ui, t("Distance between them m"), &mut cfg.apart, 600.0..=6000.0);
    number(ui, t("Max slope"), &mut cfg.max_slope, 1.0..=15.0);
    row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut cfg.seed)); });
    crate::theme::check_row(ui, &mut cfg.keep, &t("Keep those there are"));
    if !cfg.edits.is_empty() && ui.button(t("Reset map edits")).on_hover_text(t("Drag markers on the map to move them or click to switch them off.")).clicked() { cfg.edits.clear(); }
    if cfg != plan.military_plan { change(app, None, |p, _| p.military_plan = cfg); }
}

fn camps_plan_settings(app: &mut App, ui: &mut egui::Ui, plan: &Planner) {
    let mut cfg = plan.camps_plan.clone();
    crate::theme::slider_field(ui, &t("Summer camps"), crate::theme::ValueField::new(&mut cfg.count, 0..=12));
    row(ui, &t("Built like on"), |ui| {
        egui::ComboBox::from_id_salt("plan_camp_style").selected_text(t(cfg.style.name())).show_ui(ui, |ui| {
            for s in dz_core::camp::CampStyle::ALL { ui.selectable_value(&mut cfg.style, s, t(s.name())); }
        });
    });
    number(ui, t("Distance between them m"), &mut cfg.apart, 500.0..=5000.0);
    number(ui, t("Max slope"), &mut cfg.max_slope, 1.0..=15.0);
    row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut cfg.seed)); });
    crate::theme::check_row(ui, &mut cfg.keep, &t("Keep those there are"));
    if !cfg.edits.is_empty() && ui.button(t("Reset map edits")).on_hover_text(t("Drag markers on the map to move them or click to switch them off.")).clicked() { cfg.edits.clear(); }
    if cfg != plan.camps_plan { change(app, None, |p, _| p.camps_plan = cfg); }
}

/// How many caves and adits there are; how each looks is up to its generator.
fn dig_settings(app: &mut App, ui: &mut egui::Ui, plan: &Planner) {
    let mut d = plan.digs.clone();
    crate::theme::slider_field(ui, &t("Caves"), crate::theme::ValueField::new(&mut d.caves, 0..=30));
    crate::theme::slider_field(ui, &t("Mine adits"), crate::theme::ValueField::new(&mut d.mines, 0..=30));
    number(ui, t("Shortest m"), &mut d.length[0], 25.0..=1500.0);
    number(ui, t("Longest m"), &mut d.length[1], 25.0..=1500.0);
    number(ui, t("Distance between them m"), &mut d.apart, 50.0..=5000.0);
    row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut d.seed)); });
    crate::theme::check(ui, &mut d.keep, t("Keep those there are")).on_hover_text(t("Every cave and adit is a line of a shape layer. After you moved them by hand, switch this on, so that they are dug again where they are."));
    if !d.edits.is_empty() && ui.button(t("Reset map edits")).on_hover_text(t("Drag markers on the map to move them or click to switch them off.")).clicked() { d.edits.clear(); }
    if d != plan.digs { change(app, None, |p, _| p.digs = d); }
}

// ---------------------------------------------------------------- scripted runs

/// The command `planner` of scripted runs: `open`, `close`, `step NAME`, `switch NAME`, `run` or
/// `run NAME ...`, `cancel SECONDS` for the run after it, `farmland {...}`, `set NAME {...}` for the settings of the generator of a
/// step, `state` writes how the steps stand once they are made.
pub fn script(app: &mut App, arg: &str) {
    let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
    let step = |n: &str| Step::ALL.into_iter().find(|s| format!("{s:?}").eq_ignore_ascii_case(n));
    match what {
        "open" => open(app),
        "close" => app.planner.open = false,
        "cancel" => app.planner.cancel_at = rest.parse().ok().map(|s| std::time::Instant::now() + std::time::Duration::from_secs_f32(s)),
        "step" => if let Some(s) = step(rest) { choose(app, s) },
        "switch" => if let Some(s) = step(rest) { change(app, Some(t("Planner")), |p, _| { let on = &mut p.step_mut(s).on; *on = !*on; }) },
        "farmland" => {
            let mut f = world(app).map(|w| plan_of(w).farmland).unwrap_or_default();
            set_json(&mut f, rest, "FARMLAND");
            change(app, None, |p, _| p.farmland = f);
        }
        // `digs {...}`, `airfields {...}`, `castles {...}` and `bakes {...}` for multi-site steps.
        "airfields" => {
            let mut f = world(app).map(|w| plan_of(w).airfield_plan).unwrap_or_default();
            set_json(&mut f, rest, "AIRFIELDS");
            change(app, None, |p, _| p.airfield_plan = f);
        }
        "castles" => {
            let mut f = world(app).map(|w| plan_of(w).castle_plan).unwrap_or_default();
            set_json(&mut f, rest, "CASTLES");
            change(app, None, |p, _| p.castle_plan = f);
        }
        "military" => {
            let mut f = world(app).map(|w| plan_of(w).military_plan).unwrap_or_default();
            set_json(&mut f, rest, "MILITARY");
            change(app, None, |p, _| p.military_plan = f);
        }
        "camps" => {
            let mut f = world(app).map(|w| plan_of(w).camps_plan).unwrap_or_default();
            set_json(&mut f, rest, "CAMPS");
            change(app, None, |p, _| p.camps_plan = f);
        }
        "digs" => {
            let mut d = world(app).map(|w| plan_of(w).digs).unwrap_or_default();
            set_json(&mut d, rest, "DIGS");
            change(app, None, |p, _| p.digs = d);
        }
        "bakes" => {
            let mut b = world(app).map(|w| plan_of(w).bakes).unwrap_or_default();
            set_json(&mut b, rest, "BAKES");
            change(app, None, |p, _| p.bakes = b);
        }
        "set" => {
            let Some((s, text)) = rest.split_once(' ').and_then(|(n, text)| Some((step(n)?, text))) else { return };
            let Some(id) = generator(app, s) else { return };
            let Some(g) = app.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)) else { return };
            match &mut g.kind {
                GeneratorKind::Biomes(g) => set_json(&mut **g, text, "BIOMES"),
                GeneratorKind::Places(g) => set_json(&mut **g, text, "PLACES"),
                GeneratorKind::Roads(g) => set_json(&mut **g, text, "ROADS"),
                GeneratorKind::Railways(g) => set_json(&mut **g, text, "RAILS"),
                GeneratorKind::Landform(g) => set_json(&mut **g, text, "LANDFORM"),
                GeneratorKind::Fields(g) => set_json(g, text, "FIELDS"),
                GeneratorKind::PowerNet(g) => set_json(&mut **g, text, "POWER"),
                GeneratorKind::Stands(g) => set_json(g, text, "STANDS"),
                GeneratorKind::SeaIce(g) => set_json(&mut **g, text, "SEAICE"),
                GeneratorKind::BendLine(g) => set_json(g, text, "BENDS"),
                GeneratorKind::Wrecks(g) => set_json(g, text, "WRECKS"),
                _ => {}
            }
            if let Some(d) = &mut app.doc { d.history.revision += 1; }
        }
        "run" => {
            if app.assets_rx.is_some() || app.road_rx.is_some() || app.task.is_some() {
                if let Some(s) = app.autoscript.as_mut() { s.steps.insert(0, format!("planner {arg}")); }
                return;
            }
            let steps: Vec<Step> = rest.split_whitespace().filter_map(step).collect();
            let left = world(app).map(|w| plan_of(w).left(w)).unwrap_or_default();
            start(app, if steps.is_empty() { left } else { steps });
            if let Dialog::BiomeLayers(d) = &app.dialog {
                let (target, add) = (d.target.clone(), d.items.iter().filter(|i| i.exists).map(|i| i.missing.clone()).collect());
                app.dialog = Dialog::None;
                finish_biome_apply(app, target, add, Vec::new());
            }
        }
        _ => {
            if at_work(app) {
                if let Some(s) = app.autoscript.as_mut() { s.steps.insert(0, "planner state".into()); }
                return;
            }
            let Some((_, states)) = look(app) else { return };
            let Some(d) = &app.doc else { return };
            for (s, state) in Step::ALL.iter().zip(states) { eprintln!("PLAN {s:?} {state:?}"); }
            for g in &d.world.generators {
                let sum: f64 = g.objects.iter().filter_map(|o| d.world.objects.get(*o)).map(|o| f64::from(o.x) + f64::from(o.z) * 0.37).sum();
                eprintln!("PLANNED {} objects={} sum={sum:.1} roads={} routes={}", g.name, g.objects.len(), g.net_roads.len(), g.routes.len());
            }
            eprintln!("PLANNER objects={} generators={} fields={} undo={:?} steps={:?}", d.world.objects.len(), d.world.generators.len(), d.world.shape_layers.iter().map(|l| l.shapes.len()).sum::<usize>(), d.history.undo_label(), d.history.steps());
        }
    }
}

// ---------------------------------------------------------------- live map preview & editing

fn preview_step(app: &App) -> Option<Step> {
    if !app.planner.open || app.mode == Mode::Mission {
        return None;
    }
    let s = app.planner.chosen?;
    matches!(
        s,
        Step::Airfields | Step::Castles | Step::Military | Step::Camps | Step::Caves | Step::Power
    )
    .then_some(s)
}

fn preview_key_of(w: &World, p: &Planner, s: Step) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (s as u8).hash(&mut h);
    p.settings(w, s).hash(&mut h);
    w.meta.terrain_size.hash(&mut h);
    w.meta.sea_level.to_bits().hash(&mut h);
    if s == Step::Power {
        if let Some(GeneratorKind::PowerNet(pn)) = p.generator(s).and_then(|id| w.generators.iter().find(|g| g.id == id)).map(|g| &g.kind) {
            serde_json::to_string(&(&pn.least, pn.from_edge, pn.seed, &pn.off_lines)).unwrap_or_default().hash(&mut h);
        }
    }
    h.finish()
}

fn edits_of_mut(p: &mut Planner, s: Step) -> Option<&mut Vec<SiteEdit>> {
    match s {
        Step::Airfields => Some(&mut p.airfield_plan.edits),
        Step::Castles => Some(&mut p.castle_plan.edits),
        Step::Military => Some(&mut p.military_plan.edits),
        Step::Camps => Some(&mut p.camps_plan.edits),
        Step::Caves => Some(&mut p.digs.edits),
        _ => None,
    }
}

/// Polls and updates background previews for multi-site Planner steps and high-voltage power lines.
pub fn keep_preview(app: &mut App) {
    let ready = app.planner.preview_waiting.as_ref().and_then(|w| match w.2.try_recv() {
        Ok(p) => Some(p),
        Err(TryRecvError::Empty) => None,
        Err(_) => None,
    });
    if let Some(pv) = ready {
        if let Some((s, k, _)) = app.planner.preview_waiting.take() {
            app.planner.preview_key = Some((s, k));
            app.planner.preview = Some(pv);
        }
    }
    let Some(s) = preview_step(app) else {
        app.planner.drag_site = None;
        app.planner.pressed_site = None;
        return;
    };
    if app.planner.preview_waiting.is_some()
        || app.task.is_some()
        || app.planner.drag_site.is_some()
        || app.ctx.input(|i| i.pointer.any_down())
    {
        return;
    }
    let Some(d) = &app.doc else { return };
    let p = plan_of(&d.world);
    let key = preview_key_of(&d.world, &p, s);
    if app.planner.preview_key == Some((s, key)) {
        return;
    }
    const PAUSE: Duration = Duration::from_millis(280);
    if app.planner.preview_looked.is_some_and(|l| l.elapsed() < PAUSE) {
        app.ctx.request_repaint_after(PAUSE);
        return;
    }
    app.planner.preview_looked = Some(Instant::now());

    if s == Step::Power {
        let Some(GeneratorKind::PowerNet(pn)) = p
            .generator(s)
            .and_then(|id| d.world.generators.iter().find(|g| g.id == id))
            .map(|g| &g.kind)
        else {
            return;
        };
        let area = p.area_polygons(&d.world);
        let places: Vec<_> = dz_core::places::everywhere(&d.world)
            .into_iter()
            .filter(|st| dz_core::planner::in_polygons(&area, st.pos))
            .collect();
        let size_m = d.world.meta.size_m();
        let (lines, stations) = dz_core::power_net::preview(&places, size_m, pn);
        app.planner.preview_key = Some((s, key));
        app.planner.preview = Some(SitePreview::Power(lines, stations));
        return;
    }

    let w = &d.world;
    let later: std::collections::HashSet<u32> = w
        .generators
        .iter()
        .filter(|g| p.generator(Step::Biomes) == Some(g.id))
        .flat_map(|g| g.objects.iter().copied())
        .collect();
    let ((mut land, raw), db) = (survey(app, w, &later), app.db.clone());
    if matches!(s, Step::Castles | Step::Military | Step::Camps | Step::Caves) {
        land.keep_out.areas.extend(airfields::keep_out_areas(w, &p.airfield_plan));
    }
    if matches!(s, Step::Military | Step::Camps | Step::Caves) {
        land.keep_out.areas.extend(castles::keep_out_areas(w, &p.castle_plan));
    }
    if matches!(s, Step::Camps | Step::Caves) {
        land.keep_out.areas.extend(military::keep_out_areas(w, &p.military_plan));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        land.keep_out.buildings = resolve_buildings(&raw, &db);
        (land.keep_out.road_margin, land.keep_out.building_margin) = match s {
            Step::Airfields => (35.0, 60.0),
            Step::Castles => (25.0, 40.0),
            Step::Caves => (12.0, 15.0),
            _ => (25.0, 45.0),
        };
        let job = dz_core::Job::default();
        let items: Vec<PreviewSite> = match s {
            Step::Airfields => airfields::sites(&land, &p.airfield_plan, &job)
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, st)| {
                    let default_kind = if let Some(ov) = find_override(&p.airfield_plan.overrides, st.orig) {
                        GeneratorKind::Airfield(Box::new(ov.settings.clone()))
                    } else {
                        let mut af = dz_core::airfield::AirfieldGen::preset(st.kind, p.airfield_plan.style, st.size);
                        af.seed = st.seed;
                        af.heading = Some(st.heading);
                        GeneratorKind::Airfield(Box::new(af))
                    };
                    PreviewSite {
                        label: format!(
                            "{} {}",
                            if st.kind == dz_core::airfield::AirfieldKind::Military { "Mil. airfield" } else { "Airfield" },
                            i + 1
                        ),
                        subtitle: format!("{:.0} m", st.length),
                        pos: st.pos,
                        orig: st.orig,
                        outline: st.outline(95.0, 28.0),
                        line: None,
                        off: st.off,
                        color: egui::Color32::from_rgb(95, 200, 255),
                        default_kind,
                    }
                })
                .collect(),
            Step::Castles => castles::sites(&land, &p.castle_plan, &job)
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, st)| {
                    let default_kind = if let Some(ov) = find_override(&p.castle_plan.overrides, st.orig) {
                        GeneratorKind::Castle(Box::new(ov.settings.clone()))
                    } else {
                        let mut cs = dz_core::castle::CastleGen::preset(p.castle_plan.style, st.size);
                        cs.seed = p.castle_plan.seed.wrapping_mul(37).wrapping_add(i as u64 + 1);
                        cs.heading = Some(st.heading);
                        GeneratorKind::Castle(Box::new(cs))
                    };
                    PreviewSite {
                        label: format!(
                            "{} {}",
                            match st.size {
                                dz_core::castle::CastleSize::Citadel => "Citadel",
                                dz_core::castle::CastleSize::Keep => "Castle",
                                dz_core::castle::CastleSize::Ruin => "Ruin",
                            },
                            i + 1
                        ),
                        subtitle: t(st.size.name()),
                        pos: st.pos,
                        orig: st.orig,
                        outline: st.outline(),
                        line: None,
                        off: st.off,
                        color: egui::Color32::from_rgb(235, 190, 95),
                        default_kind,
                    }
                })
                .collect(),
            Step::Military => military::sites(&land, &p.military_plan, &job)
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, st)| {
                    let default_kind = if let Some(ov) = find_override(&p.military_plan.overrides, st.orig) {
                        GeneratorKind::Military(Box::new(ov.settings.clone()))
                    } else {
                        let mut mil = dz_core::military::MilitaryGen::preset(p.military_plan.style, st.size, st.purpose);
                        mil.seed = st.seed;
                        GeneratorKind::Military(Box::new(mil))
                    };
                    PreviewSite {
                        label: format!(
                            "{} {}",
                            match st.size {
                                dz_core::military::MilitarySize::Complex => "Mil. complex",
                                dz_core::military::MilitarySize::Base => "Mil. base",
                                dz_core::military::MilitarySize::Outpost => "Outpost",
                            },
                            i + 1
                        ),
                        subtitle: t(st.size.name()),
                        pos: st.pos,
                        orig: st.orig,
                        outline: st.outline(),
                        line: None,
                        off: st.off,
                        color: egui::Color32::from_rgb(130, 210, 120),
                        default_kind,
                    }
                })
                .collect(),
            Step::Camps => camps::sites(&land, &p.camps_plan, &job)
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, st)| {
                    let default_kind = if let Some(ov) = find_override(&p.camps_plan.overrides, st.orig) {
                        GeneratorKind::SummerCamp(Box::new(ov.settings.clone()))
                    } else {
                        let mut cp = dz_core::camp::CampGen::preset(p.camps_plan.style);
                        cp.seed = st.seed;
                        GeneratorKind::SummerCamp(Box::new(cp))
                    };
                    PreviewSite {
                        label: format!("Camp {}", i + 1),
                        subtitle: format!("{:.0} m", st.radius),
                        pos: st.pos,
                        orig: st.orig,
                        outline: st.outline(),
                        line: None,
                        off: st.off,
                        color: egui::Color32::from_rgb(255, 155, 85),
                        default_kind,
                    }
                })
                .collect(),
            Step::Caves => digs::sites(&land, &p.digs, &job)
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, st)| {
                    let len: f32 = st.line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
                    let default_kind = if let Some(ov) = find_override(&p.digs.overrides, st.orig) {
                        GeneratorKind::Underground(ov.settings.clone())
                    } else {
                        let seed = (p.digs.seed as u32).wrapping_mul(31).wrapping_add(i as u32 + 1);
                        let base = if st.mine {
                            dz_core::underground::UndergroundGen::mine()
                        } else {
                            dz_core::underground::UndergroundGen::cave()
                        };
                        GeneratorKind::Underground(dz_core::underground::UndergroundGen { seed, ..base })
                    };
                    PreviewSite {
                        label: format!("{} {}", if st.mine { "Mine" } else { "Cave" }, i + 1),
                        subtitle: format!("{:.0} m", len),
                        pos: st.line[0],
                        orig: st.orig,
                        outline: Vec::new(),
                        line: Some(st.line),
                        off: st.off,
                        color: egui::Color32::from_rgb(195, 155, 255),
                        default_kind,
                    }
                })
                .collect(),
            _ => Vec::new(),
        };
        let _ = tx.send(SitePreview::Sites(s, items));
        ctx.request_repaint();
    });
    app.planner.preview_waiting = Some((s, key, rx));
}

/// Interactive drag-to-move and click-to-toggle-off on Planner preview markers and power lines.
pub fn map_input(
    app: &mut App,
    ctx: &egui::Context,
    resp: &egui::Response,
    v: &crate::camera::View,
    hit: Option<[f32; 3]>,
    mouse: egui::Pos2,
) -> bool {
    let Some(active_step) = preview_step(app) else { return false };
    let Some(w) = app.doc.as_ref().map(|d| &d.world) else { return false };

    // Continue dragging a site handle.
    if let Some((s, orig)) = app.planner.drag_site {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(h) = hit {
            let new_pos = [h[0], h[2]];
            let mut old_pos = orig;
            if let Some(SitePreview::Sites(ps, items)) = &mut app.planner.preview {
                if *ps == s {
                    if let Some(it) = items.iter_mut().find(|it| (it.orig[0] - orig[0]).hypot(it.orig[1] - orig[1]) <= 80.0) {
                        old_pos = it.pos;
                        let dx = new_pos[0] - it.pos[0];
                        let dz = new_pos[1] - it.pos[1];
                        it.pos = new_pos;
                        for q in &mut it.outline {
                            q[0] += dx;
                            q[1] += dz;
                        }
                        if let Some(line) = &mut it.line {
                            for q in line {
                                q[0] += dx;
                                q[1] += dz;
                            }
                        }
                    }
                }
            }
            change(app, None, |p, w| {
                if let Some(edits) = edits_of_mut(p, s) {
                    set_edit(edits, orig, |e| e.moved = Some(new_pos));
                }
                let made: Option<&[u64]> = match s {
                    Step::Airfields => Some(&p.airfield_plan.made),
                    Step::Castles => Some(&p.castle_plan.made),
                    Step::Military => Some(&p.military_plan.made),
                    Step::Camps => Some(&p.camps_plan.made),
                    _ => None,
                };
                if let Some(made) = made {
                    if let Some(g) = w.generators.iter_mut().find(|g| {
                        made.contains(&g.id)
                            && matches!(g.target, GenTarget::Point(gp) if (gp[0] - old_pos[0]).hypot(gp[1] - old_pos[1]) <= 80.0)
                    }) {
                        g.target = GenTarget::Point(new_pos);
                    }
                }
            });
        }
        if ctx.input(|i| i.pointer.primary_released()) {
            app.planner.drag_site = None;
            app.planner.preview_key = None;
        }
        return true;
    }

    if ctx.input(|i| i.modifiers.any()) {
        return false;
    }

    match app.planner.preview.clone() {
        Some(SitePreview::Sites(ps, items)) if ps == active_step => {
            if let Some(it) = items.iter().find(|it| {
                v.project([it.pos[0], w.height.sample(it.pos[0], it.pos[1]) + 3.0, it.pos[1]])
                    .is_some_and(|p| p.distance(mouse) < 14.0)
            }) {
                let orig = it.orig;
                if ctx.input(|i| i.pointer.primary_pressed()) && resp.is_pointer_button_down_on() {
                    app.planner.pressed_site = Some((ps, orig, mouse));
                    return true;
                }
                if let Some((rs, rorig, start)) = app.planner.pressed_site {
                    if rs == ps && (rorig[0] - orig[0]).hypot(rorig[1] - orig[1]) < 1.0 {
                        if ctx.input(|i| i.pointer.primary_down()) && start.distance(mouse) > 5.0 {
                            app.planner.pressed_site = None;
                            app.planner.drag_site = Some((ps, orig));
                            return true;
                        }
                        if ctx.input(|i| i.pointer.primary_released()) {
                            app.planner.pressed_site = None;
                            change(app, Some(t("Planner")), |p, _| {
                                if let Some(edits) = edits_of_mut(p, ps) {
                                    set_edit(edits, orig, |e| e.off = !e.off);
                                }
                            });
                            app.planner.preview_key = None;
                            return true;
                        }
                    }
                }
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
                return true;
            }
            if ctx.input(|i| i.pointer.primary_released()) {
                app.planner.pressed_site = None;
            }
        }
        Some(SitePreview::Power(lines, _)) if active_step == Step::Power => {
            let Some(h) = hit else { return false };
            let found = lines.iter().enumerate().find_map(|(idx, (l, _))| {
                let (d, ..) = dz_core::gen::nearest_along(l, [h[0], h[2]])?;
                let p = dz_core::gen::point_along(l, l.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>() * 0.5);
                (d < 60.0).then_some((idx, p))
            });
            if let Some((_, mid)) = found {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    if let Some(id) = plan_of(w).generator(Step::Power) {
                        if let Some(d) = &mut app.doc {
                            let before = d.world.generators.clone();
                            if let Some(GeneratorKind::PowerNet(pn)) = d.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                                if let Some(k) = pn.off_lines.iter().position(|o| (o[0] - mid[0]).hypot(o[1] - mid[1]) < 180.0) {
                                    pn.off_lines.remove(k);
                                } else {
                                    pn.off_lines.push(mid);
                                }
                                d.history.push(t("High voltage lines"), Change::Generators(before));
                                app.planner.preview_key = None;
                            }
                        }
                    }
                }
                return true;
            }
        }
        _ => {}
    }
    false
}

/// Draws live previews of Planner multi-site steps and high-voltage lines over the viewport.
pub fn draw(app: &App, painter: &egui::Painter, v: &crate::camera::View) {
    let Some(active_step) = preview_step(app) else { return };
    let Some(w) = app.doc.as_ref().map(|d| &d.world) else { return };
    match &app.planner.preview {
        Some(SitePreview::Sites(ps, items)) if *ps == active_step => {
            for it in items {
                let alpha = if it.off { 90 } else { 235 };
                let col = egui::Color32::from_rgba_unmultiplied(it.color.r(), it.color.g(), it.color.b(), alpha);
                if it.outline.len() >= 3 {
                    let mut closed = it.outline.clone();
                    closed.push(it.outline[0]);
                    crate::viewport::draw_polyline(painter, v, w, &closed, egui::Stroke::new(if it.off { 1.4_f32 } else { 2.4_f32 }, col));
                }
                if let Some(line) = &it.line {
                    crate::viewport::draw_polyline(painter, v, w, line, egui::Stroke::new(if it.off { 1.6_f32 } else { 3.0_f32 }, col));
                }
                if let Some(p) = v.project([it.pos[0], w.height.sample(it.pos[0], it.pos[1]) + 3.0, it.pos[1]]) {
                    let fill = if it.off { egui::Color32::from_gray(110) } else { col };
                    painter.circle(p, 7.0, fill, egui::Stroke::new(1.5_f32, egui::Color32::BLACK));
                    painter.text(
                        p + egui::vec2(10.0, -7.0),
                        egui::Align2::LEFT_TOP,
                        &it.label,
                        egui::FontId::proportional(12.0),
                        fill,
                    );
                }
            }
        }
        Some(SitePreview::Power(lines, stations)) if active_step == Step::Power => {
            for (l, off) in lines {
                let col = if *off {
                    egui::Color32::from_rgba_unmultiplied(150, 150, 150, 110)
                } else {
                    egui::Color32::from_rgb(255, 210, 80)
                };
                crate::viewport::draw_polyline(painter, v, w, l, egui::Stroke::new(if *off { 1.5_f32 } else { 3.2_f32 }, col));
            }
            for st in stations {
                if let Some(p) = v.project([st[0], w.height.sample(st[0], st[1]) + 3.0, st[1]]) {
                    painter.circle(p, 5.5, egui::Color32::from_rgb(255, 210, 80), egui::Stroke::new(1.2_f32, egui::Color32::BLACK));
                }
            }
        }
        _ => {}
    }
}
