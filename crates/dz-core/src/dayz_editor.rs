//! Import and export of DayZ Object Spawner JSON (`cfggameplay.json`) and DayZ Editor (`.dze`)
//! object files.
//!
//! Verified against `P:\scripts\3_Game\ObjectSpawner.c` and `P:\scripts\1_Core\proto\EnMath3D.c`:
//! - `ObjectSpawnerJson` has `{ "Objects": [ { "name", "pos": [x, y, z], "ypr": [yaw, pitch, roll],
//!   "scale": 1.0, "enableCEPersistency": false } ] }`.
//! - `ObjectSpawnerHandler::SpawnObject` accepts raw P3D paths (`CreateStaticObjectUsingP3D`)
//!   **only** under `DZ\plants*` and `DZ\rocks*`; all other objects are spawned via
//!   `CreateObjectEx` using their `CfgVehicles` class name.
//! - DayZ Editor `.dze` (JSON) has `{ "MapName": "...", "EditorObjects": [ { "Type", "Position",
//!   "Orientation", "Scale", "Flags" } ] }`.
//! - Both formats store the place the game gives an object (`GetPosition`), `[x, y, z]` with `y`
//!   above the sea: the centre of its binarised model (`ModelInfo::center`), not the origin of
//!   the P3D, as the matrices of a world have it. A shed whose model has its centre 2.3 m up
//!   would sink 2.3 m into the ground if its origin were written. `[yaw, pitch, roll]` are in
//!   degrees where `yaw` matches editor yaw while `pitch` and `roll` have opposite sign to
//!   `crate::objects::rotation`.
//! - An object named by its P3D path (no class) is made with `CreateStaticObjectUsingP3D`, both by
//!   the Object Spawner and by the DayZ Editor Loader, straight from the file. That function takes
//!   its angles in **radians**, and a place that is `GetPosition` less the centre of the model
//!   **not turned** with the object. The DayZ Editor (Scripts.pbo of the DayZ-Editor mod) writes
//!   them so: on save it takes `GetBoundingCenter` off `Position` and turns `Orientation` into
//!   radians for every `Type` with `.p3d` in it, and on load it does the reverse. The three parts
//!   of the Sakhal power plant hall (`geoplant_mainhall_left/middle/right`, centres 45 m apart,
//!   one origin) only meet with that rule. [`is_p3d_name`] tells these objects apart.
//! - A mission places object files in two ways: `cfggameplay.json` lists Object Spawner files in
//!   `WorldsData.objectSpawnersArr` (paths in the mission folder; the game puts `$mission:` in
//!   front), and the DayZ Editor Loader mod reads every `.dze` in the mission's `EditorFiles`
//!   folder. [`MissionObjects`] finds both, to import a whole mission at once.
use crate::assets::AssetIndex;
use crate::mission::classes::{guess_stem, ClassIndex};
use crate::mission::gen::proxy_class;
use crate::model_info::ModelDb;
use crate::objects::{Obj, ObjectStore};
use crate::world::World;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Output format for DayZ object files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DayzObjectFormat {
    /// Vanilla `cfggameplay.json` Object Spawner (`{ "Objects": [...] }`).
    #[default]
    ObjectSpawnerJson,
    /// DayZ Editor `.dze` JSON (`{ "MapName": "...", "EditorObjects": [...] }`).
    Dze,
}

impl DayzObjectFormat {
    pub fn extension(self) -> &'static str {
        match self {
            DayzObjectFormat::ObjectSpawnerJson => "json",
            DayzObjectFormat::Dze => "dze",
        }
    }
}

/// Vanilla `ObjectSpawner.c` `VALID_PATHS` that `CreateStaticObjectUsingP3D` allows.
fn valid_spawner_p3d_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase().replace('/', "\\");
    ["dz\\plants", "dz\\rocks"].iter().any(|p| lower.contains(p))
}

#[derive(Serialize, Deserialize, Debug)]
struct SpawnerFile {
    #[serde(rename = "Objects")]
    objects: Vec<SpawnerItem>,
}

#[derive(Serialize, Deserialize, Debug)]
struct SpawnerItem {
    name: String,
    pos: [f32; 3],
    ypr: [f32; 3],
    scale: f32,
    #[serde(rename = "enableCEPersistency")]
    enable_ce_persistency: bool,
}

/// The fields of `EditorSaveData` (Dabs Framework, version 8), in its order.
#[derive(Serialize, Deserialize, Debug)]
struct DzeFile {
    #[serde(rename = "MapName")]
    map_name: String,
    #[serde(rename = "AuthorId")]
    author_id: String,
    #[serde(rename = "CreditIds")]
    credit_ids: Vec<String>,
    #[serde(rename = "LastModified")]
    last_modified: i64,
    #[serde(rename = "CreationDate")]
    creation_date: i64,
    #[serde(rename = "CameraPosition")]
    camera_position: [f32; 3],
    #[serde(rename = "EditorObjects")]
    editor_objects: Vec<DzeObject>,
    #[serde(rename = "EditorHiddenObjects")]
    editor_hidden_objects: Vec<DzeHidden>,
    #[serde(rename = "CameraTracks")]
    camera_tracks: Vec<Value>,
}

/// `EditorDeletedObjectData` of the Dabs Framework.
#[derive(Serialize, Deserialize, Debug)]
struct DzeHidden {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "ModelName")]
    model: String,
    #[serde(rename = "Position")]
    position: [f32; 3],
    #[serde(rename = "Flags")]
    flags: i32,
}

