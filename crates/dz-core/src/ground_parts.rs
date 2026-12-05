//! The ground round terrain holes as a 3D model: written out as a Wavefront OBJ to make a cave
//! or the mouth of a tunnel in Blender, and the model made from it put back where the ground
//! came from.
//!
//! How the pieces fit:
//! * The game draws each cell of the terrain as two triangles, split from its south-east to its
//!   north-west corner (as `Heightmap::sample` and the ground round tunnels have them). The OBJ
//!   splits the cells the same way, with the vertices of the heightmap, so the edge of a hole in
//!   it is the edge the game leaves in the terrain.
//! * The OBJ counts from a point of the map, its origin, kept in the project. An object stands at
//!   the origin of its model (the export adds the centre the binariser moves it to, see
//!   `export::object_matrix`), so a model made round the origin of the OBJ goes back to the same
//!   place unturned, at that height above sea level.
//! * OBJ files are Y up. Blender reads them with -Z forward and Y up, so the ground is written as
//!   (east, up, -north): in Blender X is east, Y north and Z up, which the P3D exporters of
//!   Blender turn into the game's east, up and north.
//! * The ground cut out has no faces over the holes. The edges round each hole are written once
//!   more as lines (`hole_edge`), so the model's edge can be snapped to them.
use crate::objects::{Obj, FLAG_ABSOLUTE, FLAG_UNDERGROUND};
use crate::world::World;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Ground written out for a model, and the model made from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroundPart {
    pub name: String,
    /// The point of the map the OBJ counts from: east, height (as the editor's terrain) and north.
    pub origin: [f64; 3],
    /// The first and the last vertex of the heightmap the ground was cut from, column and row.
    pub area: [[u32; 2]; 2],
    /// The folder the files went into.
    #[serde(default)]
    pub folder: PathBuf,
    /// The finished model, as a path on the work drive.
    #[serde(default)]
    pub model: String,
}

impl GroundPart {
    /// The ground round the hole cells `cells` and `margin` metres beyond them, named `name`.
    pub fn round(w: &World, cells: &[[u32; 2]], margin: f32, name: &str) -> Option<GroundPart> {
        let h = &w.height;
        if cells.is_empty() || h.cols < 2 || h.rows < 2 {
            return None;
        }
        let pad = (margin.max(0.0) / h.cell).ceil() as i64;
        let (mut lo, mut hi) = ([i64::MAX; 2], [i64::MIN; 2]);
        for c in cells {
            for k in 0..2 {
                lo[k] = lo[k].min(c[k] as i64);
                // The far corner of the cell.
                hi[k] = hi[k].max(c[k] as i64 + 1);
            }
        }
        let last = [h.cols as i64 - 1, h.rows as i64 - 1];
        let area = [[0, 1].map(|k| (lo[k] - pad).clamp(0, last[k]) as u32), [0, 1].map(|k| (hi[k] + pad).clamp(0, last[k]) as u32)];
        let mid = [0, 1].map(|k| (area[0][k] + area[1][k]) / 2);
        let height = h.at(mid[0] as usize, mid[1] as usize) as f64;
        let cell = h.cell as f64;
        Some(GroundPart { name: name.to_string(), origin: [mid[0] as f64 * cell, (height * 100.0).round() / 100.0, mid[1] as f64 * cell], area, folder: PathBuf::new(), model: String::new() })
    }

    /// The object of `model` that puts the finished model in its place.
    pub fn object(&self, model: u32) -> Obj {
        Obj { x: self.origin[0] as f32, z: self.origin[2] as f32, elevation: self.origin[1] as f32, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: FLAG_ABSOLUTE | FLAG_UNDERGROUND }
    }

    /// Whether `o` is the finished model standing in its place.
    pub fn is_in_place(&self, o: &Obj) -> bool {
        let p = self.object(o.model);
        (o.x - p.x).abs() < 0.01 && (o.z - p.z).abs() < 0.01 && (o.elevation - p.elevation).abs() < 0.01 && o.flags & FLAG_ABSOLUTE != 0 && o.yaw == 0.0 && o.pitch == 0.0 && o.roll == 0.0 && o.scale == 1.0
    }

    /// The map's metres the ground covers, from the south-west corner to the north-east one.
    pub fn bounds(&self, cell: f32) -> ([f64; 2], [f64; 2]) {
        let c = cell as f64;
        ([self.area[0][0] as f64 * c, self.area[0][1] as f64 * c], [self.area[1][0] as f64 * c, self.area[1][1] as f64 * c])
    }

    fn file(&self, ending: &str) -> PathBuf {
        self.folder.join(format!("{}{ending}", file_stem(&self.name)))
    }

