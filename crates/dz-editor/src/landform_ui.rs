//! The Realistic terrain generator in the editor: its panel with the list of steps, a quick
//! preview of the valleys, and running it. The work itself is in [`dz_core::landform`].
use super::*;
use dz_core::climate::Climate;
use dz_core::landform::{self, Guides, Inputs, LandformGen, ReliefSource, SmoothWhere, Step, StepKind};
use dz_core::terrain::Heightmap;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// Cells a side of the grid the preview is worked out on.
const PREVIEW_SIDE: usize = 384;
/// Pixels a side of the picture of the preview.
const PICTURE: usize = 256;

/// What the editor keeps about the Realistic terrain generators.
#[derive(Default)]
pub struct Landform {
    /// By generator: the terrain it started from, with fingerprints of the terrain it made.
    /// Running it again while that terrain is still there starts from the same ground, so
    /// runs do not pile up (a second run would raise the ranges again).
    inputs: HashMap<u64, Started>,
    /// What the preview was made from, and when that was last looked at.
    key: u64,
    looked: Option<Instant>,
    waiting: Option<(Receiver<Option<Preview>>, dz_core::Job)>,
    /// The preview of the generator with this id.
    picture: Option<(u64, egui::TextureHandle)>,
    /// The biomes on the land of that preview, to lay over the map: the generator, a number that
    /// changes with it, and the picture from the south edge up.
    pub biomes: Option<(u64, u64, Vec<u8>)>,
    /// The uplift map of the chosen generator is painted with the mouse.
    pub painting: bool,
    pub brush: UpliftBrush,
    /// The generators as they were when the stroke being painted began, to undo it.
    stroke: Option<Vec<GeneratorInstance>>,
    /// What the uplift map over the terrain was drawn from; 0 for none.
    pub overlay: u64,
}

/// What the background work of the preview gives back.
struct Preview {
    image: egui::ColorImage,
    biomes: Option<Vec<u8>>,
}

/// Pixels a side of [`Landform::biomes`].
pub const BIOMES_SIDE: usize = 512;

/// The brush of the uplift map.
#[derive(Clone, Debug, PartialEq)]
pub struct UpliftBrush {
    /// In metres.
    pub radius: f32,
    /// 0 to 1.
    pub strength: f32,
    /// 0 a hard edge, 1 a soft one.
    pub softness: f32,
    pub shape: dz_core::edit::BrushShape,
    /// Optional custom brush or terrain stamp key (`stamp:...` / `user_stamp:...`).
    pub picture: Option<String>,
}

impl Default for UpliftBrush {
    fn default() -> Self {
        Self { radius: 600.0, strength: 0.5, softness: 0.7, shape: dz_core::edit::BrushShape::Circle, picture: None }
    }
}

struct Started {
    /// Fingerprints of all of the terrain made and of a sample of it.
    made: u64,
    made_sample: u64,
    input: Arc<Heightmap>,
}

/// A fingerprint of every height.
fn fingerprint(data: &[f32]) -> u64 {
    let parts: Vec<u64> = data.par_chunks(1 << 16).map(|c| c.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x0100_0000_01b3))).collect();
    parts.iter().fold(data.len() as u64, |h, p| (h ^ p).wrapping_mul(0x0100_0000_01b3).rotate_left(5))
}

