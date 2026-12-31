//! Villages, small towns and cities: streets laid from the game's road parts, buildings that
//! face them, and what stands round the buildings.
//!
//! What a place looks like was measured on Chernarus and Livonia
//! (`examples/settlement_survey.rs`):
//!
//! * Which side of a building is its front cannot be read from its model, so `data.rs` keeps for
//!   every building of the game the sides it turns to the road on those maps.
//! * Homes stand 2 to 9 m from the road, square to it to within 3 degrees. In a village 5 to
//!   43 m are left between two of them, half of the time under 16 m; in the middle of a city
//!   the walls touch.
//! * The houses of a city block (`houseblock_*`) join at walls that are not at the ends of their
//!   boxes. The way from the origin to each shared wall is always the same, see
//!   [`data::TERRACES`].
//! * Side streets are not joined to the main one with crossroad models: they begin with their
//!   end piece at the edge of the main road. Livonia has no crossroad models at all.
//! * Sheds stand 4 to 6 m from the house, square to it, with the door towards it. Fences run
//!   about 2 m from the edge of the road. Lamps stand 30 m apart, poles 28 to 32 m.
//! * Yards are mown grass, the roadside is dirt or gravel, and the middle of a city concrete.
use crate::footprint::Point;
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::world::World;
use crate::Job;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

mod backyards;
mod blocks;
mod bridges;
mod corners;
pub mod data;
mod estates;
mod industrial;
mod market;
mod parks;
mod pavements;
mod scattered;
mod second_row;
mod services;
mod plots;
pub mod prefabs;
mod rows;
mod store;
mod streets;
mod street_side;
mod surroundings;
mod water;
#[cfg(test)]
mod tests;
mod yards;

pub use crate::owned::LaidRoad as TownRoad;
pub use store::{copy_for, put, Put};

/// The map whose buildings, roads and fences a preset takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TownRegion {
    Livonia,
    Sakhal,
    /// Both maps lie in the same country: the buildings and fences of the two together.
    ChernarusSakhal,
    #[default]
    #[serde(other)]
    Chernarus,
}

impl TownRegion {
    pub const ALL: [TownRegion; 4] = [TownRegion::Chernarus, TownRegion::Sakhal, TownRegion::ChernarusSakhal, TownRegion::Livonia];
    pub fn name(self) -> &'static str {
        match self {
            TownRegion::Chernarus => "Chernarus",
            TownRegion::Livonia => "Livonia",
            TownRegion::Sakhal => "Sakhal",
            TownRegion::ChernarusSakhal => "Chernarus and Sakhal",
        }
    }
}

/// How big a place a preset makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TownSize {
    Hamlet,
    SmallTown,
    City,
    #[default]
    #[serde(other)]
    Village,
}

impl TownSize {
    pub const ALL: [TownSize; 4] = [TownSize::Hamlet, TownSize::Village, TownSize::SmallTown, TownSize::City];
    pub fn name(self) -> &'static str {
        match self {
            TownSize::Hamlet => "Hamlet",
            TownSize::Village => "Village",
            TownSize::SmallTown => "Small town",
            TownSize::City => "City",
        }
    }
}

/// How the streets run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TownLayout {
    /// One long street with a few short lanes.
    Linear,
    /// Blocks between streets that cross at right angles.
    Grid,
    /// Streets that branch off one another and follow the land.
    #[default]
    #[serde(other)]
    Branching,
}

impl TownLayout {
    pub const ALL: [TownLayout; 3] = [TownLayout::Linear, TownLayout::Branching, TownLayout::Grid];
    pub fn name(self) -> &'static str {
        match self {
            TownLayout::Linear => "Along one street",
            TownLayout::Branching => "Branching streets",
            TownLayout::Grid => "Blocks",
        }
    }
}

/// The side of a model that is turned to the road.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TownFront {
    North,
    East,
    South,
    West,
    /// As on the game's own maps; for other models the side with the most doors.
    #[default]
    #[serde(other)]
    Auto,
}

impl TownFront {
    pub const ALL: [TownFront; 5] = [TownFront::Auto, TownFront::North, TownFront::East, TownFront::South, TownFront::West];
    pub fn name(self) -> &'static str {
        match self {
            TownFront::Auto => "Automatic",
            TownFront::North => "North",
            TownFront::East => "East",
            TownFront::South => "South",
            TownFront::West => "West",
        }
    }
    pub fn is_auto(&self) -> bool {
        *self == TownFront::Auto
    }
    /// Which side it is: 0 north (+z), 1 east (+x), 2 south, 3 west.
    pub fn side(self) -> Option<usize> {
        match self {
            TownFront::Auto => None,
            TownFront::North => Some(0),
            TownFront::East => Some(1),
            TownFront::South => Some(2),
            TownFront::West => Some(3),
        }
    }
}

/// What a building is for, and so where and how many of it are placed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TownRole {
    /// Joined to its neighbours in a row.
    Terrace,
    /// Joined to a row in each of the two streets that meet at its corner.
    TerraceCorner,
    /// A block of flats.
    Flats,
    Shop,
    /// A stand by the pavement.
    Kiosk,
    Pub,
    Church,
    Clinic,
    Police,
    FireStation,
    School,
    Office,
    Garage,
    /// With its pumps and roof on the main road.
    PetrolStation,
    /// Buildings of farms on the edge of the place.
    Farm,
    /// Halls and workshops of a factory round a yard.
    Works,
    /// The open square in the middle, or what stands in the middle of it.
    Square,
    /// Any other place there are only a few of: a playground, a market, a memorial.
    Other,
    /// A house on its own plot.
    #[default]
    #[serde(other)]
    Home,
}

impl TownRole {
    pub const ALL: [TownRole; 19] = [
        TownRole::Home, TownRole::Terrace, TownRole::TerraceCorner, TownRole::Flats, TownRole::Shop, TownRole::Kiosk, TownRole::Pub, TownRole::Church,
        TownRole::Clinic, TownRole::Police, TownRole::FireStation, TownRole::School, TownRole::Office, TownRole::PetrolStation, TownRole::Garage, TownRole::Farm,
        TownRole::Works, TownRole::Square, TownRole::Other,
    ];
    /// What a prefab can be, see [`prefabs`]. Terraced houses share their walls with their
    /// neighbours, so they have no plots of their own.
    pub fn for_prefabs() -> impl Iterator<Item = TownRole> {
        Self::ALL.into_iter().filter(|r| !matches!(r, TownRole::Terrace | TownRole::TerraceCorner))
    }
    /// What a kind made by the user can be treated like, see [`TownGroup`].
    pub fn for_groups() -> impl Iterator<Item = TownRole> {
        Self::COUNTED.into_iter().filter(|r| !matches!(r, TownRole::Farm | TownRole::Works | TownRole::PetrolStation))
    }
    /// The roles placed by number instead of filling the streets.
    pub const COUNTED: [TownRole; 14] = [
        TownRole::Shop, TownRole::Kiosk, TownRole::Pub, TownRole::Church, TownRole::Clinic, TownRole::Police,
        TownRole::FireStation, TownRole::School, TownRole::Office, TownRole::PetrolStation, TownRole::Garage, TownRole::Farm, TownRole::Works, TownRole::Other,
    ];
    /// The roads buildings of this kind usually stand along, see [`TownBuilding::roads`].
    pub fn usual_roads(self) -> [bool; 3] {
        match self {
            TownRole::Home | TownRole::Garage | TownRole::Farm | TownRole::Church | TownRole::Pub | TownRole::Other => [true; 3],
            _ => [true, true, false],
        }
    }
    /// Whether several buildings of it stand round one yard, on one plot.
    pub fn has_yard(self) -> bool {
        matches!(self, TownRole::Farm | TownRole::Works)
    }
    pub fn name(self) -> &'static str {
        match self {
            TownRole::Home => "House",
            TownRole::Terrace => "Terraced house",
            TownRole::TerraceCorner => "Corner house",
            TownRole::Flats => "Block of flats",
            TownRole::Shop => "Shop",
            TownRole::Kiosk => "Kiosk",
            TownRole::Pub => "Pub",
            TownRole::Church => "Church",
            TownRole::Clinic => "Clinic",
            TownRole::Police => "Police station",
            TownRole::FireStation => "Fire station",
            TownRole::School => "School",
            TownRole::Office => "Offices",
            TownRole::Garage => "Garages",
            TownRole::PetrolStation => "Petrol station",
            TownRole::Farm => "Farm",
            TownRole::Works => "Factory",
            TownRole::Square => "Town square",
            TownRole::Other => "Other place",
        }
    }
}

