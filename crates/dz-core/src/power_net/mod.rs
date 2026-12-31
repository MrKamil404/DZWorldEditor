//! High voltage lines between the places of a map, with their transformer stations.
//!
//! What the game does (measured on Chernarus and Livonia, `outdoor_survey`):
//! * Each map builds its lines of ready spans. `power_hv_line` of Chernarus is all the wires
//!   between two towers 100.06 m apart. It has the placement `slopelandcontact` with a contact
//!   at each end, so the game itself lays it from the foot of one tower to the foot of the next,
//!   however high they stand: it is only turned, never tilted or raised.
//! * A line turns by 10 degrees at a tower at most: `power_hv_line_turnl` and `_turnr` leave the
//!   tower to the right and the left of the way they are turned (their far end is 17.4 m aside).
//!   The tower looks the way the line came.
//! * Livonia has towers 38 m high, 239 m apart (`power_vhv_wires_direct`, whose ends lie 4.0 and
//!   243.1 m from its origin), and corners of 30 degrees: a `power_vhv_tower_corner` turned half
//!   way, with `power_vhv_wires_left` and `_right` going out from it to towers 243 m away.
//! * A line ends at a `power_transformerstation_big` 75.9 m behind its last tower, joined to it
//!   by `power_transformerstation_cables`, which lie as the station does. Up to three stand side
//!   by side, 11 m apart, in a fence with a `power_station` house. The lines of Livonia come
//!   down to a `power_vhv_end` 109.5 m behind the last tower.
//! * Few trees stand within 15 m of a tower (one in the middle, on Chernarus), so a strip is
//!   kept clear of forest.
//!
//! The lines are therefore looked for as chains of such spans, not as free lines that are cut
//! into spans later: every tower stands where the span before it ends.
#[cfg(test)]
mod tests;

use crate::assets::AssetIndex;
use crate::footprint::Footprint;
use crate::gen::{InlandWater, KeepOut};
use crate::library::{FenceGen, FenceOpening, GeneratorKind};
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::places::Standing;
use crate::town::{TownRegion, TownSize};
use crate::world::World;
use crate::Job;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

type P = [f32; 2];

/// Whose towers and wires a line has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerStyle {
    Livonia,
    Sakhal,
    #[default]
    #[serde(other)]
    Chernarus,
}

impl PowerStyle {
    pub const ALL: [PowerStyle; 3] = [PowerStyle::Chernarus, PowerStyle::Livonia, PowerStyle::Sakhal];

    pub fn name(self) -> &'static str {
        match self {
            PowerStyle::Chernarus => "Chernarus",
            PowerStyle::Livonia => "Livonia",
            PowerStyle::Sakhal => "Sakhal",
        }
    }

    pub fn of(region: TownRegion) -> Self {
        match region {
            TownRegion::Livonia => PowerStyle::Livonia,
            TownRegion::Sakhal => PowerStyle::Sakhal,
            _ => PowerStyle::Chernarus,
        }
    }

    /// The model of its towers.
    pub fn tower(self) -> &'static str {
        match self {
            PowerStyle::Chernarus => r"dz\structures\industrial\power\power_hv_tower.p3d",
            PowerStyle::Livonia => r"dz\structures_bliss\industrial\power\power_vhv_tower.p3d",
            PowerStyle::Sakhal => r"dz\structures_sakhal\industrial\power\power_hv2_tower.p3d",
        }
    }

    fn kit(self) -> Kit {
        match self {
            PowerStyle::Chernarus => Kit { span: 100.06, bent: 100.03, turn: 10, corner: false, reach: 75.9, bays: 3, bay: 11.0, rise: 6.0 },
            PowerStyle::Sakhal => Kit { span: 100.0, bent: 100.0, turn: 10, corner: false, reach: 109.0, bays: 2, bay: 18.0, rise: 7.0 },
            PowerStyle::Livonia => Kit { span: 239.06, bent: 243.0, turn: 30, corner: true, reach: 118.0, bays: 2, bay: 27.0, rise: 14.0 },
        }
    }
}

