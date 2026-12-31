//! The road network of a map: which places are joined by which roads.
//!
//! It works in two steps. The first lays the network out on a coarse grid ([`corridor`]): the
//! shortest net that joins every place, main roads between towns first, then local roads to the
//! villages and tracks to the hamlets, and further roads where the way round would be too long.
//! A road runs along those laid before it wherever that is no great detour, so roads meet and
//! run on together as they do on the game's maps. This takes a moment and is what the editor
//! draws over the map.
//!
//! The second step ([`build`]) searches the way of each road across the land within its grade
//! and curves, with the search single roads are found with, and lays it as a generated road or
//! from the road parts of the game. [`store`] puts the result on the map.
//!
//! A motorway, where one is wanted, is laid out before all others: from one edge of the map to
//! another, past the towns and not through them. No other road crosses it but at the places kept
//! for that ([`Crossing`]): viaducts, and interchanges near the towns. Roads lead to the foot of
//! one as they lead to a town, so nothing else has to know about motorways.
//!
//! What is changed by hand is kept as places on the map ([`RoadEdit`]), not as numbers of roads,
//! since those change with the settings: a road left out never moves the others.
use crate::library::GeneratorKind;
use crate::places::Standing;
use crate::road_net::{bridge::Bridge, motorway::{self, Make}, tunnel::Tunnel, viaduct::{self, Under}};
use crate::terrain::Heightmap;
use crate::town::TownSize;
use crate::world::World;
use crate::Job;
use anyhow::Result;
use serde::{Deserialize, Serialize};

pub mod build;
pub mod corridor;
pub mod store;
#[cfg(test)]
mod tests;

/// The kinds of roads, from the biggest down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RoadClass {
    Motorway,
    Main,
    #[default]
    Local,
    Field,
}

impl RoadClass {
    pub const ALL: [RoadClass; 4] = [RoadClass::Motorway, RoadClass::Main, RoadClass::Local, RoadClass::Field];
    /// Those between places, which a single road can be made.
    pub const ROADS: [RoadClass; 3] = [RoadClass::Main, RoadClass::Local, RoadClass::Field];

    pub fn name(self) -> &'static str {
        match self {
            RoadClass::Motorway => "Motorway",
            RoadClass::Main => "Main road",
            RoadClass::Local => "Local road",
            RoadClass::Field => "Track",
        }
    }
}

/// How the roads of one class are made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoadKind {
    pub on: bool,
    /// Made of the road parts of the game instead of generated.
    pub game_parts: bool,
    /// Road type, as the game's part names have it: `asf2`, `grav`...
    pub family: String,
    /// Steepest climb, in percent.
    pub max_grade: f32,
    /// Tightest curve, in metres.
    pub min_radius: f32,
    /// How deep the road may be cut into the land and how high it may be built up, in metres.
    pub earthworks: f32,
    /// Longest bridge, in metres; 0 for none.
    pub bridge: f32,
    /// Longest tunnel, in metres; 0 for none. Tunnels are always generated.
    pub tunnel: f32,
}

impl Default for RoadKind {
    fn default() -> Self {
        RoadKind::of(RoadClass::Local)
    }
}

impl RoadKind {
    pub fn of(class: RoadClass) -> RoadKind {
        let kind = |family: &str, max_grade, min_radius, earthworks, bridge, tunnel| RoadKind { on: true, game_parts: false, family: family.into(), max_grade, min_radius, earthworks, bridge, tunnel };
        match class {
            RoadClass::Motorway => RoadKind { on: false, ..kind(motorway::FAMILY, 5.0, 250.0, 12.0, 500.0, 600.0) },
            RoadClass::Main => kind("asf2", 8.0, 60.0, 4.0, 150.0, 400.0),
            RoadClass::Local => kind("asf3", 11.0, 35.0, 2.5, 80.0, 0.0),
            RoadClass::Field => kind("grav", 15.0, 20.0, 1.5, 30.0, 0.0),
        }
    }
}

/// A road changed by hand: the one that runs past `at`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoadEdit {
    pub at: [f32; 2],
    /// Left out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// Made as a road of another class.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<RoadClass>,
}

/// How far, in metres, a road may lie from the place of an edit that means it.
const NEAR: f32 = 150.0;

