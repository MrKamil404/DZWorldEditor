//! The Forest tab: a brush that plants the trees of a forest preset, with the forest generator's
//! own options (`ForestGen`, drawn by the generator's own panel). The logic of the trees, the
//! edge, clearings and sizes is in `dz_core::forest_brush`; this keeps the strokes together.
//!
//! The strokes painted one after another with the same settings are one forest (a session). As
//! the brush moves, the edge is worked out again around it for the whole zone painted so far, so
//! what shows while painting is what stays, and a new stroke next to an earlier one carries the
//! forest on instead of leaving an edge between them. Only the trees near the brush can change:
//! the rest of the forest stays as it was. Any other change to the project (an undo, an edit
//! elsewhere) or other settings start a new forest.
use crate::app::App;
use crate::i18n::t;
use dz_core::edit::Change;
use dz_core::forest_brush::{self as fb, EdgeFate, ForestBrush};
use dz_core::library::ForestGen;
use dz_core::objects::Obj;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The settings of the Forest tab and the forest being painted.
pub struct ForestTool {
    /// The forest generator's options; its preset is the forest the brush plants (empty: none).
    pub gen: ForestGen,
    pub radius: f32,
    /// Least distance between trees.
    pub spacing: f32,
    /// Trees the brush puts in 100 m² of the zone it paints; 0 for as many as fit.
    pub density: f32,
    /// Leaves out the spots that buildings and other larger objects stand on.
    pub avoid: bool,
    session: Session,
}

impl Default for ForestTool {
    fn default() -> Self {
        let mut gen = ForestGen { preset: String::new(), ..Default::default() };
        // An edge in the measure of a brush; the generator's is for whole forests.
        let e = &mut gen.project.edges;
        (e.enabled, e.band_width_m, e.density_per_ha, e.jagged_m, e.blend_inside_m) = (false, 8.0, 120.0, 4.0, 6.0);
        Self { gen, radius: 20.0, spacing: 4.0, density: 2.0, avoid: true, session: Session::default() }
    }
}

impl ForestTool {
    /// The forest preset the brush plants.
    pub fn preset(&self) -> Option<&str> {
        (!self.gen.preset.is_empty()).then_some(self.gen.preset.as_str())
    }
}

/// The strokes painted as one forest.
#[derive(Default)]
struct Session {
    /// The settings it was painted with.
    key: String,
    /// The revision of the history after its last stroke: anything else since starts anew.
    revision: u64,
    /// Every dab of its strokes: (centre, radius).
    dabs: Vec<([f32; 2], f32)>,
    trees: Vec<Tree>,
    /// The mask modifier of the ground under its trees.
    mask: Option<u32>,
}

/// What a tree was planted as.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    /// The forest itself.
    Forest,
    /// Only where its edge or a ring is denser than the forest.
    Extra,
    /// A further preset (undergrowth).
    Layer(usize),
}

/// A tree of the forest being painted: as it was planted, and where it stands now, if it does.
struct Tree {
    id: Option<u32>,
    base: Obj,
    part: Part,
}

/// The trees of the forest preset the brush plants; built again when the preset or the models
/// found on the work drive change.
pub(crate) fn forest_brush(app: &mut App) -> Option<Arc<ForestBrush>> {
    let name = app.forest_tool.preset()?.to_string();
    forest_brush_named(app, &name)
}

/// The trees of a forest preset, kept while the preset stays the same.
pub(crate) fn forest_brush_named(app: &mut App, name: &str) -> Option<Arc<ForestBrush>> {
    let key = Arc::as_ptr(&app.assets) as usize;
    let own = app.library.forest_presets.iter().find(|p| p.name == name);
    if let Some((_, _, b)) = app.forest_brushes.iter().find(|(p, k, _)| p.name == name && *k == key && own.is_none_or(|o| o == p)) {
        return Some(b.clone());
    }
    let preset = crate::library_ui::forest_preset(app, name)?;
    let brush = Arc::new(ForestBrush::new(&preset, &app.assets));
    app.forest_brushes.retain(|(p, _, _)| p.name != name);
    app.forest_brushes.truncate(5);
    app.forest_brushes.insert(0, (preset, key, brush.clone()));
    Some(brush)
}

