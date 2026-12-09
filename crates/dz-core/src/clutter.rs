//! Ground clutter as the game defines it: surface, its character, then the clutter models.
use crate::layers_cfg::{array, block, children, field, strip_comments};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct ClutterEntry {
    /// WRP style model path.
    pub model: String,
    /// Running sum of the probabilities; a random value below it picks this entry.
    pub threshold: f32,
    pub scale_min: f32,
    pub scale_max: f32,
}

#[derive(Default, Clone)]
pub struct ClutterDb {
    /// (file name prefix, character name), both lower case.
    surfaces: Vec<(String, String)>,
    characters: HashMap<String, Vec<(String, f32)>>,
    clutter: HashMap<String, (String, f32, f32)>,
}

impl ClutterDb {
    pub fn add_config(&mut self, text: &str) {
        let text = strip_comments(text);
        if let Some(b) = block(&text, "CfgSurfaces") {
            for (_, body) in children(b) {
                if let (Some(files), Some(character)) = (field(&body, "files"), field(&body, "character")) {
                    let prefix = files.split('*').next().unwrap_or("").to_ascii_lowercase();
                    if !prefix.is_empty() {
                        self.surfaces.push((prefix, character.to_ascii_lowercase()));
                    }
                }
            }
        }
        if let Some(b) = block(&text, "CfgSurfaceCharacters") {
            for (name, body) in children(b) {
                let names = array(&body, "names");
                let odds: Vec<f32> = array(&body, "probability").iter().filter_map(|v| v.parse().ok()).collect();
                let list = names.into_iter().zip(odds).map(|(n, p)| (n.to_ascii_lowercase(), p)).collect();
                self.characters.insert(name.to_ascii_lowercase(), list);
            }
        }
        if let Some(b) = block(&text, "Clutter") {
            for (name, body) in children(b) {
                let Some(model) = field(&body, "model") else { continue };
                let number = |key: &str, default: f32| field(&body, key).and_then(|v| v.parse().ok()).unwrap_or(default);
                let entry = (model.replace('/', "\\").to_ascii_lowercase(), number("scaleMin", 0.8), number("scaleMax", 1.2));
                self.clutter.insert(name.to_ascii_lowercase(), entry);
            }
        }
    }

    /// Reads the surface configs of the work drive.
    pub fn load(root: &Path) -> Self {
        let mut db = Self::default();
        let Ok(rd) = std::fs::read_dir(root.join("dz")) else { return db };
        for e in rd.flatten() {
            if !e.file_name().to_string_lossy().to_ascii_lowercase().starts_with("surfaces") {
                continue;
            }
            if let Ok(b) = std::fs::read(e.path().join("config.cpp")) {
                db.add_config(&String::from_utf8_lossy(&b));
            }
        }
        db
    }

    /// Clutter of a surface given its `_ca.paa` texture.
    pub fn for_texture(&self, texture: &str) -> Vec<ClutterEntry> {
        let stem = texture.rsplit(['\\', '/']).next().unwrap_or(texture).to_ascii_lowercase();
        let surface = self.surfaces.iter().filter(|(p, _)| stem.starts_with(p.as_str())).max_by_key(|(p, _)| p.len());
        let Some((_, character)) = surface else { return Vec::new() };
        let mut out = Vec::new();
        let mut sum = 0.0;
        for (name, p) in self.characters.get(character).map(|v| v.as_slice()).unwrap_or(&[]) {
            sum += p;
            if let Some((model, a, b)) = self.clutter.get(name) {
                out.push(ClutterEntry { model: ensure_p3d(model), threshold: sum, scale_min: *a, scale_max: *b });
            }
        }
        out
    }
}

fn ensure_p3d(m: &str) -> String {
    if m.ends_with(".p3d") { m.to_string() } else { format!("{m}.p3d") }
}

/// One clutter instance placed on a terrain-hole ground patch (where DayZ does not grow automatic
/// terrain clutter because the underlying WRP cell is a hole).
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedClutter {
    pub x: f32,
    pub z: f32,
    pub elevation: f32,
    pub yaw: f32,
    pub scale: f32,
    pub model: String,
}

