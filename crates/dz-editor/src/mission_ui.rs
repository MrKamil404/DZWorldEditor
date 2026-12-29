//! The mission editor: the server mission of the map (economy, spawns, territories, weather and
//! the rest). The side panel of the Mission mode holds the map tools; the mission window holds
//! the tables and settings of every file. Every change is a step of undo.
use crate::app::{App, Mode};
use crate::i18n::{t, tf};
use crate::icons;
use crate::theme::{self, row, section};
use dz_core::edit::Change;
use dz_core::mission::places::{self, Place, PlaceKind, PlaceRef};
use dz_core::mission::xml::{Element, Node};
use dz_core::mission::{self, FlagLayer, Mission, MissionEdit};
use eframe::egui::{self, vec2, Color32, Pos2, RichText, Stroke};
use std::collections::{BTreeSet, HashMap};

#[path = "mission_dist_ui.rs"]
mod dist_ui;
#[path = "mission_spawnables_ui.rs"]
mod spawnables_ui;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Overview,
    Types,
    Events,
    Spawnable,
    Distribution,
    Players,
    Territories,
    Areas,
    Weather,
    Economy,
    Gameplay,
    Messages,
    MapGroups,
    Flags,
    Init,
    Files,
    Check,
}

impl Tab {
    pub fn title(self) -> String {
        match self {
            Tab::Overview => t("Overview"),
            Tab::Types => t("Loot (types)"),
            Tab::Events => t("Events"),
            Tab::Spawnable => t("Spawnable types"),
            Tab::Distribution => t("Distribution"),
            Tab::Players => t("Player spawns"),
            Tab::Territories => t("Territories"),
            Tab::Areas => t("Effect areas"),
            Tab::Weather => t("Weather"),
            Tab::Economy => t("Economy"),
            Tab::Gameplay => t("Gameplay"),
            Tab::Messages => t("Messages"),
            Tab::MapGroups => t("Map groups"),
            Tab::Flags => t("Area flags"),
            Tab::Init => "init.c".into(),
            Tab::Files => t("Files"),
            Tab::Check => t("Check"),
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Tab::Overview => icons::FLAG_BANNER,
            Tab::Types => icons::PACKAGE,
            Tab::Events => icons::LIGHTNING,
            Tab::Spawnable => icons::BACKPACK,
            Tab::Distribution => icons::MAP_TRIFOLD,
            Tab::Players => icons::PERSON_SIMPLE_WALK,
            Tab::Territories => icons::PAW_PRINT,
            Tab::Areas => icons::RADIOACTIVE,
            Tab::Weather => icons::CLOUD_SUN,
            Tab::Economy => icons::COINS,
            Tab::Gameplay => icons::SLIDERS,
            Tab::Messages => icons::CHAT_TEXT,
            Tab::MapGroups => icons::BUILDINGS,
            Tab::Flags => icons::GRID_FOUR,
            Tab::Init => icons::FILE_CODE,
            Tab::Files => icons::FOLDER_OPEN,
            Tab::Check => icons::CHECK_CIRCLE,
        }
    }
    fn tint(self) -> Color32 {
        match self {
            Tab::Overview => theme::pal().accent,
            Tab::Check => theme::pal().ok,
            Tab::Types | Tab::Spawnable => theme::pal().kind_model,
            Tab::Events => kind_color(PlaceKind::EventSpawn),
            Tab::Economy | Tab::Distribution => theme::pal().kind_point,
            Tab::Players => kind_color(PlaceKind::PlayerSpawn),
            Tab::Territories => kind_color(PlaceKind::Territory),
            Tab::Areas => kind_color(PlaceKind::EffectArea),
            Tab::MapGroups => kind_color(PlaceKind::MapGroup),
            Tab::Flags => theme::pal().kind_layer,
            Tab::Weather => theme::pal().kind_image,
            Tab::Gameplay | Tab::Messages => theme::pal().text_bright,
            Tab::Init => theme::pal().kind_shape,
            Tab::Files => theme::pal().kind_road,
        }
    }
    pub fn from_name(n: &str) -> Option<Tab> {
        Some(match n {
            "overview" => Tab::Overview,
            "types" => Tab::Types,
            "events" => Tab::Events,
            "spawnable" => Tab::Spawnable,
            "distribution" => Tab::Distribution,
            "players" => Tab::Players,
            "territories" => Tab::Territories,
            "areas" => Tab::Areas,
            "weather" => Tab::Weather,
            "economy" => Tab::Economy,
            "gameplay" => Tab::Gameplay,
            "messages" => Tab::Messages,
            "mapgroups" => Tab::MapGroups,
            "flags" => Tab::Flags,
            "init" => Tab::Init,
            "files" => Tab::Files,
            "check" => Tab::Check,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MapTool {
    Select,
    EventSpawn,
    PlayerSpawn,
    Zone,
    Area,
    SafePosition,
    Trigger,
    Flags,
}

impl MapTool {
    const ALL: [MapTool; 8] = [MapTool::Select, MapTool::EventSpawn, MapTool::PlayerSpawn, MapTool::Zone, MapTool::Area, MapTool::SafePosition, MapTool::Trigger, MapTool::Flags];
    fn title(self) -> String {
        match self {
            MapTool::Select => t("Select and move"),
            MapTool::EventSpawn => t("Event spawn"),
            MapTool::PlayerSpawn => t("Player spawn"),
            MapTool::Zone => t("Territory zone"),
            MapTool::Area => t("Effect area"),
            MapTool::SafePosition => t("Safe position"),
            MapTool::Trigger => t("Underground trigger"),
            MapTool::Flags => t("Paint area flags"),
        }
    }
    fn icon_and_tint(self) -> (&'static str, Color32) {
        match self {
            MapTool::Select => (icons::CURSOR_CLICK, theme::pal().text_bright),
            MapTool::EventSpawn => (icons::LIGHTNING, kind_color(PlaceKind::EventSpawn)),
            MapTool::PlayerSpawn => (icons::PERSON_SIMPLE_WALK, kind_color(PlaceKind::PlayerSpawn)),
            MapTool::Zone => (icons::PAW_PRINT, kind_color(PlaceKind::Territory)),
            MapTool::Area => (icons::RADIOACTIVE, kind_color(PlaceKind::EffectArea)),
            MapTool::SafePosition => (icons::SHIELD_CHECK, kind_color(PlaceKind::SafePosition)),
            MapTool::Trigger => (icons::CUBE, kind_color(PlaceKind::Trigger)),
            MapTool::Flags => (icons::PAINT_BRUSH, theme::pal().kind_layer),
        }
    }
}

fn kind_icon(k: PlaceKind) -> &'static str {
    match k {
        PlaceKind::EventSpawn => icons::LIGHTNING,
        PlaceKind::PlayerSpawn => icons::PERSON_SIMPLE_WALK,
        PlaceKind::Territory => icons::PAW_PRINT,
        PlaceKind::EffectArea => icons::RADIOACTIVE,
        PlaceKind::SafePosition => icons::SHIELD_CHECK,
        PlaceKind::Trigger => icons::CUBE,
        PlaceKind::Breadcrumb => icons::DOTS_THREE,
        PlaceKind::MapGroup => icons::BUILDINGS,
    }
}

/// Places of the mission as last gathered, kept until the mission changes.
#[derive(Default)]
struct PlaceCache {
    rev: u64,
    kinds: Vec<PlaceKind>,
    list: Vec<Place>,
    /// The groups of cfgeventgroups.xml, for the spawns that place them.
    groups: HashMap<String, (String, usize, Vec<places::GroupChild>)>,
    valid: bool,
}

/// Cells touched by a stroke of the flag brush, as they were before it, by blocks of cells.
struct FlagStroke {
    layer: FlagLayer,
    blocks: HashMap<(u32, u32), Vec<u32>>,
}
const FLAG_BLOCK: u32 = 64;

/// What the mission editor remembers between frames.
pub struct MissionState {
    pub open: bool,
    pub tab: Tab,
    pub tool: MapTool,
    pub shown: BTreeSet<PlaceKind>,
    pub show_flags: bool,
    pub selected: Option<PlaceRef>,
    drag: Option<(PlaceRef, [f32; 2], Option<MissionEdit>)>,
    pub territory_filter_on: bool,
    cache: PlaceCache,
    /// An element edit waiting for the gesture to end, merged into one undo step.
    pending: Option<(String, MissionEdit)>,
    // Tools.
    pub event: String,
    /// The group of cfgeventgroups.xml new event spawns place; empty for none.
    pub event_group: String,
    /// The event group open in the Events tab, and the settings of making one from props.
    pub group_sel: Option<String>,
    group_name: String,
    group_de: bool,
    group_loot: (i64, i64),
    group_with_spawn: bool,
    /// The configs of the work drive, read once, and the objects of the event groups.
    pub classes: Option<std::sync::Arc<mission::classes::ClassIndex>>,
    classes_job: Option<std::sync::mpsc::Receiver<mission::classes::ClassIndex>>,
    pub ghosts: Ghosts,
    /// The objects of event groups show as models.
    pub show_models: bool,
    /// The mission editor is a window of its own, outside the main window.
    pub own_window: bool,
    pub spawn_section: String,
    pub spawn_group: String,
    pub zone_file: String,
    pub zone_territory: usize,
    pub zone_name: String,
    pub zone_radius: f32,
    pub zone_static: [i64; 2],
    pub zone_dynamic: [i64; 2],
    pub area_radius: f32,
    pub area_name: String,
    pub trigger_size: [f32; 3],
    pub flag_layer: FlagLayer,
    pub flag_bit: u32,
    pub flag_radius: f32,
    pub flag_erase: bool,
    pub flag_exclusive_mask: [u32; 2],
    flag_stroke: Option<FlagStroke>,
    flags_tex: Option<egui::TextureHandle>,
    flags_key: Option<(u64, FlagLayer, u32)>,
    flag_counts: Option<(u64, FlagLayer, Vec<usize>)>,
    // Tables.
    pub type_filter: String,
    type_list_filter: [String; 4],
    type_flag_filter: Option<usize>,
    type_issues_only: bool,
    type_sort: Option<(usize, bool)>,
    type_file: Option<String>,
    type_sel: BTreeSet<(String, usize)>,
    type_focus: Option<(String, usize)>,
    type_anchor: Option<usize>,
    type_rows: Option<(u64, std::sync::Arc<Vec<(String, usize, mission::ce::TypeRow)>>)>,
    types_derived: Option<TypesDerived>,
    types_view: Option<TypesViewCache>,
    type_preset: mission::ce::TypePreset,
    type_copied: Option<mission::ce::TypeRow>,
    type_move_target: String,
    type_scale_field: usize,
    type_import_overwrite: bool,
    type_missing_filter: String,
    bulk_factor: f32,
    bulk_field: usize,
    bulk_value: i64,
    bulk_list: usize,
    bulk_name: String,
    new_name: String,
    event_filter: String,
    event_sel: Option<(String, usize)>,
    list_filter: String,
    list_sel: HashMap<String, usize>,
    file_sel: Option<String>,
    section: String,
    player_group: Option<usize>,
    issues: Option<(u64, Vec<mission::validate::Issue>)>,
    issue_levels: [bool; 3],
    last_report: Option<mission::gen::GroupReport>,
    keypoint_kinds: BTreeSet<String>,
    with_clusters: bool,
    /// What *Zones from the map* makes.
    auto: mission::auto::Settings,
    // Distribution analyzer & overlay.
    pub dist_type: String,
    pub dist_overlay: bool,
    pub dist_heatmap: bool,
    pub dist_markers: bool,
    pub dist_tiers: u32,
    pub dist_layers: [bool; 7],
    pub dist_report: Option<mission::dist::DistReport>,
    pub dist_heat_key: Option<(u64, String, [bool; 7], u32)>,
    pub dist_focus_idx: usize,
    pub dist_focus_pos: Option<[f32; 2]>,
    // Spawnables & presets editor.
    pub spw_mode_presets: bool,
    pub spw_filter: String,
    pub spw_file: Option<String>,
    pub spw_sel: Option<(String, usize)>,
    pub spw_merged: bool,
    pub spw_roll: Vec<mission::spawnables::RolledItem>,
    pub spw_new_name: String,
    pub spw_new_kind: mission::spawnables::BlockKind,
    pub spw_rename_to: String,
    pub spw_extract_name: String,
    pub spw_bulk_factor: f32,
    pub spw_bulk_old: String,
    pub spw_bulk_new: String,
    pub spw_slot_pick: HashMap<String, String>,
    // Extended Types / Events / Messages / CE files controls.
    type_extra_filter: usize,
    type_merged_view: bool,
    type_human_time: bool,
    bulk_delta: i64,
    event_merged_view: bool,
    group_rename: String,
    msg_file: Option<String>,
    msg_preview_host: String,
    msg_preview_port: u16,
    ce_create_folder: String,
    ce_create_kind: usize,
    ce_create_name: String,
}

impl Default for MissionState {
    fn default() -> Self {
        Self {
            open: false,
            tab: Tab::Overview,
            tool: MapTool::Select,
            shown: [PlaceKind::EventSpawn, PlaceKind::PlayerSpawn, PlaceKind::Territory, PlaceKind::EffectArea, PlaceKind::SafePosition, PlaceKind::Trigger, PlaceKind::Breadcrumb].into_iter().collect(),
            show_flags: false,
            selected: None,
            drag: None,
            territory_filter_on: false,
            cache: PlaceCache::default(),
            pending: None,
            event: String::new(),
            event_group: String::new(),
            group_sel: None,
            group_name: String::new(),
            group_de: true,
            group_loot: (2, 3),
            group_with_spawn: true,
            classes: None,
            classes_job: None,
            ghosts: Ghosts::default(),
            show_models: true,
            own_window: false,
            spawn_section: "fresh".into(),
            spawn_group: "Spawn".into(),
            zone_file: String::new(),
            zone_territory: 0,
            zone_name: "InfectedVillageTier1".into(),
            zone_radius: 60.0,
            zone_static: [0, 0],
            zone_dynamic: [3, 5],
            area_radius: 100.0,
            area_name: "Contaminated".into(),
            trigger_size: [10.0, 5.0, 10.0],
            flag_layer: FlagLayer::Usage,
            flag_bit: 0,
            flag_radius: 50.0,
            flag_erase: false,
            flag_exclusive_mask: [0, 0],
            flag_stroke: None,
            flags_tex: None,
            flags_key: None,
            flag_counts: None,
            type_filter: String::new(),
            type_list_filter: Default::default(),
            type_flag_filter: None,
            type_issues_only: false,
            type_sort: None,
            type_file: None,
            type_sel: BTreeSet::new(),
            type_focus: None,
            type_anchor: None,
            type_rows: None,
            types_derived: None,
            types_view: None,
            type_preset: mission::ce::TypePreset::Default,
            type_copied: None,
            type_move_target: String::new(),
            type_scale_field: 0,
            type_import_overwrite: false,
            type_missing_filter: String::new(),
            bulk_factor: 1.0,
            bulk_field: 0,
            bulk_value: 0,
            bulk_list: 0,
            bulk_name: String::new(),
            new_name: String::new(),
            event_filter: String::new(),
            event_sel: None,
            list_filter: String::new(),
            list_sel: HashMap::new(),
            file_sel: None,
            section: "fresh".into(),
            player_group: None,
            issues: None,
            issue_levels: [true, true, false],
            last_report: None,
            keypoint_kinds: ["NameCity", "NameCityCapital", "NameVillage"].into_iter().map(String::from).collect(),
            with_clusters: true,
            auto: Default::default(),
            dist_type: String::new(),
            dist_overlay: false,
            dist_heatmap: true,
            dist_markers: true,
            dist_tiers: 0,
            dist_layers: [true; 7],
            dist_report: None,
            dist_heat_key: None,
            dist_focus_idx: 0,
            dist_focus_pos: None,
            spw_mode_presets: false,
            spw_filter: String::new(),
            spw_file: None,
            spw_sel: None,
            spw_merged: false,
            spw_roll: Vec::new(),
            spw_new_name: String::new(),
            spw_new_kind: mission::spawnables::BlockKind::Cargo,
            spw_rename_to: String::new(),
            spw_extract_name: String::new(),
            spw_bulk_factor: 1.0,
            spw_bulk_old: String::new(),
            spw_bulk_new: String::new(),
            spw_slot_pick: HashMap::new(),
            type_extra_filter: 0,
            type_merged_view: false,
            type_human_time: false,
            bulk_delta: 1,
            event_merged_view: false,
            group_rename: String::new(),
            msg_file: None,
            msg_preview_host: "My DayZ Server".into(),
            msg_preview_port: 2302,
            ce_create_folder: "custom".into(),
            ce_create_kind: 0,
            ce_create_name: String::new(),
        }
    }
}

// ---------------------------------------------------------------- access and undo

pub fn mission(app: &App) -> Option<&Mission> {
    app.doc.as_ref()?.world.mission.as_deref()
}

pub fn mission_mut(app: &mut App) -> Option<&mut Mission> {
    app.doc.as_mut()?.world.mission.as_deref_mut()
}

fn rev(app: &App) -> u64 {
    mission(app).map(|m| m.rev).unwrap_or(0)
}

/// Records finished edits (in the order they were made) as one step of undo.
pub fn push(app: &mut App, label: &str, mut edits: Vec<MissionEdit>) {
    flush(app);
    if edits.is_empty() {
        return;
    }
    edits.reverse();
    if let Some(doc) = &mut app.doc {
        doc.history.push(label.to_string(), Change::Mission(edits));
    }
}

/// Keeps an edit of a gesture in progress; edits of the same element or file join it.
fn pend(app: &mut App, label: &str, edit: MissionEdit) {
    let same = match (&app.mission.pending, &edit) {
        (Some((_, MissionEdit::Element(a, _))), MissionEdit::Element(b, _)) => a == b,
        (Some((_, MissionEdit::File(a, _))), MissionEdit::File(b, _)) => a == b,
        _ => false,
    };
    if same {
        return;
    }
    flush(app);
    app.mission.pending = Some((label.to_string(), edit));
}

/// Ends the gesture in progress.
pub fn flush(app: &mut App) {
    if let Some((label, e)) = app.mission.pending.take() {
        if let Some(doc) = &mut app.doc {
            doc.history.push(label, Change::Mission(vec![e]));
        }
    }
}

/// Changes one element with undo; `f` changes it in place.
fn edit_el(app: &mut App, label: &str, file: &str, path: &[usize], f: impl FnOnce(&mut Element)) {
    let Some(m) = mission_mut(app) else { return };
    if let Some(e) = mission::element_edit(m, file, path, f) {
        pend(app, label, e);
    }
}

/// Changes a whole file with undo, joined while the gesture lasts.
fn edit_file(app: &mut App, label: &str, file: &str, f: impl FnOnce(&mut Mission)) {
    let Some(m) = mission_mut(app) else { return };
    let e = mission::file_edit(m, file, f);
    pend(app, label, e);
}

/// Ends the gesture when the mouse is up and no field is typed into.
fn settle(app: &mut App, ctx: &egui::Context) {
    if app.mission.pending.is_some() && !ctx.input(|i| i.pointer.any_down()) && !ctx.wants_keyboard_input() {
        flush(app);
    }
}

// ---------------------------------------------------------------- creating, importing, exporting

/// Gives the project a new mission made for its map.
pub fn new_mission(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    let m = mission::templates::new_mission(&doc.world.meta);
    set_mission(app, Some(m), &t("New mission"));
    app.info(t("A new mission was made for the map."));
}

/// Gives the project a mission with the economy of a world of the game, its loot in this
/// map's buildings and its infected in this map's villages and towns.
pub fn new_mission_from_game(app: &mut App, world: &str) {
    let ce = app.settings.tools.work_drive.join("DZ").join("worlds").join(world).join("ce");
    let Some(doc) = &app.doc else { return };
    let (meta, points) = (doc.world.meta.clone(), doc.world.keypoints.clone());
    match mission::templates::from_game(&ce, &meta, &points) {
        Ok((m, zones)) => {
            set_mission(app, Some(m), &t("New mission"));
            make_groups(app);
            app.info(tf("A new mission with the economy of {0}: {1} infected zones at the key points of villages and towns. Zones from the map on the Overview tab places spawns, animals, vehicles and events; area flags are still to be painted.", &[world, &zones.to_string()]));
        }
        Err(e) => app.error(format!("{}: {e:#}", ce.display())),
    }
}

/// Buttons that make a new mission: an empty one, or one with the economy of a game world.
fn new_mission_buttons(app: &mut App, ui: &mut egui::Ui, full_width: bool) {
    let w = if full_width { ui.available_width() } else { 0.0 };
    let primary = egui::Button::new(RichText::new(icons::with(icons::FILE_PLUS, &t("New mission for this map"))).color(theme::pal().on_accent))
        .fill(theme::pal().accent)
        .stroke(Stroke::NONE)
        .min_size(vec2(w, 24.0));
    if ui.add(primary).on_hover_text(t("Every file a server reads, with an empty economy.")).clicked() { new_mission(app); }
    let worlds = mission::templates::game_economies(&app.settings.tools.work_drive);
    if !worlds.is_empty() {
        let mut show_menu = |ui: &mut egui::Ui| {
            ui.spacing_mut().interact_size.y = 24.0;
            ui.menu_button(icons::with(icons::FILE_PLUS, &t("New mission with the economy of the game")), |ui| {
                ui.weak(t("Its loot, events and settings; loot in the buildings of this map and infected at its villages and towns."));
                for w in &worlds {
                    if ui.button(w).clicked() {
                        ui.close_menu();
                        new_mission_from_game(app, w);
                    }
                }
            });
        };
        if full_width {
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), show_menu);
        } else {
            show_menu(ui);
        }
    }
}

fn set_mission(app: &mut App, m: Option<Mission>, label: &str) {
    flush(app);
    let Some(doc) = &mut app.doc else { return };
    let before = std::mem::replace(&mut doc.world.mission, m.map(Box::new));
    doc.history.push(label.to_string(), Change::Mission(vec![MissionEdit::Whole(before)]));
    app.mission.selected = None;
    app.mission.cache.valid = false;
    app.mission.type_rows = None;
    app.mission.types_derived = None;
    app.mission.types_view = None;
    app.mission.issues = None;
    app.mission.flags_key = None;
    app.mission.dist_report = None;
    app.mission.dist_heat_key = None;
    app.mission.dist_focus_pos = None;
    app.mission.spw_sel = None;
    app.mission.spw_roll.clear();
    app.mission.msg_file = None;
}

/// Reads a mission folder into the project; `adapt` makes it the mission of this map.
/// The imported mission is immediately detached from the source folder (and copied into
/// `<project>\mission\` when the project is already saved) so the original folder is never
/// modified.
pub fn import_from(app: &mut App, dir: std::path::PathBuf, adapt: bool) {
    match Mission::load(&dir) {
        Ok(m) => {
            let Some(doc) = &app.doc else { return };
            let map_id = doc.world.meta.map_id.clone();
            let expected_name = mission::templates::mission_name(&doc.world.meta);
            let project_dir = doc.dir.clone();
            let mut m = if adapt { mission::templates::adapt(m, &doc.world.meta) } else { m };
            if !map_id.is_empty() {
                m.name = expected_name;
            }
            if let Some(pdir) = project_dir {
                let target = pdir.join(dz_core::project::MISSION_DIR);
                if let Err(e) = m.write(&target, true, true) {
                    app.error(format!("{e:#}"));
                    return;
                }
            } else {
                for f in m.files.values_mut() {
                    if !matches!(f.data, mission::FileData::Disk) {
                        f.origin = None;
                        f.dirty = true;
                    }
                }
            }
            let name = m.name.clone();
            set_mission(app, Some(m), &t("Import mission"));
            app.info(tf("Mission {0} read from {1}", &[&name, &dir.display().to_string()]));
        }
        Err(e) => app.error(format!("{e:#}")),
    }
}

fn pick_folder(title: &str) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

pub fn import(app: &mut App, adapt: bool) {
    if let Some(dir) = pick_folder(&t("Choose a mission folder")) {
        if !Mission::is_mission_dir(&dir) {
            app.warn(tf("{0} does not look like a mission folder (no init.c, db/types.xml or cfgeconomycore.xml)", &[&dir.display().to_string()]));
        }
        import_from(app, dir, adapt);
    }
}

/// Writes the mission into `dir\<mission name>`.
pub fn export_to(app: &mut App, dir: &std::path::Path, storage: bool) {
    let Some(m) = mission(app) else { return };
    let mut copy = m.clone();
    let target = dir.join(&copy.name);
    match copy.write(&target, false, storage) {
        Ok(files) => app.info(tf("Exported {0} files to {1}", &[&files.len().to_string(), &target.display().to_string()])),
        Err(e) => app.error(format!("{e:#}")),
    }
}

pub fn export(app: &mut App) {
    if let Some(dir) = pick_folder(&t("Choose the mpmissions folder")) {
        export_to(app, &dir, false);
    }
}

// ---------------------------------------------------------------- the side panel

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    settle(app, ui.ctx());
    if app.doc.is_none() {
        return;
    }
    if mission(app).is_none() {
        section(ui, &icons::with(icons::FLAG_BANNER, &t("Mission")), true, |ui| {
            theme::card(ui, theme::pal().border, |ui| {
                let mut job = egui::text::LayoutJob::default();
                job.append(icons::FLAG_BANNER, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(14.0), color: theme::pal().text_dim, ..Default::default() });
                job.append(&t("The project has no server mission yet."), 6.0, egui::TextFormat { font_id: icons::strong(13.0), color: theme::pal().text_bright, ..Default::default() });
                ui.add(egui::Label::new(job).wrap());
                ui.add(egui::Label::new(RichText::new(t("A mission holds the economy, spawns, territories and settings the server reads from mpmissions.")).small().color(theme::pal().text_dim)).wrap());
            });
            ui.add_space(6.0);
            new_mission_buttons(app, ui, true);
            let w = ui.available_width();
            if ui.add(egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Import a mission..."))).min_size(vec2(w, 24.0))).on_hover_text(t("Reads a mission folder as it is, for this map or another.")).clicked() { import(app, false); }
            if ui.add(egui::Button::new(icons::with(icons::ARROWS_LEFT_RIGHT, &t("Adapt a mission of another map..."))).min_size(vec2(w, 24.0))).on_hover_text(t("Keeps the economy of the mission and drops what was placed on the other map: spawns, zones, areas, map groups and area flags.")).clicked() { import(app, true); }
        });
        return;
    }
    let (name, files, dirty) = mission(app).map(|m| (m.name.clone(), m.files.len(), m.files.values().filter(|f| f.dirty).count())).unwrap();
    section(ui, &icons::with(icons::FLAG_BANNER, &t("Mission")), true, |ui| {
        theme::card(ui, if dirty > 0 { theme::pal().accent.gamma_multiply(0.7) } else { theme::pal().border }, |ui| {
            let mut job = egui::text::LayoutJob::default();
            job.append(icons::FLAG_BANNER, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(14.0), color: theme::pal().accent, ..Default::default() });
            job.append(&name, 6.0, egui::TextFormat { font_id: icons::strong(13.5), color: theme::pal().text_bright, ..Default::default() });
            ui.add(egui::Label::new(job).truncate());
            ui.label(RichText::new(tf("{0} files, {1} changed since saved", &[&files.to_string(), &dirty.to_string()])).small().color(if dirty > 0 { theme::pal().warn } else { theme::pal().text_dim }));
        });
        ui.add_space(4.0);
        theme::button_columns(ui, 2, |c| {
            let w0 = c[0].available_width();
            let open_btn = egui::Button::new(RichText::new(icons::with(icons::APP_WINDOW, &t("Mission editor"))).color(theme::pal().on_accent))
                .fill(theme::pal().accent)
                .stroke(Stroke::NONE)
                .min_size(vec2(w0, 24.0));
            if c[0].add(open_btn).clicked() { app.mission.open = true; }
            let w1 = c[1].available_width();
            if c[1].add(egui::Button::new(icons::with(icons::EXPORT, &t("Export..."))).min_size(vec2(w1, 24.0))).clicked() { export(app); }
        });
    });
    section(ui, &icons::with(icons::STACK, &t("Show on the map")), true, |ui| {
        egui::Frame::new()
            .fill(theme::pal().card)
            .stroke(Stroke::new(1.0_f32, theme::pal().border))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, k) in PlaceKind::ALL.into_iter().enumerate() {
                    let mut on = app.mission.shown.contains(&k);
                    let bg = if i % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                    egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(5, 2)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.5, if on { kind_color(k) } else { kind_color(k).gamma_multiply(0.4) });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.checkbox(&mut on, "").changed() {
                                    if on { app.mission.shown.insert(k); } else { app.mission.shown.remove(&k); }
                                }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    let lbl = ui.add(egui::Label::new(RichText::new(t(k.label())).color(if on { theme::pal().text } else { theme::pal().text_dim })).truncate().sense(egui::Sense::click()));
                                    if lbl.clicked() {
                                        if on { app.mission.shown.remove(&k); } else { app.mission.shown.insert(k); }
                                    }
                                });
                            });
                        });
                    });
                }
            });
        ui.add_space(4.0);
        if app.mission.shown.contains(&PlaceKind::Territory) {
            let tfiles = mission(app).map(|m| m.territory_files()).unwrap_or_default();
            if !tfiles.is_empty() {
                row(ui, &t("Filter territories"), |ui| {
                    theme::segmented(ui, &mut app.mission.territory_filter_on, &[
                        (false, t("All"), String::new()),
                        (true, t("Selected only"), String::new()),
                    ]);
                });
                if app.mission.territory_filter_on {
                    if app.mission.zone_file.is_empty() || !tfiles.contains(&app.mission.zone_file) {
                        if let Some(first) = tfiles.iter().find(|f| f.to_ascii_lowercase().contains("zombie")).or(tfiles.first()) {
                            app.mission.zone_file = first.clone();
                        }
                    }
                    if !app.mission.zone_file.is_empty() {
                        let label = app.mission.zone_file.strip_prefix("env/").unwrap_or(&app.mission.zone_file);
                        row(ui, &t("File"), |ui| {
                            ui.add(egui::Label::new(RichText::new(label).small().color(theme::pal().text_dim)).truncate());
                        });
                    }
                }
            }
        }
        theme::check_row(ui, &mut app.mission.show_flags, t("Area flags (2D view)"));
        if app.mission.dist_report.is_some() || !app.mission.dist_type.is_empty() {
            theme::check_row(ui, &mut app.mission.dist_overlay, t("Distribution overlay"));
        }
        theme::check_row(ui, &mut app.mission.show_models, t("Objects of events as models")).on_hover_text(t("What an event places is drawn as its model at each spawn, tinted in the colour of the event spawns: every object of its group, else the object it spawns most of (the car, the wreck). The class gives the model through the configs of the work drive. The 2D view outlines them."));
        let before_dist = app.settings.mission_draw_distance;
        row(ui, &t("3D view distance"), |ui| {
            ui.add(theme::ValueField::new(&mut app.settings.mission_draw_distance, 50.0..=15000.0).logarithmic(true).suffix(" m"))
                .on_hover_text(t("How far from the camera mission points are drawn in the 3D view. Lower values keep the view smooth when a mission has hundreds of points."));
        });
        if app.settings.mission_draw_distance != before_dist {
            app.settings.save();
        }
        if app.mission.show_models {
            if app.mission.classes_job.is_some() {
                ui.add_space(2.0);
                crate::panels::about(ui, &t("Reading the classes of the configs..."));
            }
            let unknown: Vec<String> = app.mission.ghosts.unknown.iter().cloned().collect();
            if !unknown.is_empty() {
                ui.add_space(4.0);
                theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
                    theme::subsection(ui, &tf("No model found for {0} classes", &[&unknown.len().to_string()]), false, |ui| {
                        for u in unknown.iter().take(100) { ui.label(RichText::new(u).monospace().small().color(theme::pal().warn)); }
                    });
                });
            }
        }
    });
    section(ui, &icons::with(icons::CURSOR_CLICK, &t("Tool")), true, |ui| {
        egui::Frame::new()
            .fill(theme::pal().card)
            .stroke(Stroke::new(1.0_f32, theme::pal().border))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(3))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for tool in MapTool::ALL {
                    let (icon, tint) = tool.icon_and_tint();
                    if theme::list_row(ui, app.mission.tool == tool, icon, tint, tool.title(), "").clicked() {
                        app.mission.tool = tool;
                        if tool == MapTool::Flags { app.mission.show_flags = true; }
                    }
                }
            });
        ui.add_space(6.0);
        tool_settings(app, ui);
    });
    section(ui, &icons::with(icons::MAP_PIN, &t("Selected")), true, |ui| selected_ui(app, ui));
}

fn tool_settings(app: &mut App, ui: &mut egui::Ui) {
    let Some(m) = app.doc.as_ref().and_then(|d| d.world.mission.as_deref()) else { return };
    match app.mission.tool {
        MapTool::Select => {
            crate::panels::about(ui, &t("Click picks a place, drag moves it, Delete removes it."));
        }
        MapTool::EventSpawn => {
            let events = mission::ce::event_names(m);
            row(ui, &t("Event"), |ui| {
                let w = ui.available_width();
                egui::ComboBox::from_id_salt("ms_event").width(w).selected_text(app.mission.event.clone()).height(400.0).show_ui(ui, |ui| {
                    for e in &events { ui.selectable_value(&mut app.mission.event, e.clone(), e); }
                });
            });
            row(ui, &t("Name"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut app.mission.event).desired_width(f32::INFINITY));
            });
            let groups = mission::ce::event_group_names(m);
            row(ui, &t("Group"), |ui| {
                let shown = if app.mission.event_group.is_empty() { t("(none)") } else { app.mission.event_group.clone() };
                let w = ui.available_width();
                egui::ComboBox::from_id_salt("ms_event_group").width(w).selected_text(shown).height(400.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.mission.event_group, String::new(), t("(none)"));
                    for g in &groups { ui.selectable_value(&mut app.mission.event_group, g.clone(), g); }
                });
            });
            ui.add_space(2.0);
            crate::panels::about(ui, &t("Click on the map adds a spawn of the event."));
            crate::panels::about(ui, &t("Static events (convoys, trains, police) have no children; each spawn places a group of cfgeventgroups.xml around it, at the height of the ground."));
        }
        MapTool::PlayerSpawn => {
            row(ui, &t("Section"), |ui| {
                theme::segmented(ui, &mut app.mission.spawn_section, &[
                    ("fresh".to_string(), "fresh".into(), String::new()),
                    ("hop".to_string(), "hop".into(), String::new()),
                    ("travel".to_string(), "travel".into(), String::new()),
                ]);
            });
            row(ui, &t("Group"), |ui| { ui.add(egui::TextEdit::singleline(&mut app.mission.spawn_group).desired_width(f32::INFINITY)); });
            ui.add_space(2.0);
            crate::panels::about(ui, &t("Click on the map adds a spawn position to the group."));
        }
        MapTool::Zone => {
            let files = m.territory_files();
            if app.mission.zone_file.is_empty() || !files.contains(&app.mission.zone_file) {
                app.mission.zone_file = files.iter().find(|f| f.contains("zombie")).or(files.first()).cloned().unwrap_or_else(|| "env/zombie_territories.xml".into());
            }
            let territories = m.xml(&app.mission.zone_file).map(|d| d.root.children_named("territory").count()).unwrap_or(0);
            row(ui, &t("File"), |ui| {
                let w = ui.available_width();
                egui::ComboBox::from_id_salt("ms_zone_file").width(w).selected_text(app.mission.zone_file.clone()).truncate().show_ui(ui, |ui| {
                    for f in &files { ui.selectable_value(&mut app.mission.zone_file, f.clone(), f); }
                });
            });
            row(ui, &t("Territory"), |ui| {
                ui.add(egui::DragValue::new(&mut app.mission.zone_territory).range(0..=territories.max(1) - 1).prefix("#"));
                ui.weak(tf("of {0}", &[&territories.to_string()]));
            });
            ui.add_space(2.0);
            ai_usage_ui(ui, &mut app.mission.zone_name, "tool_ai_usage");
            ui.add_space(2.0);
            crate::theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut app.mission.zone_radius, 1.0..=5000.0).logarithmic(true).suffix(" m"));
            row(ui, "smin / smax", |ui| { ui.add(egui::DragValue::new(&mut app.mission.zone_static[0])); ui.add(egui::DragValue::new(&mut app.mission.zone_static[1])); });
            row(ui, "dmin / dmax", |ui| { ui.add(egui::DragValue::new(&mut app.mission.zone_dynamic[0])); ui.add(egui::DragValue::new(&mut app.mission.zone_dynamic[1])); });
            ui.add_space(2.0);
            crate::panels::about(ui, &t("Click on the map adds a zone."));
        }
        MapTool::Area => {
            row(ui, &t("Name"), |ui| { ui.add(egui::TextEdit::singleline(&mut app.mission.area_name).desired_width(f32::INFINITY)); });
            crate::theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut app.mission.area_radius, 1.0..=5000.0).logarithmic(true).suffix(" m"));
            ui.add_space(2.0);
            crate::panels::about(ui, &t("Click on the map adds a contaminated area."));
        }
        MapTool::SafePosition => {
            crate::panels::about(ui, &t("Click on the map adds a position players are moved to out of an area."));
        }
        MapTool::Trigger => {
            let [ref mut sx, ref mut sy, ref mut sz] = app.mission.trigger_size;
            theme::vector_row(ui, &t("Size"), &mut [
                (sx, 0.1, theme::AXIS[0], "X".into()),
                (sy, 0.1, theme::AXIS[1], "Y".into()),
                (sz, 0.1, theme::AXIS[2], "Z".into()),
            ]);
            for v in &mut app.mission.trigger_size { *v = v.clamp(0.1, 500.0); }
            ui.add_space(2.0);
            crate::panels::about(ui, &t("Click on the map adds a trigger box on the ground."));
        }
        MapTool::Flags => flag_tool_ui(app, ui),
    }
}

