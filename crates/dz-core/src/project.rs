//! Project folders: a small JSON description next to raw binary rasters.
use crate::fsutil::{atomic_write, bytes_to_f32s, f32s_to_bytes};
use crate::objects::ObjectStore;
use crate::terrain::{Heightmap, MaskMap, RgbImage};
use crate::world::{default_object_layers, MapLine, ObjectLayer, SurfaceLayer, TerrainModifier, World, WorldMeta};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const PROJECT_FILE: &str = "project.dzwe";
/// Folder of the project that holds the server mission, as the server reads it.
pub const MISSION_DIR: &str = "mission";
/// Downscaled satellite preview (<= 4096x4096 RGB) cached beside `satellite.rgb` for fast opens.
pub const SATELLITE_PREVIEW_FILE: &str = "satellite.preview";
pub const SATELLITE_PREVIEW_MAX: usize = 4096;
const SATELLITE_PREVIEW_MAGIC: &[u8; 5] = b"DZSP1";
const SATELLITE_PREVIEW_HEADER: usize = 5 + 8 + 20 + 8;

/// Writes the files of the mission that changed into the project; the project file says
/// whether there is one, so a removed mission leaves its folder for the user to delete.
pub fn save_mission(w: &mut World, dir: &Path) -> Result<()> {
    if let Some(m) = w.mission.as_mut() {
        m.write(&dir.join(MISSION_DIR), true, true).context("mission")?;
    }
    Ok(())
}
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct ProjectFile {
    version: u32,
    meta: WorldMeta,
    layers: Vec<SurfaceLayer>,
    modifiers: Vec<TerrainModifier>,
    /// Terrain stamps, kept apart from `modifiers` with their place in it, so that versions
    /// before 0.2.6.1, which do not know them, still open the project (without the stamps).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    terrain_stamps: Vec<(usize, TerrainModifier)>,
    /// Road lines of older projects; they are turned into routes on load.
    #[serde(default, skip_serializing)]
    lines: Vec<MapLine>,
    mask_size: [usize; 2],
    satellite_size: Option<[usize; 2]>,
    #[serde(default = "default_object_layers")]
    object_layers: Vec<ObjectLayer>,
    #[serde(default)]
    active_layer: u16,
    #[serde(default)]
    shape_layers: Vec<crate::shapes::ShapeLayer>,
    #[serde(default)]
    active_shape_layer: usize,
    #[serde(default)]
    generators: Vec<crate::library::GeneratorInstance>,
    /// Generator kinds added after 0.4.4, kept apart from `generators` so that versions before
    /// them still open the project. 0.5 to 0.6.1 read this field, so it takes no newer kinds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extra_generators: Vec<(usize, crate::library::GeneratorInstance)>,
    /// Generator kinds added after 0.6.1, apart from both lists above.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::apart::known")]
    newer_generators: Vec<(usize, crate::library::GeneratorInstance)>,
    #[serde(default)]
    road_removed: std::collections::BTreeSet<String>,
    #[serde(default)]
    road_added: Vec<crate::world::RoadPart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    custom_roads: Vec<crate::world::CustomRoad>,
    #[serde(default)]
    road_project: Option<PathBuf>,
    #[serde(default)]
    template_libraries: Vec<PathBuf>,
    #[serde(default)]
    routes: Vec<crate::world::RoadRoute>,
    /// Roads of generated models. Older versions skip the field and open the project without them.
    #[serde(default, skip_serializing_if = "crate::road_net::RoadNet::is_empty")]
    road_net: crate::road_net::RoadNet,
    #[serde(default)]
    holes: crate::holes::Holes,
    #[serde(default)]
    keypoints: Vec<crate::keypoints::KeyPoint>,
    /// Ground written out round holes for models, and the models. Older versions skip it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ground_parts: Vec<crate::ground_parts::GroundPart>,
    /// Folder name of the server mission, kept in `mission/` of the project.
    #[serde(default)]
    mission: Option<String>,
    /// Who made the modifiers, roads and generators, in team work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authors: Option<std::collections::BTreeMap<u64, String>>,
}

/// Which parts need rewriting; rasters are large, so unchanged ones are skipped.
#[derive(Clone, Copy, Debug)]
pub struct SaveParts {
    pub height: bool,
    pub mask: bool,
    pub satellite: bool,
    pub sat_mods: bool,
    pub mask_mods: bool,
    pub objects: bool,
    pub road_cache: bool,
}
impl SaveParts {
    pub const ALL: SaveParts = SaveParts { height: true, mask: true, satellite: true, sat_mods: true, mask_mods: true, objects: true, road_cache: true };
}

pub fn save(w: &World, dir: &Path, parts: SaveParts) -> Result<()> {
    save_with(w, dir, parts, None)
}

/// Saves the project using a precomputed object slot-to-file-ordinal map when `parts.objects` is
/// false and `w.objects` was omitted from a lightweight save clone.
pub fn save_with(w: &World, dir: &Path, parts: SaveParts, ordinal: Option<&std::collections::HashMap<u32, u32>>) -> Result<()> {
    if !parts.objects && ordinal.is_none() && w.objects.is_empty() && w.has_object_refs() {
        anyhow::bail!("Cannot save project references without objects or an object ordinal map");
    }
    std::fs::create_dir_all(dir)?;
    if parts.height {
        crate::fsutil::atomic_write_f32s(&dir.join("height.f32"), &w.base.data)?;
    }
    if parts.mask {
        atomic_write(&dir.join("mask.u8"), &w.mask.data)?;
    }
    match (&w.satellite, parts.satellite) {
        (Some(s), true) => {
            atomic_write(&dir.join("satellite.rgb"), &s.data)?;
            if s.width.max(s.height) > SATELLITE_PREVIEW_MAX && !s.data.is_empty() {
                let preview = s.resized(SATELLITE_PREVIEW_MAX, SATELLITE_PREVIEW_MAX);
                let _ = write_satellite_preview(dir, [s.width, s.height], &preview);
            } else {
                let _ = std::fs::remove_file(dir.join(SATELLITE_PREVIEW_FILE));
            }
        }
        (None, true) => {
            let _ = std::fs::remove_file(dir.join("satellite.rgb"));
            let _ = std::fs::remove_file(dir.join(SATELLITE_PREVIEW_FILE));
        }
        _ => {}
    }
    // The layers of the satellite modifiers, with the original pixels under them.
    if parts.sat_mods {
        if w.sat.is_empty() {
            let _ = std::fs::remove_file(dir.join("satellite.mods"));
        } else {
            atomic_write(&dir.join("satellite.mods"), &w.sat.to_bytes())?;
        }
    }
    if parts.mask_mods {
        if w.mask_mods.is_empty() {
            let _ = std::fs::remove_file(dir.join("mask.mods"));
        } else {
            atomic_write(&dir.join("mask.mods"), &w.mask_mods.to_bytes())?;
        }
    }
    if parts.objects {
        atomic_write(&dir.join("objects.dzob"), &w.objects.to_bytes())?;
    }
    if parts.road_cache {
        if w.road_net.is_empty() {
            crate::road_net::cache::RoadCache::remove(dir);
        } else if let Some(cache) = &w.road_cache {
            cache.save(dir)?;
        }
    }
    let file = project_file_with(w, ordinal);
    // The pictures the road markings and custom roads use, beside the project file.
    crate::pictures::save(&w.pictures, &crate::pictures::used_in_world(w), dir)?;
    atomic_write(&dir.join(PROJECT_FILE), &serde_json::to_vec_pretty(&file)?)
}

