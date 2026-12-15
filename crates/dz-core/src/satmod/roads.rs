//! Generated roads seen from above, for a bake into the satellite.
//!
//! They are the very models a build writes. Roads, junctions and markings lie on the ground and
//! are laid over the picture with their see-through edges; bridges are drawn as any object; of a
//! tunnel only what stands out of the ground shows.
use super::{source_mesh, BakeMesh};
use crate::holes::Holes;
use crate::road_net::{self, structure, RoadNet, RoadStyle};
use crate::terrain::Heightmap;
use crate::world::World;
use forest_core::model3d::{ModelMesh, TextureImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What a bake needs of a map's generated roads, taken from it before the work starts.
#[derive(Clone)]
pub struct Roads {
    net: RoadNet,
    styles: HashMap<String, RoadStyle>,
    round: structure::Ground,
    pictures: crate::pictures::Pictures,
    map_id: String,
    root: PathBuf,
    ground: Arc<Heightmap>,
    holes: Holes,
}

/// How a model is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Way {
    /// The ground put back over a tunnel: the picture already shows it, and it hides the tunnel.
    Cover,
    Solid,
    /// Laid over what is there.
    Over,
}

pub(super) struct RoadModel {
    pub way: Way,
    pub origin: [f32; 3],
    /// Lies on the ground, so none of it is hidden in it.
    pub on_ground: bool,
    pub mesh: BakeMesh,
}

impl Roads {
    /// Nothing when the map has no generated roads.
    pub fn of(w: &World, root: &Path) -> Option<Roads> {
        if w.road_net.edges.is_empty() {
            return None;
        }
        let styles = road_net::styles_for(Some(root), w);
        let lay = road_net::layout(&w.road_net, &styles);
        Some(Roads {
            round: structure::Ground::of(w, &lay),
            net: w.road_net.clone(),
            styles,
            pictures: w.pictures.clone(),
            map_id: w.meta.map_id.clone(),
            root: root.to_path_buf(),
            ground: Arc::new(w.height.clone()),
            holes: road_net::tunnel::all_holes(w, Some(root)),
        })
    }

    /// Whether the ground hides a point.
    pub(super) fn hides(&self, x: f32, y: f32, z: f32) -> bool {
        let cell = [(x / self.ground.cell) as u32, (z / self.ground.cell) as u32];
        y < self.ground.sample(x, z) - 0.05 && !self.holes.contains(&cell)
    }

    /// The models, in the order they are drawn. `pixel`: metres a pixel of the picture covers.
    pub(super) fn models(&self, pixel: f32) -> Vec<RoadModel> {
        let textures = road_net::junction::Textures::new(&self.root);
        textures.set_pictures(&self.pictures);
        let pieces = road_net::pieces(&self.net, &self.styles, Some(&textures), &self.round, &self.map_id);
        let mut read: HashMap<String, Option<TextureImage>> = HashMap::new();
        let mut out = Vec::new();
        for p in pieces {
            let Ok(mesh) = dayz_road_tool::mesh3d::parse(&p.model.write()) else { continue };
            let is_cover = |s: &dayz_road_tool::mesh3d::Surface| s.material.to_ascii_lowercase().ends_with("\\s_ground.rvmat");
            let lies = p.height.is_none();
            let origin = [p.origin[0], p.height.unwrap_or(0.0), p.origin[1]];
            let mut add = |way: Way, mut mesh: ModelMesh| {
                if mesh.indices.is_empty() {
                    return;
                }
                if lies {
                    for v in &mut mesh.vertices {
                        v.pos[1] += self.ground.sample(origin[0] + v.pos[0], origin[2] + v.pos[2]) + 0.03;
                    }
                }
                out.push(RoadModel { way, origin, on_ground: lies, mesh: BakeMesh { mesh, means: Vec::new(), center: [0.0; 3] } });
            };
            add(Way::Cover, source_mesh(mesh.surfaces.iter().filter(|s| is_cover(s)), |_| None));
            let seen = mesh.surfaces.iter().filter(|s| !is_cover(s) && !s.texture.starts_with('#'));
            let body = source_mesh(seen, |s| {
                let t = match p.textures.iter().find(|t| t.0.eq_ignore_ascii_case(&s.texture)) {
                    Some((_, i)) => TextureImage { width: i.width, height: i.height, rgba: i.rgba.clone(), raw: None },
                    None => read.entry(s.texture.to_ascii_lowercase()).or_insert_with(|| super::source_texture(&self.root, &s.texture)).clone()?,
                };
                Some(shrink(t, s, pixel))
            });
            add(if lies || p.over_roads { Way::Over } else { Way::Solid }, body);
        }
        // What lies over other things goes last, in the order it was made: roads, junctions, markings.
        out.sort_by_key(|m| match m.way {
            Way::Cover => 0,
            Way::Solid => 1,
            Way::Over => 2,
        });
        out
    }
}

