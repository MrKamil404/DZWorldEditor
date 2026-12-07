//! Spawns of dynamic events made from the layout of the map: helicopter crashes on clearings,
//! vehicles at the roads of towns, boats off the coast, and military convoys and police
//! situations laid along the roads.
//!
//! What the game does, read from the mission of Chernarus (181 km² of land):
//!
//! * An event of `db/events.xml` with `<position>fixed</position>` spawns only at the `<pos>`
//!   of its `<event>` in `cfgeventspawns.xml` (`x`, `z`, and `a`, the direction from the north
//!   towards the east). A `<zone>` there puts infected round each spawn (the crashes have
//!   `smin="1" smax="3" dmin="3" dmax="5" r="45"`).
//! * Chernarus has 95 spawns of `StaticHeliCrash`, 70 to 160 m from a road on open ground or
//!   at the edge of a forest. The cars (`VehicleCivilianSedan`, `VehicleSedan02`,
//!   `VehicleHatchback02`, `VehicleOffroadHatchback`, `VehicleOffroad02`, `VehicleMotorbike`,
//!   `VehicleTruck01`) have 21 to 111 spawns each, all in towns and villages, about 5 m from
//!   the middle of a road and turned along it (trucks 15 m off, in yards). `VehicleBoat` has
//!   72, on the sea off the coast, without `a`.
//! * `StaticMilitaryConvoy` (23 spawns, on roads in the forests) and `StaticPoliceSituation`
//!   (39, on roads in towns) have no children in `events.xml`. Each `<pos>` names a `group` of
//!   `cfgeventgroups.xml` and gives the height `y` of the ground over the sea; the game places
//!   every `<child>` of the group at the spawn plus its `x`, `z` (along the axes of the map),
//!   turned by its `a` (from the north towards the east). Every group of the game is drawn for
//!   its own place: the wrecks follow the road there. Wrecks carry loot (`deloot="1"` with
//!   `lootmin`/`lootmax`, 2 to 3, police cars up to 4); decals and roadblocks have
//!   `spawnsecondary="false"`.
//! * Other maps and mods have events of their own (`StaticAmbulance`, `StaticBoatFishing`,
//!   `VehicleMilitaryBoat`, `StaticHeliCrashBig`...). Their spawns go where the user says, in the
//!   places above; the game has no rule for it. Their count starts at the spawns the mission has
//!   for them, else at 6 for each of their `nominal` (Chernarus has 3 to 30).
use super::{Layout, Settings, Spacer, Spot};
use crate::keypoints::KeyPoint;
use crate::mission::xml::{fmt_num, Element, Node};
use crate::mission::{file_edit, Mission, MissionEdit};
use crate::world::World;
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Where the spawns of an event go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// Open ground or a forest edge, away from roads and towns.
    Clearing,
    /// Beside a road in a town or village.
    TownRoad,
    /// In a yard, a little further from the road.
    Yard,
    /// On the sea off the coast.
    Shore,
    /// A group of military wrecks along a road in the wild.
    Convoy,
    /// A group of cars, police cars and roadblocks along a road in a town.
    Police,
}

/// The places an event of the mission can be given: those of single spawns.
pub const OWN_PLACES: [Place; 4] = [Place::Clearing, Place::TownRoad, Place::Yard, Place::Shore];

impl Place {
    pub fn label(self) -> &'static str {
        match self {
            Place::Clearing => "On clearings near roads",
            Place::TownRoad => "Beside the roads of towns",
            Place::Yard => "In yards of towns",
            Place::Shore => "On the sea off the coast",
            Place::Convoy => "Along roads in the wild",
            Place::Police => "Along roads in towns",
        }
    }
    /// Least metres between two spawns of an event of the mission placed here.
    fn spacing(self) -> f32 {
        match self {
            Place::Clearing => 400.0,
            Place::TownRoad => 250.0,
            Place::Yard => 200.0,
            Place::Shore => 300.0,
            Place::Convoy => 1500.0,
            Place::Police => 1000.0,
        }
    }
}

/// An event of the game and where its spawns go.
#[derive(Clone, Copy, Debug)]
pub struct EventKind {
    /// The name in `events.xml`.
    pub event: &'static str,
    /// Shown in the editor.
    pub label: &'static str,
    pub place: Place,
    /// Spawns per square kilometre of land on Chernarus.
    pub per_km2: f32,
    /// Least metres between two spawns of the event.
    pub spacing: f32,
    /// A vehicle: its numbers follow [`Settings::vehicle_density`], else
    /// [`Settings::event_density`].
    pub vehicle: bool,
    /// `smin`, `smax`, `dmin`, `dmax` and `r` of the `<zone>` the game gives the event.
    pub zone: Option<(i64, i64, i64, i64, f32)>,
}

