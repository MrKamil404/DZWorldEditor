//! Generated 3D railway tracks for `Rail_Track*` families (`Rail_Track`, `Rail_TrackE`,
//! `Rail_TrackSmall`).
//!
//! Unlike flat asphalt roads (`class=road`, `POINT_ON_SURFACE`), vanilla DayZ railways
//! (`dz\structures\rail\Tracks\Rail_Track*.p3d`, `dz\structures_bliss\rail\Tracks\Rail_TrackSmall_*.p3d`)
//! are rigid 3D `HouseNoDestruct` models with `map=railway`, `damage=no`, `lodnoshadow=1`,
//! a gravel ballast embankment, 3D sleepers, twin I-beam steel rails with tie-plates,
//! `gravel_large_ext` roadway surfaces and dirt/iron penetration geometry.
//!
//! Generated tracks build their own 3D geometry following the curve and terrain height (or the
//! deck of a bridge / floor of a tunnel) while referencing vanilla DayZ textures from `P:\`
//! (`gravel_dayz`, `rubble02`, `ground_01`, `wood_planks_brown_old`, `wood_barkstripped`,
//! `Concrete_dirty`, `Metalrust1`, `Metalclean1`, `bridge_wood_planks`) through `Super` materials.

use super::junction::Textures;
use super::kit::{self, Kit, Laying};
use super::structure::{steps, up, Builder, Ground, Run, Skin, V};
use super::{add, cross, dot, left, len, mul, sub, EdgeShape, Layout, NetEdge, Piece, RoadNet, RoadStyle, P};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// Whether `family` is a railway track family (`Rail_Track`, `Rail_TrackE`, `Rail_TrackSmall`, ...).
pub fn is_rail(family: &str) -> bool {
    dayz_road_tool::rails::is_track_family(family)
}

/// Crushed stone of the gravel ballast. It must be an opaque texture: the alpha of terrain ones
/// (`cp_gravel_ca`) is their relief, which on a model makes them see-through.
const GRAVEL: &str = "dz\\structures\\ruins\\data\\rubble_rock_co.paa";
const GRAVEL_NORMAL: &str = "dz\\structures\\ruins\\data\\rubble_rock_nohq.paa";

/// Ballast surface presets: `(id, label)`.
pub const BALLASTS: &[(&str, &str)] = &[
    ("gravel", "Crushed gravel"),
    ("rubble", "Dark crushed stone"),
    ("dirt", "Earth / dirt"),
    ("concrete", "Concrete slab"),
    ("none", "No embankment"),
];

/// Sleeper material presets: `(id, label)`.
pub const SLEEPERS: &[(&str, &str)] = &[
    ("wood", "Weathered wood"),
    ("timber", "Dark timber"),
    ("concrete", "Concrete"),
    ("none", "No sleepers"),
];

/// Rail metal finish presets: `(id, label)`.
pub const RAIL_FINISHES: &[(&str, &str)] = &[
    ("worn", "Worn steel"),
    ("rusty", "Rusty"),
    ("clean", "Clean steel"),
];

/// Per-track customization stored on `NetEdge::rail` (kept optional so older versions open the
/// project cleanly and untouched tracks inherit their family defaults).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rail {
    /// One of `BALLASTS` (`"gravel"`, `"rubble"`, `"dirt"`, `"concrete"`, `"none"`), or empty for default.
    pub ballast: String,
    /// One of `SLEEPERS` (`"wood"`, `"timber"`, `"concrete"`, `"none"`), or empty for default.
    pub sleepers: String,
    /// One of `RAIL_FINISHES` (`"worn"`, `"rusty"`, `"clean"`), or empty for default.
    pub rails: String,
    /// Track gauge (distance between rail centrelines), m; 0 uses the family default.
    pub gauge: f32,
    /// Ballast embankment height above ground, m; negative uses the family default.
    pub ballast_height: f32,
    /// Total embankment width at its base, m; 0 uses the family default.
    pub ballast_width: f32,
    /// Distance between consecutive sleepers, m; 0 uses the family default.
    pub sleeper_spacing: f32,
    /// Place a 3D railway buffer stop at free dead ends of this track.
    pub buffer_stop: bool,
    /// The track kit it is laid of (`kit:<file>`), or empty for the track the editor makes.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kit: String,
}

impl Default for Rail {
    fn default() -> Self {
        Self::for_family("Rail_Track")
    }
}

impl Rail {
    /// Default customization values for a given railway family.
    pub fn for_family(family: &str) -> Self {
        let spec = RailSpec::of(family);
        Self {
            ballast: spec.ballast_kind.to_string(),
            sleepers: spec.sleeper_kind.to_string(),
            rails: spec.rail_kind.to_string(),
            gauge: spec.gauge as f32,
            ballast_height: spec.ballast_height as f32,
            ballast_width: (spec.ballast_bot_half * 2.0) as f32,
            sleeper_spacing: spec.sleeper_spacing as f32,
            buffer_stop: false,
            kit: String::new(),
        }
    }
}

/// Resolved geometry and look of one railway track.
#[derive(Clone, Debug)]
pub struct RailSpec {
    pub ballast_kind: &'static str,
    pub sleeper_kind: &'static str,
    pub rail_kind: &'static str,
    /// Distance between the centrelines of the two rails, m.
    pub gauge: f64,
    /// Half-width of the flat ballast crown, m.
    pub ballast_top_half: f64,
    /// Half-width of the embankment foot where it meets the terrain, m.
    pub ballast_bot_half: f64,
    /// Height of the ballast top above ground on open track, m.
    pub ballast_height: f64,
    /// How far the embankment skirt reaches below ground so slopes never show gaps, m.
    pub skirt_depth: f64,
    /// Total sleeper length across the track, m.
    pub sleeper_len: f64,
    /// Sleeper width along the track, m.
    pub sleeper_w: f64,
    /// How far each sleeper rises above the ballast top, m.
    pub sleeper_expose: f64,
    /// Distance between consecutive sleepers along the track, m.
    pub sleeper_spacing: f64,
    /// Height of the steel rail profile above the sleeper/tie-plate top, m.
    pub rail_h: f64,
    /// Half-width of the rail head top, m.
    pub rail_head_half: f64,
    /// Half-width of the rail foot on the sleeper, m.
    pub rail_foot_half: f64,
    /// Whether to place a 3D buffer stop at free dead ends.
    pub buffer_stop: bool,
}

