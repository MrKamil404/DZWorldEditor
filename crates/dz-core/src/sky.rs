//! The sky of the game: which pictures it is made of at a share of cloud, and its light.
//!
//! How the game draws its sky (read from the configs and measured on screenshots of DayZDiag,
//! December 2026; the formulas below give back the colours of a day sky within about 2/255):
//! - Four domes lie over each other, each with one picture: `atmosphere.p3d`
//!   (`atmosphereTexture` of the world), `obloha.p3d` (`farCloud`, the high thin clouds),
//!   `cloudObject.p3d` (`cloud`) and `horizont.p3d` (`horizon`, far hills). On all of them `u`
//!   is the compass direction (0 north, 0.25 east). On the first three `v` falls evenly from 1 at
//!   the horizon to 0 overhead; on the horizon dome it follows the sine of the height.
//! - `CfgWorlds >> <world> >> Weather >> Overcast` has the stages `Weather1`, `Weather2`... with
//!   the pictures of each `overcast`. Between two stages the pictures are blended evenly.
//! - `farCloudObjectRotationSpeed` and `cloudObjectRotationSpeed` turn the domes from north to
//!   east; a speed of 9 is an eighth of a degree a second.
//! - The colour is `1 - exp(-light * picture)` to the power of 0.53, with the picture as stored
//!   (not made linear). The light of the clouds is `sky[]` of `DZ\data\lighting\lighting_default.txt`
//!   times the exposure of the eye. The atmosphere and the high clouds take `skyAroundSun[]`
//!   towards the sun; it fades over about 60 degrees.
//! - The haze at the horizon is the same light times the colour `sky` of the weather stage.
//! - The lighting file has a clear set (`overcast = 0.35`) and an overcast one (`1.0`); which one
//!   counts is told by `lightingOvercast` of the stage.
use crate::surfaces::{parse, Node};
use crate::world::BaseWorld;
use std::path::{Path, PathBuf};

/// One `WeatherN` class: the sky at a share of cloud.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyStage {
    pub overcast: f32,
    /// 0 takes the clear light, 1 the overcast one.
    pub lighting_overcast: f32,
    /// Colour of the haze at the horizon (`sky`).
    pub haze: [f32; 3],
    pub far_cloud: String,
    pub cloud: String,
    pub horizon: String,
    /// How much of the sun comes through the clouds.
    pub through: f32,
    /// Strength of sun shafts (`godrayStrength`).
    pub godray_strength: f32,
}

/// The weather stages of a world and how fast its clouds turn.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherSky {
    pub stages: Vec<SkyStage>,
    /// Degrees a second, from north to east.
    pub far_cloud_turn: f32,
    pub cloud_turn: f32,
}

/// Degrees a second for each unit of `cloudObjectRotationSpeed`.
const TURN_PER_SPEED: f32 = 1.0 / 72.0;

impl WeatherSky {
    /// Reads the weather of the world a map inherits from. A world without a readable config on
    /// the work drive gets the sky of Enoch, or of Chernarus.
    pub fn load(work_drive: &Path, base: &BaseWorld) -> Option<Self> {
        let class = base.class().to_string();
        let mut tries: Vec<(PathBuf, String)> = Vec::new();
        for world in [class.as_str(), "Enoch", "ChernarusPlus"] {
            let dir = work_drive.join("DZ/worlds").join(world.to_ascii_lowercase());
            tries.push((dir.join("world/config.cpp"), world.to_string()));
            tries.push((dir.join("config.cpp"), world.to_string()));
        }
        tries.into_iter().find_map(|(path, world)| {
            let bytes = std::fs::read(path).ok()?;
            Self::from_config(&String::from_utf8_lossy(&bytes), &world)
        })
    }

    /// The weather of the class `world` in a `config.cpp`.
    pub fn from_config(text: &str, world: &str) -> Option<Self> {
        let root = parse(text);
        let world = root.class("CfgWorlds")?.class(world)?;
        let number = |n: &Node, key: &str| n.text(key).and_then(|t| t.trim().parse::<f32>().ok());
        let picture = |n: &Node, key: &str| n.text(key).unwrap_or("").trim().trim_start_matches('\\').to_string();
        let mut stages: Vec<SkyStage> = world.class("Weather")?.class("Overcast")?.classes.iter().filter_map(|n| {
            let overcast = number(n, "overcast")?;
            Some(SkyStage {
                overcast,
                lighting_overcast: number(n, "lightingOvercast").unwrap_or(overcast),
                haze: n.text("sky").and_then(procedural_color).unwrap_or([0.45, 0.49, 0.61]),
                far_cloud: picture(n, "farCloud"),
                cloud: picture(n, "cloud"),
                horizon: picture(n, "horizon"),
                through: number(n, "through").unwrap_or(1.0),
                godray_strength: number(n, "godrayStrength").unwrap_or(if overcast < 0.45 { 0.05 } else { 0.0 }),
            })
        }).collect();
        stages.sort_by(|a, b| a.overcast.total_cmp(&b.overcast));
        (!stages.is_empty()).then(|| Self {
            stages,
            far_cloud_turn: number(world, "farCloudObjectRotationSpeed").unwrap_or(3.0) * TURN_PER_SPEED,
            cloud_turn: number(world, "cloudObjectRotationSpeed").unwrap_or(9.0) * TURN_PER_SPEED,
        })
    }

