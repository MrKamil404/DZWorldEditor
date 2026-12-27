//! The projects on this computer as the start window lists them: finding them, telling about them
//! and drawing a small picture of their maps, without opening them. A project takes gigabytes, so
//! only the little that is needed is read from its files, and nothing is written to its folder.
use crate::map2d::{Map2dOptions, Map2dStyle};
use crate::model_info::ModelDb;
use crate::project::{is_backup_name, is_project, load_satellite_preview, PROJECT_FILE};
use crate::terrain::{Heightmap, MaskMap, RgbImage};
use crate::world::{SurfaceLayer, TerrainModifier, World, WorldMeta};
use crate::Job;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The last 3D view of a project, kept in its folder. Written by the editor when it saves;
/// versions before 0.9.4 leave the file alone.
pub const VIEW_FILE: &str = "view.jpg";
/// Folders this deep in a folder of projects are still looked into.
const DEPTH: usize = 3;
/// Folders looked into at most, so that picking a whole disk does not search it for minutes.
const MOST_FOLDERS: usize = 20_000;

/// The projects in `folder` and the folders in it, by path. A project may keep backups and shared
/// versions inside, which are whole projects too, so the inside of a project is not searched.
pub fn find_in(folder: &Path, job: &Job) -> Vec<PathBuf> {
    let (mut out, mut left) = (Vec::new(), MOST_FOLDERS);
    look_in(folder, DEPTH, &mut left, job, &mut out);
    out.sort();
    out
}

fn look_in(dir: &Path, depth: usize, left: &mut usize, job: &Job, out: &mut Vec<PathBuf>) {
    if *left == 0 || job.cancelled() {
        return;
    }
    *left -= 1;
    if is_project(dir) {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let inside: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().collect();
    // The full copies in the folder of a team are there to be taken, not to be worked on.
    if inside.iter().any(|e| Path::new(&e.file_name()).extension().is_some_and(|x| x.eq_ignore_ascii_case(crate::team::PATCH_EXT))) {
        return;
    }
    for e in inside {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with(['.', '$']) || name.to_ascii_lowercase().ends_with(".tmp") || is_backup_name(&name) {
            continue;
        }
        let path = e.path();
        if path.is_dir() {
            look_in(&path, depth - 1, left, job, out);
        }
    }
}

/// What the start window tells about a project.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub name: String,
    pub map_id: String,
    /// Side of the map in metres.
    pub size_m: f32,
    /// When it was last saved.
    pub saved: Option<SystemTime>,
    /// Objects placed on the map.
    pub objects: Option<u32>,
    /// The world of the game the project is laid on, when it is one.
    pub game_world: Option<String>,
    /// It holds a server mission.
    pub mission: bool,
}

/// The few values of the project file a card needs. Everything else is passed over, so a project
/// with parts this version does not know still gets a card.
#[derive(Deserialize)]
struct Head {
    meta: HeadMeta,
    #[serde(default)]
    mission: Option<String>,
}
#[derive(Deserialize)]
struct HeadMeta {
    name: String,
    map_id: String,
    terrain_size: u32,
    terrain_cell: f32,
    #[serde(default)]
    game_map: Option<HeadGame>,
}
#[derive(Deserialize)]
struct HeadGame {
    world: String,
}

