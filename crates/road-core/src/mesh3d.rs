//! Visual meshes of P3D models (MLOD or ODOL) with texture coordinates, and the PAA
//! textures they use, for the 3D view.
use crate::paa;
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// Triangles of one texture, in model coordinates (x right, y up, z forward).
#[derive(Default)]
pub struct Surface {
    pub texture: String,
    /// RVMAT of the faces, empty when they have none.
    pub material: String,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
}

#[derive(Default)]
pub struct ModelMesh {
    pub surfaces: Vec<Surface>,
    /// Lowest vertex, so road parts can be laid on the terrain.
    pub min_y: f32,
}
impl ModelMesh {
    pub fn triangles(&self) -> usize {
        self.surfaces.iter().map(|s| s.positions.len() / 3).sum()
    }
    fn from_faces(
        vertices: &[[f32; 3]],
        faces: impl Iterator<Item = MlodFace>,
    ) -> Result<Self> {
        // Surfaces in the order their textures first come in the model: models laying faces
        // over one another (crossroads) are drawn in that order.
        let mut index: HashMap<(String, String), usize> = HashMap::new();
        let mut surfaces: Vec<Surface> = Vec::new();
        for (face, texture, material) in faces {
            let key = (texture.to_lowercase(), material.to_lowercase());
            let k = *index.entry(key).or_insert_with(|| {
                surfaces.push(Surface {
                    texture: texture.clone(),
                    material: material.clone(),
                    ..Default::default()
                });
                surfaces.len() - 1
            });
            let s = &mut surfaces[k];
            for i in 1..face.len().saturating_sub(1) {
                for &(v, uv) in [&face[0], &face[i], &face[i + 1]] {
                    s.positions.push(
                        *vertices
                            .get(v)
                            .context("A face names a point the model does not have")?,
                    );
                    s.uvs.push(uv);
                }
            }
        }
        let min_y = vertices.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min);
        Ok(Self {
            surfaces,
            min_y: if min_y.is_finite() { min_y } else { 0. },
        })
    }
}

type MlodFace = (Vec<(usize, [f32; 2])>, String, String);

/// Builds a visual `ModelMesh` directly from an already-parsed MLOD `Model`, avoiding serialize+parse round-trips.
pub fn from_mlod(model: &forest_core::mlod::Model) -> Result<ModelMesh> {
    Ok(mlod_parts(model, &|_| false)?.0)
}

/// The faces of the most detailed visual LOD of `model`, split in two: those in none of the named
/// selections `part` picks, and those in one.
fn mlod_parts(model: &forest_core::mlod::Model, part: &dyn Fn(&str) -> bool) -> Result<(ModelMesh, ModelMesh)> {
    let lod = model.visual().context("The MLOD model has no visual LOD")?;
    let vertices: Vec<[f32; 3]> = lod.points.iter().map(|p| p.0).collect();
    // Selection weights: one byte per point, then one per face.
    let mut chosen = vec![false; lod.faces.len()];
    let mut proxy = vec![false; lod.faces.len()];
    for (name, data) in lod.selections() {
        let is_proxy = name.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("proxy:"));
        let is_part = part(name);
        if !is_proxy && !is_part {
            continue;
        }
        for f in 0..lod.faces.len() {
            if data.get(vertices.len() + f).is_some_and(|w| *w != 0) {
                if is_proxy {
                    proxy[f] = true;
                }
                if is_part {
                    chosen[f] = true;
                }
            }
        }
    }
    let face = |f: &forest_core::mlod::Face| -> MlodFace { (f.corners().iter().map(|v| (v.point as usize, v.uv)).collect(), f.texture.clone(), f.material.clone()) };
    let rest = ModelMesh::from_faces(&vertices, lod.faces.iter().enumerate().filter(|(i, _)| !proxy[*i] && !chosen[*i]).map(|(_, f)| face(f)))?;
    let moved = ModelMesh::from_faces(&vertices, lod.faces.iter().enumerate().filter(|(i, _)| !proxy[*i] && chosen[*i]).map(|(_, f)| face(f)))?;
    Ok((rest, moved))
}

fn mlod(b: &[u8]) -> Result<ModelMesh> {
    let model = forest_core::mlod::Model::read(b).map_err(anyhow::Error::msg)?;
    from_mlod(&model)
}

