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
//! - `tower` (may be left out): with it, the bridge hangs from cables. Drawn standing over the
//!   road at the same road height, its legs beside it. Two stand on the bridge (where its
//!   `towers` setting says), the lower two thirds of what is under the road stretched down to
//!   the ground; the main
//!   cables are made by the editor (`cables`), from the top of one tower to the other and down
//!   to a block at each end, with a hanger to the deck every few metres. They lie on the towers
//!   at the empties `LC` and `PC` (left and right), or else over the highest point of each side.
//!   No piers stand between the towers.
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
//! A track kit has these:
//!
//! - `track`: a length of railway track with its ballast, laid along z, drawn with the ground at
//!   height 0; its road ends (LB, PB at the start, LE, PE at the end) say only where it begins
//!   and ends. Tracks are laid one after another along the railway, bent and stretched the same
//!   way, and follow the ground; level across. What is lower than 0 goes into the ground, so its
//!   ballast should reach about a metre down. The highest points near its middle are the tops of
//!   its rails (`Manifest::gauge`, `Manifest::rails`).
//! - `buffer` (may be left out): a buffer stop, drawn standing on the end of a track that comes
//!   from -z and ends at z = 0. One stands at each free end of a railway that asks for a buffer
//!   stop.
//! - `crossing` (may be left out): a level crossing, drawn like a track with the ground at 0 and
//!   its boards as high as the tops of the rails. Laid on the track where a road crosses the
//!   railway, stretched to the road's width. The track keeps its height there, as at real
//!   crossings: the editor brings the road up to the rails, level to `rail::deck_half` from the
//!   middle of the track and down from there at a gentle slope. Without it the editor makes
//!   concrete or timber slabs.
//! - `deck` (may be left out): the track as it lies on a bridge or in a tunnel, without ballast,
//!   with the deck at 0. Without it the editor lays its own sleepers and rails there.
//!
//! A kit is one file, `<name>-<hash>.dzkit`, kept in the user's library and copied into the
//! project (`pictures::keep`, folder `kits\`) when a bridge or tunnel takes it. They name it as
//! `kit:<file name>`; versions that do not know kits make such a bridge of beams and such a
//! tunnel vaulted.
//!
//! In the file, the parts' files are named under `kit\`; a build puts them with the other
//! generated models of the map, named after the kit.

use super::junction::Image;
use super::structure::{beam_corners, steps, up, Builder, Ground, Run, Skin, V};
use super::{fnv, Layout, Piece, RoadNet};
use crate::model_import::{self, hull, p3d};
use anyhow::{bail, Context, Result};
use forest_core::mlod::{self, Lod, Model};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// Extension of a kit's file.
pub const EXTENSION: &str = "dzkit";
/// Folder of kits in the project folder and in the user's library.
pub const DIR: &str = "kits";
/// How a bridge or tunnel names its kit: `kit:<file name>`.
pub const PREFIX: &str = "kit:";
/// What kits are for: id, name and their parts, the first of which a kit cannot be without.
pub const KINDS: &[(&str, &str, &[&str])] = &[
    ("bridge", "Bridge", &["span", "end", "pier", "tower"]),
    ("tunnel", "Tunnel", &["tube", "portal"]),
    ("track", "Track", &["track", "buffer", "crossing", "deck"]),
    ("underground", "Underground", &["corridor", "portal", "end"]),
    // The look of the signs with the names of places: numbers and colours, no models.
    (SIGN, "Place-name sign", &["board"]),
];
/// The kind of kits that hold only the look of signs (`town_signs`).
pub const SIGN: &str = "sign";

/// The parts of a kit of `kind` (`bridge`, `tunnel` or `track`).
pub fn roles(kind: &str) -> &'static [&'static str] {
    KINDS.iter().find(|k| k.0 == kind).unwrap_or(&KINDS[0]).2
}

/// One of `KINDS` for what a kit says it is: a bridge when it says nothing it knows.
pub fn kind_of(kind: &str) -> &'static str {
    KINDS.iter().find(|k| k.0 == kind).map_or("bridge", |k| k.0)
}

/// The part a kit of `kind` is laid of again and again: the span, the tube or the track.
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
/// The same of a kit of signs, which editors that only know kits of models leave out.
const MAGIC_SIGN: &[u8; 8] = b"DZKIT\0\0\x02";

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
/// The narrowest and widest a track's rails may be apart before the kit warns the same, m.
const GAUGES: (f32, f32) = (0.5, 2.2);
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
    /// Of a kit of signs with the names of places: what they look like.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign: Option<crate::town_signs::SignLook>,
    /// Of a track kit: how far apart the middles of its rails are, m.
    #[serde(skip_serializing_if = "is_zero")]
    pub gauge: f32,
    /// Of a track kit: how high the tops of its rails are over where it lies, m.
    #[serde(skip_serializing_if = "is_zero")]
    pub rails: f32,
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

