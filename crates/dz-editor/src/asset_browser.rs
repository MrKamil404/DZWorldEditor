//! The content browser, laid out like the one of Unreal Engine: sources on the left, the
//! contents of a folder in a grid with breadcrumbs above it, and the details of what is
//! selected on the right. Besides the models of the work drive it holds folders made by the
//! user, the library and the built-in generators, presets and modifiers, which are locked.
use crate::app::{App, Dialog, LineAction, Mode};
use crate::i18n::{t, tf};
use crate::library_ui::LibDrag;
use crate::theme;
use dz_core::library::{in_folder, parent_folder, LibraryItem, BUILT_IN, GENERATORS_ROOT, LINK_LIBRARY, PREFABS_ROOT, PRESETS_ROOT};
use dz_core::world::{find_surface, ModMode, ModShape, SurfaceLayer};
use eframe::egui::{self, pos2, vec2, Color32, Rect, Stroke};
use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Something the browser shows that can be selected, dragged and placed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    Model(String),
    /// An object preset of the library.
    Preset(u64),
    /// A generator, built in or of the library.
    Generator(u64),
    /// A forest preset, built in or of the library.
    Forest(String),
    /// A biome: its place in `dz_core::biomes::all`, the built-in ones first, then the user's own.
    Biome(usize),
    /// A road type of the road catalog.
    Road(String),
    /// One of `MODIFIERS`.
    Modifier(usize),
    /// A prefab of the library.
    Prefab(u64),
    /// A kind of generated bridge or tunnel: built in (`beams`..., `tunnel:vault`...) or a kit of
    /// the library (`kit:<file>`); see `kits_ui`.
    Bridge(String),
}

/// Several things dragged out of the browser at once.
#[derive(Clone, Debug)]
pub struct Dragged(pub Vec<Pick>);

/// A folder dragged out of the browser, kept as a shortcut where it is dropped in the user's
/// folders: the shortcut (see [`source_link`]).
#[derive(Clone, Debug)]
struct FolderDrag(String);

/// Groups of the browser that are not folders of the work drive or of the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    BuiltIn,
    BuiltInGenerators,
    BuiltInPresets,
    BuiltInPrefabs,
    BuiltInModifiers,
    Library,
    LibraryGenerators,
    LibraryPresets,
    LibraryPrefabs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A folder of the work drive; "" is its top.
    Drive(String),
    /// A folder made by the user; "" is the top of them.
    Folder(String),
    Group(Group),
    /// Every model with a surface assigned to it.
    Surfaced,
    /// The Terrain Builder template libraries of the project, or the models of one of them.
    Templates(Option<usize>),
    /// A folder of the library's generators and presets, by its name in the library.
    LibFolder(String),
    /// A category of a built-in group, by its place in [`categories`].
    Category(Group, usize),
}

/// The folders a built-in group is sorted into.
fn categories(g: Group) -> &'static [&'static str] {
    match g {
        Group::BuiltInGenerators => &["Terrain", "Surfaces and vegetation", "Objects in areas", "Objects along lines", "Water", "Landscape"],
        Group::BuiltInPresets => &["Forests", "Roads", "Walls and fences", "Rocks and stones", "Wrecks", "Props and debris", "Street and roadside", "Biomes", "Bridges", "Tunnels", "Railway tracks", "Underground", "Beaches and coast", "Place-name signs"],
        Group::BuiltInModifiers => &["Levelling", "Raise and lower", "Fill and cut", "Terrain stamps"],
        _ => &[],
    }
}

/// The categories of the built-in presets that hold bridges, tunnels and railway tracks, shown
/// with the experimental features (generated roads).
pub const BRIDGES: usize = 8;
pub const TUNNELS: usize = 9;
pub const TRACKS: usize = 10;
pub const UNDERGROUND: usize = 11;
/// The styles of place-name signs, always shown.
pub const SIGNS: usize = 13;

/// What the kinds of a category of bridges, tunnels, tracks or underground kits are for.
pub fn kit_kind(category: usize) -> &'static str {
    match category {
        TUNNELS => "tunnel",
        TRACKS => "track",
        UNDERGROUND => "underground",
        SIGNS => "sign",
        _ => "bridge",
    }
}

/// Whether the category `c` of group `g` is shown.
fn shown_category(app: &App, g: Group, c: usize) -> bool {
    g != Group::BuiltInPresets || !matches!(c, BRIDGES | TUNNELS | TRACKS | UNDERGROUND) || app.settings.experimental
}

/// The category of a built-in generator.
fn generator_category(kind: &dz_core::library::GeneratorKind) -> usize {
    use dz_core::library::GeneratorKind as K;
    match kind {
        // The wrecks and decals set up as a damage zone are laid on areas, unlike the plain ones.
        K::Wrecks(g) if g.zone => 2,
        K::Terrain(_) | K::Erosion(_) | K::ThermalErosion { .. } | K::Terraces { .. } | K::LineTerrain(_) | K::Landform(_) => 0,
        K::Forest(_) | K::SurfacePaint { .. } | K::Biomes(_) => 1,
        K::Settlement(_) | K::Town(_) | K::SummerCamp(_) | K::Military(_) | K::Airfield(_) | K::Runway(_) | K::Castle(_) | K::Places(_) | K::Scatter(_) | K::Area(_) | K::Remove(_) | K::GridArea(_) => 2,
        K::Fence(_) | K::PowerLine(_) | K::Line(_) | K::Roadside(_) | K::Wrecks(_) | K::TreeAlley(_) | K::Roadblock(_) | K::Trench(_) | K::Trail(_) | K::BendLine(_) | K::Underground(_) | K::Cableway(_) | K::Roads(_) | K::Railways(_) | K::PowerNet(_) => 3,
        K::Dressing(_) | K::Snow(_) | K::Ivy(_) | K::Stands(_) => 2,
        K::River(_) | K::Pond(_) | K::Dam(_) | K::Lakes(_) | K::SeaIce(_) => 4,
        K::Coast(_) | K::Cliffs(_) | K::Fields(_) | K::Orchard(_) | K::Wetland(_) => 5,
    }
}

/// The category of a built-in modifier of `MODIFIERS`.
fn modifier_category(i: usize) -> usize {
    if MODIFIERS[i].form.is_some() {
        return 3;
    }
    match MODIFIERS[i].mode {
        ModMode::Flatten => 0,
        ModMode::Offset => 1,
        _ => 2,
    }
}

/// What marks a library folder being renamed, so it is not taken for a folder of the user.
const LIB_RENAME: char = '\u{1}';

/// Where an item of the library whose home folder is `home` shows: that folder, or the top
/// of its group (`root`).
pub fn library_source_of(home: &str, root: &str) -> Source {
    library_source(if home.is_empty() { root } else { home })
}

/// Where a forest preset shows: the library's presets for one of the user's, the forests of
/// the built-in presets for the others.
pub fn forest_source(own: bool) -> Source {
    if own { Source::Group(Group::LibraryPresets) } else { Source::Category(Group::BuiltInPresets, 0) }
}

/// Where a built-in object preset of category `cat` shows in the browser.
pub fn built_in_object_source(cat: &str) -> Source {
    match categories(Group::BuiltInPresets).iter().position(|c| *c == cat) {
        Some(i) => Source::Category(Group::BuiltInPresets, i),
        None => Source::Group(Group::BuiltInPresets),
    }
}

/// The source showing a folder of the library: one of its groups or a folder of its own.
fn library_source(name: &str) -> Source {
    match name {
        "" => Source::Group(Group::Library),
        GENERATORS_ROOT => Source::Group(Group::LibraryGenerators),
        PRESETS_ROOT => Source::Group(Group::LibraryPresets),
        PREFABS_ROOT => Source::Group(Group::LibraryPrefabs),
        n => Source::LibFolder(n.to_string()),
    }
}

/// The names the built-in groups have in shortcuts.
const BUILT_IN_LINKS: [(Group, &str); 4] = [(Group::BuiltInGenerators, "generators"), (Group::BuiltInPresets, "presets"), (Group::BuiltInPrefabs, "prefabs"), (Group::BuiltInModifiers, "modifiers")];

/// The shortcut kept in a folder of the user for a place of the browser, as `kind:value`
/// text (see `AssetFolder::links`). Places are kept by name, not by their place in a list,
/// so that a shortcut still finds them when others are added. The user's own folders have
/// none: they are in the user's folders already.
fn source_link(s: &Source) -> Option<String> {
    let built_in = |g: Group| BUILT_IN_LINKS.iter().find(|b| b.0 == g).map(|b| b.1);
    Some(match s {
        Source::Drive(p) => format!("drive:{p}"),
        Source::Folder(_) => return None,
        Source::Group(Group::BuiltIn) => "builtin:".to_string(),
        Source::Group(g @ (Group::BuiltInGenerators | Group::BuiltInPresets | Group::BuiltInPrefabs | Group::BuiltInModifiers)) => format!("builtin:{}", built_in(*g)?),
        Source::Group(Group::Library) => LINK_LIBRARY.to_string(),
        Source::Group(Group::LibraryGenerators) => format!("{LINK_LIBRARY}{GENERATORS_ROOT}"),
        Source::Group(Group::LibraryPresets) => format!("{LINK_LIBRARY}{PRESETS_ROOT}"),
        Source::Group(Group::LibraryPrefabs) => format!("{LINK_LIBRARY}{PREFABS_ROOT}"),
        Source::LibFolder(n) => format!("{LINK_LIBRARY}{n}"),
        Source::Surfaced => "surfaced:".to_string(),
        Source::Templates(None) => "templates:".to_string(),
        Source::Templates(Some(i)) => format!("templates:{}", TEMPLATE_NAMES.with(|n| n.borrow().get(*i).cloned())?),
        Source::Category(g, i) => format!("builtin:{}/{}", built_in(*g)?, categories(*g).get(*i)?),
    })
}

/// The place a shortcut of [`source_link`] leads to, if it is still there.
fn link_source(app: &App, link: &str) -> Option<Source> {
    let (kind, v) = link.split_once(':')?;
    let built_in = |k: &str| BUILT_IN_LINKS.iter().find(|b| b.1 == k).map(|b| b.0);
    Some(match kind {
        "drive" => Source::Drive(v.to_string()),
        "lib" if v.is_empty() || app.library.library_folder_exists(v) => library_source(v),
        "builtin" if v.is_empty() => Source::Group(Group::BuiltIn),
        "builtin" => match v.split_once('/') {
            None => Source::Group(built_in(v)?),
            Some((g, c)) => {
                let g = built_in(g)?;
                Source::Category(g, categories(g).iter().position(|x| *x == c)?)
            }
        },
        "surfaced" => Source::Surfaced,
        "templates" if v.is_empty() => Source::Templates(None),
        "templates" => Source::Templates(Some(app.browser.templates.libraries.iter().position(|l| l.0 == v)?)),
        _ => return None,
    })
}

/// The shortcut kept in a folder of the user for something that is neither a model nor an
/// object preset; those two have lists of their own in the folder.
fn pick_link(app: &App, p: &Pick) -> Option<String> {
    Some(match p {
        Pick::Model(_) | Pick::Preset(_) => return None,
        Pick::Generator(id) => format!("generator:{id}"),
        Pick::Prefab(id) => format!("prefab:{id}"),
        Pick::Forest(n) => format!("forest:{n}"),
        Pick::Road(n) => format!("road:{n}"),
        Pick::Bridge(k) => format!("bridge:{k}"),
        Pick::Biome(i) => format!("biome:{}", dz_core::biomes::get(&app.library.biomes, *i)?.name),
        Pick::Modifier(i) => format!("modifier:{}", MODIFIERS.get(*i)?.name),
    })
}

/// What a shortcut of [`pick_link`] stands for, if it is still there.
fn link_pick(app: &App, link: &str) -> Option<Pick> {
    let (kind, v) = link.split_once(':')?;
    Some(match kind {
        "generator" => Pick::Generator(v.parse().ok().filter(|id| generator(app, *id).is_some())?),
        "prefab" => Pick::Prefab(v.parse().ok().filter(|id| app.prefab(*id).is_some())?),
        "forest" if app.library.forest_presets.iter().any(|p| p.name == v) || dz_core::gen::forest_preset_names().iter().any(|n| n == v) => Pick::Forest(v.to_string()),
        "road" if app.road_families.iter().any(|f| f == v) => Pick::Road(v.to_string()),
        "bridge" => Pick::Bridge(v.to_string()),
        "biome" => Pick::Biome(dz_core::biomes::all(&app.library.biomes).position(|b| b.name == v)?),
        "modifier" => Pick::Modifier(MODIFIERS.iter().position(|m| m.name == v)?),
        _ => return None,
    })
}

/// Picks sorted into what a folder of the user keeps them as: models, object presets and
/// shortcuts.
fn split_picks(app: &App, picks: &[Pick]) -> (Vec<String>, Vec<u64>, Vec<String>) {
    let models = picks.iter().filter_map(|p| if let Pick::Model(m) = p { Some(m.clone()) } else { None }).collect();
    let presets = picks.iter().filter_map(|p| if let Pick::Preset(id) = p { Some(*id) } else { None }).collect();
    (models, presets, picks.iter().filter_map(|p| pick_link(app, p)).collect())
}

/// The shortcuts to places of the browser in a folder of the user ("" for the top), with the
/// places they lead to.
fn folder_links(app: &App, folder: &str) -> Vec<(String, Source)> {
    app.library.folder(folder).map(|f| f.links.iter().filter_map(|l| Some((l.clone(), link_source(app, l)?))).collect()).unwrap_or_default()
}

/// The way to a place from the top of the browser, for tooltips.
fn path_label(s: &Source) -> String {
    s.crumbs().into_iter().map(|c| c.0).collect::<Vec<_>>().join(" › ")
}

/// The name a folder of the user is shown with: the top of them has none of its own.
fn user_folder_label(name: &str) -> String {
    if name.is_empty() { t("My folders") } else { name.replace('/', " › ") }
}

impl Source {
    fn parent(&self) -> Option<Source> {
        match self {
            Source::Drive(p) if !p.is_empty() => Some(Source::Drive(p.rsplit_once('\\').map_or("", |x| x.0).to_string())),
            Source::Folder(n) if !n.is_empty() => Some(Source::Folder(parent_folder(n).to_string())),
            Source::Group(Group::BuiltInGenerators | Group::BuiltInPresets | Group::BuiltInPrefabs | Group::BuiltInModifiers) => Some(Source::Group(Group::BuiltIn)),
            Source::Group(Group::LibraryGenerators | Group::LibraryPresets | Group::LibraryPrefabs) | Source::Templates(None) | Source::Surfaced => Some(Source::Group(Group::Library)),
            Source::Templates(Some(_)) => Some(Source::Templates(None)),
            Source::LibFolder(n) => Some(library_source(parent_folder(n))),
            Source::Category(g, _) => Some(Source::Group(*g)),
            _ => None,
        }
    }
    /// The path shown above the grid, as (label, source) from the top.
    fn crumbs(&self) -> Vec<(String, Source)> {
        let mut out = Vec::new();
        let mut at = Some(self.clone());
        while let Some(s) = at {
            out.push((s.label(), s.clone()));
            at = s.parent();
        }
        out.reverse();
        out
    }
    fn label(&self) -> String {
        match self {
            Source::Drive(p) if p.is_empty() => t("Work drive"),
            Source::Drive(p) => p.rsplit('\\').next().unwrap_or(p).to_string(),
            Source::Folder(n) if n.is_empty() => t("My folders"),
            Source::Folder(n) => n.rsplit('/').next().unwrap_or(n).to_string(),
            Source::Group(g) => t(match g {
                Group::BuiltIn => "Built-in",
                Group::BuiltInGenerators | Group::LibraryGenerators => "Generators",
                Group::BuiltInPresets | Group::LibraryPresets => "Presets",
                Group::BuiltInModifiers => "Modifiers",
                Group::BuiltInPrefabs | Group::LibraryPrefabs => "Prefabs",
                Group::Library => "Library",
            }),
            Source::Surfaced => t("Models with a surface"),
            Source::Templates(None) => t("Project templates"),
            Source::Templates(Some(i)) => TEMPLATE_NAMES.with(|n| n.borrow().get(*i).cloned()).unwrap_or_default(),
            Source::LibFolder(n) => n.rsplit('/').next().unwrap_or(n).to_string(),
            Source::Category(g, i) => t(categories(*g).get(*i).copied().unwrap_or("")),
        }
    }
    fn locked(&self) -> bool {
        matches!(self, Source::Group(Group::BuiltIn | Group::BuiltInGenerators | Group::BuiltInPresets | Group::BuiltInPrefabs | Group::BuiltInModifiers) | Source::Category(..))
    }
}

thread_local! {
    /// Names of the template libraries shown, for the labels of their folders.
    static TEMPLATE_NAMES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The template libraries of the project, read again when their list changes.
#[derive(Default)]
struct Templates {
    /// What the project had when the list was made.
    key: Option<(Vec<std::path::PathBuf>, Option<std::path::PathBuf>)>,
    files: Vec<std::path::PathBuf>,
    /// (name, models)
    libraries: Vec<(String, Vec<String>)>,
}

impl Templates {
    fn update(&mut self, files: Vec<std::path::PathBuf>) {
        if files == self.files {
            return;
        }
        self.libraries = files.iter().map(|f| {
            let name = f.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let text = std::fs::read(f).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            (name, dz_core::tv4l::library_models(&text))
        }).collect();
        self.files = files;
        TEMPLATE_NAMES.with(|n| *n.borrow_mut() = self.libraries.iter().map(|l| l.0.clone()).collect());
    }
}

/// Reads the template libraries of the project when their list has changed.
pub(crate) fn keep_templates_current(app: &mut App) {
    let key = app.doc.as_ref().map(|d| (d.world.template_libraries.clone(), d.world.road_project.clone()));
    if app.browser.templates.key != key {
        app.browser.templates.key = key;
        let files = project_templates(app);
        app.browser.templates.update(files);
    }
}

/// The name the interface shows for a name of the program.
fn shown_name(name: &str) -> String {
    t(name)
}

/// The places `in:`, `generator:` and the like of a search may name besides the folders of the
/// work drive.
pub(crate) fn search_places(app: &App) -> dz_core::find::Places<'_> {
    dz_core::find::Places {
        templates: &app.browser.templates.libraries,
        folders: &app.library.asset_folders,
        library: Some(&app.library),
        built_in_generators: &app.built_in,
        built_in_objects: &app.built_in_objects,
        built_in_prefabs: &app.built_in_prefabs,
        map_generators: app.doc.as_ref().map_or(&[][..], |d| &d.world.generators[..]),
        shown: Some(&shown_name),
    }
}

/// What the places of a search depend on: when it changes, they are worked out again.
fn places_key(app: &App) -> usize {
    let l = &app.library;
    let map = app.doc.as_ref().map_or(0, |d| d.world.generators.len() + d.world.objects.models.len());
    l.generators.len() + l.objects.len() + l.prefabs.len() + l.biomes.len() + l.forest_presets.len() + l.asset_folders.iter().map(|f| f.models.len() + 1).sum::<usize>()
        + app.browser.templates.libraries.iter().map(|l| l.1.len()).sum::<usize>() + map * 7919
}

thread_local! {
    /// The scope of the last search, ready to test models: (text, places key, test).
    static SCOPE: std::cell::RefCell<Option<(String, usize, std::rc::Rc<dz_core::find::ScopeTest>)>> = const { std::cell::RefCell::new(None) };
}

/// The scope of search `text` made ready to test models, kept while the search and its places
/// stay the same, as a generator is read through for its models.
pub(crate) fn scope_test(app: &App, text: &str, filter: &dz_core::find::TextFilter) -> std::rc::Rc<dz_core::find::ScopeTest> {
    let key = places_key(app);
    SCOPE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((kept, k, test)) = c.as_ref() {
            if kept == text && *k == key {
                return test.clone();
            }
        }
        let test = std::rc::Rc::new(filter.scope.test(&search_places(app)));
        *c = Some((text.to_string(), key, test.clone()));
        test
    })
}

/// The models of the map, by path.
fn used_models(app: &App) -> HashSet<&str> {
    app.doc.as_ref().map(|d| d.world.objects.models.iter().map(|m| m.path.as_str()).collect()).unwrap_or_default()
}

/// The template libraries of a project; one imported before they were kept takes those next
/// to its Terrain Builder project.
fn project_templates(app: &App) -> Vec<std::path::PathBuf> {
    let Some(d) = &app.doc else { return Vec::new() };
    if !d.world.template_libraries.is_empty() {
        return d.world.template_libraries.clone();
    }
    d.world.road_project.as_deref().map(dz_core::import::libraries_near).unwrap_or_default()
}

/// A terrain modifier that comes with the program, placed where it is dropped.
pub struct ModTemplate {
    pub name: &'static str,
    pub mode: ModMode,
    shape: fn() -> ModShape,
    pub amount: f32,
    pub falloff: f32,
    /// A terrain stamp of this form, instead of `shape`.
    pub form: Option<StampForm>,
}

impl ModTemplate {
    pub fn shape(&self) -> ModShape {
        match self.form {
            Some(f) => dz_core::terrain_stamps::form_shape(f),
            None => (self.shape)(),
        }
    }
}

use dz_core::terrain_stamps::StampForm;

const fn stamp(name: &'static str, form: StampForm) -> ModTemplate {
    ModTemplate { name, mode: ModMode::Offset, shape: || ModShape::Circle { radius: 1.0 }, amount: 0.0, falloff: 0.0, form: Some(form) }
}

pub const MODIFIERS: [ModTemplate; 20] = [
    ModTemplate { name: "Flatten (circle)", mode: ModMode::Flatten, shape: || ModShape::Circle { radius: 12.0 }, amount: 0.0, falloff: 10.0, form: None },
    ModTemplate { name: "Flatten (rectangle)", mode: ModMode::Flatten, shape: || ModShape::Rect { half_x: 10.0, half_z: 10.0 }, amount: 0.0, falloff: 10.0, form: None },
    ModTemplate { name: "Raise", mode: ModMode::Offset, shape: || ModShape::Circle { radius: 15.0 }, amount: 3.0, falloff: 15.0, form: None },
    ModTemplate { name: "Lower", mode: ModMode::Offset, shape: || ModShape::Circle { radius: 15.0 }, amount: -3.0, falloff: 15.0, form: None },
    ModTemplate { name: "Fill up to the level", mode: ModMode::Fill, shape: || ModShape::Circle { radius: 15.0 }, amount: 0.0, falloff: 12.0, form: None },
    ModTemplate { name: "Cut down to the level", mode: ModMode::Cut, shape: || ModShape::Circle { radius: 15.0 }, amount: 0.0, falloff: 12.0, form: None },
    stamp("Crater", StampForm::Crater),
    stamp("Hill", StampForm::Hill),
    stamp("Ridge", StampForm::Ridge),
    stamp("Quarry", StampForm::Quarry),
    stamp("Embankment", StampForm::Mound),
    stamp("Valley", StampForm::Valley),
    stamp("Volcano", StampForm::Volcano),
    stamp("Dunes", StampForm::Dunes),
    stamp("Plateau / Mesa", StampForm::Mesa),
    stamp("Bomb crater field", StampForm::BombField),
    stamp("Trench", StampForm::Trench),
    stamp("Cliff", StampForm::Cliff),
    stamp("Levee / Dyke", StampForm::Levee),
    stamp("Pond basin", StampForm::PondBasin),
];

/// The folders of the work drive as a tree, made once for each scan.
#[derive(Default)]
struct DriveTree {
    key: usize,
    children: BTreeMap<String, Vec<String>>,
}

impl DriveTree {
    fn build(assets: &dz_core::assets::AssetIndex) -> Self {
        let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for folder in assets.by_folder.keys() {
            let mut path = folder.as_str();
            while !path.is_empty() {
                let parent = path.rsplit_once('\\').map_or("", |x| x.0);
                let list = children.entry(parent.to_string()).or_default();
                if list.iter().any(|c| c == path) {
                    break;
                }
                list.push(path.to_string());
                path = parent;
            }
        }
        for list in children.values_mut() {
            list.sort();
        }
        Self { key: 0, children }
    }
}

/// A large model view that turns when dragged, rendered in the background.
pub struct Preview3d {
    shown: Option<(String, i32, i32)>,
    texture: Option<egui::TextureHandle>,
    busy: bool,
    wanted: Option<(String, i32, i32)>,
    failed: Option<String>,
    yaw: f32,
    pitch: f32,
    mesh: Arc<Mutex<Option<(String, Arc<forest_core::model3d::ModelMesh>)>>>,
    tx: Sender<(String, i32, i32, Option<Vec<u8>>)>,
    rx: Receiver<(String, i32, i32, Option<Vec<u8>>)>,
}

const PREVIEW: u32 = 320;

impl Default for Preview3d {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { shown: None, texture: None, busy: false, wanted: None, failed: None, yaw: 35.0, pitch: 12.0, mesh: Default::default(), tx, rx }
    }
}

impl Preview3d {
    fn poll(&mut self, ctx: &egui::Context, db: &dz_core::model_info::ModelDb) {
        while let Ok((model, yaw, pitch, px)) = self.rx.try_recv() {
            self.busy = false;
            match px {
                Some(px) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied([PREVIEW as usize; 2], &px);
                    match &mut self.texture {
                        Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                        None => self.texture = Some(ctx.load_texture("asset_preview", image, egui::TextureOptions::LINEAR)),
                    }
                    self.failed = None;
                }
                None => self.failed = Some(model.clone()),
            }
            self.shown = Some((model, yaw, pitch));
        }
        if !self.busy {
            if let Some(w) = self.wanted.take() {
                self.start(w, ctx, db);
            }
        }
    }
    fn request(&mut self, model: &str, ctx: &egui::Context, db: &dz_core::model_info::ModelDb) {
        let want = (model.to_string(), self.yaw.round() as i32, self.pitch.round() as i32);
        if self.shown.as_ref() == Some(&want) || self.wanted.as_ref() == Some(&want) {
            return;
        }
        if self.busy {
            self.wanted = Some(want);
        } else {
            self.start(want, ctx, db);
        }
    }
    fn start(&mut self, (model, yaw, pitch): (String, i32, i32), ctx: &egui::Context, db: &dz_core::model_info::ModelDb) {
        self.busy = true;
        let (tx, cache, db, ctx) = (self.tx.clone(), self.mesh.clone(), db.clone(), ctx.clone());
        std::thread::spawn(move || {
            let cached = cache.lock().unwrap().as_ref().filter(|c| c.0 == model).map(|c| c.1.clone());
            let mesh = cached.or_else(|| {
                let file = db.file(&model);
                let mesh = forest_core::model3d::load_model_lod(&file, db.root(), 512, 0).ok().or_else(|| crate::models::thumbnail_mesh(&file, &Default::default()))?;
                let mesh = Arc::new(mesh);
                *cache.lock().unwrap() = Some((model.clone(), mesh.clone()));
                Some(mesh)
            });
            let px = mesh.map(|m| forest_core::model3d::render_preview(&m, PREVIEW, (yaw as f32).to_radians(), (pitch as f32).to_radians()));
            let _ = tx.send((model, yaw, pitch, px));
            ctx.request_repaint();
        });
    }
}

/// Bitmask of DayZ map / mod origins recognized from P:\ asset paths.
const MAP_CHERNARUS: u8 = 1 << 0;
const MAP_LIVONIA: u8 = 1 << 1;
const MAP_SAKHAL: u8 = 1 << 2;
const MAP_NASDARA: u8 = 1 << 3;
const MAP_MODS: u8 = 1 << 4;
const MAP_ALL: u8 = MAP_CHERNARUS | MAP_LIVONIA | MAP_SAKHAL | MAP_NASDARA | MAP_MODS;

const ALL_MAP_BITS: [u8; 5] = [MAP_CHERNARUS, MAP_LIVONIA, MAP_SAKHAL, MAP_NASDARA, MAP_MODS];

