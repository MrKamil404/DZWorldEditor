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
//! and board (`dz\structures\signs\settlements\data`), and a texture with the name. They go into
//! the `generated_signs` folder of the map, which Build packs into a PBO of its own, and are made
//! again from the key points where they are missing (a project moved to another computer).

use crate::keypoints::{tb_kind, KeyPoint};
use crate::model_info::ModelDb;
use crate::objects::{Obj, ObjectStore};
use crate::world::World;
use anyhow::{bail, Context, Result};
use dayz_road_tool::roads::{self, CatalogPart, PlacedPart};
use forest_core::mlod::{self, Lod, Model, Triangle};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

type P = [f32; 2];

/// Folder of the map the models go into, packed by Build.
pub const FOLDER: &str = "generated_signs";

/// Whose signs they look like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignStyle {
    Chernarus,
    Livonia,
    /// Livonia for names in Latin letters, Chernarus for Cyrillic ones.
    #[default]
    #[serde(other)]
    Auto,
}

impl SignStyle {
    pub const ALL: [SignStyle; 3] = [SignStyle::Auto, SignStyle::Chernarus, SignStyle::Livonia];
    pub fn name(self) -> &'static str {
        match self {
            SignStyle::Auto => "By the letters of the names",
            SignStyle::Chernarus => "Chernarus",
            SignStyle::Livonia => "Livonia",
        }
    }
    /// The style for a name: never `Auto`.
    fn of(self, text: &str) -> SignStyle {
        match self {
            SignStyle::Auto if text.chars().any(|c| ('\u{400}'..'\u{530}').contains(&c)) => SignStyle::Chernarus,
            SignStyle::Auto => SignStyle::Livonia,
            s => s,
        }
    }
    fn data(self) -> &'static str {
        if self == SignStyle::Livonia { r"dz\structures_bliss\signs\settlements\data" } else { r"dz\structures\signs\settlements\data" }
    }
}

/// Which places get signs, and at which roads.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignSettings {
    pub style: SignStyle,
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
        Self { style: SignStyle::Auto, cities: true, villages: true, local: false, leaving: true, dirt_roads: false }
    }
}