const fn ev(event: &'static str, label: &'static str, place: Place, count: f32, spacing: f32, vehicle: bool, zone: Option<(i64, i64, i64, i64, f32)>) -> EventKind {
    EventKind { event, label, place, per_km2: count / 181.0, spacing, vehicle, zone }
}

/// The events of the game with spawns of their own, with the numbers of Chernarus.
pub const EVENTS: [EventKind; 11] = [
    ev("StaticHeliCrash", "Helicopter crashes", Place::Clearing, 95.0, 400.0, false, Some((1, 3, 3, 5, 45.0))),
    ev("StaticMilitaryConvoy", "Military convoys", Place::Convoy, 23.0, 1500.0, false, Some((0, 0, 1, 1, 20.0))),
    ev("StaticPoliceSituation", "Police situations", Place::Police, 39.0, 1000.0, false, Some((0, 0, 1, 2, 20.0))),
    ev("VehicleCivilianSedan", "Olga 24", Place::TownRoad, 55.0, 250.0, true, None),
    ev("VehicleSedan02", "Sarka 120", Place::TownRoad, 59.0, 250.0, true, None),
    ev("VehicleHatchback02", "Gunter 2", Place::TownRoad, 56.0, 250.0, true, None),
    ev("VehicleOffroadHatchback", "Ada 4x4", Place::TownRoad, 81.0, 250.0, true, None),
    ev("VehicleOffroad02", "Humvee", Place::TownRoad, 21.0, 500.0, true, None),
    ev("VehicleMotorbike", "Motorbikes", Place::TownRoad, 97.0, 200.0, true, None),
    ev("VehicleTruck01", "M3S trucks", Place::Yard, 111.0, 200.0, true, None),
    ev("VehicleBoat", "Boats", Place::Shore, 72.0, 300.0, true, None),
];

/// Wrecks of the convoys of the game.
const MILITARY: [&str; 8] = [
    "StaticObj_Wreck_BMP2_DE",
    "StaticObj_Wreck_Ural_DE",
    "Land_Wreck_V3S_DE",
    "StaticObj_Wreck_Uaz_DE",
    "StaticObj_Wreck_BRDM_DE",
    "Land_wreck_truck01_aban1_green_DE",
    "Land_wreck_truck01_aban2_green_DE",
    "Land_Wreck_offroad02_aban2_DE",
];
/// Wrecks of the police situations of the game; the first two are police cars.
const CIVIL: [&str; 6] = [
    "Land_Wreck_sed01_aban1_police_DE",
    "Land_Wreck_sed01_aban2_police_DE",
    "Land_Wreck_hb01_aban1_white_DE",
    "Land_Wreck_hb02_aban2_black_DE",
    "Land_Wreck_sed02_aban2_grey_DE",
    "Land_wreck_truck01_aban1_orange_DE",
];

/// An event of the mission that is not one of [`EVENTS`]: from a mod or another map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnEvent {
    /// The name in `events.xml`.
    pub event: String,
    /// Where its spawns go; none places none.
    pub place: Option<Place>,
    /// Spawns on the map at a density of 1.
    pub count: usize,
}

/// The events of the mission with fixed spawns that are not in [`EVENTS`], with a guess at
/// where they go. Animals, infected and loot are left out: they spawn in zones, not at points.
pub fn own_events(m: &Mission) -> Vec<OwnEvent> {
    let mut spawns: HashMap<String, usize> = HashMap::new();
    for f in m.ce_files("eventspawns") {
        if let Some(d) = m.xml(&f) {
            for e in d.root.children_named("event") {
                if let Some(n) = e.attr("name") {
                    *spawns.entry(n.to_ascii_lowercase()).or_default() += e.children_named("pos").count();
                }
            }
        }
    }
    let mut out: Vec<OwnEvent> = Vec::new();
    for f in m.ce_files("events") {
        let Some(d) = m.xml(&f) else { continue };
        for e in d.root.children_named("event") {
            let Some(name) = e.attr("name") else { continue };
            let lower = name.to_ascii_lowercase();
            if EVENTS.iter().any(|k| k.event.eq_ignore_ascii_case(name)) || out.iter().any(|o| o.event.eq_ignore_ascii_case(name)) {
                continue;
            }
            if !e.child_text("position").is_some_and(|p| p.trim().eq_ignore_ascii_case("fixed")) {
                continue;
            }
            if ["animal", "ambient", "infected", "loot", "trajectory"].iter().any(|p| lower.starts_with(p)) {
                continue;
            }
            let nominal = e.child_i64("nominal").unwrap_or(0).max(0) as usize;
            let have = spawns.get(&lower).copied().unwrap_or(0);
            let count = if have > 0 { have } else { (nominal * 6).max(10) };
            out.push(OwnEvent { event: name.to_string(), place: guess(&lower), count });
        }
    }
    out
}

