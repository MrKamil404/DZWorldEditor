//! Signs and signals beside generated roads and railways: the game's own models
//! (`dz\structures\signs\traffic`, `dz\structures\signs\misc`, `dz\structures\residential\misc`,
//! `dz\structures\rail\misc`) standing where a road or track comes to a junction, switch or level
//! crossing, facing the coming driver, and moving with the road. They go into the map as objects
//! of their models, as any placed object.
//!
//! What the game's traffic signs are (from their textures): `sign_priority` give way (A-7),
//! `sign_stop_new` stop (B-20), `sign_main_new` priority road (D-1), `sign_main_end` its end
//! (D-2), `sign_crossRoadMain` crossroads with a minor road (A-6a); the ones without `_new` (or,
//! for give way, with it) are the worn versions. Their face looks along the model's -Z, its
//! pole stands at the model's middle, so a sign turned by yaw (clockwise, as Terrain Builder
//! turns objects) faces along (-sin yaw, -cos yaw).

use super::structure::{Decks, Ground, KERB};
use super::{add, cross, left, mul, rail, sub, Layout, Marking, NetEdge, RoadNet, RoadSign, RoadStyle, P};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Folder of the game's traffic signs.
const TRAFFIC: &str = "dz\\structures\\signs\\traffic";

/// Built-in sign & signal presets offered by name: `(display name, model path or stem in TRAFFIC)`.
pub const PRESETS: &[(&str, &str)] = &[
    ("Give way (A-7)", "sign_priority"),
    ("Give way, worn (A-7)", "sign_priority_new"),
    ("Stop (B-20)", "sign_stop_new"),
    ("Stop, worn (B-20)", "sign_stop"),
    ("Priority road (D-1)", "sign_main_new"),
    ("Priority road, worn (D-1)", "sign_main"),
    ("End of priority road (D-2)", "sign_main_end"),
    ("Crossroads with a minor road (A-6a)", "sign_crossRoadMain"),
    ("Other danger (A-30)", "sign_danger"),
    ("No entry (B-2)", "sign_noDriving_new"),
    ("One way (D-3)", "sign_oneWay"),
    ("Pedestrian crossing (D-6)", "sign_pedCrossing"),
    ("Traffic lights", "dz\\structures\\residential\\misc\\misc_trafficlights.p3d"),
    ("Railway signal", "dz\\structures\\rail\\misc\\rail_signals.p3d"),
    ("Railway crossing barrier", "dz\\structures\\rail\\misc\\rail_crossing_barrier.p3d"),
    ("Railway crossing (main)", "dz\\structures\\signs\\misc\\sign_rail_crossing25.p3d"),
    ("Railway crossing (minor)", "dz\\structures\\signs\\misc\\sign_rail_crossing_minor.p3d"),
    ("Railway crossing ahead", "sign_train"),
    ("Railway crossing ahead (unguarded)", "sign_train2"),
    ("Railway crossing 80 m", "sign_railcross_80m"),
    ("Railway crossing 160 m", "sign_railcross_160m"),
    ("Railway crossing 240 m", "sign_railcross_240m"),
];

/// The work drive path of a preset's model. Accepts either a bare stem in `TRAFFIC` or a full
/// work-drive relative `.p3d` path.
pub fn preset_model(file: &str) -> String {
    if file.contains('\\') || file.contains('/') || file.to_ascii_lowercase().ends_with(".p3d") {
        file.replace('/', "\\")
    } else {
        format!("{TRAFFIC}\\{file}.p3d")
    }
}

/// The name of the preset a model is, if it is one.
pub fn preset_name(model: &str) -> Option<&'static str> {
    PRESETS.iter().find(|(_, f)| preset_model(f).eq_ignore_ascii_case(model.trim())).map(|(n, _)| *n)
}

/// Default clockwise turn (degrees) needed so `model` faces the oncoming driver.
/// Standard `dz\structures\signs\traffic\sign_*.p3d` models face `-Z` (`0°`), whereas
/// `Misc_TrafficLights.p3d` is authored facing `-X` and needs `+90°`.
pub fn default_turn(model: &str) -> f32 {
    let low = model.to_ascii_lowercase();
    if low.contains("misc_trafficlights") {
        90.0
    } else {
        0.0
    }
}

/// Angle in degrees for `MarkPlace::angle` so an entry line on `arm` lies strictly square
/// across the incoming lane instead of tilting along an oblique crossing road.
fn square_angle(arm: &super::JunctionArm) -> f32 {
    let a = arm.mark_along;
    let l = left(arm.out);
    let target = if super::dot(a, l) >= 0.0 { l } else { mul(l, -1.0) };
    let deg = cross(a, target).atan2(super::dot(a, target)).to_degrees();
    ((deg.clamp(-60.0, 60.0) * 10.0).round() / 10.0) as f32
}

/// An existing traffic sign or signal model discovered on the work drive.
#[derive(Clone, Debug, PartialEq)]
pub struct GameSign {
    pub name: String,
    pub model: String,
}

