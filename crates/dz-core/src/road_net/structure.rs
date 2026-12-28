//! What bridges and tunnels of generated roads share: the ground they stand in, the height of
//! their road, the materials they are made of and the models they become.
//!
//! How the game's own bridges and tunnels are made (`dz\structures\roads\bridges`,
//! `dz\structures\roads\tunnels`, and their parts for Livonia, Sakhal and Takistan):
//! - their points do not carry the "on surface" flag road parts have, so they keep their shape;
//! - bridges have the named properties `class=road`, `map=<kind>` and `damage=no`;
//! - the geometry LOD (1e13) is made of closed convex parts, each in a selection `ComponentNN`,
//!   with a mass on its points; the view (6e15) and fire geometry (7e15) repeat them, the latter
//!   with a material of `dz\data\data\penetration` that says what stops a bullet;
//! - the roadway LOD (3e15) is what one walks and drives on; indoors its textures end in
//!   `_int`, outdoors in `_ext`;
//! - there is no shadow LOD: the visual ones cast the shadows.
//!
//! Faces are anticlockwise seen from outside and their normals are kept pointing inwards, as in
//! road parts. The models name the game's textures by their path, and have materials of their
//! own (`Super`) with the normal and specular maps that go with each texture.

use super::{add, len, left, mul, sub, Curve, Layout, NetEdge, Piece, RoadNet, RoadStyle, MODEL_FOLDER, P};
use super::junction::{self, Textures};
use crate::terrain::Heightmap;
use crate::world::World;
use forest_core::mlod::{Face, Lod, Model, Vertex, LOD_FIRE, LOD_GEOMETRY, LOD_MEMORY, LOD_ROADWAY, LOD_VIEW};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A point in metres: east, up, north.
pub type V = [f64; 3];

/// Length of road one model covers, m: about as long as the game's bridge parts.
const MODEL_LENGTH: f64 = 24.0;
/// How far the road of a bridge or tunnel lies over the ground where it begins, m.
pub const LIFT: f64 = 0.03;
/// The same at its very ends.
const FLUSH: f64 = 0.001;

/// What bridges and tunnels are made of: textures of the game and what they are to it.
pub struct Material {
    pub id: &'static str,
    /// English name, translated by the interface.
    pub name: &'static str,
    texture: &'static str,
    normal: &'static str,
    specular: &'static str,
    /// Detail map (`_dt`) under `dz\structures\data`, tiled 4x for close-up micro-grain.
    detail: &'static str,
    /// Specular strength, specular power, and Fresnel `(n, k)` matching vanilla DayZ `Super` shaders.
    spec: f32,
    power: u32,
    fresnel: (f32, f32),
    /// Metres one repeat of the texture covers.
    size: f64,
    /// Material of `dz\data\data\penetration` and texture of `dz\surfaces\data\roadway`.
    penetration: &'static str,
    roadway: &'static str,
}

#[allow(clippy::too_many_arguments)]
const fn m(
    id: &'static str,
    name: &'static str,
    texture: &'static str,
    normal: &'static str,
    specular: &'static str,
    detail: &'static str,
    spec: f32,
    power: u32,
    fresnel: (f32, f32),
    size: f64,
    penetration: &'static str,
    roadway: &'static str,
) -> Material {
    Material { id, name, texture, normal, specular, detail, spec, power, fresnel, size, penetration, roadway }
}

pub const MATERIALS: &[Material] = &[
    m("concrete", "Concrete", "concrete\\concrete_wall_co", "concrete\\concretewall_nohq", "concrete\\concretewall_dtsmdi", "detailmaps\\concrete_rough_dt", 0.30, 48, (0.85, 0.30), 4.0, "concrete", "concrete"),
    m("concrete_old", "Old concrete", "concrete\\concrete_dirty_co", "concrete\\concrete_dirty_nohq", "concrete\\concrete_dirty_dtsmdi", "detailmaps\\concrete_rough_dt", 0.28, 42, (0.85, 0.30), 5.0, "concrete", "concrete"),
    m("concrete_panels", "Concrete panels", "concrete\\concrete_panels_dirty_co", "concrete\\concrete_panels_dirty_nohq", "concrete\\concrete_panels_dirty_smdi", "detailmaps\\concrete_rough_dt", 0.32, 50, (0.85, 0.30), 4.0, "concrete", "concrete"),
    m("limestone", "Pale stone", "concrete\\rails_bridge_15_limestone_co", "concrete\\rails_bridge_15_limestone_nohq", "detailmaps\\concrete_rough_dtsmdi", "detailmaps\\concrete_rough_dt", 0.26, 40, (0.80, 0.30), 4.0, "concrete", "stone"),
    m("stone", "Stone blocks", "bricks\\rails_bridge_15_basic_co", "bricks\\rails_bridge_15_basic_nohq", "bricks\\rails_bridge_15_basic_dtsmdi", "detailmaps\\concrete_rough_dt", 0.30, 45, (0.85, 0.30), 4.0, "concrete", "stone"),
    m("stone_rough", "Rough stone", "dz\\structures\\roads\\bridges\\data\\bridge_stone_asf2_co", "dz\\structures\\roads\\bridges\\data\\bridge_stone_asf2_nohq", "detailmaps\\brick_dtsmdi", "detailmaps\\concrete_rough_dt", 0.25, 38, (0.80, 0.30), 4.0, "concrete", "stone"),
    m("brick", "Brick", "bricks\\housev_2i_brick_co", "bricks\\housev_2i_brick_nohq", "bricks\\housev_2i_brick_dtsmdi", "detailmaps\\concrete_rough_small_dt", 0.28, 42, (0.80, 0.30), 2.5, "bricks", "stone"),
    m("steel_bridge", "Bridge steel", "dz\\structures\\roads\\bridges\\data\\rails_bridge_metal_co", "dz\\structures\\roads\\bridges\\data\\rails_bridge_metal_nohq", "dz\\structures\\roads\\bridges\\data\\rails_bridge_metal_smdi", "detailmaps\\metal_detail_dt", 0.90, 75, (1.26, 0.18), 3.0, "iron", "metal_thick"),
    m("steel_green", "Green steel", "metal\\metal_universal_dirty_co", "metal\\metal_universal_dirty_nohq", "metal\\metal_universal_dirty_smdi", "detailmaps\\metal_detail_dt", 0.85, 72, (1.26, 0.18), 3.0, "iron", "metal_thick"),
    m("steel_red", "Red steel", "metal\\metalcoloured_co", "metal\\metalcoloured_nohq", "metal\\metalcoloured_smdi", "detailmaps\\metal_detail_dt", 0.85, 72, (1.26, 0.18), 1.5, "iron", "metal_thick"),
    m("steel_rust", "Rusty steel", "metal\\metalrust1_co", "metal\\metalrust1_nohq", "metal\\rusty_metal_dtsmdi", "detailmaps\\metal_detail_dt", 0.45, 55, (1.10, 0.22), 2.0, "iron", "metal_thick"),
    m("planks", "Planks", "wood\\bridge_wood_planks_co", "wood\\bridge_wood_planks_nohq", "wood\\bridge_wood_planks_dtsmdi", "detailmaps\\concrete_rough_small_dt", 0.20, 35, (0.60, 0.25), 3.0, "wood", "wood_planks"),
    m("timber", "Timber", "wood\\wood_barkstripped_co", "wood\\wood_bark_old_nohq", "detailmaps\\woodold_dtsmdi", "detailmaps\\concrete_rough_small_dt", 0.18, 32, (0.55, 0.25), 2.0, "wood", "wood_planks"),
];

/// The material named `id`, or else the one named `otherwise`.
pub fn material(id: &str, otherwise: &str) -> &'static Material {
    let find = |id: &str| MATERIALS.iter().find(|m| m.id == id);
    find(id).or_else(|| find(otherwise)).unwrap_or(&MATERIALS[0])
}

/// The ground round the bridges and tunnels of a network, cut out of the map: little enough to
/// hand to the thread that makes the models, and to see whether it changed.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    sites: Vec<Site>,
}

#[derive(Clone, Debug)]
struct Site {
    /// Column and row of the map the cut begins at.
    at: [usize; 2],
    heights: Heightmap,
    /// Round tunnels, where the ground is put back as a model.
    tunnel: bool,
    look: Option<Look>,
    /// Classic roads and tracks here, which are not in the network: their lines and half their
    /// widths. The piers of a bridge over them keep off them.
    classic: Vec<(Vec<P>, f64)>,
}

impl Site {
    /// The heights of `h` from `lo` to `hi`, whole cells.
    fn cut(h: &Heightmap, lo: P, hi: P, tunnel: bool) -> Site {
        let cell = h.cell as f64;
        let index = |v: f64, n: usize| (v / cell).floor().clamp(0.0, n as f64 - 1.0) as usize;
        let (x0, z0) = (index(lo[0], h.cols), index(lo[1], h.rows));
        let (x1, z1) = ((index(hi[0], h.cols) + 1).min(h.cols - 1), (index(hi[1], h.rows) + 1).min(h.rows - 1));
        let mut cut = Heightmap::new(x1 + 1 - x0, z1 + 1 - z0, h.cell, 0.0);
        for j in z0..=z1 {
            let row = j * h.cols;
            let to = (j - z0) * cut.cols;
            let n = cut.cols;
            cut.data[to..to + n].copy_from_slice(&h.data[row + x0..row + x0 + n]);
        }
        Site { at: [x0, z0], heights: cut, tunnel, look: None, classic: Vec::new() }
    }
}

/// What the ground looks like: its surfaces and its satellite image, on a grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The textures of the map's surfaces, and metres one repeat of them covers.
    pub layers: Vec<String>,
    pub tile: f64,
    lo: P,
    step: f64,
    cols: usize,
    /// The surface at each point of the grid, and the colour of the satellite image (if any).
    pub ids: Vec<u8>,
    sat: Vec<[u8; 3]>,
}

impl Look {
    pub fn of(w: &World, lo: P, hi: P) -> Look {
        let size = w.meta.size_m() as f64;
        // As fine as the mask, as far as that is not too much.
        let step = (size / w.mask.width.max(1) as f64).max((hi[0] - lo[0]).max(hi[1] - lo[1]) / 256.0).max(0.5);
        let (cols, rows) = (((hi[0] - lo[0]) / step).ceil() as usize + 1, ((hi[1] - lo[1]) / step).ceil() as usize + 1);
        let mut out = Look { layers: w.layers.iter().map(|l| l.texture.clone()).collect(), tile: w.meta.land_cell() as f64 / 10.0, lo, step, cols, ids: Vec::with_capacity(cols * rows), sat: Vec::new() };
        for j in 0..rows {
            for i in 0..cols {
                let (x, z) = (lo[0] + i as f64 * step, lo[1] + j as f64 * step);
                out.ids.push(w.mask.sample(x as f32, z as f32, size as f32));
                // Large projects open before satellite.rgb finishes streaming in, so `data` can be empty.
                if let Some(s) = w.satellite.as_ref().filter(|s| s.width > 0 && s.height > 0 && s.data.len() >= s.width * s.height * 3) {
                    let px = |v: f64, n: usize| ((v / size * n as f64) as i64).clamp(0, n as i64 - 1) as usize;
                    let k = (px(size - z, s.height) * s.width + px(x, s.width)) * 3;
                    out.sat.push([s.data[k], s.data[k + 1], s.data[k + 2]]);
                }
            }
        }
        out
    }

