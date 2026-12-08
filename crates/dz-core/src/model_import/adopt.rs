//! A P3D model as Object Builder saves it (MLOD) made ready to be a part of a kit, as
//! [`p3d::build`] makes one from another program's file. What the model has is kept: its LODs,
//! its collision, its roadway and its memory points. What it lacks is made the same way as for
//! FBX: collision from the nearest LOD, roadway from the faces looking up, the road ends LB,
//! PB, LE and PE from the roadway, and the named properties of a road piece.
//!
//! Its textures and materials stay where they are when they are the game's (`dz\...`) or made
//! of colours (`#(argb...)`). Other ones are read from the work drive and taken along under the
//! kit's folder, so the kit has all it needs in any map. A binarised model (ODOL) cannot be
//! taken: it is not read back into faces and selections.

use super::p3d::{self, Built, Options};
use super::{Mesh, Scene, Triangle, NO_MATERIAL};
use crate::road_net::junction::Image;
use anyhow::{bail, Result};
use forest_core::mlod::{self, Lod, Model};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Reads a P3D model file in the MLOD form.
pub fn read(bytes: &[u8]) -> Result<Model> {
    if bytes.starts_with(b"ODOL") {
        bail!("The model is binarised (ODOL): give the P3D as Object Builder saves it (MLOD)");
    }
    Model::read(bytes).map_err(anyhow::Error::msg)
}

/// Makes the points of every LOD `f` times as big, for a model not made in metres.
pub fn scale(m: &mut Model, f: f32) {
    for lod in &mut m.lods {
        lod.points.iter_mut().for_each(|p| p.0 = p.0.map(|v| v * f));
    }
}

/// Whether the file is a P3D model as Object Builder saves it (MLOD), by its first bytes.
pub fn is_mlod(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"MLOD"
}

/// Whether the road of a model runs along x, so it has to be turned: by its road ends when it
/// has them, or else by what is walked on; `inside` as `Options::inside`.
pub fn across(m: &Model, inside: bool) -> bool {
    if let Some(c) = m.lod(mlod::LOD_MEMORY).map(|l| l.selection_centres()) {
        let get = |n: &str| c.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|p| p.1);
        if let (Some(lb), Some(le)) = (get("LB"), get("LE")) {
            return (le[0] - lb[0]).abs() > (le[2] - lb[2]).abs();
        }
    }
    let road = p3d::main_road(&walked(m, inside), inside);
    let (lo, hi) = road.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), q| ([0, 1, 2].map(|k| lo[k].min(q[k])), [0, 1, 2].map(|k| hi[k].max(q[k]))));
    !road.is_empty() && hi[0] - lo[0] > hi[2] - lo[2]
}

