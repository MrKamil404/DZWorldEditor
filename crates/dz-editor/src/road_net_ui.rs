//! Generated roads in the editor: drawing and editing the road network, and its models in the
//! views. A second way of making roads, next to the classic roads of game parts; the Roads
//! panel switches between the two. They are drawn and edited as classic roads are: the same
//! points (`app.line.points`), keys, angle snap and tools (New road, Edit routes); points put
//! on a road or one of its points join it there.
//!
//! The views show the very models a build writes (`dz_core::road_net::pieces`), read back
//! from their bytes, so what is seen is what the game gets.
use crate::app::App;
use crate::camera::View;
use crate::i18n::{t, tf};
use crate::panels::{about, hint};
use crate::theme::{self, row, section};
use dz_core::edit::Change;
use dz_core::road_net::{self, bed::RoadGrade, structure, RoadNet, RoadStyle};
use eframe::egui::{self, vec2, Color32, Pos2, Stroke};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// Model ids of the generated road pieces in the renderer: above the proxies, below the clutter.
pub const GEN_BASE: u32 = 0x7C00_0000;

/// Which way the Roads panel makes roads.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum RoadSystem {
    #[default]
    Classic,
    Generated,
}

/// A generated model as the views draw it.
pub struct NetPiece {
    pub key: u32,
    pub origin: [f32; 2],
    /// Height of the origin of models that keep their shape (bridges, tunnels).
    pub height: Option<f32>,
    pub lies: crate::models::Lies,
    /// Farthest point from the origin, m.
    pub radius: f32,
    pub mesh: Arc<dayz_road_tool::mesh3d::ModelMesh>,
    /// The textures made for it (ends of roads in a junction, road paint).
    pub textures: Vec<(String, Arc<road_net::junction::Image>)>,
    /// The materials made for it.
    pub materials: Vec<(String, String)>,
}

/// Active tab inside the Road catalog window.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum RoadCatalogTab {
    #[default]
    Roads,
    Decals,
    EntryLines,
    Signs,
}

#[derive(Default)]
pub struct NetTool {
    pub system: RoadSystem,
    /// Active tab of the Road catalog window.
    pub catalog_tab: RoadCatalogTab,
    /// Draft fields for creating a new custom road in the Road catalog.
    pub catalog_new_name: String,
    pub catalog_new_preset: String,
    pub catalog_decal_filter: String,
    pub catalog_sign_filter: String,
    /// Cached 64×64 thumbnails for road markings, decals and junction entry lines.
    pub mark_thumbs: HashMap<String, Option<egui::TextureHandle>>,
    /// Cached game road decals discovered on the work drive `(work_drive, decals)`.
    pub game_decals: Option<(std::path::PathBuf, Vec<road_net::marks::GameDecal>)>,
    /// Cached game traffic signs discovered on the work drive `(work_drive, signs)`.
    pub game_signs: Option<(std::path::PathBuf, Vec<road_net::signs::GameSign>)>,
    /// Settings for automatic road sign, traffic light and railway signal placement.
    pub auto_signs: road_net::signs::AutoSignConfig,
    /// Road type of new roads; the first one known when empty.
    pub family: String,
    /// New roads are laid through the clicked points when they are all there (and may be searched
    /// across the terrain), instead of being shown while they are drawn.
    pub by_points: bool,
    /// A new road that crosses a motorway gets slip roads there, besides the viaduct.
    pub interchange: bool,
    /// The kind of bridges such a road gets over gaps and water.
    pub new_bridge: String,
    /// The selected node and road.
    pub selected: Option<u64>,
    pub selected_edge: Option<u64>,
    /// More parts of roads selected along with `selected_edge`.
    with: BTreeSet<u64>,
    /// More nodes marked along with the selected one.
    more: BTreeSet<u64>,
    /// The selected road is meant from junction to junction, not only its one part.
    whole: bool,
    /// The marked nodes being raised: where the mouse began, metres per point of the screen and
    /// the network before.
    lift: Option<(f32, f32, RoadNet)>,
    /// The node being dragged and the network before the drag.
    drag: Option<(u64, RoadNet)>,
    /// The network before a change in the panel that lasts several frames.
    edit_before: Option<RoadNet>,
    /// The same for the place of a line where a road enters.
    mark_before: Option<RoadNet>,
    /// The same for the terrain under a road.
    grade_before: Option<RoadNet>,
    /// The network and the step of the history the terrain was last shaped for.
    bedded: Option<(u64, RoadNet)>,
    /// The network the pieces were made for, and the one the layout was made for.
    made_for: Option<RoadNet>,
    laid_for: Option<RoadNet>,
    /// The ground its bridges and tunnels were made on.
    made_on: structure::Ground,
    /// When the ground was last looked at for changes, and the history revision at that time.
    looked: Option<std::time::Instant>,
    looked_rev: Option<u64>,
    /// Short debounce timer before starting a background rebuild after a network edit.
    debounce: Option<(RoadNet, std::time::Instant)>,
    /// The models being made in the background.
    job: Option<Job>,
    /// The road textures read for junctions, kept for the next changes.
    textures: Option<Arc<road_net::junction::Textures>>,
    pub layout: road_net::Layout,
    pub pieces: Vec<NetPiece>,
    /// The paved ground of the network as triangles on the map, to keep clutter off it.
    pub ground: Vec<[[f32; 2]; 3]>,
    /// The terrain holes of its tunnels.
    holes: dz_core::holes::Holes,
    /// The same under the ends of bridges and tunnels, where no grass grows either.
    pub under: Vec<[[f32; 2]; 3]>,
    /// Spatial grid (64 m cells) indexing `ground` (0..ground.len()) and `under` (ground.len()..)
    /// so clutter blocking only inspects triangles near the camera.
    ground_grid: HashMap<(i32, i32), Vec<usize>>,
    /// The middle of every road on a bridge or in a tunnel, with its height.
    pub decks: DeckLines,
    /// The network's roads from junction to junction, for what follows or lists them.
    pub roads: Vec<dz_core::world::RoadLine>,
    /// The part of the other carriageway beside each part of a motorway.
    beside: HashMap<u64, u64>,
    /// The parts of each of them.
    parts: Vec<Vec<u64>>,
    /// How the terrain under each of them is shaped, if it is.
    grades: Vec<Option<RoadGrade>>,
    styles: HashMap<String, RoadStyle>,
    /// Renderer ids of the models made so far, by their contents.
    keys: HashMap<u64, u32>,
    /// Goes up whenever the pieces change, so the views list them again.
    pub rev: u64,
    /// The signs beside the roads where they stand, by the index of their model in
    /// `sign_models`, and what is known of those models.
    pub signs: Vec<(u32, road_net::signs::PlacedSign)>,
    /// Renderer ids of the pieces lying over the roads (their markings), drawn after them.
    pub over_roads: std::collections::HashSet<u32>,
    pub sign_models: Vec<String>,
    pub sign_infos: Vec<dz_core::model_info::ModelInfo>,
    /// Set by the Rebuild button (or when a custom road style changes) to regenerate models fresh.
    pub force_rebuild: bool,
}

impl NetTool {
    /// Clears all per-project generated road state when opening or closing a world so cached
    /// pieces from another project never leak into the new one.
    pub fn reset_for_world(&mut self) {
        self.job = None;
        self.selected = None;
        self.selected_edge = None;
        self.with.clear();
        self.more.clear();
        self.whole = false;
        self.lift = None;
        self.drag = None;
        self.edit_before = None;
        self.mark_before = None;
        self.grade_before = None;
        self.bedded = None;
        self.made_for = None;
        self.laid_for = None;
        self.made_on = structure::Ground::default();
        self.looked = None;
        self.looked_rev = None;
        self.debounce = None;
        self.layout = Default::default();
        self.pieces.clear();
        self.over_roads.clear();
        self.ground.clear();
        self.holes.clear();
        self.under.clear();
        self.ground_grid.clear();
        self.decks = Default::default();
        self.roads.clear();
        self.parts.clear();
        self.grades.clear();
        self.styles.clear();
        self.keys.clear();
        self.signs.clear();
        self.sign_models.clear();
        self.sign_infos.clear();
        self.force_rebuild = false;
        self.rev += 1;
    }

    /// True while the user is actively dragging a node, lifting a node, or scrubbing a panel slider.
    fn editing_live(&self) -> bool {
        self.drag.is_some()
            || self.lift.is_some()
            || self.edit_before.is_some()
            || self.mark_before.is_some()
            || self.grade_before.is_some()
    }

    /// The styles cached for the views are stale (e.g. a custom road was edited).
    pub fn invalidate_styles(&mut self) {
        self.styles.clear();
        self.laid_for = None;
        self.made_for = None;
        self.bedded = None;
    }

    /// The terrain under the roads has to be shaped again.
    pub fn forget_beds(&mut self) {
        self.bedded = None;
    }

    const GROUND_CELL: f32 = 64.0;

    fn rebuild_ground_grid(&mut self) {
        self.ground_grid.clear();
        let inv = 1.0 / Self::GROUND_CELL;
        for (idx, tri) in self.ground.iter().chain(&self.under).enumerate() {
            let lo_x = tri[0][0].min(tri[1][0]).min(tri[2][0]);
            let hi_x = tri[0][0].max(tri[1][0]).max(tri[2][0]);
            let lo_z = tri[0][1].min(tri[1][1]).min(tri[2][1]);
            let hi_z = tri[0][1].max(tri[1][1]).max(tri[2][1]);
            let (cx0, cx1) = ((lo_x * inv).floor() as i32, (hi_x * inv).floor() as i32);
            let (cz0, cz1) = ((lo_z * inv).floor() as i32, (hi_z * inv).floor() as i32);
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    self.ground_grid.entry((cx, cz)).or_default().push(idx);
                }
            }
        }
    }

    /// Visits every road/under-bridge ground triangle whose grid cell overlaps `[min_x..max_x, min_z..max_z]`.
    /// A triangle spanning a cell boundary may be visited more than once (idempotent for rasterization).
    pub fn for_each_ground_tri_in(&self, min_x: f32, min_z: f32, max_x: f32, max_z: f32, mut f: impl FnMut(&[[f32; 2]; 3])) {
        if self.ground_grid.is_empty() {
            return;
        }
        let inv = 1.0 / Self::GROUND_CELL;
        let (cx0, cx1) = ((min_x * inv).floor() as i32, (max_x * inv).floor() as i32);
        let (cz0, cz1) = ((min_z * inv).floor() as i32, (max_z * inv).floor() as i32);
        let g_len = self.ground.len();
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                if let Some(list) = self.ground_grid.get(&(cx, cz)) {
                    for &idx in list {
                        let tri = if idx < g_len { &self.ground[idx] } else { &self.under[idx - g_len] };
                        f(tri);
                    }
                }
            }
        }
    }

    /// Every marked node.
    pub fn marked(&self) -> Vec<u64> {
        self.selected.into_iter().chain(self.more.iter().copied().filter(|n| Some(*n) != self.selected)).collect()
    }

    /// Every selected part of a road.
    pub(crate) fn parts_marked(&self) -> Vec<u64> {
        let Some(e) = self.selected_edge else { return Vec::new() };
        let mut parts = self.parts.iter().find(|p| self.whole && p.contains(&e)).cloned().unwrap_or_else(|| vec![e]);
        parts.extend(self.with.iter().filter(|w| **w != e));
        parts
    }

    /// The parts of the whole road `id`.
    pub fn parts_of(&self, id: u64) -> Option<Vec<u64>> {
        self.parts.get(self.roads.iter().position(|r| r.id == id)?).cloned()
    }

    /// Adds a part of a road to the selected ones, or takes it from them. With `whole` the road
    /// it is part of is added, from junction to junction.
    fn toggle_part(&mut self, edge: u64, whole: bool) {
        let mut parts: BTreeSet<u64> = self.parts_marked().into_iter().collect();
        let was = self.selected_edge;
        if whole {
            parts.insert(edge);
            parts.extend(self.parts.iter().filter(|p| p.contains(&edge)).flatten());
        } else if !parts.remove(&edge) {
            parts.insert(edge);
        }
        self.mark(None);
        self.selected_edge = Some(edge).filter(|e| parts.contains(e)).or(was.filter(|e| parts.contains(e))).or_else(|| parts.first().copied());
        self.with = parts;
    }

    /// Marks one node, or none.
    pub fn mark(&mut self, node: Option<u64>) {
        self.selected = node;
        self.more.clear();
        self.with.clear();
        self.whole = false;
    }

    /// Adds a node to the marked ones, or takes it from them.
    fn toggle(&mut self, node: u64) {
        let mut all: BTreeSet<u64> = self.marked().into_iter().collect();
        if all.remove(&node) {
            self.selected = self.selected.filter(|n| *n != node).or_else(|| all.first().copied());
        } else {
            all.insert(node);
            self.selected = Some(node);
        }
        self.more = all;
        self.whole = false;
    }

    /// Selects the whole road `edge` is part of, with its points between the junctions.
    pub fn select_whole(&mut self, net: &RoadNet, edge: u64) {
        self.mark(None);
        self.selected_edge = Some(edge);
        self.whole = true;
        let parts = self.parts_marked();
        let ends = net.edges.iter().filter(|e| parts.contains(&e.id)).flat_map(|e| [e.a, e.b]);
        self.more = ends.filter(|n| net.degree(*n) < 3).collect();
        self.selected = self.more.first().copied();
    }

    /// The whole road that `edge` is part of.
    pub fn road_of(&self, edge: u64) -> Option<&dz_core::world::RoadLine> {
        self.parts.iter().position(|p| p.contains(&edge)).and_then(|k| self.roads.get(k))
    }
}

/// Model ids of the signs beside generated roads in the renderer.
pub const SIGN_BASE: u32 = 0x7A00_0000;

/// The road selected for what follows one: a route, or a whole generated road while those are edited.
pub fn selected_road(app: &App) -> Option<u64> {
    let made = || app.net.selected_edge.and_then(|e| app.net.road_of(e)).map(|r| r.id);
    let route = || app.doc.as_ref()?.world.routes.get(app.line.selected_route?).map(|r| r.id);
    if app.net.system == RoadSystem::Generated { made().or_else(route) } else { route().or_else(made) }
}

/// The whole generated road under the mouse.
pub fn road_at(app: &App, v: &View, mouse: Pos2, hit: [f32; 3]) -> Option<u64> {
    let (edge, _) = edge_at(&app.net, &app.doc.as_ref()?.world, v, mouse, [hit[0], hit[2]])?;
    app.net.road_of(edge).map(|r| r.id)
}

/// Whether generated roads can be drawn and changed: with the experimental features, and on every
/// map that has some, as the road network of the planner makes them.
pub fn offered(app: &App) -> bool {
    app.settings.experimental || app.doc.as_ref().is_some_and(|d| !d.world.road_net.edges.is_empty())
}

/// The whole generated road under a click of the Select tool.
pub fn pick(app: &App, v: &View, mouse: Pos2) -> Option<u64> {
    if !offered(app) {
        return None;
    }
    let (o, d) = v.ray(mouse);
    road_at(app, v, mouse, crate::viewport::pick_terrain(&app.doc.as_ref()?.world.height, o, d, v.ortho)?)
}

/// How far the models of the generated roads being made in the background got (0 to 1), and
/// what is made now; none when nothing is made.
pub fn building(app: &App) -> Option<(f32, String)> {
    app.net.job.as_ref().map(|j| (j.progress.progress(), t(&j.progress.current_stage())))
}

/// The generated roads tool is in use.
pub fn active(app: &App) -> bool {
    app.mode == crate::app::Mode::Lines && app.net.system == RoadSystem::Generated && offered(app)
}

fn family(app: &App) -> String {
    if app.line.motorway {
        return app.line.motorway_family.clone();
    }
    if !app.net.family.is_empty() {
        return app.net.family.clone();
    }
    let known = &app.road_families;
    ["asf2", "asf1", "asf3"].iter().map(|s| s.to_string()).find(|f| known.is_empty() || known.contains(f)).or_else(|| known.first().cloned()).unwrap_or_else(|| "asf2".into())
}

/// A model made in the background, ready for the views.
struct Made {
    hash: u64,
    origin: [f32; 2],
    height: Option<f32>,
    radius: f32,
    lies: crate::models::Lies,
    over_roads: bool,
    mesh: Arc<dayz_road_tool::mesh3d::ModelMesh>,
    textures: Vec<(String, Arc<road_net::junction::Image>)>,
    materials: Vec<(String, String)>,
}

