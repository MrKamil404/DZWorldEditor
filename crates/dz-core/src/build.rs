//! Finds DayZ Tools and the game, packs the map and starts a local test session.
use crate::{road_net::packing, Job};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct ToolPaths {
    pub work_drive: PathBuf,
    pub dayz_tools: PathBuf,
    pub dayz: PathBuf,
    /// Private key (`.biprivatekey`) the built PBOs are signed with; empty leaves them unsigned.
    #[serde(default)]
    pub sign_key: PathBuf,
    /// Folder the user chose to mount as the work drive; empty takes the one of DayZ Tools.
    #[serde(default)]
    pub work_folder: PathBuf,
}

#[cfg(windows)]
fn hide(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
fn hide(c: &mut Command) -> &mut Command {
    c
}

fn reg_value(key: &str, value: &str) -> Option<String> {
    let out = hide(Command::new("reg").args(["query", key, "/v", value])).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.trim_start().to_ascii_lowercase().starts_with(&value.to_ascii_lowercase()))?;
    let (_, v) = line.split_once("REG_SZ")?;
    Some(v.trim().to_string())
}

fn steam_libraries() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Some(steam) = reg_value("HKCU\\Software\\Valve\\Steam", "SteamPath") else { return out };
    let steam = PathBuf::from(steam);
    out.push(steam.clone());
    if let Ok(text) = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")) {
        for l in text.lines() {
            if l.trim_start().starts_with("\"path\"") {
                if let Some(v) = l.split('"').nth(3) {
                    out.push(PathBuf::from(v.replace("\\\\", "\\")));
                }
            }
        }
    }
    out
}

/// Best guess of where everything is; every field may be corrected in the settings.
pub fn detect() -> ToolPaths {
    let mut p = ToolPaths { work_drive: PathBuf::from("P:\\"), ..Default::default() };
    if let Some(v) = reg_value("HKCU\\Software\\bohemia interactive\\Dayz Tools", "path") {
        p.dayz_tools = PathBuf::from(v);
    }
    let libraries = steam_libraries();
    for lib in &libraries {
        let c = lib.join("steamapps/common");
        if !p.dayz_tools.join("Bin/AddonBuilder/AddonBuilder.exe").is_file() && c.join("DayZ Tools/Bin/AddonBuilder/AddonBuilder.exe").is_file() {
            p.dayz_tools = c.join("DayZ Tools");
        }
        if !p.dayz.join("DayZDiag_x64.exe").is_file() && c.join("DayZ/DayZDiag_x64.exe").is_file() {
            p.dayz = c.join("DayZ");
        }
    }
    p
}

/// The folder DayZ Tools mounts as the work drive, from the text of its `settings.ini`
/// (`path=` in `[ProjectDrive]`).
fn project_drive(ini: &str) -> Option<PathBuf> {
    let mut inside = false;
    for l in ini.lines().map(str::trim) {
        if l.starts_with('[') {
            inside = l.eq_ignore_ascii_case("[ProjectDrive]");
        } else if let (true, Some((key, value))) = (inside, l.split_once('=')) {
            let value = value.trim().trim_matches('"');
            if key.trim().eq_ignore_ascii_case("path") && !value.is_empty() {
                return Some(value.into());
            }
        }
    }
    None
}

/// The letter of a path that is a whole drive (`P:\`), which a folder can be mounted as.
fn drive_letter(path: &Path) -> Option<char> {
    let text = path.to_string_lossy();
    let mut c = text.trim_end_matches(['\\', '/']).chars();
    match (c.next(), c.next(), c.next()) {
        (Some(l), Some(':'), None) if l.is_ascii_alphabetic() => Some(l.to_ascii_uppercase()),
        _ => None,
    }
}

impl ToolPaths {
    /// Finds everything again, keeping what the user chose and cannot be found.
    pub fn detect_again(&mut self) {
        let found = detect();
        *self = ToolPaths { sign_key: std::mem::take(&mut self.sign_key), work_folder: std::mem::take(&mut self.work_folder), ..found };
    }
    /// Looks for DayZ Tools and the game where the set folder does not hold them. What is not
    /// found, and the work drive once it is set, stay as they are.
    pub fn find_missing(&mut self) {
        if self.has_tools() && self.has_game() && !self.work_drive.as_os_str().is_empty() {
            return;
        }
        let found = detect();
        if !self.has_game() && found.has_game() {
            self.dayz = found.dayz.clone();
        }
        if !self.has_tools() && (found.has_tools() || self.dayz_tools.as_os_str().is_empty()) {
            self.dayz_tools = found.dayz_tools.clone();
        }
        if self.work_drive.as_os_str().is_empty() {
            self.work_drive = found.work_drive;
        }
    }
    pub fn has_tools(&self) -> bool {
        self.addon_builder().is_file()
    }
    pub fn has_game(&self) -> bool {
        self.diag().is_file()
    }
    pub fn work_drive_mounted(&self) -> bool {
        self.work_drive.is_dir()
    }
    /// True when the work drive is a drive letter, so a folder can be mounted as it.
    pub fn can_mount(&self) -> bool {
        drive_letter(&self.work_drive).is_some()
    }
    /// The folder to mount as the work drive: the one the user chose, the one set in DayZ Tools,
    /// or the `DayZ Projects` folder DayZ Tools uses when none is set. Only one that exists.
    pub fn mount_folder(&self) -> Option<PathBuf> {
        let ini = std::fs::read(self.dayz_tools.join("settings.ini")).ok();
        let set = ini.and_then(|b| project_drive(&String::from_utf8_lossy(&b)));
        let documents = ["OneDrive", "USERPROFILE"].into_iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join("Documents").join("DayZ Projects"));
        let letter = drive_letter(&self.work_drive);
        [Some(self.work_folder.clone()), set].into_iter().flatten().chain(documents)
            .find(|f| !f.as_os_str().is_empty() && (letter.is_none() || drive_letter(f) != letter) && f.is_dir())
    }
    /// Mounts a folder as the work drive until Windows restarts, the way DayZ Tools does it
    /// (`subst`). Its own `WorkDrive.exe` is not used: it asks questions in a console window.
    pub fn mount(&self, folder: &Path) -> Result<()> {
        let letter = drive_letter(&self.work_drive).context("The work drive is not a drive letter")?;
        ensure!(folder.is_dir(), "{} is not a folder", folder.display());
        // `subst` takes a folder without the slash at its end, but a whole drive only with it.
        let source = match drive_letter(folder) {
            Some(l) => format!("{l}:\\"),
            None => folder.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\"),
        };
        let status = hide(Command::new("subst").arg(format!("{letter}:")).arg(source)).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
        ensure!(status.success() && self.work_drive_mounted(), "Windows could not mount {} as {letter}:", folder.display());
        Ok(())
    }
    pub fn sign_tool(&self) -> PathBuf {
        self.dayz_tools.join("Bin/DsUtils/DSSignFile.exe")
    }
    pub fn addon_builder(&self) -> PathBuf {
        self.dayz_tools.join("Bin/AddonBuilder/AddonBuilder.exe")
    }
    pub fn cfg_convert(&self) -> PathBuf {
        self.dayz_tools.join("Bin/CfgConvert/CfgConvert.exe")
    }
    pub fn navmesh_generator(&self) -> PathBuf {
        self.dayz_tools.join("Bin/NavMeshGenerator/NavMeshGenerator_x64.exe")
    }
    pub fn diag(&self) -> PathBuf {
        self.dayz.join("DayZDiag_x64.exe")
    }
    /// Problems to show the user before building.
    pub fn check(&self) -> Vec<String> {
        let mut v = Vec::new();
        if !self.work_drive_mounted() {
            v.push(format!("Work drive {} is not mounted", self.work_drive.display()));
        }
        if !self.has_tools() {
            v.push("AddonBuilder.exe not found; set the DayZ Tools folder".into());
        }
        if !self.has_game() {
            v.push("DayZDiag_x64.exe not found; set the DayZ folder".into());
        }
        v
    }
}

/// Runs a tool, writing what it prints into the log. Cancel stops it at once, also while the
/// tool prints nothing for a long time (AddonBuilder binarising a big world).
fn stream(mut cmd: Command, job: &Job) -> Result<i32> {
    let mut child = hide(cmd.stdout(Stdio::piped()).stderr(Stdio::piped())).spawn().context("Could not start the tool")?;
    let readers: Vec<_> = [child.stdout.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|e| Box::new(e) as Box<dyn std::io::Read + Send>)]
        .into_iter()
        .flatten()
        .map(|r| {
            let j = job.clone();
            std::thread::spawn(move || {
                for l in BufReader::new(r).lines().map_while(Result::ok) {
                    j.log(l);
                }
            })
        })
        .collect();
    let status = loop {
        if job.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Cancelled");
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    for r in readers {
        let _ = r.join();
    }
    Ok(status.code().unwrap_or(-1))
}