/// The model `model` as a part made with the options `o`; its files are read from the work drive
/// `root`.
pub fn adopt(mut model: Model, o: &Options, root: Option<&Path>) -> Result<Built> {
    let mut warnings = Vec::new();
    if model.visual().is_none() {
        bail!("The model has nothing to draw: no resolution LOD with faces");
    }
    if o.turn.unwrap_or(o.road && across(&model, o.inside)) {
        turn_quarter(&mut model);
        warnings.push("The model was turned a quarter so its road runs along z".into());
    }
    let has = |m: &Model, r: f32| m.lods.iter().any(|l| (l.resolution / r - 1.0).abs() < 0.01);

    // Collision.
    if !has(&model, mlod::LOD_GEOMETRY) {
        let nearest = model.visual().cloned().unwrap_or_default();
        let parts = p3d::collision(&mesh_of(&nearest, "model"), false, &mut warnings);
        let mut g = p3d::solid_lod(mlod::LOD_GEOMETRY, &parts, "");
        g.set_property("autocenter", "0");
        g.add_mass(o.mass);
        g.add_uv_set();
        model.lods.push(g);
        warnings.push("The model has no geometry LOD: its collision was made from the nearest LOD".into());
    } else if let Some(g) = model.lods.iter_mut().find(|l| (l.resolution / mlod::LOD_GEOMETRY - 1.0).abs() < 0.01) {
        if !g.selections().any(|(n, _)| n.to_ascii_lowercase().starts_with("component")) {
            g.add_components();
            warnings.push("The geometry LOD had no components: each closed part became one".into());
        }
        if g.property("autocenter").is_none() {
            g.set_property("autocenter", "0");
        }
        if !g.tags.iter().any(|(n, _)| n == "#Mass#") {
            g.add_mass(o.mass);
        }
    }
    for (resolution, material) in [(mlod::LOD_VIEW, String::new()), (mlod::LOD_FIRE, format!("dz\\data\\data\\penetration\\{}.rvmat", o.penetration))] {
        if has(&model, resolution) {
            continue;
        }
        let Some(mut l) = model.lods.iter().find(|l| (l.resolution / mlod::LOD_GEOMETRY - 1.0).abs() < 0.01).cloned() else { continue };
        l.resolution = resolution;
        l.tags.retain(|(n, _)| n != "#Property#" && n != "#Mass#");
        for f in &mut l.faces {
            f.material = material.clone();
        }
        model.lods.push(l);
    }

    // What is driven on, and where the road begins and ends.
    if o.road {
        let walked = walked(&model, o.inside);
        let road = p3d::main_road(&walked, o.inside);
        if road.is_empty() {
            bail!("A road piece needs something to drive on: a roadway LOD or faces looking up");
        }
        if !has(&model, mlod::LOD_ROADWAY) {
            let mut r = p3d::roadway_lod(&walked, &o.surface);
            r.add_uv_set();
            model.lods.push(r);
            warnings.push("The model has no roadway LOD: it was made from the faces looking up".into());
        }
        let names = ["LB", "PB", "LE", "PE"];
        let known = model.lod(mlod::LOD_MEMORY).map(|l| l.selection_centres().iter().map(|(n, _)| n.to_ascii_uppercase()).collect::<Vec<_>>()).unwrap_or_default();
        if !names.iter().all(|n| known.iter().any(|k| k == n)) {
            if !has(&model, mlod::LOD_MEMORY) {
                model.lods.push(Lod::new(mlod::LOD_MEMORY));
            }
            if let Some(memory) = model.lods.iter_mut().find(|l| (l.resolution / mlod::LOD_MEMORY - 1.0).abs() < 0.01) {
                let base = memory.points.len() as u32;
                add_points(memory, &p3d::ends(&road));
                for (k, n) in names.iter().enumerate() {
                    memory.tags.retain(|(t, _)| !t.eq_ignore_ascii_case(n));
                    memory.add_selection(n, &[base + k as u32]);
                }
            }
            warnings.push("LB, PB, LE and PE were put at the ends of the roadway".into());
        }
        for l in model.lods.iter_mut().filter(|l| l.is_visual() || (l.resolution / mlod::LOD_GEOMETRY - 1.0).abs() < 0.01) {
            for (name, value) in [("class", "road"), ("map", o.map.as_str()), ("damage", "no")] {
                if l.property(name).is_none() {
                    l.set_property(name, value);
                }
            }
        }
    }

    // Its own textures and materials, taken along.
    let mut files = Files { root, folder: &o.folder, name: &o.name, done: HashMap::new(), pictures: Vec::new(), materials: Vec::new(), warnings: Vec::new() };
    for l in &mut model.lods {
        for f in &mut l.faces {
            for path in [&mut f.texture, &mut f.material] {
                if let Some(new) = files.take(path) {
                    *path = new;
                }
            }
        }
    }
    warnings.extend(files.warnings);
    Ok(Built { model, pictures: files.pictures, materials: files.materials, warnings })
}

/// The model turned a quarter about y, as `Scene::turn_quarter` turns a scene.
fn turn_quarter(m: &mut Model) {
    let turn = |p: [f32; 3]| [-p[2], p[1], p[0]];
    for l in &mut m.lods {
        l.points.iter_mut().for_each(|p| p.0 = turn(p.0));
        l.normals.iter_mut().for_each(|n| *n = turn(*n));
    }
}

/// What is walked on: the roadway LOD, or else the faces of the nearest LOD that look up.
fn walked(m: &Model, inside: bool) -> Vec<(Vec<[f32; 3]>, Vec<Triangle>)> {
    let mesh = match m.lod(mlod::LOD_ROADWAY).filter(|l| !l.faces.is_empty()) {
        Some(r) => mesh_of(r, "roadway"),
        None => mesh_of(m.visual().unwrap_or(&Lod::default()), "model"),
    };
    p3d::walked_on(&Scene { meshes: vec![mesh], ..Default::default() }, inside)
}

