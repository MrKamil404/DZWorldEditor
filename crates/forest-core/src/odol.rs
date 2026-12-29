//! Minimal reader for binarised (ODOL) P3D models: LOD resolutions, vertex positions and
//! named selections. Enough to measure track models shipped only as ODOL (DayZ 1.30 is
//! version 56); materials, normals and animations are skipped.
use anyhow::{Context, Result, bail, ensure};

/// One LOD: its resolution, vertex positions (model x, y, z) and named selections with
/// their vertex indices.
#[derive(Debug, Default)]
pub struct Lod {
    pub resolution: f32,
    pub vertices: Vec<[f32; 3]>,
    pub selections: Vec<(String, Vec<u16>)>,
    /// Texture paths of the LOD.
    pub textures: Vec<String>,
    /// Polygons as vertex indices (3 or 4).
    pub faces: Vec<Vec<u16>>,
    /// Texture index of each face (`u16::MAX` when none).
    pub face_textures: Vec<u16>,
    /// Material of each face (-1 when none).
    pub face_materials: Vec<i32>,
    pub materials: Vec<Material>,
    /// First UV set, one per vertex.
    pub uvs: Vec<[f32; 2]>,
    /// Second UV set, empty when the LOD has only one.
    pub uvs2: Vec<[f32; 2]>,
    /// Models placed in the LOD: path as written (often without `.p3d`) and the 4×3 matrix
    /// (three axis columns, then the position) in the LOD's coordinates.
    pub proxies: Vec<(String, [f32; 12])>,
    /// Normal of each vertex as the model stores it; empty when it could not be read.
    /// Its sign is not settled here: compare with the faces before use.
    pub normals: Vec<[f32; 3]>,
    /// The faces of each named selection (same order as `selections`), from its own list of
    /// faces and from the sections it names: a part moved by an animation (`doors1`) is often
    /// held by sections only, with no points listed.
    pub selection_faces: Vec<Vec<u32>>,
    /// Per-vertex weights (0..=255) for each named selection, in the same order as
    /// `selections`. Empty for a selection when all of its listed vertices have weight 1.0.
    pub selection_weights: Vec<Vec<u8>>,
    /// Mapping from LOD sub-skeleton bone index to model skeleton bone index.
    pub sub_skeleton_to_skeleton: Vec<i32>,
    /// Per-vertex skeletal skinning weights from ODOL `VertexBoneRef` (`AnimationRTWeight`):
    /// up to 4 `(model_skeleton_bone_idx, weight_0_255)` pairs per vertex. Empty for rigid models.
    pub vertex_bones: Vec<[(u16, u8); 4]>,
    /// One flag per face: true when the face is a proxy placeholder triangle (from a proxy's
    /// section/selection or a `proxy:` named selection). The game never draws these even when
    /// a texture or material was accidentally assigned to them in Object Builder.
    pub proxy_faces: Vec<bool>,
}
impl Lod {
    /// The faces of the named selection `name` (case-insensitive); empty when there is none.
    pub fn faces_of(&self, name: &str) -> &[u32] {
        self.selections
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name))
            .and_then(|i| self.selection_faces.get(i))
            .map_or(&[], |f| f.as_slice())
    }
    /// First vertex of a named selection (case-insensitive).
    pub fn point(&self, name: &str) -> Option<[f32; 3]> {
        self.selections
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .and_then(|(_, v)| v.first())
            .and_then(|&i| self.vertices.get(i as usize).copied())
    }
}
/// Resolution of the geometry (collision) LOD.
pub const GEOMETRY: f32 = 1e13;
/// Resolution of the memory LOD.
pub const MEMORY: f32 = 1e15;
/// Resolution of the roadway (walkable floors & stairs) LOD.
pub const ROADWAY: f32 = 3e15;
/// Resolution of the view geometry LOD.
pub const VIEW_GEOMETRY: f32 = 6e15;
/// Resolution of the fire geometry LOD.
pub const FIRE_GEOMETRY: f32 = 7e15;

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}
impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.p.checked_add(n).context("Rozmiar ODOL")?;
        let s = self.b.get(self.p..end).context("Incomplete ODOL file")?;
        self.p = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into()?))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into()?))
    }
    fn count(&mut self) -> Result<usize> {
        let n = self.i32()?;
        ensure!((0..=50_000_000).contains(&n), "Invalid ODOL element count");
        Ok(n as usize)
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        self.bytes(n).map(|_| ())
    }
    fn cstring(&mut self) -> Result<String> {
        let rest = self.b.get(self.p..).context("Incomplete ODOL file")?;
        let end = rest.iter().position(|&c| c == 0).context("Unterminated ODOL string")?;
        let s = String::from_utf8_lossy(&rest[..end]).into_owned();
        self.p += end + 1;
        Ok(s)
    }
    /// `size` bytes, LZO-compressed when 1024 bytes or more.
    fn compressed(&mut self, size: usize) -> Result<Vec<u8>> {
        if size < 1024 {
            return Ok(self.bytes(size)?.to_vec());
        }
        let rest = self.b.get(self.p..).context("Incomplete ODOL file")?;
        let (data, used) = lzo1x_decompress(rest, size)?;
        self.p += used;
        Ok(data)
    }
    /// Compressed array: element count, then `count × element` bytes.
    fn compressed_array(&mut self, element: usize) -> Result<(usize, Vec<u8>)> {
        let n = self.count()?;
        Ok((n, self.compressed(n.checked_mul(element).context("Rozmiar ODOL")?)?))
    }
    /// Compressed array that may instead store one value repeated `count` times.
    fn compressed_fill(&mut self, element: usize) -> Result<()> {
        let n = self.count()?;
        if self.u8()? != 0 {
            self.skip(element)
        } else {
            self.compressed(n.checked_mul(element).context("Rozmiar ODOL")?).map(|_| ())
        }
    }
}