    /// The surfaces at `p`, each with the colour of the satellite image and its share.
    pub fn at(&self, p: P) -> [(u8, Option<[f64; 3]>, f64); 4] {
        let rows = self.ids.len() / self.cols;
        let (x, y) = (((p[0] - self.lo[0]) / self.step).clamp(0.0, self.cols as f64 - 1.0), ((p[1] - self.lo[1]) / self.step).clamp(0.0, rows as f64 - 1.0));
        let (i, j) = (x as usize, y as usize);
        let (a, b) = (x - i as f64, y - j as f64);
        [(0, 0, (1.0 - a) * (1.0 - b)), (1, 0, a * (1.0 - b)), (0, 1, (1.0 - a) * b), (1, 1, a * b)].map(|(di, dj, share)| {
            let k = (j + dj).min(rows - 1) * self.cols + (i + di).min(self.cols - 1);
            (self.ids[k], self.sat.get(k).map(|c| c.map(|v| v as f64 / 255.0)), share)
        })
    }
}

/// The ground of `w` from `lo` to `hi` seen from above, painted from its surfaces (read from the
/// work drive `root`) and its satellite image, as the ground put back round tunnels is.
pub fn ground_picture(w: &World, root: Option<&std::path::Path>, lo: P, hi: P) -> junction::Image {
    let textures = Textures::new(root.unwrap_or(std::path::Path::new("")));
    super::tunnel::paint(&textures, &Look::of(w, lo, hi), lo, [hi[0] - lo[0], hi[1] - lo[1]])
}

impl PartialEq for Ground {
    fn eq(&self, o: &Ground) -> bool {
        self.sites.len() == o.sites.len() && self.sites.iter().zip(&o.sites).all(|(a, b)| a.at == b.at && a.heights.cell == b.heights.cell && a.heights.cols == b.heights.cols && a.heights.data == b.heights.data && a.look == b.look && a.classic == b.classic)
    }
}

impl Ground {
    /// Metres of ground kept round each road.
    const MARGIN: f64 = 45.0;

    /// The ground round the bridges and tunnels of `net`, laid out as `lay`.
    pub fn around(net: &RoadNet, lay: &Layout, h: &Heightmap) -> Ground {
        let mut sites = Vec::new();
        for s in &lay.edges {
            let Some(edge) = net.edge(s.edge).filter(|e| e.bridge.is_some() || e.tunnel.is_some() || super::rail::is_rail(&e.family)) else { continue };
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in &s.curve.pts {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k] - Self::MARGIN);
                    hi[k] = hi[k].max(p[k] + Self::MARGIN);
                }
            }
            sites.push(Site::cut(h, lo, hi, edge.tunnel.is_some()));
        }
        Ground { sites }
    }

    /// The same for a whole map, with its classic roads and what its ground looks like round the
    /// tunnels.
    pub fn of(w: &World, lay: &Layout) -> Ground {
        let mut g = Ground::around(&w.road_net, lay, &w.height);
        for s in &mut g.sites {
            let c = s.heights.cell as f64;
            let (lo, hi) = (s.at.map(|v| v as f64 * c), [(s.at[0] + s.heights.cols) as f64 * c, (s.at[1] + s.heights.rows) as f64 * c]);
            let near = |a: P, b: P| (0..2).all(|k| a[k].min(b[k]) <= hi[k] && a[k].max(b[k]) >= lo[k]);
            for r in &w.routes {
                let line: Vec<P> = r.centerline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
                let half = RoadStyle::builtin(&r.family).width as f64 * 0.5;
                // Its stretches that come through here.
                let mut from = None;
                for k in 1..=line.len() {
                    match (from, k < line.len() && near(line[k - 1], line[k])) {
                        (None, true) => from = Some(k - 1),
                        (Some(f), false) => { s.classic.push((line[f..k].to_vec(), half)); from = None; }
                        _ => {}
                    }
                }
            }
        }
        for s in g.sites.iter_mut().filter(|s| s.tunnel) {
            let c = s.heights.cell as f64;
            let lo = s.at.map(|v| v as f64 * c);
            s.look = Some(Look::of(w, lo, [lo[0] + (s.heights.cols - 1) as f64 * c, lo[1] + (s.heights.rows - 1) as f64 * c]));
        }
        g
    }

    /// The ground seen from above from `lo` on, `size` metres: the texture's path, and the
    /// texture when there is something to paint it from.
    pub fn picture(&self, textures: Option<&Textures>, map_id: &str, lo: P, size: P) -> (String, Option<Arc<junction::Image>>) {
        let here = self.sites.iter().find(|s| {
            let c = s.heights.cell as f64;
            s.look.is_some() && (0..2).all(|k| lo[k] >= s.at[k] as f64 * c) && lo[0] < (s.at[0] + s.heights.cols) as f64 * c && lo[1] < (s.at[1] + s.heights.rows) as f64 * c
        });
        match (textures, here.and_then(|s| s.look.as_ref())) {
            (Some(t), Some(look)) => {
                let folder = format!("{}\\{MODEL_FOLDER}", map_id.to_ascii_lowercase());
                let (name, image) = t.ground(look, &folder, lo, size);
                (name, Some(image))
            }
            _ => ("#(argb,8,8,3)color(0.36,0.37,0.25,1,CO)".into(), None),
        }
    }

    /// Size of a cell of the heightmap, m.
    pub fn cell(&self) -> f64 {
        self.sites.first().map_or(8.0, |s| s.heights.cell as f64)
    }

    /// Height of the ground at `p`; 0 far from every bridge and tunnel.
    pub fn height(&self, p: P) -> f64 {
        for s in &self.sites {
            let c = s.heights.cell as f64;
            let q = [p[0] - s.at[0] as f64 * c, p[1] - s.at[1] as f64 * c];
            if q[0] >= 0.0 && q[1] >= 0.0 && q[0] <= (s.heights.cols - 1) as f64 * c && q[1] <= (s.heights.rows - 1) as f64 * c {
                return s.heights.sample(q[0] as f32, q[1] as f32) as f64;
            }
        }
        0.0
    }

    /// Whether `p` lies on a classic road or no further than `gap` from its edge.
    pub(super) fn on_classic_road(&self, p: P, gap: f64) -> bool {
        self.sites.iter().flat_map(|s| &s.classic).any(|(line, half)| {
            line.windows(2).any(|w| {
                let (ab, ap) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [p[0] - w[0][0], p[1] - w[0][1]]);
                let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-12)).clamp(0.0, 1.0);
                (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t) <= half + gap
            })
        })
    }

    /// Hashes only the ground sites overlapping `run`'s bounding box, for incremental piece caching.
    pub(super) fn hash_for_run(&self, lay: &Layout, run: &Run, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &run.parts {
            for q in &lay.edges[p.shape].curve.pts {
                lo[0] = lo[0].min(q[0] - Self::MARGIN);
                lo[1] = lo[1].min(q[1] - Self::MARGIN);
                hi[0] = hi[0].max(q[0] + Self::MARGIN);
                hi[1] = hi[1].max(q[1] + Self::MARGIN);
            }
        }
        for s in &self.sites {
            let c = s.heights.cell as f64;
            let slo = [s.at[0] as f64 * c, s.at[1] as f64 * c];
            let shi = [(s.at[0] + s.heights.cols) as f64 * c, (s.at[1] + s.heights.rows) as f64 * c];
            if shi[0] < lo[0] || slo[0] > hi[0] || shi[1] < lo[1] || slo[1] > hi[1] {
                continue;
            }
            s.at.hash(h);
            s.heights.cell.to_bits().hash(h);
            s.heights.cols.hash(h);
            s.heights.rows.hash(h);
            for v in &s.heights.data {
                v.to_bits().hash(h);
            }
            for (line, half) in &s.classic {
                half.to_bits().hash(h);
                line.iter().for_each(|p| p.map(f64::to_bits).hash(h));
            }
            if let Some(look) = &s.look {
                look.layers.hash(h);
                look.tile.to_bits().hash(h);
                look.lo.map(f64::to_bits).hash(h);
                look.step.to_bits().hash(h);
                look.cols.hash(h);
                look.ids.hash(h);
                look.sat.hash(h);
            }
        }
    }
}

/// A road of the network as part of a bridge or tunnel: which one, whether it runs the same
/// way, and where along the bridge it begins.
#[derive(Clone, Debug)]
pub struct Part {
    pub shape: usize,
    pub forward: bool,
    pub start: f64,
}

/// Roads that go on into one another as one bridge or one tunnel, and the height of its road.
#[derive(Clone, Debug)]
pub struct Run {
    pub parts: Vec<Part>,
    pub length: f64,
    /// Height of the level road, every `1 / level_per_m` metres from its beginning.
    level: Vec<f64>,
    /// Goes under the ground, so the ground does not lift it.
    pub buried: bool,
}

impl Run {
    /// Hashes the geometry, heights and road curves of this run for incremental piece caching.
    pub(super) fn hash_run(&self, lay: &Layout, h: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.length.to_bits().hash(h);
        self.buried.hash(h);
        self.level.len().hash(h);
        for &v in &self.level {
            v.to_bits().hash(h);
        }
        self.parts.len().hash(h);
        for p in &self.parts {
            p.forward.hash(h);
            p.start.to_bits().hash(h);
            let e = &lay.edges[p.shape];
            e.edge.hash(h);
            e.from.to_bits().hash(h);
            e.to.to_bits().hash(h);
            e.half.to_bits().hash(h);
            e.curve.pts.len().hash(h);
            for q in &e.curve.pts {
                q[0].to_bits().hash(h);
                q[1].to_bits().hash(h);
            }
        }
    }
}