/// Where an event of a mod most likely goes, from its name.
fn guess(n: &str) -> Option<Place> {
    let has = |w: &[&str]| w.iter().any(|w| n.contains(w));
    if has(&["boat", "ship"]) {
        Some(Place::Shore)
    } else if n.starts_with("vehicle") {
        Some(if has(&["truck"]) { Place::Yard } else { Place::TownRoad })
    } else if has(&["crash", "crate", "airdrop"]) {
        Some(Place::Clearing)
    } else if has(&["police", "ambulance", "car", "truck", "sedan", "van"]) {
        Some(Place::TownRoad)
    } else {
        None
    }
}

/// The spawns worked out for an event.
#[derive(Clone, Debug, PartialEq)]
pub struct EventPlan {
    /// The name in `events.xml`.
    pub event: String,
    pub place: Place,
    /// The `<zone>` of a new `<event>` in `cfgeventspawns.xml`.
    pub zone: Option<(i64, i64, i64, i64, f32)>,
    pub spawns: Vec<EventSpawn>,
}

/// A spawn of an event.
#[derive(Clone, Debug, PartialEq)]
pub struct EventSpawn {
    pub at: [f32; 2],
    /// Direction, from the north towards the east; none for boats, as the game has them.
    pub a: Option<f32>,
    /// Height of the ground over the sea, for spawns with a group.
    pub y: f32,
    /// The group of `cfgeventgroups.xml` the spawn places.
    pub group: Option<Element>,
}

/// The spawns of the events the settings ask for.
pub fn plan(w: &World, l: &Layout, s: &Settings) -> Vec<EventPlan> {
    let map = l.cols as f32 * l.cell;
    // Vehicles of all kinds keep a little apart from one another.
    let mut parked = Spacer::new(25.0, map);
    let mut names: Vec<String> = Vec::new();
    // (seed, event, place, spawns, spacing, zone)
    let mut wanted: Vec<(u64, String, Place, usize, f32, Option<(i64, i64, i64, i64, f32)>)> = Vec::new();
    for (i, k) in EVENTS.iter().enumerate() {
        if s.events.iter().any(|e| e == k.event) {
            let density = if k.vehicle { s.vehicle_density } else { s.event_density };
            let n = (k.per_km2 * l.land_km2 * density.max(0.0)).round() as usize;
            wanted.push((100 + i as u64, k.event.to_string(), k.place, n, k.spacing, k.zone));
        }
    }
    for (i, o) in s.own_events.iter().enumerate() {
        let Some(place) = o.place else { continue };
        if s.events.iter().any(|e| *e == o.event) {
            let density = if o.event.to_ascii_lowercase().starts_with("vehicle") { s.vehicle_density } else { s.event_density };
            let n = (o.count as f32 * density.max(0.0)).round() as usize;
            wanted.push((1000 + i as u64, o.event.clone(), place, n, place.spacing(), None));
        }
    }
    let mut out = Vec::new();
    for (seed, event, place, n, spacing, zone) in wanted {
        if n == 0 {
            continue;
        }
        let mut rng = StdRng::seed_from_u64(s.seed.wrapping_mul(7_919).wrapping_add(seed));
        let spawns = place_spawns(w, l, place, n, spacing, &mut parked, &mut names, &mut rng);
        if !spawns.is_empty() {
            out.push(EventPlan { event, place, zone, spawns });
        }
    }
    out
}

