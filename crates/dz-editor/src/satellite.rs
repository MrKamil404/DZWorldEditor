//! The satellite tools: baking the top views of objects, the clone brush and the adjust brush,
//! all kept as satellite modifiers so that removing one brings back what was under it.
use crate::app::{App, Finish};
use crate::i18n::{t, tf};
use crate::theme::row;
use dz_core::edit::Change;
use dz_core::planner::BakePart;
use dz_core::satgen::SatGenStyle;
use dz_core::satmod::{Adjust, BakeObject, BlendMode, CloneBrush, PaintOp, PixelRect, SatKind, SatModifier, SourceMap};
use std::collections::HashMap;
use dz_core::terrain::RgbImage;
use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;

/// A stroke of the clone brush in progress.
struct Stroke {
    id: u32,
    /// The modifiers before the stroke, for undo.
    before: Vec<SatModifier>,
    /// Where each painted pixel reads its colour.
    map: SourceMap,
    /// Takes back what the modifier painted instead of painting.
    erase: bool,
    /// An adjust stroke: the colour each pixel had when it first reached it.
    adjust: Option<HashMap<usize, [u8; 3]>>,
    /// Where the conditions of the brush let it paint.
    ground: Option<dz_core::analysis::GroundMask>,
    /// Something was painted so far.
    painted: bool,
    last: [f32; 2],
}

/// The brush the satellite tool paints with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SatBrush {
    Clone,
    Adjust,
    Colour,
}

impl SatBrush {
    /// The kind of modifier its strokes go into.
    fn kind(self) -> SatKind {
        match self {
            SatBrush::Clone => SatKind::Clone,
            SatBrush::Adjust => SatKind::Adjust,
            SatBrush::Colour => SatKind::Paint,
        }
    }
}

pub struct SatTool {
    pub brush: SatBrush,
    /// Every brush paints only on ground that meets these.
    pub conditions: dz_core::analysis::Conditions,
    /// What the adjust brush does to the colours.
    pub adjust: Adjust,
    /// How far the adjust brush blurs, in metres; 0 for not at all.
    pub blur: f32,
    /// The colour of the colour brush and how it is laid over the image.
    pub colour: [u8; 3],
    pub blend: BlendMode,
    /// Fills of shapes: those selected (None) or all of a shape layer; how soft their edges
    /// are, and how wide lines are painted, in metres.
    pub fill_layer: Option<usize>,
    /// A new correction goes over the whole image; otherwise over the shapes as for fills.
    pub correct_whole: bool,
    /// The settings of the chosen correction while they are changed, and its id.
    correcting: Option<(u32, Adjust)>,
    pub feather: f32,
    pub line_width: f32,
    /// Radius of the brush in metres.
    pub radius: f32,
    pub hardness: f32,
    pub opacity: f32,
    /// Copy from the loaded picture rather than from the satellite itself.
    pub from_file: bool,
    pub file: Option<(PathBuf, Arc<RgbImage>)>,
    /// Pixel of the source the brush starts copying from.
    pub source: Option<[f32; 2]>,
    /// Keeps the source the same distance from the brush from one stroke to the next, as
    /// set by the first stroke after the source was chosen; off, every stroke starts copying
    /// from the source point again.
    pub aligned: bool,
    /// Where the first aligned stroke began on the satellite, and the source point then.
    anchor: Option<([f32; 2], [f32; 2])>,
    /// Turn of the copy in degrees, and how much larger it comes out than the source.
    pub turn: f32,
    pub scale: f32,
    /// The copy takes on the average colour of where it is painted.
    pub match_colour: bool,
    /// The clone modifier strokes go to.
    pub active: Option<u32>,
    /// Middle of the preview and source pixels per point of it; 0 fits the picture.
    view_center: [f32; 2],
    view_scale: f32,
    preview: Option<(egui::TextureHandle, [u64; 6])>,
    /// Counts changes of the satellite, so the preview follows them.
    revision: u64,
    stroke: Option<Stroke>,
    pub bake_plants: bool,
    /// Road parts too, which otherwise come from the road tools.
    pub bake_roads: bool,
    pub bake_selection: bool,
    /// River and pond parts too, their water in the colour of water.
    pub bake_water: bool,
    /// Decals too, laid over the rest with their see-through parts.
    pub bake_decals: bool,
    /// Leaves out what of an object lies in the ground.
    pub bake_above_ground: bool,
    /// How far baked objects are blended into the image under them, 0 to 1.
    pub bake_blend: f32,
    /// The blending slider is being dragged.
    blending: bool,
    /// Realistic water painting into the satellite (ocean, rivers, ponds).
    pub water_ocean: bool,
    pub water_parts: bool,
    pub water_above_ground: bool,
    pub water_keep_above: bool,
    pub water_foam: bool,
    pub water_style: dz_core::satmod::WaterStyle,
    pub water_blend: f32,
    /// A satellite made from the mask: its settings, whether it covers the whole map (or the
    /// chosen shapes), and the metres a pixel of a new image covers when the project has none.
    pub gen: dz_core::satgen::SatGenSettings,
    /// The colour of each surface layer from above, by layer.
    pub gen_colours: Vec<[u8; 3]>,
    pub gen_whole: bool,
    pub gen_mpp: f32,
    /// Surfaces read from the satellite: the settings, whether over the whole map, and the
    /// small copy of the image its preview is made from, with the revision it was made at.
    pub classify: dz_core::satgen::SatClassify,
    pub classify_whole: bool,
    class_small: Option<(u64, Arc<RgbImage>)>,
    class_view: ClassifyView,
}

impl Default for SatTool {
    fn default() -> Self {
        Self { brush: SatBrush::Clone, conditions: Default::default(), adjust: Adjust::default(), blur: 0.0, colour: [122, 104, 78], blend: BlendMode::Tint, fill_layer: None, correct_whole: true, correcting: None, feather: 3.0, line_width: 4.0, radius: 8.0, hardness: 0.5, opacity: 1.0, from_file: false, file: None, source: None, aligned: true, anchor: None, turn: 0.0, scale: 1.0, match_colour: false, active: None, view_center: [0.0; 2], view_scale: 0.0, preview: None, revision: 0, stroke: None, bake_plants: false, bake_roads: false, bake_selection: true, bake_water: false, bake_decals: false, bake_above_ground: true, bake_blend: 0.35, blending: false, water_ocean: true, water_parts: true, water_above_ground: true, water_keep_above: true, water_foam: true, water_style: dz_core::satmod::WaterStyle::Natural, water_blend: 0.15, gen: Default::default(), gen_colours: Vec::new(), gen_whole: true, gen_mpp: 1.0, classify: Default::default(), classify_whole: true, class_small: None, class_view: ClassifyView::default() }
    }
}

impl App {
    /// Shows a changed part of the satellite image and marks it for saving.
    pub fn satellite_changed(&mut self, r: PixelRect) {
        let Some(doc) = &mut self.doc else { return };
        doc.dirty.satellite = true;
        if let Some(s) = &doc.world.satellite {
            self.renderer.lock().unwrap().update_satellite(s, r);
        }
        // The sharp window round the camera is cut from the image again.
        self.detail_center = [f32::MIN, f32::MIN];
        self.sat.revision += 1;
    }
}

/// Pixel of the satellite image over a point of the map.
fn pixel_of(app: &App, x: f32, z: f32) -> Option<([f32; 2], f32)> {
    let d = app.doc.as_ref()?;
    let s = d.world.satellite.as_ref()?;
    let size = d.world.meta.size_m();
    Some(([x / size * s.width as f32, (1.0 - z / size) * s.height as f32], s.width as f32 / size))
}

/// Where the brush reads the colour for each pixel, were a stroke to start at pixel `p` now.
fn map_for(tool: &SatTool, p: [f32; 2]) -> Option<SourceMap> {
    let source = tool.source?;
    let (to, from) = match tool.anchor.filter(|_| tool.aligned) {
        Some(a) => a,
        None => (p, source),
    };
    Some(SourceMap { to, from, turn: tool.turn, scale: tool.scale.max(0.05) })
}

/// What the adjust or colour brush does to each pixel, with the image `per_metre` pixels a metre.
fn paint_op(tool: &SatTool, per_metre: f32) -> PaintOp {
    match tool.brush {
        SatBrush::Colour => PaintOp::Colour(tool.colour, tool.blend),
        _ => PaintOp::Adjust(tool.adjust, tool.blur * per_metre),
    }
}

/// True when the brush would leave the image as it is.
fn does_nothing(tool: &SatTool) -> bool {
    tool.brush == SatBrush::Adjust && tool.adjust.is_neutral() && tool.blur <= 0.0
}

/// The modifier the strokes of the current brush go into: the chosen one if it is of the
/// brush's kind, or a new one.
fn brush_modifier(app: &mut App) -> Option<u32> {
    let kind = app.sat.brush.kind();
    let d = app.doc.as_mut()?;
    let id = match app.sat.active.filter(|id| d.world.sat.modifiers.iter().any(|m| m.id == *id && m.kind == kind && m.enabled)) {
        Some(id) => id,
        None => {
            let n = d.world.sat.modifiers.iter().filter(|m| m.kind == kind).count() + 1;
            let name = match app.sat.brush {
                SatBrush::Clone => "Clone brush {0}",
                SatBrush::Adjust => "Adjust brush {0}",
                SatBrush::Colour => "Colour brush {0}",
            };
            d.world.sat.add(kind, tf(name, &[&n.to_string()]))
        }
    };
    app.sat.active = Some(id);
    Some(id)
}

/// Where the conditions of the brush let it paint on the satellite; `None` for everywhere.
fn brush_ground(app: &mut App) -> Option<dz_core::analysis::GroundMask> {
    let (w, h) = app.doc.as_ref()?.world.satellite.as_ref().map(|s| (s.width, s.height))?;
    let conditions = app.sat.conditions.clone();
    crate::brush_ground::mask(app, &conditions, w, h)
}

/// Takes the colour of the satellite at a point of the map for the colour brush.
pub fn pick_colour(app: &mut App, x: f32, z: f32) {
    app.ensure_satellite();
    let Some((p, _)) = pixel_of(app, x, z) else { return };
    let Some(img) = app.doc.as_ref().and_then(|d| d.world.satellite.as_ref()) else { return };
    let (x, y) = (p[0] as usize, p[1] as usize);
    if x < img.width && y < img.height {
        let o = (y * img.width + x) * 3;
        app.sat.colour = [img.data[o], img.data[o + 1], img.data[o + 2]];
    }
}

/// Sets the point to copy from, by pixel of the source; strokes after it start from there.
pub fn set_source(app: &mut App, source: [f32; 2]) {
    app.sat.source = Some(source);
    app.sat.anchor = None;
}

/// Sets the point to copy from at a point of the map: a click with the pick key held.
pub fn pick_source(app: &mut App, x: f32, z: f32) {
    if app.sat.from_file {
        app.warn(t("Choose the point in the preview: the brush copies from the picture"));
        return;
    }
    let Some((p, _)) = pixel_of(app, x, z) else { return };
    set_source(app, p);
    app.info(t("Copying from here"));
}

/// Where on the map the brush copies from with the cursor at (x, z), and the radius there in
/// metres; only when it copies from the satellite itself.
pub fn source_on_map(app: &App, x: f32, z: f32) -> Option<([f32; 2], f32)> {
    if app.sat.from_file || app.sat.brush != SatBrush::Clone {
        return None;
    }
    let (p, per_metre) = pixel_of(app, x, z)?;
    let map = app.sat.stroke.as_ref().filter(|s| !s.erase).map(|s| s.map).or_else(|| map_for(&app.sat, p))?;
    let s = map.apply(p);
    let size = app.doc.as_ref()?.world.meta.size_m();
    let width = size * per_metre;
    Some(([s[0] / width * size, (1.0 - s[1] / width) * size], app.sat.radius / app.sat.scale.max(0.05)))
}

/// Starts a stroke of the brush at (x, z): copying, or with `erase` taking back what the
/// modifier painted.
pub fn begin_stroke(app: &mut App, x: f32, z: f32, erase: bool) {
    app.ensure_mod_layers();
    let Some((p, _)) = pixel_of(app, x, z) else {
        app.warn(t("The project has no satellite image"));
        return;
    };
    if erase {
        let Some(d) = app.doc.as_ref() else { return };
        let Some(id) = app.sat.active.filter(|id| d.world.sat.modifiers.iter().any(|m| m.id == *id && m.enabled)) else {
            app.warn(t("Choose the modifier to erase from in the outliner"));
            return;
        };
        let before = d.world.sat.modifiers.clone();
        app.sat.stroke = Some(Stroke { id, before, map: SourceMap::shift([0, 0]), erase: true, adjust: None, ground: None, painted: false, last: [f32::NAN; 2] });
        continue_stroke(app, x, z);
        return;
    }
    if app.sat.brush != SatBrush::Clone {
        if does_nothing(&app.sat) {
            app.warn(t("Set how the brush changes the colours first"));
            return;
        }
        let Some(before) = app.doc.as_ref().map(|d| d.world.sat.modifiers.clone()) else { return };
        let Some(id) = brush_modifier(app) else { return };
        let ground = brush_ground(app);
        app.sat.stroke = Some(Stroke { id, before, map: SourceMap::shift([0, 0]), erase: false, adjust: Some(HashMap::new()), ground, painted: false, last: [f32::NAN; 2] });
        continue_stroke(app, x, z);
        return;
    }
    let Some(source) = app.sat.source else {
        app.warn(t("Choose the source point in the preview first"));
        return;
    };
    if app.sat.from_file && app.sat.file.is_none() {
        app.warn(t("Load a picture to copy from first"));
        return;
    }
    let Some(d) = app.doc.as_mut() else { return };
    let before = d.world.sat.modifiers.clone();
    let id = match app.sat.active.filter(|id| d.world.sat.modifiers.iter().any(|m| m.id == *id && m.kind == SatKind::Clone && m.enabled)) {
        Some(id) => id,
        None => {
            let n = d.world.sat.modifiers.iter().filter(|m| m.kind == SatKind::Clone).count() + 1;
            d.world.sat.add(SatKind::Clone, tf("Clone brush {0}", &[&n.to_string()]))
        }
    };
    app.sat.active = Some(id);
    if app.sat.aligned && app.sat.anchor.is_none() {
        app.sat.anchor = Some((p, source));
    }
    let Some(map) = map_for(&app.sat, p) else { return };
    let ground = brush_ground(app);
    app.sat.stroke = Some(Stroke { id, before, map, erase: false, adjust: None, ground, painted: false, last: [f32::NAN; 2] });
    continue_stroke(app, x, z);
}

