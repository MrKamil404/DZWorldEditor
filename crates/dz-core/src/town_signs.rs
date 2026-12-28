//! The signs with the names of places at the roads into them, as the maps of the game have them.
//!
//! What the game does (measured on Chernarus and Livonia, `settlement_survey town_signs`):
//! * Villages, towns and cities all have the same small signs on two posts: one with the name
//!   for those who come in (`Sign_Balota_start`), and one with the name struck through in red
//!   for those who leave (`Sign_Balota_end`). Every name is a model of its own, so a map with
//!   names of its own needs models of its own.
//! * Each road out of a place has the pair, 209 and 207 of them on Chernarus, 85 and 82 on
//!   Livonia; nearly all on asphalt, some on gravel and hardly any on mud. Each sign stands on
//!   the right of the driver who reads it, about 1.1 m off the edge of the road.
//! * They stand 45 to 80 m from the nearest house. On Chernarus the sign for those who come in
//!   stands about 9 m further out than the other, on Livonia they stand side by side.
//! * The face of the model looks along its -Z, as with the other road signs
//!   (`road_net::signs`).
//!
//! The models here are made anew in the measures of the game's, with the game's own materials
//! and board (`dz\structures\signs\settlements\data`), and a texture with the name; or as boards
//! painted in the look of a country or of the user (`look`). They go into the `generated_signs`
//! folder of the map, which Build packs into a PBO of its own. The project keeps what each was
//! made from ([`SignModel`]), so they are made again where they are missing (a project moved to
//! another computer).
//!
//! The models can also be made without placing them. Signs placed by hand are told from those
//! put at the roads by [`crate::objects::FLAG_TOWN_SIGN`]: only the latter are replaced and
//! taken away here.

use crate::keypoints::{tb_kind, KeyPoint};
use crate::model_info::ModelDb;
use crate::objects::{Obj, ObjectStore, FLAG_TOWN_SIGN};
use crate::road_net::junction::Image;
use crate::world::World;
use anyhow::{Context, Result};
use dayz_road_tool::roads::{self, CatalogPart, PlacedPart};
use forest_core::mlod::Model;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

type P = [f32; 2];

mod look;
mod wear;
pub use look::{looks, pictures_in, read_picture, OwnLook, SignLook, SignPictures, PICTURES};

/// Folder of the map the models go into, packed by Build.
pub const FOLDER: &str = "generated_signs";

const LIVONIA: &str = r"dz\structures_bliss\signs\settlements\data";
const CHERNARUS: &str = r"dz\structures\signs\settlements\data";

/// The styles everyone has: id and name.
pub fn styles() -> Vec<(&'static str, &'static str)> {
    [("auto", "By the letters of the names"), ("chernarus", "Chernarus"), ("livonia", "Livonia")].into_iter().chain(look::looks().into_iter().map(|l| (l.0, l.1))).collect()
}

/// What a sign with some name is made as.
#[derive(Clone, Debug)]
enum Style {
    Chernarus,
    Livonia,
    /// A painted board, with the id of its style and the pictures of its kit.
    Look(String, SignLook, SignPictures),
}

impl Style {
    /// The style `id` for a name; `own` is the look of a kit. A style that is not known here is
    /// taken as `auto`: Livonia for names in Latin letters, Chernarus for Cyrillic ones.
    fn of(id: &str, own: Option<&OwnLook>, text: &str) -> Style {
        if let Some(o) = own {
            return Style::Look(id.to_string(), o.look.sane(), o.pictures.clone());
        }
        match id {
            "chernarus" => Style::Chernarus,
            "livonia" => Style::Livonia,
            _ => match look::looks().into_iter().find(|l| l.0 == id) {
                Some(l) => Style::Look(id.to_string(), l.3.sane(), SignPictures::new()),
                None if text.chars().any(|c| ('\u{400}'..'\u{530}').contains(&c)) => Style::Chernarus,
                None => Style::Livonia,
            },
        }
    }

    fn id(&self) -> &str {
        match self {
            Style::Chernarus => "chernarus",
            Style::Livonia => "livonia",
            Style::Look(id, ..) => id,
        }
    }

    /// The name as the sign has it.
    fn written(&self, text: &str) -> String {
        match self {
            Style::Look(_, l, _) => l.written(text),
            _ => text.to_uppercase(),
        }
    }

    /// How the names of the files its signs share begin.
    fn shared(&self) -> String {
        match self {
            Style::Look(id, l, _) if l.textured => format!("board_{:08x}", crate::road_net::fnv(id.as_bytes()) as u32),
            _ => "board".into(),
        }
    }

    /// The model of the sign and the picture of its face, for the file `texture`; `shared` is how
    /// the game paths of what the signs of a painted style share begin. With `short` the posts
    /// reach only so far under the board.
    fn sign(&self, text: &str, leaving: bool, texture: &str, shared: &str, short: Option<f32>) -> Result<(Model, Image)> {
        let livonia = matches!(self, Style::Livonia);
        match self {
            Style::Look(_, l, pictures) => l.sign(text, leaving, texture, shared, pictures, short),
            _ => Ok((look::game_sign(texture, livonia, leaving, short), look::game_letters(&self.written(text), livonia)?)),
        }
    }
}

/// The two signs of a style, one over the other, to show what it looks like: of the style `id`,
/// or of the look of a kit; with the name `text`, or one of the country.
pub fn sample(id: &str, own: Option<&OwnLook>, text: Option<&str>) -> Vec<crate::road_net::Piece> {
    // One made larger shows its posts too.
    let whole = text.is_some();
    let text = match (text, id) {
        (Some(t), _) => t,
        (None, "chernarus") => "Балота",
        _ => look::looks().into_iter().find(|l| own.is_none() && l.0 == id).map_or("Krypinki", |l| l.2),
    };
    look::sample(&Style::of(id, own, text), text, whole)
}

/// Which places get signs, and at which roads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignSettings {
    /// One of [`styles`], or `kit:<file>`.
    pub style: String,
    /// The look of the kit the style names, for who makes the signs to fill in.
    #[serde(skip)]
    pub own: Option<std::sync::Arc<OwnLook>>,
    pub cities: bool,
    pub villages: bool,
    /// Places of the type `NameLocal`: hamlets, farms and the like.
    pub local: bool,
    /// The signs with the name struck through, for those who leave.
    pub leaving: bool,
    /// Signs at gravel and dirt roads too. Without it, only a place with no other road has them.
    pub dirt_roads: bool,
}

impl Default for SignSettings {
    fn default() -> Self {
        Self { style: "auto".into(), own: None, cities: true, villages: true, local: false, leaving: true, dirt_roads: false }
    }
}

impl SignSettings {
    fn style_for(&self, text: &str) -> Style {
        Style::of(&self.style, self.own.as_deref(), text)
    }

    pub fn takes(&self, k: &KeyPoint) -> bool {
        !text_of(k).is_empty()
            && match tb_kind(&k.kind) {
                "NameCityCapital" | "NameCity" => self.cities,
                "NameVillage" => self.villages,
                "NameLocal" => self.local,
                _ => false,
            }
    }
}

/// What the signs of a place say: its text, or its name without one. A name all in capitals is
/// given as names are written, for the styles that write them so.
pub fn text_of(k: &KeyPoint) -> String {
    let t = if k.text.trim().is_empty() { &k.name } else { &k.text };
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().any(char::is_lowercase) {
        return t;
    }
    let mut first = true;
    t.chars().flat_map(|c| {
        let up = std::mem::replace(&mut first, !c.is_alphanumeric() && c != '\'');
        if up { vec![c] } else { c.to_lowercase().collect() }
    }).collect()
}

// ---------------------------------------------------------------------------------------------
// Models

/// Changes with the look of the models, so that a new version makes them anew.
const LOOK: u32 = 2;

/// What a sign in the folder of the map was made from, kept with the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignModel {
    /// The start of its files' names.
    pub file: String,
    pub text: String,
    pub style: String,
    /// The look of a painted board, as it was when the sign was made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<SignLook>,
    /// Made to be placed by hand: stays though nothing on the map uses it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep: bool,
}

