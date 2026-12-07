//! Kits: bridges made of one's own models. A kit is a few parts made from FBX, OBJ or glTF
//! files (see `model_import`), each a P3D model with its pictures and materials:
//!
//! - `span`: a length of bridge with its road on top, laid along z. Its road ends (LB, PB at
//!   the start, LE, PE at the end) say how long it is, how wide its road is and how high.
//!   Spans are laid one after another along the bridge, stretched a little so a whole number
//!   of them fills it, and bent to follow its road.
//! - `end` (may be left out): where the bridge meets the bank, its start (LB, PB) on the bank
//!   and its end (LE, PE) where the first span begins. One is laid at each end of the bridge,
//!   the far one turned round.
//! - `pier` (may be left out): what holds the spans up, drawn in the same place as the span
//!   (under the same road height). One stands where two spans meet; its lower two thirds are
//!   stretched down to the ground.
//!
//! Parts are made as wide as the road of the bridge. Their collision is made again for each
//! placed part from the points of its convex parts, so it stays convex when a part is bent.
//!
//! A kit is one file, `<name>-<hash>.dzkit`, kept in the user's library and copied into the
//! project (`pictures::keep`, folder `kits\`) when a bridge takes it. A bridge names it as
//! `kit:<file name>`; versions that do not know kits make such a bridge of beams.
//!
//! In the file, the parts' files are named under `kit\`; a build puts them with the other
//! generated models of the map, named after the kit.

use super::junction::Image;
use super::structure::{up, Ground, Run, V};
use super::{Layout, Piece, RoadNet};
use crate::model_import::{self, hull, p3d};
use anyhow::{bail, Context, Result};
use forest_core::mlod::{self, Lod, Model};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

/// Extension of a kit's file.
pub const EXTENSION: &str = "dzkit";
/// Folder of kits in the project folder and in the user's library.
pub const DIR: &str = "kits";
/// How a bridge names its kit: `kit:<file name>`.
pub const PREFIX: &str = "kit:";
/// The parts of a bridge kit.
pub const ROLES: [&str; 3] = ["span", "end", "pier"];
/// Roadway textures a kit may take (of `dz\surfaces\data\roadway`): id and name.
pub const SURFACES: &[(&str, &str)] = &[
    ("concrete_ext", "Concrete"),
    ("asphalt_ext", "Asphalt"),
    ("stone_ext", "Stone"),
    ("wood_planks_ext", "Wooden planks"),
    ("metal_thick_ext", "Thick metal"),
    ("gravel_large_ext", "Gravel"),
];
/// What stops a bullet (materials of `dz\data\data\penetration`): id and name.
pub const PENETRATIONS: &[(&str, &str)] = &[("concrete", "Concrete"), ("bricks", "Bricks"), ("granite", "Stone"), ("wood", "Wood"), ("iron", "Iron"), ("metalplate", "Metal plate")];
/// Folder the parts' files are named under inside a kit.
const FOLDER: &str = "kit";
/// Start of a kit's file, with its version.
const MAGIC: &[u8; 8] = b"DZKIT\0\0\x01";

/// How the parts are made from their files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Roadway texture of `dz\surfaces\data\roadway`: what driving and walking on it sounds like.
    pub surface: String,
    /// Material of `dz\data\data\penetration`: what stops a bullet.
    pub penetration: String,
    /// Normal maps are as DirectX has them (Unreal), not OpenGL (Blender, glTF).
    pub normal_directx: bool,
    /// Further LODs made for parts whose files have none of their own.
    pub lods: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { surface: "concrete_ext".into(), penetration: "concrete".into(), normal_directx: false, lods: 2 }
    }
}

/// What a kit is, kept as text at the start of its file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub name: String,
    /// `bridge`.
    pub kind: String,
    /// The file each part was made from, by its role.
    pub sources: BTreeMap<String, String>,
    pub settings: Settings,
    /// Height of the road in the parts' models, m.
    pub level: f32,
    /// Half the width of the span's road, m.
    pub half: f32,
    /// What was made up or left out when it was made, said plainly.
    pub warnings: Vec<String>,
}