/// A quick fingerprint of some of the heights, to notice a changed terrain.
fn sample_fingerprint(data: &[f32]) -> u64 {
    let step = (data.len() / 8192).max(1);
    data.iter().step_by(step).fold(data.len() as u64, |h, v| (h ^ v.to_bits() as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The terrain a run of generator `id` starts from: the one its last run started from while
/// what it made is still there, otherwise the terrain as it is now.
fn start_terrain(app: &App, id: u64, quick: bool) -> Option<Arc<Heightmap>> {
    let base = &app.doc.as_ref()?.world.base;
    if let Some(s) = app.landform.inputs.get(&id) {
        let same = if quick { s.made_sample == sample_fingerprint(&base.data) } else { s.made == fingerprint(&base.data) };
        if same && s.input.data.len() == base.data.len() {
            return Some(Arc::clone(&s.input));
        }
    }
    None
}

/// The shapes a generator is put on, as one index; `None` on the whole map.
fn area_of(w: &World, target: &GenTarget) -> Option<dz_core::shapes::PolygonIndex> {
    let polygons = target.shapes(w, ShapeKind::Polygon);
    (!polygons.is_empty()).then(|| dz_core::shapes::PolygonIndex::new(&ShapeLayer { name: String::new(), visible: true, shapes: polygons }))
}

// ---------------------------------------------------------------- running it

/// Runs a Realistic terrain generator, then, when it says so, the Biomes generators.
pub(super) fn run(app: &mut App, id: u64) {
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let Some(inst) = w.generators.iter().find(|g| g.id == id) else { return };
    let GeneratorKind::Landform(g) = &inst.kind else { return };
    let mut g = (**g).clone();
    g.climate = g.climate_in(w);
    let area = area_of(w, &inst.target);
    let guides = Guides::of(w, &g);
    let sea = w.meta.sea_level;
    let label = inst.name.clone();
    let biomes: Vec<u64> = w.generators.iter().filter(|b| matches!(b.kind, GeneratorKind::Biomes(_))).map(|b| b.id).collect();
    let input = start_terrain(app, id, false).unwrap_or_else(|| Arc::new(w.base.clone()));
    // The biomes that shape the land, with the project they are laid out in.
    let by_biome = ReliefSource::of(w, &g).map(|s| (s, w.lite_land()));
    let source = g.biomes_source(w).map(|s| s.id);
    app.spawn(label.clone(), move |job| {
        let shaped = by_biome.map(|(s, land)| s.work_out(land, &input, job)).transpose()?;
        let (relief, regions) = shaped.map_or((None, None), |(r, m)| (Some(r), Some(m)));
        let inp = Inputs { sea, area: area.as_ref(), guides: &guides, climate: &g.climate, relief: relief.as_ref() };
        let out = landform::run(&input, &g, &inp, job)?;
        job.check()?;
        let (made, made_sample) = (fingerprint(&out.data), sample_fingerprint(&out.data));
        Ok(Box::new(move |a: &mut App| {
            if let Some(d) = &mut a.doc { d.history.begin_group(); }
            a.apply_heights(&label, out.data);
            // The biomes keep the regions their land was made for, or forget older ones.
            if let Some(d) = &mut a.doc {
                let before = d.world.generators.clone();
                if let Some(GeneratorKind::Biomes(b)) = source.and_then(|s| d.world.generators.iter_mut().find(|g| g.id == s)).map(|g| &mut g.kind) {
                    if b.regions != regions {
                        b.regions = regions;
                        d.history.push(label.clone(), Change::Generators(before));
                    }
                }
                d.history.end_group(label.clone());
            }
            a.landform.inputs.insert(id, Started { made, made_sample, input });
            // The streams, forests and surfaces of the biomes follow the new valleys.
            // Not when the planner does: it runs them after all that lies between.
            if g.rerun_biomes && !super::planner_ui::at_work(a) {
                for b in biomes {
                    a.queue_generator(b);
                }
            }
        }) as Finish)
    });
}

// ---------------------------------------------------------------- painting the uplift

/// The generator whose uplift map is being painted.
pub fn painted(app: &App) -> Option<u64> {
    if !app.landform.painting || app.mode != Mode::Generate { return None; }
    let id = app.selected_generator?;
    app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id).filter(|g| matches!(g.kind, GeneratorKind::Landform(_))).map(|g| g.id)
}

/// The ring of the brush on the ground.
pub fn brush(app: &App, at: [f32; 3]) -> Option<crate::render::BrushView> {
    painted(app)?;
    let b = &app.landform.brush;
    let shape = if b.picture.is_some() { 1 } else { b.shape as i32 };
    Some(crate::render::BrushView { x: at[0], z: at[2], radius: b.radius, falloff: b.softness, color: [1.0, 0.55, 0.2], shape })
}

/// Paints the uplift map where the mouse is held: the left button raises, with Ctrl it takes
/// away. A stroke is one step to undo. True when the input was taken.
pub fn paint_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, hit: Option<[f32; 3]>) -> bool {
    let Some(id) = painted(app) else { return false };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.landform.painting = false;
        return true;
    }
    let (down, erase, dt) = ctx.input(|i| (i.pointer.primary_down(), i.modifiers.ctrl, i.stable_dt.min(0.1)));
    let held = down && (resp.is_pointer_button_down_on() || app.landform.stroke.is_some());
    let b = app.landform.brush.clone();
    let stamp = crate::brushes::resolve_stamp(&app.brushes, &app.stamps, &b.picture);
    let Some(doc) = &mut app.doc else { return true };
    if held {
        let Some(h) = hit else { return true };
        if app.landform.stroke.is_none() { app.landform.stroke = Some(doc.world.generators.clone()); }
        let size = doc.world.meta.size_m().max(1.0);
        if let Some(GeneratorKind::Landform(g)) = doc.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
            let p = g.paint.get_or_insert_with(|| landform::UpliftPaint::new(landform::UpliftPaint::SIDE));
            p.dab_shaped(h[0] / size, h[2] / size, b.radius / size, if erase { 0.0 } else { 1.0 }, (b.strength * dt * 4.0).min(1.0), b.softness, b.shape, stamp.as_deref());
        }
        ctx.request_repaint();
    } else if let Some(before) = app.landform.stroke.take() {
        doc.history.push(t("Paint the uplift"), Change::Generators(before));
    }
    true
}

/// Shows the uplift map over the terrain while it is painted.
fn keep_overlay(app: &mut App) {
    let paint = painted(app).and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)).and_then(|g| if let GeneratorKind::Landform(l) = &g.kind { Some(l.paint.clone()) } else { None });
    let Some(paint) = paint else {
        if app.landform.overlay != 0 {
            app.landform.overlay = 0;
            app.renderer.lock().unwrap().set_overlay(0, 0, Vec::new());
        }
        return;
    };
    let key = paint.as_ref().map_or(1, |p| p.data.iter().fold(p.side as u64 | 2, |h, v| (h ^ *v as u64).wrapping_mul(0x0100_0000_01b3)));
    if key == app.landform.overlay { return; }
    app.landform.overlay = key;
    let side = paint.as_ref().map_or(1, |p| p.side);
    let rgba: Vec<u8> = match &paint {
        Some(p) => p.data.iter().flat_map(|v| [255, 120, 40, (*v as f32 * 0.6) as u8]).collect(),
        None => vec![0; 4],
    };
    app.renderer.lock().unwrap().set_overlay(side, side, rgba);
}