fn odol(b: &[u8]) -> Result<ModelMesh> {
    Ok(odol_parts(b, &|_| false)?.0)
}

/// [`mlod_parts`] for a binarised model.
fn odol_parts(b: &[u8], part: &dyn Fn(&str) -> bool) -> Result<(ModelMesh, ModelMesh)> {
    let lod = crate::odol::read(b, |i, _| i == 0)?
        .into_iter()
        .next()
        .context("The ODOL model has no LOD")?;
    ensure!(
        lod.uvs.len() == lod.vertices.len(),
        "The ODOL model has not one UV per point"
    );
    let mut chosen = vec![false; lod.faces.len()];
    for ((name, _), faces) in lod.selections.iter().zip(&lod.selection_faces) {
        if part(name) {
            for &f in faces {
                if let Some(c) = chosen.get_mut(f as usize) {
                    *c = true;
                }
            }
        }
    }
    let faces = lod.faces.iter().zip(&lod.face_textures).map(|(f, &t)| {
        let texture = lod.textures.get(t as usize).cloned().unwrap_or_default();
        (
            f.iter()
                .map(|&v| {
                    (
                        v as usize,
                        lod.uvs.get(v as usize).copied().unwrap_or_default(),
                    )
                })
                .collect(),
            texture,
            String::new(),
        )
    });
    let (mut rest, mut moved) = (Vec::new(), Vec::new());
    for (i, (face, c)) in faces.zip(&chosen).enumerate() {
        if lod.proxy_faces.get(i).copied().unwrap_or(false) {
            continue;
        }
        if *c { moved.push(face) } else { rest.push(face) }
    }
    Ok((ModelMesh::from_faces(&lod.vertices, rest.into_iter())?, ModelMesh::from_faces(&lod.vertices, moved.into_iter())?))
}

/// Reads the most detailed visual LOD of a P3D file.
pub fn read(path: &Path) -> Result<ModelMesh> {
    let b =
        std::fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
    parse(&b).with_context(|| path.display().to_string())
}

/// The most detailed visual LOD of a P3D model held in memory.
pub fn parse(b: &[u8]) -> Result<ModelMesh> {
    if b.starts_with(b"MLOD") {
        mlod(b)
    } else if b.starts_with(b"ODOL") {
        odol(b)
    } else {
        bail!("Unknown P3D format")
    }
}

/// The most detailed visual LOD of a P3D model held in memory, split in two: the faces in none of
/// the named selections `part` picks, and those in one (such as the parts doors move).
pub fn parse_parts(b: &[u8], part: &dyn Fn(&str) -> bool) -> Result<(ModelMesh, ModelMesh)> {
    if b.starts_with(b"MLOD") {
        mlod_parts(&forest_core::mlod::Model::read(b).map_err(anyhow::Error::msg)?, part)
    } else if b.starts_with(b"ODOL") {
        odol_parts(b, part)
    } else {
        bail!("Unknown P3D format")
    }
}

/// `#(argb,8,8,3)color(r,g,b,a,…)` procedural textures as a solid colour.
fn procedural(name: &str) -> Option<paa::Texture> {
    let args = name.split("color(").nth(1)?.split(')').next()?;
    let v: Vec<f32> = args
        .split(',')
        .take(4)
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    (v.len() >= 3).then(|| {
        let c = |x: f32| (x.clamp(0., 1.) * 255.) as u8;
        let px = [c(v[0]), c(v[1]), c(v[2]), c(*v.get(3).unwrap_or(&1.))];
        paa::Texture {
            width: 1,
            height: 1,
            rgba: px.to_vec(),
        }
    })
}

/// Texture files are given relative to the work drive (P:\); look upwards from the model.
fn resolve(name: &str, model: &Path) -> Option<PathBuf> {
    let name = name.trim_start_matches(['\\', '/']);
    let rel = Path::new(name);
    let paa = rel.with_extension("paa");
    model.ancestors().skip(1).find_map(|a| {
        [a.join(rel), a.join(&paa)]
            .into_iter()
            .find(|p| p.is_file())
    })
}

