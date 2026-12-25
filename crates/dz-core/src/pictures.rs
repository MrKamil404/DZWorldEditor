//! Pictures kept in the project: images one's own road markings show. A picture is imported
//! once into the project folder (`pictures\`), named after its file and its contents
//! (`logo-1a2b3c4d.png`), so it goes with the project, its backups and team work (a team patch
//! carries the pictures the other side has not got; the same name is always the same picture,
//! so they never clash), and a build packs it into the map. A marking names it as
//! `project:<name>`; other names are paths on the work drive or on this computer.
//!
//! Kits of one's own models (`road_net::kit`) are kept the same way, in a folder of their own
//! (`kits\`), and a bridge names its kit as `kit:<name>`.

use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

/// Pictures by their name in the project.
pub type Pictures = BTreeMap<String, Arc<Vec<u8>>>;

/// Folder of the pictures in the project folder.
pub const DIR: &str = "pictures";

/// How a marking names a picture kept in the project.
pub const PREFIX: &str = "project:";

/// Kinds of files a picture may be.
pub const EXTENSIONS: [&str; 6] = ["paa", "png", "jpg", "jpeg", "tga", "bmp"];

/// The name in the project a marking's `kind` refers to, if it is a picture kept there.
pub fn name_in(kind: &str) -> Option<&str> {
    kind.strip_prefix(PREFIX)
}

/// The file name a picture is shown by: its own, without the part that makes it unique.
pub fn shown_name(kind: &str) -> String {
    let name = name_in(kind).unwrap_or(kind).rsplit(['\\', '/']).next().unwrap_or(kind);
    match (name.rsplit_once('.'), name_in(kind)) {
        (Some((stem, ext)), Some(_)) => match stem.rsplit_once('-') {
            Some((own, hash)) if hash.len() == 8 && hash.chars().all(|c| c.is_ascii_hexdigit()) => format!("{own}.{ext}"),
            _ => name.to_string(),
        },
        _ => name.to_string(),
    }
}

/// The picture of file `name` as RGBA, if it can be read: a PAA texture or a common image.
pub fn decode(name: &str, bytes: &[u8]) -> Option<image::RgbaImage> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".paa") || lower.ends_with(".pac") {
        let t = forest_core::paa::decode(bytes, 1024).ok()?;
        return image::RgbaImage::from_raw(t.width, t.height, t.rgba);
    }
    image::load_from_memory(bytes).ok().map(|i| i.into_rgba8())
}

/// FNV-1a of the contents, for the name.
fn hash(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5u32, |h, b| (h ^ *b as u32).wrapping_mul(0x0100_0193))
}

/// Takes the picture in `file` into `pictures` and gives the name a marking refers to it by.
/// The same picture taken again is the same one.
pub fn import(pictures: &mut Pictures, file: &Path) -> Result<String> {
    let bytes = std::fs::read(file).with_context(|| file.display().to_string())?;
    let ext = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if !EXTENSIONS.contains(&ext.as_str()) {
        bail!("{} is not a picture the editor reads ({})", file.display(), EXTENSIONS.join(", "));
    }
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if decode(&format!("x.{ext}"), &bytes).is_none() {
        bail!("{} cannot be read as a picture", file.display());
    }
    Ok(format!("{PREFIX}{}", keep(pictures, &stem, &ext, bytes)))
}

/// Keeps the file `bytes` in the project as `<stem>-<hash>.<ext>` and gives that name. The same
/// file kept again is the same one.
pub fn keep(pictures: &mut Pictures, stem: &str, ext: &str, bytes: Vec<u8>) -> String {
    let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).take(40).collect();
    let name = format!("{}-{:08x}.{ext}", if stem.is_empty() { "picture" } else { &stem }, hash(&bytes));
    pictures.entry(name.clone()).or_insert_with(|| Arc::new(bytes));
    name
}

/// The folder of the project a file kept in it is in: kits of one's own models (`.dzkit`) have
/// their own, which older versions do not clear out when they save.
fn folder_of(name: &str) -> &'static str {
    if name.to_ascii_lowercase().ends_with(&format!(".{}", crate::road_net::kit::EXTENSION)) {
        crate::road_net::kit::DIR
    } else {
        DIR
    }
}

/// The pictures the project's road markings, custom markings and custom entry lines use.
pub fn used(net: &crate::road_net::RoadNet) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = net.edges.iter().flat_map(|e| e.marks.iter()).filter_map(|m| name_in(&m.kind)).map(str::to_string).collect();
    out.extend(crate::road_net::kit::used(net));
    for e in &net.edges {
        for s in [&e.custom_mark_a, &e.custom_mark_b] {
            if let Some(n) = name_in(s) {
                out.insert(n.to_string());
            }
        }
    }
    for m in &net.custom_markings {
        if let Some(n) = name_in(&m.source) {
            out.insert(n.to_string());
        }
    }
    for l in &net.custom_entry_lines {
        if let Some(n) = name_in(&l.source) {
            out.insert(n.to_string());
        }
    }
    out
}