/// The bridges (or tunnels, or whatever `pick` picks) of a network: roads joined at a node of
/// two go on into one another.
pub fn runs(net: &RoadNet, lay: &Layout, pick: impl Fn(&NetEdge) -> bool) -> Vec<Run> {
    let edges: Vec<Option<&NetEdge>> = lay.edges.iter().map(|s| net.edge(s.edge)).collect();
    let picked = |i: usize| edges[i].is_some_and(&pick) && lay.edges[i].to - lay.edges[i].from > 0.05;
    let mut at: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (i, e) in edges.iter().enumerate() {
        if let Some(e) = e {
            at.entry(e.a).or_default().push(i);
            at.entry(e.b).or_default().push(i);
        }
    }
    // The picked road a road goes on as through `node`.
    let next = |i: usize, node: u64| match at.get(&node).map(Vec::as_slice) {
        Some([a, b]) => Some(if *a == i { *b } else { *a }).filter(|&k| k != i && picked(k)),
        _ => None,
    };
    let mut done = vec![false; edges.len()];
    let mut out = Vec::new();
    for first in 0..edges.len() {
        if done[first] || !picked(first) {
            continue;
        }
        let Some(e) = edges[first] else { continue };
        // Back to where it begins, then along it.
        let (mut i, mut node) = (first, e.a);
        while let Some(k) = next(i, node) {
            if k == first {
                break;
            }
            let Some(e) = edges[k] else { break };
            node = if e.a == node { e.b } else { e.a };
            i = k;
        }
        let mut run = Run { parts: Vec::new(), length: 0.0, level: Vec::new(), buried: false };
        loop {
            let Some(e) = edges[i] else { break };
            done[i] = true;
            let forward = e.a == node;
            run.parts.push(Part { shape: i, forward, start: run.length });
            run.length += lay.edges[i].to - lay.edges[i].from;
            node = if forward { e.b } else { e.a };
            match next(i, node).filter(|&k| !done[k]) {
                Some(k) => i = k,
                None => break,
            }
        }
        out.push(run);
    }
    out
}

impl Run {
    /// The road `shape` of the layout on its own, from where its line begins, under the ground.
    pub fn alone(lay: &Layout, shape: usize) -> Run {
        let s = &lay.edges[shape];
        Run { parts: vec![Part { shape, forward: true, start: 0.0 }], length: s.to - s.from, level: Vec::new(), buried: true }
    }

    /// An empty run of `length` metres, used when laying a kit along an arbitrary non-road curve.
    pub fn empty(length: f64) -> Run {
        Run { parts: Vec::new(), length, level: Vec::new(), buried: true }
    }

    /// The part at `t` metres, and the distance along its road there.
    fn part(&self, lay: &Layout, t: f64) -> (&Part, f64) {
        let k = self.parts.partition_point(|p| p.start <= t).clamp(1, self.parts.len()) - 1;
        let p = &self.parts[k];
        let s = &lay.edges[p.shape];
        let d = (t - p.start).clamp(0.0, s.to - s.from);
        (p, if p.forward { s.from + d } else { s.to - d })
    }

    /// The middle of the road at `t` metres and the way it heads; straight on past the ends.
    pub fn at(&self, lay: &Layout, t: f64) -> (P, P) {
        let (part, s) = self.part(lay, t);
        let (p, d) = lay.edges[part.shape].curve.at(s);
        let d = if part.forward { d } else { mul(d, -1.0) };
        (add(p, mul(d, t - t.clamp(0.0, self.length))), d)
    }

    /// The point `d` metres to the left of the middle at `t`.
    pub fn beside(&self, lay: &Layout, t: f64, d: f64) -> P {
        let (p, h) = self.at(lay, t);
        add(p, mul(left(h), d))
    }

    /// Sets the height of the road: `height` every metre or less.
    pub fn set_level(&mut self, height: impl Fn(f64) -> f64) {
        let n = self.length.ceil().max(1.0) as usize;
        self.level = (0..=n).map(|k| height(self.length * k as f64 / n as f64)).collect();
    }

    /// Height of the middle of the road at `t`.
    pub fn level(&self, t: f64) -> f64 {
        let n = self.level.len().saturating_sub(1);
        if n == 0 {
            return 0.0;
        }
        let x = (t / self.length.max(1e-9)).clamp(0.0, 1.0) * n as f64;
        let k = (x as usize).min(n - 1);
        self.level[k] + (self.level[k + 1] - self.level[k]) * (x - k as f64)
    }

    /// Height of the road at `t`, `d` metres to the left of its middle: level across, but as the
    /// ground leans where it begins and ends, so the road beside it goes on without a step.
    pub fn floor(&self, lay: &Layout, ground: &Ground, t: f64, d: f64) -> f64 {
        let level = self.level(t);
        let reach = (self.length * 0.25).clamp(0.5, 6.0);
        let (end, x) = if t * 2.0 < self.length { (0.0, t / reach) } else { (self.length, (self.length - t) / reach) };
        if x >= 1.0 {
            return level;
        }
        let x = x.max(0.0);
        // Level with the road beside it at the very end, so there is no edge to throw a shadow.
        let lean = ground.height(self.beside(lay, end, d)) + FLUSH - self.level(end);
        // A little higher over the ground a step further in: the ground bends between the points.
        let over = FLUSH + (LIFT + 0.05 - FLUSH) * (x * reach).min(1.0);
        let on = level + lean * (1.0 - x * x * (3.0 - 2.0 * x));
        if self.buried { on } else { on.max(ground.height(self.beside(lay, t, d)) + over) }
    }

    /// Where the ground is close under the road (closer than tall grass is high), so grass would
    /// grow through it: the road of the layout, and from where to where along its line.
    pub fn on_ground(&self, lay: &Layout, ground: &Ground) -> Vec<(usize, f64, f64)> {
        let mut out: Vec<(usize, f64, f64)> = Vec::new();
        for p in &self.parts {
            let s = &lay.edges[p.shape];
            let mut open: Option<(f64, f64)> = None;
            for t in steps(p.start, p.start + s.to - s.from, 1.0) {
                let gaps = (-2..=2).map(|i| s.half * i as f64 * 0.5).map(|d| self.floor(lay, ground, t, d) - ground.height(self.beside(lay, t, d)));
                let (lo, hi) = gaps.fold((f64::MAX, f64::MIN), |(lo, hi), g| (lo.min(g), hi.max(g)));
                let d = if p.forward { s.from + t - p.start } else { s.to - (t - p.start) };
                open = match open {
                    _ if lo > 1.6 || hi < -0.05 => {
                        out.extend(open.map(|(a, b)| (p.shape, a, b)));
                        None
                    }
                    Some((a, b)) => Some((a.min(d), b.max(d))),
                    None => Some((d, d)),
                };
            }
            out.extend(open.map(|(a, b)| (p.shape, a, b)));
        }
        out.retain(|r| r.2 - r.1 > 0.5);
        out
    }

    /// Distances for the cross-sections of part `k`: 2 m apart, closer near the ends of the whole,
    /// where the road follows the ground.
    pub fn stations(&self, lay: &Layout, k: usize) -> Vec<f64> {
        let p = &self.parts[k];
        let s = &lay.edges[p.shape];
        let (a, z) = (p.start, p.start + s.to - s.from);
        let mut out = vec![a];
        for w in steps(a, z, 2.0).windows(2) {
            let near = w[0].min(self.length - w[1]) < 6.0;
            out.extend(steps(w[0], w[1], if near { 0.5 } else { 2.0 }).into_iter().skip(1));
        }
        out
    }

    /// The road's texture at `t` in part `k`: u at its left and right edge, and v.
    pub fn road_uv(&self, lay: &Layout, k: usize, t: f64) -> (f64, f64, f64) {
        let p = &self.parts[k];
        let s = &lay.edges[p.shape];
        let d = if p.forward { s.from + t - p.start } else { s.to - (t - p.start) };
        let (l, r) = s.u_pair();
        let (l, r) = if p.forward { (l, r) } else { (r, l) };
        (l as f64, r as f64, s.v_at(d))
    }

    /// Where on it the point `p` of road `shape` is: how far along it, m.
    pub fn along(&self, lay: &Layout, shape: usize, p: P) -> Option<f64> {
        let part = self.parts.iter().find(|x| x.shape == shape)?;
        let s = &lay.edges[shape];
        let d = nearest(&s.curve, p).0.clamp(s.from, s.to);
        Some(part.start + if part.forward { d - s.from } else { s.to - d })
    }
}

/// The bridges and tunnels of a network, for what stands or is painted on them.
pub struct Decks<'a> {
    lay: &'a Layout,
    ground: &'a Ground,
    runs: Vec<Run>,
}

impl<'a> Decks<'a> {
    pub fn of(net: &RoadNet, lay: &'a Layout, ground: &'a Ground) -> Decks<'a> {
        let runs = super::bridge::bridges(net, lay, ground).into_iter().chain(super::tunnel::tunnels(net, lay, ground)).collect();
        Decks { lay, ground, runs }
    }

    /// Height of the road at `p` when road `shape` of the layout is on a bridge or in a tunnel;
    /// of the ground past its ends.
    pub fn height(&self, shape: usize, p: P) -> Option<f64> {
        let run = self.runs.iter().find(|r| r.parts.iter().any(|x| x.shape == shape))?;
        let t = run.along(self.lay, shape, p)?;
        let (q, h) = run.at(self.lay, t);
        let v = sub(p, q);
        let past = super::dot(v, h);
        if t < 1e-3 && past < -0.02 || t > run.length - 1e-3 && past > 0.02 {
            return Some(self.ground.height(p));
        }
        Some(run.floor(self.lay, self.ground, t, super::cross(h, v)))
    }

    /// The middle of the road on every bridge and in every tunnel, by the road's id, with its
    /// height: every 4 m or less.
    pub fn lines(&self) -> Vec<(u64, Vec<[f32; 3]>)> {
        let mut out = Vec::new();
        for r in &self.runs {
            for p in &r.parts {
                let s = &self.lay.edges[p.shape];
                let at = |t: f64| {
                    let q = r.at(self.lay, t).0;
                    [q[0] as f32, r.floor(self.lay, self.ground, t, 0.0) as f32, q[1] as f32]
                };
                out.push((s.edge, steps(p.start, p.start + s.to - s.from, 4.0).into_iter().map(at).collect()));
            }
        }
        out
    }

    /// The model `p` lying on the ground, laid on the road of `shape` instead.
    pub fn lay_on(&self, shape: usize, p: &mut Piece) {
        let Some(base) = self.height(shape, p.origin.map(f64::from)) else { return };
        p.height = Some(base as f32);
        for l in &mut p.model.lods {
            for (q, flags) in &mut l.points {
                let at = [(p.origin[0] + q[0]) as f64, (p.origin[1] + q[2]) as f64];
                q[1] += (self.height(shape, at).unwrap_or(base) - base + 0.008) as f32;
                *flags = 0;
            }
        }
    }
}

