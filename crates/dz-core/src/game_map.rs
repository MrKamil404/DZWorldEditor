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
//!   `CfgVehicles` class (see `dayz_editor`); it cannot hide anything of the map.
//!
//! The other way is the DayZ Editor Loader mod (with the Dabs Framework under it, both on the
//! server and, to hide things, on the players' game too). Read from its scripts:
//! * it reads every `.dze` file in `$mission:\EditorFiles` and its folders (five deep) when the
//!   mission starts, JSON or binary (see `dayz_editor`), leaving out objects marked `EditorOnly`;
//! * it places `EditorObjects` by their `Type`: a P3D path through `CreateStaticObjectUsingP3D`
//!   (any model, not only plants and rocks), anything else as a class;
//! * it hides each of `EditorHiddenObjects` (`Type`, `ModelName`, `Position`, `Flags`): the
//!   object found within 0.1 m of `Position` whose model (`GetShapeName`, in lower case with
//!   backslashes) is `ModelName`. `Position` is where the game has the object: the centre of
//!   its binarised model, as the matrix of the world gives it. Hidden objects go for the
//!   players through the framework's suppressed objects, so they need it too.
use crate::import::{find_surfaces_cfg, import_wrp, read_surfaces_cfg};
use crate::mission::classes::ClassIndex;
use crate::mission::json::JsonDoc;
use crate::mission::{FileData, Mission, TextDoc};
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::world::{BaseWorld, World};
use crate::Job;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The world of the game a project is laid on.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GameMap {
    /// The game's folder of the world, as in mission names: `chernarusplus`.
    pub world: String,
    /// The binarised world it was read from, on the work drive:
    /// `DZ\worlds\chernarusplus\world\ChernarusPlus.wrp`.
    pub wrp: String,
    /// How the server puts the objects of the project on the map.
    #[serde(default)]
    pub server: ServerObjects,
    /// The DayZ Editor file goes to the server in the binary form the DayZ Editor saves, not
    /// as JSON. The Loader reads both.
    #[serde(default)]
    pub dze_binary: bool,
    /// How the objects are split into files for the server.
    #[serde(default, skip_serializing_if = "FileSplit::is_one")]
    pub split: FileSplit,
    /// Most objects in a file when they are split into parts ([`FileSplit::Parts`]).
    #[serde(default = "default_part_size", skip_serializing_if = "is_default_part_size")]
    pub part_size: usize,
}

impl GameMap {
    pub fn new(world: &str, wrp: &str) -> GameMap {
        GameMap { world: world.into(), wrp: wrp.into(), server: ServerObjects::default(), dze_binary: false, split: FileSplit::One, part_size: DEFAULT_PART_SIZE }
    }
}

/// How the objects a project gives the server are split into files. Each file is a file of its
/// own way ([`ServerObjects`]): Object Spawner files are all listed in `cfggameplay.json`, and the
/// DayZ Editor Loader reads every `.dze` in `EditorFiles`. The names start with `dzwe_`: the files
/// of the mission so named are the project's, and Build takes away those it no longer writes.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum FileSplit {
    /// All in one file, `dzwe_objects`.
    #[default]
    One,
    /// A file for each layer, named after it: `dzwe_<layer>`.
    Layers,
    /// Parts of at most `part_size` objects: `dzwe_objects_01`, `dzwe_objects_02`...
    Parts,
}

impl FileSplit {
    fn is_one(&self) -> bool {
        *self == FileSplit::One
    }
}

/// Objects in a part when nothing else is chosen.
pub const DEFAULT_PART_SIZE: usize = 5000;

fn default_part_size() -> usize {
    DEFAULT_PART_SIZE
}

fn is_default_part_size(n: &usize) -> bool {
    *n == DEFAULT_PART_SIZE
}

/// How the server puts the objects of a project on a world of the game.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum ServerObjects {
    /// The game's own Object Spawner: `cfggameplay.json` lists a file of the mission. Needs no
    /// mod, but cannot hide objects of the game.
    #[default]
    ObjectSpawner,
    /// A DayZ Editor file (`.dze`) in the mission's `EditorFiles` folder, which the DayZ Editor
    /// Loader mod places on the server, hiding the objects of the game it lists.
    DayzEditor,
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
/// The DayZ Editor file the project writes into its mission, where the Loader looks.
pub const DZE_FILE: &str = "EditorFiles/dzwe_objects.dze";
/// The start of the names of the files with the objects of a project ([`FileSplit`]).
const PREFIX: &str = "dzwe_";
/// The name of the one file, and of the parts with a number after it.
const STEM: &str = "dzwe_objects";

/// The path in the mission of a file named `stem` of the way `server` places objects.
fn server_path(server: ServerObjects, stem: &str) -> String {
    match server {
        ServerObjects::ObjectSpawner => format!("{stem}.json"),
        ServerObjects::DayzEditor => format!("EditorFiles/{stem}.dze"),
    }
}

/// Whether the file `rel` of a mission is one of the files with the objects of a project, of
/// either way: `dzwe_*.json` in the mission folder or `EditorFiles/dzwe_*.dze`.
pub fn is_server_file(rel: &str) -> bool {
    let r = rel.replace('\\', "/").to_ascii_lowercase();
    match r.split_once('/') {
        None => r.starts_with(PREFIX) && r.ends_with(".json"),
        Some((dir, name)) => dir == "editorfiles" && !name.contains('/') && name.starts_with(PREFIX) && name.ends_with(".dze"),
    }
}

/// The name of a file for the layer `name`: `dzwe_` and its letters and digits, the rest `_`.
fn layer_stem(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        let c = if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' };
        if c != '_' || !out.ends_with('_') {
            out.push(c);
        }
    }
    let out = out.trim_matches('_');
    let out = if out.is_empty() { "layer" } else { out };
    // A layer read from such a file keeps its name.
    if out.starts_with(PREFIX) { out.to_string() } else { format!("{PREFIX}{out}") }
}

