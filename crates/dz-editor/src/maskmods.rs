//! Mask modifiers in the editor: the surface stamped under objects, the ground of forests and
//! the result of surface painting, each a layer that can be hidden or deleted.
use crate::app::{App, Finish};
use crate::i18n::{t, tf};
use crate::theme::{row, section};
use dz_core::edit::Change;
use dz_core::maskmod::{MaskKind, Stamp, StampSettings, StampShape, Tile};
use dz_core::terrain::Rect;
use eframe::egui;
use std::collections::{BTreeSet, HashMap};

/// Settings of the tool that stamps a surface under objects.
#[derive(Clone)]
pub struct MaskTool {
    /// Index of the surface layer to stamp.
    pub surface: usize,
    pub stamp: StampSettings,
    pub selection_only: bool,
    pub plants: bool,
    pub buildings: bool,
    /// Road parts, whose whole footprint takes the surface.
    pub roads: bool,
    /// Fill the footprint of buildings instead of stamping a patch under them.
    pub footprint: bool,
    /// Models with a surface assigned in the asset browser get that one.
    pub own_surfaces: bool,
    /// With the outline of the model: only its parts above the ground count, as each object
    /// stands, so a rock sunk half into the ground leaves the outline of what shows of it.
    pub above_ground: bool,
}
impl Default for MaskTool {
    fn default() -> Self {
        Self { surface: 0, stamp: StampSettings::default(), selection_only: true, plants: true, buildings: false, roads: false, footprint: true, own_surfaces: true, above_ground: true }
    }
}

/// The tool as the Details have it, for whatever is selected.
pub struct SelectionMask {
    pub tool: MaskTool,
    /// The objects last painted under and the modifier made: painting under the same ones again
    /// replaces it, as when the surface or the size was changed.
    pub last: Option<(BTreeSet<u32>, u32)>,
}
impl Default for SelectionMask {
    fn default() -> Self {
        // Every kind of object counts: the selection says which are meant.
        Self { tool: MaskTool { surface: usize::MAX, roads: true, buildings: true, ..Default::default() }, last: None }
    }
}

impl App {
    /// Shows a part of the mask the modifiers changed.
    pub fn mask_recomposed(&mut self, r: Rect) {
        let Some(doc) = &mut self.doc else { return };
        doc.dirty.mask = true;
        self.upload_mask(Some(r));
    }
}

/// Gives a generator's mask modifier, or a new one, these tiles. One undo step.
pub fn store(app: &mut App, generator: Option<u64>, kind: MaskKind, name: String, tiles: HashMap<dz_core::maskmod::Key, Tile>) -> Option<u32> {
    let known = app.doc.as_ref().and_then(|d| generator.and_then(|g| d.world.generators.iter().find(|x| x.id == g)).and_then(|g| g.mask_modifier));
    store_in(app, known, generator, kind, name, tiles)
}

/// Like [`store`], reusing `keep_tile_limit` already computed on a background thread when
/// `prechecked` is `Some(dropped)` (caller verified the mask did not change meanwhile).
pub fn store_checked(
    app: &mut App,
    generator: Option<u64>,
    kind: MaskKind,
    name: String,
    tiles: HashMap<dz_core::maskmod::Key, Tile>,
    prechecked: Option<usize>,
) -> Option<u32> {
    let known = app.doc.as_ref().and_then(|d| generator.and_then(|g| d.world.generators.iter().find(|x| x.id == g)).and_then(|g| g.mask_modifier));
    store_in_inner(app, known, generator, kind, name, tiles, prechecked, true).map(|(id, _)| id)
}

/// Like [`store_checked`], deferring the GPU upload and returning the touched mask rect so a
/// batch caller can union all rects and upload once.
pub fn store_checked_deferred(
    app: &mut App,
    generator: Option<u64>,
    kind: MaskKind,
    name: String,
    tiles: HashMap<dz_core::maskmod::Key, Tile>,
    prechecked: Option<usize>,
) -> Option<(u32, Option<Rect>)> {
    let known = app.doc.as_ref().and_then(|d| generator.and_then(|g| d.world.generators.iter().find(|x| x.id == g)).and_then(|g| g.mask_modifier));
    store_in_inner(app, known, generator, kind, name, tiles, prechecked, false)
}

/// Like [`store`], into the modifier `known` when it is still there (a new one otherwise).
pub fn store_in(app: &mut App, known: Option<u32>, generator: Option<u64>, kind: MaskKind, name: String, tiles: HashMap<dz_core::maskmod::Key, Tile>) -> Option<u32> {
    store_in_inner(app, known, generator, kind, name, tiles, None, true).map(|(id, _)| id)
}

