//! Reader and writer of unbinarised WRP worlds (`8WVR`, `0WZD` and the newer `1WZD`).
//!
//! Layout, verified against worlds written by Terrain Builder:
//! header `sig, land_x, land_y, terrain_x, terrain_y, land_cell: f32`;
//! `terrain_x * terrain_y` f32 elevations from the south-west corner;
//! `land_x * land_y` u16 material indices (1-based);
//! material count, an empty first record, then `len, name, 0` for each material;
//! objects `matrix: 12 f32 (right, up, dir, pos), id: u32, len: u32`,
//! `1WZD` adds 4 bytes whose lowest byte is the underground flag, then the model name;
//! a final record with `len == 0` ends the list.
//!
//! The worlds of the game itself (`P:\DZ\worlds\*\world\*.wrp`) are binarised (`OPRW`) and are
//! read too, though never written. Layout of version 32, worked out from Chernarus and Livonia:
//!
//! * `OPRW`, version `u32`, 4 bytes `0FNE`, `u32`, `u8`, then `land_x, land_y, terrain_x,
//!   terrain_y: u32, land_cell: f32`;
//! * grids of the land cells stored as quad trees (see [`read_quad_tree`]): the geography, the
//!   sound map, then the mountain peaks (`count`, `count × 3 f32`), then the material index
//!   (`u16`, 0 for none, `i` for material `i`);
//! * `size: u32` and a block of that size (`ENFI`, not needed here), then the elevations,
//!   `terrain_x * terrain_y` f32 from the south-west corner. Blocks of 1024 bytes or more are
//!   LZO-compressed, as in ODOL models;
//! * materials: `count`, then `name\0` and one byte each, the first one empty;
//! * models: `count`, then `path\0` each;
//! * objects with a class (`class\0 path\0 pos: 3 f32, u32, u32`), for the game's own use;
//! * a quad tree, the byte size of the object list, another quad tree and the byte size of the
//!   map info that ends the file;
//! * the object list sits right before the map info: 64 bytes each, `id: u32, model: u32,
//!   matrix: 12 f32` (as in source worlds) and two `u32`.
use anyhow::{bail, ensure, Context, Result};
use std::io::Write;

#[derive(Clone, Debug, PartialEq)]
pub struct WrpObject {
    pub matrix: [f32; 12],
    pub id: u32,
    pub model: String,
    pub underground: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Wrp {
    pub land_x: u32,
    pub land_y: u32,
    pub terrain_x: u32,
    pub terrain_y: u32,
    pub land_cell: f32,
    pub elevations: Vec<f32>,
    pub material_index: Vec<u16>,
    /// Without the empty record 0, so index `i` in `material_index` is `materials[i - 1]`.
    pub materials: Vec<String>,
    pub objects: Vec<WrpObject>,
    pub newer_format: bool,
    /// Signature `0WZD`: objects are laid out as in `8WVR`.
    pub zd_signature: bool,
}

struct Cursor<'a> {
    b: &'a [u8],
    p: usize,
}
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.p.checked_add(n).context("WRP file is truncated")?;
        let s = self.b.get(self.p..end).context("WRP file is truncated")?;
        self.p = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    /// A zero-terminated string.
    fn cstring(&mut self) -> Result<String> {
        let rest = self.b.get(self.p..).context("WRP file is truncated")?;
        let end = rest.iter().position(|&c| c == 0).context("WRP file is truncated")?;
        self.p += end + 1;
        Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
    }
    /// `size` bytes, LZO-compressed when 1024 bytes or more.
    fn compressed(&mut self, size: usize) -> Result<Vec<u8>> {
        if size < 1024 {
            return Ok(self.take(size)?.to_vec());
        }
        let rest = self.b.get(self.p..).context("WRP file is truncated")?;
        let (data, used) = forest_core::odol::lzo1x_decompress(rest, size).context("Compressed WRP data is damaged")?;
        self.p += used;
        Ok(data)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into()?))
    }
}

impl Wrp {
    pub fn cell(&self) -> f32 {
        self.land_cell * self.land_x as f32 / self.terrain_x as f32
    }