/// LZO1X decompression of exactly `expected` bytes; returns the data and input consumed.
pub fn lzo1x_decompress(input: &[u8], expected: usize) -> Result<(Vec<u8>, usize)> {
    let mut out: Vec<u8> = Vec::with_capacity(expected);
    let mut ip = 0usize;
    let byte = |ip: &mut usize| -> Result<usize> {
        let b = *input.get(*ip).context("Corrupt LZO data")?;
        *ip += 1;
        Ok(b as usize)
    };
    let copy_literal = |out: &mut Vec<u8>, ip: &mut usize, n: usize| -> Result<()> {
        let s = input.get(*ip..*ip + n).context("Corrupt LZO data")?;
        out.extend_from_slice(s);
        *ip += n;
        Ok(())
    };
    let copy_match = |out: &mut Vec<u8>, distance: usize, n: usize| -> Result<()> {
        ensure!(distance >= 1 && distance <= out.len(), "Corrupt LZO data");
        let start = out.len() - distance;
        for i in 0..n {
            let b = out[start + i];
            out.push(b);
        }
        Ok(())
    };
    // Number of literals copied after the previous instruction (0–3), from its low bits.
    let mut state;
    let first = *input.first().context("Empty LZO data")? as usize;
    if first > 17 {
        ip += 1;
        let n = first - 17;
        copy_literal(&mut out, &mut ip, n)?;
        state = if n < 4 { n } else { 4 };
    } else {
        state = 0;
    }
    loop {
        ensure!(out.len() <= expected, "Corrupt LZO data");
        let t = byte(&mut ip)?;
        if t < 16 {
            if state == 0 {
                // Literal run.
                let mut n = t;
                if n == 0 {
                    n = 15;
                    loop {
                        let b = byte(&mut ip)?;
                        if b != 0 {
                            n += b;
                            break;
                        }
                        n += 255;
                    }
                }
                copy_literal(&mut out, &mut ip, n + 3)?;
                state = 4;
                continue;
            }
            let b = byte(&mut ip)?;
            if state == 4 {
                // Three-byte match at distance 2049–3072 after a long literal run.
                copy_match(&mut out, 1 + 0x0800 + (t >> 2) + (b << 2), 3)?;
            } else {
                // Two-byte match after a short literal run.
                copy_match(&mut out, 1 + (t >> 2) + (b << 2), 2)?;
            }
            state = t & 3;
        } else if t >= 64 {
            let b = byte(&mut ip)?;
            copy_match(&mut out, 1 + ((t >> 2) & 7) + (b << 3), (t >> 5) + 1)?;
            state = t & 3;
        } else if t >= 32 {
            let mut n = t & 31;
            if n == 0 {
                n = 31;
                loop {
                    let b = byte(&mut ip)?;
                    if b != 0 {
                        n += b;
                        break;
                    }
                    n += 255;
                }
            }
            let (b0, b1) = (byte(&mut ip)?, byte(&mut ip)?);
            copy_match(&mut out, 1 + (b0 >> 2) + (b1 << 6), n + 2)?;
            state = b0 & 3;
        } else {
            // 16–31: far match or end of stream.
            let mut n = t & 7;
            if n == 0 {
                n = 7;
                loop {
                    let b = byte(&mut ip)?;
                    if b != 0 {
                        n += b;
                        break;
                    }
                    n += 255;
                }
            }
            let (b0, b1) = (byte(&mut ip)?, byte(&mut ip)?);
            let distance = ((t & 8) << 11) + (b0 >> 2) + (b1 << 6);
            if distance == 0 {
                break;
            }
            copy_match(&mut out, distance + 0x4000, n + 2)?;
            state = b0 & 3;
        }
        if state > 0 && state < 4 {
            copy_literal(&mut out, &mut ip, state)?;
        }
    }
    ensure!(out.len() == expected, "LZO data size does not match the ODOL");
    Ok((out, ip))
}

/// LOD resolutions and byte ranges. The table follows the variable-length model info, so it
/// is located by its own consistency: start/end offsets, flags and metadata must lead exactly
/// to the first LOD.
/// ODOL version and (resolution, start, end) of every LOD.
type LodTable = (u32, Vec<(f32, usize, usize)>);
fn lod_table(b: &[u8]) -> Result<LodTable> {
    ensure!(b.starts_with(b"ODOL"), "This is not an ODOL model");
    let mut r = Reader { b, p: 4 };
    let version = r.u32()?;
    ensure!((53..=60).contains(&version), "Unsupported ODOL version {version}");
    let n = r.count()?;
    ensure!((1..=64).contains(&n), "Invalid LOD count in ODOL");
    let resolutions: Vec<f32> = (0..n).map(|_| r.f32()).collect::<Result<_>>()?;
    let word = |p: usize| b.get(p..p + 4).map(|w| u32::from_le_bytes(w.try_into().unwrap()) as usize);
    'scan: for p in r.p..b.len().saturating_sub(n * 9) {
        let mut ranges = Vec::with_capacity(n);
        for i in 0..n {
            let (Some(s), Some(e)) = (word(p + i * 4), word(p + (n + i) * 4)) else {
                continue 'scan;
            };
            if s <= p || e <= s || e > b.len() {
                continue 'scan;
            }
            ranges.push((s, e));
        }
        let mut q = p + n * 8;
        let mut meta = 0;
        for i in 0..n {
            match b.get(q + i) {
                Some(0) => meta += 1,
                Some(1) => {}
                _ => continue 'scan,
            }
        }
        q += n + meta * 25;
        if ranges.iter().map(|r| r.0).min() != Some(q) {
            continue;
        }
        let mut sorted = ranges.clone();
        sorted.sort();
        if sorted.windows(2).any(|w| w[0].1 > w[1].0) {
            continue;
        }
        return Ok((
            version,
            resolutions.into_iter().zip(ranges).map(|(res, (s, e))| (res, s, e)).collect(),
        ));
    }
    bail!("LOD table not found in ODOL")
}