fn nice_sign_name(stem: &str) -> String {
    let raw = stem
        .strip_prefix("sign_")
        .or_else(|| stem.strip_prefix("Sign_"))
        .or_else(|| stem.strip_prefix("Misc_"))
        .or_else(|| stem.strip_prefix("misc_"))
        .unwrap_or(stem);
    let mut out = String::new();
    for (i, ch) in raw.chars().enumerate() {
        if ch == '_' {
            out.push(' ');
        } else if ch.is_uppercase() && i > 0 && !out.ends_with(' ') {
            out.push(' ');
            out.push(ch.to_ascii_lowercase());
        } else if i == 0 {
            out.push(ch.to_ascii_uppercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Scans vanilla traffic sign & railway crossing models on `root` that are not already in
/// [`PRESETS`].
pub fn scan_game_signs(root: &std::path::Path) -> Vec<GameSign> {
    let folders: &[(&str, Option<&str>)] = &[
        (TRAFFIC, None),
        ("dz\\structures\\signs\\misc", Some("sign_rail")),
        ("dz\\structures_bliss\\signs\\misc", Some("sign_rail")),
    ];
    let mut out: Vec<GameSign> = Vec::new();
    for &(folder, prefix) in folders {
        let dir = root.join(folder.replace('\\', "/"));
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() || !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("p3d")) {
                continue;
            }
            let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
            if let Some(pref) = prefix {
                if !stem.to_ascii_lowercase().starts_with(pref) {
                    continue;
                }
            }
            let model = format!("{folder}\\{stem}.p3d");
            if preset_name(&model).is_some() {
                continue;
            }
            out.push(GameSign { name: nice_sign_name(&stem), model });
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

/// Builds a [`GameSign`] from a `.p3d` file chosen on the work drive `root`.
pub fn sign_from_file(root: &std::path::Path, file: &std::path::Path) -> Option<GameSign> {
    if !file.extension().is_some_and(|x| x.eq_ignore_ascii_case("p3d")) {
        return None;
    }
    let stem = file.file_stem()?.to_string_lossy().to_string();
    let rel = file.strip_prefix(root).unwrap_or(file).to_string_lossy().replace('/', "\\");
    Some(GameSign { name: nice_sign_name(&stem), model: crate::objects::ObjectStore::normalize_path(&rel) })
}

/// Settings for automatic placement of road signs, traffic lights, railway signals and level
/// crossing signs across a generated road network (or a single node).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoSignConfig {
    /// Place priority / give-way signs at road junctions according to road priority.
    pub junction_signs: bool,
    /// Model placed on the main / through road at a junction (empty = none).
    pub priority_model: String,
    /// Model placed on minor / side roads entering a junction (empty = none).
    pub minor_model: String,
    /// Also paint Stop or Give Way entry lines on minor paved arms that have no line yet.
    pub add_entry_lines: bool,
    /// Place traffic lights at larger paved junctions (`arms >= traffic_lights_min_arms`).
    pub traffic_lights: bool,
    /// Minimum number of paved road arms at a junction to receive traffic lights (3 or 4).
    pub traffic_lights_min_arms: usize,
    /// Model for traffic lights.
    pub traffic_light_model: String,
    /// Place railway semaphores/signals at railway switches (nodes with 3+ rail arms).
    pub rail_signals: bool,
    /// Model for railway signals.
    pub rail_signal_model: String,
    /// Place signs (and optional barriers / distance markers) where roads cross railways.
    pub rail_crossings: bool,
    /// Primary crossing sign placed right before the tracks (St. Andrew's cross).
    pub crossing_sign_model: String,
    /// Optional barrier placed beside the road at the crossing (empty = none).
    pub crossing_barrier_model: String,
    /// Also place 80 m / 160 m / 240 m advance crossing markers when the road is long enough.
    pub crossing_advance_markers: bool,
    /// Replace signs already on the affected arms instead of only filling empty ones.
    pub replace_existing: bool,
}

impl Default for AutoSignConfig {
    fn default() -> Self {
        Self {
            junction_signs: true,
            priority_model: preset_model("sign_main_new"),
            minor_model: preset_model("sign_priority"),
            add_entry_lines: true,
            traffic_lights: false,
            traffic_lights_min_arms: 4,
            traffic_light_model: preset_model("dz\\structures\\residential\\misc\\misc_trafficlights.p3d"),
            rail_signals: true,
            rail_signal_model: preset_model("dz\\structures\\rail\\misc\\rail_signals.p3d"),
            rail_crossings: true,
            crossing_sign_model: preset_model("dz\\structures\\signs\\misc\\sign_rail_crossing25.p3d"),
            crossing_barrier_model: String::new(),
            crossing_advance_markers: true,
            replace_existing: false,
        }
    }
}

/// Summary of what [`auto_place`] added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoSignReport {
    pub signs_added: usize,
    pub lines_added: usize,
}

/// Automatically places junction priority signs, traffic lights, railway signals and level
/// crossing signs on `net`. Pass `only_node = Some(id)` to apply only to one node, or `None` for
/// the whole network.
pub fn auto_place(
    net: &mut RoadNet,
    styles: &HashMap<String, RoadStyle>,
    cfg: &AutoSignConfig,
    only_node: Option<u64>,
) -> AutoSignReport {
    let lay = super::layout(net, styles);
    let mut report = AutoSignReport::default();
    let is_paved = |fam: &str| styles.get(fam).map_or_else(|| super::junction::paved(fam), |s| s.paved);
    let edge_len = |edge_id: u64| lay.edges.iter().find(|s| s.edge == edge_id).map_or(0.0, |s| s.length());

    // Helper: push a sign onto `(edge_id, node_id)` if not already present (respecting replace_existing).
    let mut cleared: std::collections::HashSet<(u64, u64)> = std::collections::HashSet::new();
    let mut put_sign = |net: &mut RoadNet, edge_id: u64, node_id: u64, sign: RoadSign| {
        if sign.model.trim().is_empty() {
            return;
        }
        let mut list = net.signs(edge_id, node_id);
        if cfg.replace_existing && cleared.insert((edge_id, node_id)) {
            list.clear();
        }
        if !cfg.replace_existing && !cleared.contains(&(edge_id, node_id)) && !list.is_empty() {
            // Keep existing manually placed signs untouched unless we already started populating this arm.
            return;
        }
        cleared.insert((edge_id, node_id));
        if !list.iter().any(|s| s.model.eq_ignore_ascii_case(&sign.model) && (s.back - sign.back).abs() < 1.0) {
            list.push(sign);
            net.set_signs(edge_id, node_id, list);
            report.signs_added += 1;
        }
    };

    // 1. Road junctions: traffic lights or priority / give-way signs.
    for j in &lay.junctions {
        if only_node.is_some_and(|n| n != j.node) {
            continue;
        }
        let paved_arms = j.arms.iter().filter(|a| is_paved(&a.family)).count();
        let use_lights = cfg.traffic_lights
            && !cfg.traffic_light_model.trim().is_empty()
            && paved_arms >= cfg.traffic_lights_min_arms.max(3);

        if use_lights {
            for arm in &j.arms {
                if !is_paved(&arm.family) {
                    continue;
                }
                let sign = RoadSign { back: 1.5, out: 0.7, ..RoadSign::new(&cfg.traffic_light_model) };
                put_sign(net, arm.edge, j.node, sign);
                if cfg.add_entry_lines && (cfg.replace_existing || !net.has_entry_line(arm.edge, j.node)) {
                    net.set_marking(arm.edge, j.node, Marking::Stop);
                    let place = super::MarkPlace { offset: 1.5, angle: square_angle(arm), ..Default::default() };
                    net.set_mark_place(arm.edge, j.node, place);
                    report.lines_added += 1;
                }
            }
            continue;
        }

        if !cfg.junction_signs {
            continue;
        }
        let minor_is_stop = cfg.minor_model.to_ascii_lowercase().contains("stop");
        for (k, arm) in j.arms.iter().enumerate() {
            let is_main = k == j.main || Some(k) == j.through;
            if is_main {
                if cfg.replace_existing && net.has_entry_line(arm.edge, j.node) {
                    // Priority road should never keep a stale Stop/Give-Way line.
                    net.set_marking(arm.edge, j.node, Marking::None);
                }
                if is_paved(&arm.family) && !cfg.priority_model.trim().is_empty() {
                    let sign = RoadSign { back: 2.0, out: 0.6, ..RoadSign::new(&cfg.priority_model) };
                    put_sign(net, arm.edge, j.node, sign);
                }
            } else if !cfg.minor_model.trim().is_empty() {
                let sign = RoadSign { back: 1.2, out: 0.6, ..RoadSign::new(&cfg.minor_model) };
                put_sign(net, arm.edge, j.node, sign);
                if cfg.add_entry_lines && is_paved(&arm.family) && (cfg.replace_existing || !net.has_entry_line(arm.edge, j.node)) {
                    let m = if minor_is_stop { Marking::Stop } else { Marking::GiveWayTriangles };
                    net.set_marking(arm.edge, j.node, m);
                    net.set_mark_place(arm.edge, j.node, super::MarkPlace { angle: square_angle(arm), ..Default::default() });
                    report.lines_added += 1;
                }
            }
        }
    }

    // 2. Railway switches (3+ rail arms at a node) and road–rail level crossings.
    let node_ids: Vec<u64> = match only_node {
        Some(id) => vec![id],
        None => net.nodes.iter().map(|n| n.id).collect(),
    };
    for node_id in node_ids {
        let incident: Vec<(u64, String)> = net
            .edges
            .iter()
            .filter(|e| e.a == node_id || e.b == node_id)
            .map(|e| (e.id, e.family.clone()))
            .collect();
        if incident.is_empty() {
            continue;
        }
        let rail_arms: Vec<u64> = incident.iter().filter(|(_, f)| rail::is_rail(f)).map(|(id, _)| *id).collect();

        // Railway switch / turnout signals: keep each signal clear of adjacent converging tracks
        // by stepping back or moving to the outer side of a narrow diverging pair.
        if cfg.rail_signals && rail_arms.len() >= 3 && !cfg.rail_signal_model.trim().is_empty() {
            let rail_shapes: Vec<(u64, &super::EdgeShape, bool)> = rail_arms
                .iter()
                .filter_map(|&eid| {
                    let e = net.edge(eid)?;
                    let s = lay.edges.iter().find(|s| s.edge == eid)?;
                    Some((eid, s, e.a == node_id))
                })
                .collect();
            for &(eid, shape, starts) in &rail_shapes {
                let len_m = shape.length();
                if len_m < 4.0 {
                    continue;
                }
                let max_d = (len_m - 2.0).min(42.0);
                let out_off = 0.45f64;
                let probe = |d: f64, use_left: bool| -> (f64, bool) {
                    let s = if starts { d } else { len_m - d };
                    let (p, h) = shape.curve.at(s);
                    let out_dir = if starts { h } else { mul(h, -1.0) };
                    let side = if use_left { mul(left(out_dir), -1.0) } else { left(out_dir) };
                    let at = add(p, mul(side, shape.half + out_off));
                    let clear = rail_shapes
                        .iter()
                        .filter(|(oid, _, _)| *oid != eid)
                        .all(|(_, os, _)| os.curve.nearest(at).0 >= os.half + 0.9);
                    (d, clear)
                };
                // Prefer the standard right side (`left = false`); fall back to the outer left side
                // when two diverging branches sit close together on the right.
                let mut chosen: Option<(f64, bool)> = None;
                let mut d = 7.0f64.min(max_d);
                while d <= max_d + 1e-6 {
                    if probe(d, false).1 {
                        chosen = Some((d, false));
                        break;
                    }
                    d += 2.0;
                }
                if chosen.is_none_or(|(cd, _)| cd > 20.0) {
                    let mut dl = 7.0f64.min(max_d);
                    while dl <= max_d + 1e-6 {
                        if probe(dl, true).1 {
                            if chosen.is_none_or(|(cd, _)| dl + 4.0 < cd) {
                                chosen = Some((dl, true));
                            }
                            break;
                        }
                        dl += 2.0;
                    }
                }
                let (back_d, use_left) = chosen.unwrap_or(((len_m * 0.25).clamp(4.0, 12.0), false));
                let sign = RoadSign { back: back_d as f32, out: out_off as f32, left: use_left, ..RoadSign::new(&cfg.rail_signal_model) };
                put_sign(net, eid, node_id, sign);
            }
        }
    }

    // 3. Road–rail level crossings (both shared nodes AND mid-edge 2D crossings).
    if cfg.rail_crossings {
        let crossings = rail::road_rail_crossings(net, &lay, styles);
        let mut seen_approaches: std::collections::HashSet<(u64, u64, i32)> = std::collections::HashSet::new();
        for c in &crossings {
            if let Some(node_id) = c.shared_node {
                if only_node.is_some_and(|n| n != node_id) {
                    continue;
                }
                if !seen_approaches.insert((c.road_edge, node_id, 0)) {
                    continue;
                }
                let len_m = edge_len(c.road_edge);
                let base_back = (c.road_half_span + 2.0) as f32;
                if !cfg.crossing_sign_model.trim().is_empty() {
                    let sign = RoadSign { back: base_back, out: 0.6, ..RoadSign::new(&cfg.crossing_sign_model) };
                    put_sign(net, c.road_edge, node_id, sign);
                }
                if !cfg.crossing_barrier_model.trim().is_empty() {
                    let barrier = RoadSign { back: base_back + 2.0, out: 0.4, ..RoadSign::new(&cfg.crossing_barrier_model) };
                    put_sign(net, c.road_edge, node_id, barrier);
                }
                if cfg.crossing_advance_markers {
                    for (dist, stem) in [(80.0, "sign_railcross_80m"), (160.0, "sign_railcross_160m"), (240.0, "sign_railcross_240m")] {
                        if len_m >= dist + 8.0 {
                            let marker = RoadSign { back: dist as f32, out: 0.7, ..RoadSign::new(&preset_model(stem)) };
                            put_sign(net, c.road_edge, node_id, marker);
                        }
                    }
                }
            } else if only_node.is_none() {
                // Mid-edge crossing: place crossing signs on BOTH approaches along the road edge.
                let Some(edge) = net.edge(c.road_edge).cloned() else { continue };
                let len_m = edge_len(c.road_edge);
                let pad = c.road_half_span + 2.0;
                // Approach from `edge.a` -> stored on `edge.b` at `back = (len_m - road_s) + pad`.
                // Approach from `edge.b` -> stored on `edge.a` at `back = road_s + pad`.
                let approaches = [
                    (edge.b, len_m - c.road_s, c.road_s),
                    (edge.a, c.road_s, len_m - c.road_s),
                ];
                for (anchor_node, offset_from_anchor, avail_before) in approaches {
                    let key_q = (offset_from_anchor * 0.5).round() as i32;
                    if !seen_approaches.insert((c.road_edge, anchor_node, key_q)) {
                        continue;
                    }
                    if avail_before >= pad + 1.0 && !cfg.crossing_sign_model.trim().is_empty() {
                        let sign = RoadSign { back: (offset_from_anchor + pad) as f32, out: 0.6, ..RoadSign::new(&cfg.crossing_sign_model) };
                        put_sign(net, c.road_edge, anchor_node, sign);
                    }
                    if avail_before >= pad + 3.0 && !cfg.crossing_barrier_model.trim().is_empty() {
                        let barrier = RoadSign { back: (offset_from_anchor + pad + 2.0) as f32, out: 0.4, ..RoadSign::new(&cfg.crossing_barrier_model) };
                        put_sign(net, c.road_edge, anchor_node, barrier);
                    }
                    if cfg.crossing_advance_markers {
                        for (dist, stem) in [(80.0, "sign_railcross_80m"), (160.0, "sign_railcross_160m"), (240.0, "sign_railcross_240m")] {
                            if avail_before >= dist + 8.0 {
                                let marker = RoadSign { back: (offset_from_anchor + dist) as f32, out: 0.7, ..RoadSign::new(&preset_model(stem)) };
                                put_sign(net, c.road_edge, anchor_node, marker);
                            }
                        }
                    }
                }
            }
        }
    }

    report
}

/// A sign where it stands: its model, its place on the map, its height over the ground (on
/// bridges and in tunnels) and its yaw (degrees, clockwise).
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedSign {
    pub model: String,
    pub x: f32,
    pub z: f32,
    pub elevation: f32,
    pub yaw: f32,
}

/// Whether 2D point `p` lies inside the simple polygon `poly`.
fn point_in_poly(poly: &[P], p: P) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Shortest distance from 2D point `p` to any edge of `poly`.
fn dist_to_poly_edges(poly: &[P], p: P) -> f64 {
    let mut best = f64::MAX;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let ab = sub(b, a);
        let l2 = super::dot(ab, ab);
        let t = if l2 < 1e-12 { 0.0 } else { (super::dot(sub(p, a), ab) / l2).clamp(0.0, 1.0) };
        let q = add(a, mul(ab, t));
        let d = super::len(sub(p, q));
        if d < best {
            best = d;
        }
    }
    best
}

/// Metres before the track (beyond the railway, along the road) the railway crossing signs
/// stand.
const CROSSING_SIGN_BACK: f64 = 3.0;

/// The railway crossing signs (St Andrew's crosses) that stand by themselves where roads cross
/// railways: on the right of each way the road comes to the track, a little before it, the
/// main one by paved roads and the minor one by the others, and the posts 80, 160 and 240 m
/// before it (`sign_railcross_*m`, G-1) where the road runs that far to it. None where the road is set not to
/// have them (`no_crossing_signs`), or where a railway crossing sign of the road already stands
/// close by (`signs`, as placed).
pub fn crossing_signs(net: &RoadNet, lay: &Layout, styles: &HashMap<String, RoadStyle>, signs: &[PlacedSign]) -> Vec<PlacedSign> {
    if !net.edges.iter().any(|e| rail::is_rail(&e.family)) {
        return Vec::new();
    }
    let shape_of: HashMap<u64, usize> = lay.edges.iter().enumerate().map(|(i, s)| (s.edge, i)).collect();
    let mut adj: HashMap<u64, Vec<&NetEdge>> = HashMap::new();
    for e in &net.edges {
        if e.a != e.b {
            adj.entry(e.a).or_default().push(e);
            adj.entry(e.b).or_default().push(e);
        }
    }
    let posts = ["sign_railcross_80m", "sign_railcross_160m", "sign_railcross_240m"].map(preset_model);
    let main_cross = preset_model("dz\\structures\\signs\\misc\\sign_rail_crossing25.p3d");
    let minor_cross = preset_model("dz\\structures\\signs\\misc\\sign_rail_crossing_minor.p3d");
    let mut out: Vec<PlacedSign> = Vec::new();
    let mut seen: std::collections::HashSet<(usize, i64)> = std::collections::HashSet::new();
    for c in rail::road_rail_crossings(net, lay, styles) {
        let shape = &lay.edges[c.road_idx];
        let Some(edge) = net.edge(shape.edge) else { continue };
        if edge.no_crossing_signs || edge.bridge.is_some() || edge.tunnel.is_some() {
            continue;
        }
        if !seen.insert((c.road_idx, (c.road_s * 0.5).round() as i64)) {
            continue;
        }
        let paved = styles.get(&edge.family).map_or_else(|| super::junction::paved(&edge.family), |s| s.paved);
        let model = if paved { main_cross.as_str() } else { minor_cross.as_str() };
        // Coming along the road (1) and against it (-1): the cross before the track, and the
        // posts that count down to it (G-1a, b, c) where the road runs that far to it.
        let signs_of = [(model, c.road_half_span + CROSSING_SIGN_BACK, "sign_rail_crossing"), (posts[0].as_str(), 80.0, "sign_railcross_80m"), (posts[1].as_str(), 160.0, "sign_railcross_160m"), (posts[2].as_str(), 240.0, "sign_railcross_240m")];
        for way in [-1.0, 1.0] {
            for &(model, back_m, kind) in &signs_of {
                let Some((p, back, half)) = along_road(net, lay, &shape_of, &adj, c.road_idx, c.road_s, way, back_m) else { continue };
                let at = add(p, mul(left(back), half + 0.6));
                let near = |q: &PlacedSign| q.model.to_ascii_lowercase().contains(kind) && super::len(sub([q.x as f64, q.z as f64], at)) < 8.0;
                if signs.iter().any(near) || out.iter().any(near) {
                    continue;
                }
                let yaw = (-back[0]).atan2(-back[1]).to_degrees() + default_turn(model) as f64;
                out.push(PlacedSign { model: model.to_string(), x: at[0] as f32, z: at[1] as f32, elevation: 0.0, yaw: yaw.rem_euclid(360.0) as f32 });
            }
        }
    }
    out
}

/// The point `dist` metres from `s` along the road `lay.edges[idx]`, going towards its start
/// (`way` -1) or its end (1), on into the next part of the same road where a point joins just
/// the two (not at a junction, a railway, a bridge or a tunnel): the point, the way it went there,
/// and the road's half width there. None where the road does not run that far.
#[allow(clippy::too_many_arguments)]
fn along_road(net: &RoadNet, lay: &Layout, shape_of: &HashMap<u64, usize>, adj: &HashMap<u64, Vec<&NetEdge>>, mut idx: usize, mut s: f64, mut way: f64, mut dist: f64) -> Option<(P, P, f64)> {
    for _ in 0..64 {
        let shape = &lay.edges[idx];
        let room = if way < 0.0 { s - shape.from } else { shape.to - s };
        if dist <= room {
            let (p, h) = shape.curve.at(s + way * dist);
            return Some((p, mul(h, way), shape.half));
        }
        dist -= room.max(0.0);
        let edge = net.edge(shape.edge)?;
        let node = if way < 0.0 { edge.a } else { edge.b };
        let at_node = adj.get(&node)?;
        if at_node.len() != 2 {
            return None;
        }
        let next = at_node.iter().copied().find(|e| e.id != edge.id)?;
        if rail::is_rail(&next.family) || next.bridge.is_some() || next.tunnel.is_some() {
            return None;
        }
        idx = *shape_of.get(&next.id)?;
        let shape = &lay.edges[idx];
        (s, way) = if next.a == node { (shape.from, 1.0) } else { (shape.to, -1.0) };
    }
    None
}

/// Every sign of the network where it stands, by the layout made for it and the ground round its
/// bridges and tunnels, and the railway crossing signs that stand by themselves.
pub fn placed(net: &RoadNet, lay: &Layout, ground: &Ground) -> Vec<PlacedSign> {
    let styles = super::styles(None, net);
    placed_with_styles(net, lay, &styles, ground, None)
}

/// The same, using `styles` so custom road types keep their paved / unpaved crossing signs, with
/// the crash barriers of motorways, which stand on embankments of `land`.
pub fn placed_with_styles(net: &RoadNet, lay: &Layout, styles: &HashMap<String, RoadStyle>, ground: &Ground, land: Option<&crate::terrain::Heightmap>) -> Vec<PlacedSign> {
    let mut out = placed_by_hand(net, lay, ground);
    let crossing = crossing_signs(net, lay, styles, &out);
    out.extend(crossing);
    out.extend(super::motorway::barriers(net, lay, land));
    out
}

/// The signs set on the roads of the network, where they stand.
fn placed_by_hand(net: &RoadNet, lay: &Layout, ground: &Ground) -> Vec<PlacedSign> {
    let mut out = Vec::new();
    let decks = Decks::of(net, lay, ground);
    for (i, shape) in lay.edges.iter().enumerate() {
        let Some(edge) = net.edge(shape.edge) else { continue };
        let length = shape.curve.length();
        for (starts, signs) in [(true, &edge.signs_a), (false, &edge.signs_b)] {
            if signs.is_empty() {
                continue;
            }
            let node = if starts { edge.a } else { edge.b };
            // Where the road enters the junction there, if it is one: the line across it.
            let junction = lay.junctions.iter().find(|j| j.node == node);
            let arm = junction.and_then(|j| j.arms.iter().find(|a| a.index == i && a.starts == starts));
            let line = arm.map_or(0.0, |a| a.join + a.mark_place.offset.max(0.0) as f64);
            let cut = if starts { shape.from } else { length - shape.to };
            let outline: Vec<P> = junction.map_or(Vec::new(), |j| j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect());
            for sign in signs {
                let mut d = (line + sign.back as f64).clamp(0.0, length);
                let out_margin = sign.out.max(0.0) as f64;
                let clear_dist = (out_margin * 0.65).clamp(0.25, 0.8);
                let eval_at = |dist: f64| -> (P, P, P, f64) {
                    let s = if starts { dist } else { length - dist };
                    let (p, h) = shape.curve.at(s);
                    let out_dir = if starts { h } else { mul(h, -1.0) };
                    let side = if sign.left { mul(left(out_dir), -1.0) } else { left(out_dir) };
                    let walk = edge.bridge.as_ref().map(|b| b.walk).or(edge.tunnel.as_ref().map(|t| t.walk)).filter(|_| s >= shape.from && s <= shape.to);
                    let away = walk.map_or(shape.half + out_margin, |w| (shape.half + out_margin).min(shape.half + w.max(0.0) as f64 - 0.45));
                    let at = add(p, mul(side, away));
                    (p, out_dir, at, s)
                };
                // If the sign would stand inside the junction polygon (e.g. inside a rounded
                // corner or across an entering side road), step back along its own road until it
                // sits cleanly on the roadside outside the junction.
                if !outline.is_empty() {
                    let max_step = (cut + sign.back.max(0.5) as f64 + 1.0).min(length);
                    while d < max_step {
                        let (_, _, at, _) = eval_at(d);
                        if !point_in_poly(&outline, at) && dist_to_poly_edges(&outline, at) >= clear_dist {
                            break;
                        }
                        d = (d + 0.5).min(max_step);
                    }
                }
                let (_, out_dir, at, s) = eval_at(d);
                let walk = edge.bridge.as_ref().map(|b| b.walk).or(edge.tunnel.as_ref().map(|t| t.walk)).filter(|_| s >= shape.from && s <= shape.to);
                let elevation = walk.and_then(|_| decks.height(i, at)).map_or(0.0, |h| h + KERB - ground.height(at));
                let yaw = (-out_dir[0]).atan2(-out_dir[1]).to_degrees() + sign.turn as f64;
                out.push(PlacedSign { model: sign.model.clone(), x: at[0] as f32, z: at[1] as f32, elevation: elevation as f32, yaw: yaw.rem_euclid(360.0) as f32 });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{layout, Marking, RoadSign, RoadStyle};
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn signs_stand_beside_the_road_facing_the_coming_driver() {
        let mut n = RoadNet::default();
        let c = n.add_node([100.0, 100.0]);
        let e = n.add_node([160.0, 100.0]);
        let w = n.add_node([40.0, 100.0]);
        let s = n.add_node([100.0, 170.0]);
        n.connect(c, e, "asf2");
        n.connect(c, w, "asf2");
        let north = n.connect(c, s, "asf2").unwrap();
        n.set_marking(north, c, Marking::Stop);
        n.set_signs(north, c, vec![RoadSign::new(&preset_model("sign_stop_new"))]);
        let styles: HashMap<String, RoadStyle> = [("asf2".to_string(), RoadStyle::builtin("asf2"))].into();
        let lay = layout(&n, &styles);
        let signs = placed(&n, &lay, &Ground::default());
        assert_eq!(signs.len(), 1);
        let sign = &signs[0];
        assert!(sign.x < 100.0 - 4.5 && sign.x > 100.0 - 12.0, "{sign:?}");
        assert!(sign.z > 103.0 && sign.z < 118.0, "{sign:?}");
        let j = &lay.junctions[0];
        let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        let inside = |p: P| {
            let mut k = false;
            for i in 0..outline.len() {
                let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
                    k = !k;
                }
            }
            k
        };
        assert!(!inside([sign.x as f64, sign.z as f64]));
        let facing = [-(sign.yaw.to_radians().sin()), -(sign.yaw.to_radians().cos())];
        assert!(facing[1] > 0.99, "{facing:?}");
        n.set_signs(north, c, vec![RoadSign { left: true, back: 10.0, ..RoadSign::new(&preset_model("sign_stop_new")) }]);
        let moved = &placed(&n, &lay, &Ground::default())[0];
        assert!(moved.x > 104.5 && moved.z > sign.z + 1.0, "{moved:?} vs {sign:?}");
        assert_eq!(preset_name(&preset_model("sign_main_new")), Some("Priority road (D-1)"));
    }

    #[test]
    fn crossing_signs_stand_by_themselves_at_level_crossings() {
        let mut n = RoadNet::default();
        let (r0, r1) = (n.add_node([200.0, 100.0]), n.add_node([200.0, 300.0]));
        let (d0, d1) = (n.add_node([100.0, 200.0]), n.add_node([300.0, 200.0]));
        n.connect(r0, r1, "Rail_TrackE");
        let road = n.connect(d0, d1, "asf2").unwrap();
        let styles = crate::road_net::styles(None, &n);
        let ground = Ground::around(&n, &layout(&n, &styles), &crate::terrain::Heightmap::new(64, 64, 8.0, 20.0));
        let crosses = |n: &RoadNet| placed(n, &layout(n, &styles), &ground).into_iter().filter(|s| s.model.to_ascii_lowercase().contains("sign_rail_crossing")).collect::<Vec<_>>();
        // One on the right of each way to the track, before it, facing the coming driver.
        let signs = crosses(&n);
        assert_eq!(signs.len(), 2, "{signs:?}");
        for s in &signs {
            let coming: f64 = if s.x < 200.0 { 1.0 } else { -1.0 };
            assert!((s.x - 200.0).abs() > 3.0 && (s.x - 200.0).abs() < 12.0, "{s:?}");
            // Driving +x the right is -z; facing back the way the driver comes.
            assert!((s.z as f64 - 200.0) * coming < -4.0, "{s:?}");
            let face = [-(s.yaw as f64).to_radians().sin(), -(s.yaw as f64).to_radians().cos()];
            assert!(face[0] * coming < -0.99, "{s:?}");
            assert!(s.model.contains("crossing25"));
        }
        // The posts counting down to it, where the road runs that far: here 100 m each way.
        let posts = |n: &RoadNet| placed(n, &layout(n, &styles), &ground).into_iter().filter(|s| s.model.to_ascii_lowercase().contains("sign_railcross_")).collect::<Vec<_>>();
        let here = posts(&n);
        assert_eq!(here.len(), 2, "{here:?}");
        assert!(here.iter().all(|s| s.model.contains("80m") && ((s.x - 200.0).abs() - 80.0).abs() < 0.5));
        let mut long = RoadNet::default();
        let (r0, r1) = (long.add_node([250.0, 100.0]), long.add_node([250.0, 400.0]));
        let (d0, d1) = (long.add_node([0.0, 200.0]), long.add_node([500.0, 200.0]));
        long.connect(r0, r1, "Rail_TrackE");
        long.connect(d0, d1, "asf2");
        let all = posts(&long);
        assert_eq!(all.len(), 6, "{all:?}");
        for (m, d) in [("80m", 80.0), ("160m", 160.0), ("240m", 240.0)] {
            assert_eq!(all.iter().filter(|s| s.model.contains(m) && ((s.x - 250.0).abs() - d).abs() < 0.5).count(), 2, "{m}");
        }
        // The same road drawn through a point every 50 m (some parts drawn the other way): the
        // distance runs on through its points.
        let mut drawn = RoadNet::default();
        let (r0, r1) = (drawn.add_node([255.0, 100.0]), drawn.add_node([255.0, 400.0]));
        drawn.connect(r0, r1, "Rail_TrackE");
        let points: Vec<_> = (0..=10).map(|i| drawn.add_node([i as f32 * 50.0, 200.0])).collect();
        for (i, w) in points.windows(2).enumerate() {
            if i % 3 == 1 { drawn.connect(w[1], w[0], "asf2") } else { drawn.connect(w[0], w[1], "asf2") };
        }
        let all = posts(&drawn);
        assert_eq!(all.len(), 6, "{all:?}");
        for (m, d) in [("80m", 80.0), ("160m", 160.0), ("240m", 240.0)] {
            let at: Vec<_> = all.iter().filter(|s| s.model.contains(m) && ((s.x - 255.0).abs() - d).abs() < 0.5).collect();
            assert_eq!(at.len(), 2, "{m} {all:?}");
            // On the right of the driver coming to the track.
            assert!(at.iter().all(|s| (s.z as f64 - 200.0) * if s.x < 255.0 { 1.0 } else { -1.0 } < -4.0), "{at:?}");
        }
        assert_eq!(crosses(&drawn).len(), 2);
        // A sign set by hand there stands alone.
        let mut by_hand = n.clone();
        let e = by_hand.edges.iter_mut().find(|e| e.id == road).unwrap();
        // (Stored at the road's start, 93 m from it, on the side of those driving away from it.)
        e.signs_a.push(RoadSign { back: 93.0, left: true, ..RoadSign::new(&preset_model("dz\\structures\\signs\\misc\\sign_rail_crossing25.p3d")) });
        let signs = crosses(&by_hand);
        assert_eq!(signs.len(), 2, "{signs:?}");
        // Switched off for the road.
        n.edges.iter_mut().find(|e| e.id == road).unwrap().no_crossing_signs = true;
        assert!(crosses(&n).is_empty());
        assert!(!serde_json::to_string(&RoadNet::default()).unwrap().contains("no_crossing_signs"));
    }

    #[test]
    fn crossing_signs_respect_custom_unpaved_road_styles() {
        let mut n = RoadNet::default();
        let (r0, r1) = (n.add_node([200.0, 100.0]), n.add_node([200.0, 300.0]));
        let (d0, d1) = (n.add_node([100.0, 200.0]), n.add_node([300.0, 200.0]));
        n.connect(r0, r1, "Rail_TrackE");
        n.connect(d0, d1, "custom_dirt_lane");
        let mut styles = crate::road_net::styles(None, &n);
        styles.insert("custom_dirt_lane".into(), RoadStyle { paved: false, ..RoadStyle::builtin("mud") });
        let lay = layout(&n, &styles);
        let ground = Ground::around(&n, &lay, &crate::terrain::Heightmap::new(64, 64, 8.0, 20.0));
        let crosses: Vec<_> = placed_with_styles(&n, &lay, &styles, &ground, None).into_iter().filter(|s| s.model.to_ascii_lowercase().contains("sign_rail_crossing")).collect();
        assert_eq!(crosses.len(), 2, "{crosses:?}");
        assert!(crosses.iter().all(|s| s.model.contains("crossing_minor")), "{crosses:?}");
    }

    #[test]
    fn auto_place_adds_junction_priority_traffic_lights_and_rail_signals() {
        // 1. T-junction: main road gets Priority, side road gets Give Way + entry line.
        let mut n = RoadNet::default();
        let c = n.add_node([200.0, 200.0]);
        let w = n.add_node([100.0, 200.0]);
        let e = n.add_node([300.0, 200.0]);
        let s = n.add_node([200.0, 300.0]);
        let ew1 = n.connect(c, w, "asf2").unwrap();
        let ew2 = n.connect(c, e, "asf2").unwrap();
        let side = n.connect(c, s, "asf3").unwrap();
        let styles = super::super::styles(None, &n);
        let cfg = AutoSignConfig::default();
        let rep = auto_place(&mut n, &styles, &cfg, None);
        assert_eq!(rep.signs_added, 3);
        assert_eq!(rep.lines_added, 1);
        assert_eq!(n.signs(ew1, c)[0].model, cfg.priority_model);
        assert_eq!(n.signs(ew2, c)[0].model, cfg.priority_model);
        assert_eq!(n.signs(side, c)[0].model, cfg.minor_model);
        assert_eq!(n.marking(side, c), Marking::GiveWayTriangles);

        // 2. 4-way paved junction with traffic lights enabled.
        let north_node = n.add_node([200.0, 100.0]);
        let north = n.connect(c, north_node, "asf3").unwrap();
        let styles = super::super::styles(None, &n);
        let light_cfg = AutoSignConfig { traffic_lights: true, replace_existing: true, ..AutoSignConfig::default() };
        let rep2 = auto_place(&mut n, &styles, &light_cfg, Some(c));
        assert_eq!(rep2.signs_added, 4);
        assert_eq!(n.signs(north, c)[0].model, light_cfg.traffic_light_model);
        assert_eq!(n.signs(north, c)[0].turn, 90.0);
        // Switching back to priority signs with replace_existing clears Stop lines off the main road.
        let prio_cfg = AutoSignConfig { traffic_lights: false, replace_existing: true, ..AutoSignConfig::default() };
        auto_place(&mut n, &styles, &prio_cfg, Some(c));
        assert_eq!(n.marking(ew1, c), Marking::None);
        assert_eq!(n.marking(ew2, c), Marking::None);
        assert_eq!(n.marking(side, c), Marking::GiveWayTriangles);

        // 3. Railway switch + road-rail level crossing.
        let mut r = RoadNet::default();
        let sw = r.add_node([100.0, 100.0]);
        for p in [[40.0, 100.0], [160.0, 100.0], [160.0, 120.0]] {
            let k = r.add_node(p);
            r.connect(sw, k, "Rail_TrackE");
        }
        let x = r.add_node([400.0, 400.0]);
        let rx1 = r.add_node([300.0, 400.0]);
        let rx2 = r.add_node([500.0, 400.0]);
        let road_a = r.add_node([400.0, 200.0]); // 200 m long -> gets 80 m and 160 m advance markers
        let road_b = r.add_node([400.0, 500.0]); // 100 m long -> gets 80 m advance marker
        r.connect(x, rx1, "Rail_Track");
        r.connect(x, rx2, "Rail_Track");
        let ra = r.connect(x, road_a, "asf2").unwrap();
        let rb = r.connect(x, road_b, "asf2").unwrap();
        let st = super::super::styles(None, &r);
        let rep3 = auto_place(&mut r, &st, &AutoSignConfig::default(), None);
        assert!(rep3.signs_added >= 8, "expected 3 switch signals + crossing signs + advance markers, got {rep3:?}");
        assert!(r.signs(ra, x).iter().any(|s| s.model.contains("sign_rail_crossing25")));
        assert!(r.signs(ra, x).iter().any(|s| s.model.contains("sign_railcross_80m")));
        assert!(r.signs(ra, x).iter().any(|s| s.model.contains("sign_railcross_160m")));
        assert!(r.signs(rb, x).iter().any(|s| s.model.contains("sign_railcross_80m")));
    }

    #[test]
    fn preset_models_exist_on_work_drive() {
        let root = std::path::Path::new("P:\\");
        if !root.join("dz\\structures\\signs\\traffic").is_dir() {
            return;
        }
        for (name, file) in PRESETS {
            let model = preset_model(file);
            assert!(root.join(model.replace('\\', "/")).is_file(), "missing preset model {name}: {model}");
        }
    }
}