/// A road drawn by hand from one point to another. The way between them is searched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AddedRoad {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub class: RoadClass,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoadsGen {
    pub motorway: RoadKind,
    /// How its carriageways stand.
    pub carriageways: Make,
    /// Towns this big or bigger have an interchange on it.
    pub interchanges: TownSize,
    pub main: RoadKind,
    pub local: RoadKind,
    pub field: RoadKind,
    /// Another road joins two places when the way round is longer than this many times the
    /// straight line.
    pub detour: f32,
    /// How many roads leave the map at its edges.
    pub exits: u32,
    /// How much roads run along one another instead of going straight, 0..1.
    pub together: f32,
    /// How generated bridges are made.
    pub bridge: Bridge,
    /// How tunnels are made.
    pub tunnel: Tunnel,
    /// Roads of game parts cross on the bridges of the game instead of generated ones.
    pub game_bridges: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<RoadEdit>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<AddedRoad>,
}

impl Default for RoadsGen {
    fn default() -> Self {
        Self { motorway: RoadKind::of(RoadClass::Motorway), carriageways: Make::default(), interchanges: TownSize::SmallTown, main: RoadKind::of(RoadClass::Main), local: RoadKind::of(RoadClass::Local), field: RoadKind::of(RoadClass::Field), detour: 1.8, exits: 2, together: 0.6, bridge: Bridge::default(), tunnel: Tunnel::default(), game_bridges: false, edits: Vec::new(), added: Vec::new() }
    }
}

impl RoadsGen {
    pub fn kind(&self, class: RoadClass) -> &RoadKind {
        match class {
            RoadClass::Motorway => &self.motorway,
            RoadClass::Main => &self.main,
            RoadClass::Local => &self.local,
            RoadClass::Field => &self.field,
        }
    }

    pub fn kind_mut(&mut self, class: RoadClass) -> &mut RoadKind {
        match class {
            RoadClass::Motorway => &mut self.motorway,
            RoadClass::Main => &mut self.main,
            RoadClass::Local => &mut self.local,
            RoadClass::Field => &mut self.field,
        }
    }

    /// The edit that means the road `line`.
    pub fn edit_of(&self, line: &[[f32; 2]]) -> Option<usize> {
        self.edits.iter().enumerate().filter_map(|(k, e)| Some((k, crate::gen::nearest_along(line, e.at)?.0))).filter(|e| e.1 <= NEAR).min_by(|a, b| a.1.total_cmp(&b.1)).map(|e| e.0)
    }

    /// Changes the road `line` with `f`; an edit that changes nothing is dropped.
    pub fn edit(&mut self, line: &[[f32; 2]], f: impl FnOnce(&mut RoadEdit)) {
        let mut e = self.edit_of(line).map(|k| self.edits.remove(k)).unwrap_or_default();
        e.at = crate::gen::point_along(line, line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>() * 0.5);
        f(&mut e);
        if e.off || e.class.is_some() {
            self.edits.push(e);
        }
    }
}

/// A place roads lead to.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub name: String,
    pub pos: [f32; 2],
    pub radius: f32,
    /// `None` for a point where a road leaves the map.
    pub size: Option<TownSize>,
}

/// Where a road begins or ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// In a place, by its number in [`Plan::stops`].
    Stop(usize),
    /// On a road of the network, by its number in [`Plan::roads`].
    Road(usize),
    /// On a road that was on the map before, by its number in [`Survey::roads`].
    Standing(usize),
    /// Nowhere: a road drawn by hand that ends in the open.
    Open,
}

/// A road of the network, from one place or junction to the next.
#[derive(Clone, Debug, PartialEq)]
pub struct Road {
    pub class: RoadClass,
    /// About where it runs.
    pub line: Vec<[f32; 2]>,
    pub ends: [End; 2],
    /// Left out by hand, or its class is switched off.
    pub off: bool,
    /// Drawn by hand: its number in [`RoadsGen::added`].
    pub added: Option<usize>,
    /// About where it runs through hills, from metre to metre along its line.
    pub tunnels: Vec<[f32; 2]>,
    /// The way over a motorway: its number in [`Plan::crossings`].
    pub over: Option<usize>,
}

impl Road {
    pub fn length(&self) -> f32 {
        self.line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum()
    }
}

/// Where roads go over a motorway.
#[derive(Clone, Debug, PartialEq)]
pub struct Crossing {
    /// About where, on the motorway.
    pub at: [f32; 2],
    /// Its two feet, by their numbers in [`Plan::stops`].
    pub feet: [usize; 2],
    /// Slip roads join the two.
    pub interchange: bool,
}

