//! The generator and object preset libraries, generators in the project and the road catalog.
use crate::app::*;
use crate::details_search;
use crate::i18n::{t, tf};
use crate::theme::row;
use dz_core::edit::Change;
use dz_core::gen;
use dz_core::library::*;
use dz_core::objects::{Obj, ObjectStore};
use dz_core::shapes::{MapShape, ShapeKind, ShapeLayer};
use dz_core::world::World;
use eframe::egui::{self, vec2, Color32};
use std::path::PathBuf;
use std::sync::Arc;

#[path = "biomes_ui.rs"]
pub mod biomes_ui;
#[path = "landform_ui.rs"]
pub mod landform_ui;
#[path = "town_ui.rs"]
pub mod town_ui;
#[path = "places_ui.rs"]
pub mod places_ui;
#[path = "road_plan_ui.rs"]
pub mod road_plan_ui;
#[path = "rail_plan_ui.rs"]
pub mod rail_plan_ui;
#[path = "planner_ui.rs"]
pub mod planner_ui;
#[path = "camp_ui.rs"]
pub mod camp_ui;
#[path = "military_ui.rs"]
pub mod military_ui;
#[path = "airfield_ui.rs"]
pub mod airfield_ui;
#[path = "runway_ui.rs"]
pub mod runway_ui;
#[path = "castle_ui.rs"]
pub mod castle_ui;
#[path = "sea_ice_ui.rs"]
pub mod sea_ice_ui;

/// What is being dragged out of a library.
#[derive(Clone, Debug, PartialEq)]
pub enum LibDrag {
    Generator(u64),
    ObjectPreset(u64),
    ForestPreset(String),
    SurfaceBiome(usize),
    Prefab(u64),
}

/// What was under the cursor when something was dropped on the map.
#[derive(Clone, Copy, Debug)]
pub struct Dropped {
    pub shape: Option<(usize, usize)>,
    pub route: Option<u64>,
    pub at: [f32; 2],
}

pub fn library_path() -> PathBuf {
    crate::settings::data_dir().join("library.json")
}

/// Heavy, rarely-changing parts of [`KindContext`], cached across frames by content hash.
struct CachedKindBase {
    layers: Vec<String>,
    presets: Vec<String>,
    /// The object presets to choose from, with the picture of each one's first model.
    object_items: Vec<crate::theme::PickItem<Option<u64>>>,
    /// The prefabs to choose from, with the picture of each one's first model.
    prefab_items: Vec<crate::theme::PickItem<Option<u64>>>,
    /// The forest presets to choose from, with where each comes from and its main model.
    forest_items: Vec<crate::theme::PickItem<String>>,
    /// Sizes of the game's models.
    db: dz_core::model_info::ModelDb,
    /// Full surface layers and sea level of the open project, for biome preset matching.
    surface_layers: Vec<dz_core::world::SurfaceLayer>,
    /// The prefabs of the library and the built-in ones, for settlements.
    prefabs: Vec<dz_core::library::Prefab>,
}

/// Everything the panels of a generator need to know about the project.
struct KindContext {
    base: std::rc::Rc<CachedKindBase>,
    model: Option<String>,
    has_satellite: bool,
    thumbs: crate::models::ThumbPeek,
    /// The pictures of the surface layers, by layer, where they are loaded.
    layer_pics: Vec<Option<egui::TextureId>>,
    /// What is selected in the Content Browser, for the buttons that take it.
    selected_preset: Option<u64>,
    selected_prefab: Option<u64>,
    selected_forest: Option<String>,
    /// Presets read from files while drawing, kept for the library.
    loaded: std::cell::RefCell<Vec<forest_core::user_presets::UserPreset>>,
    /// The generator is on the map, so its wickets and gates can be placed by a click.
    can_pick: bool,
    /// The opening a click on the map should place.
    pick: std::cell::Cell<Option<usize>>,
    /// Where the game's models are, for the buildings of a settlement.
    work_drive: std::path::PathBuf,
    /// Index of a biome picked in the `Surface painting` combo box during this frame.
    picked_biome: std::cell::Cell<Option<usize>>,
    /// Drawn for the forest brush of the Forest tab: what only shapes and masks have is left out.
    brush: bool,
    /// True when the generator's Seed is already shown in the pinned header above the scroll area.
    hide_seed: bool,
    /// For the panel of a biome generator only.
    biomes: Option<biomes_ui::PanelContext>,
    /// For the panel of a Realistic terrain generator only.
    landform: Option<landform_ui::PanelContext>,
    /// For the panel of a village, town or city only.
    town: Option<town_ui::PanelContext>,
    /// For the panel of a settlement network only.
    places: Option<places_ui::PanelContext>,
    /// For the panel of a road network only.
    roads: Option<road_plan_ui::PanelContext>,
    /// For the panel of a railway network only.
    rails: Option<rail_plan_ui::PanelContext>,
    /// For the panel of a summer camp only.
    camp: Option<camp_ui::PanelContext>,
    military: Option<military_ui::PanelContext>,
    airfield: Option<airfield_ui::PanelContext>,
    runway: Option<runway_ui::PanelContext>,
    castle: Option<castle_ui::PanelContext>,
}

impl std::ops::Deref for KindContext {
    type Target = CachedKindBase;
    fn deref(&self) -> &Self::Target {
        &self.base
    }
}

fn kind_base_key(app: &App, user: &[forest_core::user_presets::UserPreset]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    crate::i18n::current().hash(&mut h);
    app.assets.assets.len().hash(&mut h);
    app.settings.tools.work_drive.hash(&mut h);
    if let Some(doc) = app.doc.as_ref() {
        doc.world.layers.len().hash(&mut h);
        for l in &doc.world.layers {
            l.name.hash(&mut h);
            l.material.hash(&mut h);
            l.texture.hash(&mut h);
            l.color.hash(&mut h);
        }
    }
    app.library.objects.len().hash(&mut h);
    for p in &app.library.objects {
        p.id.hash(&mut h);
        p.name.hash(&mut h);
        p.folder.hash(&mut h);
        p.items.first().map(|m| m.0.as_str()).hash(&mut h);
    }
    app.library.forest_presets.len().hash(&mut h);
    for p in &app.library.forest_presets {
        p.name.hash(&mut h);
        p.group.hash(&mut h);
        p.weights.len().hash(&mut h);
        p.weights.first().map(|w| w.0.as_str()).hash(&mut h);
    }
    app.library.prefabs.len().hash(&mut h);
    for p in &app.library.prefabs {
        p.id.hash(&mut h);
        p.name.hash(&mut h);
        p.place.hash(&mut h);
        p.front.side().hash(&mut h);
        p.items.len().hash(&mut h);
        for i in &p.items {
            (i.x.to_bits(), i.z.to_bits(), i.yaw.to_bits(), i.model.len()).hash(&mut h);
        }
    }
    user.len().hash(&mut h);
    for p in user {
        p.name.hash(&mut h);
        p.weights.len().hash(&mut h);
        p.weights.first().map(|w| w.0.as_str()).hash(&mut h);
    }
    h.finish()
}

fn context(app: &App, user: &[forest_core::user_presets::UserPreset]) -> KindContext {
    thread_local! {
        static CACHE: std::cell::RefCell<Option<(u64, std::rc::Rc<CachedKindBase>)>> = const { std::cell::RefCell::new(None) };
    }
    let doc = app.doc.as_ref();
    let key = kind_base_key(app, user);
    let base = CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if let Some((k, rc)) = guard.as_ref() {
            if *k == key {
                return std::rc::Rc::clone(rc);
            }
        }
        let mut presets: Vec<String> = user.iter().map(|p| p.name.clone()).collect();
        presets.extend(app.library.all_forest_presets().into_iter().map(|p| p.name));
        presets.extend(gen::forest_preset_names());
        let mut seen = std::collections::HashSet::new();
        presets.retain(|n| seen.insert(n.clone()));
        let built = std::rc::Rc::new(CachedKindBase {
            layers: doc.map(|d| d.world.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default(),
            presets,
            object_items: preset_items(app),
            prefab_items: prefab_items(app),
            forest_items: forest_items(app, user),
            db: app.db.clone(),
            surface_layers: doc.map(|d| d.world.layers.clone()).unwrap_or_default(),
            prefabs: app.library.prefabs.iter().chain(&app.built_in_prefabs).cloned().collect(),
        });
        *guard = Some((key, std::rc::Rc::clone(&built)));
        built
    });
    KindContext {
        base,
        model: app.place.model.clone(),
        has_satellite: doc.is_some_and(|d| d.world.satellite.is_some()),
        thumbs: app.thumbs.handle(),
        layer_pics: app.layer_thumbs.iter().map(|t| t.as_ref().map(|t| t.id())).collect(),
        selected_preset: app.browser.presets().first().copied(),
        selected_prefab: app.browser.selected.iter().find_map(|p| if let crate::asset_browser::Pick::Prefab(id) = p { Some(*id) } else { None }).or(app.edit_prefab),
        selected_forest: app.browser.selected.iter().find_map(|p| if let crate::asset_browser::Pick::Forest(n) = p { Some(n.clone()) } else { None }),
        loaded: Default::default(),
        can_pick: false,
        pick: Default::default(),
        work_drive: app.settings.tools.work_drive.clone(),
        picked_biome: Default::default(),
        brush: false,
        hide_seed: false,
        biomes: None,
        landform: None,
        town: None,
        places: None, roads: None, rails: None,
        camp: None,
        military: None,
        airfield: None,
        runway: None,
        castle: None,
    }
}

fn number(ui: &mut egui::Ui, label: String, v: &mut f32, range: std::ops::RangeInclusive<f32>) {
    crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, range));
}

fn number64(ui: &mut egui::Ui, label: String, v: &mut f64, range: std::ops::RangeInclusive<f64>) {
    crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, range));
}

/// A model field: takes the model chosen in the browser, or one dropped on it.
fn model_field(ui: &mut egui::Ui, label: String, value: &mut String, cx: &KindContext) {
    crate::slots::model_slot(ui, &label, value, cx.model.as_deref(), &cx.thumbs, None);
}

/// The forest presets a generator can use: its own, the library's (with the object presets),
/// then the built-in ones by their group, each with the model it has most of.
fn forest_items(app: &App, user: &[forest_core::user_presets::UserPreset]) -> Vec<crate::theme::PickItem<String>> {
    // The built-in ones never change: their main model is worked out once.
    static BUILT_IN: std::sync::OnceLock<Vec<(String, String, Option<String>)>> = std::sync::OnceLock::new();
    let built_in = BUILT_IN.get_or_init(|| forest_core::species::zone_presets().iter().map(|z| {
        let p = forest_core::user_presets::UserPreset::from_builtin(z);
        let main = p.weights.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|w| w.0.clone());
        (z.name.to_string(), z.group.to_string(), main)
    }).collect());
    let main = |w: &[(String, f32)]| w.iter().max_by(|a, b| a.1.total_cmp(&b.1)).and_then(|m| app.assets.resolve(&m.0).map(str::to_string));
    let mut out: Vec<crate::theme::PickItem<String>> = Vec::new();
    let mut add = |name: &str, note: String, model: Option<String>| {
        if !out.iter().any(|i| i.key == name) {
            out.push(crate::theme::PickItem { key: name.to_string(), name: name.to_string(), note, model, picture: None });
        }
    };
    for p in user { add(&p.name, t("This generator"), main(&p.weights)); }
    for p in &app.library.forest_presets { add(&p.name, format!("{} · {}", t("Library"), p.group), main(&p.weights)); }
    for p in &app.library.objects { if !p.items.is_empty() { add(&p.name, t("Object preset"), p.items.first().map(|m| m.0.clone())); } }
    for (name, group, model) in built_in { add(name, format!("{} · {}", t("Built-in"), group), model.as_deref().and_then(|m| app.assets.resolve(m)).map(str::to_string)); }
    out
}

/// The forest generator's options for the brush of the Forest tab, drawn as the generator draws
/// them, without what only shapes and masks have.
pub(crate) fn forest_brush_options(app: &mut App, ui: &mut egui::Ui) {
    let mut cx = context(app, &[]);
    cx.brush = true;
    let before = app.forest_tool.gen.preset.clone();
    let mut kind = GeneratorKind::Forest(Box::new(std::mem::take(&mut app.forest_tool.gen)));
    kind_ui(ui, &mut kind, &cx);
    if let GeneratorKind::Forest(g) = kind {
        app.forest_tool.gen = *g;
    }
    keep_forest_presets(&mut app.library, &mut app.lib_dirty, cx.loaded.take());
    let now = app.forest_tool.gen.preset.clone();
    if now != before && !now.is_empty() {
        use_forest(app, &now);
    }
}

/// A field holding a forest preset; `none` is the choice of none, if there is one.
fn forest_field(ui: &mut egui::Ui, label: &str, id: impl std::hash::Hash, value: &mut String, cx: &KindContext, none: Option<String>, remove: Option<&mut bool>) {
    use crate::asset_browser::Pick;
    crate::slots::preset_slot(ui, label, id, value, none.map(|n| (String::new(), n)), &cx.forest_items, &cx.thumbs, &|p| if let Pick::Forest(n) = p { Some(n.clone()) } else { None }, &|n| (!n.is_empty()).then(|| Pick::Forest(n.clone())), cx.selected_forest.clone(), remove);
}

/// The object presets of the library (and built-in ones) to choose from in a
/// [`crate::theme::search_pick`]: each with its folder/category and its first model for the picture.
pub fn preset_items(app: &App) -> Vec<crate::theme::PickItem<Option<u64>>> {
    let mut out: Vec<_> = app.library.objects.iter().map(|p| crate::theme::PickItem {
        key: Some(p.id),
        name: p.name.clone(),
        note: p.folder.clone(),
        model: p.items.first().map(|m| m.0.clone()),
        picture: None,
    }).collect();
    out.extend(app.built_in_objects.iter().map(|p| {
        let note = match p.built_in_category() {
            Some(c) => format!("{} · {}", t("Built-in"), t(c)),
            None => t("Built-in"),
        };
        crate::theme::PickItem {
            key: Some(p.id),
            name: t(&p.name),
            note,
            model: p.items.first().map(|m| m.0.clone()),
            picture: None,
        }
    }));
    out
}

/// Chooses an object preset in place of a list of models.
fn preset_pick(ui: &mut egui::Ui, value: &mut Option<u64>, cx: &KindContext) {
    object_preset_slot(ui, &t("Object preset"), "objects_preset", value, &cx.object_items, &cx.thumbs, cx.selected_preset);
}

/// A field holding an object preset of the library, or none.
pub fn object_preset_slot(ui: &mut egui::Ui, label: &str, id: impl std::hash::Hash, value: &mut Option<u64>, items: &[crate::theme::PickItem<Option<u64>>], thumbs: &crate::models::ThumbPeek, selected: Option<u64>) -> bool {
    use crate::asset_browser::Pick;
    crate::slots::preset_slot(ui, label, id, value, Some((None, t("(none)"))), items, thumbs, &|p| if let Pick::Preset(id) = p { Some(Some(*id)) } else { None }, &|k| k.map(Pick::Preset), selected.map(Some), None)
}

/// The prefabs to choose from in a picker slot, user library first then built-in.
pub fn prefab_items(app: &App) -> Vec<crate::theme::PickItem<Option<u64>>> {
    let mut out: Vec<_> = app.library.prefabs.iter().map(|p| crate::theme::PickItem {
        key: Some(p.id),
        name: p.name.clone(),
        note: if p.folder.is_empty() { t("Prefab") } else { p.folder.clone() },
        model: p.items.first().map(|i| i.model.clone()),
        picture: None,
    }).collect();
    out.extend(app.built_in_prefabs.iter().map(|p| crate::theme::PickItem {
        key: Some(p.id),
        name: t(&p.name),
        note: t("Built-in"),
        model: p.items.first().map(|i| i.model.clone()),
        picture: None,
    }));
    out
}

/// A field holding a prefab of the library, or none.
pub fn prefab_slot(ui: &mut egui::Ui, label: &str, id: impl std::hash::Hash, value: &mut Option<u64>, items: &[crate::theme::PickItem<Option<u64>>], thumbs: &crate::models::ThumbPeek, selected: Option<u64>) -> bool {
    use crate::asset_browser::Pick;
    crate::slots::preset_slot(ui, label, id, value, Some((None, t("(none)"))), items, thumbs, &|p| if let Pick::Prefab(id) = p { Some(Some(*id)) } else { None }, &|k| k.map(Pick::Prefab), selected.map(Some), None)
}

fn models_list(ui: &mut egui::Ui, models: &mut Vec<(String, f32)>, cx: &KindContext) {
    if !details_search::active() { return models_rows(ui, models, cx); }
    let mut names = vec![t("Models"), t("Add selected model")];
    names.extend(models.iter().map(|m| m.0.rsplit('\\').next().unwrap_or(&m.0).to_string()));
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    details_search::item(ui, &names, |ui| models_rows(ui, models, cx));
}

fn models_rows(ui: &mut egui::Ui, models: &mut Vec<(String, f32)>, cx: &KindContext) {
    let mut remove = None;
    let list = ui.vertical(|ui| {
        for (i, (m, k)) in models.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(k).speed(0.05).range(0.01..=100.0)).on_hover_text(t("Weight"));
                crate::slots::small_picture(ui, m, &cx.thumbs);
                ui.add(egui::Label::new(m.rsplit('\\').next().unwrap_or(m)).truncate()).on_hover_text(m.as_str());
                if ui.small_button("✖").clicked() { remove = Some(i); }
            });
        }
    }).response;
    crate::theme::drop_zone(&list, crate::theme::dragging_models(&list.ctx));
    let mut dropped = crate::theme::dropped_models(&list);
    dropped.extend(crate::theme::add_models_box(ui));
    for p in dropped { if !models.iter().any(|m| m.0 == *p) { models.push(((*p).clone(), 1.0)); } }
    if let Some(i) = remove { models.remove(i); }
    if crate::theme::button(ui, format!("+ {}", t("Add selected model"))).clicked() {
        if let Some(m) = &cx.model { if !models.iter().any(|x| x.0 == *m) { models.push((m.clone(), 1.0)); } }
    }
}

fn objects_ui(ui: &mut egui::Ui, set: &mut ObjectSet, cx: &KindContext) {
    preset_pick(ui, &mut set.preset, cx);
    if set.preset.is_some() {
        return;
    }
    models_list(ui, &mut set.models, cx);
    number(ui, t("Min scale"), &mut set.scale_min, 0.1..=4.0);
    number(ui, t("Max scale"), &mut set.scale_max, 0.1..=4.0);
    if set.scale_max < set.scale_min { set.scale_max = set.scale_min; }
    crate::theme::check(ui, &mut set.random_yaw, t("Random rotation"));
    crate::theme::check(ui, &mut set.align, t("Align to slope"));
}

fn count_row(ui: &mut egui::Ui, label: String, v: &mut u32, range: std::ops::RangeInclusive<u32>) {
    crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, range));
}

fn powerlines() -> PathBuf {
    dayz_road_tool::drive::work_drive().join(r"samples\DayZ-Misc-master\Powerlines")
}

/// A margin that can be switched off.
fn margin_field(ui: &mut egui::Ui, label: String, value: &mut Option<f32>) {
    details_search::item(ui, &[&label], |ui| ui.horizontal(|ui| {
        let mut on = value.is_some();
        if ui.checkbox(&mut on, &label).changed() { *value = on.then_some(10.0); }
        if let Some(v) = value { ui.add(egui::DragValue::new(v).speed(0.5).range(0.0..=200.0).suffix(" m")); }
    }));
}

/// How a generator follows its line.
fn line_ui(ui: &mut egui::Ui, o: &mut LineOptions) {
    details_search::item(ui, &[&t("Along the line"), &t("Bezier curve")], |ui| ui.horizontal(|ui| {
        for (mode, name) in [(LineMode::Polyline, "Along the line"), (LineMode::Bezier, "Bezier curve")] {
            if crate::theme::tool_button(ui, o.mode == mode, &t(name)).clicked() { o.mode = mode; }
        }
    }));
    number(ui, t("Distance from the line"), &mut o.offset, -60.0..=60.0);
}

/// Wicket, gate in one object or gate of two leaves; with `gaps`, also an empty gap or a
/// damaged stretch.
fn opening_kind(ui: &mut egui::Ui, o: &mut dz_core::library::FenceOpening, room: f32, gaps: bool) {
    use dz_core::library::OpeningKind;
    let current = match (o.kind, o.gate, o.two_leaves) {
        (OpeningKind::Gap, ..) => 3,
        (OpeningKind::Damaged, ..) => 4,
        (_, false, _) => 0,
        (_, true, false) => 1,
        (_, true, true) => 2,
    };
    let names = [t("Wicket"), t("Gate in one object"), t("Gate of two leaves"), t("Empty gap"), t("Damaged stretch")];
    let shown = if gaps || current > 2 { names.len() } else { 3 };
    let mut chosen = current;
    egui::ComboBox::from_id_salt("opening_kind").width((ui.available_width() - room).clamp(90.0, 170.0)).selected_text(names[current].clone()).show_ui(ui, |ui| {
        for (k, n) in names.iter().enumerate().take(shown) { ui.selectable_value(&mut chosen, k, n); }
    });
    if chosen != current {
        match chosen {
            3 => o.set_kind(OpeningKind::Gap, false),
            4 => o.set_kind(OpeningKind::Damaged, false),
            k => {
                o.set_kind(OpeningKind::Object, k > 0);
                o.two_leaves = k == 2;
            }
        }
    }
}

/// The models, width and side of a wicket or gate, or the width of a gap or damaged stretch.
fn opening_ui(ui: &mut egui::Ui, o: &mut dz_core::library::FenceOpening, cx: &KindContext) {
    match o.kind {
        dz_core::library::OpeningKind::Gap => {
            number(ui, t("Gap width m (0 = one fence piece)"), &mut o.width, 0.0..=200.0);
            return;
        }
        dz_core::library::OpeningKind::Damaged => {
            number(ui, t("Stretch length m (0 = one piece)"), &mut o.width, 0.0..=500.0);
            model_field(ui, t("Damaged piece"), &mut o.damaged_model, cx);
            ui.weak(t("Left empty, the damaged pieces of the fence's object preset are used, else the game's damaged copies of its pieces."));
            return;
        }
        dz_core::library::OpeningKind::Object => {}
    }
    if o.two_leaves {
        model_field(ui, t("Left leaf"), &mut o.left, cx);
        model_field(ui, t("Right leaf"), &mut o.right, cx);
    } else {
        model_field(ui, if o.gate { t("Gate") } else { t("Wicket") }, &mut o.model, cx);
    }
    number(ui, t("Gap width m (0 = of the model)"), &mut o.width, 0.0..=60.0);
    // The old "turn by 180°" is a turn like the others now.
    if o.flip {
        o.flip = false;
        o.turn = (o.turn + 180.0).min(180.0);
        o.turn_right = (o.turn_right + 180.0).min(180.0);
    }
    if o.two_leaves {
        number(ui, t("Left leaf turn °"), &mut o.turn, 0.0..=180.0);
        number(ui, t("Right leaf turn °"), &mut o.turn_right, 0.0..=180.0);
    } else {
        number(ui, t("Turn °"), &mut o.turn, 0.0..=180.0);
    }
    ui.weak(t("Turned about its middle, up to 180° to open the other way. The fence closes up to what a turned object leaves of the gap."));
    crate::theme::check(ui, &mut o.upright, t("Stand upright")).on_hover_text(t("The wicket or gate stays level instead of leaning with the slope like the fence."));
}


/// Fields of a generator. Returns true when the colour eyedropper should start.
/// A part of a generator's settings that folds away.
/// Uses a stable `id` so changing counts or markers in `title` does not collapse the section.
fn group(ui: &mut egui::Ui, id: &str, title: String, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    crate::theme::fold(ui, ("gen_group", id), &title, true, open, add);
}

/// A lower and an upper bound in one row.
fn range_row(ui: &mut egui::Ui, label: String, lo: &mut f32, hi: &mut f32, range: std::ops::RangeInclusive<f32>, speed: f64) {
    row(ui, &label, |ui| {
        ui.add(egui::DragValue::new(lo).range(range.clone()).speed(speed).prefix(format!("{} ", t("from"))));
        ui.add(egui::DragValue::new(hi).range(range).speed(speed).prefix(format!("{} ", t("to"))));
    });
    if *hi < *lo { *hi = *lo; }
}

/// The conditions of a rule beyond height and slope.
fn conditions_ui(ui: &mut egui::Ui, c: &mut dz_core::analysis::Conditions) {
    let open = !c.is_empty();
    crate::theme::fold(ui, "conditions", &t("More conditions"), false, open, |ui| condition_rows(ui, c));
}

/// One condition as it is offered to the user.
pub struct ConditionField<'a> {
    pub label: String,
    pub hint: String,
    pub value: &'a mut Option<[f32; 2]>,
    /// The range it starts with.
    pub default: [f32; 2],
    pub bounds: std::ops::RangeInclusive<f32>,
    pub speed: f64,
}

/// The conditions on the ground round a place, for generators and brushes alike.
pub fn condition_fields(c: &mut dz_core::analysis::Conditions) -> [ConditionField<'_>; 4] {
    [
        ConditionField { label: t("Hollows and ridges m"), hint: t("How far the ground lies below the ground round it: above 0 in hollows and valleys, below 0 on ridges and crests."), value: &mut c.hollow, default: [1.0, 50.0], bounds: -50.0..=50.0, speed: 0.1 },
        ConditionField { label: t("Wetness"), hint: t("Where water runs and gathers: 0 dry crests, 1 the wettest valley floors. The view shows it as Water flow."), value: &mut c.wetness, default: [0.6, 1.0], bounds: 0.0..=1.0, speed: 0.01 },
        ConditionField { label: t("Distance to water m"), hint: t("From the sea, ponds and river models."), value: &mut c.water_dist, default: [0.0, 30.0], bounds: 0.0..=5000.0, speed: 1.0 },
        ConditionField { label: t("Distance to roads m"), hint: t("From the centre lines of the roads."), value: &mut c.road_dist, default: [0.0, 20.0], bounds: 0.0..=5000.0, speed: 1.0 },
    ]
}

/// The conditions in the settings of a generator, each switched on with its box.
fn condition_rows(ui: &mut egui::Ui, c: &mut dz_core::analysis::Conditions) {
    for f in condition_fields(c) {
        let mut on = f.value.is_some();
        if crate::theme::check(ui, &mut on, &f.label).on_hover_text(f.hint).changed() {
            *f.value = on.then_some(f.default);
        }
        if let Some([lo, hi]) = f.value {
            range_row(ui, String::new(), lo, hi, f.bounds, f.speed);
        }
    }
    if !c.is_empty() {
        number(ui, t("Ragged edges m"), &mut c.edge_noise, 0.0..=50.0);
    }
}

/// The water and roads of the world, when one of the conditions asks how far they are.
fn landmarks<'a>(world: &World, conditions: impl IntoIterator<Item = &'a dz_core::analysis::Conditions>) -> dz_core::analysis::Landmarks {
    let needs = conditions.into_iter().fold(dz_core::analysis::Needs::default(), |n, c| n.or(c.needs()));
    if needs.water || needs.roads { dz_core::analysis::Landmarks::of(world) } else { Default::default() }
}

/// `file` by its path on the work drive `root`, or its whole path when it is elsewhere.
fn drive_path(file: &std::path::Path, root: &std::path::Path) -> String {
    file.strip_prefix(root).unwrap_or(file).to_string_lossy().replace('/', "\\")
}

/// A row with the path of a file: typed, picked from a window that opens on the work drive, or
/// cleared. A file of the work drive is kept by its path there. Returns the file just picked.
fn file_row(ui: &mut egui::Ui, label: &str, path: &mut String, kind: &str, extensions: &[&str], root: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut picked = None;
    row(ui, label, |ui| {
        let avail = ui.available_width();
        ui.allocate_ui_with_layout(egui::vec2(avail, 24.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !path.is_empty() && ui.small_button("✖").on_hover_text(t("Clear")).clicked() {
                path.clear();
            }
            if ui.small_button(t("Browse...")).clicked() {
                let mut dlg = rfd::FileDialog::new().add_filter(kind, extensions);
                if root.is_dir() {
                    dlg = dlg.set_directory(root);
                }
                if let Some(file) = dlg.pick_file() {
                    *path = drive_path(&file, root);
                    picked = Some(file);
                }
            }
            let width = (ui.available_width() - 6.0).max(40.0);
            // The panel is narrow: the file's name is shown until the field is clicked, then its path.
            let id = ui.id().with(("file_row", label));
            let kept = dz_core::pictures::name_in(path).is_some();
            let full = if kept { dz_core::pictures::shown_name(path) } else { path.clone() };
            if path.is_empty() || (!kept && ui.memory(|m| m.has_focus(id))) {
                ui.add(egui::TextEdit::singleline(path).id(id).desired_width(width));
            } else {
                let mut name = full.rsplit('\\').next().unwrap_or(&full).to_string();
                ui.add_enabled(!kept, egui::TextEdit::singleline(&mut name).id(id).desired_width(width)).on_hover_text(&full).on_disabled_hover_text(&full);
            }
        });
    });
    picked
}

fn kind_ui(ui: &mut egui::Ui, kind: &mut GeneratorKind, cx: &KindContext) -> bool {
    let mut sample = false;
    match kind {
        GeneratorKind::Forest(g) => {
            let p = &mut g.project;
            group(ui, "trees", t("Trees"), true, |ui| {
                forest_field(ui, &if cx.brush { t("Forest") } else { t("Preset in shapes") }, "area", &mut g.preset, cx, None, None);
                // The brush has a spacing of its own, in metres.
                if !cx.brush { number64(ui, t("Spacing"), &mut p.spacing_multiplier, 0.3..=4.0); }
                range_row(ui, t("Scale"), &mut p.scale_min, &mut p.scale_max, 0.1..=3.0, 0.01);
                ui.weak(t("Every tree gets a scale between the two; left at 1 to 1, each species keeps the spread its preset gives it."));
                number64(ui, t("Clearings"), &mut p.clearing_strength, 0.0..=0.95);
                number64(ui, t("Clearing size m"), &mut p.clearing_scale_m, 0.0..=1500.0);
                let mut slope = p.max_slope_deg.unwrap_or(90.0);
                number64(ui, t("Max slope"), &mut slope, 5.0..=90.0);
                p.max_slope_deg = (slope < 90.0).then_some(slope);
                // The ends of the range stand for no limit.
                const HEIGHTS: [f32; 2] = [-200.0, 9000.0];
                let (mut lo, mut hi) = (p.min_altitude.map_or(HEIGHTS[0], |h| h as f32), p.max_altitude.map_or(HEIGHTS[1], |h| h as f32));
                let before = (lo, hi);
                range_row(ui, t("Height m"), &mut lo, &mut hi, HEIGHTS[0]..=HEIGHTS[1], 1.0);
                if (lo, hi) != before {
                    p.min_altitude = (lo > HEIGHTS[0]).then_some(f64::from(lo));
                    p.max_altitude = (hi < HEIGHTS[1]).then_some(f64::from(hi));
                }
                number64(ui, t("Edge padding m"), &mut p.edge_padding_m, 0.0..=200.0);
                seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut p.seed));
                conditions_ui(ui, &mut g.conditions);
            });
            // The ground under the trees, with the settings DayZ Forests has for its tree layer.
            let ground = if g.ground.enabled { t("Ground under the trees") + " ✔" } else { t("Ground under the trees") };
            group(ui, "ground", ground, false, |ui| {
                crate::theme::check(ui, &mut g.ground.enabled, t("Paint the ground under the trees")).on_hover_text(t("Kept as a mask modifier of this generator: running it again repaints it, deleting it brings the mask back."));
                ui.add_enabled_ui(g.ground.enabled, |ui| {
                    crate::theme::check(ui, &mut g.ground.by_kind, t("Forest floor by kind of tree")).on_hover_text(t("Trees of a forest get the floor they stand on in the vanilla maps: needles under spruce, pine and larch, leaves under beech, oak and birch. Lone trees and bushes get the surface below."));
                    if g.ground.by_kind {
                        // Floors of the trees of the forest that the project has no layer for.
                        let mut missing: Vec<String> = Vec::new();
                        for sp in &g.project.species {
                            if let Some(s) = dz_core::plant_ground::floor_of(&sp.model) {
                                if dz_core::biomes::match_layer(&cx.surface_layers, &s, &[], false).is_none() {
                                    let stem = dz_core::world::surface_file(&s.material);
                                    if !missing.contains(&stem) { missing.push(stem); }
                                }
                            }
                        }
                        if !missing.is_empty() {
                            ui.label(egui::RichText::new(tf("No layer for the floor of some trees: {0}", &[&missing.join(", ")])).small().color(crate::theme::pal().warn)).on_hover_text(t("Add a layer with that surface, or choose a surface below for them."));
                        }
                    }
                    row(ui, &t("Surface"), |ui| {
                        let w = ui.available_width();
                        crate::theme::surface_pick(ui, "ground_surface", &mut g.ground.surface, Some((String::new(), t("(none)"))), &cx.layers, &cx.layer_pics, |_, n| n.to_string(), w);
                    });
                    let own = g.project.species_layers.len();
                    if own > 0 { ui.weak(tf("{0} species have a surface of their own in the forest project and keep it", &[&own.to_string()])); }
                    ui.weak(t("Models with a surface assigned in the asset browser get that one."));
                    if g.ground.by_kind { ui.weak(t("The surface above goes under the trees without a floor of their own.")); }
                    crate::maskmods::stamp_ui(ui, &mut g.ground.stamp, "ground_shape", false);
                });
            });
            let layers_title = if cx.brush { t("More presets") } else { t("More presets in shapes") };
            group(ui, "layers", format!("{} ({})", layers_title, g.layers.len()), false, |ui| {
                ui.weak(if cx.brush { t("Each one is planted where you paint as well, for example undergrowth under the trees.") } else { t("Each one fills the whole shape as well, for example undergrowth under the trees.") });
                let mut remove = None;
                for (i, l) in g.layers.iter_mut().enumerate() {
                    ui.push_id(("layer", i), |ui| {
                        let name = l.preset.clone();
                        details_search::part(ui, &name, |ui| { egui::Frame::group(ui.style()).show(ui, |ui| {
                            let mut gone = false;
                            forest_field(ui, &t("Preset"), "preset", &mut l.preset, cx, None, Some(&mut gone));
                            if gone { remove = Some(i); }
                            number(ui, t("Density per ha (0 = from the preset)"), &mut l.density_per_ha, 0.0..=5000.0);
                            number64(ui, t("Spacing"), &mut l.spacing, 0.3..=4.0);
                            range_row(ui, t("Scale"), &mut l.scale_min, &mut l.scale_max, 0.1..=3.0, 0.01);
                            number(ui, t("Distance from earlier presets m"), &mut l.gap, 0.0..=20.0);
                            crate::theme::fold(ui, "More", &t("More"), false, false, |ui| {
                                number64(ui, t("Clearings"), &mut l.clearing_strength, 0.0..=0.95);
                                number64(ui, t("Clearing size m"), &mut l.clearing_scale_m, 0.0..=1500.0);
                                number64(ui, t("Max slope"), &mut l.max_slope_deg, 5.0..=90.0);
                                number64(ui, t("Edge padding m"), &mut l.edge_padding_m, 0.0..=200.0);
                                seed_row(ui, false, dz_core::library::SeedMut::U64(&mut l.seed));
                            });
                        }); });
                    });
                }
                if let Some(i) = remove { g.layers.remove(i); }
                if crate::theme::button(ui, format!("+ {}", t("Add preset"))).clicked() {
                    g.layers.push(dz_core::library::ForestLayer { preset: cx.presets.first().cloned().unwrap_or_default(), ..Default::default() });
                }
            });
            if !cx.brush {
            group(ui, "zones", format!("{} ({})", t("Zones from the mask"), g.zones.len()), false, |ui| {
                ui.weak(t("A surface of the mask and the preset planted where it is."));
                let mut remove = None;
                for (i, z) in g.zones.iter_mut().enumerate() {
                    ui.push_id(i, |ui| egui::Frame::group(ui.style()).show(ui, |ui| {
                        row(ui, &t("Surface"), |ui| {
                            let w = ui.available_width();
                            crate::theme::surface_pick(ui, "layer", &mut z.0, None, &cx.layers, &cx.layer_pics, |_, n| n.to_string(), w);
                        });
                        let mut gone = false;
                        forest_field(ui, &t("Preset"), "preset", &mut z.1, cx, None, Some(&mut gone));
                        if gone { remove = Some(i); }
                    }));
                }
                if let Some(i) = remove { g.zones.remove(i); }
                if crate::theme::button(ui, format!("+ {}", t("Add zone"))).clicked() {
                    g.zones.push((cx.layers.first().cloned().unwrap_or_default(), cx.presets.first().cloned().unwrap_or_default()));
                }
            });
            }
            let edge = if g.project.edges.enabled { t("Forest edge") + " ✔" } else { t("Forest edge") };
            group(ui, "edge", edge, false, |ui| {
                crate::theme::check(ui, &mut g.project.edges.enabled, t("Forest edge"));
                ui.add_enabled_ui(g.project.edges.enabled, |ui| {
                    number64(ui, t("Edge width m"), &mut g.project.edges.band_width_m, 1.0..=80.0);
                    number(ui, t("Edge density"), &mut g.project.edges.density_per_ha, 0.0..=600.0);
                    number64(ui, t("Jagged edge m"), &mut g.project.edges.jagged_m, 0.0..=120.0);
                    number64(ui, t("Blend inward m"), &mut g.project.edges.blend_inside_m, 0.0..=150.0);
                    if !cx.brush {
                        let mut outside = g.project.edges.outside_m.unwrap_or(0.0);
                        number64(ui, t("Beyond the outline m"), &mut outside, 0.0..=80.0);
                        g.project.edges.outside_m = Some(outside);
                    }
                    number64(ui, t("Edge patch size m"), &mut g.project.edges.patch_size_m, 0.0..=200.0);
                    if g.project.edges.patch_size_m > 0.0 {
                        number64(ui, t("Patch coverage"), &mut g.project.edges.patch_cover, 0.05..=1.0);
                    } else {
                        ui.weak(t("0 makes the edge an even band."));
                    }
                    let from_project = t("From the project species");
                    let mut main = g.edge_presets.first().map(|e| e.0.clone()).unwrap_or_default();
                    let chosen = main.clone();
                    forest_field(ui, &t("Edge preset"), "edge main", &mut main, cx, Some(from_project.clone()), None);
                    if main != chosen {
                        match (main.is_empty(), g.edge_presets.first_mut()) {
                            (true, _) => g.edge_presets.clear(),
                            (false, Some(e)) => e.0 = main,
                            (false, None) => g.edge_presets.push((main, 1.0)),
                        }
                    }
                    if g.edge_presets.len() > 1 { ui.weak(t("Further edge presets, with their share")); }
                    let mut remove = None;
                    for (i, e) in g.edge_presets.iter_mut().enumerate().skip(1) {
                        ui.push_id(("edge", i), |ui| {
                            let mut gone = false;
                            forest_field(ui, &t("Preset"), "preset", &mut e.0, cx, None, Some(&mut gone));
                            row(ui, &t("Share"), |ui| { ui.add(egui::DragValue::new(&mut e.1).speed(0.01).range(0.01..=1.0)); });
                            if gone { remove = Some(i); }
                        });
                    }
                    if let Some(i) = remove { g.edge_presets.remove(i); }
                    if !g.edge_presets.is_empty() && crate::theme::button(ui, format!("+ {}", t("Add edge preset"))).clicked() {
                        g.edge_presets.push((cx.presets.first().cloned().unwrap_or_default(), 0.5));
                    }
                    ui.weak(t("Rings behind the edge, from the edge inwards; the forest itself starts behind the last one."));
                    let mut remove = None;
                    for (i, r) in g.rings.iter_mut().enumerate() {
                        ui.push_id(("ring", i), |ui| egui::Frame::group(ui.style()).show(ui, |ui| {
                            let mut gone = false;
                            forest_field(ui, &t("Preset"), "preset", &mut r.preset, cx, None, Some(&mut gone));
                            if gone { remove = Some(i); }
                            number(ui, t("Ring width m"), &mut r.width_m, 1.0..=200.0);
                            number(ui, t("Density per ha (0 = from the preset)"), &mut r.density_per_ha, 0.0..=5000.0);
                        }));
                    }
                    if let Some(i) = remove { g.rings.remove(i); }
                    if crate::theme::button(ui, format!("+ {}", t("Add ring"))).clicked() {
                        g.rings.push(dz_core::library::ForestRing { preset: cx.presets.first().cloned().unwrap_or_default(), ..Default::default() });
                    }
                });
            });
            group(ui, "skip", t("Keep free of trees"), false, |ui| {
                let mut remove = None;
                for (i, s) in g.skip_surfaces.iter_mut().enumerate() {
                    ui.push_id(("skip", i), |ui| ui.horizontal(|ui| {
                        crate::theme::surface_pick(ui, "layer", &mut s.0, None, &cx.layers, &cx.layer_pics, |_, n| n.to_string(), 120.0);
                        ui.add(egui::DragValue::new(&mut s.1).speed(0.5).range(0.0..=200.0).suffix(" m"));
                        if ui.small_button("✖").clicked() { remove = Some(i); }
                    }));
                }
                if let Some(i) = remove { g.skip_surfaces.remove(i); }
                if crate::theme::button(ui, format!("+ {}", t("Add surface"))).clicked() {
                    g.skip_surfaces.push((cx.layers.first().cloned().unwrap_or_default(), 10.0));
                }
                margin_field(ui, t("Roads"), &mut g.avoid_roads);
                margin_field(ui, t("Buildings"), &mut g.avoid_buildings);
            });
            if !cx.brush {
            let colours = if g.color_filter.is_some() { t("Only on satellite colours") + " ✔" } else { t("Only on satellite colours") };
            group(ui, "colours", colours, false, |ui| {
                let mut filtered = g.color_filter.is_some();
                if crate::theme::check(ui, &mut filtered, t("Only on satellite colours")).changed() {
                    g.color_filter = filtered.then(|| forest_core::preset::ColorFilter { samples: Vec::new(), tolerance: 60, invert: false });
                }
                if let Some(f) = &mut g.color_filter {
                    ui.horizontal_wrapped(|ui| {
                        let mut remove = None;
                        for (i, s) in f.samples.iter_mut().enumerate() {
                            let color = Color32::from_rgb(s.0[0], s.0[1], s.0[2]);
                            let (rect, r) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::click());
                            ui.painter().rect_filled(rect, 2.0, color);
                            if r.on_hover_text(t("Click removes this sample")).clicked() { remove = Some(i); }
                        }
                        if let Some(i) = remove { f.samples.remove(i); }
                    });
                    ui.add_enabled_ui(cx.has_satellite, |ui| {
                        if crate::theme::button(ui, t("Pick from the map")).on_hover_text(t("The next click in a view takes the satellite colour there.")).clicked() { sample = true; }
                    });
                    let mut tolerance = f.tolerance as f32;
                    number(ui, t("Tolerance"), &mut tolerance, 0.0..=255.0);
                    f.tolerance = tolerance as u32;
                    crate::theme::check(ui, &mut f.invert, t("Everywhere except these colours"));
                }
            });
            group(ui, "forest_project", t("DayZForests project"), false, |ui| {
                let p = &g.project;
                ui.weak(tf("{0} species, {1} areas, {2} zones in the project", &[&p.species.len().to_string(), &p.areas.len().to_string(), &p.zones.len().to_string()]));
                ui.horizontal_wrapped(|ui| {
                    if crate::theme::button(ui, t("Load DayZForests project...")).clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("DayZForests", &["json"]).pick_file() {
                            if let Some(p) = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<forest_core::preset::ForestProject>(&b).ok()) {
                                // The project's settings for its tree layer become those of the ground.
                                let png = &p.png_settings;
                                g.ground.stamp.size_m = png.dot_size_m as f32;
                                g.ground.stamp.randomize_size = png.randomize_size as f32;
                                g.ground.stamp.randomize_rotation = png.randomize_rotation;
                                g.ground.stamp.shape = match png.shape {
                                    forest_core::preset::PngShape::Circle => dz_core::maskmod::StampShape::Circle,
                                    forest_core::preset::PngShape::Square => dz_core::maskmod::StampShape::Square,
                                    forest_core::preset::PngShape::Diamond => dz_core::maskmod::StampShape::Diamond,
                                    forest_core::preset::PngShape::Blob => dz_core::maskmod::StampShape::Blob,
                                };
                                g.project = p;
                            }
                        }
                    }
                    if crate::theme::button(ui, t("Load zone presets...")).on_hover_text("zones.json, presets_user.json").clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("DayZForests", &["json"]).pick_file() {
                            if let Ok(l) = forest_core::user_presets::UserPresetLibrary::load(&f) { cx.loaded.borrow_mut().extend(l.presets.iter().cloned()); g.user_presets = l.presets; }
                        }
                    }
                });
            });
            }
        }
        GeneratorKind::SurfacePaint { rules, seed } => {
            if !cx.surface_layers.is_empty() {
                row(ui, &t("Biome preset"), |ui| {
                    egui::ComboBox::from_id_salt("surface_biome_pick")
                        .selected_text(t("Apply a biome..."))
                        .show_ui(ui, |ui| {
                            for (i, b) in dz_core::biomes::built_in_biomes().iter().enumerate() {
                                if ui.selectable_label(false, t(&b.name)).on_hover_text(t(&b.summary)).clicked() {
                                    cx.picked_biome.set(Some(i));
                                }
                            }
                        });
                });
            }
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U32(seed));
            let mut remove = None;
            ui.weak(t("Each rule paints its surface where the height and slope fit; later rules paint over earlier ones."));
            for (i, r) in rules.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    let name = cx.layers.get(r.layer).cloned().unwrap_or_default();
                    details_search::part(ui, &name, |ui| { egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            crate::theme::surface_pick(ui, "layer", &mut r.layer, None, &cx.layers, &cx.layer_pics, |k, _| k, 140.0);
                            if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() { remove = Some(i); }
                        });
                        range_row(ui, t("Height m"), &mut r.min_height, &mut r.max_height, -200.0..=9000.0, 1.0);
                        range_row(ui, t("Slope °"), &mut r.min_slope, &mut r.max_slope, 0.0..=90.0, 0.5);
                        number(ui, t("Blotch size m"), &mut r.noise_scale, 0.0..=2000.0);
                        number(ui, t("Coverage"), &mut r.coverage, 0.0..=1.0);
                        conditions_ui(ui, &mut r.conditions);
                    }); });
                });
            }
            if let Some(i) = remove { rules.remove(i); }
            if crate::theme::button(ui, format!("+ {}", t("Add rule"))).clicked() {
                rules.push(gen::PaintRule::default());
            }
        }
        GeneratorKind::Biomes(g) => biomes_ui::panel(ui, g, cx),
        GeneratorKind::Landform(g) => landform_ui::panel(ui, g, cx),
        GeneratorKind::Town(g) => town_ui::panel(ui, g, cx),
        GeneratorKind::Places(g) => places_ui::panel(ui, g, cx),
        GeneratorKind::Roads(g) => road_plan_ui::panel(ui, g, cx),
        GeneratorKind::Railways(g) => rail_plan_ui::panel(ui, g, cx),
        GeneratorKind::SummerCamp(g) => camp_ui::panel(ui, g, cx),
        GeneratorKind::Military(g) => military_ui::panel(ui, g, cx),
        GeneratorKind::Airfield(g) => airfield_ui::panel(ui, g, cx),
        GeneratorKind::Runway(g) => runway_ui::panel(ui, g, cx),
        GeneratorKind::Castle(g) => castle_ui::panel(ui, g, cx),
        GeneratorKind::SeaIce(g) => sea_ice_ui::panel(ui, g, cx),
        GeneratorKind::Settlement(s) => {
            details_search::item(ui, &[&t("Buildings"), &t("Models"), &t("Add selected model")], |ui| {
            ui.weak(t("Buildings"));
            let mut remove = None;
            let list = ui.vertical(|ui| {
                for (i, m) in s.buildings.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(m.rsplit('\\').next().unwrap_or(m));
                        if ui.small_button("✖").clicked() { remove = Some(i); }
                    });
                }
            }).response;
            crate::theme::drop_zone(&list, crate::theme::dragging_models(&list.ctx));
            let mut dropped = crate::theme::dropped_models(&list);
            dropped.extend(crate::theme::add_models_box(ui));
            for p in dropped { if !s.buildings.contains(&p) { s.buildings.push((*p).clone()); } }
            if let Some(i) = remove { s.buildings.remove(i); }
            if crate::theme::button(ui, format!("+ {}", t("Add selected model"))).clicked() {
                if let Some(m) = &cx.model { if !s.buildings.contains(m) { s.buildings.push(m.clone()); } }
            }
            });
            number(ui, t("Radius"), &mut s.radius, 40.0..=1500.0);
            crate::theme::slider_field(ui, &t("Streets"), crate::theme::ValueField::new(&mut s.streets, 1..=12));
            number(ui, t("Plot size"), &mut s.plot, 10.0..=80.0);
            number(ui, t("Distance from street"), &mut s.setback, 2.0..=40.0);
            number(ui, t("Max slope"), &mut s.max_slope, 2.0..=45.0);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut s.seed));
            crate::theme::check(ui, &mut s.flatten, t("Level the ground under buildings"));
            details_search::item(ui, &[&t("Buildings of the game")], |ui| {
            ui.label(t("Buildings of the game"));
            ui.horizontal_wrapped(|ui| {
                for style in gen::SettlementStyle::ALL {
                    if ui.small_button(t(style.name())).on_hover_text(t("Uses the game's buildings of this kind from the work drive instead of the list above.")).clicked() {
                        let found = gen::vanilla_buildings(&cx.work_drive, style);
                        if !found.is_empty() { s.buildings = found; }
                    }
                }
            });
            });
            group(ui, "yards", t("Yards and fences"), false, |ui| {
                number(ui, t("Yard round a building m"), &mut s.yard, 0.0..=30.0);
                layer_pick(ui, "yard_surface", t("Yard surface"), &mut s.yard_surface, &cx.layers, &cx.layer_pics);
                number(ui, t("Share of plots fenced"), &mut s.fence_share, 0.0..=1.0);
                ui.weak(t("Fence models"));
                models_list(ui, &mut s.fences, cx);
            });
        }
        GeneratorKind::Fence(g) => {
            preset_pick(ui, &mut g.preset, cx);
            if g.preset.is_none() { model_field(ui, t("Model"), &mut g.model, cx); }
            number(ui, t("Spacing"), &mut g.spacing, -30.0..=100.0);
            ui.weak(t("Gap between the pieces. 0 makes them touch, negative values overlap them."));
            number(ui, t("Turn"), &mut g.yaw_offset, -180.0..=180.0);
            crate::theme::check(ui, &mut g.random_rotation, t("Random rotation"));
            crate::theme::check(ui, &mut g.follow_slope, t("Follow the slope"));
            crate::theme::check(ui, &mut g.join_corners, t("Join the pieces at corners"));
            crate::theme::check(ui, &mut g.fill_with_shorter, t("End stretches with shorter pieces")).on_hover_text(t("Where whole pieces do not fit the end of a stretch, shorter ones fill it instead of all pieces being pushed over each other."));
            if g.fill_with_shorter {
                model_field(ui, t("Shorter piece"), &mut g.short_piece, cx);
                ui.weak(t("The other pieces of the preset and the same fence in other lengths from the game are used too."));
            }
            crate::theme::check(ui, &mut g.one_fence_on_shared_borders, t("One fence on shared borders")).on_hover_text(t("Where two outlines of this generator meet, or the line runs along an older fence generator, only one fence is laid there."));
            if g.join_corners && g.line.mode == dz_core::library::LineMode::Polyline {
                crate::theme::check(ui, &mut g.close_corners, t("Close the corners of thick walls")).on_hover_text(t("At each corner the pieces on both sides reach past it by half the thickness of the fence, so the outer edge of a thick wall closes. Where one end of the wall has a pillar, the pillar stands centred on the corner and the thinner end of the other piece runs into its middle."));
                if g.close_corners {
                    // What the generator read from the model, and the reach it works out of it.
                    let ends = gen::fence_ends(&cx.db, g);
                    if g.preset.is_none() && ends[0] > 0.0 {
                        ui.weak(tf("Pieces are {0} m thick where they start and {1} m where they end.", &[&format!("{:.2}", ends[0]), &format!("{:.2}", ends[1])]));
                    }
                    if crate::theme::check(ui, &mut g.corner_by_hand, t("Set the reach at corners by hand")).changed() && g.corner_by_hand {
                        g.corner_reach = gen::corner_reach(ends, std::f32::consts::FRAC_PI_2).map(|r| (r * 100.0).round() / 100.0);
                    }
                    if g.corner_by_hand {
                        number(ui, t("Piece before the corner"), &mut g.corner_reach[0], -2.0..=2.0);
                        number(ui, t("Piece after the corner"), &mut g.corner_reach[1], -2.0..=2.0);
                        ui.weak(t("Metres each piece reaches past the corner. Negative values stop it short of the corner."));
                    }
                }
                model_field(ui, t("Corner object"), &mut g.corner_model, cx);
                ui.weak(t("Stood on every corner of the line, such as a post or a corner piece of the same wall. The pieces stop at its sides."));
            }
            group(ui, "fence_ends", t("First and last object"), false, |ui| {
                model_field(ui, t("First object"), &mut g.start_model, cx);
                if !g.start_model.is_empty() { crate::theme::check(ui, &mut g.flip_start, t("Rotate the first object by 180°")); }
                model_field(ui, t("Last object"), &mut g.end_model, cx);
                if !g.end_model.is_empty() { crate::theme::check(ui, &mut g.flip_end, t("Rotate the last object by 180°")); }
                if !g.start_model.is_empty() || !g.end_model.is_empty() {
                    crate::theme::check(ui, &mut g.ends_inside, t("Inside the line, not beyond its ends")).on_hover_text(t("The first and last object lie between the end of the line and the fence instead of on the end point, and the fence is shorter by their length."));
                }
            });
            let openings = g.openings.len() + usize::from(g.road_gate.is_some());
            group(ui, "fence_openings", format!("{} ({openings})", t("Wickets, gates and gaps")), false, |ui| {
            ui.weak(t("Each leaves a gap in the fence with its own object, or two leaves of a gate."));
            ui.weak(t("A gap is left empty. A damaged stretch lays damaged pieces in place of the whole ones."));
            let mut drop = None;
            for (k, o) in g.openings.iter_mut().enumerate() {
                ui.push_id(("opening", k), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            opening_kind(ui, o, 64.0, true);
                            if cx.can_pick && ui.small_button(crate::icons::MAP_PIN).on_hover_text(t("Place it with a click on the fence")).clicked() { cx.pick.set(Some(k)); }
                            if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() { drop = Some(k); }
                        });
                        number(ui, t("Distance from the start m"), &mut o.at, 0.0..=5000.0);
                        opening_ui(ui, o, cx);
                    });
                });
            }
            if let Some(k) = drop { g.openings.remove(k); }
            ui.horizontal(|ui| {
                let at = g.openings.last().map_or(10.0, |o| o.at + 20.0);
                // A new one is placed on the fence with the next click, when the fence is on the map.
                if crate::theme::button(ui, format!("+ {}", t("Wicket"))).clicked() { g.openings.push(dz_core::library::FenceOpening { at, ..Default::default() }); if cx.can_pick { cx.pick.set(Some(g.openings.len() - 1)); } }
                if crate::theme::button(ui, format!("+ {}", t("Gate"))).clicked() { g.openings.push(dz_core::library::FenceOpening { at, gate: true, ..Default::default() }); if cx.can_pick { cx.pick.set(Some(g.openings.len() - 1)); } }
            });
            ui.horizontal(|ui| {
                let at = g.openings.last().map_or(10.0, |o| o.at + 20.0);
                use dz_core::library::OpeningKind;
                for (kind, name) in [(OpeningKind::Gap, t("Empty gap")), (OpeningKind::Damaged, t("Damaged stretch"))] {
                    if crate::theme::button(ui, format!("+ {name}")).clicked() {
                        g.openings.push(dz_core::library::FenceOpening { at, kind, ..Default::default() });
                        if cx.can_pick { cx.pick.set(Some(g.openings.len() - 1)); }
                    }
                }
            });
            let mut road_gate = g.road_gate.is_some();
            if crate::theme::check(ui, &mut road_gate, t("A gate where a road or track crosses the fence")).changed() {
                g.road_gate = road_gate.then(|| dz_core::library::FenceOpening { gate: true, width: 8.0, ..Default::default() });
            }
            if let Some(o) = &mut g.road_gate {
                ui.push_id("road_gate", |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        opening_kind(ui, o, 8.0, false);
                        opening_ui(ui, o, cx);
                    });
                });
            }
            let mut props = g.gate_object_share > 0.0;
            if crate::theme::check(ui, &mut props, t("Postboxes and bins at wickets and gates")).on_hover_text(t("Stood beside the wicket or gate, outside the fence and facing away from it.")).changed() {
                g.gate_object_share = if props { 1.0 } else { 0.0 };
            }
            if props {
                number(ui, t("Share"), &mut g.gate_object_share, 0.01..=1.0);
                crate::theme::check(ui, &mut g.gate_objects_inside, t("Inside the fence"));
                number(ui, t("Turn °"), &mut g.gate_object_turn, -180.0..=180.0);
                ui.weak(t("The game's postbox and bins face away from the fence by themselves. Turn models of your own that do not."));
                ui.push_id("gate_objects", |ui| objects_ui(ui, &mut g.gate_objects, cx));
            }
            });
            line_ui(ui, &mut g.line);
        }
        GeneratorKind::Area(g) => {
            objects_ui(ui, &mut g.objects, cx);
            match g.method {
                AreaMethod::HighDensity => {
                    number(ui, t("Per hectare"), &mut g.density, 1.0..=2000.0);
                    number(ui, t("Patches per hectare"), &mut g.fraction, 0.05..=50.0);
                    number(ui, t("Patch blending m"), &mut g.blend, 0.0..=100.0);
                }
                AreaMethod::LocalMaximum | AreaMethod::LocalMinimum => {
                    number(ui, t("Search radius"), &mut g.search_radius, 8.0..=300.0);
                }
                _ => number(ui, t("Clusters per hectare"), &mut g.cluster_density, 0.05..=100.0),
            }
            if g.method != AreaMethod::HighDensity {
                count_row(ui, t("Objects in a cluster"), &mut g.cluster_max, 1..=200);
                number(ui, t("Min radius"), &mut g.min_radius, 0.5..=100.0);
                number(ui, t("Max radius"), &mut g.max_radius, 0.5..=200.0);
                if g.max_radius < g.min_radius { g.max_radius = g.min_radius; }
            }
            if g.method == AreaMethod::LowDensityStrip { number(ui, t("Strip width"), &mut g.strip_width, 0.5..=60.0); }
            number(ui, t("Minimum distance"), &mut g.min_distance, 0.25..=60.0);
            number(ui, t("Max slope"), &mut g.max_slope, 0.0..=90.0);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Line(g) => {
            objects_ui(ui, &mut g.objects, cx);
            match g.method {
                LineMethod::Random => number(ui, t("Per hectare"), &mut g.density, 1.0..=2000.0),
                LineMethod::SparseCluster => {
                    number(ui, t("Clusters per hectare"), &mut g.cluster_density, 0.05..=200.0);
                    count_row(ui, t("Objects in a cluster"), &mut g.cluster_max, 1..=200);
                    number(ui, t("Min radius"), &mut g.min_radius, 0.5..=100.0);
                    number(ui, t("Max radius"), &mut g.max_radius, 0.5..=200.0);
                    if g.max_radius < g.min_radius { g.max_radius = g.min_radius; }
                }
                LineMethod::Nodes => number(ui, t("Chance per node %"), &mut g.probability, 0.0..=100.0),
            }
            if g.method != LineMethod::Nodes {
                number(ui, t("Nearest to the line"), &mut g.inner_distance, 0.0..=200.0);
                number(ui, t("Furthest from the line"), &mut g.max_distance, 0.0..=300.0);
                if g.max_distance < g.inner_distance { g.max_distance = g.inner_distance; }
            }
            if g.method != LineMethod::SparseCluster { number(ui, t("Turn"), &mut g.rotation, -180.0..=180.0); }
            number(ui, t("Minimum distance"), &mut g.min_distance, 0.25..=60.0);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
            line_ui(ui, &mut g.line);
        }
        GeneratorKind::PowerLine(g) => {
            row(ui, &t("Configuration"), |ui| {
                let files: Vec<PathBuf> = std::fs::read_dir(powerlines()).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml"))).collect()).unwrap_or_default();
                let mut chosen = None;
                egui::ComboBox::from_id_salt("power").selected_text(g.config.clone()).show_ui(ui, |ui| {
                    for p in &files {
                        let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        if ui.selectable_label(g.config == name, &name).clicked() { chosen = Some(p.clone()); }
                    }
                });
                if ui.small_button("…").on_hover_text(t("Terrain Processor configuration (XML)")).clicked() {
                    chosen = rfd::FileDialog::new().add_filter("XML", &["xml"]).pick_file();
                }
                if let Some(p) = chosen {
                    let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    if let Ok(text) = std::fs::read(&p) {
                        if let Ok(parsed) = parse_powerlines(&String::from_utf8_lossy(&text), &name) {
                            let (spacing, line) = (g.spacing, g.line);
                            *g = parsed;
                            (g.spacing, g.line) = (spacing, line);
                        }
                    }
                }
            });
            ui.weak(tf("{0} pole types, {1} wire types", &[&g.poles.len().to_string(), &g.wires.len().to_string()]));
            number(ui, t("Spacing"), &mut g.spacing, 0.0..=300.0);
            ui.weak(t("Spacing 0 uses the length of the wire model."));
            line_ui(ui, &mut g.line);
        }
        GeneratorKind::Scatter(s) => {
            preset_pick(ui, &mut s.preset, cx);
            if s.preset.is_none() { models_list(ui, &mut s.models, cx); }
            number(ui, t("Per hectare"), &mut s.density, 0.1..=600.0);
            number(ui, t("Minimum distance"), &mut s.min_distance, 0.5..=100.0);
            range_row(ui, t("Scale"), &mut s.scale_min, &mut s.scale_max, 0.1..=4.0, 0.01);
            range_row(ui, t("Slope °"), &mut s.min_slope, &mut s.max_slope, 0.0..=90.0, 0.5);
            range_row(ui, t("Height m"), &mut s.min_height, &mut s.max_height, -200.0..=9000.0, 1.0);
            crate::theme::check(ui, &mut s.align_to_slope, t("Align to slope"));
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut s.seed));
            crate::theme::fold(ui, "Only on surfaces", &t("Only on surfaces"), false, false, |ui| {
                for n in &cx.layers {
                    let mut on = s.layers.contains(n);
                    if crate::theme::check(ui, &mut on, n).changed() {
                        if on { s.layers.push(n.clone()); } else { s.layers.retain(|l| l != n); }
                    }
                }
            });
            conditions_ui(ui, &mut s.conditions);
        }
        GeneratorKind::River(g) if g.mesh => {
            crate::theme::check(ui, &mut g.mesh, t("Water mesh of its own"));
            river_fields(ui, "river", g, true, cx.hide_seed);
            group(ui, "river_find", t("Streams found on the terrain"), false, |ui| {
                ui.weak(t("On an area or the whole map the generator finds where water runs and lays a stream there. On a line it follows the line."));
                find_fields(ui, &mut g.find);
            });
            pond_shore_ui(ui, "river", &mut g.shore, cx, true, false);
            ui.weak(t("The water runs downhill and never rises. The models of the water are made for this river and packed into the map on Build."));
            line_ui(ui, &mut g.line);
        }
        GeneratorKind::River(g) => {
            crate::theme::check(ui, &mut g.mesh, t("Water mesh of its own"));
            number(ui, t("Width"), &mut g.width, 2.0..=120.0);
            crate::theme::check(ui, &mut g.modify_terrain, t("Modify the terrain"));
            ui.add_enabled_ui(g.modify_terrain, |ui| {
                number(ui, t("Depth"), &mut g.depth, 0.3..=20.0);
                number(ui, t("Blend"), &mut g.falloff, 0.0..=80.0);
            });
            model_field(ui, t("Water model"), &mut g.model, cx);
            number(ui, t("Overlap of the water models m"), &mut g.join_offset, -6.0..=12.0);
            number(ui, t("Water height m"), &mut g.water_offset, -5.0..=5.0);
            crate::theme::check(ui, &mut g.reverse_flow, t("Current runs the other way"));
            ui.weak(t("The river runs from the first point of the line to the last."));
            ui.weak(t("Bends of the same family are used where the line turns. The bed and its blend stay within the width of the water."));
            line_ui(ui, &mut g.line);
        }
        GeneratorKind::LineTerrain(g) => {
            crate::panels::grading_ui(ui, &mut g.grading, &mut g.width, &mut g.falloff, false);
            line_ui(ui, &mut g.line);
        }
        GeneratorKind::Pond(g) => {
            row(ui, &t("Water style"), |ui| {
                egui::ComboBox::from_id_salt("pond_style").selected_text(t(g.style.name())).show_ui(ui, |ui| {
                    for s in dz_core::ponds::PondStyle::ALL {
                        ui.selectable_value(&mut g.style, s, t(s.name()));
                    }
                });
            });
            crate::theme::check(ui, &mut g.fixed, t("Fixed water level"));
            if g.fixed {
                number(ui, t("Water level m"), &mut g.level, -200.0..=2000.0);
            } else {
                ui.weak(t("The water stands at the lowest ground around the shape."));
            }
            number(ui, t("Water height m"), &mut g.offset, -20.0..=20.0);
            crate::theme::check(ui, &mut g.modify_terrain, t("Modify the terrain"));
            ui.add_enabled_ui(g.modify_terrain, |ui| {
                number(ui, t("Depth"), &mut g.depth, 0.3..=30.0);
                number(ui, t("Blend"), &mut g.blend, 0.0..=80.0);
                number(ui, t("Bank width m"), &mut g.bank, 0.0..=100.0);
            });
            ui.weak(t("Generates a custom water mesh fitted to each polygon."));
            pond_shore_ui(ui, "pond", &mut g.shore, cx, true, false);
        }
        GeneratorKind::Dam(g) => {
            ui.weak(t("Draw the dam as a line across a valley, from one side to the other. The valley behind it fills with water up to a little under its top."));
            row(ui, &t("Type"), |ui| {
                egui::ComboBox::from_id_salt("dam_kind").selected_text(t(g.kind.name())).show_ui(ui, |ui| {
                    for k in dz_core::dams::DamKind::ALL {
                        ui.selectable_value(&mut g.kind, k, t(k.name()));
                    }
                });
            });
            use dz_core::dams::DamKind;
            match g.kind {
                DamKind::Earth => {}
                DamKind::Stone => { ui.weak(t("The stone weir of the game, in 40 m pieces at the height of the top. Earth is filled in under it where the valley is deeper than the weir.")); }
                DamKind::Concrete => { ui.weak(t("The concrete dam of the game, in 20 m pieces at the height of the top, with more pieces under them down to the ground.")); }
                DamKind::Hydro => { ui.weak(t("A concrete dam made as models of its own: an upright face to the water, a sloped face below, a road on the top and a spillway where the river goes through.")); }
            }
            crate::theme::check(ui, &mut g.fixed, t("Set the height of the top"));
            if g.fixed {
                number(ui, t("Top of the dam m"), &mut g.crest, -200.0..=2000.0);
            } else {
                ui.weak(t("The top is as high as the lower end of the line."));
            }
            number(ui, t("Water under the top m"), &mut g.freeboard, 0.0..=30.0);
            let kirov = g.kind == DamKind::Hydro && g.hydro.body == dz_core::hydro_dam::DamBody::Kirov;
            if g.kind == DamKind::Hydro && dz_core::hydro_dam::DamBody::ALL.len() > 1 {
                row(ui, &t("Body"), |ui| {
                    egui::ComboBox::from_id_salt("dam_body").selected_text(t(g.hydro.body.name())).show_ui(ui, |ui| {
                        for k in dz_core::hydro_dam::DamBody::ALL {
                            ui.selectable_value(&mut g.hydro.body, k, t(k.name()));
                        }
                    });
                });
            }
            if kirov {
                ui.weak(t("The buttress dam of Takistan, 70 m high, in bays of 49 m with its spillway at the river. In a shallower valley its lower part stays under the ground."));
                ui.weak(t("Its pieces come with the game in its nasdara folder, apart from the base game, like the buildings of Sakhal. Its power house (KirovDam_PowerPlant) and penstocks are there too, to place by hand."));
            }
            if g.kind == DamKind::Earth || g.kind == DamKind::Hydro && !kirov {
                number(ui, t("Width of the top m"), &mut g.crest_width, 2.0..=40.0);
            }
            if g.kind == DamKind::Hydro && !kirov {
                number(ui, t("Spillway width m"), &mut g.hydro.spillway, 0.0..=120.0);
                number(ui, t("Lower face out per metre of height"), &mut g.hydro.batter, 0.2..=2.0);
            }
            if matches!(g.kind, DamKind::Earth | DamKind::Stone) {
                number(ui, t("Slope of the faces °"), &mut g.slope, 10.0..=45.0);
            }
            crate::theme::check(ui, &mut g.flip, t("Water on the other side")).on_hover_text(t("The water is held up the valley, where the ground is higher. Tick it for the other side of the line."));
            if matches!(g.kind, DamKind::Earth | DamKind::Concrete) { crate::theme::check(ui, &mut g.outlet, t("Floodgate where the river goes through")).on_hover_text(t("The floodgate of the game stands in the top of the dam where a river crosses it, or else at the lowest point of the valley. A river ends in the water and starts again at the foot of the dam.")); }
            number(ui, t("Most water ha"), &mut g.most_area, 1.0..=20000.0);
            row(ui, &t("Water style"), |ui| {
                egui::ComboBox::from_id_salt("dam_style").selected_text(t(g.style.name())).show_ui(ui, |ui| {
                    for s in dz_core::ponds::PondStyle::ALL {
                        ui.selectable_value(&mut g.style, s, t(s.name()));
                    }
                });
            });
            line_ui(ui, &mut g.line);
            pond_shore_ui(ui, "dam", &mut g.shore, cx, true, cx.hide_seed);
        }
        GeneratorKind::Lakes(g) => {
            ui.weak(t("Finds the hollows of the ground that water cannot run out of and fills them with lakes. Without a shape it works on the whole map."));
            crate::theme::check(ui, &mut g.from_biomes, t("Water look from biomes")).on_hover_text(t("When a Biomes generator is in the project, each lake takes the water look of the biome at its centre (for example ice in cold biomes). Otherwise the style below is used."));
            row(ui, &t("Water style"), |ui| {
                egui::ComboBox::from_id_salt("lakes_style").selected_text(t(g.style.name())).show_ui(ui, |ui| {
                    for s in dz_core::ponds::PondStyle::ALL {
                        ui.selectable_value(&mut g.style, s, t(s.name()));
                    }
                });
            });
            number(ui, t("How full"), &mut g.fill, 0.0..=1.0);
            ui.weak(t("1 fills a hollow up to where it would spill over; less keeps the water lower, off its rim."));
            number(ui, t("Water height m"), &mut g.offset, -20.0..=20.0);
            number(ui, t("Least depth m"), &mut g.min_depth, 0.1..=50.0);
            number(ui, t("Smallest lake ha"), &mut g.min_ha, 0.01..=100.0);
            number(ui, t("Largest hollow ha"), &mut g.max_ha, 1.0..=20000.0);
            row(ui, &t("Most lakes"), |ui| { ui.add(egui::DragValue::new(&mut g.most).range(1..=2000)); });
            number(ui, t("Keep from roads m"), &mut g.road_gap, 0.0..=100.0);
            ui.weak(t("The realistic terrain generator fills every hollow, so streams reach the sea. Tick Keep lakes in it to leave them for this generator."));
            pond_shore_ui(ui, "lakes", &mut g.shore, cx, true, cx.hide_seed);
        }
        GeneratorKind::Remove(g) => {
            ui.strong(t("What to remove"));
            crate::theme::check(ui, &mut g.trees, t("Trees"));
            crate::theme::check(ui, &mut g.bushes, t("Bushes"));
            crate::theme::check(ui, &mut g.rocks, t("Rocks"));
            crate::theme::check(ui, &mut g.buildings, t("Buildings and structures"));
            crate::theme::check(ui, &mut g.other, t("Other objects"));
            row(ui, &t("Only these names"), |ui| { ui.text_edit_singleline(&mut g.names); });
            ui.weak(t("Parts of model names, separated by commas. When filled in, they replace the categories above."));
            row(ui, &t("Always keep"), |ui| { ui.text_edit_singleline(&mut g.keep); });
            number(ui, t("Margin m"), &mut g.margin, 0.0..=500.0);
            ui.weak(t("How far beyond a polygon, or to each side of a line."));
            number(ui, t("Part removed"), &mut g.share, 0.0..=1.0);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U32(&mut g.seed));
            ui.weak(t("Objects of roads and generators stay. Running again or deleting this generator with its objects brings the removed ones back."));
        }
        GeneratorKind::Terrain(g) => {
            row(ui, &t("Type"), |ui| {
                egui::ComboBox::from_id_salt("kind").selected_text(t(g.kind.name())).show_ui(ui, |ui| {
                    for k in gen::TerrainKind::ALL { ui.selectable_value(&mut g.kind, k, t(k.name())); }
                });
            });
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
            number(ui, t("Base height"), &mut g.base, 0.0..=800.0);
            number(ui, t("Height range"), &mut g.amplitude, 1.0..=1500.0);
            number(ui, t("Feature size"), &mut g.feature, 100.0..=15000.0);
            crate::theme::slider_field(ui, &t("Detail"), crate::theme::ValueField::new(&mut g.octaves, 1..=12));
            number(ui, t("Roughness"), &mut g.roughness, 0.2..=0.8);
            number(ui, t("Warp"), &mut g.warp, 0.0..=2000.0);
            number(ui, t("Worn slopes"), &mut g.erosion, 0.0..=1.5);
            number(ui, t("Blend"), &mut g.blend, 0.0..=1.0);
            number(ui, t("Edge blend in a shape"), &mut g.edge, 0.0..=1000.0);
        }
        GeneratorKind::Erosion(e) => {
            crate::theme::slider_field(ui, &t("Droplets"), crate::theme::ValueField::new(&mut e.droplets, 10_000..=4_000_000).logarithmic(true));
            number(ui, t("Erosion rate"), &mut e.erode, 0.05..=0.9);
            number(ui, t("Deposition"), &mut e.deposit, 0.05..=0.9);
        }
        GeneratorKind::ThermalErosion { iterations, talus } => {
            crate::theme::slider_field(ui, &t("Passes"), crate::theme::ValueField::new(iterations, 1..=200));
            number(ui, t("Slope limit"), talus, 10.0..=70.0);
        }
        GeneratorKind::Terraces { step, sharpness } => {
            number(ui, t("Step height"), step, 1.0..=80.0);
            number(ui, t("Sharpness"), sharpness, 0.0..=1.0);
        }
        GeneratorKind::Coast(g) => {
            ui.weak(t("Beaches by the water, sand on the shallow sea floor, rock on steep shores, and stones along the water. Works on the whole map or inside polygons."));
            layer_pick(ui, "coast_sand", t("Beach surface"), &mut g.sand, &cx.layers, &cx.layer_pics);
            layer_pick(ui, "coast_rock", t("Rocky shore surface"), &mut g.rock, &cx.layers, &cx.layer_pics);
            number(ui, t("Beach width m"), &mut g.width, 4.0..=120.0);
            number(ui, t("Beach up to m above the sea"), &mut g.max_height, 0.5..=20.0);
            number(ui, t("Rock on shores steeper than °"), &mut g.cliff_slope, 10.0..=70.0);
            number(ui, t("Ragged edges m"), &mut g.edge_noise, 0.0..=40.0);
            crate::theme::check(ui, &mut g.shape, t("Lay the beaches to a gentle slope"));
            if g.shape { number(ui, t("Beach slope °"), &mut g.beach_slope, 1.0..=15.0); }
            group(ui, "coast_stones", t("Stones along the water"), false, |ui| {
                number(ui, t("Per hectare"), &mut g.density, 0.0..=80.0);
                objects_ui(ui, &mut g.objects, cx);
            });
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Cliffs(g) => {
            ui.weak(t("Rocks on steep slopes, facing down the slope and sunk into it, with a rock surface under them."));
            number(ui, t("Slopes steeper than °"), &mut g.min_slope, 15.0..=75.0);
            number(ui, t("Per hectare"), &mut g.density, 0.5..=200.0);
            number(ui, t("Minimum distance"), &mut g.min_distance, 1.0..=60.0);
            number(ui, t("Sunk into the slope"), &mut g.sink, 0.0..=1.0);
            number(ui, t("Follow the slope"), &mut g.slope_align, 0.0..=1.0);
            number(ui, t("Random tilt ±°"), &mut g.random_tilt, 0.0..=30.0);
            layer_pick(ui, "cliff_surface", t("Surface"), &mut g.surface, &cx.layers, &cx.layer_pics);
            objects_ui(ui, &mut g.objects, cx);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Fields(g) => {
            ui.weak(t("Cuts polygons into fields with balks between them, paints them into the surface mask and the satellite image, and lays hay bales along them."));
            let hinted = |ui: &mut egui::Ui, label: String, v: &mut f32, range: std::ops::RangeInclusive<f32>, hint: String| {
                crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, range)).on_hover_text(hint);
            };
            group(ui, "field_parts", t("What to make"), true, |ui| {
                crate::theme::check(ui, &mut g.mask, t("Surface mask"));
                if g.mask {
                    ui.indent("field_multi_surface", |ui| {
                        crate::theme::check(ui, &mut g.multi_surface, t("Multi surface (follow satellite lines)"))
                            .on_hover_text(t("Paints the other chosen strip surfaces along the lighter and darker lines made by the satellite generator."));
                        if g.multi_surface {
                            hinted(ui, t("Line surface share"), &mut g.multi_surface_amount, 0.0..=1.0, t("How much of each field uses the extra surfaces along the lines."));
                            hinted(ui, t("Spray edges"), &mut g.multi_surface_spray, 0.0..=1.0, t("Breaks up the edges of the line bands into scattered patches, like a spray."));
                        }
                    });
                }
                crate::theme::check(ui, &mut g.satellite, t("Satellite image")).on_hover_text(t("Paints the fields as the satellite image of Chernarus shows them, with their rows, hedges and tracks. The project needs a satellite image."));
            });
            details_search::item(ui, &[&t("Ready layouts")], |ui| {
                ui.label(t("Ready layouts"));
                ui.horizontal_wrapped(|ui| {
                    for (i, n) in dz_core::landscape::FIELD_STYLES.iter().enumerate() {
                        if ui.small_button(t(n)).clicked() { g.set_style(i); }
                    }
                });
            });
            group(ui, "field_size", t("Number and size"), true, |ui| {
                row(ui, &t("Number of fields"), |ui| { ui.add(egui::DragValue::new(&mut g.count).range(0..=2000)).on_hover_text(t("About how many fields each polygon is cut into; the sizes below then only give their shape. 0 goes by the sizes.")); });
                hinted(ui, t("Share of fields made"), &mut g.amount, 0.0..=1.0, t("1 makes all of them; less leaves some of the ground between them as it is."));
                range_row(ui, t("Strip width m"), &mut g.min_width, &mut g.max_width, 4.0..=1000.0, 0.5);
                range_row(ui, t("Field length m"), &mut g.min_length, &mut g.max_length, 0.0..=2000.0, 1.0);
                ui.weak(t("Strips are cut across into fields of this length. 0 leaves them whole."));
                number(ui, t("Balk width m"), &mut g.balk_width, 0.0..=12.0);
                hinted(ui, t("Steepest slope °"), &mut g.max_slope, 0.0..=45.0, t("Fields on steeper ground are left out. 0 makes them everywhere."));
            });
            group(ui, "field_shape", t("Direction and shape"), true, |ui| {
                let mut way = if g.angle.is_some() { 2 } else { g.contour as usize };
                row(ui, &t("Strips run"), |ui| {
                    let ways = [
                        (t("Longest side"), t("Along the longest side of each polygon.")),
                        (t("Contours"), t("Across the slope of each polygon, as fields on hills lie. On flat ground along the longest side.")),
                        (t("Fixed"), t("In one direction in every polygon.")),
                    ];
                    let before = way;
                    egui::ComboBox::from_id_salt("field_way").selected_text(&ways[way].0).show_ui(ui, |ui| {
                        for (i, (n, hint)) in ways.iter().enumerate() { ui.selectable_value(&mut way, i, n).on_hover_text(hint); }
                    });
                    if way != before {
                        g.contour = way == 1;
                        g.angle = (way == 2).then(|| g.angle.unwrap_or(0.0));
                    }
                });
                if let Some(a) = &mut g.angle { number(ui, t("Direction °"), a, 0.0..=180.0); }
                hinted(ui, t("Bend"), &mut g.bend, -1.0..=1.0, t("The strips curve to one side or the other. 0 is straight."));
                hinted(ui, t("Uneven borders"), &mut g.uneven, 0.0..=1.0, t("How much the borders wander, as those of old fields do."));
                hinted(ui, t("Slant of the ends °"), &mut g.slant, -60.0..=60.0, t("How far the short sides of the fields lean."));
            });
            if g.satellite {
                group(ui, "field_satellite", t("Satellite"), true, |ui| {
                    row(ui, &t("Crops"), |ui| {
                        use dz_core::satgen::FieldLook as Look;
                        let all = [(Look::Surface, t("By the surface")), (Look::Mixed, t("Mixed")), (Look::Green, t("Green")), (Look::Ripe, t("Ripe")), (Look::Mown, t("Mown")), (Look::Ploughed, t("Ploughed"))];
                        let now = all.iter().find(|a| a.0 == g.look).map(|a| a.1.clone()).unwrap_or_default();
                        egui::ComboBox::from_id_salt("field_look").selected_text(now).show_ui(ui, |ui| {
                            for (l, n) in all { ui.selectable_value(&mut g.look, l, n); }
                        });
                    });
                    hinted(ui, t("Rows"), &mut g.rows, 0.0..=2.0, t("How strongly the marks of mowing and ploughing show."));
                    hinted(ui, t("Worked across"), &mut g.turned, 0.0..=1.0, t("Share of the fields whose rows run across the strip."));
                    hinted(ui, t("Difference between fields"), &mut g.variety, 0.0..=4.0, t("How much lighter or darker one field is than another."));
                    hinted(ui, t("Borders with a hedge"), &mut g.hedges, 0.0..=1.0, t("Share of the borders. Hedges are drawn on the satellite only."));
                    hinted(ui, t("Borders with a track"), &mut g.tracks, 0.0..=1.0, t("Share of the borders. Tracks are drawn on the satellite only."));
                    hinted(ui, t("Brightness"), &mut g.brightness, 0.3..=4.0, t("1 is as dark as the satellite of Chernarus. Use about 2 on a satellite painted with Colours or Textures."));
                    crate::satellite::edge_fields(ui, &mut g.edge);
                });
            }
            group(ui, "field_surfaces", t("Surfaces of the strips"), false, |ui| {
                for n in &cx.layers {
                    let mut on = g.surfaces.contains(n);
                    if crate::theme::check(ui, &mut on, n).changed() {
                        if on { g.surfaces.push(n.clone()); } else { g.surfaces.retain(|l| l != n); }
                    }
                }
                if g.surfaces.is_empty() { ui.weak(t("None chosen: layers named like fields are used.")); }
                layer_pick(ui, "field_balk", t("Balk surface"), &mut g.balk, &cx.layers, &cx.layer_pics);
            });
            group(ui, "hay_bales", t("Hay bales"), false, |ui| {
                number(ui, t("Per hectare"), &mut g.density, 0.0..=20.0);
                objects_ui(ui, &mut g.objects, cx);
            });
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Roadside(g) => {
            ui.weak(t("A verge along roads and lines, bushes beyond it, and now and then a sign. Drop it on a road or a line."));
            layer_pick(ui, "verge_surface", t("Verge surface"), &mut g.verge, &cx.layers, &cx.layer_pics);
            number(ui, t("Verge from the middle of the road m"), &mut g.offset, 1.0..=40.0);
            number(ui, t("Verge width m"), &mut g.verge_width, 0.5..=20.0);
            crate::theme::check(ui, &mut g.both_sides, t("Both sides"));
            group(ui, "roadside_plants", t("Bushes and trees"), false, |ui| {
                number(ui, t("Per 100 m"), &mut g.plant_density, 0.0..=60.0);
                number(ui, t("Band width m"), &mut g.plant_band, 0.5..=60.0);
                objects_ui(ui, &mut g.plants, cx);
            });
            group(ui, "roadside_signs", t("Signs"), false, |ui| {
                number(ui, t("One every m (0 = none)"), &mut g.sign_spacing, 0.0..=3000.0);
                objects_ui(ui, &mut g.signs, cx);
            });
            group(ui, "roadside_posts", t("Posts in a row"), false, |ui| {
                ui.weak(t("Telegraph poles, lamps: on the right of the line, turned towards it."));
                number(ui, t("One every m (0 = none)"), &mut g.post_spacing, 0.0..=500.0);
                number(ui, t("From the middle m"), &mut g.post_offset, 0.0..=60.0);
                number(ui, t("Turn °"), &mut g.post_turn, -180.0..=180.0);
                objects_ui(ui, &mut g.posts, cx);
            });
            group(ui, "roadside_stops", t("Stops and stations"), false, |ui| {
                ui.weak(t("A building beside the line, its front towards it, with a platform laid along the line."));
                number(ui, t("One every m (0 = none)"), &mut g.stop_spacing, 0.0..=20000.0);
                number(ui, t("From the middle m"), &mut g.stop_offset, 0.0..=80.0);
                number(ui, t("Turn °"), &mut g.stop_turn, -180.0..=180.0);
                objects_ui(ui, &mut g.stops, cx);
                ui.weak(t("Platform pieces"));
                models_list(ui, &mut g.platform, cx);
                number(ui, t("Platform from the middle m"), &mut g.platform_offset, 0.0..=40.0);
                number(ui, t("Platform length m"), &mut g.platform_length, 0.0..=400.0);
            });
            follow_row(ui, &mut g.follow);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Orchard(g) => {
            ui.weak(t("Regular rows of fruit trees or vineyard trellises inside polygons, with optional ground surface."));
            number(ui, t("Row spacing m"), &mut g.row_spacing, 1.0..=50.0);
            number(ui, t("Plant spacing m"), &mut g.plant_spacing, 1.0..=50.0);
            let mut fixed = g.angle.is_some();
            crate::theme::check(ui, &mut fixed, t("Rows in one direction")).on_hover_text(t("Off: rows follow the longest side of each polygon."));
            match (fixed, g.angle) {
                (true, None) => g.angle = Some(0.0),
                (false, Some(_)) => g.angle = None,
                _ => {}
            }
            if let Some(a) = &mut g.angle { number(ui, t("Direction °"), a, 0.0..=180.0); }
            number(ui, t("Position jitter m"), &mut g.jitter, 0.0..=4.0);
            number(ui, t("Missing share"), &mut g.missing, 0.0..=0.8);
            number(ui, t("Edge margin m"), &mut g.margin, 0.0..=20.0);
            crate::theme::check(ui, &mut g.align_to_row, t("Align to row direction"));
            if g.align_to_row {
                number(ui, t("Turn °"), &mut g.yaw_offset, -180.0..=180.0);
            }
            layer_pick(ui, "orchard_surface", t("Ground surface"), &mut g.surface, &cx.layers, &cx.layer_pics);
            group(ui, "orchard_objects", t("Trees or vines"), false, |ui| {
                objects_ui(ui, &mut g.objects, cx);
            });
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::TreeAlley(g) => {
            use dz_core::landscape::AlleySide;
            ui.weak(t("Rows of trees along one or both sides of a road or line. Drop it on a road, a line, or the map."));
            row(ui, &t("Sides"), |ui| {
                let label = |s: AlleySide| match s {
                    AlleySide::Both => t("Both sides"),
                    AlleySide::Left => t("Left side only"),
                    AlleySide::Right => t("Right side only"),
                };
                egui::ComboBox::from_id_salt("alley_sides")
                    .selected_text(label(g.sides))
                    .show_ui(ui, |ui| {
                        for s in [AlleySide::Both, AlleySide::Left, AlleySide::Right] {
                            ui.selectable_value(&mut g.sides, s, label(s));
                        }
                    });
            });
            if g.sides == AlleySide::Both {
                crate::theme::check(ui, &mut g.stagger, t("Stagger opposite side"));
            }
            number(ui, t("From the middle m"), &mut g.offset, 1.5..=40.0);
            number(ui, t("Spacing m"), &mut g.spacing, 2.0..=80.0);
            number(ui, t("Position jitter m"), &mut g.jitter, 0.0..=4.0);
            number(ui, t("Missing share"), &mut g.missing, 0.0..=0.8);
            group(ui, "alley_objects", t("Trees"), false, |ui| {
                objects_ui(ui, &mut g.objects, cx);
            });
            follow_row(ui, &mut g.follow);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Wetland(g) => {
            ui.weak(t("Paints mud, peat or moss in wet hollows or polygons, and plants clumped reedbeds, swamp willows and fallen logs."));
            layer_pick(ui, "wetland_surface", t("Wetland surface"), &mut g.surface, &cx.layers, &cx.layer_pics);
            crate::theme::check(ui, &mut g.use_wetness, t("Follow terrain wetness")).on_hover_text(t("On: only in damp hollows. Off: fills the whole polygon up to the max slope."));
            if g.use_wetness {
                number(ui, t("Min wetness"), &mut g.min_wetness, 0.0..=1.0);
                number(ui, t("Min hollow m"), &mut g.min_hollow, -10.0..=15.0);
                number(ui, t("Ragged edge m"), &mut g.edge_noise, 0.0..=60.0);
            }
            number(ui, t("Max slope °"), &mut g.max_slope, 1.0..=45.0);
            group(ui, "wetland_reeds", t("Reeds and marsh shrubs"), false, |ui| {
                number(ui, t("Per hectare"), &mut g.reed_density, 0.0..=1200.0);
                objects_ui(ui, &mut g.reeds, cx);
            });
            group(ui, "wetland_trees", t("Willows and marsh trees"), false, |ui| {
                number(ui, t("Per hectare"), &mut g.tree_density, 0.0..=300.0);
                objects_ui(ui, &mut g.trees, cx);
            });
            group(ui, "wetland_logs", t("Fallen logs"), false, |ui| {
                number(ui, t("Per hectare"), &mut g.log_density, 0.0..=200.0);
                objects_ui(ui, &mut g.logs, cx);
            });
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Roadblock(g) => {
            use dz_core::dressing::RoadblockStyle;
            ui.weak(t("Places military checkpoints or civilian roadblocks aligned to the road. Drop it on a road, a line, or the map."));
            row(ui, &t("Style"), |ui| {
                let label = |s: RoadblockStyle| match s {
                    RoadblockStyle::Military => t("Military"),
                    RoadblockStyle::Civilian => t("Civilian"),
                    RoadblockStyle::Mixed => t("Mixed"),
                };
                egui::ComboBox::from_id_salt("roadblock_style")
                    .selected_text(label(g.style))
                    .show_ui(ui, |ui| {
                        for s in [RoadblockStyle::Military, RoadblockStyle::Civilian, RoadblockStyle::Mixed] {
                            ui.selectable_value(&mut g.style, s, label(s));
                        }
                    });
            });
            number(ui, t("One every m (0 = middle)"), &mut g.spacing, 0.0..=5000.0);
            number(ui, t("Half the road width m"), &mut g.road_half, 2.0..=12.0);
            if g.style != RoadblockStyle::Civilian {
                crate::theme::check(ui, &mut g.add_booth, t("Guard booth"));
            }
            crate::theme::check(ui, &mut g.add_wire, t("Barbed wire and hedgehogs"));
            crate::theme::check(ui, &mut g.add_wrecks, t("Abandoned vehicles"));
            follow_row(ui, &mut g.follow);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::GridArea(g) => {
            ui.weak(t("Fills polygons with a grid and aisles (cemetery, parking lot, container yard), with jitter and clustered gaps so it looks natural."));
            ui.horizontal_wrapped(|ui| {
                if crate::theme::button(ui, t("Cemetery")).clicked() { *g = dz_core::landscape::GridAreaGen::cemetery(); }
                if crate::theme::button(ui, t("Parking lot")).clicked() { *g = dz_core::landscape::GridAreaGen::parking(); }
                if crate::theme::button(ui, t("Container yard")).clicked() { *g = dz_core::landscape::GridAreaGen::containers(); }
            });
            number(ui, t("Row spacing m"), &mut g.row_spacing, 1.0..=40.0);
            number(ui, t("Column spacing m"), &mut g.col_spacing, 1.0..=40.0);
            crate::theme::slider_field(ui, &t("Aisle every N rows"), crate::theme::ValueField::new(&mut g.aisle_every, 0..=20));
            if g.aisle_every > 0 {
                number(ui, t("Aisle extra width m"), &mut g.aisle_width, 0.0..=25.0);
            }
            let mut fixed = g.angle.is_some();
            crate::theme::check(ui, &mut fixed, t("Rows in one direction")).on_hover_text(t("Off: rows follow the longest side of each polygon."));
            match (fixed, g.angle) {
                (true, None) => g.angle = Some(0.0),
                (false, Some(_)) => g.angle = None,
                _ => {}
            }
            if let Some(a) = &mut g.angle { number(ui, t("Direction °"), a, 0.0..=180.0); }
            number(ui, t("Turn °"), &mut g.yaw_offset, -180.0..=180.0);
            number(ui, t("Position jitter m"), &mut g.jitter, 0.0..=3.0);
            number(ui, t("Rotation jitter °"), &mut g.yaw_jitter, 0.0..=45.0);
            crate::theme::check(ui, &mut g.allow_flip, t("Flip some by 180°"));
            number(ui, t("Missing share"), &mut g.missing, 0.0..=0.95);
            number(ui, t("Clustered gaps"), &mut g.cluster_noise, 0.0..=1.0);
            ui.weak(t("Higher values group empty slots into natural open patches."));
            number(ui, t("Edge margin m"), &mut g.margin, 0.0..=20.0);
            layer_pick(ui, "grid_surface", t("Ground surface"), &mut g.surface, &cx.layers, &cx.layer_pics);
            group(ui, "grid_objects", t("Objects"), false, |ui| {
                objects_ui(ui, &mut g.objects, cx);
            });
            group(ui, "grid_aisle_objects", t("Aisle props"), false, |ui| {
                number(ui, t("Spacing m"), &mut g.aisle_spacing, 0.0..=120.0);
                objects_ui(ui, &mut g.aisle_objects, cx);
            });
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Trench(g) => {
            ui.weak(t("Carves a zigzag trench along a line, paints dirt, and adds sandbags, timbers and barbed wire."));
            number(ui, t("Width m"), &mut g.width, 1.0..=8.0);
            number(ui, t("Depth m"), &mut g.depth, 0.3..=4.0);
            number(ui, t("Blend m"), &mut g.falloff, 0.5..=10.0);
            number(ui, t("Zigzag length m"), &mut g.zigzag_length, 0.0..=40.0);
            number(ui, t("Zigzag swing m"), &mut g.zigzag_amplitude, 0.0..=12.0);
            crate::theme::check(ui, &mut g.parapet_sandbags, t("Parapet sandbags"));
            crate::theme::check(ui, &mut g.add_wire, t("Barbed wire in front"));
            if g.add_wire {
                number(ui, t("Wire distance m"), &mut g.wire_offset, 1.5..=25.0);
            }
            crate::theme::check(ui, &mut g.add_timbers, t("Timbers and crates"));
            layer_pick(ui, "trench_surface", t("Ground surface"), &mut g.surface, &cx.layers, &cx.layer_pics);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Trail(g) => {
            use dz_core::landscape::TrailColor;
            ui.weak(t("Paints a narrow forest footpath along a line or road, clears vegetation from the corridor, and places trail markers and benches."));
            line_ui(ui, &mut g.line);
            number(ui, t("Path width m"), &mut g.width, 0.8..=10.0);
            number(ui, t("Ragged edge m"), &mut g.edge_noise, 0.0..=4.0);
            layer_pick(ui, "trail_surface", t("Ground surface"), &mut g.surface, &cx.layers, &cx.layer_pics);
            crate::theme::check(ui, &mut g.clear_corridor, t("Clear vegetation"));
            if g.clear_corridor {
                number(ui, t("Clear half-width m"), &mut g.clear_width, 0.5..=12.0);
            }
            row(ui, &t("Trail colour"), |ui| {
                let label = |c: TrailColor| match c {
                    TrailColor::Red => t("Red"),
                    TrailColor::Blue => t("Blue"),
                    TrailColor::Green => t("Green"),
                    TrailColor::Yellow => t("Yellow"),
                };
                egui::ComboBox::from_id_salt("trail_color")
                    .selected_text(label(g.marker_color))
                    .show_ui(ui, |ui| {
                        for c in [TrailColor::Red, TrailColor::Blue, TrailColor::Green, TrailColor::Yellow] {
                            ui.selectable_value(&mut g.marker_color, c, label(c));
                        }
                    });
            });
            number(ui, t("Marker every m"), &mut g.marker_spacing, 0.0..=1000.0);
            number(ui, t("Bench every m"), &mut g.bench_spacing, 0.0..=2000.0);
            crate::theme::check(ui, &mut g.add_map_board, t("Start map board"));
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::BendLine(g) => {
            use dz_core::landscape::BendSide;
            ui.weak(t("Places objects along curved sections of a road or line only (for example guardrails on bends). Drop it on a road, a line, or the map."));
            preset_pick(ui, &mut g.preset, cx);
            if g.preset.is_none() {
                model_field(ui, t("Model"), &mut g.model, cx);
            }
            group(ui, "bend_ends", t("Start and end pieces"), false, |ui| {
                model_field(ui, t("First object"), &mut g.start_model, cx);
                model_field(ui, t("Last object"), &mut g.end_model, cx);
            });
            row(ui, &t("Side of the bend"), |ui| {
                let label = |s: BendSide| match s {
                    BendSide::Outer => t("Outer side of bend"),
                    BendSide::Inner => t("Inner side of bend"),
                    BendSide::Both => t("Both sides"),
                };
                egui::ComboBox::from_id_salt("bend_side")
                    .selected_text(label(g.side))
                    .show_ui(ui, |ui| {
                        for s in [BendSide::Outer, BendSide::Inner, BendSide::Both] {
                            ui.selectable_value(&mut g.side, s, label(s));
                        }
                    });
            });
            number(ui, t("From the middle m"), &mut g.offset, 0.0..=30.0);
            number(ui, t("Max curve radius m"), &mut g.max_radius, 5.0..=1000.0);
            ui.weak(t("Bends tighter than this radius get objects; straighter stretches are skipped."));
            number(ui, t("Min bend angle °"), &mut g.min_angle, 0.0..=180.0);
            number(ui, t("Min bend length m"), &mut g.min_length, 0.0..=100.0);
            number(ui, t("Extend ends m"), &mut g.extend, 0.0..=50.0);
            number(ui, t("Merge gaps m"), &mut g.merge_gap, 0.0..=100.0);
            number(ui, t("Spacing"), &mut g.spacing, -5.0..=100.0);
            ui.weak(t("Gap between the pieces. 0 makes them touch, negative values overlap them."));
            number(ui, t("Turn"), &mut g.yaw_offset, -180.0..=180.0);
            number(ui, t("Vertical offset m"), &mut g.sink, -2.0..=2.0);
            crate::theme::check(ui, &mut g.face_road, t("Face the road on both sides"));
            crate::theme::check(ui, &mut g.follow_slope, t("Follow the slope"));
            follow_row(ui, &mut g.follow);
            road_place_row(ui, &mut g.place);
            let mut by_edge = g.from_edge.is_some();
            if crate::theme::check(ui, &mut by_edge, t("On the map, measure from the edge of the road")).on_hover_text(t("Narrow and wide roads then have them equally close.")).changed() { g.from_edge = by_edge.then_some(0.5); }
            if let Some(m) = &mut g.from_edge { number(ui, t("From the edge m"), m, -5.0..=20.0); }
            crate::theme::check(ui, &mut g.paved_only, t("Only on paved roads"));
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Wrecks(g) => {
            ui.weak(t("Places with wrecks along roads: a jam of cars in a lane, a crash, or a car left on the verge, with stains under them; cracks, patches and tyre marks on the road; and debris round it. Drop it on a road, on the map for all roads, or on a polygon to make a damage zone of the roads inside it."));
            number(ui, t("Places per km"), &mut g.scenes_per_km, 0.0..=20.0);
            number(ui, t("Share of jams"), &mut g.jam_share, 0.0..=1.0);
            number(ui, t("Share of crashes"), &mut g.crash_share, 0.0..=1.0);
            crate::theme::slider_field(ui, &t("Most cars in a jam"), crate::theme::ValueField::new(&mut g.jam_max, 3..=20));
            number(ui, t("Lane from the middle m"), &mut g.lane, 0.0..=10.0);
            number(ui, t("Half the road width m"), &mut g.road_half, 1.0..=15.0);
            group(ui, "wrecks", t("Wrecks"), false, |ui| {
                row(ui, &t("Turn of the wrecks"), |ui| {
                    ui.add(crate::theme::ValueField::new(&mut g.wreck_turn, -180.0..=180.0).suffix("°").step_by(1.0)).on_hover_text(t("Every wreck is turned by this much. Cars face the way the traffic of their lane goes; turn them when a model faces the other way or sideways."));
                });
                ui.horizontal_wrapped(|ui| {
                    for a in [0.0f32, 90.0, 180.0, -90.0] {
                        if ui.small_button(format!("{a:.0}°")).clicked() { g.wreck_turn = a; }
                    }
                });
                number(ui, t("Random turn in a jam ±°"), &mut g.jam_turn, 0.0..=90.0);
                number(ui, t("Random turn on the verge ±°"), &mut g.verge_turn, 0.0..=90.0);
                objects_ui(ui, &mut g.wrecks, cx);
            });
            group(ui, "wreck_stains", t("Stains under wrecks"), false, |ui| {
                number(ui, t("Share of wrecks"), &mut g.under_share, 0.0..=1.0);
                models_list(ui, &mut g.under, cx);
            });
            group(ui, "road_decals", t("Road decals"), false, |ui| {
                number(ui, t("Per km"), &mut g.decals_per_km, 0.0..=200.0);
                number(ui, t("Most metres from the middle"), &mut g.decal_reach, 0.0..=15.0);
                crate::theme::check(ui, &mut g.decals_inside, t("Keep decals inside the road")).on_hover_text(t("A wide decal stays nearer the middle, so its edge does not reach past half the road width."));
                crate::theme::check(ui, &mut g.decals_paved_only, t("Only on paved roads"));
                objects_ui(ui, &mut g.decals, cx);
            });
            group(ui, "road_debris", t("Debris"), false, |ui| {
                number(ui, t("Per km"), &mut g.debris_per_km, 0.0..=200.0);
                number(ui, t("Nearest to the middle m"), &mut g.debris_from, 0.0..=30.0);
                number(ui, t("Furthest from the middle m"), &mut g.debris_to, 0.0..=40.0);
                objects_ui(ui, &mut g.debris, cx);
            });
            follow_row(ui, &mut g.follow);
            road_place_row(ui, &mut g.place);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Dressing(g) => {
            ui.weak(t("Things round the buildings already on the map, chosen by the kind of building: woodpiles and bins at houses, pallets and barrels at works, sandbags and crates at military buildings, hay and logs at farms. Against the walls or standing free, never inside another building or on a road."));
            details_search::item(ui, &[&t("Per building")], |ui| ui.horizontal(|ui| {
                ui.label(t("Per building"));
                ui.add(egui::DragValue::new(&mut g.min_count).range(0..=20).prefix(format!("{} ", t("from"))));
                ui.add(egui::DragValue::new(&mut g.max_count).range(0..=30).prefix(format!("{} ", t("to"))));
            }));
            if g.max_count < g.min_count { g.max_count = g.min_count; }
            number(ui, t("Share against the walls"), &mut g.against_wall, 0.0..=1.0);
            number(ui, t("Free ones up to m from the walls"), &mut g.max_distance, 0.7..=20.0);
            number(ui, t("Keep from roads m"), &mut g.keep_from_roads, 0.0..=30.0);
            group(ui, "dressing_houses", t("Houses"), false, |ui| objects_ui(ui, &mut g.residential, cx));
            group(ui, "dressing_industrial", t("Works and sheds"), false, |ui| objects_ui(ui, &mut g.industrial, cx));
            group(ui, "dressing_military", t("Military buildings"), false, |ui| objects_ui(ui, &mut g.military, cx));
            group(ui, "dressing_farms", t("Farms"), false, |ui| objects_ui(ui, &mut g.farm, cx));
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Snow(g) => {
            ui.weak(t("A layer of snow on the roofs, sills and ledges of the buildings and other things already on the map, made from each one's own model. Nothing gets snow where a roof, a shelter or another thing is over it; trees and bushes are left out. Each kind of thing gets one snow model, packed with the map at Build."));
            group(ui, "snow_groups", t("Put snow on"), true, |ui| {
                crate::theme::check(ui, &mut g.buildings, t("Buildings"));
                crate::theme::check(ui, &mut g.props, t("Other structures and props"));
                ui.weak(t("Sheds, shelters, containers, tanks, tents, piles of wood, crates and rubbish."));
                crate::theme::check(ui, &mut g.wrecks, t("Wrecks"));
                crate::theme::check(ui, &mut g.walls, t("Walls and fences"));
                crate::theme::check(ui, &mut g.rocks, t("Rocks and stones"));
            });
            number(ui, t("Snow depth m"), &mut g.depth, 0.01..=1.0);
            number(ui, t("Max roof slope °"), &mut g.max_slope, 5.0..=80.0);
            number(ui, t("Soft edge m"), &mut g.edge, 0.0..=2.0);
            ui.weak(t("Over this distance from an eave or the end of a ledge the snow comes down to nothing."));
            crate::theme::check(ui, &mut g.icicles, t("Icicles at the eaves"));
            if g.icicles {
                number(ui, t("Longest icicle m"), &mut g.icicle_length, 0.1..=1.5);
                number(ui, t("Amount of icicles"), &mut g.icicle_amount, 0.0..=1.0);
            }
            ui.weak(t("Icicles hang in groups from the low edges of roofs: houses, sheds, shelters, porches. None on tanks, containers, pallets, walls or wrecks, nor at gables and on roofs too steep for snow."));
            crate::theme::check(ui, &mut g.smooth, t("Smooth edges"));
            ui.weak(t("Smooth shading over gentle bends of the snow, like Shade Auto Smooth in Blender; sharp edges stay sharp. Off, every face is flat."));
            crate::theme::check(ui, &mut g.sakhal, t("Snow textures of Sakhal"));
            ui.weak(t("Sakhal is part of the Frostline DLC. Without this the snow has its own texture, packed with the map."));
            if !g.sakhal {
                group(ui, "snow_look", t("Own texture and material"), true, |ui| {
                    let pictures = t("Textures");
                    let kinds = &dz_core::pictures::EXTENSIONS;
                    if let Some(file) = file_row(ui, &t("Colour texture (_co)"), &mut g.texture, &pictures, kinds, &cx.work_drive) {
                        // The relief and shine that belong to it come along.
                        for (kind, field) in [("nohq", &mut g.finish.normal), ("smdi", &mut g.finish.shine)] {
                            *field = dz_core::snow_look::beside(&file, kind).map(|f| drive_path(&f, &cx.work_drive)).unwrap_or_default();
                        }
                    }
                    ui.weak(t("A .paa, or a picture that is turned into one. Empty: the editor's own snow. Files outside the work drive are kept in the project. The _nohq and _smdi textures next to the one you pick are filled in below."));
                    file_row(ui, &t("Own material (.rvmat)"), &mut g.material, "RVMAT", &["rvmat"], &cx.work_drive);
                    if !g.material.trim().is_empty() {
                        ui.weak(t("Your .rvmat sets the relief and the shine. Clear it to set them here."));
                        return;
                    }
                    group(ui, "snow_material", t("Material settings"), true, |ui| {
                        ui.weak(t("The editor makes the .rvmat from these settings. Empty fields are as the snow of Sakhal has them."));
                        let f = &mut g.finish;
                        file_row(ui, &t("Normal map (_nohq)"), &mut f.normal, &pictures, kinds, &cx.work_drive);
                        file_row(ui, &t("Shine (_smdi)"), &mut f.shine, &pictures, kinds, &cx.work_drive);
                        number(ui, t("Specular"), &mut f.specular, 0.0..=1.0);
                        number(ui, t("Specular power"), &mut f.power, 1.0..=200.0);
                        number(ui, t("Fresnel N"), &mut f.fresnel[0], 0.0..=10.0);
                        number(ui, t("Fresnel K"), &mut f.fresnel[1], 0.0..=10.0);
                        if ui.add_enabled(*f != Default::default(), egui::Button::new(t("As the snow of Sakhal"))).clicked() {
                            *f = Default::default();
                        }
                    });
                });
            }
            number(ui, t("Texture repeat m"), &mut g.repeat, 0.25..=100.0);
        }
        GeneratorKind::PowerNet(g) => {
            use dz_core::power_net::PowerStyle;
            ui.weak(t("Joins the towns of the map with high voltage lines, from one transformer station to the next. The spans, turns and stations are those of the maps of the game. The lines go round houses, lakes and steep ground, and later forests leave a strip free under them."));
            row(ui, &t("Kind of line"), |ui| {
                for s in PowerStyle::ALL { ui.selectable_value(&mut g.style, s, t(s.name())); }
            });
            row(ui, &t("Leads to places from"), |ui| {
                egui::ComboBox::from_id_salt("power_least").selected_text(t(g.least.name())).show_ui(ui, |ui| {
                    for s in dz_core::town::TownSize::ALL { ui.selectable_value(&mut g.least, s, t(s.name())); }
                });
            });
            crate::theme::check(ui, &mut g.from_edge, t("One line comes from beyond the map"));
            number(ui, t("Distance from buildings m"), &mut g.house_gap, 2.0..=100.0);
            number(ui, t("Distance from roads m"), &mut g.road_gap, 0.0..=60.0);
            number(ui, t("Max slope"), &mut g.max_slope, 5.0..=60.0);
            if g.style == PowerStyle::Chernarus { number(ui, t("Share of torn wires"), &mut g.torn, 0.0..=1.0); }
            number(ui, t("Free of trees to each side m"), &mut g.clear, 0.0..=40.0);
            group(ui, "power_station", t("Transformer stations"), false, |ui| {
                model_field(ui, t("Fence"), &mut g.fence, cx);
                model_field(ui, t("Gate"), &mut g.gate, cx);
            });
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Stands(g) => {
            ui.weak(t("Puts deer stands at the edges of the forests on the map, looking over open land, and feeders for the game inside the forests. They keep away from houses, roads and each other as on the maps of the game."));
            number(ui, t("Stands per km²"), &mut g.per_km2, 0.0..=10.0);
            number(ui, t("Feeders per km²"), &mut g.feeders_per_km2, 0.0..=10.0);
            number(ui, t("Distance between them m"), &mut g.apart, 20.0..=2000.0);
            number(ui, t("Distance from buildings m"), &mut g.from_houses, 0.0..=1000.0);
            number(ui, t("Distance from roads m"), &mut g.from_roads, 0.0..=500.0);
            number(ui, t("Open view m"), &mut g.view, 20.0..=150.0);
            number(ui, t("Max slope"), &mut g.max_slope, 1.0..=45.0);
            group(ui, "stand_models", t("Deer stands"), false, |ui| models_list(ui, &mut g.stands, cx));
            group(ui, "feeder_models", t("Feeders"), false, |ui| models_list(ui, &mut g.feeders, cx));
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
        }
        GeneratorKind::Ivy(g) => {
            ui.weak(t("Grows vanilla ivy and climbing vines from the game on buildings already on the map. Plants take root where a wall meets the ground and climb up it, leaving windows and doors free. Works on the whole map or inside shapes, using only game models."));
            group(ui, "ivy_groups", t("Put ivy on"), true, |ui| {
                crate::theme::check(ui, &mut g.buildings, t("Buildings"));
                crate::theme::check(ui, &mut g.props, t("Other structures and props"));
                ui.weak(t("Sheds, shelters, containers, tanks, tents, piles of wood, crates and rubbish."));
                crate::theme::check(ui, &mut g.wrecks, t("Wrecks"));
                crate::theme::check(ui, &mut g.walls, t("Walls and fences"));
                crate::theme::check(ui, &mut g.rocks, t("Rocks and stones"));
            });
            group(ui, "ivy_kinds", t("What to place"), true, |ui| {
                crate::theme::check(ui, &mut g.walls_ivy, t("Green ivy on walls"));
                crate::theme::check(ui, &mut g.dry_vines, t("Dry climbing vines"));
                ui.add_enabled_ui(g.walls_ivy, |ui| crate::theme::check(ui, &mut g.roofs, t("Ivy on roofs"))).inner;
                ui.weak(t("Where ivy on a wall reaches the eaves, it goes on over the edge of the roof."));
            });
            number(ui, t("Buildings covered"), &mut g.building_chance, 0.0..=1.0);
            number(ui, t("Ivy density"), &mut g.coverage, 0.1..=2.5);
            number(ui, t("Prefer lower walls"), &mut g.ground_bias, 0.0..=1.0);
            ui.weak(t("Higher values keep most ivy on lower stories closer to the ground."));
            number(ui, t("Min scale"), &mut g.scale_min, 0.4..=2.0);
            number(ui, t("Max scale"), &mut g.scale_max, g.scale_min..=2.5);
            if g.scale_max < g.scale_min { g.scale_max = g.scale_min; }
            number(ui, t("Surface offset m"), &mut g.offset, 0.0..=0.25);
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U32(&mut g.seed));
        }
        GeneratorKind::Underground(g) => {
            use dz_core::road_net::kit;
            use dz_core::underground::UndergroundStyle;
            ui.weak(t("Builds a cave, timbered mine adit, concrete bunker or custom underground kit along a polyline, with hollow collision, walkable floor, entrance terrain holes and underground lighting triggers. Packed into generated_underground.pbo at Build."));
            let lib_kits: Vec<(String, String)> = kit::library(&crate::kits_ui::library_dir())
                .into_iter()
                .filter(|(_, m)| m.underground())
                .map(|(f, m)| (format!("{}{f}", kit::PREFIX), m.name))
                .collect();
            let current_label = if let Some(file) = kit::name_in(&g.kit) {
                lib_kits.iter().find(|(k, _)| k == &g.kit).map(|(_, n)| n.clone()).unwrap_or_else(|| dz_core::pictures::shown_name(file))
            } else {
                t(g.style.name())
            };
            row(ui, &t("Style"), |ui| {
                let w = ui.available_width();
                egui::ComboBox::from_id_salt("ug_style").selected_text(current_label).width(w).truncate().show_ui(ui, |ui| {
                    for s in UndergroundStyle::ALL {
                        let selected = g.kit.is_empty() && g.style == s;
                        if ui.selectable_label(selected, t(s.name())).clicked() {
                            g.kit.clear();
                            g.style = s;
                        }
                    }
                    if !lib_kits.is_empty() {
                        ui.separator();
                        for (key, name) in &lib_kits {
                            let selected = g.kit == *key;
                            if ui.selectable_label(selected, name).clicked() {
                                g.kit = key.clone();
                            }
                        }
                    }
                });
            });
            group(ui, "ug_shape", t("Passage"), true, |ui| {
                if g.kit.is_empty() {
                    number(ui, t("Width m"), &mut g.width, 2.2..=12.0);
                    number(ui, t("Height m"), &mut g.height, 2.4..=8.0);
                }
                number(ui, t("Slope %"), &mut g.grade, -15.0..=15.0);
                crate::theme::check(ui, &mut g.open_start, t("Open entrance at start"));
                crate::theme::check(ui, &mut g.open_end, t("Open entrance at end"));
                crate::theme::check(ui, &mut g.cut_holes, t("Cut terrain holes at entrances"));
            });
            if g.kit.is_empty() {
                group(ui, "ug_details", t("Details"), true, |ui| {
                    if matches!(g.style, UndergroundStyle::Cave | UndergroundStyle::Mine) {
                        number(ui, t("Rock roughness"), &mut g.roughness, 0.0..=1.0);
                    }
                    if matches!(g.style, UndergroundStyle::Mine | UndergroundStyle::Bunker) {
                        number(ui, t("Frame spacing m"), &mut g.timber_spacing, 1.4..=8.0);
                    }
                    crate::theme::check(ui, &mut g.mine_rails, t("Mine rails"));
                    crate::theme::check(ui, &mut g.lamps, t("Lamps"));
                    seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U32(&mut g.seed));
                });
            }
            crate::theme::check(ui, &mut g.underground_trigger, t("Underground lighting trigger"))
                .on_hover_text(t("Writes underground darkness and transition zones to cfgundergroundtriggers.json in the mission."));
        }
        GeneratorKind::Cableway(g) => {
            use dz_core::infra::CablewayStyle;
            ui.weak(t("Places vanilla ski lift or industrial cableway stations, slope towers, pitched ropes and hanging carts along a polyline."));
            row(ui, &t("Style"), |ui| {
                let w = ui.available_width();
                egui::ComboBox::from_id_salt("cab_style").selected_text(t(g.style.name())).width(w).truncate().show_ui(ui, |ui| {
                    for s in CablewayStyle::ALL {
                        ui.selectable_value(&mut g.style, s, t(s.name()));
                    }
                });
            });
            number(ui, t("Tower spacing m"), &mut g.tower_spacing, 12.0..=90.0);
            crate::theme::check(ui, &mut g.place_ropes, t("Span ropes"));
            if g.style == CablewayStyle::Cableway {
                crate::theme::check(ui, &mut g.place_carts, t("Hanging carts"));
                if g.place_carts {
                    number(ui, t("Cart spacing m"), &mut g.cart_spacing, 10.0..=80.0);
                }
            }
            seed_row(ui, cx.hide_seed, dz_core::library::SeedMut::U32(&mut g.seed));
        }
    }
    sample
}

/// Which roads a generator on the whole map follows.
fn follow_row(ui: &mut egui::Ui, follow: &mut dz_core::landscape::Follow) {
    use dz_core::landscape::Follow;
    row(ui, &t("On the whole map it follows"), |ui| {
        ui.selectable_value(follow, Follow::Roads, t("Roads"));
        ui.selectable_value(follow, Follow::Rails, t("Railways"));
        ui.selectable_value(follow, Follow::All, t("Both"));
    });
}

/// The part of the roads of the whole map a generator follows.
fn road_place_row(ui: &mut egui::Ui, place: &mut dz_core::landscape::RoadPlace) {
    use dz_core::landscape::RoadPlace;
    row(ui, &t("Which roads of the map"), |ui| {
        egui::ComboBox::from_id_salt("road_place").selected_text(t(place.name())).show_ui(ui, |ui| {
            for p in RoadPlace::ALL { ui.selectable_value(place, p, t(p.name())); }
        });
    });
}

/// A surface layer by name, or none ("chosen by name" when the generator can guess one).
/// The bed and shore of ponds, and the stones and reeds along them: of the Pond generator and
/// of the ponds of the Biomes generator. `salt` keeps the ids of the two apart.
/// The water and bed of a river with water of its own, as the River and Biomes generators show
/// them; `drawn` adds what only matters along a drawn line.
fn river_fields(ui: &mut egui::Ui, salt: &str, g: &mut dz_core::library::RiverGen, drawn: bool, hide_seed: bool) {
    row(ui, &t("Water style"), |ui| {
        let name = |s: dz_core::rivers::RiverStyle| if s.flowing() { t(s.name()) } else { tf("{0}, still", &[&t(s.name())]) };
        egui::ComboBox::from_id_salt((salt, "river_style")).selected_text(name(g.style)).show_ui(ui, |ui| {
            for s in dz_core::rivers::RiverStyle::all() {
                ui.selectable_value(&mut g.style, s, name(s));
            }
        });
    });
    row(ui, &t("River start"), |ui| {
        egui::ComboBox::from_id_salt((salt, "river_source")).selected_text(t(g.source.name())).show_ui(ui, |ui| {
            for s in dz_core::rivers::RiverSource::ALL {
                ui.selectable_value(&mut g.source, s, t(s.name()));
            }
        });
    });
    number(ui, t("Width of the water m"), &mut g.width, 0.5..=120.0);
    number(ui, t("Uneven width"), &mut g.width_change, 0.0..=1.0);
    crate::theme::check(ui, &mut g.modify_terrain, t("Modify the terrain"));
    ui.add_enabled_ui(g.modify_terrain, |ui| {
        number(ui, t("Depth of the water m"), &mut g.depth, 0.1..=10.0);
        let min_sink = -(g.depth.max(0.0) * 0.5);
        g.sink = g.sink.max(min_sink);
        number(ui, t("Water under the banks m"), &mut g.sink, min_sink..=10.0);
        number(ui, t("Steepest bank °"), &mut g.bank_slope, 5.0..=80.0);
        number(ui, t("Blend"), &mut g.falloff, 1.0..=80.0);
    });
    number(ui, t("Water height m"), &mut g.water_offset, -5.0..=5.0);
    if drawn { crate::theme::check(ui, &mut g.reverse_flow, t("Current runs the other way")); }
    seed_row(ui, hide_seed, dz_core::library::SeedMut::U64(&mut g.seed));
    group(ui, &format!("{salt}_cross"), t("Where it crosses a road"), false, |ui| {
        let c = &mut g.cross;
        ui.add_enabled_ui(g.modify_terrain, |ui| crate::theme::check(ui, &mut c.on, t("Bridges and fords on generated roads")));
        ui.add_enabled_ui(c.on && g.modify_terrain, |ui| {
            number(ui, t("Bridge where the water is wider than m"), &mut c.bridge_from, 0.0..=100.0);
            let kinds: Vec<(&str, &str)> = dz_core::road_net::bridge::KINDS.iter().map(|k| (k.id, k.name)).collect();
            let mut kind = c.bridge.clone();
            row(ui, &t("Bridges"), |ui| {
                egui::ComboBox::from_id_salt((salt, "bridge_kind")).selected_text(t(dz_core::road_net::bridge::kind(&kind).name)).show_ui(ui, |ui| {
                    for (id, name) in &kinds { ui.selectable_value(&mut kind, id.to_string(), t(name)); }
                });
            });
            c.bridge = kind;
        });
        ui.weak(t("Where the water crosses a road of the road network, the road runs over a bridge, or through a ford where the water is narrower: there it follows the ground and the banks are gentle. Bridges and fords stay part of the road and can be changed there."));
    });
    group(ui, &format!("{salt}_levees"), t("Levees"), false, |ui| {
        let l = &mut g.levees;
        ui.add_enabled_ui(g.modify_terrain, |ui| crate::theme::check(ui, &mut l.on, t("Earth banks along the river")));
        ui.add_enabled_ui(l.on && g.modify_terrain, |ui| {
            row(ui, &t("On"), |ui| {
                egui::ComboBox::from_id_salt((salt, "levee_side")).selected_text(t(l.side.name())).show_ui(ui, |ui| {
                    for s in dz_core::rivers::LeveeSide::ALL {
                        ui.selectable_value(&mut l.side, s, t(s.name()));
                    }
                });
            });
            number(ui, t("Height over the water m"), &mut l.height, 0.5..=15.0);
            number(ui, t("From the water m"), &mut l.gap, 0.0..=200.0);
            number(ui, t("Width of the top m"), &mut l.top, 0.0..=20.0);
            number(ui, t("Slope of the faces °"), &mut l.slope, 10.0..=45.0);
        });
        ui.weak(t("Raises a bank of earth on each side of the river, its top a set height over the water, to keep floods in. Where the ground is already higher, it stays as it is. Roads go through it."));
    });
}

/// How streams are found on the terrain.
fn find_fields(ui: &mut egui::Ui, f: &mut dz_core::rivers::CourseFind) {
    number(ui, t("Wetness where a stream begins"), &mut f.min_wetness, 0.3..=0.99);
    number(ui, t("Shortest stream m"), &mut f.min_length, 50.0..=20000.0);
    number(ui, t("Width where it begins"), &mut f.source_width, 0.05..=1.0);
    row(ui, &t("Steepest stream °"), |ui| {
        ui.add(crate::theme::ValueField::new(&mut f.max_slope, 0.0..=45.0)).on_hover_text(t("Steeper mountain stretches are left out so streams begin below steep slopes instead of running like waterfalls. 0 removes the limit."));
    });
}

fn pond_shore_ui(ui: &mut egui::Ui, salt: &str, s: &mut dz_core::pond_shore::PondShore, cx: &KindContext, paint: bool, hide_seed: bool) {
    group(ui, &format!("{salt}_ground"), t("Bed and shore"), false, |ui| {
        ui.add_enabled_ui(paint, |ui| {
            crate::theme::check(ui, &mut s.paint, t("Paint the bed and the shore")).on_hover_text(t("Paints a surface under the water and a strip of another round it into the mask."));
            ui.add_enabled_ui(s.paint, |ui| {
                layer_pick(ui, &format!("{salt}_bed"), t("Bed under the water"), &mut s.bed, &cx.layers, &cx.layer_pics);
                layer_pick(ui, &format!("{salt}_shore"), t("Shore"), &mut s.shore, &cx.layers, &cx.layer_pics);
                ui.weak(t("Automatic takes the surfaces of the water style: mud and tall grass by a Chernarus pond, gravel and a dark beach by a Sakhal lake, and so on."));
            });
        });
        if !paint { ui.weak(t("A map of the game keeps its ground, so only the stones and reeds are made.")); }
        number(ui, t("Shore width m"), &mut s.width_m, 0.0..=40.0);
        number(ui, t("Ragged shore m"), &mut s.ragged_m, 0.0..=20.0);
    });
    let own = t("With no models, those of the water style are used.");
    group(ui, &format!("{salt}_stones"), t("Stones along the water"), false, |ui| {
        number(ui, t("Per hectare of shore"), &mut s.stone_density, 0.0..=600.0);
        ui.weak(&own);
        objects_ui(ui, &mut s.stones, cx);
    });
    group(ui, &format!("{salt}_reeds"), t("Reeds and bushes at the water"), false, |ui| {
        number(ui, t("Per hectare of shore"), &mut s.plant_density, 0.0..=3000.0);
        ui.weak(t("They grow in clumps, from just inside the water to the middle of the shore."));
        ui.weak(&own);
        objects_ui(ui, &mut s.plants, cx);
    });
    seed_row(ui, hide_seed, dz_core::library::SeedMut::U64(&mut s.seed));
}

fn layer_pick(ui: &mut egui::Ui, salt: &str, label: String, value: &mut String, layers: &[String], pics: &[Option<egui::TextureId>]) {
    row(ui, &label, |ui| {
        let w = ui.available_width();
        crate::theme::surface_pick(ui, salt, value, Some((String::new(), t("Automatic"))), layers, pics, |_, n| n.to_string(), w);
    });
}

pub(crate) fn kind_look(kind: &GeneratorKind) -> (&'static str, Color32) {
    match kind {
        GeneratorKind::Forest(_) => ("F", Color32::from_rgb(44, 96, 56)),
        GeneratorKind::SurfacePaint { .. } => ("S", Color32::from_rgb(120, 92, 48)),
        GeneratorKind::Settlement(_) => ("B", Color32::from_rgb(112, 64, 58)),
        GeneratorKind::Fence(_) => ("W", Color32::from_rgb(86, 88, 96)),
        GeneratorKind::PowerLine(_) => ("P", Color32::from_rgb(56, 84, 128)),
        GeneratorKind::Scatter(_) => ("O", Color32::from_rgb(92, 96, 60)),
        GeneratorKind::Area(_) => ("A", Color32::from_rgb(70, 104, 66)),
        GeneratorKind::Line(_) => ("L", Color32::from_rgb(92, 84, 112)),
        GeneratorKind::River(_) => ("R", Color32::from_rgb(40, 96, 130)),
        GeneratorKind::LineTerrain(_) => ("G", Color32::from_rgb(112, 96, 62)),
        GeneratorKind::Remove(_) => ("X", Color32::from_rgb(132, 56, 52)),
        GeneratorKind::Pond(_) => ("W", Color32::from_rgb(44, 110, 150)),
        GeneratorKind::Dam(_) => ("D", Color32::from_rgb(70, 100, 120)),
        GeneratorKind::Lakes(_) => ("L", Color32::from_rgb(52, 104, 140)),
        GeneratorKind::Terrain(_) => ("T", Color32::from_rgb(96, 110, 70)),
        GeneratorKind::Erosion(_) => ("E", Color32::from_rgb(110, 92, 70)),
        GeneratorKind::ThermalErosion { .. } => ("E", Color32::from_rgb(120, 100, 76)),
        GeneratorKind::Terraces { .. } => ("T", Color32::from_rgb(120, 110, 80)),
        GeneratorKind::Coast(_) => ("C", Color32::from_rgb(170, 150, 100)),
        GeneratorKind::Cliffs(_) => ("K", Color32::from_rgb(110, 108, 100)),
        GeneratorKind::Fields(_) => ("F", Color32::from_rgb(150, 130, 60)),
        GeneratorKind::Roadside(_) => ("V", Color32::from_rgb(90, 110, 70)),
        GeneratorKind::Wrecks(_) => ("W", Color32::from_rgb(120, 70, 50)),
        GeneratorKind::Dressing(_) => ("D", Color32::from_rgb(110, 90, 70)),
        GeneratorKind::Orchard(_) => ("O", Color32::from_rgb(108, 134, 64)),
        GeneratorKind::TreeAlley(_) => ("A", Color32::from_rgb(76, 122, 68)),
        GeneratorKind::Wetland(_) => ("M", Color32::from_rgb(66, 108, 86)),
        GeneratorKind::Roadblock(_) => ("B", Color32::from_rgb(132, 86, 62)),
        GeneratorKind::GridArea(_) => ("G", Color32::from_rgb(112, 108, 92)),
        GeneratorKind::Trench(_) => ("Z", Color32::from_rgb(104, 86, 62)),
        GeneratorKind::Trail(_) => ("T", Color32::from_rgb(138, 104, 62)),
        GeneratorKind::BendLine(_) => ("B", Color32::from_rgb(84, 110, 128)),
        GeneratorKind::Snow(_) => ("S", Color32::from_rgb(120, 140, 160)),
        GeneratorKind::Ivy(_) => ("I", Color32::from_rgb(72, 128, 68)),
        GeneratorKind::Underground(_) => ("U", Color32::from_rgb(92, 82, 74)),
        GeneratorKind::Cableway(_) => ("C", Color32::from_rgb(118, 134, 152)),
        GeneratorKind::Biomes(_) => ("B", Color32::from_rgb(104, 114, 62)),
        GeneratorKind::Landform(_) => ("R", Color32::from_rgb(118, 100, 72)),
        GeneratorKind::Town(_) => ("T", Color32::from_rgb(140, 78, 62)),
        GeneratorKind::Places(_) => ("N", Color32::from_rgb(156, 104, 58)),
        GeneratorKind::Roads(_) => ("R", Color32::from_rgb(96, 98, 104)),
        GeneratorKind::Railways(_) => ("T", Color32::from_rgb(76, 114, 152)),
        GeneratorKind::PowerNet(_) => ("H", Color32::from_rgb(134, 112, 60)),
        GeneratorKind::Stands(_) => ("D", Color32::from_rgb(98, 112, 60)),
        GeneratorKind::SummerCamp(_) => ("C", Color32::from_rgb(156, 98, 52)),
        GeneratorKind::Military(_) => ("M", Color32::from_rgb(92, 114, 78)),
        GeneratorKind::Airfield(_) => ("A", Color32::from_rgb(82, 108, 128)),
        GeneratorKind::Runway(_) => ("R", Color32::from_rgb(96, 114, 126)),
        GeneratorKind::Castle(_) => ("K", Color32::from_rgb(128, 116, 98)),
        GeneratorKind::SeaIce(_) => ("I", Color32::from_rgb(112, 168, 202)),
    }
}

/// What a library entry shows as its picture.
#[derive(Clone)]
pub(crate) enum Preview {
    Model(String),
    Picture(String, GeneratorKind),
    Nothing,
}

/// Forest presets read from a file become available everywhere.
fn keep_forest_presets(library: &mut Library, dirty: &mut bool, loaded: Vec<forest_core::user_presets::UserPreset>) {
    for p in loaded {
        match library.forest_presets.iter_mut().find(|x| x.name == p.name) {
            Some(x) => *x = p,
            None => library.forest_presets.push(p),
        }
        *dirty = true;
    }
}

fn preset_model(app: &App, preset: &str, user: &[forest_core::user_presets::UserPreset]) -> Option<String> {
    use forest_core::user_presets::UserPreset;
    let weights = user.iter().find(|p| p.name == preset).cloned().or_else(|| forest_core::species::zone_presets().iter().find(|p| p.name == preset).map(UserPreset::from_builtin))?.weights;
    let heaviest = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    app.assets.resolve(&heaviest.0).map(str::to_string)
}

pub(crate) fn preview_of(app: &App, kind: &GeneratorKind) -> Preview {
    let first_of = |s: &ObjectSet| s.first_model(&app.library.objects).or_else(|| s.first_model(&app.built_in_objects)).map(str::to_string);
    let model = match kind {
        GeneratorKind::Forest(f) => preset_model(app, &f.preset, &f.user_presets).or_else(|| preset_model(app, &f.preset, &app.library.all_forest_presets())),
        GeneratorKind::Scatter(s) => s.preset.and_then(|id| app.object_preset(id)).and_then(|p| p.items.first().map(|m| m.0.clone())).or_else(|| s.models.first().map(|m| m.0.clone())),
        GeneratorKind::Area(g) => first_of(&g.objects),
        GeneratorKind::Line(g) => first_of(&g.objects),
        GeneratorKind::Settlement(s) => s.buildings.first().cloned(),
        GeneratorKind::Town(g) => g.preview_model(),
        GeneratorKind::SummerCamp(g) => g.preview_model(),
        GeneratorKind::Military(g) => g.preview_model(),
        GeneratorKind::Airfield(g) => g.preview_model(),
        GeneratorKind::Runway(g) => g.preview_model(),
        GeneratorKind::Castle(g) => g.preview_model(),
        GeneratorKind::SeaIce(g) => g.preview_model(),
        GeneratorKind::Fence(g) => g.preset.and_then(|id| app.object_preset(id)).and_then(|p| p.items.first().map(|m| m.0.clone())).or_else(|| Some(g.model.clone()).filter(|m| !m.is_empty())),
        GeneratorKind::PowerLine(g) => g.poles.first().and_then(|p| app.assets.resolve(&p.name).map(str::to_string)),
        GeneratorKind::Cliffs(g) => first_of(&g.objects),
        GeneratorKind::Coast(g) => first_of(&g.objects),
        GeneratorKind::Fields(g) => first_of(&g.objects),
        GeneratorKind::Roadside(g) => first_of(&g.plants),
        GeneratorKind::Wrecks(g) => first_of(&g.wrecks).or_else(|| first_of(&g.debris)).or_else(|| first_of(&g.decals)),
        GeneratorKind::Dressing(g) => first_of(&g.residential),
        GeneratorKind::Orchard(g) => first_of(&g.objects),
        GeneratorKind::TreeAlley(g) => first_of(&g.objects),
        GeneratorKind::Wetland(g) => first_of(&g.reeds),
        GeneratorKind::Roadblock(_) => Some(r"dz\structures\military\improvised\Mil_GuardShed.p3d".to_string()),
        GeneratorKind::GridArea(g) => first_of(&g.objects),
        GeneratorKind::Trench(_) => Some(r"dz\structures\military\misc\Misc_BagFence_3m.p3d".to_string()),
        GeneratorKind::Trail(g) => Some(g.marker_color.pole_model().to_string()),
        GeneratorKind::BendLine(g) => g.preset.and_then(|id| app.object_preset(id)).and_then(|p| p.items.first().map(|m| m.0.clone())).or_else(|| Some(g.model.clone()).filter(|m| !m.is_empty())),
        GeneratorKind::Cableway(_) => Some(r"dz\structures\specific\skilift\skilift_tower_middle.p3d".to_string()),
        GeneratorKind::Ivy(_) => Some(dz_core::ivy::PREVIEW_MODEL.to_string()),
        GeneratorKind::PowerNet(g) => Some(g.style.tower().to_string()),
        GeneratorKind::Stands(g) => g.stands.first().or(g.feeders.first()).map(|m| m.0.clone()),
        _ => None,
    };
    match model {
        Some(m) => Preview::Model(ObjectStore::normalize_path(&m)),
        None if matches!(kind, GeneratorKind::Forest(_) | GeneratorKind::Scatter(_) | GeneratorKind::Settlement(_) | GeneratorKind::Fence(_) | GeneratorKind::PowerLine(_) | GeneratorKind::Area(_) | GeneratorKind::Line(_) | GeneratorKind::Cliffs(_) | GeneratorKind::Coast(_) | GeneratorKind::Fields(_) | GeneratorKind::Roadside(_) | GeneratorKind::Wrecks(_) | GeneratorKind::Dressing(_) | GeneratorKind::Orchard(_) | GeneratorKind::TreeAlley(_) | GeneratorKind::Wetland(_) | GeneratorKind::Roadblock(_) | GeneratorKind::GridArea(_) | GeneratorKind::Trench(_) | GeneratorKind::Trail(_) | GeneratorKind::BendLine(_) | GeneratorKind::Snow(_) | GeneratorKind::Underground(_) | GeneratorKind::Cableway(_)) => Preview::Nothing,
        None => {
            let key = match kind {
                GeneratorKind::Terrain(p) => format!("terrain {p:?}"),
                GeneratorKind::Biomes(g) => format!("biomes {:?}", g.active().map(|(_, e)| e.biome.color).collect::<Vec<_>>()),
                GeneratorKind::SurfacePaint { rules, .. } => format!("paint {:?}", rules.iter().map(|r| r.layer).collect::<Vec<_>>()),
                other => other.type_name().to_string(),
            };
            Preview::Picture(key, kind.clone())
        }
    }
}

/// A small hillshaded terrain, or the surface colours of a painting generator.
fn picture_of(app: &App, kind: &GeneratorKind) -> egui::ColorImage {
    const N: usize = 96;
    if let GeneratorKind::SurfacePaint { rules, .. } = kind {
        let colors: Vec<[u8; 3]> = app.doc.as_ref().map(|d| rules.iter().filter_map(|r| d.world.layers.get(r.layer).map(|l| l.color)).collect()).unwrap_or_default();
        let colors: Vec<[u8; 3]> = colors.into_iter().chain([[108, 142, 66], [136, 156, 74], [120, 96, 70]]).take(3).collect();
        let mut px = Vec::with_capacity(N * N);
        for y in 0..N {
            for x in 0..N {
                let c = colors[((x + y) * colors.len() / (2 * N)).min(colors.len() - 1)];
                px.push(Color32::from_rgb(c[0], c[1], c[2]));
            }
        }
        return egui::ColorImage { size: [N, N], pixels: px };
    }
    if let GeneratorKind::Biomes(g) = kind {
        // Its biomes side by side, with a wavy border between them.
        let colors: Vec<[u8; 3]> = g.active().map(|(_, e)| e.biome.color).collect();
        let mut px = Vec::with_capacity(N * N);
        for y in 0..N {
            let wave = (y as f32 * 0.16).sin() * 5.0 + (y as f32 * 0.41).cos() * 2.5;
            for x in 0..N {
                let at = ((x as f32 + wave + y as f32 * 0.3) / (N as f32 * 1.3) * colors.len() as f32).max(0.0) as usize;
                let c = colors.get(at.min(colors.len().saturating_sub(1))).copied().unwrap_or([104, 114, 62]);
                px.push(Color32::from_rgb(c[0], c[1], c[2]));
            }
        }
        return egui::ColorImage { size: [N, N], pixels: px };
    }
    if matches!(kind, GeneratorKind::River(_)) {
        let mut px = Vec::with_capacity(N * N);
        for y in 0..N {
            let middle = 48.0 + (y as f32 * 0.09).sin() * 20.0 + (y as f32 * 0.031).cos() * 7.0;
            for x in 0..N {
                let d = (x as f32 - middle).abs();
                let grain = ((x * 7 + y * 13) % 11) as f32;
                px.push(if d < 8.0 { Color32::from_rgb(38, 92 + (8.0 - d) as u8 * 4, 128 + (8.0 - d) as u8 * 6) }
                    else if d < 12.0 { Color32::from_rgb(126, 112, 82) }
                    else { Color32::from_rgb(92 + grain as u8, 122 + grain as u8, 62) });
            }
        }
        return egui::ColorImage { size: [N, N], pixels: px };
    }
    let params = if let GeneratorKind::Terrain(p) = kind { p.clone() } else { gen::TerrainParams::default() };
    let job = dz_core::Job::default();
    let cell = params.feature / 24.0;
    let mut h = dz_core::terrain::Heightmap::new(N, N, cell, params.base);
    gen::generate_terrain(&mut h, &params, &job);
    match kind {
        GeneratorKind::Terraces { step, sharpness } => gen::terrace(&mut h, step * params.amplitude / 60.0, *sharpness),
        GeneratorKind::ThermalErosion { talus, .. } => gen::thermal_erosion(&mut h, 8, *talus, &job),
        GeneratorKind::Erosion(e) => gen::hydraulic_erosion(&mut h, &gen::ErosionParams { droplets: 12_000, ..e.clone() }, &job),
        _ => {}
    }
    let (lo, hi) = h.min_max();
    let mut px = Vec::with_capacity(N * N);
    for j in (0..N).rev() {
        for i in 0..N {
            let n = h.normal(i as f32 * cell, j as f32 * cell);
            let shade = (n[0] * -0.45 + n[1] * 0.75 + n[2] * 0.45).clamp(0.15, 1.0);
            let t = ((h.at(i, j) - lo) / (hi - lo).max(0.01)).clamp(0.0, 1.0);
            let c = [(70.0 + 120.0 * t) * shade, (105.0 + 70.0 * t) * shade, (60.0 + 80.0 * t) * shade];
            px.push(Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8));
        }
    }
    egui::ColorImage { size: [N, N], pixels: px }
}

pub(crate) fn preview_texture(app: &mut App, ctx: &egui::Context, preview: &Preview) -> Option<egui::TextureId> {
    match preview {
        Preview::Model(m) => app.thumbs.get(m).map(|t| t.id()),
        Preview::Picture(key, kind) => {
            if !app.lib_thumbs.contains_key(key) {
                let image = picture_of(app, kind);
                let handle = ctx.load_texture(format!("lib:{key}"), image, egui::TextureOptions::LINEAR);
                app.lib_thumbs.insert(key.clone(), handle);
            }
            app.lib_thumbs.get(key).map(|t| t.id())
        }
        Preview::Nothing => None,
    }
}

/// The model a road type is shown with.
pub(crate) fn road_model(app: &App, family: &str) -> Option<String> {
    app.road_catalog.iter().filter(|c| c.family == family && c.category == 3).min_by_key(|c| c.path.len()).map(|c| {
        let path = ObjectStore::normalize_path(&c.path);
        if path.contains('\\') { ObjectStore::strip_drive(&path).to_string() } else { format!("dz\\structures\\roads\\parts\\{path}") }
    })
}

/// Shows the library entry or project generator being edited. Returns false when there is none.
/// A whole road picked with the Select tool.
fn whole_route_details(app: &mut App, ui: &mut egui::Ui, id: u64) {
    let Some(doc) = &app.doc else { return };
    let Some(index) = doc.world.routes.iter().position(|r| r.id == id) else { app.whole = None; return };
    let r = &doc.world.routes[index];
    crate::theme::details_head(ui, crate::icons::ROAD_HORIZON, crate::theme::pal().kind_road, &r.name, &format!("{}  ·  {}", r.family, tf("{0} models", &[&r.objects.len().to_string()])));
    let (mut edit, mut delete) = (false, false);
    ui.horizontal_wrapped(|ui| {
        edit = crate::theme::button(ui, t("Edit route")).clicked();
        delete = crate::theme::button(ui, t("Delete route")).clicked();
    });
    if edit {
        app.mode = Mode::Lines;
        app.line.action = LineAction::Edit;
        app.line.selected_route = Some(index);
        app.whole = None;
        app.selection.clear();
        app.selection_rev += 1;
    }
    if delete {
        app.delete_selection();
    }
}

/// Whether [`details`] would show settings that can be searched, or `None` when it would show
/// nothing. A whole road, a prefab and what comes with the program have none.
pub fn searchable(app: &App) -> Option<bool> {
    if matches!(app.whole, Some(SelectedWhole::NetRoad(_) | SelectedWhole::Route(_))) { return Some(false); }
    if app.selected_generator.is_some() { return Some(true); }
    if app.edit_prefab.is_some() { return Some(false); }
    if let Some(name) = &app.edit_forest { return Some(app.library.forest_presets.iter().any(|p| p.name == *name)); }
    if app.edit_biome.is_some() { return Some(true); }
    if let Some(id) = app.edit_object { return Some(app.library.objects.iter().any(|p| p.id == id)); }
    app.edit_generator.map(|id| app.library.generators.iter().any(|g| g.id == id))
}

pub fn details(app: &mut App, ui: &mut egui::Ui) -> bool {
    if let Some(SelectedWhole::NetRoad(id)) = app.whole {
        crate::road_net_ui::whole_details(app, ui, id);
        return true;
    }
    if let Some(SelectedWhole::Route(id)) = app.whole {
        details_search::keep(ui, |ui| whole_route_details(app, ui, id));
        return true;
    }
    if let Some(id) = app.selected_generator {
        instance_details_in_panel(app, ui, id);
        return true;
    }
    if let Some(id) = app.edit_prefab {
        if prefab_details(app, ui, id) {
            return true;
        }
    }
    if let Some(name) = app.edit_forest.clone() {
        forest_preset_details(app, ui, &name);
        return true;
    }
    if let Some(name) = app.edit_biome.clone() {
        biomes_ui::library_details(app, ui, &name);
        return true;
    }
    if let Some(id) = app.edit_object {
        object_preset_details(app, ui, id);
        return true;
    }
    if let Some(id) = app.edit_generator {
        generator_preset_details(app, ui, id);
        return true;
    }
    false
}

/// The name, contents and actions of a prefab of the library. False when it is gone.
fn prefab_details(app: &mut App, ui: &mut egui::Ui, id: u64) -> bool {
    if let Some(p) = app.built_in_prefabs.iter().find(|p| p.id == id).cloned() {
        ui.strong(t(&p.name));
        ui.weak(t("A built-in prefab. Duplicate it to make your own version."));
        ui.weak(tf("{0} objects", &[&p.items.len().to_string()]));
        let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for i in &p.items {
            *counts.entry(i.model.rsplit('\\').next().unwrap_or(&i.model).to_string()).or_default() += 1;
        }
        egui::ScrollArea::vertical().id_salt("prefab_models").max_height(160.0).show(ui, |ui| {
            for (m, n) in &counts {
                ui.label(format!("{m}  ×{n}"));
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if crate::theme::button(ui, t("Place")).on_hover_text(t("Click on the map to place it; it can also be dragged onto the map.")).clicked() {
                app.place.prefab = Some(id);
                app.place.preset = None;
                app.mode = crate::app::Mode::Place;
            }
            if crate::theme::button(ui, t("Duplicate")).clicked() {
                let mut copy = p.clone();
                copy.id = new_id();
                copy.folder.clear();
                copy.name = unused_name(&t(&p.name), |n| app.library.prefabs.iter().any(|x| x.name == n));
                let new = copy.id;
                app.library.prefabs.push(copy);
                app.edit_prefab = Some(new);
                app.lib_dirty = true;
            }
        });
        return true;
    }
    let Some(at) = app.library.prefabs.iter().position(|p| p.id == id) else {
        app.edit_prefab = None;
        return false;
    };
    ui.label(egui::RichText::new(t("Prefab")).strong());
    let mut name = app.library.prefabs[at].name.clone();
    let models: Vec<(String, f32)> = app.library.prefabs[at].items.iter().map(|i| (i.model.clone(), 1.0)).collect();
    let named = ui.horizontal(|ui| {
        let edited = ui.add(egui::TextEdit::singleline(&mut name).desired_width(ui.available_width() - 36.0)).changed();
        match name_button(ui, &models) {
            Some(n) => { name = n; true }
            None => edited,
        }
    }).inner;
    if named && !name.trim().is_empty() {
        app.library.prefabs[at].name = name;
        app.lib_dirty = true;
    }
    if town_ui::prefab_place(ui, &mut app.library.prefabs[at], &app.db) {
        app.lib_dirty = true;
    }
    let items = app.library.prefabs[at].items.clone();
    ui.weak(tf("{0} objects", &[&items.len().to_string()]));
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for i in &items {
        *counts.entry(i.model.rsplit('\\').next().unwrap_or(&i.model).to_string()).or_default() += 1;
    }
    egui::ScrollArea::vertical().id_salt("prefab_models").max_height(160.0).show(ui, |ui| {
        for (m, n) in &counts {
            ui.label(format!("{m}  ×{n}"));
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if crate::theme::button(ui, t("Place")).on_hover_text(t("Click on the map to place it; it can also be dragged onto the map.")).clicked() {
            app.place.prefab = Some(id);
            app.place.preset = None;
            app.mode = crate::app::Mode::Place;
        }
        if ui.add_enabled(!app.selection.is_empty(), egui::Button::new(t("Replace with the selection"))).on_hover_text(t("The prefab takes the selected objects instead of those it had.")).clicked() {
            if let Some(doc) = &app.doc {
                let objects: Vec<(String, dz_core::objects::Obj)> = app.selection.iter().filter_map(|i| doc.world.objects.get(*i)).map(|o| (doc.world.objects.model_path(o).to_string(), *o)).collect();
                let p = &app.library.prefabs[at];
                let made = dz_core::library::Prefab::from_objects(p.id, p.name.clone(), &objects, &doc.world.height);
                app.library.prefabs[at].items = made.items;
                app.lib_dirty = true;
            }
        }
        if crate::theme::button(ui, t("Delete")).clicked() {
            app.library.prefabs.remove(at);
            app.edit_prefab = None;
            if app.place.prefab == Some(id) { app.place.prefab = None; }
            app.lib_dirty = true;
        }
    });
    true
}

/// Why a dam holds no water, in the language of the interface.
fn dam_error(e: dz_core::dams::DamError) -> String {
    use dz_core::dams::DamError;
    match e {
        DamError::Short => t("The line is too short"),
        DamError::AboveWater => t("The ground behind the dam is above its water: draw the dam lower down the valley, raise its top or tick Water on the other side"),
        DamError::TooMuch(ha) => tf("The water would cover more than {0} ha: lower the top, tick Water on the other side or allow more water", &[&format!("{ha}")]),
        DamError::OffMap => t("The water would run off the edge of the map: lower the top or tick Water on the other side"),
    }
}

/// A name for a set of models (path or file name, weight) by what they are, such as "Spruce and
/// birch", in the language of the interface. `None` for no models.
pub fn name_from_models(models: &[(String, f32)]) -> Option<String> {
    use dz_core::concepts::ModelsName;
    let name = match dz_core::concepts::name_of(models)? {
        ModelsName::One(a) => t(a),
        ModelsName::Two(a, b) => tf("{0} and {1}", &[&t(a), &t(b)]),
        ModelsName::Mix(a) => tf("{0} and more", &[&t(a)]),
        ModelsName::File(f) => f,
    };
    let mut chars = name.chars();
    Some(chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default())
}

/// The small button after a name field that names it by its models: the new name when clicked.
fn name_button(ui: &mut egui::Ui, models: &[(String, f32)]) -> Option<String> {
    let r = ui.add_enabled(!models.is_empty(), egui::Button::new(crate::icons::MAGIC_WAND).small())
        .on_hover_text(t("Name it by its models"));
    if r.clicked() { name_from_models(models) } else { None }
}

fn unused_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    let copy = t("copy");
    (1..).map(|n| if n == 1 { format!("{base} ({copy})") } else { format!("{base} ({copy} {n})") }).find(|n| !taken(n)).unwrap()
}

pub(crate) fn duplicate_object_preset(app: &mut App, id: u64) {
    let Some(mut p) = app.object_preset(id).cloned() else { return };
    let base = app.object_preset_name(&p);
    if p.is_built_in() {
        p.folder.clear();
    }
    p.id = new_id();
    p.name = unused_name(&base, |n| app.library.objects.iter().any(|x| x.name == n));
    app.edit_object = Some(p.id);
    app.edit_forest = None;
    app.library.objects.push(p);
    app.lib_dirty = true;
}

/// A forest preset as it stands now, from the library or the ones the program comes with.
pub(crate) fn forest_preset(app: &App, name: &str) -> Option<forest_core::user_presets::UserPreset> {
    gen::find_forest_preset(name, &app.library.forest_presets)
}

/// The brush of the Forest tab plants the trees of this forest preset, at the density of the
/// preset.
pub(crate) fn use_forest(app: &mut App, name: &str) {
    app.forest_tool.gen.preset = name.to_string();
    if let Some(p) = forest_preset(app, name) {
        // Per hectare to per 100 m², and room enough between the trees to reach it.
        let per_100 = (p.density_per_ha / 100.0).clamp(0.05, 40.0);
        app.forest_tool.density = per_100;
        app.forest_tool.spacing = ((100.0 / per_100).sqrt() * 0.5).clamp(1.0, 12.0);
    }
}

pub(crate) fn duplicate_forest_preset(app: &mut App, name: &str) {
    let Some(mut p) = forest_preset(app, name) else { return };
    p.name = unused_name(&p.name, |n| app.library.forest_presets.iter().any(|x| x.name == n) || gen::forest_preset_names().iter().any(|x| x == n));
    app.edit_forest = Some(p.name.clone());
    app.library.forest_presets.push(p);
    app.lib_dirty = true;
}

pub(crate) fn remove_forest_preset(app: &mut App, name: &str) {
    app.library.forest_presets.retain(|p| p.name != name);
    if app.edit_forest.as_deref() == Some(name) { app.edit_forest = None; }
    app.lib_dirty = true;
}

/// The button that takes a forest preset to the brush of the Place tool.
fn paint_forest_button(ui: &mut egui::Ui) -> bool {
    crate::theme::button(ui, t("Paint with the brush")).on_hover_text(t("The brush of the Forest tab plants the trees of this preset where you paint.")).clicked()
}

fn forest_preset_details(app: &mut App, ui: &mut egui::Ui, name: &str) {
    let Some(current) = forest_preset(app, name) else { app.edit_forest = None; return };
    let index = app.library.forest_presets.iter().position(|p| p.name == name);
    let Some(index) = index else {
        // The presets that come with the program stay as they are.
        ui.strong(name);
        ui.weak(t("A built-in preset. Duplicate it to make your own version."));
        ui.label(format!("{}: {:.0}", t("Per hectare"), current.density_per_ha));
        for (m, k) in current.weights.iter().take(30) { ui.label(format!("{k:.2}  {m}")); }
        ui.horizontal_wrapped(|ui| {
            if paint_forest_button(ui) { use_forest(app, name); app.mode = crate::app::Mode::Forest; }
            if crate::theme::button(ui, t("Duplicate")).clicked() { duplicate_forest_preset(app, name); }
            if crate::theme::button(ui, t("Add to the project")).clicked() { add_forest(app, name, None); }
        });
        return;
    };
    let model = app.place.model.clone();
    let taken: Vec<String> = app.library.forest_presets.iter().map(|p| p.name.clone()).chain(gen::forest_preset_names()).filter(|n| n != name).collect();
    let p = &mut app.library.forest_presets[index];
    let before = p.clone();
    row(ui, &t("Name"), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(n) = name_button(ui, &p.weights) {
                // Forest presets are known by their names, so a taken one gets a number.
                p.name = (1..).map(|i| if i == 1 { n.clone() } else { format!("{n} {i}") }).find(|n| *n == before.name || !taken.contains(n)).unwrap();
            }
            ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(ui.available_width()));
        });
    });
    if p.name.trim().is_empty() || taken.contains(&p.name) { p.name = before.name.clone(); }
    number(ui, t("Per hectare"), &mut p.density_per_ha, 1.0..=1500.0);
    let mut remove = None;
    let list = ui.vertical(|ui| {
        for (i, (m, k)) in p.weights.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(k).speed(0.05).range(0.01..=100.0));
                ui.label(m.as_str());
                if ui.small_button("✖").clicked() { remove = Some(i); }
            });
        }
    }).response;
    let stem = |m: &str| m.rsplit('\\').next().unwrap_or(m).trim_end_matches(".p3d").to_string();
    crate::theme::drop_zone(&list, crate::theme::dragging_models(&list.ctx));
    let mut dropped = crate::theme::dropped_models(&list);
    dropped.extend(crate::theme::add_models_box(ui));
    for m in dropped { let s = stem(&m); if !p.weights.iter().any(|w| w.0 == s) { p.weights.push((s, 1.0)); } }
    if let Some(i) = remove { p.weights.remove(i); }
    if crate::theme::button(ui, format!("+ {}", t("Add selected model"))).clicked() {
        if let Some(m) = &model { let s = stem(m); if !p.weights.iter().any(|w| w.0 == s) { p.weights.push((s, 1.0)); } }
    }
    let changed = *p != before;
    let renamed = (p.name != before.name).then(|| p.name.clone());
    if changed { app.lib_dirty = true; }
    if let Some(n) = renamed { app.edit_forest = Some(n); }
    details_search::keep(ui, |ui| ui.horizontal_wrapped(|ui| {
        if paint_forest_button(ui) { let n = app.library.forest_presets[index].name.clone(); use_forest(app, &n); app.mode = crate::app::Mode::Forest; }
        if crate::theme::button(ui, t("Duplicate")).clicked() { let n = app.library.forest_presets[index].name.clone(); duplicate_forest_preset(app, &n); }
        if crate::theme::button(ui, t("Add to the project")).clicked() { let n = app.library.forest_presets[index].name.clone(); add_forest(app, &n, None); }
        if crate::theme::button(ui, t("Delete")).clicked() { let n = app.library.forest_presets[index].name.clone(); remove_forest_preset(app, &n); }
    }));
}

fn object_preset_details(app: &mut App, ui: &mut egui::Ui, id: u64) {
    if let Some(p) = app.built_in_objects.iter().find(|p| p.id == id).cloned() {
        ui.strong(t(&p.name));
        ui.weak(t("A built-in preset. Duplicate it to make your own version."));
        ui.label(format!("{}: {:.2} – {:.2}", t("Scale"), p.scale_min, p.scale_max));
        ui.label(format!("{}: {}", t("Random rotation"), if p.random_yaw { t("Yes") } else { t("No") }));
        ui.label(format!("{}: {}", t("Align to slope"), if p.align { t("Yes") } else { t("No") }));
        let total: f32 = p.items.iter().map(|(_, w)| *w).sum::<f32>().max(1e-6);
        for (m, w) in &p.items {
            let short = m.rsplit('\\').next().unwrap_or(m);
            ui.label(format!("{w:.2}  ({:.0}%)  {short}", *w / total * 100.0)).on_hover_text(m.as_str());
        }
        if crate::theme::button(ui, t("Duplicate")).clicked() { duplicate_object_preset(app, id); }
        return;
    }
    if details_search::keep(ui, |ui| ui.button(t("Duplicate"))).clicked() { duplicate_object_preset(app, id); return; }
    let selected = app.place.model.clone();
    let Some(p) = app.library.objects.iter_mut().find(|p| p.id == id) else { app.edit_object = None; return };
    let before = p.clone();
    row(ui, &t("Name"), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(n) = name_button(ui, &p.items) { p.name = n; }
            ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(ui.available_width()));
        });
    });
    let mut remove = None;
    let list = ui.vertical(|ui| {
        for (i, (m, w)) in p.items.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(w).speed(0.05).range(0.01..=100.0));
                ui.label(m.rsplit('\\').next().unwrap_or(m)).on_hover_text(m.as_str());
                if ui.small_button("✖").clicked() { remove = Some(i); }
            });
        }
    }).response;
    crate::theme::drop_zone(&list, crate::theme::dragging_models(&list.ctx));
    let mut dropped = crate::theme::dropped_models(&list);
    dropped.extend(crate::theme::add_models_box(ui));
    for m in dropped { if !p.items.iter().any(|i| i.0 == *m) { p.items.push(((*m).clone(), 1.0)); } }
    if let Some(i) = remove { p.items.remove(i); }
    if crate::theme::button(ui, format!("+ {}", t("Add selected model"))).clicked() {
        if let Some(m) = selected { if !p.items.iter().any(|i| i.0 == m) { p.items.push((m, 1.0)); } }
    }
    number(ui, t("Min scale"), &mut p.scale_min, 0.1..=4.0);
    number(ui, t("Max scale"), &mut p.scale_max, 0.1..=4.0);
    if p.scale_max < p.scale_min { p.scale_max = p.scale_min; }
    crate::theme::check(ui, &mut p.random_yaw, t("Random rotation"));
    crate::theme::check(ui, &mut p.align, t("Align to slope"));
    if *p != before { app.lib_dirty = true; }
}

fn generator_preset_details(app: &mut App, ui: &mut egui::Ui, id: u64) {
    if app.built_in.iter().any(|g| g.id == id) {
        let name = app.built_in.iter().find(|g| g.id == id).map(|g| t(&g.name)).unwrap_or_default();
        ui.strong(name);
        ui.weak(t("A built-in generator. Duplicate it to make your own version, or drop it on the map."));
        if crate::theme::button(ui, t("Add to the project")).clicked() { add_instance(app, id, None); }
        return;
    }
    let user = app.library.generators.iter().find(|g| g.id == id).and_then(|g| if let GeneratorKind::Forest(f) = &g.kind { Some(f.user_presets.clone()) } else { None }).unwrap_or_default();
    let mut cx = context(app, &user);
    cx.biomes = app.library.generators.iter().find(|g| g.id == id).and_then(|g| biomes_ui::panel_context(app, &g.kind, None));
    cx.landform = app.library.generators.iter().find(|g| g.id == id).and_then(|g| landform_ui::panel_context(app, &g.kind, None));
    cx.town = app.library.generators.iter().find(|g| g.id == id).and_then(|g| town_ui::panel_context(app, &g.kind, None));
    cx.places = app.library.generators.iter().find(|g| g.id == id).and_then(|g| places_ui::panel_context(app, &g.kind, None));
    cx.roads = app.library.generators.iter().find(|g| g.id == id).and_then(|g| road_plan_ui::panel_context(app, &g.kind, None));
    cx.rails = app.library.generators.iter().find(|g| g.id == id).and_then(|g| rail_plan_ui::panel_context(app, &g.kind, None));
    cx.camp = app.library.generators.iter().find(|g| g.id == id).and_then(|g| camp_ui::panel_context(app, &g.kind, None));
    cx.military = app.library.generators.iter().find(|g| g.id == id).and_then(|g| military_ui::panel_context(app, &g.kind, None));
    cx.airfield = app.library.generators.iter().find(|g| g.id == id).and_then(|g| airfield_ui::panel_context(app, &g.kind, None));
    cx.runway = app.library.generators.iter().find(|g| g.id == id).and_then(|g| runway_ui::panel_context(app, &g.kind, None));
    cx.castle = app.library.generators.iter().find(|g| g.id == id).and_then(|g| castle_ui::panel_context(app, &g.kind, None));
    let Some(g) = app.library.generators.iter_mut().find(|g| g.id == id) else { app.edit_generator = None; return };
    details_search::keep(ui, |ui| {
        row(ui, &t("Name"), |ui| { ui.add(egui::TextEdit::singleline(&mut g.name).desired_width((ui.available_width() - 6.0).max(40.0))); });
        ui.weak(t(g.kind.type_name()));
    });
    let sample = kind_ui(ui, &mut g.kind, &cx);
    keep_forest_presets(&mut app.library, &mut app.lib_dirty, cx.loaded.take());
    if let Some(bi) = cx.picked_biome.take() {
        request_biome_apply(app, bi, crate::app::BiomeApplyTarget::LibraryGenerator(id, bi));
    }
    biomes_ui::apply(app, biomes_ui::Owner::Library(id), &cx);
    landform_ui::apply(app, &cx);
    if sample { app.sampling = Some(id); }
    let released = !ui.ctx().input(|i| i.pointer.any_down());
    app.lib_dirty |= released;
    if details_search::keep(ui, |ui| ui.button(t("Add to the project"))).clicked() { add_instance(app, id, None); }
}

fn seed_drag_value(ui: &mut egui::Ui, seed: &mut dz_core::library::SeedMut<'_>) {
    match seed {
        dz_core::library::SeedMut::U32(s) => { ui.add(egui::DragValue::new(*s)); }
        dz_core::library::SeedMut::U64(s) => { ui.add(egui::DragValue::new(*s)); }
    }
}

pub(super) fn seed_row(ui: &mut egui::Ui, hide: bool, mut seed: dz_core::library::SeedMut<'_>) {
    if hide { return; }
    row(ui, &t("Seed"), |ui| {
        seed_drag_value(ui, &mut seed);
        if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Another seed")).clicked() {
            seed.randomize();
        }
    });
}

/// Pinned header bar for a selected generator: Generate button and Seed with randomize button.
pub(crate) fn instance_pinned_bar(app: &mut App, ui: &mut egui::Ui, id: u64) {
    let Some(doc) = &mut app.doc else { return };
    let Some(g) = doc.world.generators.iter_mut().find(|g| g.id == id) else { return };
    let mut generate = false;
    ui.push_id(("gen_pinned", id), |ui| {
        ui.horizontal(|ui| {
            if ui.add(
                egui::Button::new(
                    egui::RichText::new(crate::icons::with(crate::icons::PLAY, &t("Generate")))
                        .color(crate::theme::pal().on_accent),
                )
                .fill(crate::theme::pal().accent),
            )
            .on_hover_text(t("Replaces what this generator made before."))
            .clicked()
            {
                generate = true;
            }
            if let Some(mut seed) = g.kind.seed_mut() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Another seed")).clicked() {
                        seed.randomize();
                    }
                    seed_drag_value(ui, &mut seed);
                    ui.label(egui::RichText::new(t("Seed")).color(crate::theme::pal().label));
                });
            }
        });
        if app.gen_queue.contains(&id) {
            ui.weak(crate::icons::with(crate::icons::CLOCK, &t("Waits for its turn")));
        }
        ui.separator();
    });
    if generate { run_generator(app, id); }
}

pub(crate) fn instance_details(app: &mut App, ui: &mut egui::Ui, id: u64) {
    ui.push_id(("gen_inst", id), |ui| instance_details_inner(app, ui, id, None, false));
}

fn instance_details_in_panel(app: &mut App, ui: &mut egui::Ui, id: u64) {
    ui.push_id(("gen_inst", id), |ui| instance_details_inner(app, ui, id, None, true));
}

/// Renders the full generator settings panel inline for a planned or existing item.
/// Returns `true` when any setting changed.
pub(super) fn edit_kind_inline(app: &mut App, ui: &mut egui::Ui, kind: &mut GeneratorKind, id: Option<u64>) -> bool {
    let user = if let GeneratorKind::Forest(f) = &*kind { f.user_presets.clone() } else { Vec::new() };
    let mut cx = context(app, &user);
    cx.can_pick = false;
    cx.hide_seed = false;
    cx.town = town_ui::panel_context(app, kind, id);
    cx.camp = camp_ui::panel_context(app, kind, id);
    cx.military = military_ui::panel_context(app, kind, id);
    cx.airfield = airfield_ui::panel_context(app, kind, id);
    cx.runway = runway_ui::panel_context(app, kind, id);
    cx.castle = castle_ui::panel_context(app, kind, id);
    let before = serde_json::to_string(kind).unwrap_or_default();
    ui.push_id(("inline_kind", id.unwrap_or(0)), |ui| {
        let _ = kind_ui(ui, kind, &cx);
    });
    let after = serde_json::to_string(kind).unwrap_or_default();
    before != after
}

/// The settings of a generator alone, for a step of the planner.
fn step_details(app: &mut App, ui: &mut egui::Ui, id: u64, step: dz_core::planner::Step) {
    ui.push_id(("gen_step", id), |ui| instance_details_inner(app, ui, id, Some(step), false));
}

fn instance_details_inner(app: &mut App, ui: &mut egui::Ui, id: u64, step: Option<dz_core::planner::Step>, pinned_top: bool) {
    let Some(doc) = &app.doc else { return };
    let Some(index) = doc.world.generators.iter().position(|g| g.id == id) else { app.selected_generator = None; return };
    let user = if let GeneratorKind::Forest(f) = &doc.world.generators[index].kind { f.user_presets.clone() } else { Vec::new() };
    let mut cx = context(app, &user);
    cx.can_pick = true;
    cx.hide_seed = pinned_top;
    cx.biomes = biomes_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    if let Some(p) = &mut cx.places { p.in_plan = step.is_some(); }
    if let Some(b) = &mut cx.biomes { b.only_water = step == Some(dz_core::planner::Step::Water); }
    cx.landform = landform_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.town = town_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.places = places_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.roads = road_plan_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.rails = rail_plan_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.camp = camp_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.military = military_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.airfield = airfield_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.runway = runway_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    cx.castle = castle_ui::panel_context(app, &doc.world.generators[index].kind, Some(id));
    let shape_layers: Vec<String> = doc.world.shape_layers.iter().map(|l| l.name.clone()).collect();
    let selected_shape = app.shape.selection.iter().next().copied().and_then(|(l, s)| Some((doc.world.shape_layers.get(l)?.name.clone(), s)));
    let routes: Vec<(u64, String)> = doc.world.routes.iter().map(|r| (r.id, r.name.clone())).chain(app.net.roads.iter().map(|r| (r.id, r.name.clone()))).collect();
    let selected_route = crate::road_net_ui::selected_road(app);
    // Where a place drawn as a polygon goes when it is given by a point instead.
    let middle = {
        let all: Vec<[f32; 2]> = target_shapes(&doc.world, &doc.world.generators[index].target, ShapeKind::Polygon).into_iter().flat_map(|s| s.points).collect();
        let half = doc.world.meta.size_m() * 0.5;
        if all.is_empty() { [half, half] } else { all.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / all.len() as f32, a[1] + p[1] / all.len() as f32]) }
    };
    let doc = app.doc.as_mut().unwrap();
    let g = &mut doc.world.generators[index];
    let old_target = g.target.clone();
    let mut generate = false;
    // The name, the main action and the buttons at the bottom stay in sight during a search.
    if step.is_none() { details_search::keep(ui, |ui| {
    row(ui, &t("Name"), |ui| { ui.add(egui::TextEdit::singleline(&mut g.name).desired_width((ui.available_width() - 6.0).max(40.0))); });
    let mut made = format!("{} · {}", t(g.kind.type_name()), tf("{0} objects", &[&g.objects.len().to_string()]));
    if !g.removed.is_empty() { made = format!("{made} · {}", tf("{0} objects removed", &[&g.removed.len().to_string()])); }
    ui.weak(made);
    // The main action first, where it is found without scrolling.
    if !pinned_top {
        if ui.add(egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::PLAY, &t("Generate"))).color(crate::theme::pal().on_accent)).fill(crate::theme::pal().accent)).on_hover_text(t("Replaces what this generator made before.")).clicked() { generate = true; }
        if app.gen_queue.contains(&id) { ui.weak(crate::icons::with(crate::icons::CLOCK, &t("Waits for its turn"))); }
    }
    }); }
    match g.kind.target_kind() {
        _ if step.is_some() => {}
        TargetKind::Point => {
            if let GenTarget::Point(p) = &mut g.target {
                row(ui, "X", |ui| { ui.add(egui::DragValue::new(&mut p[0]).speed(1.0)); });
                row(ui, "Z", |ui| { ui.add(egui::DragValue::new(&mut p[1]).speed(1.0)); });
            }
        }
        TargetKind::Map => {}
        kind => {
            if let (TargetKind::Place | TargetKind::PointOrLine, GenTarget::Point(p)) = (kind, &mut g.target) {
                row(ui, "X", |ui| { ui.add(egui::DragValue::new(&mut p[0]).speed(1.0)); });
                row(ui, "Z", |ui| { ui.add(egui::DragValue::new(&mut p[1]).speed(1.0)); });
            }
            let shown = match &g.target {
                GenTarget::Route(id) => routes.iter().find(|r| r.0 == *id).map(|r| r.1.clone()).or_else(|| app.net.road_of(*id).map(|r| r.name.clone())).unwrap_or_default(),
                GenTarget::Map => t("Whole map"),
                GenTarget::Layer(l) => l.clone(),
                GenTarget::Shape { layer, index } => format!("{layer} #{}", index + 1),
                GenTarget::Point(_) => t(if kind == TargetKind::PointOrLine { "A point" } else { "A point with a radius" }),
            };
            row(ui, &t("Works on"), |ui| {
                egui::ComboBox::from_id_salt("target").selected_text(shown).show_ui(ui, |ui| {
                    if matches!(kind, TargetKind::Area | TargetKind::Any) { ui.selectable_value(&mut g.target, GenTarget::Map, t("Whole map")); }
                    if matches!(kind, TargetKind::Place | TargetKind::PointOrLine) && ui.selectable_label(matches!(g.target, GenTarget::Point(_)), t(if kind == TargetKind::PointOrLine { "A point" } else { "A point with a radius" })).clicked() && !matches!(g.target, GenTarget::Point(_)) {
                        g.target = GenTarget::Point(middle);
                    }
                    for l in &shape_layers { ui.selectable_value(&mut g.target, GenTarget::Layer(l.clone()), l); }
                    if matches!(kind, TargetKind::Line | TargetKind::PointOrLine | TargetKind::Any) {
                        for (id, name) in &routes { ui.selectable_value(&mut g.target, GenTarget::Route(*id), name); }
                    }
                });
            });
            if matches!(kind, TargetKind::Line | TargetKind::PointOrLine | TargetKind::Any) && ui.add_enabled_ui(selected_route.is_some(), |ui| crate::theme::button(ui, t("Use selected route"))).inner.clicked() {
                if let Some(id) = selected_route { g.target = GenTarget::Route(id); }
            }
            if ui.add_enabled_ui(selected_shape.is_some(), |ui| crate::theme::button(ui, t("Use selected shape"))).inner.clicked() {
                if let Some((layer, index)) = selected_shape { g.target = GenTarget::Shape { layer, index }; }
            }
        }
    }
    if let (GenTarget::Point(old_p), GenTarget::Point(new_p)) = (&old_target, &g.target) {
        if old_p != new_p {
            let (old_p, new_p) = (*old_p, *new_p);
            dz_core::planner::sync_moved_generator(&mut doc.world, id, old_p, new_p);
        }
    }
    let g = &mut doc.world.generators[index];
    if step.is_none() { ui.separator(); }
    let snow = matches!(g.kind, GeneratorKind::Snow(_));
    let ivy = matches!(g.kind, GeneratorKind::Ivy(_));
    let biome_names = biomes_ui::names(&g.kind);
    let is_planned_site_kind = matches!(
        g.kind,
        GeneratorKind::Airfield(_)
            | GeneratorKind::Castle(_)
            | GeneratorKind::Military(_)
            | GeneratorKind::SummerCamp(_)
            | GeneratorKind::Underground(_)
    );
    let kind_before = is_planned_site_kind
        .then(|| serde_json::to_string(&g.kind).unwrap_or_default());
    if kind_ui(ui, &mut g.kind, &cx) { app.sampling = Some(id); }
    let sync_kind = kind_before.is_some_and(|before| serde_json::to_string(&g.kind).unwrap_or_default() != before);
    if sync_kind {
        dz_core::planner::sync_edited_generator(&mut doc.world, id);
    }
    let g = &mut doc.world.generators[index];
    if matches!(g.kind, GeneratorKind::Lakes(_)) && app.lakes_preview.for_id == id {
        if app.lakes_preview.busy() {
            ui.weak(t("Finding hollows..."));
        } else if app.lakes_preview.ready {
            let n = app.lakes_preview.lakes.len();
            let ha: f32 = app.lakes_preview.lakes.iter().map(|l| l.hectares).sum();
            ui.weak(tf("Preview: {0} hollows ({1} ha)", &[&n.to_string(), &format!("{ha:.1}")]));
        }
    }
    let renamed = biomes_ui::names(&g.kind);
    if renamed != biome_names { biomes_ui::follow_names(&mut doc.world, &biome_names, &renamed); }
    let g = &mut doc.world.generators[index];
    // Textures from outside the work drive go into the project, so the others have them too.
    let mut failed = None;
    if let GeneratorKind::Snow(s) = &mut g.kind {
        for path in [&mut s.texture, &mut s.finish.normal, &mut s.finish.shine] {
            let file = std::path::PathBuf::from(path.trim());
            if file.is_absolute() && file.is_file() {
                match dz_core::pictures::import(&mut doc.world.pictures, &file) {
                    Ok(kind) => *path = kind,
                    Err(e) => {
                        path.clear();
                        failed = Some(format!("{e:#}"));
                    }
                }
            }
        }
    }
    if let Some(e) = failed { app.error(e); }
    // What gets no snow or ivy is kept with the map, for all of its generators.
    if snow { crate::skip_lists::list_ui(app, ui, crate::skip_lists::SkipList::Snow); }
    if ivy { crate::skip_lists::list_ui(app, ui, crate::skip_lists::SkipList::Ivy); }
    if let Some(bi) = cx.picked_biome.take() {
        request_biome_apply(app, bi, crate::app::BiomeApplyTarget::Instance(id, bi));
    }
    biomes_ui::apply(app, biomes_ui::Owner::Map(id), &cx);
    landform_ui::apply(app, &cx);
    places_ui::apply(app, id, &cx);
    if app.doc.as_ref().is_some_and(|d| d.world.generators.iter().any(|g| g.id == id && matches!(g.kind, GeneratorKind::Places(_)))) {
        places_ui::edit_selected_place(app, ui, id);
    }
    road_plan_ui::apply(app, id, &cx);
    rail_plan_ui::apply(app, id, &cx);
    if let Some(k) = cx.pick.take() {
        app.pick_opening = Some((id, k));
        app.mode = crate::app::Mode::Select;
        app.status = t("Click on the fence where the opening goes. Esc cancels.");
    }
    if app.pick_opening.is_some_and(|p| p.0 == id) {
        details_search::keep(ui, |ui| ui.colored_label(crate::theme::pal().accent, t("Click on the fence where the opening goes. Esc cancels.")));
    }
    keep_forest_presets(&mut app.library, &mut app.lib_dirty, cx.loaded.take());
    if let Some(d) = &mut app.doc { d.history.revision += ui.ctx().input(|i| u64::from(i.pointer.any_released())); }
    if step.is_some() { return; }
    details_search::keep(ui, |ui| {
        ui.separator();
        ui.horizontal_wrapped(|ui| instance_buttons(app, ui, id));
    });
    if generate { run_generator(app, id); }
}

fn instance_buttons(app: &mut App, ui: &mut egui::Ui, id: u64) {
    if crate::theme::button(ui, t("Select objects")).clicked() { select_objects(app, id); }
    if crate::theme::button(ui, t("Save as preset")).clicked() { save_as_preset(app, id); }
    if crate::theme::button(ui, t("Duplicate")).clicked() { duplicate_instance(app, id); }
    if crate::theme::button(ui, egui::RichText::new(crate::icons::with(crate::icons::TRASH, &t("Delete generator..."))).color(crate::theme::pal().danger)).on_hover_text(t("Removes the generator and what it made; asks what of it to keep.")).clicked() { crate::deleting::request(app, crate::deleting::Target::Generator(id)); }
}

/// Rows of the generators in the outliner.
pub fn outliner_rows(app: &mut App, ui: &mut egui::Ui, rows: &[(u64, String, &'static str, usize)], filter: &str) {
    let mut action: Option<(u64, u8)> = None;
    let mut fly = None;
    let mut reorder: Option<(u64, usize)> = None;
    let mut rename: Option<(u64, String)> = None;
    let mut start_rename: Option<(u64, String)> = None;
    let mut cancel_rename = false;
    let total = app.doc.as_ref().map(|d| d.world.generators.len()).unwrap_or(0);
    for (id, name, kind, count) in rows.iter().filter(|r| r.1.to_ascii_lowercase().contains(filter)) {
        let vec_idx = app.doc.as_ref().and_then(|d| d.world.generators.iter().position(|g| g.id == *id)).unwrap_or(0);
        let row_resp = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if filter.is_empty() && total > 1 {
                crate::theme::drag_grip(ui, crate::theme::OutlinerDrag::Generator(*id), &t("Drag to reorder"));
            }
            if let Some((_, text)) = app.outliner_rename.as_mut().filter(|(t, _)| *t == crate::app::OutlinerRenameTarget::Generator(*id)) {
                let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                edit.request_focus();
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel_rename = true;
                } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    rename = Some((*id, text.clone()));
                }
                return;
            }
            let row = crate::theme::list_row(ui, app.selected_generator == Some(*id), crate::icons::MAGIC_WAND, crate::theme::pal().kind_generator, format!("{name}  ·  {}", t(kind)), &count.to_string());
            if row.clicked() { action = Some((*id, 0)); }
            row.context_menu(|ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let spot = app.doc.as_ref().and_then(|d| dz_core::goto::generator_spot(&d.world, d.world.generators.iter().find(|g| g.id == *id)?));
                if let Some(s) = crate::goto::menu(ui, spot) { fly = Some(s); }
                if ui.button(crate::icons::with(crate::icons::PENCIL_SIMPLE, &t("Rename"))).clicked() {
                    let raw = app.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == *id)).map(|g| g.name.clone()).unwrap_or_default();
                    start_rename = Some((*id, raw));
                    ui.close_menu();
                }
                if total > 1 {
                    if ui.add_enabled(vec_idx > 0, egui::Button::new(crate::icons::with(crate::icons::ARROW_UP, &t("Move up")))).clicked() { reorder = Some((*id, vec_idx - 1)); ui.close_menu(); }
                    if ui.add_enabled(vec_idx + 1 < total, egui::Button::new(crate::icons::with(crate::icons::ARROW_DOWN, &t("Move down")))).clicked() { reorder = Some((*id, vec_idx + 1)); ui.close_menu(); }
                    ui.separator();
                }
                for (code, label) in [(1u8, "Generate"), (2, "Select objects"), (3, "Duplicate"), (4, "Save as preset"), (5, "Delete generator...")] {
                    if ui.button(t(label)).clicked() { action = Some((*id, code)); ui.close_menu(); }
                }
                crate::team_ui::author_menu(app, ui, *id);
            });
        }).response;
        if filter.is_empty() && total > 1 {
            if let Some((crate::theme::OutlinerDrag::Generator(drag_id), after)) = crate::theme::dnd_reorder_slot(ui, row_resp.rect, |p| matches!(p, crate::theme::OutlinerDrag::Generator(_))) {
                if drag_id != *id {
                    if let Some(from_vec) = app.doc.as_ref().and_then(|d| d.world.generators.iter().position(|g| g.id == drag_id)) {
                        let to_vec = crate::theme::reorder_target(from_vec, vec_idx, after, total, false);
                        reorder = Some((drag_id, to_vec));
                    }
                }
            }
        }
    }
    if cancel_rename {
        app.outliner_rename = None;
    } else if let Some((id, new_name)) = rename {
        app.outliner_rename = None;
        let trimmed = new_name.trim();
        if !trimmed.is_empty() {
            if let Some(d) = app.doc.as_mut() {
                let before = d.world.generators.clone();
                if let Some(g) = d.world.generators.iter_mut().find(|g| g.id == id) {
                    if g.name != trimmed {
                        g.name = trimmed.to_string();
                        d.history.push(t("Rename"), dz_core::edit::Change::Generators(before));
                    }
                }
            }
        }
    } else if let Some((id, raw)) = start_rename {
        app.outliner_rename = Some((crate::app::OutlinerRenameTarget::Generator(id), raw));
    }
    if let Some((id, to_idx)) = reorder {
        if let Some(d) = app.doc.as_mut() {
            let before = d.world.generators.clone();
            if d.world.move_generator(id, to_idx) {
                d.history.push(t("Reorder generators"), dz_core::edit::Change::Generators(before));
            }
        }
    }
    if let Some(s) = fly { crate::goto::fly_to(app, s); }
    if let Some((id, code)) = action {
        if code == 0 || code == 2 { app.leave_browser(); }
        match code {
            0 => {
                app.selected_generator = Some(id);
                app.selected_modifiers.clear();
            }
            1 => run_generator(app, id),
            2 => select_objects(app, id),
            3 => duplicate_instance(app, id),
            4 => save_as_preset(app, id),
            _ => crate::deleting::request(app, crate::deleting::Target::Generator(id)),
        }
    }
}

fn select_objects(app: &mut App, id: u64) {
    let Some(d) = app.doc.as_ref() else { return };
    app.selection = dz_core::owned::own(&d.world, id).objects.into_iter().collect();
    app.selection_rev += 1;
    app.mode = Mode::Select;
}

/// Changes the settings `now` by those in `text`, a JSON object, for scripted runs. What is
/// wrong with them is written under `name`.
fn set_json<T: serde::Serialize + serde::de::DeserializeOwned>(now: &mut T, text: &str, name: &str) {
    let (Ok(mut all), Ok(serde_json::Value::Object(new))) = (serde_json::to_value(&*now), serde_json::from_str(text)) else {
        eprintln!("{name} bad settings");
        return;
    };
    for (k, v) in new { all[k] = v; }
    match serde_json::from_value(all) {
        Ok(v) => *now = v,
        Err(e) => eprintln!("{name} {e}"),
    }
}

fn save_as_preset(app: &mut App, id: u64) {
    let Some(g) = app.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).cloned() else { return };
    let new = new_id();
    let mut kind = g.kind;
    if let GeneratorKind::Biomes(b) = &mut kind { b.leave_map(); }
    if let GeneratorKind::Places(p) = &mut kind { (p.places, p.gone, p.chosen) = Default::default(); }
    if let GeneratorKind::Roads(r) = &mut kind { (r.edits, r.added) = Default::default(); }
    if let GeneratorKind::Railways(r) = &mut kind { (r.edits, r.added, r.selected_places, r.stop_moves) = Default::default(); }
    app.library.generators.push(GeneratorPreset { id: new, name: g.name, folder: String::new(), kind });
    app.lib_dirty = true;
    app.info(t("Saved in the generator library"));
}

fn duplicate_instance(app: &mut App, id: u64) {
    let Some(doc) = &mut app.doc else { return };
    let Some(mut g) = doc.world.generators.iter().find(|g| g.id == id).cloned() else { return };
    let before = doc.world.generators.clone();
    g.id = new_id();
    g.name = format!("{} 2", g.name);
    // What the first one made stays its own.
    g.objects.clear();
    g.removed.clear();
    g.holes.clear();
    g.routes.clear();
    g.net_roads.clear();
    if let GeneratorKind::Places(p) = &mut g.kind { p.forget_made(); }
    (g.modifier, g.mask_modifier, g.sat_modifier, g.river_modifier) = (None, None, None, None);
    app.selected_generator = Some(g.id);
    doc.world.generators.push(g);
    doc.history.push(t("Duplicate"), Change::Generators(before));
}

/// Puts a library generator into the project. It works on what it was dropped on, the
/// selected shape or road or, for what needs nothing, the whole map.
pub fn add_instance(app: &mut App, preset: u64, drop: Option<Dropped>) {
    let Some(p) = app.built_in.iter().chain(app.library.generators.iter()).find(|g| g.id == preset).cloned() else { return };
    let name = if p.folder == BUILT_IN { t(&p.name) } else { p.name.clone() };
    add_kind(app, p.kind, name, drop);
}

/// A forest generator using one preset of the library.
pub fn add_forest(app: &mut App, preset: &str, drop: Option<Dropped>) {
    let forest = ForestGen { preset: preset.to_string(), ..Default::default() };
    add_kind(app, GeneratorKind::Forest(Box::new(forest)), preset.to_string(), drop);
}

/// Adds a `Surface painting` generator pre-filled from a built-in biome, matched to the open
/// project's surface layers and sea level (prompting to add missing layers when needed).
/// Takes the surface rules of a biome over into `target`, or opens a dialog asking which missing layers to add first.
pub fn request_biome_apply(app: &mut App, biome_index: usize, target: crate::app::BiomeApplyTarget) {
    let Some(b) = dz_core::biomes::get(&app.library.biomes, biome_index) else { return };
    let Some(doc) = &app.doc else { return };
    let m = dz_core::biomes::build_rules(&doc.world, b);
    let name = biomes_ui::name_of(b);
    if m.missing.is_empty() {
        finish_biome_apply(app, target, Vec::new(), Vec::new());
    } else {
        let drive = &app.settings.tools.work_drive;
        let items = m.missing.into_iter().map(|ms| {
            let exists = drive.join(&ms.material).is_file();
            crate::app::BiomeLayerChoice { missing: ms, add: exists, exists, replace: String::new() }
        }).collect();
        app.dialog = crate::app::Dialog::BiomeLayers(crate::app::BiomeLayersDialog { name, target, items });
    }
}

/// Adds any chosen missing surface layers, applies any existing-layer remaps, then goes on with
/// what needed them.
pub fn finish_biome_apply(
    app: &mut App,
    target: crate::app::BiomeApplyTarget,
    to_add: Vec<dz_core::biomes::MissingSurface>,
    remaps: Vec<(String, String)>,
) {
    if !to_add.is_empty() {
        let mut added = 0usize;
        let mut full = false;
        if let Some(d) = &mut app.doc {
            let before = d.world.layers.clone();
            for ms in to_add {
                if d.world.add_surface_layer(ms.name, ms.texture, ms.material).is_none() {
                    full = true;
                    break;
                }
                added += 1;
            }
            if added > 0 {
                d.history.push(t("Add surface layers"), dz_core::edit::Change::SurfaceLayers(before));
            }
        }
        if full {
            app.warn(t("A project holds at most 255 surfaces"));
        }
        if added > 0 {
            app.push_palette();
            app.reload_layer_textures();
        }
    }
    let biome_index = match target {
        crate::app::BiomeApplyTarget::Run(id) => {
            if !remaps.is_empty() {
                if let Some(d) = &mut app.doc {
                    if let Some(GeneratorKind::Biomes(b)) = d.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                        b.remap_surfaces(&remaps);
                    }
                    d.history.revision += 1;
                }
            }
            return biomes_ui::go_on(app, id);
        }
        crate::app::BiomeApplyTarget::Plan(id) => {
            if !remaps.is_empty() {
                if let Some(d) = &mut app.doc {
                    if let Some(GeneratorKind::Biomes(b)) = d.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                        b.remap_surfaces(&remaps);
                    }
                    d.history.revision += 1;
                }
            }
            return biomes_ui::decline_rest(app, id);
        }
        crate::app::BiomeApplyTarget::PlantFloors => {
            for (mat, layer) in remaps {
                app.plant_floor_remaps.insert(mat.to_ascii_lowercase(), layer);
            }
            return crate::maskmods::plant_floors_go_on(app);
        }
        crate::app::BiomeApplyTarget::Instance(_, b) | crate::app::BiomeApplyTarget::LibraryGenerator(_, b) => b,
    };
    let Some(mut b) = dz_core::biomes::get(&app.library.biomes, biome_index).cloned() else { return };
    if !remaps.is_empty() {
        dz_core::biomes::remap_biome_surfaces(&mut b, &remaps);
    }
    let Some(doc) = &app.doc else { return };
    let m = dz_core::biomes::build_rules(&doc.world, &b);
    let name = biomes_ui::name_of(&b);
    let count = m.rules.len().to_string();
    let msg = if m.missing.is_empty() {
        tf("Applied {0} ({1} rules)", &[&name, &count])
    } else {
        let skipped = m.missing.iter().map(|r| t(&r.role)).collect::<Vec<_>>().join(", ");
        tf("Applied {0} ({1} rules; no matching layer for: {2})", &[&name, &count, &skipped])
    };
    match target {
        crate::app::BiomeApplyTarget::Run(_) | crate::app::BiomeApplyTarget::Plan(_) | crate::app::BiomeApplyTarget::PlantFloors => {}
        crate::app::BiomeApplyTarget::Instance(id, _) => {
            if let Some(doc) = &mut app.doc {
                if let Some(g) = doc.world.generators.iter_mut().find(|g| g.id == id) {
                    if let GeneratorKind::SurfacePaint { rules, .. } = &mut g.kind {
                        *rules = m.rules;
                        doc.history.revision += 1;
                    }
                }
            }
        }
        crate::app::BiomeApplyTarget::LibraryGenerator(id, _) => {
            if let Some(g) = app.library.generators.iter_mut().find(|g| g.id == id) {
                if let GeneratorKind::SurfacePaint { rules, .. } = &mut g.kind {
                    *rules = m.rules;
                    app.lib_dirty = true;
                }
            }
        }
    }
    app.info(msg);
}

/// The library generator `preset` (or forest preset `forest`) as it would be added.
fn kind_of(app: &App, preset: u64) -> Option<GeneratorKind> {
    app.built_in.iter().chain(app.library.generators.iter()).find(|g| g.id == preset).map(|g| g.kind.clone())
}

/// What a generator of this kind would work on, dropped as `drop` (or added with no drop).
/// An error says why it cannot be added.
pub(crate) fn resolve_target(app: &App, kind: &GeneratorKind, drop: Option<Dropped>) -> Result<GenTarget, String> {
    let Some(doc) = &app.doc else { return Err(String::new()) };
    let selected_route = crate::road_net_ui::selected_road(app);
    let shape_at = drop.and_then(|d| d.shape).or_else(|| app.shape.selection.iter().next().copied());
    let wants = kind.target_kind();
    let usable = shape_at.and_then(|(l, s)| {
        let layer = doc.world.shape_layers.get(l)?;
        let shape = layer.shapes.get(s)?;
        let fits = match wants {
            TargetKind::Area => shape.kind == ShapeKind::Polygon,
            // Dropped beside a selected polygon it goes where it was dropped.
            TargetKind::Place => shape.kind == ShapeKind::Polygon && drop.is_none_or(|d| d.shape.is_some()),
            TargetKind::Line | TargetKind::PointOrLine | TargetKind::Any => shape.kind != ShapeKind::Point,
            _ => false,
        };
        fits.then(|| GenTarget::Shape { layer: layer.name.clone(), index: s })
    });
    let on_route = drop.and_then(|d| d.route).or(selected_route).filter(|_| matches!(wants, TargetKind::Line | TargetKind::PointOrLine | TargetKind::Any)).map(GenTarget::Route);
    // Dropped on a road, the road wins over a shape that merely happens to be selected.
    let usable = if drop.is_some_and(|d| d.route.is_some() && d.shape.is_none()) { on_route.clone().or(usable) } else { usable.or(on_route) };
    Ok(match (wants, usable, drop) {
        (_, Some(t), _) => t,
        (TargetKind::Point | TargetKind::Place | TargetKind::PointOrLine, _, Some(d)) => GenTarget::Point(d.at),
        (TargetKind::Point | TargetKind::Place | TargetKind::PointOrLine, _, None) => { let s = doc.world.meta.size_m(); GenTarget::Point([s * 0.5, s * 0.5]) }
        (TargetKind::Area | TargetKind::Map | TargetKind::Any, _, _) => GenTarget::Map,
        // Those that dress roads follow all roads of their kind on the whole map.
        (TargetKind::Line, _, _) if matches!(kind, GeneratorKind::Roadside(_) | GeneratorKind::Wrecks(_) | GeneratorKind::TreeAlley(_) | GeneratorKind::Roadblock(_) | GeneratorKind::BendLine(_)) => GenTarget::Map,
        (TargetKind::Line, _, _) => return Err(t("Drop this generator on a line or a road, or select one first")),
    })
}

/// What a generator dragged from a library would work on if dropped now, said in words, with
/// the lines it would follow. `Err` when it could not be dropped here.
pub(crate) fn drop_hint(app: &App, drag: &LibDrag, drop: Dropped) -> Option<(Result<String, String>, Vec<Vec<[f32; 2]>>)> {
    let kind = match drag {
        LibDrag::Generator(id) => kind_of(app, *id)?,
        LibDrag::ForestPreset(name) => GeneratorKind::Forest(Box::new(ForestGen { preset: name.clone(), ..Default::default() })),
        LibDrag::SurfaceBiome(i) => {
            if let Some((text, lines)) = biomes_ui::drop_hint(app, *i, drop) { return Some((Ok(text), lines)); }
            GeneratorKind::Biomes(Default::default())
        }
        _ => return None,
    };
    let w = &app.doc.as_ref()?.world;
    let target = match resolve_target(app, &kind, Some(drop)) {
        Ok(t) => t,
        Err(e) => return Some((Err(e), Vec::new())),
    };
    let text = match &target {
        GenTarget::Route(id) => tf("On the road {0}", &[&w.road_line(*id).map(|r| r.name).unwrap_or_default()]),
        GenTarget::Shape { layer, index } => {
            let picked = drop.shape.and_then(|(l, s)| Some((w.shape_layers.get(l)?.name.clone(), s))) == Some((layer.clone(), *index));
            let name = format!("{layer} #{}", index + 1);
            // The wrecks and decals do not follow the outline of a polygon: they fill its roads.
            let what = if zone_of_roads(w, &kind, &target) { tf("On the roads inside the shape {0}", &[&name]) } else { tf("On the shape {0}", &[&name]) };
            if picked { what } else { format!("{what} ({})", t("selected")) }
        }
        GenTarget::Map => t("On the whole map"),
        GenTarget::Layer(l) if zone_of_roads(w, &kind, &target) => tf("On the roads inside the polygons of the layer {0}", &[l]),
        GenTarget::Layer(l) => tf("On the layer {0}", &[l]),
        GenTarget::Point(_) => t("At this point"),
    };
    let lines = match &target {
        GenTarget::Map | GenTarget::Point(_) => Vec::new(),
        _ => target_lines(w, &target),
    };
    Some((Ok(text), lines))
}

/// Whether a generator of this kind on `target` works on the roads inside its polygons.
fn zone_of_roads(w: &World, kind: &GeneratorKind, target: &GenTarget) -> bool {
    matches!(kind, GeneratorKind::Wrecks(_)) && !target.shapes(w, ShapeKind::Polygon).is_empty()
}

fn add_kind(app: &mut App, kind: GeneratorKind, name: String, drop: Option<Dropped>) {
    let target = match resolve_target(app, &kind, drop) {
        Ok(t) => t,
        Err(e) => {
            if !e.is_empty() { app.warn(e); }
            return;
        }
    };
    let Some(doc) = &mut app.doc else { return };
    let mut kind = kind;
    if let GeneratorKind::Places(p) = &mut kind {
        // The built-in one has as many places as suit the map.
        let usual = dz_core::places::PlacesGen::default();
        if (p.cities, p.towns, p.villages, p.hamlets) == (usual.cities, usual.towns, usual.villages, usual.hamlets) { p.fit_counts(&doc.world); }
    }
    let before = doc.world.generators.clone();
    let id = new_id();
    let run = target != GenTarget::Map && match &kind {
        GeneratorKind::Settlement(s) => !s.buildings.is_empty(),
        GeneratorKind::Scatter(s) => !s.models.is_empty() || s.preset.is_some(),
        GeneratorKind::Area(g) => !g.objects.models.is_empty() || g.objects.preset.is_some(),
        GeneratorKind::Line(g) => !g.objects.models.is_empty() || g.objects.preset.is_some(),
        GeneratorKind::Fence(g) => !g.model.is_empty() || g.preset.is_some(),
        GeneratorKind::BendLine(g) => !g.model.is_empty() || g.preset.is_some(),
        _ => true,
    };
    doc.world.generators.push(GeneratorInstance::new(id, name, kind, target));
    doc.history.push(t("Add generator"), Change::Generators(before));
    app.selected_generator = Some(id);
    app.selected_modifiers.clear();
    // A new biome generator first shows what it would lay out.
    (app.biomes.show, app.biomes.show_water) = (true, true);
    app.roads.show = true;
    app.rails.show = true;
    if run { run_generator(app, id); }
}

/// Lines a generator can follow: roads, polylines, and the outlines of polygons.
/// The lines a fence generator lays its fence along, as it lays it.
pub(crate) fn fence_lines(w: &World, g: &dz_core::library::GeneratorInstance) -> Vec<Vec<[f32; 2]>> {
    let GeneratorKind::Fence(f) = &g.kind else { return Vec::new() };
    target_lines(w, &g.target).iter().map(|l| gen::prepare_line(l, &f.line)).filter(|l| l.len() >= 2).collect()
}

/// Places the waiting opening where the fence passes nearest to `at`, and lays the fence again.
pub fn place_opening(app: &mut App, at: [f32; 2]) {
    let Some((id, k)) = app.pick_opening.take() else { return };
    let Some(d) = app.doc.as_mut() else { return };
    let Some(g) = d.world.generators.iter().find(|g| g.id == id).cloned() else { return };
    let best = fence_lines(&d.world, &g).iter().filter_map(|line| gen::nearest_along(line, at)).min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((off, along)) = best else { return };
    if off > 30.0 {
        app.warn(t("Click nearer to the fence"));
        app.pick_opening = Some((id, k));
        return;
    }
    if let Some(GeneratorKind::Fence(f)) = d.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
        if let Some(o) = f.openings.get_mut(k) { o.at = (along * 10.0).round() / 10.0; }
    }
    d.history.revision += 1;
    run_generator(app, id);
}

fn target_lines(w: &World, target: &GenTarget) -> Vec<Vec<[f32; 2]>> {
    if let GenTarget::Route(id) = target {
        return w.road_line(*id).map(|r| r.on_ground).unwrap_or_default();
    }
    let mut out: Vec<Vec<[f32; 2]>> = target_shapes(w, target, ShapeKind::Polyline).into_iter().map(|s| s.points).collect();
    for s in target_shapes(w, target, ShapeKind::Polygon) {
        let mut ring = s.points;
        ring.push(ring[0]);
        out.push(ring);
    }
    out
}

fn target_shapes(w: &World, target: &GenTarget, kind: ShapeKind) -> Vec<MapShape> {
    target.shapes(w, kind)
}

/// Runs a generator, or puts it in the queue while a task runs; what it made before is replaced.
pub fn run_generator(app: &mut App, id: u64) {
    let busy = app.task.is_some();
    let writes = app.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).is_some_and(|g| g.kind.writes_files());
    start_generator(app, id);
    if !busy {
        app.task_is_generator(writes);
        app.planner.started = app.task.is_some().then_some(id);
    }
}

fn start_generator(app: &mut App, id: u64) {
    app.ensure_mod_layers();
    let Some(doc) = &app.doc else { return };
    let Some(g) = doc.world.generators.iter().find(|g| g.id == id).cloned() else { return };
    // Plants are looked up in the list of models, which is still being read just after the
    // start: without it none would be found, so the run waits its turn.
    if app.assets_rx.is_some() && matches!(g.kind, GeneratorKind::Biomes(_) | GeneratorKind::Forest(_)) {
        app.queue_generator(id);
        app.status = t("Waiting for the list of models...");
        return;
    }
    // While something else is made, the run waits its turn; it then works on what that left and
    // with the settings the generator has by then.
    if app.task.is_some() {
        app.info(tf("{0} waits for its turn", &[&g.name]));
        app.queue_generator(id);
        return;
    }
    if matches!(g.kind, GeneratorKind::Biomes(_)) { return biomes_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Landform(_)) { return landform_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Town(_)) { return town_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Places(_)) { return places_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Roads(_)) { return road_plan_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Railways(_)) { return rail_plan_ui::run(app, id); }
    if let GeneratorKind::PowerNet(p) = &g.kind { return run_power_net(app, id, g.name.clone(), (**p).clone()); }
    if matches!(g.kind, GeneratorKind::SummerCamp(_)) { return camp_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Military(_)) { return military_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Airfield(_)) { return airfield_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Runway(_)) { return runway_ui::run(app, id); }
    if matches!(g.kind, GeneratorKind::Castle(_)) { return castle_ui::run(app, id); }
    let label = g.name.clone();
    let mut lite = doc.world.lite();
    let db = app.db.clone();
    let assets = app.assets.clone();
    let presets = app.all_object_presets();
    let library_forest = app.library.all_forest_presets();
    let world = &doc.world;
    let polygons = target_shapes(world, &g.target, ShapeKind::Polygon);
    let lines = target_lines(world, &g.target);
    let g_target = g.target.clone();
    if g.target != GenTarget::Map && !matches!(g.target, GenTarget::Point(_)) && polygons.is_empty() && lines.is_empty() {
        app.warn(t("The shape this generator works on no longer exists"));
        return;
    }
    if app.ground_locked() && g.kind.shapes_ground_only() {
        app.warn(t("This generator only changes the ground or its surfaces, which a map of the game keeps as the game has them."));
        return;
    }
    match g.kind {
        GeneratorKind::Forest(f) => {
            let zones: Vec<(usize, String)> = f.zones.iter().filter_map(|(l, p)| Some((world.layer_index(l)?, p.clone()))).collect();
            let wants_filter = f.color_filter.as_ref().is_some_and(|c| !c.samples.is_empty());
            let mut shapes = polygons;
            if shapes.is_empty() && g.target == GenTarget::Map && (wants_filter || (zones.is_empty() && f.project.areas.is_empty())) {
                let s = world.meta.size_m();
                shapes.push(MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: vec![[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]], attributes: Vec::new() });
            }
            let areas = if shapes.is_empty() { Vec::new() } else { vec![(ShapeLayer { name: g.name.clone(), visible: true, shapes }, f.preset.clone())] };
            let layer_shapes = areas.first().map(|a: &(ShapeLayer, String)| a.0.clone());
            let layers = f.layers.clone();
            let satellite = world.satellite.as_ref().filter(|_| wants_filter || gen::forest_needs_satellite(&f.project)).map(gen::satellite_for_forest);
            let mut forest = *f;
            for p in library_forest {
                if !forest.user_presets.iter().any(|x| x.name == p.name) { forest.user_presets.push(p); }
            }
            let skip_surfaces: Vec<(usize, f32)> = forest.skip_surfaces.iter().filter_map(|(l, m)| Some((world.layer_index(l)?, *m))).collect();
            let keep_out_raw = (forest.avoid_roads.is_some() || forest.avoid_buildings.is_some()).then(|| {
                let buildings = forest.avoid_buildings.map(|_| buildings_raw(world));
                let roads = if forest.avoid_roads.is_some() { world.road_lines().into_iter().map(|r| r.line).collect() } else { Vec::new() };
                (roads, forest.avoid_roads.unwrap_or(0.0), buildings, forest.avoid_buildings.unwrap_or(0.0))
            });
            let ground = forest.ground.clone();
            let species_layers = forest.project.species_layers.clone();
            let library = ground.enabled.then(|| app.library.clone());
            let locked = app.ground_locked();
            let start_rev = doc.history.revision;
            let earlier = g.mask_modifier.filter(|m| world.mask_mods.position(*m).is_some());
            if ground.enabled && !locked && earlier.is_some() {
                lite.mask_mods = world.mask_mods.clone();
            }
            let mut req = gen::ForestRequest { project: forest.project, zones, areas, area_density: None, satellite, color_filter: forest.color_filter, edge_presets: forest.edge_presets, rings: forest.rings, marks: landmarks(world, [&forest.conditions]), conditions: forest.conditions, user_presets: forest.user_presets, skip_surfaces, keep_out: None };
            app.spawn(label, move |job| {
                if let Some((roads, road_margin, buildings, building_margin)) = keep_out_raw {
                    let buildings = buildings.map(|b| resolve_buildings(&b, &db)).unwrap_or_default();
                    req.keep_out = Some(gen::KeepOut { roads, road_margin, buildings, building_margin, ..Default::default() });
                }
                let (objects, notes) = gen::generate_forest_layers(&mut lite, &assets, req, layer_shapes, &layers, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                // The ground under the trees, computed in the background so finishing does not freeze the UI.
                let ground_out = if let Some(lib) = library {
                    let stamps = crate::maskmods::forest_stamps(&lite, &lib, &models, &objects, &ground, &species_layers);
                    if stamps.is_empty() {
                        Some(None)
                    } else {
                        job.stage("Painting ground under trees");
                        let mut tiles = dz_core::maskmod::stamp_tiles(&stamps, &ground.stamp, lite.mask.width, lite.mask.height, lite.meta.size_m());
                        let dropped = if !locked {
                            if let Some(m) = earlier {
                                lite.mask_remove(m);
                                lite.mask_mods = Default::default();
                            }
                            Some(dz_core::maskmod::keep_tile_limit(&lite, &mut tiles))
                        } else {
                            None
                        };
                        Some(Some((tiles, dropped)))
                    }
                } else {
                    None
                };
                Ok(Box::new(move |a: &mut App| {
                    let same_mask = a.doc.as_ref().is_some_and(|d| d.history.revision == start_rev);
                    let name = a.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).map(|g| g.name.clone()).unwrap_or_default();
                    store_generated(a, id, models, objects);
                    match ground_out {
                        Some(Some((tiles, dropped))) => {
                            // The trees and their ground are one step to undo, when the ground got any pixels.
                            if crate::maskmods::store_checked(a, Some(id), dz_core::maskmod::MaskKind::Forest, name.clone(), tiles, same_mask.then_some(dropped).flatten()).is_some() {
                                if let Some(d) = a.doc.as_mut() { d.history.group_last(2, name); }
                            }
                        }
                        Some(None) => a.warn(t("The forest has no surface to paint under its trees: choose one in the generator")),
                        None => {
                            // Painting was switched off: the ground of an earlier run goes.
                            if let Some(m) = a.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).and_then(|g| g.mask_modifier) {
                                crate::maskmods::remove(a, m, &name);
                            }
                        }
                    }
                    for n in notes { a.info(n); }
                }) as Finish)
            });
        }
        // Left for their own modules above.
        GeneratorKind::Biomes(_) | GeneratorKind::Landform(_) | GeneratorKind::Town(_) | GeneratorKind::Places(_) | GeneratorKind::Roads(_) | GeneratorKind::Railways(_) | GeneratorKind::PowerNet(_) | GeneratorKind::SummerCamp(_) | GeneratorKind::Military(_) | GeneratorKind::Airfield(_) | GeneratorKind::Runway(_) | GeneratorKind::Castle(_) => {}
        GeneratorKind::SeaIce(g) => sea_ice_ui::run(app, id, label, *g, polygons),
        GeneratorKind::Stands(g) => run_stands(app, id, label, g, polygons),
        GeneratorKind::SurfacePaint { rules, seed } => {
            let index = (!polygons.is_empty()).then(|| dz_core::shapes::PolygonIndex::new(&ShapeLayer { name: String::new(), visible: true, shapes: polygons }));
            let name = label.clone();
            let marks = landmarks(world, rules.iter().map(|r| &r.conditions));
            app.spawn(label, move |job| {
                let mut w = lite;
                w.mask.data = gen::auto_paint(&w, &rules, seed as u64, index.as_ref(), &marks, job);
                dz_core::mask_limit::enforce(&mut w);
                let data = w.mask.data;
                Ok(Box::new(move |a: &mut App| {
                    // What the rules changed becomes the generator's mask modifier; the pixels of
                    // its earlier run stay part of it, so running again replaces them.
                    put_mask(a, id, &name, data, None);
                    a.info(name);
                }) as Finish)
            });
        }
        GeneratorKind::Settlement(rule) => {
            let GenTarget::Point(p) = g.target else { return };
            let falloff = app.place.pad_falloff;
            app.spawn(label.clone(), move |_| {
                let s = gen::settlement(&mut lite, &db, p[0], p[1], &rule)?;
                // The yards get their surface, as the generator's mask modifier.
                let yards = lite.layer_index(&rule.yard_surface).filter(|_| !rule.yard_surface.is_empty()).map(|l| dz_core::landscape::polygons_mask(&lite, &s.yards, l as u8));
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    let ids = store_generated(a, id, models, s.objects);
                    let pads: Vec<u32> = s.pads.iter().map(|(i, _, _)| ids[*i]).collect();
                    a.add_pads(&pads, falloff);
                    if let Some(data) = yards { store_mask(a, id, &label, data); }
                }) as Finish)
            });
        }
        GeneratorKind::Fence(mut f) => {
            // Older fence generators keep the borders this one shares with them.
            if f.one_fence_on_shared_borders {
                f.laid_before = world.generators.iter().filter(|o| o.id < id && !o.objects.is_empty() && matches!(o.kind, GeneratorKind::Fence(_))).flat_map(|o| fence_lines(world, o)).collect();
            }
            f.resolved = f.preset.and_then(|id| presets.iter().find(|p| p.id == id)).map(|p| p.items.clone()).unwrap_or_default();
            f.gate_objects = f.gate_objects.resolved(&presets);
            if f.road_gate.is_some() {
                f.roads = app.doc.as_ref().map(|d| d.world.road_lines().into_iter().flat_map(|r| r.on_ground).collect()).unwrap_or_default();
            }
            if f.resolved.is_empty() && f.model.is_empty() {
                app.warn(t("Choose at least one model"));
                return;
            }
            app.spawn(label, move |_| {
                let objects = gen::fences_along(&mut lite, &db, &lines, &f);
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| { store_generated(a, id, models, objects); }) as Finish)
            });
        }
        GeneratorKind::PowerLine(f) => {
            app.spawn(label, move |_| {
                let mut objects = Vec::new();
                for l in &lines { objects.extend(gen::power_objects(&mut lite, &db, &assets, l, &f)?); }
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| { store_generated(a, id, models, objects); }) as Finish)
            });
        }
        GeneratorKind::Area(mut g) => {
            g.objects = g.objects.resolved(&presets);
            let (index, bounds) = area_bounds(&polygons, world.meta.size_m());
            app.spawn(label, move |job| {
                let objects = dz_core::modules::area_objects(&mut lite, &g, index.as_ref(), bounds, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| { store_generated(a, id, models, objects); }) as Finish)
            });
        }
        GeneratorKind::Line(mut g) => {
            g.objects = g.objects.resolved(&presets);
            app.spawn(label, move |job| {
                let objects = dz_core::modules::line_objects(&mut lite, &g, &lines, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| { store_generated(a, id, models, objects); }) as Finish)
            });
        }
        GeneratorKind::Scatter(mut rule) => {
            if let Some(p) = rule.preset.and_then(|id| presets.iter().find(|p| p.id == id)) {
                rule.models = p.items.clone();
                (rule.scale_min, rule.scale_max, rule.align_to_slope) = (p.scale_min, p.scale_max, p.align);
            }
            let index = (!polygons.is_empty()).then(|| dz_core::shapes::PolygonIndex::new(&ShapeLayer { name: String::new(), visible: true, shapes: polygons.clone() }));
            let s = world.meta.size_m();
            let mut bounds = if polygons.is_empty() { [0.0, 0.0, s, s] } else { [f32::MAX, f32::MAX, f32::MIN, f32::MIN] };
            for p in polygons.iter().flat_map(|x| &x.points) {
                bounds = [bounds[0].min(p[0]), bounds[1].min(p[1]), bounds[2].max(p[0]), bounds[3].max(p[1])];
            }
            let marks = landmarks(world, [&rule.conditions]);
            app.spawn(label, move |job| {
                let objects = gen::scatter(&mut lite, &rule, index.as_ref(), bounds, &marks, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| { store_generated(a, id, models, objects); }) as Finish)
            });
        }
        GeneratorKind::River(r) if r.mesh => {
            // On an area or the whole map the streams are found on the terrain; on lines they
            // follow them.
            let search = g_target == GenTarget::Map || !polygons.is_empty();
            let areas: Vec<Vec<[f32; 2]>> = polygons.iter().map(|s| s.points.clone()).collect();
            let drawn: Vec<Vec<[f32; 2]>> = if search { Vec::new() } else { target_shapes(world, &g_target, ShapeKind::Polyline).into_iter().map(|s| s.points).chain(matches!(g_target, GenTarget::Route(_)).then(|| lines.first().cloned()).flatten()).map(|l| gen::prepare_line(&l, &r.line)).collect() };
            if !search && drawn.is_empty() { return; }
            let sea = world.meta.sea_level;
            let root = app.settings.tools.work_drive.clone();
            let name = label.clone();
            // The ground of a map of the game stays as the game has it.
            let locked = app.ground_locked();
            let mut r = dz_core::library::RiverGen { shore: r.shore.resolved(&presets), ..r };
            r.cross.on &= !locked;
            // Bridges and fords go into the generated roads.
            lite.road_net = world.road_net.clone();
            let roads_before = world.road_net.clone();
            let dams = dz_core::dams::Barrier::all(world);
            app.spawn(label, move |job| {
                let found = search.then(|| { job.stage("Finding where water runs"); dz_core::rivers::find(&lite.base, sea, &areas, &r.find) });
                let lines = found.as_ref().map_or(drawn, |f| f.lines.clone());
                if lines.is_empty() { anyhow::bail!("{}", t("No water course is long enough: lower the wetness or the shortest length")); }
                let out = dz_core::rivers::run_many(&mut lite, Some(&root), &lines, &r, !locked, found.as_ref(), &dams)?;
                let models = model_list(&lite);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, out.objects);
                    if let Some(mask) = out.mask { store_mask(a, id, &name, mask); }
                    if let Some(g) = a.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)) {
                        g.courses = out.courses;
                    }
                    match out.modifier {
                        Some(m) => store_modifier(a, id, m),
                        None => clear_modifier(a, id),
                    }
                    if let Some(net) = out.roads { store_roads(a, &name, roads_before, net, out.bridges); }
                    if let Some(d) = &a.doc {
                        let root = a.settings.tools.work_drive.clone();
                        let _ = dz_core::ponds::sync_folder(&d.world, &root);
                    }
                }) as Finish)
            });
        }
        GeneratorKind::River(r) => {
            let Some(line) = lines.first().map(|l| gen::prepare_line(l, &r.line)) else { return };
            app.spawn(label, move |_| {
                // The bed is cut along the models, wherever they ended up.
                let chain = gen::fit_river(&line, &r);
                let center = chain.as_ref().map_or(&line, |c| &c.center);
                // Without a bed the water lies on the ground as it is.
                let shaped = r.modify_terrain;
                let r = if shaped { r } else { dz_core::library::RiverGen { depth: 0.0, ..r } };
                let (modifier, surface) = gen::river_modifier(&lite.base, 0, &lite.meta.name.clone(), center, &r).ok_or_else(|| anyhow::anyhow!("The line is too short"))?;
                let objects = match &chain {
                    Some(c) => gen::river_chain_objects(&mut lite, &modifier, &surface, &r, c),
                    None => gen::river_objects(&mut lite, &db, &modifier, &surface, &r),
                };
                let models = model_list(&lite);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    if let Some(g) = a.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)) {
                        g.courses.clear();
                    }
                    if shaped { store_modifier(a, id, modifier); } else { clear_modifier(a, id); }
                }) as Finish)
            });
        }
        GeneratorKind::LineTerrain(g) => {
            let Some(line) = lines.first().map(|l| gen::prepare_line(l, &g.line)) else { return };
            app.spawn(label, move |_| {
                let modifier = gen::road_modifier(&lite.base, 0, &lite.meta.name.clone(), &line, g.width, g.falloff, &[], &g.grading, &[]).ok_or_else(|| anyhow::anyhow!("The line is too short"))?;
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, Vec::new(), Vec::new());
                    store_modifier(a, id, modifier);
                }) as Finish)
            });
        }
        GeneratorKind::Remove(r) => run_remove(app, id, label, r, polygons, lines),
        GeneratorKind::Pond(p) => {
            if polygons.is_empty() {
                app.warn(t("This generator needs a polygon"));
                return;
            }
            let root = app.settings.tools.work_drive.clone();
            let name = label.clone();
            // The ground of a map of the game stays as the game has it.
            let locked = app.ground_locked();
            app.spawn(label, move |_| {
                let mut objects = gen::pond_objects(&mut lite, Some(&root), &polygons, &p)?;
                let modifier = p.modify_terrain.then(|| gen::pond_modifier(&lite.base, 0, "", &polygons, &p)).flatten();
                // The bed and shore in the mask, and stones and reeds along the water.
                let ponds: Vec<(&MapShape, dz_core::ponds::PondStyle)> = polygons.iter().map(|s| (s, p.style)).collect();
                let shore = dz_core::pond_shore::PondShore { paint: p.shore.paint && !locked, ..p.shore.resolved(&presets) };
                let (mask, stones) = dz_core::pond_shore::make(&mut lite, &ponds, &shore)?;
                objects.extend(stones);
                let models = model_list(&lite);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    if !locked { store_mask(a, id, &name, mask); }
                    match modifier {
                        Some(m) => store_modifier(a, id, m),
                        None => clear_modifier(a, id),
                    }
                    if let Some(d) = &a.doc {
                        let root = a.settings.tools.work_drive.clone();
                        let _ = dz_core::ponds::sync_folder(&d.world, &root);
                    }
                }) as Finish)
            });
        }
        GeneratorKind::Dam(g) => {
            let Some(line) = lines.first().map(|l| gen::prepare_line(l, &g.line)) else {
                app.warn(t("This generator needs a line"));
                return;
            };
            let root = app.settings.tools.work_drive.clone();
            let name = label.clone();
            // The ground of a map of the game stays as the game has it.
            let locked = app.ground_locked();
            let shore = g.shore.resolved(&presets);
            let style = g.style;
            let rivers: Vec<dz_core::rivers::Course> = world.generators.iter().filter(|o| o.id != id).flat_map(|o| o.courses.iter().cloned()).collect();
            let satellite = water_satellite(app, world, !locked && g.shore.paint);
            app.spawn(label, move |job| {
                let made = dz_core::dams::run(&mut lite, Some(&root), &line, &g, &shore, !locked, &rivers).map_err(|e| match e.downcast_ref::<dz_core::dams::DamError>() {
                    Some(d) => anyhow::anyhow!("{}", dam_error(*d)),
                    None => e,
                })?;
                let satellite = paint_water_satellite(&mut lite, &root, satellite, made.mask.as_deref(), &[&made.reservoir.area.points], style, &shore, job);
                job.check()?;
                let models = model_list(&lite);
                Ok(Box::new(move |a: &mut App| {
                    let r = made.reservoir;
                    store_generated(a, id, models, made.objects);
                    store_water_satellite(a, id, &name, satellite);
                    let mut clear: Vec<(&[[f32; 2]], f32)> = vec![(&r.area.points, r.area.level)];
                    if made.footprint.len() >= 3 {
                        clear.push((&made.footprint, f32::INFINITY));
                    }
                    let gone = take_drowned(a, id, &clear);
                    let (level, ha) = (format!("{:.1}", r.area.level), format!("{:.1}", r.hectares));
                    if gone > 0 {
                        a.info(tf("Water {0} m high over {1} ha; {2} objects under it taken away", &[&level, &ha, &gone.to_string()]));
                    } else {
                        a.info(tf("Water {0} m high over {1} ha", &[&level, &ha]));
                    }
                    if let Some(mask) = made.mask { store_mask_checked(a, id, &name, mask, Some(0)); }
                    match made.modifier {
                        Some(m) => store_modifier(a, id, m),
                        None => clear_modifier(a, id),
                    }
                    if let Some(g) = a.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)) {
                        g.ponds = vec![dz_core::ponds::KeptPond { points: r.area.points, holes: Vec::new(), style }];
                    }
                    if let Some(d) = &a.doc {
                        let root = a.settings.tools.work_drive.clone();
                        let _ = dz_core::ponds::sync_folder(&d.world, &root);
                        let _ = dz_core::hydro_dam::sync_folder(&d.world, &root);
                    }
                    rivers_through_new_water(a, t("Generate Biomes again so its streams run through the dam."));
                }) as Finish)
            });
        }
        GeneratorKind::Lakes(g) => {
            let root = app.settings.tools.work_drive.clone();
            let name = label.clone();
            // The ground of a map of the game stays as the game has it.
            let locked = app.ground_locked();
            let shore = g.shore.resolved(&presets);
            let style = g.style;
            let biome_src: Option<(dz_core::biomes::BiomeGen, Vec<(usize, MapShape)>)> = g.from_biomes.then(|| {
                world.generators.iter().find_map(|o| match &o.kind {
                    GeneratorKind::Biomes(b) => Some(((**b).clone(), dz_core::biomes::map::chosen_shapes(world, b))),
                    _ => None,
                })
            }).flatten();
            let (area, _) = area_bounds(&polygons, world.meta.size_m());
            let roads: Vec<Vec<[f32; 2]>> = world.road_lines().into_iter().map(|r| r.line).collect();
            let sea = world.meta.sea_level;
            let satellite = water_satellite(app, world, !locked && g.shore.paint);
            app.spawn(label, move |job| {
                let inside = |x: f32, z: f32| area.as_ref().is_none_or(|a| a.contains(x, z));
                let lakes = dz_core::lakes::find(&lite.base, sea, &g, &inside, &roads, job);
                job.check()?;
                if lakes.is_empty() {
                    anyhow::bail!("{}", t("No hollow here holds a lake: they are too small, too shallow or too large, at the sea, or roads run through them."));
                }
                let styles = dz_core::lakes::styles_from_biomes(
                    &lite,
                    biome_src.as_ref().map(|(b, _)| b),
                    biome_src.as_ref().map_or(&[][..], |(_, c)| c.as_slice()),
                    &lakes,
                    style,
                    job,
                );
                let made = dz_core::lakes::run_styled(&mut lite, Some(&root), lakes, &styles, &shore, !locked)?;
                let rings: Vec<(&[[f32; 2]], &[Vec<[f32; 2]>], dz_core::ponds::PondStyle)> = made.lakes.iter().enumerate().map(|(i, l)| (l.points.as_slice(), l.holes.as_slice(), styles[i])).collect();
                let satellite = paint_water_satellite_with_holes(&mut lite, &root, satellite, made.mask.as_deref(), &rings, &shore, job);
                job.check()?;
                let models = model_list(&lite);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, made.objects);
                    store_water_satellite(a, id, &name, satellite);
                    let waters: Vec<(&[[f32; 2]], &[Vec<[f32; 2]>], f32)> = made.lakes.iter().map(|l| (l.points.as_slice(), l.holes.as_slice(), l.level)).collect();
                    let gone = take_drowned_with_holes(a, id, &waters);
                    let ha: f32 = made.lakes.iter().map(|l| l.hectares).sum();
                    a.info(tf("{0} lakes over {1} ha; {2} objects under them taken away", &[&made.lakes.len().to_string(), &format!("{ha:.1}"), &gone.to_string()]));
                    if let Some(mask) = made.mask { store_mask_checked(a, id, &name, mask, Some(0)); }
                    if let Some(g) = a.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)) {
                        g.ponds = made.lakes.iter().enumerate().map(|(i, l)| dz_core::ponds::KeptPond { points: l.points.clone(), holes: l.holes.clone(), style: styles[i] }).collect();
                    }
                    if let Some(d) = &a.doc {
                        let _ = dz_core::ponds::sync_folder(&d.world, &a.settings.tools.work_drive);
                    }
                    rivers_through_new_water(a, t("Generate Biomes again so its streams run into the lakes."));
                }) as Finish)
            });
        }
        GeneratorKind::Terrain(p) => {
            let size = world.meta.size_m();
            let (area, frame) = area_bounds(&polygons, size);
            let (edge, inside) = (p.edge, area.is_some());
            height_job(app, label, area, edge, move |h, job| gen::generate_terrain_in(h, &p, inside.then_some(frame), job))
        }
        GeneratorKind::Erosion(p) => { let area = area_bounds(&polygons, world.meta.size_m()).0; height_job(app, label, area, AREA_EDGE, move |h, job| gen::hydraulic_erosion(h, &p, job)) }
        GeneratorKind::ThermalErosion { iterations, talus } => { let area = area_bounds(&polygons, world.meta.size_m()).0; height_job(app, label, area, AREA_EDGE, move |h, job| gen::thermal_erosion(h, iterations, talus, job)) }
        GeneratorKind::Terraces { step, sharpness } => { let area = area_bounds(&polygons, world.meta.size_m()).0; height_job(app, label, area, AREA_EDGE, move |h, _| gen::terrace(h, step, sharpness)) }
        GeneratorKind::Coast(mut g) => {
            g.objects = g.objects.resolved(&presets);
            let (area, _) = area_bounds(&polygons, world.meta.size_m());
            let sea = world.meta.sea_level;
            if dz_core::landscape::coast_sand(world, &g).is_none() {
                app.warn(t("No surface for the beaches: choose one in the generator, or add a sand layer"));
            }
            app.spawn(label.clone(), move |job| {
                job.stage("Finding the shore");
                let maps = dz_core::analysis::TerrainMaps::sea(&lite.height, lite.meta.sea_level);
                let data = dz_core::landscape::coast_mask(&lite, &g, &maps, area.as_ref());
                let objects = if g.density > 0.0 { dz_core::landscape::coast_objects(&mut lite, &g, &maps, area.as_ref(), job)? } else { Vec::new() };
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    store_mask(a, id, &label, data);
                    if g.shape {
                        // The beaches are laid last, in a task of their own.
                        height_job(a, label, area, AREA_EDGE, move |h, _| dz_core::landscape::coast_heights(h, sea, &g));
                    }
                }) as Finish)
            });
        }
        GeneratorKind::Cliffs(mut g) => {
            g.objects = g.objects.resolved(&presets);
            let (area, bounds) = area_bounds(&polygons, world.meta.size_m());
            app.spawn(label.clone(), move |job| {
                let objects = dz_core::landscape::cliff_objects(&mut lite, &g, area.as_ref(), bounds, job)?;
                let data = dz_core::landscape::cliff_mask(&lite, &g, area.as_ref());
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    store_mask(a, id, &label, data);
                }) as Finish)
            });
        }
        GeneratorKind::Fields(mut g) => {
            if polygons.is_empty() {
                app.warn(t("This generator needs a polygon"));
                return;
            }
            if dz_core::landscape::field_layers(world, &g).is_empty() {
                app.warn(t("Choose the surfaces of the strips in the generator"));
                return;
            }
            g.objects = g.objects.resolved(&presets);
            let fields: Vec<Vec<[f32; 2]>> = polygons.iter().map(|p| p.points.clone()).collect();
            // Fields are painted on an image that is there: a new one would be grey around them.
            let paints = g.satellite && !app.ground_locked();
            let size = world.satellite.as_ref().filter(|_| paints).map(|s| (s.width, s.height));
            if paints && size.is_none() {
                app.warn(t("The project has no satellite image yet, so the fields are not painted into it. Make one in the Satellite tool and generate again."));
            }
            let root = app.settings.tools.work_drive.clone();
            app.spawn(label.clone(), move |job| {
                let data = g.mask.then(|| dz_core::landscape::field_mask(&lite, &g, &fields));
                if let Some(m) = &data { lite.mask.data.clone_from(m); }
                let satellite = size.map(|s| {
                    job.stage("Painting the satellite");
                    let (tiles, missing) = dz_core::landscape::field_satellite(&lite, &root, &g, &fields, s.0, s.1, job);
                    if missing > 0 { job.log(dz_core::satgen::missing_pieces(missing)); }
                    (tiles, s)
                });
                job.check()?;
                let objects = dz_core::landscape::field_objects(&mut lite, &g, &fields)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    let made = a.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).map(|g| (g.mask_modifier, g.sat_modifier));
                    let Some((mask, known)) = made else { return };
                    // A part that was switched off goes, with what an earlier run made of it.
                    match (data, mask) {
                        (Some(data), _) => store_mask(a, id, &label, data),
                        (None, Some(m)) if a.doc.as_ref().is_some_and(|d| d.world.mask_mods.position(m).is_some()) => {
                            crate::maskmods::remove(a, m, &label);
                            if let Some(d) = a.doc.as_mut() { d.history.group_last(2, label.clone()); }
                        }
                        _ => {}
                    }
                    let (sat, changed) = match satellite {
                        Some((tiles, size)) if !tiles.is_empty() => (crate::satellite::store_tiles(a, known, &label, label.clone(), tiles, size), true),
                        _ => (None, known.is_some_and(|k| crate::satellite::remove_tiles(a, k, &label))),
                    };
                    let Some(d) = a.doc.as_mut() else { return };
                    if let Some(g) = d.world.generators.iter_mut().find(|g| g.id == id) { g.sat_modifier = sat; }
                    if changed { d.history.group_last(2, label.clone()); }
                }) as Finish)
            });
        }
        kind @ (GeneratorKind::Wrecks(_) | GeneratorKind::Dressing(_) | GeneratorKind::Snow(_) | GeneratorKind::Ivy(_)) => run_dressing(app, id, label, kind, &g_target, polygons),
        GeneratorKind::Underground(g) => {
            if lines.is_empty() {
                app.warn(t("This generator needs a polyline"));
                return;
            }
            let root = app.settings.tools.work_drive.clone();
            if !root.is_dir() {
                app.warn(t("Set the work drive in the settings first"));
                return;
            }
            let kit_loaded = if let Some(file) = dz_core::road_net::kit::name_in(&g.kit) {
                let bytes = app
                    .doc
                    .as_mut()
                    .and_then(|d| {
                        if let Some(b) = d.world.pictures.get(file) {
                            return Some(b.clone());
                        }
                        let lib = crate::kits_ui::library_dir();
                        dz_core::road_net::kit::take_from_library(&mut d.world.pictures, &lib, file).ok()?;
                        d.world.pictures.get(file).cloned()
                    });
                match bytes.and_then(|b| dz_core::road_net::kit::Kit::from_bytes(&b, 1024).ok()) {
                    Some(k) => Some((file.to_string(), k)),
                    None => {
                        app.warn(t("The selected underground kit could not be loaded"));
                        return;
                    }
                }
            } else {
                None
            };
            let pts = lines[0].clone();
            let pt_ys = app.doc.as_ref().and_then(|d| {
                let s = g_target.shapes(&d.world, dz_core::shapes::ShapeKind::Polyline);
                let hs = &s.first()?.heights;
                (hs.len() == pts.len()).then(|| hs.clone())
            });
            let ground_look = app.doc.as_ref().and_then(|d| dz_core::underground::capture_look(&d.world, &pts));
            app.spawn(label, move |_| {
                let kit_ref = kit_loaded.as_ref().map(|(n, k)| (n.as_str(), k));
                let res = dz_core::underground::generate_3d(&lite, id, &pts, pt_ys.as_deref(), ground_look.as_ref(), &g, kit_ref, &root)?;
                let mut objs = res.objects;
                for (o, m) in objs.iter_mut().zip(&res.models) {
                    o.model = lite.objects.intern(m);
                }
                let models = model_list(&lite);
                let holes = res.holes;
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objs);
                    let root = a.settings.tools.work_drive.clone();
                    let mut holes_changed = false;
                    if let Some(d) = &mut a.doc {
                        let holes_before = d.world.holes.clone();
                        let old_holes = d.world.generators.iter().find(|g| g.id == id).map(|g| g.holes.clone()).unwrap_or_default();
                        let other_holes: std::collections::HashSet<[u32; 2]> = d
                            .world
                            .generators
                            .iter()
                            .filter(|g| g.id != id)
                            .flat_map(|g| g.holes.iter().copied())
                            .collect();
                        for c in &old_holes {
                            if !other_holes.contains(c) {
                                d.world.holes.remove(c);
                            }
                        }
                        for &c in &holes {
                            d.world.holes.insert(c);
                        }
                        if let Some(g) = d.world.generators.iter_mut().find(|g| g.id == id) {
                            g.holes = holes;
                        }
                        if d.world.holes != holes_before {
                            d.world.holes_rev += 1;
                            let step_label = d.world.generators.iter().find(|g| g.id == id).map(|g| g.name.clone()).unwrap_or_default();
                            d.history.push(step_label.clone(), dz_core::edit::Change::Holes(holes_before));
                            d.history.group_last(2, step_label);
                            holes_changed = true;
                        }
                        let _ = dz_core::underground::sync_folder(&d.world, &root);
                        if let Some(mut m) = d.world.mission.take() {
                            dz_core::road_net::tunnel::sync_mission_triggers(&d.world, root.is_dir().then_some(root.as_path()), &mut m);
                            d.world.mission = Some(m);
                        }
                    }
                    if holes_changed {
                        if let Some(d) = &a.doc {
                            a.renderer.lock().unwrap().set_holes(&d.world);
                        }
                    }
                }) as Finish)
            });
        }
        GeneratorKind::Cableway(g) => {
            if lines.is_empty() {
                app.warn(t("This generator needs a polyline"));
                return;
            }
            let db = app.db.clone();
            app.spawn(label, move |_| {
                let objs = dz_core::infra::generate_cableway(&mut lite, &db, &lines, &g);
                let models = model_list(&lite);
                Ok(Box::new(move |a: &mut App| { store_generated(a, id, models, objs); }) as Finish)
            });
        }
        GeneratorKind::Roadside(mut g) => {
            g.plants = g.plants.resolved(&presets);
            g.signs = g.signs.resolved(&presets);
            // On the map it follows every road of its kind.
            let lines = if g_target_is_map(&g_target) { roads_of(world, g.follow) } else { lines };
            if lines.is_empty() {
                app.warn(t("There are no roads to follow"));
                return;
            }
            let roads: Vec<Vec<[f32; 2]>> = world.road_lines().into_iter().map(|r| r.line).collect();
            app.spawn(label.clone(), move |_| {
                let data = dz_core::landscape::roadside_mask(&lite, &g, &lines);
                let objects = dz_core::landscape::roadside_objects(&mut lite, &db, &g, &lines, &roads)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    store_mask(a, id, &label, data);
                }) as Finish)
            });
        }
        GeneratorKind::Orchard(mut g) => {
            if polygons.is_empty() {
                app.warn(t("This generator needs a polygon"));
                return;
            }
            g.objects = g.objects.resolved(&presets);
            let rings: Vec<Vec<[f32; 2]>> = polygons.iter().map(|p| p.points.clone()).collect();
            app.spawn(label.clone(), move |_| {
                let mask = dz_core::landscape::orchard_mask(&lite, &g, &rings);
                let objects = dz_core::landscape::orchard_objects(&mut lite, &g, &rings)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    if let Some(data) = mask {
                        store_mask(a, id, &label, data);
                    }
                }) as Finish)
            });
        }
        GeneratorKind::TreeAlley(mut g) => {
            g.objects = g.objects.resolved(&presets);
            let lines = if g_target_is_map(&g_target) { roads_of(world, g.follow) } else { lines };
            if lines.is_empty() {
                app.warn(t("There are no roads to follow"));
                return;
            }
            let roads: Vec<Vec<[f32; 2]>> = world.road_lines().into_iter().map(|r| r.line).collect();
            app.spawn(label.clone(), move |_| {
                let objects = dz_core::landscape::tree_alley_objects(&mut lite, &g, &lines, &roads)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                }) as Finish)
            });
        }
        GeneratorKind::Wetland(mut g) => {
            g.reeds = g.reeds.resolved(&presets);
            g.trees = g.trees.resolved(&presets);
            g.logs = g.logs.resolved(&presets);
            let (index, bounds) = area_bounds(&polygons, world.meta.size_m());
            app.spawn(label.clone(), move |job| {
                let needs = dz_core::analysis::Needs { hollow: g.use_wetness, wetness: g.use_wetness, ..Default::default() };
                let maps = if needs.any() {
                    job.stage("Reading the shape of the terrain");
                    dz_core::analysis::TerrainMaps::new(&lite, &Default::default(), needs, dz_core::analysis::HOLLOW_RADIUS)
                } else {
                    Default::default()
                };
                let data = dz_core::landscape::wetland_mask(&lite, &g, &maps, index.as_ref());
                let objects = dz_core::landscape::wetland_objects(&mut lite, &g, &maps, index.as_ref(), bounds, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    store_mask(a, id, &label, data);
                }) as Finish)
            });
        }
        GeneratorKind::Roadblock(g) => {
            let lines = if g_target_is_map(&g_target) { roads_of(world, g.follow) } else { lines };
            if lines.is_empty() {
                app.warn(t("There are no roads to follow"));
                return;
            }
            app.spawn(label.clone(), move |job| {
                let objects = dz_core::dressing::roadblock_objects(&mut lite, &g, &lines, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                }) as Finish)
            });
        }
        GeneratorKind::GridArea(mut g) => {
            if polygons.is_empty() {
                app.warn(t("This generator needs a polygon"));
                return;
            }
            g.objects = g.objects.resolved(&presets);
            g.aisle_objects = g.aisle_objects.resolved(&presets);
            let rings: Vec<Vec<[f32; 2]>> = polygons.iter().map(|p| p.points.clone()).collect();
            app.spawn(label.clone(), move |_| {
                let mask = dz_core::landscape::grid_area_mask(&lite, &g, &rings);
                let objects = dz_core::landscape::grid_area_objects(&mut lite, &g, &rings)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    if let Some(data) = mask {
                        store_mask(a, id, &label, data);
                    }
                }) as Finish)
            });
        }
        GeneratorKind::Trench(g) => {
            let Some(first) = lines.first().cloned() else { return };
            app.spawn(label.clone(), move |_| {
                let modifier = dz_core::landscape::trench_modifier(&lite.base, 0, &label, &first, &g);
                let data = dz_core::landscape::trench_mask(&lite, &lines, &g);
                let objects = dz_core::landscape::trench_objects(&mut lite, &lines, &g)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    store_mask(a, id, &label, data);
                    match modifier {
                        Some(m) => store_modifier(a, id, m),
                        None => clear_modifier(a, id),
                    }
                }) as Finish)
            });
        }
        GeneratorKind::Trail(g) => {
            if lines.is_empty() {
                return;
            }
            let lines_for_clear = lines.clone();
            let g_clear = g.clone();
            app.spawn(label.clone(), move |_| {
                let data = dz_core::landscape::trail_mask(&lite, &lines, &g);
                let objects = dz_core::landscape::trail_objects(&mut lite, &lines, &g)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    store_mask(a, id, &label, data);
                    // Clear vegetation from the trail corridor, storing removed items for restore.
                    if let Some(doc) = &mut a.doc {
                        if let Some(idx) = doc.world.generators.iter().position(|x| x.id == id) {
                            let w = &mut doc.world;
                            for saved in std::mem::take(&mut w.generators[idx].removed) {
                                let m = w.objects.intern(&saved.model);
                                w.objects.insert(saved.object(m));
                            }
                            let skip: Vec<u32> = w.generators[idx].objects.clone();
                            let hit_ids = dz_core::landscape::trail_clear_ids(w, &lines_for_clear, &g_clear, &skip);
                            let mut removed = Vec::new();
                            for oid in hit_ids {
                                if let Some(o) = w.objects.remove(oid) {
                                    let path = w.objects.model_path(&o).to_string();
                                    removed.push(dz_core::library::RemovedObject::new(&path, &o));
                                }
                            }
                            w.generators[idx].removed = removed;
                            w.objects.revision += 1;
                        }
                    }
                }) as Finish)
            });
        }
        GeneratorKind::BendLine(mut g) => {
            g.resolved = g.preset.and_then(|pid| presets.iter().find(|p| p.id == pid)).map(|p| p.items.clone()).unwrap_or_default();
            if g.resolved.is_empty() && g.model.trim().is_empty() {
                app.warn(t("Choose at least one model"));
                return;
            }
            let polys = dz_core::planner::target_polygons(world, &g_target);
            let on_map = if g_target_is_map(&g_target) {
                Some(dz_core::landscape::bend_roads(world, &g))
            } else if !polys.is_empty() && lines.is_empty() {
                Some(
                    dz_core::landscape::bend_roads(world, &g)
                        .into_iter()
                        .filter(|(_, l)| l.iter().any(|pt| dz_core::planner::in_polygons(&polys, *pt)))
                        .collect(),
                )
            } else {
                None
            };
            if on_map.as_ref().map_or(lines.is_empty(), |l| l.is_empty()) {
                app.warn(t("There are no roads to follow"));
                return;
            }
            let roads: Vec<Vec<[f32; 2]>> = world.road_lines().into_iter().flat_map(|r| r.on_ground).collect();
            if on_map.is_some() { lite.objects = objects_but(world, id); }
            app.spawn(label.clone(), move |_| {
                let objects = match &on_map {
                    Some(l) => dz_core::landscape::bend_road_objects(&mut lite, &db, &g, l, &roads)?,
                    None => dz_core::landscape::bend_line_objects(&mut lite, &db, &g, &lines, &roads)?,
                };
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                }) as Finish)
            });
        }
    }
}

/// The objects of the map without those generator `id` made.
fn objects_but(world: &World, id: u64) -> ObjectStore {
    let mut objects = world.objects.clone();
    if let Some(g) = world.generators.iter().find(|g| g.id == id) { objects.remove_many(&g.objects); }
    objects
}

/// Lays high voltage lines between the places of the map.
fn run_power_net(app: &mut App, id: u64, label: String, g: dz_core::power_net::PowerNetGen) {
    let Some(doc) = &app.doc else { return };
    let (mut land, db, assets) = (dz_core::power_net::Survey::of(&doc.world, &app.db, id), app.db.clone(), app.assets.clone());
    if land.places.is_empty() {
        app.warn(t("There are no settlements to lead power lines to"));
        return;
    }
    app.spawn(label, move |job| {
        let net = dz_core::power_net::build(&mut land, &db, &assets, &g, job)?;
        let models = model_list(&land.land);
        prewarm_models(&db, &models);
        Ok(Box::new(move |a: &mut App| {
            let km: f32 = net.lines.iter().flat_map(|l| l.windows(2)).map(|s| (s[0][0] - s[1][0]).hypot(s[0][1] - s[1][1])).sum::<f32>() / 1000.0;
            store_generated(a, id, models, net.objects);
            // Part of the same step to undo: it was taken before the generator changed.
            if let Some(GeneratorKind::PowerNet(g)) = a.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)).map(|g| &mut g.kind) { g.corridors = net.corridors; }
            if net.lines.is_empty() {
                a.warn(t("No way for a power line was found"));
            } else {
                a.info(tf("{0} km of power lines and {1} transformer stations", &[&format!("{km:.1}"), &net.stations.to_string()]));
            }
            if !net.left_out.is_empty() { a.warn(tf("No power line could be led to: {0}", &[&net.left_out.join(", ")])); }
        }) as Finish)
    });
}

/// Puts deer stands and feeders at the forests of the map, or of an area.
fn run_stands(app: &mut App, id: u64, label: String, g: dz_core::stands::StandGen, polygons: Vec<MapShape>) {
    let Some(doc) = &app.doc else { return };
    let (world, db) = (&doc.world, app.db.clone());
    let mut land = world.lite_land();
    land.objects = objects_but(world, id);
    let roads: Vec<Vec<[f32; 2]>> = world.road_lines().into_iter().map(|r| r.line).collect();
    let water = gen::InlandWater::of(world, &db);
    let square = polygons.iter().map(|s| dz_core::shapes::ring_area(&s.points) - s.holes.iter().map(|h| dz_core::shapes::ring_area(h)).sum::<f32>()).sum::<f32>();
    let (area, _) = area_bounds(&polygons, world.meta.size_m());
    app.spawn(label, move |job| {
        let objects = dz_core::stands::stand_objects(&mut land, &db, &g, area.as_ref().map(|a| (a, square)), &roads, &water, job)?;
        let models = model_list(&land);
        prewarm_models(&db, &models);
        Ok(Box::new(move |a: &mut App| {
            let n = objects.len();
            store_generated(a, id, models, objects);
            if n == 0 { a.warn(t("No edge of a forest here is fit for a deer stand")); }
        }) as Finish)
    });
}

/// The centre lines of the roads of `follow`'s kind.
fn roads_of(world: &World, follow: dz_core::landscape::Follow) -> Vec<Vec<[f32; 2]>> {
    world.road_lines().into_iter().filter(|r| follow.takes(&r.family)).flat_map(|r| r.on_ground).filter(|l| l.len() > 1).collect()
}

fn g_target_is_map(t: &GenTarget) -> bool {
    *t == GenTarget::Map
}

/// Runs the generators that dress roads and buildings already on the map.
fn run_dressing(app: &mut App, id: u64, label: String, kind: GeneratorKind, target: &GenTarget, polygons: Vec<MapShape>) {
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    let mut lite = world.lite();
    let db = app.db.clone();
    let presets = app.all_object_presets();
    match kind {
        GeneratorKind::Wrecks(mut g) => {
            g.wrecks = g.wrecks.resolved(&presets);
            g.decals = g.decals.resolved(&presets);
            g.debris = g.debris.resolved(&presets);
            // On polygons it is a damage zone of the roads inside them.
            let work = dz_core::dressing::road_work(world, id, target, g.follow, g.place);
            lite.objects = objects_but(world, id);
            if work.lines.is_empty() {
                app.warn(t("There are no roads to follow"));
                return;
            }
            if g.zone && work.zone.is_none() && matches!(target, GenTarget::Shape { .. } | GenTarget::Layer(_)) {
                app.warn(t("This is a line, so the damage lies along it. For a damage zone draw a polygon."));
            }
            app.spawn(label, move |job| {
                let objects = dz_core::dressing::wreck_objects(&mut lite, &db, &g, &work, job)?;
                let objects = dz_core::dressing::off_standing(&lite, &db, objects);
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                let empty_zone = work.zone.is_some() && objects.is_empty();
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    if empty_zone { a.warn(t("Nothing was placed in the zone: is there a road inside it?")); }
                }) as Finish)
            });
        }
        GeneratorKind::Dressing(mut g) => {
            for s in [&mut g.residential, &mut g.industrial, &mut g.military, &mut g.farm] {
                *s = s.resolved(&presets);
            }
            let (area, _) = area_bounds(&polygons, world.meta.size_m());
            // Copy only structure candidates into `lite` so `db.get` (disk I/O) runs off the UI thread.
            let mut candidates_world = world.lite_land();
            let struct_objs: Vec<Obj> = world.objects.iter()
                .filter(|(_, o)| world.object_in_world(o) && dz_core::world::object_group(world.objects.model_path(o)) == Some(1))
                .map(|(_, o)| *o)
                .collect();
            let count = struct_objs.len();
            candidates_world.objects.insert_many(struct_objs, count);
            // What stands already, besides trees and what this generator made last time.
            let own: std::collections::HashSet<u32> = world.generators.iter().find(|x| x.id == id).map(|x| x.objects.iter().copied().collect()).unwrap_or_default();
            let taken: Vec<[f32; 2]> = world.objects.iter().filter(|(i, o)| !own.contains(i) && dz_core::world::object_group(world.objects.model_path(o)) != Some(0)).map(|(_, o)| [o.x, o.z]).collect();
            let roads = roads_of(world, dz_core::landscape::Follow::All);
            app.spawn(label, move |job| {
                let buildings = dz_core::dressing::buildings(&candidates_world, &db, area.as_ref());
                if buildings.is_empty() {
                    return Ok(Box::new(move |a: &mut App| {
                        a.warn(t("There are no buildings here to dress"));
                    }) as Finish);
                }
                let objects = dz_core::dressing::dress_objects(&mut lite, &db, &g, &buildings, &taken, &roads, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                Ok(Box::new(move |a: &mut App| { store_generated(a, id, models, objects); }) as Finish)
            });
        }
        GeneratorKind::Snow(g) => {
            let root = app.settings.tools.work_drive.clone();
            if !root.is_dir() {
                app.warn(t("Set the work drive in the settings first"));
                return;
            }
            let (area, _) = area_bounds(&polygons, world.meta.size_m());
            // The snow needs to know what stands over what, so it gets all the objects.
            lite.objects = world.objects.clone();
            lite.pictures = world.pictures.clone();
            app.spawn(label, move |job| {
                let buildings = dz_core::snow::buildings(&lite, &db, &g, area.as_ref());
                if buildings.is_empty() {
                    return Ok(Box::new(move |a: &mut App| {
                        a.warn(t("There is nothing here to cover with snow"));
                    }) as Finish);
                }
                let objects = dz_core::snow::snow_objects(&mut lite, &db, &g, &buildings, &root, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                let none = objects.is_empty();
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    if none { a.warn(t("No roof here is flat enough to hold snow")); }
                }) as Finish)
            });
        }
        GeneratorKind::Ivy(g) => {
            let root = app.settings.tools.work_drive.clone();
            if !root.is_dir() {
                app.warn(t("Set the work drive in the settings first"));
                return;
            }
            let (area, _) = area_bounds(&polygons, world.meta.size_m());
            lite.objects = world.objects.clone();
            app.spawn(label, move |job| {
                let buildings = dz_core::ivy::buildings(&lite, &db, &g, area.as_ref());
                if buildings.is_empty() {
                    return Ok(Box::new(move |a: &mut App| {
                        a.warn(t("There is nothing here to cover with ivy"));
                    }) as Finish);
                }
                let objects = dz_core::ivy::ivy_objects(&mut lite, &db, &g, &buildings, job)?;
                let models = model_list(&lite);
                prewarm_models(&db, &models);
                let none = objects.is_empty();
                Ok(Box::new(move |a: &mut App| {
                    store_generated(a, id, models, objects);
                    if none { a.warn(t("No wall or roof here had room for ivy")); }
                }) as Finish)
            });
        }
        _ => {}
    }
}

/// Raw structure placements collected on the UI thread without touching disk (`ModelDb`).
type RawBuildings = (Vec<String>, Vec<(f32, f32, f32, f32, u32)>);

fn buildings_raw(w: &World) -> RawBuildings {
    buildings_raw_without(w, &std::collections::HashSet::new())
}

/// The same without some of the objects, as those a generator is about to replace.
fn buildings_raw_without(w: &World, skip: &std::collections::HashSet<u32>) -> RawBuildings {
    let models = model_list(w);
    let is_building: Vec<bool> = models.iter().map(|path| {
        path.contains("\\structures") && !path.contains("\\roads\\") && !path.contains("\\walls\\") && !path.contains("\\rail\\") && !dz_core::power_net::is_line(path)
    }).collect();
    let placed = w.objects.iter().filter_map(|(id, o)| {
        if !is_building.get(o.model as usize).copied().unwrap_or(false) || skip.contains(&id) { return None; }
        Some((o.x, o.z, o.yaw, o.scale, o.model))
    }).collect();
    (models, placed)
}

/// Resolves raw structure placements to `(x, z, yaw, half_x, half_z)` on a background thread.
fn resolve_buildings(raw: &RawBuildings, db: &dz_core::model_info::ModelDb) -> Vec<[f32; 5]> {
    use rayon::prelude::*;
    let (models, placed) = raw;
    let mut used = vec![false; models.len()];
    for &(_, _, _, _, model) in placed {
        if let Some(u) = used.get_mut(model as usize) {
            *u = true;
        }
    }
    let unique_ids: Vec<usize> = used.iter().enumerate().filter_map(|(i, &u)| u.then_some(i)).collect();
    let resolved: Vec<(usize, dz_core::model_info::ModelInfo)> = unique_ids
        .par_iter()
        .map(|&i| {
            let info = db.get(&models[i]);
            let info = if info.known { info } else { dz_core::model_info::ModelInfo { min: [-4.0, 0.0, -4.0], max: [4.0; 3], ..Default::default() } };
            (i, info)
        })
        .collect();
    let mut infos: Vec<dz_core::model_info::ModelInfo> = vec![dz_core::model_info::ModelInfo { min: [-4.0, 0.0, -4.0], max: [4.0; 3], ..Default::default() }; models.len()];
    for (i, info) in resolved {
        infos[i] = info;
    }
    placed
        .par_iter()
        .map(|&(x, z, yaw, scale, model)| {
            let info = &infos[model as usize];
            // The middle of a long barn can be far from where its model begins.
            let f = dz_core::footprint::Footprint::of(&Obj { x, z, yaw, scale, elevation: 0.0, pitch: 0.0, roll: 0.0, model: 0, flags: 0 }, info);
            [f.centre[0], f.centre[1], yaw, f.half[0], f.half[1]]
        })
        .collect()
}

/// Warms `ModelDb` on a background thread so `store_generated` and the next viewport frame
/// do not stall on `.p3d` disk I/O on the UI thread.
fn prewarm_models(db: &dz_core::model_info::ModelDb, models: &[String]) {
    use rayon::prelude::*;
    let mut norm: Vec<String> = models.iter().map(|m| ObjectStore::normalize_path(m)).collect();
    norm.sort_unstable();
    norm.dedup();
    norm.par_iter().for_each(|m| {
        let _ = db.get(m);
    });
}

/// What a generator changed in the mask becomes its mask modifier, replacing its earlier run.
/// One step to undo with the objects stored just before; a generator without objects uses
/// [`put_mask`], or the step of something else would be joined to it.
fn store_mask(a: &mut App, id: u64, name: &str, data: Vec<u8>) {
    store_mask_checked(a, id, name, data, None);
}

/// Like [`store_mask`], skipping the second un-tiered tile-limit pass when the generator already
/// enforced the tile limit with protected bed/shore layers (e.g. [`dz_core::pond_shore::make`]).
fn store_mask_checked(a: &mut App, id: u64, name: &str, data: Vec<u8>, prechecked: Option<usize>) {
    if put_mask(a, id, name, data, prechecked) {
        if let Some(d) = a.doc.as_mut() { d.history.group_last(2, name); }
    }
}

/// Stores the mask of a generator as a step to undo of its own. False when nothing changed.
fn put_mask(a: &mut App, id: u64, name: &str, data: Vec<u8>, prechecked: Option<usize>) -> bool {
    let Some(d) = a.doc.as_ref() else { return false };
    if d.world.mask.data.len() != data.len() { return false; }
    let old = d.world.generators.iter().find(|g| g.id == id).and_then(|g| g.mask_modifier);
    let tiles = dz_core::maskmod::diff_tiles(&d.world.mask.data, &data, d.world.mask.width, d.world.mask.height, |x, y| old.is_some_and(|m| d.world.mask_covered(m, x, y)));
    if tiles.is_empty() && old.is_none() { return false; }
    crate::maskmods::store_checked(a, Some(id), dz_core::maskmod::MaskKind::Paint, name.to_string(), tiles, prechecked).is_some()
}

/// Takes objects off the map in a background task, after putting back what the last run took.
fn run_remove(app: &mut App, id: u64, label: String, r: dz_core::library::RemoveGen, polygons: Vec<MapShape>, lines: Vec<Vec<[f32; 2]>>) {
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let Some(index) = w.generators.iter().position(|g| g.id == id) else { return };
    let mut owned: std::collections::HashSet<u32> = w.generators.iter().flat_map(|g| g.objects.iter().copied()).collect();
    owned.extend(w.routes.iter().flat_map(|rt| rt.objects.iter().copied()));
    let candidates: Vec<(u32, (f32, f32, u32))> = w.objects.iter()
        .filter(|(i, o)| !owned.contains(i) && o.flags & dz_core::objects::FLAG_LOCKED == 0)
        .map(|(i, o)| (i, (o.x, o.z, o.model)))
        .collect();
    let models = model_list(w);
    let saved_removed = w.generators[index].removed.clone();
    let start_rev = doc.history.revision;
    app.spawn(label, move |_| {
        let area = (!polygons.is_empty()).then(|| dz_core::shapes::PolygonIndex::new(&ShapeLayer { name: String::new(), visible: true, shapes: polygons.clone() }));
        let items: Vec<(f32, f32, u32)> = candidates.iter().map(|c| c.1).collect();
        let hits = gen::remove_hits(&items, &models, &r, area.as_ref(), &lines);
        let taken: Vec<u32> = candidates.into_iter().zip(hits).filter(|(_, hit)| *hit).map(|(c, _)| c.0).collect();
        // Also check which previously removed objects would be taken again, so they stay removed.
        let mut restored_models = Vec::new();
        let mut known = std::collections::HashMap::<&str, u32>::new();
        let restored_items: Vec<(f32, f32, u32)> = saved_removed.iter().map(|s| {
            let o = s.object(0);
            let m = *known.entry(s.model.as_str()).or_insert_with(|| {
                restored_models.push(s.model.clone());
                restored_models.len() as u32 - 1
            });
            (o.x, o.z, m)
        }).collect();
        let restored_hits = if restored_items.is_empty() {
            Vec::new()
        } else {
            gen::remove_hits(&restored_items, &restored_models, &r, area.as_ref(), &lines)
        };
        Ok(Box::new(move |a: &mut App| {
            let count = if a.doc.as_ref().is_some_and(|d| d.history.revision == start_rev) {
                apply_precomputed_remove(a, id, taken, restored_hits)
            } else {
                swap_objects(a, id, &r, &polygons, &lines)
            };
            a.info(tf("{0} objects removed", &[&count.to_string()]));
        }) as Finish)
    });
}

/// Applies the precomputed result of a `Remove` generator on the UI thread using batch ops.
fn apply_precomputed_remove(app: &mut App, id: u64, taken: Vec<u32>, restored_hits: Vec<bool>) -> usize {
    let Some(doc) = &mut app.doc else { return 0 };
    let Some(index) = doc.world.generators.iter().position(|g| g.id == id) else { return 0 };
    let name = doc.world.generators[index].name.clone();
    let before = doc.world.generators.clone();
    let world = &mut doc.world;
    let prev = std::mem::take(&mut world.generators[index].removed);
    let mut kept_removed = Vec::new();
    let mut to_restore = Vec::new();
    for (saved, hit) in prev.into_iter().zip(restored_hits.into_iter().chain(std::iter::repeat(false))) {
        if hit {
            kept_removed.push(saved);
        } else {
            let model = world.objects.intern(&saved.model);
            to_restore.push(saved.object(model));
        }
    }
    let restore_count = to_restore.len();
    let restored = world.objects.insert_many(to_restore, restore_count);
    let models = model_list(world);
    let removed_now = world.objects.remove_many(&taken);
    let mut change = Vec::with_capacity(restored.len() + removed_now.len());
    for (new_id, o) in restored {
        change.push((new_id, None, Some(o)));
    }
    for (old_id, o) in removed_now {
        kept_removed.push(dz_core::library::RemovedObject::new(&models[o.model as usize], &o));
        change.push((old_id, Some(o), None));
    }
    let count = kept_removed.len();
    world.generators[index].removed = kept_removed;
    doc.history.push(name.clone(), Change::Generators(before));
    doc.history.push(name.clone(), Change::Objects(change));
    doc.history.group_last(2, name);
    doc.dirty.objects = true;
    let doc = app.doc.as_ref().unwrap();
    app.selection.retain(|i| doc.world.objects.get(*i).is_some());
    app.selection_rev += 1;
    count
}

/// The objects a generator may take off the map and `r` asks for: not those of other generators
/// and roads, nor locked ones.
fn removable(w: &World, r: &dz_core::library::RemoveGen, polygons: &[MapShape], lines: &[Vec<[f32; 2]>]) -> Vec<u32> {
    let mut owned: std::collections::HashSet<u32> = w.generators.iter().flat_map(|g| g.objects.iter().copied()).collect();
    owned.extend(w.routes.iter().flat_map(|r| r.objects.iter().copied()));
    let candidates: Vec<(u32, (f32, f32, u32))> = w.objects.iter().filter(|(i, o)| !owned.contains(i) && o.flags & dz_core::objects::FLAG_LOCKED == 0).map(|(i, o)| (i, (o.x, o.z, o.model))).collect();
    let items: Vec<(f32, f32, u32)> = candidates.iter().map(|c| c.1).collect();
    let area = (!polygons.is_empty()).then(|| dz_core::shapes::PolygonIndex::new(&ShapeLayer { name: String::new(), visible: true, shapes: polygons.to_vec() }));
    let hits = gen::remove_hits(&items, &model_list(w), r, area.as_ref(), lines);
    candidates.into_iter().zip(hits).filter(|(_, hit)| *hit).map(|(c, _)| c.0).collect()
}

/// Puts back what a generator took off the map and takes what `r` asks for now, as one step to
/// undo. Returns how many objects it took.
fn swap_objects(app: &mut App, id: u64, r: &dz_core::library::RemoveGen, polygons: &[MapShape], lines: &[Vec<[f32; 2]>]) -> usize {
    let Some(doc) = &mut app.doc else { return 0 };
    let Some(index) = doc.world.generators.iter().position(|g| g.id == id) else { return 0 };
    let name = doc.world.generators[index].name.clone();
    let before = doc.world.generators.clone();
    let world = &mut doc.world;
    let prev = std::mem::take(&mut world.generators[index].removed);
    let to_restore: Vec<Obj> = prev.into_iter().map(|saved| {
        let model = world.objects.intern(&saved.model);
        saved.object(model)
    }).collect();
    let restore_count = to_restore.len();
    let restored = world.objects.insert_many(to_restore, restore_count);
    let mut change = Vec::with_capacity(restored.len());
    let mut back = std::collections::HashSet::with_capacity(restored.len());
    for (new, o) in restored {
        back.insert(new);
        change.push((new, None, Some(o)));
    }
    let taken = removable(world, r, polygons, lines);
    let models = model_list(world);
    let removed_now = world.objects.remove_many(&taken);
    let mut removed = Vec::with_capacity(removed_now.len());
    let mut again = std::collections::HashSet::new();
    for (i, o) in removed_now {
        removed.push(dz_core::library::RemovedObject::new(&models[o.model as usize], &o));
        // Back and away again in one run is no change at all.
        if back.remove(&i) { again.insert(i); } else { change.push((i, Some(o), None)); }
    }
    change.retain(|c: &(u32, Option<Obj>, Option<Obj>)| !again.contains(&c.0));
    let count = removed.len();
    world.generators[index].removed = removed;
    doc.history.push(name.clone(), Change::Generators(before));
    doc.history.push(name.clone(), Change::Objects(change));
    doc.history.group_last(2, name);
    doc.dirty.objects = true;
    let doc = app.doc.as_ref().unwrap();
    app.selection.retain(|i| doc.world.objects.get(*i).is_some());
    app.selection_rev += 1;
    count
}

/// After a dam or lakes hold new water: the River generators that now run into it are made again
/// to go through it, and when Biomes has streams of its own, `hint` says to generate it again.
fn rivers_through_new_water(a: &mut App, hint: String) {
    let Some(d) = &a.doc else { return };
    let held = dz_core::dams::held_rivers(&d.world);
    let biomes = d.world.generators.iter().any(|g| matches!(g.kind, GeneratorKind::Biomes(ref b) if b.water) && !g.courses.is_empty());
    let rivers: Vec<u64> = held.into_iter().filter(|h| d.world.generators.iter().any(|g| g.id == *h && matches!(g.kind, GeneratorKind::River(_)))).collect();
    for h in rivers {
        a.queue_generator(h);
    }
    if biomes {
        a.info(hint);
    }
}

/// What a generator fills: its polygons, or the whole map without any.
/// What painting water into the satellite image needs, taken before a generator runs: the size
/// of the image, the colours of the surfaces and the settings, in the style of the Biomes of the
/// map, or else of the Satellite tool. `None` when it is not painted or there is no image.
type WaterSatellite = Option<((usize, usize), Vec<[u8; 3]>, dz_core::satgen::SatGenSettings)>;

fn water_satellite(app: &App, world: &World, paints: bool) -> WaterSatellite {
    world.satellite.as_ref().filter(|_| paints).map(|s| {
        let colours: Vec<[u8; 3]> = world.layers.iter().enumerate().map(|(i, l)| app.sat.gen_colours.get(i).copied().unwrap_or_else(|| dz_core::satgen::ground_colour(&l.name))).collect();
        let settings = world.generators.iter().find_map(|o| match &o.kind { GeneratorKind::Biomes(b) => Some(b.sat.clone()), _ => None }).unwrap_or_else(|| app.sat.gen.clone());
        ((s.width, s.height), colours, settings)
    })
}

/// The satellite tiles under `lakes` and their shores, painted from `mask` (the mask with their
/// beds and shores), in the background job of a generator.
#[allow(clippy::too_many_arguments)]
fn paint_water_satellite(lite: &mut World, root: &std::path::Path, sat: WaterSatellite, mask: Option<&[u8]>, lakes: &[&[[f32; 2]]], style: dz_core::ponds::PondStyle, shore: &dz_core::pond_shore::PondShore, job: &dz_core::Job) -> Option<(std::collections::HashMap<dz_core::satmod::Key, dz_core::satmod::Tile>, (usize, usize))> {
    let empty: &[Vec<[f32; 2]>] = &[];
    let with_holes: Vec<(&[[f32; 2]], &[Vec<[f32; 2]>], dz_core::ponds::PondStyle)> = lakes.iter().map(|l| (*l, empty, style)).collect();
    paint_water_satellite_with_holes(lite, root, sat, mask, &with_holes, shore, job)
}

#[allow(clippy::too_many_arguments)]
fn paint_water_satellite_with_holes(lite: &mut World, root: &std::path::Path, sat: WaterSatellite, mask: Option<&[u8]>, lakes: &[(&[[f32; 2]], &[Vec<[f32; 2]>], dz_core::ponds::PondStyle)], shore: &dz_core::pond_shore::PondShore, job: &dz_core::Job) -> Option<(std::collections::HashMap<dz_core::satmod::Key, dz_core::satmod::Tile>, (usize, usize))> {
    let (((width, height), colours, settings), mask) = (sat?, mask?);
    job.stage("Painting the satellite");
    lite.mask.data.clear();
    lite.mask.data.extend_from_slice(mask);
    let mpp = lite.meta.size_m() / width as f32;
    let (looks, missing) = dz_core::satgen::read_looks(root, &lite.layers, &colours, &settings, mpp);
    if missing > 0 { job.log(dz_core::satgen::missing_pieces(missing)); }
    Some((dz_core::ponds::satellite_with_holes(lite, lakes, shore, &settings, &looks, width, height, job), (width, height)))
}

/// Keeps the satellite tiles of generator `id` (or takes away those of an earlier run).
fn store_water_satellite(a: &mut App, id: u64, name: &str, satellite: Option<(std::collections::HashMap<dz_core::satmod::Key, dz_core::satmod::Tile>, (usize, usize))>) {
    let known = a.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).and_then(|g| g.sat_modifier);
    let sat = match satellite {
        Some((tiles, size)) if !tiles.is_empty() => crate::satellite::store_tiles(a, known, name, name.to_string(), tiles, size),
        _ => {
            if let Some(k) = known { crate::satellite::remove_tiles(a, k, name); }
            None
        }
    };
    if let Some(g) = a.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)) { g.sat_modifier = sat; }
}

/// Takes off the map what stands in `waters` (shores and heights of the water) for generator
/// `id`, and puts back what an earlier run took and the water no longer covers. Returns how
/// many objects are under the water now.
fn take_drowned(a: &mut App, id: u64, waters: &[(&[[f32; 2]], f32)]) -> usize {
    let empty: &[Vec<[f32; 2]>] = &[];
    let with_holes: Vec<(&[[f32; 2]], &[Vec<[f32; 2]>], f32)> = waters.iter().map(|&(lake, level)| (lake, empty, level)).collect();
    take_drowned_with_holes(a, id, &with_holes)
}

fn take_drowned_with_holes(a: &mut App, id: u64, waters: &[(&[[f32; 2]], &[Vec<[f32; 2]>], f32)]) -> usize {
    let (taken, kept) = a.doc.as_ref().map(|d| {
        let w = &d.world;
        let kept = w.generators.iter().find(|g| g.id == id).map(|g| g.removed.iter().map(|s| { let o = s.object(0); waters.iter().any(|(lake, holes, level)| dz_core::ponds::drowns_with_holes(&w.base, lake, holes, *level, o.x, o.z)) }).collect()).unwrap_or_default();
        (dz_core::ponds::drowned_with_holes(w, waters), kept)
    }).unwrap_or_default();
    apply_precomputed_remove(a, id, taken, kept)
}

fn area_bounds(polygons: &[MapShape], size: f32) -> (Option<dz_core::shapes::PolygonIndex>, [f32; 4]) {
    if polygons.is_empty() {
        return (None, [0.0, 0.0, size, size]);
    }
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in polygons.iter().flat_map(|x| &x.points) {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    (Some(dz_core::shapes::PolygonIndex::new(&ShapeLayer { name: String::new(), visible: true, shapes: polygons.to_vec() })), b)
}

/// Width over which erosion and terraces fade out at the edge of a shape, in metres.
const AREA_EDGE: f32 = 40.0;

/// Runs a terrain generator on the base terrain. With an area the result is kept only inside
/// it, fading into the terrain around over `edge` metres.
fn height_job(app: &mut App, title: String, area: Option<dz_core::shapes::PolygonIndex>, edge: f32, f: impl FnOnce(&mut dz_core::terrain::Heightmap, &dz_core::Job) + Send + 'static) {
    let Some(doc) = &app.doc else { return };
    let mut base = doc.world.base.clone();
    let label = title.clone();
    app.spawn(title, move |job| {
        let original = area.as_ref().map(|_| base.clone());
        f(&mut base, job);
        if let (Some(area), Some(original)) = (&area, &original) {
            gen::blend_in_area(original, &mut base, area, edge);
        }
        job.check()?;
        Ok(Box::new(move |a: &mut App| a.apply_heights(&label, base.data)) as Finish)
    });
    // Also when it follows another task of the generator, as the beaches of a coast do.
    app.task_is_generator(false);
}

/// Replaces the terrain modifier of a generator with a new one, undone together with its objects.
fn store_modifier(app: &mut App, id: u64, modifier: dz_core::world::TerrainModifier) {
    store_modifier_in(app, id, modifier, false);
}

/// [`store_modifier`] into the generator's own modifier or, with `second`, its bed of streams.
fn store_modifier_in(app: &mut App, id: u64, mut modifier: dz_core::world::TerrainModifier, second: bool) {
    // The ground of a map of the game stays as the game has it.
    if app.ground_locked() { return; }
    let Some(doc) = &mut app.doc else { return };
    let Some(index) = doc.world.generators.iter().position(|g| g.id == id) else { return };
    let before = doc.world.modifiers.clone();
    let name = doc.world.generators[index].name.clone();
    modifier.name = name.clone();
    let g = &doc.world.generators[index];
    let known = if second { g.river_modifier.or_else(|| doc.world.lost_bed(&name)) } else { g.modifier };
    let at = known.and_then(|m| doc.world.modifiers.iter().position(|x| x.id == m));
    modifier.id = known.unwrap_or_else(|| doc.world.new_modifier_id());
    let g = &mut doc.world.generators[index];
    *(if second { &mut g.river_modifier } else { &mut g.modifier }) = Some(modifier.id);
    let mut area = at.and_then(|k| doc.world.modifier_rect(&doc.world.modifiers[k]));
    if let Some(r) = doc.world.modifier_rect(&modifier) { area = Some(area.map_or(r, |a| a.union(r))); }
    match at {
        Some(k) => doc.world.modifiers[k] = modifier,
        None => doc.world.modifiers.push(modifier),
    }
    doc.history.push(name.clone(), Change::Modifiers(before));
    doc.history.group_last(2, name);
    if let Some(r) = area {
        doc.world.recompose(Some(r));
        app.height_changed(r);
    }
}

/// Puts the generated roads with the bridges and fords of a river in place, as part of the
/// generator's step to undo. When the roads were changed meanwhile they are left as they are.
fn store_roads(app: &mut App, label: &str, before: dz_core::road_net::RoadNet, net: dz_core::road_net::RoadNet, bridges: usize) {
    let Some(doc) = &mut app.doc else { return };
    if doc.world.road_net != before {
        app.warn(t("The roads were changed while the generator ran, so no bridges or fords were made. Run it again."));
        return;
    }
    doc.world.road_net = net;
    doc.history.push(label.to_string(), dz_core::edit::Change::RoadNet(before));
    doc.history.group_last(2, label.to_string());
    app.info(tf("{0}: {1} bridges, and fords where streams cross the roads", &[label, &bridges.to_string()]));
}

/// Takes away the terrain modifier a generator made earlier.
fn clear_modifier(app: &mut App, id: u64) {
    clear_modifier_in(app, id, false);
}

/// [`clear_modifier`] of the generator's own modifier or, with `second`, its bed of streams.
fn clear_modifier_in(app: &mut App, id: u64, second: bool) {
    let Some(doc) = &mut app.doc else { return };
    let Some(g) = doc.world.generators.iter_mut().find(|g| g.id == id) else { return };
    let Some(m) = (if second { g.river_modifier.take() } else { g.modifier.take() }) else { return };
    let name = g.name.clone();
    app.set_modifiers(&name, |list| list.retain(|x| x.id != m));
}

fn model_list(w: &World) -> Vec<String> {
    w.objects.models.iter().map(|m| m.path.clone()).collect()
}

/// Puts the new result of a generator in place of its previous one, as one undo step.
fn store_generated(app: &mut App, id: u64, models: Vec<String>, objects: Vec<Obj>) -> Vec<u32> {
    // Generators count heights from the model's origin; a model with a LandContact LOD rests on
    // its contact points instead, as it does when placed by hand.
    let rest: Vec<f32> = models.iter().map(|m| { let i = app.db.get(&ObjectStore::normalize_path(m)); if i.contact_count > 0 { i.contact_y } else { 0.0 } }).collect();
    let Some(doc) = &mut app.doc else { return Vec::new() };
    let Some(index) = doc.world.generators.iter().position(|g| g.id == id) else { return Vec::new() };
    let before = doc.world.generators.clone();
    let old = doc.world.generators[index].objects.clone();
    let layer = old.first().and_then(|i| doc.world.objects.get(*i)).map(|o| o.layer()).unwrap_or_else(|| doc.world.target_layer());
    let removed = doc.world.objects.remove_many(&old);
    let map: Vec<u32> = models.iter().map(|m| doc.world.objects.intern(m)).collect();
    let count = objects.len();
    let added = doc.world.objects.insert_many(
        objects.into_iter().map(|mut o| {
            if o.flags & dz_core::objects::FLAG_ABSOLUTE == 0 { o.elevation -= rest[o.model as usize] * o.scale; }
            o.model = map[o.model as usize];
            o.set_layer(layer);
            o
        }),
        count,
    );
    let mut change = Vec::with_capacity(removed.len() + added.len());
    for (i, o) in removed {
        change.push((i, Some(o), None));
    }
    let mut ids = Vec::with_capacity(added.len());
    for (new, o) in added {
        change.push((new, None, Some(o)));
        ids.push(new);
    }
    doc.world.generators[index].objects = ids.clone();
    let label = doc.world.generators[index].name.clone();
    let mut group = vec![Change::Objects(change), Change::Generators(before)];
    let old_set: std::collections::HashSet<u32> = if doc.world.modifiers.iter().any(|m| m.attached.is_some()) {
        old.iter().copied().collect()
    } else {
        std::collections::HashSet::new()
    };
    let had_pads = !old_set.is_empty() && doc.world.modifiers.iter().any(|m| m.attached.is_some_and(|a| old_set.contains(&a)));
    if had_pads {
        let modifiers = doc.world.modifiers.clone();
        doc.world.modifiers.retain(|m| !m.attached.is_some_and(|a| old_set.contains(&a)));
        doc.world.recompose(None);
        group.push(Change::Modifiers(modifiers));
    }
    doc.history.push(label, Change::Group(group));
    doc.dirty.objects = true;
    let doc = app.doc.as_ref().unwrap();
    app.selection.retain(|i| doc.world.objects.get(*i).is_some());
    app.selection_rev += 1;
    if had_pads { app.whole_height_changed(); }
    ids
}

/// The eyedropper for satellite colours.
pub fn take_sample(app: &mut App, x: f32, z: f32) {
    let Some(id) = app.sampling.take() else { return };
    let Some(doc) = &mut app.doc else { return };
    let size = doc.world.meta.size_m();
    let Some(img) = &doc.world.satellite else { return };
    let (px, py) = (((x / size * img.width as f32) as usize).min(img.width - 1), (((1.0 - z / size) * img.height as f32) as usize).min(img.height - 1));
    let at = (py * img.width + px) * 3;
    let sample = forest_core::mask::Rgb8([img.data[at], img.data[at + 1], img.data[at + 2]]);
    let kind = doc.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind).or_else(|| app.library.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind));
    if let Some(GeneratorKind::Forest(f)) = kind {
        if let Some(c) = &mut f.color_filter { c.samples.push(sample); }
    }
    app.lib_dirty = true;
}

/// A model of an object preset chosen by weight, with the preset's placement options.
pub fn pick_from_preset(app: &mut App, id: u64, seed: u32) -> Option<(String, (bool, bool, f32, f32))> {
    let p = app.object_preset(id)?;
    let pick = pick_in_preset(p, seed);
    if pick.is_none() {
        app.warn(t("This preset has no models yet"));
    }
    pick
}

/// A model of an object preset chosen by weight from `seed`, with the preset's options
/// (random rotation, align to slope, smallest and largest size).
pub fn pick_in_preset(p: &dz_core::library::ObjectPreset, seed: u32) -> Option<(String, (bool, bool, f32, f32))> {
    let total: f32 = p.items.iter().map(|i| i.1).sum();
    if p.items.is_empty() || total <= 0.0 {
        return None;
    }
    let mut pick = ((seed >> 8) as f32 / (u32::MAX >> 8) as f32) * total;
    let mut model = &p.items[0].0;
    for (m, w) in &p.items {
        model = m;
        pick -= w;
        if pick <= 0.0 { break; }
    }
    Some((model.clone(), (p.random_yaw, p.align, p.scale_min, p.scale_max)))
}

/// Places one model of an object preset.
pub fn place_preset(app: &mut App, id: u64, x: f32, z: f32) {
    let seed = (x.to_bits() ^ z.to_bits().rotate_left(13)).wrapping_mul(2654435761);
    let Some((model, options)) = pick_from_preset(app, id, seed) else { return };
    let saved = (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max);
    (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max) = options;
    crate::viewport::place_model(app, &model, x, z);
    (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max) = saved;
}

/// Road catalog: manage custom roads (for both classic routes and generated roads), classic 3D
/// road parts, custom road decals/markings, and custom junction entry lines.
pub fn road_catalog_window(app: &mut App, ctx: &egui::Context, open: &mut bool) {
    use crate::road_net_ui::RoadCatalogTab;
    let title = t("Road catalog");
    crate::theme::PopupWindow::new(egui::Id::new("road_catalog"), &title)
        .default_size([660.0, 560.0])
        .min_size([460.0, 360.0])
        .show(ctx, open, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut app.net.catalog_tab, RoadCatalogTab::Roads, t("Roads"));
                ui.selectable_value(&mut app.net.catalog_tab, RoadCatalogTab::Decals, t("Road decals & markings"));
                ui.selectable_value(&mut app.net.catalog_tab, RoadCatalogTab::EntryLines, t("Junction lines"));
                ui.selectable_value(&mut app.net.catalog_tab, RoadCatalogTab::Signs, t("Road signs"));
            });
            ui.separator();
            match app.net.catalog_tab {
                RoadCatalogTab::Roads => road_catalog_roads_tab(app, ctx, ui),
                RoadCatalogTab::Decals => road_catalog_decals_tab(app, ctx, ui),
                RoadCatalogTab::EntryLines => road_catalog_entry_lines_tab(app, ctx, ui),
                RoadCatalogTab::Signs => road_catalog_signs_tab(app, ui),
            }
        });
}

fn road_catalog_roads_tab(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui) {
    let root = app.settings.tools.work_drive.clone();
    // Create a new custom road family (works in generated roads right away, and in classic routes
    // once 3D parts are added below).
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.strong(t("New custom road"));
            ui.add(egui::TextEdit::singleline(&mut app.net.catalog_new_name).hint_text(t("Road name (e.g. my_highway)")).desired_width(170.0));
            if app.net.catalog_new_preset.is_empty() {
                app.net.catalog_new_preset = "asf2".into();
            }
            let preset_label = app.net.catalog_new_preset.clone();
            egui::ComboBox::from_id_salt("cat_new_preset").selected_text(preset_label).width(80.0).show_ui(ui, |ui| {
                for p in ["asf1", "asf2", "asf3", "city", "grav", "mud"] {
                    ui.selectable_value(&mut app.net.catalog_new_preset, p.to_string(), p);
                }
            });
            let clean: String = app.net.catalog_new_name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
            let can_add = !clean.is_empty() && app.doc.is_some();
            if ui.add_enabled(can_add, egui::Button::new(format!("+ {}", t("Create")))).clicked() {
                if let Some(d) = &mut app.doc {
                    if !d.world.custom_roads.iter().any(|c| c.family.eq_ignore_ascii_case(&clean)) {
                        d.world.custom_roads.push(dz_core::world::CustomRoad::from_preset(&clean, &app.net.catalog_new_preset));
                        d.history.revision += 1;
                    }
                }
                app.line.family = clean.clone();
                app.net.family = clean;
                app.net.catalog_new_name.clear();
                app.sync_road_families();
            }
        });
    });
    ui.add_space(4.0);

    let families = app.road_families.clone();
    let mut delete_custom = false;
    let mut create_override = false;
    let is_custom = app.doc.as_ref().is_some_and(|d| d.world.custom_roads.iter().any(|c| c.family.eq_ignore_ascii_case(&app.line.family)));
    row(ui, &t("Road type"), |ui| {
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("cat_family").selected_text(app.line.family.clone()).show_ui(ui, |ui| {
                for f in families {
                    ui.selectable_value(&mut app.line.family, f.clone(), f);
                }
            });
            if app.doc.is_some() {
                if is_custom {
                    if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete custom road")).clicked() {
                        delete_custom = true;
                    }
                } else if !app.line.family.is_empty() {
                    if ui.small_button(t("Customize look")).on_hover_text(t("Edit this road type's width, texture and surface for generated roads.")).clicked() {
                        create_override = true;
                    }
                }
            }
        });
    });
    let family = app.line.family.clone();
    if delete_custom {
        if let Some(d) = &mut app.doc {
            d.world.custom_roads.retain(|c| !c.family.eq_ignore_ascii_case(&family));
            d.history.revision += 1;
        }
        app.sync_road_families();
        return;
    }
    if create_override {
        if let Some(d) = &mut app.doc {
            let style = dz_core::road_net::RoadStyle::of_world(Some(&root), &d.world.custom_roads, &d.world.road_added, &family);
            d.world.custom_roads.push(dz_core::world::CustomRoad::from_style(&family, &style));
            d.history.revision += 1;
        }
        app.sync_road_families();
    }

    let mut remove: Option<String> = None;
    let mut dropped: Option<(u32, String)> = None;
    let mut add: Option<u32> = None;
    let mut custom_changed = false;

    egui::ScrollArea::vertical().max_height(410.0).show(ui, |ui| {
        // Generated road look editor (when this road type has a custom definition).
        let custom_idx = app.doc.as_ref().and_then(|d| d.world.custom_roads.iter().position(|c| c.family.eq_ignore_ascii_case(&family)));
        if let Some(idx) = custom_idx {
            let straight_path = app.road_catalog.iter().find(|c| c.family.eq_ignore_ascii_case(&family) && c.category == 3).map(|c| c.path.clone());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong(t("Generated road look"));
                    if let Some(sp) = straight_path.as_deref() {
                        if ui.small_button(t("Read look from straight part")).clicked() {
                            let full = if std::path::Path::new(sp).is_absolute() { std::path::PathBuf::from(sp) } else { root.join(sp.trim_start_matches(['\\', '/'])) };
                            if let Some(style) = std::fs::read(&full).ok().and_then(|b| forest_core::mlod::Model::read(&b).ok()).and_then(|m| dz_core::road_net::RoadStyle::from_model(&m)) {
                                if let Some(d) = &mut app.doc {
                                    d.world.custom_roads[idx] = dz_core::world::CustomRoad::from_style(&family, &style);
                                    custom_changed = true;
                                }
                            }
                        }
                    }
                });
                let mut browse_tex = false;
                let mut import_tex = false;
                let mut browse_mat = false;
                let tex_preview = app.doc.as_ref().and_then(|d| {
                    let c = d.world.custom_roads.get(idx)?;
                    crate::road_net_ui::thumb_for(&mut app.net, ctx, &root, &d.world.pictures, &c.texture)
                });
                if let Some(d) = &mut app.doc {
                    let c = &mut d.world.custom_roads[idx];
                    let before = c.clone();
                    row(ui, &t("Width m"), |ui| {
                        ui.add(crate::theme::ValueField::new(&mut c.width, 1.0..=40.0));
                    });
                    row(ui, &t("Texture repeat m"), |ui| {
                        ui.add(crate::theme::ValueField::new(&mut c.period, 0.5..=100.0));
                    });
                    row(ui, &t("Paved"), |ui| {
                        ui.checkbox(&mut c.paved, t("Paved (asphalt / concrete)"));
                    });
                    row(ui, &t("In-game map"), |ui| {
                        egui::ComboBox::from_id_salt("cat_map_kind").selected_text(c.map.clone()).show_ui(ui, |ui| {
                            for m in ["main road", "road", "track"] {
                                ui.selectable_value(&mut c.map, m.to_string(), m);
                            }
                        });
                    });
                    row(ui, &t("Roadway surface"), |ui| {
                        let shown = c.roadway.rsplit(['\\', '/']).next().unwrap_or(&c.roadway).to_string();
                        egui::ComboBox::from_id_salt("cat_roadway").selected_text(shown).show_ui(ui, |ui| {
                            for (label, path) in [
                                ("Asphalt", "dz\\surfaces\\data\\roadway\\asphalt_ext.tga"),
                                ("Concrete", "dz\\surfaces\\data\\roadway\\concrete_ext.tga"),
                                ("Dirt", "dz\\surfaces\\data\\roadway\\dirt_ext.tga"),
                                ("Gravel", "dz\\surfaces\\data\\roadway\\gravel_ext.tga"),
                            ] {
                                ui.selectable_value(&mut c.roadway, path.to_string(), label);
                            }
                        });
                    });
                    row(ui, &t("Texture"), |ui| {
                        let avail = ui.available_width();
                        ui.allocate_ui_with_layout(egui::vec2(avail, 24.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(t("Import...")).clicked() {
                                import_tex = true;
                            }
                            if ui.small_button(t("Browse P:...")).clicked() {
                                browse_tex = true;
                            }
                            let img_room = if tex_preview.is_some() { 30.0 } else { 0.0 };
                            let field_w = (ui.available_width() - img_room - 6.0).max(40.0);
                            ui.add(egui::TextEdit::singleline(&mut c.texture).desired_width(field_w));
                            if let Some(tid) = tex_preview {
                                ui.image((tid, egui::vec2(22.0, 22.0)));
                            }
                        });
                    });
                    row(ui, &t("Material (.rvmat)"), |ui| {
                        let avail = ui.available_width();
                        ui.allocate_ui_with_layout(egui::vec2(avail, 24.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(t("Browse P:...")).clicked() {
                                browse_mat = true;
                            }
                            let field_w = (ui.available_width() - 6.0).max(40.0);
                            ui.add(egui::TextEdit::singleline(&mut c.material).desired_width(field_w));
                        });
                    });
                    if *c != before {
                        custom_changed = true;
                    }
                }
                if browse_tex {
                    let mut dlg = rfd::FileDialog::new().add_filter(t("Textures"), &dz_core::pictures::EXTENSIONS);
                    if root.is_dir() {
                        dlg = dlg.set_directory(&root);
                    }
                    if let Some(file) = dlg.pick_file() {
                        let rel = file.strip_prefix(&root).unwrap_or(&file).to_string_lossy().replace('/', "\\");
                        if let Some(d) = &mut app.doc {
                            d.world.custom_roads[idx].texture = rel;
                            custom_changed = true;
                        }
                    }
                }
                if import_tex {
                    if let Some(file) = rfd::FileDialog::new().add_filter(t("Pictures"), &dz_core::pictures::EXTENSIONS).pick_file() {
                        if let Some(d) = &mut app.doc {
                            match dz_core::pictures::import(&mut d.world.pictures, &file) {
                                Ok(kind) => {
                                    d.world.custom_roads[idx].texture = kind;
                                    custom_changed = true;
                                }
                                Err(e) => app.error(format!("{e:#}")),
                            }
                        }
                    }
                }
                if browse_mat {
                    let mut dlg = rfd::FileDialog::new().add_filter("RVMAT", &["rvmat"]);
                    if root.is_dir() {
                        dlg = dlg.set_directory(&root);
                    }
                    if let Some(file) = dlg.pick_file() {
                        let rel = file.strip_prefix(&root).unwrap_or(&file).to_string_lossy().replace('/', "\\");
                        if let Some(d) = &mut app.doc {
                            d.world.custom_roads[idx].material = rel;
                            custom_changed = true;
                        }
                    }
                }
            });
            ui.add_space(4.0);
        }

        // Classic road 3D parts (for Classic roads and TV4P).
        for (category, name) in [(3u32, "Straight parts"), (4, "Curves"), (6, "Road ends")] {
            let frame = egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.strong(t(name));
                    if ui.small_button(format!("+ {}", t("Add selected model"))).clicked() {
                        add = Some(category);
                    }
                });
                for c in app.road_catalog.iter().filter(|c| c.family == family && c.category == category) {
                    ui.horizontal(|ui| {
                        if ui.small_button("✖").clicked() {
                            remove = Some(c.path.clone());
                        }
                        ui.label(c.path.rsplit(['\\', '/']).next().unwrap_or(&c.path));
                    });
                }
            }).response;
            crate::theme::drop_zone(&frame, crate::theme::dragging_models(&frame.ctx));
            for p in crate::theme::dropped_models(&frame) {
                dropped = Some((category, (*p).clone()));
            }
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        let base = app.doc.as_ref().and_then(|d| d.world.road_project.clone());
        ui.add_enabled_ui(base.is_some(), |ui| {
            if ui.button(t("Save to TV4P...")).clicked() {
                if let Some(b) = base.clone() {
                    save_catalog(app, b);
                }
            }
            if ui.button(t("Reload from TV4P")).clicked() {
                if let Some(b) = base {
                    app.load_road_types(b);
                }
            }
        });
    });
    if custom_changed {
        if let Some(d) = &mut app.doc {
            d.history.revision += 1;
        }
        app.sync_road_families();
    }
    if let (Some(c), Some(m)) = (add, app.place.model.clone()) {
        dropped = Some((c, m));
    }
    if let Some(path) = remove {
        let file = path.rsplit(['\\', '/']).next().unwrap_or(&path).to_ascii_lowercase();
        if let Some(d) = &mut app.doc {
            d.world.road_added.retain(|a| a.path != path);
            d.world.road_removed.insert(file);
            d.history.revision += 1;
            let (removed, added) = (d.world.road_removed.clone(), d.world.road_added.clone());
            let mut catalog = (*app.road_catalog).clone();
            gen::apply_catalog_edits(&mut catalog, &removed, &added, &dayz_road_tool::drive::roads_folder());
            app.road_catalog = Arc::new(catalog);
        }
        app.sync_road_families();
    }
    if let Some((category, path)) = dropped {
        let full = dayz_road_tool::drive::work_drive().join(&path).to_string_lossy().to_string();
        let file = path.rsplit('\\').next().unwrap_or(&path).to_ascii_lowercase();
        if let Some(d) = &mut app.doc {
            d.world.road_removed.remove(&file);
            d.world.road_added.push(dz_core::world::RoadPart { family, category, path: full });
            d.history.revision += 1;
            let (removed, added) = (d.world.road_removed.clone(), d.world.road_added.clone());
            let mut catalog = (*app.road_catalog).clone();
            gen::apply_catalog_edits(&mut catalog, &removed, &added, &dayz_road_tool::drive::roads_folder());
            app.road_catalog = Arc::new(catalog);
        }
        app.sync_road_families();
    }
}

fn road_catalog_decals_tab(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui) {
    let root = app.settings.tools.work_drive.clone();
    if app.doc.is_none() {
        ui.weak(t("Open a project to manage custom road decals."));
        return;
    }
    let picked_model = app.browser.selected.iter().find_map(|p| match p {
        crate::asset_browser::Pick::Model(m) => Some(m.clone()),
        _ => None,
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("+ {}", t("Import picture..."))).clicked() {
            if let Some(file) = rfd::FileDialog::new().add_filter(t("Pictures"), &dz_core::pictures::EXTENSIONS).pick_file() {
                if let Some(d) = &mut app.doc {
                    match dz_core::pictures::import(&mut d.world.pictures, &file) {
                        Ok(source) => {
                            let (w, h) = dz_core::pictures::name_in(&source).and_then(|n| dz_core::pictures::decode(n, d.world.pictures.get(n)?)).map_or((1, 1), |i| i.dimensions());
                            let name = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| dz_core::pictures::shown_name(&source));
                            let before = d.world.road_net.clone();
                            d.world.road_net.custom_markings.push(dz_core::road_net::CustomMarking {
                                name,
                                source,
                                width: 2.0,
                                length: ((2.0 * h as f32 / w.max(1) as f32) * 10.0).round() / 10.0,
                            });
                            d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
                        }
                        Err(e) => app.error(format!("{e:#}")),
                    }
                }
            }
        }
        if ui.button(format!("+ {}", t("From work drive file..."))).on_hover_text(t("Pick an existing .p3d decal or .paa/.tga/.png texture from the work drive.")).clicked() {
            let mut dlg = rfd::FileDialog::new().add_filter(t("Decals and textures"), &["p3d", "paa", "png", "tga", "jpg", "jpeg", "bmp"]);
            if root.is_dir() {
                let decals_dir = root.join("dz\\structures\\roads\\decals");
                dlg = dlg.set_directory(if decals_dir.is_dir() { decals_dir } else { root.clone() });
            }
            if let Some(file) = dlg.pick_file() {
                if let Some(dec) = dz_core::road_net::marks::decal_from_file(&root, &file) {
                    if let Some(d) = &mut app.doc {
                        let before = d.world.road_net.clone();
                        d.world.road_net.custom_markings.push(dz_core::road_net::CustomMarking {
                            name: dec.name,
                            source: dec.texture,
                            width: dec.width,
                            length: dec.length,
                        });
                        d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
                    }
                } else {
                    app.warn(t("Could not read a texture from that file"));
                }
            }
        }
        if ui.add_enabled(picked_model.is_some(), egui::Button::new(format!("+ {}", t("Add selected model")))).clicked() {
            if let Some(m) = picked_model {
                let file = root.join(m.trim_start_matches(['\\', '/']));
                if let Some(dec) = dz_core::road_net::marks::decal_from_file(&root, &file) {
                    if let Some(d) = &mut app.doc {
                        let before = d.world.road_net.clone();
                        d.world.road_net.custom_markings.push(dz_core::road_net::CustomMarking {
                            name: dec.name,
                            source: dec.texture,
                            width: dec.width,
                            length: dec.length,
                        });
                        d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
                    }
                } else {
                    app.warn(t("Could not read a texture from that file"));
                }
            }
        }
    });
    ui.add_space(4.0);

    let pictures = app.doc.as_ref().map(|d| d.world.pictures.clone()).unwrap_or_default();
    let mut remove = None;
    let mut edited = false;
    egui::ScrollArea::vertical().id_salt("cat_decals_scroll").max_height(430.0).show(ui, |ui| {
        ui.strong(t("Custom decals in this project"));
        let count = app.doc.as_ref().map_or(0, |d| d.world.road_net.custom_markings.len());
        if count == 0 {
            ui.weak(t("None yet. Import a picture, pick a work drive file, or add a game decal below."));
        }
        let sources: Vec<String> = app.doc.as_ref().map(|d| d.world.road_net.custom_markings.iter().map(|m| m.source.clone()).collect()).unwrap_or_default();
        let thumbs: Vec<Option<egui::TextureId>> = sources.iter().map(|s| crate::road_net_ui::thumb_for(&mut app.net, ctx, &root, &pictures, s)).collect();
        if let Some(d) = &mut app.doc {
            for (k, m) in d.world.road_net.custom_markings.iter_mut().enumerate() {
                let before = m.clone();
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(tid) = thumbs.get(k).copied().flatten() {
                            ui.image((tid, egui::vec2(44.0, 44.0)));
                        }
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(180.0));
                                ui.label(t("W"));
                                ui.add(egui::DragValue::new(&mut m.width).range(0.0..=40.0).speed(0.1).suffix(" m"));
                                ui.label(t("L"));
                                ui.add(egui::DragValue::new(&mut m.length).range(0.1..=200.0).speed(0.1).suffix(" m"));
                                if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() {
                                    remove = Some(k);
                                }
                            });
                            ui.weak(dz_core::pictures::shown_name(&m.source));
                        });
                    });
                });
                if *m != before {
                    edited = true;
                }
            }
        }
        if let Some(k) = remove {
            if let Some(d) = &mut app.doc {
                let before = d.world.road_net.clone();
                d.world.road_net.custom_markings.remove(k);
                d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
            }
        } else if edited {
            if let Some(d) = &mut app.doc {
                d.history.revision += 1;
            }
        }

        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(t("Game road decals (P:)"));
            ui.add(egui::TextEdit::singleline(&mut app.net.catalog_decal_filter).hint_text(t("Search")).desired_width(180.0));
        });
        let filter = app.net.catalog_decal_filter.to_ascii_lowercase();
        let game_decals = crate::road_net_ui::ensure_game_decals(&mut app.net, &root).to_vec();
        let mut add_game: Option<dz_core::road_net::marks::GameDecal> = None;
        for dec in &game_decals {
            if !filter.is_empty() && !dec.name.to_ascii_lowercase().contains(&filter) && !dec.texture.to_ascii_lowercase().contains(&filter) {
                continue;
            }
            let tid = crate::road_net_ui::thumb_for(&mut app.net, ctx, &root, &pictures, &dec.texture);
            ui.horizontal(|ui| {
                if let Some(tid) = tid {
                    let r = ui.image((tid, egui::vec2(34.0, 34.0)));
                    r.on_hover_ui_at_pointer(|ui| {
                        ui.image((tid, egui::vec2(160.0, 160.0)));
                        ui.label(&dec.name);
                    });
                }
                ui.vertical(|ui| {
                    ui.label(&dec.name);
                    ui.add(egui::Label::new(egui::RichText::new(format!("{:.1} × {:.1} m · {}", dec.width, dec.length, dec.texture)).small().color(crate::theme::pal().text_dim)).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(format!("+ {}", t("Add"))).clicked() {
                        add_game = Some(dec.clone());
                    }
                });
            });
        }
        if let Some(dec) = add_game {
            if let Some(d) = &mut app.doc {
                let before = d.world.road_net.clone();
                d.world.road_net.custom_markings.push(dz_core::road_net::CustomMarking {
                    name: dec.name,
                    source: dec.texture,
                    width: dec.width,
                    length: dec.length,
                });
                d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
            }
        }
    });
}

fn road_catalog_entry_lines_tab(app: &mut App, ctx: &egui::Context, ui: &mut egui::Ui) {
    let root = app.settings.tools.work_drive.clone();
    if app.doc.is_none() {
        ui.weak(t("Open a project to manage custom junction lines."));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("+ {}", t("Import picture..."))).clicked() {
            if let Some(file) = rfd::FileDialog::new().add_filter(t("Pictures"), &dz_core::pictures::EXTENSIONS).pick_file() {
                if let Some(d) = &mut app.doc {
                    match dz_core::pictures::import(&mut d.world.pictures, &file) {
                        Ok(source) => {
                            let name = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| dz_core::pictures::shown_name(&source));
                            let id = format!("line_{:08x}", dz_core::library::new_id() as u32);
                            let before = d.world.road_net.clone();
                            d.world.road_net.custom_entry_lines.push(dz_core::road_net::CustomEntryLine {
                                id,
                                name,
                                source,
                                thick: 0.5,
                                tile: true,
                            });
                            d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
                        }
                        Err(e) => app.error(format!("{e:#}")),
                    }
                }
            }
        }
        if ui.button(format!("+ {}", t("From work drive file..."))).on_hover_text(t("Pick an existing .p3d decal or .paa/.tga/.png texture from the work drive.")).clicked() {
            let mut dlg = rfd::FileDialog::new().add_filter(t("Decals and textures"), &["paa", "png", "tga", "jpg", "jpeg", "bmp", "p3d"]);
            if root.is_dir() {
                let decals_dir = root.join("dz\\structures\\roads\\decals");
                dlg = dlg.set_directory(if decals_dir.is_dir() { decals_dir } else { root.clone() });
            }
            if let Some(file) = dlg.pick_file() {
                if let Some(dec) = dz_core::road_net::marks::decal_from_file(&root, &file) {
                    if let Some(d) = &mut app.doc {
                        let id = format!("line_{:08x}", dz_core::library::new_id() as u32);
                        let before = d.world.road_net.clone();
                        d.world.road_net.custom_entry_lines.push(dz_core::road_net::CustomEntryLine {
                            id,
                            name: dec.name,
                            source: dec.texture,
                            thick: 0.5,
                            tile: true,
                        });
                        d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
                    }
                } else {
                    app.warn(t("Could not read a texture from that file"));
                }
            }
        }
    });
    ui.weak(t("Custom lines appear in the junction entry line picker (when editing a junction node)."));
    ui.add_space(4.0);

    let pictures = app.doc.as_ref().map(|d| d.world.pictures.clone()).unwrap_or_default();
    let sources: Vec<String> = app.doc.as_ref().map(|d| d.world.road_net.custom_entry_lines.iter().map(|l| l.source.clone()).collect()).unwrap_or_default();
    let thumbs: Vec<Option<egui::TextureId>> = sources.iter().map(|s| crate::road_net_ui::thumb_for(&mut app.net, ctx, &root, &pictures, s)).collect();
    let mut remove = None;
    let mut edited = false;
    egui::ScrollArea::vertical().id_salt("cat_lines_scroll").max_height(400.0).show(ui, |ui| {
        if sources.is_empty() {
            ui.weak(t("No custom junction lines yet."));
        }
        if let Some(d) = &mut app.doc {
            for (k, l) in d.world.road_net.custom_entry_lines.iter_mut().enumerate() {
                let before = l.clone();
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(tid) = thumbs.get(k).copied().flatten() {
                            let r = ui.image((tid, egui::vec2(44.0, 44.0)));
                            r.on_hover_ui_at_pointer(|ui| {
                                ui.image((tid, egui::vec2(160.0, 160.0)));
                                ui.label(&l.name);
                            });
                        }
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(180.0));
                                ui.label(t("Thickness m"));
                                ui.add(egui::DragValue::new(&mut l.thick).range(0.1..=5.0).speed(0.05).suffix(" m"));
                                ui.checkbox(&mut l.tile, t("Tile along lane"));
                                if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() {
                                    remove = Some(k);
                                }
                            });
                            ui.weak(dz_core::pictures::shown_name(&l.source));
                        });
                    });
                });
                if *l != before {
                    edited = true;
                }
            }
        }
    });
    if let Some(k) = remove {
        if let Some(d) = &mut app.doc {
            let before = d.world.road_net.clone();
            let removed_id = d.world.road_net.custom_entry_lines.remove(k).id;
            for e in &mut d.world.road_net.edges {
                if e.custom_mark_a == removed_id {
                    e.custom_mark_a.clear();
                }
                if e.custom_mark_b == removed_id {
                    e.custom_mark_b.clear();
                }
            }
            d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
        }
    } else if edited {
        if let Some(d) = &mut app.doc {
            d.history.revision += 1;
        }
        app.net.invalidate_styles();
        app.net.force_rebuild = true;
    }
}

fn road_catalog_signs_tab(app: &mut App, ui: &mut egui::Ui) {
    let root = app.settings.tools.work_drive.clone();
    if app.doc.is_none() {
        ui.weak(t("Open a project to manage custom road signs."));
        return;
    }
    let picked_model = app.browser.selected.iter().find_map(|p| match p {
        crate::asset_browser::Pick::Model(m) => Some(m.clone()),
        _ => None,
    });
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("+ {}", t("From work drive file..."))).on_hover_text(t("Pick any .p3d sign model from the work drive and add it to the list.")).clicked() {
            let mut dlg = rfd::FileDialog::new().add_filter("P3D", &["p3d"]);
            if root.is_dir() {
                let signs_dir = root.join("dz\\structures\\signs\\traffic");
                dlg = dlg.set_directory(if signs_dir.is_dir() { signs_dir } else { root.clone() });
            }
            if let Some(file) = dlg.pick_file() {
                if let Some(s) = dz_core::road_net::signs::sign_from_file(&root, &file) {
                    if let Some(d) = &mut app.doc {
                        let before = d.world.road_net.clone();
                        if !d.world.road_net.custom_signs.iter().any(|x| x.model.eq_ignore_ascii_case(&s.model)) {
                            d.world.road_net.custom_signs.push(dz_core::road_net::CustomSign { name: s.name, model: s.model });
                            d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
                        }
                    }
                }
            }
        }
        if ui.add_enabled(picked_model.is_some(), egui::Button::new(format!("+ {}", t("Add selected model")))).clicked() {
            if let Some(m) = picked_model {
                let norm = ObjectStore::normalize_path(&m);
                let stem = norm.rsplit(['\\', '/']).next().unwrap_or(&norm).trim_end_matches(".p3d").to_string();
                if let Some(d) = &mut app.doc {
                    let before = d.world.road_net.clone();
                    if !d.world.road_net.custom_signs.iter().any(|x| x.model.eq_ignore_ascii_case(&norm)) {
                        d.world.road_net.custom_signs.push(dz_core::road_net::CustomSign { name: stem, model: norm });
                        d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
                    }
                }
            }
        }
    });
    ui.add_space(4.0);

    let thumbs = app.thumbs.handle();
    let mut remove = None;
    let mut edited = false;
    egui::ScrollArea::vertical().id_salt("cat_signs_scroll").max_height(430.0).show(ui, |ui| {
        ui.strong(t("Custom signs in this project"));
        let count = app.doc.as_ref().map_or(0, |d| d.world.road_net.custom_signs.len());
        if count == 0 {
            ui.weak(t("None yet. Pick a .p3d model from the work drive, add the selected model, or pick from the game signs below."));
        }
        if let Some(d) = &mut app.doc {
            for (k, s) in d.world.road_net.custom_signs.iter_mut().enumerate() {
                let before = s.clone();
                let norm = ObjectStore::normalize_path(&s.model);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(tid) = thumbs.get(&norm) {
                            let r = ui.image((tid, egui::vec2(44.0, 44.0)));
                            r.on_hover_ui_at_pointer(|ui| {
                                ui.image((tid, egui::vec2(160.0, 160.0)));
                                ui.label(&s.name);
                            });
                        }
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(220.0));
                                if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() {
                                    remove = Some(k);
                                }
                            });
                            ui.add(egui::Label::new(egui::RichText::new(&s.model).small().color(crate::theme::pal().text_dim)).truncate());
                        });
                    });
                });
                if *s != before {
                    edited = true;
                }
            }
        }
        if let Some(k) = remove {
            if let Some(d) = &mut app.doc {
                let before = d.world.road_net.clone();
                d.world.road_net.custom_signs.remove(k);
                d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
            }
        } else if edited {
            if let Some(d) = &mut app.doc {
                d.history.revision += 1;
            }
        }

        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(t("Game traffic signs (P:)"));
            ui.add(egui::TextEdit::singleline(&mut app.net.catalog_sign_filter).hint_text(t("Search")).desired_width(180.0));
        });
        let filter = app.net.catalog_sign_filter.to_ascii_lowercase();
        let game_signs = crate::road_net_ui::ensure_game_signs(&mut app.net, &root).to_vec();
        let mut add_game: Option<dz_core::road_net::signs::GameSign> = None;
        for sign in &game_signs {
            if !filter.is_empty() && !sign.name.to_ascii_lowercase().contains(&filter) && !sign.model.to_ascii_lowercase().contains(&filter) {
                continue;
            }
            let norm = ObjectStore::normalize_path(&sign.model);
            ui.horizontal(|ui| {
                if let Some(tid) = thumbs.get(&norm) {
                    let r = ui.image((tid, egui::vec2(34.0, 34.0)));
                    r.on_hover_ui_at_pointer(|ui| {
                        ui.image((tid, egui::vec2(160.0, 160.0)));
                        ui.label(&sign.name);
                    });
                }
                ui.vertical(|ui| {
                    ui.label(&sign.name);
                    ui.add(egui::Label::new(egui::RichText::new(&sign.model).small().color(crate::theme::pal().text_dim)).truncate());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(format!("+ {}", t("Add"))).clicked() {
                        add_game = Some(sign.clone());
                    }
                });
            });
        }
        if let Some(sign) = add_game {
            if let Some(d) = &mut app.doc {
                if !d.world.road_net.custom_signs.iter().any(|x| x.model.eq_ignore_ascii_case(&sign.model)) {
                    let before = d.world.road_net.clone();
                    d.world.road_net.custom_signs.push(dz_core::road_net::CustomSign { name: sign.name, model: sign.model });
                    d.history.push(t("Road catalog"), dz_core::edit::Change::RoadNet(before));
                }
            }
        }
    });
}

fn save_catalog(app: &mut App, base: PathBuf) {
    use dayz_road_tool::tv4p::{write_definitions, DefinitionEdit};
    let Some(out) = rfd::FileDialog::new().add_filter("Terrain Builder", &["tv4p"]).set_file_name(base.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).save_file() else { return };
    let mut edits: Vec<DefinitionEdit> = Vec::new();
    for c in app.road_catalog.iter().filter(|c| c.road_type_index != u32::MAX) {
        match edits.iter_mut().find(|e| e.road_type_index == c.road_type_index && e.category == c.category) {
            Some(e) => e.paths.push(c.path.clone()),
            None => edits.push(DefinitionEdit { road_type_index: c.road_type_index, category: c.category, paths: vec![c.path.clone()] }),
        }
    }
    let same = dayz_road_tool::tv4p::same_path(&base, &out);
    let target = if same { out.with_extension("tv4p.new") } else { out.clone() };
    let result = write_definitions(&base, &target, &edits).and_then(|_| {
        if same {
            std::fs::copy(&out, out.with_extension("tv4p.bak"))?;
            std::fs::rename(&target, &out)?;
        }
        Ok(())
    });
    match result {
        Ok(()) => app.info(t("Road types saved")),
        Err(e) => app.error(format!("{e:#}")),
    }
}

/// Outlines of the hollows a selected Lakes generator will fill, computed off the render thread.
#[derive(Default)]
pub struct LakesPreview {
    /// Generator id the current `lakes` and `key` belong to (`0` = none).
    pub for_id: u64,
    key: u64,
    changed: Option<std::time::Instant>,
    waiting: Option<(std::sync::mpsc::Receiver<Vec<dz_core::lakes::Lake>>, dz_core::Job)>,
    pub lakes: Vec<dz_core::lakes::Lake>,
    pub ready: bool,
}

impl LakesPreview {
    fn clear(&mut self) {
        if let Some((_, job)) = self.waiting.take() {
            job.cancel();
        }
        self.for_id = 0;
        self.key = 0;
        self.changed = None;
        self.lakes.clear();
        self.ready = false;
    }

    pub fn busy(&self) -> bool {
        self.waiting.is_some()
    }
}

fn quick_height_hash(data: &[f32]) -> u64 {
    let step = (data.len() / 4096).max(1);
    data.iter().step_by(step).fold(data.len() as u64, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Keeps [`App::lakes_preview`] up to date when a Lakes generator is selected.
pub fn keep_lakes_preview(app: &mut App) {
    if let Some((rx, _)) = &app.lakes_preview.waiting {
        match rx.try_recv() {
            Ok(lakes) => {
                app.lakes_preview.lakes = lakes;
                app.lakes_preview.waiting = None;
                app.lakes_preview.ready = true;
                app.ctx.request_repaint();
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                app.lakes_preview.waiting = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                app.ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
        }
    }
    let Some(doc) = &app.doc else {
        app.lakes_preview.clear();
        return;
    };
    let Some(id) = app.selected_generator else {
        if app.lakes_preview.for_id != 0 {
            app.lakes_preview.clear();
        }
        return;
    };
    let world = &doc.world;
    let Some(inst) = world.generators.iter().find(|g| g.id == id) else {
        app.lakes_preview.clear();
        return;
    };
    let GeneratorKind::Lakes(g) = &inst.kind else {
        if app.lakes_preview.for_id != 0 {
            app.lakes_preview.clear();
        }
        return;
    };
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut hasher);
    if let Ok(s) = serde_json::to_string(g) { s.hash(&mut hasher); }
    let polygons = inst.target.shapes(world, ShapeKind::Polygon);
    polygons.len().hash(&mut hasher);
    for p in &polygons {
        p.points.len().hash(&mut hasher);
        for q in &p.points { q[0].to_bits().hash(&mut hasher); q[1].to_bits().hash(&mut hasher); }
    }
    world.meta.sea_level.to_bits().hash(&mut hasher);
    world.routes.len().hash(&mut hasher);
    quick_height_hash(&world.base.data).hash(&mut hasher);
    let key = hasher.finish();

    if app.lakes_preview.for_id != id || app.lakes_preview.key != key {
        if let Some((_, old)) = app.lakes_preview.waiting.take() {
            old.cancel();
        }
        app.lakes_preview.for_id = id;
        app.lakes_preview.key = key;
        app.lakes_preview.ready = false;
        app.lakes_preview.changed = Some(std::time::Instant::now());
    }
    let Some(since) = app.lakes_preview.changed else { return };
    if since.elapsed() < std::time::Duration::from_millis(120) {
        app.ctx.request_repaint_after(std::time::Duration::from_millis(60));
        return;
    }
    app.lakes_preview.changed = None;
    let g = g.clone();
    let sea = world.meta.sea_level;
    let (area, _) = area_bounds(&polygons, world.meta.size_m());
    let roads: Vec<Vec<[f32; 2]>> = world.road_lines().into_iter().map(|r| r.line).collect();
    let base = if world.base.cols.max(world.base.rows) > 512 {
        dz_core::analysis::downsample(&world.base, 512)
    } else {
        world.base.clone()
    };
    let job = dz_core::Job::default();
    let job_thread = job.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let inside = |x: f32, z: f32| area.as_ref().is_none_or(|a| a.contains(x, z));
        let found = dz_core::lakes::find(&base, sea, &g, &inside, &roads, &job_thread);
        if !job_thread.cancelled() {
            let _ = tx.send(found);
        }
    });
    app.lakes_preview.waiting = Some((rx, job));
    app.ctx.request_repaint_after(std::time::Duration::from_millis(80));
}

/// Files dropped on the window from outside.
pub fn handle_file_drop(app: &mut App, ctx: &egui::Context) {
    let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
    let mut shapes = Vec::new();
    let mut kits = Vec::new();
    let mut dayz = Vec::new();
    for p in files {
        let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "shp" | "tv4s" if app.doc.is_some() => shapes.push(p),
            "dze" if app.doc.is_some() => dayz.push(p),
            // Only JSON files with objects of DayZ Editor or the Object Spawner.
            "json" if app.doc.is_some() && std::fs::read(&p).is_ok_and(|b| dz_core::dayz_editor::is_object_file(&b)) => dayz.push(p),
            // A server mission folder: the objects it places.
            _ if p.is_dir() && app.doc.is_some() && !dz_core::project::is_project(&p) && dz_core::dayz_editor::MissionObjects::in_folder(&p) => app.import_mission_objects(p),
            e if e == dz_core::road_net::kit::EXTENSION => kits.push(p),
            "tv4p" => app.scan_for_import(p),
            "wrp" => app.import_wrp_file(p),
            "dzwe" => app.open_project(dz_core::project::project_dir_of(&p)),
            _ if p.is_dir() => {
                if dz_core::project::is_project(&p) { app.open_project(p); } else { app.scan_for_import(p); }
            }
            _ => {}
        }
    }
    if !shapes.is_empty() { app.load_shape_files(shapes); }
    if !kits.is_empty() { crate::kits_ui::import_files(app, &kits); }
    if !dayz.is_empty() { app.import_dayz_files(dayz); }
}
