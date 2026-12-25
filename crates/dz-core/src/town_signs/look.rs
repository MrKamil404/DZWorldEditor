//! What signs with the names of places look like.
//!
//! The styles `chernarus` and `livonia` are the signs of the game: its board with a name on it.
//! The others are boards painted here from a few numbers and colours ([`SignLook`]): those of
//! some countries ([`LOOKS`]) and the user's own, kept as kits (`road_net::kit`, kind `sign`) and
//! named `kit:<file>` like the kits of bridges.
//!
//! In Poland signs with the name are green with white letters, 530 mm high and at least 1000 mm
//! long, longer for long names (E-17a, and E-18a with a red bar for who leaves). Until 2005 they
//! were white with black letters. The other countries are drawn as their signs commonly look, not
//! after their standards.

use crate::road_net::junction::Image;
use anyhow::{bail, Context, Result};
use forest_core::mlod::{self, Lod, Model, Triangle};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

type P = [f32; 2];

/// Pictures of a kit of signs, by what they are for ([`PICTURES`]).
pub type SignPictures = BTreeMap<String, Arc<Image>>;

/// What the pictures of a kit of signs may be for: id and name.
pub const PICTURES: [(&str, &str); 5] = [("front", "Front"), ("end", "Front for those who leave"), ("back", "Back"), ("post", "Posts"), ("normal", "Normal map of the front")];
/// The most a side of these pictures may have.
const PICTURE_SIZE: u32 = 1024;

/// A painted board on posts. Lengths are in metres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SignLook {
    pub board: [u8; 3],
    pub letters: [u8; 3],
    pub border: [u8; 3],
    /// The bar across the name on the signs for who leaves.
    pub bar: [u8; 3],
    pub height: f32,
    /// How long the board is, or the least it is when it goes by the name.
    pub width: f32,
    /// Long names have a longer board; otherwise their letters are set narrower.
    pub fit: bool,
    /// Radius of the corners.
    pub corner: f32,
    /// How thick the line round the board is; 0 for none.
    pub edge: f32,
    /// How far that line is from the edge of the board.
    pub inset: f32,
    /// How high capitals are, as a share of the board.
    pub size: f32,
    /// The name in capitals, or as the key point has it.
    pub capitals: bool,
    /// A font of Windows; another bold one takes its place where it is not found.
    pub font: String,
    /// One post or two.
    pub posts: u32,
    /// How far the lower edge of the board is over the ground.
    pub under: f32,
    /// How worn, rusty and dirty it is, 0 to 1. Of a board with a picture only the paint of the
    /// name and the lines wears off.
    pub wear: f32,
    /// How thick the board is; one of sheet metal is 6 mm.
    pub thick: f32,
    /// How thick the posts are.
    pub post: f32,
    pub square_posts: bool,
    /// The normal map is as DirectX has it (green down), not OpenGL.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub normal_directx: bool,
    /// Its kit has pictures ([`PICTURES`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub textured: bool,
}

/// The look of a kit: its numbers, its pictures and its file, for the project to keep.
#[derive(Debug)]
pub struct OwnLook {
    pub look: SignLook,
    pub pictures: SignPictures,
    pub file: Arc<Vec<u8>>,
}

impl PartialEq for OwnLook {
    fn eq(&self, o: &OwnLook) -> bool {
        self.look == o.look && self.file == o.file
    }
}

impl OwnLook {
    /// The look in the bytes of a kit.
    pub fn read(file: Arc<Vec<u8>>) -> Result<OwnLook> {
        let kit = crate::road_net::kit::Kit::from_bytes(&file, PICTURE_SIZE)?;
        let look = kit.manifest.sign.clone().context("Not a kit of signs")?;
        Ok(OwnLook { look, pictures: pictures_in(&kit), file })
    }
}

/// The pictures in a kit of signs.
pub fn pictures_in(kit: &crate::road_net::kit::Kit) -> SignPictures {
    kit.pictures.iter().filter_map(|(path, i)| {
        let role = path.rsplit(['\\', '/']).next()?.split('_').next()?.to_string();
        PICTURES.iter().any(|p| p.0 == role).then(|| (role, i.clone()))
    }).collect()
}

