//! The railway network of a map: tracks joining chosen settlements (and map edges where
//! reachable), with stations whose size matches each settlement.
//!
//! It works in two steps, like [`crate::road_plan`]. The first lays out the network on a coarse
//! grid ([`corridor`]): joining the chosen settlements (by type or explicit list) and optional
//! exits at reachable map borders, sharing corridors where that avoids detours. This runs in the
//! background for the editor overlay.
//!
//! The second step ([`build`]) chains collinear corridors through stops so tracks pass smoothly
//! past stations, searches the way of each chain across the terrain within railway grade and curve
//! limits, builds generated 3D tracks (or game `Rail_Track*` parts), places size-appropriate
//! stations ([`stations`]) and line-side details (signals, telegraph poles, crossing barriers).
//! [`store`] puts the result on the map with full undo support.
use crate::library::GeneratorKind;
use crate::places::Standing;
use crate::road_net::{bridge::Bridge, rail::Rail, tunnel::Tunnel, RoadNet, RoadStyle};
use crate::terrain::Heightmap;
use crate::town::TownSize;
use crate::world::World;
use crate::Job;
use anyhow::Result;
use serde::{Deserialize, Serialize};

pub mod build;
pub mod corridor;
pub mod stations;
pub mod store;
#[cfg(test)]
mod tests;

/// How the railway planner picks which settlements tracks should serve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RailStopMode {
    /// Serve every settlement whose size is switched on.
    #[default]
    ByType,
    /// Serve only settlements explicitly checked in `selected_places`.
    CustomList,
}

impl RailStopMode {
    pub const ALL: [RailStopMode; 2] = [RailStopMode::ByType, RailStopMode::CustomList];

    pub fn name(self) -> &'static str {
        match self {
            RailStopMode::ByType => "By settlement type",
            RailStopMode::CustomList => "Selected from list",
        }
    }
}

/// Vanilla DayZ railway model paths used for stations, platforms, freight yards and line details.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RailStationModels {
    pub station_big: String,
    pub station_small: String,
    pub warehouse: String,
    pub ramp: String,
    pub platform_start: String,
    pub platform_segment: String,
    pub platform_cross: String,
    pub signal: String,
    pub pole: String,
    pub crossing_barrier: String,
    pub buffer_stop: String,
}

impl Default for RailStationModels {
    fn default() -> Self {
        Self {
            station_big: r"dz\structures\rail\houses\rail_station_big.p3d".into(),
            station_small: r"dz\structures\rail\houses\rail_station_small.p3d".into(),
            warehouse: r"dz\structures\rail\houses\rail_warehouse_small.p3d".into(),
            ramp: r"dz\structures\rail\misc\rail_concreteramp.p3d".into(),
            platform_start: r"dz\structures\rail\misc\rail_platform_start.p3d".into(),
            platform_segment: r"dz\structures\rail\misc\rail_platform_segment.p3d".into(),
            platform_cross: r"dz\structures\rail\misc\rail_platform_cross.p3d".into(),
            signal: r"dz\structures\rail\misc\rail_signals.p3d".into(),
            pole: r"dz\structures\rail\misc\rail_polet.p3d".into(),
            crossing_barrier: r"dz\structures\rail\misc\rail_crossing_barrier.p3d".into(),
            buffer_stop: r"dz\structures\rail\misc\rail_linebreak_concrete.p3d".into(),
        }
    }
}

/// Station, siding and line-side detail settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RailStationConfig {
    pub enabled: bool,
    /// Place a small halt platform at served hamlets.
    pub hamlet_stations: bool,
    /// Platform length in metres for each settlement type.
    pub village_platform_m: f32,
    pub town_platform_m: f32,
    pub city_platform_m: f32,
    /// Distance from track centreline to station building centre, m.
    pub station_offset_m: f32,
    /// Distance from track centreline to platform edge/line, m.
    pub platform_offset_m: f32,
    /// Add freight warehouses and concrete loading ramps at small towns and cities.
    pub warehouses: bool,
    /// Add a parallel freight/passing siding with buffer stops at cities.
    pub sidings: bool,
    /// Place railway signals at stations and along open track.
    pub signals: bool,
    /// Interval between open-line signals, m; 0 places station signals only.
    pub signal_spacing_m: f32,
    /// Place telegraph poles along open track.
    pub poles: bool,
    /// Interval between telegraph poles, m.
    pub pole_spacing_m: f32,
    /// Place crossing barriers where railways cross roads.
    pub crossings: bool,
    /// Smoothly level the ground under station buildings and platforms.
    pub flatten_pad: bool,
    pub models: RailStationModels,
}