fn store_in_inner(app: &mut App, known: Option<u32>, generator: Option<u64>, kind: MaskKind, name: String, mut tiles: HashMap<dz_core::maskmod::Key, Tile>, prechecked: Option<usize>, upload: bool) -> Option<(u32, Option<Rect>)> {
    app.ensure_mod_layers();
    // The surfaces of a map of the game stay as the game has them.
    if app.ground_locked() { return None; }
    let d = app.doc.as_mut()?;
    let before = d.world.mask_mods.modifiers.clone();
    let known = known.filter(|m| d.world.mask_mods.position(*m).is_some());
    let id = known.unwrap_or_else(|| d.world.mask_mods.add(kind, name.clone()));
    if let Some(at) = d.world.mask_mods.position(id) {
        d.world.mask_mods.modifiers[at].name = name.clone();
    }
    // The texture tiles keep the number of surfaces the project allows, counted without what
    // this modifier held before.
    let cleared = d.world.mask_replace_tiles(id, HashMap::new());
    let dropped = match prechecked {
        Some(n) => n,
        None => dz_core::maskmod::keep_tile_limit(&d.world, &mut tiles),
    };
    let limit = d.world.meta.max_tile_surfaces;
    if tiles.is_empty() && known.is_none() {
        // Nothing of a new modifier is left, so there is none.
        d.world.mask_mods.modifiers.retain(|m| m.id != id);
        if dropped > 0 {
            app.warn(tf("{0} pixels were left as they were, as their texture tiles already hold {1} surfaces", &[&dropped.to_string(), &limit.to_string()]));
        }
        return None;
    }
    let touched = d.world.mask_replace_tiles(id, tiles);
    let touched = match (cleared, touched) {
        (Some(a), Some(b)) => Some(a.union(b)),
        (a, b) => a.or(b),
    };
    if let Some(g) = generator.and_then(|g| d.world.generators.iter_mut().find(|x| x.id == g)) {
        g.mask_modifier = Some(id);
    }
    d.history.push(name, Change::MaskMods(before));
    if upload {
        if let Some(r) = touched {
            app.mask_recomposed(r);
        }
    }
    if dropped > 0 {
        app.warn(tf("{0} pixels were left as they were, as their texture tiles already hold {1} surfaces", &[&dropped.to_string(), &limit.to_string()]));
    }
    Some((id, touched))
}

/// Takes the surface a generator painted along when what it made is moved. Gives the change for
/// the history.
pub fn follow(app: &mut App, id: u32, m: &dz_core::world::Motion) -> Option<Change> {
    app.ensure_mod_layers();
    if app.ground_locked() { return None; }
    let d = app.doc.as_mut()?;
    let mut tiles = d.world.mask_moved_tiles(id, m)?;
    let before = d.world.mask_mods.modifiers.clone();
    let cleared = d.world.mask_replace_tiles(id, HashMap::new());
    dz_core::maskmod::keep_tile_limit(&d.world, &mut tiles);
    let touched = d.world.mask_replace_tiles(id, tiles);
    for r in cleared.into_iter().chain(touched) { app.mask_recomposed(r); }
    Some(Change::MaskMods(before))
}

/// Takes a generator's mask modifier away with it.
pub fn remove(app: &mut App, id: u32, label: &str) {
    app.ensure_mod_layers();
    let Some(d) = app.doc.as_mut() else { return };
    if d.world.mask_mods.position(id).is_none() {
        return;
    }
    let before = d.world.mask_mods.modifiers.clone();
    let touched = d.world.mask_remove(id);
    d.history.push(label, Change::MaskMods(before));
    if let Some(r) = touched {
        app.mask_recomposed(r);
    }
}

/// Stamps the chosen surface under the selected objects, or under all of them.
pub fn stamp_under_objects(app: &mut App) {
    let tool = app.mask_tool.clone();
    stamp_with(app, tool, None);
}

/// Stamps the surface chosen in the Details under the selected objects: that surface under all
/// of them, or with none chosen the one assigned to each model.
pub fn stamp_under_selection(app: &mut App) {
    if app.selection.is_empty() { return; }
    let mut tool = app.mask_details.tool.clone();
    let layers = app.doc.as_ref().map_or(0, |d| d.world.layers.len());
    tool.own_surfaces = tool.surface >= layers;
    let picked: BTreeSet<u32> = app.selection.iter().copied().collect();
    stamp_with(app, tool, Some(picked));
}

