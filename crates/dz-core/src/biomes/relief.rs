//! The shape of the land of each biome, for the Realistic terrain generator.
//!
//! A biome does not bring steps of its own. It says how much of each step its land takes: hills
//! a tenth as high in a swamp, sharp crests and little soil in the Alps. The numbers of the
//! built-in biomes follow what such land looks like:
//!
//! - High mountains: slopes of 25 to 30° on average, thin soil, sharp crests, narrow floors.
//! - Old uplands (Chernarus): the same valleys, lower and rounded by soil that creeps down.
//! - Lowlands (Livonia, taiga): low swells of moraine, wide flat floors, shallow basins.
//! - Steppe: a high plain worn flat, cut by gullies and dry valleys with clear edges.
//! - Desert: benches of bare rock, few rivers, and dunes on the flat ground between them.
//! - Swamp: almost flat, with shallow basins where the water stands.
use serde::{Deserialize, Serialize};

/// How the steps of the Realistic terrain generator work in a biome. 1 is as in the step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BiomeRelief {
    /// Times the height of the hills and how fast the land rises inland.
    pub height: f32,
    /// Times how hard the rivers cut.
    pub rivers: f32,
    /// Times how much soil creeps down and rounds the slopes.
    pub creep: f32,
    /// Times the width of the flat valley floors.
    pub floors: f32,
    /// Times how much the crests are sharpened.
    pub crests: f32,
    /// Times how much of the terraces of hard rock shows.
    pub benches: f32,
    /// Times the small bumps of the Detail step.
    pub roughness: f32,
    /// Height of sand dunes on flat ground, in metres; 0 for none.
    pub dunes: f32,
    /// Depth of shallow basins on flat ground where water stands, in metres; 0 for none.
    pub hollows: f32,
}

impl Default for BiomeRelief {
    fn default() -> Self {
        Self { height: 1.0, rivers: 1.0, creep: 1.0, floors: 1.0, crests: 1.0, benches: 1.0, roughness: 1.0, dunes: 0.0, hollows: 0.0 }
    }
}

/// The land of a built-in biome.
pub(super) fn built_in(name: &str) -> Option<BiomeRelief> {
    let r = |[height, rivers, creep, floors, crests, benches, roughness, dunes, hollows]: [f32; 9]| BiomeRelief { height, rivers, creep, floors, crests, benches, roughness, dunes, hollows };
    //                            height rivers creep floors crests benches rough dunes hollows
    const TABLE: [(&str, [f32; 9]); 12] = [
        ("Alpine mountains", [1.7, 1.2, 0.35, 0.6, 1.0, 0.0, 1.3, 0.0, 0.0]),
        ("Arctic and volcanic (Sakhal)", [1.35, 1.0, 0.6, 0.8, 0.8, 0.2, 1.2, 0.0, 0.0]),
        ("Winter forest", [0.75, 1.0, 1.1, 1.0, 0.4, 0.0, 0.9, 0.0, 0.0]),
        ("First snow (early winter)", [0.75, 1.0, 1.1, 1.0, 0.4, 0.0, 0.9, 0.0, 0.0]),
        ("Central Europe (Chernarus)", [0.7, 1.0, 1.2, 1.0, 0.3, 0.0, 0.9, 0.0, 0.0]),
        ("Mediterranean coast", [0.75, 1.1, 0.8, 0.8, 0.6, 0.15, 1.0, 0.0, 0.0]),
        ("Summer countryside (Livonia)", [0.28, 0.8, 1.6, 1.4, 0.0, 0.0, 0.7, 0.0, 0.4]),
        ("Taiga in late autumn", [0.25, 0.7, 1.6, 1.4, 0.0, 0.0, 0.8, 0.0, 1.0]),
        ("Dry steppe", [0.22, 1.0, 1.4, 1.0, 0.0, 0.25, 0.5, 0.0, 0.0]),
        ("Dry steppe (Chernarus and Livonia)", [0.22, 1.0, 1.4, 1.0, 0.0, 0.0, 0.5, 0.0, 0.0]),
        ("Desert and steppe (Takistan)", [0.25, 0.8, 1.0, 1.3, 0.3, 0.25, 0.6, 7.0, 0.0]),
        ("Swamp", [0.05, 0.3, 2.0, 2.0, 0.0, 0.0, 0.4, 0.0, 1.2]),
    ];
    TABLE.iter().find(|(n, _)| *n == name).map(|(_, v)| r(*v))
}