/// A kit: its parts, and their pictures and materials by their path under `kit\`.
#[derive(Clone, Debug, Default)]
pub struct Kit {
    pub manifest: Manifest,
    pub parts: BTreeMap<String, Model>,
    pub pictures: Vec<(String, Arc<Image>)>,
    pub materials: Vec<(String, String)>,
}

/// The road ends of a part: the middle of its start (LB, PB) and of its end (LE, PE), and half
/// its width.
struct Ends {
    start: [f32; 3],
    end: [f32; 3],
    half: f32,
}

fn ends(m: &Model) -> Option<Ends> {
    let memory = m.lod(mlod::LOD_MEMORY)?;
    let centres = memory.selection_centres();
    let get = |n: &str| centres.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|c| c.1);
    let (lb, pb, le, pe) = (get("LB")?, get("PB")?, get("LE")?, get("PE")?);
    let mid = |a: [f32; 3], b: [f32; 3]| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5];
    let half = ((pb[0] - lb[0]).abs() + (pe[0] - le[0]).abs()) * 0.25;
    Some(Ends { start: mid(lb, pb), end: mid(le, pe), half })
}

impl Kit {
    /// Makes a bridge kit called `name` from the files of its parts, by role.
    pub fn make(name: &str, sources: &[(&str, &Path)], settings: &Settings) -> Result<Kit> {
        let mut scenes = Vec::new();
        for (role, file) in sources {
            if !ROLES.contains(role) {
                bail!("{role} is not a part of a bridge kit ({})", ROLES.join(", "));
            }
            scenes.push((role.to_string(), file.to_string_lossy().to_string(), model_import::read(file).with_context(|| file.display().to_string())?));
        }
        Kit::from_scenes(name, &scenes, settings)
    }

    /// The same from the scenes read from the files: role, file and scene.
    pub fn from_scenes(name: &str, scenes: &[(String, String, model_import::Scene)], settings: &Settings) -> Result<Kit> {
        let Some((_, _, span)) = scenes.iter().find(|s| s.0 == "span") else { bail!("A bridge kit needs a span") };
        // All parts turned as the span is, so they stay where they were drawn.
        let turn = p3d::across(span);
        let mut kit = Kit { manifest: Manifest { name: name.into(), kind: "bridge".into(), settings: settings.clone(), ..Default::default() }, ..Default::default() };
        for (role, file, scene) in scenes {
            let o = p3d::Options {
                folder: FOLDER.into(),
                name: role.clone(),
                road: role != "pier",
                surface: settings.surface.clone(),
                penetration: settings.penetration.clone(),
                normal_directx: settings.normal_directx,
                lods: settings.lods,
                turn: Some(turn),
                ..Default::default()
            };
            let built = p3d::build(scene, &o).with_context(|| format!("{role}: {file}"))?;
            kit.manifest.warnings.extend(built.warnings.iter().map(|w| format!("{role}: {w}")));
            kit.manifest.sources.insert(role.clone(), file.clone());
            kit.pictures.extend(built.pictures);
            kit.materials.extend(built.materials);
            kit.parts.insert(role.clone(), built.model);
        }
        let span = ends(&kit.parts["span"]).context("The span has no road ends")?;
        if span.end[2] - span.start[2] < 0.5 {
            bail!("The span is too short: its road ends are less than half a metre apart");
        }
        kit.manifest.level = (span.start[1] + span.end[1]) * 0.5;
        kit.manifest.half = span.half.max(0.5);
        Ok(kit)
    }

    /// The kit as the bytes of its file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        let manifest = serde_json::to_vec(&self.manifest).unwrap_or_default();
        out.extend((manifest.len() as u32).to_le_bytes());
        out.extend(manifest);
        let mut entries: Vec<(String, Vec<u8>)> = self.parts.iter().map(|(role, m)| (format!("{role}.p3d"), m.write())).collect();
        for (path, image) in &self.pictures {
            let mut png = Vec::new();
            if let Some(i) = image::RgbaImage::from_raw(image.width, image.height, image.rgba.clone()) {
                let _ = i.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
            }
            entries.push((path.clone(), png));
        }
        entries.extend(self.materials.iter().map(|(path, text)| (path.clone(), text.as_bytes().to_vec())));
        out.extend((entries.len() as u32).to_le_bytes());
        for (name, data) in entries {
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(name.as_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(data);
        }
        out
    }