/// The files the objects the project places go into, as it is set to split them: each its name
/// (without folder and extension) and its objects. Never none: with nothing to place there is
/// still the one file, which a DayZ Editor file needs for the hidden objects of the game.
pub fn split_objects<'a>(w: &'a World) -> Vec<(String, Vec<&'a Obj>)> {
    let objects = placed(w);
    let (split, size) = w.meta.game_map.as_ref().map_or((FileSplit::One, DEFAULT_PART_SIZE), |g| (g.split, g.part_size.max(1)));
    let mut out: Vec<(String, Vec<&Obj>)> = Vec::new();
    match split {
        FileSplit::One => {}
        FileSplit::Layers => {
            let mut by_layer: Vec<Vec<&Obj>> = vec![Vec::new(); w.object_layers.len()];
            for o in &objects {
                if let Some(v) = by_layer.get_mut(o.layer() as usize) {
                    v.push(o);
                }
            }
            let mut used = HashSet::new();
            for (l, list) in w.object_layers.iter().zip(by_layer).filter(|(_, v)| !v.is_empty()) {
                let base = layer_stem(&l.name);
                let mut stem = base.clone();
                let mut n = 2;
                while !used.insert(stem.clone()) {
                    stem = format!("{base}_{n}");
                    n += 1;
                }
                out.push((stem, list));
            }
        }
        FileSplit::Parts if objects.len() > size => {
            let count = objects.len().div_ceil(size);
            let width = count.to_string().len().max(2);
            for (i, part) in objects.chunks(size).enumerate() {
                out.push((format!("{STEM}_{:0width$}", i + 1), part.to_vec()));
            }
        }
        FileSplit::Parts => {}
    }
    if out.is_empty() {
        out.push((STEM.to_string(), objects));
    }
    out
}

/// How many files Build gives the server for `placed` objects in `layers` layers.
pub fn file_count(w: &World, layers: usize, placed: usize) -> usize {
    match w.meta.game_map.as_ref().map(|g| (g.split, g.part_size.max(1))) {
        Some((FileSplit::Layers, _)) => layers.max(1),
        Some((FileSplit::Parts, size)) => placed.div_ceil(size).max(1),
        _ => 1,
    }
}
/// The layer of the objects of the game the server hides.
pub const HIDDEN_LAYER: &str = "Hidden objects of the game";
/// The layer a new project on a world of the game starts with, for what one adds. It is a layer
/// like any other: every layer marked for export goes to the server, not this one alone.
pub const FIRST_LAYER: &str = "My objects";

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
        let text = String::from_utf8_lossy(&text);
        let mut points = names_block(&text).map(crate::keypoints::parse_hpp).unwrap_or_default();
        for p in &mut points {
            if let Some(fixed) = undo_double_utf8(&p.text) {
                p.text = fixed;
            }
        }
        job.log(format!("{}: {} named places", config.display(), points.len()));
        crate::keypoints::merge(&mut w, points);
        if let Some(block) = named_block(&text, "class Holes") {
            let (cols, rows) = (w.height.cols as u32, w.height.rows as u32);
            w.holes = crate::holes::parse(block).into_iter().filter(|t| t[0] < cols && t[1] < rows).collect();
            if !w.holes.is_empty() {
                w.holes_rev += 1;
                job.log(format!("{}: {} terrain holes", config.display(), w.holes.len()));
            }
        }
    }
    let title = game.title();
    let stem = game.wrp.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| game.world.clone());
    w.meta.name = title.clone();
    // The id names the project's own folder on the work drive and its mod (`@DZWE_ChernarusPlus`,
    // with the snow on buildings), which must not look like the game's map itself.
    w.meta.map_id = format!("DZWE_{stem}");
    w.meta.config.base = match game.world.as_str() {
        "chernarusplus" => BaseWorld::ChernarusPlus,
        "enoch" => BaseWorld::Enoch,
        "sakhal" => BaseWorld::sakhal(),
        "nasdara" => BaseWorld::nasdara(),
        _ => w.meta.config.base.clone(),
    };
    let rel = game.wrp.strip_prefix(work_drive).unwrap_or(&game.wrp).to_string_lossy().replace('/', "\\");
    w.meta.game_map = Some(GameMap::new(&game.world, &rel));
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
    w.active_layer = w.add_object_layer(FIRST_LAYER);
}

/// Text that was UTF-8 read as Latin-1 and written as UTF-8 again, as the unpacked configs of
/// the game have their Russian names (`Ð§ÐµÑ...` for `Чер...`), set right. `None` when it is not.
fn undo_double_utf8(s: &str) -> Option<String> {
    if s.is_ascii() || s.chars().any(|c| c as u32 > 0xFF) {
        return None;
    }
    String::from_utf8(s.chars().map(|c| c as u8).collect()).ok()
}

/// A `class <Name> { ... };` block of a `config.cpp`, braces included.
fn named_block<'a>(text: &'a str, header: &str) -> Option<&'a str> {
    let at = text.find(header)?;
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

/// The `class Names` of a world's `config.cpp`, braces included.
fn names_block(text: &str) -> Option<&str> {
    named_block(text, "class Names")
}

/// Reads the `CfgPatches` addon name and the `CfgWorlds` world class name from a world's
/// `config.cpp`.
fn world_patch_and_class(text: &str) -> (Option<String>, Option<String>) {
    let ident = |s: &str| -> Option<String> {
        let s = s.trim_start();
        let end = s.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(s.len());
        (end > 0).then(|| s[..end].to_string())
    };
    let patch = named_block(text, "class CfgPatches").and_then(|b| {
        let open = b.find('{')?;
        let after = b[open + 1..].find("class ")?;
        ident(&b[open + 1 + after + 6..])
    });
    let world_class = named_block(text, "class CfgWorlds").and_then(|b| {
        let open = b.find('{')?;
        let body = &b[open + 1..];
        let mut depth = 1usize;
        let mut i = 0;
        let bytes = body.as_bytes();
        while i < bytes.len() && depth > 0 {
            if depth == 1 && body[i..].starts_with("class ") {
                if let Some(name) = ident(&body[i + 6..]) {
                    let rest = &body[i + 6 + name.len()..];
                    let next = rest.find(['{', ';']).map(|k| rest.as_bytes()[k]);
                    if next == Some(b'{') && !name.eq_ignore_ascii_case("DefaultWorld") && !name.eq_ignore_ascii_case("CAWorld") {
                        return Some(name);
                    }
                }
            }
            match bytes[i] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        None
    });
    (patch, world_class)
}

/// Reads the vanilla `class Holes` from the game world's `config.cpp`, clipped to `w.height`.
fn vanilla_holes(text: &str, w: &World) -> crate::holes::Holes {
    let Some(block) = named_block(text, "class Holes") else { return Default::default() };
    let (cols, rows) = (w.height.cols as u32, w.height.rows as u32);
    crate::holes::parse(block).into_iter().filter(|t| t[0] < cols && t[1] < rows).collect()
}

/// Writes `P:\<map id>\generated_holes\config.cpp` when the project's holes differ from the game
/// world's own `class Holes`, or removes the folder when they match. Returns whether a holes
/// mod folder was written.
pub fn write_holes(w: &World, work_drive: &Path) -> Result<bool> {
    let Some(game) = &w.meta.game_map else { return Ok(false) };
    let folder = work_drive.join(&w.meta.map_id).join(crate::holes::FOLDER);
    let config = work_drive.join(&game.wrp).with_file_name("config.cpp");
    let text = std::fs::read(&config).ok().map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    if w.holes == vanilla_holes(&text, w) {
        if folder.exists() {
            let _ = std::fs::remove_dir_all(&folder);
        }
        return Ok(false);
    }
    let (patch, world_class) = world_patch_and_class(&text);
    let patch = patch.unwrap_or_else(|| w.meta.config.base.addon().to_string());
    let world_class = world_class.unwrap_or_else(|| w.meta.config.base.class().to_string());
    let holes_block = if w.holes.is_empty() { String::new() } else { crate::holes::class_text(&w.holes, "\t\t") };
    let id = &w.meta.map_id;
    let out = format!(
        "class CfgPatches\n{{\n\tclass {id}_holes\n\t{{\n\t\tunits[]={{}};\n\t\tweapons[]={{}};\n\t\trequiredVersion=0.1;\n\t\trequiredAddons[]={{\"{patch}\"}};\n\t}};\n}};\nclass CfgWorlds\n{{\n\tclass CAWorld;\n\tclass {world_class}: CAWorld\n\t{{\n\t\tdelete Holes;\n{holes_block}\t}};\n}};\n"
    );
    std::fs::create_dir_all(&folder)?;
    crate::fsutil::atomic_write(&folder.join("config.cpp"), out.as_bytes())?;
    Ok(true)
}

/// The objects the project places on the game's world.
/// What a project on a world of the game gives the server at Build.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerSummary {
    /// The layers whose objects are placed, with how many each has.
    pub layers: Vec<(u16, usize)>,
    /// Objects placed: all of `layers`.
    pub placed: usize,
    /// Objects of the game hidden: the layer of hidden ones and what generators took away.
    pub hidden: usize,
}