/// A fingerprint of everything of the project that goes into the map's PBOs: the same parts
/// `save` writes, without the mission (Play writes it to the server each time) and without what
/// only the editor uses (saved views, the player spawn, the active layers, shown and locked
/// layers, who made what). Two worlds with the same fingerprint build the same map.
pub fn build_fingerprint(w: &World) -> String {
    let mut file = project_file(w);
    file.mission = None;
    file.authors = None;
    file.active_layer = 0;
    file.active_shape_layer = 0;
    file.meta.views.clear();
    file.meta.spawn = [0.0; 2];
    for l in file.object_layers.iter_mut() {
        l.visible = true;
        l.editable = true;
    }
    for l in file.shape_layers.iter_mut() {
        l.visible = true;
    }
    let json = serde_json::to_vec(&file).unwrap_or_default();
    let height = f32s_to_bytes(&w.base.data);
    let satellite: &[u8] = w.satellite.as_ref().map(|s| s.data.as_slice()).unwrap_or(&[]);
    let (sat, mask_mods, objects) = (w.sat.to_bytes(), w.mask_mods.to_bytes(), w.objects.to_bytes());
    let road_cache = w.road_cache.as_ref().map_or(0u64, |c| c.digest).to_le_bytes();
    crate::fsutil::digest(&[&json, &height, &w.mask.data, satellite, &sat, &mask_mods, &objects, &road_cache])
}

/// The project file of a world, as `save` writes it.
fn project_file(w: &World) -> ProjectFile {
    project_file_with(w, None)
}

fn project_file_with(w: &World, provided: Option<&std::collections::HashMap<u32, u32>>) -> ProjectFile {
    // Loading numbers objects in file order, so references are written in that numbering.
    let owned;
    let ordinal = match provided {
        Some(map) => map,
        None => {
            owned = if w.has_object_refs() { w.object_ordinal() } else { Default::default() };
            &owned
        }
    };
    let mut modifiers = w.modifiers.clone();
    for m in &mut modifiers {
        m.attached = m.attached.and_then(|id| ordinal.get(&id).copied());
    }
    let (modifiers, terrain_stamps) = crate::apart::split(modifiers, TerrainModifier::is_form);
    let mut generators = w.generators.clone();
    for g in &mut generators {
        g.objects = g.objects.iter().filter_map(|id| ordinal.get(id).copied()).collect();
    }
    // Newest first: their places are in the whole list, and those of the rest in what is left,
    // which is the list an older version puts together.
    let (generators, newer_generators) = crate::apart::split(generators, |g| g.kind.is_newer());
    let (generators, extra_generators) = crate::apart::split(generators, |g| g.kind.is_extended());
    let mut routes = w.routes.clone();
    for r in &mut routes {
        r.objects = r.objects.iter().filter_map(|id| ordinal.get(id).copied()).collect();
    }
    ProjectFile {
        version: VERSION,
        meta: w.meta.clone(),
        layers: w.layers.clone(),
        modifiers,
        terrain_stamps,
        lines: Vec::new(),
        mask_size: [w.mask.width, w.mask.height],
        satellite_size: w.satellite.as_ref().map(|s| [s.width, s.height]),
        object_layers: w.object_layers.clone(),
        active_layer: w.active_layer,
        shape_layers: w.shape_layers.clone(),
        holes: w.holes.clone(),
        keypoints: w.keypoints.clone(),
        ground_parts: w.ground_parts.clone(),
        mission: w.mission.as_ref().map(|m| m.name.clone()),
        authors: w.authors.clone(),
        active_shape_layer: w.active_shape_layer,
        generators,
        extra_generators,
        newer_generators,
        road_removed: w.road_removed.clone(),
        road_added: w.road_added.clone(),
        custom_roads: w.custom_roads.clone(),
        road_project: w.road_project.clone(),
        template_libraries: w.template_libraries.clone(),
        routes,
        road_net: w.road_net.clone(),
    }
}

/// Writes `bytes` to `to`, or links the same file of an earlier backup when nothing changed.
fn share_or_write(earlier: Option<PathBuf>, to: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Read;
    if let Some(from) = earlier.filter(|p| p.metadata().is_ok_and(|m| m.len() == bytes.len() as u64)) {
        let mut file = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(&from)?);
        let mut buffer = vec![0u8; 1 << 20];
        let mut at = 0;
        let same = loop {
            let n = file.read(&mut buffer)?;
            if n == 0 { break true; }
            if buffer[..n] != bytes[at..at + n] { break false; }
            at += n;
        };
        if same && std::fs::hard_link(&from, to).is_ok() {
            return Ok(());
        }
    }
    atomic_write(to, bytes)
}

/// Whether a folder name is one this program gave a backup: `2026-11-09_18-30-05`.
pub fn is_backup_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 19 && b.iter().enumerate().all(|(i, c)| match i {
        4 | 7 | 13 | 16 => *c == b'-',
        10 => *c == b'_',
        _ => c.is_ascii_digit(),
    })
}

/// Backups in `root`, oldest first.
pub fn backups_in(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| is_backup_name(&n.to_string_lossy()))).collect();
    out.sort();
    out
}

/// Writes a complete copy of the project to `root\<name>` and keeps the newest `keep` copies.
/// `satellite_file` is the image on disk when it has not changed, so it need not be written.
pub fn write_backup(w: &World, root: &Path, name: &str, keep: usize, satellite_file: Option<&Path>) -> Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    for e in std::fs::read_dir(root)?.flatten() {
        if e.path().extension().is_some_and(|x| x == "tmp") {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    let previous = backups_in(root).pop();
    let earlier = |file: &str| previous.as_ref().map(|p| p.join(file));
    let tmp = root.join(format!("{name}.tmp"));
    std::fs::create_dir_all(&tmp)?;
    save(w, &tmp, SaveParts { height: false, mask: false, satellite: false, sat_mods: true, mask_mods: true, objects: true, road_cache: false })?;
    share_or_write(earlier("height.f32"), &tmp.join("height.f32"), &f32s_to_bytes(&w.base.data))?;
    share_or_write(earlier("mask.u8"), &tmp.join("mask.u8"), &w.mask.data)?;
    match (satellite_file, &w.satellite) {
        (Some(file), _) => {
            let to = tmp.join("satellite.rgb");
            if std::fs::hard_link(file, &to).is_err() {
                std::fs::copy(file, &to).with_context(|| format!("{}", file.display()))?;
            }
        }
        (None, Some(s)) => share_or_write(earlier("satellite.rgb"), &tmp.join("satellite.rgb"), &s.data)?,
        (None, None) => {}
    }
    if let Some(m) = &w.mission {
        m.as_ref().clone().write(&tmp.join(MISSION_DIR), false, false).context("mission")?;
    }
    let done = root.join(name);
    std::fs::rename(&tmp, &done)?;
    let all = backups_in(root);
    for old in &all[..all.len().saturating_sub(keep.max(1))] {
        std::fs::remove_dir_all(old)?;
    }
    Ok(done)
}

/// What parts of a project to read during [`load_options`].
#[derive(Clone, Copy, Debug)]
pub struct LoadOptions {
    /// Load `satellite.rgb`; without it the image keeps only its dimensions.
    pub satellite: bool,
    /// Load `mask.mods` and `satellite.mods`; when false, the editor can stream them in the
    /// background after the world is already visible.
    pub mod_layers: bool,
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self { satellite: true, mod_layers: true }
    }
}

pub fn load(dir: &Path) -> Result<World> {
    load_options(dir, LoadOptions::default())
}

/// Loads a project; without `satellite` the image keeps only its size, which is enough to
/// change the rest and save it again without the image.
pub fn load_with(dir: &Path, satellite: bool) -> Result<World> {
    load_options(dir, LoadOptions { satellite, mod_layers: true })
}

