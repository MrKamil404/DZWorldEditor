//! Generated roads: a network of nodes and edges whose models the editor makes itself,
//! instead of fitting the game's fixed road parts. It lives apart from the classic routes,
//! so either way of making roads can be used, or both.
//!
//! What the game needs of a road model, as its own parts (`dz\structures\roads\parts`) show:
//! - a visual LOD (0) of flat faces at height 0 whose points carry the "on surface" flag, so
//!   the game lays them on the terrain, with the named properties `class=road` and
//!   `map=<kind>` (`main road`, `road`, `track`), which also draw it on the in-game map;
//! - a geometry LOD (1e13) with no faces, the same two properties and `#Mass#`;
//! - a memory LOD (1e15) with the points LB and PB (left and right where the road begins)
//!   and LE and PE (where it ends);
//! - a roadway LOD (3e15) with the same faces and a `dz\surfaces\data\roadway\*_ext.tga`
//!   texture, which sets the sound and grip of the surface.
//!
//! The visual texture spans the whole width of the road, shoulders included (u 0 on the left,
//! 1 on the right), and repeats along it every `period` metres (v falls as the road goes on).
//! The parts are 6, 12 and 25 m long and bend only at fixed radii; crossroads (`kr_*`) only
//! come at right angles and for a few pairs of road types. Generated models follow any line
//! and meet at any angle.
//!
//! The models are written unturned (their axes are the map's) and centred on their bounding
//! box, so binarising does not move them.

mod arches;
mod beams;
pub mod bed;
pub mod bridge;
pub mod cache;
mod girders;
pub mod junction;
pub mod kit;
pub mod marks;
pub mod motorway;
pub mod packing;
pub mod rail;
pub mod route;
pub mod signs;
pub mod structure;
mod timber;
mod truss;
pub mod tunnel;
pub mod viaduct;
pub(crate) mod tunnel_detail;

use structure::Ground;
use forest_core::mlod::{Lod, Model, LOD_GEOMETRY, LOD_MEMORY, LOD_ROADWAY, POINT_ON_SURFACE};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;
use std::path::Path;

/// Roads made of generated models: where they meet and what joins what.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoadNet {
    #[serde(default)]
    pub nodes: Vec<NetNode>,
    #[serde(default)]
    pub edges: Vec<NetEdge>,
    #[serde(default)]
    pub next_id: u64,
    /// Custom road markings/decals added in the Road catalog.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_markings: Vec<CustomMarking>,
    /// Custom junction entry lines added in the Road catalog.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_entry_lines: Vec<CustomEntryLine>,
    /// Custom road sign models added in the Road catalog.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_signs: Vec<CustomSign>,
}

/// A custom road sign model added in the Road catalog, usable in the sign picker.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomSign {
    pub name: String,
    /// Model path relative to the work drive (`mymod\signs\sign_custom.p3d`).
    pub model: String,
}

/// A custom road marking/decal defined in the Road catalog, usable on any generated road.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomMarking {
    pub name: String,
    /// Texture source: `project:<name>` (picture kept in the project) or a path on the work drive.
    pub source: String,
    /// Default width across the road in metres (0 = road's paved width).
    pub width: f32,
    /// Default length along the road in metres.
    pub length: f32,
}

impl Default for CustomMarking {
    fn default() -> Self {
        Self { name: String::new(), source: String::new(), width: 2.0, length: 2.0 }
    }
}

/// A custom junction entry line defined in the Road catalog, painted where a road enters a junction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomEntryLine {
    /// Stable identifier referenced by `NetEdge::custom_mark_a` / `custom_mark_b`.
    pub id: String,
    pub name: String,
    /// Texture source: `project:<name>` or a path on the work drive.
    pub source: String,
    /// Base thickness along the road in metres (scaled by `MarkPlace::thick`).
    pub thick: f32,
    /// Repeat the texture along the lane width keeping its aspect ratio instead of stretching.
    pub tile: bool,
}

impl Default for CustomEntryLine {
    fn default() -> Self {
        Self { id: String::new(), name: String::new(), source: String::new(), thick: 0.5, tile: true }
    }
}

/// An end of a road, a point it bends through, or a junction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetNode {
    pub id: u64,
    pub pos: [f32; 2],
    /// Radius of the rounded corners where roads meet here, m.
    #[serde(default = "default_corner")]
    pub corner: f32,
    /// Corners with a radius of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corners: Vec<OwnCorner>,
    /// How gently the road bends through here: 1 as usual, more for a wider bend.
    #[serde(default = "default_bend", skip_serializing_if = "is_default_bend")]
    pub bend: f32,
    /// Metres the road, and the terrain under it, is raised here; it comes down to the next nodes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub raise: f32,
    /// The place and the height the road is held at here, for a road of game parts that ends at
    /// it: the ground under both would move each other else. Of no use once the point is moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<[f32; 3]>,
}

/// The radius of one corner of a junction: the one between roads `a` and `b`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnCorner {
    pub a: u64,
    pub b: u64,
    pub radius: f32,
}

fn default_bend() -> f32 {
    1.0
}

fn is_default_bend(v: &f32) -> bool {
    *v == 1.0
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

impl NetNode {
    /// The height it is held at, while it is where it was then.
    pub fn held(&self) -> Option<f32> {
        self.held.filter(|h| (h[0] - self.pos[0]).hypot(h[1] - self.pos[1]) < 0.5).map(|h| h[2])
    }

    /// The radius of the corner between roads `a` and `b`.
    pub fn corner_of(&self, a: u64, b: u64) -> f32 {
        self.corners.iter().find(|c| (c.a, c.b) == (a, b) || (c.b, c.a) == (a, b)).map_or(self.corner, |c| c.radius)
    }

    /// Gives that corner a radius of its own, or none again.
    pub fn set_corner(&mut self, a: u64, b: u64, radius: Option<f32>) {
        self.corners.retain(|c| (c.a, c.b) != (a, b) && (c.b, c.a) != (a, b));
        self.corners.extend(radius.map(|radius| OwnCorner { a, b, radius }));
    }
}

/// A road from one junction (or end) to the next, through the nodes between.
#[derive(Clone, Debug, PartialEq)]
pub struct WholeRoad {
    /// The lowest id of its parts: it stays while that part does.
    pub id: u64,
    pub edges: Vec<u64>,
    pub nodes: Vec<u64>,
    pub family: String,
    pub line: Vec<[f32; 2]>,
    /// The parts of the line that lie on the ground, not on a bridge or in a tunnel.
    pub on_ground: Vec<Vec<[f32; 2]>>,
}

/// A road between two nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetEdge {
    pub id: u64,
    pub a: u64,
    pub b: u64,
    /// The road this was a part of when a junction or point was put into it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<u64>,
    /// Road type, as the game's part names have it: `asf1`, `asf2`, `grav`...
    pub family: String,
    /// Line painted across the road where it enters a junction at its `a` end and its `b` end.
    #[serde(default, skip_serializing_if = "Marking::is_none")]
    pub mark_a: Marking,
    #[serde(default, skip_serializing_if = "Marking::is_none")]
    pub mark_b: Marking,
    /// Custom entry line id (from `RoadNet::custom_entry_lines`) at `a` or `b`. Kept apart from
    /// `mark_a`/`mark_b` so older versions still open the project cleanly.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub custom_mark_a: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub custom_mark_b: String,
    /// Where those lines lie.
    #[serde(default, skip_serializing_if = "MarkPlace::is_default")]
    pub place_a: MarkPlace,
    #[serde(default, skip_serializing_if = "MarkPlace::is_default")]
    pub place_b: MarkPlace,
    /// Markings painted on the road anywhere along it: arrows, crossings, lines, textures of
    /// one's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<RoadMark>,
    /// Signs standing where the road comes to its `a` end and its `b` end.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signs_a: Vec<RoadSign>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signs_b: Vec<RoadSign>,
    /// The bridge the whole road runs on, or the tunnel it runs through. Fields of their own, so
    /// older versions open the project and show the road on the ground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<bridge::Bridge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tunnel: Option<tunnel::Tunnel>,
    /// The terrain under the road is shaped for it; older versions leave the ground as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<bed::RoadGrade>,
    /// Per-track customization for `Rail_Track*` families; older versions ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail: Option<rail::Rail>,
    /// How the road comes up to the rails where it crosses a railway: on a concrete approach,
    /// the road ending before it (true), or itself (false); unset, on concrete where the road
    /// is not paved (see `rail::concrete_approach`). Older versions ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concrete_approach: Option<bool>,
    /// No railway crossing signs stand by the road where it crosses a railway (see
    /// `signs::crossing_signs`). Older versions ignore it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_crossing_signs: bool,
    /// The road is a carriageway of a motorway, see [`motorway`]. Older versions ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motorway: Option<motorway::Motorway>,
}

/// A marking painted on a road: one of the kinds the editor knows (`marks::KINDS`), or a
/// texture of one's own. It follows the road as it bends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoadMark {
    /// What is painted: a kind's id (`arrow_straight`, `crossing`...), or the path of a texture,
    /// on the work drive (`mymod\data\sign_ca.paa`) or any image file; it is packed into the map.
    pub kind: String,
    /// Metres along the road from its `a` end to the marking's middle.
    pub along: f32,
    /// Metres from the road's middle line to the marking's middle, to the right as the road
    /// runs from `a` to `b`.
    #[serde(default)]
    pub across: f32,
    /// Degrees turned anticlockwise from pointing along the road from `a` to `b`.
    #[serde(default)]
    pub angle: f32,
    /// Size across the road and along it, m; a width of 0 is the road's paved width.
    pub width: f32,
    pub length: f32,
}

/// A sign (a model of the game's, such as `dz\structures\signs\traffic\sign_stop_new.p3d`)
/// standing beside a road where it comes to a node, facing the coming driver.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoadSign {
    pub model: String,
    /// Metres before the line where the road enters a junction (before the node itself where
    /// there is none), along the road.
    #[serde(default = "default_sign_back")]
    pub back: f32,
    /// Metres beyond the edge of the paved road (or of the junction's paving).
    #[serde(default = "default_sign_out")]
    pub out: f32,
    /// On the coming driver's left rather than right.
    #[serde(default)]
    pub left: bool,
    /// Degrees turned from facing the coming driver, clockwise seen from above.
    #[serde(default)]
    pub turn: f32,
}

fn default_sign_back() -> f32 {
    1.0
}

fn default_sign_out() -> f32 {
    0.6
}

impl RoadSign {
    pub fn new(model: &str) -> Self {
        RoadSign { model: model.to_string(), back: default_sign_back(), out: default_sign_out(), left: false, turn: signs::default_turn(model) }
    }
}

/// Where the line across an entering road lies: measured from the edge of the road it
/// enters (the first edge of another road its driver crosses), and turned from along that
/// edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarkPlace {
    /// Metres back from that edge, towards the coming driver.
    #[serde(default = "default_mark_offset")]
    pub offset: f32,
    /// Degrees turned from along that edge, anticlockwise.
    #[serde(default)]
    pub angle: f32,
    /// Metres moved along the line, to the coming driver's right.
    #[serde(default)]
    pub shift: f32,
    /// Length of the line across the road, m; 0 for the whole incoming lane. Give-way lines
    /// take as many triangles or blocks as fit.
    #[serde(default)]
    pub length: f32,
    /// How thick the line is (along the road), as a share of the usual: 0.5 m for a stop line
    /// and blocks, 0.6 m for triangles.
    #[serde(default = "default_mark_thick")]
    pub thick: f32,
}

fn default_mark_offset() -> f32 {
    0.5
}

fn default_mark_thick() -> f32 {
    1.0
}

impl Default for MarkPlace {
    fn default() -> Self {
        MarkPlace { offset: default_mark_offset(), angle: 0.0, shift: 0.0, length: 0.0, thick: default_mark_thick() }
    }
}

impl MarkPlace {
    pub fn is_default(&self) -> bool {
        *self == MarkPlace::default()
    }
}

/// A line painted across the lane that enters a junction, as Polish road signs name them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Marking {
    /// P-12: a solid stop line.
    Stop,
    /// P-13: a give-way line of triangles pointing at the coming driver.
    GiveWayTriangles,
    /// P-14: a give-way line of short blocks.
    GiveWayBlocks,
    /// No line. Kinds a newer version knows read as this one.
    #[default]
    #[serde(other)]
    None,
}

impl Marking {
    pub fn is_none(&self) -> bool {
        *self == Marking::None
    }
    pub const ALL: [Marking; 4] = [Marking::None, Marking::Stop, Marking::GiveWayTriangles, Marking::GiveWayBlocks];
}

pub const DEFAULT_CORNER: f32 = 6.0;

fn default_corner() -> f32 {
    DEFAULT_CORNER
}

/// Folder of the generated models in the map's folder on the work drive.
pub const MODEL_FOLDER: &str = "generated_roads";

/// Most a road may turn, in degrees, and still go on through a junction as the same road.
const THROUGH_TURN: f64 = 45.0;
/// The same where all roads come from one side: the outer two go on as each other.
const OUTER_TURN: f64 = 100.0;

/// Distance between the cross-sections of a road, m.
const STEP: f64 = 2.0;
/// Longest model a road is cut into, in cross-sections.
const SECTIONS_PER_MODEL: usize = 60;