/// The faces of a LOD as a mesh of triangles, with the normals their winding gives.
fn mesh_of(l: &Lod, name: &str) -> Mesh {
    let positions: Vec<[f32; 3]> = l.points.iter().map(|p| p.0).collect();
    let mut triangles = Vec::new();
    for f in &l.faces {
        let c = f.corners();
        for t in [[0, 1, 2], [0, 2, 3]].iter().take(c.len() - 2) {
            let points = t.map(|k| c[k].point);
            let p = points.map(|k| positions.get(k as usize).copied().unwrap_or_default());
            let n = super::cross(super::sub(p[1], p[0]), super::sub(p[2], p[0]));
            if super::dot(n, n) < 1e-12 {
                continue;
            }
            // Wound inwards, so the normal out is the other way.
            let out = super::unit(n).map(|c| -c);
            triangles.push(Triangle { points, normals: [out; 3], uv: t.map(|k| c[k].uv), material: NO_MATERIAL });
        }
    }
    Mesh { name: name.into(), positions, triangles }
}

/// Adds points to a LOD with selections: each selection gets no weight on them.
fn add_points(l: &mut Lod, points: &[[f32; 3]]) {
    let (old, faces) = (l.points.len(), l.faces.len());
    for (_, data) in l.tags.iter_mut().filter(|(n, d)| !n.starts_with('#') && d.len() == old + faces) {
        data.splice(old..old, std::iter::repeat_n(0u8, points.len()));
    }
    l.add_points(points, 0);
}

/// The model's own files, read from the work drive and named under the kit's folder.
struct Files<'a> {
    root: Option<&'a Path>,
    folder: &'a str,
    name: &'a str,
    /// Paths already seen, by their lowercase form, and what they became.
    done: HashMap<String, Option<String>>,
    pictures: Vec<(String, Arc<Image>)>,
    materials: Vec<(String, String)>,
    warnings: Vec<String>,
}