/// Paints from the last point of the stroke to this one. True when something was painted.
pub fn continue_stroke(app: &mut App, x: f32, z: f32) -> bool {
    let Some((p, per_metre)) = pixel_of(app, x, z) else { return false };
    let Some(mut stroke) = app.sat.stroke.take() else { return false };
    let brush = CloneBrush { radius: (app.sat.radius * per_metre).max(0.5), hardness: app.sat.hardness, opacity: app.sat.opacity };
    let file = app.sat.file.as_ref().filter(|_| app.sat.from_file).map(|f| f.1.clone());
    let from = if stroke.last[0].is_nan() { p } else { stroke.last };
    let length = ((p[0] - from[0]).powi(2) + (p[1] - from[1]).powi(2)).sqrt();
    let spacing = (brush.radius * 0.25).max(1.0);
    // Dabs a quarter of the radius apart make an even line.
    let steps = if stroke.last[0].is_nan() { 1 } else { (length / spacing) as usize };
    let mut touched: Option<PixelRect> = None;
    let mut last = from;
    if let Some(d) = app.doc.as_mut() {
        let (w, h) = d.world.satellite.as_ref().map_or((0, 0), |s| (s.width, s.height));
        for i in 1..=steps {
            let k = if stroke.last[0].is_nan() { 1.0 } else { i as f32 * spacing / length.max(1e-6) };
            let c = [from[0] + (p[0] - from[0]) * k, from[1] + (p[1] - from[1]) * k];
            last = c;
            let r = if stroke.erase {
                d.world.sat_erase_dab(stroke.id, c, &brush)
            } else {
                let mut pixels = dz_core::satmod::dab_pixels(c, &brush, w, h);
                if let Some(g) = &mut stroke.ground {
                    g.keep(&d.world.height, d.world.meta.size_m(), &mut pixels);
                }
                match &mut stroke.adjust {
                    Some(before) => d.world.sat_paint(stroke.id, &pixels, &paint_op(&app.sat, per_metre), before),
                    None => d.world.sat_clone(stroke.id, &pixels, file.as_deref(), &stroke.map, app.sat.match_colour),
                }
            };
            if let Some(r) = r {
                touched = Some(touched.map_or(r, |t| t.union(r)));
            }
        }
    }
    if steps > 0 {
        stroke.last = last;
    }
    stroke.painted |= touched.is_some();
    app.sat.stroke = Some(stroke);
    match touched {
        Some(r) => {
            app.satellite_changed(r);
            true
        }
        None => false,
    }
}

pub fn finish_stroke(app: &mut App) {
    let Some(stroke) = app.sat.stroke.take() else { return };
    if let Some(d) = app.doc.as_mut() {
        // Nothing met the conditions of the brush: no step to undo, and no empty modifier.
        if stroke.ground.is_some() && !stroke.painted {
            d.world.sat.modifiers = stroke.before;
            crate::brush_ground::warn_nothing(app);
            return;
        }
        let label = if stroke.erase { "Erase strokes" } else if stroke.adjust.is_some() { if app.sat.brush == SatBrush::Colour { "Colour brush" } else { "Adjust brush" } } else { "Clone brush" };
        d.history.push(t(label), Change::Satellite(stroke.before));
    }
}