/// Classifies a normalized P:\ model path into its DayZ map origin (Chernarus, Livonia `_bliss`,
/// Sakhal `_sakhal`, Nasdara `_takistan`, or third-party Mods outside `dz\`).
fn map_origin(path: &str) -> u8 {
    let mut parts = path.split(['\\', '/']).filter(|s| !s.is_empty());
    let Some(first) = parts.next() else { return MAP_MODS };
    if !first.eq_ignore_ascii_case("dz") {
        return MAP_MODS;
    }
    for seg in parts {
        let low = seg.to_ascii_lowercase();
        if low.ends_with("_bliss") {
            return MAP_LIVONIA;
        }
        if low.ends_with("_sakhal") {
            return MAP_SAKHAL;
        }
        if low.ends_with("_takistan") {
            return MAP_NASDARA;
        }
    }
    MAP_CHERNARUS
}

fn map_origin_meta(bit: u8) -> (&'static str, Color32) {
    match bit {
        MAP_CHERNARUS => ("Chernarus", Color32::from_rgb(109, 163, 101)),
        MAP_LIVONIA => ("Livonia", Color32::from_rgb(200, 155, 75)),
        MAP_SAKHAL => ("Sakhal", Color32::from_rgb(108, 168, 217)),
        MAP_NASDARA => ("Nasdara", Color32::from_rgb(217, 138, 84)),
        _ => ("Mods", Color32::from_rgb(168, 127, 212)),
    }
}

#[derive(PartialEq)]
struct DriveItemsKey {
    folder: String,
    filter: String,
    kind: u8,
    maps: u8,
    search_only_folder: bool,
    only_used: bool,
    hide_proxy: bool,
    assets_len: usize,
    /// Models of the map and of the template libraries, which `used:` and `in:` look at.
    map_models: usize,
    templates: usize,
    places: usize,
}

struct DriveItemsCache {
    key: DriveItemsKey,
    items: Arc<Vec<Item>>,
    picks: Arc<Vec<Pick>>,
}

/// State of the browser.
pub struct Browser {
    pub source: Source,
    back: Vec<Source>,
    forward: Vec<Source>,
    pub selected: Vec<Pick>,
    anchor: Option<Pick>,
    /// 0 everything, 1 trees and bushes, 2 other models.
    kind: u8,
    /// Bitmask of enabled map origins (`MAP_ALL` = no map filter).
    maps: u8,
    /// When searching on the drive, restrict results to the open folder.
    search_only_folder: bool,
    /// Show only models currently placed on the map.
    only_used: bool,
    /// Left tree scope: 0 All, 1 Work drive, 2 Library, 3 My folders.
    tree_scope: u8,
    /// Live filter text for the left folder tree.
    tree_filter: String,
    tree: DriveTree,
    drive_cache: Option<DriveItemsCache>,
    preview: Preview3d,
    /// The model of a preset shown in the preview instead of its first one.
    preview_item: Option<String>,
    /// (folder, new name) while a folder is being renamed.
    rename: Option<(String, String)>,
    templates: Templates,
    /// The suggestion of the search chosen with the arrow keys.
    suggest_at: usize,
    /// The search text for which Escape hid the suggestions.
    suggest_hidden: Option<String>,
    /// Where the suggestions were last shown, kept open while the pointer is over them.
    suggest_rect: Option<Rect>,
    /// What follows the cursor while something is dragged out of the browser.
    ghost: Option<(Vec<egui::TextureId>, String, Color32, &'static str)>,
    /// What the dragged thing would be dropped on, set by the view under the cursor each frame.
    pub drop_hint: Option<Result<String, String>>,
    /// A model to scroll the grid to once, after it was shown from the map.
    scroll_to: Option<String>,
    /// The folder of the user what is being dragged was taken out of: dropped on another of
    /// the user's folders it moves there.
    drag_from: Option<String>,
}

impl Default for Browser {
    fn default() -> Self {
        Self { source: Source::Drive(String::new()), back: Vec::new(), forward: Vec::new(), selected: Vec::new(), anchor: None, kind: 0, maps: MAP_ALL, search_only_folder: false, only_used: false, tree_scope: 0, tree_filter: String::new(), tree: DriveTree::default(), drive_cache: None, preview: Preview3d::default(), preview_item: None, rename: None, templates: Templates::default(), suggest_at: 0, suggest_hidden: None, suggest_rect: None, ghost: None, drop_hint: None, scroll_to: None, drag_from: None }
    }
}

impl Browser {
    pub fn go(&mut self, to: Source) {
        if to != self.source {
            self.back.push(std::mem::replace(&mut self.source, to));
            self.forward.clear();
        }
    }
    /// Opens the folder of a model and selects it there.
    pub fn reveal(&mut self, path: &str) {
        let p = dz_core::objects::ObjectStore::normalize_path(path);
        self.go(Source::Drive(p.rsplit_once('\\').map_or("", |x| x.0).to_string()));
        self.selected = vec![Pick::Model(p.clone())];
        self.anchor = Some(Pick::Model(p.clone()));
        self.preview_item = None;
        self.scroll_to = Some(p);
    }

    /// Opens `source` with `pick` selected in it.
    pub fn show_pick(&mut self, source: Source, pick: Pick) {
        self.go(source);
        self.selected = vec![pick.clone()];
        self.anchor = Some(pick);
        self.preview_item = None;
    }

    pub fn models(&self) -> Vec<String> {
        self.selected.iter().filter_map(|p| if let Pick::Model(m) = p { Some(m.clone()) } else { None }).collect()
    }
    pub fn presets(&self) -> Vec<u64> {
        self.selected.iter().filter_map(|p| if let Pick::Preset(id) = p { Some(*id) } else { None }).collect()
    }
}

/// One tile of the grid.
#[derive(Clone)]
enum Item {
    Folder(Source),
    /// A shortcut to a place of the browser kept in a folder of the user, and that place.
    Link(String, Source),
    Asset(Pick),
}

/// What a tile is drawn with.
struct Look {
    name: String,
    images: Vec<egui::TextureId>,
    letter: &'static str,
    color: Color32,
    stripe: Color32,
    locked: bool,
    surface: Option<Color32>,
    count: Option<usize>,
    tooltip: String,
    /// A terrain modifier, drawn as the profile it gives the ground.
    profile: Option<usize>,
}

/// The ground before and after a modifier of `MODIFIERS`, as heights 0..1 across 0..1.
fn profile(i: usize, x: f32) -> (f32, f32) {
    let m = &MODIFIERS[i];
    // A stamp: its section from west to east through the middle.
    if let Some(f) = m.form {
        let s = dz_core::terrain_stamps::builtin(f).sample(x * 2.0 - 1.0, 0.0);
        return (0.45, 0.45 + 0.4 * s);
    }
    let d = (x - 0.5).abs();
    let w = 1.0 - ((d - 0.18) / 0.16).clamp(0.0, 1.0);
    let w = w * w * (3.0 - 2.0 * w);
    let bell = (-(d * d) / 0.02).exp();
    let level = 0.5;
    let base = 0.48 + 0.07 * (x * 11.0).sin() + match m.mode {
        ModMode::Fill => -0.22 * bell,
        ModMode::Cut => 0.22 * bell,
        _ => 0.0,
    };
    let to_level = base + (level - base) * w;
    let after = match m.mode {
        ModMode::Flatten => to_level,
        ModMode::Offset => base + m.amount.signum() * 0.2 * w,
        ModMode::Fill => base.max(to_level),
        ModMode::Cut => base.min(to_level),
    };
    (base, after)
}

fn draw_profile(p: &egui::Painter, art: Rect, i: usize) {
    p.rect_filled(art, 2.0, Color32::from_rgb(52, 62, 74));
    const N: usize = 48;
    let y = |v: f32| art.bottom() - (0.1 + v * 0.75) * art.height();
    let step = art.width() / N as f32;
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for k in 0..=N {
        let x = k as f32 / N as f32;
        let (b, a) = profile(i, x);
        before.push(pos2(art.left() + x * art.width(), y(b)));
        after.push(pos2(art.left() + x * art.width(), y(a)));
        if k < N {
            // Ground under the new surface; what was added or taken away shows in its own colour.
            let px = art.left() + k as f32 * step;
            let (top, low) = (y(a).min(y(b)), y(a).max(y(b)));
            p.rect_filled(Rect::from_min_max(pos2(px, low), pos2(px + step + 0.5, art.bottom())), 0.0, Color32::from_rgb(112, 98, 66));
            if low - top > 0.5 {
                let c = if a > b { Color32::from_rgb(150, 190, 90) } else { Color32::from_rgb(200, 110, 80) };
                p.rect_filled(Rect::from_min_max(pos2(px, top), pos2(px + step + 0.5, low)), 0.0, if a > b { c } else { c.gamma_multiply(0.35) });
            }
        }
    }
    p.add(egui::Shape::dashed_line(&before, Stroke::new(1.0f32, Color32::from_white_alpha(120)), 3.0, 3.0));
    p.add(egui::Shape::line(after, Stroke::new(2.0f32, Color32::from_rgb(235, 215, 140))));
}

const STRIPE_MODEL: Color32 = Color32::from_rgb(70, 140, 200);
const STRIPE_PRESET: Color32 = Color32::from_rgb(230, 140, 40);
const STRIPE_GENERATOR: Color32 = Color32::from_rgb(150, 95, 205);
const STRIPE_FOREST: Color32 = Color32::from_rgb(80, 165, 85);
const STRIPE_ROAD: Color32 = Color32::from_rgb(150, 150, 150);
const STRIPE_MODIFIER: Color32 = Color32::from_rgb(205, 175, 60);

/// A small padlock for what cannot be changed.
fn lock_icon(p: &egui::Painter, at: egui::Pos2, size: f32) {
    let r = Rect::from_min_size(at, vec2(size, size));
    p.circle_filled(r.center(), size * 0.62, Color32::from_black_alpha(140));
    p.text(r.center(), egui::Align2::CENTER_CENTER, crate::icons::LOCK_SIMPLE, egui::FontId::proportional(size * 1.05), Color32::from_rgb(240, 200, 90));
}

/// The colour of folders, a quiet blue grey as in Workbench, so the models stand out.
const FOLDER: Color32 = Color32::from_rgb(124, 146, 176);

fn folder_icon(p: &egui::Painter, r: Rect, locked: bool) {
    let r = r.shrink(r.width() * 0.1);
    let c = if locked { Color32::from_rgb(98, 108, 122) } else { FOLDER };
    let tab = Rect::from_min_size(r.min + vec2(r.width() * 0.12, r.height() * 0.2), vec2(r.width() * 0.32, r.height() * 0.12));
    p.rect_filled(tab, 3.0, c.gamma_multiply(0.85));
    let body = Rect::from_min_max(r.min + vec2(r.width() * 0.1, r.height() * 0.28), r.max - vec2(r.width() * 0.1, r.height() * 0.16));
    p.rect_filled(body, 4.0, c);
    if locked {
        lock_icon(p, body.center() - vec2(9.0, 9.0), 18.0);
    }
}

/// The curved arrow at the corner of a folder that is only a shortcut, as on the desktop.
fn shortcut_badge(p: &egui::Painter, art: Rect) {
    let size = (art.width() * 0.3).clamp(14.0, 28.0);
    // At the lower left, clear of the padlock in the middle of a built-in folder.
    let b = Rect::from_min_size(pos2(art.left() + art.width() * 0.03, art.bottom() - art.height() * 0.12 - size), vec2(size, size));
    p.rect_filled(b, 3.0, Color32::from_gray(235));
    p.rect_stroke(b, 3.0, Stroke::new(1.0f32, Color32::from_gray(90)), egui::StrokeKind::Inside);
    p.text(b.center(), egui::Align2::CENTER_CENTER, crate::icons::ARROW_BEND_UP_RIGHT, egui::FontId::proportional(size * 0.8), Color32::from_rgb(30, 90, 170));
}

fn draw_tile(ui: &egui::Ui, rect: Rect, side: f32, look: &Look, selected: bool, hovered: bool, folder: bool) {
    let p = ui.painter();
    let cr = theme::round();
    let wr = cr.widget as f32;
    let rr = cr.row as f32;
    p.rect_filled(rect, wr, if selected { theme::pal().accent_soft } else if hovered { theme::pal().hover } else if folder { Color32::TRANSPARENT } else { theme::pal().tile_deep });
    if selected {
        p.rect_stroke(rect, wr, Stroke::new(1.0f32, theme::pal().accent), egui::StrokeKind::Inside);
    }
    let art = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(side, side));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if folder {
        folder_icon(p, art, look.locked);
    } else {
        match look.images.len() {
            _ if look.profile.is_some() => draw_profile(p, art, look.profile.unwrap()),
            0 => {
                p.rect_filled(art, rr, look.color);
                p.text(art.center(), egui::Align2::CENTER_CENTER, look.letter, egui::FontId::proportional(side * 0.42), Color32::from_white_alpha(210));
            }
            1 => {
                p.rect_filled(art, rr, theme::pal().tile_art);
                p.image(look.images[0], art, uv, Color32::WHITE);
            }
            n => {
                // A preset shows the models in it.
                p.rect_filled(art, rr, theme::pal().tile_art);
                let half = side * 0.5;
                for (k, img) in look.images.iter().take(4).enumerate() {
                    let cell = Rect::from_min_size(art.min + vec2((k % 2) as f32 * half, (k / 2) as f32 * half), vec2(half, half)).shrink(1.0);
                    let cell = if n == 2 { Rect::from_min_size(art.min + vec2(k as f32 * half, half * 0.5), vec2(half, half)).shrink(1.0) } else if n == 3 && k == 2 { Rect::from_min_size(art.min + vec2(half * 0.5, half), vec2(half, half)).shrink(1.0) } else { cell };
                    p.image(*img, cell, uv, Color32::WHITE);
                }
            }
        }
        // The colour strip of the kind of asset.
        p.rect_filled(Rect::from_min_size(pos2(art.left(), art.bottom() + 1.0), vec2(side, 3.0)), 0.0, look.stripe);
        if let Some(n) = look.count {
            let badge = Rect::from_min_size(pos2(art.left() + 2.0, art.bottom() - 16.0), vec2(22.0, 14.0));
            p.rect_filled(badge, 3.0, Color32::from_black_alpha(170));
            p.text(badge.center(), egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(10.0), Color32::WHITE);
        }
        if look.locked {
            lock_icon(p, art.min + vec2(3.0, 3.0), 13.0);
        }
    }
    if let Some(c) = look.surface {
        // The mask colour assigned to the model.
        let mark = Rect::from_min_size(pos2(art.right() - 14.0, art.top() + 2.0), vec2(12.0, 12.0));
        p.rect_filled(mark, 2.0, c);
        p.rect_stroke(mark, 2.0, Stroke::new(1.0f32, Color32::BLACK), egui::StrokeKind::Outside);
    }
    // The name cut to the width of the tile, so that names of narrow tiles do not run together.
    let mut job = egui::text::LayoutJob::simple_singleline(look.name.clone(), egui::FontId::proportional(11.0), theme::pal().text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 6.0);
    let galley = p.layout_job(job);
    p.galley(pos2(rect.center().x - galley.size().x * 0.5, rect.bottom() - 10.0 - galley.size().y * 0.5), galley, theme::pal().text);
}