/// Up to `n` spawns in `place`, at least `spacing` apart.
#[allow(clippy::too_many_arguments)]
fn place_spawns(w: &World, l: &Layout, place: Place, n: usize, spacing: f32, parked: &mut Spacer, names: &mut Vec<String>, rng: &mut StdRng) -> Vec<EventSpawn> {
    let map = l.cols as f32 * l.cell;
    let ground = |p: [f32; 2]| w.height.sample(p[0], p[1]) - w.meta.sea_level;
    let mut own = Spacer::new(spacing, map);
    let mut spawns = Vec::new();
    match place {
        Place::Clearing | Place::Shore => {
            let mut cells: Vec<usize> = (0..l.cols * l.rows)
                .filter(|&c| match place {
                    Place::Clearing => (l.is(c, Spot::Open) || l.is(c, Spot::ForestEdge)) && l.slope[c] <= 10.0 && (40.0..=400.0).contains(&l.road_dist[c]) && l.town_dist[c] >= 200.0,
                    _ => l.sea_dist[c] == 0.0 && (20.0..=100.0).contains(&l.shore_dist[c]),
                })
                .collect();
            cells.shuffle(rng);
            for c in cells {
                if spawns.len() >= n {
                    break;
                }
                let q = l.centre(c);
                let p = [q[0] + rng.gen_range(-0.4..0.4) * l.cell, q[1] + rng.gen_range(-0.4..0.4) * l.cell];
                if own.free(p) {
                    own.add(p);
                    let a = (place == Place::Clearing).then(|| rng.gen_range(0.0..360.0f32).round());
                    spawns.push(EventSpawn { at: p, a, y: ground(p), group: None });
                }
            }
        }
        Place::TownRoad | Place::Yard | Place::Convoy | Place::Police => {
            let mut points: Vec<[f32; 3]> = l
                .roads
                .iter()
                .copied()
                .filter(|r| {
                    let Some(c) = l.cell_of([r[0], r[1]]) else { return false };
                    let td = l.town_dist[c];
                    !l.wet[c] && l.land[c] == 2 && l.slope[c] <= 12.0 && match place {
                        Place::Convoy => td >= 500.0 && l.slope[c] <= 8.0,
                        Place::Police => td <= 100.0,
                        _ => td <= 50.0,
                    }
                })
                .collect();
            points.shuffle(rng);
            for r in points {
                if spawns.len() >= n {
                    break;
                }
                if !own.free([r[0], r[1]]) {
                    continue;
                }
                let spawn = match place {
                    Place::TownRoad | Place::Yard => {
                        // Beside the road, on one side or the other, facing either way.
                        let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                        let off = if place == Place::Yard { rng.gen_range(8.0..14.0) } else { rng.gen_range(3.5..5.0) };
                        let h = r[2].to_radians();
                        let p = [r[0] + h.cos() * off * side, r[1] - h.sin() * off * side];
                        if !parked.free(p) || l.cell_of(p).is_none_or(|c| l.wet[c]) {
                            continue;
                        }
                        parked.add(p);
                        let turn = if rng.gen_bool(0.5) { 0.0 } else { 180.0 };
                        let a = (r[2] + turn + rng.gen_range(-8.0..8.0f32)).rem_euclid(360.0);
                        EventSpawn { at: p, a: Some(a.round()), y: ground(p), group: None }
                    }
                    _ => {
                        let Some(g) = group_along(l, r, place, rng) else { continue };
                        let name = super::unique(format!("{}_{}", if place == Place::Convoy { "Convoy" } else { "Police" }, place_name([r[0], r[1]], &w.keypoints)), names);
                        names.push(name.clone());
                        let at = [r[0], r[1]];
                        EventSpawn { at, a: Some(0.0), y: ground(at), group: Some(g.with_attr("name", name)) }
                    }
                };
                own.add([r[0], r[1]]);
                spawns.push(spawn);
            }
        }
    }
    spawns
}

/// The name of the town nearest to a point, for the names of groups.
fn place_name(p: [f32; 2], keypoints: &[KeyPoint]) -> String {
    super::nearest_place(p, keypoints).map(crate::keypoints::ascii_name).unwrap_or_else(|| "Road".into())
}

/// Points along the road from `start`, `steps` metres apart, turned the way of travel.
fn walk(l: &Layout, start: [f32; 3], steps: &[f32]) -> Option<Vec<[f32; 3]>> {
    let mut out = vec![start];
    let mut cur = start;
    for d in steps {
        let h = cur[2].to_radians();
        let ahead = [cur[0] + h.sin() * d, cur[1] + h.cos() * d];
        let q = l.road_near(ahead, 6.0)?;
        // Road points run either way; keep the way of travel.
        let mut qh = q[2];
        let diff = (qh - cur[2]).rem_euclid(360.0);
        if diff > 90.0 && diff < 270.0 {
            qh += 180.0;
        }
        let turn = (qh - cur[2] + 540.0).rem_euclid(360.0) - 180.0;
        if turn.abs() > 35.0 {
            return None;
        }
        cur = [ahead[0], ahead[1], qh.rem_euclid(360.0)];
        out.push(cur);
    }
    Some(out)
}

