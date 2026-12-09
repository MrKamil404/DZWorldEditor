//! P3D models in the MLOD form Object Builder saves, before binarising: read and written
//! whole ([`Model`]), and the proxies of a model. This is the one MLOD reader and writer of the
//! workspace: road parts, model previews, bounds and generated models all go through it.
//!
//! The file is `MLOD`, a version (257), the number of LODs, then each LOD: `P3DM`, a header
//! (size 28, version 0x100, points, normals, faces, flags), the points (x, y, z, flags), the
//! normals, the faces (vertex count, four vertices of point, normal, u, v, then flags,
//! texture and material), then tags after `TAGG` until `#EndOfFile#`, and the LOD's
//! resolution. A tag is a byte (1), a name and the length of its data. `#Property#` holds two
//! 64 byte texts (name, value); a named selection holds one weight byte per point then one
//! per face; `#UVSet#` holds the stage and every face vertex's u and v.
//!
//! Point flag 1 is "on surface": the game lays such points on the terrain, which is how road
//! parts follow it. Vanilla models store normals pointing down for faces that face up.
//!
//! In MLOD a proxy is a named selection `proxy:<path>.<number>` holding one triangle with a right
//! angle. Binarising turns it into a matrix: the right-angle corner is where the proxy goes, the
//! longer side points up, the shorter one forward, and right is up × forward. The triangle's
//! size does not count.

/// Proxies of the most detailed visual LOD, in the coordinates of the model as saved (not less
/// its centre, as in ODOL): the model path, and the axes right, up, forward then the position.
pub fn visual_proxies(b: &[u8]) -> Result<Vec<(String, [f32; 12])>, String> {
    let model = Model::read(b)?;
    let Some(lod) = model.lods.iter().filter(|l| l.is_visual()).min_by(|a, b| a.resolution.total_cmp(&b.resolution)) else { return Ok(Vec::new()) };
    let mut found = Vec::new();
    for (name, data) in lod.selections() {
        let Some(path) = name.get(..6).filter(|p| p.eq_ignore_ascii_case("proxy:")).map(|_| &name[6..]) else { continue };
        // The selection weights: one byte per point, then one per face.
        let (nv, nf) = (lod.points.len(), lod.faces.len());
        let face = (0..nf).find(|&i| data.get(nv + i).is_some_and(|w| *w != 0)).map(|i| &lod.faces[i]);
        let corners: Vec<usize> = match face {
            Some(f) if f.count >= 3 => f.vertices[..3].iter().map(|v| v.point as usize).collect(),
            _ => (0..nv).filter(|&i| data.get(i).is_some_and(|w| *w != 0)).take(3).collect(),
        };
        let Some(tri) = corners.iter().map(|&i| lod.points.get(i).map(|p| p.0)).collect::<Option<Vec<[f32; 3]>>>().filter(|t| t.len() == 3) else { continue };
        if let Some(m) = matrix(&tri) {
            found.push((model_of(path), m));
        }
    }
    Ok(found)
}

/// LOD resolutions with a special meaning.
pub const LOD_GEOMETRY: f32 = 1e13;
pub const LOD_MEMORY: f32 = 1e15;
pub const LOD_ROADWAY: f32 = 3e15;
pub const LOD_VIEW: f32 = 6e15;
pub const LOD_FIRE: f32 = 7e15;

/// Point flag: the game lays the point on the terrain.
pub const POINT_ON_SURFACE: u32 = 1;

/// One vertex of a face: the point, its normal, and its texture coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Vertex {
    pub point: u32,
    pub normal: u32,
    pub uv: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Face {
    /// Three or four vertices; the unused fourth is kept as read.
    pub count: u32,
    pub vertices: [Vertex; 4],
    pub flags: u32,
    pub texture: String,
    pub material: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Lod {
    pub resolution: f32,
    /// x, y, z and flags.
    pub points: Vec<([f32; 3], u32)>,
    pub normals: Vec<[f32; 3]>,
    pub faces: Vec<Face>,
    pub flags: u32,
    /// Name and data of each tag, in order, without `#EndOfFile#`.
    pub tags: Vec<(String, Vec<u8>)>,
}

/// A triangle for [`Lod::add_mesh`]: its points, and the outward normal and texture
/// coordinates of each corner.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Triangle {
    pub points: [u32; 3],
    pub normals: [[f32; 3]; 3],
    pub uv: [[f32; 2]; 3],
}

/// A whole MLOD model.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Model {
    pub lods: Vec<Lod>,
}