/// The measures of a kind of line.
#[derive(Clone, Copy)]
struct Kit {
    /// Metres from tower to tower going straight on, and next to a turn.
    span: f32,
    bent: f32,
    /// Degrees of a turn.
    turn: i32,
    /// A turn is made at a tower of its own kind, with a bent span on both sides.
    corner: bool,
    /// Metres from the last tower to the transformer.
    reach: f32,
    /// How many lines one station takes, and how far apart.
    bays: usize,
    bay: f32,
    /// How far the ground may rise over the line between the feet of two towers.
    rise: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerNetGen {
    pub style: PowerStyle,
    /// The smallest places a line is led to.
    pub least: TownSize,
    /// One line comes from beyond the edge of the map.
    pub from_edge: bool,
    /// Fence round the stations and the gate in it; without a model there is none.
    pub fence: String,
    pub gate: String,
    /// Metres between towers and houses, and roads.
    pub house_gap: f32,
    pub road_gap: f32,
    /// Steepest ground a tower stands on, in degrees.
    pub max_slope: f32,
    /// Share of the straight spans whose wires hang torn.
    pub torn: f32,
    /// Metres to each side of a line forests keep off.
    pub clear: f32,
    pub seed: u64,
    /// The strips under the lines and the ground of the stations, as they were last made.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub corridors: Vec<Vec<P>>,
    /// Lines switched off by clicking them on the map (identified by their midpoint).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off_lines: Vec<P>,
}

impl Default for PowerNetGen {
    fn default() -> Self {
        Self {
            style: PowerStyle::Chernarus, least: TownSize::SmallTown, from_edge: true,
            fence: r"dz\structures\walls\wall_fen1_5.p3d".into(), gate: r"dz\structures\walls\wall_gate_feng_big.p3d".into(),
            house_gap: 14.0, road_gap: 5.0, max_slope: 32.0, torn: 0.02, clear: 9.0, seed: 1, corridors: Vec::new(), off_lines: Vec::new(),
        }
    }
}

/// Fast MST preview of planned high-voltage lines between qualifying settlements (and map edge).
/// Returns `(polyline, is_off)` pairs and station centres.
pub fn preview(places_all: &[Standing], size_m: f32, g: &PowerNetGen) -> (Vec<(Vec<P>, bool)>, Vec<P>) {
    let mut places: Vec<Standing> = places_all.iter().filter(|p| rank(p.size) >= rank(g.least)).cloned().collect();
    if places.is_empty() {
        let most = places_all.iter().map(|p| rank(p.size)).max().unwrap_or(0);
        places = places_all.iter().filter(|p| rank(p.size) == most && most > 0).cloned().collect();
    }
    if places.is_empty() || (places.len() < 2 && !g.from_edge) {
        return (Vec::new(), Vec::new());
    }
    places.sort_by(|a, b| rank(b.size).cmp(&rank(a.size)).then(a.pos[0].total_cmp(&b.pos[0])));
    let biggest = places.iter().filter(|p| p.size == places[0].size).count();
    let root = (g.seed.saturating_sub(1) % biggest.max(1) as u64) as usize;
    places.swap(0, root);
    let mut joined = vec![false; places.len()];
    joined[0] = true;
    let is_off = |mid: P| g.off_lines.iter().any(|o| apart(*o, mid) < 180.0);
    let mut lines: Vec<(Vec<P>, bool)> = Vec::new();
    let stations: Vec<P> = places.iter().map(|p| p.pos).collect();
    while let Some((f, t)) = (0..places.len())
        .filter(|t| !joined[*t])
        .flat_map(|t| (0..places.len()).filter(|f| joined[*f]).map(move |f| (f, t)))
        .min_by(|a, b| apart(places[a.0].pos, places[a.1].pos).total_cmp(&apart(places[b.0].pos, places[b.1].pos)))
    {
        let (a, b) = (places[f].pos, places[t].pos);
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        lines.push((vec![a, b], is_off(mid)));
        joined[t] = true;
    }
    if g.from_edge {
        let to_edge = |p: P| p[0].min(p[1]).min(size_m - p[0]).min(size_m - p[1]);
        if let Some(k) = (0..places.len()).filter(|k| joined[*k]).min_by(|a, b| to_edge(places[*a].pos).total_cmp(&to_edge(places[*b].pos))) {
            let p = places[k].pos;
            let d = [p[0], p[1], size_m - p[0], size_m - p[1]];
            let side = (0..4).min_by(|a, b| d[*a].total_cmp(&d[*b])).unwrap_or(0);
            let mut e = p;
            e[side % 2] = if side < 2 { 10.0 } else { (size_m - 10.0).max(10.0) };
            let mid = [(p[0] + e[0]) * 0.5, (p[1] + e[1]) * 0.5];
            lines.push((vec![p, e], is_off(mid)));
        }
    }
    (lines, stations)
}

/// How big a place is, from 0.
fn rank(s: TownSize) -> usize {
    TownSize::ALL.iter().position(|x| *x == s).unwrap_or(1)
}

/// The strips and stations of every network of the map, for forests and fields to keep off.
pub fn corridors(w: &World) -> impl Iterator<Item = &Vec<P>> {
    w.generators.iter().filter_map(|g| if let GeneratorKind::PowerNet(p) = &g.kind { Some(&p.corridors) } else { None }).flatten()
}

/// Towers and wires, which fields and forests may come near: only the ground under them is kept
/// free, by [`corridors`].
pub fn is_line(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains("\\industrial\\power\\") && ["power_hv", "power_vhv", "_cables", "wire"].iter().any(|k| p.contains(k))
}

/// What the lines go by, for working on another thread.
pub struct Survey {
    /// The land with the objects that stay.
    pub land: World,
    pub places: Vec<Standing>,
    pub roads: Vec<Vec<P>>,
    pub water: InlandWater,
}

impl Survey {
    /// The map without what generator `id` made.
    pub fn of(w: &World, db: &ModelDb, id: u64) -> Self {
        let mut land = w.lite_land();
        land.objects = w.objects.clone();
        if let Some(g) = w.generators.iter().find(|g| g.id == id) {
            for o in &g.objects {
                land.objects.remove(*o);
            }
        }
        let area = w
            .generators
            .iter()
            .find(|g| g.id == id)
            .map(|g| crate::planner::target_polygons(w, &g.target))
            .unwrap_or_default();
        let places = crate::places::everywhere(w)
            .into_iter()
            .filter(|st| crate::planner::in_polygons(&area, st.pos))
            .collect();
        Self { land, places, roads: w.road_lines().into_iter().map(|r| r.line).collect(), water: InlandWater::of(w, db) }
    }
}

#[derive(Default)]
pub struct Network {
    pub objects: Vec<Obj>,
    /// The towers of each line.
    pub lines: Vec<Vec<P>>,
    pub stations: usize,
    /// Places no line could be led to.
    pub left_out: Vec<String>,
    pub corridors: Vec<Vec<P>>,
}

/// A tower with the way the line comes to it, in tens of degrees from north.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    at: P,
    way: i32,
}