    /// The two stages around a share of cloud and how far it is from the first to the second.
    pub fn at(&self, overcast: f32) -> (usize, usize, f32) {
        let last = self.stages.len() - 1;
        let next = self.stages.iter().position(|s| s.overcast > overcast).unwrap_or(last);
        let first = if next == last && self.stages[last].overcast <= overcast { last } else { next.saturating_sub(1) };
        let (a, b) = (self.stages[first].overcast, self.stages[next].overcast);
        let mix = if b > a { ((overcast - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
        (first, next, mix)
    }
}

/// The colour of `#(argb,8,8,3)color(r,g,b,a,CO)`.
fn procedural_color(t: &str) -> Option<[f32; 3]> {
    let inside = t.split("color(").nth(1)?;
    let v: Vec<f32> = inside.split([',', ')']).map_while(|p| p.trim().parse().ok()).collect();
    (v.len() >= 3).then(|| [v[0], v[1], v[2]])
}

/// Light of the sky, with the exposure of the eye in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyLight {
    /// On the clouds, the haze and the sky away from the sun.
    pub sky: [f32; 3],
    /// On the sky around the sun.
    pub around_sun: [f32; 3],
}

/// Height of the sun, `sky[]`, the exposure measured in the game, `skyAroundSun[]` and how many
/// stops brighter that one is. From `lighting_default.txt`.
type LightKey = (f32, [f32; 3], f32, [f32; 3], f32);

const CLEAR: [LightKey; 12] = [
    (-18.0, [0.018, 0.028, 0.043], 1.4, [0.018, 0.028, 0.043], 0.0),
    (-12.0, [0.018, 0.028, 0.043], 2.2, [0.018, 0.028, 0.043], 0.0),
    (-8.0, [0.018, 0.028, 0.043], 3.0, [0.304, 0.152, 0.271], 0.0),
    (-6.0, [0.3, 0.225, 0.327], 0.9, [0.604, 0.3, 0.451], 3.0),
    (-4.0, [0.6, 0.549, 0.745], 0.95, [0.75, 0.3, 0.451], 2.0),
    (-2.0, [0.6, 0.549, 0.745], 0.95, [1.0, 0.3, 0.25], 2.5),
    (0.0, [1.6, 0.99, 0.9], 0.6, [1.5, 0.421, 0.15], 1.2),
    (4.0, [1.6, 0.99, 0.9], 0.68, [1.9, 0.8, 0.3], 2.0),
    (8.0, [1.3, 0.99, 0.9], 0.9, [1.9, 0.8, 0.3], 1.6),
    (12.0, [1.3, 0.99, 0.9], 1.25, [1.3, 0.99, 0.9], 0.6),
    (16.0, [0.5, 0.64, 1.0], 2.35, [1.0, 1.0, 1.0], 0.2),
    (35.0, [0.7, 0.84, 1.0], 2.42, [1.0, 1.0, 1.0], 0.8),
];

const OVERCAST: [LightKey; 8] = [
    (-18.0, [0.01, 0.01, 0.01], 2.0, [0.01, 0.01, 0.01], 0.0),
    (-12.0, [0.036, 0.056, 0.087], 0.5, [0.05, 0.07, 0.11], 0.0),
    (-6.0, [0.1, 0.14, 0.22], 0.5, [0.1, 0.14, 0.22], 0.0),
    (0.0, [0.1, 0.14, 0.16], 0.7, [0.1, 0.14, 0.16], 0.0),
    (4.0, [1.0, 1.0, 1.0], 0.3, [1.0, 1.0, 1.0], 0.384),
    (8.0, [1.0, 1.0, 1.0], 0.4, [1.0, 1.0, 1.0], 0.8),
    (12.0, [1.0, 1.0, 1.0], 0.5, [1.0, 1.0, 1.0], 0.8),
    (35.0, [1.0, 1.0, 1.0], 0.63, [1.0, 1.0, 1.0], 0.8),
];

fn lerp3(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

fn key_light(keys: &[LightKey], elevation: f32) -> SkyLight {
    let of = |k: &LightKey| SkyLight { sky: k.1.map(|v| v * k.2), around_sun: k.3.map(|v| v * k.2 * k.4.exp2()) };
    let next = keys.iter().position(|k| k.0 > elevation).unwrap_or(keys.len());
    if next == 0 {
        return of(&keys[0]);
    }
    if next == keys.len() {
        return of(&keys[next - 1]);
    }
    let (a, b) = (&keys[next - 1], &keys[next]);
    let k = (elevation - a.0) / (b.0 - a.0);
    let (a, b) = (of(a), of(b));
    SkyLight { sky: lerp3(a.sky, b.sky, k), around_sun: lerp3(a.around_sun, b.around_sun, k) }
}

/// The light of the sky with the sun `elevation` degrees high, under a `lighting_overcast`.
pub fn light(elevation: f32, lighting_overcast: f32) -> SkyLight {
    let (clear, dull) = (key_light(&CLEAR, elevation), key_light(&OVERCAST, elevation));
    // From 0.35 the overcast light comes in; the eye follows it faster than the light itself.
    let u = ((lighting_overcast - 0.35) / 0.65).clamp(0.0, 1.0);
    let k = 1.0 - (1.0 - u).powf(2.7);
    SkyLight { sky: lerp3(clear.sky, dull.sky, k), around_sun: lerp3(clear.around_sun, dull.around_sun, k) }
}

/// What the screen shows of a light, 0 to 1. The sky shader has the same formula.
pub fn tone(light: f32) -> f32 {
    (1.0 - (-light.max(0.0)).exp()).powf(0.53)
}

/// Filmic tonemapping curve parameters from DayZ (`PPEGlow.c` + `Graphics/Materials/postprocess/glow.emat`).
///
/// DayZ uses the Hable / Uncharted 2 filmic operator:
/// `f(x) = ((x*(A*x + C*B) + D*E) / (x*(A*x + B) + D*F)) - E/F`,
/// applied as `f(color * exposure_bias) / f(white_point * exposure_bias)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilmicParams {
    pub shoulder: f32,       // A = 0.153
    pub linear_strength: f32, // B = 0.357
    pub linear_angle: f32,   // C = 0.423 (overridden in glow.emat from 0.231)
    pub toe_strength: f32,   // D = 0.1573
    pub toe_num: f32,        // E = 0.011
    pub toe_den: f32,        // F = 3.75
    pub exposure_bias: f32,  // 4.0
    pub white_point: f32,    // 1.5
    pub bloom_threshold: f32, // 0.5
    pub bloom_steepness: f32, // 1.25
    pub bloom_intensity: f32, // 0.75
    pub target_brightness: f32, // 0.25
}

impl Default for FilmicParams {
    fn default() -> Self {
        Self {
            shoulder: 0.153,
            linear_strength: 0.357,
            linear_angle: 0.423,
            toe_strength: 0.1573,
            toe_num: 0.011,
            toe_den: 3.75,
            exposure_bias: 4.0,
            white_point: 1.5,
            bloom_threshold: 0.5,
            bloom_steepness: 1.25,
            bloom_intensity: 0.75,
            target_brightness: 0.25,
        }
    }
}

impl FilmicParams {
    /// Evaluates the raw Hable curve at `x`.
    #[inline]
    pub fn curve(&self, x: f32) -> f32 {
        let a = self.shoulder;
        let b = self.linear_strength;
        let c = self.linear_angle;
        let d = self.toe_strength;
        let e = self.toe_num;
        let f = self.toe_den;
        let x = x.max(0.0);
        ((x * (a * x + c * b) + d * e) / (x * (a * x + b) + d * f)) - e / f
    }

    /// Maps linear HDR radiance `x` into linear `[0, 1]` before sRGB encoding.
    #[inline]
    pub fn tonemap(&self, x: f32) -> f32 {
        let w = self.curve(self.white_point * self.exposure_bias).max(1e-5);
        (self.curve(x * self.exposure_bias) / w).clamp(0.0, 1.0)
    }
}

/// One colour entry from `LightingNew`: RGB colour plus exposure value (`EV`, 0 when omitted).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvColor {
    pub rgb: [f32; 3],
    pub ev: f32,
}

impl EvColor {
    pub const fn new(rgb: [f32; 3], ev: f32) -> Self {
        Self { rgb, ev }
    }
    /// Linear radiance in absolute `2^EV` units.
    #[inline]
    pub fn linear(self) -> [f32; 3] {
        let s = self.ev.exp2();
        [self.rgb[0] * s, self.rgb[1] * s, self.rgb[2] * s]
    }
    /// Linearly interpolates RGB and EV (geometric intensity blend between keyframes).
    #[inline]
    pub fn lerp(self, other: Self, k: f32) -> Self {
        Self { rgb: lerp3(self.rgb, other.rgb, k), ev: self.ev + (other.ev - self.ev) * k }
    }
}

/// One keyframe of DayZ's `class LightingNew` (`lighting_default.txt`, `lighting_sakhal.txt`, ...).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightingKey {
    pub sun_angle: f32,
    pub overcast: f32,
    pub sun_or_moon: f32,
    pub diffuse: EvColor,
    pub bidirect: [f32; 3],
    pub ambient: EvColor,
    pub ground_reflection: EvColor,
    pub sky: EvColor,
    pub sky_around_sun: EvColor,
    pub desired_luminance_coef: f32,
    pub ev_min: f32,
    pub ev_max: f32,
    pub stars_intensity: f32,
}