/// A building the place is made of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownBuilding {
    pub model: String,
    /// A plot or a place laid out by hand, in place of the model. A copy of the one in the
    /// library, so the map holds all it needs; see [`TownGen::take_newer_prefabs`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefab: Option<Box<crate::library::Prefab>>,
    pub role: TownRole,
    /// The kind of the user it belongs to, see [`TownGroup`]. Its `role` is then the one that
    /// kind is treated like.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    pub weight: f32,
    /// Where it may stand: in the middle of the place, round it, and on the edge.
    pub zones: [bool; 3],
    /// Along which roads it may stand: main streets, side streets, and lanes and dirt roads.
    pub roads: [bool; 3],
    pub front: TownFront,
}

impl Default for TownBuilding {
    fn default() -> Self {
        Self { model: String::new(), prefab: None, role: TownRole::Home, group: None, weight: 1.0, zones: [true; 3], roads: [true; 3], front: TownFront::Auto }
    }
}

/// A kind of building or place the user made: it has a number of its own and is placed like one
/// of the kinds there are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownGroup {
    pub id: u32,
    pub name: String,
    pub count: u32,
    /// Where it stands, whether it has a car park and what stands round it.
    pub like: TownRole,
}

impl Default for TownGroup {
    fn default() -> Self {
        Self { id: 0, name: String::new(), count: 1, like: TownRole::Other }
    }
}

/// What carries a street over a river.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TownBridgeKind {
    /// The street ends on the bank.
    None,
    /// A stretch of generated road on a bridge.
    Generated,
    /// Pieces of a bridge of the game.
    #[default]
    #[serde(other)]
    Game,
}

impl TownBridgeKind {
    pub const ALL: [TownBridgeKind; 3] = [TownBridgeKind::Game, TownBridgeKind::Generated, TownBridgeKind::None];
    pub fn name(self) -> &'static str {
        match self {
            TownBridgeKind::None => "No bridges",
            TownBridgeKind::Generated => "Generated bridge",
            TownBridgeKind::Game => "Bridge of the game",
        }
    }
}

/// The bridges of one kind of street.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownBridge {
    pub kind: TownBridgeKind,
    /// The bridge of the game, from the work drive; empty takes one as wide as the road.
    pub model: String,
    /// The kind of generated bridge, one of [`crate::road_net::bridge::KINDS`] or a kit.
    pub style: String,
}

/// Bridges, which take the place to the other bank of a river.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownBridges {
    pub on: bool,
    /// Those of main streets, side streets, and lanes.
    pub roads: [TownBridge; 3],
    /// Most bridges in the whole place.
    pub most: u32,
    /// The longest one, in metres.
    pub longest: f32,
    /// Metres between two of them at least.
    pub apart: f32,
    /// Metres of walkway on both sides of generated ones.
    pub walk: f32,
}

impl Default for TownBridges {
    fn default() -> Self {
        let road = |style: &str| TownBridge { style: style.into(), ..Default::default() };
        Self { on: true, roads: [road("beams"), road("arches"), road("timber")], most: 3, longest: 80.0, apart: 140.0, walk: 1.2 }
    }
}

/// How the streets are laid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownStreets {
    pub layout: TownLayout,
    /// Roads that already run through the place become its main streets.
    pub use_roads: bool,
    /// How far, in metres, the main street may be led to join a road outside; 0 for no joining.
    pub link: f32,
    /// Direction of the main street in degrees from north; `None` follows the land.
    pub heading: Option<f32>,
    /// Road types of the main street, the side streets and the lanes.
    pub main_road: String,
    pub side_road: String,
    pub lane_road: String,
    /// Metres between two side streets on the same side.
    pub block: f32,
    /// Longest side street, in metres.
    pub length: f32,
    /// How much streets wind, 0..1.
    pub curves: f32,
    /// How square and alike the blocks are, 0..1: at 0 as in a town that grew by itself, at 1
    /// drawn with a ruler. Only for [`TownLayout::Grid`].
    pub regular: f32,
    /// How many main roads lead out of the place; the main street makes two of them.
    pub exits: u32,
    /// How many of the possible side streets are built, 0..1.
    pub branches: f32,
    /// Share of side streets that are lanes.
    pub lanes: f32,
    /// Share of streets that may end without joining another one.
    pub dead_ends: f32,
    /// Steepest street, in percent.
    pub max_grade: f32,
    /// Levels the ground under the streets.
    pub grade: bool,
    /// Side of the open square in the middle, in metres; 0 for none.
    pub square: f32,
    /// How often the town hall stands on it, 0..1. The square gets longer by its depth.
    pub town_hall: f32,
    pub bridges: TownBridges,
}

impl Default for TownStreets {
    fn default() -> Self {
        Self {
            layout: TownLayout::Branching, use_roads: true, link: 250.0, heading: None, main_road: "asf2".into(), side_road: "asf3".into(), lane_road: "mud".into(),
            block: 85.0, length: 190.0, curves: 0.5, regular: 1.0, exits: 2, branches: 0.7, lanes: 0.45, dead_ends: 0.6, max_grade: 12.0, grade: true, square: 0.0, town_hall: 0.85, bridges: TownBridges::default(),
        }
    }
}

/// How buildings stand along the streets in one part of the place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownZone {
    /// Metres between the edge of the road and the front of a building, from and to.
    pub setback: [f32; 2],
    /// Metres left between two buildings, from and to.
    pub gap: [f32; 2],
    /// Share of plots left empty.
    pub empty: f32,
    /// Share of the blocks that have terraced houses, and of those the share they take whole.
    /// They stand on a half, on one side or on a corner of the others.
    pub terraces: f32,
    pub closed: f32,
    /// Share of the street fronts taken by blocks of flats.
    pub flats: f32,
}

impl Default for TownZone {
    fn default() -> Self {
        Self { setback: [2.0, 8.0], gap: [6.0, 36.0], empty: 0.08, terraces: 0.0, closed: 0.2, flats: 0.0 }
    }
}

fn default_church_cemetery() -> f32 { 0.65 }