/// What is made for a network.
struct Built {
    models: Vec<Made>,
    /// The terrain holes its tunnels need.
    holes: dz_core::holes::Holes,
    /// The ground close under bridges and tunnels.
    under: Vec<[[f32; 2]; 3]>,
    decks: Vec<(u64, Vec<[f32; 3]>)>,
    /// Preview cache saved into the project so reopening shows the roads without rebuilding.
    cache: Option<Arc<road_net::cache::RoadCache>>,
}

/// Models being made in the background for a network.
struct Job {
    net: RoadNet,
    ground: structure::Ground,
    done: std::sync::mpsc::Receiver<Built>,
    progress: dz_core::Job,
}

/// The models of network `net`, as the views draw them, together with a preview cache to save
/// in the project.
/// How far it got goes to `job`: making the models takes the first part, readying them for the
/// views the rest.
fn make(net: &RoadNet, styles: &HashMap<String, RoadStyle>, textures: &road_net::junction::Textures, ground: &structure::Ground, map_id: &str, job: &dz_core::Job) -> (Vec<Made>, road_net::cache::RoadCache) {
    use rayon::prelude::*;
    use crate::models::Lies;
    const MAKING: f32 = 0.75;
    let pieces = road_net::pieces_told(net, styles, Some(textures), ground, map_id, &|at, stage| {
        job.set_progress(at * MAKING);
        job.stage(stage);
    });
    job.stage("Readying the models");
    let cache = road_net::cache::RoadCache::from_pieces(&pieces, textures.used(), false);
    let joints = road_net::joints(net, styles, ground, &pieces);
    let mut items: Vec<(road_net::Piece, Lies, Option<&[u8]>)> = pieces
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let lies = match p.height {
                None => Lies::OnGround,
                Some(_) if p.over_roads => Lies::OnDeck,
                Some(_) => Lies::Solid,
            };
            let bytes = cache.pieces.get(i).map(|cp| cp.model_bytes.as_slice());
            (p, lies, bytes)
        })
        .collect();
    items.extend(joints.into_iter().map(|p| (p, Lies::OnDeck, None)));
    let (all, done) = (items.len().max(1) as f32, std::sync::atomic::AtomicUsize::new(0));
    let models = items
        .into_par_iter()
        .filter_map(|(p, lies, cached_bytes)| {
            let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            job.set_progress(MAKING + (1.0 - MAKING) * n as f32 / all);
            let mesh = dayz_road_tool::mesh3d::from_mlod(&p.model).ok()?;
            let hash = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                match cached_bytes {
                    Some(b) => b.hash(&mut h),
                    None => p.model.write().hash(&mut h),
                }
                h.finish()
            };
            let radius = mesh.surfaces.iter().flat_map(|s| &s.positions).map(|q| q[0].hypot(q[2])).fold(0.0, f32::max);
            Some(Made { hash, origin: p.origin, height: p.height, radius, lies, over_roads: p.over_roads, mesh: Arc::new(mesh), textures: p.textures, materials: p.materials })
        })
        .collect();
    (models, cache)
}

/// Converts a saved [`road_net::cache::RoadCache`] directly into viewport meshes without running
/// the road generator, so opening a project shows its roads immediately.
fn make_from_cache(cache: &road_net::cache::RoadCache) -> Vec<Made> {
    use rayon::prelude::*;
    use crate::models::Lies;
    cache
        .pieces
        .par_iter()
        .filter_map(|cp| {
            let lies = match cp.height {
                None => Lies::OnGround,
                Some(_) if cp.over_roads => Lies::OnDeck,
                Some(_) => Lies::Solid,
            };
            let mesh = dayz_road_tool::mesh3d::parse(&cp.model_bytes).ok()?;
            let hash = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                cp.model_bytes.hash(&mut h);
                h.finish()
            };
            let radius = mesh.surfaces.iter().flat_map(|s| &s.positions).map(|q| q[0].hypot(q[2])).fold(0.0, f32::max);
            let textures = cache.piece_textures(cp);
            let materials = cache.piece_materials(cp);
            Some(Made { hash, origin: cp.origin, height: cp.height, radius, lies, over_roads: cp.over_roads, mesh: Arc::new(mesh), textures, materials })
        })
        .collect()
}

/// Finds where the signs stand.
fn place_signs(tool: &mut NetTool, net: &RoadNet, ground: &structure::Ground, land: &dz_core::terrain::Heightmap, db: &dz_core::model_info::ModelDb) {
    tool.signs.clear();
    for s in road_net::signs::placed_with_styles(net, &tool.layout, &tool.styles, ground, Some(land)) {
        let k = match tool.sign_models.iter().position(|m| m.eq_ignore_ascii_case(&s.model)) {
            Some(k) => k,
            None => {
                tool.sign_models.push(s.model.clone());
                tool.sign_infos.push(db.get(&s.model));
                tool.sign_models.len() - 1
            }
        };
        tool.signs.push((k as u32, s));
    }
}

