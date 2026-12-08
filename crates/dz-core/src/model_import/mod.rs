//! Models made in other programs (FBX, OBJ, glTF) turned into P3D models the game takes.
//!
//! A file is first read into a [`Scene`] in the space of P3D models: metres, x right, y up and
//! z forward, a left-handed space. FBX and OBJ are read by ufbx and glTF by the `gltf` crate,
//! both first into the right-handed, y-up space of glTF (+z towards the viewer), which then
//! has its z turned round. That is the turn Arma's and DayZ's tools make for Blender: Blender's
//! x stays x, its z (up) becomes y and its y becomes z.
//!
//! What each part of the file becomes goes by its name, as in Unreal Engine:
//! - `UCX_<anything>`: collision, made of closed convex parts (geometry, view and fire
//!   geometry LODs). Each separate piece of such a mesh is one part.
//! - `<anything>_LOD1`, `_LOD2`...: the visual LODs further away; the rest is the closest one.
//! - a name with `roadway` in it: what is walked and driven on (the roadway LOD), not drawn.
//! - an empty (a node with no mesh): a memory point of its name, such as `LB` or `PE`.
//!
//! What is missing is made: collision from the drawn parts, roadway from the faces looking up,
//! further LODs by simplifying the closest one. See [`p3d::build`].

pub mod adopt;
pub mod hull;
pub mod p3d;
pub mod textures;

mod fbx;
mod gltf_file;

use crate::road_net::junction::Image;
use anyhow::{bail, Result};
use std::path::Path;
use std::sync::Arc;

/// The file types that can be read, by extension.
pub const EXTENSIONS: &[&str] = &["fbx", "obj", "gltf", "glb"];

/// A model read from a file, in the space of P3D models.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub meshes: Vec<Mesh>,
    /// Empties: their name and place.
    pub points: Vec<(String, [f32; 3])>,
    pub materials: Vec<Material>,
    /// What could not be read, said plainly.
    pub warnings: Vec<String>,
}

/// One object of the file.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<Triangle>,
}

/// No material: faces drawn plain grey.
pub const NO_MATERIAL: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Triangle {
    /// Going round so that `(b - a) × (c - a)` points inwards, as P3D models have them.
    pub points: [u32; 3],
    /// Outward normal of each corner.
    pub normals: [[f32; 3]; 3],
    /// Texture coordinates, with v going down the picture as the game has it.
    pub uv: [[f32; 2]; 3],
    /// Index into [`Scene::materials`], or [`NO_MATERIAL`].
    pub material: u32,
}

/// The look of faces, as PBR programs give it.
#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    /// Colour the base colour picture is multiplied by.
    pub color: [f32; 4],
    pub base: Option<Arc<Image>>,
    /// Normal map, as OpenGL has them (green up) unless the file says otherwise.
    pub normal: Option<Arc<Image>>,
    pub roughness: f32,
    pub metalness: f32,
    /// Pictures of roughness, metalness and ambient occlusion, with the channel each is in.
    pub roughness_map: Option<(Arc<Image>, usize)>,
    pub metalness_map: Option<(Arc<Image>, usize)>,
    pub occlusion: Option<(Arc<Image>, usize)>,
    /// Some of it can be seen through.
    pub transparent: bool,
}

impl Default for Material {
    fn default() -> Self {
        Material { name: String::new(), color: [1.0; 4], base: None, normal: None, roughness: 0.8, metalness: 0.0, roughness_map: None, metalness_map: None, occlusion: None, transparent: false }
    }
}

/// What a part of the file is for, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Drawn, in the visual LOD of this number (0 is the closest).
    Visual(u32),
    Collision,
    Roadway,
}

pub fn role(name: &str) -> Role {
    let low = name.to_ascii_lowercase();
    if low.starts_with("ucx_") {
        return Role::Collision;
    }
    if low.contains("roadway") {
        return Role::Roadway;
    }
    // `wall_LOD2`, also with a number added by the program (`wall_LOD2.001`).
    let stem = low.split('.').next().unwrap_or(&low);
    if let Some((_, n)) = stem.rsplit_once("_lod") {
        if let Ok(n) = n.parse::<u32>() {
            return Role::Visual(n);
        }
    }
    Role::Visual(0)
}