fn read_lod(b: &[u8], start: usize, resolution: f32) -> Result<Lod> {
    let mut r = Reader { b, p: start };
    let mut proxies = Vec::new();
    let mut proxy_refs: Vec<(i32, i32)> = Vec::new();
    for _ in 0..r.count()? {
        // Proxy: model name, 4×3 matrix, sequence ID, named selection index, bone index, section index.
        let name = r.cstring()?;
        let m = r.bytes(48)?;
        let matrix: [f32; 12] = std::array::from_fn(|k| f32::from_le_bytes([m[k * 4], m[k * 4 + 1], m[k * 4 + 2], m[k * 4 + 3]]));
        proxies.push((name, matrix));
        let _sequence_id = r.i32()?;
        let selection_idx = r.i32()?;
        let _bone_idx = r.i32()?;
        let section_idx = r.i32()?;
        proxy_refs.push((selection_idx, section_idx));
    }
    let n = r.count()?;
    let sub_raw = r.bytes(n * 4)?;
    let sub_skeleton_to_skeleton: Vec<i32> = (0..n)
        .map(|i| i32::from_le_bytes(sub_raw[i * 4..i * 4 + 4].try_into().unwrap()))
        .collect();
    for _ in 0..r.count()? {
        let n = r.count()?;
        r.skip(n * 4)?;
    }
    // Vertex count, face area, hints, bounding box, centre and radius.
    r.skip(4 + 4 + 8 + 36 + 4)?;
    let mut textures = Vec::new();
    for _ in 0..r.count()? {
        textures.push(r.cstring()?);
    }
    let mut materials = Vec::new();
    for _ in 0..r.count()? {
        materials.push(read_material(&mut r)?);
    }
    r.compressed_array(2)?;
    r.compressed_array(2)?;
    // Faces: count, allocation size, reserved word, then (vertex count, indices).
    let count = r.count()?;
    r.skip(4 + 2)?;
    let mut faces = Vec::with_capacity(count);
    for _ in 0..count {
        let k = r.u8()? as usize;
        let data = r.bytes(k * 2)?;
        faces.push((0..k).map(|i| u16::from_le_bytes([data[i * 2], data[i * 2 + 1]])).collect::<Vec<_>>());
    }
    // Sections give face ranges as byte offsets: 8 per triangle, 10 per quad.
    let mut offsets = Vec::with_capacity(faces.len());
    let mut offset = 0;
    for f in &faces {
        offsets.push(offset);
        offset += if f.len() == 4 { 10 } else { 8 };
    }
    let mut face_textures = vec![u16::MAX; faces.len()];
    let mut face_materials = vec![-1i32; faces.len()];
    let mut sections: Vec<(i32, i32)> = Vec::new();
    for _ in 0..r.count()? {
        let lower = r.i32()?;
        let upper = r.i32()?;
        sections.push((lower, upper));
        r.skip(12)?;
        let texture = u16::from_le_bytes(r.bytes(2)?.try_into().unwrap());
        r.skip(4)?;
        let material = r.i32()?;
        if material == -1 {
            r.cstring()?;
        }
        let n = r.count()?;
        r.skip(n * 4)?;
        // Surfaces without a texture take the colour map of their material.
        let mut texture = texture;
        if texture == u16::MAX && material >= 0 {
            if let Some(name) = materials.get(material as usize).and_then(|m: &Material| diffuse_stage(&m.stages.iter().map(|s| s.texture.clone()).collect::<Vec<_>>())) {
                let slot = textures.iter().position(|t| *t == name).unwrap_or_else(|| {
                    textures.push(name);
                    textures.len() - 1
                });
                texture = slot as u16;
            }
        }
        for (i, &o) in offsets.iter().enumerate() {
            if o >= lower && o < upper {
                face_textures[i] = texture;
                face_materials[i] = material;
            }
        }
    }
    let mut selections = Vec::new();
    let mut selection_faces = Vec::new();
    let mut selection_weights = Vec::new();
    for _ in 0..r.count()? {
        let name = r.cstring()?;
        let (count, data) = r.compressed_array(2)?;
        let mut own: Vec<u32> = (0..count)
            .map(|i| u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]) as u32)
            .collect();
        r.skip(4 + 1)?;
        let (count, data) = r.compressed_array(4)?;
        for i in 0..count {
            let s = i32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap());
            if let Some(&(lower, upper)) = usize::try_from(s).ok().and_then(|s| sections.get(s)) {
                own.extend(offsets.iter().enumerate().filter(|(_, o)| **o >= lower && **o < upper).map(|(f, _)| f as u32));
            }
        }
        own.sort_unstable();
        own.dedup();
        let (count, data) = r.compressed_array(2)?;
        let indices = (0..count)
            .map(|i| u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]))
            .collect();
        let weights_len = r.count()?;
        let weights = r.compressed(weights_len)?;
        selections.push((name, indices));
        selection_faces.push(own);
        selection_weights.push(weights);
    }
    let mut proxy_faces = vec![false; faces.len()];
    for &(selection_idx, section_idx) in &proxy_refs {
        if let Some(&(lower, upper)) = usize::try_from(section_idx).ok().and_then(|s| sections.get(s)) {
            for (fi, &o) in offsets.iter().enumerate() {
                if o >= lower && o < upper {
                    proxy_faces[fi] = true;
                }
            }
        }
        if let Some(sel_faces) = usize::try_from(selection_idx).ok().and_then(|s| selection_faces.get(s)) {
            for &fi in sel_faces {
                if let Some(flag) = proxy_faces.get_mut(fi as usize) {
                    *flag = true;
                }
            }
        }
    }
    for ((name, _), sel_faces) in selections.iter().zip(&selection_faces) {
        if name.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("proxy:")) {
            for &fi in sel_faces {
                if let Some(flag) = proxy_faces.get_mut(fi as usize) {
                    *flag = true;
                }
            }
        }
    }
    for _ in 0..r.count()? {
        r.cstring()?;
        r.cstring()?;
    }
    for _ in 0..r.count()? {
        r.skip(4)?;
        let n = r.count()?;
        r.skip(n * 12)?;
    }
    // Icon colour, selected colour, special flags.
    r.skip(12)?;
    // Vertex data: simple-bone flag, size, clip flags, UV sets, then positions.
    r.skip(1 + 4)?;
    r.compressed_fill(4)?;
    let mut uv_sets = 1;
    let mut i = 0;
    let mut uvs = Vec::new();
    let mut uvs2 = Vec::new();
    while i < uv_sets {
        let range: Vec<f32> = (0..4).map(|_| r.f32()).collect::<Result<_>>()?;
        let n = r.count()?;
        let raw = if r.u8()? != 0 { r.bytes(4)?.repeat(n) } else { r.compressed(n * 4)? };
        let decode = |v: i16, min: f32, max: f32| (v as f32 + 32767.) / 65536. * (max - min) + min;
        let set: Vec<[f32; 2]> = (0..n)
            .map(|k| {
                let u = i16::from_le_bytes([raw[k * 4], raw[k * 4 + 1]]);
                let v = i16::from_le_bytes([raw[k * 4 + 2], raw[k * 4 + 3]]);
                [decode(u, range[0], range[2]), decode(v, range[1], range[3])]
            })
            .collect();
        if i == 0 {
            uvs = set;
            uv_sets = r.count()?.max(1);
        } else if i == 1 {
            uvs2 = set;
        }
        i += 1;
    }
    let (count, data) = r.compressed_array(12)?;
    let f = |o: usize| f32::from_le_bytes(data[o..o + 4].try_into().unwrap());
    let vertices: Vec<[f32; 3]> = (0..count).map(|i| [f(i * 12), f(i * 12 + 4), f(i * 12 + 8)]).collect();
    let normals = read_normals(&mut r, vertices.len()).unwrap_or_default();
    let vertex_bones = if !normals.is_empty() && !sub_skeleton_to_skeleton.is_empty() {
        read_vertex_bones(&mut r, vertices.len(), &sub_skeleton_to_skeleton).unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(Lod { resolution, vertices, selections, textures, faces, face_textures, face_materials, materials, uvs, uvs2, normals, proxies, selection_faces, selection_weights, sub_skeleton_to_skeleton, vertex_bones, proxy_faces })
}