/// Bakes the top views of the selected objects, or of all of them, into a new modifier.
pub fn bake(app: &mut App) {
    app.ensure_mod_layers();
    let Some(d) = &app.doc else { return };
    let Some((width, height)) = d.world.satellite.as_ref().map(|s| (s.width, s.height)) else {
        app.warn(t("The project has no satellite image"));
        return;
    };
    let w = &d.world;
    let selected = app.sat.bake_selection && !app.selection.is_empty();
    let (plants, roads, water, decals) = (app.sat.bake_plants, app.sat.bake_roads, app.sat.bake_water, app.sat.bake_decals);
    let skip = w.meta.bake_skip.clone();
    let wanted = |path: &str| -> bool {
        // What was chosen by hand is baked as asked; the skip list is for baking the whole map.
        if !selected && dz_core::satmod::bake_skipped(&skip, path) {
            return false;
        }
        // Road, water and decal parts only when asked for.
        if path.contains("\\roads\\parts\\") {
            return roads;
        }
        if crate::models::is_water_model(path) {
            return water;
        }
        if crate::models::is_decal_model(path, &app.db.get(path)) {
            return decals;
        }
        plants || !crate::viewport::is_plant(path)
    };
    let mut objects = Vec::new();
    let mut add = |o: &dz_core::objects::Obj| {
        let path = w.objects.model_path(o);
        // Objects under the terrain cannot be seen from above.
        let underground = o.flags & dz_core::objects::FLAG_UNDERGROUND != 0;
        let layer_on = selected || w.object_in_satellite(o);
        if w.object_visible(o) && !underground && layer_on && wanted(path) {
            objects.push(BakeObject { object: *o, origin_y: dz_core::objects::ObjectStore::origin_y(o, &w.height), model: path.to_string() });
        }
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
    // Generated roads are no objects; they go with the road parts when the whole map is baked.
    let generated = (roads && !selected).then(|| dz_core::satmod::Roads::of(w, app.db.root())).flatten();
    if objects.is_empty() && generated.is_none() {
        app.warn(t("No objects to bake"));
        return;
    }
    let (db, size, count) = (app.db.clone(), w.meta.size_m(), objects.len() + if generated.is_some() { w.road_net.whole_roads().len() } else { 0 });
    let opacity = ((1.0 - app.sat.bake_blend.clamp(0.0, 1.0)) * 255.0).round() as u8;
    let opts = dz_core::satmod::BakeOptions { water, decals, roads: generated, ground: app.sat.bake_above_ground.then(|| Arc::new(w.height.clone())) };
    app.spawn(t("Baking objects into the satellite"), move |job| {
        job.stage("Baking objects into the satellite");
        let tiles = dz_core::satmod::bake_objects_with(&objects, &db, width, height, size, crate::viewport::is_plant, &opts, job);
        Ok(Box::new(move |app: &mut App| {
            let Some(d) = app.doc.as_mut() else { return };
            if tiles.is_empty() {
                app.warn(t("None of the objects could be drawn"));
                return;
            }
            let before = d.world.sat.modifiers.clone();
            let n = before.iter().filter(|m| m.kind == SatKind::Bake).count() + 1;
            let id = d.world.sat.add(SatKind::Bake, tf("Baked objects {0}", &[&n.to_string()]));
            if let Some(m) = d.world.sat.modifiers.last_mut() {
                m.opacity = opacity;
            }
            let touched = d.world.sat_add_tiles(id, tiles);
            d.history.push(t("Bake objects"), Change::Satellite(before));
            // The new modifier is the one the blending slider now works on.
            app.sat.active = Some(id);
            if let Some(r) = touched {
                app.satellite_changed(r);
            }
            app.info(tf("Baked {0} objects into the satellite image", &[&count.to_string()]));
        }) as Finish)
    });
}

/// The part of a baked map an object belongs to.
fn bake_part_of(app: &App, path: &str) -> BakePart {
    if path.contains("\\roads\\parts\\") {
        BakePart::Roads
    } else if crate::models::is_water_model(path) {
        BakePart::Water
    } else if crate::models::is_decal_model(path, &app.db.get(path)) {
        BakePart::Damage
    } else if crate::viewport::is_plant(path) {
        BakePart::Trees
    } else {
        BakePart::Buildings
    }
}

/// Bakes parts of the whole map, each into a layer of its own that the planner knows: made
/// again, a part replaces its layer and leaves the others as they are. False when there is
/// nothing to bake them into.
pub fn bake_parts(app: &mut App, parts: Vec<BakePart>) -> bool {
    app.ensure_mod_layers();
    let Some(d) = &app.doc else { return false };
    let Some((width, height)) = d.world.satellite.as_ref().map(|s| (s.width, s.height)) else {
        app.warn(t("The project has no satellite image"));
        return false;
    };
    let w = &d.world;
    let skip = w.meta.bake_skip.clone();
    let mut kinds: HashMap<u32, Option<BakePart>> = HashMap::new();
    let mut objects: HashMap<BakePart, Vec<BakeObject>> = HashMap::new();
    for (_, o) in w.objects.iter() {
        let underground = o.flags & dz_core::objects::FLAG_UNDERGROUND != 0;
        if underground || !w.object_visible(o) || !w.object_in_satellite(o) {
            continue;
        }
        let path = w.objects.model_path(o);
        let part = *kinds.entry(o.model).or_insert_with(|| (!dz_core::satmod::bake_skipped(&skip, path)).then(|| bake_part_of(app, path)));
        // The water has a painter of its own.
        let Some(part) = part.filter(|p| *p != BakePart::Water && parts.contains(p)) else { continue };
        objects.entry(part).or_default().push(BakeObject { object: *o, origin_y: dz_core::objects::ObjectStore::origin_y(o, &w.height), model: path.to_string() });
    }
    let roads = parts.contains(&BakePart::Roads).then(|| dz_core::satmod::Roads::of(w, app.db.root())).flatten();
    let water = parts.contains(&BakePart::Water).then(|| water_input(app, w, true, true));
    let ground = Arc::new(w.height.clone());
    let (db, size) = (app.db.clone(), w.meta.size_m());
    let opacity = ((1.0 - app.sat.bake_blend.clamp(0.0, 1.0)) * 255.0).round() as u8;
    let water_opacity = ((1.0 - app.sat.water_blend) * 255.0).round() as u8;
    app.spawn(t("Baking objects into the satellite"), move |job| {
        let mut made = Vec::new();
        for part in BakePart::ALL.into_iter().filter(|p| parts.contains(p)) {
            job.check()?;
            job.stage(part.name());
            let tiles = match (&water, part) {
                (Some((water, above, opts)), BakePart::Water) => dz_core::satmod::bake_water(water, above, &ground, &db, width, height, size, opts, job),
                _ => {
                    let opts = dz_core::satmod::BakeOptions { water: false, decals: part == BakePart::Damage, roads: roads.clone().filter(|_| part == BakePart::Roads), ground: Some(ground.clone()) };
                    dz_core::satmod::bake_objects_with(objects.get(&part).map_or(&[], |l| l), &db, width, height, size, crate::viewport::is_plant, &opts, job)
                }
            };
            made.push((part, tiles));
        }
        Ok(Box::new(move |app: &mut App| {
            let Some(d) = app.doc.as_mut() else { return };
            let before = d.world.sat.modifiers.clone();
            let mut plan = dz_core::planner::plan_of(&d.world);
            let mut touched = Vec::new();
            for (part, tiles) in made {
                let old = plan.bakes.layer(part).filter(|id| d.world.sat.position(*id).is_some());
                if tiles.is_empty() {
                    touched.extend(old.and_then(|id| d.world.sat_remove(id)));
                    plan.bakes.set_layer(part, None);
                    continue;
                }
                let id = old.unwrap_or_else(|| {
                    let id = d.world.sat.add(SatKind::Bake, t(part.name()));
                    if let Some(m) = d.world.sat.modifiers.last_mut() { m.opacity = if part == BakePart::Water { water_opacity } else { opacity }; }
                    id
                });
                plan.bakes.set_layer(part, Some(id));
                touched.extend(d.world.sat_replace_tiles(id, tiles));
                // Whichever is made first, trees lie over roofs and roofs over roads.
                let over = BakePart::ALL.into_iter().skip_while(|p| *p != part).skip(1).filter_map(|p| plan.bakes.layer(p)).filter_map(|id| d.world.sat.position(id)).min();
                if let (Some(at), Some(me)) = (over, d.world.sat.position(id)) {
                    if me > at { touched.extend(d.world.sat_move(id, at)); }
                }
            }
            let plan_before = d.world.meta.planner.replace(plan);
            d.history.push(t("Bake objects"), Change::Group(vec![Change::Satellite(before), Change::Planner(plan_before.map(Box::new))]));
            for r in touched { app.satellite_changed(r); }
            app.info(t("The map was baked into the satellite image"));
        }) as Finish)
    });
    true
}

/// Takes the layers of the baked parts away, before the planner makes the map again.
pub fn drop_bakes(app: &mut App) {
    let Some(d) = &app.doc else { return };
    let ids: Vec<u32> = dz_core::planner::plan_of(&d.world).bakes.made.iter().map(|m| m.1).collect();
    for id in ids { remove_tiles(app, id, &t("Bake objects")); }
}

/// The water of the map for painting it from above: its models, what stands over them, and the
/// settings of the Satellite tool.
fn water_input(app: &App, w: &dz_core::world::World, ocean: bool, parts: bool) -> (Vec<BakeObject>, Vec<BakeObject>, dz_core::satmod::WaterBakeOptions) {
    let sea_level = w.meta.sea_level;
    let mut water_objects = Vec::new();
    let mut occluders = Vec::new();
    let collect_water = parts;
    let collect_occ = app.sat.water_keep_above;
    for (_, o) in w.objects.iter() {
        let underground = o.flags & dz_core::objects::FLAG_UNDERGROUND != 0;
        if !w.object_visible(o) || underground {
            continue;
        }
        let path = w.objects.model_path(o);
        if crate::models::is_water_model(path) {
            if collect_water {
                water_objects.push(BakeObject {
                    object: *o,
                    origin_y: dz_core::objects::ObjectStore::origin_y(o, &w.height),
                    model: path.to_string(),
                });
            }
        } else if collect_occ && !crate::viewport::is_plant(path) && !crate::models::is_decal_model(path, &app.db.get(path)) {
            let oy = dz_core::objects::ObjectStore::origin_y(o, &w.height);
            let gy = w.height.sample(o.x, o.z);
            let near_ocean = ocean && (gy < sea_level + 15.0 || oy < sea_level + 15.0);
            if near_ocean || collect_water {
                occluders.push(BakeObject { object: *o, origin_y: oy, model: path.to_string() });
            }
        }
    }
    // When only rivers/ponds are painted (no ocean), keep only occluders close to a water object.
    if collect_occ && !ocean && collect_water {
        let water_pts: Vec<(f32, f32)> = water_objects.iter().map(|b| (b.object.x, b.object.z)).collect();
        occluders.retain(|occ| {
            let (ox, oz) = (occ.object.x, occ.object.z);
            water_pts.iter().any(|&(wx, wz)| (ox - wx).hypot(oz - wz) < 80.0)
        });
    }
    let opts = dz_core::satmod::WaterBakeOptions {
        ocean,
        rivers_and_ponds: parts,
        style: app.sat.water_style,
        shoreline_foam: app.sat.water_foam,
        above_ground: app.sat.water_above_ground,
        sea_level,
    };
    (water_objects, occluders, opts)
}

/// Paints realistic ocean, river, and pond water into the satellite as a modifier layer.
pub fn bake_water_layer(app: &mut App) {
    app.ensure_mod_layers();
    let Some(d) = &app.doc else { return };
    let Some((width, height)) = d.world.satellite.as_ref().map(|s| (s.width, s.height)) else {
        app.warn(t("The project has no satellite image"));
        return;
    };
    if !app.sat.water_ocean && !app.sat.water_parts {
        app.warn(t("Nothing chosen to paint"));
        return;
    }
    let (water_objects, occluders, opts) = water_input(app, &d.world, app.sat.water_ocean, app.sat.water_parts);
    let size = d.world.meta.size_m();
    let db = app.db.clone();
    let ground = Arc::new(d.world.height.clone());
    let opacity = ((1.0 - app.sat.water_blend) * 255.0).round() as u8;
    app.spawn(t("Painting water into the satellite"), move |job| {
        let tiles = dz_core::satmod::bake_water(&water_objects, &occluders, &ground, &db, width, height, size, &opts, job);
        Ok(Box::new(move |app: &mut App| {
            let Some(d) = app.doc.as_mut() else { return };
            if tiles.is_empty() {
                app.warn(t("No water found to paint"));
                return;
            }
            let before = d.world.sat.modifiers.clone();
            let id = d.world.sat.add(SatKind::Bake, t("Water"));
            if let Some(m) = d.world.sat.modifiers.last_mut() {
                m.opacity = opacity;
            }
            let rect = d.world.sat_add_tiles(id, tiles);
            d.history.push(t("Paint water"), Change::Satellite(before));
            app.sat.active = Some(id);
            if let Some(r) = rect {
                app.satellite_changed(r);
            }
            app.info(t("Water painted into the satellite"));
        }) as Finish)
    });
}

fn sat_kind_badge(kind: SatKind, opacity: u8) -> String {
    let base = match kind {
        SatKind::Bake => t("Bake"),
        SatKind::Clone | SatKind::Adjust | SatKind::Paint => t("Brush"),
        SatKind::Correct => t("Correct"),
        SatKind::Generated => t("Generated"),
    };
    if opacity < 255 {
        let pct = (opacity as f32 / 255.0 * 100.0).round() as u32;
        format!("{base} · {pct}%")
    } else {
        base
    }
}

/// Rows of the satellite modifiers in the outliner (top of the list = top of the layer stack).
pub fn outliner(app: &mut App, ui: &mut egui::Ui, filter: &str, fold: Option<bool>) {
    // In team work: only whose the outliner shows, with who made each.
    let team = crate::team_ui::active(app);
    let total = app.doc.as_ref().map(|d| d.world.sat.modifiers.len()).unwrap_or(0);
    let rows: Vec<(u32, usize, String, bool, SatKind, u8)> = app.doc.as_ref().map(|d| d.world.sat.modifiers.iter().enumerate()
        .filter(|(_, m)| crate::team_ui::shown(app, d.world.sat_mod_author(m.id)))
        .map(|(idx, m)| (m.id, idx, crate::team_ui::with_author(team, &m.name, d.world.sat_mod_author(m.id)), m.enabled, m.kind, m.opacity)).collect()).unwrap_or_default();
    let (mut toggle, mut delete, mut merge, mut reorder, mut convert, mut rename, mut start_rename, mut cancel_rename) = (None, None, None, None::<(u32, usize)>, None::<(u32, String)>, None::<(u32, String)>, None::<(u32, String)>, false);
    let can_merge: std::collections::HashSet<u32> = app.doc.as_ref().map(|d| d.world.sat.modifiers.iter().filter(|m| d.world.sat_merge_target(m.id).is_some()).map(|m| m.id).collect()).unwrap_or_default();
    let loading = app.mod_layers_loading();
    crate::panels::outliner_section(fold, "Satellite modifiers", crate::icons::with(crate::icons::IMAGE, &tf("Satellite modifiers ({0})", &[&rows.len().to_string()])), rows.is_empty() && !loading).show(ui, |ui| {
        if loading && rows.is_empty() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(t("Loading..."));
            });
            return;
        }
        for (id, vec_idx, name, enabled, kind, opacity) in rows.iter().rev().filter(|r| r.2.to_lowercase().contains(filter)) {
            let disp_idx = total.saturating_sub(1).saturating_sub(*vec_idx);
            let row_resp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if filter.is_empty() && total > 1 {
                    crate::theme::drag_grip(ui, crate::theme::OutlinerDrag::SatMod(*id), &t("Drag to reorder"));
                }
                if crate::theme::row_switch(ui, *enabled, crate::icons::EYE, crate::icons::EYE_SLASH, t("Visible")).clicked() {
                    toggle = Some((*id, !*enabled));
                }
                if let Some((_, text)) = app.outliner_rename.as_mut().filter(|(t, _)| *t == crate::app::OutlinerRenameTarget::SatMod(*id)) {
                    let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                    edit.request_focus();
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel_rename = true;
                    } else if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        rename = Some((*id, text.clone()));
                    }
                    return;
                }
                let icon = if kind.is_brush() { crate::icons::PAINT_BRUSH } else if *kind == SatKind::Correct { crate::icons::SLIDERS_HORIZONTAL } else { crate::icons::IMAGE };
                let tint = if *enabled { crate::theme::pal().kind_image } else { crate::theme::pal().text_dim };
                let label = if *enabled { egui::RichText::new(name.as_str()) } else { egui::RichText::new(name.as_str()).weak() };
                let badge = sat_kind_badge(*kind, *opacity);
                let row = crate::theme::list_row(ui, app.sat.active == Some(*id), icon, tint, label, &badge);
                if row.clicked() {
                    app.sat.active = Some(*id);
                }
                row.context_menu(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if ui.button(crate::icons::with(crate::icons::PENCIL_SIMPLE, &t("Rename"))).clicked() {
                        let raw = app.doc.as_ref().and_then(|d| d.world.sat.modifiers.iter().find(|m| m.id == *id)).map(|m| m.name.clone()).unwrap_or_default();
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
                    if kind.is_brush() {
                        if ui.add_enabled(can_merge.contains(id), egui::Button::new(t("Merge down"))).on_hover_text(t("Merges the modifier into the one under it, if that one is of the same brush and both are shown.")).on_disabled_hover_text(t("Only into a shown modifier of the same brush right under it, and in team work only your own.")).clicked() {
                            merge = Some(Some(*id));
                            ui.close_menu();
                        }
                        if ui.add_enabled(!can_merge.is_empty(), egui::Button::new(t("Merge all brush modifiers"))).on_hover_text(t("Merges each run of neighbouring modifiers of one brush into one. The image stays as it is. In team work only your own modifiers are merged.")).clicked() {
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
                    crate::team_ui::author_menu(app, ui, dz_core::world::SAT_MOD_AUTHOR | *id as u64);
                });
            }).response;
            if filter.is_empty() && total > 1 {
                if let Some((crate::theme::OutlinerDrag::SatMod(drag_id), after)) = crate::theme::dnd_reorder_slot(ui, row_resp.rect, |p| matches!(p, crate::theme::OutlinerDrag::SatMod(_))) {
                    if drag_id != *id {
                        if let Some(from_vec) = app.doc.as_ref().and_then(|d| d.world.sat.position(drag_id)) {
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
        return;
    }
    if let Some((id, new_name)) = rename {
        app.outliner_rename = None;
        let trimmed = new_name.trim();
        if !trimmed.is_empty() {
            if let Some(d) = app.doc.as_mut() {
                let before = d.world.sat.modifiers.clone();
                if let Some(m) = d.world.sat.modifiers.iter_mut().find(|m| m.id == id) {
                    if m.name != trimmed {
                        m.name = trimmed.to_string();
                        d.history.push(t("Rename"), Change::Satellite(before));
                        d.dirty.satellite = true;
                    }
                }
            }
        }
        return;
    }
    if let Some((id, raw)) = start_rename {
        app.outliner_rename = Some((crate::app::OutlinerRenameTarget::SatMod(id), raw));
        return;
    }
    if let Some((id, name)) = convert {
        app.dialog = crate::app::Dialog::ConvertToBrush { kind: crate::app::ConvertKind::Satellite, id, name };
        return;
    }
    let Some(d) = app.doc.as_mut() else { return };
    let before = d.world.sat.modifiers.clone();
    if let Some((id, to_idx)) = reorder {
        let touched = d.world.sat_move(id, to_idx);
        if d.world.sat.modifiers != before {
            d.history.push(t("Reorder satellite modifiers"), Change::Satellite(before));
            d.dirty.satellite = true;
            if let Some(r) = touched {
                app.satellite_changed(r);
            }
        }
        return;
    }
    if let Some(which) = merge {
        let (n, touched) = match which {
            Some(id) => {
                let (done, r) = d.world.sat_merge_down(id);
                (done as usize, r)
            }
            None => d.world.sat_merge_brushes(),
        };
        if n == 0 {
            return;
        }
        d.history.push(t("Merge satellite modifiers"), Change::Satellite(before));
        d.dirty.satellite = true;
        // A modifier merged away is no longer the one the next strokes go into.
        if app.sat.active.is_some_and(|id| d.world.sat.position(id).is_none()) {
            app.sat.active = None;
        }
        if let Some(r) = touched {
            app.satellite_changed(r);
        }
        app.info(tf("{0} modifiers merged into the ones under them", &[&n.to_string()]));
        return;
    }
    let touched = match (toggle, delete) {
        (_, Some(id)) => {
            let r = d.world.sat_remove(id);
            d.history.push(t("Delete satellite modifier"), Change::Satellite(before));
            if app.sat.active == Some(id) {
                app.sat.active = None;
            }
            r
        }
        (Some((id, on)), None) => {
            let r = d.world.sat_set_enabled(id, on);
            d.history.push(t("Satellite modifier"), Change::Satellite(before));
            r
        }
        _ => return,
    };
    match touched {
        Some(r) => app.satellite_changed(r),
        // A modifier with nothing in it changes no pixels, but the project did change.
        None => {
            if let Some(d) = app.doc.as_mut() {
                d.dirty.satellite = true;
            }
        }
    }
}

/// The picture the brush copies from, zoomed and moved by the user; a click sets the source point.
fn preview(app: &mut App, ui: &mut egui::Ui) {
    let pal = crate::theme::pal();
    let big_id = ui.id().with("sat_clone_preview_big");
    let mut big = ui.ctx().data(|d| d.get_temp::<bool>(big_id).unwrap_or(false));
    let w_avail = ui.available_width().clamp(160.0, 420.0);
    let h_box = if big { w_avail } else { 136.0 };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w_avail, h_box), egui::Sense::click_and_drag());
    let file = app.sat.file.as_ref().filter(|_| app.sat.from_file).map(|f| f.1.clone());
    let current = app.doc.as_ref().and_then(|d| d.world.satellite.as_ref());
    let Some(img) = file.as_deref().or(current) else {
        ui.painter().rect_filled(rect, 4.0, pal.well);
        ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t("No picture"), egui::FontId::proportional(13.0), pal.text_dim);
        return;
    };
    let (w, h) = (img.width as f32, img.height as f32);
    if app.sat.view_scale <= 0.0 {
        app.sat.view_scale = (w / w_avail).max(h / h_box);
        app.sat.view_center = [w * 0.5, h * 0.5];
    }
    let to_source = |tool: &SatTool, p: egui::Pos2| [tool.view_center[0] + (p.x - rect.center().x) * tool.view_scale, tool.view_center[1] + (p.y - rect.center().y) * tool.view_scale];
    let exp_rect = egui::Rect::from_min_size(egui::pos2(rect.right() - 26.0, rect.top() + 4.0), egui::vec2(22.0, 22.0));
    let exp_resp = ui.interact(exp_rect, ui.id().with("sat_clone_exp"), egui::Sense::click()).on_hover_text(t("Resize preview"));
    if exp_resp.clicked() {
        big = !big;
        ui.ctx().data_mut(|d| d.insert_temp(big_id, big));
    }
    // The wheel zooms about the cursor and must not scroll the panel under it.
    if let Some(p) = resp.hover_pos() {
        let wheel = ui.input_mut(|i| {
            let d = i.smooth_scroll_delta.y;
            i.smooth_scroll_delta = egui::Vec2::ZERO;
            d
        });
        if wheel != 0.0 {
            let at = to_source(&app.sat, p);
            app.sat.view_scale = (app.sat.view_scale * (-wheel * 0.004).exp()).clamp(0.05, (w / w_avail).max(h / h_box) * 1.5);
            app.sat.view_center = [at[0] - (p.x - rect.center().x) * app.sat.view_scale, at[1] - (p.y - rect.center().y) * app.sat.view_scale];
        }
    }
    if resp.dragged() {
        let d = resp.drag_delta();
        app.sat.view_center = [app.sat.view_center[0] - d.x * app.sat.view_scale, app.sat.view_center[1] - d.y * app.sat.view_scale];
    }
    if resp.clicked() && !exp_resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let s = to_source(&app.sat, p);
            if s[0] >= 0.0 && s[1] >= 0.0 && s[0] < w && s[1] < h {
                app.sat.source = Some(s);
                app.sat.anchor = None;
            }
        }
    }
    app.sat.view_center = [app.sat.view_center[0].clamp(0.0, w), app.sat.view_center[1].clamp(0.0, h)];
    // The visible part is sampled anew whenever the view or the picture changes.
    let nw = (w_avail * ui.ctx().pixels_per_point()).round().max(16.0) as usize;
    let nh = (h_box * ui.ctx().pixels_per_point()).round().max(16.0) as usize;
    let dims_key = ((nw as u64) << 32) | (nh as u64);
    let key = [file.as_ref().map_or(0, |f| Arc::as_ptr(f) as u64), app.sat.view_center[0].to_bits() as u64, app.sat.view_center[1].to_bits() as u64, app.sat.view_scale.to_bits() as u64, dims_key, if file.is_some() { 0 } else { app.sat.revision }];
    if app.sat.preview.as_ref().map(|p| p.1) != Some(key) {
        let step_x = app.sat.view_scale * w_avail / nw as f32;
        let step_y = app.sat.view_scale * h_box / nh as f32;
        let (x0, y0) = (app.sat.view_center[0] - step_x * nw as f32 * 0.5, app.sat.view_center[1] - step_y * nh as f32 * 0.5);
        let mut pixels = Vec::with_capacity(nw * nh);
        for y in 0..nh {
            let sy = y0 + (y as f32 + 0.5) * step_y;
            for x in 0..nw {
                let sx = x0 + (x as f32 + 0.5) * step_x;
                pixels.push(if sx >= 0.0 && sy >= 0.0 && sx < w && sy < h {
                    let o = (sy as usize * img.width + sx as usize) * 3;
                    egui::Color32::from_rgb(img.data[o], img.data[o + 1], img.data[o + 2])
                } else {
                    egui::Color32::from_gray(24)
                });
            }
        }
        let image = egui::ColorImage { size: [nw, nh], pixels };
        let texture = ui.ctx().load_texture("satellite-source", image, egui::TextureOptions::NEAREST);
        app.sat.preview = Some((texture, key));
    }
    let painter = ui.painter_at(rect);
    if let Some((texture, _)) = &app.sat.preview {
        painter.image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
    // Where the brush copies from: the source point, or with the cursor on the map the point
    // under it now, with the outline of the brush at the size it has in this view.
    let now = app.cursor_ground.and_then(|c| pixel_of(app, c[0], c[2])).and_then(|(p, _)| app.sat.stroke.as_ref().filter(|s| !s.erase).map(|s| s.map).or_else(|| map_for(&app.sat, p)).map(|m| m.apply(p)));
    if let Some(s) = now.or(app.sat.source) {
        let at = egui::pos2(rect.center().x + (s[0] - app.sat.view_center[0]) / app.sat.view_scale, rect.center().y + (s[1] - app.sat.view_center[1]) / app.sat.view_scale);
        let per_metre = app.doc.as_ref().and_then(|d| d.world.satellite.as_ref().map(|s| s.width as f32 / d.world.meta.size_m())).unwrap_or(1.0);
        let r = (app.sat.radius * per_metre / app.sat.scale.max(0.05) / app.sat.view_scale).max(3.0);
        for (width, color) in [(3.0f32, egui::Color32::BLACK), (1.5f32, egui::Color32::from_rgb(255, 210, 60))] {
            painter.circle_stroke(at, r, egui::Stroke::new(width, color));
            painter.line_segment([at - egui::vec2(6.0, 0.0), at + egui::vec2(6.0, 0.0)], egui::Stroke::new(width, color));
            painter.line_segment([at - egui::vec2(0.0, 6.0), at + egui::vec2(0.0, 6.0)], egui::Stroke::new(width, color));
        }
    }
    // Expand toggle overlay
    painter.rect_filled(exp_rect, 3.0, egui::Color32::from_black_alpha(if exp_resp.hovered() { 210 } else { 165 }));
    let exp_ic = if big { crate::icons::ARROWS_IN_SIMPLE } else { crate::icons::ARROWS_OUT_SIMPLE };
    painter.text(exp_rect.center(), egui::Align2::CENTER_CENTER, exp_ic, egui::FontId::proportional(12.0), egui::Color32::WHITE);
    // Source status pill overlay in bottom-left
    let (status_txt, status_col) = match app.sat.source {
        Some(s) => (tf("Source: {0}, {1}", &[&(s[0] as i64).to_string(), &(s[1] as i64).to_string()]), egui::Color32::WHITE),
        None => (t("No source point yet"), pal.warn),
    };
    let galley = painter.layout_no_wrap(status_txt, egui::FontId::proportional(10.5), status_col);
    let pill_w = (galley.size().x + 12.0).min(rect.width() - 8.0);
    let pill_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + 4.0, rect.bottom() - 22.0), egui::vec2(pill_w, 18.0));
    painter.rect_filled(pill_rect, 3.0, egui::Color32::from_black_alpha(180));
    painter.galley(egui::pos2(pill_rect.left() + 6.0, pill_rect.center().y - galley.size().y * 0.5), galley, status_col);
    painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
}