/// What keeps trees out of a dab: steep ground, clearings, roads, buildings, surfaces of the
/// mask and, when asked, other larger objects.
struct KeepOut {
    roads: Vec<Vec<[f32; 2]>>,
    road_margin: f32,
    /// (x, z, yaw, half x, half z) of the buildings, grown by their margin.
    buildings: Vec<[f32; 5]>,
    /// (surface layer, margin) of the mask.
    surfaces: Vec<(u8, f32)>,
    solid: Vec<(Obj, dz_core::model_info::ModelInfo)>,
}

impl KeepOut {
    fn around(app: &App, x: f32, z: f32, radius: f32, avoid: bool) -> KeepOut {
        let g = &app.forest_tool.gen;
        let mut k = KeepOut { roads: Vec::new(), road_margin: g.avoid_roads.unwrap_or(0.0), buildings: Vec::new(), surfaces: Vec::new(), solid: if avoid { crate::viewport::solid_objects(app, x, z, radius) } else { Vec::new() } };
        let Some(doc) = &app.doc else { return k };
        let world = &doc.world;
        let reach = radius + 20.0;
        if let Some(m) = g.avoid_roads {
            // A road is about 4 m to each side of its line before the margin starts.
            k.road_margin = m + 4.0;
            k.roads = world.routes.iter().map(|r| &r.centerline).chain(app.net.roads.iter().map(|r| &r.line)).filter(|l| l.iter().any(|p| (p[0] - x).abs() < reach + 300.0 && (p[1] - z).abs() < reach + 300.0)).cloned().collect();
        }
        if let Some(m) = g.avoid_buildings {
            world.objects.for_each_in(x - reach - 40.0, z - reach - 40.0, x + reach + 40.0, z + reach + 40.0, |_, o| {
                let path = world.objects.model_path(o);
                if !path.contains("\\structures") || path.contains("\\roads\\") || path.contains("\\walls\\") || path.contains("\\rail\\") {
                    return;
                }
                let info = app.db.get(path);
                let (hx, hz) = if info.known { info.footprint() } else { (4.0, 4.0) };
                k.buildings.push([o.x, o.z, o.yaw, hx * o.scale + m, hz * o.scale + m]);
            });
        }
        k.surfaces = g.skip_surfaces.iter().filter_map(|(l, m)| Some((world.layer_index(l)? as u8, *m))).collect();
        k
    }

    /// Whether a tree may stand at `p`.
    fn free(&self, app: &App, p: [f32; 2]) -> bool {
        let Some(doc) = &app.doc else { return false };
        let world = &doc.world;
        if !self.roads.is_empty() && fb::distance_to_lines(&self.roads, p) < self.road_margin {
            return false;
        }
        for b in &self.buildings {
            let (s, c) = b[2].to_radians().sin_cos();
            let (dx, dz) = (p[0] - b[0], p[1] - b[1]);
            if (dx * c - dz * s).abs() <= b[3] && (dx * s + dz * c).abs() <= b[4] {
                return false;
            }
        }
        // The surface under the spot and around it as far as its margin.
        let size = world.meta.size_m();
        for (layer, margin) in &self.surfaces {
            let rings: &[f32] = if *margin > 0.0 { &[0.0, 0.5, 1.0] } else { &[0.0] };
            for r in rings {
                let n = if *r == 0.0 { 1 } else { 8 };
                for k in 0..n {
                    let a = k as f32 * std::f32::consts::TAU / n as f32;
                    if world.mask.sample(p[0] + a.cos() * margin * r, p[1] + a.sin() * margin * r, size) == *layer {
                        return false;
                    }
                }
            }
        }
        !self.solid.iter().any(|(o, info)| dz_core::check::contains(o, info, p, 0.3))
    }
}