impl RoadNet {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty() && self.custom_markings.is_empty() && self.custom_entry_lines.is_empty() && self.custom_signs.is_empty()
    }

    /// The next id not in use. It does not go on from the highest one: in team work that may
    /// be someone else's, who goes on from it too.
    fn new_id(&mut self) -> u64 {
        if self.next_id == 0 {
            self.next_id = self.nodes.iter().map(|n| n.id).chain(self.edges.iter().map(|e| e.id)).max().unwrap_or(0);
        }
        loop {
            self.next_id += 1;
            let id = self.next_id;
            if !self.nodes.iter().any(|n| n.id == id) && !self.edges.iter().any(|e| e.id == id) {
                return id;
            }
        }
    }

    pub fn add_node(&mut self, pos: [f32; 2]) -> u64 {
        let id = self.new_id();
        self.nodes.push(NetNode { id, pos, corner: DEFAULT_CORNER, corners: Vec::new(), bend: 1.0, raise: 0.0, held: None });
        id
    }

    /// Joins two nodes with a road; nothing when they are the same or already joined.
    pub fn connect(&mut self, a: u64, b: u64, family: &str) -> Option<u64> {
        if a == b || self.node(a).is_none() || self.node(b).is_none() || self.edges.iter().any(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a)) {
            return None;
        }
        let id = self.new_id();
        self.edges.push(NetEdge { id, a, b, part_of: None, family: family.to_string(), mark_a: Marking::None, mark_b: Marking::None, custom_mark_a: String::new(), custom_mark_b: String::new(), place_a: MarkPlace::default(), place_b: MarkPlace::default(), marks: Vec::new(), signs_a: Vec::new(), signs_b: Vec::new(), bridge: None, tunnel: None, grade: None, rail: None, concrete_approach: None, no_crossing_signs: false, motorway: None });
        Some(id)
    }

    pub fn node(&self, id: u64) -> Option<&NetNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: u64) -> Option<&mut NetNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn edge(&self, id: u64) -> Option<&NetEdge> {
        self.edges.iter().find(|e| e.id == id)
    }

    /// Takes a node away with the roads that reach it.
    pub fn remove_node(&mut self, id: u64) {
        self.nodes.retain(|n| n.id != id);
        self.edges.retain(|e| e.a != id && e.b != id);
    }

    /// Takes a road away, and the nodes it leaves alone.
    pub fn remove_edge(&mut self, id: u64) {
        self.edges.retain(|e| e.id != id);
        let used: BTreeSet<u64> = self.edges.iter().flat_map(|e| [e.a, e.b]).collect();
        self.nodes.retain(|n| used.contains(&n.id));
    }

    /// The roads of the network, each from junction to junction.
    pub fn whole_roads(&self) -> Vec<WholeRoad> {
        let styles: HashMap<String, RoadStyle> = self.edges.iter().map(|e| (e.family.clone(), RoadStyle::builtin(&e.family))).collect();
        let lines = lines(self, &styles);
        let mut at: HashMap<u64, Vec<usize>> = HashMap::new();
        for (i, e) in lines.edges.iter().enumerate() {
            at.entry(e.a).or_default().push(i);
            at.entry(e.b).or_default().push(i);
        }
        let mut done = vec![false; lines.edges.len()];
        let mut out = Vec::new();
        // Roads with an end first, then those that run round.
        for rings in [false, true] {
            for first in 0..lines.edges.len() {
                let e = lines.edges[first];
                let Some(start) = [e.a, e.b].into_iter().find(|n| rings || at[n].len() != 2).filter(|_| !done[first]) else { continue };
                let mut road = WholeRoad { id: e.id, edges: Vec::new(), nodes: vec![start], family: e.family.clone(), line: Vec::new(), on_ground: Vec::new() };
                let mut lay = false;
                let (mut node, mut next) = (start, Some(first));
                while let Some(i) = next {
                    let (e, s) = (lines.edges[i], &lines.shapes[i]);
                    done[i] = true;
                    let forward = e.a == node;
                    let n = (s.length() / 4.0).ceil().max(1.0) as usize;
                    let begun = !road.line.is_empty();
                    for k in usize::from(begun)..=n {
                        let d = s.length() * k as f64 / n as f64;
                        let p = s.curve.at(if forward { d } else { s.length() - d }).0;
                        road.line.push([p[0] as f32, p[1] as f32]);
                    }
                    let lies = e.bridge.is_none() && e.tunnel.is_none();
                    let part = &road.line[road.line.len() - n - 1..];
                    match road.on_ground.last_mut().filter(|_| lay) {
                        Some(l) if lies => l.extend_from_slice(&part[1..]),
                        _ if lies => road.on_ground.push(part.to_vec()),
                        _ => {}
                    }
                    lay = lies;
                    road.id = road.id.min(e.id);
                    road.edges.push(e.id);
                    node = if forward { e.b } else { e.a };
                    road.nodes.push(node);
                    next = (at[&node].len() == 2).then(|| at[&node].iter().copied().find(|k| !done[*k])).flatten();
                }
                out.push(road);
            }
        }
        out
    }

    /// Raises nodes by `by` metres with the terrain under their roads, which is shaped from now
    /// on (as `grade` says) where it was not.
    pub fn raise_nodes(&mut self, nodes: &[u64], by: f32, grade: bed::RoadGrade) {
        for n in self.nodes.iter_mut().filter(|n| nodes.contains(&n.id)) {
            n.raise = ((n.raise + by) * 100.0).round() / 100.0;
        }
        let bare: Vec<u64> = self.edges.iter().filter(|e| e.grade.is_none() && (nodes.contains(&e.a) || nodes.contains(&e.b))).map(|e| e.id).collect();
        for e in &mut self.edges {
            if let Some(g) = e.grade.as_mut().filter(|_| nodes.contains(&e.a) || nodes.contains(&e.b)) {
                g.off = false;
            }
        }
        for e in bare {
            if self.edge(e).is_some_and(|e| e.grade.is_none()) {
                self.set_grade(e, Some(grade));
            }
        }
    }

    /// Puts a new node into a road at `pos`; the road becomes two of the same type. Its
    /// markings go with the part they lie on (by how far along the road `pos` is, as the
    /// crow flies), and its signs with their ends.
    pub fn split_edge(&mut self, id: u64, pos: [f32; 2]) -> Option<u64> {
        let e = self.edge(id)?;
        self.node(e.a).and(self.node(e.b))?;
        let n = self.add_node(pos);
        let second = self.new_id();
        self.cut_edge(id, n, second);
        Some(n)
    }

    /// Cuts road `id` at node `n`; the part from there on becomes road `second`.
    pub(crate) fn cut_edge(&mut self, id: u64, n: u64, second: u64) -> Option<()> {
        let e = self.edge(id)?.clone();
        let (pa, pb, pos) = (self.node(e.a)?.pos, self.node(e.b)?.pos, self.node(n)?.pos);
        let (d1, d2) = ((pos[0] - pa[0]).hypot(pos[1] - pa[1]), (pb[0] - pos[0]).hypot(pb[1] - pos[1]));
        let share = d1 / (d1 + d2).max(1e-6);
        // Metres along the road where it is split: the markings know only their own metres,
        // so the road's length is taken as the crow flies.
        let at = share * (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
        let (marks_1, marks_2): (Vec<RoadMark>, Vec<RoadMark>) = e.marks.iter().cloned().partition(|m| m.along < at);
        let marks_2 = marks_2.into_iter().map(|m| RoadMark { along: m.along - at, ..m }).collect();
        self.edges.retain(|x| x.id != id);
        // The first part stays the road it was, for what follows it.
        self.edges.push(NetEdge { id, a: e.a, b: n, part_of: e.part_of, family: e.family.clone(), mark_a: e.mark_a, mark_b: Marking::None, custom_mark_a: e.custom_mark_a.clone(), custom_mark_b: String::new(), place_a: e.place_a, place_b: MarkPlace::default(), marks: marks_1, signs_a: e.signs_a.clone(), signs_b: Vec::new(), bridge: e.bridge.clone(), tunnel: e.tunnel.clone(), grade: e.grade, rail: e.rail.clone(), concrete_approach: e.concrete_approach, no_crossing_signs: e.no_crossing_signs, motorway: e.motorway.clone() });
        for c in self.nodes.iter_mut().filter(|n| n.id == e.b).flat_map(|n| &mut n.corners) {
            for k in [&mut c.a, &mut c.b] {
                if *k == id {
                    *k = second;
                }
            }
        }
        self.edges.push(NetEdge { id: second, a: n, b: e.b, part_of: e.part_of.or(Some(id)), family: e.family, mark_a: Marking::None, mark_b: e.mark_b, custom_mark_a: String::new(), custom_mark_b: e.custom_mark_b, place_a: MarkPlace::default(), place_b: e.place_b, marks: marks_2, signs_a: Vec::new(), signs_b: e.signs_b, bridge: e.bridge, tunnel: e.tunnel, grade: e.grade, rail: e.rail, concrete_approach: e.concrete_approach, no_crossing_signs: e.no_crossing_signs, motorway: e.motorway });
        Some(())
    }

    /// The roads that make one bridge (or one tunnel) with road `edge`: joined end to end, with no
    /// other road between. Only itself when it lies on the ground.
    pub fn built_with(&self, edge: u64) -> Vec<u64> {
        let built = |e: &NetEdge| (e.bridge.is_some(), e.tunnel.is_some());
        let Some(first) = self.edge(edge) else { return Vec::new() };
        let mut out = vec![edge];
        let mut k = 0;
        while k < out.len() && built(first) != (false, false) {
            let Some(e) = self.edge(out[k]) else { break };
            for node in [e.a, e.b] {
                if self.degree(node) == 2 {
                    let next = self.edges.iter().find(|x| (x.a == node || x.b == node) && built(x) == built(first) && !out.contains(&x.id));
                    out.extend(next.map(|x| x.id));
                }
            }
            k += 1;
        }
        out
    }

    /// Puts road `edge` on a bridge or in a tunnel, or back on the ground, with the roads that
    /// make one with it. Beside a bridge (or tunnel) it was no part of, it goes on as that one.
    pub fn set_built(&mut self, edge: u64, mut bridge: Option<bridge::Bridge>, mut tunnel: Option<tunnel::Tunnel>) {
        let Some(before) = self.edge(edge).map(|e| (e.bridge.is_some(), e.tunnel.is_some())) else { return };
        let set = |net: &mut RoadNet, list: &[u64], b: &Option<bridge::Bridge>, t: &Option<tunnel::Tunnel>| {
            for e in net.edges.iter_mut().filter(|e| list.contains(&e.id)) {
                (e.bridge, e.tunnel) = (b.clone(), t.clone());
            }
        };
        if before == (bridge.is_some(), tunnel.is_some()) {
            let list = self.built_with(edge);
            return set(self, &list, &bridge, &tunnel);
        }
        set(self, &[edge], &bridge, &tunnel);
        if let Some(other) = self.built_with(edge).get(1).and_then(|id| self.edge(*id)) {
            (bridge, tunnel) = (other.bridge.clone(), other.tunnel.clone());
            set(self, &[edge], &bridge, &tunnel);
        }
    }

    /// Sets custom railway track appearance on `edge` (or resets to family defaults with `None`).
    pub fn set_rail(&mut self, edge: u64, rail: Option<rail::Rail>) {
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == edge) {
            e.rail = rail;
        }
    }

    /// The signs where road `edge` comes to node `node`.
    pub fn signs(&self, edge: u64, node: u64) -> Vec<RoadSign> {
        self.edge(edge).map_or(Vec::new(), |e| if e.a == node { e.signs_a.clone() } else if e.b == node { e.signs_b.clone() } else { Vec::new() })
    }

    pub fn set_signs(&mut self, edge: u64, node: u64, signs: Vec<RoadSign>) {
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == edge) {
            if e.a == node {
                e.signs_a = signs;
            } else if e.b == node {
                e.signs_b = signs;
            }
        }
    }

    /// The line painted where road `edge` enters node `node`.
    pub fn marking(&self, edge: u64, node: u64) -> Marking {
        self.edge(edge).map_or(Marking::None, |e| if e.a == node { e.mark_a } else if e.b == node { e.mark_b } else { Marking::None })
    }

    /// Where the line where road `edge` enters node `node` lies.
    pub fn mark_place(&self, edge: u64, node: u64) -> MarkPlace {
        self.edge(edge).map_or_else(MarkPlace::default, |e| if e.a == node { e.place_a } else if e.b == node { e.place_b } else { MarkPlace::default() })
    }

    pub fn set_mark_place(&mut self, edge: u64, node: u64, place: MarkPlace) {
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == edge) {
            if e.a == node {
                e.place_a = place;
            } else if e.b == node {
                e.place_b = place;
            }
        }
    }

    pub fn set_marking(&mut self, edge: u64, node: u64, m: Marking) {
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == edge) {
            if e.a == node {
                e.mark_a = m;
                e.custom_mark_a.clear();
            } else if e.b == node {
                e.mark_b = m;
                e.custom_mark_b.clear();
            }
        }
    }

    /// The custom entry line id painted where road `edge` enters node `node`, if any.
    pub fn custom_marking(&self, edge: u64, node: u64) -> String {
        self.edge(edge).map_or_else(String::new, |e| if e.a == node { e.custom_mark_a.clone() } else if e.b == node { e.custom_mark_b.clone() } else { String::new() })
    }

    /// Sets a custom entry line where road `edge` enters node `node`, clearing any built-in marking.
    pub fn set_custom_marking(&mut self, edge: u64, node: u64, id: String) {
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == edge) {
            if e.a == node {
                e.custom_mark_a = id;
                if !e.custom_mark_a.is_empty() {
                    e.mark_a = Marking::None;
                }
            } else if e.b == node {
                e.custom_mark_b = id;
                if !e.custom_mark_b.is_empty() {
                    e.mark_b = Marking::None;
                }
            }
        }
    }

    /// Whether road `edge` has either a built-in or a custom entry line at node `node`.
    pub fn has_entry_line(&self, edge: u64, node: u64) -> bool {
        self.marking(edge, node) != Marking::None || !self.custom_marking(edge, node).is_empty()
    }

    pub fn degree(&self, id: u64) -> usize {
        self.edges.iter().filter(|e| e.a == id || e.b == id).count()
    }

    /// The nearest node within `max` metres.
    pub fn nearest_node(&self, p: [f32; 2], max: f32) -> Option<u64> {
        self.nodes
            .iter()
            .map(|n| (n.id, (n.pos[0] - p[0]).hypot(n.pos[1] - p[1])))
            .filter(|(_, d)| *d <= max)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
}

/// How a road type looks and what it is in the game.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadStyle {
    /// Whole width, shoulders included, m.
    pub width: f32,
    pub texture: String,
    pub material: String,
    pub roadway: String,
    /// `map` property: how the in-game map draws it.
    pub map: String,
    /// Length of road one repeat of the texture covers, m.
    pub period: f32,
    /// Paved (asphalt/concrete) vs unpaved (gravel/dirt), for junction blending and bridges.
    pub paved: bool,
}

const PARTS: &str = "dz\\structures\\roads\\parts";

impl RoadStyle {
    /// The road types of the game as their 25 m parts have them, for when those cannot be read.
    pub fn builtin(family: &str) -> RoadStyle {
        if rail::is_rail(family) {
            return rail::RailSpec::of(family).to_style();
        }
        let data = |name: &str| format!("{PARTS}\\data\\{name}");
        let roadway = |name: &str| format!("dz\\surfaces\\data\\roadway\\{name}_ext.tga");
        let base = dayz_road_tool::roads::base_family(family);
        let (width, texture, material, surface, map, period, paved) = match base.as_str() {
            "asf1" => (12.0, "asf1_dashedline_ca.tga", "asf1_dashedline.rvmat", "asphalt", "main road", 12.5, true),
            "asf3" => (7.0, "asf3_clear_ca.tga", "asf3_clear.rvmat", "concrete", "road", 25.0 / 3.0, true),
            "city" => (10.0, "city_dashedline_ca.tga", "city_clear.rvmat", "concrete", "main road", 12.5, true),
            "grav" => (6.0, "grav_dirt_ca.tga", "grav_dirt.rvmat", "dirt", "track", 25.0 / 3.0, false),
            "mud" => (5.15, "mud_gravel_ca.tga", "mud_gravel.rvmat", "dirt", "track", 6.25, false),
            _ => (9.0, "asf2_dashedline_ca.tga", "asf2_dashedline.rvmat", "asphalt", "main road", 25.0 / 3.0, true),
        };
        RoadStyle { width, texture: data(texture), material: data(material), roadway: roadway(surface), map: map.into(), period, paved }
    }

    /// The look of a road part model: its width, texture and how often the texture repeats.
    pub fn from_model(m: &Model) -> Option<RoadStyle> {
        let visual = m.lods.iter().filter(|l| l.resolution < 1000.0 && !l.faces.is_empty()).min_by(|a, b| a.resolution.total_cmp(&b.resolution))?;
        let face = visual.faces.first()?;
        let span = |k: usize| visual.points.iter().map(|p| p.0[k]).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
        let (x, z) = (span(0), span(2));
        let v = visual.faces.iter().flat_map(|f| f.vertices[..f.count.min(4) as usize].iter().map(|v| v.uv[1])).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
        let (width, length, repeats) = (x.1 - x.0, z.1 - z.0, v.1 - v.0);
        if !(width > 0.5 && length > 0.5 && repeats > 0.01) {
            return None;
        }
        let roadway = m.lod(LOD_ROADWAY).and_then(|l| l.faces.first()).map(|f| f.texture.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| "dz\\surfaces\\data\\roadway\\asphalt_ext.tga".into());
        let rw_low = roadway.to_ascii_lowercase();
        let paved = rw_low.contains("asphalt") || rw_low.contains("concrete") || rw_low.contains("cobble") || rw_low.contains("tarmac");
        Some(RoadStyle {
            width,
            texture: face.texture.clone(),
            material: face.material.clone(),
            roadway,
            map: m.property("map").unwrap_or_else(|| "road".into()),
            period: length / repeats,
            paved,
        })
    }