/// Makes the layout again when the network changed, and its models in the background: their
/// textures take a while, and the editor goes on meanwhile, showing the models made before.
pub fn refresh(app: &mut App) {
    let Some(doc) = &mut app.doc else {
        if app.net.job.is_some() || !app.net.pieces.is_empty() || app.net.laid_for.is_some() || app.net.made_for.is_some() {
            app.net.reset_for_world();
        }
        return;
    };
    // What was changed on one carriageway of a motorway comes to the other.
    if let Some(before) = app.net.laid_for.as_ref().filter(|b| **b != doc.world.road_net) {
        doc.world.road_net.follow_motorways(before);
    }
    // The terrain under the roads follows them and the ground. While a point or slider is dragged it waits.
    let now = doc.history.revision;
    if !app.net.editing_live() && app.net.bedded.as_ref().is_none_or(|(r, n)| *r != now || *n != doc.world.road_net) {
        let has_beds = !doc.world.road_beds.is_empty() || doc.world.road_net.edges.iter().any(|e| e.grade.is_some());
        app.net.bedded = Some((now, doc.world.road_net.clone()));
        if has_beds {
            if let Some(r) = doc.world.lay_road_beds() {
                app.height_changed(r);
            }
        }
    }
    let Some(doc) = &mut app.doc else { return };
    let net = &doc.world.road_net;
    let tool = &mut app.net;
    let root = app.db.root();

    // The layout, the ground and the signs at once: they are quick, and editing needs them.
    if tool.laid_for.as_ref() != Some(net) {
        for e in &net.edges {
            if !tool.styles.contains_key(&e.family) {
                tool.styles.insert(e.family.clone(), RoadStyle::of_world(Some(root), &doc.world.custom_roads, &doc.world.road_added, &e.family));
            }
        }
        tool.layout = road_net::layout(net, &tool.styles);
        tool.ground = ground_triangles(net, &tool.layout);
        tool.rebuild_ground_grid();
        let whole = net.whole_roads();
        tool.parts = whole.iter().map(|r| r.edges.clone()).collect();
        tool.beside = net.motorway_pairs();
        let grades: HashMap<u64, RoadGrade> = net.edges.iter().filter_map(|e| Some((e.id, e.grade?))).collect();
        tool.grades = tool.parts.iter().map(|p| p.iter().find_map(|e| grades.get(e).copied())).collect();
        tool.roads = whole.into_iter().map(Into::into).collect();
        place_signs(tool, net, &structure::Ground::around(net, &tool.layout, &doc.world.height), &doc.world.height, &app.db);
        tool.laid_for = Some(net.clone());
        tool.rev += 1;
    }

    // Models made: shown, whether or not the network changed again meanwhile.
    if let Some(job) = &tool.job {
        use std::sync::mpsc::TryRecvError;
        // A script waits for them (unless it measures frame times, which the user sees without waiting).
        let got = if app.autoscript.is_some() && app.perf.is_none() { job.done.recv().map_err(|_| TryRecvError::Disconnected) } else { job.done.try_recv() };
        let gone = matches!(got, Err(TryRecvError::Disconnected));
        if let Ok(Built { models: made, holes, under, decks, cache }) = got {
            let job = tool.job.take().unwrap();
            let old_keys: std::collections::HashSet<u32> = tool.pieces.iter().map(|p| p.key).collect();
            tool.pieces.clear();
            tool.over_roads.clear();
            let mut new_keys: std::collections::HashSet<u32> = std::collections::HashSet::with_capacity(made.len());
            for m in made {
                let next = GEN_BASE + tool.keys.len() as u32;
                let key = *tool.keys.entry(m.hash).or_insert(next);
                new_keys.insert(key);
                if m.over_roads {
                    tool.over_roads.insert(key);
                }
                tool.pieces.push(NetPiece { key, origin: m.origin, height: m.height, lies: m.lies, radius: m.radius, mesh: m.mesh, textures: m.textures, materials: m.materials });
            }
            let stale: Vec<(u32, u8)> = old_keys.into_iter().filter(|k| !new_keys.contains(k)).map(|k| (k, 0)).collect();
            if !stale.is_empty() {
                for &k in &stale {
                    app.loader.forget(k);
                }
                app.renderer.lock().unwrap().drop_models(stale);
            }
            tool.made_for = Some(job.net);
            tool.made_on = job.ground;
            tool.under = under;
            tool.rebuild_ground_grid();
            tool.decks = DeckLines::of(decks);
            tool.holes = holes;
            tool.rev += 1;
            if let Some(cache) = cache {
                doc.world.road_cache = Some(cache);
                doc.dirty.road_cache = true;
            }
        } else if gone {
            tool.job = None;
            tool.made_for = Some(net.clone());
        }
    }
    // On project open, show the cached models already saved in the project without rebuilding.
    if tool.job.is_none() && tool.made_for.is_none() && !tool.force_rebuild {
        if doc.world.road_net.is_empty() {
            if !tool.pieces.is_empty() || !tool.holes.is_empty() || !tool.signs.is_empty() {
                tool.pieces.clear();
                tool.over_roads.clear();
                tool.holes.clear();
                tool.under.clear();
                tool.rebuild_ground_grid();
                tool.decks = Default::default();
                tool.signs.clear();
                tool.rev += 1;
            }
            tool.made_for = Some(doc.world.road_net.clone());
            tool.made_on = structure::Ground::default();
        } else if let Some(cache) = doc.world.road_cache.clone() {
            let ground = structure::Ground::of(&doc.world, &tool.layout);
            let made = make_from_cache(&cache);
            tool.pieces.clear();
            tool.over_roads.clear();
            for m in made {
                let next = GEN_BASE + tool.keys.len() as u32;
                let key = *tool.keys.entry(m.hash).or_insert(next);
                if m.over_roads {
                    tool.over_roads.insert(key);
                }
                tool.pieces.push(NetPiece { key, origin: m.origin, height: m.height, lies: m.lies, radius: m.radius, mesh: m.mesh, textures: m.textures, materials: m.materials });
            }
            tool.holes = road_net::tunnel::holes(&doc.world.road_net, &tool.layout, &ground);
            tool.under.clear();
            for (road, stations) in road_net::built_on_ground(&doc.world.road_net, &tool.layout, &ground) {
                band(&road.outline_at(&stations), &mut tool.under);
            }
            tool.rebuild_ground_grid();
            tool.decks = DeckLines::of(structure::Decks::of(&doc.world.road_net, &tool.layout, &ground).lines());
            tool.made_for = Some(doc.world.road_net.clone());
            tool.made_on = ground;
            tool.rev += 1;
        }
    }
    // Those that go with the models shown, also when a project is opened again and nothing has to
    // be made for it.
    if doc.world.tunnel_holes != tool.holes {
        doc.world.tunnel_holes = tool.holes.clone();
        doc.world.holes_rev += 1;
    }
    // Bridges, tunnels and 3D railway tracks follow the ground they stand in.
    // While dragging a point or scrubbing a slider, wait until the edit settles before rebuilding.
    let net = &doc.world.road_net;
    let changed = tool.force_rebuild || tool.made_for.as_ref() != Some(net);
    let built = net.edges.iter().any(|e| e.bridge.is_some() || e.tunnel.is_some() || road_net::rail::is_rail(&e.family));
    let ground_dirty = tool.looked_rev != Some(now);
    let due = built && ground_dirty && tool.looked.is_none_or(|t| t.elapsed().as_millis() > 250) || app.autoscript.is_some() && app.perf.is_none();
    if tool.job.is_some() || tool.editing_live() || !changed && !due {
        if tool.editing_live() {
            tool.debounce = None;
        }
        return;
    }
    // Debounce rapid consecutive edits (e.g. clicking +/- or changing road width in the catalog).
    if changed && !tool.force_rebuild && tool.made_for.is_some() && app.autoscript.is_none() {
        let delay = std::time::Duration::from_millis(150);
        let ready = match &tool.debounce {
            Some((prev, since)) if prev == net => since.elapsed() >= delay,
            _ => {
                tool.debounce = Some((net.clone(), std::time::Instant::now()));
                false
            }
        };
        if !ready {
            app.ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
    }
    tool.debounce = None;
    tool.looked = Some(std::time::Instant::now());
    tool.looked_rev = Some(now);
    let ground = structure::Ground::of(&doc.world, &tool.layout);
    if changed || tool.made_on != ground {
        tool.force_rebuild = false;
        place_signs(tool, net, &ground, &doc.world.height, &app.db);
        let textures = tool.textures.get_or_insert_with(|| Arc::new(road_net::junction::Textures::new(root))).clone();
        textures.set_pictures(&doc.world.pictures);
        let (tx, rx) = std::sync::mpsc::channel();
        let (net, styles, map_id, ctx) = (net.clone(), tool.styles.clone(), doc.world.meta.map_id.clone(), app.ctx.clone());
        let progress = dz_core::Job::default();
        tool.job = Some(Job { net: net.clone(), ground: ground.clone(), done: rx, progress: progress.clone() });
        std::thread::Builder::new()
            .name("generated roads".into())
            .spawn(move || {
                let (made, cache) = make(&net, &styles, &textures, &ground, &map_id, &progress);
                let lay = road_net::layout(&net, &styles);
                let holes = road_net::tunnel::holes(&net, &lay, &ground);
                let mut under = Vec::new();
                for (road, stations) in road_net::built_on_ground(&net, &lay, &ground) {
                    band(&road.outline_at(&stations), &mut under);
                }
                let decks = structure::Decks::of(&net, &lay, &ground).lines();
                let cache = (!net.is_empty()).then(|| Arc::new(cache));
                let _ = tx.send(Built { models: made, holes, under, decks, cache });
                ctx.request_repaint();
            })
            .ok();
        if app.autoscript.is_some() && app.perf.is_none() {
            refresh(app);
        }
    }
}

/// The triangles of an outline that runs up the left side and back down the right.
fn band(o: &[[f32; 2]], out: &mut Vec<[[f32; 2]; 3]>) {
    let n = o.len() / 2;
    for i in 0..n.saturating_sub(1) {
        let (l0, l1, r0, r1) = (o[i], o[i + 1], o[2 * n - 1 - i], o[2 * n - 2 - i]);
        out.push([l0, r0, r1]);
        out.push([l0, r1, l1]);
    }
}

/// The roads and junctions of a layout lying on the ground, as triangles on the map.
fn ground_triangles(net: &RoadNet, lay: &road_net::Layout) -> Vec<[[f32; 2]; 3]> {
    let mut out = Vec::new();
    for e in &lay.edges {
        // Grass grows under bridges and over tunnels.
        if net.edge(e.edge).is_some_and(|e| e.bridge.is_some() || e.tunnel.is_some()) {
            continue;
        }
        band(&e.outline(), &mut out);
    }
    for j in &lay.junctions {
        for k in 0..j.outline.len() {
            out.push([j.center, j.outline[k], j.outline[(k + 1) % j.outline.len()]]);
        }
    }
    out
}

/// The lines of the bridges and tunnels with their heights, found by road and by place: every
/// point of the network asks for them in every frame.
#[derive(Default)]
pub struct DeckLines {
    of_edge: HashMap<u64, Vec<[f32; 3]>>,
    /// The points in squares of [`Self::CELL`] metres.
    near: HashMap<(i32, i32), Vec<[f32; 3]>>,
}

impl DeckLines {
    /// As far as a point counts as lying on a deck of any road; also the size of a square.
    const CELL: f32 = 1.0;

    fn cell(x: f32, z: f32) -> (i32, i32) {
        ((x / Self::CELL).floor() as i32, (z / Self::CELL).floor() as i32)
    }

    fn of(lines: Vec<(u64, Vec<[f32; 3]>)>) -> Self {
        let mut out = Self::default();
        for (edge, line) in lines {
            for q in &line {
                out.near.entry(Self::cell(q[0], q[2])).or_default().push(*q);
            }
            out.of_edge.entry(edge).or_default().extend(line);
        }
        out
    }

    /// Whether a road has a bridge or a tunnel.
    fn has(&self, edge: u64) -> bool {
        self.of_edge.contains_key(&edge)
    }

    /// The height at `p` of the deck of road `edge`, or of any road without one.
    fn height(&self, edge: Option<u64>, p: [f32; 2]) -> Option<f32> {
        let far = |q: &[f32; 3]| (q[0] - p[0]).hypot(q[2] - p[1]);
        let nearest = |a: &&[f32; 3], b: &&[f32; 3]| far(a).total_cmp(&far(b));
        let (found, reach) = match edge {
            Some(e) => (self.of_edge.get(&e)?.iter().min_by(nearest), 30.0),
            None => {
                let (x, z) = Self::cell(p[0], p[1]);
                let cells = (x - 1..=x + 1).flat_map(|x| (z - 1..=z + 1).map(move |z| (x, z)));
                (cells.filter_map(|c| self.near.get(&c)).flatten().min_by(nearest), Self::CELL)
            }
        };
        found.filter(|q| far(q) < reach).map(|q| q[1])
    }
}

/// Height of road `edge` at `p` (of any road there without one): of its bridge or tunnel, or else
/// of the ground.
fn level(tool: &NetTool, world: &dz_core::world::World, edge: Option<u64>, p: [f32; 2]) -> f32 {
    tool.decks.height(edge, p).unwrap_or_else(|| world.height.sample(p[0], p[1]))
}

/// The node under the mouse, within a few points of it.
fn node_at(tool: &NetTool, world: &dz_core::world::World, v: &View, mouse: Pos2) -> Option<u64> {
    world.road_net.nodes
        .iter()
        .filter_map(|n| {
            let s = screen(tool, world, v, None, n.pos)?;
            let d = s.distance(mouse);
            (d < 10.0).then_some((n.id, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|x| x.0)
}

/// The road under the mouse and the point of its centre line nearest the ground point `at`.
fn edge_at(tool: &NetTool, world: &dz_core::world::World, v: &View, mouse: Pos2, at: [f32; 2]) -> Option<(u64, [f32; 2])> {
    let mut best: Option<(u64, [f32; 2], f32)> = None;
    for e in &tool.layout.edges {
        let line = e.centre();
        let screen: Vec<Option<Pos2>> = line.iter().map(|p| screen(tool, world, v, Some(e.edge), *p)).collect();
        for k in 1..line.len() {
            let (Some(a), Some(b)) = (screen[k - 1], screen[k]) else { continue };
            let ab = b - a;
            let t = ((mouse - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            let d = mouse.distance(a + ab * t);
            if d < 8.0 && best.is_none_or(|x| d < x.2) {
                // The point on the line nearest the ground under the mouse.
                best = Some((e.edge, nearest(line[k - 1], line[k], at).1, d));
            }
        }
    }
    // Anywhere on the surface of a road near the camera, not only at its middle.
    best.map(|b| (b.0, b.1)).or_else(|| {
        let on = |e: &road_net::EdgeShape| {
            let line = e.centre();
            let (_, p) = line.windows(2).map(|w| nearest(w[0], w[1], at)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(d, _)| *d < e.half as f32)?;
            Some((e.edge, p))
        };
        tool.layout.edges.iter().filter(|e| !tool.decks.has(e.edge)).find_map(on)
    })
}

/// How far `p` is from the line from `a` to `b`, and the nearest point of it.
fn nearest(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> (f32, [f32; 2]) {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let s = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
    let q = [a[0] + ab[0] * s, a[1] + ab[1] * s];
    ((p[0] - q[0]).hypot(p[1] - q[1]), q)
}

/// A point being drawn, put on the node or the road under the mouse when there is one, so
/// the new road joins it.
pub fn snap(app: &App, v: &View, mouse: Pos2, p: [f32; 2]) -> [f32; 2] {
    let Some(doc) = &app.doc else { return p };
    let world = &doc.world;
    if let Some(n) = node_at(&app.net, world, v, mouse).and_then(|id| world.road_net.node(id)) {
        return n.pos;
    }
    edge_at(&app.net, world, v, mouse, p).map_or(p, |(_, q)| q)
}

/// Lays the road drawn with the points of `app.line.points`: a point on a node or a road joins
/// it, as Enter finishes a classic road. Drawn by points, its line is worked out in the
/// background first: across the terrain, or along the points with bridges.
pub fn finish(app: &mut App) {
    if app.line.points.len() < 2 || app.task.is_some() {
        return;
    }
    let points = std::mem::take(&mut app.line.points);
    let motorway = app.line.motorway;
    if !app.net.by_points {
        lay(app, road_net::route::Path::along(points));
        return;
    }
    let req = app.route_request(family(app), points, app.line.route, if motorway { app.line.motorway_routing.clone() } else { app.line.routing.clone() });
    let Some(doc) = &app.doc else { return };
    let water = req.water.clone();
    let lite = doc.world.lite();
    app.spawn(t("Building road"), move |job| {
        let found = road_net::route::find(&lite, &req, &water, job);
        Ok(Box::new(move |app: &mut App| match found {
            Ok(path) => lay(app, path),
            Err(e) => {
                // The points stay, to be moved or given other settings.
                if app.line.points.is_empty() {
                    app.line.points = req.points;
                }
                app.error(format!("{e:#}"));
            }
        }) as crate::app::Finish)
    });
}

/// The settings of the terrain under new roads, whether or not it is shaped.
fn shaped_as_new(app: &App) -> RoadGrade {
    RoadGrade { width: app.line.grade_width, falloff: app.line.grade_falloff, grading: app.line.grading, off: false }
}

/// How the terrain under new roads is shaped, if it is.
fn new_grade(app: &App) -> Option<RoadGrade> {
    let l = &app.line;
    let routing = if l.motorway { &l.motorway_routing } else { &l.routing };
    let mut g = shaped_as_new(app);
    // A road searched with cuttings and embankments needs them to keep to its grade.
    let earthworks = app.net.by_points && l.route && routing.max_cut + routing.max_fill > 0.0;
    if earthworks && (g.grading.max_grade <= 0.0 || g.grading.max_grade > routing.max_grade as f32) {
        g.grading.max_grade = routing.max_grade as f32;
    }
    (l.grade || earthworks).then_some(g)
}

fn lay(app: &mut App, path: road_net::route::Path) {
    let (fam, grade) = (family(app), new_grade(app));
    let road = road_net::route::NewRoad { family: &fam, bridge: road_net::bridge::Bridge::new(&app.net.new_bridge), tunnel: Default::default(), grade, motorway: None, rail: None };
    let make = app.line.motorway.then(|| app.line.motorway_make.clone());
    let Some(doc) = &mut app.doc else { return };
    let before = doc.world.road_net.clone();
    let made = match &make {
        Some(m) => doc.world.road_net.lay_motorway(&app.net.styles, path, &road, m),
        None => doc.world.lay_over(&app.net.styles, path, &road, app.net.interchange.then_some("asf3")),
    };
    if before != doc.world.road_net {
        doc.history.push(if make.is_some() { t("New motorway") } else { t("New road") }, Change::RoadNet(before));
    }
    app.net.selected_edge = made;
    app.net.mark(None);
}

/// Where the + of the selected road is: the middle of its line.
fn plus_of(tool: &NetTool, edge: u64) -> Option<[f32; 2]> {
    let line = tool.layout.edges.iter().find(|e| e.edge == edge)?.centre();
    line.get(line.len() / 2).copied()
}

/// Where a point of the network (of road `edge`) is on the screen.
fn screen(tool: &NetTool, world: &dz_core::world::World, v: &View, edge: Option<u64>, p: [f32; 2]) -> Option<Pos2> {
    v.project([p[0], level(tool, world, edge, p) + 0.2, p[1]])
}

/// Where the marked nodes are taken to raise them, above the selected one: the foot and the top of
/// the handle on the screen, and the metres a point of the screen is there.
fn lift_handle(tool: &NetTool, world: &dz_core::world::World, v: &View) -> Option<(Pos2, Pos2, f32)> {
    let p = tool.selected.and_then(|n| world.road_net.node(n)).filter(|_| !v.ortho)?.pos;
    let y = level(tool, world, None, p) + 0.2;
    let (foot, up) = (v.project([p[0], y, p[1]])?, v.project([p[0], y + 1.0, p[1]])?);
    // Seen from straight above there is no up to drag it.
    let long = foot.y - up.y;
    (long > 0.5).then(|| (foot, foot - vec2(0.0, 46.0), 1.0 / long))
}

/// Editing generated roads, as classic routes are edited: click a road to select it, drag its
/// points, the + adds a point, Ctrl+click beyond an end goes on from it, Delete or Backspace
/// removes the marked point (or the road when no point is marked), Esc lets go.
pub fn edit_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<[f32; 3]>, mouse: Pos2) {
    let grade = shaped_as_new(app);
    let Some(doc) = &mut app.doc else { return };
    let typing = ctx.wants_keyboard_input();
    let (down, shift, esc, del, back, press, ctrl) = ctx.input(|i| (i.pointer.primary_down(), i.modifiers.shift, i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Delete), i.key_pressed(egui::Key::Backspace), i.pointer.press_origin(), i.modifiers.command));
    let snap_held = app.settings.keys.held(crate::keys::Hold::AngleSnap, app.modifiers_now);
    let step = app.settings.angle_step;
    let tool = &mut app.net;
    tool.with.retain(|e| doc.world.road_net.edge(*e).is_some());
    if tool.selected_edge.is_some_and(|e| doc.world.road_net.edge(e).is_none()) {
        tool.selected_edge = tool.with.first().copied();
    }
    tool.more.retain(|n| doc.world.road_net.node(*n).is_some());
    if tool.selected.is_some_and(|n| doc.world.road_net.node(n).is_none()) {
        tool.selected = tool.more.first().copied();
    }
    if let Some((from, per_point, before)) = tool.lift.take() {
        let by = (from - mouse.y) * per_point;
        doc.world.road_net = before.clone();
        doc.world.road_net.raise_nodes(&tool.marked(), by, grade);
        doc.world.road_net.follow_motorways(&before);
        if down {
            tool.lift = Some((from, per_point, before));
            ctx.request_repaint();
        } else if before != doc.world.road_net {
            doc.history.push(t("Raise the road"), Change::RoadNet(before));
        }
        return;
    }
    // A box (or a line) drawn round the nodes to mark.
    if let Some((_, b, _)) = &mut app.box_select {
        *b = mouse;
        if app.settings.lasso && app.lasso_points.last().is_none_or(|p| (*p - mouse).length() > 3.0) {
            app.lasso_points.push(mouse);
        }
        ctx.request_repaint();
        if down {
            return;
        }
        let Some((a, b, op)) = app.box_select.take() else { return };
        let drawn: Vec<[f32; 2]> = std::mem::take(&mut app.lasso_points).iter().map(|p| [p.x, p.y]).collect();
        let area = egui::Rect::from_two_pos(a, b);
        let inside = |p: Pos2| if drawn.len() >= 3 { dz_core::shapes::point_in_polygon(&drawn, p.x, p.y) } else { area.contains(p) };
        let world = &doc.world;
        let found: Vec<u64> = world.road_net.nodes.iter().filter(|n| screen(tool, world, v, None, n.pos).is_some_and(inside)).map(|n| n.id).collect();
        let mut all: BTreeSet<u64> = if op == crate::viewport::BoxOp::Replace { BTreeSet::new() } else { tool.marked().into_iter().collect() };
        for n in found {
            if op == crate::viewport::BoxOp::Remove {
                all.remove(&n);
            } else {
                all.insert(n);
            }
        }
        tool.selected_edge = None;
        tool.mark(all.first().copied());
        tool.more = all;
        return;
    }
    if let Some((id, before)) = &tool.drag {
        let id = *id;
        if down {
            if let Some(h) = hit {
                let net = &mut doc.world.road_net;
                // With the snap key held the point keeps a whole angle step from its neighbour on the road.
                let mut at = [h[0], h[2]];
                if snap_held {
                    let other = tool.selected_edge.and_then(|e| net.edge(e)).map(|e| if e.a == id { e.b } else { e.a }).and_then(|o| net.node(o)).map(|n| n.pos);
                    if let Some(o) = other {
                        at = crate::viewport::snap_direction(o, at, step);
                    }
                }
                // All the marked nodes go with it.
                let from = before.node(id).map_or(at, |n| n.pos);
                for m in tool.marked() {
                    if let (Some(was), Some(n)) = (before.node(m), net.node_mut(m)) {
                        n.pos = if m == id { at } else { [was.pos[0] + at[0] - from[0], was.pos[1] + at[1] - from[1]] };
                    }
                }
            }
            ctx.request_repaint();
            return;
        }
        let (_, before) = tool.drag.take().unwrap();
        if before != doc.world.road_net {
            doc.history.push(t("Edit route"), Change::RoadNet(before));
        }
        return;
    }
    let world = &doc.world;
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let handle = lift_handle(tool, world, v);
        if let (Some(p), Some((_, _, per_point))) = (press, handle.filter(|h| press.is_some_and(|p| h.1.distance(p) < 12.0))) {
            tool.lift = Some((p.y, per_point, world.road_net.clone()));
        } else if let Some(id) = press.and_then(|p| node_at(tool, world, v, p)) {
            if !tool.marked().contains(&id) {
                tool.mark(Some(id));
            }
            tool.drag = Some((id, world.road_net.clone()));
        } else if let Some(p) = press {
            use crate::viewport::BoxOp;
            app.box_select = Some((p, mouse, if ctrl { BoxOp::Remove } else if shift { BoxOp::Add } else { BoxOp::Replace }));
            app.lasso_points = if app.settings.lasso { vec![p] } else { Vec::new() };
        }
        return;
    }
    if resp.clicked() {
        let on_node = node_at(tool, world, v, mouse);
        let on_plus = tool.selected_edge.and_then(|e| Some((e, plus_of(tool, e)?))).filter(|(e, p)| screen(tool, world, v, Some(*e), *p).is_some_and(|s| s.distance(mouse) < 9.0));
        let before = world.road_net.clone();
        let on_handle = lift_handle(tool, world, v).is_some_and(|h| h.1.distance(mouse) < 12.0);
        let net = &mut doc.world.road_net;
        if on_handle {
            // A click that did not become a drag.
        } else if let Some(id) = on_node {
            if shift {
                tool.toggle(id);
            } else {
                tool.mark(Some(id));
            }
        } else if let Some((e, at)) = on_plus {
            if let Some(id) = net.split_edge(e, at) {
                tool.mark(Some(id));
                tool.selected_edge = net.edges.iter().find(|x| x.a == id || x.b == id).map(|x| x.id);
                doc.history.push(t("Edit route"), Change::RoadNet(before));
            }
        } else if let (true, Some(e), Some(h)) = (ctrl, tool.selected_edge.and_then(|e| net.edge(e)).cloned(), hit) {
            // Beyond the nearer end of the selected road.
            let at = [h[0], h[2]];
            let dist = |id: u64| net.node(id).map_or(f32::MAX, |n| (n.pos[0] - at[0]).hypot(n.pos[1] - at[1]));
            let end = if dist(e.a) <= dist(e.b) { e.a } else { e.b };
            let from = net.node(end).map_or(at, |n| n.pos);
            let at = if snap_held { crate::viewport::snap_direction(from, at, step) } else { at };
            let id = net.add_node(at);
            tool.selected_edge = net.connect(end, id, &e.family).or(tool.selected_edge);
            tool.mark(Some(id));
            doc.history.push(t("Edit route"), Change::RoadNet(before));
        } else if let Some((e, at)) = hit.and_then(|h| edge_at(tool, &doc.world, v, mouse, [h[0], h[2]])) {
            if shift {
                tool.toggle_part(e, resp.double_clicked());
            } else if resp.double_clicked() {
                let net = &doc.world.road_net;
                tool.select_whole(net, e);
                // The handle is at the point nearest the click.
                let far = |n: &u64| net.node(*n).map_or(f32::MAX, |n| (n.pos[0] - at[0]).hypot(n.pos[1] - at[1]));
                tool.selected = tool.more.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)));
            } else {
                tool.selected_edge = Some(e);
                tool.mark(None);
            }
        } else if !shift {
            tool.selected_edge = None;
            tool.mark(None);
        }
        return;
    }
    if (del || back) && !typing {
        let before = doc.world.road_net.clone();
        let (nodes, parts) = (tool.marked(), tool.parts_marked());
        if tool.whole || nodes.is_empty() {
            return crate::deleting::request(app, crate::deleting::Target::NetRoad(parts));
        }
        nodes.into_iter().for_each(|n| doc.world.road_net.remove_node(n));
        tool.mark(None);
        if before != doc.world.road_net {
            doc.history.push(t("Delete road node"), Change::RoadNet(before));
        }
    }
    if esc {
        tool.mark(None);
        tool.selected_edge = None;
    }
}

fn picked_stroke() -> Stroke {
    Stroke::new(2.0_f32, Color32::from_rgb(255, 170, 40))
}

/// The outline of one part of a road: on the ground, or up on its bridge.
fn draw_outline(tool: &NetTool, painter: &egui::Painter, v: &View, world: &dz_core::world::World, e: &road_net::EdgeShape, stroke: Stroke) {
    let mut outline = e.outline();
    outline.extend(outline.first().copied());
    if !tool.decks.has(e.edge) {
        return crate::viewport::draw_polyline(painter, v, world, &outline, stroke);
    }
    let line: Vec<Option<Pos2>> = outline.iter().map(|p| screen(tool, world, v, Some(e.edge), *p)).collect();
    for w in line.windows(2) {
        if let [Some(a), Some(b)] = w {
            painter.line_segment([*a, *b], stroke);
        }
    }
}

/// The outline of the generated road picked with the Select tool.
pub fn draw_picked(app: &App, painter: &egui::Painter, v: &View, world: &dz_core::world::World, id: u64) {
    let parts = app.net.parts_of(id).unwrap_or_default();
    for e in app.net.layout.edges.iter().filter(|e| parts.contains(&e.edge)) {
        draw_outline(&app.net, painter, v, world, e, picked_stroke());
    }
}

/// The Details of a generated road picked with the Select tool, as those of a classic road.
pub fn whole_details(app: &mut App, ui: &mut egui::Ui, id: u64) {
    let (Some(doc), Some(road)) = (&app.doc, app.net.roads.iter().find(|r| r.id == id)) else { app.whole = None; return };
    let family = doc.world.road_net.edge(id).map_or("", |e| &e.family);
    theme::details_head(ui, crate::icons::ROAD_HORIZON, theme::pal().kind_road, &road.name, &format!("{family}  ·  {}", t("generated")));
    let (mut edit, mut delete) = (false, false);
    ui.horizontal_wrapped(|ui| {
        edit = ui.button(t("Edit route")).clicked();
        delete = ui.button(t("Delete route")).clicked();
    });
    if edit {
        app.whole = None;
        open_road(app, id);
    }
    if delete {
        app.delete_selection();
    }
}

/// The network over the view: road outlines and their points, the road being drawn at its
/// width, and the handles of the selected road.
pub fn draw(app: &App, painter: &egui::Painter, v: &View, world: &dz_core::world::World, cursor: Option<[f32; 2]>) {
    let tool = &app.net;
    let net = &world.road_net;
    let editing = app.line.action == crate::app::LineAction::Edit;
    let (marked, mut parts) = if editing { (tool.marked(), tool.parts_marked()) } else { Default::default() };
    // The other carriageway of a motorway changes with the selected one.
    parts.extend(parts.clone().iter().filter_map(|e| tool.beside.get(e)));
    let edge_colour = Color32::from_rgba_unmultiplied(255, 190, 90, 110);
    let draw_planes = (!v.ortho).then(|| v.widened(0.15).planes());
    let draw_reach = if v.ortho { (v.rect.width().max(v.rect.height()) * v.mpp * 0.85).max(50.0) } else { 2500.0 };
    let node_pos: HashMap<u64, [f32; 2]> = net.nodes.iter().map(|n| (n.id, n.pos)).collect();
    let edge_nodes: HashMap<u64, (u64, u64)> = net.edges.iter().map(|e| (e.id, (e.a, e.b))).collect();
    for e in &tool.layout.edges {
        if !parts.contains(&e.edge) {
            if let Some(&(na, nb)) = edge_nodes.get(&e.edge) {
                if let (Some(&a), Some(&b)) = (node_pos.get(&na), node_pos.get(&nb)) {
                    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                    let rad = (e.length() * 0.5 + e.half + 20.0) as f32;
                    let (dx, dz) = (mid[0] - v.eye[0], mid[1] - v.eye[2]);
                    if v.ortho {
                        if dx.abs() - rad > draw_reach || dz.abs() - rad > draw_reach {
                            continue;
                        }
                    } else {
                        if dx.hypot(dz) - rad > draw_reach {
                            continue;
                        }
                        if let Some(planes) = &draw_planes {
                            let y = world.height.sample(mid[0], mid[1]);
                            if crate::camera::box_outside(planes, [mid[0] - rad, y - 60.0, mid[1] - rad], [mid[0] + rad, y + 120.0, mid[1] + rad]) {
                                continue;
                            }
                        }
                    }
                }
            }
        }
        draw_outline(tool, painter, v, world, e, if parts.contains(&e.edge) { picked_stroke() } else { Stroke::new(1.0_f32, edge_colour) });
    }
    for j in &tool.layout.junctions {
        let selected = marked.contains(&j.node);
        if !selected {
            let (dx, dz) = (j.center[0] - v.eye[0], j.center[1] - v.eye[2]);
            let rad = 60.0_f32;
            if v.ortho {
                if dx.abs() - rad > draw_reach || dz.abs() - rad > draw_reach {
                    continue;
                }
            } else if dx.hypot(dz) - rad > draw_reach {
                continue;
            } else if let Some(planes) = &draw_planes {
                let y = world.height.sample(j.center[0], j.center[1]);
                if crate::camera::box_outside(planes, [j.center[0] - rad, y - 40.0, j.center[1] - rad], [j.center[0] + rad, y + 60.0, j.center[1] + rad]) {
                    continue;
                }
            }
        }
        let mut outline = j.outline.clone();
        if let Some(first) = outline.first().copied() {
            outline.push(first);
        }
        crate::viewport::draw_polyline(painter, v, world, &outline, Stroke::new(if selected { 2.0_f32 } else { 1.0 }, Color32::from_rgb(120, 190, 255)));
    }
    // The road being drawn, at its width, up to the mouse.
    if !editing && !tool.by_points && !app.line.points.is_empty() {
        let mut pts = app.line.points.clone();
        if let Some(c) = cursor {
            pts.push(c);
        }
        let fam = family(app);
        let mut preview = RoadNet::default();
        let styles: HashMap<String, RoadStyle> = [(fam.clone(), tool.styles.get(&fam).cloned().unwrap_or_else(|| RoadStyle::builtin(&fam)))].into();
        if app.line.motorway {
            let road = road_net::route::NewRoad { family: &fam, bridge: Default::default(), tunnel: Default::default(), grade: None, motorway: None, rail: None };
            preview.lay_motorway(&styles, road_net::route::Path::along(pts), &road, &app.line.motorway_make);
        } else {
            let ids: Vec<u64> = pts.iter().map(|p| preview.add_node(*p)).collect();
            for w in ids.windows(2) {
                preview.connect(w[0], w[1], &fam);
            }
        }
        for e in road_net::layout(&preview, &styles).edges {
            let mut outline = e.outline();
            if let Some(first) = outline.first().copied() {
                outline.push(first);
            }
            crate::viewport::draw_polyline(painter, v, world, &outline, Stroke::new(1.5_f32, Color32::from_rgb(255, 230, 90)));
        }
    }
    let ends: Vec<u64> = tool.selected_edge.filter(|_| editing).and_then(|e| net.edge(e)).map_or(Vec::new(), |e| vec![e.a, e.b]);
    let mut degrees: HashMap<u64, usize> = HashMap::with_capacity(net.nodes.len());
    for e in &net.edges {
        *degrees.entry(e.a).or_insert(0) += 1;
        *degrees.entry(e.b).or_insert(0) += 1;
    }
    for n in &net.nodes {
        let Some(s) = screen(tool, world, v, None, n.pos) else { continue };
        if !v.rect.expand(20.0).contains(s) {
            continue;
        }
        let marked = marked.contains(&n.id);
        let handle = ends.contains(&n.id);
        let junction = degrees.get(&n.id).copied().unwrap_or(0) >= 3;
        let colour = if marked { Color32::WHITE } else if junction { Color32::from_rgb(120, 190, 255) } else { Color32::from_rgb(255, 170, 40) };
        painter.circle_filled(s, if marked { 7.0 } else if handle { 5.0 } else { 3.5 }, colour);
    }
    // The handle that raises the marked nodes.
    if let Some((foot, top, _)) = lift_handle(tool, world, v).filter(|_| editing) {
        let col = if tool.lift.is_some() { Color32::WHITE } else { Color32::from_rgb(110, 220, 120) };
        painter.line_segment([foot - vec2(0.0, 8.0), top], Stroke::new(2.0_f32, col));
        for (y, way) in [(-7.0, -1.0), (7.0, 1.0)] {
            let c = top + vec2(0.0, y);
            painter.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, 6.0 * way), c + vec2(-6.0, 0.0), c + vec2(6.0, 0.0)], col, Stroke::NONE));
        }
        if tool.lift.is_some() {
            let raised = tool.selected.and_then(|n| net.node(n)).map_or(0.0, |n| n.raise);
            painter.text(top + vec2(14.0, 0.0), egui::Align2::LEFT_CENTER, format!("{raised:+.2} m"), egui::FontId::proportional(14.0), Color32::WHITE);
        }
    }
    // The + adding a point in the middle of the selected road, as on a classic route.
    if let Some(c) = tool.selected_edge.filter(|_| editing).and_then(|e| screen(tool, world, v, Some(e), plus_of(tool, e)?)) {
        let col = Color32::from_rgb(255, 170, 40);
        painter.circle_stroke(c, 6.0, Stroke::new(1.0_f32, col));
        painter.text(c, egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(12.0), col);
    }
}