/// A DayZ Editor file saved by the DayZ Editor itself: binary, as `EditorSaveData.Write` of the
/// Dabs Framework writes it with a `FileSerializer` (read from `Scripts.pbo` of the Dabs Framework
/// mod, version 8, and checked on files saved in the game). Everything is little-endian:
/// int and float 4 bytes, bool 4 bytes, string a 4-byte length and its bytes, vector a 4-byte
/// count (3) and three floats, an array its count and its items.
///
/// `"EditorBinned"`, version, `MapName`, `CameraPosition`; from version 7 `AuthorId`,
/// `CreditIds`, `LastModified` and `CreationDate` (ints); the objects, the hidden objects and
/// from version 6 the camera tracks. An object (`EditorObjectData`): `Type`, `DisplayName`,
/// `Position`, `Orientation`, `Scale`, `Flags`; from version 2 `Attachments` (strings, up to
/// version 7) and `Parameters` (key, type such as `SerializableParam1<int>`, values); from
/// version 3 the bools `EditorOnly`, `Locked`, `AllowDamage`, `Simulate`; from version 5
/// `Model`; from version 8 `AttachmentMap` (slot id and an object, each). A hidden object
/// (`EditorDeletedObjectData`): `Type` (not in versions 6 and 7), `Position`, `Flags` and from
/// version 6 `ModelName`. Positions and orientations are as in the JSON form.
///
/// Gives the file as the JSON form has it, or `None` when it is not a binary one.
fn binary_dze(bytes: &[u8]) -> Result<Option<Value>> {
    const BIN_CHECK: &[u8] = b"EditorBinned";
    if bytes.len() < 4 + BIN_CHECK.len() || &bytes[..4] != (BIN_CHECK.len() as u32).to_le_bytes() || &bytes[4..4 + BIN_CHECK.len()] != BIN_CHECK {
        return Ok(None);
    }
    struct Reader<'a> {
        b: &'a [u8],
        p: usize,
    }
    impl Reader<'_> {
        fn take(&mut self, n: usize) -> Result<&[u8]> {
            let end = self.p.checked_add(n).filter(|e| *e <= self.b.len()).context("The DayZ Editor file ends too early")?;
            let s = &self.b[self.p..end];
            self.p = end;
            Ok(s)
        }
        fn int(&mut self) -> Result<i32> {
            Ok(i32::from_le_bytes(self.take(4)?.try_into()?))
        }
        fn count(&mut self) -> Result<usize> {
            let n = self.int()?;
            // Each item takes 4 bytes at least.
            anyhow::ensure!(n >= 0 && (n as usize) <= (self.b.len() - self.p) / 4, "The DayZ Editor file has a broken list ({n})");
            Ok(n as usize)
        }
        fn float(&mut self) -> Result<f32> {
            Ok(f32::from_le_bytes(self.take(4)?.try_into()?))
        }
        fn string(&mut self) -> Result<String> {
            let n = self.int()?;
            anyhow::ensure!(n >= 0, "The DayZ Editor file has a broken text ({n})");
            Ok(String::from_utf8_lossy(self.take(n as usize)?).into_owned())
        }
        fn vector(&mut self) -> Result<[f32; 3]> {
            let n = self.int()?;
            anyhow::ensure!(n == 3, "The DayZ Editor file has a broken vector ({n})");
            Ok([self.float()?, self.float()?, self.float()?])
        }
        /// A value of a parameter, by its type.
        fn value(&mut self, kind: &str) -> Result<()> {
            match kind.trim() {
                "string" => drop(self.string()?),
                "int" | "bool" | "float" => drop(self.take(4)?),
                "vector" => drop(self.vector()?),
                other => bail!("The DayZ Editor file has a parameter of a type this editor cannot read: {other}"),
            }
            Ok(())
        }
        fn object(&mut self, version: i32) -> Result<Value> {
            let (kind, name, position, orientation, scale, flags) = (self.string()?, self.string()?, self.vector()?, self.vector()?, self.float()?, self.int()?);
            let mut o = serde_json::json!({ "Type": kind, "DisplayName": name, "Position": position, "Orientation": orientation, "Scale": scale, "Flags": flags });
            if version < 2 {
                return Ok(o);
            }
            if version < 8 {
                for _ in 0..self.count()? {
                    self.string()?;
                }
            }
            for _ in 0..self.count()? {
                self.string()?;
                // `SerializableParam2<int,float>`: the values in that order.
                let kind = self.string()?;
                let inner = kind.split_once('<').and_then(|(_, r)| r.rsplit_once('>')).map(|(t, _)| t).unwrap_or_default();
                for t in inner.split(',').filter(|t| !t.trim().is_empty()) {
                    self.value(t)?;
                }
            }
            if version < 3 {
                return Ok(o);
            }
            let editor_only = self.int()? != 0;
            self.take(12)?;
            o["EditorOnly"] = editor_only.into();
            if version < 5 {
                return Ok(o);
            }
            self.string()?;
            if version >= 8 {
                for _ in 0..self.count()? {
                    self.int()?;
                    self.object(version)?;
                }
            }
            Ok(o)
        }
    }
    let mut r = Reader { b: bytes, p: 4 + BIN_CHECK.len() };
    let version = r.int()?;
    let map_name = r.string()?;
    let camera = r.vector()?;
    if version >= 7 {
        r.string()?;
        for _ in 0..r.count()? {
            r.string()?;
        }
        r.take(8)?;
    }
    let mut objects = Vec::new();
    for _ in 0..r.count()? {
        objects.push(r.object(version)?);
    }
    let mut hidden = Vec::new();
    for _ in 0..r.count()? {
        let kind = if version != 6 && version != 7 { r.string()? } else { String::new() };
        let (position, flags) = (r.vector()?, r.int()?);
        let model = if version >= 6 { r.string()? } else { String::new() };
        hidden.push(serde_json::json!({ "Type": kind, "ModelName": model, "Position": position, "Flags": flags }));
    }
    Ok(Some(serde_json::json!({ "MapName": map_name, "CameraPosition": camera, "EditorObjects": objects, "EditorHiddenObjects": hidden })))
}

/// A DayZ Editor or Object Spawner file as JSON: binary DayZ Editor files are read too.
fn read_root(bytes: &[u8]) -> Result<Value> {
    if let Some(v) = binary_dze(bytes)? {
        return Ok(v);
    }
    let text = std::str::from_utf8(bytes).context("Neither a JSON file nor a binary DayZ Editor file")?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(text).context("Invalid JSON")
}

/// An object of the map that a DayZ Editor file hides.
#[derive(Clone, Debug, PartialEq)]
pub struct HiddenObject {
    /// Its class, when it has one; most objects of a map have none.
    pub kind: String,
    /// Its model as the game names it: `dz\structures\...\house.p3d`.
    pub model: String,
    /// Where the game has it: the centre of its model, above the sea.
    pub position: [f32; 3],
}

/// The objects of the map a DayZ Editor file hides: `EditorHiddenObjects`, or
/// `EditorDeletedObjects` in files of older versions.
pub fn parse_hidden(bytes: &[u8]) -> Vec<HiddenObject> {
    let Ok(root) = read_root(bytes) else { return Vec::new() };
    let list = root.get("EditorHiddenObjects").or_else(|| root.get("EditorDeletedObjects")).and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(|v| {
            Some(HiddenObject {
                kind: v.get("Type").and_then(Value::as_str).unwrap_or_default().to_string(),
                model: v.get("ModelName").and_then(Value::as_str).unwrap_or_default().trim().to_ascii_lowercase().replace('/', "\\"),
                position: parse_vec3(v.get("Position"))?,
            })
        })
        .collect()
}