impl Default for RailStationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            hamlet_stations: true,
            village_platform_m: 40.0,
            town_platform_m: 70.0,
            city_platform_m: 110.0,
            station_offset_m: 13.5,
            platform_offset_m: 3.8,
            warehouses: true,
            sidings: true,
            signals: true,
            signal_spacing_m: 900.0,
            poles: true,
            pole_spacing_m: 50.0,
            crossings: true,
            flatten_pad: true,
            models: RailStationModels::default(),
        }
    }
}

/// A railway line changed by hand: the one passing nearest `at`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RailEdit {
    pub at: [f32; 2],
    /// Left out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// How far, in metres, a line may lie from an edit that means it.
const NEAR: f32 = 180.0;

/// A railway line drawn by hand from one point to another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AddedRail {
    pub from: [f32; 2],
    pub to: [f32; 2],
}

/// Settings for the railway planner generator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RailwaysGen {
    /// Whether stops are selected by settlement type or by an explicit list.
    pub stop_mode: RailStopMode,
    pub cities: bool,
    pub towns: bool,
    pub villages: bool,
    pub hamlets: bool,
    /// Explicit settlement names when `stop_mode == RailStopMode::CustomList`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub selected_places: Vec<String>,
    /// Route through the centre of each settlement instead of skirting its edge.
    pub through_center: bool,
    /// Try to extend the railway network out to reachable map edges.
    pub to_edges: bool,
    /// How many map-edge exits to target when `to_edges` is on.
    pub exits: u32,
    /// Lay vanilla DayZ `Rail_Track*` P3D parts instead of generated 3D tracks.
    pub game_parts: bool,
    /// Track family (`Rail_Track`, `Rail_TrackE`, `Rail_TrackSmall`).
    pub family: String,
    /// Visual and dimensional customization for generated tracks.
    pub rail: Rail,
    /// Steepest climb, in percent.
    pub max_grade: f32,
    /// Tightest curve radius, in metres.
    pub min_radius: f32,
    /// Maximum cut and fill depth, in metres.
    pub earthworks: f32,
    /// Longest bridge, in metres; 0 for none.
    pub bridge: f32,
    /// Longest tunnel, in metres; 0 for none.
    pub tunnel: f32,
    /// Add a shortcut line when the detour ratio exceeds this value.
    pub detour: f32,
    /// How strongly lines share existing rail corridors, 0..1.
    pub together: f32,
    /// Extra penalty for routing along existing roads, 0..1.
    pub avoid_roads: f32,
    /// Style of generated bridges.
    pub bridge_style: Bridge,
    /// Style of generated tunnels.
    pub tunnel_style: Tunnel,
    /// Use vanilla railway bridge models when laying game parts.
    pub game_bridges: bool,
    /// Station, siding, signal, pole and crossing settings.
    pub stations: RailStationConfig,
    /// Manual edits leaving lines out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<RailEdit>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<AddedRail>,
    /// Dragged stop/station positions keyed by settlement name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stop_moves: Vec<(String, [f32; 2])>,
}

impl Default for RailwaysGen {
    fn default() -> Self {
        Self {
            stop_mode: RailStopMode::ByType,
            cities: true,
            towns: true,
            villages: false,
            hamlets: false,
            selected_places: Vec::new(),
            through_center: false,
            to_edges: true,
            exits: 2,
            game_parts: false,
            family: "Rail_Track".into(),
            rail: Rail::for_family("Rail_Track"),
            max_grade: 4.5,
            min_radius: 120.0,
            earthworks: 3.5,
            bridge: 250.0,
            tunnel: 500.0,
            detour: 2.2,
            together: 0.75,
            avoid_roads: 0.5,
            bridge_style: Bridge::default(),
            tunnel_style: Tunnel::default(),
            game_bridges: false,
            stations: RailStationConfig::default(),
            edits: Vec::new(),
            added: Vec::new(),
            stop_moves: Vec::new(),
        }
    }
}