impl Model {
    pub fn read(b: &[u8]) -> Result<Model, String> {
        let mut r = Reader { b, p: 0 };
        if r.bytes(4)? != b"MLOD" {
            return Err("Not an MLOD model".into());
        }
        r.u32()?;
        let count = r.u32()?;
        if count > 1000 {
            return Err("Too many LODs in the MLOD model".into());
        }
        let mut lods = Vec::with_capacity(count as usize);
        for _ in 0..count {
            if r.bytes(4)? != b"P3DM" {
                return Err("Unsupported LOD in the MLOD model".into());
            }
            r.bytes(8)?;
            let (nv, nn, nf) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
            let flags = r.u32()?;
            if nv > 4_000_000 || nn > 4_000_000 || nf > 4_000_000 {
                return Err("The MLOD model is too large".into());
            }
            let mut lod = Lod {
                points: Vec::with_capacity(nv),
                normals: Vec::with_capacity(nn),
                faces: Vec::with_capacity(nf),
                flags,
                ..Default::default()
            };
            for _ in 0..nv {
                lod.points.push(([r.f32()?, r.f32()?, r.f32()?], r.u32()?));
            }
            for _ in 0..nn {
                lod.normals.push([r.f32()?, r.f32()?, r.f32()?]);
            }
            for _ in 0..nf {
                let count = r.u32()?;
                if !(3..=4).contains(&count) {
                    return Err("A face of the MLOD model has neither three nor four corners".into());
                }
                let mut vertices = [Vertex::default(); 4];
                for v in &mut vertices {
                    *v = Vertex { point: r.u32()?, normal: r.u32()?, uv: [r.f32()?, r.f32()?] };
                }
                if vertices[..count as usize].iter().any(|v| v.point as usize >= nv) {
                    return Err("A face of the MLOD model names a point it does not have".into());
                }
                lod.faces.push(Face { count, vertices, flags: r.u32()?, texture: r.string()?, material: r.string()? });
            }
            if r.bytes(4)? != b"TAGG" {
                return Err("No tags in the MLOD model".into());
            }
            loop {
                r.bytes(1)?;
                let name = r.string()?;
                let len = r.u32()? as usize;
                let data = r.bytes(len)?;
                if name == "#EndOfFile#" {
                    break;
                }
                lod.tags.push((name, data.to_vec()));
            }
            lod.resolution = r.f32()?;
            lods.push(lod);
        }
        Ok(Model { lods })
    }

    pub fn write(&self) -> Vec<u8> {
        let est: usize = 12
            + self.lods.iter().map(|l| {
                36 + l.points.len() * 16
                    + l.normals.len() * 12
                    + l.faces.len() * 88
                    + l.tags.iter().map(|(n, d)| n.len() + d.len() + 8).sum::<usize>()
                    + 24
            }).sum::<usize>();
        let mut b = Vec::with_capacity(est);
        b.extend_from_slice(b"MLOD");
        b.extend(257u32.to_le_bytes());
        b.extend((self.lods.len() as u32).to_le_bytes());
        for l in &self.lods {
            b.extend(b"P3DM");
            for v in [28, 0x100, l.points.len() as u32, l.normals.len() as u32, l.faces.len() as u32, l.flags] {
                b.extend(v.to_le_bytes());
            }
            for (p, f) in &l.points {
                p.iter().for_each(|c| b.extend(c.to_le_bytes()));
                b.extend(f.to_le_bytes());
            }
            for n in &l.normals {
                n.iter().for_each(|c| b.extend(c.to_le_bytes()));
            }
            for f in &l.faces {
                b.extend(f.count.to_le_bytes());
                for v in &f.vertices {
                    b.extend(v.point.to_le_bytes());
                    b.extend(v.normal.to_le_bytes());
                    b.extend(v.uv[0].to_le_bytes());
                    b.extend(v.uv[1].to_le_bytes());
                }
                b.extend(f.flags.to_le_bytes());
                for s in [&f.texture, &f.material] {
                    b.extend(s.as_bytes());
                    b.push(0);
                }
            }
            b.extend(b"TAGG");
            for (name, data) in l.tags.iter().map(|(n, d)| (n.as_str(), d.as_slice())).chain([("#EndOfFile#", &[][..])]) {
                b.push(1);
                b.extend(name.as_bytes());
                b.push(0);
                b.extend((data.len() as u32).to_le_bytes());
                b.extend(data);
            }
            b.extend(l.resolution.to_le_bytes());
        }
        b
    }