/// Reads STCoords (skipped) and `VertexBoneRef` (`AnimationRTWeight`, 12 bytes per vertex)
/// following the vertex normals in a skinned ODOL LOD.
fn read_vertex_bones(r: &mut Reader, vertices: usize, sub_to_skel: &[i32]) -> Result<Vec<[(u16, u8); 4]>> {
    // 1. STCoords: count + compressed array of either 24 bytes (6 floats) or 8 bytes (2 packed normals).
    let st_count = r.count()?;
    if st_count > 0 {
        let st_start = r.p;
        let mut ok = false;
        for elem in [8usize, 24usize] {
            r.p = st_start;
            if r.compressed(st_count.checked_mul(elem).context("STCoords size")?).is_ok() {
                // Verify the next word looks like VertexBoneRef count (0 or == vertices).
                let peek = r.p;
                if let Ok(vb_n) = r.count() {
                    if vb_n == 0 || vb_n == vertices {
                        r.p = peek;
                        ok = true;
                        break;
                    }
                }
            }
        }
        ensure!(ok, "Could not skip ODOL STCoords");
    }
    // 2. VertexBoneRef: count (0 or vertices) * 12 bytes (`u32 pair_count` + 4 * `(u8 sub_bone, u8 weight)`).
    let vb_count = r.count()?;
    if vb_count == 0 {
        return Ok(Vec::new());
    }
    ensure!(vb_count == vertices, "ODOL VertexBoneRef count mismatch ({vb_count} != {vertices})");
    let data = r.compressed(vb_count * 12)?;
    let mut out = Vec::with_capacity(vb_count);
    for i in 0..vb_count {
        let o = i * 12;
        let pair_count = u32::from_le_bytes(data[o..o + 4].try_into().unwrap()).min(4) as usize;
        let mut entry = [(0u16, 0u8); 4];
        for k in 0..pair_count {
            let sub_idx = data[o + 4 + k * 2] as usize;
            let weight = data[o + 4 + k * 2 + 1];
            let skel_idx = sub_to_skel.get(sub_idx).copied().unwrap_or(0).max(0) as u16;
            entry[k] = (skel_idx, weight);
        }
        out.push(entry);
    }
    Ok(out)
}

