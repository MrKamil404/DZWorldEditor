//! Placement data of P3D models: bounding box and the bounding centre WRP positions use.
//!
//! The `placement` named property of a model tells the game how to fit it to the terrain. With
//! `slopelandcontact` the game stands the model on the points of its LandContact LOD: their
//! place on the ground sets its height, and the height stored with the object does not count, so
//! such a model cannot be raised or sunk. About 200 vanilla models have it: most walls and
//! fences, rail tracks, sidewalks, castle parts, timber piles. For many of them BI ships a copy
//! without it, named `<model>_nolc.p3d` ("no land contact"), which keeps the height it is given.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The `placement` named property of a model: how the game fits it to the terrain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    None,
    Slope,
    SlopeX,
    SlopeZ,
    SlopeLandContact,
    LandContact,
    Vertical,
}

impl Placement {
    /// The game shears these models so they follow the ground.
    pub fn skews(self) -> bool {
        matches!(self, Self::Slope | Self::SlopeX | Self::SlopeZ | Self::SlopeLandContact)
    }

    pub fn find(file: &[u8]) -> Self {
        let Some(value) = named_property(file, b"placement") else { return Self::None };
        match value.as_slice() {
            b"slope" => Self::Slope,
            b"slopex" => Self::SlopeX,
            b"slopez" => Self::SlopeZ,
            b"slopelandcontact" => Self::SlopeLandContact,
            b"landcontact" => Self::LandContact,
            b"vertical" => Self::Vertical,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModelInfo {
    /// Offset of the mesh origin from the model's ground origin.
    pub center: [f32; 3],
    /// Box relative to the ground origin.
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// False when the file was missing or unreadable.
    pub known: bool,
    pub placement: Placement,
    /// (x, z) of up to three points of the LandContact LOD, measured like `min` and `max`.
    pub contact: [[f32; 2]; 3],
    pub contact_count: u8,
    /// Height of those points above the ground origin.
    pub contact_y: f32,
    /// Flat `class=road` model that DayZ conforms to the terrain surface.
    pub on_surface_road: bool,
}

impl ModelInfo {
    pub fn footprint(&self) -> (f32, f32) {
        (((self.max[0] - self.min[0]) * 0.5).max(0.25), ((self.max[2] - self.min[2]) * 0.5).max(0.25))
    }
    /// Height over the ground origin of what the model stands on: its land contact, or the
    /// bottom of its box.
    pub fn bottom(&self) -> f32 {
        if self.contact_count > 0 { self.contact_y } else { self.min[1] }
    }
}

fn f(b: &[u8], p: usize) -> Option<f32> {
    Some(f32::from_le_bytes(b.get(p..p + 4)?.try_into().ok()?))
}

/// Reads the fields of an ODOL header. `b` needs only the start of the file.
pub fn parse_odol_header(b: &[u8]) -> Option<ModelInfo> {
    if !b.starts_with(b"ODOL") {
        return None;
    }
    let n = u32::from_le_bytes(b.get(8..12)?.try_into().ok()?) as usize;
    if !(1..=64).contains(&n) {
        return None;
    }
    // After the resolution table: 84 bytes of model info, then the visual box and centre.
    let center_at = 12 + n * 4 + 96;
    let center = [f(b, center_at)?, f(b, center_at + 4)?, f(b, center_at + 8)?];
    let mn = [f(b, center_at - 24)?, f(b, center_at - 20)?, f(b, center_at - 16)?];
    let mx = [f(b, center_at - 12)?, f(b, center_at - 8)?, f(b, center_at - 4)?];
    let sane = |v: f32| v.is_finite() && v.abs() < 20000.0;
    if !center.iter().chain(&mn).chain(&mx).copied().all(sane) || mn[1] > mx[1] {
        return None;
    }
    Some(ModelInfo {
        center,
        min: [mn[0] + center[0], mn[1] + center[1], mn[2] + center[2]],
        max: [mx[0] + center[0], mx[1] + center[1], mx[2] + center[2]],
        known: true,
        ..Default::default()
    })
}

fn from_mesh(vertices: impl Iterator<Item = [f32; 3]>) -> Option<ModelInfo> {
    let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut any = false;
    for v in vertices {
        any = true;
        for c in 0..3 {
            mn[c] = mn[c].min(v[c]);
            mx[c] = mx[c].max(v[c]);
        }
    }
    any.then_some(ModelInfo { center: [0.0; 3], min: mn, max: mx, known: true, ..Default::default() })
}

/// Vertices of the first LOD of an MLOD file.
fn parse_mlod(b: &[u8]) -> Option<ModelInfo> {
    if !forest_core::mlod::Model::is_mlod(b) {
        return None;
    }
    let model = forest_core::mlod::Model::read(b).ok()?;
    let mut info = from_mesh(model.lods.first()?.points.iter().map(|p| p.0))?;
    // The centre the game will use once the model is binarised: none with `autocenter=0`,
    // otherwise the middle of the box around all LODs.
    let (mn, mx) = model.bounds().unwrap_or((info.min, info.max));
    let fixed = model.property("autocenter").is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("false"));
    info.center = if fixed { [0.0; 3] } else { [(mn[0] + mx[0]) * 0.5, (mn[1] + mx[1]) * 0.5, (mn[2] + mx[2]) * 0.5] };
    Some(info)
}

/// The box of a model as far as it can be seen: the one in the file of a building reaches up to
/// seven metres past its walls.
pub fn shown_box(db: &ModelDb, key: &str) -> ModelInfo {
    let mut info = db.get(key);
    let size = [0, 1, 2].map(|k| info.max[k] - info.min[k]);
    if info.known && size[0].min(size[2]) > 3.0 && size[1] > 2.2 && !key.contains("sidewalk") && !crate::check::is_plant(key) {
        if let Some((min, max)) = db.visual_box(key) {
            for k in [0, 2] {
                (info.min[k], info.max[k]) = (info.min[k].max(min[k]), info.max[k].min(max[k]));
            }
        }
    }
    info
}

/// Value of a named property, in the bytes of an ODOL or MLOD file, where the name and value
/// are plain text whatever else is compressed.
fn named_property(file: &[u8], name: &[u8]) -> Option<Vec<u8>> {
    let key = [name, b"\0"].concat();
    let at = file.windows(key.len()).position(|w| w.eq_ignore_ascii_case(&key))?;
    // MLOD pads the name to 64 bytes; ODOL has the value right after it.
    let mut p = at + key.len();
    while p < file.len() && file[p] == 0 && p < at + 64 {
        p += 1;
    }
    Some(file[p..].iter().take(32).take_while(|c| **c != 0).map(u8::to_ascii_lowercase).collect())
}

pub fn read_file(path: &Path) -> Option<ModelInfo> {
    let file = std::fs::read(path).ok()?;
    let mut info = parse_odol_header(&file).or_else(|| parse_mlod(&file))?;
    info.placement = Placement::find(&file);
    let dy = info.max[1] - info.min[1];
    info.on_surface_road = dy <= 0.35 && named_property(&file, b"class").as_deref() == Some(b"road");
    read_land_contact(&file, &mut info);
    Some(info)
}

/// The LandContact LOD (resolution `2e15`), read from either binarised (ODOL) or source (MLOD) models.
fn read_land_contact(file: &[u8], info: &mut ModelInfo) {
    let (verts, c): (Vec<[f32; 3]>, [f32; 3]) = if file.starts_with(b"ODOL") {
        let Some(lod) = forest_core::odol::read(file, |_, r| (r / 1e15 - 2.0).abs() < 0.01).ok().and_then(|l| l.into_iter().next()) else { return };
        (lod.vertices, info.center)
    } else if file.starts_with(b"MLOD") {
        let Ok(model) = forest_core::mlod::Model::read(file) else { return };
        let Some(lod) = model.lods.iter().find(|l| (l.resolution / 1e15 - 2.0).abs() < 0.01) else { return };
        (lod.points.iter().map(|p| p.0).collect(), [0.0; 3])
    } else {
        return;
    };
    let Some(first) = verts.first().copied() else { return };
    info.contact_y = verts.iter().map(|v| v[1] + c[1]).sum::<f32>() / verts.len() as f32;
    let plan = |v: &[f32; 3]| [v[0] + c[0], v[2] + c[2]];
    let distance = |v: &&[f32; 3]| (v[0] - first[0]).powi(2) + (v[2] - first[2]).powi(2);
    let far = *verts.iter().max_by(|a, b| distance(a).total_cmp(&distance(b))).unwrap();
    let area = |v: &&[f32; 3]| ((far[0] - first[0]) * (v[2] - first[2]) - (far[2] - first[2]) * (v[0] - first[0])).abs();
    let side = *verts.iter().max_by(|a, b| area(a).total_cmp(&area(b))).unwrap();
    info.contact[0] = plan(&first);
    info.contact[1] = plan(&far);
    info.contact_count = if distance(&&far) > 1e-4 { 2 } else { 1 };
    if area(&&side) > 0.25 {
        info.contact[2] = plan(&side);
        info.contact_count = 3;
    }
}

/// True when the game stands the model on its LandContact points: their place on the ground
/// decides its height, and the height stored with the object does not count.
pub fn stands_on_contacts(info: &ModelInfo) -> bool {
    info.placement == Placement::SlopeLandContact && info.contact_count >= 2
}

/// Height correction of a tilted model with a `placement` property.
///
/// A level model of this kind is sheared until all its contact points lie on the ground. A
/// tilted one cannot bend, so the game stands it on the contact point that would otherwise be
/// highest over the ground and lets the rest go into it: the raised end of a barrier meets the
/// level barrier beside it, whichever end that is, and its other end sinks. Measured on a
/// built map, where this puts both such joints within centimetres of each other.
pub fn tilted_lift(o: &crate::objects::Obj, info: &ModelInfo, height: &crate::terrain::Heightmap) -> f32 {
    if !info.placement.skews() || info.contact_count == 0 || o.flags & crate::objects::FLAG_ABSOLUTE != 0 || (o.pitch.abs() <= 0.01 && o.roll.abs() <= 0.01) {
        return 0.0;
    }
    let m = crate::objects::rotation(o.yaw, o.pitch, o.roll, o.scale);
    // For each contact point: where the origin has to be for that point to lie on the ground.
    let seated = info.contact[..info.contact_count as usize].iter().map(|c| {
        let under = height.sample(o.x + m[0][0] * c[0] + m[2][0] * c[1], o.z + m[0][2] * c[0] + m[2][2] * c[1]);
        under - (m[0][1] * c[0] + m[1][1] * info.contact_y + m[2][1] * c[1])
    }).fold(f32::MAX, f32::min);
    let stored = height.sample(o.x, o.z) + o.elevation;
    if stands_on_contacts(info) {
        seated - stored
    } else {
        // Other placements keep their stored height unless a contact point would stick out.
        (seated + o.elevation - stored).min(0.0)
    }
}

/// How far over its stored height the game shows the origin of a model with a `placement`
/// property, whether sheared (level) or seated on a contact point (tilted).
pub fn shown_lift(o: &crate::objects::Obj, info: &ModelInfo, height: &crate::terrain::Heightmap) -> f32 {
    skew(o, info, height).map_or_else(|| tilted_lift(o, info, height), |s| s.lift)
}

/// How the game shears a model over the terrain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skew {
    /// World height gained per unit of the model's X and Z. Vertical edges stay vertical.
    pub along_x: f32,
    pub along_z: f32,
    /// Added to the height of the origin.
    pub lift: f32,
}

/// The shear of a model with a `placement` property, which the game applies to models left
/// level. A tilt stored on the object is kept as it is, as Terrain Builder and Buldozer do,
/// and objects at a fixed height stay as they are.
pub fn skew(o: &crate::objects::Obj, info: &ModelInfo, height: &crate::terrain::Heightmap) -> Option<Skew> {
    if !info.placement.skews() || o.flags & crate::objects::FLAG_ABSOLUTE != 0 || o.pitch.abs() > 0.01 || o.roll.abs() > 0.01 {
        return None;
    }
    let (s, c) = o.yaw.to_radians().sin_cos();
    let scale = o.scale;
    let ground = |x: f32, z: f32| height.sample(o.x + (c * x + s * z) * scale, o.z + (-s * x + c * z) * scale);
    let p = info.contact;
    let (ax, az, at_origin) = match info.contact_count {
        // Three points make a plane.
        3 => {
            let g = [ground(p[0][0], p[0][1]), ground(p[1][0], p[1][1]), ground(p[2][0], p[2][1])];
            let (ux, uz, vx, vz) = (p[1][0] - p[0][0], p[1][1] - p[0][1], p[2][0] - p[0][0], p[2][1] - p[0][1]);
            let det = (ux * vz - uz * vx).abs().max(1e-5).copysign(ux * vz - uz * vx);
            let (du, dv) = (g[1] - g[0], g[2] - g[0]);
            let (ax, az) = ((du * vz - dv * uz) / det, (dv * ux - du * vx) / det);
            (ax, az, g[0] - ax * p[0][0] - az * p[0][1])
        }
        // Two points make a line, and the model stays level across it.
        2 if (p[1][0] - p[0][0]).abs() + (p[1][1] - p[0][1]).abs() > 0.05 => {
            let (dx, dz) = (p[1][0] - p[0][0], p[1][1] - p[0][1]);
            let len2 = dx * dx + dz * dz;
            let rise = ground(p[1][0], p[1][1]) - ground(p[0][0], p[0][1]);
            let (ax, az) = (rise * dx / len2, rise * dz / len2);
            (ax, az, ground(p[0][0], p[0][1]) - ax * p[0][0] - az * p[0][1])
        }
        _ => {
            let (mx, mz) = ((info.min[0] + info.max[0]) * 0.5, (info.min[2] + info.max[2]) * 0.5);
            let (hx, hz) = (((info.max[0] - info.min[0]) * 0.5).max(0.75), ((info.max[2] - info.min[2]) * 0.5).max(0.75));
            let ax = if info.placement == Placement::SlopeZ { 0.0 } else { (ground(mx + hx, mz) - ground(mx - hx, mz)) / (2.0 * hx) };
            let az = if info.placement == Placement::SlopeX { 0.0 } else { (ground(mx, mz + hz) - ground(mx, mz - hz)) / (2.0 * hz) };
            (ax, az, ground(mx, mz) - ax * mx - az * mz)
        }
    };
    // Standing on its contact points the model takes its height from the ground under them.
    let seat = if stands_on_contacts(info) { -o.elevation - info.contact_y * scale } else { 0.0 };
    Some(Skew { along_x: ax, along_z: az, lift: at_origin - height.sample(o.x, o.z) + seat })
}

/// Cached model information, keyed by WRP path.
type DiskEntry = (u64, u64, u32, ModelInfo);
const DISK_CACHE_MAGIC: &[u8; 5] = b"DZMI2";

fn file_stamp(path: &Path) -> Option<(u64, u64, u32)> {
    let meta = std::fs::metadata(path).ok()?;
    let dur = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((meta.len(), dur.as_secs(), dur.subsec_nanos()))
}

fn placement_to_u8(p: Placement) -> u8 {
    match p {
        Placement::None => 0,
        Placement::Slope => 1,
        Placement::SlopeX => 2,
        Placement::SlopeZ => 3,
        Placement::SlopeLandContact => 4,
        Placement::LandContact => 5,
        Placement::Vertical => 6,
    }
}

fn placement_from_u8(v: u8) -> Placement {
    match v {
        1 => Placement::Slope,
        2 => Placement::SlopeX,
        3 => Placement::SlopeZ,
        4 => Placement::SlopeLandContact,
        5 => Placement::LandContact,
        6 => Placement::Vertical,
        _ => Placement::None,
    }
}

fn write_model_info(out: &mut Vec<u8>, info: &ModelInfo) {
    for v in info.center.iter().chain(&info.min).chain(&info.max) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.push((info.known as u8) | ((info.on_surface_road as u8) << 1));
    out.push(placement_to_u8(info.placement));
    for c in &info.contact {
        out.extend_from_slice(&c[0].to_le_bytes());
        out.extend_from_slice(&c[1].to_le_bytes());
    }
    out.push(info.contact_count);
    out.extend_from_slice(&info.contact_y.to_le_bytes());
}

fn read_model_info(b: &[u8]) -> Option<ModelInfo> {
    if b.len() < 67 {
        return None;
    }
    let f32_at = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    Some(ModelInfo {
        center: [f32_at(0), f32_at(4), f32_at(8)],
        min: [f32_at(12), f32_at(16), f32_at(20)],
        max: [f32_at(24), f32_at(28), f32_at(32)],
        known: b[36] & 1 != 0,
        placement: placement_from_u8(b[37]),
        contact: [
            [f32_at(38), f32_at(42)],
            [f32_at(46), f32_at(50)],
            [f32_at(54), f32_at(58)],
        ],
        contact_count: b[62],
        contact_y: f32_at(63),
        on_surface_road: b[36] & 2 != 0,
    })
}

#[derive(Clone)]
pub struct ModelDb {
    root: PathBuf,
    cache: Arc<Mutex<HashMap<String, ModelInfo>>>,
    disk: Arc<Mutex<HashMap<String, DiskEntry>>>,
    caps: Arc<Mutex<HashMap<String, CapLayout>>>,
    ends: Arc<Mutex<HashMap<(String, bool), Option<[f32; 2]>>>>,
    visual: Arc<Mutex<HashMap<String, Option<([f32; 3], [f32; 3])>>>>,
}

/// How thick a long model (a wall, a fence) is at its two ends, at its low end along x (or z)
/// first. Measured on the last 15 cm at each end, between 40 and 80 % of its height, so a
/// foundation or a cap does not count. A wall with a pillar at one end is thicker there.
/// `triangles` are the corners of the model's triangles, three by three.
pub fn end_thickness(triangles: &[[f32; 3]], along_x: bool) -> Option<[f32; 2]> {
    // Points spread over each triangle: a flat face has its corners only at its edges.
    const N: usize = 6;
    let mut positions = Vec::with_capacity(triangles.len() / 3 * (N + 1) * (N + 2) / 2);
    for t in triangles.chunks_exact(3) {
        for i in 0..=N {
            for j in 0..=N - i {
                let (u, v) = (i as f32 / N as f32, j as f32 / N as f32);
                let w = 1.0 - u - v;
                positions.push([0, 1, 2].map(|k| t[0][k] * w + t[1][k] * u + t[2][k] * v));
            }
        }
    }
    let positions = positions.as_slice();
    let (long, across) = if along_x { (0, 2) } else { (2, 0) };
    let range = |k: usize, f: &dyn Fn(&[f32; 3]) -> bool| positions.iter().filter(|p| f(p)).fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
    let (lo, hi) = range(long, &|_| true);
    let (bottom, top) = range(1, &|_| true);
    if hi - lo < 0.5 || top <= bottom {
        return None;
    }
    let band = |p: &[f32; 3]| p[1] >= bottom + (top - bottom) * 0.4 && p[1] <= bottom + (top - bottom) * 0.8;
    let depth = |near: f32| {
        let (a, b) = range(across, &|p| band(p) && (p[long] - near).abs() <= 0.15);
        (b > a).then_some(b - a)
    };
    Some([depth(lo)?, depth(hi)?])
}

/// How the road of an end piece lies along it. The piece runs from its start port (local
/// z = 0) to its end port (z = length); its road meets the rest of the road at a hard edge
/// and fades out away from it. Vanilla pieces fade towards their start and meet the road at
/// their end; some pieces of other maps are the other way round, or have their road a way
/// inside the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapLayout {
    /// The hard edge is at the end port's side.
    pub joint_at_end: bool,
    /// How far inside the piece the hard edge lies from that port.
    pub inset: f64,
    /// How long the stretch at the far end is where nothing of the road shows any more.
    pub tail: f64,
    /// How long the stretch at the far end is where the road is not yet at its full width: the
    /// ragged tips it fades out in, with the bare `tail` beyond them.
    pub fade: f64,
}