    /// The look of a road type, read from its 25 m (or 12 m) part on the work drive when it is there.
    pub fn of(root: Option<&Path>, family: &str) -> RoadStyle {
        if let Some(r) = root {
            for folder in crate::gen::VANILLA_ROAD_FOLDERS {
                for suffix in ["25", "12"] {
                    let path = r.join(folder).join(format!("{family}_{suffix}.p3d"));
                    if let Some(style) = std::fs::read(path).ok().and_then(|b| Model::read(&b).ok()).and_then(|m| Self::from_model(&m)) {
                        return style;
                    }
                }
            }
        }
        Self::builtin(family)
    }

    /// The look of a road type, checking the project's custom roads and added straight parts
    /// before falling back to vanilla road parts on the work drive.
    pub fn of_world(root: Option<&Path>, custom: &[crate::world::CustomRoad], added: &[crate::world::RoadPart], family: &str) -> RoadStyle {
        if let Some(c) = custom.iter().find(|c| c.family.eq_ignore_ascii_case(family)) {
            return c.to_style();
        }
        if let Some(part) = added.iter().find(|p| p.family.eq_ignore_ascii_case(family) && p.category == 3) {
            let p = Path::new(&part.path);
            let full = if p.is_absolute() {
                p.to_path_buf()
            } else if let Some(r) = root {
                r.join(part.path.trim_start_matches(['\\', '/']))
            } else {
                p.to_path_buf()
            };
            if let Some(style) = std::fs::read(&full).ok().and_then(|b| Model::read(&b).ok()).and_then(|m| Self::from_model(&m)) {
                return style;
            }
        }
        Self::of(root, family)
    }
}

/// The looks of the road types a network uses.
pub fn styles(root: Option<&Path>, net: &RoadNet) -> HashMap<String, RoadStyle> {
    net.edges.iter().map(|e| e.family.clone()).collect::<BTreeSet<_>>().into_iter().map(|f| (f.clone(), RoadStyle::of(root, &f))).collect()
}

/// The looks of the road types a network uses, including custom roads and added catalog parts.
pub fn styles_with(root: Option<&Path>, net: &RoadNet, custom: &[crate::world::CustomRoad], added: &[crate::world::RoadPart]) -> HashMap<String, RoadStyle> {
    net.edges.iter().map(|e| e.family.clone()).collect::<BTreeSet<_>>().into_iter().map(|f| (f.clone(), RoadStyle::of_world(root, custom, added, &f))).collect()
}

/// The looks of the road types used in world `w`.
pub fn styles_for(root: Option<&Path>, w: &crate::world::World) -> HashMap<String, RoadStyle> {
    styles_with(root, &w.road_net, &w.custom_roads, &w.road_added)
}

type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: P, t: f64) -> P {
    [a[0] * t, a[1] * t]
}
fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: P) -> P {
    let l = len(a).max(1e-12);
    [a[0] / l, a[1] / l]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
/// A quarter turn anticlockwise (x east, z north): the left of a road heading `d`.
fn left(d: P) -> P {
    [-d[1], d[0]]
}

/// A line sampled densely, walked by distance along it.
#[derive(Clone, Debug)]
struct Curve {
    pts: Vec<P>,
    dist: Vec<f64>,
    /// The exact headings at the two ends, so roads meeting at a node share their last
    /// cross-section.
    ends: (P, P),
}

impl Curve {
    fn new(pts: Vec<P>, ends: (P, P)) -> Curve {
        let mut dist = Vec::with_capacity(pts.len());
        let mut d = 0.0;
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                d += len(sub(*p, pts[i - 1]));
            }
            dist.push(d);
        }
        Curve { pts, dist, ends }
    }
    fn length(&self) -> f64 {
        *self.dist.last().unwrap_or(&0.0)
    }
    /// How far `p` is from the line, and the way the line heads at its nearest point.
    fn nearest(&self, p: P) -> (f64, P) {
        let mut best = (f64::MAX, self.ends.0);
        for w in self.pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let ab = sub(b, a);
            let t = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
            let d = len(sub(p, add(a, mul(ab, t))));
            if d < best.0 {
                best = (d, unit(ab));
            }
        }
        best
    }
    /// The point at distance `s` and the way the line heads there.
    fn at(&self, s: f64) -> (P, P) {
        let s = s.clamp(0.0, self.length());
        if s <= 1e-9 {
            return (self.pts[0], self.ends.0);
        }
        if s >= self.length() - 1e-9 {
            return (self.pts[self.pts.len() - 1], self.ends.1);
        }
        let i = self.dist.partition_point(|d| *d < s).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let seg = (self.dist[i] - self.dist[i - 1]).max(1e-12);
        let t = ((s - self.dist[i - 1]) / seg).clamp(0.0, 1.0);
        (add(a, mul(sub(b, a), t)), unit(sub(b, a)))
    }
}

/// A road of the network as laid: its line, how wide it is, and the part of it between the
/// junctions at its ends.
#[derive(Clone, Debug)]
pub struct EdgeShape {
    pub edge: u64,
    pub half: f64,
    curve: Curve,
    pub from: f64,
    pub to: f64,
    /// Texture v at distance `s` along the line is `v0 + v_rate * s`: set so that the markings
    /// run on without a jump through bends and straight across junctions.
    pub v0: f64,
    pub v_rate: f64,
    /// The texture's u runs from the right of the line to its left instead: set so that the
    /// left of a road stays its left from road to road.
    pub u_flip: bool,
}

impl EdgeShape {
    pub fn v_at(&self, s: f64) -> f64 {
        self.v0 + self.v_rate * s
    }
    /// Texture u at the left and the right edge of the road.
    fn u_pair(&self) -> (f32, f32) {
        if self.u_flip { (1.0, 0.0) } else { (0.0, 1.0) }
    }
    /// Left and right edge at distance `s`, the line going on straight past its ends.
    fn section_ext(&self, s: f64) -> (P, P) {
        let length = self.curve.length();
        let (p, d) = if s < 0.0 {
            let (p, d) = self.curve.at(0.0);
            (add(p, mul(d, s)), d)
        } else if s > length {
            let (p, d) = self.curve.at(length);
            (add(p, mul(d, s - length)), d)
        } else {
            self.curve.at(s)
        };
        let l = left(d);
        (add(p, mul(l, self.half)), sub(p, mul(l, self.half)))
    }
    /// The way the line heads at distance `s`.
    fn heading(&self, s: f64) -> P {
        self.curve.at(s).1
    }
    /// Length of the road's line, m.
    pub fn length(&self) -> f64 {
        self.curve.length()
    }
    /// Distances of the cross-sections of the road between its junctions.
    fn stations(&self) -> Vec<f64> {
        let mut s = vec![self.from];
        let n = ((self.to - self.from) / STEP).ceil().max(1.0) as usize;
        for k in 1..=n {
            s.push(self.from + (self.to - self.from) * k as f64 / n as f64);
        }
        s
    }
    /// Left and right edge of the road at distance `s`.
    fn section(&self, s: f64) -> (P, P) {
        let (p, d) = self.curve.at(s);
        let l = left(d);
        (add(p, mul(l, self.half)), sub(p, mul(l, self.half)))
    }
    /// The centre line between the junctions, for drawing and picking.
    pub fn centre(&self) -> Vec<[f32; 2]> {
        self.stations().into_iter().map(|s| self.curve.at(s).0).map(|p| [p[0] as f32, p[1] as f32]).collect()
    }
    /// The outline of the road between the junctions: its left edge, then the right back.
    pub fn outline(&self) -> Vec<[f32; 2]> {
        self.outline_at(&self.stations())
    }
    /// The same by the sections at distances `st`.
    pub fn outline_at(&self, st: &[f64]) -> Vec<[f32; 2]> {
        let sides: Vec<(P, P)> = st.iter().map(|s| self.section(*s)).collect();
        sides.iter().map(|s| s.0).chain(sides.iter().rev().map(|s| s.1)).map(|p| [p[0] as f32, p[1] as f32]).collect()
    }
}

/// The paved area where three or more roads meet.
#[derive(Clone, Debug)]
pub struct JunctionShape {
    pub node: u64,
    pub center: [f32; 2],
    /// Anticlockwise.
    pub outline: Vec<[f32; 2]>,
    /// Points `k` of the outline where the stretch to `k + 1` is the cut across a road, not
    /// an edge of the paved area.
    pub cuts: Vec<usize>,
    /// The road type its surface takes: the widest of its roads.
    pub family: String,
    /// The roads meeting here, anticlockwise.
    pub arms: Vec<JunctionArm>,
    /// The widest road, whose surface the junction takes.
    pub main: usize,
    /// The road the main one goes on as, straight across, when there is one of its type.
    pub through: Option<usize>,
    /// Radius of the rounded corners, m.
    pub corner: f64,
    /// The rounded corners between neighbouring roads.
    pub corners: Vec<Corner>,
}

/// A rounded corner of a junction, between two of its roads (by their place in `arms`): the
/// arc, from the first road's edge to the second's, and where those edges would meet.
#[derive(Clone, Debug)]
pub struct Corner {
    pub arms: (usize, usize),
    pub arc: Vec<[f64; 2]>,
    pub point: [f64; 2],
    /// The ways the two roads' edges run out from that point.
    pub ways: ([f64; 2], [f64; 2]),
    /// The radius of the arc (0 for a sharp corner): further in than this, lines square to it
    /// cross one another.
    pub radius: f64,
}

/// A road where it meets a junction: where its own model ends and how its texture lies there,
/// so the junction's surface can carry it on.
#[derive(Clone, Debug)]
pub struct JunctionArm {
    pub edge: u64,
    pub family: String,
    pub marking: Marking,
    /// Custom entry line from the Road catalog, if one is chosen on this arm.
    pub custom_marking: Option<CustomEntryLine>,
    /// Middle of the cut across the road.
    pub center: [f64; 2],
    /// The way the road leaves the junction.
    pub out: [f64; 2],
    /// Across the road, towards the side where the texture's u is 1.
    pub u_axis: [f64; 2],
    pub width: f64,
    /// Texture v at the cut, and how it changes per metre away from the junction.
    pub v_cut: f64,
    pub v_per_out: f64,
    /// Where its line lies: a point on its middle line at the edge it is measured from, and
    /// the way that edge runs.
    pub mark_at: [f64; 2],
    pub mark_along: [f64; 2],
    pub mark_place: MarkPlace,
    /// Metres from the middle of the junction along the road to the edge it enters.
    pub join: f64,
    index: usize,
    starts: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub edges: Vec<EdgeShape>,
    pub junctions: Vec<JunctionShape>,
}

/// One road end at a node: the edge, whether it starts there, and the way it leaves.
#[derive(Clone, Copy)]
struct Arm {
    edge: usize,
    starts: bool,
    out: P,
}

/// Where the roads of the network lie: smooth lines through the nodes, cut back where they
/// meet so the junction's own surface can join them.
pub fn layout(net: &RoadNet, styles: &HashMap<String, RoadStyle>) -> Layout {
    let Lines { edges, arms, through_pairs, mut shapes } = lines(net, styles);
    let period = |i: usize| styles.get(&edges[i].family).map_or(25.0 / 3.0, |s| s.period as f64);
    // How far a junction may cut a road back: up to near its other end, or half way when a
    // junction is there too.
    let degree: HashMap<u64, usize> = arms.iter().map(|(id, l)| (*id, l.len())).collect();
    let limits: Vec<[f64; 2]> = edges
        .iter()
        .zip(&shapes)
        .map(|(e, s)| {
            let share = |other: u64| if degree.get(&other).copied().unwrap_or(0) >= 3 { 0.45 } else { 0.92 };
            let l = s.curve.length();
            [l * share(e.b), l * share(e.a)]
        })
        .collect();
    let mut junctions = Vec::new();
    for node in &net.nodes {
        let Some(list) = arms.get(&node.id) else { continue };
        // Rail tracks do not use flat asphalt junction baking: rail-only nodes act as switches
        // (arms meet continuously at the node) and mixed road+rail nodes act as level crossings
        // unless 3+ non-rail roads also meet there.
        let road_arms: Vec<Arm> = list.iter().copied().filter(|a| !rail::is_rail(&edges[a.edge].family)).collect();
        if road_arms.len() < 3 {
            continue;
        }
        if let Some(j) = junction(node, &road_arms, &edges, styles, &net.custom_entry_lines, &mut shapes, &limits, through_pairs.get(&node.id)) {
            junctions.push(j);
        }
    }
    // The texture runs on from road to road: through a node joining two, and straight across
    // a junction from the main road to the one it goes on as. (road end, node end) -> the
    // road end it goes on into, and the metres between the two.
    let mut links: HashMap<(usize, bool), (usize, bool)> = HashMap::new();
    for list in arms.values().filter(|l| l.len() == 2) {
        links.insert((list[0].edge, list[0].starts), (list[1].edge, list[1].starts));
        links.insert((list[1].edge, list[1].starts), (list[0].edge, list[0].starts));
    }
    for [a, b] in through_pairs.values() {
        links.insert(*a, *b);
        links.insert(*b, *a);
    }
    let mut done = vec![false; shapes.len()];
    for first in 0..shapes.len() {
        if done[first] {
            continue;
        }
        done[first] = true;
        let mut queue = vec![first];
        while let Some(e) = queue.pop() {
            for at_start in [true, false] {
                let Some(&(f, f_starts)) = links.get(&(e, at_start)) else { continue };
                if done[f] {
                    continue;
                }
                // The same v where the two meet, at the node.
                let se = &shapes[e];
                let target = se.v_at(if at_start { 0.0 } else { se.length() });
                // Change of v per metre going along `e` into the node and on.
                let rate = if at_start { -se.v_rate } else { se.v_rate };
                let travel = rate.signum() / period(f);
                let sf = &mut shapes[f];
                sf.v_rate = if f_starts { travel } else { -travel };
                sf.v0 = target - sf.v_rate * if f_starts { 0.0 } else { sf.length() };
                done[f] = true;
                queue.push(f);
            }
        }
    }
    // v falls the way the roads run; where a road's line runs the other way, its u is turned
    // round so its left stays its left.
    for s in &mut shapes {
        s.u_flip = s.v_rate > 0.0;
    }
    for j in &mut junctions {
        for a in &mut j.arms {
            let s = &shapes[a.index];
            a.v_cut = s.v_at(if a.starts { s.from } else { s.to });
            a.v_per_out = if a.starts { s.v_rate } else { -s.v_rate };
            let d = s.heading(if a.starts { s.from } else { s.to });
            a.u_axis = if s.u_flip { left(d) } else { mul(left(d), -1.0) };
        }
    }
    Layout { edges: shapes, junctions }
}

/// The lines of the roads, before junctions cut them, and how they meet.
struct Lines<'a> {
    edges: Vec<&'a NetEdge>,
    /// The roads at each node.
    arms: HashMap<u64, Vec<Arm>>,
    /// The two that run through a junction as one.
    through_pairs: HashMap<u64, [(usize, bool); 2]>,
    shapes: Vec<EdgeShape>,
}