impl RailwaysGen {
    /// Whether the settlement with `name` and `size` should be served by the railway.
    pub fn matches_place(&self, name: &str, size: TownSize) -> bool {
        match self.stop_mode {
            RailStopMode::ByType => match size {
                TownSize::City => self.cities,
                TownSize::SmallTown => self.towns,
                TownSize::Village => self.villages,
                TownSize::Hamlet => self.hamlets,
            },
            RailStopMode::CustomList => self.selected_places.iter().any(|n| n.eq_ignore_ascii_case(name)),
        }
    }

    /// Whether a station should be built at a served settlement of `size`.
    pub fn wants_station(&self, size: TownSize) -> bool {
        self.stations.enabled && (size != TownSize::Hamlet || self.stations.hamlet_stations)
    }

    /// The edit that means the railway `line`.
    pub fn edit_of(&self, line: &[[f32; 2]]) -> Option<usize> {
        self.edits
            .iter()
            .enumerate()
            .filter_map(|(k, e)| Some((k, crate::gen::nearest_along(line, e.at)?.0)))
            .filter(|e| e.1 <= NEAR)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|e| e.0)
    }

    /// Changes the railway `line` with `f`; an edit that changes nothing is dropped.
    pub fn edit(&mut self, line: &[[f32; 2]], f: impl FnOnce(&mut RailEdit)) {
        let mut e = self.edit_of(line).map(|k| self.edits.remove(k)).unwrap_or_default();
        let half = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>() * 0.5;
        e.at = crate::gen::point_along(line, half);
        f(&mut e);
        if e.off {
            self.edits.push(e);
        }
    }
}

/// A place railways connect to.
#[derive(Clone, Debug, PartialEq)]
pub struct RailStop {
    pub name: String,
    pub pos: [f32; 2],
    /// Original centre of the settlement before any edge offset.
    pub center: [f32; 2],
    pub radius: f32,
    /// `None` for a map-edge exit.
    pub size: Option<TownSize>,
}

/// Where a planned railway line begins or ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RailEnd {
    /// At a stop in [`RailPlan::stops`].
    Stop(usize),
    /// On another planned line in [`RailPlan::lines`].
    Line(usize),
    /// Free point (user-drawn line endpoint).
    Open,
}

/// One planned railway corridor.
#[derive(Clone, Debug, PartialEq)]
pub struct RailLine {
    pub line: Vec<[f32; 2]>,
    pub ends: [RailEnd; 2],
    /// Left out by hand.
    pub off: bool,
    /// Index in [`RailwaysGen::added`] when drawn by hand.
    pub added: Option<usize>,
    /// Approximate tunnel spans along `line`, in metres `[from, to]`.
    pub tunnels: Vec<[f32; 2]>,
}

impl RailLine {
    pub fn length(&self) -> f32 {
        self.line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum()
    }
}

/// A station to build along the railway for a served settlement.
#[derive(Clone, Debug, PartialEq)]
pub struct StationPlan {
    pub name: String,
    pub pos: [f32; 2],
    pub center: [f32; 2],
    pub radius: f32,
    pub size: TownSize,
    pub stop_index: usize,
}

/// The railway network as laid out on the coarse grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RailPlan {
    pub stops: Vec<RailStop>,
    pub lines: Vec<RailLine>,
    pub stations: Vec<StationPlan>,
    /// Indices of stops that could not be connected.
    pub cut_off: Vec<usize>,
    /// Number of map-edge exits reached.
    pub edge_count: usize,
}

/// An existing road or rail line on the map.
#[derive(Clone, Debug)]
pub struct KnownLine {
    pub line: Vec<[f32; 2]>,
    pub half: f32,
    /// True for classic `w.routes` roads (which need crossing slab models where tracks cross them).
    pub classic: bool,
}