/// One dab of the forest brush at (x, z): trees in the part of its circle not painted before, or
/// with `erase` the trees and bushes under it taken away.
pub(crate) fn dab(app: &mut App, x: f32, z: f32, erase: bool) {
    let (radius, spacing, density, avoid) = (app.forest_tool.radius, app.forest_tool.spacing.max(0.3), app.forest_tool.density, app.forest_tool.avoid);
    if erase {
        let Some(doc) = &mut app.doc else { return };
        let world = &doc.world;
        let mut found = Vec::new();
        world.objects.for_each_in(x - radius, z - radius, x + radius, z + radius, |id, o| {
            if world.object_interactive(o) && (o.x - x).powi(2) + (o.z - z).powi(2) <= radius * radius && crate::viewport::is_plant(world.objects.model_path(o)) {
                found.push(id);
            }
        });
        for id in found {
            if let Some(o) = doc.world.objects.remove(id) {
                app.place_stroke.push((id, Some(o), None));
            }
        }
        // Taking trees away ends the forest being painted.
        app.forest_tool.session.revision = u64::MAX;
        return;
    }
    if app.place_zone.is_empty() {
        begin_stroke(app);
    }
    let Some((spots, fresh, near)) = crate::viewport::brush_spots(app, x, z, radius) else { return };
    let Some(main) = forest_brush(app).filter(|b| !b.is_empty()) else {
        let why = crate::viewport::nothing_to_place(app);
        app.warn(why);
        return;
    };
    let g = app.forest_tool.gen.clone();
    let keep = KeepOut::around(app, x, z, radius, avoid);
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    let fresh_part = |p: [f32; 2]| (p[0] - x).hypot(p[1] - z) <= radius && near.iter().all(|c| (c[0] - p[0]).hypot(c[1] - p[1]) >= radius);
    // Trees of this forest its edge took away still hold their place, so painting over it again
    // does not fill the thinned edge back up.
    let gone: Vec<([f32; 2], Part)> = app.forest_tool.session.trees.iter().filter(|t| t.id.is_none()).map(|t| ([t.base.x, t.base.z], t.part)).filter(|(p, _)| (p[0] - x).hypot(p[1] - z) <= radius + 60.0).collect();
    // Trees standing in the new part of the circle already count towards its density, so a
    // stroke over a forest does not plant it twice over. Undergrowth and the extra plants of its
    // edge are not trees of the forest, and only keep it off their own spot.
    let lesser: HashSet<u32> = app.forest_tool.session.trees.iter().filter(|t| t.part != Part::Forest).filter_map(|t| t.id).collect();
    let mut standing = gone.iter().filter(|(p, l)| *l == Part::Forest && fresh_part(*p)).count();
    world.objects.for_each_in(x - radius, z - radius, x + radius, z + radius, |id, o| {
        if !lesser.contains(&id) && fresh_part([o.x, o.z]) && crate::viewport::is_plant(world.objects.model_path(o)) {
            standing += 1;
        }
    });
    let mut want = usize::MAX;
    if density > 0.0 {
        let owed = density * fresh / 100.0 + app.place_carry - standing as f32;
        want = owed.max(0.0).floor() as usize;
        app.place_carry = (owed - want as f32).clamp(0.0, 1.0);
    }
    let seed = g.project.seed;
    let slope = g.project.max_slope_deg.unwrap_or(90.0) as f32;
    let ground = dz_core::gen::forest_ground(&g.project, &g.conditions);
    let maps = crate::brush_ground::maps(app, &ground);
    let noise = dz_core::gen::forest_ground_noise(&g.project);
    let spots: Vec<[f32; 2]> = match &app.doc {
        Some(d) => spots.into_iter().filter(|p| ground.test(&d.world.height, &maps, &noise, p[0], p[1])).collect(),
        None => return,
    };
    // Then what an edge or ring denser than the forest needs; `shape` takes it away elsewhere.
    let (edges, _) = edge_gen(app);
    let extra = fb::edge_extra(&edges, density * 100.0).map_or(0.0, |e| e.1);
    let there = app.forest_tool.session.trees.iter().filter(|t| t.part == Part::Extra && fresh_part([t.base.x, t.base.z])).count();
    let owed = (extra * fresh / 10_000.0 - there as f32).max(0.0);
    let more = owed.floor() as usize + usize::from(fb::chance([z, x]) < owed.fract());
    let passes = [(Part::Forest, want, spacing), (Part::Extra, more, fb::fitting_spacing(spacing, density * 100.0 + extra))];
    for (part, want, spacing) in passes {
        let mut placed = 0usize;
        for &p in &spots {
            if placed >= want {
                break;
            }
            let Some(doc) = &app.doc else { return };
            let world = &doc.world;
            if (slope < 90.0 && world.height.slope(p[0], p[1]) > slope) || fb::near_map_edge(g.project.edge_padding_m, world.meta.size_m(), p) || fb::in_clearing(g.project.clearing_strength, g.project.clearing_scale_m, seed, p) || !keep.free(app, p) {
                continue;
            }
            let mut crowded = gone.iter().any(|(q, l)| *l == part && (q[0] - p[0]).hypot(q[1] - p[1]) < spacing);
            world.objects.for_each_in(p[0] - spacing, p[1] - spacing, p[0] + spacing, p[1] + spacing, |id, o| {
                let apart = if part == Part::Forest && lesser.contains(&id) { spacing.min(1.0) } else { spacing };
                crowded |= (o.x - p[0]).powi(2) + (o.z - p[1]).powi(2) < apart * apart;
            });
            if crowded {
                continue;
            }
            app.place_counter = app.place_counter.wrapping_add(1);
            let h = app.place_counter.wrapping_mul(2654435761);
            let Some((model, size)) = main.pick_sized(h, g.project.scale_min, g.project.scale_max) else { return };
            if plant(app, model, p, size, h, part) {
                placed += 1;
            }
        }
    }
    // The further presets, such as undergrowth, in the same part of the circle.
    for (li, layer) in g.layers.iter().enumerate() {
        let Some(brush) = forest_brush_named(app, &layer.preset).filter(|b| !b.is_empty()) else { continue };
        let per_ha = if layer.density_per_ha > 0.0 { layer.density_per_ha } else { brush.density_per_ha };
        let own: HashSet<String> = brush.models().map(str::to_string).collect();
        // Its plants standing in the new part already count, as the forest's own do.
        let Some(doc) = &app.doc else { return };
        let world = &doc.world;
        // Trees of the forest itself do not, though they may be of the same species.
        let part = Part::Layer(li);
        let others: HashSet<u32> = app.forest_tool.session.trees.iter().filter(|t| t.part != part).filter_map(|t| t.id).collect();
        let mut standing = gone.iter().filter(|(p, l)| *l == part && fresh_part(*p)).count();
        world.objects.for_each_in(x - radius, z - radius, x + radius, z + radius, |id, o| {
            if !others.contains(&id) && fresh_part([o.x, o.z]) && own.contains(world.objects.model_path(o)) {
                standing += 1;
            }
        });
        let owed = (per_ha * fresh / 10_000.0 - standing as f32).max(0.0);
        let mut want = owed.floor() as usize + usize::from(fb::chance([x, z + li as f32]) < owed.fract());
        let (gap, apart) = (layer.gap.max(0.0), (fb::fitting_spacing(spacing, per_ha) * layer.spacing as f32).max(0.3));
        let slope = layer.max_slope_deg as f32;
        for &p in spots.iter().rev() {
            if want == 0 {
                break;
            }
            let Some(doc) = &app.doc else { return };
            let world = &doc.world;
            if (slope < 90.0 && world.height.slope(p[0], p[1]) > slope) || fb::near_map_edge(layer.edge_padding_m, world.meta.size_m(), p) || fb::in_clearing(layer.clearing_strength, layer.clearing_scale_m, layer.seed, p) || !keep.free(app, p) {
                continue;
            }
            let reach = gap.max(apart);
            let mut crowded = gone.iter().any(|(q, l)| *l == part && (q[0] - p[0]).hypot(q[1] - p[1]) < apart);
            world.objects.for_each_in(p[0] - reach, p[1] - reach, p[0] + reach, p[1] + reach, |id, o| {
                let d = (o.x - p[0]).hypot(o.z - p[1]);
                let path = world.objects.model_path(o);
                crowded |= (d < gap && crate::viewport::is_plant(path)) || (d < apart && !others.contains(&id) && own.contains(path));
            });
            if crowded {
                continue;
            }
            app.place_counter = app.place_counter.wrapping_add(1);
            let h = app.place_counter.wrapping_mul(2654435761);
            let Some((model, size)) = brush.pick_sized(h, layer.scale_min, layer.scale_max) else { break };
            if plant(app, model, p, size, h, part) {
                want -= 1;
            }
        }
    }
    // The edge as it now is, around the brush: the rest of the forest is out of its reach.
    if g.project.edges.enabled {
        let reach = edge_reach(&g) + radius;
        shape(app, [x - reach, z - reach, x + reach, z + reach]);
    }
}