/// Size, softness and strength of the brush and where it paints, shared by all the brushes.
fn brush_size_rows(app: &mut App, ui: &mut egui::Ui) {
    crate::theme::slider_field(ui, &t("Radius"), crate::theme::ValueField::new(&mut app.sat.radius, 0.5..=500.0).logarithmic(true).suffix(" m"));
    ui.columns(2, |cols| {
        cols[0].add(crate::theme::ValueField::new(&mut app.sat.hardness, 0.0..=1.0).inline_label(t("Hardness")));
        cols[1].add(crate::theme::ValueField::new(&mut app.sat.opacity, 0.05..=1.0).inline_label(t("Opacity")));
    });
    let mut conditions = std::mem::take(&mut app.sat.conditions);
    crate::brush_ground::panel(app, ui, &mut conditions);
    app.sat.conditions = conditions;
}

/// The modifier of `kind` the strokes go on into, and a way to start a new one.
fn strokes_go_to(app: &mut App, ui: &mut egui::Ui, kind: SatKind) {
    let active = app.doc.as_ref().and_then(|d| app.sat.active.and_then(|id| d.world.sat.modifiers.iter().find(|m| m.id == id && m.kind == kind)).map(|m| m.name.clone()));
    if crate::theme::strokes_target_row(ui, active.as_deref()) { app.sat.active = None; }
}

fn brush_rows(app: &mut App, ui: &mut egui::Ui, kind: SatKind) {
    brush_size_rows(app, ui);
    strokes_go_to(app, ui, kind);
}

/// The colour under the cursor and what the adjust brush makes of it, side by side.
fn adjust_swatch(app: &App, ui: &mut egui::Ui) {
    let Some(c) = app.cursor_ground.and_then(|c| pixel_of(app, c[0], c[2])).and_then(|(p, _)| {
        let img = app.doc.as_ref()?.world.satellite.as_ref()?;
        let (x, y) = (p[0] as usize, p[1] as usize);
        (x < img.width && y < img.height).then(|| {
            let o = (y * img.width + x) * 3;
            [img.data[o], img.data[o + 1], img.data[o + 2]]
        })
    }) else {
        ui.weak(t("Point at the map to see what the brush makes of the colour there."));
        return;
    };
    let after = app.sat.adjust.apply(c);
    ui.horizontal(|ui| {
        for (label, c) in [(t("Now"), c), (t("After"), after)] {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 18.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 3.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
            ui.label(label);
        }
    });
}

/// A brightness or contrast slider from -1 to 1; in the legacy mode it reads as Photoshop's
/// numbers (`scale` at the ends).
fn bc_slider(v: &mut f32, legacy: bool, scale: f64) -> crate::theme::ValueField<'_> {
    let s = crate::theme::ValueField::new(v, -1.0..=1.0);
    if legacy {
        s.custom_formatter(move |v, _| format!("{:.0}", v * scale)).custom_parser(move |text| text.trim().parse::<f64>().ok().map(|v| v / scale))
    } else {
        s
    }
}

/// The switch to Photoshop's legacy brightness and contrast; true when it was changed.
fn legacy_box(ui: &mut egui::Ui, legacy: &mut bool) -> bool {
    crate::theme::check_row(ui, legacy, t("Use legacy")).on_hover_text(t("Brightness and contrast as in Photoshop's legacy mode: brightness moves every colour by the same amount, and full contrast leaves each channel either off or full.")).changed()
}

fn adjust_panel(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (label, preset) in [
            ("Darken", Adjust { brightness: -0.15, ..Default::default() }),
            ("Lighten", Adjust { brightness: 0.12, ..Default::default() }),
            ("Less colour", Adjust { saturation: -0.35, ..Default::default() }),
            ("Dry grass", Adjust { saturation: -0.25, warmth: 0.4, brightness: 0.05, ..Default::default() }),
        ] {
            if ui.small_button(t(label)).clicked() { app.sat.adjust = preset; }
        }
        if !does_nothing(&app.sat) && ui.small_button(t("Reset")).clicked() {
            app.sat.adjust = Adjust::default();
            app.sat.blur = 0.0;
        }
    });
    ui.add_space(2.0);
    let a = &mut app.sat.adjust;
    let legacy = a.legacy;
    ui.columns(2, |cols| {
        cols[0].add(bc_slider(&mut a.brightness, legacy, 150.0).inline_label(t("Brightness")));
        cols[1].add(bc_slider(&mut a.contrast, legacy, 100.0).inline_label(t("Contrast")));
    });
    ui.columns(2, |cols| {
        cols[0].add(crate::theme::ValueField::new(&mut a.saturation, -1.0..=1.0).inline_label(t("Saturation")));
        cols[1].add(crate::theme::ValueField::new(&mut a.warmth, -1.0..=1.0).inline_label(t("Warmth")))
            .on_hover_text(t("Towards yellow to the right, towards blue to the left."));
    });
    ui.columns(2, |cols| {
        cols[0].add(crate::theme::ValueField::new(&mut a.hue, -180.0..=180.0).suffix("°").inline_label(t("Hue")));
        cols[1].add(crate::theme::ValueField::new(&mut app.sat.blur, 0.0..=30.0).suffix(" m").inline_label(t("Blur")))
            .on_hover_text(t("Softens the image under the brush over this distance: seams of cloning, hard edges of baked objects."));
    });
    legacy_box(ui, &mut app.sat.adjust.legacy);
    adjust_swatch(app, ui);
}

fn colour_panel(app: &mut App, ui: &mut egui::Ui) {
    let k = app.settings.keys.hold(crate::keys::Hold::Pick).name();
    let blend_tip = t(match app.sat.blend {
        BlendMode::Tint => "The colour over the light and shade of the image: the pattern stays.",
        BlendMode::Normal => "The colour itself, covering what is under it.",
        BlendMode::Multiply => "The image darkened by the colour.",
        BlendMode::Screen => "The image lightened by the colour.",
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.color_edit_button_srgb(&mut app.sat.colour)
            .on_hover_text(tf("Paints a colour on the map: tracks, bare earth, patches. A click with {0} held takes the colour from the map.", &[k]));
        let name = |m: BlendMode| t(match m { BlendMode::Normal => "Plain colour", BlendMode::Tint => "Tint", BlendMode::Multiply => "Darken (multiply)", BlendMode::Screen => "Lighten (screen)" });
        egui::ComboBox::from_id_salt("sat_blend").selected_text(name(app.sat.blend)).width(ui.available_width()).show_ui(ui, |ui| {
            for m in [BlendMode::Tint, BlendMode::Normal, BlendMode::Multiply, BlendMode::Screen] {
                ui.selectable_value(&mut app.sat.blend, m, name(m));
            }
        }).response.on_hover_text(blend_tip);
    });
}