/// What the server gets, from the number of objects in each layer
/// (`ObjectStore::layer_counts`): the objects of every layer marked for export ([`placed`]),
/// and the objects of the game hidden ([`hidden_objects`]).
pub fn server_summary(w: &World, counts: &[usize]) -> ServerSummary {
    let mut s = ServerSummary::default();
    for (i, l) in w.object_layers.iter().enumerate().filter(|(_, l)| !l.deleted) {
        let n = counts.get(i).copied().unwrap_or(0);
        if l.exported() && n > 0 {
            s.layers.push((i as u16, n));
            s.placed += n;
        } else if l.game && l.hidden {
            s.hidden += n;
        }
    }
    s.hidden += w.generators.iter().flat_map(|g| &g.removed).filter(|r| w.object_from_game(&r.object(0))).count();
    s
}

fn placed(w: &World) -> Vec<&Obj> {
    w.objects.iter().map(|(_, o)| o).filter(|o| w.object_exported(o)).collect()
}

/// The objects the project adds to the game's world, as an Object Spawner file, and how many.
pub fn spawner_json(w: &World, db: &ModelDb, classes: Option<&ClassIndex>) -> Result<(String, usize)> {
    let objects = placed(w);
    let json = crate::dayz_editor::write_dayz_objects(w, db, &objects, crate::dayz_editor::DayzObjectFormat::ObjectSpawnerJson, false, classes)?;
    Ok((json, objects.len()))
}

/// The layer of the objects of the game that the server hides; made when there is none. It is
/// shut, so they are out of sight; shown, they can be put back.
pub fn hidden_layer(w: &mut World) -> u16 {
    if let Some(i) = w.object_layers.iter().position(|l| l.game && l.hidden && !l.deleted) {
        return i as u16;
    }
    let i = w.add_object_layer(HIDDEN_LAYER);
    let l = &mut w.object_layers[i as usize];
    (l.game, l.hidden, l.editable, l.export, l.satellite, l.visible) = (true, true, false, false, false, false);
    i
}

/// Hides objects of the game on the server (`hide`), or shows them again: they go to the layer
/// of hidden ones, or back to a layer of the game that holds the same model. Other objects are
/// left as they are. Gives the changes for undo, as (id, before, after).
pub fn set_hidden(w: &mut World, ids: &[u32], hide: bool) -> Vec<(u32, Option<Obj>, Option<Obj>)> {
    let picked: Vec<(u32, Obj)> = ids.iter().filter_map(|&id| Some((id, *w.objects.get(id)?))).filter(|(_, o)| w.object_layer(o).is_some_and(|l| l.game && l.hidden != hide && !l.deleted)).collect();
    if picked.is_empty() {
        return Vec::new();
    }
    let open = |l: &crate::world::ObjectLayer| l.game && !l.hidden && !l.deleted;
    let fallback = w.object_layers.iter().position(open).unwrap_or(0) as u16;
    let target = hide.then(|| hidden_layer(w));
    let mut homes: HashMap<u32, u16> = HashMap::new();
    if !hide {
        let models: HashSet<u32> = picked.iter().map(|(_, o)| o.model).collect();
        for (_, o) in w.objects.iter() {
            if models.contains(&o.model) && !homes.contains_key(&o.model) && w.object_layer(o).is_some_and(open) {
                homes.insert(o.model, o.layer());
            }
        }
    }
    let mut change = Vec::with_capacity(picked.len());
    for (id, o) in picked {
        let mut n = o;
        n.set_layer(target.unwrap_or_else(|| homes.get(&o.model).copied().unwrap_or(fallback)));
        w.objects.update(id, n);
        change.push((id, Some(o), Some(n)));
    }
    change
}

/// Hides the objects of the game a DayZ Editor file lists as hidden (`EditorHiddenObjects`):
/// the one of the same model nearest to each place, within half a metre. Gives the changes
/// for undo and how many of the list were not found.
pub fn hide_listed(w: &mut World, db: &ModelDb, list: &[crate::dayz_editor::HiddenObject]) -> (Vec<(u32, Option<Obj>, Option<Obj>)>, usize) {
    const REACH: f32 = 0.5;
    let mut ids = Vec::new();
    let mut missing = 0;
    for h in list {
        let model = crate::objects::ObjectStore::normalize_path(&h.model);
        let mut best: Option<(f32, u32)> = None;
        let (x, z) = (h.position[0], h.position[2]);
        // The origin of a model can lie well away from its centre.
        w.objects.for_each_in(x - 60.0, z - 60.0, x + 60.0, z + 60.0, |id, o| {
            let path = w.objects.model_path(o);
            if !w.object_from_game(o) || (!model.is_empty() && !path.eq_ignore_ascii_case(&model)) {
                return;
            }
            let p = game_position(w, db, path, o);
            let d = (0..3).map(|k| (p[k] - h.position[k]).powi(2)).sum::<f32>().sqrt();
            if d <= REACH && best.is_none_or(|b| d < b.0) {
                best = Some((d, id));
            }
        });
        match best {
            Some((_, id)) => ids.push(id),
            None => missing += 1,
        }
    }
    (set_hidden(w, &ids, true), missing)
}