/// Opens a whole generated road for editing.
fn open_road(app: &mut App, id: u64) {
    app.leave_browser();
    app.mode = crate::app::Mode::Lines;
    app.net.system = RoadSystem::Generated;
    app.line.action = crate::app::LineAction::Edit;
    if let Some(d) = &app.doc {
        app.net.select_whole(&d.world.road_net, id);
    }
}

/// How many generated roads shape the terrain under them.
pub fn graded_roads(app: &App) -> usize {
    app.net.grades.iter().flatten().count()
}

/// The generated roads in the Outliner: those that shape the terrain, among its modifiers
/// (`terrain`), or all of them among the routes. They are switched off and taken away as other
/// modifiers and routes are. Returns where to fly.
pub fn outliner(app: &mut App, ui: &mut egui::Ui, filter: &str, terrain: bool) -> Option<dz_core::goto::Spot> {
    let (mut open, mut fly, mut set) = (None, None, None);
    let mut delete = None;
    let team = crate::team_ui::active(app);
    for k in 0..app.net.roads.len() {
        let grade = app.net.grades[k];
        if terrain && grade.is_none() {
            continue;
        }
        let id = app.net.roads[k].id;
        let author = app.doc.as_ref().map_or("", |d| d.world.net_road_author(id));
        if !crate::team_ui::shown(app, author) || (filter.is_empty() && theme::row_out_of_sight(ui)) {
            continue;
        }
        let name = &app.net.roads[k].name;
        let name = if terrain { tf("Under the road {0}", &[name]) } else { name.clone() };
        if !filter.is_empty() && (!name.to_ascii_lowercase().contains(filter) || theme::row_out_of_sight(ui)) {
            continue;
        }
        let name = crate::team_ui::with_author(team, &name, author);
        let selected = app.net.selected_edge.is_some_and(|e| app.net.parts[k].contains(&e));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let on = !grade.is_some_and(|g| g.off);
            if terrain && theme::row_switch(ui, on, crate::icons::EYE, crate::icons::EYE_SLASH, t("Visible")).clicked() {
                set = grade.map(|g| (id, Some(RoadGrade { off: on, ..g })));
            }
            let row = if terrain {
                let label = egui::RichText::new(name);
                theme::list_row(ui, selected, crate::icons::MOUNTAINS, if on { theme::pal().kind_terrain } else { theme::pal().text_dim }, if on { label } else { label.weak() }, "")
            } else {
                theme::list_row(ui, selected, crate::icons::ROAD_HORIZON, theme::pal().kind_road, name, &t("generated"))
            };
            if row.clicked() {
                open = Some(id);
            }
            row.context_menu(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                if let Some(s) = crate::goto::menu(ui, dz_core::goto::line_spot(&app.net.roads[k].line)) {
                    fly = Some(s);
                }
                if terrain && ui.button(t("Leave the terrain as it was")).clicked() {
                    set = Some((id, None));
                    ui.close_menu();
                }
                let keys: Vec<u64> = if team { app.net.parts[k].iter().map(|e| dz_core::world::NET_ROAD_AUTHOR | e).collect() } else { Vec::new() };
                crate::team_ui::author_menu_of(app, ui, &keys);
                if !terrain && ui.button(t("Delete road")).clicked() {
                    delete = Some(k);
                    ui.close_menu();
                }
            });
        });
    }
    if let Some(doc) = app.doc.as_mut().filter(|_| set.is_some()) {
        let before = doc.world.road_net.clone();
        if let Some((road, grade)) = set {
            doc.world.road_net.set_grade(road, grade);
        }
        doc.history.push(t("Terrain under the road"), Change::RoadNet(before));
    }
    if let Some(parts) = delete.and_then(|k: usize| app.net.parts.get(k)).cloned() {
        crate::deleting::request(app, crate::deleting::Target::NetRoad(parts));
    }
    if let Some(id) = open {
        open_road(app, id);
    }
    fly
}

/// The models of the network for the views: what is in reach of the camera, and what still
/// has to be loaded.
pub fn instances(tool: &NetTool, v: &View, world: &dz_core::world::World, mut found: impl FnMut(&NetPiece, [f32; 3])) {
    let half = (v.rect.width().max(v.rect.height()) * v.mpp * 0.75).max(10.0);
    let planes = (!v.ortho).then(|| v.widened(0.12).planes());
    for p in &tool.pieces {
        let (dx, dz) = (p.origin[0] - v.eye[0], p.origin[1] - v.eye[2]);
        let far = if v.ortho { dx.abs() - p.radius > half || dz.abs() - p.radius > half } else { dx.hypot(dz) - p.radius > 3000.0 };
        if far {
            continue;
        }
        let y = p.height.unwrap_or_else(|| world.height.sample(p.origin[0], p.origin[1]));
        if let Some(planes) = &planes {
            let r = p.radius + 16.0;
            if crate::camera::box_outside(planes, [p.origin[0] - r, y - 50.0, p.origin[1] - r], [p.origin[0] + r, y + 100.0, p.origin[1] + r]) {
                continue;
            }
        }
        found(p, [p.origin[0], y, p.origin[1]]);
    }
}