fn flag_names(m: &Mission, l: FlagLayer) -> Vec<String> {
    m.limits(if l == FlagLayer::Usage { "usageflags" } else { "valueflags" })
}

fn flag_tool_ui(app: &mut App, ui: &mut egui::Ui) {
    let Some(m) = app.doc.as_ref().and_then(|d| d.world.mission.as_deref()) else { return };
    if m.areaflags().is_none() {
        theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
            ui.label(RichText::new(t("The mission has no areaflags.map.")).small().color(theme::pal().warn));
            ui.add_space(4.0);
            if ui.add(egui::Button::new(icons::with(icons::PLUS, &t("Make one for the map"))).min_size(vec2(0.0, 24.0))).clicked() { make_areaflags(app); }
        });
        return;
    }
    row(ui, &t("Layer"), |ui| {
        theme::segmented(ui, &mut app.mission.flag_layer, &[
            (FlagLayer::Usage, t("Usage"), String::new()),
            (FlagLayer::Value, t("Value"), String::new()),
        ]);
    });
    let names = flag_names(m, app.mission.flag_layer);
    let bits = m.areaflags().map(|a| a.bits(app.mission.flag_layer)).unwrap_or(0);
    let layer_idx = usize::from(app.mission.flag_layer == FlagLayer::Value);
    let mut excl_mask = app.mission.flag_exclusive_mask[layer_idx];
    ui.add_space(2.0);
    egui::Frame::new()
        .fill(theme::pal().card)
        .stroke(Stroke::new(1.0_f32, theme::pal().border))
        .corner_radius(4)
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("flag_tool_bits").max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for b in 0..bits.min(32) {
                    let name = names.get(b as usize).cloned().unwrap_or_else(|| tf("bit {0}", &[&b.to_string()]));
                    if (b as usize) >= names.len() && b > 0 && (b as usize) > names.len() + 1 { continue; }
                    let active = app.mission.flag_bit == b;
                    let bg = if active { theme::pal().accent_soft } else if b % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                    egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(5, 2)).show(ui, |ui| {
                        let resp = ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 2.0, flag_color(b));
                            let lbl = ui.add(egui::Label::new(RichText::new(name).color(if active { theme::pal().selected_text } else { theme::pal().text })).truncate().sense(egui::Sense::click()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let bit_mask = 1u32 << b;
                                let mut ex = excl_mask & bit_mask != 0;
                                if ui.checkbox(&mut ex, "").on_hover_text(t("Include in non-overlapping group (painting clears other ticked flags; Carve overlapping removes overlaps on the map).")).changed() {
                                    if ex { excl_mask |= bit_mask; } else { excl_mask &= !bit_mask; }
                                }
                            });
                            lbl
                        });
                        if resp.response.clicked() || resp.inner.clicked() { app.mission.flag_bit = b; }
                    });
                }
            });
        });
    app.mission.flag_exclusive_mask[layer_idx] = excl_mask;
    if excl_mask.count_ones() >= 2 {
        ui.add_space(4.0);
        if ui.add(egui::Button::new(icons::with(icons::SCISSORS, &t("Carve overlapping"))).min_size(vec2(ui.available_width(), 24.0)))
            .on_hover_text(t("Removes overlaps between the ticked flags across the whole map, keeping the active flag (or the highest ticked bit) in each cell."))
            .clicked()
        {
            carve_overlapping_flags(app, app.mission.flag_layer, app.mission.flag_bit, excl_mask);
        }
    }
    ui.add_space(4.0);
    crate::theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut app.mission.flag_radius, 1.0..=2000.0).logarithmic(true).suffix(" m"));
    theme::check_row(ui, &mut app.mission.flag_erase, t("Erase"));
    ui.add_space(2.0);
    crate::panels::about(ui, &t("The map shows every flag of the layer; the chosen one is the one painted and stands out."));
    crate::panels::about(ui, &t("Drag on the map paints the flag; with Shift it erases."));
}

fn selected_ui(app: &mut App, ui: &mut egui::Ui) {
    let Some(at) = app.mission.selected.clone() else {
        theme::card(ui, theme::pal().border, |ui| {
            let mut job = egui::text::LayoutJob::default();
            job.append(icons::MAP_PIN, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: theme::pal().text_dim, ..Default::default() });
            job.append(&t("Nothing selected"), 6.0, egui::TextFormat { font_id: icons::strong(13.0), color: theme::pal().text_dim, ..Default::default() });
            ui.label(job);
        });
        return;
    };
    let Some(p) = places_now(app).iter().find(|p| p.at == at).cloned() else {
        app.mission.selected = None;
        return;
    };
    theme::details_head(ui, kind_icon(p.kind), place_color(&p), &t(p.kind.label()), &p.label);
    ui.add_space(4.0);
    if p.kind == PlaceKind::EventSpawn {
        let groups = mission(app).map(mission::ce::event_group_names).unwrap_or_default();
        let n = p.sub.as_ref().and_then(|g| app.mission.cache.groups.get(&g.to_ascii_lowercase())).map(|g| g.2.len());
        let mut pick = p.sub.clone();
        row(ui, &t("Group"), |ui| {
            let w = ui.available_width();
            egui::ComboBox::from_id_salt("sel_group").width(w).selected_text(pick.clone().unwrap_or_else(|| t("(none)"))).height(400.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut pick, None, t("(none)"));
                for g in &groups { ui.selectable_value(&mut pick, Some(g.clone()), g); }
            });
        });
        if let Some(n) = n { crate::panels::about(ui, &tf("{0} objects in the group", &[&n.to_string()])); }
        if pick != p.sub {
            let y = app.doc.as_ref().map(|d| d.world.height.sample(p.x, p.z) - d.world.meta.sea_level).unwrap_or(0.0);
            let e = mission_mut(app).and_then(|m| places::set_spawn_group(m, &at, pick.as_deref(), y));
            push(app, &t("Event group"), e.into_iter().collect());
        }
        if let Some(g) = &p.sub {
            let w = ui.available_width();
            if ui.add(egui::Button::new(icons::with(icons::PENCIL_SIMPLE, &t("Edit the group"))).min_size(vec2(w, 24.0))).clicked() {
                app.mission.group_sel = Some(g.clone());
                app.mission.event_filter = p.group.clone();
                let ev = mission(app).and_then(|m| m.ce_files("events").into_iter().find_map(|f| {
                    let d = m.xml(&f)?;
                    d.root.children.iter().position(|n| matches!(n, Node::Element(e) if e.name == "event" && e.attr("name") == Some(p.group.as_str()))).map(|i| (f.clone(), i))
                }));
                app.mission.event_sel = ev;
                app.mission.tab = Tab::Events;
                app.mission.open = true;
            }
        }
    }
    let (mut x, mut z, mut r) = (p.x, p.z, p.radius);
    let (ox, oz) = (x, z);
    theme::vector_row(ui, &t("Position"), &mut [
        (&mut x, 0.5, theme::AXIS[0], "X".into()),
        (&mut z, 0.5, theme::AXIS[2], "Z".into()),
    ]);
    if x != ox || z != oz {
        if let Some(e) = mission_mut(app).and_then(|m| places::move_to(m, &at, x, z, None)) { pend(app, &t("Move"), e); }
    }
    if matches!(p.kind, PlaceKind::Territory | PlaceKind::EffectArea | PlaceKind::Breadcrumb) || (p.kind == PlaceKind::EventSpawn && p.radius > 0.0) {
        if p.kind != PlaceKind::EventSpawn {
            let rc = crate::theme::slider_field(ui, &t("Radius"), theme::ValueField::new(&mut r, 0.0..=10000.0).logarithmic(true).suffix(" m")).changed();
            if rc {
                if let Some(e) = mission_mut(app).and_then(|m| places::set_radius(m, &at, r)) { pend(app, &t("Radius"), e); }
            }
        }
    }
    // The rest of an XML place: its attributes.
    if let PlaceRef::Xml { file, path } = &at {
        if let Some(el) = mission(app).and_then(|m| places::element(m, &at)).cloned() {
            let mut copy = el.clone();
            if p.kind == PlaceKind::Territory {
                ui.separator();
                let mut zname = copy.attr("name").unwrap_or("").to_string();
                let prev = zname.clone();
                ai_usage_ui(ui, &mut zname, ("sel_ai", file, path));
                if zname != prev {
                    copy.set_attr("name", &zname);
                }
            }
            ui.separator();
            attrs_ui(ui, &mut copy, &format!("sel{file}{path:?}"));
            if copy != el {
                let (f, p) = (file.clone(), path.clone());
                edit_el(app, &t("Edit"), &f, &p, |e| *e = copy);
            }
        }
    }
    if let PlaceRef::Json { .. } = &at {
        if let Some(v) = mission(app).and_then(|m| places::json_value(m, &at)).cloned() {
            let mut copy = v.clone();
            ui.separator();
            egui::ScrollArea::vertical().id_salt("sel_json").max_height(260.0).show(ui, |ui| { json_ui(ui, &mut copy, "seljson"); });
            if copy != v {
                if let Some(e) = mission_mut(app).and_then(|m| places::edit_json(m, &at, |x| *x = copy)) { pend(app, &t("Edit"), e); }
            }
        }
    }
    ui.add_space(4.0);
    theme::button_columns(ui, 2, |c| {
        let w0 = c[0].available_width();
        if c[0].add(egui::Button::new(icons::with(icons::CROSSHAIR, &t("Go to"))).min_size(vec2(w0, 24.0))).clicked() {
            app.top_center = [p.x, p.z];
            app.camera.pos[0] = p.x;
            app.camera.pos[2] = p.z - 60.0;
        }
        let w1 = c[1].available_width();
        if c[1].add(egui::Button::new(RichText::new(icons::with(icons::TRASH, &t("Delete"))).color(theme::pal().danger)).min_size(vec2(w1, 24.0))).clicked() {
            delete_selected(app);
        }
    });
}

fn delete_selected(app: &mut App) {
    let Some(at) = app.mission.selected.take() else { return };
    let edits: Vec<MissionEdit> = mission_mut(app).and_then(|m| places::remove(m, &at)).into_iter().collect();
    push(app, &t("Delete"), edits);
}

// ---------------------------------------------------------------- places on the map

pub fn kind_color(k: PlaceKind) -> Color32 {
    match k {
        PlaceKind::EventSpawn => Color32::from_rgb(255, 170, 60),
        PlaceKind::PlayerSpawn => Color32::from_rgb(90, 220, 110),
        PlaceKind::Territory => Color32::from_rgb(220, 90, 90),
        PlaceKind::EffectArea => Color32::from_rgb(190, 230, 60),
        PlaceKind::SafePosition => Color32::from_rgb(110, 200, 255),
        PlaceKind::Trigger => Color32::from_rgb(200, 140, 255),
        PlaceKind::Breadcrumb => Color32::from_rgb(160, 120, 220),
        PlaceKind::MapGroup => Color32::from_rgb(150, 150, 160),
    }
}

pub fn place_color(p: &Place) -> Color32 {
    if p.kind != PlaceKind::Territory {
        return kind_color(p.kind);
    }
    let name = p.label.to_ascii_lowercase();
    if name.contains("army") || name.contains("military") {
        return Color32::from_rgb(235, 65, 65);
    }
    if name.contains("village") {
        return Color32::from_rgb(245, 150, 50);
    }
    if name.contains("city") {
        return Color32::from_rgb(240, 205, 55);
    }
    if name.contains("industrial") {
        return Color32::from_rgb(105, 165, 225);
    }
    if name.contains("nbc") {
        return Color32::from_rgb(95, 225, 95);
    }
    if name.contains("medic") {
        return Color32::from_rgb(235, 100, 185);
    }
    if name.contains("police") {
        return Color32::from_rgb(75, 120, 245);
    }
    if name.contains("fire") {
        return Color32::from_rgb(225, 95, 65);
    }
    if name == "rest" {
        return Color32::from_rgb(90, 185, 235);
    }
    if name == "graze" {
        return Color32::from_rgb(125, 205, 85);
    }
    if name == "water" {
        return Color32::from_rgb(60, 210, 210);
    }
    if name == "huntingground" {
        return Color32::from_rgb(185, 105, 235);
    }
    let file = match &p.at { PlaceRef::Xml { file, .. } => file.as_str(), _ => "" };
    let mut h: u32 = 2166136261;
    for b in file.bytes().chain(":".bytes()).chain(name.bytes()) {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    const PAL: [[u8; 3]; 10] = [
        [235, 115, 95], [240, 175, 70], [170, 215, 75], [85, 205, 145], [80, 190, 225],
        [115, 145, 240], [185, 125, 235], [235, 115, 175], [210, 160, 115], [140, 200, 180],
    ];
    let c = PAL[(h as usize) % PAL.len()];
    Color32::from_rgb(c[0], c[1], c[2])
}

fn territory_visible(s: &MissionState, p: &Place) -> bool {
    if p.kind != PlaceKind::Territory || !s.territory_filter_on {
        return true;
    }
    match &p.at {
        PlaceRef::Xml { file, .. } => file == &s.zone_file,
        _ => true,
    }
}

fn ai_usage_ui(ui: &mut egui::Ui, zone_name: &mut String, id_salt: impl std::hash::Hash) {
    const PRESETS: [&str; 4] = ["Rest", "Graze", "Water", "HuntingGround"];
    let mut is_dynamic = !PRESETS.iter().any(|p| p.eq_ignore_ascii_case(zone_name));
    theme::card(ui, theme::pal().border, |ui| {
        ui.label(RichText::new(t("AI Usage")).small().color(theme::pal().text_dim));
        ui.add_space(2.0);
        egui::Grid::new(id_salt).num_columns(2).spacing(vec2(12.0, 2.0)).show(ui, |ui| {
            if ui.radio(!is_dynamic && zone_name.eq_ignore_ascii_case("Rest"), "Rest").clicked() { *zone_name = "Rest".into(); is_dynamic = false; }
            if ui.radio(!is_dynamic && zone_name.eq_ignore_ascii_case("Graze"), "Graze").clicked() { *zone_name = "Graze".into(); is_dynamic = false; }
            ui.end_row();
            if ui.radio(!is_dynamic && zone_name.eq_ignore_ascii_case("Water"), "Water").clicked() { *zone_name = "Water".into(); is_dynamic = false; }
            if ui.radio(!is_dynamic && zone_name.eq_ignore_ascii_case("HuntingGround"), "HuntingGround").clicked() { *zone_name = "HuntingGround".into(); is_dynamic = false; }
            ui.end_row();
        });
        ui.add_space(2.0);
        if ui.radio(is_dynamic, t("Dynamic event")).clicked() && !is_dynamic {
            *zone_name = "InfectedVillageTier1".into();
            is_dynamic = true;
        }
        ui.add_enabled_ui(is_dynamic, |ui| {
            ui.add(egui::TextEdit::singleline(zone_name).desired_width(f32::INFINITY));
        });
    });
}

fn flag_color(bit: u32) -> Color32 {
    const C: [[u8; 3]; 12] = [[230, 60, 60], [60, 120, 230], [240, 240, 240], [240, 130, 30], [150, 110, 70], [120, 200, 60], [60, 200, 220], [230, 200, 60], [170, 230, 120], [40, 140, 60], [200, 120, 220], [250, 160, 190]];
    let c = C[bit as usize % C.len()];
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The places of the mission shown on the map, gathered again when the mission changed.
fn places_now(app: &mut App) -> &[Place] {
    let r = rev(app);
    let mut kinds: Vec<PlaceKind> = app.mission.shown.iter().copied().collect();
    if let Some(PlaceRef::Xml { .. } | PlaceRef::Json { .. }) = &app.mission.selected {
        // The selected place stays even when its kind is hidden.
        kinds = PlaceKind::ALL.to_vec();
        kinds.retain(|k| app.mission.shown.contains(k) || *k != PlaceKind::MapGroup);
    }
    let c = &app.mission.cache;
    if !(c.valid && c.rev == r && c.kinds == kinds) {
        let list = mission(app).map(|m| places::collect(m, &kinds)).unwrap_or_default();
        let groups = mission(app).map(places::event_groups).unwrap_or_default();
        app.mission.cache = PlaceCache { rev: r, kinds, list, groups, valid: true };
    }
    &app.mission.cache.list
}

/// Brings the caches the drawing needs up to date; called before the views draw.
/// An object of an event group, drawn as its model at a spawn of the group.
pub struct Ghost {
    /// Index into `Ghosts::models`.
    pub model: u32,
    pub x: f32,
    pub z: f32,
    /// Height of the model origin in the editor, when the group gives one; else on the ground.
    pub y: Option<f32>,
    /// Direction, from the north towards the east.
    pub yaw: f32,
    /// It holds loot (a group object with loot).
    pub loot: bool,
}

/// The objects the events place at their spawns, with the models they show: every object of
/// the group of a spawn, else the object the event spawns most of (the car, the wreck).
#[derive(Default)]
pub struct Ghosts {
    key: (u64, usize, usize),
    pub models: Vec<String>,
    pub infos: Vec<dz_core::model_info::ModelInfo>,
    pub list: Vec<Ghost>,
    /// Classes no config or model was found for.
    pub unknown: BTreeSet<String>,
}

impl Ghosts {
    /// Changes whenever what is drawn changes; for the caches of the views.
    pub fn version(&self) -> u64 {
        self.key.0.wrapping_mul(31).wrapping_add(self.key.1 as u64).wrapping_mul(31).wrapping_add(self.key.2 as u64)
    }
}

/// The classes of the configs of the work drive, read in the background the first time.
pub fn class_index(app: &mut App) -> Option<std::sync::Arc<mission::classes::ClassIndex>> {
    if let Some(rx) = &app.mission.classes_job {
        if let Ok(idx) = rx.try_recv() {
            app.mission.classes = Some(std::sync::Arc::new(idx));
            app.mission.classes_job = None;
        }
    }
    if app.mission.classes.is_none() && app.mission.classes_job.is_none() {
        let root = app.db.root().to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(mission::classes::ClassIndex::scan_work_drive(&root));
        });
        app.mission.classes_job = Some(rx);
    }
    app.mission.classes.clone()
}

/// The model of a class: from the configs, else a model of the same name.
fn model_of_class(classes: Option<&mission::classes::ClassIndex>, assets: &dz_core::assets::AssetIndex, class: &str) -> Option<String> {
    classes.and_then(|c| c.model_of(class)).or_else(|| assets.resolve(&mission::classes::guess_stem(class)).map(str::to_string))
}

/// The class of a prop for an event group: one the configs give the model, else a guess.
pub fn class_of_model(app: &mut App, model: &str, de: bool) -> String {
    let idx = class_index(app);
    idx.and_then(|c| c.classes_for_model(model, de).into_iter().next()).unwrap_or_else(|| mission::gen::prop_class(model, de))
}

fn update_ghosts(app: &mut App) {
    let classes = class_index(app);
    let key = (rev(app), classes.as_ref().map_or(0, |c| c.len()), app.assets.assets.len());
    if app.mission.ghosts.key == key {
        return;
    }
    // Model numbers stay as they were: the renderer keeps the meshes it loaded by them.
    let old = std::mem::take(&mut app.mission.ghosts);
    let mut g = Ghosts { key, models: old.models, infos: old.infos, ..Default::default() };
    let Some(doc) = &app.doc else { return };
    let Some(m) = doc.world.mission.as_deref() else { return };
    let sea = doc.world.meta.sea_level;
    let groups = places::event_groups(m);
    let placed = mission::ce::event_child_types(m);
    let mut index: HashMap<String, u32> = g.models.iter().enumerate().map(|(i, m)| (m.clone(), i as u32)).collect();
    let mut by_class: HashMap<String, Option<u32>> = HashMap::new();
    let mut model_of = |class: &str, g: &mut Ghosts| -> Option<u32> {
        *by_class.entry(class.to_ascii_lowercase()).or_insert_with(|| {
            let path = model_of_class(classes.as_deref(), &app.assets, class)?;
            let n = index.len() as u32;
            Some(*index.entry(path.clone()).or_insert_with(|| {
                g.models.push(path.clone());
                g.infos.push(app.db.get(&path));
                n
            }))
        })
    };
    let height = &doc.world.height;
    for p in places::collect(m, &[PlaceKind::EventSpawn]) {
        if let Some((_, _, children)) = p.sub.as_ref().and_then(|s| groups.get(&s.to_ascii_lowercase())) {
            for c in children {
                let Some(model) = model_of(&c.kind, &mut g) else {
                    g.unknown.insert(c.kind.clone());
                    continue;
                };
                let [x, z] = c.world(p.x, p.z);
                let y = c.y.and_then(|cy| p.y.map(|py| py + cy + sea));
                g.list.push(Ghost { model, x, z, y, yaw: c.a, loot: c.deloot || c.loot.is_some_and(|(_, hi)| hi > 0) });
            }
            continue;
        }
        // A spawn without a group places one of the objects of its event.
        let Some(kids) = placed.get(&p.group.to_ascii_lowercase()) else { continue };
        let Some(model) = kids.iter().find_map(|k| model_of(k, &mut g)) else { continue };
        // Boats float on the sea.
        let y = (height.sample(p.x, p.z) < sea).then_some(sea);
        g.list.push(Ghost { model, x: p.x, z: p.z, y, yaw: p.angle.unwrap_or(0.0), loot: false });
    }
    app.mission.ghosts = g;
}

/// The objects of the events to draw in a view, while the Mission mode shows the spawns.
pub fn ghosts_of(s: &MissionState, mode: Mode) -> Option<&Ghosts> {
    (mode == Mode::Mission && s.shown.contains(&PlaceKind::EventSpawn) && s.show_models && !s.ghosts.list.is_empty()).then_some(&s.ghosts)
}

pub fn prepare(app: &mut App, ctx: &egui::Context) {
    if app.doc.as_ref().is_none_or(|d| d.world.mission.is_none()) {
        if app.mission.dist_heat_key.take().is_some() {
            app.renderer.lock().unwrap().set_loot_heat(0, 0, Vec::new());
        }
        return;
    }
    dist_ui::sync_heatmap(app);
    if app.mode == Mode::Mission && app.mission.show_models {
        update_ghosts(app);
    }
    if app.mode == Mode::Mission || app.mission.open {
        let _ = places_now(app);
    }
    if app.mission.show_flags && app.mode == Mode::Mission {
        update_flags_texture(app, ctx);
    }
}

fn update_flags_texture(app: &mut App, ctx: &egui::Context) {
    let key = (rev(app), app.mission.flag_layer, app.mission.flag_bit);
    if app.mission.flags_key == Some(key) && app.mission.flags_tex.is_some() {
        return;
    }
    // While a stroke is painted the texture follows a few times a second.
    if app.mission.flag_stroke.is_some() && app.mission.flags_tex.is_some() && ctx.input(|i| i.time) % 0.2 > 0.05 {
        return;
    }
    let Some(a) = mission(app).and_then(|m| m.areaflags()) else { return };
    let step = a.width.div_ceil(1024).max(1);
    let (w, h) = (a.width.div_ceil(step), a.height.div_ceil(step));
    // Every flag of the layer shows in its colour; the one being painted stands out.
    let edited = 1u32 << app.mission.flag_bit.min(31);
    let palette: Vec<Color32> = (0..32).map(flag_color).collect();
    let mut img = egui::ColorImage::new([w as usize, h as usize], Color32::TRANSPARENT);
    let layer = app.mission.flag_layer;
    let mut colors: HashMap<u32, Color32> = HashMap::new();
    for py in 0..h {
        for px in 0..w {
            let mut v = 0u32;
            for dy in 0..step {
                for dx in 0..step {
                    v |= a.get(layer, px * step + dx, py * step + dy);
                }
            }
            if v == 0 {
                continue;
            }
            let c = *colors.entry(v).or_insert_with(|| {
                let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
                for (bit, col) in palette.iter().enumerate() {
                    if v >> bit & 1 != 0 {
                        r += col.r() as u32;
                        g += col.g() as u32;
                        b += col.b() as u32;
                        n += 1;
                    }
                }
                let (r, g, b) = ((r / n) as u8, (g / n) as u8, (b / n) as u8);
                if v & edited != 0 {
                    let e = palette[app.mission.flag_bit.min(31) as usize];
                    let mix = |x: u8, y: u8| ((x as u16 + y as u16 * 3) / 4) as u8;
                    Color32::from_rgba_unmultiplied(mix(r, e.r()), mix(g, e.g()), mix(b, e.b()), 200)
                } else {
                    Color32::from_rgba_unmultiplied(r, g, b, 95)
                }
            });
            // Image rows go from the north down.
            img.pixels[((h - 1 - py) * w + px) as usize] = c;
        }
    }
    let opts = egui::TextureOptions::NEAREST;
    match &mut app.mission.flags_tex {
        Some(tex) => tex.set(img, opts),
        None => app.mission.flags_tex = Some(ctx.load_texture("mission_flags", img, opts)),
    }
    app.mission.flags_key = Some(key);
}

fn ground(world: &dz_core::world::World, x: f32, z: f32) -> [f32; 3] {
    [x, world.height.sample(x, z) + 0.5, z]
}

/// A circle on the ground, as screen points.
fn ring(world: &dz_core::world::World, v: &crate::camera::View, x: f32, z: f32, r: f32) -> Vec<Pos2> {
    let n = if v.ortho { 40 } else { 28 };
    (0..=n).filter_map(|i| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let (px, pz) = (x + r * a.cos(), z + r * a.sin());
        v.project(ground(world, px, pz))
    }).collect()
}

/// Draws the places and the area flags over a view.
/// The objects of an event group around its spawn: a box turned the way the object looks,
/// filled when the object holds loot of the event, a line back to the spawn.
/// The box of each object an event places, seen from above, filled with the colour of the
/// event spawns (loot in the colour of loot), with a tick towards its front.
fn draw_event_objects(painter: &egui::Painter, v: &crate::camera::View, g: &Ghosts) {
    let half_x = (v.rect.width() * 0.5 + 40.0) * v.mpp;
    let half_z = (v.rect.height() * 0.5 + 40.0) * v.mpp;
    let event = kind_color(PlaceKind::EventSpawn);
    for gh in &g.list {
        if (gh.x - v.eye[0]).abs() > half_x || (gh.z - v.eye[2]).abs() > half_z {
            continue;
        }
        let info = &g.infos[gh.model as usize];
        let col = if gh.loot { Color32::from_rgb(255, 200, 110) } else { event };
        let (sn, cs) = gh.yaw.to_radians().sin_cos();
        let corner = |dx: f32, dz: f32| v.project([gh.x + dx * cs + dz * sn, 0.0, gh.z - dx * sn + dz * cs]);
        let (x0, x1, z0, z1) = (info.min[0].min(-0.5), info.max[0].max(0.5), info.min[2].min(-0.5), info.max[2].max(0.5));
        let pts: Vec<Pos2> = [(x0, z0), (x1, z0), (x1, z1), (x0, z1)].iter().filter_map(|(dx, dz)| corner(*dx, *dz)).collect();
        if pts.len() < 4 {
            continue;
        }
        if pts[0].distance(pts[2]) < 3.0 {
            painter.circle_filled(pts[0], 1.5, col);
            continue;
        }
        painter.add(egui::Shape::convex_polygon(pts, col.gamma_multiply(0.35), Stroke::new(1.2_f32, col)));
        if let (Some(m), Some(f)) = (corner((x0 + x1) * 0.5, z1 * 0.6), corner((x0 + x1) * 0.5, z1)) {
            painter.line_segment([m, f], Stroke::new(1.4_f32, col));
        }
    }
}

fn draw_group(painter: &egui::Painter, v: &crate::camera::View, world: &dz_core::world::World, x: f32, z: f32, children: &[places::GroupChild], selected: bool) {
    let Some(center) = v.project(ground(world, x, z)) else { return };
    for c in children {
        let [cx, cz] = c.world(x, z);
        let Some(s) = v.project(ground(world, cx, cz)) else { continue };
        let loot = c.deloot || c.loot.is_some_and(|(_, hi)| hi > 0);
        let col = if loot { Color32::from_rgb(255, 200, 110) } else { Color32::from_rgb(170, 170, 170) };
        painter.line_segment([center, s], Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(255, 200, 110, 70)));
        // About two by four metres, the size of a car, so the direction shows.
        let (sn, cs) = c.a.to_radians().sin_cos();
        let corner = |dx: f32, dz: f32| v.project(ground(world, cx + dx * cs + dz * sn, cz - dx * sn + dz * cs));
        let pts: Vec<Pos2> = [(-1.0, -2.0), (1.0, -2.0), (1.0, 2.0), (-1.0, 2.0)].iter().filter_map(|(dx, dz)| corner(*dx, *dz)).collect();
        if pts.len() == 4 && pts[0].distance(pts[2]) > 3.0 {
            if loot {
                painter.add(egui::Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 110), Stroke::new(1.0_f32, col)));
            } else {
                painter.add(egui::Shape::closed_line(pts, Stroke::new(1.0_f32, col)));
            }
            if let Some(f) = corner(0.0, 3.0) {
                painter.line_segment([s, f], Stroke::new(1.2_f32, col));
            }
        } else {
            painter.circle_filled(s, 2.0, col);
        }
        if selected {
            painter.text(s + vec2(6.0, 0.0), egui::Align2::LEFT_CENTER, &c.kind, egui::FontId::proportional(10.0), Color32::from_gray(225));
        }
    }
}

pub fn draw_map(app: &App, painter: &egui::Painter, v: &crate::camera::View, resp: &egui::Response) {
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    if world.mission.is_none() {
        return;
    }
    let active = app.mode == Mode::Mission;
    if app.mission.show_flags && active && v.ortho {
        if let (Some(tex), Some(a)) = (&app.mission.flags_tex, world.mission.as_ref().and_then(|m| m.areaflags())) {
            if let (Some(p0), Some(p1)) = (v.project([0.0, 0.0, a.world_height as f32]), v.project([a.world_width as f32, 0.0, 0.0])) {
                painter.image(tex.id(), egui::Rect::from_two_pos(p0, p1), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
    }
    // The places of the mission are shown in the Mission mode only, even with its window open.
    if !active {
        return;
    }
    dist_ui::draw_overlay(app, painter, v);
    let c = &app.mission.cache;
    if !c.valid {
        return;
    }
    let clip = v.rect.expand(40.0);
    let detail = !v.ortho || v.mpp < 4.0;
    // The outlines of what the events place, in the colour of the event spawns, under the
    // spawn markers: in the 2D view they show which objects come from an event.
    if v.ortho && detail {
        if let Some(g) = ghosts_of(&app.mission, app.mode) {
            draw_event_objects(painter, v, g);
        }
    }
    let max_dist = app.settings.mission_draw_distance;
    let half_x = if v.ortho { (v.rect.width() * 0.5 + 40.0) * v.mpp } else { 0.0 };
    let half_z = if v.ortho { (v.rect.height() * 0.5 + 40.0) * v.mpp } else { 0.0 };
    let pos_of = |x: f32, z: f32| if v.ortho { [x, 0.0, z] } else { ground(world, x, z) };
    for p in &c.list {
        let selected = app.mission.selected.as_ref() == Some(&p.at);
        if (!app.mission.shown.contains(&p.kind) || !territory_visible(&app.mission, p)) && !selected {
            continue;
        }
        if v.ortho {
            let pad = p.radius.max(10.0);
            if (p.x - v.eye[0]).abs() > half_x + pad || (p.z - v.eye[2]).abs() > half_z + pad {
                continue;
            }
        } else if !selected {
            let limit = max_dist + p.radius;
            let dx = p.x - v.eye[0];
            let dz = p.z - v.eye[2];
            if dx * dx + dz * dz > limit * limit {
                continue;
            }
        }
        let Some(s) = v.project(pos_of(p.x, p.z)) else { continue };
        let r_px = if p.radius > 0.0 {
            if v.ortho { p.radius / v.mpp.max(1e-4) } else { v.project(pos_of(p.x + p.radius, p.z)).map(|e| e.distance(s)).unwrap_or(0.0) }
        } else {
            0.0
        };
        if !clip.expand(r_px).contains(s) {
            continue;
        }
        let col = if selected { Color32::WHITE } else { place_color(p) };
        if p.kind == PlaceKind::MapGroup && !selected {
            if detail { painter.circle_filled(s, 1.8, col); }
            continue;
        }
        if p.radius > 0.0 && r_px > 3.0 {
            let stroke = Stroke::new(if selected { 2.0_f32 } else { 1.2 }, col);
            if v.ortho {
                painter.circle_stroke(s, r_px, stroke);
            } else {
                let pts = ring(world, v, p.x, p.z, p.radius);
                painter.add(egui::Shape::line(pts, stroke));
            }
        }
        if let Some(size) = p.size {
            let (hx, hz) = (size[0] * 0.5, size[2] * 0.5);
            let a = p.angle.unwrap_or(0.0).to_radians();
            let (sn, cs) = a.sin_cos();
            let corner = |dx: f32, dz: f32| v.project(pos_of(p.x + dx * cs + dz * sn, p.z - dx * sn + dz * cs));
            let pts: Vec<Pos2> = [(-hx, -hz), (hx, -hz), (hx, hz), (-hx, hz), (-hx, -hz)].iter().filter_map(|(dx, dz)| corner(*dx, *dz)).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.4_f32, col)));
        }
        // The objects the group of a static event spawn places around it.
        if let Some((_, _, children)) = p.sub.as_ref().and_then(|g| c.groups.get(&g.to_ascii_lowercase())) {
            if (detail || selected) && !app.mission.show_models {
                draw_group(painter, v, world, p.x, p.z, children, selected);
            }
        }
        painter.circle_filled(s, if selected { 5.5 } else { 3.5 }, col);
        painter.circle_stroke(s, if selected { 5.5 } else { 3.5 }, Stroke::new(1.0_f32, Color32::from_black_alpha(160)));
        if let Some(a) = p.angle.filter(|_| p.kind == PlaceKind::EventSpawn && detail) {
            let (sn, cs) = a.to_radians().sin_cos();
            if let Some(e) = v.project(pos_of(p.x + sn * 8.0, p.z + cs * 8.0)) {
                painter.line_segment([s, e], Stroke::new(1.2_f32, col));
            }
        }
        if selected || (detail && (v.ortho && v.mpp < 1.5 || !v.ortho && s.distance(v.rect.center()) < 250.0)) {
            painter.text(s + vec2(7.0, -2.0), egui::Align2::LEFT_CENTER, &p.label, egui::FontId::proportional(11.0), Color32::WHITE);
        }
    }
    // The flag brush.
    if active && app.mission.tool == MapTool::Flags {
        if let Some(m) = resp.hover_pos() {
            let (o, d) = v.ray(m);
            if let Some(h) = crate::viewport::terrain_hit(&world.height, o, d, v.ortho) {
                let pts = ring(world, v, h[0], h[2], app.mission.flag_radius);
                painter.add(egui::Shape::line(pts, Stroke::new(1.5_f32, flag_color(app.mission.flag_bit))));
            }
        }
    }
}