/// How far in from the outline the edge reaches: its band, its rings, the wandering line and the blend.
fn edge_reach(g: &ForestGen) -> f32 {
    let e = &g.project.edges;
    (e.band_width_m.max(0.0) + e.jagged_m.max(0.0) + e.blend_inside_m.max(0.0)) as f32 + g.rings.iter().map(|r| r.width_m).sum::<f32>() + 1.0
}

/// Plants one tree, turned at random, as part of the stroke and of the forest being painted.
fn plant(app: &mut App, model: &str, p: [f32; 2], size: f32, seed: u32, part: Part) -> bool {
    let yaw = (seed.rotate_left(11) >> 7) as f32 / (u32::MAX >> 7) as f32 * 360.0;
    let Some((id, o)) = crate::viewport::insert_posed(app, model, p[0], p[1], None, yaw, size, false) else { return false };
    app.place_stroke.push((id, None, Some(o)));
    app.forest_tool.session.trees.push(Tree { id: Some(id), base: o, part });
    true
}

/// The first dab of a stroke: it carries on the forest painted before, unless the project or the
/// settings changed since, or a tree of that forest is no longer where it was left (an undo took
/// it away, say).
fn begin_stroke(app: &mut App) {
    let key = serde_json::to_string(&app.forest_tool.gen).unwrap_or_default();
    let Some(doc) = app.doc.as_ref() else { return };
    let revision = doc.history.revision;
    let world = &doc.world;
    let s = &mut app.forest_tool.session;
    let intact = s.trees.iter().all(|t| t.id.is_none_or(|id| world.objects.get(id).is_some_and(|o| o.x == t.base.x && o.z == t.base.z)));
    if s.revision != revision || s.key != key || !intact {
        *s = Session { key, revision, ..Default::default() };
    }
}