fn match_preset(id: &str, list: &[(&'static str, &str)], fallback: &'static str) -> &'static str {
    if id.is_empty() {
        return fallback;
    }
    list.iter().find(|(k, _)| k.eq_ignore_ascii_case(id)).map_or(fallback, |(k, _)| *k)
}

impl RailSpec {
    pub fn of(family: &str) -> RailSpec {
        let low = family.to_ascii_lowercase();
        if low.contains("small") {
            RailSpec {
                ballast_kind: "rubble",
                sleeper_kind: "timber",
                rail_kind: "worn",
                gauge: 0.80,
                ballast_top_half: 0.88,
                ballast_bot_half: 1.75,
                ballast_height: 0.14,
                skirt_depth: 0.35,
                sleeper_len: 1.45,
                sleeper_w: 0.18,
                sleeper_expose: 0.075,
                sleeper_spacing: 0.62,
                rail_h: 0.125,
                rail_head_half: 0.028,
                rail_foot_half: 0.052,
                buffer_stop: false,
            }
        } else if low.ends_with('e') || low.contains("tracke") {
            RailSpec {
                ballast_kind: "gravel",
                sleeper_kind: "timber",
                rail_kind: "worn",
                gauge: 1.50,
                ballast_top_half: 1.65,
                ballast_bot_half: 3.15,
                ballast_height: 0.26,
                skirt_depth: 0.45,
                sleeper_len: 2.55,
                sleeper_w: 0.25,
                sleeper_expose: 0.085,
                sleeper_spacing: 0.62,
                rail_h: 0.175,
                rail_head_half: 0.038,
                rail_foot_half: 0.075,
                buffer_stop: false,
            }
        } else {
            RailSpec {
                ballast_kind: "gravel",
                sleeper_kind: "timber",
                rail_kind: "worn",
                gauge: 1.50,
                ballast_top_half: 1.55,
                ballast_bot_half: 2.95,
                ballast_height: 0.22,
                skirt_depth: 0.45,
                sleeper_len: 2.50,
                sleeper_w: 0.24,
                sleeper_expose: 0.085,
                sleeper_spacing: 0.68,
                rail_h: 0.165,
                rail_head_half: 0.036,
                rail_foot_half: 0.072,
                buffer_stop: false,
            }
        }
    }

    /// Resolves the track spec for `edge`, applying any per-track customization on `edge.rail`.
    pub fn for_edge(edge: &NetEdge) -> RailSpec {
        let mut s = Self::of(&edge.family);
        let Some(r) = &edge.rail else { return s };
        s.ballast_kind = match_preset(&r.ballast, BALLASTS, s.ballast_kind);
        s.sleeper_kind = match_preset(&r.sleepers, SLEEPERS, s.sleeper_kind);
        s.rail_kind = match_preset(&r.rails, RAIL_FINISHES, s.rail_kind);
        if r.gauge > 0.3 {
            s.gauge = (r.gauge as f64).clamp(0.6, 2.2);
            s.sleeper_len = (s.gauge + 1.0).max(s.gauge * 1.65);
        }
        if r.ballast_height >= 0.0 {
            s.ballast_height = (r.ballast_height as f64).clamp(0.0, 1.0);
        }
        if r.ballast_width > 0.5 {
            let bot_half = (r.ballast_width as f64 * 0.5).clamp(0.8, 5.0);
            let min_top = (s.sleeper_len * 0.5 + 0.22).min(bot_half - 0.15).max(0.6);
            s.ballast_bot_half = bot_half.max(min_top + 0.15);
            s.ballast_top_half = min_top.max(bot_half * 0.52);
        } else if r.gauge > 0.3 {
            let min_top = s.sleeper_len * 0.5 + 0.30;
            s.ballast_top_half = s.ballast_top_half.max(min_top);
            s.ballast_bot_half = s.ballast_bot_half.max(s.ballast_top_half + 1.15);
        }
        if r.sleeper_spacing > 0.2 {
            s.sleeper_spacing = (r.sleeper_spacing as f64).clamp(0.42, 1.6);
        }
        if s.ballast_kind == "none" {
            s.ballast_height = 0.0;
        }
        if s.sleeper_kind == "none" {
            s.sleeper_expose = 0.01;
        }
        s.buffer_stop = r.buffer_stop;
        s
    }

    /// The `RoadStyle` used for layout width, terrain grading, clutter exclusion and 2D maps.
    pub fn to_style(&self) -> RoadStyle {
        let texture = match self.ballast_kind {
            "rubble" => "dz\\structures\\data\\dirt\\rubble02_co.paa",
            "dirt" => "dz\\structures\\data\\dirt\\ground_01_co.paa",
            "concrete" => "dz\\structures\\data\\concrete\\concrete_dirty_co.paa",
            _ => GRAVEL,
        };
        RoadStyle {
            width: (self.ballast_bot_half * 2.0) as f32,
            texture: texture.into(),
            material: String::new(),
            roadway: "dz\\surfaces\\data\\roadway\\gravel_large_ext.paa".into(),
            map: "railway".into(),
            period: 4.0,
            paved: false,
        }
    }
}

/// Vanilla DayZ material skins used by a railway model.
pub struct RailSkins {
    pub ballast: Skin,
    pub sleeper: Skin,
    pub rail_web: Skin,
    pub rail_top: Skin,
    pub tie_plate: Skin,
    pub crossing: Skin,
    pub crossing_concrete: Skin,
}

impl RailSkins {
    pub fn new(b: &mut Builder, spec: &RailSpec, interior: bool) -> RailSkins {
        let ballast = match spec.ballast_kind {
            "rubble" => b.skin_files(
                "rail_ballast_rubble",
                "dz\\structures\\data\\dirt\\rubble02_co.paa",
                "dz\\structures\\data\\dirt\\rubble02_nohq.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_dt.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_dtsmdi.paa",
                2.8,
                [0.20, 0.20, 0.20],
                42,
                (0.80, 0.30),
                interior,
            ),
            "dirt" => b.skin_files(
                "rail_ballast_dirt",
                "dz\\structures\\data\\dirt\\ground_01_co.paa",
                "dz\\structures\\data\\dirt\\ground_01_nohq.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_dt.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_dtsmdi.paa",
                3.2,
                [0.14, 0.14, 0.14],
                30,
                (0.60, 0.30),
                interior,
            ),
            "concrete" => b.skin_files(
                "rail_ballast_concrete",
                "dz\\structures\\data\\concrete\\concrete_dirty_co.paa",
                "dz\\structures\\data\\concrete\\concrete_dirty_nohq.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_dt.paa",
                "dz\\structures\\data\\concrete\\concrete_dirty_dtsmdi.paa",
                4.0,
                [0.26, 0.26, 0.26],
                45,
                (0.85, 0.30),
                interior,
            ),
            _ => b.skin_files(
                "rail_ballast_gravel",
                GRAVEL,
                GRAVEL_NORMAL,
                "dz\\structures\\data\\detailmaps\\concrete_rough_dt.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_dtsmdi.paa",
                1.1,
                [0.22, 0.22, 0.22],
                44,
                (0.80, 0.30),
                interior,
            ),
        };
        let sleeper = match spec.sleeper_kind {
            "concrete" => b.skin_files(
                "rail_sleeper_concrete",
                "dz\\structures\\data\\concrete\\concrete_dirty_co.paa",
                "dz\\structures\\data\\concrete\\concrete_dirty_nohq.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_dt.paa",
                "dz\\structures\\data\\concrete\\concrete_dirty_dtsmdi.paa",
                2.5,
                [0.26, 0.26, 0.26],
                45,
                (0.85, 0.30),
                interior,
            ),
            "timber" => b.skin_files(
                "rail_sleeper_timber",
                "dz\\structures\\data\\wood\\wood_barkstripped_co.paa",
                "dz\\structures\\data\\wood\\wood_planks_brown_old_nohq.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_small_dt.paa",
                "dz\\structures\\data\\detailmaps\\woodold_dtsmdi.paa",
                1.8,
                [0.16, 0.16, 0.16],
                35,
                (0.55, 0.25),
                interior,
            ),
            _ => b.skin_files(
                "rail_sleeper_wood",
                "dz\\structures\\data\\wood\\wood_planks_brown_old_co.paa",
                "dz\\structures\\data\\wood\\wood_planks_brown_old_nohq.paa",
                "dz\\structures\\data\\detailmaps\\concrete_rough_small_dt.paa",
                "dz\\structures\\data\\wood\\wood_planks_smdi.paa",
                2.0,
                [0.18, 0.18, 0.18],
                38,
                (0.60, 0.25),
                interior,
            ),
        };
        let game_rail_steel = b.skin_files(
            "rail_steel_game",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_co.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_nohq.paa",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_smdi.paa",
            1.6,
            [0.75, 0.75, 0.75],
            65,
            (1.26, 0.18),
            interior,
        );
        let rust = b.skin_files(
            "rail_steel_rust",
            "dz\\structures\\data\\metal\\metalrust1_co.paa",
            "dz\\structures\\data\\metal\\metalrust1_nohq.paa",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "dz\\structures\\data\\metal\\rusty_metal_dtsmdi.paa",
            1.4,
            [0.45, 0.45, 0.45],
            58,
            (1.10, 0.22),
            interior,
        );
        let clean = b.skin_files(
            "rail_steel_top",
            "dz\\structures\\data\\metal\\metalclean1_co.paa",
            "dz\\structures\\data\\metal\\metalclean1_nohq.paa",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "dz\\structures\\data\\metal\\metalclean1_smdi.paa",
            1.4,
            [0.95, 0.95, 0.95],
            120,
            (1.45, 0.15),
            interior,
        );
        let dark_iron = b.skin_files(
            "rail_tie_plate",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_co.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_nohq.paa",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_smdi.paa",
            1.2,
            [0.65, 0.65, 0.65],
            65,
            (1.26, 0.18),
            interior,
        );
        let (rail_web, rail_top) = match spec.rail_kind {
            "rusty" => (rust, rust),
            "clean" => (dark_iron, clean),
            _ => (game_rail_steel, clean),
        };
        let crossing = b.skin_files(
            "rail_crossing_planks",
            "dz\\structures\\data\\wood\\bridge_wood_planks_co.paa",
            "dz\\structures\\data\\wood\\bridge_wood_planks_nohq.paa",
            "dz\\structures\\data\\detailmaps\\concrete_rough_small_dt.paa",
            "dz\\structures\\data\\wood\\bridge_wood_planks_dtsmdi.paa",
            2.5,
            [0.20, 0.20, 0.20],
            38,
            (0.60, 0.25),
            interior,
        );
        let crossing_concrete = b.skin_files(
            "rail_crossing_concrete",
            "dz\\structures\\data\\concrete\\concrete_panels_dirty_co.paa",
            "dz\\structures\\data\\concrete\\concrete_panels_dirty_nohq.paa",
            "dz\\structures\\data\\detailmaps\\concrete_rough_dt.paa",
            "dz\\structures\\data\\concrete\\concrete_panels_dirty_smdi.paa",
            3.5,
            [0.28, 0.28, 0.28],
            48,
            (0.85, 0.30),
            interior,
        );
        RailSkins { ballast, sleeper, rail_web, rail_top, tie_plate: dark_iron, crossing, crossing_concrete }
    }
}

/// A point where a non-rail road meets or crosses a railway track (either at a shared node or
/// mid-edge where their curves intersect in 2D).
#[derive(Clone, Debug)]
pub struct LevelCrossing {
    pub rail_idx: usize,
    pub rail_edge: u64,
    pub rail_s: f64,
    pub rail_half_span: f64,
    pub road_idx: usize,
    pub road_edge: u64,
    pub road_s: f64,
    pub road_half_span: f64,
    pub paved: bool,
    pub shared_node: Option<u64>,
}

/// 2D segment intersection between `a0..a1` and `b0..b1`, returning `(ta, tb)` in `[0, 1]`.
fn seg_intersect(a0: P, a1: P, b0: P, b1: P) -> Option<(f64, f64)> {
    let da = sub(a1, a0);
    let db = sub(b1, b0);
    let det = super::cross(da, db);
    if det.abs() < 1e-9 {
        return None;
    }
    let diff = sub(b0, a0);
    let ta = super::cross(diff, db) / det;
    let tb = super::cross(diff, da) / det;
    if (-1e-6..=1.0 + 1e-6).contains(&ta) && (-1e-6..=1.0 + 1e-6).contains(&tb) {
        Some((ta.clamp(0.0, 1.0), tb.clamp(0.0, 1.0)))
    } else {
        None
    }
}

fn curve_bounds(pts: &[P]) -> ([f64; 2], [f64; 2]) {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in pts {
        lo[0] = lo[0].min(p[0]);
        lo[1] = lo[1].min(p[1]);
        hi[0] = hi[0].max(p[0]);
        hi[1] = hi[1].max(p[1]);
    }
    (lo, hi)
}

/// Finds every road–rail level crossing in `net` (both shared nodes and mid-edge 2D crossings).
pub fn road_rail_crossings(net: &RoadNet, lay: &Layout, styles: &HashMap<String, RoadStyle>) -> Vec<LevelCrossing> {
    let mut out: Vec<LevelCrossing> = Vec::new();
    let is_paved = |fam: &str| styles.get(fam).map_or_else(|| super::junction::paved(fam), |s| s.paved);
    let edge_by_id: HashMap<u64, &NetEdge> = net.edges.iter().map(|e| (e.id, e)).collect();
    let edges: Vec<Option<&NetEdge>> = lay.edges.iter().map(|s| edge_by_id.get(&s.edge).copied()).collect();
    let bounds: Vec<([f64; 2], [f64; 2])> = lay.edges.iter().map(|s| curve_bounds(&s.curve.pts)).collect();

    let rail_indices: Vec<usize> = edges
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.filter(|e| is_rail(&e.family) && e.bridge.is_none() && e.tunnel.is_none()).map(|_| i))
        .collect();
    let road_indices: Vec<usize> = edges
        .iter()
        .enumerate()
        .filter_map(|(i, e)| e.filter(|e| !is_rail(&e.family) && e.bridge.is_none() && e.tunnel.is_none()).map(|_| i))
        .collect();

    for &ri in &rail_indices {
        let re = edges[ri].unwrap();
        let rs = &lay.edges[ri];
        let (r_lo, r_hi) = bounds[ri];
        for &di in &road_indices {
            let de = edges[di].unwrap();
            let ds = &lay.edges[di];
            let road_half = styles.get(&de.family).map_or(4.5, |s| s.width as f64 * 0.5);
            let paved = is_paved(&de.family);

            // 1. Check shared endpoint nodes.
            let shared = [re.a, re.b].into_iter().find(|&n| n == de.a || n == de.b);
            if let Some(node_id) = shared {
                let rail_s = if re.a == node_id { rs.from } else { rs.to };
                let road_s = if de.a == node_id { ds.from } else { ds.to };
                let dir_r = rs.curve.at(rail_s).1;
                let dir_d = ds.curve.at(road_s).1;
                let sin_a = super::cross(dir_r, dir_d).abs().clamp(0.45, 1.0);
                out.push(LevelCrossing {
                    rail_idx: ri,
                    rail_edge: re.id,
                    rail_s,
                    rail_half_span: (road_half / sin_a).min(14.0),
                    road_idx: di,
                    road_edge: de.id,
                    road_s,
                    road_half_span: (rs.half / sin_a).min(10.0),
                    paved,
                    shared_node: Some(node_id),
                });
                continue;
            }

            // 2. Check mid-edge 2D curve intersections.
            let (d_lo, d_hi) = bounds[di];
            if r_hi[0] < d_lo[0] || d_hi[0] < r_lo[0] || r_hi[1] < d_lo[1] || d_hi[1] < r_lo[1] {
                continue;
            }
            // Sub-sample polyline steps (~2 m) for fast, exact intersection detection.
            let r_pts = &rs.curve.pts;
            let d_pts = &ds.curve.pts;
            let r_step = (r_pts.len() / 64).max(1);
            let d_step = (d_pts.len() / 64).max(1);
            let mut r_idx: Vec<usize> = (0..r_pts.len()).step_by(r_step).collect();
            if *r_idx.last().unwrap_or(&0) != r_pts.len() - 1 {
                r_idx.push(r_pts.len() - 1);
            }
            let mut d_idx: Vec<usize> = (0..d_pts.len()).step_by(d_step).collect();
            if *d_idx.last().unwrap_or(&0) != d_pts.len() - 1 {
                d_idx.push(d_pts.len() - 1);
            }
            for rw in r_idx.windows(2) {
                let (a0, a1) = (r_pts[rw[0]], r_pts[rw[1]]);
                let (ax0, ax1) = (a0[0].min(a1[0]), a0[0].max(a1[0]));
                let (az0, az1) = (a0[1].min(a1[1]), a0[1].max(a1[1]));
                for dw in d_idx.windows(2) {
                    let (b0, b1) = (d_pts[dw[0]], d_pts[dw[1]]);
                    if ax1 < b0[0].min(b1[0]) || ax0 > b0[0].max(b1[0]) || az1 < b0[1].min(b1[1]) || az0 > b0[1].max(b1[1]) {
                        continue;
                    }
                    if let Some((ta, tb)) = seg_intersect(a0, a1, b0, b1) {
                        let rail_s = rs.curve.dist[rw[0]] + ta * (rs.curve.dist[rw[1]] - rs.curve.dist[rw[0]]);
                        let road_s = ds.curve.dist[dw[0]] + tb * (ds.curve.dist[dw[1]] - ds.curve.dist[dw[0]]);
                        if out.iter().any(|c| c.rail_idx == ri && c.road_idx == di && (c.rail_s - rail_s).abs() < 2.0) {
                            continue;
                        }
                        let dir_r = rs.curve.at(rail_s).1;
                        let dir_d = ds.curve.at(road_s).1;
                        let sin_a = super::cross(dir_r, dir_d).abs().clamp(0.4, 1.0);
                        out.push(LevelCrossing {
                            rail_idx: ri,
                            rail_edge: re.id,
                            rail_s,
                            rail_half_span: (road_half / sin_a).min(14.0),
                            road_idx: di,
                            road_edge: de.id,
                            road_s,
                            road_half_span: (rs.half / sin_a).min(10.0),
                            paved,
                            shared_node: None,
                        });
                    }
                }
            }
        }
    }
    out
}

/// Whether `node_id` connects to a bridge or tunnel edge (so the ground ballast should taper
/// smoothly down to deck/floor level to meet its rails flush).
fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    if (b - a).abs() < 1e-12 {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much lower a track that leaves a switch lies where it is over the line it leaves, m, so
/// the line's ballast and rails show and not both at once.
const SWITCH_SINK: f64 = 0.012;
/// How far from a switch tracks are made to meet as a switch, m.
const SWITCH_REACH: f64 = 40.0;
/// How far from the way of a track another may run and still be beside it, °.
const BESIDE_TURN: f64 = 30.0;

/// Where tracks leave a railway: at the node `at`, the two tracks of the line that goes on
/// through it and the ones that leave it there, as roads of the layout.
struct Switch {
    at: P,
    line: [usize; 2],
    leaving: Vec<usize>,
}

/// The switches of the railways of `net`: nodes where three or more tracks meet. The two that go
/// on straightest are the line (as the layout lays them, `switch_way`).
fn switches(net: &RoadNet, lay: &Layout) -> Vec<Switch> {
    let shape_of: HashMap<u64, usize> = lay.edges.iter().enumerate().map(|(i, s)| (s.edge, i)).collect();
    let pos: HashMap<u64, P> = net.nodes.iter().map(|n| (n.id, [n.pos[0] as f64, n.pos[1] as f64])).collect();
    let mut rail_at: HashMap<u64, Vec<(usize, u64)>> = HashMap::new();
    for e in &net.edges {
        if e.a == e.b || !is_rail(&e.family) {
            continue;
        }
        let Some(&shape) = shape_of.get(&e.id) else { continue };
        rail_at.entry(e.a).or_default().push((shape, e.b));
        rail_at.entry(e.b).or_default().push((shape, e.a));
    }
    let mut out = Vec::new();
    for node in &net.nodes {
        let Some(incident) = rail_at.get(&node.id) else { continue };
        if incident.len() < 3 {
            continue;
        }
        let at = [node.pos[0] as f64, node.pos[1] as f64];
        let arms: Vec<(usize, P)> = incident
            .iter()
            .filter_map(|&(shape, other)| {
                let far = *pos.get(&other)?;
                let way = sub(far, at);
                (len(way) > 0.1).then_some((shape, mul(way, 1.0 / len(way))))
            })
            .collect();
        if arms.len() < 3 {
            continue;
        }
        let pairs = (0..arms.len()).flat_map(|a| (a + 1..arms.len()).map(move |b| (a, b)));
        let Some((a, b)) = pairs.min_by(|&(a, b), &(c, d)| dot(arms[a].1, arms[b].1).total_cmp(&dot(arms[c].1, arms[d].1))) else { continue };
        if dot(arms[a].1, arms[b].1) > -(45f64.to_radians().cos()) {
            continue;
        }
        let leaving = (0..arms.len()).filter(|&k| k != a && k != b).map(|k| arms[k].0).collect();
        out.push(Switch { at, line: [arms[a].0, arms[b].0], leaving });
    }
    out
}

/// The switches one track takes part in: the tracks of the line it leaves, the tracks that leave
/// it, and where the switches are.
#[derive(Default)]
struct Meets {
    line: Vec<usize>,
    leaving: Vec<usize>,
    at: Vec<P>,
}

impl Meets {
    fn of(switches: &[Switch], shape: usize) -> Meets {
        let mut m = Meets::default();
        for s in switches {
            if s.leaving.contains(&shape) {
                m.line.extend(s.line);
                m.at.push(s.at);
            }
            if s.line.contains(&shape) {
                m.leaving.extend(&s.leaving);
                m.at.push(s.at);
            }
        }
        m
    }

    fn near(&self, p: P) -> bool {
        self.at.iter().any(|a| len(sub(*a, p)) < SWITCH_REACH)
    }
}

/// How far `p` is from the nearest of the tracks `shapes` of `lay` (not counting their ends), to
/// which side of the way `h` (1 to its left, -1 to its right), and whether that track runs about
/// the same way there.
fn gap(lay: &Layout, shapes: &[usize], p: P, h: P) -> Option<(f64, f64, bool)> {
    shapes
        .iter()
        .filter_map(|&i| {
            let c = &lay.edges[i].curve;
            let (s, d) = super::structure::nearest(c, p);
            if s < 0.05 || s > c.length() - 0.05 {
                return None;
            }
            let (q, way) = c.at(s);
            Some((d, dot(sub(q, p), left(h)).signum(), dot(way, h).abs() > BESIDE_TURN.to_radians().cos()))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// One track on the ground, and what it meets.
#[derive(Clone, Copy)]
struct Track<'a> {
    shape_idx: usize,
    shape: &'a EdgeShape,
    spec: &'a RailSpec,
    lay: &'a Layout,
    ground: &'a Ground,
    map_id: &'a str,
    /// Its ends are free (no other road there).
    free: (bool, bool),
    /// Its ends meet other roads.
    joined: (bool, bool),
    /// Roads crossing it: how far along, half their width along it, paved, and how far along
    /// their edges move for each metre to its left (0 when they cross at a right angle).
    crossings: &'a [(f64, f64, bool, f64)],
    /// Its ends meet a bridge or tunnel.
    built_end: (bool, bool),
    meets: &'a Meets,
}

impl Track<'_> {
    /// Height of the ground under it at `s`: the highest under its rails, converging to the
    /// ground under its middle near joined ends so tracks meet at the same height.
    fn follow(&self, s: f64) -> f64 {
        let (p, h) = self.shape.curve.at(s);
        let l = left(h);
        let half_g = self.spec.gauge * 0.5;
        let g = self.ground;
        let y_mid = g.height(p);
        let y_side = y_mid.max(g.height(add(p, mul(l, half_g)))).max(g.height(sub(p, mul(l, half_g))));
        let mut blend = 1.0;
        if self.joined.0 {
            blend *= smoothstep(0.0, 2.0, s - self.shape.from);
        }
        if self.joined.1 {
            blend *= smoothstep(0.0, 2.0, self.shape.to - s);
        }
        y_mid + (y_side - y_mid) * blend
    }

    /// How high the ballast lifts it at `s`: all the way, but where it comes down to the deck of
    /// a bridge or tunnel it meets. Level crossings do not let it down: the road comes up to it.
    fn lift(&self, s: f64) -> f64 {
        if self.spec.ballast_kind == "none" {
            return 0.0;
        }
        let mut k = 1.0;
        if self.built_end.0 {
            k *= smoothstep(0.0, 4.5, s - self.shape.from);
        }
        if self.built_end.1 {
            k *= smoothstep(0.0, 4.5, self.shape.to - s);
        }
        self.spec.ballast_height * k
    }

    /// Height of the tops of the rails the editor makes at `s`.
    fn rail_top(&self, s: f64) -> f64 {
        self.follow(s) + self.lift(s) - self.sunk(s) + self.spec.sleeper_expose + self.spec.rail_h
    }

    /// Of a track leaving a switch: how far it is from the line it leaves at `s`, as `gap`.
    fn line_gap(&self, s: f64) -> Option<(f64, f64, bool)> {
        if self.meets.line.is_empty() {
            return None;
        }
        let (p, h) = self.shape.curve.at(s);
        if !self.meets.near(p) {
            return None;
        }
        gap(self.lay, &self.meets.line, p, h)
    }

    /// How much lower it lies at `s` for being over the line it leaves.
    fn sunk(&self, s: f64) -> f64 {
        let wide = self.spec.ballast_top_half * 2.0;
        self.line_gap(s).map_or(0.0, |(d, _, _)| SWITCH_SINK * (1.0 - smoothstep(wide, wide + 1.0, d)))
    }

    /// Whether a sleeper of its own at `s` would lie on the line's: the line's sleepers are made
    /// longer to carry it there, as the timbers of a switch are.
    fn on_line_sleepers(&self, s: f64) -> bool {
        let l = self.spec.sleeper_len;
        self.line_gap(s).is_some_and(|(d, _, beside)| d < if beside { l } else { l * 0.5 + 0.3 })
    }

    /// Of the line of a switch: how much longer its sleeper at `s` is to its left and right to
    /// carry the tracks leaving it.
    fn stretch(&self, s: f64) -> (f64, f64) {
        let mut out = (0.0, 0.0);
        if self.meets.leaving.is_empty() {
            return out;
        }
        let (p, h) = self.shape.curve.at(s);
        if !self.meets.near(p) {
            return out;
        }
        for &i in &self.meets.leaving {
            if let Some((d, side, true)) = gap(self.lay, &[i], p, h) {
                if d < self.spec.sleeper_len {
                    if side > 0.0 {
                        out.0 = f64::max(out.0, d);
                    } else {
                        out.1 = f64::max(out.1, d);
                    }
                }
            }
        }
        out
    }
}

/// The track kit `edge` is laid of, if it names one the project has: its file name and the kit.
pub fn kit_of<'a>(edge: &'a NetEdge, textures: Option<&Textures>) -> Option<(&'a str, Arc<Kit>)> {
    let name = kit::name_in(&edge.rail.as_ref()?.kit)?;
    let k = textures?.kit(name)?;
    k.manifest.track().then_some((name, k))
}

/// The track kit `edge` is laid of on bridges and in tunnels: one with a `deck` part.
pub fn deck_kit<'a>(edge: &'a NetEdge, textures: Option<&Textures>) -> Option<(&'a str, Arc<Kit>)> {
    kit_of(edge, textures).filter(|(_, k)| k.parts.contains_key("deck"))
}