/// Mouse and keys on the map in the Mission mode.
pub fn map_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &crate::camera::View, hit: Option<[f32; 3]>, mouse: Pos2) {
    if mission(app).is_none() {
        return;
    }
    let (pressed, down, del, esc, shift) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.key_pressed(egui::Key::Delete), i.key_pressed(egui::Key::Escape), i.modifiers.shift));
    let typing = ctx.wants_keyboard_input();
    if esc && !typing {
        app.mission.selected = None;
    }
    if del && !typing && app.mission.selected.is_some() {
        delete_selected(app);
        return;
    }
    let world_hit = hit.map(|h| [h[0], h[2]]);
    match app.mission.tool {
        MapTool::Flags => {
            let on_view = resp.is_pointer_button_down_on() || app.mission.flag_stroke.is_some();
            if down && on_view {
                if let Some([x, z]) = world_hit {
                    paint_flags(app, x, z, shift || app.mission.flag_erase);
                }
            } else if !down && app.mission.flag_stroke.is_some() {
                finish_flag_stroke(app);
            }
        }
        MapTool::Select => select_input(app, resp, v, world_hit, mouse, pressed, down),
        tool => {
            if resp.clicked() {
                if let Some([x, z]) = world_hit {
                    add_place(app, tool, x, z);
                }
            }
        }
    }
}

fn select_input(app: &mut App, resp: &egui::Response, v: &crate::camera::View, hit: Option<[f32; 2]>, mouse: Pos2, pressed: bool, down: bool) {
    if let Some((at, off, first)) = app.mission.drag.take() {
        if down {
            if let Some([x, z]) = hit {
                let e = mission_mut(app).and_then(|m| places::move_to(m, &at, x + off[0], z + off[1], None));
                // The first edit holds the state before the drag.
                app.mission.drag = Some((at, off, first.or(e)));
            } else {
                app.mission.drag = Some((at, off, first));
            }
            return;
        }
        push(app, &t("Move"), first.into_iter().collect());
        return;
    }
    if pressed && resp.hovered() {
        let world = &app.doc.as_ref().unwrap().world;
        let max_dist = app.settings.mission_draw_distance;
        let half_x = if v.ortho { (v.rect.width() * 0.5 + 20.0) * v.mpp } else { 0.0 };
        let half_z = if v.ortho { (v.rect.height() * 0.5 + 20.0) * v.mpp } else { 0.0 };
        let visible = |p: &Place| app.mission.shown.contains(&p.kind) && territory_visible(&app.mission, p);
        let picked_dot = app.mission.cache.list.iter().filter(|p| visible(p)).filter_map(|p| {
            if v.ortho {
                if (p.x - v.eye[0]).abs() > half_x || (p.z - v.eye[2]).abs() > half_z { return None; }
            } else {
                let limit = max_dist + p.radius;
                let (dx, dz) = (p.x - v.eye[0], p.z - v.eye[2]);
                if dx * dx + dz * dz > limit * limit { return None; }
            }
            let pos = if v.ortho { [p.x, 0.0, p.z] } else { ground(world, p.x, p.z) };
            let s = v.project(pos)?;
            let d = s.distance(mouse);
            (d < 10.0).then_some((p, d))
        }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(p, _)| p);
        let picked = picked_dot.or_else(|| {
            let [hx, hz] = hit?;
            app.mission.cache.list.iter()
                .filter(|p| visible(p) && p.kind == PlaceKind::Territory && p.radius > 0.0)
                .filter(|p| (hx - p.x).hypot(hz - p.z) <= p.radius)
                .min_by(|a, b| a.radius.total_cmp(&b.radius))
        });
        match picked {
            Some(p) => {
                let off = hit.map_or([0.0, 0.0], |[hx, hz]| [p.x - hx, p.z - hz]);
                let at = p.at.clone();
                app.mission.selected = Some(at.clone());
                app.mission.drag = Some((at, off, None));
            }
            None => app.mission.selected = None,
        }
    }
}

fn add_place(app: &mut App, tool: MapTool, x: f32, z: f32) {
    let s = &app.mission;
    let (event, section, group) = (s.event.trim().to_string(), s.spawn_section.clone(), s.spawn_group.trim().to_string());
    let event_group = s.event_group.trim().to_string();
    let (zfile, zt, zname, zr, zs, zd) = (s.zone_file.clone(), s.zone_territory, s.zone_name.clone(), s.zone_radius, s.zone_static, s.zone_dynamic);
    let (aname, ar, tsize) = (s.area_name.clone(), s.area_radius, s.trigger_size);
    let y = app.doc.as_ref().map(|d| d.world.height.sample(x, z) - d.world.meta.sea_level).unwrap_or(0.0);
    let Some(m) = mission_mut(app) else { return };
    let (label, edits) = match tool {
        MapTool::EventSpawn => {
            if event.is_empty() {
                app.warn(t("Choose the event first."));
                return;
            }
            if event_group.is_empty() { (t("Add event spawn"), places::add_event_spawn(m, &event, x, z, 0.0)) } else { (t("Add event spawn"), places::add_group_spawn(m, &event, &event_group, x, z, y)) }
        }
        MapTool::PlayerSpawn => (t("Add player spawn"), places::add_player_spawn(m, &section, if group.is_empty() { "Spawn" } else { &group }, x, z)),
        MapTool::Zone => (t("Add zone"), places::add_zone(m, &zfile, zt, places::zone(&zname, x, z, zr, zs[0], zs[1], zd[0], zd[1]))),
        MapTool::Area => (t("Add effect area"), vec![places::add_json(m, "cfgeffectarea.json", "Areas", places::effect_area(&aname, x, z, ar))]),
        MapTool::SafePosition => (t("Add safe position"), vec![places::add_json(m, "cfgeffectarea.json", "SafePositions", serde_json::json!([ (x * 10.0).round() / 10.0, (z * 10.0).round() / 10.0 ]))]),
        MapTool::Trigger => (t("Add trigger"), vec![places::add_json(m, "cfgundergroundtriggers.json", "Triggers", places::trigger(x, y + tsize[1] * 0.5, z, tsize))]),
        _ => return,
    };
    push(app, &label, edits);
    // Select what was added: the nearest place of that kind.
    let kind = match tool {
        MapTool::EventSpawn => PlaceKind::EventSpawn,
        MapTool::PlayerSpawn => PlaceKind::PlayerSpawn,
        MapTool::Zone => PlaceKind::Territory,
        MapTool::Area => PlaceKind::EffectArea,
        MapTool::SafePosition => PlaceKind::SafePosition,
        _ => PlaceKind::Trigger,
    };
    app.mission.shown.insert(kind);
    let added = places_now(app).iter().filter(|p| p.kind == kind).min_by(|a, b| (a.x - x).hypot(a.z - z).total_cmp(&(b.x - x).hypot(b.z - z))).map(|p| p.at.clone());
    app.mission.selected = added;
}

fn make_areaflags(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    let meta = doc.world.meta.clone();
    let Some(m) = mission_mut(app) else { return };
    let (u, v) = (m.limits("usageflags").len(), m.limits("valueflags").len());
    let e = mission::file_edit(m, "areaflags.map", |m| m.put("areaflags.map", mission::FileData::AreaFlags(mission::templates::blank_areaflags(&meta, u, v))));
    push(app, &t("Area flags"), vec![e]);
}

fn paint_flags(app: &mut App, x: f32, z: f32, erase: bool) {
    let (layer, bit, radius) = (app.mission.flag_layer, app.mission.flag_bit, app.mission.flag_radius);
    let layer_idx = usize::from(layer == FlagLayer::Value);
    let excl = app.mission.flag_exclusive_mask[layer_idx];
    let clear_mask = if !erase && (excl & (1u32.checked_shl(bit).unwrap_or(0)) != 0) { excl } else { 0 };
    let stroke = app.mission.flag_stroke.get_or_insert_with(|| FlagStroke { layer, blocks: HashMap::new() });
    let Some(a) = app.doc.as_mut().and_then(|d| d.world.mission.as_deref_mut()).and_then(|m| m.areaflags_mut()) else { return };
    let (cw, ch) = a.cell_size();
    let x0 = ((x - radius) / cw).floor().max(0.0) as u32;
    let y0 = ((z - radius) / ch).floor().max(0.0) as u32;
    let x1 = (((x + radius) / cw).ceil().max(0.0) as u32).min(a.width);
    let y1 = (((z + radius) / ch).ceil().max(0.0) as u32).min(a.height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    // Keep the blocks as they were before the stroke first touches them.
    for by in y0 / FLAG_BLOCK..=(y1 - 1) / FLAG_BLOCK {
        for bx in x0 / FLAG_BLOCK..=(x1 - 1) / FLAG_BLOCK {
            stroke.blocks.entry((bx, by)).or_insert_with(|| {
                let (bx0, by0) = (bx * FLAG_BLOCK, by * FLAG_BLOCK);
                a.copy_rect(layer, bx0, by0, (bx0 + FLAG_BLOCK).min(a.width), (by0 + FLAG_BLOCK).min(a.height))
            });
        }
    }
    let r2 = radius * radius;
    let n = a.paint_exclusive(layer, bit, !erase, clear_mask, x0, y0, x1, y1, |cx, cz| (cx - x).powi(2) + (cz - z).powi(2) <= r2);
    if n > 0 {
        if let Some(m) = mission_mut(app) { m.touch("areaflags.map"); }
    }
}

fn carve_overlapping_flags(app: &mut App, layer: FlagLayer, active_bit: u32, excl_mask: u32) {
    let mut edits = Vec::new();
    let active_mask = 1u32.checked_shl(active_bit).unwrap_or(0);
    {
        let Some(a) = app.doc.as_mut().and_then(|d| d.world.mission.as_deref_mut()).and_then(|m| m.areaflags_mut()) else { return };
        let (w, h) = (a.width, a.height);
        for by in 0..h.div_ceil(FLAG_BLOCK) {
            for bx in 0..w.div_ceil(FLAG_BLOCK) {
                let (x0, y0) = (bx * FLAG_BLOCK, by * FLAG_BLOCK);
                let (x1, y1) = ((x0 + FLAG_BLOCK).min(w), (y0 + FLAG_BLOCK).min(h));
                let mut before: Option<Vec<u32>> = None;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let v = a.get(layer, x, y);
                        let hit = v & excl_mask;
                        if hit.count_ones() > 1 {
                            if before.is_none() {
                                before = Some(a.copy_rect(layer, x0, y0, x1, y1));
                            }
                            let keep = if hit & active_mask != 0 {
                                active_mask
                            } else {
                                1u32 << (31 - hit.leading_zeros())
                            };
                            a.set(layer, x, y, (v & !excl_mask) | keep);
                        }
                    }
                }
                if let Some(values) = before {
                    edits.push(MissionEdit::Flags { layer, rect: [x0, y0, x1, y1], values });
                }
            }
        }
    }
    if edits.is_empty() {
        app.info(t("No overlapping cells among the ticked flags."));
    } else {
        if let Some(m) = mission_mut(app) { m.touch("areaflags.map"); }
        app.mission.flags_key = None;
        push(app, &t("Carve overlapping"), edits);
    }
}

fn finish_flag_stroke(app: &mut App) {
    let Some(stroke) = app.mission.flag_stroke.take() else { return };
    let Some(a) = mission(app).and_then(|m| m.areaflags()) else { return };
    let mut edits = Vec::new();
    for ((bx, by), values) in stroke.blocks {
        let (x0, y0) = (bx * FLAG_BLOCK, by * FLAG_BLOCK);
        let (x1, y1) = ((x0 + FLAG_BLOCK).min(a.width), (y0 + FLAG_BLOCK).min(a.height));
        if a.copy_rect(stroke.layer, x0, y0, x1, y1) != values {
            edits.push(MissionEdit::Flags { layer: stroke.layer, rect: [x0, y0, x1, y1], values });
        }
    }
    app.mission.flags_key = None;
    push(app, &t("Paint area flags"), edits);
}

/// Shows the brush of the flag tool in the 3D view.
pub fn brush(app: &App, h: [f32; 3]) -> Option<crate::render::BrushView> {
    (app.mode == Mode::Mission && app.mission.tool == MapTool::Flags).then(|| {
        let c = flag_color(app.mission.flag_bit);
        crate::render::BrushView { x: h[0], z: h[2], radius: app.mission.flag_radius, falloff: 0.0, color: [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0], shape: 0 }
    })
}

// ---------------------------------------------------------------- shared UI helpers



fn accent_button(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text.into()).color(theme::pal().on_accent))
            .fill(theme::pal().accent)
            .stroke(Stroke::NONE)
            .min_size(vec2(0.0, 24.0)),
    )
}

fn danger_button(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text.into()).color(theme::pal().danger))
            .min_size(vec2(0.0, 24.0)),
    )
}

fn std_button(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.add(egui::Button::new(text.into()).min_size(vec2(0.0, 24.0)))
}

fn dark_box<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::pal().card)
        .stroke(Stroke::new(1.0_f32, theme::pal().border))
        .corner_radius(theme::round().window)
        .inner_margin(egui::Margin::same(4))
        .show(ui, add)
        .inner
}

fn empty_card(ui: &mut egui::Ui, icon: &str, text: &str) {
    theme::card(ui, theme::pal().border, |ui| {
        let mut job = egui::text::LayoutJob::default();
        job.append(icon, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.5), color: theme::pal().text_dim, ..Default::default() });
        job.append(text, 6.0, egui::TextFormat { font_id: icons::strong(13.0), color: theme::pal().text_dim, ..Default::default() });
        ui.label(job);
    });
}

fn missing_file_card(ui: &mut egui::Ui, file: &str, make_label: &str) -> bool {
    let mut make = false;
    theme::card(ui, theme::pal().border, |ui| {
        let mut job = egui::text::LayoutJob::default();
        job.append(icons::FILE_CODE, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(15.0), color: theme::pal().text_dim, ..Default::default() });
        job.append(&tf("The mission has no {0}", &[file]), 6.0, egui::TextFormat { font_id: icons::strong(13.5), color: theme::pal().text_bright, ..Default::default() });
        ui.label(job);
        if let Some(help) = file_help(file) {
            ui.add_space(2.0);
            crate::panels::about(ui, &t(help));
        }
        ui.add_space(6.0);
        if accent_button(ui, icons::with(icons::PLUS, make_label)).clicked() {
            make = true;
        }
    });
    make
}

// ---------------------------------------------------------------- generic editors

/// The attributes (and the text) of an element as editable rows. Returns whether it changed.
pub fn attrs_ui(ui: &mut egui::Ui, el: &mut Element, id: &str) -> bool {
    let before = el.clone();
    let mut remove = None;
    egui::Grid::new(("attrs", id)).num_columns(3).spacing(vec2(6.0, 2.0)).show(ui, |ui| {
        for (i, (k, v)) in el.attrs.iter_mut().enumerate() {
            ui.label(RichText::new(k.as_str()).monospace().color(theme::pal().text_dim));
            ui.add(egui::TextEdit::singleline(v).desired_width(180.0));
            if ui.small_button(icons::X).on_hover_text(t("Remove")).clicked() { remove = Some(i); }
            ui.end_row();
        }
    });
    if let Some(i) = remove { el.attrs.remove(i); }
    let leaf = !el.children.iter().any(|n| matches!(n, Node::Element(_)));
    if leaf && (el.children.iter().any(|n| matches!(n, Node::Text(_))) || el.attrs.is_empty()) {
        let mut text = el.text();
        if ui.add(egui::TextEdit::singleline(&mut text).hint_text(t("Text")).desired_width(240.0)).changed() { el.set_text(text); }
    }
    let key = egui::Id::new(("new_attr", id));
    let mut name: String = ui.data_mut(|d| d.get_temp(key).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut name).hint_text(t("New attribute")).desired_width(110.0));
        if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(icons::PLUS).small()).clicked() {
            el.set_attr(name.trim(), "");
            name.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(key, name));
    *el != before
}

fn element_title(e: &Element) -> String {
    let mut s = format!("<{}", e.name);
    for (k, v) in e.attrs.iter().take(3) {
        s += &format!(" {k}=\"{v}\"");
    }
    if e.attrs.len() > 3 { s += " ..."; }
    let leaf = !e.children.iter().any(|n| matches!(n, Node::Element(_)));
    if leaf {
        let text = e.text();
        if !text.trim().is_empty() { s += &format!(">{}", text.trim()); }
    }
    s + ">"
}

/// An element with all below it as a tree: attributes, text and children, each to change,
/// copy, remove or add to. Returns whether it changed.
pub fn tree_ui(ui: &mut egui::Ui, el: &mut Element, id: &str) -> bool {
    let before = el.clone();
    attrs_ui(ui, el, id);
    let mut action: Option<(usize, u8)> = None;
    for (i, n) in el.children.iter_mut().enumerate() {
        match n {
            Node::Element(c) => {
                let cid = format!("{id}/{i}");
                ui.horizontal(|ui| {
                    if ui.small_button(icons::COPY).on_hover_text(t("Duplicate")).clicked() { action = Some((i, 1)); }
                    if ui.small_button(icons::TRASH).on_hover_text(t("Remove")).clicked() { action = Some((i, 2)); }
                    egui::CollapsingHeader::new(RichText::new(element_title(c)).monospace().size(11.5)).id_salt(&cid).show(ui, |ui| { tree_ui(ui, c, &cid); });
                });
            }
            Node::Comment(c) => {
                ui.label(RichText::new(format!("<!--{}-->", c.trim().lines().next().unwrap_or(""))).small().color(Color32::from_rgb(110, 150, 110)));
            }
            _ => {}
        }
    }
    match action {
        Some((i, 1)) => { let c = el.children[i].clone(); el.children.insert(i + 1, c); }
        Some((i, 2)) => { el.children.remove(i); }
        _ => {}
    }
    let key = egui::Id::new(("new_child", id));
    let mut name: String = ui.data_mut(|d| d.get_temp(key).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut name).hint_text(t("New element")).desired_width(110.0));
        if ui.add_enabled(!name.trim().is_empty() && !name.contains(' '), egui::Button::new(icons::PLUS).small()).clicked() {
            el.push(Element::new(name.trim()));
            name.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(key, name));
    *el != before
}

/// A JSON value to edit: switches, numbers, text, lists and objects. Returns whether it changed.
pub fn json_ui(ui: &mut egui::Ui, v: &mut serde_json::Value, id: &str) -> bool {
    json_ui_filtered(ui, v, id, "")
}

fn json_matches(key: Option<&str>, v: &serde_json::Value, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if let Some(k) = key {
        if k.to_ascii_lowercase().contains(needle) {
            return true;
        }
    }
    match v {
        serde_json::Value::Object(o) => o.iter().any(|(k, x)| json_matches(Some(k), x, needle)),
        serde_json::Value::Array(a) => a.iter().any(|x| json_matches(None, x, needle)),
        serde_json::Value::String(s) => s.to_ascii_lowercase().contains(needle),
        _ => false,
    }
}

fn json_ui_filtered(ui: &mut egui::Ui, v: &mut serde_json::Value, id: &str, needle: &str) -> bool {
    use serde_json::Value;
    let mut changed = false;
    match v {
        Value::Object(o) => {
            egui::Grid::new(("json", id)).num_columns(2).spacing(vec2(8.0, 3.0)).striped(true).show(ui, |ui| {
                for (k, x) in o.iter_mut() {
                    let key_hit = !needle.is_empty() && k.to_ascii_lowercase().contains(needle);
                    if !needle.is_empty() && !key_hit && !json_matches(Some(k), x, needle) {
                        continue;
                    }
                    let child_needle = if key_hit { "" } else { needle };
                    ui.label(RichText::new(k.as_str()).color(if key_hit { theme::pal().text_bright } else { theme::pal().text_dim }));
                    let cid = format!("{id}/{k}");
                    match x {
                        Value::Object(_) | Value::Array(_) => {
                            ui.vertical(|ui| {
                                let mut hdr = egui::CollapsingHeader::new(summary(x)).id_salt(&cid);
                                if !needle.is_empty() {
                                    hdr = hdr.open(Some(true));
                                }
                                hdr.show(ui, |ui| { changed |= json_ui_filtered(ui, x, &cid, child_needle); });
                            });
                        }
                        _ => changed |= json_leaf(ui, x),
                    }
                    ui.end_row();
                }
            });
        }
        Value::Array(a) => {
            let mut remove = None;
            let simple = a.iter().all(|x| !x.is_object() && !x.is_array());
            if simple {
                ui.horizontal_wrapped(|ui| {
                    for (i, x) in a.iter_mut().enumerate() {
                        changed |= json_leaf(ui, x);
                        if ui.small_button(icons::X).clicked() { remove = Some(i); }
                    }
                    if ui.small_button(icons::PLUS).clicked() {
                        let next = a.last().cloned().unwrap_or(Value::from(0));
                        a.push(next);
                        changed = true;
                    }
                });
            } else {
                for (i, x) in a.iter_mut().enumerate() {
                    if !needle.is_empty() && !json_matches(None, x, needle) {
                        continue;
                    }
                    let cid = format!("{id}/{i}");
                    ui.horizontal(|ui| {
                        if ui.small_button(icons::TRASH).clicked() { remove = Some(i); }
                        let mut hdr = egui::CollapsingHeader::new(format!("#{} {}", i + 1, summary(x))).id_salt(&cid);
                        if !needle.is_empty() {
                            hdr = hdr.open(Some(true));
                        }
                        hdr.show(ui, |ui| { changed |= json_ui_filtered(ui, x, &cid, needle); });
                    });
                }
                if ui.small_button(icons::with(icons::PLUS, &t("Add"))).clicked() {
                    let next = a.last().cloned().unwrap_or(Value::Object(Default::default()));
                    a.push(next);
                    changed = true;
                }
            }
            if let Some(i) = remove { a.remove(i); changed = true; }
        }
        _ => changed |= json_leaf(ui, v),
    }
    changed
}

fn summary(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Object(o) => {
            let name = ["AreaName", "name", "Name", "Type"].iter().find_map(|k| o.get(*k).and_then(|x| x.as_str())).unwrap_or("");
            format!("{{{}}} {name}", o.len())
        }
        serde_json::Value::Array(a) => format!("[{}]", a.len()),
        other => other.to_string(),
    }
}

fn json_leaf(ui: &mut egui::Ui, x: &mut serde_json::Value) -> bool {
    use serde_json::Value;
    match x {
        Value::Bool(b) => ui.checkbox(b, "").changed(),
        Value::Number(n) => {
            let float = n.is_f64();
            let mut f = n.as_f64().unwrap_or(0.0);
            let r = ui.add(egui::DragValue::new(&mut f).speed(if float { 0.01 } else { 1.0 }).max_decimals(6));
            if r.changed() {
                mission::json::set_number(x, if float { f } else { f.round() });
                true
            } else {
                false
            }
        }
        Value::String(s) => ui.add(egui::TextEdit::singleline(s).desired_width(220.0)).changed(),
        Value::Null => {
            ui.weak("null");
            false
        }
        _ => false,
    }
}

/// A number held in an attribute, as a drag field that keeps the text when unchanged.
fn num_attr(ui: &mut egui::Ui, el: &mut Element, attr: &str, speed: f64) -> bool {
    let Some(mut v) = el.attr_f64(attr) else {
        ui.weak("-");
        return false;
    };
    let decimals = el.attr(attr).and_then(|s| s.split('.').nth(1)).map(|d| d.len()).unwrap_or(0).max(if speed < 1.0 { 2 } else { 0 });
    if ui.add(egui::DragValue::new(&mut v).speed(speed).max_decimals(decimals.max(1))).changed() {
        let text = if decimals == 0 { format!("{}", v.round() as i64) } else { format!("{v:.decimals$}") };
        el.set_attr(attr, text);
        true
    } else {
        false
    }
}

/// A number held as the text of a child element.
fn num_text(ui: &mut egui::Ui, el: &mut Element, child: &str, speed: f64) -> bool {
    let Some(c) = el.child_mut(child) else {
        ui.weak("-");
        return false;
    };
    let text = c.text();
    let Some(mut v) = mission::xml::parse_num(&text) else {
        let mut s = text.clone();
        if ui.add(egui::TextEdit::singleline(&mut s).desired_width(80.0)).changed() { c.set_text(s); return true; }
        return false;
    };
    let decimals = text.trim().split('.').nth(1).map(|d| d.len()).unwrap_or(0);
    if ui.add(egui::DragValue::new(&mut v).speed(speed).max_decimals(decimals.max(1))).changed() {
        c.set_text(if decimals == 0 { format!("{}", v.round() as i64) } else { format!("{v:.decimals$}") });
        true
    } else {
        false
    }
}

/// Indexes of the element children of `e` that `keep` accepts, with the elements.
fn element_indexes(e: &Element, keep: impl Fn(&Element) -> bool) -> Vec<usize> {
    e.children.iter().enumerate().filter(|(_, n)| matches!(n, Node::Element(c) if keep(c))).map(|(i, _)| i).collect()
}

fn el_name(e: &Element) -> String {
    e.attr("name").or(e.attr("type")).or(e.attr("path")).map(str::to_string).unwrap_or_else(|| element_title(e))
}

/// The children of the root of a file as a list to search and pick from, with the picked one
/// below as a tree to edit. `names` limits the list to elements of those names.
fn element_list(app: &mut App, ui: &mut egui::Ui, file: &str, names: &[&str], height: f32) {
    let Some(doc) = app.doc.as_ref().and_then(|d| d.world.mission.as_deref()).and_then(|m| m.xml(file)) else {
        empty_card(ui, icons::FILE_CODE, &tf("The mission has no {0}", &[file]));
        return;
    };
    let filter = app.mission.list_filter.to_lowercase();
    let all = element_indexes(&doc.root, |e| names.is_empty() || names.contains(&e.name.as_str()));
    let shown: Vec<(usize, String)> = all.iter().filter_map(|&i| {
        let Node::Element(e) = &doc.root.children[i] else { return None };
        let n = el_name(e);
        (filter.is_empty() || n.to_lowercase().contains(&filter)).then_some((i, n))
    }).collect();
    let mut sel = app.mission.list_sel.get(file).copied().filter(|i| all.contains(i));
    let mut add: Option<Element> = None;
    let mut remove = None;
    theme::card(ui, theme::pal().border, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.mission.list_filter).hint_text(format!("{} {}", icons::MAGNIFYING_GLASS, t("Search..."))).desired_width(190.0));
            ui.label(RichText::new(tf("{0} of {1}", &[&shown.len().to_string(), &all.len().to_string()])).small().color(theme::pal().text_dim));
            if let Some(n) = names.first() {
                if accent_button(ui, icons::with(icons::PLUS, &t("New"))).clicked() { add = Some(Element::new(*n).with_attr("name", "New")); }
            }
            if let Some(i) = sel {
                if std_button(ui, icons::with(icons::COPY, &t("Duplicate"))).clicked() {
                    if let Node::Element(e) = &doc.root.children[i] { add = Some(e.clone()); }
                }
                if danger_button(ui, icons::with(icons::TRASH, &t("Delete"))).clicked() { remove = Some(i); }
            }
        });
    });
    ui.add_space(4.0);
    dark_box(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(("list", file)).max_height(height).auto_shrink([false, true]).show_rows(ui, 22.0, shown.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, n) in &shown[range] {
                if theme::list_row(ui, sel == Some(*i), icons::TAG, theme::pal().kind_model, n, "").clicked() {
                    sel = Some(*i);
                }
            }
        });
    });
    if let Some(s) = sel { app.mission.list_sel.insert(file.to_string(), s); }
    ui.add_space(6.0);
    if let Some(i) = sel {
        if let Some(Node::Element(e)) = mission(app).and_then(|m| m.xml(file)).and_then(|d| d.root.children.get(i)) {
            let mut copy = e.clone();
            let original = e.clone();
            dark_box(ui, |ui| {
                let tree_h = (ui.available_height() - 4.0).max(60.0);
                egui::ScrollArea::vertical().id_salt(("tree", file)).max_height(tree_h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(RichText::new(element_title(&copy)).monospace().color(theme::pal().text_bright).strong());
                    ui.add_space(4.0);
                    tree_ui(ui, &mut copy, &format!("{file}#{i}"));
                });
            });
            if copy != original {
                edit_el(app, &t("Edit"), file, &[i], |e| *e = copy);
            }
        }
    }
    if let Some(e) = add {
        let at = sel.map(|i| i + 1);
        let edits: Vec<_> = mission_mut(app).and_then(|m| mission::insert_child(m, file, &[], at, e)).into_iter().collect();
        push(app, &t("Add"), edits);
        if let Some(i) = at { app.mission.list_sel.insert(file.to_string(), i); }
    }
    if let Some(i) = remove {
        let edits: Vec<_> = mission_mut(app).and_then(|m| mission::remove_child(m, file, &[], i)).into_iter().collect();
        push(app, &t("Delete"), edits);
    }
}

// ---------------------------------------------------------------- the window

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.mission.open || app.doc.is_none() {
        return;
    }
    settle(app, ctx);
    let mut open = app.mission.open;
    let mut own = app.mission.own_window;
    let title = icons::with(icons::FLAG_BANNER, &t("Mission editor"));
    crate::theme::PopupWindow::new(egui::Id::new("mission_editor_popup"), &title)
        .default_size([1040.0, 680.0])
        .min_size([520.0, 320.0])
        .show_with_own(ctx, &mut open, Some(&mut own), |ui| {
            settle(app, ui.ctx());
            window_body(app, ui);
        });
    app.mission.open = open;
    app.mission.own_window = own;
}

fn window_body(app: &mut App, ui: &mut egui::Ui) {
    let has_mission = mission(app).is_some();
    if has_mission {
        let _ = class_index(app);
    }
    if !has_mission && app.mission.tab != Tab::Overview {
        app.mission.tab = Tab::Overview;
    }
    // Cached error/warning indicator for the Check nav item.
    let (err_n, warn_n) = app.mission.issues.as_ref().map(|(_, list)| {
        let e = list.iter().filter(|i| i.level == mission::validate::Level::Error).count();
        let w = list.iter().filter(|i| i.level == mission::validate::Level::Warning).count();
        (e, w)
    }).unwrap_or((0, 0));

    let nav_groups: [&[Tab]; 4] = [
        &[Tab::Overview, Tab::Check],
        &[Tab::Types, Tab::Events, Tab::Spawnable, Tab::Distribution, Tab::Economy],
        &[Tab::Players, Tab::Territories, Tab::Areas, Tab::MapGroups, Tab::Flags],
        &[Tab::Weather, Tab::Gameplay, Tab::Messages, Tab::Init, Tab::Files],
    ];

    let nav_h = ui.available_height().max(240.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(190.0, nav_h), egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
            dark_box(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("mission_nav").max_height((nav_h - 10.0).max(160.0)).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (gi, group) in nav_groups.iter().enumerate() {
                        if gi > 0 {
                            ui.add_space(4.0);
                            ui.separator();
                            ui.add_space(4.0);
                        }
                        for &tab in *group {
                            let enabled = has_mission || tab == Tab::Overview;
                            let active = app.mission.tab == tab;
                            let (tint, badge) = if tab == Tab::Check && err_n > 0 {
                                (theme::pal().error, err_n.to_string())
                            } else if tab == Tab::Check && warn_n > 0 {
                                (theme::pal().warn, warn_n.to_string())
                            } else {
                                (tab.tint(), String::new())
                            };
                            let clicked = ui.add_enabled_ui(enabled, |ui| {
                                theme::SideRow::new(active, tab.icon(), &tab.title())
                                    .icon_color(tint)
                                    .badge(&badge)
                                    .height(28.0)
                                    .show(ui)
                                    .clicked()
                            }).inner;
                            if clicked {
                                app.mission.tab = tab;
                                app.mission.list_filter.clear();
                            }
                        }
                    }
                });
            });
        });
        ui.add_space(6.0);
        ui.vertical(|ui| {
            match app.mission.tab {
                Tab::Overview => overview_tab(app, ui),
                Tab::Types => types_tab(app, ui),
                Tab::Events => events_tab(app, ui),
                Tab::Spawnable => spawnable_tab(app, ui),
                Tab::Distribution => dist_ui::tab(app, ui),
                Tab::Players => players_tab(app, ui),
                Tab::Territories => territories_tab(app, ui),
                Tab::Areas => areas_tab(app, ui),
                Tab::Weather => weather_tab(app, ui),
                Tab::Economy => economy_tab(app, ui),
                Tab::Gameplay => json_file_ui(app, ui, "cfggameplay.json"),
                Tab::Messages => messages_tab(app, ui),
                Tab::MapGroups => map_groups_tab(app, ui),
                Tab::Flags => flags_tab(app, ui),
                Tab::Init => init_tab(app, ui),
                Tab::Files => files_tab(app, ui),
                Tab::Check => check_tab(app, ui),
            }
        });
    });
}

/// What each file of a mission is for.
pub const FILES: [(&str, &str); 27] = [
    ("init.c", "Script the server runs: starts the economy, sets the date, gives new characters their items."),
    ("cfgeconomycore.xml", "Root classes of the economy, its defaults and logging, and the extra files it reads (ce folders)."),
    ("cfgenvironment.xml", "Animal and infected territories: which files in env each kind of animal uses."),
    ("cfgeventgroups.xml", "Groups of objects spawned together by an event, as a train with its wagons."),
    ("cfgeventspawns.xml", "Where on the map each event may spawn, with optional zones and groups."),
    ("cfgplayerspawnpoints.xml", "Where new players spawn (fresh), after changing servers (hop) and after travel."),
    ("cfgrandompresets.xml", "Named sets of cargo and attachments, with chances, used by spawnable types."),
    ("cfgspawnabletypes.xml", "Cargo, attachments and damage items spawn with; hoarder containers."),
    ("cfgweather.xml", "Weather: overcast, fog, rain, wind, snowfall and storms, with their limits."),
    ("cfgignorelist.xml", "Types the economy leaves alone at cleanup."),
    ("cfglimitsdefinition.xml", "Names of the categories, tags, usage and value flags the other files may use."),
    ("cfglimitsdefinitionuser.xml", "Named groups of usage and value flags for types.xml."),
    ("cfggameplay.json", "Gameplay settings: stamina, base building, map, UI and more (needs enableCfgGameplayFile)."),
    ("cfgeffectarea.json", "Contaminated and other effect areas, and the safe positions players are moved to."),
    ("cfgundergroundtriggers.json", "Trigger boxes that darken the view underground, with breadcrumbs."),
    ("mapgroupproto.xml", "Loot points of each building class: containers, categories, tags and usage."),
    ("mapgrouppos.xml", "Every building of the map that can hold loot, with its position and angle."),
    ("mapclusterproto.xml", "Loot of clusters such as fruit trees and stones, and the models that are clusters."),
    ("mapgroupcluster*.xml", "Every cluster object of the map, made by the economy tools."),
    ("mapgroupdirt.xml", "Positions of dirt piles; usually empty."),
    ("db/types.xml", "Every item the economy spawns: nominal, min, lifetime, restock, flags, category, usage, value and tags."),
    ("db/events.xml", "Dynamic events: vehicles, wrecks, animals, infected and their children."),
    ("db/globals.xml", "Global numbers of the economy: counts, cleanup times, login and logout times."),
    ("db/economy.xml", "Which parts of the economy start, load, respawn and save."),
    ("db/messages.xml", "Messages shown to players: welcome, repeated and shutdown countdowns."),
    ("env/*.xml", "Territory zones of animals and infected."),
    ("areaflags.map", "Usage and value flags painted over the map; the economy uses them for loot without a building."),
];