    /// The value of a named property in any LOD.
    pub fn property(&self, name: &str) -> Option<String> {
        self.lods.iter().find_map(|l| l.property(name))
    }

    pub fn lod(&self, resolution: f32) -> Option<&Lod> {
        self.lods.iter().find(|l| l.resolution == resolution)
    }

    /// The most detailed visual LOD with faces: the one the game draws up close.
    pub fn visual(&self) -> Option<&Lod> {
        self.lods.iter().filter(|l| l.is_visual() && !l.faces.is_empty()).min_by(|a, b| a.resolution.total_cmp(&b.resolution))
    }

    /// Box around the points of every LOD.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        self.lods.iter().filter_map(Lod::bounds).reduce(|(a, b), (c, d)| (std::array::from_fn(|k| a[k].min(c[k])), std::array::from_fn(|k| b[k].max(d[k]))))
    }

    /// Whether `b` is an MLOD file, before it is read.
    pub fn is_mlod(b: &[u8]) -> bool {
        b.starts_with(b"MLOD")
    }
}

impl Face {
    /// The vertices the face uses: three or four.
    pub fn corners(&self) -> &[Vertex] {
        &self.vertices[..self.count.clamp(3, 4) as usize]
    }
}

impl Lod {
    pub fn new(resolution: f32) -> Self {
        Lod { resolution, ..Default::default() }
    }

    /// A LOD the game draws (resolution LODs are numbered below 1000); the others are
    /// geometry, memory, roadway, shadows and so on.
    pub fn is_visual(&self) -> bool {
        self.resolution < 1000.0
    }

