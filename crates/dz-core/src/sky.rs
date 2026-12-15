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
}
