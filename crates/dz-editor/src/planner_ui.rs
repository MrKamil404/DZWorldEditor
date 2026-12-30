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
use dz_core::planner::{airfields, castles, digs, fields, plan_of, put_airfields, put_castles, put_digs, put_fields, BakePart, Planner, State, Step};
use std::collections::VecDeque;

#[derive(Default)]
pub struct PlannerView {
    pub open: bool,
    chosen: Option<Step>,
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
        Step::Buildings => HOUSE,
        Step::Airfields => AIRPLANE,
        Step::Castles => SHIELD,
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
        Step::Buildings => "Builds every settlement along the roads that lead through it.",
        Step::Airfields => "Finds flat ground clear of water, settlements and roads for military and civilian airfields, each as a generator you can move or edit.",
        Step::Castles => "Finds prominent hilltops clear of settlements and airfields for castles and ruins, each as a generator you can move or edit.",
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
    app.planner.chosen = Some(s);
    if let Some(id) = generator(app, s) {
        app.selected_generator = Some(id);
        app.selected_modifiers.clear();
    }
    (app.biomes.show, app.biomes.show_water) = (s == Step::Biomes, s == Step::Water);
    // Beside roads that are there, those the preview would lay round the houses only confuse.
    app.roads.show = s == Step::Roads && look(app).is_some_and(|(_, states)| states[Step::ALL.iter().position(|x| *x == s).unwrap_or(0)] != State::Done);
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
}

fn make(app: &mut App, s: Step) {
    match s {
        Step::Buildings => {
            let towns = world(app).map(|w| plan_of(w).towns(w)).unwrap_or_default();
            if towns.is_empty() {
                app.info(t("There are no settlements to build"));
                app.planner.ended += 1;
            }
            towns.into_iter().for_each(|id| app.queue_generator(id));
        }
        Step::Airfields => make_airfields(app),
        Step::Castles => make_castles(app),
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
    Choose(Step),
    Switch(Step),
    Make(Vec<Step>),
    Bake(BakePart),
    Stop,
    Open(u64),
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
            egui::ScrollArea::vertical().id_salt("planner_steps").auto_shrink([false, false]).show(ui, |ui| steps(app, ui, &states, &mut act));
        });
        ui.separator();
        ui.vertical(|ui| {
            egui::ScrollArea::vertical().id_salt("planner_settings").auto_shrink([false, false]).show(ui, |ui| {
                match app.planner.chosen {
                    None => {
                        ui.add(egui::Label::new(t("Makes a whole map step by step with the generators of the editor. Choose a step on the left to see its settings and, on the map, what it will make. Steps you make again give the same result until you change something.")).wrap());
                        ui.add_space(6.0);
                        ui.weak(t("What every step made is a generator in the project and can be changed there as always."));
                    }
                    Some(s) => settings(app, ui, s, &plan, &mut act),
                }
            });
        });
    });
    match act {
        Some(Act::Choose(s)) => choose(app, s),
        Some(Act::Switch(s)) => change(app, Some(t("Planner")), |p, _| { let on = &mut p.step_mut(s).on; *on = !*on; }),
        Some(Act::Make(steps)) => start(app, steps),
        Some(Act::Bake(p)) => { crate::satellite::ensure_image(app); crate::satellite::bake_parts(app, vec![p]); }
        Some(Act::Stop) => app.cancel_task(),
        Some(Act::Open(id)) => app.selected_generator = Some(id),
        None => {}
    }
}