fn ahead(at: P, way: i32, by: f32) -> P {
    let (s, c) = (way as f32 * 10.0).to_radians().sin_cos();
    [at[0] + s * by, at[1] + c * by]
}

fn apart(a: P, b: P) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Pose {
    /// The towers after a move: straight on, or turned by so many tens of degrees.
    fn go(self, kit: &Kit, turn: i32) -> ([Pose; 2], usize) {
        let way = (self.way + turn).rem_euclid(36);
        if turn == 0 {
            let p = Pose { at: ahead(self.at, way, kit.span), way };
            ([p; 2], 1)
        } else if kit.corner {
            let corner = Pose { at: ahead(self.at, self.way, kit.bent), way: self.way };
            ([corner, Pose { at: ahead(corner.at, way, kit.bent), way }], 2)
        } else {
            let p = Pose { at: ahead(self.at, way, kit.bent), way };
            ([p; 2], 1)
        }
    }
}

/// A station: the place of its middle transformer, the way its lines come in, and how many
/// lines it has.
#[derive(Clone, Copy)]
struct Site {
    at: P,
    way: i32,
    lines: usize,
}

impl Site {
    /// Where the transformer of its next line stands: the middle, then to the sides.
    fn bay(&self, kit: &Kit, n: usize) -> P {
        let side = [0.0, 1.0, -1.0][n.min(2)] * kit.bay;
        ahead(self.at, self.way + 9, side)
    }

    /// The ground of the station with room for all its lines.
    fn ground(&self, kit: &Kit, lines: usize) -> Footprint {
        let (left, right) = (if lines > 2 { kit.bay } else { 0.0 } + 11.0, if lines > 1 { kit.bay } else { 0.0 } + 11.0 + HOUSE);
        let mut f = Footprint::new(self.at, self.way as f32 * 10.0, [(left + right) * 0.5, (FRONT + BACK) * 0.5]);
        f.centre = f.at((right - left) * 0.5, (BACK - FRONT) * 0.5);
        f
    }
}

/// Metres a station reaches before and behind its transformers, and the room its house takes.
const FRONT: f32 = 9.0;
const BACK: f32 = 24.0;
const HOUSE: f32 = 16.0;
/// Metres from the edge of a place its station may stand.
const AWAY: [f32; 2] = [25.0, 650.0];

struct Finder<'a> {
    land: &'a World,
    kit: Kit,
    size: f32,
    /// 2 m cells no tower stands on, and cells with a house near.
    towers: (usize, Vec<bool>),
    houses: (usize, Vec<bool>),
    water: Vec<bool>,
    places: &'a [Standing],
    steep: f32,
    /// Towers of the lines there are.
    laid: Vec<P>,
    /// Stations there are.
    grounds: Vec<Footprint>,
}