/// Normals follow the positions: either three floats each or packed ten bits to a component.
/// Which of the two a file uses is told by the vectors coming out one unit long.
fn read_normals(r: &mut Reader, vertices: usize) -> Result<Vec<[f32; 3]>> {
    let count = r.count()?;
    ensure!(count == vertices && count > 0, "ODOL normal count");
    let fill = r.u8()? != 0;
    let start = r.p;
    for size in [12usize, 4] {
        r.p = start;
        let data = if fill {
            match r.bytes(size) {
                Ok(d) => d.repeat(count),
                Err(_) => continue,
            }
        } else {
            match r.compressed(count * size) {
                Ok(d) => d,
                Err(_) => continue,
            }
        };
        let normal = |i: usize| -> [f32; 3] {
            if size == 12 {
                std::array::from_fn(|k| f32::from_le_bytes(data[i * 12 + k * 4..i * 12 + k * 4 + 4].try_into().unwrap()))
            } else {
                let v = u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap());
                std::array::from_fn(|k| {
                    let c = ((v >> (10 * k)) & 0x3FF) as i32;
                    (if c > 511 { c - 1024 } else { c }) as f32 / 511.0
                })
            }
        };
        let step = (count / 64).max(1);
        // A few vertices of a model may carry no normal at all.
        let sampled = (0..count).step_by(step).count();
        let unit = (0..count)
            .step_by(step)
            .filter(|&i| {
                let n = normal(i);
                let l = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
                l.is_finite() && (0.8..1.25).contains(&l)
            })
            .count();
        if unit * 10 >= sampled * 8 {
            return Ok((0..count).map(normal).collect());
        }
    }
    bail!("Unknown ODOL normal encoding")
}

/// The stage holding the colour of a material, by the texture naming convention.
/// Environment maps (`env_*_co.paa`, typically Stage7) are skipped so they are never used as albedo.
fn diffuse_stage(stages: &[String]) -> Option<String> {
    let has = |suffix: &str| stages.iter().find(|s| {
        let l = s.to_ascii_lowercase();
        let file = l.rsplit(['\\', '/']).next().unwrap_or(&l);
        !l.starts_with('#') && !file.starts_with("env_") && l.rsplit('.').nth(1).is_some_and(|stem| stem.ends_with(suffix))
    });
    ["_co", "_ca", "_mco", "_mca", "_mc", "_lco"].iter().find_map(|s| has(s)).cloned()
}

/// One texture stage of a material.
#[derive(Debug, Clone, Default)]
pub struct Stage {
    pub texture: String,
    /// Index into `Material::transforms`.
    pub transform: u32,
}

/// UV source and 4x3 matrix (aside, up, dir, pos) of a texture coordinate generator.
#[derive(Debug, Clone, Default)]
pub struct TexGen {
    /// 1 is the first UV set, 5 the second.
    pub source: u32,
    pub matrix: [f32; 12],
}

/// `renderFlags[]` bits of a material.
pub mod render_flag {
    pub const ALWAYS_IN_SHADOW: u32 = 1;
    pub const NO_Z_WRITE: u32 = 1 << 1;
    pub const NO_COLOR_WRITE: u32 = 1 << 4;
    pub const NO_ALPHA_WRITE: u32 = 1 << 5;
    pub const ADD_BLEND: u32 = 1 << 6;
    pub const ALPHA_TEST_32: u32 = 1 << 7;
    pub const ALPHA_TEST_64: u32 = 1 << 8;
    pub const ALPHA_TEST_128: u32 = 1 << 9;
}

/// An RVMAT, as binarised into a model or read from its file.
#[derive(Debug, Clone)]
pub struct Material {
    pub name: String,
    /// Engine number of `PixelShaderID`, see `rvmat::pixel_shader_id`.
    pub pixel_shader: u32,
    pub vertex_shader: u32,
    pub emissive: [f32; 4],
    pub ambient: [f32; 4],
    pub diffuse: [f32; 4],
    pub forced_diffuse: [f32; 4],
    pub specular: [f32; 4],
    pub specular_power: f32,
    /// `render_flag` bits.
    pub render_flags: u32,
    /// `multiTopProjectionLayer` with the angles (degrees from straight up) it fades in over.
    pub top_projection: Option<(u32, f32, f32)>,
    /// Stage 0 is the texture of the face; the others follow the `StageN` classes.
    pub stages: Vec<Stage>,
    pub transforms: Vec<TexGen>,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            name: String::new(),
            pixel_shader: 0,
            vertex_shader: 0,
            emissive: [0.0, 0.0, 0.0, 1.0],
            ambient: [1.0; 4],
            diffuse: [1.0; 4],
            forced_diffuse: [0.0; 4],
            specular: [0.0, 0.0, 0.0, 1.0],
            specular_power: 1.0,
            render_flags: 0,
            top_projection: None,
            stages: Vec::new(),
            transforms: Vec::new(),
        }
    }
}