/// `picked`: the objects chosen in the Details, whose modifier is replaced when they were the
/// last ones painted under.
fn stamp_with(app: &mut App, tool: MaskTool, picked: Option<BTreeSet<u32>>) {
    let Some(d) = &app.doc else { return };
    let w = &d.world;
    let fallback = (tool.surface < w.layers.len()).then_some(tool.surface as u8);
    // With surfaces of their own, trees of a forest have their forest floor at least.
    if fallback.is_none() && !(tool.own_surfaces && (tool.plants || !app.library.model_surfaces.is_empty())) {
        app.warn(t("Choose a surface first"));
        return;
    }
    let library = &app.library;
    let index = |name: &str| w.layer_index(name).map(|i| i as u8);
    let selected = tool.selection_only && !app.selection.is_empty();
    let geometry = tool.stamp.shape == StampShape::Geometry;
    // The stamps, with the model, whether it is a plant, and the object.
    let mut stamps: Vec<(Stamp, String, bool, dz_core::objects::Obj)> = Vec::new();
    let mut add = |o: &dz_core::objects::Obj| {
        let path = w.objects.model_path(o);
        if !w.object_visible(o) || crate::models::is_water_model(path) || crate::models::is_decal_model(path, &app.db.get(path)) {
            return;
        }
        let road = path.to_ascii_lowercase().contains("\\roads\\parts\\");
        let plant = !road && crate::viewport::is_plant(path);
        if (road && !tool.roads) || (plant && !tool.plants) || (!road && !plant && !tool.buildings) {
            return;
        }
        let own = if tool.own_surfaces {
            library.surface_of(path).and_then(index).or_else(|| if plant { dz_core::plant_ground::floor_layer(&w.layers, path).map(|i| i as u8) } else { None })
        } else {
            None
        };
        let Some(surface) = own.or(fallback) else { return };
        // A road part takes the surface over all of it, as a building with its footprint filled.
        let footprint = (!plant && (tool.footprint || road) && !geometry).then(|| app.db.get(path)).filter(|i| i.known).map(|i| {
            let (hx, hz) = i.footprint();
            [hx * o.scale, hz * o.scale, o.yaw]
        });
        stamps.push((Stamp { x: o.x, z: o.z, surface, scale: o.scale, footprint, geometry: None, area: None }, path.to_string(), plant, *o));
    };
    if selected {
        for id in &app.selection {
            if let Some(o) = w.objects.get(*id) {
                add(o);
            }
        }
    } else {
        for (_, o) in w.objects.iter() {
            add(o);
        }
    }
    // Generated roads are no objects: the ground they pave is filled, triangle by triangle.
    let paved: Vec<Stamp> = match fallback.filter(|_| tool.roads && !selected) {
        Some(surface) => app.net.ground.iter().map(|a| Stamp { x: a[0][0], z: a[0][1], surface, scale: 1.0, footprint: None, geometry: None, area: Some(*a) }).collect(),
        None => Vec::new(),
    };
    if stamps.is_empty() && paved.is_empty() {
        app.warn(t(if picked.is_some() && fallback.is_none() { "Choose a surface first" } else { "No objects to paint under" }));
        return;
    }
    let (settings, width, height, size) = (tool.stamp, w.mask.width, w.mask.height, w.meta.size_m());
    let n = w.mask_mods.modifiers.iter().filter(|m| m.kind == MaskKind::UnderObjects).count() + 1;
    let earlier = picked.as_ref().and_then(|p| app.mask_details.last.as_ref().filter(|(ids, _)| ids == p)).and_then(|(_, id)| w.mask_mods.modifiers.iter().find(|m| m.id == *id && m.enabled));
    let name = earlier.map_or_else(|| tf("Surface under objects {0}", &[&n.to_string()]), |m| m.name.clone());
    let known = earlier.map(|m| m.id);
    let count = stamps.len() + if paved.is_empty() { 0 } else { w.road_net.whole_roads().len() };
    let finish = move |app: &mut App, tiles| {
        if let Some(id) = store_in(app, known, None, MaskKind::UnderObjects, name, tiles) {
            if let Some(p) = picked { app.mask_details.last = Some((p, id)); }
            app.info(tf("Painted the surface under {0} objects", &[&count.to_string()]));
        }
    };
    if !geometry {
        let list: Vec<Stamp> = paved.into_iter().chain(stamps.into_iter().map(|s| s.0)).collect();
        let tiles = dz_core::maskmod::stamp_tiles(&list, &settings, width, height, size);
        finish(app, tiles);
        return;
    }
    // The outlines need the models, so they are read in the background.
    let db = app.db.clone();
    // The ground the objects stand on, and whether only what is above it counts.
    let heights = std::sync::Arc::new(w.height.clone());
    let above_ground = tool.above_ground;
    app.spawn(t("Painting under objects"), move |job| {
        job.stage("Reading the outlines of the models");
        // Room round an outline for the margin of the smallest object of the model.
        let mut margin: HashMap<String, f32> = HashMap::new();
        for (s, path, _, _) in &stamps {
            let m = margin.entry(path.clone()).or_insert(0.0);
            *m = m.max(settings.size_m / s.scale.max(0.05));
        }
        let mut outlines: HashMap<String, Option<std::sync::Arc<dz_core::satmod::Silhouette>>> = HashMap::new();
        let total = stamps.len().max(1);
        let mut list = paved;
        list.reserve(stamps.len());
        for (i, (mut s, path, plant, o)) in stamps.into_iter().enumerate() {
            if i % 64 == 0 {
                if job.cancelled() {
                    anyhow::bail!("Cancelled");
                }
                job.set_progress(i as f32 / total as f32);
            }
            // An object tilted or turned over, or one only above the ground counts for, gets an
            // outline of its own as it stands; one only turned about its upright shares its model's.
            let tilted = o.pitch.abs() > 0.5 || o.roll.abs() > 0.5;
            if above_ground || tilted {
                let placed = dz_core::satmod::Placed { object: &o, origin_y: dz_core::objects::ObjectStore::origin_y(&o, &heights), ground: above_ground.then_some(&*heights) };
                s.geometry = dz_core::satmod::silhouette_placed(&db, &path, plant, settings.size_m, &placed).map(|sil| (std::sync::Arc::new(sil), 0.0));
                s.scale = 1.0;
            } else {
                let outline = outlines.entry(path.clone()).or_insert_with(|| dz_core::satmod::silhouette(&db, &path, plant, margin[&path]).map(std::sync::Arc::new)).clone();
                s.geometry = outline.map(|sil| (sil, o.yaw));
            }
            list.push(s);
        }
        let tiles = dz_core::maskmod::stamp_tiles(&list, &settings, width, height, size);
        Ok(Box::new(move |app: &mut App| finish(app, tiles)) as Finish)
    });
}