    /// Only what a kit is, read from the start of its file.
    pub fn manifest(bytes: &[u8]) -> Result<Manifest> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(8)? != MAGIC {
            bail!("Not a kit of this version");
        }
        let n = r.u32()? as usize;
        Ok(serde_json::from_slice(r.take(n)?)?)
    }

    /// The kit in the bytes of its file, its pictures no bigger than `most` on a side.
    pub fn from_bytes(bytes: &[u8], most: u32) -> Result<Kit> {
        let manifest = Kit::manifest(bytes)?;
        let mut r = Reader { bytes, at: 0 };
        r.take(8)?;
        let n = r.u32()? as usize;
        r.take(n)?;
        let mut kit = Kit { manifest, ..Default::default() };
        for _ in 0..r.u32()? {
            let n = r.u16()? as usize;
            let name = String::from_utf8_lossy(r.take(n)?).to_string();
            let n = r.u32()? as usize;
            let data = r.take(n)?;
            let lower = name.to_ascii_lowercase();
            if let Some(role) = lower.strip_suffix(".p3d") {
                kit.parts.insert(role.to_string(), Model::read(data).map_err(anyhow::Error::msg).with_context(|| name.clone())?);
            } else if lower.ends_with(".paa") {
                let image = model_import::decode_image(data).with_context(|| name.clone())?;
                kit.pictures.push((name, smaller(image, most)));
            } else if lower.ends_with(".rvmat") {
                kit.materials.push((name, String::from_utf8_lossy(data).to_string()));
            }
        }
        if !kit.parts.contains_key("span") {
            bail!("The kit has no span");
        }
        Ok(kit)
    }

    /// The name the kit's file is kept by: after its name and contents.
    pub fn keep(&self, pictures: &mut crate::pictures::Pictures) -> String {
        crate::pictures::keep(pictures, &self.manifest.name, EXTENSION, self.to_bytes())
    }
}

/// `image` made no bigger than `most` on a side.
fn smaller(image: Arc<Image>, most: u32) -> Arc<Image> {
    if image.width <= most && image.height <= most {
        return image;
    }
    let Some(i) = image::RgbaImage::from_raw(image.width, image.height, image.rgba.clone()) else { return image };
    let k = (image.width.max(image.height) / most).max(1);
    let (w, h) = ((image.width / k).max(1), (image.height / k).max(1));
    let i = image::imageops::resize(&i, w, h, image::imageops::FilterType::Triangle);
    Arc::new(Image { width: w, height: h, rgba: i.into_raw() })
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let s = self.bytes.get(self.at..self.at + n).context("The kit's file ends too soon")?;
        self.at += n;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
}

/// The kit file a bridge kind names, if it is one.
pub fn name_in(kind: &str) -> Option<&str> {
    kind.strip_prefix(PREFIX).filter(|n| !n.is_empty())
}

/// The kits the bridges of a network take, by their name in the project.
pub fn used(net: &RoadNet) -> BTreeSet<String> {
    net.edges.iter().filter_map(|e| e.bridge.as_ref()).filter_map(|b| name_in(&b.kind)).map(str::to_string).collect()
}

/// The kits in the library folder `dir`: their file names and what they are, by name.
pub fn library(dir: &Path) -> Vec<(String, Manifest)> {
    let mut out: Vec<(String, Manifest)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION)))
        .filter_map(|e| Some((e.file_name().to_string_lossy().to_string(), Kit::manifest(&std::fs::read(e.path()).ok()?).ok()?)))
        .collect();
    out.sort_by(|a, b| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()).then(a.0.cmp(&b.0)));
    out
}

/// Puts the kit into the library folder `dir` and gives its file name.
pub fn save_to_library(kit: &Kit, dir: &Path) -> Result<String> {
    let mut files = crate::pictures::Pictures::new();
    let name = kit.keep(&mut files);
    std::fs::create_dir_all(dir)?;
    crate::fsutil::atomic_write(&dir.join(&name), &files[&name])?;
    Ok(name)
}

