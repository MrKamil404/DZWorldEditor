//! A texture or a material (`.rvmat`) of one's own for the generator "Snow on buildings".
//!
//! Textures and materials of the game (`dz\...`) are used where they are. Anything else, on the
//! work drive or kept in the project (`project:<name>`, see `pictures`), is copied into
//! `<map>\generated_snow\data`, which Build packs, so the map needs no other mod. A copied
//! material is pointed at the copies of its textures.
//!
//! Without a material of one's own, one is made from the settings of the generator ([`Finish`]).
//! They start as the snow of Sakhal: the same shader, shine and relief. A normal map (`_nohq`) and
//! a texture of the shine (`_smdi`) take the place of Sakhal's when chosen.
//!
//! With the snow textures of Sakhal turned on, nothing of one's own is used.

use crate::pictures::{name_in, Pictures};
use crate::snow::{SnowGen, FOLDER, SAKHAL_SNOW_NORMAL};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The settings of the material made for the snow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Finish {
    /// Normal map (`_nohq`) and shine (`_smdi`), as paths like the texture's; empty for those of
    /// the snow of Sakhal.
    pub normal: String,
    pub shine: String,
    /// Strength of the shine.
    pub specular: f32,
    /// How small and sharp the shine is.
    pub power: f32,
    /// The two numbers of the Fresnel stage: reflections at flat angles.
    pub fresnel: [f32; 2],
}

impl Default for Finish {
    fn default() -> Finish {
        Finish { normal: String::new(), shine: String::new(), specular: 0.25, power: 30.0, fresnel: [0.9, 0.2] }
    }
}

/// Whether the snow of `g` has anything of its own.
fn has_own(g: &SnowGen) -> bool {
    !g.sakhal && !(g.texture.trim().is_empty() && g.material.trim().is_empty() && g.finish == Finish::default())
}

/// The texture of `kind` (`nohq`, `smdi`) next to the colour texture `file`, if there is one.
pub fn beside(file: &Path, kind: &str) -> Option<PathBuf> {
    let stem = file.file_stem()?.to_string_lossy().to_string();
    let lower = stem.to_ascii_lowercase();
    let stem = if lower.ends_with("_co") || lower.ends_with("_ca") { &stem[..stem.len() - 3] } else { &stem };
    crate::pictures::EXTENSIONS.iter().map(|e| file.with_file_name(format!("{stem}_{kind}.{e}"))).find(|f| f.is_file())
}

/// A path as the game writes it: relative to the work drive, in small letters.
fn norm(path: &str) -> String {
    path.trim().replace('/', "\\").trim_start_matches('\\').to_ascii_lowercase()
}

/// Whether the game itself has the file.
fn of_game(path: &str) -> bool {
    norm(path).starts_with("dz\\")
}

fn hash(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// Name of the copy of `path` in the folder of the snow: its own name, after a number made from
/// the whole path, so two files of one name do not clash. The ending (`_co`, `_nohq`) stays last,
/// as the game reads the kind of a texture from it.
fn copy_name(path: &str, ext: &str) -> String {
    let path = if name_in(path.trim()).is_some() { path.trim().to_string() } else { norm(path) };
    let file = path.rsplit(['\\', ':']).next().unwrap_or(&path);
    let stem = file.rsplit_once('.').map_or(file, |f| f.0);
    let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).take(60).collect();
    format!("s{:08x}_{stem}{ext}", hash(&path))
}

fn colour_name(path: &str) -> String {
    let name = copy_name(path, "");
    if name.ends_with("_co") || name.ends_with("_ca") { format!("{name}.paa") } else { format!("{name}_co.paa") }
}

fn data(map_id: &str) -> String {
    format!("{}\\{FOLDER}\\data", map_id.to_ascii_lowercase())
}

/// The texture the snow models of `g` name, when it has one of its own.
pub fn texture(map_id: &str, g: &SnowGen) -> Option<String> {
    let t = g.texture.trim();
    (!g.sakhal && !t.is_empty()).then(|| if of_game(t) { norm(t) } else { format!("{}\\{}", data(map_id), colour_name(t)) })
}

/// Name of the material made from the settings of `g`: other settings, another name.
fn made_name(g: &SnowGen) -> String {
    let f = &g.finish;
    let t = g.texture.trim();
    let own = if t.is_empty() { "snow" } else { t };
    let key = format!("{own}|{}|{}|{}|{}|{:?}", norm(&f.normal), norm(&f.shine), f.specular, f.power, f.fresnel);
    let name = copy_name(own, ".rvmat");
    format!("s{:08x}{}", hash(&key), &name[9..])
}

/// The material the snow models of `g` name, when anything of their look is its own.
pub fn material(map_id: &str, g: &SnowGen) -> Option<String> {
    let m = g.material.trim();
    has_own(g).then(|| match m {
        "" => format!("{}\\{}", data(map_id), made_name(g)),
        _ if of_game(m) => norm(m),
        _ => format!("{}\\{}", data(map_id), copy_name(m, ".rvmat")),
    })
}

/// The file a path names: on the work drive, or anywhere when it is a whole path.
fn file_of(root: &Path, path: &str) -> PathBuf {
    let given = Path::new(path.trim());
    if given.is_absolute() { given.to_path_buf() } else { root.join(norm(path).replace('\\', "/")) }
}

fn write(file: &Path, bytes: &[u8]) -> Result<()> {
    if std::fs::read(file).ok().as_deref() != Some(bytes) {
        crate::fsutil::atomic_write(file, bytes)?;
    }
    Ok(())
}