/// Everything the railway planner needs to know about a map, safe to move onto a worker thread.
pub struct RailSurvey {
    /// Land without what this generator levelled before.
    pub height: Heightmap,
    pub sea: f32,
    /// Every settlement on the map (unfiltered so UI lists and matching stay consistent).
    pub all_stops: Vec<Standing>,
    /// Existing roads (excluding tracks) for avoidance and level crossings.
    pub roads: Vec<KnownLine>,
    /// Existing railway tracks not owned by this generator.
    pub rails: Vec<KnownLine>,
    /// Existing motorway middles (kept clear).
    pub motorways: Vec<Vec<[f32; 2]>>,
    /// Existing generated network without this generator's own edges.
    pub net: RoadNet,
    pub water: crate::gen::InlandWater,
    /// Building centres and half-extents.
    pub buildings: Vec<([f32; 2], f32)>,
    /// Optional shape polygons restricting the planner scope; empty means whole map.
    pub area: Vec<Vec<[f32; 2]>>,
    /// When `area` is non-empty, allow connecting to nearby existing tracks outside the border.
    pub connect_outside: bool,
}

impl RailSurvey {
    /// Snapshots the map without what generator `id` made previously.
    pub fn of(w: &World, db: &crate::model_info::ModelDb, id: Option<u64>) -> RailSurvey {
        let own = id.map(|id| crate::owned::own(w, id)).unwrap_or_default();
        let mut net = w.road_net.clone();
        own.net_roads.iter().for_each(|e| net.remove_edge(*e));
        let mut height = id.map_or_else(|| w.height.clone(), |id| w.land_without(&crate::owned::own_modifiers(w, id)));
        if id.is_some() {
            let beds = crate::road_net::bed::beds_with(&net, &w.custom_roads, &height);
            let all = height.full_rect();
            crate::road_net::bed::apply(&mut height, &beds, all);
        }
        let is_track = |f: &str| dayz_road_tool::rails::is_track_family(f) || crate::road_net::rail::is_rail(f);
        let half = |f: &str| RoadStyle::of_world(None, &w.custom_roads, &[], f).width * 0.5;
        let mut roads = Vec::new();
        let mut rails = Vec::new();
        for r in w.routes.iter().filter(|r| !own.routes.contains(&r.id) && r.centerline.len() > 1) {
            let kl = KnownLine { line: r.centerline.clone(), half: half(&r.family), classic: true };
            if is_track(&r.family) {
                rails.push(kl);
            } else {
                roads.push(kl);
            }
        }
        for r in net.whole_roads().into_iter().filter(|r| r.line.len() > 1) {
            let kl = KnownLine { line: r.line, half: half(&r.family), classic: false };
            if is_track(&r.family) {
                rails.push(kl);
            } else {
                roads.push(kl);
            }
        }
        let mut motorways = crate::road_net::viaduct::middles(&net, &Default::default());
        for r in w.routes.iter().filter(|r| r.motorway.is_some() && !own.routes.contains(&r.id)) {
            motorways.push(r.centerline.clone());
        }
        let mine: std::collections::HashSet<u32> = own.objects.iter().copied().collect();
        let buildings = w
            .objects
            .iter()
            .filter(|(i, _)| !mine.contains(i))
            .filter_map(|(_, o)| {
                let path = w.objects.model_path(o);
                let i = db.get(path);
                (i.known && crate::check::is_house(path, &i))
                    .then(|| ([o.x, o.z], (i.max[0] - i.min[0]).max(i.max[2] - i.min[2]) * 0.5 * o.scale))
            })
            .collect();
        let area = id
            .and_then(|id| w.generators.iter().find(|g| g.id == id))
            .map(|g| crate::planner::target_polygons(w, &g.target))
            .unwrap_or_default();
        let connect_outside = w.meta.planner.as_ref().map_or(true, |p| p.general.connect_outside);
        let all_stops: Vec<Standing> = crate::places::everywhere(w)
            .into_iter()
            .filter(|st| crate::planner::in_polygons(&area, st.pos))
            .collect();
        if !area.is_empty() && !connect_outside {
            rails.retain(|r| r.line.iter().any(|p| crate::planner::in_polygons(&area, *p)));
        }
        RailSurvey {
            height,
            sea: w.meta.sea_level,
            all_stops,
            roads,
            rails,
            motorways,
            net,
            water: crate::gen::InlandWater::of(w, db),
            buildings,
            area,
            connect_outside,
        }
    }
}

