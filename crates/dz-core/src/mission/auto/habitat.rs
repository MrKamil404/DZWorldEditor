//! Where animals live: habitat presets that say where the territories of an animal lie and
//! where each of its zones goes. Every animal of the game has one by default, and an animal of
//! a mod or another map can be given any of them.
//!
//! What the presets follow, from field studies of the real animals:
//!
//! * Red deer: open deciduous and mixed woodland; they rest under cover and feed on meadows,
//!   fields and forest gaps, mostly near the forest edge
//!   (<https://www.wildlifeonline.me.uk/animals/article/red-deer-habitat>,
//!   <https://link.springer.com/article/10.1007/s10344-006-0027-5>).
//! * Roe deer: a mix of woods and farmland; they keep to the woods and their edges, young
//!   forest and hedgerows, and feed on the open land next to them
//!   (<https://pmc.ncbi.nlm.nih.gov/articles/PMC6934308>).
//! * Wild boar: deciduous forest first, near water, where they bathe and wallow; fields only
//!   for a while (<https://www.wildlifeonline.me.uk/animals/species/wild-boar>).
//! * Wolves: forest and cover away from people, settlements and roads
//!   (<https://phys.org/news/2023-11-wolves-recolonized-germany-future.pdf>).
//! * Brown bears: remote forest in rugged, high, steep country
//!   (<https://www.euronatur.org/en/what-we-do/endangered-species/bear/fact-sheet-brown-bear>).
//! * Hares: open farmland and grassland with hedgerows and field margins
//!   (<https://www.wildlifetrusts.org/node/44>).
//! * Foxes: edges of scrub, woodland and farmland, not dense forest
//!   (<https://www.wildlifeonline.me.uk/animals/article/red-fox-habitat>).
//! * Mouflon: open, stony, mountain ground and rock faces
//!   (<https://www.wikipedia.org/wiki/Ovis_musimon>). Reindeer: open tundra and sparse
//!   woods (<https://www.wildlifeonline.me.uk/animals/species/reindeer>).
//! * Cattle graze the pastures round farms and villages, sheep and goats the hills, pigs
//!   and hens stay at the farmyards.
use super::Spot;

/// Where an animal lives. Each kind of place lists where to look, the first that the map has
/// near the territory wins.
#[derive(Clone, Copy, Debug)]
pub struct Habitat {
    /// Kept in the settings.
    pub id: &'static str,
    /// Shown in the editor.
    pub label: &'static str,
    /// Shown when hovering it.
    pub about: &'static str,
    /// Where the middle of a territory lies.
    pub home: &'static [Spot],
    /// How far the middle lies from towns and villages, in metres.
    pub town: (f32, f32),
    /// Where the zones to feed go: `Graze`, `HuntingGround` and the one zone of hens, hares
    /// and foxes.
    pub feed: &'static [Spot],
    /// Where the zones to rest go.
    pub rest: &'static [Spot],
    /// Its numbers follow the forest of the map rather than its land.
    pub forest: bool,
}

const fn h(id: &'static str, label: &'static str, about: &'static str, home: &'static [Spot], town: (f32, f32), feed: &'static [Spot], rest: &'static [Spot], forest: bool) -> Habitat {
    Habitat { id, label, about, home, town, feed, rest, forest }
}

const FAR: f32 = f32::MAX;