/// Where the game has an object: the centre of its model, above the sea, as the game's world
/// and the DayZ Editor give it.
fn game_position(w: &World, db: &ModelDb, model: &str, o: &Obj) -> [f32; 3] {
    let y = crate::objects::ObjectStore::origin_y(o, &w.height) - w.meta.sea_level;
    let m = crate::export::object_matrix(o, db.get(model).center, y);
    [m[9], m[10], m[11]]
}

/// The objects of the game the server hides: those in the layer of hidden ones, and those
/// generators that remove objects took away.
pub fn hidden_objects(w: &World, db: &ModelDb, classes: Option<&ClassIndex>) -> Vec<crate::dayz_editor::HiddenObject> {
    let mut objects: Vec<(String, Obj)> = w.objects.iter().filter(|(_, o)| w.object_layer(o).is_some_and(|l| l.game && l.hidden)).map(|(_, o)| (w.objects.model_path(o).to_string(), *o)).collect();
    for g in &w.generators {
        objects.extend(g.removed.iter().map(|r| (r.model.clone(), r.object(0))).filter(|(_, o)| w.object_from_game(o)));
    }
    objects
        .into_iter()
        .map(|(model, o)| crate::dayz_editor::HiddenObject {
            kind: classes.and_then(|c| c.classes_for_model(&model, false).into_iter().next()).unwrap_or_default(),
            position: game_position(w, db, &model, &o),
            model,
        })
        .collect()
}

/// What a project on a world of the game gives the server.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerFiles {
    /// The files of the mission with them, as paths in it.
    pub files: Vec<String>,
    /// Objects placed.
    pub placed: usize,
    /// Objects of the game hidden.
    pub hidden: usize,
    /// Objects of the game meant to be hidden, which the Object Spawner cannot hide.
    pub not_hidden: usize,
}

/// Puts the objects of the project into the mission as the server is set to place them (see
/// [`ServerObjects`] and [`FileSplit`]), and takes out the files of the project it no longer
/// writes: those of the other way, or of another split.
pub fn add_server_objects(m: &mut Mission, w: &World, db: &ModelDb, classes: Option<&ClassIndex>) -> Result<ServerFiles> {
    let hidden = hidden_objects(w, db, classes);
    let server = w.meta.game_map.as_ref().map(|g| g.server).unwrap_or_default();
    let binary = w.meta.game_map.as_ref().is_some_and(|g| g.dze_binary);
    let mut out = ServerFiles { files: Vec::new(), placed: 0, hidden: 0, not_hidden: 0 };
    for (i, (stem, objects)) in split_objects(w).into_iter().enumerate() {
        let rel = server_path(server, &stem);
        match server {
            ServerObjects::ObjectSpawner => {
                let json = crate::dayz_editor::write_dayz_objects(w, db, &objects, crate::dayz_editor::DayzObjectFormat::ObjectSpawnerJson, false, classes)?;
                m.put(&rel, FileData::Json(JsonDoc::parse(json.as_bytes())?));
            }
            ServerObjects::DayzEditor => {
                // The objects of the game to hide go with the first file.
                let hide: &[crate::dayz_editor::HiddenObject] = if i == 0 { &hidden } else { &[] };
                let bytes = crate::dayz_editor::write_dze(w, db, &objects, hide, false, binary, classes)?;
                let data = if binary { FileData::Bytes(bytes) } else { FileData::Text(TextDoc { text: String::from_utf8(bytes)?, crlf: false, bom: false }) };
                m.put(&rel, data);
            }
        }
        out.placed += objects.len();
        out.files.push(rel);
    }
    match server {
        ServerObjects::ObjectSpawner => out.not_hidden = hidden.len(),
        ServerObjects::DayzEditor => out.hidden = hidden.len(),
    }
    let stale: Vec<String> = m.files.keys().filter(|k| is_server_file(k) && !out.files.iter().any(|f| f.eq_ignore_ascii_case(k))).cloned().collect();
    for k in stale {
        m.remove(&k);
    }
    let listed: Vec<String> = if server == ServerObjects::ObjectSpawner { out.files.clone() } else { Vec::new() };
    list_spawners(m, &listed)?;
    Ok(out)
}

/// Lists the project's Object Spawner files `files` in `objectSpawnersArr` of `cfggameplay.json`
/// and takes the project's others off it; the mission gets `cfggameplay.json` from the game
/// when it has none and there are files to list. Gives whether the list changed.
fn list_spawners(m: &mut Mission, files: &[String]) -> Result<bool> {
    let ours = |v: &serde_json::Value| v.as_str().is_some_and(is_server_file);
    let wanted = |v: &serde_json::Value| v.as_str().is_some_and(|s| files.iter().any(|f| f.eq_ignore_ascii_case(s)));
    let mut changed = m.json_mut("cfggameplay.json").and_then(|d| d.value.pointer_mut("/WorldsData/objectSpawnersArr")).and_then(|v| v.as_array_mut()).is_some_and(|list| {
        let n = list.len();
        list.retain(|v| !ours(v) || wanted(v));
        list.len() != n
    });
    if !files.is_empty() {
        if m.json("cfggameplay.json").is_none() {
            m.put("cfggameplay.json", FileData::Json(JsonDoc::new(crate::mission::templates::gameplay_json())));
        }
        let doc = m.json_mut("cfggameplay.json").context("cfggameplay.json")?;
        let worlds = doc.value.as_object_mut().context("cfggameplay.json is not a JSON object")?.entry("WorldsData").or_insert_with(|| serde_json::json!({}));
        let list = worlds.as_object_mut().context("WorldsData of cfggameplay.json is not a JSON object")?.entry("objectSpawnersArr").or_insert_with(|| serde_json::json!([]));
        let list = list.as_array_mut().context("objectSpawnersArr of cfggameplay.json is not a list")?;
        for f in files {
            if !list.iter().any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(f))) {
                list.push(f.as_str().into());
                changed = true;
            }
        }
    }
    if changed {
        m.touch("cfggameplay.json");
    }
    Ok(changed)
}

/// The mods the DayZ Editor Loader needs, found among the mods of DayZ (`!Workshop` and the
/// `@` folders of the game): the Loader and the Dabs Framework it is built on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoaderMods {
    pub loader: Option<PathBuf>,
    pub framework: Option<PathBuf>,
}