/// The models of plants (in a `plants` folder): those of the work drive and those with a
/// surface of their own.
fn plant_models(app: &App) -> Vec<String> {
    let mut out: Vec<String> = app.assets.assets.iter().map(|a| a.path.clone()).chain(app.library.model_surfaces.keys().cloned())
        .filter(|m| m.to_ascii_lowercase().contains("\\plants") && dz_core::plant_ground::kind_floor(m).is_some()).collect();
    out.sort_by_key(|m| dz_core::library::model_key(m));
    out.dedup_by_key(|m| dz_core::library::model_key(m));
    out
}

/// The two forest floors of the open project for `style`: one under conifers, one under other plants.
fn kind_floors(app: &App, w: &dz_core::world::World, style: dz_core::plant_ground::PlantFloorStyle) -> dz_core::plant_ground::KindFloors {
    use rayon::prelude::*;
    let used = w.mask.data.par_chunks(1 << 16).map(|c| {
        let mut n = vec![0u64; 256];
        c.iter().for_each(|v| n[*v as usize] += 1);
        n
    }).reduce(|| vec![0u64; 256], |a, b| a.iter().zip(&b).map(|(x, y)| x + y).collect());
    let mut floors = dz_core::plant_ground::kind_floors_for_style(&w.layers, &used, w.meta.config.base.class(), style);
    floors.remap(&w.layers, &app.plant_floor_remaps);
    floors
}

/// Opens the style picker dialog before giving `models` (all plants with `None`) the forest
/// floor of their kind in the library of the asset browser.
pub fn plant_floors(app: &mut App, models: Option<Vec<String>>) {
    let Some(_d) = &app.doc else {
        app.warn(t("Open a project with surface layers to choose from them."));
        return;
    };
    app.plant_floor_models = models.unwrap_or_else(|| plant_models(app));
    app.plant_floor_remaps.clear();
    app.dialog = crate::app::Dialog::PlantFloorStyle;
}

/// Applies the chosen [`app.plant_floor_style`] to [`app.plant_floor_models`]. A floor the
/// project has no layer for is offered to add first.
pub fn apply_plant_floors_style(app: &mut App) {
    let Some(d) = &app.doc else { return };
    let floors = kind_floors(app, &d.world, app.plant_floor_style);
    let mut missing: Vec<dz_core::biomes::MissingSurface> = Vec::new();
    for m in &app.plant_floor_models {
        if let Some(Err(s)) = floors.of(m) {
            let ms = dz_core::biomes::MissingSurface::of(s);
            if !missing.iter().any(|x| x.material == ms.material) {
                missing.push(ms);
            }
        }
    }
    if !missing.is_empty() {
        let drive = &app.settings.tools.work_drive;
        let items = missing.into_iter().map(|m| {
            let exists = drive.join(&m.material).is_file();
            crate::app::BiomeLayerChoice { missing: m, add: exists, exists, replace: String::new() }
        }).collect();
        app.dialog = crate::app::Dialog::BiomeLayers(crate::app::BiomeLayersDialog { name: t("Forest floor by kind of plant"), target: crate::app::BiomeApplyTarget::PlantFloors, items });
        return;
    }
    plant_floors_go_on(app);
}

/// [`apply_plant_floors_style`] after the question about floors the project has no layer for.
pub fn plant_floors_go_on(app: &mut App) {
    let Some(d) = &app.doc else { return };
    let floors = kind_floors(app, &d.world, app.plant_floor_style);
    let replace = app.library.plant_floors_to_replace(&d.world.layers, &app.plant_floor_models, &floors);
    if replace == 0 {
        finish_plant_floors(app);
        return;
    }
    app.dialog = crate::app::Dialog::Confirm {
        text: tf("{0} of these plants have a surface of your own that is not the floor of their kind. Replace it?", &[&replace.to_string()]),
        action: finish_plant_floors,
    };
}

fn finish_plant_floors(app: &mut App) {
    let models = std::mem::take(&mut app.plant_floor_models);
    let Some(d) = &app.doc else { return };
    let floors = kind_floors(app, &d.world, app.plant_floor_style);
    app.plant_floor_remaps.clear();
    let done = app.library.assign_plant_floors(&d.world.layers, &models, &floors);
    app.lib_dirty = true;
    app.info(tf("{0} plants got the floor of their kind ({1} in place of your own)", &[&done.assigned.to_string(), &done.replaced.to_string()]));
    if !done.missing.is_empty() {
        app.warn(tf("No layer for the floor of some trees: {0}", &[&done.missing.join(", ")]));
    }
}