pub fn mod_folder(paths: &ToolPaths, id: &str) -> PathBuf {
    paths.work_drive.join("Mods").join(format!("@{id}"))
}

/// Folders of the export packed each into a PBO of its own; `surfaces` holds the map's own
/// and changed surfaces (CfgSurfaces) when it has any. The generated roads have folders of
/// their own beside these (`road_net::packing`), and `generated_snow` holds the snow on
/// buildings (`snow`).
pub const MAP_PARTS: [&str; 10] = ["world", "data", "navmesh", "surfaces", "ce", crate::snow::FOLDER, crate::underground::FOLDER, crate::ponds::FOLDER, crate::hydro_dam::FOLDER, crate::town_signs::FOLDER];

/// The biggest PBO the game can use.
const PBO_LIMIT: u64 = 2 * 1024 * 1024 * 1024;

fn has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some())
}

/// A folder of the work drive packed with the map into a PBO of its own: buildings and other
/// content of the map's mod.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct BuildFolder {
    /// Relative to the work drive, e.g. `MyMap\structures`; it is also the PBO prefix.
    pub folder: String,
    pub enabled: bool,
    /// Binarised with AddonBuilder (models, configs); off packs the files as they are, for
    /// models that are binarised already.
    pub binarize: bool,
}

impl BuildFolder {
    pub fn new(folder: &str) -> Self {
        Self { folder: normalize(folder), enabled: true, binarize: true }
    }
    /// The PBO's file name without `.pbo`: the part after the map's folder, or the whole path.
    pub fn pbo_name(&self, id: &str) -> String {
        let f = normalize(&self.folder);
        let inside = f.len() > id.len() + 1 && f[..id.len()].eq_ignore_ascii_case(id) && f.as_bytes()[id.len()] == b'\\';
        let name = if inside { &f[id.len() + 1..] } else { &f[..] };
        name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
    }
}

fn normalize(folder: &str) -> String {
    folder.trim().replace('/', "\\").trim_matches('\\').to_string()
}

/// The folder of the work drive for a normalised prefix. A prefix that leaves the work drive
/// (`..`, a drive letter) is refused, so a build never packs files from elsewhere.
fn work_folder(work_drive: &Path, prefix: &str) -> Result<PathBuf> {
    let mut path = work_drive.to_path_buf();
    for part in prefix.split('\\') {
        ensure!(!part.is_empty() && part != "." && part != ".." && !part.contains(':'), "The build folder {prefix} is not inside the work drive");
        path.push(part);
    }
    Ok(path)
}

/// Folders inside `P:\<id>` that the export does not write, which may hold buildings and other
/// content of the mod, as `<id>\<folder>`.
pub fn mod_folders(work_drive: &Path, id: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(work_drive.join(id)) else { return Vec::new() };
    let mut out: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.') && !MAP_PARTS.iter().any(|p| p.eq_ignore_ascii_case(n)) && !packing::is_folder(n) && !n.eq_ignore_ascii_case("source"))
        .map(|n| format!("{id}\\{n}"))
        .collect();
    out.sort_by_key(|n| n.to_ascii_lowercase());
    out
}

/// Runs AddonBuilder on `source`, writing its PBO into `out`.
fn addon_builder(paths: &ToolPaths, source: &Path, out: &Path, prefix: &str, temp: &Path, include: &Path, job: &Job) -> Result<i32> {
    let tools_dir = paths.dayz_tools.to_string_lossy();
    let tools_dir = tools_dir.trim_end_matches(['\\', '/']);
    let mut c = Command::new(paths.addon_builder());
    c.current_dir(&paths.work_drive)
        .arg(source)
        .arg(out)
        .arg(format!("-prefix={prefix}"))
        .arg(format!("-temp={}", temp.display()))
        .arg(format!("-project={}", paths.work_drive.display()))
        .arg(format!("-include={}", include.display()))
        .arg(format!("-toolsDirectory={tools_dir}"))
        .arg("-binarizeFullLogs")
        .arg("-clear");
    let code = stream(c, job)?;
    if job.cancelled() {
        bail!("Cancelled");
    }
    Ok(code)
}

/// Binarises what the export wrote in `P:\<id>` with AddonBuilder, one PBO per folder, into
/// `P:\Mods\@<id>\Addons`, then the folders of `extra` that are switched on. Anything else in
/// `P:\<id>` is left alone.
///
/// The PBOs are built and signed in a folder of their own and only put into `Addons` when all
/// of them are done, so a failed or cancelled build leaves the mod as the last good build left
/// it, never half old and half new.
pub fn build_pbo(paths: &ToolPaths, id: &str, extra: &[BuildFolder], job: &Job) -> Result<PathBuf> {
    let root = paths.work_drive.join(id);
    ensure!(root.join("world").is_dir(), "Export the map first: {} does not exist", root.join("world").display());
    build_mod(paths, id, extra, true, job)
}

/// What the last build of a map was made from, kept after the build so Play can tell whether
/// the map has to be built again. It is kept in the build's temporary folder on the work drive
/// (`P:\temp\dzwe_<id>`), outside the mod, so it never goes to players.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct BuildStamp {
    /// The editor version that built it: a newer one may export the map otherwise.
    pub version: String,
    /// `project::build_fingerprint` of the world that was built.
    pub world: String,
    /// The files that were packed (names, sizes and times), so a file changed on the work drive
    /// (an export, a navmesh, a building of a packed folder) counts as a change too.
    pub sources: String,
    /// The PBOs and signatures of the mod as the build left them.
    pub pbos: String,
    /// The key the PBOs were signed with.
    pub sign_key: PathBuf,
}

/// How the last build of a map stands against the map as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildState {
    /// The map has no PBOs yet.
    None,
    /// Nothing that goes into the PBOs changed since the last build.
    Current,
    /// Something that goes into the PBOs changed since the last build.
    Changed,
    /// There are PBOs, but not what they were built from (an older version of the editor built
    /// them, or the stamp was removed).
    Unknown,
}

const STAMP: &str = "last_build.json";

fn stamp_path(paths: &ToolPaths, id: &str) -> PathBuf {
    paths.work_drive.join("temp").join(format!("dzwe_{id}")).join(STAMP)
}

/// Names, sizes and times of the files under the folders, for a quick look at whether any changed.
fn files_digest(roots: &[PathBuf]) -> String {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let name = format!("{rel}\\{}", e.file_name().to_string_lossy().to_ascii_lowercase());
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                walk(&e.path(), &name, out);
            } else {
                let time = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
                out.push(format!("{name}|{}|{time}", meta.len()));
            }
        }
    }
    let mut lines = Vec::new();
    for root in roots {
        walk(root, &root.to_string_lossy().to_ascii_lowercase(), &mut lines);
    }
    lines.sort();
    crate::fsutil::digest(&[lines.join("\n").as_bytes()])
}

/// The folders a build of the map packs: the parts of the export, its road folders and the
/// folders of `extra` that are switched on.
fn packed_folders(paths: &ToolPaths, id: &str, extra: &[BuildFolder]) -> Vec<PathBuf> {
    let root = paths.work_drive.join(id);
    let mut out: Vec<PathBuf> = MAP_PARTS.iter().map(|p| root.join(p)).chain(packing::folders(&root).iter().map(|r| root.join(r))).collect();
    out.extend(extra.iter().filter(|f| f.enabled && !normalize(&f.folder).is_empty()).filter_map(|f| work_folder(&paths.work_drive, &normalize(&f.folder)).ok()));
    out
}

/// What is in the mod now, against `world` (a `project::build_fingerprint`).
fn current_stamp(paths: &ToolPaths, id: &str, extra: &[BuildFolder], world: &str) -> BuildStamp {
    BuildStamp {
        version: env!("CARGO_PKG_VERSION").to_string(),
        world: world.to_string(),
        sources: files_digest(&packed_folders(paths, id, extra)),
        pbos: files_digest(&[mod_folder(paths, id).join("Addons")]),
        sign_key: paths.sign_key.clone(),
    }
}

/// Keeps what the build just made was made from; `world` is the `project::build_fingerprint` of
/// the world built.
pub fn stamp_build(paths: &ToolPaths, id: &str, extra: &[BuildFolder], world: &str) -> Result<()> {
    let stamp = current_stamp(paths, id, extra, world);
    crate::fsutil::atomic_write(&stamp_path(paths, id), &serde_json::to_vec_pretty(&stamp)?)
}

