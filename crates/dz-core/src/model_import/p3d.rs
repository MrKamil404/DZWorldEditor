//! A [`Scene`] made into a P3D model with every LOD the game needs, the way the editor's own
//! bridges and tunnels are made (`road_net::structure`):
//! - visual LODs 1, 2, 4...: the drawn meshes, with their own `_LODn` meshes or else simpler
//!   copies made by `mesh_simplify`; they cast the shadows, so there is no shadow LOD;
//! - geometry (1e13): closed convex parts, each in a selection `ComponentNN`, with the mass on
//!   their points, and `autocenter=0` so the model keeps the origin it was made with;
//! - view (6e15) and fire geometry (7e15): the same parts, the latter with the material of
//!   `dz\data\data\penetration` that says what stops a bullet;
//! - roadway (3e15): what is walked and driven on, facing up, with a texture of
//!   `dz\surfaces\data\roadway` that sets its sound and grip;
//! - memory (1e15): the empties of the file, and for a road piece the points LB and PB (left
//!   and right where its road begins) and LE and PE (where it ends), as the game's road parts
//!   have them.
//!
//! A road piece runs along z, from its lowest z to its highest, as road parts do; one made
//! running along x is turned a quarter. It gets the named properties `class=road`, `map=<kind>`
//! and `damage=no`, as the game's bridges have.

use super::hull;
use super::textures::{look, Look};
use super::{dot, role, Material, Mesh, Role, Scene, Triangle, NO_MATERIAL};
use crate::road_net::junction::Image;
use anyhow::{bail, Result};
use forest_core::mlod::{self, Lod, Model};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

/// How to make the model.
#[derive(Clone, Debug)]
pub struct Options {
    /// Where its files will be in the game, such as `mymap\data\kits\stone_bridge`.
    pub folder: String,
    /// The model's file name, which also starts the names of its pictures.
    pub name: String,
    /// A piece of road: laid along z, with LB, PB, LE and PE, and known as a road to the game.
    pub road: bool,
    /// The `map` property of a road piece (`road`, `main road`, `track`...).
    pub map: String,
    /// Roadway texture of `dz\surfaces\data\roadway`, such as `concrete_ext`.
    pub surface: String,
    /// Material of `dz\data\data\penetration`, such as `concrete`.
    pub penetration: String,
    /// Kilograms.
    pub mass: f32,
    /// Normal maps of the file are as DirectX has them (Unreal), not OpenGL (Blender, glTF).
    pub normal_directx: bool,
    /// How many further LODs to make when the file has none of its own.
    pub lods: u32,
    /// Whether to turn the model a quarter first; `None` turns a road piece whose road runs
    /// along x. Parts of one kit are all turned as the first of them is, so they stay together.
    pub turn: Option<bool>,
    /// The road runs inside it, as in a tunnel: of what is walked on, the lowest is its road and
    /// not the bigger roof over it.
    pub inside: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { folder: String::new(), name: "model".into(), road: false, map: "road".into(), surface: "concrete_ext".into(), penetration: "concrete".into(), mass: 10000.0, normal_directx: false, lods: 2, turn: None, inside: false }
    }
}

/// The model and the files that go with it.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub model: Model,
    /// Pictures by their game path (`.paa`).
    pub pictures: Vec<(String, Arc<Image>)>,
    /// `.rvmat` files by their game path, with their text.
    pub materials: Vec<(String, String)>,
    /// What was made up or left out, said plainly.
    pub warnings: Vec<String>,
}

/// The game path of the model itself.
pub fn model_path(o: &Options) -> String {
    format!("{}\\{}.p3d", o.folder, o.name)
}