/// Evaluated DayZ lighting state in linear HDR radiance (pre-scaled by baseline camera exposure
/// so that `exposure = 1.0` matches DayZ's target brightness cleanly both with and without
/// dynamic auto-exposure).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameLight {
    /// Direct sun/moon linear HDR radiance.
    pub diffuse: [f32; 3],
    /// Back-side bounce coefficient (`bidirect`, opposite sun direction).
    pub bidirect: [f32; 3],
    /// Sky hemisphere ambient linear HDR radiance.
    pub ambient: [f32; 3],
    /// Ground bounce linear HDR radiance (upward-facing bounce illuminating downward normals).
    pub ground_reflection: [f32; 3],
    /// Sky light for the sky dome & fog (with baseline camera exposure).
    pub sky: [f32; 3],
    /// Sky light around the sun (for sky halo & directional fog in-scattering).
    pub sky_around_sun: [f32; 3],
    /// Target average luminance multiplier (`desiredLuminanceCoef`).
    pub desired_luminance_coef: f32,
    /// Auto-exposure EV clamp bounds.
    pub ev_min: f32,
    pub ev_max: f32,
    /// Stars visibility at current sun angle.
    pub stars_intensity: f32,
}

/// Parsed DayZ `LightingNew` table (clear set at `overcast = 0.35`, overcast set at `1.0`).
#[derive(Clone, Debug, PartialEq)]
pub struct LightingTable {
    pub clear: Vec<LightingKey>,
    pub overcast: Vec<LightingKey>,
}