/// How many buildings of each kind there are besides homes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownServices {
    pub shops: u32,
    pub kiosks: u32,
    pub pubs: u32,
    pub churches: u32,
    pub clinics: u32,
    pub police: u32,
    pub fire_stations: u32,
    pub schools: u32,
    pub offices: u32,
    pub garages: u32,
    pub petrol_stations: u32,
    pub farms: u32,
    /// Factories: halls and workshops round a fenced yard.
    pub works: u32,
    /// Parks with paths, benches and old trees.
    pub parks: u32,
    /// Standalone walled cemeteries laid out in rows with aisles and benches.
    #[serde(default)]
    pub cemeteries: u32,
    /// Share of churches that get a churchyard cemetery beside or behind them (0..1).
    #[serde(default = "default_church_cemetery")]
    pub church_cemetery: f32,
    /// Places of the kind [`TownRole::Other`].
    pub others: u32,
}

impl Default for TownServices {
    fn default() -> Self {
        Self {
            shops: 0, kiosks: 0, pubs: 0, churches: 0, clinics: 0, police: 0, fire_stations: 0, schools: 0,
            offices: 0, garages: 0, petrol_stations: 0, farms: 0, works: 0, parks: 0, cemeteries: 0,
            church_cemetery: default_church_cemetery(), others: 0,
        }
    }
}

/// Housing estates: blocks of flats on a lawn, with paths, a car park and a playground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownEstates {
    pub count: u32,
    /// Blocks of flats in one of them, from and to.
    pub blocks: [u32; 2],
    /// Share of them whose blocks stand freely at angles of their own. In the others they stand in
    /// straight rows.
    pub scattered: f32,
    /// Metres between the blocks, from and to; drawn for each estate.
    pub apart: [f32; 2],
    /// Share of them with rows of garages, and of their courts with a playground.
    pub garages: f32,
    pub playgrounds: f32,
    /// Paths of narrow pavement to the entrances.
    pub paths: bool,
    /// How many trees stand on the lawns, 0..1.
    pub trees: f32,
}

impl Default for TownEstates {
    fn default() -> Self {
        Self { count: 0, blocks: [4, 8], scattered: 0.45, apart: [22.0, 34.0], garages: 0.75, playgrounds: 0.9, paths: true, trees: 0.6 }
    }
}

/// The main profile of an industrial district.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TownIndustrialKind {
    /// Heavy factory halls, smokestack, silos/tanks, overhead pipes and power station.
    Factory,
    /// Warehouses, garages, parallel container lanes and truck parking yard.
    Logistics,
    /// Sawmill halls, open timber sheds, illuminant tower, lumber and board stacks.
    Sawmill,
    /// Picks a coherent profile per district or mixes halls, storage, tanks and containers.
    #[default]
    #[serde(other)]
    Mixed,
}

impl TownIndustrialKind {
    pub const ALL: [TownIndustrialKind; 4] = [TownIndustrialKind::Mixed, TownIndustrialKind::Factory, TownIndustrialKind::Logistics, TownIndustrialKind::Sawmill];
    pub fn name(self) -> &'static str {
        match self {
            TownIndustrialKind::Mixed => "Mixed",
            TownIndustrialKind::Factory => "Heavy factory",
            TownIndustrialKind::Logistics => "Logistics and containers",
            TownIndustrialKind::Sawmill => "Sawmill and timber yard",
        }
    }
}

/// Industrial districts on the edge of the place: fenced yards of aligned factory halls,
/// warehouses, smokestacks, tanks, container lanes, guardhouses and industrial details.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownIndustrial {
    /// How many industrial districts to build.
    pub count: u32,
    /// Profile of the districts.
    pub kind: TownIndustrialKind,
    /// Fewest and most main buildings (halls, workshops, garages, sheds) in each district.
    pub buildings: [u32; 2],
    /// Share of districts enclosed by an industrial wall with wide gates and a guardhouse.
    pub fenced: f32,
    /// Share of districts with smokestacks, large tanks, pipes or a transformer station.
    pub landmarks: f32,
    /// Density of organized shipping container yards, 0..1.
    pub containers: f32,
    /// Density of industrial yard details (pallets, boards, pipes, coils, lamps, grime), 0..1.
    pub details: f32,
    /// Density of trucks, trailers and heavy machinery wrecks, 0..1.
    pub trucks: f32,
}

impl Default for TownIndustrial {
    fn default() -> Self {
        Self {
            count: 0,
            kind: TownIndustrialKind::Mixed,
            buildings: [4, 7],
            fenced: 0.95,
            landmarks: 0.85,
            containers: 0.75,
            details: 0.85,
            trucks: 0.75,
        }
    }
}

impl TownServices {
    pub fn count_mut(&mut self, role: TownRole) -> Option<&mut u32> {
        Some(match role {
            TownRole::Shop => &mut self.shops,
            TownRole::Kiosk => &mut self.kiosks,
            TownRole::Pub => &mut self.pubs,
            TownRole::Church => &mut self.churches,
            TownRole::Clinic => &mut self.clinics,
            TownRole::Police => &mut self.police,
            TownRole::FireStation => &mut self.fire_stations,
            TownRole::School => &mut self.schools,
            TownRole::Office => &mut self.offices,
            TownRole::Garage => &mut self.garages,
            TownRole::PetrolStation => &mut self.petrol_stations,
            TownRole::Farm => &mut self.farms,
            TownRole::Works => &mut self.works,
            TownRole::Other => &mut self.others,
            TownRole::Home | TownRole::Terrace | TownRole::TerraceCorner | TownRole::Flats | TownRole::Square => return None,
        })
    }
    pub fn count(&self, role: TownRole) -> u32 {
        self.clone().count_mut(role).map_or(0, |n| *n)
    }
}

/// A kind of fence round plots.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownFence {
    pub model: String,
    pub weight: f32,
    /// Also stands on the side of the road.
    pub street: bool,
    /// The wicket on the path to the house, and the gate for cars where there is room for one;
    /// empty for none.
    pub gate: String,
    pub wide_gate: String,
}

fn default_fence_damage() -> f32 { 0.12 }
fn default_open_gates() -> f32 { 0.35 }
fn default_true() -> bool { true }
fn default_weeds() -> f32 { 0.5 }
fn default_driveways() -> f32 { 0.65 }

/// The plots round houses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownPlots {
    /// Plots of houses: metres from the road to the back, and along the road, both from and to.
    /// A width of 0 leaves it to the gaps between the houses.
    pub depth: [f32; 2],
    pub width: [f32; 2],
    /// Plots behind terraced houses. The houses of a row share them; with a width of 0 it is
    /// chosen for them.
    pub terraces: TownPlotSize,
    /// Plots of blocks of flats that stand on their own, and of shops and other services.
    pub flats: TownPlotSize,
    pub services: TownPlotSize,
    /// Share of plots with a fence, and of those the share that is also closed to the road.
    pub fenced: f32,
    pub front_fence: f32,
    pub fences: Vec<TownFence>,
    /// Those round shops, clinics and stations; with none in the list they get the usual ones.
    pub service_fences: Vec<TownFence>,
    /// Metres between the edge of the road and the fence.
    pub verge: f32,
    /// Share of the houses with another one behind them, at the end of a way of its own, where
    /// the land allows it.
    pub second_row: f32,
    /// Share of fence panels replaced by their damaged variant (`_d`, `_hole`).
    #[serde(default = "default_fence_damage")]
    pub fence_damage: f32,
    /// Share of plot gates and wickets left swung open.
    #[serde(default = "default_open_gates")]
    pub open_gates: f32,
    /// Use a decorative street-facing fence in front and a simpler wood/mesh fence on the sides
    /// and back of home plots.
    #[serde(default = "default_true")]
    pub dual_fence: bool,
}