/// A hash that changes whenever the corridor layout inputs change (excluding manual `edits`).
pub fn layout_key(w: &World, id: u64, g: &RailwaysGen) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for s in crate::places::everywhere(w) {
        s.name.hash(&mut h);
        for v in [s.pos[0], s.pos[1], s.radius, s.size as usize as f32] {
            v.to_bits().hash(&mut h);
        }
    }
    let mut point = |p: &[f32]| p.iter().for_each(|v| v.to_bits().hash(&mut h));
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
    serde_json::to_string(&(
        (
            g.stop_mode,
            g.cities,
            g.towns,
            g.villages,
            g.hamlets,
            &g.selected_places,
            g.through_center,
            g.to_edges,
            g.exits,
        ),
        (
            g.max_grade,
            g.bridge,
            g.tunnel,
            g.detour,
            g.together,
            g.avoid_roads,
            &g.added,
            &g.stop_moves,
            g.stations.enabled,
            g.stations.hamlet_stations,
        ),
    ))
    .unwrap_or_default()
    .hash(&mut h);
    h.finish()
}

/// Applies manual `edits` and computes which settlements get stations.
pub fn edited(mut plan: RailPlan, g: &RailwaysGen) -> RailPlan {
    for l in &mut plan.lines {
        l.off = g.edit_of(&l.line).is_some_and(|k| g.edits[k].off);
    }
    plan.stations = active_stations(&plan, g);
    plan
}

/// Builds the list of stations for settlements touched by at least one active railway line.
pub(crate) fn active_stations(plan: &RailPlan, g: &RailwaysGen) -> Vec<StationPlan> {
    if !g.stations.enabled {
        return Vec::new();
    }
    let mut connected = vec![false; plan.stops.len()];
    for l in plan.lines.iter().filter(|l| !l.off && l.line.len() > 1) {
        for e in l.ends {
            if let RailEnd::Stop(n) = e {
                if n < connected.len() {
                    connected[n] = true;
                }
            }
        }
        // Lines passing right through a stop count as serving it too.
        for (n, stop) in plan.stops.iter().enumerate() {
            if stop.size.is_some() && !connected[n] {
                if crate::gen::nearest_along(&l.line, stop.pos).is_some_and(|(d, ..)| d <= 90.0) {
                    connected[n] = true;
                }
            }
        }
    }
    plan.stops
        .iter()
        .enumerate()
        .filter_map(|(i, stop)| {
            let size = stop.size?;
            if !connected[i] || !g.wants_station(size) {
                return None;
            }
            Some(StationPlan {
                name: stop.name.clone(),
                pos: stop.pos,
                center: stop.center,
                radius: stop.radius,
                size,
                stop_index: i,
            })
        })
        .collect()
}

/// Lays out the railway network on the coarse grid without manual edits.
pub fn lay_out(s: &RailSurvey, g: &RailwaysGen, job: &Job) -> Result<RailPlan> {
    corridor::lay_out(s, g, job)
}

/// Lays out the railway network with manual edits and station plans applied.
pub fn plan(s: &RailSurvey, g: &RailwaysGen, job: &Job) -> Result<RailPlan> {
    Ok(edited(corridor::lay_out(s, g, job)?, g))
}

/// Returns the railway generator with `id`, if it exists.
pub fn gen_of(w: &World, id: u64) -> Option<&RailwaysGen> {
    w.generators.iter().find(|g| g.id == id).and_then(|g| {
        if let GeneratorKind::Railways(r) = &g.kind {
            Some(r.as_ref())
        } else {
            None
        }
    })
}