impl LightingTable {
    /// Loads the world's `lighting_*.txt` from the work drive, falling back to the built-in
    /// vanilla `lighting_default.txt` table when the work drive is unavailable.
    pub fn load(work_drive: &Path, base: &BaseWorld) -> Self {
        let mut tries: Vec<PathBuf> = Vec::new();
        if base.is_sakhal() {
            tries.push(work_drive.join("DZ/worlds/sakhal/data/lighting/lighting_sakhal.txt"));
        } else if base.is_nasdara() {
            tries.push(work_drive.join("DZ/worlds/nasdara/data/lighting/lighting_nasdara.txt"));
        }
        tries.push(work_drive.join("DZ/data/lighting/lighting_default.txt"));
        for path in tries {
            if let Ok(bytes) = std::fs::read(&path) {
                if let Some(table) = Self::from_config(&String::from_utf8_lossy(&bytes)) {
                    return table;
                }
            }
        }
        Self::builtin_default()
    }

    /// Parses a DayZ `lighting_*.txt` (or `CfgWorlds >> CAWorld >> Weather >> LightingNew`) config.
    pub fn from_config(text: &str) -> Option<Self> {
        let root = parse(text);
        let table = root
            .class("LightingNew")
            .or_else(|| root.class("CfgWorlds")?.class("CAWorld")?.class("Weather")?.class("LightingNew"))?;
        let num = |n: &Node, key: &str| n.text(key).and_then(|t| t.trim().parse::<f32>().ok());
        let ev_col = |n: &Node, key: &str| -> Option<EvColor> {
            let v: Vec<f32> = n.list(key).iter().filter_map(|s| s.trim().parse::<f32>().ok()).collect();
            match v.as_slice() {
                [r, g, b, ev, ..] => Some(EvColor::new([*r, *g, *b], *ev)),
                [r, g, b] => Some(EvColor::new([*r, *g, *b], 0.0)),
                _ => None,
            }
        };
        let rgb3 = |n: &Node, key: &str| -> [f32; 3] {
            let v: Vec<f32> = n.list(key).iter().filter_map(|s| s.trim().parse::<f32>().ok()).collect();
            if v.len() >= 3 { [v[0], v[1], v[2]] } else { [0.0; 3] }
        };
        let mut clear = Vec::new();
        let mut overcast = Vec::new();
        for c in &table.classes {
            let Some(sun_angle) = num(c, "sunAngle") else { continue };
            let oc = num(c, "overcast").unwrap_or(0.35);
            let key = LightingKey {
                sun_angle,
                overcast: oc,
                sun_or_moon: num(c, "sunOrMoon").unwrap_or(1.0),
                diffuse: ev_col(c, "diffuse").unwrap_or(EvColor::new([0.0; 3], 0.0)),
                bidirect: rgb3(c, "bidirect"),
                ambient: ev_col(c, "ambient").unwrap_or(EvColor::new([0.1; 3], 0.0)),
                ground_reflection: ev_col(c, "groundReflection").unwrap_or(EvColor::new([0.02; 3], 0.0)),
                sky: ev_col(c, "sky").unwrap_or(EvColor::new([0.5; 3], 0.0)),
                sky_around_sun: ev_col(c, "skyAroundSun").unwrap_or(EvColor::new([0.5; 3], 0.0)),
                desired_luminance_coef: num(c, "desiredLuminanceCoef").unwrap_or(0.5),
                ev_min: num(c, "EVMin").unwrap_or(-2.0),
                ev_max: num(c, "EVMax").unwrap_or(0.2),
                stars_intensity: num(c, "starsIntensity").unwrap_or(0.0),
            };
            if oc >= 0.7 {
                overcast.push(key);
            } else {
                clear.push(key);
            }
        }
        clear.sort_by(|a, b| a.sun_angle.total_cmp(&b.sun_angle));
        overcast.sort_by(|a, b| a.sun_angle.total_cmp(&b.sun_angle));
        (!clear.is_empty() && !overcast.is_empty()).then_some(Self { clear, overcast })
    }