/// How big the plots of one kind of building are, in metres, each from and to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownPlotSize {
    /// Along the road; 0 leaves it to what stands beside it.
    pub width: [f32; 2],
    /// From the road to the back.
    pub depth: [f32; 2],
}

impl Default for TownPlotSize {
    fn default() -> Self {
        Self { width: [0.0; 2], depth: [26.0, 48.0] }
    }
}

impl TownPlotSize {
    /// A width between the two, or `None` where it is left to the neighbours.
    pub fn wide(&self, share: f32) -> Option<f32> {
        let [a, b] = [self.width[0].min(self.width[1]), self.width[0].max(self.width[1])];
        (b > 1.0).then(|| a + (b - a) * share)
    }
    pub fn deep(&self, share: f32) -> f32 {
        let [a, b] = [self.depth[0].min(self.depth[1]), self.depth[0].max(self.depth[1])];
        a + (b - a) * share
    }
}

impl TownPlots {
    /// How big the plot of a kind of building is.
    pub fn size(&self, role: TownRole) -> TownPlotSize {
        match role {
            TownRole::Home => TownPlotSize { width: self.width, depth: self.depth },
            TownRole::Terrace | TownRole::TerraceCorner => self.terraces,
            TownRole::Flats => self.flats,
            // A farm is as wide as its yard.
            TownRole::Farm | TownRole::Works => TownPlotSize { width: [0.0; 2], depth: self.depth },
            _ => self.services,
        }
    }
}

impl Default for TownPlots {
    fn default() -> Self {
        let terraces = TownPlotSize { width: [22.0, 34.0], depth: [44.0, 74.0] };
        Self {
            depth: [26.0, 48.0], width: [0.0; 2], terraces, flats: Default::default(), services: Default::default(),
            fenced: 0.95, front_fence: 0.85, fences: Vec::new(), service_fences: Vec::new(), verge: 1.8, second_row: 0.0,
            fence_damage: default_fence_damage(), open_gates: default_open_gates(), dual_fence: true,
        }
    }
}

/// What stands in the yards: the share of yards that have it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownYards {
    pub sheds: f32,
    pub toilets: f32,
    pub animals: f32,
    pub gardens: f32,
    pub trees: f32,
    pub bushes: f32,
    pub wood: f32,
    pub seats: f32,
    pub tanks: f32,
    pub bins: f32,
    pub rubbish: f32,
    pub wrecks: f32,
    /// Share of the yards behind terraced houses that are courtyards for everyone: bins, cars, a
    /// sandbox and garages in place of the things of one household.
    pub courts: f32,
    /// Share of the rows of terraced houses that have small fenced gardens at the back of their
    /// yards, where these are long enough.
    pub back_gardens: f32,
    /// Share of the plots left empty that are grown over with bushes and trees.
    #[serde(default)]
    pub overgrown: f32,
    /// Weeds and tall herbs (`p_heracleum`, `p_urtica`) tucked along fences and kerbs.
    #[serde(default = "default_weeds")]
    pub weeds: f32,
    /// Footpath panels from the wicket to the door and kerbs along residential driveways.
    #[serde(default = "default_driveways")]
    pub driveways: f32,
    /// Optional building ivy density (0..1). Defaults to 0 so it does not double up with the
    /// dedicated Ivy generator when building a map with the planner.
    #[serde(default)]
    pub ivy: f32,
}

impl Default for TownYards {
    fn default() -> Self {
        Self {
            sheds: 0.75, toilets: 0.3, animals: 0.4, gardens: 0.35, trees: 0.7, bushes: 0.45, wood: 0.5, seats: 0.45,
            tanks: 0.2, bins: 0.5, rubbish: 0.12, wrecks: 0.12, courts: 0.75, back_gardens: 0.55, overgrown: 0.6,
            weeds: default_weeds(), driveways: default_driveways(), ivy: 0.0,
        }
    }
}

/// Car parks beside shops, pubs, stations and the like, and what stands round them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownCarParks {
    /// Share of these buildings with a car park, where there is room.
    pub share: f32,
    /// Fewest and most bays; between them the size of the building decides.
    pub bays: [u32; 2],
    /// Share of the bays a wreck stands in.
    pub cars: f32,
    /// Share of the big shops that stand back from the street behind their car park.
    pub in_front: f32,
    /// Kerbs round car parks and petrol stations on paved streets.
    pub kerbs: bool,
    /// How much stands round these buildings, 0..1: tables at pubs, pallets behind shops, fire
    /// engines, sandbags.
    pub details: f32,
    /// Surface of the car parks. Empty takes that of the middle of the place, or of the roadside
    /// along dirt roads.
    pub surface: String,
}

impl Default for TownCarParks {
    fn default() -> Self {
        Self { share: 0.7, bays: [3, 12], cars: 0.28, in_front: 0.7, kerbs: true, details: 0.8, surface: String::new() }
    }
}

/// The pavement along one kind of road.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TownPavement {
    None,
    Narrow,
    Wide,
    /// Wide in the middle of a town, narrow elsewhere.
    #[default]
    #[serde(other)]
    Auto,
}

impl TownPavement {
    pub const ALL: [TownPavement; 4] = [TownPavement::Auto, TownPavement::Wide, TownPavement::Narrow, TownPavement::None];
    pub fn name(self) -> &'static str {
        match self {
            TownPavement::Auto => "Automatic",
            TownPavement::Wide => "Wide",
            TownPavement::Narrow => "Narrow",
            TownPavement::None => "None",
        }
    }
}

/// The least and the most metres from the middle of a road to its kerb.
pub const KERB_FROM_MIDDLE: [f32; 2] = [1.0, 15.0];

/// Metres from the middle of a road of type `family` to the kerb of a pavement at its edge.
pub fn kerb_at_edge(catalog: &[dayz_road_tool::roads::CatalogPart], family: &str) -> f32 {
    streets::half_width(catalog, family) - pavements::OVER
}

fn default_street_parking_angles() -> [f32; 3] { [0.55, 0.25, 0.20] }
fn default_crossings() -> f32 { 0.8 }

/// What stands along the streets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownStreetSide {
    /// Metres between two power poles; 0 for none.
    pub pole_spacing: f32,
    pub pole: String,
    /// Stands in place of every third pole outside the edge of the place; empty for none.
    pub pole_lamp: String,
    /// Metres between two street lamps in the middle of the place; 0 for none.
    pub lamp_spacing: f32,
    pub lamp: String,
    pub bus_stops: u32,
    /// Hand pumps, which give water in the game.
    pub pumps: u32,
    /// Metres between two trees along the streets in the middle; 0 for none.
    pub tree_spacing: f32,
    /// Which parts of the place have pavements along their paved streets: the middle, round it,
    /// the edge.
    pub pavements: [bool; 3],
    /// Which pavement goes along main streets, side streets, and lanes and dirt roads.
    pub road_pavements: [TownPavement; 3],
    /// Metres from the middle of the road to the kerb, for the same kinds of road; 0 puts it at
    /// the edge of the road, however wide that is.
    pub pavement_from_middle: [f32; 3],
    /// A piece of a wide pavement, for the middle of towns, and of a narrow one. The corner that
    /// goes with it is found by its name.
    pub pavement: String,
    pub pavement_narrow: String,
    /// Wires between the poles.
    pub wires: bool,
    /// Share of street fronts with benches, bins, post boxes and notice boards.
    pub benches: f32,
    /// Cars parked at the kerb on every 100 m of the paved streets in the middle. Round it there
    /// are half as many.
    pub parked: f32,
    /// Share of paved central streets lined with a dedicated parking strip (parallel 0°,
    /// angled 45°, or perpendicular 90°) with the sidewalk smoothly stepped behind it.
    #[serde(default)]
    pub street_parking: f32,
    /// Relative weights for parallel (0°), angled (45°) and perpendicular (90°) street parking.
    #[serde(default = "default_street_parking_angles")]
    pub street_parking_angles: [f32; 3],
    /// Paints white bay divider lines inside roadside parking strips.
    #[serde(default)]
    pub street_parking_lines: bool,
    /// Share of roadside parking strips separated from the pavement by pedestrian railings instead
    /// of kerb borders.
    #[serde(default)]
    pub street_parking_railings: f32,
    /// Share of eligible sidewalk street locations (junctions, bus stops, schools, shops,
    /// hospitals, offices) that get a zebra crossing (`decal_crosswalk` + `sign_pedcrossing`).
    #[serde(default = "default_crossings")]
    pub crossings: f32,
    pub signs: bool,
}

