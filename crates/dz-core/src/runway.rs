//! Standalone runway generator (`GeneratorKind::Runway`) and shared runway builder
//! used by both standalone runways and full [`crate::airfield`] complexes.
//!
//! Built from empirical WRP measurements on ChernarusPlus (NWAF, NEAF Krasnostav, Balota),
//! Livonia (Gliniska) and Sakhal:
//!
//! * **Six-layer runway construction**: flattened plateau modifier (`TerrainModifier`),
//!   modular `15x15` (`decal_runwaypanel_2`) and `7.5x15` (`decal_runwaypanel_1`) slab grid,
//!   ICAO threshold stripes (`6x30`), heading-derived runway designators (`num0..9`),
//!   centerline dashes (`1x30`), touchdown skidmarks & tire prints, cracks & grass tufts
//!   scaled by `decay`, and edge / PAPI / approach lighting (or grass `airfield_landmark`
//!   markers for bush strips).
//! * Works on either a **Point** (length + heading / auto flattest axis) or a **Line**
//!   (`GenTarget::Shape` / `Layer` / `Route` — start-to-end sets center, length and heading).
//! * Default ground painting around paved surfaces uses **grass** (`cp_grass*`, `en_grass*`,
//!   `sa_grass*`, `grass`), never bare brown `soil`.

use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::footprint::Point;
use crate::library::new_id;
use crate::objects::Obj;
use crate::town::{Clearing, KeptSurfaces, Town, TownPaint};
use crate::world::{ModMode, ModShape, TerrainModifier, World};
use crate::Job;

// ---------------------------------------------------------------- vanilla model catalogue

pub const RUNWAY_PANEL_2: &str = r"dz\structures\roads\decals\decal_runwaypanel_2.p3d";
pub const RUNWAY_PANEL_1: &str = r"dz\structures\roads\decals\decal_runwaypanel_1.p3d";
pub const RUNWAY_DMG: [&str; 3] = [
    r"dz\structures\roads\decals\decal_runwaypanel_damage_1.p3d",
    r"dz\structures\roads\decals\decal_runwaypanel_damage_2.p3d",
    r"dz\structures\roads\decals\decal_runwaypanel_damage_3.p3d",
];
pub const RUNWAY_LINE_2M: &str = r"dz\structures\roads\decals\decal_runwaypanel_line_2m.p3d";
pub const RUNWAY_LINE_8M: &str = r"dz\structures\roads\decals\decal_runwaypanel_line_8m.p3d";
pub const RUNWAY_LINE_15M: &str = r"dz\structures\roads\decals\decal_runwaypanel_line_15m.p3d";
pub const RUNWAY_CENTER_1X30: &str = r"dz\structures\roads\decals\decal_runway_line_1x30.p3d";
pub const RUNWAY_THRESH_6X30: &str = r"dz\structures\roads\decals\decal_runway_line_6x30.p3d";
pub const RUNWAY_HOLDSHORT: &str = r"dz\structures\roads\decals\decal_runway_holdshort.p3d";
pub const RUNWAY_SKID: &str = r"dz\structures\roads\decals\decal_runway_skidmarks.p3d";
pub const RUNWAY_SKID_LIGHT: &str = r"dz\structures\roads\decals\decal_runway_skidmarks_light.p3d";
pub const RUNWAY_SKID_END: &str = r"dz\structures\roads\decals\decal_runway_skidmarks_end.p3d";
pub const RUNWAY_SKID_END2: &str = r"dz\structures\roads\decals\decal_runway_skidmarks_end2.p3d";
pub const RUNWAY_SKID_END_LIGHT: &str = r"dz\structures\roads\decals\decal_runway_skidmarks_end_light.p3d";
pub const RUNWAY_SKID_END2_LIGHT: &str = r"dz\structures\roads\decals\decal_runway_skidmarks_end2_light.p3d";
pub const RUNWAY_TIRE_1: &str = r"dz\structures\roads\decals\decal_runway_aircrafttireprints_01_faded.p3d";
pub const RUNWAY_NUMS: [&str; 10] = [
    r"dz\structures\roads\decals\decal_runway_num0.p3d",
    r"dz\structures\roads\decals\decal_runway_num1.p3d",
    r"dz\structures\roads\decals\decal_runway_num2.p3d",
    r"dz\structures\roads\decals\decal_runway_num3.p3d",
    r"dz\structures\roads\decals\decal_runway_num4.p3d",
    r"dz\structures\roads\decals\decal_runway_num5.p3d",
    r"dz\structures\roads\decals\decal_runway_num6.p3d",
    r"dz\structures\roads\decals\decal_runway_num7.p3d",
    r"dz\structures\roads\decals\decal_runway_num8.p3d",
    r"dz\structures\roads\decals\decal_runway_num9.p3d",
];
pub const GRASS_DOUBLE: [&str; 2] = [
    r"dz\structures\roads\panels\proxy\grass_runwaypanel_double1.p3d",
    r"dz\structures\roads\panels\proxy\grass_runwaypanel_double2.p3d",
];
pub const GRASS_SINGLE: [&str; 2] = [
    r"dz\structures\roads\panels\proxy\grass_runwaypanel_single1.p3d",
    r"dz\structures\roads\panels\proxy\grass_runwaypanel_single2.p3d",
];
pub const GRASS_LINE_2: &str = r"dz\structures\roads\panels\proxy\grass_runwaypanel_line2.p3d";
pub const LIGHT_EDGE: &str = r"dz\structures\specific\airfields\airfield_light_edge.p3d";
pub const LIGHT_NAVIG: &str = r"dz\structures\specific\airfields\airfield_light_navig.p3d";
pub const LIGHT_PAPI: [&str; 4] = [
    r"dz\structures\specific\airfields\airfield_light_papi1.p3d",
    r"dz\structures\specific\airfields\airfield_light_papi2.p3d",
    r"dz\structures\specific\airfields\airfield_light_papi3.p3d",
    r"dz\structures\specific\airfields\airfield_light_papi4.p3d",
];
pub const AIRFIELD_LANDMARK: &str = r"dz\structures_bliss\specific\airfields\airfield_landmark.p3d";