impl Default for CapLayout {
    fn default() -> Self {
        Self { joint_at_end: true, inset: 0.0, tail: 0.0, fade: 0.0 }
    }
}

/// Triangles of a model with their UVs, and the texture of each, as `width`, `height` and RGBA.
pub type Textured<'a> = (&'a [[f32; 3]], &'a [[f32; 2]], Option<(u32, u32, &'a [u8])>);

/// [`CapLayout`] of a model whose start port is at z = `start`, from how opaque its textures
/// are along it, read through its UVs.
pub fn cap_layout_of(surfaces: &[Textured], start: f64, length: f64) -> CapLayout {
    const BINS: usize = 50;
    if length <= 0.0 {
        return CapLayout::default();
    }
    // How much road is drawn across each stretch of the piece: alpha times area, and area.
    let (mut cover, mut area_of) = ([0.0f64; BINS], [0.0f64; BINS]);
    let bin = |z: f32| (((z as f64 - start) / length * BINS as f64).floor() as isize).clamp(0, BINS as isize - 1) as usize;
    for (positions, uvs, tex) in surfaces {
        let tex = tex.filter(|t| t.0 > 0 && t.1 > 0 && t.2.len() >= (t.0 * t.1 * 4) as usize);
        let alpha = |uv: [f32; 2]| -> f64 {
            let Some((w, h, rgba)) = tex else { return 1.0 };
            let x = ((uv[0].rem_euclid(1.0) * w as f32) as u32).min(w - 1);
            let y = ((uv[1].rem_euclid(1.0) * h as f32) as u32).min(h - 1);
            rgba[((y * w + x) * 4 + 3) as usize] as f64 / 255.0
        };
        for (v, t) in positions.chunks_exact(3).zip(uvs.chunks_exact(3)) {
            let (e1, e2) = ([v[1][0] - v[0][0], v[1][2] - v[0][2]], [v[2][0] - v[0][0], v[2][2] - v[0][2]]);
            let area = (e1[0] * e2[1] - e1[1] * e2[0]).abs() as f64 * 0.5;
            if area < 1e-6 {
                continue;
            }
            const K: usize = 48;
            for i in 0..K {
                for j in 0..K {
                    let (mut a, mut c) = ((i as f32 + 0.5) / K as f32, (j as f32 + 0.5) / K as f32);
                    if a + c > 1.0 {
                        (a, c) = (1.0 - a, 1.0 - c);
                    }
                    let w0 = 1.0 - a - c;
                    let z = v[0][2] * w0 + v[1][2] * a + v[2][2] * c;
                    let uv = [t[0][0] * w0 + t[1][0] * a + t[2][0] * c, t[0][1] * w0 + t[1][1] * a + t[2][1] * c];
                    cover[bin(z)] += area / (K * K) as f64 * alpha(uv);
                    area_of[bin(z)] += area / (K * K) as f64;
                }
            }
        }
    }
    // Where the piece is drawn at all, the share of it that is road; nothing drawn counts as none.
    let widest = area_of.iter().cloned().fold(0.0, f64::max);
    for k in 0..BINS {
        cover[k] = if area_of[k] > widest * 0.05 { cover[k] / area_of[k] } else { 0.0 };
    }
    let top = cover.iter().cloned().fold(0.0, f64::max);
    if top <= 0.0 {
        return CapLayout::default();
    }
    let solid: Vec<usize> = (0..BINS).filter(|&k| cover[k] > top * 0.5).collect();
    let (first, last) = (solid[0], *solid.last().unwrap());
    let step = length / BINS as f64;
    // The road fades out on one side of its solid stretch; it meets the road on the other.
    let (below, above): (f64, f64) = (cover[..first].iter().sum(), cover[last + 1..].iter().sum());
    // The road sits inside the piece only where nothing at all is drawn between it and the port.
    let empty = |k: &usize| cover[*k] <= top * 0.05;
    let snap = |bins: usize| if (bins as f64 * step) < 0.3 { 0.0 } else { bins as f64 * step };
    let (from_start, from_end) = (snap((0..BINS).take_while(empty).count()), snap((0..BINS).rev().take_while(empty).count()));
    // The edges of a road are ragged too, so its full width is measured on its solid stretch.
    let full = { let mut v: Vec<f64> = solid.iter().map(|&k| cover[k]).collect(); v.sort_by(f64::total_cmp); v[v.len() / 2] * 0.94 };
    let thin = |k: &usize| cover[*k] < full;
    if above > below * 1.2 + top * 0.05 {
        CapLayout { joint_at_end: false, inset: from_start, tail: from_end, fade: ((0..BINS).rev().take_while(thin).count() as f64 * step).max(from_end) }
    } else {
        CapLayout { joint_at_end: true, inset: from_end, tail: from_start, fade: ((0..BINS).take_while(thin).count() as f64 * step).max(from_start) }
    }
}

