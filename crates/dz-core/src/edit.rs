//! Brushes and undo history.
use crate::gen::ErosionParams;
use crate::noise::Perlin;
use crate::objects::Obj;
use crate::terrain::{Heightmap, MaskMap, Rect};
use crate::world::{TerrainModifier, World};
use crate::Job;
use rand::Rng;
use std::collections::HashMap;

/// Side of the snapshot tiles used by undo.
const TILE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SculptTool {
    Raise,
    Lower,
    Smooth,
    Flatten,
    Noise,
    Ramp,
    /// Paints the ground to a height copied from the map; the stroke's `target`.
    SetHeight,
    /// Rain washes the ground under the brush: gullies on slopes, what they carried below them.
    HydraulicErosion,
    /// Ground steeper than the stroke's `talus` under the brush slides down.
    ThermalErosion,
}

/// Droplets of the hydraulic erosion brush per terrain cell under it per second, at strength 1.
const RAIN: f32 = 0.01;
/// Passes of the thermal erosion brush per second, at strength 1.
const SLIDES: f32 = 4.0;
/// Cells round a dab that erosion sees: the slopes leading into it and room to wash ground down.
const AROUND: usize = 4;
/// The most work one dab does, so that a huge brush stays usable.
const MOST_DROPLETS: f32 = 200_000.0;
const MOST_PASSES: f32 = 40.0;

#[derive(Clone, Copy, Debug)]
pub struct Brush {
    pub radius: f32,
    /// 0 = hard edge, 1 = soft all the way from the centre.
    pub falloff: f32,
    /// Metres per second for raise and lower, blend rate for the others.
    pub strength: f32,
}