/// Reads a picture for a kit of signs from a file, with sides a texture may have.
pub fn read_picture(file: &std::path::Path) -> Result<Arc<Image>> {
    let bytes = std::fs::read(file).with_context(|| file.display().to_string())?;
    let i = crate::pictures::decode(&file.to_string_lossy(), &bytes).with_context(|| format!("{} cannot be read as a picture", file.display()))?;
    let side = |n: u32| n.clamp(4, PICTURE_SIZE).next_power_of_two();
    let (w, h) = (side(i.width()), side(i.height()));
    let i = if (w, h) == i.dimensions() { i } else { image::imageops::resize(&i, w, h, image::imageops::FilterType::Triangle) };
    Ok(Arc::new(Image { width: w, height: h, rgba: i.into_raw() }))
}

const WHITE: [u8; 3] = [226, 226, 220];
const BLACK: [u8; 3] = [22, 22, 22];
const RED: [u8; 3] = [176, 32, 34];

impl Default for SignLook {
    fn default() -> Self {
        SignLook {
            board: [0, 98, 62], letters: WHITE, border: WHITE, bar: RED, height: 0.53, width: 1.0, fit: true, corner: 0.05, edge: 0.014, inset: 0.012,
            size: 0.42, capitals: false, font: "Arial Bold".into(), posts: 2, under: 1.75, wear: 0.8,
            thick: 0.006, post: 0.056, square_posts: false, normal_directx: false, textured: false,
        }
    }
}

/// The painted styles everyone has: id, name, a name of a place to show them with, and the look.
pub fn looks() -> Vec<(&'static str, &'static str, &'static str, SignLook)> {
    let d = SignLook::default;
    vec![
        ("poland", "Poland, green", "Krypinki", d()),
        ("poland_old", "Poland, white (until 2005)", "Krypinki", SignLook { board: WHITE, letters: BLACK, border: BLACK, height: 0.45, corner: 0.03, edge: 0.012, inset: 0.015, size: 0.46, capitals: true, wear: 0.95, ..d() }),
        ("czechia", "Czechia", "Lesná", SignLook { board: WHITE, letters: BLACK, border: BLACK, height: 0.4, edge: 0.016, inset: 0.012, size: 0.46, ..d() }),
        ("germany", "Germany", "Neudorf", SignLook { board: [236, 180, 12], letters: BLACK, border: BLACK, height: 0.65, corner: 0.045, edge: 0.012, inset: 0.014, size: 0.26, ..d() }),
        ("france", "France", "Beauval", SignLook { board: WHITE, letters: BLACK, border: RED, height: 0.45, edge: 0.035, inset: 0.0, size: 0.42, capitals: true, ..d() }),
        ("russia", "Russia, white", "Берёзовка", SignLook { board: WHITE, letters: BLACK, border: BLACK, height: 0.45, edge: 0.014, inset: 0.012, size: 0.42, ..d() }),
        ("russia_blue", "Russia, blue", "Берёзовка", SignLook { board: [16, 66, 148], height: 0.45, size: 0.42, ..d() }),
    ]
}

/// The most a board that goes by the name grows to.
const LONGEST: f32 = 3.2;

impl SignLook {
    /// The same with every number where it can be, for looks out of files.
    pub fn sane(&self) -> SignLook {
        let c = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { lo };
        let height = c(self.height, 0.2, 1.5);
        SignLook {
            height,
            width: c(self.width, 0.4, LONGEST),
            corner: c(self.corner, 0.0, height * 0.5),
            edge: c(self.edge, 0.0, height * 0.2),
            inset: c(self.inset, 0.0, height * 0.2),
            size: c(self.size, 0.1, 0.8),
            posts: self.posts.clamp(1, 2),
            under: c(self.under, 0.3, 4.0),
            wear: c(self.wear, 0.0, 1.0),
            thick: c(self.thick, 0.003, 0.2),
            post: c(self.post, 0.02, 0.3),
            ..self.clone()
        }
    }

    fn fonts(&self) -> [&str; 4] {
        [&self.font, "Arial Bold", "Segoe UI Bold", "Tahoma Bold"]
    }

    /// How the name is written on it.
    pub fn written(&self, text: &str) -> String {
        if self.capitals { text.to_uppercase() } else { text.to_string() }
    }

    /// Room left at each end of the name.
    fn margin(&self) -> f32 {
        self.edge + self.inset + self.height * 0.16
    }

