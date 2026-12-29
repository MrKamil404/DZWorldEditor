//! Where the surface, satellite and forest brushes paint: only on ground that meets conditions (height,
//! slope, hollows, wetness, water and roads near by), as the rules of the generators.
use crate::app::{App, Mode};
use crate::i18n::t;
use crate::library_ui::{condition_fields, ConditionField};
use crate::theme::{check_row, row, ValueField};
use dz_core::analysis::{downsample, Conditions, GroundMask, Landmarks, Needs, TerrainMaps, HOLLOW_RADIUS, MAX_SIDE};
use eframe::egui;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

/// The maps the conditions of the brushes need. They are worked out in the background once a
/// condition is switched on, and again when the terrain, water or roads change.
#[derive(Default)]
pub struct GroundMaps {
    maps: Arc<TerrainMaps>,
    /// What the maps were made from; see [`key`].
    key: u64,
    work: Option<(u64, Receiver<TerrainMaps>)>,
    /// The revisions the key was last worked out at, and the key.
    seen: Option<((u64, u64, Needs), u64)>,
}

/// Stands for everything the maps are made from.
fn key(app: &mut App, needs: Needs) -> Option<u64> {
    let d = app.doc.as_ref()?;
    let height = app.renderer.lock().unwrap().height_rev;
    let now = (height, d.history.revision, needs);
    if let Some((_, key)) = app.ground.seen.filter(|s| s.0 == now) {
        return Some(key);
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (height, d.world.meta.sea_level.to_bits(), needs.hollow, needs.wetness, needs.water, needs.roads).hash(&mut h);
    if needs.water {
        // Only water counts, so planting trees or placing houses leaves the maps as they are.
        let objects = &d.world.objects;
        let water: Vec<bool> = objects.models.iter().map(|m| dz_core::objects::is_water_model(&m.path)).collect();
        for (_, o) in objects.iter().filter(|(_, o)| water.get(o.model as usize) == Some(&true)) {
            (o.x.to_bits(), o.z.to_bits()).hash(&mut h);
        }
    }
    if needs.roads {
        for r in d.world.road_lines() {
            for p in &r.line {
                (p[0].to_bits(), p[1].to_bits()).hash(&mut h);
            }
        }
    }
    let key = h.finish();
    app.ground.seen = Some((now, key));
    Some(key)
}

/// Brings the maps up to date: in the background, or at once with `wait`. True once they are.
fn update(app: &mut App, wait: bool) -> bool {
    let mut needs = app.paint.conditions.needs().or(app.sat.conditions.needs()).or(app.forest_tool.gen.conditions.needs());
    if app.find.open {
        needs = needs.or(app.find.query.ground.needs());
    }
    if !needs.any() {
        return true;
    }
    let Some(key) = key(app, needs) else { return false };
    while app.ground.key != key {
        if let Some((made, rx)) = app.ground.work.take() {
            let done = if wait { rx.recv().map_err(|_| TryRecvError::Disconnected) } else { rx.try_recv() };
            match done {
                Ok(maps) => (app.ground.maps, app.ground.key) = (Arc::new(maps), made),
                Err(TryRecvError::Empty) => {
                    app.ground.work = Some((made, rx));
                    return false;
                }
                Err(TryRecvError::Disconnected) => return false,
            }
            continue;
        }
        let Some(d) = &app.doc else { return false };
        let marks = if needs.water || needs.roads { Landmarks::of(&d.world) } else { Default::default() };
        let (small, sea) = (downsample(&d.world.height, MAX_SIDE), d.world.meta.sea_level);
        let (tx, rx) = channel();
        let ctx = app.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(TerrainMaps::of(&small, sea, &marks, needs, HOLLOW_RADIUS));
            ctx.request_repaint();
        });
        app.ground.work = Some((key, rx));
    }
    true
}

/// Keeps the maps ready while one of the brushes is in use, so a stroke starts at once.
pub fn keep(app: &mut App) {
    if matches!(app.mode, Mode::Paint | Mode::Satellite | Mode::Forest) || app.find.open {
        update(app, false);
    }
}

/// The maps that testing these conditions needs.
pub fn maps(app: &mut App, conditions: &Conditions) -> Arc<TerrainMaps> {
    if conditions.needs().any() {
        update(app, true);
    }
    app.ground.maps.clone()
}

/// The maps that testing these conditions needs, or `None` while they are worked out.
pub fn ready(app: &mut App, conditions: &Conditions) -> Option<Arc<TerrainMaps>> {
    (!conditions.needs().any() || update(app, false)).then(|| app.ground.maps.clone())
}

/// Where a stroke with these conditions may paint on an image of the map of `width` by `height`
/// pixels; `None` for everywhere.
pub fn mask(app: &mut App, conditions: &Conditions, width: usize, height: usize) -> Option<GroundMask> {
    if conditions.is_empty() {
        return None;
    }
    Some(GroundMask::new(conditions.clone(), maps(app, conditions), width, height))
}