/// The Roads panel while generated roads are made: the same tools as for classic roads.
pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    use crate::app::LineAction;
    if !matches!(app.line.action, LineAction::Road | LineAction::Edit) {
        app.line.action = LineAction::Road;
    }
    section(ui, &crate::icons::with(crate::icons::PATH, &t("Draw")), true, |ui| {
        ui.horizontal_wrapped(|ui| {
            if crate::panels::road_action_tiles(app, ui) {
                app.line.points.clear();
            }
        });
        ui.add_space(4.0);
        about(ui, &t("Roads made of models the editor generates: they follow any line and meet at any angle. Build (F7) writes the models into the map."));
        if app.line.action == LineAction::Road {
            let families = app.road_families.clone();
            let mut current = family(app);
            row(ui, &t("Road type"), |ui| {
                let w = ui.available_width();
                egui::ComboBox::from_id_salt("net_family").selected_text(current.clone()).width(w).truncate().show_ui(ui, |ui| {
                    let list = if families.is_empty() { vec!["asf1".into(), "asf2".into(), "asf3".into(), "city".into(), "grav".into(), "mud".into(), "Rail_Track".into(), "Rail_TrackE".into(), "Rail_TrackSmall".into()] } else { families };
                    for f in list {
                        ui.selectable_value(&mut current, f.clone(), f);
                    }
                });
            });
            if app.line.motorway {
                app.line.motorway_family = current;
                crate::panels::motorway_fields(ui, &mut app.line.motorway_make);
            } else {
                app.net.family = current;
                let crossed = app.doc.as_ref().is_some_and(|d| d.world.road_net.edges.iter().any(|e| e.motorway.is_some()) || d.world.routes.iter().any(|r| r.motorway.is_some()));
                if crossed {
                    crate::theme::check_row(ui, &mut app.net.interchange, t("Interchange at motorways")).on_hover_text(t("A road that crosses a motorway goes over it on a viaduct. With this it also gets four slip roads that join it to the motorway."));
                }
            }
            let methods = [
                (true, crate::tool_icons::Glyph::DrawPoints, "By points", "Click the points of the road; Enter lays it through them."),
                (false, crate::tool_icons::Glyph::DrawLive, "Live", "The road is shown as it will be while you draw it; Enter finishes it."),
            ];
            ui.horizontal_wrapped(|ui| {
                for (by_points, glyph, name, tip) in methods {
                    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                    if crate::tool_icons::tile(ui, app.net.by_points == by_points, glyph, &t(name), t(tip)).clicked() {
                        app.net.by_points = by_points;
                    }
                }
            });
            about(ui, &t(methods.iter().find(|m| m.0 == app.net.by_points).map_or("", |m| m.3)));
            ui.add_space(4.0);
            crate::panels::drawing_status(app, ui);
            hint(ui, &t("A road begun, ended or bent on another road or on one of its points joins it there; where three or more roads meet, a junction is made."));
            if app.net.by_points {
                crate::panels::route_across_fields(app, ui);
                let searched = app.line.route;
                crate::theme::subsection(ui, &t(if searched { "Route settings" } else { "Bridge settings" }), false, |ui| {
                    let routing = if app.line.motorway { &mut app.line.motorway_routing } else { &mut app.line.routing };
                    if searched {
                        crate::panels::routing_search_fields(ui, routing);
                    }
                    crate::panels::routing_bridge_fields(ui, routing);
                    let mut kind = road_net::bridge::kind(&app.net.new_bridge).id.to_string();
                    choice(ui, "net_new_bridge", &t("Bridges"), &mut kind, false, &road_net::bridge::KINDS.iter().map(|k| (k.id, k.name)).collect::<Vec<_>>());
                    app.net.new_bridge = kind;
                });
            }
        } else {
            hint(ui, &t("Click a route to edit it. Drag its points; the + between two points adds one; Ctrl+click beyond an end extends it; Delete or Backspace removes the marked point."));
            hint(ui, &t("Shift+click selects more roads or points, a box marks points; a double click on a road selects it from junction to junction. The green arrows over a marked point raise it with its terrain."));
        }
        if app.doc.as_ref().is_some_and(|d| !d.world.road_net.edges.is_empty()) {
            ui.add_space(4.0);
            if ui.add_enabled(app.net.job.is_none(), egui::Button::new(t("Rebuild roads")))
                .on_hover_text(t("Makes all generated road, bridge, tunnel and railway models fresh from the current network and terrain."))
                .clicked()
            {
                app.net.force_rebuild = true;
            }
        }
    });
    if app.line.action != LineAction::Edit {
        crate::panels::new_road_grading(app, ui);
        return;
    }
    let mut delete = None;
    let mut tunnel_sync: Option<bool> = None;
    let mut open_catalog: Option<RoadCatalogTab> = None;
    let root = app.settings.tools.work_drive.clone();
    let kits = crate::kits_ui::choices(app);
    let mut open_kit: Option<(Option<String>, &'static str)> = None;
    if let (Some(doc), Some(edge)) = (&mut app.doc, app.net.selected_edge) {
        if let Some(e) = doc.world.road_net.edge(edge).cloned() {
            section(ui, &crate::icons::with(crate::icons::PATH, &t("Selected road")), true, |ui| {
                let families = app.road_families.clone();
                let mut current = e.family.clone();
                row(ui, &t("Road type"), |ui| {
                    let w = ui.available_width();
                    egui::ComboBox::from_id_salt("net_edge_family").selected_text(current.clone()).width(w).truncate().show_ui(ui, |ui| {
                        let list = if families.is_empty() { vec!["asf1".into(), "asf2".into(), "asf3".into(), "city".into(), "grav".into(), "mud".into(), "Rail_Track".into(), "Rail_TrackE".into(), "Rail_TrackSmall".into()] } else { families };
                        for f in list {
                            ui.selectable_value(&mut current, f.clone(), f);
                        }
                    });
                });
                let parts = app.net.parts_marked();
                if current != e.family {
                    let before = doc.world.road_net.clone();
                    doc.world.road_net.edges.iter_mut().filter(|x| parts.contains(&x.id)).for_each(|x| x.family = current.clone());
                    doc.history.push(t("Road type"), Change::RoadNet(before));
                }
                if let Some(m) = &e.motorway {
                    let width = app.net.styles.get(&e.family).map_or(12.0, |s| s.width);
                    let was = road_net::motorway::Make::of(m, width);
                    let mut make = was.clone();
                    if crate::panels::motorway_fields(ui, &mut make) {
                        app.net.edit_before.get_or_insert_with(|| doc.world.road_net.clone());
                        doc.world.road_net.set_motorway(edge, &make.motorway(m.pair, width));
                    }
                    if !ui.ctx().is_using_pointer() && !ui.ctx().wants_keyboard_input() {
                        if let Some(before) = app.net.edit_before.take().filter(|b| *b != doc.world.road_net) {
                            doc.history.push(t("Motorway"), Change::RoadNet(before));
                        }
                    }
                }
                tunnel_sync = built_rows(ui, &mut doc.world.road_net, &mut doc.history, &mut app.net.mark_before, edge, &kits, &mut doc.world.pictures, &mut open_kit);
                if road_net::rail::is_rail(&e.family) {
                    rail_rows(ui, &mut doc.world.road_net, &mut doc.history, &mut app.net.mark_before, &parts, edge, &kits, &mut doc.world.pictures, &mut open_kit);
                } else {
                    // How it comes up to the rails where it crosses a railway.
                    if doc.world.road_net.edges.iter().any(|x| road_net::rail::is_rail(&x.family)) {
                        let auto = road_net::rail::concrete_approach(&road_net::NetEdge { concrete_approach: None, ..e.clone() }, app.net.styles.get(&e.family));
                        let name = |v: Option<bool>| match v {
                            None => tf("Automatic: {0}", &[&if auto { t("concrete approach") } else { t("the road comes up") }]),
                            Some(true) => t("Concrete approach"),
                            Some(false) => t("The road comes up"),
                        };
                        let mut v = e.concrete_approach;
                        row(ui, &t("Level crossings"), |ui| {
                            let w = ui.available_width();
                            egui::ComboBox::from_id_salt("net_edge_approach").selected_text(name(v)).width(w).truncate().show_ui(ui, |ui| {
                                for o in [None, Some(true), Some(false)] {
                                    ui.selectable_value(&mut v, o, name(o));
                                }
                            }).response.on_hover_text(t("Where the road crosses a railway it comes up to the rails: on a concrete approach, the road ending before it, or itself. Automatic: on concrete for dirt and gravel roads."));
                        });
                        if v != e.concrete_approach {
                            let before = doc.world.road_net.clone();
                            doc.world.road_net.edges.iter_mut().filter(|x| parts.contains(&x.id) && !road_net::rail::is_rail(&x.family)).for_each(|x| x.concrete_approach = v);
                            doc.history.push(t("Level crossings"), Change::RoadNet(before));
                        }
                        let mut signs = !e.no_crossing_signs;
                        if ui.checkbox(&mut signs, t("Railway crossing signs")).on_hover_text(t("St Andrew's crosses of the game on the right of the road before each level crossing, and the posts 80, 160 and 240 m before it where the road runs that far. Where you set such a sign yourself, it stands alone.")).changed() {
                            let before = doc.world.road_net.clone();
                            doc.world.road_net.edges.iter_mut().filter(|x| parts.contains(&x.id) && !road_net::rail::is_rail(&x.family)).for_each(|x| x.no_crossing_signs = !signs);
                            doc.history.push(t("Railway crossing signs"), Change::RoadNet(before));
                        }
                    }
                    let length = app.net.layout.edges.iter().find(|s| s.edge == edge).map_or(50.0, |s| s.length() as f32);
                    let half = app.net.styles.get(&e.family).map_or(4.5, |s| s.width * 0.5);
                    if mark_rows(ui, &mut app.net, &root, &mut doc.world.road_net, &mut doc.history, edge, length, half, &mut doc.world.pictures, &mut app.status) {
                        open_catalog = Some(RoadCatalogTab::Decals);
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if !app.net.whole && ui.button(t("Select the whole road")).on_hover_text(t("From junction to junction, with all its points.")).clicked() {
                        app.net.select_whole(&doc.world.road_net, edge);
                    }
                    if ui.add_enabled(app.net.job.is_none(), egui::Button::new(t("Rebuild roads")))
                        .on_hover_text(t("Makes all generated road, bridge, tunnel and railway models fresh from the current network and terrain."))
                        .clicked()
                    {
                        app.net.force_rebuild = true;
                    }
                    if ui.button(t("Delete road")).clicked() {
                        delete = Some(parts);
                    }
                });
            });
        }
    }
    if let Some((file, of)) = open_kit {
        crate::kits_ui::open_window(app, file.as_deref(), of);
    }
    if let Some(trigger_enabled) = tunnel_sync {
        let root = app.settings.tools.work_drive.clone();
        let has_mission = app.doc.as_ref().is_some_and(|d| d.world.mission.is_some());
        if has_mission {
            if let Some(doc) = &mut app.doc {
                if let Some(mut m) = doc.world.mission.take() {
                    dz_core::road_net::tunnel::sync_mission_triggers(&doc.world, root.is_dir().then_some(root.as_path()), &mut m);
                    doc.world.mission = Some(m);
                }
            }
        } else if trigger_enabled {
            app.warn(t("This project has no mission; underground triggers for tunnels will not be written to cfgundergroundtriggers.json until you add one."));
        }
    }
    if let Some(parts) = delete {
        crate::deleting::request(app, crate::deleting::Target::NetRoad(parts));
    }
    grade_section(app, ui);
    let (marked, grade) = (app.net.marked(), shaped_as_new(app));
    let Some(doc) = &mut app.doc else { return };
    if let Some(id) = app.net.selected.filter(|id| doc.world.road_net.node(*id).is_some()) {
        section(ui, &crate::icons::with(crate::icons::CIRCLE_DASHED, &t("Selected node")), true, |ui| {
            let degree = doc.world.road_net.degree(id);
            if marked.len() > 1 {
                ui.label(tf("{0} points marked: what is set here goes for all of them.", &[&marked.len().to_string()]));
            }
            shape_rows(ui, &mut doc.world.road_net, &mut doc.history, &mut app.net.edit_before, &app.net.layout, &marked, id, grade);
            if marked.len() > 1 {
                if ui.button(t("Delete the marked points")).clicked() {
                    let before = doc.world.road_net.clone();
                    marked.iter().for_each(|n| doc.world.road_net.remove_node(*n));
                    doc.history.push(t("Delete road node"), Change::RoadNet(before));
                    app.net.mark(None);
                }
                return;
            }
            if degree < 3 {
                hint(ui, &t("The corner radius rounds the corners of a junction of three or more roads."));
            } else {
                // The line painted where each road enters, named by the way the road leaves.
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t("Lines where the roads enter")).small().color(theme::pal().text_dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(t("Road catalog...")).on_hover_text(t("Add custom junction entry lines in the Road catalog.")).clicked() {
                            open_catalog = Some(RoadCatalogTab::EntryLines);
                        }
                    });
                });
                let here = doc.world.road_net.node(id).map_or([0.0; 2], |n| n.pos);
                let arms: Vec<(u64, String, String)> = doc
                    .world
                    .road_net
                    .edges
                    .iter()
                    .filter(|e| e.a == id || e.b == id)
                    .filter_map(|e| {
                        let other = doc.world.road_net.node(if e.a == id { e.b } else { e.a })?;
                        Some((e.id, compass(other.pos[0] - here[0], other.pos[1] - here[1]), e.family.clone()))
                    })
                    .collect();
                let custom_lines = doc.world.road_net.custom_entry_lines.clone();
                let mut line_items: Vec<crate::theme::PickItem<EntryLineChoice>> = Vec::new();
                for k in dz_core::road_net::Marking::ALL {
                    let tex = thumb_for(&mut app.net, ui.ctx(), &root, &doc.world.pictures, entry_thumb_key(k));
                    line_items.push(crate::theme::PickItem { key: EntryLineChoice::Builtin(k), name: marking_name(k), note: String::new(), model: None, picture: tex });
                }
                for c in &custom_lines {
                    let tex = thumb_for(&mut app.net, ui.ctx(), &root, &doc.world.pictures, &c.source);
                    line_items.push(crate::theme::PickItem { key: EntryLineChoice::Custom(c.id.clone()), name: c.name.clone(), note: t("Custom line"), model: None, picture: tex });
                }
                for (edge, way, family) in arms {
                    let cur_custom = doc.world.road_net.custom_marking(edge, id);
                    let cur_builtin = doc.world.road_net.marking(edge, id);
                    let mut choice = if !cur_custom.is_empty() {
                        EntryLineChoice::Custom(cur_custom.clone())
                    } else {
                        EntryLineChoice::Builtin(cur_builtin)
                    };
                    let prev = choice.clone();
                    let cur_tex = match &choice {
                        EntryLineChoice::Builtin(k) => thumb_for(&mut app.net, ui.ctx(), &root, &doc.world.pictures, entry_thumb_key(*k)),
                        EntryLineChoice::Custom(cid) => custom_lines.iter().find(|c| c.id == *cid).and_then(|c| thumb_for(&mut app.net, ui.ctx(), &root, &doc.world.pictures, &c.source)),
                    };
                    row(ui, &format!("{way} · {family}"), |ui| {
                        ui.horizontal(|ui| {
                            if let Some(tex) = cur_tex {
                                ui.image((tex, vec2(22.0, 22.0)));
                            }
                            let w = ui.available_width();
                            crate::theme::search_pick(ui, ("net_mark", edge, id), &mut choice, None, &line_items, &|_| None, w);
                        });
                    });
                    if choice != prev {
                        let before = doc.world.road_net.clone();
                        match choice {
                            EntryLineChoice::Builtin(k) => doc.world.road_net.set_marking(edge, id, k),
                            EntryLineChoice::Custom(cid) => doc.world.road_net.set_custom_marking(edge, id, cid),
                        }
                        doc.history.push(t("Road marking"), Change::RoadNet(before));
                    }
                    if !doc.world.road_net.has_entry_line(edge, id) {
                        continue;
                    }
                    // Where the line lies: back from the edge of the road it enters, and turned.
                    let mut place = doc.world.road_net.mark_place(edge, id);
                    let mut settled = true;
                    for (label, value, range) in [
                        (t("Distance from the edge"), &mut place.offset, 0.0..=12.0),
                        (t("Angle"), &mut place.angle, -60.0..=60.0),
                        (t("Sideways"), &mut place.shift, -10.0..=10.0),
                        (t("Length (0: the lane)"), &mut place.length, 0.0..=30.0),
                        (t("Thickness"), &mut place.thick, 0.2..=4.0),
                    ] {
                        row(ui, &format!("    {label}"), |ui| {
                            let r = ui.add(crate::theme::ValueField::new(value, range));
                            settled &= !r.dragged() && !r.has_focus();
                        });
                    }
                    if place != doc.world.road_net.mark_place(edge, id) {
                        if app.net.mark_before.is_none() {
                            app.net.mark_before = Some(doc.world.road_net.clone());
                        }
                        doc.world.road_net.set_mark_place(edge, id, place);
                    }
                    if settled {
                        if let Some(b) = app.net.mark_before.take().filter(|b| *b != doc.world.road_net) {
                            doc.history.push(t("Road marking"), Change::RoadNet(b));
                        }
                    }
                }
            }
            let picked = app.browser.selected.iter().find_map(|p| match p {
                crate::asset_browser::Pick::Model(m) => Some(m.clone()),
                _ => None,
            });
            let thumbs = app.thumbs.handle();
            if sign_rows(ui, &mut app.net, &root, &thumbs, &mut doc.world.road_net, &mut doc.history, id, picked) {
                open_catalog = Some(RoadCatalogTab::Signs);
            }
            if ui.button(t("Delete node")).clicked() {
                let before = doc.world.road_net.clone();
                doc.world.road_net.remove_node(id);
                doc.history.push(t("Delete road node"), Change::RoadNet(before));
                app.net.mark(None);
            }
        });
    }
    if !doc.world.road_net.edges.is_empty() {
        let thumbs = app.thumbs.handle();
        let selected_node = app.net.selected.filter(|id| doc.world.road_net.degree(*id) >= 3);
        let (want_catalog, status_msg) = auto_signs_section(ui, &mut app.net, &root, &thumbs, &mut doc.world.road_net, &mut doc.history, selected_node);
        if want_catalog {
            open_catalog = Some(RoadCatalogTab::Signs);
        }
        if let Some(msg) = status_msg {
            app.status = msg;
        }
    }
    let lay = &app.net.layout;
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tf("{0} roads, {1} junctions, {2} models", &[&lay.edges.len().to_string(), &lay.junctions.len().to_string(), &app.net.pieces.len().to_string()])).small().color(theme::pal().text_dim));
    ui.add_space(2.0);
    if let Some(tab) = open_catalog {
        app.net.catalog_tab = tab;
        app.dialog = crate::app::Dialog::RoadCatalog;
    }
}