/// Length and modification time of a file, used to detect when `satellite.rgb` changed on disk.
fn file_stamp(path: &Path) -> Option<(u64, u64, u32)> {
    let meta = std::fs::metadata(path).ok()?;
    let dur = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((meta.len(), dur.as_secs(), dur.subsec_nanos()))
}

/// Reads the full `satellite.rgb` file from a project folder.
pub fn load_satellite_file(dir: &Path, [width, height]: [usize; 2]) -> Result<RgbImage> {
    let data = std::fs::read(dir.join("satellite.rgb")).context("satellite.rgb")?;
    ensure!(data.len() == width * height * 3, "satellite.rgb does not match the project");
    Ok(RgbImage { width, height, data })
}

/// Reads the cached `satellite.preview` if it matches the current `satellite.rgb` on disk.
pub fn load_satellite_preview(dir: &Path, expected_orig: [usize; 2]) -> Option<RgbImage> {
    let stamp = file_stamp(&dir.join("satellite.rgb"))?;
    let path = dir.join(SATELLITE_PREVIEW_FILE);
    let mut f = std::fs::File::open(path).ok()?;
    use std::io::Read;
    let mut hdr = [0u8; SATELLITE_PREVIEW_HEADER];
    f.read_exact(&mut hdr).ok()?;
    if &hdr[..5] != SATELLITE_PREVIEW_MAGIC {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes(hdr[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(hdr[o..o + 8].try_into().unwrap());
    let orig = [u32_at(5) as usize, u32_at(9) as usize];
    let saved_stamp = (u64_at(13), u64_at(21), u32_at(29));
    let (pw, ph) = (u32_at(33) as usize, u32_at(37) as usize);
    if orig != expected_orig || saved_stamp != stamp || pw == 0 || ph == 0 || pw > SATELLITE_PREVIEW_MAX || ph > SATELLITE_PREVIEW_MAX {
        return None;
    }
    let expected_bytes = pw.checked_mul(ph)?.checked_mul(3)?;
    let mut data = vec![0u8; expected_bytes];
    f.read_exact(&mut data).ok()?;
    Some(RgbImage { width: pw, height: ph, data })
}

/// Writes `satellite.preview` stamped with the current `satellite.rgb` length and mtime.
pub fn write_satellite_preview(dir: &Path, orig: [usize; 2], preview: &RgbImage) -> Result<()> {
    let Some(stamp) = file_stamp(&dir.join("satellite.rgb")) else { return Ok(()) };
    if preview.width == 0 || preview.height == 0 || preview.data.len() != preview.width * preview.height * 3 {
        return Ok(());
    }
    let mut out = Vec::with_capacity(SATELLITE_PREVIEW_HEADER + preview.data.len());
    out.extend_from_slice(SATELLITE_PREVIEW_MAGIC);
    out.extend_from_slice(&(orig[0] as u32).to_le_bytes());
    out.extend_from_slice(&(orig[1] as u32).to_le_bytes());
    out.extend_from_slice(&stamp.0.to_le_bytes());
    out.extend_from_slice(&stamp.1.to_le_bytes());
    out.extend_from_slice(&stamp.2.to_le_bytes());
    out.extend_from_slice(&(preview.width as u32).to_le_bytes());
    out.extend_from_slice(&(preview.height as u32).to_le_bytes());
    out.extend_from_slice(&preview.data);
    atomic_write(&dir.join(SATELLITE_PREVIEW_FILE), &out)
}

/// Whether the project folder has non-empty modifier layer files to load in the background.
pub fn has_mod_layers(dir: &Path) -> bool {
    dir.join("mask.mods").is_file() || dir.join("satellite.mods").is_file()
}

/// Streams `mask.mods` and `satellite.mods` directly from disk without buffering the whole files.
pub fn load_mod_layers(dir: &Path) -> Result<(crate::maskmod::MaskLayers, crate::satmod::SatLayers)> {
    let mask_path = dir.join("mask.mods");
    let mask_mods = if mask_path.is_file() {
        crate::maskmod::MaskLayers::from_file(&mask_path).context("mask.mods")?
    } else {
        Default::default()
    };
    let sat_path = dir.join("satellite.mods");
    let sat = if sat_path.is_file() {
        crate::satmod::SatLayers::from_file(&sat_path).context("satellite.mods")?
    } else {
        Default::default()
    };
    Ok((mask_mods, sat))
}

pub fn load_options(dir: &Path, opts: LoadOptions) -> Result<World> {
    let path = dir.join(PROJECT_FILE);
    let file: ProjectFile = serde_json::from_slice(&std::fs::read(&path).with_context(|| format!("{}", path.display()))?)
        .with_context(|| format!("{}", path.display()))?;
    ensure!(file.version <= VERSION, "The project was saved by a newer version of the editor");
    let n = file.meta.terrain_size as usize;
    let data = bytes_to_f32s(&std::fs::read(dir.join("height.f32")).context("height.f32")?);
    ensure!(data.len() == n * n, "height.f32 does not match the project size");
    let base = Heightmap { cols: n, rows: n, cell: file.meta.terrain_cell, data };
    let mask_data = std::fs::read(dir.join("mask.u8")).context("mask.u8")?;
    ensure!(mask_data.len() == file.mask_size[0] * file.mask_size[1], "mask.u8 does not match the project");
    let mask = MaskMap { width: file.mask_size[0], height: file.mask_size[1], data: mask_data };
    let satellite = match file.satellite_size {
        Some([width, height]) if !opts.satellite => Some(RgbImage { width, height, data: Vec::new() }),
        Some([width, height]) => {
            let data = std::fs::read(dir.join("satellite.rgb")).context("satellite.rgb")?;
            ensure!(data.len() == width * height * 3, "satellite.rgb does not match the project");
            Some(RgbImage { width, height, data })
        }
        None => None,
    };
    let objects = ObjectStore::from_bytes(&std::fs::read(dir.join("objects.dzob")).context("objects.dzob")?)?;
    let modifiers = crate::apart::join(file.modifiers, file.terrain_stamps);
    let mut meta = file.meta;
    meta.ensure_project_id();
    let mut w = World::from_parts(meta, base, mask, file.layers, satellite, objects, modifiers);
    if opts.mod_layers {
        let (mask_mods, sat) = load_mod_layers(dir)?;
        w.mask_mods = mask_mods;
        w.sat = sat;
    }
    if !file.object_layers.is_empty() {
        w.object_layers = file.object_layers;
        w.active_layer = file.active_layer.min(w.object_layers.len() as u16 - 1);
    }
    w.shape_layers = file.shape_layers;
    w.active_shape_layer = file.active_shape_layer;
    w.generators = crate::apart::join(crate::apart::join(file.generators, file.extra_generators), file.newer_generators);
    w.road_removed = file.road_removed;
    w.road_added = file.road_added;
    w.custom_roads = file.custom_roads;
    w.road_project = file.road_project;
    w.template_libraries = file.template_libraries;
    w.routes = file.routes;
    w.road_net = file.road_net;
    w.road_cache = if w.road_net.is_empty() { None } else { crate::road_net::cache::RoadCache::load(dir).map(std::sync::Arc::new) };
    w.lay_road_beds();
    w.pictures = crate::pictures::load(dir);
    w.holes = file.holes;
    w.keypoints = file.keypoints;
    w.ground_parts = file.ground_parts;
    w.authors = file.authors;
    if let Some(name) = file.mission {
        let mdir = dir.join(MISSION_DIR);
        if mdir.is_dir() {
            let mut m = crate::mission::Mission::load(&mdir).context("mission")?;
            m.name = name;
            w.mission = Some(Box::new(m));
        }
    }
    for r in &mut w.routes {
        if r.id == 0 {
            r.id = crate::library::new_id();
        }
    }
    crate::import::adopt_old_lines(&mut w, file.lines);
    Ok(w)
}

/// `dir` holds a project.
pub fn is_project(dir: &Path) -> bool {
    dir.join(PROJECT_FILE).is_file()
}

pub fn project_dir_of(path: &Path) -> PathBuf {
    if path.is_file() {
        path.parent().unwrap_or(path).to_path_buf()
    } else {
        path.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_of_road_markings_are_saved_with_the_project() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(crate::world::WorldMeta::new("Pics", 64, 4.0), 10.0);
        let a = w.road_net.add_node([10.0, 10.0]);
        let b = w.road_net.add_node([60.0, 10.0]);
        w.road_net.connect(a, b, "asf2");
        let file = d.path().join("arrow.png");
        image::RgbaImage::from_pixel(4, 8, image::Rgba([255, 255, 255, 255])).save(&file).unwrap();
        let kind = crate::pictures::import(&mut w.pictures, &file).unwrap();
        w.road_net.edges[0].marks.push(crate::road_net::RoadMark { kind: kind.clone(), along: 20.0, across: 0.0, angle: 0.0, width: 2.0, length: 4.0 });
        let dir = d.path().join("p");
        save(&w, &dir, SaveParts::ALL).unwrap();
        let back = load(&dir).unwrap();
        assert_eq!(back.pictures, w.pictures);
        assert_eq!(back.road_net, w.road_net);
        // The marking gone, its picture goes from the project folder at the next save.
        w.road_net.edges[0].marks.clear();
        save(&w, &dir, SaveParts::ALL).unwrap();
        assert!(load(&dir).unwrap().pictures.is_empty());
    }
    use crate::objects::Obj;
    use crate::world::{ModMode, ModShape};

    #[test]
    fn the_build_fingerprint_follows_the_map_and_not_the_mission() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Print", 64, 8.0), 50.0);
        w.satellite = Some(RgbImage::new(16, 16, [1, 2, 3]));
        let m = w.objects.intern("dz\\x.p3d");
        let id = w.objects.insert(Obj { x: 1.0, z: 2.0, elevation: 0.5, yaw: 3.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
        let first = build_fingerprint(&w);
        // The same after saving and opening the project again.
        save(&w, d.path(), SaveParts::ALL).unwrap();
        assert_eq!(build_fingerprint(&load(d.path()).unwrap()), first);
        // The mission, the views and what is shown do not go into the PBOs.
        w.mission = Some(Box::new(crate::mission::templates::new_mission(&w.meta)));
        w.meta.views.push(crate::world::SavedView { name: "here".into(), pos: [1.0, 2.0, 3.0], yaw: 0.0, pitch: 0.0 });
        w.meta.spawn = [5.0, 5.0];
        w.object_layers[0].visible = false;
        assert_eq!(build_fingerprint(&w), first);
        // Objects, heights, the mask and the satellite image do.
        let mut moved = w.clone();
        let o = *moved.objects.get(id).unwrap();
        moved.objects.update(id, Obj { x: 9.0, ..o });
        let mut raised = w.clone();
        raised.base.set(3, 3, 60.0);
        let mut painted = w.clone();
        painted.mask.data[7] = 3;
        let mut pictured = w.clone();
        pictured.satellite.as_mut().unwrap().data[0] = 200;
        for other in [moved, raised, painted, pictured] {
            assert_ne!(build_fingerprint(&other), first);
        }
    }

    #[test]
    fn backups_open_share_what_is_unchanged_and_are_pruned() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("My Map", 64, 8.0), 50.0);
        w.base.set(3, 4, 77.0);
        w.satellite = Some(RgbImage::new(16, 16, [1, 2, 3]));
        let root = d.path().join("backups");
        std::fs::create_dir_all(root.join("my own folder")).unwrap();
        let first = write_backup(&w, &root, "2026-01-01_10-00-00", 2, None).unwrap();
        let second = write_backup(&w, &root, "2026-01-01_10-30-00", 2, None).unwrap();
        assert_eq!(std::fs::read(first.join("height.f32")).unwrap(), std::fs::read(second.join("height.f32")).unwrap());
        w.base.set(5, 5, 12.0);
        let third = write_backup(&w, &root, "2026-01-01_11-00-00", 2, None).unwrap();
        assert!(!first.exists() && second.exists() && third.exists());
        assert!(root.join("my own folder").exists(), "only backups are ever removed");
        assert_eq!(load(&second).unwrap().base.at(5, 5), 50.0);
        let r = load(&third).unwrap();
        assert_eq!((r.base.at(5, 5), r.base.at(3, 4)), (12.0, 77.0));
        assert_eq!(r.satellite.as_ref().unwrap().data[1], 2);
        assert_eq!(backups_in(&root).len(), 2);
    }

    #[test]
    fn stamps_are_kept_apart_so_older_versions_open_the_project() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Stamps", 64, 8.0), 50.0);
        let pad = |id: u64| TerrainModifier { id, name: format!("pad {id}"), enabled: true, x: 100.0, z: 100.0, yaw: 0.0, shape: ModShape::Circle { radius: 8.0 }, mode: ModMode::Offset, target: None, amount: 1.0, falloff: 4.0, attached: None, follow: false };
        let stamp = TerrainModifier { id: 2, name: "hill".into(), shape: crate::terrain_stamps::form_shape(crate::terrain_stamps::StampForm::Hill), ..pad(2) };
        w.modifiers = vec![pad(1), stamp, pad(3)];
        save(&w, d.path(), SaveParts::ALL).unwrap();
        // The list older versions read holds no shape they do not know.
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path().join("project.dzwe")).unwrap()).unwrap();
        assert!(!file["modifiers"].to_string().contains("Stamp"));
        assert_eq!(file["modifiers"].as_array().unwrap().len(), 2);
        // This version has them all back, in their order.
        let r = load(d.path()).unwrap();
        assert_eq!(r.modifiers.iter().map(|m| m.id).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert!(r.modifiers[1].is_form());
        // Projects saved with the stamps among the modifiers (0.2.6.1 before this) still open.
        let mut file = file;
        let inline = serde_json::to_value(&w.modifiers).unwrap();
        file["modifiers"] = inline;
        file.as_object_mut().unwrap().remove("terrain_stamps");
        std::fs::write(d.path().join("project.dzwe"), serde_json::to_vec(&file).unwrap()).unwrap();
        assert_eq!(load(d.path()).unwrap().modifiers.len(), 3);
    }

    #[test]
    fn a_project_on_a_game_world_keeps_it_in_fields_older_versions_skip() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Plain", 64, 8.0), 10.0);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        // A project of its own writes nothing new.
        let text = std::fs::read_to_string(d.path().join("project.dzwe")).unwrap();
        assert!(!text.contains("game_map") && !text.contains("\"game\""), "{text}");
        // On a game world: plain fields of a struct, which older versions leave out.
        w.meta.game_map = Some(crate::game_map::GameMap { server: crate::game_map::ServerObjects::DayzEditor, ..crate::game_map::GameMap::new("chernarusplus", r"DZ\worlds\chernarusplus\world\ChernarusPlus.wrp") });
        crate::game_map::lock_game_layers(&mut w);
        let hidden = crate::game_map::hidden_layer(&mut w);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let r = load(d.path()).unwrap();
        assert_eq!(r.meta.game_map, w.meta.game_map);
        assert!(r.object_layers[0].game && !r.object_layers[0].export && !r.object_layers[r.active_layer as usize].game);
        let l = &r.object_layers[hidden as usize];
        assert!(l.game && l.hidden && !l.export && !l.editable);
        // Written before the server's way could be chosen: the Object Spawner.
        let old: crate::game_map::GameMap = serde_json::from_str(r#"{"world": "enoch", "wrp": "x"}"#).unwrap();
        assert_eq!(old.server, crate::game_map::ServerObjects::ObjectSpawner);
        assert!(!old.dze_binary);
        // The binary choice is a plain bool beside them, which older versions skip.
        let with = serde_json::to_value(crate::game_map::GameMap { dze_binary: true, ..old }).unwrap();
        assert_eq!(with["dze_binary"], true);
    }

    #[test]
    fn ground_for_models_is_a_field_older_versions_skip() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Cave", 64, 8.0), 10.0);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        // Without any the file is as before, and projects from before open with none.
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path().join("project.dzwe")).unwrap()).unwrap();
        assert!(file.get("ground_parts").is_none());
        assert!(load(d.path()).unwrap().ground_parts.is_empty());
        w.holes.insert([5, 6]);
        let mut part = crate::ground_parts::GroundPart::round(&w, &[[5, 6]], 16.0, "Cave").unwrap();
        part.model = r"mymapvesve.p3d".into();
        w.ground_parts.push(part);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        // A field of plain values, which older versions leave alone.
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path().join("project.dzwe")).unwrap()).unwrap();
        assert_eq!(file["ground_parts"].as_array().unwrap().len(), 1);
        assert_eq!(load(d.path()).unwrap().ground_parts, w.ground_parts);
    }

    #[test]
    fn generated_roads_are_a_field_older_versions_skip() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Net", 64, 8.0), 10.0);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        // Without generated roads the file is as before.
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path().join("project.dzwe")).unwrap()).unwrap();
        assert!(file.get("road_net").is_none());
        let a = w.road_net.add_node([10.0, 10.0]);
        let b = w.road_net.add_node([60.0, 10.0]);
        w.road_net.connect(a, b, "asf2");
        save(&w, d.path(), SaveParts::ALL).unwrap();
        // A field of its own, which older versions leave alone: nothing in the lists they read.
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path().join("project.dzwe")).unwrap()).unwrap();
        assert!(file["road_net"]["edges"].is_array());
        assert!(file["routes"].as_array().unwrap().is_empty());
        assert_eq!(load(d.path()).unwrap().road_net, w.road_net);
        // Nor does the terrain shaped under them touch what older versions read: it is worked
        // out again when the project opens.
        assert!(file["road_net"]["edges"][0].get("grade").is_none());
        let raised = crate::world::RoadGrading { raise: 2.0, ..Default::default() };
        w.road_net.edges[0].grade = Some(crate::road_net::bed::RoadGrade { grading: raised, ..Default::default() });
        w.lay_road_beds();
        assert!((w.height.sample(32.0, 8.0) - 12.0).abs() < 0.01);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path().join("project.dzwe")).unwrap()).unwrap();
        assert!(file["modifiers"].as_array().unwrap().is_empty());
        let back = load(d.path()).unwrap();
        assert_eq!((back.height.data, back.base.data), (w.height.data, w.base.data));
    }

    #[test]
    fn extended_generators_are_kept_apart_so_older_versions_open_the_project() {
        use crate::library::{GenTarget, GeneratorInstance, GeneratorKind};
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("GenCompat", 64, 8.0), 10.0);
        let mk = |id, name: &str, kind| GeneratorInstance {
            id, name: name.into(), kind, target: GenTarget::Map, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new(),
        };
        w.generators = vec![
            mk(1, "Fields", GeneratorKind::Fields(Default::default())),
            mk(2, "Orchard", GeneratorKind::Orchard(Default::default())),
            mk(3, "Tree alley", GeneratorKind::TreeAlley(Default::default())),
            mk(4, "Coast", GeneratorKind::Coast(Default::default())),
            mk(5, "Fjords", GeneratorKind::Terrain(crate::gen::TerrainParams { kind: crate::gen::TerrainKind::Fjords, ..Default::default() })),
        ];
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path().join("project.dzwe")).unwrap()).unwrap();
        let classic = file["generators"].to_string();
        assert!(!classic.contains("Orchard") && !classic.contains("TreeAlley") && !classic.contains("Fjords"), "classic list has unknown kinds: {classic}");
        assert_eq!(file["generators"].as_array().unwrap().len(), 2);
        assert_eq!(file["extra_generators"].as_array().unwrap().len(), 3);
        let r = load(d.path()).unwrap();
        assert_eq!(r.generators.iter().map(|g| g.id).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn newer_generators_are_a_field_0_6_1_skips() {
        use crate::library::{GenTarget, GeneratorInstance, GeneratorKind};
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Newer", 64, 8.0), 10.0);
        let mk = |id, kind| GeneratorInstance {
            id, name: format!("g{id}"), kind, target: GenTarget::Map, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new(),
        };
        let bends = || GeneratorKind::BendLine(Default::default());
        w.generators = vec![
            mk(1, GeneratorKind::Fields(Default::default())),
            mk(2, bends()),
            mk(3, GeneratorKind::Orchard(Default::default())),
            mk(4, GeneratorKind::Snow(Default::default())),
            mk(5, GeneratorKind::Coast(Default::default())),
            GeneratorInstance { sat_modifier: Some(9), ..mk(6, GeneratorKind::Biomes(Default::default())) },
            mk(7, GeneratorKind::Landform(Box::new(crate::landform::LandformGen { guide_layer: "Ridges".into(), climate_from: Some(6), paint: Some(crate::landform::UpliftPaint::new(64)), ..Default::default() }))),
            GeneratorInstance { ponds: vec![crate::ponds::KeptPond { points: vec![[0.0, 0.0], [9.0, 0.0], [9.0, 9.0]], holes: Vec::new(), style: crate::ponds::PondStyle::default() }], ..mk(8, GeneratorKind::Dam(crate::dams::DamGen { freeboard: 2.0, ..Default::default() })) },
            GeneratorInstance { ponds: vec![crate::ponds::KeptPond { points: vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]], holes: Vec::new(), style: crate::ponds::PondStyle::SakhalIce }], ..mk(9, GeneratorKind::Lakes(crate::lakes::LakeGen { fill: 0.7, ..Default::default() })) },
            mk(10, GeneratorKind::Ivy(crate::ivy::IvyGen { coverage: 0.9, roofs: true, ..Default::default() })),
            GeneratorInstance { routes: vec![77, 78], net_roads: vec![5], ..mk(11, GeneratorKind::Town(Box::new(crate::town::TownGen::preset(crate::town::TownRegion::Livonia, crate::town::TownSize::City)))) },
            mk(12, GeneratorKind::Places(Box::new(crate::places::PlacesGen { villages: 7, places: vec![crate::places::Place { id: 3, name: "Osinovka".into(), pos: [40.0, 50.0], kept: true, town: Some(11), label: Some(("Settlement_Osinovka".into(), 40.0, 50.0)), ..Default::default() }], ..Default::default() }))),
            GeneratorInstance { routes: vec![90], net_roads: vec![8, 9], ..mk(13, GeneratorKind::Roads(Box::new(crate::road_plan::RoadsGen { exits: 4, edits: vec![crate::road_plan::RoadEdit { at: [5.0, 6.0], off: true, class: None }], ..Default::default() }))) },
            mk(14, GeneratorKind::PowerNet(Box::new(crate::power_net::PowerNetGen { style: crate::power_net::PowerStyle::Livonia, corridors: vec![vec![[0.0, 0.0], [9.0, 0.0], [9.0, 9.0]]], ..Default::default() }))),
            mk(15, GeneratorKind::Stands(crate::stands::StandGen { per_km2: 2.5, ..Default::default() })),
            GeneratorInstance { routes: vec![81], ..mk(16, GeneratorKind::SummerCamp(Box::new(crate::camp::CampGen::preset(crate::camp::CampStyle::Livonia)))) },
            GeneratorInstance { routes: vec![82], ..mk(17, GeneratorKind::Military(Box::new(crate::military::MilitaryGen::preset(crate::military::MilitaryStyle::Livonia, crate::military::MilitarySize::Base, crate::military::MilitaryPurpose::CommandRadar)))) },
            GeneratorInstance { routes: vec![83], ..mk(18, GeneratorKind::Airfield(Box::new(crate::airfield::AirfieldGen::preset(crate::airfield::AirfieldKind::Military, crate::airfield::AirfieldStyle::Chernarus, crate::airfield::AirfieldSize::Base)))) },
            mk(19, GeneratorKind::Castle(Box::new(crate::castle::CastleGen::preset(crate::castle::CastleStyle::Livonia, crate::castle::CastleSize::Keep)))),
            mk(20, GeneratorKind::SeaIce(Box::new(crate::sea_ice::SeaIceGen::preset(crate::sea_ice::SeaIcePreset::CoastalShelf)))),
            mk(21, GeneratorKind::Runway(Box::new(crate::runway::RunwayGen::preset_asphalt()))),
            GeneratorInstance { routes: vec![91], net_roads: vec![10], ..mk(22, GeneratorKind::Railways(Box::new(crate::rail_plan::RailwaysGen { villages: true, exits: 3, ..Default::default() }))) },
        ];
        let ids = |g: &[GeneratorInstance]| g.iter().map(|g| g.id).collect::<Vec<_>>();
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let read = || -> serde_json::Value { serde_json::from_slice(&std::fs::read(d.path().join(PROJECT_FILE)).unwrap()).unwrap() };
        let file = read();
        for list in ["generators", "extra_generators"] {
            assert!(!file[list].to_string().contains("BendLine"), "{list} is read by 0.6.1");
            assert!(!file[list].to_string().contains("Snow"), "{list} is read by 0.7.0");
            assert!(!file[list].to_string().contains("Biomes"), "{list} is read by 0.9.0");
            assert!(!file[list].to_string().contains("Landform"), "{list} is read by 0.9.0");
            assert!(!file[list].to_string().contains("Dam"), "{list} is read by 0.9.2");
            assert!(!file[list].to_string().contains("Lakes"), "{list} is read by 0.9.3");
            assert!(!file[list].to_string().contains("Ivy"), "{list} is read by 0.9.3");
            assert!(!file[list].to_string().contains("Town") && !file[list].to_string().contains("routes") && !file[list].to_string().contains("net_roads"), "{list} is read by 0.9.3");
            assert!(!file[list].to_string().contains("Places"), "{list} is read by 0.9.3");
            assert!(!file[list].to_string().contains("Roads"), "{list} is read by 0.9.3");
            assert!(!file[list].to_string().contains("PowerNet") && !file[list].to_string().contains("Stands"), "{list} is read by 0.9.3");
            assert!(!file[list].to_string().contains("SummerCamp"), "{list} is read by 0.9.4");
            assert!(!file[list].to_string().contains("Military"), "{list} is read by 0.9.4");
            assert!(!file[list].to_string().contains("Airfield"), "{list} is read by older versions");
            assert!(!file[list].to_string().contains("Runway"), "{list} is read by older versions");
            assert!(!file[list].to_string().contains("Castle"), "{list} is read by older versions");
            assert!(!file[list].to_string().contains("SeaIce"), "{list} is read by older versions");
            assert!(!file[list].to_string().contains("Railways"), "{list} is read by older versions");
            assert!(!file[list].to_string().contains("sat_modifier"));
        }
        // 0.6.1 puts its two lists together in the order the generators were in.
        let list = |name: &str| file[name].clone();
        let classic: Vec<GeneratorInstance> = serde_json::from_value(list("generators")).unwrap();
        let extra: Vec<(usize, GeneratorInstance)> = serde_json::from_value(list("extra_generators")).unwrap();
        assert_eq!(ids(&crate::apart::join(classic, extra)), vec![1, 3, 5]);
        let back = load(d.path()).unwrap().generators;
        assert_eq!(ids(&back), vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22]);
        let (GeneratorKind::Railways(ra), GeneratorKind::Railways(rb)) = (&back[21].kind, &w.generators[21].kind) else { panic!("kind changed") };
        assert!(ra == rb && back[21].routes == vec![91] && back[21].net_roads == vec![10]);
        assert!(matches!(&back[17].kind, GeneratorKind::Airfield(a) if a.kind == crate::airfield::AirfieldKind::Military && back[17].routes == vec![83]));
        assert!(matches!(&back[18].kind, GeneratorKind::Castle(c) if c.style == crate::castle::CastleStyle::Livonia));
        assert!(matches!(&back[19].kind, GeneratorKind::SeaIce(i) if i.preset == crate::sea_ice::SeaIcePreset::CoastalShelf));
        assert!(matches!(&back[20].kind, GeneratorKind::Runway(r) if r.surface == crate::runway::RunwaySurface::Asphalt));
        let GeneratorKind::Military(mil) = &back[16].kind else { panic!("kind changed") };
        assert!(mil.style == crate::military::MilitaryStyle::Livonia && mil.purpose == crate::military::MilitaryPurpose::CommandRadar && back[16].routes == vec![82]);
        let GeneratorKind::SummerCamp(camp) = &back[15].kind else { panic!("kind changed") };
        assert!(camp.style == crate::camp::CampStyle::Livonia && back[15].routes == vec![81]);
        let (GeneratorKind::PowerNet(a), GeneratorKind::PowerNet(b)) = (&back[13].kind, &w.generators[13].kind) else { panic!("kind changed") };
        assert_eq!(a, b);
        assert!(matches!(&back[14].kind, GeneratorKind::Stands(s) if s.per_km2 == 2.5));
        let (GeneratorKind::Roads(a), GeneratorKind::Roads(b)) = (&back[12].kind, &w.generators[12].kind) else { panic!("kind changed") };
        assert!(a == b && back[12].routes == vec![90] && back[12].net_roads == vec![8, 9]);
        let (GeneratorKind::Places(a), GeneratorKind::Places(b)) = (&back[11].kind, &w.generators[11].kind) else { panic!("kind changed") };
        assert!(a == b && a.places[0].town == Some(11));
        let GeneratorKind::Town(town) = &back[10].kind else { panic!("kind changed") };
        assert!(town.size == crate::town::TownSize::City && back[10].routes == vec![77, 78] && back[10].net_roads == vec![5]);
        let GeneratorKind::Ivy(ivy) = &back[9].kind else { panic!("kind changed") };
        assert!(ivy.coverage == 0.9 && ivy.roofs);
        let GeneratorKind::Lakes(lakes) = &back[8].kind else { panic!("kind changed") };
        assert!(lakes.fill == 0.7 && back[8].ponds == w.generators[8].ponds);
        let GeneratorKind::Dam(dam) = &back[7].kind else { panic!("kind changed") };
        assert!(dam.freeboard == 2.0 && back[7].ponds == w.generators[7].ponds);
        let (GeneratorKind::Biomes(a), GeneratorKind::Biomes(b)) = (&back[5].kind, &w.generators[5].kind) else { panic!("kind changed") };
        assert!(a == b && back[5].sat_modifier == Some(9));
        let (GeneratorKind::Landform(a), GeneratorKind::Landform(b)) = (&back[6].kind, &w.generators[6].kind) else { panic!("kind changed") };
        assert_eq!(a, b);

        // A kind of a later version is left out, and the project still opens.
        let mut file = read();
        file["newer_generators"][0][1]["kind"] = serde_json::json!({ "FromTheFuture": {} });
        std::fs::write(d.path().join(PROJECT_FILE), serde_json::to_vec(&file).unwrap()).unwrap();
        assert_eq!(ids(&load(d.path()).unwrap().generators), vec![1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22]);
    }

    #[test]
    fn a_backup_can_take_the_satellite_image_from_the_project() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Sat", 64, 8.0), 50.0);
        w.satellite = Some(RgbImage::new(16, 16, [9, 8, 7]));
        save(&w, d.path(), SaveParts::ALL).unwrap();
        // The copy handed to the backup keeps only the size of the image.
        w.satellite.as_mut().unwrap().data = Vec::new();
        let done = write_backup(&w, &d.path().join("b"), "2026-01-01_10-00-00", 3, Some(&d.path().join("satellite.rgb"))).unwrap();
        assert_eq!(load(&done).unwrap().satellite.unwrap().data[0], 9);
    }

    #[test]
    fn save_and_load_keep_everything() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("My Map", 128, 8.0), 50.0);
        w.base.set(3, 4, 77.0);
        w.mask.data[10] = 2;
        w.satellite = Some(RgbImage::new(16, 16, [1, 2, 3]));
        let m = w.objects.intern("dz\\x.p3d");
        w.objects.insert(Obj { x: 1.0, z: 2.0, elevation: 0.5, yaw: 3.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
        w.modifiers.push(TerrainModifier { id: 9, name: "pad".into(), enabled: true, x: 400.0, z: 400.0, yaw: 0.0, shape: ModShape::Circle { radius: 16.0 }, mode: ModMode::Offset, target: None, amount: 3.0, falloff: 8.0, attached: None, follow: false });
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let mut r = load(d.path()).unwrap();
        assert_eq!(r.meta.map_id, "MyMap");
        assert_eq!(r.base.at(3, 4), 77.0);
        assert_eq!(r.mask.data[10], 2);
        assert_eq!(r.satellite.as_ref().unwrap().data[1], 2);
        assert_eq!(r.objects.len(), 1);
        // Modifiers are applied on load.
        assert_eq!(r.height.at(50, 50), 53.0);
        assert!(r.new_modifier_id() > 9);
        assert_eq!(r.object_layers.len(), 1);
    }
    #[test]
    fn routes_keep_their_objects_when_saving_compacts_ids() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("L", 64, 8.0), 1.0);
        let m = w.objects.intern("dz\\x.p3d");
        let o = Obj { x: 1.0, z: 2.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 };
        let gone = w.objects.insert(o);
        let kept = w.objects.insert(Obj { x: 9.0, ..o });
        w.objects.remove(gone);
        w.routes.push(crate::world::RoadRoute { motorway: None, name: "r".into(), family: "asf2".into(), points: vec![], centerline: vec![], objects: vec![kept], id: 1, grading: Default::default(), profile: Vec::new(), decks: vec![], terrain_route: true, settings: Default::default(), grade: false, grade_width: 9.0, grade_falloff: 12.0, modifier: None, parts: Vec::new(), fitted: Vec::new(), method: Default::default() });
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let r = load(d.path()).unwrap();
        assert_eq!(r.objects.get(r.routes[0].objects[0]).unwrap().x, 9.0);
    }
    #[test]
    fn object_layers_survive_saving() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("L", 64, 8.0), 1.0);
        let l = w.add_object_layer("Rocks");
        w.object_layers[l as usize].visible = false;
        w.active_layer = l;
        let m = w.objects.intern("dz\\x.p3d");
        let mut o = Obj { x: 1.0, z: 2.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 };
        o.set_layer(l);
        w.objects.insert(o);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let r = load(d.path()).unwrap();
        assert_eq!(r.object_layers[1].name, "Rocks");
        assert!(!r.object_layers[1].visible);
        assert_eq!(r.active_layer, 1);
        assert_eq!(r.objects.iter().next().unwrap().1.layer(), 1);
    }
    #[test]
    fn partial_save_leaves_other_files() {
        let d = tempfile::tempdir().unwrap();
        let w = World::new(WorldMeta::new("A", 64, 8.0), 1.0);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let before = std::fs::metadata(d.path().join("mask.u8")).unwrap().modified().unwrap();
        save(&w, d.path(), SaveParts { height: true, mask: false, satellite: false, sat_mods: false, mask_mods: false, objects: false, road_cache: false }).unwrap();
        assert_eq!(std::fs::metadata(d.path().join("mask.u8")).unwrap().modified().unwrap(), before);
    }

    #[test]
    fn partial_save_and_compact_keep_object_references() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("Refs", 64, 8.0), 1.0);
        let m = w.objects.intern("dz\\x.p3d");
        let add = |w: &mut World, x: f32| w.objects.insert(Obj { x, z: 20.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
        let dropped = add(&mut w, 10.0);
        let gen_obj = add(&mut w, 20.0);
        let road_obj = add(&mut w, 30.0);
        let mod_obj = add(&mut w, 40.0);
        // Remove an earlier object so slot ids differ from file ordinals.
        w.objects.remove(dropped);
        w.generators.push(crate::library::GeneratorInstance {
            id: 7,
            name: "Forest".into(),
            kind: crate::library::GeneratorKind::BendLine(Default::default()),
            target: crate::library::GenTarget::Map,
            objects: vec![gen_obj],
            modifier: None,
            mask_modifier: None,
            sat_modifier: None,
            removed: Vec::new(),
            holes: Vec::new(),
            courses: Vec::new(),
            river_modifier: None,
            ponds: Vec::new(),
            routes: Vec::new(),
            net_roads: Vec::new(),
        });
        w.routes.push(crate::world::RoadRoute {
            motorway: None, name: "Main".into(), family: "asf2".into(), points: vec![], centerline: vec![],
            objects: vec![road_obj], id: 9, grading: Default::default(), profile: Vec::new(), decks: vec![],
            terrain_route: true, settings: Default::default(), grade: false, grade_width: 9.0,
            grade_falloff: 12.0, modifier: None, parts: Vec::new(), fitted: Vec::new(), method: Default::default(),
        });
        w.modifiers.push(TerrainModifier {
            id: 11, name: "pad".into(), enabled: true, x: 40.0, z: 20.0, yaw: 0.0,
            shape: ModShape::Circle { radius: 8.0 }, mode: ModMode::Flatten, target: None,
            amount: 0.0, falloff: 4.0, attached: Some(mod_obj), follow: true,
        });
        save(&w, d.path(), SaveParts::ALL).unwrap();

        let partial = SaveParts { height: true, mask: false, satellite: false, sat_mods: false, mask_mods: false, objects: false, road_cache: false };
        let copy = w.clone_for_save(partial);
        // Saving a clone without objects and without an ordinal map must fail instead of wiping links.
        assert!(save(&copy, d.path(), partial).is_err());

        let ordinal = w.has_object_refs().then(|| w.object_ordinal());
        save_with(&copy, d.path(), partial, ordinal.as_ref()).unwrap();
        let reloaded = load(d.path()).unwrap();
        let obj_x = |w: &World, id: u32| w.objects.get(id).unwrap().x;
        assert_eq!(reloaded.generators[0].objects.iter().map(|&id| obj_x(&reloaded, id)).collect::<Vec<_>>(), vec![20.0]);
        assert_eq!(reloaded.routes[0].objects.iter().map(|&id| obj_x(&reloaded, id)).collect::<Vec<_>>(), vec![30.0]);
        assert_eq!(reloaded.modifiers[0].attached.map(|id| obj_x(&reloaded, id)), Some(40.0));

        // Compacting slots must also keep generator, route, and modifier references pointing at the same objects.
        let _remap = w.compact_objects();
        assert_eq!(w.generators[0].objects.iter().map(|&id| obj_x(&w, id)).collect::<Vec<_>>(), vec![20.0]);
        assert_eq!(w.routes[0].objects.iter().map(|&id| obj_x(&w, id)).collect::<Vec<_>>(), vec![30.0]);
        assert_eq!(w.modifiers[0].attached.map(|id| obj_x(&w, id)), Some(40.0));
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let after_compact = load(d.path()).unwrap();
        assert_eq!(after_compact.generators[0].objects.iter().map(|&id| obj_x(&after_compact, id)).collect::<Vec<_>>(), vec![20.0]);
        assert_eq!(after_compact.routes[0].objects.iter().map(|&id| obj_x(&after_compact, id)).collect::<Vec<_>>(), vec![30.0]);
        assert_eq!(after_compact.modifiers[0].attached.map(|id| obj_x(&after_compact, id)), Some(40.0));
    }

    #[test]
    fn custom_roads_markings_lines_and_bend_generator_round_trip_and_stay_compatible() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("CustomRoadTest", 64, 4.0), 10.0);
        // Import three distinct pictures: custom road texture, catalog decal, and catalog entry line.
        let mut mk_img = |name: &str, col: [u8; 4]| {
            let p = d.path().join(name);
            image::RgbaImage::from_pixel(8, 8, image::Rgba(col)).save(&p).unwrap();
            crate::pictures::import(&mut w.pictures, &p).unwrap()
        };
        let road_tex = mk_img("road.png", [80, 80, 80, 255]);
        let decal_tex = mk_img("decal.png", [255, 255, 0, 255]);
        let line_tex = mk_img("line.png", [255, 255, 255, 255]);

        let mut custom = crate::world::CustomRoad::from_preset("my_highway", "asf1");
        custom.width = 14.0;
        custom.texture = road_tex.clone();
        w.custom_roads.push(custom);

        w.road_net.custom_markings.push(crate::road_net::CustomMarking { name: "Bus box".into(), source: decal_tex.clone(), width: 3.0, length: 6.0 });
        w.road_net.custom_entry_lines.push(crate::road_net::CustomEntryLine { id: "line_double".into(), name: "Double stop".into(), source: line_tex.clone(), thick: 0.8, tile: true });
        w.road_net.custom_signs.push(crate::road_net::CustomSign { name: "Speed 50".into(), model: "dz\\structures\\signs\\traffic\\sign_speed50.p3d".into() });

        let a = w.road_net.add_node([40.0, 40.0]);
        let b = w.road_net.add_node([120.0, 40.0]);
        let e = w.road_net.connect(a, b, "my_highway").unwrap();
        w.road_net.set_custom_marking(e, a, "line_double".into());

        // A generator kind 0.6.1 does not know.
        w.generators.push(crate::library::GeneratorInstance {
            id: 42,
            name: "Guardrails".into(),
            kind: crate::library::GeneratorKind::BendLine(Default::default()),
            target: crate::library::GenTarget::Map,
            objects: Vec::new(),
            modifier: None,
            mask_modifier: None,
            sat_modifier: None,
            removed: Vec::new(),
            holes: Vec::new(),
            courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new(),
        });

        let proj_dir = d.path().join("proj");
        save(&w, &proj_dir, SaveParts::ALL).unwrap();

        // Check raw JSON forward compatibility: BendLine is kept in `newer_generators`, and `mark_a` stays None.
        let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(proj_dir.join(PROJECT_FILE)).unwrap()).unwrap();
        assert!(raw["generators"].as_array().unwrap().is_empty(), "BendLine must be kept out of `generators`");
        assert!(raw.get("extra_generators").is_none(), "0.6.1 reads this list, and fails on a kind it does not know");
        assert_eq!(raw["newer_generators"].as_array().unwrap().len(), 1);
        assert!(raw["road_net"]["edges"][0].get("mark_a").is_none());
        assert_eq!(raw["road_net"]["edges"][0]["custom_mark_a"].as_str(), Some("line_double"));

        // Reload and verify everything survived, including catalog pictures even when not placed on an edge.
        let loaded = load(&proj_dir).unwrap();
        assert_eq!(loaded.custom_roads.len(), 1);
        assert_eq!(loaded.custom_roads[0].family, "my_highway");
        assert_eq!(loaded.custom_roads[0].width, 14.0);
        assert_eq!(loaded.road_net.custom_markings.len(), 1);
        assert_eq!(loaded.road_net.custom_entry_lines.len(), 1);
        assert_eq!(loaded.road_net.custom_signs.len(), 1);
        assert_eq!(loaded.road_net.custom_signs[0].name, "Speed 50");
        assert_eq!(loaded.road_net.custom_marking(e, a), "line_double");
        assert_eq!(loaded.generators.len(), 1);
        assert!(matches!(loaded.generators[0].kind, crate::library::GeneratorKind::BendLine(_)));
        // All 3 pictures (custom road, catalog decal, catalog entry line) must be kept on disk.
        for src in [&road_tex, &decal_tex, &line_tex] {
            let key = crate::pictures::name_in(src).unwrap();
            assert!(loaded.pictures.contains_key(key), "missing kept picture {key}");
        }
        // Custom road style resolves cleanly for generated roads.
        let styles = crate::road_net::styles_for(None, &loaded);
        let st = styles.get("my_highway").unwrap();
        assert_eq!(st.width, 14.0);
        assert_eq!(st.texture, road_tex);
        assert!(st.paved);
    }

    #[test]
    fn deferred_mod_layers_and_streaming_match_full_load() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("DeferredMods", 64, 4.0), 10.0);
        w.satellite = Some(RgbImage::new(64, 64, [20, 40, 60]));
        let mid = w.mask_mods.add(crate::maskmod::MaskKind::Paint, "grass".into());
        let mut tile = vec![crate::maskmod::NONE; crate::maskmod::TILE * crate::maskmod::TILE];
        tile[0] = 1;
        let mut tiles = std::collections::HashMap::new();
        tiles.insert((0, 0), std::sync::Arc::new(tile));
        w.mask_replace_tiles(mid, tiles);
        w.sat_add_correction("tint".into(), Default::default(), None);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        assert!(has_mod_layers(d.path()));

        let fast = load_options(d.path(), LoadOptions { satellite: true, mod_layers: false }).unwrap();
        assert!(fast.mask_mods.is_empty());
        assert!(fast.sat.is_empty());

        let (mask_mods, sat) = load_mod_layers(d.path()).unwrap();
        let full = load(d.path()).unwrap();
        assert_eq!(mask_mods.modifiers, full.mask_mods.modifiers);
        assert_eq!(sat.modifiers, full.sat.modifiers);
    }

    #[test]
    fn satellite_preview_round_trip_and_invalidates_on_change() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("SatPreview", 64, 4.0), 10.0);
        w.satellite = Some(RgbImage::new(32, 32, [10, 20, 30]));
        save(&w, d.path(), SaveParts::ALL).unwrap();
        // Small satellites (<= 4096) do not create a separate preview file on save.
        assert!(!d.path().join(SATELLITE_PREVIEW_FILE).exists());

        // Writing a preview manually round-trips when matching the current satellite.rgb.
        let preview = RgbImage::new(8, 8, [11, 22, 33]);
        write_satellite_preview(d.path(), [32, 32], &preview).unwrap();
        let back = load_satellite_preview(d.path(), [32, 32]).unwrap();
        assert_eq!((back.width, back.height, back.data), (preview.width, preview.height, preview.data));
        // Wrong dimensions are rejected.
        assert!(load_satellite_preview(d.path(), [64, 64]).is_none());

        // Changing satellite.rgb length invalidates the cached preview immediately.
        std::fs::write(d.path().join("satellite.rgb"), vec![0u8; 32 * 32 * 3 + 1]).unwrap();
        assert!(load_satellite_preview(d.path(), [32, 32]).is_none());
    }
}