/// Commands of `DZWE_AUTO` for the generator chosen: `paint on|off`, `dab <x> <z> [radius]
/// [value]` paints the uplift map at a place of the map, `coast <x z>...` an island, `coastline <x z>...` a coast line, `preset
/// <name>`, `select` the first one on the map, `run` the chosen one.
pub fn script(app: &mut App, arg: &str) {
    let mut words = arg.split_whitespace();
    let cmd = words.next().unwrap_or("");
    let nums: Vec<f32> = words.clone().filter_map(|v| v.parse().ok()).collect();
    if cmd == "select" {
        app.selected_generator = app.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| matches!(g.kind, GeneratorKind::Landform(_)))).map(|g| g.id);
        return;
    }
    let Some(id) = app.selected_generator else { return };
    match cmd {
        "run" => run(app, id),
        "paint" => {
            app.landform.painting = words.next() != Some("off");
            app.mode = Mode::Generate;
        }
        "dab" if nums.len() >= 2 => {
            let Some(doc) = &mut app.doc else { return };
            let size = doc.world.meta.size_m().max(1.0);
            let (r, v) = (nums.get(2).copied().unwrap_or(app.landform.brush.radius), nums.get(3).copied().unwrap_or(1.0));
            if let Some(GeneratorKind::Landform(g)) = doc.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                let p = g.paint.get_or_insert_with(|| landform::UpliftPaint::new(landform::UpliftPaint::SIDE));
                p.dab(nums[0] / size, nums[1] / size, r / size, v, 1.0, app.landform.brush.softness);
            }
        }
        // An island (`coast`) or a coast line (`coastline`) of the points given, on the layer of a
        // Coastline step put in first.
        "coast" | "coastline" if nums.len() >= 4 => {
            let Some(d) = &mut app.doc else { return };
            let kind = if cmd == "coast" { ShapeKind::Polygon } else { ShapeKind::Polyline };
            let shape = MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind, points: nums.chunks_exact(2).map(|p| [p[0], p[1]]).collect(), attributes: Vec::new() };
            match d.world.shape_layers.iter_mut().find(|l| l.name == "Coastline") {
                Some(l) => l.shapes.push(shape),
                None => d.world.shape_layers.push(ShapeLayer { name: "Coastline".into(), visible: true, shapes: vec![shape] }),
            }
            if let Some(GeneratorKind::Landform(g)) = d.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                if !g.steps.iter().any(|s| matches!(s.kind, StepKind::Coast(_))) {
                    let k = StepKind::Coast(landform::CoastStep { layer: "Coastline".into(), ..Default::default() });
                    let at = landform::place_for(&g.steps, &k);
                    g.steps.insert(at, Step::new(k));
                }
            }
        }
        // `lakes on [ha] [depth]`: the river steps leave the large, deep hollows for lakes.
        "lakes" => {
            let on = words.next() != Some("off");
            if let Some(GeneratorKind::Landform(g)) = app.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)).map(|g| &mut g.kind) {
                for s in &mut g.steps {
                    if let StepKind::Rivers(r) = &mut s.kind {
                        r.keep_lakes = on;
                        if let Some(v) = nums.first() { r.lake_ha = *v; }
                        if let Some(v) = nums.get(1) { r.lake_depth = *v; }
                    }
                }
            }
        }
        "preset" => {
            let name = arg.trim_start_matches("preset").trim();
            if let Some(GeneratorKind::Landform(g)) = app.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)).map(|g| &mut g.kind) {
                g.take_preset(name);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- the preview

/// Works out the preview of the chosen generator again once its settings or the terrain have
/// changed and settled, in the background.
pub fn keep(app: &mut App) {
    keep_overlay(app);
    let ready = app.landform.waiting.as_ref().and_then(|(r, _)| match r.try_recv() {
        Ok(r) => Some(r),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
        Err(_) => Some(None),
    });
    if let Some(made) = ready {
        app.landform.waiting = None;
        if let (Some(made), Some(id)) = (made, app.selected_generator) {
            let tex = app.ctx.load_texture("landform_preview", made.image, egui::TextureOptions::LINEAR);
            app.landform.picture = Some((id, tex));
            app.landform.biomes = made.biomes.map(|b| (id, app.landform.key, b));
        }
    }
    let chosen = app.selected_generator.filter(|_| app.mode != Mode::Mission);
    let found = chosen.zip(app.doc.as_ref()).and_then(|(id, d)| d.world.generators.iter().find(|g| g.id == id));
    let Some(inst) = found.filter(|i| matches!(i.kind, GeneratorKind::Landform(_))) else {
        app.landform.key = 0;
        if let Some((_, job)) = app.landform.waiting.take() { job.cancel(); }
        return;
    };
    let inst_id = inst.id;
    // Keep custom brush and terrain stamp thumbnails ready for the Painted uplift picker.
    crate::brushes::ensure_thumbs(&app.ctx, &mut app.brushes);
    crate::stamps_ui::ensure_loaded_with_thumbs(&app.ctx, &mut app.stamps);
    const PAUSE: Duration = Duration::from_millis(400);
    if app.landform.looked.is_some_and(|l| l.elapsed() < PAUSE) {
        if app.ctx.input(|i| i.pointer.any_down() || !i.events.is_empty()) { app.ctx.request_repaint_after(PAUSE); }
        return;
    }
    app.landform.looked = Some(Instant::now());
    // Not while a task runs (it may be this generator), nor while a slider is held: the preview follows once it is let go.
    if app.task.is_some() || app.ctx.input(|i| i.pointer.any_down()) { return; }
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let Some(inst) = w.generators.iter().find(|g| g.id == inst_id) else { return };
    let GeneratorKind::Landform(g) = &inst.kind else { return };
    let mut g = (**g).clone();
    g.climate = g.climate_in(w);
    // The terrain the next run would start from.
    let start = start_terrain(app, inst.id, true);
    let ground = start.as_deref().unwrap_or(&w.base);
    let by_biome = ReliefSource::of(w, &g);
    let key = {
        use std::hash::{Hash, Hasher};
        let mut s = std::collections::hash_map::DefaultHasher::new();
        (inst.id, serde_json::to_string(&g).unwrap_or_default(), serde_json::to_string(&inst.target).unwrap_or_default()).hash(&mut s);
        sample_fingerprint(&ground.data).hash(&mut s);
        by_biome.as_ref().map(|b| b.fingerprint()).hash(&mut s);
        w.meta.sea_level.to_bits().hash(&mut s);
        let used = g.layers_used();
        for l in w.shape_layers.iter().filter(|l| used.contains(&l.name.as_str()) || matches!(&inst.target, GenTarget::Layer(n) | GenTarget::Shape { layer: n, .. } if *n == l.name)) {
            serde_json::to_string(&l.shapes).unwrap_or_default().hash(&mut s);
        }
        s.finish()
    };
    if key == app.landform.key { return; }
    let area = area_of(w, &inst.target);
    let guides = Guides::of(w, &g);
    let sea = w.meta.sea_level;
    let small = dz_core::analysis::downsample(ground, PREVIEW_SIDE);
    let by_biome = by_biome.map(|s| (s, w.lite_land(), ground.clone()));
    if let Some((_, job)) = app.landform.waiting.take() { job.cancel(); }
    let job = dz_core::Job::default();
    let (tx, rx) = std::sync::mpsc::channel();
    let (ctx, j) = (app.ctx.clone(), job.clone());
    std::thread::spawn(move || {
        let picture = App::bg_pool().install(|| {
            let source = by_biome.as_ref().map(|(s, land, _)| (s, land));
            let shaped = by_biome.as_ref().and_then(|(s, land, ground)| s.work_out(land.lite_land(), ground, &j).ok());
            let inp = Inputs { sea, area: area.as_ref(), guides: &guides, climate: &g.climate, relief: shaped.as_ref().map(|r| &r.0) };
            let sim = landform::simulate(&small, &g, &inp, PREVIEW_SIDE, &j).ok()?;
            // The steps at full resolution too, on the small grid.
            let out = landform::finish(&small, &sim, &g, &inp, &j).ok()?;
            // The biomes on the land they will have, as the Biomes generator makes them after it.
            let laid = source.zip(shaped.as_ref()).and_then(|((s, land), (_, regions))| Some((s, s.laid_out(land.lite_land(), &out, regions.clone(), &j).ok()?)));
            let colour = |x: f32, z: f32| laid.as_ref().and_then(|(s, m)| Some(s.biomes.biomes.get(m.at(x, z)?)?.biome.color));
            let rgba = landform::picture_of(&out, sea, PICTURE, &colour);
            let size = by_biome.as_ref().map_or(0.0, |b| b.1.meta.size_m());
            let biomes = laid.is_some().then(|| (0..BIOMES_SIDE * BIOMES_SIDE).flat_map(|i| {
                let (x, z) = (((i % BIOMES_SIDE) as f32 + 0.5) / BIOMES_SIDE as f32 * size, ((i / BIOMES_SIDE) as f32 + 0.5) / BIOMES_SIDE as f32 * size);
                colour(x, z).filter(|_| out.sample(x, z) >= sea).map_or([0; 4], |c| [c[0], c[1], c[2], 255])
            }).collect());
            let side = ((rgba.len() / 4) as f64).sqrt() as usize;
            (side * side * 4 == rgba.len()).then(|| Preview { image: egui::ColorImage::from_rgba_unmultiplied([side, side], &rgba), biomes })
        });
        let _ = tx.send(picture);
        ctx.request_repaint();
    });
    app.landform.key = key;
    app.landform.waiting = Some((rx, job));
}

// ---------------------------------------------------------------- the panel

/// What the panel needs to know besides the generator.
pub struct PanelContext {
    /// The generator on the map; `None` in the library.
    id: Option<u64>,
    shape_layers: Vec<String>,
    /// The Biomes generators of the project, whose climate it can follow.
    biomes: Vec<(u64, String)>,
    /// The preset that suits the biomes of the generator it follows, or of the first one.
    suits: Option<&'static str>,
    /// The name of the Biomes generator that shapes the land, and the size of its regions.
    shaped_by: Option<(String, f32)>,
    /// Set on the map, so it has a preview.
    placed: bool,
    picture: Option<egui::TextureId>,
    busy: bool,
    /// The biomes are shown on the map, by this generator and by the Biomes generator alike.
    show: bool,
    /// The colours and names of the biomes that shape the land.
    legend: Vec<([u8; 3], String)>,
    /// The Biomes generator it follows and its climate, edited here for both.
    linked: Option<(u64, Climate)>,
    painting: bool,
    brush: UpliftBrush,
    brush_tips: Vec<(String, egui::TextureId)>,
    stamp_tips: Vec<(String, String, egui::TextureId)>,
    acts: std::cell::RefCell<Vec<Act>>,
}

enum Act {
    ShowBiomes(bool),
    /// The climate of the Biomes generator with this id.
    Climate(u64, Climate),
    Painting(bool),
    Brush(UpliftBrush),
    /// Draw the land of the Coastline step with this place in the list: polygons of islands,
    /// or lines of a coast.
    DrawCoast(usize, bool),
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Landform(g) = kind else { return None };
    let w = app.doc.as_ref().map(|d| &d.world);
    let linked = w.filter(|_| id.is_some()).and_then(|w| g.climate_source(w)).and_then(|s| if let GeneratorKind::Biomes(b) = &s.kind { Some((s.id, b.climate.clone())) } else { None });
    let followed = w.filter(|_| id.is_some()).and_then(|w| g.biomes_source(w));
    let shaped_by = followed.and_then(|s| if let GeneratorKind::Biomes(b) = &s.kind { Some((s.name.clone(), b.region_m)) } else { None });
    let suits = followed.and_then(|s| if let GeneratorKind::Biomes(b) = &s.kind { landform::preset_for(b) } else { None });
    Some(PanelContext {
        id,
        suits,
        shaped_by,
        shape_layers: w.map(|w| w.shape_layers.iter().map(|l| l.name.clone()).collect()).unwrap_or_default(),
        biomes: w.filter(|_| id.is_some()).map(|w| w.generators.iter().filter(|g| matches!(g.kind, GeneratorKind::Biomes(_))).map(|g| (g.id, g.name.clone())).collect()).unwrap_or_default(),
        placed: id.is_some(),
        picture: app.landform.picture.as_ref().filter(|p| Some(p.0) == id).map(|p| p.1.id()),
        busy: app.landform.waiting.is_some(),
        show: app.biomes.show,
        legend: followed.and_then(|s| if let GeneratorKind::Biomes(b) = &s.kind { Some(b.active().map(|(_, e)| (e.biome.color, super::biomes_ui::name_of(&e.biome))).collect()) } else { None }).unwrap_or_default(),
        linked,
        painting: app.landform.painting && app.mode == Mode::Generate,
        brush: app.landform.brush.clone(),
        brush_tips: app.brushes.iter().filter_map(|b| crate::brushes::thumb_id(b).map(|id| (b.name.clone(), id))).collect(),
        stamp_tips: crate::stamps_ui::brush_stamp_previews(&app.stamps),
        acts: Default::default(),
    })
}

/// Does what was changed in the panel outside the generator itself.
pub(super) fn apply(app: &mut App, cx: &KindContext) {
    let Some(p) = &cx.landform else { return };
    for act in p.acts.take() {
        match act {
            Act::Climate(id, c) => {
                let Some(d) = &mut app.doc else { continue };
                if let Some(GeneratorKind::Biomes(b)) = d.world.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                    b.climate = c;
                }
            }
            Act::ShowBiomes(on) => app.biomes.show = on,
            Act::Painting(on) => {
                app.landform.painting = on;
                if on {
                    app.mode = Mode::Generate;
                    app.status = t("Paint on the map where the ground rises; hold Ctrl to take it away. Esc stops.");
                }
            }
            Act::Brush(b) => app.landform.brush = b,
            Act::DrawCoast(step, islands) => draw_coast(app, p.id, step, islands),
        }
    }
}