/// How far from the way a railway runs a track may leave its switch and still set off along it, °.
const SWITCH_TURN: f64 = 50.0;

/// The way a track leaves a switch: a track that does not run through the node, where two
/// tracks do, sets off the way they run (as the track a turnout turns trains onto does) and
/// bends away after. `None` for other roads, and for a track that leaves at a sharp angle.
fn switch_way(list: &[Arm], arm: &Arm, pair: Option<&[(usize, bool); 2]>, edges: &[&NetEdge]) -> Option<P> {
    let pair = pair?;
    if list.len() < 3 || !rail::is_rail(&edges[arm.edge].family) || pair.contains(&(arm.edge, arm.starts)) || !pair.iter().all(|&(e, _)| rail::is_rail(&edges[e].family)) {
        return None;
    }
    let outs: Vec<P> = pair.iter().filter_map(|o| list.iter().find(|a| (a.edge, a.starts) == *o).map(|a| a.out)).collect();
    let [a, b] = outs[..] else { return None };
    let way = if dot(a, arm.out) >= dot(b, arm.out) { sub(a, b) } else { sub(b, a) };
    if len(way) < 1e-3 {
        return None;
    }
    let way = unit(way);
    (dot(way, arm.out) > SWITCH_TURN.to_radians().cos()).then_some(way)
}

fn lines<'a>(net: &'a RoadNet, styles: &HashMap<String, RoadStyle>) -> Lines<'a> {
    let pos: HashMap<u64, P> = net.nodes.iter().map(|n| (n.id, [n.pos[0] as f64, n.pos[1] as f64])).collect();
    let edges: Vec<&NetEdge> = net.edges.iter().filter(|e| matches!((pos.get(&e.a), pos.get(&e.b)), (Some(a), Some(b)) if len(sub(*a, *b)) > 0.1)).collect();
    let mut arms: HashMap<u64, Vec<Arm>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        let (a, b) = (pos[&e.a], pos[&e.b]);
        arms.entry(e.a).or_default().push(Arm { edge: i, starts: true, out: unit(sub(b, a)) });
        arms.entry(e.b).or_default().push(Arm { edge: i, starts: false, out: unit(sub(a, b)) });
    }
    // The way each road leaves its ends: through a node joining two roads the line goes on
    // smoothly; elsewhere it heads straight for its other end.
    let half = |e: &NetEdge| styles.get(&e.family).map_or(4.5, |s| s.width as f64 * 0.5);
    // At a junction, the widest road and the one of its type it goes on as straight across:
    // that road runs through the junction as through any point of it.
    let mut through_pairs: HashMap<u64, [(usize, bool); 2]> = HashMap::new();
    for (node, list) in &arms {
        if list.len() < 3 {
            continue;
        }
        // Where only tracks meet, the two that go on straightest are the line the others leave.
        if list.iter().all(|a| rail::is_rail(&edges[a.edge].family)) {
            let pairs = (0..list.len()).flat_map(|a| (a + 1..list.len()).map(move |b| (a, b)));
            let straightest = pairs.min_by(|&(a, b), &(c, d)| dot(list[a].out, list[b].out).total_cmp(&dot(list[c].out, list[d].out)));
            if let Some((a, b)) = straightest.filter(|&(a, b)| dot(list[a].out, list[b].out) < -(THROUGH_TURN.to_radians().cos())) {
                through_pairs.insert(*node, [(list[a].edge, list[a].starts), (list[b].edge, list[b].starts)]);
            }
            continue;
        }
        let partner = |m: usize| {
            (0..list.len())
                .filter(|&k| k != m && edges[list[k].edge].family == edges[list[m].edge].family)
                .filter(|&k| dot(list[k].out, list[m].out) < -(THROUGH_TURN.to_radians().cos()))
                .min_by(|&a, &b| dot(list[a].out, list[m].out).total_cmp(&dot(list[b].out, list[m].out)))
        };
        let main = (0..list.len()).max_by(|&a, &b| {
            let is_paved = |fam: &str| styles.get(fam).map_or_else(|| junction::paved(fam), |s| s.paved);
            let key = |k: usize| (is_paved(&edges[list[k].edge].family), partner(k).is_some(), half(edges[list[k].edge]));
            let (ka, kb) = (key(a), key(b));
            ka.0.cmp(&kb.0).then(ka.1.cmp(&kb.1)).then_with(|| ka.2.total_cmp(&kb.2)).then_with(|| (edges[list[b].edge].id, list[b].starts).cmp(&(edges[list[a].edge].id, list[a].starts)))
        });
        // All from one side: the two on the outside make one road round the others.
        let outer = || {
            let mut order: Vec<usize> = (0..list.len()).collect();
            order.sort_by(|&a, &b| list[a].out[1].atan2(list[a].out[0]).total_cmp(&list[b].out[1].atan2(list[b].out[0])));
            let widest = main.map(|m| half(edges[list[m].edge]))?;
            (0..order.len()).map(|k| (order[k], order[(k + 1) % order.len()])).find(|&(a, b)| {
                let (p, q) = (list[a].out, list[b].out);
                let turn = cross(p, q).atan2(dot(p, q)).rem_euclid(2.0 * PI) - PI;
                turn > 0.0
                    && turn < OUTER_TURN.to_radians()
                    && edges[list[a].edge].family == edges[list[b].edge].family
                    && half(edges[list[a].edge]) > widest - 0.01
            })
        };
        if let Some((m, t)) = main.and_then(|m| Some((m, partner(m)?))).or_else(outer) {
            through_pairs.insert(*node, [(list[m].edge, list[m].starts), (list[t].edge, list[t].starts)]);
        }
    }
    // With how much of its length a road heads that way: all of it going on straight, less the
    // sharper it turns, so a sharp turn is a tight bend and not a loop.
    let mut tangent: HashMap<(usize, bool), (P, f64)> = HashMap::new();
    for (node, list) in &arms {
        let pair = through_pairs.get(node);
        for (k, arm) in list.iter().enumerate() {
            let other = if list.len() == 2 {
                Some(list[1 - k].out)
            } else {
                pair.filter(|p| p.contains(&(arm.edge, arm.starts)))
                    .and_then(|p| {
                        let o = if p[0] == (arm.edge, arm.starts) { p[1] } else { p[0] };
                        list.iter().find(|a| (a.edge, a.starts) == o).map(|a| a.out)
                    })
                    .or_else(|| {
                        // A railway crossing a road keeps its own smooth continuation across the node.
                        rail::is_rail(&edges[arm.edge].family).then(|| {
                            list.iter()
                                .enumerate()
                                .filter(|&(j, a)| j != k && rail::is_rail(&edges[a.edge].family) && dot(a.out, arm.out) < -(THROUGH_TURN.to_radians().cos()))
                                .min_by(|(_, a), (_, b)| dot(a.out, arm.out).total_cmp(&dot(b.out, arm.out)))
                                .map(|(_, a)| a.out)
                        }).flatten()
                    })
            };
            let bend = net.node(*node).map_or(1.0, |n| n.bend as f64);
            let t = if let Some(way) = switch_way(list, arm, pair, &edges) {
                (way, bend)
            } else if let Some(other) = other {
                let t = sub(arm.out, other);
                let straight = -dot(arm.out, other);
                (if len(t) < 1e-3 { arm.out } else { unit(t) }, (0.5 * (1.0 + straight)).clamp(0.1, 1.0) * bend)
            } else {
                (arm.out, 1.0)
            };
            tangent.insert((arm.edge, arm.starts), t);
        }
    }
    let period = |i: usize| styles.get(&edges[i].family).map_or(25.0 / 3.0, |s| s.period as f64);
    let shapes: Vec<EdgeShape> = edges
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let (a, b) = (pos[&e.a], pos[&e.b]);
            let chord = len(sub(b, a));
            let ((t0, k0), (t1, k1)) = (tangent[&(i, true)], tangent[&(i, false)]);
            let (m0, m1) = (mul(t0, chord * k0), mul(t1, -chord * k1));
            let n = ((chord / 0.5).ceil() as usize).max(4);
            let pts = (0..=n)
                .map(|k| {
                    let t = k as f64 / n as f64;
                    let (t2, t3) = (t * t, t * t * t);
                    let (h00, h10, h01, h11) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, -2.0 * t3 + 3.0 * t2, t3 - t2);
                    add(add(mul(a, h00), mul(m0, h10)), add(mul(b, h01), mul(m1, h11)))
                })
                .collect();
            let curve = Curve::new(pts, (t0, mul(t1, -1.0)));
            let to = curve.length();
            EdgeShape { edge: e.id, half: half(e), curve, from: 0.0, to, v0: 0.0, v_rate: -1.0 / period(i), u_flip: false }
        })
        .collect();
    Lines { edges, arms, through_pairs, shapes }
}