    /// How long the board is for a name.
    fn length(&self, text: &str) -> Result<f32> {
        if !self.fit {
            return Ok(self.width);
        }
        let l = Letters::new(&self.fonts())?;
        let wide = l.width(&self.written(text)) * self.height * self.size + self.margin() * 2.0;
        // By steps of 10 cm.
        Ok(((wide * 10.0 - 0.01).ceil() / 10.0).clamp(self.width, LONGEST.max(self.width)))
    }

    /// The painted front of a board `length` long, on the picture of a kit when it has one.
    fn picture(&self, text: &str, length: f32, leaving: bool, pictures: &SignPictures) -> Result<Image> {
        let own_end = pictures.get("end").filter(|_| leaving);
        let under = own_end.or_else(|| pictures.get("front"));
        // The picture for those who leave may have a bar of its own.
        let bar_drawn = leaving && own_end.is_none();
        let text = self.written(text);
        let (w, h) = (if length > 0.8 { 1024usize } else { 512 }, 256usize);
        // Metres from the middle of the board for a pixel, and pixels for a metre.
        let (px, py) = (w as f32 / length, h as f32 / self.height);
        let name = Letters::new(&self.fonts())?.paint(&text, [w, h], self.height * self.size * py, h as f32 * 0.5, (length - self.margin() * 2.0) * px, px / py, [0.04 * h as f32, 0.96 * h as f32])?;
        let seed = crate::road_net::fnv(format!("{text}{leaving}").as_bytes());
        let half = [length * 0.5, self.height * 0.5];
        let wear = super::wear::Wear::new(seed, half, self.wear);
        let soft = 0.6 / px.min(py);
        // From the lower left to the upper right corner.
        let slope = { let l = half[0].hypot(half[1]); [half[0] / l, half[1] / l] };
        let light = |c: [f32; 3]| c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
        let mean = pictures.get("front").or(under).map_or(1.0, |i| {
            let all = i.rgba.chunks_exact(4).map(|p| light([p[0] as f32, p[1] as f32, p[2] as f32]) as f64).sum::<f64>();
            (all / (i.width * i.height).max(1) as f64).max(1.0) as f32
        });
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let p = [(x as f32 + 0.5) / px - half[0], half[1] - (y as f32 + 0.5) / py];
                // How far inside the edge of the board, round its corners.
                let q = [half[0] - self.corner - p[0].abs(), half[1] - self.corner - p[1].abs()];
                let inside = self.corner - (-q[0]).max(0.0).hypot((-q[1]).max(0.0)) + q[0].min(q[1]).max(0.0);
                let step = |v: f32| (v / soft + 0.5).clamp(0.0, 1.0);
                let line = if self.edge > 0.0 { step(inside - self.inset) * step(self.inset + self.edge - inside) } else { 0.0 };
                let bar = if bar_drawn { step(self.height * 0.085 - (p[0] * slope[1] - p[1] * slope[0]).abs()) * step(inside - self.inset - self.edge) } else { 0.0 };
                let mut c = self.board.map(f32::from);
                let (mut there, mut over, mut shade) = (1.0, 0.0, 1.0);
                let mut top = c;
                if let Some(i) = under {
                    let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                    c = sampled(i, u, v);
                    let mut plain = c;
                    if let (Some(_), Some(front)) = (own_end, pictures.get("front")) {
                        // What is only on the picture for those who leave (its bar) lies over the name.
                        plain = sampled(front, u, v);
                        top = c;
                        over = ((0..3).map(|k| (c[k] - plain[k]).abs()).fold(0.0, f32::max) / 40.0 - 0.15).clamp(0.0, 1.0);
                    }
                    // The paint is thin: the board shows in it, most of all its cracks and dark spots.
                    (there, shade) = wear.brushed(p, inside, light(plain) / mean);
                }
                let mut lay = |over: [u8; 3], a: f32| for k in 0..3 { c[k] += (over[k] as f32 * shade - c[k]) * a; };
                lay(self.border, line * there);
                // The bar lies over the name, thin enough to read it.
                lay(self.letters, name[y * w + x] * there);
                lay(self.bar, bar * 0.93 * there);
                for k in 0..3 {
                    c[k] += (top[k] - c[k]) * over * 0.93;
                }
                if under.is_none() {
                    c = wear.on(c, p, inside);
                }
                rgba.extend(c.map(|v| v.round().clamp(0.0, 255.0) as u8));
                rgba.push(255);
            }
        }
        Ok(Image { width: w as u32, height: h as u32, rgba })
    }

    /// The model of the sign and the picture of its front, which goes to `texture`. What the signs
    /// of the style share is in files that begin with `shared` ([`shared_files`]).
    pub(super) fn sign(&self, text: &str, leaving: bool, texture: &str, shared: &str, pictures: &SignPictures, short: Option<f32>) -> Result<(Model, Image)> {
        let l = self.sane();
        let length = l.length(text)?;
        let picture = l.picture(text, length, leaving, pictures)?;
        let post = if l.posts == 1 { vec![0.0] } else { let x = (length * 0.5 - 0.18).max(length * 0.25).min(0.9); vec![-x, x] };
        let own = |role: &str| pictures.contains_key(role).then(|| (format!("{shared}_{role}_co.paa"), format!("{shared}.rvmat")));
        let shape = Shape {
            half: [length * 0.5, l.height * 0.5], middle: l.under + l.height * 0.5, corner: l.corner, posts: post, top: l.under + l.height - 0.04,
            thick: l.thick, post: l.post, square: l.square_posts, back_look: own("back"), post_look: own("post"), foot: short.map_or(POST_FOOT, |s| l.under - s),
        };
        // Without pictures of their own, posts and back are those of Livonia's signs.
        let material = if pictures.contains_key("normal") { format!("{shared}_front.rvmat") } else { format!("{shared}.rvmat") };
        Ok((shape.model(super::LIVONIA, leaving, |lod, s| {
            let rim = s.rim();
            let uv: Vec<P> = rim.iter().map(|p| [p[0] / s.half[0] * 0.5 + 0.5, 0.5 - p[1] / s.half[1] * 0.5]).collect();
            let z = 0.002 - s.thick;
            face(lod, &s.at(&rim, z), &uv, [0.0, 0.0, -1.0], texture, &material);
            if s.thick > 0.01 {
                // The edge of a board of wood or stone, in the picture's outermost pixels.
                for k in 0..rim.len() {
                    let (a, b) = (rim[k], rim[(k + 1) % rim.len()]);
                    let out = [b[1] - a[1], a[0] - b[0]];
                    let n = out[0].hypot(out[1]);
                    let out = if out[0] * (a[0] + b[0]) + out[1] * (a[1] + b[1]) < 0.0 { [-out[0] / n, -out[1] / n, 0.0] } else { [out[0] / n, out[1] / n, 0.0] };
                    let (ua, ub) = (uv[k], uv[(k + 1) % rim.len()]);
                    let inwards = |u: P| [u[0] + (0.5 - u[0]) * 0.06, u[1] + (0.5 - u[1]) * 0.1];
                    face(lod, &[[a[0], s.middle + a[1], z], [b[0], s.middle + b[1], z], [b[0], s.middle + b[1], 0.002], [a[0], s.middle + a[1], 0.002]], &[ua, ub, inwards(ub), inwards(ua)], out, texture, &material);
                }
            }
        }), picture))
    }
}