/// The start of the file names of the signs with `text`.
fn base_name(text: &str, style: &Style) -> String {
    let look = match style {
        Style::Chernarus => "Chernarus".to_string(),
        Style::Livonia => "Livonia".to_string(),
        // The name of a kit with pictures says what is in them.
        Style::Look(id, l, _) => serde_json::to_string(l).unwrap_or_default() + if l.textured { id } else { "" },
    };
    let plain: String = text.to_lowercase().chars().map(|c| (crate::map2d::ascii_fold(c) as char).to_ascii_lowercase()).filter(char::is_ascii_alphanumeric).take(24).collect();
    let hash = crate::road_net::fnv(format!("{LOOK}|{look}|{}", style.written(text)).as_bytes()) as u32;
    if plain.is_empty() { format!("sign_{hash:08x}") } else { format!("sign_{plain}_{hash:08x}") }
}

fn end_of(leaving: bool) -> &'static str {
    if leaving { "end" } else { "start" }
}

/// The game path of the sign with `text`.
pub fn model_name(map_id: &str, text: &str, s: &SignSettings, leaving: bool) -> String {
    format!("{}\\{FOLDER}\\{}_{}.p3d", map_id.to_ascii_lowercase(), base_name(text, &s.style_for(text)), end_of(leaving))
}

/// Whether a model is one of the signs made here.
pub fn is_town_sign(path: &str) -> bool {
    path.to_ascii_lowercase().replace('/', "\\").contains(&format!("\\{FOLDER}\\"))
}

/// Writes the files the signs of a style share, those that are not there yet. Not to be done by
/// several at once.
fn write_shared(root: &Path, map_id: &str, style: &Style) -> Result<()> {
    let Style::Look(_, l, pictures) = style else { return Ok(()) };
    let (dir, base) = (root.join(map_id).join(FOLDER), style.shared());
    for (name, f) in look::shared_files(l, pictures, &format!("{}\\{FOLDER}\\{base}", map_id.to_ascii_lowercase())) {
        let file = dir.join(format!("{base}{name}"));
        if !file.is_file() {
            crate::fsutil::atomic_write(&file, &f.bytes())?;
        }
    }
    Ok(())
}

/// Writes the two signs `base` with `text` and their textures, those that are not there yet.
fn write_files(root: &Path, map_id: &str, base: &str, text: &str, style: &Style) -> Result<()> {
    use crate::paa_write::{encode, Format};
    let dir = root.join(map_id).join(FOLDER);
    std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    let at = |n: &str| format!("{}\\{FOLDER}\\{n}", map_id.to_ascii_lowercase());
    let painted = matches!(style, Style::Look(..));
    for leaving in [false, true] {
        let model = dir.join(format!("{base}_{}.p3d", end_of(leaving)));
        // The letters for the board of the game are the same on both signs.
        let picture = if painted { format!("{base}_{}_co.paa", end_of(leaving)) } else { format!("{base}_ca.paa") };
        let file = dir.join(&picture);
        if model.is_file() && file.is_file() {
            continue;
        }
        let (m, i) = style.sign(text, leaving, &at(&picture), &at(&style.shared()), None)?;
        if !file.is_file() {
            crate::fsutil::atomic_write(&file, &encode(&i.rgba, i.width as usize, i.height as usize, if painted { Format::Dxt1 } else { Format::Dxt5 }))?;
        }
        crate::fsutil::atomic_write(&model, &m.write())?;
    }
    Ok(())
}

/// The names on the signs of the places `only` or the settings choose.
pub fn names(w: &World, s: &SignSettings, only: Option<usize>) -> BTreeSet<String> {
    let chosen = |(i, k): &(usize, &KeyPoint)| only.map_or_else(|| s.takes(k), |o| o == *i);
    w.keypoints.iter().enumerate().filter(chosen).map(|(_, k)| text_of(k)).filter(|t| !t.is_empty()).collect()
}

/// Writes the signs with `names` into the folder of the map under `root`, and gives what they
/// were made from, for [`remember`].
pub fn write_models(w: &World, root: &Path, s: &SignSettings, names: &BTreeSet<String>) -> Result<Vec<SignModel>> {
    use rayon::prelude::*;
    // The names decide only between the styles of the game, which share nothing.
    if let Some(t) = names.first() {
        write_shared(root, &w.meta.map_id, &s.style_for(t))?;
    }
    names.par_iter().map(|t| {
        let style = s.style_for(t);
        let file = base_name(t, &style);
        write_files(root, &w.meta.map_id, &file, t, &style)?;
        let id = style.id().to_string();
        Ok(SignModel { file, text: t.clone(), style: id, look: if let Style::Look(_, l, _) = style { Some(l) } else { None }, keep: false })
    }).collect()
}

/// Keeps in the project what signs were made from; with `keep` they stay in the folder though
/// nothing uses them. The kit they are of is kept too when it has pictures.
pub fn remember(w: &mut World, made: Vec<SignModel>, s: &SignSettings, keep: bool) {
    if let (Some(own), Some(file)) = (s.own.as_ref().filter(|o| o.look.textured), crate::road_net::kit::name_in(&s.style)) {
        w.pictures.insert(file.to_string(), own.file.clone());
    }
    // Signs placed before the project kept this were all put at the roads here.
    let older: Vec<(u32, Obj)> = w.objects.iter().filter(|(_, o)| o.flags & FLAG_TOWN_SIGN == 0 && put_here(w, o)).map(|(i, o)| (i, *o)).collect();
    for (i, mut o) in older {
        o.flags |= FLAG_TOWN_SIGN;
        w.objects.update(i, o);
    }
    for mut m in made {
        match w.meta.signs.iter_mut().find(|x| x.file == m.file) {
            Some(x) => x.keep |= keep,
            None => {
                m.keep = keep;
                w.meta.signs.push(m);
            }
        }
    }
}

/// The kits whose pictures the signs of the project need, by their files.
pub fn kits_used(w: &World) -> BTreeSet<String> {
    let of = |m: &SignModel| m.look.as_ref().is_some_and(|l| l.textured).then(|| crate::road_net::kit::name_in(&m.style).map(str::to_string)).flatten();
    if !w.meta.signs.iter().any(|m| of(m).is_some()) {
        return BTreeSet::new();
    }
    let used = files_used(w);
    w.meta.signs.iter().filter(|m| m.keep || used.contains(&m.file)).filter_map(of).collect()
}

/// What the files of the signs on the map begin with.
fn files_used(w: &World) -> HashSet<String> {
    w.objects.histogram().into_iter().filter(|h| h.1 > 0).filter_map(|h| w.objects.models.get(h.0 as usize)).filter(|m| is_town_sign(&m.path)).map(|m| base_of(&m.path)).collect()
}

/// The files of the models that were only made and that nothing on the map uses.
pub fn unused(w: &World) -> usize {
    if !w.meta.signs.iter().any(|m| m.keep) {
        return 0;
    }
    let used = files_used(w);
    w.meta.signs.iter().filter(|m| m.keep && !used.contains(&m.file)).count()
}

/// Lets go of the models that were only made: those nothing on the map uses go with the next
/// [`sync_folder`]. Gives how many there were.
pub fn let_go(w: &mut World) -> usize {
    w.meta.signs.iter_mut().map(|m| std::mem::take(&mut m.keep)).filter(|k| *k).count()
}

/// The start of the names of a sign's files, from the path of its model.
fn base_of(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    file.trim_end_matches(".p3d").rsplit_once('_').map_or(String::new(), |b| b.0.to_string())
}

