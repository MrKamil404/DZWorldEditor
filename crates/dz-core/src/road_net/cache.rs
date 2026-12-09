//! Saved cache of generated road, bridge, tunnel, railway and junction models (`road_cache.dzrc`
//! in the project folder).
//!
//! Storing the finished models beside `project.dzwe` lets a project open straight into its roads
//! without rebuilding them from scratch, and keeps an editor update from changing a map's roads
//! on its own until the user asks to rebuild them. Older editor versions ignore the file.

use super::{fnv, junction::Image, packing::Part, Piece};
use crate::fsutil::atomic_write;
use anyhow::{bail, ensure, Context, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use forest_core::mlod::Model;
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

/// File name inside a project folder.
pub const FILE: &str = "road_cache.dzrc";
const MAGIC: &[u8; 4] = b"DZRC";
const VERSION_V1: u16 = 1;
const VERSION: u16 = 2;

/// One cached generated road/bridge/tunnel/railway piece, storing its MLOD bytes directly so the
/// editor can parse meshes for the viewport without an extra read/write round-trip.
#[derive(Clone, Debug)]
pub struct CachedPiece {
    pub origin: [f32; 2],
    pub height: Option<f32>,
    pub underground: bool,
    pub over_roads: bool,
    pub part: Part,
    pub model_bytes: Vec<u8>,
    pub textures: Vec<u32>,
    pub materials: Vec<u32>,
}

/// Complete cached output of `road_net::pieces` for a project.
#[derive(Clone, Debug)]
pub struct RoadCache {
    /// True when built at full Build resolution (`Textures::in_full`); false for editor preview.
    pub full: bool,
    /// Content digest used by `project::build_fingerprint` so Play notices manual rebuilds.
    pub digest: u64,
    /// DayZ source textures used to bake road/junction textures, for `NOTICE.txt`.
    pub game_textures: Vec<String>,
    /// Deduplicated generated textures: `(path, image)`.
    pub textures: Vec<(String, Arc<Image>)>,
    /// Deduplicated generated materials: `(path, text)`.
    pub materials: Vec<(String, String)>,
    /// Generated pieces.
    pub pieces: Vec<CachedPiece>,
}

impl RoadCache {
    /// Captures `pieces` and `game_textures` into a deduplicated, ready-to-save cache.
    pub fn from_pieces(pieces: &[Piece], game_textures: Vec<String>, full: bool) -> Self {
        let model_bytes: Vec<Vec<u8>> = pieces.par_iter().map(|p| p.model.write()).collect();
        let mut tex_map: HashMap<String, u32> = HashMap::new();
        let mut textures: Vec<(String, Arc<Image>)> = Vec::new();
        let mut mat_map: HashMap<String, u32> = HashMap::new();
        let mut materials: Vec<(String, String)> = Vec::new();
        let mut cached = Vec::with_capacity(pieces.len());
        for (p, bytes) in pieces.iter().zip(model_bytes) {
            let mut t_idx = Vec::with_capacity(p.textures.len());
            for (path, img) in &p.textures {
                let key = path.to_ascii_lowercase();
                let id = *tex_map.entry(key).or_insert_with(|| {
                    let id = textures.len() as u32;
                    textures.push((path.clone(), img.clone()));
                    id
                });
                t_idx.push(id);
            }
            let mut m_idx = Vec::with_capacity(p.materials.len());
            for (path, text) in &p.materials {
                let key = path.to_ascii_lowercase();
                let id = *mat_map.entry(key).or_insert_with(|| {
                    let id = materials.len() as u32;
                    materials.push((path.clone(), text.clone()));
                    id
                });
                m_idx.push(id);
            }
            cached.push(CachedPiece {
                origin: p.origin,
                height: p.height,
                underground: p.underground,
                over_roads: p.over_roads,
                part: p.part,
                model_bytes: bytes,
                textures: t_idx,
                materials: m_idx,
            });
        }
        let mut cache = Self { full, digest: 0, game_textures, textures, materials, pieces: cached };
        cache.digest = cache.compute_digest();
        cache
    }

    /// Reconstructs `Piece` models from the cache (for Build / Terrain Builder export).
    pub fn to_pieces(&self) -> Result<Vec<Piece>> {
        self.pieces
            .par_iter()
            .map(|cp| {
                let model = Model::read(&cp.model_bytes).map_err(|e| anyhow::anyhow!("Reading cached road model: {e}"))?;
                let textures = cp.textures.iter().filter_map(|&i| self.textures.get(i as usize).cloned()).collect();
                let materials = cp.materials.iter().filter_map(|&i| self.materials.get(i as usize).cloned()).collect();
                Ok(Piece {
                    origin: cp.origin,
                    height: cp.height,
                    underground: cp.underground,
                    model,
                    textures,
                    materials,
                    over_roads: cp.over_roads,
                    part: cp.part,
                })
            })
            .collect()
    }

    /// Textures referenced by cached piece `cp`.
    pub fn piece_textures(&self, cp: &CachedPiece) -> Vec<(String, Arc<Image>)> {
        cp.textures.iter().filter_map(|&i| self.textures.get(i as usize).cloned()).collect()
    }

    /// Materials referenced by cached piece `cp`.
    pub fn piece_materials(&self, cp: &CachedPiece) -> Vec<(String, String)> {
        cp.materials.iter().filter_map(|&i| self.materials.get(i as usize).cloned()).collect()
    }

    fn compute_digest(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mix_hash = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x100000001b3);
        };
        let mix = |h: &mut u64, bytes: &[u8]| mix_hash(h, fnv(bytes));
        let (tex_hashes, piece_hashes): (Vec<u64>, Vec<u64>) = rayon::join(
            || self.textures.par_iter().map(|(_, img)| fnv(&img.rgba)).collect(),
            || self.pieces.par_iter().map(|cp| fnv(&cp.model_bytes)).collect(),
        );
        mix(&mut h, &[u8::from(self.full)]);
        for g in &self.game_textures {
            mix(&mut h, g.as_bytes());
        }
        for ((p, img), rgba_h) in self.textures.iter().zip(tex_hashes) {
            mix(&mut h, p.as_bytes());
            mix(&mut h, &img.width.to_le_bytes());
            mix(&mut h, &img.height.to_le_bytes());
            mix_hash(&mut h, rgba_h);
        }
        for (p, txt) in &self.materials {
            mix(&mut h, p.as_bytes());
            mix(&mut h, txt.as_bytes());
        }
        for (cp, model_h) in self.pieces.iter().zip(piece_hashes) {
            mix(&mut h, &cp.origin[0].to_le_bytes());
            mix(&mut h, &cp.origin[1].to_le_bytes());
            mix(&mut h, &cp.height.unwrap_or(f32::NAN).to_le_bytes());
            mix(&mut h, &[u8::from(cp.underground), u8::from(cp.over_roads), part_to_u8(cp.part)]);
            mix_hash(&mut h, model_h);
        }
        h
    }

    /// Serializes the cache into compressed binary bytes with a versioned header (v2 compresses
    /// each texture in parallel for fast save/load).
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let (meta_res, tex_res): (Result<Vec<u8>>, Result<Vec<(String, u32, u32, Vec<u8>)>>) = rayon::join(
            || {
                let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
                write_u8(&mut enc, u8::from(self.full))?;
                write_u64(&mut enc, self.digest)?;
                write_u32(&mut enc, self.game_textures.len() as u32)?;
                for g in &self.game_textures {
                    write_str(&mut enc, g)?;
                }
                write_u32(&mut enc, self.materials.len() as u32)?;
                for (path, text) in &self.materials {
                    write_str(&mut enc, path)?;
                    write_str(&mut enc, text)?;
                }
                write_u32(&mut enc, self.pieces.len() as u32)?;
                for cp in &self.pieces {
                    write_f32(&mut enc, cp.origin[0])?;
                    write_f32(&mut enc, cp.origin[1])?;
                    match cp.height {
                        Some(y) => {
                            write_u8(&mut enc, 1)?;
                            write_f32(&mut enc, y)?;
                        }
                        None => write_u8(&mut enc, 0)?,
                    }
                    write_u8(&mut enc, u8::from(cp.underground))?;
                    write_u8(&mut enc, u8::from(cp.over_roads))?;
                    write_u8(&mut enc, part_to_u8(cp.part))?;
                    write_bytes(&mut enc, &cp.model_bytes)?;
                    write_u32(&mut enc, cp.textures.len() as u32)?;
                    for &i in &cp.textures {
                        write_u32(&mut enc, i)?;
                    }
                    write_u32(&mut enc, cp.materials.len() as u32)?;
                    for &i in &cp.materials {
                        write_u32(&mut enc, i)?;
                    }
                }
                enc.finish().context("Compressing road cache metadata")
            },
            || {
                self.textures
                    .par_iter()
                    .map(|(path, img)| {
                        let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
                        enc.write_all(&img.rgba)?;
                        let compressed = enc.finish().context("Compressing road cache texture")?;
                        Ok((path.clone(), img.width, img.height, compressed))
                    })
                    .collect()
            },
        );
        let meta = meta_res?;
        let compressed_tex = tex_res?;
        let total_est = 14 + meta.len() + compressed_tex.iter().map(|(p, _, _, d)| p.len() + d.len() + 16).sum::<usize>();
        let mut out = Vec::with_capacity(total_est);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        write_bytes(&mut out, &meta)?;
        write_u32(&mut out, compressed_tex.len() as u32)?;
        for (path, width, height, data) in compressed_tex {
            write_str(&mut out, &path)?;
            write_u32(&mut out, width)?;
            write_u32(&mut out, height)?;
            write_bytes(&mut out, &data)?;
        }
        Ok(out)
    }

    /// Reads a cache written by `to_bytes` (supports both v1 single-stream and v2 parallel format).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() >= 6 && &bytes[..4] == MAGIC, "Not a road cache file");
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version == VERSION {
            let mut r = &bytes[6..];
            let meta_compressed = read_bytes(&mut r)?;
            let n_tex = read_u32(&mut r)? as usize;
            let mut raw_tex = Vec::with_capacity(n_tex.min(4096));
            for _ in 0..n_tex {
                let path = read_str(&mut r)?;
                let width = read_u32(&mut r)?;
                let height = read_u32(&mut r)?;
                let data = read_bytes(&mut r)?;
                raw_tex.push((path, width, height, data));
            }
            let (meta_res, tex_res): (Result<_>, Result<Vec<(String, Arc<Image>)>>) = rayon::join(
                || {
                    let mut dec = ZlibDecoder::new(meta_compressed.as_slice());
                    let full = read_u8(&mut dec)? != 0;
                    let digest = read_u64(&mut dec)?;
                    let n_game = read_u32(&mut dec)? as usize;
                    let mut game_textures = Vec::with_capacity(n_game.min(1024));
                    for _ in 0..n_game {
                        game_textures.push(read_str(&mut dec)?);
                    }
                    let n_mat = read_u32(&mut dec)? as usize;
                    let mut materials = Vec::with_capacity(n_mat.min(4096));
                    for _ in 0..n_mat {
                        materials.push((read_str(&mut dec)?, read_str(&mut dec)?));
                    }
                    let n_pieces = read_u32(&mut dec)? as usize;
                    let mut pieces = Vec::with_capacity(n_pieces.min(65536));
                    for _ in 0..n_pieces {
                        let origin = [read_f32(&mut dec)?, read_f32(&mut dec)?];
                        let has_h = read_u8(&mut dec)? != 0;
                        let height = if has_h { Some(read_f32(&mut dec)?) } else { None };
                        let underground = read_u8(&mut dec)? != 0;
                        let over_roads = read_u8(&mut dec)? != 0;
                        let part = part_from_u8(read_u8(&mut dec)?)?;
                        let model_bytes = read_bytes(&mut dec)?;
                        let nt = read_u32(&mut dec)? as usize;
                        let mut t_idx = Vec::with_capacity(nt.min(256));
                        for _ in 0..nt {
                            t_idx.push(read_u32(&mut dec)?);
                        }
                        let nm = read_u32(&mut dec)? as usize;
                        let mut m_idx = Vec::with_capacity(nm.min(256));
                        for _ in 0..nm {
                            m_idx.push(read_u32(&mut dec)?);
                        }
                        pieces.push(CachedPiece { origin, height, underground, over_roads, part, model_bytes, textures: t_idx, materials: m_idx });
                    }
                    Ok((full, digest, game_textures, materials, pieces))
                },
                || {
                    raw_tex
                        .into_par_iter()
                        .map(|(path, width, height, data)| {
                            let expected = width as usize * height as usize * 4;
                            let mut rgba = Vec::with_capacity(expected);
                            ZlibDecoder::new(data.as_slice()).read_to_end(&mut rgba)?;
                            ensure!(rgba.len() == expected, "Texture size mismatch in road cache");
                            Ok((path, Arc::new(Image { width, height, rgba })))
                        })
                        .collect()
                },
            );
            let (full, digest, game_textures, materials, pieces) = meta_res?;
            let textures = tex_res?;
            return Ok(Self { full, digest, game_textures, textures, materials, pieces });
        }
        ensure!(version == VERSION_V1, "Unsupported road cache version {version}");
        let mut dec = ZlibDecoder::new(&bytes[6..]);
        let full = read_u8(&mut dec)? != 0;
        let digest = read_u64(&mut dec)?;
        let n_game = read_u32(&mut dec)? as usize;
        let mut game_textures = Vec::with_capacity(n_game.min(1024));
        for _ in 0..n_game {
            game_textures.push(read_str(&mut dec)?);
        }
        let n_tex = read_u32(&mut dec)? as usize;
        let mut textures = Vec::with_capacity(n_tex.min(4096));
        for _ in 0..n_tex {
            let path = read_str(&mut dec)?;
            let width = read_u32(&mut dec)?;
            let height = read_u32(&mut dec)?;
            let rgba = read_bytes(&mut dec)?;
            ensure!(rgba.len() == width as usize * height as usize * 4, "Texture size mismatch in road cache");
            textures.push((path, Arc::new(Image { width, height, rgba })));
        }
        let n_mat = read_u32(&mut dec)? as usize;
        let mut materials = Vec::with_capacity(n_mat.min(4096));
        for _ in 0..n_mat {
            materials.push((read_str(&mut dec)?, read_str(&mut dec)?));
        }
        let n_pieces = read_u32(&mut dec)? as usize;
        let mut pieces = Vec::with_capacity(n_pieces.min(65536));
        for _ in 0..n_pieces {
            let origin = [read_f32(&mut dec)?, read_f32(&mut dec)?];
            let has_h = read_u8(&mut dec)? != 0;
            let height = if has_h { Some(read_f32(&mut dec)?) } else { None };
            let underground = read_u8(&mut dec)? != 0;
            let over_roads = read_u8(&mut dec)? != 0;
            let part = part_from_u8(read_u8(&mut dec)?)?;
            let model_bytes = read_bytes(&mut dec)?;
            let nt = read_u32(&mut dec)? as usize;
            let mut t_idx = Vec::with_capacity(nt.min(256));
            for _ in 0..nt {
                t_idx.push(read_u32(&mut dec)?);
            }
            let nm = read_u32(&mut dec)? as usize;
            let mut m_idx = Vec::with_capacity(nm.min(256));
            for _ in 0..nm {
                m_idx.push(read_u32(&mut dec)?);
            }
            pieces.push(CachedPiece { origin, height, underground, over_roads, part, model_bytes, textures: t_idx, materials: m_idx });
        }
        Ok(Self { full, digest, game_textures, textures, materials, pieces })
    }

    /// Atomically saves this cache to `dir/road_cache.dzrc`.
    pub fn save(&self, dir: &Path) -> Result<()> {
        let bytes = self.to_bytes()?;
        atomic_write(&dir.join(FILE), &bytes).with_context(|| dir.join(FILE).display().to_string())
    }

    /// Loads `dir/road_cache.dzrc` if present and valid; returns `None` otherwise so callers fall
    /// back to rebuilding.
    pub fn load(dir: &Path) -> Option<Self> {
        let bytes = std::fs::read(dir.join(FILE)).ok()?;
        Self::from_bytes(&bytes).ok()
    }

    /// Removes `dir/road_cache.dzrc` if present.
    pub fn remove(dir: &Path) {
        let _ = std::fs::remove_file(dir.join(FILE));
    }
}

