//! Writing the models of generated roads into the map. They are packed apart from the rest of
//! it: roads, bridges and tunnels each into PBOs of their own. The game cannot use a PBO over
//! 2 GB, so what does not fit into one goes on into the next (`generated_roads_2`, ...).
//!
//! The game draws the see-through faces of everything of the class `road` sorted by the path of
//! their material, as bytes, and then by their texture: over the whole map, whatever the order of
//! faces in a model, their heights, or the order of models (tried in the game). So the layers of
//! junctions, and markings over roads, only lie as they do in the editor when their materials
//! are named in that order (`in_layers`).

use super::{fnv, junction, pieces, structure::Ground, Piece, RoadNet, RoadStyle, MODEL_FOLDER};
use crate::fsutil::atomic_write;
use anyhow::{Context, Result};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// What a generated model is part of, and so the folder (and PBO) it is packed into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Roads,
    Bridges,
    Tunnels,
}

impl Part {
    const ALL: [Part; 3] = [Part::Roads, Part::Bridges, Part::Tunnels];

    fn folder(self) -> &'static str {
        match self {
            Part::Roads => MODEL_FOLDER,
            Part::Bridges => "generated_bridges",
            Part::Tunnels => "generated_tunnels",
        }
    }
}

/// A folder of `P:\<map>` the generated roads are written to, packed into a PBO of that name.
pub fn is_folder(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    Part::ALL.iter().any(|p| {
        let rest = name.strip_prefix(p.folder());
        rest.is_some_and(|r| r.is_empty() || r.strip_prefix('_').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
    })
}

/// Those folders of the map folder `target`, in the order they are packed.
pub fn folders(target: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(target)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| is_folder(n))
        .collect();
    out.sort();
    out
}

/// Bytes of files in one folder: well under the 2 GB of a PBO, so binarising may add to them.
const LIMIT: u64 = 1_500_000_000;

/// Which folder each file goes to, as they fill up.
struct Folders {
    limit: u64,
    of: HashMap<String, String>,
    filled: BTreeMap<Part, (usize, u64)>,
}

impl Folders {
    /// The folder of the file `name` of `size` bytes: the one it is in already, or else the
    /// last of `part` with room for it.
    fn place(&mut self, part: Part, name: &str, size: u64) -> String {
        if let Some(f) = self.of.get(name) {
            return f.clone();
        }
        let (n, filled) = self.filled.entry(part).or_insert((1, 0));
        if *filled > 0 && *filled + size > self.limit {
            (*n, *filled) = (*n + 1, 0);
        }
        *filled += size;
        let folder = if *n == 1 { part.folder().to_string() } else { format!("{}_{n}", part.folder()) };
        self.of.insert(name.to_string(), folder.clone());
        folder
    }

    /// `text` with the generated files it names (under `root`, the map's own path) named where
    /// they are now.
    fn named(&self, text: &str, root: &str) -> String {
        let before = format!("{root}\\{MODEL_FOLDER}\\");
        let mut parts = text.split(&before);
        let mut out = parts.next().unwrap_or_default().to_string();
        for rest in parts {
            let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '.').unwrap_or(rest.len());
            let folder = self.of.get(&rest[..end].to_ascii_lowercase()).map_or(MODEL_FOLDER, |f| f.as_str());
            out += &format!("{root}\\{folder}\\{rest}");
        }
        out
    }
}

/// The file beside the generated models that says where their textures come from.
pub const NOTICE_FILE: &str = "NOTICE.txt";

/// A generated model as it goes into the map: its path (relative to the work drive) and where
/// it stands, as `Piece` has it.
pub struct Placed {
    pub model: String,
    pub origin: [f32; 2],
    pub height: Option<f32>,
    pub underground: bool,
}

/// Whether faces of this texture are see-through, as those of roads are.
fn see_through(texture: &str) -> bool {
    let t = texture.to_ascii_lowercase();
    t.rsplit_once('.').is_some_and(|(name, _)| name.ends_with("_ca"))
}