pub const CONCRETE_HINTS: &[&str] = &["cp_concrete1", "en_tarmac_old", "sa_concrete", "concrete", "asphalt", "tarmac"];
pub const GRASS_HINTS: &[&str] = &["cp_grass_tall", "cp_grass", "en_grass", "sa_grass", "grass"];

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunwaySurface {
    Asphalt,
    GrassDirt,
    #[default]
    #[serde(other)]
    ConcretePanels,
}

impl RunwaySurface {
    pub const ALL: [RunwaySurface; 3] = [RunwaySurface::ConcretePanels, RunwaySurface::Asphalt, RunwaySurface::GrassDirt];
    pub fn name(self) -> &'static str {
        match self {
            RunwaySurface::ConcretePanels => "Concrete panels",
            RunwaySurface::Asphalt => "Asphalt",
            RunwaySurface::GrassDirt => "Grass and dirt",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaxiwaySide {
    Left,
    #[default]
    #[serde(other)]
    Right,
}

impl TaxiwaySide {
    pub const ALL: [TaxiwaySide; 2] = [TaxiwaySide::Left, TaxiwaySide::Right];
    pub fn name(self) -> &'static str {
        match self {
            TaxiwaySide::Left => "Left side",
            TaxiwaySide::Right => "Right side",
        }
    }
    pub fn sign(self) -> f32 {
        match self {
            TaxiwaySide::Left => -1.0,
            TaxiwaySide::Right => 1.0,
        }
    }
}

fn default_true() -> bool { true }
fn default_seed() -> u64 { 1 }
fn default_len() -> f32 { 900.0 }
fn default_width() -> f32 { 30.0 }
fn default_decay() -> f32 { 0.55 }
fn default_taxi_dist() -> f32 { 78.0 }
fn default_taxi_width() -> f32 { 15.0 }
fn default_taxi_span() -> f32 { 0.85 }
fn default_connectors() -> u32 { 2 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunwayGen {
    pub surface: RunwaySurface,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default = "default_len")]
    pub length: f32,
    #[serde(default = "default_width")]
    pub width: f32,
    /// Runway heading in degrees (0 = north). `None` picks the flattest axis automatically.
    pub heading: Option<f32>,
    /// Optional explicit runway designator (`0..=99`) for the primary threshold. `None` derives it from heading.
    #[serde(default)]
    pub runway_number: Option<u8>,
    /// Optional explicit runway designator (`0..=99`) for the opposite threshold. `None` computes the reciprocal for `1..=36`, mirrors `37..=99`/`0`, or derives from heading.
    #[serde(default)]
    pub runway_number_end: Option<u8>,
    #[serde(default = "default_decay")]
    pub decay: f32,
    #[serde(default = "default_true")]
    pub lights: bool,
    /// Dense 20 m edge light spacing (NEAF) instead of sparse 42 m military spacing (NWAF).
    pub dense_lights: bool,
    pub taxiway: bool,
    pub taxiway_side: TaxiwaySide,
    #[serde(default = "default_taxi_dist")]
    pub taxiway_dist: f32,
    #[serde(default = "default_taxi_width")]
    pub taxiway_width: f32,
    #[serde(default = "default_taxi_span")]
    pub taxiway_span_ratio: f32,
    #[serde(default = "default_connectors")]
    pub connectors: u32,
    #[serde(default = "default_true")]
    pub flatten: bool,
    #[serde(default = "default_true")]
    pub clear: bool,
    #[serde(default = "default_true")]
    pub paint: bool,
    pub concrete_surface: String,
    pub grass_surface: String,
}