impl Brush {
    #[inline]
    pub fn weight(&self, dist: f32) -> f32 {
        if dist >= self.radius {
            return 0.0;
        }
        let inner = self.radius * (1.0 - self.falloff);
        if dist <= inner {
            return 1.0;
        }
        let t = 1.0 - (dist - inner) / (self.radius - inner).max(1e-3);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Outline of a brush.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BrushShape {
    #[default]
    Circle,
    Square,
    Diamond,
}

impl BrushShape {
    /// Distance from the brush centre in this outline's metric.
    #[inline]
    pub fn distance(self, dx: f32, dz: f32) -> f32 {
        match self {
            BrushShape::Circle => (dx * dx + dz * dz).sqrt(),
            BrushShape::Square => dx.abs().max(dz.abs()),
            BrushShape::Diamond => dx.abs() + dz.abs(),
        }
    }
}

/// A brush tip taken from a picture, seen from above with north up: white works fully,
/// black not at all. It fills the square around the brush. Terrain stamps use the same raster
/// for their relief, -1..1 (see `terrain_stamps`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    pub width: usize,
    pub height: usize,
    /// Row by row from the top, 0..1.
    pub data: Vec<f32>,
}

impl Stamp {
    /// From grey levels and their opacity, both 0..255; transparent counts as black.
    pub fn from_luma_alpha(width: usize, height: usize, la: &[[u8; 2]]) -> Self {
        Self { width, height, data: la.iter().map(|p| p[0] as f32 / 255.0 * p[1] as f32 / 255.0).collect() }
    }
    /// Value at a point of the brush square, `u` to the east and `v` to the south, -1..1.
    pub fn sample(&self, u: f32, v: f32) -> f32 {
        if !(-1.0..=1.0).contains(&u) || !(-1.0..=1.0).contains(&v) || self.width == 0 || self.height == 0 {
            return 0.0;
        }
        let fx = ((u + 1.0) * 0.5 * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let fy = ((v + 1.0) * 0.5 * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let at = |x: usize, y: usize| self.data[y * self.width + x];
        let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * tx;
        let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * tx;
        top + (bottom - top) * ty
    }
}

/// A number 0..1 that changes with the cell and with every dab of a spray.
#[inline]
fn speckle(i: usize, j: usize, dab: u32) -> f32 {
    let mut h = (i as u32).wrapping_mul(73856093) ^ (j as u32).wrapping_mul(19349663) ^ dab.wrapping_mul(83492791);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// How likely a cell is hit by one frame of a spray of the given density, per second at 30 dabs.
#[inline]
fn spray_chance(density: f32, dt: f32) -> f32 {
    1.0 - (1.0 - density.clamp(0.0, 1.0)).powf((dt * 30.0).clamp(0.05, 3.0))
}

/// Copy-on-write snapshot of a raster's tiles touched by one stroke.
#[derive(Default, Clone)]
pub struct TileSnapshot<T: Copy> {
    tiles: HashMap<(usize, usize), Vec<T>>,
}

impl<T: Copy> TileSnapshot<T> {
    fn capture(&mut self, data: &[T], cols: usize, rows: usize, r: Rect) {
        for ty in r.y0 / TILE..=r.y1 / TILE {
            for tx in r.x0 / TILE..=r.x1 / TILE {
                self.tiles.entry((tx, ty)).or_insert_with(|| {
                    let mut out = Vec::with_capacity(TILE * TILE);
                    for y in ty * TILE..((ty + 1) * TILE).min(rows) {
                        out.extend_from_slice(&data[y * cols + tx * TILE..y * cols + ((tx + 1) * TILE).min(cols)]);
                    }
                    out
                });
            }
        }
    }
    /// Exchanges the stored tiles with the raster and returns the area.
    fn swap(&mut self, data: &mut [T], cols: usize, rows: usize) -> Option<Rect> {
        let mut area: Option<Rect> = None;
        for (&(tx, ty), tile) in &mut self.tiles {
            let w = ((tx + 1) * TILE).min(cols) - tx * TILE;
            let mut p = 0;
            for y in ty * TILE..((ty + 1) * TILE).min(rows) {
                let s = y * cols + tx * TILE;
                data[s..s + w].swap_with_slice(&mut tile[p..p + w]);
                p += w;
            }
            let r = Rect { x0: tx * TILE, y0: ty * TILE, x1: ((tx + 1) * TILE).min(cols) - 1, y1: ((ty + 1) * TILE).min(rows) - 1 };
            area = Some(area.map_or(r, |a| a.union(r)));
        }
        area
    }
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
    fn bytes(&self) -> usize {
        self.tiles.len() * TILE * TILE * std::mem::size_of::<T>()
    }
}

/// Writes what the modifiers `ids` do to the terrain into the sculpted terrain (the heightmap
/// that is exported as ASC), so that the ground keeps their shape once they are deleted. Returns
/// the heights as they were, to undo, and the area that changed. The modifiers stay; the caller
/// deletes them.
pub fn bake_modifiers(w: &mut World, ids: &[u64]) -> Option<(TileSnapshot<f32>, Rect)> {
    let area = w.modifiers.iter().filter(|m| m.enabled && ids.contains(&m.id)).filter_map(|m| w.modifier_rect(m)).reduce(|a, b| a.union(b))?;
    let with = copy_rect(&w.height, area);
    // The terrain without them.
    let enabled: Vec<bool> = w.modifiers.iter().map(|m| m.enabled).collect();
    for m in w.modifiers.iter_mut().filter(|m| ids.contains(&m.id)) {
        m.enabled = false;
    }
    w.recompose(Some(area));
    let without = copy_rect(&w.height, area);
    for (m, on) in w.modifiers.iter_mut().zip(enabled) {
        m.enabled = on;
    }
    let mut before = TileSnapshot::default();
    let (cols, rows) = (w.base.cols, w.base.rows);
    before.capture(&w.base.data, cols, rows, area);
    let width = area.width();
    for j in area.y0..=area.y1 {
        for i in area.x0..=area.x1 {
            let k = (j - area.y0) * width + (i - area.x0);
            let v = w.base.at(i, j) + with[k] - without[k];
            w.base.set(i, j, v);
        }
    }
    w.recompose(Some(area));
    Some((before, area))
}

/// One undoable change.
pub enum Change {
    Height(TileSnapshot<f32>),
    Mask(TileSnapshot<u8>),
    /// (id, before, after); `None` means the object does not exist in that state.
    Objects(Vec<(u32, Option<Obj>, Option<Obj>)>),
    Modifiers(Vec<TerrainModifier>),
    ObjectLayers(Vec<crate::world::ObjectLayer>),
    /// The surface layers (names, textures, mask colours) as they were.
    SurfaceLayers(Vec<crate::world::SurfaceLayer>),
    Shapes(Vec<crate::shapes::ShapeLayer>),
    Routes(Vec<crate::world::RoadRoute>),
    /// The generated roads as they were.
    RoadNet(crate::road_net::RoadNet),
    Holes(crate::holes::Holes),
    GroundParts(Vec<crate::ground_parts::GroundPart>),
    KeyPoints(Vec<crate::keypoints::KeyPoint>),
    /// Steps inside the server mission, in the order they undo.
    Mission(Vec<crate::mission::MissionEdit>),
    Generators(Vec<crate::library::GeneratorInstance>),
    /// The plan of the planner as it was.
    Planner(Option<Box<crate::planner::Planner>>),
    /// The satellite modifiers as they were.
    Satellite(Vec<crate::satmod::SatModifier>),
    /// The mask modifiers as they were.
    MaskMods(Vec<crate::maskmod::MaskModifier>),
    /// A whole-raster change produced by a generator.
    WholeHeight(Vec<f32>),
    WholeMask(Vec<u8>),
    /// Who made what in team work, as it was.
    Authors(Option<std::collections::BTreeMap<u64, String>>),
    Group(Vec<Change>),
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Touched {
    pub height: Option<Rect>,
    pub mask: Option<Rect>,
    pub objects: bool,
    /// Pixels of the satellite image that changed.
    pub satellite: Option<crate::satmod::PixelRect>,
    /// The surface layers changed: their colours on the mask, names or textures.
    pub layers: bool,
}
impl Touched {
    fn merge(&mut self, o: Touched) {
        self.height = match (self.height, o.height) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or(b),
        };
        self.mask = match (self.mask, o.mask) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or(b),
        };
        self.objects |= o.objects;
        self.layers |= o.layers;
        self.satellite = match (self.satellite, o.satellite) {
            (Some(a), Some(b)) => Some(a.union(b)),
            (a, b) => a.or(b),
        };
    }
}

impl Change {
    /// Applies the change and turns it into its own inverse.
    fn toggle(&mut self, w: &mut World) -> Touched {
        let mut t = Touched::default();
        match self {
            Change::Height(s) => {
                let (c, r) = (w.base.cols, w.base.rows);
                t.height = s.swap(&mut w.base.data, c, r);
                if let Some(a) = t.height {
                    w.recompose(Some(a));
                }
            }
            Change::Mask(s) => {
                let (c, r) = (w.mask.width, w.mask.height);
                t.mask = s.swap(&mut w.mask.data, c, r);
            }
            Change::Objects(list) => {
                for (id, before, after) in list.iter_mut().rev() {
                    match *before {
                        Some(o) => {
                            if w.objects.get(*id).is_some() {
                                w.objects.update(*id, o);
                            } else {
                                w.objects.insert_at(*id, o);
                            }
                        }
                        None => {
                            w.objects.remove(*id);
                        }
                    }
                    std::mem::swap(before, after);
                }
                // Modifiers that follow these objects move back with them, so the ground under
                // an object is where it was as soon as the object is.
                let mut area: Option<Rect> = None;
                for (id, _, _) in list.iter() {
                    if let Some(r) = w.sync_attached(*id) {
                        area = Some(area.map_or(r, |a| a.union(r)));
                    }
                }
                if let Some(r) = area {
                    t.height = Some(t.height.map_or(r, |a| a.union(r)));
                }
                t.objects = true;
            }
            Change::Modifiers(prev) => {
                // Recompose only the union of modifiers that were added, removed, moved, or changed.
                let mut area: Option<Rect> = None;
                let mut add = |r: Option<Rect>| {
                    if let Some(r) = r {
                        area = Some(match area { Some(a) => a.union(r), None => r });
                    }
                };
                let max_len = prev.len().max(w.modifiers.len());
                for i in 0..max_len {
                    match (prev.get(i), w.modifiers.get(i)) {
                        (Some(a), Some(b)) if a == b => {}
                        (Some(a), Some(b)) => {
                            if a.enabled { add(w.modifier_rect(a)); }
                            if b.enabled { add(w.modifier_rect(b)); }
                        }
                        (Some(a), None) => if a.enabled { add(w.modifier_rect(a)); },
                        (None, Some(b)) => if b.enabled { add(w.modifier_rect(b)); },
                        (None, None) => {}
                    }
                }
                std::mem::swap(prev, &mut w.modifiers);
                if let Some(r) = area {
                    w.recompose(Some(r));
                    t.height = Some(r);
                }
                t.objects = true;
            }
            Change::ObjectLayers(prev) => {
                std::mem::swap(prev, &mut w.object_layers);
                w.objects.revision += 1;
                t.objects = true;
            }
            Change::SurfaceLayers(prev) => {
                std::mem::swap(prev, &mut w.layers);
                t.layers = true;
            }
            Change::Shapes(prev) => std::mem::swap(prev, &mut w.shape_layers),
            Change::KeyPoints(prev) => std::mem::swap(prev, &mut w.keypoints),
            Change::GroundParts(prev) => std::mem::swap(prev, &mut w.ground_parts),
            Change::Mission(edits) => crate::mission::toggle(&mut w.mission, edits),
            Change::Generators(prev) => std::mem::swap(prev, &mut w.generators),
            Change::Planner(prev) => {
                let now = w.meta.planner.take().map(Box::new);
                w.meta.planner = std::mem::replace(prev, now).map(|p| *p);
            }
            Change::Satellite(prev) => t.satellite = w.sat_set_modifiers(prev),
            Change::MaskMods(prev) => t.mask = w.mask_set_modifiers(prev),
            Change::Routes(routes) => std::mem::swap(routes, &mut w.routes),
            Change::RoadNet(net) => {
                std::mem::swap(net, &mut w.road_net);
                // Ids once given are not given again: a patch may have carried them.
                w.road_net.next_id = w.road_net.next_id.max(net.next_id);
            }
            Change::Holes(holes) => {
                std::mem::swap(holes, &mut w.holes);
                w.holes_rev += 1;
            }
            Change::WholeHeight(v) => {
                std::mem::swap(v, &mut w.base.data);
                w.recompose(None);
                t.height = Some(w.base.full_rect());
                t.objects = true;
            }
            Change::WholeMask(v) => {
                std::mem::swap(v, &mut w.mask.data);
                t.mask = Some(Rect { x0: 0, y0: 0, x1: w.mask.width - 1, y1: w.mask.height - 1 });
            }
            Change::Authors(prev) => std::mem::swap(prev, &mut w.authors),
            Change::Group(list) => {
                // Stored oldest first on the undo side; each toggle reverses the order.
                list.reverse();
                for c in list.iter_mut() {
                    t.merge(c.toggle(w));
                }
            }
        }
        t
    }
    fn bytes(&self) -> usize {
        match self {
            Change::Height(s) => s.bytes(),
            Change::Mask(s) => s.bytes(),
            Change::Objects(l) => l.len() * 80,
            Change::Modifiers(l) => l.len() * 96,
            Change::ObjectLayers(l) => l.len() * 64,
            Change::SurfaceLayers(l) => l.len() * 160,
            Change::Authors(a) => a.as_ref().map_or(0, |a| a.len() * 48),
            Change::Routes(r) => r.iter().map(|x| x.points.len() * 8 + x.centerline.len() * 8 + x.objects.len() * 4).sum(),
            Change::Holes(h) => h.len() * 8,
            Change::RoadNet(n) => n.nodes.len() * 32 + n.edges.len() * 48,
            Change::KeyPoints(k) => k.len() * 96,
            Change::GroundParts(p) => p.len() * 160,
            Change::Mission(e) => e.iter().map(|e| e.bytes()).sum(),
            Change::Generators(l) => l.iter().map(|g| g.objects.len() * 4 + 4096).sum(),
            Change::Planner(_) => 512,
            // Tiles are shared with the live modifiers until one of them is painted on (128x128 RGBA / u8).
            Change::Satellite(l) => l.iter().map(|m| m.tiles.len() * (128 * 128 * 4) + 64).sum(),
            Change::MaskMods(l) => l.iter().map(|m| m.tiles.len() * (128 * 128) + 64).sum(),
            Change::Shapes(l) => l.iter().map(|s| s.shapes.iter().map(|x| x.points.len() * 8 + 64).sum::<usize>()).sum(),
            Change::WholeHeight(v) => v.len() * 4,
            Change::WholeMask(v) => v.len(),
            Change::Group(l) => l.iter().map(|c| c.bytes()).sum(),
        }
    }
}

pub struct History {
    undo: Vec<(String, Change)>,
    redo: Vec<(String, Change)>,
    budget: usize,
    /// Undo stack indices where open transactional groups began; while non-empty, `push` does
    /// not evict older entries so a multi-step commit can never lose its first half to the budget.
    group_starts: Vec<usize>,
    /// Counts every edit; compares with the saved revision.
    pub revision: u64,
    pub saved_revision: u64,
    /// Counts the steps pushed, not those undone or redone.
    pub pushed: u64,
}
impl Default for History {
    fn default() -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), budget: 2 * 1024 * 1024 * 1024, group_starts: Vec::new(), revision: 0, saved_revision: 0, pushed: 0 }
    }
}
impl Change {
    /// Gives the surfaces this step keeps of the mask new numbers.
    fn remap_mask(&mut self, f: &dyn Fn(u8) -> u8) {
        match self {
            Change::Mask(s) => s.tiles.values_mut().for_each(|t| t.iter_mut().for_each(|v| *v = f(*v))),
            Change::WholeMask(v) => v.iter_mut().for_each(|x| *x = f(*x)),
            Change::MaskMods(list) => {
                for m in list {
                    m.tiles.values_mut().for_each(|t| std::sync::Arc::make_mut(t).iter_mut().for_each(|v| *v = f(*v)));
                }
            }
            Change::Group(g) => g.iter_mut().for_each(|c| c.remap_mask(f)),
            _ => {}
        }
    }
}

