//! Plain PBO packer, used when a folder only needs packing and no binarisation.
use anyhow::{bail, ensure, Context, Result};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for e in std::fs::read_dir(dir).with_context(|| format!("{}", dir.display()))? {
        let e = e?;
        if e.file_type()?.is_dir() {
            collect(&e.path(), out)?;
        } else {
            out.push(e.path());
        }
    }
    Ok(())
}

struct HashingWriter<W: Write> {
    inner: W,
    sha1: sha1_smol::Sha1,
}

impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self { inner, sha1: sha1_smol::Sha1::new() }
    }
    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        self.sha1.update(buf);
        self.inner.write_all(buf)
    }
    fn finish(mut self) -> std::io::Result<W> {
        let digest = self.sha1.digest().bytes();
        self.inner.write_all(&[0])?;
        self.inner.write_all(&digest)?;
        self.inner.flush()?;
        Ok(self.inner)
    }
}

/// Packs `folder` into `target` with the given `prefix` header, streaming file contents directly
/// to disk without buffering the entire archive in memory.
pub fn pack(folder: &Path, target: &Path, prefix: &str) -> Result<usize> {
    pack_with_overrides(folder, target, prefix, &[], &[])
}

/// Packs `folder` into `target` with the given `prefix` header, skipping any relative paths in
/// `skip` (case-insensitive, `\`-separated) and adding the `(relative_path, disk_path)` pairs in
/// `extra` (for example replacing `config.cpp` with a compiled `config.bin`).
pub fn pack_with_overrides(folder: &Path, target: &Path, prefix: &str, skip: &[&str], extra: &[(&str, &Path)]) -> Result<usize> {
    let mut files = Vec::new();
    collect(folder, &mut files)?;
    let mut entries: Vec<(String, PathBuf, u32)> = Vec::new();
    for p in files {
        let Ok(rel) = p.strip_prefix(folder) else { continue };
        let rel = rel.to_string_lossy().replace('/', "\\");
        if rel.eq_ignore_ascii_case("$PBOPREFIX$")
            || rel.eq_ignore_ascii_case(crate::fsutil::OWNERS_FILE)
            || rel.to_ascii_lowercase().ends_with(".tmp")
            || skip.iter().any(|s| rel.eq_ignore_ascii_case(s))
        {
            continue;
        }
        let len = std::fs::metadata(&p).with_context(|| format!("{}", p.display()))?.len();
        ensure!(len <= u32::MAX as u64, "File {} is larger than 4 GB and cannot fit in a PBO", p.display());
        entries.push((rel, p, len as u32));
    }
    for &(rel, path) in extra {
        let rel = rel.replace('/', "\\");
        let len = std::fs::metadata(path).with_context(|| format!("{}", path.display()))?.len();
        ensure!(len <= u32::MAX as u64, "File {} is larger than 4 GB and cannot fit in a PBO", path.display());
        entries.push((rel, path.to_path_buf(), len as u32));
    }
    entries.sort_by_key(|(r, _, _)| r.to_ascii_lowercase());

    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = target.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);

    let write_res = (|| -> Result<()> {
        let file = std::fs::File::create(&tmp).with_context(|| format!("{}", tmp.display()))?;
        let mut w = HashingWriter::new(BufWriter::with_capacity(256 * 1024, file));
        // Version entry carrying the header extensions.
        w.write_all(&[0])?;
        w.write_all(b"sreV")?;
        w.write_all(&[0u8; 16])?;
        w.write_all(b"prefix\0")?;
        w.write_all(prefix.as_bytes())?;
        w.write_all(&[0, 0])?;

        for (rel, _, len) in &entries {
            w.write_all(rel.as_bytes())?;
            w.write_all(&[0])?;
            w.write_all(&[0u8; 4])?; // method
            w.write_all(&len.to_le_bytes())?;
            w.write_all(&[0u8; 4])?; // reserved
            w.write_all(&[0u8; 4])?; // timestamp
            w.write_all(&len.to_le_bytes())?;
        }
        w.write_all(&[0u8; 21])?;

        let mut buf = vec![0u8; 256 * 1024];
        for (_, path, expected_len) in &entries {
            let mut src = std::fs::File::open(path).with_context(|| format!("{}", path.display()))?;
            let mut copied = 0u64;
            loop {
                let n = src.read(&mut buf).with_context(|| format!("{}", path.display()))?;
                if n == 0 {
                    break;
                }
                w.write_all(&buf[..n])?;
                copied += n as u64;
            }
            if copied != *expected_len as u64 {
                bail!("File {} changed size while packing ({} -> {})", path.display(), expected_len, copied);
            }
        }
        w.finish()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, target).with_context(|| format!("{}", target.display()))?;
    Ok(entries.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pbo_has_header_prefix_and_trailing_hash() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        std::fs::write(d.path().join("sub/a.txt"), b"hello").unwrap();
        let t = d.path().join("x.pbo");
        assert_eq!(pack(d.path().join("sub").parent().unwrap().join("sub").as_path(), &t, "my\\mod").unwrap(), 1);
        let b = std::fs::read(&t).unwrap();
        assert_eq!(&b[1..5], b"sreV");
        assert!(b.windows(6).any(|w| w == b"my\\mod"));
        assert!(b.windows(5).any(|w| w == b"hello"));
        let (body, tail) = b.split_at(b.len() - 21);
        assert_eq!(tail[0], 0);
        assert_eq!(&tail[1..], &sha1_smol::Sha1::from(body).digest().bytes());
    }

    #[test]
    fn pbo_streams_large_files_and_supports_overrides() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let big = vec![0x5Au8; 600 * 1024];
        std::fs::write(src.join("big.nm"), &big).unwrap();
        std::fs::write(src.join("config.cpp"), b"class CfgPatches {};").unwrap();
        let bin = d.path().join("config.bin");
        std::fs::write(&bin, b"\x00raPbin").unwrap();
        let t = d.path().join("out.pbo");
        let count = pack_with_overrides(&src, &t, "map\\navmesh", &["config.cpp"], &[("config.bin", &bin)]).unwrap();
        assert_eq!(count, 2);
        let b = std::fs::read(&t).unwrap();
        assert!(b.windows(10).any(|w| w == b"config.bin"));
        assert!(!b.windows(10).any(|w| w == b"config.cpp"));
        assert!(b.windows(7).any(|w| w == b"\x00raPbin"));
        let (body, tail) = b.split_at(b.len() - 21);
        assert_eq!(tail[0], 0);
        assert_eq!(&tail[1..], &sha1_smol::Sha1::from(body).digest().bytes());
    }
}