/// Copies the kit file `name` of the library folder `dir` into the project's files and gives
/// the kind a bridge takes it by.
pub fn take_from_library(pictures: &mut crate::pictures::Pictures, dir: &Path, name: &str) -> Result<String> {
    if !pictures.contains_key(name) {
        let bytes = std::fs::read(dir.join(name)).with_context(|| name.to_string())?;
        Kit::manifest(&bytes)?;
        pictures.insert(name.to_string(), Arc::new(bytes));
    }
    Ok(format!("{PREFIX}{name}"))
}

/// A short straight bridge over a dip, made of the bridge kind `kind` or of `kit`, to show
/// what it looks like: its models, standing around the middle of the map.
pub fn sample(kind: &str, kit: Option<Arc<Kit>>) -> Vec<Piece> {
    let (length, depth) = match &kit {
        Some(k) => {
            let long = |role: &str| k.parts.get(role).and_then(ends).map_or(0.0, |e| (e.end[2] - e.start[2]) as f64);
            ((long("end") * 2.0 + long("span") * 3.0).max(12.0), k.manifest.level as f64 + 2.0)
        }
        None => (60.0, 8.0),
    };
    let mut h = crate::terrain::Heightmap::new(64, 16, 4.0, 50.0);
    let (from, middle) = (8.0, 8.0 + length * 0.5);
    for j in 0..16 {
        for i in 0..64 {
            let x = (i as f64 * 4.0 - middle) / (length * 0.5 - 4.0).max(2.0);
            h.set(i, j, (50.0 - (1.0 - x * x).max(0.0).sqrt() * depth) as f32);
        }
    }
    let mut net = RoadNet::default();
    let a = net.add_node([from as f32, 32.0]);
    let b = net.add_node([(from + length) as f32, 32.0]);
    net.connect(a, b, "asf2");
    let textures = super::junction::Textures::new(Path::new(""));
    let kind = match kit {
        Some(k) => {
            textures.put_kit("sample", k);
            format!("{PREFIX}sample")
        }
        None => kind.to_string(),
    };
    net.edges.iter_mut().for_each(|e| e.bridge = Some(super::bridge::Bridge { kind: kind.clone(), ..super::bridge::Bridge::new(&kind) }));
    let styles = super::styles(None, &net);
    let ground = Ground::around(&net, &super::layout(&net, &styles), &h);
    super::pieces(&net, &styles, Some(&textures), &ground, "sample").into_iter().filter(|p| p.height.is_some()).collect()
}

/// How the parts of a kit are laid along one bridge.
pub struct Laying<'a> {
    pub run: &'a Run,
    pub lay: &'a Layout,
    pub ground: &'a Ground,
    /// Half the width of the bridge's road, m.
    pub half: f64,
    /// The `map` property of its road.
    pub map: String,
    /// The folder of generated models, `<map>\generated_roads`.
    pub folder: String,
    /// Where piers may stand: clear of the roads under the bridge.
    pub free: &'a dyn Fn(f64) -> bool,
}