/// Gives the see-through faces of `p` materials named in the order they are drawn: the same
/// ones under a name of their own, `o<place>_<hash>.rvmat`, all in one folder. Markings over the
/// roads come after everything. Materials no face takes any more go.
/// `game` holds the text of the game's materials read so far.
fn in_layers(p: &mut Piece, root: &Path, own: &str, game: &mut HashMap<String, Option<String>>) {
    let (first, last) = if p.over_roads { (90, 99) } else { (0, 89) };
    for l in p.model.lods.iter_mut().filter(|l| l.resolution < 1000.0) {
        let (mut place, mut before) = (first, None);
        for f in l.faces.iter_mut().filter(|f| see_through(&f.texture)) {
            let now = (f.texture.clone(), f.material.clone());
            if before.as_ref().is_some_and(|b| *b != now) {
                place = (place + 1).min(last);
            }
            let made = p.materials.iter().find(|(n, _)| n.eq_ignore_ascii_case(&f.material)).map(|(_, t)| t.clone());
            let text = made.or_else(|| {
                let read = |n: &str| std::fs::read(root.join(n.trim_start_matches(['\\', '/']).replace('\\', "/"))).ok().and_then(|b| String::from_utf8(b).ok());
                game.entry(f.material.to_ascii_lowercase()).or_insert_with(|| read(&f.material)).clone()
            });
            before = Some(now);
            if let Some(text) = text {
                f.material = format!("{own}\\{MODEL_FOLDER}\\o{place:02}_{:016x}.rvmat", fnv(text.as_bytes()));
                if !p.materials.iter().any(|(n, _)| *n == f.material) {
                    p.materials.push((f.material.clone(), text));
                }
            }
        }
    }
    let taken: BTreeSet<&str> = p.model.lods.iter().flat_map(|l| &l.faces).map(|f| f.material.as_str()).collect();
    p.materials.retain(|(n, _)| taken.contains(n.as_str()));
}

/// Writes the models of the network into the map's folder on the work drive, and takes away
/// the ones an earlier build left there that are no longer used. Returns the
/// models and where they stand.
pub fn write_models(net: &RoadNet, styles: &HashMap<String, RoadStyle>, root: &Path, map_id: &str, pictures: &crate::pictures::Pictures, ground: &Ground) -> Result<Vec<Placed>> {
    write_limited(net, styles, root, map_id, pictures, ground, LIMIT).map(|(p, _)| p)
}

/// Same as [`write_models`], also returning a full-resolution [`super::cache::RoadCache`] that
/// can be saved in the project and reused by future builds and editor opens.
pub fn write_models_and_cache(net: &RoadNet, styles: &HashMap<String, RoadStyle>, root: &Path, map_id: &str, pictures: &crate::pictures::Pictures, ground: &Ground) -> Result<(Vec<Placed>, super::cache::RoadCache)> {
    write_limited(net, styles, root, map_id, pictures, ground, LIMIT)
}

/// Writes the previously cached models from `cache` into the map's folder on the work drive
/// without running the road generator again.
pub fn write_cached(cache: &super::cache::RoadCache, root: &Path, map_id: &str) -> Result<Vec<Placed>> {
    let pieces = cache.to_pieces()?;
    write_pieces_limited(pieces, &cache.game_textures, root, map_id, LIMIT)
}

fn write_limited(net: &RoadNet, styles: &HashMap<String, RoadStyle>, root: &Path, map_id: &str, pictures: &crate::pictures::Pictures, ground: &Ground, limit: u64) -> Result<(Vec<Placed>, super::cache::RoadCache)> {
    let textures = junction::Textures::in_full(root);
    textures.set_pictures(pictures);
    let pieces = pieces(net, styles, Some(&textures), ground, map_id);
    let game = textures.used();
    let cache = super::cache::RoadCache::from_pieces(&pieces, game.clone(), true);
    let placed = write_pieces_limited(pieces, &game, root, map_id, limit)?;
    Ok((placed, cache))
}

