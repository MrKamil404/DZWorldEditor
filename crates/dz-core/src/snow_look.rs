//! A texture or a material (`.rvmat`) of one's own for the generator "Snow on buildings".
//!
//! Textures and materials of the game (`dz\...`) are used where they are. Anything else, on the
//! work drive or kept in the project (`project:<name>`, see `pictures`), is copied into
//! `<map>\generated_snow\data`, which Build packs, so the map needs no other mod. A copied
//! material is pointed at the copies of its textures.
//!
//! A texture without a material gets one made after the snow of Sakhal: the same shader, shine and
//! relief. A `_nohq` (relief) or `_smdi` (shine) texture next to it takes the place of Sakhal's.

use crate::pictures::{name_in, Pictures};
use crate::snow::{SnowGen, FOLDER, SAKHAL_SNOW_NORMAL};
use anyhow::{Context, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A path as the game writes it: relative to the work drive, in small letters.
fn norm(path: &str) -> String {
    path.trim().replace('/', "\\").trim_start_matches('\\').to_ascii_lowercase()
}

/// Whether the game itself has the file.
fn of_game(path: &str) -> bool {
    norm(path).starts_with("dz\\")
}

/// Name of the copy of `path` in the folder of the snow: its own name, after a number made from
/// the whole path, so two files of one name do not clash. The ending (`_co`, `_nohq`) stays last,
/// as the game reads the kind of a texture from it.
fn copy_name(path: &str, ext: &str) -> String {
    let path = if name_in(path.trim()).is_some() { path.trim().to_string() } else { norm(path) };
    let file = path.rsplit(['\\', ':']).next().unwrap_or(&path);
    let stem = file.rsplit_once('.').map_or(file, |f| f.0);
    let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).take(60).collect();
    let hash = path.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    format!("s{hash:08x}_{stem}{ext}")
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
    (!t.is_empty()).then(|| if of_game(t) { norm(t) } else { format!("{}\\{}", data(map_id), colour_name(t)) })
}

/// The material the snow models of `g` name, when its texture or material is its own.
pub fn material(map_id: &str, g: &SnowGen) -> Option<String> {
    let (t, m) = (g.texture.trim(), g.material.trim());
    if !m.is_empty() {
        return Some(if of_game(m) { norm(m) } else { format!("{}\\{}", data(map_id), copy_name(m, ".rvmat")) });
    }
    (!t.is_empty()).then(|| format!("{}\\{}", data(map_id), copy_name(t, ".rvmat")))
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
    std::fs::create_dir_all(dir)?;
    let t = g.texture.trim();
    if !t.is_empty() && !of_game(t) {
        let target = dir.join(colour_name(t));
        if let Some(name) = name_in(t) {
            // The name tells the contents, so a copy made before is right.
            if !target.is_file() {
                let bytes = pictures.get(name).with_context(|| format!("The snow texture {} is not in the project", crate::pictures::shown_name(t)))?;
                write(&target, &as_paa(name, bytes.to_vec())?)?;
            }
        } else {
            let file = file_of(root, t);
            match std::fs::read(&file) {
                Ok(bytes) => write(&target, &as_paa(&file.to_string_lossy(), bytes)?)?,
                Err(_) if target.is_file() => {}
                Err(e) => return Err(e).with_context(|| format!("The snow texture {} cannot be read", file.display())),
            }
        }
    }
    let m = g.material.trim();
    if m.is_empty() {
        if !t.is_empty() {
            // Relief and shine from the textures next to it, when there are any.
            let beside = |kind: &str| -> Result<Option<String>> {
                if name_in(t).is_some() {
                    return Ok(None);
                }
                let path = norm(t);
                let stem = path.rsplit_once('.').map_or(path.as_str(), |p| p.0);
                let stem = stem.strip_suffix("_co").or_else(|| stem.strip_suffix("_ca")).unwrap_or(stem);
                bring_texture(dir, root, map_id, &format!("{stem}_{kind}.paa"))
            };
            let normal = beside("nohq")?.unwrap_or_else(|| SAKHAL_SNOW_NORMAL.to_string());
            let text = crate::road_net::structure::snow_material_with(&normal, beside("smdi")?.as_deref());
            write(&dir.join(copy_name(t, ".rvmat")), text.as_bytes())?;
        }
        return Ok(());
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

/// The path the game finds texture `path` by: its own for a texture of the game, else that of a
/// copy made here. `None` when there is no such file.
fn bring_texture(dir: &Path, root: &Path, map_id: &str, path: &str) -> Result<Option<String>> {
    let mut file = file_of(root, path);
    if !file.is_file() {
        file = file.with_extension("paa");
    }
    if of_game(path) {
        return Ok(file.is_file().then(|| norm(path)));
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
