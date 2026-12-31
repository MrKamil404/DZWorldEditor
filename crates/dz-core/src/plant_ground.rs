//! The surface that lies under each kind of tree in the vanilla maps, given to trees that have
//! no surface chosen for them, so a forest gets the right forest floor from the start.
//!
//! Counted with `examples/plant_ground_survey.rs` (the texture of the mask under every plant of
//! Chernarus and Livonia):
//! - only trees of a forest (`t_<genus>_<size>f...`, like `t_PiceaAbies_3f`, `2fb`) stand on
//!   forest floor. In Livonia 95-98% of them do (`en_forest_con` under spruce, pine and larch,
//!   `en_forest_dec` under beech); in Chernarus it is split between the floors of one kind;
//! - lone trees (`1s`, `2sb`, `2w`), dead ones (`3d`), bushes (`b_`), fallen trunks and stumps
//!   (`d_`) and other plants stand mostly on grass, so they get nothing of their own;
//! - in Chernarus spruce stands on `cp_conifer_common2` (and `moss2`), pine on
//!   `cp_conifer_common1`, larch on `cp_conifer_moss1`; birch and the first size of beech and
//!   oak on `cp_broadleaf_sparse1`, bigger beech and oak on `cp_broadleaf_dense1`;
//! - trees in snow (`_winter`, `_frozen`) are of Sakhal, whose forests lie on
//!   `sakhal_snow_forest`.
//!
//! The surface is a [`SurfaceRef`]: its vanilla material, then words in the names of layers,
//! so a project with the surfaces of another map (Livonia's `en_forest_con`) or of its own
//! (a layer called `forest_con`) finds its own forest floor ([`match_layer`]).
use crate::biomes::{match_layer, SurfaceRef};
use crate::world::SurfaceLayer;

const CONIFER_WORDS: &[&[&str]] = &[&["conifer", "forest_con", "forest_spruce", "needle"], &["forest", "moss"]];
const BROADLEAF_WORDS: &[&[&str]] = &[&["broadleaf", "forest_dec", "forest_birch", "deciduous"], &["forest"]];
const SNOW_WORDS: &[&[&str]] = &[&["snow_forest", "forest_spruce", "forest_con", "conifer"], &["forest"]];

/// Genera of conifers, as they start the names of the models of the game.
const CONIFERS: &[&str] = &["picea", "pinus", "larix", "abies", "juniperus", "pseudotsuga", "taxus"];

fn surface(role: &str, material: &str, words: &[&[&str]]) -> SurfaceRef {
    SurfaceRef { role: role.into(), layer: String::new(), material: material.into(), keywords: words.iter().map(|g| g.iter().map(|k| k.to_string()).collect()).collect() }
}

/// A plant as its model names it: `t_PiceaAbies_3f_winter`, `b_CorylusAvellana_2s`,
/// `d_PiceaAbies_fallen`.
struct Plant<'a> {
    /// `t` tree, `b` bush, `d` stump or fallen trunk.
    kind: &'a str,
    genus: &'a str,
    /// The size and shape (`3f`, `1s`), when the name has them: f of a forest, s of a lone tree,
    /// w of a wide one, d of a dead one.
    size: Option<u32>,
    forest: bool,
    snowy: bool,
}

/// The file name of a model, lower case, without `.p3d`, when it has a kind and a genus.
fn plant(model: &str) -> Option<String> {
    let file = model.rsplit(['\\', '/']).next().unwrap_or(model).to_ascii_lowercase();
    let file = file.strip_suffix(".p3d").map(str::to_string).unwrap_or(file);
    file.contains('_').then_some(file)
}

