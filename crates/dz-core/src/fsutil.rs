//! File helpers.
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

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
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from).with_context(|| format!("{}", from.display()))? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &target, overwrite)?;
        } else if overwrite || !target.exists() {
            std::fs::copy(e.path(), &target)?;
        }
    }
    Ok(())
}
