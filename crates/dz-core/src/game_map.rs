//! Projects laid on a world of the game itself (Chernarus, Livonia, Sakhal...). The world is
//! read from the game's binarised WRP on the work drive and stays as the game has it: its
//! objects sit in layers of their own that cannot be changed and are never exported. What one
//! adds goes to the server as objects of the Object Spawner, in a mission for that world.
//!
//! How the game takes it (`P:\scripts\3_Game\ObjectSpawner.c`, `CfgGameplayHandler.c` and the
//! vanilla missions of DayZServer):
//! * a mission folder is named `<anything>.<world>`, the world being the name of the game's
//!   world folder (`dayzOffline.chernarusplus`, `dayzOffline.enoch`, `dayzOffline.sakhal`);
//! * `cfggameplay.json` lists Object Spawner files in `WorldsData.objectSpawnersArr`, as paths
//!   inside the mission folder (`$mission:` is put in front of them);
//! * a dedicated server reads `cfggameplay.json` only with `enableCfgGameplayFile = 1` in its
//!   config; DayZDiag outside a dedicated server always does;
//! * the spawner places plants and rocks by their P3D path and everything else by its
//!   `CfgVehicles` class (see `dayz_editor`).
use crate::import::{find_surfaces_cfg, import_wrp, read_surfaces_cfg};
use crate::mission::json::JsonDoc;
use crate::mission::{FileData, Mission};
use crate::model_info::ModelDb;
use crate::world::{BaseWorld, World};
use crate::Job;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The world of the game a project is laid on.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GameMap {
    /// The game's folder of the world, as in mission names: `chernarusplus`.
    pub world: String,
    /// The binarised world it was read from, on the work drive:
    /// `DZ\worlds\chernarusplus\world\ChernarusPlus.wrp`.
    pub wrp: String,
}

/// A world of the game found on the work drive.
#[derive(Clone, Debug, PartialEq)]
pub struct GameWorld {
    /// The world folder, as `chernarusplus`.
    pub world: String,
    /// The binarised world file.
    pub wrp: PathBuf,
}

impl GameWorld {
    /// The name players know the world by.
    pub fn title(&self) -> String {
        title(&self.world)
    }
}

/// The name players know a world by: Chernarus for `chernarusplus`, Livonia for `enoch`.
pub fn title(world: &str) -> String {
    match world.to_ascii_lowercase().as_str() {
        "chernarusplus" => "Chernarus".into(),
        "enoch" => "Livonia".into(),
        _ => {
            let mut c = world.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    }
}

/// The Object Spawner file the project writes into its mission.
pub const SPAWNER_FILE: &str = "dzwe_objects.json";

/// The worlds of the game on the work drive: `DZ\worlds\<world>\world\*.wrp`, binarised.
pub fn find(work_drive: &Path) -> Vec<GameWorld> {
    let mut out = Vec::new();
    let Ok(dirs) = std::fs::read_dir(work_drive.join("DZ").join("worlds")) else { return out };
    for d in dirs.flatten() {
        let Ok(files) = std::fs::read_dir(d.path().join("world")) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wrp")) && is_binarised(&p) {
                out.push(GameWorld { world: d.file_name().to_string_lossy().to_ascii_lowercase(), wrp: p });
                break;
            }
        }
    }
    out.sort_by_key(|g| g.title());
    out
}

fn is_binarised(path: &Path) -> bool {
    use std::io::Read;
    let mut sig = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut sig)).is_ok() && &sig == b"OPRW"
}

/// Opens a world of the game as a new project: its ground, satellite image, surfaces, named
/// places and objects, the objects in locked layers that are never exported, and an empty
/// layer for what one adds.
pub fn open(game: &GameWorld, work_drive: &Path, db: &ModelDb, job: &Job) -> Result<World> {
    let mut w = import_wrp(&game.wrp, None, db, job)?;
    let folder = game.wrp.parent().and_then(Path::parent).context("The world has no map folder")?;
    if let Some(cfg) = find_surfaces_cfg(folder).into_iter().next() {
        match read_surfaces_cfg(&mut w, &cfg, db.root()) {
            Ok(n) => job.log(format!("{}: {n} surfaces of the map", cfg.display())),
            Err(e) => job.log(format!("{}: {e:#}", cfg.display())),
        }
    }
    let config = game.wrp.with_file_name("config.cpp");
    if let Ok(text) = std::fs::read(&config) {
        let mut points = names_block(&String::from_utf8_lossy(&text)).map(crate::keypoints::parse_hpp).unwrap_or_default();
        for p in &mut points {
            if let Some(fixed) = undo_double_utf8(&p.text) {
                p.text = fixed;
            }
        }
        job.log(format!("{}: {} named places", config.display(), points.len()));
        crate::keypoints::merge(&mut w, points);
    }
    let title = game.title();
    let stem = game.wrp.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| game.world.clone());
    w.meta.name = title.clone();
    w.meta.map_id = stem.clone();
    w.meta.config.base = match game.world.as_str() {
        "chernarusplus" => BaseWorld::ChernarusPlus,
        "enoch" => BaseWorld::Enoch,
        _ => w.meta.config.base.clone(),
    };
    let rel = game.wrp.strip_prefix(work_drive).unwrap_or(&game.wrp).to_string_lossy().replace('/', "\\");
    w.meta.game_map = Some(GameMap { world: game.world.clone(), wrp: rel });
    w.meta.spawn = [w.meta.size_m() * 0.5; 2];
    lock_game_layers(&mut w);
    Ok(w)
}