pub fn build(scene: &Scene, o: &Options) -> Result<Built> {
    let mut scene = scene.clone();
    let mut warnings = scene.warnings.clone();
    let by_role = |s: &Scene, r: fn(Role) -> bool| -> Vec<Mesh> { s.meshes.iter().filter(|m| r(role(&m.name))).cloned().collect() };
    if o.turn.unwrap_or(o.road && across(&scene, o.inside)) {
        scene.turn_quarter();
        warnings.push("The model was turned a quarter so its road runs along z".into());
    }
    let visual = by_role(&scene, |r| matches!(r, Role::Visual(_)));
    if visual.is_empty() {
        bail!("The model has nothing to draw: every mesh is collision or roadway");
    }

    // Looks: one per material used.
    let mut looks: HashMap<u32, Look> = HashMap::new();
    let mut materials = Vec::new();
    let mut pictures: Vec<(String, Arc<Image>)> = Vec::new();
    for m in &visual {
        for t in &m.triangles {
            looks.entry(t.material).or_insert_with(|| {
                let plain = Material { color: [0.5, 0.5, 0.5, 1.0], ..Default::default() };
                let mat = scene.materials.get(t.material as usize).unwrap_or(&plain);
                let name = if t.material == NO_MATERIAL { format!("{}_plain", o.name) } else { format!("{}_{}", o.name, file_name(&mat.name, t.material)) };
                let l = look(mat, &o.folder, &name, o.normal_directx);
                materials.push((l.material.clone(), l.text.clone()));
                pictures.extend(l.pictures.iter().cloned());
                l
            });
        }
    }

    let mut lods = Vec::new();
    // Visual LODs, by their number.
    let mut levels: BTreeMap<u32, Vec<&Mesh>> = BTreeMap::new();
    for m in &visual {
        if let Role::Visual(n) = role(&m.name) {
            levels.entry(n).or_default().push(m);
        }
    }
    let nearest: Vec<Mesh> = levels.get(&0).map(|l| l.iter().map(|m| (*m).clone()).collect()).unwrap_or_default();
    if nearest.is_empty() {
        bail!("The model has no meshes for its nearest LOD, only _LOD1 and further ones");
    }
    let mut drawn: Vec<(f32, Vec<Mesh>)> = levels.iter().map(|(n, ms)| (2f32.powi(*n as i32), ms.iter().map(|m| (*m).clone()).collect())).collect();
    if levels.len() == 1 && o.lods > 0 {
        let size = bounds(nearest.iter().flat_map(|m| m.positions.iter())).map_or(1.0, |(lo, hi)| super::dot(super::sub(hi, lo), super::sub(hi, lo)).sqrt());
        let count = |ms: &[Mesh]| ms.iter().map(|m| m.triangles.len()).sum::<usize>();
        let mut last = count(&nearest);
        for (k, share) in [0.005f32, 0.015, 0.04, 0.1].iter().take(o.lods as usize).enumerate() {
            let simpler: Vec<Mesh> = nearest.iter().map(|m| simplified(m, size * share)).collect();
            let n = count(&simpler);
            // Not worth a LOD unless it is much lighter.
            if (n as f32) > last as f32 * 0.7 {
                continue;
            }
            last = n;
            drawn.push((2f32.powi(k as i32 + 1), simpler));
        }
    }
    for (resolution, meshes) in &drawn {
        let mut l = Lod::new(*resolution);
        for m in meshes {
            add_drawn(&mut l, m, &looks);
        }
        lods.push(l);
    }

    // Collision: the UCX_ meshes, or the drawn parts.
    let given = by_role(&scene, |r| r == Role::Collision);
    let mut parts: Vec<(Vec<[f32; 3]>, Vec<[u32; 3]>)> = Vec::new();
    let from = if given.is_empty() { &nearest } else { &given };
    for m in from {
        parts.extend(collision(m, !given.is_empty(), &mut warnings));
    }
    if given.is_empty() {
        warnings.push("The collision was made from the drawn meshes: closed convex parts, more of them where a piece is bent or hollow".into());
    }
    let solid = |resolution: f32, material: &str| solid_lod(resolution, &parts, material);
    let mut geometry = solid(mlod::LOD_GEOMETRY, "");
    geometry.set_property("autocenter", "0");
    geometry.add_mass(o.mass);

    // Roadway.
    let walked = walked_on(&scene, o.inside);
    let roadway = roadway_lod(&walked, &o.surface);
    let road_points = main_road(&walked, o.inside);
    if o.road && road_points.is_empty() {
        bail!("A road piece needs something to drive on: faces looking up, or a mesh named roadway");
    }

    // Memory.
    let mut memory = Lod::new(mlod::LOD_MEMORY);
    let mut points = scene.points.clone();
    let names = ["LB", "PB", "LE", "PE"];
    if o.road && !names.iter().all(|n| points.iter().any(|(p, _)| p.eq_ignore_ascii_case(n))) {
        points.retain(|(p, _)| !names.iter().any(|n| p.eq_ignore_ascii_case(n)));
        points.extend(names.iter().map(|n| n.to_string()).zip(ends(&road_points)));
        warnings.push("LB, PB, LE and PE were put at the ends of the roadway".into());
    }
    // All points first: a selection has a weight for each point there is.
    memory.add_points(&points.iter().map(|p| p.1).collect::<Vec<_>>(), 0);
    for (k, (name, _)) in points.iter().enumerate() {
        memory.add_selection(name, &[k as u32]);
    }

    let view = solid(mlod::LOD_VIEW, "");
    let fire = solid(mlod::LOD_FIRE, &format!("dz\\data\\data\\penetration\\{}.rvmat", o.penetration));
    for l in lods.iter_mut().chain([&mut geometry]) {
        if o.road {
            l.set_property("class", "road");
            l.set_property("map", &o.map);
            l.set_property("damage", "no");
        }
    }
    lods.push(geometry);
    if !memory.points.is_empty() {
        lods.push(memory);
    }
    if !roadway.faces.is_empty() {
        lods.push(roadway);
    }
    lods.push(view);
    lods.push(fire);
    for l in &mut lods {
        l.add_uv_set();
    }
    pictures.sort_by(|a, b| a.0.cmp(&b.0));
    pictures.dedup_by(|a, b| a.0 == b.0);
    Ok(Built { model: Model { lods }, pictures, materials, warnings })
}