/// Cuts the roads meeting at `node` back and makes the surface between them: corners rounded
/// with the node's radius between neighbouring roads, straight across where they part by
/// half a turn or more. `limits` says how far each road may be cut back from each end.
///
/// The corners are worked out along straight lines that run as the roads do where they are cut,
/// so a road bending near the junction still meets its corners; the cut and the corners are
/// found again along those lines a few times. Where a road is too short for the whole radius,
/// its corners are made smaller.
fn junction(node: &NetNode, list: &[Arm], edges: &[&NetEdge], styles: &HashMap<String, RoadStyle>, custom_lines: &[CustomEntryLine], shapes: &mut [EdgeShape], limits: &[[f64; 2]], pair: Option<&[(usize, bool); 2]>) -> Option<JunctionShape> {
    let c = [node.pos[0] as f64, node.pos[1] as f64];
    let mut arms = list.to_vec();
    arms.sort_by(|a, b| a.out[1].atan2(a.out[0]).total_cmp(&b.out[1].atan2(b.out[0])));
    let n = arms.len();
    let limit: Vec<f64> = arms.iter().map(|a| limits[a.edge][if a.starts { 0 } else { 1 }]).collect();
    let widest = arms.iter().map(|a| shapes[a.edge].half).fold(0.0, f64::max);
    let mut dirs: Vec<P> = arms.iter().map(|a| a.out).collect();
    let is_paved = |fam: &str| styles.get(fam).map_or_else(|| junction::paved(fam), |s| s.paved);
    // Where those lines begin: the node, or beside it when the road bends on its way out.
    let mut origins: Vec<P> = vec![c; n];
    // Room on each road for its end to fade out over the roads it meets: past where its edges
    // cross theirs, and a few metres more for gravel and dirt meeting asphalt, which thin out
    // onto a strip of that asphalt before it.
    let room: Vec<f64> = (0..n)
        .map(|i| {
            let (di, hi) = (arms[i].out, shapes[arms[i].edge].half);
            let unpaved = !is_paved(&edges[arms[i].edge].family);
            (0..n)
                .filter(|&k| k != i)
                .filter_map(|k| {
                    let dk = arms[k].out;
                    let sin = cross(dk, di).abs();
                    let more = if unpaved && is_paved(&edges[arms[k].edge].family) { 3.8 } else { 1.2 };
                    (sin >= 0.3).then(|| (shapes[arms[k].edge].half + hi * dot(di, dk).abs()) / sin + more)
                })
                .fold(0.0, f64::max)
        })
        .collect();
    // For each gap between an arm and the next one anticlockwise: the corner of their edges,
    // how far along each it is, the length of the rounding along each, and its radius.
    let mut gaps: Vec<Option<(P, f64, f64, f64, f64)>> = vec![None; n];
    // The road and the one it goes on as straight across: between them the side follows their
    // edge as it bends, with no corner.
    let paired = |k: usize| pair.is_some_and(|p| p.contains(&(arms[k].edge, arms[k].starts)));
    let mut reach = vec![0.0f64; n];
    for _ in 0..8 {
        let mut reach_left = vec![0.0f64; n];
        let mut reach_right = vec![0.0f64; n];
        for i in 0..n {
            let j = (i + 1) % n;
            gaps[i] = None;
            let (di, dj) = (dirs[i], dirs[j]);
            let (hi, hj) = (shapes[arms[i].edge].half, shapes[arms[j].edge].half);
            let mut theta = cross(di, dj).atan2(dot(di, dj));
            if theta <= 0.0 {
                theta += 2.0 * PI;
            }
            if theta >= PI - 0.05 || paired(i) && paired(j) {
                continue;
            }
            // The left edge of arm i meets the right edge of arm j.
            let rhs = add(sub(origins[j], origins[i]), sub(mul(left(dj), -hj), mul(left(di), hi)));
            let det = -cross(di, dj);
            let s = cross(rhs, mul(dj, -1.0)) / det;
            let u = cross(di, rhs) / det;
            // Roads too short for even the sharp corner: straight across between their cuts.
            if s > limit[i] - 0.5 || u > limit[j] - 0.5 {
                continue;
            }
            let r = node.corner_of(edges[arms[i].edge].id, edges[arms[j].edge].id).max(0.0) as f64;
            let half_turn = (theta * 0.5).tan();
            let tan_len = (r / half_turn).min(limit[i] - 1.0 - s).min(limit[j] - 1.0 - u).max(0.0);
            let corner = add(origins[i], add(mul(left(di), hi), mul(di, s)));
            gaps[i] = Some((corner, s, u, tan_len, tan_len * half_turn));
            reach_left[i] = s + tan_len;
            reach_right[j] = u + tan_len;
        }
        for i in 0..n {
            let shape = &shapes[arms[i].edge];
            let length = shape.curve.length();
            reach[i] = (reach_left[i].max(reach_right[i]) + 1.0).max(widest).max(room[i]).min(limit[i]);
            // Along the way the road runs where it is cut.
            let (p, d) = shape.curve.at(if arms[i].starts { reach[i] } else { length - reach[i] });
            dirs[i] = if arms[i].starts { d } else { mul(d, -1.0) };
            origins[i] = sub(p, mul(dirs[i], reach[i]));
        }
    }
    let mut corners: Vec<Vec<P>> = vec![Vec::new(); n];
    let mut corner_list = Vec::new();
    for i in 0..n {
        let Some((corner, _, _, tan_len, radius)) = gaps[i] else { continue };
        let j = (i + 1) % n;
        let (di, dj) = (dirs[i], dirs[j]);
        let (ti, tj) = (add(corner, mul(di, tan_len)), add(corner, mul(dj, tan_len)));
        let mut pts = vec![ti];
        if radius > 0.01 {
            let mut theta = cross(di, dj).atan2(dot(di, dj));
            if theta <= 0.0 {
                theta += 2.0 * PI;
            }
            let centre = add(corner, mul(unit(add(di, dj)), radius / (theta * 0.5).sin()));
            let (a0, a1) = ((ti[1] - centre[1]).atan2(ti[0] - centre[0]), (tj[1] - centre[1]).atan2(tj[0] - centre[0]));
            let mut sweep = a1 - a0;
            while sweep > PI {
                sweep -= 2.0 * PI;
            }
            while sweep < -PI {
                sweep += 2.0 * PI;
            }
            let steps = ((sweep.abs() / 0.15).ceil() as usize).max(2);
            for k in 1..steps {
                let a = a0 + sweep * k as f64 / steps as f64;
                pts.push(add(centre, [radius * a.cos(), radius * a.sin()]));
            }
        }
        pts.push(tj);
        corner_list.push(Corner { arms: (i, j), arc: pts.clone(), point: corner, ways: (di, dj), radius: if radius > 0.01 { radius } else { 0.0 } });
        corners[i] = pts;
    }
    let mut outline: Vec<P> = Vec::new();
    let mut cuts = Vec::with_capacity(n);
    let mut out_arms = Vec::with_capacity(n);
    for (i, arm) in arms.iter().enumerate() {
        let shape = &mut shapes[arm.edge];
        let length = shape.curve.length();
        let cut_at = reach[i];
        // The cut across the road, on its own line.
        let (p, d) = shape.curve.at(if arm.starts { cut_at } else { length - cut_at });
        let out = if arm.starts { d } else { mul(d, -1.0) };
        let l = left(out);
        if arm.starts {
            shape.from = cut_at;
        } else {
            shape.to = length - cut_at;
        }
        cuts.push(outline.len());
        outline.push(sub(p, mul(l, shape.half)));
        outline.push(add(p, mul(l, shape.half)));
        let e = edges[arm.edge];
        let custom_id = if arm.starts { &e.custom_mark_a } else { &e.custom_mark_b };
        let custom_marking = (!custom_id.is_empty()).then(|| {
            custom_lines.iter().find(|c| c.id == *custom_id).cloned().unwrap_or_else(|| CustomEntryLine {
                id: custom_id.clone(),
                name: crate::pictures::shown_name(custom_id),
                source: custom_id.clone(),
                ..Default::default()
            })
        });
        out_arms.push(JunctionArm {
            edge: e.id,
            family: e.family.clone(),
            marking: if arm.starts { e.mark_a } else { e.mark_b },
            custom_marking,
            mark_place: if arm.starts { e.place_a } else { e.place_b },
            join: 0.0,
            // Square across the road at its cut, until the edge it enters is known below.
            mark_at: p,
            mark_along: left(out),
            center: p,
            out,
            // The texture's u runs from the left of the line's own heading to its right.
            u_axis: mul(left(d), -1.0),
            width: shape.half * 2.0,
            v_cut: 0.0,
            v_per_out: 0.0,
            index: arm.edge,
            starts: arm.starts,
        });
        // Along the left edge back to the rounded corner, round it, then out along the right
        // edge of the next road up to its cut.
        outline.extend(corners[i].iter().copied());
        // Between a road and the one it goes on as, the side follows their edge as they bend. So
        // it does where all roads come from one side: round the node, not straight past it.
        let next = (i + 1) % n;
        let leaves = |k: usize| {
            let sh = &shapes[arms[k].edge];
            if arms[k].starts { sh.heading(0.0) } else { mul(sh.heading(sh.length()), -1.0) }
        };
        let (li, lj) = (leaves(i), leaves(next));
        let turn = cross(li, lj).atan2(dot(li, lj)).rem_euclid(2.0 * PI) - PI;
        let round = !(paired(i) && paired(next)) && turn > 0.1;
        if corners[i].is_empty() && (round || paired(i) && paired(next)) {
            // The edge on a road's left (`true`) or right as it leaves the junction, `d` metres out.
            let edge_at = |k: usize, d: f64, out_left: bool| {
                let sh = &shapes[arms[k].edge];
                let s = if arms[k].starts { d } else { sh.length() - d };
                let (l, r) = sh.section_ext(s);
                if out_left == arms[k].starts { l } else { r }
            };
            for d in stations_between(reach[i], 0.0).into_iter().skip(1) {
                outline.push(edge_at(i, d, true));
            }
            if round {
                let (hi, hj) = (shapes[arms[i].edge].half, shapes[arms[next].edge].half);
                let from = left(li)[1].atan2(left(li)[0]);
                let steps = (turn / 0.15).ceil() as usize;
                for k in 1..=steps {
                    let t = k as f64 / steps as f64;
                    let a = from + turn * t;
                    outline.push(add(c, mul([a.cos(), a.sin()], hi + (hj - hi) * t)));
                }
            }
            let back: Vec<f64> = stations_between(0.0, reach[next]);
            for d in back.iter().skip(1).take(back.len().saturating_sub(2)) {
                outline.push(edge_at(next, *d, false));
            }
        }
    }
    // The widest road leads; with one of its own type straight across, it goes on through.
    // The road one of its own type goes on as straight across, if any.
    let partner = |m: usize| {
        (0..n)
            .filter(|&k| k != m && out_arms[k].family == out_arms[m].family)
            .filter(|&k| dot(out_arms[k].out, out_arms[m].out) < -(THROUGH_TURN.to_radians().cos()))
            .min_by(|&a, &b| dot(out_arms[a].out, out_arms[m].out).total_cmp(&dot(out_arms[b].out, out_arms[m].out)))
    };
    // The widest road leads; of equally wide ones, one that goes on straight across. The pair
    // the roads' lines were made for, when there is one.
    let find = |e: (usize, bool)| arms.iter().position(|a| (a.edge, a.starts) == e);
    let (main, through) = match pair.and_then(|p| Some((find(p[0])?, find(p[1])?))) {
        Some((m, t)) => (m, Some(t)),
        None => {
            let main = (0..n).max_by(|&a, &b| {
                let key = |k: usize| (is_paved(&out_arms[k].family), partner(k).is_some(), out_arms[k].width);
                let (ka, kb) = (key(a), key(b));
                ka.0.cmp(&kb.0).then(ka.1.cmp(&kb.1)).then_with(|| ka.2.total_cmp(&kb.2)).then_with(|| b.cmp(&a))
            })?;
            (main, partner(main))
        }
    };
    let family = out_arms[main].family.clone();
    // The edge each road enters: of the other roads, the edge line its driver crosses first.
    // A road meeting here only reaches back over the middle when it goes on straight across.
    let full = |k: usize| k == main && through.is_some() || Some(k) == through;
    for k in 0..n {
        let dk = out_arms[k].out;
        let mut best: Option<(f64, P)> = None;
        for jj in 0..n {
            let dj = out_arms[jj].out;
            let s = dot(dk, left(dj));
            if jj == k || s.abs() < 0.3 {
                continue;
            }
            let t = out_arms[jj].width * (0.5 - junction::PAVED) / s.abs();
            let along_j = dot(mul(dk, t), dj);
            if !full(jj) && along_j < -out_arms[k].width * 0.5 {
                continue;
            }
            if best.is_none_or(|b| t > b.0) {
                best = Some((t, dj));
            }
        }
        if let Some((t, along)) = best {
            out_arms[k].mark_at = add(c, mul(dk, t));
            out_arms[k].mark_along = along;
            out_arms[k].join = t;
        }
    }
    // A road coming into one that goes on across enters that road's own edge as it bends: where
    // it leaves that road's asphalt, not a straight line.
    if let Some(t_arm) = through {
        let inner = out_arms[main].width * (0.5 - junction::PAVED);
        for k in (0..n).filter(|&k| !full(k)) {
            let dk = out_arms[k].out;
            let mut t = 0.0;
            while t < reach[k] {
                let p = add(c, mul(dk, t));
                let (d, heading) = [main, t_arm].iter().map(|&m| shapes[arms[m].edge].curve.nearest(p)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                if d >= inner {
                    out_arms[k].mark_at = p;
                    out_arms[k].mark_along = heading;
                    out_arms[k].join = t;
                    break;
                }
                t += 0.05;
            }
        }
    }
    let f = |p: P| [p[0] as f32, p[1] as f32];
    Some(JunctionShape { node: node.id, center: f(c), outline: outline.into_iter().map(f).collect(), cuts, family, arms: out_arms, main, through, corner: node.corner.max(0.0) as f64, corners: corner_list })
}

/// A generated model and where it stands: its origin on the map.
#[derive(Clone)]
pub struct Piece {
    pub origin: [f32; 2],
    /// Height its origin is at, when it keeps its shape (bridges, tunnels); the others lie on
    /// the ground.
    pub height: Option<f32>,
    /// Under the terrain, which the game has to be told to draw it.
    pub underground: bool,
    pub model: Model,
    /// Textures painted for it, by the path its faces name them with.
    pub textures: Vec<(String, std::sync::Arc<junction::Image>)>,
    /// Materials made for it (`.rvmat` text), by the path its faces name them with.
    pub materials: Vec<(String, String)>,
    /// Lies over the roads (markings): views that draw see-through faces without keeping
    /// their depth draw it after them, so it stays on top.
    pub over_roads: bool,
    /// What it is packed with.
    pub part: packing::Part,
}

/// The model of flat road faces: `points` on the map, the same texture coordinates in every
/// face's LODs, and LB, PB, LE and PE when the piece has ends.
fn road_model(points: &[P], uv: &[[f32; 2]], triangles: &[[u32; 3]], style: &RoadStyle, (texture, material): (&str, &str), ports: Option<[u32; 4]>) -> Piece {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let local: Vec<[f32; 3]> = points.iter().map(|p| [(p[0] - origin[0]) as f32, 0.0, (p[1] - origin[1]) as f32]).collect();
    let mut visual = Lod::new(0.0);
    visual.add_triangles(&local, uv, triangles, POINT_ON_SURFACE, texture, material);
    visual.set_property("class", "road");
    visual.set_property("map", &style.map);
    visual.add_uv_set();
    let mut geometry = Lod::new(LOD_GEOMETRY);
    geometry.set_property("class", "road");
    geometry.set_property("map", &style.map);
    geometry.add_empty_tag("#Mass#");
    geometry.add_uv_set();
    let mut lods = vec![visual, geometry];
    if let Some(ports) = ports {
        let mut memory = Lod::new(LOD_MEMORY);
        memory.add_points(&ports.map(|i| local[i as usize]), POINT_ON_SURFACE);
        for (k, name) in ["LB", "PB", "LE", "PE"].iter().enumerate() {
            memory.add_selection(name, &[k as u32]);
        }
        memory.add_uv_set();
        lods.push(memory);
    }
    let mut roadway = Lod::new(LOD_ROADWAY);
    roadway.add_triangles(&local, uv, triangles, POINT_ON_SURFACE, &style.roadway, "");
    roadway.add_uv_set();
    lods.push(roadway);
    Piece { origin: [origin[0] as f32, origin[1] as f32], height: None, underground: false, model: Model { lods }, textures: Vec::new(), materials: Vec::new(), over_roads: false, part: packing::Part::Roads }
}

/// What [`pieces_told`] tells it makes, in turn.
pub const PIECES_STAGES: [&str; 5] = ["Bridges", "Tunnels", "Railways", "Roads", "Junctions and markings"];

/// The models of the whole network, standing on `ground`: each road cut into pieces of about a hundred metres, and
/// one for each junction (see [`junction`]), whose textures are saved under the map
/// `map_id`. The road textures are read with `textures`; without them the ends of roads in a
/// junction do not fade.
pub fn pieces(net: &RoadNet, styles: &HashMap<String, RoadStyle>, textures: Option<&junction::Textures>, ground: &Ground, map_id: &str) -> Vec<Piece> {
    pieces_told(net, styles, textures, ground, map_id, &|_, _| {})
}

/// The same, telling `tell` how far it got (0 to 1) and what it makes now (`PIECES_STAGES`).
pub fn pieces_told(net: &RoadNet, styles: &HashMap<String, RoadStyle>, textures: Option<&junction::Textures>, ground: &Ground, map_id: &str, tell: &(dyn Fn(f32, &str) + Sync)) -> Vec<Piece> {
    tell(0.0, PIECES_STAGES[0]);
    let lay = layout(net, styles);
    let fallback = RoadStyle::builtin("asf2");
    let style_of = |family: &str| styles.get(family).unwrap_or(&fallback);
    let folder = format!("{}\\{MODEL_FOLDER}", map_id.to_ascii_lowercase());
    // When a custom road uses a picture kept in the project (`project:<name>`), pack it as a
    // generated road texture so both the editor view and the built PBO find it.
    let mut extra_road_textures: HashMap<String, std::sync::Arc<junction::Image>> = HashMap::new();
    let mut packed_styles = styles.clone();
    for s in packed_styles.values_mut() {
        if crate::pictures::name_in(s.texture.trim()).is_some() || Path::new(s.texture.trim()).is_absolute() {
            if let Some(img) = textures.and_then(|t| t.image(&s.texture)) {
                let name = format!("{folder}\\r_{:016x}_ca.paa", junction::fnv(&img.rgba));
                extra_road_textures.insert(name.clone(), img);
                s.texture = name;
            }
        }
    }
    let attach_extra = |p: &mut Piece| {
        if extra_road_textures.is_empty() {
            return;
        }
        let mut seen = BTreeSet::new();
        for l in &p.model.lods {
            for f in &l.faces {
                if let Some(img) = extra_road_textures.get(&f.texture) {
                    if seen.insert(f.texture.clone()) && !p.textures.iter().any(|(n, _)| *n == f.texture) {
                        p.textures.push((f.texture.clone(), img.clone()));
                    }
                }
            }
        }
    };
    use rayon::prelude::*;
    let since = textures.map(|t| t.start());
    let has_tunnels = net.edges.iter().any(|e| e.tunnel.is_some());
    let has_rails = net.edges.iter().any(|e| rail::is_rail(&e.family) && e.bridge.is_none() && e.tunnel.is_none());
    let ((mut bridge_out, (mut tunnel_out, tunnel_holes)), (mut tracks, approaches)) = rayon::join(
        || {
            rayon::join(
                || {
                    let mut v = bridge::pieces(net, &lay, &packed_styles, textures, ground, map_id);
                    v.iter_mut().for_each(|p| {
                        p.part = packing::Part::Bridges;
                        attach_extra(p);
                    });
                    v
                },
                || {
                    let mut v = tunnel::pieces(net, &lay, styles, textures, ground, map_id);
                    v.iter_mut().for_each(|p| {
                        p.part = packing::Part::Tunnels;
                        attach_extra(p);
                    });
                    let holes = if has_tunnels { tunnel::holes(net, &lay, ground) } else { Default::default() };
                    (v, holes)
                },
            )
        },
        || {
            if has_rails {
                rail::pieces_and_approaches(net, &lay, &packed_styles, textures, ground, map_id)
            } else {
                Default::default()
            }
        },
    );
    tell(0.3, PIECES_STAGES[2]);
    let mut out = Vec::with_capacity(bridge_out.len() + tunnel_out.len() + tracks.len() + lay.edges.len());
    out.append(&mut bridge_out);
    out.append(&mut tunnel_out);
    let hole_cell = ground.cell();
    tell(0.5, PIECES_STAGES[3]);
    // Precompute edge lookup and node degrees once (avoids O(E^2) linear scans).
    let edge_by_id: HashMap<u64, _> = net.edges.iter().map(|e| (e.id, e)).collect();
    let mut degree_by_id: HashMap<u64, usize> = HashMap::with_capacity(net.nodes.len());
    for e in &net.edges {
        *degree_by_id.entry(e.a).or_insert(0) += 1;
        *degree_by_id.entry(e.b).or_insert(0) += 1;
    }
    let mut cuts_by_edge: HashMap<usize, Vec<(f64, f64)>> = HashMap::new();
    for &(k, lo, hi) in &approaches {
        cuts_by_edge.entry(k).or_default().push((lo, hi));
    }
    for cuts in cuts_by_edge.values_mut() {
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let edge_results: Vec<(Vec<Piece>, Vec<(&EdgeShape, &RoadStyle, f64, f64, bool)>)> = lay
        .edges
        .par_iter()
        .enumerate()
        .map(|(k, shape)| {
            let mut local_out = Vec::new();
            let mut local_caps = Vec::new();
            let Some(&edge) = edge_by_id.get(&shape.edge) else {
                return (local_out, local_caps);
            };
            let style = packed_styles.get(&edge.family).unwrap_or(&fallback);
            if shape.to - shape.from < 0.05 || edge.bridge.is_some() || edge.tunnel.is_some() {
                return (local_out, local_caps);
            }
            if rail::is_rail(&edge.family) {
                // Invisible `on surface` roadway strip underneath the 3D ballast embankment so tall
                // terrain grass never pokes up through the sleepers in-game.
                let unseen = RoadStyle { texture: "#(argb,8,8,3)color(0.3,0.3,0.3,0,CA)".into(), ..style_of(&edge.family).clone() };
                strip(shape, &unseen, &shape.stations(), &mut local_out);
                return (local_out, local_caps);
            }
            // Free road ends (degree 1) get a fading end cap (like DayZ `*_6konec`) so the paving
            // tapers cleanly instead of stopping with a sharp cut.
            let avail = shape.to - shape.from;
            let free_a = degree_by_id.get(&edge.a).copied().unwrap_or(0) == 1 && shape.from <= 1e-3;
            let free_b = degree_by_id.get(&edge.b).copied().unwrap_or(0) == 1 && (shape.length() - shape.to).abs() <= 1e-3;
            let share = if free_a && free_b { 0.5 } else { 1.0 };
            let cap_a = if free_a && avail >= 1.0 { junction::END_CAP_LEN.min(avail * share) } else { 0.0 };
            let cap_b = if free_b && avail >= 1.0 { junction::END_CAP_LEN.min(avail * share) } else { 0.0 };
            let main_from = shape.from + cap_a;
            let main_to = shape.to - cap_b;
            let raw_style = style_of(&edge.family);
            if cap_a >= 0.5 {
                local_caps.push((shape, raw_style, shape.from, main_from, true));
            }
            if cap_b >= 0.5 {
                local_caps.push((shape, raw_style, main_to, shape.to, false));
            }
            // Normal roads stay `on surface`; where one crosses a tunnel's hole cells, the tunnel's
            // `approach()` house model patches the missing stretch over `around()`.
            // Not onto the concrete: its end goes down into the ground, so no gap shows.
            let empty_cuts: &[(f64, f64)] = &[];
            let cuts = cuts_by_edge.get(&k).map(Vec::as_slice).unwrap_or(empty_cuts);
            let mut from = main_from;
            for &(lo, hi) in cuts.iter().chain(std::iter::once(&(main_to, f64::MAX))) {
                let to = lo.min(main_to);
                if to - from > 0.05 {
                    let before = local_out.len();
                    strip(shape, style, &stations_between(from, to), &mut local_out);
                    local_out[before..].iter_mut().for_each(attach_extra);
                }
                from = from.max(hi);
            }
            (local_out, local_caps)
        })
        .collect();
    let mut end_caps: Vec<(&EdgeShape, &RoadStyle, f64, f64, bool)> = Vec::new();
    for (mut lo, mut lc) in edge_results {
        out.append(&mut lo);
        end_caps.append(&mut lc);
    }
    // Under the ends of bridges and tunnels, where the ground is close to their road: the game
    // grows no grass where there is a road, also one that cannot be seen.
    for (shape, stations) in built_on_ground(net, &lay, ground) {
        let Some(&edge) = edge_by_id.get(&shape.edge) else { continue };
        let unseen = RoadStyle { texture: "#(argb,8,8,3)color(0.3,0.3,0.3,0,CA)".into(), ..style_of(&edge.family).clone() };
        strip(&shape, &unseen, &stations, &mut out);
    }
    // 3D railway track models for all on-ground `Rail_Track*` edges.
    if has_rails {
        if !tunnel_holes.is_empty() {
            tracks.par_iter_mut().for_each(|p| {
                let touches = p.model.lods.iter().flat_map(|l| &l.points).any(|(q, _)| {
                    point_over_hole([(p.origin[0] + q[0]) as f64, (p.origin[1] + q[2]) as f64], &tunnel_holes, hole_cell)
                });
                if touches {
                    p.underground = true;
                }
            });
        }
        out.extend(tracks);
    }
    // Junctions, end caps and markings each on their own core: their textures take the time.
    // Reuse unchanged pieces via `Textures::cached_pieces` so editing one node/road does not
    // rebuild untouched junctions, end caps or entry markings.
    tell(0.6, PIECES_STAGES[4]);
    let hash_style = |st: &RoadStyle, h: &mut std::collections::hash_map::DefaultHasher| {
        use std::hash::Hash;
        st.texture.hash(h);
        st.material.hash(h);
        st.roadway.hash(h);
        st.width.to_bits().hash(h);
        st.period.to_bits().hash(h);
        st.paved.hash(h);
        st.map.hash(h);
    };
    let hash_arm = |a: &JunctionArm, h: &mut std::collections::hash_map::DefaultHasher| {
        use std::hash::Hash;
        a.edge.hash(h);
        a.family.hash(h);
        a.center.map(f64::to_bits).hash(h);
        a.out.map(f64::to_bits).hash(h);
        a.u_axis.map(f64::to_bits).hash(h);
        a.width.to_bits().hash(h);
        a.v_cut.to_bits().hash(h);
        a.v_per_out.to_bits().hash(h);
        a.mark_at.map(f64::to_bits).hash(h);
        a.mark_along.map(f64::to_bits).hash(h);
        a.join.to_bits().hash(h);
        a.starts.hash(h);
        if let Ok(json) = serde_json::to_vec(&(&a.marking, &a.custom_marking, &a.mark_place)) {
            json.hash(h);
        }
    };
    let hash_holes_box = |lo: [f64; 2], hi: [f64; 2], h: &mut std::collections::hash_map::DefaultHasher| {
        use std::hash::Hash;
        if tunnel_holes.is_empty() {
            0u8.hash(h);
            return;
        }
        1u8.hash(h);
        hole_cell.to_bits().hash(h);
        let pad = hole_cell * 2.0;
        let x0 = ((lo[0] - pad) / hole_cell).floor().max(0.0) as u32;
        let x1 = ((hi[0] + pad) / hole_cell).ceil().max(0.0) as u32;
        let z0 = ((lo[1] - pad) / hole_cell).floor().max(0.0) as u32;
        let z1 = ((hi[1] + pad) / hole_cell).ceil().max(0.0) as u32;
        for c in &tunnel_holes {
            if c[0] >= x0 && c[0] <= x1 && c[1] >= z0 && c[1] <= z1 {
                c.hash(h);
                let cx = (c[0] as f64 + 0.5) * hole_cell;
                let cz = (c[1] as f64 + 0.5) * hole_cell;
                ground.height([cx, cz]).to_bits().hash(h);
            }
        }
    };
    out.par_extend(lay.junctions.par_iter().map(|j| {
        let build = || {
            let mut p = junction::model(j, &lay, styles, textures, map_id);
            if !tunnel_holes.is_empty() {
                lift_piece_over_holes(&mut p, ground, &tunnel_holes, hole_cell);
            }
            p
        };
        let Some(t) = textures else { return build() };
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        "junc".hash(&mut h);
        map_id.hash(&mut h);
        j.node.hash(&mut h);
        j.family.hash(&mut h);
        j.main.hash(&mut h);
        j.through.hash(&mut h);
        j.cuts.hash(&mut h);
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &j.outline {
            p[0].to_bits().hash(&mut h);
            p[1].to_bits().hash(&mut h);
            lo[0] = lo[0].min(p[0] as f64);
            lo[1] = lo[1].min(p[1] as f64);
            hi[0] = hi[0].max(p[0] as f64);
            hi[1] = hi[1].max(p[1] as f64);
        }
        for a in &j.arms {
            hash_arm(a, &mut h);
            hash_style(style_of(&a.family), &mut h);
            if let Some(es) = lay.edges.iter().find(|e| e.edge == a.edge) {
                es.from.to_bits().hash(&mut h);
                es.to.to_bits().hash(&mut h);
                for q in &es.curve.pts {
                    q[0].to_bits().hash(&mut h);
                    q[1].to_bits().hash(&mut h);
                }
            }
        }
        hash_holes_box(lo, hi, &mut h);
        t.cached_pieces(h.finish(), || vec![build()]).into_iter().next().unwrap()
    }));
    out.par_extend(end_caps.par_iter().map(|&(shape, raw_style, from, to, fade_to_start)| {
        let build = || {
            let mut p = junction::end_cap(shape, raw_style, from, to, fade_to_start, textures, map_id);
            if !tunnel_holes.is_empty() {
                lift_piece_over_holes(&mut p, ground, &tunnel_holes, hole_cell);
            }
            attach_extra(&mut p);
            p
        };
        let Some(t) = textures else { return build() };
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        "cap".hash(&mut h);
        map_id.hash(&mut h);
        shape.edge.hash(&mut h);
        shape.half.to_bits().hash(&mut h);
        from.to_bits().hash(&mut h);
        to.to_bits().hash(&mut h);
        fade_to_start.hash(&mut h);
        hash_style(raw_style, &mut h);
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for q in &shape.curve.pts {
            q[0].to_bits().hash(&mut h);
            q[1].to_bits().hash(&mut h);
            lo[0] = lo[0].min(q[0]);
            lo[1] = lo[1].min(q[1]);
            hi[0] = hi[0].max(q[0]);
            hi[1] = hi[1].max(q[1]);
        }
        hash_holes_box(lo, hi, &mut h);
        t.cached_pieces(h.finish(), || vec![build()]).into_iter().next().unwrap()
    }));
    out.par_extend(lay.junctions.par_iter().filter_map(|j| {
        let Some(t) = textures else { return marks::entries(j, styles, textures, map_id) };
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        "jmarks".hash(&mut h);
        map_id.hash(&mut h);
        j.node.hash(&mut h);
        j.main.hash(&mut h);
        for a in &j.arms {
            hash_arm(a, &mut h);
            hash_style(style_of(&a.family), &mut h);
        }
        t.cached_pieces(h.finish(), || marks::entries(j, styles, textures, map_id).into_iter().collect()).into_iter().next()
    }));
    let marked: Vec<_> = lay.edges.iter().enumerate().filter_map(|(k, s)| Some((k, s, *edge_by_id.get(&s.edge)?))).filter(|(_, _, e)| !e.marks.is_empty()).collect();
    let decks = structure::Decks::of(net, &lay, ground);
    out.par_extend(marked.par_iter().filter_map(|(k, shape, edge)| {
        let mut p = marks::model(edge, shape, style_of(&edge.family), textures, map_id)?;
        decks.lay_on(*k, &mut p);
        Some(p)
    }));
    if let (Some(t), Some(since)) = (textures, since) {
        t.settled(since);
    }
    out
}

/// The surface at the ends of bridges and tunnels (`made`: the models of the network) again, as
/// ramps that rise towards the road on the ground. Only for the views: they draw roads a few
/// centimetres over the ground, which would leave a step there.
pub fn joints(net: &RoadNet, styles: &HashMap<String, RoadStyle>, ground: &Ground, made: &[Piece]) -> Vec<Piece> {
    const LONG: f64 = 2.0;
    const HIGH: f64 = 0.07;
    let lay = layout(net, styles);
    let mut out = Vec::new();
    for r in bridge::bridges(net, &lay, ground).into_iter().chain(tunnel::tunnels(net, &lay, ground)) {
        for end in [0.0, r.length] {
            let (from, heading) = r.at(&lay, end);
            let inward = if end > 0.0 { mul(heading, -1.0) } else { heading };
            // How far in from the end a point of the surface is; none for any other point.
            let inside = |p: structure::V| {
                let v = sub([p[0], p[2]], from);
                let (off, beside) = (dot(v, inward), cross(heading, v));
                let floor = r.floor(&lay, ground, (end - off).abs(), beside);
                (off > -0.01 && off < LONG + 0.01 && beside.abs() < 20.0 && (p[1] - floor).abs() < 0.02).then_some(off)
            };
            for p in made {
                let Some(height) = p.height.filter(|_| !p.over_roads) else { continue };
                if len(sub(p.origin.map(f64::from), from)) > 60.0 {
                    continue;
                }
                let Some(whole) = p.model.lods.first() else { continue };
                let at = |q: [f32; 3]| [(p.origin[0] + q[0]) as f64, (height + q[1]) as f64, (p.origin[1] + q[2]) as f64];
                let mut l = Lod::new(1.0);
                for f in &whole.faces {
                    let corners = &f.vertices[..f.count as usize];
                    let offs: Vec<f64> = corners.iter().map_while(|v| inside(at(whole.points[v.point as usize].0))).collect();
                    if offs.len() < corners.len() {
                        continue;
                    }
                    let mut f = f.clone();
                    for (v, off) in f.vertices.iter_mut().zip(offs) {
                        let mut q = whole.points[v.point as usize].0;
                        q[1] += (HIGH * (1.0 - off / LONG).clamp(0.0, 1.0) + 0.008) as f32;
                        l.normals.push(whole.normals[v.normal as usize]);
                        l.points.push((q, 0));
                        (v.point, v.normal) = (l.points.len() as u32 - 1, l.normals.len() as u32 - 1);
                    }
                    l.faces.push(f);
                }
                if !l.faces.is_empty() {
                    l.add_uv_set();
                    out.push(Piece { origin: p.origin, height: p.height, underground: p.underground, model: Model { lods: vec![l] }, textures: Vec::new(), materials: p.materials.clone(), over_roads: false, part: packing::Part::Roads });
                }
            }
        }
    }
    out
}

/// The parts of roads on bridges and in tunnels that lie close over the ground: the road, as wide
/// as it is with its walkways, and the distances of its sections.
pub fn built_on_ground(net: &RoadNet, lay: &Layout, ground: &Ground) -> Vec<(EdgeShape, Vec<f64>)> {
    let runs = bridge::bridges(net, lay, ground).into_iter().chain(tunnel::tunnels(net, lay, ground));
    let list: Vec<_> = runs.flat_map(|r| r.on_ground(lay, ground)).collect();
    list.into_iter()
        .map(|(k, from, to)| {
            let mut s = lay.edges[k].clone();
            let edge = net.edge(s.edge);
            // And the tufts that lean in over its sides.
            s.half += 0.7 + edge.map_or(0.0, |e| e.bridge.as_ref().map_or(0.0, |b| b.walk) + e.tunnel.as_ref().map_or(0.0, |t| t.walk)).max(0.0) as f64;
            (s, structure::steps(from, to, STEP))
        })
        .collect()
}

/// The models of a road lying on the ground, cut across at `stations`.
fn strip(shape: &EdgeShape, style: &RoadStyle, stations: &[f64], out: &mut Vec<Piece>) {
    let mut start = 0;
    while start + 1 < stations.len() {
        let end = (start + SECTIONS_PER_MODEL).min(stations.len() - 1);
        let (ul, ur) = shape.u_pair();
        // Cut across into the same columns as junctions, so where they meet the points match.
        let rows: Vec<_> = stations[start..=end]
            .iter()
            .map(|&s| {
                let (l, r) = shape.section(s);
                let v = shape.v_at(s) as f32;
                (l, r, ul, ur, v, v)
            })
            .collect();
        let cols = junction::columns(shape.half * 2.0);
        let (points, uv, triangles) = junction::strip_mesh(&rows, &cols);
        let across = (points.len() / rows.len()) as u32;
        let last = across * (end - start) as u32;
        out.push(road_model(&points, &uv, &triangles, style, (&style.texture, &style.material), Some([0, across - 1, last, last + across - 1])));
        start = end;
    }
}

/// Whether point `p` lies in (or right on the border of) a terrain cell cut out by a tunnel.
fn point_over_hole(p: P, holes: &crate::holes::Holes, cell: f64) -> bool {
    if holes.is_empty() || cell <= 0.0 {
        return false;
    }
    for dx in [-0.05, 0.05] {
        for dz in [-0.05, 0.05] {
            let ix = ((p[0] + dx) / cell).floor() as i64;
            let iz = ((p[1] + dz) / cell).floor() as i64;
            if ix >= 0 && iz >= 0 && holes.contains(&[ix as u32, iz as u32]) {
                return true;
            }
        }
    }
    false
}

/// If an `on surface` piece (such as a junction right beside a tunnel portal) touches any tunnel
/// terrain hole cell, converts it to a fixed-height `class=house`, `underground=true` model
/// resting cleanly above the tunnel's ground patch.
fn lift_piece_over_holes(p: &mut Piece, ground: &Ground, holes: &crate::holes::Holes, cell: f64) {
    if p.height.is_some() {
        return;
    }
    let touches = p
        .model
        .lods
        .iter()
        .flat_map(|l| &l.points)
        .any(|(q, _)| point_over_hole([(p.origin[0] + q[0]) as f64, (p.origin[1] + q[2]) as f64], holes, cell));
    if !touches {
        return;
    }
    let (mut y_lo, mut y_hi) = (f64::MAX, f64::MIN);
    for l in &p.model.lods {
        for (q, _) in &l.points {
            let at = [(p.origin[0] + q[0]) as f64, (p.origin[1] + q[2]) as f64];
            let y = ground.height(at) + 0.016;
            y_lo = y_lo.min(y);
            y_hi = y_hi.max(y);
        }
    }
    if !y_lo.is_finite() {
        return;
    }
    let base = (y_lo + y_hi) * 0.5;
    p.height = Some(base as f32);
    p.underground = true;
    for l in &mut p.model.lods {
        if l.resolution < 1000.0 || (l.resolution - LOD_GEOMETRY).abs() < 1e10 {
            l.set_property("class", "house");
            if l.resolution < 1000.0 {
                l.set_property("lodnoshadow", "1");
            }
        }
        for (q, flags) in &mut l.points {
            let at = [(p.origin[0] + q[0]) as f64, (p.origin[1] + q[2]) as f64];
            q[1] += (ground.height(at) + 0.016 - base) as f32;
            *flags = 0;
        }
    }
}

/// Triangles of a simple anticlockwise polygon, all anticlockwise, by cutting off ears. A
/// junction is not seen whole from its middle where a road leaves at a sharp angle, so a fan
/// from the middle would fold over itself there.
pub(crate) fn triangulate(poly: &[P]) -> Vec<[u32; 3]> {
    let mut left: Vec<usize> = (0..poly.len()).collect();
    // Points on a straight line between their neighbours make empty triangles.
    left.retain(|&i| {
        let n = poly.len();
        let (a, b, c) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
        cross(sub(b, a), sub(c, b)).abs() > 1e-9 || len(sub(b, a)) > 1e-6 && len(sub(c, b)) > 1e-6 && dot(sub(b, a), sub(c, b)) < 0.0
    });
    let mut out = Vec::with_capacity(poly.len());
    let inside = |p: P, a: P, b: P, c: P| cross(sub(b, a), sub(p, a)) >= -1e-12 && cross(sub(c, b), sub(p, b)) >= -1e-12 && cross(sub(a, c), sub(p, c)) >= -1e-12;
    let mut reflex: Vec<usize> = Vec::with_capacity(left.len());
    while left.len() > 3 {
        let n = left.len();
        // Only reflex vertices can lie inside a candidate ear triangle of a simple polygon.
        reflex.clear();
        for k in 0..n {
            let (ia, ib, ic) = (left[(k + n - 1) % n], left[k], left[(k + 1) % n]);
            if cross(sub(poly[ib], poly[ia]), sub(poly[ic], poly[ib])) <= 1e-12 {
                reflex.push(ib);
            }
        }
        let ear = (0..n).find(|&k| {
            let (ia, ib, ic) = (left[(k + n - 1) % n], left[k], left[(k + 1) % n]);
            let (a, b, c) = (poly[ia], poly[ib], poly[ic]);
            if cross(sub(b, a), sub(c, b)) <= 1e-12 {
                return false;
            }
            let min_x = a[0].min(b[0]).min(c[0]) - 1e-9;
            let max_x = a[0].max(b[0]).max(c[0]) + 1e-9;
            let min_y = a[1].min(b[1]).min(c[1]) - 1e-9;
            let max_y = a[1].max(b[1]).max(c[1]) + 1e-9;
            !reflex.iter().any(|&q| {
                if q == ia || q == ib || q == ic {
                    return false;
                }
                let p = poly[q];
                p[0] >= min_x && p[0] <= max_x && p[1] >= min_y && p[1] <= max_y && inside(p, a, b, c)
            })
        });
        // Not simple (roads overlapping where they are very short): what is left as a fan.
        let Some(k) = ear else { break };
        out.push([left[(k + n - 1) % n] as u32, left[k] as u32, left[(k + 1) % n] as u32]);
        left.remove(k);
    }
    if left.len() == 3 {
        out.push([left[0] as u32, left[1] as u32, left[2] as u32]);
    } else {
        out.extend((1..left.len().saturating_sub(1)).map(|k| [left[0] as u32, left[k] as u32, left[k + 1] as u32]));
    }
    out
}

/// Distances from `from` to `to` at most `STEP` apart, both included.
fn stations_between(from: f64, to: f64) -> Vec<f64> {
    let n = ((to - from).abs() / STEP).ceil().max(1.0) as usize;
    (0..=n).map(|k| from + (to - from) * k as f64 / n as f64).collect()
}

/// FNV-1a: the same name for the same model in every run and version.
pub(crate) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The notice packed with the generated models. The textures and materials of junctions and
/// markings are made from the game's road textures and materials (`used`), read from the work
/// drive. They are Bohemia Interactive's and part of the game. The DayZ Public License is for the
/// data packages Bohemia releases under it; the game's own files stay under its end user licence,
/// as Bohemia's announcement of the packages for DayZ says
/// (<https://devtrackers.gg/dayz/p/2bf75f18-licensed-data-packages-now-available-for-dayz-modders>,
/// a copy of the forum post). So the notice names no public licence: it says who made the
/// originals, that they were changed and how, and that they are for DayZ only and not for
/// commercial use.
pub fn notice_text(used: &[String]) -> String {
    let mut lines: Vec<String> = [
        "Textures and materials in this folder",
        "",
        "The road junctions and road markings of this map, and the ground round its tunnels, are",
        "models made by DZ World Editor. Their textures (*_ca.paa, *_co.paa, *_nohq.paa, *_sm.paa)",
        "and materials (*.rvmat) are made from these textures and materials of DayZ, by",
        "Bohemia Interactive a.s.:",
        "",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    lines.extend(used.iter().map(|u| format!("  {u}")));
    lines.extend(
        [
            "",
            "They were changed: cut into parts, scaled, mirrored, evened out in brightness, given edges",
            "that fade out, and laid round the corners of junctions; normal and specular maps were made",
            "the same way, and the materials were changed to name the new textures. Ground textures were",
            "mixed and tinted with the map's satellite image. The paint of road markings is made by the",
            "editor. Pictures of road markings may be the map author's own.",
            "",
            "The original textures and materials belong to Bohemia Interactive a.s. and are part of the",
            "game, under its end user licence. The changed ones are based on them: use them for DayZ",
            "only, and not for commercial purposes. This notice grants no licence of its own. If you are",
            "not sure that you may share them, ask Bohemia Interactive before you publish the map.",
            "",
            "Bohemia Interactive a.s. does not endorse this map and is not connected with it.",
            "",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    lines.join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::packing::{write_models, NOTICE_FILE};
    use super::*;

    /// A T: a straight road east to west through the middle, and one going north.
    fn tee() -> RoadNet {
        let mut n = RoadNet::default();
        let c = n.add_node([100.0, 100.0]);
        let e = n.add_node([160.0, 100.0]);
        let w = n.add_node([40.0, 100.0]);
        let s = n.add_node([100.0, 170.0]);
        n.connect(c, e, "asf2");
        n.connect(c, w, "asf2");
        n.connect(c, s, "asf3");
        n
    }

    fn style_book(n: &RoadNet) -> HashMap<String, RoadStyle> {
        n.edges.iter().map(|e| (e.family.clone(), RoadStyle::builtin(&e.family))).collect()
    }

    fn signed_area(pts: &[[f32; 3]]) -> f32 {
        (pts[1][0] - pts[0][0]) * (pts[2][2] - pts[0][2]) - (pts[2][0] - pts[0][0]) * (pts[1][2] - pts[0][2])
    }

    #[test]
    fn roads_meeting_at_a_node_are_cut_back_for_the_junction() {
        let n = tee();
        let lay = layout(&n, &style_book(&n));
        assert_eq!(lay.junctions.len(), 1);
        let j = &lay.junctions[0];
        assert_eq!(j.family, "asf2");
        // Each road stops short of the middle, past the width of the others.
        for e in &lay.edges {
            assert!(e.from > 4.5 && e.from < 20.0, "{}", e.from);
            assert!((e.to - e.curve.length()).abs() < 1e-6);
        }
        // The outline goes round anticlockwise and holds the middle.
        let area: f32 = (0..j.outline.len()).map(|k| {
            let (a, b) = (j.outline[k], j.outline[(k + 1) % j.outline.len()]);
            a[0] * b[1] - b[0] * a[1]
        }).sum();
        assert!(area > 0.0);
        // The cut of each road is the edge of the junction: no gap between them.
        for e in &lay.edges {
            let (l, r) = e.section(e.from);
            for q in [l, r] {
                assert!(j.outline.iter().any(|p| (p[0] as f64 - q[0]).hypot(p[1] as f64 - q[1]) < 1e-3), "{q:?}");
            }
        }
    }

    #[test]
    fn a_road_bends_smoothly_through_a_node_of_two() {
        let mut n = RoadNet::default();
        let a = n.add_node([0.0, 0.0]);
        let b = n.add_node([50.0, 0.0]);
        let c = n.add_node([90.0, 40.0]);
        n.connect(a, b, "asf2");
        n.connect(b, c, "asf2");
        let lay = layout(&n, &style_book(&n));
        assert!(lay.junctions.is_empty());
        let (first, second) = (&lay.edges[0], &lay.edges[1]);
        // Both end in the same cross-section at the shared node.
        let (l1, r1) = first.section(first.to);
        let (l2, r2) = second.section(second.from);
        assert!(len(sub(l1, l2)) < 1e-3 && len(sub(r1, r2)) < 1e-3, "{l1:?} {l2:?} {r1:?} {r2:?}");
    }

    #[test]
    fn generated_models_are_road_parts_the_game_understands() {
        let n = tee();
        let pieces = pieces(&n, &style_book(&n), None, &Default::default(), "m");
        // 3 road strips + 3 free-end caps + 1 junction.
        assert_eq!(pieces.len(), 7);
        for p in &pieces {
            let m = Model::read(&p.model.write()).unwrap();
            assert_eq!(m.property("class").as_deref(), Some("road"));
            let visual = m.lod(0.0).unwrap();
            let roadway = m.lod(LOD_ROADWAY).unwrap();
            assert!(roadway.faces[0].texture.starts_with("dz\\surfaces\\data\\roadway\\"));
            assert!(visual.points.iter().all(|(_, f)| *f == POINT_ON_SURFACE));
            if m.lod(LOD_MEMORY).is_none() {
                // A junction: layers a little apart, and kept where it is put by binarising.
                assert_eq!(m.property("autocenter").as_deref(), Some("0"));
                continue;
            }
            assert_eq!(visual.faces.len(), roadway.faces.len());
            assert!(visual.points.iter().all(|(q, _)| q[1] == 0.0));
            // Centred, so binarising leaves it where it is.
            for k in [0, 2] {
                let (lo, hi) = visual.points.iter().map(|q| q.0[k]).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
                assert!((lo + hi).abs() < 1e-3);
            }
            // Every face is anticlockwise from above, as the game's parts are.
            for f in &visual.faces {
                let tri: Vec<[f32; 3]> = f.vertices[..3].iter().map(|v| visual.points[v.point as usize].0).collect();
                assert!(signed_area(&tri) > 0.0);
            }
        }
        // The road pieces have their ends where Terrain Builder looks for them.
        let road = pieces.iter().find(|p| p.model.lod(LOD_MEMORY).is_some()).unwrap();
        let memory = road.model.lod(LOD_MEMORY).unwrap();
        for name in ["LB", "PB", "LE", "PE"] {
            assert_eq!(memory.selection(name).len(), 1, "{name}");
        }
    }

    #[test]
    fn styles_are_read_from_the_game_parts() {
        let Ok(b) = std::fs::read("P:/dz/structures/roads/parts/asf3_25.p3d") else { return };
        let s = RoadStyle::from_model(&Model::read(&b).unwrap()).unwrap();
        assert_eq!(s, RoadStyle::builtin("asf3"));
    }

    #[test]
    fn building_again_keeps_only_the_models_in_use() {
        let d = tempfile::tempdir().unwrap();
        let mut n = tee();
        let styles = style_book(&n);
        let first = write_models(&n, &styles, d.path(), "MyMap", &Default::default(), &Default::default()).unwrap();
        // 3 road strips + 3 end caps + 1 junction.
        assert_eq!(first.len(), 7);
        assert!(first.iter().all(|p| p.model.starts_with("mymap\\generated_roads\\r_")));
        let dir = d.path().join("MyMap").join(MODEL_FOLDER);
        // With their config.
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 7 + 1);
        // Taking the road north away leaves one straight road of 2 edges + 2 end caps.
        let north = n.edges.iter().find(|e| e.family == "asf3").unwrap().id;
        n.remove_edge(north);
        let second = write_models(&n, &styles, d.path(), "MyMap", &Default::default(), &Default::default()).unwrap();
        assert_eq!(second.len(), 4);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4 + 1);
    }

    #[test]
    fn free_road_ends_get_fading_end_caps() {
        let d = tempfile::tempdir().unwrap();
        let mut n = RoadNet::default();
        let a = n.add_node([100.0, 100.0]);
        let b = n.add_node([150.0, 100.0]);
        n.connect(a, b, "asf2");
        let styles = style_book(&n);
        for s in styles.values() {
            let file = d.path().join(Path::new(&s.texture.replace('\\', "/")).with_extension("paa"));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let rgba: Vec<u8> = (0..64 * 64).flat_map(|k| [90, 90, (k % 200) as u8, 255]).collect();
            std::fs::write(&file, crate::paa_write::encode(&rgba, 64, 64, crate::paa_write::Format::Dxt5)).unwrap();
        }
        let textures = junction::Textures::new(d.path());
        let made = pieces(&n, &styles, Some(&textures), &Default::default(), "m");
        // 1 central strip + 2 fading end caps.
        assert_eq!(made.len(), 3);
        let caps: Vec<_> = made.iter().filter(|p| p.textures.iter().any(|(name, _)| name.contains("\\e_"))).collect();
        assert_eq!(caps.len(), 2);
        // Each cap texture is opaque at the cut joining the road and fades to 0 at the free tip.
        for cap in caps {
            let (_, img) = cap.textures.iter().find(|(name, _)| name.ends_with("_ca.paa")).unwrap();
            let row_alpha = |y: u32| -> f32 {
                let row = (y * img.width) as usize;
                let sum: u32 = (0..img.width as usize).map(|x| img.rgba[(row + x) * 4 + 3] as u32).sum();
                sum as f32 / img.width as f32
            };
            let top = row_alpha(0);
            let bot = row_alpha(img.height - 1);
            assert!(top.min(bot) < 5.0 && top.max(bot) > 200.0, "top={top} bot={bot}");
        }
    }

    /// Textures made from the game's go into the map with a notice of where they come from, what
    /// was changed and what they may be used for; none without them.
    #[test]
    fn a_notice_names_the_game_textures_the_junctions_are_made_from() {
        let d = tempfile::tempdir().unwrap();
        let n = tee();
        let styles = style_book(&n);
        let dir = d.path().join("MyMap").join(MODEL_FOLDER);
        write_models(&n, &styles, d.path(), "MyMap", &Default::default(), &Default::default()).unwrap();
        assert!(!dir.join(NOTICE_FILE).exists());
        // The game's road textures on the drive: the junction is made from them.
        for s in styles.values() {
            let file = d.path().join(Path::new(&s.texture.replace('\\', "/")).with_extension("paa"));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let rgba: Vec<u8> = (0..64 * 64).flat_map(|k| [90, 90, (k % 200) as u8, 255]).collect();
            std::fs::write(&file, crate::paa_write::encode(&rgba, 64, 64, crate::paa_write::Format::Dxt5)).unwrap();
        }
        write_models(&n, &styles, d.path(), "MyMap", &Default::default(), &Default::default()).unwrap();
        let text = std::fs::read_to_string(dir.join(NOTICE_FILE)).unwrap();
        assert!(text.contains("dz\\structures\\roads\\parts\\data\\asf2_dashedline_ca.paa"), "{text}");
        let said = text.replace("\r\n", " ");
        assert!(said.contains("belong to Bohemia Interactive a.s.") && said.contains("They were changed"), "{said}");
        assert!(said.contains("for DayZ only, and not for commercial purposes"), "{said}");
        // The game's own files are not under a public licence of Bohemia's.
        assert!(!said.contains("Public License"), "{said}");
    }

    #[test]
    fn markings_run_on_through_bends_and_across_junctions() {
        // A road bending through a node, drawn with its second part the other way round.
        let mut n = RoadNet::default();
        let a = n.add_node([0.0, 0.0]);
        let b = n.add_node([60.0, 0.0]);
        let c = n.add_node([100.0, 50.0]);
        n.connect(a, b, "asf2");
        n.connect(c, b, "asf2");
        let lay = layout(&n, &style_book(&n));
        let (first, second) = (&lay.edges[0], &lay.edges[1]);
        assert!((first.v_at(first.to) - second.v_at(second.to)).abs() < 1e-9);
        // The texture keeps its scale and runs on the same way along the road.
        assert!((first.v_rate.abs() - 3.0 / 25.0).abs() < 1e-6 && (second.v_rate + first.v_rate).abs() < 1e-9);
        // Straight across a T: the main road goes on with its markings in step.
        let t = tee();
        let lay = layout(&t, &style_book(&t));
        let j = &lay.junctions[0];
        let (m, o) = (&j.arms[j.main], &j.arms[j.through.expect("a road straight across")]);
        assert_eq!((m.family.as_str(), o.family.as_str()), ("asf2", "asf2"));
        let gap = dot(sub(o.center, m.center), mul(m.out, -1.0));
        // Going in from the main road's cut and out of the other's: v changes at one rate.
        assert!((m.v_cut - m.v_per_out * gap - o.v_cut).abs() < 1e-6, "{} {} {}", m.v_cut, m.v_per_out, o.v_cut);
        assert!((m.v_per_out + o.v_per_out).abs() < 1e-9);
    }

    #[test]
    fn markings_are_kept_per_road_end_and_unknown_kinds_read_as_none() {
        let mut n = tee();
        let c = n.nodes[0].id;
        let e = n.edges[2].id;
        n.set_marking(e, c, Marking::GiveWayTriangles);
        assert_eq!(n.marking(e, c), Marking::GiveWayTriangles);
        let lay = layout(&n, &style_book(&n));
        assert!(lay.junctions[0].arms.iter().any(|a| a.edge == e && a.marking == Marking::GiveWayTriangles));
        let json = serde_json::to_string(&n).unwrap();
        // Ends without a line write nothing.
        assert_eq!(json.matches("mark_").count(), 1);
        let newer = json.replace("GiveWayTriangles", "ZigZag");
        let back: RoadNet = serde_json::from_str(&newer).unwrap();
        assert_eq!(back.marking(e, c), Marking::None);
    }

    /// Real DayZ textures when the P: drive is mounted; skipped otherwise.
    #[test]
    fn junctions_are_the_roads_laid_over_one_another_with_their_own_textures() {
        let root = Path::new("P:\\");
        if !root.join("dz\\structures\\roads\\parts\\data\\asf2_dashedline_ca.paa").is_file() {
            return;
        }
        let mut n = tee();
        let c = n.nodes[0].id;
        let north = n.edges.iter().find(|e| e.family == "asf3").unwrap().id;
        n.set_marking(north, c, Marking::Stop);
        let styles = styles(Some(root), &n);
        let textures = junction::Textures::new(root);
        let pieces = pieces(&n, &styles, Some(&textures), &Default::default(), "Map");
        let junction = pieces.iter().find(|p| p.model.lod(LOD_MEMORY).is_none()).expect("a junction");
        let visual = junction.model.lod(0.0).unwrap();
        // A single unified composite texture per junction (`j_<hash>_ca.paa`), with rotated normal
        // and specular maps referenced by its own material.
        let names: BTreeSet<&str> = visual.faces.iter().map(|f| f.texture.as_str()).collect();
        let folder = "map\\generated_roads\\";
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(junction.textures.iter().any(|(p, _)| p.starts_with(&format!("{folder}j_")) && p.ends_with("_ca.paa")), "{:?}", junction.textures.iter().map(|t| &t.0).collect::<Vec<_>>());
        // Its lines are a model of their own, over all roads.
        let lines = pieces.iter().find(|p| p.over_roads).expect("the stop line");
        assert!(lines.textures.iter().any(|(p, _)| p.contains("\\m_") || p.contains("\\a_")));
        // No points of it lie so near each other that the game would join them.
        for (i, a) in visual.points.iter().enumerate() {
            for b in &visual.points[..i] {
                let d = (a.0[0] - b.0[0]).hypot(a.0[2] - b.0[2]);
                assert!(!(0.002..0.35).contains(&d), "{:?} and {:?}", a.0, b.0);
            }
        }
        // Each made colour is on faces or only lends its normal and specular maps, which are
        // named by a material made from the road's own, which the faces take.
        let materials: BTreeSet<&str> = visual.faces.iter().map(|f| f.material.as_str()).collect();
        for (p, image) in &junction.textures {
            assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
            if p.ends_with("_ca.paa") {
                assert!(names.contains(p.as_str()), "{p}");
            } else {
                assert!(p.ends_with("_nohq.paa") || p.ends_with("_sm.paa"), "{p}");
                assert!(junction.materials.iter().any(|(m, text)| materials.contains(m.as_str()) && text.contains(p.as_str())), "{p}");
            }
        }
        for (m, text) in &junction.materials {
            assert!(m.ends_with(".rvmat") && text.contains("NormalMapSpecularMap") , "{m}: {text}");
        }
        // Materials as the game reads them, so the light falls on the junction as on the roads.
        assert!(visual.faces.iter().all(|f| f.material.ends_with(".rvmat")));
        // All faces face up.
        for f in &visual.faces {
            let q: Vec<[f32; 3]> = f.vertices[..3].iter().map(|v| visual.points[v.point as usize].0).collect();
            assert!((q[1][0] - q[0][0]) * (q[2][2] - q[0][2]) - (q[2][0] - q[0][0]) * (q[1][2] - q[0][2]) > 0.0);
        }
        // The same again: the same model and textures.
        let again = super::pieces(&n, &styles, Some(&textures), &Default::default(), "Map");
        let j2 = again.iter().find(|p| p.model.lod(LOD_MEMORY).is_none()).unwrap();
        assert_eq!(j2.model.write(), junction.model.write());
    }

    #[test]
    fn junctions_with_sharp_roads_are_made_of_triangles_facing_up() {
        // A road leaving at a sharp angle: the junction cannot be seen whole from its middle.
        let mut n = RoadNet::default();
        let c = n.add_node([100.0, 100.0]);
        for p in [[200.0, 100.0], [0.0, 100.0], [140.0, 200.0], [120.0, 0.0]] {
            let o = n.add_node(p);
            n.connect(c, o, "asf1");
        }
        let lay = layout(&n, &style_book(&n));
        let j = &lay.junctions[0];
        let pts: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        let tris = triangulate(&pts);
        let area = |t: &[u32; 3]| cross(sub(pts[t[1] as usize], pts[t[0] as usize]), sub(pts[t[2] as usize], pts[t[0] as usize])) * 0.5;
        assert!(tris.iter().all(|t| area(t) > 0.0));
        // Together they cover the outline exactly once.
        let total: f64 = tris.iter().map(area).sum();
        let shoelace: f64 = (0..pts.len()).map(|k| cross(pts[k], pts[(k + 1) % pts.len()])).sum::<f64>() * 0.5;
        assert!((total - shoelace).abs() < 1e-6 * shoelace, "{total} {shoelace}");
    }

    #[test]
    fn junctions_stay_whole_with_short_bending_and_sharp_roads() {
        let c = [1000.0f32, 1000.0];
        let at = |deg: f32, r: f32| [c[0] + deg.to_radians().cos() * r, c[1] + deg.to_radians().sin() * r];
        let chain = |n: &mut RoadNet, f: &str, pts: &[[f32; 2]]| {
            let mut last = None;
            for p in pts {
                let id = n.nearest_node(*p, 2.0).unwrap_or_else(|| n.add_node(*p));
                if let Some(l) = last {
                    n.connect(l, id, f);
                }
                last = Some(id);
            }
        };
        let mut cases = Vec::new();
        // A bending main road with a point close to the junction, and a side road.
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(200.0, 70.0), c, at(40.0, 16.0), at(55.0, 60.0)]);
        chain(&mut n, "grav", &[c, at(-20.0, 70.0)]);
        cases.push(n);
        // A road leaving at 35 degrees.
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(180.0, 80.0), c, at(0.0, 80.0)]);
        chain(&mut n, "asf3", &[c, at(35.0, 80.0)]);
        cases.push(n);
        // Three roads, each short.
        let mut n = RoadNet::default();
        for a in [90.0, 210.0, 330.0] {
            chain(&mut n, "asf2", &[c, at(a, 14.0)]);
        }
        cases.push(n);
        for (k, n) in cases.iter().enumerate() {
            let lay = layout(n, &style_book(n));
            let j = &lay.junctions[0];
            let o: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
            let m = o.len();
            // No two stretches of the outline cross, but for neighbours.
            let crosses = |a: P, b: P, c: P, d: P| {
                let s = |p: P, q: P, r: P| cross(sub(q, p), sub(r, p));
                s(a, b, c) * s(a, b, d) < -1e-9 && s(c, d, a) * s(c, d, b) < -1e-9
            };
            for i in 0..m {
                for jj in i + 2..m {
                    if (jj + 1) % m == i {
                        continue;
                    }
                    assert!(!crosses(o[i], o[(i + 1) % m], o[jj], o[(jj + 1) % m]), "case {k}: {i} and {jj} cross");
                }
            }
            // And it goes round anticlockwise, covered once by its triangles.
            let area: f64 = (0..m).map(|i| cross(o[i], o[(i + 1) % m])).sum::<f64>() * 0.5;
            assert!(area > 0.0, "case {k}");
            let tris: f64 = triangulate(&o).iter().map(|t| cross(sub(o[t[1] as usize], o[t[0] as usize]), sub(o[t[2] as usize], o[t[0] as usize])) * 0.5).sum();
            assert!((tris - area).abs() < 1e-6 * area, "case {k}: {tris} {area}");
        }
    }

    #[test]
    fn whole_roads_run_from_junction_to_junction() {
        let mut n = RoadNet::default();
        let p: Vec<u64> = (0..5).map(|k| n.add_node([k as f32 * 30.0, 0.0])).collect();
        let e: Vec<u64> = p.windows(2).map(|w| n.connect(w[0], w[1], "asf2").unwrap()).collect();
        let side = n.add_node([90.0, 40.0]);
        n.connect(p[3], side, "asf2").unwrap();
        n.set_built(e[1], Some(bridge::Bridge::default()), None);
        let roads = n.whole_roads();
        assert_eq!(roads.len(), 3);
        let long = roads.iter().find(|r| r.edges.len() == 3).unwrap();
        assert_eq!((long.id, &long.nodes), (e[0], &p[..4].to_vec()));
        // Nothing that follows the road goes onto the bridge.
        assert_eq!(long.on_ground.len(), 2);
        assert!(long.on_ground.iter().flatten().all(|q| q[0] < 30.1 || q[0] > 59.9), "{:?}", long.on_ground);
    }

    /// Older versions read what they know: the new settings of a node are written only when set.
    #[test]
    fn nodes_of_older_projects_open_and_stay_as_they_were() {
        let old = r#"{"id":1,"pos":[1.0,2.0],"corner":6.0}"#;
        let mut n: NetNode = serde_json::from_str(old).unwrap();
        assert_eq!((n.bend, n.raise, n.corners.len()), (1.0, 0.0, 0));
        assert_eq!(serde_json::to_string(&n).unwrap(), old);
        n.set_corner(3, 4, Some(12.0));
        n.raise = 2.0;
        assert_eq!(serde_json::from_str::<NetNode>(&serde_json::to_string(&n).unwrap()).unwrap(), n);
        assert_eq!((n.corner_of(4, 3), n.corner_of(3, 5)), (12.0, 6.0));
    }

    #[test]
    fn roads_of_one_bridge_are_set_together() {
        let mut n = RoadNet::default();
        let p: Vec<u64> = (0..5).map(|k| n.add_node([k as f32 * 30.0, 0.0])).collect();
        let e: Vec<u64> = p.windows(2).map(|w| n.connect(w[0], w[1], "asf2").unwrap()).collect();
        n.set_built(e[1], Some(bridge::Bridge::new("arches")), None);
        assert!(n.edge(e[0]).unwrap().bridge.is_none() && n.edge(e[2]).unwrap().bridge.is_none());
        // The next road goes on as the same bridge, and both change together.
        n.set_built(e[2], Some(bridge::Bridge::new("beams")), None);
        assert_eq!(n.edge(e[2]).unwrap().bridge, Some(bridge::Bridge::new("arches")));
        n.set_built(e[2], Some(bridge::Bridge::new("truss")), None);
        assert_eq!(n.edge(e[1]).unwrap().bridge, Some(bridge::Bridge::new("truss")));
        n.set_built(e[1], None, None);
        assert!(n.edge(e[1]).unwrap().bridge.is_none() && n.edge(e[2]).unwrap().bridge.is_some());
    }

    #[test]
    fn editing_keeps_the_network_whole() {
        let mut n = tee();
        let e = n.edges[0].id;
        let mid = n.split_edge(e, [130.0, 100.0]).unwrap();
        assert_eq!(n.degree(mid), 2);
        assert_eq!(n.edges.len(), 4);
        assert_eq!(n.nearest_node([131.0, 101.0], 3.0), Some(mid));
        n.remove_node(mid);
        assert_eq!(n.edges.len(), 2);
        assert!(n.connect(n.nodes[0].id, n.nodes[0].id, "asf2").is_none());
    }
}