impl History {
    /// Gives the surfaces in every step new numbers, as when a surface layer is removed, so
    /// what was done before can still be undone. The project becomes unsaved.
    pub fn remap_mask(&mut self, f: &dyn Fn(u8) -> u8) {
        for (_, c) in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            c.remap_mask(f);
        }
        self.revision += 1;
    }
    pub fn dirty(&self) -> bool {
        self.revision != self.saved_revision
    }
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }
    /// True if any undo or redo entry references object slot ids (so `ObjectStore::compact` must wait).
    pub fn references_object_slots(&self) -> bool {
        fn has_objects(c: &Change) -> bool {
            match c {
                Change::Objects(_) => true,
                Change::Group(list) => list.iter().any(has_objects),
                _ => false,
            }
        }
        self.undo.iter().chain(self.redo.iter()).any(|(_, c)| has_objects(c))
    }
    /// The newest `n` steps that can be undone, newest last.
    pub fn recent(&self, n: usize) -> impl Iterator<Item = &Change> {
        self.undo[self.undo.len().saturating_sub(n)..].iter().map(|(_, c)| c)
    }
    fn trim_budget(&mut self) {
        let mut total: usize = self.undo.iter().map(|(_, c)| c.bytes()).sum();
        while total > self.budget && self.undo.len() > 1 {
            total -= self.undo.remove(0).1.bytes();
        }
    }
    /// Starts an atomic group of pushes: budget eviction is deferred until [`Self::end_group`]
    /// joins them into one [`Change::Group`], so a large commit (e.g. a million generated objects
    /// plus generator state) can never have its earlier half evicted mid-commit.
    pub fn begin_group(&mut self) {
        self.group_starts.push(self.undo.len());
    }
    /// Joins everything pushed since the matching [`Self::begin_group`] into one undo step, then
    /// trims older entries to stay within the memory budget.
    pub fn end_group(&mut self, label: impl Into<String>) {
        let Some(start) = self.group_starts.pop() else { return };
        if self.undo.len() > start + 1 {
            let group: Vec<Change> = self.undo.drain(start..).map(|(_, c)| c).collect();
            self.undo.push((label.into(), Change::Group(group)));
        } else if let Some(last) = self.undo.get_mut(start) {
            last.0 = label.into();
        }
        if self.group_starts.is_empty() {
            self.trim_budget();
        }
    }
    pub fn push(&mut self, label: impl Into<String>, change: Change) {
        self.undo.push((label.into(), change));
        self.redo.clear();
        self.revision += 1;
        self.pushed += 1;
        if self.group_starts.is_empty() {
            self.trim_budget();
        }
    }
    /// Joins the most recent `n` entries so one undo reverts them together.
    pub fn group_last(&mut self, n: usize, label: impl Into<String>) {
        if n < 2 || self.undo.len() < n {
            return;
        }
        let at = self.undo.len() - n;
        let group: Vec<Change> = self.undo.drain(at..).map(|(_, c)| c).collect();
        self.undo.push((label.into(), Change::Group(group)));
    }
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|(l, _)| l.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|(l, _)| l.as_str())
    }
    pub fn undo(&mut self, w: &mut World) -> Option<Touched> {
        let (l, mut c) = self.undo.pop()?;
        let t = c.toggle(w);
        self.redo.push((l, c));
        self.revision += 1;
        Some(t)
    }
    pub fn redo(&mut self, w: &mut World) -> Option<Touched> {
        let (l, mut c) = self.redo.pop()?;
        let t = c.toggle(w);
        self.undo.push((l, c));
        self.revision += 1;
        Some(t)
    }
    pub fn labels(&self) -> Vec<String> {
        self.undo.iter().map(|(l, _)| l.clone()).collect()
    }
    /// How many steps are done now, and how many there are with those undone.
    pub fn steps(&self) -> (usize, usize) {
        (self.undo.len(), self.undo.len() + self.redo.len())
    }
    /// Step `i` in the order the steps were made, the undone ones after those done.
    pub fn step(&self, i: usize) -> Option<(&str, &Change)> {
        let n = self.undo.len();
        let (l, c) = if i < n { &self.undo[i] } else { self.redo.get((self.redo.len() + n).checked_sub(i + 1)?)? };
        Some((l, c))
    }
    /// Undoes or redoes until the first `done` steps are done. None when they already are.
    pub fn go_to(&mut self, done: usize, w: &mut World) -> Option<Touched> {
        let mut all: Option<Touched> = None;
        loop {
            let step = match self.undo.len().cmp(&done) {
                std::cmp::Ordering::Greater => self.undo(w),
                std::cmp::Ordering::Less => self.redo(w),
                std::cmp::Ordering::Equal => None,
            };
            let Some(t) = step else { return all };
            all.get_or_insert_with(Touched::default).merge(t);
        }
    }
}