/// Compact list-view row for an asset or folder (full untruncated name, map origin badge, path, surface dot).
fn draw_list_row(ui: &egui::Ui, rect: Rect, row_idx: usize, look: &Look, selected: bool, hovered: bool, folder: bool, model_path: Option<&str>) {
    let p = ui.painter();
    let pal = theme::pal();
    let bg = if selected {
        pal.accent_soft
    } else if hovered {
        pal.row_hover
    } else if row_idx % 2 == 1 {
        pal.row_alt
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        p.rect_filled(rect, theme::round().row as f32, bg);
    }
    if selected {
        let bar = Rect::from_min_size(pos2(rect.left(), rect.top() + 3.0), vec2(3.0, rect.height() - 6.0));
        p.rect_filled(bar, 1.5, pal.accent);
    }
    let thumb = Rect::from_min_size(pos2(rect.left() + 7.0, rect.center().y - 10.0), vec2(20.0, 20.0));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if folder {
        p.text(thumb.center(), egui::Align2::CENTER_CENTER, crate::icons::FOLDER, egui::FontId::proportional(14.5), FOLDER);
    } else if let Some(&img) = look.images.first() {
        p.rect_filled(thumb, 3.0, pal.tile_art);
        p.image(img, thumb, uv, Color32::WHITE);
        p.rect_stroke(thumb, 3.0, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
    } else {
        p.rect_filled(thumb, 3.0, look.color);
        p.text(thumb.center(), egui::Align2::CENTER_CENTER, look.letter, egui::FontId::proportional(10.5), Color32::from_white_alpha(220));
        p.rect_stroke(thumb, 3.0, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
    }

    let mut right_x = rect.right() - 8.0;
    if let Some(c) = look.surface {
        let mark = Rect::from_min_size(pos2(right_x - 10.0, rect.center().y - 5.0), vec2(10.0, 10.0));
        p.rect_filled(mark, 2.0, c);
        p.rect_stroke(mark, 2.0, Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
        right_x -= 16.0;
    }
    if let Some(n) = look.count {
        let col = if selected { pal.selected_note } else { pal.text_dim };
        let g = p.layout_no_wrap(n.to_string(), egui::FontId::monospace(10.5), col);
        right_x -= g.size().x;
        p.galley(pos2(right_x, rect.center().y - g.size().y * 0.5), g, col);
        right_x -= 8.0;
    }
    if let Some(m) = model_path {
        let (mname, mcol) = map_origin_meta(map_origin(m));
        let lbl = t(mname);
        let g = p.layout_no_wrap(lbl, egui::FontId::proportional(10.0), pal.text_dim);
        let pill_w = g.size().x + 16.0;
        let pill_rect = Rect::from_min_size(pos2(right_x - pill_w, rect.center().y - 8.0), vec2(pill_w, 16.0));
        p.rect_filled(pill_rect, 3.0, pal.section);
        p.circle_filled(pos2(pill_rect.left() + 6.0, pill_rect.center().y), 2.5, mcol);
        p.galley(pos2(pill_rect.left() + 12.0, pill_rect.center().y - g.size().y * 0.5), g, pal.text_dim);
        right_x -= pill_w + 8.0;
    }

    let name_x = thumb.right() + 8.0;
    let avail = (right_x - name_x).max(40.0);
    let name_font = if selected { crate::icons::strong(12.0) } else { egui::FontId::proportional(12.0) };
    let name_col = if selected { pal.selected_text } else { pal.text_bright };
    let mut name_job = egui::text::LayoutJob::simple_singleline(look.name.clone(), name_font, name_col);
    let max_name_w = if model_path.is_some() && avail > 260.0 { (avail * 0.52).max(160.0) } else { avail };
    name_job.wrap = egui::text::TextWrapping::truncate_at_width(max_name_w);
    let ng = p.layout_job(name_job);
    p.galley(pos2(name_x, rect.center().y - ng.size().y * 0.5), ng.clone(), name_col);

    if let Some(m) = model_path {
        let dir = m.rsplit_once('\\').map_or("", |x| x.0);
        let path_x = name_x + ng.size().x + 10.0;
        let path_w = right_x - path_x;
        if !dir.is_empty() && path_w > 60.0 {
            let mut pjob = egui::text::LayoutJob::simple_singleline(dir.to_string(), egui::FontId::monospace(10.5), pal.text_dim);
            pjob.wrap = egui::text::TextWrapping::truncate_at_width(path_w);
            let pg = p.layout_job(pjob);
            p.galley(pos2(path_x, rect.center().y - pg.size().y * 0.5), pg, pal.text_dim);
        }
    }
}

/// Models of a forest preset, the heaviest first.
pub fn forest_models(app: &App, name: &str) -> Vec<String> {
    use forest_core::user_presets::UserPreset;
    let own = app.library.all_forest_presets();
    let Some(p) = own.iter().find(|p| p.name == name).cloned().or_else(|| forest_core::species::zone_presets().iter().find(|p| p.name == name).map(UserPreset::from_builtin)) else { return Vec::new() };
    let mut w = p.weights.clone();
    w.sort_by(|a, b| b.1.total_cmp(&a.1));
    w.iter().filter_map(|(m, _)| app.assets.resolve(m).map(str::to_string)).collect()
}

/// The models a pick is shown with.
fn models_of(app: &App, pick: &Pick) -> Vec<String> {
    match pick {
        Pick::Model(m) => vec![m.clone()],
        Pick::Preset(id) => app.object_preset(*id).map(|p| p.items.iter().map(|i| dz_core::objects::ObjectStore::normalize_path(&i.0)).collect()).unwrap_or_default(),
        Pick::Forest(n) => forest_models(app, n),
        Pick::Road(f) => crate::library_ui::road_model(app, f).into_iter().collect(),
        Pick::Generator(_) | Pick::Modifier(_) | Pick::Biome(_) | Pick::Bridge(_) => Vec::new(),
        Pick::Prefab(id) => {
            let mut seen = std::collections::HashSet::new();
            app.prefab(*id).map(|p| p.items.iter().map(|i| dz_core::objects::ObjectStore::normalize_path(&i.model)).filter(|m| seen.insert(m.clone())).collect()).unwrap_or_default()
        }
    }
}

fn generator(app: &App, id: u64) -> Option<&dz_core::library::GeneratorPreset> {
    app.built_in.iter().chain(app.library.generators.iter()).find(|g| g.id == id)
}

fn is_locked(app: &App, pick: &Pick) -> bool {
    match pick {
        Pick::Generator(id) => app.built_in.iter().any(|g| g.id == *id),
        Pick::Preset(id) => app.built_in_objects.iter().any(|p| p.id == *id),
        Pick::Prefab(id) => app.built_in_prefabs.iter().any(|p| p.id == *id),
        Pick::Forest(n) => !app.library.forest_presets.iter().any(|p| p.name == *n),
        Pick::Road(_) | Pick::Modifier(_) => true,
        Pick::Biome(i) => *i < dz_core::biomes::built_in_biomes().len(),
        Pick::Bridge(k) => dz_core::road_net::kit::name_in(k).is_none(),
        Pick::Model(_) => false,
    }
}

fn name_of(app: &App, pick: &Pick) -> String {
    match pick {
        Pick::Model(m) => m.rsplit('\\').next().unwrap_or(m).trim_end_matches(".p3d").to_string(),
        Pick::Preset(id) => app.object_preset(*id).map(|p| app.object_preset_name(p)).unwrap_or_default(),
        Pick::Generator(id) => generator(app, *id).map(|g| if g.folder == BUILT_IN { t(&g.name) } else { g.name.clone() }).unwrap_or_default(),
        Pick::Forest(n) | Pick::Road(n) => n.clone(),
        Pick::Biome(i) => dz_core::biomes::get(&app.library.biomes, *i).map(crate::library_ui::biomes_ui::name_of).unwrap_or_default(),
        Pick::Modifier(i) => t(MODIFIERS[*i].name),
        Pick::Prefab(id) => app.prefab(*id).map(|p| app.prefab_name(p)).unwrap_or_default(),
        Pick::Bridge(k) => crate::kits_ui::kind_name(app, k),
    }
}

fn look_of(app: &mut App, ctx: &egui::Context, pick: &Pick, layers: &[SurfaceLayer]) -> Look {
    let name = name_of(app, pick);
    let locked = is_locked(app, pick);
    let models = models_of(app, pick);
    let mut images: Vec<egui::TextureId> = models.iter().take(4).filter_map(|m| app.thumbs.get(m).map(|t| t.id())).collect();
    let (mut letter, mut color, stripe, mut count, mut tooltip) = ("?", Color32::from_rgb(64, 64, 64), STRIPE_MODEL, None, name.clone());
    let mut surface = None;
    let mut profile = None;
    let stripe = match pick {
        Pick::Model(m) => {
            if let Some(s) = app.library.surface_of(m) {
                surface = Some(find_surface(layers, s).map_or(Color32::GRAY, |i| { let c = layers[i].color; Color32::from_rgb(c[0], c[1], c[2]) }));
                tooltip = format!("{m}\n{}", tf("Surface under it: {0}", &[&surface_label(layers, s)]));
            } else if let Some(i) = dz_core::plant_ground::floor_layer(layers, m) {
                // A tree of a forest has the floor it stands on in the vanilla maps.
                let c = layers[i].color;
                surface = Some(Color32::from_rgb(c[0], c[1], c[2]));
                tooltip = format!("{m}\n{}", tf("Surface under it: {0}", &[&tf("{0} (automatic)", &[&layers[i].name])]));
            } else {
                tooltip = m.clone();
            }
            stripe
        }
        Pick::Preset(_) => {
            (letter, color) = ("O", Color32::from_rgb(64, 78, 92));
            count = Some(models.len());
            tooltip = format!("{name}\n{}", tf("{0} models", &[&models.len().to_string()]));
            STRIPE_PRESET
        }
        Pick::Prefab(id) => {
            (letter, color) = ("P", Color32::from_rgb(86, 70, 100));
            let n = app.prefab(*id).map_or(0, |p| p.items.len());
            count = Some(n);
            tooltip = format!("{name}\n{}", tf("{0} objects", &[&n.to_string()]));
            STRIPE_PRESET
        }
        Pick::Forest(_) => {
            (letter, color) = ("F", Color32::from_rgb(44, 96, 56));
            count = Some(models.len());
            STRIPE_FOREST
        }
        Pick::Biome(i) => {
            letter = "B";
            if let Some(b) = dz_core::biomes::get(&app.library.biomes, *i) {
                // A little darker than on the map, so the letter reads on snow too.
                color = Color32::from_rgb(b.color[0], b.color[1], b.color[2]).gamma_multiply(0.7).to_opaque();
                tooltip = format!("{name}\n{}", crate::library_ui::biomes_ui::summary_of(b));
            }
            STRIPE_GENERATOR
        }
        Pick::Road(_) => {
            (letter, color) = ("R", Color32::from_rgb(70, 72, 78));
            images.truncate(1);
            STRIPE_ROAD
        }
        Pick::Bridge(k) => {
            let letter_of = match crate::kits_ui::kind_of(app, k) {
                "tunnel" => "T",
                "track" => "R",
                "underground" => "U",
                "sign" => "S",
                _ => "B",
            };
            (letter, color) = (letter_of, Color32::from_rgb(78, 74, 66));
            let root = app.settings.tools.work_drive.clone();
            images = app.kits.thumb(ctx, k, &root).into_iter().collect();
            tooltip = format!("{name}\n{}", crate::kits_ui::sort_of(app, k));
            STRIPE_ROAD
        }
        Pick::Generator(id) => {
            if let Some(kind) = generator(app, *id).map(|g| g.kind.clone()) {
                (letter, color) = crate::library_ui::kind_look(&kind);
                let preview = crate::library_ui::preview_of(app, &kind);
                images = crate::library_ui::preview_texture(app, ctx, &preview).into_iter().collect();
                tooltip = format!("{name}\n{}", t(kind.type_name()));
            }
            STRIPE_GENERATOR
        }
        Pick::Modifier(i) => {
            profile = Some(*i);
            color = Color32::from_rgb(110, 98, 62);
            tooltip = format!("{name}\n{}", t("Drop it on the map to add a terrain modifier there."));
            STRIPE_MODIFIER
        }
    };
    if locked {
        tooltip = format!("{tooltip}\n{}", t("Built in: it cannot be changed, only duplicated."));
    }
    Look { name, images, letter, color, stripe, locked, surface, count, tooltip, profile }
}

/// True when models and folders in folders named `proxy` are left out of `source`: as the
/// user chose, but never inside such a folder, which is only open when it was asked for.
fn hides_proxy(app: &App, source: &Source) -> bool {
    app.settings.library_hide_proxy && !matches!(source, Source::Drive(p) if dz_core::assets::is_proxy_folder(p))
}

/// Most models a search of the drive shows.
const MOST_FOUND: usize = 3000;

/// The models of the drive that fit a search, best first: those in the open folder `folder`,
/// then those in the template libraries of the project, then the others. Among equal fits, the
/// models already on the map come first. `model_ok` holds the scope of the search too.
fn search_drive(app: &App, folder: &str, filter: &dz_core::find::TextFilter, model_ok: &dyn Fn(&str) -> bool) -> Vec<String> {
    let prefix = if folder.is_empty() { String::new() } else { format!("{folder}\\") };
    let used = used_models(app);
    let templates: HashSet<&str> = app.browser.templates.libraries.iter().flat_map(|l| l.1.iter().map(String::as_str)).collect();
    let mut found: Vec<(bool, bool, u32, bool, &str)> = app.assets.assets.iter().filter_map(|a| {
        let rank = filter.rank(&a.path)?;
        let path = a.path.as_str();
        model_ok(path).then(|| (!path.starts_with(&prefix), !templates.contains(path), rank, !used.contains(path), path))
    }).collect();
    found.sort_unstable();
    found.into_iter().take(MOST_FOUND).map(|f| f.4.to_string()).collect()
}

/// Where a search looks, in words, when it is told where.
fn scope_text(scope: &dz_core::find::Scope) -> Option<String> {
    use dz_core::find::Place;
    let name = |p: &Place| match p {
        Place::Drive(f) => f.clone(),
        Place::Templates(None) => t("project templates"),
        Place::Templates(Some(l)) => l.clone(),
        Place::Mine(f) if f.is_empty() => t("My folders"),
        Place::Mine(f) => f.clone(),
        Place::Generator(n) => tf("generator {0}", &[n.as_str()]),
        Place::Preset(n) => tf("preset {0}", &[n.as_str()]),
        Place::Prefab(n) => tf("prefab {0}", &[n.as_str()]),
        Place::Biome(n) => tf("biome {0}", &[n.as_str()]),
    };
    let list = |ps: &[Place]| ps.iter().map(name).collect::<Vec<_>>().join(", ");
    let mut parts = Vec::new();
    if !scope.inside.is_empty() { parts.push(tf("only in {0}", &[&list(&scope.inside)])); }
    if !scope.outside.is_empty() { parts.push(tf("not in {0}", &[&list(&scope.outside)])); }
    match scope.used {
        Some(true) => parts.push(t("only models on the map")),
        Some(false) => parts.push(t("only models not on the map")),
        None => {}
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// The icon of a suggestion of the search and what it is, in words.
fn suggestion_kind(s: &dz_core::find::Suggestion) -> (&'static str, String) {
    use dz_core::find::SuggestionKind as K;
    match s.kind {
        K::Word => (crate::icons::TAG, match s.label.as_str() {
            "in:" => t("Look only in a folder, the project templates or one of your folders"),
            "generator:" => t("Only the models a generator places"),
            "preset:" => t("Only the models of an object preset"),
            "prefab:" => t("Only the models of a prefab"),
            "biome:" => t("Only the models of a biome"),
            _ => t("Only models on the map"),
        }),
        K::Drive => (crate::icons::FOLDER, t("folder of the work drive")),
        K::Templates => (crate::icons::BOOK_OPEN, t("template library")),
        K::Mine => (crate::icons::STAR, t("your folder")),
        K::Generator => (crate::icons::MAGIC_WAND, t("generator")),
        K::Preset => (crate::icons::SQUARES_FOUR, t("object preset")),
        K::Prefab => (crate::icons::PACKAGE, t("prefab")),
        K::Biome => (crate::icons::TREE_EVERGREEN, t("biome")),
    }
}

/// The models of a list that fit a search, best first, or all of them in their order when
/// nothing is looked for.
fn ranked<'a>(models: impl Iterator<Item = &'a String>, filter: &dz_core::find::TextFilter, used: &HashSet<&str>, model_ok: &dyn Fn(&str) -> bool) -> Vec<&'a String> {
    let mut seen = HashSet::new();
    let mut found: Vec<(u32, bool, usize, &String)> = models.enumerate().filter(|(_, m)| model_ok(m) && seen.insert(m.as_str())).filter_map(|(i, m)| {
        let rank = if filter.is_empty() { 0 } else { filter.rank(m)? };
        Some((rank, !filter.is_empty() && !used.contains(m.to_lowercase().as_str()), i, m))
    }).collect();
    found.sort_unstable_by_key(|f| (f.0, f.1, f.2));
    found.into_iter().map(|f| f.3).collect()
}

/// What lies in a source, folders first.
fn items_of(app: &App, source: &Source, tree: &DriveTree) -> Vec<Item> {
    let mut out = Vec::new();
    let assets = &app.assets;
    let searching = app.filter.trim().chars().count() >= 2;
    let filter = dz_core::find::TextFilter::new(&app.filter);
    let hide_proxy = hides_proxy(app, source);
    let used = used_models(app);
    let nothing = dz_core::find::TextFilter::new("");
    // The words looked for in lists, none until a search starts.
    let looked_for = if searching { &filter } else { &nothing };
    let scope = (searching && !filter.scope.is_empty()).then(|| scope_test(app, &app.filter, &filter));
    let model_ok = |path: &str| -> bool {
        if hide_proxy && dz_core::assets::in_proxy_folder(path) {
            return false;
        }
        if app.browser.maps != MAP_ALL && (app.browser.maps & map_origin(path)) == 0 {
            return false;
        }
        if app.browser.only_used && !used.contains(path) {
            return false;
        }
        if let Some(scope) = &scope {
            let path = path.to_lowercase();
            if !scope.fits(&path, used.contains(path.as_str())) {
                return false;
            }
        }
        let plant = crate::viewport::is_plant(path);
        match app.browser.kind {
            1 => plant,
            2 => !plant,
            _ => true,
        }
    };
    let named = |n: &str| !searching || filter.fits(n);
    match source {
        Source::Drive(p) => {
            if searching {
                let prefix = if p.is_empty() { String::new() } else { format!("{p}\\") };
                let only_here = app.browser.search_only_folder && !prefix.is_empty();
                out.extend(
                    search_drive(app, p, &filter, &model_ok)
                        .into_iter()
                        .filter(|m| !only_here || m.starts_with(&prefix))
                        .map(|m| Item::Asset(Pick::Model(m))),
                );
            } else {
                out.extend(tree.children.get(p).into_iter().flatten().filter(|c| !hide_proxy || !dz_core::assets::is_proxy_folder(c)).map(|c| Item::Folder(Source::Drive(c.clone()))));
                out.extend(assets.by_folder.get(p).into_iter().flatten().map(|&i| &assets.assets[i as usize]).filter(|a| model_ok(&a.path)).map(|a| Item::Asset(Pick::Model(a.path.clone()))));
            }
        }
        Source::Folder(n) => {
            let folders = &app.library.asset_folders;
            let inside: Vec<&dz_core::library::AssetFolder> = folders.iter().filter(|f| if searching { n.is_empty() || in_folder(&f.name, n) } else { f.name == *n }).collect();
            if !searching {
                out.extend(folders.iter().filter(|f| parent_folder(&f.name) == n && !f.name.is_empty()).map(|f| Item::Folder(Source::Folder(f.name.clone()))));
            }
            // Shortcuts to folders come with the folders.
            let mut places: Vec<Source> = Vec::new();
            for f in &inside {
                for l in &f.links {
                    if let Some(s) = link_source(app, l).filter(|s| named(&s.label()) && !places.contains(s)) {
                        places.push(s.clone());
                        out.push(Item::Link(l.clone(), s));
                    }
                }
            }
            let mut seen = std::collections::HashSet::new();
            let models = ranked(inside.iter().flat_map(|f| f.models.iter()), looked_for, &used, &model_ok);
            out.extend(models.into_iter().map(|m| { seen.insert(Pick::Model(m.clone())); Item::Asset(Pick::Model(m.clone())) }));
            for f in &inside {
                for id in &f.presets {
                    let name = app.object_preset(*id).map(|p| app.object_preset_name(p));
                    if name.as_deref().is_some_and(named) && seen.insert(Pick::Preset(*id)) {
                        out.push(Item::Asset(Pick::Preset(*id)));
                    }
                }
                for l in &f.links {
                    if let Some(p) = link_pick(app, l).filter(|p| named(&name_of(app, p))) {
                        if seen.insert(p.clone()) { out.push(Item::Asset(p)); }
                    }
                }
            }
        }
        Source::Group(g) => {
            let sub = |gs: &[Group]| gs.iter().map(|g| Item::Folder(Source::Group(*g))).collect::<Vec<_>>();
            match g {
                Group::BuiltIn => out.extend(sub(&[Group::BuiltInGenerators, Group::BuiltInPresets, Group::BuiltInPrefabs, Group::BuiltInModifiers])),
                Group::Library => {
                    out.extend(sub(&[Group::LibraryGenerators, Group::LibraryPresets, Group::LibraryPrefabs]));
                    out.extend(library_subfolders(app, ""));
                    out.push(Item::Folder(Source::Templates(None)));
                }
                Group::BuiltInGenerators if !searching => out.extend((0..categories(*g).len()).map(|i| Item::Folder(Source::Category(*g, i)))),
                Group::BuiltInGenerators => out.extend(app.built_in.iter().filter(|x| named(&t(&x.name))).map(|x| Item::Asset(Pick::Generator(x.id)))),
                Group::LibraryGenerators => {
                    if !searching { out.extend(library_subfolders(app, GENERATORS_ROOT)); }
                    out.extend(app.library.generators.iter().filter(|x| named(&x.name) && (searching || app.library.library_home(&x.folder, LibraryItem::Generator).is_empty())).map(|x| Item::Asset(Pick::Generator(x.id))));
                }
                Group::BuiltInPresets if !searching => out.extend((0..categories(*g).len()).filter(|&i| shown_category(app, *g, i)).map(|i| Item::Folder(Source::Category(*g, i)))),
                Group::BuiltInPresets => {
                    let own: Vec<&str> = app.library.forest_presets.iter().map(|p| p.name.as_str()).collect();
                    out.extend(dz_core::gen::forest_preset_names().into_iter().filter(|n| !own.contains(&n.as_str()) && named(n)).map(|n| Item::Asset(Pick::Forest(n))));
                    out.extend(app.road_families.iter().filter(|f| named(f)).map(|f| Item::Asset(Pick::Road(f.clone()))));
                    out.extend(app.built_in_objects.iter().filter(|p| named(&t(&p.name))).map(|p| Item::Asset(Pick::Preset(p.id))));
                    out.extend(dz_core::biomes::built_in_biomes().iter().enumerate().filter(|(_, b)| named(&t(&b.name))).map(|(i, _)| Item::Asset(Pick::Biome(i))));
                    if app.settings.experimental {
                        let kinds = ["bridge", "tunnel", "track", "underground"].into_iter().flat_map(|of| crate::kits_ui::kinds(app, of));
                        out.extend(kinds.filter(|k| named(&crate::kits_ui::kind_name(app, k))).map(|k| Item::Asset(Pick::Bridge(k))));
                    }
                    out.extend(crate::kits_ui::kinds(app, "sign").into_iter().filter(|k| named(&crate::kits_ui::kind_name(app, k))).map(|k| Item::Asset(Pick::Bridge(k))));
                }
                Group::BuiltInPrefabs => {
                    out.extend(app.built_in_prefabs.iter().filter(|p| named(&t(&p.name))).map(|p| Item::Asset(Pick::Prefab(p.id))));
                }
                Group::LibraryPrefabs => {
                    if !searching { out.extend(library_subfolders(app, PREFABS_ROOT)); }
                    out.extend(app.library.prefabs.iter().filter(|p| named(&p.name) && (searching || app.library.library_home(&p.folder, LibraryItem::Prefab).is_empty())).map(|p| Item::Asset(Pick::Prefab(p.id))));
                }
                Group::LibraryPresets => {
                    if !searching { out.extend(library_subfolders(app, PRESETS_ROOT)); }
                    out.extend(app.library.objects.iter().filter(|p| named(&p.name) && (searching || app.library.library_home(&p.folder, LibraryItem::Preset).is_empty())).map(|p| Item::Asset(Pick::Preset(p.id))));
                    out.extend(homed(app, "", &named, searching));
                }
                Group::BuiltInModifiers if !searching => out.extend((0..categories(*g).len()).map(|i| Item::Folder(Source::Category(*g, i)))),
                Group::BuiltInModifiers => out.extend((0..MODIFIERS.len()).filter(|i| named(&t(MODIFIERS[*i].name))).map(|i| Item::Asset(Pick::Modifier(i)))),
            }
        }
        Source::Templates(which) => {
            let libs = &app.browser.templates.libraries;
            match which {
                None if !searching => out.extend((0..libs.len()).map(|i| Item::Folder(Source::Templates(Some(i))))),
                _ => {
                    let models = libs.iter().enumerate().filter(|(i, _)| which.is_none_or(|w| w == *i)).flat_map(|(_, l)| l.1.iter());
                    out.extend(ranked(models, looked_for, &used, &model_ok).into_iter().map(|m| Item::Asset(Pick::Model(m.clone()))));
                }
            }
        }
        Source::Surfaced => out.extend(app.library.model_surfaces.keys().filter(|m| model_ok(m) && named(m)).map(|m| Item::Asset(Pick::Model(m.clone())))),
        Source::Category(g, c) => match g {
            Group::BuiltInGenerators => out.extend(app.built_in.iter().filter(|x| generator_category(&x.kind) == *c && named(&t(&x.name))).map(|x| Item::Asset(Pick::Generator(x.id)))),
            Group::BuiltInPresets if *c == 0 => {
                let own: Vec<&str> = app.library.forest_presets.iter().map(|p| p.name.as_str()).collect();
                out.extend(dz_core::gen::forest_preset_names().into_iter().filter(|n| !own.contains(&n.as_str()) && named(n)).map(|n| Item::Asset(Pick::Forest(n))));
            }
            Group::BuiltInPresets if *c == 1 => out.extend(app.road_families.iter().filter(|f| named(f)).map(|f| Item::Asset(Pick::Road(f.clone())))),
            Group::BuiltInPresets => {
                let cat = categories(*g).get(*c).copied().unwrap_or("");
                if dz_core::library::BUILT_IN_OBJECT_CATEGORIES.contains(&cat) {
                    out.extend(app.built_in_objects.iter().filter(|p| p.built_in_category() == Some(cat) && named(&t(&p.name))).map(|p| Item::Asset(Pick::Preset(p.id))));
                } else if cat == "Biomes" {
                    out.extend(dz_core::biomes::built_in_biomes().iter().enumerate().filter(|(_, b)| named(&t(&b.name))).map(|(i, _)| Item::Asset(Pick::Biome(i))));
                } else if *c == SIGNS || matches!(*c, BRIDGES | TUNNELS | TRACKS | UNDERGROUND) && app.settings.experimental {
                    out.extend(crate::kits_ui::kinds(app, kit_kind(*c)).into_iter().filter(|k| named(&crate::kits_ui::kind_name(app, k))).map(|k| Item::Asset(Pick::Bridge(k))));
                }
            }
            Group::BuiltInModifiers => out.extend((0..MODIFIERS.len()).filter(|i| modifier_category(*i) == *c && named(&t(MODIFIERS[*i].name))).map(|i| Item::Asset(Pick::Modifier(i)))),
            _ => {}
        },
        Source::LibFolder(n) => {
            if !searching { out.extend(library_subfolders(app, n)); }
            let here = |home: &str| if searching { in_folder(home, n) } else { home == n };
            out.extend(app.library.generators.iter().filter(|x| named(&x.name) && here(app.library.library_home(&x.folder, LibraryItem::Generator))).map(|x| Item::Asset(Pick::Generator(x.id))));
            out.extend(app.library.objects.iter().filter(|p| named(&p.name) && here(app.library.library_home(&p.folder, LibraryItem::Preset))).map(|p| Item::Asset(Pick::Preset(p.id))));
            out.extend(app.library.prefabs.iter().filter(|p| named(&p.name) && here(app.library.library_home(&p.folder, LibraryItem::Prefab))).map(|p| Item::Asset(Pick::Prefab(p.id))));
            out.extend(homed(app, n, &named, searching));
        }
    }
    out
}

/// The key a kit of the library, a forest preset, or a user biome is put into a folder of the
/// presets by (see `Library::homes`).
fn home_key(app: &App, p: &Pick) -> Option<String> {
    match p {
        Pick::Bridge(k) if dz_core::road_net::kit::name_in(k).is_some() => Some(k.clone()),
        Pick::Forest(n) => Some(format!("forest:{n}")),
        Pick::Biome(i) => i.checked_sub(dz_core::biomes::built_in_biomes().len())
            .and_then(|k| app.library.biomes.get(k))
            .map(|b| format!("biome:{}", b.name)),
        _ => None,
    }
}

/// The forest presets, user biomes, and the kits of bridges, tunnels and tracks of the library
/// that lie in the folder `folder` of its presets ("" for the presets themselves), or in it and
/// the folders inside it when `searching`.
fn homed(app: &App, folder: &str, named: &dyn Fn(&str) -> bool, searching: bool) -> Vec<Item> {
    let here = |p: &Pick| {
        let home = home_key(app, p).map_or("", |k| app.library.home(&k));
        if searching { folder.is_empty() || in_folder(home, folder) } else { home == folder }
    };
    let mut out: Vec<Pick> = app.library.forest_presets.iter().filter(|p| named(&p.name)).map(|p| Pick::Forest(p.name.clone())).collect();
    let first = dz_core::biomes::built_in_biomes().len();
    out.extend(app.library.biomes.iter().enumerate().filter(|(_, b)| named(&b.name)).map(|(i, _)| Pick::Biome(first + i)));
    if app.settings.experimental {
        let kinds = ["bridge", "tunnel", "track", "underground"].into_iter().flat_map(|of| crate::kits_ui::kinds(app, of));
        out.extend(kinds.filter(|k| dz_core::road_net::kit::name_in(k).is_some() && named(&crate::kits_ui::kind_name(app, k))).map(Pick::Bridge));
    }
    out.extend(crate::kits_ui::kinds(app, "sign").into_iter().filter(|k| dz_core::road_net::kit::name_in(k).is_some() && named(&crate::kits_ui::kind_name(app, k))).map(Pick::Bridge));
    out.into_iter().filter(here).map(Item::Asset).collect()
}

/// The folders of the library right inside `parent`.
fn library_subfolders(app: &App, parent: &str) -> Vec<Item> {
    app.library.library_folders.iter().filter(|f| parent_folder(f) == parent).map(|f| Item::Folder(Source::LibFolder(f.clone()))).collect()
}

/// The folders of the library a generator or a preset can be moved to, as (name, label).
fn library_targets(app: &App, kind: LibraryItem) -> Vec<(String, String)> {
    let group = match kind {
        LibraryItem::Generator => (GENERATORS_ROOT, "Generators"),
        LibraryItem::Preset => (PRESETS_ROOT, "Presets"),
        LibraryItem::Prefab => (PREFABS_ROOT, "Prefabs"),
    };
    let mut out = vec![(group.0.to_string(), t(group.1))];
    for f in app.library.library_folders.iter().filter(|f| dz_core::library::library_folder_takes(f, kind)) {
        let label = f.split('/').map(|p| match p { GENERATORS_ROOT => t("Generators"), PRESETS_ROOT => t("Presets"), PREFABS_ROOT => t("Prefabs"), p => p.to_string() }).collect::<Vec<_>>().join(" › ");
        out.push((f.clone(), label));
    }
    out
}

/// Takes generators and presets of the library dropped on one of its folders.
fn take_library_drop(app: &App, resp: &egui::Response, folder: &str, acts: &mut Vec<Act>) {
    let own_biome = |i: usize| i.checked_sub(dz_core::biomes::built_in_biomes().len()).and_then(|k| app.library.biomes.get(k)).map(|b| format!("biome:{}", b.name));
    let dragging = egui::DragAndDrop::payload::<LibDrag>(&resp.ctx).is_some_and(|d| match *d {
            LibDrag::ObjectPreset(_) | LibDrag::Generator(_) | LibDrag::Prefab(_) | LibDrag::ForestPreset(_) => true,
            LibDrag::SurfaceBiome(i) => own_biome(i).is_some(),
        })
        || egui::DragAndDrop::payload::<Dragged>(&resp.ctx).is_some_and(|d| d.0.iter().any(|p| matches!(p, Pick::Generator(_) | Pick::Preset(_) | Pick::Prefab(_)) || home_key(app, p).is_some()));
    theme::drop_zone(resp, dragging);
    if let Some(d) = crate::theme::take::<LibDrag>(resp) {
        match &*d {
            LibDrag::Generator(id) => acts.push(Act::LibMove(folder.to_string(), vec![*id], Vec::new())),
            LibDrag::ObjectPreset(id) => acts.push(Act::LibMove(folder.to_string(), Vec::new(), vec![*id])),
            LibDrag::Prefab(id) => acts.push(Act::LibMovePrefabs(folder.to_string(), vec![*id])),
            LibDrag::ForestPreset(n) => acts.push(Act::LibMoveHomes(folder.to_string(), vec![format!("forest:{n}")])),
            LibDrag::SurfaceBiome(i) => if let Some(k) = own_biome(*i) { acts.push(Act::LibMoveHomes(folder.to_string(), vec![k])); }
        }
    }
    if let Some(d) = crate::theme::take::<Dragged>(resp) {
        let gens = d.0.iter().filter_map(|p| if let Pick::Generator(id) = p { Some(*id) } else { None }).collect();
        let presets = d.0.iter().filter_map(|p| if let Pick::Preset(id) = p { Some(*id) } else { None }).collect();
        acts.push(Act::LibMove(folder.to_string(), gens, presets));
        let prefabs: Vec<u64> = d.0.iter().filter_map(|p| if let Pick::Prefab(id) = p { Some(*id) } else { None }).collect();
        if !prefabs.is_empty() { acts.push(Act::LibMovePrefabs(folder.to_string(), prefabs)); }
        let homes: Vec<String> = d.0.iter().filter_map(|p| home_key(app, p)).collect();
        if !homes.is_empty() { acts.push(Act::LibMoveHomes(folder.to_string(), homes)); }
    }
}

/// What the user did this frame, done after drawing.
enum Act {
    Go(Source),
    Click(Pick, egui::Modifiers),
    Open(Pick),
    SelectAll,
    Clear,
    Surface(Vec<String>, Option<String>),
    /// The forest floor of their kind for these models.
    PlantFloors(Vec<String>),
    /// Leave these models out of the satellite bake, or take them back in.
    Skip(crate::skip_lists::SkipList, Vec<String>, bool),
    /// Put these models in place of the objects selected on the map.
    Replace(Vec<String>),
    /// Models, presets and shortcuts into a folder of the user; true when they were dragged
    /// there, so that they move out of the user's folder they were dragged from.
    AddTo(String, Vec<String>, Vec<u64>, Vec<String>, bool),
    RemoveFrom(String, Vec<String>, Vec<u64>, Vec<String>),
    /// Something was taken up to be dragged: its name, and the folder of the user it came from.
    DragStart(String, Option<String>),
    NewFolder(String),
    Rename(String),
    DeleteFolder(String),
    MakePreset(Vec<String>),
    /// A new group of cfgeventgroups.xml laid out as this prefab.
    EventGroup(u64),
    /// The objects of the prefab added to a group of cfgeventgroups.xml.
    AddToEventGroup(String, u64),
    Duplicate(Pick),
    Delete(Pick),
    IntoPreset(u64, Vec<String>),
    /// A new generator of the library, of the kind of a built-in one.
    NewGenerator(u64),
    NewPreset,
    LoadTemplates,
    /// A new template library; the models are put into it.
    NewTemplateLibrary(Vec<String>),
    AddTemplates(usize, Vec<String>),
    RemoveTemplates(usize, Vec<String>),
    /// A folder of the library inside this one ("" for its top, or one of its groups).
    LibNewFolder(String),
    /// Save these generators, presets and prefabs (ids) and biomes (names) of the library to a
    /// file, named after the place.
    LibExport(Vec<u64>, Vec<u64>, Vec<u64>, Vec<String>, String),
    /// Add the things of a library file, into this place of the library ("" keeps their folders).
    LibImport(String),
    RoadCatalog,
    Rescan,
    LibDeleteFolder(String),
    /// Generators and presets into a folder of the library.
    LibMove(String, Vec<u64>, Vec<u64>),
    LibMovePrefabs(String, Vec<u64>),
    /// Kits and forest presets of the library (by their keys, see `Library::homes`) into a
    /// folder of its presets.
    LibMoveHomes(String, Vec<String>),
    /// A prefab of the selected objects.
    NewPrefab,
    /// Open the 3D loot point editor (`mapgroupproto.xml`) for this model.
    LootPoints(String),
    /// Open the kit window for a new kit of bridges, tunnels or tracks, with this model of the
    /// work drive as its main part.
    MakeKit(&'static str, Option<String>),
    /// Ask for kit files and add them to the library.
    ImportKits,
    /// Save the kit file of the library as a file to give to others.
    ExportKit(String),
}

/// The name of the layer a surface chosen for models stands for in the project, else the file
/// name of its texture, marked as not in the project.
fn surface_label(layers: &[SurfaceLayer], s: &str) -> String {
    match find_surface(layers, s) {
        Some(i) => layers[i].name.clone(),
        None => tf("{0} (not in this project)", &[&dz_core::world::surface_file(s)]),
    }
}

/// What is chosen in the menu of the surface under models.
enum SurfacePick {
    /// A layer, by its key, or none.
    Layer(Option<String>),
    /// The forest floor of the kind of each plant.
    ByKind,
}

/// Menu that assigns the surface painted under models; `plants` offers the floor of their kind.
fn surface_menu(ui: &mut egui::Ui, layers: &[SurfaceLayer], current: Option<&str>, plants: bool) -> Option<SurfacePick> {
    let mut chosen = None;
    ui.set_max_width(260.0);
    ui.weak(t("The mask colour painted under the model, by trees as their forest ground and by the tool that paints under objects."));
    if ui.selectable_label(false, t("(none)")).clicked() {
        chosen = Some(SurfacePick::Layer(None));
        ui.close_menu();
    }
    if plants && !layers.is_empty() && ui.selectable_label(false, t("By kind of plant")).on_hover_text(t("Every tree, bush, stump and fallen trunk gets a forest floor in the asset browser: one for all conifers and one for all other plants, of those the mask uses most, so a tile holds few of them. A floor the project does not have is offered to add. Grass and small plants are left out.")).clicked() {
        chosen = Some(SurfacePick::ByKind);
        ui.close_menu();
    }
    let at = current.and_then(|c| find_surface(layers, c));
    for (i, l) in layers.iter().enumerate() {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
            let c = l.color;
            ui.painter().rect_filled(r, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
            // Kept by its texture, which the game knows the surface by, so it fits any project.
            if ui.selectable_label(at == Some(i), &l.name).on_hover_text(&l.texture).clicked() {
                chosen = Some(SurfacePick::Layer(Some(l.key())));
                ui.close_menu();
            }
        });
    }
    if layers.is_empty() {
        ui.weak(t("Open a project with surface layers to choose from them."));
    }
    chosen
}

/// The names of the user's folders, without the top of them.
fn folder_names(app: &App) -> Vec<String> {
    app.library.asset_folders.iter().filter(|f| !f.name.is_empty()).map(|f| f.name.clone()).collect()
}

/// Menu of the user's folders to put things into: their top, each of them, or a new one.
fn folder_menu(ui: &mut egui::Ui, folders: &[String], models: &[String], presets: &[u64], links: &[String], acts: &mut Vec<Act>) {
    ui.set_max_width(260.0);
    let add = |f: String| Act::AddTo(f, models.to_vec(), presets.to_vec(), links.to_vec(), false);
    if ui.button(icon_text(crate::icons::STAR, &t("My folders"))).clicked() {
        acts.push(add(String::new()));
        ui.close_menu();
    }
    for f in folders {
        if ui.button(f.replace('/', " › ")).clicked() {
            acts.push(add(f.clone()));
            ui.close_menu();
        }
    }
    ui.separator();
    if ui.button(format!("+ {}", t("New folder"))).clicked() {
        acts.push(add(t("New folder")));
        ui.close_menu();
    }
}

/// The entry of a menu that keeps a place of the browser in the user's folders, as a shortcut.
fn favourite_menu(ui: &mut egui::Ui, app: &App, s: &Source, acts: &mut Vec<Act>) {
    let Some(link) = source_link(s) else { return };
    ui.menu_button(icon_text(crate::icons::STAR, &t("Add to My folders")), |ui| folder_menu(ui, &folder_names(app), &[], &[], &[link], acts))
        .response.on_hover_text(t("Keeps a shortcut to this folder in My folders."));
}

/// Menu of the project's template libraries to add models to.
fn template_menu(ui: &mut egui::Ui, libraries: &[String], models: &[String], acts: &mut Vec<Act>) {
    ui.set_max_width(260.0);
    for (i, name) in libraries.iter().enumerate() {
        if ui.button(name).clicked() {
            acts.push(Act::AddTemplates(i, models.to_vec()));
            ui.close_menu();
        }
    }
    if !libraries.is_empty() {
        ui.separator();
    }
    if ui.button(format!("+ {}", t("New template library..."))).clicked() {
        acts.push(Act::NewTemplateLibrary(models.to_vec()));
        ui.close_menu();
    }
}

/// Takes models dropped on a template library.
fn take_template_drop(resp: &egui::Response, library: usize, acts: &mut Vec<Act>) {
    theme::drop_zone(resp, theme::dragging_models(&resp.ctx));
    let mut models: Vec<String> = crate::theme::take::<String>(&resp).map(|m| vec![(*m).clone()]).unwrap_or_default();
    if let Some(d) = crate::theme::take::<Dragged>(&resp) {
        models.extend(d.0.iter().filter_map(|p| if let Pick::Model(m) = p { Some(m.clone()) } else { None }));
    }
    if !models.is_empty() {
        acts.push(Act::AddTemplates(library, models));
    }
}

/// Takes what was dropped on a folder of the user: models, presets, anything else of the
/// browser as a shortcut, and folders as shortcuts. What was dragged out of another of the
/// user's folders moves; with Ctrl held it stays there too.
fn take_drop(app: &App, resp: &egui::Response, folder: &str, acts: &mut Vec<Act>) {
    let picks = dragged_picks(&resp.ctx);
    let place = egui::DragAndDrop::payload::<FolderDrag>(&resp.ctx).map(|d| d.0.clone());
    theme::drop_zone(resp, !picks.is_empty() || place.is_some());
    // Each type is asked for in turn: only the one dragged is taken.
    let took = [theme::take::<String>(resp).is_some(), theme::take::<LibDrag>(resp).is_some(), theme::take::<Dragged>(resp).is_some(), theme::take::<FolderDrag>(resp).is_some()];
    if !took.contains(&true) {
        return;
    }
    let (models, presets, mut links) = split_picks(app, &picks);
    links.extend(place);
    let copy = resp.ctx.input(|i| i.modifiers.command);
    acts.push(Act::AddTo(folder.to_string(), models, presets, links, !copy));
}

fn source_row(ui: &mut egui::Ui, current: &Source, s: Source, text: String, acts: &mut Vec<Act>) -> egui::Response {
    let icon = match &s {
        Source::Folder(n) if n.is_empty() => Some(crate::icons::STAR),
        Source::Templates(None) => Some(crate::icons::BOOKS),
        Source::Templates(Some(_)) => Some(crate::icons::BOOK_OPEN),
        Source::Drive(p) if p.is_empty() => Some(crate::icons::HARD_DRIVES),
        Source::Surfaced => Some(crate::icons::PALETTE),
        Source::Drive(_) | Source::Folder(_) | Source::LibFolder(_) | Source::Category(..) => Some(if *current == s { crate::icons::FOLDER_OPEN } else { crate::icons::FOLDER }),
        Source::Group(Group::Library) => Some(crate::icons::BOOKS),
        Source::Group(Group::LibraryGenerators) => Some(crate::icons::MAGIC_WAND),
        Source::Group(Group::LibraryPresets) => Some(crate::icons::SQUARES_FOUR),
        Source::Group(Group::LibraryPrefabs) => Some(crate::icons::PACKAGE),
        _ => None,
    };
    if let Some(icon) = icon {
        ui.label(egui::RichText::new(icon).color(FOLDER));
    }
    let width = ui.fonts(|f| f.layout_no_wrap(text.clone(), egui::TextStyle::Button.resolve(ui.style()), Color32::WHITE).size().x);
    let cut = width + ui.spacing().button_padding.x * 2.0 > ui.available_width();
    let r = ui.selectable_label(*current == s, text.clone());
    if *current == s {
        let bar = Rect::from_min_size(pos2(r.rect.left() - 2.0, r.rect.top() + 2.0), vec2(2.5, (r.rect.height() - 4.0).max(4.0)));
        ui.painter().rect_filled(bar, 1.0, theme::pal().accent);
    }
    let r = if cut { r.on_hover_text(text) } else { r };
    if r.clicked() {
        acts.push(Act::Go(s.clone()));
    }
    // A place of the browser can be dragged into the user's folders, to keep a shortcut to it.
    if let Some(link) = source_link(&s) {
        let r = r.interact(egui::Sense::drag());
        r.dnd_set_drag_payload(FolderDrag(link));
        if r.drag_started() { acts.push(Act::DragStart(s.label(), None)); }
        return r;
    }
    r
}

/// A row of a shortcut kept in a folder of the user, leading to the place it stands for.
fn link_row(ui: &mut egui::Ui, current: &Source, folder: &str, link: &str, s: &Source, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        ui.add_space(18.0);
        ui.label(egui::RichText::new(crate::icons::ARROW_BEND_UP_RIGHT).color(FOLDER));
        let r = ui.selectable_label(current == s, s.label()).on_hover_text(path_label(s)).interact(egui::Sense::drag());
        if r.clicked() { acts.push(Act::Go(s.clone())); }
        r.dnd_set_drag_payload(FolderDrag(link.to_string()));
        if r.drag_started() { acts.push(Act::DragStart(s.label(), Some(folder.to_string()))); }
        r.context_menu(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if ui.button(t("Open")).clicked() { acts.push(Act::Go(s.clone())); ui.close_menu(); }
            if ui.button(t("Remove from this folder")).on_hover_text(t("Only the shortcut goes; the folder it leads to stays.")).clicked() { acts.push(Act::RemoveFrom(folder.to_string(), Vec::new(), Vec::new(), vec![link.to_string()])); ui.close_menu(); }
        });
    });
}

