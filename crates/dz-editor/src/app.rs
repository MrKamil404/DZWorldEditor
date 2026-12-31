//! Editor state, background tasks and file handling.
use crate::camera::Camera;
use crate::i18n::{t, tf};
use crate::models::{self, ModelLoader, Thumbnails};
use crate::render::{Renderer, Shading, TerrainLod};
use crate::settings::{data_dir, Settings};
use crate::theme;
use crate::updater::Updater;
use crate::viewport::ViewCache;
use dz_core::assets::AssetIndex;
use dz_core::edit::{Change, History, MaskStroke, SculptStroke, SculptTool, Touched};
use dz_core::gen;
use dz_core::model_info::ModelDb;
use dz_core::objects::Obj;
use dz_core::project::{self, SaveParts};
use dz_core::terrain::Rect;
use dz_core::shapes::{MapShape, ShapeKind, ShapeLayer};
use dz_core::world::{World, WorldMeta};
use dz_core::Job;
use eframe::egui;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Select,
    Landscape,
    Paint,
    Place,
    /// Forests painted with a brush, and the forest generators of the map.
    Forest,
    Lines,
    Generate,
    Shapes,
    KeyPoints,
    Satellite,
    /// The server mission: economy, spawns, territories and the rest.
    Mission,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShapeTool {
    Edit,
    Polygon,
    Polyline,
    Point,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectedWhole {
    Route(u64),
    Generator(u64),
    /// A generated road. It has no objects, so the selection is empty.
    NetRoad(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShapeAxis {
    X,
    Y,
    Z,
    Plane,
}

#[derive(Clone, Debug)]
pub struct ShapeGizmoDrag {
    pub axis: ShapeAxis,
    pub start_mouse: egui::Pos2,
    pub screen_dir: egui::Vec2,
    pub screen_scale: f32,
    pub start_ground: Option<[f32; 2]>,
    pub whole: bool,
    pub pivot: [f32; 3],
}

pub struct ShapePanel {
    pub tool: ShapeTool,
    /// Vertices of the shape being drawn.
    pub points: Vec<[f32; 2]>,
    /// Optional 3D heights of the shape being drawn (used when `snap_to_ground` is off).
    pub draw_heights: Vec<f32>,
    /// When true, newly placed shapes cling to the terrain; when false, they use `draw_offset`
    /// and can be sunk underground right away.
    pub snap_to_ground: bool,
    /// Height offset relative to terrain (metres) when placing points with `snap_to_ground` off.
    pub draw_offset: f32,
    /// When true, newly drawn polygons and polylines become smooth Catmull-Rom splines.
    pub draw_spline: bool,
    /// Samples per control segment for newly drawn or converted splines (`2..=24`).
    pub spline_steps: u8,
    /// (layer, shape)
    pub selection: BTreeSet<(usize, usize)>,
    /// Selected vertex indices of the single selected shape (supports multi-select & select-all).
    pub vertices: BTreeSet<usize>,
    /// Corners of the selection box being dragged, and whether it adds to the selection.
    pub boxing: Option<(egui::Pos2, egui::Pos2, bool)>,
    /// Active 3D gizmo drag on selected shape vertices or whole shapes.
    pub gizmo_drag: Option<ShapeGizmoDrag>,
    /// Active spline tangent handle drag: `(control_point_index, is_outgoing)`.
    pub handle_drag: Option<(usize, bool)>,
    /// Last ground point of a drag that moves whole shapes.
    pub move_from: Option<[f32; 2]>,
    /// State before the vertex drag in progress, for undo.
    pub drag_before: Option<Vec<ShapeLayer>>,
    pub keypoint: Option<usize>,
    /// Key points before the drag or edit in progress, for undo.
    pub keypoints_before: Option<Vec<dz_core::keypoints::KeyPoint>>,
    pub keypoint_filter: String,
    pub keypoint_moving: bool,
    /// Clicks on the map add key points.
    pub keypoint_adding: bool,
    /// Water courses from the terrain: how wet a place must be to start one, and the shortest
    /// kept, in metres.
    pub course_wetness: f32,
    pub course_length: f32,
}

impl Default for ShapePanel {
    fn default() -> Self {
        Self {
            keypoint: None,
            keypoints_before: None,
            keypoint_filter: String::new(),
            keypoint_moving: false,
            keypoint_adding: false,
            tool: ShapeTool::Edit,
            points: Vec::new(),
            draw_heights: Vec::new(),
            snap_to_ground: true,
            draw_offset: 0.0,
            draw_spline: false,
            spline_steps: 8,
            selection: BTreeSet::new(),
            vertices: BTreeSet::new(),
            boxing: None,
            gizmo_drag: None,
            handle_drag: None,
            move_from: None,
            drag_before: None,
            course_wetness: 0.62,
            course_length: 300.0,
        }
    }
}

pub enum ShapeAction {
    New,
    Active(usize),
    Visible(usize),
    Rename(usize, String),
    Delete(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gizmo {
    Move,
    Rotate,
    Scale,
    /// Arrows at the ends of the selection lay copies of it in a row.
    Copy,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    Perspective,
    Top,
    Split,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BottomTab {
    Content,
    Output,
    Build,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineAction {
    Road,
    Fence,
    Plain,
    Edit,
}

pub struct SculptSettings {
    pub tool: SculptTool,
    pub radius: f32,
    pub falloff: f32,
    pub strength: f32,
    pub shape: dz_core::edit::BrushShape,
    pub noise: f32,
    /// One of the user's brush pictures in place of the shape.
    pub picture: Option<String>,
    pub spray: bool,
    pub spray_density: f32,
    /// The height copied from the map for the set height brush.
    pub height: Option<f32>,
    /// How much the rain of the hydraulic erosion brush digs and lays down.
    pub erode: f32,
    pub deposit: f32,
    /// Degrees of slope the thermal erosion brush leaves alone.
    pub talus: f32,
    /// Terrain grid resize controls.
    pub resize_size: u32,
    pub resize_smooth: bool,
    pub resize_confirm: bool,
    /// Metres the whole terrain is raised or lowered by.
    pub level_by: f32,
}

pub struct PaintSettings {
    pub layer: usize,
    pub radius: f32,
    pub scatter: f32,
    pub shape: dz_core::edit::BrushShape,
    /// One of the user's brush pictures in place of the shape.
    pub picture: Option<String>,
    pub spray: bool,
    pub spray_density: f32,
    /// Paint only over this surface.
    pub only_on: Option<usize>,
    /// Paint only on ground that meets these.
    pub conditions: dz_core::analysis::Conditions,
    /// The next click takes the surface under the cursor.
    pub picking: bool,
    /// Strokes go into a mask modifier, as those of the satellite brushes do, rather than
    /// straight onto the mask.
    pub into_modifier: bool,
    /// The modifier the strokes go into; a new one when it is gone.
    pub target: Option<u32>,
    /// Outline the texture tile under the brush and list its surfaces in the view.
    pub tile_debug: bool,
    /// The tile last shown, with the edit revision it was counted at.
    pub tile_debug_cache: Option<((u32, u32), u64, dz_core::mask_limit::TileInfo)>,
    /// Quick filter bar open above the surface layers list.
    pub layer_search_open: bool,
    pub layer_search: String,
    /// Ground conditions drawer expanded in the Paint panel.
    pub conditions_open: bool,
}

/// A brush that takes objects off the map. It lives in the Place tab; while it is on, the
/// button erases objects in place of placing objects.
#[derive(Clone, Debug)]
pub struct ObjectEraser {
    pub on: bool,
    /// The radius of the brush, in metres.
    pub radius: f32,
    /// The share of the objects under the brush that are taken away, 1 being all of them.
    /// Each object is weighed once a stroke, so a lower share thins the objects out.
    pub share: f32,
    /// Only objects of the model the stroke began on are taken away.
    pub same_model: bool,
    /// Objects of roads and generators stay.
    pub keep_owned: bool,
    /// Objects already weighed in this stroke.
    pub seen: std::collections::HashSet<u32>,
    /// The model the stroke takes away, with `same_model`.
    pub model: Option<u32>,
    /// Objects that belong to a road or a generator, gathered when the stroke begins.
    pub owned: Option<std::collections::HashSet<u32>>,
    /// On a map of the game: the brush hides the objects of the game on the server instead of
    /// taking objects away (and shows them again with the invert key).
    pub game: bool,
    /// The stroke going on hides objects of the game (`true`) or shows them again.
    pub game_stroke: Option<bool>,
}

impl Default for ObjectEraser {
    fn default() -> Self {
        Self { on: false, radius: 10.0, share: 1.0, same_model: false, keep_owned: true, seen: Default::default(), model: None, owned: None, game: false, game_stroke: None }
    }
}

/// A stroke of the surface brush that goes into a mask modifier.
pub struct MaskModStroke {
    pub id: u32,
    /// The modifiers before the stroke, for undo.
    pub before: Vec<dz_core::maskmod::MaskModifier>,
    /// Takes the modifier's pixels away instead of painting.
    pub erase: bool,
}

pub struct PlaceSettings {
    pub model: Option<String>,
    pub random_yaw: bool,
    pub scale_min: f32,
    pub scale_max: f32,
    pub align: bool,
    /// Paints objects with a brush instead of placing one per click.
    pub brush: bool,
    pub brush_radius: f32,
    /// Least distance between painted objects.
    pub brush_spacing: f32,
    /// Objects the brush puts in 100 m² of the zone it paints; 0 for as many as fit.
    pub brush_density: f32,
    /// The brush leaves out spots that other objects, such as buildings, stand on.
    pub brush_avoid: bool,
    /// Places models of this object preset instead of `model`.
    pub preset: Option<u64>,
    /// Places this prefab of the library instead of `model`.
    pub prefab: Option<u64>,
    /// Models selected together in the browser; one of them is placed at random when
    /// `model` is among them.
    pub pool: Vec<String>,
    pub auto_pad: bool,
    pub pad_falloff: f32,
    /// Extra ground levelled around an object, in metres.
    pub pad_margin: f32,
    /// New pads level the ground to the height of their object and follow it up and down.
    pub pad_follow: bool,
    /// Clicks in 3D place objects on top of other objects (roofs, floors, decks) instead of only terrain.
    pub snap_surface: bool,
    /// The turn in degrees objects get when they are not turned at random.
    pub yaw: f32,
    /// The object to place was turned by hand (Shift and drag in the view): every object, of a
    /// preset too, gets `yaw` instead of a random turn until Random rotation is ticked again.
    pub turned: bool,
    /// The brush leaves out ground steeper than this, in degrees; 90 for any.
    pub brush_max_slope: f32,
    /// The object eraser of the Place tab.
    pub eraser: ObjectEraser,
}

/// Interactive Base Point snapping state (`Shift+B` or Radial Menu).
#[derive(Clone, Debug)]
pub enum SnapBasePick {
    /// Step 1: user hovers over vertices/midpoints of the current selection to pick a source point.
    Picking {
        before: Vec<(u32, Obj)>,
        hover: Option<[f32; 3]>,
    },
    /// Step 2: user leads the chosen `base_pt` directly to any 3D snap target on the map.
    Moving {
        before: Vec<(u32, Obj)>,
        base_pt: [f32; 3],
    },
}

/// A turn of the object about to be placed, Shift held and the mouse moved sideways.
#[derive(Clone, Copy)]
pub struct PlaceTurn {
    /// Where the cursor was when Shift went down: the object stays there while it turns.
    pub at: egui::Pos2,
    /// `(turned, yaw)` of the Place tool before, given back when Esc calls the turn off.
    pub before: (bool, f32),
    /// The turn when the drag started.
    pub yaw0: f32,
    /// Virtual cursor `(seen, last real)`, slowed while the key for precise work is held.
    pub virt: (egui::Pos2, egui::Pos2),
}

pub struct LineSettings {
    pub points: Vec<[f32; 2]>,
    pub action: LineAction,
    pub family: String,
    pub grade: bool,
    pub fence_model: String,
    pub fence_spacing: f32,
    /// Search the route across the terrain, as Road Builder does.
    pub route: bool,
    pub routing: dayz_road_tool::document::RoutingSettings,
    pub rail_routing: dayz_road_tool::document::RoutingSettings,
    pub grade_width: f32,
    pub grade_falloff: f32,
    pub grading: dz_core::world::RoadGrading,
    /// Clicks add points to this end of the selected route: true for its start.
    pub extend: Option<bool>,
    /// A route lengthened at one end has only the new stretch fitted.
    pub extend_only: bool,
    pub selected_route: Option<usize>,
    pub selected_point: Option<usize>,
    /// Waypoints before the drag in progress.
    pub point_drag: Option<Vec<[f32; 2]>>,
    /// Waypoints before values were typed into the point list; they wait for Fit again.
    pub typed: Option<(usize, Vec<[f32; 2]>)>,
    /// Shape layer whose polygons the route must avoid.
    pub forbidden: Option<usize>,
    /// How clicks lay a road.
    pub draw: crate::road_draw::RoadDraw,
    /// The crossroad put into the selected route by a click on it.
    pub crossroad_model: String,
    /// The next click on the selected route puts the crossroad there.
    pub crossroad_armed: bool,
    /// The next click on the end of another road joins the selected route to it.
    pub join_armed: bool,
    /// Diameter of the centre line of roundabouts, in metres.
    pub roundabout_diameter: f32,
    /// Clicks place roundabouts instead of drawing roads.
    pub roundabout_armed: bool,
    /// Drawing live, the pieces laid up to the clicked points stay as they are while the road
    /// goes on; otherwise the whole road is fitted again with every new point.
    pub live_keep: bool,
    /// New roads are motorways: two carriageways along the drawn line.
    pub motorway: bool,
    pub motorway_family: String,
    pub motorway_make: dz_core::road_net::motorway::Make,
    pub motorway_routing: dayz_road_tool::document::RoutingSettings,
    /// The ring last worked out, round the origin: (road type, diameter, ring or why none).
    pub roundabout: Option<(String, f32, Result<dayz_road_tool::roundabout::Ring, String>)>,
}

pub struct NewProject {
    pub name: String,
    pub preset: usize,
    pub base: f32,
    pub folder: String,
    /// Made from a real place instead of flat ground.
    pub real: bool,
    pub place: Box<crate::real_terrain_ui::RealPlace>,
    pub layers_preset: dz_core::world::VanillaMap,
    pub config_preset: dz_core::world::VanillaMap,
}

impl NewProject {
    /// The name of the map in the game, which is that of the folder of the project too.
    pub fn map_id(&self) -> String {
        WorldMeta::new(&self.name, 1, 1.0).map_id
    }
    /// The folder the project will be in; none when it is not saved at once.
    pub fn dir(&self) -> Option<PathBuf> {
        let parent = self.folder.trim();
        (!parent.is_empty()).then(|| PathBuf::from(parent).join(self.map_id()))
    }
    /// Whether another project is in that folder, which the new one would write over.
    pub fn taken(&self) -> bool {
        self.dir().is_some_and(|d| project::is_project(&d))
    }
    /// The name nearest to the one chosen whose folder is free.
    pub fn free_name(&self) -> String {
        let free = dz_core::projects::free_dir(std::path::Path::new(self.folder.trim()), &self.map_id());
        free.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// (terrain vertices, cell size in metres)
pub const SIZE_PRESETS: [(u32, f32); 11] = [(1024, 5.0), (1024, 10.0), (2048, 2.5), (2048, 5.0), (2048, 6.25), (2048, 7.5), (4096, 2.5), (4096, 3.75), (8192, 1.875), (4096, 5.0), (8192, 2.5)];

pub type Finish = Box<dyn FnOnce(&mut App) + Send>;
/// What is done once the open project may go.
pub type Then = Box<dyn FnOnce(&mut App)>;

pub struct Task {
    pub title: String,
    pub job: Job,
    rx: Receiver<Result<Finish, String>>,
    /// A generator: once cancelled, nothing of it reaches the map. `Some(true)` for one that
    /// writes files, which must have ended before the next one starts.
    generator: Option<bool>,
}

#[derive(Clone, Default)]
pub struct Dirty {
    pub height: bool,
    pub mask: bool,
    pub satellite: bool,
    pub objects: bool,
    pub road_cache: bool,
}

pub struct Doc {
    pub world: World,
    pub dir: Option<PathBuf>,
    pub history: History,
    pub lod: TerrainLod,
    pub dirty: Dirty,
    pub height_range: [f32; 2],
}

/// GPU upload buffers and LOD pyramid built on a background thread while opening a project.
struct PreparedWorld {
    lod: TerrainLod,
    mask_upload: (i32, i32, Vec<u8>),
    sat_upload: Option<(i32, i32, Vec<u8>)>,
}

fn prepare_world(w: &World, sat_preview: Option<&dz_core::terrain::RgbImage>) -> PreparedWorld {
    let sat_src = sat_preview.or_else(|| w.satellite.as_ref().filter(|s| !s.data.is_empty()));
    let ((lod, mask_upload), sat_upload) = rayon::join(
        || rayon::join(|| TerrainLod::build(&w.height), || crate::render::prepare_mask_upload(&w.mask)),
        || sat_src.map(crate::render::prepare_satellite_rgba),
    );
    PreparedWorld { lod, mask_upload, sat_upload }
}

enum DeferredLoaded {
    Satellite {
        img: dz_core::terrain::RgbImage,
        /// Ready-to-upload RGBA preview if the open did not have a cached `satellite.preview`.
        gpu_preview: Option<(i32, i32, Vec<u8>)>,
    },
    ModLayers(dz_core::maskmod::MaskLayers, dz_core::satmod::SatLayers),
    Error(String),
}

struct DeferredLoad {
    dir: PathBuf,
    satellite_pending: bool,
    mod_layers_pending: bool,
    rx: std::sync::mpsc::Receiver<DeferredLoaded>,
}

fn layers_len(w: &World) -> usize {
    w.shape_layers.len()
}

fn ctx_shift(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.modifiers.shift)
}

pub struct ImportDialog {
    pub plan: dz_core::import::ImportPlan,
    pub scan: dz_core::import::FolderScan,
}

/// Per-model and per-layer counts, recomputed only when the objects change.
pub struct OutlinerCache {
    pub revision: u64,
    pub layers: usize,
    pub histogram: Vec<(u32, usize)>,
    pub layer_counts: Vec<usize>,
}

#[derive(Clone)]
pub enum LayerAction {
    New,
    Active(u16),
    Visible(u16),
    Editable(u16),
    Export(u16),
    /// Its objects are baked into the satellite image, or left out.
    Satellite(u16),
    /// The generator "Snow on buildings" puts snow on its objects, or leaves them out.
    Snow(u16),
    Solo(u16),
    EditAll,
    ShowAll,
    Select(u16),
    MoveSelection(u16),
    Rename(u16, String),
    /// Team work: who works on the layer; empty for anyone.
    Owner(u16, String),
    /// Team work: edit a layer of someone else anyway, or leave it again.
    Unlock(u16),
    Delete(u16),
    DeleteWithObjects(u16),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutlinerRenameTarget {
    TerrainMod(u64),
    MaskMod(u32),
    SatMod(u32),
    Generator(u64),
    Route(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConvertKind {
    Mask,
    Satellite,
}

#[derive(Clone, Debug)]
pub enum BiomeApplyTarget {
    /// The rules of a surface painting generator on the map or in the library become those of
    /// the biome with this place in the list.
    Instance(u64, usize),
    LibraryGenerator(u64, usize),
    /// A biome generator on the map runs.
    Run(u64),
    /// The same generator, asked before the planner begins.
    Plan(u64),
    /// Plants get the forest floor of their kind ([`crate::maskmods::plant_floors`]).
    PlantFloors,
}

pub struct BiomeLayerChoice {
    pub missing: dz_core::biomes::MissingSurface,
    /// Add the missing surface as a new layer in the project (ignored when `replace` is non-empty).
    pub add: bool,
    /// Whether `missing.material` exists on the work drive.
    pub exists: bool,
    /// Name of an existing project surface layer to use instead of adding a new one (empty = none).
    pub replace: String,
}

pub struct BiomeLayersDialog {
    /// What needs the surfaces: a biome or a generator.
    pub name: String,
    pub target: BiomeApplyTarget,
    pub items: Vec<BiomeLayerChoice>,
}

pub enum Dialog {
    None,
    Import(Box<ImportDialog>),
    RoadCatalog,
    /// The window making a bridge kit of one's own models.
    BridgeKit,
    /// The window making a style of place-name signs.
    SignKit,
    NewProject(NewProject),
    Settings,
    ProjectSettings,
    MapConfig,
    About,
    Shortcuts,
    Export(Option<crate::exporting::Part>),
    Delete(crate::deleting::Plan),
    BiomeLayers(BiomeLayersDialog),
    /// Choose the map style of forest floors before assigning them to plants.
    PlantFloorStyle,
    Confirm { text: String, action: fn(&mut App) },
    /// The open project has changes that are not saved: save them, let them go or stay.
    Unsaved(Option<Then>),
    /// Saving as over another project: into which folder.
    ReplaceProject(PathBuf),
    /// Play when the map changed since its last build (or it is not known whether it did):
    /// build first, play the last build, or neither.
    BuildBeforePlay { unknown: bool },
    /// Removing a surface layer: which, and the layer its ground becomes.
    DeleteLayer { layer: usize, into: usize },
    /// Confirming conversion of a generated/baked modifier into a hand-editable brush layer.
    ConvertToBrush { kind: ConvertKind, id: u32, name: String },
    /// One-time notice and on-demand tool for recovering object links cleared by an older background save bug.
    LinkRepair {
        report: dz_core::repair::LinkReport,
        backups: Vec<dz_core::repair::BackupLinkStatus>,
        result: Option<dz_core::repair::LinkRepairResult>,
    },
}

pub struct LogLine {
    pub text: String,
    pub level: u8,
}

/// What happens to the selection when objects are picked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    Replace,
    Add,
    Remove,
}

/// The measuring tool.
#[derive(Default)]
pub struct Measure {
    pub active: bool,
    pub points: Vec<[f32; 2]>,
}

/// State of the tile surface-limit checker and fixer in Project settings.
#[derive(Clone, Debug)]
pub struct TileLimitState {
    pub issues: Vec<dz_core::mask_limit::TileIssue>,
    /// True after `max_tile_surfaces` or `tile_px` changed until the user runs Check tiles.
    pub needs_check: bool,
    /// Highlight excess-surface pixels in the viewport (2D and 3D).
    pub show_pixels: bool,
    /// Tile `(col, row)` selected for inspection or single-tile fixing.
    pub selected: Option<(u32, u32)>,
    pub options: dz_core::mask_limit::FixOptions,
    pub last_report: Option<dz_core::mask_limit::FixReport>,
}

impl Default for TileLimitState {
    fn default() -> Self {
        Self {
            issues: Vec::new(),
            needs_check: false,
            show_pixels: true,
            selected: None,
            options: dz_core::mask_limit::FixOptions::default(),
            last_report: None,
        }
    }
}

/// A project save waiting a couple of rendered frames so the saving notice reaches the screen
/// before synchronous file writes briefly pause the UI thread.
pub struct PendingSave {
    pub target: Option<PathBuf>,
    pub autosave: bool,
    pub frames_left: u8,
}

pub struct SaveJob {
    pub dir: PathBuf,
    pub revision: u64,
    pub autosave: bool,
    /// The project it saves is not the open one any more.
    pub left: bool,
    pub rx: std::sync::mpsc::Receiver<Result<(), String>>,
}

/// The 3D view kept with a project when it is saved, shown by the start window.
pub struct SavedView {
    /// Goes with the next frame of the 3D view.
    to: Option<std::sync::mpsc::Sender<image::RgbImage>>,
    rx: Receiver<image::RgbImage>,
    /// The project, once it is saved.
    dir: Option<PathBuf>,
    written: Option<Receiver<()>>,
    frames: u32,
}

impl SavedView {
    fn new(dir: Option<PathBuf>) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Self { to: Some(tx), rx, dir, written: None, frames: 0 }
    }
    /// Where the picture of the frame being drawn goes; only one frame is asked for.
    pub fn take_frame(&mut self) -> Option<std::sync::mpsc::Sender<image::RgbImage>> {
        self.to.take()
    }
}

/// Writes the picture of the view into the folder of a project.
fn write_view(img: &image::RgbImage, dir: &Path) -> image::ImageResult<()> {
    const WIDTH: u32 = 960;
    let small = (img.width() > WIDTH).then(|| image::imageops::resize(img, WIDTH, (img.height() * WIDTH / img.width()).max(1), image::imageops::FilterType::Triangle));
    let file = std::io::BufWriter::new(std::fs::File::create(dir.join(dz_core::projects::VIEW_FILE))?);
    image::codecs::jpeg::JpegEncoder::new_with_quality(file, 86).encode_image(small.as_ref().unwrap_or(img))
}

pub struct App {
    pub ctx: egui::Context,
    pub settings: Settings,
    pub doc: Option<Doc>,
    pub renderer: Arc<Mutex<Renderer>>,
    pub loader: ModelLoader,
    pub thumbs: Thumbnails,
    pub db: ModelDb,
    pub updater: Updater,
    /// What the editor needs and did not find when it started.
    pub path_notices: crate::path_notices::PathNotices,
    /// The start window, shown while no project is open.
    pub launcher: crate::launcher::Launcher,
    /// The error report of the last run, while its window is open.
    pub crash_report: Option<String>,
    pub assets: Arc<AssetIndex>,
    pub(crate) assets_rx: Option<Receiver<AssetIndex>>,
    pub surfaces: Vec<String>,
    layer_rx: Option<Receiver<models::LayerTexture>>,
    pub layer_averages: Vec<[u8; 3]>,
    map_cfg_assets_key: models::MapConfigAssetsKey,
    map_cfg_assets_rx: Option<Receiver<models::MapConfigAssets>>,
    pub map_cfg_asset_status: models::MapConfigAssetStatus,
    pub map_cfg_ocean_nice: Option<dz_core::world_preview::OceanMaterial>,
    pub map_cfg_preview: Option<((u64, u32, usize, usize, bool, usize), Vec<String>, String, i64)>,
    pub map_cfg_ocean_storm: Option<dz_core::world_preview::OceanMaterial>,
    /// The map check and its window.
    pub check: crate::map_check::MapCheck,
    /// Whether the view holds the surfaces as the game shows them.
    shown_game_surfaces: bool,
    pub goto: crate::goto::GoTo,
    /// The window that finds objects, and the values that change all selected ones.
    pub find: crate::find_ui::FindObjects,
    pub bulk: crate::find_ui::Bulk,
    /// The list of all commands, and the action chosen in it.
    pub palette: crate::commands::Palette,
    pub asked_action: Option<crate::keys::Action>,
    /// Points taken back while drawing, for Redo.
    pub drawn_taken: crate::drawing::Taken,
    /// The measuring tool: on, and the points clicked.
    pub measure: Measure,
    /// Terrain stamps: the user's own, and the one a click on the map lays next.
    pub stamps: crate::stamps_ui::StampTool,
    /// The hour and cloud of the time of day of the lighting.
    pub time_of_day: f32,
    pub sky: crate::sky::Sky,
    pub overcast: f32,
    /// The terrain the water flow shading was worked out for, and when.
    flow_key: u64,
    flow_at: Option<Instant>,
    density_rev: u64,
    /// Small pictures of the surface textures, for the layer tiles of the Paint panel.
    pub layer_thumbs: Vec<Option<egui::TextureHandle>>,
    pub road_catalog: Arc<Vec<dayz_road_tool::roads::CatalogPart>>,
    pub road_families: Vec<String>,
    pub(crate) road_rx: Option<Receiver<Vec<dayz_road_tool::roads::CatalogPart>>>,

    pub mode: Mode,
    pub gizmo: Gizmo,
    /// The gizmo moves and turns along the axes of the object instead of the world.
    pub gizmo_local: bool,
    pub view_mode: ViewMode,
    pub shading3: Shading,
    pub shading2: Shading,
    pub show_objects: bool,
    pub show_grass: bool,
    /// Furniture and fittings buildings place through the proxies of their visual LOD.
    pub show_proxies: bool,
    pub proxies: crate::proxies::Proxies,
    pub show_shadows: bool,
    /// The surfaces of the game (CfgSurfaces and their grass).
    pub surface_catalog: Arc<dz_core::surfaces::SurfaceCatalog>,
    /// The footsteps of the game's surfaces, read in the background.
    pub step_sounds: Arc<std::sync::OnceLock<dz_core::surfaces::StepSounds>>,
    /// The map surface open in the surface editor.
    pub surface_edit: Option<usize>,
    /// The material of a layer open for editing.
    pub material_edit: Option<crate::material_ui::MaterialEdit>,
    /// Where the last click picked an object, so a click there again picks the one under it.
    pub last_click: Option<eframe::egui::Pos2>,
    /// Per layer: (index in `clutter_models`, cumulative probability, scale min, scale max).
    pub clutter_layers: Vec<Vec<(u32, f32, f32, f32)>>,
    pub clutter_models: Vec<String>,
    pub show_water: bool,
    pub show_lines: bool,
    /// Circles at the terrain modifiers that roads make (View menu, hidden with the lines by Shift+H).
    pub show_road_markers: bool,
    /// Circles at the other terrain modifiers: under objects, of generators and stamps.
    pub show_modifier_markers: bool,
    pub show_land_grid: bool,
    pub show_tile_grid: bool,
    pub show_contours: bool,
    /// Keys held down by the test script.
    pub synthetic_modifiers: egui::Modifiers,
    /// The pointer was over a 3D or top view in the last frame.
    pub view_hovered: bool,
    /// The pointer was over a view in the frame before, for keys that act at the cursor.
    pub view_hovered_last: bool,
    /// The user's own brush pictures.
    pub brushes: Vec<crate::brushes::CustomBrush>,
    /// Metres of height between two contour lines.
    pub contour_interval: f32,
    /// The camera may go below the terrain.
    pub camera_under: bool,
    /// Clicks in the Select tool take whole roads and generators.
    pub select_whole: bool,
    /// The road or generator all of the selection belongs to.
    pub whole: Option<SelectedWhole>,
    /// The selection last checked for loose road pieces: (revision, size).
    pub road_guard: (u64, usize),
    pub hole_tool: bool,
    /// When true, the Holes tool restores cut hole cells instead of cutting new ones.
    pub hole_erase: bool,
    /// Show the terrain cell grid while using the Holes tool (enabled by default).
    pub hole_show_grid: bool,
    pub hole_radius: f32,
    /// State before the hole stroke in progress, for undo.
    pub hole_before: Option<dz_core::holes::Holes>,
    pub holes_seen: u32,
    /// Ground written out round holes for models of one's own.
    pub ground_parts: crate::ground_ui::State,
    pub bottom: BottomTab,

    pub sculpt: SculptSettings,
    pub paint: PaintSettings,
    /// The satellite tools: baking objects and the clone brush.
    pub sat: crate::satellite::SatTool,
    pub biomes: crate::library_ui::biomes_ui::Biomes,
    pub landform: crate::library_ui::landform_ui::Landform,
    pub places: crate::library_ui::places_ui::Places,
    pub planner: crate::library_ui::planner_ui::PlannerView,
    pub roads: crate::library_ui::road_plan_ui::Roads,
    pub rails: crate::library_ui::rail_plan_ui::Rails,
    /// Outlines of the hollows the selected Lakes generator will fill, worked out in the background.
    pub lakes_preview: crate::library_ui::LakesPreview,
    /// The tool that stamps a surface under objects.
    pub mask_tool: crate::maskmods::MaskTool,
    /// The same in the Details, for the selected objects.
    pub mask_details: crate::maskmods::SelectionMask,
    /// The selection (`selection_rev`) the pad settings were last read from.
    pub pads_read: u64,
    /// What the conditions of the surface and satellite brushes are tested on.
    pub ground: crate::brush_ground::GroundMaps,
    pub place: PlaceSettings,
    pub forest_tool: crate::forest_tool::ForestTool,
    pub line: LineSettings,
    /// The road fitted to the mouse while drawing live.
    pub live: crate::road_draw::LiveFit,
    /// The road being laid piece by piece.
    pub road_parts: crate::road_draw::PartsDraw,
    /// Generated roads: the tool and the models of the network.
    pub net: crate::road_net_ui::NetTool,
    pub stroke: Option<SculptStroke>,
    pub mask_stroke: Option<MaskStroke>,
    pub mask_mod_stroke: Option<MaskModStroke>,

    pub camera: Camera,
    pub top_center: [f32; 2],
    pub top_mpp: f32,
    pub view3: ViewCache,
    pub view2: ViewCache,
    /// What the minimap draws of the objects.
    pub view_mini: ViewCache,
    /// How road parts that nearly meet are drawn stretched to close the gap.
    pub road_joins: crate::road_joins::RoadJoins,
    pub impostor_fits: HashMap<u32, [f32; 3]>,
    /// Texture size and anisotropy the loaded models were made with.
    applied_graphics: (u32, u32),
    pub detail_center: [f32; 2],

    pub selection: BTreeSet<u32>,
    /// Objects temporarily hidden in the view during this session (not saved to the project).
    pub hidden_objects: std::collections::HashSet<u32>,
    /// The object of the game a right click found, on a map of the game.
    pub game_pick: Option<u32>,
    pub selected_modifiers: BTreeSet<u64>,
    pub selection_rev: u64,
    /// The selection the outliner last scrolled to.
    pub outliner_rev: u64,
    pub drag: Option<crate::viewport::ObjectDrag>,
    /// The box or lasso being drawn: where it began, where the mouse is, and what it does.
    pub box_select: Option<(egui::Pos2, egui::Pos2, crate::viewport::BoxOp)>,
    /// The outline drawn so far while selecting with the lasso, in screen points.
    pub lasso_points: Vec<egui::Pos2>,
    /// The selection brush has been dragged in this press (a click picks as a box does).
    pub brush_select_moved: bool,
    /// The modifier keys held this frame.
    pub modifiers_now: egui::Modifiers,
    /// The ground under the cursor in a view, last frame.
    pub cursor_ground: Option<[f32; 3]>,
    /// The ground point where the right-click context menu was opened.
    pub context_ground: Option<[f32; 3]>,
    /// Viewport radial context menu state.
    pub radial_menu: crate::radial_menu::RadialState,
    /// For automated checks: a screenshot taken once background work is running.
    pub shot_during_task: Option<String>,
    /// What was selected last, laid out as a prefab to be copied again, and the state it was
    /// taken in.
    pub last_copy: Option<(dz_core::library::Prefab, (u64, u64))>,
    /// How far the minimap is zoomed in (1 shows the whole map) and the middle it shows.
    pub minimap_zoom: f32,
    pub minimap_center: [f32; 2],
    /// The pointer was over the minimap last frame, so the wheel is the minimap's.
    pub minimap_hover: bool,
    /// Where the camera was last frame; the zoomed minimap follows it only when it moves.
    pub minimap_camera: [f32; 3],
    /// The minimap was moved by hand; it stays put until the camera moves.
    pub minimap_panned: bool,
    /// Routes and modifiers before the grading of a route began to change.
    /// A replaced model rests on the ground as the one before it did.
    pub replace_keep_ground: bool,
    pub grading_edit: Option<(Vec<dz_core::world::RoadRoute>, Vec<dz_core::world::TerrainModifier>)>,
    /// The surface layers before a change of a mask colour that is still going on (the picker
    /// dragged); one undo step once the mouse is let go.
    pub layer_colour_edit: Option<Vec<dz_core::world::SurfaceLayer>>,
    /// The view takes the whole screen, with the panels sliding in at the edges.
    pub fullscreen: bool,
    /// Which edge panels of the full screen view are out: top, left, right, bottom.
    pub edge_open: [bool; 4],
    /// Hides all overlays (view header, minimap, edge handles, panels) while in full screen.
    pub fullscreen_clean: bool,
    /// When clean view was turned on, to fade out the brief exit hint.
    pub fullscreen_clean_at: Option<Instant>,
    /// Hover dwell / close delay timers for the four full screen edges: (open_since, leave_since).
    pub edge_timers: [(Option<Instant>, Option<Instant>); 4],
    /// Insets [top, left, right, bottom] occupied by currently visible full screen edge panels,
    /// so viewport overlays (view header, minimap) shift out of the way instead of being covered.
    pub fullscreen_insets: [f32; 4],
    /// Measured height of the top bar in full screen (from the previous frame).
    pub fullscreen_top_h: f32,
    /// Whether the window was maximised before entering full screen, so leaving restores it.
    pub fullscreen_was_maximized: bool,
    /// Deferred window command for entering full screen from a maximised window (un-maximise
    /// first so Windows does not clip full screen to the work area above the taskbar) or
    /// restoring maximised state after leaving full screen: `(entering_fullscreen, frames_left)`.
    pub fullscreen_step: Option<(bool, u8)>,
    /// The view is in a window of its own.
    pub detached: bool,

    pub task: Option<Task>,
    /// Generators to run one after another, each once the task before it is done.
    pub gen_queue: std::collections::VecDeque<u64>,
    /// Roads to build one after another (road type and points), before the generators.
    pub route_queue: std::collections::VecDeque<(String, Vec<[f32; 2]>)>,
    /// Roads of the queue built and not built so far, while it runs; one that cannot be built
    /// is counted instead of shown as an error each.
    pub route_tally: Option<(usize, usize)>,
    pub log: Vec<LogLine>,
    /// How much of the log was there when the Output Log was last open.
    pub log_seen: usize,
    pub status: String,
    pub dialog: Dialog,
    pub filter: String,
    pub browser: crate::asset_browser::Browser,
    /// Bridges of the browser and the window of bridge kits.
    pub kits: crate::kits_ui::KitTool,
    /// The action of the shortcut window waiting for its new key.
    pub key_capture: Option<crate::keys::Action>,
    /// Puts the keyboard into the search of the Content Browser on the next frame.
    pub focus_search: bool,
    /// What the search of the Details looks for.
    pub details_filter: String,
    /// A wicket or gate of a fence generator waiting for a click on its fence: (generator, opening).
    pub pick_opening: Option<(u64, usize)>,
    /// The next click on an object gives the selection its direction.
    pub pick_direction: bool,
    /// Steps of the history already looked at for changes of what others made in team work.
    pub team_seen: u64,
    /// What of others this person was told about changing, so it is said once.
    pub team_warned: std::collections::HashSet<String>,
    /// Picks the random turns of the next copies laid in a row, so the preview shows them.
    pub row_seed: u64,
    pub outliner_filter: String,
    /// Opens (true) or closes every outliner section in the next frame.
    pub outliner_fold: Option<bool>,
    /// The sections were last opened by the fold button, not closed.
    pub outliner_unfolded: bool,
    pub outliner_cache: Option<OutlinerCache>,
    pub layer_rename: Option<(u16, String)>,
    pub shape_rename: Option<(usize, String)>,
    pub shape_item_rename: Option<(usize, usize, String)>,
    pub outliner_rename: Option<(OutlinerRenameTarget, String)>,
    /// Tile surface-limit check results and fix options.
    pub tile_limit: TileLimitState,
    /// Triangles of loaded models, for picking what is actually under the cursor.
    pub pick_meshes: HashMap<u32, Arc<crate::viewport::PickMesh>>,
    pub shape: ShapePanel,
    pub show_shapes: bool,
    pub show_keypoints: bool,
    pub grass_under_objects: bool,
    pub library: dz_core::library::Library,
    pub built_in: Vec<dz_core::library::GeneratorPreset>,
    pub built_in_objects: Vec<dz_core::library::ObjectPreset>,
    pub built_in_prefabs: Vec<dz_core::library::Prefab>,
    /// Generator of the project shown in the details panel.
    pub selected_generator: Option<u64>,
    /// Library entries being edited.
    pub edit_generator: Option<u64>,
    pub edit_object: Option<u64>,
    /// The prefab of the library shown in the details.
    pub edit_prefab: Option<u64>,
    /// Name of the forest preset being looked at.
    pub edit_forest: Option<String>,
    pub edit_biome: Option<String>,
    pub preset_folder: Option<String>,
    /// The generator or preset waiting for a satellite colour from the map.
    pub sampling: Option<u64>,
    pub lib_dirty: bool,
    /// The plants waiting for the answer about the floor of their kind.
    pub plant_floor_models: Vec<String>,
    /// Selected map style for assigning forest floors to plants.
    pub plant_floor_style: dz_core::plant_ground::PlantFloorStyle,
    /// Material → existing layer name remaps chosen in the missing surface dialog for plant floors.
    pub plant_floor_remaps: HashMap<String, String>,
    /// Pictures made for library entries with no model to show.
    pub lib_thumbs: HashMap<String, egui::TextureHandle>,
    /// What the placement brush has done since the button went down.
    pub place_stroke: Vec<(u32, Option<Obj>, Option<Obj>)>,
    pub place_counter: u32,
    /// The object about to be placed being turned with Shift held.
    pub place_turn: Option<PlaceTurn>,
    /// Stateful snapping session (hysteresis & Tab-cycling across candidates).
    pub snap_session: dz_core::snap::SnapSession,
    /// Active 3D snap candidate and the frame pass it was found in: drawn as 3D markers & HUD.
    pub snap_hit: Option<(dz_core::snap::SnapCandidate, u64)>,
    /// Interactive base-point snapping workflow (`Shift+B`).
    pub snap_base_pick: Option<SnapBasePick>,
    /// Virtual cursor `(seen, last real)` of the Place tool while the key for precise work is
    /// held: the object to place follows the mouse five times slower.
    pub place_slow: Option<(egui::Pos2, egui::Pos2)>,
    /// The trees of the forest presets the Place tool plants (the forest and its edge), kept
    /// while the presets stay the same.
    pub forest_brushes: Vec<(forest_core::user_presets::UserPreset, usize, Arc<dz_core::forest_brush::ForestBrush>)>,
    /// The centres of the dabs of the brush stroke going on: the zone painted so far.
    pub place_zone: Vec<[f32; 2]>,
    /// The part of an object the zone painted last has not paid yet.
    pub place_carry: f32,
    /// Shape layers opened in the outliner.
    pub shape_open: BTreeSet<usize>,
    pub shape_item_open: BTreeSet<(usize, usize)>,
    /// Object layers opened in the outliner, to list their objects.
    pub layer_open: BTreeSet<u16>,
    /// The objects of each opened layer, by model name, and the revision of the objects they
    /// were gathered at.
    pub layer_objects: HashMap<u16, (u64, Vec<u32>)>,
    pub last_autosave: Instant,
    /// When the project was last saved, shown in the status bar.
    pub saved_at: Option<Instant>,
    /// Deferred project save: paints a visible saving banner before writing files.
    pub pending_save: Option<PendingSave>,
    pub view_picture: Option<SavedView>,
    /// Background project save currently writing to disk.
    pub save_job: Option<SaveJob>,
    /// What waits for the project to be saved.
    after_save: Option<Then>,
    pub last_backup: Instant,
    /// Edit count of the project when the last backup was made.
    pub backup_revision: u64,
    pub backup_job: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
    /// Background stream of full `satellite.rgb`, `mask.mods` and `satellite.mods` after opening a project.
    deferred_load: Option<DeferredLoad>,
    pub session: Option<dz_core::build::Session>,
    pub close_confirmed: bool,
    pub frame_ms: f32,
    pub autoscript: Option<crate::viewport::AutoScript>,
    shot_path: Option<String>,
    /// Input injected by automated checks.
    pub synthetic: Vec<egui::Event>,
    /// Frame times collected by automated checks.
    pub perf: Option<Vec<f32>>,
    /// Live performance telemetry and ring buffer for the Performance tab.
    pub perf_state: crate::perf_ui::PerfState,
    /// The mission editor.
    pub mission: crate::mission_ui::MissionState,
    /// Standalone 3D loot point editor for `mapgroupproto.xml`.
    pub loot_proto: crate::loot_proto_ui::LootProtoUi,
    /// Team work: sending and merging the changes of several people.
    pub team: crate::team_ui::TeamUi,
    /// Built-in live MCP server bridge for AI assistants.
    pub mcp: crate::mcp_bridge::McpBridge,
    /// Active in-editor DayZ character walk / playtest session.
    pub walk: Option<crate::walk_mode::WalkSession>,
    /// Selected character preset for walk mode.
    pub walk_preset: crate::walk_mode::CharacterPreset,
    /// True while the user is dragging the Walk toolbar button onto a viewport to drop the character.
    pub walk_drop_drag: bool,
}

/// The sounds of steps on the surfaces of the game, read in the background.
fn read_step_sounds(root: &std::path::Path) -> Arc<std::sync::OnceLock<dz_core::surfaces::StepSounds>> {
    let cell: Arc<std::sync::OnceLock<dz_core::surfaces::StepSounds>> = Default::default();
    let (to, root) = (cell.clone(), root.to_path_buf());
    std::thread::spawn(move || { let _ = to.set(dz_core::surfaces::StepSounds::load(&root)); });
    cell
}

impl App {
    pub fn new(ctx: egui::Context) -> Self {
        let mut settings = Settings::load();
        crate::i18n::load_user_languages(&data_dir().join("lang"));
        // Never chosen: the language of the system, or English.
        if settings.language.is_empty() {
            settings.language = crate::i18n::detect();
        }
        crate::i18n::set_language(&settings.language);
        dayz_road_tool::drive::set(&settings.tools.work_drive);
        crate::icons::install(&ctx);
        theme::apply(&ctx, settings.ui_scale, &settings.theme);
        let root = settings.tools.work_drive.clone();
        let db = ModelDb::new(root.clone());
        db.load_disk_cache(&data_dir().join("model_info_cache.bin"));
        let mut updater = Updater::default();
        if settings.check_updates {
            updater.startup();
        }
        let path_notices = crate::path_notices::PathNotices::at_start(&settings.tools);
        let loader = ModelLoader::new(db.clone(), ctx.clone());
        let thumb_dir = data_dir().join("thumbnails");
        if settings.regenerate_thumbnails_on_start {
            models::clear_thumbnail_dir(&thumb_dir);
        }
        let thumbs = Thumbnails::new(db.clone(), thumb_dir, ctx.clone());
        let surfaces = models::scan_surfaces(&root);
        let camera_speed = if settings.camera_speed.is_finite() { settings.camera_speed.clamp(1.0, 4000.0) } else { 60.0 };
        let surface_catalog = Arc::new(dz_core::surfaces::SurfaceCatalog::load(&root));
        let step_sounds = read_step_sounds(&root);
        let mut app = Self {
            ctx, db, loader, thumbs, updater, path_notices, launcher: Default::default(), crash_report: crate::crash::take(&data_dir()), surfaces,
            assets: Arc::new(AssetIndex::default()), assets_rx: None,
            doc: None, renderer: Default::default(), layer_rx: None, layer_averages: Vec::new(), map_cfg_assets_key: Default::default(), map_cfg_assets_rx: None, map_cfg_asset_status: Default::default(), map_cfg_ocean_nice: None, map_cfg_ocean_storm: None, map_cfg_preview: None, check: Default::default(), shown_game_surfaces: false, goto: Default::default(), find: Default::default(), bulk: Default::default(), palette: Default::default(), asked_action: None, drawn_taken: Default::default(), measure: Default::default(), stamps: Default::default(), time_of_day: 10.0, sky: Default::default(), overcast: 0.2, flow_key: 0, flow_at: None, density_rev: u64::MAX, layer_thumbs: Vec::new(),
            road_catalog: Arc::new(Vec::new()), road_families: Vec::new(), road_rx: None,
            mode: Mode::Select, gizmo: Gizmo::Move, gizmo_local: false, view_mode: ViewMode::Perspective,
            shading3: Shading::Lit, shading2: Shading::Lit, show_objects: true, show_grass: true, show_proxies: true, proxies: Default::default(), show_shadows: true, surface_catalog, step_sounds, surface_edit: None, material_edit: None, last_click: None, clutter_layers: Vec::new(), clutter_models: Vec::new(), show_water: true, show_lines: true, show_road_markers: true, show_modifier_markers: true,
            show_land_grid: false, show_tile_grid: false, show_contours: false, synthetic_modifiers: Default::default(), view_hovered: false, view_hovered_last: false, brushes: crate::brushes::load_all(), contour_interval: 10.0, camera_under: false, select_whole: true, whole: None, road_guard: (u64::MAX, 0), hole_tool: false, hole_erase: false, hole_show_grid: true, hole_radius: 2.0, hole_before: None, holes_seen: 0, ground_parts: Default::default(), bottom: BottomTab::Content,
            sculpt: SculptSettings { tool: SculptTool::Raise, radius: 60.0, falloff: 0.6, strength: 10.0, shape: Default::default(), noise: 0.0, picture: None, spray: false, spray_density: 0.08, height: None, erode: 0.3, deposit: 0.3, talus: 35.0, resize_size: 2048, resize_smooth: true, resize_confirm: false, level_by: 10.0 },
            ground: Default::default(),
            paint: PaintSettings { layer: 0, radius: 15.0, scatter: 0.3, shape: Default::default(), picture: None, spray: false, spray_density: 0.08, only_on: None, conditions: Default::default(), picking: false, into_modifier: true, target: None, tile_debug: false, tile_debug_cache: None, layer_search_open: false, layer_search: String::new(), conditions_open: false },
            place: PlaceSettings { model: None, random_yaw: true, scale_min: 1.0, scale_max: 1.0, align: false, brush: false, brush_radius: 20.0, brush_spacing: 4.0, brush_density: 2.0, brush_avoid: false, preset: None, prefab: None, pool: Vec::new(), auto_pad: false, pad_falloff: 8.0, pad_margin: 1.0, pad_follow: false, snap_surface: false, yaw: 0.0, turned: false, brush_max_slope: 90.0, eraser: Default::default() }, forest_tool: Default::default(),
            line: LineSettings { points: Vec::new(), action: LineAction::Road, family: "asf2".into(), grade: true, fence_model: String::new(), fence_spacing: 4.0, route: true, routing: Default::default(), rail_routing: dayz_road_tool::document::RoutingSettings::rail(), grade_width: 12.0, grade_falloff: 12.0, grading: Default::default(), extend: None, extend_only: true, selected_route: None, selected_point: None, point_drag: None, typed: None, forbidden: None, draw: Default::default(), crossroad_model: String::new(), crossroad_armed: false, join_armed: false, roundabout_diameter: 40.0, roundabout_armed: false, roundabout: None, live_keep: true, motorway: false, motorway_family: dz_core::road_net::motorway::FAMILY.into(), motorway_make: Default::default(), motorway_routing: dz_core::road_net::motorway::routing() }, live: Default::default(), road_parts: Default::default(), net: Default::default(),
            stroke: None, mask_stroke: None, mask_mod_stroke: None,
            camera: Camera { pos: [0.0, 300.0, 0.0], yaw: 0.8, pitch: -0.4, fov: settings.fov.clamp(20.0, 120.0).to_radians(), speed: camera_speed },
            top_center: [0.0, 0.0], top_mpp: 8.0, view3: Default::default(), view2: Default::default(), view_mini: Default::default(), road_joins: Default::default(),
            impostor_fits: HashMap::new(), sat: Default::default(), biomes: Default::default(), landform: Default::default(), places: Default::default(), planner: Default::default(), roads: Default::default(), rails: Default::default(), lakes_preview: Default::default(), mask_tool: Default::default(), mask_details: Default::default(), pads_read: u64::MAX, applied_graphics: (0, 0), detail_center: [f32::MIN, f32::MIN],
            selection: BTreeSet::new(), hidden_objects: std::collections::HashSet::new(), game_pick: None, selected_modifiers: BTreeSet::new(), selection_rev: 0, outliner_rev: 0, drag: None, box_select: None, lasso_points: Vec::new(), brush_select_moved: false, modifiers_now: egui::Modifiers::NONE, cursor_ground: None, context_ground: None, radial_menu: Default::default(), shot_during_task: None, last_copy: None, minimap_zoom: 1.0, minimap_center: [f32::NAN, f32::NAN], minimap_hover: false, minimap_camera: [0.0; 3], minimap_panned: false, grading_edit: None, layer_colour_edit: None, replace_keep_ground: true, fullscreen: false, edge_open: [false; 4], fullscreen_clean: false, fullscreen_clean_at: None, edge_timers: [(None, None); 4], fullscreen_insets: [0.0; 4], fullscreen_top_h: 78.0, fullscreen_was_maximized: false, fullscreen_step: None, detached: false,
            task: None, gen_queue: Default::default(), route_queue: Default::default(), route_tally: None, log: Vec::new(), log_seen: 0, status: String::new(), dialog: Dialog::None, filter: String::new(), browser: Default::default(), kits: Default::default(), key_capture: None, focus_search: false, details_filter: String::new(), pick_opening: None, pick_direction: false, team_seen: 0, team_warned: Default::default(), row_seed: 1, outliner_filter: String::new(), outliner_fold: None, outliner_unfolded: true, outliner_cache: None, layer_rename: None, shape_rename: None, shape_item_rename: None, outliner_rename: None, tile_limit: TileLimitState::default(), pick_meshes: HashMap::new(), shape: ShapePanel::default(), show_shapes: true, show_keypoints: true, grass_under_objects: false, library: dz_core::library::Library::load(&crate::library_ui::library_path()), built_in: dz_core::library::built_in_generators(), built_in_objects: dz_core::library::built_in_objects(), built_in_prefabs: dz_core::library::built_in_prefabs(), selected_generator: None, edit_generator: None, edit_object: None, edit_prefab: None, edit_forest: None, edit_biome: None, preset_folder: None, sampling: None, lib_dirty: false, plant_floor_models: Vec::new(), plant_floor_style: dz_core::plant_ground::PlantFloorStyle::Project, plant_floor_remaps: HashMap::new(), lib_thumbs: HashMap::new(), place_stroke: Vec::new(), place_counter: 0, place_turn: None, snap_session: Default::default(), snap_hit: None, snap_base_pick: None, place_slow: None, forest_brushes: Vec::new(), place_zone: Vec::new(), place_carry: 0.0, shape_open: BTreeSet::new(), shape_item_open: BTreeSet::new(), layer_open: BTreeSet::new(), layer_objects: HashMap::new(),
            last_autosave: Instant::now(), saved_at: None, pending_save: None, view_picture: None, save_job: None, after_save: None, last_backup: Instant::now(), backup_revision: 0, backup_job: None, deferred_load: None, session: None, close_confirmed: false, frame_ms: 0.0, autoscript: None, shot_path: None, synthetic: Vec::new(), perf: None, perf_state: Default::default(), mission: Default::default(), loot_proto: Default::default(), team: Default::default(), mcp: Default::default(), walk: None, walk_preset: crate::walk_mode::CharacterPreset::SurvivorMale, walk_drop_drag: false,
            settings,
        };
        app.mcp.sync_with_settings(&app.ctx, app.settings.mcp.enabled, app.settings.mcp.port);
        app.rescan_assets();
        app.scan_roads();
        app.ask_about_plant_floors();
        app
    }

    /// Starts in-editor DayZ character walk mode at world position `pos` (feet) facing `yaw`.
    pub fn start_walk_at(&mut self, pos: [f32; 3], yaw: f32) {
        if self.doc.is_none() {
            return;
        }
        if let Some(mut prev) = self.walk.take() {
            let mut r = self.renderer.lock().unwrap();
            prev.release(&mut r);
        }
        let saved_cam = self.camera;
        let saved_vm = self.view_mode;
        // Switch to 3D perspective view so the character is visible immediately.
        if self.view_mode == ViewMode::Top {
            self.view_mode = ViewMode::Perspective;
        }
        let lock_cursor = self.autoscript.is_none();
        let mut session = crate::walk_mode::WalkSession::start(pos, yaw, saved_cam, saved_vm, self.walk_preset, lock_cursor);
        // Set initial DayZ 3PP camera right away so the very first frame shows the character cleanly.
        if let Some(doc) = &self.doc {
            let (eye, cyaw, cpitch) = session.ctrl.camera_pose(&doc.world, &self.db, &mut session.coll_cache, &self.hidden_objects, None);
            self.camera.pos = eye;
            self.camera.yaw = cyaw;
            self.camera.pitch = cpitch;
        }
        if lock_cursor {
            session.apply_cursor_lock(&self.ctx, true);
        }
        self.walk = Some(session);
        self.view3.invalidate();
        self.ctx.request_repaint();
    }

    /// Starts walk mode at the map's Player start point (`world.meta.spawn`).
    pub fn start_walk_at_player_start(&mut self) {
        let Some(doc) = &self.doc else { return };
        let [sx, sz] = doc.world.meta.spawn;
        let max_m = doc.world.meta.size_m();
        let (x, z) = if sx > 0.0 && sx < max_m && sz > 0.0 && sz < max_m {
            (sx, sz)
        } else {
            (max_m * 0.5, max_m * 0.5)
        };
        let y = doc.world.height.sample(x, z).max(doc.world.meta.sea_level);
        self.start_walk_at([x, y, z], 0.0);
    }

    /// Starts walk mode on the ground in front of the current 3D camera.
    pub fn start_walk_near_camera(&mut self) {
        let Some(doc) = &self.doc else { return };
        let f = self.camera.forward();
        let dir = if f[0].hypot(f[2]) > 0.05 {
            let l = f[0].hypot(f[2]);
            [f[0] / l, f[2] / l]
        } else {
            let (sy, cy) = self.camera.yaw.sin_cos();
            [sy, cy]
        };
        let x = (self.camera.pos[0] + dir[0] * 4.0).clamp(2.0, doc.world.meta.size_m() - 2.0);
        let z = (self.camera.pos[2] + dir[1] * 4.0).clamp(2.0, doc.world.meta.size_m() - 2.0);
        let y = doc.world.height.sample(x, z).max(doc.world.meta.sea_level);
        self.start_walk_at([x, y, z], self.camera.yaw);
    }

    /// Exits walk mode, restores cursor, releases temporary character/door GPU meshes, and restores the editor camera.
    pub fn stop_walk(&mut self) {
        if let Some(mut session) = self.walk.take() {
            crate::walk_mode::release_cursor(&self.ctx);
            self.walk_preset = session.preset;
            {
                let mut r = self.renderer.lock().unwrap();
                session.release(&mut r);
            }
            self.camera = session.saved_camera;
            self.view_mode = session.saved_view_mode;
            self.view3.invalidate();
            self.ctx.request_repaint();
        }
    }

    /// True while a project save, backup, team operation, or update installation is writing files.
    pub fn is_saving(&self) -> bool {
        self.pending_save.is_some()
            || self.save_job.is_some()
            || self.backup_job.is_some()
            || self.team.busy()
            || self.updater.is_installing()
    }

    /// True while any save, backup, generator, build, export, or queued background work is active.
    pub fn is_busy(&self) -> bool {
        self.is_saving()
            || self.task.is_some()
            || !self.gen_queue.is_empty()
            || !self.route_queue.is_empty()
            || crate::library_ui::planner_ui::at_work(self)
    }

    /// True when the editor is idle and can exit directly without tearing down memory one block at a time.
    pub fn can_fast_exit(&self) -> bool {
        !self.is_busy()
    }

    /// Once: a user who chose surfaces under trees of a forest before those trees had the floor
    /// of their kind decides whether to keep the choices or take the floors. Nothing changes
    /// without a yes.
    fn ask_about_plant_floors(&mut self) {
        if self.library.plant_floors_asked {
            return;
        }
        self.library.plant_floors_asked = true;
        self.lib_dirty = true;
        let n = self.library.surfaced_forest_trees().len();
        if n == 0 {
            return;
        }
        self.dialog = Dialog::Confirm {
            text: tf("Trees of a forest now get the floor they stand on in the vanilla maps, such as needles under spruce. You chose a surface of your own for {0} of these trees in the asset browser. Replace your choices with the floors of their kind? No keeps yours.", &[&n.to_string()]),
            action: |a| {
                for m in a.library.surfaced_forest_trees() {
                    a.library.model_surfaces.remove(&m);
                }
                a.lib_dirty = true;
                a.info(t("Trees of a forest take the floor of their kind"));
            },
        };
    }

    pub fn info(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.status = text.clone();
        self.log.push(LogLine { text, level: 0 });
    }
    pub fn warn(&mut self, text: impl Into<String>) {
        let text = crate::i18n::road(&text.into());
        self.status = text.clone();
        self.log.push(LogLine { text, level: 1 });
    }
    pub fn error(&mut self, text: impl Into<String>) {
        let text = crate::i18n::road(&text.into());
        self.status = text.clone();
        self.log.push(LogLine { text, level: 2 });
        self.bottom = BottomTab::Output;
    }

    /// After another work drive was chosen in the settings, or it was mounted: models, thumbnails,
    /// surfaces, the sky, the list of models and the road pieces are read from it from now on.
    pub fn work_drive_changed(&mut self) {
        let root = self.settings.tools.work_drive.clone();
        dayz_road_tool::drive::set(&root);
        self.surfaces = models::scan_surfaces(&root);
        self.surface_catalog = Arc::new(dz_core::surfaces::SurfaceCatalog::load(&root));
        self.step_sounds = read_step_sounds(&root);
        self.sky = Default::default();
        self.db = ModelDb::new(root);
        self.db.load_disk_cache(&data_dir().join("model_info_cache.bin"));
        self.loader = ModelLoader::new(self.db.clone(), self.ctx.clone());
        self.thumbs = Thumbnails::new(self.db.clone(), data_dir().join("thumbnails"), self.ctx.clone());
        self.rescan_assets();
        self.scan_roads();
        self.map_cfg_assets_key = Default::default();
        self.map_cfg_preview = None;
        self.sync_map_config_assets();
        self.reload_layer_textures();
    }

    /// Removes all cached object thumbnails from disk and memory so they regenerate fresh.
    pub fn clear_thumbnail_cache(&mut self) {
        let removed = self.thumbs.clear_cache();
        self.ctx.request_repaint();
        self.info(tf("Cleared {0} cached thumbnails", &[&removed.to_string()]));
    }

    /// Opens the asset browser at the model of an object.
    pub fn show_in_browser(&mut self, path: &str) {
        self.browser.reveal(path);
        self.bottom = BottomTab::Content;
    }

    /// Finds an object preset by id in the user library or the built-in ones.
    pub fn object_preset(&self, id: u64) -> Option<&dz_core::library::ObjectPreset> {
        self.library.objects.iter().find(|p| p.id == id).or_else(|| self.built_in_objects.iter().find(|p| p.id == id))
    }

    /// User object presets followed by the built-in ones.
    pub fn all_object_presets(&self) -> Vec<dz_core::library::ObjectPreset> {
        let mut out = self.library.objects.clone();
        out.extend(self.built_in_objects.iter().cloned());
        out
    }

    /// Display name of an object preset (translated for built-in presets).
    pub fn object_preset_name(&self, p: &dz_core::library::ObjectPreset) -> String {
        if p.is_built_in() { crate::i18n::t(&p.name) } else { p.name.clone() }
    }

    /// Finds a prefab by id in the user library or the built-in ones.
    pub fn prefab(&self, id: u64) -> Option<&dz_core::library::Prefab> {
        self.library.prefabs.iter().find(|p| p.id == id).or_else(|| self.built_in_prefabs.iter().find(|p| p.id == id))
    }

    /// Display name of a prefab (translated for built-in prefabs).
    pub fn prefab_name(&self, p: &dz_core::library::Prefab) -> String {
        if p.is_built_in() { crate::i18n::t(&p.name) } else { p.name.clone() }
    }

    /// Opens the asset browser where a field of a panel asked it to (see `slots`): at a model,
    /// an object preset or a forest preset, selected.
    pub fn reveal_asked(&mut self, ctx: &egui::Context) {
        use crate::asset_browser::Pick;
        let Some(pick) = crate::slots::take_reveal(ctx) else { return };
        match &pick {
            Pick::Model(m) => self.show_in_browser(&m.clone()),
            Pick::Preset(id) => {
                let Some(p) = self.object_preset(*id).cloned() else { return };
                let source = if let Some(cat) = p.built_in_category() {
                    crate::asset_browser::built_in_object_source(cat)
                } else {
                    let home = self.library.library_home(&p.folder, dz_core::library::LibraryItem::Preset).to_string();
                    crate::asset_browser::library_source_of(&home, dz_core::library::PRESETS_ROOT)
                };
                self.browser.show_pick(source, pick);
                self.bottom = BottomTab::Content;
            }
            Pick::Forest(n) => {
                let own = self.library.forest_presets.iter().any(|p| p.name == *n);
                self.browser.show_pick(crate::asset_browser::forest_source(own), pick);
                self.bottom = BottomTab::Content;
            }
            _ => {}
        }
    }

    /// The model of the first selected object.
    pub fn selected_model(&self) -> Option<String> {
        let d = self.doc.as_ref()?;
        let o = self.selection.iter().next().and_then(|id| d.world.objects.get(*id))?;
        Some(d.world.objects.model_path(o).to_string())
    }

    pub fn rescan_assets(&mut self) {
        let (tx, rx) = channel();
        let root = self.settings.tools.work_drive.clone();
        let tops = self.settings.asset_roots.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let cancel = AtomicBool::new(false);
            let _ = tx.send(dz_core::assets::scan(&root, &tops, &cancel));
            ctx.request_repaint();
        });
        self.assets_rx = Some(rx);
    }

    /// Everything a road or track depends on besides its own waypoints.
    pub fn route_request(&self, family: String, points: Vec<[f32; 2]>, terrain_route: bool, settings: dayz_road_tool::document::RoutingSettings) -> gen::RouteRequest {
        let world = self.doc.as_ref().map(|d| &d.world);
        let forbidden = self.line.forbidden.and_then(|i| world?.shape_layers.get(i)).map(|l| l.shapes.iter().filter(|s| s.kind == ShapeKind::Polygon).map(|s| s.points.clone()).collect()).unwrap_or_default();
        let roads = world.map(|w| w.routes.iter().filter(|r| !dayz_road_tool::rails::is_track_family(&r.family)).map(|r| r.centerline.clone()).collect()).unwrap_or_default();
        gen::RouteRequest { motorway: None, family, points, terrain_route, settings, forbidden, roads, start: None, laid: Vec::new(), decks: Vec::new(), water: world.map(|w| gen::InlandWater::of(w, &self.db)).unwrap_or_default() }
    }

    /// Makes the terrain modifier of a route match its line and options. Returns what to undo.
    pub(crate) fn sync_route_modifier(&mut self, i: usize) -> Option<Vec<dz_core::world::TerrainModifier>> {
        let doc = self.doc.as_mut()?;
        let route = doc.world.routes.get(i)?.clone();
        let before = doc.world.modifiers.clone();
        let mut area: Option<Rect> = None;
        let at = route.modifier.and_then(|id| doc.world.modifiers.iter().position(|m| m.id == id));
        if let Some(k) = at {
            area = doc.world.modifier_rect(&doc.world.modifiers[k]);
        }
        let id = route.modifier.unwrap_or_else(|| doc.world.new_modifier_id());
        let decks = route_decks(&doc.world, i);
        let built = route.grade.then(|| gen::road_modifier(&doc.world.ground(), id, &route.name, &route.centerline, route.grade_width, route.grade_falloff, &decks, &route.grading, &route.profile)).flatten();
        match (built, at) {
            (Some(m), Some(k)) => doc.world.modifiers[k] = m,
            (Some(m), None) => {
                doc.world.modifiers.push(m);
                doc.world.routes[i].modifier = Some(id);
            }
            (None, Some(k)) => {
                doc.world.modifiers.remove(k);
                doc.world.routes[i].modifier = None;
            }
            (None, None) => return None,
        }
        if let Some(m) = doc.world.modifiers.iter().find(|m| Some(m.id) == doc.world.routes[i].modifier) {
            if let Some(r) = doc.world.modifier_rect(m) { area = Some(area.map_or(r, |a| a.union(r))); }
        }
        let r = area?;
        doc.world.recompose(Some(r));
        self.height_changed(r);
        Some(before)
    }

    /// Grades again the roads that run over a terrain stamp in the square of world metres
    /// `[x0, z0, x1, z1]`, so they follow the ground it shapes.
    pub(crate) fn regrade_routes_in(&mut self, area: [f32; 4]) {
        let Some(doc) = &self.doc else { return };
        let hit: Vec<usize> = doc.world.routes.iter().enumerate().filter(|(_, r)| r.grade && r.centerline.iter().any(|p| p[0] >= area[0] && p[0] <= area[2] && p[1] >= area[1] && p[1] <= area[3])).map(|(i, _)| i).collect();
        for i in hit {
            self.sync_route_modifier(i);
        }
    }

    /// Also makes the roads that cross route `i` meet it, and keeps tracks over road banks.
    pub(crate) fn sync_route_and_crossings(&mut self, i: usize) -> Option<Vec<dz_core::world::TerrainModifier>> {
        use dayz_road_tool::rails::is_track_family as track;
        let mut before = self.sync_route_modifier(i);
        let doc = self.doc.as_ref()?;
        let routes = &doc.world.routes;
        let (rail, line) = (track(&routes.get(i)?.family), routes.get(i)?.centerline.clone());
        let flat: Vec<[f32; 3]> = line.iter().map(|p| [p[0], p[1], 0.0]).collect();
        // Roads give way to tracks, and later roads to earlier ones.
        let crossing: Vec<usize> = (0..routes.len())
            .filter(|j| *j != i && !track(&routes[*j].family) && (rail || *j > i) && !gen::crossing_decks(&routes[*j].centerline, &flat, &[], 0.0, &[]).is_empty())
            .collect();
        for j in crossing {
            let b = self.sync_route_modifier(j);
            before = before.or(b);
        }
        let doc = self.doc.as_mut()?;
        let is_track = |m: &dz_core::world::TerrainModifier| doc.world.routes.iter().any(|r| r.modifier == Some(m.id) && track(&r.family));
        let tracks: Vec<bool> = doc.world.modifiers.iter().map(is_track).collect();
        // Tracks come last, so the banks of a road never bury them.
        let first_track = tracks.iter().position(|t| *t).unwrap_or(tracks.len());
        if tracks[first_track..].iter().any(|t| !*t) {
            before.get_or_insert_with(|| doc.world.modifiers.clone());
            let (rails, others): (Vec<_>, Vec<_>) = std::mem::take(&mut doc.world.modifiers).into_iter().zip(tracks).partition(|(_, t)| *t);
            doc.world.modifiers = others.into_iter().chain(rails).map(|(m, _)| m).collect();
            doc.world.recompose(None);
            self.whole_height_changed();
        }
        before
    }

    /// Width, blend or on/off of a route's levelling changed.
    /// Notes the routes and modifiers as they were before the grading of a route is changed,
    /// once for a whole drag of its sliders or a typed value.
    pub fn begin_grading_edit(&mut self, routes: Vec<dz_core::world::RoadRoute>) {
        if self.grading_edit.is_none() {
            if let Some(d) = &self.doc {
                self.grading_edit = Some((routes, d.world.modifiers.clone()));
            }
        }
    }

    /// Once the sliders are let go and nothing is being typed, the grading change becomes one
    /// step of the history, which brings back both the values and the terrain.
    pub fn finish_grading_edit(&mut self, ctx: &egui::Context) {
        if self.grading_edit.is_none() || ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input() {
            return;
        }
        let (routes, modifiers) = self.grading_edit.take().unwrap();
        let Some(d) = &mut self.doc else { return };
        let label = t("Terrain under the road");
        d.history.push(label.clone(), Change::Routes(routes));
        d.history.push(label.clone(), Change::Modifiers(modifiers));
        d.history.group_last(2, label);
    }

    /// Sets the mask colour of a surface layer; the change is undone as one step with the rest
    /// of the drag in the picker.
    pub fn set_layer_colour(&mut self, layer: usize, colour: [u8; 3]) {
        let Some(d) = &mut self.doc else { return };
        if d.world.layers.get(layer).is_none_or(|l| l.color == colour) { return; }
        if self.layer_colour_edit.is_none() { self.layer_colour_edit = Some(d.world.layers.clone()); }
        d.world.layers[layer].color = colour;
        d.history.revision += 1;
        self.push_palette();
    }

    /// Puts a finished change of mask colours in the undo history.
    pub fn finish_layer_colour_edit(&mut self, ctx: &egui::Context) {
        if self.layer_colour_edit.is_none() || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let before = self.layer_colour_edit.take().unwrap();
        let Some(d) = &mut self.doc else { return };
        if before != d.world.layers { d.history.push(t("Mask colour"), Change::SurfaceLayers(before)); }
    }

    pub fn route_grading_changed(&mut self, i: usize) {
        self.sync_route_and_crossings(i);
        if let Some(d) = &mut self.doc { d.history.revision += 1; }
    }

    /// Builds a route in the background. `target` is the route being re-fitted, and `before`
    /// the waypoints it goes back to when no fit is found.
    pub fn start_route(&mut self, req: gen::RouteRequest, target: Option<usize>, before: Option<Vec<[f32; 2]>>, grade: bool) {
        // New routes take the option from the tool; existing ones keep their own.
        let Some(doc) = &self.doc else { return };
        let mut lite = doc.world.lite();
        let catalog = self.road_catalog.clone();
        let db = self.db.clone();
        self.spawn(t("Building road"), move |job| {
            let built = gen::build_route(&mut lite, &db, &req, &catalog, job);
            let models: Vec<String> = lite.objects.models.iter().map(|m| m.path.clone()).collect();
            Ok(Box::new(move |app: &mut App| match built {
                Ok(road) => app.store_route(req, road, models, target, before, grade),
                Err(e) => {
                    if let (Some(i), Some(points), Some(d)) = (target, before, &mut app.doc) {
                        if let Some(r) = d.world.routes.get_mut(i) { r.points = points; }
                    }
                    match &mut app.route_tally {
                        Some(t) => t.1 += 1,
                        None => app.error(format!("{e:#}")),
                    }
                }
            }) as Finish)
        });
    }

    fn store_route(&mut self, req: gen::RouteRequest, road: gen::RoadResult, models: Vec<String>, target: Option<usize>, before: Option<Vec<[f32; 2]>>, grade: bool) {
        let Some(doc) = &mut self.doc else { return };
        let mut previous = doc.world.routes.clone();
        let old = target.and_then(|i| doc.world.routes.get(i)).map(|r| r.objects.clone()).unwrap_or_default();
        let layer = old.first().and_then(|id| doc.world.objects.get(*id)).map(|o| o.layer()).unwrap_or_else(|| doc.world.target_layer());
        let mut change = Vec::with_capacity(old.len() + road.objects.len());
        for id in old {
            if let Some(o) = doc.world.objects.remove(id) {
                change.push((id, Some(o), None));
            }
        }
        let map: Vec<u32> = models.iter().map(|m| doc.world.objects.intern(m)).collect();
        let mut ids = Vec::with_capacity(road.objects.len());
        for mut o in road.objects {
            o.model = map[o.model as usize];
            o.set_layer(layer);
            let id = doc.world.objects.insert(o);
            change.push((id, None, Some(o)));
            ids.push(id);
        }
        // A road drawn over a track that is already there gets its deck here.
        let mut no_deck = 0;
        let lines = match &req.motorway {
            Some(m) => [m.gap * 0.5, -m.gap * 0.5].map(|by| dz_core::road_net::motorway::beside(&road.centerline, by)).to_vec(),
            None => vec![road.centerline.clone()],
        };
        for line in lines.iter().filter(|_| !dayz_road_tool::rails::is_track_family(&req.family)) {
            let (decks, skipped) = gen::decks_over_tracks(&doc.world, &self.db, line, &road.decks);
            no_deck += skipped;
            for (path, mut o) in decks {
                o.model = doc.world.objects.intern(&path);
                o.set_layer(layer);
                let id = doc.world.objects.insert(o);
                change.push((id, None, Some(o)));
                ids.push(id);
            }
        }
        let center = road.centerline;
        let index = match target.filter(|i| *i < doc.world.routes.len()) {
            Some(i) => {
                if let (Some(p), Some(points)) = (previous.get_mut(i), before) { p.points = points; }
                let r = &mut doc.world.routes[i];
                (r.points, r.centerline, r.objects, r.family, r.terrain_route, r.settings) = (req.points, center.clone(), ids, req.family, req.terrain_route, req.settings);
                r.grade |= !road.decks.is_empty();
                r.decks = road.decks;
                r.profile = road.profile;
                r.parts = road.parts;
                r.motorway = req.motorway;
                i
            }
            None => {
                let n = doc.world.routes.len() + 1;
                let kind = if req.motorway.is_some() { "Motorway" } else if dayz_road_tool::rails::is_track_family(&req.family) { "Track" } else { "Road" };
                // Pieces kept while drawing live stay a live road; laid by hand or a ring, they
                // are changed piece by piece.
                let method = if req.laid.is_empty() || (self.line.draw == crate::road_draw::RoadDraw::Live && !self.line.roundabout_armed) { self.line.draw } else { crate::road_draw::RoadDraw::Parts };
                doc.world.routes.push(dz_core::world::RoadRoute { name: format!("{kind} {n}"), family: req.family, points: req.points, centerline: center.clone(), objects: ids, id: dz_core::library::new_id(), grading: self.line.grading, profile: road.profile, decks: road.decks.clone(), terrain_route: req.terrain_route, settings: req.settings, grade: grade || !road.decks.is_empty(), grade_width: self.line.grade_width + req.motorway.as_ref().map_or(0.0, |m| m.gap + 3.0), grade_falloff: self.line.grade_falloff, modifier: None, parts: road.parts.clone(), fitted: Vec::new(), method, motorway: req.motorway });
                doc.world.routes.len() - 1
            }
        };
        // A designed line stands on its earthworks.
        if !doc.world.routes[index].profile.is_empty() { doc.world.routes[index].grade = true; }
        doc.world.routes[index].fitted = doc.world.routes[index].points.clone();
        let label = t("Build road");
        doc.history.push(label.clone(), Change::Objects(change));
        doc.history.push(label.clone(), Change::Routes(previous));
        doc.dirty.objects = true;
        self.line.selected_route = Some(index);
        let parts = match self.sync_route_and_crossings(index) {
            Some(before) => {
                self.doc.as_mut().unwrap().history.push(label.clone(), Change::Modifiers(before));
                3
            }
            None => 2,
        };
        // The barriers of a motorway stand on the ground shaped for it.
        let doc = self.doc.as_mut().unwrap();
        let barriers = dz_core::road_net::motorway::route_barriers(&doc.world, &doc.world.routes[index]);
        let parts = if barriers.is_empty() { parts } else {
            let mut change = Vec::with_capacity(barriers.len());
            for (path, mut o) in barriers {
                o.model = doc.world.objects.intern(&path);
                o.set_layer(layer);
                let id = doc.world.objects.insert(o);
                change.push((id, None, Some(o)));
            }
            doc.world.routes[index].objects.extend(change.iter().map(|c| c.0));
            doc.history.push(label.clone(), Change::Objects(change));
            parts + 1
        };
        doc.history.group_last(parts, label);
        if no_deck > 0 {
            self.warn(t("The road crosses a track on a bend or too obliquely, so no level crossing was laid there"));
        }
    }

    /// Fits the whole of a route again, bridges and all, as it was built: what "Fit again"
    /// does, whatever is kept when points are moved.
    pub fn fit_route_again(&mut self, i: usize, before: Vec<[f32; 2]>) {
        let Some(r) = self.doc.as_ref().and_then(|d| d.world.routes.get(i)).cloned() else { return };
        if self.task.is_some() {
            if let Some(d) = &mut self.doc { d.world.routes[i].points = before; }
            self.warn(t("Another task is still running"));
            return;
        }
        let req = gen::RouteRequest { motorway: r.motorway, ..self.route_request(r.family, r.points, r.terrain_route, r.settings) };
        self.start_route(req, Some(i), Some(before), false);
    }

    /// Fits the models of a route again after its waypoints or settings changed.
    pub fn refit_route(&mut self, i: usize, before: Vec<[f32; 2]>) {
        let Some(r) = self.doc.as_ref().and_then(|d| d.world.routes.get(i)).cloned() else { return };
        if self.task.is_some() {
            if let Some(d) = &mut self.doc { d.world.routes[i].points = before; }
            self.warn(t("Another task is still running"));
            return;
        }
        // Both carriageways of a motorway are laid anew.
        if r.motorway.is_some() {
            let req = gen::RouteRequest { motorway: r.motorway, ..self.route_request(r.family, r.points, r.terrain_route, r.settings) };
            self.start_route(req, Some(i), Some(before), false);
            return;
        }
        // A route edited live is built as its preview showed it: all of it fitted again.
        if self.line.extend_only && r.method != crate::road_draw::RoadDraw::Live {
            if let Some((at_end, from)) = extension(&r) {
                self.extend_route(i, at_end, from, before);
                return;
            }
        }
        // With pieces kept, only the stretch from the first changed point is fitted again.
        if self.line.live_keep {
            if let Some((kept, covered)) = crate::road_draw::route_kept(&r, &before, &r.points, &self.road_catalog) {
                if let Ok(parts) = crate::road_draw::fit_kept(&kept, covered, &r.points, &r.family, &self.road_catalog, &r.settings, crate::road_draw::cap_tail(self, &r.family)) {
                    let mut req = self.route_request(r.family, r.points, false, r.settings);
                    req.laid = parts;
                    self.start_route(req, Some(i), Some(before), false);
                    return;
                }
            }
        }
        let req = gen::RouteRequest { motorway: r.motorway, ..self.route_request(r.family, r.points, r.terrain_route, r.settings) };
        self.start_route(req, Some(i), Some(before), false);
    }

    /// Takes waypoint `p` off route `i` and fits the route again without it. A route keeps
    /// at least two points, and one laid piece by piece is changed by its pieces instead.
    pub fn delete_route_point(&mut self, i: usize, p: usize) {
        let Some(r) = self.doc.as_ref().and_then(|d| d.world.routes.get(i)) else { return };
        if r.method == crate::road_draw::RoadDraw::Parts {
            self.warn(t("A road laid piece by piece is changed by its pieces"));
            return;
        }
        if r.points.len() <= 2 || p >= r.points.len() {
            self.warn(t("A route needs at least two points"));
            return;
        }
        if self.task.is_some() {
            self.warn(t("Another task is still running"));
            return;
        }
        let before = r.points.clone();
        crate::viewport::remember_fit(self, i);
        if let Some(d) = &mut self.doc { d.world.routes[i].points.remove(p); }
        self.line.selected_point = None;
        self.live.shown = None;
        self.refit_route(i, before);
    }

    /// Fits only the stretch added at one end of route `i`, from its open end, and joins it
    /// to the models already there. `from` is how many of the new waypoints come first.
    fn extend_route(&mut self, i: usize, at_end: bool, new: Vec<[f32; 2]>, before: Vec<[f32; 2]>) {
        let Some(r) = self.doc.as_ref().and_then(|d| d.world.routes.get(i)).cloned() else { return };
        let catalog = self.road_catalog.clone();
        // The open end, with its end piece taken off: from the pieces the route keeps, or for
        // a route imported or built before it kept them, from its models.
        let mut parts = r.parts.clone();
        let found = if parts.is_empty() {
            self.open_end_from_objects(&r, at_end)
        } else {
            let cap = if at_end { parts.last() } else { parts.first() }.filter(|p| dayz_road_tool::roads::is_cap(p, &catalog)).cloned();
            if cap.is_some() {
                if at_end { parts.pop(); } else { parts.remove(0); }
            }
            let port = if at_end { dayz_road_tool::roads::endpoint(&parts, &catalog) } else { dayz_road_tool::roads::startpoint(&parts, &catalog) };
            port.ok().map(|port| (port, cap.and_then(|c| self.cap_object(&r, &c))))
        };
        let Some((port, cap)) = found else {
            self.warn(t("The open end of the route was not found among its models, so the whole route is fitted again"));
            let req = gen::RouteRequest { motorway: r.motorway, ..self.route_request(r.family, r.points, r.terrain_route, r.settings) };
            self.start_route(req, Some(i), Some(before), false);
            return;
        };
        // The road leaves the old end along its heading and turns towards the new points on a
        // curve it can take, so a point ahead of the end gives that curve room.
        let mut points = vec![[port.p[0] as f32, port.p[1] as f32]];
        if let Some(&next) = new.first() {
            let (dx, dz) = (next[0] as f64 - port.p[0], next[1] as f64 - port.p[1]);
            let dist = dx.hypot(dz);
            let turn = (port.outward[0] * dz - port.outward[1] * dx).atan2(port.outward[0] * dx + port.outward[1] * dz).abs();
            if dist > 1.0 && turn > 0.05 {
                // The curve's tangent may take at most 45 % of each leg next to it.
                let ahead = (r.settings.min_radius * (turn * 0.55).min(1.3).tan() / 0.4 + 2.0).min(dist * 0.5);
                points.push([(port.p[0] + port.outward[0] * ahead) as f32, (port.p[1] + port.outward[1] * ahead) as f32]);
            }
        }
        points.extend(new);
        let mut req = self.route_request(r.family.clone(), points, r.terrain_route, r.settings.clone());
        req.start = Some(port);
        let Some(doc) = &self.doc else { return };
        let mut lite = doc.world.lite();
        let db = self.db.clone();
        self.spawn(t("Extending road"), move |job| {
            let built = gen::build_route(&mut lite, &db, &req, &catalog, job);
            let models: Vec<String> = lite.objects.models.iter().map(|m| m.path.clone()).collect();
            Ok(Box::new(move |app: &mut App| match built {
                Ok(road) => app.store_extension(i, at_end, cap, parts, road, models),
                Err(e) => {
                    if let Some(d) = &mut app.doc {
                        if let Some(r) = d.world.routes.get_mut(i) { r.points = before; }
                    }
                    app.error(format!("{}: {e:#}", t("The new stretch could not be fitted; Fit again with the option off fits the whole route")));
                }
            }) as Finish)
        });
    }

    /// Joins a stretch fitted from one end of route `i` to it: its end piece goes, the new
    /// models come, and everything else stays as it was.
    /// The object of an end piece the route keeps among its pieces.
    pub(crate) fn cap_object(&self, r: &dz_core::world::RoadRoute, cap: &dayz_road_tool::roads::PlacedPart) -> Option<u32> {
        let w = &self.doc.as_ref()?.world;
        // Where the piece stands as an object, opening or closing the road, set as the editor
        // sets it or as road tools do.
        let mut spots = vec![cap.position, gen::closing_cap(cap.position, cap.rotation).0];
        if let Some((layout, length)) = self.cap_layout(&cap.model) {
            spots.extend([false, true].map(|closing| gen::cap_pose(cap.position, cap.rotation, closing, layout, length).0));
        }
        r.objects.iter().copied().filter(|id| w.objects.get(*id).is_some_and(|o| w.objects.model_path(o).to_ascii_lowercase().ends_with(&cap.model.to_ascii_lowercase()))).min_by(|a, b| {
            let d = |id: &u32| { let o = w.objects.get(*id).unwrap(); spots.iter().map(|p| (o.x as f64 - p[0]).hypot(o.z as f64 - p[1])).fold(f64::MAX, f64::min) };
            d(a).total_cmp(&d(b))
        })
    }

    /// How the road of end piece `model` of the road catalog lies along it, and the span of its ports.
    pub fn cap_layout(&self, model: &str) -> Option<(dz_core::model_info::CapLayout, f64)> {
        gen::cap_layout(&self.db, &self.road_catalog, model, r"dz\structures\roads\parts")
    }

    /// The open end of a route that keeps no pieces, from the model at that end of its centre
    /// line: where the road goes on and which way, and the end piece to take off there.
    pub(crate) fn open_end_from_objects(&self, r: &dz_core::world::RoadRoute, at_end: bool) -> Option<(dayz_road_tool::geometry::Port, Option<u32>)> {
        use dayz_road_tool::geometry::Port;
        use dayz_road_tool::roads::{endpoint, startpoint, PlacedPart};
        let w = &self.doc.as_ref()?.world;
        let line: Vec<[f64; 2]> = r.centerline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        if line.len() < 2 { return None; }
        let end = if at_end { *line.last()? } else { line[0] };
        let to_line = |p: [f64; 2]| line.windows(2).map(|s| {
            let (ab, ap) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [p[0] - s[0][0], p[1] - s[0][1]]);
            let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-9)).clamp(0.0, 1.0);
            (p[0] - s[0][0] - ab[0] * t).hypot(p[1] - s[0][1] - ab[1] * t)
        }).fold(f64::MAX, f64::min);
        let mut best: Option<(f64, Port, Option<u32>)> = None;
        for id in &r.objects {
            let Some(o) = w.objects.get(*id) else { continue };
            if (o.x as f64 - end[0]).hypot(o.z as f64 - end[1]) > 40.0 { continue; }
            let path = w.objects.model_path(o);
            let file = path.rsplit('\\').next().unwrap_or(path).to_ascii_lowercase();
            let Some(item) = self.road_catalog.iter().find(|c| c.path.rsplit(['\\', '/']).next().unwrap_or(&c.path).eq_ignore_ascii_case(&file)) else { continue };
            let cap = item.category == 6;
            // The object stands at the piece's origin, or at its middle for pieces fitted to the ground.
            let c = self.db.get(path).center;
            let m = dz_core::objects::rotation(o.yaw, o.pitch, o.roll, 1.0);
            let origins = [[o.x as f64, o.z as f64], [(o.x + m[0][0] * c[0] + m[2][0] * c[2]) as f64, (o.z + m[0][2] * c[0] + m[2][2] * c[2]) as f64]];
            for origin in origins {
                // An end piece may stand as the editor sets it or as road tools do.
                let laid = if cap { self.cap_layout(&item.path) } else { None };
                for (closing, editor) in [(false, false), (true, false), (false, true), (true, true)] {
                    if (closing || editor) && !cap { continue; }
                    let (position, rotation) = match (editor, laid) {
                        (true, Some((layout, length))) => gen::cap_placement(origin, o.yaw as f64, closing, layout, length),
                        (true, None) => continue,
                        (false, _) if closing => gen::closing_cap_placement(origin, o.yaw as f64),
                        (false, _) => (origin, o.yaw as f64),
                    };
                    let part = [PlacedPart { model: item.path.clone(), reverse: false, position, rotation }];
                    let (Ok(entry), Ok(exit)) = (startpoint(&part, &self.road_catalog), endpoint(&part, &self.road_catalog)) else { continue };
                    for (open, inner) in [(exit, entry), (entry, exit)] {
                        let score = (open.p[0] - end[0]).hypot(open.p[1] - end[1]) + to_line(inner.p);
                        // Without its end piece the road goes on from the cap's inner side.
                        let found = if cap { (Port { p: inner.p, outward: [-inner.outward[0], -inner.outward[1]] }, Some(*id)) } else { (open, None) };
                        if best.as_ref().is_none_or(|b| score < b.0) { best = Some((score, found.0, found.1)); }
                    }
                }
            }
        }
        best.filter(|b| b.0 < 1.5).map(|b| (b.1, b.2))
    }

    fn store_extension(&mut self, i: usize, at_end: bool, cap: Option<u32>, kept: Vec<dayz_road_tool::roads::PlacedPart>, road: gen::RoadResult, models: Vec<String>) {
        let Some(doc) = &mut self.doc else { return };
        let Some(route) = doc.world.routes.get(i).cloned() else { return };
        let previous = doc.world.routes.clone();
        let mut change = Vec::new();
        let mut objects = route.objects.clone();
        // The end piece that closed the road where it now goes on.
        if let Some(id) = cap {
            if let Some(o) = doc.world.objects.remove(id) { change.push((id, Some(o), None)); }
            objects.retain(|x| *x != id);
        }
        let layer = route.objects.first().and_then(|id| doc.world.objects.get(*id)).map(|o| o.layer()).unwrap_or_else(|| doc.world.target_layer());
        let map: Vec<u32> = models.iter().map(|m| doc.world.objects.intern(m)).collect();
        for mut o in road.objects {
            o.model = map[o.model as usize];
            o.set_layer(layer);
            let id = doc.world.objects.insert(o);
            change.push((id, None, Some(o)));
            objects.push(id);
        }
        let r = &mut doc.world.routes[i];
        let mut line = road.centerline;
        let whole = !kept.is_empty();
        let nearest = |l: &[[f32; 2]], p: [f32; 2]| (0..l.len()).min_by(|a, b| { let d = |k: &usize| (l[*k][0] - p[0]).hypot(l[*k][1] - p[1]); d(a).total_cmp(&d(b)) }).unwrap_or(0);
        if at_end {
            if let Some(&joint) = line.first() { let k = nearest(&r.centerline, joint); r.centerline.truncate(k + 1); }
            r.centerline.extend(line.into_iter().skip(1));
            r.parts = if whole { kept.into_iter().chain(road.parts).collect() } else { Vec::new() };
            r.profile.extend(road.profile);
        } else {
            if let Some(&joint) = line.first() { let k = nearest(&r.centerline, joint); r.centerline.drain(..k); }
            line.reverse();
            line.pop();
            r.centerline = line.into_iter().chain(r.centerline.drain(..)).collect();
            r.parts = if whole { dayz_road_tool::roads::flip(&road.parts).into_iter().chain(kept).collect() } else { Vec::new() };
            let mut profile = road.profile;
            profile.reverse();
            r.profile = profile.into_iter().chain(r.profile.drain(..)).collect();
        }
        r.decks.extend(road.decks);
        r.objects = objects;
        r.fitted = r.points.clone();
        let label = t("Extend road");
        doc.history.push(label.clone(), Change::Objects(change));
        doc.history.push(label.clone(), Change::Routes(previous));
        doc.dirty.objects = true;
        let parts = match self.sync_route_and_crossings(i) {
            Some(before) => {
                self.doc.as_mut().unwrap().history.push(label.clone(), Change::Modifiers(before));
                3
            }
            None => 2,
        };
        self.doc.as_mut().unwrap().history.group_last(parts, label);
    }

    pub fn delete_route(&mut self, i: usize) {
        let Some(doc) = &mut self.doc else { return };
        if i >= doc.world.routes.len() { return; }
        let previous = doc.world.routes.clone();
        let route = doc.world.routes.remove(i);
        let change = route.objects.iter().filter_map(|id| doc.world.objects.remove(*id).map(|o| (*id, Some(o), None))).collect();
        doc.history.push(t("Delete route"), Change::Objects(change));
        doc.history.push(t("Delete route"), Change::Routes(previous));
        let mut parts = 2;
        if let Some(k) = route.modifier.and_then(|id| doc.world.modifiers.iter().position(|m| m.id == id)) {
            let before = doc.world.modifiers.clone();
            let area = doc.world.modifier_rect(&doc.world.modifiers[k]);
            doc.world.modifiers.remove(k);
            doc.history.push(t("Delete route"), Change::Modifiers(before));
            parts = 3;
            if let Some(r) = area {
                doc.world.recompose(Some(r));
                self.height_changed(r);
            }
        }
        let Some(doc) = &mut self.doc else { return };
        doc.history.group_last(parts, t("Delete route"));
        doc.dirty.objects = true;
        self.line.selected_route = None;
        self.line.selected_point = None;
        self.selection.retain(|id| self.doc.as_ref().is_some_and(|d| d.world.objects.get(*id).is_some()));
        self.selection_rev += 1;
    }

    /// Road types defined by the map's Terrain Builder project, when it has one.
    pub fn load_road_types(&mut self, project: PathBuf) {
        let drive = self.settings.tools.work_drive.clone();
        self.spawn(t("Reading road types"), move |_| {
            let mut catalog = gen::road_catalog_from_project(&project, &drive.join(gen::VANILLA_ROAD_FOLDERS[0]))?;
            anyhow::ensure!(!catalog.is_empty(), "{} defines no usable road types", project.display());
            gen::add_vanilla_roads(&mut catalog, &drive);
            catalog.extend(gen::rail_catalog());
            Ok(Box::new(move |app: &mut App| {
                let mut catalog = catalog;
                if let Some(d) = &app.doc {
                    gen::apply_catalog_edits(&mut catalog, &d.world.road_removed, &d.world.road_added, &dayz_road_tool::drive::roads_folder());
                }
                app.road_catalog = Arc::new(catalog);
                // Read again when the project opens, which changes nothing in it.
                if let Some(d) = app.doc.as_mut().filter(|d| d.world.road_project.as_ref() != Some(&project)) { d.world.road_project = Some(project); d.history.revision += 1; }
                app.sync_road_families();
            }) as Finish)
        });
    }

    /// Recomputes `road_families` from the loaded catalog plus the open project's custom roads
    /// and added road parts, and invalidates cached generated-road styles.
    pub fn sync_road_families(&mut self) {
        self.road_families = match &self.doc {
            Some(d) => gen::road_families_with_custom(&self.road_catalog, &d.world.custom_roads, &d.world.road_added),
            None => gen::road_families(&self.road_catalog),
        };
        if !self.road_families.contains(&self.line.family) {
            self.line.family = self.road_families.first().cloned().unwrap_or_default();
        }
        self.net.invalidate_styles();
    }

    pub(crate) fn scan_roads(&mut self) {
        let (tx, rx) = channel();
        let drive = self.settings.tools.work_drive.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            // The roads and crossroads of every map that comes with the game.
            let mut catalog = gen::vanilla_road_catalog(&drive);
            catalog.extend(gen::rail_catalog());
            let _ = tx.send(catalog);
            ctx.request_repaint();
        });
        self.road_rx = Some(rx);
    }

    /// Dedicated thread pool for background tasks (generators, exports, previews) so their
    /// parallel loops never contend with the global rayon pool used by the UI viewport.
    /// Leaves a couple of cores free for the UI thread and renderer.
    pub fn bg_pool() -> &'static rayon::ThreadPool {
        static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
        POOL.get_or_init(|| {
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
            let threads = cores.saturating_sub(2).max(1);
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .thread_name(|i| format!("dzwe-bg-{i}"))
                .build()
                .expect("background rayon pool")
        })
    }

    /// Starts a background task; `f` returns what to do with its result on the UI thread.
    pub fn spawn(&mut self, title: impl Into<String>, f: impl FnOnce(&Job) -> anyhow::Result<Finish> + Send + 'static) {
        let title = title.into();
        if self.task.is_some() {
            self.warn(t("Another task is still running"));
            return;
        }
        let job = Job::default();
        let (tx, rx) = channel();
        let (j, ctx) = (job.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Self::bg_pool().install(|| f(&j))));
            let r = match r {
                Ok(r) => r.map_err(|e| format!("{e:#}")),
                Err(e) if Job::was_stopped(&*e) => Err("Cancelled".to_string()),
                Err(_) => Err("Internal error".to_string()),
            };
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.task = Some(Task { title, job, rx, generator: None });
    }

    /// Says that the task just started is a generator, which Cancel stops wherever it is.
    pub fn task_is_generator(&mut self, writes_files: bool) {
        if let Some(task) = &mut self.task {
            task.job.stop_anywhere();
            task.generator = Some(writes_files);
        }
    }

    /// Lets a generator run once the work before it is done. One that waits already keeps its place.
    pub fn queue_generator(&mut self, id: u64) {
        if !self.gen_queue.contains(&id) { self.gen_queue.push_back(id); }
    }

    /// Stops the task that runs, and with it the generators and roads waiting after it. What is
    /// put in the queue later stays there.
    pub fn cancel_task(&mut self) {
        if let Some(task) = &self.task {
            task.job.cancel();
            // A generator that only computes is let go of at once: its thread ends by itself
            // and nothing takes its result.
            if task.generator == Some(false) {
                let title = task.title.clone();
                self.task = None;
                self.info(tf("{0}: stopped", &[&title]));
            }
        }
        self.gen_queue.clear();
        self.route_queue.clear();
        crate::library_ui::planner_ui::stop(self);
    }

    /// The next generator of the queue that can start now: none while the list of models is
    /// read, and Biomes, which may ask about surfaces, not over a dialog that is open.
    fn next_generator(&mut self) -> Option<u64> {
        if self.assets_rx.is_some() { return None; }
        let world = &self.doc.as_ref()?.world;
        // Those deleted while they waited are passed over.
        self.gen_queue.retain(|id| world.generators.iter().any(|g| g.id == *id));
        let id = *self.gen_queue.front()?;
        let asks = world.generators.iter().any(|g| g.id == id && matches!(g.kind, dz_core::library::GeneratorKind::Biomes(_)));
        if asks && !matches!(self.dialog, Dialog::None) { return None; }
        self.gen_queue.pop_front()
    }

    /// Works out where water flows again when a view shows it and the terrain has changed,
    /// at most every second and a half, so sculpting stays smooth.
    fn keep_flow(&mut self) {
        use crate::render::Shading;
        if self.shading3 != Shading::Flow && self.shading2 != Shading::Flow {
            return;
        }
        let Some(d) = &self.doc else { return };
        let h = &d.world.height;
        let key = {
            use std::hash::{Hash, Hasher};
            let mut s = std::collections::hash_map::DefaultHasher::new();
            (h.cols, h.rows, d.world.meta.sea_level.to_bits()).hash(&mut s);
            let step = (h.data.len() / 8192).max(1);
            for v in h.data.iter().step_by(step) {
                v.to_bits().hash(&mut s);
            }
            s.finish()
        };
        if key == self.flow_key || self.flow_at.is_some_and(|t| t.elapsed() < Duration::from_millis(1500)) {
            if key != self.flow_key {
                self.ctx.request_repaint_after(Duration::from_millis(1500));
            }
            return;
        }
        let small = dz_core::analysis::downsample(h, 1024);
        let wet = dz_core::analysis::wetness(&small, d.world.meta.sea_level);
        let data = wet.iter().map(|v| (v * 255.0).round() as u8).collect();
        self.renderer.lock().unwrap().set_flow(small.cols, small.rows, data);
        self.flow_key = key;
        self.flow_at = Some(Instant::now());
    }

    /// Keeps the object density heatmap texture current while either view shows `Shading::Density`.
    fn keep_density(&mut self) {
        let needed = (self.view_mode != ViewMode::Top && self.shading3 == Shading::Density)
            || (self.view_mode != ViewMode::Perspective && self.shading2 == Shading::Density);
        if !needed {
            return;
        }
        let Some(d) = &self.doc else { return };
        let rev = d.world.objects.revision;
        if rev == self.density_rev {
            return;
        }
        let grid = dz_core::analysis::DensityGrid::build(&d.world, 100.0, false);
        let data = grid.heatmap_u8(600.0);
        self.renderer.lock().unwrap().set_density(grid.cols, grid.rows, data);
        self.density_rev = rev;
    }

    pub fn tick(&mut self) {
        crate::mcp_bridge::poll(self);
        self.keep_flow();
        self.keep_density();
        crate::library_ui::biomes_ui::keep(self);
        crate::library_ui::landform_ui::keep(self);
        crate::library_ui::places_ui::keep(self);
        crate::library_ui::road_plan_ui::keep(self);
        crate::library_ui::rail_plan_ui::keep(self);
        crate::library_ui::planner_ui::keep_preview(self);
        crate::library_ui::keep_lakes_preview(self);
        crate::brush_ground::keep(self);
        self.sync_game_surfaces();
        self.warn_foreign_edits();
        let mut messages = Vec::new();
        let mut finished = None;
        let mut stopped = false;
        if let Some(task) = &self.task {
            messages = task.job.take_log();
            match task.rx.try_recv() {
                Ok(r) => {
                    // Some generators end with what they have when cancelled, or never look.
                    stopped = task.generator.is_some() && task.job.cancelled();
                    finished = Some((r, task.title.clone()));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.ctx.request_repaint_after(Duration::from_millis(100)),
                Err(_) => finished = Some((Err("Task stopped".to_string()), task.title.clone())),
            }
        }
        for m in messages {
            match m.strip_prefix(dz_core::WARN_MARK) {
                Some(w) => self.log.push(LogLine { text: w.to_string(), level: 1 }),
                None => self.log.push(LogLine { text: m, level: 0 }),
            }
        }
        if let Some((r, title)) = finished {
            self.task = None;
            let (well, pushed) = (r.is_ok() && !stopped, self.doc.as_ref().map_or(0, |d| d.history.pushed));
            match r {
                _ if stopped => self.info(tf("{0}: stopped", &[&title])),
                Ok(f) => {
                    f(self);
                    if self.status.is_empty() {
                        self.status = title.clone();
                    }
                }
                Err(e) => self.error(format!("{title}: {e}")),
            }
            crate::library_ui::planner_ui::task_ended(self, &title, well, pushed);
        }
        if self.task.is_none() {
            if let Some((family, points)) = self.route_queue.pop_front() {
                // Laid along the line as it is, without searching the terrain, and with bends
                // as tight as the road's own pieces allow.
                let mut settings = if dayz_road_tool::rails::is_track_family(&family) { self.line.rail_routing.clone() } else { self.line.routing.clone() };
                settings.min_radius = settings.min_radius.min(dz_core::real_terrain::ROAD_RADIUS as f64);
                let req = self.route_request(family, points, false, settings);
                self.route_tally.get_or_insert((0, 0)).0 += 1;
                self.start_route(req, None, None, true);
            } else if let Some((tried, failed)) = self.route_tally.take() {
                if failed > 0 {
                    self.warn(tf("{0} of {1} roads could not be fitted and stay as shapes", &[&failed.to_string(), &tried.to_string()]));
                } else {
                    self.info(tf("{0} roads built", &[&tried.to_string()]));
                }
            } else if let Some(id) = self.next_generator() {
                crate::library_ui::run_generator(self, id);
            }
        }
        crate::library_ui::planner_ui::keep(self);
        if self.assets_rx.as_ref().is_some_and(|r| {
            if let Ok(a) = r.try_recv() {
                self.assets = Arc::new(a);
                true
            } else {
                false
            }
        }) {
            self.assets_rx = None;
        }
        if let Some(r) = &self.road_rx {
            if let Ok(mut c) = r.try_recv() {
                if let Some(d) = &self.doc {
                    gen::apply_catalog_edits(&mut c, &d.world.road_removed, &d.world.road_added, &dayz_road_tool::drive::roads_folder());
                }
                self.road_catalog = Arc::new(c);
                self.sync_road_families();
                self.road_rx = None;
            }
        }
        let mut layer_updates = Vec::new();
        if let Some(rx) = &self.layer_rx {
            while let Ok(l) = rx.try_recv() {
                layer_updates.push(l);
            }
        }
        if !layer_updates.is_empty() {
            let mut r = self.renderer.lock().unwrap();
            for l in layer_updates {
                if self.layer_averages.len() <= l.index {
                    self.layer_averages.resize(l.index + 1, [128, 128, 128]);
                }
                self.layer_averages[l.index] = l.average;
                if self.layer_thumbs.len() <= l.index {
                    self.layer_thumbs.resize(l.index + 1, None);
                }
                self.layer_thumbs[l.index] = Some(self.ctx.load_texture(format!("surface_thumb_{}", l.index), layer_thumb(&l.rgba, 512, 64), egui::TextureOptions::LINEAR));
                r.set_layer(l.index, 512, l.rgba, l.normal);
            }
            drop(r);
            self.push_palette();
        }
        self.sync_map_config_assets();
        crate::sky::update(self);
        if let Some(rx) = &self.map_cfg_assets_rx {
            if let Ok(loaded) = rx.try_recv() {
                if loaded.key == self.map_cfg_assets_key {
                    self.map_cfg_asset_status = loaded.status;
                    self.map_cfg_ocean_nice = loaded.ocean_nice;
                    self.map_cfg_ocean_storm = loaded.ocean_storm;
                    self.renderer.lock().unwrap().set_map_config_textures(&loaded);
                }
                self.map_cfg_assets_rx = None;
            }
        }
        // Texture settings apply to what loads from now on, so a change loads the models again.
        let graphics = (self.settings.texture_size, self.settings.anisotropy);
        if self.applied_graphics != graphics {
            let first = self.applied_graphics == (0, 0);
            self.applied_graphics = graphics;
            self.loader.set_texture_limit(graphics.0);
            self.renderer.lock().unwrap().anisotropy = graphics.1 as f32;
            if !first {
                self.loader.reset();
                self.impostor_fits.clear();
                self.renderer.lock().unwrap().clear_models();
            }
        }
        {
            let mut r = self.renderer.lock().unwrap();
            r.shadow_size = self.settings.shadow_map as i32;
            r.model_memory = self.settings.model_memory as usize * (1 << 20);
        }
        self.proxies.poll();
        // Models the renderer let go of may be asked for again.
        let (evicted, still_loaded): (Vec<(u32, u8)>, Vec<bool>) = {
            let mut r = self.renderer.lock().unwrap();
            let ev = std::mem::take(&mut r.evicted);
            let loaded = ev.iter().map(|&(id, _)| r.best_lod(id, 0).is_some()).collect();
            (ev, loaded)
        };
        for (key, loaded) in evicted.into_iter().zip(still_loaded) {
            self.loader.forget(key);
            if !loaded {
                self.pick_meshes.remove(&key.0);
                self.loader.forget_pick(key.0);
            }
        }
        // Models arriving from the workers.
        {
            let (renderer, fits, picks) = (self.renderer.clone(), &mut self.impostor_fits, &mut self.pick_meshes);
            let more = self.loader.poll_budget(8, 3.0, |m, pick| {
                crate::viewport::remember_pick_mesh(picks, m.key, pick);
                if m.impostor.is_some() {
                    fits.insert(m.key.0, m.impostor_fit);
                }
                renderer.lock().unwrap().add_mesh(m);
            });
            if more {
                self.ctx.request_repaint();
            }
        }
        self.thumbs.poll(&self.ctx.clone());
        self.updater.tick(&self.ctx.clone());
        if let Some(s) = &mut self.session {
            if let Ok(Some(_)) = s.server.try_wait() {
                self.session = None;
                self.info(t("Test session ended"));
            }
        }
        self.keep_view_picture();
        if let Some(p) = &mut self.pending_save {
            if p.frames_left > 0 {
                p.frames_left -= 1;
                self.ctx.request_repaint();
            } else if self.save_job.is_none() {
                if let Some(p) = self.pending_save.take() {
                    self.start_save_async(p.target, p.autosave);
                }
            }
        }
        if let Some(job) = &self.save_job {
            match job.rx.try_recv() {
                Ok(Ok(())) => {
                    let job = self.save_job.take().unwrap();
                    if let Some(doc) = self.doc.as_mut().filter(|_| !job.left) {
                        doc.dir = Some(job.dir.clone());
                        if doc.history.revision == job.revision {
                            doc.dirty = Dirty::default();
                            doc.history.mark_saved();
                        }
                        if doc.world.objects.dead_slots() > 4096
                            && doc.world.objects.dead_slots() > doc.world.objects.len()
                            && !doc.history.references_object_slots()
                        {
                            let remap = doc.world.compact_objects();
                            self.selection = self.selection.iter().filter_map(|&id| remap.get(id as usize).copied().flatten()).collect();
                            self.selection_rev += 1;
                        }
                    }
                    self.saved_at = Some(Instant::now());
                    self.settings.remember(job.dir.clone());
                    self.settings.save();
                    self.info(tf("Saved {0}", &[&job.dir.display().to_string()]));
                    if let Some(v) = &mut self.view_picture {
                        v.dir = Some(job.dir);
                    }
                    if let Some(then) = self.after_save.take() {
                        self.leave(then);
                    }
                }
                Ok(Err(e)) => {
                    self.save_job = None;
                    self.after_save = None;
                    self.view_picture = None;
                    self.error(e);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => {
                    self.save_job = None;
                    self.after_save = None;
                }
            }
        }
        // The user was asked where to save it and did not say: nothing waits for a later save.
        if self.pending_save.is_none() && self.save_job.is_none() && !matches!(self.dialog, Dialog::ReplaceProject(_)) {
            self.after_save = None;
        }
        let every = self.settings.autosave_minutes;
        // Not while team work reads or writes the project, or while a save is already queued/running.
        if every > 0 && self.pending_save.is_none() && self.save_job.is_none() && !self.team.busy() && self.last_autosave.elapsed() > Duration::from_secs(every as u64 * 60) {
            self.last_autosave = Instant::now();
            if self.doc.as_ref().is_some_and(|d| d.history.dirty() && d.dir.is_some()) && self.stroke.is_none() {
                self.request_save(None, true);
            }
        }
        self.poll_deferred_load();
        if !self.settings.link_repair_notice_seen && matches!(self.dialog, Dialog::None) && self.task.is_none() {
            if let Some(doc) = self.doc.as_ref().filter(|d| d.dir.is_some()) {
                let w = &doc.world;
                if (!w.routes.is_empty() || !w.generators.is_empty() || !w.modifiers.is_empty())
                    && dz_core::repair::inspect_links(w).has_broken_links()
                {
                    self.settings.link_repair_notice_seen = true;
                    self.settings.save();
                    self.open_link_repair();
                }
            }
        }
        if let Some(rx) = &self.backup_job {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    self.backup_job = None;
                    self.info(tf("Backup saved: {0}", &[&path.display().to_string()]));
                }
                Ok(Err(e)) => {
                    self.backup_job = None;
                    self.error(tf("Backup failed: {0}", &[&e]));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => self.backup_job = None,
            }
        }
        if self.settings.backup_enabled && self.last_backup.elapsed() > Duration::from_secs(self.settings.backup_minutes.max(1) as u64 * 60) {
            self.last_backup = Instant::now();
            if self.doc.as_ref().is_some_and(|d| d.dir.is_some() && d.history.revision != self.backup_revision) && self.stroke.is_none() {
                self.start_backup(false);
            }
        }
    }

    /// Where the backups of the open project go.
    pub fn backup_root(&self) -> Option<PathBuf> {
        Some(self.backup_root_of(self.doc.as_ref()?.dir.as_ref()?))
    }

    pub fn open_link_repair(&mut self) {
        let Some(doc) = &self.doc else {
            self.warn(t("Open a project first."));
            return;
        };
        let report = dz_core::repair::inspect_links(&doc.world);
        let backups = doc.dir.as_deref().map(|d| dz_core::repair::scan_backup_links(&self.backup_root_of(d))).unwrap_or_default();
        self.dialog = Dialog::LinkRepair { report, backups, result: None };
    }

    pub fn run_link_repair(&mut self) {
        let (res, report, dir) = {
            let Some(doc) = &mut self.doc else { return };
            let res = dz_core::repair::repair_links(&mut doc.world);
            let report = dz_core::repair::inspect_links(&doc.world);
            if res.modifiers_linked > 0 || res.routes_linked > 0 || res.generators_linked > 0 {
                doc.history.revision += 1;
            }
            (res, report, doc.dir.clone())
        };
        let backups = dir.as_deref().map(|d| dz_core::repair::scan_backup_links(&self.backup_root_of(d))).unwrap_or_default();
        if res.modifiers_linked > 0 || res.routes_linked > 0 || res.generators_linked > 0 {
            self.outliner_rev += 1;
            self.info(tf(
                "Repaired {0} modifier link(s), {1} road(s) and {2} generator(s).",
                &[&res.modifiers_linked.to_string(), &res.routes_linked.to_string(), &res.generators_linked.to_string()],
            ));
        }
        self.dialog = Dialog::LinkRepair { report, backups, result: Some(res) };
    }

    /// Where the backups of the project in `dir` are.
    pub fn backup_root_of(&self, dir: &Path) -> PathBuf {
        if self.settings.backup_folder.is_empty() {
            dir.join("backups")
        } else {
            PathBuf::from(&self.settings.backup_folder).join(dir.file_name().unwrap_or_default())
        }
    }

    /// Opens the folder of the backups of the open project in Explorer.
    pub fn open_backups_folder(&self) {
        if let Some(root) = self.backup_root() {
            let _ = std::fs::create_dir_all(&root);
            self.open_folder(&root);
        }
    }

    /// Copies the project in the background, so that work can go on meanwhile.
    pub fn start_backup(&mut self, by_hand: bool) {
        if self.backup_job.is_some() {
            return;
        }
        self.ensure_mod_layers();
        let (Some(root), keep) = (self.backup_root(), self.settings.backup_keep.max(1) as usize) else {
            if by_hand { self.warn(t("Save the project first")); }
            return;
        };
        let Some(doc) = &mut self.doc else { return };
        let dir = doc.dir.clone().unwrap_or_default();
        // The satellite image is large and rarely changes: when it is on disk it is not copied.
        // Also skip derived runtime buffers (`height`, `road_cache`, `road_beds`, `tunnel_holes`).
        let on_disk = dir.join("satellite.rgb");
        let satellite_file = (!doc.dirty.satellite && doc.world.satellite.is_some() && on_disk.is_file()).then_some(on_disk);
        let copy = doc.world.clone_for_save(SaveParts {
            height: true,
            mask: true,
            satellite: satellite_file.is_none(),
            sat_mods: true,
            mask_mods: true,
            objects: true,
            road_cache: false,
        });
        self.backup_revision = doc.history.revision;
        let name = crate::settings::timestamp();
        let (tx, rx) = std::sync::mpsc::channel();
        self.backup_job = Some(rx);
        std::thread::spawn(move || {
            let result = project::write_backup(&copy, &root, &name, keep, satellite_file.as_deref()).map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
        });
    }

    pub fn push_palette(&mut self) {
        let Some(doc) = &self.doc else { return };
        let colors: Vec<[u8; 3]> = doc.world.layers.iter().map(|l| l.color).collect();
        let mut avg = self.layer_averages.clone();
        avg.resize(colors.len().max(avg.len()), [128, 128, 128]);
        self.renderer.lock().unwrap().set_palette(colors, avg);
    }

    /// Ground clutter of each surface layer, as the game would grow it: from the map's own
    /// surfaces, then those of the game.
    pub fn reload_clutter(&mut self) {
        let Some(doc) = &self.doc else { return };
        let cat = &self.surface_catalog;
        let own = &doc.world.meta.config.surfaces;
        // Models keep their index: the loaded meshes are found by it.
        let mut models: Vec<String> = std::mem::take(&mut self.clutter_models);
        self.clutter_layers = doc.world.layers.iter().map(|l| {
            let mut sum = 0.0;
            dz_core::surfaces::clutter_of(&l.texture, own, cat).into_iter().filter_map(|(name, p)| {
                sum += p;
                let kind = cat.clutter_kind(&name)?;
                let i = models.iter().position(|m| *m == kind.model).unwrap_or_else(|| {
                    models.push(kind.model.clone());
                    models.len() - 1
                });
                Some((i as u32, sum, kind.scale[0], kind.scale[1]))
            }).collect()
        }).collect();
        self.clutter_models = models;
        for v in [&mut self.view3, &mut self.view2, &mut self.view_mini] {
            v.invalidate();
        }
    }

    pub fn reload_layer_textures(&mut self) {
        self.reload_clutter();
        let Some(doc) = &self.doc else { return };
        let list: Vec<_> = doc.world.layers.iter().enumerate().take(64).map(|(i, l)| (i, l.texture.clone(), l.material.clone(), l.color)).collect();
        self.layer_rx = Some(models::load_layer_textures(self.settings.tools.work_drive.clone(), list, self.ctx.clone()));
    }

    /// Keeps Map config preview textures and ocean `.emat` materials in sync with the open world's config.
    pub fn sync_map_config_assets(&mut self) {
        let Some(doc) = &self.doc else { return };
        let resolved = dz_core::world_preview::ResolvedMapConfig::of(&doc.world.meta);
        let key = models::MapConfigAssetsKey::from_resolved(&self.settings.tools.work_drive, &resolved);
        if key != self.map_cfg_assets_key {
            self.map_cfg_assets_key = key.clone();
            self.map_cfg_assets_rx = Some(models::load_map_config_assets(key, self.ctx.clone()));
        }
    }

    /// Sets the 3D view's sun, time of day and overcast from the map's `startTime`, `startDate` and `latitude`.
    pub fn apply_map_config_lighting(&mut self) {
        let Some(doc) = &self.doc else { return };
        let r = dz_core::world_preview::ResolvedMapConfig::of(&doc.world.meta);
        self.time_of_day = r.start_hour.clamp(0.0, 24.0);
        self.overcast = 0.0;
        let shadow_range = self.settings.lighting.shadow_range;
        let exposure = self.settings.lighting.exposure;
        let mut l = crate::settings::Lighting::at(self.time_of_day, self.overcast, r.latitude, r.start_day);
        l.shadow_range = shadow_range;
        l.exposure = exposure;
        self.settings.lighting = l;
    }

    /// True while `mask.mods` and `satellite.mods` are still streaming in the background.
    pub fn mod_layers_loading(&self) -> bool {
        self.deferred_load.as_ref().is_some_and(|d| d.mod_layers_pending)
    }

    fn apply_deferred(&mut self, dir: &Path, msg: DeferredLoaded) {
        let same_doc = self.doc.as_ref().is_some_and(|d| d.dir.as_deref() == Some(dir));
        match msg {
            DeferredLoaded::Satellite { img, gpu_preview } => {
                if let Some(d) = &mut self.deferred_load {
                    d.satellite_pending = false;
                }
                if same_doc {
                    if let Some(doc) = &mut self.doc {
                        doc.world.satellite = Some(img);
                    }
                    self.detail_center = [f32::MIN, f32::MIN];
                    if let Some(gpu) = gpu_preview {
                        self.renderer.lock().unwrap().set_satellite_prepared(Some(gpu));
                    }
                    for v in [&mut self.view3, &mut self.view2, &mut self.view_mini] {
                        v.invalidate();
                    }
                }
            }
            DeferredLoaded::ModLayers(mask_mods, sat) => {
                if let Some(d) = &mut self.deferred_load {
                    d.mod_layers_pending = false;
                }
                if same_doc {
                    if let Some(doc) = &mut self.doc {
                        doc.world.mask_mods = mask_mods;
                        doc.world.sat = sat;
                    }
                }
            }
            DeferredLoaded::Error(e) => {
                if let Some(d) = &mut self.deferred_load {
                    d.satellite_pending = false;
                    d.mod_layers_pending = false;
                }
                self.error(e);
            }
        }
        if self.deferred_load.as_ref().is_some_and(|d| !d.satellite_pending && !d.mod_layers_pending) {
            self.deferred_load = None;
        }
    }

    fn poll_deferred_load(&mut self) {
        loop {
            let next = match &self.deferred_load {
                Some(d) => match d.rx.try_recv() {
                    Ok(msg) => Some((d.dir.clone(), Some(msg))),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Some((d.dir.clone(), None)),
                },
                None => None,
            };
            match next {
                Some((dir, Some(msg))) => self.apply_deferred(&dir, msg),
                Some((_, None)) => {
                    self.deferred_load = None;
                    break;
                }
                None => break,
            }
        }
    }

    /// Waits for background-loaded `satellite.rgb` before any build, export, or pixel read that
    /// needs full resolution. Does not wait for `mask.mods`/`satellite.mods`.
    pub fn ensure_satellite(&mut self) {
        while self.deferred_load.as_ref().is_some_and(|d| d.satellite_pending) {
            let (dir, msg) = {
                let d = self.deferred_load.as_ref().unwrap();
                (d.dir.clone(), d.rx.recv().ok())
            };
            match msg {
                Some(m) => self.apply_deferred(&dir, m),
                None => {
                    self.deferred_load = None;
                    break;
                }
            }
        }
    }

    /// Waits for background-loaded `satellite.rgb`, `mask.mods` and `satellite.mods` before any
    /// edit or save that needs them. No-op once background loading has finished.
    pub fn ensure_mod_layers(&mut self) {
        while self.deferred_load.is_some() {
            let (dir, msg) = {
                let d = self.deferred_load.as_ref().unwrap();
                (d.dir.clone(), d.rx.recv().ok())
            };
            match msg {
                Some(m) => self.apply_deferred(&dir, m),
                None => {
                    self.deferred_load = None;
                    break;
                }
            }
        }
    }

    /// Whether something of the open project would be lost if it was closed now.
    pub fn unsaved(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.history.dirty() || d.dir.is_none())
    }

    /// Does `then`, which closes the open project or opens another one in its place. Changes that
    /// are not saved are asked about first.
    pub fn leave_project(&mut self, then: impl FnOnce(&mut App) + 'static) {
        self.leave(Box::new(then));
    }

    fn leave(&mut self, then: Then) {
        // What runs now would end in the project opened next.
        if self.doc.is_some() && (self.task.is_some() || self.team.busy()) {
            self.warn(t("Another task is still running"));
            return;
        }
        if self.pending_save.is_some() || self.save_job.is_some() {
            self.after_save = Some(then);
            return;
        }
        crate::mission_ui::flush(self);
        if self.unsaved() && self.autoscript.as_ref().is_none_or(|s| s.asks) {
            self.dialog = Dialog::Unsaved(Some(then));
        } else {
            then(self);
        }
    }

    /// Saves the open project and then does `then`; nothing is done when it was not saved.
    pub fn save_and(&mut self, then: Then) {
        self.after_save = Some(then);
        self.request_save(None, false);
    }

    /// Closes the project and goes back to the start window.
    pub fn close_project(&mut self) {
        if self.doc.is_none() {
            return;
        }
        self.leave_project(|app| {
            app.forget_project();
            if let Some(old) = app.doc.take() {
                std::thread::spawn(move || drop(old));
            }
            app.renderer.lock().unwrap().clear_models();
            app.detached = false;
            app.saved_at = None;
            app.status.clear();
            app.launcher.page = crate::launcher::Page::Projects;
        });
    }

    /// Lets go of everything that belongs to the project that was open.
    fn forget_project(&mut self) {
        self.stop_walk();
        self.walk_drop_drag = false;
        self.deferred_load = None;
        if let Some(job) = &mut self.save_job {
            job.left = true;
        }
        // The surfaces as the game shows them go over the painted mask once the world is open.
        self.shown_game_surfaces = false;
        self.loader.reset();
        self.impostor_fits.clear();
        self.layer_averages.clear();
        self.map_cfg_assets_key = Default::default();
        self.map_cfg_assets_rx = None;
        self.map_cfg_asset_status = Default::default();
        self.map_cfg_ocean_nice = None;
        self.map_cfg_preview = None;
        self.map_cfg_ocean_storm = None;
        self.detail_center = [f32::MIN, f32::MIN];
        self.selection.clear();
        self.hidden_objects.clear();
        self.density_rev = u64::MAX;
        self.selected_modifiers.clear();
        self.selection_rev += 1;
        self.line.points.clear();
        self.mask_details.last = None;
        // What waited belongs to the project that was open before.
        self.planner.forget();
        self.gen_queue.clear();
        self.route_queue.clear();
        self.net.reset_for_world();
        self.shape.selection.clear();
        self.shape.vertices.clear();
        self.shape.points.clear();
        self.shape.draw_heights.clear();
        self.shape.gizmo_drag = None;
        self.shape.handle_drag = None;
        self.shape.move_from = None;
        self.shape.drag_before = None;
        self.line.selected_route = None;
        self.line.selected_point = None;
        self.line.point_drag = None;
        let old_pick = std::mem::take(&mut self.pick_meshes);
        if !old_pick.is_empty() {
            std::thread::spawn(move || drop(old_pick));
        }
        self.tile_limit = TileLimitState::default();
        self.selected_generator = None;
        self.sampling = None;
        self.sculpt.resize_confirm = false;
        self.paint.layer = 0;
        self.view3 = Default::default();
        self.view2 = Default::default();
        self.road_joins = Default::default();
    }

    /// Makes `world` the open document.
    pub fn open_world(&mut self, world: World, dir: Option<PathBuf>) {
        self.open_world_prepared(world, dir, None);
    }

    fn open_world_prepared(&mut self, world: World, dir: Option<PathBuf>, prepared: Option<PreparedWorld>) {
        self.forget_project();
        self.launcher.put_away();
        let (lod, (lo, hi), mask_upload, sat_upload) = match prepared {
            Some(p) => {
                let range = p.lod.min_max();
                (p.lod, range, Some(p.mask_upload), Some(p.sat_upload))
            }
            None => {
                let lod = TerrainLod::build(&world.height);
                let range = lod.min_max();
                (lod, range, None, None)
            }
        };
        let had_sat_preview = sat_upload.as_ref().is_some_and(|s| s.is_some());
        let side = world.meta.size_m();
        let resolved = dz_core::world_preview::ResolvedMapConfig::of(&world.meta);
        {
            let mut r = self.renderer.lock().unwrap();
            r.reset_terrain(&world.height);
            if let Some((w, h, data)) = mask_upload {
                r.set_mask_prepared(w, h, data);
            } else {
                r.set_mask(&world.mask);
            }
            r.set_holes(&world);
            if let Some(sat) = sat_upload {
                r.set_satellite_prepared(sat);
            } else {
                r.set_satellite(world.satellite.as_ref().filter(|s| !s.data.is_empty()));
            }
        }
        let center = resolved.center;
        self.top_center = center;
        self.top_mpp = side / 900.0;
        let ground = world.height.sample(center[0], center[1]).max(0.0);
        if let Some(cam) = world.meta.last_camera.as_ref().filter(|c| {
            c.pos.iter().all(|v| v.is_finite()) && c.yaw.is_finite() && c.pitch.is_finite()
        }) {
            self.camera.pos = cam.pos;
            self.camera.yaw = cam.yaw.to_radians();
            self.camera.pitch = cam.pitch.to_radians().clamp(-1.54, 1.54);
        } else {
            self.camera.pos = [(center[0] - side * 0.15).clamp(0.0, side), ground + side * 0.09, (center[1] - side * 0.2).clamp(0.0, side)];
            self.camera.look_at([center[0], ground, center[1]]);
        }
        let road_project = world.road_project.clone().filter(|p| p.is_file());
        if let Some(d) = &dir {
            self.settings.remember(d.clone());
            self.settings.save();
        }
        let name = world.meta.name.clone();
        self.sculpt.resize_size = world.meta.terrain_size;
        let pending_sat = dir.as_ref().and_then(|_| {
            world.satellite.as_ref().filter(|s| s.data.is_empty() && s.width > 0 && s.height > 0).map(|s| [s.width, s.height])
        });
        let pending_mods = dir
            .as_ref()
            .is_some_and(|d| world.mask_mods.is_empty() && world.sat.is_empty() && project::has_mod_layers(d));
        let deferred_dir = (pending_sat.is_some() || pending_mods).then(|| dir.clone()).flatten();
        let old_doc = self.doc.replace(Doc { world, dir, history: History::default(), lod, dirty: Dirty::default(), height_range: [lo, hi] });
        if let Some(old) = old_doc {
            std::thread::spawn(move || drop(old));
        }
        if let Some(d) = deferred_dir {
            let (tx, rx) = std::sync::mpsc::channel();
            let d_bg = d.clone();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                if let Some(dims) = pending_sat {
                    match project::load_satellite_file(&d_bg, dims) {
                        Ok(img) => {
                            let gpu_preview = if !had_sat_preview {
                                let preview = img.resized(project::SATELLITE_PREVIEW_MAX, project::SATELLITE_PREVIEW_MAX);
                                let _ = project::write_satellite_preview(&d_bg, dims, &preview);
                                Some(crate::render::prepare_satellite_rgba(&preview))
                            } else {
                                None
                            };
                            if tx.send(DeferredLoaded::Satellite { img, gpu_preview }).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                        Err(e) => {
                            let _ = tx.send(DeferredLoaded::Error(format!("{e:#}")));
                            ctx.request_repaint();
                            return;
                        }
                    }
                }
                if pending_mods {
                    match project::load_mod_layers(&d_bg) {
                        Ok((mm, sm)) => {
                            let _ = tx.send(DeferredLoaded::ModLayers(mm, sm));
                            ctx.request_repaint();
                        }
                        Err(e) => {
                            let _ = tx.send(DeferredLoaded::Error(format!("{e:#}")));
                            ctx.request_repaint();
                        }
                    }
                }
            });
            self.deferred_load = Some(DeferredLoad {
                dir: d,
                satellite_pending: pending_sat.is_some(),
                mod_layers_pending: pending_mods,
                rx,
            });
        }
        self.push_palette();
        self.reload_layer_textures();
        self.sync_map_config_assets();
        self.info(tf("Opened {0}", &[&name]));
        if let Some(p) = road_project {
            self.load_road_types(p);
        } else {
            if let Some(d) = &self.doc {
                let (removed, added) = (d.world.road_removed.clone(), d.world.road_added.clone());
                if !removed.is_empty() || !added.is_empty() {
                    let mut catalog = (*self.road_catalog).clone();
                    gen::apply_catalog_edits(&mut catalog, &removed, &added, &dayz_road_tool::drive::roads_folder());
                    self.road_catalog = Arc::new(catalog);
                }
            }
            self.sync_road_families();
        }
    }

    pub fn create_project(&mut self, p: &NewProject) {
        let ((n, cell), name, base, dir, layers_preset, config_preset) = (SIZE_PRESETS[p.preset], p.name.clone(), p.base, p.dir(), p.layers_preset, p.config_preset);
        self.leave_project(move |app| {
            let world = World::new_with_presets(WorldMeta::new(&name, n, cell), base, layers_preset, config_preset);
            if let Some(d) = &dir {
                if let Err(e) = project::save(&world, d, SaveParts::ALL) {
                    app.error(format!("{e:#}"));
                    return;
                }
            }
            app.open_world(world, dir);
        });
    }

    /// Raises the whole terrain by `by` metres, or lowers it when below 0, as one step to undo.
    pub fn shift_terrain(&mut self, by: f32) {
        if self.task.is_some() { return; }
        let Some(doc) = &mut self.doc else { return };
        let Some(step) = dz_core::terrain_level::shift(&mut doc.world, by) else { return };
        let metres = format!("{}", (by.abs() * 100.0).round() / 100.0);
        let label = if by > 0.0 { tf("Terrain raised by {0} m", &[&metres]) } else { tf("Terrain lowered by {0} m", &[&metres]) };
        doc.history.push(label.clone(), step);
        doc.dirty.objects = true;
        self.net.forget_beds();
        self.whole_height_changed();
        self.info(label);
    }

    /// Resamples the open world's heightmap grid to `new_size × new_size`, keeping the world size
    /// in metres and re-applying all terrain modifiers on a background thread.
    pub fn resize_terrain(&mut self, new_size: u32, smooth: bool) {
        let Some(doc) = &self.doc else { return };
        if doc.world.meta.terrain_size == new_size {
            return;
        }
        let mut meta = doc.world.meta.clone();
        let mut base = doc.world.base.clone();
        let mut height = dz_core::terrain::Heightmap::default();
        let mut holes = doc.world.holes.clone();
        let modifiers = doc.world.modifiers.clone();
        self.sculpt.resize_confirm = false;
        self.spawn(t("Resizing terrain grid"), move |_| {
            dz_core::world::resize_terrain_data(&mut meta, &mut base, &mut height, &mut holes, &modifiers, new_size, smooth);
            let lod = TerrainLod::build(&height);
            let (lo, hi) = height.min_max();
            Ok(Box::new(move |app: &mut App| {
                let Some(doc) = &mut app.doc else { return };
                doc.world.meta = meta;
                doc.world.base = base;
                doc.world.height = height;
                doc.world.holes = holes;
                doc.world.holes_rev += 1;
                doc.lod = lod;
                doc.height_range = [lo, hi];
                doc.history = History::default();
                doc.dirty.height = true;
                // Laid again on the new grid.
                doc.world.road_beds.clear();
                app.net.forget_beds();
                {
                    let mut r = app.renderer.lock().unwrap();
                    r.replace_height(&doc.world.height);
                    r.set_holes(&doc.world);
                }
                let cell = format!("{:.2}", doc.world.meta.terrain_cell);
                let n = doc.world.meta.terrain_size.to_string();
                app.sculpt.resize_size = doc.world.meta.terrain_size;
                app.info(tf("Terrain grid resized to {0} × {0} ({1} m/cell)", &[&n, &cell]));
            }) as Finish)
        });
    }

    pub fn open_project(&mut self, dir: PathBuf) {
        self.leave_project(move |app| app.load_project(dir));
    }

    fn load_project(&mut self, d2: PathBuf) {
        let db = self.db.clone();
        let cache_path = data_dir().join("model_info_cache.bin");
        self.spawn(t("Opening project"), move |job| {
            let mut w = project::load_options(&d2, project::LoadOptions { satellite: false, mod_layers: false })?;
            job.set_progress(0.35);
            job.check()?;
            let mut sat_preview: Option<dz_core::terrain::RgbImage> = None;
            if let Some(stub) = &w.satellite {
                let dims = [stub.width, stub.height];
                if stub.width.max(stub.height) <= project::SATELLITE_PREVIEW_MAX {
                    w.satellite = Some(project::load_satellite_file(&d2, dims)?);
                } else {
                    sat_preview = project::load_satellite_preview(&d2, dims);
                }
            }
            job.set_progress(0.6);
            job.check()?;
            let model_paths: Vec<String> = w.objects.models.iter().map(|m| m.path.clone()).collect();
            let (prepared, cache_dirty) = rayon::join(
                || prepare_world(&w, sat_preview.as_ref()),
                || db.preload(&model_paths),
            );
            if cache_dirty {
                let db_save = db.clone();
                std::thread::spawn(move || {
                    let _ = db_save.save_disk_cache(&cache_path);
                });
            }
            job.check()?;
            Ok(Box::new(move |app: &mut App| app.open_world_prepared(w, Some(d2), Some(prepared))) as Finish)
        });
    }

    /// Saves the project; tells whether it was saved.
    pub fn save(&mut self, target: Option<PathBuf>) -> bool {
        let needs_mods = target.is_some()
            || self.doc.as_ref().is_some_and(|d| d.dir.is_none() || d.dirty.mask || d.dirty.satellite);
        if needs_mods {
            self.ensure_mod_layers();
        }
        let Some(doc) = &mut self.doc else { return false };
        let same = target.is_none();
        let Some(dir) = target.or_else(|| doc.dir.clone()) else {
            self.save_as();
            return false;
        };
        let parts = if same && doc.dir.is_some() {
            SaveParts { height: doc.dirty.height, mask: doc.dirty.mask, satellite: doc.dirty.satellite, sat_mods: doc.dirty.satellite, mask_mods: doc.dirty.mask, objects: doc.dirty.objects, road_cache: doc.dirty.road_cache }
        } else {
            SaveParts::ALL
        };
        if let Some(mut m) = doc.world.mission.take() {
            let root = self.settings.tools.work_drive.clone();
            dz_core::road_net::tunnel::sync_mission_triggers(&doc.world, root.is_dir().then_some(root.as_path()), &mut m);
            doc.world.mission = Some(m);
        }
        match project::save(&doc.world, &dir, parts).and_then(|_| project::save_mission(&mut doc.world, &dir)) {
            Ok(()) => {
                doc.dirty = Dirty::default();
                doc.dir = Some(dir.clone());
                doc.history.mark_saved();
                self.saved_at = Some(Instant::now());
                self.settings.remember(dir.clone());
                self.settings.save();
                self.info(tf("Saved {0}", &[&dir.display().to_string()]));
                self.view_picture = Some(SavedView::new(Some(dir)));
                true
            }
            Err(e) => {
                self.error(format!("{e:#}"));
                false
            }
        }
    }

    /// Brings the picture of the 3D view from the card into the folder of the saved project. With
    /// only the top view on the screen there is none, and the one from before stays.
    fn keep_view_picture(&mut self) {
        let Some(v) = &mut self.view_picture else { return };
        self.renderer.lock().unwrap().read_picture();
        self.ctx.request_repaint();
        if let Some(done) = &v.written {
            if !matches!(done.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
                self.view_picture = None;
                self.launcher.refresh();
            }
            return;
        }
        if v.dir.is_none() {
            return;
        }
        v.frames += 1;
        match v.rx.try_recv() {
            Ok(img) => {
                let (dir, (tx, rx)) = (v.dir.clone().unwrap(), std::sync::mpsc::channel());
                v.written = Some(rx);
                std::thread::spawn(move || {
                    let _ = write_view(&img, &dir);
                    let _ = tx.send(());
                });
            }
            Err(_) if v.frames > 120 || (v.to.is_some() && v.frames > 3) => self.view_picture = None,
            Err(_) => {}
        }
    }

    /// Writes the project on a background thread so the UI stays responsive.
    fn start_save_async(&mut self, target: Option<PathBuf>, autosave: bool) {
        if self.save_job.is_some() {
            return;
        }
        let needs_mods = target.is_some()
            || self.doc.as_ref().is_some_and(|d| d.dir.is_none() || d.dirty.mask || d.dirty.satellite);
        if needs_mods {
            self.ensure_mod_layers();
        }
        let cam = self.walk.as_ref().map_or(self.camera, |w| w.saved_camera);
        let Some(doc) = &mut self.doc else { return };
        doc.world.meta.last_camera = Some(dz_core::world::SavedView {
            name: String::new(),
            pos: cam.pos,
            yaw: cam.yaw.to_degrees(),
            pitch: cam.pitch.to_degrees(),
        });
        let same = target.is_none();
        let Some(dir) = target.or_else(|| doc.dir.clone()) else {
            if !autosave {
                self.save_as();
            }
            return;
        };
        let parts = if same && doc.dir.is_some() {
            SaveParts { height: doc.dirty.height, mask: doc.dirty.mask, satellite: doc.dirty.satellite, sat_mods: doc.dirty.satellite, mask_mods: doc.dirty.mask, objects: doc.dirty.objects, road_cache: doc.dirty.road_cache }
        } else {
            SaveParts::ALL
        };
        if let Some(mut m) = doc.world.mission.take() {
            let root = self.settings.tools.work_drive.clone();
            dz_core::road_net::tunnel::sync_mission_triggers(&doc.world, root.is_dir().then_some(root.as_path()), &mut m);
            doc.world.mission = Some(m);
        }
        let ordinal = (!parts.objects && doc.world.has_object_refs()).then(|| doc.world.object_ordinal());
        let mut copy = doc.world.clone_for_save(parts);
        let revision = doc.history.revision;
        let save_dir = dir.clone();
        let ctx = self.ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.save_job = Some(SaveJob { dir, revision, autosave, left: false, rx });
        std::thread::spawn(move || {
            let result = project::save_with(&copy, &save_dir, parts, ordinal.as_ref())
                .and_then(|_| project::save_mission(&mut copy, &save_dir))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    /// Schedules a project save after painting a visible "Saving..." notice on screen.
    pub fn request_save(&mut self, target: Option<PathBuf>, autosave: bool) {
        let Some(doc) = &self.doc else { return };
        if target.is_none() && doc.dir.is_none() {
            if !autosave {
                self.save_as();
            }
            return;
        }
        if self.pending_save.is_some() || self.save_job.is_some() {
            return;
        }
        self.pending_save = Some(PendingSave { target, autosave, frames_left: 1 });
        self.view_picture = Some(SavedView::new(None));
        self.ctx.request_repaint();
    }

    /// Asks for a folder and saves the project there. The dialog starts in the folder of projects.
    pub fn save_as(&mut self) {
        let Some(doc) = &self.doc else { return };
        let (map, now) = (doc.world.meta.map_id.clone(), doc.dir.clone());
        let projects = self.settings.projects_dir();
        let made = !projects.is_dir() && std::fs::create_dir_all(&projects).is_ok();
        let picked = rfd::FileDialog::new().set_title(t("Choose a folder for the project")).set_directory(&projects).pick_folder();
        let Some(mut dir) = picked else {
            if made {
                // Goes only while it is empty.
                let _ = std::fs::remove_dir(&projects);
            }
            return;
        };
        // In a folder of projects each has a folder of its own.
        let key = crate::settings::folder_key;
        if self.settings.all_project_dirs().iter().any(|d| key(d) == key(&dir)) {
            dir = dz_core::projects::free_dir(&dir, &map);
        }
        if project::is_project(&dir) && now.is_none_or(|n| key(&n) != key(&dir)) {
            self.dialog = Dialog::ReplaceProject(dir);
        } else {
            self.request_save(Some(dir), false);
        }
    }

    pub fn pick_and_open(&mut self) {
        let mut pick = rfd::FileDialog::new().add_filter("DZ World Editor", &["dzwe"]);
        let projects = self.settings.projects_dir();
        if projects.is_dir() {
            pick = pick.set_directory(projects);
        }
        if let Some(f) = pick.pick_file() {
            self.open_project(project::project_dir_of(&f));
        }
    }

    /// Takes back the last point of what is being drawn, or else the last change of the map.
    pub fn undo(&mut self) {
        if crate::drawing::undo(self) { return; }
        self.ensure_mod_layers();
        crate::mission_ui::flush(self);
        let Some(doc) = &mut self.doc else { return };
        if let Some(t) = doc.history.undo(&mut doc.world) {
            self.apply_touched(t);
        }
    }
    pub fn redo(&mut self) {
        if crate::drawing::redo(self) { return; }
        self.ensure_mod_layers();
        crate::mission_ui::flush(self);
        let Some(doc) = &mut self.doc else { return };
        if let Some(t) = doc.history.redo(&mut doc.world) {
            self.apply_touched(t);
        }
    }

    /// Goes back or forward to the state with the first `done` steps of the history done.
    pub fn go_to_step(&mut self, done: usize) {
        self.ensure_mod_layers();
        crate::mission_ui::flush(self);
        let Some(doc) = &mut self.doc else { return };
        if let Some(t) = doc.history.go_to(done, &mut doc.world) {
            self.apply_touched(t);
        }
    }

    pub fn apply_touched(&mut self, t: Touched) {
        if let Some(r) = t.height {
            // The lowest and highest point may be others then, and the view leaves out what lies
            // beyond them.
            if self.doc.as_ref().is_some_and(|d| d.world.height.full_rect() == r) {
                self.whole_height_changed();
            } else {
                self.height_changed(r);
            }
        }
        if let Some(r) = t.mask {
            self.mask_changed(r);
        }
        if let Some(r) = t.satellite {
            self.satellite_changed(r);
        }
        if t.layers {
            self.push_palette();
        }
        if t.objects {
            if let Some(d) = &mut self.doc {
                d.dirty.objects = true;
                let existing: Vec<u32> = self.selection.iter().copied().filter(|id| d.world.objects.get(*id).is_some()).collect();
                self.selection = existing.into_iter().collect();
            }
            self.selection_rev += 1;
        }
    }

    pub fn height_changed(&mut self, r: Rect) {
        let Some(doc) = &mut self.doc else { return };
        doc.lod.update(&doc.world.height, r);
        doc.dirty.height = true;
        self.renderer.lock().unwrap().update_height(&doc.world.height, r);
    }

    pub fn mask_changed(&mut self, r: Rect) {
        let Some(doc) = &mut self.doc else { return };
        doc.dirty.mask = true;
        // What was painted goes under the mask modifiers, which stay on top of it.
        let r = doc.world.mask_painted(r).map_or(r, |m| m.union(r));
        self.upload_mask(Some(r));
    }

    /// Sends the mask to the view: as painted, or as the game will show it.
    pub fn upload_mask(&mut self, area: Option<Rect>) {
        let Some(doc) = &self.doc else { return };
        let m = &doc.world.mask;
        let mut r = self.renderer.lock().unwrap();
        if self.settings.game_surfaces && m.width.max(m.height) <= 16384 {
            let all = Rect { x0: 0, y0: 0, x1: m.width - 1, y1: m.height - 1 };
            let area = area.map_or(all, |a| dz_core::export::game_mask_area(&doc.world, a));
            if r.update_mask_data(m, area, dz_core::export::game_mask(&doc.world, area)) {
                return;
            }
        }
        match area {
            Some(a) => r.update_mask(m, a),
            None => r.set_mask(m),
        }
    }

    /// Uploads the mask again when the way it is shown was changed.
    pub fn sync_game_surfaces(&mut self) {
        if self.shown_game_surfaces != self.settings.game_surfaces {
            self.shown_game_surfaces = self.settings.game_surfaces;
            self.upload_mask(None);
        }
    }

    pub fn whole_height_changed(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        doc.lod = TerrainLod::build(&doc.world.height);
        let (a, b) = doc.world.height.min_max();
        doc.height_range = [a, b];
        doc.dirty.height = true;
        let r = doc.world.height.full_rect();
        self.renderer.lock().unwrap().update_height(&doc.world.height, r);
    }

    pub fn whole_mask_changed(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        doc.dirty.mask = true;
        let all = Rect { x0: 0, y0: 0, x1: doc.world.mask.width.saturating_sub(1), y1: doc.world.mask.height.saturating_sub(1) };
        doc.world.mask_painted(all);
        self.upload_mask(None);
    }

    /// Hides objects of the game on the server (`hide`), or shows them again. One undo step.
    pub fn hide_game_objects(&mut self, ids: &[u32], hide: bool) {
        let Some(doc) = &mut self.doc else { return };
        let change = dz_core::game_map::set_hidden(&mut doc.world, ids, hide);
        if change.is_empty() { return; }
        let n = change.len();
        doc.history.push(if hide { t("Hide objects of the game") } else { t("Show objects of the game") }, Change::Objects(change));
        doc.dirty.objects = true;
        self.game_objects_hidden(n, hide);
    }

    /// Says what hiding `n` objects of the game (or showing them again) does on the server, and
    /// names a layer of hidden objects made just now in the language of the editor.
    pub fn game_objects_hidden(&mut self, n: usize, hide: bool) {
        let Some(doc) = &mut self.doc else { return };
        for l in doc.world.object_layers.iter_mut().filter(|l| l.hidden && l.name == dz_core::game_map::HIDDEN_LAYER) {
            l.name = t("Hidden objects of the game");
        }
        let n = n.to_string();
        self.outliner_rev += 1;
        let spawner = doc.world.meta.game_map.as_ref().is_some_and(|g| g.server == dz_core::game_map::ServerObjects::ObjectSpawner);
        if !hide {
            self.info(tf("{0} objects of the game shown again", &[&n]));
        } else if spawner {
            self.warn(tf("{0} objects of the game hidden. The Object Spawner cannot hide them on the server: choose the DayZ Editor Loader in Build > Server objects.", &[&n]));
        } else {
            self.info(tf("{0} objects of the game hidden. The DayZ Editor Loader hides them on the server; turn on the layer of hidden objects to see them again.", &[&n]));
        }
    }

    /// Sets how the server puts the objects of a project on a map of the game.
    pub fn set_server_objects(&mut self, server: dz_core::game_map::ServerObjects) {
        let Some(doc) = &mut self.doc else { return };
        let Some(g) = doc.world.meta.game_map.as_mut() else { return };
        if g.server != server {
            g.server = server;
            doc.history.revision += 1;
        }
    }

    /// How Build splits the objects of a project on a game world into files, and the most
    /// objects in a part.
    pub fn set_server_split(&mut self, split: dz_core::game_map::FileSplit, part_size: usize) {
        let Some(doc) = &mut self.doc else { return };
        let Some(g) = doc.world.meta.game_map.as_mut() else { return };
        let part_size = part_size.max(1);
        if g.split != split || g.part_size != part_size {
            g.split = split;
            g.part_size = part_size;
            doc.history.revision += 1;
        }
    }

    /// Whether Build writes the DayZ Editor file of a project on a game world in binary form.
    pub fn set_dze_binary(&mut self, binary: bool) {
        let Some(doc) = &mut self.doc else { return };
        let Some(g) = doc.world.meta.game_map.as_mut() else { return };
        if g.dze_binary != binary {
            g.dze_binary = binary;
            doc.history.revision += 1;
        }
    }

    /// Adds objects made by a generator on a `lite` copy of the world.
    pub fn merge_generated(&mut self, label: &str, models: Vec<String>, objects: Vec<Obj>) -> Vec<u32> {
        let Some(doc) = &mut self.doc else { return Vec::new() };
        let map: Vec<u32> = models.iter().map(|m| doc.world.objects.intern(m)).collect();
        let layer = doc.world.target_layer();
        let count = objects.len();
        let added = doc.world.objects.insert_many(
            objects.into_iter().map(|mut o| {
                o.model = map[o.model as usize];
                o.set_layer(layer);
                o
            }),
            count,
        );
        let mut change = Vec::with_capacity(added.len());
        let mut ids = Vec::with_capacity(added.len());
        for (id, o) in added {
            change.push((id, None, Some(o)));
            ids.push(id);
        }
        doc.history.push(label, Change::Objects(change));
        doc.dirty.objects = true;
        ids
    }

    /// Replaces the base heights with generator output.
    pub fn apply_heights(&mut self, label: &str, data: Vec<f32>) {
        let Some(doc) = &mut self.doc else { return };
        let mut old = data;
        std::mem::swap(&mut old, &mut doc.world.base.data);
        doc.world.recompose(None);
        doc.history.push(label, Change::WholeHeight(old));
        self.whole_height_changed();
        self.info(label.to_string());
    }

    pub fn apply_mask(&mut self, label: &str, data: Vec<u8>) {
        let Some(doc) = &mut self.doc else { return };
        let mut old = data;
        std::mem::swap(&mut old, &mut doc.world.mask.data);
        doc.history.push(label, Change::WholeMask(old));
        self.whole_mask_changed();
        self.info(label.to_string());
    }

    /// Sets `flag` on the selected objects, or clears it, as one step to undo. Objects that take
    /// or lose a fixed height stay where they stand: their elevation turns from over the ground
    /// to over the sea and back.
    pub fn set_selection_flag(&mut self, flag: u32, on: bool, label: &str) {
        use dz_core::objects::FLAG_ABSOLUTE;
        let Some(doc) = &mut self.doc else { return };
        let ids: Vec<u32> = self.selection.iter().copied().collect();
        let mut change = Vec::with_capacity(ids.len());
        let mut moved = Vec::new();
        for id in ids {
            let Some(o) = doc.world.objects.get(id).copied() else { continue };
            if (o.flags & flag != 0) == on {
                continue;
            }
            let mut n = o;
            if on { n.flags |= flag } else { n.flags &= !flag }
            if flag == FLAG_ABSOLUTE {
                let ground = doc.world.height.sample(o.x, o.z);
                n.elevation += if on { ground } else { -ground };
            }
            doc.world.objects.update(id, n);
            change.push((id, Some(o), Some(n)));
            moved.extend(doc.world.sync_attached(id));
        }
        if change.is_empty() {
            return;
        }
        let count = change.len().to_string();
        doc.history.push(label, Change::Objects(change));
        doc.dirty.objects = true;
        for r in moved {
            self.height_changed(r);
        }
        self.selection_rev += 1;
        self.status = tf(if on { "{0}: set on {1} objects" } else { "{0}: cleared on {1} objects" }, &[label, &count]);
    }

    /// Sets the underground flag of the selected objects, or clears it when all have it.
    pub fn toggle_underground(&mut self) {
        use dz_core::objects::FLAG_UNDERGROUND;
        let Some(doc) = &mut self.doc else { return };
        let items: Vec<(u32, dz_core::objects::Obj)> = self.selection.iter().filter_map(|id| Some((*id, *doc.world.objects.get(*id)?))).collect();
        if items.is_empty() {
            return;
        }
        let on = items.iter().any(|(_, o)| o.flags & FLAG_UNDERGROUND == 0);
        let mut change = Vec::with_capacity(items.len());
        for (id, o) in items {
            let mut n = o;
            if on { n.flags |= FLAG_UNDERGROUND } else { n.flags &= !FLAG_UNDERGROUND }
            if n != o {
                doc.world.objects.update(id, n);
                change.push((id, Some(o), Some(n)));
            }
        }
        let count = change.len().to_string();
        doc.history.push(t("Underground"), Change::Objects(change));
        doc.dirty.objects = true;
        self.status = tf(if on { "Underground flag set on {0} objects" } else { "Underground flag cleared on {0} objects" }, &[&count]);
    }

    pub fn hide_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let n = self.selection.len();
        self.hidden_objects.extend(self.selection.iter().copied());
        self.selection.clear();
        self.selection_rev += 1;
        self.info(tf("Hid {0} objects", &[&n.to_string()]));
    }

    pub fn show_hidden_objects(&mut self) {
        if self.hidden_objects.is_empty() {
            return;
        }
        self.hidden_objects.clear();
        self.info(t("All hidden objects are shown again"));
    }

    /// Hides every visible object outside the selection, or restores all hidden objects if
    /// everything outside the selection is already hidden.
    pub fn isolate_selection(&mut self) {
        let Some(doc) = &self.doc else { return };
        if self.selection.is_empty() {
            self.show_hidden_objects();
            return;
        }
        let mut to_hide = Vec::new();
        for (id, o) in doc.world.objects.iter() {
            if doc.world.object_visible(o) && !self.selection.contains(&id) {
                to_hide.push(id);
            }
        }
        let already_isolated = !self.hidden_objects.is_empty() && to_hide.iter().all(|id| self.hidden_objects.contains(id));
        if already_isolated {
            self.show_hidden_objects();
        } else {
            for id in to_hide {
                self.hidden_objects.insert(id);
            }
            for id in &self.selection {
                self.hidden_objects.remove(id);
            }
            self.info(tf("Isolated {0} objects", &[&self.selection.len().to_string()]));
        }
    }

    pub fn delete_selection(&mut self) {
        match self.whole.take() {
            Some(SelectedWhole::Route(id)) => {
                crate::deleting::request(self, crate::deleting::Target::Route(id));
                self.selection.clear();
                self.selection_rev += 1;
                return;
            }
            Some(SelectedWhole::Generator(id)) => {
                crate::deleting::request(self, crate::deleting::Target::Generator(id));
                self.selection.clear();
                self.selection_rev += 1;
                return;
            }
            Some(SelectedWhole::NetRoad(id)) => {
                if let Some(parts) = self.net.parts_of(id) {
                    crate::deleting::request(self, crate::deleting::Target::NetRoad(parts));
                }
                return;
            }
            None => {}
        }
        if self.selection.is_empty() && !self.selected_modifiers.is_empty() {
            let mods: Vec<u64> = self.selected_modifiers.iter().copied().collect();
            crate::deleting::request(self, crate::deleting::Target::Modifiers(mods));
            return;
        }
        let Some(doc) = &mut self.doc else { return };
        let mut change = Vec::new();
        let mut area: Option<Rect> = None;
        for id in std::mem::take(&mut self.selection) {
            if let Some(o) = doc.world.objects.remove(id) {
                change.push((id, Some(o), None));
                // A modifier stays only as long as its object.
                let mut k = 0;
                while k < doc.world.modifiers.len() {
                    if doc.world.modifiers[k].attached == Some(id) {
                        let m = doc.world.modifiers.remove(k);
                        if let Some(r) = doc.world.base.rect_around(m.x, m.z, m.reach()) {
                            area = Some(area.map_or(r, |a| a.union(r)));
                        }
                    } else {
                        k += 1;
                    }
                }
            }
        }
        if !change.is_empty() {
            doc.history.push(t("Delete objects"), Change::Objects(change));
            doc.dirty.objects = true;
        }
        if let Some(r) = area {
            doc.world.recompose(Some(r));
            self.height_changed(r);
        }
        self.selection_rev += 1;
        if !self.selected_modifiers.is_empty() {
            let mods: Vec<u64> = self.selected_modifiers.iter().copied().collect();
            crate::deleting::request(self, crate::deleting::Target::Modifiers(mods));
        }
    }

    /// Saves the selected objects as a prefab of the library, to be placed again as one.
    pub fn create_prefab(&mut self) -> Option<u64> {
        let doc = self.doc.as_ref()?;
        let objects: Vec<(String, dz_core::objects::Obj)> = self.selection.iter().filter_map(|id| doc.world.objects.get(*id)).map(|o| (doc.world.objects.model_path(o).to_string(), *o)).collect();
        if objects.is_empty() {
            self.warn(t("Select the objects of the prefab first"));
            return None;
        }
        let base = t("Prefab");
        let name = (1..).map(|n| format!("{base} {n}")).find(|n| !self.library.prefabs.iter().any(|p| p.name == *n)).unwrap();
        let id = dz_core::library::new_id();
        let mut prefab = dz_core::library::Prefab::from_objects(id, name.clone(), &objects, &doc.world.height);
        // Made from a folder of prefabs open in the browser, it goes there.
        if let crate::asset_browser::Source::LibFolder(f) = &self.browser.source {
            prefab.folder = self.library.library_home(f, dz_core::library::LibraryItem::Prefab).to_string();
        }
        let shown = if prefab.folder.is_empty() { crate::asset_browser::Source::Group(crate::asset_browser::Group::LibraryPrefabs) } else { crate::asset_browser::Source::LibFolder(prefab.folder.clone()) };
        self.library.prefabs.push(prefab);
        self.lib_dirty = true;
        self.browser.go(shown);
        self.browser.selected = vec![crate::asset_browser::Pick::Prefab(id)];
        self.bottom = BottomTab::Content;
        self.edit_object = None;
        self.edit_generator = None;
        self.edit_forest = None;
        self.edit_biome = None;
        self.edit_prefab = Some(id);
        self.leave_world_details();
        self.info(tf("{0} made of {1} objects", &[&name, &objects.len().to_string()]));
        Some(id)
    }

    /// The selected objects with their model paths.
    fn selected_with_models(&self) -> Vec<(String, dz_core::objects::Obj)> {
        let Some(doc) = &self.doc else { return Vec::new() };
        self.selection.iter().filter_map(|id| doc.world.objects.get(*id)).map(|o| (doc.world.objects.model_path(o).to_string(), *o)).collect()
    }

    /// Opens what was made from the selection in the browser and in the Details.
    fn show_made(&mut self, shown: crate::asset_browser::Source, pick: crate::asset_browser::Pick) {
        self.lib_dirty = true;
        self.browser.go(shown);
        self.browser.selected = vec![pick.clone()];
        self.bottom = BottomTab::Content;
        self.edit_object = None;
        self.edit_generator = None;
        self.edit_forest = None;
        self.edit_biome = None;
        self.edit_prefab = None;
        match pick {
            crate::asset_browser::Pick::Preset(id) => self.edit_object = Some(id),
            crate::asset_browser::Pick::Forest(name) => self.edit_forest = Some(name),
            _ => {}
        }
        self.leave_world_details();
    }

    /// A folder of the library open in the browser that may hold presets, or "" for none.
    fn open_preset_folder(&self) -> String {
        match &self.browser.source {
            crate::asset_browser::Source::LibFolder(f) => self.library.library_home(f, dz_core::library::LibraryItem::Preset).to_string(),
            _ => String::new(),
        }
    }

    /// Saves the models of the selected objects as an object preset of the library: each model
    /// as often as it comes, their sizes, and how they are turned and lean.
    pub fn create_preset(&mut self) -> Option<u64> {
        let objects = self.selected_with_models();
        if objects.is_empty() {
            self.warn(t("Select the objects of the preset first"));
            return None;
        }
        let doc = self.doc.as_ref()?;
        let base = t("Preset");
        let name = (1..).map(|n| format!("{base} {n}")).find(|n| !self.library.objects.iter().any(|p| p.name == *n)).unwrap();
        let id = dz_core::library::new_id();
        let mut preset = dz_core::library::ObjectPreset::from_objects(id, name.clone(), &objects, &doc.world.height);
        preset.folder = self.open_preset_folder();
        let models = preset.items.len();
        let shown = if preset.folder.is_empty() { crate::asset_browser::Source::Group(crate::asset_browser::Group::LibraryPresets) } else { crate::asset_browser::Source::LibFolder(preset.folder.clone()) };
        self.library.objects.push(preset);
        self.show_made(shown, crate::asset_browser::Pick::Preset(id));
        self.info(tf("{0} made of {1} models ({2} objects)", &[&name, &models.to_string(), &objects.len().to_string()]));
        Some(id)
    }

    /// Saves the trees and bushes of the selection as a forest preset of the library: each kind
    /// as often as it comes, as densely as they stand.
    pub fn create_forest_preset(&mut self) -> Option<String> {
        let plants: Vec<_> = self.selected_with_models().into_iter().filter(|(m, _)| dz_core::check::is_plant(m)).collect();
        let base = t("Forest");
        let taken = |n: &str| self.library.forest_presets.iter().any(|p| p.name == n) || dz_core::gen::forest_preset_names().iter().any(|p| p == n);
        let name = (1..).map(|n| format!("{base} {n}")).find(|n| !taken(n)).unwrap();
        let Some(preset) = dz_core::library::forest_preset_from_objects(name.clone(), &plants) else {
            self.warn(t("Select at least three trees or bushes first"));
            return None;
        };
        let folder = self.open_preset_folder();
        let density = preset.density_per_ha;
        self.library.forest_presets.push(preset);
        let shown = if folder.is_empty() {
            crate::asset_browser::Source::Group(crate::asset_browser::Group::LibraryPresets)
        } else {
            self.library.move_homes_to_library_folder(&folder, &[format!("forest:{name}")]);
            crate::asset_browser::Source::LibFolder(folder)
        };
        self.show_made(shown, crate::asset_browser::Pick::Forest(name.clone()));
        self.info(tf("{0} made of {1} plants, {2} a hectare", &[&name, &plants.len().to_string(), &format!("{density:.0}")]));
        Some(name)
    }

    /// Places a prefab with its middle at (x, z) and selects what it placed.
    pub fn place_prefab(&mut self, id: u64, x: f32, z: f32) -> Vec<u32> {
        let Some(prefab) = self.prefab(id).cloned() else { return Vec::new() };
        let label = tf("Place {0}", &[&prefab.name]);
        // Turned by hand, the prefab turns whole.
        let yaw = if self.place.turned { self.place.yaw } else { 0.0 };
        self.place_layout(&prefab, x, z, yaw, label)
    }

    /// Starts interactive Base Point snapping (`Shift+B` or Radial Menu) for the current selection.
    pub fn start_snap_base_pick(&mut self) {
        if self.selection.is_empty() || self.whole.is_some() {
            return;
        }
        let Some(doc) = self.doc.as_ref() else { return };
        let before: Vec<(u32, Obj)> = self.selection.iter().take(200).filter_map(|id| {
            let o = doc.world.objects.get(*id).copied()?;
            doc.world.object_interactive(&o).then_some((*id, o))
        }).collect();
        if before.is_empty() {
            return;
        }
        self.mode = Mode::Select;
        self.drag = None;
        self.snap_session.reset();
        self.snap_base_pick = Some(SnapBasePick::Picking { before, hover: None });
    }

    /// The selected objects laid out round their middle, as a prefab is.
    pub fn selection_layout(&self) -> Option<dz_core::library::Prefab> {
        let doc = self.doc.as_ref()?;
        let objects: Vec<(String, dz_core::objects::Obj)> = self.selection.iter().take(20_000).filter_map(|id| doc.world.objects.get(*id)).map(|o| (doc.world.objects.model_path(o).to_string(), *o)).collect();
        (!objects.is_empty()).then(|| dz_core::library::Prefab::from_objects(0, String::new(), &objects, &doc.world.height))
    }

    /// After an import: layers whose textures no surface of the game or the map stands for.
    pub fn warn_layers_without_surface(&mut self, missing: &[String]) {
        if !missing.is_empty() {
            self.warn(tf("Layers {0} have no surface of the game or the map; read the map's CfgSurfaces in Surfaces in the game", &[&missing.join(", ")]));
        }
    }

    /// Whether a mode is offered: those of experimental features only when they are turned on.
    pub fn mode_enabled(&self, m: Mode) -> bool {
        (m != Mode::Mission || self.settings.experimental) && self.mode_locked(m).is_none()
    }

    /// The project is on a map of the game: its ground, surfaces and satellite image are the
    /// game's and stay as they are.
    pub fn ground_locked(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.world.meta.game_map.is_some())
    }

    /// Why a mode cannot be used on this project, when it cannot.
    pub fn mode_locked(&self, m: Mode) -> Option<String> {
        (self.ground_locked() && matches!(m, Mode::Paint | Mode::Satellite | Mode::Lines)).then(|| {
            t("A map of the game keeps its ground, surfaces, satellite image and roads as the game has them, as the game loads its own map. You can make the mission and place objects, by hand or with generators; the server puts them on the map.")
        })
    }

    /// A pick in the view or the outliner takes the details over from the asset browser.
    pub fn leave_browser(&mut self) {
        self.browser.selected.clear();
        self.edit_object = None;
        self.edit_generator = None;
        self.edit_forest = None;
        self.edit_biome = None;
        self.edit_prefab = None;
    }

    /// A pick in the asset browser takes the details over from the generator, route or modifier chosen in the view.
    pub fn leave_world_details(&mut self) {
        self.selected_generator = None;
        self.selected_modifiers.clear();
        self.whole = None;
    }

    /// The single selected terrain modifier, when exactly one is selected.
    pub fn selected_modifier(&self) -> Option<u64> {
        (self.selected_modifiers.len() == 1).then(|| *self.selected_modifiers.iter().next().unwrap())
    }

    /// Replaces the modifier selection with a single terrain modifier.
    pub fn select_one_modifier(&mut self, id: u64) {
        self.selected_modifiers.clear();
        self.selected_modifiers.insert(id);
    }

    /// Keeps a copy of what is selected, for V to place again once something else is.
    /// Road pieces move only with their road: they are taken out of any selection that is not
    /// their whole road, from a box, a click, the outliner or Select all alike. A selection of
    /// nothing but pieces of one road becomes that whole road.
    pub fn keep_road_parts_whole(&mut self) {
        let key = (self.selection_rev, self.selection.len());
        if self.road_guard == key {
            return;
        }
        self.road_guard = key;
        let Some(doc) = &self.doc else { return };
        if doc.world.routes.is_empty() || self.selection.is_empty() {
            return;
        }
        let owner: HashMap<u32, u64> = doc.world.routes.iter().flat_map(|r| r.objects.iter().map(move |id| (*id, r.id))).collect();
        let whole = match self.whole { Some(SelectedWhole::Route(id)) => Some(id), _ => None };
        let mut dropped = BTreeSet::new();
        self.selection.retain(|id| match owner.get(id) {
            Some(r) if Some(*r) != whole => { dropped.insert(*r); false }
            _ => true,
        });
        if dropped.is_empty() {
            return;
        }
        if self.selection.is_empty() && self.whole.is_none() && dropped.len() == 1 {
            let id = *dropped.first().unwrap();
            if let Some(r) = doc.world.routes.iter().find(|r| r.id == id) {
                self.selection.extend(r.objects.iter().copied());
                self.whole = Some(SelectedWhole::Route(id));
            }
        }
        self.selection_rev += 1;
        self.road_guard = (self.selection_rev, self.selection.len());
    }

    /// Puts other models in place of the selected objects: each keeps where it stands, how
    /// it is turned, its size, layer and flags. With several models, each object takes one
    /// of them at random, the same one every time for the same place. Kept on the ground, the
    /// new model rests on it as the old one did although their bottoms differ. Objects made
    /// by a generator are left as they are, since running it again would bring them back.
    pub fn replace_selection(&mut self, models: &[String]) {
        if models.is_empty() || self.selection.is_empty() {
            return;
        }
        let keep_ground = self.replace_keep_ground;
        let Some(doc) = &mut self.doc else { return };
        let w = &mut doc.world;
        let made: std::collections::HashSet<u32> = w.generators.iter().flat_map(|g| g.objects.iter().copied()).collect();
        let rest = |info: &dz_core::model_info::ModelInfo| if info.contact_count > 0 { info.contact_y } else { 0.0 };
        let mut change = Vec::new();
        let mut skipped = 0;
        for &id in &self.selection {
            let Some(old) = w.objects.get(id).copied() else { continue };
            if made.contains(&id) {
                skipped += 1;
                continue;
            }
            let pick = if models.len() == 1 { 0 } else { ((old.x.to_bits() ^ old.z.to_bits().rotate_left(13)).wrapping_mul(2_654_435_761) >> 7) as usize % models.len() };
            let path = &models[pick];
            let mut new = old;
            new.model = w.objects.intern(path);
            if new.model == old.model {
                continue;
            }
            if keep_ground && old.flags & dz_core::objects::FLAG_ABSOLUTE == 0 {
                let (a, b) = (self.db.get(w.objects.models[old.model as usize].path.as_str()), self.db.get(path));
                new.elevation += (rest(&a) - rest(&b)) * old.scale;
            }
            w.objects.update(id, new);
            change.push((id, Some(old), Some(new)));
        }
        let mut area: Option<Rect> = None;
        for (id, _, _) in &change {
            if let Some(r) = w.sync_attached(*id) { area = Some(area.map_or(r, |a| a.union(r))); }
        }
        let n = change.len();
        if n > 0 {
            doc.history.push(t("Replace objects"), Change::Objects(change));
            doc.dirty.objects = true;
            self.selection_rev += 1;
        }
        if let Some(r) = area { self.height_changed(r); }
        let name = |p: &String| p.rsplit('\\').next().unwrap_or(p).trim_end_matches(".p3d").to_string();
        let what = if models.len() == 1 { name(&models[0]) } else { tf("{0} models", &[&models.len().to_string()]) };
        self.status = tf("Replaced {0} objects with {1}", &[&n.to_string(), &what]);
        if skipped > 0 {
            self.warn(tf("{0} objects made by generators were left as they are; change the generator's models instead.", &[&skipped.to_string()]));
        }
    }

    /// Puts the copy without land contact (`_nolc`) in place of each selected model that the
    /// game stands on the ground, where there is one. Each object stays where it was shown, and
    /// from then on keeps the elevation it is given.
    pub fn use_free_variants(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        let w = &mut doc.world;
        let mut change = Vec::new();
        for &id in &self.selection {
            let Some(old) = w.objects.get(id).copied() else { continue };
            let path = w.objects.models[old.model as usize].path.clone();
            let info = self.db.get(&path);
            if !dz_core::model_info::stands_on_contacts(&info) {
                continue;
            }
            let Some(free) = self.db.free_variant(&path) else { continue };
            let mut new = old;
            new.model = w.objects.intern(&free);
            if old.flags & dz_core::objects::FLAG_ABSOLUTE == 0 {
                new.elevation += dz_core::model_info::shown_lift(&old, &info, &w.height);
            }
            w.objects.update(id, new);
            change.push((id, Some(old), Some(new)));
        }
        let n = change.len();
        if n > 0 {
            for (id, _, _) in &change {
                w.sync_attached(*id);
            }
            doc.history.push(t("Replace objects"), Change::Objects(change));
            doc.dirty.objects = true;
            self.selection_rev += 1;
        }
        self.info(tf("{0} objects now use the copy that can be raised", &[&n.to_string()]));
    }

    pub fn remember_selection(&mut self) {
        let Some(doc) = &self.doc else { return };
        if self.selection.is_empty() {
            return;
        }
        let key = (self.selection_rev, doc.world.objects.revision);
        if self.last_copy.as_ref().is_some_and(|c| c.1 == key) {
            return;
        }
        if let Some(p) = self.selection_layout() {
            self.last_copy = Some((p, key));
        }
    }

    /// Copies of the selection (`last` false) or of the last selection under the cursor.
    pub fn paste_at_cursor(&mut self, last: bool) {
        let Some(at) = self.cursor_ground else { return };
        let layout = if last { self.last_copy.as_ref().map(|c| c.0.clone()) } else { self.selection_layout() };
        let Some(layout) = layout else {
            self.warn(if last { t("Nothing was selected yet") } else { t("Select objects first") });
            return;
        };
        self.place_layout(&layout, at[0], at[2], 0.0, t("Copy objects"));
    }

    /// Objects laid out as a prefab, with its middle at (x, z), selected once placed.
    pub fn place_layout(&mut self, prefab: &dz_core::library::Prefab, x: f32, z: f32, yaw: f32, label: String) -> Vec<u32> {
        let Some(doc) = self.doc.as_mut() else { return Vec::new() };
        let layer = doc.world.target_layer();
        if !doc.world.layer_interactive(layer) {
            let w = layer_warning(&doc.world, layer);
            self.warn(w);
            return Vec::new();
        }
        let mut change = Vec::new();
        let mut ids = Vec::new();
        for (model, mut o) in prefab.objects_at(x, z, yaw, &doc.world.height) {
            o.model = doc.world.objects.intern(&model);
            o.set_layer(layer);
            let n = doc.world.objects.insert(o);
            change.push((n, None, Some(o)));
            ids.push(n);
        }
        if change.is_empty() {
            return ids;
        }
        doc.history.push(label, Change::Objects(change));
        doc.dirty.objects = true;
        self.whole = None;
        self.selected_generator = None;
        self.selection = ids.iter().copied().collect();
        self.selection_rev += 1;
        ids
    }

    /// Tilts the selected objects to the ground under them; models the game fits to the
    /// ground themselves are left level.
    pub fn align_selection_to_ground(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        let mut change = Vec::new();
        for id in self.selection.iter() {
            let Some(o) = doc.world.objects.get(*id).copied() else { continue };
            let mut n = o;
            if !self.db.get(doc.world.objects.model_path(&o)).placement.skews() {
                (n.pitch, n.roll) = dz_core::gen::slope_angles(&doc.world.height, o.x, o.z, o.yaw);
            }
            if n != o {
                doc.world.objects.update(*id, n);
                change.push((*id, Some(o), Some(n)));
            }
        }
        if !change.is_empty() {
            doc.history.push(t("Align to the ground"), Change::Objects(change));
            doc.dirty.objects = true;
        }
    }

    /// In team work, says once when a step changed or deleted something someone else made: a
    /// modifier, road or generator of theirs, their layer or objects on it.
    fn warn_foreign_edits(&mut self) {
        let Some(doc) = &self.doc else { return };
        let pushed = doc.history.pushed;
        if pushed == self.team_seen {
            return;
        }
        let new = pushed.saturating_sub(self.team_seen).min(16) as usize;
        self.team_seen = pushed;
        if doc.world.team_me.is_empty() {
            return;
        }
        let found: Vec<dz_core::team::Foreign> = doc.history.recent(new).flat_map(|c| dz_core::team::foreign_in(c, &doc.world)).collect();
        for f in found {
            if !self.team_warned.insert(f.key.clone()) {
                continue;
            }
            let text = if f.removed {
                tf("You deleted {0}, which belongs to {1}. Undo (Ctrl+Z) if you did not mean to.", &[&f.name, &f.owner])
            } else {
                tf("You changed {0}, which belongs to {1}. Undo (Ctrl+Z) if you did not mean to.", &[&f.name, &f.owner])
            };
            self.warn(text);
        }
    }

    /// Sets the selected objects back to their own size.
    pub fn reset_selection_scale(&mut self) {
        self.change_selection(t("Reset scale"), |o, _| dz_core::objects::Obj { scale: 1.0, ..*o });
    }

    /// Sets pitch and roll to 0 and scale to 1 on the selected objects (keeps heading).
    pub fn reset_selection_tilt_and_scale(&mut self) {
        self.change_selection(t("Reset tilt and scale"), |o, _| dz_core::objects::Obj { pitch: 0.0, roll: 0.0, scale: 1.0, ..*o });
    }

    /// Selects every visible, editable object on the map using the same model as `model`.
    pub fn select_same_model(&mut self, model: &str) {
        let want = dz_core::objects::ObjectStore::normalize_path(model);
        let Some(doc) = &self.doc else { return };
        let w = &doc.world;
        let ids: Vec<u32> = w
            .objects
            .iter()
            .filter(|(id, o)| {
                !self.hidden_objects.contains(id)
                    && w.layer_interactive(o.layer())
                    && dz_core::objects::ObjectStore::normalize_path(w.objects.model_path(o)) == want
            })
            .map(|(id, _)| id)
            .collect();
        let n = ids.len();
        self.leave_browser();
        self.selection.clear();
        self.selection.extend(ids);
        self.selected_generator = None;
        self.selected_modifiers.clear();
        self.whole = None;
        self.selection_rev += 1;
        self.mode = Mode::Select;
        self.status = tf("Selected {0} objects", &[&n.to_string()]);
    }

    /// Turns the selected objects the way `source` faces. With "Stick to the ground" they take
    /// its heading only and tilt with the ground under them.
    pub fn copy_direction_from(&mut self, source: u32) {
        let Some(doc) = &mut self.doc else { return };
        let Some(s) = doc.world.objects.get(source).copied() else { return };
        let w = &mut doc.world;
        let mut change = Vec::new();
        for id in self.selection.iter().filter(|id| **id != source) {
            let Some(o) = w.objects.get(*id).copied() else { continue };
            let mut n = dz_core::objects::Obj { yaw: s.yaw, pitch: s.pitch, roll: s.roll, ..o };
            if self.settings.align_to_ground && !self.db.get(w.objects.model_path(&o)).placement.skews() {
                (n.pitch, n.roll) = dz_core::gen::slope_angles(&w.height, n.x, n.z, n.yaw);
            }
            if n != o {
                w.objects.update(*id, n);
                change.push((*id, Some(o), Some(n)));
            }
        }
        let mut area: Option<Rect> = None;
        for (id, _, _) in &change {
            if let Some(r) = w.sync_attached(*id) { area = Some(area.map_or(r, |a| a.union(r))); }
        }
        if change.is_empty() {
            self.status = t("The selection already faces that way");
        } else {
            doc.history.push(t("Copy direction"), Change::Objects(change));
            doc.dirty.objects = true;
            self.selection_rev += 1;
            self.status.clear();
        }
        if let Some(r) = area { self.height_changed(r); }
    }

    /// The selected objects with their models' boxes, in the order of the selection.
    pub fn selection_items(&self) -> Vec<(dz_core::objects::Obj, dz_core::model_info::ModelInfo)> {
        let Some(doc) = &self.doc else { return Vec::new() };
        let w = &doc.world;
        self.selection.iter().filter_map(|id| {
            let o = w.objects.get(*id).copied()?;
            Some((o, self.db.get(w.objects.model_path(&o))))
        }).collect()
    }

    /// The row copies of the selection are laid in, ahead or behind, with the gap of the
    /// settings between them.
    pub fn selection_row(&self, items: &[(dz_core::objects::Obj, dz_core::model_info::ModelInfo)], ahead: bool) -> Option<dz_core::objects::Row> {
        let mut row = dz_core::objects::row_of_turned(items, ahead, self.settings.row_angle)?;
        row.step = (row.step + self.settings.row_gap).max(0.1);
        Some(row)
    }

    /// Copies of a row turned at random as the settings say, the same way each time until
    /// a row is laid.
    /// The models of the row's preset, with their weights, as far as they are in the project;
    /// `None` when the copies keep the models of the selection.
    pub fn row_choices(&self) -> Option<Vec<(u32, f32)>> {
        let preset = self.settings.row_preset.and_then(|id| self.object_preset(id))?;
        let w = &self.doc.as_ref()?.world;
        let list: Vec<(u32, f32)> = preset.items.iter().filter_map(|(m, k)| Some((w.objects.index_of(m)?, *k))).collect();
        (!list.is_empty()).then_some(list)
    }

    /// Puts the models of the row's preset into the project, so copies and their preview can use them.
    pub fn intern_row_preset(&mut self) {
        let Some(items) = self.settings.row_preset.and_then(|id| self.object_preset(id)).map(|p| p.items.clone()) else { return };
        let Some(doc) = self.doc.as_mut() else { return };
        for (m, _) in &items {
            doc.world.objects.intern(m);
        }
    }

    /// The models of the copies of a row: from the row's preset when one is chosen.
    pub fn row_models(&self, copies: &mut [dz_core::objects::Obj]) {
        if let Some(choices) = self.row_choices() {
            dz_core::objects::pick_models(copies, &choices, self.row_seed);
        }
    }

    pub fn row_random_turns(&self, copies: &mut [dz_core::objects::Obj], items: &[(dz_core::objects::Obj, dz_core::model_info::ModelInfo)]) {
        let info: Vec<_> = items.iter().map(|(_, i)| *i).collect();
        dz_core::objects::random_turns(copies, &info, self.settings.row_flip, self.settings.row_turn, self.row_seed);
    }

    /// How the selection moves to join its neighbour, with the gap of the settings between
    /// them, and the neighbour's end it then turns about.
    pub fn join_shift(&self) -> Option<([f32; 2], [f32; 2])> {
        let (mine, theirs, other) = self.selection_link()?;
        // The gap opens along the selection, away from the neighbour.
        let (dx, dz) = (other[0] - mine[0], other[1] - mine[1]);
        let l = dx.hypot(dz).max(1e-4);
        let g = self.settings.row_gap;
        Some(([theirs[0] - mine[0] + dx / l * g, theirs[1] - mine[1] + dz / l * g], theirs))
    }

    /// Where the selection joins a neighbour in a row: its end there, the neighbour's end and
    /// the other end of the selection. Neighbours are objects outside the selection within half
    /// the selection's length.
    pub fn selection_link(&self) -> Option<([f32; 2], [f32; 2], [f32; 2])> {
        let doc = self.doc.as_ref()?;
        let w = &doc.world;
        let items = self.selection_items();
        let angle = self.settings.row_angle;
        let row = dz_core::objects::row_of_turned(&items, true, angle)?;
        let reach = (row.step * 0.5).clamp(0.5, 4.0) + self.settings.row_gap.max(0.0);
        let back = dz_core::objects::row_of_turned(&items, false, angle)?;
        let mut others = Vec::new();
        for end in [row.joint, back.joint] {
            w.objects.for_each_in(end[0] - 12.0, end[1] - 12.0, end[0] + 12.0, end[1] + 12.0, |id, o| {
                if !self.selection.contains(&id) && w.object_interactive(o) && !others.iter().any(|(i, _): &(u32, _)| *i == id) {
                    others.push((id, *o));
                }
            });
        }
        let others: Vec<_> = others.into_iter().map(|(_, o)| (o, self.db.get(w.objects.model_path(&o)))).filter(|(_, i)| i.known).collect();
        dz_core::objects::link_to_turned(&items, &others, reach, angle).map(|(k, mine, theirs)| (mine, theirs, if k == 0 { back.joint } else { row.joint }))
    }

    /// Moves the selection so its end meets the end of the neighbour it joins in a row.
    pub fn join_selection_to_neighbour(&mut self) {
        let Some((shift, _)) = self.join_shift() else {
            self.warn(t("No object ends near the ends of the selection"));
            return;
        };
        let Some(doc) = &mut self.doc else { return };
        let w = &mut doc.world;
        let mut change = Vec::new();
        for id in self.selection.iter() {
            let Some(o) = w.objects.get(*id).copied() else { continue };
            let n = dz_core::objects::Obj { x: o.x + shift[0], z: o.z + shift[1], ..o };
            if n != o {
                w.objects.update(*id, n);
                change.push((*id, Some(o), Some(n)));
            }
        }
        let mut area: Option<Rect> = None;
        for (id, _, _) in &change {
            if let Some(r) = w.sync_attached(*id) { area = Some(area.map_or(r, |a| a.union(r))); }
        }
        if !change.is_empty() {
            doc.history.push(t("Join to the neighbour"), Change::Objects(change));
            doc.dirty.objects = true;
            self.selection_rev += 1;
        }
        if let Some(r) = area { self.height_changed(r); }
    }

    /// Lays a copy of the selection one length further on along it, `ahead` or back, and
    /// selects the copy, so pressing again goes on laying a row.
    pub fn copy_selection_along(&mut self, ahead: bool) {
        self.copy_selection_row(ahead, 1, 0.0);
    }

    /// Lays `count` copies of the selection in a row ahead of it or behind, the row turned by
    /// `turn` degrees about where the selection ends, and selects the last copy, so the row
    /// can go on from there.
    pub fn copy_selection_row(&mut self, ahead: bool, count: usize, turn: f32) {
        if self.whole.is_some() || self.selection.is_empty() || count == 0 {
            return;
        }
        let ids: Vec<u32> = self.selection.iter().copied().collect();
        let Some(doc) = &mut self.doc else { return };
        let w = &mut doc.world;
        let items: Vec<(dz_core::objects::Obj, dz_core::model_info::ModelInfo)> = ids.iter().filter_map(|id| {
            let o = w.objects.get(*id).copied()?;
            Some((o, self.db.get(w.objects.model_path(&o))))
        }).collect();
        if items.len() != ids.len() {
            return;
        }
        let Some(row) = self.selection_row(&items, ahead) else { return };
        let mut moved = dz_core::objects::row_copies(&items, &row, count, turn);
        self.intern_row_preset();
        self.row_models(&mut moved);
        self.row_random_turns(&mut moved, &items);
        // The next row turns its copies another way.
        self.row_seed = self.row_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let Some(doc) = &mut self.doc else { return };
        let w = &mut doc.world;
        let before_mods = w.modifiers.clone();
        let mut change = Vec::new();
        let mut last = Vec::new();
        let mut area: Option<Rect> = None;
        for (k, to) in moved.iter().enumerate() {
            let (old, id) = (&items[k % ids.len()].0, ids[k % ids.len()]);
            let (c, map) = copy_objects(w, &[id]);
            change.extend(c);
            let Some(&n) = map.get(&id) else { continue };
            if k / ids.len() + 1 == count { last.push(n); }
            let mut o = *to;
            // An object at a height of its own keeps it above the ground where it goes.
            if o.flags & dz_core::objects::FLAG_ABSOLUTE != 0 {
                o.elevation += w.height.sample(o.x, o.z) - w.height.sample(old.x, old.z);
            }
            if self.settings.align_to_ground && !self.db.get(w.objects.model_path(&o)).placement.skews() {
                (o.pitch, o.roll) = dz_core::gen::slope_angles(&w.height, o.x, o.z, o.yaw);
            }
            w.objects.update(n, o);
            if let Some(c) = change.iter_mut().find(|c| c.0 == n) { c.2 = Some(o); }
            if let Some(r) = w.sync_attached(n) { area = Some(area.map_or(r, |a| a.union(r))); }
        }
        if change.is_empty() {
            return;
        }
        let mut steps = vec![Change::Objects(change)];
        if w.modifiers.len() != before_mods.len() {
            steps.push(Change::Modifiers(before_mods));
        }
        doc.history.push(t("Copy on along the selection"), Change::Group(steps));
        doc.dirty.objects = true;
        self.selection = last.into_iter().collect();
        self.selection_rev += 1;
        if let Some(r) = area { self.height_changed(r); }
    }

    /// Copies the selection in place. A whole road or generator is copied as one, with what
    /// belongs to it; objects take the terrain modifiers attached to them along.
    pub fn duplicate_selection(&mut self) {
        match self.whole {
            Some(SelectedWhole::Route(id)) => return self.duplicate_route(id),
            Some(SelectedWhole::Generator(id)) => return self.duplicate_generator(id),
            Some(SelectedWhole::NetRoad(_)) => return,
            None => {}
        }
        let ids: Vec<u32> = self.selection.iter().copied().collect();
        let Some(doc) = &mut self.doc else { return };
        let before_mods = doc.world.modifiers.clone();
        let (change, map) = copy_objects(&mut doc.world, &ids);
        if change.is_empty() {
            return;
        }
        let mut steps = vec![Change::Objects(change)];
        if doc.world.modifiers.len() != before_mods.len() {
            steps.push(Change::Modifiers(before_mods));
        }
        doc.history.push(t("Duplicate objects"), Change::Group(steps));
        doc.dirty.objects = true;
        self.selection = map.values().copied().collect();
        self.selection_rev += 1;
    }

    /// Copies a road with its parts, its line and settings, the terrain levelled under it and
    /// the generators that follow it.
    fn duplicate_route(&mut self, id: u64) {
        let Some(doc) = &mut self.doc else { return };
        let Some(route) = doc.world.routes.iter().find(|r| r.id == id).cloned() else { return };
        let (before_routes, before_mods, before_gens) = (doc.world.routes.clone(), doc.world.modifiers.clone(), doc.world.generators.clone());
        let (mut change, map) = copy_objects(&mut doc.world, &route.objects);
        let new_id = dz_core::library::new_id();
        let mut copy = route.clone();
        copy.id = new_id;
        copy.name = copy_name(&route.name, |n| doc.world.routes.iter().any(|r| r.name == n));
        copy.objects = route.objects.iter().filter_map(|o| map.get(o).copied()).collect();
        copy.modifier = None;
        doc.world.routes.push(copy);
        let index = doc.world.routes.len() - 1;
        // Fences, lamps and the like along the road go with it.
        let followers: Vec<dz_core::library::GeneratorInstance> = doc.world.generators.iter().filter(|g| g.target == dz_core::library::GenTarget::Route(id)).cloned().collect();
        for g in followers {
            let (c, m) = copy_objects(&mut doc.world, &g.objects);
            change.extend(c);
            let mut n = g.clone();
            n.id = dz_core::library::new_id();
            n.target = dz_core::library::GenTarget::Route(new_id);
            n.objects = g.objects.iter().filter_map(|o| m.get(o).copied()).collect();
            n.modifier = None;
            n.river_modifier = None;
            n.mask_modifier = None;
            n.sat_modifier = None;
            n.removed.clear();
            doc.world.generators.push(n);
        }
        let selection: BTreeSet<u32> = doc.world.routes[index].objects.iter().copied().collect();
        doc.dirty.objects = true;
        self.sync_route_modifier(index);
        let Some(doc) = &mut self.doc else { return };
        doc.history.push(t("Duplicate road"), Change::Group(vec![Change::Objects(change), Change::Routes(before_routes), Change::Modifiers(before_mods), Change::Generators(before_gens)]));
        self.selection = selection;
        self.whole = Some(SelectedWhole::Route(new_id));
        self.line.selected_route = Some(index);
        self.selection_rev += 1;
    }

    /// Copies a generator with its objects, its terrain modifier and the shape it works on.
    fn duplicate_generator(&mut self, id: u64) {
        use dz_core::library::GenTarget;
        self.ensure_mod_layers();
        let Some(doc) = &mut self.doc else { return };
        let Some(g) = doc.world.generators.iter().find(|g| g.id == id).cloned() else { return };
        let (before_gens, before_mods, before_shapes, before_routes) = (doc.world.generators.clone(), doc.world.modifiers.clone(), doc.world.shape_layers.clone(), doc.world.routes.clone());
        let (mut change, mut map) = copy_objects(&mut doc.world, &g.objects);
        let mut n = g.clone();
        n.id = dz_core::library::new_id();
        n.name = copy_name(&g.name, |x| doc.world.generators.iter().any(|g| g.name == x));
        n.objects = g.objects.iter().filter_map(|o| map.get(o).copied()).collect();
        // What it took off the map is gone already. The surface it painted goes with the copy
        // when that is moved; without objects there is nothing to move.
        n.removed.clear();
        let before_masks = doc.world.mask_mods.modifiers.clone();
        n.mask_modifier = g.mask_modifier.filter(|_| !g.objects.is_empty()).and_then(|m| doc.world.mask_copy(m, n.name.clone()));
        n.sat_modifier = None;
        let mut copy_modifier = |known: Option<u64>| known.and_then(|m| doc.world.modifiers.iter().find(|x| x.id == m).cloned()).map(|mut m| {
            m.id = doc.world.new_modifier_id();
            m.name = copy_name(&m.name, |_| false);
            let id = m.id;
            doc.world.modifiers.push(m);
            id
        });
        n.modifier = copy_modifier(g.modifier);
        n.river_modifier = copy_modifier(g.river_modifier);
        let mut shapes_changed = false;
        if let GenTarget::Shape { layer, index } = &g.target {
            if let Some(l) = doc.world.shape_layers.iter_mut().find(|l| l.name == *layer) {
                if let Some(s) = l.shapes.get(*index).cloned() {
                    l.shapes.push(s);
                    n.target = GenTarget::Shape { layer: layer.clone(), index: l.shapes.len() - 1 };
                    shapes_changed = true;
                }
            }
        }
        // The streets of a town are copied with it.
        n.routes.clear();
        let first_street = doc.world.routes.len();
        for route in before_routes.iter().filter(|r| g.routes.contains(&r.id)) {
            let (c, m) = copy_objects(&mut doc.world, &route.objects);
            change.extend(c);
            let mut copy = route.clone();
            copy.id = dz_core::library::new_id();
            copy.objects = route.objects.iter().filter_map(|o| m.get(o).copied()).collect();
            copy.modifier = None;
            n.routes.push(copy.id);
            doc.world.routes.push(copy);
            map.extend(m);
        }
        let before_net = (!g.net_roads.is_empty()).then(|| doc.world.road_net.clone());
        n.net_roads = dz_core::owned::copy_net_roads(&mut doc.world, &g.net_roads);
        let new_id = n.id;
        doc.world.generators.push(n);
        for i in first_street..first_street + before_routes.iter().filter(|r| g.routes.contains(&r.id)).count() { self.sync_route_modifier(i); }
        let Some(doc) = &mut self.doc else { return };
        let mut steps = vec![Change::Objects(change), Change::Generators(before_gens)];
        if doc.world.routes.len() != before_routes.len() {
            steps.push(Change::Routes(before_routes));
        }
        steps.extend(before_net.map(Change::RoadNet));
        if doc.world.modifiers.len() != before_mods.len() {
            steps.push(Change::Modifiers(before_mods));
        }
        if doc.world.mask_mods.modifiers.len() != before_masks.len() {
            steps.push(Change::MaskMods(before_masks));
            doc.dirty.mask = true;
        }
        if shapes_changed {
            steps.push(Change::Shapes(before_shapes));
        }
        doc.history.push(t("Duplicate generator"), Change::Group(steps));
        doc.dirty.objects = true;
        self.selection = map.values().copied().collect();
        self.whole = Some(SelectedWhole::Generator(new_id));
        self.selected_generator = Some(new_id);
        self.selection_rev += 1;
    }

    /// Makes what belongs to a whole road or generator follow the move of its objects: the
    /// line and levelled terrain of a road, the modifier and the shape of a generator.
    /// Returns the states to undo to.
    pub fn move_whole(&mut self, m: &dz_core::world::Motion) -> Vec<Change> {
        use dz_core::library::GenTarget;
        let mut steps = Vec::new();
        let Some(whole) = self.whole else { return steps };
        let Some(doc) = &mut self.doc else { return steps };
        match whole {
            SelectedWhole::NetRoad(_) => {}
            SelectedWhole::Route(id) => {
                let Some(i) = doc.world.routes.iter().position(|r| r.id == id) else { return steps };
                steps.push(Change::Routes(doc.world.routes.clone()));
                doc.world.routes[i].moved(m);
                if let Some(before) = self.sync_route_and_crossings(i) {
                    steps.push(Change::Modifiers(before));
                }
            }
            SelectedWhole::Generator(id) => {
                let Some(g) = doc.world.generators.iter().find(|g| g.id == id).cloned() else { return steps };
                let mine: Vec<usize> = [g.modifier, g.river_modifier].into_iter().flatten().filter_map(|mid| doc.world.modifiers.iter().position(|x| x.id == mid)).collect();
                if !mine.is_empty() { steps.push(Change::Modifiers(doc.world.modifiers.clone())); }
                for k in mine {
                    let Some(doc) = &mut self.doc else { return steps };
                    let old = doc.world.modifier_rect(&doc.world.modifiers[k]);
                    doc.world.modifiers[k].moved(m);
                    let new = doc.world.modifier_rect(&doc.world.modifiers[k]);
                    let area = match (old, new) { (Some(a), Some(b)) => Some(a.union(b)), (a, b) => a.or(b) };
                    if let Some(r) = area {
                        doc.world.recompose(Some(r));
                        self.height_changed(r);
                    }
                }
                // The surface it painted goes with what stands on it.
                steps.extend(g.mask_modifier.and_then(|id| crate::maskmods::follow(self, id, m)));
                // The streets of a town go with its houses.
                let streets: Vec<usize> = self.doc.as_ref().map(|d| (0..d.world.routes.len()).filter(|i| g.routes.contains(&d.world.routes[*i].id)).collect()).unwrap_or_default();
                if let Some(doc) = self.doc.as_mut().filter(|_| !streets.is_empty()) {
                    steps.push(Change::Routes(doc.world.routes.clone()));
                    let mods = doc.world.modifiers.clone();
                    for i in &streets { doc.world.routes[*i].moved(m); }
                    let changed = streets.iter().filter(|i| self.sync_route_modifier(**i).is_some()).count();
                    if changed > 0 && !steps.iter().any(|s| matches!(s, Change::Modifiers(_))) { steps.push(Change::Modifiers(mods)); }
                }
                let Some(doc) = &mut self.doc else { return steps };
                if !g.net_roads.is_empty() {
                    steps.push(Change::RoadNet(doc.world.road_net.clone()));
                    dz_core::owned::move_net_roads(&mut doc.world, &g.net_roads, m);
                }
                match &g.target {
                    GenTarget::Shape { layer, index } => {
                        if let Some(s) = doc.world.shape_layers.iter().position(|l| l.name == *layer).filter(|l| doc.world.shape_layers[*l].shapes.len() > *index) {
                            steps.push(Change::Shapes(doc.world.shape_layers.clone()));
                            for p in &mut doc.world.shape_layers[s].shapes[*index].points {
                                *p = m.apply(*p);
                            }
                        }
                    }
                    GenTarget::Point(p) => {
                        steps.push(Change::Generators(doc.world.generators.clone()));
                        let old = *p;
                        let moved = m.apply(old);
                        if let Some(x) = doc.world.generators.iter_mut().find(|x| x.id == id) {
                            x.target = GenTarget::Point(moved);
                        }
                        dz_core::planner::sync_moved_generator(&mut doc.world, id, old, moved);
                    }
                    _ => {}
                }
            }
        }
        steps
    }

    pub fn set_modifiers(&mut self, label: &str, f: impl FnOnce(&mut Vec<dz_core::world::TerrainModifier>)) {
        if self.ground_locked() { return; }
        let Some(doc) = &mut self.doc else { return };
        let before = doc.world.modifiers.clone();
        f(&mut doc.world.modifiers);
        doc.world.recompose(None);
        doc.history.push(label, Change::Modifiers(before));
        self.whole_height_changed();
    }

    pub fn add_pads_for_selection(&mut self, falloff: f32) {
        let ids: Vec<u32> = self.selection.iter().copied().collect();
        self.add_pads(&ids, falloff);
    }

    /// How many of the selected objects have a modifier that levels the ground under them.
    pub fn selected_pads(&self) -> usize {
        let Some(doc) = &self.doc else { return 0 };
        let ids: HashSet<u32> = doc.world.modifiers.iter().filter_map(|m| m.attached).filter(|id| self.selection.contains(id)).collect();
        ids.len()
    }

    /// Shows the margin, blend and following of the modifier under a newly selected object, so
    /// that moving one slider does not change the rest of it.
    pub fn read_selected_pads(&mut self) {
        if self.pads_read == self.selection_rev { return; }
        self.pads_read = self.selection_rev;
        let Some(doc) = &self.doc else { return };
        let Some(m) = doc.world.modifiers.iter().find(|m| m.attached.is_some_and(|id| self.selection.contains(&id))) else { return };
        let Some(o) = m.attached.and_then(|id| doc.world.objects.get(id)) else { return };
        if let dz_core::world::ModShape::Rect { half_x, .. } = m.shape {
            let info = self.db.get(doc.world.objects.model_path(o));
            let hx = if info.known { info.footprint().0 } else { 4.0 };
            self.place.pad_margin = (half_x - hx * o.scale).max(0.0);
        }
        (self.place.pad_falloff, self.place.pad_follow) = (m.falloff, m.follow);
    }

    /// Takes away the modifiers under the selected objects, as one step to undo. Objects their
    /// ground followed go back down onto the terrain.
    pub fn remove_selected_pads(&mut self) {
        let ids: Vec<u32> = self.selection.iter().copied().collect();
        let Some(doc) = &mut self.doc else { return };
        doc.history.begin_group();
        self.set_pad_follow(&ids, false);
        let Some(doc) = &mut self.doc else { return };
        let before = doc.world.modifiers.clone();
        doc.world.modifiers.retain(|m| !m.attached.is_some_and(|id| self.selection.contains(&id)));
        let label = t("Remove terrain modifiers");
        if doc.world.modifiers.len() != before.len() {
            doc.world.recompose(None);
            doc.history.push(label.clone(), Change::Modifiers(before));
        }
        doc.history.end_group(label);
        self.whole_height_changed();
    }

    /// Applies the margin and blend to the modifiers of the selected objects.
    pub fn update_selected_pads(&mut self) {
        let (margin, falloff) = (self.place.pad_margin, self.place.pad_falloff);
        let Some(doc) = &mut self.doc else { return };
        let mut area: Option<Rect> = None;
        for id in &self.selection {
            let Some(o) = doc.world.objects.get(*id).copied() else { continue };
            let info = self.db.get(doc.world.objects.model_path(&o));
            let (hx, hz) = if info.known { info.footprint() } else { (4.0, 4.0) };
            for k in 0..doc.world.modifiers.len() {
                if doc.world.modifiers[k].attached != Some(*id) { continue; }
                let before = doc.world.modifier_rect(&doc.world.modifiers[k]);
                doc.world.modifiers[k].shape = dz_core::world::ModShape::Rect { half_x: hx * o.scale + margin, half_z: hz * o.scale + margin };
                doc.world.modifiers[k].falloff = falloff;
                let after = doc.world.modifier_rect(&doc.world.modifiers[k]);
                for r in [before, after].into_iter().flatten() { area = Some(area.map_or(r, |a| a.union(r))); }
            }
        }
        if let Some(r) = area {
            doc.world.recompose(Some(r));
            doc.history.revision += 1;
            self.height_changed(r);
        }
    }

    pub fn add_pads(&mut self, ids: &[u32], falloff: f32) {
        if self.ground_locked() { return; }
        let Some(doc) = &mut self.doc else { return };
        let before = doc.world.modifiers.clone();
        let mut added = 0;
        let have: HashSet<u32> = before.iter().filter_map(|m| m.attached).collect();
        for id in ids {
            if have.contains(id) {
                continue;
            }
            let Some(o) = doc.world.objects.get(*id).copied() else { continue };
            let info = self.db.get(doc.world.objects.model_path(&o));
            let (hx, hz) = if info.known { info.footprint() } else { (4.0, 4.0) };
            if let Some(mut m) = gen::pad_modifier(&mut doc.world, *id, hx * o.scale, hz * o.scale, self.place.pad_margin, falloff) {
                m.follow = self.place.pad_follow;
                doc.world.modifiers.push(m);
                added += 1;
            }
        }
        if added > 0 {
            doc.world.recompose(None);
            doc.history.push(t("Add terrain modifiers"), Change::Modifiers(before));
            self.whole_height_changed();
            if self.place.pad_follow {
                self.set_pad_follow(ids, true);
            }
        }
    }

    /// Makes the pads under these objects level the ground to the height the object stands
    /// at, or to the ground at its middle again. An object followed this way gets a height of
    /// its own, where it stands now, so that the ground it raises does not lift it as well.
    pub fn set_pad_follow(&mut self, ids: &[u32], on: bool) {
        let Some(doc) = &mut self.doc else { return };
        let (mods_before, mut objects) = (doc.world.modifiers.clone(), Vec::new());
        let mut changed = false;
        for id in ids {
            let has = doc.world.modifiers.iter().any(|m| m.attached == Some(*id));
            // Only an object its ground followed goes back down when that ends.
            let was = doc.world.modifiers.iter().any(|m| m.attached == Some(*id) && m.follow);
            if !has || (!on && !was) { continue; }
            for m in doc.world.modifiers.iter_mut().filter(|m| m.attached == Some(*id)) {
                if m.follow != on {
                    m.follow = on;
                    if !on { m.target = None; }
                    changed = true;
                }
            }
            if let Some(o) = doc.world.objects.get(*id).copied() {
                // Followed, the object keeps the height it stands at; no longer followed, it goes
                // back down onto the terrain, which no longer comes up to it.
                let now = if on {
                    if o.flags & dz_core::objects::FLAG_ABSOLUTE != 0 { o } else {
                        dz_core::objects::Obj { elevation: dz_core::objects::ObjectStore::origin_y(&o, &doc.world.height), flags: o.flags | dz_core::objects::FLAG_ABSOLUTE, ..o }
                    }
                } else {
                    on_ground(&self.db, doc.world.objects.model_path(&o), o)
                };
                if now != o {
                    doc.world.objects.update(*id, now);
                    objects.push((*id, Some(o), Some(now)));
                }
            }
        }
        if !changed && objects.is_empty() { return; }
        let label = t("Ground follows the object");
        let mut steps = 1;
        if !objects.is_empty() {
            doc.history.push(label.clone(), Change::Objects(objects));
            doc.dirty.objects = true;
            steps += 1;
        }
        doc.history.push(label.clone(), Change::Modifiers(mods_before));
        doc.history.group_last(steps, label);
        for id in ids { doc.world.sync_attached(*id); }
        doc.world.recompose(None);
        self.whole_height_changed();
    }

    pub fn import_into_project(&mut self, label: String, f: impl FnOnce(&mut World, &AssetIndex, &Job) -> anyhow::Result<Vec<String>> + Send + 'static) {
        let Some(doc) = &self.doc else { return };
        let mut lite = doc.world.lite();
        let assets = self.assets.clone();
        let label2 = label.clone();
        self.spawn(label, move |job| {
            let notes = f(&mut lite, &assets, job)?;
            Ok(Box::new(move |app: &mut App| {
                let models: Vec<String> = lite.objects.models.iter().map(|m| m.path.clone()).collect();
                let objects: Vec<Obj> = lite.objects.iter().map(|(_, o)| *o).collect();
                let lite_ids: Vec<u32> = lite.objects.iter().map(|(id, _)| id).collect();
                let count = objects.len();
                let ids = app.merge_generated(&label2, models, objects);
                let map: HashMap<u32, u32> = lite_ids.into_iter().zip(ids).collect();
                if let Some(d) = &mut app.doc {
                    for mut r in lite.routes {
                        r.objects = r.objects.iter().filter_map(|i| map.get(i).copied()).collect();
                        d.world.routes.push(r);
                    }
                }
                for n in notes {
                    app.warn(n);
                }
                app.info(tf("Imported {0} objects", &[&count.to_string()]));
            }) as Finish)
        });
    }

    // ---- menu actions

    pub fn import_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title(t("Choose a Terrain Builder or built map folder")).pick_folder() else { return };
        self.scan_for_import(dir);
    }

    /// Looks through a folder and lets the user review what was found.
    pub fn scan_for_import(&mut self, dir: PathBuf) {
        self.spawn(t("Looking through the folder"), move |_| {
            let scan = dz_core::import::scan_folder(&dir);
            let plan = dz_core::import::ImportPlan::from_scan(&dir, &scan);
            Ok(Box::new(move |app: &mut App| app.dialog = Dialog::Import(Box::new(ImportDialog { plan, scan }))) as Finish)
        });
    }

    pub fn run_import(&mut self, plan: dz_core::import::ImportPlan) {
        self.leave_project(move |app| app.start_import(plan));
    }

    fn start_import(&mut self, plan: dz_core::import::ImportPlan) {
        let (assets, db) = (self.assets.clone(), self.db.clone());
        self.spawn(t("Importing map"), move |job| {
            let mut w = dz_core::import::import_plan(&plan, &assets, &db, job)?;
            translate_object_groups(&mut w);
            let missing = dz_core::import::layers_without_surface(&w, db.root());
            Ok(Box::new(move |app: &mut App| {
                // Tiles over the surface limit are marked in the view straight away.
                let over = dz_core::mask_limit::scan_detailed(&w, &dz_core::mask_limit::FixOptions::default());
                app.open_world(w, None);
                app.warn_layers_without_surface(&missing);
                if !over.is_empty() {
                    app.warn(tf("{0} texture tiles use more than the surfaces allowed; they are marked in the 2D view and Project settings can fix them", &[&over.len().to_string()]));
                    app.tile_limit.issues = over;
                }
            }) as Finish)
        });
    }

    pub fn finish_shape(&mut self) {
        let kind = match self.shape.tool {
            ShapeTool::Polygon => ShapeKind::Polygon,
            ShapeTool::Polyline => ShapeKind::Polyline,
            ShapeTool::Point => ShapeKind::Point,
            ShapeTool::Edit => return,
        };
        if self.shape.points.len() < kind.min_points() {
            return;
        }
        let points = std::mem::take(&mut self.shape.points);
        let draw_heights = std::mem::take(&mut self.shape.draw_heights);
        let heights = if !self.shape.snap_to_ground && draw_heights.len() == points.len() { draw_heights } else { Vec::new() };
        let Some(doc) = &mut self.doc else { return };
        let previous = doc.world.shape_layers.clone();
        let w = &mut doc.world;
        if w.shape_layers.is_empty() {
            w.shape_layers.push(ShapeLayer { name: t("Shapes"), visible: true, shapes: Vec::new() });
        }
        w.active_shape_layer = w.active_shape_layer.min(w.shape_layers.len() - 1);
        let layer = &mut w.shape_layers[w.active_shape_layer];
        layer.visible = true;
        let mut shape = MapShape { holes: Vec::new(), heights, spline: None, kind, points, attributes: Vec::new() };
        if self.shape.draw_spline && kind != ShapeKind::Point {
            shape.convert_to_spline(self.shape.spline_steps);
        }
        layer.shapes.push(shape);
        self.shape.selection = BTreeSet::from([(w.active_shape_layer, layer.shapes.len() - 1)]);
        self.shape.vertices.clear();
        doc.history.push(t("Add shape"), Change::Shapes(previous));
    }

    /// Adds the water courses of the terrain as lines of a new shape layer, as one undo step.
    pub fn find_water_courses(&mut self) {
        let Some(d) = &self.doc else { return };
        let small = dz_core::analysis::downsample(&d.world.height, dz_core::analysis::MAX_SIDE);
        let sea = d.world.meta.sea_level;
        let (wetness, length) = (self.shape.course_wetness, self.shape.course_length);
        self.spawn(t("Water courses from the terrain"), move |job| {
            job.stage("Working out where water runs");
            let drainage = dz_core::analysis::Drainage::new(&small, sea);
            let wet = dz_core::analysis::wetness_of(&drainage, sea);
            let lines = dz_core::analysis::water_courses_of(&drainage, &wet, sea, wetness, length, false);
            Ok(Box::new(move |app: &mut App| {
                if lines.is_empty() {
                    app.warn(t("No water course is long enough: lower the wetness or the shortest length"));
                    return;
                }
                let Some(doc) = &mut app.doc else { return };
                let previous = doc.world.shape_layers.clone();
                let shapes: Vec<MapShape> = lines.into_iter().map(|points| MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: dz_core::shapes::ShapeKind::Polyline, points, attributes: Vec::new() }).collect();
                let n = shapes.len();
                doc.world.shape_layers.push(ShapeLayer { name: t("Water courses"), visible: true, shapes });
                doc.world.active_shape_layer = doc.world.shape_layers.len() - 1;
                app.shape.selection.clear();
                doc.history.push(t("Water courses from the terrain"), Change::Shapes(previous));
                app.info(tf("{0} water courses added as lines", &[&n.to_string()]));
            }) as Finish)
        });
    }

    /// The selected shapes that are closed areas, which objects can lie inside.
    pub fn selected_areas(&self) -> usize {
        let Some(doc) = &self.doc else { return 0 };
        self.shape.selection.iter().filter(|(l, s)| doc.world.shape_layers.get(*l).and_then(|l| l.shapes.get(*s)).is_some_and(|s| s.kind == dz_core::shapes::ShapeKind::Polygon)).count()
    }

    /// The outlines of the selected area shapes.
    pub fn selected_rings(&self) -> Vec<Vec<[f32; 2]>> {
        let Some(doc) = &self.doc else { return Vec::new() };
        let shapes = self.shape.selection.iter().filter_map(|(l, s)| doc.world.shape_layers.get(*l)?.shapes.get(*s));
        shapes.filter(|s| s.kind == dz_core::shapes::ShapeKind::Polygon).map(|s| s.points.clone()).collect()
    }

    /// Selects objects, adds them to the selection or takes them out of it, and goes to the
    /// Select tool, where they can be changed.
    pub fn pick_objects(&mut self, ids: Vec<u32>, pick: Pick) {
        if pick == Pick::Replace {
            self.selection.clear();
        }
        match pick {
            Pick::Remove => ids.iter().for_each(|id| { self.selection.remove(id); }),
            _ => self.selection.extend(ids),
        }
        self.leave_browser();
        self.leave_world_details();
        self.selection_rev += 1;
        self.mode = Mode::Select;
        let n = self.selection.len().to_string();
        self.info(tf("{0} objects selected", &[&n]));
    }

    /// Picks every object of a model that the tools may change.
    pub fn select_model(&mut self, model: u32, pick: Pick) {
        let Some(d) = &self.doc else { return };
        let ids = d.world.objects.iter().filter(|(id, o)| o.model == model && d.world.object_interactive(o) && !self.hidden_objects.contains(id)).map(|(id, _)| id).collect();
        self.pick_objects(ids, pick);
    }

    /// Puts each selected object as `change` gives it, as one undo step.
    pub fn change_selection(&mut self, label: String, mut change: impl FnMut(&dz_core::objects::Obj, &World) -> dz_core::objects::Obj) {
        let Some(doc) = &mut self.doc else { return };
        let w = &mut doc.world;
        let mut changes = Vec::new();
        for &id in &self.selection {
            let Some(old) = w.objects.get(id).copied() else { continue };
            let new = change(&old, w);
            if new != old {
                w.objects.update(id, new);
                changes.push((id, Some(old), Some(new)));
            }
        }
        if changes.is_empty() {
            return;
        }
        // Modifiers that level the ground under an object go with it.
        let with_ground: std::collections::HashSet<u32> = w.modifiers.iter().filter_map(|m| m.attached).collect();
        let mut area: Option<Rect> = None;
        for (id, _, _) in changes.iter().filter(|c| with_ground.contains(&c.0)) {
            if let Some(r) = w.sync_attached(*id) { area = Some(area.map_or(r, |a| a.union(r))); }
        }
        let n = changes.len().to_string();
        doc.history.push(label, Change::Objects(changes));
        doc.dirty.objects = true;
        self.selection_rev += 1;
        if let Some(r) = area { self.height_changed(r); }
        self.status = tf("Changed {0} objects", &[&n]);
    }

    /// Selects the objects inside the selected area shapes and goes to the Select tool, where they
    /// can be moved or deleted. With `add` they join what is already selected.
    pub fn select_inside_shapes(&mut self, add: bool) {
        let Some(doc) = &self.doc else { return };
        let found = self.selected_rings().iter().flat_map(|ring| doc.world.objects_inside(ring)).collect();
        self.pick_objects(found, if add { Pick::Add } else { Pick::Replace });
    }

    /// Removes the selected vertices, or the selected shapes.
    pub fn delete_shape_part(&mut self) {
        let vertices = std::mem::take(&mut self.shape.vertices);
        if self.shape.selection.len() == 1 && !vertices.is_empty() {
            let Some(doc) = &mut self.doc else { return };
            let previous = doc.world.shape_layers.clone();
            let (l, s) = *self.shape.selection.iter().next().unwrap();
            if let Some(shape) = doc.world.shape_layers.get_mut(l).and_then(|x| x.shapes.get_mut(s)) {
                let n = shape.edit_points().len();
                let valid: Vec<usize> = vertices.into_iter().filter(|&v| v < n).collect();
                if !valid.is_empty() && n.saturating_sub(valid.len()) >= shape.kind.min_points() {
                    for v in valid.into_iter().rev() {
                        shape.remove_point(v);
                    }
                    doc.history.push(t("Edit shape"), Change::Shapes(previous));
                    return;
                }
            }
        }
        let shapes: Vec<(usize, usize)> = self.shape.selection.iter().copied().collect();
        if !shapes.is_empty() {
            crate::deleting::request(self, crate::deleting::Target::Shapes(shapes));
        }
    }

    pub fn shape_action(&mut self, action: ShapeAction) {
        let Some(doc) = &mut self.doc else { return };
        let previous = doc.world.shape_layers.clone();
        let layers = &mut doc.world.shape_layers;
        match action {
            ShapeAction::New => {
                layers.push(ShapeLayer { name: t("New layer"), visible: true, shapes: Vec::new() });
                let n = layers.len() - 1;
                doc.world.active_shape_layer = n;
                self.shape_rename = Some((n, doc.world.shape_layers[n].name.clone()));
                doc.history.push(t("New layer"), Change::Shapes(previous));
            }
            ShapeAction::Active(i) => {
                doc.world.active_shape_layer = i;
                doc.history.revision += 1;
            }
            ShapeAction::Visible(i) => {
                layers[i].visible ^= true;
                doc.history.revision += 1;
            }
            ShapeAction::Rename(i, name) => {
                let name = name.trim();
                if !name.is_empty() && name != layers[i].name {
                    layers[i].name = name.to_string();
                    doc.history.push(t("Rename"), Change::Shapes(previous));
                }
            }
            ShapeAction::Delete(i) => {
                layers.remove(i);
                doc.world.active_shape_layer = doc.world.active_shape_layer.min(layers_len(&doc.world).saturating_sub(1));
                self.shape.selection.clear();
                doc.history.push(t("Delete layer"), Change::Shapes(previous));
            }
        }
    }

    /// Key points from Terrain Builder: a project or an exported names file.
    pub fn import_keypoints(&mut self) {
        let Some(file) = rfd::FileDialog::new().add_filter("Terrain Builder", &["tv4p", "hpp"]).pick_file() else { return };
        let Some(doc) = &mut self.doc else { return };
        let is_project = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("tv4p"));
        let points = match std::fs::read(&file) {
            Ok(b) if is_project => dz_core::keypoints::parse_tv4p(&b, [doc.world.meta.easting, doc.world.meta.northing]),
            Ok(b) => dz_core::keypoints::parse_hpp(&String::from_utf8_lossy(&b)),
            Err(e) => { self.error(format!("{e:#}")); return }
        };
        if points.is_empty() {
            self.warn(t("No key points in this file"));
            return;
        }
        let before = doc.world.keypoints.clone();
        let n = dz_core::keypoints::merge(&mut doc.world, points);
        doc.history.push(t("Import key points"), Change::KeyPoints(before));
        self.info(tf("{0} key points read", &[&n.to_string()]));
    }

    pub fn add_keypoint(&mut self, x: f32, z: f32) {
        let Some(doc) = &mut self.doc else { return };
        let before = doc.world.keypoints.clone();
        let mut n = doc.world.keypoints.len() + 1;
        while doc.world.keypoints.iter().any(|k| k.name == format!("KeyPoint{n}")) { n += 1; }
        let name = format!("KeyPoint{n}");
        doc.world.keypoints.push(dz_core::keypoints::KeyPoint { text: name.clone(), name, x, z, ..Default::default() });
        doc.history.push(t("Add key point"), Change::KeyPoints(before));
        self.shape.keypoint = Some(doc.world.keypoints.len() - 1);
    }

    pub fn delete_keypoint(&mut self, i: usize) {
        let Some(doc) = &mut self.doc else { return };
        if i >= doc.world.keypoints.len() { return; }
        let before = doc.world.keypoints.clone();
        doc.world.keypoints.remove(i);
        doc.history.push(t("Delete key point"), Change::KeyPoints(before));
        self.shape.keypoint = None;
    }

    /// Puts the signs with the names of places at the roads into them: at the place of one key
    /// point, or at all the settings take. They replace the signs made there before.
    pub fn make_town_signs(&mut self, only: Option<usize>) {
        use dz_core::town_signs;
        let Some(doc) = &self.doc else { return };
        let w = town_signs::copy_for_plan(&doc.world);
        let (db, catalog, s) = (self.db.clone(), self.road_catalog.clone(), crate::sign_ui::settings(self));
        self.spawn(t("Place-name signs"), move |job| {
            job.stage("Finding the roads into the places");
            let plan = town_signs::plan(&w, &db, &catalog, &s, only);
            job.stage("Making the signs");
            let chosen = town_signs::names_in(&w, &plan);
            let made = town_signs::write_models(&w, db.root(), &s, &chosen)?;
            let models = town_signs::models(&w, &s, &chosen);
            for m in &models {
                db.forget(m);
            }
            let names = |list: &[usize]| list.iter().filter_map(|k| w.keypoints.get(*k)).map(|k| k.name.clone()).collect::<Vec<_>>();
            let without = names(&plan.without_roads);
            let points = w.keypoints.clone();
            Ok(Box::new(move |app: &mut App| {
                let Some(doc) = &mut app.doc else { return };
                if doc.world.keypoints != points {
                    app.warn(t("The key points changed while the signs were made. Generate them again."));
                    return;
                }
                if !plan.spots.is_empty() {
                    app.assets = Arc::new(app.assets.changed(models, |_| false));
                    town_signs::remember(&mut doc.world, made, &s, false);
                    let change = town_signs::place(&mut doc.world, &s, &plan, only);
                    doc.history.push(t("Place-name signs"), Change::Objects(change));
                    doc.dirty.objects = true;
                    let places = plan.spots.iter().map(|p| p.place).collect::<std::collections::BTreeSet<_>>().len();
                    app.info(tf("{0} signs placed at {1} places", &[&plan.spots.len().to_string(), &places.to_string()]));
                } else if without.is_empty() {
                    app.warn(t("No signs were made: there are no key points of the chosen kinds, or their roads have signs of the map already."));
                }
                if !without.is_empty() {
                    app.warn(tf("No road leads out of: {0}", &[&without.join(", ")]));
                }
            }) as Finish)
        });
    }

    /// Makes the models of the signs of one key point, or of all the settings take, without
    /// placing them, and shows them in the Content Browser.
    pub fn make_sign_models(&mut self, only: Option<usize>) {
        use dz_core::town_signs;
        let Some(doc) = &self.doc else { return };
        let w = town_signs::copy_for_plan(&doc.world);
        let (db, s) = (self.db.clone(), crate::sign_ui::settings(self));
        let chosen = town_signs::names(&w, &s, only);
        if chosen.is_empty() {
            self.warn(t("There are no key points of the chosen kinds."));
            return;
        }
        self.spawn(t("Place-name signs"), move |job| {
            job.stage("Making the signs");
            let made = town_signs::write_models(&w, db.root(), &s, &chosen)?;
            let models = town_signs::models(&w, &s, &chosen);
            for m in &models {
                db.forget(m);
            }
            Ok(Box::new(move |app: &mut App| {
                let Some(doc) = app.doc.as_mut().filter(|d| d.world.meta.map_id == w.meta.map_id) else { return };
                town_signs::remember(&mut doc.world, made, &s, true);
                doc.history.revision += 1;
                let done = town_signs::sync_folder(&doc.world, db.root());
                if let Err(e) = done { app.error(format!("{e:#}")); }
                app.info(tf("Models of {0} signs were made. Drag them from the Content Browser onto the map.", &[&models.len().to_string()]));
                let folder = models.first().and_then(|m| m.rsplit_once('\\')).map_or(String::new(), |m| m.0.to_string());
                app.assets = Arc::new(app.assets.changed(models, |_| false));
                app.browser.go(crate::asset_browser::Source::Drive(folder));
                app.filter.clear();
                app.bottom = BottomTab::Content;
            }) as Finish)
        });
    }

    /// Deletes the models of signs that were made without placing them and that nothing on the
    /// map uses.
    pub fn drop_sign_models(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        dz_core::town_signs::let_go(&mut doc.world);
        doc.history.revision += 1;
        let root = self.db.root().to_path_buf();
        let done = dz_core::town_signs::sync_folder(&doc.world, &root);
        if let Err(e) = done { self.error(format!("{e:#}")); }
        self.assets = Arc::new(self.assets.changed([], |p| dz_core::town_signs::is_town_sign(p) && !root.join(p).is_file()));
        self.info(t("The unused sign models were deleted"));
    }

    /// Takes away the signs with the names of places: those of one key point, or all.
    pub fn remove_town_signs(&mut self, only: Option<usize>) {
        let Some(doc) = &mut self.doc else { return };
        let change = dz_core::town_signs::place(&mut doc.world, &self.settings.town_signs, &Default::default(), only);
        if change.is_empty() {
            self.info(t("There are no generated signs to remove"));
            return;
        }
        let n = change.len();
        doc.history.push(t("Remove place-name signs"), Change::Objects(change));
        doc.dirty.objects = true;
        self.info(tf("{0} signs removed", &[&n.to_string()]));
    }

    pub fn import_shapes(&mut self) {
        let Some(files) = rfd::FileDialog::new().add_filter("Shapes", &["shp", "tv4s"]).pick_files() else { return };
        self.load_shape_files(files);
    }

    pub fn load_shape_files(&mut self, files: Vec<PathBuf>) {
        self.spawn(t("Import shapes"), move |_| {
            let mut layers = Vec::new();
            for f in &files {
                layers.push(dz_core::shapes::load(f)?);
            }
            Ok(Box::new(move |app: &mut App| {
                let Some(doc) = &mut app.doc else { return };
                let previous = doc.world.shape_layers.clone();
                let (n, warning) = dz_core::shapes::add_layers(&mut doc.world, layers);
                doc.history.push(t("Import shapes"), Change::Shapes(previous));
                if let Some(w) = warning { app.warn(w); }
                app.info(tf("Imported {0} shapes", &[&n.to_string()]));
            }) as Finish)
        });
    }

    pub fn export_shapes(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title(t("Export shapes (SHP)...")).pick_folder() else { return };
        self.write_shapes(&dir);
    }

    /// Writes every visible layer; hidden layers are left out like hidden objects.
    pub fn write_shapes(&mut self, dir: &Path) {
        let Some(doc) = &self.doc else { return };
        let (ex, ey) = (doc.world.meta.easting, doc.world.meta.northing);
        let mut files = 0;
        for l in doc.world.shape_layers.iter().filter(|l| l.visible && !l.shapes.is_empty()) {
            match dz_core::shapes::write_layer(dir, l, ex, ey) {
                Ok(list) => files += list.len(),
                Err(e) => {
                    self.error(format!("{e:#}"));
                    return;
                }
            }
        }
        self.info(tf("Exported {0} shapefiles", &[&files.to_string()]));
    }

    /// Terrain Builder layers into the open project, each as a new object layer.
    pub fn import_tv4l(&mut self) {
        let Some(files) = rfd::FileDialog::new().add_filter("Terrain Builder", &["tv4l"]).pick_files() else { return };
        let Some(doc) = &self.doc else { return };
        let mut lite = doc.world.lite();
        let db = self.db.clone();
        self.spawn(t("Import Terrain Builder layers"), move |job| {
            let layers: Vec<dz_core::import::LayerFile> = files.iter().filter_map(|p| dz_core::tv4l::read_info(p).ok().map(|info| dz_core::import::LayerFile { path: p.clone(), info, import: true })).collect();
            let libraries = files.first().map(|f| dz_core::import::libraries_near(f)).unwrap_or_default();
            anyhow::ensure!(!libraries.is_empty(), "No TemplateLibs folder next to the layers");
            let before = lite.object_layers.len();
            dz_core::import::add_tb_layers(&mut lite, &layers, &libraries, &db, job)?;
            Ok(Box::new(move |app: &mut App| {
                // The libraries stay with the project, for the content browser to show.
                if let Some(d) = app.doc.as_mut() {
                    for l in libraries {
                        if !d.world.template_libraries.contains(&l) { d.world.template_libraries.push(l); }
                    }
                }
                app.merge_layers(lite, before, &t("Import Terrain Builder layers"), &[])
            }) as Finish)
        });
    }

    /// Puts the files with the objects of the project (Object Spawner or DayZ Editor file and the
    /// listing in `cfggameplay.json`) from the mission a Build wrote into the project's own
    /// mission, and saves them in its mission folder, so they are there to edit and copy to a
    /// server. A project without a mission keeps them only in the test mission.
    fn keep_server_files(&mut self, built: &dz_core::mission::Mission) {
        let Some(doc) = self.doc.as_mut() else { return };
        let Some(m) = doc.world.mission.as_mut() else {
            self.info(t("The project has no mission of its own, so the files with its objects are only in the test mission. Make a mission for the project in the mission editor to keep them in the project."));
            return;
        };
        let changed = match dz_core::game_map::copy_server_files(built, m) {
            Ok(c) => c,
            Err(e) => return self.error(format!("{e:#}")),
        };
        let Some(dir) = doc.dir.as_ref().map(|d| d.join(project::MISSION_DIR)) else { return };
        if changed.is_empty() {
            return;
        }
        let rels: Vec<&str> = changed.iter().map(String::as_str).collect();
        match m.write_files(&dir, &rels) {
            Ok(_) => self.info(tf("The files with the objects of the project are saved in the mission of the project: {0}", &[&dir.display().to_string()])),
            Err(e) => self.error(format!("{}: {e:#}", dir.display())),
        }
    }

    /// Puts the layers from `first` on and the objects of `lite` into the project, and hides
    /// the objects of the game `hide` lists, all as one step to undo.
    fn merge_layers(&mut self, lite: World, first: usize, label: &str, hide: &[dz_core::dayz_editor::HiddenObject]) {
        let Some(doc) = &mut self.doc else { return };
        let previous = doc.world.object_layers.clone();
        let mut map: HashMap<u16, u16> = HashMap::new();
        for (i, l) in lite.object_layers.iter().enumerate().skip(first) {
            let n = doc.world.add_object_layer(&l.name);
            let target = &mut doc.world.object_layers[n as usize];
            (target.visible, target.editable, target.export) = (l.visible, l.editable, l.export);
            map.insert(i as u16, n);
        }
        let models: Vec<u32> = lite.objects.models.iter().map(|m| doc.world.objects.intern(&m.path)).collect();
        let mut change = Vec::with_capacity(lite.objects.len());
        for (_, o) in lite.objects.iter() {
            let mut o = *o;
            o.model = models[o.model as usize];
            o.set_layer(map.get(&o.layer()).copied().unwrap_or(0));
            let id = doc.world.objects.insert(o);
            change.push((id, None, Some(o)));
        }
        let count = change.len();
        let (hidden, not_found) = if hide.is_empty() {
            (0, 0)
        } else {
            let (hid, missing) = dz_core::game_map::hide_listed(&mut doc.world, &self.db, hide);
            let n = hid.len();
            change.extend(hid);
            (n, missing)
        };
        doc.history.push(label, Change::ObjectLayers(previous));
        doc.history.push(label, Change::Objects(change));
        doc.history.group_last(2, label);
        doc.dirty.objects = true;
        self.info(tf("Imported {0} objects", &[&count.to_string()]));
        if !hide.is_empty() {
            self.info(tf("{0} objects of the game hidden as the files hide them; {1} not found on this map", &[&hidden.to_string(), &not_found.to_string()]));
        }
    }

    /// Call after layers change: views refresh and unreachable objects leave the selection.
    fn layers_changed(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        doc.world.objects.revision += 1;
        doc.history.revision += 1;
        let w = &doc.world;
        let before = self.selection.len();
        self.selection.retain(|id| w.objects.get(*id).is_some_and(|o| w.object_interactive(o)));
        if self.selection.len() != before {
            self.selection_rev += 1;
        }
    }

    pub fn layer_action(&mut self, action: LayerAction) {
        let Some(doc) = &mut self.doc else { return };
        let layers = &mut doc.world.object_layers;
        match action {
            LayerAction::New => {
                let previous = layers.clone();
                let n = doc.world.add_object_layer(&t("New layer"));
                doc.world.active_layer = n;
                doc.history.push(t("New layer"), Change::ObjectLayers(previous));
                self.layer_rename = Some((n, doc.world.object_layers[n as usize].name.clone()));
            }
            LayerAction::Active(l) => {
                doc.world.active_layer = l;
                doc.history.revision += 1;
                return;
            }
            LayerAction::Visible(l) => layers[l as usize].visible ^= true,
            LayerAction::Editable(l) => layers[l as usize].editable ^= true,
            LayerAction::Export(l) => layers[l as usize].export ^= true,
            LayerAction::Satellite(l) => layers[l as usize].satellite ^= true,
            LayerAction::Snow(l) => layers[l as usize].snow ^= true,
            LayerAction::Solo(l) => {
                for (i, x) in layers.iter_mut().enumerate() {
                    x.editable = i == l as usize;
                }
                layers[l as usize].visible = true;
                doc.world.active_layer = l;
            }
            LayerAction::EditAll => layers.iter_mut().for_each(|x| x.editable = true),
            LayerAction::ShowAll => layers.iter_mut().for_each(|x| x.visible = true),
            LayerAction::Select(l) => {
                let w = &doc.world;
                if !ctx_shift(&self.ctx) {
                    self.selection.clear();
                }
                self.selection.extend(w.objects.iter().filter(|(_, o)| o.layer() == l && w.object_interactive(o)).map(|(id, _)| id));
                self.selection_rev += 1;
                return;
            }
            LayerAction::MoveSelection(l) => {
                let mut change = Vec::with_capacity(self.selection.len());
                for id in &self.selection {
                    let Some(before) = doc.world.objects.get(*id).copied() else { continue };
                    let mut after = before;
                    after.set_layer(l);
                    doc.world.objects.update(*id, after);
                    change.push((*id, Some(before), Some(after)));
                }
                if !change.is_empty() {
                    doc.history.push(t("Move to layer"), Change::Objects(change));
                    doc.dirty.objects = true;
                }
            }
            LayerAction::Owner(l, owner) => {
                if layers[l as usize].owner != owner {
                    let previous = layers.clone();
                    layers[l as usize].owner = owner;
                    doc.history.push(t("Owner of the layer"), Change::ObjectLayers(previous));
                }
            }
            LayerAction::Unlock(l) => {
                let name = layers[l as usize].name.clone();
                if !doc.world.team_unlocked.remove(&name) {
                    doc.world.team_unlocked.insert(name);
                }
            }
            LayerAction::Rename(l, name) => {
                let name = name.trim();
                if !name.is_empty() && name != layers[l as usize].name {
                    let previous = layers.clone();
                    layers[l as usize].name = name.to_string();
                    doc.history.push(t("Rename"), Change::ObjectLayers(previous));
                }
            }
            LayerAction::Delete(l) => {
                if l == 0 { return; }
                let previous = layers.clone();
                let list: Vec<(u32, Obj)> = doc.world.objects.iter().filter(|(_, o)| o.layer() == l).map(|(id, o)| (id, *o)).collect();
                let mut change = Vec::with_capacity(list.len());
                for (id, before) in list {
                    let mut after = before;
                    after.set_layer(0);
                    doc.world.objects.update(id, after);
                    change.push((id, Some(before), Some(after)));
                }
                doc.world.object_layers[l as usize].deleted = true;
                doc.world.active_layer = doc.world.target_layer();
                doc.history.push(t("Delete layer"), Change::Objects(change));
                doc.history.push(t("Delete layer"), Change::ObjectLayers(previous));
                doc.history.group_last(2, t("Delete layer"));
                doc.dirty.objects = true;
            }
            LayerAction::DeleteWithObjects(l) => {
                if l == 0 { return; }
                let previous = layers.clone();
                let ids: BTreeSet<u32> = doc.world.objects.iter().filter(|(_, o)| o.layer() == l).map(|(id, _)| id).collect();
                let any = !ids.is_empty();
                doc.world.object_layers[l as usize].deleted = true;
                doc.world.active_layer = doc.world.target_layer();
                doc.history.push(t("Delete layer"), Change::ObjectLayers(previous));
                if any {
                    self.selection = ids;
                    self.delete_selection();
                    if let Some(d) = &mut self.doc {
                        d.history.group_last(2, t("Delete layer"));
                    }
                }
            }
        }
        self.layers_changed();
    }

    pub fn import_wrp_file(&mut self, f: PathBuf) {
        self.leave_project(move |app| app.start_wrp_import(f));
    }

    fn start_wrp_import(&mut self, f: PathBuf) {
        let db = self.db.clone();
        self.spawn(t("Importing WRP"), move |job| {
            let mut w = dz_core::import::import_wrp(&f, None, &db, job)?;
            translate_object_groups(&mut w);
            // The map's own surfaces, from its folder (the one holding `world`).
            if let Some(cfg) = f.parent().and_then(|p| p.parent()).filter(|m| m.parent().is_some()).and_then(|m| dz_core::import::find_surfaces_cfg(m).into_iter().next()) {
                match dz_core::import::read_surfaces_cfg(&mut w, &cfg, db.root()) {
                    Ok(n) => job.log(format!("{}: {n} surfaces of the map", cfg.display())),
                    Err(e) => job.log(format!("{}: {e:#}", cfg.display())),
                }
            }
            let missing = dz_core::import::layers_without_surface(&w, db.root());
            Ok(Box::new(move |app: &mut App| {
                app.open_world(w, None);
                app.warn_layers_without_surface(&missing);
            }) as Finish)
        });
    }

    /// Opens a world of the game (Chernarus, Livonia...) as a new project to place objects for
    /// the server on.
    pub fn open_game_world(&mut self, game: dz_core::game_map::GameWorld) {
        self.leave_project(move |app| app.load_game_world(game));
    }

    fn load_game_world(&mut self, game: dz_core::game_map::GameWorld) {
        let (db, drive) = (self.db.clone(), self.settings.tools.work_drive.clone());
        let title = game.title();
        self.spawn(tf("Opening {0}", &[&title]), move |job| {
            let mut w = dz_core::game_map::open(&game, &drive, &db, job)?;
            translate_object_groups(&mut w);
            let active = w.active_layer as usize;
            if let Some(l) = w.object_layers.get_mut(active) {
                l.name = t(&l.name);
            }
            let missing = dz_core::import::layers_without_surface(&w, db.root());
            Ok(Box::new(move |app: &mut App| {
                app.open_world(w, None);
                app.warn_layers_without_surface(&missing);
                app.info(tf("{0} is open as the game has it. Objects you place go to the server with Build (F7); the ground, the surfaces and the objects of the game stay as they are, so Paint, Roads, Satellite and terrain sculpting are off, while Holes in Sculpt still work.", &[&title]));
            }) as Finish)
        });
    }

    pub fn import_wrp(&mut self) {
        if let Some(f) = rfd::FileDialog::new().add_filter("WRP", &["wrp"]).pick_file() {
            self.import_wrp_file(f);
        }
    }

    pub fn import_heightmap(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let Some(f) = rfd::FileDialog::new().add_filter("ASC", &["asc"]).pick_file() else { return };
        self.spawn(t("Importing heightmap"), move |_| {
            let g = dz_core::import::read_asc(&f)?;
            Ok(Box::new(move |app: &mut App| {
                let Some(d) = &app.doc else { return };
                if g.map.cols != d.world.base.cols || g.map.rows != d.world.base.rows {
                    app.error(tf("The heightmap has {0} columns, the project {1}", &[&g.map.cols.to_string(), &d.world.base.cols.to_string()]));
                    return;
                }
                app.apply_heights(&t("Import heightmap"), g.map.data);
            }) as Finish)
        });
    }

    pub fn import_satellite(&mut self) {
        if self.doc.is_none() {
            return;
        }
        self.ensure_mod_layers();
        let Some(f) = rfd::FileDialog::new().add_filter("Image", &["png", "bmp", "jpg", "tga", "tif"]).pick_file() else { return };
        self.spawn(t("Importing satellite image"), move |_| {
            let img = dz_core::terrain::RgbImage::load(&f)?;
            Ok(Box::new(move |app: &mut App| {
                let Some(d) = &mut app.doc else { return };
                d.world.satellite = Some(img);
                // The new picture is the original the satellite modifiers now lie on.
                d.world.sat_image_replaced();
                app.renderer.lock().unwrap().set_satellite(d.world.satellite.as_ref());
                d.dirty.satellite = true;
                d.history.revision += 1;
                app.detail_center = [f32::MIN, f32::MIN];
            }) as Finish)
        });
    }

    pub fn import_mask(&mut self) {
        let Some(doc) = &self.doc else { return };
        let Some(f) = rfd::FileDialog::new().add_filter("Image", &["png", "bmp", "tga", "tif"]).pick_file() else { return };
        let mut layers = doc.world.layers.clone();
        self.spawn(t("Importing mask"), move |job| {
            let img = dz_core::terrain::RgbImage::load(&f)?;
            let mask = dz_core::import::mask_from_image(&img, &mut layers, job)?;
            Ok(Box::new(move |app: &mut App| {
                let Some(d) = &mut app.doc else { return };
                d.world.layers = layers;
                d.world.mask = mask;
                d.dirty.mask = true;
                d.history.revision += 1;
                app.whole_mask_changed();
                app.push_palette();
                app.reload_layer_textures();
            }) as Finish)
        });
    }

    pub fn import_layers_cfg(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let Some(f) = rfd::FileDialog::new().add_filter("layers.cfg", &["cfg"]).pick_file() else { return };
        match std::fs::read(&f).map_err(anyhow::Error::from).and_then(|b| dz_core::layers_cfg::parse(&String::from_utf8_lossy(&b))) {
            Ok(layers) => {
                if let Some(d) = &mut self.doc {
                    d.world.layers = layers;
                    d.history.revision += 1;
                }
                self.push_palette();
                self.reload_layer_textures();
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    pub fn import_objects_txt(&mut self) {
        let Some(f) = rfd::FileDialog::new().add_filter("Terrain Builder", &["txt"]).pick_file() else { return };
        let db = self.db.clone();
        self.import_into_project(t("Import objects"), move |w, a, _| {
            let text = String::from_utf8_lossy(&std::fs::read(&f)?).into_owned();
            let (list, missing) = dz_core::import::parse_tb_objects(&text, w, a, &db, false);
            for o in list {
                w.objects.insert(o);
            }
            Ok(missing.into_iter().map(|m| format!("? {m}")).collect())
        });
    }

    /// DayZ Editor and Object Spawner files, as many as are picked.
    pub fn import_dayz_objects(&mut self) {
        let Some(files) = rfd::FileDialog::new().add_filter("DayZ Editor / Object Spawner", &["dze", "json"]).pick_files() else { return };
        self.import_dayz_files(files);
    }

    pub fn import_dayz_files(&mut self, paths: Vec<PathBuf>) {
        let mut files = Vec::with_capacity(paths.len());
        for p in &paths {
            match dz_core::dayz_editor::ObjectFile::read(p) {
                Ok(f) => files.push(f),
                Err(e) => self.error(format!("{e:#}")),
            }
        }
        self.import_object_files(files);
    }

    /// The objects a server mission folder places: its Object Spawner and DayZ Editor files.
    pub fn import_dayz_mission_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title(t("Choose a mission folder")).pick_folder() else { return };
        self.import_mission_objects(dir);
    }

    pub fn import_mission_objects(&mut self, dir: PathBuf) {
        let found = dz_core::dayz_editor::MissionObjects::read_folder(&dir);
        self.import_found_objects(found);
    }

    /// The objects the server mission of the project places.
    pub fn import_project_mission_objects(&mut self) {
        let Some(m) = self.doc.as_ref().and_then(|d| d.world.mission.as_ref()) else { return };
        let found = dz_core::dayz_editor::MissionObjects::of_mission(m);
        self.import_found_objects(found);
    }

    fn import_found_objects(&mut self, found: dz_core::dayz_editor::MissionObjects) {
        for f in &found.own {
            self.info(tf("{0} left out: DZ World Editor writes it at Build from the objects of a project", &[f]));
        }
        for f in &found.missing {
            self.warn(tf("{0} is listed in cfggameplay.json but is not in the mission", &[f]));
        }
        if found.files.is_empty() {
            self.warn(t("The mission has no Object Spawner or DayZ Editor files to import"));
            return;
        }
        self.import_object_files(found.files);
    }

    /// Imports DayZ Editor and Object Spawner files, each into a layer of its own, as one step
    /// to undo. On a map of the game the objects the files hide are hidden here too.
    fn import_object_files(&mut self, files: Vec<dz_core::dayz_editor::ObjectFile>) {
        if files.is_empty() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let mut lite = doc.world.lite();
        let classes = crate::mission_ui::class_index(self);
        let work_drive = self.settings.tools.work_drive.clone();
        let (db, assets) = (self.db.clone(), self.assets.clone());
        let label = t("Import DayZ Editor / Object Spawner");
        self.spawn(label.clone(), move |job| {
            let loaded = if classes.is_none() {
                let root = PathBuf::from(&work_drive);
                root.is_dir().then(|| dz_core::mission::classes::ClassIndex::scan_work_drive(&root))
            } else {
                None
            };
            let cls = classes.as_deref().or(loaded.as_ref());
            let before = lite.object_layers.len();
            job.log(tf("{0} files", &[&files.len().to_string()]));
            let (report, hidden) = dz_core::dayz_editor::import_object_files(&files, &mut lite, &db, &assets, cls);
            Ok(Box::new(move |app: &mut App| {
                for r in &report {
                    if let Some(e) = &r.error {
                        app.error(format!("{}: {e}", r.name));
                    }
                    if let Some(map) = &r.other_map {
                        app.warn(tf("{0} was made on another map: {1}", &[&r.name, map]));
                    }
                    for m in &r.missing {
                        app.warn(format!("{}: ? {m}", r.name));
                    }
                }
                let game = app.doc.as_ref().is_some_and(|d| d.world.meta.game_map.is_some());
                app.merge_layers(lite, before, &label, if game { &hidden } else { &[] });
            }) as Finish)
        });
    }

    pub fn import_forest(&mut self) {
        let Some(f) = rfd::FileDialog::new().add_filter("DayZForests", &["json"]).pick_file() else { return };
        self.import_into_project(t("Import DayZForests project"), move |w, a, _| {
            let (_, missing) = dz_core::import::import_forest_project(&f, w, a)?;
            Ok(missing.into_iter().map(|m| format!("? {m}")).collect())
        });
    }

    pub fn import_road_project(&mut self) {
        let Some(f) = rfd::FileDialog::new().add_filter("Road Studio", &["dzroad", "json"]).pick_file() else { return };
        self.import_into_project(t("Import Road Studio project"), move |w, _, _| {
            dz_core::import::import_road_document(&f, w)?;
            Ok(Vec::new())
        });
    }

    pub fn import_tv4p(&mut self) {
        let Some(f) = rfd::FileDialog::new().add_filter("TV4P", &["tv4p"]).pick_file() else { return };
        self.import_into_project(t("Import TV4P roads"), move |w, _, _| {
            Ok(dz_core::import::import_tv4p_report(&f, w, Some(0))?.1)
        });
    }

    // ---- export and build

    fn export_options(&self, source: bool) -> dz_core::export::ExportOptions {
        dz_core::export::ExportOptions { root: self.settings.tools.work_drive.clone(), layers: true, world: true, config: true, source, rebuild_roads: self.settings.rebuild_roads_on_build }
    }

    fn report(&mut self, r: dz_core::export::ExportReport) {
        self.info(tf("Exported to {0}: {1} tiles, {2} materials, {3} objects", &[&r.folder.display().to_string(), &r.tiles.to_string(), &r.rvmats.to_string(), &r.objects.to_string()]));
        if !r.missing_models.is_empty() {
            self.warn(tf("Models not found on the work drive ({0}), placed without height correction", &[&r.missing_models.len().to_string()]));
            for m in r.missing_models.iter().take(30) {
                self.warn(format!("  {m}"));
            }
        }
        for w in r.warnings {
            self.warn(w);
        }
    }

    pub fn export_map(&mut self, source: bool) {
        self.ensure_satellite();
        let Some(doc) = &self.doc else { return };
        if doc.world.meta.game_map.is_some() {
            self.warn(t("A world of the game is not exported as a map: Build (F7) writes the placed objects into the server mission."));
            return;
        }
        let (w, db, opts) = (doc.world.clone(), self.db.clone(), self.export_options(source));
        self.bottom = BottomTab::Build;
        self.spawn(t("Exporting map"), move |job| {
            let mut r = dz_core::export::run(&w, &db, &opts, job)?;
            let cache = r.road_cache.take();
            Ok(Box::new(move |app: &mut App| {
                if let (Some(cache), Some(doc)) = (cache, &mut app.doc) {
                    doc.world.road_cache = Some(cache);
                    doc.dirty.road_cache = true;
                }
                app.report(r);
            }) as Finish)
        });
    }

    /// Export, binarise and optionally start the game.
    /// Builds the map (and plays it), after the map check when it is turned on.
    pub fn build(&mut self, run: bool) {
        // A world of the game is not built: what is placed on it goes to the server.
        if self.doc.as_ref().is_some_and(|d| d.world.meta.game_map.is_some()) {
            self.build_on_game_world(run);
            return;
        }
        if run {
            self.play();
        } else {
            self.build_first(false);
        }
    }

    /// Builds the map (and plays it), after the map check when it is turned on.
    pub fn build_first(&mut self, run: bool) {
        if self.settings.check_before_build {
            crate::map_check::run(self, Some(run));
        } else {
            self.build_checked(run);
        }
    }

    /// Plays the map. When it was built and nothing that goes into its PBOs changed since, only
    /// the mission is written and the game starts; when it changed, the user is asked whether to
    /// build it first; when it was never built, it is built.
    fn play(&mut self) {
        self.ensure_satellite();
        let Some(doc) = &self.doc else { return };
        let problems = self.settings.tools.check();
        if !problems.is_empty() {
            for p in problems {
                self.error(p);
            }
            return;
        }
        let (w, paths) = (doc.world.clone(), self.settings.tools.clone());
        let (client, mods, use_player_start) = (self.settings.with_client, self.settings.extra_mods.clone(), self.settings.use_player_start);
        self.bottom = BottomTab::Build;
        self.spawn(t("Checking the last build"), move |job| {
            job.stage("Checking the last build");
            let id = w.meta.map_id.clone();
            let fingerprint = dz_core::project::build_fingerprint(&w);
            let state = dz_core::build::build_state(&paths, &id, &w.meta.build_folders, &fingerprint);
            if state != dz_core::build::BuildState::Current {
                return Ok(Box::new(move |app: &mut App| match state {
                    dz_core::build::BuildState::None => app.build_first(true),
                    _ => app.dialog = Dialog::BuildBeforePlay { unknown: state == dz_core::build::BuildState::Unknown },
                }) as Finish);
            }
            job.log("The map has not changed since its last build: only the mission is written.");
            let session = start_test(&w, &paths, client, &mods, use_player_start, job)?;
            Ok(Box::new(move |app: &mut App| {
                app.session = Some(session);
                app.info(t("The map has not changed since its last build, so the game starts without building it. Only the mission is written."));
            }) as Finish)
        });
    }

    /// Writes the mission and starts the game on the map as it was last built.
    pub fn play_without_build(&mut self) {
        let Some(doc) = &self.doc else { return };
        let (w, paths) = (doc.world.clone(), self.settings.tools.clone());
        let (client, mods, use_player_start) = (self.settings.with_client, self.settings.extra_mods.clone(), self.settings.use_player_start);
        self.bottom = BottomTab::Build;
        self.spawn(t("Starting map"), move |job| {
            let session = start_test(&w, &paths, client, &mods, use_player_start, job)?;
            Ok(Box::new(move |app: &mut App| {
                app.session = Some(session);
                app.info(t("The game starts on the last build of the map. Only the mission is written."));
            }) as Finish)
        });
    }

    /// Builds the map (and plays it) without checking it first.
    pub fn build_checked(&mut self, run: bool) {
        self.ensure_satellite();
        let Some(doc) = &self.doc else { return };
        if doc.world.meta.game_map.is_some() {
            self.build_on_game_world(run);
            return;
        }
        let problems = self.settings.tools.check();
        if !problems.is_empty() {
            for p in problems {
                self.error(p);
            }
            return;
        }
        let (mut w, db, opts, paths) = (doc.world.clone(), self.db.clone(), self.export_options(false), self.settings.tools.clone());
        let (client, mods, use_player_start) = (self.settings.with_client, self.settings.extra_mods.clone(), self.settings.use_player_start);
        self.bottom = BottomTab::Build;
        self.spawn(if run { t("Building and starting map") } else { t("Building map") }, move |job| {
            let id = w.meta.map_id.clone();
            dz_core::build::forget_build(&paths, &id);
            let mut report = dz_core::export::run(&w, &db, &opts, job)?;
            let new_cache = report.road_cache.take();
            if let Some(cache) = &new_cache {
                w.road_cache = Some(cache.clone());
            }
            // What this build is made from, kept with it so Play can tell when it is needed again.
            let fingerprint = dz_core::project::build_fingerprint(&w);
            dz_core::build::build_pbo(&paths, &id, &w.meta.build_folders, job)?;
            if let Err(e) = dz_core::build::stamp_build(&paths, &id, &w.meta.build_folders, &fingerprint) {
                job.log(format!("Could not keep what the build was made from, so Play will ask to build again: {e:#}"));
            }
            let session = if run { Some(start_test(&w, &paths, client, &mods, use_player_start, job)?) } else { None };
            Ok(Box::new(move |app: &mut App| {
                if let (Some(cache), Some(doc)) = (new_cache, &mut app.doc) {
                    doc.world.road_cache = Some(cache);
                    doc.dirty.road_cache = true;
                }
                app.report(report);
                app.session = session;
                app.info(t("Build finished"));
            }) as Finish)
        });
    }

    /// Writes the test mission of a project on a world of the game, with the placed objects as
    /// an Object Spawner file, and optionally starts the game on it.
    fn build_on_game_world(&mut self, run: bool) {
        let Some(doc) = &self.doc else { return };
        let problems = self.settings.tools.check();
        if !problems.is_empty() {
            for p in problems {
                self.error(p);
            }
            return;
        }
        let mut w = doc.world.export_copy(false);
        w.mission = doc.world.mission.clone();
        // The generators keep what they removed, which the server hides.
        w.generators = doc.world.generators.clone();
        let server = w.meta.game_map.as_ref().map(|g| g.server).unwrap_or_default();
        let paths = self.settings.tools.clone();
        let (client, mut mods, use_player_start) = (self.settings.with_client, self.settings.extra_mods.clone(), self.settings.use_player_start);
        // The DayZ Editor Loader runs on the server and, to hide things, in the game too.
        if run && server == dz_core::game_map::ServerObjects::DayzEditor {
            let found = dz_core::game_map::LoaderMods::find(&paths.dayz);
            let Some(loader) = found.mods() else {
                self.error(t("The DayZ Editor Loader mod or the Dabs Framework it needs is not among the mods of DayZ. Subscribe to both on the Steam Workshop and start the DayZ launcher once, or choose the Object Spawner in Build > Server objects."));
                return;
            };
            mods = [mods.trim().trim_end_matches(';'), &loader].iter().filter(|m| !m.is_empty()).copied().collect::<Vec<_>>().join(";");
        }
        let db = self.db.clone();
        let classes = crate::mission_ui::class_index(self);
        self.bottom = BottomTab::Build;
        self.spawn(if run { t("Building and starting map") } else { t("Building map") }, move |job| {
            let loaded = if classes.is_none() && paths.work_drive.is_dir() {
                job.stage("Reading the classes of the game");
                Some(dz_core::mission::classes::ClassIndex::scan_work_drive(&paths.work_drive))
            } else {
                None
            };
            // Snow on buildings and folders chosen to be packed go into a mod of the project,
            // which the server and the players load beside the game's map.
            job.stage("Making the snow models");
            let made = dz_core::snow::write_models(&w, &db, &paths.work_drive)?;
            if made > 0 {
                job.log(format!("{made} snow models made again in {}.", dz_core::snow::FOLDER));
            }
            dz_core::town_signs::sync_folder(&w, &paths.work_drive)?;
            if dz_core::game_map::write_holes(&w, &paths.work_drive)? {
                job.log(format!("Terrain holes written to {}.", dz_core::holes::FOLDER));
            }
            let map_mod = dz_core::build::build_game_map_mod(&paths, &w.meta.map_id, &w.meta.build_folders, job)?;
            job.stage("Writing the mission");
            let (mission, files, built) = dz_core::game_map::write_mission(&w, &paths, &db, classes.as_deref().or(loaded.as_ref()), job)?;
            dz_core::build::apply_player_start(&mission, use_player_start.then_some(w.meta.spawn))?;
            job.log(format!("{}: {} objects placed and {} hidden in {}", mission.display(), files.placed, files.hidden, files.files.join(", ")));
            let session = if run {
                let id = mission.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                Some(dz_core::build::launch_mission(&paths, &mission, map_mod.as_deref(), &data_dir().join("session").join(&id), client, &mods, job)?)
            } else {
                None
            };
            Ok(Box::new(move |app: &mut App| {
                app.session = session;
                app.keep_server_files(&built);
                if let Some(m) = &map_mod {
                    app.info(tf("The mod {0} holds the snow, terrain holes and the packed folders of the project. The server and the players load it beside the game's map.", &[&m.display().to_string()]));
                }
                let file = mission.join(files.files.first().map(String::as_str).unwrap_or_default()).display().to_string();
                let placed = files.placed.to_string();
                let many = files.files.len() > 1;
                let count = files.files.len().to_string();
                match server {
                    dz_core::game_map::ServerObjects::ObjectSpawner if many => {
                        app.info(tf("Object Spawner: {0} objects written to {1} files in {2}. On your server, copy them to the mission folder, add them to objectSpawnersArr in cfggameplay.json and set enableCfgGameplayFile = 1 in the server config.", &[&placed, &count, &mission.display().to_string()]));
                        if files.not_hidden > 0 {
                            app.warn(tf("{0} objects of the game stay on the server: the Object Spawner cannot hide them. Choose the DayZ Editor Loader in Build > Server objects.", &[&files.not_hidden.to_string()]));
                        }
                    }
                    dz_core::game_map::ServerObjects::DayzEditor if many => {
                        app.info(tf("DayZ Editor Loader: {0} objects placed in {1} files and {2} objects of the game hidden, in {3}. On your server, copy those files to EditorFiles in the mission folder and run the server with the DayZ Editor Loader and Dabs Framework mods; players need them too when objects are hidden.", &[&placed, &count, &files.hidden.to_string(), &mission.join("EditorFiles").display().to_string()]));
                    }
                    dz_core::game_map::ServerObjects::ObjectSpawner => {
                        app.info(tf("Object Spawner: {0} objects written to {1}. On your server, copy that file to the mission folder, add it to objectSpawnersArr in cfggameplay.json and set enableCfgGameplayFile = 1 in the server config.", &[&placed, &file]));
                        if files.not_hidden > 0 {
                            app.warn(tf("{0} objects of the game stay on the server: the Object Spawner cannot hide them. Choose the DayZ Editor Loader in Build > Server objects.", &[&files.not_hidden.to_string()]));
                        }
                    }
                    dz_core::game_map::ServerObjects::DayzEditor => {
                        app.info(tf("DayZ Editor Loader: {0} objects placed and {1} objects of the game hidden by {2}. On your server, copy that file to EditorFiles in the mission folder and run the server with the DayZ Editor Loader and Dabs Framework mods; players need them too when objects are hidden.", &[&placed, &files.hidden.to_string(), &file]));
                    }
                }
            }) as Finish)
        });
    }

    pub fn stop_session(&mut self) {
        if let Some(mut s) = self.session.take() {
            let _ = s.server.kill();
            if let Some(c) = &mut s.client {
                let _ = c.kill();
            }
            self.info(t("Test session stopped"));
        }
    }

    pub fn generate_navmesh(&mut self) {
        let Some(doc) = &self.doc else { return };
        if doc.world.meta.game_map.is_some() {
            self.warn(t("A world of the game has its navmesh already."));
            return;
        }
        let paths = self.settings.tools.clone();
        let id = doc.world.meta.map_id.clone();
        let spawn = doc.world.meta.spawn;
        let session = data_dir().join("session").join(&id);
        self.bottom = BottomTab::Build;
        self.spawn(t("Starting navmesh tools"), move |job| {
            dz_core::build::prepare_mission(&paths, &id, spawn, job)?;
            let server = dz_core::build::launch_navmesh(&paths, &id, &session, job)?;
            Ok(Box::new(move |app: &mut App| {
                app.session = Some(dz_core::build::Session { server, client: None });
                app.info(t("Navmesh server started. Generate the mesh in NavMeshGenerator, save it as navmesh.nm in the map's navmesh folder, then build again."));
            }) as Finish)
        });
    }

    /// Saves the next rendered frame as a PNG; used by automated checks.
    pub fn pending_shot(&mut self, path: String, ctx: &egui::Context) {
        self.shot_path = Some(path);
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
    }

    pub fn shot_path_set(&mut self, path: String) {
        self.shot_path = Some(path);
    }

    pub fn handle_screenshots(&mut self, ctx: &egui::Context) {
        let images: Vec<_> = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }).collect());
        for image in images {
            if crate::mcp_bridge::deliver_screenshot(self, &image) {
                continue;
            }
            if let Some(p) = self.shot_path.take() {
                let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                let _ = image::save_buffer(&p, &bytes, image.width() as u32, image.height() as u32, image::ColorType::Rgba8);
            }
        }
    }

    pub fn open_folder(&self, p: &Path) {
        let _ = std::process::Command::new("explorer").arg(p).spawn();
    }

    pub fn open_project_folder(&mut self) {
        match self.doc.as_ref().and_then(|d| d.dir.clone()) {
            Some(dir) => self.open_folder(&dir),
            None => self.warn(t("Save the project first")),
        }
    }

    pub fn open_mission_folder(&mut self) {
        match self.doc.as_ref().and_then(|d| d.dir.clone()) {
            Some(dir) => {
                let mdir = dir.join(dz_core::project::MISSION_DIR);
                if mdir.is_dir() {
                    self.open_folder(&mdir);
                } else {
                    self.warn(t("Save the project first"));
                }
            }
            None => self.warn(t("Save the project first")),
        }
    }

    pub fn sync_language(&mut self, code: &str) {
        crate::i18n::set_language(code);
        self.settings.language = code.to_string();
        self.settings.save();
    }
}