/// The tracks of a bridge or tunnel `run` laid of the deck part of their kits, on its floor (the
/// others the bridge or tunnel lays itself, `lay_on_deck`). `map` is what maps show them as.
pub fn decks(net: &RoadNet, lay: &Layout, ground: &Ground, run: &Run, textures: Option<&Textures>, map_id: &str, map: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let floor = |t: f64| run.floor(lay, ground, t, 0.0);
    for part in &run.parts {
        let s = &lay.edges[part.shape];
        let Some((name, k)) = net.edge(s.edge).and_then(|e| deck_kit(e, textures)) else { continue };
        let laying = Laying {
            run,
            lay,
            ground,
            half: k.manifest.half as f64,
            beside: None,
            sink: 0.0,
            map: map.into(),
            folder: format!("{}\\{}", map_id.to_ascii_lowercase(), super::MODEL_FOLDER),
            free: &|_| true,
            house: true,
            towers: Vec::new(),
            track: Some(&floor),
        };
        out.extend(kit::track(&k, name, &laying, "deck", part.start, part.start + s.to - s.from));
    }
    out
}

/// True when road `edge` comes up to the rails on a concrete approach where it crosses a
/// railway, the road ending before it: as set for it, or where it is not paved (a dirt or
/// gravel road, whose texture would show what is under it).
pub fn concrete_approach(edge: &NetEdge, style: Option<&RoadStyle>) -> bool {
    edge.concrete_approach.unwrap_or_else(|| style.is_some_and(|s| !s.paved))
}

/// How the road `road` comes up to a level crossing: on concrete, and how far in from its
/// edges, as u, its deck and the road coming up to it end. That is where the road's texture
/// stops being see-through (as on bridges), or its edges for a concrete approach.
fn approach(net: &RoadNet, styles: &HashMap<String, RoadStyle>, road: &EdgeShape) -> (bool, f64) {
    let Some(e) = net.edge(road.edge) else { return (false, 0.1) };
    let style = styles.get(&e.family);
    if concrete_approach(e, style) {
        return (true, 0.0);
    }
    (false, style.and_then(|s| super::structure::opaque_band_style(&e.family, s)).unwrap_or(0.1))
}

/// Builds 3D railway track models for every on-ground rail edge in `net`.
pub fn pieces(
    net: &RoadNet,
    lay: &Layout,
    styles: &HashMap<String, RoadStyle>,
    textures: Option<&Textures>,
    ground: &Ground,
    map_id: &str,
) -> Vec<Piece> {
    pieces_and_approaches(net, lay, styles, textures, ground, map_id).0
}

/// The same, and where along the roads (index in `lay.edges`, from, to) concrete approaches
/// lie, where the roads end before them.
pub fn pieces_and_approaches(
    net: &RoadNet,
    lay: &Layout,
    styles: &HashMap<String, RoadStyle>,
    textures: Option<&Textures>,
    ground: &Ground,
    map_id: &str,
) -> (Vec<Piece>, Vec<(usize, f64, f64)>) {
    let all_crossings = road_rail_crossings(net, lay, styles);
    let switches = switches(net, lay);
    let edge_by_id: HashMap<u64, &NetEdge> = net.edges.iter().map(|e| (e.id, e)).collect();
    let mut degree_by_id: HashMap<u64, usize> = HashMap::with_capacity(net.nodes.len());
    let mut built_nodes: std::collections::HashSet<u64> = std::collections::HashSet::new();
    for e in &net.edges {
        *degree_by_id.entry(e.a).or_default() += 1;
        *degree_by_id.entry(e.b).or_default() += 1;
        if e.bridge.is_some() || e.tunnel.is_some() {
            built_nodes.insert(e.a);
            built_nodes.insert(e.b);
        }
    }
    use rayon::prelude::*;
    let fallback = RoadStyle::builtin("asf2");
    // Build track geometry for each rail edge in parallel; crossing ramps are deduplicated
    // deterministically afterwards in edge order.
    let edge_results: Vec<(usize, Vec<Piece>, RailSpec, Option<Arc<Kit>>, f64, Vec<(f64, f64, bool, f64)>, (bool, bool), (bool, bool), (bool, bool), Meets)> = lay
        .edges
        .par_iter()
        .enumerate()
        .filter_map(|(idx, shape)| {
            let &edge = edge_by_id.get(&shape.edge)?;
            if !is_rail(&edge.family) || edge.bridge.is_some() || edge.tunnel.is_some() {
                return None;
            }
            let len_m = shape.to - shape.from;
            if len_m < 0.05 {
                return None;
            }
            let spec = RailSpec::for_edge(edge);
            let deg_a = degree_by_id.get(&edge.a).copied().unwrap_or(0);
            let deg_b = degree_by_id.get(&edge.b).copied().unwrap_or(0);
            let free = (deg_a == 1, deg_b == 1);
            let mut spots: Vec<(f64, f64, bool, f64)> = Vec::new();
            for c in all_crossings.iter().filter(|c| c.rail_idx == idx) {
                let road = &lay.edges[c.road_idx];
                let (hr, hd) = (shape.curve.at(c.rail_s).1, road.curve.at(c.road_s).1);
                let sin = cross(hr, hd);
                let sin = if sin < 0.0 { sin.min(-0.18) } else { sin.max(0.18) };
                let half = (road.half * (1.0 - 2.0 * approach(net, styles, road).1) / sin.abs()).min(28.0);
                if let Some(prev) = spots.iter_mut().find(|(s, _, _, _)| (*s - c.rail_s).abs() < 1.5) {
                    prev.1 = prev.1.max(half);
                    prev.2 |= c.paved;
                } else {
                    spots.push((c.rail_s, half, c.paved, dot(hr, hd) / sin));
                }
            }
            let built_end = (built_nodes.contains(&edge.a), built_nodes.contains(&edge.b));
            let joined = (deg_a >= 2, deg_b >= 2);
            let meets = Meets::of(&switches, idx);
            let track = Track {
                shape_idx: idx,
                shape,
                spec: &spec,
                lay,
                ground,
                map_id,
                free,
                joined,
                crossings: &spots,
                built_end,
                meets: &meets,
            };
            let kit = kit_of(edge, textures);
            let deck_rails = kit.as_ref().filter(|_| built_end.0 || built_end.1).map(|(_, k)| deck_rail_height(&spec, k)).unwrap_or(0.0);
            let built = match &kit {
                Some((name, k)) => of_kit(&track, k, name, deck_rails),
                None => build_ground_edge(&track),
            };
            Some((idx, built, spec, kit.map(|(_, k)| k), deck_rails, spots, free, joined, built_end, meets))
        })
        .collect();

    let mut out = Vec::new();
    let mut approaches = Vec::new();
    let mut ramped = std::collections::HashSet::new();
    for (idx, mut built, spec, kit, deck_rails, spots, free, joined, built_end, meets) in edge_results {
        let shape = &lay.edges[idx];
        let track = Track {
            shape_idx: idx,
            shape,
            spec: &spec,
            lay,
            ground,
            map_id,
            free,
            joined,
            crossings: &spots,
            built_end,
            meets: &meets,
        };
        // The roads come up to the rails where they cross it.
        let mut deck_spec = spec.clone();
        if let Some(k) = kit.as_ref().filter(|k| k.manifest.gauge > 0.3) {
            deck_spec.gauge = k.manifest.gauge as f64;
        }
        let top = |s: f64| match &kit {
            Some(k) => kit_level(&track, k, deck_rails, s) + k.manifest.rails as f64,
            None => track.rail_top(s),
        };
        for c in all_crossings.iter().filter(|c| c.rail_idx == idx) {
            if !ramped.insert((c.road_idx, (c.road_s * 2.0).round() as i64)) {
                continue;
            }
            let style = edge_by_id.get(&lay.edges[c.road_idx].edge).and_then(|e| styles.get(&e.family)).unwrap_or(&fallback);
            built.extend(crossing_ramp(c, lay, style, approach(net, styles, &lay.edges[c.road_idx]), &deck_spec, ground, map_id, &top, &mut approaches));
        }
        for p in &mut built {
            for l in p.model.lods.iter_mut().filter(|l| l.resolution < 1000.0) {
                l.set_property("lodnoshadow", "1");
            }
        }
        out.extend(built);
    }
    for s in &switches {
        out.extend(switch_stand(net, lay, ground, map_id, s));
    }
    (out, approaches)
}

/// The lever that sets a switch, beside the line where each track leaves it, on the other side.
fn switch_stand(net: &RoadNet, lay: &Layout, ground: &Ground, map_id: &str, s: &Switch) -> Vec<Piece> {
    let Some(edge) = net.edge(lay.edges[s.line[0]].edge) else { return Vec::new() };
    let spec = RailSpec::for_edge(edge);
    let mut out = Builder::new(map_id, 2.0, "iron");
    let skins = RailSkins::new(&mut out, &spec, false);
    for &leaving in &s.leaving {
        // The way the track leaving sets off, and the line it sets off along.
        let way = |i: usize| {
            let c = &lay.edges[i].curve;
            let (p0, _) = c.at(0.0);
            if len(sub(p0, s.at)) < len(sub(c.at(c.length()).0, s.at)) { c.at(2.0) } else { let (p, h) = c.at(c.length() - 2.0); (p, mul(h, -1.0)) }
        };
        let (gone, _) = way(leaving);
        let (along, h) = (0..2).map(|k| way(s.line[k])).max_by(|a, b| dot(sub(a.0, s.at), sub(gone, s.at)).total_cmp(&dot(sub(b.0, s.at), sub(gone, s.at)))).unwrap_or((s.at, [1.0, 0.0]));
        let side = if dot(sub(gone, along), left(h)) > 0.0 { -1.0 } else { 1.0 };
        let d = side * (spec.gauge * 0.5 + 1.8);
        let foot = add(add(s.at, mul(h, 1.2)), mul(left(h), d));
        let y = ground.height(foot);
        let at = |a: f64, c: f64, dy: f64| up(add(add(foot, mul(h, a)), mul(left(h), c)), y + dy);
        let block = [at(-0.35, -0.25, -0.2), at(0.35, -0.25, -0.2), at(0.35, 0.25, -0.2), at(-0.35, 0.25, -0.2), at(-0.35, -0.25, 0.25), at(0.35, -0.25, 0.25), at(0.35, 0.25, 0.25), at(-0.35, 0.25, 0.25)];
        out.solid(0.0, skins.sleeper, &block, 1, false);
        out.hull(0.0, block);
        let post = out.beam(0.0, skins.rail_web, at(0.0, 0.0, 0.2), at(0.0, 0.0, 1.05), 0.1, 0.1, false);
        out.hull(0.0, post);
        out.beam(0.0, skins.rail_web, at(0.0, 0.0, 0.3), at(0.55, -side * 0.15, 0.75), 0.05, 0.05, true);
        // The target that shows which way it is set.
        out.beam(0.0, skins.tie_plate, at(-0.2, 0.0, 1.05), at(0.2, 0.0, 1.05), 0.04, 0.4, true);
    }
    out.pieces("house", "railway")
}