/// Fills the selected shapes, or those of a layer, with the current brush: polygons inside,
/// lines as a band along them.
fn fill_section(app: &mut App, ui: &mut egui::Ui) {
    crate::theme::subsection(ui, &t("Fill shapes"), false, |ui| {
        shapes_row(app, ui, "sat_fill_layer");
        ui.columns(2, |cols| {
            cols[0].add(crate::theme::ValueField::new(&mut app.sat.feather, 0.0..=40.0).inline_label(t("Soft edge m")));
            cols[1].add(crate::theme::ValueField::new(&mut app.sat.line_width, 0.5..=40.0).logarithmic(true).inline_label(t("Line width m")));
        });
        ui.add_space(4.0);
        let w = ui.available_width();
        if ui.add(egui::Button::new(crate::icons::with(crate::icons::PAINT_BRUSH, &t("Fill"))).min_size(egui::vec2(w, 24.0)))
            .on_hover_text(t("Uses the brush's settings and its opacity, into the modifier its strokes go to."))
            .clicked()
        {
            fill_shapes(app);
        }
    });
}

/// The polygons and lines of the chosen shapes in pixels of the image, with the pixels a metre.
fn chosen_shapes(app: &App) -> Option<(Vec<Vec<[f32; 2]>>, Vec<(Vec<[f32; 2]>, f32)>, f32, usize, usize)> {
    let d = app.doc.as_ref()?;
    let (w, h) = d.world.satellite.as_ref().map(|s| (s.width, s.height))?;
    chosen_shapes_in(app, w, h)
}

/// The shapes chosen in `shapes_row`: those selected, or all of a shape layer.
fn chosen_map_shapes(app: &App) -> Vec<&dz_core::shapes::MapShape> {
    let Some(d) = app.doc.as_ref() else { return Vec::new() };
    match app.sat.fill_layer {
        Some(i) => d.world.shape_layers.get(i).map(|l| l.shapes.iter().collect()).unwrap_or_default(),
        None => app.shape.selection.iter().filter_map(|(l, s)| d.world.shape_layers.get(*l)?.shapes.get(*s)).collect(),
    }
}

/// As `chosen_shapes`, for an image of `w` × `h` pixels over the map.
fn chosen_shapes_in(app: &App, w: usize, h: usize) -> Option<(Vec<Vec<[f32; 2]>>, Vec<(Vec<[f32; 2]>, f32)>, f32, usize, usize)> {
    let d = app.doc.as_ref()?;
    let size = d.world.meta.size_m();
    let per_metre = w as f32 / size;
    let to_px = |p: &[f32; 2]| [p[0] * per_metre, (1.0 - p[1] / size) * h as f32];
    let shapes = chosen_map_shapes(app);
    use dz_core::shapes::ShapeKind;
    let polygons: Vec<Vec<[f32; 2]>> = shapes.iter().filter(|s| s.kind == ShapeKind::Polygon).map(|s| s.points.iter().map(to_px).collect()).collect();
    let width = app.sat.line_width * per_metre;
    let lines: Vec<(Vec<[f32; 2]>, f32)> = shapes.iter().filter(|s| s.kind == ShapeKind::Polyline).map(|s| (s.points.iter().map(to_px).collect(), width)).collect();
    Some((polygons, lines, per_metre, w, h))
}

/// Picks the shapes a fill or a correction goes over: those selected, or all of a layer.
fn shapes_row(app: &mut App, ui: &mut egui::Ui, salt: &str) {
    let Some(d) = &app.doc else { return };
    let selected = app.shape.selection.len();
    let layers: Vec<String> = d.world.shape_layers.iter().map(|l| l.name.clone()).collect();
    row(ui, &t("Shapes"), |ui| {
        let shown = match app.sat.fill_layer.and_then(|i| layers.get(i)) { Some(n) => n.clone(), None => tf("Selected shapes ({0})", &[&selected.to_string()]) };
        egui::ComboBox::from_id_salt(salt).selected_text(shown).width(ui.available_width()).show_ui(ui, |ui| {
            ui.selectable_value(&mut app.sat.fill_layer, None, tf("Selected shapes ({0})", &[&selected.to_string()]));
            for (i, n) in layers.iter().enumerate() { ui.selectable_value(&mut app.sat.fill_layer, Some(i), n); }
        });
    });
}

/// Colour correction over the whole image or an area: kept as its settings, worked out from
/// what is under it whenever the image is composed, so it can be changed at any time.
fn correction_section(app: &mut App, ui: &mut egui::Ui) {
    let pal = crate::theme::pal();
    let chosen = app.doc.as_ref().and_then(|d| app.sat.active.and_then(|id| d.world.sat.modifiers.iter().find(|m| m.id == id && m.kind == SatKind::Correct)).map(|m| (m.id, m.name.clone(), m.correction.clone().unwrap_or_default())));
    let badge = match &chosen {
        Some((_, name, _)) => name.clone(),
        None => if app.sat.correct_whole { t("Whole image") } else { t("Shapes") },
    };
    crate::theme::section_badge(ui, &crate::icons::with(crate::icons::SLIDERS, &t("Colour correction")), false, Some((&badge, pal.text_dim)), |ui| {
        match chosen {
            Some((id, name, c)) => {
                ui.label(egui::RichText::new(&name).strong());
                if app.sat.correcting.map(|e| e.0) != Some(id) { app.sat.correcting = Some((id, c.adjust)); }
                let mut a = app.sat.correcting.map(|e| e.1).unwrap_or_default();
                let mut apply = false;
                let legacy = a.legacy;
                ui.columns(2, |cols| {
                    let r0 = cols[0].add(bc_slider(&mut a.brightness, legacy, 150.0).inline_label(t("Brightness")));
                    let r1 = cols[1].add(bc_slider(&mut a.contrast, legacy, 100.0).inline_label(t("Contrast")));
                    apply |= r0.drag_stopped() || (r0.changed() && !r0.dragged()) || r1.drag_stopped() || (r1.changed() && !r1.dragged());
                });
                ui.columns(2, |cols| {
                    let r0 = cols[0].add(crate::theme::ValueField::new(&mut a.saturation, -1.0..=1.0).inline_label(t("Saturation")));
                    let r1 = cols[1].add(crate::theme::ValueField::new(&mut a.warmth, -1.0..=1.0).inline_label(t("Warmth")));
                    apply |= r0.drag_stopped() || (r0.changed() && !r0.dragged()) || r1.drag_stopped() || (r1.changed() && !r1.dragged());
                });
                let r_hue = crate::theme::slider_field(ui, &t("Hue"), crate::theme::ValueField::new(&mut a.hue, -180.0..=180.0).suffix("°"));
                apply |= r_hue.drag_stopped() || (r_hue.changed() && !r_hue.dragged());
                apply |= legacy_box(ui, &mut a.legacy);
                app.sat.correcting = Some((id, a));
                ui.horizontal(|ui| {
                    if ui.small_button(t("Reset")).clicked() {
                        app.sat.correcting = Some((id, Adjust::default()));
                        apply = true;
                    }
                    if ui.small_button(t("New correction")).clicked() {
                        app.sat.active = None;
                        app.sat.correcting = None;
                    }
                });
                if apply && a != c.adjust {
                    let a = app.sat.correcting.map(|e| e.1).unwrap_or(a);
                    if let Some(d) = app.doc.as_mut() {
                        d.history.push(t("Colour correction"), Change::Satellite(d.world.sat.modifiers.clone()));
                        if let Some(r) = d.world.sat_set_correction(id, a) { app.satellite_changed(r); }
                    }
                }
            }
            None => {
                crate::theme::segmented(ui, &mut app.sat.correct_whole, &[
                    (true, t("Whole image"), t("Over the whole image the original is kept in memory, which takes about as much again as the image.")),
                    (false, t("Shapes"), String::new()),
                ]);
                if !app.sat.correct_whole {
                    shapes_row(app, ui, "correct_shapes");
                    crate::theme::slider_field(ui, &t("Soft edge m"), crate::theme::ValueField::new(&mut app.sat.feather, 0.0..=40.0));
                }
                ui.add_space(4.0);
                let w = ui.available_width();
                if ui.add(egui::Button::new(crate::icons::with(crate::icons::PLUS, &t("Add correction"))).min_size(egui::vec2(w, 24.0)))
                    .on_hover_text(t("Changes the colours of the whole satellite image, or of an area, and can be changed or taken away at any time. Choose a correction in the outliner to change it."))
                    .clicked()
                {
                    add_correction(app);
                }
            }
        }
    });
}

/// Sets the chosen correction to `adjust` at once, for scripted checks.
pub fn set_correction(app: &mut App, adjust: Adjust) {
    app.ensure_mod_layers();
    let Some(id) = app.sat.active else { return };
    if let Some(r) = app.doc.as_mut().and_then(|d| d.world.sat_set_correction(id, adjust)) { app.satellite_changed(r); }
}

/// Adds a correction that changes nothing yet and chooses it, for its sliders to be set.
pub fn add_correction(app: &mut App) {
    app.ensure_mod_layers();
    let Some(d) = app.doc.as_ref() else { return };
    if d.world.satellite.is_none() {
        app.warn(t("The project has no satellite image"));
        return;
    }
    let n = d.world.sat.modifiers.iter().filter(|m| m.kind == SatKind::Correct).count() + 1;
    let name = tf("Colour correction {0}", &[&n.to_string()]);
    let finish = move |app: &mut App, mask: Option<Vec<(usize, usize, u32)>>| {
        let Some(d) = app.doc.as_mut() else { return };
        let before = d.world.sat.modifiers.clone();
        let (id, touched) = d.world.sat_add_correction(name.clone(), Adjust::default(), mask.as_deref());
        d.history.push(t("Colour correction"), Change::Satellite(before));
        d.dirty.satellite = true;
        app.sat.active = Some(id);
        app.sat.correcting = None;
        if let Some(r) = touched { app.satellite_changed(r); }
    };
    if app.sat.correct_whole {
        finish(app, None);
        return;
    }
    let Some((polygons, lines, per_metre, w, h)) = chosen_shapes(app) else { return };
    if polygons.is_empty() && lines.is_empty() {
        app.warn(t("Select polygons or lines in the Shapes tool, or choose a shape layer"));
        return;
    }
    let feather = app.sat.feather * per_metre;
    app.spawn(t("Colour correction"), move |job| {
        job.stage("Colour correction");
        let mask = dz_core::satmod::shape_pixels(&polygons, &lines, feather, 1.0, w, h);
        Ok(Box::new(move |app: &mut App| finish(app, Some(mask))) as Finish)
    });
}

/// Lays the current brush over the chosen shapes, in the background, as one step to undo.
pub fn fill_shapes(app: &mut App) {
    app.ensure_mod_layers();
    if does_nothing(&app.sat) {
        app.warn(t("Set how the brush changes the colours first"));
        return;
    }
    let Some((polygons, lines, per_metre, w, h)) = chosen_shapes(app) else {
        app.warn(t("The project has no satellite image"));
        return;
    };
    if polygons.is_empty() && lines.is_empty() {
        app.warn(t("Select polygons or lines in the Shapes tool, or choose a shape layer"));
        return;
    }
    let (feather, strength, op) = (app.sat.feather * per_metre, app.sat.opacity, paint_op(&app.sat, per_metre));
    // The conditions of the brush hold for fills too.
    let ground = brush_ground(app).zip(app.doc.as_ref().map(|d| (d.world.height.clone(), d.world.meta.size_m())));
    let label = t("Fill shapes");
    app.spawn(label.clone(), move |job| {
        job.stage("Fill shapes");
        let mut pixels = dz_core::satmod::shape_pixels(&polygons, &lines, feather, strength, w, h);
        let inside = !pixels.is_empty();
        if let Some((mut g, (height, size))) = ground {
            g.keep(&height, size, &mut pixels);
        }
        Ok(Box::new(move |app: &mut App| {
            if inside && pixels.is_empty() {
                crate::brush_ground::warn_nothing(app);
                return;
            }
            let Some(before) = app.doc.as_ref().map(|d| d.world.sat.modifiers.clone()) else { return };
            let Some(id) = brush_modifier(app) else { return };
            let Some(d) = app.doc.as_mut() else { return };
            let touched = d.world.sat_paint(id, &pixels, &op, &mut HashMap::new());
            d.history.push(label, Change::Satellite(before));
            match touched {
                Some(r) => app.satellite_changed(r),
                None => app.warn(t("The shapes lie outside the satellite image")),
            }
        }) as Finish)
    });
}

/// Over the whole map, or over the shapes chosen as for fills.
fn area_row(app: &mut App, ui: &mut egui::Ui, whole: bool, salt: &str) -> bool {
    let mut whole = whole;
    row(ui, &t("Over"), |ui| {
        crate::theme::segmented(ui, &mut whole, &[
            (true, t("Whole map"), String::new()),
            (false, t("Shapes"), String::new()),
        ]);
    });
    if !whole {
        shapes_row(app, ui, salt);
    }
    whole
}

/// The settings of a satellite made from the surface mask, and the button that makes it.
fn generate_section(app: &mut App, ui: &mut egui::Ui) {
    let pal = crate::theme::pal();
    let style_badge = styles().into_iter().find(|s| s.0 == app.sat.gen.style).map(|s| s.1).unwrap_or_default();
    crate::theme::section_badge(ui, &crate::icons::with(crate::icons::MAGIC_WAND, &t("Satellite from the mask")), false, Some((&style_badge, pal.text_dim)), |ui| {
        app.sat.gen_whole = area_row(app, ui, app.sat.gen_whole, "gen_shapes");
        if !app.sat.gen_whole {
            edge_fields(ui, &mut app.sat.gen.edge);
        }
        gen_fields(ui, &mut app.sat.gen);
        surface_colours(app, ui);
        let has = app.doc.as_ref().is_some_and(|d| d.world.satellite.is_some());
        if !has {
            crate::theme::slider_field(ui, &t("Metres a pixel"), crate::theme::ValueField::new(&mut app.sat.gen_mpp, 0.25..=4.0).logarithmic(true)).on_hover_text(t("The project has no satellite image yet: a new one is made at this resolution."));
        }
        ui.add_space(4.0);
        let w = ui.available_width();
        let btn = egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::MAGIC_WAND, &t("Make the satellite"))).color(pal.on_accent))
            .fill(pal.accent)
            .stroke(egui::Stroke::NONE)
            .min_size(egui::vec2(w, 24.0));
        if ui.add(btn)
            .on_hover_text(t("Paints the satellite image from the surfaces of the mask, in their colours or with their textures, with soft edges between them and the shading of the hills. It is a modifier, so it can be hidden, blended or deleted."))
            .clicked()
        {
            generate_from_mask(app);
        }
    });
}

