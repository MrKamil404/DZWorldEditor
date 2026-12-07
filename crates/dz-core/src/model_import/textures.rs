//! The look of an imported material as DayZ has it: pictures named by what they hold, and a
//! `Super` material (`.rvmat`) that puts them together.
//!
//! - `_co`: the colour (`_ca` when some of it can be seen through);
//! - `_nohq`: the normal map, with green going down as DirectX has it (OpenGL ones, as glTF and
//!   Blender make them, get their green turned round);
//! - `_smdi`: red 1, green the strength of shine, blue the glossiness (1 - roughness);
//! - `_as`: red 1, green the ambient occlusion, blue 1.
//!
//! These are the channels of the game's own pictures. The strength of shine goes from 0.2 for
//! plain stuff to 0.8 for metal, less the rougher it is. Pictures are made a power of two on each
//! side, as the game needs, and no more than [`MAX_SIZE`].
//! What has no picture gets a plain colour made by the game (`#(argb,8,8,3)color(...)`).

use super::Material;
use crate::road_net::junction::Image;
use std::sync::Arc;

pub const MAX_SIZE: u32 = 4096;

/// The pictures and material of one look.
#[derive(Clone, Debug, Default)]
pub struct Look {
    /// What faces name as their texture: a picture file or a plain colour.
    pub texture: String,
    /// The `.rvmat` faces name.
    pub material: String,
    /// The text of that `.rvmat`.
    pub text: String,
    /// Pictures to write: their game path (`.paa`) and pixels.
    pub pictures: Vec<(String, Arc<Image>)>,
}