/// Height of the tops of the rails of `kit` on a bridge or in a tunnel (its `deck` part, or
/// the editor's deck rails without one). Computed once per track instead of at every vertex.
fn deck_rail_height(spec: &RailSpec, kit: &Kit) -> f64 {
    kit::rails_of(kit, "deck").map_or(spec.sleeper_expose + 0.014 + spec.rail_h, |r| r.1)
}

/// Height the ground of the parts of a track kit is laid at, at `s`: the ground, coming to the
/// height of the rails of a bridge or tunnel the track meets.
fn kit_level(tr: &Track, kit: &Kit, deck_rails: f64, s: f64) -> f64 {
    let rails = kit.manifest.rails as f64;
    let mut y = tr.follow(s);
    if tr.built_end.0 {
        y += (deck_rails - rails) * (1.0 - smoothstep(0.0, 4.5, s - tr.shape.from));
    }
    if tr.built_end.1 {
        y += (deck_rails - rails) * (1.0 - smoothstep(0.0, 4.5, tr.shape.to - s));
    }
    y - tr.sunk(s)
}

/// A track laid of the parts of a kit: its track parts along it on the ground, its buffer stops,
/// and its level crossings (the kit's, or slabs the editor makes) on the track, as high as its
/// rails. It comes to the height of the rails of a bridge or tunnel it meets.
fn of_kit(tr: &Track, kit: &Kit, name: &str, deck_rails: f64) -> Vec<Piece> {
    let Track { shape_idx, shape, spec, lay, ground, map_id, free, crossings, .. } = *tr;
    let rails = kit.manifest.rails as f64;
    let height = |s: f64| kit_level(tr, kit, deck_rails, s);
    let run = Run::alone(lay, shape_idx);
    let along = |t: f64| height(shape.from + t);
    let folder = format!("{}\\{}", map_id.to_ascii_lowercase(), super::MODEL_FOLDER);
    let on_track = Laying { run: &run, lay, ground, half: kit.manifest.half as f64, beside: None, sink: 0.0, map: "railway".into(), folder: folder.clone(), free: &|_| true, house: true, towers: Vec::new(), track: Some(&along) };
    let mut out = kit::track(kit, name, &on_track, "track", 0.0, run.length);

    // What the kit does not have, the editor makes.
    let mut spec = spec.clone();
    if kit.manifest.gauge > 0.3 {
        spec.gauge = kit.manifest.gauge as f64;
    }
    let mut made = Builder::new(map_id, run.length, "dirt");
    let skins = RailSkins::new(&mut made, &spec, false);
    if spec.buffer_stop && run.length >= 2.2 {
        for (is_free, at_end) in [(free.0, false), (free.1, true)] {
            if !is_free {
                continue;
            }
            if kit.parts.contains_key("buffer") {
                out.extend(kit::buffer(kit, name, &on_track, at_end));
                continue;
            }
            let (end, inward) = if at_end { (shape.to, -1.0) } else { (shape.from, 1.0) };
            let s_at = (end + inward * 0.55).clamp(shape.from, shape.to);
            let (p, h) = shape.curve.at(s_at);
            add_buffer_stop(&mut made, s_at - shape.from, &spec, &skins, p, mul(h, inward), height(s_at) + rails);
        }
    }
    for &(cs, hw, paved, skew) in crossings {
        let (a, z) = ((cs - hw).max(shape.from), (cs + hw).min(shape.to));
        if z - a < 0.3 {
            continue;
        }
        if kit.parts.contains_key("crossing") {
            out.extend(kit::track(kit, name, &on_track, "crossing", a - shape.from, z - shape.from));
        } else {
            crossing_slabs(&mut made, shape, &spec, &skins, (a, z, paved, skew), &height, rails - 0.008);
        }
    }
    for p in &mut out {
        p.part = super::packing::Part::Roads;
    }
    out.extend(made.pieces("house", "railway"));
    out
}

/// Builds a ground-following 3D railway track along `shape`.
fn build_ground_edge(tr: &Track) -> Vec<Piece> {
    let Track { shape, spec, ground, map_id, free, crossings, .. } = *tr;
    let total = shape.to - shape.from;
    let mut out = Builder::new(map_id, total, "dirt");
    let skins = RailSkins::new(&mut out, spec, false);

    let step = 1.5;
    let mut st = steps(shape.from, shape.to, step);
    // Stations at the ends of every crossing deck, where its sleepers stop.
    for &(cs, hw, _, _) in crossings {
        for edge_s in [cs - hw, cs + hw] {
            if edge_s > shape.from + 0.05 && edge_s < shape.to - 0.05 {
                st.push(edge_s);
            }
        }
    }
    st.sort_by(|a, b| a.total_cmp(b));
    st.dedup_by(|a, b| (*a - *b).abs() < 0.04);
    let ts: Vec<f64> = st.iter().map(|s| s - shape.from).collect();
    // The ballast keeps its height through level crossings (the road is brought up to the rails
    // there) and comes down to the deck at bridges and tunnels.
    let ballast_lift = |s: f64| tr.lift(s);
    let track_top_y = |s: f64| -> f64 { tr.follow(s) + ballast_lift(s) - tr.sunk(s) };

    // 1. Beveled gravel ballast embankment (flat crown -> soft rounded shoulder -> wide gentle
    // slope down to terrain -> buried toe skirt so steep side-slopes never show gaps).
    if spec.ballast_kind != "none" {
        let crown_h = spec.ballast_top_half;
        let shoulder_h = crown_h + (spec.ballast_bot_half - crown_h) * 0.28;
        let toe_h = spec.ballast_bot_half;
        let skirt_h = toe_h + 0.20;
        let shoulder_drop = (spec.ballast_height * 0.22).clamp(0.025, 0.075);

        let pt_at = |s: f64, d: f64, y: f64| {
            let (p, h) = shape.curve.at(s);
            up(add(p, mul(left(h), d)), y)
        };
        let mut top_l = Vec::with_capacity(st.len());
        let mut top_r = Vec::with_capacity(st.len());
        let mut sh_l = Vec::with_capacity(st.len());
        let mut sh_r = Vec::with_capacity(st.len());
        let mut toe_l = Vec::with_capacity(st.len());
        let mut toe_r = Vec::with_capacity(st.len());
        let mut sk_l = Vec::with_capacity(st.len());
        let mut sk_r = Vec::with_capacity(st.len());

        for &s in &st {
            let (p, h) = shape.curve.at(s);
            let l = left(h);
            let yt = track_top_y(s);
            top_l.push(up(add(p, mul(l, crown_h)), yt));
            top_r.push(up(sub(p, mul(l, crown_h)), yt));

            let ql_sh = add(p, mul(l, shoulder_h));
            let qr_sh = sub(p, mul(l, shoulder_h));
            let yl_sh = (yt - shoulder_drop).max(ground.height(ql_sh) + 0.015);
            let yr_sh = (yt - shoulder_drop).max(ground.height(qr_sh) + 0.015);
            sh_l.push(up(ql_sh, yl_sh));
            sh_r.push(up(qr_sh, yr_sh));

            let ql_toe = add(p, mul(l, toe_h));
            let qr_toe = sub(p, mul(l, toe_h));
            let yl_toe = ground.height(ql_toe).min(yl_sh - 0.02) - 0.03;
            let yr_toe = ground.height(qr_toe).min(yr_sh - 0.02) - 0.03;
            toe_l.push(up(ql_toe, yl_toe));
            toe_r.push(up(qr_toe, yr_toe));

            let ql_sk = add(p, mul(l, skirt_h));
            let qr_sk = sub(p, mul(l, skirt_h));
            sk_l.push(up(ql_sk, yl_toe - spec.skirt_depth));
            sk_r.push(up(qr_sk, yr_toe - spec.skirt_depth));
        }

        let top_w = crown_h * 2.0;
        let sh_w = (shoulder_h - crown_h).hypot(shoulder_drop);
        let slope_w = (toe_h - shoulder_h).hypot(spec.ballast_height);
        // The ballast runs on under level crossings, where the road's ramps cover it.
        for k in 1..st.len() {
            let mid_s = (st[k - 1] + st[k]) * 0.5;
            let mid = (ts[k - 1] + ts[k]) * 0.5;
            let l = left(shape.curve.at(mid_s).1);
            let mut quad = |a: &[V], b: &[V], va: f64, vb: f64, n: V| {
                out.face(mid, skins.ballast, &[a[k - 1], a[k], b[k], b[k - 1]], &[[ts[k - 1], va], [ts[k], va], [ts[k], vb], [ts[k - 1], vb]], n, false);
            };
            quad(&top_r, &top_l, 0.0, top_w, [0.0, 1.0, 0.0]);
            quad(&top_l, &sh_l, top_w, top_w + sh_w, [l[0] * 0.35, 0.94, l[1] * 0.35]);
            quad(&sh_l, &toe_l, top_w + sh_w, top_w + sh_w + slope_w, [l[0] * 0.65, 0.76, l[1] * 0.65]);
            quad(&toe_l, &sk_l, top_w + sh_w + slope_w, top_w + sh_w + slope_w + spec.skirt_depth, [l[0], 0.15, l[1]]);
            quad(&sh_r, &top_r, -sh_w, 0.0, [-l[0] * 0.35, 0.94, -l[1] * 0.35]);
            quad(&toe_r, &sh_r, -(sh_w + slope_w), -sh_w, [-l[0] * 0.65, 0.76, -l[1] * 0.65]);
            quad(&sk_r, &toe_r, -(sh_w + slope_w + spec.skirt_depth), -(sh_w + slope_w), [-l[0], 0.15, -l[1]]);
        }

        // Closed sloped end ramp at free dead ends (`degree == 1`) so the ballast tapers into the ground.
        for (is_free, idx, dir) in [(free.0, 0usize, -1.0f64), (free.1, st.len() - 1, 1.0f64)] {
            if !is_free {
                continue;
            }
            let s = st[idx];
            let (p, h) = shape.curve.at(s);
            let l = left(h);
            let out_dir = mul(h, dir);
            let tip = add(p, mul(out_dir, 1.35));
            let tip_l = add(tip, mul(l, toe_h));
            let tip_r = sub(tip, mul(l, toe_h));
            let y_l = ground.height(tip_l).min(top_l[idx][1] - 0.04) - spec.skirt_depth;
            let y_r = ground.height(tip_r).min(top_r[idx][1] - 0.04) - spec.skirt_depth;
            let bl_tip = up(tip_l, y_l);
            let br_tip = up(tip_r, y_r);
            let t = ts[idx];
            let n_out = [out_dir[0], 0.65, out_dir[1]];
            out.face(t, skins.ballast, &[top_r[idx], top_l[idx], bl_tip, br_tip], &[[0.0, 0.0], [top_w, 0.0], [top_w, 1.5], [0.0, 1.5]], n_out, false);
            out.face(t, skins.ballast, &[top_l[idx], toe_l[idx], bl_tip], &[[0.0, 0.0], [1.2, 0.0], [0.6, 1.3]], [l[0], 0.45, l[1]], false);
            out.face(t, skins.ballast, &[top_r[idx], br_tip, toe_r[idx]], &[[0.0, 0.0], [1.2, 0.0], [0.6, 1.3]], [-l[0], 0.45, -l[1]], false);
        }

        // 2. Walkable roadway surface & smooth collision hulls along the embankment.
        let rw_surface = if spec.ballast_kind == "concrete" { "concrete_ext" } else { "gravel_large_ext" };
        let mut hull_from: Option<usize> = None;
        for k in 1..st.len() {
            let mid_t = (ts[k - 1] + ts[k]) * 0.5;
            let walk_y = spec.sleeper_expose * 0.5;
            let lift = |v: V| [v[0], v[1] + walk_y, v[2]];
            out.walk(mid_t, rw_surface, [lift(top_r[k - 1]), lift(top_r[k]), lift(top_l[k]), lift(top_l[k - 1])]);
            out.walk(mid_t, rw_surface, [lift(top_l[k - 1]), lift(top_l[k]), toe_l[k], toe_l[k - 1]]);
            out.walk(mid_t, rw_surface, [toe_r[k - 1], toe_r[k], lift(top_r[k]), lift(top_r[k - 1])]);

            let start = *hull_from.get_or_insert(k - 1);
            if st[k] - st[start] >= 4.0 || k + 1 == st.len() {
                let h_mid = (ts[start] + ts[k]) * 0.5;
                out.hull(
                    h_mid,
                    [
                        sk_r[start],
                        sk_r[k],
                        sk_l[k],
                        sk_l[start],
                        top_r[start],
                        top_r[k],
                        top_l[k],
                        top_l[start],
                    ],
                );
                hull_from = None;
            }
        }
        let _ = pt_at;
    } else {
        // Embedded track without ballast embankment: keep a walkable strip & shallow hull.
        for k in 1..st.len() {
            let mid_t = (ts[k - 1] + ts[k]) * 0.5;
            let half = spec.gauge * 0.5 + 0.4;
            let q = |s: f64, d: f64| {
                let (p, h) = shape.curve.at(s);
                up(add(p, mul(left(h), d)), track_top_y(s) + 0.02)
            };
            out.walk(mid_t, "gravel_large_ext", [q(st[k - 1], -half), q(st[k], -half), q(st[k], half), q(st[k - 1], half)]);
        }
    }

    // 3. Sleepers, tie-plates, and twin 3D I-beam steel rails.
    let in_crossing = |s: f64| -> bool {
        crossings.iter().any(|&(cs, hw, _, _)| (s - cs).abs() < hw - 0.2) || tr.on_line_sleepers(s)
    };
    lay_sleepers_and_rails(
        &mut out,
        spec,
        &skins,
        &st,
        &ts,
        |s| {
            let (p, h) = shape.curve.at(s);
            (p, h, track_top_y(s))
        },
        &in_crossing,
        &|s| tr.stretch(s),
        true,
    );

    // 4. Optional 3D railway buffer stops (kozioł oporowy) at free dead ends.
    if spec.buffer_stop && total >= 2.2 {
        for (is_free, end_s, inward_dir) in [(free.0, shape.from, 1.0f64), (free.1, shape.to, -1.0f64)] {
            if !is_free {
                continue;
            }
            let s_at = (end_s + inward_dir * 0.55).clamp(shape.from, shape.to);
            let (p, h) = shape.curve.at(s_at);
            let dir = mul(h, inward_dir);
            let y_rail = track_top_y(s_at) + spec.sleeper_expose + spec.rail_h;
            add_buffer_stop(&mut out, s_at - shape.from, spec, &skins, p, dir, y_rail);
        }
    }

    // 5. Level-crossing deck slabs.
    for &(cs, hw, paved, skew) in crossings {
        let s0 = (cs - hw).max(shape.from);
        let s1 = (cs + hw).min(shape.to);
        if s1 - s0 >= 0.3 {
            crossing_slabs(&mut out, shape, spec, &skins, (s0, s1, paved, skew), &track_top_y, spec.sleeper_expose + spec.rail_h - 0.008);
        }
    }

    out.pieces("house", "railway")
}