pub const HABITATS: [Habitat; 15] = [
    h("forest_edge", "Forest and its edge", "Rest in the forest, feed on the meadows at its edge. Red deer.", &[Spot::Forest], (500.0, FAR), &[Spot::ForestEdge, Spot::Mosaic], &[Spot::Forest], true),
    h("woods_fields", "Woods and fields", "Small woods, hedges and the fields round them. Roe deer.", &[Spot::Forest, Spot::Scrub], (300.0, FAR), &[Spot::Mosaic, Spot::ForestEdge], &[Spot::Forest, Spot::Scrub], true),
    h("forest_water", "Forest by water", "Forest near ponds, lakes and rivers, feeding at its edge. Wild boar.", &[Spot::WetForest, Spot::Forest], (400.0, FAR), &[Spot::ForestEdge, Spot::Forest], &[Spot::WetForest, Spot::Forest], true),
    h("remote_forest", "Remote forest", "Deep forest far from towns and roads, hunting over wild land. Wolves.", &[Spot::DeepForest, Spot::Forest], (1000.0, FAR), &[Spot::Remote, Spot::Wild], &[Spot::DeepForest, Spot::Forest], true),
    h("mountain_forest", "Mountain forest", "High, steep forest far from people. Bears.", &[Spot::HighForest, Spot::DeepForest, Spot::Forest], (1000.0, FAR), &[Spot::HighForest, Spot::Forest], &[Spot::HighForest, Spot::DeepForest, Spot::Forest], true),
    h("pasture", "Pastures by villages", "Meadows near villages and farms. Cattle.", &[Spot::Open], (100.0, 900.0), &[Spot::Open], &[Spot::Open], false),
    h("hill_pasture", "Hill pastures", "Open hills and sloping meadows not far from villages. Sheep and goats.", &[Spot::Hills, Spot::Open], (50.0, 1500.0), &[Spot::Hills, Spot::Open], &[Spot::Hills, Spot::Open], false),
    h("farmyard", "Farmyards", "Open ground round the houses of villages and farms. Pigs.", &[Spot::Yard, Spot::Open], (0.0, 300.0), &[Spot::Yard, Spot::Open], &[Spot::Yard, Spot::Open], false),
    h("village", "In villages", "Among the houses. Hens.", &[Spot::Houses], (0.0, 100.0), &[Spot::Houses], &[Spot::Houses], false),
    h("fields", "Fields and meadows", "Open farmland and grassland away from towns. Hares.", &[Spot::Open], (100.0, FAR), &[Spot::Open], &[Spot::Open], false),
    h("edges", "Edges and scrub", "Forest edges, bushes and hedges. Foxes.", &[Spot::ForestEdge, Spot::Scrub], (200.0, FAR), &[Spot::ForestEdge, Spot::Scrub], &[Spot::Scrub, Spot::ForestEdge], false),
    h("highland", "Rocky highland", "High, steep ground with few trees. Mouflons, wild goats, chamois.", &[Spot::Highland, Spot::Hills], (500.0, FAR), &[Spot::Highland, Spot::Hills], &[Spot::Highland, Spot::Hills], false),
    h("open_country", "Open country", "Wide open land with sparse woods, far from towns. Reindeer, bison.", &[Spot::Open, Spot::Scrub], (1000.0, FAR), &[Spot::Open, Spot::Scrub], &[Spot::Scrub, Spot::Forest, Spot::Open], false),
    h("wetland", "Riverbanks and wetlands", "Flat land by ponds, lakes and rivers. Monitor lizards, beavers, ducks.", &[Spot::Wetland], (300.0, FAR), &[Spot::Wetland], &[Spot::Wetland], false),
    h("town_edge", "Edges of towns", "Yards and waste ground round towns and villages. Stray dogs.", &[Spot::Yard, Spot::Houses], (0.0, 600.0), &[Spot::Yard, Spot::Open], &[Spot::Scrub, Spot::ForestEdge, Spot::Yard], false),
];

/// The habitat of an id, or none for an id this version does not know.
pub fn get(id: &str) -> Option<&'static Habitat> {
    HABITATS.iter().find(|h| h.id == id)
}

/// A guess at the habitat of an animal of a mod from its name.
pub fn guess(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    let has = |w: &[&str]| w.iter().any(|k| n.contains(k));
    Some(if has(&["mouflon", "muflon", "ibex", "chamois", "mountaingoat", "mountain_goat", "argali"]) {
        "highland"
    } else if has(&["reindeer", "caribou", "bison", "elk", "moose", "musk"]) {
        "open_country"
    } else if has(&["monitor", "lizard", "croc", "gator", "beaver", "otter", "duck", "goose", "frog", "turtle"]) {
        "wetland"
    } else if has(&["dog", "cat", "rat"]) {
        "town_edge"
    } else if has(&["lynx", "wolverine"]) {
        "remote_forest"
    } else if has(&["bear"]) {
        "mountain_forest"
    } else if has(&["wolf", "wolves"]) {
        "remote_forest"
    } else if has(&["boar", "hog"]) {
        "forest_water"
    } else if has(&["roe"]) {
        "woods_fields"
    } else if has(&["deer", "stag", "hind"]) {
        "forest_edge"
    } else if has(&["sheep", "goat", "ram"]) {
        "hill_pasture"
    } else if has(&["fox", "badger"]) {
        "edges"
    } else if has(&["cow", "cattle", "bull", "horse", "oxen"]) {
        "pasture"
    } else if has(&["pig"]) {
        "farmyard"
    } else if has(&["hen", "chicken", "rooster"]) {
        "village"
    } else if has(&["hare", "rabbit"]) {
        "fields"
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_guesses_known() {
        for (i, a) in HABITATS.iter().enumerate() {
            assert!(HABITATS.iter().skip(i + 1).all(|b| b.id != a.id), "{}", a.id);
            assert!(!a.home.is_empty() && !a.feed.is_empty() && !a.rest.is_empty());
        }
        for name in ["Mouflon", "Reindeer", "Zone_Monitor", "Dog", "BearBrown"] {
            assert!(guess(name).and_then(get).is_some(), "{name}");
        }
        assert_eq!(guess("Mouflon"), Some("highland"));
        assert_eq!(guess("Reindeer"), Some("open_country"));
        assert_eq!(guess("AmbientFox"), Some("edges"));
        assert_eq!(guess("Something"), None);
    }
}