/// Forgets the last build, before a new one changes the files it was made from.
pub fn forget_build(paths: &ToolPaths, id: &str) {
    let _ = std::fs::remove_file(stamp_path(paths, id));
}

/// Whether the map has been built, and whether anything that goes into its PBOs changed since:
/// `world` is the `project::build_fingerprint` of the map as it is now.
pub fn build_state(paths: &ToolPaths, id: &str, extra: &[BuildFolder], world: &str) -> BuildState {
    let addons = mod_folder(paths, id).join("Addons");
    let built = std::fs::read_dir(&addons).is_ok_and(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("pbo"))));
    if !built {
        return BuildState::None;
    }
    let Some(last) = std::fs::read(stamp_path(paths, id)).ok().and_then(|b| serde_json::from_slice::<BuildStamp>(&b).ok()) else {
        return BuildState::Unknown;
    };
    let now = current_stamp(paths, id, extra, world);
    if last.version != now.version {
        BuildState::Unknown
    } else if last == now {
        BuildState::Current
    } else {
        BuildState::Changed
    }
}

/// Writes the server mission a test session of the map plays: the project's own mission (with
/// the triggers of its tunnels) when it has one, or else a vanilla mission. When
/// `use_player_start` is true, forces every joining player to teleport to `w.meta.spawn` in
/// `init.c` (and writes `cfgplayerspawnpoints.xml` when using a vanilla mission); when false,
/// leaves the vanilla or mission spawn points in place.
pub fn write_test_mission(paths: &ToolPaths, w: &crate::world::World, use_player_start: bool, job: &Job) -> Result<PathBuf> {
    let id = &w.meta.map_id;
    let spawn = use_player_start.then_some(w.meta.spawn);
    match &w.mission {
        Some(m) => {
            let target = paths.dayz.join("mpmissions").join(format!("dayzOffline.{id}"));
            job.log(format!("Mission: {}", target.display()));
            let mut m = (**m).clone();
            crate::road_net::tunnel::sync_mission_triggers(w, Some(&paths.work_drive), &mut m);
            m.write(&target, false, false)?;
            apply_player_start(&target, spawn)?;
            Ok(target)
        }
        None => prepare_mission_with(paths, id, spawn, job),
    }
}

/// Applies (or removes, when `spawn` is `None`) the editor's Player start teleport in `init.c`
/// inside `mission_dir`.
pub fn apply_player_start(mission_dir: &Path, spawn: Option<[f32; 2]>) -> Result<()> {
    let init = mission_dir.join("init.c");
    if !init.is_file() {
        return Ok(());
    }
    let text = std::fs::read_to_string(&init).with_context(|| init.display().to_string())?;
    let updated = crate::mission::initc::set_player_start(&text, spawn);
    if updated != text {
        crate::fsutil::atomic_write(&init, updated.as_bytes())?;
    }
    Ok(())
}

/// The mod of a project on a world of the game (`@<id>`): what the server and the players load
/// beside the game's own map, the snow on buildings and the folders chosen to be packed. `None`
/// when there is nothing to pack.
pub fn build_game_map_mod(paths: &ToolPaths, id: &str, extra: &[BuildFolder], job: &Job) -> Result<Option<PathBuf>> {
    let snow = has_files(&paths.work_drive.join(id).join(crate::snow::FOLDER));
    let ug = has_files(&paths.work_drive.join(id).join(crate::underground::FOLDER));
    let ponds = has_files(&paths.work_drive.join(id).join(crate::ponds::FOLDER));
    let holes = has_files(&paths.work_drive.join(id).join(crate::holes::FOLDER));
    let dams = has_files(&paths.work_drive.join(id).join(crate::hydro_dam::FOLDER));
    let signs = has_files(&paths.work_drive.join(id).join(crate::town_signs::FOLDER));
    if !snow && !ug && !ponds && !holes && !dams && !signs && !extra.iter().any(|f| f.enabled && !normalize(&f.folder).is_empty()) {
        return Ok(None);
    }
    build_mod(paths, id, extra, false, job)?;
    Ok(Some(mod_folder(paths, id)))
}

/// Packs the mod `@<id>`: the whole map (`whole`), or only what a project on a world of the
/// game adds to it.
fn build_mod(paths: &ToolPaths, id: &str, extra: &[BuildFolder], whole: bool, job: &Job) -> Result<PathBuf> {
    ensure!(paths.addon_builder().is_file(), "AddonBuilder.exe not found");
    let root = paths.work_drive.join(id);
    let live = mod_folder(paths, id).join("Addons");
    std::fs::create_dir_all(&live)?;
    let target = mod_folder(paths, id).join(STAGING);
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target)?;
    let result = build_into(paths, id, extra, whole, &root, &live, &target, job);
    let _ = std::fs::remove_dir_all(&target);
    result
}

/// Where a build puts its PBOs before they go into `Addons`, inside the mod folder so moving
/// them is a rename on the same drive.
const STAGING: &str = ".dzwe_build";
/// Where the PBOs replaced by a build wait until the new ones are all in place.
const REPLACED: &str = ".dzwe_replaced";
/// Per-PBO incremental build cache, kept next to `last_build.json` in `P:\temp\dzwe_<id>`.
const PBO_CACHE: &str = "pbo_cache.json";
/// Maximum number of PBOs built or signed concurrently.
const MAX_PARALLEL_PBOS: usize = 4;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
struct PboCache {
    version: String,
    entries: std::collections::BTreeMap<String, PboCacheEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
struct PboCacheEntry {
    source_digest: String,
    prefix: String,
    binarize: bool,
    pbo_len: u64,
    pbo_mtime_nanos: u128,
    sign_key: PathBuf,
    bisign_name: String,
    bisign_len: u64,
    bisign_mtime_nanos: u128,
}

fn file_meta_stamp(path: &Path) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some((meta.len(), mtime))
}

fn find_bisign(dir: &Path, pbo_file_name: &str) -> Option<(String, u64, u128)> {
    let prefix = format!("{}.", pbo_file_name.to_ascii_lowercase());
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if lower.starts_with(&prefix) && lower.ends_with(".bisign") {
            if let Some((len, mtime)) = file_meta_stamp(&e.path()) {
                return Some((name, len, mtime));
            }
        }
    }
    None
}

fn pbo_cache_path(temp: &Path) -> PathBuf {
    temp.join(PBO_CACHE)
}

fn load_pbo_cache(temp: &Path) -> PboCache {
    std::fs::read(pbo_cache_path(temp))
        .ok()
        .and_then(|b| serde_json::from_slice::<PboCache>(&b).ok())
        .filter(|c| c.version == env!("CARGO_PKG_VERSION"))
        .unwrap_or_else(|| PboCache { version: env!("CARGO_PKG_VERSION").to_string(), entries: Default::default() })
}

fn save_pbo_cache(temp: &Path, cache: &PboCache) {
    if let Ok(bytes) = serde_json::to_vec_pretty(cache) {
        let _ = crate::fsutil::atomic_write(&pbo_cache_path(temp), &bytes);
    }
}

fn pbo_is_current(
    cache: &PboCache,
    live: &Path,
    mod_dir: &Path,
    pbo_name: &str,
    source_digest: &str,
    prefix: &str,
    binarize: bool,
    sign_key: &Path,
) -> bool {
    let Some(entry) = cache.entries.get(&pbo_name.to_ascii_lowercase()) else {
        return false;
    };
    if entry.source_digest != source_digest || !entry.prefix.eq_ignore_ascii_case(prefix) || entry.binarize != binarize || entry.sign_key != sign_key {
        return false;
    }
    let pbo_path = live.join(pbo_name);
    let Some((len, mtime)) = file_meta_stamp(&pbo_path) else {
        return false;
    };
    if len == 0 || len != entry.pbo_len || mtime != entry.pbo_mtime_nanos {
        return false;
    }
    if !sign_key.as_os_str().is_empty() {
        if entry.bisign_name.is_empty() {
            return false;
        }
        let Some((slen, smtime)) = file_meta_stamp(&live.join(&entry.bisign_name)) else {
            return false;
        };
        if slen != entry.bisign_len || smtime != entry.bisign_mtime_nanos {
            return false;
        }
        let pub_key = public_key(sign_key);
        if pub_key.is_file() {
            let dst_key = mod_dir.join("Keys").join(pub_key.file_name().unwrap_or_default());
            if !dst_key.is_file() {
                return false;
            }
        }
    }
    true
}