impl Finder<'_> {
    fn cell(side: usize, p: P) -> usize {
        let at = |v: f32| ((v / 2.0).round().max(0.0) as usize).min(side - 1);
        at(p[1]) * side + at(p[0])
    }

    fn inside(&self, p: P, margin: f32) -> bool {
        p.iter().all(|v| *v > margin && *v < self.size - margin)
    }

    fn dry(&self, p: P) -> bool {
        self.land.height.sample(p[0], p[1]) > self.land.meta.sea_level + 1.0 && !self.water[Self::cell(self.towers.0, p)]
    }

    fn tower_fits(&self, p: P) -> bool {
        self.inside(p, 8.0) && self.dry(p) && !self.towers.1[Self::cell(self.towers.0, p)] && self.land.height.slope(p[0], p[1]) <= self.steep
            && !self.grounds.iter().any(|g| g.grown(6.0).contains(p))
    }

    /// What a span costs over its length, or `None` where it cannot be.
    fn span(&self, a: P, b: P) -> Option<f32> {
        let h = |p: P| self.land.height.sample(p[0], p[1]);
        let l = apart(a, b);
        let (ha, hb) = (h(a), h(b));
        if (ha - hb).abs() > l * 0.45 {
            return None;
        }
        let n = (l / 12.0).ceil() as usize;
        let mut cost = 0.0;
        for k in 1..n {
            let t = k as f32 / n as f32;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if h(p) > ha + (hb - ha) * t + self.kit.rise {
                return None;
            }
            let step = l / n as f32;
            if self.houses.1[Self::cell(self.houses.0, p)] {
                cost += step * 25.0;
            }
            if !self.dry(p) {
                cost += step * 1.5;
            }
            // Over the roofs of a place only where there is no other way.
            if self.places.iter().any(|s| apart(s.pos, p) < s.radius * 0.85) {
                cost += step * 4.0;
            }
            if self.grounds.iter().any(|g| g.contains(p)) {
                return None;
            }
        }
        // Lines keep apart.
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        if self.laid.iter().any(|q| apart(*q, mid) < l * 0.8) {
            cost += l * 1.5;
        }
        Some(cost)
    }

    /// Whether a station can stand there, and how uneven its ground is.
    fn site(&self, s: &Site, uneven: f32) -> Option<f32> {
        let f = s.ground(&self.kit, self.kit.bays);
        if self.grounds.iter().any(|g| g.gap(&f) < 30.0) {
            return None;
        }
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for i in -4..=4i32 {
            for j in -3..=3i32 {
                let p = f.at(i as f32 / 4.0 * f.half[0], j as f32 / 3.0 * f.half[1]);
                if !self.inside(p, 10.0) || !self.dry(p) || self.towers.1[Self::cell(self.towers.0, p)] {
                    return None;
                }
                let h = self.land.height.sample(p[0], p[1]);
                (lo, hi) = (lo.min(h), hi.max(h));
            }
        }
        (hi - lo <= uneven).then_some(hi - lo)
    }

    /// What it costs that a station stands there for a place, or `None` too near or too far.
    fn beside(&self, at: P, place: &Standing) -> Option<f32> {
        let d = apart(at, place.pos) - place.radius;
        let clear = self.places.iter().all(|s| apart(s.pos, at) > s.radius + AWAY[0] * 0.5);
        ((AWAY[0]..AWAY[1]).contains(&d) && clear).then_some((d - 90.0).abs() * 0.8)
    }

    /// The cheapest line from one of `from` to a station by `to`, or beyond the edge of the map
    /// without one. Each start has the cost it begins with.
    fn find(&self, from: &[(Pose, f32)], to: Option<&Standing>, uneven: f32, job: &Job) -> Option<(Vec<Pose>, Option<Site>)> {
        const CELL: f32 = 60.0;
        struct Node { pose: Pose, before: usize, cost: f32 }
        #[derive(PartialEq)]
        struct Open(f32, usize, bool);
        impl Eq for Open {}
        impl PartialOrd for Open { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
        impl Ord for Open { fn cmp(&self, o: &Self) -> Ordering { o.0.total_cmp(&self.0).then(o.1.cmp(&self.1)) } }
        let left = |p: P| match to {
            Some(s) => (apart(p, s.pos) - s.radius - AWAY[1]).max(0.0),
            None => p[0].min(p[1]).min(self.size - p[0]).min(self.size - p[1]) - self.kit.span,
        }.max(0.0);
        let key = |p: &Pose| ((p.at[0] / CELL) as i32, (p.at[1] / CELL) as i32, p.way);
        let mut best: HashMap<(i32, i32, i32), f32> = HashMap::new();
        let mut nodes: Vec<Node> = Vec::new();
        let mut open = BinaryHeap::new();
        for (pose, cost) in from {
            if best.get(&key(pose)).is_none_or(|b| cost < b) {
                best.insert(key(pose), *cost);
                open.push(Open(cost + left(pose.at), nodes.len(), false));
                nodes.push(Node { pose: *pose, before: usize::MAX, cost: *cost });
            }
        }
        let site_at = |p: &Pose| Site { at: ahead(p.at, p.way, self.kit.reach), way: p.way, lines: 1 };
        let mut seen = 0usize;
        while let Some(Open(_, k, done)) = open.pop() {
            seen += 1;
            if seen > 900_000 || seen % 4096 == 0 && job.check().is_err() {
                return None;
            }
            let (pose, cost) = (nodes[k].pose, nodes[k].cost);
            if done {
                let mut way = vec![];
                let mut at = k;
                while at != usize::MAX {
                    way.push(nodes[at].pose);
                    at = nodes[at].before;
                }
                way.reverse();
                return Some((way, to.map(|_| site_at(&pose))));
            }
            if best.get(&key(&pose)).is_some_and(|b| *b < cost) {
                continue;
            }
            // A line is never a single tower.
            if nodes[k].before != usize::MAX {
                let end = match to {
                    Some(s) => { let site = site_at(&pose); self.beside(site.at, s).and_then(|c| self.site(&site, uneven).map(|u| c + u * 40.0)).filter(|_| self.span(pose.at, ahead(pose.at, pose.way, self.kit.reach - FRONT)).is_some()) }
                    None => (!self.inside(pose.at, self.kit.span * 1.1)).then_some(0.0),
                };
                if let Some(e) = end {
                    open.push(Open(cost + e, k, true));
                }
            }
            for turn in [0, self.kit.turn / 10, -self.kit.turn / 10] {
                let (steps, n) = pose.go(&self.kit, turn);
                let mut a = pose.at;
                let mut total = cost + if turn == 0 { 0.0 } else { 45.0 };
                let fits = steps[..n].iter().all(|b| {
                    let c = if self.tower_fits(b.at) { self.span(a, b.at) } else { None };
                    if let Some(c) = c { total += c + apart(a, b.at); }
                    a = b.at;
                    c.is_some()
                });
                let next = steps[n - 1];
                if fits && best.get(&key(&next)).is_none_or(|b| total < *b - 0.01) {
                    best.insert(key(&next), total);
                    open.push(Open(total + left(next.at), nodes.len(), false));
                    nodes.push(Node { pose: next, before: k, cost: total });
                }
            }
        }
        None
    }

    /// Every way a line can start from a new station by a place.
    fn starts(&self, place: &Standing, uneven: f32) -> Vec<(Pose, f32)> {
        let reach = place.radius + AWAY[1];
        let n = (reach / 50.0) as i32;
        let mut out = Vec::new();
        for i in -n..=n {
            for j in -n..=n {
                let at = [place.pos[0] + i as f32 * 50.0, place.pos[1] + j as f32 * 50.0];
                let Some(c) = self.beside(at, place).filter(|_| self.inside(at, 30.0) && self.dry(at)) else { continue };
                for way in (0..36).step_by(3) {
                    let site = Site { at, way, lines: 1 };
                    let first = self.first(&site, 0);
                    if let Some(u) = self.tower_fits(first.at).then(|| self.site(&site, uneven)).flatten() {
                        out.push((first, c + u * 40.0));
                    }
                }
            }
        }
        out
    }

    /// The first tower of the line at bay `n` of a station, going away from it.
    fn first(&self, s: &Site, n: usize) -> Pose {
        let away = (s.way + 18).rem_euclid(36);
        Pose { at: ahead(s.bay(&self.kit, n), away, self.kit.reach), way: away }
    }
}