    /// Box around the points.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (p, _) in &self.points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (!self.points.is_empty()).then_some((lo, hi))
    }

    /// Named selections: tags whose name does not start with `#` and whose data has one
    /// weight per point and per face.
    pub fn selections(&self) -> impl Iterator<Item = (&str, &[u8])> {
        let len = self.points.len() + self.faces.len();
        self.tags.iter().filter(move |(n, d)| !n.starts_with('#') && d.len() == len).map(|(n, d)| (n.as_str(), d.as_slice()))
    }

    /// The middle of the points of each named selection that has any, by its name.
    pub fn selection_centres(&self) -> Vec<(&str, [f32; 3])> {
        self.selections()
            .filter_map(|(name, data)| {
                let chosen: Vec<[f32; 3]> = self.points.iter().zip(data).filter(|(_, w)| **w != 0).map(|(p, _)| p.0).collect();
                let n = chosen.len() as f32;
                (n > 0.0).then(|| (name, chosen.iter().fold([0.0; 3], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n])))
            })
            .collect()
    }

    /// Adds triangles that share their points: `uv` per point, faces as three point indices
    /// counter-clockwise seen from above (x east, z north). Points get `flags`; every face the
    /// same texture and material. Normals point down, as the game's own road parts have them.
    pub fn add_triangles(&mut self, points: &[[f32; 3]], uv: &[[f32; 2]], triangles: &[[u32; 3]], flags: u32, texture: &str, material: &str) {
        let base = self.points.len() as u32;
        let normal_base = self.normals.len() as u32;
        self.points.extend(points.iter().map(|p| (*p, flags)));
        self.normals.extend(points.iter().map(|_| [0.0, -1.0, 0.0]));
        for t in triangles {
            let mut vertices = [Vertex::default(); 4];
            for (k, &i) in t.iter().enumerate() {
                vertices[k] = Vertex { point: base + i, normal: normal_base + i, uv: uv[i as usize] };
            }
            self.faces.push(Face { count: 3, vertices, flags: 0, texture: texture.into(), material: material.into() });
        }
    }

    /// Adds triangles of `points`, each with the outward normal and texture coordinates of its
    /// corners, all with the same texture and material. The corners must go round so that
    /// `(b - a) × (c - a)` points inwards (anticlockwise seen from outside in the left-handed
    /// space of models); the normals are stored inwards, as the game's own models have them.
    pub fn add_mesh(&mut self, points: &[[f32; 3]], triangles: &[Triangle], texture: &str, material: &str) {
        let base = self.points.len() as u32;
        self.points.extend(points.iter().map(|p| (*p, 0)));
        let mut normals: std::collections::HashMap<[u32; 3], u32> = std::collections::HashMap::new();
        for t in triangles {
            let mut vertices = [Vertex::default(); 4];
            for k in 0..3 {
                let n = t.normals[k].map(|c| -c);
                let key = n.map(f32::to_bits);
                let normal = *normals.entry(key).or_insert_with(|| {
                    self.normals.push(n);
                    self.normals.len() as u32 - 1
                });
                vertices[k] = Vertex { point: base + t.points[k], normal, uv: t.uv[k] };
            }
            self.faces.push(Face { count: 3, vertices, flags: 0, texture: texture.into(), material: material.into() });
        }
    }

    /// Adds points with no faces or normals, as a memory LOD has them.
    pub fn add_points(&mut self, points: &[[f32; 3]], flags: u32) {
        self.points.extend(points.iter().map(|p| (*p, flags)));
    }

    pub fn set_property(&mut self, name: &str, value: &str) {
        let mut data = vec![0u8; 128];
        data[..name.len().min(63)].copy_from_slice(&name.as_bytes()[..name.len().min(63)]);
        data[64..64 + value.len().min(63)].copy_from_slice(&value.as_bytes()[..value.len().min(63)]);
        self.tags.push(("#Property#".into(), data));
    }

    pub fn property(&self, name: &str) -> Option<String> {
        self.tags.iter().filter(|(n, d)| n == "#Property#" && d.len() >= 128).find_map(|(_, d)| {
            let text = |s: &[u8]| String::from_utf8_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]).into_owned();
            text(&d[..64]).eq_ignore_ascii_case(name).then(|| text(&d[64..128]))
        })
    }

    /// A named selection of the given points (and no faces).
    pub fn add_selection(&mut self, name: &str, points: &[u32]) {
        let mut data = vec![0u8; self.points.len() + self.faces.len()];
        for &p in points {
            if let Some(w) = data.get_mut(p as usize) {
                *w = 1;
            }
        }
        self.tags.push((name.into(), data));
    }

    /// A selection `ComponentNN` for each closed part of a geometry LOD: faces that share
    /// points belong to one part.
    pub fn add_components(&mut self) {
        // Each point's part, by the lowest point it is joined to.
        let mut part: Vec<u32> = (0..self.points.len() as u32).collect();
        fn root(part: &mut [u32], mut i: u32) -> u32 {
            while part[i as usize] != i {
                part[i as usize] = part[part[i as usize] as usize];
                i = part[i as usize];
            }
            i
        }
        for f in &self.faces {
            let a = root(&mut part, f.vertices[0].point);
            for v in &f.vertices[1..f.count.min(4) as usize] {
                let b = root(&mut part, v.point);
                let (lo, hi) = (a.min(b), a.max(b));
                part[hi as usize] = root(&mut part, lo);
            }
        }
        let of: Vec<u32> = (0..self.points.len() as u32).map(|i| root(&mut part, i)).collect();
        let mut names: Vec<u32> = of.clone();
        names.sort_unstable();
        names.dedup();
        for (k, name) in names.iter().enumerate() {
            let mut data: Vec<u8> = of.iter().map(|p| (p == name) as u8).collect();
            data.extend(self.faces.iter().map(|f| (of[f.vertices[0].point as usize] == *name) as u8));
            self.tags.push((format!("Component{:02}", k + 1), data));
        }
    }

    /// The `#Mass#` tag: `total` kilograms spread over the points.
    pub fn add_mass(&mut self, total: f32) {
        let each = total / self.points.len().max(1) as f32;
        self.tags.push(("#Mass#".into(), self.points.iter().flat_map(|_| each.to_le_bytes()).collect()));
    }

    /// A tag with no data, such as `#Mass#` on an empty geometry LOD.
    pub fn add_empty_tag(&mut self, name: &str) {
        self.tags.push((name.into(), Vec::new()));
    }

    /// The `#UVSet#` tag of stage 0 from the faces' texture coordinates; added last, as
    /// Object Builder writes it. Each face's coordinates are first moved by whole repeats of the
    /// texture to near 0: binarising keeps them in 16 bits over the range they take in the whole
    /// model, and one face far off would smear the textures of all the others.
    pub fn add_uv_set(&mut self) {
        for f in &mut self.faces {
            let vertices = &mut f.vertices[..f.count.min(4) as usize];
            for k in 0..2 {
                let whole = vertices.iter().map(|v| v.uv[k]).fold(f32::MAX, f32::min).floor();
                vertices.iter_mut().for_each(|v| v.uv[k] -= whole);
            }
        }
        let mut data = Vec::with_capacity(4 + self.faces.len() * 32);
        data.extend_from_slice(&0u32.to_le_bytes());
        for f in &self.faces {
            for v in &f.vertices[..f.count.min(4) as usize] {
                data.extend(v.uv[0].to_le_bytes());
                data.extend(v.uv[1].to_le_bytes());
            }
        }
        self.tags.push(("#UVSet#".into(), data));
    }

    /// The points of a named selection.
    pub fn selection(&self, name: &str) -> Vec<u32> {
        self.tags.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map_or(Vec::new(), |(_, d)| (0..self.points.len()).filter(|&i| d.get(i).is_some_and(|w| *w != 0)).map(|i| i as u32).collect())
    }
}