/// [`CapLayout`] of the model in `file`, a source (MLOD) or a binarized one.
fn read_cap_layout(file: &Path, root: &Path, start: f64, length: f64) -> CapLayout {
    // `start` is in MLOD origin coordinates, while ODOL meshes below are centred on `bounding_center`.
    let center_z = std::fs::File::open(file)
        .ok()
        .and_then(|mut f| {
            use std::io::Read;
            let mut buf = [0u8; 512];
            let n = f.read(&mut buf).ok()?;
            forest_core::odol::bounding_center(&buf[..n])
        })
        .map_or(0.0, |c| c[2] as f64);
    let start = start - center_z;
    if let Ok(m) = forest_core::model3d::load_model(file, root, 64) {
        let mut surfaces = Vec::new();
        let (mut positions, mut uvs) = (Vec::new(), Vec::new());
        for b in &m.batches {
            let start = positions.len();
            for &k in &m.indices[b.first_index as usize..(b.first_index + b.index_count) as usize] {
                positions.push(m.vertices[k as usize].pos);
                uvs.push(m.vertices[k as usize].uv);
            }
            surfaces.push((start, positions.len(), b.texture.and_then(|t| m.textures.get(t))));
        }
        let list: Vec<Textured> = surfaces.iter().map(|(a, b, t)| (&positions[*a..*b], &uvs[*a..*b], t.map(|t| (t.width, t.height, t.rgba.as_slice())))).collect();
        return cap_layout_of(&list, start, length);
    }
    let cache = dayz_road_tool::mesh3d::Cache::default();
    let Some(m) = cache.mesh(file) else { return CapLayout::default() };
    let textures: Vec<_> = m.surfaces.iter().map(|s| cache.texture(&s.texture, file)).collect();
    let list: Vec<Textured> = m.surfaces.iter().zip(&textures).map(|(s, t)| (s.positions.as_slice(), s.uvs.as_slice(), t.as_ref().map(|t| (t.width, t.height, t.rgba.as_slice())))).collect();
    cap_layout_of(&list, start, length)
}

