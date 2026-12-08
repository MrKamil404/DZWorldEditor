//! glTF files (`.gltf` with their buffers and pictures, or one `.glb`). glTF is in metres, right
//! handed and y up; its normal maps are as OpenGL has them, and its roughness and metalness are
//! in the green and blue of one picture.

use super::{p3d_triangle, Material, Mesh, Scene, NO_MATERIAL};
use crate::road_net::junction::Image;
use anyhow::{anyhow, Result};
use std::path::Path;
use std::sync::Arc;

type M4 = [[f32; 4]; 4];

pub(super) fn read(path: &Path) -> Result<Scene> {
    let (doc, buffers, images) = gltf::import(path).map_err(|e| anyhow!("{} could not be read: {e}", path.display()))?;
    let mut out = Scene::default();
    let pictures: Vec<Option<Arc<Image>>> = images.iter().map(picture).collect();
    for (k, p) in pictures.iter().enumerate() {
        if p.is_none() {
            out.warnings.push(format!("Picture {k} of the file has a pixel format the editor does not read"));
        }
    }
    let tex = |t: Option<gltf::texture::Texture>| t.and_then(|t| pictures.get(t.source().index()).cloned().flatten());
    out.materials = doc
        .materials()
        .map(|m| {
            let pbr = m.pbr_metallic_roughness();
            let rm = tex(pbr.metallic_roughness_texture().map(|t| t.texture()));
            let base = tex(pbr.base_color_texture().map(|t| t.texture()));
            let color = pbr.base_color_factor();
            Material {
                name: m.name().unwrap_or_default().to_string(),
                color,
                transparent: m.alpha_mode() != gltf::material::AlphaMode::Opaque,
                base,
                normal: tex(m.normal_texture().map(|t| t.texture())),
                roughness: pbr.roughness_factor(),
                metalness: pbr.metallic_factor(),
                roughness_map: rm.clone().map(|p| (p, 1)),
                metalness_map: rm.map(|p| (p, 2)),
                occlusion: tex(m.occlusion_texture().map(|t| t.texture())).map(|p| (p, 0)),
            }
        })
        .collect();
    let scene = doc.default_scene().or_else(|| doc.scenes().next()).ok_or_else(|| anyhow!("{} has no scene", path.display()))?;
    let identity = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    for node in scene.nodes() {
        walk(&node, identity, &buffers, &mut out);
    }
    Ok(out)
}

fn walk(node: &gltf::Node, parent: M4, buffers: &[gltf::buffer::Data], out: &mut Scene) {
    let m = mul(parent, node.transform().matrix());
    let name = node.name().map(str::to_string).or_else(|| node.mesh().and_then(|m| m.name().map(str::to_string))).unwrap_or_default();
    match node.mesh() {
        Some(mesh) => {
            let normal_matrix = normal_matrix(m);
            let mut part = Mesh { name, ..Default::default() };
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    out.warnings.push(format!("{}: only triangles are read, not lines or points", part.name));
                    continue;
                }
                let reader = prim.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
                let Some(positions) = reader.read_positions() else { continue };
                let base = part.positions.len() as u32;
                let positions: Vec<[f32; 3]> = positions.map(|p| point(m, p)).collect();
                let normals: Option<Vec<[f32; 3]>> = reader.read_normals().map(|n| n.map(|n| direction(normal_matrix, n)).collect());
                let uvs: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());
                let indices: Vec<u32> = match reader.read_indices() {
                    Some(i) => i.into_u32().collect(),
                    None => (0..positions.len() as u32).collect(),
                };
                let material = prim.material().index().map_or(NO_MATERIAL, |k| k as u32);
                for c in indices.chunks_exact(3) {
                    if c.iter().any(|&i| i as usize >= positions.len()) {
                        continue;
                    }
                    let c = [c[0], c[1], c[2]];
                    let at = c.map(|i| positions[i as usize]);
                    let n = normals.as_ref().map(|n| c.map(|i| n[i as usize]));
                    let uv = c.map(|i| uvs.as_ref().map_or([0.0; 2], |u| u[i as usize]));
                    part.triangles.push(p3d_triangle(c.map(|i| base + i), at, n, uv, material));
                }
                part.positions.extend(positions.into_iter().map(super::to_p3d));
            }
            out.meshes.push(part);
        }
        None if node.camera().is_none() && node.skin().is_none() => {
            out.points.push((name, super::to_p3d(point(m, [0.0; 3]))));
        }
        None => {}
    }
    for child in node.children() {
        walk(&child, m, buffers, out);
    }
}

/// glTF matrices are by columns.
fn mul(a: M4, b: M4) -> M4 {
    let mut r = [[0.0; 4]; 4];
    for (c, col) in r.iter_mut().enumerate() {
        for (row, v) in col.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[k][row] * b[c][k]).sum();
        }
    }
    r
}

fn point(m: M4, p: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
}

/// The matrix normals are turned by: the inverse of the transpose of the 3x3 part, which keeps
/// them upright to their faces when a part is stretched.
fn normal_matrix(m: M4) -> [[f32; 3]; 3] {
    let a = |r: usize, c: usize| m[c][r];
    let cof = |r: usize, c: usize| {
        let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
        let (c1, c2) = ((c + 1) % 3, (c + 2) % 3);
        a(r1, c1) * a(r2, c2) - a(r1, c2) * a(r2, c1)
    };
    // The cofactor matrix is the inverse transposed times the determinant, whose size does not
    // count for directions; its sign does, and is kept.
    let det = a(0, 0) * cof(0, 0) + a(0, 1) * cof(0, 1) + a(0, 2) * cof(0, 2);
    let s = if det < 0.0 { -1.0 } else { 1.0 };
    [0, 1, 2].map(|r| [0, 1, 2].map(|c| cof(r, c) * s))
}

fn direction(n: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    super::unit([0, 1, 2].map(|r| n[r][0] * v[0] + n[r][1] * v[1] + n[r][2] * v[2]))
}

fn picture(d: &gltf::image::Data) -> Option<Arc<Image>> {
    use gltf::image::Format as F;
    let n = (d.width * d.height) as usize;
    let rgba: Vec<u8> = match d.format {
        F::R8G8B8A8 => d.pixels.clone(),
        F::R8G8B8 => d.pixels.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        F::R8G8 => d.pixels.chunks_exact(2).flat_map(|p| [p[0], p[1], 0, 255]).collect(),
        F::R8 => d.pixels.iter().flat_map(|&p| [p, p, p, 255]).collect(),
        F::R16G16B16A16 => d.pixels.chunks_exact(2).map(|p| p[1]).collect(),
        F::R16G16B16 => d.pixels.chunks_exact(6).flat_map(|p| [p[1], p[3], p[5], 255]).collect(),
        _ => return None,
    };
    (rgba.len() == n * 4).then(|| Arc::new(Image { width: d.width, height: d.height, rgba }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrices_by_columns_multiply_and_turn_normals() {
        // Moved by (1, 2, 3), then stretched twice along x.
        let moved = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [1.0, 2.0, 3.0, 1.0]];
        let wide = [[2.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let m = mul(moved, wide);
        assert_eq!(point(m, [1.0, 1.0, 1.0]), [3.0, 3.0, 4.0]);
        // A slope of 45° stretched along x gets less steep, and its normal more upright.
        let n = direction(normal_matrix(m), super::super::unit([-1.0, 1.0, 0.0]));
        assert!((n[1] / -n[0] - 2.0).abs() < 1e-4, "{n:?}");
    }
}