/// The looks a satellite made from surfaces can have: style, name and what it does.
pub(crate) fn styles() -> [(SatGenStyle, String, String); 5] {
            [
                (SatGenStyle::Colours, t("Colours"), t("The colour of each surface with the light and dark pattern of its texture.")),
                (SatGenStyle::Textures, t("Textures"), t("The textures of the surfaces themselves, toned to their colours and grown into each other at the edges. Looks the most like a photo.")),
                (SatGenStyle::Chernarus, t("Chernarus"), t("Looks like the satellite image of Chernarus: dark forests with the grain of their crowns, and meadows. Put the Fields generator on polygons to add farm fields. Small pieces of that image are read from the work drive.")),
                (SatGenStyle::Livonia, t("Livonia"), t("Looks like the satellite image of Livonia: greener meadows, pale stubble and dense forests. Small pieces of that image are read from the work drive.")),
                (SatGenStyle::Sakhal, t("Sakhal"), t("Looks like the satellite image of Sakhal: brown tundra, snow and trees that stand apart. Small pieces of that image are read from the work drive.")),
            ]
}

/// How a satellite made on shapes fades into the image round them, with the names of the
/// border of the Biomes generator.
pub(crate) fn edge_fields(ui: &mut egui::Ui, e: &mut dz_core::satgen::SoftEdge) {
    crate::theme::slider_field(ui, &t("Width of the border m"), crate::theme::ValueField::new(&mut e.width_m, 0.0..=600.0)).on_hover_text(t("How wide the band is in which the new satellite fades into the image round the shapes."));
    crate::theme::slider_field(ui, &t("Ragged border m"), crate::theme::ValueField::new(&mut e.ragged_m, 0.0..=300.0)).on_hover_text(t("How far the image round the shapes reaches into the new satellite in uneven tongues."));
}

/// The settings of a satellite made from surfaces, for the Satellite tool and the biome generator.
pub(crate) fn gen_fields(ui: &mut egui::Ui, g: &mut dz_core::satgen::SatGenSettings) {
        row(ui, &t("Paint with"), |ui| {
            // A list: the names of all the styles do not fit next to each other in the panel.
            let styles = styles();
            let mut style = g.style;
            let now = styles.iter().find(|s| s.0 == style).map(|s| s.1.as_str()).unwrap_or_default();
            egui::ComboBox::from_id_salt("satgen_style").selected_text(now).show_ui(ui, |ui| {
                for (s, name, hint) in &styles { ui.selectable_value(&mut style, *s, name).on_hover_text(hint); }
            });
            if style != g.style { g.set_style(style); }
        });
        if g.style == SatGenStyle::Textures {
            crate::theme::slider_field(ui, &t("Colour of the texture"), crate::theme::ValueField::new(&mut g.texture_colour, 0.0..=1.0)).on_hover_text(t("0 keeps the colour chosen for each surface, 1 takes the colour of its texture. The textures of the game are dark and brown, so a little is enough."));
        }
        if !g.style.is_map() {
            crate::theme::slider_field(ui, &t("Texture size m"), crate::theme::ValueField::new(&mut g.texture_m, 1.0..=64.0).logarithmic(true)).on_hover_text(t("Metres one repeat of a surface texture covers."));
        }
        crate::theme::slider_field(ui, &t("Texture pattern"), crate::theme::ValueField::new(&mut g.detail, 0.0..=1.0)).on_hover_text(t("How much of the light and dark pattern of the surface texture shows."));
        crate::theme::slider_field(ui, &t("Edge between surfaces m"), crate::theme::ValueField::new(&mut g.blend_m, 0.0..=20.0)).on_hover_text(t("Width of the ragged, soft edge where one surface meets another."));
        crate::theme::slider_field(ui, &t("Patches"), crate::theme::ValueField::new(&mut g.variation, 0.0..=0.6)).on_hover_text(t("Larger areas a little lighter or darker, as real ground is."));
        crate::theme::slider_field(ui, &t("Patch size m"), crate::theme::ValueField::new(&mut g.variation_m, 10.0..=1000.0).logarithmic(true));
        crate::theme::slider_field(ui, &t("Hill shading"), crate::theme::ValueField::new(&mut g.hillshade, 0.0..=1.0));
        crate::theme::slider_field(ui, &t("Sun from"), crate::theme::ValueField::new(&mut g.sun_deg, 0.0..=360.0).suffix("°")).on_hover_text(t("Where the sun stands that shades the hills: 0 north, 90 east."));
        ui.horizontal(|ui| {
            crate::theme::check(ui, &mut g.water, t("Water under the sea level"));
            if g.water { ui.color_edit_button_srgb(&mut g.water_colour); }
        });
        row(ui, &t("Seed"), |ui| { ui.add(egui::DragValue::new(&mut g.seed)); });
}