/// Makes every layer that holds objects a layer of the game, and adds an empty one for the
/// objects one places.
pub fn lock_game_layers(w: &mut World) {
    let mut used = vec![false; w.object_layers.len()];
    for (_, o) in w.objects.iter() {
        if let Some(u) = used.get_mut(o.layer() as usize) {
            *u = true;
        }
    }
    for (l, used) in w.object_layers.iter_mut().zip(used) {
        if used || l.name == "Default" {
            l.game = true;
            l.editable = false;
            l.export = false;
            // The satellite image of the game already shows them.
            l.satellite = false;
        }
    }
    w.active_layer = w.add_object_layer("Server objects");
}

/// Text that was UTF-8 read as Latin-1 and written as UTF-8 again, as the unpacked configs of
/// the game have their Russian names (`Ð§ÐµÑ...` for `Чер...`), set right. `None` when it is not.
fn undo_double_utf8(s: &str) -> Option<String> {
    if s.is_ascii() || s.chars().any(|c| c as u32 > 0xFF) {
        return None;
    }
    String::from_utf8(s.chars().map(|c| c as u8).collect()).ok()
}

/// The `class Names` of a world's `config.cpp`, braces included.
fn names_block(text: &str) -> Option<&str> {
    let at = text.find("class Names")?;
    let open = at + text[at..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let end = open + i + 1;
                    return Some(&text[at..(end + text[end..].find(';').map_or(0, |s| s + 1)).min(text.len())]);
                }
            }
            _ => {}
        }
    }
    None
}

/// The objects the project adds to the game's world, as an Object Spawner file, and how many.
pub fn spawner_json(w: &World, classes: Option<&crate::mission::classes::ClassIndex>) -> Result<(String, usize)> {
    let objects: Vec<&crate::objects::Obj> = w.objects.iter().map(|(_, o)| o).filter(|o| w.object_exported(o)).collect();
    let json = crate::dayz_editor::write_dayz_objects(w, &objects, crate::dayz_editor::DayzObjectFormat::ObjectSpawnerJson, false, classes)?;
    Ok((json, objects.len()))
}

/// Puts the Object Spawner file into the mission and lists it in `cfggameplay.json`, which
/// the mission gets from the game when it has none.
pub fn add_spawner(m: &mut Mission, json: &str) -> Result<()> {
    m.put(SPAWNER_FILE, FileData::Json(JsonDoc::parse(json.as_bytes())?));
    if m.json("cfggameplay.json").is_none() {
        m.put("cfggameplay.json", FileData::Json(JsonDoc::new(crate::mission::templates::gameplay_json())));
    }
    let doc = m.json_mut("cfggameplay.json").context("cfggameplay.json")?;
    let worlds = doc.value.as_object_mut().context("cfggameplay.json is not a JSON object")?.entry("WorldsData").or_insert_with(|| serde_json::json!({}));
    let list = worlds.as_object_mut().context("WorldsData of cfggameplay.json is not a JSON object")?.entry("objectSpawnersArr").or_insert_with(|| serde_json::json!([]));
    let list = list.as_array_mut().context("objectSpawnersArr of cfggameplay.json is not a list")?;
    if !list.iter().any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(SPAWNER_FILE))) {
        list.push(SPAWNER_FILE.into());
    }
    m.touch("cfggameplay.json");
    Ok(())
}

/// The server mission of the game for a world, as DayZ or DayZServer has it.
pub fn game_mission(paths: &crate::build::ToolPaths, world: &str) -> Option<PathBuf> {
    let name = format!("dayzOffline.{world}");
    let server = paths.dayz.parent().map(|p| p.join("DayZServer").join("mpmissions"));
    [Some(paths.dayz.join("mpmissions")), server].into_iter().flatten().map(|d| d.join(&name)).find(|d| d.join("init.c").is_file())
}

