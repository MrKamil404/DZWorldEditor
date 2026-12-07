//! FBX and OBJ files, read by ufbx. ufbx turns them into metres and the right-handed, y-up space
//! of glTF, whatever the file was saved in (Blender saves z up, 3ds Max centimetres).

use super::{decode_image, p3d_triangle, unit, Material, Mesh, Scene, NO_MATERIAL};
use crate::road_net::junction::Image;
use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) fn read(path: &Path) -> Result<Scene> {
    let axes = ufbx::CoordinateAxes::right_handed_y_up();
    let opts = ufbx::LoadOpts {
        target_axes: axes,
        target_unit_meters: 1.0,
        space_conversion: ufbx::SpaceConversion::ModifyGeometry,
        generate_missing_normals: true,
        obj_axes: axes,
        obj_unit_meters: 1.0,
        load_external_files: true,
        ignore_missing_external_files: true,
        ..Default::default()
    };
    let name = path.to_string_lossy();
    let scene = ufbx::load_file(&name, opts).map_err(|e| anyhow!("{} could not be read: {}", path.display(), &*e.description))?;
    let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let mut out = Scene::default();
    let mut pictures = Pictures { folder, cache: HashMap::new(), warnings: Vec::new() };
    out.materials = scene.materials.iter().map(|m| material(m, &mut pictures)).collect();
    for node in scene.nodes.iter() {
        if node.is_root {
            continue;
        }
        let name = node.element.name.to_string();
        match &node.mesh {
            Some(mesh) => out.meshes.push(read_mesh(&name, node, mesh)),
            None if node.attrib.is_none() || node.attrib_type == ufbx::ElementType::Empty => {
                let p = ufbx::transform_position(&node.node_to_world, ufbx::Vec3 { x: 0.0, y: 0.0, z: 0.0 });
                out.points.push((name, super::to_p3d([p.x as f32, p.y as f32, p.z as f32])));
            }
            None => {}
        }
    }
    out.warnings = pictures.warnings;
    Ok(out)
}

fn read_mesh(name: &str, node: &ufbx::Node, mesh: &ufbx::Mesh) -> Mesh {
    let to_world = &node.geometry_to_world;
    let for_normals = ufbx::matrix_for_normals(to_world);
    let v = |p: ufbx::Vec3| [p.x as f32, p.y as f32, p.z as f32];
    let positions: Vec<[f32; 3]> = mesh.vertices.iter().map(|p| v(ufbx::transform_position(to_world, *p))).collect();
    // The node's own materials, when it uses the mesh with others than the mesh has.
    let materials: Vec<u32> = if node.materials.is_empty() { mesh.materials.iter().map(|m| m.element.typed_id).collect() } else { node.materials.iter().map(|m| m.element.typed_id).collect() };
    let mut corners = vec![0u32; mesh.max_face_triangles * 3];
    let mut triangles = Vec::with_capacity(mesh.num_triangles);
    for (f, face) in mesh.faces.iter().enumerate() {
        let material = mesh.face_material.get(f).and_then(|&k| materials.get(k as usize)).copied().unwrap_or(NO_MATERIAL);
        let count = mesh.triangulate_face(&mut corners, *face) as usize;
        for t in 0..count {
            let c = [corners[t * 3], corners[t * 3 + 1], corners[t * 3 + 2]].map(|i| i as usize);
            let points = c.map(|i| mesh.vertex_indices[i]);
            let at = points.map(|p| positions[p as usize]);
            let normals = mesh.vertex_normal.exists.then(|| c.map(|i| unit(v(ufbx::transform_direction(&for_normals, mesh.vertex_normal[i])))));
            // FBX and OBJ have v going up the picture.
            let uv = c.map(|i| if mesh.vertex_uv.exists { let w = mesh.vertex_uv[i]; [w.x as f32, 1.0 - w.y as f32] } else { [0.0; 2] });
            triangles.push(p3d_triangle(points, at, normals, uv, material));
        }
    }
    Mesh { name: name.to_string(), positions: positions.into_iter().map(super::to_p3d).collect(), triangles }
}

fn material(m: &ufbx::Material, pictures: &mut Pictures) -> Material {
    let pbr = &m.pbr;
    let value = |map: &ufbx::MaterialMap, default: f32| if map.has_value { map.value_vec4.x as f32 } else { default };
    let mut color = if pbr.base_color.has_value { let c = pbr.base_color.value_vec4; [c.x as f32, c.y as f32, c.z as f32, 1.0] } else { [1.0; 4] };
    let factor = value(&pbr.base_factor, 1.0);
    color = [color[0] * factor, color[1] * factor, color[2] * factor, 1.0];
    let opacity = value(&pbr.opacity, 1.0);
    color[3] = opacity;
    let mut picture = |maps: &[&ufbx::MaterialMap]| maps.iter().find_map(|map| map.texture.as_ref()).and_then(|t| pictures.get(t));
    let base = picture(&[&pbr.base_color, &m.fbx.diffuse_color]);
    let normal = picture(&[&pbr.normal_map, &m.fbx.normal_map]);
    let roughness_map = picture(&[&pbr.roughness]).map(|p| (p, 0));
    let metalness_map = picture(&[&pbr.metalness]).map(|p| (p, 0));
    let occlusion = picture(&[&pbr.ambient_occlusion]).map(|p| (p, 0));
    let transparent = opacity < 0.99 || pbr.opacity.texture.is_some() || base.as_ref().is_some_and(|b| b.rgba.chunks_exact(4).any(|p| p[3] < 250));
    Material {
        name: m.element.name.to_string(),
        color,
        base,
        normal,
        roughness: value(&pbr.roughness, 0.8).clamp(0.0, 1.0),
        metalness: value(&pbr.metalness, 0.0).clamp(0.0, 1.0),
        roughness_map,
        metalness_map,
        occlusion,
        transparent,
    }
}

/// Pictures the file names, each read once: from inside the file, or from beside it.
struct Pictures {
    folder: PathBuf,
    cache: HashMap<String, Option<Arc<Image>>>,
    warnings: Vec<String>,
}

impl Pictures {
    fn get(&mut self, t: &ufbx::Texture) -> Option<Arc<Image>> {
        let key = if t.content.is_empty() { t.filename.to_string() } else { format!("{}#{}", t.filename.to_string(), t.element.element_id) };
        if let Some(p) = self.cache.get(&key) {
            return p.clone();
        }
        let picture = if !t.content.is_empty() {
            decode_image(&t.content)
        } else {
            let file_name = Path::new(&*t.filename).file_name().map(PathBuf::from);
            let tries = [Some(PathBuf::from(&*t.absolute_filename)), Some(self.folder.join(&*t.relative_filename)), file_name.map(|f| self.folder.join(f))];
            tries.into_iter().flatten().filter(|p| p.is_file()).find_map(|p| std::fs::read(p).ok().and_then(|b| decode_image(&b)))
        };
        if picture.is_none() {
            self.warnings.push(format!("The picture {} could not be read", &*t.filename));
        }
        self.cache.insert(key, picture.clone());
        picture
    }
}