/// Half the width of the deck of a level crossing: spans the full track and ballast embankment
/// when ballast is present so the crossing covers the whole embankment width.
fn deck_half(spec: &RailSpec) -> f64 {
    let min_half = spec.gauge * 0.5 + 1.15;
    if spec.ballast_kind == "none" {
        min_half
    } else {
        min_half.max(spec.ballast_bot_half)
    }
}

/// DayZ-style level-crossing deck slabs from `s0` to `s1` along `shape` (concrete slabs for paved
/// roads, timber planks for unpaved roads), `deck_h` over `base`, with flangeway grooves along
/// both rails. They are level out to `deck_half`, where the road's ramps meet them, and their
/// ends run along the road's edges: each metre to the left they move `skew` metres along.
fn crossing_slabs(out: &mut Builder, shape: &EdgeShape, spec: &RailSpec, skins: &RailSkins, (s0, s1, paved, skew): (f64, f64, bool, f64), base: &dyn Fn(f64) -> f64, deck_h: f64) {
    {
        let c_st = steps(s0, s1, 1.2);
        let c_ts: Vec<f64> = c_st.iter().map(|s| s - shape.from).collect();
        let half_g = spec.gauge * 0.5;
        let groove = 0.045;
        let inner_w = (half_g - spec.rail_head_half - groove).max(0.15);
        let outer_in = half_g + spec.rail_head_half + 0.03;
        let outer_out = deck_half(spec);
        let deck_skin = if paved { skins.crossing_concrete } else { skins.crossing };
        let rw_name = if paved { "concrete_ext" } else { "wood_planks_ext" };
        let pt = |s: f64, d: f64, dy: f64| {
            let s = s + d * skew;
            let (p, h) = shape.curve.at(s);
            up(add(p, mul(left(h), d)), base(s) + dy)
        };
        let il: Vec<V> = c_st.iter().map(|&s| pt(s, inner_w, deck_h)).collect();
        let ir: Vec<V> = c_st.iter().map(|&s| pt(s, -inner_w, deck_h)).collect();
        let il_b: Vec<V> = c_st.iter().map(|&s| pt(s, inner_w, 0.0)).collect();
        let ir_b: Vec<V> = c_st.iter().map(|&s| pt(s, -inner_w, 0.0)).collect();
        // Slabs are skewed along the track by `d * skew`; match their U coordinate to the actual
        // along-track position `c_ts[k] + d * skew` so the concrete/timber texture stays metric
        // and unsheared even on sharp crossing angles.
        let skewed_band = |out: &mut Builder, skin: Skin, a: &[V], b: &[V], ua_off: f64, ub_off: f64, va: f64, vb: f64, n: &dyn Fn(usize) -> V, detail: bool| {
            for k in 1..c_ts.len() {
                let mid = (c_ts[k - 1] + c_ts[k]) * 0.5;
                let uv = [
                    [c_ts[k - 1] + ua_off, va],
                    [c_ts[k] + ua_off, va],
                    [c_ts[k] + ub_off, vb],
                    [c_ts[k - 1] + ub_off, vb],
                ];
                out.face(mid, skin, &[a[k - 1], a[k], b[k], b[k - 1]], &uv, n(k), detail);
            }
        };
        let up_n = |_: usize| [0.0, 1.0, 0.0];
        skewed_band(out, deck_skin, &ir, &il, -inner_w * skew, inner_w * skew, -inner_w, inner_w, &up_n, false);
        // Side curbs of the inner slab inside the flangeway grooves.
        skewed_band(out, deck_skin, &il_b, &il, inner_w * skew, inner_w * skew, 0.0, deck_h, &|k| {
            let l = left(shape.curve.at(c_st[k]).1);
            [l[0], 0.0, l[1]]
        }, false);
        skewed_band(out, deck_skin, &ir, &ir_b, -inner_w * skew, -inner_w * skew, 0.0, deck_h, &|k| {
            let l = left(shape.curve.at(c_st[k]).1);
            [-l[0], 0.0, -l[1]]
        }, false);
        // End caps of the inner slab (length and normal follow the skewed end edge).
        let end_scale = 1.0_f64.hypot(skew);
        let end_normal = |idx: usize, dir: f64| -> V {
            let h = shape.curve.at(c_st[idx]).1;
            let l = left(h);
            let n2 = sub(h, mul(l, skew));
            let inv = dir / len(n2).max(1e-6);
            [n2[0] * inv, 0.0, n2[1] * inv]
        };
        for (idx, dir) in [(0usize, -1.0), (c_st.len() - 1, 1.0)] {
            let n = end_normal(idx, dir);
            let w_end = inner_w * 2.0 * end_scale;
            out.face(c_ts[idx], deck_skin, &[ir_b[idx], il_b[idx], il[idx], ir[idx]], &[[0.0, 0.0], [w_end, 0.0], [w_end, deck_h], [0.0, deck_h]], n, false);
        }
        // Outer slabs level out to the edge of the deck on both sides, with their edges and ends
        // closed, plus steel flangeway guard rails lining the inner wheel grooves.
        let mut ramp_l = Vec::new();
        let mut ramp_r = Vec::new();
        for side in [-1.0, 1.0] {
            let near: Vec<V> = c_st.iter().map(|&s| pt(s, side * outer_in, deck_h)).collect();
            let near_b: Vec<V> = c_st.iter().map(|&s| pt(s, side * outer_in, -0.02)).collect();
            let far: Vec<V> = c_st.iter().map(|&s| pt(s, side * outer_out, deck_h)).collect();
            let far_b: Vec<V> = c_st.iter().map(|&s| pt(s, side * outer_out, -0.4)).collect();
            let slab_w = outer_out - outer_in;
            let out_side = |k: usize| {
                let l = left(shape.curve.at(c_st[k]).1);
                [l[0] * side, 0.0, l[1] * side]
            };
            if side > 0.0 {
                skewed_band(out, deck_skin, &near, &far, outer_in * skew, outer_out * skew, outer_in, outer_out, &up_n, false);
                skewed_band(out, deck_skin, &far, &far_b, outer_out * skew, outer_out * skew, 0.0, deck_h + 0.4, &out_side, false);
                ramp_l = far.clone();
            } else {
                skewed_band(out, deck_skin, &far, &near, -outer_out * skew, -outer_in * skew, -outer_out, -outer_in, &up_n, false);
                skewed_band(out, deck_skin, &far_b, &far, -outer_out * skew, -outer_out * skew, 0.0, deck_h + 0.4, &out_side, false);
                ramp_r = far.clone();
            }
            for (idx, dir) in [(0usize, -1.0), (c_st.len() - 1, 1.0)] {
                let n = end_normal(idx, dir);
                let w_end = slab_w * end_scale;
                out.face(c_ts[idx], deck_skin, &[near_b[idx], far_b[idx], far[idx], near[idx]], &[[0.0, 0.0], [w_end, 0.0], [w_end, deck_h + 0.4], [0.0, deck_h]], n, false);
            }
            // Steel flangeway check-rail / curb trim lining the inner groove edge.
            let g_in_d = side * (inner_w - 0.035);
            let g_out_d = side * inner_w;
            let g_in: Vec<V> = c_st.iter().map(|&s| pt(s, g_in_d, deck_h + 0.004)).collect();
            let g_out: Vec<V> = c_st.iter().map(|&s| pt(s, g_out_d, deck_h + 0.004)).collect();
            if side > 0.0 {
                skewed_band(out, skins.tie_plate, &g_in, &g_out, g_in_d * skew, g_out_d * skew, 0.0, 0.04, &up_n, true);
            } else {
                skewed_band(out, skins.tie_plate, &g_out, &g_in, g_out_d * skew, g_in_d * skew, 0.0, 0.04, &up_n, true);
            }
        }
        for k in 1..c_st.len() {
            let mid = (c_ts[k - 1] + c_ts[k]) * 0.5;
            out.walk(mid, rw_name, [ramp_r[k - 1], ramp_r[k], ramp_l[k], ramp_l[k - 1]]);
        }
    }
}

/// Slope of the road coming up to the rails at a level crossing.
const RAMP_GRADE: f64 = 0.07;
/// Shortest and longest the road takes to come up to the rails, m.
const RAMP_LENGTH: (f64, f64) = (4.0, 20.0);
/// How high a concrete approach stands over the road where it starts, m: the road ends at
/// its edge.
const APPROACH_LIP: f64 = 0.06;
/// The road brought up to the rails at level crossing `c`, as real crossings are: as high as
/// the rails (`top` along the track) across the deck, and down along the road at a gentle
/// slope to the road on the ground beyond, with walls at its sides of the concrete (or timber)
/// of the crossing's deck, which go down to nothing where it meets the ground, collision and a
/// roadway so cars and people go over the track. It lies over the road and the ballast under it,
/// as wide as the part of the road's texture that is not see-through (`band` in from its edges,
/// as u), so nothing is seen through its edges and the road's ragged shoulders on the ground
/// show at the foot of its walls. A concrete approach (`concrete`) is of concrete instead, as
/// wide as the whole road, and starts a little over it, so the road ends before it: where along
/// the road it lies goes to `approaches`, and the road is cut there.
#[allow(clippy::too_many_arguments)]
fn crossing_ramp(c: &LevelCrossing, lay: &Layout, style: &RoadStyle, (concrete, band): (bool, f64), spec: &RailSpec, ground: &Ground, map_id: &str, top: &dyn Fn(f64) -> f64, approaches: &mut Vec<(usize, f64, f64)>) -> Vec<Piece> {
    let rail = &lay.edges[c.rail_idx];
    let road = &lay.edges[c.road_idx];
    let (pr, hr) = rail.curve.at(c.rail_s);
    let hd = road.curve.at(c.road_s).1;
    let sin_a = cross(hr, hd).abs().clamp(0.18, 1.0);
    let cos_a = (1.0 - sin_a * sin_a).max(0.0).sqrt();
    let flat = deck_half(spec);
    let rise = top(c.rail_s) - ground.height(pr);
    if rise < 0.05 || road.to - road.from < 0.5 {
        return Vec::new();
    }
    let long = (rise / RAMP_GRADE).clamp(RAMP_LENGTH.0, RAMP_LENGTH.1);
    // As far along the road as the ramp goes, on its far edge too when it crosses at a slant.
    let reach = (flat + long * sin_a + road.half * cos_a) / sin_a + 0.5;
    let (a, z) = ((c.road_s - reach).max(road.from), (c.road_s + reach).min(road.to));
    if z - a < 0.5 {
        return Vec::new();
    }
    // Lines of the same height run along the track: as high as the rails (a little under them,
    // so the deck lies on it) out to the edge of the deck, then down to the road.
    let height = |p: P| {
        let v = sub(p, pr);
        let rails = top((c.rail_s + dot(v, hr)).clamp(rail.from, rail.to)) - 0.03;
        let road_y = ground.height(p) + if concrete { APPROACH_LIP } else { 0.02 };
        let k = smoothstep(0.0, long, (cross(hr, v).abs() - flat).max(0.0) / sin_a);
        (rails + (road_y - rails) * k).max(road_y)
    };
    let mut b = Builder::new(map_id, z - a, "dirt");
    let skins = RailSkins::new(&mut b, spec, false);
    let skin = if concrete { skins.crossing_concrete } else { b.road(style) };
    let surface = if concrete { "concrete_ext".to_string() } else { super::structure::road_surface(style, false) };
    // Metres across a concrete approach, for its texture.
    let across = road.half * (1.0 - 2.0 * band);
    let (ul, ur) = road.u_pair();
    let pt = |s: f64, c: f64| -> (V, [f64; 2]) {
        let (l, r) = road.section(s);
        let t = 0.5 + c * (0.5 - band);
        let p = [r[0] + (l[0] - r[0]) * t, r[1] + (l[1] - r[1]) * t];
        let uv = if concrete { [c * across, s] } else { [ur as f64 + (ul as f64 - ur as f64) * t, road.v_at(s)] };
        (up(p, height(p)), uv)
    };
    const COLS: [f64; 9] = [-1.0, -0.75, -0.5, -0.25, 0.0, 0.25, 0.5, 0.75, 1.0];
    let span = steps(a, z, 1.0);
    let wall = if c.paved || concrete { skins.crossing_concrete } else { skins.crossing };
    // The ends of a concrete approach, where the road comes to it.
    if concrete {
        approaches.push((c.road_idx, a, z));
        for (s, sign) in [(a, -1.0), (z, 1.0)] {
            let heading = road.curve.at(s).1;
            let line: Vec<V> = COLS.iter().map(|&cc| pt(s, cc).0).collect();
            let feet: Vec<V> = line.iter().map(|v| up([v[0], v[2]], ground.height([v[0], v[2]]) - 0.3)).collect();
            for k in 1..line.len() {
                let uv = [[COLS[k - 1] * across, 0.0], [COLS[k] * across, 0.0], [COLS[k] * across, line[k][1] - feet[k][1]], [COLS[k - 1] * across, line[k - 1][1] - feet[k - 1][1]]];
                b.face(s - a, wall, &[line[k - 1], line[k], feet[k], feet[k - 1]], &uv, [heading[0] * sign, 0.0, heading[1] * sign], false);
            }
        }
    }
    for w in span.windows(2) {
        let mid = (w[0] + w[1]) * 0.5 - a;
        for cc in COLS.windows(2) {
            let (p0, uv0) = pt(w[0], cc[0]);
            let (p1, uv1) = pt(w[1], cc[0]);
            let (p2, uv2) = pt(w[1], cc[1]);
            let (p3, uv3) = pt(w[0], cc[1]);
            b.face(mid, skin, &[p0, p1, p2], &[uv0, uv1, uv2], [0.0, 1.0, 0.0], false);
            b.face(mid, skin, &[p0, p2, p3], &[uv0, uv2, uv3], [0.0, 1.0, 0.0], false);
            b.walk(mid, &surface, [p0, p1, p2, p3]);
        }
        // Walls down into the ground at its sides, of the deck's concrete (or timber): from as
        // high as the deck by the track to nothing where the road is on the ground again. Over
        // the track there is none: the end of the deck is there, and the track goes on out
        // under it.
        let from_track = |v: V| cross(hr, sub([v[0], v[2]], pr)).abs();
        for side in [-1.0, 1.0] {
            let (l, r) = road.section(w[0]);
            let out = mul(sub(l, r), side / len(sub(l, r)).max(1e-6));
            let (e0, e1) = (pt(w[0], side).0, pt(w[1], side).0);
            if from_track(e0).max(from_track(e1)) < flat {
                continue;
            }
            let foot = |v: V| up([v[0], v[2]], ground.height([v[0], v[2]]) - 0.3);
            let (f0, f1) = (foot(e0), foot(e1));
            let uv = [[w[0], 0.0], [w[1], 0.0], [w[1], e1[1] - f1[1]], [w[0], e0[1] - f0[1]]];
            b.face(mid, wall, &[e0, e1, f1, f0], &uv, [out[0], 0.0, out[1]], false);
        }
    }
    // Collision: a part for every 2 m along it and a quarter of its width.
    let low = |v: V| up([v[0], v[2]], ground.height([v[0], v[2]]) - 0.3);
    for w in steps(a, z, 2.0).windows(2) {
        let mid = (w[0] + w[1]) * 0.5 - a;
        for cc in [[-1.0, -0.5], [-0.5, 0.0], [0.0, 0.5], [0.5, 1.0]] {
            let top4 = [pt(w[0], cc[0]).0, pt(w[1], cc[0]).0, pt(w[1], cc[1]).0, pt(w[0], cc[1]).0];
            b.hull(mid, [low(top4[0]), low(top4[1]), low(top4[2]), low(top4[3]), top4[0], top4[1], top4[2], top4[3]]);
        }
    }
    let mut out = b.pieces("house", "hide");
    for p in &mut out {
        for l in p.model.lods.iter_mut().filter(|l| l.resolution < 1000.0) {
            l.set_property("lodnoshadow", "1");
        }
    }
    out
}