/// The texture of a surface as small as a pixel of the picture needs, so thin lines fade instead
/// of showing as dots.
fn shrink(mut t: TextureImage, s: &dayz_road_tool::mesh3d::Surface, pixel: f32) -> TextureImage {
    let (mut on_map, mut on_texture) = (0.0f32, 0.0f32);
    for (p, uv) in s.positions.chunks_exact(3).zip(s.uvs.chunks_exact(3)) {
        let area = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
        on_map += area([p[0][0], p[0][2]], [p[1][0], p[1][2]], [p[2][0], p[2][2]]);
        on_texture += area(uv[0], uv[1], uv[2]);
    }
    if on_map <= 1e-6 || t.rgba.len() < (t.width * t.height * 4) as usize {
        return t;
    }
    // Texels along a pixel.
    let mut along = (on_texture / on_map * (t.width * t.height) as f32).sqrt() * pixel;
    while along > 1.5 && t.width >= 4 && t.height >= 4 {
        let (w, h) = (t.width as usize, t.height as usize);
        let (nw, nh) = (w / 2, h / 2);
        let mut rgba = Vec::with_capacity(nw * nh * 4);
        for y in 0..nh {
            for x in 0..nw {
                let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| ((y * 2 + j) * w + x * 2 + i) * 4);
                let cover: u32 = four.iter().map(|k| t.rgba[k + 3] as u32).sum();
                for c in 0..3 {
                    let sum: u32 = four.iter().map(|k| t.rgba[k + c] as u32 * if cover > 0 { t.rgba[k + 3] as u32 } else { 1 }).sum();
                    rgba.push((sum / if cover > 0 { cover } else { 4 }) as u8);
                }
                rgba.push((cover / 4) as u8);
            }
        }
        t = TextureImage { width: nw as u32, height: nh as u32, rgba, raw: None };
        along *= 0.5;
    }
    t
}

#[cfg(test)]
mod tests {
    use crate::satmod::{bake_objects_with, BakeOptions, Roads, TILE};
    use crate::world::{World, WorldMeta};

    /// Roads show where they lie and a bridge over them; a tunnel through a hill does not.
    #[test]
    fn generated_roads_are_baked() {
        let mut w = World::new(WorldMeta::new("Bake", 128, 4.0), 20.0);
        for j in 0..=127 {
            for i in 50..78 {
                w.base.set(i, j, 45.0);
            }
        }
        w.height = w.base.clone();
        let n = &mut w.road_net;
        let p: Vec<u64> = [60.0, 160.0, 360.0, 460.0].map(|x| n.add_node([x, 250.0])).to_vec();
        let e: Vec<u64> = p.windows(2).map(|q| n.connect(q[0], q[1], "asf2").unwrap()).collect();
        n.set_built(e[1], None, Some(Default::default()));
        let root = std::env::temp_dir().join("dzwe_no_drive");
        let opts = BakeOptions { roads: Roads::of(&w, &root), ..Default::default() };
        let tiles = bake_objects_with(&[], &crate::model_info::ModelDb::new(root), 512, 512, 512.0, |_| false, &opts, &Default::default());
        let cover = |x: usize, z: usize| tiles.get(&((x / TILE) as u16, ((511 - z) / TILE) as u16)).map_or(0, |t| t[(((511 - z) % TILE) * TILE + x % TILE) * 4 + 3]);
        assert!(cover(100, 250) > 200 && cover(420, 250) > 200, "{} {}", cover(100, 250), cover(420, 250));
        assert_eq!((cover(260, 250), cover(100, 270)), (0, 0));
    }
}