    /// Writes the OBJ, its material and the picture of the ground (PNG for Blender and
    /// `_co.paa` for the game) into `folder`. Returns the files.
    pub fn write(&self, w: &World, root: Option<&Path>) -> Result<Vec<PathBuf>> {
        std::fs::create_dir_all(&self.folder).with_context(|| format!("{}", self.folder.display()))?;
        let stem = file_stem(&self.name);
        let (lo, hi) = self.bounds(w.height.cell);
        let picture = crate::road_net::structure::ground_picture(w, root, lo, hi);
        let png = self.file("_co.png");
        image::RgbaImage::from_raw(picture.width, picture.height, picture.rgba.clone()).context("picture")?.save(&png).with_context(|| format!("{}", png.display()))?;
        let paa = self.file("_co.paa");
        crate::fsutil::atomic_write(&paa, &crate::paa_write::encode(&picture.rgba, picture.width as usize, picture.height as usize, crate::paa_write::Format::Dxt1))?;
        let mtl = self.file(".mtl");
        crate::fsutil::atomic_write(&mtl, format!("# DZ World Editor\nnewmtl ground\nKa 1 1 1\nKd 1 1 1\nKs 0 0 0\nillum 1\nmap_Kd {stem}_co.png\n").as_bytes())?;
        let obj = self.file(".obj");
        crate::fsutil::atomic_write(&obj, obj_text(w, self, &format!("{stem}.mtl")).as_bytes())?;
        Ok(vec![obj, mtl, png, paa])
    }
}

/// A file name made of `name`: letters, digits, `-` and `_`.
pub fn file_stem(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.trim_matches('_').is_empty() { "ground".into() } else { s }
}