/// A row of the sources, with a padlock before what is built in.
fn locked_row(ui: &mut egui::Ui, current: &Source, s: Source, text: String, acts: &mut Vec<Act>) -> egui::Response {
    if s.locked() {
        // A quiet padlock in the tree; the yellow one marks locked tiles.
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), egui::Sense::hover());
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, crate::icons::LOCK_SIMPLE, egui::FontId::proportional(11.0), theme::pal().text_dim);
    }
    source_row(ui, current, s, text, acts)
}

/// True if `path` or any descendant folder in `tree` matches the lowercase `needle`.
fn drive_matches(tree: &DriveTree, path: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let leaf = path.rsplit('\\').next().unwrap_or(path);
    if leaf.to_ascii_lowercase().contains(needle) {
        return true;
    }
    tree.children.get(path).into_iter().flatten().any(|c| drive_matches(tree, c, needle))
}

fn drive_node(ui: &mut egui::Ui, app: &App, tree: &DriveTree, path: &str, needle: &str, acts: &mut Vec<Act>) {
    let label = |p: &str| {
        let n = app.assets.by_folder.get(p).map_or(0, |v| v.len());
        let leaf = p.rsplit('\\').next().unwrap_or(p);
        if n > 0 { format!("{leaf}  ({n})") } else { leaf.to_string() }
    };
    let hide_proxy = app.settings.library_hide_proxy;
    for child in tree.children.get(path).into_iter().flatten().filter(|c| (!hide_proxy || !dz_core::assets::is_proxy_folder(c)) && drive_matches(tree, c, needle)) {
        let s = Source::Drive(child.clone());
        if tree.children.contains_key(child) {
            let id = ui.make_persistent_id(("drive", child));
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            if !needle.is_empty() {
                state.set_open(true);
            }
            state
                .show_header(ui, |ui| { source_row(ui, &app.browser.source, s.clone(), label(child), acts).context_menu(|ui| favourite_menu(ui, app, &s, acts)); })
                .body(|ui| drive_node(ui, app, tree, child, needle, acts));
        } else {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                source_row(ui, &app.browser.source, s.clone(), label(child), acts).context_menu(|ui| favourite_menu(ui, app, &s, acts));
            });
        }
    }
}

fn user_folder_row(ui: &mut egui::Ui, app: &App, name: &str, acts: &mut Vec<Act>) -> Option<String> {
    let mut renamed = None;
    if let Some((old, text)) = &app.browser.rename {
        if old == name {
            let mut text = text.clone();
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(140.0));
            r.request_focus();
            if r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                acts.push(Act::Rename(text.clone()));
            }
            renamed = Some(text);
            return renamed;
        }
    }
    let leaf = name.rsplit('/').next().unwrap_or(name);
    let n = app.library.folder(name).map_or(0, |f| f.models.len() + f.presets.len() + f.links.len());
    let r = source_row(ui, &app.browser.source, Source::Folder(name.to_string()), if n > 0 { format!("{leaf}  ({n})") } else { leaf.to_string() }, acts);
    take_drop(app, &r, name, acts);
    r.context_menu(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        if ui.button(t("New folder inside")).clicked() { acts.push(Act::NewFolder(name.to_string())); ui.close_menu(); }
        if ui.button(t("Rename")).clicked() { acts.push(Act::Rename(String::from("\0") + name)); ui.close_menu(); }
        if ui.button(t("Delete folder")).on_hover_text(t("The models and presets in it stay where they are.")).clicked() { acts.push(Act::DeleteFolder(name.to_string())); ui.close_menu(); }
    });
    renamed
}

/// The user's folders inside `parent`, nested, then the shortcuts to folders kept in it.
fn user_folders(ui: &mut egui::Ui, app: &App, parent: &str, acts: &mut Vec<Act>, renamed: &mut Option<String>) {
    let names: Vec<String> = app.library.asset_folders.iter().filter(|f| !f.name.is_empty() && parent_folder(&f.name) == parent).map(|f| f.name.clone()).collect();
    for name in names {
        let has_children = app.library.asset_folders.iter().any(|f| parent_folder(&f.name) == name) || !folder_links(app, &name).is_empty();
        if has_children {
            let id = ui.make_persistent_id(("userfolder", &name));
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true)
                .show_header(ui, |ui| { if let Some(r) = user_folder_row(ui, app, &name, acts) { *renamed = Some(r); } })
                .body(|ui| user_folders(ui, app, &name, acts, renamed));
        } else {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                if let Some(r) = user_folder_row(ui, app, &name, acts) { *renamed = Some(r); }
            });
        }
    }
    for (link, s) in folder_links(app, parent) {
        link_row(ui, &app.browser.source, parent, &link, &s, acts);
    }
}

/// The built-in generators, presets and modifiers, each sorted into its categories.
/// Shows one subtle padlock on the top Built-in header instead of repeating it on every child.
fn built_in_section(ui: &mut egui::Ui, app: &App, needle: &str, acts: &mut Vec<Act>) {
    let id = ui.make_persistent_id(("group", Group::BuiltIn as u8));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    if !needle.is_empty() { state.set_open(true); }
    state
        .show_header(ui, |ui| { locked_row(ui, &app.browser.source, Source::Group(Group::BuiltIn), Source::Group(Group::BuiltIn).label(), acts).context_menu(|ui| favourite_menu(ui, app, &Source::Group(Group::BuiltIn), acts)); })
        .body(|ui| {
            for g in [Group::BuiltInGenerators, Group::BuiltInPresets, Group::BuiltInPrefabs, Group::BuiltInModifiers] {
                let g_label = Source::Group(g).label();
                let cat_matches = |i: usize| needle.is_empty() || Source::Category(g, i).label().to_ascii_lowercase().contains(needle);
                let g_matches = needle.is_empty() || g_label.to_ascii_lowercase().contains(needle) || (0..categories(g).len()).any(&cat_matches);
                if !g_matches { continue; }
                if categories(g).is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        source_row(ui, &app.browser.source, Source::Group(g), g_label, acts).context_menu(|ui| favourite_menu(ui, app, &Source::Group(g), acts));
                    });
                    continue;
                }
                let id = ui.make_persistent_id(("builtin", g as u8));
                let mut gstate = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
                if !needle.is_empty() { gstate.set_open(true); }
                gstate
                    .show_header(ui, |ui| {
                        let r = source_row(ui, &app.browser.source, Source::Group(g), g_label, acts);
                        row_menu(&r, app, &Source::Group(g), g == Group::BuiltInPresets, acts);
                    })
                    .body(|ui| {
                        for i in 0..categories(g).len() {
                            if !shown_category(app, g, i) || !cat_matches(i) { continue; }
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                let s = Source::Category(g, i);
                                let r = source_row(ui, &app.browser.source, s.clone(), s.label(), acts);
                                row_menu(&r, app, &s, g == Group::BuiltInPresets && i == 1, acts);
                            });
                        }
                    });
            }
        });
}

/// The menu of a built-in row: a shortcut to it in the user's folders, and the road catalog
/// on the rows of the road types, which come from it.
fn row_menu(r: &egui::Response, app: &App, s: &Source, roads: bool, acts: &mut Vec<Act>) {
    r.context_menu(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        if roads && ui.button(t("Road catalog...")).clicked() { acts.push(Act::RoadCatalog); ui.close_menu(); }
        favourite_menu(ui, app, s, acts);
    });
}

/// An icon before a text, for menu entries.
fn icon_text(icon: &str, text: &str) -> String {
    format!("{icon} {text}")
}

/// A row of a folder of the library, or the box its new name is typed in.
fn library_folder_row(ui: &mut egui::Ui, app: &App, name: &str, acts: &mut Vec<Act>) -> Option<String> {
    if let Some((old, text)) = &app.browser.rename {
        if old.strip_prefix(LIB_RENAME) == Some(name) {
            let mut text = text.clone();
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(140.0));
            r.request_focus();
            if r.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                acts.push(Act::Rename(text.clone()));
            }
            return Some(text);
        }
    }
    let leaf = name.rsplit('/').next().unwrap_or(name);
    let r = source_row(ui, &app.browser.source, Source::LibFolder(name.to_string()), leaf.to_string(), acts);
    take_library_drop(app, &r, name, acts);
    r.context_menu(|ui| library_folder_menu(ui, app, name, acts));
    None
}

/// What can be made in a place of the library: a folder, and the generators or presets that
/// place takes.
fn library_new_menu(ui: &mut egui::Ui, app: &App, place: &str, acts: &mut Vec<Act>) {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    if ui.button(t("New folder")).clicked() { acts.push(Act::LibNewFolder(place.to_string())); ui.close_menu(); }
    library_share_menu(ui, app, place, acts);
    if place.is_empty() {
        return;
    }
    if dz_core::library::library_folder_takes(place, LibraryItem::Generator) {
        ui.menu_button(t("New generator"), |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for b in app.built_in.iter() {
                // Made in the place the menu belongs to.
                if ui.button(t(b.kind.type_name())).clicked() { acts.push(Act::Go(library_source(place))); acts.push(Act::NewGenerator(b.id)); ui.close_menu(); }
            }
        });
    }
    if dz_core::library::library_folder_takes(place, LibraryItem::Prefab) {
        if ui.add_enabled(!app.selection.is_empty(), egui::Button::new(t("New prefab from the selection"))).on_hover_text(t("Saves the selected objects as a prefab, to be placed again anywhere as one.")).clicked() { acts.push(Act::Go(library_source(place))); acts.push(Act::NewPrefab); ui.close_menu(); }
    }
    if dz_core::library::library_folder_takes(place, LibraryItem::Preset) {
        if ui.button(t("New object preset")).on_hover_text(t("With the models selected in the browser.")).clicked() { acts.push(Act::Go(library_source(place))); acts.push(Act::NewPreset); ui.close_menu(); }
        if app.settings.experimental && place == PRESETS_ROOT {
            make_kit_menu(ui, None, acts);
        }
    }
}

/// Import and export of a place of the library: a file with its generators, presets and prefabs.
fn library_share_menu(ui: &mut egui::Ui, app: &App, place: &str, acts: &mut Vec<Act>) {
    let (g, p, f) = app.library.ids_in_library_folder(place);
    let b: Vec<String> = app.library.biomes.iter().filter(|b| {
        let home = app.library.home(&format!("biome:{}", b.name));
        place.is_empty() || (place == PRESETS_ROOT && home.is_empty()) || (!place.is_empty() && in_folder(home, place))
    }).map(|b| b.name.clone()).collect();
    let nothing = g.is_empty() && p.is_empty() && f.is_empty() && b.is_empty();
    if ui.button(t("Import from a file...")).on_hover_text(t("Adds the generators, presets and prefabs of a library file (.dzwelib) here.")).clicked() { acts.push(Act::LibImport(place.to_string())); ui.close_menu(); }
    let name = if place.is_empty() { t("Library") } else { place.rsplit('/').next().unwrap_or(place).trim_start_matches('#').to_string() };
    if ui.add_enabled(!nothing, egui::Button::new(t("Export all of it to a file..."))).on_hover_text(t("Saves everything in here as a library file (.dzwelib) to give to others.")).clicked() { acts.push(Act::LibExport(g, p, f, b, name)); ui.close_menu(); }
}

/// What can be done to a folder of the library.
fn library_folder_menu(ui: &mut egui::Ui, app: &App, name: &str, acts: &mut Vec<Act>) {
    library_new_menu(ui, app, name, acts);
    ui.separator();
    if ui.button(t("Rename")).clicked() { acts.push(Act::Rename(format!("\0{LIB_RENAME}{name}"))); ui.close_menu(); }
    if ui.button(t("Delete folder")).on_hover_text(t("Its generators and presets go back to their group.")).clicked() { acts.push(Act::LibDeleteFolder(name.to_string())); ui.close_menu(); }
    favourite_menu(ui, app, &Source::LibFolder(name.to_string()), acts);
}

/// The folders of the library inside `parent`, nested.
fn library_folders(ui: &mut egui::Ui, app: &App, parent: &str, acts: &mut Vec<Act>, renamed: &mut Option<String>) {
    let names: Vec<String> = app.library.library_folders.iter().filter(|f| parent_folder(f) == parent).cloned().collect();
    for name in names {
        if app.library.library_folders.iter().any(|f| parent_folder(f) == name) {
            let id = ui.make_persistent_id(("libfolder", &name));
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true)
                .show_header(ui, |ui| { if let Some(r) = library_folder_row(ui, app, &name, acts) { *renamed = Some(r); } })
                .body(|ui| library_folders(ui, app, &name, acts, renamed));
        } else {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                if let Some(r) = library_folder_row(ui, app, &name, acts) { *renamed = Some(r); }
            });
        }
    }
}

/// The library: its generators and presets with the folders made in them, the folders at its
/// top and the template libraries of the project. The two groups take folders but stay as
/// they are.
fn library_section(ui: &mut egui::Ui, app: &App, acts: &mut Vec<Act>, renamed: &mut Option<String>, extra: impl FnOnce(&mut egui::Ui, &mut Vec<Act>)) {
    let id = ui.make_persistent_id(("group", Group::Library as u8));
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true)
        .show_header(ui, |ui| {
            let r = source_row(ui, &app.browser.source, Source::Group(Group::Library), Source::Group(Group::Library).label(), acts);
            r.context_menu(|ui| { if ui.button(t("New folder")).clicked() { acts.push(Act::LibNewFolder(String::new())); ui.close_menu(); } library_share_menu(ui, app, "", acts); favourite_menu(ui, app, &Source::Group(Group::Library), acts); });
        })
        .body(|ui| {
            for (g, root) in [(Group::LibraryGenerators, GENERATORS_ROOT), (Group::LibraryPresets, PRESETS_ROOT), (Group::LibraryPrefabs, PREFABS_ROOT)] {
                let row = |ui: &mut egui::Ui, acts: &mut Vec<Act>| {
                    let r = source_row(ui, &app.browser.source, Source::Group(g), Source::Group(g).label(), acts);
                    take_library_drop(app, &r, root, acts);
                    r.context_menu(|ui| { library_new_menu(ui, app, root, acts); favourite_menu(ui, app, &Source::Group(g), acts); });
                };
                if app.library.library_folders.iter().any(|f| parent_folder(f) == root) {
                    let id = ui.make_persistent_id(("libgroup", root));
                    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true)
                        .show_header(ui, |ui| row(ui, acts))
                        .body(|ui| library_folders(ui, app, root, acts, renamed));
                } else {
                    ui.horizontal(|ui| { ui.add_space(18.0); row(ui, acts); });
                }
            }
            library_folders(ui, app, "", acts, renamed);
            extra(ui, acts);
        });
}

fn map_filter_label(maps: u8) -> String {
    if maps == MAP_ALL {
        return t("Maps");
    }
    let active: Vec<u8> = ALL_MAP_BITS.iter().copied().filter(|b| (maps & *b) != 0).collect();
    match active.len() {
        0 => t("Maps: none"),
        1 => t(map_origin_meta(active[0]).0),
        n => format!("{} +{}", t(map_origin_meta(active[0]).0), n - 1),
    }
}

fn map_filter_menu_ui(ui: &mut egui::Ui, maps: &mut u8) {
    let pal = theme::pal();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(t("Model origin")).size(11.0).color(pal.text_dim).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(egui::Button::new(egui::RichText::new(t("All")).size(11.0).color(pal.accent)).frame(false)).clicked() {
                *maps = MAP_ALL;
            }
        });
    });
    ui.separator();
    for bit in ALL_MAP_BITS {
        let (name, col) = map_origin_meta(bit);
        let mut on = (*maps & bit) != 0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            if ui.checkbox(&mut on, "").changed() {
                if on { *maps |= bit; } else { *maps &= !bit; }
            }
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.5, col);
            ui.label(egui::RichText::new(t(name)).size(12.0).color(if on { pal.text_bright } else { pal.text_dim }));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(egui::RichText::new(t("only")).size(10.5).color(pal.text_dim)).frame(false)).clicked() {
                    *maps = bit;
                }
            });
        });
    }
}

fn kind_plate_ui(ui: &mut egui::Ui, kind: &mut u8, fill_width: bool) {
    let pal = theme::pal();
    egui::Frame::new()
        .fill(pal.plate)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(theme::round().widget)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            ui.spacing_mut().button_padding = vec2(6.0, 0.0);
            let draw_btn = |ui: &mut egui::Ui, k: u8, label: &str, w: f32, kind: &mut u8| {
                let on = *kind == k;
                let btn = egui::Button::new(egui::RichText::new(t(label)).size(11.0).color(if on { pal.toggle_on_text } else { pal.text_dim }))
                    .fill(if on { pal.toggle_on } else { Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .min_size(vec2(w, 20.0));
                if ui.add(btn).clicked() { *kind = k; }
            };
            if fill_width {
                ui.columns(3, |cols| {
                    for (k, label) in [(0u8, "All"), (1, "Plants"), (2, "Objects")] {
                        cols[k as usize].spacing_mut().interact_size.y = 20.0;
                        let w = cols[k as usize].available_width();
                        draw_btn(&mut cols[k as usize], k, label, w, kind);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let order: [(u8, &str); 3] = if ui.layout().main_dir().is_horizontal() && ui.layout().main_dir() == egui::Direction::RightToLeft {
                        [(2, "Objects"), (1, "Plants"), (0, "All")]
                    } else {
                        [(0, "All"), (1, "Plants"), (2, "Objects")]
                    };
                    for (k, label) in order {
                        draw_btn(ui, k, label, 0.0, kind);
                    }
                });
            }
        });
}

fn nav_and_breadcrumbs_ui(app: &mut App, ui: &mut egui::Ui, source: &Source, acts: &mut Vec<Act>) {
    let pal = theme::pal();
    ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
    ui.spacing_mut().item_spacing.x = 4.0;
    egui::Frame::new()
        .fill(pal.plate)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(theme::round().widget)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            ui.spacing_mut().button_padding = vec2(2.0, 0.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                if ui.add_enabled(!app.browser.back.is_empty(), egui::Button::new(crate::icons::CARET_LEFT).frame(false).min_size(vec2(20.0, 20.0))).on_hover_text(t("Back")).clicked() {
                    if let Some(s) = app.browser.back.pop() { app.browser.forward.push(std::mem::replace(&mut app.browser.source, s)); }
                }
                if ui.add_enabled(!app.browser.forward.is_empty(), egui::Button::new(crate::icons::CARET_RIGHT).frame(false).min_size(vec2(20.0, 20.0))).on_hover_text(t("Forward")).clicked() {
                    if let Some(s) = app.browser.forward.pop() { app.browser.back.push(std::mem::replace(&mut app.browser.source, s)); }
                }
                if ui.add_enabled(source.parent().is_some(), egui::Button::new(crate::icons::ARROW_UP).frame(false).min_size(vec2(20.0, 20.0))).on_hover_text(t("Up")).clicked() {
                    if let Some(p) = source.parent() { acts.push(Act::Go(p)); }
                }
            });
        });
    if let Some(link) = source_link(source) {
        let kept = app.library.asset_folders.iter().any(|f| f.links.contains(&link));
        let star = egui::RichText::new(crate::icons::STAR).color(if kept { pal.gold } else { pal.text_dim });
        let folders = folder_names(app);
        ui.menu_button(star, |ui| folder_menu(ui, &folders, &[], &[], &[link], acts))
            .response.on_hover_text(if kept { t("In My folders. Click to add it to another of them.") } else { t("Add this folder to My folders") });
    }
    let crumbs = source.crumbs();
    let n = crumbs.len();
    for (k, (label, s)) in crumbs.into_iter().enumerate() {
        if s.locked() && k == 0 {
            ui.label(egui::RichText::new(crate::icons::LOCK_SIMPLE).size(11.0).color(pal.text_dim));
        }
        let is_last = k + 1 == n;
        let text = if is_last {
            egui::RichText::new(label).strong().color(pal.text_bright)
        } else {
            egui::RichText::new(label).color(pal.text_dim)
        };
        let r = ui.add(egui::Button::new(text).frame(false));
        if r.clicked() { acts.push(Act::Go(s.clone())); }
        if let Source::Folder(f) = &s { take_drop(app, &r, f, acts); }
        if !is_last { ui.weak("›"); }
    }
}

fn search_box_ui(app: &mut App, ui: &mut egui::Ui, source: &Source, tree: &DriveTree, width: f32) {
    const H: f32 = 24.0;
    let search_id = egui::Id::new("asset_search");
    let focused = ui.memory(|m| m.has_focus(search_id));
    let over_list = app.browser.suggest_rect.is_some_and(|r| ui.rect_contains_pointer(r));
    let suggestions = if (focused || over_list) && app.browser.suggest_hidden.as_deref() != Some(app.filter.as_str()) {
        let folders = tree.children.iter().flat_map(|(k, v)| std::iter::once(k).chain(v)).map(String::as_str);
        dz_core::find::suggest(&app.filter, &search_places(app), folders)
    } else {
        Vec::new()
    };
    let mut taken: Option<String> = None;
    if !suggestions.is_empty() {
        let at = app.browser.suggest_at.min(suggestions.len() - 1);
        if focused {
            let none = egui::Modifiers::NONE;
            let (down, up, take, hide) = ui.input_mut(|i| (i.consume_key(none, egui::Key::ArrowDown), i.consume_key(none, egui::Key::ArrowUp), i.consume_key(none, egui::Key::Tab) || i.consume_key(none, egui::Key::Enter), i.consume_key(none, egui::Key::Escape)));
            app.browser.suggest_at = if down { (at + 1) % suggestions.len() } else if up { (at + suggestions.len() - 1) % suggestions.len() } else { at };
            if take { taken = Some(suggestions[at].text.clone()); }
            if hide { app.browser.suggest_hidden = Some(app.filter.clone()); }
        }
    } else {
        app.browser.suggest_at = 0;
    }
    let has_text = !app.filter.is_empty();
    let field_w = if has_text { (width - 22.0).max(60.0) } else { width };
    let search = ui.add_sized(
        [field_w, H],
        egui::TextEdit::singleline(&mut app.filter)
            .id(search_id)
            .hint_text(format!("{} {}", crate::icons::MAGNIFYING_GLASS, tf("Search in {0}...", &[&source.label()])))
            .vertical_align(egui::Align::Center),
    )
        .on_hover_text(t("Words in any order. A word after a minus leaves out, a comma stands between alternatives: pine big, oak -dead. Everyday words in any language also find the names of the game: tree, sosna, Kiefer. Where to look: in:plants only folders whose name starts with plants, in:templates the template libraries of the project, in:my:Trees one of your folders, -in: anywhere but there, generator:Forest only the models a generator places, and the same with preset:, prefab: and biome:, used: only models on the map, -used: only those not on it. On the drive, the open folder comes first, then the project templates, then the other folders."));
    if has_text && ui.add(egui::Button::new(crate::icons::X).frame(false).min_size(vec2(18.0, H))).on_hover_text(t("Clear")).clicked() {
        app.filter.clear();
        app.browser.suggest_at = 0;
    }
    if search.changed() { app.browser.suggest_at = 0; }
    if !suggestions.is_empty() && app.browser.suggest_hidden.as_deref() != Some(app.filter.as_str()) {
        let at = app.browser.suggest_at.min(suggestions.len() - 1);
        let tall = suggestions.len() as f32 * (ui.spacing().interact_size.y + ui.spacing().item_spacing.y) + 16.0;
        let below = search.rect.bottom() + tall <= ui.ctx().screen_rect().bottom();
        let (pos, pivot) = if below { (search.rect.left_bottom() + vec2(0.0, 2.0), egui::Align2::LEFT_TOP) } else { (search.rect.left_top() - vec2(0.0, 2.0), egui::Align2::LEFT_BOTTOM) };
        let list = egui::Area::new(search_id.with("suggestions")).order(egui::Order::Foreground).pivot(pivot).fixed_pos(pos).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(search.rect.width().max(240.0));
                for (i, s) in suggestions.iter().enumerate() {
                    let (icon, what) = suggestion_kind(s);
                    ui.horizontal(|ui| {
                        let r = ui.selectable_label(i == at, format!("{icon}  {}", s.label));
                        if r.hovered() { app.browser.suggest_at = i; }
                        if r.clicked() { taken = Some(s.text.clone()); }
                        ui.weak(what);
                    });
                }
            });
        });
        app.browser.suggest_rect = Some(list.response.rect);
    } else {
        app.browser.suggest_rect = None;
    }
    if let Some(text) = taken {
        app.filter = text;
        app.browser.suggest_at = 0;
        app.focus_search = true;
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), search_id) {
            let end = egui::text::CCursor::new(app.filter.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), search_id);
        }
    }
    if std::mem::take(&mut app.focus_search) { search.request_focus(); }
}