/// The end of a stroke: its zone joins the forest's, the ground under the trees is painted, and
/// all of it is one step to undo. The edge was shaped as the brush went.
pub(crate) fn finish(app: &mut App) {
    let radius = app.forest_tool.radius;
    let painted = !app.place_zone.is_empty() && app.place_stroke.iter().any(|e| e.1.is_none());
    if painted {
        let dabs: Vec<([f32; 2], f32)> = app.place_zone.iter().map(|c| (*c, radius)).collect();
        app.forest_tool.session.dabs.extend(dabs);
    }
    app.place_zone.clear();
    app.place_carry = 0.0;
    let change = std::mem::take(&mut app.place_stroke);
    let label = t("Paint forest");
    if change.is_empty() {
        // Called every frame the button is up: only a stroke of its own moves the forest on, so an
        // undo in between still ends it.
        return;
    }
    if let Some(doc) = &mut app.doc {
        doc.history.push(label.clone(), Change::Objects(change));
        doc.dirty.objects = true;
    }
    if painted && app.forest_tool.gen.ground.enabled {
        paint_ground(app, &label);
    }
    if let Some(doc) = &app.doc {
        if painted && app.forest_tool.session.revision != u64::MAX {
            app.forest_tool.session.revision = doc.history.revision;
        }
    }
}