fn read_material(r: &mut Reader) -> Result<Material> {
    let name = r.cstring()?;
    let version = r.u32()?;
    // Emissive, ambient, diffuse, forced diffuse, specular, a spare, plant wind, specular again.
    let mut colors = [[0.0f32; 4]; 8];
    for c in &mut colors {
        for v in c.iter_mut() {
            *v = r.f32()?;
        }
    }
    let specular_power = r.f32()?;
    // Two words, tree colorization, two more words.
    r.skip(8 + 16 + 8)?;
    let top_layer = r.i32()?;
    let (top_start, top_end) = (r.f32()?, r.f32()?);
    if version >= 20 {
        r.skip(7 * 4)?;
    } else {
        // Older materials end the block before the projection settings.
        r.p -= 20;
    }
    let pixel_shader = r.u32()?;
    let vertex_shader = r.u32()?;
    // Main light and fog mode.
    r.skip(8)?;
    r.cstring()?;
    r.skip(4)?;
    let render_flags = r.u32()?;
    let stage_count = r.count()?;
    let transform_count = r.count()?;
    let mut stages = Vec::with_capacity(stage_count);
    for _ in 0..stage_count {
        r.skip(4)?;
        let texture = r.cstring()?;
        let transform = r.u32()?;
        r.skip(1)?;
        stages.push(Stage { texture, transform });
    }
    let mut transforms = Vec::with_capacity(transform_count);
    for _ in 0..transform_count {
        let source = r.u32()?;
        let mut matrix = [0.0; 12];
        for v in &mut matrix {
            *v = r.f32()?;
        }
        transforms.push(TexGen { source, matrix });
    }
    // Texture stage TI.
    r.skip(4)?;
    r.cstring()?;
    r.skip(5)?;
    let top_projection = (version >= 20 && top_layer >= 0).then_some((top_layer as u32, top_start, top_end));
    Ok(Material {
        name,
        pixel_shader,
        vertex_shader,
        emissive: colors[0],
        ambient: colors[1],
        diffuse: colors[2],
        forced_diffuse: colors[3],
        specular: colors[4],
        specular_power,
        render_flags,
        top_projection,
        stages,
        transforms,
    })
}

/// Resolution of every LOD of an ODOL file, in the file's order.
pub fn resolutions(b: &[u8]) -> Result<Vec<f32>> {
    Ok(lod_table(b)?.1.into_iter().map(|l| l.0).collect())
}

/// Bounding centre of an ODOL model from its header: the offset subtracted from every LOD's
/// vertices when the model was binarised.
pub fn bounding_center(b: &[u8]) -> Option<[f32; 3]> {
    if !b.starts_with(b"ODOL") {
        return None;
    }
    let f = |p: usize| Some(f32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?));
    let n = u32::from_le_bytes(b.get(8..12)?.try_into().ok()?) as usize;
    if !(1..=64).contains(&n) {
        return None;
    }
    let center_at = 12 + n * 4 + 96;
    let center = [f(center_at)?, f(center_at + 4)?, f(center_at + 8)?];
    if !center.iter().all(|v| v.is_finite() && v.abs() < 20000.0) {
        return None;
    }
    Some(center)
}

/// Transform kind of a `model.cfg` animation compiled into an ODOL header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnimKind {
    /// Hinge rotation around `axis_pos` + `axis_dir` (radians).
    Rotation { angle0: f32, angle1: f32 },
    /// Sliding translation along `axis_dir` (metres).
    Translation { offset0: f32, offset1: f32 },
    /// Direct axis transform (rotation + translation).
    Direct { axis_pos: [f32; 3], axis_dir: [f32; 3], angle: f32, axis_offset: f32 },
    /// Visibility hide animation.
    Hide { hide_value: f32, unhide_value: f32 },
}

/// One animation entry compiled into an ODOL model's `ModelInfo`.
#[derive(Debug, Clone)]
pub struct AnimClass {
    pub name: String,
    pub source: String,
    pub min_phase: f32,
    pub max_phase: f32,
    pub min_value: f32,
    pub max_value: f32,
    pub kind: AnimKind,
    /// Bone name in the model's skeleton (matches the named selection in Visual/Geometry LODs).
    pub bone: String,
    /// Axis origin in ODOL-centred model coordinates (same space as LOD vertices).
    pub axis_pos: [f32; 3],
    /// Unit axis direction in model coordinates.
    pub axis_dir: [f32; 3],
}

/// Skeleton and compiled `model.cfg` animations (doors, gates, hatches, ...) read from an ODOL header.
#[derive(Debug, Clone, Default)]
pub struct ModelAnimations {
    pub skeleton_name: String,
    /// `(bone_name, parent_name)` pairs from the ODOL skeleton.
    pub bones: Vec<(String, String)>,
    pub animations: Vec<AnimClass>,
}