/// Makes the signs on the map whose models are missing in the folder of the map, takes away the
/// ones no project of the map uses any more, and writes the config of the folder.
pub fn sync_folder(w: &World, root: &Path) -> Result<()> {
    let map_id = &w.meta.map_id;
    let dir = root.join(map_id).join(FOLDER);
    let mut used: HashSet<String> = w.objects.iter().map(|(_, o)| w.objects.model_path(o)).filter(|p| is_town_sign(p)).filter_map(|p| p.rsplit(['\\', '/']).next().map(|n| n.to_ascii_lowercase())).collect();
    used.extend(w.meta.signs.iter().filter(|m| m.keep).flat_map(|m| [false, true].map(|l| format!("{}_{}.p3d", m.file, end_of(l)))));
    if used.is_empty() && !dir.is_dir() {
        return Ok(());
    }
    let there = |n: &str| dir.join(n).is_file() && (dir.join(format!("{}_ca.paa", base_of(n))).is_file() || dir.join(format!("{}_co.paa", n.trim_end_matches(".p3d"))).is_file());
    let missing: BTreeSet<String> = used.iter().filter(|n| !there(n)).map(|n| base_of(n)).collect();
    for base in &missing {
        if let Some(m) = w.meta.signs.iter().find(|m| m.file == *base) {
            let style = match &m.look {
                // The look as it was, and the pictures of the kit the project keeps.
                Some(l) => {
                    let kit = crate::road_net::kit::name_in(&m.style).filter(|_| l.textured).and_then(|f| w.pictures.get(f)).and_then(|b| OwnLook::read(b.clone()).ok());
                    Style::Look(m.style.clone(), l.clone(), kit.map(|k| k.pictures).unwrap_or_default())
                }
                None => Style::of(&m.style, None, &m.text),
            };
            write_shared(root, map_id, &style)?;
            write_files(root, map_id, base, &m.text, &style)?;
            continue;
        }
        // Not kept with the project: made again from the key point with its name.
        let known = w.keypoints.iter().map(text_of).filter(|t| !t.is_empty()).flat_map(|t| styles().into_iter().map(move |s| (Style::of(s.0, None, &t), t.clone()))).find(|(s, t)| base_name(t, s) == *base);
        if let Some((style, text)) = known {
            write_shared(root, map_id, &style)?;
            write_files(root, map_id, base, &text, &style)?;
        }
    }
    if !crate::fsutil::prune_shared(&dir, &w.meta.project_id, &used, |n| n.ends_with(".p3d"))? {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(());
    }
    write_config(&dir, map_id)
}

/// The config of the folder, with a class for each sign: a server that places the objects of a
/// project on a map of the game needs them. Textures no sign has any more go.
fn write_config(dir: &Path, map_id: &str) -> Result<()> {
    let names: BTreeSet<String> = std::fs::read_dir(dir)?.flatten().map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).collect();
    let stems: Vec<&str> = names.iter().filter_map(|n| n.strip_suffix(".p3d")).collect();
    for n in names.iter().filter(|n| n.starts_with("sign_")) {
        let lone = n.strip_suffix("_ca.paa").is_some_and(|b| !stems.iter().any(|s| s.starts_with(b))) || n.strip_suffix("_co.paa").is_some_and(|b| !stems.contains(&b));
        if lone {
            let _ = std::fs::remove_file(dir.join(n));
        }
    }
    // What the boards of a style share goes with the last sign that names it.
    let shared: Vec<&String> = names.iter().filter(|n| n.starts_with("board") && (n.ends_with(".rvmat") || n.ends_with(".paa"))).collect();
    if !shared.is_empty() {
        let mut models = Vec::new();
        for m in &stems {
            models.extend(std::fs::read(dir.join(format!("{m}.p3d")))?.to_ascii_lowercase());
        }
        let models = String::from_utf8_lossy(&models);
        for n in shared {
            // `board.rvmat`, or all of `board_<hash>...` together.
            let start = if n.starts_with("board_") { n.get(..14).unwrap_or(n) } else { "board.rvmat" };
            if !models.contains(&format!("\\{FOLDER}\\{start}")) {
                let _ = std::fs::remove_file(dir.join(n));
            }
        }
    }
    let mut s = format!("class CfgPatches\n{{\n\tclass {map_id}_{FOLDER}\n\t{{\n\t\tunits[]={{}};\n\t\tweapons[]={{}};\n\t\trequiredVersion=0.1;\n\t\trequiredAddons[]={{\"DZ_Data\"}};\n\t}};\n}};\nclass CfgVehicles\n{{\n\tclass HouseNoDestruct;\n");
    for m in stems {
        s += &format!("\tclass Land_{m}: HouseNoDestruct\n\t{{\n\t\tscope=1;\n\t\tmodel=\"\\{}\\{FOLDER}\\{m}.p3d\";\n\t}};\n", map_id.to_ascii_lowercase());
    }
    s += "};\n";
    let file = dir.join("config.cpp");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(s.as_str()) {
        crate::fsutil::atomic_write(&file, s.as_bytes())?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Where they stand

/// Metres between the points roads are followed by.
const STEP: f32 = 4.0;
/// A road is inside a place up to this far from its houses.
const NEAR_HOUSES: f32 = 45.0;
/// Houses this close belong together.
const TOGETHER: f32 = 130.0;
/// A way out of a place shorter than this, or one that comes back so soon, is no road out.
const STUB: f32 = 150.0;
/// The same in cities, which have wide gaps between their parts.
const CITY_STUB: f32 = 300.0;
/// From the edge of a road to a sign.
const OFF_EDGE: f32 = 1.1;

struct Node {
    p: P,
    road: u32,
    /// Not on a bridge or in a tunnel.
    ground: bool,
    /// Joined points: along the road, and where it meets others.
    next: Vec<u32>,
}

struct Road {
    half: f32,
    paved: bool,
}

/// The roads of the map as points joined to each other.
struct Net {
    nodes: Vec<Node>,
    roads: Vec<Road>,
    grid: HashMap<(i32, i32), Vec<u32>>,
}

const CELL: f32 = 20.0;

fn key(p: P) -> (i32, i32) {
    ((p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32)
}

fn dist(a: P, b: P) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn to_segment(p: P, a: P, b: P) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-6)).clamp(0.0, 1.0);
    dist(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}

impl Net {
    fn of(w: &World, root: &Path, catalog: &[CatalogPart]) -> Net {
        let mut net = Net { nodes: Vec::new(), roads: Vec::new(), grid: HashMap::new() };
        let mut widths: HashMap<String, f32> = HashMap::new();
        let mut half = |f: &str| *widths.entry(f.to_string()).or_insert_with(|| crate::road_net::RoadStyle::of_world(Some(root), &w.custom_roads, &w.road_added, f).width * 0.5);
        for r in w.road_lines() {
            if !dayz_road_tool::rails::is_track_family(&r.family) {
                let h = half(&r.family);
                net.add(&r.line, &r.family, h, Some(&r.on_ground));
            }
        }
        // Road parts of a map read from its WRP belong to no road.
        let owned: HashSet<u32> = w.routes.iter().flat_map(|r| r.objects.iter().copied()).collect();
        let file = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or(p).to_ascii_lowercase();
        let by_file: HashMap<String, &CatalogPart> = catalog.iter().map(|c| (file(&c.path), c)).collect();
        let part_of: Vec<Option<&CatalogPart>> = w.objects.models.iter().map(|m| m.path.to_ascii_lowercase().contains("\\roads\\").then(|| by_file.get(&file(&m.path)).copied()).flatten()).collect();
        for (id, o) in w.objects.iter() {
            let Some(c) = part_of.get(o.model as usize).copied().flatten() else { continue };
            if owned.contains(&id) || !w.object_in_world(o) || dayz_road_tool::rails::is_track_family(&c.family) {
                continue;
            }
            let part = PlacedPart { model: c.path.clone(), reverse: false, position: [o.x as f64, o.z as f64], rotation: o.yaw as f64 };
            let line: Vec<P> = roads::centerline(&[part], std::slice::from_ref(c)).iter().map(|p| p.map(|v| v as f32)).collect();
            let family = if roads::is_crossroad_name(&c.path) { roads::crossroad_arms(&c.path).and_then(|a| a[0].clone()).unwrap_or_else(|| c.family.clone()) } else { c.family.clone() };
            let h = half(&family);
            net.add(&line, &family, h, None);
        }
        net.join();
        net
    }