/// Opens the shape layer of a Coastline step, made first when it has none, for drawing
/// islands as polygons or a coast as a line.
fn draw_coast(app: &mut App, id: Option<u64>, step: usize, islands: bool) {
    let Some(id) = id else { return };
    let Some(d) = &mut app.doc else { return };
    let w = &mut d.world;
    let Some(GeneratorKind::Landform(g)) = w.generators.iter().find(|g| g.id == id).map(|g| &g.kind) else { return };
    let Some(StepKind::Coast(c)) = g.steps.get(step).map(|s| &s.kind) else { return };
    let index = match w.shape_layers.iter().position(|l| !c.layer.is_empty() && l.name == c.layer) {
        Some(i) => i,
        None => {
            let previous = w.shape_layers.clone();
            let base = t("Coastline");
            let name = std::iter::once(base.clone()).chain((2..).map(|k| format!("{base} {k}"))).find(|n| !w.shape_layers.iter().any(|l| l.name == *n)).unwrap_or_default();
            w.shape_layers.push(ShapeLayer { name: name.clone(), visible: true, shapes: Vec::new() });
            if let Some(GeneratorKind::Landform(g)) = w.generators.iter_mut().find(|g| g.id == id).map(|g| &mut g.kind) {
                if let Some(StepKind::Coast(c)) = g.steps.get_mut(step).map(|s| &mut s.kind) { c.layer = name; }
            }
            d.history.push(t("New layer"), Change::Shapes(previous));
            w.shape_layers.len() - 1
        }
    };
    d.world.active_shape_layer = index;
    d.world.shape_layers[index].visible = true;
    app.mode = Mode::Shapes;
    if islands {
        app.shape.tool = crate::app::ShapeTool::Polygon;
        app.status = t("Draw the land as polygons: an island each, or a coast reaching past the edge of the map.");
    } else {
        app.shape.tool = crate::app::ShapeTool::Polyline;
        app.status = t("Draw the coast as a line. The land lies on its left as you draw it; the Coastline step can turn that round.");
    }
}