impl Default for TownStreetSide {
    fn default() -> Self {
        Self {
            pole_spacing: 30.0, pole: data::POLES[0].into(), pole_lamp: data::POLES[1].into(), lamp_spacing: 0.0, lamp: data::path("lamp_city1").into(),
            pavements: [true, false, false], road_pavements: [TownPavement::Auto, TownPavement::Auto, TownPavement::None], pavement_from_middle: [0.0; 3], pavement: data::pavements(TownRegion::Chernarus)[0].clone(), pavement_narrow: data::pavements(TownRegion::Chernarus)[1].clone(), wires: true,
            bus_stops: 1, pumps: 1, tree_spacing: 0.0, benches: 0.4, parked: 0.0,
            street_parking: 0.0, street_parking_angles: default_street_parking_angles(), street_parking_lines: false, street_parking_railings: 0.0, crossings: default_crossings(), signs: true,
        }
    }
}

pub const DEFAULT_PAD_MARGIN: f32 = 0.2;
pub const DEFAULT_PAD_FALLOFF: f32 = 1.4;

fn default_pad_margin() -> f32 {
    DEFAULT_PAD_MARGIN
}

fn default_pad_falloff() -> f32 {
    DEFAULT_PAD_FALLOFF
}

/// What happens to the ground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownGround {
    /// Steepest ground a building is put on, in degrees.
    pub max_slope: f32,
    /// Levels the ground under buildings that would not stand level.
    pub flatten: bool,
    /// Extra flat margin around levelled building pads, in metres.
    #[serde(default = "default_pad_margin")]
    pub pad_margin: f32,
    /// Blend distance outside levelled building pads, in metres. Automatically clamped when
    /// another building or a road stands closer.
    #[serde(default = "default_pad_falloff")]
    pub pad_falloff: f32,
    /// Trees, bushes and grass models in the way of streets, buildings and yards are taken away.
    pub clear: bool,
    /// Paints the surfaces below.
    pub paint: bool,
    /// Surface of the yards, of the roadside and of the middle of the place. Empty finds one of
    /// the map's own by name.
    pub yard: String,
    pub roadside: String,
    pub middle: String,
    /// How many metres past the edge of a street (or the back of its pavement) the surface under
    /// it reaches on each side. 0 is as wide as the street, below 0 is narrower.
    pub past_road: f32,
    /// Surfaces nothing is built on or painted over, and whose trees stay: forest floors, for
    /// one.
    pub skip: Vec<String>,
}

impl Default for TownGround {
    fn default() -> Self {
        Self {
            max_slope: 14.0, flatten: true, pad_margin: DEFAULT_PAD_MARGIN, pad_falloff: DEFAULT_PAD_FALLOFF,
            clear: true, paint: true, yard: String::new(), roadside: String::new(), middle: String::new(), past_road: 0.0, skip: Vec::new(),
        }
    }
}

/// A village, a small town or a city.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TownGen {
    pub seed: u64,
    /// The preset the settings come from.
    pub region: TownRegion,
    pub size: TownSize,
    /// Metres from the middle to the edge, when the place is given by a point.
    pub radius: f32,
    /// How far from the middle to the edge the middle reaches, and the part round it, 0..1.
    pub middle: f32,
    pub outer: f32,
    pub streets: TownStreets,
    pub buildings: Vec<TownBuilding>,
    /// The middle, the part round it and the edge.
    pub zones: [TownZone; 3],
    pub services: TownServices,
    /// Kinds of buildings and places the user made.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<TownGroup>,
    pub estates: TownEstates,
    /// Industrial districts on the edge of the place.
    #[serde(default)]
    pub industrial: TownIndustrial,
    pub plots: TownPlots,
    pub yards: TownYards,
    pub car_parks: TownCarParks,
    pub street_side: TownStreetSide,
    pub ground: TownGround,
    /// Degrees buildings are turned off the line of the road at random.
    pub turn: f32,
    /// Share of the houses that stand clearly askew to the road, and by how many degrees at
    /// most. Neighbours are often turned alike.
    #[serde(default)]
    pub askew: f32,
    pub askew_by: f32,
}

impl Default for TownGen {
    fn default() -> Self {
        Self::preset(TownRegion::Chernarus, TownSize::Village)
    }
}