/// The shape of the road at the marked nodes: how high it lies, how it bends, and how the corners
/// of junctions are rounded. `id` is the one whose values are shown.
#[allow(clippy::too_many_arguments)]
fn shape_rows(ui: &mut egui::Ui, net: &mut RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, lay: &road_net::Layout, marked: &[u64], id: u64, grade: RoadGrade) {
    let Some(node) = net.node(id).cloned() else { return };
    let mut settled = true;
    let mut changed: Option<RoadNet> = None;
    let mut number = |ui: &mut egui::Ui, label: String, tip: String, value: &mut f32, range: std::ops::RangeInclusive<f32>| {
        let mut new = false;
        row(ui, &label, |ui| {
            let r = ui.add(crate::theme::ValueField::new(value, range)).on_hover_text(tip);
            settled &= !r.dragged() && !r.has_focus();
            new = r.changed();
        });
        new
    };
    let mut raise = node.raise;
    if number(ui, t("Raised by"), t("Metres the road and the terrain under it are raised here. It comes down to the next points on both sides."), &mut raise, -30.0..=30.0) {
        changed.get_or_insert_with(|| net.clone()).raise_nodes(marked, raise - node.raise, grade);
    }
    let junctions = marked.iter().filter(|n| net.degree(**n) >= 3).count();
    let mut bend = node.bend;
    if junctions < marked.len() && number(ui, t("Bend"), t("How wide the road bends here: 1 as usual, more for a gentler bend."), &mut bend, 0.2..=2.0) {
        changed.get_or_insert_with(|| net.clone()).nodes.iter_mut().filter(|n| marked.contains(&n.id)).for_each(|n| n.bend = bend);
    }
    let mut corner = node.corner;
    if junctions > 0 && number(ui, t("Corner radius"), t("Metres. Sets all corners of the junction."), &mut corner, 0.0..=40.0) {
        for n in changed.get_or_insert_with(|| net.clone()).nodes.iter_mut().filter(|n| marked.contains(&n.id)) {
            n.corner = corner;
            n.corners.clear();
        }
    }
    // Each corner on its own, named by the two roads it lies between.
    if let Some(j) = lay.junctions.iter().find(|j| j.node == id).filter(|_| marked.len() == 1) {
        for k in 0..j.arms.len() {
            let (a, b) = (&j.arms[k], &j.arms[(k + 1) % j.arms.len()]);
            // Straight on and round the outside there is no corner.
            if a.out[0] * b.out[1] - a.out[1] * b.out[0] < 0.02 {
                continue;
            }
            let way = |a: &road_net::JunctionArm| compass(a.out[0] as f32, a.out[1] as f32);
            let mut r = node.corner_of(a.edge, b.edge);
            if number(ui, format!("    {} – {}", way(a), way(b)), t("The radius of this corner alone, in metres."), &mut r, 0.0..=40.0) {
                if let Some(n) = changed.get_or_insert_with(|| net.clone()).node_mut(id) {
                    n.set_corner(a.edge, b.edge, Some(r));
                }
            }
        }
    }
    if let Some(changed) = changed {
        if changed != *net {
            before.get_or_insert_with(|| net.clone());
            *net = changed;
        }
    }
    settle(net, history, before, settled, "Edit route");
}

/// The terrain under the selected road, up to the junctions at its ends: the same settings as
/// for a classic route, and one step of the history for a whole drag of them.
fn grade_section(app: &mut App, ui: &mut egui::Ui) {
    let settled = !ui.ctx().input(|i| i.pointer.any_down()) && !ui.ctx().wants_keyboard_input();
    let Some(doc) = &mut app.doc else { return };
    settle(&doc.world.road_net, &mut doc.history, &mut app.net.grade_before, settled, "Terrain under the road");
    let Some(e) = app.net.selected_edge.and_then(|e| doc.world.road_net.edge(e)).cloned() else { return };
    let parts = app.net.parts_marked();
    section(ui, &crate::icons::with(crate::icons::MOUNTAINS, &t("Terrain under the road")), false, |ui| {
        let mut on = e.grade.is_some();
        // Switched on again it is as the settings of new roads say.
        let mut g = e.grade.unwrap_or(RoadGrade { width: app.line.grade_width, falloff: app.line.grade_falloff, grading: app.line.grading, off: false });
        crate::theme::check_row(ui, &mut on, t("Grade the terrain under the road"));
        ui.add_enabled_ui(on, |ui| {
            let w = ui.available_width();
            let button = egui::Button::new(crate::icons::with(crate::icons::RULER, &t("Take the width from the road model"))).min_size(vec2(w, 24.0));
            if ui.add(button).clicked() {
                g.width = app.net.styles.get(&e.family).map_or(g.width, |s| s.width);
            }
            ui.add_space(2.0);
            crate::panels::grading_ui(ui, &mut g.grading, &mut g.width, &mut g.falloff, false);
        });
        if e.bridge.is_some() || e.tunnel.is_some() {
            hint(ui, &t("The ground under bridges and over tunnels stays as it is; the rest of the road is graded up to them."));
        }
        let new = on.then_some(g);
        if new != e.grade {
            if app.net.grade_before.is_none() {
                app.net.grade_before = Some(doc.world.road_net.clone());
            }
            parts.iter().for_each(|p| doc.world.road_net.set_grade(*p, new));
        }
    });
}

/// A change made in the panel over several frames (a value dragged or typed) goes into the
/// history once, when it settles.
fn settle(net: &RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, settled: bool, what: &str) {
    if settled {
        if let Some(b) = before.take().filter(|b| b != net) {
            history.push(t(what), Change::RoadNet(b));
        }
    }
}

/// Scans game traffic sign models on `root` once and caches them in `tool`.
pub fn ensure_game_signs<'a>(tool: &'a mut NetTool, root: &std::path::Path) -> &'a [road_net::signs::GameSign] {
    let needs = tool.game_signs.as_ref().is_none_or(|(p, _)| p != root);
    if needs {
        let list = if root.is_dir() { road_net::signs::scan_game_signs(root) } else { Vec::new() };
        tool.game_signs = Some((root.to_path_buf(), list));
    }
    tool.game_signs.as_ref().map_or(&[], |(_, v)| v.as_slice())
}

/// Builds the visual picker items for all available signs and signals: optional "None",
/// built-in presets, project custom signs, and vanilla signs scanned from `P:`.
fn sign_model_items(
    tool: &mut NetTool,
    root: &std::path::Path,
    custom_signs: &[road_net::CustomSign],
    include_none: bool,
) -> Vec<crate::theme::PickItem<String>> {
    use road_net::signs::{preset_model, PRESETS};
    let game_signs = ensure_game_signs(tool, root).to_vec();
    let mut items: Vec<crate::theme::PickItem<String>> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    if include_none {
        items.push(crate::theme::PickItem { key: String::new(), name: t("None"), note: String::new(), model: None, picture: None });
    }
    for (name, file) in PRESETS {
        let m = dz_core::objects::ObjectStore::normalize_path(&preset_model(file));
        if seen.iter().any(|x| x.eq_ignore_ascii_case(&m)) {
            continue;
        }
        seen.push(m.clone());
        items.push(crate::theme::PickItem { key: m.clone(), name: t(name), note: t("Built-in"), model: Some(m), picture: None });
    }
    for c in custom_signs {
        let m = dz_core::objects::ObjectStore::normalize_path(&c.model);
        if seen.iter().any(|x| x.eq_ignore_ascii_case(&m)) {
            continue;
        }
        seen.push(m.clone());
        items.push(crate::theme::PickItem { key: m.clone(), name: c.name.clone(), note: t("Custom sign"), model: Some(m), picture: None });
    }
    for g in &game_signs {
        let m = dz_core::objects::ObjectStore::normalize_path(&g.model);
        if seen.iter().any(|x| x.eq_ignore_ascii_case(&m)) {
            continue;
        }
        seen.push(m.clone());
        items.push(crate::theme::PickItem { key: m.clone(), name: g.name.clone(), note: t("Game sign"), model: Some(m), picture: None });
    }
    items
}

/// Collapsible section for automatic placement of junction priority signs, traffic lights,
/// railway signals and railway crossing signs/barriers, with 3D preview pickers for every slot.
#[allow(clippy::too_many_arguments)]
fn auto_signs_section(
    ui: &mut egui::Ui,
    tool: &mut NetTool,
    root: &std::path::Path,
    thumbs: &crate::models::ThumbPeek,
    net: &mut RoadNet,
    history: &mut dz_core::edit::History,
    selected_node: Option<u64>,
) -> (bool, Option<String>) {
    let mut open_catalog = false;
    let mut status_msg = None;
    section(ui, &crate::icons::with(crate::icons::MAP_PIN, &t("Auto signs & signals")), false, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(t("Place signs and signals on junctions, switches and crossings.")).small().color(theme::pal().text_dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(t("Road catalog...")).on_hover_text(t("Add custom sign or signal .p3d models in the Road catalog.")).clicked() {
                    open_catalog = true;
                }
            });
        });
        ui.add_space(2.0);
        let custom_signs = net.custom_signs.clone();
        let items = sign_model_items(tool, root, &custom_signs, true);
        let thumb_fn = |m: &str| thumbs.get(m);
        let pick_model = |ui: &mut egui::Ui, salt: &str, label: &str, value: &mut String| {
            let norm = dz_core::objects::ObjectStore::normalize_path(value);
            if *value != norm && !value.is_empty() {
                *value = norm;
            }
            row(ui, label, |ui| {
                ui.horizontal(|ui| {
                    if !value.is_empty() {
                        if let Some(tid) = thumbs.get(value) {
                            ui.image((tid, vec2(22.0, 22.0)));
                        }
                    }
                    let w = ui.available_width();
                    crate::theme::search_pick(ui, ("auto_sign", salt), value, None, &items, &thumb_fn, w);
                });
            });
        };

        let cfg = &mut tool.auto_signs;
        // 1. Junction priority signs.
        crate::theme::check_row(ui, &mut cfg.junction_signs, t("Junction priority signs"));
        if cfg.junction_signs {
            pick_model(ui, "priority", &t("Priority road"), &mut cfg.priority_model);
            pick_model(ui, "minor", &t("Minor road"), &mut cfg.minor_model);
            crate::theme::check_row(ui, &mut cfg.add_entry_lines, t("Add matching entry lines"));
        }

        // 2. Traffic lights.
        ui.add_space(2.0);
        crate::theme::check_row(ui, &mut cfg.traffic_lights, t("Traffic lights at junctions"));
        if cfg.traffic_lights {
            pick_model(ui, "lights", &t("Traffic lights"), &mut cfg.traffic_light_model);
            row(ui, &t("Junction size"), |ui| {
                let w = ui.available_width();
                let label = |n: usize| if n <= 3 { t("3+ paved roads") } else { t("4+ paved roads") };
                egui::ComboBox::from_id_salt("auto_sign_light_arms")
                    .selected_text(label(cfg.traffic_lights_min_arms))
                    .width(w)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut cfg.traffic_lights_min_arms, 3, label(3));
                        ui.selectable_value(&mut cfg.traffic_lights_min_arms, 4, label(4));
                    });
            });
        }

        // 3. Railway signals at switches.
        ui.add_space(2.0);
        crate::theme::check_row(ui, &mut cfg.rail_signals, t("Railway signals at switches"));
        if cfg.rail_signals {
            pick_model(ui, "rail_sig", &t("Railway signal"), &mut cfg.rail_signal_model);
        }

        // 4. Railway level crossings.
        ui.add_space(2.0);
        crate::theme::check_row(ui, &mut cfg.rail_crossings, t("Railway crossing signs"));
        if cfg.rail_crossings {
            pick_model(ui, "cross_sign", &t("Crossing sign"), &mut cfg.crossing_sign_model);
            pick_model(ui, "cross_bar", &t("Crossing barrier"), &mut cfg.crossing_barrier_model);
            crate::theme::check_row(ui, &mut cfg.crossing_advance_markers, t("Advance markers (80 / 160 / 240 m)"));
        }

        ui.add_space(4.0);
        crate::theme::check_row(ui, &mut cfg.replace_existing, t("Replace existing signs"))
            .on_hover_text(t("When off, arms that already have signs are left untouched."));

        ui.add_space(4.0);
        let cfg_snap = tool.auto_signs.clone();
        let styles = tool.styles.clone();
        ui.horizontal(|ui| {
            if ui.button(t("Place on whole network")).clicked() {
                let before = net.clone();
                let rep = road_net::signs::auto_place(net, &styles, &cfg_snap, None);
                if *net != before {
                    history.push(t("Auto signs & signals"), Change::RoadNet(before));
                    status_msg = Some(tf("Added {0} signs and {1} entry lines.", &[&rep.signs_added.to_string(), &rep.lines_added.to_string()]));
                } else {
                    status_msg = Some(t("No new signs to place."));
                }
            }
            if let Some(node_id) = selected_node {
                if ui.button(t("Selected node")).clicked() {
                    let before = net.clone();
                    let rep = road_net::signs::auto_place(net, &styles, &cfg_snap, Some(node_id));
                    if *net != before {
                        history.push(t("Auto signs & signals"), Change::RoadNet(before));
                        status_msg = Some(tf("Added {0} signs and {1} entry lines.", &[&rep.signs_added.to_string(), &rep.lines_added.to_string()]));
                    } else {
                        status_msg = Some(t("No new signs to place."));
                    }
                }
            }
        });
    });
    (open_catalog, status_msg)
}