    /// Built-in fallback matching `DZ\data\lighting\lighting_default.txt`.
    pub fn builtin_default() -> Self {
        let mk = |sun_angle, oc, som, diff: ([f32; 3], f32), bi, amb: ([f32; 3], f32), gnd: ([f32; 3], f32), sky: ([f32; 3], f32), sas: ([f32; 3], f32), lum, ev_min, ev_max, stars| LightingKey {
            sun_angle,
            overcast: oc,
            sun_or_moon: som,
            diffuse: EvColor::new(diff.0, diff.1),
            bidirect: bi,
            ambient: EvColor::new(amb.0, amb.1),
            ground_reflection: EvColor::new(gnd.0, gnd.1),
            sky: EvColor::new(sky.0, sky.1),
            sky_around_sun: EvColor::new(sas.0, sas.1),
            desired_luminance_coef: lum,
            ev_min,
            ev_max,
            stars_intensity: stars,
        };
        let clear = vec![
            mk(-18.0, 0.35, 0.0, ([0.1, 0.15, 0.3], 0.0), [0.0; 3], ([0.032, 0.06, 0.096], 0.0), ([0.004, 0.0072, 0.012], 0.0), ([0.018, 0.028, 0.043], 0.0), ([0.018, 0.028, 0.043], 0.0), 0.12, -2.0, 0.0, 0.065),
            mk(-12.0, 0.35, 1.0, ([0.0; 3], 0.0), [0.0; 3], ([0.064, 0.1264, 0.192], 0.0), ([0.016, 0.0288, 0.048], 0.0), ([0.018, 0.028, 0.043], 0.0), ([0.018, 0.028, 0.043], 0.0), 0.14, -2.0, 0.5, 0.065),
            mk(-6.0, 0.35, 1.0, ([0.0; 3], 0.0), [0.0; 3], ([0.128, 0.2528, 0.384], 0.0), ([0.032, 0.0572, 0.096], 0.0), ([0.3, 0.225, 0.327], -3.0), ([0.6039, 0.3, 0.4509], 0.0), 0.17, -2.0, 0.5, 0.065),
            mk(-2.0, 0.35, 1.0, ([0.0; 3], 0.0), [0.0; 3], ([0.2, 0.23, 0.45], 0.0), ([0.032, 0.0572, 0.096], 0.0), ([0.6, 0.549, 0.745], -1.5), ([1.0, 0.3, 0.25], 1.0), 0.25, -2.0, 0.2, 0.065),
            mk(0.0, 0.35, 1.0, ([0.0; 3], 0.0), [0.03; 3], ([0.2, 0.23, 0.45], 0.0), ([0.032, 0.0572, 0.096], 0.0), ([1.6, 0.99, 0.9], -1.0), ([1.5, 0.4211, 0.15], 0.2), 0.42, -2.0, 0.1, 0.0),
            mk(4.0, 0.35, 1.0, ([1.5, 0.604, 0.2], 4.0), [0.03; 3], ([0.12, 0.18, 0.28], 4.0), ([0.2, 0.23, 0.45], 1.4), ([1.6, 0.99, 0.9], 5.0), ([1.9, 0.8, 0.3], 7.0), 0.48, -2.0, 0.1, 0.0),
            mk(8.0, 0.35, 1.0, ([1.0, 0.604, 0.4], 10.4), [0.03; 3], ([0.12, 0.18, 0.28], 9.4), ([0.12, 0.18, 0.28], 7.4), ([1.3, 0.99, 0.9], 10.4), ([1.9, 0.8, 0.3], 12.0), 0.60, -2.0, 0.1, 0.0),
            mk(12.0, 0.35, 1.0, ([1.0, 0.64, 0.31], 11.4), [0.03; 3], ([0.12, 0.18, 0.28], 10.6), ([0.12, 0.18, 0.28], 8.1), ([1.3, 0.99, 0.9], 10.8), ([1.3, 0.99, 0.9], 11.4), 0.64, -2.0, 0.1, 0.0),
            mk(16.0, 0.35, 1.0, ([1.0, 0.87, 0.85], 11.8), [0.08, 0.08, 0.07], ([0.12, 0.18, 0.24], 10.4), ([0.12, 0.18, 0.24], 8.1), ([0.5, 0.64, 1.0], 11.0), ([1.0, 1.0, 1.0], 11.2), 0.66, -2.0, 0.1, 0.0),
            mk(35.0, 0.35, 1.0, ([1.0, 0.87, 0.85], 12.8), [0.08, 0.08, 0.07], ([0.12, 0.18, 0.24], 11.0), ([0.12, 0.18, 0.24], 8.0), ([0.7, 0.84, 1.0], 11.7), ([1.0, 1.0, 1.0], 12.5), 0.70, -2.0, 0.2, 0.0),
            mk(60.0, 0.35, 1.0, ([1.0, 0.87, 0.85], 13.8), [0.08, 0.08, 0.07], ([0.12, 0.18, 0.24], 11.8), ([0.12, 0.18, 0.24], 7.8), ([0.7, 0.84, 1.0], 12.6), ([1.0, 1.0, 1.0], 13.0), 0.72, -2.0, 0.2, 0.0),
        ];
        let overcast = vec![
            mk(-18.0, 1.0, 0.0, ([0.0; 3], 0.0), [0.0; 3], ([0.036, 0.057, 0.085], 0.0), ([0.005, 0.005, 0.0075], 0.0), ([0.01; 3], 0.0), ([0.01; 3], 0.0), 0.08, -2.0, 0.0, 0.065),
            mk(-12.0, 1.0, 1.0, ([0.0; 3], 0.0), [0.0; 3], ([0.036, 0.057, 0.085], 0.0), ([0.01, 0.01, 0.015], 0.0), ([0.036, 0.056, 0.087], 0.0), ([0.05, 0.07, 0.11], 0.0), 0.09, -2.0, 0.0, 0.065),
            mk(-6.0, 1.0, 1.0, ([0.0; 3], 0.0), [0.0; 3], ([0.1, 0.18, 0.29], 0.0), ([0.01, 0.01, 0.015], 0.0), ([0.1, 0.14, 0.22], 0.0), ([0.1, 0.14, 0.22], 0.0), 0.09, -2.0, 0.0, 0.065),
            mk(0.0, 1.0, 1.0, ([0.0; 3], 0.0), [0.0; 3], ([0.145, 0.227, 0.349], 0.0), ([0.02, 0.02, 0.03], 0.0), ([0.1, 0.14, 0.16], 0.0), ([0.1, 0.14, 0.16], 0.0), 0.17, -2.0, 0.0, 0.0),
            mk(4.0, 1.0, 1.0, ([0.27, 0.27, 0.29], 4.4), [0.13; 3], ([0.145, 0.227, 0.349], 5.4), ([0.145, 0.227, 0.349], 2.4), ([1.0; 3], 4.415), ([1.0; 3], 4.799), 0.24, -2.0, 0.0, 0.0),
            mk(8.0, 1.0, 1.0, ([0.27, 0.27, 0.30], 7.4), [0.13; 3], ([0.145, 0.227, 0.349], 8.1), ([0.145, 0.227, 0.349], 6.1), ([1.0; 3], 8.0), ([1.0; 3], 8.8), 0.27, -2.0, 0.0, 0.0),
            mk(12.0, 1.0, 1.0, ([0.27, 0.27, 0.30], 8.2), [0.13; 3], ([0.145, 0.227, 0.349], 10.1), ([0.145, 0.227, 0.349], 7.1), ([1.0; 3], 9.0), ([1.0; 3], 9.8), 0.32, -2.0, 0.0, 0.0),
            mk(35.0, 1.0, 1.0, ([0.27, 0.27, 0.30], 9.4), [0.23; 3], ([0.15, 0.20, 0.25], 11.1), ([0.15, 0.20, 0.25], 8.1), ([1.0; 3], 11.0), ([1.0; 3], 11.8), 0.34, -2.0, 0.0, 0.0),
            mk(60.0, 1.0, 1.0, ([0.27, 0.27, 0.30], 10.4), [0.33; 3], ([0.20, 0.24, 0.29], 12.4), ([0.20, 0.24, 0.29], 8.4), ([1.0; 3], 12.0), ([1.0; 3], 12.8), 0.37, -2.0, 0.0, 0.0),
        ];
        Self { clear, overcast }
    }