/// Builds a 3D steel-and-timber railway buffer stop (kozioł oporowy) standing on the rails at `p`,
/// facing `inward` along the track.
fn add_buffer_stop(out: &mut Builder, t: f64, spec: &RailSpec, skins: &RailSkins, p: P, inward: P, y_rail: f64) {
    let l = left(inward);
    let half_g = spec.gauge * 0.5;
    let h_buf = if spec.gauge < 1.1 { 0.68 } else { 1.02 };
    let front_off = 1.05;
    let back_off = -0.35;
    let pt = |along: f64, across: f64, y: f64| up(add(add(p, mul(inward, along)), mul(l, across)), y);

    // Inclined front and rear steel A-frame struts on both rails.
    for side in [-1.0, 1.0] {
        let d = side * half_g;
        let top = pt(0.25, d, y_rail + h_buf);
        let front_foot = pt(front_off, d, y_rail - 0.02);
        let back_foot = pt(back_off, d, y_rail - 0.02);
        out.beam(t, skins.rail_web, front_foot, top, 0.11, 0.11, false);
        out.beam(t, skins.rail_web, back_foot, top, 0.10, 0.10, false);
    }
    // Horizontal cross-beam (buffer plank) across the track.
    let beam_half = half_g + 0.34;
    let b_l = pt(0.32, beam_half, y_rail + h_buf - 0.04);
    let b_r = pt(0.32, -beam_half, y_rail + h_buf - 0.04);
    let c = out.beam(t, skins.crossing, b_r, b_l, 0.18, 0.28, false);
    out.hull(t, c);
}

/// Lays 3D sleepers and twin extruded I-beam steel rails onto a bridge deck or tunnel floor (`run`).
pub fn lay_on_deck(
    out: &mut Builder,
    spec: &RailSpec,
    run: &Run,
    lay: &Layout,
    ground: &Ground,
    part_idx: usize,
    indoors: Option<(f64, f64)>,
) {
    let p = &run.parts[part_idx];
    let s = &lay.edges[p.shape];
    let (a, z) = (p.start, p.start + s.to - s.from);
    if z - a < 0.05 {
        return;
    }
    let interior = indoors.is_some();
    let skins = RailSkins::new(out, spec, interior);
    let ts = steps(a, z, 1.5);
    lay_sleepers_and_rails(
        out,
        spec,
        &skins,
        &ts,
        &ts,
        |t| {
            let (pos, heading) = run.at(lay, t);
            let y = run.floor(lay, ground, t, 0.0);
            (pos, heading, y)
        },
        &|_| false,
        &|_| (0.0, 0.0),
        false,
    );
}