/// The colour of a picture at (u, v).
fn sampled(i: &Image, u: f32, v: f32) -> [f32; 3] {
    let (x, y) = (u * i.width as f32 - 0.5, v * i.height as f32 - 0.5);
    let px = |x: f32, y: f32| {
        let k = (y.clamp(0.0, i.height as f32 - 1.0) as usize * i.width as usize + x.clamp(0.0, i.width as f32 - 1.0) as usize) * 4;
        [0, 1, 2].map(|c| i.rgba[k + c] as f32)
    };
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (a, b, c, d) = (px(x.floor(), y.floor()), px(x.floor() + 1.0, y.floor()), px(x.floor(), y.floor() + 1.0), px(x.floor() + 1.0, y.floor() + 1.0));
    [0, 1, 2].map(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
}

/// The files the signs of a look share: what follows the beginning of their names, and what
/// makes them. `shared` is that beginning as a game path.
pub(super) fn shared_files(l: &SignLook, pictures: &SignPictures, shared: &str) -> Vec<(String, Shared)> {
    let mut out = vec![(".rvmat".to_string(), Shared::Text(board_material(None)))];
    for role in ["back", "post"] {
        if let Some(i) = pictures.get(role) {
            out.push((format!("_{role}_co.paa"), Shared::Picture(i.clone(), false)));
        }
    }
    if let Some(i) = pictures.get("normal") {
        out.push(("_front.rvmat".into(), Shared::Text(board_material(Some(&format!("{shared}_nohq.paa"))))));
        out.push(("_nohq.paa".into(), Shared::Picture(i.clone(), !l.normal_directx)));
    }
    out
}

pub(super) enum Shared {
    Text(String),
    /// A picture, and whether its green is turned round (normal maps of OpenGL).
    Picture(Arc<Image>, bool),
}

impl Shared {
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            Shared::Text(t) => t.as_bytes().to_vec(),
            Shared::Picture(i, turn) => {
                let mut rgba = i.rgba.clone();
                if *turn {
                    rgba.chunks_exact_mut(4).for_each(|p| p[1] = 255 - p[1]);
                }
                crate::paa_write::encode(&rgba, i.width as usize, i.height as usize, crate::paa_write::Format::Dxt1)
            }
        }
    }
}