/// Lays the lines out and builds them. `land.objects` gets the models they need.
pub fn build(land: &mut Survey, db: &ModelDb, assets: &AssetIndex, g: &PowerNetGen, job: &Job) -> Result<Network> {
    job.stage("Looking for ways for the power lines");
    let kit = g.style.kit();
    let mut out = Network::default();
    let mut places: Vec<Standing> = land.places.iter().filter(|p| rank(p.size) >= rank(g.least)).cloned().collect();
    // Where there is no such place at all the biggest there are will do.
    if places.is_empty() {
        let most = land.places.iter().map(|p| rank(p.size)).max().unwrap_or(0);
        places = land.places.iter().filter(|p| rank(p.size) == most && most > 0).cloned().collect();
    }
    if places.is_empty() || places.len() < 2 && !g.from_edge {
        return Ok(out);
    }
    places.sort_by(|a, b| rank(b.size).cmp(&rank(a.size)).then(a.pos[0].total_cmp(&b.pos[0])));
    let size = land.land.meta.size_m();
    let mut known: HashMap<u32, Option<crate::model_info::ModelInfo>> = HashMap::new();
    let mut buildings = Vec::new();
    for (_, o) in land.land.objects.iter() {
        let info = known.entry(o.model).or_insert_with(|| {
            let path = land.land.objects.model_path(o);
            let info = db.get(path);
            crate::footprint::takes_room(path, &info).then(|| crate::model_info::shown_box(db, path))
        });
        if let Some(i) = info {
            let f = Footprint::of(o, i);
            buildings.push([f.centre[0], f.centre[1], o.yaw, f.half[0], f.half[1]]);
        }
    }
    let water: Vec<Vec<P>> = land.water.polygons().into_iter().map(|a| a.iter().map(|p| [p[0] as f32, p[1] as f32]).collect()).collect();
    let mut finder = Finder {
        land: &land.land, kit, size,
        towers: KeepOut { roads: land.roads.clone(), road_margin: g.road_gap.max(0.0), buildings: buildings.clone(), building_margin: g.house_gap.max(2.0), areas: Vec::new() }.raster(size),
        houses: KeepOut { buildings, building_margin: 8.0, ..Default::default() }.raster(size),
        water: KeepOut { areas: water, ..Default::default() }.raster(size).1,
        places: &land.places, steep: g.max_slope.clamp(5.0, 60.0), laid: Vec::new(), grounds: Vec::new(),
    };
    job.check()?;
    let mut ways: Vec<Vec<Pose>> = Vec::new();
    let mut sites: Vec<(usize, Site)> = Vec::new();
    // The seed only chooses which of the biggest places the net starts from.
    let biggest = places.iter().filter(|p| p.size == places[0].size).count();
    let root = (g.seed.saturating_sub(1) % biggest as u64) as usize;
    places.swap(0, root);
    let mut joined = vec![false; places.len()];
    joined[0] = true;
    let total = places.len() + g.from_edge as usize;
    // Lines from a station that has room for one more, or from a new one.
    let lay = |finder: &mut Finder, sites: &mut Vec<(usize, Site)>, from: usize, to: Option<usize>| -> Option<Vec<Pose>> {
        for uneven in [2.5f32, 5.0, 8.0] {
            let there = sites.iter().rposition(|(p, s)| *p == from && s.lines < kit.bays && finder.tower_fits(finder.first(s, s.lines).at));
            let starts = match there {
                Some(k) => vec![(finder.first(&sites[k].1, sites[k].1.lines), 0.0)],
                None => finder.starts(&places[from], uneven),
            };
            let mut found = finder.find(&starts, to.map(|t| &places[t]), uneven, job);
            let mut old = there;
            if found.is_none() && there.is_some() {
                old = None;
                found = finder.find(&finder.starts(&places[from], uneven), to.map(|t| &places[t]), uneven, job);
            }
            let Some((way, end)) = found else { continue };
            match old {
                Some(k) => sites[k].1.lines += 1,
                None => {
                    let away = way[0];
                    let site = Site { at: ahead(away.at, away.way + 18, kit.reach), way: (away.way + 18).rem_euclid(36), lines: 1 };
                    finder.grounds.push(site.ground(&kit, kit.bays));
                    sites.push((from, site));
                }
            }
            if let (Some(site), Some(t)) = (end, to) {
                finder.grounds.push(site.ground(&kit, kit.bays));
                sites.push((t, site));
            }
            finder.laid.extend(way.iter().map(|p| p.at));
            return Some(way);
        }
        None
    };
    let mut tried = vec![false; places.len()];
    loop {
        job.check()?;
        job.set_progress(ways.len() as f32 / total as f32 * 0.9);
        // The nearest place that is not joined yet to one that is.
        let next = (0..places.len()).filter(|t| !joined[*t] && !tried[*t]).flat_map(|t| (0..places.len()).filter(|f| joined[*f]).map(move |f| (f, t)))
            .min_by(|a, b| apart(places[a.0].pos, places[a.1].pos).total_cmp(&apart(places[b.0].pos, places[b.1].pos)));
        let Some((f, t)) = next else { break };
        let mid = [(places[f].pos[0] + places[t].pos[0]) * 0.5, (places[f].pos[1] + places[t].pos[1]) * 0.5];
        if g.off_lines.iter().any(|o| apart(*o, mid) < 180.0) {
            joined[t] = true;
            continue;
        }
        match lay(&mut finder, &mut sites, f, Some(t)) {
            Some(way) => {
                ways.push(way);
                joined[t] = true;
                tried.iter_mut().for_each(|t| *t = false);
            }
            None => tried[t] = true,
        }
    }
    job.check()?;
    out.left_out = places.iter().zip(&joined).filter(|(_, j)| !**j).map(|(p, _)| p.name.clone()).collect();
    if g.from_edge {
        // From the place nearest to an edge among those joined.
        let to_edge = |p: P| p[0].min(p[1]).min(size - p[0]).min(size - p[1]);
        let near = (0..places.len()).filter(|k| joined[*k]).min_by(|a, b| to_edge(places[*a].pos).total_cmp(&to_edge(places[*b].pos)));
        if let Some(way) = near.and_then(|k| lay(&mut finder, &mut sites, k, None)) {
            ways.push(way);
        }
    }
    drop(finder);
    job.stage("Raising towers and stations");
    let w = &mut land.land;
    for way in &ways {
        raise(w, db, assets, g, way, &mut out)?;
    }
    // Each line stands at the bay it was laid from: those of a site were counted one by one.
    for (_, s) in &sites {
        station(w, db, g, &kit, s, &mut out);
    }
    out.stations = sites.len();
    out.lines = ways.iter().map(|w| w.iter().map(|p| p.at).collect()).collect();
    for l in &out.lines {
        out.corridors.extend(l.windows(2).map(|s| strip(s[0], s[1], g.clear.max(0.0))));
    }
    // Under the cables between the last towers and their stations too.
    for (_, s) in &sites {
        out.corridors.push(s.ground(&kit, s.lines).grown(3.0).corners().to_vec());
        for n in 0..s.lines {
            let bay = s.bay(&kit, n);
            out.corridors.push(strip(bay, ahead(bay, s.way + 18, kit.reach), g.clear.max(0.0)));
        }
    }
    Ok(out)
}