pub(super) fn panel(ui: &mut egui::Ui, g: &mut LandformGen, cx: &KindContext) {
    let Some(p) = &cx.landform else { return };
    ui.weak(t("Shapes the ground the way the Earth does: rock rises into ranges and rivers wear it down into branching valleys. The steps run from the top."));
    if p.placed {
        let side = ui.available_width().min(260.0);
        match p.picture {
            Some(tex) => { ui.image((tex, vec2(side, side))).on_hover_text(t("A quick preview of the valleys on a coarse grid. Run the generator for the full result.")); }
            None => { ui.allocate_space(vec2(side, side * 0.25)); }
        }
        if p.busy {
            ui.horizontal(|ui| { ui.add(egui::Spinner::new()); ui.weak(t("Working out the preview...")); });
        }
        if g.by_biome && p.shaped_by.is_some() {
            ui.horizontal_wrapped(|ui| {
                for (c, name) in &p.legend {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 2.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
                    ui.label(name);
                }
            });
            let mut show = p.show;
            if crate::theme::check(ui, &mut show, t("Show the biomes on the map")).on_hover_text(t("Colours the map with the biomes as they will lie on the new terrain, before anything is made. The Biomes generator uses the same regions.")).changed() {
                p.acts.borrow_mut().push(Act::ShowBiomes(show));
            }
        }
    }
    row(ui, &t("Preset"), |ui| {
        egui::ComboBox::from_id_salt("lf_preset").selected_text(t("Choose...")).show_ui(ui, |ui| {
            for name in landform::PRESETS {
                if ui.selectable_label(false, t(name)).clicked() { g.take_preset(name); }
            }
        }).response.on_hover_text(t("Takes the steps of a preset. The seed, the shapes and the climate stay."));
    });
    if let Some(name) = p.suits {
        ui.horizontal_wrapped(|ui| {
            ui.weak(tf("Suits the biomes of the map: {0}", &[&t(name)]));
            if ui.small_button(t("Use it")).on_hover_text(t("Takes the steps of a preset. The seed, the shapes and the climate stay.")).clicked() { g.take_preset(name); }
        });
    }
    ui.add_enabled_ui(!p.placed || p.shaped_by.is_some(), |ui| {
        crate::theme::check(ui, &mut g.by_biome, t("Shape the land by biome")).on_hover_text(t("Each biome of the Biomes generator takes as much of the steps as suits its land: high and sharp in the Alps, flat in a swamp, dunes in a desert. The rivers run on from one to the next. Change it in Edit the biome > Shape of the land."));
        if g.by_biome {
            hinted(ui, t("Width of the change m"), &mut g.relief_blend_m, 100.0..=5000.0, t("Over how many metres the land of one biome turns into that of the next: the width of the foothills. It is never more than about half the size of the regions."));
        }
    });
    match &p.shaped_by {
        None if p.placed => { ui.weak(t("Put a Biomes generator on the map to shape the land by biome.")); }
        Some((name, region)) if g.by_biome => {
            ui.weak(tf("The biomes come from {0}. Regions of 2500 m and more give the mountains room.", &[name]));
            if g.relief_blend_m > region * 0.6 { ui.weak(tf("The regions are {0} m wide, so the change takes {1} m.", &[&format!("{region:.0}"), &format!("{:.0}", region * 0.6)])); }
        }
        _ => {}
    }
    if !cx.hide_seed {
        row(ui, &t("Seed"), |ui| {
            ui.add(egui::DragValue::new(&mut g.seed));
            if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Another seed")).clicked() {
                g.seed = g.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16;
            }
        });
    }
    group(ui, "lf_steps", t("Steps"), true, |ui| steps(ui, g, p));
    group(ui, "lf_guides", t("Ridges and areas"), false, |ui| {
        row(ui, &t("Shape layer"), |ui| {
            let now = if g.guide_layer.is_empty() { t("(none)") } else { g.guide_layer.clone() };
            egui::ComboBox::from_id_salt("lf_layer").selected_text(now).show_ui(ui, |ui| {
                ui.selectable_value(&mut g.guide_layer, String::new(), t("(none)"));
                for l in &p.shape_layers { ui.selectable_value(&mut g.guide_layer, l.clone(), l); }
            }).response.on_hover_text(t("Lines of this layer are ridges and its polygons are areas that rise. A line with heights at its points rises to them."));
        });
        ui.weak(t("The Uplift step follows them when Follow the ridges and areas is on. Without them the ranges come from noise."));
    });
    group(ui, "lf_paint", t("Painted uplift"), false, |ui| {
        if p.placed {
            let mut on = p.painting;
            if ui.toggle_value(&mut on, crate::icons::with(crate::icons::PAINT_BRUSH, &t("Paint the uplift"))).on_hover_text(t("Paint on the map where the ground rises; hold Ctrl to take it away. Esc stops.")).changed() {
                p.acts.borrow_mut().push(Act::Painting(on));
            }
            let mut b = p.brush.clone();
            row(ui, &t("Shape"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    use dz_core::edit::BrushShape as B;
                    ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                    for (s, icon, name) in [(B::Circle, crate::tool_icons::Glyph::Circle, "Round"), (B::Square, crate::tool_icons::Glyph::Square, "Square"), (B::Diamond, crate::tool_icons::Glyph::Diamond, "Diamond")] {
                        if crate::theme::choice(ui, b.picture.is_none() && b.shape == s, t(name), |painter, r, on| crate::tool_icons::draw(painter, r, icon, on)).clicked() {
                            b.shape = s;
                            b.picture = None;
                        }
                    }
                    for (name, tex_id) in &p.brush_tips {
                        let chosen = b.picture.as_deref() == Some(name.as_str());
                        if crate::theme::choice(ui, chosen, name.as_str(), |painter, r, _| {
                            let side = r.height() + 2.0;
                            painter.image(*tex_id, egui::Rect::from_center_size(r.center(), egui::vec2(side, side)), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                        }).clicked() {
                            b.picture = if chosen { None } else { Some(name.clone()) };
                        }
                    }
                });
            });
            if !p.stamp_tips.is_empty() {
                row(ui, &t("Stamps"), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                        for (key, label, tex_id) in &p.stamp_tips {
                            let chosen = b.picture.as_deref() == Some(key.as_str());
                            if crate::theme::choice(ui, chosen, label.as_str(), |painter, r, _| {
                                let side = r.height() + 2.0;
                                painter.image(*tex_id, egui::Rect::from_center_size(r.center(), egui::vec2(side, side)), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                            }).clicked() {
                                b.picture = if chosen { None } else { Some(key.clone()) };
                            }
                        }
                    });
                });
            }
            number(ui, t("Radius"), &mut b.radius, 20.0..=5000.0);
            number(ui, t("Strength"), &mut b.strength, 0.05..=1.0);
            number(ui, t("Falloff"), &mut b.softness, 0.0..=1.0);
            if b != p.brush { p.acts.borrow_mut().push(Act::Brush(b)); }
        }
        if ui.add_enabled(g.paint.is_some(), egui::Button::new(t("Clear the painted uplift"))).clicked() { g.paint = None; }
        ui.weak(t("The Uplift step raises the painted places when Use the painted uplift is on."));
    });
    group(ui, "lf_climate", t("Climate and rain"), false, |ui| {
        if p.placed {
            row(ui, &t("Climate of"), |ui| {
                let now = g.climate_from.and_then(|id| p.biomes.iter().find(|b| b.0 == id)).map(|b| b.1.clone()).unwrap_or_else(|| t("This generator"));
                egui::ComboBox::from_id_salt("lf_climate_from").selected_text(now).show_ui(ui, |ui| {
                    ui.selectable_value(&mut g.climate_from, None, t("This generator"));
                    for (id, name) in &p.biomes { ui.selectable_value(&mut g.climate_from, Some(*id), name); }
                }).response.on_hover_text(t("Follow the climate of a Biomes generator, so the rain that cuts the valleys is the rain the biomes grow with."));
            });
        }
        match &p.linked {
            Some((id, c)) => {
                let mut c2 = c.clone();
                crate::library_ui::biomes_ui::climate_fields(ui, &mut c2);
                if c2 != *c { p.acts.borrow_mut().push(Act::Climate(*id, c2)); }
            }
            None => crate::library_ui::biomes_ui::climate_fields(ui, &mut g.climate),
        }
        ui.weak(t("Only the rain matters here: with a rain shadow, slopes facing the wind get more water and their valleys are cut deeper."));
    });
    group(ui, "lf_run", t("Running"), false, |ui| {
        crate::theme::check(ui, &mut g.rerun_biomes, t("Run the biomes again after the terrain")).on_hover_text(t("The Biomes generators of the project run once the terrain is made, so their streams, forests and surfaces fit the new valleys."));
        row(ui, &t("Grid of the valleys"), |ui| {
            egui::ComboBox::from_id_salt("lf_side").selected_text(format!("{0} × {0}", g.sim_side)).show_ui(ui, |ui| {
                for s in [512u32, 1024, 2048] { ui.selectable_value(&mut g.sim_side, s, format!("{s} × {s}")); }
            }).response.on_hover_text(t("The valleys are worked out on a coarser grid and laid over the terrain. A finer grid gives narrower valleys and takes about four times longer."));
        });
        number(ui, t("Edge blend in a shape"), &mut g.edge, 0.0..=1000.0);
    });
}