fn file_help(rel: &str) -> Option<&'static str> {
    let l = rel.to_ascii_lowercase();
    if l.starts_with("storage_") {
        return Some("Persistence of the server: what is on the map now. Deleting it starts the economy afresh.");
    }
    FILES.iter().find(|(p, _)| {
        if let Some(prefix) = p.strip_suffix("*.xml") { l.starts_with(prefix) && l.ends_with(".xml") } else if p.contains('*') { let pre = p.split('*').next().unwrap(); l.starts_with(pre) } else { l == *p }
    }).map(|(_, d)| *d)
}

fn overview_tab(app: &mut App, ui: &mut egui::Ui) {
    if mission(app).is_none() {
        theme::card(ui, theme::pal().border, |ui| {
            let mut job = egui::text::LayoutJob::default();
            job.append(icons::FLAG_BANNER, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(16.0), color: theme::pal().text_dim, ..Default::default() });
            job.append(&t("The project has no server mission yet."), 8.0, egui::TextFormat { font_id: icons::strong(14.0), color: theme::pal().text_bright, ..Default::default() });
            ui.label(job);
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(t("A mission holds the economy, spawns, territories and settings the server reads from mpmissions.")).small().color(theme::pal().text_dim)).wrap());
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                new_mission_buttons(app, ui, false);
                if ui.add(egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Import a mission..."))).min_size(vec2(0.0, 24.0))).clicked() { import(app, false); }
                if ui.add(egui::Button::new(icons::with(icons::ARROWS_LEFT_RIGHT, &t("Adapt a mission of another map..."))).min_size(vec2(0.0, 24.0))).clicked() { import(app, true); }
            });
        });
        return;
    }
    let m = mission(app).unwrap();
    let name = m.name.clone();
    let types = mission::ce::all_types(m).len();
    let events = mission::ce::event_names(m).len();
    let pl = places::collect(m, &[PlaceKind::EventSpawn, PlaceKind::PlayerSpawn, PlaceKind::Territory, PlaceKind::EffectArea, PlaceKind::Trigger]);
    let count = |k: PlaceKind| pl.iter().filter(|p| p.kind == k).count();
    let groups = m.xml("mapgrouppos.xml").map(|d| d.root.children_named("group").count()).unwrap_or(0);
    let (st_n, st_b) = m.storage_size();
    let mut files: Vec<(String, bool, &'static str)> = m.files.iter().filter(|(k, _)| !mission::is_storage(k)).map(|(k, f)| (k.clone(), f.dirty, file_help(k).unwrap_or(""))).collect();
    files.sort();

    // Header card: mission export folder name & main actions.
    let (map_id, expected_name, mission_dir) = app.doc.as_ref().map(|d| {
        (
            d.world.meta.map_id.to_ascii_lowercase(),
            mission::templates::mission_name(&d.world.meta),
            d.dir.as_ref().map(|p| p.join(dz_core::project::MISSION_DIR)),
        )
    }).unwrap_or_default();
    let suffix = format!(".{map_id}");
    let name_mismatch = !map_id.is_empty() && !name.to_ascii_lowercase().ends_with(&suffix);
    let has_mission_dir = mission_dir.as_ref().is_some_and(|p| p.is_dir());
    let mut removed = false;
    theme::card(ui, theme::pal().border, |ui| {
        let mut rename = name.clone();
        row(ui, &t("Export folder name"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut rename).desired_width(f32::INFINITY));
        });
        if rename != name && !rename.trim().is_empty() {
            if let Some(m) = mission_mut(app) { m.name = rename.trim().to_string(); m.rev += 1; }
        }
        if name_mismatch {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    theme::pal().warn,
                    icons::with(icons::WARNING, &tf("This name does not match this map (.{0}). DayZ picks the map from the suffix in mpmissions.", &[&map_id])),
                );
                if std_button(ui, tf("Use {0}", &[&expected_name])).clicked() {
                    if let Some(m) = mission_mut(app) {
                        m.name = expected_name.clone();
                        m.rev += 1;
                    }
                }
            });
        }
        crate::panels::about(ui, &t("Used as the folder name when exporting to mpmissions. Inside the project, the mission is always stored in the mission folder."));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let export_btn = egui::Button::new(RichText::new(icons::with(icons::EXPORT, &t("Export..."))).color(theme::pal().on_accent))
                .fill(theme::pal().accent)
                .stroke(Stroke::NONE)
                .min_size(vec2(0.0, 24.0));
            if ui.add(export_btn).clicked() { export(app); }
            let open_hover = mission_dir.as_ref()
                .filter(|p| p.is_dir())
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| t("Save the project first"));
            if ui.add_enabled(has_mission_dir, egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Open mission folder"))).min_size(vec2(0.0, 24.0)))
                .on_hover_text(open_hover.clone())
                .on_disabled_hover_text(open_hover)
                .clicked()
            {
                app.open_mission_folder();
            }
            if ui.add(egui::Button::new(icons::with(icons::FOLDER_OPEN, &t("Import a mission..."))).min_size(vec2(0.0, 24.0))).clicked() { import(app, false); }
            if ui.add(egui::Button::new(icons::with(icons::ARROWS_LEFT_RIGHT, &t("Adapt a mission of another map..."))).min_size(vec2(0.0, 24.0))).clicked() { import(app, true); }
            if ui.add(egui::Button::new(RichText::new(icons::with(icons::TRASH, &t("Remove the mission"))).color(theme::pal().danger)).min_size(vec2(0.0, 24.0))).on_hover_text(t("Undo brings it back; the files in the project folder stay until you delete them.")).clicked() {
                set_mission(app, None, &t("Remove the mission"));
                removed = true;
            }
        });
        ui.add_space(2.0);
        crate::panels::about(ui, &tf("Play starts the server with this mission (as {0}). Export writes it into a folder of your choice.", &[&expected_name]));
    });
    if removed { return; }

    ui.add_space(6.0);
    // 2x4 clickable summary cards.
    let stats: [(&str, String, usize, Color32, Tab); 8] = [
        (icons::PACKAGE, t("Types"), types, theme::pal().kind_model, Tab::Types),
        (icons::LIGHTNING, t("Events"), events, kind_color(PlaceKind::EventSpawn), Tab::Events),
        (icons::MAP_PIN, t("Event spawns"), count(PlaceKind::EventSpawn), kind_color(PlaceKind::EventSpawn), Tab::Events),
        (icons::PERSON_SIMPLE_WALK, t("Player spawns"), count(PlaceKind::PlayerSpawn), kind_color(PlaceKind::PlayerSpawn), Tab::Players),
        (icons::PAW_PRINT, t("Territory zones"), count(PlaceKind::Territory), kind_color(PlaceKind::Territory), Tab::Territories),
        (icons::RADIOACTIVE, t("Effect areas"), count(PlaceKind::EffectArea), kind_color(PlaceKind::EffectArea), Tab::Areas),
        (icons::CUBE, t("Underground triggers"), count(PlaceKind::Trigger), kind_color(PlaceKind::Trigger), Tab::Areas),
        (icons::BUILDINGS, t("Map groups"), groups, kind_color(PlaceKind::MapGroup), Tab::MapGroups),
    ];
    for chunk in stats.chunks(4) {
        ui.columns(4, |cols| {
            for (ci, (icon, label, val, tint, tab)) in chunk.iter().enumerate() {
                let ui = &mut cols[ci];
                let wr = theme::round().window;
                let r = egui::Frame::new()
                    .fill(theme::pal().card)
                    .stroke(Stroke::new(1.0_f32, theme::pal().border))
                    .corner_radius(wr)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                            let mut job = egui::text::LayoutJob::default();
                            job.append(icon, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(12.0), color: *tint, ..Default::default() });
                            job.append(label, 5.0, egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: theme::pal().text_dim, ..Default::default() });
                            ui.add(egui::Label::new(job).truncate());
                            ui.label(RichText::new(val.to_string()).font(icons::strong(17.0)).color(if *val > 0 { theme::pal().text_bright } else { theme::pal().text_dim }));
                        });
                    }).response.interact(egui::Sense::click());
                if r.hovered() {
                    ui.painter().rect_stroke(r.rect, wr as f32, Stroke::new(1.0_f32, theme::pal().accent.gamma_multiply(0.8)), egui::StrokeKind::Inside);
                }
                if r.clicked() {
                    app.mission.tab = *tab;
                    app.mission.list_filter.clear();
                }
            }
        });
        ui.add_space(4.0);
    }

    zones_from_map_ui(app, ui);
    // What comes below the zones card is measured, so that the card leaves room for it and the
    // window does not grow (a guess would make the window taller each frame).
    let below_top = ui.cursor().top();
    let mut files_list = 0.0;
    ui.add_space(6.0);

    // Persistence bar.
    theme::card(ui, theme::pal().border, |ui| {
        ui.horizontal(|ui| {
            ui.colored_label(theme::pal().text_dim, icons::HARD_DRIVES);
            ui.label(RichText::new(t("Persistence")).strong());
            ui.label(RichText::new(tf("{0} files, {1} MB", &[&st_n.to_string(), &format!("{:.1}", st_b as f64 / 1048576.0)])).color(theme::pal().text_dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if st_n > 0 {
                    if ui.add(egui::Button::new(icons::with(icons::ERASER, &t("Wipe persistence"))).min_size(vec2(0.0, 22.0))).clicked() {
                        let e = mission_mut(app).map(|m| { let before = Box::new(m.clone()); m.wipe_storage(); MissionEdit::Whole(Some(before)) });
                        if let Some(MissionEdit::Whole(Some(b))) = e { push_whole(app, &t("Wipe persistence"), *b); }
                    }
                } else {
                    ui.allocate_space(vec2(ui.available_width().max(0.0), 0.0));
                }
            });
        });
    });

    ui.add_space(6.0);
    section(ui, &icons::with(icons::FOLDER_OPEN, &format!("{} ({})", t("Files"), files.len())), true, |ui| {
        egui::Frame::new()
            .fill(theme::pal().card)
            .stroke(Stroke::new(1.0_f32, theme::pal().border))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                let list_h = (ui.available_height() - 4.0).max(80.0);
                files_list = list_h;
                egui::ScrollArea::vertical().id_salt("ms_files_over").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (idx, (k, dirty, help)) in files.into_iter().enumerate() {
                        let bg = if idx % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                        egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let label = if dirty { format!("{k} *") } else { k.clone() };
                                let col = if dirty { theme::pal().warn } else { theme::pal().toggle_on_text };
                                ui.allocate_ui_with_layout(vec2(205.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    if ui.add(egui::Label::new(RichText::new(label).monospace().size(12.0).color(col)).truncate().sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                        app.mission.file_sel = Some(k.clone());
                                        app.mission.tab = Tab::Files;
                                    }
                                });
                                ui.add(egui::Label::new(RichText::new(t(help)).small().color(theme::pal().text_dim)).truncate());
                                ui.allocate_space(vec2(ui.available_width().max(0.0), 0.0));
                            });
                        });
                    }
                });
            });
    });
    // The files list fills what is left, so only its smallest height counts.
    let below = ui.min_rect().bottom() - below_top - files_list + if files_list > 0.0 { 80.0 } else { 0.0 };
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("zones_from_map_below"), below));
}

/// Where an animal lives: the habitat presets, the animal's own marked.
fn habitat_combo(ui: &mut egui::Ui, s: &mut mission::auto::Settings, file: &str) {
    use mission::auto::habitat::HABITATS;
    let current = s.habitat(file);
    let own = s.default_habitat(file);
    let label = |id: &str, name: &str| if id == own { tf("{0} (its own)", &[&t(name)]) } else { t(name) };
    egui::ComboBox::from_id_salt(("zones_habitat", file)).width(190.0).selected_text(label(current.id, current.label)).show_ui(ui, |ui| {
        for h in &HABITATS {
            if ui.selectable_label(current.id == h.id, label(h.id, h.label)).on_hover_text(t(h.about)).clicked() {
                if h.id == own {
                    s.habitats.remove(file);
                } else {
                    s.habitats.insert(file.to_string(), h.id.to_string());
                }
            }
        }
    }).response.on_hover_text(tf("Where it lives: {0}", &[&t(current.about)]));
}

/// Set by the test scripts (`mission zonescard`) to open the Zones from the map card.
static OPEN_ZONES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Player spawns and animal territories worked out from the layout of the map.
fn zones_from_map_ui(app: &mut App, ui: &mut egui::Ui) {
    use mission::auto::Preset;
    let title = icons::with(icons::MAP_TRIFOLD, &t("Zones from the map"));
    if OPEN_ZONES.swap(false, std::sync::atomic::Ordering::Relaxed) {
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), ui.make_persistent_id(&title), false);
        state.set_open(true);
        state.store(ui.ctx());
    }
    section(ui, &title, false, |ui| {
        // Scrolls on its own and leaves room for what is below it, so that opening it does not
        // make the window taller.
        let below = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new("zones_from_map_below"))).unwrap_or(200.0);
        let h = (ui.available_height() - below - 16.0).max(120.0);
        egui::ScrollArea::vertical().id_salt("zones_from_map").max_height(h).auto_shrink([false, true]).show(ui, |ui| {
            crate::panels::about(ui, &t("Player spawns along the coast (along the edge on a map without sea), animal territories in the forests, fields and villages, infected at the buildings, and the spawns of crashes, convoys and vehicles, as many for the land as on Chernarus."));
            ui.add_space(4.0);
            // Events and animals of the mission that are not the game's own (mods, other maps).
            if let Some(m) = app.doc.as_ref().and_then(|d| d.world.mission.as_deref()) {
                app.mission.auto.sync(m);
            }
            // Without a navmesh the game places no infected and no animals.
            let no_navmesh = app.doc.as_ref().is_some_and(|d| {
                let now = ui.input(|i| i.time);
                let id = egui::Id::new("zones_from_map_navmesh");
                match ui.ctx().data(|m| m.get_temp::<(f64, bool)>(id)) {
                    Some((at, has)) if now - at < 2.0 => !has,
                    _ => {
                        let has = dz_core::check::has_navmesh(&d.world, &app.settings.tools.work_drive);
                        ui.ctx().data_mut(|m| m.insert_temp(id, (now, has)));
                        !has
                    }
                }
            });
            if no_navmesh {
                let mut generate = false;
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(theme::pal().warn, icons::WARNING);
                    ui.label(RichText::new(t("The map has no navmesh yet, so the game spawns no infected and no animals. Generate it once; the next build packs it.")).small().color(theme::pal().warn));
                    if ui.small_button(t("Generate navmesh...")).clicked() { generate = true; }
                });
                if generate { app.generate_navmesh(); }
                ui.add_space(4.0);
            }
            let missing = mission(app).map(|m| mission::auto::missing(m, &app.mission.auto)).unwrap_or_default();
            let s = &mut app.mission.auto;
            row(ui, &t("Preset"), |ui| {
                let mut p = Preset::of(s);
                let choices: Vec<(Option<Preset>, String, String)> = Preset::ALL.iter().map(|p| (Some(*p), t(p.name()), t(p.summary()))).collect();
                if theme::segmented(ui, &mut p, &choices) {
                    if let Some(p) = p { p.apply(s); }
                }
            });
            ui.add_space(4.0);
            theme::check_row(ui, &mut s.player_spawns, icons::with(icons::PERSON_SIMPLE_WALK, &t("Player spawns")));
            if s.player_spawns {
                crate::theme::slider_field(ui, &t("Groups"), theme::ValueField::new(&mut s.spawn_groups, 1..=40));
                crate::theme::slider_field(ui, &t("Spawns per group"), theme::ValueField::new(&mut s.spawns_per_group, 1..=12));
                crate::theme::slider_field(ui, &t("Between groups"), theme::ValueField::new(&mut s.group_spacing, 300.0..=5000.0).suffix(" m"));
            }
            ui.add_space(4.0);
            ui.label(RichText::new(icons::with(icons::PAW_PRINT, &t("Animals"))).color(theme::pal().text_dim));
            // Each animal and where it lives.
            egui::Grid::new("zones_animals").num_columns(2).spacing([8.0, 2.0]).show(ui, |ui| {
                for k in &mission::auto::KINDS {
                    let mut on = s.animals.iter().any(|a| a == k.file);
                    if ui.checkbox(&mut on, t(k.label)).on_hover_text(format!("env/{}.xml", k.file)).changed() {
                        s.animals.retain(|a| a != k.file);
                        if on { s.animals.push(k.file.to_string()); }
                    }
                    ui.add_enabled_ui(on, |ui| habitat_combo(ui, s, k.file));
                    ui.end_row();
                }
            });
            if !s.own_animals.is_empty() {
                ui.label(RichText::new(t("Animals of the mission: whose zones they need and where they live")).small().color(theme::pal().text_dim));
                egui::Grid::new("zones_own_animals").num_columns(3).spacing([8.0, 2.0]).show(ui, |ui| {
                    for i in 0..s.own_animals.len() {
                        let a = s.own_animals[i].clone();
                        let mut on = a.like.is_some() && s.animals.contains(&a.file);
                        if ui.add_enabled(a.like.is_some(), egui::Checkbox::new(&mut on, &a.label)).on_hover_text(format!("env/{}.xml", a.file)).changed() {
                            s.animals.retain(|f| *f != a.file);
                            if on { s.animals.push(a.file.clone()); }
                        }
                        let shown = a.like.as_deref().and_then(|l| mission::auto::KINDS.iter().find(|k| k.file == l)).map(|k| t(k.label)).unwrap_or_else(|| t("(none)"));
                        egui::ComboBox::from_id_salt(("zones_like", i)).width(140.0).selected_text(shown).show_ui(ui, |ui| {
                            let like = &mut s.own_animals[i].like;
                            ui.selectable_value(like, None, t("(none)"));
                            for k in &mission::auto::KINDS {
                                ui.selectable_value(like, Some(k.file.to_string()), t(k.label));
                            }
                        }).response.on_hover_text(t("The animal of the game whose zones it needs."));
                        // Ticked once it is given a way to live.
                        if a.like.is_none() && s.own_animals[i].like.is_some() && !s.animals.contains(&a.file) {
                            s.animals.push(a.file.clone());
                        }
                        ui.add_enabled_ui(on, |ui| habitat_combo(ui, s, &a.file));
                        ui.end_row();
                    }
                });
            }
            crate::theme::slider_field(ui, &t("Density"), theme::ValueField::new(&mut s.density, 0.1..=3.0).suffix(" ×")).on_hover_text(t("1 is as many as on Chernarus for the land of the map."));
            crate::theme::slider_field(ui, &t("Wolves and bears"), theme::ValueField::new(&mut s.predators, 0.0..=3.0).suffix(" ×")).on_hover_text(t("Against the other animals: 1 is as on Chernarus."));
            ui.add_space(4.0);
            ui.label(RichText::new(icons::with(icons::LIGHTNING, &t("Events"))).color(theme::pal().text_dim));
            ui.horizontal_wrapped(|ui| {
                for k in &mission::auto::EVENTS {
                    let mut on = s.events.iter().any(|e| e == k.event);
                    if ui.checkbox(&mut on, t(k.label)).on_hover_text(k.event).changed() {
                        s.events.retain(|e| e != k.event);
                        if on { s.events.push(k.event.to_string()); }
                    }
                }
            });
            if !s.own_events.is_empty() {
                ui.label(RichText::new(t("Events of the mission:")).small().color(theme::pal().text_dim));
                egui::Grid::new("zones_own_events").num_columns(3).spacing([8.0, 2.0]).show(ui, |ui| {
                    for i in 0..s.own_events.len() {
                        let e = s.own_events[i].clone();
                        let mut on = e.place.is_some() && s.events.contains(&e.event);
                        if ui.add_enabled(e.place.is_some(), egui::Checkbox::new(&mut on, &e.event)).changed() {
                            s.events.retain(|n| *n != e.event);
                            if on { s.events.push(e.event.clone()); }
                        }
                        let shown = e.place.map(|p| t(p.label())).unwrap_or_else(|| t("(none)"));
                        egui::ComboBox::from_id_salt(("zones_place", i)).width(170.0).selected_text(shown).show_ui(ui, |ui| {
                            let place = &mut s.own_events[i].place;
                            ui.selectable_value(place, None, t("(none)"));
                            for p in mission::auto::OWN_PLACES {
                                ui.selectable_value(place, Some(p), t(p.label()));
                            }
                        });
                        if e.place.is_none() && s.own_events[i].place.is_some() && !s.events.contains(&e.event) {
                            s.events.push(e.event.clone());
                        }
                        ui.add(theme::ValueField::new(&mut s.own_events[i].count, 0..=2000)).on_hover_text(t("Spawns on the map at a density of 1."));
                        ui.end_row();
                    }
                });
            }
            crate::theme::slider_field(ui, &t("Crashes and convoys"), theme::ValueField::new(&mut s.event_density, 0.0..=3.0).suffix(" ×")).on_hover_text(t("1 is as many as on Chernarus for the land of the map."));
            crate::theme::slider_field(ui, &t("Vehicles"), theme::ValueField::new(&mut s.vehicle_density, 0.0..=3.0).suffix(" ×")).on_hover_text(t("1 is as many as on Chernarus for the land of the map."));
            ui.add_space(4.0);
            ui.label(RichText::new(icons::with(icons::SKULL, &t("Infected"))).color(theme::pal().text_dim));
            ui.horizontal_wrapped(|ui| {
                for k in &mission::auto::infected::INFECTED {
                    let mut on = s.infected.iter().any(|e| e == k.event);
                    if ui.checkbox(&mut on, t(k.label)).on_hover_text(format!("{}\n{}", k.event, t(k.over))).changed() {
                        s.infected.retain(|e| e != k.event);
                        if on { s.infected.push(k.event.to_string()); }
                    }
                }
            });
            crate::theme::slider_field(ui, &t("Infected in a zone"), theme::ValueField::new(&mut s.infected_density, 0.0..=3.0).suffix(" ×")).on_hover_text(t("dmin and dmax of each zone: 1 is as on Chernarus."));
            ui.add_space(4.0);
            ui.label(RichText::new(icons::with(icons::STACK, &t("Tiers"))).color(theme::pal().text_dim));
            let tiers = s.tiers.names.len();
            if tiers == 0 {
                ui.label(RichText::new(t("The mission has no Tier value flags in cfglimitsdefinition.xml.")).small().color(theme::pal().text_dim));
            } else {
                let names: Vec<String> = s.tiers.names.iter().map(|(_, n)| n.clone()).collect();
                theme::check_row(ui, &mut s.tiers.on, tf("Paint the tiers into areaflags.map: {0}", &[&names.join(", ")])).on_hover_text(t("Each cell of the map gets one tier as its value flag, so the loot of each tier spawns there. Tiers painted by hand are replaced; other value flags (Unique) stay."));
                if s.tiers.on {
                    row(ui, &t("Count from"), |ui| {
                        let choices: Vec<(mission::auto::tiers::Start, String, String)> = mission::auto::tiers::Start::ALL.iter().map(|k| (*k, t(k.label()), t(k.hint()))).collect();
                        theme::segmented(ui, &mut s.tiers.start, &choices);
                    });
                    if tiers >= 4 {
                        let top = names.last().cloned().unwrap_or_default();
                        if theme::check_row(ui, &mut s.tiers.bases, tf("{0} round big military bases far from the start", &[&top])).on_hover_text(t("As Tier4 on Chernarus: the north-west airfield and Tisy. Off makes it the farthest band.")).changed() {
                            s.tiers.reset_shares(tiers);
                        }
                        if s.tiers.bases {
                            crate::theme::slider_field(ui, &t("Round the base"), theme::ValueField::new(&mut s.tiers.base_radius, 50.0..=2000.0).suffix(" m"));
                        }
                    }
                    let bands = s.tiers.bands(tiers);
                    if s.tiers.shares.len() != bands {
                        s.tiers.reset_shares(tiers);
                    }
                    for (i, name) in names.iter().take(bands).enumerate() {
                        row(ui, name, |ui| { ui.add(theme::ValueField::new(&mut s.tiers.shares[i], 0.0..=100.0).suffix(" %")).on_hover_text(t("Share of the land, from the start outwards. The shares are taken against their sum.")); });
                    }
                    crate::theme::slider_field(ui, &t("Smooth edges"), theme::ValueField::new(&mut s.tiers.smooth, 0.0..=5000.0).suffix(" m")).on_hover_text(t("How far the edges between the tiers are smoothed, so that they are soft curves and not the line of the coast."));
                }
            }
            if !missing.is_empty() {
                ui.label(RichText::new(tf("Not in db/events.xml, so they get no spawns: {0}. A mission made with the economy of the game has them.", &[&missing.join(", ")])).small().color(theme::pal().warn));
            }
            ui.add_space(4.0);
            row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut s.seed)); });
            theme::check_row(ui, &mut s.replace, t("Replace what is there")).on_hover_text(t("Clears the spawn groups, the territories of the files it writes, the infected zones of the kinds it places and the spawns of the events it places first. Off adds the new ones to them."));
            ui.add_space(4.0);
            if accent_button(ui, icons::with(icons::MAGIC_WAND, &t("Make zones"))).clicked() {
                make_zones(app);
            }
        });
    });
}

fn make_zones(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    if let Some(m) = doc.world.mission.as_deref() {
        app.mission.auto.sync(m);
    }
    let mut s = app.mission.auto.clone();
    // Events the mission does not have get no spawns.
    if let Some(m) = doc.world.mission.as_deref() {
        let missing = mission::auto::missing(m, &s);
        s.events.retain(|e| !missing.contains(&e.as_str()));
        s.infected.retain(|e| !missing.contains(&e.as_str()));
    }
    let layout = mission::auto::Layout::of(&doc.world, Some(&app.db));
    let plan = mission::auto::plan(&doc.world, &layout, &s);
    if plan.spawns.is_empty() && plan.zone_count() == 0 && plan.event_count() == 0 && plan.infected.is_empty() && plan.tiers.is_none() {
        app.warn(t("The map has no room for these zones: no land, or no forest, fields, villages or roads for what is ticked."));
        return;
    }
    let edits = mission_mut(app).map(|m| mission::auto::apply(m, &plan, s.replace)).unwrap_or_default();
    push(app, &t("Zones from the map"), edits);
    app.mission.shown.insert(PlaceKind::PlayerSpawn);
    app.mission.shown.insert(PlaceKind::Territory);
    app.mission.shown.insert(PlaceKind::EventSpawn);
    let (groups, zones, infected, events) = (plan.spawns.len().to_string(), plan.zone_count().to_string(), plan.infected.len().to_string(), plan.event_count().to_string());
    let mut said = if plan.spawns.is_empty() {
        tf("{0} territory zones, {1} infected zones and {2} event spawns made", &[&zones, &infected, &events])
    } else if plan.on_coast {
        tf("{0} spawn groups along the coast, {1} territory zones, {2} infected zones and {3} event spawns made", &[&groups, &zones, &infected, &events])
    } else {
        tf("{0} spawn groups along the edge of the map, {1} territory zones, {2} infected zones and {3} event spawns made", &[&groups, &zones, &infected, &events])
    };
    if let Some(tm) = &plan.tiers {
        said.push_str(&tf("; {0} tiers painted, counted from: {1}", &[&tm.bits.len().to_string(), &t(tm.start.label())]));
    }
    app.info(said);
}

/// Records a change of the whole mission whose state before is `before`.
fn push_whole(app: &mut App, label: &str, before: Mission) {
    flush(app);
    if let Some(doc) = &mut app.doc {
        doc.history.push(label.to_string(), Change::Mission(vec![MissionEdit::Whole(Some(Box::new(before)))]));
    }
    app.mission.cache.valid = false;
}

// ---------------------------------------------------------------- loot

const NUM_FIELDS: [&str; 7] = ["nominal", "min", "lifetime", "restock", "quantmin", "quantmax", "cost"];
const LISTS: [&str; 4] = ["category", "usage", "value", "tag"];

struct TypesDerived {
    rev: u64,
    name_counts: std::sync::Arc<HashMap<String, usize>>,
    eff_map: std::sync::Arc<HashMap<String, mission::ce::EffectiveType>>,
    valid_keys: std::sync::Arc<std::collections::HashSet<(String, usize)>>,
}

#[derive(PartialEq)]
struct TypesViewKey {
    rev: u64,
    filter: String,
    file: Option<String>,
    list_filter: [String; 4],
    flag_filter: Option<usize>,
    issues_only: bool,
    extra: usize,
    merged_view: bool,
    sort: Option<(usize, bool)>,
}

struct TypesViewCache {
    key: TypesViewKey,
    shown: std::sync::Arc<Vec<usize>>,
    sum_nom: i64,
    sum_min: i64,
}

fn type_rows(app: &mut App) -> std::sync::Arc<Vec<(String, usize, mission::ce::TypeRow)>> {
    let r = rev(app);
    if app.mission.type_rows.as_ref().is_none_or(|(rv, _)| *rv != r) {
        let rows = mission(app).map(mission::ce::all_types).unwrap_or_default();
        app.mission.type_rows = Some((r, std::sync::Arc::new(rows)));
    }
    std::sync::Arc::clone(&app.mission.type_rows.as_ref().unwrap().1)
}

fn list_names(m: &Mission, list: &str) -> Vec<String> {
    match list {
        "category" => m.limits("categories"),
        "usage" => m.limits("usageflags"),
        "value" => m.limits("valueflags"),
        _ => m.limits("tags"),
    }
}

fn type_thumb(ui: &mut egui::Ui, size: f32, model: Option<&str>, thumbs: &crate::models::ThumbPeek) -> egui::Rect {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 2.0, theme::pal().well);
    let tex = model.and_then(|m| thumbs.get(m));
    match tex {
        Some(tex) => {
            p.image(tex, rect.shrink(1.0), egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.text(rect.center(), egui::Align2::CENTER_CENTER, icons::PACKAGE, egui::FontId::proportional((size * 0.58).clamp(11.0, 18.0)), theme::pal().outline);
        }
    }
    p.rect_stroke(rect, 2.0, Stroke::new(1.0_f32, theme::pal().border), egui::StrokeKind::Inside);
    if let (Some(tex), Some(m)) = (tex, model) {
        resp.on_hover_ui(|ui| {
            ui.image((tex, vec2(256.0, 256.0)));
            ui.label(RichText::new(m).small().color(theme::pal().text_dim));
        });
    } else if let Some(m) = model {
        resp.on_hover_text(m);
    }
    rect
}

fn type_search_matches(filter: &str, r: &mission::ce::TypeRow) -> bool {
    if filter.trim().is_empty() {
        return true;
    }
    for tok in filter.split_whitespace() {
        let low = tok.to_ascii_lowercase();
        let matched = if let Some(val) = low.strip_prefix("c:") {
            val.is_empty() || r.category.iter().any(|x| x.to_ascii_lowercase().contains(val))
        } else if let Some(val) = low.strip_prefix("u:@") {
            val.is_empty() || r.usage_user.iter().any(|x| x.to_ascii_lowercase().contains(val))
        } else if let Some(val) = low.strip_prefix("u:") {
            val.is_empty() || r.usage.iter().any(|x| x.to_ascii_lowercase().contains(val))
        } else if let Some(val) = low.strip_prefix("v:@") {
            val.is_empty() || r.value_user.iter().any(|x| x.to_ascii_lowercase().contains(val))
        } else if let Some(val) = low.strip_prefix("v:") {
            val.is_empty() || r.value.iter().any(|x| x.to_ascii_lowercase().contains(val))
        } else if let Some(val) = low.strip_prefix("t:") {
            val.is_empty() || r.tag.iter().any(|x| x.to_ascii_lowercase().contains(val))
        } else if let Some(val) = low.strip_prefix("f:") {
            val.is_empty()
                || mission::ce::TYPE_FLAGS
                    .iter()
                    .enumerate()
                    .any(|(fi, fname)| fname.to_ascii_lowercase().contains(val) && r.flags.get(fi).copied().flatten().unwrap_or(false))
        } else {
            r.name.to_ascii_lowercase().contains(&low)
        };
        if !matched {
            return false;
        }
    }
    true
}