impl TownGen {
    /// The settings of a place like those of the game's map `region`.
    pub fn preset(region: TownRegion, size: TownSize) -> Self {
        let zone = |setback: [f32; 2], gap: [f32; 2], empty: f32, terraces: f32, flats: f32| TownZone { setback, gap, empty, terraces, flats, ..Default::default() };
        let roads = data::roads(region, size);
        let mut g = Self {
            seed: 1,
            region,
            size,
            radius: 220.0,
            middle: 0.3,
            outer: 0.75,
            streets: TownStreets { main_road: roads[0].into(), side_road: roads[1].into(), lane_road: roads[2].into(), ..Default::default() },
            buildings: data::buildings(region),
            zones: [zone([1.5, 6.0], [4.0, 20.0], 0.04, 0.0, 0.0), zone([2.0, 8.0], [6.0, 34.0], 0.08, 0.0, 0.0), zone([3.0, 12.0], [10.0, 46.0], 0.16, 0.0, 0.0)],
            services: TownServices { shops: 1, pubs: 1, churches: 1, farms: 1, ..Default::default() },
            groups: Vec::new(),
            estates: TownEstates::default(),
            industrial: TownIndustrial::default(),
            plots: TownPlots { fences: data::fences(region), service_fences: data::service_fences(region), ..Default::default() },
            yards: TownYards::default(),
            car_parks: TownCarParks::default(),
            street_side: TownStreetSide::default(),
            ground: TownGround::default(),
            turn: 4.0,
            askew: 0.3,
            askew_by: 22.0,
        };
        g.plots.second_row = 0.6;
        [g.street_side.pavement, g.street_side.pavement_narrow] = data::pavements(region);
        match size {
            TownSize::Hamlet => {
                g.street_side.pavements = [false; 3];
                g.radius = 120.0;
                g.streets = TownStreets { layout: TownLayout::Linear, branches: 0.4, lanes: 1.0, dead_ends: 1.0, length: 80.0, ..g.streets };
                g.services = TownServices { farms: 1, ..Default::default() };
                g.streets.bridges.most = 1;
                g.street_side.bus_stops = 0;
                g.car_parks = TownCarParks { share: 0.3, bays: [2, 5], ..g.car_parks };
                g.yards.sheds = 0.9;
            }
            TownSize::Village => {
                g.streets.bridges.most = 1;
                g.car_parks = TownCarParks { share: 0.6, bays: [3, 8], ..g.car_parks };
                g.streets = TownStreets { block: 76.0, length: 210.0, exits: 3, branches: 0.8, lanes: 0.4, dead_ends: 0.35, ..g.streets };
            }
            TownSize::SmallTown => {
                g.radius = 330.0;
                g.streets.bridges.most = 2;
                g.streets = TownStreets { block: 80.0, length: 260.0, curves: 0.45, exits: 3, branches: 0.9, lanes: 0.25, dead_ends: 0.25, square: 34.0, ..g.streets };
                g.zones = [zone([1.0, 4.0], [2.0, 12.0], 0.03, 0.85, 0.0), zone([2.0, 7.0], [5.0, 34.0], 0.16, 0.45, 0.0), zone([3.0, 10.0], [8.0, 46.0], 0.24, 0.05, 0.0)];
                g.services = TownServices { shops: 2, kiosks: 1, pubs: 1, churches: 1, clinics: 1, police: 1, fire_stations: 1, schools: 1, offices: 1, garages: 2, petrol_stations: 1, farms: 1, works: 0, parks: 1, cemeteries: 1, ..Default::default() };
                (g.turn, g.askew, g.plots.second_row) = (2.5, 0.25, 0.5);
                g.estates = TownEstates { count: 1, blocks: [2, 4], ..g.estates };
                g.industrial = TownIndustrial { count: 1, buildings: [3, 5], ..g.industrial };
                g.street_side = TownStreetSide { lamp_spacing: 30.0, pavements: [true, true, false], bus_stops: 2, pumps: 2, tree_spacing: 16.0, benches: 0.6, parked: 1.0, street_parking: 0.45, street_parking_lines: true, street_parking_railings: 0.45, ..g.street_side };
            }
            TownSize::City => {
                g.radius = 480.0;
                g.streets.bridges.most = 4;
                g.car_parks = TownCarParks { share: 0.85, bays: [4, 18], ..g.car_parks };
                g.streets = TownStreets { layout: TownLayout::Grid, block: 140.0, length: 700.0, curves: 0.45, exits: 4, branches: 0.78, lanes: 0.1, dead_ends: 0.28, square: 48.0, ..g.streets };
                // Measured on real towns: those of Poland and Bohemia grew by themselves, those of
                // Russia have more straight streets and even blocks.
                g.streets.regular = match region { TownRegion::Livonia => 0.15, TownRegion::Chernarus => 0.3, TownRegion::ChernarusSakhal => 0.45, TownRegion::Sakhal => 0.6 };
                g.streets.curves *= 1.2 - g.streets.regular;
                g.zones = [zone([1.0, 3.0], [1.0, 8.0], 0.03, 0.95, 0.0), zone([2.0, 7.0], [6.0, 42.0], 0.28, 0.6, 0.0), zone([3.0, 9.0], [8.0, 56.0], 0.36, 0.08, 0.0)];
                g.services = TownServices { others: 0, shops: 4, kiosks: 4, pubs: 2, churches: 1, clinics: 2, police: 1, fire_stations: 1, schools: 1, offices: 2, garages: 6, petrol_stations: 2, farms: 0, works: 2, parks: 3, cemeteries: 1, ..Default::default() };
                g.estates = TownEstates { count: match region { TownRegion::Sakhal => 6, TownRegion::ChernarusSakhal => 5, _ => 4 }, blocks: [4, 9], ..g.estates };
                g.industrial = TownIndustrial { count: 1, buildings: [5, 9], ..g.industrial };
                g.street_side = TownStreetSide { lamp_spacing: 30.0, pavements: [true; 3], bus_stops: 4, pumps: 3, tree_spacing: 14.0, benches: 0.7, parked: 1.8, street_parking: 0.6, street_parking_lines: true, street_parking_railings: 0.5, ..g.street_side };
                g.zones[0].closed = 0.3;
                (g.middle, g.outer) = (0.38, 0.78);
                g.turn = 1.0;
                (g.askew, g.plots.second_row) = (0.12, 0.6);
            }
        }
        if matches!(size, TownSize::Hamlet | TownSize::Village) {
            // A village has no hospital.
            g.buildings.retain(|b| !data::stem(&b.model).starts_with("city_hospital"));
        }
        // A map without terraced houses or blocks of flats asks for none.
        let has = |role| g.buildings.iter().any(|b| b.role == role && b.group.is_none());
        let (terraces, flats) = (has(TownRole::Terrace), has(TownRole::Flats));
        for z in &mut g.zones {
            if !terraces { z.terraces = 0.0; }
            if !flats { z.flats = 0.0; }
        }
        if !flats { g.estates.count = 0; }
        g
    }

    /// Whether a prefab of the library is among the buildings.
    pub fn has_prefab(&self, id: u64) -> bool {
        self.buildings.iter().any(|b| b.prefab.as_ref().is_some_and(|p| p.id == id))
    }

    /// Adds a prefab as what it says it is, or else as what its buildings are.
    pub fn add_prefab(&mut self, prefab: &crate::library::Prefab) {
        if self.has_prefab(prefab.id) {
            return;
        }
        let role = prefab.place.or_else(|| prefabs::guess(prefab)).unwrap_or(TownRole::Other);
        self.buildings.push(TownBuilding { prefab: Some(Box::new(prefab.clone())), ..Default::default() });
        self.set_kind(self.buildings.len() - 1, role, None);
    }

    /// Makes a building or a prefab of the place another kind: one of the kinds there are, or
    /// one of the user. A prefab gets the weight of all the models of that kind together, so
    /// about every second one is it, and there is room for at least one.
    pub fn set_kind(&mut self, building: usize, role: TownRole, group: Option<u32>) {
        let own = group.and_then(|id| self.groups.iter().find(|g| g.id == id));
        let (role, group) = own.map_or((role, None), |g| (g.like, Some(g.id)));
        let others: f32 = self.buildings.iter().enumerate().filter(|(k, b)| *k != building && b.role == role && b.group == group && b.prefab.is_none()).map(|(_, b)| b.weight).sum();
        let Some(b) = self.buildings.get_mut(building) else { return };
        (b.role, b.group, b.roads) = (role, group, role.usual_roads());
        if b.prefab.is_some() {
            b.weight = ((others * 10.0).round() * 0.1).clamp(1.0, 100.0);
        }
        if group.is_some() {
            return;
        }
        if let Some(n) = self.services.count_mut(role) {
            *n = (*n).max(1);
        }
        if role == TownRole::Flats {
            self.estates.count = self.estates.count.max(1);
        }
    }

    /// Makes a new kind, placed like `like`. Gives its number.
    pub fn add_group(&mut self, name: &str, like: TownRole) -> u32 {
        let id = self.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1;
        self.groups.push(TownGroup { id, name: name.to_string(), like, ..Default::default() });
        id
    }

    /// Treats a kind of the user like another one.
    pub fn set_like(&mut self, id: u32, like: TownRole) {
        for g in self.groups.iter_mut().filter(|g| g.id == id) {
            g.like = like;
        }
        for b in self.buildings.iter_mut().filter(|b| b.group == Some(id)) {
            b.role = like;
        }
    }

