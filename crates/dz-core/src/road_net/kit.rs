//! Kits: bridges and tunnels made of one's own models. A kit is a few parts made from FBX, OBJ
//! or glTF files (see `model_import`), each a P3D model with its pictures and materials.
//!
//! A bridge kit has these parts:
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
//! A tunnel kit has these:
//!
//! - `tube`: a length of tunnel with its road inside, laid along z with the same road ends as a
//!   span. Tubes are laid one after another through the hill, stretched and bent the same way.
//!   Seen along it, its outline is the tunnel's: the ground is taken out and put back round it
//!   (`tunnel`), so it is kept with the kit (`Manifest::outline`) and with the tunnel.
//! - `portal` (may be left out): the entrance, its start (LB, PB) outside and its end (LE, PE)
//!   where the first tube begins. One at each end, the far one turned round; without it the
//!   tunnel gets a wall of its own there.
//!
//! Parts are made as wide as the road of the bridge. Their collision is made again for each
//! placed part from the points of its convex parts, so it stays convex when a part is bent.
//!
//! A part may also be a P3D model as Object Builder saves it (MLOD): its LODs are kept, and what
//! it lacks is made (`model_import::adopt`).
//!
//! A kit is one file, `<name>-<hash>.dzkit`, kept in the user's library and copied into the
//! project (`pictures::keep`, folder `kits\`) when a bridge or tunnel takes it. They name it as
//! `kit:<file name>`; versions that do not know kits make such a bridge of beams and such a
//! tunnel vaulted.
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
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

/// Extension of a kit's file.
pub const EXTENSION: &str = "dzkit";
/// Folder of kits in the project folder and in the user's library.
pub const DIR: &str = "kits";
/// How a bridge or tunnel names its kit: `kit:<file name>`.
pub const PREFIX: &str = "kit:";
/// What kits are for: id, name and their parts, the first of which a kit cannot be without.
pub const KINDS: &[(&str, &str, &[&str])] = &[("bridge", "Bridge", &["span", "end", "pier"]), ("tunnel", "Tunnel", &["tube", "portal"])];

/// The parts of a kit of `kind` (`bridge` or `tunnel`).
pub fn roles(kind: &str) -> &'static [&'static str] {
    KINDS.iter().find(|k| k.0 == kind).unwrap_or(&KINDS[0]).2
}

/// The part a kit of `kind` is laid of again and again: the span or the tube.
pub fn main_part(kind: &str) -> &'static str {
    roles(kind)[0]
}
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

/// The file types a part may be made from, by extension.
pub const PART_EXTENSIONS: &[&str] = &["fbx", "obj", "gltf", "glb", "p3d"];

/// What the file of a part holds.
#[derive(Clone, Debug)]
pub enum Source {
    /// A model of another program (FBX, OBJ, glTF).
    Scene(model_import::Scene),
    /// A P3D model as Object Builder saves it (MLOD).
    Mlod(Model),
}

impl Source {
    /// Reads a part's file, by its extension.
    pub fn read(path: &Path) -> Result<Source> {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("p3d")) {
            return Ok(Source::Mlod(model_import::adopt::read(&std::fs::read(path)?)?));
        }
        Ok(Source::Scene(model_import::read(path)?))
    }
}

/// The narrowest and widest road a part may have before the kit warns that its model is most
/// likely not in metres, m.
const WIDEST: (f32, f32) = (2.5, 40.0);
/// The lowest a tube may be over its road before the kit warns the same, m.
const LOWEST_TUBE: f32 = 3.5;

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
    /// How many times bigger the parts are made than in their files, for models not made in
    /// metres (1 metre to 1 unit of the file).
    pub scale: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { surface: "concrete_ext".into(), penetration: "concrete".into(), normal_directx: false, lods: 2, scale: 1.0 }
    }
}

/// What a kit is, kept as text at the start of its file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub name: String,
    /// One of `KINDS`; empty for a bridge.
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
    /// Of a tunnel kit: its tube seen along it, from its left foot over the top to its right
    /// one, as halves of the road's width to the left and metres over the road.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<[f32; 2]>,
}