/// Scatters surface-matched clutter across the open-ground parts of `cells` (terrain hole cells
/// covered by a ground patch model), matching the map's `CfgSurfaces` / `CfgSurfaceCharacters` /
/// `clutterGrid` setup.
///
/// `is_open` receives each candidate `(x, z)` in world metres and must return `true` only where
/// the restored ground patch is exposed (outside tunnel/passage walls and outside roads).
pub fn scatter_on_holes(
    w: &crate::world::World,
    root: &Path,
    cells: &[[u32; 2]],
    is_open: impl Fn([f64; 2]) -> bool,
) -> Vec<PlacedClutter> {
    if cells.is_empty() || w.layers.is_empty() {
        return Vec::new();
    }
    let cat = crate::surfaces::SurfaceCatalog::load(root);
    scatter_on_holes_with_catalog(w, &cat, cells, is_open)
}

/// Same as [`scatter_on_holes`], reusing an already-loaded [`crate::surfaces::SurfaceCatalog`].
pub fn scatter_on_holes_with_catalog(
    w: &crate::world::World,
    cat: &crate::surfaces::SurfaceCatalog,
    cells: &[[u32; 2]],
    is_open: impl Fn([f64; 2]) -> bool,
) -> Vec<PlacedClutter> {
    if cells.is_empty() || w.layers.is_empty() {
        return Vec::new();
    }
    let own = &w.meta.config.surfaces;
    let layer_clutter: Vec<Vec<(String, f32, f32, f32)>> = w
        .layers
        .iter()
        .map(|l| {
            let mut sum = 0.0f32;
            crate::surfaces::clutter_of(&l.texture, own, cat)
                .into_iter()
                .filter_map(|(name, p)| {
                    sum += p;
                    let kind = cat.clutter_kind(&name)?;
                    Some((kind.model.clone(), sum, kind.scale[0], kind.scale[1]))
                })
                .collect()
        })
        .collect();
    if layer_clutter.iter().all(Vec::is_empty) {
        return Vec::new();
    }

    let cell_set: std::collections::HashSet<[u32; 2]> = cells.iter().copied().collect();
    let cell = w.height.cell as f64;
    let (mut x0, mut z0) = (f64::MAX, f64::MAX);
    let (mut x1, mut z1) = (f64::MIN, f64::MIN);
    for &[cx, cz] in cells {
        x0 = x0.min(cx as f64 * cell);
        z0 = z0.min(cz as f64 * cell);
        x1 = x1.max((cx + 1) as f64 * cell);
        z1 = z1.max((cz + 1) as f64 * cell);
    }

    let grid_step = w.meta.config.clutter_grid.unwrap_or(1.0).clamp(0.5, 4.0) as f64;
    let size = w.meta.size_m();
    let gx0 = (x0 / grid_step).floor() as i32;
    let gx1 = (x1 / grid_step).ceil() as i32;
    let gz0 = (z0 / grid_step).floor() as i32;
    let gz1 = (z1 / grid_step).ceil() as i32;

    let mut out = Vec::new();
    for gz in gz0..=gz1 {
        for gx in gx0..=gx1 {
            // Same deterministic cell hash as the editor's grass renderer so placement is stable.
            let h = (gx as u32).wrapping_mul(73856093) ^ (gz as u32).wrapping_mul(19349663);
            let h = h.wrapping_mul(2654435761);
            let wx = (gx as f64 + ((h >> 10) & 255) as f64 / 255.0) * grid_step;
            let wz = (gz as f64 + ((h >> 18) & 255) as f64 / 255.0) * grid_step;
            if wx < 0.0 || wz < 0.0 || (wx as f32) >= size || (wz as f32) >= size {
                continue;
            }
            let c = [(wx / cell).floor() as u32, (wz / cell).floor() as u32];
            if !cell_set.contains(&c) || !is_open([wx, wz]) {
                continue;
            }
            let y = w.height.sample(wx as f32, wz as f32);
            if y < w.meta.sea_level {
                continue;
            }
            // Skip steep cliff faces (> ~45 deg) where terrain clutter does not grow cleanly.
            let hx = w.height.sample((wx + 0.5) as f32, wz as f32) - w.height.sample((wx - 0.5) as f32, wz as f32);
            let hz = w.height.sample(wx as f32, (wz + 0.5) as f32) - w.height.sample(wx as f32, (wz - 0.5) as f32);
            if hx.hypot(hz) > 1.0 {
                continue;
            }
            let r = h.rotate_left(11).wrapping_mul(40503);
            let pick = (r & 0xFFFF) as f32 / 65535.0;
            let Some(list) = layer_clutter.get(w.mask.sample(wx as f32, wz as f32, size) as usize) else { continue };
            let Some((model, _, smin, smax)) = list.iter().find(|e| pick < e.1) else { continue };
            let k = ((r >> 16) & 1023) as f32 / 1023.0;
            let scale = smin + (smax - smin) * k;
            let yaw = ((r >> 5) & 511) as f32 * 0.7045;
            out.push(PlacedClutter {
                x: wx as f32,
                z: wz as f32,
                elevation: -0.03,
                yaw,
                scale,
                model: model.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = r#"
class CfgSurfaces
{
    class DZ_SurfacesExt;
    class en_grass1 : DZ_SurfacesExt
    {
        files = "en_grass1*";
        character = "en_Grass1";
        class Visible { prone = 0.2; };
    };
};
class CfgSurfaceCharacters
{
    class en_grass1
    {
        probability[] = {0.4, 0.1};
        names[] = { "Short", "Tall" };
    };
};
class CfgWorlds { class CAWorld { class Clutter {
    class Short : DefaultClutter { model = "dz\plants\clutter\c_short.p3d"; scaleMin = 0.5; scaleMax = 0.7; };
    class Tall : DefaultClutter { model = "dz\plants\clutter\c_tall.p3d"; scaleMin = 1; scaleMax = 2; };
}; }; };
"#;
    #[test]
    fn follows_surface_to_character_to_models() {
        let mut db = ClutterDb::default();
        db.add_config(SAMPLE);
        let list = db.for_texture("dz\\surfaces_bliss\\data\\terrain\\en_grass1_ca.paa");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].model, "dz\\plants\\clutter\\c_short.p3d");
        assert!((list[1].threshold - 0.5).abs() < 1e-6);
        assert_eq!(list[1].scale_max, 2.0);
        assert!(db.for_texture("x\\other_ca.paa").is_empty());
    }
    #[test]
    fn real_grass_has_clutter_when_p_is_mounted() {
        let root = Path::new("P:/");
        if !root.join("dz/surfaces_bliss/config.cpp").is_file() { return; }
        let db = ClutterDb::load(root);
        let list = db.for_texture("dz\\surfaces_bliss\\data\\terrain\\en_grass1_ca.paa");
        assert!(list.len() >= 5, "{list:?}");
        assert!(list.iter().all(|e| root.join(e.model.replace('\\', "/")).is_file()), "{list:?}");
    }

    #[test]
    fn scatter_on_holes_respects_cells_and_open_predicate() {
        let mut cat = crate::surfaces::SurfaceCatalog::default();
        cat.add_config(SAMPLE);
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("Test", 64, 4.0), 20.0);
        w.layers.push(crate::world::SurfaceLayer {
            name: "grass".into(),
            color: [0, 255, 0],
            texture: "dz\\surfaces_bliss\\data\\terrain\\en_grass1_ca.paa".into(),
            material: String::new(),
        });
        let cells = vec![[5, 5], [6, 5]];
        // Only the east half of cell [5,5]..[6,5] is open ground (x >= 24.0).
        let placed = scatter_on_holes_with_catalog(&w, &cat, &cells, |p| p[0] >= 24.0);
        assert!(!placed.is_empty());
        assert!(placed.iter().all(|c| c.x >= 24.0 && c.x < 28.0 && c.z >= 20.0 && c.z < 24.0));
        assert!(placed.iter().all(|c| c.model == "dz\\plants\\clutter\\c_short.p3d" || c.model == "dz\\plants\\clutter\\c_tall.p3d"));
    }
}