/// Reads the skeleton and compiled `model.cfg` animations (such as building doors) from an ODOL v53–60 header.
pub fn read_animations(b: &[u8]) -> Result<ModelAnimations> {
    let (_, table) = lod_table(b)?;
    let n_lods = table.len();
    let skel_off = 12 + n_lods * 4 + 216;
    ensure!(skel_off < b.len(), "ODOL header too short for skeleton");
    let mut r = Reader { b, p: skel_off };
    let skeleton_name = r.cstring()?;
    let mut bones = Vec::new();
    if !skeleton_name.is_empty() {
        let _is_inherited = r.u8()?;
        let bone_count = r.count()?;
        ensure!(bone_count <= 4096, "Invalid ODOL bone count");
        for _ in 0..bone_count {
            let name = r.cstring()?;
            let parent = r.cstring()?;
            bones.push((name, parent));
        }
    }
    if bones.is_empty() {
        return Ok(ModelAnimations { skeleton_name, bones, animations: Vec::new() });
    }
    // Skip model-level metadata between Skeleton and Animations:
    // unknown(1), property/version flag (count + byte), mass/armor floats (16),
    // 14 special LOD indices (14), unknown array/word (4), class + mapType cstrings, 6 bytes.
    let _u0 = r.u8()?;
    let _sub_n = r.count()?;
    if _sub_n > 0 {
        let fill = r.u8()?;
        if fill == 0 {
            // Single zero byte or compressed blob depending on sub_n; DayZ v56 writes `4, 0` (5 bytes total).
            // Verify by checking whether the following 16+14+4 bytes lead to valid ASCII class strings.
            let _ = fill;
        }
    }
    r.skip(16 + 14 + 4)?;
    let _class_name = r.cstring()?;
    let _map_type = r.cstring()?;
    r.skip(6)?;
    let has_anims = r.u8()?;
    if has_anims == 0 {
        return Ok(ModelAnimations { skeleton_name, bones, animations: Vec::new() });
    }
    let anim_count = r.count()?;
    ensure!(anim_count <= 2048, "Invalid ODOL animation count");
    let mut raw_anims: Vec<(u32, String, String, f32, f32, f32, f32, AnimKind)> = Vec::with_capacity(anim_count);
    for _ in 0..anim_count {
        let anim_type = r.u32()?;
        let name = r.cstring()?;
        let source = r.cstring()?;
        let min_phase = r.f32()?;
        let max_phase = r.f32()?;
        let min_value = r.f32()?;
        let max_value = r.f32()?;
        let _source_address = r.u32()?;
        let kind = match anim_type {
            0..=3 => {
                let angle0 = r.f32()?;
                let angle1 = r.f32()?;
                AnimKind::Rotation { angle0, angle1 }
            }
            4..=7 => {
                let offset0 = r.f32()?;
                let offset1 = r.f32()?;
                AnimKind::Translation { offset0, offset1 }
            }
            8 => {
                let axis_pos = [r.f32()?, r.f32()?, r.f32()?];
                let axis_dir = [r.f32()?, r.f32()?, r.f32()?];
                let angle = r.f32()?;
                let axis_offset = r.f32()?;
                AnimKind::Direct { axis_pos, axis_dir, angle, axis_offset }
            }
            9 => {
                let hide_value = r.f32()?;
                let unhide_value = r.f32()?;
                AnimKind::Hide { hide_value, unhide_value }
            }
            _ => bail!("Unknown ODOL animation type {anim_type}"),
        };
        raw_anims.push((anim_type, name, source, min_phase, max_phase, min_value, max_value, kind));
    }
    // Bones2Anims: n_lods entries
    let lods_b2a = r.count()?;
    ensure!(lods_b2a == n_lods, "ODOL Bones2Anims LOD count mismatch");
    for _ in 0..lods_b2a {
        let nb = r.count()?;
        for _ in 0..nb {
            let na = r.count()?;
            r.skip(na * 4)?;
        }
    }
    // Anims2Bones: for each LOD, for each anim -> bone_idx + optional axis (pos, dir).
    // Capture the first valid (bone_idx >= 0) mapping across LODs (typically LOD 0).
    let mut anim_axes: Vec<Option<(usize, [f32; 3], [f32; 3])>> = vec![None; anim_count];
    for _ in 0..n_lods {
        for (ai, raw) in raw_anims.iter().enumerate() {
            let bone_idx = r.i32()?;
            if bone_idx >= 0 && raw.0 != 8 && raw.0 != 9 {
                let axis_pos = [r.f32()?, r.f32()?, r.f32()?];
                let axis_dir = [r.f32()?, r.f32()?, r.f32()?];
                if anim_axes[ai].is_none() {
                    anim_axes[ai] = Some((bone_idx as usize, axis_pos, axis_dir));
                }
            } else if bone_idx >= 0 && anim_axes[ai].is_none() {
                let (pos, dir) = match raw.7 {
                    AnimKind::Direct { axis_pos, axis_dir, .. } => (axis_pos, axis_dir),
                    _ => ([0.0; 3], [0.0, 1.0, 0.0]),
                };
                anim_axes[ai] = Some((bone_idx as usize, pos, dir));
            }
        }
    }
    let mut animations = Vec::with_capacity(anim_count);
    for (ai, (_, name, source, min_phase, max_phase, min_value, max_value, kind)) in raw_anims.into_iter().enumerate() {
        let (bone, axis_pos, axis_dir) = match anim_axes[ai] {
            Some((bi, pos, dir)) => (
                bones.get(bi).map(|(n, _)| n.clone()).unwrap_or_default(),
                pos,
                dir,
            ),
            None => (String::new(), [0.0; 3], [0.0, 1.0, 0.0]),
        };
        animations.push(AnimClass {
            name,
            source,
            min_phase,
            max_phase,
            min_value,
            max_value,
            kind,
            bone,
            axis_pos,
            axis_dir,
        });
    }
    Ok(ModelAnimations { skeleton_name, bones, animations })
}