    fn add(&mut self, line: &[P], family: &str, half: f32, on_ground: Option<&[Vec<P>]>) {
        if line.len() < 2 {
            return;
        }
        let road = self.roads.len() as u32;
        self.roads.push(Road { half, paved: crate::dressing::is_paved(family) });
        let first = self.nodes.len() as u32;
        let ground = |p: P| on_ground.is_none_or(|g| g.iter().any(|l| l.windows(2).any(|s| to_segment(p, s[0], s[1]) < 0.5)));
        for (k, s) in line.windows(2).enumerate() {
            let n = (dist(s[0], s[1]) / STEP).ceil().max(1.0) as usize;
            for i in (if k == 0 { 0 } else { 1 })..=n {
                let t = i as f32 / n as f32;
                let p = [s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t];
                self.nodes.push(Node { p, road, ground: ground(p), next: Vec::new() });
            }
        }
        for i in first..self.nodes.len() as u32 {
            if i > first {
                self.nodes[i as usize].next.push(i - 1);
                self.nodes[i as usize - 1].next.push(i);
            }
            self.grid.entry(key(self.nodes[i as usize].p)).or_default().push(i);
        }
    }

    fn near(&self, p: P, r: f32) -> impl Iterator<Item = (u32, f32)> + '_ {
        let (a, b) = (key([p[0] - r, p[1] - r]), key([p[0] + r, p[1] + r]));
        (a.0..=b.0).flat_map(move |i| (a.1..=b.1).map(move |j| (i, j))).filter_map(|c| self.grid.get(&c)).flatten().map(move |&n| (n, dist(self.nodes[n as usize].p, p))).filter(move |(_, d)| *d <= r)
    }

    /// Joins the roads where they meet: at their points close together, and at an end that
    /// stops at the side of another road.
    fn join(&mut self) {
        let mut links = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            let others = |r: f32| self.near(n.p, r).filter(|(k, _)| self.nodes[*k as usize].road != n.road);
            let mut any = false;
            for (k, _) in others(STEP * 0.8) {
                links.push((i as u32, k));
                any = true;
            }
            if !any && n.next.len() < 2 {
                if let Some((k, _)) = others(16.0).min_by(|a, b| a.1.total_cmp(&b.1)) {
                    links.push((i as u32, k));
                }
            }
        }
        for (a, b) in links {
            for (a, b) in [(a, b), (b, a)] {
                let next = &mut self.nodes[a as usize].next;
                if !next.contains(&b) {
                    next.push(b);
                }
            }
        }
    }

    /// The way on along the road from `at`, coming from `from`: straight on where it splits,
    /// through points `ok` takes, for up to `length` metres.
    fn follow(&self, from: u32, at: u32, length: f32, ok: impl Fn(u32) -> bool) -> Vec<u32> {
        let mut path = vec![at];
        let (mut before, mut now, mut done) = (self.nodes[from as usize].p, at, 0.0);
        let mut seen: HashSet<u32> = [from, at].into();
        while done < length {
            let p = self.nodes[now as usize].p;
            let d = [p[0] - before[0], p[1] - before[1]];
            let best = self.nodes[now as usize].next.iter().copied().filter(|n| !seen.contains(n) && ok(*n)).filter_map(|n| {
                let q = self.nodes[n as usize].p;
                let e = [q[0] - p[0], q[1] - p[1]];
                let l = e[0].hypot(e[1]);
                // Points of two road parts in one place say nothing of the direction.
                let c = if l < 0.3 { 0.99 } else { (d[0] * e[0] + d[1] * e[1]) / (l * d[0].hypot(d[1])).max(1e-6) };
                (c > 0.3).then_some((n, c))
            }).max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((n, _)) = best else { break };
            let l = dist(self.nodes[n as usize].p, p);
            if l > 0.3 {
                before = p;
            }
            done += l;
            seen.insert(n);
            path.push(n);
            now = n;
        }
        path
    }
}

/// One sign to be placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The key point it names.
    pub place: usize,
    pub leaving: bool,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
}

/// Where signs go, and the places that get none.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub spots: Vec<Spot>,
    /// Key points with no road out of them.
    pub without_roads: Vec<usize>,
}

/// How far a place can reach from its key point.
fn reach_of(k: &KeyPoint) -> f32 {
    match tb_kind(&k.kind) {
        "NameCityCapital" => 1800.0,
        "NameCity" => 1300.0,
        "NameVillage" => 650.0,
        _ => 300.0,
    }
}

/// The houses of each place: those that stand together round its key point, each with the place
/// nearest to it for its size.
fn houses(w: &World, db: &ModelDb, places: &[usize]) -> Vec<Vec<P>> {
    let kinds: Vec<bool> = w.objects.models.iter().map(|m| {
        matches!(crate::dressing::building_kind(&m.path), Some(k) if k != crate::dressing::BuildingKind::Military)
            && !matches!(crate::world::object_group(&m.path), Some(g) if g != 1)
            && crate::check::is_house(&m.path, &db.get(&m.path))
    }).collect();
    let mut mine: Vec<Vec<P>> = vec![Vec::new(); places.len()];
    for (_, o) in w.objects.iter().filter(|(_, o)| kinds.get(o.model as usize) == Some(&true) && w.object_in_world(o)) {
        let p = [o.x, o.z];
        let best = places.iter().enumerate().map(|(i, &k)| {
            let k = &w.keypoints[k];
            (i, dist(p, [k.x, k.z]) / reach_of(k))
        }).filter(|b| b.1 <= 1.0).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = best {
            mine[i].push(p);
        }
    }
    for (list, &k) in mine.iter_mut().zip(places) {
        let at = [w.keypoints[k].x, w.keypoints[k].z];
        // From the houses round the key point on to all that stand near one of the place.
        let first = list.iter().map(|p| dist(*p, at)).fold(f32::MAX, f32::min).max(150.0) + 1.0;
        let mut taken: Vec<bool> = list.iter().map(|p| dist(*p, at) < first).collect();
        let mut stack: Vec<usize> = (0..list.len()).filter(|&i| taken[i]).collect();
        while let Some(i) = stack.pop() {
            for j in 0..list.len() {
                if !taken[j] && dist(list[i], list[j]) < TOGETHER {
                    taken[j] = true;
                    stack.push(j);
                }
            }
        }
        let mut t = taken.iter();
        list.retain(|_| *t.next().unwrap());
    }
    mine
}

/// The roads out of the places `mine[place]` says are inside: each the last point inside and the
/// first one outside.
fn exits(net: &Net, size: f32, stub: f32, inside: &mut HashSet<u32>) -> Vec<(u32, u32)> {
    let crossings = |inside: &HashSet<u32>| -> Vec<(u32, u32)> {
        let mut v: Vec<(u32, u32)> = inside.iter().flat_map(|&i| net.nodes[i as usize].next.iter().filter(|o| !inside.contains(o)).map(move |&o| (i, o))).collect();
        v.sort_unstable();
        v
    };
    let len = |a: u32, b: u32| dist(net.nodes[a as usize].p, net.nodes[b as usize].p);
    for _ in 0..4 {
        let mut add: Vec<u32> = Vec::new();
        let mut known: HashSet<u32> = HashSet::new();
        for (from, o) in crossings(inside) {
            // Everything that can be reached outside, as far as a stub goes.
            if known.insert(o) {
                let (mut seen, mut stack, mut total) = (HashSet::from([o]), vec![o], 0.0);
                let mut edge = false;
                while let Some(n) = stack.pop() {
                    let p = net.nodes[n as usize].p;
                    // Roads run on past the edge of the map.
                    edge |= p.iter().any(|v| *v < 30.0 || *v > size - 30.0);
                    for &m in net.nodes[n as usize].next.iter().filter(|m| !inside.contains(m)) {
                        if seen.insert(m) {
                            total += len(n, m);
                            stack.push(m);
                        }
                    }
                    if total > stub || edge {
                        break;
                    }
                }
                if total <= stub && !edge {
                    add.extend(&seen);
                    known.extend(seen);
                    continue;
                }
            }
            // The road itself, when it soon comes back in.
            let way = net.follow(from, o, stub, |_| true);
            let mut done = 0.0;
            for (k, s) in way.windows(2).enumerate() {
                done += len(s[0], s[1]);
                if done > stub {
                    break;
                }
                if inside.contains(&s[1]) {
                    add.extend(&way[..=k]);
                    break;
                }
            }
        }
        if add.is_empty() {
            break;
        }
        inside.extend(add);
    }
    crossings(inside)
}