impl Manifest {
    /// Whether it is a tunnel kit.
    pub fn tunnel(&self) -> bool {
        self.kind == "tunnel"
    }
    /// Whether it is a kit of railway tracks.
    pub fn track(&self) -> bool {
        self.kind == "track"
    }
    /// Whether it is a kit of underground passages (caves, mines, adits, bunkers).
    pub fn underground(&self) -> bool {
        self.kind == "underground"
    }
    /// What it is for: `bridge`, `tunnel` or `track`.
    pub fn kind(&self) -> &'static str {
        kind_of(&self.kind)
    }
    /// Whether its bridges hang from cables between towers.
    pub fn suspended(&self) -> bool {
        self.kind() == "bridge" && self.sources.contains_key("tower")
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
    let mut by_hash: HashMap<(u32, u32, u64), Vec<usize>> = HashMap::new();
    for (path, image) in std::mem::take(&mut kit.pictures) {
        let key = (image.width, image.height, fnv(&image.rgba));
        let found = by_hash
            .get(&key)
            .and_then(|idxs| idxs.iter().copied().find(|&i| kept[i].1.rgba == image.rgba));
        match found {
            Some(i) => {
                moved.insert(path, kept[i].0.clone());
            }
            None => {
                let idx = kept.len();
                kept.push((path, image));
                by_hash.entry(key).or_default().push(idx);
            }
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
        let kind = kind_of(kind);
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
            Source::Scene(s) => p3d::across(s, matches!(kind, "tunnel" | "underground")),
            Source::Mlod(m) => model_import::adopt::across(m, matches!(kind, "tunnel" | "underground")),
        };
        let mut kit = Kit { manifest: Manifest { name: name.into(), kind: kind.into(), settings: settings.clone(), ..Default::default() }, ..Default::default() };
        let built_parts: Vec<(String, String, p3d::Built)> = parts
            .par_iter()
            .map(|(role, file, source)| {
                let o = p3d::Options {
                    folder: FOLDER.into(),
                    name: role.clone(),
                    road: !matches!(role.as_str(), "pier" | "tower" | "buffer") && !(kind == "underground" && role == "end"),
                    surface: settings.surface.clone(),
                    penetration: settings.penetration.clone(),
                    normal_directx: settings.normal_directx,
                    lods: settings.lods,
                    turn: Some(turn),
                    inside: matches!(kind, "tunnel" | "underground"),
                    ..Default::default()
                };
                let built = match source {
                    Source::Scene(scene) => p3d::build(scene, &o),
                    Source::Mlod(m) => model_import::adopt::adopt(m.clone(), &o, root),
                }
                .with_context(|| format!("{role}: {file}"))?;
                Ok((role.clone(), file.clone(), built))
            })
            .collect::<Result<Vec<_>>>()?;
        for (role, file, built) in built_parts {
            kit.manifest.warnings.extend(built.warnings.iter().map(|w| format!("{role}: {w}")));
            kit.manifest.sources.insert(role.clone(), file);
            kit.pictures.extend(built.pictures);
            kit.materials.extend(built.materials);
            kit.parts.insert(role, built.model);
        }
        share(&mut kit);
        let span = ends(&kit.parts[main]).with_context(|| format!("The {main} has no road ends"))?;
        if span.end[2] - span.start[2] < 0.5 {
            bail!("The {main} is too short: its road ends are less than half a metre apart");
        }
        // A road this narrow or wide is most likely of a model not made in metres.
        let wide = span.half * 2.0;
        kit.manifest.level = (span.start[1] + span.end[1]) * 0.5;
        if kind == "track" {
            // Track parts are drawn with the ground at 0.
            kit.manifest.level = 0.0;
            let (gauge, rails) = rails(&kit.parts[main], 0.0).context("The track has no rails over where it lies")?;
            kit.manifest.gauge = gauge;
            kit.manifest.rails = rails;
            if !(GAUGES.0..=GAUGES.1).contains(&gauge) {
                let set = scale * 1.5 / gauge.max(0.01);
                kit.manifest.warnings.push(format!("The rails of the track are {gauge:.2} m apart, so the model is most likely not in metres: set the Scale to about {set:.2} for rails 1.5 m apart"));
            }
        } else if kind == "underground" {
            if !(1.5..=WIDEST.1).contains(&wide) {
                let set = scale * 4.0 / wide.max(0.01);
                kit.manifest.warnings.push(format!("The floor of the {main} is {wide:.1} m wide, so the model is most likely not in metres: set the Scale to about {set:.2} for a passage 4 m wide"));
            }
        } else if !(WIDEST.0..=WIDEST.1).contains(&wide) {
            let set = scale * 7.0 / wide.max(0.01);
            kit.manifest.warnings.push(format!("The road of the {main} is {wide:.1} m wide, so the model is most likely not in metres: set the Scale to about {set:.2} for a road 7 m wide"));
        }
        kit.manifest.half = span.half.max(0.5);
        if kit.manifest.tunnel() || kit.manifest.underground() {
            kit.manifest.outline = outline(&kit.parts[main], kit.manifest.level, kit.manifest.half);
            if kit.manifest.outline.len() < 3 {
                bail!("The {main} has nothing over its floor");
            }
            let high = kit.manifest.outline.iter().map(|p| p[1]).fold(0.0, f32::max);
            let min_h = if kit.manifest.underground() { 2.0 } else { LOWEST_TUBE };
            if high < min_h && (1.5..=WIDEST.1).contains(&wide) {
                let want = if kit.manifest.underground() { 3.5 } else { 6.0 };
                let set = scale * want / high.max(0.01);
                kit.manifest.warnings.push(format!("The {main} is only {high:.1} m high over its floor, so the model is most likely not in metres: set the Scale to about {set:.2} for {want:.0} m high"));
            }
        }
        Ok(kit)
    }

    /// A kit of signs with the names of places, with the pictures it has.
    pub fn of_signs(name: &str, look: crate::town_signs::SignLook, pictures: &crate::town_signs::SignPictures) -> Kit {
        let look = crate::town_signs::SignLook { textured: !pictures.is_empty(), ..look.sane() };
        Kit {
            manifest: Manifest { name: name.trim().to_string(), kind: SIGN.into(), sign: Some(look), ..Default::default() },
            pictures: pictures.iter().map(|(role, i)| (format!("{FOLDER}\\{role}_co.paa"), i.clone())).collect(),
            ..Default::default()
        }
    }

    /// The kit as the bytes of its file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = if self.manifest.sign.is_some() { MAGIC_SIGN } else { MAGIC }.to_vec();
        let manifest = serde_json::to_vec(&self.manifest).unwrap_or_default();
        out.extend((manifest.len() as u32).to_le_bytes());
        out.extend(manifest);
        let parts_vec: Vec<(&String, &Model)> = self.parts.iter().collect();
        let mut entries: Vec<(String, Vec<u8>)> = parts_vec
            .into_par_iter()
            .map(|(role, m)| (format!("{role}.p3d"), m.write()))
            .collect();
        let encoded_pics: Vec<(String, Vec<u8>)> = self
            .pictures
            .par_iter()
            .map(|(path, image)| {
                let mut png = Vec::new();
                if let Some(i) = image::RgbaImage::from_raw(image.width, image.height, image.rgba.clone()) {
                    let _ = i.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
                }
                (path.clone(), png)
            })
            .collect();
        entries.extend(encoded_pics);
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
        if ![&MAGIC[..], &MAGIC_SIGN[..]].contains(&r.take(8)?) {
            bail!("Not a kit of this version");
        }
        let n = r.u32()? as usize;
        Ok(serde_json::from_slice(r.take(n)?)?)
    }

    /// Reads only the manifest header from a `.dzkit` file without loading its images or models.
    pub fn manifest_from_file(path: &Path) -> Result<Manifest> {
        let mut f = std::fs::File::open(path)?;
        let mut hdr = [0u8; 12];
        f.read_exact(&mut hdr)?;
        if ![&MAGIC[..], &MAGIC_SIGN[..]].contains(&&hdr[..8]) {
            bail!("Not a kit of this version");
        }
        let n = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
        let mut buf = vec![0u8; n];
        f.read_exact(&mut buf)?;
        Ok(serde_json::from_slice(&buf)?)
    }

    /// The kit in the bytes of its file, its pictures no bigger than `most` on a side.
    pub fn from_bytes(bytes: &[u8], most: u32) -> Result<Kit> {
        let manifest = Kit::manifest(bytes)?;
        let mut r = Reader { bytes, at: 0 };
        r.take(8)?;
        let n = r.u32()? as usize;
        r.take(n)?;
        let count = r.u32()? as usize;
        let mut raw_entries: Vec<(String, &[u8])> = Vec::with_capacity(count);
        for _ in 0..count {
            let n = r.u16()? as usize;
            let name = String::from_utf8_lossy(r.take(n)?).to_string();
            let n = r.u32()? as usize;
            let data = r.take(n)?;
            raw_entries.push((name, data));
        }
        enum Decoded {
            Part(String, Model),
            Pic(String, Arc<Image>),
            Mat(String, String),
            Skip,
        }
        let decoded: Vec<Decoded> = raw_entries
            .into_par_iter()
            .map(|(name, data)| {
                let lower = name.to_ascii_lowercase();
                if let Some(role) = lower.strip_suffix(".p3d") {
                    let m = Model::read(data).map_err(anyhow::Error::msg).with_context(|| name.clone())?;
                    Ok(Decoded::Part(role.to_string(), m))
                } else if lower.ends_with(".paa") {
                    let image = model_import::decode_image(data).with_context(|| name.clone())?;
                    Ok(Decoded::Pic(name, smaller(image, most)))
                } else if lower.ends_with(".rvmat") {
                    Ok(Decoded::Mat(name, String::from_utf8_lossy(data).to_string()))
                } else {
                    Ok(Decoded::Skip)
                }
            })
            .collect::<Result<Vec<_>>>()?;
        let mut kit = Kit { manifest, ..Default::default() };
        for entry in decoded {
            match entry {
                Decoded::Part(role, m) => {
                    kit.parts.insert(role, m);
                }
                Decoded::Pic(name, img) => kit.pictures.push((name, img)),
                Decoded::Mat(name, text) => kit.materials.push((name, text)),
                Decoded::Skip => {}
            }
        }
        let main = main_part(kit.manifest.kind());
        if kit.manifest.kind() == SIGN && kit.manifest.sign.is_none() {
            bail!("The kit does not say what its signs look like");
        }
        if kit.manifest.kind() != SIGN && !kit.parts.contains_key(main) {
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

/// The kits the bridges, tunnels and railways of a network take, by their name in the project.
pub fn used(net: &RoadNet) -> BTreeSet<String> {
    let bridges = net.edges.iter().filter_map(|e| e.bridge.as_ref()).map(|b| b.kind.as_str());
    let tunnels = net.edges.iter().filter_map(|e| e.tunnel.as_ref()).map(|t| t.kind.as_str());
    let tracks = net.edges.iter().filter_map(|e| e.rail.as_ref()).map(|r| r.kit.as_str());
    bridges.chain(tunnels).chain(tracks).filter_map(name_in).map(str::to_string).collect()
}

/// The kits in the library folder `dir`: their file names and what they are, by name.
pub fn library(dir: &Path) -> Vec<(String, Manifest)> {
    let mut out: Vec<(String, Manifest)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION)))
        .filter_map(|e| Some((e.file_name().to_string_lossy().to_string(), Kit::manifest_from_file(&e.path()).ok()?)))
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