impl ModelDb {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), cache: Default::default(), disk: Default::default(), caps: Default::default(), ends: Default::default(), visual: Default::default() }
    }
    /// The box round what can be seen of a model (its first LOD), measured like
    /// [`ModelInfo::min`] and `max`; read once per model. The box of the file can be much
    /// larger: a gate's holds the whole swing of its leaf.
    pub fn visual_box(&self, model: &str) -> Option<([f32; 3], [f32; 3])> {
        if let Some(b) = self.visual.lock().unwrap().get(model) {
            return *b;
        }
        let info = self.get(model);
        let cache = dayz_road_tool::mesh3d::Cache::default();
        let b = cache.mesh(&self.file(model)).and_then(|m| {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in m.surfaces.iter().flat_map(|s| s.positions.iter()) {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k] + info.center[k]);
                    hi[k] = hi[k].max(p[k] + info.center[k]);
                }
            }
            (lo[0] <= hi[0]).then_some((lo, hi))
        });
        self.visual.lock().unwrap().insert(model.to_string(), b);
        b
    }
    /// [`end_thickness`] of a model, read once per model.
    pub fn end_thickness(&self, model: &str, along_x: bool) -> Option<[f32; 2]> {
        let key = (model.to_string(), along_x);
        if let Some(e) = self.ends.lock().unwrap().get(&key) {
            return *e;
        }
        let cache = dayz_road_tool::mesh3d::Cache::default();
        let e = cache.mesh(&self.file(model)).and_then(|m| {
            let positions: Vec<[f32; 3]> = m.surfaces.iter().flat_map(|s| s.positions.iter().copied()).collect();
            end_thickness(&positions, along_x)
        });
        self.ends.lock().unwrap().insert(key, e);
        e
    }
    /// How the road of end piece `model` lies along it, from its start port at z = `start` to its
    /// end port `length` further on; read once per model.
    pub fn cap_layout(&self, model: &str, start: f64, length: f64) -> CapLayout {
        if let Some(c) = self.caps.lock().unwrap().get(model) {
            return *c;
        }
        let layout = read_cap_layout(&self.file(model), &self.root, start, length);
        self.caps.lock().unwrap().insert(model.to_string(), layout);
        layout
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn file(&self, model: &str) -> PathBuf {
        self.root.join(model.replace('\\', "/"))
    }
    pub fn get(&self, model: &str) -> ModelInfo {
        if let Some(i) = self.cache.lock().unwrap().get(model) {
            return *i;
        }
        let path = self.file(model);
        let stamp = file_stamp(&path);
        if let (Some(st), Some(entry)) = (stamp, self.disk.lock().unwrap().get(model).copied()) {
            if (entry.0, entry.1, entry.2) == st {
                self.cache.lock().unwrap().insert(model.to_string(), entry.3);
                return entry.3;
            }
        }
        let info = read_file(&path).unwrap_or_default();
        self.cache.lock().unwrap().insert(model.to_string(), info);
        if let Some(st) = stamp {
            self.disk.lock().unwrap().insert(model.to_string(), (st.0, st.1, st.2, info));
        }
        info
    }

    /// Preloads `ModelInfo` for all given model paths in parallel across CPU cores, reusing
    /// matching entries from the on-disk cache without reading `.p3d` files. Returns true if
    /// new or updated entries were added to the disk cache.
    pub fn preload(&self, models: &[String]) -> bool {
        use rayon::prelude::*;
        let missing: Vec<&str> = {
            let cache = self.cache.lock().unwrap();
            let mut seen = std::collections::HashSet::new();
            models
                .iter()
                .map(String::as_str)
                .filter(|m| !cache.contains_key(*m) && seen.insert(*m))
                .collect()
        };
        if missing.is_empty() {
            return false;
        }
        let disk_snap: HashMap<String, DiskEntry> = self.disk.lock().unwrap().clone();
        let results: Vec<(&str, ModelInfo, Option<DiskEntry>)> = missing
            .par_iter()
            .map(|&m| {
                let path = self.file(m);
                let stamp = file_stamp(&path);
                if let (Some(st), Some(entry)) = (stamp, disk_snap.get(m).copied()) {
                    if (entry.0, entry.1, entry.2) == st {
                        return (m, entry.3, None);
                    }
                }
                let info = read_file(&path).unwrap_or_default();
                let updated = stamp.map(|st| (st.0, st.1, st.2, info));
                (m, info, updated)
            })
            .collect();
        let mut cache = self.cache.lock().unwrap();
        let mut disk = self.disk.lock().unwrap();
        let mut dirty = false;
        for (m, info, updated) in results {
            cache.insert(m.to_string(), info);
            if let Some(entry) = updated {
                disk.insert(m.to_string(), entry);
                dirty = true;
            }
        }
        dirty
    }

    /// Loads cached `ModelInfo` entries from disk if the file matches this work drive root.
    pub fn load_disk_cache(&self, path: &Path) {
        let Ok(b) = std::fs::read(path) else { return };
        if b.len() < 9 || &b[..5] != DISK_CACHE_MAGIC {
            return;
        }
        let mut p = 5;
        let u32_at = |o: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?)) };
        let u64_at = |o: usize| -> Option<u64> { Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?)) };
        let Some(root_len) = u32_at(p).map(|n| n as usize) else { return };
        p += 4;
        let Some(saved_root) = b.get(p..p + root_len).and_then(|s| std::str::from_utf8(s).ok()) else { return };
        p += root_len;
        if !saved_root.eq_ignore_ascii_case(&self.root.to_string_lossy()) {
            return;
        }
        let Some(count) = u32_at(p).map(|n| n as usize) else { return };
        p += 4;
        let mut map = HashMap::with_capacity(count.min(1 << 17));
        for _ in 0..count {
            let Some(klen) = u32_at(p).map(|n| n as usize) else { break };
            p += 4;
            let Some(key) = b.get(p..p + klen).and_then(|s| std::str::from_utf8(s).ok()) else { break };
            p += klen;
            let (Some(len), Some(secs), Some(nanos)) = (u64_at(p), u64_at(p + 8), u32_at(p + 16)) else { break };
            p += 20;
            let Some(info) = b.get(p..p + 67).and_then(read_model_info) else { break };
            p += 67;
            map.insert(key.to_string(), (len, secs, nanos, info));
        }
        *self.disk.lock().unwrap() = map;
    }

    /// Saves cached `ModelInfo` entries atomically to disk.
    pub fn save_disk_cache(&self, path: &Path) -> anyhow::Result<()> {
        let snap: HashMap<String, DiskEntry> = self.disk.lock().unwrap().clone();
        let root_str = self.root.to_string_lossy();
        let mut out = Vec::with_capacity(16 + root_str.len() + snap.len() * 140);
        out.extend_from_slice(DISK_CACHE_MAGIC);
        out.extend_from_slice(&(root_str.len() as u32).to_le_bytes());
        out.extend_from_slice(root_str.as_bytes());
        out.extend_from_slice(&(snap.len() as u32).to_le_bytes());
        for (k, (len, secs, nanos, info)) in &snap {
            out.extend_from_slice(&(k.len() as u32).to_le_bytes());
            out.extend_from_slice(k.as_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&secs.to_le_bytes());
            out.extend_from_slice(&nanos.to_le_bytes());
            write_model_info(&mut out, info);
        }
        crate::fsutil::atomic_write(path, &out)
    }

    /// Gives a model these facts without reading it (for tests).
    #[cfg(test)]
    pub fn know(&self, model: &str, info: ModelInfo) {
        self.cache.lock().unwrap().insert(model.to_string(), info);
    }
    /// Reads a model again next time it is asked for, after its file was written.
    pub fn forget(&self, model: &str) {
        self.cache.lock().unwrap().remove(model);
        self.disk.lock().unwrap().remove(model);
        self.visual.lock().unwrap().remove(model);
    }
    /// Makes a model known without a file, for tests.
    #[cfg(test)]
    pub(crate) fn put(&self, model: &str, info: ModelInfo) {
        self.cache.lock().unwrap().insert(model.to_string(), info);
    }
    /// The copy of a model that keeps the height it is given (`<name>_nolc.p3d` next to it),
    /// for a model the game stands on its land contact points. The path is written like `model`.
    pub fn free_variant(&self, model: &str) -> Option<String> {
        free_variant(&self.root, model)
    }
    /// The damaged copies of a wall or fence next to it on the work drive. See [`damaged_variants`].
    pub fn damaged_variants(&self, model: &str) -> Vec<String> {
        damaged_variants(&self.root, model)
    }
    /// The same wall or fence in other lengths next to it on the work drive. See [`length_variants`].
    pub fn length_variants(&self, model: &str) -> Vec<String> {
        length_variants(&self.root, model)
    }
    /// All sibling variants of `model` in its folder on the work drive (damaged, holed, intact,
    /// colour/look, other lengths, poles/corners/ends). See [`model_variants`].
    pub fn variants(&self, model: &str) -> Vec<ModelVariant> {
        model_variants(&self.root, model)
    }
    /// All variants of `model` across the scanned [`crate::assets::AssetIndex`] (falling back to
    /// its own folder on disk when the index is empty). Finds cross-folder variants such as ruins
    /// (`dz\structures\ruins\ruin_...`), Livonia/Sakhal colour finishes, tree/bush sizes & seasons,
    /// and vehicle paint/role variants.
    pub fn variants_in(&self, index: &crate::assets::AssetIndex, model: &str) -> Vec<ModelVariant> {
        model_variants_in_index(index, &self.root, model)
    }
}

/// How a sibling model relates to the selected one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VariantKind {
    /// The intact/base piece (shown when the current model is damaged, holed, or a part).
    Intact,
    /// Damaged or ruined copy (`_d`, `d`, `ruin_...`, `_crashed`, `_damaged`, `_ruins`).
    Damaged,
    /// Copy with a hole or breach (`_hole`).
    Hole,
    /// Another colour, paint finish or role (`_yellow`, `_brown`, `_medic`, ...).
    Color,
    /// Another look, size, season or numbered sibling (`_2`, `_s`, `3fb`, `summer`, `rock_monolith2`, ...).
    Look,
    /// Same wall/fence in another length (`_3` vs `_9`).
    Length,
    /// Structural companion piece (`_pole`, `_corner`, `_end`, `_open`, `_slope`, ...).
    Part,
    /// Same model with or without land contact (`_nolc` ↔ standard).
    FreeHeight,
}

/// One sibling variant of a model found on the work drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelVariant {
    /// Path spelled in the same folder style as the input model (or normalized WRP path).
    pub path: String,
    pub kind: VariantKind,
    /// Short English label describing how this variant differs (e.g. `"Damaged"`, `"Hole"`, `"9m"`, `"Corner"`).
    pub label: String,
}

const COLOR_TOKENS: &[&str] = &[
    "yellow", "brown", "red", "blue", "green", "white", "grey", "gray", "black", "orange", "pink", "beige", "dark", "light",
    "medic", "police", "fire", "taxi", "mil", "military", "civ", "civil", "camo", "rust", "rusty", "moss", "snow",
    "winter", "summer", "autumn", "spring",
];

const PART_TOKENS: &[&str] = &[
    "pole", "corner", "end", "end1", "end2", "endl", "endr", "slope", "open", "opendam", "l", "r", "big", "gate", "closed",
];

const DAMAGE_TOKENS: &[&str] = &["d", "dam", "damaged", "crashed", "ruin", "ruins", "broken", "destr", "destroyed", "burned", "burnt"];

fn is_plant_stem(stem: &str) -> bool {
    let mut it = stem.split('_');
    let Some(first) = it.next() else { return false };
    matches!(first, "t" | "b" | "d" | "c") && it.next().is_some() && it.next().is_some()
}