impl LoaderMods {
    pub fn find(dayz: &Path) -> LoaderMods {
        let mut out = LoaderMods::default();
        let folders = [dayz.join("!Workshop"), dayz.to_path_buf()];
        for d in folders.iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten() {
            let path = d.path();
            let folder = d.file_name().to_string_lossy().to_string();
            if !folder.starts_with('@') || !path.join("addons").is_dir() && !path.join("Addons").is_dir() {
                continue;
            }
            let meta = std::fs::read_to_string(path.join("meta.cpp")).unwrap_or_default();
            let name = meta.lines().find_map(|l| l.trim().strip_prefix("name")?.trim_start().strip_prefix('=')).map(|v| v.trim().trim_end_matches(';').trim_matches('"').to_string()).unwrap_or_default();
            let key = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
            let names = [key(&folder), key(&name)];
            if out.loader.is_none() && names.iter().any(|n| n.contains("editorloader")) {
                out.loader = Some(path);
            } else if out.framework.is_none() && names.iter().any(|n| n.contains("dabsframework") || n == "df") {
                out.framework = Some(path);
            }
        }
        out
    }
    /// Both are there: as `-mod` paths, the framework first.
    pub fn mods(&self) -> Option<String> {
        Some(format!("{};{}", self.framework.as_ref()?.display(), self.loader.as_ref()?.display()))
    }
}

/// Puts the Object Spawner file into the mission and lists it in `cfggameplay.json`, which
/// the mission gets from the game when it has none.
pub fn add_spawner(m: &mut Mission, json: &str) -> Result<()> {
    m.put(SPAWNER_FILE, FileData::Json(JsonDoc::parse(json.as_bytes())?));
    let mut listed: Vec<String> = m.json("cfggameplay.json").and_then(|d| d.value.pointer("/WorldsData/objectSpawnersArr")).and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|v| v.as_str()).filter(|s| is_server_file(s)).map(str::to_string).collect()).unwrap_or_default();
    listed.push(SPAWNER_FILE.into());
    list_spawners(m, &listed)?;
    Ok(())
}

/// The server mission of the game for a world, as DayZ or DayZServer has it.
pub fn game_mission(paths: &crate::build::ToolPaths, world: &str) -> Option<PathBuf> {
    let name = format!("dayzOffline.{world}");
    let server = paths.dayz.parent().map(|p| p.join("DayZServer").join("mpmissions"));
    [Some(paths.dayz.join("mpmissions")), server].into_iter().flatten().map(|d| d.join(&name)).find(|d| d.join("init.c").is_file())
}

/// Takes the files with the objects of the project from `from`, a copy of the project's mission
/// they were put into ([`add_server_objects`]), into the project's mission `to`: what changed,
/// came or went ([`is_server_file`]). Of `cfggameplay.json` only the listing of the Object
/// Spawner files is taken, so what was changed in it meanwhile stays. Gives the files that
/// changed, to be saved ([`Mission::write_files`]).
pub fn copy_server_files(from: &Mission, to: &mut Mission) -> Result<Vec<String>> {
    let mut names: Vec<String> = from.files.keys().chain(to.files.keys()).filter(|k| is_server_file(k)).cloned().collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    let mut changed = Vec::new();
    for rel in names {
        match (from.file(&rel), to.file(&rel)) {
            // Read back from the project, a file is in another form than when made.
            (Some(f), Some(t)) if f.data == t.data || f.bytes().ok() == t.bytes().ok() => continue,
            (Some(f), _) => to.put(&rel, f.data.clone()),
            (None, Some(_)) => drop(to.remove(&rel)),
            (None, None) => continue,
        }
        changed.push(rel);
    }
    let listed: Vec<String> = from.json("cfggameplay.json").and_then(|d| d.value.pointer("/WorldsData/objectSpawnersArr")).and_then(|v| v.as_array()).map(|l| l.iter().filter_map(|v| v.as_str()).filter(|s| is_server_file(s)).map(str::to_string).collect()).unwrap_or_default();
    if list_spawners(to, &listed)? {
        changed.push("cfggameplay.json".into());
    }
    Ok(changed)
}

/// Takes away the files with the objects of a project in the mission folder `dir` that are not
/// among `keep` ([`is_server_file`]): those of an earlier Build of another way or split.
pub fn remove_stale_files(dir: &Path, keep: &[String]) -> Result<()> {
    let kept = |rel: &str| keep.iter().any(|k| k.eq_ignore_ascii_case(rel));
    for (sub, prefix) in [(dir.to_path_buf(), ""), (dir.join("EditorFiles"), "EditorFiles/")] {
        for e in std::fs::read_dir(&sub).into_iter().flatten().flatten() {
            let rel = format!("{prefix}{}", e.file_name().to_string_lossy());
            if e.path().is_file() && is_server_file(&rel) && !kept(&rel) {
                std::fs::remove_file(e.path()).with_context(|| e.path().display().to_string())?;
            }
        }
    }
    Ok(())
}

/// The mission of a project on a game world with the objects of the project, as the server gets
/// it: the project's own mission, or the game's when the project has none.
fn mission_with_objects(w: &World, paths: &crate::build::ToolPaths, db: &ModelDb, classes: Option<&ClassIndex>, job: &Job) -> Result<(Mission, ServerFiles)> {
    let game = w.meta.game_map.as_ref().context("The project is not on a world of the game")?;
    let mut m = match &w.mission {
        Some(m) => (**m).clone(),
        None => {
            let from = game_mission(paths, &game.world).with_context(|| format!("No mission dayzOffline.{} found in mpmissions of DayZ or DayZServer", game.world))?;
            job.log(format!("Mission template: {}", from.display()));
            Mission::load(&from)?
        }
    };
    let files = add_server_objects(&mut m, w, db, classes)?;
    Ok((m, files))
}