/// The list of steps, each with its settings.
fn steps(ui: &mut egui::Ui, g: &mut LandformGen, p: &PanelContext) {
    let mut remove = None;
    let mut swap = None;
    let n = g.steps.len();
    for (i, s) in g.steps.iter_mut().enumerate() {
        ui.push_id(("lf_step", i), |ui| {
            let name = t(s.kind.name());
            details_search::part(ui, &name, |ui| { egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.on, egui::RichText::new(t(s.kind.name())).strong()).on_hover_text(t(s.kind.summary()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() { remove = Some(i); }
                        if ui.add_enabled(i + 1 < n, egui::Button::new(crate::icons::ARROW_DOWN).small()).on_hover_text(t("Move down")).clicked() { swap = Some((i, i + 1)); }
                        if ui.add_enabled(i > 0, egui::Button::new(crate::icons::ARROW_UP).small()).on_hover_text(t("Move up")).clicked() { swap = Some((i - 1, i)); }
                    });
                });
                ui.add_enabled_ui(s.on, |ui| {
                    crate::theme::fold(ui, "lf_step_fields", &t("Settings"), false, false, |ui| step_fields(ui, &mut s.kind, i, p));
                });
            }); });
        });
    }
    if let Some(i) = remove { g.steps.remove(i); }
    if let Some((a, b)) = swap { g.steps.swap(a, b); }
    let first_fine = g.steps.iter().position(|s| s.on && s.kind.is_fine());
    if first_fine.is_some() && g.steps.iter().rposition(|s| s.on && !s.kind.is_fine()) > first_fine {
        ui.weak(t("Smooth, Height curve, Sharpen ridges, Terraces, Scree and Detail work at the full resolution of the map, so they always come after the other steps."));
    }
    ui.menu_button(format!("+ {}", t("Add a step")), |ui| {
        let mut fine = false;
        for k in StepKind::all() {
            if k.is_fine() && !fine {
                fine = true;
                ui.separator();
            }
            if crate::theme::button(ui, t(k.name())).on_hover_text(t(k.summary())).clicked() {
                let at = landform::place_for(&g.steps, &k);
                g.steps.insert(at, Step::new(k));
                ui.close_menu();
            }
        }
    });
}