fn is_size_or_look_token(tok: &str) -> bool {
    let d = tok.strip_suffix('m').unwrap_or(tok);
    if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    // Single look letter (`_s`, `_a`, `_b`, `_c`).
    if tok.len() == 1 && tok.as_bytes()[0].is_ascii_alphabetic() {
        return true;
    }
    // Tree/bush size codes like `1f`, `2fb`, `3fc`, `2s`, `2w`.
    let bytes = tok.as_bytes();
    if bytes.len() >= 2 && bytes.len() <= 3 && bytes[0].is_ascii_digit() && bytes[1..].iter().all(|b| b.is_ascii_alphabetic()) {
        return true;
    }
    false
}

/// Splits a lower-case stem (without `.p3d` or `_nolc`) into its canonical family key and the
/// modifier tokens that distinguish variants within that family.
fn variant_family(stem: &str) -> (String, Vec<String>) {
    // Strip leading `ruin_` / `ruins_` prefix so `ruin_house_2w01` joins `house_2w01`.
    let (stem, is_ruin_prefix) = stem
        .strip_prefix("ruins_")
        .or_else(|| stem.strip_prefix("ruin_"))
        .map_or((stem, false), |s| (s, true));

    // Plants (`t_betulapendula_3f_summer`, `b_prunusspinosa_2s`, `d_fagussylvatica_fallen`):
    // family is `<kind>_<species>`, everything after is a variant modifier.
    if is_plant_stem(stem) {
        let mut parts = stem.split('_');
        let k = parts.next().unwrap_or("");
        let sp = parts.next().unwrap_or("");
        let mut mods: Vec<String> = parts.map(|s| s.to_string()).collect();
        if is_ruin_prefix {
            mods.insert(0, "ruins".to_string());
        }
        return (format!("{k}_{sp}"), mods);
    }

    let raw: Vec<&str> = stem.split('_').collect();
    if raw.is_empty() {
        return (String::new(), Vec::new());
    }
    let mut base: Vec<String> = raw.iter().map(|s| (*s).to_string()).collect();
    let mut mods: Vec<String> = Vec::new();

    // Strip known trailing modifier tokens (damage, hole, colour/role, part, size/look).
    while base.len() > 1 {
        let last = base.last().unwrap().as_str();
        let is_mod = last == "hole"
            || DAMAGE_TOKENS.contains(&last)
            || COLOR_TOKENS.contains(&last)
            || PART_TOKENS.contains(&last)
            || is_size_or_look_token(last);
        if is_mod {
            mods.push(base.pop().unwrap());
        } else {
            break;
        }
    }
    mods.reverse();
    if is_ruin_prefix {
        mods.insert(0, "ruins".to_string());
    }

    // Handle fused `d` damage suffix on the last base token:
    // e.g. `wall_wood1d` -> `wall_wood1` + `"d"`, `wall_stoned` -> `wall_stone` + `"d"`.
    if let Some(last) = base.last_mut() {
        if last.len() >= 4 && last.ends_with('d') {
            let without_d = &last[..last.len() - 1];
            let prev_char = without_d.chars().last().unwrap_or(' ');
            if prev_char.is_ascii_digit() || without_d == "stone" {
                *last = without_d.to_string();
                mods.insert(0, "d".to_string());
            }
        }
    }

    (base.join("_"), mods)
}

/// Checks if two stems belong to a simple numbered series differing only in trailing digits
/// after at least 3 ASCII letters (e.g. `rock_monolith1` vs `rock_monolith2`, `boat_small1` vs `boat_small3`),
/// avoiding unrelated house codes like `house_1w05` vs `house_1w06`.
fn trailing_series_prefix(stem: &str) -> Option<(&str, &str)> {
    let split = stem.rfind(|c: char| !c.is_ascii_digit()).map(|i| i + 1)?;
    if split == 0 || split == stem.len() {
        return None;
    }
    let prefix = &stem[..split];
    let digits = &stem[split..];
    let tail = prefix.rsplit('_').next().unwrap_or(prefix);
    if tail.len() >= 3 && tail.chars().all(|c| c.is_ascii_alphabetic()) {
        Some((prefix, digits))
    } else {
        None
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|ch| ch.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
}

fn classify_variant(cur_mods: &[String], cand_mods: &[String], cand_stem: &str, extra_tail: Option<&str>) -> (VariantKind, String) {
    let has = |list: &[String], tok: &str| list.iter().any(|m| m == tok);
    let is_num = |s: &str| {
        let d = s.strip_suffix('m').unwrap_or(s);
        !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())
    };

    if has(cand_mods, "hole") && !has(cur_mods, "hole") {
        return (VariantKind::Hole, "Hole".to_string());
    }
    if cand_mods.iter().any(|m| DAMAGE_TOKENS.contains(&m.as_str())) {
        let label = if has(cand_mods, "crashed") {
            "Crashed".to_string()
        } else if has(cand_mods, "ruins") || has(cand_mods, "ruin") {
            "Ruins".to_string()
        } else if let Some(extra) = cand_mods.iter().find(|m| is_num(m) && !cur_mods.contains(m)) {
            format!("Damaged #{extra}")
        } else {
            "Damaged".to_string()
        };
        return (VariantKind::Damaged, label);
    }

    // For plants, show concise size + season (e.g. "2fb", "3f summer").
    if is_plant_stem(cand_stem) && !cand_mods.is_empty() {
        return (VariantKind::Look, cand_mods.join(" "));
    }

    if let Some(c) = cand_mods.iter().find(|m| COLOR_TOKENS.contains(&m.as_str())) {
        return (VariantKind::Color, capitalize(c));
    }
    if let Some(p) = cand_mods.iter().find(|m| PART_TOKENS.contains(&m.as_str())) {
        let label = match p.as_str() {
            "pole" => "Pole".to_string(),
            "corner" => "Corner".to_string(),
            "end" | "end1" | "end2" => format!("End{}", p.trim_start_matches("end")),
            "endl" => "End L".to_string(),
            "endr" => "End R".to_string(),
            "slope" => "Slope".to_string(),
            "open" => "Open".to_string(),
            "opendam" => "Open damaged".to_string(),
            "closed" => "Closed".to_string(),
            "l" => "Left".to_string(),
            "r" => "Right".to_string(),
            "big" => "Big".to_string(),
            _ => capitalize(p),
        };
        return (VariantKind::Part, label);
    }

    // Prefix-matched suffix (e.g. `wreck_s1023_medic` where `medic`/custom token follows `wreck_s1023_`).
    if let Some(tail) = extra_tail.filter(|t| !t.is_empty()) {
        return (VariantKind::Look, capitalize(&tail.replace('_', " ")));
    }

    // If current is damaged/holed/part/coloured and candidate has none of those, candidate is intact.
    let cur_special = cur_mods.iter().any(|m| {
        m == "hole" || DAMAGE_TOKENS.contains(&m.as_str()) || PART_TOKENS.contains(&m.as_str()) || COLOR_TOKENS.contains(&m.as_str())
    });
    if cur_special {
        let label = if let Some(extra) = cand_mods.iter().skip(1).find(|m| is_num(m)) {
            format!("Intact #{extra}")
        } else {
            "Intact".to_string()
        };
        return (VariantKind::Intact, label);
    }

    // Different length vs look number.
    let cur_nums: Vec<&String> = cur_mods.iter().filter(|m| is_num(m)).collect();
    let cand_nums: Vec<&String> = cand_mods.iter().filter(|m| is_num(m)).collect();
    if !cand_nums.is_empty() && cand_nums != cur_nums {
        if cand_nums.len() == 1 && cur_nums.len() == 1 {
            return (VariantKind::Length, format!("{}m", cand_nums[0].trim_end_matches('m')));
        }
        if let Some(last) = cand_nums.last() {
            return (VariantKind::Look, format!("#{last}"));
        }
    }

    if let Some(s) = cand_mods.iter().find(|m| !cur_mods.contains(m)) {
        return (VariantKind::Look, s.to_ascii_uppercase());
    }

    let tail = cand_stem.rsplit('_').next().unwrap_or(cand_stem);
    (VariantKind::Look, tail.to_string())
}