/// A `<child>` of a group, offset from the spawn at `origin`.
fn child(class: &str, loot: Option<(i64, i64)>, at: [f32; 2], origin: [f32; 2], a: f32) -> Element {
    let mut c = Element::new("child").with_attr("type", class);
    c = match loot {
        Some((lo, hi)) => c.with_attr("deloot", "1").with_attr("lootmax", hi.to_string()).with_attr("lootmin", lo.to_string()),
        None => c.with_attr("spawnsecondary", "false"),
    };
    let r = |v: f32| fmt_num((v as f64 * 1000.0).round() / 1000.0);
    c.with_attr("x", r(at[0] - origin[0])).with_attr("z", r(at[1] - origin[1])).with_attr("a", r(a.rem_euclid(360.0)))
}

/// A group of wrecks laid along the road from `start`; `None` where the road bends too much.
fn group_along(l: &Layout, start: [f32; 3], place: Place, rng: &mut StdRng) -> Option<Element> {
    let mut start = start;
    if rng.gen_bool(0.5) {
        start[2] = (start[2] + 180.0).rem_euclid(360.0);
    }
    let cars = rng.gen_range(if place == Place::Convoy { 4..=6 } else { 3..=5 });
    // Police situations are closed by a roadblock at each end.
    let ends = if place == Place::Police { 2 } else { 0 };
    let steps: Vec<f32> = (0..cars + ends - 1).map(|_| rng.gen_range(9.0..15.0)).collect();
    let line = walk(l, start, &steps)?;
    let origin = [start[0], start[1]];
    let mut g = Element::new("group");
    let mut decals = Vec::new();
    for (i, p) in line.iter().enumerate() {
        let side = [p[2].to_radians().cos(), -p[2].to_radians().sin()];
        if place == Place::Police && (i == 0 || i == line.len() - 1) {
            let class = if rng.gen_bool(0.5) { "StaticObj_Roadblock_Wood_Long_DE" } else { "StaticObj_Roadblock_Wood_Small_DE" };
            g.push(child(class, None, [p[0], p[1]], origin, p[2] + 90.0 + rng.gen_range(-10.0..10.0)));
            continue;
        }
        let lateral = rng.gen_range(-1.5..1.5f32);
        let at = [p[0] + side[0] * lateral, p[1] + side[1] * lateral];
        // Most stand along the road, some slewed across it as if they had stopped in a hurry.
        let slew = if rng.gen_bool(0.25) { rng.gen_range(40.0..80.0) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 } } else { rng.gen_range(-12.0..12.0) };
        let (class, loot) = match place {
            Place::Convoy => (*MILITARY.choose(rng).unwrap(), (2, 3)),
            // The first car of a police situation is a police car.
            _ if i == ends / 2 => (CIVIL[rng.gen_range(0..2)], (2, 4)),
            _ => {
                let c = *CIVIL.choose(rng).unwrap();
                (c, if c.contains("police") { (2, 4) } else { (2, 2) })
            }
        };
        g.push(child(class, Some(loot), at, origin, p[2] + slew));
        if rng.gen_bool(0.5) {
            let decal = if place == Place::Convoy { "StaticObj_Wreck_Decal_Small2_DE" } else { "StaticObj_Wreck_Decal_Small1_DE" };
            decals.push(child(decal, None, at, origin, rng.gen_range(0.0..360.0)));
        }
    }
    // Decals first, as the game's groups have them, so the wrecks stand over them.
    let wrecks = std::mem::take(&mut g.children);
    for d in decals {
        g.push(d);
    }
    g.children.extend(wrecks);
    Some(g)
}

/// Events the settings ask for that `db/events.xml` (and the other event files) does not have.
pub fn missing(m: &Mission, s: &Settings) -> Vec<&'static str> {
    let have: HashSet<String> = crate::mission::ce::event_names(m).into_iter().map(|n| n.to_ascii_lowercase()).collect();
    EVENTS.iter().filter(|k| s.events.iter().any(|e| e == k.event) && !have.contains(&k.event.to_ascii_lowercase())).map(|k| k.event).collect()
}