/// Notes a change of an object in the stroke being painted: one entry per object, from what it
/// was before the stroke to what it is now.
fn record(stroke: &mut Vec<(u32, Option<Obj>, Option<Obj>)>, id: u32, before: Option<Obj>, after: Option<Obj>) {
    match stroke.iter().position(|e| e.0 == id) {
        Some(i) => {
            stroke[i].2 = after;
            if stroke[i].1.is_none() && stroke[i].2.is_none() {
                stroke.remove(i);
            }
        }
        None => stroke.push((id, before, after)),
    }
}

/// The options of the brush with the densities of its rings filled in, and the plants of each ring.
fn edge_gen(app: &mut App) -> (ForestGen, Vec<Option<Arc<ForestBrush>>>) {
    let mut g = app.forest_tool.gen.clone();
    let per_ha = app.forest_tool.density * 100.0;
    g.rings.retain(|r| !r.preset.is_empty() && r.width_m > 0.0);
    let rings: Vec<Option<Arc<ForestBrush>>> = g.rings.iter().map(|r| forest_brush_named(app, &r.preset)).collect();
    for (r, brush) in g.rings.iter_mut().zip(&rings) {
        if r.density_per_ha <= 0.0 { r.density_per_ha = brush.as_ref().map_or(per_ha, |b| b.density_per_ha); }
    }
    (g, rings)
}