/// Stamps for the trees a forest generator placed, each on the surface
/// [`dz_core::library::ForestGround::layer_for`] gives its model.
pub fn forest_stamps(world: &dz_core::world::World, library: &dz_core::library::Library, models: &[String], objects: &[dz_core::objects::Obj], ground: &dz_core::library::ForestGround, species_layers: &HashMap<String, String>) -> Vec<Stamp> {
    let per_model: Vec<Option<u8>> = models.iter().map(|path| {
        let stem = path.rsplit(['\\', '/']).next().unwrap_or(path).trim_end_matches(".p3d");
        let species = species_layers.get(&forest_core::preset::ForestProject::layer_key(stem)).map(String::as_str);
        ground.layer_for(&world.layers, library, species, path).map(|i| i as u8)
    }).collect();
    objects.iter().filter_map(|o| Some(Stamp { x: o.x, z: o.z, surface: per_model.get(o.model as usize).copied().flatten()?, scale: o.scale, footprint: None, geometry: None, area: None })).collect()
}

/// The controls of the stamp settings, shared by the tool and the forest generator.
/// `geometry` offers the outline of the model as a shape.
pub fn stamp_ui(ui: &mut egui::Ui, s: &mut StampSettings, salt: &str, geometry: bool) {
    if !geometry && s.shape == StampShape::Geometry {
        s.shape = StampShape::Blob;
    }
    row(ui, &t("Patch shape"), |ui| {
        let w = ui.available_width();
        egui::ComboBox::from_id_salt(salt).width(w).selected_text(t(s.shape.name())).show_ui(ui, |ui| {
            for k in StampShape::ALL.into_iter().filter(|k| geometry || *k != StampShape::Geometry) {
                ui.selectable_value(&mut s.shape, k, t(k.name()));
            }
        });
    });
    if s.shape == StampShape::Geometry {
        crate::panels::about(ui, &t("The patch then follows the outline of each model seen from above, and its size is the margin round it."));
    }
    crate::theme::slider_field(ui, &t("Patch size"), crate::theme::ValueField::new(&mut s.size_m, 0.5..=30.0).logarithmic(true).suffix(" m"));
    crate::theme::slider_field(ui, &t("Size variation"), crate::theme::ValueField::new(&mut s.randomize_size, 0.0..=0.9));
    crate::theme::check_row(ui, &mut s.randomize_rotation, t("Random rotation of patches"));
    crate::theme::check_row(ui, &mut s.follow_scale, t("Patch grows with the object"));
}