    pub fn parse(b: &[u8]) -> Result<Wrp> {
        let newer_format = match b.get(..4) {
            Some(b"1WZD") => true,
            Some(b"8WVR") | Some(b"0WZD") => false,
            Some(b"OPRW") => return parse_binarised(b),
            _ => bail!("Not a WRP file"),
        };
        let zd_signature = b.starts_with(b"0WZD");
        let mut c = Cursor { b, p: 4 };
        let (land_x, land_y, terrain_x, terrain_y) = (c.u32()?, c.u32()?, c.u32()?, c.u32()?);
        let land_cell = c.f32()?;
        ensure!(land_x > 0 && land_y > 0 && terrain_x > 1 && terrain_y > 1 && land_cell > 0.0, "Invalid WRP header");
        let n = terrain_x as usize * terrain_y as usize;
        let elevations = c.take(n * 4)?.chunks_exact(4).map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect();
        let m = land_x as usize * land_y as usize;
        let material_index = c.take(m * 2)?.chunks_exact(2).map(|v| u16::from_le_bytes(v.try_into().unwrap())).collect();
        let count = c.u32()? as usize;
        ensure!(count >= 1 && count <= 65536, "Invalid WRP material count");
        ensure!(c.u32()? == 0, "Unexpected first WRP material");
        let mut materials = Vec::with_capacity(count - 1);
        for _ in 1..count {
            let len = c.u32()? as usize;
            materials.push(String::from_utf8_lossy(c.take(len)?).into_owned());
            c.u32()?;
        }
        let mut objects = Vec::new();
        loop {
            let mut matrix = [0.0f32; 12];
            for v in &mut matrix {
                *v = c.f32()?;
            }
            let id = c.u32()?;
            let len = c.u32()? as usize;
            if len == 0 {
                break;
            }
            ensure!(len < 1024, "Invalid WRP object name");
            let underground = if newer_format { c.take(4)?[0] != 0 } else { false };
            let model = String::from_utf8_lossy(c.take(len)?).into_owned();
            objects.push(WrpObject { matrix, id, model, underground });
        }
        Ok(Wrp { land_x, land_y, terrain_x, terrain_y, land_cell, elevations, material_index, materials, objects, newer_format, zd_signature })
    }

    pub fn write(&self, out: &mut impl Write) -> Result<()> {
        out.write_all(if self.newer_format { b"1WZD" } else if self.zd_signature { b"0WZD" } else { b"8WVR" })?;
        for v in [self.land_x, self.land_y, self.terrain_x, self.terrain_y] {
            out.write_all(&v.to_le_bytes())?;
        }
        out.write_all(&self.land_cell.to_le_bytes())?;
        ensure!(self.elevations.len() == self.terrain_x as usize * self.terrain_y as usize, "Elevation size mismatch");
        ensure!(self.material_index.len() == self.land_x as usize * self.land_y as usize, "Material grid size mismatch");
        out.write_all(&crate::fsutil::f32s_to_bytes(&self.elevations))?;
        let mut idx = Vec::with_capacity(self.material_index.len() * 2);
        for v in &self.material_index {
            idx.extend_from_slice(&v.to_le_bytes());
        }
        out.write_all(&idx)?;
        out.write_all(&(self.materials.len() as u32 + 1).to_le_bytes())?;
        out.write_all(&0u32.to_le_bytes())?;
        for m in &self.materials {
            out.write_all(&(m.len() as u32).to_le_bytes())?;
            out.write_all(m.as_bytes())?;
            out.write_all(&0u32.to_le_bytes())?;
        }
        for o in &self.objects {
            for v in o.matrix {
                out.write_all(&v.to_le_bytes())?;
            }
            out.write_all(&o.id.to_le_bytes())?;
            out.write_all(&(o.model.len() as u32).to_le_bytes())?;
            if self.newer_format {
                out.write_all(&[o.underground as u8, 0, 0, 0])?;
            }
            out.write_all(o.model.as_bytes())?;
        }
        // End record.
        out.write_all(&[0u8; 48])?;
        out.write_all(&0u32.to_le_bytes())?;
        out.write_all(&0u32.to_le_bytes())?;
        Ok(())
    }
}

/// The version of binarised worlds that can be read.
const OPRW_VERSION: u32 = 32;
/// Bytes of one object in a binarised world.
const OPRW_OBJECT: usize = 64;