/// The strip to both sides of a stretch, closed a little past its ends.
fn strip(a: P, b: P, half: f32) -> Vec<P> {
    let l = apart(a, b).max(0.01);
    let d = [(b[0] - a[0]) / l * half, (b[1] - a[1]) / l * half];
    vec![[a[0] - d[0] - d[1], a[1] - d[1] + d[0]], [a[0] - d[0] + d[1], a[1] - d[1] - d[0]], [b[0] + d[0] + d[1], b[1] + d[1] - d[0]], [b[0] + d[0] - d[1], b[1] + d[1] + d[0]]]
}

fn thing(w: &mut World, model: &str, at: P, yaw: f32) -> Obj {
    let model = w.objects.intern(model);
    Obj { x: at[0], z: at[1], elevation: 0.0, yaw: yaw.rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 }
}

/// Towers and wires of one line. Every `Pose` but the first follows from a move of the search;
/// corners have a tower between two of them.
fn raise(w: &mut World, db: &ModelDb, assets: &AssetIndex, g: &PowerNetGen, way: &[Pose], out: &mut Network) -> Result<()> {
    let turn_of = |a: &Pose, b: &Pose| (b.way - a.way + 54).rem_euclid(36) - 18;
    const HV: &str = r"dz\structures\industrial\power";
    const VHV: &str = r"dz\structures_bliss\industrial\power";
    const HV2: &str = r"dz\structures_sakhal\industrial\power";
    let deg = |way: i32| way as f32 * 10.0;
    match g.style {
        PowerStyle::Chernarus => {
            let mut chance = g.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (way[0].at[0].to_bits() as u64) << 20;
            for (k, p) in way.iter().enumerate() {
                // The wires go out along the X of their model.
                let yaw = deg(p.way) - 90.0;
                out.objects.push(thing(w, &format!("{HV}\\power_hv_tower.p3d"), p.at, yaw));
                let Some(next) = way.get(k + 1) else { continue };
                chance = chance.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let torn = (chance >> 40) as f32 / (1u64 << 24) as f32 <= g.torn;
                let name = match turn_of(p, next) { 0 if torn && k > 0 => "power_hv_line_damaged", 0 => "power_hv_line", t if t > 0 => "power_hv_line_turnl", _ => "power_hv_line_turnr" };
                out.objects.push(thing(w, &format!("{HV}\\{name}.p3d"), p.at, yaw));
            }
        }
        PowerStyle::Livonia => {
            out.objects.push(thing(w, &format!("{VHV}\\power_vhv_tower.p3d"), way[0].at, deg(way[0].way)));
            for s in way.windows(2) {
                let (a, b) = (s[0], s[1]);
                let turn = turn_of(&a, &b);
                if turn == 0 {
                    out.objects.push(thing(w, &format!("{VHV}\\power_vhv_wires_direct.p3d"), ahead(a.at, a.way, -4.0), deg(a.way)));
                } else {
                    let c = ahead(a.at, a.way, g.style.kit().bent);
                    out.objects.push(thing(w, &format!("{VHV}\\power_vhv_tower_corner.p3d"), c, deg(a.way) + turn as f32 * 5.0));
                    // Seen from the corner, the wires back to where the line came from turn the
                    // other way than those that go on.
                    let (on, back) = if turn > 0 { ("right", "left") } else { ("left", "right") };
                    out.objects.push(thing(w, &format!("{VHV}\\power_vhv_wires_{on}.p3d"), c, deg(b.way)));
                    out.objects.push(thing(w, &format!("{VHV}\\power_vhv_wires_{back}.p3d"), c, deg(a.way) + 180.0));
                }
                out.objects.push(thing(w, &format!("{VHV}\\power_vhv_tower.p3d"), b.at, deg(b.way)));
            }
        }
        PowerStyle::Sakhal => {
            let mut line = crate::library::PowerGen::default();
            for name in line.poles.iter_mut().map(|p| &mut p.name).chain(line.wires.iter_mut().map(|x| &mut x.name)) {
                *name = format!("{HV2}\\{}.p3d", name.to_ascii_lowercase());
            }
            let points: Vec<P> = way.iter().map(|p| p.at).collect();
            out.objects.extend(crate::gen::power_objects(w, db, assets, &points, &line)?);
        }
    }
    Ok(())
}