/// The section of the paint panel that stamps a surface under objects.
pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let pal = crate::theme::pal();
    let cats: Vec<String> = [
        app.mask_tool.plants.then(|| t("Plants")),
        app.mask_tool.buildings.then(|| t("Buildings")),
        app.mask_tool.roads.then(|| t("Roads")),
    ].into_iter().flatten().collect();
    let badge = if cats.is_empty() { t("none") } else { cats.join(", ") };
    crate::theme::section_badge(ui, &crate::icons::with(crate::icons::STAMP, &t("Surface under objects")), false, Some((&badge, pal.text_dim)), |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let names: Vec<String> = app.doc.as_ref().map(|d| d.world.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
        // Group 1: Surface picker + Auto plant floors button + per-model checkbox
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let auto_w = 60.0;
            let pick_w = (ui.available_width() - auto_w - 6.0).max(80.0);
            let pics: Vec<_> = app.layer_thumbs.iter().map(|t| t.as_ref().map(|t| t.id())).collect();
            crate::theme::surface_pick(ui, "under_surface", &mut app.mask_tool.surface, Some((usize::MAX, t("(none)"))), &names, &pics, |i, _| i, pick_w);
            if ui.add_enabled(app.doc.is_some(), egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::TREE_EVERGREEN, &t("Auto"))).size(11.5)).min_size(egui::vec2(auto_w, 24.0)))
                .on_hover_text(t("Every tree, bush, stump and fallen trunk gets a forest floor in the asset browser: one for all conifers and one for all other plants, of those the mask uses most, so a tile holds few of them. A floor the project does not have is offered to add. Grass and small plants are left out."))
                .clicked()
            {
                plant_floors(app, None);
            }
        });
        crate::theme::check_row(ui, &mut app.mask_tool.own_surfaces, t("Use the surface assigned to each model"))
            .on_hover_text(t("Assigned in the asset browser, with the right mouse button on a model or a folder. The surface above is for the other models."));

        // Group 2: Object category toggles on one dark plate (matching Shape / Whole map plates)
        egui::Frame::new()
            .fill(pal.plate)
            .stroke(egui::Stroke::new(1.0_f32, pal.plate_edge))
            .corner_radius(crate::theme::round().widget)
            .inner_margin(egui::Margin::same(2))
            .show(ui, |ui| {
                ui.columns(3, |cols| {
                    let cat_btn = |ui: &mut egui::Ui, on: bool, icon: &str, text: &str, tip: &str| -> bool {
                        let w = ui.available_width();
                        let b = egui::Button::new(egui::RichText::new(crate::icons::with(icon, text)).size(11.5).color(if on { pal.toggle_on_text } else { pal.text }))
                            .fill(if on { pal.toggle_on } else { egui::Color32::TRANSPARENT })
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(crate::theme::round().row)
                            .min_size(egui::vec2(w, 22.0));
                        ui.add(b).on_hover_text(tip).clicked()
                    };
                    if cat_btn(&mut cols[0], app.mask_tool.plants, crate::icons::TREE_EVERGREEN, &t("Plants"), &t("Under trees and bushes")) {
                        app.mask_tool.plants = !app.mask_tool.plants;
                    }
                    if cat_btn(&mut cols[1], app.mask_tool.buildings, crate::icons::HOUSE, &t("Buildings"), &t("Under buildings and other objects")) {
                        app.mask_tool.buildings = !app.mask_tool.buildings;
                    }
                    if cat_btn(&mut cols[2], app.mask_tool.roads, crate::icons::ROAD_HORIZON, &t("Roads"), &t("The whole of each road part takes the surface; the patch size is the margin round it.")) {
                        app.mask_tool.roads = !app.mask_tool.roads;
                    }
                });
            });
        let selected = app.selection.len();
        crate::theme::check_row(ui, &mut app.mask_tool.selection_only, tf("Only the selected objects ({0})", &[&selected.to_string()]));
        let show_footprint = app.mask_tool.buildings && app.mask_tool.stamp.shape != StampShape::Geometry;
        if show_footprint {
            crate::theme::check_row(ui, &mut app.mask_tool.footprint, t("Fill the footprint of buildings"))
                .on_hover_text(t("The patch size is then the margin round the footprint."));
        }

        ui.separator();

        // Group 3: Patch shape + 2-col inline sliders + consistent checkboxes
        let is_geom = app.mask_tool.stamp.shape == StampShape::Geometry;
        let combo_w = ui.available_width();
        egui::ComboBox::from_id_salt("under_shape").width(combo_w).selected_text(t(app.mask_tool.stamp.shape.name())).show_ui(ui, |ui| {
            for k in StampShape::ALL {
                ui.selectable_value(&mut app.mask_tool.stamp.shape, k, t(k.name()));
            }
        });
        ui.columns(2, |cols| {
            cols[0].add(crate::theme::ValueField::new(&mut app.mask_tool.stamp.size_m, 0.5..=30.0).logarithmic(true).suffix(" m").inline_label(t("Size")));
            cols[1].add(crate::theme::ValueField::new(&mut app.mask_tool.stamp.randomize_size, 0.0..=0.9).inline_label(t("Variation")));
        });
        if is_geom {
            crate::theme::check_row(ui, &mut app.mask_tool.above_ground, t("Only what is above the ground"))
                .on_hover_text(t("With the outline of the model: the parts of an object sunk into the terrain leave no surface, so a rock half in the ground paints only round what shows of it, as baking into the satellite does."));
        }
        crate::theme::check_row(ui, &mut app.mask_tool.stamp.randomize_rotation, t("Random rotation of patches"));
        crate::theme::check_row(ui, &mut app.mask_tool.stamp.follow_scale, t("Patch grows with the object"));
        ui.add_space(2.0);
        let w = ui.available_width();
        let cta = egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::STAMP, &t("Paint under objects"))).size(11.5).color(pal.on_accent))
            .fill(pal.accent)
            .stroke(egui::Stroke::NONE)
            .min_size(egui::vec2(w, 24.0));
        if ui.add(cta).clicked() {
            stamp_under_objects(app);
        }
    });
}

/// The patch each object gets, shared by the paint panel and the Details.
fn patch_ui(ui: &mut egui::Ui, tool: &mut MaskTool, salt: &str) {
    ui.add_enabled_ui(tool.buildings && tool.stamp.shape != StampShape::Geometry, |ui| {
        crate::theme::check_row(ui, &mut tool.footprint, t("Fill the footprint of buildings")).on_hover_text(t("The patch size is then the margin round the footprint."));
    });
    stamp_ui(ui, &mut tool.stamp, salt, true);
    ui.add_enabled_ui(tool.stamp.shape == StampShape::Geometry, |ui| {
        crate::theme::check_row(ui, &mut tool.above_ground, t("Only what is above the ground")).on_hover_text(t("With the outline of the model: the parts of an object sunk into the terrain leave no surface, so a rock half in the ground paints only round what shows of it, as baking into the satellite does."));
    });
}