fn compact_filters_button(app: &mut App, ui: &mut egui::Ui) {
    let pal = theme::pal();
    let active_count = usize::from(app.browser.kind != 0) + usize::from(app.browser.maps != MAP_ALL) + usize::from(!app.settings.library_hide_proxy);
    let label = if active_count > 0 {
        tf("Filters ({0})", &[&active_count.to_string()])
    } else {
        t("Filters")
    };
    let text = egui::RichText::new(format!("{} {label} {}", crate::icons::FUNNEL, crate::icons::CARET_DOWN))
        .size(11.5)
        .color(if active_count > 0 { pal.toggle_on_text } else { pal.text });
    let btn_id = ui.make_persistent_id("asset_compact_filters");
    let btn = ui.add(
        egui::Button::new(text)
            .fill(if active_count > 0 { pal.toggle_on } else { pal.plate })
            .stroke(Stroke::new(1.0_f32, pal.border))
            .min_size(vec2(0.0, 24.0)),
    );
    if btn.clicked() {
        ui.memory_mut(|m| m.toggle_popup(btn_id));
    }
    egui::popup_below_widget(ui, btn_id, &btn, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
        ui.set_min_width(220.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(egui::RichText::new(t("Model type")).size(11.0).color(pal.text_dim).strong());
        kind_plate_ui(ui, &mut app.browser.kind, true);
        ui.add_space(2.0);
        map_filter_menu_ui(ui, &mut app.browser.maps);
        ui.separator();
        let mut show_proxy = !app.settings.library_hide_proxy;
        if theme::check_row(ui, &mut show_proxy, t("Show proxy folders")).changed() {
            app.settings.library_hide_proxy = !show_proxy;
        }
    });
}

pub fn ui(app: &mut App, ui: &mut egui::Ui) {
    let key = Arc::as_ptr(&app.assets) as usize ^ app.assets.assets.len();
    if app.browser.tree.key != key {
        app.browser.tree = DriveTree::build(&app.assets);
        app.browser.tree.key = key;
    }
    let tree = std::mem::take(&mut app.browser.tree);
    keep_templates_current(app);
    let mut acts: Vec<Act> = Vec::new();
    let layers: Vec<SurfaceLayer> = app.doc.as_ref().map(|d| d.world.layers.clone()).unwrap_or_default();
    let mut renamed = None;
    let pal = theme::pal();

    egui::SidePanel::left("asset_sources").resizable(true).default_width(240.0).width_range(160.0..=600.0).frame(egui::Frame::new()).show_inside(ui, |ui| {
        // Long names are cut to the width of the panel, so that it can always be made narrower.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);

        // Top pinned controls: Subtle underline scope tabs + Folder filter + Collapse/Locate
        egui::Frame::new().inner_margin(egui::Margin { left: 4, right: 6, top: 3, bottom: 4 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let bar_w = ui.available_width();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.spacing_mut().interact_size.y = 18.0;
                let bw = ((bar_w - 6.0) / 4.0).max(28.0);
                for (scope, label, tip) in [
                    (0u8, t("All"), "Show all sections"),
                    (1, "P:\\".to_string(), "Work drive"),
                    (2, t("Lib."), "Built-in and My library"),
                    (3, t("Mine"), "My folders"),
                ] {
                    let on = app.browser.tree_scope == scope;
                    let (rect, resp) = ui.allocate_exact_size(vec2(bw, 18.0), egui::Sense::click());
                    let col = if on { pal.text_bright } else if resp.hovered() { pal.text } else { pal.text_dim };
                    let font = if on { crate::icons::strong(11.0) } else { egui::FontId::proportional(11.0) };
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, label, font, col);
                    if on {
                        let line = Rect::from_min_max(pos2(rect.left() + 6.0, rect.bottom() - 1.5), pos2(rect.right() - 6.0, rect.bottom()));
                        ui.painter().rect_filled(line, 1.0, pal.accent);
                    }
                    if resp.on_hover_text(t(tip)).clicked() {
                        app.browser.tree_scope = scope;
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.spacing_mut().button_padding = vec2(3.0, 0.0);
                ui.spacing_mut().interact_size.y = 20.0;
                let has_f = !app.browser.tree_filter.is_empty();
                let btn_w = 22.0;
                let icons_w = btn_w * 2.0 + 6.0 + if has_f { 20.0 } else { 0.0 };
                let filter_w = (bar_w - icons_w).max(40.0);
                ui.add_sized(
                    [filter_w, 20.0],
                    egui::TextEdit::singleline(&mut app.browser.tree_filter)
                        .hint_text(format!("{} {}", crate::icons::MAGNIFYING_GLASS, t("Filter folders..."))),
                );
                if has_f && ui.add_sized([17.0, 20.0], egui::Button::new(crate::icons::X).frame(false)).on_hover_text(t("Clear")).clicked() {
                    app.browser.tree_filter.clear();
                }
                if ui.add_sized([btn_w, 20.0], egui::Button::new(egui::RichText::new(crate::icons::ARROWS_IN_LINE_VERTICAL).size(12.0).color(pal.text_dim)))
                    .on_hover_text(t("Collapse all folders"))
                    .clicked()
                {
                    let ctx = ui.ctx();
                    for k in tree.children.keys() {
                        if !k.is_empty() {
                            let id = ui.make_persistent_id(("drive", k));
                            if let Some(mut st) = egui::collapsing_header::CollapsingState::load(ctx, id) {
                                st.set_open(false);
                                st.store(ctx);
                            }
                        }
                    }
                    for g in [Group::BuiltInGenerators, Group::BuiltInPresets, Group::BuiltInPrefabs, Group::BuiltInModifiers] {
                        let id = ui.make_persistent_id(("builtin", g as u8));
                        if let Some(mut st) = egui::collapsing_header::CollapsingState::load(ctx, id) {
                            st.set_open(false);
                            st.store(ctx);
                        }
                    }
                }
                if ui.add_sized([btn_w, 20.0], egui::Button::new(egui::RichText::new(crate::icons::CROSSHAIR).size(12.0).color(pal.text_dim)))
                    .on_hover_text(t("Locate current folder"))
                    .clicked()
                {
                    if let Source::Drive(p) = &app.browser.source {
                        let ctx = ui.ctx();
                        let wd_id = ui.make_persistent_id("work_drive");
                        if let Some(mut st) = egui::collapsing_header::CollapsingState::load(ctx, wd_id) {
                            st.set_open(true);
                            st.store(ctx);
                        }
                        let mut cur = p.as_str();
                        while !cur.is_empty() {
                            let id = ui.make_persistent_id(("drive", cur));
                            let mut st = egui::collapsing_header::CollapsingState::load_with_default_open(ctx, id, false);
                            st.set_open(true);
                            st.store(ctx);
                            cur = cur.rsplit_once('\\').map_or("", |x| x.0);
                        }
                    }
                }
            });
        });
        ui.separator();

        let needle = app.browser.tree_filter.trim().to_ascii_lowercase();
        let scope = app.browser.tree_scope;
        egui::ScrollArea::vertical().id_salt("sources").auto_shrink([false, false]).show(ui, |ui| {
            if scope == 0 || scope == 3 {
                let id = ui.make_persistent_id("my_folders");
                egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true)
                    .show_header(ui, |ui| {
                        let r = source_row(ui, &app.browser.source, Source::Folder(String::new()), t("My folders"), &mut acts)
                            .on_hover_text(t("Your own folders and favourites. Drag models, presets or folders here, or add them with the right mouse button."));
                        take_drop(app, &r, "", &mut acts);
                        r.context_menu(|ui| { if ui.button(t("New folder")).clicked() { acts.push(Act::NewFolder(String::new())); ui.close_menu(); } });
                    })
                    .body(|ui| user_folders(ui, app, "", &mut acts, &mut renamed));
            }
            if scope == 0 || scope == 2 {
                built_in_section(ui, app, &needle, &mut acts);
                library_section(ui, app, &mut acts, &mut renamed, |ui, acts| {
                    let libs: Vec<(String, usize)> = app.browser.templates.libraries.iter().map(|l| (l.0.clone(), l.1.len())).collect();
                    let id = ui.make_persistent_id("templates");
                    let header = |ui: &mut egui::Ui, acts: &mut Vec<Act>| {
                        let r = source_row(ui, &app.browser.source, Source::Templates(None), t("Project templates"), acts)
                            .on_hover_text(t("The Terrain Builder template libraries read into the project."));
                        r.context_menu(|ui| {
                            if ui.button(t("New template library...")).clicked() { acts.push(Act::NewTemplateLibrary(Vec::new())); ui.close_menu(); }
                            if ui.button(t("Load template libraries...")).clicked() { acts.push(Act::LoadTemplates); ui.close_menu(); }
                            favourite_menu(ui, app, &Source::Templates(None), acts);
                        });
                    };
                    if libs.is_empty() {
                        ui.horizontal(|ui| { ui.add_space(18.0); header(ui, acts); });
                    } else {
                        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
                            .show_header(ui, |ui| header(ui, acts))
                            .body(|ui| {
                                for (i, (name, n)) in libs.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.add_space(18.0);
                                        let r = source_row(ui, &app.browser.source, Source::Templates(Some(i)), format!("{name}  ({n})"), acts);
                                        take_template_drop(&r, i, acts);
                                        r.context_menu(|ui| favourite_menu(ui, app, &Source::Templates(Some(i)), acts));
                                    });
                                }
                            });
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        source_row(ui, &app.browser.source, Source::Surfaced, t("Models with a surface"), acts).context_menu(|ui| favourite_menu(ui, app, &Source::Surfaced, acts));
                    });
                });
            }
            if scope == 0 || scope == 1 {
                let id = ui.make_persistent_id("work_drive");
                let mut wd_state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
                if !needle.is_empty() || scope == 1 {
                    wd_state.set_open(true);
                }
                wd_state
                    .show_header(ui, |ui| {
                        let r = source_row(ui, &app.browser.source, Source::Drive(String::new()), format!("{}  ({})", t("Work drive"), app.assets.assets.len()), &mut acts);
                        r.context_menu(|ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            if ui.button(icon_text(crate::icons::ARROWS_CLOCKWISE, &t("Scan the work drive again"))).clicked() { acts.push(Act::Rescan); ui.close_menu(); }
                            favourite_menu(ui, app, &Source::Drive(String::new()), &mut acts);
                        });
                    })
                    .body(|ui| drive_node(ui, app, &tree, "", &needle, &mut acts));
            }
        });
    });
    if let (Some(text), Some((_, t))) = (renamed, app.browser.rename.as_mut()) {
        *t = text;
    }

    // The details column only takes room while something is chosen to show in it.
    if !app.browser.selected.is_empty() { egui::SidePanel::right("asset_details").resizable(true).default_width(290.0).width_range(180.0..=520.0).frame(egui::Frame::new().inner_margin(egui::Margin { left: 6, ..Default::default() })).show_inside(ui, |ui| {
        // Long names wrap, so that they never push the panel wider than it is.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        egui::ScrollArea::vertical().id_salt("asset_details_scroll").auto_shrink([false, false]).show(ui, |ui| details(app, ui, &layers, &mut acts));
    }); }

    // Dynamic 3-tier responsive top toolbar:
    // - Wide (>= 760px): 1 row, all filters inline (Kind plate + Maps popover + proxy)
    // - Medium (500..760px): 1 row, filters collapsed into unified "Filters (N) ▾" button
    // - Narrow (< 500px): 2 clean rows (Nav+Breadcrumbs on row 1, Search + "Filters (N) ▾" on row 2)
    let source = app.browser.source.clone();
    const H: f32 = 24.0;
    let avail_w = ui.available_width();
    if avail_w >= 760.0 {
        ui.allocate_ui_with_layout(vec2(avail_w, H + 2.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_height(H + 2.0);
            ui.spacing_mut().interact_size.y = H;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                // Proxy toggle
                let hide = app.settings.library_hide_proxy;
                let text = format!("{} proxy", if hide { crate::icons::EYE_SLASH } else { crate::icons::EYE });
                if ui.add(egui::Button::new(egui::RichText::new(text).size(11.0).color(if hide { pal.text_dim } else { pal.toggle_on_text }))
                    .fill(if hide { pal.plate } else { pal.toggle_on })
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .min_size(vec2(0.0, H)))
                    .on_hover_text(if hide { t("Models in folders named proxy are hidden. Click to show them.") } else { t("Models in folders named proxy are shown. Click to hide them.") })
                    .clicked()
                {
                    app.settings.library_hide_proxy = !hide;
                }
                // Map origin filter popover
                let map_filtered = app.browser.maps != MAP_ALL;
                let map_lbl = format!("{} {} {}", crate::icons::MAP_TRIFOLD, map_filter_label(app.browser.maps), crate::icons::CARET_DOWN);
                let map_btn_id = ui.make_persistent_id("asset_map_filter");
                let map_btn = ui.add(
                    egui::Button::new(egui::RichText::new(map_lbl).size(11.0).color(if map_filtered { pal.toggle_on_text } else { pal.text }))
                        .fill(if map_filtered { pal.toggle_on } else { pal.plate })
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .min_size(vec2(0.0, H)),
                ).on_hover_text(t("Filter models by DayZ map origin (Chernarus, Livonia, Sakhal, Nasdara, Mods)"));
                if map_btn.clicked() { ui.memory_mut(|m| m.toggle_popup(map_btn_id)); }
                egui::popup_below_widget(ui, map_btn_id, &map_btn, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                    ui.set_min_width(195.0);
                    map_filter_menu_ui(ui, &mut app.browser.maps);
                });
                // Kind segmented plate
                kind_plate_ui(ui, &mut app.browser.kind, false);
                // Search field
                search_box_ui(app, ui, &source, &tree, 168.0);
                // Left: Nav + Breadcrumbs
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    nav_and_breadcrumbs_ui(app, ui, &source, &mut acts);
                });
            });
        });
    } else if avail_w >= 500.0 {
        ui.allocate_ui_with_layout(vec2(avail_w, H + 2.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_height(H + 2.0);
            ui.spacing_mut().interact_size.y = H;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                compact_filters_button(app, ui);
                search_box_ui(app, ui, &source, &tree, 148.0);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    nav_and_breadcrumbs_ui(app, ui, &source, &mut acts);
                });
            });
        });
    } else {
        // Narrow: Row 1 Nav + Breadcrumbs, Row 2 full-width Search + compact Filters
        ui.allocate_ui_with_layout(vec2(avail_w, H + 2.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            nav_and_breadcrumbs_ui(app, ui, &source, &mut acts);
        });
        ui.allocate_ui_with_layout(vec2(avail_w, H + 2.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                compact_filters_button(app, ui);
                let sw = ui.available_width().max(80.0);
                search_box_ui(app, ui, &source, &tree, sw);
            });
        });
    }
    ui.separator();

    let searching = app.filter.trim().chars().count() >= 2;
    let mut search_summary: Option<String> = None;
    let (items, picks) = if let Source::Drive(folder) = &source {
        let key = DriveItemsKey {
            folder: folder.clone(),
            filter: app.filter.clone(),
            kind: app.browser.kind,
            maps: app.browser.maps,
            search_only_folder: app.browser.search_only_folder,
            only_used: app.browser.only_used,
            hide_proxy: hides_proxy(app, &source),
            assets_len: app.assets.assets.len(),
            map_models: app.doc.as_ref().map_or(0, |d| d.world.objects.models.len()),
            templates: app.browser.templates.libraries.iter().map(|l| l.1.len()).sum(),
            places: places_key(app),
        };
        if app.browser.drive_cache.as_ref().is_none_or(|c| c.key != key) {
            let built = items_of(app, &source, &tree);
            let built_picks: Vec<Pick> = built.iter().filter_map(|i| if let Item::Asset(p) = i { Some(p.clone()) } else { None }).collect();
            app.browser.drive_cache = Some(DriveItemsCache { key, items: Arc::new(built), picks: Arc::new(built_picks) });
        }
        let cache = app.browser.drive_cache.as_ref().unwrap();
        if searching {
            let prefix = if folder.is_empty() { String::new() } else { format!("{folder}\\") };
            let templates: HashSet<&str> = app.browser.templates.libraries.iter().flat_map(|l| l.1.iter().map(String::as_str)).collect();
            let here = cache.picks.iter().filter(|p| matches!(p, Pick::Model(m) if m.starts_with(&prefix))).count();
            let in_templates = cache.picks.iter().filter(|p| matches!(p, Pick::Model(m) if templates.contains(m.as_str()))).count();
            let n = cache.picks.len();
            let more = if n >= MOST_FOUND { "+" } else { "" };
            let text = if !folder.is_empty() && !app.browser.search_only_folder {
                tf("{0} in this folder, then {1} in other folders", &[&here.to_string(), &format!("{}{more}", n - here)])
            } else if in_templates > 0 && in_templates < n {
                tf("{0} in project templates, then {1} in other folders", &[&in_templates.to_string(), &format!("{}{more}", n - in_templates)])
            } else {
                tf("{0} models found", &[&format!("{n}{more}")])
            };
            let filter = dz_core::find::TextFilter::new(&app.filter);
            search_summary = Some(match scope_text(&filter.scope) {
                Some(scope) => format!("{text} · {scope}"),
                None => text,
            });
        }
        (Arc::clone(&cache.items), Arc::clone(&cache.picks))
    } else {
        let built = items_of(app, &source, &tree);
        let built_picks: Vec<Pick> = built.iter().filter_map(|i| if let Item::Asset(p) = i { Some(p.clone()) } else { None }).collect();
        (Arc::new(built), Arc::new(built_picks))
    };
    app.browser.tree = tree;

    // Contextual search & active filter strip (only shown when searching or map/used filter active)
    let map_filtered = app.browser.maps != MAP_ALL;
    if searching || map_filtered || app.browser.only_used {
        egui::Frame::new().fill(pal.section).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 3.0);
                if let Some(txt) = &search_summary {
                    ui.label(egui::RichText::new(txt).size(11.0).color(pal.text_dim));
                }
                if map_filtered {
                    for bit in ALL_MAP_BITS {
                        if (app.browser.maps & bit) != 0 {
                            let (name, col) = map_origin_meta(bit);
                            let chip = egui::Button::new(egui::RichText::new(format!("{} {}", t(name), crate::icons::X)).size(10.5).color(pal.text_bright))
                                .fill(pal.card)
                                .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.65)))
                                .min_size(vec2(0.0, 18.0));
                            if ui.add(chip).clicked() {
                                app.browser.maps &= !bit;
                            }
                        }
                    }
                    if ui.add(egui::Button::new(egui::RichText::new(t("Clear")).size(10.5).color(pal.text_dim)).frame(false)).clicked() {
                        app.browser.maps = MAP_ALL;
                    }
                }
                if searching && matches!(&source, Source::Drive(p) if !p.is_empty()) {
                    egui::Frame::new().fill(pal.plate).stroke(Stroke::new(1.0_f32, pal.border)).corner_radius(3).inner_margin(egui::Margin::same(1)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 1.0;
                            for (only, label) in [(false, "Whole drive"), (true, "This folder")] {
                                let on = app.browser.search_only_folder == only;
                                let b = egui::Button::new(egui::RichText::new(t(label)).size(10.5).color(if on { pal.toggle_on_text } else { pal.text_dim }))
                                    .fill(if on { pal.toggle_on } else { Color32::TRANSPARENT })
                                    .stroke(Stroke::NONE)
                                    .min_size(vec2(0.0, 16.0));
                                if ui.add(b).clicked() { app.browser.search_only_folder = only; }
                            }
                        });
                    });
                }
                if searching || app.browser.only_used {
                    let on = app.browser.only_used;
                    let b = egui::Button::new(egui::RichText::new(t("On map")).size(10.5).color(if on { pal.toggle_on_text } else { pal.text_dim }))
                        .fill(if on { pal.toggle_on } else { pal.plate })
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .min_size(vec2(0.0, 18.0));
                    if ui.add(b).on_hover_text(t("Only models currently placed on the map")).clicked() {
                        app.browser.only_used = !on;
                    }
                }
            });
        });
    }

    // Bottom status bar (pinned): item count + selection on left, zoom slider + Grid/List toggle on right
    egui::TopBottomPanel::bottom("asset_status_bar")
        .exact_height(26.0)
        .frame(egui::Frame::new().fill(pal.section).stroke(Stroke::new(1.0_f32, pal.border)).inner_margin(egui::Margin::symmetric(8, 2)))
        .show_inside(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // Grid / List view switcher
                egui::Frame::new().fill(pal.plate).stroke(Stroke::new(1.0_f32, pal.border)).corner_radius(3).inner_margin(egui::Margin::same(1)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        // Status bar uses right-to-left layout, so render List first to appear as [Tiles | List].
                        for (is_list, icon, tip) in [
                            (true, crate::icons::LIST, "List view"),
                            (false, crate::icons::SQUARES_FOUR, "Tile view"),
                        ] {
                            let on = app.settings.library_list_view == is_list;
                            let b = egui::Button::new(egui::RichText::new(icon).size(12.0).color(if on { pal.toggle_on_text } else { pal.text_dim }))
                                .fill(if on { pal.toggle_on } else { Color32::TRANSPARENT })
                                .stroke(Stroke::NONE)
                                .min_size(vec2(22.0, 18.0));
                            if ui.add(b).on_hover_text(t(tip)).clicked() {
                                app.settings.library_list_view = is_list;
                                app.settings.save();
                            }
                        }
                    });
                });
                // Zoom slider (only in Grid view)
                if !app.settings.library_list_view {
                    ui.spacing_mut().slider_width = 72.0;
                    ui.add(crate::theme::ValueField::new(&mut app.settings.library_tile, 48.0..=240.0).show_value(false)).on_hover_text(t("Tile size"));
                    ui.label(egui::RichText::new(crate::icons::MAGNIFYING_GLASS_PLUS).size(12.0).color(pal.text_dim));
                }
                // Left: status summary
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let sel_n = app.browser.selected.len();
                    let status = if sel_n == 1 {
                        let first_name = name_of(app, &app.browser.selected[0]);
                        tf("{0} items · {1}", &[&items.len().to_string(), &first_name])
                    } else if sel_n > 1 {
                        tf("{0} items · {1} selected", &[&items.len().to_string(), &sel_n.to_string()])
                    } else {
                        tf("{0} items", &[&items.len().to_string()])
                    };
                    ui.add(egui::Label::new(egui::RichText::new(status).size(11.0).color(pal.text_dim)).truncate());
                });
            });
        });

    let user_folders: Vec<String> = folder_names(app);
    let template_names: Vec<String> = app.browser.templates.libraries.iter().map(|l| l.0.clone()).collect();
    let has_doc = app.doc.is_some();
    let list_view = app.settings.library_list_view;
    let side = app.settings.library_tile;
    let cell = if list_view { vec2((ui.available_width() - 8.0).max(120.0), 26.0) } else { vec2(side + 8.0, side + 26.0) };
    let columns = if list_view { 1 } else { (ui.available_width() / (cell.x + 4.0)).floor().max(1.0) as usize };
    let rows = items.len().div_ceil(columns);
    let area = ui.available_rect_before_wrap();
    if items.is_empty() {
        let msg = if matches!(source, Source::Templates(Some(_))) { t("Empty. Drag models here to make templates of them.") } else if matches!(source, Source::Templates(_)) { t("No template libraries in the project. Load them with + Add, or import Terrain Builder layers.") } else if matches!(source, Source::Folder(_)) { t("Empty. Drag models, presets or folders here, or add them with the right mouse button.") } else { t("Nothing here") };
        let r = ui.centered_and_justified(|ui| ui.weak(msg)).inner;
        if let Source::Folder(f) = &source { take_drop(app, &r, f, &mut acts); }
        if let Source::Templates(Some(i)) = &source { take_template_drop(&r, *i, &mut acts); }
        if let Source::LibFolder(f) = &source {
            take_library_drop(app, &r, f, &mut acts);
            let f = f.clone();
            r.context_menu(|ui| { if ui.button(t("New folder")).clicked() { acts.push(Act::LibNewFolder(f.clone())); ui.close_menu(); } });
        }
    } else {
        // A click on empty space clears the selection; the menu there makes folders. It is
        // made before the tiles so that they lie over it and get their clicks.
        let bg = ui.interact(area, ui.id().with("asset_grid_bg"), egui::Sense::click());
        if bg.clicked() { acts.push(Act::Clear); }
        if let Source::Folder(f) = &source {
            let f = f.clone();
            bg.context_menu(|ui| { if ui.button(t("New folder")).clicked() { acts.push(Act::NewFolder(f.clone())); ui.close_menu(); } });
        }
        // In the library a folder is made where one is: at its top, in a group or a folder.
        let library_here = match &source {
            Source::Group(Group::Library) => Some(String::new()),
            Source::Group(Group::LibraryGenerators) => Some(GENERATORS_ROOT.to_string()),
            Source::Group(Group::LibraryPresets) => Some(PRESETS_ROOT.to_string()),
            Source::Group(Group::LibraryPrefabs) => Some(PREFABS_ROOT.to_string()),
            Source::LibFolder(f) => Some(f.clone()),
            _ => None,
        };
        let library_drop_bg = library_here.as_ref().filter(|f| !f.is_empty()).cloned();
        if let Some(f) = &library_here {
            let f = f.clone();
            bg.context_menu(|ui| library_new_menu(ui, app, &f, &mut acts));
        }
        if matches!(source, Source::Group(Group::BuiltInPresets) | Source::Category(Group::BuiltInPresets, 1)) {
            let kits = app.settings.experimental && matches!(source, Source::Group(_));
            bg.context_menu(|ui| {
                if ui.button(t("Road catalog...")).clicked() { acts.push(Act::RoadCatalog); ui.close_menu(); }
                if kits { make_kit_menu(ui, None, &mut acts); }
            });
        }
        if matches!(source, Source::Category(Group::BuiltInPresets, BRIDGES | TUNNELS | TRACKS | UNDERGROUND)) && app.settings.experimental {
            bg.context_menu(|ui| make_kit_menu(ui, None, &mut acts));
        }
        if source == Source::Category(Group::BuiltInPresets, SIGNS) {
            bg.context_menu(|ui| sign_menu(ui, &mut acts));
        }
        let template_drop_bg = if let Source::Templates(which) = &source {
            let which = *which;
            bg.context_menu(|ui| { if ui.button(t("New template library...")).clicked() { acts.push(Act::NewTemplateLibrary(Vec::new())); ui.close_menu(); } });
            which
        } else {
            None
        };
        // Only the rows on screen are laid out, so a model shown from the map is scrolled to
        // by its row.
        let mut grid = egui::ScrollArea::vertical().id_salt("asset_grid").auto_shrink([false, false]);
        if let Some(want) = app.browser.scroll_to.take() {
            if let Some(i) = items.iter().position(|it| matches!(it, Item::Asset(Pick::Model(m)) if *m == want)) {
                let row_h = cell.y + 4.0 + ui.spacing().item_spacing.y;
                grid = grid.vertical_scroll_offset(((i / columns) as f32 * row_h - area.height() * 0.5 + row_h * 0.5).max(0.0));
            }
        }
        let row_pitch = if list_view { cell.y + 2.0 } else { cell.y + 4.0 };
        grid.show_rows(ui, row_pitch, rows, |ui, range| {
            for r in range {
                ui.horizontal(|ui| {
                    for c in 0..columns {
                        let Some(item) = items.get(r * columns + c) else { continue };
                        let (rect, resp) = ui.allocate_exact_size(cell, egui::Sense::click_and_drag());
                        if !ui.is_rect_visible(rect) { continue; }
                        match item {
                            Item::Folder(s) => {
                                let look = Look { name: s.label(), images: Vec::new(), letter: "", color: Color32::TRANSPARENT, stripe: Color32::TRANSPARENT, locked: s.locked(), surface: None, count: None, tooltip: String::new(), profile: None };
                                if list_view {
                                    draw_list_row(ui, rect, r, &look, false, resp.hovered(), true, None);
                                } else {
                                    draw_tile(ui, rect, side, &look, false, resp.hovered(), true);
                                }
                                if resp.double_clicked() { acts.push(Act::Go(s.clone())); }
                                if let Source::Templates(Some(i)) = s {
                                    take_template_drop(&resp, *i, &mut acts);
                                }
                                if let Source::LibFolder(f) = s {
                                    take_library_drop(app, &resp, f, &mut acts);
                                    let f = f.clone();
                                    resp.context_menu(|ui| {
                                        if ui.button(t("Open")).clicked() { acts.push(Act::Go(Source::LibFolder(f.clone()))); ui.close_menu(); }
                                        library_folder_menu(ui, app, &f, &mut acts);
                                    });
                                }
                                if let Source::Group(g @ (Group::LibraryGenerators | Group::LibraryPresets)) = s {
                                    take_library_drop(app, &resp, if *g == Group::LibraryGenerators { GENERATORS_ROOT } else { PRESETS_ROOT }, &mut acts);
                                }
                                if let Source::Folder(f) = s {
                                    take_drop(app, &resp, f, &mut acts);
                                    let f = f.clone();
                                    resp.context_menu(|ui| {
                                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                        if ui.button(t("Open")).clicked() { acts.push(Act::Go(Source::Folder(f.clone()))); ui.close_menu(); }
                                        if ui.button(t("Delete folder")).clicked() { acts.push(Act::DeleteFolder(f.clone())); ui.close_menu(); }
                                    });
                                } else if !matches!(s, Source::LibFolder(_)) {
                                    resp.context_menu(|ui| {
                                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                        if ui.button(t("Open")).clicked() { acts.push(Act::Go(s.clone())); ui.close_menu(); }
                                        favourite_menu(ui, app, s, &mut acts);
                                    });
                                }
                                // Dragged into the user's folders it is kept there as a shortcut.
                                if let Some(link) = source_link(s) {
                                    resp.dnd_set_drag_payload(FolderDrag(link));
                                    if resp.drag_started() { acts.push(Act::DragStart(s.label(), None)); }
                                }
                                let _ = resp.on_hover_text(t("Double-click to open"));
                            }
                            Item::Link(link, s) => {
                                let look = Look { name: s.label(), images: Vec::new(), letter: "", color: Color32::TRANSPARENT, stripe: Color32::TRANSPARENT, locked: s.locked(), surface: None, count: None, tooltip: String::new(), profile: None };
                                if list_view {
                                    draw_list_row(ui, rect, r, &look, false, resp.hovered(), true, None);
                                } else {
                                    draw_tile(ui, rect, side, &look, false, resp.hovered(), true);
                                    shortcut_badge(ui.painter(), Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(side, side)));
                                }
                                if resp.double_clicked() { acts.push(Act::Go(s.clone())); }
                                let here = if let Source::Folder(f) = &source { Some(f.clone()) } else { None };
                                resp.dnd_set_drag_payload(FolderDrag(link.clone()));
                                if resp.drag_started() { acts.push(Act::DragStart(s.label(), here.clone())); }
                                resp.context_menu(|ui| {
                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                    if ui.button(t("Open")).clicked() { acts.push(Act::Go(s.clone())); ui.close_menu(); }
                                    if let Some(f) = &here {
                                        if ui.button(t("Remove from this folder")).on_hover_text(t("Only the shortcut goes; the folder it leads to stays.")).clicked() { acts.push(Act::RemoveFrom(f.clone(), Vec::new(), Vec::new(), vec![link.clone()])); ui.close_menu(); }
                                    }
                                });
                                let _ = resp.on_hover_text(format!("{}\n{}", path_label(s), t("Double-click to open")));
                            }
                            Item::Asset(pick) => {
                                let look = look_of(app, ui.ctx(), pick, &layers);
                                let selected = app.browser.selected.contains(pick);
                                if list_view {
                                    let model_path = if let Pick::Model(m) = pick { Some(m.as_str()) } else { None };
                                    draw_list_row(ui, rect, r, &look, selected, resp.hovered(), false, model_path);
                                } else {
                                    draw_tile(ui, rect, side, &look, selected, resp.hovered(), false);
                                }
                                let resp = resp.on_hover_text(&look.tooltip);
                                if let Pick::Preset(id) = pick {
                                    theme::drop_zone(&resp, theme::dragging_models(ui.ctx()) && !selected);
                                    let mut dropped: Vec<String> = crate::theme::take::<String>(&resp).map(|m| vec![(*m).clone()]).unwrap_or_default();
                                    if let Some(d) = crate::theme::take::<Dragged>(&resp) {
                                        dropped.extend(d.0.iter().filter_map(|p| if let Pick::Model(m) = p { Some(m.clone()) } else { None }));
                                    }
                                    if !dropped.is_empty() { acts.push(Act::IntoPreset(*id, dropped)); }
                                }
                                if resp.double_clicked() { acts.push(Act::Open(pick.clone())); }
                                else if resp.clicked() { acts.push(Act::Click(pick.clone(), ui.input(|i| i.modifiers))); }
                                if resp.secondary_clicked() && !selected { acts.push(Act::Click(pick.clone(), egui::Modifiers::NONE)); }
                                // Dragging a selected tile takes the whole selection along.
                                let group: Vec<Pick> = if selected && app.browser.selected.len() > 1 { app.browser.selected.clone() } else { vec![pick.clone()] };
                                if group.len() > 1 {
                                    resp.dnd_set_drag_payload(Dragged(group.clone()));
                                } else {
                                    match pick {
                                        Pick::Model(m) => resp.dnd_set_drag_payload(m.clone()),
                                        Pick::Preset(id) => resp.dnd_set_drag_payload(LibDrag::ObjectPreset(*id)),
                                        Pick::Generator(id) => resp.dnd_set_drag_payload(LibDrag::Generator(*id)),
                                        Pick::Prefab(id) => resp.dnd_set_drag_payload(LibDrag::Prefab(*id)),
                                        Pick::Forest(n) => resp.dnd_set_drag_payload(LibDrag::ForestPreset(n.clone())),
                                        Pick::Biome(i) => resp.dnd_set_drag_payload(LibDrag::SurfaceBiome(*i)),
                                        Pick::Road(_) | Pick::Modifier(_) | Pick::Bridge(_) => resp.dnd_set_drag_payload(Dragged(group.clone())),
                                    }
                                }
                                if resp.drag_started() {
                                    // What follows the cursor: the pictures of what is dragged.
                                    let mut images = Vec::new();
                                    for p in group.iter().take(3) {
                                        images.extend(look_of(app, ui.ctx(), p, &layers).images.into_iter().take(1));
                                    }
                                    let text = if group.len() > 1 { tf("{0} items", &[&group.len().to_string()]) } else { look.name.clone() };
                                    app.browser.ghost = Some((images, text, look.color, look.letter));
                                    app.browser.drag_from = if let Source::Folder(f) = &source { Some(f.clone()) } else { None };
                                }
                                let models: Vec<String> = group.iter().filter_map(|p| if let Pick::Model(m) = p { Some(m.clone()) } else { None }).collect();
                                let presets: Vec<u64> = group.iter().filter_map(|p| if let Pick::Preset(id) = p { Some(*id) } else { None }).collect();
                                let locked = look.locked;
                                resp.context_menu(|ui| {
                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                    if group.len() > 1 { ui.weak(tf("{0} selected", &[&group.len().to_string()])); }
                                    // Swapping the objects selected on the map for these models.
                                    let on_map = app.selection.len();
                                    if !models.is_empty() && has_doc && on_map > 0 && app.whole.is_none() {
                                        let text = if models.len() == 1 { tf("Replace the {0} selected objects with this model", &[&on_map.to_string()]) } else { tf("Replace the {0} selected objects with these models", &[&on_map.to_string()]) };
                                        if ui.button(crate::icons::with(crate::icons::SWAP, &text)).on_hover_text(t("Where they stand, how they are turned and their size stay.")).clicked() { acts.push(Act::Replace(models.clone())); ui.close_menu(); }
                                        ui.separator();
                                    }
                                    if !models.is_empty() && has_doc {
                                        if let Some((which, skip)) = crate::skip_lists::leave_out_menu(app, ui, &models) { acts.push(Act::Skip(which, models.clone(), skip)); }
                                    }
                                    if !models.is_empty() {
                                        ui.menu_button(t("Surface under the models"), |ui| {
                                            let current = if models.len() == 1 { app.library.surface_of(&models[0]).map(str::to_string) } else { None };
                                            let plants = models.iter().any(|m| dz_core::plant_ground::kind_floor(m).is_some());
                                            match surface_menu(ui, &layers, current.as_deref(), plants) {
                                                Some(SurfacePick::Layer(s)) => acts.push(Act::Surface(models.clone(), s)),
                                                Some(SurfacePick::ByKind) => acts.push(Act::PlantFloors(models.clone())),
                                                None => {}
                                            }
                                        });
                                    }
                                    // Anything of the browser can be kept in the user's folders.
                                    let links: Vec<String> = group.iter().filter_map(|p| pick_link(app, p)).collect();
                                    ui.menu_button(t("Add to folder"), |ui| folder_menu(ui, &user_folders, &models, &presets, &links, &mut acts));
                                    if let Source::Folder(f) = &source {
                                        if ui.button(t("Remove from this folder")).clicked() { acts.push(Act::RemoveFrom(f.clone(), models.clone(), presets.clone(), links.clone())); ui.close_menu(); }
                                    }
                                    if !models.is_empty() && has_doc {
                                        ui.menu_button(t("Add to template library"), |ui| template_menu(ui, &template_names, &models, &mut acts));
                                        if let Source::Templates(Some(i)) = &source {
                                            if ui.button(t("Remove from this template library")).on_hover_text(t("Objects of Terrain Builder layers placed with these templates lose their model there.")).clicked() { acts.push(Act::RemoveTemplates(*i, models.clone())); ui.close_menu(); }
                                        }
                                    }
                                    // Generators and presets of the library go into its folders.
                                    let lib_gens: Vec<u64> = group.iter().filter_map(|p| if let Pick::Generator(id) = p { app.library.generators.iter().any(|g| g.id == *id).then_some(*id) } else { None }).collect();
                                    let lib_presets: Vec<u64> = presets.clone();
                                    // Of the library's own forest presets, user biomes and kits.
                                    let lib_homes: Vec<String> = group.iter().filter(|p| !matches!(p, Pick::Forest(n) if !app.library.forest_presets.iter().any(|f| f.name == *n))).filter_map(|p| home_key(app, p)).collect();
                                    if !lib_gens.is_empty() || !lib_presets.is_empty() || !lib_homes.is_empty() {
                                        let kind = if lib_presets.is_empty() && lib_homes.is_empty() { Some(LibraryItem::Generator) } else if lib_gens.is_empty() { Some(LibraryItem::Preset) } else { None };
                                        ui.menu_button(t("Move to library folder"), |ui| {
                                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                            // A mix of both goes only to the folders at the top, which take both.
                                            let targets: Vec<(String, String)> = match kind {
                                                Some(k) => library_targets(app, k),
                                                None => app.library.library_folders.iter().filter(|f| dz_core::library::library_folder_takes(f, LibraryItem::Generator) && dz_core::library::library_folder_takes(f, LibraryItem::Preset)).map(|f| (f.clone(), f.replace('/', " › "))).collect(),
                                            };
                                            for (name, label) in targets {
                                                if ui.button(label).clicked() {
                                                    if !lib_homes.is_empty() { acts.push(Act::LibMoveHomes(name.clone(), lib_homes.clone())); }
                                                    acts.push(Act::LibMove(name, lib_gens.clone(), lib_presets.clone()));
                                                    ui.close_menu();
                                                }
                                            }
                                        });
                                    }
                                    let lib_prefabs: Vec<u64> = group.iter().filter_map(|p| if let Pick::Prefab(id) = p { Some(*id) } else { None }).collect();
                                    if !lib_prefabs.is_empty() {
                                        ui.menu_button(t("Move to library folder"), |ui| {
                                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                            for (name, label) in library_targets(app, LibraryItem::Prefab) {
                                                if ui.button(label).clicked() { acts.push(Act::LibMovePrefabs(name, lib_prefabs.clone())); ui.close_menu(); }
                                            }
                                        });
                                    }
                                    let lib_biomes: Vec<String> = group.iter().filter(|p| matches!(p, Pick::Biome(_)) && !is_locked(app, p)).map(|p| name_of(app, p)).collect();
                                    if !lib_gens.is_empty() || !lib_presets.is_empty() || !lib_prefabs.is_empty() || !lib_biomes.is_empty() {
                                        let name = app.library.generators.iter().find(|g| lib_gens.first() == Some(&g.id)).map(|g| g.name.clone()).or_else(|| app.library.objects.iter().find(|p| lib_presets.first() == Some(&p.id)).map(|p| p.name.clone())).or_else(|| app.library.prefabs.iter().find(|p| lib_prefabs.first() == Some(&p.id)).map(|p| p.name.clone())).or_else(|| lib_biomes.first().cloned()).unwrap_or_default();
                                        let name = if lib_gens.len() + lib_presets.len() + lib_prefabs.len() + lib_biomes.len() > 1 { t("Library") } else { name };
                                        if ui.button(t("Export to a file...")).on_hover_text(t("Saves the selected generators, presets and prefabs as a library file (.dzwelib) to give to others.")).clicked() { acts.push(Act::LibExport(lib_gens.clone(), lib_presets.clone(), lib_prefabs.clone(), lib_biomes, name)); ui.close_menu(); }
                                    }
                                    if models.len() > 1 && ui.button(t("Make a preset of them")).clicked() { acts.push(Act::MakePreset(models.clone())); ui.close_menu(); }
                                    if let (Pick::Prefab(id), 1) = (pick, group.len()) { event_group_menu(ui, app, *id, &mut acts); }
                                    if group.len() == 1 {
                                        if let Pick::Model(m) = pick {
                                            if let Some(ms) = app.doc.as_ref().and_then(|d| d.world.mission.as_deref()) {
                                                let proxy = dz_core::mission::gen::proxy_class(m);
                                                let exists = dz_core::mission::proto::has_group(ms, &proxy);
                                                let label = if exists { t("Edit loot points (mapgroupproto.xml)...") } else { t("Add to mapgroupproto.xml...") };
                                                if ui.button(label).on_hover_text(t("Open the 3D loot point editor for this building in mapgroupproto.xml.")).clicked() {
                                                    acts.push(Act::LootPoints(m.clone()));
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                            }
                                            if app.settings.experimental && m.to_ascii_lowercase().ends_with(".p3d") {
                                                if dz_core::model_import::adopt::is_mlod(&app.settings.tools.work_drive.join(m)) {
                                                    make_kit_menu(ui, Some(m), &mut acts);
                                                } else {
                                                    ui.add_enabled(false, egui::Button::new(t("Make a kit"))).on_disabled_hover_text(t("Only a P3D as Object Builder saves it (MLOD) can be a part of a kit. This model is binarised (ODOL)."));
                                                }
                                            }
                                            if ui.button(t("Show in its folder")).clicked() { acts.push(Act::Go(Source::Drive(m.rsplit_once('\\').map_or("", |x| x.0).to_string()))); ui.close_menu(); }
                                            if ui.button(t("Copy the path")).clicked() { ui.ctx().copy_text(m.clone()); ui.close_menu(); }
                                        }
                                        if let Pick::Bridge(k) = pick {
                                            if let Some(file) = dz_core::road_net::kit::name_in(k) {
                                                if ui.button(t("Edit")).clicked() { acts.push(Act::Open(pick.clone())); ui.close_menu(); }
                                                if ui.button(t("Export...")).on_hover_text(t("Saves the kit as a file to give to others. They add it with Import kits.")).clicked() { acts.push(Act::ExportKit(file.to_string())); ui.close_menu(); }
                                            }
                                            if crate::kits_ui::kind_of(app, k) == "sign" { sign_menu(ui, &mut acts); } else { make_kit_menu(ui, None, &mut acts); }
                                        }
                                        edit_menu(ui, pick, locked, &mut acts);
                                    }
                                    ui.separator();
                                    if ui.button(t("Select all")).clicked() { acts.push(Act::SelectAll); ui.close_menu(); }
                                });
                            }
                        }
                    }
                });
            }
        });
        // Run background drop handlers AFTER the tiles so folder/preset tiles inside the grid
        // receive drops first instead of `bg` consuming the payload underneath them.
        if let Some(f) = library_drop_bg {
            take_library_drop(app, &bg, &f, &mut acts);
        }
        if let Some(i) = template_drop_bg {
            take_template_drop(&bg, i, &mut acts);
        }
    }
    if ui.rect_contains_pointer(area) && !ui.ctx().wants_keyboard_input() {
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A)) { acts.push(Act::SelectAll); }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) { acts.push(Act::Clear); }
    }
    apply(app, acts, &picks);
}