#[derive(Serialize, Deserialize, Debug)]
struct DzeObject {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "DisplayName")]
    display_name: String,
    #[serde(rename = "Position")]
    position: [f32; 3],
    #[serde(rename = "Orientation")]
    orientation: [f32; 3],
    #[serde(rename = "Scale")]
    scale: f32,
    #[serde(rename = "Flags")]
    flags: i32,
}

/// Parses a 3-float vector from either a JSON array `[x, y, z]` or a space-separated string `"x y z"`.
fn parse_vec3(v: Option<&Value>) -> Option<[f32; 3]> {
    match v? {
        Value::Array(a) if a.len() >= 3 => {
            Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32])
        }
        Value::String(s) => {
            let nums: Vec<f32> = s.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            (nums.len() >= 3).then(|| [nums[0], nums[1], nums[2]])
        }
        _ => None,
    }
}

/// Resolves a class name or P3D path to a normalised model path in the project.
fn resolve_model(name: &str, assets: &AssetIndex, classes: Option<&ClassIndex>) -> Option<String> {
    let raw = name.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains('\\') || raw.contains('/') || raw.to_ascii_lowercase().ends_with(".p3d") {
        return assets.resolve(raw).map(str::to_string).or_else(|| {
            let norm = ObjectStore::normalize_path(raw);
            (!norm.is_empty()).then_some(norm)
        });
    }
    if let Some(m) = classes.and_then(|c| c.model_of(raw)) {
        return Some(assets.resolve(&m).map(str::to_string).unwrap_or(m));
    }
    // Strip BuilderItems (`bldr_`) as well as vanilla `Land_`/`StaticObj_`/`_DE`.
    let stripped = raw.strip_prefix("bldr_").or_else(|| raw.strip_prefix("BLDR_")).unwrap_or(raw);
    let stem = guess_stem(stripped);
    assets.resolve(&stem).or_else(|| assets.resolve(raw)).map(str::to_string)
}

/// Chooses the best DayZ name (class name or P3D path) for exporting a model.
pub fn export_name(model_path: &str, format: DayzObjectFormat, classes: Option<&ClassIndex>) -> String {
    // Snow on buildings has classes of its own in the config of its folder.
    if let Some(class) = crate::snow::class_of(model_path) {
        return class;
    }
    if let Some(cls) = classes.and_then(|c| c.classes_for_model(model_path, false).into_iter().next()) {
        return cls;
    }
    // The DayZ Editor Loader places any model by its P3D path.
    if format == DayzObjectFormat::Dze {
        return model_path.replace('/', "\\");
    }
    if format == DayzObjectFormat::ObjectSpawnerJson && valid_spawner_p3d_path(model_path) {
        let p = model_path.replace('/', "\\");
        // `ObjectSpawnerHandler::ValidatePath` checks uppercase `"DZ\\plants"` / `"DZ\\rocks"`.
        if let Some(rest) = p.strip_prefix("dz\\") {
            return format!("DZ\\{rest}");
        }
        return p;
    }
    proxy_class(model_path)
}

/// Whether a name in a DayZ Editor or Object Spawner file is a P3D path. The game makes such
/// objects with `CreateStaticObjectUsingP3D`: the file has the origin of the model and the angles
/// in radians (see the module notes).
pub fn is_p3d_name(name: &str) -> bool {
    name.to_ascii_lowercase().contains(".p3d")
}

/// An object of a file as the editor has it: [`from_dayz_transform`], for objects named by their
/// P3D path with the angles in radians and the centre (not turned) taken off the place.
fn from_file(name: &str, pos: [f32; 3], ypr: [f32; 3], scale: f32, model: u32, w: &World, center: [f32; 3]) -> Obj {
    if is_p3d_name(name) {
        let pos = [pos[0] + center[0], pos[1] + center[1], pos[2] + center[2]];
        from_dayz_transform(pos, ypr.map(f32::to_degrees), scale, model, w, center)
    } else {
        from_dayz_transform(pos, ypr, scale, model, w, center)
    }
}

/// The place and angles a file has for an object exported as `name`: [`to_dayz_transform`], for
/// P3D paths in radians and less the centre (not turned), as [`from_file`] reads them.
fn to_file(name: &str, o: &Obj, w: &World, center: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    if is_p3d_name(name) {
        let (pos, ypr) = to_dayz_transform(o, w, center);
        ([pos[0] - center[0], pos[1] - center[1], pos[2] - center[2]], ypr.map(f32::to_radians))
    } else {
        to_dayz_transform(o, w, center)
    }
}

/// Converts DayZ `[x, y, z]` and `[yaw, pitch, roll]` into an editor `Obj`.
/// `center` is the centre of the model (`ModelInfo::center`): the game gives the place of that.
pub fn from_dayz_transform(pos: [f32; 3], ypr: [f32; 3], scale: f32, model: u32, w: &World, center: [f32; 3]) -> Obj {
    let scale = if scale > 0.0 && scale.is_finite() { scale } else { 1.0 };
    let (yaw, pitch, roll) = (ypr[0], -ypr[1], -ypr[2]);
    let m = crate::objects::rotation(yaw, pitch, roll, scale);
    let off = |k: usize| m[0][k] * center[0] + m[1][k] * center[1] + m[2][k] * center[2];
    let (x, z) = (pos[0] - off(0), pos[2] - off(2));
    let elevation = pos[1] - off(1) + w.meta.sea_level - w.height.sample(x, z);
    Obj { x, z, elevation, yaw, pitch, roll, scale, model, flags: 0 }
}

/// Converts an editor `Obj` into DayZ `[x, y, z]` and `[yaw, pitch, roll]`.
/// `center` is the centre of its model (`ModelInfo::center`), whose place the game takes.
pub fn to_dayz_transform(o: &Obj, w: &World, center: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let y = ObjectStore::origin_y(o, &w.height) - w.meta.sea_level;
    let m = crate::export::object_matrix(o, center, y);
    let clean = |v: f32| if v.abs() < 1e-6 { 0.0 } else { v };
    ([clean(m[9]), clean(m[10]), clean(m[11])], [clean(o.yaw), clean(-o.pitch), clean(-o.roll)])
}