impl Built {
    /// Writes the model, its pictures and materials under `root` (the work drive, or a folder
    /// standing for it) where their game paths say.
    pub fn write(&self, root: &Path, model: &str) -> Result<()> {
        let file = |game: &str| root.join(game.replace('\\', "/"));
        let put = |game: &str, bytes: &[u8]| -> Result<()> {
            let f = file(game);
            if let Some(parent) = f.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&f, bytes)?;
            Ok(())
        };
        put(model, &self.model.write())?;
        for (game, text) in &self.materials {
            put(game, text.as_bytes())?;
        }
        let encoded = crate::paa_write::encode_many(
            self.pictures
                .iter()
                .map(|(game, img)| {
                    let fmt = if game.ends_with("_co.paa") { crate::paa_write::Format::Dxt1 } else { crate::paa_write::Format::Dxt5 };
                    (img.rgba.clone(), img.width as usize, img.height as usize, fmt)
                })
                .collect(),
        );
        for ((game, _), bytes) in self.pictures.iter().zip(encoded) {
            put(game, &bytes)?;
        }
        Ok(())
    }
}

/// Closed convex parts of the mesh `m`: one for each piece of a collision mesh (`given`), or
/// for a drawn one as many as keep what is inside a bent or hollow piece free.
pub(super) fn collision(m: &Mesh, given: bool, warnings: &mut Vec<String>) -> Vec<(Vec<[f32; 3]>, Vec<[u32; 3]>)> {
    let mut parts = Vec::new();
    for piece in pieces(m) {
        if given {
            let pts: Vec<[f32; 3]> = piece.iter().map(|&i| m.positions[i as usize]).collect();
            match hull::solid(&pts) {
                Some(h) => parts.push(h),
                None => warnings.push(format!("{} has a part without collision", m.name)),
            }
            continue;
        }
        let set: std::collections::HashSet<u32> = piece.iter().copied().collect();
        let faces = m.triangles.iter().filter(|t| set.contains(&t.points[0])).map(|t| t.points.iter().map(|&k| m.positions[k as usize]).collect()).collect();
        let made = hull::parts(faces);
        if made.is_empty() {
            warnings.push(format!("{} has a part without collision", m.name));
        }
        if let Some(v) = closed_volume(m, &piece) {
            let hv: f64 = made.iter().map(|(p, t)| hull::volume(p, t)).sum();
            if hv > 1.0 && v < hv * 0.5 {
                warnings.push(format!("The collision of {} is much bigger than it: add UCX_ meshes for its parts", m.name));
            }
        }
        parts.extend(made);
    }
    parts
}

/// The roadway LOD of what is walked on, with the roadway texture `surface`.
pub(super) fn roadway_lod(walked: &[(Vec<[f32; 3]>, Vec<Triangle>)], surface: &str) -> Lod {
    let mut roadway = Lod::new(mlod::LOD_ROADWAY);
    let texture = format!("dz\\surfaces\\data\\roadway\\{surface}.paa");
    for (pts, tris) in walked {
        let tris: Vec<mlod::Triangle> = tris.iter().map(|t| mlod::Triangle { points: t.points, normals: t.normals, uv: t.points.map(|k| [pts[k as usize][0] / 10.0, pts[k as usize][2] / 10.0]) }).collect();
        roadway.add_mesh(pts, &tris, &texture, "");
    }
    roadway
}

/// Whether the road of a scene runs along x, so a road piece made of it has to be turned;
/// `inside` as `Options::inside`.
pub fn across(scene: &Scene, inside: bool) -> bool {
    let road = main_road(&walked_on(scene, inside), inside);
    bounds(road.iter()).is_some_and(|(lo, hi)| hi[0] - lo[0] > hi[2] - lo[2])
}

/// A LOD of closed convex parts, each as `hull::hull` gives it (going round outwards), with a
/// `ComponentNN` selection for each, all faces with `material`.
pub fn solid_lod(resolution: f32, parts: &[(Vec<[f32; 3]>, Vec<[u32; 3]>)], material: &str) -> Lod {
    let mut l = Lod::new(resolution);
    for (pts, tris) in parts {
        let tris: Vec<mlod::Triangle> = tris
            .iter()
            .map(|t| {
                let p = t.map(|k| pts[k as usize]);
                let out = super::unit(super::cross(super::sub(p[1], p[0]), super::sub(p[2], p[0])));
                // The hull goes round outwards; P3D models the other way.
                mlod::Triangle { points: [t[0], t[2], t[1]], normals: [out; 3], uv: [[0.0; 2]; 3] }
            })
            .collect();
        l.add_mesh(pts, &tris, "", material);
    }
    l.add_components();
    l
}