impl Manifest {
    /// Whether it is a tunnel kit.
    pub fn tunnel(&self) -> bool {
        self.kind == "tunnel"
    }
    /// What it is for: `bridge` or `tunnel`.
    pub fn kind(&self) -> &'static str {
        if self.tunnel() { "tunnel" } else { "bridge" }
    }
}

/// A kit: its parts, and their pictures and materials by their path under `kit\`.
#[derive(Clone, Debug, Default)]
pub struct Kit {
    pub manifest: Manifest,
    pub parts: BTreeMap<String, Model>,
    pub pictures: Vec<(String, Arc<Image>)>,
    pub materials: Vec<(String, String)>,
}

/// Pictures, and then materials, that are the same in several parts kept once: parts made of
/// the same material in their files get pictures of their own names, but the same pixels.
fn share(kit: &mut Kit) {
    let mut moved: HashMap<String, String> = HashMap::new();
    let mut kept: Vec<(String, Arc<Image>)> = Vec::new();
    for (path, image) in std::mem::take(&mut kit.pictures) {
        match kept.iter().find(|(_, k)| k.width == image.width && k.height == image.height && k.rgba == image.rgba) {
            Some((first, _)) => {
                moved.insert(path, first.clone());
            }
            None => kept.push((path, image)),
        }
    }
    kit.pictures = kept;
    let mut materials: Vec<(String, String)> = Vec::new();
    for (path, mut text) in std::mem::take(&mut kit.materials) {
        for (from, to) in &moved {
            text = text.replace(from.as_str(), to);
        }
        match materials.iter().find(|(_, t)| *t == text) {
            Some((first, _)) => {
                moved.insert(path, first.clone());
            }
            None => materials.push((path, text)),
        }
    }
    kit.materials = materials;
    if moved.is_empty() {
        return;
    }
    for lod in kit.parts.values_mut().flat_map(|m| m.lods.iter_mut()) {
        for f in &mut lod.faces {
            if let Some(to) = moved.get(&f.texture) {
                f.texture = to.clone();
            }
            if let Some(to) = moved.get(&f.material) {
                f.material = to.clone();
            }
        }
    }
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
    /// Makes a kit of `kind` (`bridge` or `tunnel`) called `name` from the files of its parts, by
    /// role: FBX, OBJ, glTF or P3D (MLOD), whose own files are read from the work drive `root`.
    pub fn make(name: &str, kind: &str, sources: &[(&str, &Path)], settings: &Settings, root: Option<&Path>) -> Result<Kit> {
        let mut parts = Vec::new();
        for (role, file) in sources {
            if !roles(kind).contains(role) {
                bail!("{role} is not a part of a {kind} kit ({})", roles(kind).join(", "));
            }
            parts.push((role.to_string(), file.to_string_lossy().to_string(), Source::read(file).with_context(|| file.display().to_string())?));
        }
        Kit::from_parts(name, kind, &parts, settings, root)
    }

    /// The same from scenes read from files: role, file and scene.
    pub fn from_scenes(name: &str, kind: &str, scenes: &[(String, String, model_import::Scene)], settings: &Settings) -> Result<Kit> {
        let parts: Vec<(String, String, Source)> = scenes.iter().map(|(r, f, s)| (r.clone(), f.clone(), Source::Scene(s.clone()))).collect();
        Kit::from_parts(name, kind, &parts, settings, None)
    }

    /// The same from what the files hold: role, file and what it holds.
    pub fn from_parts(name: &str, kind: &str, parts: &[(String, String, Source)], settings: &Settings, root: Option<&Path>) -> Result<Kit> {
        let kind = if kind == "tunnel" { "tunnel" } else { "bridge" };
        let main = main_part(kind);
        let scale = if settings.scale.is_finite() && settings.scale > 0.0 { settings.scale } else { 1.0 };
        let scaled: Vec<(String, String, Source)>;
        let parts = if scale == 1.0 {
            parts
        } else {
            scaled = parts
                .iter()
                .map(|(r, f, s)| {
                    let s = match s {
                        Source::Scene(s) => Source::Scene({
                            let mut s = s.clone();
                            s.scale(scale);
                            s
                        }),
                        Source::Mlod(m) => Source::Mlod({
                            let mut m = m.clone();
                            model_import::adopt::scale(&mut m, scale);
                            m
                        }),
                    };
                    (r.clone(), f.clone(), s)
                })
                .collect();
            &scaled[..]
        };
        let Some((_, _, first)) = parts.iter().find(|s| s.0 == main) else { bail!("A {kind} kit needs a {main}") };
        // All parts turned as the main one is, so they stay where they were drawn.
        let turn = match first {
            Source::Scene(s) => p3d::across(s, kind == "tunnel"),
            Source::Mlod(m) => model_import::adopt::across(m, kind == "tunnel"),
        };
        let mut kit = Kit { manifest: Manifest { name: name.into(), kind: kind.into(), settings: settings.clone(), ..Default::default() }, ..Default::default() };
        for (role, file, source) in parts {
            let o = p3d::Options {
                folder: FOLDER.into(),
                name: role.clone(),
                road: role != "pier",
                surface: settings.surface.clone(),
                penetration: settings.penetration.clone(),
                normal_directx: settings.normal_directx,
                lods: settings.lods,
                turn: Some(turn),
                inside: kind == "tunnel",
                ..Default::default()
            };
            let built = match source {
                Source::Scene(scene) => p3d::build(scene, &o),
                Source::Mlod(m) => model_import::adopt::adopt(m.clone(), &o, root),
            }
            .with_context(|| format!("{role}: {file}"))?;
            kit.manifest.warnings.extend(built.warnings.iter().map(|w| format!("{role}: {w}")));
            kit.manifest.sources.insert(role.clone(), file.clone());
            kit.pictures.extend(built.pictures);
            kit.materials.extend(built.materials);
            kit.parts.insert(role.clone(), built.model);
        }
        share(&mut kit);
        let span = ends(&kit.parts[main]).with_context(|| format!("The {main} has no road ends"))?;
        if span.end[2] - span.start[2] < 0.5 {
            bail!("The {main} is too short: its road ends are less than half a metre apart");
        }
        // A road this narrow or wide is most likely of a model not made in metres.
        let wide = span.half * 2.0;
        if !(WIDEST.0..=WIDEST.1).contains(&wide) {
            let set = scale * 7.0 / wide.max(0.01);
            kit.manifest.warnings.push(format!("The road of the {main} is {wide:.1} m wide, so the model is most likely not in metres: set the Scale to about {set:.2} for a road 7 m wide"));
        }
        kit.manifest.level = (span.start[1] + span.end[1]) * 0.5;
        kit.manifest.half = span.half.max(0.5);
        if kit.manifest.tunnel() {
            kit.manifest.outline = outline(&kit.parts[main], kit.manifest.level, kit.manifest.half);
            if kit.manifest.outline.len() < 3 {
                bail!("The tube has nothing over its road");
            }
            let high = kit.manifest.outline.iter().map(|p| p[1]).fold(0.0, f32::max);
            if high < LOWEST_TUBE && (WIDEST.0..=WIDEST.1).contains(&wide) {
                let set = scale * 6.0 / high.max(0.01);
                kit.manifest.warnings.push(format!("The tube is only {high:.1} m high over its road, so the model is most likely not in metres: set the Scale to about {set:.2} for a tube 6 m high"));
            }
        }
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
        let main = main_part(kit.manifest.kind());
        if !kit.parts.contains_key(main) {
            bail!("The kit has no {main}");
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

/// The outline of a tube whose road is `level` metres up and `half` metres to each side, seen
/// along it: the top of all its drawn points, from its left foot (`FOOT` under the road) over to
/// its right one, as halves of its road's width to the left and metres over the road. Convex.
fn outline(m: &Model, level: f32, half: f32) -> Vec<[f32; 2]> {
    const FOOT: f64 = -0.3;
    let mut pts: Vec<[f64; 2]> = m.visual().map_or(&[][..], |l| &l.points[..]).iter().map(|p| [-p.0[0] as f64, (p.0[1] - level) as f64]).filter(|p| p[1] >= FOOT).collect();
    pts.sort_by(|a, b| b[0].total_cmp(&a[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    // The upper hull from the left (most x) over to the right: each turn goes anticlockwise.
    let mut top: Vec<[f64; 2]> = Vec::new();
    for p in pts {
        while top.len() >= 2 {
            let (a, b) = (top[top.len() - 2], top[top.len() - 1]);
            if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) <= 0.0 {
                top.pop();
            } else {
                break;
            }
        }
        top.push(p);
    }
    if top.len() < 2 || top[0][0] - top[top.len() - 1][0] < 0.5 {
        return Vec::new();
    }
    let (l, r) = (top[0][0], top[top.len() - 1][0]);
    let mut out = vec![[l, FOOT]];
    out.extend(top.into_iter().filter(|p| p[1] > FOOT + 0.01));
    out.push([r, FOOT]);
    out.dedup();
    out.iter().map(|p| [(p[0] / half as f64) as f32, p[1] as f32]).collect()
}

/// The kit file a bridge or tunnel kind names, if it is one.
pub fn name_in(kind: &str) -> Option<&str> {
    kind.strip_prefix(PREFIX).filter(|n| !n.is_empty())
}

/// The kits the bridges and tunnels of a network take, by their name in the project.
pub fn used(net: &RoadNet) -> BTreeSet<String> {
    let bridges = net.edges.iter().filter_map(|e| e.bridge.as_ref()).map(|b| b.kind.as_str());
    let tunnels = net.edges.iter().filter_map(|e| e.tunnel.as_ref()).map(|t| t.kind.as_str());
    bridges.chain(tunnels).filter_map(name_in).map(str::to_string).collect()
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

/// A short straight bridge over a dip or tunnel on flat ground (`tunnel`), made of the kind
/// `kind` or of `kit`, to show what it looks like: its models, standing around the middle of
/// the map. A kit says itself whether it is a bridge or a tunnel.
pub fn sample(tunnel: bool, kind: &str, kit: Option<Arc<Kit>>) -> Vec<Piece> {
    let tunnel = kit.as_ref().map_or(tunnel, |k| k.manifest.tunnel());
    let (length, depth) = match &kit {
        Some(k) => {
            let long = |role: &str| k.parts.get(role).and_then(ends).map_or(0.0, |e| (e.end[2] - e.start[2]) as f64);
            let [main, end] = [0, 1].map(|i| roles(k.manifest.kind())[i]);
            ((long(end) * 2.0 + long(main) * 3.0).max(12.0), k.manifest.level as f64 + 2.0)
        }
        None if tunnel => (40.0, 0.0),
        None => (60.0, 8.0),
    };
    // A tunnel stands on flat ground, so all of it is seen and no ground is taken out.
    let depth = if tunnel { 0.0 } else { depth };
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
    let outline = kit.as_ref().map(|k| k.manifest.outline.clone()).unwrap_or_default();
    let kind = match kit {
        Some(k) => {
            textures.put_kit("sample", k);
            format!("{PREFIX}sample")
        }
        None => kind.to_string(),
    };
    for e in &mut net.edges {
        if tunnel {
            e.tunnel = Some(super::tunnel::Tunnel { kind: kind.clone(), shape: outline.clone(), underground_trigger: false, ..super::tunnel::Tunnel::new(&kind) });
        } else {
            e.bridge = Some(super::bridge::Bridge { kind: kind.clone(), ..super::bridge::Bridge::new(&kind) });
        }
    }
    let styles = super::styles(None, &net);
    let ground = Ground::around(&net, &super::layout(&net, &styles), &h);
    super::pieces(&net, &styles, Some(&textures), &ground, "sample").into_iter().filter(|p| p.height.is_some()).collect()
}

/// How the parts of a kit are laid along one bridge or tunnel.
pub struct Laying<'a> {
    pub run: &'a Run,
    pub lay: &'a Layout,
    pub ground: &'a Ground,
    /// Half the width the road of the parts is stretched to, m.
    pub half: f64,
    /// What stands beside the road of the parts (walkways, railings): `None` stretches it with
    /// the road; `Some(m)` keeps its size and moves it out to the road's edge, and `m` further.
    pub beside: Option<f64>,
    /// How much lower than the road the parts are laid, m, so a road laid over them shows.
    pub sink: f64,
    /// The `map` property of its road.
    pub map: String,
    /// The folder of generated models, `<map>\generated_roads`.
    pub folder: String,
    /// Where piers may stand: clear of the roads under the bridge.
    pub free: &'a dyn Fn(f64) -> bool,
    /// Laid as a building (`class=house`), as tunnels are, so rain and the sun stay out.
    pub house: bool,
}

impl Laying<'_> {
    /// Where across the road a point `x` of a part of `kit` goes: its road stretched to `half`,
    /// and what is beside it as `beside` says.
    fn across(&self, kit: &Kit, x: f32) -> f64 {
        across(kit.manifest.half as f64, self.half, self.beside, x as f64)
    }
}

/// Where across the road a point `x` of a part whose road is `own` wide each side goes, laid on a
/// road `half` wide each side, with what is beside it as [`Laying::beside`] says.
fn across(own: f64, half: f64, beside: Option<f64>, x: f64) -> f64 {
    let own = own.max(0.1);
    match beside {
        Some(more) if x.abs() > own => x.signum() * (half + more + x.abs() - own),
        _ => x * half / own,
    }
}

/// Lays the part `end` at both ends of the road from `from` to `to` (the far one turned round)
/// and the part `middle` one after another between them, stretched so a whole number of them
/// fills it. Gives where parts meet: middle parts each other, and the ends when there are some.
#[allow(clippy::too_many_arguments)]
fn line_up(kit: &Kit, middle: &str, end: &str, from: f64, to: f64, tag: &str, l: &Laying, out: &mut Vec<Piece>) -> Vec<f64> {
    let Some((mid, me)) = kit.parts.get(middle).and_then(|m| Some((m, ends(m)?))) else { return Vec::new() };
    let level = kit.manifest.level as f64 + l.sink;
    let across = |x: f32| l.across(kit, x);
    let mut lay_part = |model: &Model, place: &dyn Fn([f32; 3]) -> V| {
        if let Some(p) = placed(model, place, kit, tag, l) {
            out.push(p);
        }
    };
    let floor = |t: f64, d: f64| l.run.floor(l.lay, l.ground, t, d.clamp(-l.half, l.half));
    let point = |t: f64, d: f64, y: f64| up(l.run.beside(l.lay, t, d), y);
    let length = to - from;

    // The ends: no longer than half the length each.
    let end = kit.parts.get(end).and_then(|m| Some((m, ends(m)?)));
    let mut reach = 0.0;
    if let Some((m, e)) = &end {
        let long = (e.end[2] - e.start[2]).max(0.1) as f64;
        let k = (length * 0.5 / long).min(1.0);
        reach = long * k;
        let z0 = e.start[2] as f64;
        lay_part(m, &|p| {
            let t = from + (p[2] as f64 - z0) * k;
            let d = -across(p[0]);
            point(t, d, floor(t, d) + p[1] as f64 - level)
        });
        lay_part(m, &|p| {
            let t = to - (p[2] as f64 - z0) * k;
            let d = across(p[0]);
            point(t, d, floor(t, d) + p[1] as f64 - level)
        });
    }

    // The middle parts, stretched so a whole number of them fills what is left.
    let (a, z) = (from + reach, to - reach);
    if z - a < 0.1 {
        return Vec::new();
    }
    let long = (me.end[2] - me.start[2]) as f64;
    let n = ((z - a) / long).round().max(1.0) as usize;
    let step = (z - a) / n as f64;
    let k = step / long;
    let z0 = me.start[2] as f64;
    for i in 0..n {
        let start = a + step * i as f64;
        lay_part(mid, &|p| {
            let t = start + (p[2] as f64 - z0) * k;
            let d = -across(p[0]);
            point(t, d, floor(t, d) + p[1] as f64 - level)
        });
    }
    (if end.is_some() { 0..=n } else { 1..=n - 1 }).map(|i| a + step * i as f64).collect()
}

/// The models of one bridge made of `kit` (whose file is called `name`).
pub fn bridge(kit: &Kit, name: &str, l: &Laying) -> Vec<Piece> {
    let tag = format!("k{:08x}", super::fnv(name.as_bytes()) as u32);
    let mut out = Vec::new();
    let joints = line_up(kit, "span", "end", 0.0, l.run.length, &tag, l, &mut out);

    // A pier where two spans meet, and where a span meets an end.
    let Some(pier) = kit.parts.get("pier") else { return out };
    let Some((lo, hi)) = pier.visual().and_then(Lod::bounds) else { return out };
    let level = kit.manifest.level as f64 + l.sink;
    let (bottom, top) = (lo[1] as f64, hi[1] as f64);
    let keep = top - (top - bottom) / 3.0;
    let zc = (lo[2] + hi[2]) as f64 * 0.5;
    for t in joints.into_iter().filter(|&t| (l.free)(t)) {
        let deck = l.run.floor(l.lay, l.ground, t, 0.0) - level;
        // The lowest ground under the pier.
        let ground = [lo[0], 0.0, hi[0]]
            .iter()
            .flat_map(|&x| [lo[2], hi[2]].map(|z| l.ground.height(l.run.beside(l.lay, t + z as f64 - zc, -l.across(kit, x)))))
            .fold(f64::MAX, f64::min);
        let (foot, neck) = (ground - 0.5, deck + keep);
        if neck - foot < 0.5 {
            continue;
        }
        if let Some(p) = placed(
            pier,
            &|p| {
                let y = p[1] as f64;
                let y = if y >= keep { deck + y } else { foot + (y - bottom) / (keep - bottom).max(1e-3) * (neck - foot) };
                up(l.run.beside(l.lay, t + p[2] as f64 - zc, -l.across(kit, p[0])), y)
            },
            kit,
            &tag,
            l,
        ) {
            out.push(p);
        }
    }
    out
}

/// The models of the tube of one tunnel made of `kit` (whose file is called `name`), from `from`
/// to `to` along its road: its portals at both ends and tubes between them.
pub fn tunnel(kit: &Kit, name: &str, l: &Laying, from: f64, to: f64) -> Vec<Piece> {
    let tag = format!("k{:08x}", super::fnv(name.as_bytes()) as u32);
    let mut out = Vec::new();
    line_up(kit, "tube", "portal", from, to, &tag, l, &mut out);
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
        // The road it carries is the bridge's or tunnel's.
        if lod.property("map").is_some() {
            reset(&mut out, "map", &l.map);
        }
        if l.house && lod.property("class").is_some() {
            reset(&mut out, "class", "house");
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

/// Sets the named property `name` of `lod` to `value` in place of what it was.
fn reset(lod: &mut Lod, name: &str, value: &str) {
    let n = name.len();
    lod.tags.retain(|(t, d)| !(t == "#Property#" && d.len() > n && d[..n].eq_ignore_ascii_case(name.as_bytes()) && d[n] == 0));
    lod.set_property(name, value);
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
    #[test]
    fn only_the_road_of_a_part_is_stretched_across() {
        // A part with a road 3.5 m each side and a walkway 1.5 m wide, on a road 2.5 m each side.
        assert!((across(3.5, 2.5, Some(0.0), 3.5) - 2.5).abs() < 1e-9);
        assert!((across(3.5, 2.5, Some(0.0), 1.75) - 1.25).abs() < 1e-9);
        // The walkway keeps its 1.5 m and moves out with the road's edge, and with the bridge's
        // own walkways further.
        assert!((across(3.5, 2.5, Some(0.0), -5.0) + 4.0).abs() < 1e-9);
        assert!((across(3.5, 2.5, Some(1.0), 5.0) - 5.0).abs() < 1e-9);
        // In a tunnel everything is stretched.
        assert!((across(3.5, 7.0, None, 5.0) - 10.0).abs() < 1e-9);
    }

    pub(crate) fn test_kit() -> Kit {
        let span = scene(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 10.0]), ("rail_l", [-3.0, 4.0, 0.0], [-2.8, 5.0, 10.0])]);
        let end = scene(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 3.0]), ("wall", [-3.5, 0.0, 0.0], [3.5, 3.6, 1.0])]);
        let pier = scene(&[("pier", [-2.0, 0.0, -0.5], [2.0, 3.6, 0.5])]);
        let scenes = [("span", span), ("end", end), ("pier", pier)].map(|(r, s)| (r.to_string(), format!("{r}.fbx"), s));
        Kit::from_scenes("Test bridge", "bridge", &scenes, &Settings::default()).unwrap()
    }

    /// A tunnel kit of an 8 m tube with its road at 0 between walls 5 m high under a roof, and
    /// a 2 m portal.
    pub(crate) fn test_tunnel_kit() -> Kit {
        let tube = scene(&[("floor", [-3.0, -0.4, 0.0], [3.0, 0.0, 8.0]), ("wall_l", [-3.5, 0.0, 0.0], [-3.0, 5.0, 8.0]), ("wall_r", [3.0, 0.0, 0.0], [3.5, 5.0, 8.0]), ("roof", [-3.5, 5.0, 0.0], [3.5, 5.5, 8.0])]);
        let portal = scene(&[("floor", [-3.0, -0.4, 0.0], [3.0, 0.0, 2.0]), ("face_l", [-6.0, -1.0, 0.0], [-3.0, 7.0, 0.5]), ("face_r", [3.0, -1.0, 0.0], [6.0, 7.0, 0.5]), ("face_top", [-3.0, 5.5, 0.0], [3.0, 7.0, 0.5])]);
        let scenes = [("tube", tube), ("portal", portal)].map(|(r, s)| (r.to_string(), format!("{r}.glb"), s));
        Kit::from_scenes("Test tunnel", "tunnel", &scenes, &Settings::default()).unwrap()
    }

    #[test]
    fn samples_show_kits_and_the_kinds_of_bridges() {
        let kit = sample(false, "", Some(Arc::new(test_kit())));
        // Two ends, three spans and piers.
        assert!(kit.len() >= 6, "{}", kit.len());
        assert!(kit.iter().all(|p| p.model.lods.iter().flat_map(|l| &l.faces).all(|f| !f.material.starts_with("kit\\"))));
        for k in super::super::bridge::KINDS {
            assert!(!sample(false, k.id, None).is_empty(), "{}", k.id);
        }
        // A tunnel kit makes a tunnel, whatever it is asked for.
        let tunnel = sample(false, "", Some(Arc::new(test_tunnel_kit())));
        assert!(tunnel.iter().any(|p| p.model.property("class").as_deref() == Some("house")), "{}", tunnel.len());
        assert!(tunnel.len() >= 5, "{}", tunnel.len());
        for k in super::super::tunnel::KINDS {
            assert!(!sample(true, k.id, None).is_empty(), "{}", k.id);
        }
    }

    #[test]
    fn parts_of_one_material_keep_its_pictures_once() {
        let picture = Arc::new(Image { width: 4, height: 4, rgba: (0..64).map(|k| (k * 3) as u8).collect() });
        let stone = crate::model_import::Material { name: "Stone".into(), base: Some(picture), ..Default::default() };
        let part = |boxes: &[(&str, [f32; 3], [f32; 3])]| {
            let mut s = scene(boxes);
            s.materials = vec![stone.clone()];
            s.meshes.iter_mut().flat_map(|m| m.triangles.iter_mut()).for_each(|t| t.material = 0);
            s
        };
        let span = part(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 10.0])]);
        let end = part(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 3.0]), ("wall", [-3.5, 0.0, 0.0], [3.5, 3.6, 1.0])]);
        let scenes = [("span", span), ("end", end)].map(|(r, s)| (r.to_string(), format!("{r}.glb"), s));
        let kit = Kit::from_scenes("Stone", "bridge", &scenes, &Settings::default()).unwrap();
        let colours: Vec<&String> = kit.pictures.iter().map(|p| &p.0).filter(|p| p.ends_with("_co.paa")).collect();
        assert_eq!(colours.len(), 1, "{:?}", kit.pictures.iter().map(|p| &p.0).collect::<Vec<_>>());
        let stone_materials: Vec<&String> = kit.materials.iter().map(|m| &m.0).filter(|m| m.contains("stone")).collect();
        assert_eq!(stone_materials.len(), 1, "{stone_materials:?}");
        // Every face names a picture and a material the kit has.
        for f in kit.parts.values().flat_map(|m| &m.lods).flat_map(|l| &l.faces) {
            assert!(!f.texture.starts_with("kit\\") || kit.pictures.iter().any(|p| p.0 == f.texture), "{}", f.texture);
            assert!(!f.material.starts_with("kit\\") || kit.materials.iter().any(|m| m.0 == f.material), "{}", f.material);
        }
        for (_, text) in &kit.materials {
            for path in text.split('"').filter(|s| s.starts_with("kit\\")) {
                assert!(kit.pictures.iter().any(|p| p.0 == path), "{path}");
            }
        }
    }

    #[test]
    fn a_model_made_small_is_warned_about_and_scaled() {
        // A game tile: a deck 1 m wide and a tube 2 m wide and 1 m high over a road 0.5 m up,
        // with the tube's roof less than 2 m over it.
        let small = || [("span".to_string(), "span.obj".to_string(), scene(&[("deck", [-0.5, 0.45, 0.0], [0.5, 0.5, 1.0])]))];
        let tiny = Kit::from_scenes("Tile", "bridge", &small(), &Settings::default()).unwrap();
        assert!((tiny.manifest.half - 0.5).abs() < 0.01, "{}", tiny.manifest.half);
        assert!(tiny.manifest.warnings.iter().any(|w| w.contains("Scale to about 7.00")), "{:?}", tiny.manifest.warnings);
        let big = Kit::from_scenes("Tile", "bridge", &small(), &Settings { scale: 7.0, ..Default::default() }).unwrap();
        assert!((big.manifest.half - 3.5).abs() < 0.05 && (big.manifest.level - 3.5).abs() < 0.05, "{} {}", big.manifest.half, big.manifest.level);
        assert!(!big.manifest.warnings.iter().any(|w| w.contains("Scale")), "{:?}", big.manifest.warnings);

        let tube = scene(&[("floor", [-1.0, 0.4, 0.0], [1.0, 0.5, 2.0]), ("wall_l", [-1.2, 0.5, 0.0], [-1.0, 1.5, 2.0]), ("wall_r", [1.0, 0.5, 0.0], [1.2, 1.5, 2.0]), ("roof", [-1.2, 1.5, 0.0], [1.2, 1.7, 2.0])]);
        let tube = || [("tube".to_string(), "tube.obj".to_string(), tube.clone())];
        // The road is found under the low roof, not taken from the roof's top.
        let low = Kit::from_scenes("Tile", "tunnel", &tube(), &Settings::default()).unwrap();
        assert!((low.manifest.level - 0.5).abs() < 0.01, "{}", low.manifest.level);
        assert!(low.manifest.warnings.iter().any(|w| w.contains("Scale")), "{:?}", low.manifest.warnings);
        let high = Kit::from_scenes("Tile", "tunnel", &tube(), &Settings { scale: 4.0, ..Default::default() }).unwrap();
        assert!((high.manifest.level - 2.0).abs() < 0.05, "{}", high.manifest.level);
        assert!(!high.manifest.warnings.iter().any(|w| w.contains("Scale")), "{:?}", high.manifest.warnings);
    }

    #[test]
    fn a_tunnel_kit_knows_its_road_and_outline() {
        let kit = test_tunnel_kit();
        assert_eq!(kit.manifest.kind(), "tunnel");
        // The road is the floor, not the roof over it.
        assert_eq!(kit.manifest.level, 0.0);
        assert!((kit.manifest.half - 3.0).abs() < 0.01, "{}", kit.manifest.half);
        let o = &kit.manifest.outline;
        // From the left foot over the roof to the right one, in halves of the road.
        assert_eq!(o.first(), Some(&[3.5 / 3.0, -0.3]));
        assert_eq!(o.last(), Some(&[-3.5 / 3.0, -0.3]));
        assert_eq!(o.iter().map(|p| p[1]).fold(f32::MIN, f32::max), 5.5);
        for w in o.windows(3) {
            let (a, b) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [w[2][0] - w[1][0], w[2][1] - w[1][1]]);
            assert!(a[0] * b[1] - a[1] * b[0] > -1e-6, "{o:?}");
        }
        let back = Kit::from_bytes(&kit.to_bytes(), 1024).unwrap();
        assert_eq!(back.manifest, kit.manifest);
        assert!(back.parts.contains_key("tube") && back.parts.contains_key("portal"));
        // A bridge kit has none, and a tunnel kit needs its tube.
        assert!(test_kit().manifest.outline.is_empty());
        assert!(Kit::from_scenes("No tube", "tunnel", &[("portal".into(), "p.glb".into(), scene(&[("floor", [-3.0, -0.4, 0.0], [3.0, 0.0, 2.0])]))], &Settings::default()).is_err());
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