/// Reads a binarised world (`OPRW`), see the notes at the top.
fn parse_binarised(b: &[u8]) -> Result<Wrp> {
    let mut c = Cursor { b, p: 4 };
    let version = c.u32()?;
    ensure!(version == OPRW_VERSION, "This binarised WRP has version {version}; only version {OPRW_VERSION} (DayZ) can be opened");
    c.take(4 + 4 + 1)?;
    let (land_x, land_y, terrain_x, terrain_y) = (c.u32()?, c.u32()?, c.u32()?, c.u32()?);
    let land_cell = c.f32()?;
    ensure!((1..=8192).contains(&land_x) && (1..=8192).contains(&land_y) && (2..=32768).contains(&terrain_x) && (2..=32768).contains(&terrain_y) && land_cell > 0.0, "Invalid WRP header");
    let (lx, ly) = (land_x as usize, land_y as usize);
    skip_quad_tree(&mut c)?; // geography
    skip_quad_tree(&mut c)?; // sound map
    let peaks = c.u32()? as usize;
    c.take(peaks.checked_mul(12).context("Invalid WRP mountain count")?)?;
    let material_index = read_quad_tree(&mut c, lx, ly)?;
    let block = c.u32()? as usize;
    c.compressed(block)?;
    let n = terrain_x as usize * terrain_y as usize;
    let elevations = c.compressed(n * 4)?.chunks_exact(4).map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect();
    let count = c.u32()? as usize;
    ensure!((1..=65536).contains(&count), "Invalid WRP material count");
    let mut materials = Vec::with_capacity(count - 1);
    for i in 0..count {
        let name = c.cstring()?;
        c.u8()?;
        if i > 0 {
            materials.push(name);
        }
    }
    let count = c.u32()? as usize;
    ensure!(count <= 1_000_000, "Invalid WRP model count");
    let models: Vec<String> = (0..count).map(|_| c.cstring()).collect::<Result<_>>()?;
    let classed = c.u32()? as usize;
    ensure!(classed <= 10_000_000, "Invalid WRP object class count");
    for _ in 0..classed {
        c.cstring()?;
        c.cstring()?;
        c.take(12 + 4 + 4)?;
    }
    skip_quad_tree(&mut c)?;
    let objects_size = c.u32()? as usize;
    skip_quad_tree(&mut c)?;
    let info_size = c.u32()? as usize;
    ensure!(objects_size % OPRW_OBJECT == 0, "Invalid WRP object list");
    let start = b.len().checked_sub(info_size).and_then(|e| e.checked_sub(objects_size)).filter(|&s| s >= c.p).context("Invalid WRP object list")?;
    let mut objects = Vec::with_capacity(objects_size / OPRW_OBJECT);
    for o in b[start..start + objects_size].chunks_exact(OPRW_OBJECT) {
        let word = |i: usize| u32::from_le_bytes(o[i * 4..i * 4 + 4].try_into().unwrap());
        let model = models.get(word(1) as usize).with_context(|| format!("A WRP object refers to model {} of {}", word(1), models.len()))?;
        let mut matrix = [0.0f32; 12];
        for (k, v) in matrix.iter_mut().enumerate() {
            *v = f32::from_bits(word(2 + k));
        }
        objects.push(WrpObject { matrix, id: word(0), model: model.clone(), underground: false });
    }
    Ok(Wrp { land_x, land_y, terrain_x, terrain_y, land_cell, elevations, material_index, materials, objects, newer_format: false, zd_signature: false })
}

/// Reads a grid of `u16` stored as a quad tree: a flag byte, then either one 4-byte leaf for
/// the whole grid or a node. A node is a `u16` with a bit for each of its 16 children (4 × 4,
/// row by row from the first row of the grid): set for a node, clear for a 4-byte leaf. A leaf
/// holds two values side by side, so the tree covers `2·4ᵏ × 4ᵏ` cells, enough for the grid.
fn read_quad_tree(c: &mut Cursor, w: usize, h: usize) -> Result<Vec<u16>> {
    let mut grid = vec![0u16; w * h];
    let mut k = 0u32;
    while 2 * 4usize.pow(k) < w || 4usize.pow(k) < h {
        k += 1;
    }
    let mut fill = |x: usize, y: usize, cw: usize, ch: usize, leaf: &[u8]| {
        let v = [u16::from_le_bytes([leaf[0], leaf[1]]), u16::from_le_bytes([leaf[2], leaf[3]])];
        for yy in y..(y + ch).min(h) {
            for xx in x..(x + cw).min(w) {
                grid[yy * w + xx] = v[(xx - x) % 2];
            }
        }
    };
    fn node(c: &mut Cursor, x: usize, y: usize, cw: usize, ch: usize, depth: u32, fill: &mut dyn FnMut(usize, usize, usize, usize, &[u8])) -> Result<()> {
        ensure!(depth < 16, "Invalid WRP grid");
        let flags = c.u16()?;
        let (sw, sh) = ((cw / 4).max(2), (ch / 4).max(1));
        for i in 0..16 {
            let (cx, cy) = (x + (i % 4) * sw, y + (i / 4) * sh);
            if flags & (1 << i) != 0 {
                node(c, cx, cy, sw, sh, depth + 1, fill)?;
            } else {
                let leaf = c.take(4)?;
                fill(cx, cy, sw, sh, leaf);
            }
        }
        Ok(())
    }
    let (rw, rh) = (2 * 4usize.pow(k), 4usize.pow(k));
    if c.u8()? != 0 {
        node(c, 0, 0, rw, rh, 0, &mut fill)?;
    } else {
        let leaf = c.take(4)?;
        fill(0, 0, rw, rh, leaf);
    }
    Ok(grid)
}