impl Card {
    pub fn read(dir: &Path) -> Result<Card> {
        let path = dir.join(PROJECT_FILE);
        let head: Head = read_json(&path)?;
        Ok(Card {
            name: head.meta.name,
            map_id: head.meta.map_id,
            size_m: head.meta.terrain_size as f32 * head.meta.terrain_cell,
            saved: path.metadata().and_then(|m| m.modified()).ok(),
            objects: object_count(&dir.join("objects.dzob")).ok(),
            game_world: head.meta.game_map.map(|g| g.world),
            mission: head.mission.is_some(),
        })
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = std::fs::read(path).with_context(|| format!("{}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("{}", path.display()))
}

/// Objects in an object file, from its header: the list of models comes before their number.
fn object_count(path: &Path) -> Result<u32> {
    let mut f = BufReader::new(std::fs::File::open(path)?);
    let mut four = [0u8; 4];
    let mut next = |f: &mut BufReader<std::fs::File>| -> Result<u32> {
        f.read_exact(&mut four)?;
        Ok(u32::from_le_bytes(four))
    };
    ensure!(next(&mut f)? == u32::from_le_bytes(*b"DZOB"), "Unsupported object file");
    next(&mut f)?;
    for _ in 0..next(&mut f)? {
        let len = next(&mut f)?;
        f.seek_relative(len as i64)?;
    }
    next(&mut f)
}

/// What the picture of a map is drawn from.
#[derive(Deserialize)]
struct PictureFile {
    meta: WorldMeta,
    layers: Vec<SurfaceLayer>,
    #[serde(default, deserialize_with = "crate::apart::known_items")]
    modifiers: Vec<TerrainModifier>,
    #[serde(default, deserialize_with = "crate::apart::known")]
    terrain_stamps: Vec<(usize, TerrainModifier)>,
    mask_size: [usize; 2],
    satellite_size: Option<[usize; 2]>,
}

/// A small picture of the map of a project from above, north up: the satellite image over the
/// relief, or the colours of a topographic map without one. Reads every so many rows of the
/// rasters, so a map of gigabytes takes a moment and little memory.
pub fn map_picture(dir: &Path, side: usize) -> Result<RgbImage> {
    let file: PictureFile = read_json(&dir.join(PROJECT_FILE))?;
    let n = file.meta.terrain_size as usize;
    let k = side.clamp(2, n.max(2));
    let mut meta = file.meta;
    let size_m = meta.size_m();
    meta.terrain_size = k as u32;
    meta.terrain_cell = size_m / k as f32;
    let heights = shrink(&dir.join("height.f32"), [n, n], 4, [k, k], 1, |cells| f32::from_le_bytes(cells[..4].try_into().unwrap()))?;
    let base = Heightmap { cols: k, rows: k, cell: meta.terrain_cell, data: heights };
    let [mw, mh] = file.mask_size;
    let (kw, kh) = (side.clamp(1, mw.max(1)), side.clamp(1, mh.max(1)));
    let mask = MaskMap { width: kw, height: kh, data: shrink(&dir.join("mask.u8"), [mw, mh], 1, [kw, kh], 1, |c| c[0])? };
    // A project whose image cannot be read still has its relief to show.
    let satellite = file.satellite_size.and_then(|size| small_satellite(dir, size, side).ok());
    let modifiers = crate::apart::join(file.modifiers, file.terrain_stamps);
    let w = World::from_parts(meta, base, mask, file.layers, satellite, Default::default(), modifiers);
    let options = Map2dOptions {
        size: side,
        style: if w.satellite.is_some() { Map2dStyle::Satellite } else { Map2dStyle::Topographic },
        contour_interval: 0.0,
        grid_step: 0.0,
        roads: false,
        buildings: false,
        trees: false,
        keypoints: false,
        ..Default::default()
    };
    Ok(crate::map2d::render(&w, &ModelDb::new(PathBuf::new()), &options))
}

fn small_satellite(dir: &Path, size: [usize; 2], side: usize) -> Result<RgbImage> {
    let (w, h) = (side.min(size[0]), side.min(size[1]));
    if let Some(preview) = load_satellite_preview(dir, size) {
        return Ok(preview.resized(w, h));
    }
    let pixels = shrink(&dir.join("satellite.rgb"), size, 3, [w, h], 3, |cells| {
        let n = (cells.len() / 3).max(1) as u32;
        [0, 1, 2].map(|c| (cells.iter().skip(c).step_by(3).map(|v| *v as u32).sum::<u32>() / n) as u8)
    })?;
    Ok(RgbImage { width: w, height: h, data: pixels.concat() })
}

/// Reads a raster of `from` cells of `bytes` each at the size `to`. `make` turns the cells taken
/// for one of the smaller raster, up to `rows` rows and as many columns, into its value.
fn shrink<T>(path: &Path, from: [usize; 2], bytes: usize, to: [usize; 2], rows: usize, make: impl Fn(&[u8]) -> T) -> Result<Vec<T>> {
    let name = || format!("{}", path.display());
    let mut f = std::fs::File::open(path).with_context(name)?;
    ensure!(from[0] > 0 && from[1] > 0 && f.metadata()?.len() == (from[0] * from[1] * bytes) as u64, "{} does not match the project", name());
    // The places of the cells taken along a side, for each cell of the smaller one.
    let taken = |from: usize, to: usize, i: usize| {
        let (a, b) = (i * from / to, ((i + 1) * from / to).max(i * from / to + 1));
        (a..b).step_by(((b - a) / rows).max(1)).take(rows)
    };
    let mut out = Vec::with_capacity(to[0] * to[1]);
    let mut lines: Vec<Vec<u8>> = Vec::new();
    let mut cells = Vec::new();
    for y in 0..to[1] {
        lines.clear();
        for row in taken(from[1], to[1], y) {
            let mut line = vec![0u8; from[0] * bytes];
            f.seek(SeekFrom::Start((row * from[0] * bytes) as u64))?;
            f.read_exact(&mut line).with_context(name)?;
            lines.push(line);
        }
        for x in 0..to[0] {
            cells.clear();
            for line in &lines {
                for column in taken(from[0], to[0], x) {
                    cells.extend_from_slice(&line[column * bytes..(column + 1) * bytes]);
                }
            }
            out.push(make(&cells));
        }
    }
    Ok(out)
}

/// The first folder in `parent` a new project called `name` can take: `NewMap`, `NewMap2`,
/// `NewMap3`... A folder that is there but empty can be taken.
pub fn free_dir(parent: &Path, name: &str) -> PathBuf {
    let free = |p: &Path| !p.exists() || std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_none());
    let first = parent.join(name);
    if free(&first) {
        return first;
    }
    // `Map2` goes on as `Map2_2`: a number right after it would read as another one.
    let joint = if name.ends_with(|c: char| c.is_ascii_digit()) { "_" } else { "" };
    (2..).map(|n| parent.join(format!("{name}{joint}{n}"))).find(|p| free(p)).unwrap()
}

/// Copies a backup to `to` as a project of its own. The backup itself is never opened: saving in
/// it would change it, and it is deleted when newer backups push it out.
pub fn open_copy(backup: &Path, to: &Path, job: &Job) -> Result<()> {
    ensure!(is_project(backup), "{} is not a project", backup.display());
    ensure!(!is_project(to), "There is already a project in {}", to.display());
    let mut name = to.file_name().context("No folder name")?.to_os_string();
    name.push(format!(".{:x}.tmp", crate::library::new_id()));
    let tmp = to.with_file_name(name);
    let copy = || -> Result<()> {
        crate::fsutil::copy_tree_with(backup, &tmp, job)?;
        own_id(&tmp)?;
        // An empty folder may be there: renaming on to it fails.
        let _ = std::fs::remove_dir(to);
        std::fs::rename(&tmp, to).with_context(|| format!("{}", to.display()))
    };
    let done = copy();
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    done
}

/// Gives the project a new id. Projects of one map tell by it whose the generated models in the
/// folder of the map are; with the id of the project it was copied from, building the copy would
/// delete the models only the other one uses.
fn own_id(dir: &Path) -> Result<()> {
    let path = dir.join(PROJECT_FILE);
    let mut file: serde_json::Value = read_json(&path)?;
    let meta = file.get_mut("meta").and_then(|m| m.as_object_mut()).with_context(|| format!("{}", path.display()))?;
    meta.insert("project_id".into(), crate::world::new_project_id().into());
    crate::fsutil::atomic_write(&path, &serde_json::to_vec_pretty(&file)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{save, write_backup, SaveParts};

    fn small(name: &str) -> World {
        World::new(WorldMeta::new(name, 64, 10.0), 20.0)
    }

    #[test]
    fn projects_are_found_without_their_backups() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let w = small("Isle");
        save(&w, &root.join("Isle"), SaveParts::ALL).unwrap();
        write_backup(&w, &root.join("Isle/backups"), "2026-11-09_18-30-05", 5, None).unwrap();
        save(&w, &root.join("Old maps/2025/Hills"), SaveParts::ALL).unwrap();
        save(&w, &root.join("a/b/c/too deep"), SaveParts::ALL).unwrap();
        // Backups kept outside of the project, one of them half written.
        write_backup(&w, &root.join("copies/Isle"), "2026-11-09_18-30-05", 5, None).unwrap();
        save(&w, &root.join("copies/Isle/2026-11-10_18-30-05.tmp"), SaveParts::ALL).unwrap();
        // A full copy for the others of a team.
        save(&w, &root.join("Team/full/Isle_2026-11-09_18-30-05"), SaveParts::ALL).unwrap();
        std::fs::write(root.join("Team/2026-11-09_18-30-05_Ann_1.dzpatch"), "").unwrap();
        let found = find_in(root, &Job::default());
        assert_eq!(found, vec![root.join("Isle"), root.join("Old maps/2025/Hills")]);
        // A folder that is a project itself is one.
        assert_eq!(find_in(&root.join("Isle"), &Job::default()), vec![root.join("Isle")]);
        assert!(find_in(&root.join("nothing here"), &Job::default()).is_empty());
        let job = Job::default();
        job.cancel();
        assert!(find_in(root, &job).is_empty());
    }

    #[test]
    fn a_card_tells_what_the_project_holds() {
        let d = tempfile::tempdir().unwrap();
        let mut w = small("Isle");
        let model = w.objects.intern("DZ\\plants\\tree\\t_abiesalba_2s.p3d");
        w.objects.intern("DZ\\rocks\\rock.p3d");
        for i in 0..3 {
            w.objects.insert(crate::objects::Obj { x: i as f32, z: 5.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 });
        }
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let card = Card::read(d.path()).unwrap();
        assert_eq!((card.name.as_str(), card.size_m, card.objects), ("Isle", 640.0, Some(3)));
        assert_eq!((card.game_world, card.mission), (None, false));
        assert!(card.saved.is_some());
        // Parts of a later version and a missing object file do not get in the way.
        let path = d.path().join(PROJECT_FILE);
        let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        json["layers"] = "something new".into();
        std::fs::write(&path, json.to_string()).unwrap();
        std::fs::remove_file(d.path().join("objects.dzob")).unwrap();
        assert_eq!(Card::read(d.path()).unwrap().objects, None);
        std::fs::write(&path, "{ half").unwrap();
        assert!(Card::read(d.path()).is_err());
    }

    fn pixel(img: &RgbImage, x: usize, y: usize) -> [i32; 3] {
        let p = (y * img.width + x) * 3;
        [img.data[p] as i32, img.data[p + 1] as i32, img.data[p + 2] as i32]
    }

    #[test]
    fn the_picture_has_the_north_at_the_top() {
        let d = tempfile::tempdir().unwrap();
        let mut w = small("Isle");
        // Sea along the south of the map.
        for z in 0..16 {
            for x in 0..64 {
                w.base.data[z * 64 + x] = -30.0;
            }
        }
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let img = map_picture(d.path(), 256).unwrap();
        assert_eq!((img.width, img.height), (256, 256));
        let (north, south) = (pixel(&img, 128, 20), pixel(&img, 128, 236));
        assert!(south[2] > south[0] + 40, "the sea is blue: {south:?}");
        assert!(north[0] >= north[2], "the land is not: {north:?}");

        // With a satellite image, larger than the picture: red in the north, green in the south.
        let mut image = RgbImage::new(1024, 1024, [200, 20, 20]);
        for p in image.data[1024 * 512 * 3..].chunks_exact_mut(3) {
            p.copy_from_slice(&[20, 200, 20]);
        }
        w.satellite = Some(image);
        w.base.data.fill(20.0);
        save(&w, d.path(), SaveParts::ALL).unwrap();
        let img = map_picture(d.path(), 256).unwrap();
        let (north, south) = (pixel(&img, 128, 20), pixel(&img, 128, 236));
        assert!(north[0] > 150 && north[1] < 60, "{north:?}");
        assert!(south[1] > 150 && south[0] < 60, "{south:?}");

        // Without the file of the image the relief is still drawn.
        std::fs::remove_file(d.path().join("satellite.rgb")).unwrap();
        assert!(map_picture(d.path(), 256).is_ok());
        std::fs::write(d.path().join("height.f32"), b"short").unwrap();
        assert!(map_picture(d.path(), 256).is_err());
    }

    #[test]
    fn a_new_project_never_takes_the_folder_of_another() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(free_dir(d.path(), "NewMap"), d.path().join("NewMap"));
        std::fs::create_dir(d.path().join("NewMap")).unwrap();
        assert_eq!(free_dir(d.path(), "NewMap"), d.path().join("NewMap"), "an empty folder is free");
        for name in ["NewMap", "NewMap2", "Map3"] {
            save(&small("Isle"), &d.path().join(name), SaveParts::ALL).unwrap();
        }
        assert_eq!(free_dir(d.path(), "NewMap"), d.path().join("NewMap3"));
        assert_eq!(free_dir(d.path(), "Map3"), d.path().join("Map3_2"));
    }

    #[test]
    fn a_backup_opens_as_a_project_of_its_own() {
        let d = tempfile::tempdir().unwrap();
        let mut w = small("Isle");
        w.meta.ensure_project_id();
        w.meta.easting = 200_000.1;
        let backup = write_backup(&w, &d.path().join("backups"), "2026-11-09_18-30-05", 5, None).unwrap();
        let before = std::fs::read(backup.join(PROJECT_FILE)).unwrap();
        let to = d.path().join("Isle_2026-11-09");
        std::fs::create_dir(&to).unwrap();
        open_copy(&backup, &to, &Job::default()).unwrap();
        let copy = crate::project::load(&to).unwrap();
        assert_ne!(copy.meta.project_id, w.meta.project_id);
        assert!(!copy.meta.project_id.is_empty());
        assert_eq!(WorldMeta { project_id: w.meta.project_id.clone(), ..copy.meta.clone() }, w.meta);
        assert_eq!(copy.base.data, w.base.data);
        assert_eq!(std::fs::read(backup.join(PROJECT_FILE)).unwrap(), before);
        // Not over another project, and a cancelled copy leaves nothing.
        assert!(open_copy(&backup, &to, &Job::default()).is_err());
        let job = Job::default();
        job.cancel();
        assert!(open_copy(&backup, &d.path().join("Other"), &job).is_err());
        let left: Vec<_> = std::fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 2, "{left:?}");
    }
}