fn write_pieces_limited(mut pieces: Vec<Piece>, game_textures: &[String], root: &Path, map_id: &str, limit: u64) -> Result<Vec<Placed>> {
    let target = root.join(map_id);
    let own = map_id.to_ascii_lowercase();
    let mut game = HashMap::new();
    for p in &mut pieces {
        in_layers(p, root, &own, &mut game);
    }
    // Roads first: what bridges and tunnels share with them is packed with the roads.
    pieces.sort_by_key(|p| p.part);
    let base = |path: &str| path.rsplit('\\').next().unwrap_or(path).to_ascii_lowercase();
    let mut folders = Folders { limit, of: HashMap::new(), filled: BTreeMap::new() };
    let mut used: BTreeSet<(String, String)> = BTreeSet::new();
    // Textures are named after what is on them, so one that is there already stays.
    // Assign folders deterministically first, then encode missing textures in parallel.
    let mut pending_tex = Vec::new();
    for p in &pieces {
        for (path, image) in &p.textures {
            let name = base(path);
            let opaque = name.ends_with("_co.paa") || name.ends_with("_sm.paa") || name.ends_with("_smdi.paa");
            let fmt = if opaque { crate::paa_write::Format::Dxt1 } else { crate::paa_write::Format::Dxt5 };
            // Half a byte per pixel for DXT1, one byte for DXT5, plus a third for mipmaps.
            let bytes_est = (image.width as u64 * image.height as u64) * if opaque { 2 } else { 4 } / 3;
            let folder = folders.place(p.part, &name, bytes_est);
            if used.insert((folder.clone(), name.clone())) {
                let file = target.join(&folder).join(&name);
                if !file.is_file() {
                    pending_tex.push((folder, file, image, fmt));
                }
            }
        }
    }
    if !pending_tex.is_empty() {
        let mut dirs: BTreeSet<&str> = BTreeSet::new();
        for (folder, _, _, _) in &pending_tex {
            if dirs.insert(folder.as_str()) {
                let dir = target.join(folder);
                std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
            }
        }
        pending_tex.into_par_iter().try_for_each(|(_, file, image, fmt)| -> Result<()> {
            let bytes = crate::paa_write::encode(&image.rgba, image.width as usize, image.height as usize, fmt);
            atomic_write(&file, &bytes)
        })?;
    }
    for p in &pieces {
        for (path, text) in &p.materials {
            let name = base(path);
            // Their order counts over the whole map, so they are not spread over folders.
            let folder = MODEL_FOLDER.to_string();
            folders.of.insert(name.clone(), folder.clone());
            let text = folders.named(text, &own);
            if used.insert((folder.clone(), name.clone())) {
                let file = target.join(&folder).join(&name);
                if !std::fs::read_to_string(&file).is_ok_and(|t| t == text) {
                    std::fs::create_dir_all(target.join(&folder)).with_context(|| file.display().to_string())?;
                    atomic_write(&file, text.as_bytes())?;
                }
            }
        }
    }
    for p in &mut pieces {
        for f in p.model.lods.iter_mut().flat_map(|l| &mut l.faces) {
            for path in [&mut f.texture, &mut f.material] {
                if path.starts_with(&own) {
                    *path = folders.named(path, &own);
                }
            }
        }
    }
    let built: Vec<(bool, Vec<u8>, String)> = pieces
        .par_iter()
        .map(|p| {
            let is_house = p.model.property("class").is_some_and(|c| c.eq_ignore_ascii_case("house"));
            let bytes = p.model.write();
            let name = format!("r_{:016x}.p3d", fnv(&bytes));
            (is_house, bytes, name)
        })
        .collect();
    let mut placed = Vec::with_capacity(pieces.len());
    let mut house_models: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut pending_p3d = Vec::new();
    for (p, (is_house, bytes, name)) in pieces.iter().zip(built) {
        let folder = folders.place(p.part, &name, bytes.len() as u64);
        if used.insert((folder.clone(), name.clone())) {
            let file = target.join(&folder).join(&name);
            let same = file.metadata().map(|m| m.is_file() && m.len() == bytes.len() as u64).unwrap_or(false);
            if !same {
                pending_p3d.push((folder.clone(), file, bytes));
            }
        }
        if is_house {
            house_models.entry(folder.clone()).or_default().push(name.clone());
        }
        placed.push(Placed { model: format!("{own}\\{folder}\\{name}"), origin: p.origin, height: p.height, underground: p.underground });
    }
    if !pending_p3d.is_empty() {
        let mut dirs: BTreeSet<&str> = BTreeSet::new();
        for (folder, _, _) in &pending_p3d {
            if dirs.insert(folder.as_str()) {
                let dir = target.join(folder);
                std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
            }
        }
        pending_p3d.into_par_iter().try_for_each(|(_, file, bytes)| atomic_write(&file, &bytes))?;
    }
    // Where the textures made from the game's come from, and what they may be used for.
    let notice = (!game_textures.is_empty()).then(|| super::notice_text(game_textures));
    let now: BTreeSet<&String> = used.iter().map(|u| &u.0).collect();
    for folder in &now {
        let dir = target.join(folder);
        let id = format!("{map_id}_{folder}");
        let mut config = format!("class CfgPatches\n{{\n\tclass {id}\n\t{{\n\t\tunits[]={{}};\n\t\tweapons[]={{}};\n\t\trequiredVersion=0.1;\n\t\trequiredAddons[]={{\"DZ_Data\"}};\n\t}};\n}};\n");
        if let Some(models) = house_models.get(*folder) {
            let mut uniq: Vec<&String> = models.iter().collect();
            uniq.sort();
            uniq.dedup();
            config += "class CfgVehicles\n{\n\tclass HouseNoDestruct;\n";
            for name in uniq {
                let stem = name.trim_end_matches(".p3d");
                config += &format!("\tclass Land_{stem}: HouseNoDestruct\n\t{{\n\t\tscope=1;\n\t\tmodel=\"\\{own}\\{folder}\\{name}\";\n\t}};\n");
            }
            config += "};\n";
        }
        for (file, text) in [("config.cpp", Some(&config)), (NOTICE_FILE, notice.as_ref())] {
            let file = dir.join(file);
            match text {
                Some(text) if std::fs::read_to_string(&file).ok().as_ref() != Some(text) => atomic_write(&file, text.as_bytes())?,
                Some(_) => {}
                None => _ = std::fs::remove_file(&file),
            }
        }
    }
    // What earlier builds left, also in `data`, where the roads were packed before.
    for folder in self::folders(&target).into_iter().chain([format!("data\\{MODEL_FOLDER}")]) {
        let dir = target.join(folder.replace('\\', "/"));
        let gone = !now.contains(&folder);
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let model = [".p3d", ".paa", ".rvmat"].iter().any(|x| name.ends_with(x)) && !used.contains(&(folder.clone(), name.clone()));
            if model || gone && (name == "config.cpp" || name.eq_ignore_ascii_case(NOTICE_FILE)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        if gone {
            // Only when nothing else is in it.
            let _ = std::fs::remove_dir(&dir);
        }
    }
    Ok(placed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_folders_of_generated_roads_are_taken_for_them() {
        for n in ["generated_roads", "Generated_Bridges", "generated_tunnels_12"] {
            assert!(is_folder(n), "{n}");
        }
        for n in ["roads", "generated_roads_", "generated_roads_old", "generated_roadsigns"] {
            assert!(!is_folder(n), "{n}");
        }
    }

    /// The game draws see-through faces in the order of their materials' paths: the layers of a
    /// junction keep the order they have in the model, and markings come after all of them.
    #[test]
    fn materials_are_named_in_the_order_layers_are_drawn() {
        let piece = |over_roads: bool| {
            let mut l = forest_core::mlod::Lod::new(0.0);
            // Names that sort the other way round.
            for name in ["z", "m", "a"] {
                l.add_triangles(&[[0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]], &[[0.0; 2]; 3], &[[0, 1, 2]], 0, &format!("{name}_ca.paa"), &format!("{name}.rvmat"));
            }
            let materials = ["z", "m", "a"].map(|n| (format!("{n}.rvmat"), format!("material {n}"))).to_vec();
            let model = forest_core::mlod::Model { lods: vec![l] };
            Piece { origin: [0.0; 2], height: None, underground: false, model, textures: Vec::new(), materials, over_roads, part: Part::Roads }
        };
        let names = |over_roads: bool| {
            let mut p = piece(over_roads);
            in_layers(&mut p, Path::new("."), "abc", &mut HashMap::new());
            assert_eq!(p.materials.len(), 3);
            p.model.lods[0].faces.iter().map(|f| f.material.clone()).collect::<Vec<_>>()
        };
        let all = [names(false), names(true)].concat();
        assert!(all.windows(2).all(|w| w[0] < w[1]), "{all:?}");
    }

    /// A PBO may not be over 2 GB: what does not fit goes into the next folder, and every model
    /// still names its textures where they are.
    #[test]
    fn what_does_not_fit_into_one_folder_goes_into_the_next() {
        let d = tempfile::tempdir().unwrap();
        let mut n = RoadNet::default();
        for k in 0..6 {
            let (a, b) = (n.add_node([100.0, k as f32 * 50.0]), n.add_node([160.0 + k as f32, k as f32 * 50.0]));
            let e = n.connect(a, b, "asf2").unwrap();
            match k {
                4 => n.set_built(e, Some(Default::default()), None),
                5 => n.set_built(e, None, Some(Default::default())),
                _ => {}
            }
            n.edges[k].marks.push(super::super::RoadMark { kind: "arrow_straight".into(), along: 20.0, across: 0.0, angle: 0.0, width: 1.0, length: 3.0 });
        }
        let styles = [("asf2".to_string(), RoadStyle::builtin("asf2"))].into();
        let lay = super::super::layout(&n, &styles);
        let mut h = crate::terrain::Heightmap::new(128, 128, 4.0, 10.0);
        for j in 0..128 {
            for i in 0..128 {
                h.set(i, j, 10.0 + 12.0 * (-((i as f32 * 4.0 - 130.0) / 15.0).powi(2)).exp());
            }
        }
        let ground = Ground::around(&n, &lay, &h);
        let write = |n: &RoadNet, limit| write_limited(n, &styles, d.path(), "Big", &Default::default(), &ground, limit).unwrap().0;
        write(&n, 1 << 40);
        let target = d.path().join("Big");
        assert_eq!(folders(&target), ["generated_bridges", "generated_roads", "generated_tunnels"]);
        write(&n, 20_000);
        assert!(folders(&target).len() > 4, "{:?}", folders(&target));
        for f in folders(&target) {
            assert!(target.join(&f).join("config.cpp").is_file());
            for e in std::fs::read_dir(target.join(&f)).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "p3d")) {
                let m = forest_core::mlod::Model::read(&std::fs::read(e.path()).unwrap()).unwrap();
                for face in m.lods.iter().flat_map(|l| &l.faces) {
                    for path in [&face.texture, &face.material].into_iter().filter(|p| p.starts_with("big\\")) {
                        assert!(target.join(path[4..].replace('\\', "/")).is_file(), "{path}");
                    }
                }
            }
        }
        // Without roads nothing of them stays.
        write(&RoadNet::default(), LIMIT);
        assert!(folders(&target).is_empty());
    }
}