fn apply(app: &mut App, acts: Vec<Act>, picks: &[Pick]) {
    for act in acts {
        match act {
            Act::Go(s) => {
                app.browser.go(s);
                app.filter.clear();
            }
            Act::Click(pick, m) => {
                let b = &mut app.browser;
                let mut deselected = false;
                if m.shift {
                    let from = b.anchor.as_ref().and_then(|a| picks.iter().position(|p| p == a)).unwrap_or(0);
                    let to = picks.iter().position(|p| *p == pick).unwrap_or(from);
                    let (lo, hi) = (from.min(to), from.max(to));
                    if !m.command { b.selected.clear(); }
                    for p in &picks[lo..=hi] {
                        if !b.selected.contains(p) { b.selected.push(p.clone()); }
                    }
                } else if m.command {
                    if let Some(i) = b.selected.iter().position(|p| *p == pick) { b.selected.remove(i); } else { b.selected.push(pick.clone()); }
                    b.anchor = Some(pick.clone());
                } else if b.selected.len() == 1 && b.selected[0] == pick {
                    b.selected.clear();
                    b.anchor = None;
                    deselected = true;
                } else {
                    b.selected = vec![pick.clone()];
                    b.anchor = Some(pick.clone());
                }
                b.preview_item = None;
                if deselected || b.selected.is_empty() {
                    clear_place(app);
                } else {
                    let active = if b.selected.contains(&pick) { pick } else { b.selected.last().cloned().unwrap_or(pick) };
                    activate(app, &active, !m.shift && !m.command);
                }
            }
            Act::Open(pick) => open(app, &pick),
            Act::SelectAll => app.browser.selected = picks.to_vec(),
            Act::Clear => {
                app.browser.selected.clear();
                app.browser.anchor = None;
                clear_place(app);
            }
            Act::Replace(models) => app.replace_selection(&models),
            Act::Skip(which, models, skip) => crate::skip_lists::set(app, which, &models, skip),
            Act::PlantFloors(models) => crate::maskmods::plant_floors(app, Some(models)),
            Act::Surface(models, s) => {
                for m in &models { app.library.set_surface(m, s.as_deref()); }
                app.lib_dirty = true;
                app.status = match s {
                    Some(s) => tf("Surface {0} assigned to {1} models", &[&app.doc.as_ref().map_or_else(|| s.clone(), |d| surface_label(&d.world.layers, &s)), &models.len().to_string()]),
                    None => tf("Surface taken from {0} models", &[&models.len().to_string()]),
                };
            }
            Act::AddTo(folder, models, presets, links, dragged) => {
                let folder = if app.library.folder(&folder).is_none() && folder == t("New folder") { app.library.new_folder("", &folder) } else { folder };
                app.library.add_to_folder(&folder, &models, &presets);
                app.library.add_links_to_folder(&folder, &links);
                // Dragged from another of the user's folders, it moves.
                let from = app.browser.drag_from.take().filter(|f| dragged && *f != folder && app.library.folder(f).is_some());
                if let Some(from) = &from {
                    app.library.remove_from_folder(from, &models, &presets);
                    app.library.remove_links_from_folder(from, &links);
                }
                app.lib_dirty = true;
                let n = (models.len() + presets.len() + links.len()).to_string();
                app.status = match from {
                    Some(from) => tf("Moved {0} from {1} to {2}", &[&n, &user_folder_label(&from), &user_folder_label(&folder)]),
                    None => tf("Added {0} to {1}", &[&n, &user_folder_label(&folder)]),
                };
            }
            Act::RemoveFrom(folder, models, presets, links) => {
                app.library.remove_from_folder(&folder, &models, &presets);
                app.library.remove_links_from_folder(&folder, &links);
                app.browser.selected.clear();
                app.lib_dirty = true;
            }
            Act::DragStart(text, from) => {
                app.browser.ghost = Some((Vec::new(), text, FOLDER, crate::icons::FOLDER));
                app.browser.drag_from = from;
            }
            Act::NewFolder(parent) => {
                let name = app.library.new_folder(&parent, &t("New folder"));
                let leaf = name.rsplit('/').next().unwrap_or(&name).to_string();
                app.browser.rename = Some((name, leaf));
                app.lib_dirty = true;
            }
            Act::Rename(text) => {
                if let Some(old) = text.strip_prefix('\0') {
                    let leaf = old.trim_start_matches(LIB_RENAME).rsplit('/').next().unwrap_or(old).to_string();
                    app.browser.rename = Some((old.to_string(), leaf));
                } else if let Some((old, _)) = app.browser.rename.take_if(|(o, _)| o.starts_with(LIB_RENAME)) {
                    let old = &old[LIB_RENAME.len_utf8()..];
                    if app.library.rename_library_folder(old, &text) {
                        let parent = parent_folder(old);
                        let leaf = text.trim().replace('/', "-");
                        let leaf = leaf.trim_start_matches('#');
                        let new = if parent.is_empty() { leaf.to_string() } else { format!("{parent}/{leaf}") };
                        if let Source::LibFolder(f) = &app.browser.source {
                            if in_folder(f, old) { app.browser.source = Source::LibFolder(format!("{new}{}", &f[old.len()..])); }
                        }
                        app.lib_dirty = true;
                    } else {
                        app.warn(t("A folder of that name is already there"));
                    }
                } else if let Some((old, _)) = app.browser.rename.take() {
                    if app.library.rename_folder(&old, &text) {
                        let parent = parent_folder(&old);
                        let new = if parent.is_empty() { text.trim().replace('/', "-") } else { format!("{parent}/{}", text.trim().replace('/', "-")) };
                        if let Source::Folder(f) = &app.browser.source {
                            if in_folder(f, &old) { app.browser.source = Source::Folder(format!("{new}{}", &f[old.len()..])); }
                        }
                        app.lib_dirty = true;
                    } else {
                        app.warn(t("A folder of that name is already there"));
                    }
                }
            }
            Act::RoadCatalog => app.dialog = Dialog::RoadCatalog,
            Act::MakeKit(of, model) => {
                crate::kits_ui::open_window(app, None, of);
                if let Some(m) = model {
                    let file = app.settings.tools.work_drive.join(&m).display().to_string();
                    crate::kits_ui::set_part(app, dz_core::road_net::kit::main_part(of), &file);
                }
            }
            Act::ImportKits => crate::kits_ui::import(app),
            Act::ExportKit(file) => crate::kits_ui::export(app, &file),
            Act::Rescan => app.rescan_assets(),
            Act::LibNewFolder(parent) => {
                let name = app.library.new_library_folder(&parent, &t("New folder"));
                let leaf = name.rsplit('/').next().unwrap_or(&name).to_string();
                app.browser.rename = Some((format!("{LIB_RENAME}{name}"), leaf));
                app.lib_dirty = true;
            }
            Act::LibDeleteFolder(name) => {
                app.library.delete_library_folder(&name);
                if let Source::LibFolder(f) = &app.browser.source {
                    if in_folder(f, &name) { app.browser.source = library_source(parent_folder(&name)); }
                }
                app.lib_dirty = true;
            }
            Act::LibExport(gens, presets, prefabs, biomes, name) => {
                let bundle = app.library.export_bundle(&gens, &presets, &prefabs, &biomes);
                if bundle.is_empty() { continue; }
                let file = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect::<String>();
                if let Some(path) = rfd::FileDialog::new().set_title(t("Export library items")).add_filter("DZ World Editor library", &["dzwelib"]).set_file_name(format!("{file}.dzwelib")).save_file() {
                    match bundle.save(&path) {
                        Ok(()) => app.info(tf("Exported {0} generators, {1} presets, {2} prefabs and {3} biomes", &[&bundle.generators.len().to_string(), &bundle.objects.len().to_string(), &bundle.prefabs.len().to_string(), &bundle.biomes.len().to_string()])),
                        Err(e) => app.error(format!("{e:#}")),
                    }
                }
            }
            Act::LibImport(place) => {
                if let Some(path) = rfd::FileDialog::new().set_title(t("Import library items")).add_filter("DZ World Editor library", &["dzwelib"]).pick_file() {
                    match dz_core::library::LibraryBundle::load(&path) {
                        Ok(bundle) => {
                            let r = app.library.import_bundle(bundle, &place);
                            if r.total() == 0 {
                                app.warn(t("The file holds no generators, presets, prefabs or biomes"));
                            } else {
                                app.lib_dirty = true;
                                app.info(tf("Imported {0} generators, {1} presets, {2} prefabs and {3} biomes", &[&r.generators.to_string(), &r.presets.to_string(), &r.prefabs.to_string(), &r.biomes.to_string()]));
                            }
                        }
                        Err(e) => app.error(format!("{e:#}")),
                    }
                }
            }
            Act::NewPrefab => { app.create_prefab(); }
            Act::LibMovePrefabs(folder, ids) => {
                let n = app.library.move_prefabs_to_library_folder(&folder, &ids);
                if n > 0 {
                    app.lib_dirty = true;
                    app.status = tf("Moved {0} to {1}", &[&n.to_string(), &library_source(&folder).label()]);
                }
            }
            Act::LibMoveHomes(folder, keys) => {
                let n = app.library.move_homes_to_library_folder(&folder, &keys);
                if n > 0 {
                    app.lib_dirty = true;
                    app.status = tf("Moved {0} to {1}", &[&n.to_string(), &library_source(&folder).label()]);
                }
            }
            Act::LibMove(folder, gens, presets) => {
                let n = app.library.move_to_library_folder(&folder, &gens, &presets);
                if n > 0 {
                    app.lib_dirty = true;
                    app.status = tf("Moved {0} to {1}", &[&n.to_string(), &library_source(&folder).label()]);
                }
            }
            Act::DeleteFolder(name) => {
                app.library.delete_folder(&name);
                if let Source::Folder(f) = &app.browser.source {
                    if in_folder(f, &name) { app.browser.source = Source::Folder(parent_folder(&name).to_string()); }
                }
                app.lib_dirty = true;
            }
            Act::EventGroup(id) => crate::mission_ui::group_from_prefab(app, id),
            Act::AddToEventGroup(group, id) => crate::mission_ui::add_prefab_to_group(app, &group, id),
            Act::MakePreset(models) => {
                let id = dz_core::library::new_id();
                let folder = app.preset_folder.clone().unwrap_or_default();
                app.library.objects.push(dz_core::library::ObjectPreset { id, name: t("New preset"), folder, items: models.iter().map(|m| (m.clone(), 1.0)).collect(), scale_min: 1.0, scale_max: 1.0, random_yaw: true, align: false });
                if let Source::Folder(f) = &app.browser.source {
                    if !f.is_empty() { let f = f.clone(); app.library.add_to_folder(&f, &[], &[id]); }
                }
                app.edit_object = Some(id);
                app.browser.selected = vec![Pick::Preset(id)];
                app.lib_dirty = true;
            }
            Act::Duplicate(pick) => duplicate(app, &pick),
            Act::Delete(pick) => {
                match &pick {
                    Pick::Generator(id) => {
                        app.library.generators.retain(|g| g.id != *id);
                        if app.edit_generator == Some(*id) { app.edit_generator = None; }
                    }
                    Pick::Preset(id) => {
                        app.library.objects.retain(|p| p.id != *id);
                        for f in &mut app.library.asset_folders { f.presets.retain(|p| p != id); }
                        if app.edit_object == Some(*id) { app.edit_object = None; }
                        if app.place.preset == Some(*id) { app.place.preset = None; }
                    }
                    Pick::Forest(n) => crate::library_ui::remove_forest_preset(app, n),
                    Pick::Prefab(id) => {
                        app.library.prefabs.retain(|p| p.id != *id);
                        if app.edit_prefab == Some(*id) { app.edit_prefab = None; }
                        if app.place.prefab == Some(*id) { app.place.prefab = None; }
                    }
                    _ => {}
                }
                // Its shortcuts in the user's folders go with it.
                if let Some(l) = pick_link(app, &pick) { app.library.forget_link(&l); }
                app.browser.selected.retain(|p| *p != pick);
                if let Pick::Biome(i) = pick {
                    if let Some(own) = i.checked_sub(dz_core::biomes::built_in_biomes().len()).filter(|k| *k < app.library.biomes.len()) {
                        let removed = app.library.biomes.remove(own);
                        app.library.homes.remove(&format!("biome:{}", removed.name));
                    }
                    // Those after it moved up.
                    app.browser.selected.retain(|p| !matches!(p, Pick::Biome(_)));
                }
                app.lib_dirty = true;
            }
            Act::IntoPreset(id, models) => {
                if let Some(p) = app.library.objects.iter_mut().find(|p| p.id == id) {
                    for m in models {
                        if !p.items.iter().any(|i| i.0 == m) { p.items.push((m, 1.0)); }
                    }
                    app.lib_dirty = true;
                }
            }
            Act::NewGenerator(from) => {
                if let Some(b) = app.built_in.iter().find(|g| g.id == from).cloned() {
                    let id = dz_core::library::new_id();
                    let folder = if let Source::LibFolder(f) = &app.browser.source { f.clone() } else { String::new() };
                    let folder = app.library.library_home(&folder, LibraryItem::Generator).to_string();
                    let shown = library_source(if folder.is_empty() { GENERATORS_ROOT } else { &folder });
                    app.library.generators.push(dz_core::library::GeneratorPreset { id, name: t(b.kind.type_name()), folder, kind: b.kind });
                    app.edit_generator = Some(id);
                    app.edit_object = None;
                    app.edit_forest = None;
                    app.selected_generator = None;
                    app.browser.go(shown);
                    app.browser.selected = vec![Pick::Generator(id)];
                    app.lib_dirty = true;
                }
            }
            Act::NewPreset => {
                let id = dz_core::library::new_id();
                let items = app.browser.models().into_iter().chain(app.place.model.clone()).take(64).map(|m| (m, 1.0)).collect::<Vec<_>>();
                let mut seen = std::collections::HashSet::new();
                let items = items.into_iter().filter(|i| seen.insert(i.0.clone())).collect();
                let folder = if let Source::LibFolder(f) = &app.browser.source { app.library.library_home(f, LibraryItem::Preset).to_string() } else { String::new() };
                app.library.objects.push(dz_core::library::ObjectPreset { id, name: t("New preset"), folder, items, scale_min: 1.0, scale_max: 1.0, random_yaw: true, align: false });
                if let Source::Folder(f) = &app.browser.source {
                    if !f.is_empty() { let f = f.clone(); app.library.add_to_folder(&f, &[], &[id]); }
                }
                app.edit_object = Some(id);
                app.edit_generator = None;
                app.edit_forest = None;
                app.browser.selected = vec![Pick::Preset(id)];
                app.lib_dirty = true;
            }
            Act::NewTemplateLibrary(models) => {
                let start = app.browser.templates.files.first().and_then(|f| f.parent()).map(|d| d.to_path_buf())
                    .or_else(|| app.doc.as_ref().and_then(|d| d.world.road_project.as_ref()).and_then(|p| p.parent()).map(|d| d.join("TemplateLibs")));
                let mut dialog = rfd::FileDialog::new().set_title(t("New template library")).add_filter("Terrain Builder", &["tml"]).set_file_name("New_Templates.tml");
                if let Some(d) = start.filter(|d| d.is_dir()) { dialog = dialog.set_directory(d); }
                let Some(mut path) = dialog.save_file() else { continue };
                if path.extension().is_none() { path.set_extension("tml"); }
                if path.exists() {
                    app.warn(t("A file of that name is already there; choose another name or load it."));
                    continue;
                }
                let name = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if let Err(e) = dz_core::fsutil::atomic_write(&path, dz_core::tv4l::new_library(&name).as_bytes()) {
                    app.error(format!("{e:#}"));
                    continue;
                }
                // The libraries shown so far, found next to the Terrain Builder project, stay too.
                let shown = app.browser.templates.files.clone();
                if let Some(d) = app.doc.as_mut() {
                    for f in shown.into_iter().chain([path.clone()]) {
                        if !d.world.template_libraries.contains(&f) { d.world.template_libraries.push(f); }
                    }
                    d.history.revision += 1;
                }
                refresh_templates(app);
                let at = app.browser.templates.files.iter().position(|f| *f == path);
                app.browser.go(Source::Templates(at));
                match at {
                    Some(i) if !models.is_empty() => change_templates(app, i, &models, true),
                    _ => app.status = tf("Template library {0} made", &[&name]),
                }
            }
            Act::AddTemplates(i, models) => change_templates(app, i, &models, true),
            Act::RemoveTemplates(i, models) => {
                change_templates(app, i, &models, false);
                app.browser.selected.clear();
            }
            Act::LoadTemplates => {
                if let Some(dir) = rfd::FileDialog::new().set_title(t("Folder with Terrain Builder template libraries")).pick_folder() {
                    let found = dz_core::tv4l::libraries_in(&dir);
                    if found.is_empty() {
                        app.warn(t("No template libraries (.tml) in that folder"));
                    } else if let Some(d) = app.doc.as_mut() {
                        for f in found {
                            if !d.world.template_libraries.contains(&f) { d.world.template_libraries.push(f); }
                        }
                        d.world.template_libraries.sort();
                        d.history.revision += 1;
                        app.browser.go(Source::Templates(None));
                    }
                }
            }
            Act::LootPoints(m) => crate::loot_proto_ui::open(app, m),
        }
    }
}