/// The material of painted boards: plain and only a little shiny.
fn board_material(normal: Option<&str>) -> String {
    crate::road_net::structure::super_material_full(normal.unwrap_or("#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)"), "#(argb,8,8,3)color(0.5,0.5,0.5,1,DT)", "#(argb,8,8,3)color(1,0.25,0.4,1,SMDI)", "#(argb,8,8,3)color(1,1,1,1,AS)", [0.3; 3], 60, (0.85, 0.30), [0.0; 3])
}

/// A font to write names with.
struct Letters {
    font: ab_glyph::FontVec,
    /// Height of its capitals at scale 1.
    capital: f32,
}

impl Letters {
    /// The first of the `wanted` fonts that Windows has, or else any.
    fn new(wanted: &[&str]) -> Result<Letters> {
        use ab_glyph::{Font, FontVec, PxScale};
        let fonts = crate::map2d::system_fonts();
        let font = wanted
            .iter()
            .filter_map(|n| fonts.iter().find(|f| f.0 == *n))
            .chain(fonts.iter())
            .find_map(|f| FontVec::try_from_vec(std::fs::read(&f.1).ok()?).ok())
            .context("No font for the names on the signs was found in Windows")?;
        let capital = font.outline_glyph(font.glyph_id('H').with_scale(PxScale::from(100.0))).map_or(0.7, |o| o.px_bounds().height() / 100.0);
        Ok(Letters { font, capital })
    }

    /// The letters laid in a row, `sx` and `sy` their scale.
    fn lay(&self, text: &str, sx: f32, sy: f32) -> Vec<ab_glyph::OutlinedGlyph> {
        use ab_glyph::{Font, ScaleFont};
        let scale = ab_glyph::PxScale { x: sx, y: sy };
        let f = self.font.as_scaled(scale);
        let (mut x, mut last, mut out) = (0.0, None, Vec::new());
        for c in text.chars() {
            let id = self.font.glyph_id(c);
            if let Some(l) = last {
                x += f.kern(l, id);
            }
            out.extend(self.font.outline_glyph(id.with_scale_and_position(scale, ab_glyph::point(x, 0.0))));
            x += f.h_advance(id);
            last = Some(id);
        }
        out
    }

    fn bounds(g: &[ab_glyph::OutlinedGlyph]) -> [f32; 4] {
        g.iter().map(|g| g.px_bounds()).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, r| [b[0].min(r.min.x), b[1].min(r.min.y), b[2].max(r.max.x), b[3].max(r.max.y)])
    }

    /// How long `text` is, in heights of its capitals.
    fn width(&self, text: &str) -> f32 {
        let g = self.lay(text, 100.0, 100.0);
        if g.is_empty() { return 0.0; }
        let b = Letters::bounds(&g);
        (b[2] - b[0]) / (100.0 * self.capital)
    }

    /// How much of each pixel of a picture of `size` the name covers: its capitals `capital`
    /// high with their middle at `middle`, no longer than `room`, everything inside `lines`.
    /// Pixels are `stretch` times as many across as up.
    #[allow(clippy::too_many_arguments)]
    fn paint(&self, text: &str, size: [usize; 2], capital: f32, middle: f32, room: f32, stretch: f32, lines: [f32; 2]) -> Result<Vec<f32>> {
        let scale = capital / self.capital;
        let mut glyphs = self.lay(text, scale * stretch, scale);
        if glyphs.is_empty() {
            bail!("The name {text} has no letters that can be written");
        }
        let b = Letters::bounds(&glyphs);
        let wide = room / (b[2] - b[0]);
        let mut low = 1.0;
        if wide < 1.0 {
            // Below 62 % of their width letters get lower too.
            low = (wide / 0.62).min(1.0);
            glyphs = self.lay(text, scale * stretch * wide, scale * low);
        }
        let b = Letters::bounds(&glyphs);
        let left = ((size[0] as f32 - (b[2] - b[0])) * 0.5 - b[0]).round();
        // Accents and tails stay on the board.
        let mut base = middle + capital * low * 0.5;
        base += (lines[0] - (base + b[1])).max(0.0);
        base -= (base + b[3] - lines[1]).max(0.0);
        let base = base.round();
        let mut cover = vec![0.0f32; size[0] * size[1]];
        for g in &glyphs {
            let r = g.px_bounds();
            g.draw(|x, y, c| {
                let (x, y) = ((r.min.x + left) as i32 + x as i32, (r.min.y + base) as i32 + y as i32);
                if x >= 0 && y >= 0 && (x as usize) < size[0] && (y as usize) < size[1] {
                    let v = &mut cover[y as usize * size[0] + x as usize];
                    *v = v.max(c.min(1.0));
                }
            });
        }
        Ok(cover)
    }
}