/// Writes the test mission of a map and starts the server (and the game) on it, with the mod of
/// the map as it was last built.
fn start_test(w: &dz_core::world::World, paths: &dz_core::build::ToolPaths, client: bool, mods: &str, use_player_start: bool, job: &dz_core::Job) -> anyhow::Result<dz_core::build::Session> {
    let id = &w.meta.map_id;
    dz_core::build::write_test_mission(paths, w, use_player_start, job)?;
    dz_core::build::launch(paths, id, &data_dir().join("session").join(id), client, mods, job)
}

/// Bridges of a road, and the points where it has to meet what it crosses.
fn route_decks(world: &dz_core::world::World, i: usize) -> Vec<dz_core::world::BridgeDeck> {
    use dayz_road_tool::rails::is_track_family as track;
    use dz_core::world::ModShape;
    let route = &world.routes[i];
    let mut decks = route.decks.clone();
    if track(&route.family) {
        return decks;
    }
    for (j, other) in world.routes.iter().enumerate() {
        let rail = track(&other.family);
        if j == i || (!rail && j > i) {
            continue;
        }
        let shaped = other.modifier.and_then(|id| world.modifiers.iter().find(|m| m.id == id)).and_then(|m| match &m.shape {
            ModShape::Line { points, heights, gaps, .. } => Some((points.iter().zip(heights).map(|(p, h)| [p[0], p[1], *h]).collect::<Vec<_>>(), gaps.clone())),
            _ => None,
        });
        let graded = shaped.is_some();
        let ground = world.ground();
        let (line, gaps) = shaped.unwrap_or_else(|| (other.centerline.iter().map(|p| [p[0], p[1], ground.sample(p[0], p[1])]).collect(), Vec::new()));
        let lift = match (rail, graded) {
            (true, true) => gen::RAIL_CROSSING_LIFT,
            (true, false) => gen::RAIL_CROSSING_LIFT_UNGRADED,
            _ => 0.0,
        };
        decks.extend(gen::crossing_decks(&route.centerline, &line, &gaps, lift, &route.decks));
    }
    decks
}