/// Core variant matcher operating on an arbitrary iterator of candidate paths.
fn collect_variants<'a>(model: &str, candidates: impl Iterator<Item = String>) -> Vec<ModelVariant> {
    let cur_norm = crate::objects::ObjectStore::normalize_path(model);
    let (_, file) = split_model(model);
    let lower = file.to_ascii_lowercase();
    let Some(raw_stem) = lower.strip_suffix(".p3d") else { return Vec::new() };
    let (cur_stem, cur_nolc) = raw_stem.strip_suffix("_nolc").map_or((raw_stem, false), |s| (s, true));
    let (cur_fam, cur_mods) = variant_family(cur_stem);
    let cur_series = trailing_series_prefix(cur_stem);
    let cur_in_proxy = crate::assets::in_proxy_folder(&cur_norm);
    let cur_fam_has_sep = cur_fam.contains('_');
    let cur_fam_prefix = if cur_fam_has_sep { Some(format!("{cur_fam}_")) } else { None };
    let cur_unruined = cur_stem.strip_prefix("ruins_").or_else(|| cur_stem.strip_prefix("ruin_")).unwrap_or(cur_stem);

    // Group candidates by `(folder_lower, base_stem)` so we pick the matching `_nolc` version
    // without dropping cross-folder variants (e.g. Chernarus vs Bliss/Sakhal or `ruins/`).
    // The exact `_nolc` / standard twin of the current model is also kept as a `FreeHeight` variant.
    let mut by_key: std::collections::BTreeMap<(String, String), (Option<String>, Option<String>)> = std::collections::BTreeMap::new();
    let mut free_twin: Option<(String, bool)> = None;
    for path in candidates {
        let p_norm = crate::objects::ObjectStore::normalize_path(&path);
        if p_norm == cur_norm {
            continue;
        }
        if !cur_in_proxy && crate::assets::in_proxy_folder(&p_norm) {
            continue;
        }
        let (cand_folder, cand_file) = split_model(&path);
        let l = cand_file.to_ascii_lowercase();
        let Some(s) = l.strip_suffix(".p3d") else { continue };
        let (base_s, is_nolc) = s.strip_suffix("_nolc").map_or((s, false), |b| (b, true));
        if base_s == cur_stem && cand_folder.replace('/', "\\").eq_ignore_ascii_case(&split_model(model).0.replace('/', "\\")) {
            if is_nolc != cur_nolc && free_twin.is_none() {
                free_twin = Some((path, is_nolc));
            }
            continue;
        }
        let entry = by_key.entry((cand_folder.to_ascii_lowercase(), base_s.to_string())).or_insert((None, None));
        if is_nolc {
            entry.1 = Some(path);
        } else {
            entry.0 = Some(path);
        }
    }

    let mut out: Vec<ModelVariant> = Vec::new();
    if let Some((twin_path, twin_is_nolc)) = free_twin {
        out.push(ModelVariant {
            path: twin_path,
            kind: VariantKind::FreeHeight,
            label: if twin_is_nolc { "NoLC".to_string() } else { "Standard".to_string() },
        });
    }
    for ((cand_folder, cand_stem), (normal, nolc)) in by_key {
        let chosen_path = if cur_nolc { nolc.or(normal) } else { normal };
        let Some(chosen_path) = chosen_path else { continue };

        let (cand_fam, cand_mods) = variant_family(&cand_stem);
        let cand_unruined = cand_stem.strip_prefix("ruins_").or_else(|| cand_stem.strip_prefix("ruin_")).unwrap_or(&cand_stem);

        let same_family = !cur_fam.is_empty() && cand_fam == cur_fam;
        let prefix_match = !same_family
            && (cur_fam_prefix.as_deref().is_some_and(|p| cand_unruined.starts_with(p))
                || (cand_fam.contains('_') && cur_unruined.starts_with(&format!("{cand_fam}_"))));
        let same_series = !same_family
            && !prefix_match
            && cur_series.is_some_and(|(p, _)| trailing_series_prefix(&cand_stem).is_some_and(|(cp, _)| cp == p));

        if !same_family && !prefix_match && !same_series {
            continue;
        }

        let extra_tail = if prefix_match {
            cur_fam_prefix.as_deref().and_then(|p| cand_unruined.strip_prefix(p))
        } else {
            None
        };

        let (kind, mut label) = if same_family || prefix_match {
            classify_variant(&cur_mods, &cand_mods, &cand_stem, extra_tail)
        } else {
            let digits = trailing_series_prefix(&cand_stem).map(|(_, d)| d).unwrap_or("");
            (VariantKind::Look, format!("#{digits}"))
        };

        // If the candidate has the exact same stem from another pack (e.g. `dz\structures_sakhal\...`),
        // label it by that pack so the user can tell them apart.
        if cand_stem == cur_stem {
            if let Some(pack) = cand_folder.split(['\\', '/']).find(|seg| seg.contains('_') || (!seg.is_empty() && *seg != "dz")) {
                label = capitalize(pack.strip_prefix("structures_").or_else(|| pack.strip_prefix("plants_")).unwrap_or(pack));
            }
        }

        out.push(ModelVariant {
            path: chosen_path,
            kind,
            label,
        });
    }

    out.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.label.cmp(&b.label)).then_with(|| a.path.cmp(&b.path)));
    out
}

/// Finds all sibling variants of `model` in the same folder on the work drive.
/// Works bidirectionally (intact ↔ damaged/holed, lengths, colours, looks, poles/corners/ends,
/// and numbered series like `rock_monolith1..4`). Prefers matching `_nolc` state to avoid duplicates.
pub fn model_variants(root: &Path, model: &str) -> Vec<ModelVariant> {
    let (folder, _) = split_model(model);
    let Ok(dir) = std::fs::read_dir(root.join(folder.replace('\\', "/"))) else { return Vec::new() };
    let files = dir
        .flatten()
        .map(|e| format!("{folder}{}", e.file_name().to_string_lossy()));
    collect_variants(model, files)
}

/// Finds all variants of `model` across the full [`crate::assets::AssetIndex`] (all folders on the
/// work drive), falling back to [`model_variants`] in its own folder if the index is empty.
pub fn model_variants_in_index(index: &crate::assets::AssetIndex, root: &Path, model: &str) -> Vec<ModelVariant> {
    if index.assets.is_empty() {
        return model_variants(root, model);
    }
    collect_variants(model, index.assets.iter().map(|a| a.path.clone()))
}

/// The damaged copies of a wall or fence that BI ships next to it, spelled as on the disk. They
/// are named after the piece with `_d` or `_hole`, often in place of its length:
/// `wall_cbrk_5_d`, `wall_fen3_d` for `wall_fen3_4`, `wall_fen1_5_hole`, `wall_stoned`, and
/// `wall_indvar1_5_d_2` for the second look `wall_indvar1_5_2`. A piece without land contact
/// (`_nolc`) gets the damaged copy without it when there is one.
pub fn damaged_variants(root: &Path, model: &str) -> Vec<String> {
    let (folder, _) = split_model(model);
    let (wanted, nolc) = damaged_names(model);
    let Ok(dir) = std::fs::read_dir(root.join(folder.replace('\\', "/"))) else { return Vec::new() };
    let names: Vec<String> = dir.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let find = |name: &str| names.iter().find(|n| n.to_ascii_lowercase() == format!("{name}.p3d")).map(|n| format!("{folder}{n}"));
    let mut out: Vec<String> = Vec::new();
    for w in &wanted {
        let found = if nolc { find(&format!("{w}_nolc")).or_else(|| find(w)) } else { find(w) };
        if let Some(f) = found.filter(|f| !out.contains(f)) {
            out.push(f);
        }
    }
    out
}

/// The pieces of the same wall or fence in other lengths or looks, next to it on the disk and
/// spelled as there: those whose name differs only in one number, such as `wall_fen3_8` for
/// `wall_fen3_4`, or `wall_indfnc_3` for `wall_indfnc_9`.
pub fn length_variants(root: &Path, model: &str) -> Vec<String> {
    let (folder, file) = split_model(model);
    let lower = file.to_ascii_lowercase();
    let stem = lower.strip_suffix(".p3d").unwrap_or(&lower);
    let parts: Vec<&str> = stem.split('_').collect();
    let number = |p: &str| { let d = p.strip_suffix('m').unwrap_or(p); !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) };
    if !parts.iter().skip(1).any(|p| number(p)) {
        return Vec::new();
    }
    let Ok(dir) = std::fs::read_dir(root.join(folder.replace('\\', "/"))) else { return Vec::new() };
    let mut out: Vec<String> = dir.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| {
        let l = n.to_ascii_lowercase();
        let Some(other) = l.strip_suffix(".p3d") else { return false };
        let theirs: Vec<&str> = other.split('_').collect();
        theirs.len() == parts.len() && other != stem && {
            let differ: Vec<usize> = (0..parts.len()).filter(|&i| parts[i] != theirs[i]).collect();
            differ.len() == 1 && differ[0] > 0 && number(parts[differ[0]]) && number(theirs[differ[0]])
        }
    }).map(|n| format!("{folder}{n}")).collect();
    out.sort();
    out
}

/// Whether `piece` is a damaged copy of `of` by the names BI gives them (see
/// [`damaged_variants`]), without looking at the disk. Both stand in the same folder.
pub fn is_damaged_copy(piece: &str, of: &str) -> bool {
    let (folder, file) = split_model(piece);
    if !folder.replace('/', "\\").eq_ignore_ascii_case(&split_model(of).0.replace('/', "\\")) {
        return false;
    }
    let lower = file.to_ascii_lowercase();
    let stem = lower.strip_suffix(".p3d").unwrap_or(&lower);
    let stem = stem.strip_suffix("_nolc").unwrap_or(stem);
    damaged_names(of).0.iter().any(|w| w == stem)
}

fn split_model(model: &str) -> (&str, &str) {
    model.split_at(model.rfind(['\\', '/']).map_or(0, |i| i + 1))
}

/// The names, lower case and without `.p3d` or `_nolc`, a damaged copy of `model` may have, and
/// whether `model` is the copy without land contact.
fn damaged_names(model: &str) -> (Vec<String>, bool) {
    let lower = split_model(model).1.to_ascii_lowercase();
    let stem = lower.strip_suffix(".p3d").unwrap_or(&lower);
    let (stem, nolc) = stem.strip_suffix("_nolc").map_or((stem, false), |s| (s, true));
    // The piece without its last part: its length, or its look (`_2`, `_s`).
    let base = stem.rsplit_once('_').map(|(b, _)| b);
    let mut wanted: Vec<String> = Vec::new();
    for s in std::iter::once(stem).chain(base) {
        wanted.extend(["_d", "_hole", "d"].iter().map(|end| format!("{s}{end}")));
    }
    // `_d` or `d` before the length or look: `wall_indvar1_5_d_2`, `wall_wood1d_5_2`.
    for (i, _) in stem.match_indices('_') {
        let (head, tail) = (&stem[..i], &stem[i + 1..]);
        wanted.push(format!("{head}_d_{tail}"));
        wanted.push(format!("{head}d_{tail}"));
    }
    wanted.retain(|w| w != stem);
    wanted.dedup();
    (wanted, nolc)
}