/// A picture as a texture of the game: a PAA as it is, others brought to sides of powers of two.
fn as_paa(name: &str, bytes: Vec<u8>) -> Result<Vec<u8>> {
    if name.to_ascii_lowercase().ends_with(".paa") {
        return Ok(bytes);
    }
    let img = crate::pictures::decode(name, &bytes).with_context(|| format!("{name} could not be read as a picture"))?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let (mut rgba, w, h) = crate::layer_material::fit(img.into_raw(), w, h);
    rgba.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    Ok(crate::paa_write::encode(&rgba, w, h, crate::paa_write::Format::Dxt1))
}

/// Writes what the own look of `g` needs into `dir` (`...\generated_snow\data`). A file that is
/// not on this computer but was copied before is kept as it was.
pub fn write_files(dir: &Path, root: &Path, map_id: &str, pictures: &Pictures, g: &SnowGen) -> Result<()> {
    if !has_own(g) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let t = g.texture.trim();
    if !t.is_empty() && !of_game(t) {
        copy_texture(&dir.join(colour_name(t)), root, pictures, t)?;
    }
    let m = g.material.trim();
    if m.is_empty() {
        let f = &g.finish;
        let stage = |path: &str, plain: &str| -> Result<String> {
            let path = path.trim();
            if path.is_empty() {
                return Ok(plain.to_string());
            }
            if of_game(path) {
                return Ok(norm(path));
            }
            let name = copy_name(path, ".paa");
            copy_texture(&dir.join(&name), root, pictures, path)?;
            Ok(format!("{}\\{name}", data(map_id)))
        };
        let normal = stage(&f.normal, SAKHAL_SNOW_NORMAL)?;
        let shine = stage(&f.shine, crate::road_net::structure::SNOW_SHINE)?;
        let text = crate::road_net::structure::snow_material_with(&normal, &shine, f.specular.clamp(0.0, 1.0), f.power.clamp(1.0, 1000.0).round() as u32, (f.fresnel[0], f.fresnel[1]));
        return write(&dir.join(made_name(g)), text.as_bytes());
    }
    if of_game(m) {
        return Ok(());
    }
    let (file, target) = (file_of(root, m), dir.join(copy_name(m, ".rvmat")));
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(_) if target.is_file() => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("The snow material {} cannot be read", file.display())),
    };
    anyhow::ensure!(!bytes.starts_with(b"\0raP"), "The snow material {} is binarised; choose its source, a text file", file.display());
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    let mut seen = HashSet::new();
    for stage in forest_core::rvmat::material(m, &forest_core::rvmat::parse_text(&bytes)).stages {
        let name = stage.texture;
        if name.trim().is_empty() || name.starts_with('#') || of_game(&name) || !seen.insert(norm(&name)) {
            continue;
        }
        if let Some(copy) = bring_texture(dir, root, map_id, &name)? {
            text = crate::surfaces::replace_ignore_case(&text, &format!("\"{name}\""), &format!("\"{copy}\""));
        }
    }
    write(&target, text.as_bytes())
}

/// Copies the texture `path` of the project or the work drive to `target`.
fn copy_texture(target: &Path, root: &Path, pictures: &Pictures, path: &str) -> Result<()> {
    if let Some(name) = name_in(path) {
        // The name tells the contents, so a copy made before is right.
        if target.is_file() {
            return Ok(());
        }
        let bytes = pictures.get(name).with_context(|| format!("The snow texture {} is not in the project", crate::pictures::shown_name(path)))?;
        return write(target, &as_paa(name, bytes.to_vec())?);
    }
    let file = file_of(root, path);
    match std::fs::read(&file) {
        Ok(bytes) => write(target, &as_paa(&file.to_string_lossy(), bytes)?),
        Err(_) if target.is_file() => Ok(()),
        Err(e) => Err(e).with_context(|| format!("The snow texture {} cannot be read", file.display())),
    }
}

/// Where the material of one's own finds texture `path` in the map: a copy made here. `None` when
/// there is no such file.
fn bring_texture(dir: &Path, root: &Path, map_id: &str, path: &str) -> Result<Option<String>> {
    let mut file = file_of(root, path);
    if !file.is_file() {
        file = file.with_extension("paa");
    }
    let name = copy_name(path, ".paa");
    match std::fs::read(&file) {
        Ok(bytes) => write(&dir.join(&name), &as_paa(&file.to_string_lossy(), bytes)?)?,
        Err(_) if dir.join(&name).is_file() => {}
        Err(_) => return Ok(None),
    }
    Ok(Some(format!("{}\\{name}", data(map_id))))
}

/// Takes away the copies in `dir` that none of the snow `models` use any more.
pub fn remove_unused(dir: &Path, models: &[PathBuf]) {
    let is_copy = |n: &str| n.len() > 10 && n.starts_with('s') && n.as_bytes()[9] == b'_' && n[1..9].bytes().all(|b| b.is_ascii_hexdigit());
    let copies: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).filter(|n| n.is_ascii() && is_copy(n)).collect();
    if copies.is_empty() {
        return;
    }
    let named = |bytes: &[u8]| -> Vec<&String> {
        let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
        copies.iter().filter(|c| text.contains(c.as_str())).collect()
    };
    let mut used: HashSet<&String> = HashSet::new();
    for m in models {
        // One that cannot be read may use any of them.
        let Ok(bytes) = std::fs::read(m) else { return };
        used.extend(named(&bytes));
    }
    let materials: Vec<&String> = used.iter().copied().filter(|n| n.ends_with(".rvmat")).collect();
    for m in materials {
        if let Ok(bytes) = std::fs::read(dir.join(m)) {
            used.extend(named(&bytes));
        }
    }
    for c in copies.iter().filter(|c| !used.contains(c)) {
        let _ = std::fs::remove_file(dir.join(c));
    }
}