/// The colour of each surface from above, which the satellite is painted in.
fn surface_colours(app: &mut App, ui: &mut egui::Ui) {
    let Some(d) = app.doc.as_ref() else { return };
    let names: Vec<String> = d.world.layers.iter().map(|l| l.name.clone()).collect();
    sync_colours(app);
    crate::theme::fold(ui, "surface_colours", &t("Colours of the surfaces"), false, false, |ui| {
        ui.weak(t("The game takes the colour of the ground from the satellite image and only the pattern from the surface texture, so each surface is given its colour here."));
        for (i, n) in names.iter().enumerate() {
            row(ui, n, |ui| {
                // A colour not chosen yet is the one of the style.
                let mut c = dz_core::satgen::style_colour(app.sat.gen.style, n, app.sat.gen_colours[i]);
                if ui.color_edit_button_srgb(&mut c).changed() { app.sat.gen_colours[i] = c; }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(t("Guess from the names")).clicked() {
                app.sat.gen_colours = names.iter().map(|n| dz_core::satgen::ground_colour(n)).collect();
            }
            let has = app.doc.as_ref().is_some_and(|d| d.world.satellite.is_some());
            if has && ui.small_button(t("Take from the satellite")).on_hover_text(t("Each surface takes the average colour the satellite image has where the mask holds it.")).clicked() {
                if let Some(d) = app.doc.as_ref() {
                    for (i, c) in dz_core::satgen::colours_from_satellite(&d.world, 512).into_iter().enumerate() {
                        if let (Some(c), Some(to)) = (c, app.sat.gen_colours.get_mut(i)) { *to = c; }
                    }
                }
            }
        });
    });
}

/// One colour for each surface layer: those known kept, new layers guessed from their names.
fn sync_colours(app: &mut App) {
    let Some(d) = app.doc.as_ref() else { return };
    let layers = &d.world.layers;
    if app.sat.gen_colours.len() > layers.len() {
        app.sat.gen_colours.truncate(layers.len());
    }
    for l in &layers[app.sat.gen_colours.len()..] {
        app.sat.gen_colours.push(dz_core::satgen::ground_colour(&l.name));
    }
}

/// Makes a satellite modifier from the mask, in the background, as one step to undo. A project
/// without a satellite image gets one first.
pub fn generate_from_mask(app: &mut App) {
    app.ensure_mod_layers();
    let colours = layer_colours(app);
    let Some((width, height)) = image_size(app) else { return };
    let Some(d) = app.doc.as_ref() else { return };
    let w = &d.world;
    let cover = if app.sat.gen_whole {
        None
    } else {
        let Some((polygons, lines, _, _, _)) = chosen_shapes_in(app, width, height) else { return };
        if polygons.is_empty() && lines.is_empty() {
            app.warn(t("Select polygons or lines in the Shapes tool, or choose a shape layer"));
            return;
        }
        Some((polygons, lines))
    };
    let lite = w.lite();
    let (root, settings) = (app.settings.tools.work_drive.clone(), app.sat.gen.clone());
    let mpp = w.meta.size_m() / width as f32;
    let label = t("Satellite from the mask");
    app.spawn(label.clone(), move |job| {
        job.stage("Reading the surface textures");
        let (looks, missing) = dz_core::satgen::read_looks(&root, &lite.layers, &colours, &settings, mpp);
        job.stage("Painting the satellite");
        let cover = cover.map(|(polygons, lines)| dz_core::satgen::cover_tiles(&dz_core::satmod::shape_pixels(&polygons, &lines, 0.0, 1.0, width, height)));
        let mut tiles = dz_core::satgen::from_mask(&lite, &looks, &settings, width, height, cover.as_ref(), job);
        if cover.is_some() {
            dz_core::satgen::soften_edges(&mut tiles, width, height, mpp, settings.edge, settings.seed);
        }
        job.check()?;
        Ok(Box::new(move |app: &mut App| {
            let Some(d) = app.doc.as_ref() else { return };
            if tiles.is_empty() {
                app.warn(t("The shapes lie outside the satellite image"));
                return;
            }
            let n = d.world.sat.modifiers.iter().filter(|m| m.kind == SatKind::Generated).count() + 1;
            store_tiles(app, None, &label, tf("Satellite from the mask {0}", &[&n.to_string()]), tiles, (width, height));
            if missing > 0 { app.warn(missing_textures(missing)); }
        }) as Finish)
    });
}

/// The colour each surface layer is painted in on a satellite.
pub(crate) fn layer_colours(app: &mut App) -> Vec<[u8; 3]> {
    sync_colours(app);
    app.sat.gen_colours.clone()
}

/// Pixels of the satellite image of the project, or of the one made when it has none.
pub(crate) fn image_size(app: &App) -> Option<(usize, usize)> {
    let w = &app.doc.as_ref()?.world;
    Some(match &w.satellite {
        Some(s) => (s.width, s.height),
        None => {
            let side = ((w.meta.size_m() / app.sat.gen_mpp.max(0.05)).round() as usize).clamp(64, 32768);
            (side, side)
        }
    })
}

/// Said when surfaces were painted without their textures.
pub(crate) fn missing_textures(n: usize) -> String {
    tf("The textures of {0} surfaces could not be read from the work drive: they are painted in plain colours", &[&n.to_string()])
}

/// Puts painted tiles into the satellite as a modifier, in place of what the modifier `known`
/// held when it is still there. A project without an image gets one of `size` first. One step to
/// undo; returns the modifier.
pub(crate) fn store_tiles(app: &mut App, known: Option<u32>, label: &str, name: String, tiles: HashMap<dz_core::satmod::Key, dz_core::satmod::Tile>, size: (usize, usize)) -> Option<u32> {
    let created = make_image(app, size);
    let d = app.doc.as_mut()?;
    let before = d.world.sat.modifiers.clone();
    let id = known.filter(|k| d.world.sat.position(*k).is_some()).unwrap_or_else(|| d.world.sat.add(SatKind::Generated, name));
    let touched = d.world.sat_replace_tiles(id, tiles);
    d.history.push(label, Change::Satellite(before));
    app.sat.active = Some(id);
    if let Some(r) = touched { app.satellite_changed(r); }
    if created { app.info(tf("A satellite image of {0} × {1} pixels was made for the project", &[&size.0.to_string(), &size.1.to_string()])); }
    Some(id)
}

/// Gives the project a plain satellite image when it has none. True when it did.
fn make_image(app: &mut App, size: (usize, usize)) -> bool {
    let Some(d) = app.doc.as_mut().filter(|d| d.world.satellite.is_none()) else { return false };
    d.world.satellite = Some(RgbImage::new(size.0, size.1, [110, 110, 100]));
    d.dirty.satellite = true;
    app.renderer.lock().unwrap().set_satellite(d.world.satellite.as_ref());
    true
}

/// [`make_image`] with the size set in the Satellite tool, for what is painted before the rest.
pub(crate) fn ensure_image(app: &mut App) {
    if app.ground_locked() { return; }
    if let Some(size) = image_size(app) { make_image(app, size); }
}

/// Takes a satellite modifier away, as one step to undo; false when it is gone already.
pub(crate) fn remove_tiles(app: &mut App, id: u32, label: &str) -> bool {
    let Some(d) = app.doc.as_mut().filter(|d| d.world.sat.position(id).is_some()) else { return false };
    let before = d.world.sat.modifiers.clone();
    let touched = d.world.sat_remove(id);
    d.history.push(label, Change::Satellite(before));
    if app.sat.active == Some(id) { app.sat.active = None; }
    if let Some(r) = touched { app.satellite_changed(r); }
    true
}

/// Side of the copy of the satellite the preview of its classes is made from.
const CLASS_PREVIEW: usize = 320;

/// What the settings of surfaces read from a satellite keep between frames: the preview of
/// the classes and how much of the picture each one takes.
pub struct ClassifyView {
    preview: Option<(egui::TextureHandle, u64)>,
    share: [f32; dz_core::satgen::MAX_PICKED],
    /// How many colours "Find colours" looks for.
    find: usize,
    /// The preview of picked colours shows the picture itself, to pick from.
    picture: bool,
    /// Expanded square preview vs compact 145px preview.
    big_preview: bool,
}

impl Default for ClassifyView {
    fn default() -> Self {
        Self { preview: None, share: [0.0; dz_core::satgen::MAX_PICKED], find: 4, picture: false, big_preview: false }
    }
}

/// The settings of surfaces read from a satellite picture: the way the colours are sorted,
/// its settings, a preview of the classes made from `small` (a small copy of the picture,
/// whose `revision` changes with it) and the surface of each class among `layers`. Used by the
/// Satellite tool and by a new project of a real place.
pub fn classify_fields(ui: &mut egui::Ui, c: &mut dz_core::satgen::SatClassify, small: &RgbImage, revision: u64, layers: &[dz_core::world::SurfaceLayer], pictures: &[Option<egui::TextureId>], view: &mut ClassifyView, salt: &str) {
    use dz_core::satgen::{ClassifyMode, PickedColour, SatClassify, MAX_PICKED};
    let pal = crate::theme::pal();
    let mut mode = c.mode;
    let changed = crate::theme::segmented(ui, &mut mode, &[
        (ClassifyMode::Colours, t("Groups"), t("Pushes the image to eight strong colours. Good for pictures made of flat colours.")),
        (ClassifyMode::Natural, t("Natural"), t("Tells forest, grass, fields, soil, rock and roads apart in a real satellite photo.")),
        (ClassifyMode::Picked, t("Picked"), t("Your own list of colours: each pixel takes the nearest one.")),
    ]);
    if changed {
        *c = match mode {
            ClassifyMode::Colours => SatClassify::default(),
            ClassifyMode::Natural => SatClassify::natural(layers),
            ClassifyMode::Picked => SatClassify::picked(small, view.find, layers),
        };
    }
    if c.mode != ClassifyMode::Picked {
        let legacy = c.adjust.legacy;
        ui.columns(2, |cols| {
            cols[0].add(bc_slider(&mut c.adjust.brightness, legacy, 150.0).inline_label(t("Brightness")));
            cols[1].add(bc_slider(&mut c.adjust.contrast, legacy, 100.0).inline_label(t("Contrast")));
        });
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let right_w = if c.mode == ClassifyMode::Colours {
            68.0
        } else if c.mode == ClassifyMode::Picked {
            110.0
        } else {
            0.0
        };
        let smooth_w = (ui.available_width() - if right_w > 0.0 { right_w + 6.0 } else { 0.0 }).max(80.0);
        ui.allocate_ui(egui::vec2(smooth_w, 23.0), |ui| {
            ui.add(crate::theme::ValueField::new(&mut c.smooth, 0..=6).suffix(" px").inline_label(t("Smoothing")))
                .on_hover_text(t("Takes away specks: each pixel of the mask takes the colour most pixels round it have."));
        });
        if c.mode == ClassifyMode::Colours {
            let icon = c.adjust.legacy.then_some(crate::icons::CHECK);
            if crate::theme::pill_toggle(ui, c.adjust.legacy, icon, &t("Legacy"), egui::vec2(right_w, 23.0))
                .on_hover_text(t("Uses Photoshop's legacy brightness and contrast, which pushes colours strongly apart."))
                .clicked()
            {
                c.adjust.legacy = !c.adjust.legacy;
            }
        } else if c.mode == ClassifyMode::Picked {
            if ui.add(egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::MAGIC_WAND, &t("Find"))).size(11.5)).min_size(egui::vec2(64.0, 23.0)))
                .on_hover_text(t("Finds this many colours that stand for the picture best, each with the surface of the nearest colour."))
                .clicked()
            {
                *c = SatClassify { smooth: c.smooth, ..SatClassify::picked(small, view.find, layers) };
            }
            ui.add_sized([40.0, 23.0], crate::theme::ValueField::new(&mut view.find, 2..=MAX_PICKED));
        }
    });
    let (pw, ph) = (small.width.max(1), small.height.max(1));
    let picture = c.mode == ClassifyMode::Picked && view.picture;
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(&(&c.adjust, c.smooth, c.mode, &c.picked, picture)).unwrap_or_default().hash(&mut h);
        (revision, pw, ph).hash(&mut h);
        h.finish()
    };
    if view.preview.as_ref().map(|p| p.1) != Some(key) && small.data.len() == pw * ph * 3 {
        let cls = c.classes(small, pw, ph);
        let cls = dz_core::satgen::smooth_classes(&cls, pw, ph, c.smooth.min(2));
        let mut share = [0.0f32; MAX_PICKED];
        let mut rgba = Vec::with_capacity(cls.len() * 4);
        for (i, k) in cls.iter().enumerate() {
            share[(*k as usize).min(MAX_PICKED - 1)] += 1.0 / cls.len() as f32;
            let col = if picture { [small.data[i * 3], small.data[i * 3 + 1], small.data[i * 3 + 2]] } else { c.colour(*k as usize) };
            rgba.extend([col[0], col[1], col[2], 255]);
        }
        view.share = share;
        let image = egui::ColorImage::from_rgba_unmultiplied([pw, ph], &rgba);
        view.preview = Some((ui.ctx().load_texture(format!("sat_classes_{salt}"), image, egui::TextureOptions::NEAREST), key));
    }
    if let Some((tex, _)) = &view.preview {
        let full_w = ui.available_width().clamp(160.0, 320.0);
        let full_h = full_w * ph as f32 / pw as f32;
        let size = if view.big_preview { egui::vec2(full_w, full_h) } else { egui::vec2(full_w, full_h.min(145.0)) };
        let picking = c.mode == ClassifyMode::Picked && c.picked.len() < MAX_PICKED;
        let (rect, r) = ui.allocate_exact_size(size, if picking { egui::Sense::click() } else { egui::Sense::hover() });
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            p.image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            p.rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
        }
        let exp_rect = egui::Rect::from_min_size(egui::pos2(rect.right() - 26.0, rect.top() + 4.0), egui::vec2(22.0, 22.0));
        let exp_resp = ui.interact(exp_rect, ui.id().with(("sat_exp", salt)), egui::Sense::click()).on_hover_text(t("Resize preview"));
        ui.painter().rect_filled(exp_rect, 3.0, egui::Color32::from_black_alpha(if exp_resp.hovered() { 210 } else { 165 }));
        let exp_ic = if view.big_preview { crate::icons::ARROWS_IN_SIMPLE } else { crate::icons::ARROWS_OUT_SIMPLE };
        ui.painter().text(exp_rect.center(), egui::Align2::CENTER_CENTER, exp_ic, egui::FontId::proportional(12.0), egui::Color32::WHITE);
        if exp_resp.clicked() { view.big_preview = !view.big_preview; }

        let mut overlay_clicked = exp_resp.clicked();
        if c.mode == ClassifyMode::Picked {
            let pic_lbl = if view.picture { t("Picture") } else { t("Classes") };
            let pic_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + 4.0, rect.top() + 4.0), egui::vec2(62.0, 20.0));
            let pic_resp = ui.interact(pic_rect, ui.id().with(("sat_pic", salt)), egui::Sense::click()).on_hover_text(t("Shows the satellite instead of the colours, to pick from."));
            ui.painter().rect_filled(pic_rect, 3.0, egui::Color32::from_black_alpha(if pic_resp.hovered() { 210 } else { 165 }));
            ui.painter().text(pic_rect.center(), egui::Align2::CENTER_CENTER, pic_lbl, egui::FontId::proportional(10.5), egui::Color32::WHITE);
            if pic_resp.clicked() { view.picture = !view.picture; overlay_clicked = true; }
        }
        if picking && !overlay_clicked {
            let r = r.on_hover_cursor(egui::CursorIcon::Crosshair).on_hover_text(t("Click to add the colour of this place"));
            if let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) {
                let at = |v: f32, lo: f32, len: f32, n: usize| (((v - lo) / len * n as f32) as i64).clamp(0, n as i64 - 1);
                let (x, y) = (at(p.x, r.rect.left(), size.x, pw), at(p.y, r.rect.top(), size.y, ph));
                let mut sum = [0u32; 4];
                for dy in -1..=1i64 {
                    for dx in -1..=1i64 {
                        let (xx, yy) = ((x + dx).clamp(0, pw as i64 - 1) as usize, (y + dy).clamp(0, ph as i64 - 1) as usize);
                        let q = (yy * pw + xx) * 3;
                        for k in 0..3 { sum[k] += small.data[q + k] as u32; }
                        sum[3] += 1;
                    }
                }
                let colour = [(sum[0] / sum[3]) as u8, (sum[1] / sum[3]) as u8, (sum[2] / sum[3]) as u8];
                c.picked.push(PickedColour { colour, surface: dz_core::satgen::guess_surface(small, colour, layers) });
            }
        }
    }
    let names: Vec<String> = layers.iter().map(|l| l.name.clone()).collect();
    let leave = t("Leave as it is");
    let mut remove = None;
    for k in 0..c.count() {
        let picked = c.mode == ClassifyMode::Picked;
        if !picked && view.share[k] < 0.001 && c.surface(k).is_none() {
            continue;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let left_w = 94.0;
            ui.allocate_ui_with_layout(egui::vec2(left_w, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if picked {
                    ui.color_edit_button_srgb(&mut c.picked[k].colour);
                } else {
                    let col = c.colour(k);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgb(col[0], col[1], col[2]));
                    ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(1.0_f32, pal.border), egui::StrokeKind::Inside);
                    ui.add(egui::Label::new(egui::RichText::new(t(c.names()[k])).size(11.5)).truncate());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{:.0}%", view.share[k] * 100.0)).font(egui::FontId::monospace(10.5)).color(pal.text_dim));
                });
            });
            let width = (ui.available_width() - if picked { 24.0 } else { 0.0 }).max(60.0);
            let target = if picked { &mut c.picked[k].surface } else { &mut c.surfaces[k] };
            crate::theme::surface_pick(ui, ("sat_class", salt, k), target, Some((None, leave.clone())), &names, pictures, |i, _| Some(i), width);
            if picked && ui.add(egui::Button::new(crate::icons::X).frame(false).min_size(egui::vec2(18.0, 20.0))).on_hover_text(t("Remove the colour")).clicked() {
                remove = Some(k);
            }
        });
    }
    if let Some(k) = remove {
        c.picked.remove(k);
    }
    if c.mode == ClassifyMode::Picked && c.picked.len() < MAX_PICKED && ui.button(crate::icons::with(crate::icons::PLUS, &t("Add colour"))).clicked() {
        c.picked.push(PickedColour { colour: [128, 128, 128], surface: None });
    }
}

/// The settings of surfaces read from the satellite, with a preview of its colour classes.
pub fn classify_section(app: &mut App, ui: &mut egui::Ui) {
    let pal = crate::theme::pal();
    let mode_badge = match app.sat.classify.mode {
        dz_core::satgen::ClassifyMode::Colours => t("Groups"),
        dz_core::satgen::ClassifyMode::Natural => t("Natural"),
        dz_core::satgen::ClassifyMode::Picked => t("Picked"),
    };
    crate::theme::section_badge(ui, &crate::icons::with(crate::icons::PALETTE, &t("Surfaces from the satellite")), false, Some((&mode_badge, pal.text_dim)), |ui| {
        let Some(sat) = app.doc.as_ref().and_then(|d| d.world.satellite.as_ref()) else {
            crate::theme::card(ui, pal.warn.gamma_multiply(0.75), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(pal.warn, crate::icons::WARNING);
                    ui.colored_label(pal.warn, t("The project has no satellite image"));
                });
            });
            return;
        };
        if app.sat.class_small.as_ref().map(|s| s.0) != Some(app.sat.revision) {
            app.sat.class_small = Some((app.sat.revision, Arc::new(sat.resized(CLASS_PREVIEW, CLASS_PREVIEW))));
        }
        let small = app.sat.class_small.as_ref().map(|s| s.1.clone()).expect("made above");
        let layers = app.doc.as_ref().map(|d| d.world.layers.clone()).unwrap_or_default();
        let pics: Vec<_> = app.layer_thumbs.iter().map(|t| t.as_ref().map(|t| t.id())).collect();
        classify_fields(ui, &mut app.sat.classify, &small, app.sat.revision, &layers, &pics, &mut app.sat.class_view, "tool");
        ui.add_space(4.0);
        if !app.sat.classify_whole {
            shapes_row(app, ui, "classify_shapes");
        }
        let mut paint_now = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            crate::theme::segmented(ui, &mut app.sat.classify_whole, &[
                (true, t("Whole map"), String::new()),
                (false, t("Shapes"), String::new()),
            ]);
            let w = ui.available_width().max(64.0);
            let btn = egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::PALETTE, &t("Paint"))).size(11.5).color(pal.on_accent))
                .fill(pal.accent)
                .stroke(egui::Stroke::NONE)
                .min_size(egui::vec2(w, 24.0));
            if ui.add(btn).on_hover_text(t("Paint the surfaces")).clicked() {
                paint_now = true;
            }
        });
        if paint_now {
            classify_to_mask(app);
        }
    });
}