impl SignSettings {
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

/// What the signs of a place say: its text in capitals, or its name without one.
pub fn text_of(k: &KeyPoint) -> String {
    let t = if k.text.trim().is_empty() { &k.name } else { &k.text };
    t.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase()
}

// ---------------------------------------------------------------------------------------------
// Models

/// Changes with the look of the models, so that a new version makes them anew.
const LOOK: u32 = 2;

/// The start of the file names of the signs with `text`.
fn base_name(text: &str, style: SignStyle) -> String {
    let style = style.of(text);
    let plain: String = text.to_lowercase().chars().map(|c| (crate::map2d::ascii_fold(c) as char).to_ascii_lowercase()).filter(char::is_ascii_alphanumeric).take(24).collect();
    let hash = crate::road_net::fnv(format!("{LOOK}|{style:?}|{text}").as_bytes()) as u32;
    if plain.is_empty() { format!("sign_{hash:08x}") } else { format!("sign_{plain}_{hash:08x}") }
}

fn file_name(text: &str, style: SignStyle, leaving: bool) -> String {
    format!("{}_{}.p3d", base_name(text, style), if leaving { "end" } else { "start" })
}

/// The game path of the sign with `text`.
pub fn model_name(map_id: &str, text: &str, style: SignStyle, leaving: bool) -> String {
    format!("{}\\{FOLDER}\\{}", map_id.to_ascii_lowercase(), file_name(text, style, leaving))
}

/// Whether a model is one of the signs made here.
pub fn is_town_sign(path: &str) -> bool {
    path.to_ascii_lowercase().replace('/', "\\").contains(&format!("\\{FOLDER}\\"))
}

/// Size of the texture with the name, as the game's are.
const TEXT: [usize; 2] = [512, 64];

/// The name in worn black letters on nothing, as RGBA.
fn text_picture(text: &str, style: SignStyle) -> Result<Vec<u8>> {
    use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
    // The letters of the game's signs are close to these.
    let wanted = if style.of(text) == SignStyle::Livonia { ["Arial Bold", "Segoe UI Bold", "Tahoma Bold"] } else { ["Tahoma Bold", "Verdana Bold", "Arial Bold"] };
    let fonts = crate::map2d::system_fonts();
    let font = wanted
        .iter()
        .filter_map(|n| fonts.iter().find(|f| f.0 == *n))
        .chain(fonts.iter())
        .find_map(|f| FontVec::try_from_vec(std::fs::read(&f.1).ok()?).ok())
        .context("No font for the names on the signs was found in Windows")?;
    // Capitals 35 pixels high, the middle of the board at 30; long names are set narrower.
    const CAPITAL: f32 = 35.0;
    const MIDDLE: f32 = 30.0;
    const ROOM: f32 = 440.0;
    let capital = {
        let g = font.glyph_id('H').with_scale(PxScale::from(100.0));
        font.outline_glyph(g).map_or(70.0, |o| o.px_bounds().height())
    };
    let size = 100.0 * CAPITAL / capital;
    let lay = |sx: f32, sy: f32| {
        let scale = PxScale { x: sx, y: sy };
        let f = font.as_scaled(scale);
        let (mut x, mut last, mut out) = (0.0, None, Vec::new());
        for c in text.chars() {
            let id = font.glyph_id(c);
            if let Some(l) = last {
                x += f.kern(l, id);
            }
            out.extend(font.outline_glyph(id.with_scale_and_position(scale, ab_glyph::point(x, 0.0))));
            x += f.h_advance(id);
            last = Some(id);
        }
        out
    };
    let bounds = |g: &[ab_glyph::OutlinedGlyph]| g.iter().map(|g| g.px_bounds()).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, r| [b[0].min(r.min.x), b[1].min(r.min.y), b[2].max(r.max.x), b[3].max(r.max.y)]);
    let mut glyphs = lay(size, size);
    if glyphs.is_empty() {
        bail!("The name {text} has no letters that can be written");
    }
    let b = bounds(&glyphs);
    let wide = ROOM / (b[2] - b[0]);
    let mut low = 1.0;
    if wide < 1.0 {
        // Below 62 % of their width letters get lower too.
        low = (wide / 0.62).min(1.0);
        glyphs = lay(size * wide, size * low);
    }
    let b = bounds(&glyphs);
    let left = (TEXT[0] as f32 - (b[2] - b[0])) * 0.5 - b[0];
    // Accents and tails stay on the board.
    let mut base = MIDDLE + CAPITAL * low * 0.5;
    base += (5.0 - (base + b[1])).max(0.0);
    base -= (base + b[3] - 55.0).max(0.0);
    let mut cover = vec![0.0f32; TEXT[0] * TEXT[1]];
    let (left, base) = (left.round(), base.round());
    for g in &glyphs {
        let r = g.px_bounds();
        g.draw(|x, y, c| {
            let (x, y) = ((r.min.x + left) as i32 + x as i32, (r.min.y + base) as i32 + y as i32);
            if x >= 0 && y >= 0 && (x as usize) < TEXT[0] && (y as usize) < TEXT[1] {
                let v = &mut cover[y as usize * TEXT[0] + x as usize];
                *v = v.max(c.min(1.0));
            }
        });
    }
    // Paint that has worn off in patches.
    let worn = crate::noise::Perlin::new(crate::road_net::fnv(text.as_bytes()));
    let mut out = Vec::with_capacity(cover.len() * 4);
    for (k, c) in cover.iter().enumerate() {
        let (x, y) = ((k % TEXT[0]) as f32, (k / TEXT[0]) as f32);
        let n = worn.fbm(x * 0.035, y * 0.05, 4, 0.55, 2.1);
        let wear = ((n - 0.12) * 1.6).clamp(0.0, 0.42);
        out.extend([14, 14, 13, (c * (1.0 - wear) * 255.0).round() as u8]);
    }
    Ok(out)
}

/// Adds a flat face with corners `p` going round it, seen from the side `out` points to.
fn face(l: &mut Lod, p: &[[f32; 3]], uv: &[P], out: [f32; 3], texture: &str, material: &str) {
    let e = |k: usize| [0, 1, 2].map(|i| p[k][i] - p[0][i]);
    let (a, b) = (e(1), e(2));
    let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    // `add_mesh` wants the corners the other way round from what `out` says.
    let turn = n[0] * out[0] + n[1] * out[1] + n[2] * out[2] > 0.0;
    let tris: Vec<Triangle> = (1..p.len() - 1)
        .map(|k| {
            let c = if turn { [0, k + 1, k] } else { [0, k, k + 1] };
            Triangle { points: c.map(|i| i as u32), normals: [out; 3], uv: c.map(|i| uv[i]) }
        })
        .collect();
    l.add_mesh(p, &tris, texture, material);
}