fn types_tab(app: &mut App, ui: &mut egui::Ui) {
    let classes = class_index(app);
    let thumbs = app.thumbs.handle();
    let cur_rev = rev(app);
    let rows = type_rows(app);
    if app.mission.types_derived.as_ref().is_none_or(|d| d.rev != cur_rev) {
        let m = mission(app).unwrap();
        let mut name_counts: HashMap<String, usize> = HashMap::new();
        let mut valid_keys: std::collections::HashSet<(String, usize)> = std::collections::HashSet::with_capacity(rows.len());
        for (f, i, r) in rows.iter() {
            *name_counts.entry(r.name.to_ascii_lowercase()).or_default() += 1;
            valid_keys.insert((f.clone(), *i));
        }
        let eff_map: HashMap<String, mission::ce::EffectiveType> = mission::ce::effective_types(m)
            .into_iter()
            .map(|et| (et.row.name.to_ascii_lowercase(), et))
            .collect();
        app.mission.types_derived = Some(TypesDerived {
            rev: cur_rev,
            name_counts: std::sync::Arc::new(name_counts),
            eff_map: std::sync::Arc::new(eff_map),
            valid_keys: std::sync::Arc::new(valid_keys),
        });
    }
    let derived = app.mission.types_derived.as_ref().unwrap();
    let name_counts = std::sync::Arc::clone(&derived.name_counts);
    let eff_map = std::sync::Arc::clone(&derived.eff_map);
    let valid_keys = std::sync::Arc::clone(&derived.valid_keys);

    let m = mission(app).unwrap();
    let files = m.ce_files("types");
    let lists: Vec<Vec<String>> = LISTS.iter().map(|l| list_names(m, l)).collect();
    let user_usage: Vec<String> = m.user_limits("usageflags").into_iter().map(|(n, _)| n).collect();
    let user_value: Vec<String> = m.user_limits("valueflags").into_iter().map(|(n, _)| n).collect();
    let has_issue = |r: &mission::ce::TypeRow| -> bool {
        if let (Some(n), Some(mn)) = (r.nominal, r.min) {
            if n < mn { return true; }
        }
        if let (Some(q0), Some(q1)) = (r.quantmin, r.quantmax) {
            if q0 >= 0 && q1 >= 0 && q0 > q1 { return true; }
        }
        for (li, have) in [&r.category, &r.usage, &r.value, &r.tag].into_iter().enumerate() {
            if have.iter().any(|h| !lists[li].iter().any(|n| n.eq_ignore_ascii_case(h))) {
                return true;
            }
        }
        false
    };
    let merged_view = app.mission.type_merged_view;
    let view_key = TypesViewKey {
        rev: cur_rev,
        filter: app.mission.type_filter.clone(),
        file: app.mission.type_file.clone(),
        list_filter: app.mission.type_list_filter.clone(),
        flag_filter: app.mission.type_flag_filter,
        issues_only: app.mission.type_issues_only,
        extra: app.mission.type_extra_filter,
        merged_view,
        sort: app.mission.type_sort,
    };
    let row_of = |i: usize| -> &mission::ce::TypeRow {
        let r = &rows[i].2;
        if merged_view {
            eff_map.get(&r.name.to_ascii_lowercase()).map(|e| &e.row).unwrap_or(r)
        } else {
            r
        }
    };
    if app.mission.types_view.as_ref().is_none_or(|c| c.key != view_key) {
        let mut seen_merged: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut shown_vec: Vec<usize> = rows.iter().enumerate().filter(|(_, (f, _, r))| {
            let lower = r.name.to_ascii_lowercase();
            let eff_row = if merged_view { eff_map.get(&lower).map(|e| &e.row).unwrap_or(r) } else { r };
            if !type_search_matches(&view_key.filter, eff_row) { return false; }
            if !merged_view && view_key.file.as_ref().is_some_and(|x| x != f) { return false; }
            for (i, want) in view_key.list_filter.iter().enumerate() {
                if want.is_empty() { continue; }
                let have = match i { 0 => &eff_row.category, 1 => &eff_row.usage, 2 => &eff_row.value, _ => &eff_row.tag };
                if want == "-" { if !have.is_empty() { return false; } } else if !have.iter().any(|h| h.eq_ignore_ascii_case(want)) { return false; }
            }
            if let Some(fi) = view_key.flag_filter {
                if !eff_row.flags.get(fi).copied().flatten().unwrap_or(false) { return false; }
            }
            if view_key.issues_only && !has_issue(eff_row) { return false; }
            match view_key.extra {
                1 => if name_counts.get(&lower).copied().unwrap_or(0) <= 1 { return false; }
                2 => if eff_row.nominal.unwrap_or(0) <= 0 { return false; }
                3 => if eff_row.nominal.unwrap_or(0) > 0 { return false; }
                4 => if !eff_row.category.is_empty() { return false; }
                _ => {}
            }
            if merged_view && !seen_merged.insert(lower) {
                return false;
            }
            true
        }).map(|(i, _)| i).collect();
        if let Some((col, asc)) = view_key.sort {
            shown_vec.sort_by(|&a, &b| {
                let ra = row_of(a);
                let rb = row_of(b);
                let ord = match col {
                    0 => ra.name.bytes().map(|c| c.to_ascii_lowercase()).cmp(rb.name.bytes().map(|c| c.to_ascii_lowercase())),
                    1 => ra.nominal.unwrap_or(-1).cmp(&rb.nominal.unwrap_or(-1)),
                    2 => ra.min.unwrap_or(-1).cmp(&rb.min.unwrap_or(-1)),
                    3 => ra.lifetime.unwrap_or(-1).cmp(&rb.lifetime.unwrap_or(-1)),
                    4 => ra.restock.unwrap_or(-1).cmp(&rb.restock.unwrap_or(-1)),
                    5 => ra.category.cmp(&rb.category),
                    6 => ra.usage.cmp(&rb.usage),
                    _ => ra.value.cmp(&rb.value),
                };
                if asc { ord } else { ord.reverse() }
            });
        }
        let (sum_nom, sum_min): (i64, i64) = shown_vec.iter().fold((0, 0), |(sn, sm), &i| {
            let r = row_of(i);
            (sn + r.nominal.unwrap_or(0).max(0), sm + r.min.unwrap_or(0).max(0))
        });
        app.mission.types_view = Some(TypesViewCache { key: view_key, shown: std::sync::Arc::new(shown_vec), sum_nom, sum_min });
    }
    let view_cache = app.mission.types_view.as_ref().unwrap();
    let shown = std::sync::Arc::clone(&view_cache.shown);
    let (sum_nom, sum_min) = (view_cache.sum_nom, view_cache.sum_min);

    let key = |i: usize| (rows[i].0.clone(), rows[i].1);
    app.mission.type_sel.retain(|k| valid_keys.contains(k));
    if !ui.ctx().wants_keyboard_input() && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A)) {
        for &i in shown.iter() { app.mission.type_sel.insert(key(i)); }
    }
    let sel_n = app.mission.type_sel.len();
    let any_filter = !app.mission.type_filter.is_empty()
        || app.mission.type_file.is_some()
        || app.mission.type_list_filter.iter().any(|x| !x.is_empty())
        || app.mission.type_flag_filter.is_some()
        || app.mission.type_extra_filter != 0
        || app.mission.type_issues_only;
    theme::card(ui, theme::pal().border, |ui| {
        let extra_label = |idx: usize| -> String {
            match idx {
                1 => t("Overridden"),
                2 => t("Spawning"),
                3 => t("No spawn"),
                4 => t("No category"),
                _ => t("All"),
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.mission.type_filter).hint_text(format!("{} {}", icons::MAGNIFYING_GLASS, t("Search..."))).desired_width(220.0))
                .on_hover_text(t("Supports prefixes: c:category u:usage u:@group v:value v:@group t:tag f:flag"));
            egui::ComboBox::from_id_salt("textra").width(120.0).selected_text(format!("{}: {}", t("Show"), extra_label(app.mission.type_extra_filter))).show_ui(ui, |ui| {
                for i in 0..5 {
                    ui.selectable_value(&mut app.mission.type_extra_filter, i, extra_label(i));
                }
            });
            if files.len() > 1 {
                egui::ComboBox::from_id_salt("tfile").width(130.0).selected_text(app.mission.type_file.clone().unwrap_or_else(|| t("All files"))).show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.mission.type_file, None, t("All files"));
                    for f in &files { ui.selectable_value(&mut app.mission.type_file, Some(f.clone()), f); }
                });
            }
            ui.checkbox(&mut app.mission.type_merged_view, t("Merged"));
            ui.checkbox(&mut app.mission.type_human_time, t("Human time"));
            ui.checkbox(&mut app.mission.type_issues_only, t("Issues only"));
            if any_filter && ui.add(egui::Button::new(icons::with(icons::X, &t("Reset"))).min_size(vec2(0.0, 22.0))).clicked() {
                app.mission.type_filter.clear();
                app.mission.type_list_filter = Default::default();
                app.mission.type_flag_filter = None;
                app.mission.type_extra_filter = 0;
                app.mission.type_file = None;
                app.mission.type_issues_only = false;
            }
        });
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            for (i, l) in LISTS.iter().enumerate() {
                let f = &mut app.mission.type_list_filter[i];
                egui::ComboBox::from_id_salt(("tf", i)).width(115.0).selected_text(if f.is_empty() { format!("{}: {}", t(l), t("all")) } else { format!("{}: {}", t(l), f) }).show_ui(ui, |ui| {
                    ui.selectable_value(f, String::new(), t("all"));
                    ui.selectable_value(f, "-".to_string(), t("(none)"));
                    for n in &lists[i] { ui.selectable_value(f, n.clone(), n); }
                });
            }
            egui::ComboBox::from_id_salt("tflag").width(120.0).selected_text(app.mission.type_flag_filter.map(|i| mission::ce::TYPE_FLAGS[i].to_string()).unwrap_or_else(|| t("All flags"))).show_ui(ui, |ui| {
                ui.selectable_value(&mut app.mission.type_flag_filter, None, t("All flags"));
                for (i, fl) in mission::ce::TYPE_FLAGS.iter().enumerate() {
                    ui.selectable_value(&mut app.mission.type_flag_filter, Some(i), *fl);
                }
            });
        });
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tf("{0} of {1} types, {2} selected", &[&shown.len().to_string(), &rows.len().to_string(), &sel_n.to_string()])).small().color(theme::pal().text_dim));
            ui.label(RichText::new(tf("Nominal: {0}, Min: {1}", &[&sum_nom.to_string(), &sum_min.to_string()])).small().color(theme::pal().text_dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(sel_n > 0, egui::Button::new(t("Select none")).min_size(vec2(0.0, 22.0))).clicked() {
                    app.mission.type_sel.clear();
                }
                if ui.add(egui::Button::new(t("Select shown")).min_size(vec2(0.0, 22.0))).clicked() {
                    for &i in shown.iter() { app.mission.type_sel.insert(key(i)); }
                }
            });
        });
    });
    ui.add_space(6.0);
    let mut edits: Vec<(String, usize, mission::ce::TypeRow)> = Vec::new();
    let avail = ui.available_rect_before_wrap();
    let total_w = avail.width().max(1.0);
    let total_h = avail.height().max(180.0);
    const GAP: f32 = 8.0;
    let left_w = (total_w * 0.58).clamp(420.0, (total_w - 280.0 - GAP).max(420.0));
    let right_w = (total_w - left_w - GAP).max(200.0);
    let body_rect = egui::Rect::from_min_size(avail.min, vec2(total_w, total_h));
    ui.allocate_rect(body_rect, egui::Sense::hover());
    let left_rect = egui::Rect::from_min_size(body_rect.min, vec2(left_w, total_h));
    let right_rect = egui::Rect::from_min_size(Pos2::new(left_rect.right() + GAP, body_rect.top()), vec2(right_w, total_h));
    {
        // The table.
        let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        left_ui.set_clip_rect(left_rect.intersect(ui.clip_rect()));
        let ui = &mut left_ui;
        let w = [180.0, 48.0, 42.0, 62.0, 54.0, 74.0, 92.0, 72.0];
        dark_box(ui, |ui| {
            egui::Frame::new().fill(theme::pal().section).corner_radius(2).inner_margin(egui::Margin::symmetric(4, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, h) in ["Name", "Nominal", "Min", "Lifetime", "Restock", "Category", "Usage", "Value"].iter().enumerate() {
                        let col_w = if i == 7 { ui.available_width().max(w[7]) } else { w[i] };
                        let layout = if (1..=4).contains(&i) {
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight)
                        } else {
                            egui::Layout::left_to_right(egui::Align::Center)
                        };
                        let resp = ui.allocate_ui_with_layout(vec2(col_w, 16.0), layout, |ui| {
                            ui.set_min_size(vec2(col_w, 16.0));
                            ui.set_max_width(col_w);
                            let arrow = match app.mission.type_sort {
                                Some((sc, true)) if sc == i => format!(" {}", icons::CARET_UP),
                                Some((sc, false)) if sc == i => format!(" {}", icons::CARET_DOWN),
                                _ => String::new(),
                            };
                            let col = if app.mission.type_sort.is_some_and(|(sc, _)| sc == i) { theme::pal().accent } else { theme::pal().text_bright };
                            ui.add(egui::Label::new(RichText::new(format!("{}{arrow}", t(h))).small().color(col).strong()).truncate().sense(egui::Sense::click()))
                        }).inner;
                        if resp.clicked() {
                            app.mission.type_sort = match app.mission.type_sort {
                                Some((sc, true)) if sc == i => Some((i, false)),
                                Some((sc, false)) if sc == i => None,
                                _ => Some((i, true)),
                            };
                        }
                    }
                });
            });
            ui.add_space(2.0);
            let shift = ui.input(|i| i.modifiers.shift);
            let ctrl = ui.input(|i| i.modifiers.command);
            const ROW_H: f32 = 28.0;
            egui::ScrollArea::vertical().id_salt("types").auto_shrink([false, false]).max_height((ui.available_height() - 4.0).max(80.0)).show_rows(ui, ROW_H + 2.0, shown.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for pos in range {
                    let i = shown[pos];
                    let (f, idx, r) = &rows[i];
                    let k = (f.clone(), *idx);
                    let selected = app.mission.type_sel.contains(&k);
                    let focused = app.mission.type_focus.as_ref() == Some(&k);
                    let mut row = r.clone();
                    let model = model_of_class(classes.as_deref(), &app.assets, &r.name);
                    let bg = if selected || focused { theme::pal().accent_soft } else if pos % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                    let mut row_clicked = false;
                    let mut thumb_rect = egui::Rect::NOTHING;
                    let mut lbl_rect = egui::Rect::NOTHING;
                    let frame_resp = egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(4, 1)).show(ui, |ui| {
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_min_height(ROW_H);
                            ui.spacing_mut().button_padding.y = 1.0;
                            let name_col = if selected || focused { theme::pal().selected_text } else if has_issue(r) { theme::pal().warn } else { theme::pal().text };
                            let resp = ui.allocate_ui_with_layout(vec2(w[0], ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_min_size(vec2(w[0], ROW_H));
                                ui.set_max_width(w[0]);
                                thumb_rect = type_thumb(ui, 24.0, model.as_deref(), &thumbs);
                                let lbl = ui.add(egui::Label::new(RichText::new(&r.name).size(12.0).color(name_col)).truncate().sense(egui::Sense::click()));
                                lbl_rect = lbl.rect;
                                lbl
                            }).inner;
                            row_clicked |= resp.clicked();
                            for (n, slot) in [&mut row.nominal, &mut row.min, &mut row.lifetime, &mut row.restock].into_iter().enumerate() {
                                let col_w = w[n + 1];
                                ui.allocate_ui_with_layout(vec2(col_w, ROW_H), egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                                    ui.set_min_size(vec2(col_w, ROW_H));
                                    ui.set_max_width(col_w);
                                    ui.spacing_mut().interact_size = vec2(col_w, ROW_H - 4.0);
                                    match slot {
                                        Some(v) => { ui.add(egui::DragValue::new(v).speed(if n >= 2 { 10.0 } else { 0.2 })); }
                                        None => { row_clicked |= ui.add(egui::Label::new(RichText::new("-").color(theme::pal().text_dim)).sense(egui::Sense::click())).clicked(); }
                                    }
                                });
                            }
                            row_clicked |= ui.allocate_ui_with_layout(vec2(w[5], ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_min_size(vec2(w[5], ROW_H));
                                ui.set_max_width(w[5]);
                                ui.add(egui::Label::new(RichText::new(r.category.join(", ")).small().color(theme::pal().text_dim)).truncate().sense(egui::Sense::click()))
                            }).inner.clicked();
                            row_clicked |= ui.allocate_ui_with_layout(vec2(w[6], ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_min_size(vec2(w[6], ROW_H));
                                ui.set_max_width(w[6]);
                                ui.add(egui::Label::new(RichText::new(r.usage.iter().chain(&r.usage_user).cloned().collect::<Vec<_>>().join(", ")).small().color(theme::pal().text_dim)).truncate().sense(egui::Sense::click()))
                            }).inner.clicked();
                            let val_w = ui.available_width().max(w[7]);
                            row_clicked |= ui.allocate_ui_with_layout(vec2(val_w, ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_min_size(vec2(val_w, ROW_H));
                                ui.set_max_width(val_w);
                                ui.add(egui::Label::new(RichText::new(r.value.iter().chain(&r.value_user).cloned().collect::<Vec<_>>().join(", ")).small().color(theme::pal().text_dim)).truncate().sense(egui::Sense::click()))
                            }).inner.clicked();
                        });
                    });
                    row_clicked |= frame_resp.response.interact(egui::Sense::click()).clicked();
                    if let Some(m) = model.as_deref() {
                        if ui.rect_contains_pointer(thumb_rect) || ui.rect_contains_pointer(lbl_rect) {
                            egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), egui::Id::new(("type_thumb_tip", pos)), |ui| {
                                if let Some(tex) = thumbs.get(m) {
                                    ui.image((tex, vec2(256.0, 256.0)));
                                }
                                ui.label(RichText::new(m).small().color(theme::pal().text_dim));
                            });
                        }
                    }
                    if row_clicked {
                        if shift {
                            if let Some(a) = app.mission.type_anchor {
                                let (lo, hi) = (a.min(pos), a.max(pos));
                                for p in lo..=hi { if let Some(&j) = shown.get(p) { app.mission.type_sel.insert(key(j)); } }
                            }
                        } else if ctrl {
                            if selected { app.mission.type_sel.remove(&k); } else { app.mission.type_sel.insert(k.clone()); }
                        } else {
                            app.mission.type_sel.clear();
                            app.mission.type_sel.insert(k.clone());
                        }
                        app.mission.type_anchor = Some(pos);
                        app.mission.type_focus = Some(k.clone());
                    }
                    if row != *r { edits.push((f.clone(), *idx, row)); }
                }
            });
        });
    }
    {
        // The type in focus and the bulk edit.
        let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(right_rect).layout(egui::Layout::top_down(egui::Align::Min)));
        right_ui.set_clip_rect(right_rect.intersect(ui.clip_rect()));
        let ui = &mut right_ui;
        egui::ScrollArea::vertical().id_salt("type_detail").auto_shrink([false, false]).show(ui, |ui| {
            let focus = app.mission.type_focus.clone().and_then(|k| rows.iter().find(|(f, i, _)| (f, i) == (&k.0, &k.1)).cloned());
            section(ui, &icons::with(icons::PACKAGE, &t("Type")), true, |ui| {
                let Some((f, idx, r)) = focus else {
                    empty_card(ui, icons::PACKAGE, &t("Click a type in the table."));
                    return;
                };
                let mut row_val = r.clone();
                let focus_lower = row_val.name.to_ascii_lowercase();
                let focus_eff = eff_map.get(&focus_lower).cloned();
                let focus_model = model_of_class(classes.as_deref(), &app.assets, &row_val.name);
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(theme::pal().panel)
                        .stroke(Stroke::new(1.0_f32, theme::pal().border))
                        .corner_radius(4)
                        .inner_margin(egui::Margin::same(4))
                        .show(ui, |ui| {
                            type_thumb(ui, 72.0, focus_model.as_deref(), &thumbs);
                        });
                    ui.vertical(|ui| {
                        theme::details_head(ui, icons::PACKAGE, theme::pal().kind_model, &row_val.name, &f);
                        if let Some(m) = &focus_model {
                            ui.add(egui::Label::new(RichText::new(m).monospace().small().color(theme::pal().text_dim)).truncate());
                        }
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut row_val.name).desired_width(170.0));
                            if std_button(ui, icons::with(icons::MAP_TRIFOLD, &t("Distribution"))).on_hover_text(t("Show where this type spawns across the map.")).clicked() {
                                dist_ui::open_for_type(app, &row_val.name);
                            }
                        });
                    });
                });
                if let Some(et) = focus_eff.as_ref().filter(|e| e.distinct_files > 1) {
                    ui.add_space(4.0);
                    theme::card(ui, theme::pal().accent.gamma_multiply(0.65), |ui| {
                        let mut srcs: Vec<String> = Vec::new();
                        for (sf, _, _) in &et.defs {
                            if !srcs.contains(sf) { srcs.push(sf.clone()); }
                        }
                        ui.label(RichText::new(tf("Merged from {0} files: {1}", &[&et.distinct_files.to_string(), &srcs.join(" → ")])).small().color(theme::pal().text_bright));
                        if app.mission.type_merged_view {
                            const FLABELS: [&str; 12] = ["nominal", "lifetime", "restock", "min", "quantmin", "quantmax", "cost", "flags", "category", "usage", "value", "tag"];
                            let pairs: Vec<String> = FLABELS.iter().zip(et.sources.iter()).filter_map(|(k, s)| s.as_deref().map(|src| format!("{k}: {src}"))).collect();
                            if !pairs.is_empty() {
                                ui.label(RichText::new(pairs.join(" · ")).small().monospace().color(theme::pal().text_dim));
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                theme::card(ui, theme::pal().border, |ui| {
                    ui.columns(2, |cols| {
                        let draw_num = |ui: &mut egui::Ui, label: &str, slot: &mut Option<i64>, is_time: bool| {
                            ui.horizontal(|ui| {
                                let mut on = slot.is_some();
                                if ui.checkbox(&mut on, "").changed() {
                                    *slot = if on { Some(0) } else { None };
                                }
                                ui.allocate_ui_with_layout(vec2(68.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(label).color(if on { theme::pal().text } else { theme::pal().text_dim }));
                                });
                                if let Some(v) = slot {
                                    ui.add(egui::DragValue::new(v).speed(if is_time { 10.0 } else { 1.0 }));
                                    if is_time {
                                        ui.label(RichText::new(mission::ce::format_duration(*v)).small().color(theme::pal().text_dim));
                                    }
                                } else {
                                    ui.label(RichText::new("-").color(theme::pal().text_dim));
                                }
                            });
                        };
                        draw_num(&mut cols[0], "nominal", &mut row_val.nominal, false);
                        draw_num(&mut cols[0], "min", &mut row_val.min, false);
                        draw_num(&mut cols[0], "lifetime", &mut row_val.lifetime, true);
                        draw_num(&mut cols[0], "restock", &mut row_val.restock, true);

                        draw_num(&mut cols[1], "quantmin", &mut row_val.quantmin, false);
                        draw_num(&mut cols[1], "quantmax", &mut row_val.quantmax, false);
                        draw_num(&mut cols[1], "cost", &mut row_val.cost, false);
                    });
                });
                if row_val.nominal.is_some() && row_val.min.is_some() && row_val.nominal < row_val.min {
                    ui.add_space(2.0);
                    ui.colored_label(theme::pal().warn, icons::with(icons::WARNING, &t("nominal is less than min.")));
                }
                if let (Some(q0), Some(q1)) = (row_val.quantmin, row_val.quantmax) {
                    if q0 >= 0 && q1 >= 0 && q0 > q1 {
                        ui.add_space(2.0);
                        ui.colored_label(theme::pal().warn, icons::with(icons::WARNING, &t("quantmin is greater than quantmax.")));
                    }
                }
                ui.add_space(6.0);
                theme::subsection(ui, &t("Flags"), true, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        for (n, name) in mission::ce::TYPE_FLAGS.iter().enumerate() {
                            let on = row_val.flags[n].unwrap_or(false);
                            if theme::tool_button(ui, on, *name).clicked() { row_val.flags[n] = Some(!on); }
                        }
                    });
                });
                for (li, l) in LISTS.iter().enumerate() {
                    let preview = {
                        let (have, extra): (&Vec<String>, &[String]) = match li {
                            0 => (&row_val.category, &[]),
                            1 => (&row_val.usage, &row_val.usage_user),
                            2 => (&row_val.value, &row_val.value_user),
                            _ => (&row_val.tag, &[]),
                        };
                        let all: Vec<&str> = have.iter().chain(extra.iter()).map(String::as_str).collect();
                        if all.is_empty() {
                            t(l)
                        } else {
                            format!("{} ({})", t(l), all.join(", "))
                        }
                    };
                    let default_open = li == 0 || !match li { 0 => &row_val.category, 1 => &row_val.usage, 2 => &row_val.value, _ => &row_val.tag }.is_empty();
                    theme::subsection(ui, &preview, default_open, |ui| {
                        let have = match li { 0 => &mut row_val.category, 1 => &mut row_val.usage, 2 => &mut row_val.value, _ => &mut row_val.tag };
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            for n in &lists[li] {
                                let on = have.iter().any(|h| h.eq_ignore_ascii_case(n));
                                if theme::tool_button(ui, on, n).clicked() {
                                    if !on { if li == 0 { have.clear(); } have.push(n.clone()); } else { have.retain(|h| !h.eq_ignore_ascii_case(n)); }
                                }
                            }
                            for h in have.clone() {
                                if !lists[li].iter().any(|n| n.eq_ignore_ascii_case(&h)) {
                                    ui.label(RichText::new(format!("{h} ?")).color(theme::pal().error)).on_hover_text(t("Not in cfglimitsdefinition.xml"));
                                }
                            }
                        });
                        let groups = match li { 1 => Some((&user_usage, &mut row_val.usage_user)), 2 => Some((&user_value, &mut row_val.value_user)), _ => None };
                        if let Some((all, have)) = groups {
                            if !all.is_empty() {
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                                    ui.label(RichText::new(t("Groups:")).small().color(theme::pal().text_dim));
                                    for n in all {
                                        let on = have.contains(n);
                                        if theme::tool_button(ui, on, n).clicked() { if !on { have.push(n.clone()); } else { have.retain(|h| h != n); } }
                                    }
                                });
                            }
                        }
                    });
                }
                let (spawn_refs, ev_refs) = mission(app).map(|m| mission::ce::type_references(m, &row_val.name)).unwrap_or_default();
                let preset_refs = mission(app).map(|m| mission::ce::type_preset_references(m, &row_val.name)).unwrap_or_default();
                let mut jump_spw: Option<(String, bool)> = None;
                let mut jump_ev: Option<String> = None;
                if !spawn_refs.is_empty() || !preset_refs.is_empty() || !ev_refs.is_empty() {
                    theme::subsection(ui, &t("Used in"), false, |ui| {
                        if !spawn_refs.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("cfgspawnabletypes.xml:").small().color(theme::pal().text_dim));
                                for sr in &spawn_refs {
                                    if ui.small_button(sr).clicked() { jump_spw = Some((sr.clone(), false)); }
                                }
                            });
                        }
                        if !preset_refs.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("cfgrandompresets.xml:").small().color(theme::pal().text_dim));
                                for (pk, pr) in &preset_refs {
                                    if ui.small_button(format!("{pk}:{pr}")).clicked() { jump_spw = Some((pr.clone(), true)); }
                                }
                            });
                        }
                        if !ev_refs.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("events.xml:").small().color(theme::pal().text_dim));
                                for er in &ev_refs {
                                    if ui.small_button(er).clicked() { jump_ev = Some(er.clone()); }
                                }
                            });
                        }
                    });
                }
                if let Some((name, is_pre)) = jump_spw {
                    spawnables_ui::open_for_name(app, &name, is_pre);
                }
                if let Some(ev_name) = jump_ev {
                    app.mission.event_filter = ev_name;
                    app.mission.tab = Tab::Events;
                }
                if row_val != r { edits.push((f.clone(), idx, row_val)); }
            });
            section(ui, &icons::with(icons::SLIDERS_HORIZONTAL, &tf("Change the selected types ({0})", &[&sel_n.to_string()])), sel_n > 1, |ui| bulk_ui(app, ui, &lists, &files, &rows));
            section(ui, &icons::with(icons::PLUS, &t("Add and remove")), false, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut app.mission.new_name).hint_text(t("Class name")).desired_width(140.0));
                    egui::ComboBox::from_id_salt("type_preset").width(115.0).selected_text(t(app.mission.type_preset.label())).show_ui(ui, |ui| {
                        for p in mission::ce::TypePreset::ALL {
                            ui.selectable_value(&mut app.mission.type_preset, p, t(p.label()));
                        }
                    });
                    let target = app.mission.type_file.clone().or_else(|| files.first().cloned()).unwrap_or_else(|| "db/types.xml".into());
                    let can_add = !app.mission.new_name.trim().is_empty();
                    let clicked = ui.add_enabled_ui(can_add, |ui| {
                        accent_button(ui, icons::with(icons::PLUS, &t("New type"))).on_hover_text(target.clone()).clicked()
                    }).inner;
                    if clicked {
                        let name = app.mission.new_name.trim().to_string();
                        let existing: Vec<String> = rows.iter().filter(|(_, _, r)| r.name.eq_ignore_ascii_case(&name)).map(|(f, _, _)| f.clone()).collect();
                        if !existing.is_empty() {
                            app.warn(tf("{0} already exists in {1} (this entry will override or duplicate it).", &[&name, &existing.join(", ")]));
                        }
                        let preset = app.mission.type_preset;
                        if let Some(m) = mission_mut(app) {
                            m.ensure_xml(&target, "types");
                        }
                        let edits: Vec<_> = mission_mut(app).and_then(|m| mission::insert_child(m, &target, &[], None, mission::ce::TypeRow::with_preset(&name, preset))).into_iter().collect();
                        push(app, &t("New type"), edits);
                        app.mission.type_filter = name;
                        app.mission.new_name.clear();
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let del_clicked = ui.add_enabled_ui(sel_n > 0, |ui| {
                        danger_button(ui, icons::with(icons::TRASH, &tf("Delete the selected types ({0})", &[&sel_n.to_string()]))).clicked()
                    }).inner;
                    if del_clicked {
                        let mut sel: Vec<(String, usize)> = app.mission.type_sel.iter().cloned().collect();
                        // Last first, so the indexes of the others stay right.
                        sel.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
                        let mut edits = Vec::new();
                        for (f, i) in sel {
                            edits.extend(mission_mut(app).and_then(|m| mission::remove_child(m, &f, &[], i)));
                        }
                        app.mission.type_sel.clear();
                        app.mission.type_focus = None;
                        push(app, &t("Delete types"), edits);
                    }
                    if std_button(ui, icons::with(icons::EXPORT, &t("Import types.xml..."))).clicked() {
                        import_types_xml(app, &files);
                    }
                    ui.checkbox(&mut app.mission.type_import_overwrite, t("Overwrite existing"));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let key = egui::Id::new("new_types_file");
                    let mut name: String = ui.data_mut(|d| d.get_temp(key).unwrap_or_default());
                    ui.add(egui::TextEdit::singleline(&mut name).hint_text("types_custom.xml").desired_width(170.0));
                    let ok = name.trim().ends_with(".xml");
                    let clicked = ui.add_enabled_ui(ok, |ui| {
                        std_button(ui, icons::with(icons::FILE_PLUS, &t("New types file"))).on_hover_text(t("Makes the file in the folder custom and adds it to cfgeconomycore.xml.")).clicked()
                    }).inner;
                    if clicked {
                        let n = name.trim().to_string();
                        let edits: Vec<MissionEdit> = mission_mut(app).map(|m| mission::ce::add_ce_file(m, "custom", &n, "types", "types")).unwrap_or_default();
                        push(app, &t("New types file"), edits);
                        name.clear();
                    }
                    ui.data_mut(|d| d.insert_temp(key, name));
                });
                ui.add_space(4.0);
                missing_classes_ui(app, ui, classes.as_deref(), &rows, &files);
            });
        });
    }
    for (f, idx, row) in edits {
        edit_el(app, &t("Edit type"), &f, &[idx], |e| row.write(e));
    }
}

fn import_types_xml(app: &mut App, files: &[String]) {
    let Some(path) = rfd::FileDialog::new().add_filter("types.xml", &["xml"]).set_title(t("Choose a types.xml")).pick_file() else { return };
    let Ok(bytes) = std::fs::read(&path) else { app.error(t("Could not read that file.")); return };
    let Ok(doc) = mission::xml::parse(&bytes) else { app.error(t("Could not parse that XML file.")); return };
    let target = app.mission.type_file.clone().or_else(|| files.first().cloned()).unwrap_or_else(|| "db/types.xml".into());
    let overwrite = app.mission.type_import_overwrite;
    let Some(m) = mission_mut(app) else { return };
    let (edits, added, updated) = mission::ce::merge_types(m, &target, &doc, overwrite);
    push(app, &t("Import types.xml"), edits);
    app.info(tf("{0} added, {1} updated", &[&added.to_string(), &updated.to_string()]));
}

fn missing_classes_ui(app: &mut App, ui: &mut egui::Ui, classes: Option<&mission::classes::ClassIndex>, rows: &[(String, usize, mission::ce::TypeRow)], files: &[String]) {
    theme::subsection(ui, &t("Missing classes from work drive"), false, |ui| {
        let Some(idx) = classes else {
            crate::panels::about(ui, &t("Reading the classes of the configs..."));
            return;
        };
        let have: std::collections::HashSet<String> = rows.iter().map(|(_, _, r)| r.name.to_ascii_lowercase()).collect();
        let filt = app.mission.type_missing_filter.to_ascii_lowercase();
        let all_missing: Vec<(String, &'static str)> = idx.item_classes().into_iter()
            .filter(|(c, _)| !have.contains(&c.to_ascii_lowercase()))
            .filter(|(c, cat)| filt.is_empty() || c.to_ascii_lowercase().contains(&filt) || cat.contains(&filt))
            .collect();
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut app.mission.type_missing_filter).hint_text(t("Filter classes...")).desired_width(150.0));
            ui.label(RichText::new(tf("{0} missing", &[&all_missing.len().to_string()])).small().color(theme::pal().text_dim));
        });
        let target = app.mission.type_file.clone().or_else(|| files.first().cloned()).unwrap_or_else(|| "db/types.xml".into());
        if !all_missing.is_empty() {
            ui.add_space(2.0);
            dark_box(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("missing_types").max_height(150.0).auto_shrink([false, true]).show_rows(ui, 22.0, all_missing.len(), |ui, range| {
                    for i in range {
                        let (cname, cat) = &all_missing[i];
                        ui.horizontal(|ui| {
                            if ui.small_button(icons::PLUS).on_hover_text(target.clone()).clicked() {
                                let preset = mission::ce::TypePreset::from_category(cat);
                                if let Some(m) = mission_mut(app) { m.ensure_xml(&target, "types"); }
                                let edits: Vec<_> = mission_mut(app).and_then(|m| mission::insert_child(m, &target, &[], None, mission::ce::TypeRow::with_preset(cname, preset))).into_iter().collect();
                                push(app, &t("New type"), edits);
                            }
                            ui.add(egui::Label::new(RichText::new(cname).small()).truncate());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.weak(*cat);
                            });
                        });
                    }
                });
            });
        }
    });
}