/// How far along the line its point nearest `p` is, and how far `p` is from it.
pub(super) fn nearest(c: &Curve, p: P) -> (f64, f64) {
    let mut best = (0.0, f64::MAX);
    for (i, w) in c.pts.windows(2).enumerate() {
        let ab = sub(w[1], w[0]);
        let t = (super::dot(sub(p, w[0]), ab) / super::dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
        let d = len(sub(p, add(w[0], mul(ab, t))));
        if d < best.1 {
            best = (c.dist[i] + len(ab) * t, d);
        }
    }
    best
}

/// How high over its ends a road rises in its middle (or dips, below 0), as a smooth hump that
/// is level at both ends.
pub fn hump(t: f64, length: f64, rise: f64) -> f64 {
    let s = (std::f64::consts::PI * t / length.max(1e-9)).sin();
    rise * s * s
}

/// The paved part of a road's texture that is nowhere see-through, as u from its edge; none for
/// the dirt roads whose texture is see-through all over.
pub fn opaque_band(family: &str) -> Option<f64> {
    let b = dayz_road_tool::roads::base_family(family);
    match b.as_str() {
        "asf1" => Some(0.1),
        "grav" | "asf3" => Some(0.18),
        _ if b.starts_with("asf") || b.starts_with("city") => Some(0.13),
        _ => None,
    }
}

/// Like [`opaque_band`], respecting a custom road style's paved flag when the family name is custom.
pub fn opaque_band_style(family: &str, style: &super::RoadStyle) -> Option<f64> {
    opaque_band(family).or_else(|| style.paved.then_some(0.13))
}

pub fn v_sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn v_add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn v_mul(a: V, t: f64) -> V {
    [a[0] * t, a[1] * t, a[2] * t]
}
pub fn v_dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn v_len(a: V) -> f64 {
    v_dot(a, a).sqrt()
}
pub fn v_unit(a: V) -> V {
    v_mul(a, 1.0 / v_len(a).max(1e-12))
}
pub fn v_cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
/// The point of the map `p` at height `y`.
pub fn up(p: P, y: f64) -> V {
    [p[0], y, p[1]]
}

/// What faces are covered with: a texture and its material, and metres per repeat.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Skin(usize);

struct SkinData {
    texture: String,
    material: String,
    size: f64,
}

struct MeshFace {
    skin: Skin,
    points: Vec<V>,
    uv: Vec<[f32; 2]>,
    /// Too small to be seen from afar.
    detail: bool,
}

#[derive(Default)]
struct Chunk {
    faces: Vec<MeshFace>,
    /// Closed convex parts: the corners of the bottom going round, then the ones over them.
    hulls: Vec<Vec<V>>,
    walk: Vec<(String, [V; 4])>,
}

/// A bridge or tunnel being made: faces, what is solid and what is walked on, kept by where
/// along it they are, so it can be cut into models.
pub struct Builder {
    skins: Vec<SkinData>,
    materials: Vec<(String, String)>,
    chunks: BTreeMap<i64, Chunk>,
    pub(super) folder: String,
    /// `concrete`, `wood`...: what stops a bullet.
    penetration: String,
    length: f64,
}

impl Builder {
    pub fn new(map_id: &str, length: f64, penetration: &str) -> Builder {
        Builder { skins: Vec::new(), materials: Vec::new(), chunks: BTreeMap::new(), folder: format!("{}\\{MODEL_FOLDER}", map_id.to_ascii_lowercase()), penetration: penetration.into(), length }
    }

    /// Overrides the subfolder under `<map_id>\` where generated `.rvmat` files live.
    pub fn in_folder(mut self, map_id: &str, subfolder: &str) -> Builder {
        self.folder = format!("{}\\{subfolder}", map_id.to_ascii_lowercase());
        self
    }

    /// The skin of a material of the table; its `.rvmat` goes with the models.
    pub fn skin(&mut self, m: &Material) -> Skin {
        self.skin_shaded(m, false)
    }

    /// The same with darkened ambient shadow (`AS`), as the game uses inside tunnels and bunkers.
    pub fn skin_interior(&mut self, m: &Material) -> Skin {
        self.skin_shaded(m, true)
    }

    fn skin_shaded(&mut self, m: &Material, interior: bool) -> Skin {
        let file = |n: &str| {
            if n.starts_with("dz\\") { format!("{n}.paa") } else { format!("dz\\structures\\data\\{n}.paa") }
        };
        let normal = if m.normal.is_empty() { "#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)".to_string() } else { file(m.normal) };
        let detail = if m.detail.is_empty() { "#(argb,8,8,3)color(0.5,0.5,0.5,1,DT)".to_string() } else { file(m.detail) };
        let specular = if m.specular.is_empty() { "#(argb,8,8,3)color(1,0.12,0.25,1,SMDI)".to_string() } else { file(m.specular) };
        let suffix = if interior { "_int" } else { "" };
        let ambient = if interior { "#(argb,8,8,3)color(1,0.45,0.28,1,AS)" } else { "#(argb,8,8,3)color(1,1,1,1,AS)" };
        let material = format!("{}\\s_{}{}.rvmat", self.folder, m.id, suffix);
        let text = super_material_full(&normal, &detail, &specular, ambient, [m.spec; 3], m.power, m.fresnel, [0.0; 3]);
        self.add_skin(&file(m.texture), &material, m.size, Some(text))
    }

    /// Registers a `Super` material backed by arbitrary vanilla texture paths on the work drive.
    #[allow(clippy::too_many_arguments)]
    pub fn skin_files(&mut self, id: &str, texture: &str, normal: &str, detail: &str, specular: &str, size: f64, spec: [f32; 3], power: u32, fresnel: (f32, f32), interior: bool) -> Skin {
        let normal = if normal.is_empty() { "#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)" } else { normal };
        let detail = if detail.is_empty() { "#(argb,8,8,3)color(0.5,0.5,0.5,1,DT)" } else { detail };
        let specular = if specular.is_empty() { "#(argb,8,8,3)color(1,0.12,0.25,1,SMDI)" } else { specular };
        let suffix = if interior { "_int" } else { "" };
        let ambient = if interior { "#(argb,8,8,3)color(1,0.45,0.28,1,AS)" } else { "#(argb,8,8,3)color(1,1,1,1,AS)" };
        let material = format!("{}\\s_{id}{suffix}.rvmat", self.folder);
        let text = super_material_full(normal, detail, specular, ambient, spec, power, fresnel, [0.0; 3]);
        self.add_skin(texture, &material, size, Some(text))
    }

    /// The skin of an unlit outdoor lamp lens (no emission so lamps never glow in the dark).
    pub fn glow(&mut self) -> Skin {
        let material = format!("{}\\s_lamp.rvmat", self.folder);
        let text = super_material("#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)", "#(argb,8,8,3)color(1,0.18,0.35,1,SMDI)", "#(argb,8,8,3)color(1,1,1,1,AS)", [0.0; 3]);
        self.add_skin("#(argb,8,8,3)color(0.58,0.60,0.58,1,CO)", &material, 1.0, Some(text))
    }

    /// The skin of an unlit interior lamp lens (no emission and darkened AS so it shades cleanly inside tunnels and bunkers).
    pub fn glow_interior(&mut self) -> Skin {
        let material = format!("{}\\s_lamp_int.rvmat", self.folder);
        let text = super_material("#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)", "#(argb,8,8,3)color(1,0.18,0.35,1,SMDI)", "#(argb,8,8,3)color(1,0.45,0.28,1,AS)", [0.0; 3]);
        self.add_skin("#(argb,8,8,3)color(0.56,0.58,0.56,1,CO)", &material, 1.0, Some(text))
    }

    /// The skin of a road's own texture, whose coordinates are given as they are.
    pub fn road(&mut self, st: &RoadStyle) -> Skin {
        self.add_skin(&st.texture, &st.material, 1.0, None)
    }

    /// An opaque `Super` road skin for tunnel interiors (`_co.paa` + darkened `AS`), so the road
    /// is shaded like the tunnel walls and never glares under night rain in underground triggers.
    pub fn road_interior(&mut self, texture: &str, normal: &str) -> Skin {
        let hash = super::fnv(format!("{texture}|{normal}").as_bytes());
        let material = format!("{}\\s_tr_{hash:016x}.rvmat", self.folder);
        let text = super_material_spec(normal, "#(argb,8,8,3)color(1,0.06,0.2,1,SMDI)", "#(argb,8,8,3)color(1,0.45,0.28,1,AS)", [0.1, 0.1, 0.1], 60, [0.0; 3]);
        self.add_skin(texture, &material, 1.0, Some(text))
    }

    /// Any texture with a material made for it.
    pub fn add_skin(&mut self, texture: &str, material: &str, size: f64, text: Option<String>) -> Skin {
        if let Some(k) = self.skins.iter().position(|s| s.texture == texture && s.material == material) {
            return Skin(k);
        }
        if let Some(text) = text {
            self.materials.push((material.to_string(), text));
        }
        self.skins.push(SkinData { texture: texture.into(), material: material.into(), size });
        Skin(self.skins.len() - 1)
    }

    fn chunk(&mut self, t: f64) -> &mut Chunk {
        // Models of about the same length, however long the whole is.
        let n = (self.length / MODEL_LENGTH).round().max(1.0);
        let k = (t / self.length.max(1e-9) * n).floor().clamp(0.0, n - 1.0);
        self.chunks.entry(k as i64).or_default()
    }

    /// A flat face of three or four points going round it, seen from the side `out` points to;
    /// `uv` in metres (or as the road's texture has them).
    pub fn face(&mut self, t: f64, skin: Skin, points: &[V], uv: &[[f64; 2]], out: V, detail: bool) {
        let size = self.skins[skin.0].size;
        let mut points = points.to_vec();
        let mut uv: Vec<[f32; 2]> = uv.iter().map(|c| [(c[0] / size) as f32, (c[1] / size) as f32]).collect();
        // Corners that fell together make a triangle.
        for k in (0..points.len()).rev() {
            let next = points[(k + 1) % points.len()];
            if points.len() > 2 && v_len(v_sub(points[k], next)) < 1e-4 {
                points.remove(k);
                uv.remove(k);
            }
        }
        if points.len() < 3 {
            return;
        }
        if v_dot(normal(&points), out) < 0.0 {
            points.reverse();
            uv.reverse();
        }
        self.chunk(t).faces.push(MeshFace { skin, points, uv, detail });
    }

    /// A band between the lines `a` and `b` (as many points each): `ts` along it are its u,
    /// `va` and `vb` its v at the two lines.
    #[allow(clippy::too_many_arguments)]
    pub fn band(&mut self, skin: Skin, ts: &[f64], a: &[V], b: &[V], va: f64, vb: f64, out: impl Fn(usize) -> V, detail: bool) {
        for k in 1..ts.len() {
            let mid = (ts[k - 1] + ts[k]) * 0.5;
            let uv = [[ts[k - 1], va], [ts[k], va], [ts[k], vb], [ts[k - 1], vb]];
            self.face(mid, skin, &[a[k - 1], a[k], b[k], b[k - 1]], &uv, out(k), detail);
        }
    }

    /// A box by its corners: four of the bottom going round, then the four over them. `open`
    /// leaves out faces: bit 0 the bottom, 1 the top, 2.. the sides from corner 0 on.
    pub fn solid(&mut self, t: f64, skin: Skin, c: &[V; 8], open: u32, detail: bool) {
        let mid = v_mul(c.iter().fold([0.0; 3], |s, p| v_add(s, *p)), 0.125);
        let sides: [[usize; 4]; 6] = [[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]];
        for (k, f) in sides.iter().enumerate().filter(|(k, _)| open >> k & 1 == 0) {
            let p = f.map(|i| c[i]);
            let centre = v_mul(p.iter().fold([0.0; 3], |s, q| v_add(s, *q)), 0.25);
            let (w, h) = (v_len(v_sub(p[1], p[0])).max(v_len(v_sub(p[2], p[3]))), v_len(v_sub(p[3], p[0])).max(v_len(v_sub(p[2], p[1]))));
            // Grain runs along the longer side of the top and bottom, and level on the sides.
            let uv = if k < 2 && h > w { [[0.0, 0.0], [0.0, w], [h, w], [h, 0.0]] } else { [[0.0, 0.0], [w, 0.0], [w, -h], [0.0, -h]] };
            let uv = uv.map(|q| [q[0] + t, q[1]]);
            self.face(t, skin, &p, &uv, v_sub(centre, mid), detail);
        }
    }

    /// A beam from `a` to `b`, `w` wide (level) and `h` high, its middle on the line.
    #[allow(clippy::too_many_arguments)]
    pub fn beam(&mut self, t: f64, skin: Skin, a: V, b: V, w: f64, h: f64, detail: bool) -> [V; 8] {
        let c = beam_corners(a, b, w, h);
        let (s, u) = (v_mul(v_sub(c[3], c[0]), 0.5), v_mul(v_sub(c[4], c[0]), 0.5));
        let mid = v_mul(v_add(a, b), 0.5);
        let length = v_len(v_sub(b, a));
        // The grain runs along the beam on its four long sides.
        for (f, across, o) in [([0, 1, 2, 3], w, v_mul(u, -1.0)), ([4, 5, 6, 7], w, u), ([0, 1, 5, 4], h, v_mul(s, -1.0)), ([3, 2, 6, 7], h, s)] {
            self.face(t, skin, &f.map(|i: usize| c[i]), &[[t, 0.0], [t + length, 0.0], [t + length, across], [t, across]], o, detail);
        }
        for (f, e) in [([0, 3, 7, 4], a), ([1, 2, 6, 5], b)] {
            self.face(t, skin, &f.map(|i: usize| c[i]), &[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], v_sub(e, mid), detail);
        }
        c
    }

    /// A beam through several points (at the distances `ts`), `w` wide and `h` high, its parts
    /// cut to fit at the corners.
    pub fn chain(&mut self, ts: &[f64], skin: Skin, points: &[V], w: f64, h: f64) {
        let n = points.len();
        let dir = |k: usize| v_unit(v_sub(points[k + 1], points[k]));
        // The corners of its cut at each point: below and above on one side, then on the other.
        let cuts: Vec<[V; 4]> = (0..n)
            .map(|k| {
                let (a, b) = (dir(k.max(1) - 1), dir(k.min(n - 2)));
                let along = v_unit(v_add(a, b));
                let side = v_unit(v_cross(along, [0.0, 1.0, 0.0]));
                let top = v_unit(v_cross(side, along));
                let (s, u) = (v_mul(side, w * 0.5), v_mul(top, h * 0.5 / v_dot(along, b).max(0.3)));
                let p = points[k];
                [v_sub(v_sub(p, s), u), v_add(v_sub(p, s), u), v_sub(v_add(p, s), u), v_add(v_add(p, s), u)]
            })
            .collect();
        let mut from = 0.0;
        for k in 1..n {
            let (p, q) = (cuts[k - 1], cuts[k]);
            let centre = v_mul(v_add(points[k - 1], points[k]), 0.5);
            let to = from + v_len(v_sub(points[k], points[k - 1]));
            for (i, j, across) in [(0, 2, w), (1, 3, w), (0, 1, h), (2, 3, h)] {
                let face = [p[i], q[i], q[j], p[j]];
                let out = v_sub(v_mul(face.iter().fold([0.0; 3], |s, c| v_add(s, *c)), 0.25), centre);
                self.face((ts[k - 1] + ts[k]) * 0.5, skin, &face, &[[from, 0.0], [to, 0.0], [to, across], [from, across]], out, false);
            }
            from = to;
        }
        for (k, t, out) in [(0, ts[0] + 0.01, v_mul(dir(0), -1.0)), (n - 1, ts[n - 1] - 0.01, dir(n - 2))] {
            let c = cuts[k];
            self.face(t, skin, &[c[0], c[2], c[3], c[1]], &[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], out, false);
        }
    }

    /// Something solid: a closed convex part by its corners, as `solid` takes them.
    pub fn hull(&mut self, t: f64, c: [V; 8]) {
        self.chunk(t).hulls.push(c.to_vec());
    }

    /// The same with a three-cornered bottom and top.
    pub fn wedge(&mut self, t: f64, low: [V; 3], high: [V; 3]) {
        self.chunk(t).hulls.push(low.into_iter().chain(high).collect());
    }

    /// Something walked or driven on: `surface` of `dz\surfaces\data\roadway`.
    pub fn walk(&mut self, t: f64, surface: &str, c: [V; 4]) {
        self.chunk(t).walk.push((surface.to_string(), c));
    }

    /// The models. `class` and `map` are the named properties the game knows them by.
    pub fn pieces(self, class: &str, map: &str) -> Vec<Piece> {
        let Builder { skins, materials, chunks, penetration, .. } = self;
        let penetration = format!("dz\\data\\data\\penetration\\{penetration}.rvmat");
        chunks
            .into_values()
            .filter(|c| !c.faces.is_empty())
            .map(|c| {
                let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
                for p in c.faces.iter().flat_map(|f| &f.points) {
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
                let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
                let local = |p: &V| [(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32, (p[2] - origin[2]) as f32];
                let properties = |l: &mut Lod| {
                    if !class.is_empty() {
                        l.set_property("class", class);
                    }
                    l.set_property("map", map);
                    l.set_property("damage", "no");
                };
                let visual = |resolution: f32, all: bool| {
                    let mut l = Lod::new(resolution);
                    let mut weld = Weld::default();
                    // Faces of one skin together, as the views and the game draw them.
                    let mut order: Vec<&MeshFace> = c.faces.iter().filter(|f| all || !f.detail).collect();
                    order.sort_by_key(|f| f.skin.0);
                    for f in order {
                        let s = &skins[f.skin.0];
                        let pts: Vec<[f32; 3]> = f.points.iter().map(local).collect();
                        add_face(&mut l, &mut weld, &pts, &f.uv, &s.texture, &s.material);
                    }
                    l
                };
                let mut lods = vec![visual(1.0, true)];
                if c.faces.iter().any(|f| f.detail) && c.faces.iter().any(|f| !f.detail) {
                    lods.push(visual(4.0, false));
                }
                for l in &mut lods {
                    properties(l);
                    l.add_uv_set();
                }
                // Build collision hulls and ComponentNN selections once and reuse across GEOMETRY, VIEW and FIRE LODs.
                let mut solid_base = Lod::new(LOD_GEOMETRY);
                for h in &c.hulls {
                    add_hull(&mut solid_base, &h.iter().map(local).collect::<Vec<_>>(), "");
                }
                solid_base.add_components();
                solid_base.add_uv_set();

                let mut geometry = solid_base.clone();
                properties(&mut geometry);
                // Kept where it is put when binarised, so the models stay together.
                geometry.set_property("autocenter", "0");
                geometry.add_mass(1000.0 * c.hulls.len().max(1) as f32);
                lods.push(geometry);
                if class == "road" {
                    if let Some(ports) = ports(&c, &local) {
                        let mut memory = Lod::new(LOD_MEMORY);
                        memory.add_points(&ports, 0);
                        for (k, name) in ["LB", "PB", "LE", "PE"].iter().enumerate() {
                            memory.add_selection(name, &[k as u32]);
                        }
                        memory.add_uv_set();
                        lods.push(memory);
                    }
                }
                let mut road = Lod::new(LOD_ROADWAY);
                let mut road_weld = Weld::default();
                for (surface, q) in &c.walk {
                    // Drop duplicate 4th corner (triangles passed as quads) and always face up
                    // so the game's downward footstep/vehicle raycast hits the roadway surface.
                    let mut poly: Vec<V> = if v_len(v_sub(q[2], q[3])) < 1e-4 { q[..3].to_vec() } else { q.to_vec() };
                    if poly.len() < 3 {
                        continue;
                    }
                    if v_dot(normal(&poly), [0.0, 1.0, 0.0]) < 0.0 {
                        poly.reverse();
                    }
                    let pts: Vec<[f32; 3]> = poly.iter().map(local).collect();
                    let uv: Vec<[f32; 2]> = pts.iter().map(|p| [p[0] / 10.0, p[2] / 10.0]).collect();
                    add_face(&mut road, &mut road_weld, &pts, &uv, &format!("dz\\surfaces\\data\\roadway\\{surface}.paa"), "");
                }
                road.add_uv_set();
                lods.push(road);

                let mut view = solid_base.clone();
                view.resolution = LOD_VIEW;
                lods.push(view);

                let mut fire = solid_base;
                fire.resolution = LOD_FIRE;
                if !penetration.is_empty() {
                    for f in &mut fire.faces {
                        f.material = penetration.clone();
                    }
                }
                lods.push(fire);
                let used: Vec<&str> = c.faces.iter().map(|f| skins[f.skin.0].material.as_str()).collect();
                let materials = materials.iter().filter(|(n, _)| used.contains(&n.as_str())).cloned().collect();
                Piece { origin: [origin[0] as f32, origin[2] as f32], height: Some(origin[1] as f32), underground: false, model: Model { lods }, textures: Vec::new(), materials, over_roads: false, part: super::packing::Part::Roads }
            })
            .collect()
    }
}

/// The corners of a beam from `a` to `b`, `w` wide (level) and `h` high, its middle on the line,
/// as `Builder::solid` takes them.
pub fn beam_corners(a: V, b: V, w: f64, h: f64) -> [V; 8] {
    let d = v_unit(v_sub(b, a));
    let side = v_cross(d, [0.0, 1.0, 0.0]);
    let side = if v_len(side) < 1e-3 { [1.0, 0.0, 0.0] } else { v_unit(side) };
    let top = v_unit(v_cross(side, d));
    let (s, u) = (v_mul(side, w * 0.5), v_mul(top, h * 0.5));
    let low = |p: V, k: f64| v_sub(v_add(p, v_mul(s, k)), u);
    let high = |p: V, k: f64| v_add(v_add(p, v_mul(s, k)), u);
    [low(a, -1.0), low(b, -1.0), low(b, 1.0), low(a, 1.0), high(a, -1.0), high(b, -1.0), high(b, 1.0), high(a, 1.0)]
}

/// Computes an orthonormal frame along `a -> b` with `ax` aligned as closely as possible to
/// `flange_axis` (width direction), `az` along `a -> b`, and `ay = az × ax` (depth direction).
pub(super) fn member_frame(a: V, b: V, flange_axis: V) -> Option<(V, V, V, V, f64)> {
    let diff = v_sub(b, a);
    let len = v_len(diff);
    if len < 1e-4 {
        return None;
    }
    let az = v_mul(diff, 1.0 / len);
    let proj = v_sub(flange_axis, v_mul(az, v_dot(flange_axis, az)));
    let ax = if v_len(proj) < 1e-3 {
        let alt = if az[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        v_unit(v_sub(alt, v_mul(az, v_dot(alt, az))))
    } else {
        v_unit(proj)
    };
    let ay = v_unit(v_cross(az, ax));
    let mid = v_mul(v_add(a, b), 0.5);
    Some((mid, ax, ay, az, len))
}

/// Returns the eight corners of an oriented rectangular box (matching `obox`).
pub(crate) fn obox_corners(center: V, ax: V, ay: V, az: V, hx: f64, hy: f64, hz: f64) -> [V; 8] {
    let pt = |sx: f64, sy: f64, sz: f64| {
        v_add(
            center,
            v_add(v_mul(ax, sx * hx), v_add(v_mul(ay, sy * hy), v_mul(az, sz * hz))),
        )
    };
    [
        pt(-1.0, -1.0, -1.0),
        pt(1.0, -1.0, -1.0),
        pt(1.0, 1.0, -1.0),
        pt(-1.0, 1.0, -1.0),
        pt(-1.0, -1.0, 1.0),
        pt(1.0, -1.0, 1.0),
        pt(1.0, 1.0, 1.0),
        pt(-1.0, 1.0, 1.0),
    ]
}

/// Emits an oriented rectangular box centered at `center` with orthonormal axes `(ax, ay, az)` and
/// half-extents `(hx, hy, hz)`.
/// `open` bitmask skips faces: 0 = -ax, 1 = +ax, 2 = -ay, 3 = +ay, 4 = -az, 5 = +az.
#[allow(clippy::too_many_arguments)]
pub(crate) fn obox(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    center: V,
    ax: V,
    ay: V,
    az: V,
    hx: f64,
    hy: f64,
    hz: f64,
    open: u32,
    detail: bool,
) {
    if hx < 1e-4 || hy < 1e-4 || hz < 1e-4 {
        return;
    }
    let pt = |sx: f64, sy: f64, sz: f64| {
        v_add(
            center,
            v_add(v_mul(ax, sx * hx), v_add(v_mul(ay, sy * hy), v_mul(az, sz * hz))),
        )
    };
    let (dx, dy, dz) = (hx * 2.0, hy * 2.0, hz * 2.0);
    // -ax, +ax, -ay, +ay, -az, +az
    let faces: [([V; 4], [f64; 2], V); 6] = [
        ([pt(-1.0, -1.0, -1.0), pt(-1.0, -1.0, 1.0), pt(-1.0, 1.0, 1.0), pt(-1.0, 1.0, -1.0)], [dz, dy], v_mul(ax, -1.0)),
        ([pt(1.0, -1.0, 1.0), pt(1.0, -1.0, -1.0), pt(1.0, 1.0, -1.0), pt(1.0, 1.0, 1.0)], [dz, dy], ax),
        ([pt(-1.0, -1.0, -1.0), pt(1.0, -1.0, -1.0), pt(1.0, -1.0, 1.0), pt(-1.0, -1.0, 1.0)], [dx, dz], v_mul(ay, -1.0)),
        ([pt(-1.0, 1.0, -1.0), pt(-1.0, 1.0, 1.0), pt(1.0, 1.0, 1.0), pt(1.0, 1.0, -1.0)], [dz, dx], ay),
        ([pt(1.0, -1.0, -1.0), pt(-1.0, -1.0, -1.0), pt(-1.0, 1.0, -1.0), pt(1.0, 1.0, -1.0)], [dx, dy], v_mul(az, -1.0)),
        ([pt(-1.0, -1.0, 1.0), pt(1.0, -1.0, 1.0), pt(1.0, 1.0, 1.0), pt(-1.0, 1.0, 1.0)], [dx, dy], az),
    ];
    for (k, (pts, [u_len, v_len], normal)) in faces.into_iter().enumerate() {
        if open >> k & 1 != 0 {
            continue;
        }
        let uv = [[t, 0.0], [t + u_len, 0.0], [t + u_len, v_len], [t, v_len]];
        out.face(t, skin, &pts, &uv, normal, detail);
    }
}

/// Oriented rectangular bar from `a` to `b`, `w` along `width_axis`, `h` perpendicular to both.
#[allow(clippy::too_many_arguments)]
pub(crate) fn obar(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    width_axis: V,
    w: f64,
    h: f64,
    open_ends: bool,
    detail: bool,
) -> Option<[V; 8]> {
    let (mid, ax, ay, az, len) = member_frame(a, b, width_axis)?;
    let open = if open_ends { 0b110000 } else { 0 };
    let (hx, hy, hz) = (w * 0.5, h * 0.5, len * 0.5);
    obox(out, t, skin, mid, ax, ay, az, hx, hy, hz, open, detail);
    let pt = |p: V, sx: f64, sy: f64| v_add(p, v_add(v_mul(ax, sx * hx), v_mul(ay, sy * hy)));
    Some([
        pt(a, -1.0, -1.0), pt(b, -1.0, -1.0), pt(b, 1.0, -1.0), pt(a, 1.0, -1.0),
        pt(a, -1.0, 1.0), pt(b, -1.0, 1.0), pt(b, 1.0, 1.0), pt(a, 1.0, 1.0),
    ])
}

/// Emits a solid polygonal gusset plate (3 to 6 vertices in 2D `(along, up)` coords relative to
/// `origin`, extruded by `thick` along `side_axis`). Decomposes >4-gon polygons into triangles
/// from vertex 0 because `add_face` caps faces at 4 vertices.
#[allow(clippy::too_many_arguments)]
pub(super) fn gusset_poly(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    origin: V,
    along_axis: V,
    up_axis: V,
    side_axis: V,
    pts2: &[[f64; 2]],
    thick: f64,
    detail: bool,
) {
    if pts2.len() < 3 {
        return;
    }
    let h = thick * 0.5;
    let world = |p: [f64; 2], s_off: f64| {
        v_add(origin, v_add(v_mul(along_axis, p[0]), v_add(v_mul(up_axis, p[1]), v_mul(side_axis, s_off))))
    };
    let front: Vec<V> = pts2.iter().map(|&p| world(p, h)).collect();
    let back: Vec<V> = pts2.iter().map(|&p| world(p, -h)).collect();
    let uv2 = |p: [f64; 2]| [t + p[0], p[1]];
    if pts2.len() == 4 {
        let uvs = [uv2(pts2[0]), uv2(pts2[1]), uv2(pts2[2]), uv2(pts2[3])];
        out.face(t, skin, &front, &uvs, side_axis, detail);
        out.face(t, skin, &back, &uvs, v_mul(side_axis, -1.0), detail);
    } else {
        for k in 1..pts2.len() - 1 {
            let tri_f = [front[0], front[k], front[k + 1]];
            let tri_b = [back[0], back[k], back[k + 1]];
            let uvs = [uv2(pts2[0]), uv2(pts2[k]), uv2(pts2[k + 1])];
            out.face(t, skin, &tri_f, &uvs, side_axis, detail);
            out.face(t, skin, &tri_b, &uvs, v_mul(side_axis, -1.0), detail);
        }
    }
    let mut cx = 0.0;
    let mut cy = 0.0;
    for p in pts2 {
        cx += p[0];
        cy += p[1];
    }
    cx /= pts2.len() as f64;
    cy /= pts2.len() as f64;
    let center = world([cx, cy], 0.0);
    for k in 0..pts2.len() {
        let j = (k + 1) % pts2.len();
        let edge_len = (pts2[j][0] - pts2[k][0]).hypot(pts2[j][1] - pts2[k][1]);
        if edge_len < 1e-4 {
            continue;
        }
        let quad = [front[k], front[j], back[j], back[k]];
        let fc = v_mul(v_add(v_add(quad[0], quad[1]), v_add(quad[2], quad[3])), 0.25);
        let uvs = [[t, 0.0], [t + edge_len, 0.0], [t + edge_len, thick], [t, thick]];
        out.face(t, skin, &quad, &uvs, v_sub(fc, center), detail);
    }
}

/// Emits a row of raised low-profile rivet/bolt heads along `a -> b` on a face whose outward
/// normal is `out_n`. Always `detail = true` (LOD 1.0 only).
#[allow(clippy::too_many_arguments)]
pub(super) fn rivet_row(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    out_n: V,
    count: usize,
    size: f64,
    protrude: f64,
) {
    if count == 0 {
        return;
    }
    let Some((_, ax, ay, az, _)) = member_frame(a, b, out_n) else { return };
    let hs = size * 0.5;
    let hp = protrude * 0.5;
    for i in 0..count {
        let u = if count == 1 { 0.5 } else { i as f64 / (count - 1) as f64 };
        let p = v_add(v_add(a, v_mul(v_sub(b, a), u)), v_mul(ax, hp));
        obox(out, t, skin, p, ax, ay, az, hp, hs, hs, 0b000001, true);
    }
}

/// Emits a small cluster of 4 hex/square anchor bolts on a horizontal plate top face at `center`.
#[allow(clippy::too_many_arguments)]
pub(super) fn anchor_bolts(out: &mut Builder, t: f64, skin: Skin, center: V, ax: V, az: V, dx: f64, dz: f64, bolt_r: f64, bolt_h: f64) {
    let ay = [0.0, 1.0, 0.0];
    for sx in [-1.0, 1.0] {
        for sz in [-1.0, 1.0] {
            let p = v_add(center, v_add(v_mul(ax, sx * dx), v_add(v_mul(az, sz * dz), [0.0, bolt_h * 0.5, 0.0])));
            obox(out, t, skin, p, ax, ay, az, bolt_r, bolt_h * 0.5, bolt_r, 0b000100, true);
        }
    }
}

/// Emits a cylindrical/octagonal prism from `a` to `b` with `radius` and `sides` (used for steel
/// pins as well as round timber piles and crib logs). When `grain_along_v` is true, UV runs along
/// the cylinder axis (`v`) and wraps around the circumference (`u`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn cylinder(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    radius: f64,
    sides: usize,
    caps: bool,
    detail: bool,
) {
    let diff = v_sub(b, a);
    let length = v_len(diff);
    if length < 1e-4 || sides < 4 {
        return;
    }
    let ax = v_mul(diff, 1.0 / length);
    let ref_up = if ax[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = v_unit(v_cross(ax, ref_up));
    let v = v_unit(v_cross(u, ax));
    let center = v_mul(v_add(a, b), 0.5);
    let ring = |end: V| -> Vec<V> {
        (0..sides)
            .map(|k| {
                let ang = std::f64::consts::TAU * k as f64 / sides as f64;
                v_add(end, v_add(v_mul(u, ang.cos() * radius), v_mul(v, ang.sin() * radius)))
            })
            .collect()
    };
    let (r0, r1) = (ring(a), ring(b));
    let circ = std::f64::consts::TAU * radius;
    for k in 0..sides {
        let j = (k + 1) % sides;
        let q = [r0[k], r1[k], r1[j], r0[j]];
        let fc = v_mul(v_add(v_add(q[0], q[1]), v_add(q[2], q[3])), 0.25);
        let u0 = circ * k as f64 / sides as f64;
        let u1 = circ * (k + 1) as f64 / sides as f64;
        out.face(t, skin, &q, &[[t, u0], [t + length, u0], [t + length, u1], [t, u1]], v_sub(fc, center), detail);
    }
    if caps {
        for (r, dir) in [(&r0, v_mul(ax, -1.0)), (&r1, ax)] {
            for k in 1..sides - 1 {
                let uvs = [[0.0, 0.0], [radius, 0.0], [radius, radius]];
                out.face(t, skin, &[r[0], r[k], r[k + 1]], &uvs, dir, detail);
            }
        }
    }
}

/// Horizontal cylindrical steel pin (8-sided prism) centered at `center`, axis along `axis`.
#[allow(clippy::too_many_arguments)]
pub(super) fn steel_pin(out: &mut Builder, t: f64, skin: Skin, center: V, axis: V, radius: f64, length: f64, detail: bool) {
    let half = v_mul(v_unit(axis), length * 0.5);
    cylinder(out, t, skin, v_sub(center, half), v_add(center, half), radius, 8, true, detail);
}

/// Left and right of the road where a model begins and ends: the ends of what is walked on.
fn ports(c: &Chunk, local: &dyn Fn(&V) -> [f32; 3]) -> Option<[[f32; 3]; 4]> {
    let (first, last) = (&c.walk.first()?.1, &c.walk.last()?.1);
    Some([local(&first[3]), local(&first[0]), local(&last[2]), local(&last[1])])
}

/// The way a face of points going round it looks, seen anticlockwise.
fn normal(p: &[V]) -> V {
    // Newell's: right for four points that are not quite in one plane.
    let mut n = [0.0; 3];
    for k in 0..p.len() {
        let c = v_cross(p[k], p[(k + 1) % p.len()]);
        n = v_add(n, c);
    }
    // East, up and north make a left-handed space.
    v_mul(v_unit(n), -1.0)
}

/// Deduplicates shared vertices and normals within a single LOD (quantised to 0.1 mm / 1e-4).
#[derive(Default)]
struct Weld {
    points: std::collections::HashMap<[i32; 3], u32>,
    normals: std::collections::HashMap<[i32; 3], u32>,
}

impl Weld {
    fn point(&mut self, l: &mut Lod, p: [f32; 3]) -> u32 {
        let key = [(p[0] * 10_000.0).round() as i32, (p[1] * 10_000.0).round() as i32, (p[2] * 10_000.0).round() as i32];
        *self.points.entry(key).or_insert_with(|| {
            let id = l.points.len() as u32;
            l.points.push((p, 0));
            id
        })
    }

    fn normal(&mut self, l: &mut Lod, n: [f32; 3]) -> u32 {
        let key = [(n[0] * 10_000.0).round() as i32, (n[1] * 10_000.0).round() as i32, (n[2] * 10_000.0).round() as i32];
        *self.normals.entry(key).or_insert_with(|| {
            let id = l.normals.len() as u32;
            l.normals.push(n);
            id
        })
    }
}

fn add_face(l: &mut Lod, weld: &mut Weld, points: &[[f32; 3]], uv: &[[f32; 2]], texture: &str, material: &str) {
    let mut pts64 = [[0.0f64; 3]; 4];
    let n_pts = points.len().min(4);
    for (k, p) in points.iter().take(n_pts).enumerate() {
        pts64[k] = [p[0] as f64, p[1] as f64, p[2] as f64];
    }
    let n = normal(&pts64[..n_pts]);
    let mut pt_ids = [0u32; 4];
    for (k, &p) in points.iter().take(n_pts).enumerate() {
        pt_ids[k] = weld.point(l, p);
    }
    let normal_id = weld.normal(l, n.map(|v| -v as f32));
    // Four points that are not in one plane are told to the game as the two triangles they are.
    let flat = n_pts < 4 || {
        let d = |k: usize| v_sub(pts64[k], pts64[0]);
        (v_dot(v_cross(d(1), d(2)), d(3))).abs() < 1e-4
    };
    let corners: &[&[usize]] = if n_pts < 4 { &[&[0, 1, 2]] } else if flat { &[&[0, 1, 2, 3]] } else { &[&[0, 1, 2], &[0, 2, 3]] };
    for list in corners {
        let mut vertices = [Vertex::default(); 4];
        for (k, &i) in list.iter().enumerate() {
            vertices[k] = Vertex { point: pt_ids[i], normal: normal_id, uv: uv[i] };
        }
        l.faces.push(Face { count: list.len() as u32, vertices, flags: 0, texture: texture.into(), material: material.into() });
    }
}

/// A closed part of triangles that share its points: the bottom, then as many over it.
fn add_hull(l: &mut Lod, c: &[[f32; 3]], material: &str) {
    let base = l.points.len() as u32;
    l.points.extend(c.iter().map(|p| (*p, 0)));
    let mid = v_mul(c.iter().fold([0.0; 3], |s, p| v_add(s, p.map(f64::from))), 1.0 / c.len() as f64);
    let n = c.len() / 2;
    let mut faces: Vec<Vec<usize>> = vec![(0..n).collect(), (n..2 * n).collect()];
    faces.extend((0..n).map(|k| vec![k, (k + 1) % n, n + (k + 1) % n, n + k]));
    for f in &faces {
        for t in (1..f.len() - 1).map(|k| [f[0], f[k], f[k + 1]]) {
            let p = t.map(|i| c[i].map(f64::from));
            let n = normal(&p);
            let t = if v_dot(n, v_sub(p[0], mid)) < 0.0 { [t[0], t[2], t[1]] } else { t };
            let n = if v_dot(n, v_sub(p[0], mid)) < 0.0 { n } else { v_mul(n, -1.0) };
            let normal = l.normals.len() as u32;
            l.normals.push(n.map(|v| v as f32));
            let mut vertices = [Vertex::default(); 4];
            for (k, i) in t.iter().enumerate() {
                vertices[k] = Vertex { point: base + *i as u32, normal, uv: [0.0; 2] };
            }
            l.faces.push(Face { count: 3, vertices, flags: 0, texture: String::new(), material: material.into() });
        }
    }
}

/// A `Super` material as the game's buildings have them.
fn super_material(normal: &str, specular: &str, ambient: &str, glow: [f32; 3]) -> String {
    super_material_spec(normal, specular, ambient, [0.4, 0.4, 0.4], 60, glow)
}

pub(super) fn super_material_spec(normal: &str, specular: &str, ambient: &str, spec: [f32; 3], power: u32, glow: [f32; 3]) -> String {
    super_material_full(normal, "#(argb,8,8,3)color(0.5,0.5,0.5,1,DT)", specular, ambient, spec, power, (0.85, 0.30), glow)
}

/// A `Super` material with every stage given; used by imported models too.
#[allow(clippy::too_many_arguments)]
pub(crate) fn super_material_full(
    normal: &str,
    detail: &str,
    specular: &str,
    ambient: &str,
    spec: [f32; 3],
    power: u32,
    fresnel: (f32, f32),
    glow: [f32; 3],
) -> String {
    let mut text = format!(
        "ambient[] = {{1, 1, 1, 1}};\r\ndiffuse[] = {{1, 1, 1, 1}};\r\nforcedDiffuse[] = {{0, 0, 0, 0}};\r\nemmisive[] = {{{}, {}, {}, 1}};\r\nspecular[] = {{{}, {}, {}, 1}};\r\nspecularPower = {power};\r\nPixelShaderID = \"Super\";\r\nVertexShaderID = \"Super\";\r\n",
        glow[0], glow[1], glow[2], spec[0], spec[1], spec[2]
    );
    let fresnel_tex = format!("#(ai,32,128,1)fresnel({:.2},{:.2})", fresnel.0, fresnel.1);
    let stages: [(&str, f32); 7] = [
        (normal, 1.0),
        (detail, if detail.starts_with('#') { 1.0 } else { 4.0 }),
        ("#(argb,8,8,3)color(0,0,0,0,MC)", 1.0),
        (ambient, 1.0),
        (specular, 1.0),
        (&fresnel_tex, 1.0),
        ("dz\\data\\data\\env_land_co.paa", 1.0),
    ];
    for (k, (t, scale)) in stages.iter().enumerate() {
        text += &format!(
            "class Stage{}\r\n{{\r\n\ttexture = \"{t}\";\r\n\tuvSource = \"tex\";\r\n\tclass uvTransform\r\n\t{{\r\n\t\taside[] = {{{scale}, 0, 0}};\r\n\t\tup[] = {{0, {scale}, 0}};\r\n\t\tdir[] = {{0, 0, 1}};\r\n\t\tpos[] = {{0, 0, 0}};\r\n\t}};\r\n}};\r\n",
            k + 1
        );
    }
    text
}

/// The material of ground put back as a model: dull.
pub fn ground_material() -> String {
    super_material("#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)", "#(argb,8,8,3)color(1,0,0,1,SMDI)", "#(argb,8,8,3)color(1,1,1,1,AS)", [0.0; 3])
}

/// The material of snow: bright, a little glossy, with the normal map `normal` (a texture on the
/// work drive or a procedural one).
pub fn snow_material(normal: &str) -> String {
    snow_material_with(normal, SNOW_SHINE, 0.25, 30, (0.9, 0.2))
}

/// The shine of snow with no texture of it (`_smdi`).
pub const SNOW_SHINE: &str = "#(argb,8,8,3)color(1,0.2,0.3,1,SMDI)";

/// [`snow_material`] with every setting given.
pub fn snow_material_with(normal: &str, shine: &str, specular: f32, power: u32, fresnel: (f32, f32)) -> String {
    super_material_full(normal, "#(argb,8,8,3)color(0.5,0.5,0.5,1,DT)", shine, "#(argb,8,8,3)color(1,1,1,1,AS)", [specular; 3], power, fresnel, [0.0; 3])
}

/// Height of the kerbs over the road, m.
pub const KERB: f64 = 0.15;

/// A cross-section of the road of a bridge or tunnel.
pub struct Row {
    pub t: f64,
    pub left: P,
    /// Half the width of the roadway, and of everything up to the sides.
    pub road: f64,
    pub whole: f64,
}

/// What the road of a bridge or tunnel and its kerbs look like and what they are to the game.
pub struct RoadLook<'a> {
    /// The road's own texture and the width of its edge that is left out, as u.
    pub road: Option<(&'a RoadStyle, f64)>,
    /// Optional opaque `Super` skin used instead of `road` inside `indoors` (tunnel tube).
    pub road_inside: Option<Skin>,
    /// What lies there otherwise.
    pub bare: Skin,
    pub kerb: Skin,
    pub surface: String,
    pub kerb_surface: String,
    /// When set (tunnels with open cuttings), uses `_int` roadway surfaces inside `(from, to)`
    /// and `_ext` outside so footsteps and indoor rain checks match the roof.
    pub indoors: Option<(f64, f64)>,
}

/// Distances from `a` to `z` no more than `step` apart.
pub fn steps(a: f64, z: f64, step: f64) -> Vec<f64> {
    let n = ((z - a) / step).ceil().max(1.0) as usize;
    (0..=n).map(|k| a + (z - a) * k as f64 / n as f64).collect()
}

/// The road of part `part` and the kerbs beside it, and what is driven and walked on.
///
/// Where the whole width is the road's (no walkways), there are no kerbs.
pub fn roadway(out: &mut Builder, run: &Run, lay: &Layout, ground: &Ground, rows: &[Row], part: usize, look: &RoadLook) {
    const COLS: [f64; 5] = [-1.0, -0.5, 0.0, 0.5, 1.0];
    let kerbs = rows.iter().any(|r| r.whole - r.road > 1e-3);
    let skin = look.road.map(|(st, _)| out.road(st));
    let point = |r: &Row, d: f64, over: f64| {
        up(run.beside(lay, r.t, d), run.floor(lay, ground, r.t, d) + over)
    };
    for w in rows.windows(2) {
        let mid = (w[0].t + w[1].t) * 0.5;
        for c in COLS.windows(2) {
            // From the right to the left of the road.
            let q = [point(&w[0], c[0] * w[0].road, 0.0), point(&w[1], c[0] * w[1].road, 0.0), point(&w[1], c[1] * w[1].road, 0.0), point(&w[0], c[1] * w[0].road, 0.0)];
            match (look.road, skin) {
                (Some((_, band)), Some(skin)) => {
                    let use_skin = match (look.road_inside, look.indoors) {
                        (Some(s_in), Some((a, z))) if mid >= a && mid <= z => s_in,
                        _ => skin,
                    };
                    let uv = |r: &Row, c: f64| {
                        let (l, rt, v) = run.road_uv(lay, part, r.t);
                        let x = band + (1.0 - 2.0 * band) * (1.0 - c) * 0.5;
                        [l + (rt - l) * x, v]
                    };
                    out.face(mid, use_skin, &q, &[uv(&w[0], c[0]), uv(&w[1], c[0]), uv(&w[1], c[1]), uv(&w[0], c[1])], [0.0, 1.0, 0.0], false);
                }
                // Planks lie across the road.
                _ => {
                    let uv = |r: &Row, c: f64| [c * r.road, r.t];
                    out.face(mid, look.bare, &q, &[uv(&w[0], c[0]), uv(&w[1], c[0]), uv(&w[1], c[1]), uv(&w[0], c[1])], [0.0, 1.0, 0.0], false);
                }
            }
        }
        let surf_at = |base: &str| -> String {
            match look.indoors {
                Some((a, z)) => {
                    let stem = base.trim_end_matches("_int").trim_end_matches("_ext");
                    if mid >= a && mid <= z { format!("{stem}_int") } else { format!("{stem}_ext") }
                }
                None => base.to_string(),
            }
        };
        let mut walk = |surface: &str, d: [(f64, f64); 2], over: f64| {
            let [a, b] = [0, 1].map(|k| (point(&w[k], d[k].0, over), point(&w[k], d[k].1, over)));
            // Right-to-left along the road matches the visual surface winding (facing up).
            out.walk(mid, &surf_at(surface), [a.0, b.0, b.1, a.1]);
        };
        walk(&look.surface, [0, 1].map(|k| (-w[k].road, w[k].road)), 0.0);
        if kerbs {
            walk(&look.kerb_surface, [0, 1].map(|k| (w[k].road, w[k].whole)), KERB);
            walk(&look.kerb_surface, [0, 1].map(|k| (-w[k].whole, -w[k].road)), KERB);
        }
    }
    // At its ends it goes on a little under the road beside it, so no gap shows between them.
    for (r, dir) in [(&rows[0], -1.0), (&rows[rows.len() - 1], 1.0)] {
        if r.t > 0.01 && r.t < run.length - 0.01 {
            continue;
        }
        let h = run.at(lay, r.t).1;
        let under = |d: f64| {
            let p = run.beside(lay, r.t, d);
            let p = [p[0] + h[0] * dir * 0.12, p[1] + h[1] * dir * 0.12];
            up(p, ground.height(p) - 0.006)
        };
        for c in COLS.windows(2) {
            let q = [point(r, c[0] * r.road, 0.0), under(c[0] * r.road), under(c[1] * r.road), point(r, c[1] * r.road, 0.0)];
            let (skin, uv) = match (look.road, skin) {
                (Some((_, band)), Some(skin)) => {
                    let (l, rt, v) = run.road_uv(lay, part, r.t);
                    (skin, [c[0], c[1]].map(|c| [l + (rt - l) * (band + (1.0 - 2.0 * band) * (1.0 - c) * 0.5), v]))
                }
                _ => (look.bare, [c[0], c[1]].map(|c| [c * r.road, r.t])),
            };
            out.face(r.t, skin, &q, &[uv[0], uv[0], uv[1], uv[1]], [0.0, 1.0, 0.0], false);
        }
    }
    // Kerbs: the step up and the top.
    if !kerbs {
        return;
    }
    let ts: Vec<f64> = rows.iter().map(|r| r.t).collect();
    for side in [1.0, -1.0] {
        let line = |whole: bool, over: f64| -> Vec<V> { rows.iter().map(|r| point(r, side * if whole { r.whole } else { r.road }, over)).collect() };
        let (foot, edge, outer) = (line(false, -0.02), line(false, KERB), line(true, KERB));
        let inwards = |k: usize| [-side * rows[k].left[0], 0.0, -side * rows[k].left[1]];
        out.band(look.kerb, &ts, &foot, &edge, 0.0, KERB, inwards, false);
        out.band(look.kerb, &ts, &edge, &outer, KERB, KERB + rows[0].whole - rows[0].road, |_| [0.0, 1.0, 0.0], false);
        // Where they begin and end.
        for (k, dir) in [(0, -1.0), (rows.len() - 1, 1.0)] {
            let r = &rows[k];
            if r.t > 0.01 && r.t < run.length - 0.01 {
                continue;
            }
            let h = run.at(lay, r.t).1;
            let w = r.whole - r.road;
            out.face(r.t, look.kerb, &[foot[k], v_add(outer[k], [0.0, -KERB - 0.02, 0.0]), outer[k], edge[k]], &[[0.0, 0.0], [w, 0.0], [w, -KERB], [0.0, -KERB]], [dir * h[0], 0.0, dir * h[1]], false);
        }
    }
}

/// The name of the roadway texture of material `m`, outdoors or indoors.
pub fn surface(m: &Material, indoors: bool) -> String {
    format!("{}_{}", m.roadway, if indoors { "int" } else { "ext" })
}

/// The roadway texture of a road, outdoors or indoors.
pub fn road_surface(st: &RoadStyle, indoors: bool) -> String {
    let name = st.roadway.rsplit('\\').next().unwrap_or("asphalt_ext").rsplit_once('.').map_or("asphalt_ext", |x| x.0).to_ascii_lowercase();
    if indoors { name.trim_end_matches("_ext").to_string() + "_int" } else { name }
}

pub fn penetration(m: &Material) -> &'static str {
    m.penetration
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_look_outwards_and_parts_are_closed() {
        let mut b = Builder::new("M", 10.0, "concrete");
        let s = b.skin(material("concrete", ""));
        let c = b.beam(1.0, s, [0.0, 5.0, 0.0], [4.0, 5.0, 0.0], 1.0, 1.0, false);
        b.hull(1.0, c);
        let p = b.pieces("road", "road").remove(0);
        assert_eq!(p.height, Some(5.0));
        let m = Model::read(&p.model.write()).unwrap();
        let geometry = m.lod(LOD_GEOMETRY).unwrap();
        for l in [&m.lods[0], geometry] {
            // Anticlockwise from outside is a negative volume in a left-handed space, and the
            // normals point inwards.
            let mut volume = 0.0;
            for f in &l.faces {
                let p: Vec<V> = f.vertices[..f.count as usize].iter().map(|v| l.points[v.point as usize].0.map(f64::from)).collect();
                for k in 1..p.len() - 1 {
                    volume += v_dot(p[0], v_cross(p[k], p[k + 1])) / 6.0;
                }
                let n = l.normals[f.vertices[0].normal as usize].map(f64::from);
                assert!(v_dot(n, p[0]) < 0.0, "{n:?} {p:?}");
            }
            assert!((volume + 4.0).abs() < 1e-3, "{volume}");
        }
        assert_eq!(geometry.selection("Component01").len(), 8);
        assert_eq!(m.property("autocenter").as_deref(), Some("0"));
        // Every material of the table has its file with the models.
        assert!(p.materials.iter().any(|(n, t)| n == "m\\generated_roads\\s_concrete.rvmat" && t.contains("Super")));
    }

    #[test]
    fn look_skips_unloaded_satellite() {
        let mut w = World::new(crate::world::WorldMeta::new("t", 64, 4.0), 0.0);
        w.satellite = Some(crate::terrain::RgbImage { width: 8192, height: 8192, data: Vec::new() });
        let look = Look::of(&w, [0.0, 0.0], [16.0, 16.0]);
        assert!(!look.ids.is_empty());
        assert!(look.sat.is_empty());
    }

    #[test]
    fn the_textures_of_the_table_are_in_the_game() {
        let root = std::path::Path::new("P:/dz/structures/data");
        if !root.is_dir() {
            return;
        }
        for m in MATERIALS {
            for t in [m.texture, m.normal, m.specular, m.detail].iter().filter(|t| !t.is_empty()) {
                let p = if t.starts_with("dz\\") {
                    std::path::Path::new("P:/").join(t.replace('\\', "/")).with_extension("paa")
                } else {
                    root.join(t.replace('\\', "/")).with_extension("paa")
                };
                assert!(p.is_file(), "{t}");
            }
            for end in ["ext", "int"] {
                assert!(root.join(format!("../../surfaces/data/roadway/{}_{end}.paa", m.roadway)).is_file(), "{}", m.roadway);
            }
            assert!(root.join(format!("../../data/data/penetration/{}.rvmat", m.penetration)).is_file(), "{}", m.penetration);
        }
    }
}