/// Meshes and textures loaded once and shared by later scene builds.
#[derive(Default, Clone)]
pub struct Cache {
    meshes: Arc<Mutex<HashMap<PathBuf, Option<Arc<ModelMesh>>>>>,
    textures: Arc<Mutex<HashMap<String, Option<Arc<paa::Texture>>>>>,
}
impl Cache {
    pub fn mesh(&self, file: &Path) -> Option<Arc<ModelMesh>> {
        if let Some(m) = self.meshes.lock().ok()?.get(file) {
            return m.clone();
        }
        let m = read(file).ok().filter(|m| m.triangles() > 0).map(Arc::new);
        self.meshes.lock().ok()?.insert(file.into(), m.clone());
        m
    }
    /// Gives a texture made in memory under `name`, so models that name it find it.
    pub fn put_texture(&self, name: &str, texture: paa::Texture) {
        if let Ok(mut t) = self.textures.lock() {
            t.insert(name.to_lowercase(), Some(Arc::new(texture)));
        }
    }
    pub fn texture(&self, name: &str, model: &Path) -> Option<Arc<paa::Texture>> {
        if name.trim().is_empty() {
            return None;
        }
        let key = name.to_lowercase();
        if let Some(t) = self.textures.lock().ok()?.get(&key) {
            return t.clone();
        }
        let t = if name.starts_with('#') {
            procedural(name)
        } else {
            resolve(name, model).and_then(|p| paa::decode(&std::fs::read(p).ok()?, 256).ok())
        }
        .map(Arc::new);
        self.textures.lock().ok()?.insert(key, t.clone());
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedural_colour_textures() {
        let t = procedural("#(argb,8,8,3)color(0.5,0.25,1,1,co)").unwrap();
        assert_eq!(t.rgba, vec![127, 63, 255, 255]);
        assert!(procedural("dz\\x_co.paa").is_none());
    }

    #[test]
    fn mlod_proxy_triangles_are_excluded() {
        let mut lod = forest_core::mlod::Lod::new(1.0);
        lod.add_triangles(
            &[
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [2.0, 0.0, 0.0],
                [2.0, 2.0, 0.0],
                [2.0, 0.0, 1.0],
            ],
            &[[0.0, 0.0]; 6],
            &[[0, 1, 2], [3, 4, 5]],
            0,
            "dz\\concrete_co.paa",
            "dz\\concrete.rvmat",
        );
        // Selection weights: 6 points + 2 faces; mark face 1 as a proxy triangle.
        let mut weights = vec![0u8; 6 + 2];
        weights[6 + 1] = 1;
        lod.tags.push(("proxy:\\dz\\chair.001".into(), weights));
        let model = forest_core::mlod::Model { lods: vec![lod] };
        let mesh = from_mlod(&model).unwrap();
        assert_eq!(mesh.triangles(), 1);
    }

    /// Real DayZ models when the P: drive is mounted; skipped otherwise.
    #[test]
    fn reads_textured_meshes_of_dayz_road_and_track_parts() {
        let road = Path::new("P:/dz/structures/roads/parts/asf2_25.p3d");
        let track = Path::new("P:/dz/structures/rail/Tracks/Rail_Track_25.p3d");
        if !road.exists() || !track.exists() {
            return;
        }
        let cache = Cache::default();
        for file in [road, track] {
            let m = cache.mesh(file).unwrap();
            assert!(m.triangles() >= 2, "{}", file.display());
            let length = m
                .surfaces
                .iter()
                .flat_map(|s| &s.positions)
                .map(|p| p[2])
                .fold((f32::MAX, f32::MIN), |r, z| (r.0.min(z), r.1.max(z)));
            assert!(
                length.1 - length.0 > 20.,
                "{} spans {length:?}",
                file.display()
            );
            let textured = m
                .surfaces
                .iter()
                .filter(|s| cache.texture(&s.texture, file).is_some())
                .count();
            assert!(
                textured > 0,
                "{}: {:?}",
                file.display(),
                m.surfaces.iter().map(|s| &s.texture).collect::<Vec<_>>()
            );
            for s in &m.surfaces {
                assert!(
                    s.uvs
                        .iter()
                        .all(|uv| uv[0].is_finite() && uv[1].is_finite())
                );
            }
        }
    }
}