/// Imports objects from either a DayZ Object Spawner JSON (`Objects`) or a DayZ Editor `.dze`
/// JSON (`EditorObjects`). Returns the parsed objects and a summary of unresolved names.
pub fn parse_dayz_objects(bytes: &[u8], w: &mut World, db: &ModelDb, assets: &AssetIndex, classes: Option<&ClassIndex>) -> Result<(Vec<Obj>, Vec<String>)> {
    let root = read_root(bytes)?;
    let mut out = Vec::new();
    let mut missing: BTreeMap<String, usize> = BTreeMap::new();

    if let Some(arr) = root.get("Objects").and_then(Value::as_array) {
        for item in arr {
            let Some(name) = item.get("name").and_then(Value::as_str) else { continue };
            let Some(pos) = parse_vec3(item.get("pos")) else { continue };
            let ypr = parse_vec3(item.get("ypr")).unwrap_or([0.0; 3]);
            let scale = item.get("scale").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(1.0);
            match resolve_model(name, assets, classes) {
                Some(path) => {
                    let model = w.objects.intern(&path);
                    out.push(from_file(name, pos, ypr, scale, model, w, db.get(&path).center));
                }
                None => *missing.entry(name.to_string()).or_default() += 1,
            }
        }
    } else if let Some(arr) = root.get("EditorObjects").and_then(Value::as_array) {
        for item in arr {
            // The DayZ Editor Loader leaves out what is only for the editor.
            if item.get("EditorOnly").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(name) = item.get("Type").and_then(Value::as_str) else { continue };
            let Some(pos) = parse_vec3(item.get("Position")) else { continue };
            let ypr = parse_vec3(item.get("Orientation")).unwrap_or([0.0; 3]);
            let scale = item.get("Scale").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(1.0);
            match resolve_model(name, assets, classes) {
                Some(path) => {
                    let model = w.objects.intern(&path);
                    out.push(from_file(name, pos, ypr, scale, model, w, db.get(&path).center));
                }
                None => *missing.entry(name.to_string()).or_default() += 1,
            }
        }
    } else {
        bail!("File has neither an \"Objects\" (Object Spawner) nor an \"EditorObjects\" (DayZ Editor) list");
    }

    let missing_list = missing.into_iter().map(|(k, n)| format!("{k} ({n})")).collect();
    Ok((out, missing_list))
}

/// Serialises objects to DayZ Object Spawner JSON or DayZ Editor `.dze` JSON.
pub fn write_dayz_objects(
    w: &World,
    db: &ModelDb,
    objects: &[&Obj],
    format: DayzObjectFormat,
    enable_ce_persistency: bool,
    classes: Option<&ClassIndex>,
) -> Result<String> {
    match format {
        DayzObjectFormat::ObjectSpawnerJson => {
            let items: Vec<SpawnerItem> = objects
                .iter()
                .map(|o| {
                    let path = w.objects.model_path(o);
                    let name = export_name(path, format, classes);
                    let (pos, ypr) = to_file(&name, o, w, db.get(path).center);
                    SpawnerItem {
                        name,
                        pos,
                        ypr,
                        scale: o.scale,
                        enable_ce_persistency,
                    }
                })
                .collect();
            Ok(serde_json::to_string_pretty(&SpawnerFile { objects: items })?)
        }
        DayzObjectFormat::Dze => dze(w, db, objects, &[], enable_ce_persistency, classes),
    }
}

/// A DayZ Editor file that places `objects` and hides `hidden` objects of the map: JSON, or
/// with `binary` as the DayZ Editor saves it (see [`binary_dze`]). The DayZ Editor Loader reads
/// both; a binary file is half the size and the DayZ Editor reads all of it.
pub fn write_dze(w: &World, db: &ModelDb, objects: &[&Obj], hidden: &[HiddenObject], persistence: bool, binary: bool, classes: Option<&ClassIndex>) -> Result<Vec<u8>> {
    let file = dze_file(w, db, objects, hidden, persistence, classes);
    Ok(if binary { dze_binary(&file) } else { serde_json::to_string_pretty(&file)?.into_bytes() })
}

/// `EditorObjectFlags.PERSISTENCE` of the Dabs Framework.
const DZE_PERSISTENCE: i32 = 32;

fn dze(w: &World, db: &ModelDb, objects: &[&Obj], hidden: &[HiddenObject], persistence: bool, classes: Option<&ClassIndex>) -> Result<String> {
    Ok(serde_json::to_string_pretty(&dze_file(w, db, objects, hidden, persistence, classes))?)
}

fn dze_file(w: &World, db: &ModelDb, objects: &[&Obj], hidden: &[HiddenObject], persistence: bool, classes: Option<&ClassIndex>) -> DzeFile {
    let items: Vec<DzeObject> = objects
        .iter()
        .map(|o| {
            let path = w.objects.model_path(o);
            let kind = export_name(path, DayzObjectFormat::Dze, classes);
            let (position, orientation) = to_file(&kind, o, w, db.get(path).center);
            DzeObject { display_name: kind.clone(), kind, position, orientation, scale: o.scale, flags: if persistence { DZE_PERSISTENCE } else { 0 } }
        })
        .collect();
    let first = items.first().map(|o| o.position).or_else(|| hidden.first().map(|h| h.position));
    let camera_position = first.map_or([w.meta.size_m() * 0.5, 50.0, w.meta.size_m() * 0.5], |p| [p[0], p[1] + 20.0, p[2]]);
    DzeFile {
        map_name: w.meta.map_id.clone(),
        author_id: String::new(),
        credit_ids: Vec::new(),
        last_modified: 0,
        creation_date: 0,
        camera_position,
        editor_objects: items,
        editor_hidden_objects: hidden.iter().map(|h| DzeHidden { kind: h.kind.clone(), model: h.model.clone(), position: h.position, flags: 0 }).collect(),
        camera_tracks: Vec::new(),
    }
}

/// The version of the binary form written, the one the Dabs Framework writes now.
const DZE_BINARY_VERSION: i32 = 8;

/// A DayZ Editor file in its binary form, as `EditorSaveData.Write` writes it (version 8).
fn dze_binary(f: &DzeFile) -> Vec<u8> {
    struct W(Vec<u8>);
    impl W {
        fn int(&mut self, v: i32) {
            self.0.extend(v.to_le_bytes());
        }
        fn float(&mut self, v: f32) {
            self.0.extend(v.to_le_bytes());
        }
        fn string(&mut self, s: &str) {
            self.int(s.len() as i32);
            self.0.extend(s.as_bytes());
        }
        fn vector(&mut self, v: [f32; 3]) {
            self.int(3);
            v.into_iter().for_each(|x| self.float(x));
        }
    }
    let mut b = W(Vec::with_capacity(64 + f.editor_objects.len() * 140));
    b.string("EditorBinned");
    b.int(DZE_BINARY_VERSION);
    b.string(&f.map_name);
    b.vector(f.camera_position);
    b.string(&f.author_id);
    b.int(f.credit_ids.len() as i32);
    f.credit_ids.iter().for_each(|c| b.string(c));
    b.int(f.last_modified as i32);
    b.int(f.creation_date as i32);
    b.int(f.editor_objects.len() as i32);
    for o in &f.editor_objects {
        b.string(&o.kind);
        b.string(&o.display_name);
        b.vector(o.position);
        b.vector(o.orientation);
        b.float(o.scale);
        b.int(o.flags);
        // No parameters; EditorOnly, Locked, AllowDamage and Simulate as the JSON form leaves
        // them (false); no model name; no attachments.
        b.int(0);
        (0..4).for_each(|_| b.int(0));
        b.string("");
        b.int(0);
    }
    b.int(f.editor_hidden_objects.len() as i32);
    for h in &f.editor_hidden_objects {
        b.string(&h.kind);
        b.vector(h.position);
        b.int(h.flags);
        b.string(&h.model);
    }
    // No camera tracks.
    b.int(0);
    b.0
}