fn bulk_ui(app: &mut App, ui: &mut egui::Ui, lists: &[Vec<String>], files: &[String], rows: &[(String, usize, mission::ce::TypeRow)]) {
    use mission::ce::BulkOp;
    let focus_row = app.mission.type_focus.as_ref().and_then(|k| rows.iter().find(|(f, i, _)| (f, i) == (&k.0, &k.1)).map(|(_, _, r)| r.clone()));
    let s = &mut app.mission;
    let mut op: Option<BulkOp> = None;
    let mut paste_profile: Option<mission::ce::TypeRow> = None;
    let mut move_to: Option<String> = None;

    const SCALE_FIELDS: [(&str, &str); 4] = [
        ("nominal", "Nominal and min ×"),
        ("lifetime", "Lifetime ×"),
        ("restock", "Restock ×"),
        ("cost", "Cost ×"),
    ];
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("bulk_scale_field").width(125.0).selected_text(t(SCALE_FIELDS[s.type_scale_field.min(3)].1)).show_ui(ui, |ui| {
            for (i, (_, lbl)) in SCALE_FIELDS.iter().enumerate() {
                ui.selectable_value(&mut s.type_scale_field, i, t(lbl));
            }
        });
        ui.add(egui::DragValue::new(&mut s.bulk_factor).range(0.0..=100.0).speed(0.05).max_decimals(2));
        let key = SCALE_FIELDS[s.type_scale_field.min(3)].0;
        if ui.add(egui::Button::new(t("Apply")).min_size(vec2(0.0, 22.0))).clicked() { op = Some(BulkOp::Scale(key, s.bulk_factor as f64)); }
        if ui.add(egui::Button::new("×0.5").min_size(vec2(0.0, 22.0))).clicked() { op = Some(BulkOp::Scale(key, 0.5)); }
        if ui.add(egui::Button::new("×2").min_size(vec2(0.0, 22.0))).clicked() { op = Some(BulkOp::Scale(key, 2.0)); }
        if ui.add(egui::Button::new("nominal = 0").min_size(vec2(0.0, 22.0))).clicked() { op = Some(BulkOp::Set("nominal", 0)); }
    });
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("bulk_field").selected_text(NUM_FIELDS[s.bulk_field]).show_ui(ui, |ui| {
            for (i, f) in NUM_FIELDS.iter().enumerate() { ui.selectable_value(&mut s.bulk_field, i, *f); }
        });
        ui.label("=");
        ui.add(egui::DragValue::new(&mut s.bulk_value));
        if ui.add(egui::Button::new(t("Set")).min_size(vec2(0.0, 22.0))).clicked() { op = Some(BulkOp::Set(NUM_FIELDS[s.bulk_field], s.bulk_value)); }
        ui.label("+/-");
        ui.add(egui::DragValue::new(&mut s.bulk_delta));
        if ui.add(egui::Button::new(t("Add delta")).min_size(vec2(0.0, 22.0))).clicked() { op = Some(BulkOp::AddDelta(NUM_FIELDS[s.bulk_field], s.bulk_delta)); }
    });
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("bulk_list").selected_text(LISTS[s.bulk_list]).show_ui(ui, |ui| {
            for (i, f) in LISTS.iter().enumerate() { ui.selectable_value(&mut s.bulk_list, i, *f); }
        });
        egui::ComboBox::from_id_salt("bulk_name").selected_text(s.bulk_name.clone()).show_ui(ui, |ui| {
            for n in &lists[s.bulk_list] { ui.selectable_value(&mut s.bulk_name, n.clone(), n); }
        });
        let ok = !s.bulk_name.is_empty();
        if ui.add_enabled(ok, egui::Button::new(t("Add")).min_size(vec2(0.0, 22.0))).clicked() { op = Some(BulkOp::Add(LISTS[s.bulk_list], s.bulk_name.clone())); }
        if ui.add_enabled(ok, egui::Button::new(t("Remove")).min_size(vec2(0.0, 22.0))).clicked() { op = Some(BulkOp::Remove(LISTS[s.bulk_list], s.bulk_name.clone())); }
    });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        for (i, f) in mission::ce::TYPE_FLAGS.iter().enumerate() {
            ui.menu_button(*f, |ui| {
                if ui.button(t("On")).clicked() { op = Some(BulkOp::Flag(i, true)); ui.close_menu(); }
                if ui.button(t("Off")).clicked() { op = Some(BulkOp::Flag(i, false)); ui.close_menu(); }
            });
        }
    });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(focus_row.is_some(), egui::Button::new(icons::with(icons::COPY, &t("Copy settings"))).min_size(vec2(0.0, 22.0))).clicked() {
            s.type_copied = focus_row;
        }
        if ui.add_enabled(s.type_copied.is_some() && !s.type_sel.is_empty(), egui::Button::new(t("Paste to selected")).min_size(vec2(0.0, 22.0))).clicked() {
            paste_profile = s.type_copied.clone();
        }
    });
    if files.len() > 1 {
        if s.type_move_target.is_empty() || !files.contains(&s.type_move_target) {
            s.type_move_target = files[0].clone();
        }
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("bulk_move_file").width(170.0).selected_text(s.type_move_target.clone()).show_ui(ui, |ui| {
                for f in files { ui.selectable_value(&mut s.type_move_target, f.clone(), f); }
            });
            if ui.add_enabled(!s.type_sel.is_empty(), egui::Button::new(t("Move to file")).min_size(vec2(0.0, 22.0))).clicked() {
                move_to = Some(s.type_move_target.clone());
            }
        });
    }
    if let Some(target_file) = move_to {
        let sel: Vec<(String, usize)> = app.mission.type_sel.iter().cloned().collect();
        let edits = mission_mut(app).map(|m| mission::ce::move_types(m, &sel, &target_file)).unwrap_or_default();
        let n = edits.len();
        if n > 0 {
            app.mission.type_sel.clear();
            app.mission.type_focus = None;
            push(app, &t("Move types"), edits);
            app.info(tf("Moved to {0}", &[&target_file]));
        }
        return;
    }
    if let Some(profile) = paste_profile {
        let sel: Vec<(String, usize)> = app.mission.type_sel.iter().cloned().collect();
        let mut edits = Vec::new();
        for (f, i) in sel {
            let prof = profile.clone();
            edits.extend(mission_mut(app).and_then(|m| mission::element_edit(m, &f, &[i], |e| {
                let mut r = mission::ce::TypeRow::read(e);
                r.copy_profile_from(&prof);
                r.write(e);
            })));
        }
        let n = edits.len();
        push(app, &t("Paste type settings"), edits);
        app.info(tf("{0} types changed", &[&n.to_string()]));
        return;
    }
    let Some(op) = op else { return };
    let sel: Vec<(String, usize)> = app.mission.type_sel.iter().cloned().collect();
    let mut edits = Vec::new();
    for (f, i) in sel {
        let op = op.clone();
        edits.extend(mission_mut(app).and_then(|m| mission::element_edit(m, &f, &[i], |e| {
            let mut r = mission::ce::TypeRow::read(e);
            op.apply(&mut r);
            r.write(e);
        })));
    }
    let n = edits.len();
    push(app, &t("Change types"), edits);
    app.info(tf("{0} types changed", &[&n.to_string()]));
}

// ---------------------------------------------------------------- events

fn events_tab(app: &mut App, ui: &mut egui::Ui) {
    let m = mission(app).unwrap();
    let files = m.ce_files("events");
    let type_names: Vec<String> = { let mut v: Vec<String> = mission::ce::all_types(m).into_iter().map(|(_, _, r)| r.name).collect(); v.sort(); v.dedup(); v };
    let spawns = places::collect(m, &[PlaceKind::EventSpawn]);
    let mut list: Vec<(String, usize, String)> = Vec::new();
    for f in &files {
        if let Some(d) = m.xml(f) {
            for i in element_indexes(&d.root, |e| e.name == "event") {
                if let Node::Element(e) = &d.root.children[i] { list.push((f.clone(), i, e.attr("name").unwrap_or("").to_string())); }
            }
        }
    }
    let eff_events: HashMap<String, Vec<String>> = if app.mission.event_merged_view {
        mission::ce::effective_events(m).into_iter().map(|(srcs, ee)| (ee.name.to_ascii_lowercase(), srcs)).collect()
    } else {
        HashMap::new()
    };
    let focus = app.mission.event_sel.clone().and_then(|(f, i)| m.xml(&f).and_then(|d| d.root.children.get(i)).and_then(|n| if let Node::Element(e) = n { Some((f, i, e.clone())) } else { None }));
    let mut edit: Option<(String, usize, mission::ce::EventRow)> = None;
    let mut add: Option<(String, Element)> = None;
    let mut remove: Option<(String, usize)> = None;
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        theme::card(ui, theme::pal().border, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.mission.event_filter).hint_text(format!("{} {}", icons::MAGNIFYING_GLASS, t("Search..."))).desired_width(160.0));
                if accent_button(ui, icons::with(icons::PLUS, &t("New event"))).clicked() {
                    add = Some((files.first().cloned().unwrap_or_else(|| "db/events.xml".into()), mission::ce::EventRow::new_element("NewEvent")));
                }
                ui.checkbox(&mut app.mission.event_merged_view, t("Merged"));
            });
        });
        ui.add_space(4.0);
        let filter = app.mission.event_filter.to_lowercase();
        let shown: Vec<&(String, usize, String)> = list.iter().filter(|(_, _, n)| filter.is_empty() || n.to_lowercase().contains(&filter)).collect();
        dark_box(ui, |ui| {
            let list_h = (ui.available_height() - 4.0).max(80.0);
            egui::ScrollArea::vertical().id_salt("events").max_height(list_h).auto_shrink([false, false]).show_rows(ui, 22.0, shown.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (f, i, n) in &shown[range] {
                    let count = spawns.iter().filter(|p| &p.group == n).count();
                    let right = if count > 0 { count.to_string() } else { String::new() };
                    let active = app.mission.event_sel.as_ref() == Some(&(f.clone(), *i));
                    if theme::list_row(ui, active, icons::LIGHTNING, kind_color(PlaceKind::EventSpawn), n, &right).clicked() {
                        app.mission.event_sel = Some((f.clone(), *i));
                    }
                }
            });
        });
        let ui = &mut cols[1];
        let Some((f, i, e)) = focus else {
            empty_card(ui, icons::LIGHTNING, &t("Pick an event."));
            return;
        };
        let r = mission::ce::EventRow::read(&e);
        let eff_ev = eff_events.get(&r.name.to_ascii_lowercase()).cloned();
        let spawner_warns = mission(app).map(|m| mission::ce::event_spawner_warnings(m, &r)).unwrap_or_default();
        let mut ev = r.clone();
        egui::ScrollArea::vertical().id_salt("event_detail").auto_shrink([false, false]).show(ui, |ui| {
            theme::details_head(ui, icons::LIGHTNING, kind_color(PlaceKind::EventSpawn), &ev.name, &f);
            ui.add_space(4.0);
            if let Some(srcs) = &eff_ev {
                if srcs.len() > 1 {
                    theme::card(ui, theme::pal().accent.gamma_multiply(0.65), |ui| {
                        ui.label(RichText::new(tf("Merged from {0} files: {1}", &[&srcs.len().to_string(), &srcs.join(" → ")])).small().color(theme::pal().text_bright));
                    });
                    ui.add_space(4.0);
                }
            }
            if !spawner_warns.is_empty() {
                theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
                    for w in &spawner_warns {
                        ui.colored_label(theme::pal().warn, icons::with(icons::WARNING, &t(w)));
                    }
                });
                ui.add_space(4.0);
            }
            let ev_spawns: Vec<&Place> = spawns.iter().filter(|p| p.group.eq_ignore_ascii_case(&r.name)).collect();
            let n = ev_spawns.len();
            theme::card(ui, theme::pal().border, |ui| {
                ui.label(RichText::new(tf("{0} spawns on the map", &[&n.to_string()])).small().color(theme::pal().text_dim));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if accent_button(ui, icons::with(icons::MAP_PIN, &t("Place spawns on the map"))).clicked() {
                        app.mission.event = r.name.clone();
                        app.mission.tool = MapTool::EventSpawn;
                        app.mission.shown.insert(PlaceKind::EventSpawn);
                        app.mode = Mode::Mission;
                    }
                    if std_button(ui, icons::with(icons::COPY, &t("Duplicate"))).clicked() {
                        let mut c = e.clone();
                        c.set_attr("name", format!("{}_copy", r.name));
                        add = Some((f.clone(), c));
                    }
                    if danger_button(ui, icons::with(icons::TRASH, &t("Delete"))).clicked() { remove = Some((f.clone(), i)); }
                });
            });
            if !ev_spawns.is_empty() {
                ui.add_space(4.0);
                let mut fly_target: Option<Place> = None;
                theme::subsection(ui, &tf("{0} spawns on the map", &[&n.to_string()]), true, |ui| {
                    dark_box(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt(("ev_spawns_list", &r.name)).max_height(170.0).auto_shrink([false, true]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            for (si, sp) in ev_spawns.iter().enumerate() {
                                let bg = if si % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                                egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(5, 2)).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let mut info = format!("#{}  {:.0}, {:.0}", si + 1, sp.x, sp.z);
                                        if let Some(g) = &sp.sub {
                                            info.push_str(&format!(" · {g}"));
                                        }
                                        ui.add(egui::Label::new(RichText::new(info).small().monospace().color(theme::pal().text)).truncate());
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button(icons::CROSSHAIR).on_hover_text(t("Move the camera here")).clicked() {
                                                fly_target = Some((*sp).clone());
                                            }
                                        });
                                    });
                                });
                            }
                        });
                    });
                });
                if let Some(sp) = fly_target {
                    app.mission.selected = Some(sp.at);
                    app.mission.shown.insert(PlaceKind::EventSpawn);
                    app.mode = Mode::Mission;
                    crate::goto::fly_to(app, dz_core::goto::Spot { x: sp.x, z: sp.z, radius: sp.radius.max(30.0) });
                }
            }
            ui.add_space(6.0);
            section(ui, &icons::with(icons::SLIDERS_HORIZONTAL, &t("Events")), true, |ui| {
                row(ui, &t("Name"), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut ev.name).desired_width(f32::INFINITY));
                });
                row(ui, "position", |ui| {
                    let mut p = ev.position.clone().unwrap_or_default();
                    theme::segmented(ui, &mut p, &[
                        ("fixed".into(), "fixed".into(), String::new()),
                        ("player".into(), "player".into(), String::new()),
                        ("uniform".into(), "uniform".into(), String::new()),
                    ]);
                    ev.position = Some(p);
                });
                row(ui, "limit", |ui| {
                    let mut p = ev.limit.clone().unwrap_or_default();
                    theme::segmented(ui, &mut p, &[
                        ("child".into(), "child".into(), String::new()),
                        ("mixed".into(), "mixed".into(), String::new()),
                        ("custom".into(), "custom".into(), String::new()),
                        ("parent".into(), "parent".into(), String::new()),
                    ]);
                    ev.limit = Some(p);
                });
                row(ui, "secondary", |ui| {
                    let mut s = ev.secondary.clone().unwrap_or_default();
                    if ui.add(egui::TextEdit::singleline(&mut s).desired_width(f32::INFINITY)).changed() {
                        ev.secondary = if s.is_empty() { None } else { Some(s) };
                    }
                });
                ui.add_space(4.0);
                egui::Grid::new("ev_nums").num_columns(4).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                    let names = ["nominal", "min", "max", "lifetime", "restock", "saferadius", "distanceradius", "cleanupradius"];
                    let slots = [&mut ev.nominal, &mut ev.min, &mut ev.max, &mut ev.lifetime, &mut ev.restock, &mut ev.saferadius, &mut ev.distanceradius, &mut ev.cleanupradius];
                    for (n, s) in slots.into_iter().enumerate() {
                        ui.label(RichText::new(names[n]).color(theme::pal().text_dim));
                        match s { Some(v) => { ui.add(egui::DragValue::new(v)); } None => { if ui.small_button(icons::PLUS).clicked() { *s = Some(0); } } }
                        if n % 2 == 1 { ui.end_row(); }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let mut a = ev.active.unwrap_or(false);
                    if ui.checkbox(&mut a, "active").changed() { ev.active = Some(a); }
                    for (n, name) in mission::ce::EVENT_FLAGS.iter().enumerate() {
                        let mut on = ev.flags[n].unwrap_or(false);
                        if ui.checkbox(&mut on, *name).changed() { ev.flags[n] = Some(on); }
                    }
                });
            });
            section(ui, &icons::with(icons::CUBE, &t("Children")), true, |ui| {
                let mut del = None;
                dark_box(ui, |ui| {
                    egui::ScrollArea::horizontal().id_salt("ev_children_scroll").show(ui, |ui| {
                        egui::Grid::new("ev_children").num_columns(9).striped(true).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
                            for h in ["type", "min", "max", "lootmin", "lootmax", "deloot", "secondary", "trace", ""] { ui.label(RichText::new(h).small().color(theme::pal().text_bright).strong()); }
                            ui.end_row();
                            for (n, c) in ev.children.iter_mut().enumerate() {
                                egui::ComboBox::from_id_salt(("evc", n)).width(160.0).selected_text(c.kind.clone()).height(300.0).show_ui(ui, |ui| {
                                    ui.text_edit_singleline(&mut c.kind);
                                    let f = c.kind.to_lowercase();
                                    for tn in type_names.iter().filter(|x| x.to_lowercase().contains(&f)).take(200) { ui.selectable_value(&mut c.kind, tn.clone(), tn); }
                                });
                                for v in [&mut c.min, &mut c.max, &mut c.lootmin, &mut c.lootmax] { ui.add(egui::DragValue::new(v)); }
                                let mut de = c.deloot.unwrap_or(0) != 0;
                                if ui.checkbox(&mut de, "").on_hover_text(t("Child inherits event deloot / dynamic loot table.")).changed() {
                                    c.deloot = Some(if de { 1 } else { 0 });
                                }
                                let mut sec = c.spawnsecondary.unwrap_or(false);
                                if ui.checkbox(&mut sec, "").on_hover_text(t("Spawn secondary infected event near this child.")).changed() {
                                    c.spawnsecondary = Some(sec);
                                }
                                let mut tr = c.trace.unwrap_or(false);
                                if ui.checkbox(&mut tr, "").on_hover_text(t("Trace / cluster spawn child flag (1.30).")).changed() {
                                    c.trace = Some(tr);
                                }
                                if ui.add(egui::Button::new(icons::TRASH).frame(false).min_size(vec2(20.0, 20.0))).clicked() { del = Some(n); }
                                ui.end_row();
                            }
                        });
                    });
                });
                if let Some(n) = del { ev.children.remove(n); }
                ui.add_space(4.0);
                if std_button(ui, icons::with(icons::PLUS, &t("Add child"))).clicked() {
                    ev.children.push(ev.children.last().cloned().unwrap_or(mission::ce::EventChild { kind: String::new(), min: 1, max: 1, lootmin: 0, lootmax: 0, ..Default::default() }));
                }
            });
            section(ui, &icons::with(icons::STACK, &t("Event groups (cfgeventgroups.xml)")), true, |ui| {
                event_groups_ui(app, ui, &r.name);
            });
            if ev != r { edit = Some((f.clone(), i, ev)); }
        });
    });
    if let Some((f, i, row)) = edit {
        edit_el(app, &t("Edit event"), &f, &[i], |e| row.write(e));
    }
    if let Some((f, e)) = add {
        if let Some(m) = mission_mut(app) { m.ensure_xml(&f, "events"); }
        let edits: Vec<_> = mission_mut(app).and_then(|m| mission::insert_child(m, &f, &[], None, e)).into_iter().collect();
        push(app, &t("New event"), edits);
        let n = mission(app).and_then(|m| m.xml(&f)).map(|d| d.root.children.len() - 1);
        app.mission.event_sel = n.map(|n| (f, n));
    }
    if let Some((f, i)) = remove {
        let edits: Vec<_> = mission_mut(app).and_then(|m| mission::remove_child(m, &f, &[], i)).into_iter().collect();
        push(app, &t("Delete event"), edits);
        app.mission.event_sel = None;
    }
}

fn spawnable_tab(app: &mut App, ui: &mut egui::Ui) {
    spawnables_ui::tab(app, ui);
}

// ---------------------------------------------------------------- players

fn players_tab(app: &mut App, ui: &mut egui::Ui) {
    let Some(file) = mission(app).and_then(|m| m.key("cfgplayerspawnpoints.xml")) else {
        if missing_file_card(ui, "cfgplayerspawnpoints.xml", &t("Make it")) {
            let meta = app.doc.as_ref().unwrap().world.meta.clone();
            edit_file(app, &t("Player spawns"), "cfgplayerspawnpoints.xml", |m| {
                let g = Some(("Spawn", meta.spawn));
                m.put("cfgplayerspawnpoints.xml", mission::FileData::Xml(mission::xml::XmlDoc::new(Element::new("playerspawnpoints").with_child(mission::templates::spawn_section("fresh", g)).with_child(mission::templates::spawn_section("hop", g)).with_child(mission::templates::spawn_section("travel", g)))));
            });
            flush(app);
        }
        return;
    };
    let root = mission(app).unwrap().xml(&file).unwrap().root.clone();
    let sections: Vec<(usize, String)> = element_indexes(&root, |_| true).into_iter().map(|i| (i, if let Node::Element(e) = &root.children[i] { e.name.clone() } else { String::new() })).collect();
    let sec_choices: Vec<(String, String, String)> = sections.iter().map(|(_, s)| (s.clone(), s.clone(), String::new())).collect();
    if !sec_choices.is_empty() {
        theme::segmented(ui, &mut app.mission.section, &sec_choices);
    }
    ui.add_space(6.0);
    let Some((si, _)) = sections.iter().find(|(_, s)| *s == app.mission.section).cloned() else { return };
    let Node::Element(sec) = &root.children[si] else { return };
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        egui::ScrollArea::vertical().id_salt("ps_params").auto_shrink([false, false]).show(ui, |ui| {
            for (pi, p) in sec.children.iter().enumerate() {
                let Node::Element(p) = p else { continue };
                if p.name == "generator_posbubbles" { continue; }
                let mut copy = p.clone();
                section(ui, &p.name, true, |ui| {
                    let names: Vec<String> = copy.elements().map(|e| e.name.clone()).collect();
                    for n in names {
                        let text = copy.child_text(&n).unwrap_or_default();
                        if matches!(text.trim(), "true" | "false") {
                            let mut b = text.trim() == "true";
                            if theme::check_row(ui, &mut b, &n).changed() {
                                copy.child_mut(&n).unwrap().set_text(if b { "true" } else { "false" });
                            }
                        } else {
                            row(ui, &n, |ui| { num_text(ui, &mut copy, &n, 1.0); });
                        }
                    }
                });
                if copy != *p { edit_el(app, &t("Player spawns"), &file, &[si, pi], |e| *e = copy); }
            }
        });
        let ui = &mut cols[1];
        let Some(bi) = sec.children.iter().position(|n| matches!(n, Node::Element(e) if e.name == "generator_posbubbles")) else { return };
        let Node::Element(bubbles) = &sec.children[bi] else { return };
        let groups = element_indexes(bubbles, |e| e.name == "group");
        theme::card(ui, theme::pal().border, |ui| {
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, icons::with(icons::MAP_PIN, &t("Place on the map"))).clicked() {
                    app.mission.tool = MapTool::PlayerSpawn;
                    app.mission.spawn_section = app.mission.section.clone();
                    app.mission.shown.insert(PlaceKind::PlayerSpawn);
                    app.mode = Mode::Mission;
                }
                if std_button(ui, icons::with(icons::MAP_TRIFOLD, &t("Groups from key points"))).on_hover_text(t("One group at each town and village key point of the map.")).clicked() {
                    spawns_from_keypoints(app);
                }
            });
            let loose = bubbles.children_named("pos").count();
            if loose > 0 {
                ui.add_space(2.0);
                crate::panels::about(ui, &tf("{0} positions outside groups", &[&loose.to_string()]));
            }
        });
        ui.add_space(4.0);
        section(ui, &icons::with(icons::PERSON_SIMPLE_WALK, &format!("{} ({})", t("Groups"), groups.len())), true, |ui| {
            dark_box(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("ps_groups").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for gi in &groups {
                        let Node::Element(g) = &bubbles.children[*gi] else { continue };
                        let n = g.children_named("pos").count();
                        let gname = g.attr("name").unwrap_or("");
                        if theme::list_row(ui, app.mission.player_group == Some(*gi), icons::MAP_PIN, kind_color(PlaceKind::PlayerSpawn), gname, &n.to_string()).clicked() {
                            app.mission.player_group = Some(*gi);
                            app.mission.spawn_group = gname.to_string();
                            app.mission.spawn_section = app.mission.section.clone();
                        }
                    }
                });
            });
        });
        if let Some(gi) = app.mission.player_group.filter(|g| groups.contains(g)) {
            let Node::Element(g) = &bubbles.children[gi] else { return };
            let mut copy = g.clone();
            ui.add_space(4.0);
            dark_box(ui, |ui| {
                let h = (ui.available_height() - 4.0).max(80.0);
                egui::ScrollArea::vertical().id_salt("ps_group").max_height(h).auto_shrink([false, false]).show(ui, |ui| { tree_ui(ui, &mut copy, "ps_group"); });
            });
            if copy != *g { edit_el(app, &t("Player spawns"), &file, &[si, bi, gi], |e| *e = copy); }
        }
    });
}

fn spawns_from_keypoints(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    let points: Vec<_> = doc.world.keypoints.iter().filter(|k| dz_core::keypoints::is_town(&k.kind)).cloned().collect();
    if points.is_empty() {
        app.warn(t("The map has no town or village key points."));
        return;
    }
    let section = app.mission.section.clone();
    let mut edits = Vec::new();
    for k in &points {
        let name = dz_core::keypoints::ascii_name(k);
        if let Some(m) = mission_mut(app) { edits.extend(places::add_player_spawn(m, &section, &name, k.x, k.z)); }
    }
    push(app, &t("Groups from key points"), edits);
    app.info(tf("{0} spawn groups added", &[&points.len().to_string()]));
}

// ---------------------------------------------------------------- territories

fn territories_tab(app: &mut App, ui: &mut egui::Ui) {
    let m = mission(app).unwrap();
    let files = m.territory_files();
    let zones = places::collect(m, &[PlaceKind::Territory]);
    let mut sel = app.mission.file_sel.clone().filter(|f| files.contains(f) || f.eq_ignore_ascii_case("cfgenvironment.xml")).unwrap_or_else(|| files.first().cloned().unwrap_or_else(|| "cfgenvironment.xml".into()));
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        theme::card(ui, theme::pal().border, |ui| {
            crate::panels::about(ui, &t(file_help("cfgenvironment.xml").unwrap()));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, icons::with(icons::MAP_PIN, &t("Place zones on the map"))).clicked() {
                    if sel.starts_with("env/") { app.mission.zone_file = sel.clone(); }
                    app.mission.tool = MapTool::Zone;
                    app.mission.shown.insert(PlaceKind::Territory);
                    app.mode = Mode::Mission;
                }
                if sel.starts_with("env/") {
                    let only = app.mission.territory_filter_on && app.mission.zone_file == sel;
                    let label = if only { t("Show all territories") } else { t("Show only selected") };
                    if std_button(ui, icons::with(if only { icons::EYE } else { icons::EYE_SLASH }, &label)).clicked() {
                        if only {
                            app.mission.territory_filter_on = false;
                        } else {
                            app.mission.zone_file = sel.clone();
                            app.mission.territory_filter_on = true;
                            app.mission.shown.insert(PlaceKind::Territory);
                        }
                    }
                }
            });
        });
        ui.add_space(4.0);
        dark_box(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("terr_files").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if theme::list_row(ui, sel.eq_ignore_ascii_case("cfgenvironment.xml"), icons::FILE_CODE, theme::pal().kind_road, "cfgenvironment.xml", "").clicked() {
                    sel = "cfgenvironment.xml".into();
                }
                for f in &files {
                    let n = zones.iter().filter(|p| matches!(&p.at, PlaceRef::Xml { file, .. } if file == f)).count();
                    let only = app.mission.territory_filter_on && app.mission.zone_file == *f;
                    let right = match (n > 0, only) {
                        (true, true) => format!("{}  {n}", icons::EYE),
                        (true, false) => n.to_string(),
                        (false, true) => icons::EYE.to_string(),
                        (false, false) => String::new(),
                    };
                    if theme::list_row(ui, sel == *f, icons::PAW_PRINT, kind_color(PlaceKind::Territory), f, &right).clicked() {
                        sel = f.clone();
                    }
                }
            });
        });
        ui.add_space(4.0);
        theme::card(ui, theme::pal().border, |ui| {
            ui.horizontal(|ui| {
                let key = egui::Id::new("new_terr");
                let mut name: String = ui.data_mut(|d| d.get_temp(key).unwrap_or_default());
                ui.add(egui::TextEdit::singleline(&mut name).hint_text("wolf_territories").desired_width(160.0));
                let ok = !name.trim().is_empty();
                let clicked = ui.add_enabled_ui(ok, |ui| {
                    std_button(ui, icons::with(icons::FILE_PLUS, &t("New territory file")))
                        .on_hover_text(t("Makes env/<name>.xml and adds it to cfgenvironment.xml."))
                        .clicked()
                }).inner;
                if clicked {
                    let n = name.trim().trim_end_matches(".xml").to_string();
                    let edits = mission_mut(app).map(|m| mission::ce::add_territory_file(m, &n)).unwrap_or_default();
                    push(app, &t("New territory file"), edits);
                    sel = format!("env/{n}.xml");
                    name.clear();
                }
                ui.data_mut(|d| d.insert_temp(key, name));
            });
        });
        ui.add_space(6.0);
        section(ui, &icons::with(icons::MAP_TRIFOLD, &t("Zones from key points")), false, |ui| {
            crate::panels::about(ui, &t("A zone at each key point of the kinds ticked, in the file and territory of the zone tool."));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for k in dz_core::keypoints::TYPES {
                    let mut on = app.mission.keypoint_kinds.contains(k);
                    if ui.checkbox(&mut on, k).changed() { if on { app.mission.keypoint_kinds.insert(k.to_string()); } else { app.mission.keypoint_kinds.remove(k); } }
                }
            });
            ui.add_space(4.0);
            ai_usage_ui(ui, &mut app.mission.zone_name, "kp_ai_usage");
            row(ui, "dmin / dmax", |ui| { ui.add(egui::DragValue::new(&mut app.mission.zone_dynamic[0])); ui.add(egui::DragValue::new(&mut app.mission.zone_dynamic[1])); });
            ui.add_space(4.0);
            if accent_button(ui, icons::with(icons::PLUS, &t("Add zones"))).clicked() {
                let kinds: Vec<String> = app.mission.keypoint_kinds.iter().cloned().collect();
                let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
                let points = app.doc.as_ref().unwrap().world.keypoints.clone();
                let made = mission::gen::zones_from_keypoints(&points, &kinds, &app.mission.zone_name, app.mission.zone_dynamic[0], app.mission.zone_dynamic[1]);
                let target = if sel.starts_with("env/") { sel.clone() } else { "env/zombie_territories.xml".to_string() };
                let n = made.len();
                let mut edits = Vec::new();
                for z in made {
                    let territory = app.mission.zone_territory;
                    if let Some(m) = mission_mut(app) { edits.extend(places::add_zone(m, &target, territory, z)); }
                }
                push(app, &t("Zones from key points"), edits);
                app.info(tf("{0} zones added", &[&n.to_string()]));
            }
        });
        let ui = &mut cols[1];
        element_list(app, ui, &sel, &[], 200.0);
    });
    app.mission.file_sel = Some(sel);
}

// ---------------------------------------------------------------- effect areas and triggers

fn areas_tab(app: &mut App, ui: &mut egui::Ui) {
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        theme::card(ui, theme::pal().border, |ui| {
            ui.horizontal_wrapped(|ui| {
                if accent_button(ui, icons::with(icons::MAP_PIN, &t("Place areas on the map"))).clicked() {
                    app.mission.tool = MapTool::Area;
                    app.mode = Mode::Mission;
                }
                if std_button(ui, icons::with(icons::POLYGON, &t("Areas from the selected shapes"))).on_hover_text(t("A contaminated area around each selected shape of the Shapes mode.")).clicked() {
                    areas_from_shapes(app);
                }
            });
        });
        ui.add_space(4.0);
        json_file_ui(app, ui, "cfgeffectarea.json");
        let ui = &mut cols[1];
        theme::card(ui, theme::pal().border, |ui| {
            if accent_button(ui, icons::with(icons::MAP_PIN, &t("Place triggers on the map"))).clicked() {
                app.mission.tool = MapTool::Trigger;
                app.mode = Mode::Mission;
            }
        });
        ui.add_space(4.0);
        json_file_ui(app, ui, "cfgundergroundtriggers.json");
    });
}

fn areas_from_shapes(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let mut made = Vec::new();
    for (li, si) in app.shape.selection.iter() {
        let Some(s) = w.shape_layers.get(*li).and_then(|l| l.shapes.get(*si)) else { continue };
        if s.points.is_empty() { continue; }
        let n = s.points.len() as f32;
        let (cx, cz) = (s.points.iter().map(|p| p[0]).sum::<f32>() / n, s.points.iter().map(|p| p[1]).sum::<f32>() / n);
        let r = s.points.iter().map(|p| (p[0] - cx).hypot(p[1] - cz)).fold(10.0f32, f32::max);
        made.push((cx, cz, r));
    }
    if made.is_empty() {
        app.warn(t("Select shapes in the Shapes mode first."));
        return;
    }
    let name = app.mission.area_name.clone();
    let mut edits = Vec::new();
    for (i, (x, z, r)) in made.iter().enumerate() {
        if let Some(m) = mission_mut(app) { edits.push(places::add_json(m, "cfgeffectarea.json", "Areas", places::effect_area(&format!("{name}-{}", i + 1), *x, *z, *r))); }
    }
    push(app, &t("Areas from the selected shapes"), edits);
}

/// A JSON file of the mission as a tree to edit, with a search box for large files.
fn json_file_ui(app: &mut App, ui: &mut egui::Ui, file: &str) {
    let Some(doc) = mission(app).and_then(|m| m.json(file)) else {
        if missing_file_card(ui, file, &t("Make it")) {
            let v = match file {
                "cfggameplay.json" => mission::templates::gameplay_json(),
                "cfgeffectarea.json" => serde_json::json!({ "Areas": [], "SafePositions": [] }),
                _ => serde_json::json!({ "Triggers": [] }),
            };
            edit_file(app, file, file, |m| m.put(file, mission::FileData::Json(mission::JsonDoc::new(v))));
            flush(app);
        }
        return;
    };
    let help = t(file_help(file).unwrap_or(""));
    let filter_key = egui::Id::new(("json_filter", file));
    let mut filter: String = ui.data_mut(|d| d.get_temp(filter_key).unwrap_or_default());
    theme::card(ui, theme::pal().border, |ui| {
        if !help.is_empty() {
            crate::panels::about(ui, &help);
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut filter).hint_text(format!("{} {}", icons::MAGNIFYING_GLASS, t("Search..."))).desired_width(220.0));
            if !filter.is_empty() && ui.add(egui::Button::new(icons::X).frame(false).min_size(vec2(20.0, 20.0))).clicked() {
                filter.clear();
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(filter_key, filter.clone()));
    ui.add_space(4.0);
    let original = doc.value.clone();
    let mut v = original.clone();
    let needle = filter.trim().to_ascii_lowercase();
    dark_box(ui, |ui| {
        let json_h = (ui.available_height() - 4.0).max(80.0);
        egui::ScrollArea::vertical().id_salt(("json", file)).max_height(json_h).auto_shrink([false, false]).show(ui, |ui| {
            json_ui_filtered(ui, &mut v, file, &needle);
        });
    });
    if v != original {
        let key = mission(app).and_then(|m| m.key(file)).unwrap_or_else(|| file.to_string());
        edit_file(app, file, &key.clone(), |m| { if let Some(d) = m.json_mut(&key) { d.value = v; } });
    }
}

// ---------------------------------------------------------------- weather

fn weather_tab(app: &mut App, ui: &mut egui::Ui) {
    let Some(file) = mission(app).and_then(|m| m.key("cfgweather.xml")) else {
        if missing_file_card(ui, "cfgweather.xml", &t("Make it")) {
            edit_file(app, &t("Weather"), "cfgweather.xml", |m| m.put("cfgweather.xml", mission::FileData::Xml(mission::templates::weather_doc())));
            flush(app);
        }
        return;
    };
    let root = mission(app).unwrap().xml(&file).unwrap().root.clone();
    let mut copy = root.clone();
    theme::card(ui, theme::pal().border, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (a, help) in [("enable", "Off leaves the weather to the game."), ("reset", "On ignores the weather saved in the persistence.")] {
                let mut on = copy.attr(a).is_some_and(mission::ce::is_true);
                if ui.checkbox(&mut on, RichText::new(a).strong()).on_hover_text(t(help)).changed() { copy.set_attr(a, if on { "1" } else { "0" }); }
                ui.add_space(8.0);
            }
        });
        ui.add_space(2.0);
        crate::panels::about(ui, &t("Overcast, fog, rain and snowfall go from 0 to 1, wind in m/s, its direction in radians, times in seconds."));
    });
    ui.add_space(6.0);
    egui::ScrollArea::vertical().id_salt("weather").auto_shrink([false, false]).show(ui, |ui| {
        let parts: Vec<String> = copy.elements().filter(|e| e.name != "storm").map(|e| e.name.clone()).collect();
        dark_box(ui, |ui| {
            egui::Grid::new("weather_grid").num_columns(5).striped(true).spacing(vec2(10.0, 5.0)).show(ui, |ui| {
                for h in ["", "current: actual / time / duration", "limits: min / max", "timelimits: min / max", "changelimits: min / max"] {
                    ui.label(RichText::new(h).small().color(theme::pal().text_bright).strong());
                }
                ui.end_row();
                for p in &parts {
                    let el = copy.child_mut(p).unwrap();
                    ui.label(RichText::new(p).color(theme::pal().text_bright).strong());
                    let speed = if p.starts_with("wind") { 0.05 } else { 0.01 };
                    for (c, attrs, sp) in [("current", ["actual", "time", "duration"].as_slice(), speed), ("limits", &["min", "max"], speed), ("timelimits", &["min", "max"], 10.0), ("changelimits", &["min", "max"], speed)] {
                        ui.horizontal(|ui| {
                            if let Some(ce) = el.child_mut(c) {
                                for (n, a) in attrs.iter().enumerate() { num_attr(ui, ce, a, if c == "current" && n > 0 { 10.0 } else { sp }); }
                            } else { ui.label(RichText::new("-").color(theme::pal().text_dim)); }
                        });
                    }
                    ui.end_row();
                    if let Some(th) = el.child_mut("thresholds") {
                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("thresholds min / max / end").small().color(theme::pal().text_dim));
                            num_attr(ui, th, "min", 0.01);
                            num_attr(ui, th, "max", 0.01);
                            num_attr(ui, th, "end", 10.0);
                        });
                        ui.end_row();
                    }
                }
            });
        });
        if let Some(s) = copy.child_mut("storm") {
            ui.add_space(6.0);
            theme::card(ui, theme::pal().border, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(theme::pal().kind_image, icons::LIGHTNING);
                    ui.label(RichText::new("storm").font(icons::strong(13.0)).color(theme::pal().text_bright));
                    ui.add_space(8.0);
                    for (a, sp) in [("density", 0.01), ("threshold", 0.01), ("timeout", 1.0)] {
                        ui.label(RichText::new(a).small().color(theme::pal().text_dim));
                        num_attr(ui, s, a, sp);
                        ui.add_space(6.0);
                    }
                });
            });
        }
    });
    if copy != root { edit_el(app, &t("Weather"), &file, &[], |e| *e = copy); }
}