/// Reads a model file, by its extension.
pub fn read(path: &Path) -> Result<Scene> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut scene = match ext.as_str() {
        "fbx" | "obj" => fbx::read(path)?,
        "gltf" | "glb" => gltf_file::read(path)?,
        _ => bail!("{} is not a model file the editor reads (FBX, OBJ, glTF)", path.display()),
    };
    scene.meshes.retain(|m| !m.triangles.is_empty());
    if scene.meshes.is_empty() {
        bail!("{} has no meshes", path.display());
    }
    Ok(scene)
}

impl Scene {
    /// Box around all meshes.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut it = self.meshes.iter().flat_map(|m| &m.positions).peekable();
        it.peek()?;
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in it {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    }

    /// Makes everything `f` times as big, for a model not made in metres.
    pub fn scale(&mut self, f: f32) {
        for m in &mut self.meshes {
            m.positions.iter_mut().for_each(|p| *p = p.map(|v| v * f));
        }
        for p in &mut self.points {
            p.1 = p.1.map(|v| v * f);
        }
    }

    /// Turns everything about the y axis by a quarter: x becomes z and z becomes -x.
    pub fn turn_quarter(&mut self) {
        let turn = |p: [f32; 3]| [-p[2], p[1], p[0]];
        for m in &mut self.meshes {
            m.positions.iter_mut().for_each(|p| *p = turn(*p));
            for t in &mut m.triangles {
                t.normals = t.normals.map(turn);
            }
        }
        for p in &mut self.points {
            p.1 = turn(p.1);
        }
    }
}

/// One triangle of a mesh being read: its corners in the right-handed, y-up space of glTF,
/// with their outward normals when the file has them. Turned into P3D space and wound as P3D
/// models are.
pub(crate) fn p3d_triangle(points: [u32; 3], at: [[f32; 3]; 3], normals: Option<[[f32; 3]; 3]>, uv: [[f32; 2]; 3], material: u32) -> Triangle {
    let at = at.map(to_p3d);
    let inward = cross(sub(at[1], at[0]), sub(at[2], at[0]));
    let normals = match normals {
        Some(n) => n.map(|n| unit(to_p3d(n))),
        // A file without normals: its faces go round anticlockwise seen from outside, which the
        // mirrored space turns to inwards.
        None => [unit(inward.map(|c| -c)); 3],
    };
    let out = [0, 1, 2].iter().fold([0.0; 3], |s, &k| add(s, normals[k]));
    let mut t = Triangle { points, normals, uv, material };
    if dot(inward, out) > 0.0 {
        t.points.swap(1, 2);
        t.normals.swap(1, 2);
        t.uv.swap(1, 2);
    }
    t
}

/// From the right-handed, y-up space of glTF into P3D space.
pub(crate) fn to_p3d(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[1], -p[2]]
}

pub(crate) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn unit(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { a.map(|c| c / l) } else { [0.0, 1.0, 0.0] }
}