/// Size of the picture with the name on the signs of the game.
pub(super) const TEXT: [usize; 2] = [512, 64];

/// The name in worn black letters on nothing, for the board of the game.
pub(super) fn game_letters(text: &str, livonia: bool) -> Result<Image> {
    // The letters of the game's signs are close to these. Capitals are 35 pixels high, the middle
    // of the board at 30; long names are set narrower.
    let wanted = if livonia { ["Arial Bold", "Segoe UI Bold", "Tahoma Bold"] } else { ["Tahoma Bold", "Verdana Bold", "Arial Bold"] };
    let cover = Letters::new(&wanted)?.paint(text, TEXT, 35.0, 30.0, 440.0, 1.0, [5.0, 55.0])?;
    // Paint that has worn off in patches.
    let worn = crate::noise::Perlin::new(crate::road_net::fnv(text.as_bytes()));
    let mut rgba = Vec::with_capacity(cover.len() * 4);
    for (k, c) in cover.iter().enumerate() {
        let (x, y) = ((k % TEXT[0]) as f32, (k / TEXT[0]) as f32);
        let n = worn.fbm(x * 0.035, y * 0.05, 4, 0.55, 2.1);
        let wear = ((n - 0.12) * 1.6).clamp(0.0, 0.42);
        rgba.extend([14, 14, 13, (c * (1.0 - wear) * 255.0).round() as u8]);
    }
    Ok(Image { width: TEXT[0] as u32, height: TEXT[1] as u32, rgba })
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

/// The posts of the game's signs, in metres from the ground.
const POST_GAP: f32 = 0.019;
const POST_FOOT: f32 = -0.43;

/// A board on posts.
struct Shape {
    /// Half its length and height.
    half: P,
    /// Height of its middle over the ground.
    middle: f32,
    corner: f32,
    /// Where the posts are along it.
    posts: Vec<f32>,
    /// Height of the posts.
    top: f32,
    /// How low they reach.
    foot: f32,
    thick: f32,
    /// How thick the posts are.
    post: f32,
    square: bool,
    /// Texture and material of the back and the posts, when not those of the game.
    back_look: Option<(String, String)>,
    post_look: Option<(String, String)>,
}

/// The sign of the game with the letters of `texture`.
pub(super) fn game_sign(texture: &str, livonia: bool, leaving: bool, short: Option<f32>) -> Model {
    let data = if livonia { super::LIVONIA } else { super::CHERNARUS };
    let which = if leaving { "end" } else { "start" };
    let (board, material) = (format!("{data}\\base{which}_co.paa"), format!("{data}\\sign_{which}.rvmat"));
    let shape = Shape { half: [0.715, 0.16], middle: 2.133, corner: 0.0, posts: vec![-0.36, 0.36], top: 2.25, foot: short.map_or(POST_FOOT, |s| 1.973 - s), thick: 0.006, post: 0.056, square: false, back_look: None, post_look: None };
    shape.model(data, leaving, |lod, s| {
        // The board, and the name over it last: what is see-through is drawn over what is there.
        face(lod, &s.at(&s.rim(), -0.004), &[[0.001, 0.004], [1.0, 0.004], [1.0, 0.368], [0.001, 0.368]], [0.0, 0.0, -1.0], &board, &material);
        let name = [[-0.707, 0.106], [0.707, 0.106], [0.707, -0.106], [-0.707, -0.106]];
        face(lod, &s.at(&name, -0.012), &[[0.044, 0.075], [0.945, 0.075], [0.945, 0.863], [0.044, 0.863]], [0.0, 0.0, -1.0], texture, &material);
    })
}

impl Shape {
    /// The outline of the board round its middle, from the upper left corner on.
    fn rim(&self) -> Vec<P> {
        let ([w, h], r) = (self.half, self.corner);
        if r < 0.004 {
            return vec![[-w, h], [w, h], [w, -h], [-w, -h]];
        }
        const STEPS: usize = 4;
        let mut out = Vec::new();
        for (k, c) in [[-w + r, h - r], [w - r, h - r], [w - r, -h + r], [-w + r, -h + r]].into_iter().enumerate() {
            for i in 0..=STEPS {
                let a = (k as f32 - 1.0 + i as f32 / STEPS as f32) * std::f32::consts::FRAC_PI_2;
                out.push([c[0] + a.sin() * r, c[1] + a.cos() * r]);
            }
        }
        out.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4);
        out
    }

    fn at(&self, p: &[P], z: f32) -> Vec<[f32; 3]> {
        p.iter().map(|p| [p[0], self.middle + p[1], z]).collect()
    }

    /// The model, with posts and back in the look of the game's signs in `data`; `front` adds the
    /// front, which looks along -Z.
    fn model(&self, data: &str, leaving: bool, front: impl Fn(&mut Lod, &Shape)) -> Model {
        let which = if leaving { "end" } else { "start" };
        let (board, material) = (format!("{data}\\base{which}_co.paa"), format!("{data}\\sign_{which}.rvmat"));
        let look = |own: &Option<(String, String)>| own.clone().unwrap_or_else(|| (board.clone(), material.clone()));
        let ((back, back_mat), (post, post_mat)) = (look(&self.back_look), look(&self.post_look));
        let half = self.post * 0.5;
        // The corners of a square post are further out than its sides.
        let (post_r, post_z) = (if self.square { half * std::f32::consts::SQRT_2 } else { half }, half + POST_GAP);
        let mut lods = Vec::new();
        for (resolution, sides) in [(1.0, if self.square { 4usize } else { 8 }), (2.0, 4)] {
            let mut l = Lod::new(resolution);
            for &x in &self.posts {
                let at = |k: usize| { let a = (k as f32 + if self.square { 0.5 } else { 0.0 }) / sides as f32 * std::f32::consts::TAU; [a.sin(), a.cos()] };
                for k in 0..sides {
                    let (a, b) = (at(k), at(k + 1));
                    let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                    let len = mid[0].hypot(mid[1]);
                    let v = |k: usize| 0.747 + 0.185 * k as f32 / sides as f32;
                    let q = |d: P, y: f32| [x + d[0] * post_r, y, post_z + d[1] * post_r];
                    // A picture of the user's goes once round the post and repeats every metre.
                    let uv = if self.post_look.is_some() {
                        let (u, low, high) = (|k: usize| k as f32 / sides as f32, -self.foot, -self.top);
                        [[u(k), low], [u(k + 1), low], [u(k + 1), high], [u(k), high]]
                    } else {
                        [[0.001, v(k)], [0.001, v(k + 1)], [0.995, v(k + 1)], [0.995, v(k)]]
                    };
                    face(&mut l, &[q(a, self.foot), q(b, self.foot), q(b, self.top), q(a, self.top)], &uv, [mid[0] / len, 0.0, mid[1] / len], &post, &post_mat);
                }
                let cap: Vec<[f32; 3]> = (0..sides).map(|k| { let d = at(k); [x + d[0] * post_r, self.top, post_z + d[1] * post_r] }).collect();
                let uv: Vec<P> = (0..sides).map(|k| { let d = at(k); [0.985 + d[0] * 0.012, 0.965 + d[1] * 0.012] }).collect();
                face(&mut l, &cap, &uv, [0.0, 1.0, 0.0], &post, &post_mat);
                if sides > 4 {
                    // The bars that hold the board to the post: one, or two behind a high board.
                    let up = if self.half[1] > 0.19 { vec![-self.half[1] * 0.55, self.half[1] * 0.5] } else { vec![0.0] };
                    for y in up {
                        let (x0, x1, y0, y1, z) = (x - 0.2, x + 0.2, self.middle + y - 0.016, self.middle + y + 0.016, post_z + post_r + 0.004);
                        let (x0, x1) = (x0.max(-self.half[0] + 0.01), x1.min(self.half[0] - 0.01));
                        face(&mut l, &[[x0, y0, 0.004], [x0, y1, 0.004], [x, y1, z], [x, y0, z]], &[[0.158, 0.946], [0.158, 0.988], [0.45, 0.988], [0.45, 0.946]], [-0.36, 0.0, 0.93], &board, &material);
                        face(&mut l, &[[x, y0, z], [x, y1, z], [x1, y1, 0.004], [x1, y0, 0.004]], &[[0.45, 0.946], [0.45, 0.988], [0.747, 0.988], [0.747, 0.946]], [0.36, 0.0, 0.93], &board, &material);
                    }
                }
            }
            // Two sides with a gap: in one plane the back shows through the front.
            let rim = self.rim();
            // Seen from behind, a picture of the user's has its left on the left.
            let own = self.back_look.is_some();
            let uv: Vec<P> = rim.iter().map(|p| if own { [0.5 - p[0] / self.half[0] * 0.5, 0.5 - p[1] / self.half[1] * 0.5] } else { [0.499 + p[0] / self.half[0] * 0.479, 0.5555 - p[1] / self.half[1] * 0.1805] }).collect();
            face(&mut l, &self.at(&rim, 0.002), &uv, [0.0, 0.0, 1.0], &back, &back_mat);
            front(&mut l, self);
            lods.push(l);
        }
        // What stops people, sight and bullets: the board and the posts.
        let parts = |thick: f32, post: f32| -> Vec<(Vec<[f32; 3]>, Vec<[u32; 3]>)> {
            let solid = |x: P, y: P, z: P| {
                let pts: Vec<[f32; 3]> = (0..8).map(|k| [x[k & 1], y[k >> 1 & 1], z[k >> 2 & 1]]).collect();
                crate::model_import::hull::solid(&pts)
            };
            let [w, h] = self.half;
            std::iter::once(solid([-w, w], [self.middle - h, self.middle + h], [-self.thick.max(0.005), thick])).chain(self.posts.iter().map(|x| solid([x - post, x + post], [POST_FOOT, self.middle], [post_z - post, post_z + post]))).flatten().collect()
        };
        let mut geometry = crate::model_import::p3d::solid_lod(mlod::LOD_GEOMETRY, &parts(0.1, half.max(0.08)), "");
        geometry.set_property("autocenter", "0");
        geometry.add_mass(60.0);
        lods.push(geometry);
        lods.push(crate::model_import::p3d::solid_lod(mlod::LOD_VIEW, &parts(0.02, half), ""));
        lods.push(crate::model_import::p3d::solid_lod(mlod::LOD_FIRE, &parts(0.02, half), r"dz\data\data\penetration\metalplate.rvmat"));
        for l in &mut lods {
            l.add_uv_set();
        }
        Model { lods }
    }
}