impl Default for RunwayGen {
    fn default() -> Self {
        Self::preset_concrete()
    }
}

impl RunwayGen {
    pub fn preset_concrete() -> Self {
        Self {
            surface: RunwaySurface::ConcretePanels,
            seed: 1,
            length: 900.0,
            width: 30.0,
            heading: None,
            runway_number: None,
            runway_number_end: None,
            decay: 0.55,
            lights: true,
            dense_lights: false,
            taxiway: false,
            taxiway_side: TaxiwaySide::Right,
            taxiway_dist: 78.0,
            taxiway_width: 15.0,
            taxiway_span_ratio: 0.85,
            connectors: 2,
            flatten: true,
            clear: true,
            paint: true,
            concrete_surface: String::new(),
            grass_surface: String::new(),
        }
    }

    pub fn preset_asphalt() -> Self {
        Self {
            surface: RunwaySurface::Asphalt,
            length: 760.0,
            width: 30.0,
            decay: 0.35,
            dense_lights: true,
            ..Self::preset_concrete()
        }
    }

    pub fn preset_grass() -> Self {
        Self {
            surface: RunwaySurface::GrassDirt,
            length: 540.0,
            width: 30.0,
            decay: 0.30,
            lights: false,
            taxiway: false,
            ..Self::preset_concrete()
        }
    }

    pub fn preview_model(&self) -> Option<String> {
        Some(if self.surface == RunwaySurface::GrassDirt { AIRFIELD_LANDMARK } else { RUNWAY_PANEL_2 }.to_string())
    }

    /// Half-extents `(half_u, half_v_neg, half_v_pos)` in the runway frame (`+v` = taxiway side).
    pub fn plateau_extents(&self, length_override: Option<f32>) -> (f32, f32, f32) {
        let l = length_override.unwrap_or(self.length).clamp(240.0, 2200.0);
        let hu = l * 0.5 + 65.0;
        let vn = self.width.clamp(15.0, 60.0) * 0.5 + 32.0;
        let vp = if self.taxiway && self.surface != RunwaySurface::GrassDirt {
            self.taxiway_dist.max(self.width * 0.5 + 30.0) + self.taxiway_width * 0.5 + 32.0
        } else {
            vn
        };
        (hu, vn, vp)
    }
}

/// Computes ICAO-style opposing runway designators (01..=36) from the runway heading in degrees.
pub fn designators(heading_deg: f32) -> (u8, u8) {
    let mut n = ((heading_deg.rem_euclid(360.0) / 10.0).round() as i32).rem_euclid(36);
    if n == 0 {
        n = 36;
    }
    let mut opp = (n + 18).rem_euclid(36);
    if opp == 0 {
        opp = 36;
    }
    (n as u8, opp as u8)
}

/// Returns `(primary, reciprocal)` runway numbers in `00..=99`.
pub fn designators_for(heading_deg: f32, primary: Option<u8>, opposite: Option<u8>) -> (u8, u8) {
    let (auto0, auto1) = designators(heading_deg);
    let d0 = primary.map(|n| n.min(99)).unwrap_or(auto0);
    let d1 = match opposite {
        Some(n) => n.min(99),
        None => match primary {
            Some(n) if (1..=36).contains(&n) => (((n as i32 + 17) % 36) + 1) as u8,
            Some(n) => n.min(99),
            None => auto1,
        },
    };
    (d0, d1)
}

/// Resolves a polyline target into `(centre, length, heading_deg)` from first to last point.
pub fn resolve_line(points: &[[f32; 2]]) -> Option<(Point, f32, f32)> {
    let a = *points.first()?;
    let b = *points.last()?;
    let dx = b[0] - a[0];
    let dz = b[1] - a[1];
    let len = dx.hypot(dz);
    if len < 40.0 {
        return None;
    }
    let centre = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    let heading = dx.atan2(dz).to_degrees().rem_euclid(360.0);
    Some((centre, len, heading))
}

/// Local coordinate frame along a runway. `u` runs along `heading_deg`, `v` runs toward the
/// apron/taxiway (`side = +1.0` for right, `-1.0` for left).
#[derive(Clone, Copy, Debug)]
pub struct RunwayFrame {
    pub centre: Point,
    pub heading_deg: f32,
    pub sin_h: f32,
    pub cos_h: f32,
    pub side: f32,
}