/// Half the distance between the posts, and where the board is, all in metres from the ground
/// between the posts, as the game's signs measure.
const POST: f32 = 0.36;
const POST_Z: f32 = 0.047;
const POST_R: f32 = 0.028;
const POST_Y: [f32; 2] = [-0.43, 2.25];
const BOARD: [f32; 2] = [0.715, 0.16];
const BOARD_Y: f32 = 2.133;

/// The model of a sign, `texture` with its name.
fn sign_model(texture: &str, style: SignStyle, leaving: bool) -> Model {
    let data = style.data();
    let which = if leaving { "end" } else { "start" };
    let (board, material) = (format!("{data}\\base{which}_co.paa"), format!("{data}\\sign_{which}.rvmat"));
    let mut lods = Vec::new();
    for (resolution, sides) in [(1.0, 8usize), (2.0, 4)] {
        let mut l = Lod::new(resolution);
        for x in [-POST, POST] {
            let at = |k: usize| { let a = k as f32 / sides as f32 * std::f32::consts::TAU; [a.sin(), a.cos()] };
            for k in 0..sides {
                let (a, b) = (at(k), at(k + 1));
                let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                let len = mid[0].hypot(mid[1]);
                let v = |k: usize| 0.747 + 0.185 * k as f32 / sides as f32;
                let q = |d: P, y: f32| [x + d[0] * POST_R, y, POST_Z + d[1] * POST_R];
                face(&mut l, &[q(a, POST_Y[0]), q(b, POST_Y[0]), q(b, POST_Y[1]), q(a, POST_Y[1])], &[[0.001, v(k)], [0.001, v(k + 1)], [0.995, v(k + 1)], [0.995, v(k)]], [mid[0] / len, 0.0, mid[1] / len], &board, &material);
            }
            let cap: Vec<[f32; 3]> = (0..sides).map(|k| { let d = at(k); [x + d[0] * POST_R, POST_Y[1], POST_Z + d[1] * POST_R] }).collect();
            let uv: Vec<P> = (0..sides).map(|k| { let d = at(k); [0.985 + d[0] * 0.012, 0.965 + d[1] * 0.012] }).collect();
            face(&mut l, &cap, &uv, [0.0, 1.0, 0.0], &board, &material);
            if sides > 4 {
                // The bar that holds the board to the post.
                let (x0, x1, y0, y1, z) = (x - 0.2, x + 0.2, BOARD_Y - 0.016, BOARD_Y + 0.016, POST_Z + POST_R + 0.004);
                face(&mut l, &[[x0, y0, 0.004], [x0, y1, 0.004], [x, y1, z], [x, y0, z]], &[[0.158, 0.946], [0.158, 0.988], [0.45, 0.988], [0.45, 0.946]], [-0.36, 0.0, 0.93], &board, &material);
                face(&mut l, &[[x, y0, z], [x, y1, z], [x1, y1, 0.004], [x1, y0, 0.004]], &[[0.45, 0.946], [0.45, 0.988], [0.747, 0.988], [0.747, 0.946]], [0.36, 0.0, 0.93], &board, &material);
            }
        }
        let (w, h) = (BOARD[0], BOARD[1]);
        let rect = |w: f32, y0: f32, y1: f32, z: f32| [[-w, y1, z], [w, y1, z], [w, y0, z], [-w, y0, z]];
        // Two sides with a gap: in one plane the back shows through the front.
        let plate = |z: f32| rect(w, BOARD_Y - h, BOARD_Y + h, z);
        face(&mut l, &plate(-0.004), &[[0.001, 0.004], [1.0, 0.004], [1.0, 0.368], [0.001, 0.368]], [0.0, 0.0, -1.0], &board, &material);
        face(&mut l, &plate(0.002), &[[0.02, 0.375], [0.978, 0.375], [0.978, 0.736], [0.02, 0.736]], [0.0, 0.0, 1.0], &board, &material);
        // The name last: what is see-through is drawn over what is there already.
        face(&mut l, &rect(0.707, BOARD_Y - 0.106, BOARD_Y + 0.106, -0.012), &[[0.044, 0.075], [0.945, 0.075], [0.945, 0.863], [0.044, 0.863]], [0.0, 0.0, -1.0], texture, &material);
        lods.push(l);
    }
    // What stops people, sight and bullets: the board and the posts.
    let parts = |thick: f32, post: f32| -> Vec<(Vec<[f32; 3]>, Vec<[u32; 3]>)> {
        let solid = |x: [f32; 2], y: [f32; 2], z: [f32; 2]| {
            let pts: Vec<[f32; 3]> = (0..8).map(|k| [x[k & 1], y[k >> 1 & 1], z[k >> 2 & 1]]).collect();
            crate::model_import::hull::solid(&pts)
        };
        let post_at = |x: f32| solid([x - post, x + post], [POST_Y[0], BOARD_Y], [POST_Z - post, POST_Z + post]);
        [solid([-BOARD[0], BOARD[0]], [BOARD_Y - BOARD[1], BOARD_Y + BOARD[1]], [-0.005, thick]), post_at(-POST), post_at(POST)].into_iter().flatten().collect()
    };
    let mut geometry = crate::model_import::p3d::solid_lod(mlod::LOD_GEOMETRY, &parts(0.1, 0.08), "");
    geometry.set_property("autocenter", "0");
    geometry.add_mass(60.0);
    lods.push(geometry);
    lods.push(crate::model_import::p3d::solid_lod(mlod::LOD_VIEW, &parts(0.02, POST_R), ""));
    lods.push(crate::model_import::p3d::solid_lod(mlod::LOD_FIRE, &parts(0.02, POST_R), r"dz\data\data\penetration\metalplate.rvmat"));
    for l in &mut lods {
        l.add_uv_set();
    }
    Model { lods }
}