/// State of a sculpt stroke between mouse press and release.
pub struct SculptStroke {
    pub tool: SculptTool,
    pub brush: Brush,
    pub snapshot: TileSnapshot<f32>,
    /// Height picked at the start for flatten.
    pub target: f32,
    /// Start of the ramp.
    pub start: [f32; 2],
    pub noise: Perlin,
    pub shape: BrushShape,
    /// How much the edge of the brush is broken up, 0..1.
    pub edge_noise: f32,
    /// A picture in place of the shape.
    pub stamp: Option<std::sync::Arc<Stamp>>,
    /// Above 0 the brush sprays dots instead of covering its area; their density, 0..1.
    pub spray: f32,
    /// Counts the dabs, so every one sprays other dots.
    pub dab: u32,
    /// How the rain of the hydraulic erosion brush works; droplets and seed are set per dab.
    pub erosion: ErosionParams,
    /// Degrees of slope the thermal erosion brush leaves alone.
    pub talus: f32,
    /// Droplets or passes not carried out yet: a short dab may be worth only a part of one.
    owed: f32,
}

/// The ground round a dab as erosion leaves it: a piece of the heightmap whose first vertex is
/// at `x0`, `y0` of the whole.
struct Eroded {
    ground: Heightmap,
    x0: usize,
    y0: usize,
}