/// Writes the spawns of the events `db/events.xml` has into `cfgeventspawns.xml`, and their
/// groups into `cfgeventgroups.xml`. With `replace` the spawns of those events go first, with
/// the groups no other spawn uses.
pub fn apply(m: &mut Mission, list: &[EventPlan], replace: bool, edits: &mut Vec<MissionEdit>) {
    let have: HashSet<String> = crate::mission::ce::event_names(m).into_iter().map(|n| n.to_ascii_lowercase()).collect();
    let list: Vec<&EventPlan> = list.iter().filter(|p| !p.spawns.is_empty() && have.contains(&p.event.to_ascii_lowercase())).collect();
    if list.is_empty() {
        return;
    }
    let file = m.ce_files("eventspawns").into_iter().next().unwrap_or_else(|| "cfgeventspawns.xml".into());
    let is_event = |e: &Element, name: &str| e.name == "event" && e.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(name));
    // Groups the replaced spawns place.
    let mut dropped: HashSet<String> = HashSet::new();
    if replace {
        if let Some(d) = m.xml(&file) {
            for p in &list {
                for e in d.root.elements().filter(|e| is_event(e, &p.event)) {
                    dropped.extend(e.children_named("pos").filter_map(|p| p.attr("group").map(str::to_ascii_lowercase)));
                }
            }
        }
    }
    // Groups that stay, so that the new ones get names of their own.
    let groups_file = m.key("cfgeventgroups.xml").unwrap_or_else(|| "cfgeventgroups.xml".into());
    let kept: Vec<String> = m.xml(&groups_file).map(|d| d.root.children_named("group").filter_map(|g| g.attr("name")).filter(|n| !dropped.contains(&n.to_ascii_lowercase())).map(str::to_string).collect()).unwrap_or_default();
    let mut taken = kept.clone();
    let mut groups: Vec<Element> = Vec::new();
    let mut named: Vec<(&EventPlan, Vec<(EventSpawn, Option<String>)>)> = Vec::new();
    for p in &list {
        let mut v = Vec::new();
        for s in &p.spawns {
            let name = s.group.as_ref().map(|g| {
                let n = super::unique(g.attr("name").unwrap_or("Group").to_string(), &taken);
                taken.push(n.clone());
                let mut g = g.clone();
                g.set_attr("name", n.clone());
                groups.push(g);
                n
            });
            v.push((s.clone(), name));
        }
        named.push((p, v));
    }
    let mut referenced: HashSet<String> = HashSet::new();
    edits.push(file_edit(m, &file.clone(), |m| {
        let d = m.ensure_xml(&file, "eventposdef");
        for (kind, spawns) in &named {
            let at = match d.root.children.iter().position(|n| matches!(n, Node::Element(e) if is_event(e, &kind.event))) {
                Some(i) => i,
                None => {
                    let mut e = Element::new("event").with_attr("name", kind.event.clone());
                    if let Some((smin, smax, dmin, dmax, r)) = kind.zone {
                        e.push(Element::new("zone").with_attr("smin", smin.to_string()).with_attr("smax", smax.to_string()).with_attr("dmin", dmin.to_string()).with_attr("dmax", dmax.to_string()).with_attr("r", fmt_num(r as f64)));
                    }
                    d.root.push(e);
                    d.root.children.len() - 1
                }
            };
            let Node::Element(e) = &mut d.root.children[at] else { continue };
            if replace {
                e.retain_elements(|c| c.name != "pos");
            }
            for (s, group) in spawns {
                let r = |v: f32| fmt_num((v as f64 * 1000.0).round() / 1000.0);
                let mut p = Element::new("pos").with_attr("x", r(s.at[0])).with_attr("z", r(s.at[1]));
                if let Some(a) = s.a {
                    p = p.with_attr("a", r(a));
                }
                if let Some(g) = group {
                    p = p.with_attr("y", r(s.y)).with_attr("group", g.clone());
                }
                e.push(p);
            }
        }
        for e in d.root.children_named("event") {
            referenced.extend(e.children_named("pos").filter_map(|p| p.attr("group").map(str::to_ascii_lowercase)));
        }
    }));
    let orphans: HashSet<String> = dropped.difference(&referenced).cloned().collect();
    if groups.is_empty() && orphans.is_empty() {
        return;
    }
    edits.push(file_edit(m, &groups_file.clone(), |m| {
        let d = m.ensure_xml(&groups_file, "eventgroupdef");
        d.root.retain_elements(|g| g.name != "group" || !g.attr("name").is_some_and(|n| orphans.contains(&n.to_ascii_lowercase())));
        for g in groups {
            d.root.push(g);
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight road from west to east at z = 2000 across the map of [`super::super::tests`],
    /// through its village, and one north to south through the forest.
    fn with_roads(mut l: Layout) -> Layout {
        let mut roads = Vec::new();
        for i in 0..400 {
            roads.push([i as f32 * 10.0, 1100.0, 90.0]);
            roads.push([1000.0, 600.0 + i as f32 * 8.0, 0.0]);
        }
        let n = l.cols * l.rows;
        roads.retain(|r| l.cell_of([r[0], r[1]]).is_some());
        roads.sort_by_key(|r| l.cell_of([r[0], r[1]]).unwrap());
        let mut at = vec![0u32; n + 1];
        for r in &roads {
            at[l.cell_of([r[0], r[1]]).unwrap() + 1] += 1;
        }
        for c in 0..n {
            at[c + 1] += at[c];
        }
        let has: Vec<bool> = (0..n).map(|c| at[c + 1] > at[c]).collect();
        l.road_dist = crate::analysis::distance_field(&has, l.cols, l.rows, l.cell);
        let land: Vec<bool> = (0..n).map(|c| l.sea_dist[c] > 0.0).collect();
        l.shore_dist = crate::analysis::distance_field(&land, l.cols, l.rows, l.cell);
        l.roads = roads;
        l.road_at = at;
        l
    }

    #[test]
    fn events_go_where_the_game_puts_them() {
        let l = with_roads(super::super::tests::layout());
        let mut w = World::new(crate::world::WorldMeta::new("T", 100, 40.0), 0.0);
        w.meta.sea_level = -100.0;
        let s = Settings { event_density: 5.0, vehicle_density: 5.0, ..Default::default() };
        let plan = plan(&w, &l, &s);
        let of = |e: &str| plan.iter().find(|p| p.event == e).map(|p| p.spawns.clone()).unwrap_or_default();
        let heli = of("StaticHeliCrash");
        assert!(!heli.is_empty());
        for h in &heli {
            let c = l.cell_of(h.at).unwrap();
            assert!(l.trees[c] < 100.0 && l.road_dist[c] >= 40.0, "{h:?}");
        }
        let cars = of("VehicleCivilianSedan");
        assert!(!cars.is_empty());
        for c in &cars {
            // At the road through the village, beside it and along it.
            assert!((c.at[1] - 1100.0).abs() < 6.0 && (1700.0..2300.0).contains(&c.at[0]), "{c:?}");
            let a = c.a.unwrap().rem_euclid(180.0);
            assert!((a - 90.0).abs() <= 9.0, "{c:?}");
        }
        for b in of("VehicleBoat") {
            assert!(b.at[1] < 500.0 && b.a.is_none(), "{b:?}");
        }
        let convoys = of("StaticMilitaryConvoy");
        assert!(!convoys.is_empty());
        for cv in &convoys {
            let g = cv.group.as_ref().unwrap();
            assert!(g.attr("name").unwrap().starts_with("Convoy_"));
            let wrecks: Vec<&Element> = g.children_named("child").filter(|c| c.attr("deloot").is_some()).collect();
            assert!((4..=6).contains(&wrecks.len()));
            // Along one of the straight roads, away from the village.
            let xs: Vec<f32> = g.children_named("child").map(|c| c.attr_f32("x").unwrap()).collect();
            let zs: Vec<f32> = g.children_named("child").map(|c| c.attr_f32("z").unwrap()).collect();
            assert!(xs.iter().all(|x| x.abs() < 3.0) || zs.iter().all(|z| z.abs() < 3.0), "{xs:?} {zs:?}");
            assert!(l.town_dist[l.cell_of(cv.at).unwrap()] >= 500.0);
        }
    }

    #[test]
    fn spawns_and_groups_go_into_the_mission() {
        let l = with_roads(super::super::tests::layout());
        let w = World::new(crate::world::WorldMeta::new("T", 100, 40.0), 0.0);
        let s = Settings { event_density: 5.0, vehicle_density: 3.0, ..Default::default() };
        let plan = plan(&w, &l, &s);
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 100, 40.0));
        // A blank mission has no events: nothing is written, and they are reported.
        let mut edits = Vec::new();
        apply(&mut m, &plan, true, &mut edits);
        assert!(edits.is_empty());
        assert!(missing(&m, &s).contains(&"StaticHeliCrash"));
        let events = m.ce_files("events")[0].clone();
        let d = m.xml_mut(&events).unwrap();
        for e in ["StaticHeliCrash", "StaticMilitaryConvoy", "VehicleCivilianSedan"] {
            d.root.push(Element::new("event").with_attr("name", e));
        }
        assert_eq!(missing(&m, &s).len(), EVENTS.len() - 3);
        // An old convoy with a group of its own, which the new ones replace.
        m.put("cfgeventgroups.xml", crate::mission::FileData::Xml(crate::mission::xml::parse_str(r#"<eventgroupdef><group name="Old"><child type="X" x="0" z="0" a="0"/></group><group name="Train"/></eventgroupdef>"#).unwrap()));
        m.put("cfgeventspawns.xml", crate::mission::FileData::Xml(crate::mission::xml::parse_str(r#"<eventposdef><event name="StaticMilitaryConvoy"><zone smin="0" smax="0" dmin="1" dmax="1" r="20"/><pos x="1" z="1" a="0" y="5" group="Old"/></event><event name="StaticTrain"><pos x="2" z="2" a="0" y="5" group="Train"/></event></eventposdef>"#).unwrap()));
        let mut edits = Vec::new();
        apply(&mut m, &plan, true, &mut edits);
        assert_eq!(edits.len(), 2);
        let sp = m.xml("cfgeventspawns.xml").unwrap();
        let ev = |n: &str| sp.root.children_named("event").find(|e| e.attr("name") == Some(n)).unwrap().clone();
        let convoy = ev("StaticMilitaryConvoy");
        assert_eq!(convoy.children_named("zone").count(), 1);
        assert!(convoy.children_named("pos").all(|p| p.attr("group").is_some_and(|g| g.starts_with("Convoy_")) && p.attr("y").is_some()));
        assert!(ev("StaticHeliCrash").child("zone").is_some());
        assert!(sp.root.children_named("event").all(|e| e.attr("name") != Some("VehicleBoat")));
        let groups: Vec<String> = m.xml("cfgeventgroups.xml").unwrap().root.children_named("group").filter_map(|g| g.attr("name").map(str::to_string)).collect();
        assert!(!groups.contains(&"Old".to_string()), "{groups:?}");
        assert!(groups.contains(&"Train".to_string()));
        assert_eq!(groups.len(), 1 + convoy.children_named("pos").count());
        assert!(crate::mission::validate::check(&m, Some(4000.0)).iter().all(|i| i.level != crate::mission::validate::Level::Error), "{:?}", crate::mission::validate::check(&m, Some(4000.0)));
    }

    #[test]
    fn events_of_the_mission_go_where_they_are_told() {
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 100, 40.0));
        let events = m.ce_files("events")[0].clone();
        let d = m.xml_mut(&events).unwrap();
        let event = |name: &str, position: &str, nominal: i64| {
            Element::new("event").with_child(Element::new("nominal").with_text(nominal.to_string())).with_child(Element::new("position").with_text(position)).with_attr("name", name)
        };
        d.root.push(event("StaticAmbulance", "fixed", 10));
        d.root.push(event("StaticBoatFishing", "fixed", 15));
        d.root.push(event("StaticBonfire", "fixed", 12));
        d.root.push(event("StaticHeliCrash", "fixed", 3));
        d.root.push(event("AnimalReindeer", "fixed", 6));
        d.root.push(event("InfectedCity", "fixed", 6));
        d.root.push(event("ItemPlanksAnywhere", "player", 5));
        m.put("cfgeventspawns.xml", crate::mission::FileData::Xml(crate::mission::xml::parse_str(r#"<eventposdef><event name="StaticBonfire"><pos x="1" z="1"/><pos x="2" z="2"/></event></eventposdef>"#).unwrap()));
        let own = own_events(&m);
        let names: Vec<&str> = own.iter().map(|o| o.event.as_str()).collect();
        assert_eq!(names, ["StaticAmbulance", "StaticBoatFishing", "StaticBonfire"]);
        assert_eq!(own[0].place, Some(Place::TownRoad));
        assert_eq!(own[0].count, 60);
        assert_eq!(own[1].place, Some(Place::Shore));
        // No guess for a bonfire; its count is the spawns the mission has.
        assert_eq!((own[2].place, own[2].count), (None, 2));

        let l = with_roads(super::super::tests::layout());
        let w = World::new(crate::world::WorldMeta::new("T", 100, 40.0), 0.0);
        let mut s = Settings { events: vec!["StaticAmbulance".into(), "StaticBonfire".into()], own_events: own, ..Default::default() };
        s.own_events[2].place = Some(Place::Clearing);
        let plan = plan(&w, &l, &s);
        let of = |e: &str| plan.iter().find(|p| p.event == e).map(|p| p.spawns.clone()).unwrap_or_default();
        assert!(!of("StaticAmbulance").is_empty());
        for c in of("StaticAmbulance") {
            assert!((c.at[1] - 1100.0).abs() < 6.0, "{c:?}");
        }
        assert!(!of("StaticBonfire").is_empty() && of("StaticBonfire").len() <= 2);
        assert!(of("StaticBoatFishing").is_empty(), "not ticked");
        let mut edits = Vec::new();
        apply(&mut m, &plan, true, &mut edits);
        let sp = m.xml("cfgeventspawns.xml").unwrap();
        let bonfire = sp.root.children_named("event").find(|e| e.attr("name") == Some("StaticBonfire")).unwrap();
        assert!(bonfire.children_named("pos").all(|p| p.attr_f32("x").unwrap() > 2.0), "the old spawns are replaced");
    }
}