/// The OBJ of the ground of `part`, which takes its material from `mtl`.
pub fn obj_text(w: &World, part: &GroundPart, mtl: &str) -> String {
    let h = &w.height;
    let cell = h.cell as f64;
    let [[x0, z0], [x1, z1]] = part.area;
    let holes: BTreeSet<[u32; 2]> = w.holes.iter().chain(&w.tunnel_holes).copied().filter(|c| c[0] >= x0 && c[0] < x1 && c[1] >= z0 && c[1] < z1).collect();
    let (lo, hi) = part.bounds(h.cell);
    let size = [hi[0] - lo[0], hi[1] - lo[1]];
    let mut faces: Vec<[[u32; 2]; 3]> = Vec::new();
    for j in z0..z1 {
        for i in x0..x1 {
            if holes.contains(&[i, j]) {
                continue;
            }
            // The two triangles as the game draws them, counter-clockwise seen from above.
            faces.push([[i, j], [i + 1, j], [i, j + 1]]);
            faces.push([[i + 1, j + 1], [i, j + 1], [i + 1, j]]);
        }
    }
    // The sides of hole cells that border the ground, as lines.
    let mut edges: Vec<[[u32; 2]; 2]> = Vec::new();
    for &[i, j] in &holes {
        let ground = |di: i64, dj: i64| {
            let (a, b) = (i as i64 + di, j as i64 + dj);
            a >= x0 as i64 && b >= z0 as i64 && a < x1 as i64 && b < z1 as i64 && !holes.contains(&[a as u32, b as u32])
        };
        if ground(0, -1) {
            edges.push([[i, j], [i + 1, j]]);
        }
        if ground(1, 0) {
            edges.push([[i + 1, j], [i + 1, j + 1]]);
        }
        if ground(0, 1) {
            edges.push([[i + 1, j + 1], [i, j + 1]]);
        }
        if ground(-1, 0) {
            edges.push([[i, j + 1], [i, j]]);
        }
    }
    // Only the vertices something uses, numbered in the order they are first used.
    let mut index: HashMap<[u32; 2], usize> = HashMap::new();
    let mut order: Vec<[u32; 2]> = Vec::new();
    for v in faces.iter().flatten().chain(edges.iter().flatten()) {
        index.entry(*v).or_insert_with(|| {
            order.push(*v);
            order.len()
        });
    }
    let o = part.origin;
    let mut out = String::with_capacity(order.len() * 64 + faces.len() * 32);
    let _ = writeln!(out, "# DZ World Editor: ground of {} round its terrain holes", w.meta.map_id);
    let _ = writeln!(out, "# Origin on the map: east {:.3}, height {:.3}, north {:.3} (axes: east, up, -north)", o[0], o[1], o[2]);
    let _ = writeln!(out, "# Put the finished model back from the Holes tool of the editor.");
    let _ = writeln!(out, "mtllib {mtl}");
    for [i, j] in &order {
        let y = h.at(*i as usize, *j as usize) as f64;
        let _ = writeln!(out, "v {:.4} {:.4} {:.4}", *i as f64 * cell - o[0], y - o[1], -(*j as f64 * cell - o[2]));
    }
    for [i, j] in &order {
        let _ = writeln!(out, "vt {:.6} {:.6}", (*i as f64 * cell - lo[0]) / size[0], (*j as f64 * cell - lo[1]) / size[1]);
    }
    let _ = writeln!(out, "o ground\nusemtl ground\ns 1");
    for f in &faces {
        let [a, b, c] = f.map(|v| index[&v]);
        let _ = writeln!(out, "f {a}/{a} {b}/{b} {c}/{c}");
    }
    if !edges.is_empty() {
        let _ = writeln!(out, "o hole_edge");
        for e in &edges {
            let _ = writeln!(out, "l {} {}", index[&e[0]], index[&e[1]]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut w = World::new(crate::world::WorldMeta::new("Test", 64, 2.0), 0.0);
        for j in 0..w.height.rows {
            for i in 0..w.height.cols {
                w.height.set(i, j, 100.0 + i as f32 * 0.5 + j as f32 * 0.25);
            }
        }
        w.holes.extend([[20, 30], [21, 30], [20, 31]]);
        w
    }

    /// The numbers of the lines of `text` starting with `tag`.
    fn rows(text: &str, tag: &str) -> Vec<Vec<f64>> {
        text.lines().filter_map(|l| l.strip_prefix(tag)).map(|l| l.split_whitespace().map(|v| v.split('/').next().unwrap().parse().unwrap()).collect()).collect()
    }

    #[test]
    fn the_ground_goes_round_the_holes_and_meets_the_terrain_where_the_game_draws_it() {
        let w = world();
        let cells: Vec<[u32; 2]> = w.holes.iter().copied().collect();
        let part = GroundPart::round(&w, &cells, 4.0, "Cave 1").unwrap();
        // Two cells of ground round cells 20..=21 and 30..=31, and the origin on a vertex.
        assert_eq!(part.area, [[18, 28], [24, 34]]);
        assert_eq!(part.origin, [42.0, 100.0 + 21.0 * 0.5 + 31.0 * 0.25, 62.0]);
        let text = obj_text(&w, &part, "cave_1.mtl");
        let v = rows(&text, "v ");
        let f = rows(&text, "f ");
        // 36 cells, three of them holes, two triangles each.
        assert_eq!(f.len(), (36 - 3) * 2);
        // Every vertex is a vertex of the heightmap, counted from the origin, north as -z.
        for p in &v {
            let (x, z) = (p[0] + part.origin[0], -p[2] + part.origin[2]);
            assert!((x / 2.0).fract().abs() < 1e-9 && (z / 2.0).fract().abs() < 1e-9, "{p:?}");
            assert!((p[1] + part.origin[1] - w.height.sample(x as f32, z as f32) as f64).abs() < 1e-3, "{p:?}");
        }
        // The middle of every triangle lies on the terrain as the game draws it.
        for t in &f {
            let c = t.iter().map(|&k| v[k as usize - 1].clone()).fold([0.0; 3], |s, p| [s[0] + p[0] / 3.0, s[1] + p[1] / 3.0, s[2] + p[2] / 3.0]);
            let (x, z) = (c[0] + part.origin[0], -c[2] + part.origin[2]);
            assert!((c[1] + part.origin[1] - w.height.sample(x as f32, z as f32) as f64).abs() < 1e-3, "{c:?}");
            // Faces look up: counter-clockwise from above in a Y-up file.
            let [a, b, d] = [0, 1, 2].map(|k| &v[t[k] as usize - 1]);
            let (u, s) = ([b[0] - a[0], b[2] - a[2]], [d[0] - a[0], d[2] - a[2]]);
            assert!(u[1] * s[0] - u[0] * s[1] > 0.0, "{t:?}");
        }
        // The edge of the hole: the L of three cells has eight sides.
        assert_eq!(rows(&text, "l ").len(), 8);
        assert!(text.contains("mtllib cave_1.mtl"));
    }

    #[test]
    fn the_finished_model_goes_back_to_the_origin_unturned_and_underground() {
        let w = world();
        let part = GroundPart::round(&w, &[[20, 30]], 0.0, "x").unwrap();
        let o = part.object(3);
        assert_eq!((o.x, o.z, o.elevation, o.yaw), (part.origin[0] as f32, part.origin[2] as f32, part.origin[1] as f32, 0.0));
        assert!(o.flags & FLAG_ABSOLUTE != 0 && o.flags & FLAG_UNDERGROUND != 0);
        assert!(part.is_in_place(&o));
        assert!(!part.is_in_place(&Obj { x: o.x + 1.0, ..o }));
    }

    #[test]
    fn the_files_are_written_with_their_picture() {
        let w = world();
        let dir = std::env::temp_dir().join(format!("dzwe_ground_{}", std::process::id()));
        let mut part = GroundPart::round(&w, &w.holes.iter().copied().collect::<Vec<_>>(), 6.0, "Cave / 1").unwrap();
        part.folder = dir.clone();
        let files = part.write(&w, None).unwrap();
        let names: Vec<String> = files.iter().map(|f| f.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, ["Cave___1.obj", "Cave___1.mtl", "Cave___1_co.png", "Cave___1_co.paa"]);
        assert!(std::fs::read_to_string(dir.join("Cave___1.mtl")).unwrap().contains("map_Kd Cave___1_co.png"));
        let png = image::open(dir.join("Cave___1_co.png")).unwrap();
        assert!(png.width().is_power_of_two() && png.height().is_power_of_two());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