fn parse(file: &str) -> Option<Plant<'_>> {
    let parts: Vec<&str> = file.split('_').collect();
    let (kind, genus) = (parts[0], parts[1]);
    if !matches!(kind, "t" | "b" | "d") || genus.is_empty() || !genus.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let shape = parts.get(2).copied().unwrap_or("");
    let digits = shape.chars().take_while(|c| c.is_ascii_digit()).count();
    let size = (digits > 0).then(|| shape[..digits].parse().unwrap_or(1));
    let forest = digits > 0 && shape[digits..].starts_with('f');
    let snowy = parts[2..].iter().any(|p| matches!(*p, "winter" | "frozen" | "snow"));
    Some(Plant { kind, genus, size, forest, snowy })
}

/// The forest floor of a plant's genus: needles under conifers, leaves under the others.
fn floor_for(p: &Plant) -> SurfaceRef {
    if p.snowy {
        return surface("Snowy forest", r"dz\surfaces_sakhal\data\terrain\sakhal_snow_forest.rvmat", SNOW_WORDS);
    }
    let terrain = |name: &str| format!(r"dz\surfaces\data\terrain\{name}.rvmat");
    if CONIFERS.iter().any(|g| p.genus.starts_with(g)) {
        let name = if p.genus.starts_with("pinus") {
            "cp_conifer_common1"
        } else if p.genus.starts_with("larix") {
            "cp_conifer_moss1"
        } else {
            "cp_conifer_common2"
        };
        return surface("Conifer forest floor", &terrain(name), CONIFER_WORDS);
    }
    let dense = p.kind == "t" && p.forest && p.size.unwrap_or(1) > 1 && !p.genus.starts_with("betula");
    surface("Deciduous forest floor", &terrain(if dense { "cp_broadleaf_dense1" } else { "cp_broadleaf_sparse1" }), BROADLEAF_WORDS)
}

/// The surface under a tree of model `model` (a path or a name, with or without `.p3d`) in the
/// vanilla maps; `None` for what stands on open ground, such as lone trees and bushes.
pub fn floor_of(model: &str) -> Option<SurfaceRef> {
    let file = plant(model)?;
    let p = parse(&file)?;
    (p.kind == "t" && p.forest).then(|| floor_for(&p))
}

/// The forest floor of the kind of any tree, bush, stump or fallen trunk, lone or not: what the
/// user asks for when every plant is to have one. Grass and small plants get none.
pub fn kind_floor(model: &str) -> Option<SurfaceRef> {
    let file = plant(model)?;
    parse(&file).map(|p| floor_for(&p))
}

/// Whether a tree, bush, stump or fallen trunk is a conifer; `None` for other models.
pub fn is_conifer(model: &str) -> Option<bool> {
    let file = plant(model)?;
    parse(&file).map(|p| CONIFERS.iter().any(|g| p.genus.starts_with(g)))
}

/// The floors the button for plants gives them: one under all conifers and one under all other
/// plants, so a tile holds few kinds of forest floor (or one pair per plant's map origin when
/// [`PlantFloorStyle::ByPlantOrigin`] is chosen). Each is a layer of the project, or the surface
/// to add when the project has none.
#[derive(Clone, Debug)]
pub struct KindFloors {
    pub conifer: Result<usize, SurfaceRef>,
    pub broadleaf: Result<usize, SurfaceRef>,
    pub by_origin: Option<Box<OriginFloors>>,
}

/// Forest floor pairs resolved per DayZ map origin for [`PlantFloorStyle::ByPlantOrigin`].
#[derive(Clone, Debug)]
pub struct OriginFloors {
    pub chernarus: (Result<usize, SurfaceRef>, Result<usize, SurfaceRef>),
    pub livonia: (Result<usize, SurfaceRef>, Result<usize, SurfaceRef>),
    pub sakhal: (Result<usize, SurfaceRef>, Result<usize, SurfaceRef>),
    pub takistan: (Result<usize, SurfaceRef>, Result<usize, SurfaceRef>),
    pub sakhal_snow: Result<usize, SurfaceRef>,
}