/// The models of one bridge made of `kit` (whose file is called `name`).
pub fn bridge(kit: &Kit, name: &str, l: &Laying) -> Vec<Piece> {
    let Some(span) = kit.parts.get("span") else { return Vec::new() };
    let Some(se) = ends(span) else { return Vec::new() };
    let level = kit.manifest.level as f64;
    let sx = l.half / (kit.manifest.half as f64).max(0.1);
    let length = l.run.length;
    let tag = format!("k{:08x}", super::fnv(name.as_bytes()) as u32);
    let mut out = Vec::new();
    let mut lay_part = |model: &Model, place: &dyn Fn([f32; 3]) -> V| {
        if let Some(p) = placed(model, place, kit, &tag, l) {
            out.push(p);
        }
    };
    let floor = |t: f64, d: f64| l.run.floor(l.lay, l.ground, t, d.clamp(-l.half, l.half));
    let point = |t: f64, d: f64, y: f64| up(l.run.beside(l.lay, t, d), y);

    // The ends: no longer than half the bridge each.
    let end = kit.parts.get("end").and_then(|m| Some((m, ends(m)?)));
    let mut reach = 0.0;
    if let Some((m, e)) = &end {
        let long = (e.end[2] - e.start[2]).max(0.1) as f64;
        let k = (length * 0.5 / long).min(1.0);
        reach = long * k;
        let (z0, ey) = (e.start[2] as f64, level);
        lay_part(m, &|p| {
            let t = (p[2] as f64 - z0) * k;
            let d = -p[0] as f64 * sx;
            point(t, d, floor(t, d) + p[1] as f64 - ey)
        });
        lay_part(m, &|p| {
            let t = length - (p[2] as f64 - z0) * k;
            let d = p[0] as f64 * sx;
            point(t, d, floor(t, d) + p[1] as f64 - ey)
        });
    }

    // The spans, stretched so a whole number of them fills what is left.
    let (a, z) = (reach, length - reach);
    if z - a < 0.1 {
        return out;
    }
    let long = (se.end[2] - se.start[2]) as f64;
    let n = ((z - a) / long).round().max(1.0) as usize;
    let step = (z - a) / n as f64;
    let k = step / long;
    let z0 = se.start[2] as f64;
    for i in 0..n {
        let from = a + step * i as f64;
        lay_part(span, &|p| {
            let t = from + (p[2] as f64 - z0) * k;
            let d = -p[0] as f64 * sx;
            point(t, d, floor(t, d) + p[1] as f64 - level)
        });
    }

    // A pier where two spans meet, and where a span meets an end.
    let Some(pier) = kit.parts.get("pier") else { return out };
    let Some((lo, hi)) = pier.visual().and_then(Lod::bounds) else { return out };
    let (bottom, top) = (lo[1] as f64, hi[1] as f64);
    let keep = top - (top - bottom) / 3.0;
    let zc = (lo[2] + hi[2]) as f64 * 0.5;
    let joints = (if end.is_some() { 0..=n } else { 1..=n - 1 }).map(|i| a + step * i as f64);
    for t in joints.filter(|&t| (l.free)(t)) {
        let deck = floor(t, 0.0) - level;
        // The lowest ground under the pier.
        let ground = [lo[0], 0.0, hi[0]]
            .iter()
            .flat_map(|&x| [lo[2], hi[2]].map(|z| l.ground.height(l.run.beside(l.lay, t + z as f64 - zc, -x as f64 * sx))))
            .fold(f64::MAX, f64::min);
        let (foot, neck) = (ground - 0.5, deck + keep);
        if neck - foot < 0.5 {
            continue;
        }
        lay_part(pier, &|p| {
            let y = p[1] as f64;
            let y = if y >= keep { deck + y } else { foot + (y - bottom) / (keep - bottom).max(1e-3) * (neck - foot) };
            point(t + p[2] as f64 - zc, -p[0] as f64 * sx, y)
        });
    }
    out
}