/// Tells that a stroke or fill with conditions painted nothing.
pub fn warn_nothing(app: &mut App) {
    app.warn(t("Nothing was painted: no ground here meets the conditions of the brush"));
}

/// How many ground conditions are currently switched on.
pub fn active_count(c: &Conditions) -> usize {
    [c.height.is_some(), c.slope.is_some(), c.hollow.is_some(), c.wetness.is_some(), c.water_dist.is_some(), c.road_dist.is_some()]
        .into_iter()
        .filter(|&b| b)
        .count()
}

/// The conditions of the brush in its panel.
pub fn panel(app: &App, ui: &mut egui::Ui, c: &mut Conditions) {
    // The tick shows that the brush has conditions while they are folded away.
    let title = t("Paint only where") + if c.is_empty() { "" } else { " ✔" };
    crate::theme::subsection(ui, &title, !c.is_empty(), |ui| {
        conditions(app, ui, c);
        if !c.is_empty() {
            crate::theme::slider_field(ui, &t("Ragged edges"), ValueField::new(&mut c.edge_noise, 0.0..=50.0).suffix(" m"));
        }
    });
}

/// The conditions on the ground, one under the other. Beside the switch of each stands what the
/// ground under the cursor is like, which helps to choose its range.
pub fn conditions(app: &App, ui: &mut egui::Ui, c: &mut Conditions) {
    let heights = app.doc.as_ref().map_or([0.0, 100.0], |d| d.height_range);
    let here = app.cursor_ground.zip(app.doc.as_ref()).map(|(p, d)| {
        let (x, z, m) = (p[0], p[2], &app.ground.maps);
        let known = |map: &[f32], v: f32, text: String| if map.is_empty() || v > 1e9 { String::new() } else { text };
        let (hollow, wet, water, road) = (m.hollow_at(x, z), m.wetness_at(x, z), m.water_dist_at(x, z), m.road_dist_at(x, z));
        [
            format!("{:.0}", d.world.height.sample(x, z)),
            format!("{:.0}", d.world.height.slope(x, z)),
            known(&m.hollow, hollow, format!("{hollow:.1}")),
            known(&m.wetness, wet, format!("{wet:.2}")),
            known(&m.water_dist, water, format!("{water:.0}")),
            known(&m.road_dist, road, format!("{road:.0}")),
        ]
    }).unwrap_or_default();
    // Height and slope are read apart from the rest, which generators have too.
    let (mut height, mut slope) = (c.height, c.slope);
    let own = [
        ConditionField { label: t("Height m"), hint: t("How high the ground lies, in metres above 0."), value: &mut height, default: [0.0, 100.0], bounds: heights[0].floor()..=heights[1].ceil(), speed: 1.0 },
        ConditionField { label: t("Slope °"), hint: t("How steep the ground is: 0 flat, 90 a wall."), value: &mut slope, default: [0.0, 15.0], bounds: 0.0..=90.0, speed: 0.5 },
    ];
    for (f, here) in own.into_iter().chain(condition_fields(c)).zip(here) {
        condition(ui, f, &here);
    }
    (c.height, c.slope) = (height, slope);
}

/// One condition: its switch, and once it is on its range in two fields.
pub fn condition(ui: &mut egui::Ui, f: ConditionField, here: &str) {
    let mut on = f.value.is_some();
    let right = ui.max_rect().right() - 6.0;
    let hint = if here.is_empty() { f.hint } else { format!("{}\n{}", f.hint, t("The number on the right is the ground under the cursor.")) };
    let resp = check_row(ui, &mut on, &f.label).on_hover_text(hint);
    ui.painter().text(egui::pos2(right, resp.rect.center().y), egui::Align2::RIGHT_CENTER, here, egui::FontId::proportional(12.5), crate::theme::pal().text_dim);
    if resp.changed() {
        *f.value = on.then_some(f.default);
    }
    let Some(range) = f.value else { return };
    // Distances matter most close by.
    let log = *f.bounds.end() > 1000.0 && *f.bounds.start() >= 0.0;
    row(ui, &format!("{} – {}", t("from"), t("to")), |ui| range_fields(ui, range, f.bounds, log));
}

/// The two ends of a range in one row; the end that is moved pushes the other along.
pub fn range_fields(ui: &mut egui::Ui, [lo, hi]: &mut [f32; 2], bounds: std::ops::RangeInclusive<f32>, log: bool) {
    let gap = ui.spacing().item_spacing.x;
    ui.spacing_mut().slider_width = (ui.available_width() - gap) / 2.0 - 40.0;
    let low = ui.add(ValueField::new(lo, bounds.clone()).logarithmic(log));
    let high = ui.add(ValueField::new(hi, bounds).logarithmic(log));
    if low.changed() { *hi = hi.max(*lo); }
    if high.changed() { *lo = lo.min(*hi); }
}