/// Whether a sign can stand at `p`: off all roads, clear of what is there and not in a ditch.
fn is_free(w: &World, db: &ModelDb, net: &Net, p: P, road_height: f32) -> bool {
    for (n, _) in net.near(p, 20.0) {
        let a = &net.nodes[n as usize];
        let half = net.roads[a.road as usize].half;
        let d = a.next.iter().filter(|m| net.nodes[**m as usize].road == a.road).map(|&m| to_segment(p, a.p, net.nodes[m as usize].p)).fold(dist(p, a.p), f32::min);
        if d < half + OFF_EDGE - 0.3 {
            return false;
        }
    }
    let ground = w.height.sample(p[0], p[1]);
    if ground < w.meta.sea_level + 0.2 || (ground - road_height).abs() > 1.6 {
        return false;
    }
    let mut free = true;
    w.objects.for_each_in(p[0] - 25.0, p[1] - 25.0, p[0] + 25.0, p[1] + 25.0, |_, o| {
        if !free || !w.object_in_world(o) {
            return;
        }
        let path = w.objects.model_path(o);
        let lower = path.to_ascii_lowercase();
        if is_town_sign(path) || ["\\roads\\", "wire", "decal", "sidewalk"].iter().any(|k| lower.contains(k)) {
            return;
        }
        if crate::world::object_group(path) == Some(0) {
            free = dist(p, [o.x, o.z]) > 1.4;
            return;
        }
        let i = db.get(path);
        let (s, c) = o.yaw.to_radians().sin_cos();
        let (dx, dz) = (p[0] - o.x, p[1] - o.z);
        let l = [dx * c - dz * s, dx * s + dz * c];
        const ROOM: f32 = 0.8;
        free = !(l[0] > i.min[0] * o.scale - ROOM && l[0] < i.max[0] * o.scale + ROOM && l[1] > i.min[2] * o.scale - ROOM && l[1] < i.max[2] * o.scale + ROOM);
    });
    free
}

/// A copy of the map with what [`plan`] and [`write_models`] look at, for another thread.
pub fn copy_for_plan(w: &World) -> World {
    let mut c = w.lite_land();
    c.objects = w.objects.clone();
    c.keypoints = w.keypoints.clone();
    c.routes = w.routes.clone();
    c.road_net = w.road_net.clone();
    c.road_added = w.road_added.clone();
    c.custom_roads = w.custom_roads.clone();
    c
}

/// Where the signs of the places go; `only` one key point, or all the settings take.
/// `catalog` has the road parts, for maps whose roads are only parts placed one by one.
pub fn plan(w: &World, db: &ModelDb, catalog: &[CatalogPart], s: &SignSettings, only: Option<usize>) -> Plan {
    let mut out = Plan::default();
    // Every settlement has its houses, so that none counts those of its neighbour.
    let places: Vec<usize> = (0..w.keypoints.len()).filter(|&i| only == Some(i) || crate::keypoints::is_town(&w.keypoints[i].kind) || s.takes(&w.keypoints[i])).collect();
    let wanted = |k: usize| if only.is_some() { only == Some(k) && !text_of(&w.keypoints[k]).is_empty() } else { s.takes(&w.keypoints[k]) };
    if !places.iter().any(|&k| wanted(k)) {
        return out;
    }
    let net = Net::of(w, db.root(), catalog);
    let homes = houses(w, db, &places);
    // The place each point of a road is in: that of the nearest house.
    let mut place_of: HashMap<u32, (usize, f32)> = HashMap::new();
    let mut mark = |n: u32, i: usize, d: f32| {
        let e = place_of.entry(n).or_insert((i, d));
        if d < e.1 {
            *e = (i, d);
        }
    };
    for (i, (&k, list)) in places.iter().zip(&homes).enumerate() {
        let k = &w.keypoints[k];
        if list.is_empty() {
            // No houses: the size of the key point says how far the place goes.
            for (n, d) in net.near([k.x, k.z], k.width.max(k.height).clamp(60.0, 1500.0)) {
                mark(n, i, d + NEAR_HOUSES);
            }
        }
        for h in list {
            for (n, d) in net.near(*h, NEAR_HOUSES) {
                mark(n, i, d);
            }
        }
    }
    // Signs that stay where they are: those of the map itself, those placed by hand and, for one
    // place, those of the others.
    let old = old_signs(w, only);
    let mut stand: Vec<P> = Vec::new();
    let mut of_the_map: Vec<P> = Vec::new();
    for (id, o) in w.objects.iter().filter(|(_, o)| w.object_in_world(o)) {
        let path = w.objects.model_path(o);
        if is_town_sign(path) && put_here(w, o) {
            if !old.contains(&id) {
                stand.push([o.x, o.z]);
            }
        } else if is_town_sign(path) || path.to_ascii_lowercase().contains("\\signs\\settlements\\") {
            of_the_map.push([o.x, o.z]);
        }
    }
    for (i, &k) in places.iter().enumerate().filter(|(_, k)| wanted(**k)) {
        let mut inside: HashSet<u32> = place_of.iter().filter(|(_, v)| v.0 == i).map(|(n, _)| *n).collect();
        let mut ways: Vec<(u32, u32, Vec<u32>)> = exits(&net, w.meta.size_m(), if tb_kind(&w.keypoints[k].kind).starts_with("NameCity") { CITY_STUB } else { STUB }, &mut inside).into_iter().map(|(a, b)| (a, b, net.follow(a, b, 80.0, |n| !inside.contains(&n)))).collect();
        let paved = |v: &[u32]| net.roads[net.nodes[v[v.len().min(6) - 1] as usize].road as usize].paved;
        if !s.dirt_roads && ways.iter().any(|x| paved(&x.2)) {
            ways.retain(|x| paved(&x.2));
        }
        // The longest way first, as points where roads meet can start several along one road.
        ways.sort_by_key(|x| (std::cmp::Reverse(x.2.len()), x.0, x.1));
        let mut taken: Vec<(P, P)> = Vec::new();
        for (from, first, way) in ways {
            let at = |n: u32| net.nodes[n as usize].p;
            // From inside the place to well outside it.
            let mut back = net.follow(first, from, 14.0, |n| inside.contains(&n));
            back.reverse();
            let start: f32 = back.windows(2).map(|s| dist(at(s[0]), at(s[1]))).sum::<f32>() + dist(at(from), at(first));
            let line: Vec<u32> = back.into_iter().chain(way.iter().copied()).collect();
            let total: f32 = line.windows(2).map(|s| dist(at(s[0]), at(s[1]))).sum();
            if total - start < 20.0 {
                continue;
            }
            // Signs stay on this side of the next junction.
            let mut to_junction = f32::MAX;
            let mut run = 0.0;
            for s in way.windows(2) {
                run += dist(at(s[0]), at(s[1]));
                let n = &net.nodes[s[1] as usize];
                let splits = n.next.iter().any(|m| {
                    let q = at(*m);
                    let e = [q[0] - n.p[0], q[1] - n.p[1]];
                    let d = [n.p[0] - at(s[0])[0], n.p[1] - at(s[0])[1]];
                    let l = e[0].hypot(e[1]) * d[0].hypot(d[1]);
                    l > 0.5 && ((d[0] * e[0] + d[1] * e[1]) / l).abs() < 0.8
                });
                if run > 25.0 && splits {
                    to_junction = run - 10.0;
                    break;
                }
            }
            let point = |along: f32| -> (P, P, u32) {
                let mut left = along.clamp(0.0, total - 0.01);
                let mut last = (at(line[0]), [0.0, 1.0], line[0]);
                for s in line.windows(2) {
                    let (a, b) = (at(s[0]), at(s[1]));
                    let l = dist(a, b);
                    if l > 0.05 {
                        let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
                        last = ([a[0] + u[0] * left.min(l), a[1] + u[1] * left.min(l)], u, s[0]);
                        if left <= l {
                            break;
                        }
                    }
                    left -= l;
                }
                last
            };
            let (p, u, _) = point(start + 8.0);
            // Several streets that lead over into the next place need the signs only once.
            let next_place = way.iter().take(12).any(|n| place_of.get(n).is_some_and(|v| v.0 != i));
            if taken.iter().any(|(q, v)| (dist(p, *q) < 45.0 && u[0] * v[0] + u[1] * v[1] > 0.7) || (next_place && dist(p, *q) < 200.0)) {
                continue;
            }
            taken.push((p, u));
            if of_the_map.iter().any(|q| dist(p, *q) < 60.0) {
                continue;
            }
            // Where one place ends at the next, its signs stand on its own side.
            let begin = if place_of.get(&first).is_some_and(|v| v.0 != i) { -4.0 } else { 8.0 };
            let apart = if matches!(s.style_for(&text_of(&w.keypoints[k])), Style::Chernarus) { 9.0 } else { 1.0 };
            let limit = to_junction.min(total - start - 4.0).max(begin + 1.0);
            for leaving in [false, true] {
                if leaving && !s.leaving {
                    continue;
                }
                let wish = if leaving { begin } else { (begin + apart).min(limit) };
                let spot = |along: f32| {
                    let (c, u, n) = point(start + along);
                    let road = &net.roads[net.nodes[n as usize].road as usize];
                    let side = if leaving { 1.0 } else { -1.0 };
                    let off = side * (road.half + OFF_EDGE);
                    let p = [c[0] + u[1] * off, c[1] - u[0] * off];
                    // Its face, along -Z, looks at the driver who comes.
                    let yaw = if leaving { u[0].atan2(u[1]) } else { (-u[0]).atan2(-u[1]) };
                    (p, yaw.to_degrees(), c, net.nodes[n as usize].ground)
                };
                let good = |along: f32| {
                    let (p, _, c, ground) = spot(along);
                    ground && stand.iter().all(|q| dist(p, *q) > 3.0) && is_free(w, db, &net, p, w.height.sample(c[0], c[1]))
                };
                // The nearest free place, further out rather than closer in.
                let mut tries: Vec<f32> = (0..30).map(|k| wish + k as f32 * 2.0).filter(|a| *a <= limit).collect();
                tries.extend((1..4).map(|k| wish - k as f32 * 2.0).filter(|a| start + a > 0.0));
                let along = tries.iter().copied().find(|a| good(*a)).unwrap_or(wish);
                let (p, yaw, _, _) = spot(along);
                // None stands quite straight.
                let askew = (crate::road_net::fnv(format!("{:.0} {:.0}", p[0], p[1]).as_bytes()) % 700) as f32 / 100.0 - 3.5;
                stand.push(p);
                out.spots.push(Spot { place: k, leaving, x: p[0], z: p[1], yaw: (yaw + askew).rem_euclid(360.0) });
            }
        }
        if taken.is_empty() {
            out.without_roads.push(k);
        }
    }
    out
}