impl RunwayFrame {
    pub fn new(centre: Point, heading_deg: f32, side: f32) -> Self {
        let (sin_h, cos_h) = heading_deg.to_radians().sin_cos();
        Self { centre, heading_deg, sin_h, cos_h, side: if side < 0.0 { -1.0 } else { 1.0 } }
    }

    /// Local `(u, v)` to world `[x, z]`.
    #[inline]
    pub fn world(&self, u: f32, v: f32) -> Point {
        let sv = v * self.side;
        [
            self.centre[0] + u * self.sin_h + sv * self.cos_h,
            self.centre[1] + u * self.cos_h - sv * self.sin_h,
        ]
    }

    /// World yaw (degrees, clockwise from +Z) corresponding to local direction vector `(du, dv)`.
    /// Always mirror-safe when `side == -1.0`.
    #[inline]
    pub fn yaw_dir(&self, du: f32, dv: f32) -> f32 {
        let sv = dv * self.side;
        let wx = du * self.sin_h + sv * self.cos_h;
        let wz = du * self.cos_h - sv * self.sin_h;
        wx.atan2(wz).to_degrees().rem_euclid(360.0)
    }

    /// Yaw rotated relative to runway heading (not mirrored).
    #[inline]
    pub fn yaw(&self, local_deg: f32) -> f32 {
        (self.heading_deg + local_deg).rem_euclid(360.0)
    }

    pub fn rect(&self, u0: f32, v0: f32, u1: f32, v1: f32) -> Vec<Point> {
        vec![self.world(u0, v0), self.world(u1, v0), self.world(u1, v1), self.world(u0, v1)]
    }
}

/// Samples height variance along 12 candidate runway headings (every 15°) and picks the flattest.
pub fn best_heading(w: &World, centre: Point, length: f32) -> f32 {
    let mut best = 0.0f32;
    let mut best_var = f32::MAX;
    let steps = 16;
    for k in 0..12 {
        let deg = k as f32 * 15.0;
        let f = RunwayFrame::new(centre, deg, 1.0);
        let mut hs = [0.0f32; 17];
        let mut sum = 0.0f32;
        for (i, slot) in hs.iter_mut().enumerate() {
            let u = (i as f32 / steps as f32 - 0.5) * length;
            let p = f.world(u, 0.0);
            let h = w.height.sample(p[0], p[1]);
            *slot = h;
            sum += h;
        }
        let mean = sum / hs.len() as f32;
        let var: f32 = hs.iter().map(|h| (h - mean) * (h - mean)).sum();
        if var < best_var {
            best_var = var;
            best = deg;
        }
    }
    best
}

pub fn find_layer(w: &World, wanted: &str, hints: &[&str]) -> Option<u8> {
    if !wanted.is_empty() {
        if let Some(i) = w.layers.iter().position(|l| l.name.eq_ignore_ascii_case(wanted)) {
            return Some(i as u8);
        }
    }
    w.layers
        .iter()
        .position(|l| {
            let n = l.name.to_ascii_lowercase();
            hints.iter().any(|h| n.contains(h))
        })
        .map(|i| i as u8)
}

pub struct RunwayParts {
    pub objects: Vec<Obj>,
    pub concrete_polys: Vec<Vec<Point>>,
    pub grass_polys: Vec<Vec<Point>>,
    pub clear_polys: Vec<Vec<Point>>,
    pub connectors: Vec<f32>,
    pub designators: (u8, u8),
    pub heading: f32,
    pub length: f32,
}