// ---------------------------------------------------------------- economy

fn economy_tab(app: &mut App, ui: &mut egui::Ui) {
    let m = mission(app).unwrap();
    let globals = m.key("db/globals.xml");
    let economy = m.key("db/economy.xml");
    let groot = globals.as_ref().and_then(|g| m.xml(g)).map(|d| d.root.clone());
    let eroot = economy.as_ref().and_then(|g| m.xml(g)).map(|d| d.root.clone());
    let mut sub = app.mission.file_sel.clone().filter(|s| ["globals", "economy", "limits", "user", "core"].contains(&s.as_str())).unwrap_or_else(|| "globals".into());
    theme::segmented(ui, &mut sub, &[
        ("globals".into(), "db/globals.xml".into(), String::new()),
        ("economy".into(), "db/economy.xml".into(), String::new()),
        ("limits".into(), "cfglimitsdefinition.xml".into(), String::new()),
        ("user".into(), "cfglimitsdefinitionuser.xml".into(), String::new()),
        ("core".into(), "cfgeconomycore.xml".into(), String::new()),
    ]);
    ui.add_space(6.0);
    app.mission.file_sel = Some(sub.clone());
    match sub.as_str() {
        "globals" => {
            let (Some(file), Some(root)) = (globals, groot) else {
                empty_card(ui, icons::FILE_CODE, &tf("The mission has no {0}", &["db/globals.xml"]));
                return;
            };
            let mut copy = root.clone();
            dark_box(ui, |ui| {
                let h = (ui.available_height() - 4.0).max(80.0);
                egui::ScrollArea::vertical().id_salt("globals").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("globals_grid").num_columns(3).striped(true).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
                        for v in copy.children_named_mut("var") {
                            let name = v.attr("name").unwrap_or("").to_string();
                            let help = mission::ce::GLOBALS_HELP.iter().find(|(n, _)| *n == name).map(|(_, h)| t(h)).unwrap_or_default();
                            ui.label(RichText::new(&name).color(theme::pal().text_bright)).on_hover_text(&help);
                            let float = v.attr("type") == Some("1");
                            num_attr(ui, v, "value", if float { 0.01 } else { 1.0 });
                            ui.label(RichText::new(help).small().color(theme::pal().text_dim));
                            ui.end_row();
                        }
                    });
                });
            });
            if copy != root { edit_el(app, &t("Globals"), &file, &[], |e| *e = copy); }
        }
        "economy" => {
            let (Some(file), Some(root)) = (economy, eroot) else {
                empty_card(ui, icons::FILE_CODE, &tf("The mission has no {0}", &["db/economy.xml"]));
                return;
            };
            let mut copy = root.clone();
            dark_box(ui, |ui| {
                egui::Grid::new("eco_grid").num_columns(5).striped(true).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                    for h in ["", "init", "load", "respawn", "save"] { ui.label(RichText::new(h).small().color(theme::pal().text_bright).strong()); }
                    ui.end_row();
                    for e in copy.elements_mut() {
                        let help = mission::ce::ECONOMY_SECTIONS.iter().find(|(n, _)| *n == e.name).map(|(_, h)| t(h)).unwrap_or_default();
                        ui.label(RichText::new(&e.name).color(theme::pal().text_bright)).on_hover_text(help);
                        for a in ["init", "load", "respawn", "save"] {
                            let mut on = e.attr(a).is_some_and(mission::ce::is_true);
                            if ui.checkbox(&mut on, "").changed() { e.set_attr(a, if on { "1" } else { "0" }); }
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(4.0);
            crate::panels::about(ui, &t("init: spawn at start; load: read from the persistence; respawn: spawn again over time; save: write to the persistence."));
            if copy != root { edit_el(app, &t("Economy"), &file, &[], |e| *e = copy); }
        }
        "limits" => limits_ui(app, ui),
        "user" => element_list(app, ui, "cfglimitsdefinitionuser.xml", &[], 200.0),
        _ => element_list(app, ui, "cfgeconomycore.xml", &[], 200.0),
    }
}

/// The lists of `cfglimitsdefinition.xml`, each with names to add and remove.
fn limits_ui(app: &mut App, ui: &mut egui::Ui) {
    let Some(file) = mission(app).and_then(|m| m.key("cfglimitsdefinition.xml")) else {
        empty_card(ui, icons::FILE_CODE, &tf("The mission has no {0}", &["cfglimitsdefinition.xml"]));
        return;
    };
    let root = mission(app).unwrap().xml(&file).unwrap().root.clone();
    let mut copy = root.clone();
    crate::panels::about(ui, &t(file_help("cfglimitsdefinition.xml").unwrap()));
    ui.add_space(4.0);
    let col_h = (ui.available_height() - 28.0).max(160.0);
    ui.columns(4, |cols| {
        for (i, (list, item)) in [("categories", "category"), ("tags", "tag"), ("usageflags", "usage"), ("valueflags", "value")].into_iter().enumerate() {
            let ui = &mut cols[i];
            let l = copy.ensure_child(list);
            let count = l.children.iter().filter(|n| matches!(n, Node::Element(_))).count();
            theme::card(ui, theme::pal().border, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(list).font(icons::strong(13.0)).color(theme::pal().text_bright));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(count.to_string()).monospace().small().color(theme::pal().text_dim));
                    });
                });
                ui.add_space(4.0);
                let mut remove = None;
                dark_box(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt(("lim_list", list)).max_height((col_h - 74.0).max(80.0)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let mut row_idx = 0usize;
                        for (n, e) in l.children.iter().enumerate() {
                            if let Node::Element(e) = e {
                                let bg = if row_idx % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                                row_idx += 1;
                                egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(5, 2)).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.add(egui::Button::new(icons::X).frame(false).min_size(vec2(18.0, 18.0))).clicked() { remove = Some(n); }
                                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                ui.add(egui::Label::new(e.attr("name").unwrap_or("")).truncate());
                                            });
                                        });
                                    });
                                });
                            }
                        }
                    });
                });
                if let Some(n) = remove { l.children.remove(n); }
                ui.add_space(4.0);
                let key = egui::Id::new(("lim_new", list));
                let mut name: String = ui.data_mut(|d| d.get_temp(key).unwrap_or_default());
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut name).desired_width((ui.available_width() - 32.0).max(60.0)));
                    if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(icons::PLUS).min_size(vec2(24.0, 22.0))).clicked() {
                        l.push(Element::new(item).with_attr("name", name.trim()));
                        name.clear();
                    }
                });
                ui.data_mut(|d| d.insert_temp(key, name));
            });
        }
    });
    ui.add_space(4.0);
    crate::panels::about(ui, &t("The order of the usage and value flags is the order of the bits of areaflags.map."));
    if copy != root { edit_el(app, &t("Limits"), &file, &[], |e| *e = copy); }
}

// ---------------------------------------------------------------- messages

fn messages_tab(app: &mut App, ui: &mut egui::Ui) {
    let files = mission(app).map(|m| m.ce_files("messages")).unwrap_or_default();
    if files.is_empty() {
        if missing_file_card(ui, "db/messages.xml", &t("Make it")) {
            edit_file(app, &t("Messages"), "db/messages.xml", |m| m.put("db/messages.xml", mission::FileData::Xml(mission::xml::XmlDoc::new(Element::new("messages")))));
            flush(app);
        }
        return;
    }
    let file = app.mission.msg_file.clone().filter(|f| files.contains(f)).unwrap_or_else(|| files[0].clone());
    app.mission.msg_file = Some(file.clone());
    let root = mission(app).unwrap().xml(&file).unwrap().root.clone();
    let mut copy = root.clone();

    theme::card(ui, theme::pal().border, |ui| {
        ui.horizontal_wrapped(|ui| {
            if files.len() > 1 {
                ui.label(RichText::new(t("File")).small().color(theme::pal().text_dim));
                let mut pick = file.clone();
                egui::ComboBox::from_id_salt("msg_file_pick").selected_text(&pick).show_ui(ui, |ui| {
                    for f in &files { ui.selectable_value(&mut pick, f.clone(), f); }
                });
                app.mission.msg_file = Some(pick);
            }
            ui.label(RichText::new("#name").small().color(theme::pal().text_dim));
            ui.add(egui::TextEdit::singleline(&mut app.mission.msg_preview_host).desired_width(130.0));
            ui.label(RichText::new("#port").small().color(theme::pal().text_dim));
            ui.add(egui::DragValue::new(&mut app.mission.msg_preview_port).range(1..=65535));
        });
        ui.add_space(2.0);
        crate::panels::about(ui, &t("Tokens: #name (hostname), #port (server port), #tmin (minutes until shutdown; fixed countdown steps 60..1m)."));
    });
    ui.add_space(4.0);

    let mut remove = None;
    let host_preview = app.mission.msg_preview_host.clone();
    let port_preview = app.mission.msg_preview_port;
    egui::ScrollArea::vertical().id_salt("messages").auto_shrink([false, false]).show(ui, |ui| {
        for (i, n) in copy.children.iter_mut().enumerate() {
            let Node::Element(msg) = n else { continue };
            if msg.name != "message" { continue; }
            let mut row_val = mission::ce::MessageRow::read(msg);
            let before = row_val.clone();
            let active = row_val.is_active();
            let warns = row_val.warnings();
            let bytes = row_val.text.len();
            let border = if !warns.is_empty() { theme::pal().warn.gamma_multiply(0.8) } else if active { theme::pal().border } else { theme::pal().text_dim.gamma_multiply(0.4) };
            theme::card(ui, border, |ui| {
                ui.horizontal(|ui| {
                    let status = if active { t("Active") } else { t("Inactive") };
                    ui.label(RichText::new(status).small().color(if active { theme::pal().ok } else { theme::pal().text_dim }));
                    for tok in ["#name", "#port", "#tmin"] {
                        if ui.small_button(tok).clicked() {
                            if !row_val.text.is_empty() && !row_val.text.ends_with(' ') {
                                row_val.text.push(' ');
                            }
                            row_val.text.push_str(tok);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(icons::TRASH).frame(false).min_size(vec2(22.0, 22.0))).on_hover_text(t("Delete")).clicked() { remove = Some(i); }
                        let bcol = if bytes > mission::ce::MAX_MESSAGE_BYTES { theme::pal().error } else { theme::pal().text_dim };
                        ui.label(RichText::new(format!("{bytes}/{} B", mission::ce::MAX_MESSAGE_BYTES)).small().monospace().color(bcol));
                    });
                });
                ui.add(egui::TextEdit::multiline(&mut row_val.text).desired_rows(2).desired_width(f32::INFINITY));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("delay").small().color(theme::pal().text_dim));
                    ui.add(egui::DragValue::new(&mut row_val.delay).range(0..=100000));
                    ui.label(RichText::new("repeat").small().color(theme::pal().text_dim));
                    ui.add(egui::DragValue::new(&mut row_val.repeat).range(0..=100000));
                    ui.label(RichText::new("deadline").small().color(theme::pal().text_dim));
                    ui.add(egui::DragValue::new(&mut row_val.deadline).range(0..=100000));
                    ui.label(RichText::new("time").small().color(theme::pal().text_dim));
                    ui.add(egui::TextEdit::singleline(&mut row_val.time).hint_text("HH:MM[:SS] [DD.MM.YYYY]").desired_width(145.0));
                    if !row_val.time.trim().is_empty() && mission::ce::parse_message_time(&row_val.time).is_none() {
                        ui.colored_label(theme::pal().error, icons::WARNING).on_hover_text(t("Expected HH:MM[:SS] or HH:MM[:SS] DD[.MM[.YYYY]]"));
                    }
                    ui.checkbox(&mut row_val.onconnect, "onconnect");
                    ui.checkbox(&mut row_val.shutdown, "shutdown");
                });
                if row_val.text.contains('#') {
                    let port_str = port_preview.to_string();
                    ui.label(RichText::new(tf("Preview: {0}", &[&row_val.preview_text(&host_preview, &port_str, "15")])).small().color(theme::pal().text_dim));
                }
                for w in &warns {
                    ui.colored_label(theme::pal().warn, icons::with(icons::WARNING, &t(w)));
                }
            });
            ui.add_space(4.0);
            if row_val != before {
                row_val.write(msg);
            }
        }
        if accent_button(ui, icons::with(icons::PLUS, &t("New message"))).clicked() {
            copy.push(Element::new("message").with_child(Element::new("repeat").with_text("15")).with_child(Element::new("text").with_text("Welcome to #name")));
        }
    });
    if let Some(i) = remove { copy.children.remove(i); }
    if copy != root { edit_el(app, &t("Messages"), &file, &[], |e| *e = copy); }
}

// ---------------------------------------------------------------- map groups

fn map_groups_tab(app: &mut App, ui: &mut egui::Ui) {
    let m = mission(app).unwrap();
    let protos = m.xml("mapgroupproto.xml").map(|d| d.root.children_named("group").count()).unwrap_or(0);
    let groups = m.xml("mapgrouppos.xml").map(|d| d.root.children_named("group").count()).unwrap_or(0);
    let exports = mission::gen::cluster_exports(m).len();
    let objects = app.doc.as_ref().unwrap().world.objects.len();
    theme::card(ui, theme::pal().border, |ui| {
        ui.label(tf("{0} prototypes, {1} buildings in mapgrouppos.xml, {2} cluster models; {3} objects on the map.", &[&protos.to_string(), &groups.to_string(), &exports.to_string(), &objects.to_string()]));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let make_btn = egui::Button::new(RichText::new(icons::with(icons::BUILDINGS, &t("Make map groups from the placed objects"))).color(theme::pal().on_accent))
                .fill(theme::pal().accent)
                .stroke(Stroke::NONE)
                .min_size(vec2(0.0, 24.0));
            if ui.add(make_btn).on_hover_text(t("Every placed building whose class has a prototype goes into mapgrouppos.xml, with the position and angles the game would write.")).clicked() {
                make_groups(app);
            }
            ui.checkbox(&mut app.mission.with_clusters, t("Clusters too (mapgroupcluster.xml)"));
            let mut show = app.mission.shown.contains(&PlaceKind::MapGroup);
            if ui.checkbox(&mut show, t("Show on the map")).changed() { if show { app.mission.shown.insert(PlaceKind::MapGroup); } else { app.mission.shown.remove(&PlaceKind::MapGroup); } }
        });
    });
    if let Some(r) = app.mission.last_report.clone() {
        ui.add_space(4.0);
        theme::card(ui, if r.without_proto.is_empty() { theme::pal().ok.gamma_multiply(0.7) } else { theme::pal().warn.gamma_multiply(0.7) }, |ui| {
            ui.label(tf("{0} buildings and {1} clusters written.", &[&r.groups.to_string(), &r.clusters.to_string()]));
            if !r.without_proto.is_empty() {
                theme::subsection(ui, &tf("{0} placed classes have no prototype", &[&r.without_proto.len().to_string()]), false, |ui| {
                    egui::ScrollArea::vertical().id_salt("noproto").max_height(140.0).show(ui, |ui| {
                        for (c, n) in &r.without_proto { ui.label(RichText::new(format!("{c}  ×{n}")).monospace().small()); }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(egui::Button::new(t("Copy prototypes from another mapgroupproto.xml...")).min_size(vec2(0.0, 24.0))).on_hover_text(t("For example from a vanilla mission, for buildings of the game.")).clicked() {
                            copy_protos(app, r.without_proto.iter().map(|(c, _)| c.to_ascii_lowercase()).collect());
                        }
                        if ui.add(egui::Button::new(t("Add empty prototypes")).min_size(vec2(0.0, 24.0))).on_hover_text(t("One container without loot points for each; ExportProxyProto in init.c makes the points in the game.")).clicked() {
                            let file = mission(app).and_then(|m| m.key("mapgroupproto.xml")).unwrap_or_else(|| "mapgroupproto.xml".into());
                            let classes: Vec<String> = r.without_proto.iter().map(|(c, _)| c.clone()).collect();
                            edit_file(app, &t("Add empty prototypes"), &file.clone(), |m| {
                                let d = m.ensure_xml(&file, "prototype");
                                for c in classes { d.root.push(mission::gen::empty_prototype(&c)); }
                            });
                            flush(app);
                        }
                    });
                });
            }
        });
    }
    ui.add_space(6.0);
    let mut sel = app.mission.file_sel.clone().filter(|s| ["mapgroupproto.xml", "mapclusterproto.xml", "mapgrouppos.xml"].contains(&s.as_str())).unwrap_or_else(|| "mapgroupproto.xml".into());
    theme::segmented(ui, &mut sel, &[
        ("mapgroupproto.xml".into(), "mapgroupproto.xml".into(), String::new()),
        ("mapclusterproto.xml".into(), "mapclusterproto.xml".into(), String::new()),
        ("mapgrouppos.xml".into(), "mapgrouppos.xml".into(), String::new()),
    ]);
    ui.add_space(2.0);
    crate::panels::about(ui, &t(file_help(&sel).unwrap_or("")));
    app.mission.file_sel = Some(sel.clone());
    element_list(app, ui, &sel, &[], 200.0);
}

fn make_groups(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    let (objects, _) = dz_core::export::wrp_objects(&doc.world, &app.db);
    let clusters = app.mission.with_clusters;
    let Some(m) = mission_mut(app) else { return };
    let (edits, report) = mission::gen::map_groups(m, &objects, clusters);
    push(app, &t("Make map groups"), edits);
    app.info(tf("{0} buildings and {1} clusters written.", &[&report.groups.to_string(), &report.clusters.to_string()]));
    app.mission.last_report = Some(report);
}

fn copy_protos(app: &mut App, classes: std::collections::HashSet<String>) {
    let Some(path) = rfd::FileDialog::new().add_filter("mapgroupproto", &["xml"]).set_title(t("Choose a mapgroupproto.xml")).pick_file() else { return };
    let doc = match std::fs::read(&path).map_err(anyhow::Error::from).and_then(|b| mission::xml::parse(&b)) {
        Ok(d) => d,
        Err(e) => { app.error(format!("{}: {e:#}", path.display())); return; }
    };
    let Some(m) = mission_mut(app) else { return };
    let (edit, n) = mission::gen::copy_prototypes(m, &doc, &classes);
    push(app, &t("Copy prototypes"), edit.into_iter().collect());
    app.info(tf("{0} prototypes copied", &[&n.to_string()]));
}

// ---------------------------------------------------------------- area flags

fn flags_tab(app: &mut App, ui: &mut egui::Ui) {
    let meta = app.doc.as_ref().unwrap().world.meta.clone();
    let m = mission(app).unwrap();
    let Some(a) = m.areaflags() else {
        if missing_file_card(ui, "areaflags.map", &t("Make one for the map")) {
            make_areaflags(app);
        }
        return;
    };
    let (w, h, ww, wh, ub, vb) = (a.width, a.height, a.world_width, a.world_height, a.usage_bits, a.value_bits);
    theme::card(ui, theme::pal().border, |ui| {
        ui.label(tf("{0} × {1} cells over {2} × {3} m; {4} bits of usage, {5} bits of value.", &[&w.to_string(), &h.to_string(), &ww.to_string(), &wh.to_string(), &ub.to_string(), &vb.to_string()]));
    });
    let size = meta.size_m().round() as u32;
    if ww != size || wh != size {
        ui.add_space(4.0);
        let mut do_resize = false;
        theme::card(ui, theme::pal().warn.gamma_multiply(0.75), |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(theme::pal().warn, icons::WARNING);
                ui.colored_label(theme::pal().warn, tf("The map is {0} m; the flags cover {1} m.", &[&size.to_string(), &ww.to_string()]));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(t("Fit the flags to the map")).min_size(vec2(0.0, 22.0))).clicked() {
                        do_resize = true;
                    }
                });
            });
        });
        if do_resize {
            let a2 = a.resized(w, size);
            edit_file(app, &t("Area flags"), "areaflags.map", |m| { if let Some(x) = m.areaflags_mut() { *x = a2; } });
            flush(app);
            return;
        }
    }
    ui.add_space(6.0);
    let r = rev(app);
    let layer = app.mission.flag_layer;
    let layer_idx = usize::from(layer == FlagLayer::Value);
    let mut excl_mask = app.mission.flag_exclusive_mask[layer_idx];
    ui.horizontal(|ui| {
        theme::segmented(ui, &mut app.mission.flag_layer, &[
            (FlagLayer::Usage, t("Usage"), String::new()),
            (FlagLayer::Value, t("Value"), String::new()),
        ]);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if std_button(ui, icons::with(icons::HASH, &t("Count cells"))).clicked() {
                let c = mission(app).and_then(|m| m.areaflags()).map(|a| a.counts(layer)).unwrap_or_default();
                app.mission.flag_counts = Some((r, layer, c));
            }
        });
    });
    ui.add_space(4.0);
    let names = flag_names(mission(app).unwrap(), layer);
    let counts = app.mission.flag_counts.as_ref().filter(|(rv, l, _)| *rv == r && *l == layer).map(|(_, _, c)| c.clone());
    let bits = if layer == FlagLayer::Usage { ub } else { vb };
    dark_box(ui, |ui| {
        let list_h = (ui.available_height() - 100.0).max(120.0);
        egui::ScrollArea::vertical().id_salt("flag_bits_list").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut row_idx = 0usize;
            for b in 0..bits.min(32) {
                if (b as usize) >= names.len() && counts.as_ref().is_none_or(|c| c.get(b as usize).copied().unwrap_or(0) == 0) { continue; }
                let active = app.mission.flag_bit == b;
                let bg = if active { theme::pal().accent_soft } else if row_idx % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                row_idx += 1;
                let name = names.get(b as usize).cloned().unwrap_or_else(|| tf("bit {0}", &[&b.to_string()]));
                let right = counts.as_ref().and_then(|c| c.get(b as usize)).map(|n| tf("{0} cells", &[&n.to_string()])).unwrap_or_default();
                egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
                    let resp = ui.horizontal(|ui| {
                        let (rc, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                        ui.painter().rect_filled(rc, 2.0, flag_color(b));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let bit_mask = 1u32 << b;
                            let mut ex = excl_mask & bit_mask != 0;
                            if ui.checkbox(&mut ex, "").on_hover_text(t("Include in non-overlapping group (painting clears other ticked flags; Carve overlapping removes overlaps on the map).")).changed() {
                                if ex { excl_mask |= bit_mask; } else { excl_mask &= !bit_mask; }
                            }
                            if !right.is_empty() {
                                ui.label(RichText::new(right).monospace().small().color(if active { theme::pal().selected_note } else { theme::pal().text_dim }));
                            }
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.add(egui::Label::new(RichText::new(name).color(if active { theme::pal().selected_text } else { theme::pal().text })).truncate().sense(egui::Sense::click()))
                            }).inner
                        }).inner
                    });
                    if resp.response.clicked() || resp.inner.clicked() { app.mission.flag_bit = b; }
                });
            }
        });
    });
    app.mission.flag_exclusive_mask[layer_idx] = excl_mask;
    if names.len() > bits as usize {
        ui.add_space(4.0);
        let mut widen = false;
        theme::card(ui, theme::pal().error.gamma_multiply(0.75), |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(theme::pal().error, icons::X_CIRCLE);
                ui.colored_label(theme::pal().error, tf("cfglimitsdefinition.xml has {0} flags; the layer holds {1}.", &[&names.len().to_string(), &bits.to_string()]));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if std_button(ui, t("Widen the layer")).clicked() { widen = true; }
                });
            });
        });
        if widen {
            let a2 = mission(app).unwrap().areaflags().unwrap().with_bits(layer, mission::areaflags::bits_for(names.len()));
            edit_file(app, &t("Area flags"), "areaflags.map", |m| { if let Some(x) = m.areaflags_mut() { *x = a2; } });
            flush(app);
        }
    }
    ui.add_space(6.0);
    theme::card(ui, theme::pal().border, |ui| {
        ui.horizontal_wrapped(|ui| {
            if accent_button(ui, icons::with(icons::PAINT_BRUSH, &t("Paint on the map"))).clicked() {
                app.mission.tool = MapTool::Flags;
                app.mission.show_flags = true;
                app.mode = Mode::Mission;
                app.view_mode = crate::app::ViewMode::Top;
            }
            if std_button(ui, icons::with(icons::POLYGON, &t("Fill the selected shapes"))).on_hover_text(t("Sets the flag in every cell inside the polygons selected in the Shapes mode.")).clicked() { fill_shapes(app, true); }
            if std_button(ui, t("Clear the flag in the selected shapes")).clicked() { fill_shapes(app, false); }
            if excl_mask.count_ones() >= 2 && std_button(ui, icons::with(icons::SCISSORS, &t("Carve overlapping")))
                .on_hover_text(t("Removes overlaps between the ticked flags across the whole map, keeping the active flag (or the highest ticked bit) in each cell."))
                .clicked()
            {
                carve_overlapping_flags(app, layer, app.mission.flag_bit, excl_mask);
            }
            if danger_button(ui, icons::with(icons::ERASER, &t("Clear the flag everywhere"))).clicked() {
                let (layer, bit) = (app.mission.flag_layer, app.mission.flag_bit);
                edit_file(app, &t("Area flags"), "areaflags.map", |m| { if let Some(a) = m.areaflags_mut() { let (w, h) = (a.width, a.height); a.paint(layer, bit, false, 0, 0, w, h, |_, _| true); } });
                flush(app);
            }
        });
    });
}

fn fill_shapes(app: &mut App, on: bool) {
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let polys: Vec<Vec<[f32; 2]>> = app.shape.selection.iter().filter_map(|(li, si)| w.shape_layers.get(*li).and_then(|l| l.shapes.get(*si))).filter(|s| s.points.len() >= 3).map(|s| s.points.clone()).collect();
    if polys.is_empty() {
        app.warn(t("Select polygons in the Shapes mode first."));
        return;
    }
    let (layer, bit) = (app.mission.flag_layer, app.mission.flag_bit);
    let mut n = 0;
    edit_file(app, &t("Area flags"), "areaflags.map", |m| {
        let Some(a) = m.areaflags_mut() else { return };
        let (cw, ch) = a.cell_size();
        for p in &polys {
            let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for q in p { x0 = x0.min(q[0]); z0 = z0.min(q[1]); x1 = x1.max(q[0]); z1 = z1.max(q[1]); }
            let cx0 = (x0 / cw).floor().max(0.0) as u32;
            let cy0 = (z0 / ch).floor().max(0.0) as u32;
            let cx1 = ((x1 / cw).ceil().max(0.0) as u32).min(a.width);
            let cy1 = ((z1 / ch).ceil().max(0.0) as u32).min(a.height);
            n += a.paint(layer, bit, on, cx0, cy0, cx1, cy1, |x, z| dz_core::shapes::point_in_polygon(p, x, z));
        }
    });
    flush(app);
    app.info(tf("{0} cells changed", &[&n.to_string()]));
}

// ---------------------------------------------------------------- init.c

fn init_tab(app: &mut App, ui: &mut egui::Ui) {
    use mission::initc;
    let Some(file) = mission(app).and_then(|m| m.key("init.c")) else {
        if missing_file_card(ui, "init.c", &t("Make it")) {
            edit_file(app, "init.c", "init.c", |m| m.put("init.c", mission::FileData::Text(mission::TextDoc::new(mission::templates::INIT_C))));
            flush(app);
        }
        return;
    };
    let size = app.doc.as_ref().unwrap().world.meta.size_m();
    let original = mission(app).unwrap().text(&file).map(|t| t.text.clone()).unwrap_or_default();
    let mut text = original.clone();
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        egui::ScrollArea::vertical().id_salt("initc_settings").auto_shrink([false, false]).show(ui, |ui| {
            section(ui, &icons::with(icons::SLIDERS_HORIZONTAL, &t("Settings found in the script")), true, |ui| {
                match initc::reset_date(&text) {
                    Some((mut mo, mut d)) => {
                        row(ui, &t("Date reset to"), |ui| {
                            let a = ui.add(egui::DragValue::new(&mut d).range(1..=31).prefix(t("day ")));
                            let b = ui.add(egui::DragValue::new(&mut mo).range(1..=12).prefix(t("month ")));
                            if a.changed() || b.changed() { text = initc::set_reset_date(&text, mo, d); }
                        });
                        crate::panels::about(ui, &t("The server keeps its date within a month from this day."));
                    }
                    None => { crate::panels::about(ui, &t("No date reset in the script.")); }
                }
                if initc::has_main(&text) {
                    ui.add_space(4.0);
                    let time = initc::start_time(&text);
                    let mut on = time.is_some();
                    let (mut h, mut min) = time.unwrap_or((9, 0));
                    let mut changed = theme::check_row(ui, &mut on, t("Set the time of day at server start")).changed();
                    if on {
                        row(ui, &t("Start time"), |ui| {
                            changed |= ui.add(egui::DragValue::new(&mut h).range(0..=23).prefix(t("hour "))).changed();
                            changed |= ui.add(egui::DragValue::new(&mut min).range(0..=59).prefix(t("minute "))).changed();
                        });
                        crate::panels::about(ui, &t("Every server start begins at this time."));
                    } else {
                        crate::panels::about(ui, &t("The time comes from serverTime in serverDZ.cfg."));
                    }
                    if changed { text = initc::set_start_time(&text, on.then_some((h, min))); }
                }
                if let Some((mut lo, mut hi)) = initc::start_health(&text) {
                    ui.add_space(4.0);
                    row(ui, &t("Health of the starting items"), |ui| {
                        let a = ui.add(egui::DragValue::new(&mut lo).range(0.0..=1.0).speed(0.01));
                        let b = ui.add(egui::DragValue::new(&mut hi).range(0.0..=1.0).speed(0.01));
                        if a.changed() || b.changed() { text = initc::set_start_health(&text, lo, hi.max(lo)); }
                    });
                }
                let items = initc::start_items(&text);
                if !items.is_empty() {
                    ui.add_space(6.0);
                    theme::card(ui, theme::pal().border, |ui| {
                        ui.label(RichText::new(t("Items new characters get:")).small().color(theme::pal().text_bright).strong());
                        ui.add_space(2.0);
                        ui.add(egui::Label::new(RichText::new(items.join(", ")).small().color(theme::pal().text_dim)).wrap());
                    });
                }
            });
            section(ui, &icons::with(icons::EXPORT, &t("Economy files written by the game")), true, |ui| {
                crate::panels::about(ui, &t("For a new map: the server writes these files into its storage folder on the next start. Remove the calls once they are written."));
                ui.add_space(4.0);
                for e in initc::CeExport::ALL {
                    let mut on = initc::has_export(&text, e);
                    let name = match e { initc::CeExport::ProxyProto => "ExportProxyProto (mapgroupproto.xml)", initc::CeExport::ProxyData => "ExportProxyData (mapgrouppos.xml)", initc::CeExport::ClusterData => "ExportClusterData (mapgroupcluster.xml)", initc::CeExport::SpawnData => "ExportSpawnData (player spawns)" };
                    if theme::check_row(ui, &mut on, name).changed() { text = initc::set_export(&text, e, on, [size * 0.5, size * 0.5], size); }
                }
            });
        });
        let ui = &mut cols[1];
        dark_box(ui, |ui| {
            let h = (ui.available_height() - 4.0).max(120.0);
            egui::ScrollArea::vertical().id_salt("initc").max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_width(f32::INFINITY).desired_rows(30));
            });
        });
    });
    if text != original {
        edit_file(app, "init.c", &file.clone(), |m| { if let Some(d) = m.text_mut(&file) { d.text = text; } });
    }
}

// ---------------------------------------------------------------- files