/// Steps over a quad tree whose values are not needed.
fn skip_quad_tree(c: &mut Cursor) -> Result<()> {
    fn node(c: &mut Cursor, depth: u32) -> Result<()> {
        ensure!(depth < 16, "Invalid WRP grid");
        let flags = c.u16()?;
        for i in 0..16 {
            if flags & (1 << i) != 0 {
                node(c, depth + 1)?;
            } else {
                c.take(4)?;
            }
        }
        Ok(())
    }
    if c.u8()? != 0 {
        node(c, 0)
    } else {
        c.take(4).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(newer: bool) -> Wrp {
        Wrp { zd_signature: false,
            land_x: 2, land_y: 2, terrain_x: 16, terrain_y: 16, land_cell: 48.0,
            elevations: (0..256).map(|v| v as f32).collect(),
            material_index: vec![1, 1, 2, 2],
            materials: vec!["a\\P_000-000.rvmat".into(), "a\\P_000-001.rvmat".into()],
            objects: vec![
                WrpObject { matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 5.0, 6.0, 7.0], id: 0, model: "dz\\a.p3d".into(), underground: newer },
                WrpObject { matrix: [0.0; 12], id: 1, model: "dz\\b.p3d".into(), underground: false },
            ],
            newer_format: newer,
        }
    }

    #[test]
    fn round_trip_both_formats() {
        for newer in [false, true] {
            let w = sample(newer);
            let mut b = Vec::new();
            w.write(&mut b).unwrap();
            let r = Wrp::parse(&b).unwrap();
            assert_eq!(r.objects, w.objects);
            assert_eq!(r.materials, w.materials);
            assert_eq!(r.elevations, w.elevations);
            assert_eq!(r.material_index, w.material_index);
            assert_eq!(r.cell(), 6.0);
        }
    }

    #[test]
    fn other_binarised_versions_are_refused_with_a_reason() {
        let e = Wrp::parse(b"OPRW\x19\0\0\0....").unwrap_err().to_string();
        assert!(e.contains("version 25"), "{e}");
    }

    /// A binarised world of 2 × 2 land cells and 16 × 16 heights, laid out as the game's are.
    fn binarised_sample() -> Vec<u8> {
        let mut b = Vec::new();
        let u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        b.extend_from_slice(b"OPRW");
        u32(&mut b, 32);
        b.extend_from_slice(b"0FNE\x01\0\0\0\0");
        for v in [2, 2, 16, 16] {
            u32(&mut b, v);
        }
        b.extend_from_slice(&48f32.to_le_bytes());
        // Geography and sound map: one leaf for all.
        for _ in 0..2 {
            b.extend_from_slice(&[0, 9, 9, 9, 9]);
        }
        u32(&mut b, 1);
        b.extend_from_slice(&[0u8; 12]);
        // Materials: the tree covers 8 × 4 cells; the first row of leaves holds row 0 of the
        // grid (materials 1 and 2), the second row holds row 1 (material 2 twice).
        b.push(1);
        b.extend_from_slice(&0u16.to_le_bytes());
        for i in 0..16u16 {
            let v: [u16; 2] = match i { 0 => [1, 2], 4 => [2, 2], _ => [7, 7] };
            b.extend_from_slice(&v[0].to_le_bytes());
            b.extend_from_slice(&v[1].to_le_bytes());
        }
        u32(&mut b, 3);
        b.extend_from_slice(b"abc");
        let heights: Vec<u8> = (0..256).flat_map(|v| (v as f32).to_le_bytes()).collect();
        b.extend_from_slice(&crate::paa_write::lzo1x_compress(&heights));
        u32(&mut b, 3);
        b.extend_from_slice(b"\0\0a\\p_000-001.rvmat\0\0a\\p_000-000.rvmat\0\0");
        u32(&mut b, 2);
        b.extend_from_slice(b"dz\\a.p3d\0dz\\b.p3d\0");
        u32(&mut b, 1);
        b.extend_from_slice(b"Land_B\0dz\\b.p3d\0");
        b.extend_from_slice(&[0u8; 20]);
        b.extend_from_slice(&[0, 0, 0, 0, 0]);
        u32(&mut b, 2 * 64);
        b.extend_from_slice(&[0, 0, 0, 0, 0]);
        u32(&mut b, 8);
        // Parts of the world not read here.
        b.extend_from_slice(&[0xEE; 37]);
        for (id, model, x) in [(5u32, 1u32, 10.0f32), (6, 0, 20.0)] {
            u32(&mut b, id);
            u32(&mut b, model);
            for v in [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, x, 3.0, 30.0f32] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            u32(&mut b, 2);
            u32(&mut b, 0);
        }
        b.extend_from_slice(&[0xAB; 8]);
        b
    }

    #[test]
    fn binarised_worlds_are_read() {
        let w = Wrp::parse(&binarised_sample()).unwrap();
        assert_eq!((w.land_x, w.land_y, w.terrain_x, w.terrain_y), (2, 2, 16, 16));
        assert_eq!(w.cell(), 6.0);
        assert_eq!(w.elevations[17], 17.0);
        assert_eq!(w.material_index, vec![1, 2, 2, 2]);
        assert_eq!(w.materials, vec!["a\\p_000-001.rvmat".to_string(), "a\\p_000-000.rvmat".into()]);
        assert_eq!(w.objects.len(), 2);
        assert_eq!((w.objects[0].id, w.objects[0].model.as_str(), w.objects[0].matrix[9]), (5, "dz\\b.p3d", 10.0));
        assert_eq!((w.objects[1].model.as_str(), w.objects[1].matrix[11]), ("dz\\a.p3d", 30.0));
        // A cut-off file is refused, not misread.
        let b = binarised_sample();
        assert!(Wrp::parse(&b[..b.len() - 100]).is_err());
    }

    /// Reads the game's own Chernarus when the P: drive is mounted.
    #[test]
    fn game_worlds_are_read() {
        let Ok(bytes) = std::fs::read("P:/DZ/worlds/chernarusplus/world/ChernarusPlus.wrp") else { return };
        let w = Wrp::parse(&bytes).unwrap();
        assert_eq!((w.land_x, w.terrain_x, w.cell()), (256, 2048, 7.5));
        assert!(w.objects.len() > 1_000_000);
        let (lo, hi) = w.elevations.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        assert!(lo < -50.0 && hi > 400.0 && hi < 1000.0, "{lo} {hi}");
        // Material tiles of 8 × 8 land cells, numbered from the north.
        let name = |x: usize, y: usize| &w.materials[w.material_index[y * 256 + x] as usize - 1];
        assert!(name(0, 0).contains("p_000-031"), "{}", name(0, 0));
        assert!(name(200, 100).contains("p_025-019"), "{}", name(200, 100));
        assert!(w.objects.iter().all(|o| o.model.ends_with(".p3d") && (0.0..15360.0).contains(&o.matrix[9])));
    }

    /// Reads a real Terrain Builder world when the P: drive is mounted.
    #[test]
    fn real_worlds_parse_and_rewrite_identically() {
        for path in ["P:/Balticrus/world/Balticrus.wrp", "P:/DolinaBobru/world/dolinabobru.wrp"] {
            let Ok(bytes) = std::fs::read(path) else { continue };
            let w = Wrp::parse(&bytes).unwrap();
            assert!(w.objects.len() > 1000);
            let mut out = Vec::with_capacity(bytes.len());
            w.write(&mut out).unwrap();
            // Terrain Builder leaves uninitialised bytes in the object flags and the end
            // record, everything else has to match.
            assert_eq!(out.len(), bytes.len());
            let r = Wrp::parse(&out).unwrap();
            assert_eq!(r.objects, w.objects);
            assert_eq!(r.elevations, w.elevations);
            assert_eq!(&out[..1 << 20], &bytes[..1 << 20]);
        }
    }
}