/// Returns `true` when `dir` only contains plain data files plus an optional top-level
/// `config.cpp` (no `.p3d`, `.wrp`, `.rvmat`, `.rtm`, `.fsm`, `.bikb`, `.ext`, or nested configs),
/// so it can be packed directly with `CfgConvert` + streaming `pbo::pack` instead of copying
/// everything through `AddonBuilder`.
fn can_pack_fast(dir: &Path) -> bool {
    fn walk(dir: &Path, depth: usize) -> bool {
        let Ok(rd) = std::fs::read_dir(dir) else { return false };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { return false };
            if ft.is_dir() {
                if !walk(&e.path(), depth + 1) {
                    return false;
                }
            } else {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if depth > 0 && name == "config.cpp" {
                    return false;
                }
                let ext = name.rsplit_once('.').map(|(_, x)| x).unwrap_or("");
                if matches!(ext, "p3d" | "wrp" | "rvmat" | "rtm" | "fsm" | "bikb" | "ext") {
                    return false;
                }
            }
        }
        true
    }
    walk(dir, 0)
}

/// Compiles `src_cpp` into `dst_bin` using DayZ Tools `CfgConvert.exe`. Returns `Ok(true)` if
/// compiled, `Ok(false)` if `CfgConvert.exe` is unavailable or failed (caller should fall back to
/// `AddonBuilder`).
fn rapify_config(paths: &ToolPaths, src_cpp: &Path, dst_bin: &Path, job: &Job) -> Result<bool> {
    let tool = paths.cfg_convert();
    if !tool.is_file() {
        return Ok(false);
    }
    if let Some(parent) = dst_bin.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut c = Command::new(tool);
    c.current_dir(&paths.work_drive)
        .arg("-bin")
        .arg("-dst")
        .arg(dst_bin)
        .arg(src_cpp);
    let code = stream(c, job)?;
    Ok(code == 0 && dst_bin.metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
}

/// Packs `source` directly using streaming `pbo::pack_with_overrides`, compiling a top-level
/// `config.cpp` with `CfgConvert.exe` when present. Returns `Ok(false)` to fall back to
/// `AddonBuilder`.
fn try_fast_pack(paths: &ToolPaths, source: &Path, pbo: &Path, prefix: &str, work_temp: &Path, job: &Job) -> Result<bool> {
    if !can_pack_fast(source) {
        return Ok(false);
    }
    let top_cfg = source.join("config.cpp");
    if top_cfg.is_file() {
        let compiled = work_temp.join("config.bin");
        if !rapify_config(paths, &top_cfg, &compiled, job)? {
            return Ok(false);
        }
        crate::pbo::pack_with_overrides(source, pbo, prefix, &["config.cpp"], &[("config.bin", &compiled)])?;
    } else {
        crate::pbo::pack(source, pbo, prefix)?;
    }
    Ok(true)
}

fn dir_total_bytes(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_total_bytes(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

struct BuildTask {
    name: String,
    pbo_file: String,
    prefix: String,
    source: PathBuf,
    source_digest: String,
    binarize: bool,
    allow_fast_pack: bool,
    /// Relative scheduling weight (heavier parts start first to avoid tail latency).
    weight: u64,
}

#[allow(clippy::too_many_arguments)]
fn build_into(paths: &ToolPaths, id: &str, extra: &[BuildFolder], whole: bool, root: &Path, live: &Path, target: &Path, job: &Job) -> Result<PathBuf> {
    let temp = paths.work_drive.join("temp").join(format!("dzwe_{id}"));
    std::fs::create_dir_all(&temp)?;
    // AddonBuilder only copies listed extensions.
    let include = temp.join("include.lst");
    crate::fsutil::atomic_write_if_changed(
        &include,
        b"*.paa;*.rvmat;*.wrp;*.nm;*.xml;*.bin;*.cfg;*.hpp;*.csv;*.json;*.txt;*.layout;*.emat;*.edds;*.ptc;*.bisurf;*.ogg;*.wss;*.lip;*.c;*.map",
    )?;
    // PBOs of the mod that go when the build is put in place, with their signatures.
    // Earlier versions packed the whole map into one PBO, which would now load twice.
    let mut obsolete = vec![format!("{id}.pbo")];
    let roads = if whole { packing::folders(root) } else { Vec::new() };
    // Roads taken out of the map, or packed into fewer PBOs, must not stay in the mod.
    for e in std::fs::read_dir(live)?.flatten() {
        let pbo = e.path();
        let stem = pbo.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if pbo.extension().is_some_and(|x| x.eq_ignore_ascii_case("pbo")) && packing::is_folder(&stem) && !roads.iter().any(|r| r.eq_ignore_ascii_case(&stem)) {
            obsolete.push(e.file_name().to_string_lossy().to_string());
        }
    }
    let own: &[&str] = if whole { &MAP_PARTS } else { &[crate::snow::FOLDER, crate::underground::FOLDER, crate::ponds::FOLDER, crate::holes::FOLDER, crate::hydro_dam::FOLDER, crate::town_signs::FOLDER] };
    let parts: Vec<&str> = own.iter().copied().chain(roads.iter().map(|r| r.as_str())).collect();

    let mut cache = load_pbo_cache(&temp);
    let mod_dir = mod_folder(paths, id);
    let mut tasks: Vec<BuildTask> = Vec::new();
    let mut active_pbos: Vec<String> = Vec::new();
    let mut skipped_count = 0usize;

    for &part in &parts {
        let source = root.join(part);
        let pbo_file = format!("{part}.pbo");
        if !has_files(&source) {
            // Surfaces or a mission removed from the project must not stay in the mod.
            if part == "surfaces" || part == "ce" || part == crate::snow::FOLDER || part == crate::underground::FOLDER || part == crate::ponds::FOLDER || part == crate::holes::FOLDER || part == crate::hydro_dam::FOLDER || part == crate::town_signs::FOLDER {
                obsolete.push(pbo_file);
            }
            continue;
        }
        active_pbos.push(pbo_file.clone());
        let prefix = format!("{id}\\{part}");
        let source_digest = files_digest(&[source.clone()]);
        if pbo_is_current(&cache, live, &mod_dir, &pbo_file, &source_digest, &prefix, true, &paths.sign_key) {
            job.log(format!("Skipped {pbo_file} (unchanged)"));
            skipped_count += 1;
            continue;
        }
        // `navmesh` and `ce` contain no models, WRPs or rvmats; pack them directly when possible.
        let allow_fast_pack = part == "navmesh" || part == "ce";
        let weight = dir_total_bytes(&source) + if part == "world" { 256 * 1024 * 1024 } else { 0 };
        tasks.push(BuildTask { name: part.to_string(), pbo_file, prefix, source, source_digest, binarize: true, allow_fast_pack, weight });
    }

    let mut names: Vec<String> = parts.iter().map(|p| p.to_string()).collect();
    for f in extra.iter().filter(|f| f.enabled && !normalize(&f.folder).is_empty()) {
        let prefix = normalize(&f.folder);
        let source = work_folder(&paths.work_drive, &prefix)?;
        if !has_files(&source) {
            job.log(format!("Skipped {}: the folder is empty or missing", source.display()));
            continue;
        }
        let name = f.pbo_name(id);
        ensure!(!names.iter().any(|n| n.eq_ignore_ascii_case(&name)), "Two folders would both be packed as {name}.pbo; rename one of them");
        names.push(name.clone());
        let pbo_file = format!("{name}.pbo");
        active_pbos.push(pbo_file.clone());
        let source_digest = files_digest(&[source.clone()]);
        if pbo_is_current(&cache, live, &mod_dir, &pbo_file, &source_digest, &prefix, f.binarize, &paths.sign_key) {
            job.log(format!("Skipped {pbo_file} (unchanged)"));
            skipped_count += 1;
            continue;
        }
        let weight = dir_total_bytes(&source);
        tasks.push(BuildTask { name, pbo_file, prefix, source, source_digest, binarize: f.binarize, allow_fast_pack: false, weight });
    }

    let first_name = active_pbos.first().cloned().context("Nothing to pack")?;

    // Start the heaviest PBOs first so parallel workers finish closer together.
    tasks.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.name.cmp(&b.name)));

    let mut built_tasks: Vec<(BuildTask, PathBuf)> = Vec::new();
    if !tasks.is_empty() {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(MAX_PARALLEL_PBOS)
            .clamp(1, MAX_PARALLEL_PBOS)
            .min(tasks.len());
        if workers > 1 {
            job.stage(format!("Building {} PBOs ({workers} in parallel)", tasks.len()));
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let first_err: std::sync::Mutex<Option<anyhow::Error>> = std::sync::Mutex::new(None);
        let built_paths: std::sync::Mutex<Vec<(usize, PathBuf)>> = std::sync::Mutex::new(Vec::with_capacity(tasks.len()));

        std::thread::scope(|s| {
            for _ in 0..workers {
                let next = &next;
                let first_err = &first_err;
                let built_paths = &built_paths;
                let tasks = &tasks;
                let temp = &temp;
                let include = &include;
                s.spawn(move || {
                    loop {
                        if job.cancelled() || first_err.lock().unwrap().is_some() {
                            break;
                        }
                        let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(task) = tasks.get(idx) else { break };
                        let res = build_one_pbo(paths, task, target, temp, include, workers == 1, job);
                        match res {
                            Ok(pbo) => {
                                built_paths.lock().unwrap().push((idx, pbo));
                            }
                            Err(e) => {
                                let mut slot = first_err.lock().unwrap();
                                if slot.is_none() {
                                    *slot = Some(e);
                                }
                                break;
                            }
                        }
                    }
                });
            }
        });
        if let Some(e) = first_err.into_inner().unwrap() {
            return Err(e);
        }
        let mut by_idx: std::collections::HashMap<usize, PathBuf> = built_paths.into_inner().unwrap().into_iter().collect();
        for (idx, task) in tasks.into_iter().enumerate() {
            if let Some(pbo) = by_idx.remove(&idx) {
                built_tasks.push((task, pbo));
            }
        }
    }

    let built: Vec<PathBuf> = built_tasks.iter().map(|(_, p)| p.clone()).collect();
    for pbo in &built {
        if pbo.metadata()?.len() > PBO_LIMIT {
            job.log(format!("WARNING: {} is over 2 GB, which is more than the game can use", pbo.display()));
        }
    }
    if !paths.sign_key.as_os_str().is_empty() && !built.is_empty() {
        sign(paths, id, &built, job)?;
    }
    ensure!(!job.cancelled(), "Cancelled");
    publish(target, live, &obsolete)?;

    // Update the per-PBO cache with the newly published files and drop obsolete entries.
    cache.version = env!("CARGO_PKG_VERSION").to_string();
    for obs in &obsolete {
        cache.entries.remove(&obs.to_ascii_lowercase());
    }
    for (task, _) in &built_tasks {
        let live_pbo = live.join(&task.pbo_file);
        if let Some((pbo_len, pbo_mtime_nanos)) = file_meta_stamp(&live_pbo) {
            let (bisign_name, bisign_len, bisign_mtime_nanos) = if !paths.sign_key.as_os_str().is_empty() {
                find_bisign(live, &task.pbo_file).unwrap_or_default()
            } else {
                Default::default()
            };
            cache.entries.insert(
                task.pbo_file.to_ascii_lowercase(),
                PboCacheEntry {
                    source_digest: task.source_digest.clone(),
                    prefix: task.prefix.clone(),
                    binarize: task.binarize,
                    pbo_len,
                    pbo_mtime_nanos,
                    sign_key: paths.sign_key.clone(),
                    bisign_name,
                    bisign_len,
                    bisign_mtime_nanos,
                },
            );
        }
    }
    save_pbo_cache(&temp, &cache);

    if built.is_empty() && skipped_count > 0 {
        job.log(format!("All {skipped_count} PBOs in {} are already up to date", live.display()));
    } else {
        job.log(format!("The new PBOs are in {}", live.display()));
    }
    Ok(live.join(first_name))
}

/// Builds a single PBO into `target/<task.pbo_file>` using an isolated working directory under
/// `temp` so multiple PBOs can be built concurrently without interfering with one another.
fn build_one_pbo(paths: &ToolPaths, task: &BuildTask, target: &Path, temp: &Path, include: &Path, single: bool, job: &Job) -> Result<PathBuf> {
    let pbo = target.join(&task.pbo_file);
    let work_temp = temp.join("work").join(&task.name);
    let _ = std::fs::remove_dir_all(&work_temp);
    std::fs::create_dir_all(&work_temp)?;

    let res = (|| -> Result<()> {
        if !task.binarize {
            if single {
                job.stage(format!("Packing {}", task.prefix));
            }
            crate::pbo::pack(&task.source, &pbo, &task.prefix)?;
            return Ok(());
        }
        if task.allow_fast_pack {
            if single {
                job.stage(format!("Packing {}", task.name));
            }
            if try_fast_pack(paths, &task.source, &pbo, &task.prefix, &work_temp, job)? {
                return Ok(());
            }
        }
        if single {
            job.stage(format!("Binarising {} with AddonBuilder", task.name));
        }
        let out_dir = temp.join("out").join(&task.name);
        let _ = std::fs::remove_dir_all(&out_dir);
        std::fs::create_dir_all(&out_dir)?;
        let code = addon_builder(paths, &task.source, &out_dir, &task.prefix, &work_temp, include, job)?;
        let made = std::fs::read_dir(&out_dir)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pbo")));
        let made = made.with_context(|| format!("AddonBuilder finished with code {code} and produced no PBO of {}; see the log above", task.prefix))?;
        if std::fs::rename(&made, &pbo).is_err() {
            std::fs::copy(&made, &pbo)?;
        }
        let _ = std::fs::remove_dir_all(&out_dir);
        ensure!(pbo.metadata().is_ok_and(|m| m.is_file() && m.len() > 0), "AddonBuilder finished with code {code} and produced no new {}; see the log above", task.pbo_file);
        Ok(())
    })();

    let _ = std::fs::remove_dir_all(&work_temp);
    res?;
    job.log(format!("{} ({:.1} MB)", pbo.display(), pbo.metadata()?.len() as f64 / 1_048_576.0));
    Ok(pbo)
}

/// Puts the files of `staged` into `live`. The PBOs they replace, those named in `obsolete` and
/// the signatures of all of them are moved aside first; if a move fails (DayZ is running and
/// holds a PBO, for example), everything is put back as it was.
fn publish(staged: &Path, live: &Path, obsolete: &[String]) -> Result<()> {
    let incoming: Vec<std::ffi::OsString> = std::fs::read_dir(staged)?.map(|e| e.map(|e| e.file_name())).collect::<std::io::Result<_>>()?;
    let lower = |n: &std::ffi::OsStr| n.to_string_lossy().to_ascii_lowercase();
    // PBOs whose files and signatures in `live` go.
    let gone: Vec<String> = obsolete.iter().map(|n| n.to_ascii_lowercase()).chain(incoming.iter().map(|n| lower(n)).filter(|n| n.ends_with(".pbo"))).collect();
    let replaced = live.parent().unwrap_or(live).join(REPLACED);
    let _ = std::fs::remove_dir_all(&replaced);
    std::fs::create_dir_all(&replaced)?;
    let mut moved_aside: Vec<std::ffi::OsString> = Vec::new();
    let mut moved_in: Vec<std::ffi::OsString> = Vec::new();
    let result = (|| -> Result<()> {
        for e in std::fs::read_dir(live)? {
            let e = e?;
            let name = e.file_name();
            let n = lower(&name);
            let goes = incoming.contains(&name) || gone.iter().any(|g| n == *g || (n.starts_with(&format!("{g}.")) && n.ends_with(".bisign")));
            if goes && e.file_type()?.is_file() {
                std::fs::rename(e.path(), replaced.join(&name)).with_context(|| format!("Could not replace {}; is the game running?", e.path().display()))?;
                moved_aside.push(name);
            }
        }
        for name in &incoming {
            std::fs::rename(staged.join(name), live.join(name)).with_context(|| format!("Could not put {} into {}", name.to_string_lossy(), live.display()))?;
            moved_in.push(name.clone());
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut lost = Vec::new();
        for name in moved_in.iter().rev() {
            if std::fs::rename(live.join(name), staged.join(name)).is_err() {
                lost.push(name.to_string_lossy().to_string());
            }
        }
        for name in moved_aside.iter().rev() {
            if std::fs::rename(replaced.join(name), live.join(name)).is_err() {
                lost.push(name.to_string_lossy().to_string());
            }
        }
        if !lost.is_empty() {
            // The old files stay where they are, for the user to put back.
            bail!("{e:#}. The last good PBOs could not all be put back: they are in {}", replaced.display());
        }
        let _ = std::fs::remove_dir_all(&replaced);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(&replaced);
    Ok(())
}

/// Signatures of a PBO by any key: `<file>.pbo.<key>.bisign`.
fn remove_signatures(pbo: &Path) {
    let (Some(dir), Some(name)) = (pbo.parent(), pbo.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase())) else { return };
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let f = e.file_name().to_string_lossy().to_ascii_lowercase();
        if f.starts_with(&format!("{name}.")) && f.ends_with(".bisign") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The public key (`.bikey`) of a private one: next to it, with the same name.
pub fn public_key(private: &Path) -> PathBuf {
    private.with_extension("bikey")
}

/// Signs the PBOs with the private key of the paths, as servers that check signatures want:
/// each gets its `.bisign`, signatures by other keys go, and the public key is put into
/// `Keys` of the mod for servers to take.
pub fn sign(paths: &ToolPaths, id: &str, pbos: &[PathBuf], job: &Job) -> Result<()> {
    let key = &paths.sign_key;
    ensure!(key.extension().is_some_and(|e| e.eq_ignore_ascii_case("biprivatekey")) && key.is_file(), "The signing key {} is not a .biprivatekey file", key.display());
    ensure!(paths.sign_tool().is_file(), "DSSignFile.exe not found in DayZ Tools (Bin\\DsUtils)");
    if pbos.is_empty() {
        return Ok(());
    }
    job.stage(format!("Signing {} PBOs", pbos.len()));
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(MAX_PARALLEL_PBOS)
        .clamp(1, MAX_PARALLEL_PBOS)
        .min(pbos.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let first_err: std::sync::Mutex<Option<anyhow::Error>> = std::sync::Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..workers {
            let next = &next;
            let first_err = &first_err;
            s.spawn(move || {
                loop {
                    if job.cancelled() || first_err.lock().unwrap().is_some() {
                        break;
                    }
                    let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(pbo) = pbos.get(idx) else { break };
                    let res = (|| -> Result<()> {
                        remove_signatures(pbo);
                        let mut c = Command::new(paths.sign_tool());
                        c.current_dir(pbo.parent().unwrap_or(Path::new("."))).arg(key).arg(pbo);
                        let code = stream(c, job)?;
                        // Named after the authority inside the key, which is usually the key's file name.
                        let file = pbo.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                        let signed = pbo.parent().and_then(|d| std::fs::read_dir(d).ok()).is_some_and(|rd| rd.flatten().any(|e| {
                            let f = e.file_name().to_string_lossy().to_ascii_lowercase();
                            f.starts_with(&format!("{file}.")) && f.ends_with(".bisign")
                        }));
                        ensure!(code == 0 && signed, "DSSignFile finished with code {code} and wrote no signature for {}", pbo.display());
                        Ok(())
                    })();
                    if let Err(e) = res {
                        let mut slot = first_err.lock().unwrap();
                        if slot.is_none() {
                            *slot = Some(e);
                        }
                        break;
                    }
                }
            });
        }
    });
    if let Some(e) = first_err.into_inner().unwrap() {
        return Err(e);
    }
    let public = public_key(key);
    if public.is_file() {
        let keys = mod_folder(paths, id).join("Keys");
        std::fs::create_dir_all(&keys)?;
        std::fs::copy(&public, keys.join(public.file_name().unwrap_or_default()))?;
        job.log(format!("Signed with {}; its public key is in {}", key.display(), keys.display()));
    } else {
        job.log(format!("Signed with {}; no {} next to it to give servers", key.display(), public.display()));
    }
    Ok(())
}

/// Prepares `mpmissions/dayzOffline.<id>` from a vanilla mission with a spawn on the new map.
pub fn prepare_mission(paths: &ToolPaths, id: &str, spawn: [f32; 2], job: &Job) -> Result<PathBuf> {
    prepare_mission_with(paths, id, Some(spawn), job)
}

/// Prepares `mpmissions/dayzOffline.<id>` from a vanilla mission. When `spawn` is `Some`, writes
/// `cfgplayerspawnpoints.xml` at that point and injects a teleport into `init.c`; when `None`,
/// removes any injected teleport from `init.c` and restores vanilla `cfgplayerspawnpoints.xml`
/// from the template if available.
pub fn prepare_mission_with(paths: &ToolPaths, id: &str, spawn: Option<[f32; 2]>, job: &Job) -> Result<PathBuf> {
    let server = paths.dayz.parent().map(|p| p.join("DayZServer").join("mpmissions")).unwrap_or_default();
    let name = format!("dayzOffline.{id}");
    let target = paths.dayz.join("mpmissions").join(&name);
    let find_template = || {
        for dir in [paths.dayz.join("mpmissions"), server.clone()] {
            for t in ["dayzOffline.enoch", "dayzOffline.chernarusplus"] {
                if dir.join(t).join("init.c").is_file() {
                    return Some(dir.join(t));
                }
            }
        }
        None
    };
    if !target.join("init.c").is_file() {
        let template = find_template().context("No vanilla mission (dayzOffline.enoch) found in mpmissions of DayZ or DayZServer")?;
        job.log(format!("Mission template: {}", template.display()));
        copy_mission(&template, &target)?;
    }
    match spawn {
        Some(pos) => write_spawn_points(&target.join("cfgplayerspawnpoints.xml"), pos)?,
        None => {
            if let Some(template) = find_template() {
                let vanilla_spawns = template.join("cfgplayerspawnpoints.xml");
                if vanilla_spawns.is_file() {
                    let _ = std::fs::copy(&vanilla_spawns, target.join("cfgplayerspawnpoints.xml"));
                }
            }
        }
    }
    apply_player_start(&target, spawn)?;
    Ok(target)
}

fn copy_mission(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("storage_") || name.contains("_storage") {
            continue;
        }
        if e.file_type()?.is_dir() {
            copy_mission(&e.path(), &to.join(&name))?;
        } else {
            std::fs::copy(e.path(), to.join(&name))?;
        }
    }
    Ok(())
}

pub fn write_spawn_points(path: &Path, spawn: [f32; 2]) -> Result<()> {
    let group = |tag: &str| format!(
r#"    <{tag}>
        <spawn_params>
            <min_dist_infected>0</min_dist_infected>
            <max_dist_infected>9999</max_dist_infected>
            <min_dist_player>0</min_dist_player>
            <max_dist_player>9999</max_dist_player>
            <min_dist_static>0</min_dist_static>
            <max_dist_static>9999</max_dist_static>
        </spawn_params>
        <generator_params>
            <grid_density>4</grid_density>
            <grid_width>40</grid_width>
            <grid_height>40</grid_height>
            <min_dist_static>0</min_dist_static>
            <max_dist_static>9999</max_dist_static>
            <min_steepness>-45</min_steepness>
            <max_steepness>45</max_steepness>
        </generator_params>
        <generator_posbubbles>
            <pos x="{:.1}" z="{:.1}" />
        </generator_posbubbles>
    </{tag}>
"#, spawn[0], spawn[1]);
    let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\" ?>\n<playerspawnpoints>\n{}{}{}</playerspawnpoints>\n", group("fresh"), group("hop"), group("travel"));
    crate::fsutil::atomic_write(path, text.as_bytes())
}

pub struct Session {
    pub server: std::process::Child,
    pub client: Option<std::process::Child>,
}

/// Writes the local server configuration of the map. The server reads the mission's
/// `cfggameplay.json` (Object Spawner files and gameplay settings) only when it is told to.
pub fn write_server_config(dir: &Path, id: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("serverDZ.cfg");
    let text = format!(
        "hostname = \"DZ World Editor test: {id}\";\npassword = \"\";\npasswordAdmin = \"\";\nmaxPlayers = 4;\nverifySignatures = 0;\nforceSameBuild = 1;\ndisableVoN = 1;\nvonCodecQuality = 7;\ndisable3rdPerson = 0;\ndisableCrosshair = 0;\nserverTime = \"SystemTime\";\nserverTimeAcceleration = 1;\nserverTimePersistent = 0;\nenableCfgGameplayFile = 1;\nguaranteedUpdates = 1;\nloginQueueConcurrentPlayers = 5;\nloginQueueMaxPlayers = 500;\ninstanceId = 1;\nstorageAutoFix = 1;\nallowFilePatching = 1;\nsteamQueryPort = 2305;\nclass Missions\n{{\n\tclass DayZ\n\t{{\n\t\ttemplate = \"dayzOffline.{id}\";\n\t}};\n}};\n"
    );
    crate::fsutil::atomic_write(&path, text.as_bytes())?;
    Ok(path)
}

/// Starts server and optionally a client connected to it.
pub fn launch(paths: &ToolPaths, id: &str, session_dir: &Path, with_client: bool, extra_mods: &str, job: &Job) -> Result<Session> {
    let mission = paths.dayz.join("mpmissions").join(format!("dayzOffline.{id}"));
    launch_mission(paths, &mission, Some(&mod_folder(paths, id)), session_dir, with_client, extra_mods, job)
}

/// Starts a server with a mission folder, with the mod of the map when there is one (a world
/// of the game needs none), and optionally a client connected to it.
pub fn launch_mission(paths: &ToolPaths, mission: &Path, map_mod: Option<&Path>, session_dir: &Path, with_client: bool, extra_mods: &str, job: &Job) -> Result<Session> {
    ensure!(paths.diag().is_file(), "DayZDiag_x64.exe not found");
    ensure!(mission.join("init.c").is_file(), "The test mission is missing");
    let template = mission.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let cfg = write_server_config(session_dir, template.strip_prefix("dayzOffline.").unwrap_or(&template))?;
    let (server_profile, client_profile) = (session_dir.join("server"), session_dir.join("client"));
    std::fs::create_dir_all(&server_profile)?;
    std::fs::create_dir_all(&client_profile)?;
    let mods: Vec<String> = extra_mods.split(';').map(str::trim).filter(|m| !m.is_empty()).map(str::to_string).chain(map_mod.map(|m| m.display().to_string())).collect();
    let mods = (!mods.is_empty()).then(|| format!("-mod={}", mods.join(";")));
    job.stage("Starting local server");
    let server = Command::new(paths.diag())
        .current_dir(&paths.dayz)
        .arg("-server")
        .arg(format!("-config={}", cfg.display()))
        .arg(format!("-profiles={}", server_profile.display()))
        .arg(format!("-mission={}", mission.display()))
        .args(mods.clone())
        .arg("-port=2302")
        .arg("-doLogs")
        .arg("-newErrorsAreWarnings=1")
        .spawn()
        .context("Could not start DayZDiag as server")?;
    let client = if with_client {
        job.stage("Starting game");
        Some(Command::new(paths.diag())
            .current_dir(&paths.dayz)
            .arg("-window")
            .arg(format!("-profiles={}", client_profile.display()))
            .args(mods)
            .arg("-connect=127.0.0.1")
            .arg("-port=2302")
            .arg("-doLogs")
            .arg("-newErrorsAreWarnings=1")
            .spawn()
            .context("Could not start the DayZDiag client")?)
    } else {
        None
    };
    Ok(Session { server, client })
}

/// Server exporting world data plus the navmesh generator window connected to it.
pub fn launch_navmesh(paths: &ToolPaths, id: &str, session_dir: &Path, job: &Job) -> Result<std::process::Child> {
    ensure!(paths.diag().is_file(), "DayZDiag_x64.exe not found");
    ensure!(paths.navmesh_generator().is_file(), "NavMeshGenerator_x64.exe not found");
    let mission = paths.dayz.join("mpmissions").join(format!("dayzOffline.{id}"));
    let cfg = write_server_config(session_dir, id)?;
    let profile = session_dir.join("navmesh");
    std::fs::create_dir_all(&profile)?;
    std::fs::create_dir_all(paths.work_drive.join(id).join("navmesh"))?;
    job.stage("Starting navmesh data server");
    let server = Command::new(paths.diag())
        .current_dir(&paths.dayz)
        .arg("-server")
        .arg("-startNavmeshDataServer")
        .arg(format!("-config={}", cfg.display()))
        .arg(format!("-profiles={}", profile.display()))
        .arg(format!("-mission={}", mission.display()))
        .arg(format!("-mod={}", mod_folder(paths, id).display()))
        .arg("-port=2302")
        .arg("-newErrorsAreWarnings=1")
        .spawn()
        .context("Could not start DayZDiag for the navmesh")?;
    Command::new(paths.navmesh_generator()).current_dir(paths.navmesh_generator().parent().unwrap()).spawn().context("Could not start NavMeshGenerator")?;
    Ok(server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_knows_whether_the_last_build_is_current() {
        let d = tempfile::tempdir().unwrap();
        let paths = ToolPaths { work_drive: d.path().to_path_buf(), ..Default::default() };
        let id = "Stamped";
        std::fs::create_dir_all(d.path().join("Mine")).unwrap();
        std::fs::write(d.path().join("Mine/house.p3d"), "a").unwrap();
        let extra = vec![BuildFolder::new("Mine")];
        std::fs::create_dir_all(d.path().join(id).join("world")).unwrap();
        std::fs::write(d.path().join(id).join("world/stamped.wrp"), "w").unwrap();
        assert_eq!(build_state(&paths, id, &extra, "map"), BuildState::None, "no PBOs yet");
        let addons = mod_folder(&paths, id).join("Addons");
        std::fs::create_dir_all(&addons).unwrap();
        std::fs::write(addons.join("world.pbo"), "pbo").unwrap();
        assert_eq!(build_state(&paths, id, &extra, "map"), BuildState::Unknown, "PBOs, but not what they were built from");
        stamp_build(&paths, id, &extra, "map").unwrap();
        assert_eq!(build_state(&paths, id, &extra, "map"), BuildState::Current);
        assert_eq!(build_state(&paths, id, &extra, "map changed"), BuildState::Changed);
        // A file of a packed folder changed on the work drive.
        std::fs::write(d.path().join("Mine/house.p3d"), "ab").unwrap();
        assert_eq!(build_state(&paths, id, &extra, "map"), BuildState::Changed);
        stamp_build(&paths, id, &extra, "map").unwrap();
        // Another export of the map.
        std::fs::write(d.path().join(id).join("world/stamped.wrp"), "w2").unwrap();
        assert_eq!(build_state(&paths, id, &extra, "map"), BuildState::Changed);
        stamp_build(&paths, id, &extra, "map").unwrap();
        // A PBO removed from the mod.
        std::fs::remove_file(addons.join("world.pbo")).unwrap();
        std::fs::write(addons.join("data.pbo"), "pbo").unwrap();
        assert_eq!(build_state(&paths, id, &extra, "map"), BuildState::Changed);
        // A build that starts forgets the last one.
        forget_build(&paths, id);
        assert_eq!(build_state(&paths, id, &extra, "map"), BuildState::Unknown);
    }

    #[test]
    fn signing_a_pbo_with_a_real_key() {
        // DZ_SIGN_KEY: a .biprivatekey; DayZ Tools found as the editor finds them.
        let Ok(key) = std::env::var("DZ_SIGN_KEY") else { return };
        let d = tempfile::tempdir().unwrap();
        let mut paths = detect();
        paths.work_drive = d.path().to_path_buf();
        paths.sign_key = key.into();
        std::fs::create_dir_all(d.path().join("src")).unwrap();
        std::fs::write(d.path().join("src/config.cpp"), "class CfgPatches { class T { units[]={}; }; };").unwrap();
        let pbo = d.path().join("Mods/@T/Addons/t.pbo");
        std::fs::create_dir_all(pbo.parent().unwrap()).unwrap();
        crate::pbo::pack(&d.path().join("src"), &pbo, "T").unwrap();
        // An old signature by another key goes.
        std::fs::write(d.path().join("Mods/@T/Addons/t.pbo.Old.bisign"), b"x").unwrap();
        sign(&paths, "T", &[pbo.clone()], &Job::default()).unwrap();
        let names: Vec<String> = std::fs::read_dir(pbo.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        println!("{names:?}");
        assert!(names.iter().any(|n| n.ends_with(".bisign")) && !names.iter().any(|n| n == "t.pbo.Old.bisign"));
        assert!(std::fs::read_dir(d.path().join("Mods/@T/Keys")).unwrap().count() == 1);
    }

    #[test]
    fn extra_folders_get_names_and_are_found() {
        assert_eq!(BuildFolder::new("MyMap\\structures").pbo_name("MyMap"), "structures");
        assert_eq!(BuildFolder::new("mymap/structures/houses/").pbo_name("MyMap"), "structures_houses");
        assert_eq!(BuildFolder::new("\\OtherMod\\buildings").pbo_name("MyMap"), "OtherMod_buildings");
        assert_eq!(BuildFolder::new("MyMapX\\data").pbo_name("MyMap"), "MyMapX_data");
        let d = tempfile::tempdir().unwrap();
        for f in ["MyMap/world", "MyMap/structures", "MyMap/navmesh", "MyMap/generated_roads", "MyMap/generated_tunnels_2", "MyMap/Props"] {
            std::fs::create_dir_all(d.path().join(f)).unwrap();
        }
        assert_eq!(mod_folders(d.path(), "MyMap"), vec!["MyMap\\Props".to_string(), "MyMap\\structures".to_string()]);
    }
    #[test]
    fn a_build_replaces_its_pbos_and_keeps_the_rest() {
        let d = tempfile::tempdir().unwrap();
        let live = d.path().join("Addons");
        let staged = d.path().join(STAGING);
        std::fs::create_dir_all(&live).unwrap();
        std::fs::create_dir_all(&staged).unwrap();
        for name in ["world.pbo", "world.pbo.oldkey.bisign", "ce.pbo", "ce.pbo.oldkey.bisign", "buildings.pbo", "MyMap.pbo"] {
            std::fs::write(live.join(name), b"old").unwrap();
        }
        for name in ["world.pbo", "world.pbo.newkey.bisign"] {
            std::fs::write(staged.join(name), b"new").unwrap();
        }
        publish(&staged, &live, &["MyMap.pbo".into(), "ce.pbo".into()]).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&live).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        names.sort();
        assert_eq!(names, ["buildings.pbo", "world.pbo", "world.pbo.newkey.bisign"]);
        assert_eq!(std::fs::read(live.join("world.pbo")).unwrap(), b"new");
        assert!(!d.path().join(REPLACED).exists());
    }
    #[test]
    fn a_failed_publish_puts_the_last_build_back() {
        let d = tempfile::tempdir().unwrap();
        let live = d.path().join("Addons");
        let staged = d.path().join(STAGING);
        std::fs::create_dir_all(&live).unwrap();
        std::fs::create_dir_all(&staged).unwrap();
        std::fs::write(live.join("world.pbo"), b"old").unwrap();
        std::fs::write(live.join("data.pbo"), b"old").unwrap();
        std::fs::write(staged.join("data.pbo"), b"new").unwrap();
        // A folder where a PBO should go cannot be replaced by a file.
        std::fs::create_dir_all(live.join("world.pbo.x.bisign")).unwrap();
        std::fs::write(live.join("world.pbo.x.bisign").join("in_the_way"), b"").unwrap();
        std::fs::create_dir_all(staged.join("world.pbo.x.bisign")).unwrap();
        std::fs::write(staged.join("world.pbo"), b"new").unwrap();
        assert!(publish(&staged, &live, &[]).is_err());
        assert_eq!(std::fs::read(live.join("world.pbo")).unwrap(), b"old");
        assert_eq!(std::fs::read(live.join("data.pbo")).unwrap(), b"old");
    }
    #[test]
    fn build_folders_stay_on_the_work_drive() {
        let root = Path::new("P:\\");
        assert_eq!(work_folder(root, "MyMap\\houses").unwrap(), root.join("MyMap").join("houses"));
        assert!(work_folder(root, "MyMap\\..\\..\\Windows").is_err());
        assert!(work_folder(root, "C:\\Windows").is_err());
    }
    #[test]
    fn cancel_stops_a_silent_tool() {
        let job = Job::default();
        job.cancel();
        let mut c = Command::new("cmd");
        c.args(["/C", "ping -n 30 127.0.0.1 >NUL"]);
        let started = std::time::Instant::now();
        assert!(stream(c, &job).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
    #[test]
    fn spawn_points_contain_the_position() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.xml");
        write_spawn_points(&p, [123.5, 456.5]).unwrap();
        let t = std::fs::read_to_string(p).unwrap();
        assert_eq!(t.matches("<pos x=\"123.5\" z=\"456.5\" />").count(), 3);
    }
    #[test]
    fn missing_tools_are_reported() {
        let p = ToolPaths { work_drive: "Z:/nope".into(), dayz_tools: "Z:/x".into(), dayz: "Z:/y".into(), ..Default::default() };
        assert_eq!(p.check().len(), 3);
    }
    #[test]
    fn the_folder_to_mount_comes_from_dayz_tools() {
        let d = tempfile::tempdir().unwrap();
        let (own, set) = (d.path().join("own"), d.path().join("set"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&set).unwrap();
        std::fs::write(d.path().join("settings.ini"), format!("[Game]\r\npath=C:\\DayZ\r\n\r\n[ProjectDrive]\r\nuser=1\r\npath={}\r\nLetter=P\r\n", set.display())).unwrap();
        let mut p = ToolPaths { work_drive: "P:\\".into(), dayz_tools: d.path().into(), ..Default::default() };
        assert_eq!(p.mount_folder(), Some(set.clone()));
        // The folder the user chose goes first, while it is there.
        p.work_folder = own.clone();
        assert_eq!(p.mount_folder(), Some(own.clone()));
        std::fs::remove_dir(&own).unwrap();
        assert_eq!(p.mount_folder(), Some(set));
        assert_eq!(project_drive("[Game]\npath=C:\\DayZ\n[ProjectDrive]\npath=\n"), None);
    }
    #[test]
    fn only_a_drive_letter_can_be_mounted() {
        assert_eq!(drive_letter(Path::new("p:")), Some('P'));
        assert_eq!(drive_letter(Path::new("P:\\")), Some('P'));
        assert_eq!(drive_letter(Path::new("P:/")), Some('P'));
        assert_eq!(drive_letter(Path::new("D:\\Work")), None);
        assert_eq!(drive_letter(Path::new("")), None);
    }
    #[test]
    fn settings_without_a_folder_to_mount_are_read() {
        let p: ToolPaths = serde_json::from_str(r#"{"work_drive":"P:\\","dayz_tools":"T","dayz":"D"}"#).unwrap();
        assert_eq!(p.work_folder, PathBuf::new());
    }
    #[test]
    fn server_config_uses_the_map_mission() {
        let d = tempfile::tempdir().unwrap();
        let t = std::fs::read_to_string(write_server_config(d.path(), "Foo").unwrap()).unwrap();
        assert!(t.contains("template = \"dayzOffline.Foo\";"));
        // The Object Spawner files of the mission are read.
        assert!(t.contains("enableCfgGameplayFile = 1;"));
    }

    #[test]
    fn fast_pack_allows_plain_data_and_rejects_models_or_rvmats() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("navmesh.nm"), b"TESM").unwrap();
        std::fs::write(d.path().join("config.cpp"), b"class CfgPatches {};").unwrap();
        std::fs::create_dir(d.path().join("db")).unwrap();
        std::fs::write(d.path().join("db/types.xml"), b"<types/>").unwrap();
        assert!(can_pack_fast(d.path()));

        // Nested config.cpp forces AddonBuilder.
        std::fs::write(d.path().join("db/config.cpp"), b"class X {};").unwrap();
        assert!(!can_pack_fast(d.path()));
        std::fs::remove_file(d.path().join("db/config.cpp")).unwrap();
        assert!(can_pack_fast(d.path()));

        // Models, WRPs, and rvmats force AddonBuilder.
        for ext in ["p3d", "wrp", "rvmat"] {
            let p = d.path().join(format!("item.{ext}"));
            std::fs::write(&p, b"x").unwrap();
            assert!(!can_pack_fast(d.path()), "expected {ext} to require AddonBuilder");
            std::fs::remove_file(&p).unwrap();
        }
    }

    #[test]
    fn per_pbo_cache_detects_source_pbo_and_key_changes() {
        let d = tempfile::tempdir().unwrap();
        let live = d.path().join("Mods/@Map/Addons");
        let mod_dir = d.path().join("Mods/@Map");
        let src = d.path().join("Map/navmesh");
        std::fs::create_dir_all(&live).unwrap();
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("navmesh.nm"), b"TESM1234").unwrap();
        let pbo = live.join("navmesh.pbo");
        std::fs::write(&pbo, b"pbo-bytes").unwrap();
        let (pbo_len, pbo_mtime_nanos) = file_meta_stamp(&pbo).unwrap();
        let digest = files_digest(&[src.clone()]);

        let mut cache = PboCache { version: env!("CARGO_PKG_VERSION").to_string(), entries: Default::default() };
        cache.entries.insert(
            "navmesh.pbo".to_string(),
            PboCacheEntry {
                source_digest: digest.clone(),
                prefix: "Map\\navmesh".to_string(),
                binarize: true,
                pbo_len,
                pbo_mtime_nanos,
                sign_key: PathBuf::new(),
                ..Default::default()
            },
        );

        assert!(pbo_is_current(&cache, &live, &mod_dir, "navmesh.pbo", &digest, "Map\\navmesh", true, Path::new("")));
        // Changing source invalidates.
        assert!(!pbo_is_current(&cache, &live, &mod_dir, "navmesh.pbo", "other-digest", "Map\\navmesh", true, Path::new("")));
        // Changing binarize flag or prefix invalidates.
        assert!(!pbo_is_current(&cache, &live, &mod_dir, "navmesh.pbo", &digest, "Map\\navmesh", false, Path::new("")));
        assert!(!pbo_is_current(&cache, &live, &mod_dir, "navmesh.pbo", &digest, "Other\\navmesh", true, Path::new("")));
        // Enabling a signing key invalidates an unsigned entry.
        assert!(!pbo_is_current(&cache, &live, &mod_dir, "navmesh.pbo", &digest, "Map\\navmesh", true, Path::new("k.biprivatekey")));
        // Deleting the live PBO invalidates.
        std::fs::remove_file(&pbo).unwrap();
        assert!(!pbo_is_current(&cache, &live, &mod_dir, "navmesh.pbo", &digest, "Map\\navmesh", true, Path::new("")));
    }
}