/// See [`ModelDb::free_variant`].
pub fn free_variant(root: &Path, model: &str) -> Option<String> {
    let cut = model.rfind(['\\', '/']).map_or(0, |i| i + 1);
    let (folder, file) = model.split_at(cut);
    let stem = file.strip_suffix(".p3d").or_else(|| file.strip_suffix(".P3D")).unwrap_or(file);
    if stem.to_ascii_lowercase().ends_with("_nolc") {
        return None;
    }
    let want = format!("{}_nolc.p3d", stem.to_ascii_lowercase());
    // Spelled as it is on the disk: BI writes it `_nolc` or `_NoLC`.
    let dir = root.join(folder.replace('\\', "/"));
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| n.to_ascii_lowercase() == want).map(|n| format!("{folder}{n}"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[test]
    fn the_copy_without_land_contact_is_found_next_to_the_model() {
        let root = std::env::temp_dir().join(format!("dzwe_nolc_{}", std::process::id()));
        let dir = root.join("dz/structures/misc");
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["Wall_A.p3d", "Wall_A_NoLC.p3d", "Wall_B.p3d"] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert_eq!(free_variant(&root, r"dz\structures\misc\wall_a.p3d").as_deref(), Some(r"dz\structures\misc\Wall_A_NoLC.p3d"));
        assert_eq!(free_variant(&root, r"dz\structures\misc\wall_b.p3d"), None);
        // The copy itself has none.
        assert_eq!(free_variant(&root, r"dz\structures\misc\Wall_A_NoLC.p3d"), None);
        assert_eq!(free_variant(&root, r"dz\nowhere\wall_a.p3d"), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn damaged_copies_are_found_by_the_names_bi_gives_them() {
        let root = std::env::temp_dir().join(format!("dzwe_damaged_{}", std::process::id()));
        let dir = root.join("dz/walls");
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["Wall_Fen3_4.p3d", "Wall_Fen3_D.p3d", "wall_fen1_5.p3d", "wall_fen1_5_2.p3d", "Wall_Fen1_5_Hole.p3d", "wall_stone.p3d", "wall_stoned.p3d", "wall_indvar1_5_2.p3d", "wall_indvar1_5_d.p3d", "wall_indvar1_5_d_2.p3d", "wall_fen4_4_nolc.p3d", "wall_fen4_d.p3d", "wall_fen4_d_nolc.p3d", "wall_cnc_5.p3d"] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let found = |m: &str| damaged_variants(&root, &format!(r"dz\walls\{m}"));
        assert_eq!(found("wall_fen3_4.p3d"), vec![r"dz\walls\Wall_Fen3_D.p3d"]);
        assert_eq!(found("wall_fen1_5.p3d"), vec![r"dz\walls\Wall_Fen1_5_Hole.p3d"]);
        assert_eq!(found("wall_fen1_5_2.p3d"), vec![r"dz\walls\Wall_Fen1_5_Hole.p3d"]);
        assert_eq!(found("wall_stone.p3d"), vec![r"dz\walls\wall_stoned.p3d"]);
        assert_eq!(found("wall_indvar1_5_2.p3d"), vec![r"dz\walls\wall_indvar1_5_d.p3d", r"dz\walls\wall_indvar1_5_d_2.p3d"]);
        assert_eq!(found("wall_fen4_4_nolc.p3d"), vec![r"dz\walls\wall_fen4_d_nolc.p3d"]);
        assert!(found("wall_cnc_5.p3d").is_empty());
        let _ = std::fs::remove_dir_all(&root);
        // Told by name alone, as in an object preset.
        assert!(is_damaged_copy(r"dz\walls\Wall_Fen3_D.p3d", r"dz\walls\wall_fen3_4.p3d"));
        assert!(is_damaged_copy(r"dz\walls\wall_fen4_d_nolc.p3d", r"dz\walls\wall_fen4_4_nolc.p3d"));
        assert!(!is_damaged_copy(r"dz\walls\wall_fen3_4.p3d", r"dz\walls\wall_fen3_d.p3d"));
        assert!(!is_damaged_copy(r"dz\other\wall_fen3_d.p3d", r"dz\walls\wall_fen3_4.p3d"));
        assert!(is_damaged_copy(r"dz\walls\Wall_Wood1D_5.p3d", r"dz\walls\Wall_Wood1_5.p3d"));
        assert!(is_damaged_copy(r"dz\walls\Wall_Wood1D_5_2.p3d", r"dz\walls\Wall_Wood1_5_2.p3d"));
        assert!(is_damaged_copy(r"dz\walls\Wall_FenW_7_D.p3d", r"dz\walls\Wall_FenW_7_S.p3d"));
        assert!(is_damaged_copy(r"dz\walls\Wall_IndCnc3_1_D.p3d", r"dz\walls\Wall_IndCnc3_1_4.p3d"));
        assert!(is_damaged_copy(r"dz\walls\Wall_VilVar2_4_D.p3d", r"dz\walls\Wall_VilVar2_4_2.p3d"));
    }
    #[test]
    fn other_lengths_of_a_fence_are_found_next_to_it() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("dz/walls")).unwrap();
        for f in ["Wall_IndFnc_3.p3d", "Wall_IndFnc_9.p3d", "Wall_IndFnc_3_D.p3d", "Wall_IndFnc_Pole.p3d", "Wall_IndCnc3_1_4.p3d", "Wall_IndCnc3_2_4.p3d", "Wall_IndCnc3_1_D.p3d", "wall_stone.p3d"] {
            std::fs::write(root.path().join("dz/walls").join(f), b"").unwrap();
        }
        let other = |m: &str| length_variants(root.path(), &format!(r"dz\walls\{m}"));
        assert_eq!(other("wall_indfnc_9.p3d"), vec![r"dz\walls\Wall_IndFnc_3.p3d"]);
        assert_eq!(other("wall_indcnc3_1_4.p3d"), vec![r"dz\walls\Wall_IndCnc3_2_4.p3d"]);
        assert!(other("wall_stone.p3d").is_empty());
    }

    #[test]
    fn a_wall_with_a_pillar_is_thicker_at_that_end() {
        // Two boxes as triangles: a 0.7 m pillar at x -3..-2.3 and a 0.3 m slab on to x 3.
        fn cuboid(min: [f32; 3], max: [f32; 3]) -> Vec<[f32; 3]> {
            let c = |i: usize| [if i & 1 == 0 { min[0] } else { max[0] }, if i & 2 == 0 { min[1] } else { max[1] }, if i & 4 == 0 { min[2] } else { max[2] }];
            let faces = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
            faces.iter().flat_map(|f| [c(f[0]), c(f[1]), c(f[2]), c(f[0]), c(f[2]), c(f[3])]).collect()
        }
        let mut wall = cuboid([-3.0, 0.0, -0.35], [-2.3, 2.5, 0.35]);
        wall.extend(cuboid([-2.3, 0.0, -0.15], [3.0, 2.2, 0.15]));
        let [low, high] = end_thickness(&wall, true).unwrap();
        assert!((low - 0.7).abs() < 0.01 && (high - 0.3).abs() < 0.01, "{low} {high}");
        // Along z nothing is long enough to measure.
        assert!(end_thickness(&cuboid([-0.1, 0.0, -0.1], [0.1, 1.0, 0.1]), false).is_none());
    }
    #[test]
    fn a_tilted_barrier_stands_on_its_raised_end_whichever_end_that_is() {
        use crate::objects::{rotation, Obj};
        let info = ModelInfo { contact: [[-7.0, 0.0], [0.0, 0.0], [0.0, 0.0]], contact_count: 2, known: true, placement: Placement::SlopeLandContact, ..Default::default() };
        let h = crate::terrain::Heightmap::new(32, 32, 10.0, 10.0);
        // The stored height does not count: the game puts the contact points on the ground.
        for (roll, elevation) in [(-12.0f32, -0.4f32), (12.0, -1.8), (-12.0, 2.0)] {
            let o = Obj { x: 100.0, z: 100.0, elevation, yaw: 25.0, pitch: 0.0, roll, scale: 1.4, model: 0, flags: 0 };
            let m = rotation(o.yaw, o.pitch, o.roll, o.scale);
            let origin = 10.0 + o.elevation + tilted_lift(&o, &info, &h);
            let far = origin + m[0][1] * -7.0;
            // The higher end lies on the ground, the other one is in it.
            assert!((origin.max(far) - 10.0).abs() < 0.01, "{roll}: {origin} {far}");
            assert!(origin.min(far) < 8.5, "{roll}: {origin} {far}");
            assert!(skew(&o, &info, &h).is_none());
        }
        let level = Obj { x: 100.0, z: 100.0, elevation: -0.4, yaw: 25.0, pitch: 0.0, roll: 0.0, scale: 1.4, model: 0, flags: 0 };
        assert_eq!(tilted_lift(&level, &info, &h), 0.0);
        // A level one is seated the same way: on the ground, whatever height is stored.
        let s = skew(&level, &info, &h).unwrap();
        assert!((10.0 + level.elevation + s.lift - 10.0).abs() < 0.01, "{s:?}");
        // Without the property nothing is done.
        let tilted = Obj { roll: -12.0, ..level };
        assert_eq!(tilted_lift(&tilted, &ModelInfo { placement: Placement::None, ..info }, &h), 0.0);
        // Other placements keep the stored height.
        let slope = ModelInfo { placement: Placement::Slope, ..info };
        assert!((skew(&level, &slope, &h).unwrap().lift).abs() < 0.01);
    }

    pub(crate) fn mlod(lods: &[&[[f32; 3]]], property: Option<&str>) -> Vec<u8> {
        use forest_core::mlod::{Lod, Model};
        let lods = lods
            .iter()
            .map(|points| {
                let mut l = Lod::new(1.0);
                l.add_points(points, 0);
                if let Some(v) = property {
                    l.set_property("autocenter", v);
                }
                l
            })
            .collect();
        Model { lods }.write()
    }

    #[test]
    fn a_source_model_is_centred_like_the_binarised_one() {
        let visual: &[[f32; 3]] = &[[-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]];
        let shadow: &[[f32; 3]] = &[[-1.0, 0.0, -1.0], [5.0, 2.0, 1.0]];
        assert_eq!(parse_mlod(&mlod(&[visual, shadow], None)).unwrap().center, [2.0, 1.0, 0.0]);
        assert_eq!(parse_mlod(&mlod(&[visual, shadow], Some("0"))).unwrap().center, [0.0; 3]);
    }

    #[test]
    fn placement_is_found_in_both_file_formats() {
        assert_eq!(Placement::find(b"xxplacement\0slopelandcontact\0more"), Placement::SlopeLandContact);
        let mut mlod = b"#Property#\0".to_vec();
        mlod.extend_from_slice(b"Placement");
        mlod.resize(mlod.len() + 55, 0);
        mlod.extend_from_slice(b"slopeZ\0");
        assert_eq!(Placement::find(&mlod), Placement::SlopeZ);
        assert_eq!(Placement::find(b"no such thing"), Placement::None);
    }

    #[test]
    fn placed_models_are_sheared_over_the_ground() {
        use crate::objects::Obj;
        use crate::terrain::Heightmap;
        // Rising towards the east by 1 in 4.
        let mut h = Heightmap::new(64, 64, 4.0, 0.0);
        for j in 0..64 { for i in 0..64 { h.set(i, j, i as f32); } }
        // Long along X with its origin at one end, resting on two contact points like a barrier.
        let info = ModelInfo { min: [-7.0, 0.0, -0.1], max: [0.0, 1.0, 0.1], known: true, placement: Placement::SlopeLandContact, contact: [[-7.0, 0.0], [0.0, 0.0], [0.0, 0.0]], contact_count: 2, ..Default::default() };
        let o = Obj { x: 100.0, z: 100.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let s = skew(&o, &info, &h).unwrap();
        assert!((s.along_x - 0.25).abs() < 1e-3 && s.along_z.abs() < 1e-3 && s.lift.abs() < 1e-3, "{s:?}");
        // Both contacts end up on the ground, here with the model turned to face the slope.
        let east = Obj { yaw: 90.0, ..o };
        let s = skew(&east, &info, &h).unwrap();
        let local = -7.0;
        let far = [100.0, 100.0 + 7.0];
        assert!((h.sample(100.0, 100.0) + s.lift + s.along_x * local - h.sample(far[0], far[1])).abs() < 0.02, "{s:?}");
        // A tilt from Terrain Builder is kept, as Buldozer shows it.
        assert_eq!(skew(&Obj { roll: 11.0, ..o }, &info, &h), None);
        assert_eq!(skew(&Obj { flags: crate::objects::FLAG_ABSOLUTE, ..o }, &info, &h), None);
        assert_eq!(skew(&o, &ModelInfo { placement: Placement::None, ..info }, &h), None);
    }

    #[test]
    fn odol_header_gives_the_center_terrain_builder_used() {
        // Values measured in a Terrain Builder WRP: y offset over the terrain of this model.
        let Some(i) = read_file(Path::new("P:/dz/plants_bliss/tree/t_fagussylvatica_1fc_summer.p3d")) else { return };
        assert!((i.center[1] - 10.304).abs() < 0.01, "{i:?}");
        assert!(i.min[1] < 1.0 && i.max[1] > 15.0, "{i:?}");
    }
    #[test]
    fn rejects_garbage() {
        assert!(parse_odol_header(b"ODOL").is_none());
        assert!(parse_odol_header(b"XXXX0000").is_none());
    }

    #[test]
    fn disk_cache_round_trips_and_reuses_matching_stamp() {
        let d = tempfile::tempdir().unwrap();
        let p3d = d.path().join("prop.p3d");
        std::fs::write(&p3d, b"not-a-p3d").unwrap();
        let cache_file = d.path().join("model_info_cache.bin");

        let db1 = ModelDb::new(d.path());
        assert!(db1.preload(&["prop.p3d".to_string()]));
        db1.save_disk_cache(&cache_file).unwrap();

        let db2 = ModelDb::new(d.path());
        db2.load_disk_cache(&cache_file);
        // Matching stamp reuses disk cache without marking dirty.
        assert!(!db2.preload(&["prop.p3d".to_string()]));

        // Changing file length invalidates the cached entry.
        std::fs::write(&p3d, b"not-a-p3d-longer").unwrap();
        let db3 = ModelDb::new(d.path());
        db3.load_disk_cache(&cache_file);
        assert!(db3.preload(&["prop.p3d".to_string()]));
    }

    #[test]
    fn model_variants_finds_bidirectional_fence_house_wreck_and_rock_variants() {
        let root = tempfile::tempdir().unwrap();
        let walls = root.path().join("dz/structures/walls");
        std::fs::create_dir_all(&walls).unwrap();
        for f in [
            "Wall_IndFnc_3.p3d",
            "Wall_IndFnc_3_D.p3d",
            "Wall_IndFnc_3_Hole.p3d",
            "Wall_IndFnc_9.p3d",
            "Wall_IndFnc_Corner.p3d",
            "Wall_IndFnc_Pole.p3d",
            "Wall_Fen1_5.p3d",
            "Wall_Fen1_5_2.p3d",
            "Wall_Fen1_5_Hole.p3d",
            "Wall_Fen1_5_nolc.p3d",
            "Wall_Fen1_5_Hole_nolc.p3d",
            "Wall_Wood1_5.p3d",
            "Wall_Wood1D_5.p3d",
            "Wall_Wood2_5.p3d",
            "Wall_Stone.p3d",
            "Wall_StoneD.p3d",
        ] {
            std::fs::write(walls.join(f), b"").unwrap();
        }

        // Fence: intact -> damaged, hole, other length, corner, pole (and not unrelated fences).
        let ind = model_variants(root.path(), r"dz\structures\walls\Wall_IndFnc_3.p3d");
        let names: Vec<&str> = ind.iter().map(|v| v.path.rsplit('\\').next().unwrap()).collect();
        assert_eq!(
            names,
            vec!["Wall_IndFnc_3_D.p3d", "Wall_IndFnc_3_Hole.p3d", "Wall_IndFnc_9.p3d", "Wall_IndFnc_Corner.p3d", "Wall_IndFnc_Pole.p3d"]
        );
        assert_eq!(ind[0].kind, VariantKind::Damaged);
        assert_eq!(ind[1].kind, VariantKind::Hole);

        // Bidirectional: holed fence finds the intact ones plus its own `_nolc` twin.
        let from_hole = model_variants(root.path(), r"dz\structures\walls\Wall_Fen1_5_Hole.p3d");
        let hole_names: Vec<&str> = from_hole.iter().map(|v| v.path.rsplit('\\').next().unwrap()).collect();
        assert_eq!(hole_names, vec!["Wall_Fen1_5.p3d", "Wall_Fen1_5_2.p3d", "Wall_Fen1_5_Hole_nolc.p3d"]);
        assert_eq!(from_hole[0].kind, VariantKind::Intact);
        assert_eq!(from_hole[2].kind, VariantKind::FreeHeight);
        assert_eq!(from_hole[2].label, "NoLC");

        // `_nolc` model prefers `_nolc` variants.
        let from_nolc = model_variants(root.path(), r"dz\structures\walls\Wall_Fen1_5_nolc.p3d");
        assert!(from_nolc.iter().any(|v| v.path.ends_with("Wall_Fen1_5_Hole_nolc.p3d")));

        // Fused `D` suffix works both ways without mixing Wood1 with Wood2.
        let wood1 = model_variants(root.path(), r"dz\structures\walls\Wall_Wood1_5.p3d");
        assert_eq!(wood1.len(), 1);
        assert!(wood1[0].path.ends_with("Wall_Wood1D_5.p3d"));
        let stone_d = model_variants(root.path(), r"dz\structures\walls\Wall_StoneD.p3d");
        assert_eq!(stone_d.len(), 1);
        assert!(stone_d[0].path.ends_with("Wall_Stone.p3d"));

        // Houses: colour variant found, different house codes not mixed.
        let houses = root.path().join("dz/structures/houses");
        std::fs::create_dir_all(&houses).unwrap();
        for f in ["House_1W05.p3d", "House_1W05_Yellow.p3d", "House_1W06.p3d"] {
            std::fs::write(houses.join(f), b"").unwrap();
        }
        let h = model_variants(root.path(), r"dz\structures\houses\House_1W05.p3d");
        assert_eq!(h.len(), 1);
        assert!(h[0].path.ends_with("House_1W05_Yellow.p3d"));
        assert_eq!(h[0].kind, VariantKind::Color);
        assert_eq!(h[0].label, "Yellow");

        // Numbered rock series.
        let rocks = root.path().join("dz/rocks");
        std::fs::create_dir_all(&rocks).unwrap();
        for f in ["rock_monolith1.p3d", "rock_monolith2.p3d", "rock_monolith3.p3d", "rock_spike1.p3d"] {
            std::fs::write(rocks.join(f), b"").unwrap();
        }
        let r = model_variants(root.path(), r"dz\rocks\rock_monolith1.p3d");
        let rnames: Vec<&str> = r.iter().map(|v| v.path.rsplit('\\').next().unwrap()).collect();
        assert_eq!(rnames, vec!["rock_monolith2.p3d", "rock_monolith3.p3d"]);
    }
}
