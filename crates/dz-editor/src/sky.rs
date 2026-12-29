//! Keeps the pictures of the game's sky for the current share of cloud loaded.
use crate::app::App;
use crate::render::{SkyFrame, SkyPicture};
use dz_core::sky::{GameLight, LightingTable, WeatherSky};
use dz_core::world::BaseWorld;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

type Key = (PathBuf, BaseWorld, String);

/// The weather of the map's world and which of its pictures are on the card.
#[derive(Default)]
pub struct Sky {
    key: Option<Key>,
    weather_rx: Option<Receiver<(Option<WeatherSky>, LightingTable)>>,
    weather: Option<WeatherSky>,
    lighting_table: Option<LightingTable>,
    /// The two stages on show; the last ones stay until the next are loaded.
    shown: Option<(usize, usize)>,
    /// Pictures asked for already, readable or not.
    held: HashSet<String>,
    pictures_rx: Option<Receiver<Vec<SkyPicture>>>,
    /// The atmosphere picture was read, so there is a sky to draw.
    ready: bool,
}

impl Sky {
    /// The pictures of two stages: the atmosphere, then the high clouds, clouds and hills of each.
    fn paths(weather: &WeatherSky, atmosphere: &str, (a, b): (usize, usize)) -> [String; 7] {
        let (a, b) = (&weather.stages[a], &weather.stages[b]);
        [atmosphere, &a.far_cloud, &b.far_cloud, &a.cloud, &b.cloud, &a.horizon, &b.horizon].map(|p| p.to_ascii_lowercase())
    }

    /// Whether the 3D view draws the sky of the game.
    pub fn is_game(&self) -> bool {
        self.ready && self.shown.is_some()
    }
}

fn read_picture(root: &Path, path: &str) -> SkyPicture {
    let file = root.join(path.trim_start_matches(['\\', '/']).replace('\\', "/"));
    let bytes = std::fs::read(file).unwrap_or_default();
    let raw = forest_core::paa::read_raw(&bytes, 4096).ok();
    let decoded = if raw.is_none() { forest_core::paa::decode(&bytes, 2048).ok() } else { None };
    SkyPicture { path: path.to_string(), raw, rgba: decoded.map(|d| (d.width, d.height, d.rgba)) }
}

/// Loads what the sky needs for the current share of cloud; called every frame.
pub fn update(app: &mut App) {
    let Some(doc) = &app.doc else { return };
    let resolved = dz_core::world_preview::ResolvedMapConfig::of(&doc.world.meta);
    let key = (app.settings.tools.work_drive.clone(), doc.world.meta.config.base.clone(), resolved.atmosphere_texture);
    let sky = &mut app.sky;
    if sky.key.as_ref() != Some(&key) {
        let (tx, rx) = channel();
        let (root, base, ctx) = (key.0.clone(), key.1.clone(), app.ctx.clone());
        std::thread::spawn(move || {
            let weather = WeatherSky::load(&root, &base);
            let table = LightingTable::load(&root, &base);
            let _ = tx.send((weather, table));
            ctx.request_repaint();
        });
        *sky = Sky { key: Some(key), weather_rx: Some(rx), ..Default::default() };
        return;
    }
    if let Some((loaded, table)) = sky.weather_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        sky.weather = loaded;
        sky.lighting_table = Some(table);
        sky.weather_rx = None;
    }
    let Some(weather) = &sky.weather else { return };
    let (a, b, _) = weather.at(app.overcast);
    let wanted = Sky::paths(weather, &key.2, (a, b));
    if let Some(loaded) = sky.pictures_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        sky.pictures_rx = None;
        sky.ready |= loaded.iter().any(|p| p.path == wanted[0] && (p.raw.is_some() || p.rgba.is_some()));
        // The pictures of stages no longer near are let go.
        let mut keep: HashSet<String> = wanted.iter().cloned().chain(loaded.iter().map(|p| p.path.clone())).collect();
        if let Some(pair) = sky.shown {
            keep.extend(Sky::paths(weather, &key.2, pair));
        }
        sky.held.retain(|p| keep.contains(p));
        app.renderer.lock().unwrap().set_sky_pictures(loaded, sky.held.clone());
    }
    if sky.pictures_rx.is_some() {
        return;
    }
    let missing: Vec<String> = wanted.iter().filter(|p| !p.is_empty() && !sky.held.contains(*p)).cloned().collect::<HashSet<_>>().into_iter().collect();
    if missing.is_empty() {
        sky.shown = Some((a, b));
        return;
    }
    sky.held.extend(missing.iter().cloned());
    let (tx, rx) = channel();
    let (root, ctx) = (key.0, app.ctx.clone());
    std::thread::spawn(move || {
        use rayon::prelude::*;
        let _ = tx.send(missing.par_iter().map(|p| read_picture(&root, p)).collect());
        ctx.request_repaint();
    });
    sky.pictures_rx = Some(rx);
}

/// Evaluates the map's DayZ `LightingNew` table (`lighting_default.txt`, `lighting_sakhal.txt`, ...)
/// at the current sun elevation and weather overcast.
pub fn game_light(app: &App) -> GameLight {
    let lighting_overcast = match &app.sky.weather {
        Some(w) => {
            let (a, b, mix) = w.at(app.overcast);
            let (sa, sb) = (&w.stages[a], &w.stages[b]);
            sa.lighting_overcast + (sb.lighting_overcast - sa.lighting_overcast) * mix
        }
        None => app.overcast,
    };
    if let Some(table) = &app.sky.lighting_table {
        table.evaluate(app.settings.lighting.elevation, lighting_overcast)
    } else {
        LightingTable::builtin_default().evaluate(app.settings.lighting.elevation, lighting_overcast)
    }
}

/// The sky of this frame, or none while the game's one cannot be drawn.
pub fn frame(app: &App) -> Option<SkyFrame> {
    let sky = &app.sky;
    if !sky.ready {
        return None;
    }
    let (weather, (a, b)) = (sky.weather.as_ref()?, sky.shown?);
    let (now_a, now_b, now_mix) = weather.at(app.overcast);
    // While the pictures of other stages load, the nearer of the old two stays.
    let mix = if (now_a, now_b) == (a, b) { now_mix } else if now_a >= b { 1.0 } else { 0.0 };
    let (sa, sb) = (&weather.stages[a], &weather.stages[b]);
    let between = |x: f32, y: f32| x + (y - x) * mix;
    Some(SkyFrame {
        pictures: Arc::new(Sky::paths(weather, &sky.key.as_ref()?.2, (a, b))),
        mix,
        far_cloud_turn: weather.far_cloud_turn,
        cloud_turn: weather.cloud_turn,
        light: dz_core::sky::light(app.settings.lighting.elevation, between(sa.lighting_overcast, sb.lighting_overcast)),
        haze: std::array::from_fn(|i| between(sa.haze[i], sb.haze[i])),
        through: between(sa.through, sb.through),
        godray_strength: between(sa.godray_strength, sb.godray_strength),
    })
}