/// The sign for who comes in over the one for who leaves, to show a style; `whole` with all of
/// their posts, or else with short ones, for small pictures.
pub(super) fn sample(style: &super::Style, text: &str, whole: bool) -> Vec<crate::road_net::Piece> {
    let (painted, high) = match style {
        super::Style::Look(_, l, _) => (true, l.sane().height),
        _ => (false, 0.32),
    };
    let shared = r"sample\board";
    let files: Vec<(String, Shared)> = if let super::Style::Look(_, l, p) = style { shared_files(l, p, shared) } else { Vec::new() };
    [false, true].into_iter().filter_map(|leaving| {
        let texture = format!("sample\\sign_{}_{}.paa", super::end_of(leaving), if painted { "co" } else { "ca" });
        // The posts of the upper one end above the lower one.
        let (model, image) = style.sign(text, leaving, &texture, shared, if leaving { (!whole).then_some(0.22) } else { Some(0.02) }).ok()?;
        let mut textures = vec![(texture, Arc::new(image))];
        let mut materials = Vec::new();
        for (name, f) in &files {
            match f {
                Shared::Text(t) => materials.push((format!("{shared}{name}"), t.clone())),
                Shared::Picture(i, _) => textures.push((format!("{shared}{name}"), i.clone())),
            }
        }
        Some(crate::road_net::Piece {
            origin: [0.0, 0.0], height: Some(if leaving { 0.0 } else { high + 0.06 }), underground: false, model, textures,
            materials, over_roads: false, part: crate::road_net::packing::Part::Bridges,
        })
    }).collect()
}