/// Reads the template libraries of the project again.
fn refresh_templates(app: &mut App) {
    app.browser.templates.key = app.doc.as_ref().map(|d| (d.world.template_libraries.clone(), d.world.road_project.clone()));
    app.browser.templates.files.clear();
    let files = project_templates(app);
    app.browser.templates.update(files);
}

/// Adds templates of models to library `i` of the project, or takes them out of it, in its file.
fn change_templates(app: &mut App, i: usize, models: &[String], add: bool) {
    let Some(path) = app.browser.templates.files.get(i).cloned() else { return };
    let text = match std::fs::read(&path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => {
            app.error(format!("{}: {e}", path.display()));
            return;
        }
    };
    let name = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (text, n) = if add {
        // Template ids are shared by every library of the project, so new ones must not repeat any.
        let mut taken: std::collections::HashSet<u32> = dz_core::tv4l::read_libraries(&app.browser.templates.files).into_keys().collect();
        let items: Vec<dz_core::tv4l::NewTemplate> = models.iter().map(|m| {
            let info = app.db.get(m);
            dz_core::tv4l::NewTemplate { file: m.clone(), bounds: info.known.then_some((info.min, info.max, info.center)) }
        }).collect();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        dz_core::tv4l::add_templates(&text, &items, &mut taken, now)
    } else {
        dz_core::tv4l::remove_templates(&text, models)
    };
    if n == 0 {
        app.status = if add { tf("The models are already in {0}", &[&name]) } else { String::new() };
        return;
    }
    if let Err(e) = dz_core::fsutil::atomic_write(&path, text.as_bytes()) {
        app.error(format!("{e:#}"));
        return;
    }
    refresh_templates(app);
    app.info(if add { tf("{0} templates added to {1}", &[&n.to_string(), &name]) } else { tf("{0} templates taken out of {1}", &[&n.to_string(), &name]) });
}

/// Clears the active item to place when the browser selection is emptied.
fn clear_place(app: &mut App) {
    app.place.model = None;
    app.place.pool.clear();
    app.place.preset = None;
    app.place.prefab = None;
}

/// A plain click: what it stands for becomes the thing to place.
fn activate(app: &mut App, pick: &Pick, single: bool) {
    let models = app.browser.models();
    match pick {
        Pick::Model(m) => {
            app.place.model = Some(m.clone());
            app.place.preset = None;
            app.place.prefab = None;
            app.place.pool = if models.len() > 1 { models } else { Vec::new() };
            if single && app.mode == Mode::Select { app.mode = Mode::Place; }
        }
        Pick::Preset(id) => {
            app.place.preset = Some(*id);
            app.place.prefab = None;
            if single && app.mode == Mode::Select { app.mode = Mode::Place; }
        }
        Pick::Prefab(id) => {
            app.place.prefab = Some(*id);
            app.place.preset = None;
            app.edit_object = None;
            app.edit_generator = None;
            app.edit_forest = None;
            app.edit_prefab = Some(*id);
            app.leave_world_details();
            if single && app.mode == Mode::Select { app.mode = Mode::Place; }
        }
        Pick::Road(f) => {
            app.line.family = f.clone();
            app.line.action = LineAction::Road;
            if single { app.mode = Mode::Lines; }
        }
        // A forest is planted by the brush of the Forest tab.
        Pick::Forest(n) => {
            if app.mode == Mode::Forest || single {
                crate::library_ui::use_forest(app, n);
            }
            if single && matches!(app.mode, Mode::Select | Mode::Place) { app.mode = Mode::Forest; }
        }
        Pick::Generator(_) | Pick::Biome(_) | Pick::Modifier(_) | Pick::Bridge(_) => {}
    }
}

/// A double click opens a preset or generator for editing; built-in ones are added to the project.
fn open(app: &mut App, pick: &Pick) {
    let clear = |app: &mut App| {
        app.edit_object = None;
        app.edit_generator = None;
        app.edit_forest = None;
        app.edit_biome = None;
        app.edit_prefab = None;
        app.leave_world_details();
    };
    match pick {
        Pick::Preset(id) => { clear(app); app.edit_object = Some(*id); }
        Pick::Generator(id) => { clear(app); app.edit_generator = Some(*id); }
        Pick::Forest(n) => { clear(app); app.edit_forest = Some(n.clone()); }
        Pick::Biome(i) => {
            if let Some(k) = i.checked_sub(dz_core::biomes::built_in_biomes().len()) {
                if let Some(b) = app.library.biomes.get(k).cloned() {
                    clear(app);
                    app.edit_biome = Some(b.name);
                }
            } else {
                crate::library_ui::biomes_ui::add(app, *i, None);
            }
        }
        Pick::Road(f) => { app.line.family = f.clone(); app.dialog = Dialog::RoadCatalog; }
        Pick::Prefab(id) => { clear(app); app.edit_prefab = Some(*id); }
        Pick::Bridge(k) => {
            if let Some(file) = dz_core::road_net::kit::name_in(k) { crate::kits_ui::open_window(app, Some(file), "bridge"); }
        }
        Pick::Model(_) | Pick::Modifier(_) => {}
    }
}

fn duplicate(app: &mut App, pick: &Pick) {
    match pick {
        Pick::Generator(id) => {
            if let Some(g) = generator(app, *id).cloned() {
                let new = dz_core::library::new_id();
                let name = format!("{} 2", if g.folder == BUILT_IN { t(&g.name) } else { g.name.clone() });
                app.library.generators.push(dz_core::library::GeneratorPreset { id: new, name, folder: if g.folder == BUILT_IN { String::new() } else { g.folder }, kind: g.kind });
                app.edit_generator = Some(new);
                app.edit_object = None;
                app.edit_forest = None;
                app.browser.selected = vec![Pick::Generator(new)];
                app.lib_dirty = true;
            }
        }
        Pick::Forest(n) => crate::library_ui::duplicate_forest_preset(app, n),
        Pick::Preset(id) => crate::library_ui::duplicate_object_preset(app, *id),
        Pick::Prefab(id) => {
            if let Some(mut p) = app.prefab(*id).cloned() {
                let base = app.prefab_name(&p);
                if p.is_built_in() { p.folder.clear(); }
                p.id = dz_core::library::new_id();
                p.name = format!("{base} 2");
                let new = p.id;
                app.library.prefabs.push(p);
                app.edit_prefab = Some(new);
                app.browser.selected = vec![Pick::Prefab(new)];
                app.lib_dirty = true;
            }
        }
        Pick::Biome(i) => {
            if let Some(mut b) = dz_core::biomes::get(&app.library.biomes, *i).cloned() {
                let built_in_len = dz_core::biomes::built_in_biomes().len();
                let old_home = i.checked_sub(built_in_len)
                    .and_then(|k| app.library.biomes.get(k))
                    .map(|orig| app.library.home(&format!("biome:{}", orig.name)).to_string())
                    .filter(|h| !h.is_empty());
                let base = crate::library_ui::biomes_ui::name_of(&b);
                let mut name = format!("{base} 2");
                let mut n = 3usize;
                while dz_core::biomes::all(&app.library.biomes).any(|x| x.name == name) {
                    name = format!("{base} {n}");
                    n += 1;
                }
                b.name = name.clone();
                app.library.biomes.push(b);
                if let Some(h) = old_home {
                    app.library.move_homes_to_library_folder(&h, &[format!("biome:{name}")]);
                }
                let idx = built_in_len + app.library.biomes.len() - 1;
                app.edit_object = None;
                app.edit_generator = None;
                app.edit_forest = None;
                app.edit_prefab = None;
                app.leave_world_details();
                app.edit_biome = Some(name);
                app.browser.selected = vec![Pick::Biome(idx)];
                app.lib_dirty = true;
            }
        }
        _ => {}
    }
}

fn info_rows(ui: &mut egui::Ui, rows: &[(String, String)]) {
    for (k, v) in rows {
        ui.horizontal_wrapped(|ui| {
            ui.weak(k);
            ui.label(v);
        });
    }
}

/// The big turning view of a model.
fn preview(app: &mut App, ui: &mut egui::Ui, model: &str) {
    let db = app.db.clone();
    let under = app.thumbs.get(model).map(|t| t.id());
    app.browser.preview.view(ui, model, &db, under);
}

impl Preview3d {
    /// Shows `mesh` as the model `key`: something made in the editor, not a file.
    pub fn show_mesh(&mut self, key: &str, mesh: Arc<forest_core::model3d::ModelMesh>) {
        *self.mesh.lock().unwrap() = Some((key.to_string(), mesh));
        if self.shown.as_ref().is_some_and(|s| s.0 == key) {
            self.shown = None;
        }
    }

    /// Shows `mesh` as the model `key`, unless it is already.
    pub fn show_mesh_once(&mut self, key: &str, mesh: Arc<forest_core::model3d::ModelMesh>) {
        if self.mesh.lock().unwrap().as_ref().is_none_or(|m| m.0 != key) {
            self.show_mesh(key, mesh);
        }
    }

    /// The view of model `key`, turned by dragging it; `under` is shown while it is made.
    pub fn view(&mut self, ui: &mut egui::Ui, key: &str, db: &dz_core::model_info::ModelDb, under: Option<egui::TextureId>) {
        let ctx = ui.ctx().clone();
        let p = self;
        p.poll(&ctx, db);
        p.request(key, &ctx, db);
        let w = ui.available_width().clamp(120.0, PREVIEW as f32);
        let (rect, resp) = ui.allocate_exact_size(vec2(w, w), egui::Sense::click_and_drag());
        ui.painter().rect_filled(rect, 4.0, theme::pal().tile);
        if resp.dragged() {
            let d = resp.drag_delta();
            p.yaw = (p.yaw - d.x * 0.6).rem_euclid(360.0);
            p.pitch = (p.pitch + d.y * 0.4).clamp(-10.0, 89.0);
        }
        if resp.double_clicked() {
            (p.yaw, p.pitch) = (35.0, 12.0);
        }
        let showing = p.shown.as_ref().is_some_and(|s| s.0 == key);
        match (&p.texture, showing) {
            (Some(tex), true) if p.failed.as_deref() != Some(key) => {
                ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            _ if p.failed.as_deref() == Some(key) => {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t("The model could not be read"), egui::FontId::proportional(12.0), theme::pal().text_dim);
            }
            _ => {
                if let Some(tex) = under {
                    ui.painter().image(tex, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::from_white_alpha(140));
                }
                ui.put(Rect::from_center_size(rect.center(), vec2(24.0, 24.0)), egui::Spinner::new());
            }
        }
        if p.busy { ctx.request_repaint(); }
        let _ = resp.on_hover_text(t("Drag to turn the model, double-click to reset the view."));
    }
}

fn model_details(app: &mut App, ui: &mut egui::Ui, m: &str, layers: &[SurfaceLayer], acts: &mut Vec<Act>) {
    preview(app, ui, m);
    ui.add_space(4.0);
    ui.strong(m.rsplit('\\').next().unwrap_or(m).trim_end_matches(".p3d"));
    ui.add(egui::Label::new(egui::RichText::new(m).small().weak()).wrap());
    let info = app.db.get(m);
    let mut rows = Vec::new();
    if info.known {
        let (w, d, h) = (info.max[0] - info.min[0], info.max[2] - info.min[2], info.max[1] - info.min[1]);
        rows.push((t("Size"), format!("{w:.1} × {d:.1} × {h:.1} m")));
    }
    rows.push((t("Kind"), if crate::viewport::is_plant(m) { t("Tree or bush") } else { t("Object") }));
    let folders: Vec<String> = app.library.asset_folders.iter().filter(|f| f.models.iter().any(|x| x == &dz_core::library::model_key(m))).map(|f| user_folder_label(&f.name)).collect();
    if !folders.is_empty() { rows.push((t("In folders"), folders.join(", "))); }
    info_rows(ui, &rows);
    surface_row(app, ui, &[m.to_string()], layers, acts);
    ui.horizontal_wrapped(|ui| {
        if ui.button(t("Place")).clicked() { app.place.model = Some(m.to_string()); app.place.preset = None; app.place.pool.clear(); app.mode = Mode::Place; }
        if ui.button(t("Show in its folder")).clicked() { acts.push(Act::Go(Source::Drive(m.rsplit_once('\\').map_or("", |x| x.0).to_string()))); }
        ui.menu_button(t("Add to folder"), |ui| folder_menu(ui, &folder_names(app), &[m.to_string()], &[], &[], acts));
    });
}

fn surface_row(app: &App, ui: &mut egui::Ui, models: &[String], layers: &[SurfaceLayer], acts: &mut Vec<Act>) {
    let current: Vec<Option<&str>> = models.iter().map(|m| app.library.surface_of(m)).collect();
    let key = |s: Option<&str>| s.map(|s| find_surface(layers, s).map_or_else(|| s.to_ascii_lowercase(), |i| i.to_string()));
    let same = current.windows(2).all(|w| key(w[0]) == key(w[1]));
    // Trees of a forest without one of their own have the floor of their kind.
    let auto: Vec<Option<String>> = models.iter().map(|m| dz_core::plant_ground::floor_of(m).map(|s| match dz_core::biomes::match_layer(layers, &s, &[], false) {
        Some(i) => layers[i].name.clone(),
        None => tf("{0} (not in this project)", &[&dz_core::world::surface_file(&s.material)]),
    })).collect();
    let shown = match (same, current.first().copied().flatten()) {
        (false, _) => t("(several)"),
        (true, Some(s)) => surface_label(layers, s),
        (true, None) => match auto.first().cloned().flatten() {
            Some(a) if auto.iter().all(|x| x.as_ref() == Some(&a)) => tf("{0} (automatic)", &[&a]),
            _ => t("(none)"),
        },
    };
    theme::row(ui, &t("Surface under it"), |ui| {
        ui.menu_button(shown, |ui| {
            let plants = models.iter().any(|m| dz_core::plant_ground::kind_floor(m).is_some());
            match surface_menu(ui, layers, if same { current.first().copied().flatten() } else { None }, plants) {
                Some(SurfacePick::Layer(s)) => acts.push(Act::Surface(models.to_vec(), s)),
                Some(SurfacePick::ByKind) => acts.push(Act::PlantFloors(models.to_vec())),
                None => {}
            }
        }).response.on_hover_text(t("The mask colour painted under the model, by trees as their forest ground and by the tool that paints under objects."));
    });
}

/// Small pictures of models, which pick the one shown in the preview.
fn model_strip(app: &mut App, ui: &mut egui::Ui, models: &[(String, Option<f32>)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for (m, weight) in models.iter().take(60) {
            let (rect, resp) = ui.allocate_exact_size(vec2(54.0, 54.0), egui::Sense::click());
            let chosen = app.browser.preview_item.as_deref() == Some(m.as_str());
            ui.painter().rect_filled(rect, 3.0, if chosen { theme::pal().accent_soft } else { theme::pal().tile });
            if let Some(tex) = app.thumbs.get(m) {
                ui.painter().image(tex.id(), rect.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            if let Some(w) = weight {
                ui.painter().text(rect.right_bottom() - vec2(3.0, 2.0), egui::Align2::RIGHT_BOTTOM, format!("{w:.0}"), egui::FontId::proportional(10.0), theme::pal().text_bright);
            }
            let name = m.rsplit('\\').next().unwrap_or(m).trim_end_matches(".p3d");
            if resp.on_hover_text(name).clicked() { app.browser.preview_item = Some(m.clone()); }
        }
    });
}

fn details(app: &mut App, ui: &mut egui::Ui, layers: &[SurfaceLayer], acts: &mut Vec<Act>) {
    let selected = app.browser.selected.clone();
    match selected.as_slice() {
        [] => {
            ui.add_space(8.0);
            ui.weak(t("Select models or presets to see them here. Ctrl and Shift select several; drag them onto the map to place them all."));
        }
        [Pick::Model(m)] => model_details(app, ui, m, layers, acts),
        [Pick::Bridge(k)] => crate::kits_ui::details(app, ui, k),
        [one] => {
            let models = models_of(app, one);
            let locked = is_locked(app, one);
            let shown = app.browser.preview_item.clone().filter(|m| models.contains(m)).or_else(|| models.first().cloned());
            if let Some(m) = &shown { preview(app, ui, m); } else {
                let look = look_of(app, ui.ctx(), one, layers);
                let w = ui.available_width().clamp(120.0, 200.0);
                let (rect, _) = ui.allocate_exact_size(vec2(w, w * 0.6), egui::Sense::hover());
                draw_tile(ui, rect, w * 0.6 - 30.0, &Look { name: String::new(), ..look }, false, false, false);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if locked { lock_icon(ui.painter(), ui.cursor().min + vec2(0.0, 2.0), 13.0); ui.add_space(16.0); }
                ui.strong(name_of(app, one));
            });
            let mut rows = Vec::new();
            match one {
                Pick::Preset(id) => {
                    if let Some(p) = app.object_preset(*id) {
                        rows.push((t("Kind"), t("Object preset")));
                        rows.push((t("Scale"), format!("{:.2} – {:.2}", p.scale_min, p.scale_max)));
                        rows.push((t("Random rotation"), if p.random_yaw { t("Yes") } else { t("No") }));
                        let items: Vec<(String, Option<f32>)> = p.items.iter().map(|i| (dz_core::objects::ObjectStore::normalize_path(&i.0), Some(i.1))).collect();
                        info_rows(ui, &rows);
                        ui.label(tf("{0} models", &[&items.len().to_string()]));
                        model_strip(app, ui, &items);
                        let paths: Vec<String> = items.into_iter().map(|i| i.0).collect();
                        if !paths.is_empty() { surface_row(app, ui, &paths, layers, acts); }
                    }
                }
                Pick::Forest(n) => {
                    rows.push((t("Kind"), t("Forest preset")));
                    info_rows(ui, &rows);
                    let items: Vec<(String, Option<f32>)> = models.iter().map(|m| (m.clone(), None)).collect();
                    ui.label(tf("{0} models", &[&items.len().to_string()]));
                    model_strip(app, ui, &items);
                    let _ = n;
                }
                Pick::Biome(i) => {
                    if let Some(b) = dz_core::biomes::get(&app.library.biomes, *i) {
                        rows.push((t("Kind"), t("Biome")));
                        rows.push((t("Temperature °C"), format!("{:.0} – {:.0}", b.temperature[0], b.temperature[1])));
                        rows.push((t("Forests"), b.forests.iter().map(|f| t(&f.name)).collect::<Vec<_>>().join(", ")));
                        info_rows(ui, &rows);
                        ui.weak(crate::library_ui::biomes_ui::summary_of(b));
                        if let Some(doc) = &app.doc {
                            let m = dz_core::biomes::build_rules(&doc.world, b);
                            if !m.missing.is_empty() {
                                let skipped = m.missing.iter().map(|r| t(&r.role)).collect::<Vec<_>>().join(", ");
                                ui.weak(tf("No matching layer for: {0}", &[&skipped]));
                            }
                        }
                        ui.weak(t("Drop it on a shape to give the shape this biome, or on the map for all of it."));
                    }
                }
                Pick::Road(_) => {
                    rows.push((t("Kind"), t("Road type")));
                    info_rows(ui, &rows);
                }
                Pick::Generator(id) => {
                    if let Some(g) = generator(app, *id) {
                        rows.push((t("Kind"), t(g.kind.type_name())));
                        if g.folder != BUILT_IN && !g.folder.is_empty() { rows.push((t("Folder"), g.folder.clone())); }
                    }
                    info_rows(ui, &rows);
                    ui.weak(t("Drop it on the map or on a shape to add it to the project."));
                }
                Pick::Modifier(i) => {
                    let m = &MODIFIERS[*i];
                    rows.push((t("Kind"), t("Terrain modifier")));
                    rows.push((t("Blend"), format!("{:.0} m", m.falloff)));
                    info_rows(ui, &rows);
                    ui.weak(t("Drop it on the map to add a terrain modifier there."));
                }
                Pick::Prefab(id) => {
                    if let Some(p) = app.prefab(*id) {
                        rows.push((t("Kind"), t("Prefab")));
                        rows.push((t("Objects"), p.items.len().to_string()));
                        info_rows(ui, &rows);
                        let items: Vec<(String, Option<f32>)> = models.iter().map(|m| (m.clone(), None)).collect();
                        model_strip(app, ui, &items);
                        ui.weak(t("Click on the map to place it; it can also be dragged onto the map."));
                    }
                }
                Pick::Model(_) | Pick::Bridge(_) => {}
            }
            if locked { locked_note(ui); }
            ui.horizontal_wrapped(|ui| {
                match one {
                    Pick::Preset(_) => {
                        if ui.button(t("Place")).clicked() { activate(app, one, true); app.mode = Mode::Place; }
                        if ui.button(t("Edit")).clicked() { open(app, one); }
                    }
                    Pick::Generator(id) => {
                        if ui.button(t("Add to the project")).clicked() { crate::library_ui::add_instance(app, *id, None); }
                        if ui.button(if locked { t("Edit a copy") } else { t("Edit") }).clicked() { if locked { duplicate(app, one) } else { open(app, one) } }
                    }
                    Pick::Forest(n) => {
                        if ui.button(t("Add to the project")).clicked() { crate::library_ui::add_forest(app, n, None); }
                        if ui.button(if locked { t("Edit a copy") } else { t("Edit") }).clicked() { if locked { duplicate(app, one) } else { open(app, one) } }
                    }
                    Pick::Biome(i) => {
                        let locked = *i < dz_core::biomes::built_in_biomes().len();
                        if ui.button(t("Add to the project")).clicked() { crate::library_ui::biomes_ui::add(app, *i, None); }
                        if ui.button(if locked { t("Edit a copy") } else { t("Edit") }).clicked() {
                            if locked { duplicate(app, one); } else { open(app, one); }
                        }
                        if ui.button(t("Duplicate")).clicked() { duplicate(app, one); }
                    }
                    Pick::Prefab(id) => {
                        if ui.button(t("Place")).clicked() { activate(app, one, true); app.mode = Mode::Place; }
                        if ui.button(t("Edit")).clicked() { open(app, one); }
                        event_group_menu(ui, app, *id, acts);
                    }
                    Pick::Road(_) => {
                        if ui.button(t("Draw the road")).clicked() { activate(app, one, true); }
                        if ui.button(t("Road catalog...")).clicked() { open(app, one); }
                    }
                    _ => {}
                }
                let (models, presets, links) = split_picks(app, std::slice::from_ref(one));
                ui.menu_button(t("Add to folder"), |ui| folder_menu(ui, &folder_names(app), &models, &presets, &links, acts));
            });
        }
        many => {
            let models = app.browser.models();
            let presets = app.browser.presets();
            ui.strong(tf("{0} selected", &[&many.len().to_string()]));
            ui.weak(tf("{0} models, {1} other", &[&models.len().to_string(), &(many.len() - models.len()).to_string()]));
            let shown = app.browser.preview_item.clone().filter(|m| models.contains(m));
            if let Some(m) = shown { preview(app, ui, &m); }
            let strip: Vec<(String, Option<f32>)> = models.iter().map(|m| (m.clone(), None)).collect();
            model_strip(app, ui, &strip);
            ui.add_space(4.0);
            if !models.is_empty() { surface_row(app, ui, &models, layers, acts); }
            let folders = folder_names(app);
            let links: Vec<String> = many.iter().filter_map(|p| pick_link(app, p)).collect();
            ui.horizontal_wrapped(|ui| {
                ui.menu_button(t("Add to folder"), |ui| folder_menu(ui, &folders, &models, &presets, &links, acts));
                if models.len() > 1 && ui.button(t("Make a preset of them")).clicked() { acts.push(Act::MakePreset(models.clone())); }
                if !models.is_empty() && app.doc.is_some() {
                    let names: Vec<String> = app.browser.templates.libraries.iter().map(|l| l.0.clone()).collect();
                    ui.menu_button(t("Add to template library"), |ui| template_menu(ui, &names, &models, acts));
                }
                if ui.button(t("Clear the selection")).clicked() { acts.push(Act::Clear); }
            });
            ui.weak(t("Drag them onto the map to place them all side by side. In place mode a click places one of the selected models at random."));
        }
    }
}