/// A number with a hint.
fn hinted(ui: &mut egui::Ui, label: String, v: &mut f32, range: std::ops::RangeInclusive<f32>, hint: String) {
    crate::theme::slider_field(ui, &label, crate::theme::ValueField::new(v, range)).on_hover_text(hint);
}

fn step_fields(ui: &mut egui::Ui, kind: &mut StepKind, index: usize, p: &PanelContext) {
    match kind {
        StepKind::Coast(c) => {
            row(ui, &t("Shape layer"), |ui| {
                let now = if c.layer.is_empty() { t("(none)") } else { c.layer.clone() };
                egui::ComboBox::from_id_salt("lf_coast_layer").selected_text(now).show_ui(ui, |ui| {
                    ui.selectable_value(&mut c.layer, String::new(), t("(none)"));
                    for l in &p.shape_layers { ui.selectable_value(&mut c.layer, l.clone(), l); }
                }).response.on_hover_text(t("A line of this layer is a coast: the land lies on one side of it and the sea on the other, even when it stops short of the edges of the map. A polygon is an island, and holes in it are lakes and bays."));
            });
            crate::theme::check(ui, &mut c.land_right, t("Land on the right of the line")).on_hover_text(t("Off: the land lies on the left of the line, looking the way it was drawn. On: on the right. Turn it round when the sea is on the wrong side."));
            if p.placed {
                ui.horizontal(|ui| {
                    if crate::theme::button(ui, crate::icons::with(crate::icons::PENCIL_SIMPLE, &t("Draw a coast"))).on_hover_text(t("Opens the Shapes tab on this layer, made first when there is none, to draw the coast as a line.")).clicked() {
                        p.acts.borrow_mut().push(Act::DrawCoast(index, false));
                    }
                    if crate::theme::button(ui, crate::icons::with(crate::icons::POLYGON, &t("Draw an island"))).on_hover_text(t("Opens the Shapes tab on this layer, made first when there is none, to draw the land as polygons.")).clicked() {
                        p.acts.borrow_mut().push(Act::DrawCoast(index, true));
                    }
                });
            }
            hinted(ui, t("Ragged coast m"), &mut c.ragged, 0.0..=1000.0, t("How far the coast wanders from the drawn line into bays and points."));
            hinted(ui, t("Shore width m"), &mut c.shore, 10.0..=3000.0, t("Over how many metres the land rises from the water."));
            hinted(ui, t("Cliffs"), &mut c.cliffs, 0.0..=1.0, t("0 a gentle shore, 1 cliffs straight out of the water."));
            hinted(ui, t("Sea depth m"), &mut c.depth, 0.0..=300.0, t("How deep the sea gets off the coast."));
            hinted(ui, t("Shelf width m"), &mut c.shelf, 50.0..=10000.0, t("How far out from the coast the sea reaches its depth."));
        }
        StepKind::Warp(w) => {
            hinted(ui, t("Distance m"), &mut w.amount, 0.0..=1000.0, t("How far the ground is pushed about."));
            hinted(ui, t("Size of the waves m"), &mut w.size, 100.0..=10000.0, t("Small waves make the shapes ragged, large ones bend whole ranges."));
        }
        StepKind::Smooth(m) => {
            row(ui, &t("Where"), |ui| {
                let name = |w: SmoothWhere| match w { SmoothWhere::All => t("Everywhere"), SmoothWhere::Valleys => t("Only the valleys"), SmoothWhere::Ridges => t("Only the ridges") };
                egui::ComboBox::from_id_salt("lf_smooth_where").selected_text(name(m.only)).show_ui(ui, |ui| {
                    for w in [SmoothWhere::All, SmoothWhere::Valleys, SmoothWhere::Ridges] { ui.selectable_value(&mut m.only, w, name(w)); }
                });
            });
            hinted(ui, t("Amount"), &mut m.amount, 0.0..=1.0, t("How much of the roughness goes."));
            hinted(ui, t("Size m"), &mut m.size, 5.0..=500.0, t("Bumps up to about this size are smoothed away."));
        }
        StepKind::Curve(c) => hinted(ui, t("Curve"), &mut c.amount, -1.0..=1.0, t("Above 0 flatter lowlands and steeper peaks, below 0 rounder, higher hills. The sea and the highest point stay.")),
        StepKind::Sharpen(r) => {
            hinted(ui, t("Amount"), &mut r.amount, 0.0..=1.0, t("How much higher and sharper the crests get."));
            hinted(ui, t("Width of the ridges m"), &mut r.size, 20.0..=1000.0, t("About how wide the ridges are whose crests are sharpened."));
        }
        StepKind::Terraces(tr) => {
            number(ui, t("Step height"), &mut tr.step, 1.0..=100.0);
            number(ui, t("Sharpness"), &mut tr.sharpness, 0.0..=1.0);
            hinted(ui, t("Amount"), &mut tr.amount, 0.0..=1.0, t("How much of the steps is laid over the slopes."));
        }
        StepKind::Scree(r) => {
            hinted(ui, t("Scree slope °"), &mut r.talus, 5.0..=80.0, t("Slopes steeper than this slide down into scree."));
            crate::theme::slider_field(ui, &t("Passes"), crate::theme::ValueField::new(&mut r.passes, 1..=300));
        }
        StepKind::Base(b) => {
            crate::theme::check(ui, &mut b.new_shape, t("Start from a new shape")).on_hover_text(t("Off: the terrain there now is worn into valleys. On: a new shape of the Terrain shape generator is made first."));
            if b.new_shape {
                let s = &mut b.shape;
                row(ui, &t("Type"), |ui| {
                    egui::ComboBox::from_id_salt("lf_kind").selected_text(t(s.kind.name())).show_ui(ui, |ui| {
                        for k in gen::TerrainKind::ALL { ui.selectable_value(&mut s.kind, k, t(k.name())); }
                    });
                });
                number(ui, t("Base height"), &mut s.base, 0.0..=800.0);
                number(ui, t("Height range"), &mut s.amplitude, 1.0..=1500.0);
                number(ui, t("Feature size"), &mut s.feature, 100.0..=15000.0);
                hinted(ui, t("Blend"), &mut s.blend, 0.0..=1.0, t("How much of the terrain there now is replaced by the new shape."));
            }
            hinted(ui, t("Roughness m"), &mut b.roughness, 0.0..=50.0, t("Small bumps that give the water its first ways. More gives more winding valleys."));
            number(ui, t("Size of the bumps m"), &mut b.roughness_size, 50.0..=2000.0);
        }
        StepKind::Uplift(u) => {
            hinted(ui, t("Height m"), &mut u.height, 0.0..=2000.0, t("How high the ranges rise before the rivers wear them down."));
            hinted(ui, t("Width of the ranges m"), &mut u.size, 500.0..=15000.0, t("About how wide a range is."));
            hinted(ui, t("Noise"), &mut u.noise, 0.0..=1.0, t("How much noise breaks up the ranges."));
            hinted(ui, t("Rise inland m per km"), &mut u.inland, 0.0..=100.0, t("The land rises away from the sea, or from the edge of the map where there is none, so the rivers find their way out."));
            crate::theme::check(ui, &mut u.guides, t("Follow the ridges and areas")).on_hover_text(t("Use the lines and polygons of the shape layer chosen under Ridges and areas."));
            crate::theme::check(ui, &mut u.painted, t("Use the painted uplift"));
        }
        StepKind::Rivers(r) => {
            hinted(ui, t("Strength"), &mut r.strength, 0.0..=1.0, t("How hard the rivers cut."));
            crate::theme::slider_field(ui, &t("Time"), crate::theme::ValueField::new(&mut r.time, 10..=600)).on_hover_text(t("How long the rivers work. Longer gives deeper valleys and takes longer."));
            hinted(ui, t("Keeps rising"), &mut r.uplift, 0.0..=1.0, t("How much the ground keeps rising while it is worn: high for young, sharp ranges, low for worn ones."));
            hinted(ui, t("Rock layers"), &mut r.rock, 0.0..=1.0, t("How much harder and softer layers of rock differ. They make benches and cliffs."));
            number(ui, t("Thickness of a layer m"), &mut r.rock_layer, 5.0..=300.0);
            hinted(ui, t("Soil creep"), &mut r.slopes, 0.0..=1.0, t("How much soil creeps down the slopes meanwhile, rounding the ridges."));
            crate::theme::check(ui, &mut r.keep_height, t("Keep the height of the peaks")).on_hover_text(t("The highest point stays as high as it was before the rivers."));
            crate::theme::check(ui, &mut r.keep_lakes, t("Keep lakes")).on_hover_text(t("At the end every hollow fills up, so each stream reaches the sea. Ticked, the large, deep ones stay empty for the Lakes in hollows generator."));
            if r.keep_lakes {
                number(ui, t("Smallest lake ha"), &mut r.lake_ha, 0.1..=500.0);
                number(ui, t("Least depth m"), &mut r.lake_depth, 0.5..=100.0);
            }
        }
        StepKind::Slopes(s) => hinted(ui, t("Amount"), &mut s.amount, 0.0..=1.0, t("How much the hills are rounded.")),
        StepKind::Floors(f) => {
            hinted(ui, t("From a catchment of km²"), &mut f.min_area, 0.2..=50.0, t("How much land drains into a river before it lays down a flat floor."));
            hinted(ui, t("Width m"), &mut f.width, 5.0..=400.0, t("Half the width of the floor where it begins. It widens downstream."));
            hinted(ui, t("Flatness"), &mut f.flatness, 0.0..=1.0, t("How flat the floor is."));
        }
        StepKind::Detail(d) => {
            hinted(ui, t("Rain drops per km²"), &mut d.droplets, 0.0..=10000.0, t("Drops of the droplet erosion, which wear fine gullies at the full resolution of the map."));
            hinted(ui, t("Scree slope °"), &mut d.talus, 0.0..=70.0, t("Slopes steeper than this slide down into scree. 0 for none."));
            hinted(ui, t("Fine roughness m"), &mut d.roughness, 0.0..=3.0, t("Height of small bumps over the whole ground."));
        }
    }
}