/// The list of steps and the buttons for all of them.
fn steps(app: &App, ui: &mut egui::Ui, states: &[State], act: &mut Option<Act>) {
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

fn settings(app: &mut App, ui: &mut egui::Ui, s: Step, plan: &Planner, act: &mut Option<Act>) {
    ui.strong(crate::icons::with(icon(s), &t(s.name())));
    ui.add(egui::Label::new(egui::RichText::new(t(about_step(s))).color(crate::theme::pal().text_dim)).wrap());
    ui.add_space(4.0);
    let ready = plan.step(s).on && app.task.is_none() && !at_work(app) && allowed(app, s);
    if ui.add_enabled(ready, egui::Button::new(crate::icons::with(crate::icons::PLAY, &t("Generate this step")))).on_hover_text(t("Replaces what this step made before. The steps after it are then out of date.")).clicked() { *act = Some(Act::Make(vec![s])); }
    ui.separator();
    match s {
        Step::Buildings => {
            let Some(w) = world(app) else { return };
            let towns = plan.towns(w);
            if towns.is_empty() { ui.weak(t("Make the settlements first.")); return; }
            ui.weak(t("Click a settlement to see its settings in the Details."));
            for g in w.generators.iter().filter(|g| towns.contains(&g.id)) {
                let GeneratorKind::Town(town) = &g.kind else { continue };
                let built = if g.objects.is_empty() { String::new() } else { g.objects.len().to_string() };
                if crate::theme::list_row(ui, app.selected_generator == Some(g.id), crate::icons::HOUSE, crate::theme::pal().kind_generator, format!("{}  ·  {}", g.name, t(town.size.name())), &built).clicked() { *act = Some(Act::Open(g.id)); }
            }
        }
        Step::Airfields => {
            airfield_plan_settings(app, ui, plan);
            let Some(w) = world(app) else { return };
            for g in w.generators.iter().filter(|g| plan.airfield_plan.made.contains(&g.id)) {
                if crate::theme::list_row(ui, app.selected_generator == Some(g.id), crate::icons::AIRPLANE, crate::theme::pal().kind_generator, g.name.clone(), "").clicked() { *act = Some(Act::Open(g.id)); }
            }
        }
        Step::Castles => {
            castle_plan_settings(app, ui, plan);
            let Some(w) = world(app) else { return };
            for g in w.generators.iter().filter(|g| plan.castle_plan.made.contains(&g.id)) {
                if crate::theme::list_row(ui, app.selected_generator == Some(g.id), crate::icons::SHIELD, crate::theme::pal().kind_generator, g.name.clone(), "").clicked() { *act = Some(Act::Open(g.id)); }
            }
        }
        Step::Caves => {
            dig_settings(app, ui, plan);
            let Some(w) = world(app) else { return };
            for g in w.generators.iter().filter(|g| plan.digs.made.contains(&g.id)) {
                if crate::theme::list_row(ui, app.selected_generator == Some(g.id), crate::icons::SHOVEL, crate::theme::pal().kind_generator, g.name.clone(), "").clicked() { *act = Some(Act::Open(g.id)); }
            }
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
    if cfg != plan.castle_plan { change(app, None, |p, _| p.castle_plan = cfg); }
}

/// How many caves and adits there are; how each looks is up to its generator.
fn dig_settings(app: &mut App, ui: &mut egui::Ui, plan: &Planner) {
    let mut d = plan.digs.clone();
    crate::theme::slider_field(ui, &t("Caves"), crate::theme::ValueField::new(&mut d.caves, 0..=30));
    crate::theme::slider_field(ui, &t("Mine adits"), crate::theme::ValueField::new(&mut d.mines, 0..=30));
    number(ui, t("Shortest m"), &mut d.length[0], 25.0..=300.0);
    number(ui, t("Longest m"), &mut d.length[1], 25.0..=300.0);
    number(ui, t("Distance between them m"), &mut d.apart, 50.0..=5000.0);
    row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut d.seed)); });
    crate::theme::check(ui, &mut d.keep, t("Keep those there are")).on_hover_text(t("Every cave and adit is a line of a shape layer. After you moved them by hand, switch this on, so that they are dug again where they are."));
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
                let (target, add) = (d.target.clone(), d.items.iter().filter(|i| i.2).map(|i| i.0.clone()).collect());
                app.dialog = Dialog::None;
                finish_biome_apply(app, target, add);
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