fn part_to_u8(p: Part) -> u8 {
    match p {
        Part::Roads => 0,
        Part::Bridges => 1,
        Part::Tunnels => 2,
    }
}

fn part_from_u8(v: u8) -> Result<Part> {
    match v {
        0 => Ok(Part::Roads),
        1 => Ok(Part::Bridges),
        2 => Ok(Part::Tunnels),
        other => bail!("Unknown cached road part {other}"),
    }
}

fn write_u8(w: &mut impl Write, v: u8) -> Result<()> {
    Ok(w.write_all(&[v])?)
}
fn write_u32(w: &mut impl Write, v: u32) -> Result<()> {
    Ok(w.write_all(&v.to_le_bytes())?)
}
fn write_u64(w: &mut impl Write, v: u64) -> Result<()> {
    Ok(w.write_all(&v.to_le_bytes())?)
}
fn write_f32(w: &mut impl Write, v: f32) -> Result<()> {
    Ok(w.write_all(&v.to_le_bytes())?)
}
fn write_bytes(w: &mut impl Write, b: &[u8]) -> Result<()> {
    write_u32(w, b.len() as u32)?;
    Ok(w.write_all(b)?)
}
fn write_str(w: &mut impl Write, s: &str) -> Result<()> {
    write_bytes(w, s.as_bytes())
}

