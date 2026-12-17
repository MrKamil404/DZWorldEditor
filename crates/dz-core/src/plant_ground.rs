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

/// The surface under a tree of model `model` (a path or a name, with or without `.p3d`) in the
/// vanilla maps; `None` for what stands on open ground, such as lone trees and bushes.
pub fn floor_of(model: &str) -> Option<SurfaceRef> {
    let file = model.rsplit(['\\', '/']).next().unwrap_or(model).to_ascii_lowercase();
    let file = file.strip_suffix(".p3d").unwrap_or(&file);
    let parts: Vec<&str> = file.split('_').collect();
    if parts.len() < 3 || parts[0] != "t" {
        return None;
    }
    let (genus, shape) = (parts[1], parts[2]);
    // The size, then the shape: f of a forest, s of a lone tree, w of a wide one, d of a dead one.
    let digits = shape.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || !shape[digits..].starts_with('f') {
        return None;
    }
    let size: u32 = shape[..digits].parse().unwrap_or(1);
    if parts[3..].iter().any(|p| matches!(*p, "winter" | "frozen" | "snow")) {
        return Some(surface("Snowy forest", r"dz\surfaces_sakhal\data\terrain\sakhal_snow_forest.rvmat", SNOW_WORDS));
    }
    let terrain = |name: &str| format!(r"dz\surfaces\data\terrain\{name}.rvmat");
    if CONIFERS.iter().any(|g| genus.starts_with(g)) {
        let name = if genus.starts_with("pinus") {
            "cp_conifer_common1"
        } else if genus.starts_with("larix") {
            "cp_conifer_moss1"
        } else {
            "cp_conifer_common2"
        };
        return Some(surface("Conifer forest floor", &terrain(name), CONIFER_WORDS));
    }
    let name = if size <= 1 || genus.starts_with("betula") { "cp_broadleaf_sparse1" } else { "cp_broadleaf_dense1" };
    Some(surface("Deciduous forest floor", &terrain(name), BROADLEAF_WORDS))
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