impl KindFloors {
    /// The floor of `model`, `None` when it is not a plant with one.
    pub fn of(&self, model: &str) -> Option<&Result<usize, SurfaceRef>> {
        let file = plant(model)?;
        let p = parse(&file)?;
        let conifer = CONIFERS.iter().any(|g| p.genus.starts_with(g));
        if let Some(orig) = &self.by_origin {
            if p.snowy {
                return Some(&orig.sakhal_snow);
            }
            let m = model.to_ascii_lowercase().replace('/', "\\");
            let pair = if m.contains(r"plants_bliss\") {
                &orig.livonia
            } else if m.contains(r"plants_sakhal\") {
                &orig.sakhal
            } else if m.contains(r"plants_takistan\") {
                &orig.takistan
            } else {
                &orig.chernarus
            };
            return Some(if conifer { &pair.0 } else { &pair.1 });
        }
        Some(if conifer { &self.conifer } else { &self.broadleaf })
    }

    /// Replaces any unresolved [`SurfaceRef`] whose material matches a `(material, layer_name)`
    /// entry in `remaps` with the index of that existing layer in `layers`.
    pub fn remap(&mut self, layers: &[SurfaceLayer], remaps: &std::collections::HashMap<String, String>) {
        if remaps.is_empty() {
            return;
        }
        let apply = |slot: &mut Result<usize, SurfaceRef>| {
            if let Err(s) = slot {
                let key = s.material.to_ascii_lowercase();
                if let Some(name) = remaps.get(&key) {
                    if let Some(idx) = layers.iter().position(|l| l.name.eq_ignore_ascii_case(name)) {
                        *slot = Ok(idx);
                    }
                }
            }
        };
        apply(&mut self.conifer);
        apply(&mut self.broadleaf);
        if let Some(orig) = &mut self.by_origin {
            for pair in [&mut orig.chernarus, &mut orig.livonia, &mut orig.sakhal, &mut orig.takistan] {
                apply(&mut pair.0);
                apply(&mut pair.1);
            }
            apply(&mut orig.sakhal_snow);
        }
    }
}

/// Map style of forest floors chosen when assigning floors to all plants at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlantFloorStyle {
    /// Most-used forest floor layers already in this project (or the base world's floors).
    #[default]
    Project,
    /// Match each plant to the forest floor of the game map it comes from.
    ByPlantOrigin,
    Chernarus,
    Livonia,
    Sakhal,
    SakhalSnow,
    Takistan,
}

impl PlantFloorStyle {
    pub const ALL: [Self; 7] = [
        Self::Project,
        Self::ByPlantOrigin,
        Self::Chernarus,
        Self::Livonia,
        Self::Sakhal,
        Self::SakhalSnow,
        Self::Takistan,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Project => "Current project",
            Self::ByPlantOrigin => "By each plant's map",
            Self::Chernarus => "Chernarus",
            Self::Livonia => "Livonia",
            Self::Sakhal => "Sakhal",
            Self::SakhalSnow => "Sakhal (snow)",
            Self::Takistan => "Takistan (Nasdara)",
        }
    }

    /// The `(conifer, broadleaf)` `.rvmat` paths for an explicit game-map style, or `None` for
    /// [`Self::Project`] and [`Self::ByPlantOrigin`].
    pub fn materials(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Project | Self::ByPlantOrigin => None,
            Self::Chernarus => Some((
                r"dz\surfaces\data\terrain\cp_conifer_common1.rvmat",
                r"dz\surfaces\data\terrain\cp_broadleaf_dense1.rvmat",
            )),
            Self::Livonia => Some((
                r"dz\surfaces_bliss\data\terrain\en_forest_con.rvmat",
                r"dz\surfaces_bliss\data\terrain\en_forest_dec.rvmat",
            )),
            Self::Sakhal => Some((
                r"dz\surfaces_sakhal\data\terrain\sakhal_forest_spruce.rvmat",
                r"dz\surfaces_sakhal\data\terrain\sakhal_forest_birch.rvmat",
            )),
            Self::SakhalSnow => Some((
                r"dz\surfaces_sakhal\data\terrain\sakhal_snow_forest.rvmat",
                r"dz\surfaces_sakhal\data\terrain\sakhal_snow_forest.rvmat",
            )),
            Self::Takistan => Some((
                r"dz\surfaces_takistan\data\terrain\nasdara_forest_pine.rvmat",
                r"dz\surfaces_takistan\data\terrain\nasdara_grass_dry.rvmat",
            )),
        }
    }

    /// Short description of the surfaces used by this style.
    pub fn summary(self) -> &'static str {
        match self {
            Self::Project => "Most-used forest floor layers in this project",
            Self::ByPlantOrigin => "Chernarus plants get Chernarus floors, Livonia gets Livonia, Sakhal gets Sakhal, Takistan gets Takistan",
            Self::Chernarus => "cp_conifer_common1 / cp_broadleaf_dense1",
            Self::Livonia => "en_forest_con / en_forest_dec",
            Self::Sakhal => "sakhal_forest_spruce / sakhal_forest_birch",
            Self::SakhalSnow => "sakhal_snow_forest",
            Self::Takistan => "nasdara_forest_pine / nasdara_grass_dry",
        }
    }
}