/// The section of the Details that paints a surface under the selected objects.
pub fn selection_section(app: &mut App, ui: &mut egui::Ui) {
    section(ui, &crate::icons::with(crate::icons::STAMP, &t("Surface under objects")), false, |ui| {
        crate::panels::about(ui, &t("Paints a surface under the selected objects as a mask modifier. Painting again under the objects painted last replaces it; it does not move with them."));
        ui.add_space(2.0);
        let names: Vec<String> = app.doc.as_ref().map(|d| d.world.layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default();
        row(ui, &t("Surface"), |ui| {
            let pics: Vec<_> = app.layer_thumbs.iter().map(|t| t.as_ref().map(|t| t.id())).collect();
            let w = ui.available_width();
            crate::theme::surface_pick(ui, "details_surface", &mut app.mask_details.tool.surface, Some((usize::MAX, t("As assigned to each model"))), &names, &pics, |i, _| i, w);
        });
        patch_ui(ui, &mut app.mask_details.tool, "details_shape");
        ui.add_space(4.0);
        let w = ui.available_width();
        if crate::details_search::widget(ui, crate::icons::with(crate::icons::STAMP, &t("Paint under objects")), |ui, name| ui.add(egui::Button::new(name).min_size(egui::vec2(w, 24.0)))).clicked() {
            stamp_under_selection(app);
        }
    });
}

fn kind_label(kind: MaskKind) -> String {
    match kind {
        MaskKind::Strokes => t("Brush"),
        MaskKind::UnderObjects => t("Under objects"),
        MaskKind::Forest => t("Forest"),
        MaskKind::Paint => t("Paint"),
        MaskKind::Satellite => t("Satellite"),
    }
}

/// Rows of the mask modifiers in the outliner (top of the list = top of the layer stack).
pub fn outliner(app: &mut App, ui: &mut egui::Ui, filter: &str, fold: Option<bool>) {
    // In team work: only whose the outliner shows, with who made each.
    let team = crate::team_ui::active(app);
    let total = app.doc.as_ref().map(|d| d.world.mask_mods.modifiers.len()).unwrap_or(0);
    let rows: Vec<(u32, usize, String, bool, MaskKind)> = app.doc.as_ref().map(|d| d.world.mask_mods.modifiers.iter().enumerate()
        .filter(|(_, m)| crate::team_ui::shown(app, d.world.mask_mod_author(m.id)))
        .map(|(idx, m)| (m.id, idx, crate::team_ui::with_author(team, &m.name, d.world.mask_mod_author(m.id)), m.enabled, m.kind)).collect()).unwrap_or_default();
    let (mut toggle, mut delete, mut merge, mut reorder, mut convert, mut rename, mut start_rename, mut cancel_rename) = (None, None, None, None::<(u32, usize)>, None::<(u32, String)>, None::<(u32, String)>, None::<(u32, String)>, false);
    let can_merge: std::collections::HashSet<u32> = app.doc.as_ref().map(|d| d.world.mask_mods.modifiers.iter().filter(|m| d.world.mask_merge_target(m.id).is_some()).map(|m| m.id).collect()).unwrap_or_default();
    let loading = app.mod_layers_loading();
    crate::panels::outliner_section(fold, "Mask modifiers", crate::icons::with(crate::icons::STACK, &tf("Mask modifiers ({0})", &[&rows.len().to_string()])), rows.is_empty() && !loading).show(ui, |ui| {
        if loading && rows.is_empty() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(t("Loading..."));
            });
            return;
        }
        for (id, vec_idx, name, enabled, kind) in rows.iter().rev().filter(|r| r.2.to_lowercase().contains(filter)) {
            let strokes = *kind == MaskKind::Strokes;
            let disp_idx = total.saturating_sub(1).saturating_sub(*vec_idx);
            let row_resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if filter.is_empty() && total > 1 {
                    crate::theme::drag_grip(ui, crate::theme::OutlinerDrag::MaskMod(*id), &t("Drag to reorder"));
                }
                if crate::theme::row_switch(ui, *enabled, crate::icons::EYE, crate::icons::EYE_SLASH, t("Visible")).clicked() {
                    toggle = Some((*id, !*enabled));
                }
                if let Some((_, text)) = app.outliner_rename.as_mut().filter(|(t, _)| *t == crate::app::OutlinerRenameTarget::MaskMod(*id)) {
                    let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    edit.request_focus();
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel_rename = true;
                    } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        rename = Some((*id, text.clone()));
                    }
                    return;
                }
                let icon = if strokes { crate::icons::PAINT_BRUSH } else { crate::icons::STACK };
                let tint = if *enabled { crate::theme::pal().kind_layer } else { crate::theme::pal().text_dim };
                let label = if *enabled { egui::RichText::new(name.as_str()) } else { egui::RichText::new(name.as_str()).weak() };
                let badge = kind_label(*kind);
                let mut row = crate::theme::list_row(ui, strokes && app.paint.target == Some(*id), icon, tint, label, &badge);
                if strokes {
                    row = row.on_hover_text(t("Click to paint into this modifier"));
                }
                if strokes && row.clicked() {
                    app.paint.target = Some(*id);
                    app.paint.into_modifier = true;
                }
                row.context_menu(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if ui.button(crate::icons::with(crate::icons::PENCIL_SIMPLE, &t("Rename"))).clicked() {
                        let raw = app.doc.as_ref().and_then(|d| d.world.mask_mods.modifiers.iter().find(|m| m.id == *id)).map(|m| m.name.clone()).unwrap_or_default();
                        start_rename = Some((*id, raw));
                        ui.close_menu();
                    }
                    if total > 1 {
                        if ui.add_enabled(*vec_idx + 1 < total, egui::Button::new(crate::icons::with(crate::icons::ARROW_UP, &t("Move up")))).clicked() {
                            reorder = Some((*id, *vec_idx + 1));
                            ui.close_menu();
                        }
                        if ui.add_enabled(*vec_idx > 0, egui::Button::new(crate::icons::with(crate::icons::ARROW_DOWN, &t("Move down")))).clicked() {
                            reorder = Some((*id, *vec_idx - 1));
                            ui.close_menu();
                        }
                        ui.separator();
                    }
                    if strokes {
                        if ui.add_enabled(can_merge.contains(id), egui::Button::new(t("Merge down"))).on_hover_text(t("Merges the modifier into the one under it, if that one is of brush strokes too and both are shown.")).on_disabled_hover_text(t("Only into a shown modifier of brush strokes right under it, and in team work only your own.")).clicked() {
                            merge = Some(Some(*id));
                            ui.close_menu();
                        }
                        if ui.add_enabled(!can_merge.is_empty(), egui::Button::new(t("Merge all brush modifiers"))).on_hover_text(t("Merges each run of neighbouring modifiers of brush strokes into one. The mask stays as it is. In team work only your own modifiers are merged.")).clicked() {
                            merge = Some(None);
                            ui.close_menu();
                        }
                        ui.separator();
                    } else {
                        if ui.button(crate::icons::with(crate::icons::PAINT_BRUSH, &t("Convert to brush..."))).on_hover_text(t("Turns this modifier into an editable brush layer. Its original settings will no longer apply.")).clicked() {
                            convert = Some((*id, name.clone()));
                            ui.close_menu();
                        }
                        ui.separator();
                    }
                    if ui.button(crate::icons::with(crate::icons::TRASH, &t("Delete"))).clicked() {
                        delete = Some(*id);
                        ui.close_menu();
                    }
                    crate::team_ui::author_menu(app, ui, dz_core::world::MASK_MOD_AUTHOR | *id as u64);
                });
            }).response;
            if filter.is_empty() && total > 1 {
                if let Some((crate::theme::OutlinerDrag::MaskMod(drag_id), after)) = crate::theme::dnd_reorder_slot(ui, row_resp.rect, |p| matches!(p, crate::theme::OutlinerDrag::MaskMod(_))) {
                    if drag_id != *id {
                        if let Some(from_vec) = app.doc.as_ref().and_then(|d| d.world.mask_mods.position(drag_id)) {
                            let from_disp = total.saturating_sub(1).saturating_sub(from_vec);
                            let to_vec = crate::theme::reorder_target(from_disp, disp_idx, after, total, true);
                            reorder = Some((drag_id, to_vec));
                        }
                    }
                }
            }
        }
    });
    if cancel_rename {
        app.outliner_rename = None;
    } else if let Some((id, new_name)) = rename {
        app.outliner_rename = None;
        let trimmed = new_name.trim();
        if !trimmed.is_empty() {
            if let Some(d) = app.doc.as_mut() {
                let before = d.world.mask_mods.modifiers.clone();
                if let Some(m) = d.world.mask_mods.modifiers.iter_mut().find(|m| m.id == id) {
                    if m.name != trimmed {
                        m.name = trimmed.to_string();
                        d.history.push(t("Rename"), Change::MaskMods(before));
                    }
                }
            }
        }
    } else if let Some((id, raw)) = start_rename {
        app.outliner_rename = Some((crate::app::OutlinerRenameTarget::MaskMod(id), raw));
    } else if let Some((id, name)) = convert {
        app.dialog = crate::app::Dialog::ConvertToBrush { kind: crate::app::ConvertKind::Mask, id, name };
    } else if let Some((id, to_idx)) = reorder {
        let Some(d) = app.doc.as_mut() else { return };
        let before = d.world.mask_mods.modifiers.clone();
        let touched = d.world.mask_move(id, to_idx);
        if d.world.mask_mods.modifiers != before {
            d.history.push(t("Reorder mask modifiers"), Change::MaskMods(before));
            if let Some(r) = touched {
                app.mask_recomposed(r);
            }
        }
    } else if let Some(which) = merge {
        let Some(d) = app.doc.as_mut() else { return };
        let before = d.world.mask_mods.modifiers.clone();
        let (n, touched) = match which {
            Some(id) => {
                let (done, r) = d.world.mask_merge_down(id);
                (done as usize, r)
            }
            None => d.world.mask_merge_brushes(),
        };
        if n == 0 {
            return;
        }
        d.history.push(t("Merge mask modifiers"), Change::MaskMods(before));
        // A modifier merged away is no longer the one the next strokes go into.
        if app.paint.target.is_some_and(|id| d.world.mask_mods.position(id).is_none()) {
            app.paint.target = None;
        }
        if let Some(r) = touched {
            app.mask_recomposed(r);
        }
        app.info(tf("{0} modifiers merged into the ones under them", &[&n.to_string()]));
    } else if let Some(id) = delete {
        crate::deleting::request(app, crate::deleting::Target::MaskModifier(id));
    } else if let Some((id, on)) = toggle {
        let Some(d) = app.doc.as_mut() else { return };
        let before = d.world.mask_mods.modifiers.clone();
        let touched = d.world.mask_set_enabled(id, on);
        d.history.push(t("Mask modifier"), Change::MaskMods(before));
        if let Some(r) = touched {
            app.mask_recomposed(r);
        }
    }
}