fn file_name(name: &str, k: u32) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let s = s.trim_matches('_').to_string();
    if s.is_empty() { format!("m{k}") } else { s }
}

fn bounds<'a>(points: impl Iterator<Item = &'a [f32; 3]>) -> Option<([f32; 3], [f32; 3])> {
    let mut any = false;
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in points {
        any = true;
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    any.then_some((lo, hi))
}

/// The faces of `m` drawn with their looks, one material after another.
fn add_drawn(l: &mut Lod, m: &Mesh, looks: &HashMap<u32, Look>) {
    let mut by_material: BTreeMap<u32, Vec<mlod::Triangle>> = BTreeMap::new();
    for t in &m.triangles {
        by_material.entry(t.material).or_default().push(mlod::Triangle { points: t.points, normals: t.normals, uv: t.uv });
    }
    for (k, tris) in by_material {
        // Each material on its own points, so the LOD keeps the order the game draws in.
        let (pts, tris) = compact(&m.positions, &tris);
        let look = &looks[&k];
        l.add_mesh(&pts, &tris, &look.texture, &look.material);
    }
}

/// Only the points the triangles use, numbered again.
fn compact(points: &[[f32; 3]], tris: &[mlod::Triangle]) -> (Vec<[f32; 3]>, Vec<mlod::Triangle>) {
    let mut index: HashMap<u32, u32> = HashMap::new();
    let mut out = Vec::new();
    let tris = tris
        .iter()
        .map(|t| {
            let mut t = *t;
            t.points = t.points.map(|p| {
                *index.entry(p).or_insert_with(|| {
                    out.push(points[p as usize]);
                    out.len() as u32 - 1
                })
            });
            t
        })
        .collect();
    (out, tris)
}

/// A simpler copy of `m`, no point of its surface moved more than about `tolerance`. Corners
/// with other texture coordinates stay apart, so the seams of the textures hold.
fn simplified(m: &Mesh, tolerance: f32) -> Mesh {
    let mut out = Mesh { name: m.name.clone(), ..Default::default() };
    let mut by_material: BTreeMap<u32, Vec<&Triangle>> = BTreeMap::new();
    for t in &m.triangles {
        by_material.entry(t.material).or_default().push(t);
    }
    for (material, tris) in by_material {
        // Corners by their point and texture coordinates.
        let mut corner: HashMap<(u32, [u32; 2]), u32> = HashMap::new();
        let mut pts: Vec<[f32; 3]> = Vec::new();
        let mut info: Vec<([f32; 3], [f32; 2])> = Vec::new();
        let welded: Vec<[u32; 3]> = tris
            .iter()
            .map(|t| {
                [0, 1, 2].map(|k| {
                    *corner.entry((t.points[k], t.uv[k].map(f32::to_bits))).or_insert_with(|| {
                        pts.push(m.positions[t.points[k] as usize]);
                        info.push((t.normals[k], t.uv[k]));
                        pts.len() as u32 - 1
                    })
                })
            })
            .collect();
        // `mesh_simplify` keeps the winding it is given.
        let kept = crate::mesh_simplify::collapse(&pts, &welded, tolerance);
        let base = out.positions.len() as u32;
        out.positions.extend(&pts);
        out.triangles.extend(kept.iter().map(|t| Triangle { points: t.map(|k| base + k), normals: t.map(|k| info[k as usize].0), uv: t.map(|k| info[k as usize].1), material }));
    }
    out
}

/// The separate pieces of a mesh: the points of each set of triangles joined by their points.
fn pieces(m: &Mesh) -> Vec<Vec<u32>> {
    // Points in the same place are one, as files often split them at seams.
    let mut same: HashMap<[u32; 3], u32> = HashMap::new();
    let id: Vec<u32> = m.positions.iter().enumerate().map(|(i, p)| *same.entry(p.map(f32::to_bits)).or_insert(i as u32)).collect();
    let mut root: Vec<u32> = (0..m.positions.len() as u32).collect();
    fn find(root: &mut [u32], mut i: u32) -> u32 {
        while root[i as usize] != i {
            root[i as usize] = root[root[i as usize] as usize];
            i = root[i as usize];
        }
        i
    }
    for t in &m.triangles {
        let a = find(&mut root, id[t.points[0] as usize]);
        for &p in &t.points[1..] {
            let b = find(&mut root, id[p as usize]);
            root[b as usize] = a;
        }
    }
    let mut groups: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut used = vec![false; m.positions.len()];
    for t in &m.triangles {
        for &p in &t.points {
            if !used[p as usize] {
                used[p as usize] = true;
                let r = find(&mut root, id[p as usize]);
                groups.entry(r).or_default().push(p);
            }
        }
    }
    groups.into_values().collect()
}

/// The volume of the piece of `m` with these points, when its surface is closed.
fn closed_volume(m: &Mesh, piece: &[u32]) -> Option<f64> {
    let set: std::collections::HashSet<u32> = piece.iter().copied().collect();
    let mut same: HashMap<[u32; 3], u32> = HashMap::new();
    let id = |p: u32, same: &mut HashMap<[u32; 3], u32>| *same.entry(m.positions[p as usize].map(f32::to_bits)).or_insert(p);
    let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
    let mut volume = 0.0;
    for t in m.triangles.iter().filter(|t| set.contains(&t.points[0])) {
        let ids = t.points.map(|p| id(p, &mut same));
        for k in 0..3 {
            let (a, b) = (ids[k], ids[(k + 1) % 3]);
            *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
        }
        let [a, b, c] = t.points.map(|p| m.positions[p as usize].map(f64::from));
        let cr = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
        volume += (a[0] * cr[0] + a[1] * cr[1] + a[2] * cr[2]) / 6.0;
    }
    edges.values().all(|&n| n == 0).then_some(volume.abs())
}

/// What is walked and driven on: the roadway meshes, or else the drawn faces of the nearest
/// LOD that look up. Their points and triangles, facing up.
///
/// A face with something drawn close over it is not walked on, unless the piece is `inside`
/// (a tube), whose road is under its roof however low that is.
pub(super) fn walked_on(scene: &Scene, inside: bool) -> Vec<(Vec<[f32; 3]>, Vec<Triangle>)> {
    let named: Vec<&Mesh> = scene.meshes.iter().filter(|m| role(&m.name) == Role::Roadway).collect();
    let up = |t: &Triangle| t.normals.iter().fold(0.0, |s, n| s + n[1]) / 3.0;
    if !named.is_empty() {
        return named
            .iter()
            .map(|m| {
                let tris = m.triangles.iter().map(|t| if up(t) < 0.0 { Triangle { points: [t.points[0], t.points[2], t.points[1]], normals: [[0.0, 1.0, 0.0]; 3], uv: t.uv, material: t.material } } else { Triangle { normals: [[0.0, 1.0, 0.0]; 3], ..*t } }).collect();
                compact_scene(&m.positions, tris)
            })
            .collect();
    }
    let drawn: Vec<&Mesh> = scene.meshes.iter().filter(|m| role(&m.name) == Role::Visual(0)).collect();
    let cover = Cover::of(&drawn);
    drawn
        .iter()
        .map(|m| {
            let tris: Vec<Triangle> = m.triangles.iter().filter(|t| up(t) > 0.8 && face_up(m, t) && (inside || !cover.over(m, t))).map(|t| Triangle { normals: [[0.0, 1.0, 0.0]; 3], ..*t }).collect();
            compact_scene(&m.positions, tris)
        })
        .filter(|(_, t)| !t.is_empty())
        .collect()
}

/// How close over a face something must be to keep it from being walked on, m.
const HEADROOM: f32 = 2.0;

/// The drawn triangles seen from above, binned on a grid, to find what lies over a face.
struct Cover {
    tris: Vec<[[f32; 3]; 3]>,
    lo: [f32; 2],
    cell: f32,
    size: [usize; 2],
    bins: HashMap<(usize, usize), Vec<u32>>,
}

impl Cover {
    fn of(meshes: &[&Mesh]) -> Cover {
        let tris: Vec<[[f32; 3]; 3]> = meshes.iter().flat_map(|m| m.triangles.iter().map(|t| t.points.map(|k| m.positions[k as usize]))).collect();
        let (lo, hi) = bounds(tris.iter().flatten()).unwrap_or(([0.0; 3], [1.0; 3]));
        let cell = ((hi[0] - lo[0]).max(hi[2] - lo[2]) / 256.0).max(0.25);
        let size = [((hi[0] - lo[0]) / cell) as usize + 1, ((hi[2] - lo[2]) / cell) as usize + 1];
        let mut c = Cover { tris, lo: [lo[0], lo[2]], cell, size, bins: HashMap::new() };
        for (k, t) in c.tris.iter().enumerate() {
            let (a, b) = (c.bin(t.iter().map(|p| p[0]).fold(f32::MAX, f32::min), t.iter().map(|p| p[2]).fold(f32::MAX, f32::min)), c.bin(t.iter().map(|p| p[0]).fold(f32::MIN, f32::max), t.iter().map(|p| p[2]).fold(f32::MIN, f32::max)));
            for i in a.0..=b.0 {
                for j in a.1..=b.1 {
                    c.bins.entry((i, j)).or_default().push(k as u32);
                }
            }
        }
        c
    }

    fn bin(&self, x: f32, z: f32) -> (usize, usize) {
        let f = |v: f32, lo: f32, n: usize| (((v - lo) / self.cell).max(0.0) as usize).min(n - 1);
        (f(x, self.lo[0], self.size[0]), f(z, self.lo[1], self.size[1]))
    }

    /// Something drawn lies a little over the middle of `t`.
    fn over(&self, m: &Mesh, t: &Triangle) -> bool {
        let p = t.points.map(|k| m.positions[k as usize]);
        let c = [0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
        let Some(list) = self.bins.get(&self.bin(c[0], c[2])) else { return false };
        list.iter().any(|&k| {
            let q = self.tris[k as usize];
            // Where the triangle is over the middle, seen from above.
            let d = (q[1][2] - q[2][2]) * (q[0][0] - q[2][0]) + (q[2][0] - q[1][0]) * (q[0][2] - q[2][2]);
            if d.abs() < 1e-9 {
                return false;
            }
            let a = ((q[1][2] - q[2][2]) * (c[0] - q[2][0]) + (q[2][0] - q[1][0]) * (c[2] - q[2][2])) / d;
            let b = ((q[2][2] - q[0][2]) * (c[0] - q[2][0]) + (q[0][0] - q[2][0]) * (c[2] - q[2][2])) / d;
            let g = 1.0 - a - b;
            if a < -1e-4 || b < -1e-4 || g < -1e-4 {
                return false;
            }
            let y = a * q[0][1] + b * q[1][1] + g * q[2][1];
            y > c[1] + 0.02 && y <= c[1] + HEADROOM
        })
    }
}

/// The points of the biggest joined piece of what is walked on: the road itself, not the tops
/// of its railings or kerbs.
pub(super) fn main_road(walked: &[(Vec<[f32; 3]>, Vec<Triangle>)], inside: bool) -> Vec<[f32; 3]> {
    let mut all: Vec<(f32, Vec<[f32; 3]>)> = Vec::new();
    for (pts, tris) in walked {
        let m = Mesh { name: String::new(), positions: pts.clone(), triangles: tris.clone() };
        for piece in pieces(&m) {
            let set: std::collections::HashSet<u32> = piece.iter().copied().collect();
            let area: f32 = tris
                .iter()
                .filter(|t| set.contains(&t.points[0]))
                .map(|t| {
                    let p = t.points.map(|k| pts[k as usize]);
                    let c = super::cross(super::sub(p[1], p[0]), super::sub(p[2], p[0]));
                    dot(c, c).sqrt() / 2.0
                })
                .sum();
            if area > 0.0 {
                all.push((area, piece.iter().map(|&k| pts[k as usize]).collect()));
            }
        }
    }
    let most = all.iter().map(|p| p.0).fold(0.0, f32::max);
    let low = |p: &Vec<[f32; 3]>| p.iter().map(|q| q[1]).sum::<f32>() / p.len().max(1) as f32;
    let best = if inside {
        // The lowest of those at least a quarter as big as the biggest.
        all.into_iter().filter(|p| p.0 >= most * 0.25).min_by(|a, b| low(&a.1).total_cmp(&low(&b.1)))
    } else {
        // The biggest, the first of equals.
        all.into_iter().fold(None, |best: Option<(f32, Vec<[f32; 3]>)>, p| if best.as_ref().is_none_or(|b| p.0 > b.0) { Some(p) } else { best })
    };
    best.map(|b| b.1).unwrap_or_default()
}

/// The face itself looks up, whatever its corners' normals say.
fn face_up(m: &Mesh, t: &Triangle) -> bool {
    let p = t.points.map(|k| m.positions[k as usize]);
    // Wound inwards, so a face looking up has its cross product pointing down.
    let n = super::cross(super::sub(p[1], p[0]), super::sub(p[2], p[0]));
    dot(super::unit(n), [0.0, -1.0, 0.0]) > 0.7
}

fn compact_scene(points: &[[f32; 3]], tris: Vec<Triangle>) -> (Vec<[f32; 3]>, Vec<Triangle>) {
    let mut index: HashMap<u32, u32> = HashMap::new();
    let mut out = Vec::new();
    let tris = tris
        .into_iter()
        .map(|mut t| {
            t.points = t.points.map(|p| {
                *index.entry(p).or_insert_with(|| {
                    out.push(points[p as usize]);
                    out.len() as u32 - 1
                })
            });
            t
        })
        .collect();
    (out, tris)
}

/// LB, PB, LE and PE: left and right of the roadway at its lowest and highest z, at its top.
pub(super) fn ends(points: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let (lo, hi) = bounds(points.iter()).unwrap_or(([0.0; 3], [0.0; 3]));
    let near = |z: f32| -> Vec<&[f32; 3]> {
        let span = ((hi[2] - lo[2]) * 0.02).max(0.25);
        points.iter().filter(|p| (p[2] - z).abs() <= span).collect()
    };
    let side = |z: f32| {
        let ps = near(z);
        let left = ps.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
        let right = ps.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
        let top = ps.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        ([left, top, z], [right, top, z])
    };
    let (lb, pb) = side(lo[2]);
    let (le, pe) = side(hi[2]);
    vec![lb, pb, le, pe]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::p3d_triangle;
    use super::*;

    /// A box in glTF space, as files have them: each side its own points.
    /// A box of a scene, by its corners in the file's space (glTF: z towards the viewer).
    pub(crate) fn cuboid(name: &str, lo: [f32; 3], hi: [f32; 3], material: u32) -> Mesh {
        let mut m = Mesh { name: name.into(), ..Default::default() };
        let c = |x: usize, y: usize, z: usize| [if x == 1 { hi[0] } else { lo[0] }, if y == 1 { hi[1] } else { lo[1] }, if z == 1 { hi[2] } else { lo[2] }];
        // Sides, anticlockwise seen from outside in a right-handed space.
        let sides: [([[usize; 3]; 4], [f32; 3]); 6] = [
            ([[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]], [0.0, 0.0, 1.0]),
            ([[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]], [0.0, 0.0, -1.0]),
            ([[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]], [0.0, 1.0, 0.0]),
            ([[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]], [0.0, -1.0, 0.0]),
            ([[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]], [1.0, 0.0, 0.0]),
            ([[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]], [-1.0, 0.0, 0.0]),
        ];
        for (corners, n) in sides {
            let base = m.positions.len() as u32;
            let pts = corners.map(|k| c(k[0], k[1], k[2]));
            for (a, b, cc) in [(0, 1, 2), (0, 2, 3)] {
                let t = p3d_triangle([base + a, base + b, base + cc], [pts[a as usize], pts[b as usize], pts[cc as usize]], Some([n; 3]), [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], material);
                m.triangles.push(t);
            }
            m.positions.extend(pts.map(super::super::to_p3d));
        }
        m
    }

    fn signed_volume(l: &Lod) -> f64 {
        l.faces
            .iter()
            .map(|f| {
                let p: Vec<[f64; 3]> = f.corners().iter().map(|v| l.points[v.point as usize].0.map(f64::from)).collect();
                let c = [p[1][1] * p[2][2] - p[1][2] * p[2][1], p[1][2] * p[2][0] - p[1][0] * p[2][2], p[1][0] * p[2][1] - p[1][1] * p[2][0]];
                (p[0][0] * c[0] + p[0][1] * c[1] + p[0][2] * c[2]) / 6.0
            })
            .sum()
    }

    #[test]
    fn a_bridge_piece_gets_every_lod_and_its_road_ends() {
        // A deck 6 m wide and 20 m long (along z in glTF, which is -z in P3D), 0.5 m thick at
        // 5 m, on two piers, with a collision box of its own for the deck.
        let mut scene = Scene { materials: vec![Material { name: "Stone Deck".into(), ..Default::default() }], ..Default::default() };
        scene.meshes.push(cuboid("deck", [-3.0, 4.5, 0.0], [3.0, 5.0, 20.0], 0));
        scene.meshes.push(cuboid("pier", [-1.0, 0.0, 9.0], [1.0, 4.5, 11.0], 0));
        scene.meshes.push(cuboid("UCX_deck", [-3.0, 4.5, 0.0], [3.0, 5.0, 20.0], NO_MATERIAL));
        // Railings standing on the deck: their tops look up too, but are not the road.
        scene.meshes.push(cuboid("rail_l", [-3.0, 5.0, 0.0], [-2.8, 6.0, 20.0], 0));
        scene.meshes.push(cuboid("rail_r", [2.8, 5.0, 0.0], [3.0, 6.0, 20.0], 0));
        let o = Options { folder: "kit\\stone".into(), name: "span".into(), road: true, ..Default::default() };
        let built = build(&scene, &o).unwrap();
        let back = Model::read(&built.model.write()).unwrap();
        assert_eq!(back, built.model);
        let m = &back;
        assert!(m.lod(1.0).is_some());
        let geometry = m.lod(mlod::LOD_GEOMETRY).unwrap();
        // One part, closed and wound as the game's models are, with its mass.
        assert_eq!(geometry.selection("Component01").len(), 8);
        assert!(geometry.selection("Component02").is_empty());
        assert!((signed_volume(geometry) + 6.0 * 0.5 * 20.0).abs() < 1e-3, "{}", signed_volume(geometry));
        assert!(geometry.tags.iter().any(|(n, _)| n == "#Mass#"));
        assert_eq!(m.property("autocenter").as_deref(), Some("0"));
        assert_eq!(m.property("class").as_deref(), Some("road"));
        // Drawn faces are wound the same way.
        let visual = m.lod(1.0).unwrap();
        assert!((signed_volume(visual) + 6.0 * 0.5 * 20.0 + 2.0 * 2.0 * 4.5 + 2.0 * 0.2 * 20.0).abs() < 1e-3);
        assert!(visual.faces.iter().all(|f| f.texture == "#(argb,8,8,3)color(1,1,1,1,CO)" && f.material == "kit\\stone\\span_stone_deck.rvmat"));
        assert!(m.lod(mlod::LOD_FIRE).unwrap().faces.iter().all(|f| f.material == "dz\\data\\data\\penetration\\concrete.rvmat"));
        // The roadway is the top of the deck and the railings (and of nothing under them, like
        // the pier), facing up.
        let road = m.lod(mlod::LOD_ROADWAY).unwrap();
        assert_eq!(road.faces.len(), 6);
        assert!(road.points.iter().all(|p| (p.0[1] - 5.0).abs() < 1e-5 || (p.0[1] - 6.0).abs() < 1e-5));
        assert!(road.faces.iter().all(|f| f.texture == "dz\\surfaces\\data\\roadway\\concrete_ext.paa"));
        // The road runs from z -20 to 0 in P3D; left is -x.
        let memory = m.lod(mlod::LOD_MEMORY).unwrap();
        let centres = memory.selection_centres();
        assert_eq!(centres.len(), 4);
        let at = |n: &str| centres.iter().find(|c| c.0 == n).unwrap().1;
        assert_eq!(at("LB"), [-3.0, 5.0, -20.0]);
        assert_eq!(at("PB"), [3.0, 5.0, -20.0]);
        assert_eq!(at("LE"), [-3.0, 5.0, 0.0]);
        assert_eq!(at("PE"), [3.0, 5.0, 0.0]);
        assert_eq!(built.materials.len(), 1);
    }

    #[test]
    fn without_collision_each_piece_gets_its_own_part() {
        let mut scene = Scene::default();
        scene.meshes.push(cuboid("a", [0.0; 3], [1.0; 3], NO_MATERIAL));
        scene.meshes.push(cuboid("b", [5.0, 0.0, 0.0], [6.0, 2.0, 1.0], NO_MATERIAL));
        scene.points.push(("light".into(), [1.0, 2.0, 3.0]));
        let built = build(&scene, &Options::default()).unwrap();
        let geometry = built.model.lod(mlod::LOD_GEOMETRY).unwrap();
        assert_eq!(geometry.selection("Component02").len(), 8);
        assert!(built.model.lod(mlod::LOD_MEMORY).unwrap().selection("light") == vec![0]);
        assert!(built.model.property("class").is_none());
        assert!(built.warnings.iter().any(|w| w.contains("made from the drawn meshes")));
    }

    #[test]
    fn a_road_piece_made_across_is_turned_along() {
        let mut scene = Scene::default();
        scene.meshes.push(cuboid("deck", [0.0, 0.0, 0.0], [20.0, 0.5, 6.0], NO_MATERIAL));
        let built = build(&scene, &Options { road: true, ..Default::default() }).unwrap();
        let road = built.model.lod(mlod::LOD_ROADWAY).unwrap();
        let (lo, hi) = road.bounds().unwrap();
        assert!((hi[2] - lo[2] - 20.0).abs() < 1e-4 && (hi[0] - lo[0] - 6.0).abs() < 1e-4, "{lo:?} {hi:?}");
        // Turning keeps the faces wound inwards.
        assert!(signed_volume(built.model.lod(1.0).unwrap()) < 0.0);
    }

    #[test]
    fn far_lods_are_lighter_and_keep_their_texture_coordinates() {
        // A wavy sheet of many triangles, nearly flat.
        let mut m = Mesh { name: "sheet".into(), ..Default::default() };
        let n = 40;
        for j in 0..=n {
            for i in 0..=n {
                m.positions.push([i as f32, ((i + j) as f32 * 0.3).sin() * 0.001, j as f32]);
            }
        }
        for j in 0..n {
            for i in 0..n {
                let k = |i: u32, j: u32| j * (n + 1) + i;
                let (i, j) = (i as u32, j as u32);
                for t in [[k(i, j), k(i + 1, j), k(i + 1, j + 1)], [k(i, j), k(i + 1, j + 1), k(i, j + 1)]] {
                    m.triangles.push(Triangle { points: t, normals: [[0.0, 1.0, 0.0]; 3], uv: t.map(|p| { let q = m.positions[p as usize]; [q[0] / 40.0, q[2] / 40.0] }), material: NO_MATERIAL });
                }
            }
        }
        let scene = Scene { meshes: vec![m], ..Default::default() };
        let built = build(&scene, &Options::default()).unwrap();
        let near = built.model.lod(1.0).unwrap().faces.len();
        let far = built.model.lod(2.0).unwrap().faces.len();
        assert!(far * 4 < near, "{near} {far}");
        let l = built.model.lod(2.0).unwrap();
        for f in &l.faces {
            for v in f.corners() {
                let p = l.points[v.point as usize].0;
                assert!((v.uv[0] - p[0] / 40.0).abs() < 1e-5 && (v.uv[1] - p[2] / 40.0).abs() < 1e-5);
            }
        }
    }
}