/// The LODs whose resolution `want` accepts, read from an ODOL file.
pub fn read(b: &[u8], want: impl Fn(usize, f32) -> bool) -> Result<Vec<Lod>> {
    let (_, table) = lod_table(b)?;
    let mut lods = Vec::new();
    for (i, &(resolution, start, end)) in table.iter().enumerate() {
        if want(i, resolution) {
            let lod = read_lod(&b[..end], start, resolution)
                .with_context(|| format!("ODOL model LOD {resolution}"))?;
            lods.push(lod);
        }
    }
    Ok(lods)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounding_center_parses_header_and_rejects_non_odol() {
        assert_eq!(bounding_center(b"MLOD"), None);
        assert_eq!(bounding_center(b"ODOL"), None);
        // Synthetic ODOL header with 1 LOD (n = 1) and bounding centre at (1.5, 0.0, 12.5).
        let mut buf = vec![0u8; 12 + 4 + 96 + 12];
        buf[..4].copy_from_slice(b"ODOL");
        buf[8..12].copy_from_slice(&1u32.to_le_bytes());
        let at = 12 + 4 + 96;
        buf[at..at + 4].copy_from_slice(&1.5f32.to_le_bytes());
        buf[at + 4..at + 8].copy_from_slice(&0.0f32.to_le_bytes());
        buf[at + 8..at + 12].copy_from_slice(&12.5f32.to_le_bytes());
        assert_eq!(bounding_center(&buf), Some([1.5, 0.0, 12.5]));
    }

    #[test]
    fn colour_map_is_found_by_suffix() {
        let m = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(diffuse_stage(&m(&["a_nohq.paa", "b_co.paa", "c_smdi.paa"])), Some("b_co.paa".into()));
        assert_eq!(diffuse_stage(&m(&["a_nohq.paa", "b_mc.paa"])), Some("b_mc.paa".into()));
        assert_eq!(diffuse_stage(&m(&["a_nohq.paa", "#(argb,8,8,3)color(1,1,1,1,co)"])), None);
        // Environment maps (`env_*_co.paa`) must not be picked as diffuse colour.
        assert_eq!(
            diffuse_stage(&m(&["#(argb,8,8,3)color(0.89,0.9,0.9,1,co)", "dz\\data\\data\\env_land_co.paa", "dz\\surfaces_sakhal\\data\\objects\\sakhal_snow_co.paa"])),
            Some("dz\\surfaces_sakhal\\data\\objects\\sakhal_snow_co.paa".into())
        );
        assert_eq!(diffuse_stage(&m(&["#(argb,8,8,3)color(0.89,0.9,0.9,1,co)", "dz\\data\\data\\env_land_co.paa"])), None);
    }
    #[test]
    fn lzo_literals_matches_and_end_marker() {
        // "abcabcabcabc": literal run "abc", then a 9-byte match at distance 3, end marker.
        let stream = [17 + 3, b'a', b'b', b'c', 32 | 7, (2 << 2) as u8, 0, 17, 0, 0];
        let (out, used) = lzo1x_decompress(&stream, 12).unwrap();
        assert_eq!(out, b"abcabcabcabc");
        assert_eq!(used, stream.len());
        assert!(lzo1x_decompress(&stream, 11).is_err());
    }

    /// Real DayZ models when the P: drive is mounted; skipped otherwise.
    #[test]
    fn reads_track_memory_points_and_vertices_from_dayz_odol() {
        let path = std::path::Path::new("P:/dz/structures/rail/Tracks/Rail_Track_25.p3d");
        let Ok(bytes) = std::fs::read(path) else { return };
        let lods = read(&bytes, |i, r| i == 0 || r == MEMORY).unwrap();
        assert_eq!(lods.len(), 2);
        assert!(lods[0].vertices.len() > 1000);
        let memory = &lods[1];
        let (a, b) = (memory.point("map1").unwrap(), memory.point("map2").unwrap());
        assert!((a[2] - 12.497).abs() < 0.01 && (b[2] + 12.4825).abs() < 0.01, "{a:?} {b:?}");
    }

    #[test]
    fn reads_building_doors_and_character_weights_from_dayz_odol() {
        // 1. Building doors (single & multi-door)
        let bus = std::path::Path::new("P:/DZ/structures/Residential/Bus/BusStation_building.p3d");
        if let Ok(bytes) = std::fs::read(bus) {
            let anims = read_animations(&bytes).unwrap();
            assert_eq!(anims.skeleton_name, "Skeleton1Doors");
            assert_eq!(anims.animations.len(), 1);
            let d = &anims.animations[0];
            assert!(d.bone.eq_ignore_ascii_case("doors1"));
            match d.kind {
                AnimKind::Rotation { angle0, angle1 } => {
                    assert!(angle0.abs() < 1e-4);
                    assert!((angle1 + 1.6406).abs() < 0.02, "angle1={angle1}");
                }
                other => panic!("expected Rotation, got {other:?}"),
            }
            assert!((d.axis_dir[1] - 1.0).abs() < 0.01, "axis_dir={:?}", d.axis_dir);
        }
        let house = std::path::Path::new("P:/DZ/structures/Residential/Houses/House_1W01.p3d");
        if let Ok(bytes) = std::fs::read(house) {
            let anims = read_animations(&bytes).unwrap();
            assert_eq!(anims.animations.len(), 3);
            let lods = read(&bytes, |i, r| i == 0 || r == GEOMETRY || r == ROADWAY || r == MEMORY).unwrap();
            assert!(lods.iter().any(|l| l.resolution == GEOMETRY));
            assert!(lods.iter().any(|l| l.resolution == ROADWAY));
            assert!(lods.iter().any(|l| l.resolution == MEMORY));
            let bones: Vec<String> = anims.animations.iter().map(|a| a.bone.clone()).collect();
            let split = crate::model3d::load_split_door_meshes(house, std::path::Path::new("P:/"), 256, 0, &bones).unwrap();
            let body = split.body.expect("house body mesh");
            assert!(body.triangles() > 500, "house body tris={}", body.triangles());
            assert_eq!(split.leaves.len(), 3, "expected 3 door leaves");
            for (b, lm) in &split.leaves {
                assert!(lm.triangles() >= 6, "door leaf {b} tris={}", lm.triangles());
            }
        }
        // 2. Character clothing ODOL skinning weights (`VertexBoneRef`)
        let jacket = std::path::Path::new("P:/DZ/characters/tops/BDU_Jacket_m.p3d");
        if let Ok(bytes) = std::fs::read(jacket) {
            let anims = read_animations(&bytes).unwrap();
            let lods = read(&bytes, |i, _| i == 0).unwrap();
            let lod = &lods[0];
            assert_eq!(lod.vertex_bones.len(), lod.vertices.len(), "expected VertexBoneRef on skinned jacket");
            let nonzero = lod.vertex_bones.iter().filter(|b| b.iter().any(|&(_, w)| w > 0)).count();
            assert_eq!(nonzero, lod.vertices.len(), "every jacket vertex should have bone weights");
            // Verify mapped skeleton bone names match real character bones
            let first_bone = lod.vertex_bones[0][0].0 as usize;
            assert!(first_bone < anims.bones.len(), "bone idx {first_bone} out of range {}", anims.bones.len());
        }
    }
}