    fn sample_set(keys: &[LightingKey], elevation: f32) -> LightingKey {
        let next = keys.iter().position(|k| k.sun_angle > elevation).unwrap_or(keys.len());
        if next == 0 {
            return keys[0];
        }
        if next == keys.len() {
            return keys[keys.len() - 1];
        }
        let (a, b) = (keys[next - 1], keys[next]);
        let k = ((elevation - a.sun_angle) / (b.sun_angle - a.sun_angle).max(1e-4)).clamp(0.0, 1.0);
        LightingKey {
            sun_angle: elevation,
            overcast: a.overcast + (b.overcast - a.overcast) * k,
            sun_or_moon: a.sun_or_moon + (b.sun_or_moon - a.sun_or_moon) * k,
            diffuse: a.diffuse.lerp(b.diffuse, k),
            bidirect: lerp3(a.bidirect, b.bidirect, k),
            ambient: a.ambient.lerp(b.ambient, k),
            ground_reflection: a.ground_reflection.lerp(b.ground_reflection, k),
            sky: a.sky.lerp(b.sky, k),
            sky_around_sun: a.sky_around_sun.lerp(b.sky_around_sun, k),
            desired_luminance_coef: a.desired_luminance_coef + (b.desired_luminance_coef - a.desired_luminance_coef) * k,
            ev_min: a.ev_min + (b.ev_min - a.ev_min) * k,
            ev_max: a.ev_max + (b.ev_max - a.ev_max) * k,
            stars_intensity: a.stars_intensity + (b.stars_intensity - a.stars_intensity) * k,
        }
    }

