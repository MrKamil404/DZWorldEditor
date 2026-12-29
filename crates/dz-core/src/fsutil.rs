//! File helpers.
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// The file in a folder of generated models that says which project uses which of its files.
/// AddonBuilder does not pack its extension.
pub const OWNERS_FILE: &str = "owners.dzwe";

/// Cleans a folder of generated models that all projects building one map share (such as
/// `P:\<map id>\generated_ponds`): deletes the models (`is_model`, by lower case name) that
/// `project` used before and uses no more, unless another project still uses them, and notes
/// the ones it uses now (`used`, lower case names). Models no project noted, such as those
/// written before this list was kept, stay. Returns whether any model is left in the folder.
pub fn prune_shared(dir: &Path, project: &str, used: &std::collections::HashSet<String>, is_model: impl Fn(&str) -> bool) -> Result<bool> {
    use std::collections::{BTreeMap, BTreeSet};
    let file = dir.join(OWNERS_FILE);
    let mut owners: BTreeMap<String, BTreeSet<String>> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let before = owners.remove(project).unwrap_or_default();
    let others: BTreeSet<&String> = owners.values().flatten().collect();
    let mut left = false;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if !is_model(&name) {
            continue;
        }
        if before.contains(&name) && !used.contains(&name) && !others.contains(&name) {
            let _ = std::fs::remove_file(e.path());
        } else {
            left = true;
        }
    }
    if !used.is_empty() && !project.is_empty() {
        owners.insert(project.to_string(), used.iter().cloned().collect());
    }
    if owners.is_empty() {
        let _ = std::fs::remove_file(&file);
    } else if dir.is_dir() {
        atomic_write(&file, &serde_json::to_vec_pretty(&owners)?)?;
    }
    Ok(left)
}

/// Writes through a temporary file next to the target so a crash never leaves half a file.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes).with_context(|| format!("{}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("{}", path.display()))?;
    Ok(())
}

/// Writes `bytes` to `path` only when the file does not yet exist or its contents differ,
/// preserving the file's modification time when nothing changed. Returns `true` if written.
pub fn atomic_write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool> {
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.is_file() && meta.len() == bytes.len() as u64 {
            if let Ok(existing) = std::fs::read(path) {
                if existing == bytes {
                    return Ok(false);
                }
            }
        }
    }
    atomic_write(path, bytes)?;
    Ok(true)
}

/// Streams a slice of little-endian `f32`s to disk through a temp file without allocating a full byte copy.
pub fn atomic_write_f32s(path: &Path, values: &[f32]) -> Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let file = std::fs::File::create(&tmp).with_context(|| format!("{}", tmp.display()))?;
        let mut w = std::io::BufWriter::with_capacity(64 * 1024, file);
        let mut buf = [0u8; 64 * 1024];
        for chunk in values.chunks(buf.len() / 4) {
            for (i, x) in chunk.iter().enumerate() {
                buf[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes());
            }
            w.write_all(&buf[..chunk.len() * 4]).with_context(|| format!("{}", tmp.display()))?;
        }
        w.flush().with_context(|| format!("{}", tmp.display()))?;
    }
    std::fs::rename(&tmp, path).with_context(|| format!("{}", path.display()))?;
    Ok(())
}

pub fn f32s_to_bytes(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

pub fn bytes_to_f32s(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()
}

/// A SHA-1 of the parts together, as hex. Big parts are hashed in pieces at once, so a whole
/// map (heights, mask, satellite image) takes a fraction of a second.
pub fn digest(parts: &[&[u8]]) -> String {
    use rayon::prelude::*;
    const PIECE: usize = 8 << 20;
    let mut all = sha1_smol::Sha1::new();
    for part in parts {
        all.update(&(part.len() as u64).to_le_bytes());
        let pieces: Vec<[u8; 20]> = part.par_chunks(PIECE).map(|c| sha1_smol::Sha1::from(c).digest().bytes()).collect();
        for p in pieces {
            all.update(&p);
        }
    }
    all.digest().to_string()
}

/// Copies a directory tree.
pub fn copy_tree(from: &Path, to: &Path, overwrite: bool) -> Result<()> {
    copy_files(from, to, overwrite, &mut |_| Ok(()))
}

/// Copies a directory tree over what is there, telling the job how far it is. The job can stop
/// it between files.
pub fn copy_tree_with(from: &Path, to: &Path, job: &crate::Job) -> Result<()> {
    let (total, mut done) = (tree_size(from).max(1), 0);
    copy_files(from, to, true, &mut |bytes| {
        done += bytes;
        job.set_progress(done as f32 / total as f32);
        job.check()
    })
}

fn copy_files(from: &Path, to: &Path, overwrite: bool, copied: &mut dyn FnMut(u64) -> Result<()>) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from).with_context(|| format!("{}", from.display()))? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_files(&e.path(), &target, overwrite, copied)?;
        } else if overwrite || !target.exists() {
            copied(std::fs::copy(e.path(), &target).with_context(|| format!("{}", target.display()))?)?;
        }
    }
    Ok(())
}

/// Bytes in all files of a folder and the folders in it.
fn tree_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| match e.metadata() {
        Ok(m) if m.is_dir() => tree_size(&e.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    }).sum()
}

#[cfg(test)]
mod shared_tests {
    use super::*;
    use std::collections::HashSet;

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".p3d")).collect();
        v.sort();
        v
    }

    #[test]
    fn projects_of_one_map_keep_each_others_models() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        for n in ["old.p3d", "a1.p3d", "a2.p3d", "b1.p3d", "both.p3d"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<HashSet<String>>();
        let p3d = |n: &str| n.ends_with(".p3d");
        // A file written before the list was kept stays, whoever cleans up.
        assert!(prune_shared(dir, "A", &set(&["a1.p3d", "a2.p3d", "both.p3d"]), p3d).unwrap());
        assert!(prune_shared(dir, "B", &set(&["b1.p3d", "both.p3d"]), p3d).unwrap());
        assert_eq!(names(dir), ["a1.p3d", "a2.p3d", "b1.p3d", "both.p3d", "old.p3d"]);
        // A no longer uses a2 nor both: a2 goes, both stays for B.
        prune_shared(dir, "A", &set(&["a1.p3d"]), p3d).unwrap();
        assert_eq!(names(dir), ["a1.p3d", "b1.p3d", "both.p3d", "old.p3d"]);
        // B uses nothing any more: its models go, and it leaves the list.
        prune_shared(dir, "B", &HashSet::new(), p3d).unwrap();
        assert_eq!(names(dir), ["a1.p3d", "old.p3d"]);
        let owners: std::collections::BTreeMap<String, Vec<String>> = serde_json::from_slice(&std::fs::read(dir.join(OWNERS_FILE)).unwrap()).unwrap();
        assert_eq!(owners.keys().collect::<Vec<_>>(), ["A"]);
    }
}