/// Paints the surfaces the colours of the satellite stand for into a mask modifier.
pub fn classify_to_mask(app: &mut App) {
    app.ensure_mod_layers();
    let Some(d) = app.doc.as_ref() else { return };
    let w = &d.world;
    let Some(sat) = &w.satellite else {
        app.warn(t("The project has no satellite image"));
        return;
    };
    if (0..app.sat.classify.count()).all(|k| app.sat.classify.surface(k).is_none()) {
        app.warn(t("Choose a surface for at least one colour"));
        return;
    }
    let area = if app.sat.classify_whole {
        None
    } else {
        let shapes: Vec<dz_core::shapes::MapShape> = chosen_map_shapes(app).into_iter().filter(|s| s.kind == dz_core::shapes::ShapeKind::Polygon).cloned().collect();
        if shapes.is_empty() {
            app.warn(t("Select polygons in the Shapes tool, or choose a shape layer"));
            return;
        }
        Some(dz_core::shapes::PolygonIndex::new(&dz_core::shapes::ShapeLayer { name: String::new(), visible: true, shapes }))
    };
    let (mw, mh) = (w.mask.width, w.mask.height);
    // The image at the size of the mask, each pixel the average of those under it.
    let small = if sat.width == mw && sat.height == mh { sat.clone() } else { sat.resized(mw, mh) };
    let lite = w.lite();
    let settings = app.sat.classify.clone();
    let label = t("Surfaces from the satellite");
    app.spawn(label.clone(), move |job| {
        job.stage("Sorting the colours of the satellite");
        let cls = settings.classes(&small, mw, mh);
        let cls = dz_core::satgen::smooth_classes(&cls, mw, mh, settings.smooth);
        let test = area.as_ref().map(|a| move |x: f32, z: f32| a.contains(x, z));
        let data = dz_core::satgen::mask_from_classes(&lite, &cls, &settings, test.as_ref().map(|f| f as &(dyn Fn(f32, f32) -> bool + Sync)));
        Ok(Box::new(move |app: &mut App| {
            let Some(d) = app.doc.as_ref() else { return };
            if d.world.mask.data.len() != data.len() { return; }
            let tiles = dz_core::maskmod::diff_tiles(&d.world.mask.data, &data, mw, mh, |_, _| false);
            if tiles.is_empty() {
                app.warn(t("The surfaces are the same as the mask already has"));
                return;
            }
            let n = d.world.mask_mods.modifiers.iter().filter(|m| m.kind == dz_core::maskmod::MaskKind::Satellite).count() + 1;
            crate::maskmods::store(app, None, dz_core::maskmod::MaskKind::Satellite, tf("Surfaces from the satellite {0}", &[&n.to_string()]), tiles);
            app.info(label);
        }) as Finish)
    });
}

pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    let pal = crate::theme::pal();
    egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 6 }).show(ui, |ui| {
        let before = app.sat.brush;
        egui::Frame::new()
            .fill(pal.plate)
            .stroke(egui::Stroke::new(1.0_f32, pal.border))
            .corner_radius(4)
            .inner_margin(egui::Margin::same(2))
            .show(ui, |ui| {
                ui.columns(3, |cols| {
                    for (idx, (mode, label, tip)) in [
                        (SatBrush::Clone, t("Clone"), "Copies another part of the image, or of a picture, onto the map."),
                        (SatBrush::Adjust, t("Adjust"), "Makes the image lighter or darker, or changes its colours, where you paint."),
                        (SatBrush::Colour, t("Colour"), "Paints a colour, plain or as a tint that keeps the pattern of the image."),
                    ].into_iter().enumerate() {
                        let on = app.sat.brush == mode;
                        let btn = egui::Button::new(egui::RichText::new(label).size(11.5).color(if on { pal.on_accent } else { pal.text }))
                            .fill(if on { pal.accent } else { egui::Color32::TRANSPARENT })
                            .stroke(egui::Stroke::NONE)
                            .min_size(egui::vec2(cols[idx].available_width(), 22.0));
                        if cols[idx].add(btn).on_hover_text(t(tip)).clicked() {
                            app.sat.brush = mode;
                        }
                    }
                });
            });
        if before != app.sat.brush { app.sat.active = None; }
        ui.add_space(4.0);

        if app.sat.brush != SatBrush::Clone {
            if app.sat.brush == SatBrush::Adjust { adjust_panel(app, ui); } else { colour_panel(app, ui); }
            ui.add_space(2.0);
            brush_rows(app, ui, app.sat.brush.kind());
            fill_section(app, ui);
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let before = app.sat.from_file;
                crate::theme::segmented(ui, &mut app.sat.from_file, &[(false, t("Satellite"), String::new()), (true, t("Picture"), String::new())]);
                if before != app.sat.from_file {
                    app.sat.source = None;
                    app.sat.anchor = None;
                    app.sat.view_scale = 0.0;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if !app.sat.from_file && ui.small_button(t("At cam")).on_hover_text(t("At the camera")).clicked() {
                        if let Some((p, _)) = pixel_of(app, app.camera.pos[0], app.camera.pos[2]) {
                            app.sat.view_center = p;
                            app.sat.view_scale = app.sat.view_scale.min(1.0).max(0.25);
                        }
                    }
                    if ui.small_button(t("Whole")).on_hover_text(t("Whole picture")).clicked() {
                        app.sat.view_scale = 0.0;
                    }
                });
            });
            if app.sat.from_file {
                ui.horizontal(|ui| {
                    if ui.button(t("Load picture…")).clicked() {
                        if let Some(f) = rfd::FileDialog::new().add_filter("Image", &["png", "bmp", "tga", "jpg", "jpeg", "tif"]).pick_file() {
                            match RgbImage::load(&f) {
                                Ok(img) => {
                                    app.sat.file = Some((f, Arc::new(img)));
                                    app.sat.source = None;
                                    app.sat.anchor = None;
                                    app.sat.view_scale = 0.0;
                                }
                                Err(e) => app.warn(format!("{e:#}")),
                            }
                        }
                    }
                    if let Some((path, img)) = &app.sat.file {
                        ui.weak(format!("{}  {} × {}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), img.width, img.height));
                    }
                });
            }
            preview(app, ui);
            ui.add_space(2.0);
            brush_size_rows(app, ui);
            ui.columns(2, |cols| {
                cols[0].add(crate::theme::ValueField::new(&mut app.sat.turn, -180.0..=180.0).suffix("°").inline_label(t("Turn")))
                    .on_hover_text(t("Turns what is copied about the source point, to lay fields or rows another way."));
                cols[1].add(crate::theme::ValueField::new(&mut app.sat.scale, 0.25..=4.0).logarithmic(true).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).inline_label(t("Size of the copy")))
                    .on_hover_text(t("How large the copy comes out against the source: to fit a picture of another resolution, or to make fields larger or smaller."));
            });
            if (app.sat.turn != 0.0 || app.sat.scale != 1.0) && ui.small_button(t("Straight and at full size")).clicked() {
                app.sat.turn = 0.0;
                app.sat.scale = 1.0;
            }
            crate::theme::check_row(ui, &mut app.sat.aligned, t("Aligned")).on_hover_text(t("The source keeps its distance from the brush from one stroke to the next. Off: every stroke starts copying from the source point again."));
            crate::theme::check_row(ui, &mut app.sat.match_colour, t("Match the colour")).on_hover_text(t("The copy takes on the average colour of where it is painted, so a patch from elsewhere blends in. The pattern of the source stays."));
            strokes_go_to(app, ui, SatKind::Clone);
        }
    });

    correction_section(app, ui);
    generate_section(app, ui);

    let selected = app.selection.len();
    let bake_badge = if app.sat.bake_selection { tf("Sel ({0})", &[&selected.to_string()]) } else { t("Whole map") };
    crate::theme::section_badge(ui, &crate::icons::with(crate::icons::STAMP, &t("Bake objects")), false, Some((&bake_badge, pal.text_dim)), |ui| {
        crate::theme::check_row(ui, &mut app.sat.bake_selection, tf("Only the selected objects ({0})", &[&selected.to_string()]));
        crate::theme::check_row(ui, &mut app.sat.bake_plants, t("Trees and bushes too"));
        crate::theme::check_row(ui, &mut app.sat.bake_roads, t("Road parts too")).on_hover_text(t("Paints the asphalt and verges of the road models into the image, as they look from above."));
        crate::theme::check_row(ui, &mut app.sat.bake_water, t("Water parts too")).on_hover_text(t("Paints river and pond parts into the image, their water in the colour of water."));
        crate::theme::check_row(ui, &mut app.sat.bake_decals, t("Decals too")).on_hover_text(t("Paints road damage, manholes, crossings and the marks under wrecks into the image, with their see-through parts, over the roads under them."));
        crate::skip_lists::list_ui(app, ui, crate::skip_lists::SkipList::Bake);
        crate::theme::check_row(ui, &mut app.sat.bake_above_ground, t("Only what is above the ground")).on_hover_text(t("Leaves out the parts of an object sunk into the terrain, so a pier half in the ground shows only its part above it."));
        // The slider sets the blending of the next bake, and of the baked modifier chosen in the outliner.
        let chosen = app.doc.as_ref().and_then(|d| app.sat.active.and_then(|id| d.world.sat.modifiers.iter().find(|m| m.id == id && m.kind == SatKind::Bake)).map(|m| (m.id, m.name.clone(), 1.0 - m.opacity as f32 / 255.0)));
        if let Some((_, _, blend)) = &chosen {
            if !ui.ctx().is_using_pointer() {
                app.sat.bake_blend = *blend;
            }
        }
        let mut changed = None;
        let resp = crate::theme::slider_field(ui, &t("Blending"), crate::theme::ValueField::new(&mut app.sat.bake_blend, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
            .on_hover_text(t("How far the baked objects fade into the satellite image under them."));
        if resp.changed() {
            changed = Some(resp.drag_started() || !resp.dragged());
        }
        if let (Some(first), Some((id, _, _))) = (changed, &chosen) {
            let opacity = ((1.0 - app.sat.bake_blend) * 255.0).round() as u8;
            let touched = app.doc.as_mut().and_then(|d| {
                // One undo step for a whole drag of the slider.
                if first || !app.sat.blending {
                    d.history.push(t("Satellite modifier"), Change::Satellite(d.world.sat.modifiers.clone()));
                }
                d.world.sat_set_opacity(*id, opacity)
            });
            app.sat.blending = true;
            if let Some(r) = touched {
                app.satellite_changed(r);
            }
        }
        if !ui.ctx().is_using_pointer() {
            app.sat.blending = false;
        }
        if let Some((_, name, _)) = &chosen {
            ui.weak(tf("Changes: {0}", &[name]));
        }
        ui.add_space(4.0);
        let bake_btn = egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::STAMP, &t("Bake"))).color(pal.on_accent))
            .fill(pal.accent)
            .stroke(egui::Stroke::NONE)
            .min_size(egui::vec2(ui.available_width(), 24.0));
        if ui.add(bake_btn)
            .on_hover_text(t("Draws the objects as seen from above into the satellite image, as a modifier that can be hidden or deleted."))
            .clicked()
        {
            bake(app);
        }
    });

    let water_style_name = |s: dz_core::satmod::WaterStyle| t(match s {
        dz_core::satmod::WaterStyle::Natural => "Natural",
        dz_core::satmod::WaterStyle::Coastal => "Coastal",
        dz_core::satmod::WaterStyle::Murky => "Murky",
    });
    let water_badge = water_style_name(app.sat.water_style);
    crate::theme::section_badge(ui, &crate::icons::with(crate::icons::WAVES, &t("Water")), false, Some((&water_badge, pal.text_dim)), |ui| {
        use dz_core::satmod::WaterStyle;
        crate::theme::check_row(ui, &mut app.sat.water_ocean, t("Ocean / sea"))
            .on_hover_text(t("Paints depth-graded water everywhere below sea level."));
        crate::theme::check_row(ui, &mut app.sat.water_parts, t("Rivers and ponds"))
            .on_hover_text(t("Paints placed river, stream and pond models with depth shading."));
        crate::theme::check_row(ui, &mut app.sat.water_above_ground, t("Only what is above the ground"))
            .on_hover_text(t("Leaves out parts of river and pond models that lie under the terrain."));
        crate::theme::check_row(ui, &mut app.sat.water_keep_above, t("Leave out objects above water"))
            .on_hover_text(t("Keeps piers, bridges, rocks, boats and buildings standing above the water untouched."));
        if app.sat.water_ocean {
            crate::theme::check_row(ui, &mut app.sat.water_foam, t("Shoreline foam"));
        }
        row(ui, &t("Water style"), |ui| {
            egui::ComboBox::from_id_salt("sat_water_style")
                .width(ui.available_width())
                .selected_text(water_style_name(app.sat.water_style))
                .show_ui(ui, |ui| {
                    for s in [WaterStyle::Natural, WaterStyle::Coastal, WaterStyle::Murky] {
                        ui.selectable_value(&mut app.sat.water_style, s, water_style_name(s));
                    }
                });
        });
        crate::theme::slider_field(ui, &t("Blending"), crate::theme::ValueField::new(&mut app.sat.water_blend, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
        ui.add_space(4.0);
        let ready = app.sat.water_ocean || app.sat.water_parts;
        let btn = egui::Button::new(egui::RichText::new(crate::icons::with(crate::icons::WAVES, &t("Paint water"))).color(if ready { pal.on_accent } else { pal.text_dim }))
            .fill(if ready { pal.accent } else { pal.well })
            .stroke(egui::Stroke::NONE)
            .min_size(egui::vec2(ui.available_width(), 24.0));
        if ui.add_enabled(ready, btn)
            .on_hover_text(t("Paints realistic ocean, river and pond water into the satellite image as a modifier, with depth shading and ripples."))
            .clicked()
        {
            bake_water_layer(app);
        }
    });

    crate::panels::shortcuts(ui, |ui| {
        crate::panels::brush_hints(app, ui, Some("Erase from the chosen modifier"), false, true, true);
        let pick = app.settings.keys.hold(crate::keys::Hold::Pick).name().to_string();
        match app.sat.brush {
            SatBrush::Clone => crate::panels::key_hints(ui, &[(pick, t("Copy from the point clicked"))]),
            SatBrush::Colour => crate::panels::key_hints(ui, &[(pick, t("Take the colour from the map"))]),
            SatBrush::Adjust => {}
        }
    });
}