    /// Evaluates the lighting state at sun `elevation` (degrees) and `lighting_overcast` (`0..=1`),
    /// normalized by DayZ's baseline eye adaptation so linear HDR values sit around `0.0..2.0`.
    pub fn evaluate(&self, elevation: f32, lighting_overcast: f32) -> GameLight {
        let c = Self::sample_set(&self.clear, elevation);
        let o = Self::sample_set(&self.overcast, elevation);
        let u = ((lighting_overcast - 0.35) / 0.65).clamp(0.0, 1.0);
        // Smooth blend between clear (overcast <= 0.35) and full overcast (1.0).
        let mix_ev = |a: EvColor, b: EvColor| a.lerp(b, u);
        let diff_ev = mix_ev(c.diffuse, o.diffuse);
        let amb_ev = mix_ev(c.ambient, o.ambient);
        let gnd_ev = mix_ev(c.ground_reflection, o.ground_reflection);
        let sky_ev = mix_ev(c.sky, o.sky);
        let sas_ev = mix_ev(c.sky_around_sun, o.sky_around_sun);
        let bidirect = lerp3(c.bidirect, o.bidirect, u);
        let desired_lum = c.desired_luminance_coef + (o.desired_luminance_coef - c.desired_luminance_coef) * u;
        let ev_min = c.ev_min + (o.ev_min - c.ev_min) * u;
        let ev_max = c.ev_max + (o.ev_max - c.ev_max) * u;
        let stars = c.stars_intensity + (o.stars_intensity - c.stars_intensity) * u;

        // In DayZ's `lighting_*.txt`, `diffuse` is direct solar illuminance (lux), so a
        // Lambertian surface reflects `albedo * (diffuse / PI) * NdotL`, while `ambient`
        // and `groundReflection` are already hemispherical radiance integrals. Dividing
        // `diffuse` by PI restores DayZ's true sun-to-sky ratio (~4:1 at noon instead of
        // ~13:1) so sunlit surfaces read crisp cool-white and shadows stay cool slate-blue.
        let inv_pi = std::f32::consts::FRAC_1_PI;
        let diff_raw = {
            let d = diff_ev.linear();
            [d[0] * inv_pi, d[1] * inv_pi, d[2] * inv_pi]
        };
        let amb_raw = amb_ev.linear();
        let gnd_raw = gnd_ev.linear();
        let sky_raw = sky_ev.linear();
        let sas_raw = sas_ev.linear();

        // Estimate average scene radiance on a typical DayZ ground (linear albedo ~0.15)
        // plus sky contribution so baseline exposure reproduces DayZ's eye adaptation before
        // optional dynamic auto-exposure refines it per-frame.
        let luma = |v: [f32; 3]| v[0] * 0.2126 + v[1] * 0.7152 + v[2] * 0.0722;
        let sin_sun = elevation.to_radians().sin().clamp(0.0, 1.0);
        let ground_rad = 0.15 * (luma(amb_raw) + luma(diff_raw) * sin_sun.max(0.12));
        let sky_rad = 0.22 * luma(sky_raw) * inv_pi;
        let est_lum = (ground_rad * 0.65 + sky_rad * 0.35).max(1e-4);
        let target = FilmicParams::default().target_brightness * desired_lum.max(0.05);
        // Clamp baseline adaptation gently so night stays dark and bright noon stays crisp.
        let base_ev = (target / est_lum).log2();
        let min_scale = (ev_min - 14.0).exp2();
        let max_scale = (ev_max + 2.5).exp2();
        let eye_scale = base_ev.exp2().clamp(min_scale, max_scale);

        let scale3 = |v: [f32; 3], s: f32| [v[0] * s, v[1] * s, v[2] * s];
        // Sky dome light matches the empirically calibrated clear/overcast eye exposure.
        let sky_ref = light(elevation, lighting_overcast);
        let _ = (sky_raw, sas_raw);
        GameLight {
            diffuse: scale3(diff_raw, eye_scale),
            bidirect,
            ambient: scale3(amb_raw, eye_scale),
            ground_reflection: scale3(gnd_raw, eye_scale),
            sky: sky_ref.sky,
            sky_around_sun: sky_ref.around_sun,
            desired_luminance_coef: desired_lum,
            ev_min,
            ev_max,
            stars_intensity: stars,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r##"
class CfgWorlds {
    class CAWorld { class Weather { class Overcast { class Weather1; }; }; };
    class MyWorld : CAWorld {
        class Weather : Weather {
            class Overcast : Overcast {
                class Weather1 : Weather1 {
                    overcast = 0.1; lightingOvercast = 0;
                    sky = "#(argb,8,8,3)color(0.45,0.49,0.61,1.0,CO)";
                    farCloud = "DZ\a_sky.paa"; cloud = "DZ\b_sky.paa"; horizon = "DZ\h_sky.paa";
                    through = 1;
                };
                class Weather2 : Weather2 { overcast = 0.5; lightingOvercast = 0.3; farCloud = "DZ\c_sky.paa"; cloud = "DZ\d_sky.paa"; };
                class Weather3 : Weather3 { overcast = 1.01; lightingOvercast = 1; };
            };
        };
        farCloudObjectRotationSpeed = 3;
        cloudObjectRotationSpeed = 9;
    };
};"##;

    #[test]
    fn reads_the_weather_stages_of_a_world() {
        let w = WeatherSky::from_config(CONFIG, "myworld").unwrap();
        assert_eq!(w.stages.len(), 3);
        assert_eq!(w.stages[0].haze, [0.45, 0.49, 0.61]);
        assert_eq!(w.stages[1].cloud, r"DZ\d_sky.paa");
        assert!((w.cloud_turn - 0.125).abs() < 1e-6);
        assert!(WeatherSky::from_config(CONFIG, "CAWorld").is_none(), "no stage has pictures there");
    }

    #[test]
    fn a_share_of_cloud_lies_between_two_stages() {
        let w = WeatherSky::from_config(CONFIG, "MyWorld").unwrap();
        assert_eq!(w.at(0.0), (0, 0, 0.0));
        let (a, b, k) = w.at(0.3);
        assert_eq!((a, b), (0, 1));
        assert!((k - 0.5).abs() < 1e-5);
        assert_eq!((w.at(1.0).0, w.at(1.0).1), (1, 2));
        assert_eq!(w.at(2.0), (2, 2, 0.0));
    }

    #[test]
    fn the_light_gives_back_the_colours_measured_in_the_game() {
        // Clear noon, 25 degrees above the north horizon: the atmosphere picture is 26 46 89 there.
        let l = light(50.0, 0.0);
        for (c, (stored, shown)) in [(26.0, 97.0), (46.0, 137.0), (89.0, 192.0)].into_iter().enumerate() {
            let got = tone(l.sky[c] * stored / 255.0) * 255.0;
            assert!((got - shown as f32).abs() < 6.0, "channel {c}: {got} for {shown}");
        }
        // Overcast noon is much darker, and a low sun turns the sky around it red.
        assert!(light(50.0, 1.0).sky[2] < l.sky[2] * 0.4);
        let low = light(4.0, 0.0);
        assert!(low.around_sun[0] > low.around_sun[2] * 4.0);
    }

    #[test]
    fn the_vanilla_worlds_have_their_sky() {
        let Some(root) = std::env::var_os("DZWE_WORK_DRIVE") else { return };
        let w = WeatherSky::load(Path::new(&root), &BaseWorld::Enoch).unwrap();
        assert_eq!(w.stages.len(), 12);
        assert!(w.stages.iter().all(|s| !s.cloud.is_empty() && !s.far_cloud.is_empty() && !s.horizon.is_empty()));
    }

    #[test]
    fn filmic_tonemap_matches_dayz_curve_properties() {
        let f = FilmicParams::default();
        assert_eq!(f.tonemap(0.0), 0.0);
        assert!((f.tonemap(f.white_point) - 1.0).abs() < 1e-4);
        let mid = f.tonemap(0.18);
        assert!(mid > 0.20 && mid < 0.35, "mid-grey linear mapped to {mid}");
        assert!(f.tonemap(0.5) > mid && f.tonemap(1.0) > f.tonemap(0.5));
    }

    #[test]
    fn lighting_table_parses_ev_pairs_and_evaluates() {
        let sample = r#"
#define UNUSED_PARAMS \
    luminanceRectCoef = 0.0; \
    swBrightness = 0;

class LightingNew {
    class C_Day35 {
        overcast = 0.35;
        sunAngle = 35;
        sunOrMoon = 1;
        diffuse[] = {{1, 0.87, 0.85}, 12.8};
        bidirect[] = {0.08, 0.08, 0.07};
        ambient[] = {{0.12, 0.18, 0.24}, 11.0};
        groundReflection[] = {{0.12, 0.18, 0.24}, 8.0};
        sky[] = {{0.7, 0.84, 1}, 11.7};
        skyAroundSun[] = {{1.0, 1.0, 1.0}, 12.5};
        desiredLuminanceCoef = 0.70;
        EVMin = -2.0;
        EVMax = 0.2;
        starsIntensity = 0.0;
        UNUSED_PARAMS
    };
    class O_Day35 {
        overcast = 1.0;
        sunAngle = 35;
        sunOrMoon = 1;
        diffuse[] = {{0.27, 0.27, 0.30}, 9.4};
        bidirect[] = {0.23, 0.23, 0.23};
        ambient[] = {{0.15, 0.20, 0.25}, 11.1};
        groundReflection[] = {{0.15, 0.20, 0.25}, 8.1};
        sky[] = {{1, 1, 1}, 11};
        skyAroundSun[] = {{1, 1, 1}, 11.8};
        desiredLuminanceCoef = 0.34;
        EVMin = -2.0;
        EVMax = 0.0;
        starsIntensity = 0.0;
        UNUSED_PARAMS
    };
};
"#;
        let t = LightingTable::from_config(sample).unwrap();
        assert_eq!(t.clear.len(), 1);
        assert_eq!(t.overcast.len(), 1);
        assert!((t.clear[0].diffuse.ev - 12.8).abs() < 1e-4);
        assert!((t.clear[0].bidirect[0] - 0.08).abs() < 1e-4);

        let clear = t.evaluate(35.0, 0.2);
        let dull = t.evaluate(35.0, 1.0);
        // Clear noon has strong warm sun over cool blue ambient; overcast is flatter and ambient-dominated.
        assert!(clear.diffuse[0] > clear.ambient[0] * 3.0, "{clear:?}");
        assert!(clear.ambient[2] > clear.ambient[0], "clear shadows are cool blue: {clear:?}");
        assert!(dull.ambient[1] > dull.diffuse[1], "overcast ambient dominates direct sun: {dull:?}");
        assert!(clear.ground_reflection[2] > 0.0);
    }

    #[test]
    fn builtin_lighting_table_covers_day_cycle() {
        let t = LightingTable::builtin_default();
        let noon = t.evaluate(45.0, 0.2);
        let sunset = t.evaluate(4.0, 0.2);
        let night = t.evaluate(-18.0, 0.2);
        assert!(sunset.diffuse[0] > sunset.diffuse[2] * 3.0, "low sun is warm orange: {sunset:?}");
        assert!(noon.diffuse[0] > night.diffuse[0] * 5.0, "day much brighter than night");
        assert!(night.stars_intensity > 0.0);
    }
}