/// When a route was only lengthened at one end since its last fit: whether at its end, and
/// its new waypoints beyond the old end, nearest first.
/// A `side` x `side` picture of a square RGBA texture `size` pixels wide, each pixel the
/// average of the block it stands for.
fn layer_thumb(rgba: &[u8], size: usize, side: usize) -> egui::ColorImage {
    let step = (size / side).max(1);
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let mut sum = [0u32; 3];
            for dy in 0..step {
                for dx in 0..step {
                    let k = ((y * step + dy).min(size - 1) * size + (x * step + dx).min(size - 1)) * 4;
                    for c in 0..3 {
                        sum[c] += rgba.get(k + c).copied().unwrap_or(0) as u32;
                    }
                }
            }
            let n = (step * step) as u32;
            out.extend_from_slice(&[(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([side, side], &out)
}

/// The layers an import sorts objects into, named in the language of the interface.
fn translate_object_groups(w: &mut dz_core::world::World) {
    for l in &mut w.object_layers {
        if dz_core::world::OBJECT_GROUPS.contains(&l.name.as_str()) {
            l.name = t(&l.name);
        }
    }
}

fn extension(r: &dz_core::world::RoadRoute) -> Option<(bool, Vec<[f32; 2]>)> {
    let (old, now) = (&r.fitted, &r.points);
    // The waypoints of the last fit tell it best; without them it is guessed from the line.
    if old.len() < 2 {
        return beyond_centerline(r);
    }
    if now.len() <= old.len() {
        return None;
    }
    let extra = now.len() - old.len();
    if now[..old.len()] == old[..] {
        return Some((true, now[old.len()..].to_vec()));
    }
    if now[extra..] == old[..] {
        return Some((false, now[..extra].iter().rev().copied().collect()));
    }
    None
}

/// For a route without a record of its last fit: the waypoints past either end of its centre
/// line are the new ones, when there are some at one end only.
fn beyond_centerline(r: &dz_core::world::RoadRoute) -> Option<(bool, Vec<[f32; 2]>)> {
    let (line, points) = (&r.centerline, &r.points);
    let (Some(&first), Some(&last)) = (line.first(), line.last()) else { return None };
    let d = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let near = |end: [f32; 2]| (0..points.len()).min_by(|a, b| d(points[*a], end).total_cmp(&d(points[*b], end))).filter(|k| d(points[*k], end) < 15.0);
    let (at_start, at_end) = (near(first)?, near(last)?);
    match (at_start > 0, at_end + 1 < points.len()) {
        (false, true) => Some((true, points[at_end + 1..].to_vec())),
        (true, false) => Some((false, points[..at_start].iter().rev().copied().collect())),
        _ => None,
    }
}

#[cfg(test)]
mod extension_tests {
    #[test]
    fn a_route_lengthened_at_one_end_is_told_apart() {
        let mut r: dz_core::world::RoadRoute = serde_json::from_value(serde_json::json!({
            "name": "r", "family": "f", "points": [[0.0, 0.0], [10.0, 0.0]], "centerline": [], "objects": [],
            "terrain_route": false, "settings": dayz_road_tool::document::RoutingSettings::default(),
        })).unwrap();
        r.fitted = r.points.clone();
        r.parts = vec![dayz_road_tool::roads::PlacedPart { model: "a".into(), reverse: false, position: [0.0, 0.0], rotation: 0.0 }];
        r.points.push([20.0, 5.0]);
        assert_eq!(super::extension(&r), Some((true, vec![[20.0, 5.0]])));
        r.points = vec![[-20.0, 0.0], [-10.0, 0.0], [0.0, 0.0], [10.0, 0.0]];
        assert_eq!(super::extension(&r), Some((false, vec![[-10.0, 0.0], [-20.0, 0.0]])));
        // A point moved inside the route needs the whole fit.
        r.points = vec![[0.0, 1.0], [10.0, 0.0], [20.0, 0.0]];
        assert_eq!(super::extension(&r), None);
        // A route that keeps no record is told from its centre line.
        r.parts.clear();
        r.fitted.clear();
        r.centerline = vec![[0.0, 0.0], [5.0, 0.0], [10.0, 0.0]];
        r.points = vec![[0.0, 0.0], [10.0, 0.0], [30.0, 0.0], [40.0, 5.0]];
        assert_eq!(super::extension(&r), Some((true, vec![[30.0, 0.0], [40.0, 5.0]])));
        r.points = vec![[-30.0, 0.0], [0.0, 0.0], [10.0, 0.0]];
        assert_eq!(super::extension(&r), Some((false, vec![[-30.0, 0.0]])));
    }
}

/// An object standing on the terrain: its height counted from the ground again, with the
/// model resting on its land contact points.
/// Why objects cannot go to a layer: it is hidden, locked, or someone else's in team work.
pub fn layer_warning(w: &World, layer: u16) -> String {
    match w.object_layers.get(layer as usize) {
        Some(l) if w.layer_foreign(layer) => tf("The active layer belongs to {0}. Unlock it in the outliner to work on it anyway.", &[&l.owner]),
        _ => t("The active layer is hidden or locked"),
    }
}

pub fn on_ground(db: &dz_core::model_info::ModelDb, path: &str, o: dz_core::objects::Obj) -> dz_core::objects::Obj {
    let info = db.get(path);
    let elevation = if info.contact_count > 0 { -info.contact_y * o.scale } else { 0.0 };
    dz_core::objects::Obj { elevation, flags: o.flags & !dz_core::objects::FLAG_ABSOLUTE, ..o }
}

/// "name (copy)", or with a number when that is taken.
fn copy_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    let copy = t("copy");
    (1..).map(|n| if n == 1 { format!("{base} ({copy})") } else { format!("{base} ({copy} {n})") }).find(|n| !taken(n)).unwrap()
}

/// Copies objects in place with the terrain modifiers attached to them. Returns the change to
/// undo and the copy of each object.
fn copy_objects(w: &mut dz_core::world::World, ids: &[u32]) -> (Vec<(u32, Option<dz_core::objects::Obj>, Option<dz_core::objects::Obj>)>, std::collections::HashMap<u32, u32>) {
    let mut change = Vec::new();
    let mut map = std::collections::HashMap::new();
    for id in ids {
        let Some(o) = w.objects.get(*id).copied() else { continue };
        let n = w.objects.insert(o);
        change.push((n, None, Some(o)));
        map.insert(*id, n);
        let attached: Vec<dz_core::world::TerrainModifier> = w.modifiers.iter().filter(|m| m.attached == Some(*id)).cloned().collect();
        for mut m in attached {
            m.id = w.new_modifier_id();
            m.attached = Some(n);
            w.modifiers.push(m);
        }
    }
    (change, map)
}