/// Builds runway surface slabs, markings, decay, grass tufts, lighting, and optional taxiway.
pub fn build_parts(
    w: &mut World,
    frame: RunwayFrame,
    length: f32,
    g: &RunwayGen,
    rng: &mut StdRng,
) -> RunwayParts {
    let l = length.clamp(240.0, 2200.0);
    let width = g.width.clamp(15.0, 60.0);
    let des = designators_for(frame.heading_deg, g.runway_number, g.runway_number_end);
    let mut objects = Vec::new();
    let mut concrete_polys = Vec::new();
    let mut grass_polys = Vec::new();
    let mut clear_polys = Vec::new();
    let mut connectors = Vec::new();

    let mut put = |model: &str, u: f32, v: f32, local_yaw: f32| {
        let p = frame.world(u, v);
        let id = w.objects.intern(model);
        objects.push(Obj {
            x: p[0],
            z: p[1],
            elevation: 0.0,
            yaw: frame.yaw(local_yaw),
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: id,
            flags: 0,
        });
    };

    let taxi_dist = g.taxiway_dist.max(width * 0.5 + 30.0);
    let taxi_w = g.taxiway_width.clamp(10.0, 30.0);
    let taxi_span = (l * g.taxiway_span_ratio.clamp(0.2, 1.0)).min(l - 20.0).max(60.0);

    // Clear corridor around runway and shoulders (and taxiway if enabled).
    let clear_vp = if g.taxiway && g.surface != RunwaySurface::GrassDirt {
        taxi_dist + taxi_w * 0.5 + 22.0
    } else {
        width * 0.5 + 28.0
    };
    clear_polys.push(frame.rect(-l * 0.5 - 55.0, -(width * 0.5 + 28.0), l * 0.5 + 55.0, clear_vp));

    if g.surface == RunwaySurface::GrassDirt {
        grass_polys.push(frame.rect(-l * 0.5 - 12.0, -width * 0.5 - 6.0, l * 0.5 + 12.0, width * 0.5 + 6.0));
        let mut u = -l * 0.5 + 25.0;
        while u <= l * 0.5 - 25.0 {
            put(AIRFIELD_LANDMARK, u, -width * 0.5 - 1.6, 0.0);
            put(AIRFIELD_LANDMARK, u, width * 0.5 + 1.6, 180.0);
            u += 65.0;
        }
        return RunwayParts { objects, concrete_polys, grass_polys, clear_polys, connectors, designators: des, heading: frame.heading_deg, length: l };
    }

    // Paved runway rectangle + shoulder grass strip.
    concrete_polys.push(frame.rect(-l * 0.5, -width * 0.5, l * 0.5, width * 0.5));
    grass_polys.push(frame.rect(-l * 0.5 - 24.0, -width * 0.5 - 22.0, l * 0.5 + 24.0, clear_vp));

    // Taxiway & perpendicular connectors.
    if g.taxiway {
        let conn_count = g.connectors.min(6) as usize;
        for i in 0..conn_count {
            let t = if conn_count == 1 { 0.0 } else { (i as f32 / (conn_count - 1) as f32 - 0.5) * 0.88 };
            connectors.push(t * taxi_span);
        }
        concrete_polys.push(frame.rect(-taxi_span * 0.5, taxi_dist - taxi_w * 0.5, taxi_span * 0.5, taxi_dist + taxi_w * 0.5));
        for &cu in &connectors {
            concrete_polys.push(frame.rect(cu - 9.0, width * 0.5, cu + 9.0, taxi_dist));
            put(RUNWAY_HOLDSHORT, cu, width * 0.5 + 12.0, 0.0);
        }
    }

    // Modular 15x15 concrete slabs (+ optional 7.5x15 edge strip).
    if g.surface == RunwaySurface::ConcretePanels {
        let cols = (l / 15.0).ceil() as usize;
        let full_rows = (width / 15.0).floor() as usize;
        let has_half = (width - full_rows as f32 * 15.0) >= 5.0;
        let start_u = -l * 0.5 + 7.5;
        let start_v = -width * 0.5 + 7.5;
        for c in 0..cols {
            let u = start_u + c as f32 * 15.0;
            for r in 0..full_rows {
                let v = start_v + r as f32 * 15.0;
                put(RUNWAY_PANEL_2, u, v, 0.0);
                if rng.gen::<f32>() < g.decay * 0.45 {
                    let dmg = RUNWAY_DMG[rng.gen_range(0..RUNWAY_DMG.len())];
                    put(dmg, u + rng.gen_range(-4.0..4.0), v + rng.gen_range(-4.0..4.0), rng.gen_range(0.0..360.0));
                }
                if rng.gen::<f32>() < g.decay * 0.55 {
                    let line = match rng.gen_range(0..3) { 0 => RUNWAY_LINE_2M, 1 => RUNWAY_LINE_8M, _ => RUNWAY_LINE_15M };
                    if rng.gen_bool(0.5) {
                        put(line, u + 7.5, v, 0.0);
                    } else {
                        put(line, u, v + 7.5, 90.0);
                    }
                }
                if rng.gen::<f32>() < g.decay * 0.28 {
                    let gr = GRASS_DOUBLE[rng.gen_range(0..2)];
                    let gyaw = if rng.gen_bool(0.5) { 0.0 } else { 180.0 };
                    put(gr, u, v, gyaw);
                }
                if rng.gen::<f32>() < g.decay * 0.14 {
                    if rng.gen_bool(0.5) {
                        put(GRASS_LINE_2, u, v + 7.5, 0.0);
                    } else {
                        put(GRASS_LINE_2, u + 7.5, v, 90.0);
                    }
                }
            }
            if has_half {
                let v = -width * 0.5 + full_rows as f32 * 15.0 + 3.75;
                put(RUNWAY_PANEL_1, u, v, 90.0);
                if rng.gen::<f32>() < g.decay * 0.24 {
                    let gr = GRASS_SINGLE[rng.gen_range(0..2)];
                    let gyaw = if rng.gen_bool(0.5) { 90.0 } else { 270.0 };
                    put(gr, u, v, gyaw);
                }
            }
        }
        if g.taxiway {
            let t_cols = (taxi_span / 15.0).ceil() as usize;
            let t_start_u = -taxi_span * 0.5 + 7.5;
            for c in 0..t_cols {
                let u = t_start_u + c as f32 * 15.0;
                put(RUNWAY_PANEL_2, u, taxi_dist, 0.0);
                if rng.gen::<f32>() < g.decay * 0.25 {
                    put(RUNWAY_DMG[rng.gen_range(0..RUNWAY_DMG.len())], u, taxi_dist + rng.gen_range(-3.0..3.0), rng.gen_range(0.0..360.0));
                }
            }
            for &cu in &connectors {
                let mut cv = width * 0.5 + 7.5;
                while cv < taxi_dist - 4.0 {
                    put(RUNWAY_PANEL_2, cu, cv, 90.0);
                    cv += 15.0;
                }
            }
        }
    }

    // Centerline dashes.
    let mut u = -l * 0.5 + 85.0;
    while u <= l * 0.5 - 85.0 {
        put(RUNWAY_CENTER_1X30, u, 0.0, 90.0);
        u += 55.0;
    }

    // Threshold piano keys, ICAO designators, skidmarks and tire prints.
    for sgn in [-1.0f32, 1.0] {
        let keys = if width >= 40.0 { 6 } else { 4 };
        for k in 0..keys {
            let v = -width * 0.5 + (k as f32 + 0.5) * (width / keys as f32);
            put(RUNWAY_THRESH_6X30, sgn * (l * 0.5 - 22.0), v, 90.0);
        }
        let num = if sgn < 0.0 { des.0 } else { des.1 };
        let (d0, d1) = ((num / 10) as usize, (num % 10) as usize);
        let nu = sgn * (l * 0.5 - 58.0);
        let nyaw = if sgn < 0.0 { 0.0 } else { 180.0 };
        let ns = if sgn < 0.0 { 1.0 } else { -1.0 };
        put(RUNWAY_NUMS[d0], nu, -2.4 * ns * frame.side, nyaw);
        put(RUNWAY_NUMS[d1], nu, 2.4 * ns * frame.side, nyaw);
        if l >= 360.0 {
            let dir_in = -sgn;
            let u0 = sgn * (l * 0.5 - 105.0);
            // Seamless 20 m Touchdown Zone strip: fade-in (`_end`) -> continuous rubber -> fade-out (`_end_light` @ 180°).
            put(RUNWAY_SKID_END, u0, 0.0, nyaw);
            put(RUNWAY_SKID, u0 + dir_in * 20.0, 0.0, nyaw);
            let mut next_k = 2.0f32;
            if l >= 680.0 {
                put(RUNWAY_SKID, u0 + dir_in * 40.0, 0.0, nyaw);
                next_k = 3.0;
            }
            if l >= 500.0 {
                put(RUNWAY_SKID_LIGHT, u0 + dir_in * (next_k * 20.0), 0.0, nyaw);
                next_k += 1.0;
            }
            let end_model = if next_k >= 3.0 { RUNWAY_SKID_END_LIGHT } else { RUNWAY_SKID_END };
            put(end_model, u0 + dir_in * (next_k * 20.0), 0.0, (nyaw + 180.0).rem_euclid(360.0));
            if l >= 540.0 {
                put(RUNWAY_TIRE_1, u0 + dir_in * ((next_k + 1.1) * 20.0), 0.0, nyaw);
            }
        }
    }

    // Runway lighting (Edge + PAPI + approach masts).
    if g.lights {
        let spacing = if g.dense_lights { 20.0 } else { 42.0 };
        let mut lu = -l * 0.5;
        while lu <= l * 0.5 {
            put(LIGHT_EDGE, lu, -width * 0.5 - 2.2, 0.0);
            put(LIGHT_EDGE, lu, width * 0.5 + 2.2, 180.0);
            lu += spacing;
        }
        for sgn in [-1.0f32, 1.0] {
            for (k, papi) in LIGHT_PAPI.iter().enumerate() {
                put(papi, sgn * (l * 0.5 - 140.0), sgn * (-width * 0.5 - 11.0 - k as f32 * 4.5), if sgn < 0.0 { 0.0 } else { 180.0 });
            }
            let nav_count = if g.dense_lights { 3 } else { 4 };
            for k in 1..=nav_count {
                put(LIGHT_NAVIG, sgn * (l * 0.5 + 32.0 * k as f32), 0.0, if sgn < 0.0 { 0.0 } else { 180.0 });
            }
        }
    }

    RunwayParts { objects, concrete_polys, grass_polys, clear_polys, connectors, designators: des, heading: frame.heading_deg, length: l }
}