impl SculptStroke {
    pub fn begin(tool: SculptTool, brush: Brush, w: &World, x: f32, z: f32) -> Self {
        Self { tool, brush, snapshot: TileSnapshot::default(), target: w.base.sample(x, z), start: [x, z], noise: Perlin::new(1234), shape: BrushShape::Circle, edge_noise: 0.0, stamp: None, spray: 0.0, dab: 0, erosion: ErosionParams::default(), talus: 35.0, owed: 0.0 }
    }
    /// Erodes a copy of the ground round the dab at `r`, as the erosion generators do the whole
    /// map. None while the time passed is not worth a droplet or a pass yet.
    fn erode(&mut self, w: &World, r: Rect, dt: f32) -> Option<Eroded> {
        let (x0, y0) = (r.x0.saturating_sub(AROUND), r.y0.saturating_sub(AROUND));
        let (x1, y1) = ((r.x1 + AROUND).min(w.base.cols - 1), (r.y1 + AROUND).min(w.base.rows - 1));
        let around = Rect { x0, y0, x1, y1 };
        // Too narrow a strip for erosion to work on.
        if around.width() < 4 || around.height() < 4 {
            return None;
        }
        let per_second = match self.tool {
            SculptTool::HydraulicErosion => (r.width() * r.height()) as f32 * RAIN,
            _ => SLIDES,
        };
        self.owed += per_second * self.brush.strength * dt;
        let most = if self.tool == SculptTool::HydraulicErosion { MOST_DROPLETS } else { MOST_PASSES };
        let now = self.owed.min(most).floor();
        if now < 1.0 {
            return None;
        }
        // Work beyond the most of one dab is dropped, not saved up.
        self.owed = (self.owed - now).min(1.0);
        let mut ground = Heightmap { cols: around.width(), rows: around.height(), cell: w.base.cell, data: copy_rect(&w.base, around) };
        let job = Job::default();
        if self.tool == SculptTool::HydraulicErosion {
            // The rain falls on the square of the brush.
            let span = |from: usize, to: usize, len: usize| {
                let a = (from as f32).max(1.0);
                (a, (to as f32 + 1.0).min(len as f32 - 2.0).max(a + 0.5))
            };
            let (across, along) = (span(r.x0 - x0, r.x1 - x0, ground.cols), span(r.y0 - y0, r.y1 - y0, ground.rows));
            let p = ErosionParams { droplets: now as u32, seed: self.erosion.seed.wrapping_add(self.dab as u64 * 7919), ..self.erosion.clone() };
            crate::gen::erode_droplets(&mut ground, &p, &job, |rng| (rng.gen_range(across.0..across.1), rng.gen_range(along.0..along.1)));
        } else {
            crate::gen::thermal_erosion(&mut ground, now as u32, self.talus, &job);
        }
        Some(Eroded { ground, x0, y0 })
    }
    /// Applies one step of the stroke at a world position; `dt` in seconds.
    pub fn apply(&mut self, w: &mut World, x: f32, z: f32, dt: f32) -> Option<Rect> {
        let r = w.base.rect_around(x, z, self.brush.radius)?;
        let (cols, rows) = (w.base.cols, w.base.rows);
        self.dab = self.dab.wrapping_add(1);
        let eroded = match self.tool {
            SculptTool::HydraulicErosion | SculptTool::ThermalErosion => Some(self.erode(w, r, dt)?),
            _ => None,
        };
        self.snapshot.capture(&w.base.data, cols, rows, r);
        let cell = w.base.cell;
        let rate = self.brush.strength * dt;
        let blend = (rate * 0.12).clamp(0.0, 1.0);
        let source: Vec<f32> = if self.tool == SculptTool::Smooth { copy_rect(&w.base, r) } else { Vec::new() };
        let stride = r.width();
        let chance = if self.spray > 0.0 { spray_chance(self.spray, dt) } else { 1.0 };
        for j in r.y0..=r.y1 {
            for i in r.x0..=r.x1 {
                let (px, pz) = (i as f32 * cell, j as f32 * cell);
                let mut d = self.shape.distance(px - x, pz - z);
                if self.edge_noise > 0.0 {
                    let scale = (self.brush.radius * 0.4).max(1.0);
                    d += self.noise.fbm(px / scale, pz / scale, 3, 0.5, 2.0) * self.edge_noise * self.brush.radius;
                }
                let k_raw = match &self.stamp {
                    // The picture is the shape and its own falloff.
                    Some(s) => s.sample((px - x) / self.brush.radius, (z - pz) / self.brush.radius),
                    None => self.brush.weight(d),
                };
                // Raise/Lower preserve signed relief from terrain stamps (e.g. craters, valleys);
                // other tools treat the stamp as a 0..1 weight mask.
                let signed = matches!(self.tool, SculptTool::Raise | SculptTool::Lower);
                let k = if signed { k_raw } else { k_raw.abs() };
                if k == 0.0 || (!signed && k <= 0.0) || (chance < 1.0 && speckle(i, j, self.dab) >= chance) {
                    continue;
                }
                let h = w.base.at(i, j);
                let v = match self.tool {
                    SculptTool::Raise => h + rate * k,
                    SculptTool::Lower => h - rate * k,
                    SculptTool::Flatten | SculptTool::SetHeight => h + (self.target - h) * (blend * 4.0 * k).min(1.0),
                    SculptTool::Noise => h + self.noise.fbm(px / 60.0, pz / 60.0, 4, 0.5, 2.0) * rate * k,
                    SculptTool::Smooth => {
                        let get = |a: i64, b: i64| {
                            let ax = (a.clamp(r.x0 as i64, r.x1 as i64) as usize) - r.x0;
                            let bx = (b.clamp(r.y0 as i64, r.y1 as i64) as usize) - r.y0;
                            source[bx * stride + ax]
                        };
                        let (a, b) = (i as i64, j as i64);
                        let avg = (get(a - 1, b) + get(a + 1, b) + get(a, b - 1) + get(a, b + 1) + get(a - 1, b - 1) + get(a + 1, b + 1) + get(a - 1, b + 1) + get(a + 1, b - 1)) / 8.0;
                        h + (avg - h) * (blend * 8.0 * k).min(1.0)
                    }
                    SculptTool::HydraulicErosion | SculptTool::ThermalErosion => {
                        let e = eroded.as_ref().expect("eroded above");
                        h + (e.ground.at(i - e.x0, j - e.y0) - h) * k.min(1.0)
                    }
                    SculptTool::Ramp => {
                        let (dx, dz) = (x - self.start[0], z - self.start[1]);
                        let l2 = (dx * dx + dz * dz).max(1.0);
                        let t = (((px - self.start[0]) * dx + (pz - self.start[1]) * dz) / l2).clamp(0.0, 1.0);
                        let end = w.height.sample(x, z);
                        let goal = self.target + (end - self.target) * t;
                        h + (goal - h) * (blend * 6.0 * k).min(1.0)
                    }
                };
                w.base.set(i, j, v);
            }
        }
        w.recompose(Some(r));
        Some(r)
    }
    pub fn finish(self) -> Option<Change> {
        (!self.snapshot.is_empty()).then_some(Change::Height(self.snapshot))
    }
}

fn copy_rect(h: &Heightmap, r: Rect) -> Vec<f32> {
    let mut out = Vec::with_capacity(r.width() * r.height());
    for j in r.y0..=r.y1 {
        out.extend_from_slice(&h.data[j * h.cols + r.x0..=j * h.cols + r.x1]);
    }
    out
}

/// Paints surface layers into the mask.
#[derive(Default)]
pub struct MaskStroke {
    pub snapshot: TileSnapshot<u8>,
    pub shape: BrushShape,
    /// Paints only over this surface.
    pub only_on: Option<u8>,
    /// Paints only where the ground meets conditions; [`MaskStroke::read_ground`] before each dab.
    pub ground: Option<crate::analysis::GroundMask>,
    /// Keeps tiles within the project's surface limit.
    pub guard: Option<crate::mask_limit::TileGuard>,
    /// A picture in place of the shape; it paints where it is lighter than mid grey.
    pub stamp: Option<std::sync::Arc<Stamp>>,
    /// Above 0 the brush sprays dots instead of covering its area; their density, 0..1.
    pub spray: f32,
    /// Seconds since the last dab, for the spray.
    pub dt: f32,
    /// Counts the dabs, so every one sprays other dots.
    pub dab: u32,
    /// Something was painted so far.
    pub painted: bool,
    /// Some ground under the brush met its conditions so far.
    pub met: bool,
}

impl MaskStroke {
    /// The pixels of the mask a dab at (x, z) can touch, its middle and its radius in pixels.
    pub fn dab_area(mask: &MaskMap, size_m: f32, x: f32, z: f32, radius: f32) -> Option<(Rect, [f32; 2], f32)> {
        let px = mask.width as f32 / size_m;
        let (cx, cy) = (x * px, (1.0 - z / size_m) * mask.height as f32);
        let rp = (radius * px).max(0.5);
        let (x0, y0) = (((cx - rp).floor() as i64).max(0), ((cy - rp).floor() as i64).max(0));
        let (x1, y1) = (((cx + rp).ceil() as i64).min(mask.width as i64 - 1), ((cy + rp).ceil() as i64).min(mask.height as i64 - 1));
        if x0 > x1 || y0 > y1 {
            return None;
        }
        Some((Rect { x0: x0 as usize, y0: y0 as usize, x1: x1 as usize, y1: y1 as usize }, [cx, cy], rp))
    }

    /// Reads the ground under the dab about to be laid at (x, z), when the stroke has conditions.
    pub fn read_ground(&mut self, w: &World, x: f32, z: f32, radius: f32) {
        let size = w.meta.size_m();
        if let (Some(g), Some((r, _, _))) = (&mut self.ground, Self::dab_area(&w.mask, size, x, z, radius)) {
            g.prepare(&w.height, size, r);
        }
    }