/// A DayZ Editor or Object Spawner file to import: its name, which names its layer, and what
/// it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl ObjectFile {
    pub fn read(path: &Path) -> Result<ObjectFile> {
        let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "DayZ Editor".into());
        Ok(ObjectFile { name, bytes })
    }
}

/// Whether a JSON file is a DayZ Editor or Object Spawner file: it has an `Objects` or an
/// `EditorObjects` list. Other JSON files (DayZForests, Road Studio...) are not.
pub fn is_object_file(bytes: &[u8]) -> bool {
    read_root(bytes).is_ok_and(|v| ["Objects", "EditorObjects"].iter().any(|k| v.get(k).is_some_and(Value::is_array)))
}

/// The object files a server mission places: the Object Spawner files `cfggameplay.json` lists
/// in `WorldsData.objectSpawnersArr` (paths in the mission folder, the game puts `$mission:` in
/// front) and the `.dze` files in `EditorFiles`, which the DayZ Editor Loader reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MissionObjects {
    pub files: Vec<ObjectFile>,
    /// The files the editor itself writes there at Build (`dzwe_*`, see
    /// `game_map::is_server_file`), left out: they
    /// hold the objects of a project, often this one.
    pub own: Vec<String>,
    /// Files `cfggameplay.json` lists that are not in the mission.
    pub missing: Vec<String>,
}

/// The Object Spawner files a `cfggameplay.json` lists, as paths in the mission folder.
pub fn spawner_files(cfggameplay: &Value) -> Vec<String> {
    let list = cfggameplay.pointer("/WorldsData/objectSpawnersArr").and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| {
            let s = s.trim().replace('\\', "/");
            let s = s.strip_prefix("$mission:").unwrap_or(&s);
            s.trim_start_matches(['/', '.']).to_string()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn is_own_file(rel: &str) -> bool {
    crate::game_map::is_server_file(rel)
}

/// The DayZ Editor Loader reads `.dze` files in `EditorFiles` and its folders, five deep
/// (`Directory.EnumerateFiles(ROOT_DIRECTORY, "*.dze", 5)`).
const EDITOR_FILES_DEPTH: usize = 5;

fn is_editor_file(rel: &str) -> bool {
    let lower = rel.replace('\\', "/").to_ascii_lowercase();
    lower.strip_prefix("editorfiles/").is_some_and(|name| name.matches('/').count() <= EDITOR_FILES_DEPTH && name.ends_with(".dze"))
}

impl MissionObjects {
    fn add(&mut self, rel: &str, bytes: Option<Vec<u8>>) {
        if is_own_file(rel) {
            self.own.push(rel.to_string());
            return;
        }
        let name = Path::new(rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| rel.to_string());
        match bytes {
            Some(bytes) => self.files.push(ObjectFile { name, bytes }),
            None => self.missing.push(rel.to_string()),
        }
    }

    /// The object files of a mission folder on disk.
    pub fn read_folder(dir: &Path) -> MissionObjects {
        let mut out = MissionObjects::default();
        let gameplay = std::fs::read(dir.join("cfggameplay.json")).ok().and_then(|b| crate::mission::json::JsonDoc::parse(&b).ok());
        for rel in gameplay.map(|d| spawner_files(&d.value)).unwrap_or_default() {
            out.add(&rel, std::fs::read(dir.join(&rel)).ok());
        }
        let editor = std::fs::read_dir(dir).into_iter().flatten().flatten().find(|e| e.path().is_dir() && e.file_name().to_string_lossy().eq_ignore_ascii_case("EditorFiles"));
        let mut dze: Vec<(String, PathBuf)> = Vec::new();
        let mut stack: Vec<(String, PathBuf)> = editor.map(|e| ("EditorFiles".to_string(), e.path())).into_iter().collect();
        while let Some((rel, folder)) = stack.pop() {
            for f in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                let (rel, p) = (format!("{rel}/{}", f.file_name().to_string_lossy()), f.path());
                if p.is_dir() {
                    if rel.matches('/').count() <= EDITOR_FILES_DEPTH {
                        stack.push((rel, p));
                    }
                } else if is_editor_file(&rel) {
                    dze.push((rel, p));
                }
            }
        }
        dze.sort_by_key(|(rel, _)| rel.to_ascii_lowercase());
        for (rel, p) in dze {
            out.add(&rel, std::fs::read(&p).ok());
        }
        out
    }

    /// The object files of a mission the project holds.
    pub fn of_mission(m: &crate::mission::Mission) -> MissionObjects {
        let mut out = MissionObjects::default();
        let read = |rel: &str| m.key(rel).and_then(|k| m.files.get(&k)?.bytes().ok());
        for rel in m.json("cfggameplay.json").map(|d| spawner_files(&d.value)).unwrap_or_default() {
            let bytes = read(&rel);
            out.add(&rel, bytes);
        }
        let mut dze: Vec<&String> = m.files.keys().filter(|k| is_editor_file(k)).collect();
        dze.sort_by_key(|rel| rel.to_ascii_lowercase());
        for rel in dze {
            out.add(rel, read(rel));
        }
        out
    }

    /// The folder has what a mission places: `cfggameplay.json` or an `EditorFiles` folder.
    pub fn in_folder(dir: &Path) -> bool {
        dir.join("cfggameplay.json").is_file() || dir.join("EditorFiles").is_dir()
    }
}

/// What came of one imported file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedFile {
    pub name: String,
    pub objects: usize,
    /// Names no model was found for, with how many times each came.
    pub missing: Vec<String>,
    /// The map the DayZ Editor file was made on, when not this one.
    pub other_map: Option<String>,
    /// Why the file could not be read.
    pub error: Option<String>,
}

/// The map a DayZ Editor file names, when it is another one than the project's: the world
/// of the game the project lies on (`enoch`) or the map's own name.
fn other_map(bytes: &[u8], w: &World) -> Option<String> {
    let root = read_root(bytes).ok()?;
    let name = root.get("MapName")?.as_str()?.trim();
    let ours = [Some(w.meta.map_id.as_str()), w.meta.game_map.as_ref().map(|g| g.world.as_str())];
    (!name.is_empty() && !ours.into_iter().flatten().any(|n| n.eq_ignore_ascii_case(name))).then(|| name.to_string())
}