/// Every picture kept in the project that is referenced by generated roads, catalog items or custom roads.
pub fn used_in_world(w: &crate::world::World) -> BTreeSet<String> {
    let mut out = used(&w.road_net);
    out.extend(crate::town_signs::kits_used(w));
    for r in &w.custom_roads {
        if let Some(n) = name_in(&r.texture) {
            out.insert(n.to_string());
        }
    }
    for g in &w.generators {
        if let crate::library::GeneratorKind::Underground(u) = &g.kind {
            if let Some(n) = crate::road_net::kit::name_in(&u.kit) {
                out.insert(n.to_string());
            }
        }
        if let crate::library::GeneratorKind::Snow(s) = &g.kind {
            out.extend([&s.texture, &s.finish.normal, &s.finish.shine].into_iter().filter_map(|t| name_in(t.trim())).map(str::to_string));
        }
    }
    out
}

/// Writes the pictures named in `keep` into the project folder `dir`, and takes away the files
/// of the others (pictures no longer used).
pub fn save(pictures: &Pictures, keep: &BTreeSet<String>, dir: &Path) -> Result<()> {
    for folder_name in [DIR, crate::road_net::kit::DIR] {
        let folder = dir.join(folder_name);
        let wanted: Vec<(&String, &Arc<Vec<u8>>)> = pictures.iter().filter(|(n, _)| keep.contains(*n) && folder_of(n) == folder_name).collect();
        if !wanted.is_empty() {
            std::fs::create_dir_all(&folder)?;
        }
        for (name, bytes) in &wanted {
            let file = folder.join(name);
            // A name is always the same file: one already there is kept.
            if !file.is_file() {
                crate::fsutil::atomic_write(&file, bytes)?;
            }
        }
        if let Ok(rd) = std::fs::read_dir(&folder) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if e.path().is_file() && !keep.contains(&name) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        if wanted.is_empty() {
            let _ = std::fs::remove_dir(&folder);
        }
    }
    Ok(())
}

/// The pictures in the project folder `dir`.
pub fn load(dir: &Path) -> Pictures {
    let mut out = Pictures::new();
    for folder in [DIR, crate::road_net::kit::DIR] {
        for e in std::fs::read_dir(dir.join(folder)).into_iter().flatten().flatten() {
            if let Ok(bytes) = std::fs::read(e.path()) {
                out.insert(e.file_name().to_string_lossy().to_string(), Arc::new(bytes));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(d: &Path, name: &str, colour: u8) -> std::path::PathBuf {
        let file = d.join(name);
        image::RgbaImage::from_pixel(8, 4, image::Rgba([colour, colour, colour, 255])).save(&file).unwrap();
        file
    }

    #[test]
    fn pictures_are_named_by_their_contents_and_kept_with_the_project() {
        let d = tempfile::tempdir().unwrap();
        let mut pics = Pictures::new();
        let a = import(&mut pics, &png(d.path(), "My logo.png", 200)).unwrap();
        assert!(a.starts_with(PREFIX) && a.ends_with(".png"), "{a}");
        assert_eq!(shown_name(&a), "My_logo.png");
        // The same picture again is the same one; another one with the same file name is not.
        assert_eq!(import(&mut pics, &png(d.path(), "My logo.png", 200)).unwrap(), a);
        let b = import(&mut pics, &png(&d.path().join(".."), "My logo.png", 10)).unwrap();
        assert_ne!(a, b);
        assert_eq!(pics.len(), 2);
        // Not a picture.
        std::fs::write(d.path().join("notes.txt"), "x").unwrap();
        assert!(import(&mut pics, &d.path().join("notes.txt")).is_err());
        std::fs::write(d.path().join("broken.png"), "x").unwrap();
        assert!(import(&mut pics, &d.path().join("broken.png")).is_err());
        // Saved: only those in use; read back the same.
        let project = d.path().join("project");
        let keep: BTreeSet<String> = [name_in(&a).unwrap().to_string()].into();
        save(&pics, &keep, &project).unwrap();
        let back = load(&project);
        assert_eq!(back.len(), 1);
        assert_eq!(back[name_in(&a).unwrap()], pics[name_in(&a).unwrap()]);
        // None in use: the folder goes.
        save(&pics, &BTreeSet::new(), &project).unwrap();
        assert!(!project.join(DIR).exists());
    }
}