/// A kit's name as a file may be called.
pub fn file_stem(name: &str) -> String {
    let stem: String = name.trim().chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    if stem.is_empty() { "kit".into() } else { stem }
}

/// Saves the kit file `name` of the library folder `dir` as `to`, to give to others.
pub fn export(dir: &Path, name: &str, to: &Path) -> Result<()> {
    let bytes = std::fs::read(dir.join(name)).with_context(|| name.to_string())?;
    crate::fsutil::atomic_write(to, &bytes).with_context(|| to.display().to_string())
}

/// Adds the kit file `from` (made by someone else, called whatever it is) to the library folder
/// `dir`, once it is known to be a whole kit; gives its file name in the library, which is after
/// its name and contents, so the same kit imported twice is there once.
pub fn import(from: &Path, dir: &Path) -> Result<String> {
    let bytes = std::fs::read(from)?;
    let kit = Kit::from_bytes(&bytes, 16)?;
    let mut files = crate::pictures::Pictures::new();
    let name = crate::pictures::keep(&mut files, &kit.manifest.name, EXTENSION, bytes);
    let to = dir.join(&name);
    if !to.is_file() {
        std::fs::create_dir_all(dir)?;
        crate::fsutil::atomic_write(&to, &files[&name])?;
    }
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
    if let Some((k, look)) = kit.as_ref().and_then(|k| Some((k, k.manifest.sign.clone()?))) {
        let own = crate::town_signs::OwnLook { look, pictures: crate::town_signs::pictures_in(k), file: Default::default() };
        return crate::town_signs::sample("", Some(&own), None);
    }
    if let Some(k) = kit.as_ref().filter(|k| k.manifest.track()) {
        return track_sample(k.clone());
    }
    if let Some(k) = kit.as_ref().filter(|k| k.manifest.underground()) {
        return crate::underground::kit_sample(k.clone());
    }
    let tunnel = kit.as_ref().map_or(tunnel, |k| k.manifest.tunnel());
    let (length, depth) = match &kit {
        Some(k) => {
            let long = |role: &str| k.parts.get(role).and_then(ends).map_or(0.0, |e| (e.end[2] - e.start[2]) as f64);
            let [main, end] = [0, 1].map(|i| roles(k.manifest.kind())[i]);
            let short = ((long(end) * 2.0 + long(main) * 3.0).max(12.0), k.manifest.level as f64 + 2.0);
            // A bridge hanging from towers is about twelve times as long as they are high.
            match saddles(k) {
                Some(s) => {
                    let high = s.iter().map(|s| (s[1] - k.manifest.level) as f64).fold(0.0, f64::max).max(5.0);
                    (short.0.max(high * 12.0).min(1200.0), short.1.max(high * 0.6))
                }
                None => short,
            }
        }
        None if tunnel => (40.0, 0.0),
        None => (60.0, 8.0),
    };
    // A tunnel stands on flat ground, so all of it is seen and no ground is taken out.
    let depth = if tunnel { 0.0 } else { depth };
    let cells = ((length + 24.0) / 4.0).ceil().max(64.0) as usize;
    let mut h = crate::terrain::Heightmap::new(cells, 16, 4.0, 50.0);
    let (from, middle) = (8.0, 8.0 + length * 0.5);
    for j in 0..16 {
        for i in 0..cells {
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

/// A railway on flat ground made of the track kit `kit`, to show what it looks like: a line with
/// a track leaving it at a switch, a road crossing both and buffer stops at the ends.
fn track_sample(kit: Arc<Kit>) -> Vec<Piece> {
    let long = kit.parts.get("track").and_then(ends).map_or(0.0, |e| (e.end[2] - e.start[2]) as f64);
    let length = (long * 4.0).clamp(60.0, 200.0);
    let cells = ((length + 24.0) / 4.0).ceil().max(64.0) as usize;
    let h = crate::terrain::Heightmap::new(cells, 16, 4.0, 50.0);
    let mut net = RoadNet::default();
    let x = |k: f64| (8.0 + length * k) as f32;
    let [a, s, b, c] = [[x(0.0), 20.0], [x(0.3), 20.0], [x(1.0), 20.0], [x(1.0), 34.0]].map(|p| net.add_node(p));
    for (from, to) in [(a, s), (s, b), (s, c)] {
        net.connect(from, to, "Rail_Track");
    }
    let [r1, r2] = [[x(0.7), 4.0], [x(0.7), 56.0]].map(|p| net.add_node(p));
    net.connect(r1, r2, "asf3");
    let textures = super::junction::Textures::new(Path::new(""));
    textures.put_kit("sample", kit);
    for e in net.edges.iter_mut().filter(|e| super::rail::is_rail(&e.family)) {
        e.rail = Some(super::rail::Rail { kit: format!("{PREFIX}sample"), buffer_stop: true, ..super::rail::Rail::for_family("Rail_Track") });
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
    /// Where along it the towers of a bridge hanging from cables stand, m.
    pub towers: Vec<f64>,
    /// Of a track: how high it lies along it, the same all the way across. `None` lays parts
    /// on the road of the run.
    pub track: Option<&'a dyn Fn(f64) -> f64>,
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
    // The ends are drawn at the height of the middle part's road; parts of tracks on the ground at 0.
    let level = if kit.manifest.track() { 0.0 } else { (me.start[1] + me.end[1]) as f64 * 0.5 } + l.sink;
    let across = |x: f32| l.across(kit, x);
    let mut lay_part = |model: &Model, place: &dyn Fn([f32; 3]) -> V| {
        if let Some(p) = placed(model, place, kit, tag, l) {
            out.push(p);
        }
    };
    let floor = |t: f64, d: f64| match l.track {
        Some(height) => height(t),
        None => l.run.floor(l.lay, l.ground, t, d.clamp(-l.half, l.half)),
    };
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

    // The towers: what is over their road and the top third of what is under it as it is, the
    // rest stretched to the ground.
    let tower = kit.parts.get("tower").filter(|_| l.towers.len() == 2);
    if let Some((tower, (lo, _))) = tower.and_then(|t| Some((t, t.visual().and_then(Lod::bounds)?))) {
        let level = kit.manifest.level as f64;
        let keep = level - (level - lo[1] as f64).max(0.0) / 3.0;
        for &t in &l.towers {
            out.extend(stand(kit, tower, t, keep, true, &tag, l));
        }
    }
    // Nothing else stands between the towers or right by them.
    let between = |t: f64| tower.is_some() && l.towers.first().is_some_and(|&a| t > a - 3.0) && l.towers.last().is_some_and(|&z| t < z + 3.0);

    // A pier where two spans meet, and where a span meets an end: its top third as it is.
    let Some(pier) = kit.parts.get("pier") else { return out };
    let Some((lo, hi)) = pier.visual().and_then(Lod::bounds) else { return out };
    let keep = hi[1] as f64 - (hi[1] - lo[1]) as f64 / 3.0;
    for t in joints.into_iter().filter(|&t| (l.free)(t) && !between(t)) {
        out.extend(stand(kit, pier, t, keep, false, &tag, l));
    }
    out
}

/// A part of `kit` standing at `t` along the bridge (pier or tower): what is higher than `keep`
/// in the part as it is, what is lower stretched down to half a metre into the lowest ground
/// under it. Where the ground is too close for that, a pier is left out and a tower (`always`)
/// stands on it as it is.
fn stand(kit: &Kit, part: &Model, t: f64, keep: f64, always: bool, tag: &str, l: &Laying) -> Option<Piece> {
    let (lo, hi) = part.visual().and_then(Lod::bounds)?;
    let level = kit.manifest.level as f64 + l.sink;
    let bottom = lo[1] as f64;
    let zc = (lo[2] + hi[2]) as f64 * 0.5;
    let deck = l.run.floor(l.lay, l.ground, t, 0.0) - level;
    // The lowest ground under it.
    let ground = [lo[0], 0.0, hi[0]]
        .iter()
        .flat_map(|&x| [lo[2], hi[2]].map(|z| l.ground.height(l.run.beside(l.lay, t + z as f64 - zc, -l.across(kit, x)))))
        .fold(f64::MAX, f64::min);
    let neck = deck + keep;
    let mut foot = ground - 0.5;
    if neck - foot < 0.5 {
        if !always {
            return None;
        }
        foot = neck - 0.5;
    }
    placed(
        part,
        &|p| {
            let y = p[1] as f64;
            let y = if y >= keep || bottom >= keep { deck + y } else { foot + (y - bottom) / (keep - bottom).max(1e-3) * (neck - foot) };
            up(l.run.beside(l.lay, t + p[2] as f64 - zc, -l.across(kit, p[0])), y)
        },
        kit,
        tag,
        l,
    )
}

/// Where the main cables lie on the tower of `kit`, as x and height in the part: the left one,
/// then the right one. The empties `LC` and `PC`, or else the highest point of each side.
pub fn saddles(kit: &Kit) -> Option<[[f32; 2]; 2]> {
    let tower = kit.parts.get("tower")?;
    let named = tower.lod(mlod::LOD_MEMORY).map(|l| l.selection_centres()).unwrap_or_default();
    let get = |n: &str| named.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|c| [c.1[0], c.1[1]]);
    let points = &tower.visual()?.points;
    let top = |left: bool| points.iter().map(|p| p.0).filter(|p| (p[0] < 0.0) == left).max_by(|a, b| a[1].total_cmp(&b[1])).map(|p| [p[0], p[1]]);
    Some([get("LC").or_else(|| top(true))?, get("PC").or_else(|| top(false))?])
}

/// How far over the road the main cables come down in the middle, m: over the railings.
pub const CABLE_CLEAR: f64 = 1.5;
/// How far the blocks the cables are anchored in reach past the ends of the bridge, m.
const ANCHOR_OUT: f64 = 6.0;

/// The heights of a cable along a bridge hanging from towers at `t1` and `t2` on a bridge
/// `length` long: its top `y1` and `y2` on the towers, `ya` and `yz` at the anchors at both ends,
/// and the top of the road under it. It hangs as a cable under an even load does (a parabola),
/// as low as `CABLE_CLEAR` over the road; the spans beside the towers are pulled as hard, so
/// they sag as the square of their length.
fn cable_line(t1: f64, t2: f64, length: f64, (y1, y2): (f64, f64), (ya, yz): (f64, f64), road: &dyn Fn(f64) -> f64) -> Vec<(f64, f64)> {
    let bow = |a: f64, b: f64, t: f64| {
        let u = ((t - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
        4.0 * u * (1.0 - u)
    };
    let chord = |a: f64, ya: f64, b: f64, yb: f64, t: f64| ya + (yb - ya) * ((t - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
    let main = (t2 - t1).max(1e-6);
    let sag = steps(t1, t2, 2.0).into_iter().filter(|&t| bow(t1, t2, t) > 0.2).map(|t| (chord(t1, y1, t2, y2, t) - road(t) - CABLE_CLEAR) / bow(t1, t2, t)).fold(f64::MAX, f64::min);
    let sag = if sag.is_finite() { sag.max(0.0) } else { 0.0 };
    let (a, z) = (-ANCHOR_OUT * 0.5, length + ANCHOR_OUT * 0.5);
    let side = |l: f64| sag * (l / main).powi(2);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (from, to, yf, yt) in [(a, t1, ya, y1), (t1, t2, y1, y2), (t2, z, y2, yz)] {
        if to - from < 0.1 {
            continue;
        }
        let s = if from == t1 { sag } else { side(to - from) };
        for t in steps(from, to, 2.0) {
            if out.last().is_some_and(|p| (p.0 - t).abs() < 1e-6) {
                continue;
            }
            let y = chord(from, yf, to, yt, t) - s * bow(from, to, t);
            // Beside the towers it stays over the road too, coming down to the anchors.
            let near = (t.min(length - t) / 6.0).clamp(0.0, 1.0);
            let y = if from == t1 { y } else { y.max(road(t.clamp(0.0, length)) + CABLE_CLEAR * near) };
            out.push((t, y));
        }
    }
    out
}

/// The main cables of a bridge of `kit` hanging from its towers, and the hangers from them to
/// the deck, of `steel`; and the blocks of `concrete` they are anchored in past both ends.
pub fn cables(kit: &Kit, l: &Laying, out: &mut Builder, steel: Skin, concrete: Skin) {
    let [t1, t2] = match l.towers[..] {
        [a, z] if z - a > 1.0 => [a, z],
        _ => return,
    };
    let Some(saddles) = saddles(kit) else { return };
    let length = l.run.length;
    let level = kit.manifest.level as f64 + l.sink;
    let main = t2 - t1;
    let thick = (main / 400.0).clamp(0.25, 0.9);
    let every = (main / 60.0).clamp(4.0, 12.0);
    for s in saddles {
        let d = -l.across(kit, s[0]);
        let at = |t: f64| l.run.beside(l.lay, t, d);
        // The top of the road under the cable.
        let road = |t: f64| l.run.floor(l.lay, l.ground, t, d.clamp(-l.half, l.half)) - l.sink;
        let top = |t: f64| l.run.floor(l.lay, l.ground, t, 0.0) - level + s[1] as f64;
        let anchor = |t: f64| road(t) + 1.0;
        let line = cable_line(t1, t2, length, (top(t1), top(t2)), (anchor(0.0), anchor(length)), &road);
        let ts: Vec<f64> = line.iter().map(|p| p.0).collect();
        let pts: Vec<V> = line.iter().map(|&(t, y)| up(at(t), y)).collect();
        out.chain(&ts, steel, &pts, thick, thick);
        for (k, w) in pts.windows(2).enumerate() {
            out.hull((ts[k] + ts[k + 1]) * 0.5, beam_corners(w[0], w[1], thick, thick));
        }
        // The hangers.
        let height = |t: f64| {
            let k = ts.partition_point(|&x| x < t).clamp(1, ts.len() - 1);
            let u = ((t - ts[k - 1]) / (ts[k] - ts[k - 1]).max(1e-9)).clamp(0.0, 1.0);
            line[k - 1].1 + (line[k].1 - line[k - 1].1) * u
        };
        for t in steps(0.0, length, every) {
            if t < 1.0 || t > length - 1.0 || (t - t1).abs() < 2.0 || (t - t2).abs() < 2.0 {
                continue;
            }
            let (low, high) = (road(t), height(t) - thick * 0.5);
            if high - low > 1.0 {
                out.beam(t, steel, up(at(t), low), up(at(t), high), 0.1, 0.1, true);
            }
        }
        // The blocks the cable goes into, past both ends.
        for (end, out_way) in [(0.0, -1.0), (length, 1.0)] {
            let (near, far) = (end - out_way * 1.0, end + out_way * ANCHOR_OUT);
            let low = [near, far].map(|t| l.ground.height(at(t))).into_iter().fold(f64::MAX, f64::min) - 1.0;
            let high = anchor(end) + 0.8;
            let c = |t: f64, e: f64, y: f64| up(l.run.beside(l.lay, t, d + e), y);
            let w = 1.4;
            let corners = [c(near, -w, low), c(far, -w, low), c(far, w, low), c(near, w, low), c(near, -w, high), c(far, -w, high), c(far, w, high), c(near, w, high)];
            out.solid(end, concrete, &corners, 1, false);
            out.hull(end, corners);
        }
    }
}

/// The models of a railway made of `kit` (whose file is called `name`) from `from` to `to` along
/// its run: its `part` (`track`, `crossing` or `deck`) one after another, stretched so a whole
/// number of them fills it.
pub fn track(kit: &Kit, name: &str, l: &Laying, part: &str, from: f64, to: f64) -> Vec<Piece> {
    let tag = format!("k{:08x}", super::fnv(name.as_bytes()) as u32);
    let mut out = Vec::new();
    line_up(kit, part, "", from, to, &tag, l, &mut out);
    out
}

/// The buffer stop of a railway made of `kit` at its start (or its end, `at_end`), as it is: not
/// stretched, turned to face along the track.
pub fn buffer(kit: &Kit, name: &str, l: &Laying, at_end: bool) -> Option<Piece> {
    let tag = format!("k{:08x}", super::fnv(name.as_bytes()) as u32);
    let part = kit.parts.get("buffer")?;
    let level = kit.manifest.level as f64 + l.sink;
    let height = |t: f64| match l.track {
        Some(h) => h(t.clamp(0.0, l.run.length)),
        None => l.run.floor(l.lay, l.ground, t, 0.0),
    };
    let (end, way) = if at_end { (l.run.length, 1.0) } else { (0.0, -1.0) };
    placed(
        part,
        &|p| {
            let t = end + way * p[2] as f64;
            up(l.run.beside(l.lay, t, -way * l.across(kit, p[0])), height(t) + p[1] as f64 - level)
        },
        kit,
        &tag,
        l,
    )
}

/// How far apart the rails of the track `part` of `kit` are and how high their tops are over
/// where it lies, m.
pub fn rails_of(kit: &Kit, part: &str) -> Option<(f64, f64)> {
    rails(kit.parts.get(part)?, kit.manifest.level).map(|(g, r)| (g as f64, r as f64))
}

/// How far apart the middles of the rails of a track are and how high their tops are over
/// `level`: the highest points near its middle, and the others as high.
fn rails(m: &Model, level: f32) -> Option<(f32, f32)> {
    let near: Vec<[f32; 3]> = m.visual()?.points.iter().map(|p| p.0).filter(|p| (0.2..1.6).contains(&p[0].abs())).collect();
    let top = near.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    let heads: Vec<f32> = near.iter().filter(|p| p[1] > top - 0.03).map(|p| p[0].abs()).collect();
    if heads.is_empty() || top <= level {
        return None;
    }
    Some((heads.iter().sum::<f32>() / heads.len() as f32 * 2.0, top - level))
}

/// The models of the tube of one tunnel made of `kit` (whose file is called `name`), from `from`
/// to `to` along its road: its portals at both ends and tubes between them.
pub fn tunnel(kit: &Kit, name: &str, l: &Laying, from: f64, to: f64) -> Vec<Piece> {
    let tag = format!("k{:08x}", super::fnv(name.as_bytes()) as u32);
    let mut out = Vec::new();
    line_up(kit, "tube", "portal", from, to, &tag, l, &mut out);
    out
}

/// Lays an underground kit (`corridor`, optional `portal` at open ends, optional `end` cap at
/// closed ends) along an arbitrary 3D curve `frame(s) -> (pos_xz, forward_xz, floor_y)` of length
/// `length`, writing textures/materials under `folder`.
#[allow(clippy::too_many_arguments)]
pub fn underground(
    kit: &Kit,
    name: &str,
    folder: &str,
    length: f64,
    open_start: bool,
    open_end: bool,
    frame: &dyn Fn(f64) -> ([f64; 2], [f64; 2], f64),
) -> Vec<Piece> {
    let Some((mid, me)) = kit.parts.get("corridor").and_then(|m| Some((m, ends(m)?))) else { return Vec::new() };
    let tag = format!("k{:08x}", super::fnv(name.as_bytes()) as u32);
    let level = (me.start[1] + me.end[1]) as f64 * 0.5;
    let dummy_run = Run::empty(length);
    let dummy_lay = Layout::default();
    let dummy_ground = Ground::default();
    let l = Laying {
        run: &dummy_run,
        lay: &dummy_lay,
        ground: &dummy_ground,
        half: kit.manifest.half as f64,
        beside: None,
        sink: 0.0,
        map: "hide".into(),
        folder: folder.to_string(),
        free: &|_| true,
        house: true,
        towers: Vec::new(),
        track: None,
    };
    let at = |s: f64, across: f64, up_y: f64| -> V {
        let (p, h, y) = frame(s.clamp(0.0, length));
        let left = [-h[1], h[0]];
        let extra = if s < 0.0 { s } else if s > length { s - length } else { 0.0 };
        let q = [p[0] + h[0] * extra + left[0] * across, p[1] + h[1] * extra + left[1] * across];
        up(q, y + up_y)
    };
    let mut out = Vec::new();
    let mut from = 0.0;
    let mut to = length;
    if let Some((portal, pe)) = kit.parts.get("portal").and_then(|m| Some((m, ends(m)?))) {
        let p_len = (pe.end[2] - pe.start[2]) as f64;
        if p_len > 0.2 {
            if open_start && to - from > p_len * 1.1 {
                if let Some(p) = placed(portal, &|v| at(from + (v[2] - pe.start[2]) as f64, -(v[0] as f64), v[1] as f64 - level), kit, &tag, &l) {
                    out.push(p);
                }
                from += p_len;
            }
            if open_end && to - from > p_len * 1.1 {
                if let Some(p) = placed(portal, &|v| at(to - (v[2] - pe.start[2]) as f64, v[0] as f64, v[1] as f64 - level), kit, &tag, &l) {
                    out.push(p);
                }
                to -= p_len;
            }
        }
    }
    let m_len = (me.end[2] - me.start[2]) as f64;
    if m_len > 0.2 && to > from + 0.1 {
        let n = ((to - from) / m_len).round().max(1.0) as usize;
        let step = (to - from) / n as f64;
        let scale = step / m_len;
        for k in 0..n {
            let s0 = from + k as f64 * step;
            if let Some(p) = placed(mid, &|v| at(s0 + (v[2] - me.start[2]) as f64 * scale, -(v[0] as f64), v[1] as f64 - level), kit, &tag, &l) {
                out.push(p);
            }
        }
    }
    if let Some(cap) = kit.parts.get("end") {
        // Prefer LB/PB memory points as the seam when present; otherwise keep Z=0 anchored when
        // geometry spans both sides of Z=0 (e.g. rubble extending inward from a Z=0 bulkhead).
        let cap_z0 = ends(cap).map(|e| e.start[2]).unwrap_or_else(|| {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            if let Some(vis) = cap.visual() {
                for p in &vis.points {
                    lo = lo.min(p.0[2]);
                    hi = hi.max(p.0[2]);
                }
            }
            if lo <= hi && lo < -0.05 && hi > 0.05 {
                0.0
            } else if lo <= hi {
                lo
            } else {
                0.0
            }
        });
        if !open_start {
            if let Some(p) = placed(cap, &|v| at(-(v[2] - cap_z0) as f64, v[0] as f64, v[1] as f64 - level), kit, &tag, &l) {
                out.push(p);
            }
        }
        if !open_end {
            if let Some(p) = placed(cap, &|v| at(length + (v[2] - cap_z0) as f64, -(v[0] as f64), v[1] as f64 - level), kit, &tag, &l) {
                out.push(p);
            }
        }
    }
    for p in &mut out {
        p.underground = true;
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
    let mut lods = Vec::with_capacity(m.lods.len());
    // Reuse convex-hull decomposition across GEOMETRY / VIEW / FIRE LODs when they share identical geometry.
    let mut cached_solid: Option<(&Lod, Vec<(Vec<[f32; 3]>, Vec<[u32; 3]>)>)> = None;
    for (lod, pts) in m.lods.iter().zip(&world) {
        let solid = [mlod::LOD_GEOMETRY, mlod::LOD_VIEW, mlod::LOD_FIRE].iter().any(|r| (lod.resolution / r - 1.0).abs() < 0.01);
        let mut out = if solid {
            let reuse = cached_solid.as_ref().and_then(|(prev, parts)| {
                (same_solid_geometry(prev, lod)).then_some(parts.as_slice())
            });
            match reuse {
                Some(parts) => solid_from_parts(lod, parts),
                None => {
                    let parts = solid_parts(lod, pts, &local);
                    let built = solid_from_parts(lod, &parts);
                    cached_solid = Some((lod, parts));
                    built
                }
            }
        } else {
            bent(lod, pts, place, &local)
        };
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

/// Checks whether two solid collision LODs have the exact same points and component selections.
fn same_solid_geometry(a: &Lod, b: &Lod) -> bool {
    if a.points.len() != b.points.len() {
        return false;
    }
    if a.points.iter().zip(&b.points).any(|(p, q)| p.0 != q.0) {
        return false;
    }
    let a_comps: Vec<_> = a.selections().filter(|(n, _)| n.to_ascii_lowercase().starts_with("component")).collect();
    let b_comps: Vec<_> = b.selections().filter(|(n, _)| n.to_ascii_lowercase().starts_with("component")).collect();
    let pts = a.points.len();
    a_comps.len() == b_comps.len()
        && a_comps.iter().zip(&b_comps).all(|((_, da), (_, db))| da.get(..pts) == db.get(..pts))
}

/// Computes convex hull parts for each `Component*` selection after placing points.
fn solid_parts(lod: &Lod, pts: &[V], local: &dyn Fn(&V) -> [f32; 3]) -> Vec<(Vec<[f32; 3]>, Vec<[u32; 3]>)> {
    let mut parts = Vec::new();
    let points = lod.points.len();
    for (_, data) in lod.selections().filter(|(n, _)| n.to_ascii_lowercase().starts_with("component")) {
        let chosen: Vec<[f32; 3]> = (0..points).filter(|&i| data[i] != 0).map(|i| local(&pts[i])).collect();
        // A part flattened where it was put has no collision there.
        parts.extend(hull::hull(&chosen));
    }
    parts
}

/// Builds a solid collision LOD from precomputed convex hull parts, preserving its own material, properties and mass.
fn solid_from_parts(lod: &Lod, parts: &[(Vec<[f32; 3]>, Vec<[u32; 3]>)]) -> Lod {
    let mut material = String::new();
    let points = lod.points.len();
    for (_, data) in lod.selections().filter(|(n, _)| n.to_ascii_lowercase().starts_with("component")) {
        if let Some(f) = lod.faces.iter().zip(&data[points..]).find(|(_, w)| **w != 0) {
            material = f.0.material.clone();
        }
    }
    let mut out = p3d::solid_lod(lod.resolution, parts, &material);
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

    /// The test bridge with a tower: two legs 1 m thick beside its road, from 14 m under it to
    /// 26 m over it, and a beam between them at the top.
    pub(crate) fn test_suspension_kit() -> Kit {
        let span = scene(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 10.0]), ("rail_l", [-3.0, 4.0, 0.0], [-2.8, 5.0, 10.0])]);
        let pier = scene(&[("pier", [-2.0, 0.0, -0.5], [2.0, 3.6, 0.5])]);
        let tower = scene(&[("leg_l", [-4.5, -10.0, -0.5], [-3.5, 30.0, 0.5]), ("leg_r", [3.5, -10.0, -0.5], [4.5, 30.0, 0.5]), ("beam", [-3.5, 26.0, -0.5], [3.5, 28.0, 0.5])]);
        let scenes = [("span", span), ("pier", pier), ("tower", tower)].map(|(r, s)| (r.to_string(), format!("{r}.fbx"), s));
        Kit::from_scenes("Test suspension bridge", "bridge", &scenes, &Settings::default()).unwrap()
    }

    #[test]
    fn a_cable_hangs_from_tower_to_tower_and_down_to_its_anchors() {
        // A level road at 0, towers at 30 and 106 m with their tops 26 m up, anchors 1 m up.
        let line = cable_line(30.0, 106.0, 136.0, (26.0, 26.0), (1.0, 1.0), &|_| 0.0);
        let at = |t: f64| line.iter().min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs())).unwrap().1;
        assert!((at(30.0) - 26.0).abs() < 1e-6 && (at(106.0) - 26.0).abs() < 1e-6);
        // Lowest in the middle, as far over the road as it may come.
        assert!((at(68.0) - CABLE_CLEAR).abs() < 0.05, "{}", at(68.0));
        let main: Vec<f64> = line.iter().filter(|p| p.0 > 30.0 && p.0 < 106.0).map(|p| p.1).collect();
        assert!(main.iter().all(|&y| y >= CABLE_CLEAR - 1e-6 && y <= 26.0));
        // Down to the anchors past both ends, over the road all the way.
        assert!((line[0].1 - 1.0).abs() < 1e-6 && (line[line.len() - 1].1 - 1.0).abs() < 1e-6);
        assert!(line[0].0 < 0.0 && line[line.len() - 1].0 > 136.0);
        assert!(line.iter().filter(|p| (0.0..=136.0).contains(&p.0)).all(|p| p.1 >= 0.0));
        // The spans beside the towers sag less, by the square of their length (4.6 m here).
        let (t, y) = *line.iter().min_by(|a, b| (a.0 - 13.5).abs().total_cmp(&(b.0 - 13.5).abs())).unwrap();
        let (chord, u) = (1.0 + 25.0 * (t + 3.0) / 33.0, (t + 3.0) / 33.0);
        let sag = (26.0 - CABLE_CLEAR) * (33.0f64 / 76.0).powi(2);
        assert!((y - (chord - sag * 4.0 * u * (1.0 - u))).abs() < 1e-6, "{y} {chord}");
        // The towers' saddles of the test kit are at the tops of its legs.
        let kit = test_suspension_kit();
        assert!(kit.manifest.suspended());
        let s = saddles(&kit).unwrap();
        assert!(s[0][0] < -3.0 && s[1][0] > 3.0 && s.iter().all(|s| (s[1] - 30.0).abs() < 1e-3), "{s:?}");
    }

    pub(crate) fn test_kit() -> Kit {
        let span = scene(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 10.0]), ("rail_l", [-3.0, 4.0, 0.0], [-2.8, 5.0, 10.0])]);
        let end = scene(&[("deck", [-3.0, 3.6, 0.0], [3.0, 4.0, 3.0]), ("wall", [-3.5, 0.0, 0.0], [3.5, 3.6, 1.0])]);
        let pier = scene(&[("pier", [-2.0, 0.0, -0.5], [2.0, 3.6, 0.5])]);
        let scenes = [("span", span), ("end", end), ("pier", pier)].map(|(r, s)| (r.to_string(), format!("{r}.fbx"), s));
        Kit::from_scenes("Test bridge", "bridge", &scenes, &Settings::default()).unwrap()
    }

    /// A track kit of 6 m tracks: ballast from 1 m under the ground to 0.35 m over it, sleepers
    /// and rails 1.5 m apart with their tops 0.65 m up; a buffer stop, a crossing of boards
    /// 0.15 m high and a deck track.
    pub(crate) fn test_track_kit() -> Kit {
        let track = scene(&[
            ("ballast", [-2.2, -1.0, 0.0], [2.2, 0.35, 6.0]),
            ("sleepers", [-1.3, 0.35, 0.0], [1.3, 0.5, 6.0]),
            ("rail_l", [-0.8, 0.5, 0.0], [-0.7, 0.65, 6.0]),
            ("rail_r", [0.7, 0.5, 0.0], [0.8, 0.65, 6.0]),
        ]);
        let buffer = scene(&[("buffer", [-1.0, 0.65, -1.0], [1.0, 1.6, -0.5])]);
        let crossing = scene(&[("boards", [-2.5, 0.0, 0.0], [2.5, 0.15, 4.0])]);
        let deck = scene(&[("sleepers", [-1.3, 0.0, 0.0], [1.3, 0.15, 6.0]), ("rail_l", [-0.8, 0.15, 0.0], [-0.7, 0.3, 6.0]), ("rail_r", [0.7, 0.15, 0.0], [0.8, 0.3, 6.0])]);
        let scenes = [("track", track), ("buffer", buffer), ("crossing", crossing), ("deck", deck)].map(|(r, s)| (r.to_string(), format!("{r}.glb"), s));
        let settings = Settings { surface: "gravel_large_ext".into(), penetration: "granite".into(), ..Settings::default() };
        Kit::from_scenes("Test track", "track", &scenes, &settings).unwrap()
    }

    #[test]
    fn kits_are_shared_as_their_files() {
        let dir = std::env::temp_dir().join(format!("dzwe_kit_share_{}", std::process::id()));
        let (mine, other) = (dir.join("library"), dir.join("other"));
        let _ = std::fs::remove_dir_all(&dir);
        let file = save_to_library(&test_track_kit(), &mine).unwrap();
        // Exported under a name of the user's, and imported into another library as it was.
        let given = dir.join("My railway.dzkit");
        export(&mine, &file, &given).unwrap();
        let back = import(&given, &other).unwrap();
        assert_eq!(back, file);
        assert_eq!(std::fs::read(other.join(&back)).unwrap(), std::fs::read(mine.join(&file)).unwrap());
        assert_eq!(library(&other).len(), 1);
        // Imported again it is there once; what is not a kit is not taken.
        assert_eq!(import(&given, &other).unwrap(), file);
        assert_eq!(library(&other).len(), 1);
        std::fs::write(dir.join("broken.dzkit"), b"DZKIT\0\0\x01 not really").unwrap();
        assert!(import(&dir.join("broken.dzkit"), &other).is_err());
        assert_eq!(file_stem("My railway / v2"), "My_railway___v2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_track_kit_knows_its_rails() {
        let kit = test_track_kit();
        assert_eq!(kit.manifest.kind(), "track");
        assert!(kit.manifest.track() && !kit.manifest.tunnel() && !kit.manifest.suspended());
        assert!((kit.manifest.gauge - 1.5).abs() < 0.02, "{}", kit.manifest.gauge);
        assert!((kit.manifest.rails - 0.65).abs() < 0.01, "{}", kit.manifest.rails);
        assert!(kit.manifest.warnings.iter().all(|w| !w.contains("metres")), "{:?}", kit.manifest.warnings);
        assert!((rails_of(&kit, "deck").unwrap().1 - 0.3).abs() < 0.01);
        // It keeps what it is through its file, and older kinds stay what they were.
        let back = Kit::from_bytes(&kit.to_bytes(), 1024).unwrap();
        assert_eq!(back.manifest, kit.manifest);
        assert_eq!(kind_of("track"), "track");
        assert_eq!(kind_of(""), "bridge");
        assert_eq!(kind_of("something new"), "bridge");
        // A sample shows tracks, a switch, a crossing and buffer stops.
        assert!(!sample(false, "", Some(Arc::new(kit))).is_empty());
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