/// Imports DayZ Editor and Object Spawner files into `w`, each into a new object layer named
/// after it. Gives what came of each file and the objects of the map the files hide (on a map
/// of the game, [`crate::game_map::hide_listed`] hides them).
pub fn import_object_files(files: &[ObjectFile], w: &mut World, db: &ModelDb, assets: &AssetIndex, classes: Option<&ClassIndex>) -> (Vec<ImportedFile>, Vec<HiddenObject>) {
    let mut report = Vec::with_capacity(files.len());
    let mut hidden = Vec::new();
    for f in files {
        let mut r = ImportedFile { name: f.name.clone(), ..Default::default() };
        match parse_dayz_objects(&f.bytes, w, db, assets, classes) {
            Ok((list, missing)) => {
                r.objects = list.len();
                r.missing = missing;
                r.other_map = other_map(&f.bytes, w);
                if !list.is_empty() {
                    let layer = w.add_object_layer(&f.name);
                    for mut o in list {
                        o.set_layer(layer);
                        w.objects.insert(o);
                    }
                }
                hidden.extend(parse_hidden(&f.bytes));
            }
            Err(e) => r.error = Some(format!("{e:#}")),
        }
        report.push(r);
    }
    (report, hidden)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    /// A binary DayZ Editor file as `EditorSaveData.Write` of the Dabs Framework writes it.
    fn binary(version: i32) -> Vec<u8> {
        let mut b = Vec::new();
        let int = |b: &mut Vec<u8>, v: i32| b.extend(v.to_le_bytes());
        let float = |b: &mut Vec<u8>, v: f32| b.extend(v.to_le_bytes());
        let string = |b: &mut Vec<u8>, s: &str| {
            b.extend((s.len() as i32).to_le_bytes());
            b.extend(s.as_bytes());
        };
        let vector = |b: &mut Vec<u8>, v: [f32; 3]| {
            b.extend(3i32.to_le_bytes());
            v.iter().for_each(|f| b.extend(f.to_le_bytes()));
        };
        let object = |b: &mut Vec<u8>, kind: &str, pos: [f32; 3], editor_only: bool, attachment: bool| {
            string(b, kind);
            string(b, kind);
            vector(b, pos);
            // Radians: the DayZ Editor writes those for objects named by their P3D path.
            vector(b, [30f32.to_radians(), 2f32.to_radians(), -1f32.to_radians()]);
            float(b, 1.5);
            int(b, 16);
            if version < 8 {
                int(b, 1);
                string(b, "Battery9V");
            }
            int(b, 1);
            string(b, "Light");
            string(b, "SerializableParam3<int, vector, string>");
            int(b, 1);
            vector(b, [1.0, 2.0, 3.0]);
            string(b, "on");
            int(b, editor_only as i32);
            (0..3).for_each(|_| int(b, 0));
            string(b, "model.p3d");
            if version >= 8 {
                int(b, attachment as i32);
            }
        };
        string(&mut b, "EditorBinned");
        int(&mut b, version);
        string(&mut b, "enoch");
        vector(&mut b, [1.0, 50.0, 1.0]);
        if version >= 7 {
            string(&mut b, "76561190000000000");
            int(&mut b, 1);
            string(&mut b, "76561190000000000");
            int(&mut b, 0);
            int(&mut b, 0);
        }
        int(&mut b, 2);
        object(&mut b, "dz\\rocks\\stone1.p3d", [100.0, 5.0, 200.0], false, true);
        if version >= 8 {
            // The attachment: a slot and an object of its own.
            int(&mut b, 7);
            object(&mut b, "Battery9V", [0.0; 3], false, false);
        }
        object(&mut b, "dz\\rocks\\stone2.p3d", [0.0; 3], true, false);
        int(&mut b, 1);
        if version != 6 && version != 7 {
            string(&mut b, "Land_House");
        }
        vector(&mut b, [10.0, 20.0, 30.0]);
        int(&mut b, 0);
        if version >= 6 {
            string(&mut b, "dz\\structures\\house.p3d");
        }
        if version >= 6 {
            // No camera tracks.
            int(&mut b, 0);
        }
        b
    }

    #[test]
    fn binary_dayz_editor_files_are_read() {
        let db = ModelDb::new(std::env::temp_dir().join("dzwe-no-models"));
        for version in [5, 6, 7, 8] {
            let bytes = binary(version);
            let root = read_root(&bytes).unwrap();
            assert_eq!(root["MapName"], "enoch");
            assert!(is_object_file(&bytes), "{version}");
            let mut w = World::new(WorldMeta::new("enoch", 64, 8.0), 15.0);
            let (list, missing) = parse_dayz_objects(&bytes, &mut w, &db, &AssetIndex::default(), None).unwrap();
            // What is only for the editor is not placed.
            assert!(missing.is_empty() && list.len() == 1, "{version}: {missing:?} {}", list.len());
            assert_eq!(w.objects.model_path(&list[0]), r"dz\rocks\stone1.p3d");
            assert!((list[0].x - 100.0).abs() < 1e-3 && (list[0].yaw - 30.0).abs() < 1e-3 && (list[0].scale - 1.5).abs() < 1e-6);
            let hidden = parse_hidden(&bytes);
            assert_eq!(hidden.len(), 1);
            let model = if version >= 6 { r"dz\structures\house.p3d" } else { "" };
            assert_eq!((hidden[0].model.as_str(), hidden[0].position), (model, [10.0, 20.0, 30.0]));
            assert_eq!(hidden[0].kind, if version == 6 || version == 7 { "" } else { "Land_House" });
        }
        // A cut file is an error, not a crash; other files are not taken for binary ones.
        let bytes = binary(8);
        assert!(parse_dayz_objects(&bytes[..bytes.len() / 2], &mut World::new(WorldMeta::new("x", 64, 8.0), 15.0), &db, &AssetIndex::default(), None).is_err());
        assert!(binary_dze(b"{\"Objects\": []}").unwrap().is_none());
    }

    #[test]
    fn many_files_and_the_object_files_of_a_mission() {
        let dir = std::env::temp_dir().join(format!("dzwe-mission-objects-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("spawner")).unwrap();
        std::fs::create_dir_all(dir.join("editorfiles")).unwrap();
        let spawner = br#"{"Objects": [{"name": "DZ\\rocks\\stone1.p3d", "pos": [10, 5, 10], "ypr": [0, 0, 0], "scale": 1}]}"#;
        let dze = br#"{"MapName": "enoch", "EditorObjects": [{"Type": "dz\\rocks\\stone2.p3d", "Position": [20, 5, 20], "Orientation": [0, 0, 0], "Scale": 1, "Flags": 0}],
            "EditorHiddenObjects": [{"Type": "", "ModelName": "dz\\plants\\tree\\t_a.p3d", "Position": [1, 2, 3], "Flags": 0}]}"#;
        std::fs::write(dir.join("spawner").join("rocks.json"), spawner).unwrap();
        std::fs::write(dir.join("editorfiles").join("base.dze"), dze).unwrap();
        // The Loader reads folders in EditorFiles too.
        std::fs::create_dir_all(dir.join("editorfiles").join("town")).unwrap();
        std::fs::write(dir.join("editorfiles").join("town").join("square.dze"), dze).unwrap();
        std::fs::write(dir.join("editorfiles").join("notes.txt"), b"x").unwrap();
        std::fs::write(dir.join("editorfiles").join("dzwe_objects.dze"), dze).unwrap();
        std::fs::write(dir.join("cfggameplay.json"), br#"{"WorldsData": {"objectSpawnersArr": ["$mission:spawner\\rocks.json", "gone.json", "dzwe_objects.json"]}}"#).unwrap();

        // Read from the folder and from a mission the project holds, the same files come.
        let on_disk = MissionObjects::read_folder(&dir);
        assert!(MissionObjects::in_folder(&dir));
        let names: Vec<&str> = on_disk.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["rocks", "base", "square"]);
        assert_eq!(on_disk.missing, ["gone.json"]);
        assert_eq!(on_disk.own.len(), 2, "{:?}", on_disk.own);
        let held = MissionObjects::of_mission(&crate::mission::Mission::load(&dir).unwrap());
        assert_eq!(held.files, on_disk.files);
        assert_eq!((held.missing, held.own.len()), (on_disk.missing.clone(), 2));
        let _ = std::fs::remove_dir_all(&dir);

        assert!(is_object_file(spawner) && is_object_file(dze));
        assert!(!is_object_file(br#"{"version": 1, "roads": []}"#) && !is_object_file(b"not json"));

        // Each file goes into a layer of its own; what files hide comes back to be hidden.
        let mut w = World::new(WorldMeta::new("enoch", 64, 8.0), 15.0);
        let db = ModelDb::new(std::env::temp_dir().join("dzwe-no-models"));
        let broken = ObjectFile { name: "broken".into(), bytes: b"{".to_vec() };
        let mut files = on_disk.files.clone();
        files.push(broken);
        let (report, hidden) = import_object_files(&files, &mut w, &db, &AssetIndex::default(), None);
        assert_eq!(report.iter().map(|r| r.objects).collect::<Vec<_>>(), [1, 1, 1, 0]);
        assert!(report[3].error.is_some() && report[1].other_map.is_none());
        assert_eq!(hidden.len(), 2);
        let layers: Vec<String> = w.objects.iter().map(|(_, o)| w.object_layer(o).unwrap().name.clone()).collect();
        assert_eq!(layers, ["rocks", "base", "square"]);

        // A file made on another map says so.
        w.meta.map_id = "DZWE_chernarusplus".into();
        let (report, _) = import_object_files(&on_disk.files[1..], &mut w, &db, &AssetIndex::default(), None);
        assert_eq!(report[0].other_map.as_deref(), Some("enoch"));
    }

    #[test]
    fn round_trip_object_spawner_and_dze() {
        let mut w = World::new(WorldMeta::new("TestMap", 64, 8.0), 15.0);
        let mut classes = ClassIndex::default();
        classes.add_config(
            r#"
            class CfgVehicles {
                class HouseNoDestruct;
                class Land_Mil_GuardHouse : HouseNoDestruct {
                    scope = 2;
                    model = "\DZ\structures\military\houses\mil_guardhouse.p3d";
                };
            };
            "#,
        );
        classes.finish();
        let assets = AssetIndex::default();
        let db = ModelDb::new(std::env::temp_dir().join("dzwe-no-models"));
        // The game gives the place of the centre of a model, 2.3 m up in this one.
        db.know(r"dz\structures\military\houses\mil_guardhouse.p3d", crate::model_info::ModelInfo { known: true, center: [-1.6, 2.3, 0.4], ..Default::default() });
        let m1 = w.objects.intern("dz\\structures\\military\\houses\\mil_guardhouse.p3d");
        let m2 = w.objects.intern("dz\\plants\\tree\\t_piceaAbies_2s.p3d");
        let o1 = Obj { x: 100.0, z: 200.0, elevation: 1.5, yaw: 45.0, pitch: 10.0, roll: -5.0, scale: 1.2, model: m1, flags: 0 };
        let o2 = Obj { x: 110.0, z: 210.0, elevation: 0.0, yaw: 180.0, pitch: 0.0, roll: 0.0, scale: 0.9, model: m2, flags: 0 };

        // Object Spawner JSON: building uses class name, plant uses P3D path.
        let json = write_dayz_objects(&w, &db, &[&o1, &o2], DayzObjectFormat::ObjectSpawnerJson, true, Some(&classes)).unwrap();
        let file: Value = serde_json::from_str(&json).unwrap();
        let up = file["Objects"][0]["pos"][1].as_f64().unwrap() as f32 - (w.height.sample(100.0, 200.0) + 1.5 - w.meta.sea_level);
        assert!(up > 2.0 && up < 3.5, "the centre is written, not the origin: {up}");
        assert!(json.contains("\"Land_Mil_GuardHouse\""), "{json}");
        assert!(json.contains("DZ\\\\plants\\\\tree\\\\t_piceaabies_2s.p3d"), "{json}");
        assert!(json.contains("\"enableCEPersistency\": true"), "{json}");

        let (back, missing) = parse_dayz_objects(json.as_bytes(), &mut w, &db, &assets, Some(&classes)).unwrap();
        assert!(missing.is_empty(), "{missing:?}");
        assert_eq!(back.len(), 2);
        assert!((back[0].x - 100.0).abs() < 1e-4 && (back[0].z - 200.0).abs() < 1e-4);
        assert!((back[0].elevation - 1.5).abs() < 1e-4);
        assert!((back[0].yaw - 45.0).abs() < 1e-4 && (back[0].pitch - 10.0).abs() < 1e-4 && (back[0].roll - (-5.0)).abs() < 1e-4);
        assert!((back[0].scale - 1.2).abs() < 1e-4);

        // DayZ Editor .dze round-trip.
        let dze = write_dayz_objects(&w, &db, &[&o1], DayzObjectFormat::Dze, false, Some(&classes)).unwrap();
        assert!(dze.contains("\"EditorObjects\"") && dze.contains("\"MapName\": \"TestMap\""), "{dze}");
        let (back_dze, missing_dze) = parse_dayz_objects(dze.as_bytes(), &mut w, &db, &assets, Some(&classes)).unwrap();
        // Hidden objects of the map, in the fields the Loader reads.
        let hidden = [HiddenObject { kind: String::new(), model: r"dz\structures\a.p3d".into(), position: [1.0, 2.0, 3.0] }];
        let with_hidden = write_dze(&w, &db, &[&o1], &hidden, false, false, None).unwrap();
        let file: Value = serde_json::from_slice(&with_hidden).unwrap();
        assert_eq!(file["EditorHiddenObjects"][0]["Position"], serde_json::json!([1.0, 2.0, 3.0]));
        assert!(file.get("EditorDeletedObjects").is_none() && file["CameraTracks"].is_array());
        assert_eq!(parse_hidden(&with_hidden), hidden);
        // The binary form holds the same, and reads back as the JSON form does.
        let binary = write_dze(&w, &db, &[&o1], &hidden, true, true, Some(&classes)).unwrap();
        assert!(binary.starts_with(b"\x0c\0\0\0EditorBinned") && binary.len() < write_dze(&w, &db, &[&o1], &hidden, true, false, Some(&classes)).unwrap().len());
        assert_eq!(parse_hidden(&binary), hidden);
        let back: Value = binary_dze(&binary).unwrap().unwrap();
        assert_eq!((back["MapName"].as_str(), back["EditorObjects"][0]["Type"].as_str(), back["EditorObjects"][0]["Flags"].as_i64()), (Some("TestMap"), Some("Land_Mil_GuardHouse"), Some(DZE_PERSISTENCE as i64)));
        let (from_binary, _) = parse_dayz_objects(&binary, &mut w, &db, &assets, Some(&classes)).unwrap();
        let (from_json, _) = parse_dayz_objects(dze.as_bytes(), &mut w, &db, &assets, Some(&classes)).unwrap();
        assert_eq!(from_binary, from_json);
        assert!(missing_dze.is_empty(), "{missing_dze:?}");
        assert_eq!(back_dze.len(), 1);
        assert!((back_dze[0].elevation - 1.5).abs() < 1e-4);
        assert!((back_dze[0].pitch - 10.0).abs() < 1e-4 && (back_dze[0].roll - (-5.0)).abs() < 1e-4);
    }

    /// Objects named by their P3D path go to `CreateStaticObjectUsingP3D`, which takes radians and
    /// the place less the centre of the model, not turned: the DayZ Editor saves them so. A power
    /// plant saved on Chernarus had its buildings turned by 0.47 instead of 27 degrees, and the
    /// three parts of its hall (one origin, centres 45 m apart) stood apart.
    #[test]
    fn p3d_objects_have_radians_and_the_centre_not_turned() {
        let mut w = World::new(WorldMeta::new("TestMap", 64, 8.0), 15.0);
        let assets = AssetIndex::default();
        let db = ModelDb::new(std::env::temp_dir().join("dzwe-no-models"));
        let parts = [(r"dz\structures_sakhal\a\hall_left.p3d", [-45.6, 7.2, 0.5]), (r"dz\structures_sakhal\a\hall_right.p3d", [45.4, 8.7, 1.6])];
        let rock = r"dz\rocks\stone2.p3d";
        for (p, center) in parts.iter().copied().chain([(rock, [0.6, 3.5, -1.0])]) {
            db.know(p, crate::model_info::ModelInfo { known: true, center, ..Default::default() });
        }
        // As the DayZ Editor writes them: GetPosition (origin and the turned centre) less the
        // centre, and the angles in radians.
        let (yaw, ground) = (27f32, w.height.sample(100.0, 200.0) - w.meta.sea_level);
        let m = crate::objects::rotation(yaw, 0.0, 0.0, 1.0);
        let objects: Vec<String> = parts
            .iter()
            .map(|(p, c)| {
                let turned = |k: usize| m[0][k] * c[0] + m[1][k] * c[1] + m[2][k] * c[2];
                let pos = [100.0 + turned(0) - c[0], ground + turned(1) - c[1], 200.0 + turned(2) - c[2]];
                format!(r#"{{"Type": "{}", "Position": {pos:?}, "Orientation": [{}, 0, 0], "Scale": 1, "Flags": 0}}"#, p.replace('\\', "\\\\"), yaw.to_radians())
            })
            .collect();
        let dze = format!(r#"{{"MapName": "TestMap", "EditorObjects": [{}]}}"#, objects.join(","));
        let (back, missing) = parse_dayz_objects(dze.as_bytes(), &mut w, &db, &assets, None).unwrap();
        assert!(missing.is_empty(), "{missing:?}");
        for o in &back {
            assert!((o.yaw - yaw).abs() < 1e-3, "{o:?}");
            assert!((o.x - 100.0).abs() < 1e-3 && (o.z - 200.0).abs() < 1e-3 && o.elevation.abs() < 1e-3, "the parts share their origin: {o:?}");
        }
        // Written back the same way, in both formats (the Object Spawner takes P3D paths of plants
        // and rocks only).
        let text = write_dayz_objects(&w, &db, &back.iter().collect::<Vec<_>>(), DayzObjectFormat::Dze, false, None).unwrap();
        let (again, _) = parse_dayz_objects(text.as_bytes(), &mut w, &db, &assets, None).unwrap();
        assert_eq!(again.len(), 2);
        for (a, b) in again.iter().zip(&back) {
            assert!((a.x - b.x).abs() < 1e-3 && (a.z - b.z).abs() < 1e-3 && (a.yaw - b.yaw).abs() < 1e-3, "{a:?} {b:?}");
        }
        let v: Value = serde_json::from_str(&text).unwrap();
        assert!((v["EditorObjects"][0]["Orientation"][0].as_f64().unwrap() as f32 - yaw.to_radians()).abs() < 1e-5, "{text}");
        let o = Obj { pitch: 5.0, model: w.objects.intern(rock), ..back[0] };
        let text = write_dayz_objects(&w, &db, &[&o], DayzObjectFormat::ObjectSpawnerJson, false, None).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert!((v["Objects"][0]["ypr"][1].as_f64().unwrap() as f32 + 5f32.to_radians()).abs() < 1e-5, "{text}");
        let (again, _) = parse_dayz_objects(text.as_bytes(), &mut w, &db, &assets, None).unwrap();
        assert!((again[0].x - 100.0).abs() < 1e-3 && (again[0].pitch - 5.0).abs() < 1e-3 && again[0].elevation.abs() < 1e-3, "{:?}", again[0]);
    }
}