/// Writes the test mission of a project on a game world: the project's own mission, or the
/// game's, with the objects of the project. Gives the mission folder and how many objects
/// it got.
pub fn write_mission(w: &World, paths: &crate::build::ToolPaths, classes: Option<&crate::mission::classes::ClassIndex>, job: &Job) -> Result<(PathBuf, usize)> {
    let game = w.meta.game_map.as_ref().context("The project is not on a world of the game")?;
    let mut m = match &w.mission {
        Some(m) => (**m).clone(),
        None => {
            let from = game_mission(paths, &game.world).with_context(|| format!("No mission dayzOffline.{} found in mpmissions of DayZ or DayZServer", game.world))?;
            job.log(format!("Mission template: {}", from.display()));
            Mission::load(&from)?
        }
    };
    let (json, count) = spawner_json(w, classes)?;
    add_spawner(&mut m, &json)?;
    let target = paths.dayz.join("mpmissions").join(format!("dayzOffline.{}", game.world));
    m.write(&target, false, false)?;
    Ok((target, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::Obj;
    use crate::world::WorldMeta;

    fn world() -> World {
        let mut w = World::new(WorldMeta::new("Game", 65, 4.0), 10.0);
        let m = w.objects.intern("dz\\plants\\tree\\t_a.p3d");
        w.objects.insert(Obj { x: 10.0, z: 10.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
        w.group_objects();
        w
    }

    #[test]
    fn the_game_objects_are_locked_and_stay_out_of_exports() {
        let mut w = world();
        lock_game_layers(&mut w);
        let (_, game) = w.objects.iter().next().unwrap();
        let game = *game;
        assert!(w.object_from_game(&game) && !w.object_exported(&game) && !w.object_interactive(&game));
        // What one places goes to the new layer and is exported.
        let m = w.objects.intern("dz\\rocks\\stone1.p3d");
        let mut mine = Obj { x: 20.0, z: 20.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 };
        mine.set_layer(w.target_layer());
        w.objects.insert(mine);
        assert!(w.object_exported(&mine) && w.object_interactive(&mine));
        // Turning export on for a game layer by hand still keeps its objects out.
        for l in &mut w.object_layers {
            l.export = true;
        }
        let (json, count) = spawner_json(&w, None).unwrap();
        assert_eq!(count, 1);
        assert!(json.contains("stone1") && !json.contains("t_a"), "{json}");
    }

    #[test]
    fn the_spawner_is_listed_once_in_cfggameplay() {
        let mut m = Mission::default();
        add_spawner(&mut m, r#"{"Objects": []}"#).unwrap();
        add_spawner(&mut m, r#"{"Objects": []}"#).unwrap();
        let list = m.json("cfggameplay.json").unwrap().get("WorldsData/objectSpawnersArr").unwrap().as_array().unwrap().clone();
        assert_eq!(list, vec![serde_json::json!(SPAWNER_FILE)]);
        assert!(m.json(SPAWNER_FILE).is_some());
        // A mission with its own spawners keeps them.
        let mut m = Mission::default();
        m.put("cfggameplay.json", FileData::Json(JsonDoc::parse(br#"{"WorldsData": {"objectSpawnersArr": ["mine.json"]}}"#).unwrap()));
        add_spawner(&mut m, r#"{"Objects": []}"#).unwrap();
        let list = m.json("cfggameplay.json").unwrap().get("WorldsData/objectSpawnersArr").unwrap().clone();
        assert_eq!(list, serde_json::json!(["mine.json", SPAWNER_FILE]));
    }

    #[test]
    fn named_places_are_read_from_the_world_config() {
        let text = "class CfgWorlds {\n class X {\n  class Names\n  {\n   class Settlement_A\n   {\n    name = \"Alpha\";\n    position[] = {10.5, 20};\n    type = \"Capital\";\n   };\n  };\n  other = 1;\n };\n};\n";
        let points = crate::keypoints::parse_hpp(names_block(text).unwrap());
        assert_eq!(points.len(), 1);
        assert_eq!((points[0].name.as_str(), points[0].text.as_str(), points[0].x, points[0].z), ("Settlement_A", "Alpha", 10.5, 20.0));
    }

    #[test]
    fn names_written_twice_as_utf8_are_set_right() {
        let twice: String = "Черногорск".bytes().map(|b| b as char).collect();
        assert_eq!(undo_double_utf8(&twice).as_deref(), Some("Черногорск"));
        assert_eq!(undo_double_utf8("Lukow"), None);
        assert_eq!(undo_double_utf8("Черногорск"), None);
        assert_eq!(undo_double_utf8("Łuków"), None);
    }

    #[test]
    fn titles_are_the_names_players_know() {
        assert_eq!(title("chernarusplus"), "Chernarus");
        assert_eq!(title("enoch"), "Livonia");
        assert_eq!(title("sakhal"), "Sakhal");
    }

    /// Opens the game's Livonia when the P: drive is mounted.
    #[test]
    fn a_game_world_opens_as_a_project() {
        let root = Path::new("P:/");
        let Some(game) = find(root).into_iter().find(|g| g.world == "enoch") else { return };
        let db = ModelDb::new(root);
        let job = Job::default();
        let w = open(&game, root, &db, &job).unwrap();
        let log = job.take_log();
        assert_eq!(w.meta.game_map.as_ref().map(|g| g.world.as_str()), Some("enoch"));
        assert!(w.objects.len() > 100_000);
        assert!(w.objects.iter().all(|(_, o)| w.object_from_game(o)));
        assert!(w.satellite.is_some(), "{log:#?}");
        assert!(w.keypoints.len() > 20);
        assert!(!w.object_layers[w.active_layer as usize].game);
    }
}