fn read_u8(r: &mut impl Read) -> Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}
fn read_u32(r: &mut impl Read) -> Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn read_u64(r: &mut impl Read) -> Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}
fn read_f32(r: &mut impl Read) -> Result<f32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(f32::from_le_bytes(b))
}
fn read_bytes(r: &mut impl Read) -> Result<Vec<u8>> {
    let n = read_u32(r)? as usize;
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    Ok(buf)
}
fn read_str(r: &mut impl Read) -> Result<String> {
    Ok(String::from_utf8(read_bytes(r)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::road_net::{layout, pieces, styles, structure::Ground, RoadNet};
    use crate::terrain::Heightmap;

    #[test]
    fn road_cache_round_trips_pieces_and_deduplicates_assets() {
        let mut net = RoadNet::default();
        let a = net.add_node([100.0, 100.0]);
        let b = net.add_node([180.0, 100.0]);
        net.connect(a, b, "Rail_Track");
        let st = styles(None, &net);
        let lay = layout(&net, &st);
        let h = Heightmap::new(64, 64, 8.0, 20.0);
        let ground = Ground::around(&net, &lay, &h);
        let mut made = pieces(&net, &st, None, &ground, "CacheTest");
        assert!(!made.is_empty());
        // Add a shared texture to verify deduplication.
        let img = Arc::new(Image { width: 2, height: 2, rgba: vec![128; 16] });
        for p in &mut made {
            p.textures.push(("cachetest\\generated_roads\\shared_ca.paa".into(), img.clone()));
        }
        let cache = RoadCache::from_pieces(&made, vec!["dz\\roads\\data\\test.paa".into()], true);
        assert_eq!(cache.textures.len(), 1, "shared texture should be stored once");
        assert!(cache.full);
        assert_ne!(cache.digest, 0);

        let dir = tempfile::tempdir().unwrap();
        cache.save(dir.path()).unwrap();
        let back = RoadCache::load(dir.path()).expect("saved cache should load");
        assert_eq!(back.full, cache.full);
        assert_eq!(back.digest, cache.digest);
        assert_eq!(back.game_textures, cache.game_textures);
        assert_eq!(back.pieces.len(), made.len());

        let restored = back.to_pieces().unwrap();
        assert_eq!(restored.len(), made.len());
        assert_eq!(restored[0].origin, made[0].origin);
        assert_eq!(restored[0].height, made[0].height);
        assert_eq!(restored[0].model.lods.len(), made[0].model.lods.len());
        assert_eq!(restored[0].textures.len(), made[0].textures.len());

        // Corrupt or newer-version files return None instead of failing project load.
        std::fs::write(dir.path().join(FILE), b"DZRC\x99\x00bad").unwrap();
        assert!(RoadCache::load(dir.path()).is_none());
    }
}