/// The look of `m`, its files named `<folder>\<name>_co.paa` and so on.
pub fn look(m: &Material, folder: &str, name: &str, normal_directx: bool) -> Look {
    let path = |suffix: &str| format!("{folder}\\{name}_{suffix}.paa");
    let mut pictures = Vec::new();
    let colour = |c: [f32; 4], tag: &str| format!("#(argb,8,8,3)color({},{},{},{},{tag})", fmt(c[0]), fmt(c[1]), fmt(c[2]), fmt(c[3]));
    let texture = match &m.base {
        Some(base) => {
            let tint = m.color;
            let mut img = fitted(base, None);
            if tint != [1.0; 4] {
                for p in img.rgba.chunks_exact_mut(4) {
                    for k in 0..4 {
                        p[k] = (p[k] as f32 * tint[k]).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
            let file = path(if m.transparent { "ca" } else { "co" });
            pictures.push((file.clone(), Arc::new(img)));
            file
        }
        None => colour(m.color, if m.transparent { "CA" } else { "CO" }),
    };
    let normal = match &m.normal {
        Some(n) => {
            let mut img = fitted(n, None);
            if !normal_directx {
                img.rgba.chunks_exact_mut(4).for_each(|p| p[1] = 255 - p[1]);
            }
            let file = path("nohq");
            pictures.push((file.clone(), Arc::new(img)));
            file
        }
        None => "#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)".to_string(),
    };
    let shine = |rough: f32, metal: f32| ((0.2 + 0.6 * metal) * (1.0 - 0.5 * rough), 1.0 - rough);
    let specular = if m.roughness_map.is_some() || m.metalness_map.is_some() {
        // The size of the bigger of the two pictures.
        let size = [&m.roughness_map, &m.metalness_map].iter().filter_map(|x| x.as_ref()).map(|(i, _)| (i.width, i.height)).max_by_key(|s| s.0 * s.1);
        let rough = m.roughness_map.as_ref().map(|(i, c)| (fitted(i, size), *c));
        let metal = m.metalness_map.as_ref().map(|(i, c)| (fitted(i, size), *c));
        let (w, h) = rough.as_ref().or(metal.as_ref()).map(|(i, _)| (i.width, i.height)).unwrap_or((4, 4));
        let at = |x: &Option<(Image, usize)>, k: usize, factor: f32| x.as_ref().map_or(factor, |(i, c)| i.rgba[k * 4 + c] as f32 / 255.0 * factor);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for k in 0..(w * h) as usize {
            let (s, g) = shine(at(&rough, k, m.roughness), at(&metal, k, m.metalness));
            rgba.extend([255, byte(s), byte(g), 255]);
        }
        let file = path("smdi");
        pictures.push((file.clone(), Arc::new(Image { width: w, height: h, rgba })));
        file
    } else {
        let (s, g) = shine(m.roughness, m.metalness);
        colour([1.0, s, g, 1.0], "SMDI")
    };
    let ambient = match &m.occlusion {
        Some((img, c)) => {
            let img = fitted(img, None);
            let rgba = img.rgba.chunks_exact(4).flat_map(|p| [255, p[*c], 255, 255]).collect();
            let file = path("as");
            pictures.push((file.clone(), Arc::new(Image { width: img.width, height: img.height, rgba })));
            file
        }
        None => "#(argb,8,8,3)color(1,1,1,1,AS)".to_string(),
    };
    let spec = 0.2 + 0.6 * m.metalness;
    let power = (20.0 + 100.0 * (1.0 - m.roughness)).round() as u32;
    let fresnel = if m.metalness > 0.5 { (1.26, 0.18) } else { (0.85, 0.30) };
    let text = crate::road_net::structure::super_material_full(&normal, "#(argb,8,8,3)color(0.5,0.5,0.5,1,DT)", &specular, &ambient, [spec; 3], power, fresnel, [0.0; 3]);
    Look { texture, material: format!("{folder}\\{name}.rvmat"), text, pictures }
}

fn fmt(v: f32) -> String {
    let s = format!("{:.3}", v.clamp(0.0, 1.0));
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The nearest power of two to `n`, no more than [`MAX_SIZE`].
fn power_of_two(n: u32) -> u32 {
    let up = n.max(4).next_power_of_two();
    let down = up / 2;
    let best = if down >= 4 && n - down < up - n { down } else { up };
    best.min(MAX_SIZE)
}

/// `img` resized to sides that are powers of two, or to `size` made so.
fn fitted(img: &Image, size: Option<(u32, u32)>) -> Image {
    let (w, h) = size.unwrap_or((img.width, img.height));
    let (w, h) = (power_of_two(w), power_of_two(h));
    if (w, h) == (img.width, img.height) {
        return Image { width: w, height: h, rgba: img.rgba.clone() };
    }
    let Some(src) = image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone()) else {
        return Image { width: w, height: h, rgba: vec![255; (w * h * 4) as usize] };
    };
    let out = image::imageops::resize(&src, w, h, image::imageops::FilterType::Triangle);
    Image { width: w, height: h, rgba: out.into_raw() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, px: [u8; 4]) -> Arc<Image> {
        Arc::new(Image { width: w, height: h, rgba: px.repeat((w * h) as usize) })
    }

    #[test]
    fn pictures_get_the_channels_and_sizes_the_game_needs() {
        let m = Material {
            base: Some(picture(100, 60, [200, 100, 50, 255])),
            normal: Some(picture(64, 64, [128, 200, 255, 255])),
            roughness: 1.0,
            metalness: 1.0,
            roughness_map: Some((picture(32, 32, [0, 64, 255, 255]), 1)),
            metalness_map: Some((picture(32, 32, [0, 64, 255, 255]), 2)),
            ..Default::default()
        };
        let l = look(&m, "kit\\data", "deck", false);
        assert_eq!(l.texture, "kit\\data\\deck_co.paa");
        let get = |end: &str| l.pictures.iter().find(|(n, _)| n.ends_with(end)).unwrap().1.clone();
        let co = get("_co.paa");
        assert_eq!((co.width, co.height), (128, 64));
        assert_eq!(&co.rgba[..4], &[200, 100, 50, 255]);
        // OpenGL green turned round.
        assert_eq!(get("_nohq.paa").rgba[1], 55);
        // Rough 0.25, all metal: strong shine, glossy.
        let smdi = get("_smdi.paa");
        assert_eq!(smdi.rgba[0], 255);
        assert_eq!(smdi.rgba[1], byte(0.8 * (1.0 - 0.5 * 64.0 / 255.0)));
        assert_eq!(smdi.rgba[2], byte(1.0 - 64.0 / 255.0));
        assert!(l.text.contains("kit\\data\\deck_smdi.paa") && l.text.contains("kit\\data\\deck_nohq.paa"));
        assert_eq!(l.material, "kit\\data\\deck.rvmat");
    }

    #[test]
    fn plain_materials_need_no_pictures() {
        let m = Material { color: [0.5, 0.25, 1.0, 1.0], ..Default::default() };
        let l = look(&m, "k", "plain", false);
        assert!(l.pictures.is_empty());
        assert_eq!(l.texture, "#(argb,8,8,3)color(0.5,0.25,1,1,CO)");
        assert!(l.text.contains("SMDI") && l.text.contains("NOHQ"));
    }
}