fn files_tab(app: &mut App, ui: &mut egui::Ui) {
    let (files, folders) = {
        let m = mission(app).unwrap();
        let files: Vec<(String, &'static str, bool, u64)> = m.files.iter().map(|(k, f)| {
            let kind = match f.data {
                mission::FileData::Xml(_) => "XML",
                mission::FileData::Json(_) => "JSON",
                mission::FileData::Text(_) => "TXT",
                mission::FileData::AreaFlags(_) => "MAP",
                mission::FileData::Bytes(_) => "BIN",
                mission::FileData::Disk if k.eq_ignore_ascii_case("areaflags.map") => "MAP",
                mission::FileData::Disk => "—",
            };
            (k.clone(), kind, f.dirty, f.origin.as_ref().and_then(|o| o.metadata().ok()).map(|m| m.len()).unwrap_or(0))
        }).collect();
        (files, mission::ce::ce_folders(m))
    };
    let mut sel = app.mission.file_sel.clone().filter(|s| files.iter().any(|(f, _, _, _)| f == s));
    let mut add_file = false;
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::new(icons::with(icons::FILE_PLUS, &t("Add a file..."))).min_size(vec2(0.0, 24.0))).on_hover_text(t("Copies a file into the mission, e.g. a types file of a mod.")).clicked() {
                add_file = true;
            }
        });
        ui.add_space(4.0);
        section(ui, &icons::with(icons::PLUS, &t("Create CE file")), false, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t("Kind")).small().color(theme::pal().text_dim));
                let kind_i = app.mission.ce_create_kind.min(mission::ce::CE_KINDS.len() - 1);
                egui::ComboBox::from_id_salt("ce_create_kind")
                    .width(120.0)
                    .selected_text(mission::ce::CE_KINDS[kind_i].0)
                    .show_ui(ui, |ui| {
                        for (ki, (ce_type, _)) in mission::ce::CE_KINDS.iter().enumerate() {
                            ui.selectable_value(&mut app.mission.ce_create_kind, ki, *ce_type);
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t("Folder")).small().color(theme::pal().text_dim));
                ui.add(egui::TextEdit::singleline(&mut app.mission.ce_create_folder).desired_width(110.0));
                if !folders.is_empty() {
                    egui::ComboBox::from_id_salt("ce_create_folder_pick")
                        .width(90.0)
                        .selected_text(t("Pick..."))
                        .show_ui(ui, |ui| {
                            for fd in &folders {
                                ui.selectable_value(&mut app.mission.ce_create_folder, fd.clone(), fd);
                            }
                        });
                }
            });
            ui.horizontal_wrapped(|ui| {
                let kind_i = app.mission.ce_create_kind.min(mission::ce::CE_KINDS.len() - 1);
                let (ce_type, root_tag) = mission::ce::CE_KINDS[kind_i];
                ui.add(egui::TextEdit::singleline(&mut app.mission.ce_create_name).hint_text(format!("{ce_type}_custom.xml")).desired_width(140.0));
                let ok = app.mission.ce_create_name.trim().ends_with(".xml") && !app.mission.ce_create_folder.trim().is_empty();
                if ui.add_enabled_ui(ok, |ui| accent_button(ui, icons::with(icons::FILE_PLUS, &t("Create")))).inner.clicked() {
                    let folder = app.mission.ce_create_folder.trim().to_string();
                    let name = app.mission.ce_create_name.trim().to_string();
                    let edits = mission_mut(app).map(|m| mission::ce::add_ce_file(m, &folder, &name, ce_type, root_tag)).unwrap_or_default();
                    let rel = format!("{}/{}", folder.trim_matches('/'), name);
                    push(app, &t("Create CE file"), edits);
                    sel = Some(rel);
                    app.mission.ce_create_name.clear();
                }
            });
        });
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(theme::pal().card)
            .stroke(Stroke::new(1.0_f32, theme::pal().border))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                let list_h = (ui.available_height() - 4.0).max(80.0);
                egui::ScrollArea::vertical().id_salt("files_list").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (idx, (k, kind, dirty, size)) in files.iter().enumerate() {
                        let active = sel.as_ref() == Some(k);
                        let bg = if active { theme::pal().accent_soft } else if idx % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                        egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(5, 2)).show(ui, |ui| {
                            let r = ui.horizontal(|ui| {
                                let label = if *dirty { format!("{k} *") } else { k.clone() };
                                let col = if active { theme::pal().selected_text } else if *dirty { theme::pal().warn } else { theme::pal().text };
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let right = if *size > 0 { format!("{kind} · {:.0} kB", *size as f64 / 1024.0) } else { (*kind).to_string() };
                                    ui.label(RichText::new(right).monospace().size(10.5).color(theme::pal().text_dim));
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.add(egui::Label::new(RichText::new(label).monospace().size(12.0).color(col)).truncate().sense(egui::Sense::click()))
                                    }).inner
                                }).inner
                            });
                            let resp = r.inner.on_hover_text(t(file_help(k).unwrap_or("")));
                            if resp.clicked() || r.response.clicked() { sel = Some(k.clone()); }
                        });
                    }
                });
            });

        let ui = &mut cols[1];
        let Some(k) = sel.clone() else {
            theme::card(ui, theme::pal().border, |ui| {
                ui.label(RichText::new(t("Pick a file.")).color(theme::pal().text_dim));
            });
            return;
        };
        let mut removed = false;
        let mut unregistered = false;
        theme::card(ui, theme::pal().border, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(icons::with(icons::TRASH, &t("Remove the file from the mission"))).color(theme::pal().danger)).min_size(vec2(0.0, 22.0))).clicked() {
                        removed = true;
                    }
                    if ui.add(egui::Button::new(icons::with(icons::X, &t("Unregister CE"))).min_size(vec2(0.0, 22.0))).on_hover_text(t("Removes the <file> entry from cfgeconomycore.xml while keeping the XML file.")).clicked() {
                        unregistered = true;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&k).font(icons::strong(13.0)).color(theme::pal().text_bright)).truncate());
                    });
                });
            });
            let help = t(file_help(&k).unwrap_or(""));
            if !help.is_empty() {
                crate::panels::about(ui, &help);
            }
        });
        if unregistered {
            let edits = mission_mut(app).map(|m| mission::ce::remove_ce_file(m, &k, false)).unwrap_or_default();
            push(app, &t("Unregister CE file"), edits);
        }
        if removed {
            let edits = mission_mut(app).map(|m| {
                let mut e = mission::ce::remove_ce_file(m, &k, true);
                if m.files.contains_key(&k) {
                    e.push(mission::file_edit(m, &k.clone(), |m| { m.remove(&k); }));
                }
                e
            }).unwrap_or_default();
            push(app, &t("Remove file"), edits);
            sel = None;
            return;
        }
        ui.add_space(4.0);
        let kind = mission(app).and_then(|m| m.files.get(&k)).map(|f| match f.data {
            mission::FileData::Xml(_) => 0,
            mission::FileData::Json(_) => 1,
            mission::FileData::Text(_) => 2,
            mission::FileData::AreaFlags(_) => 3,
            mission::FileData::Disk if k.eq_ignore_ascii_case("areaflags.map") => 3,
            mission::FileData::Bytes(_) | mission::FileData::Disk => 4,
        }).unwrap_or(4);
        match kind {
            0 => element_list(app, ui, &k, &[], 180.0),
            1 => json_file_ui(app, ui, &k),
            2 => {
                let original = mission(app).unwrap().text(&k).unwrap().text.clone();
                let mut text = original.clone();
                dark_box(ui, |ui| {
                    let text_h = (ui.available_height() - 4.0).max(80.0);
                    egui::ScrollArea::vertical().id_salt("file_text").max_height(text_h).auto_shrink([false, false]).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_width(f32::INFINITY));
                    });
                });
                if text != original { edit_file(app, &k, &k.clone(), |m| { if let Some(d) = m.text_mut(&k) { d.text = text; } }); }
            }
            3 => { if ui.add(egui::Button::new(icons::with(icons::GRID_FOUR, &t("Open the area flags"))).min_size(vec2(0.0, 24.0))).clicked() { app.mission.tab = Tab::Flags; } }
            _ => { crate::panels::about(ui, &t("This file is copied as it is.")); }
        }
    });
    if add_file {
        if let Some(p) = rfd::FileDialog::new().set_title(t("Add a file...")).pick_file() {
            match std::fs::read(&p) {
                Ok(b) => {
                    let name = p.file_name().unwrap().to_string_lossy().to_string();
                    let data = mission::read_file(&name, &b);
                    let data = if matches!(data, mission::FileData::Disk) { None } else { Some(data) };
                    if let Some(data) = data {
                        let e = mission_mut(app).map(|m| mission::file_edit(m, &name.clone(), |m| m.put(&name, data)));
                        push(app, &t("Add file"), e.into_iter().collect());
                        sel = Some(name);
                    } else {
                        app.warn(t("Only XML, JSON and .c files can be added."));
                    }
                }
                Err(e) => app.error(format!("{}: {e}", p.display())),
            }
        }
    }
    app.mission.file_sel = sel;
}

// ---------------------------------------------------------------- check

fn check_tab(app: &mut App, ui: &mut egui::Ui) {
    let classes = class_index(app);
    let r = rev(app) ^ classes.as_ref().map_or(0, |c| (c.len() as u64).wrapping_mul(0x9e3779b9));
    let size = app.doc.as_ref().unwrap().world.meta.size_m();
    if app.mission.issues.as_ref().is_none_or(|(rv, _)| *rv != r) {
        let list = mission(app).map(|m| mission::validate::check_with_classes(m, Some(size), classes.as_deref())).unwrap_or_default();
        app.mission.issues = Some((r, list));
    }
    let issues = app.mission.issues.as_ref().unwrap().1.clone();
    use mission::validate::Level;
    let count = |l: Level| issues.iter().filter(|i| i.level == l).count();
    theme::card(ui, theme::pal().border, |ui| {
        ui.horizontal(|ui| {
            let lv = &mut app.mission.issue_levels;
            ui.checkbox(&mut lv[0], RichText::new(tf("{0} errors", &[&count(Level::Error).to_string()])).color(theme::pal().error));
            ui.add_space(6.0);
            ui.checkbox(&mut lv[1], RichText::new(tf("{0} warnings", &[&count(Level::Warning).to_string()])).color(theme::pal().warn));
            ui.add_space(6.0);
            ui.checkbox(&mut lv[2], RichText::new(tf("{0} notes", &[&count(Level::Info).to_string()])).color(theme::pal().text_dim));
            ui.allocate_space(vec2(ui.available_width().max(0.0), 0.0));
        });
    });
    ui.add_space(6.0);
    if issues.is_empty() {
        theme::card(ui, theme::pal().ok.gamma_multiply(0.75), |ui| {
            let mut job = egui::text::LayoutJob::default();
            job.append(icons::CHECK_CIRCLE, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(14.0), color: theme::pal().ok, ..Default::default() });
            job.append(&t("The files of the mission agree with each other."), 6.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: theme::pal().ok, ..Default::default() });
            ui.label(job);
        });
        return;
    }
    // Issues of one kind and file go under one heading.
    let mut groups: Vec<((Level, String, &'static str), Vec<String>)> = Vec::new();
    for i in issues.iter().filter(|i| app.mission.issue_levels[i.level as usize]) {
        let key = (i.level, i.file.clone(), i.text);
        let mut msg = t(i.text);
        for (n, a) in i.args.iter().enumerate() { msg = msg.replace(&format!("{{{n}}}"), a); }
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(msg),
            None => groups.push((key, vec![msg])),
        }
    }
    egui::Frame::new()
        .fill(theme::pal().card)
        .stroke(Stroke::new(1.0_f32, theme::pal().border))
        .corner_radius(4)
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            let list_h = (ui.available_height() - 4.0).max(80.0);
            egui::ScrollArea::vertical().id_salt("issues").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (idx, ((level, file, _), msgs)) in groups.into_iter().enumerate() {
                    let (icon, color) = match level {
                        Level::Error => (icons::X_CIRCLE, theme::pal().error),
                        Level::Warning => (icons::WARNING, theme::pal().warn),
                        Level::Info => (icons::INFO, theme::pal().text_dim),
                    };
                    let bg = if idx % 2 == 1 { theme::pal().row_alt } else { Color32::TRANSPARENT };
                    egui::Frame::new().fill(bg).corner_radius(2).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
                        if msgs.len() == 1 {
                            ui.horizontal(|ui| {
                                ui.colored_label(color, icon);
                                if ui.link(RichText::new(&file).monospace().color(theme::pal().toggle_on_text)).clicked() { app.mission.file_sel = Some(file.clone()); app.mission.tab = Tab::Files; }
                                ui.label(RichText::new(&msgs[0]).color(color));
                            });
                        } else {
                            egui::CollapsingHeader::new(RichText::new(format!("{icon}  {file}: {} (×{})", msgs[0], msgs.len())).color(color)).id_salt((&file, &msgs[0])).show(ui, |ui| {
                                for m in msgs.iter().take(500) { ui.label(RichText::new(m).small()); }
                            });
                        }
                    });
                }
            });
        });
}

// ---------------------------------------------------------------- scripted checks

/// `mission <command>` of the test scripts.
pub fn script(app: &mut App, arg: &str) {
    let mut it = arg.splitn(2, ' ');
    let (cmd, rest) = (it.next().unwrap_or(""), it.next().unwrap_or("").trim());
    match cmd {
        "new" => new_mission(app),
        // `zones tiers` also paints the tiers.
        "zones" => {
            if rest == "tiers" {
                app.mission.auto.tiers.on = true;
            }
            make_zones(app)
        }
        // A mission with the economy of a world of the game, such as chernarusplus.
        "newgame" => new_mission_from_game(app, rest),
        "import" => import_from(app, rest.into(), false),
        "adapt" => import_from(app, rest.into(), true),
        "export" => export_to(app, std::path::Path::new(rest), false),
        "window" => app.mission.open = rest != "0",
        "zonescard" => OPEN_ZONES.store(true, std::sync::atomic::Ordering::Relaxed),
        "tab" => { if let Some(t) = Tab::from_name(rest) { app.mission.tab = t; app.mission.open = true; } }
        "tool" => {
            app.mission.tool = match rest { "event" => MapTool::EventSpawn, "player" => MapTool::PlayerSpawn, "zone" => MapTool::Zone, "area" => MapTool::Area, "safe" => MapTool::SafePosition, "trigger" => MapTool::Trigger, "flags" => MapTool::Flags, _ => MapTool::Select };
            app.mode = Mode::Mission;
        }
        "event" => app.mission.event = rest.to_string(),
        "flags" => app.mission.show_flags = rest != "0",
        "show" => { if rest == "groups" { app.mission.shown.insert(PlaceKind::MapGroup); } }
        "hide" => app.mission.shown.clear(),
        "own" => app.mission.own_window = rest != "0",
        // As the context menu of the asset browser does.
        "groupprefab" => {
            let id = app.library.prefabs.iter().find(|p| p.name.eq_ignore_ascii_case(rest)).map(|p| p.id).or_else(|| app.library.prefabs.first().map(|p| p.id));
            if let Some(id) = id { group_from_prefab(app, id); } else { eprintln!("no prefabs ({} in the library)", app.library.prefabs.len()); }
        }
        "groupmodels" => {
            let models: Vec<String> = rest.split_whitespace().map(str::to_string).collect();
            group_from_models(app, &models);
        }
        "addmodels" => {
            let mut it = rest.split_whitespace();
            let group = it.next().unwrap_or("").to_string();
            let models: Vec<String> = it.map(str::to_string).collect();
            add_models_to_group(app, &group, &models);
        }
        "groupdump" => {
            if let Some(m) = mission(app) {
                for (_, (name, _, children)) in places::event_groups(m) {
                    eprintln!("GROUP {name}: {}", children.iter().map(|c| format!("{}@{},{}", c.kind, c.x, c.z)).collect::<Vec<_>>().join(" "));
                }
            }
            if let Some(m) = mission(app) {
                eprintln!("EVENT SPAWNS {} events placing {}", places::collect(m, &[PlaceKind::EventSpawn]).len(), mission::ce::event_child_types(m).len());
            }
            eprintln!("CLASSES {:?}", class_index(app).map(|c| c.len()));
            eprintln!("GHOSTS {} models={} unknown={:?}", app.mission.ghosts.list.len(), app.mission.ghosts.models.len(), app.mission.ghosts.unknown);
            for gh in app.mission.ghosts.list.iter().step_by((app.mission.ghosts.list.len() / 12).max(1)) {
                eprintln!("GHOST {} at {:.0},{:.0} yaw {:.0}", app.mission.ghosts.models[gh.model as usize], gh.x, gh.z, gh.yaw);
            }
        }
        "selgroup" => {
            app.mission.shown.insert(PlaceKind::EventSpawn);
            let found = places_now(app).iter().find(|p| p.sub.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(rest))).map(|p| (p.at.clone(), p.x, p.z));
            if let Some((at, x, z)) = found {
                app.mission.selected = Some(at);
                app.mission.group_sel = Some(rest.to_string());
                app.top_center = [x, z];
                app.top_mpp = 0.12;
            }
        }
        "eventsel" => {
            let ev = mission(app).and_then(|m| m.ce_files("events").into_iter().find_map(|f| {
                let d = m.xml(&f)?;
                d.root.children.iter().position(|n| matches!(n, Node::Element(e) if e.name == "event" && e.attr("name") == Some(rest))).map(|i| (f.clone(), i))
            }));
            app.mission.event_sel = ev;
            app.mission.event_filter = rest.to_string();
            app.mission.tab = Tab::Events;
            app.mission.open = true;
        }
        "groupfromsel" => {
            let mut it = rest.split_whitespace();
            let (name, event) = (it.next().unwrap_or("Group").to_string(), it.next().unwrap_or("StaticMilitaryConvoy").to_string());
            let props = selected_props(app, true);
            if let Some(m) = mission_mut(app) {
                if let Some((g, [x, y, z])) = places::group_from_objects(&name, &props, (2, 3)) {
                    let mut edits = vec![places::put_group(m, g)];
                    edits.extend(places::add_group_spawn(m, &event, &name, x, z, y));
                    push(app, "group", edits);
                    app.mission.group_sel = Some(name);
                }
            }
        }
        "bit" => app.mission.flag_bit = rest.parse().unwrap_or(0),
        "add" => {
            let n: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            if n.len() >= 2 { let tool = app.mission.tool; add_place(app, tool, n[0], n[1]); }
        }
        "paint" => {
            let n: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            if n.len() >= 2 { paint_flags(app, n[0], n[1], false); finish_flag_stroke(app); }
        }
        "groups" => make_groups(app),
        "filter" => app.mission.type_filter = rest.to_string(),
        "focus" => {
            let rows = type_rows(app);
            if let Some((f, i, _)) = rows.iter().find(|(_, _, r)| r.name.eq_ignore_ascii_case(rest)) {
                app.mission.type_focus = Some((f.clone(), *i));
                app.mission.type_sel = [(f.clone(), *i)].into_iter().collect();
            }
        }
        "dump" => {
            if let Some(m) = mission(app) {
                let p = places::collect(m, &PlaceKind::ALL);
                eprintln!("MISSION {} files={} dirty={} types={} places={}", m.name, m.files.len(), m.files.values().filter(|f| f.dirty).count(), mission::ce::all_types(m).len(), p.len());
                for k in PlaceKind::ALL { eprintln!("MISSION {:?}={}", k, p.iter().filter(|x| x.kind == k).count()); }
                let size = app.doc.as_ref().unwrap().world.meta.size_m();
                let issues = mission::validate::check(m, Some(size));
                eprintln!("MISSION issues={} errors={}", issues.len(), issues.iter().filter(|i| i.level == mission::validate::Level::Error).count());
            } else {
                eprintln!("MISSION none");
            }
        }
        _ => eprintln!("unknown mission command {cmd}"),
    }
}

// ---------------------------------------------------------------- event groups

/// The objects selected in the Select mode as objects of an event group.
fn selected_props(app: &mut App, de: bool) -> Vec<places::GroupObject> {
    let classes = class_index(app);
    let Some(doc) = &app.doc else { return Vec::new() };
    let w = &doc.world;
    let sea = w.meta.sea_level;
    app.selection.iter().filter_map(|id| w.objects.get(*id)).map(|o| {
        let model = &w.objects.models[o.model as usize].path;
        places::GroupObject {
            kind: classes.as_ref().and_then(|c| c.classes_for_model(model, de).into_iter().next()).unwrap_or_else(|| mission::gen::prop_class(model, de)),
            x: o.x,
            z: o.z,
            y: dz_core::objects::ObjectStore::origin_y(o, &w.height) - sea,
            ground: w.height.sample(o.x, o.z) - sea,
            heading: mission::gen::heading(o),
        }
    }).collect()
}

/// The groups the spawns of an event place, one to edit, and groups made from props.
fn event_groups_ui(app: &mut App, ui: &mut egui::Ui, event: &str) {
    crate::panels::about(ui, &t("Each spawn of a static event places the objects of its group, offset from the spawn along the axes of the map; y is the height over the spawn, without it the object stands on the ground."));
    let Some(m) = mission(app) else { return };
    let spawns: Vec<Place> = places::collect(m, &[PlaceKind::EventSpawn]).into_iter().filter(|p| p.group == event).collect();
    let all = mission::ce::event_group_names(m);
    let mut used: Vec<(String, usize)> = Vec::new();
    for p in &spawns {
        if let Some(g) = &p.sub {
            match used.iter_mut().find(|(n, _)| n == g) {
                Some((_, c)) => *c += 1,
                None => used.push((g.clone(), 1)),
            }
        }
    }
    let without = spawns.iter().filter(|p| p.sub.is_none()).count();
    if !used.is_empty() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (g, n) in &used {
                if theme::tool_button(ui, app.mission.group_sel.as_deref() == Some(g.as_str()), &format!("{g} ({n})")).clicked() { app.mission.group_sel = Some(g.clone()); }
            }
        });
    }
    if without > 0 && !used.is_empty() {
        crate::panels::about(ui, &tf("{0} spawns without a group", &[&without.to_string()]));
    }
    ui.add_space(4.0);
    row(ui, &t("Group"), |ui| {
        let w = ui.available_width();
        egui::ComboBox::from_id_salt("ev_group_pick").width(w).selected_text(app.mission.group_sel.clone().unwrap_or_else(|| t("(none)"))).height(400.0).show_ui(ui, |ui| {
            for g in &all { ui.selectable_value(&mut app.mission.group_sel, Some(g.clone()), g); }
        });
    });
    if let Some(g) = app.mission.group_sel.clone() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if accent_button(ui, icons::with(icons::MAP_PIN, &t("Place spawns of this group"))).clicked() {
                app.mission.event = event.to_string();
                app.mission.event_group = g.clone();
                app.mission.tool = MapTool::EventSpawn;
                app.mission.shown.insert(PlaceKind::EventSpawn);
                app.mode = Mode::Mission;
            }
            ui.add(egui::TextEdit::singleline(&mut app.mission.group_rename).hint_text(t("New group name")).desired_width(140.0));
            let new_g = app.mission.group_rename.trim().to_string();
            if ui.add_enabled(!new_g.is_empty() && new_g != g && !new_g.contains(' '), egui::Button::new(t("Rename group")).min_size(vec2(0.0, 24.0))).clicked() {
                let edits = mission_mut(app).map(|m| mission::ce::rename_event_group(m, &g, &new_g)).unwrap_or_default();
                push(app, &t("Rename event group"), edits);
                app.mission.group_sel = Some(new_g);
                app.mission.group_rename.clear();
                return;
            }
            let can_empty = !new_g.is_empty() && !new_g.contains(' ') && !all.iter().any(|x| x.eq_ignore_ascii_case(&new_g));
            if ui.add_enabled(can_empty, egui::Button::new(icons::with(icons::PLUS, &t("Empty group"))).min_size(vec2(0.0, 24.0))).clicked() {
                let edits: Vec<_> = mission_mut(app).map(|m| vec![places::put_group(m, Element::new("group").with_attr("name", &new_g))]).unwrap_or_default();
                push(app, &t("New event group"), edits);
                app.mission.group_sel = Some(new_g);
                app.mission.group_rename.clear();
                return;
            }
        });
        ui.add_space(4.0);
        group_editor(app, ui, &g);
    }
    // Groups from the props placed on the map.
    ui.add_space(6.0);
    let de = app.mission.group_de;
    let props = selected_props(app, de);
    let name = app.mission.group_name.trim().to_string();
    let exists = all.iter().any(|g| g.eq_ignore_ascii_case(&name));
    let ok = !props.is_empty() && !name.is_empty() && !name.contains(' ');
    let target = app.mission.group_sel.clone();
    let origin = target.as_ref().and_then(|g| spawns.iter().find(|p| p.sub.as_deref() == Some(g.as_str()))).map(|p| [p.x, p.y.unwrap_or(0.0), p.z]);
    let mut make = false;
    let mut add_to = false;
    theme::subsection(ui, &tf("From the selected objects ({0})", &[&props.len().to_string()]), true, |ui| {
        crate::panels::about(ui, &t("Place the props on the map, select them in the Select mode and make a group of them. The first selected object stands where the spawn will be."));
        ui.add_space(4.0);
        row(ui, &t("Name"), |ui| { ui.add(egui::TextEdit::singleline(&mut app.mission.group_name).hint_text("Abandoned_MyTown").desired_width(f32::INFINITY)); });
        theme::check_row(ui, &mut app.mission.group_de, t("Class names with _DE"))
            .on_hover_text(t("The variants of the objects made for dynamic events end in _DE (StaticObj_Wreck_BMP2_DE). Check the names below: they are guessed from the models."));
        row(ui, "loot", |ui| {
            ui.add(egui::DragValue::new(&mut app.mission.group_loot.0).range(0..=20));
            ui.add(egui::DragValue::new(&mut app.mission.group_loot.1).range(0..=20));
        });
        theme::check_row(ui, &mut app.mission.group_with_spawn, tf("And a spawn of {0} at the first object", &[event]));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            make = ui.add_enabled_ui(ok, |ui| {
                accent_button(ui, icons::with(icons::PLUS, &if exists { t("Replace the group") } else { t("New group") })).clicked()
            }).inner;
            if let Some(g) = &target {
                add_to = ui.add_enabled_ui(!props.is_empty() && origin.is_some(), |ui| {
                    std_button(ui, tf("Add to {0}", &[g]))
                        .on_hover_text(t("Offsets are measured from the first spawn of the group of this event."))
                        .on_disabled_hover_text(t("Select objects, and place a spawn of the group first."))
                        .clicked()
                }).inner;
            }
        });
        if !props.is_empty() {
            ui.add_space(4.0);
            theme::subsection(ui, &t("Classes of the selected objects"), false, |ui| {
                for p in props.iter().take(50) { ui.label(RichText::new(&p.kind).monospace().small().color(theme::pal().text_dim)); }
            });
        }
    });
    let loot = app.mission.group_loot;
    if make {
        let with_spawn = app.mission.group_with_spawn;
        let Some(m) = mission_mut(app) else { return };
        if let Some((group, [x, y, z])) = places::group_from_objects(&name, &props, loot) {
            let mut edits = vec![places::put_group(m, group)];
            if with_spawn {
                edits.extend(places::add_group_spawn(m, event, &name, x, z, y));
            }
            push(app, &t("New event group"), edits);
            app.mission.group_sel = Some(name.clone());
            app.info(tf("Group {0} made of {1} objects", &[&name, &props.len().to_string()]));
        }
    }
    if add_to {
        if let (Some(g), Some(o)) = (target, origin) {
            let e = mission_mut(app).and_then(|m| places::add_to_group(m, &g, &props, o, loot));
            push(app, &t("Add to event group"), e.into_iter().collect());
        }
    }
}

/// The objects of a group as a table to change.
fn group_editor(app: &mut App, ui: &mut egui::Ui, name: &str) {
    let Some(file) = mission(app).and_then(|m| m.key("cfgeventgroups.xml")) else { return };
    let found = mission(app).and_then(|m| m.xml(&file)).and_then(|d| d.root.children.iter().enumerate().find_map(|(i, n)| match n {
        Node::Element(e) if e.name == "group" && e.attr("name").is_some_and(|x| x.eq_ignore_ascii_case(name)) => Some((i, e.clone())),
        _ => None,
    }));
    let Some((gi, g)) = found else {
        theme::card(ui, theme::pal().error.gamma_multiply(0.75), |ui| {
            ui.colored_label(theme::pal().error, tf("cfgeventgroups.xml has no group {0}", &[name]));
        });
        return;
    };
    let mut copy = g.clone();
    let mut remove = None;
    let mut dup = None;
    dark_box(ui, |ui| {
        egui::ScrollArea::horizontal().id_salt(("grp", name)).show(ui, |ui| {
            egui::Grid::new(("grp_grid", name)).num_columns(10).striped(true).spacing(vec2(5.0, 3.0)).show(ui, |ui| {
                for h in ["type", "x", "z", "y", "a", "deloot", "lootmin", "lootmax", "secondary", ""] { ui.label(RichText::new(h).small().color(theme::pal().text_bright).strong()); }
                ui.end_row();
                for (ci, n) in copy.children.iter_mut().enumerate() {
                    let Node::Element(c) = n else { continue };
                    if c.name != "child" { continue; }
                    let mut kind = c.attr("type").unwrap_or("").to_string();
                    if ui.add(egui::TextEdit::singleline(&mut kind).desired_width(230.0)).changed() { c.set_attr("type", kind); }
                    for (a, sp) in [("x", 0.05), ("z", 0.05)] { num_attr(ui, c, a, sp); }
                    if c.attr("y").is_some() {
                        ui.horizontal(|ui| {
                            num_attr(ui, c, "y", 0.01);
                            if ui.small_button(icons::X).on_hover_text(t("On the ground")).clicked() { c.remove_attr("y"); }
                        });
                    } else if ui.small_button(t("ground")).on_hover_text(t("Give it a height over the spawn")).clicked() {
                        c.set_attr("y", "0");
                    }
                    if c.attr("a").is_none() { ui.label(RichText::new("-").color(theme::pal().text_dim)); } else { num_attr(ui, c, "a", 0.5); }
                    let mut de = c.attr("deloot").is_some_and(mission::ce::is_true);
                    if ui.checkbox(&mut de, "").on_hover_text(t("Loot of the dynamic event: the object gets loot of the prototype with de of its class.")).changed() { c.set_attr("deloot", if de { "1" } else { "0" }); }
                    for a in ["lootmin", "lootmax"] {
                        if c.attr(a).is_none() { ui.label(RichText::new("-").color(theme::pal().text_dim)); } else { num_attr(ui, c, a, 0.1); }
                    }
                    let mut sec = !c.attr("spawnsecondary").is_some_and(|v| v.trim().eq_ignore_ascii_case("false") || v.trim() == "0");
                    if ui.checkbox(&mut sec, "").on_hover_text(t("The secondary event (infected) of the event may spawn at this object.")).changed() {
                        if sec { c.remove_attr("spawnsecondary"); } else { c.set_attr("spawnsecondary", "false"); }
                    }
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(icons::COPY).frame(false).min_size(vec2(20.0, 20.0))).clicked() { dup = Some(ci); }
                        if ui.add(egui::Button::new(icons::TRASH).frame(false).min_size(vec2(20.0, 20.0))).clicked() { remove = Some(ci); }
                    });
                    ui.end_row();
                }
            });
        });
    });
    if let Some(i) = dup { let n = copy.children[i].clone(); copy.children.insert(i + 1, n); }
    if let Some(i) = remove { copy.children.remove(i); }
    ui.add_space(4.0);
    if std_button(ui, icons::with(icons::PLUS, &t("Add object"))).clicked() {
        copy.push(Element::new("child").with_attr("type", "StaticObj_Wreck_Decal_Small2_DE").with_attr("spawnsecondary", "false").with_attr("x", "0").with_attr("z", "0").with_attr("a", "0"));
    }
    if copy != g {
        edit_el(app, &t("Edit event group"), &file, &[gi], |e| *e = copy);
    }
}

/// A new event group of models chosen in the asset browser, side by side six metres apart;
/// its spawns are then placed with the Event spawn tool.
pub fn group_from_models(app: &mut App, models: &[String]) {
    if mission(app).is_none() {
        app.warn(t("The project has no mission."));
        return;
    }
    let de = app.mission.group_de;
    let objects: Vec<places::GroupObject> = models.iter().enumerate().map(|(i, m)| places::GroupObject { kind: class_of_model(app, m, de), x: i as f32 * 6.0, z: 0.0, y: 0.0, ground: 0.0, heading: 0.0 }).collect();
    let stem = objects.first().map(|o| o.kind.trim_start_matches("Land_").trim_start_matches("StaticObj_").trim_end_matches("_DE").to_string()).unwrap_or_default();
    let have: BTreeSet<String> = mission(app).map(mission::ce::event_group_names).unwrap_or_default().into_iter().map(|g| g.to_ascii_lowercase()).collect();
    let mut name = format!("Group_{stem}");
    let mut n = 2;
    while have.contains(&name.to_ascii_lowercase()) {
        name = format!("Group_{stem}_{n}");
        n += 1;
    }
    let loot = app.mission.group_loot;
    let Some(m) = mission_mut(app) else { return };
    let Some((group, _)) = places::group_from_objects(&name, &objects, loot) else { return };
    let e = places::put_group(m, group);
    push(app, &t("New event group"), vec![e]);
    open_group(app, &name);
    app.info(tf("Group {0} made of {1} objects; place its spawns with the Event spawn tool.", &[&name, &objects.len().to_string()]));
}

/// Adds models chosen in the asset browser to a group, after its last object.
pub fn add_models_to_group(app: &mut App, group: &str, models: &[String]) {
    let de = app.mission.group_de;
    let kinds: Vec<String> = models.iter().map(|m| class_of_model(app, m, de)).collect();
    let next_x = mission(app).map(places::event_groups).and_then(|g| g.get(&group.to_ascii_lowercase()).map(|(_, _, c)| c.iter().map(|c| c.x).fold(-6.0f32, f32::max) + 6.0)).unwrap_or(0.0);
    let objects: Vec<places::GroupObject> = kinds.into_iter().enumerate().map(|(i, kind)| places::GroupObject { kind, x: next_x + i as f32 * 6.0, z: 0.0, y: 0.0, ground: 0.0, heading: 0.0 }).collect();
    let loot = app.mission.group_loot;
    let e = mission_mut(app).and_then(|m| places::add_to_group(m, group, &objects, [0.0, 0.0, 0.0], loot));
    push(app, &t("Add to event group"), e.into_iter().collect());
    open_group(app, group);
}

/// Shows a group in the Events tab, under an event that places it (or the event of the spawn
/// tool), and readies the spawn tool to place it.
fn open_group(app: &mut App, group: &str) {
    let users: Vec<String> = mission(app).map(|m| places::collect(m, &[PlaceKind::EventSpawn]).into_iter().filter(|p| p.sub.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(group))).map(|p| p.group).collect()).unwrap_or_default();
    let names = mission(app).map(mission::ce::event_names).unwrap_or_default();
    let event = users.first().cloned().or_else(|| (!app.mission.event.is_empty()).then(|| app.mission.event.clone())).or_else(|| names.iter().find(|n| n.eq_ignore_ascii_case("StaticMilitaryConvoy")).cloned()).or_else(|| names.iter().find(|n| n.starts_with("Static")).cloned());
    if let Some(ev) = &event {
        app.mission.event = ev.clone();
        app.mission.event_sel = mission(app).and_then(|m| m.ce_files("events").into_iter().find_map(|f| {
            let d = m.xml(&f)?;
            d.root.children.iter().position(|n| matches!(n, Node::Element(e) if e.name == "event" && e.attr("name") == Some(ev.as_str()))).map(|i| (f.clone(), i))
        }));
        app.mission.event_filter = ev.clone();
    }
    app.mission.group_sel = Some(group.to_string());
    app.mission.event_group = group.to_string();
    app.mission.tool = MapTool::EventSpawn;
    app.mission.shown.insert(PlaceKind::EventSpawn);
    app.mission.tab = Tab::Events;
    app.mission.open = true;
}

/// The objects of a prefab of the library as objects of an event group, around the middle of
/// the prefab, which is where the spawn stands: offsets along the axes of the map, the yaw as
/// the direction, and a height over the spawn for objects above the ground.
fn prefab_objects(app: &mut App, id: u64) -> Option<(String, Vec<places::GroupObject>)> {
    let prefab = app.prefab(id).cloned()?;
    let de = app.mission.group_de;
    let objects = prefab.items.iter().map(|i| places::GroupObject {
        kind: class_of_model(app, &i.model, de),
        x: i.x,
        z: i.z,
        // Over the ground at the middle when fixed, else over the ground under it; either way
        // the height over the spawn, which stands on the ground.
        y: i.elevation,
        ground: 0.0,
        heading: i.yaw,
    }).collect();
    Some((prefab.name, objects))
}

/// A new event group laid out as a prefab; its spawns are then placed with the Event spawn tool.
pub fn group_from_prefab(app: &mut App, id: u64) {
    if mission(app).is_none() {
        app.warn(t("The project has no mission."));
        return;
    }
    let Some((prefab, objects)) = prefab_objects(app, id) else { return };
    if objects.is_empty() {
        return;
    }
    let stem: String = prefab.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>().trim_matches('_').to_string();
    let stem = if stem.is_empty() { "Prefab".to_string() } else { stem };
    let have: BTreeSet<String> = mission(app).map(mission::ce::event_group_names).unwrap_or_default().into_iter().map(|g| g.to_ascii_lowercase()).collect();
    let mut name = stem.clone();
    let mut n = 2;
    while have.contains(&name.to_ascii_lowercase()) {
        name = format!("{stem}_{n}");
        n += 1;
    }
    let mut group = Element::new("group").with_attr("name", name.clone());
    for c in places::child_elements(&objects, [0.0, 0.0, 0.0], app.mission.group_loot) {
        group.push(c);
    }
    let Some(m) = mission_mut(app) else { return };
    let e = places::put_group(m, group);
    push(app, &t("New event group"), vec![e]);
    open_group(app, &name);
    app.info(tf("Group {0} made of {1} objects; place its spawns with the Event spawn tool.", &[&name, &objects.len().to_string()]));
}

/// Adds the objects of a prefab to a group, around the spawn of the group.
pub fn add_prefab_to_group(app: &mut App, group: &str, id: u64) {
    let Some((_, objects)) = prefab_objects(app, id) else { return };
    let loot = app.mission.group_loot;
    let e = mission_mut(app).and_then(|m| places::add_to_group(m, group, &objects, [0.0, 0.0, 0.0], loot));
    push(app, &t("Add to event group"), e.into_iter().collect());
    open_group(app, group);
}