/// Writes the two signs with `text` and the texture of its name, those that are not there yet.
fn write_files(root: &Path, map_id: &str, text: &str, style: SignStyle) -> Result<()> {
    let style = style.of(text);
    let dir = root.join(map_id).join(FOLDER);
    std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    let picture = format!("{}_ca.paa", base_name(text, style));
    let file = dir.join(&picture);
    if !file.is_file() {
        let rgba = text_picture(text, style)?;
        crate::fsutil::atomic_write(&file, &crate::paa_write::encode(&rgba, TEXT[0], TEXT[1], crate::paa_write::Format::Dxt5))?;
    }
    for leaving in [false, true] {
        let file = dir.join(file_name(text, style, leaving));
        if !file.is_file() {
            let texture = format!("{}\\{FOLDER}\\{picture}", map_id.to_ascii_lowercase());
            crate::fsutil::atomic_write(&file, &sign_model(&texture, style, leaving).write())?;
        }
    }
    Ok(())
}

/// Makes the signs on the map whose models are missing in the folder of the map, takes away the
/// ones no project of the map uses any more, and writes the config of the folder.
pub fn sync_folder(w: &World, root: &Path) -> Result<()> {
    let map_id = &w.meta.map_id;
    let dir = root.join(map_id).join(FOLDER);
    let used: HashSet<String> = w.objects.iter().map(|(_, o)| w.objects.model_path(o)).filter(|p| is_town_sign(p)).filter_map(|p| p.rsplit(['\\', '/']).next().map(|n| n.to_ascii_lowercase())).collect();
    if used.is_empty() && !dir.is_dir() {
        return Ok(());
    }
    let there = |n: &str| {
        let base = n.trim_end_matches(".p3d").rsplit_once('_').map_or("", |b| b.0);
        dir.join(n).is_file() && dir.join(format!("{base}_ca.paa")).is_file()
    };
    let missing: Vec<&String> = used.iter().filter(|n| !there(n)).collect();
    if !missing.is_empty() {
        for text in w.keypoints.iter().map(text_of).filter(|t| !t.is_empty()) {
            for style in [SignStyle::Chernarus, SignStyle::Livonia] {
                let base = base_name(&text, style);
                if missing.iter().any(|m| m.starts_with(&base)) {
                    write_files(root, map_id, &text, style)?;
                }
            }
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
        if n.strip_suffix("_ca.paa").is_some_and(|b| !stems.iter().any(|s| s.starts_with(b))) {
            let _ = std::fs::remove_file(dir.join(n));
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
    // Signs that stay where they are: those of the map itself and, for one place, of the others.
    let old = old_signs(w, only);
    let mut stand: Vec<P> = Vec::new();
    let mut of_the_map: Vec<P> = Vec::new();
    for (id, o) in w.objects.iter().filter(|(_, o)| w.object_in_world(o)) {
        let path = w.objects.model_path(o);
        if is_town_sign(path) {
            if !old.contains(&id) {
                stand.push([o.x, o.z]);
            }
        } else if path.to_ascii_lowercase().contains("\\signs\\settlements\\") {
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
            let apart = if s.style.of(&text_of(&w.keypoints[k])) == SignStyle::Livonia { 1.0 } else { 9.0 };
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

/// The signs made before that new ones take the place of: all, or those of one key point (with
/// its name, or with a name no key point has any more when it is the nearest).
fn old_signs(w: &World, only: Option<usize>) -> HashSet<u32> {
    let signs = w.objects.iter().filter(|(_, o)| is_town_sign(w.objects.model_path(o)));
    let Some(k) = only else { return signs.map(|s| s.0).collect() };
    let names: Vec<[String; 2]> = w.keypoints.iter().map(|p| { let t = text_of(p); [SignStyle::Chernarus, SignStyle::Livonia].map(|s| base_name(&t, s)) }).collect();
    signs.filter(|(_, o)| {
        let file = w.objects.model_path(o).rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
        let mine = |n: &[String; 2]| n.iter().any(|b| file.starts_with(b.as_str()));
        if names.iter().any(mine) {
            return names.get(k).is_some_and(mine);
        }
        let near = w.keypoints.iter().enumerate().filter(|(_, p)| crate::keypoints::is_town(&p.kind)).min_by(|a, b| dist([o.x, o.z], [a.1.x, a.1.z]).total_cmp(&dist([o.x, o.z], [b.1.x, b.1.z])));
        near.is_some_and(|n| n.0 == k)
    }).map(|s| s.0).collect()
}

/// Writes the models the plan needs into the folder of the map under `root`.
pub fn write_models(w: &World, root: &Path, s: &SignSettings, plan: &Plan) -> Result<()> {
    use rayon::prelude::*;
    let texts: BTreeSet<String> = plan.spots.iter().map(|p| text_of(&w.keypoints[p.place])).collect();
    texts.into_par_iter().try_for_each(|t| write_files(root, &w.meta.map_id, &t, s.style))
}

/// The models of the signs of the plan, as objects name them.
pub fn models(w: &World, s: &SignSettings, plan: &Plan) -> BTreeSet<String> {
    plan.spots.iter().filter_map(|p| Some(ObjectStore::normalize_path(&model_name(&w.meta.map_id, &text_of(w.keypoints.get(p.place)?), s.style, p.leaving)))).collect()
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
        let model = w.objects.intern(&ObjectStore::normalize_path(&model_name(&map_id, &text, s.style, p.leaving)));
        let mut o = Obj { x: p.x, z: p.z, elevation: 0.0, yaw: p.yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 };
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
        RoadRoute { id, name: format!("r{id}"), family: family.into(), points: points.to_vec(), centerline: points.to_vec(), objects: Vec::new(), decks: Vec::new(), terrain_route: false, settings: Default::default(), grade: false, grade_width: 8.0, grade_falloff: 4.0, grading: Default::default(), profile: Vec::new(), modifier: None, parts: Vec::new(), fitted: Vec::new(), method: Default::default() }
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
        write_models(&w, dir.path(), &s, &p).unwrap();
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

    #[test]
    fn names_get_letters_that_fit_on_the_board() {
        for (text, style) in [("BÓR", SignStyle::Auto), ("ŻÓŁWINY ŚWIĘTOKRZYSKIE WIELKIE", SignStyle::Livonia), ("ВЫСОКОЕ", SignStyle::Auto)] {
            let px = text_picture(text, style).unwrap();
            let painted: Vec<usize> = (0..TEXT[0] * TEXT[1]).filter(|i| px[i * 4 + 3] > 40).collect();
            let xs = painted.iter().map(|i| i % TEXT[0]);
            let ys = painted.iter().map(|i| i / TEXT[0]);
            assert!(painted.len() > 500, "{text}");
            assert!(xs.clone().min() > Some(20) && xs.max() < Some(TEXT[0] - 20), "{text}");
            assert!(ys.clone().min() > Some(2) && ys.max() < Some(57), "{text}");
        }
        assert_eq!(SignStyle::Auto.of("ВЫСОКОЕ"), SignStyle::Chernarus);
        assert_eq!(SignStyle::Auto.of("BÓR"), SignStyle::Livonia);
        // Settings of a later version with a style this one does not know still load.
        assert_eq!(serde_json::from_str::<SignSettings>(r#"{"style":"sakhal"}"#).unwrap(), SignSettings::default());
    }
}