/// The signs where each road comes to node `node`: what they are, where they stand, and a visual
/// picker with 3D model thumbnails to add built-in presets, custom signs from the Road catalog,
/// other traffic signs on `P:`, any `.p3d` file, or the model `picked` in the Content Browser.
/// Returns `true` when the user asks to open the Road catalog.
#[allow(clippy::too_many_arguments)]
fn sign_rows(ui: &mut egui::Ui, tool: &mut NetTool, root: &std::path::Path, thumbs: &crate::models::ThumbPeek, net: &mut RoadNet, history: &mut dz_core::edit::History, node: u64, picked: Option<String>) -> bool {
    use road_net::signs::{preset_model, preset_name, PRESETS};
    let mut open_catalog = false;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(t("Signs where the roads come in")).small().color(theme::pal().text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(t("Road catalog...")).on_hover_text(t("Manage custom road signs in the Road catalog.")).clicked() {
                open_catalog = true;
            }
        });
    });
    let here = net.node(node).map_or([0.0; 2], |n| n.pos);
    let roads: Vec<(u64, String)> = net
        .edges
        .iter()
        .filter(|e| e.a == node || e.b == node)
        .filter_map(|e| {
            let other = net.node(if e.a == node { e.b } else { e.a })?;
            Some((e.id, format!("{} · {}", compass(other.pos[0] - here[0], other.pos[1] - here[1]), e.family)))
        })
        .collect();
    // Build visual picker items once for all arms at this node: built-in presets, custom signs, and game signs.
    let game_signs = ensure_game_signs(tool, root).to_vec();
    let custom_signs = net.custom_signs.clone();
    let mut items: Vec<crate::theme::PickItem<usize>> = Vec::new();
    let mut models: Vec<String> = Vec::new();
    for (name, file) in PRESETS {
        let m = dz_core::objects::ObjectStore::normalize_path(&preset_model(file));
        let idx = models.len();
        models.push(m.clone());
        items.push(crate::theme::PickItem { key: idx, name: t(name), note: t("Built-in"), model: Some(m), picture: None });
    }
    for c in &custom_signs {
        let m = dz_core::objects::ObjectStore::normalize_path(&c.model);
        let idx = models.len();
        models.push(m.clone());
        items.push(crate::theme::PickItem { key: idx, name: c.name.clone(), note: t("Custom sign"), model: Some(m), picture: None });
    }
    for g in &game_signs {
        let m = dz_core::objects::ObjectStore::normalize_path(&g.model);
        if models.iter().any(|x| x.eq_ignore_ascii_case(&m)) {
            continue;
        }
        let idx = models.len();
        models.push(m.clone());
        items.push(crate::theme::PickItem { key: idx, name: g.name.clone(), note: t("Game sign"), model: Some(m), picture: None });
    }
    let thumb_fn = |m: &str| thumbs.get(m);

    let mut settled = true;
    for (edge, name) in roads {
        let mut signs = net.signs(edge, node);
        let mut remove = None;
        ui.label(egui::RichText::new(name).small());
        for (k, sign) in signs.iter_mut().enumerate() {
            let title = preset_name(&sign.model)
                .map(t)
                .or_else(|| net.custom_signs.iter().find(|c| c.model.eq_ignore_ascii_case(&sign.model)).map(|c| c.name.clone()))
                .unwrap_or_else(|| sign.model.rsplit(['\\', '/']).next().unwrap_or(&sign.model).to_string());
            let norm = dz_core::objects::ObjectStore::normalize_path(&sign.model);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                if let Some(tid) = thumbs.get(&norm) {
                    let r = ui.image((tid, vec2(22.0, 22.0)));
                    r.on_hover_ui_at_pointer(|ui| {
                        ui.image((tid, vec2(160.0, 160.0)));
                        ui.label(&title);
                    });
                }
                ui.label(&title);
                if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() {
                    remove = Some(k);
                }
            });
            for (label, value, range) in [(t("Before the line"), &mut sign.back, 0.0..=300.0), (t("Beside the road"), &mut sign.out, -2.0..=15.0), (t("Turn"), &mut sign.turn, -180.0..=180.0)] {
                row(ui, &format!("        {label}"), |ui| {
                    let r = ui.add(crate::theme::ValueField::new(value, range));
                    settled &= !r.dragged() && !r.has_focus();
                });
            }
            row(ui, &format!("        {}", t("On the left")), |ui| {
                ui.checkbox(&mut sign.left, "");
            });
        }
        let mut add: Option<String> = None;
        let mut remember: Option<road_net::CustomSign> = None;
        row(ui, &format!("    {}", t("Add a sign")), |ui| {
            let w = ui.available_width();
            let mut chosen = usize::MAX;
            if crate::theme::search_pick(ui, ("net_sign_add", edge, node), &mut chosen, Some((usize::MAX, t("Choose..."))), &items, &thumb_fn, w) {
                if let Some(m) = models.get(chosen) {
                    add = Some(m.clone());
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_space(12.0);
            if ui.small_button(t("From work drive file...")).on_hover_text(t("Pick any .p3d sign model from the work drive and add it to the list.")).clicked() {
                let mut dlg = rfd::FileDialog::new().add_filter("P3D", &["p3d"]);
                if root.is_dir() {
                    let signs_dir = root.join("dz\\structures\\signs\\traffic");
                    dlg = dlg.set_directory(if signs_dir.is_dir() { signs_dir } else { root.to_path_buf() });
                }
                if let Some(file) = dlg.pick_file() {
                    if let Some(s) = road_net::signs::sign_from_file(root, &file) {
                        add = Some(s.model.clone());
                        remember = Some(road_net::CustomSign { name: s.name, model: s.model });
                    }
                }
            }
            if ui.add_enabled(picked.is_some(), egui::Button::new(t("Selected model")).small()).on_hover_text(t("The model chosen in the Content Browser")).clicked() {
                if let Some(m) = picked.clone() {
                    let norm = dz_core::objects::ObjectStore::normalize_path(&m);
                    add = Some(norm.clone());
                    let stem = norm.rsplit(['\\', '/']).next().unwrap_or(&norm).trim_end_matches(".p3d").to_string();
                    remember = Some(road_net::CustomSign { name: stem, model: norm });
                }
            }
        });
        if let Some(k) = remove {
            signs.remove(k);
        }
        if let Some(m) = add {
            signs.push(road_net::RoadSign::new(&m));
        }
        let add_custom = remember.filter(|c| !net.custom_signs.iter().any(|x| x.model.eq_ignore_ascii_case(&c.model)) && preset_name(&c.model).is_none());
        if signs != net.signs(edge, node) || add_custom.is_some() {
            if tool.mark_before.is_none() {
                tool.mark_before = Some(net.clone());
            }
            if let Some(c) = add_custom {
                net.custom_signs.push(c);
            }
            net.set_signs(edge, node, signs);
        }
    }
    settle(net, history, &mut tool.mark_before, settled, "Road signs");
    open_catalog
}

/// A choice of one of `list` (id and name), kept by its id; `usual` is offered for none of them.
fn choice(ui: &mut egui::Ui, salt: &str, label: &str, value: &mut String, usual: bool, list: &[(&str, &str)]) {
    row(ui, label, |ui| {
        let w = ui.available_width();
        let name = |id: &str| list.iter().find(|x| x.0 == id).map_or_else(|| t("As usual"), |x| t(x.1));
        egui::ComboBox::from_id_salt(salt).selected_text(name(value)).width(w).truncate().show_ui(ui, |ui| {
            if usual {
                ui.selectable_value(value, String::new(), t("As usual"));
            }
            for (id, n) in list {
                ui.selectable_value(value, id.to_string(), t(n));
            }
        });
    });
}

/// Whether road `edge` lies on the ground, on a bridge or in a tunnel, and how those are built.
/// Returns `Some(trigger_enabled)` when tunnel settings changed so the mission's underground
/// triggers can be synced (or warned about when there is no mission).
/// `kits` are the kits a bridge may take (file, name, kept in the project already), and
/// `pictures` the project's files, which a kit of the library is copied into when it is taken;
/// `open_kit` asks for the kit window (with the library kit to change, if any).
#[allow(clippy::too_many_arguments)]
/// The Kind list of a bridge, tunnel or railway track (`of`): its built-in kinds (the one it is,
/// `builtin`, unless it is made of a kit), the kits of one's own models made for it and a new
/// kit. Gives the kind chosen.
#[allow(clippy::too_many_arguments)]
fn kind_list(ui: &mut egui::Ui, salt: &str, current: &str, builtin: &str, kinds: &[(&str, &str)], kits: &[(String, road_net::kit::Manifest, bool)], of: &'static str, open_kit: &mut Option<(Option<String>, &'static str)>) -> Option<String> {
    use road_net::kit;
    let own = kit::name_in(current);
    let kits: Vec<_> = kits.iter().filter(|k| k.1.kind() == of).collect();
    let shown = match own {
        Some(f) => kits.iter().find(|k| k.0 == f).map_or_else(|| dz_core::pictures::shown_name(f), |k| k.1.name.clone()),
        None => t(kinds.iter().find(|k| k.0 == builtin).map_or(kinds[0].1, |k| k.1)),
    };
    let new = crate::kits_ui::new_kit(of);
    let mut chosen: Option<String> = None;
    row(ui, &t("Kind"), |ui| {
        let w = ui.available_width();
        egui::ComboBox::from_id_salt(salt).selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
            for (id, name) in kinds {
                if ui.selectable_label(own.is_none() && builtin == *id, t(name)).clicked() {
                    chosen = Some(id.to_string());
                }
            }
            if !kits.is_empty() {
                ui.separator();
                ui.weak(t("Kits of your own models"));
                for (file, m, kept) in &kits {
                    let label = if *kept { m.name.clone() } else { tf("{0} (library)", &[&m.name]) };
                    if ui.selectable_label(own == Some(file.as_str()), label).clicked() {
                        chosen = Some(format!("{}{file}", kit::PREFIX));
                    }
                }
            }
            ui.separator();
            if ui.selectable_label(false, format!("+ {new}")).clicked() {
                *open_kit = Some((None, of));
            }
        });
    });
    if let Some(f) = own {
        hint(ui, &match of {
            "tunnel" => t("Made of the parts of the kit: its tubes are laid through the hill, its portals stand at both ends."),
            "track" => t("Made of the parts of the kit: its tracks are laid along the railway, its crossing where roads cross it, its buffer stops at free ends."),
            _ => t("Made of the parts of the kit: its spans are laid along the road, piers stand where they meet."),
        });
        let in_library = crate::kits_ui::library_dir().join(f).is_file();
        ui.horizontal_wrapped(|ui| {
            if in_library && ui.button(t("Edit the kit...")).clicked() {
                *open_kit = Some((Some(f.to_string()), of));
            }
            if ui.button(format!("+ {new}")).clicked() {
                *open_kit = Some((None, of));
            }
        });
    }
    chosen.filter(|k| k != current)
}

/// Takes the kit a kind names into the project from the library, unless it is there: whether
/// the project has it.
fn kit_taken(kind: &str, pictures: &mut dz_core::pictures::Pictures) -> bool {
    use road_net::kit;
    match kit::name_in(kind) {
        Some(f) => kit::take_from_library(pictures, &crate::kits_ui::library_dir(), f).is_ok() || pictures.contains_key(f),
        None => true,
    }
}

#[allow(clippy::too_many_arguments)]
fn built_rows(ui: &mut egui::Ui, net: &mut RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, edge: u64, kits: &[(String, road_net::kit::Manifest, bool)], pictures: &mut dz_core::pictures::Pictures, open_kit: &mut Option<(Option<String>, &'static str)>) -> Option<bool> {
    use road_net::{bridge, kit, tunnel};
    let Some((mut b, mut u)) = net.edge(edge).map(|e| (e.bridge.clone(), e.tunnel.clone())) else { return None };
    let prev_tunnel = u.clone();
    let materials: Vec<(&str, &str)> = structure::MATERIALS.iter().map(|m| (m.id, m.name)).collect();
    let mut settled = true;
    let mut number = |ui: &mut egui::Ui, label: String, tip: String, value: &mut f32, range: std::ops::RangeInclusive<f32>| {
        row(ui, &label, |ui| {
            let r = ui.add(crate::theme::ValueField::new(value, range)).on_hover_text(tip);
            settled &= !r.dragged() && !r.has_focus();
        });
    };
    let mut way = if b.is_some() { "bridge" } else if u.is_some() { "tunnel" } else { "ground" }.to_string();
    choice(ui, "net_built", &t("The road runs"), &mut way, false, &[("ground", "On the ground"), ("bridge", "On a bridge"), ("tunnel", "Through a tunnel")]);
    match way.as_str() {
        "bridge" => (b, u) = (b.or_else(|| Some(bridge::Bridge::default())), None),
        "tunnel" => (b, u) = (None, u.or_else(|| Some(tunnel::Tunnel::default()))),
        _ => (b, u) = (None, None),
    }
    if let Some(b) = &mut b {
        let kinds: Vec<(&str, &str)> = bridge::KINDS.iter().map(|k| (k.id, k.name)).collect();
        if let Some(k) = kind_list(ui, "net_bridge_kind", &b.kind, bridge::kind(&b.kind).id, &kinds, kits, "bridge", open_kit) {
            if kit_taken(&k, pictures) {
                *b = bridge::Bridge { kind: k.clone(), rise: b.rise, walk: b.walk, ..bridge::Bridge::new(&k) };
            }
        }
        if kit::name_in(&b.kind).is_none() {
            choice(ui, "net_bridge_material", &t("Material"), &mut b.material, true, &materials);
            choice(ui, "net_bridge_rail", &t("Railing"), &mut b.rail, true, bridge::RAILS);
            number(ui, t("Between piers"), t("Metres from pier to pier."), &mut b.span, 4.0..=80.0);
        }
        // A kit with towers hangs from cables between them.
        let hanging = kit::name_in(&b.kind).is_some_and(|f| kits.iter().any(|(file, m, _)| file == f && m.suspended()));
        if hanging {
            number(ui, t("Pylons at"), t("Where the two pylons stand, in hundredths of the bridge's length from each end. The cables hang between them and go down to blocks past both ends. Looks right on a straight road."), &mut b.towers, 2.0..=45.0);
            choice(ui, "net_bridge_cables", &t("Cables"), &mut b.material, true, &materials);
        }
        number(ui, t("Rise"), t("How much higher than its ends the middle of the bridge is, in metres: for a road over another road."), &mut b.rise, 0.0..=30.0);
        number(ui, t("Walkways"), t("Metres added on each side of the road."), &mut b.walk, 0.0..=8.0);
        let own_kit = kit::name_in(&b.kind).is_some();
        if !own_kit {
            number(ui, t("Solid below"), t("Where there is less room than this under the bridge, in metres, it is filled with a wall."), &mut b.solid, 0.2..=12.0);
        }
        row(ui, &t("Surface of its own"), |ui| {
            let tip = if own_kit { t("The road surface of the kit's models instead of the road's own.") } else { t("Planks, stone or concrete instead of the road's own surface.") };
            ui.checkbox(&mut b.bare, "").on_hover_text(tip);
        });
    }
    if let Some(u) = &mut u {
        let kinds: Vec<(&str, &str)> = tunnel::KINDS.iter().map(|k| (k.id, k.name)).collect();
        if let Some(k) = kind_list(ui, "net_tunnel_kind", &u.kind, tunnel::kind(&u.kind).id, &kinds, kits, "tunnel", open_kit) {
            match kit::name_in(&k) {
                Some(f) => {
                    if let Some(m) = kit_taken(&k, pictures).then(|| pictures.get(f).and_then(|b| kit::Kit::manifest(b).ok())).flatten() {
                        u.take_kit(f, &m);
                    }
                }
                None => {
                    u.kind = k;
                    u.shape.clear();
                }
            }
        }
        let own = kit::name_in(&u.kind).is_some();
        if !own {
            choice(ui, "net_tunnel_material", &t("Walls"), &mut u.material, true, &materials);
        }
        choice(ui, "net_tunnel_portal", &t("Entrance"), &mut u.portal, false, tunnel::PORTALS);
        choice(ui, "net_tunnel_portal_material", &t("Entrance material"), &mut u.portal_material, true, &materials);
        if !own {
            number(ui, t("Height"), t("Metres over the road."), &mut u.height, 2.2..=20.0);
        }
        number(ui, t("Walkways"), t("Metres added on each side of the road."), &mut u.walk, 0.0..=8.0);
        number(ui, t("Dip"), t("How much lower than its ends the middle of the tunnel is, in metres."), &mut u.dip, 0.0..=40.0);
        if !own {
            number(ui, t("Lamps every"), t("Metres between lamps; 0 for none."), &mut u.lamps, 0.0..=100.0);
        }
        row(ui, &t("Dug into the slope"), |ui| {
            ui.checkbox(&mut u.cutting, "").on_hover_text(t("The road goes into the hill between walls, and the tunnel begins where there is enough earth over it. Without it the tunnel is as long as the road."));
        });
        row(ui, &t("Underground trigger"), |ui| {
            ui.checkbox(&mut u.underground_trigger, "").on_hover_text(t("Adds underground triggers to the project's mission (cfgundergroundtriggers.json) so the tunnel is dark inside."));
        });
        hint(ui, &t("Put the ends of the road at the foot of the hill, on both sides. The terrain holes it needs are made by themselves."));
    }
    let tunnel_changed = prev_tunnel != u;
    let trigger_turned_on = u.as_ref().is_some_and(|t| t.underground_trigger) && !prev_tunnel.as_ref().is_some_and(|t| t.underground_trigger);
    if net.edge(edge).is_some_and(|e| (&e.bridge, &e.tunnel) != (&b, &u)) {
        if before.is_none() {
            *before = Some(net.clone());
        }
        net.set_built(edge, b, u);
    }
    settle(net, history, before, settled, "Bridge or tunnel");
    tunnel_changed.then_some(trigger_turned_on)
}

/// Customization controls for generated railway tracks (`Rail_Track*` families): the track the
/// editor makes, or a track kit of one's own models.
#[allow(clippy::too_many_arguments)]
fn rail_rows(ui: &mut egui::Ui, net: &mut RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, parts: &[u64], edge: u64, kits: &[(String, road_net::kit::Manifest, bool)], pictures: &mut dz_core::pictures::Pictures, open_kit: &mut Option<(Option<String>, &'static str)>) {
    use road_net::rail;
    let Some(e) = net.edge(edge) else { return };
    let defaults = rail::Rail::for_family(&e.family);
    let mut cfg = e.rail.clone().unwrap_or_else(|| defaults.clone());
    let orig = cfg.clone();
    let has_custom = e.rail.is_some();
    let mut settled = true;
    let mut number = |ui: &mut egui::Ui, label: String, tip: String, value: &mut f32, range: std::ops::RangeInclusive<f32>| {
        row(ui, &label, |ui| {
            let r = ui.add(crate::theme::ValueField::new(value, range).suffix(" m")).on_hover_text(tip);
            settled &= !r.dragged() && !r.has_focus();
        });
    };

    ui.add_space(4.0);
    ui.label(egui::RichText::new(t("Railway track")).small().color(theme::pal().text_dim));
    let made = [("", "Made by the editor")];
    if let Some(k) = kind_list(ui, "net_rail_kit", &cfg.kit, "", &made, kits, "track", open_kit) {
        if kit_taken(&k, pictures) {
            cfg.kit = k;
        }
    }
    if cfg.kit.is_empty() {
        choice(ui, "net_rail_ballast", &t("Ballast"), &mut cfg.ballast, false, rail::BALLASTS);
        choice(ui, "net_rail_sleepers", &t("Sleepers"), &mut cfg.sleepers, false, rail::SLEEPERS);
        choice(ui, "net_rail_finish", &t("Rails"), &mut cfg.rails, false, rail::RAIL_FINISHES);
        number(ui, t("Track gauge"), t("Distance between the two rails, in metres (1.50 m standard, 0.80 m narrow)."), &mut cfg.gauge, 0.60..=2.00);
        if cfg.ballast != "none" {
            number(ui, t("Ballast height"), t("Height of the ballast embankment above ground, in metres."), &mut cfg.ballast_height, 0.0..=0.80);
            number(ui, t("Ballast width"), t("Total width of the ballast embankment at its base, in metres."), &mut cfg.ballast_width, 1.6..=8.0);
        }
        if cfg.sleepers != "none" {
            number(ui, t("Sleeper spacing"), t("Distance between consecutive sleepers along the track, in metres."), &mut cfg.sleeper_spacing, 0.45..=1.40);
        }
    }
    row(ui, &t("Buffer stops"), |ui| {
        ui.checkbox(&mut cfg.buffer_stop, "").on_hover_text(t("Places a 3D steel-and-timber buffer stop at free dead ends of this track."));
    });

    let mut reset = false;
    if has_custom && ui.small_button(t("Reset track defaults")).clicked() {
        reset = true;
    }

    if reset {
        let prev = net.clone();
        for &id in parts {
            if net.edge(id).is_some_and(|e| rail::is_rail(&e.family)) {
                net.set_rail(id, None);
            }
        }
        history.push(t("Railway track"), Change::RoadNet(prev));
    } else if cfg != orig {
        if before.is_none() {
            *before = Some(net.clone());
        }
        let val = if cfg == defaults { None } else { Some(cfg) };
        for &id in parts {
            if net.edge(id).is_some_and(|e| rail::is_rail(&e.family)) {
                net.set_rail(id, val.clone());
            }
        }
    }
    settle(net, history, before, settled, "Railway track");
}

#[derive(Clone, PartialEq, Eq)]
enum EntryLineChoice {
    Builtin(dz_core::road_net::Marking),
    Custom(String),
}

fn entry_thumb_key(m: dz_core::road_net::Marking) -> &'static str {
    use dz_core::road_net::Marking as M;
    match m {
        M::None => "entry:none",
        M::Stop => "entry:stop",
        M::GiveWayTriangles => "entry:triangles",
        M::GiveWayBlocks => "entry:blocks",
    }
}

/// Scans game road decals on `root` once and caches them in `tool`.
pub fn ensure_game_decals<'a>(tool: &'a mut NetTool, root: &std::path::Path) -> &'a [road_net::marks::GameDecal] {
    let needs = tool.game_decals.as_ref().is_none_or(|(p, _)| p != root);
    if needs {
        let list = if root.is_dir() { road_net::marks::scan_game_decals(root) } else { Vec::new() };
        tool.game_decals = Some((root.to_path_buf(), list));
    }
    tool.game_decals.as_ref().map_or(&[], |(_, v)| v.as_slice())
}