/// The forest floors of a project for [`KindFloors`]: of the layers named as forest floor of
/// each kind, the one the mask uses most (`used`, pixels by layer); without one, the vanilla
/// floor of the world the map is built on (`base`, a class such as `Enoch`), which may have to
/// be added.
pub fn kind_floors(layers: &[SurfaceLayer], used: &[u64], base: &str) -> KindFloors {
    kind_floors_for_style(layers, used, base, PlantFloorStyle::Project)
}

/// The forest floors of a project for [`KindFloors`] using the chosen map [`PlantFloorStyle`].
/// For an explicit map style, matches only that map's vanilla surface (by material or texture)
/// so a missing layer is offered to add rather than falling back to a different map's floor.
pub fn kind_floors_for_style(
    layers: &[SurfaceLayer],
    used: &[u64],
    base: &str,
    style: PlantFloorStyle,
) -> KindFloors {
    let pick_exact = |role: &str, mat: &str, words: &[&[&str]]| {
        let s = surface(role, mat, words);
        crate::world::find_surface(layers, mat).ok_or(s)
    };
    if style == PlantFloorStyle::ByPlantOrigin {
        let cp = PlantFloorStyle::Chernarus.materials().unwrap();
        let lv = PlantFloorStyle::Livonia.materials().unwrap();
        let sk = PlantFloorStyle::Sakhal.materials().unwrap();
        let tk = PlantFloorStyle::Takistan.materials().unwrap();
        let sn = PlantFloorStyle::SakhalSnow.materials().unwrap();
        let chernarus = (
            pick_exact("Conifer forest floor", cp.0, CONIFER_WORDS),
            pick_exact("Deciduous forest floor", cp.1, BROADLEAF_WORDS),
        );
        let livonia = (
            pick_exact("Conifer forest floor", lv.0, CONIFER_WORDS),
            pick_exact("Deciduous forest floor", lv.1, BROADLEAF_WORDS),
        );
        let sakhal = (
            pick_exact("Conifer forest floor", sk.0, CONIFER_WORDS),
            pick_exact("Deciduous forest floor", sk.1, BROADLEAF_WORDS),
        );
        let takistan = (
            pick_exact("Pine forest floor", tk.0, &[&["forest_pine", "conifer", "forest_con"], &["forest"]]),
            pick_exact("Dry grass", tk.1, &[&["grass_dry", "stubble"], &["grass"]]),
        );
        let sakhal_snow = pick_exact("Snowy forest", sn.0, SNOW_WORDS);
        return KindFloors {
            conifer: chernarus.0.clone(),
            broadleaf: chernarus.1.clone(),
            by_origin: Some(Box::new(OriginFloors { chernarus, livonia, sakhal, takistan, sakhal_snow })),
        };
    }
    if let Some((con, dec)) = style.materials() {
        let con_role = if style == PlantFloorStyle::SakhalSnow { "Snowy forest" } else { "Conifer forest floor" };
        let dec_role = if style == PlantFloorStyle::SakhalSnow { "Snowy forest" } else { "Deciduous forest floor" };
        let con_words = if style == PlantFloorStyle::SakhalSnow { SNOW_WORDS } else { CONIFER_WORDS };
        let dec_words = if style == PlantFloorStyle::SakhalSnow { SNOW_WORDS } else { BROADLEAF_WORDS };
        return KindFloors {
            conifer: pick_exact(con_role, con, con_words),
            broadleaf: pick_exact(dec_role, dec, dec_words),
            by_origin: None,
        };
    }
    let base = base.to_ascii_lowercase();
    let (con, dec) = if base.contains("enoch") {
        (r"dz\surfaces_bliss\data\terrain\en_forest_con.rvmat", r"dz\surfaces_bliss\data\terrain\en_forest_dec.rvmat")
    } else if base.contains("sakhal") {
        (r"dz\surfaces_sakhal\data\terrain\sakhal_forest_spruce.rvmat", r"dz\surfaces_sakhal\data\terrain\sakhal_forest_birch.rvmat")
    } else {
        (r"dz\surfaces\data\terrain\cp_conifer_common1.rvmat", r"dz\surfaces\data\terrain\cp_broadleaf_dense1.rvmat")
    };
    let pick = |words: &[&str], s: SurfaceRef| {
        let text = |l: &SurfaceLayer| format!("{} {} {}", l.name, l.material, l.texture).to_ascii_lowercase();
        (0..layers.len())
            .filter(|i| words.iter().any(|w| text(&layers[*i]).contains(w)))
            .max_by_key(|i| (used.get(*i).copied().unwrap_or(0), std::cmp::Reverse(*i)))
            .or_else(|| match_layer(layers, &s, &[], false))
            .ok_or(s)
    };
    KindFloors {
        conifer: pick(CONIFER_WORDS[0], surface("Conifer forest floor", con, CONIFER_WORDS)),
        broadleaf: pick(BROADLEAF_WORDS[0], surface("Deciduous forest floor", dec, BROADLEAF_WORDS)),
        by_origin: None,
    }
}