    /// Takes a kind of the user away. Its prefabs go back to the kind it was treated like, its
    /// models go with it.
    pub fn remove_group(&mut self, id: u32) {
        self.groups.retain(|g| g.id != id);
        self.buildings.retain(|b| b.group != Some(id) || b.prefab.is_some());
        for b in self.buildings.iter_mut().filter(|b| b.group == Some(id)) {
            b.group = None;
        }
    }

    /// The settings of another place, with the prefabs and the kinds of the user.
    pub fn renew(&mut self, region: TownRegion, size: TownSize) {
        let mut new = Self { seed: self.seed, groups: std::mem::take(&mut self.groups), ..Self::preset(region, size) };
        for b in self.buildings.drain(..).filter(|b| b.prefab.is_some() || b.group.is_some()) {
            if let Some(n) = new.services.count_mut(b.role).filter(|_| b.group.is_none()) {
                *n = (*n).max(1);
            }
            if b.role == TownRole::Flats && b.group.is_none() {
                new.estates.count = new.estates.count.max(1);
            }
            new.buildings.push(b);
        }
        *self = new;
    }

    /// How many buildings and places are placed by number.
    pub fn counted(&self) -> u32 {
        TownRole::COUNTED.iter().map(|r| self.services.count(*r)).sum::<u32>() + self.services.parks + self.services.cemeteries + self.groups.iter().map(|g| g.count).sum::<u32>()
    }

    pub fn remove_prefab(&mut self, id: u64) {
        self.buildings.retain(|b| b.prefab.as_ref().is_none_or(|p| p.id != id));
    }

    /// Takes the prefabs that were changed in the library since they were added. True when
    /// there were any.
    pub fn take_newer_prefabs(&mut self, library: &[crate::library::Prefab]) -> bool {
        let mut newer = false;
        for b in &mut self.buildings {
            let Some(own) = &mut b.prefab else { continue };
            let Some(p) = library.iter().find(|p| p.id == own.id).filter(|p| **p != **own) else { continue };
            if let Some(role) = p.place.filter(|r| own.place != Some(*r) && b.group.is_none()) {
                b.role = role;
            }
            **own = p.clone();
            newer = true;
        }
        newer
    }

    /// The model that stands for the place in a list: the one its pictures suit best.
    pub fn preview_model(&self) -> Option<String> {
        let role = match self.size {
            TownSize::Hamlet => TownRole::Farm,
            TownSize::Village => TownRole::Home,
            TownSize::SmallTown => TownRole::Church,
            TownSize::City => TownRole::Terrace,
        };
        let models = || self.buildings.iter().filter(|b| !b.model.trim().is_empty());
        models().find(|b| b.role == role).or_else(|| models().next()).map(|b| b.model.clone())
    }

    /// Which part of the place a point is in, from 0 in the middle to 1 on the edge.
    fn zone(&self, out: f32) -> usize {
        if out < self.middle { 0 } else if out < self.outer.max(self.middle) { 1 } else { 2 }
    }
}

/// Where the place is.
#[derive(Clone, Debug)]
pub struct Area {
    pub centre: Point,
    /// The outlines it fills; empty for a circle of `radius`.
    pub outlines: Vec<Vec<Point>>,
    pub radius: f32,
}

impl Area {
    pub fn round(centre: Point, radius: f32) -> Self {
        Self { centre, outlines: Vec::new(), radius }
    }

    /// The area inside outlines drawn on the map, with its middle where it is widest.
    pub fn of(outlines: Vec<Vec<Point>>) -> Option<Self> {
        let edge = |p: Point| outlines.iter().flat_map(|o| (0..o.len()).map(move |k| (o[k], o[(k + 1) % o.len()]))).map(|(a, b)| crate::footprint::to_segment(p, a, b).0).fold(f32::MAX, f32::min);
        let inside = |p: Point| outlines.iter().any(|o| crate::shapes::point_in_polygon(o, p[0], p[1]));
        let points = || outlines.iter().flatten();
        let lo = points().fold([f32::MAX; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
        let hi = points().fold([f32::MIN; 2], |a, p| [a[0].max(p[0]), a[1].max(p[1])]);
        if lo[0] >= hi[0] || lo[1] >= hi[1] {
            return None;
        }
        const STEPS: usize = 48;
        let at = |i: usize, j: usize| [lo[0] + (hi[0] - lo[0]) * (i as f32 + 0.5) / STEPS as f32, lo[1] + (hi[1] - lo[1]) * (j as f32 + 0.5) / STEPS as f32];
        let centre = (0..STEPS * STEPS).map(|k| at(k % STEPS, k / STEPS)).filter(|p| inside(*p)).max_by(|a, b| edge(*a).total_cmp(&edge(*b)))?;
        let radius = points().map(|p| (p[0] - centre[0]).hypot(p[1] - centre[1])).fold(0.0, f32::max);
        Some(Self { centre, outlines, radius })
    }

    pub fn contains(&self, p: Point) -> bool {
        if self.outlines.is_empty() {
            return (p[0] - self.centre[0]).hypot(p[1] - self.centre[1]) <= self.radius;
        }
        self.outlines.iter().any(|o| crate::shapes::point_in_polygon(o, p[0], p[1]))
    }

    /// How far out a point is: 0 in the middle, 1 on the edge.
    pub fn out(&self, p: Point) -> f32 {
        let d = (p[0] - self.centre[0]).hypot(p[1] - self.centre[1]);
        if self.outlines.is_empty() {
            return (d / self.radius.max(1.0)).min(1.0);
        }
        if !self.contains(p) {
            return 1.0;
        }
        let edge = self.outlines.iter().flat_map(|o| (0..o.len()).map(move |k| (o[k], o[(k + 1) % o.len()]))).map(|(a, b)| crate::footprint::to_segment(p, a, b).0).fold(f32::MAX, f32::min);
        d / (d + edge).max(0.1)
    }
}

/// A generated bridge between two streets.
pub struct TownSpan {
    pub from: Point,
    pub to: Point,
    pub family: String,
    pub bridge: crate::road_net::bridge::Bridge,
}

/// Polygons and the surface painted in them.
pub struct TownPaint {
    pub layer: u8,
    pub polygons: Vec<Vec<Point>>,
}

/// Whether a surface is named like the ground of a forest on the game's maps: `cp_conifer_moss1`,
/// `cp_broadleaf_dense1`, `en_forest_con`, `sa_forest_spruce`.
pub fn is_forest_floor(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["forest", "conifer", "broadleaf", "decid", "woodland"].iter().any(|w| n.contains(w))
}

/// The surfaces of the map a place leaves alone.
#[derive(Clone)]
pub struct KeptSurfaces {
    layers: [bool; 256],
    any: bool,
}

impl Default for KeptSurfaces {
    fn default() -> Self {
        Self { layers: [false; 256], any: false }
    }
}

impl KeptSurfaces {
    pub fn of(w: &World, g: &TownGen) -> Self {
        let mut out = Self::default();
        for i in g.ground.skip.iter().filter_map(|n| w.layer_index(n)).filter(|i| *i < 256) {
            (out.layers[i], out.any) = (true, true);
        }
        out
    }

    pub fn has(&self, w: &World, p: Point) -> bool {
        self.any && self.layers[w.mask.sample(p[0], p[1], w.meta.size_m()) as usize]
    }

    /// Takes back what would be painted over them.
    pub fn unpaint(&self, w: &World, tiles: &mut std::collections::HashMap<crate::maskmod::Key, crate::maskmod::Tile>) {
        use crate::maskmod::{NONE, TILE};
        if !self.any {
            return;
        }
        for (key, tile) in tiles.iter_mut() {
            let tile = std::sync::Arc::make_mut(tile);
            for (k, v) in tile.iter_mut().enumerate().filter(|(_, v)| **v != NONE) {
                let (x, y) = (key.0 as usize * TILE + k % TILE, key.1 as usize * TILE + k / TILE);
                if x < w.mask.width && y < w.mask.height && self.layers[w.mask.at(x, y) as usize] {
                    *v = NONE;
                }
            }
        }
        tiles.retain(|_, t| t.iter().any(|v| *v != NONE));
    }
}

/// The ground plants are taken away from.
#[derive(Default)]
pub struct Clearing {
    keep: KeptSurfaces,
    areas: Vec<(Vec<Point>, [f32; 4])>,
    /// Streets, and how far from their middle nothing may grow.
    lines: Vec<(Vec<Point>, f32)>,
}

impl Clearing {
    pub(crate) fn new(areas: Vec<Vec<Point>>, lines: Vec<(Vec<Point>, f32)>, keep: KeptSurfaces) -> Self {
        let bounds = |a: &[Point]| a.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        Self { areas: areas.into_iter().map(|a| { let b = bounds(&a); (a, b) }).collect(), lines, keep }
    }

    fn contains(&self, p: Point) -> bool {
        self.areas.iter().any(|(a, b)| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3] && crate::shapes::point_in_polygon(a, p[0], p[1])) || self.lines.iter().any(|(l, r)| streets::nearest(l, p).0 < *r)
    }

    /// The plants of the map that stand there, without the locked ones and those of `keep`.
    pub fn plants(&self, w: &World, keep: &std::collections::HashSet<u32>) -> Vec<u32> {
        let bounds = self.areas.iter().map(|a| a.1).chain(self.lines.iter().flat_map(|(l, r)| l.iter().map(move |p| [p[0] - r, p[1] - r, p[0] + r, p[1] + r]))).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[2]), b[3].max(p[3])]);
        let mut out = Vec::new();
        if bounds[0] > bounds[2] {
            return out;
        }
        let mut plants: std::collections::HashMap<u32, bool> = std::collections::HashMap::new();
        w.objects.for_each_in(bounds[0], bounds[1], bounds[2], bounds[3], |id, o| {
            if o.flags & crate::objects::FLAG_LOCKED == 0 && !keep.contains(&id) && *plants.entry(o.model).or_insert_with(|| crate::check::is_plant(w.objects.model_path(o))) && self.contains([o.x, o.z]) && !self.keep.has(w, [o.x, o.z]) {
                out.push(id);
            }
        });
        out.sort_unstable();
        out
    }
}