pub struct RunwayBuilt {
    pub town: Town,
    pub plateau: Option<TerrainModifier>,
    pub designators: (u8, u8),
    pub heading: f32,
    pub length: f32,
}

/// Builds a standalone runway at `centre` (optionally overridden by a line's length/heading).
pub fn build(
    w: &mut World,
    centre: Point,
    length_override: Option<f32>,
    heading_override: Option<f32>,
    g: &RunwayGen,
    job: &Job,
) -> Result<RunwayBuilt> {
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(4999) ^ 17);
    job.stage("Building runway");

    let l = length_override.unwrap_or(g.length).clamp(240.0, 2200.0);
    let heading = heading_override
        .or(g.heading)
        .unwrap_or_else(|| best_heading(w, centre, l));
    let frame = RunwayFrame::new(centre, heading, g.taxiway_side.sign());

    let (hu, vn, vp) = g.plateau_extents(Some(l));
    let plateau = if g.flatten {
        let mut sum = 0.0f32;
        for i in 0..11 {
            let u = (i as f32 / 10.0 - 0.5) * l;
            let p = frame.world(u, 0.0);
            sum += w.height.sample(p[0], p[1]);
        }
        let target_y = sum / 11.0;
        let vc = (vp - vn) * 0.5;
        let hv = (vp + vn) * 0.5;
        let p_mid = frame.world(0.0, vc);
        let m = TerrainModifier {
            id: new_id(),
            name: "Runway plateau".into(),
            enabled: true,
            x: p_mid[0],
            z: p_mid[1],
            yaw: frame.heading_deg,
            shape: ModShape::Rect { half_x: hv, half_z: hu },
            mode: ModMode::Flatten,
            target: Some(target_y),
            amount: 0.0,
            falloff: 28.0,
            attached: None,
            follow: false,
        };
        let rect = w.modifier_rect(&m);
        w.modifiers.push(m.clone());
        w.recompose(rect);
        Some(m)
    } else {
        None
    };

    job.check()?;
    let parts = build_parts(w, frame, l, g, &mut rng);

    let mut out = Town::default();
    out.others = parts.objects.len();
    out.objects = parts.objects;
    if g.clear {
        out.cleared = Clearing::new(parts.clear_polys, Vec::new(), KeptSurfaces::default());
    }
    if g.paint {
        if let Some(grass) = find_layer(w, &g.grass_surface, GRASS_HINTS) {
            if !parts.grass_polys.is_empty() {
                out.paint.push(TownPaint { layer: grass, polygons: parts.grass_polys });
            }
        }
        if g.surface != RunwaySurface::GrassDirt {
            if let Some(conc) = find_layer(w, &g.concrete_surface, CONCRETE_HINTS) {
                if !parts.concrete_polys.is_empty() {
                    out.paint.push(TownPaint { layer: conc, polygons: parts.concrete_polys });
                }
            }
        }
    }

    Ok(RunwayBuilt {
        town: out,
        plateau,
        designators: parts.designators,
        heading: parts.heading,
        length: parts.length,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    fn flat_world() -> World {
        World::new(WorldMeta::new("runway_test", 512, 6.0), 80.0)
    }

    #[test]
    fn resolve_line_computes_centre_length_and_heading() {
        let (c, len, hdg) = resolve_line(&[[100.0, 200.0], [100.0, 1000.0]]).expect("valid line");
        assert!((c[0] - 100.0).abs() < 0.01 && (c[1] - 600.0).abs() < 0.01);
        assert!((len - 800.0).abs() < 0.01);
        assert!(hdg.abs() < 0.01 || (hdg - 360.0).abs() < 0.01);

        let (_, len2, hdg2) = resolve_line(&[[0.0, 0.0], [600.0, 0.0]]).expect("east line");
        assert!((len2 - 600.0).abs() < 0.01);
        assert!((hdg2 - 90.0).abs() < 0.01);

        assert!(resolve_line(&[[0.0, 0.0], [10.0, 10.0]]).is_none());
    }

    #[test]
    fn runway_designators_and_line_build_work() {
        assert_eq!(designators(90.0), (9, 27));
        assert_eq!(designators(0.0), (36, 18));
        assert_eq!(designators(180.0), (18, 36));
        assert_eq!(designators(331.0), (33, 15));

        let mut w = flat_world();
        let g = RunwayGen { taxiway: true, ..RunwayGen::preset_concrete() };
        let a = build(&mut w, [1500.0, 1500.0], Some(750.0), Some(45.0), &g, &Job::default()).unwrap();
        let b = build(&mut w, [1500.0, 1500.0], Some(750.0), Some(45.0), &g, &Job::default()).unwrap();
        assert!(!a.town.objects.is_empty());
        assert_eq!(a.town.objects.len(), b.town.objects.len());
        assert_eq!(a.designators, (5, 23));
        assert!(a.plateau.is_some());
    }

    #[test]
    fn grass_runway_skips_panels_and_lights() {
        let mut w = flat_world();
        let g = RunwayGen::preset_grass();
        let res = build(&mut w, [1200.0, 1200.0], None, Some(90.0), &g, &Job::default()).unwrap();
        let has_panel = res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == RUNWAY_PANEL_2);
        let has_light = res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == LIGHT_EDGE);
        let has_marker = res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == AIRFIELD_LANDMARK);
        assert!(!has_panel && !has_light && has_marker);
    }

    #[test]
    fn custom_runway_number_overrides_heading_and_computes_reciprocal() {
        assert_eq!(designators_for(90.0, Some(15), None), (15, 33));
        assert_eq!(designators_for(90.0, Some(36), None), (36, 18));
        assert_eq!(designators_for(90.0, None, None), (9, 27));
        assert_eq!(designators_for(90.0, Some(99), Some(42)), (99, 42));
        assert_eq!(designators_for(90.0, Some(77), None), (77, 77));
        assert_eq!(designators_for(90.0, Some(0), Some(99)), (0, 99));
    }

    #[test]
    fn grass_overlays_align_to_panels_and_no_line1() {
        let mut w = flat_world();
        let g = RunwayGen { decay: 1.0, ..RunwayGen::preset_concrete() };
        let hdg = 37.0f32;
        let res = build(&mut w, [1500.0, 1500.0], Some(600.0), Some(hdg), &g, &Job::default()).unwrap();
        let panels: Vec<&Obj> = res
            .town
            .objects
            .iter()
            .filter(|o| w.objects.models[o.model as usize].path == RUNWAY_PANEL_2)
            .collect();
        let mut grass_dbl = 0usize;
        for o in &res.town.objects {
            let p = &w.objects.models[o.model as usize].path;
            assert!(!p.to_ascii_lowercase().contains("grass_runwaypanel_line1"), "must never place {p}");
            if GRASS_DOUBLE.contains(&p.as_str()) {
                let matched = panels.iter().any(|pn| (pn.x - o.x).hypot(pn.z - o.z) < 0.05);
                assert!(matched, "{p} at ({:.2},{:.2}) does not match any decal_runwaypanel_2 center", o.x, o.z);
                let d0 = ((o.yaw - hdg + 540.0) % 360.0) - 180.0;
                let d180 = ((o.yaw - (hdg + 180.0) + 540.0) % 360.0) - 180.0;
                assert!(d0.abs() < 0.1 || d180.abs() < 0.1, "{p} yaw={:.2} not aligned with hdg={hdg:.2}", o.yaw);
                grass_dbl += 1;
            }
        }
        assert!(grass_dbl > 0, "expected aligned grass_runwaypanel_double overlays at decay=1.0");
    }

    #[test]
    fn skidmarks_have_start_middle_and_reversed_end_in_touchdown_zone() {
        let mut w = flat_world();
        let g = RunwayGen::preset_concrete();
        let res = build(&mut w, [1500.0, 1500.0], Some(900.0), Some(0.0), &g, &Job::default()).unwrap();
        let starts: Vec<&Obj> = res.town.objects.iter().filter(|o| w.objects.models[o.model as usize].path == RUNWAY_SKID_END).collect();
        let mids: Vec<&Obj> = res.town.objects.iter().filter(|o| w.objects.models[o.model as usize].path == RUNWAY_SKID).collect();
        let ends: Vec<&Obj> = res.town.objects.iter().filter(|o| w.objects.models[o.model as usize].path == RUNWAY_SKID_END_LIGHT).collect();
        assert_eq!(starts.len(), 2, "expected 2 touchdown entry fade-ins");
        assert!(mids.len() >= 2, "expected continuous middle skidmarks");
        assert_eq!(ends.len(), 2, "expected 2 rollout exit fade-outs");
        for st in &starts {
            let has_mid = mids.iter().any(|m| ((m.x - st.x).hypot(m.z - st.z) - 20.0).abs() < 0.1 && ((m.yaw - st.yaw + 540.0) % 360.0 - 180.0).abs() < 0.1);
            assert!(has_mid, "start skidmark at ({:.1},{:.1}) lacks matching middle at 20 m", st.x, st.z);
        }
        for en in &ends {
            let has_rev = starts.iter().any(|st| ((en.yaw - (st.yaw + 180.0) + 540.0) % 360.0 - 180.0).abs() < 0.1);
            assert!(has_rev, "end_light skidmark must be rotated 180° relative to touchdown entry");
        }
    }
}