/// The trees of the forest being painted that stand in `area` (min x, min z, max x, max z), as the
/// edge of everything painted so far wants them: inside, in the edge band (from an edge preset),
/// or gone; a tree the edge took away comes back when more painting puts it inside again.
fn shape(app: &mut App, area: [f32; 4]) {
    let (g, rings) = edge_gen(app);
    let per_ha = app.forest_tool.density * 100.0;
    let extra = fb::edge_extra(&g, per_ha);
    let edges: HashMap<String, Arc<ForestBrush>> = g.edge_presets.iter().filter(|e| !e.0.is_empty()).filter_map(|(n, _)| Some((n.clone(), forest_brush_named(app, n)?))).collect();
    let noise = dz_core::noise::Perlin::new(g.project.seed);
    let reach = edge_reach(&g);
    let mut session = std::mem::take(&mut app.forest_tool.session);
    // How deep each spot lies in everything painted, this stroke so far and strokes side by side
    // included; on a grid of its own around the brush, so trees far off never change.
    let radius = app.forest_tool.radius;
    let dabs: Vec<([f32; 2], f32)> = session.dabs.iter().copied().chain(app.place_zone.iter().map(|c| (*c, radius))).collect();
    let depths = fb::ZoneDepth::around(&dabs, area, reach);
    let mut stroke = std::mem::take(&mut app.place_stroke);
    let mut ours: HashSet<u32> = session.trees.iter().filter_map(|t| t.id).collect();
    if let Some(doc) = app.doc.as_mut() {
        let world = &mut doc.world;
        for tree in &mut session.trees {
            let b = tree.base;
            let p = [b.x, b.z];
            if p[0] < area[0] || p[0] > area[2] || p[1] < area[1] || p[1] > area[3] {
                continue;
            }
            let depth = depths.at(p);
            let fate = match (tree.part, &extra) {
                (Part::Forest, _) => fb::edge_fate(&g, per_ha, p, depth, &noise),
                (Part::Extra, Some((g, per_ha))) => match fb::edge_fate(g, *per_ha, p, depth, &noise) {
                    EdgeFate::Inside => EdgeFate::Gone,
                    f => f,
                },
                (Part::Layer(_), _) if fb::layer_stays(&g, p, depth, &noise) => EdgeFate::Inside,
                _ => EdgeFate::Gone,
            };
            // Next to trees that stood before, the forest goes on into them: no edge there.
            let joined = fate != EdgeFate::Inside && (tree.part, fate) != (Part::Extra, EdgeFate::Gone) && {
                let mut found = false;
                world.objects.for_each_in(p[0] - reach, p[1] - reach, p[0] + reach, p[1] + reach, |other, q| {
                    found |= !ours.contains(&other) && (q.x - p[0]).hypot(q.z - p[1]) <= reach && crate::viewport::is_plant(world.objects.model_path(q));
                });
                found
            };
            let want: Option<Obj> = match (fate, joined) {
                (_, true) if tree.part == Part::Extra => None,
                (_, true) | (EdgeFate::Inside, _) => Some(b),
                (EdgeFate::Gone, false) => None,
                (EdgeFate::Edge | EdgeFate::Ring(_), false) => {
                    let seed = (fb::chance(p) * u32::MAX as f32) as u32;
                    let plants = match fate {
                        EdgeFate::Ring(k) => rings[k].as_ref(),
                        _ => fb::edge_preset(&g, seed).and_then(|n| edges.get(n)),
                    };
                    match plants.and_then(|brush| brush.pick_sized(seed, g.project.scale_min, g.project.scale_max)) {
                        Some((model, size)) => {
                            let info = app.db.get(model);
                            let mut o = crate::viewport::posed_object(&world.height, &info, b.x, b.z, None, b.yaw, size, false);
                            o.model = world.objects.intern(model);
                            o.flags = b.flags;
                            Some(o)
                        }
                        None => Some(b),
                    }
                }
            };
            let now = tree.id.and_then(|id| world.objects.get(id).copied());
            match (tree.id, now, want) {
                (Some(id), Some(c), None) => {
                    world.objects.remove(id);
                    record(&mut stroke, id, Some(c), None);
                    tree.id = None;
                }
                (Some(id), Some(c), Some(w)) if c != w => {
                    world.objects.update(id, w);
                    record(&mut stroke, id, Some(c), Some(w));
                }
                (_, None, Some(w)) => {
                    let id = world.objects.insert(w);
                    ours.insert(id);
                    record(&mut stroke, id, None, Some(w));
                    tree.id = Some(id);
                }
                _ => {}
            }
        }
        doc.dirty.objects = true;
    }
    app.place_stroke = stroke;
    app.forest_tool.session = session;
}

/// Paints the ground under every tree of the forest being painted, as its own mask modifier.
fn paint_ground(app: &mut App, label: &str) {
    let ground = app.forest_tool.gen.ground.clone();
    let species = app.forest_tool.gen.project.species_layers.clone();
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    let objects: Vec<Obj> = app.forest_tool.session.trees.iter().filter_map(|t| world.objects.get(t.id?).copied()).collect();
    let models: Vec<String> = world.objects.models.iter().map(|m| m.path.clone()).collect();
    let stamps = crate::maskmods::forest_stamps(world, &app.library, &models, &objects, &ground, &species);
    if stamps.is_empty() {
        app.warn(t("The forest has no surface to paint under its trees: choose one in the generator"));
        return;
    }
    let tiles = dz_core::maskmod::stamp_tiles(&stamps, &ground.stamp, world.mask.width, world.mask.height, world.meta.size_m());
    let known = app.forest_tool.session.mask;
    if let Some(id) = crate::maskmods::store_in(app, known, None, dz_core::maskmod::MaskKind::Forest, label.to_string(), tiles) {
        app.forest_tool.session.mask = Some(id);
        if let Some(d) = app.doc.as_mut() {
            d.history.group_last(2, label.to_string());
        }
    }
}