/// A wire between two poles.
pub struct Wire {
    /// Its place among the objects.
    pub object: usize,
    pub model: &'static str,
    /// The poles at its ends among the objects, and where on them it is fastened, in their own
    /// axes.
    pub ends: [(usize, [f32; 3]); 2],
}

impl Wire {
    /// The wire as it hangs between its two poles on the ground as it is now.
    pub fn between(&self, w: &mut World, db: &ModelDb, a: Obj, b: Obj) -> Obj {
        let [p, q] = [(a, self.ends[0].1), (b, self.ends[1].1)].map(|(o, j)| street_side::joint_at(w, &o, j));
        let [long, high] = data::WIRE_SIZE;
        crate::gen::wire_between(w, db, self.model, long, -high, p, q)
    }
}

/// What a run of the generator made.
#[derive(Default)]
pub struct Town {
    pub roads: Vec<TownRoad>,
    pub spans: Vec<TownSpan>,
    /// How many bridges there are, generated ones and those of the game.
    pub bridges: usize,
    pub objects: Vec<Obj>,
    pub wires: Vec<Wire>,
    /// (index in `objects`, half length and half width of the ground levelled under it).
    pub pads: Vec<(usize, [f32; 2])>,
    /// Level ground under a whole prefab, held by one of its objects.
    pub plates: Vec<(usize, crate::footprint::Footprint)>,
    /// Requested building-pad margin and falloff, carried from [`TownGround`].
    pub pad_margin: f32,
    pub pad_falloff: f32,
    pub paint: Vec<TownPaint>,
    /// Where plants are taken away.
    pub cleared: Clearing,
    /// How many homes, other buildings, and road parts there are, for the message.
    pub homes: usize,
    pub others: usize,
    /// Corners of blocks with city houses near them, and how many of those have a corner house.
    pub corners: [usize; 2],
    /// Final fitted perimeter polygon computed by generators like `camp` and `military`
    /// (empty for generators that do not compute one).
    pub perimeter: Vec<[f32; 2]>,
}

/// Makes a place in `area` of the map `w`. Nothing of it is put on the map yet, see [`put`].
/// `w` is a copy without what the generator made before, see [`copy_for`].
pub fn build(w: &mut World, db: &ModelDb, catalog: &[dayz_road_tool::roads::CatalogPart], area: &Area, g: &TownGen, job: &Job) -> Result<Town> {
    use rand::SeedableRng;
    if !g.buildings.iter().any(|b| (b.prefab.is_some() || !b.model.trim().is_empty()) && b.weight > 0.0) {
        bail!("Choose at least one building");
    }
    let mut rng = rand::rngs::StdRng::seed_from_u64(g.seed);
    job.stage("Laying out the streets");
    let mut site = plots::Site::read(w, db, area, g);
    let mut net = streets::plan(w, area, g, catalog, &site, &mut rng)?;
    let (roads, spans) = streets::lay(w, db, catalog, &mut net, g, job)?;
    // Nothing is built or grows where a bridge stands.
    for d in &net.decks {
        site.solids.push(bridges::ground(&d.span, net.streets[d.a].half));
    }
    let count = net.decks.len();
    job.check()?;
    job.stage("Placing the buildings");
    let mut town = plots::Builder::new(w, db, area, g, site, net);
    town.place_buildings(&mut rng);
    job.check()?;
    town.divide_plots(&mut rng);
    town.lay_pavements();
    job.stage("Filling the yards");
    town.fill_yards(&mut rng);
    town.fence_plots(&mut rng);
    town.fill_streets(&mut rng);
    town.lift_on_walks();
    job.check()?;
    let mut out = town.finish();
    if g.yards.ivy > 0.01 {
        let ivy_cfg = crate::ivy::IvyGen {
            building_chance: g.yards.ivy.clamp(0.0, 1.0),
            coverage: 0.5,
            walls: false,
            seed: g.seed as u32,
            ..Default::default()
        };
        let things: Vec<(u32, Obj, String)> = out.objects.iter().enumerate().filter_map(|(i, o)| {
            let path = w.objects.models.get(o.model as usize)?.path.clone();
            let info = db.get(&path);
            let grp = crate::snow::group_of(&path, &info);
            (grp == Some(crate::snow::Group::Buildings)).then_some((i as u32, *o, path))
        }).collect();
        if !things.is_empty() {
            if let Ok(ivy_objs) = crate::ivy::ivy_objects(w, db, &ivy_cfg, &things, job) {
                out.objects.extend(ivy_objs);
            }
        }
    }
    (out.roads, out.spans, out.bridges) = (roads, spans, count);
    Ok(out)
}