/// The transformers of a station with the cables to their lines, its house and its fence.
fn station(w: &mut World, db: &ModelDb, g: &PowerNetGen, kit: &Kit, s: &Site, out: &mut Network) {
    const HV: &str = r"dz\structures\industrial\power";
    let yaw = s.way as f32 * 10.0;
    for n in 0..s.lines {
        let bay = s.bay(kit, n);
        out.objects.push(thing(w, &format!("{HV}\\power_transformerstation_big.p3d"), bay, yaw));
        // The last tower lies `reach` before the transformer.
        let tower = ahead(bay, s.way + 18, kit.reach);
        match g.style {
            PowerStyle::Chernarus => out.objects.push(thing(w, &format!("{HV}\\power_transformerstation_cables.p3d"), bay, yaw)),
            PowerStyle::Livonia => {
                const VHV: &str = r"dz\structures_bliss\industrial\power";
                out.objects.push(thing(w, &format!("{VHV}\\power_vhv_wires_end.p3d"), ahead(tower, s.way, 55.5), yaw + 180.0));
                out.objects.push(thing(w, &format!("{VHV}\\power_vhv_end.p3d"), ahead(tower, s.way, 109.5), yaw + 180.0));
            }
            PowerStyle::Sakhal => {
                const HV2: &str = r"dz\structures_sakhal\industrial\power";
                out.objects.push(thing(w, &format!("{HV2}\\power_hv2_line_end.p3d"), tower, yaw - 90.0));
                out.objects.push(thing(w, &format!("{HV2}\\power_hv2_end.p3d"), ahead(tower, s.way, 100.06), yaw));
            }
        }
    }
    let f = s.ground(kit, s.lines);
    // The house by the side, its gable to the front.
    out.objects.push(thing(w, &format!("{HV}\\power_station.p3d"), f.at(f.half[0] - 9.0, 0.0), yaw));
    if g.fence.trim().is_empty() {
        return;
    }
    // From the front left corner on; the gate is in the back, away from the wires.
    let [a, b, c, d] = f.corners();
    let ring = [a, b, c, d, a];
    let mut fence = FenceGen { model: g.fence.clone(), join_corners: true, ..FenceGen::default() };
    (fence.start_model, fence.end_model) = Default::default();
    if !g.gate.trim().is_empty() {
        let at = apart(a, b) + apart(b, c) + apart(c, d) * 0.6;
        fence.openings.push(FenceOpening { gate: true, at, model: g.gate.clone(), ..Default::default() });
    }
    out.objects.extend(crate::gen::fence_objects(w, db, &ring, &fence));
}