    /// `scatter` breaks the edge up with noise so surfaces do not meet on a clean circle.
    pub fn apply(&mut self, mask: &mut MaskMap, size_m: f32, x: f32, z: f32, radius: f32, layer: u8, scatter: f32) -> Option<Rect> {
        let (r, [cx, cy], rp) = Self::dab_area(mask, size_m, x, z, radius)?;
        self.snapshot.capture(&mask.data, mask.width, mask.height, r);
        self.dab = self.dab.wrapping_add(1);
        let chance = if self.spray > 0.0 { spray_chance(self.spray, if self.dt > 0.0 { self.dt } else { 1.0 / 30.0 }) } else { 1.0 };
        for y in r.y0..=r.y1 {
            for xp in r.x0..=r.x1 {
                let (dx, dy) = (xp as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let n = if scatter > 0.0 {
                    let h = (xp as u32).wrapping_mul(73856093) ^ (y as u32).wrapping_mul(19349663);
                    ((h.wrapping_mul(2654435761) >> 16) & 255) as f32 / 255.0
                } else {
                    0.0
                };
                let inside = match &self.stamp {
                    Some(s) => s.sample(dx / rp, dy / rp) > 0.5 + (n - 0.5) * scatter,
                    None => self.shape.distance(dx, dy) <= rp * (1.0 - scatter * n),
                };
                if !inside || (chance < 1.0 && speckle(xp, y, self.dab) >= chance) {
                    continue;
                }
                if self.ground.as_ref().is_some_and(|g| !g.allows(xp, y)) {
                    continue;
                }
                self.met = true;
                let at = y * mask.width + xp;
                if mask.data[at] == layer || self.only_on.is_some_and(|l| l != mask.data[at]) {
                    continue;
                }
                if self.guard.as_mut().is_some_and(|g| !g.allow(mask, xp, y, layer)) {
                    continue;
                }
                mask.data[at] = layer;
                self.painted = true;
            }
        }
        Some(r)
    }
    pub fn finish(self) -> Option<Change> {
        (!self.snapshot.is_empty()).then_some(Change::Mask(self.snapshot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    fn world() -> World {
        World::new(WorldMeta::new("T", 256, 8.0), 100.0)
    }
    #[test]
    fn a_baked_modifier_leaves_its_shape_in_the_terrain() {
        use crate::world::{ModMode, ModShape, TerrainModifier};
        let mut w = world();
        let hill = TerrainModifier { id: 7, name: "hill".into(), enabled: true, x: 1000.0, z: 1000.0, yaw: 0.0, shape: ModShape::Stamp { stamp: crate::terrain_stamps::StampForm::Hill.stamp(), size: 400.0, height: 30.0 }, mode: ModMode::Offset, target: None, amount: 0.0, falloff: 0.0, attached: None, follow: false };
        let pad = TerrainModifier { id: 8, name: "pad".into(), shape: ModShape::Circle { radius: 20.0 }, mode: ModMode::Offset, amount: 2.0, falloff: 10.0, x: 1500.0, z: 1500.0, ..hill.clone() };
        w.modifiers = vec![hill, pad];
        w.recompose(None);
        let top = w.height.sample(1000.0, 1000.0);
        assert!(top > 125.0);
        let (mut before, area) = bake_modifiers(&mut w, &[7]).unwrap();
        w.modifiers.retain(|m| m.id != 7);
        w.recompose(None);
        // The hill is in the sculpted terrain now, and the other modifier is as it was.
        assert!((w.base.sample(1000.0, 1000.0) - top).abs() < 0.01);
        assert!((w.height.sample(1000.0, 1000.0) - top).abs() < 0.01);
        assert!((w.height.sample(1500.0, 1500.0) - 102.0).abs() < 0.01);
        // Undo gives the old terrain back.
        let (c, r) = (w.base.cols, w.base.rows);
        assert!(before.swap(&mut w.base.data, c, r).is_some_and(|a| a.x0 <= area.x0 && a.x1 >= area.x1));
        assert_eq!(w.base.sample(1000.0, 1000.0), 100.0);
    }
    /// A square mound with steep sides in the middle of flat ground.
    fn mound() -> World {
        let mut w = world();
        for j in 0..w.base.rows {
            for i in 0..w.base.cols {
                let d = (i as f32 * 8.0 - 1000.0).abs().max((j as f32 * 8.0 - 1000.0).abs());
                w.base.set(i, j, 100.0 + (160.0 - d).clamp(0.0, 80.0));
            }
        }
        w.recompose(None);
        w
    }
    fn rub(tool: SculptTool, seconds: f32, dab: f32) -> (World, Vec<f32>, Option<Change>) {
        let mut w = mound();
        let before = w.base.data.clone();
        let mut s = SculptStroke::begin(tool, Brush { radius: 250.0, falloff: 0.3, strength: 10.0 }, &w, 1000.0, 1000.0);
        for _ in 0..(seconds / dab).round() as usize {
            s.apply(&mut w, 1000.0, 1000.0, dab);
        }
        (w, before, s.finish())
    }
    /// Vertices that changed, and how far the furthest of them lies from the brush centre.
    fn changed(w: &World, before: &[f32]) -> (usize, f32) {
        let cols = w.base.cols;
        before.iter().zip(&w.base.data).enumerate().filter(|(_, (a, b))| (**a - **b).abs() > 1e-3).fold((0, 0.0f32), |(n, far), (k, _)| (n + 1, far.max(((k % cols) as f32 * 8.0 - 1000.0).hypot((k / cols) as f32 * 8.0 - 1000.0))))
    }
    /// The steepest step between neighbouring vertices along a line over the mound, in metres.
    fn steepest(w: &World) -> f32 {
        (100..150).map(|i| (w.base.at(i + 1, 125) - w.base.at(i, 125)).abs()).fold(0.0, f32::max)
    }
    #[test]
    fn thermal_erosion_under_the_brush_lays_steep_sides_down() {
        let (mut w, before, change) = rub(SculptTool::ThermalErosion, 4.0, 1.0 / 30.0);
        assert!(steepest(&mound()) > 7.9 && steepest(&w) < 7.0, "{}", steepest(&w));
        let (n, far) = changed(&w, &before);
        assert!(n > 100 && far <= 250.0, "{n} {far}");
        // One step to undo.
        let mut h = History::default();
        h.push("sculpt", change.unwrap());
        h.undo(&mut w);
        assert_eq!(w.base.data, before);
    }
    #[test]
    fn hydraulic_erosion_under_the_brush_washes_the_slopes() {
        let (w, before, change) = rub(SculptTool::HydraulicErosion, 4.0, 1.0 / 30.0);
        let (n, far) = changed(&w, &before);
        assert!(n > 300 && far <= 250.0, "{n} {far}");
        assert!(w.base.data.iter().all(|v| v.is_finite() && (50.0..250.0).contains(v)));
        assert!(change.is_some());
        // Rain too short for a whole droplet is saved up until there is one.
        let (w, before, _) = rub(SculptTool::HydraulicErosion, 1.0, 1.0 / 2000.0);
        assert!(changed(&w, &before).0 > 50);
    }
    #[test]
    fn erosion_at_the_edge_of_the_map_stays_inside_it() {
        let mut w = world();
        for tool in [SculptTool::HydraulicErosion, SculptTool::ThermalErosion] {
            let mut s = SculptStroke::begin(tool, Brush { radius: 40.0, falloff: 0.5, strength: 200.0 }, &w, 0.0, 0.0);
            for p in [[0.0, 0.0], [2047.0, 2047.0], [-30.0, 500.0], [5000.0, 5000.0]] {
                s.apply(&mut w, p[0], p[1], 0.1);
            }
        }
        assert!(w.base.data.iter().all(|v| v.is_finite()));
    }
    #[test]
    fn a_new_mask_colour_undoes_and_redoes() {
        let mut w = world();
        w.layers = (0..2).map(|k| crate::world::SurfaceLayer { name: format!("l{k}"), texture: String::new(), material: String::new(), color: [k as u8 * 100; 3] }).collect();
        let mut h = History::default();
        let before = w.layers.clone();
        w.layers[1].color = [255, 0, 0];
        h.push("Mask colour", Change::SurfaceLayers(before));
        let t = h.undo(&mut w).unwrap();
        assert!(t.layers);
        assert_eq!(w.layers[1].color, [100; 3]);
        h.redo(&mut w);
        assert_eq!(w.layers[1].color, [255, 0, 0]);
    }
    #[test]
    fn steps_before_a_removed_layer_still_undo() {
        let mut w = world();
        w.layers = (0..3).map(|k| crate::world::SurfaceLayer { name: format!("l{k}"), texture: String::new(), material: String::new(), color: [0; 3] }).collect();
        w.mask.data.iter_mut().for_each(|v| *v = 2);
        // Painted layer 1 over all of it, then layer 0 is removed, its ground going to layer 2.
        let mut h = History::default();
        h.push("paint", Change::WholeMask(w.mask.data.clone()));
        w.mask.data.iter_mut().for_each(|v| *v = 1);
        assert!(w.remove_surface_layer(0, 2));
        h.remap_mask(&crate::maskmod::layer_remap(0, 2));
        assert!(w.mask.data.iter().all(|v| *v == 0));
        // Undoing the painting brings back what was there: layer 2 then, layer 1 now.
        h.undo(&mut w);
        assert!(w.mask.data.iter().all(|v| *v == 1));
    }
    #[test]
    fn undoing_a_move_brings_the_ground_under_the_object_back() {
        let mut w = World::new(crate::world::WorldMeta::new("u", 128, 8.0), 10.0);
        let o = crate::objects::Obj { x: 500.0, z: 500.0, elevation: 14.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: crate::objects::FLAG_ABSOLUTE };
        let id = w.objects.insert(o);
        let mut m = crate::gen::pad_modifier(&mut w, id, 5.0, 5.0, 1.0, 8.0).unwrap();
        m.follow = true;
        w.modifiers.push(m);
        w.sync_attached(id);
        let mut h = History::default();
        let up = crate::objects::Obj { elevation: 20.0, ..o };
        w.objects.update(id, up);
        w.sync_attached(id);
        h.push("move", Change::Objects(vec![(id, Some(o), Some(up))]));
        assert!((w.height.sample(500.0, 500.0) - 20.0).abs() < 0.01);
        h.undo(&mut w);
        assert!((w.height.sample(500.0, 500.0) - 14.0).abs() < 0.01, "{}", w.height.sample(500.0, 500.0));
        h.redo(&mut w);
        assert!((w.height.sample(500.0, 500.0) - 20.0).abs() < 0.01);
    }

    #[test]
    fn set_height_paints_the_ground_to_the_copied_height() {
        let mut w = world();
        let brush = Brush { radius: 100.0, falloff: 0.5, strength: 100.0 };
        let mut s = SculptStroke::begin(SculptTool::SetHeight, brush, &w, 500.0, 500.0);
        s.target = 140.0;
        for _ in 0..200 {
            s.apply(&mut w, 500.0, 500.0, 0.05);
        }
        assert!((w.height.sample(500.0, 500.0) - 140.0).abs() < 0.5);
        // Far from the brush nothing changed.
        assert_eq!(w.height.sample(900.0, 900.0), 100.0);
    }
    #[test]
    fn raise_undo_redo_restores_exact_heights() {
        let mut w = world();
        let mut h = History::default();
        let brush = Brush { radius: 100.0, falloff: 0.5, strength: 10.0 };
        let mut s = SculptStroke::begin(SculptTool::Raise, brush, &w, 500.0, 500.0);
        s.apply(&mut w, 500.0, 500.0, 1.0);
        s.apply(&mut w, 540.0, 500.0, 1.0);
        let raised = w.base.data.clone();
        assert!(w.height.sample(500.0, 500.0) > 105.0);
        h.push("sculpt", s.finish().unwrap());
        assert!(h.dirty());
        h.undo(&mut w).unwrap();
        assert!(w.base.data.iter().all(|v| *v == 100.0));
        assert!(w.height.data.iter().all(|v| *v == 100.0));
        h.redo(&mut w).unwrap();
        assert_eq!(w.base.data, raised);
    }
    #[test]
    fn flatten_moves_toward_start_height() {
        let mut w = world();
        for j in 0..256 { for i in 0..256 { w.base.set(i, j, i as f32); } }
        w.recompose(None);
        let brush = Brush { radius: 200.0, falloff: 0.0, strength: 30.0 };
        let mut s = SculptStroke::begin(SculptTool::Flatten, brush, &w, 800.0, 800.0);
        for _ in 0..30 { s.apply(&mut w, 800.0, 800.0, 0.1); }
        assert!((w.base.sample(900.0, 800.0) - 100.0).abs() < 1.0);
    }
    #[test]
    fn smooth_reduces_a_spike() {
        let mut w = world();
        w.base.set(100, 100, 200.0);
        w.recompose(None);
        let brush = Brush { radius: 50.0, falloff: 0.0, strength: 30.0 };
        let mut s = SculptStroke::begin(SculptTool::Smooth, brush, &w, 800.0, 800.0);
        s.apply(&mut w, 800.0, 800.0, 0.3);
        assert!(w.base.at(100, 100) < 120.0);
    }
    #[test]
    fn a_picture_brush_paints_its_white_part_only() {
        let mut w = world();
        let size = w.meta.size_m();
        // West half white, east half black.
        let la: Vec<[u8; 2]> = (0..16).flat_map(|_| (0..16).map(|x| if x < 8 { [255, 255] } else { [0, 255] })).collect();
        let stamp = std::sync::Arc::new(Stamp::from_luma_alpha(16, 16, &la));
        let mut m = MaskStroke { stamp: Some(stamp.clone()), ..Default::default() };
        m.apply(&mut w.mask, size, 1000.0, 1000.0, 40.0, 3, 0.0).unwrap();
        assert_eq!(w.mask.sample(980.0, 1000.0, size), 3);
        assert_eq!(w.mask.sample(1020.0, 1000.0, size), 0);
        let brush = Brush { radius: 100.0, falloff: 0.0, strength: 10.0 };
        let mut s = SculptStroke::begin(SculptTool::Raise, brush, &w, 1000.0, 1000.0);
        s.stamp = Some(stamp);
        s.apply(&mut w, 1000.0, 1000.0, 1.0);
        assert!(w.base.sample(950.0, 1000.0) > 109.0 && (w.base.sample(1050.0, 1000.0) - 100.0).abs() < 0.01);
    }
    #[test]
    fn a_spray_covers_part_of_its_area_and_fills_up() {
        let mut w = world();
        let size = w.meta.size_m();
        let mut m = MaskStroke { spray: 0.1, dt: 1.0 / 30.0, ..Default::default() };
        let covered = |w: &World| (0..40).flat_map(|a| (0..40).map(move |b| (a, b))).filter(|(a, b)| w.mask.sample(980.0 + *a as f32, 980.0 + *b as f32, size) == 3).count();
        m.apply(&mut w.mask, size, 1000.0, 1000.0, 40.0, 3, 0.0).unwrap();
        let once = covered(&w);
        assert!(once > 50 && once < 400, "{once}");
        for _ in 0..40 { m.apply(&mut w.mask, size, 1000.0, 1000.0, 40.0, 3, 0.0); }
        assert!(covered(&w) > 1400, "{}", covered(&w));
    }
    #[test]
    fn a_brush_with_conditions_paints_only_where_they_hold() {
        use crate::analysis::{Conditions, GroundMask};
        let mut w = mound();
        let size = w.meta.size_m();
        let top = Conditions { height: Some([150.0, 500.0]), ..Default::default() };
        let ground = GroundMask::new(top, Default::default(), w.mask.width, w.mask.height);
        let mut m = MaskStroke { ground: Some(ground), ..Default::default() };
        for x in [1000.0, 1100.0] {
            m.read_ground(&w, x, 1000.0, 200.0);
            m.apply(&mut w.mask, size, x, 1000.0, 200.0, 3, 0.0).unwrap();
        }
        // The mound is over 150 m within 110 m of its middle, and flat ground lies round it.
        for (x, z, painted) in [(1000.0, 1000.0, true), (1100.0, 1000.0, true), (900.0, 1000.0, true), (1125.0, 1000.0, false), (1000.0, 1125.0, false), (1000.0, 1090.0, true), (1250.0, 1000.0, false)] {
            assert_eq!(w.mask.sample(x, z, size) == 3, painted, "{x} {z}");
        }
    }
    #[test]
    fn mask_stroke_paints_and_undoes() {
        let mut w = world();
        let mut h = History::default();
        let size = w.meta.size_m();
        let mut m = MaskStroke::default();
        m.apply(&mut w.mask, size, 1000.0, 1000.0, 20.0, 3, 0.0).unwrap();
        assert_eq!(w.mask.sample(1000.0, 1000.0, size), 3);
        assert_eq!(w.mask.sample(1100.0, 1000.0, size), 0);
        h.push("paint", m.finish().unwrap());
        h.undo(&mut w).unwrap();
        assert_eq!(w.mask.sample(1000.0, 1000.0, size), 0);
    }
    #[test]
    fn going_to_a_step_undoes_and_redoes_all_between() {
        let mut w = world();
        let mut h = History::default();
        let model = w.objects.intern("a.p3d");
        for k in 0..4 {
            let o = Obj { x: k as f32, z: 0.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 };
            let id = w.objects.insert(o);
            h.push(format!("{k}"), Change::Objects(vec![(id, None, Some(o))]));
        }
        let names = |h: &History| (0..h.steps().1).map(|i| h.step(i).unwrap().0.to_string()).collect::<Vec<_>>();
        assert!(h.go_to(4, &mut w).is_none());
        assert!(h.go_to(1, &mut w).unwrap().objects);
        assert_eq!((h.steps(), w.objects.len()), ((1, 4), 1));
        assert_eq!(names(&h), ["0", "1", "2", "3"], "the undone steps keep their order");
        h.go_to(3, &mut w);
        assert_eq!((h.steps(), w.objects.len()), ((3, 4), 3));
        assert_eq!(names(&h), ["0", "1", "2", "3"]);
        // Past the last step, as far as it goes.
        h.go_to(9, &mut w);
        assert_eq!((h.steps(), w.objects.len()), ((4, 4), 4));
        h.go_to(0, &mut w);
        assert_eq!((h.steps(), w.objects.len()), ((0, 4), 0));
        assert!(h.step(4).is_none());
        // A new step takes the place of the undone ones.
        h.push("new", Change::Objects(Vec::new()));
        assert_eq!(names(&h), ["new"]);
    }
    #[test]
    fn grouped_changes_undo_together() {
        let mut w = world();
        let mut h = History::default();
        let o = Obj { x: 5.0, z: 5.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let id = w.objects.insert(o);
        h.push("place", Change::Objects(vec![(id, None, Some(o))]));
        let brush = Brush { radius: 100.0, falloff: 0.0, strength: 10.0 };
        let mut s = SculptStroke::begin(SculptTool::Raise, brush, &w, 500.0, 500.0);
        s.apply(&mut w, 500.0, 500.0, 1.0);
        h.push("sculpt", s.finish().unwrap());
        h.group_last(2, "both");
        assert_eq!(h.undo_label(), Some("both"));
        h.undo(&mut w).unwrap();
        assert_eq!(w.objects.len(), 0);
        assert_eq!(w.base.sample(500.0, 500.0), 100.0);
        h.redo(&mut w).unwrap();
        assert_eq!(w.objects.len(), 1);
        assert!(w.base.sample(500.0, 500.0) > 100.0);
        h.undo(&mut w).unwrap();
        assert_eq!(w.objects.len(), 0);
    }
    #[test]
    fn object_changes_are_reversible() {
        let mut w = world();
        let mut h = History::default();
        let o = Obj { x: 5.0, z: 5.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let id = w.objects.insert(o);
        h.push("place", Change::Objects(vec![(id, None, Some(o))]));
        h.undo(&mut w).unwrap();
        assert_eq!(w.objects.len(), 0);
        h.redo(&mut w).unwrap();
        assert_eq!(w.objects.get(id), Some(&o));
    }

    #[test]
    fn atomic_group_never_evicts_its_own_parts_over_budget() {
        let mut w = world();
        let mut h = History { budget: 16, ..Default::default() };
        let o = Obj { x: 5.0, z: 5.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let before_gens = w.generators.clone();
        h.begin_group();
        let id = w.objects.insert(o);
        h.push("objects", Change::Objects(vec![(id, None, Some(o))]));
        w.generators.push(crate::library::GeneratorInstance { id: 1, name: "Biomes".into(), kind: crate::library::GeneratorKind::Biomes(Default::default()), target: crate::library::GenTarget::Map, objects: vec![id], modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
        h.push("gens", Change::Generators(before_gens));
        h.end_group("Biomes");
        assert_eq!(h.undo_label(), Some("Biomes"));
        // Even though the objects change alone exceeded `budget`, undo reverts BOTH objects and generator together.
        h.undo(&mut w).unwrap();
        assert_eq!(w.objects.len(), 0);
        assert!(w.generators.is_empty());
    }
}