/// Whether a sign was put at its road here, not placed by hand. Signs of projects that do not
/// say what their models were made from were all put here.
fn put_here(w: &World, o: &Obj) -> bool {
    let path = w.objects.model_path(o);
    is_town_sign(path) && (o.flags & FLAG_TOWN_SIGN != 0 || { let b = base_of(path); !w.meta.signs.iter().any(|m| m.file == b) })
}

/// The signs made before that new ones take the place of: all, or those of one key point (with
/// its name, or with a name no key point has any more when it is the nearest).
fn old_signs(w: &World, only: Option<usize>) -> HashSet<u32> {
    let signs = w.objects.iter().filter(|(_, o)| put_here(w, o));
    let Some(k) = only else { return signs.map(|s| s.0).collect() };
    let names: Vec<String> = w.keypoints.iter().map(|p| text_of(p).to_uppercase()).collect();
    // The names by the files of their signs.
    let mut said: HashMap<String, String> = names.iter().filter(|n| !n.is_empty()).flat_map(|n| [Style::Chernarus, Style::Livonia].map(|s| (base_name(n, &s), n.clone()))).collect();
    said.extend(w.meta.signs.iter().map(|m| (m.file.clone(), m.text.to_uppercase())));
    signs.filter(|(_, o)| {
        if let Some(n) = said.get(&base_of(w.objects.model_path(o))).filter(|n| names.contains(n)) {
            return names.get(k) == Some(n);
        }
        let near = w.keypoints.iter().enumerate().filter(|(_, p)| crate::keypoints::is_town(&p.kind)).min_by(|a, b| dist([o.x, o.z], [a.1.x, a.1.z]).total_cmp(&dist([o.x, o.z], [b.1.x, b.1.z])));
        near.is_some_and(|n| n.0 == k)
    }).map(|s| s.0).collect()
}

/// The names on the signs of the plan.
pub fn names_in(w: &World, plan: &Plan) -> BTreeSet<String> {
    plan.spots.iter().filter_map(|p| Some(text_of(w.keypoints.get(p.place)?))).collect()
}

/// The models of the signs with `names`, as objects name them.
pub fn models(w: &World, s: &SignSettings, names: &BTreeSet<String>) -> BTreeSet<String> {
    names.iter().flat_map(|t| [false, true].map(|l| ObjectStore::normalize_path(&model_name(&w.meta.map_id, t, s, l)))).collect()
}