/// A picture file or the bytes of one, as RGBA.
pub(crate) fn decode_image(bytes: &[u8]) -> Option<Arc<Image>> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(Arc::new(Image { width: img.width(), height: img.height(), rgba: img.into_raw() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_known_by_their_names() {
        assert_eq!(role("UCX_Deck_01"), Role::Collision);
        assert_eq!(role("deck_roadway"), Role::Roadway);
        assert_eq!(role("Deck_LOD2"), Role::Visual(2));
        assert_eq!(role("Deck_LOD1.001"), Role::Visual(1));
        assert_eq!(role("Deck"), Role::Visual(0));
        assert_eq!(role("Deck_lodge"), Role::Visual(0));
    }

    #[test]
    fn triangles_are_wound_as_p3d_models_have_them() {
        // A face looking up in glTF space, anticlockwise from above as glTF has its fronts.
        let at = [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]];
        for normals in [None, Some([[0.0, 1.0, 0.0]; 3])] {
            let t = p3d_triangle([0, 1, 2], at, normals, [[0.0; 2]; 3], 0);
            let p = t.points.map(|i| to_p3d(at[i as usize]));
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            assert!(n[1] < 0.0, "{n:?}");
            assert!(t.normals.iter().all(|n| n[1] > 0.99), "{:?}", t.normals);
        }
        // Wound the other way, the normals decide.
        let t = p3d_triangle([0, 1, 2], [at[0], at[2], at[1]], Some([[0.0, 1.0, 0.0]; 3]), [[0.0; 2]; 3], 0);
        assert_eq!(t.points, [0, 2, 1]);
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("dzwe_import_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The volume of a mesh: below 0 when its faces are wound as P3D models have them.
    fn volume(m: &Mesh) -> f32 {
        m.triangles.iter().map(|t| { let [a, b, c] = t.points.map(|k| m.positions[k as usize]); dot(a, cross(b, c)) / 6.0 }).sum()
    }

    #[test]
    fn obj_files_are_read_with_their_materials() {
        let d = folder("obj");
        image::RgbaImage::from_pixel(8, 4, image::Rgba([10, 20, 30, 255])).save(d.join("stone.png")).unwrap();
        std::fs::write(d.join("deck.mtl"), "newmtl Stone\nKd 1 1 1\nmap_Kd stone.png\n").unwrap();
        // A cube 2 m across, y up, its faces anticlockwise from outside; and a collision box.
        let mut obj = String::from("mtllib deck.mtl\no Deck\n");
        for v in ["0 0 0", "2 0 0", "2 2 0", "0 2 0", "0 0 2", "2 0 2", "2 2 2", "0 2 2"] {
            obj += &format!("v {v}\n");
        }
        obj += "vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl Stone\n";
        for f in ["1 4 3 2", "5 6 7 8", "1 2 6 5", "4 8 7 3", "1 5 8 4", "2 3 7 6"] {
            let i: Vec<&str> = f.split(' ').collect();
            obj += &format!("f {}/1 {}/2 {}/3 {}/4\n", i[0], i[1], i[2], i[3]);
        }
        obj += "o UCX_Deck\nv 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 2\nf 9 10 11\nf 9 11 12\nf 9 12 10\nf 10 12 11\n";
        std::fs::write(d.join("deck.obj"), obj).unwrap();
        let s = read(&d.join("deck.obj")).unwrap();
        let deck = s.meshes.iter().find(|m| m.name == "Deck").unwrap();
        assert_eq!(deck.triangles.len(), 12);
        assert!((volume(deck) + 8.0).abs() < 1e-4, "{}", volume(deck));
        // y stays up and z turns round.
        let (lo, hi) = s.bounds().unwrap();
        assert_eq!((lo, hi), ([0.0, 0.0, -2.0], [2.0, 2.0, 0.0]));
        assert!(s.meshes.iter().any(|m| role(&m.name) == Role::Collision));
        let stone = &s.materials[deck.triangles[0].material as usize];
        assert_eq!(stone.name, "Stone");
        assert_eq!(stone.base.as_ref().map(|b| (b.width, b.height, b.rgba[0])), Some((8, 4, 10)));
        // v goes down the picture in the game.
        assert!(deck.triangles.iter().flat_map(|t| t.uv).any(|uv| uv == [0.0, 1.0]));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn fbx_files_in_centimetres_with_z_up_are_turned_into_metres_with_y_up() {
        let d = folder("fbx");
        // As Blender and 3ds Max have it: z up, in centimetres. A face 1 m by 2 m on the ground,
        // looking up, and an empty LB 3 m up.
        let fbx = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
GlobalSettings:  {
	Version: 1000
	Properties70:  {
		P: "UpAxis", "int", "Integer", "",2
		P: "UpAxisSign", "int", "Integer", "",1
		P: "FrontAxis", "int", "Integer", "",1
		P: "FrontAxisSign", "int", "Integer", "",-1
		P: "CoordAxis", "int", "Integer", "",0
		P: "CoordAxisSign", "int", "Integer", "",1
		P: "UnitScaleFactor", "double", "Number", "",1
	}
}
Objects:  {
	Geometry: 1000, "Geometry::Deck", "Mesh" {
		Vertices: *12 {
			a: 0,0,0,100,0,0,100,200,0,0,200,0
		}
		PolygonVertexIndex: *4 {
			a: 0,1,2,-4
		}
	}
	Model: 2000, "Model::Deck", "Mesh" {
		Version: 232
	}
	Model: 3000, "Model::LB", "Null" {
		Version: 232
		Properties70:  {
			P: "Lcl Translation", "Lcl Translation", "", "A",100,200,300
		}
	}
}
Connections:  {
	C: "OO",1000,2000
	C: "OO",2000,0
	C: "OO",3000,0
}
"#;
        std::fs::write(d.join("deck.fbx"), fbx).unwrap();
        let s = read(&d.join("deck.fbx")).unwrap();
        let deck = &s.meshes[0];
        assert_eq!(deck.name, "Deck");
        let (lo, hi) = s.bounds().unwrap();
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        // Blender's x stays x, its z becomes y and its y becomes z.
        assert!(close(lo, [0.0, 0.0, 0.0]) && close(hi, [1.0, 0.0, 2.0]), "{lo:?} {hi:?}");
        let lb = s.points.iter().find(|p| p.0 == "LB").unwrap().1;
        assert!(close(lb, [1.0, 3.0, 2.0]), "{lb:?}");
        // The face looks up and is wound inwards.
        for t in &deck.triangles {
            assert!(t.normals.iter().all(|n| n[1] > 0.99), "{:?}", t.normals);
            let p = t.points.map(|k| deck.positions[k as usize]);
            assert!(cross(sub(p[1], p[0]), sub(p[2], p[0]))[1] < 0.0);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gltf_files_are_read_with_their_node_transforms() {
        let d = folder("gltf");
        // A quad 1 m square looking up, wound anticlockwise from above as glTF has it.
        let mut bin = Vec::new();
        for p in [[0f32, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, 0.0]] {
            p.iter().for_each(|c| bin.extend(c.to_le_bytes()));
        }
        for i in [0u16, 1, 2, 0, 2, 3] {
            bin.extend(i.to_le_bytes());
        }
        std::fs::write(d.join("quad.bin"), &bin).unwrap();
        let json = r#"{
  "asset": {"version": "2.0"},
  "scene": 0,
  "scenes": [{"nodes": [0, 1]}],
  "nodes": [
    {"name": "Deck", "mesh": 0, "scale": [2, 1, 1], "translation": [0, 5, 0]},
    {"name": "PE", "translation": [1, 2, 3]}
  ],
  "materials": [{"name": "Metal", "pbrMetallicRoughness": {"baseColorFactor": [0.5, 0.5, 0.5, 1], "metallicFactor": 1, "roughnessFactor": 0.25}}],
  "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
  "buffers": [{"uri": "quad.bin", "byteLength": 60}],
  "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 48}, {"buffer": 0, "byteOffset": 48, "byteLength": 12}],
  "accessors": [
    {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [0, 0, 0], "max": [1, 0, 1]},
    {"bufferView": 1, "componentType": 5123, "count": 6, "type": "SCALAR"}
  ]
}"#;
        std::fs::write(d.join("quad.gltf"), json).unwrap();
        let s = read(&d.join("quad.gltf")).unwrap();
        let (lo, hi) = s.bounds().unwrap();
        assert_eq!((lo, hi), ([0.0, 5.0, -1.0], [2.0, 5.0, 0.0]));
        assert_eq!(s.points, vec![("PE".to_string(), [1.0, 2.0, -3.0])]);
        let m = &s.meshes[0];
        for t in &m.triangles {
            // No normals in the file: they come from the winding, and look up.
            assert!(t.normals.iter().all(|n| n[1] > 0.99), "{:?}", t.normals);
        }
        assert_eq!(s.materials[0].metalness, 1.0);
        assert_eq!(s.materials[0].roughness, 0.25);
        let _ = std::fs::remove_dir_all(&d);
    }
}