/// Writes the test mission of a project on a game world: the project's own mission, or the
/// game's, with the objects of the project. Gives the mission folder, what it got and the
/// mission itself, whose files with the objects go into the project's mission too
/// ([`copy_server_files`]).
pub fn write_mission(w: &World, paths: &crate::build::ToolPaths, db: &ModelDb, classes: Option<&ClassIndex>, job: &Job) -> Result<(PathBuf, ServerFiles, Mission)> {
    let game = w.meta.game_map.as_ref().context("The project is not on a world of the game")?;
    let (mut m, files) = mission_with_objects(w, paths, db, classes, job)?;
    let target = paths.dayz.join("mpmissions").join(format!("dayzOffline.{}", game.world));
    m.write(&target, false, false)?;
    // The files of another way or split, from an earlier build, go.
    remove_stale_files(&target, &files.files)?;
    Ok((target, files, m))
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
        // The map groups of the mission and the generators still see them.
        assert!(w.object_in_world(&game));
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
        let (json, count) = spawner_json(&w, &ModelDb::new(std::env::temp_dir().join("dzwe-no-models")), None).unwrap();
        assert_eq!(count, 1);
        assert!(json.contains("stone1") && !json.contains("t_a"), "{json}");
    }

    #[test]
    fn the_summary_counts_what_build_gives_the_server() {
        let mut w = world();
        lock_game_layers(&mut w);
        let db = ModelDb::new(std::env::temp_dir().join("dzwe-no-models"));
        let first = w.target_layer();
        assert_eq!(w.object_layers[first as usize].name, FIRST_LAYER);
        let stone = w.objects.intern(r"dz\rocks\stone1.p3d");
        let put = |w: &mut World, layer: u16, x: f32| {
            let mut o = Obj { x, z: 20.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: stone, flags: 0 };
            o.set_layer(layer);
            w.objects.insert(o);
        };
        put(&mut w, first, 20.0);
        // An imported layer goes to the server too; one left out of the export does not.
        let imported = w.add_object_layer("base");
        put(&mut w, imported, 21.0);
        put(&mut w, imported, 22.0);
        let kept = w.add_object_layer("ideas");
        w.object_layers[kept as usize].export = false;
        put(&mut w, kept, 23.0);
        let tree = w.objects.iter().find(|(_, o)| w.object_from_game(o)).map(|(i, _)| i).unwrap();
        set_hidden(&mut w, &[tree], true);

        let s = server_summary(&w, &w.objects.layer_counts(w.object_layers.len()));
        assert_eq!(s.layers, [(first, 1), (imported, 2)]);
        assert_eq!((s.placed, s.hidden), (placed(&w).len(), hidden_objects(&w, &db, None).len()));
        assert_eq!((s.placed, s.hidden), (3, 1));
    }

    /// A world of the game with objects of the project in two layers: 3 and 2.
    fn layered() -> World {
        let mut w = world();
        w.meta.game_map = Some(GameMap::new("enoch", ""));
        let stone = w.objects.intern(r"dz\rocks\stone1.p3d");
        for (name, n) in [("dzwe_objects_czesc01", 3), ("Moje obiekty!", 2)] {
            let l = w.add_object_layer(name);
            for k in 0..n {
                let mut o = Obj { x: 20.0 + k as f32, z: 20.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: stone, flags: 0 };
                o.set_layer(l);
                w.objects.insert(o);
            }
        }
        w
    }

    #[test]
    fn the_objects_are_split_into_files_by_layer_or_in_parts() {
        let mut w = layered();
        let names = |w: &World| split_objects(w).into_iter().map(|(n, o)| (n, o.len())).collect::<Vec<_>>();
        // One file, the tree of the first layer too.
        assert_eq!(names(&w), [("dzwe_objects".to_string(), 6)]);
        // By layer: a layer read from a file of the project keeps its name.
        w.meta.game_map.as_mut().unwrap().split = FileSplit::Layers;
        assert_eq!(names(&w), [("dzwe_trees_and_bushes".to_string(), 1), ("dzwe_objects_czesc01".into(), 3), ("dzwe_moje_obiekty".into(), 2)]);
        // Two layers with one name get a number.
        let again = w.add_object_layer("Moje obiekty?");
        let mut o = *w.objects.iter().last().unwrap().1;
        o.set_layer(again);
        w.objects.insert(o);
        assert_eq!(names(&w).last().unwrap(), &("dzwe_moje_obiekty_2".to_string(), 1));
        // In parts.
        let g = w.meta.game_map.as_mut().unwrap();
        (g.split, g.part_size) = (FileSplit::Parts, 3);
        assert_eq!(names(&w), [("dzwe_objects_01".to_string(), 3), ("dzwe_objects_02".into(), 3), ("dzwe_objects_03".into(), 1)]);
        assert_eq!(file_count(&w, 4, 7), 3);
        // Few enough for one part: the one file.
        w.meta.game_map.as_mut().unwrap().part_size = 100;
        assert_eq!(names(&w), [("dzwe_objects".to_string(), 7)]);
        // Nothing to place: still the one file.
        let mut empty = world();
        empty.object_layers.iter_mut().for_each(|l| l.export = false);
        empty.meta.game_map = Some(GameMap { split: FileSplit::Layers, ..GameMap::new("enoch", "") });
        assert_eq!(names(&empty), [("dzwe_objects".to_string(), 0)]);
    }

    #[test]
    fn the_files_of_another_split_go_and_all_are_listed() {
        let mut w = layered();
        let db = ModelDb::new(std::env::temp_dir().join("dzwe-no-models"));
        let mut m = Mission::default();
        m.put("cfggameplay.json", FileData::Json(JsonDoc::parse(br#"{"WorldsData": {"objectSpawnersArr": ["mine.json"]}}"#).unwrap()));
        m.put("mine.json", FileData::Json(JsonDoc::parse(br#"{"Objects": []}"#).unwrap()));
        add_server_objects(&mut m, &w, &db, None).unwrap();
        let listed = |m: &Mission| m.json("cfggameplay.json").unwrap().value["WorldsData"]["objectSpawnersArr"].clone();
        assert_eq!(listed(&m), serde_json::json!(["mine.json", SPAWNER_FILE]));
        w.meta.game_map.as_mut().unwrap().split = FileSplit::Layers;
        let files = add_server_objects(&mut m, &w, &db, None).unwrap();
        assert_eq!(files.files, ["dzwe_trees_and_bushes.json", "dzwe_objects_czesc01.json", "dzwe_moje_obiekty.json"]);
        assert_eq!(files.placed, 6);
        assert!(m.file(SPAWNER_FILE).is_none() && m.file("mine.json").is_some());
        assert_eq!(listed(&m), serde_json::json!(["mine.json", "dzwe_trees_and_bushes.json", "dzwe_objects_czesc01.json", "dzwe_moje_obiekty.json"]));
        // The DayZ Editor way: .dze files, none listed, the spawner files go.
        w.meta.game_map.as_mut().unwrap().server = ServerObjects::DayzEditor;
        let files = add_server_objects(&mut m, &w, &db, None).unwrap();
        assert_eq!(files.files[0], "EditorFiles/dzwe_trees_and_bushes.dze");
        assert!(m.files.keys().filter(|k| is_server_file(k)).all(|k| k.ends_with(".dze")));
        assert_eq!(listed(&m), serde_json::json!(["mine.json"]));
        // In a mission folder, the files of an earlier Build that are not written go; others stay.
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("EditorFiles")).unwrap();
        for f in ["dzwe_objects.json", "mine.json", "EditorFiles/dzwe_objects.dze", "EditorFiles/dzwe_trees_and_bushes.dze", "EditorFiles/theirs.dze"] {
            std::fs::write(dir.path().join(f), b"{}").unwrap();
        }
        remove_stale_files(dir.path(), &files.files).unwrap();
        let left: Vec<bool> = ["dzwe_objects.json", "mine.json", "EditorFiles/dzwe_objects.dze", "EditorFiles/dzwe_trees_and_bushes.dze", "EditorFiles/theirs.dze"].iter().map(|f| dir.path().join(f).exists()).collect();
        assert_eq!(left, [false, true, false, true, true]);
    }

    #[test]
    fn the_split_is_a_field_older_versions_skip() {
        let old: GameMap = serde_json::from_str(r#"{"world": "enoch", "wrp": "x", "server": "DayzEditor"}"#).unwrap();
        assert_eq!((old.split, old.part_size), (FileSplit::One, DEFAULT_PART_SIZE));
        // As before, nothing new is written; a split is written beside the old fields.
        let text = serde_json::to_string(&old).unwrap();
        assert!(!text.contains("split") && !text.contains("part_size"), "{text}");
        let parts = serde_json::to_value(GameMap { split: FileSplit::Parts, part_size: 2000, ..old }).unwrap();
        assert_eq!((parts["split"].clone(), parts["part_size"].clone()), ("Parts".into(), 2000.into()));
        assert!(is_server_file("dzwe_objects_01.json") && is_server_file(r"EditorFiles\dzwe_a.dze"));
        assert!(!is_server_file("mine.json") && !is_server_file("db/dzwe_a.json") && !is_server_file("EditorFiles/a.dze"));
    }

    #[test]
    fn the_files_with_the_objects_are_kept_in_the_project_mission() {
        let mut w = world();
        let db = ModelDb::new(std::env::temp_dir().join("dzwe-no-models"));
        w.meta.game_map = Some(GameMap { server: ServerObjects::ObjectSpawner, ..GameMap::new("enoch", "") });
        let dir = std::env::temp_dir().join(format!("dzwe-project-mission-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cfggameplay.json"), br#"{"version": 1, "WorldsData": {"objectSpawnersArr": ["mine.json"]}}"#).unwrap();
        let mut project = Mission::load(&dir).unwrap();

        // Build puts the objects into a copy; meanwhile the project's cfggameplay.json changes.
        let mut built = project.clone();
        add_server_objects(&mut built, &w, &db, None).unwrap();
        project.json_mut("cfggameplay.json").unwrap().value["version"] = 2.into();
        let changed = copy_server_files(&built, &mut project).unwrap();
        assert_eq!(changed, [SPAWNER_FILE, "cfggameplay.json"]);
        let gameplay = &project.json("cfggameplay.json").unwrap().value;
        assert_eq!((gameplay["version"].clone(), gameplay["WorldsData"]["objectSpawnersArr"].clone()), (2.into(), serde_json::json!(["mine.json", SPAWNER_FILE])));
        project.write_files(&dir, &[SPAWNER_FILE, DZE_FILE, "cfggameplay.json"]).unwrap();
        assert!(dir.join(SPAWNER_FILE).is_file() && !project.is_dirty());
        // A second build with nothing new changes nothing.
        assert!(copy_server_files(&built, &mut project).unwrap().is_empty());

        // The DayZ Editor way: the .dze comes, the spawner file goes from the list and the folder.
        w.meta.game_map.as_mut().unwrap().server = ServerObjects::DayzEditor;
        let mut built = project.clone();
        add_server_objects(&mut built, &w, &db, None).unwrap();
        assert_eq!(copy_server_files(&built, &mut project).unwrap(), [SPAWNER_FILE, DZE_FILE, "cfggameplay.json"]);
        project.write_files(&dir, &[SPAWNER_FILE, DZE_FILE, "cfggameplay.json"]).unwrap();
        assert!(!dir.join(SPAWNER_FILE).exists() && dir.join(DZE_FILE).is_file() && !project.is_dirty());
        let on_disk: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("cfggameplay.json")).unwrap()).unwrap();
        assert_eq!(on_disk["WorldsData"]["objectSpawnersArr"], serde_json::json!(["mine.json"]));

        // In binary form; read back from the folder it is the same and is not written again.
        w.meta.game_map.as_mut().unwrap().dze_binary = true;
        let mut built = project.clone();
        add_server_objects(&mut built, &w, &db, None).unwrap();
        assert!(matches!(built.file(DZE_FILE).unwrap().data, FileData::Bytes(_)));
        assert_eq!(copy_server_files(&built, &mut project).unwrap(), [DZE_FILE]);
        project.write_files(&dir, &[SPAWNER_FILE, DZE_FILE, "cfggameplay.json"]).unwrap();
        assert!(std::fs::read(dir.join(DZE_FILE)).unwrap().starts_with(b"\x0c\0\0\0EditorBinned"));
        let mut reopened = Mission::load(&dir).unwrap();
        assert!(copy_server_files(&built, &mut reopened).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_objects_of_the_game_go_into_the_dze_and_can_come_back() {
        let mut w = world();
        lock_game_layers(&mut w);
        let db = ModelDb::new(std::env::temp_dir().join("dzwe-no-models"));
        let (id, tree) = w.objects.iter().next().map(|(i, o)| (i, *o)).unwrap();
        // Another of its kind, in the layer it goes back to when shown again.
        w.objects.insert(Obj { x: 40.0, ..tree });
        let m = w.objects.intern(r"dz\rocks\stone1.p3d");
        let mut mine = Obj { x: 20.0, z: 20.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 };
        mine.set_layer(w.target_layer());
        let mine_id = w.objects.insert(mine);
        // Only objects of the game are hidden.
        assert!(set_hidden(&mut w, &[mine_id], true).is_empty());
        assert_eq!(set_hidden(&mut w, &[id], true).len(), 1);
        let hidden = *w.objects.get(id).unwrap();
        assert!(w.object_layer(&hidden).unwrap().hidden && w.object_from_game(&hidden) && !w.object_in_world(&hidden));
        let list = hidden_objects(&w, &db, None);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].model.as_str(), list[0].position[0], list[0].position[2]), (r"dz\plants\tree\t_a.p3d", 10.0, 10.0));

        // The DayZ Editor way: one file that places and hides; an earlier spawner file goes.
        w.meta.game_map = Some(GameMap { server: ServerObjects::DayzEditor, ..GameMap::new("enoch", "") });
        let mut mission = Mission::default();
        add_spawner(&mut mission, r#"{"Objects": []}"#).unwrap();
        let files = add_server_objects(&mut mission, &w, &db, None).unwrap();
        assert_eq!((files.files.as_slice(), files.placed, files.hidden, files.not_hidden), (&[DZE_FILE.to_string()][..], 1, 1, 0));
        let text = &mission.text(DZE_FILE).unwrap().text;
        let dze: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(dze["EditorObjects"][0]["Type"], serde_json::json!(r"dz\rocks\stone1.p3d"));
        assert_eq!(dze["EditorHiddenObjects"][0]["ModelName"], serde_json::json!(r"dz\plants\tree\t_a.p3d"));
        assert!(mission.json(SPAWNER_FILE).is_none());
        assert_eq!(mission.json("cfggameplay.json").unwrap().get("WorldsData/objectSpawnersArr").unwrap(), &serde_json::json!([]));

        // The Object Spawner way places them, but cannot hide.
        w.meta.game_map.as_mut().unwrap().server = ServerObjects::ObjectSpawner;
        let files = add_server_objects(&mut mission, &w, &db, None).unwrap();
        assert_eq!((files.files.as_slice(), files.placed, files.hidden, files.not_hidden), (&[SPAWNER_FILE.to_string()][..], 1, 0, 1));
        assert!(mission.text(DZE_FILE).is_none() && mission.json(SPAWNER_FILE).is_some());

        // Shown again, it goes back where it was; a DayZ Editor file that hides it hides it again.
        set_hidden(&mut w, &[id], false);
        assert_eq!(w.objects.get(id).unwrap().layer(), tree.layer());
        let (change, missing) = hide_listed(&mut w, &db, &list);
        assert_eq!((change.len(), missing), (1, 0));
        let far = [crate::dayz_editor::HiddenObject { position: [14.0, 0.0, 10.0], ..list[0].clone() }];
        assert_eq!(hide_listed(&mut w, &db, &far).1, 1);
    }

    #[test]
    fn the_mods_of_the_loader_are_found_by_folder_or_name() {
        let d = tempfile::tempdir().unwrap();
        let add = |path: &str, name: &str| {
            let dir = d.path().join(path);
            std::fs::create_dir_all(dir.join("addons")).unwrap();
            std::fs::write(dir.join("meta.cpp"), format!("protocol = 1;\npublishedid = 1;\nname = \"{name}\";\n")).unwrap();
        };
        add("!Workshop/@Dabs Framework", "Dabs Framework");
        assert!(LoaderMods::find(d.path()).mods().is_none());
        // A folder named by the Workshop id has the name in meta.cpp.
        add("@2276010135", "DayZ-Editor Loader");
        add("!Workshop/@DayZ-Editor", "DayZ-Editor");
        let found = LoaderMods::find(d.path());
        assert_eq!(found.loader.as_deref(), Some(d.path().join("@2276010135").as_path()));
        assert!(found.mods().unwrap().ends_with("@2276010135"));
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

    #[test]
    fn holes_are_read_and_written_as_a_game_map_mod() {
        let d = tempfile::tempdir().unwrap();
        let cfg_dir = d.path().join("DZ/worlds/enoch/world");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::write(
            cfg_dir.join("config.cpp"),
            "class CfgPatches { class DZ_Worlds_Enoch { requiredAddons[] = {\"DZ_Data\"}; }; };\nclass CfgWorlds { class DefaultWorld; class CAWorld: DefaultWorld { class Weather; }; class Enoch: CAWorld { class Holes { class Dambog { tiles[] = {{10, 20}}; }; }; }; };\n",
        ).unwrap();
        let mut w = world();
        w.meta.map_id = "DZWE_enoch".into();
        w.meta.game_map = Some(GameMap { server: ServerObjects::ObjectSpawner, ..GameMap::new("enoch", r"DZ\worlds\enoch\world\enoch.wrp") });
        // Matching vanilla holes produces no mod folder.
        w.holes.insert([10, 20]);
        assert!(!write_holes(&w, d.path()).unwrap());
        assert!(!d.path().join("DZWE_enoch").join(crate::holes::FOLDER).exists());
        // Adding a hole writes config.cpp with CfgPatches + CfgWorlds + delete Holes + class Holes.
        w.holes.insert([15, 25]);
        assert!(write_holes(&w, d.path()).unwrap());
        let written = std::fs::read_to_string(d.path().join("DZWE_enoch").join(crate::holes::FOLDER).join("config.cpp")).unwrap();
        assert!(written.contains("\"DZ_Worlds_Enoch\""), "{written}");
        assert!(written.contains("class Enoch: CAWorld"), "{written}");
        assert!(written.contains("delete Holes;"), "{written}");
        assert!(written.contains("{15,25}"), "{written}");
        // Restoring vanilla holes cleans up the mod folder.
        w.holes.remove(&[15, 25]);
        assert!(!write_holes(&w, d.path()).unwrap());
        assert!(!d.path().join("DZWE_enoch").join(crate::holes::FOLDER).exists());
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
        // The mod of the project must not look like the map of the game.
        assert!(w.meta.map_id.eq_ignore_ascii_case("DZWE_enoch"), "{}", w.meta.map_id);
        assert!(w.objects.len() > 100_000);
        assert!(w.objects.iter().all(|(_, o)| w.object_from_game(o)));
        assert!(w.satellite.is_some(), "{log:#?}");
        assert!(w.keypoints.len() > 20);
        assert!(!w.object_layers[w.active_layer as usize].game);
        // The map groups get the game's objects where the game has them.
        let (objects, _) = crate::export::wrp_objects(&w, &db);
        assert_eq!(objects.len(), w.objects.len());
        let wrp = crate::wrp::Wrp::parse(&std::fs::read(&game.wrp).unwrap()).unwrap();
        // Within 5 cm, closer than the 10 cm in which the DayZ Editor Loader looks for an
        // object to hide.
        let far = objects.iter().zip(&wrp.objects).filter(|(a, b)| {
            assert_eq!(crate::objects::ObjectStore::normalize_path(&b.model), crate::objects::ObjectStore::normalize_path(&a.model));
            (0..3).map(|k| (a.matrix[9 + k] - b.matrix[9 + k]).powi(2)).sum::<f32>().sqrt() > 0.05
        });
        let far: Vec<_> = far.map(|(a, b)| format!("{} {:?} {:?}", b.model, a.matrix, b.matrix)).take(4).collect();
        assert!(far.is_empty(), "{far:#?}");
    }
}