/// Puts the signs of the plan on the map, in place of the ones made before. Returns what
/// changed, to undo it.
pub fn place(w: &mut World, s: &SignSettings, plan: &Plan, only: Option<usize>) -> Vec<(u32, Option<Obj>, Option<Obj>)> {
    let mut old: Vec<u32> = old_signs(w, only).into_iter().collect();
    old.sort_unstable();
    let layer = old.first().and_then(|i| w.objects.get(*i)).map_or_else(|| w.target_layer(), |o| o.layer());
    let mut change: Vec<_> = w.objects.remove_many(&old).into_iter().map(|(i, o)| (i, Some(o), None)).collect();
    let map_id = w.meta.map_id.clone();
    let objects: Vec<Obj> = plan.spots.iter().filter_map(|p| {
        let text = text_of(w.keypoints.get(p.place)?);
        let model = w.objects.intern(&ObjectStore::normalize_path(&model_name(&map_id, &text, s, p.leaving)));
        let mut o = Obj { x: p.x, z: p.z, elevation: 0.0, yaw: p.yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: FLAG_TOWN_SIGN };
        o.set_layer(layer);
        Some(o)
    }).collect();
    let n = objects.len();
    change.extend(w.objects.insert_many(objects, n).into_iter().map(|(i, o)| (i, None, Some(o))));
    change
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{RoadRoute, WorldMeta};
    use forest_core::mlod::{LOD_FIRE, LOD_GEOMETRY, LOD_VIEW};

    fn road(id: u64, family: &str, points: &[P]) -> RoadRoute {
        RoadRoute { motorway: None, id, name: format!("r{id}"), family: family.into(), points: points.to_vec(), centerline: points.to_vec(), objects: Vec::new(), decks: Vec::new(), terrain_route: false, settings: Default::default(), grade: false, grade_width: 8.0, grade_falloff: 4.0, grading: Default::default(), profile: Vec::new(), modifier: None, parts: Vec::new(), fitted: Vec::new(), method: Default::default() }
    }

    fn point(name: &str, kind: &str, x: f32, z: f32) -> KeyPoint {
        KeyPoint { name: name.into(), text: name.into(), kind: kind.into(), x, z, width: 100.0, height: 100.0, ..Default::default() }
    }

    /// A village and a city on one straight road that runs north, and a dirt road out of the
    /// village to the east.
    fn world() -> World {
        let mut w = World::new(WorldMeta::new("SignTest", 512, 4.0), 10.0);
        w.routes.push(road(1, "asf2", &[[1000.0, 100.0], [1000.0, 1900.0]]));
        w.routes.push(road(2, "grav", &[[1000.0, 500.0], [1700.0, 500.0]]));
        w.keypoints = vec![point("Żółwiny", "NameVillage", 1000.0, 500.0), point("Ostrowiec", "NameCity", 1000.0, 1400.0), point("Hill 100", "Hill", 1000.0, 1000.0)];
        w
    }

    fn made(w: &World, s: &SignSettings, only: Option<usize>) -> Plan {
        plan(w, &ModelDb::new("Z:\\no such drive"), &[], s, only)
    }

    #[test]
    fn every_road_out_has_the_pair_on_the_right_of_who_reads_it() {
        let w = world();
        let p = made(&w, &SignSettings::default(), None);
        assert!(p.without_roads.is_empty());
        assert_eq!(made(&copy_for_plan(&w), &SignSettings::default(), None).spots, p.spots);
        assert_eq!(p.spots.len(), 8, "two paved roads out of each place: {:?}", p.spots);
        for s in &p.spots {
            let k = &w.keypoints[s.place];
            let out = (s.z - k.z).signum();
            assert!((100.0..150.0).contains(&((s.z - k.z) * out)), "at the edge of the place: {s:?}");
            // Going north, right is east (+x). Who comes in drives against `out`.
            let right = if s.leaving { out } else { -out };
            assert!((3.0..8.0).contains(&((s.x - 1000.0) * right)), "beside the road: {s:?}");
            // The face looks along -Z of the model, towards who comes.
            let yaw = s.yaw.to_radians();
            let face = -yaw.cos() * if s.leaving { -out } else { out };
            assert!(face > 0.98, "{s:?}");
        }
        let all = made(&w, &SignSettings { dirt_roads: true, leaving: false, ..Default::default() }, None);
        assert_eq!(all.spots.len(), 5, "the dirt road too, but nothing for who leaves");
        assert!(made(&w, &SignSettings { cities: false, ..Default::default() }, None).spots.iter().all(|s| s.place == 0));
        let mut alone = w.clone();
        alone.routes.clear();
        assert_eq!(made(&alone, &SignSettings::default(), None).without_roads, [0, 1]);
    }

    #[test]
    fn signs_made_again_take_the_place_of_the_old_ones() {
        let mut w = world();
        let s = SignSettings::default();
        let first = made(&w, &s, None);
        assert_eq!(place(&mut w, &s, &first, None).len(), 8);
        assert!(w.objects.iter().all(|(_, o)| is_town_sign(w.objects.model_path(o))));
        // One place under a new name: its old signs go, those of the other stay.
        w.keypoints[0].text = "Nowe Żółwiny".into();
        let one = made(&w, &s, Some(0));
        assert_eq!(one.spots.len(), 4);
        let change = place(&mut w, &s, &one, Some(0));
        assert_eq!((change.iter().filter(|c| c.2.is_none()).count(), change.iter().filter(|c| c.1.is_none()).count()), (4, 4));
        assert_eq!(w.objects.iter().count(), 8);
        let all = made(&w, &s, None);
        place(&mut w, &s, &all, None);
        assert_eq!(w.objects.iter().count(), 8);
        assert_eq!(place(&mut w, &s, &Plan::default(), None).len(), 8);
        assert_eq!(w.objects.iter().count(), 0);
    }

    #[test]
    fn a_road_with_signs_of_the_map_gets_no_more() {
        let mut w = world();
        let model = w.objects.intern(r"dz\structures\signs\settlements\sign_balota_start.p3d");
        w.objects.insert_many(vec![Obj { x: 1005.0, z: 620.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 }], 1);
        let p = made(&w, &SignSettings::default(), Some(0));
        assert!(p.spots.len() == 2 && p.spots.iter().all(|s| s.z < 500.0), "{:?}", p.spots);
    }

    #[test]
    fn the_folder_holds_what_the_map_uses_and_is_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = world();
        w.keypoints[1].text = "Новодмитровск".into();
        let s = SignSettings::default();
        let p = made(&w, &s, None);
        let made_of = write_models(&w, dir.path(), &s, &names_in(&w, &p)).unwrap();
        remember(&mut w, made_of, &s, false);
        place(&mut w, &s, &p, None);
        sync_folder(&w, dir.path()).unwrap();
        let folder = dir.path().join("SignTest").join(FOLDER);
        let files = || { let mut v: Vec<String> = std::fs::read_dir(&folder).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".p3d") || n.ends_with(".paa") || n == "config.cpp").collect()).unwrap_or_default(); v.sort(); v };
        let all = files();
        assert_eq!(all.len(), 7, "two models and a texture for each of two names, and the config: {all:?}");
        assert!(all.iter().any(|f| f.starts_with("sign_zolwiny_") && f.ends_with("_start.p3d")), "{all:?}");
        for o in w.objects.iter().map(|(_, o)| w.objects.model_path(o)) {
            assert!(dir.path().join(o).is_file(), "{o}");
        }
        let config = std::fs::read_to_string(folder.join("config.cpp")).unwrap();
        assert_eq!(config.matches(": HouseNoDestruct").count(), 4);
        let file = folder.join(all.iter().find(|f| f.ends_with("_end.p3d")).unwrap());
        let m = Model::read(&std::fs::read(&file).unwrap()).unwrap();
        // Normals are kept inwards. The board of the front, with the red bar of the sign for who leaves, lies before its back.
        let l = m.lod(1.0).unwrap();
        let z = |out: f32| l.faces.iter().filter(|f| f.texture.contains("base")).filter(|f| (0..f.count as usize).all(|k| l.normals[f.vertices[k].normal as usize][2] == -out)).flat_map(|f| f.vertices[..f.count as usize].iter().map(|v| l.points[v.point as usize].0[2])).fold(f32::MIN, f32::max);
        assert!(z(-1.0) < z(1.0), "{} {}", z(-1.0), z(1.0));
        assert!([LOD_GEOMETRY, LOD_VIEW, LOD_FIRE].iter().all(|l| !m.lod(*l).unwrap().faces.is_empty()));
        // Lost files come back, and those of a name no longer used go.
        std::fs::remove_file(&file).unwrap();
        sync_folder(&w, dir.path()).unwrap();
        assert_eq!(files(), all);
        w.keypoints.remove(1);
        let p = made(&w, &s, None);
        place(&mut w, &s, &p, None);
        sync_folder(&w, dir.path()).unwrap();
        assert_eq!(files().len(), 4, "{:?}", files());
        place(&mut w, &s, &Plan::default(), None);
        sync_folder(&w, dir.path()).unwrap();
        assert!(files().is_empty());
    }

    /// Files of the signs of the map, sorted.
    fn files(root: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(root.join("SignTest").join(FOLDER)).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".p3d") || n.ends_with(".paa")).collect()).unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn models_made_without_placing_stay_and_signs_placed_by_hand_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = world();
        let s = SignSettings { style: "poland".into(), ..Default::default() };
        let chosen = names(&w, &s, None);
        assert_eq!(chosen.iter().map(String::as_str).collect::<Vec<_>>(), ["Ostrowiec", "Żółwiny"]);
        assert_eq!(names(&w, &s, Some(0)).len(), 1);
        let recipes = write_models(&w, dir.path(), &s, &chosen).unwrap();
        remember(&mut w, recipes, &s, true);
        sync_folder(&w, dir.path()).unwrap();
        assert_eq!(files(dir.path()).len(), 8, "two models and two textures for each name");
        assert_eq!(w.objects.iter().count(), 0);
        for _ in 0..2 {
            sync_folder(&w, dir.path()).unwrap();
            assert_eq!(files(dir.path()).len(), 8, "a build keeps them though nothing uses them");
        }
        // One by hand at the road north out of the village: that road gets no other.
        let model = w.objects.intern(&ObjectStore::normalize_path(&model_name("SignTest", "Żółwiny", &s, false)));
        let by_hand = w.objects.insert(Obj { x: 1005.0, z: 620.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 });
        let p = made(&w, &s, None);
        assert_eq!(p.spots.len(), 6);
        place(&mut w, &s, &p, None);
        assert_eq!(w.objects.iter().count(), 7);
        assert_eq!(made(&w, &s, None).spots, p.spots, "the same again");
        assert_eq!(place(&mut w, &s, &Plan::default(), None).len(), 6);
        assert!(w.objects.get(by_hand).is_some());
        // Let go, those of the other name leave; what is on the map stays.
        assert_eq!(let_go(&mut w), 2);
        sync_folder(&w, dir.path()).unwrap();
        let left = files(dir.path());
        assert!(left.iter().any(|f| f.starts_with("sign_zolwiny_") && f.ends_with("_start.p3d")), "{left:?}");
        assert!(!left.iter().any(|f| f.starts_with("sign_ostrowiec_")), "{left:?}");
        // On another computer it is made again, also for a name no key point has any more, in a
        // look only the project knows.
        let picture = |c: u8| std::sync::Arc::new(Image { width: 8, height: 4, rgba: [c, 90, 40, 255].repeat(32) });
        let pictures: SignPictures = [("front", 200), ("back", 90), ("post", 60), ("normal", 128)].map(|(k, c)| (k.to_string(), picture(c))).into();
        let kit = crate::road_net::kit::Kit::of_signs("Mine", SignLook { capitals: true, thick: 0.04, square_posts: true, ..Default::default() }, &pictures);
        let own = OwnLook::read(std::sync::Arc::new(kit.to_bytes())).unwrap();
        assert!(own.look.textured && own.pictures.len() == 4);
        let look = own.look.clone();
        let s = SignSettings { style: "kit:mine-1.dzkit".into(), own: Some(std::sync::Arc::new(own)), ..Default::default() };
        let recipes = write_models(&w, dir.path(), &s, &names(&w, &s, Some(1))).unwrap();
        assert_eq!(recipes[0].look, Some(look));
        remember(&mut w, recipes, &s, true);
        let back: crate::world::WorldMeta = serde_json::from_str(&serde_json::to_string(&w.meta).unwrap()).unwrap();
        assert_eq!(back, w.meta);
        assert_eq!(crate::pictures::used_in_world(&w).into_iter().collect::<Vec<_>>(), ["mine-1.dzkit"], "its pictures go with the project");
        let shared = |root: &Path| files(root).into_iter().filter(|f| f.starts_with("board_")).count();
        assert_eq!(shared(dir.path()), 3);
        w.keypoints.clear();
        let other = tempfile::tempdir().unwrap();
        sync_folder(&w, other.path()).unwrap();
        assert_eq!(files(other.path()), files(dir.path()).into_iter().filter(|f| !f.starts_with("sign_zolwiny_") || f.contains("_start")).chain(files(other.path()).into_iter().filter(|f| f.starts_with("sign_zolwiny_") && f.contains("_end"))).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>());
        for o in w.objects.iter().map(|(_, o)| w.objects.model_path(o)) {
            assert!(other.path().join(o).is_file(), "{o}");
        }
        let_go(&mut w);
        sync_folder(&w, other.path()).unwrap();
        assert_eq!(shared(other.path()), 0);
        assert!(crate::pictures::used_in_world(&w).is_empty());
    }

    #[test]
    fn signs_of_projects_without_their_making_count_as_put_at_the_roads() {
        let mut w = world();
        let s = SignSettings::default();
        let p = made(&w, &s, None);
        place(&mut w, &s, &p, None);
        // As the first version had them.
        for (i, o) in w.objects.iter().map(|(i, o)| (i, *o)).collect::<Vec<_>>() {
            w.objects.update(i, Obj { flags: 0, ..o });
        }
        assert_eq!(old_signs(&w, None).len(), 8);
        assert_eq!(old_signs(&w, Some(1)).len(), 4);
        let dir = tempfile::tempdir().unwrap();
        let recipes = write_models(&w, dir.path(), &s, &names(&w, &s, None)).unwrap();
        remember(&mut w, recipes, &s, true);
        assert_eq!(old_signs(&w, None).len(), 8, "still, once their making is known");
    }

    #[test]
    fn every_style_makes_whole_signs() {
        let dir = tempfile::tempdir().unwrap();
        for (id, _) in styles() {
            assert_eq!(sample(id, None, None).len(), 2, "{id}");
            for text in ["Bór", "Świętokrzyskie Wielkie-Żółwiny Dolne nad Rzeką", "Берёзовка"] {
                let style = Style::of(id, None, text);
                let (m, i) = style.sign(text, true, "a_co.paa", "b", None).unwrap();
                assert!(i.width.is_power_of_two() && i.height.is_power_of_two());
                assert_eq!(i.rgba.len(), (i.width * i.height * 4) as usize);
                let l = m.lod(1.0).unwrap();
                assert!(l.faces.iter().any(|f| f.texture == "a_co.paa"), "{id}");
                // Whole: it stands on the ground and the board is not wider than allowed.
                let x = l.points.iter().map(|p| p.0[0].abs()).fold(0.0, f32::max);
                assert!((0.45..1.7).contains(&x), "{id} {text}: {x}");
                assert!([LOD_GEOMETRY, LOD_VIEW, LOD_FIRE].iter().all(|l| !m.lod(*l).unwrap().faces.is_empty()));
            }
        }
        // A kit of a look goes through its file.
        let kit = crate::road_net::kit::Kit::of_signs("My signs", SignLook { posts: 1, ..Default::default() }, &SignPictures::new());
        let file = crate::road_net::kit::save_to_library(&kit, dir.path()).unwrap();
        let back = crate::road_net::kit::library(dir.path());
        assert_eq!((back[0].0.as_str(), back[0].1.kind(), back[0].1.sign.clone()), (file.as_str(), "sign", kit.manifest.sign.clone()));
        let to = tempfile::tempdir().unwrap();
        assert_eq!(crate::road_net::kit::import(&dir.path().join(&file), to.path()).unwrap(), file);
    }

    #[test]
    fn names_get_letters_that_fit_on_the_board() {
        for (text, livonia) in [("BÓR", true), ("ŻÓŁWINY ŚWIĘTOKRZYSKIE WIELKIE", true), ("ВЫСОКОЕ", false)] {
            let px = look::game_letters(text, livonia).unwrap().rgba;
            let painted: Vec<usize> = (0..look::TEXT[0] * look::TEXT[1]).filter(|i| px[i * 4 + 3] > 40).collect();
            let xs = painted.iter().map(|i| i % look::TEXT[0]);
            let ys = painted.iter().map(|i| i / look::TEXT[0]);
            assert!(painted.len() > 500, "{text}");
            assert!(xs.clone().min() > Some(20) && xs.max() < Some(look::TEXT[0] - 20), "{text}");
            assert!(ys.clone().min() > Some(2) && ys.max() < Some(57), "{text}");
        }
        assert_eq!(Style::of("auto", None, "Высокое").id(), "chernarus");
        assert_eq!(Style::of("auto", None, "Bór").id(), "livonia");
        // A style this version does not know is taken as the first one.
        assert_eq!(Style::of("sakhal", None, "Bór").id(), "livonia");
        let k = |t: &str| text_of(&KeyPoint { text: t.into(), ..Default::default() });
        assert_eq!([k("NOWA  WIEŚ"), k("BIELSKO-BIAŁA"), k("Stary Bór nad Wisłą")], ["Nowa Wieś", "Bielsko-Biała", "Stary Bór nad Wisłą"]);
    }
}