/// A part of a kit put where `place` puts its points, as a model of the map: drawn faces and
/// roads bent with it, convex parts made again from their bent points.
fn placed(m: &Model, place: &dyn Fn([f32; 3]) -> V, kit: &Kit, tag: &str, l: &Laying) -> Option<Piece> {
    let world: Vec<Vec<V>> = m.lods.iter().map(|lod| lod.points.iter().map(|p| place(p.0)).collect()).collect();
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for (lod, pts) in m.lods.iter().zip(&world) {
        if lod.is_visual() {
            for p in pts {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
    let local = |p: &V| [(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32, (p[2] - origin[2]) as f32];
    let rename = |path: &str| match path.get(..FOLDER.len() + 1) {
        Some(start) if start.eq_ignore_ascii_case(&format!("{FOLDER}\\")) => format!("{}\\{tag}_{}", l.folder, &path[FOLDER.len() + 1..]),
        _ => path.to_string(),
    };
    let mut lods = Vec::new();
    for (lod, pts) in m.lods.iter().zip(&world) {
        let solid = [mlod::LOD_GEOMETRY, mlod::LOD_VIEW, mlod::LOD_FIRE].iter().any(|r| (lod.resolution / r - 1.0).abs() < 0.01);
        let mut out = if solid { solid_again(lod, pts, &local) } else { bent(lod, pts, place, &local) };
        for f in &mut out.faces {
            f.texture = rename(&f.texture);
            f.material = rename(&f.material);
        }
        // The road it carries is the bridge's.
        if lod.property("map").is_some() {
            out.tags.retain(|(n, d)| !(n == "#Property#" && d.len() >= 3 && d[..3].eq_ignore_ascii_case(b"map") && d[3] == 0));
            out.set_property("map", &l.map);
        }
        lods.push(out);
    }
    let model = Model { lods };
    let used: BTreeSet<&str> = model.lods.iter().flat_map(|l| &l.faces).flat_map(|f| [f.texture.as_str(), f.material.as_str()]).collect();
    let materials: Vec<(String, String)> = kit
        .materials
        .iter()
        .map(|(path, text)| (rename(path), text.replace(&format!("\"{FOLDER}\\"), &format!("\"{}\\{tag}_", l.folder))))
        .filter(|(path, _)| used.contains(path.as_str()))
        .collect();
    // Pictures the faces or their materials name.
    let named: String = materials.iter().map(|m| m.1.to_ascii_lowercase()).collect();
    let textures = kit
        .pictures
        .iter()
        .map(|(path, image)| (rename(path), image.clone()))
        .filter(|(path, _)| used.contains(path.as_str()) || named.contains(&path.to_ascii_lowercase()))
        .collect();
    Some(Piece { origin: [origin[0] as f32, origin[2] as f32], height: Some(origin[1] as f32), underground: false, model, textures, materials, over_roads: false, part: super::packing::Part::Bridges })
}

/// A LOD of faces with its points moved: its normals turned as the space around each point is.
fn bent(lod: &Lod, pts: &[V], place: &dyn Fn([f32; 3]) -> V, local: &dyn Fn(&V) -> [f32; 3]) -> Lod {
    let mut out = lod.clone();
    for (p, w) in out.points.iter_mut().zip(pts) {
        p.0 = local(w);
    }
    if lod.faces.is_empty() {
        return out;
    }
    // How the space around each point is turned and stretched: its cofactors, by which normals go.
    let mut turned: Vec<Option<[V; 3]>> = vec![None; lod.points.len()];
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut known: std::collections::HashMap<[u32; 3], u32> = std::collections::HashMap::new();
    for f in &mut out.faces {
        for v in &mut f.vertices[..f.count.min(4) as usize] {
            let at = v.point as usize;
            let cof = *turned[at].get_or_insert_with(|| cofactors(lod.points[at].0, pts[at], place));
            let n = lod.normals.get(v.normal as usize).copied().unwrap_or([0.0, 1.0, 0.0]).map(f64::from);
            let m = [0, 1, 2].map(|r| cof[r][0] * n[0] + cof[r][1] * n[1] + cof[r][2] * n[2]);
            let len = (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
            let m = if len > 1e-12 { m.map(|c| (c / len) as f32) } else { n.map(|c| c as f32) };
            let key = m.map(f32::to_bits);
            v.normal = *known.entry(key).or_insert_with(|| {
                normals.push(m);
                normals.len() as u32 - 1
            });
        }
    }
    out.normals = normals;
    out
}

/// The cofactor matrix of how `place` moves the space around `p` (which it puts at `at`).
fn cofactors(p: [f32; 3], at: V, place: &dyn Fn([f32; 3]) -> V) -> [V; 3] {
    const H: f32 = 0.05;
    let col = |k: usize| {
        let mut q = p;
        q[k] += H;
        let w = place(q);
        [0, 1, 2].map(|r| (w[r] - at[r]) / H as f64)
    };
    let (a, b, c) = (col(0), col(1), col(2));
    // Rows of the cofactor matrix are the crosses of the other two columns.
    let x = |u: V, v: V| [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let (ra, rb, rc) = (x(b, c), x(c, a), x(a, b));
    // cof[r][k]: row r of the result, by the k-th part of the normal.
    [[ra[0], rb[0], rc[0]], [ra[1], rb[1], rc[1]], [ra[2], rb[2], rc[2]]]
}

/// A LOD of convex parts made again from where their points went, so each is still convex.
fn solid_again(lod: &Lod, pts: &[V], local: &dyn Fn(&V) -> [f32; 3]) -> Lod {
    let mut parts = Vec::new();
    let mut material = String::new();
    let points = lod.points.len();
    for (_, data) in lod.selections().filter(|(n, _)| n.to_ascii_lowercase().starts_with("component")) {
        let chosen: Vec<[f32; 3]> = (0..points).filter(|&i| data[i] != 0).map(|i| local(&pts[i])).collect();
        if let Some(f) = lod.faces.iter().zip(&data[points..]).find(|(_, w)| **w != 0) {
            material = f.0.material.clone();
        }
        // A part flattened where it was put has no collision there.
        parts.extend(hull::hull(&chosen));
    }
    let mut out = p3d::solid_lod(lod.resolution, &parts, &material);
    out.tags.extend(lod.tags.iter().filter(|(n, _)| n == "#Property#").cloned());
    let mass: f32 = lod.tags.iter().find(|(n, _)| n == "#Mass#").map_or(0.0, |(_, d)| d.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).sum());
    if mass > 0.0 {
        out.add_mass(mass);
    }
    out.add_uv_set();
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model_import::p3d::tests::cuboid;
    use crate::model_import::Scene;

    fn scene(boxes: &[(&str, [f32; 3], [f32; 3])]) -> Scene {
        // Given in the model's space: z of the file is -z of the model.
        let mut s = Scene::default();
        for (n, lo, hi) in boxes {
            s.meshes.push(cuboid(n, [lo[0], lo[1], -hi[2]], [hi[0], hi[1], -lo[2]], crate::model_import::NO_MATERIAL));
        }
        s
    }

    /// A kit of a 10 m span with its road 4 m up, a 3 m end and a pier.
    pub(crate) fn test_kit() -> Kit {
        let span = scene(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 10.0]), ("rail_l", [-3.0, 4.0, 0.0], [-2.8, 5.0, 10.0])]);
        let end = scene(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 3.0]), ("wall", [-3.5, 0.0, 0.0], [3.5, 3.6, 1.0])]);
        let pier = scene(&[("pier", [-2.0, 0.0, -0.5], [2.0, 3.6, 0.5])]);
        let scenes = [("span", span), ("end", end), ("pier", pier)].map(|(r, s)| (r.to_string(), format!("{r}.fbx"), s));
        Kit::from_scenes("Test bridge", &scenes, &Settings::default()).unwrap()
    }

    #[test]
    fn samples_show_kits_and_the_kinds_of_bridges() {
        let kit = sample("", Some(Arc::new(test_kit())));
        // Two ends, three spans and piers.
        assert!(kit.len() >= 6, "{}", kit.len());
        assert!(kit.iter().all(|p| p.model.lods.iter().flat_map(|l| &l.faces).all(|f| !f.material.starts_with("kit\\"))));
        for k in super::super::bridge::KINDS {
            assert!(!sample(k.id, None).is_empty(), "{}", k.id);
        }
    }

    #[test]
    fn a_kit_is_made_and_read_back_from_its_file() {
        let d = tempfile::tempdir().unwrap();
        let kit = test_kit();
        assert_eq!(kit.manifest.level, 4.0);
        assert!((kit.manifest.half - 3.0).abs() < 0.01, "{}", kit.manifest.half);
        assert_eq!(kit.parts.len(), 3);
        assert_eq!(kit.manifest.sources["pier"], "pier.fbx");
        let bytes = kit.to_bytes();
        let back = Kit::from_bytes(&bytes, 4096).unwrap();
        assert_eq!(back.manifest, kit.manifest);
        assert_eq!(back.parts.keys().collect::<Vec<_>>(), kit.parts.keys().collect::<Vec<_>>());
        assert_eq!(back.parts["span"].write(), kit.parts["span"].write());
        assert_eq!(back.materials, kit.materials);
        assert_eq!(back.pictures.len(), kit.pictures.len());
        assert!(Kit::from_bytes(&bytes[..bytes.len() - 3], 4096).is_err());
        assert!(Kit::from_bytes(b"something else", 4096).is_err());
        // In the library and from there in the project.
        let lib = d.path().join("library");
        let name = save_to_library(&kit, &lib).unwrap();
        assert!(name.starts_with("Test_bridge-") && name.ends_with(".dzkit"), "{name}");
        let listed = library(&lib);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].1.name, "Test bridge");
        let mut files = crate::pictures::Pictures::new();
        let kind = take_from_library(&mut files, &lib, &name).unwrap();
        assert_eq!(name_in(&kind), Some(name.as_str()));
        assert_eq!(files[&name].as_slice(), bytes.as_slice());
    }
}