impl Files<'_> {
    /// The path `path` takes in the kit, when it is one of the model's own files.
    fn take(&mut self, path: &str) -> Option<String> {
        let clean = path.trim().trim_start_matches(['\\', '/']).replace('/', "\\");
        let low = clean.to_ascii_lowercase();
        if clean.is_empty() || clean.starts_with('#') || low.starts_with("dz\\") {
            return None;
        }
        if let Some(known) = self.done.get(&low) {
            return known.clone();
        }
        self.done.insert(low.clone(), None);
        let made = self.read(&clean, &low);
        if made.is_none() {
            self.warnings.push(format!("{clean} was not found on the work drive: the game needs it in the map or in a mod the map needs"));
        }
        self.done.insert(low, made.clone());
        made
    }

    fn read(&mut self, clean: &str, low: &str) -> Option<String> {
        let file = self.root?.join(clean);
        let bytes = std::fs::read(&file).ok()?;
        let base = low.rsplit('\\').next().unwrap_or(low);
        let (stem, ext) = base.rsplit_once('.').unwrap_or((base, ""));
        match ext {
            "rvmat" => {
                let text = self.materials_of(&String::from_utf8_lossy(&bytes));
                let new = format!("{}\\{}_{base}", self.folder, self.name);
                self.materials.push((new.clone(), text));
                Some(new)
            }
            "paa" | "pac" => {
                let t = forest_core::paa::decode(&bytes, 4096).ok()?;
                Some(self.picture(stem, Image { width: t.width, height: t.height, rgba: t.rgba }))
            }
            "png" | "tga" | "jpg" | "jpeg" => {
                let i = image::load_from_memory(&bytes).ok()?.to_rgba8();
                Some(self.picture(stem, Image { width: i.width(), height: i.height(), rgba: i.into_raw() }))
            }
            _ => None,
        }
    }

    fn picture(&mut self, stem: &str, image: Image) -> String {
        let new = format!("{}\\{}_{stem}.paa", self.folder, self.name);
        self.pictures.push((new.clone(), Arc::new(image)));
        new
    }

    /// The text of a material with the pictures it names taken along too.
    fn materials_of(&mut self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(a) = rest.find('"') {
            out.push_str(&rest[..=a]);
            rest = &rest[a + 1..];
            let Some(b) = rest.find('"') else { break };
            let inner = &rest[..b];
            let low = inner.to_ascii_lowercase();
            let new = if [".paa", ".pac", ".tga", ".png"].iter().any(|e| low.ends_with(e)) { self.take(inner) } else { None };
            out.push_str(new.as_deref().unwrap_or(inner));
            out.push('"');
            rest = &rest[b + 1..];
        }
        out.push_str(rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_import::p3d::tests::cuboid;
    use crate::road_net::kit::{Kit, Settings, Source};

    /// A deck 10 m long running along x as Object Builder might have it: only its drawn LOD,
    /// with textures and a material of its own mod.
    fn deck() -> Model {
        let mut s = Scene::default();
        s.meshes.push(cuboid("deck", [0.0, 3.6, -3.0], [10.0, 4.0, 3.0], NO_MATERIAL));
        let built = p3d::build(&s, &Options { turn: Some(false), ..Default::default() }).unwrap();
        let mut visual = built.model.lods[0].clone();
        for f in &mut visual.faces {
            f.texture = "\\mymod\\data\\deck_co.png".into();
            f.material = "mymod\\data\\deck.rvmat".into();
        }
        Model { lods: vec![visual] }
    }

    #[test]
    fn a_p3d_keeps_what_it_has_and_gets_what_a_part_needs() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("mymod").join("data");
        std::fs::create_dir_all(&data).unwrap();
        image::RgbaImage::from_pixel(8, 8, image::Rgba([120, 110, 100, 255])).save(data.join("deck_co.png")).unwrap();
        image::RgbaImage::from_pixel(8, 8, image::Rgba([128, 128, 255, 255])).save(data.join("deck_nohq.png")).unwrap();
        let rvmat = "class Stage1 { texture=\"mymod\\data\\deck_nohq.png\"; };\nclass Stage2 { texture=\"dz\\data\\data\\detail_mco.paa\"; };\nclass Stage3 { texture=\"mymod\\data\\gone_smdi.paa\"; };\nclass Stage4 { texture=\"#(argb,8,8,3)color(1,1,1,1,AS)\"; };\n";
        std::fs::write(data.join("deck.rvmat"), rvmat).unwrap();
        // Saved and read back as a file.
        let model = read(&deck().write()).unwrap();
        assert!(read(b"ODOL\x07\0\0\0").is_err());

        let parts = [("span".to_string(), "deck.p3d".to_string(), Source::Mlod(model))];
        let kit = Kit::from_parts("P3D bridge", "bridge", &parts, &Settings::default(), Some(root.path())).unwrap();
        let span = &kit.parts["span"];
        // Turned so its road runs along z, 10 m long and 6 m wide, 4 m up.
        assert!(kit.manifest.warnings.iter().any(|w| w.contains("turned a quarter")), "{:?}", kit.manifest.warnings);
        assert_eq!(kit.manifest.level, 4.0);
        assert!((kit.manifest.half - 3.0).abs() < 0.01, "{}", kit.manifest.half);
        let c = span.lod(mlod::LOD_MEMORY).unwrap().selection_centres();
        let z = |n: &str| c.iter().find(|(k, _)| *k == n).unwrap().1[2];
        assert!((z("LE") - z("LB") - 10.0).abs() < 0.01);
        // What it lacked is made.
        let g = span.lod(mlod::LOD_GEOMETRY).unwrap();
        assert!(g.selections().any(|(n, _)| n.starts_with("Component")));
        assert_eq!(g.property("autocenter").as_deref(), Some("0"));
        assert_eq!(g.property("class").as_deref(), Some("road"));
        for r in [mlod::LOD_VIEW, mlod::LOD_FIRE, mlod::LOD_ROADWAY] {
            assert!(span.lod(r).is_some_and(|l| !l.faces.is_empty()), "{r}");
        }
        // Its own files are taken along; the game's stay where they are.
        let face = &span.lod(1.0).unwrap().faces[0];
        assert_eq!(face.texture, "kit\\span_deck_co.paa");
        assert_eq!(face.material, "kit\\span_deck.rvmat");
        let names: Vec<&str> = kit.pictures.iter().map(|p| p.0.as_str()).collect();
        assert!(names.contains(&"kit\\span_deck_co.paa") && names.contains(&"kit\\span_deck_nohq.paa"), "{names:?}");
        let text = &kit.materials.iter().find(|m| m.0 == "kit\\span_deck.rvmat").unwrap().1;
        assert!(text.contains("\"kit\\span_deck_nohq.paa\"") && text.contains("\"dz\\data\\data\\detail_mco.paa\"") && text.contains("#(argb"), "{text}");
        assert!(kit.manifest.warnings.iter().any(|w| w.contains("gone_smdi.paa")), "{:?}", kit.manifest.warnings);
        // Laid as a bridge like any other kit.
        assert!(Kit::from_bytes(&kit.to_bytes(), 1024).is_ok());
        assert!(!crate::road_net::kit::sample(false, "", Some(Arc::new(kit))).is_empty());
    }
}