/// Renders and caches a 64×64 preview thumbnail for a road marking, decal, texture or entry line.
pub fn thumb_for(tool: &mut NetTool, ctx: &egui::Context, root: &std::path::Path, pictures: &dz_core::pictures::Pictures, key: &str) -> Option<egui::TextureId> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cache_key = trimmed.to_ascii_lowercase();
    if let Some(entry) = tool.mark_thumbs.get(&cache_key) {
        return entry.as_ref().map(|h| h.id());
    }
    let img: Option<road_net::junction::Image> = if let Some(id) = trimmed.strip_prefix("builtin:") {
        Some(road_net::marks::preview_builtin(id))
    } else if let Some(kind) = trimmed.strip_prefix("entry:") {
        use dz_core::road_net::Marking as M;
        let m = match kind {
            "stop" => M::Stop,
            "triangles" => M::GiveWayTriangles,
            "blocks" => M::GiveWayBlocks,
            _ => M::None,
        };
        Some(road_net::marks::preview_entry_line(m))
    } else {
        let decoded = if let Some(pname) = dz_core::pictures::name_in(trimmed) {
            pictures.get(pname).and_then(|b| dz_core::pictures::decode(pname, b))
        } else {
            let given = std::path::Path::new(trimmed);
            let rel = trimmed.trim_start_matches(['\\', '/']);
            let path = if given.is_absolute() { given.to_path_buf() } else { root.join(rel) };
            let candidate = if path.is_file() { path } else { path.with_extension("paa") };
            std::fs::read(&candidate).ok().and_then(|b| dz_core::pictures::decode(&candidate.to_string_lossy(), &b))
        };
        decoded.map(|rgba| {
            const N: u32 = 64;
            let (w, h) = (rgba.width().max(1), rgba.height().max(1));
            let scale = (N as f32 - 6.0) / w.max(h) as f32;
            let (dw, dh) = (((w as f32 * scale).round() as u32).clamp(2, N), ((h as f32 * scale).round() as u32).clamp(2, N));
            let small = image::imageops::resize(&rgba, dw, dh, image::imageops::FilterType::Triangle);
            let bg = [52u8, 55, 60, 255];
            let mut out = vec![0u8; (N * N * 4) as usize];
            for px in out.chunks_exact_mut(4) {
                px.copy_from_slice(&bg);
            }
            let (ox, oy) = ((N - dw) / 2, (N - dh) / 2);
            for y in 0..dh {
                for x in 0..dw {
                    let s = small.get_pixel(x, y).0;
                    let a = s[3] as f32 / 255.0;
                    let dst = &mut out[(((oy + y) * N + (ox + x)) * 4) as usize..][..4];
                    for k in 0..3 {
                        dst[k] = (dst[k] as f32 * (1.0 - a) + s[k] as f32 * a) as u8;
                    }
                    dst[3] = 255;
                }
            }
            road_net::junction::Image { width: N, height: N, rgba: out }
        })
    };
    let handle = img.map(|im| {
        let color = egui::ColorImage::from_rgba_unmultiplied([im.width as usize, im.height as usize], &im.rgba);
        ctx.load_texture(format!("road_mark_thumb_{cache_key}"), color, egui::TextureOptions::LINEAR)
    });
    let id = handle.as_ref().map(|h| h.id());
    tool.mark_thumbs.insert(cache_key, handle);
    id
}

/// The markings painted along road `edge` (`length` m long, `half` its half width): where each
/// lies and how big it is, and a visual picker to add built-in markings, custom decals from the
/// Road catalog, existing game decals on the work drive, or a picture of one's own.
/// Returns `true` when the user asks to open the Road catalog.
#[allow(clippy::too_many_arguments)]
fn mark_rows(ui: &mut egui::Ui, tool: &mut NetTool, root: &std::path::Path, net: &mut RoadNet, history: &mut dz_core::edit::History, edge: u64, length: f32, half: f32, pictures: &mut dz_core::pictures::Pictures, status: &mut String) -> bool {
    use road_net::marks::{kind, KINDS};
    let Some(mut marks) = net.edge(edge).map(|e| e.marks.clone()) else { return false };
    let mut open_catalog = false;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(t("Markings on the road")).small().color(theme::pal().text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(t("Road catalog...")).on_hover_text(t("Manage custom road decals and markings in the Road catalog.")).clicked() {
                open_catalog = true;
            }
        });
    });
    let mut remove = None;
    let mut settled = true;
    for (k, m) in marks.iter_mut().enumerate() {
        let title = kind(&m.kind)
            .map(|k| t(k.name))
            .or_else(|| net.custom_markings.iter().find(|c| c.source == m.kind).map(|c| c.name.clone()))
            .unwrap_or_else(|| dz_core::pictures::shown_name(&m.kind));
        let thumb_key = if kind(&m.kind).is_some() { format!("builtin:{}", m.kind) } else { m.kind.clone() };
        let tex = thumb_for(tool, ui.ctx(), root, pictures, &thumb_key);
        ui.horizontal(|ui| {
            if let Some(id) = tex {
                ui.image((id, vec2(22.0, 22.0)));
            }
            ui.label(title);
            if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() {
                remove = Some(k);
            }
        });
        for (label, value, range) in [
            (t("Along the road"), &mut m.along, 0.0..=length.max(1.0)),
            (t("From the middle"), &mut m.across, -2.0 * half..=2.0 * half),
            (t("Angle"), &mut m.angle, -180.0..=180.0),
            (t("Width (0: the road)"), &mut m.width, 0.0..=40.0),
            (t("Length"), &mut m.length, 0.1..=200.0),
        ] {
            row(ui, &format!("    {label}"), |ui| {
                let r = ui.add(crate::theme::ValueField::new(value, range));
                settled &= !r.dragged() && !r.has_focus();
            });
        }
    }
    let mut add: Option<road_net::RoadMark> = None;
    // New markings come in the middle of the road.
    let new = |kind: &str, width: f32, size: f32, across: f32| road_net::RoadMark { kind: kind.to_string(), along: length * 0.5, across, angle: 0.0, width, length: size };

    // Build visual picker items: built-in markings, custom decals from Road catalog, and existing game decals on P:\.
    let game_decals = ensure_game_decals(tool, root).to_vec();
    let custom_markings = net.custom_markings.clone();
    let mut items: Vec<crate::theme::PickItem<usize>> = Vec::new();
    let mut actions: Vec<road_net::RoadMark> = Vec::new();
    for k in KINDS {
        let tex = thumb_for(tool, ui.ctx(), root, pictures, &format!("builtin:{}", k.id));
        let across = if k.id.starts_with("arrow") { half * 0.5 } else { 0.0 };
        let idx = actions.len();
        actions.push(new(k.id, k.width, k.length, across));
        items.push(crate::theme::PickItem { key: idx, name: t(k.name), note: t("Built-in"), model: None, picture: tex });
    }
    for c in &custom_markings {
        let tex = thumb_for(tool, ui.ctx(), root, pictures, &c.source);
        let idx = actions.len();
        actions.push(new(&c.source, c.width, c.length, 0.0));
        items.push(crate::theme::PickItem { key: idx, name: c.name.clone(), note: format!("{} · {:.1}×{:.1} m", t("Custom decal"), c.width, c.length), model: None, picture: tex });
    }
    for d in &game_decals {
        let tex = thumb_for(tool, ui.ctx(), root, pictures, &d.texture);
        let idx = actions.len();
        actions.push(new(&d.texture, d.width, d.length, 0.0));
        items.push(crate::theme::PickItem { key: idx, name: d.name.clone(), note: format!("{} · {:.1}×{:.1} m", t("Game decal"), d.width, d.length), model: None, picture: tex });
    }
    row(ui, &t("Add a marking"), |ui| {
        let w = ui.available_width();
        let mut chosen = usize::MAX;
        if crate::theme::search_pick(ui, ("net_mark_add", edge), &mut chosen, Some((usize::MAX, t("Choose..."))), &items, &|_| None, w) {
            if let Some(m) = actions.get(chosen) {
                add = Some(m.clone());
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(t("From work drive file...")).on_hover_text(t("Pick an existing .p3d decal or .paa/.tga/.png texture from the work drive.")).clicked() {
            let mut dlg = rfd::FileDialog::new().add_filter(t("Decals and textures"), &["p3d", "paa", "png", "tga", "jpg", "jpeg", "bmp"]);
            if root.is_dir() {
                let decals_dir = root.join("dz\\structures\\roads\\decals");
                dlg = dlg.set_directory(if decals_dir.is_dir() { decals_dir } else { root.to_path_buf() });
            }
            if let Some(file) = dlg.pick_file() {
                if let Some(d) = road_net::marks::decal_from_file(root, &file) {
                    add = Some(new(&d.texture, d.width, d.length, 0.0));
                } else {
                    *status = t("Could not read a texture from that file");
                }
            }
        }
        if ui.small_button(t("Picture of one's own...")).clicked() {
            if let Some(file) = rfd::FileDialog::new().add_filter(t("Pictures"), &dz_core::pictures::EXTENSIONS).pick_file() {
                match dz_core::pictures::import(pictures, &file) {
                    Ok(kind) => {
                        let (w, h) = dz_core::pictures::name_in(&kind).and_then(|n| dz_core::pictures::decode(n, pictures.get(n)?)).map_or((1, 1), |i| i.dimensions());
                        add = Some(new(&kind, 2.0, 2.0 * h as f32 / w.max(1) as f32, 0.0));
                    }
                    Err(e) => *status = format!("{e:#}"),
                }
            }
        }
    });
    if let Some(k) = remove {
        marks.remove(k);
    }
    if let Some(m) = add {
        marks.push(m);
    }
    if net.edge(edge).is_some_and(|e| e.marks != marks) {
        if tool.mark_before.is_none() {
            tool.mark_before = Some(net.clone());
        }
        if let Some(e) = net.edges.iter_mut().find(|e| e.id == edge) {
            e.marks = marks;
        }
    }
    settle(net, history, &mut tool.mark_before, settled, "Road markings");
    open_catalog
}

fn marking_name(m: dz_core::road_net::Marking) -> String {
    use dz_core::road_net::Marking as M;
    t(match m {
        M::None => "No line",
        M::Stop => "Stop line (P-12)",
        M::GiveWayTriangles => "Give way, triangles (P-13)",
        M::GiveWayBlocks => "Give way, blocks (P-14)",
    })
}

/// The way from a point, as on a compass (x east, z north).
fn compass(dx: f32, dz: f32) -> String {
    const WAYS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let a = dx.atan2(dz).to_degrees().rem_euclid(360.0);
    WAYS[((a + 22.5) / 45.0) as usize % 8].to_string()
}

/// The switch between the classic roads of game parts and generated roads.
pub fn system_switch(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 4 }).show(ui, |ui| {
        egui::Frame::new()
            .fill(pal.plate)
            .stroke(egui::Stroke::new(1.0_f32, pal.plate_edge))
            .corner_radius(theme::round().widget)
            .inner_margin(egui::Margin::same(2))
            .show(ui, |ui| {
                ui.columns(2, |cols| {
                    for (idx, (s, name, tip)) in [
                        (RoadSystem::Classic, "Classic roads", "Roads laid from the game's road parts, as Terrain Builder lays them."),
                        (RoadSystem::Generated, "Generated roads", "Roads made of models the editor generates: any curve, junctions at any angle. Experimental."),
                    ].into_iter().enumerate() {
                        let on = app.net.system == s;
                        let w = cols[idx].available_width();
                        let b = egui::Button::new(egui::RichText::new(t(name)).size(11.5).color(if on { pal.toggle_on_text } else { pal.text }))
                            .fill(if on { pal.toggle_on } else { Color32::TRANSPARENT })
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(theme::round().row)
                            .min_size(vec2(w, 22.0));
                        if cols[idx].add(b).on_hover_text(t(tip)).clicked() {
                            app.net.system = s;
                            app.line.points.clear();
                        }
                    }
                });
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_of_decks_are_the_same_as_when_all_points_are_looked_through() {
        let lines: Vec<(u64, Vec<[f32; 3]>)> = (0..12u64).map(|e| (e, (0..40).map(|k| {
            let (e, k) = (e as f32, k as f32);
            [e * 3.1 - 9.0 + k * 0.7, 10.0 * e + k, k * 0.9 - 15.0 + e * 0.3]
        }).collect())).collect();
        let decks = DeckLines::of(lines.clone());
        let mut hits = 0;
        for k in 0..6000 {
            let p = [(k % 100) as f32 * 0.61 - 15.0, (k / 100) as f32 * 0.83 - 20.0];
            for edge in [None, Some(k as u64 % 14)] {
                let far = |q: &[f32; 3]| (q[0] - p[0]).hypot(q[2] - p[1]);
                let near = lines.iter().filter(|d| edge.is_none_or(|e| e == d.0)).flat_map(|d| &d.1).min_by(|a, b| far(a).total_cmp(&far(b)));
                let all = near.filter(|q| far(q) < if edge.is_some() { 30.0 } else { 1.0 });
                let found = decks.height(edge, p);
                assert_eq!(found.is_some(), all.is_some(), "{edge:?} {p:?}");
                // Of two points as near as each other either will do.
                if let (Some(h), Some(q)) = (found, all) {
                    hits += 1;
                    assert!(h == q[1] || lines.iter().flat_map(|d| &d.1).any(|x| x[1] == h && (far(x) - far(q)).abs() < 1e-4));
                }
            }
        }
        assert!(hits > 1000);
        assert!(decks.has(3) && !decks.has(12));
    }
}