/// The network as laid out on the coarse grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub stops: Vec<Stop>,
    pub roads: Vec<Road>,
    pub crossings: Vec<Crossing>,
    /// Places no road can reach.
    pub cut_off: Vec<usize>,
}

impl Plan {
    /// The crossing the stop with this number is a foot of.
    pub fn crossing_at(&self, stop: usize) -> Option<&Crossing> {
        self.crossings.iter().find(|c| c.feet.contains(&stop))
    }
}

/// A road on the map that the generator did not make.
#[derive(Clone, Debug)]
pub struct Known {
    pub line: Vec<[f32; 2]>,
    /// Of generated roads, not of game parts.
    pub generated: bool,
    pub half: f32,
}

/// What the network has to know about a map, for working on another thread.
pub struct Survey {
    /// The land without what the generator levelled for its roads before.
    pub height: Heightmap,
    pub sea: f32,
    pub stops: Vec<Stop>,
    pub roads: Vec<Known>,
    /// The middles of the motorways there are, which are none of those roads, and their
    /// carriageways on the ground.
    pub motorways: Vec<Vec<[f32; 2]>>,
    pub under: Vec<Under>,
    /// The generated roads among them.
    pub net: crate::road_net::RoadNet,
    pub water: crate::gen::InlandWater,
    /// The middle and half size of each building.
    pub buildings: Vec<([f32; 2], f32)>,
    /// Optional shape polygons restricting the planner scope; empty means whole map.
    pub area: Vec<Vec<[f32; 2]>>,
    /// When `area` is non-empty, allow connecting to nearby existing roads outside the border.
    pub connect_outside: bool,
}

impl Survey {
    /// The map as it is without the roads of generator `id`.
    pub fn of(w: &World, db: &crate::model_info::ModelDb, id: Option<u64>) -> Survey {
        let own = id.map(|id| crate::owned::own(w, id)).unwrap_or_default();
        let mut net = w.road_net.clone();
        own.net_roads.iter().for_each(|e| net.remove_edge(*e));
        let mut height = id.map_or_else(|| w.height.clone(), |id| w.land_without(&crate::owned::own_modifiers(w, id)));
        if id.is_some() {
            let beds = crate::road_net::bed::beds_with(&net, &w.custom_roads, &height);
            let all = height.full_rect();
            crate::road_net::bed::apply(&mut height, &beds, all);
        }
        let track = |f: &str| dayz_road_tool::rails::is_track_family(f) || crate::road_net::rail::is_rail(f);
        let half = |f: &str| crate::road_net::RoadStyle::of_world(None, &w.custom_roads, &[], f).width * 0.5;
        let classic = w.routes.iter().filter(|r| !own.routes.contains(&r.id) && r.motorway.is_none() && r.centerline.len() > 1 && !track(&r.family)).map(|r| Known { line: r.centerline.clone(), generated: false, half: half(&r.family) });
        let fast = |r: &crate::road_net::WholeRoad| net.edge(r.id).is_some_and(|e| e.motorway.is_some());
        let made = net.whole_roads().into_iter().filter(|r| r.line.len() > 1 && !track(&r.family) && !fast(r)).map(|r| Known { line: r.line, generated: true, half: half(&r.family) });
        let area = id
            .and_then(|id| w.generators.iter().find(|g| g.id == id))
            .map(|g| crate::planner::target_polygons(w, &g.target))
            .unwrap_or_default();
        let connect_outside = w.meta.planner.as_ref().map_or(true, |p| p.general.connect_outside);
        let mut roads: Vec<Known> = classic.chain(made).collect();
        if !area.is_empty() && !connect_outside {
            roads.retain(|r| r.line.iter().any(|p| crate::planner::in_polygons(&area, *p)));
        }
        let mut motorways = viaduct::middles(&net, &Default::default());
        let mut under = viaduct::motorways(&net, &Default::default());
        for r in w.routes.iter().filter(|r| r.motorway.is_some() && !own.routes.contains(&r.id)) {
            motorways.push(r.centerline.clone());
            under.extend(viaduct::carriageways(r, half(&r.family)));
        }
        let mine: std::collections::HashSet<u32> = own.objects.iter().copied().collect();
        let buildings = w.objects.iter().filter(|(i, _)| !mine.contains(i)).filter_map(|(_, o)| {
            let path = w.objects.model_path(o);
            let i = db.get(path);
            (i.known && crate::check::is_house(path, &i)).then(|| ([o.x, o.z], (i.max[0] - i.min[0]).max(i.max[2] - i.min[2]) * 0.5 * o.scale))
        }).collect();
        let stops = crate::places::everywhere(w)
            .into_iter()
            .filter(|st| crate::planner::in_polygons(&area, st.pos))
            .map(|Standing { name, pos, radius, size }| Stop { name, pos, radius, size: Some(size) })
            .collect();
        Survey { height, sea: w.meta.sea_level, stops, roads, motorways, under, net, water: crate::gen::InlandWater::of(w, db), buildings, area, connect_outside }
    }
}