/// The layer of a project that is the floor under a tree of model `model`: the vanilla surface
/// itself, else the forest floor of the project that fits it best.
pub fn floor_layer(layers: &[SurfaceLayer], model: &str) -> Option<usize> {
    floor_of(model).and_then(|s| match_layer(layers, &s, &[], false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(name: &str, stem: &str) -> SurfaceLayer {
        let dir = if stem.starts_with("en_") { "surfaces_bliss" } else { "surfaces" };
        SurfaceLayer { name: name.into(), texture: format!(r"dz\{dir}\data\terrain\{stem}_ca.paa"), material: format!(r"dz\{dir}\data\terrain\{stem}.rvmat"), color: [0; 3] }
    }

    #[test]
    fn only_trees_of_a_forest_get_a_floor_of_their_own() {
        let mat = |m: &str| floor_of(m).map(|s| s.material.rsplit('\\').next().unwrap().to_string());
        assert_eq!(mat(r"DZ\plants\tree\t_PiceaAbies_3f.p3d").as_deref(), Some("cp_conifer_common2.rvmat"));
        assert_eq!(mat("t_PinusSylvestris_2fb").as_deref(), Some("cp_conifer_common1.rvmat"));
        assert_eq!(mat("t_LarixDecidua_3f_summer").as_deref(), Some("cp_conifer_moss1.rvmat"));
        assert_eq!(mat("t_FagusSylvatica_1fc").as_deref(), Some("cp_broadleaf_sparse1.rvmat"));
        assert_eq!(mat("t_QuercusRobur_2f").as_deref(), Some("cp_broadleaf_dense1.rvmat"));
        assert_eq!(mat("t_BetulaPendula_3f").as_deref(), Some("cp_broadleaf_sparse1.rvmat"));
        assert_eq!(mat("t_PiceaAbies_2f_winter").as_deref(), Some("sakhal_snow_forest.rvmat"));
        for open in ["t_PiceaAbies_1s", "t_FagusSylvatica_2sb", "t_BetulaPendula_2w", "t_PiceaAbies_3d", "b_PiceaAbies_1f", "d_PiceaAbies_fallen", "p_urtica", "t_naked"] {
            assert_eq!(floor_of(open), None, "{open}");
        }
    }

    #[test]
    fn every_tree_bush_and_stump_has_a_floor_of_its_kind() {
        let mat = |m: &str| kind_floor(m).map(|s| s.material.rsplit('\\').next().unwrap().to_string());
        assert_eq!(mat(r"dz\plants\bush\b_CorylusAvellana_2s.p3d").as_deref(), Some("cp_broadleaf_sparse1.rvmat"));
        assert_eq!(mat("b_PiceaAbies_1fb").as_deref(), Some("cp_conifer_common2.rvmat"));
        assert_eq!(mat("d_PinusSylvestris_fallenb").as_deref(), Some("cp_conifer_common1.rvmat"));
        assert_eq!(mat("t_PiceaAbies_1s").as_deref(), Some("cp_conifer_common2.rvmat"));
        assert_eq!(mat("t_QuercusRobur_2f").as_deref(), Some("cp_broadleaf_dense1.rvmat"));
        assert_eq!(mat("t_PiceaAbies_2s_winter").as_deref(), Some("sakhal_snow_forest.rvmat"));
        for none in ["p_urtica", "c_grass", "t", "t_2s", "misc_box"] {
            assert_eq!(kind_floor(none), None, "{none}");
        }
    }

    #[test]
    fn each_project_gets_its_own_forest_floor() {
        // The vanilla surface itself when the project has it.
        let chernarus = vec![layer("grass", "cp_grass"), layer("needles", "cp_conifer_common1"), layer("spruce", "cp_conifer_common2"), layer("leaves", "cp_broadleaf_dense1")];
        assert_eq!(floor_layer(&chernarus, "t_PiceaAbies_3f"), Some(2));
        assert_eq!(floor_layer(&chernarus, "t_PinusSylvestris_3f"), Some(1));
        // Another of the same kind when it lacks it.
        assert_eq!(floor_layer(&chernarus, "t_LarixDecidua_3f"), Some(1));
        assert_eq!(floor_layer(&chernarus, "t_BetulaPendula_3f"), Some(3));
        // Livonia's floors, and layers named by the user.
        let livonia = vec![layer("en_grass1", "en_grass1"), layer("en_forest_dec", "en_forest_dec"), layer("en_forest_con", "en_forest_con")];
        assert_eq!(floor_layer(&livonia, "t_PiceaAbies_3f"), Some(2));
        assert_eq!(floor_layer(&livonia, "t_FagusSylvatica_3f"), Some(1));
        let own = vec![SurfaceLayer { name: "forest_con".into(), texture: r"mymap\data\l1_ca.paa".into(), material: String::new(), color: [0; 3] }];
        assert_eq!(floor_layer(&own, "t_PiceaAbies_2f"), Some(0));
        assert_eq!(floor_layer(&own, "t_PiceaAbies_2s"), None);
        assert_eq!(floor_layer(&[layer("grass", "cp_grass")], "t_PiceaAbies_3f"), None);
    }

    #[test]
    fn explicit_map_style_matches_only_that_maps_surfaces() {
        let chernarus = vec![layer("conifer", "cp_conifer_common1"), layer("broadleaf", "cp_broadleaf_dense1")];
        let cp = kind_floors_for_style(&chernarus, &[], "ChernarusPlus", PlantFloorStyle::Chernarus);
        assert_eq!(cp.conifer.ok(), Some(0));
        assert_eq!(cp.broadleaf.ok(), Some(1));
        let liv = kind_floors_for_style(&chernarus, &[], "ChernarusPlus", PlantFloorStyle::Livonia);
        assert_eq!(liv.conifer.err().map(|s| s.material), Some(r"dz\surfaces_bliss\data\terrain\en_forest_con.rvmat".to_string()));
        assert_eq!(liv.broadleaf.err().map(|s| s.material), Some(r"dz\surfaces_bliss\data\terrain\en_forest_dec.rvmat".to_string()));
        let snow = kind_floors_for_style(&chernarus, &[], "ChernarusPlus", PlantFloorStyle::SakhalSnow);
        assert_eq!(snow.conifer.err().map(|s| s.material), Some(r"dz\surfaces_sakhal\data\terrain\sakhal_snow_forest.rvmat".to_string()));
        assert_eq!(snow.broadleaf.err().map(|s| s.material), Some(r"dz\surfaces_sakhal\data\terrain\sakhal_snow_forest.rvmat".to_string()));
        let by_orig = kind_floors_for_style(&chernarus, &[], "ChernarusPlus", PlantFloorStyle::ByPlantOrigin);
        assert_eq!(by_orig.of(r"dz\plants\tree\t_PiceaAbies_3f.p3d").and_then(|r| r.as_ref().ok().copied()), Some(0));
        assert_eq!(by_orig.of(r"dz\plants\tree\t_FagusSylvatica_3f.p3d").and_then(|r| r.as_ref().ok().copied()), Some(1));
        assert_eq!(
            by_orig.of(r"dz\plants_bliss\tree\t_PiceaAbies_3f.p3d").and_then(|r| r.as_ref().err()).map(|s| s.material.as_str()),
            Some(r"dz\surfaces_bliss\data\terrain\en_forest_con.rvmat"),
        );
        assert_eq!(
            by_orig.of(r"dz\plants_sakhal\latefall\b_CorylusAvellana_2s.p3d").and_then(|r| r.as_ref().err()).map(|s| s.material.as_str()),
            Some(r"dz\surfaces_sakhal\data\terrain\sakhal_forest_birch.rvmat"),
        );
        assert_eq!(
            by_orig.of(r"dz\plants_sakhal\winter\t_PiceaAbies_3f_winter.p3d").and_then(|r| r.as_ref().err()).map(|s| s.material.as_str()),
            Some(r"dz\surfaces_sakhal\data\terrain\sakhal_snow_forest.rvmat"),
        );
        assert_eq!(
            by_orig.of(r"dz\plants_takistan\tree\t_PinusBrutia_2s.p3d").and_then(|r| r.as_ref().err()).map(|s| s.material.as_str()),
            Some(r"dz\surfaces_takistan\data\terrain\nasdara_forest_pine.rvmat"),
        );
        assert_eq!(
            by_orig.of(r"dz\plants_takistan\tree\t_OleaEuropaea_2s.p3d").and_then(|r| r.as_ref().err()).map(|s| s.material.as_str()),
            Some(r"dz\surfaces_takistan\data\terrain\nasdara_grass_dry.rvmat"),
        );
    }

    /// The suggested surfaces are files of the game (skipped without the work drive).
    #[test]
    fn floors_are_surfaces_of_the_game() {
        if !std::path::Path::new(r"P:\dz\surfaces").is_dir() {
            return;
        }
        for m in ["t_PiceaAbies_3f", "t_PinusSylvestris_3f", "t_LarixDecidua_3f", "t_FagusSylvatica_1f", "t_FagusSylvatica_3f", "t_PiceaAbies_3f_winter"] {
            let s = floor_of(m).unwrap();
            assert!(std::path::Path::new(r"P:\").join(&s.material).is_file(), "{}", s.material);
        }
    }
}