/// `\dz\...\desk.001` names the model `\dz\...\desk`.
fn model_of(path: &str) -> String {
    match path.rsplit_once('.') {
        Some((model, n)) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) => model.to_string(),
        _ => path.to_string(),
    }
}

/// The matrix of a proxy triangle: right, up, forward and the position of its right angle.
fn matrix(t: &[[f32; 3]]) -> Option<[f32; 12]> {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    // The corner opposite the longest side.
    let side = |i: usize| len(sub(t[(i + 1) % 3], t[(i + 2) % 3]));
    let o = (0..3).max_by(|&a, &b| side(a).total_cmp(&side(b)))?;
    let (a, b) = (sub(t[(o + 1) % 3], t[o]), sub(t[(o + 2) % 3], t[o]));
    let (up, fwd) = if len(a) >= len(b) { (a, b) } else { (b, a) };
    let (lu, lf) = (len(up), len(fwd));
    if lu < 1e-6 || lf < 1e-6 {
        return None;
    }
    let up = [up[0] / lu, up[1] / lu, up[2] / lu];
    let fwd = [fwd[0] / lf, fwd[1] / lf, fwd[2] / lf];
    let right = [up[1] * fwd[2] - up[2] * fwd[1], up[2] * fwd[0] - up[0] * fwd[2], up[0] * fwd[1] - up[1] * fwd[0]];
    let p = t[o];
    Some([right[0], right[1], right[2], up[0], up[1], up[2], fwd[0], fwd[1], fwd[2], p[0], p[1], p[2]])
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self.b.get(self.p..self.p + n).ok_or("The MLOD model ends too early")?;
        self.p += n;
        Ok(s)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String, String> {
        let rest = self.b.get(self.p..).ok_or("The MLOD model ends too early")?;
        let n = rest.iter().position(|&c| c == 0).ok_or("An unended name in the MLOD model")?;
        self.p += n + 1;
        Ok(String::from_utf8_lossy(&rest[..n]).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    /// Binarising spreads 16 bits over all texture coordinates of a model: none may be far off.
    #[test]
    fn texture_coordinates_are_kept_near_zero() {
        let mut l = Lod::new(0.0);
        l.add_triangles(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], &[[-40.5, 900.25], [-39.5, 900.25], [-40.5, 901.0]], &[[0, 1, 2]], 0, "t", "");
        l.add_uv_set();
        let uv: Vec<[f32; 2]> = l.faces[0].vertices[..3].iter().map(|v| v.uv).collect();
        assert!(uv.iter().flatten().all(|x| (0.0..2.0).contains(x)), "{uv:?}");
        // The face keeps its size on the texture.
        let spread = |k: usize| uv.iter().map(|v| v[k]).fold(f32::MIN, f32::max) - uv.iter().map(|v| v[k]).fold(f32::MAX, f32::min);
        assert!((spread(0) - 1.0).abs() < 1e-3 && (spread(1) - 0.75).abs() < 1e-3);
    }

    #[test]
    fn triangles_turn_into_the_matrices_binarising_makes() {
        // Proxies of one building as Object Builder saved them, and as the binarised model has
        // them (less its centre 0.4514, 2.8068, 1.1893).
        let desk = matrix(&[[7.413648, 0.7045008, 0.96827954], [7.413648, 2.7045007, 0.96827954], [6.413648, 0.7045008, 0.96827954]]).unwrap();
        assert!(close(&desk[..9], &[0.0, 0.0, 1.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0]), "{desk:?}");
        assert!(close(&desk[9..], &[7.413648, 0.7045008, 0.96827954]));
        // A triangle drawn smaller and with its corners in another order.
        let table = matrix(&[[6.949223, 2.5392962, 2.5585294], [6.949223, 0.7254521, 2.5585294], [6.949223, 0.7254521, 3.3380277]]).unwrap();
        assert!(close(&table[..9], &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]), "{table:?}");
        assert!(close(&table[9..], &[6.949223, 0.7254521, 2.5585294]));
    }

    /// Real DayZ models when the P: drive is mounted; skipped otherwise.
    #[test]
    fn vanilla_models_are_written_back_byte_for_byte() {
        for f in ["P:/dz/structures/roads/parts/asf2_25.p3d", "P:/dz/structures/roads/parts/kr_t_asf2_asf2.p3d", "P:/dz/structures/roads/parts/asf2_10 100.p3d"] {
            let Ok(b) = std::fs::read(f) else { continue };
            let m = Model::read(&b).unwrap();
            assert_eq!(m.write(), b, "{f}");
        }
    }

    #[test]
    fn a_road_part_built_from_scratch_reads_back() {
        let pts = [[4.5, 0.0, 0.0], [4.5, 0.0, 25.0], [-4.5, 0.0, 25.0], [-4.5, 0.0, 0.0]];
        let uv = [[1.0, 3.0], [1.0, 0.0], [0.0, 0.0], [0.0, 3.0]];
        let tris = [[2, 3, 0], [2, 0, 1]];
        let mut visual = Lod::new(0.0);
        visual.add_triangles(&pts, &uv, &tris, POINT_ON_SURFACE, "a_ca.tga", "a.rvmat");
        visual.set_property("class", "road");
        visual.add_uv_set();
        let mut memory = Lod::new(LOD_MEMORY);
        memory.add_points(&pts, POINT_ON_SURFACE);
        memory.add_selection("LB", &[3]);
        memory.add_selection("PE", &[1]);
        let m = Model { lods: vec![visual, memory] };
        let back = Model::read(&m.write()).unwrap();
        assert_eq!(back, m);
        assert_eq!(back.property("class").as_deref(), Some("road"));
        assert_eq!(back.lods[1].selection("LB"), vec![3]);
        // Faces keep the order given, as the game's parts have them.
        let f = &back.lods[0].faces[0];
        assert_eq!([f.vertices[0].point, f.vertices[1].point, f.vertices[2].point], [2, 3, 0]);
        assert_eq!(f.vertices[1].uv, [0.0, 3.0]);
    }

    #[test]
    fn the_visual_lod_selections_and_bounds_are_found() {
        let pts = [[1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [1.0, 2.0, 4.0]];
        let mut far = Lod::new(2.0);
        far.add_triangles(&pts, &[[0.0; 2]; 3], &[[0, 1, 2]], 0, "", "");
        let mut near = Lod::new(1.0);
        near.add_triangles(&pts, &[[0.0; 2]; 3], &[[0, 1, 2]], 0, "", "");
        let mut geometry = Lod::new(LOD_GEOMETRY);
        geometry.add_triangles(&[[-5.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 9.0, 0.0]], &[[0.0; 2]; 3], &[[0, 1, 2]], 0, "", "");
        let mut memory = Lod::new(LOD_MEMORY);
        memory.add_points(&pts, 0);
        memory.add_selection("LB", &[0, 1]);
        // A tag of the format, as long as a selection would be, is not one.
        memory.tags.push(("#Special#".into(), vec![1; 3]));
        let m = Model { lods: vec![far, geometry, near, memory] };
        assert_eq!(m.visual().unwrap().resolution, 1.0);
        assert_eq!(m.bounds(), Some(([-5.0, 0.0, 0.0], [3.0, 9.0, 4.0])));
        let memory = m.lod(LOD_MEMORY).unwrap();
        assert_eq!(memory.selection_centres(), vec![("LB", [2.0, 0.0, 0.0])]);
        assert_eq!(m.lods[0].faces[0].corners().len(), 3);
    }

    #[test]
    fn broken_faces_are_refused() {
        let mut l = Lod::new(0.0);
        l.add_triangles(&[[0.0; 3]; 3], &[[0.0; 2]; 3], &[[0, 1, 2]], 0, "", "");
        let good = Model { lods: vec![l.clone()] };
        assert!(Model::read(&good.write()).is_ok());
        l.faces[0].vertices[2].point = 7;
        assert!(Model::read(&Model { lods: vec![l.clone()] }.write()).is_err());
        l.faces[0].vertices[2].point = 2;
        l.faces[0].count = 5;
        assert!(Model::read(&Model { lods: vec![l] }.write()).is_err());
    }

    #[test]
    fn proxy_names_lose_their_number() {
        assert_eq!(model_of("\\DZ\\structures\\furniture\\beds\\postel_panelak1.001"), "\\DZ\\structures\\furniture\\beds\\postel_panelak1");
        assert_eq!(model_of("\\a\\b.p3d"), "\\a\\b.p3d");
    }
}