/// Draws what is being dragged next to the cursor, until it is dropped.
pub fn drag_ghost(app: &mut App, ctx: &egui::Context) {
    if !egui::DragAndDrop::has_any_payload(ctx) {
        app.browser.ghost = None;
        app.browser.drag_from = None;
        return;
    }
    let hint = app.browser.drop_hint.take();
    let (Some((images, text, color, letter)), Some(p)) = (app.browser.ghost.as_ref(), ctx.pointer_latest_pos()) else { return };
    egui::Area::new(egui::Id::new("asset_drag_ghost")).fixed_pos(p + vec2(16.0, 12.0)).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                const SIDE: f32 = 56.0;
                let n = images.len().max(1);
                // Several pictures lie over each other like a fanned stack.
                let (rect, _) = ui.allocate_exact_size(vec2(SIDE + (n - 1) as f32 * 10.0, SIDE + (n - 1) as f32 * 6.0), egui::Sense::hover());
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                if images.is_empty() {
                    let r = Rect::from_min_size(rect.min, vec2(SIDE, SIDE));
                    ui.painter().rect_filled(r, 3.0, *color);
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *letter, egui::FontId::proportional(24.0), Color32::WHITE);
                }
                for (k, img) in images.iter().enumerate().rev() {
                    let r = Rect::from_min_size(rect.min + vec2(k as f32 * 10.0, k as f32 * 6.0), vec2(SIDE, SIDE));
                    ui.painter().rect_filled(r, 3.0, theme::pal().tile);
                    ui.painter().image(*img, r, uv, Color32::WHITE);
                    ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0f32, theme::pal().outline), egui::StrokeKind::Inside);
                }
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(text).strong());
                    match &hint {
                        Some(Ok(h)) => { ui.label(egui::RichText::new(format!("{} {h}", crate::icons::ARROW_DOWN)).color(theme::pal().link)); }
                        Some(Err(e)) => { ui.label(egui::RichText::new(format!("{} {e}", crate::icons::PROHIBIT)).color(theme::pal().danger)); }
                        None => {}
                    }
                });
            });
        });
    });
}

/// What is being dragged, as the browser's picks.
pub fn dragged_picks(ctx: &egui::Context) -> Vec<Pick> {
    if let Some(d) = egui::DragAndDrop::payload::<Dragged>(ctx) {
        return d.0.clone();
    }
    if let Some(m) = egui::DragAndDrop::payload::<String>(ctx) {
        return vec![Pick::Model((*m).clone())];
    }
    match egui::DragAndDrop::payload::<LibDrag>(ctx).map(|d| (*d).clone()) {
        Some(LibDrag::ObjectPreset(id)) => vec![Pick::Preset(id)],
        Some(LibDrag::Generator(id)) => vec![Pick::Generator(id)],
        Some(LibDrag::ForestPreset(n)) => vec![Pick::Forest(n)],
        Some(LibDrag::SurfaceBiome(i)) => vec![Pick::Biome(i)],
        Some(LibDrag::Prefab(id)) => vec![Pick::Prefab(id)],
        None => Vec::new(),
    }
}

/// Where the models of a drop stand round its point: (model, x offset, z offset).
pub fn drop_layout(app: &App, models: &[(String, f32)]) -> Vec<(String, f32, f32)> {
    if models.is_empty() {
        return Vec::new();
    }
    let cell = models.iter().map(|(m, scale)| { let i = app.db.get(m); let (hx, hz) = if i.known { i.footprint() } else { (2.0, 2.0) }; hx.max(hz) * 2.0 * scale.max(1.0) }).fold(1.0f32, f32::max) + 1.0;
    let columns = (models.len() as f32).sqrt().ceil() as usize;
    let rows = models.len().div_ceil(columns);
    models.iter().enumerate().map(|(k, (m, _))| {
        let (c, r) = (k % columns, k / columns);
        (m.clone(), (c as f32 - (columns - 1) as f32 * 0.5) * cell, -(r as f32 - (rows - 1) as f32 * 0.5) * cell)
    }).collect()
}

/// The outline of what is dragged over the map, where it would land.
pub fn drop_preview(app: &App, painter: &egui::Painter, v: &crate::camera::View, at: [f32; 3]) {
    let picks = dragged_picks(painter.ctx());
    let Some(d) = &app.doc else { return };
    let h = &d.world.height;
    let color = theme::pal().link;
    let line = |a: [f32; 3], b: [f32; 3], w: f32| {
        if let (Some(p), Some(q)) = (v.project(a), v.project(b)) {
            painter.line_segment([p, q], Stroke::new(w, color));
        }
    };
    let ring = |x: f32, z: f32, r: f32| {
        let pts: Vec<egui::Pos2> = (0..=40).filter_map(|k| {
            let a = k as f32 / 40.0 * std::f32::consts::TAU;
            let (px, pz) = (x + a.cos() * r, z + a.sin() * r);
            v.project([px, h.sample(px, pz) + 0.2, pz])
        }).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.5f32, color)));
    };
    let has_3d = picks.iter().any(|p| matches!(p, Pick::Model(_) | Pick::Preset(_) | Pick::Prefab(_)));
    if !has_3d {
        // A mark at the point itself for non-model drops (modifiers, generators, forests).
        if let Some(c) = v.project([at[0], at[1] + 0.2, at[2]]) {
            painter.circle_stroke(c, 9.0, Stroke::new(2.0f32, color));
            painter.circle_filled(c, 2.5, color);
        }
    }
    for (k, p) in picks.iter().enumerate() {
        match p {
            Pick::Modifier(i) => {
                let tpl = &MODIFIERS[*i];
                let r = match tpl.shape() { ModShape::Circle { radius } => radius, ModShape::Rect { half_x, half_z } => half_x.max(half_z), ModShape::Stamp { size, .. } => size * 0.5, _ => 10.0 };
                let x = at[0] + k as f32 * 35.0;
                ring(x, at[2], r);
                ring(x, at[2], r + tpl.falloff);
            }
            Pick::Generator(_) | Pick::Forest(_) | Pick::Biome(_) => {
                ring(at[0], at[2], 12.0);
                line([at[0] - 16.0, at[1] + 0.2, at[2]], [at[0] + 16.0, at[1] + 0.2, at[2]], 1.5);
                line([at[0], at[1] + 0.2, at[2] - 16.0], [at[0], at[1] + 0.2, at[2] + 16.0], 1.5);
            }
            _ => {}
        }
    }
}

/// Places what was dragged out of the browser together, side by side round the point.
pub fn drop_many(app: &mut App, picks: &[Pick], x: f32, z: f32, surface_y: Option<f32>) {
    use dz_core::edit::Change;
    let mut placed: Vec<(String, (bool, bool, f32, f32))> = Vec::new();
    let defaults = (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max);
    let mut modifiers = Vec::new();
    for (k, p) in picks.iter().enumerate() {
        match p {
            Pick::Model(m) => placed.push((m.clone(), defaults)),
            Pick::Preset(id) => {
                if let Some(x) = crate::library_ui::pick_from_preset(app, *id, (k as u32 + 1).wrapping_mul(2654435761)) { placed.push(x); }
            }
            Pick::Modifier(i) => modifiers.push(*i),
            Pick::Prefab(id) => { app.place_prefab(*id, x, z); }
            Pick::Generator(id) => crate::library_ui::add_instance(app, *id, Some(crate::library_ui::Dropped { shape: None, route: None, at: [x, z] })),
            Pick::Forest(n) => crate::library_ui::add_forest(app, n, Some(crate::library_ui::Dropped { shape: None, route: None, at: [x, z] })),
            Pick::Biome(i) => crate::library_ui::biomes_ui::add(app, *i, Some(crate::library_ui::Dropped { shape: None, route: None, at: [x, z] })),
            Pick::Road(f) => {
                app.line.family = f.clone();
                app.line.action = LineAction::Road;
                app.mode = Mode::Lines;
            }
            Pick::Bridge(k) => {
                if crate::kits_ui::kind_of(app, k) == "sign" { crate::sign_ui::choose(app, crate::sign_ui::style_of(k)); } else if app.net.selected_edge.is_some() { crate::kits_ui::use_for_selected(app, k); } else { app.status = t("Select a generated road first."); }
            }
        }
    }
    if !placed.is_empty() {
        let layout = drop_layout(app, &placed.iter().map(|(m, s)| (m.clone(), s.3)).collect::<Vec<_>>());
        let mut change = Vec::new();
        let mut ids = Vec::new();
        for ((m, options), (_, dx, dz)) in placed.iter().zip(layout) {
            let (px, pz) = (x + dx, z + dz);
            (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max) = *options;
            if let Some((id, o)) = crate::viewport::insert_placed_at(app, m, px, pz, surface_y) {
                change.push((id, None, Some(o)));
                ids.push(id);
            }
        }
        (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max) = defaults;
        if let Some(doc) = &mut app.doc {
            if !change.is_empty() {
                doc.history.push(tf("Place {0} objects", &[&change.len().to_string()]), Change::Objects(change));
                doc.dirty.objects = true;
            }
        }
        if app.place.auto_pad && surface_y.is_none() { app.add_pads(&ids, app.place.pad_falloff); }
        app.selection = ids.into_iter().collect();
        app.selection_rev += 1;
    }
    for (k, i) in modifiers.iter().enumerate() {
        let tpl = &MODIFIERS[*i];
        let Some(doc) = app.doc.as_mut() else { return };
        let id = doc.world.new_modifier_id();
        let m = dz_core::world::TerrainModifier { id, name: t(tpl.name), enabled: true, x: x + k as f32 * 35.0, z, yaw: 0.0, shape: tpl.shape(), mode: tpl.mode, target: None, amount: tpl.amount, falloff: tpl.falloff, attached: None, follow: false };
        app.set_modifiers(&t("Add terrain modifier"), |list| list.push(m));
        app.select_one_modifier(id);
    }
}

/// Steps of the test script: `browser drive <path>`, `browser builtin|generators|presets|modifiers`
/// `browsersel <n>`, which selects the first n things shown, and `browseradd <folder>`.
pub fn script(app: &mut App, cmd: &str, arg: &str) {
    if cmd == "browseradd" {
        let (models, presets) = (app.browser.models(), app.browser.presets());
        app.library.add_to_folder(arg, &models, &presets);
        eprintln!("GENSTATS browseradd models={} presets={} assets={}", models.len(), presets.len(), app.assets.assets.len());
        app.browser.go(Source::Folder(arg.to_string()));
        return;
    }
    if cmd == "browserproxy" {
        // `0` shows the models in folders named proxy, `1` hides them.
        app.settings.library_hide_proxy = arg == "1";
        return;
    }
    if cmd == "browserlink" {
        // `<folder>|<shortcut>`: keeps a shortcut in a folder of the user ("" for the top).
        let (folder, link) = arg.split_once('|').unwrap_or(("", arg));
        app.library.add_links_to_folder(folder, &[link.to_string()]);
        eprintln!("GENSTATS browserlink {link:?} -> {:?}", link_source(app, link).map(|s| path_label(&s)).or_else(|| link_pick(app, link).map(|p| name_of(app, &p))));
        app.browser.go(Source::Folder(folder.to_string()));
        return;
    }
    if cmd == "browsertemplates" {
        if let Some(d) = app.doc.as_mut() { d.world.template_libraries = dz_core::tv4l::libraries_in(std::path::Path::new(arg)); }
        app.browser.go(Source::Templates(None));
        return;
    }
    if cmd == "browsertpladd" {
        let models = app.browser.models();
        change_templates(app, arg.parse().unwrap_or(0), &models, true);
        eprintln!("GENSTATS templates {:?}", app.browser.templates.libraries.iter().map(|l| (l.0.clone(), l.1.len())).collect::<Vec<_>>());
        return;
    }
    if cmd == "browserdrop" {
        let n: Vec<f32> = arg.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        let picks = app.browser.selected.clone();
        if n.len() >= 2 { drop_many(app, &picks, n[0], n[1], None); }
        return;
    }
    if cmd == "browsersel" {
        let tree = DriveTree::build(&app.assets);
        let n: usize = arg.parse().unwrap_or(1);
        let picks: Vec<Pick> = items_of(app, &app.browser.source.clone(), &tree).into_iter().filter_map(|i| if let Item::Asset(p) = i { Some(p) } else { None }).take(n).collect();
        if let Some(first) = picks.first().cloned() {
            app.browser.selected = picks;
            activate(app, &first, false);
        }
        return;
    }
    let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
    app.browser.go(match what {
        "drive" => Source::Drive(rest.to_string()),
        "folder" => Source::Folder(rest.to_string()),
        "generators" => Source::Group(Group::BuiltInGenerators),
        "presets" if !rest.is_empty() => Source::Category(Group::BuiltInPresets, rest.parse().unwrap_or(0)),
        "presets" => Source::Group(Group::BuiltInPresets),
        "modifiers" => Source::Group(Group::BuiltInModifiers),
        "library" => Source::Group(Group::LibraryPresets),
        "prefabs" => Source::Group(Group::LibraryPrefabs),
        "templates" => Source::Templates(rest.parse().ok()),
        _ => Source::Group(Group::BuiltIn),
    });
}

/// Edit, Duplicate and Delete of a generator, preset or prefab of the library; one that comes
/// with the program is edited as a copy and cannot be deleted.
/// The menu that makes a new kit of bridges, tunnels or tracks, with `model` as its main part,
/// or adds kits others made.
/// The menu of the styles of place-name signs.
fn sign_menu(ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    if ui.button(t("New sign style...")).clicked() { acts.push(Act::MakeKit("sign", None)); ui.close_menu(); }
    if ui.button(t("Import kits...")).on_hover_text(t("Adds kit files (.dzkit) others made to the library.")).clicked() { acts.push(Act::ImportKits); ui.close_menu(); }
}

fn make_kit_menu(ui: &mut egui::Ui, model: Option<&str>, acts: &mut Vec<Act>) {
    ui.menu_button(t("Make a kit"), |ui| {
        for (of, label) in [("bridge", t("Bridge...")), ("tunnel", t("Tunnel...")), ("track", t("Railway track...")), ("underground", t("Underground..."))] {
            if ui.button(label).clicked() { acts.push(Act::MakeKit(of, model.map(str::to_string))); ui.close_menu(); }
        }
    });
    if model.is_none() && ui.button(t("Import kits...")).on_hover_text(t("Adds kit files (.dzkit) others made to the library.")).clicked() {
        acts.push(Act::ImportKits);
        ui.close_menu();
    }
}

fn edit_menu(ui: &mut egui::Ui, pick: &Pick, locked: bool, acts: &mut Vec<Act>) {
    if matches!(pick, Pick::Generator(_) | Pick::Forest(_) | Pick::Preset(_) | Pick::Prefab(_) | Pick::Biome(_)) {
        if ui.button(if locked { t("Edit a copy") } else { t("Edit") }).clicked() { acts.push(if locked { Act::Duplicate(pick.clone()) } else { Act::Open(pick.clone()) }); ui.close_menu(); }
        if ui.button(t("Duplicate")).clicked() { acts.push(Act::Duplicate(pick.clone())); ui.close_menu(); }
    }
    if !locked && matches!(pick, Pick::Generator(_) | Pick::Forest(_) | Pick::Preset(_) | Pick::Prefab(_) | Pick::Biome(_)) && ui.button(t("Delete")).clicked() { acts.push(Act::Delete(pick.clone())); ui.close_menu(); }
    if locked { locked_note(ui); }
}

/// Forest presets in the Forest sidebar: compact list (default, matching Paint's layers list)
/// or 4-column tile grid, with search filtering, click-to-paint and drag-onto-shape.
pub fn forest_presets_view(app: &mut App, ui: &mut egui::Ui, filter: &str, grid: bool) -> usize {
    let own: Vec<String> = app.library.forest_presets.iter().map(|p| p.name.clone()).collect();
    let needle = filter.trim().to_ascii_lowercase();
    let picks: Vec<Pick> = own
        .iter()
        .cloned()
        .chain(dz_core::gen::forest_preset_names().into_iter().filter(|n| !own.contains(n)))
        .filter(|n| needle.is_empty() || n.to_ascii_lowercase().contains(&needle))
        .map(Pick::Forest)
        .collect();
    let shown = picks.len();
    let layers: Vec<SurfaceLayer> = app.doc.as_ref().map(|d| d.world.layers.clone()).unwrap_or_default();
    let pal = theme::pal();
    let mut acts = Vec::new();
    let mut chosen = None;

    egui::ScrollArea::vertical().id_salt("forest_presets_scroll").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
        if !grid {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (idx, pick) in picks.iter().enumerate() {
                let Pick::Forest(name) = pick else { continue };
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click_and_drag());
                if !ui.is_rect_visible(rect) { continue; }
                let look = look_of(app, ui.ctx(), pick, &layers);
                let selected = app.forest_tool.preset() == Some(name.as_str());
                let p = ui.painter();
                let bg = if selected {
                    pal.accent_soft
                } else if resp.hovered() {
                    pal.row_hover
                } else if idx % 2 == 1 {
                    pal.row_alt
                } else {
                    Color32::TRANSPARENT
                };
                if bg != Color32::TRANSPARENT {
                    p.rect_filled(rect, theme::round().widget as f32, bg);
                }
                if selected {
                    let bar = Rect::from_min_size(pos2(rect.left(), rect.top() + 4.0), vec2(3.0, rect.height() - 8.0));
                    p.rect_filled(bar, 1.5, pal.accent);
                }
                // 20x20 rounded preview thumbnail
                let thumb = Rect::from_min_size(pos2(rect.left() + 7.0, rect.center().y - 10.0), vec2(20.0, 20.0));
                if let Some(&tex) = look.images.first() {
                    p.image(tex, thumb, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                } else {
                    p.rect_filled(thumb, 3.0, look.color);
                }
                p.rect_stroke(thumb, 3.0, egui::Stroke::new(1.0f32, pal.border), egui::StrokeKind::Inside);

                // Right side: species count badge + optional lock icon
                let mut right_x = rect.right() - 6.0;
                if let Some(count) = look.count {
                    let col = if selected { pal.selected_note } else { pal.text_dim };
                    let g = p.layout_no_wrap(count.to_string(), egui::FontId::monospace(10.5), col);
                    right_x -= g.size().x;
                    p.galley(pos2(right_x, rect.center().y - g.size().y * 0.5), g, col);
                    right_x -= 6.0;
                }
                if look.locked {
                    let g = p.layout_no_wrap(crate::icons::LOCK_SIMPLE.to_string(), egui::FontId::proportional(11.0), pal.text_dim);
                    right_x -= g.size().x;
                    p.galley(pos2(right_x, rect.center().y - g.size().y * 0.5), g, pal.text_dim);
                    right_x -= 6.0;
                }
                let name_x = thumb.right() + 7.0;
                let avail = (right_x - name_x).max(24.0);
                let font = if selected { crate::icons::strong(12.5) } else { egui::FontId::proportional(12.5) };
                let col = if selected { pal.selected_text } else { pal.text_bright };
                let mut job = egui::text::LayoutJob::simple_singleline(look.name.clone(), font, col);
                job.wrap = egui::text::TextWrapping::truncate_at_width(avail);
                let g = p.layout_job(job);
                p.galley(pos2(name_x, rect.center().y - g.size().y * 0.5), g, col);

                let resp = resp.on_hover_text(&look.tooltip);
                if resp.double_clicked() { acts.push(Act::Open(pick.clone())); }
                else if resp.clicked() { chosen = Some(name.clone()); }
                resp.dnd_set_drag_payload(LibDrag::ForestPreset(name.clone()));
                if resp.drag_started() {
                    app.browser.ghost = Some((look.images.iter().take(1).copied().collect(), look.name.clone(), look.color, look.letter));
                }
                let locked = look.locked;
                resp.context_menu(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    edit_menu(ui, pick, locked, &mut acts);
                });
            }
        } else {
            let side = (app.settings.library_tile * 0.75).clamp(48.0, 84.0);
            let cell = vec2(side + 8.0, side + 26.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for pick in &picks {
                    let (rect, resp) = ui.allocate_exact_size(cell, egui::Sense::click_and_drag());
                    if !ui.is_rect_visible(rect) { continue; }
                    let Pick::Forest(name) = pick else { continue };
                    let look = look_of(app, ui.ctx(), pick, &layers);
                    let selected = app.forest_tool.preset() == Some(name.as_str());
                    draw_tile(ui, rect, side, &look, selected, resp.hovered(), false);
                    let resp = resp.on_hover_text(&look.tooltip);
                    if resp.double_clicked() { acts.push(Act::Open(pick.clone())); }
                    else if resp.clicked() { chosen = Some(name.clone()); }
                    resp.dnd_set_drag_payload(LibDrag::ForestPreset(name.clone()));
                    if resp.drag_started() {
                        app.browser.ghost = Some((look.images.iter().take(1).copied().collect(), look.name.clone(), look.color, look.letter));
                    }
                    let locked = look.locked;
                    resp.context_menu(|ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        edit_menu(ui, pick, locked, &mut acts);
                    });
                }
            });
        }
    });
    if let Some(n) = chosen { crate::library_ui::use_forest(app, &n); }
    apply(app, acts, &picks);
    shown
}

fn locked_note(ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        // A quiet padlock in the tree; the yellow one marks locked tiles.
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), egui::Sense::hover());
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, crate::icons::LOCK_SIMPLE, egui::FontId::proportional(11.0), theme::pal().text_dim);
        ui.weak(t("Built in: it cannot be changed, only duplicated."));
    });
}

/// For automated checks (`libdemo [folder]`): folders of the library with a generator and a
/// preset in them, and the browser showing `folder` of the library ("" for its top).
pub fn library_demo(app: &mut App, show: &str) {
    let gens = app.library.new_library_folder(GENERATORS_ROOT, "Roads");
    let mine = app.library.new_library_folder("", "Mine");
    app.library.new_library_folder(&mine, "Inner");
    if let Some(b) = app.built_in.first().cloned() {
        let id = dz_core::library::new_id();
        app.library.generators.push(dz_core::library::GeneratorPreset { id, name: "Demo road".into(), folder: String::new(), kind: b.kind });
        app.library.move_to_library_folder(&gens, &[id], &[]);
    }
    let id = dz_core::library::new_id();
    app.library.objects.push(dz_core::library::ObjectPreset { id, name: "Demo preset".into(), folder: String::new(), items: Vec::new(), scale_min: 1.0, scale_max: 1.0, random_yaw: true, align: false });
    app.library.move_to_library_folder(&mine, &[], &[id]);
    let to = match show {
        "gens" => Source::LibFolder(gens),
        "mine" => Source::LibFolder(mine),
        "generators" => Source::Group(Group::LibraryGenerators),
        "builtin" => Source::Group(Group::BuiltInGenerators),
        "lines" => Source::Category(Group::BuiltInGenerators, 3),
        "prefabs" => Source::Group(Group::LibraryPrefabs),
        "presets" => Source::Group(Group::LibraryPresets),
        _ => Source::Group(Group::Library),
    };
    app.browser.go(to);
}

/// Makes an event group laid out as a prefab, or adds the prefab to one, when the project has
/// a mission.
fn event_group_menu(ui: &mut egui::Ui, app: &App, prefab: u64, acts: &mut Vec<Act>) {
    let Some(m) = crate::mission_ui::mission(app) else { return };
    let groups = dz_core::mission::ce::event_group_names(m);
    ui.menu_button(crate::icons::with(crate::icons::LIGHTNING, &t("Event group (cfgeventgroups)")), |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        if ui.button(crate::icons::with(crate::icons::PLUS, &t("New group of the prefab"))).on_hover_text(t("The objects of the prefab as the objects of a static event such as a convoy, around its middle; place the spawns of the group with the Event spawn tool.")).clicked() {
            acts.push(Act::EventGroup(prefab));
            ui.close_menu();
        }
        if !groups.is_empty() {
            ui.separator();
            ui.weak(t("Add to a group"));
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for g in &groups {
                    if ui.button(g).clicked() {
                        acts.push(Act::AddToEventGroup(g.clone(), prefab));
                        ui.close_menu();
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod category_tests {
    use super::*;

    #[test]
    fn road_damage_zones_are_with_the_generators_that_fill_areas() {
        let all = dz_core::library::built_in_generators();
        let folder = |name: &str| categories(Group::BuiltInGenerators)[generator_category(&all.iter().find(|g| g.name == name).unwrap().kind)];
        for level in ["light", "medium", "heavy"] {
            assert_eq!(folder(&format!("Road damage zone: {level}")), "Objects in areas");
        }
        assert_eq!(folder("Wrecks and road decals"), "Objects along lines");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_of_the_built_in_presets_are_where_they_are_looked_for() {
        let names = categories(Group::BuiltInPresets);
        for cat in dz_core::library::BUILT_IN_OBJECT_CATEGORIES {
            let Source::Category(_, i) = built_in_object_source(cat) else { panic!("{cat} has no folder") };
            assert_eq!(names[i], *cat);
        }
        for (i, name) in [(BRIDGES, "Bridges"), (TUNNELS, "Tunnels"), (TRACKS, "Railway tracks"), (UNDERGROUND, "Underground"), (SIGNS, "Place-name signs")] {
            assert_eq!(names[i], name);
        }
    }
}