/// A number that changes with everything the layout of generator `id` depends on: its settings
/// and the map, but not what it made itself nor the roads changed by hand.
pub fn layout_key(w: &World, id: u64, g: &RoadsGen) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut point = |p: &[f32]| p.iter().for_each(|v| v.to_bits().hash(&mut h));
    for s in crate::places::everywhere(w) {
        point(&[s.pos[0], s.pos[1], s.radius, s.size as usize as f32]);
    }
    point(&[w.meta.sea_level, w.meta.size_m()]);
    let heights = &w.base.data;
    heights.iter().step_by((heights.len() / 8192).max(1)).for_each(|v| point(&[*v]));
    let own = crate::owned::own(w, id);
    for r in w.routes.iter().filter(|r| !own.routes.contains(&r.id)) {
        r.points.iter().for_each(|p| point(p));
    }
    for e in w.road_net.edges.iter().filter(|e| !own.net_roads.contains(&e.id)) {
        [e.a, e.b].iter().filter_map(|n| w.road_net.node(*n)).for_each(|n| point(&n.pos));
    }
    let digs = crate::owned::own_modifiers(w, id);
    for m in w.modifiers.iter().filter(|m| m.enabled && !digs.contains(&m.id)) {
        point(&[m.x, m.z, m.yaw, m.amount, m.falloff, m.target.unwrap_or(f32::MIN)]);
    }
    let water: usize = w.generators.iter().map(|g| g.ponds.len() + g.courses.len()).sum();
    let (removed, made) = w.generators.iter().find(|x| x.id == id).map_or((0, 0), |x| (x.removed.len(), own.objects.len()));
    (id, water, (w.objects.len() + removed).saturating_sub(made)).hash(&mut h);
    if let Some(g_inst) = w.generators.iter().find(|x| x.id == id) {
        let area = crate::planner::target_polygons(w, &g_inst.target);
        for poly in &area {
            poly.len().hash(&mut h);
            for p in poly {
                p[0].to_bits().hash(&mut h);
                p[1].to_bits().hash(&mut h);
            }
        }
    }
    w.meta.planner.as_ref().map_or(true, |p| p.general.connect_outside).hash(&mut h);
    let kind = |k: &RoadKind| (k.max_grade, k.bridge, k.tunnel);
    serde_json::to_string(&(RoadClass::ALL.map(|c| kind(g.kind(c))), g.detour, g.exits, g.together, &g.added, g.motorway.on, g.interchanges)).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// Lays the network out on the coarse grid.
pub fn plan(s: &Survey, g: &RoadsGen, job: &Job) -> Result<Plan> {
    Ok(edited(lay_out(s, g, job)?, g))
}

/// [`plan`] without the changes made to its roads by hand.
pub fn lay_out(s: &Survey, g: &RoadsGen, job: &Job) -> Result<Plan> {
    corridor::lay_out(s, g, job)
}

/// The layout with what was changed by hand, on roads that are where they would be without it.
pub fn edited(mut plan: Plan, g: &RoadsGen) -> Plan {
    for e in &g.edits {
        let near = |r: &Road| crate::gen::nearest_along(&r.line, e.at).map_or(f32::MAX, |n| n.0);
        let Some(r) = plan.roads.iter_mut().filter(|r| r.class != RoadClass::Motorway && r.over.is_none()).min_by(|a, b| near(a).total_cmp(&near(b))).filter(|r| near(r) <= NEAR) else { continue };
        r.off |= e.off;
        r.class = e.class.unwrap_or(r.class);
    }
    for r in &mut plan.roads {
        r.off |= !g.kind(r.class).on;
    }
    plan
}

/// The settings of the generator `id` of a map.
pub fn gen_of(w: &World, id: u64) -> Option<&RoadsGen> {
    match &w.generators.iter().find(|g| g.id == id)?.kind {
        GeneratorKind::Roads(g) => Some(g),
        _ => None,
    }
}