/// Shared generator for 3D sleepers, tie-plates, and twin Vignoles I-beam steel rails along any
/// sampled path. `sample(s)` returns `(world_xz, unit_heading_xz, ballast_or_deck_top_y)`.
#[allow(clippy::too_many_arguments)]
fn lay_sleepers_and_rails(
    out: &mut Builder,
    spec: &RailSpec,
    skins: &RailSkins,
    st: &[f64],
    ts: &[f64],
    sample: impl Fn(f64) -> (P, P, f64),
    skip_sleeper: &dyn Fn(f64) -> bool,
    stretch: &dyn Fn(f64) -> (f64, f64),
    cap_ends: bool,
) {
    if st.len() < 2 {
        return;
    }
    let s_from = st[0];
    let s_to = *st.last().unwrap();
    let total = s_to - s_from;
    let half_g = spec.gauge * 0.5;

    // 1. 3D sleepers (ties) + iron rail tie-plates (`detail = true` so distant LOD omits them).
    if spec.sleeper_kind != "none" {
        let count = ((total / spec.sleeper_spacing).floor() as usize).max(1);
        let half_l = spec.sleeper_len * 0.5;
        let half_w = spec.sleeper_w * 0.5;
        let plate_w = (spec.sleeper_w * 0.44).min(0.11);
        let plate_l = spec.rail_foot_half + 0.045;
        let plate_h = 0.018;
        for i in 0..count {
            let s = s_from + (i as f64 + 0.5) * (total / count as f64);
            if skip_sleeper(s) {
                continue;
            }
            let (p, h, y_top) = sample(s);
            let l = left(h);
            let t = s - s_from + ts[0];
            let y0 = y_top - 0.03;
            let y1 = y_top + spec.sleeper_expose;
            let corner = |along: f64, across: f64, y: f64| up(add(add(p, mul(h, along)), mul(l, across)), y);
            // Longer where it also carries a track leaving at a switch.
            let (more_l, more_r) = stretch(s);
            let (to_l, to_r) = (half_l + more_l, -half_l - more_r);
            let box8 = [
                corner(-half_w, to_r, y0),
                corner(half_w, to_r, y0),
                corner(half_w, to_l, y0),
                corner(-half_w, to_l, y0),
                corner(-half_w, to_r, y1),
                corner(half_w, to_r, y1),
                corner(half_w, to_l, y1),
                corner(-half_w, to_l, y1),
            ];
            out.solid(t, skins.sleeper, &box8, 1, true);

            // Iron baseplate / tie-plate + rail fastening clips under each rail foot.
            for side in [-1.0, 1.0] {
                let d = side * half_g;
                let pbox = [
                    corner(-plate_w, d - plate_l, y1 - 0.002),
                    corner(plate_w, d - plate_l, y1 - 0.002),
                    corner(plate_w, d + plate_l, y1 - 0.002),
                    corner(-plate_w, d + plate_l, y1 - 0.002),
                    corner(-plate_w, d - plate_l, y1 + plate_h),
                    corner(plate_w, d - plate_l, y1 + plate_h),
                    corner(plate_w, d + plate_l, y1 + plate_h),
                    corner(-plate_w, d + plate_l, y1 + plate_h),
                ];
                out.solid(t, skins.tie_plate, &pbox, 1, true);
                let clip_w = (plate_w * 0.42).max(0.025);
                let clip_h = 0.024;
                let clip_off = spec.rail_foot_half + 0.018;
                for c_side in [-1.0, 1.0] {
                    let cd = d + c_side * clip_off;
                    let cbox = [
                        corner(-clip_w, cd - 0.018, y1 + plate_h - 0.002),
                        corner(clip_w, cd - 0.018, y1 + plate_h - 0.002),
                        corner(clip_w, cd + 0.018, y1 + plate_h - 0.002),
                        corner(-clip_w, cd + 0.018, y1 + plate_h - 0.002),
                        corner(-clip_w, cd - 0.018, y1 + plate_h + clip_h),
                        corner(clip_w, cd - 0.018, y1 + plate_h + clip_h),
                        corner(clip_w, cd + 0.018, y1 + plate_h + clip_h),
                        corner(-clip_w, cd + 0.018, y1 + plate_h + clip_h),
                    ];
                    out.solid(t, skins.tie_plate, &cbox, 1, true);
                }
            }
        }
    }

    // 2. Twin extruded 3D Vignoles I-beam steel rails resting on the sleepers/tie-plates:
    //    wide flat foot -> sloped foot shoulder -> recessed narrow vertical web ->
    //    overhanging rail head -> bright metallic running surface on top.
    let fw = spec.rail_foot_half;
    let ww = (spec.rail_head_half * 0.42).max(0.012);
    let hw = spec.rail_head_half;
    let ht = hw * 0.88;
    let h = spec.rail_h;
    let y_foot_top = h * 0.16;
    let y_web_bot = h * 0.24;
    let y_web_top = h * 0.70;
    let y_head_bot = h * 0.77;
    let y_head_top = h;
    let plate_lift = if spec.sleeper_kind != "none" { 0.014 } else { 0.0 };

    // Profile rings on each side (`+1` left face of rail, `-1` right face of rail), ordered bottom->top.
    let profile: [(f64, f64); 6] = [
        (fw, 0.0),
        (fw * 0.88, y_foot_top),
        (ww, y_web_bot),
        (ww, y_web_top),
        (hw, y_head_bot),
        (ht, y_head_top),
    ];

    for side in [-1.0f64, 1.0f64] {
        let d = side * half_g;
        let mut lefts = Vec::with_capacity(st.len());
        let mut rings_l: [Vec<V>; 6] = std::array::from_fn(|_| Vec::with_capacity(st.len()));
        let mut rings_r: [Vec<V>; 6] = std::array::from_fn(|_| Vec::with_capacity(st.len()));
        for &s in st {
            let (p, heading, y_top) = sample(s);
            let l = left(heading);
            lefts.push(l);
            let y_base = y_top + spec.sleeper_expose + plate_lift;
            for (r, &(off, dy)) in profile.iter().enumerate() {
                rings_l[r].push(up(add(p, mul(l, d + off)), y_base + dy));
                rings_r[r].push(up(add(p, mul(l, d - off)), y_base + dy));
            }
        }

        // Extrude the 5 side strips on each side of the I-beam (foot side, foot top slope,
        // recessed vertical web, overhanging head underside, head side).
        // Foot top & head underside are marked `detail = true` so distant LOD keeps a crisp low-poly rail.
        let segs: [(usize, usize, f64, f64, bool); 5] = [
            (0, 1, 1.0, 0.15, true),   // foot outer vertical edge
            (1, 2, 0.35, 0.94, true),  // foot upper shoulder
            (2, 3, 1.0, 0.0, false),   // recessed vertical web (kept in distant LOD)
            (3, 4, 0.45, -0.89, true), // underside of rail head
            (4, 5, 0.98, 0.18, false), // rail head side (kept in distant LOD)
        ];
        let mut v_acc = 0.0;
        for (a, b, nx_scale, ny_val, detail) in segs {
            let seg_w = (profile[b].0 - profile[a].0).hypot(profile[b].1 - profile[a].1);
            let v0 = v_acc;
            let v1 = v_acc + seg_w;
            v_acc = v1;
            out.band(
                skins.rail_web,
                ts,
                &rings_l[a],
                &rings_l[b],
                v0,
                v1,
                |k| [lefts[k][0] * nx_scale, ny_val, lefts[k][1] * nx_scale],
                detail,
            );
            out.band(
                skins.rail_web,
                ts,
                &rings_r[b],
                &rings_r[a],
                v0,
                v1,
                |k| [-lefts[k][0] * nx_scale, ny_val, -lefts[k][1] * nx_scale],
                detail,
            );
        }
        // Bright worn steel running surface on top of the rail head.
        out.band(skins.rail_top, ts, &rings_r[5], &rings_l[5], 0.0, ht * 2.0, |_| [0.0, 1.0, 0.0], false);

        if cap_ends {
            let (_, h0, _) = sample(s_from);
            let n0 = [-h0[0], 0.0, -h0[1]];
            // Cap the foot, web, and head cleanly at both rail ends.
            for (a, b) in [(0usize, 2usize), (2, 3), (3, 5)] {
                out.face(
                    ts[0],
                    skins.rail_web,
                    &[rings_r[a][0], rings_l[a][0], rings_l[b][0], rings_r[b][0]],
                    &[[0.0, 0.0], [fw * 2.0, 0.0], [fw * 2.0, h * 0.4], [0.0, h * 0.4]],
                    n0,
                    false,
                );
            }
            let last = st.len() - 1;
            let (_, h1, _) = sample(s_to);
            let n1 = [h1[0], 0.0, h1[1]];
            for (a, b) in [(0usize, 2usize), (2, 3), (3, 5)] {
                out.face(
                    ts[last],
                    skins.rail_web,
                    &[rings_l[a][last], rings_r[a][last], rings_r[b][last], rings_l[b][last]],
                    &[[0.0, 0.0], [fw * 2.0, 0.0], [fw * 2.0, h * 0.4], [0.0, h * 0.4]],
                    n1,
                    false,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Heightmap;
    use forest_core::mlod::{Model, LOD_GEOMETRY, LOD_ROADWAY};

    #[test]
    fn rail_families_generate_3d_ibeam_track_models_not_flat_roads() {
        for family in ["Rail_Track", "Rail_TrackE", "Rail_TrackSmall"] {
            assert!(is_rail(family), "{family}");
            let mut net = RoadNet::default();
            let a = net.add_node([100.0, 100.0]);
            let b = net.add_node([140.0, 110.0]);
            net.connect(a, b, family);
            let styles = super::super::styles(None, &net);
            let lay = super::super::layout(&net, &styles);
            let h = Heightmap::new(64, 64, 8.0, 25.0);
            let ground = Ground::around(&net, &lay, &h);
            let made = super::super::pieces(&net, &styles, None, &ground, "RailTest");
            let track: Vec<_> = made.iter().filter(|p| p.height.is_some()).collect();
            assert!(!track.is_empty(), "{family}: expected 3D track models");
            for p in &track {
                let m = Model::read(&p.model.write()).unwrap();
                assert_eq!(m.property("class").as_deref(), Some("house"), "{family}");
                assert_eq!(m.property("map").as_deref(), Some("railway"), "{family}");
                let vis = m.lods.first().unwrap();
                let (mut y_lo, mut y_hi) = (f32::MAX, f32::MIN);
                for (q, _) in &vis.points {
                    y_lo = y_lo.min(q[1]);
                    y_hi = y_hi.max(q[1]);
                }
                assert!(y_hi - y_lo > 0.4, "{family}: track should have 3D height, got {y_lo}..{y_hi}");
                assert!(vis.faces.iter().any(|f| f.texture.contains("metalclean1_co")), "{family}: rail head texture missing");
                assert!(vis.faces.iter().any(|f| f.texture.contains("rails_bridge_metal_co")), "{family}: rail web/tie-plate texture missing");
                assert!(m.lod(LOD_ROADWAY).is_some_and(|l| !l.faces.is_empty()), "{family}: roadway missing");
                assert!(m.lod(LOD_GEOMETRY).is_some_and(|l| !l.faces.is_empty()), "{family}: geometry missing");
            }
        }
    }

    #[test]
    fn rail_customization_round_trips_and_supports_buffer_stops() {
        let mut net = RoadNet::default();
        let a = net.add_node([100.0, 100.0]);
        let b = net.add_node([140.0, 100.0]);
        let e = net.connect(a, b, "Rail_Track").unwrap();
        let custom = Rail {
            ballast: "concrete".into(),
            sleepers: "timber".into(),
            rails: "rusty".into(),
            gauge: 1.0,
            ballast_height: 0.35,
            ballast_width: 4.5,
            sleeper_spacing: 0.85,
            buffer_stop: true,
            kit: String::new(),
        };
        net.set_rail(e, Some(custom.clone()));
        let json = serde_json::to_string(&net).unwrap();
        let back: RoadNet = serde_json::from_str(&json).unwrap();
        assert_eq!(back.edge(e).unwrap().rail.as_ref(), Some(&custom));

        let styles = super::super::styles(None, &back);
        let lay = super::super::layout(&back, &styles);
        let h = Heightmap::new(64, 64, 8.0, 20.0);
        let ground = Ground::around(&back, &lay, &h);
        let made = super::super::pieces(&back, &styles, None, &ground, "CustomRail");
        let track: Vec<_> = made.iter().filter(|p| p.height.is_some()).collect();
        assert!(!track.is_empty());
        // Buffer stop raises the model height above 1.2 m (rail + buffer beam).
        let max_span = track
            .iter()
            .map(|p| {
                let vis = &p.model.lods[0];
                let lo = vis.points.iter().map(|q| q.0[1]).fold(f32::MAX, f32::min);
                let hi = vis.points.iter().map(|q| q.0[1]).fold(f32::MIN, f32::max);
                hi - lo
            })
            .fold(0.0f32, f32::max);
        assert!(max_span > 1.2, "expected buffer stop height > 1.2 m, got {max_span}");
    }

    #[test]
    fn rail_switches_and_level_crossings_avoid_asphalt_junctions() {
        let mut net = RoadNet::default();
        let c = net.add_node([200.0, 200.0]);
        for p in [[140.0, 200.0], [260.0, 200.0], [260.0, 225.0]] {
            let n = net.add_node(p);
            net.connect(c, n, "Rail_TrackE");
        }
        let styles = super::super::styles(None, &net);
        let lay = super::super::layout(&net, &styles);
        assert!(lay.junctions.is_empty(), "rail switch should not bake an asphalt road junction");
        assert!(lay.edges.iter().all(|s| s.from == 0.0 && (s.to - s.length()).abs() < 1e-6));

        let mut cross = RoadNet::default();
        let m = cross.add_node([200.0, 200.0]);
        for p in [[140.0, 200.0], [260.0, 200.0]] {
            let n = cross.add_node(p);
            cross.connect(m, n, "Rail_Track");
        }
        for p in [[200.0, 140.0], [200.0, 260.0]] {
            let n = cross.add_node(p);
            cross.connect(m, n, "asf2");
        }
        let st = super::super::styles(None, &cross);
        let lay = super::super::layout(&cross, &st);
        assert!(lay.junctions.is_empty(), "2 roads crossing 2 rails should not bake an asphalt junction");
        let h = Heightmap::new(64, 64, 8.0, 20.0);
        let ground = Ground::around(&cross, &lay, &h);
        let made = super::super::pieces(&cross, &st, None, &ground, "CrossTest");
        assert!(made.iter().any(|p| p.model.lods[0].faces.iter().any(|f| f.texture.contains("concrete_panels_dirty_co"))), "paved level crossing concrete slabs expected");

        // Mid-edge crossing without a shared node: road crosses straight across the railway.
        let mut mid = RoadNet::default();
        let r0 = mid.add_node([200.0, 100.0]);
        let r1 = mid.add_node([200.0, 300.0]);
        let d0 = mid.add_node([100.0, 200.0]);
        let d1 = mid.add_node([300.0, 200.0]);
        mid.connect(r0, r1, "Rail_TrackE");
        mid.connect(d0, d1, "asf2");
        let st_mid = super::super::styles(None, &mid);
        let lay_mid = super::super::layout(&mid, &st_mid);
        let found = road_rail_crossings(&mid, &lay_mid, &st_mid);
        assert_eq!(found.len(), 1);
        assert!(found[0].shared_node.is_none());
        let g_mid = Ground::around(&mid, &lay_mid, &h);
        let made_mid = super::super::pieces(&mid, &st_mid, None, &g_mid, "MidCrossTest");
        assert!(made_mid.iter().any(|p| p.model.lods[0].faces.iter().any(|f| f.texture.contains("concrete_panels_dirty_co"))), "mid-edge level crossing concrete slabs expected");
        // The track keeps its height through the crossing, and the road comes up to its rails
        // and down again to the road on the ground.
        let (ramps, track): (Vec<&Piece>, Vec<&Piece>) = made_mid.iter().filter(|p| p.height.is_some()).partition(|p| p.model.property("map").is_some_and(|m| m == "hide"));
        let points = |ps: &[&Piece]| ps.iter().flat_map(|p| world(p)).collect::<Vec<_>>();
        let (ramp, rail) = (points(&ramps), points(&track));
        let highest = |pts: &[[f64; 3]], x: (f64, f64), z: (f64, f64)| pts.iter().filter(|p| (x.0..x.1).contains(&p[0]) && (z.0..z.1).contains(&p[2])).map(|p| p[1]).fold(f64::MIN, f64::max);
        let tops = highest(&rail, (198.0, 202.0), (140.0, 160.0));
        assert!(tops > 20.4, "{tops}");
        assert!((highest(&rail, (198.0, 202.0), (199.0, 201.0)) - tops).abs() < 0.02);
        assert!((highest(&ramp, (199.0, 201.0), (196.0, 204.0)) - (tops - 0.03)).abs() < 0.02, "{}", highest(&ramp, (199.0, 201.0), (196.0, 204.0)));
        let reach = ramp.iter().map(|p| (p[0] - 200.0).abs()).fold(0.0, f64::max);
        assert!(reach > 8.0 && reach < 25.0, "{reach}");
        assert!(highest(&ramp, (199.0 + reach, 200.1 + reach), (190.0, 210.0)) < 20.1);
        // The ballast runs on under the road, and the ramp's sides are walls of the deck's concrete.
        assert!(ramps.iter().flat_map(|p| &p.model.lods[0].faces).any(|f| f.texture.contains("concrete")));
        for p in &track {
            let lod = &p.model.lods[0];
            for f in lod.faces.iter().filter(|f| f.texture == GRAVEL) {
                for k in 0..f.count as usize {
                    let q = lod.points[f.vertices[k].point as usize].0;
                    let g = [p.origin[0] as f64 + q[0] as f64, p.height.unwrap_or(0.0) as f64 + q[1] as f64, p.origin[1] as f64 + q[2] as f64];
                    if (g[2] - 200.0).abs() < 2.5 {
                        let over = highest(&ramp, (g[0] - 0.8, g[0] + 0.8), (g[2] - 0.8, g[2] + 0.8));
                        assert!(over > g[1], "gravel at {g:?} over the road ({over})");
                    }
                }
            }
        }
    }

    #[test]
    fn dirt_roads_come_up_to_the_rails_on_concrete_unless_set_otherwise() {
        let mut net = RoadNet::default();
        let (r0, r1) = (net.add_node([200.0, 100.0]), net.add_node([200.0, 300.0]));
        let (d0, d1) = (net.add_node([100.0, 200.0]), net.add_node([300.0, 200.0]));
        net.connect(r0, r1, "Rail_TrackE");
        let road = net.connect(d0, d1, "mud");
        let ground = |net: &RoadNet| {
            let st = super::super::styles(None, net);
            let lay = super::super::layout(net, &st);
            let g = Ground::around(net, &lay, &Heightmap::new(64, 64, 8.0, 20.0));
            let made = super::super::pieces(net, &st, None, &g, "Approach");
            made.into_iter().filter(|p| p.model.property("map").is_some_and(|m| m == "hide")).collect::<Vec<_>>()
        };
        let mud = |ps: &[Piece]| ps.iter().flat_map(|p| &p.model.lods[0].faces).any(|f| f.texture.to_ascii_lowercase().contains("mud"));
        // A dirt road: on concrete as wide as the road, which starts a little over it.
        let ramps = ground(&net);
        assert!(!ramps.is_empty() && !mud(&ramps));
        let pts: Vec<[f64; 3]> = ramps.iter().flat_map(world).collect();
        let half = super::super::RoadStyle::builtin("mud").width as f64 * 0.5;
        let wide = pts.iter().map(|p| (p[2] - 200.0).abs()).fold(0.0, f64::max);
        assert!((wide - half).abs() < 0.05, "{wide} {half}");
        let reach = pts.iter().map(|p| (p[0] - 200.0).abs()).fold(0.0, f64::max);
        let start = pts.iter().filter(|p| (p[0] - 200.0).abs() > reach - 0.01).map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!((start - (20.0 + APPROACH_LIP)).abs() < 0.01, "{start}");
        // The road ends where the concrete starts: none of it lies on it.
        let st = super::super::styles(None, &net);
        let lay = super::super::layout(&net, &st);
        let g = Ground::around(&net, &lay, &Heightmap::new(64, 64, 8.0, 20.0));
        let road_pts: Vec<[f64; 3]> = super::super::pieces(&net, &st, None, &g, "Approach").iter().filter(|p| p.height.is_none() && p.model.lods[0].faces.iter().any(|f| f.texture.to_ascii_lowercase().contains("mud"))).flat_map(world).collect();
        assert!(road_pts.iter().any(|p| (p[0] - 200.0).abs() > reach), "the road goes on beyond it");
        assert!(road_pts.iter().all(|p| (p[0] - 200.0).abs() > reach - 0.01), "the road on the concrete");
        // Set to come up itself, it does.
        net.edges.iter_mut().filter(|e| Some(e.id) == road).for_each(|e| e.concrete_approach = Some(false));
        assert!(mud(&ground(&net)));
        // An asphalt road comes up itself, unless set to concrete.
        let e = net.edges.iter_mut().find(|e| Some(e.id) == road).unwrap();
        (e.family, e.concrete_approach) = ("asf2".into(), None);
        assert!(!concrete_approach(e, Some(&super::super::RoadStyle::builtin("asf2"))));
        e.concrete_approach = Some(true);
        assert!(concrete_approach(e, Some(&super::super::RoadStyle::builtin("asf2"))));
        // Kept in the project apart, so older versions open it; roads without it still load.
        let saved = serde_json::to_string(&*e).unwrap();
        assert!(saved.contains("\"concrete_approach\":true"));
        e.concrete_approach = None;
        let plain = serde_json::to_string(&*e).unwrap();
        assert!(!plain.contains("concrete_approach"));
        assert_eq!(serde_json::from_str::<super::super::NetEdge>(&plain).unwrap().concrete_approach, None);
    }

    /// The points of the drawn LOD of `p` where they are in the world: x, height, z.
    fn world(p: &Piece) -> Vec<[f64; 3]> {
        let y = p.height.unwrap_or(0.0) as f64;
        p.model.lods[0].points.iter().map(|(q, _)| [p.origin[0] as f64 + q[0] as f64, y + q[1] as f64, p.origin[1] as f64 + q[2] as f64]).collect()
    }

    #[test]
    fn a_track_kit_lays_its_parts_along_the_railway() {
        let mut net = RoadNet::default();
        let a = net.add_node([100.0, 100.0]);
        let b = net.add_node([160.0, 100.0]);
        let e = net.connect(a, b, "Rail_Track").unwrap();
        net.set_rail(e, Some(Rail { kit: "kit:t".into(), buffer_stop: true, ..Default::default() }));
        let r0 = net.add_node([130.0, 70.0]);
        let r1 = net.add_node([130.0, 130.0]);
        net.connect(r0, r1, "asf2");
        assert!(kit::used(&net).contains("t"));
        let textures = Textures::new(std::path::Path::new(""));
        textures.put_kit("t", Arc::new(crate::road_net::kit::tests::test_track_kit()));
        let styles = super::super::styles(None, &net);
        let lay = super::super::layout(&net, &styles);
        let h = Heightmap::new(64, 64, 8.0, 20.0);
        let ground = Ground::around(&net, &lay, &h);
        let made: Vec<Piece> = super::super::pieces(&net, &styles, Some(&textures), &ground, "KitRail").into_iter().filter(|p| p.height.is_some()).collect();
        let pts: Vec<[f64; 3]> = made.iter().flat_map(world).collect();
        let top = |x0: f64, x1: f64| pts.iter().filter(|p| (x0..x1).contains(&p[0]) && (p[2] - 100.0).abs() < 3.0).map(|p| p[1]).fold(f64::MIN, f64::max);
        // The rails 0.65 m over the ground, also where the road crosses it, which comes up to them
        // and down again at a gentle slope.
        assert!((top(108.0, 118.0) - 20.65).abs() < 0.02, "{}", top(108.0, 118.0));
        assert!((top(129.5, 130.5) - 20.65).abs() < 0.02, "{}", top(129.5, 130.5));
        let ramp: Vec<[f64; 3]> = made.iter().filter(|p| p.model.property("map").is_some_and(|m| m == "hide")).flat_map(world).collect();
        let road = |z: f64| ramp.iter().filter(|p| (p[0] - 130.0).abs() < 1.0 && (p[2] - z).abs() < 0.6).map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!(road(101.0) > 20.6 && (20.2..20.55).contains(&road(106.0)) && road(111.0) < 20.1, "{} {} {}", road(101.0), road(106.0), road(111.0));
        // The ballast goes into the ground.
        assert!(pts.iter().any(|p| (p[1] - 19.0).abs() < 0.05));
        // A buffer stop at both ends.
        assert!(top(98.0, 102.0) > 21.5 && top(158.0, 162.0) > 21.5, "{} {}", top(98.0, 102.0), top(158.0, 162.0));
        // Shown as a railway on maps, and nothing made by the editor in its place (but the road
        // coming up to it, whose sides are concrete).
        assert!(made.iter().all(|p| p.model.property("map").is_none_or(|m| m == "railway" || m == "hide")));
        assert!(made.iter().filter(|p| p.model.property("map").is_none_or(|m| m != "hide")).all(|p| p.model.lods[0].faces.iter().all(|f| !f.texture.contains("concrete_panels_dirty_co") && !f.texture.contains("metalclean1_co"))));

        // A kit without a crossing gets the editor's slabs, as high as its rails there.
        let mut plain = crate::road_net::kit::tests::test_track_kit();
        plain.parts.remove("crossing");
        textures.put_kit("t", Arc::new(plain));
        let made = super::super::pieces(&net, &styles, Some(&textures), &ground, "KitRail");
        let slabs: Vec<[f64; 3]> = made.iter().filter(|p| p.model.lods[0].faces.iter().any(|f| f.texture.contains("concrete_panels_dirty_co"))).flat_map(world).collect();
        let high = slabs.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!((high - 20.65).abs() < 0.02, "{high}");
    }

    #[test]
    fn a_track_leaves_a_switch_along_the_line_on_its_sleepers() {
        let mut net = RoadNet::default();
        let c = net.add_node([200.0, 200.0]);
        let ends: Vec<u64> = [[140.0, 200.0], [260.0, 200.0], [260.0, 215.0]].iter().map(|&p| net.add_node(p)).collect();
        let edges: Vec<u64> = ends.iter().map(|&n| net.connect(c, n, "Rail_Track").unwrap()).collect();
        let styles = super::super::styles(None, &net);
        let lay = super::super::layout(&net, &styles);
        let shape = |e: u64| lay.edges.iter().position(|s| s.edge == e).unwrap();
        let (line, branch) = (shape(edges[1]), shape(edges[2]));
        // The track leaving sets off the way the line runs, and bends away after.
        let way = lay.edges[branch].curve.at(0.0).1;
        assert!(dot(way, [1.0, 0.0]) > 0.999, "{way:?}");
        assert!(lay.edges[branch].curve.at(lay.edges[branch].curve.length()).0[1] > 214.0);
        // The two going on straight are the line.
        let switches = switches(&net, &lay);
        assert_eq!(switches.len(), 1);
        assert!(switches[0].line.contains(&line) && switches[0].line.contains(&shape(edges[0])));
        assert_eq!(switches[0].leaving, vec![branch]);

        let h = Heightmap::new(64, 64, 8.0, 20.0);
        let ground = Ground::around(&net, &lay, &h);
        let spec = RailSpec::of("Rail_Track");
        let track = |i: usize, meets: &Meets| -> Vec<f64> {
            let t = Track { shape_idx: i, shape: &lay.edges[i], spec: &spec, lay: &lay, ground: &ground, map_id: "T", free: (false, true), joined: (true, false), crossings: &[], built_end: (false, false), meets };
            [3.0, 8.0, 50.0].iter().flat_map(|&s| [t.sunk(s), t.on_line_sleepers(s) as u8 as f64, t.stretch(s).0 + t.stretch(s).1]).collect()
        };
        let (on_line, on_branch) = (Meets::of(&switches, line), Meets::of(&switches, branch));
        let l = track(line, &on_line);
        let b = track(branch, &on_branch);
        // Near the switch the line's sleepers are longer and carry the track leaving it, which
        // lies a little lower over the line and has no sleepers of its own there; far on, both
        // are as they are.
        assert!(l[2] > 0.0 && l[5] > 0.0 && l[8] == 0.0, "{l:?}");
        assert!(b[0] > 0.0 && b[1] == 1.0 && b[6] == 0.0 && b[7] == 0.0, "{b:?}");
        assert!(l[0] == 0.0 && l[1] == 0.0);
        // A lever beside the line, on the other side from the track leaving it.
        let made = super::super::pieces(&net, &styles, None, &ground, "Switch");
        let lever: Vec<[f64; 3]> = made.iter().filter(|p| p.height.is_some()).flat_map(world).filter(|p| p[1] > 20.9 && (p[0] - 201.2).abs() < 1.0).collect();
        assert!(!lever.is_empty() && lever.iter().all(|p| p[2] < 198.0), "{lever:?}");
    }

    #[test]
    fn rail_kit_field_is_backwards_compatible_and_lays_deck_on_bridges() {
        // Older Rail JSON without `kit` loads cleanly, and empty `kit` is omitted on save.
        let old = r#"{"ballast":"gravel","sleepers":"wood","rails":"rusty","gauge":1.5,"ballast_height":0.4,"ballast_width":4.0,"sleeper_spacing":0.7,"buffer_stop":false}"#;
        let parsed: Rail = serde_json::from_str(old).unwrap();
        assert!(parsed.kit.is_empty());
        assert!(!serde_json::to_string(&parsed).unwrap().contains("\"kit\""));
        let with_kit = Rail { kit: "kit:Timber.dzkit".into(), ..parsed };
        let saved = serde_json::to_string(&with_kit).unwrap();
        assert!(saved.contains("\"kit\":\"kit:Timber.dzkit\""));
        assert_eq!(serde_json::from_str::<Rail>(&saved).unwrap(), with_kit);

        // A track kit with a `deck` part lays its own deck track on a railway bridge instead of
        // the editor's sleepers and rails.
        let mut net = RoadNet::default();
        let a = net.add_node([100.0, 100.0]);
        let b = net.add_node([160.0, 100.0]);
        let e = net.connect(a, b, "Rail_Track").unwrap();
        net.set_rail(e, Some(Rail { kit: "kit:t".into(), ..Default::default() }));
        net.set_built(e, Some(super::super::bridge::Bridge::new("beams")), None);
        let textures = Textures::new(std::path::Path::new(""));
        textures.put_kit("t", Arc::new(crate::road_net::kit::tests::test_track_kit()));
        let styles = super::super::styles(None, &net);
        let lay = super::super::layout(&net, &styles);
        let h = Heightmap::new(64, 64, 8.0, 20.0);
        let ground = Ground::around(&net, &lay, &h);
        let made = super::super::pieces(&net, &styles, Some(&textures), &ground, "DeckBridge");
        let rail_pieces: Vec<&Piece> = made.iter().filter(|p| p.model.property("map").is_some_and(|m| m == "railway")).collect();
        assert!(!rail_pieces.is_empty(), "expected kit deck pieces on the bridge");
        assert!(rail_pieces.iter().all(|p| p.model.lods[0].faces.iter().all(|f| !f.texture.contains("metalrust1_co"))), "bridge should use kit deck, not built-in rails");
    }

    #[test]
    fn railways_have_no_see_through_textures() {
        for (ballast, _) in BALLASTS {
            let mut net = RoadNet::default();
            let a = net.add_node([100.0, 100.0]);
            let b = net.add_node([140.0, 100.0]);
            let e = net.connect(a, b, "Rail_Track").unwrap();
            net.set_rail(e, Some(Rail { ballast: ballast.to_string(), ..Default::default() }));
            let styles = super::super::styles(None, &net);
            let lay = super::super::layout(&net, &styles);
            let ground = Ground::around(&net, &lay, &Heightmap::new(64, 64, 8.0, 20.0));
            let made = super::super::pieces(&net, &styles, None, &ground, "BallastTest");
            let textures: std::collections::BTreeSet<&str> = made.iter().filter(|p| p.height.is_some()).flat_map(|p| &p.model.lods[0].faces).map(|f| f.texture.as_str()).collect();
            assert!(!textures.is_empty());
            for texture in textures {
                assert!(!texture.ends_with("_ca.paa"), "{ballast}: {texture}");
                let Ok(bytes) = std::fs::read(std::path::Path::new("P:\\").join(texture)) else { continue };
                let picture = forest_core::paa::decode(&bytes, 256).unwrap();
                let clear = picture.rgba.chunks_exact(4).filter(|p| p[3] < 108).count();
                assert!(clear * 20 < picture.rgba.len() / 4, "{ballast}: {texture}");
            }
        }
    }

    #[test]
    fn rail_textures_exist_on_work_drive() {
        let root = std::path::Path::new("P:\\");
        if !root.join("dz\\structures\\data").is_dir() {
            return;
        }
        for rel in [
            GRAVEL,
            GRAVEL_NORMAL,
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_co.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_nohq.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_metal_smdi.paa",
            "dz\\structures\\data\\dirt\\rubble02_co.paa",
            "dz\\structures\\data\\dirt\\rubble02_nohq.paa",
            "dz\\structures\\data\\dirt\\ground_01_co.paa",
            "dz\\structures\\data\\dirt\\ground_01_nohq.paa",
            "dz\\structures\\data\\wood\\wood_planks_brown_old_co.paa",
            "dz\\structures\\data\\wood\\wood_planks_brown_old_nohq.paa",
            "dz\\structures\\data\\wood\\wood_planks_smdi.paa",
            "dz\\structures\\data\\wood\\wood_barkstripped_co.paa",
            "dz\\structures\\data\\wood\\bridge_wood_planks_co.paa",
            "dz\\structures\\data\\wood\\bridge_wood_planks_nohq.paa",
            "dz\\structures\\data\\wood\\bridge_wood_planks_dtsmdi.paa",
            "dz\\structures\\data\\concrete\\concrete_dirty_co.paa",
            "dz\\structures\\data\\concrete\\concrete_dirty_nohq.paa",
            "dz\\structures\\data\\concrete\\concrete_dirty_dtsmdi.paa",
            "dz\\structures\\data\\concrete\\concrete_panels_dirty_co.paa",
            "dz\\structures\\data\\concrete\\concrete_panels_dirty_nohq.paa",
            "dz\\structures\\data\\concrete\\concrete_panels_dirty_smdi.paa",
            "dz\\structures\\data\\detailmaps\\concrete_rough_dt.paa",
            "dz\\structures\\data\\detailmaps\\concrete_rough_dtsmdi.paa",
            "dz\\structures\\data\\detailmaps\\concrete_rough_small_dt.paa",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "dz\\structures\\data\\detailmaps\\woodold_dtsmdi.paa",
            "dz\\structures\\data\\metal\\metalrust1_co.paa",
            "dz\\structures\\data\\metal\\metalrust1_nohq.paa",
            "dz\\structures\\data\\metal\\rusty_metal_dtsmdi.paa",
            "dz\\structures\\data\\metal\\metalclean1_co.paa",
            "dz\\structures\\data\\metal\\metalclean1_nohq.paa",
            "dz\\structures\\data\\metal\\metalclean1_smdi.paa",
            "dz\\surfaces\\data\\roadway\\gravel_large_ext.paa",
            "dz\\surfaces\\data\\roadway\\gravel_large_int.paa",
        ] {
            assert!(root.join(rel.replace('\\', "/")).is_file(), "missing vanilla asset: {rel}");
        }
    }

    #[test]
    fn skewed_crossing_slabs_keep_unsheared_uvs() {
        let mut net = RoadNet::default();
        let r0 = net.add_node([100.0, 200.0]);
        let r1 = net.add_node([300.0, 200.0]);
        // ~20.5 degree crossing (sin ~0.35, sharper than the old 0.45 clamp).
        let d0 = net.add_node([120.0, 170.0]);
        let d1 = net.add_node([280.0, 230.0]);
        net.connect(r0, r1, "Rail_Track");
        net.connect(d0, d1, "asf2");
        let styles = super::super::styles(None, &net);
        let lay = super::super::layout(&net, &styles);
        let h = Heightmap::new(64, 64, 8.0, 20.0);
        let ground = Ground::around(&net, &lay, &h);
        let (pieces, _) = pieces_and_approaches(&net, &lay, &styles, None, &ground, "SkewUv");
        let road_dir = {
            let v = [160.0_f64, 60.0];
            let l = v[0].hypot(v[1]);
            [v[0] / l, v[1] / l]
        };
        let mut checked = 0usize;
        for p in &pieces {
            let lod = &p.model.lods[0];
            for f in &lod.faces {
                if !f.texture.contains("concrete_panels_dirty_co") || f.count != 4 {
                    continue;
                }
                let verts = &f.vertices[..4];
                // Check only horizontal top faces of the crossing slabs.
                let pts: Vec<[f32; 3]> = verts.iter().map(|v| lod.points[v.point as usize].0).collect();
                let y_span = pts.iter().map(|q| q[1]).fold(f32::MIN, f32::max) - pts.iter().map(|q| q[1]).fold(f32::MAX, f32::min);
                if y_span > 0.01 {
                    continue;
                }
                // Edges along and across the slab must keep identical UV-to-world scale (no shear).
                let e_world = |i: usize, j: usize| ((pts[j][0] - pts[i][0]) as f64).hypot((pts[j][2] - pts[i][2]) as f64);
                let e_uv = |i: usize, j: usize| ((verts[j].uv[0] - verts[i].uv[0]) as f64).hypot((verts[j].uv[1] - verts[i].uv[1]) as f64);
                let s0 = e_uv(0, 1) / e_world(0, 1);
                let s1 = e_uv(1, 2) / e_world(1, 2);
                let sd = e_uv(0, 2) / e_world(0, 2);
                assert!((s0 - s1).abs() / s0 < 0.02, "skewed crossing UVs sheared: s0={s0:.4} s1={s1:.4}");
                assert!((s0 - sd).abs() / s0 < 0.02, "skewed crossing UVs sheared along diagonal: s0={s0:.4} sd={sd:.4}");
                // Cross-track edge (1->2) must be parallel to the road direction.
                let edge_x = (pts[2][0] - pts[1][0]) as f64;
                let edge_z = (pts[2][2] - pts[1][2]) as f64;
                let edge_len = edge_x.hypot(edge_z);
                let cross_err = (edge_x * road_dir[1] - edge_z * road_dir[0]).abs() / edge_len;
                assert!(cross_err < 0.02, "skewed crossing end edge not parallel to road: err={cross_err:.4}");
                checked += 1;
            }
        }
        assert!(checked >= 3, "expected top faces of concrete crossing slabs, got {checked}");
    }
}
