//! The planner: a whole map made step by step with the generators there are.
//!
//! It makes nothing itself. It knows the order of the steps, which generator of the project does
//! each, and whether what a step made still fits its settings and the steps it goes by
//! ([`Step::goes_by`]). The only things of its own are the outlines of the fields round the
//! places ([`fields`]), which the Fields generator then sows, and the lines of caves and adits
//! ([`digs`]), which the Underground generator digs out.
//!
//! The rivers and lakes come from the Biomes generator, which runs twice: first for its water
//! alone, so that places and roads know it, and at the end for all the rest, round what was
//! built. The second time it keeps the water ([`crate::biomes::BiomeGen::keep_water`]).
pub mod airfields;
pub mod camps;
pub mod castles;
pub mod digs;
pub mod fields;
pub mod military;
#[cfg(test)]
mod tests;

/// Global scope and connection settings shared by all planner steps.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GeneralSettings {
    /// Where the planner runs: whole map (`GenTarget::Map`), a shape layer (`GenTarget::Layer`),
    /// or a single polygon shape (`GenTarget::Shape`).
    pub target: GenTarget,
    /// When running inside a shape, allow roads and railways to connect to existing roads/tracks
    /// near or just outside the shape boundary.
    pub connect_outside: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self { target: GenTarget::Map, connect_outside: true }
    }
}

/// Returns polygon point lists for `GenTarget::Layer` or `GenTarget::Shape`.
pub fn target_polygons(w: &World, target: &GenTarget) -> Vec<Vec<[f32; 2]>> {
    match target {
        GenTarget::Layer(name) => w
            .shape_layers
            .iter()
            .find(|l| l.name == *name)
            .into_iter()
            .flat_map(|l| &l.shapes)
            .filter(|s| s.kind == crate::shapes::ShapeKind::Polygon && s.points.len() >= 3)
            .map(|s| s.points.clone())
            .collect(),
        GenTarget::Shape { layer, index } => w
            .shape_layers
            .iter()
            .find(|l| l.name == *layer)
            .and_then(|l| l.shapes.get(*index))
            .filter(|s| s.kind == crate::shapes::ShapeKind::Polygon && s.points.len() >= 3)
            .map(|s| vec![s.points.clone()])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Returns `true` when `polys` is empty (whole map) or `p` lies inside any polygon.
pub fn in_polygons(polys: &[Vec<[f32; 2]>], p: [f32; 2]) -> bool {
    polys.is_empty() || polys.iter().any(|poly| crate::shapes::point_in_polygon(poly, p[0], p[1]))
}

/// Shortest 2D distance from `p` to any edge of `polys`.
pub fn dist_to_polygons(polys: &[Vec<[f32; 2]>], p: [f32; 2]) -> f32 {
    let mut best = f32::MAX;
    for poly in polys {
        let n = poly.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let abx = b[0] - a[0];
            let abz = b[1] - a[1];
            let l2 = abx * abx + abz * abz;
            let t = if l2 > 1e-6 {
                (((p[0] - a[0]) * abx + (p[1] - a[1]) * abz) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let d = (p[0] - (a[0] + abx * t)).hypot(p[1] - (a[1] + abz * t));
            if d < best {
                best = d;
            }
        }
    }
    best
}

/// A manual edit (move and/or switch off) of a planned site identified by its original position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteEdit {
    pub orig: [f32; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved: Option<[f32; 2]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// Applies the nearest unused matching [`SiteEdit`] (within 80 m) to `orig`.
/// Returns `(pos, off, matched)`.
pub fn apply_edit_tracked(edits: &[SiteEdit], used: &mut [bool], orig: [f32; 2]) -> ([f32; 2], bool, bool) {
    if let Some((i, e)) = edits
        .iter()
        .enumerate()
        .filter(|(i, e)| !used.get(*i).copied().unwrap_or(true) && (e.orig[0] - orig[0]).hypot(e.orig[1] - orig[1]) <= 80.0)
        .min_by(|(_, a), (_, b)| {
            (a.orig[0] - orig[0])
                .hypot(a.orig[1] - orig[1])
                .total_cmp(&(b.orig[0] - orig[0]).hypot(b.orig[1] - orig[1]))
        })
    {
        used[i] = true;
        (e.moved.unwrap_or(orig), e.off, true)
    } else {
        (orig, false, false)
    }
}

/// Applies the nearest matching [`SiteEdit`] (within 80 m) to `orig`.
pub fn apply_edit(edits: &[SiteEdit], orig: [f32; 2]) -> ([f32; 2], bool) {
    let mut used = vec![false; edits.len()];
    let (pos, off, _) = apply_edit_tracked(edits, &mut used, orig);
    (pos, off)
}

/// Updates or inserts a [`SiteEdit`] matching `orig`.
pub fn set_edit(edits: &mut Vec<SiteEdit>, orig: [f32; 2], f: impl FnOnce(&mut SiteEdit)) {
    let idx = edits
        .iter()
        .position(|e| (e.orig[0] - orig[0]).hypot(e.orig[1] - orig[1]) <= 80.0);
    let mut e = idx.map(|i| edits.remove(i)).unwrap_or(SiteEdit { orig, ..Default::default() });
    f(&mut e);
    if e.moved.is_some() || e.off {
        edits.push(e);
    }
}

/// Custom generator settings saved for an individual planned or existing site.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SiteOverride<T> {
    pub orig: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub settings: T,
}

/// Finds the nearest [`SiteOverride`] matching `orig` within 80 m.
pub fn find_override<T>(list: &[SiteOverride<T>], orig: [f32; 2]) -> Option<&SiteOverride<T>> {
    list.iter()
        .filter(|e| (e.orig[0] - orig[0]).hypot(e.orig[1] - orig[1]) <= 80.0)
        .min_by(|a, b| {
            (a.orig[0] - orig[0])
                .hypot(a.orig[1] - orig[1])
                .total_cmp(&(b.orig[0] - orig[0]).hypot(b.orig[1] - orig[1]))
        })
}

/// Inserts or updates a [`SiteOverride`] matching `orig` within 80 m.
pub fn set_override<T>(list: &mut Vec<SiteOverride<T>>, orig: [f32; 2], name: Option<String>, settings: T) {
    if let Some(i) = list
        .iter()
        .position(|e| (e.orig[0] - orig[0]).hypot(e.orig[1] - orig[1]) <= 80.0)
    {
        list[i].name = name.or_else(|| list[i].name.take());
        list[i].settings = settings;
    } else {
        list.push(SiteOverride { orig, name, settings });
    }
}

/// Removes any [`SiteOverride`] matching `orig` within 80 m.
pub fn clear_override<T>(list: &mut Vec<SiteOverride<T>>, orig: [f32; 2]) {
    list.retain(|e| (e.orig[0] - orig[0]).hypot(e.orig[1] - orig[1]) > 80.0);
}

fn find_orig_for_pos(edits: &[SiteEdit], cur_pos: [f32; 2]) -> [f32; 2] {
    edits
        .iter()
        .find(|e| {
            let cur = e.moved.unwrap_or(e.orig);
            (cur[0] - cur_pos[0]).hypot(cur[1] - cur_pos[1]) <= 80.0
        })
        .or_else(|| {
            edits
                .iter()
                .find(|e| (e.orig[0] - cur_pos[0]).hypot(e.orig[1] - cur_pos[1]) <= 80.0)
        })
        .map(|e| e.orig)
        .unwrap_or(cur_pos)
}

/// Records edits made directly to a planner-created generator so re-running the step preserves them.
pub fn sync_edited_generator(w: &mut World, id: u64) {
    let Some(g) = w.generators.iter().find(|g| g.id == id) else { return };
    let name = g.name.clone();
    let cur_pos = match &g.target {
        GenTarget::Point(p) => Some(*p),
        GenTarget::Shape { layer, index } => w
            .shape_layers
            .iter()
            .find(|l| l.name == *layer)
            .and_then(|l| l.shapes.get(*index))
            .and_then(|s| s.points.first().copied()),
        _ => None,
    };
    let Some(cur_pos) = cur_pos else { return };
    let kind = g.kind.clone();
    let Some(plan) = &mut w.meta.planner else { return };
    if plan.airfield_plan.made.contains(&id) {
        if let GeneratorKind::Airfield(af) = kind {
            let orig = find_orig_for_pos(&plan.airfield_plan.edits, cur_pos);
            set_override(&mut plan.airfield_plan.overrides, orig, Some(name), *af);
        }
    } else if plan.castle_plan.made.contains(&id) {
        if let GeneratorKind::Castle(cs) = kind {
            let orig = find_orig_for_pos(&plan.castle_plan.edits, cur_pos);
            set_override(&mut plan.castle_plan.overrides, orig, Some(name), *cs);
        }
    } else if plan.military_plan.made.contains(&id) {
        if let GeneratorKind::Military(mil) = kind {
            let orig = find_orig_for_pos(&plan.military_plan.edits, cur_pos);
            set_override(&mut plan.military_plan.overrides, orig, Some(name), *mil);
        }
    } else if plan.camps_plan.made.contains(&id) {
        if let GeneratorKind::SummerCamp(cp) = kind {
            let orig = find_orig_for_pos(&plan.camps_plan.edits, cur_pos);
            set_override(&mut plan.camps_plan.overrides, orig, Some(name), *cp);
        }
    } else if plan.digs.made.contains(&id) {
        if let GeneratorKind::Underground(ug) = kind {
            let orig = find_orig_for_pos(&plan.digs.edits, cur_pos);
            set_override(&mut plan.digs.overrides, orig, Some(name), ug);
        }
    }
}

/// Keeps settlement networks and planner site edits in sync when a generator is moved directly.
pub fn sync_moved_generator(w: &mut World, id: u64, old_pos: [f32; 2], new_pos: [f32; 2]) {
    let is_town = w.generators.iter().any(|g| g.id == id && matches!(g.kind, GeneratorKind::Town(_)));
    if is_town {
        for g in &mut w.generators {
            if let GeneratorKind::Places(p) = &mut g.kind {
                for place in &mut p.places {
                    if place.town == Some(id) {
                        place.pos = new_pos;
                        place.kept = true;
                    }
                }
            }
        }
    }
    if let Some(plan) = &mut w.meta.planner {
        let entry = if plan.airfield_plan.made.contains(&id) {
            let orig = plan.airfield_plan.overrides.iter().find(|o| (o.orig[0] - old_pos[0]).hypot(o.orig[1] - old_pos[1]) <= 80.0).map(|o| o.orig);
            Some((&mut plan.airfield_plan.edits, orig))
        } else if plan.castle_plan.made.contains(&id) {
            let orig = plan.castle_plan.overrides.iter().find(|o| (o.orig[0] - old_pos[0]).hypot(o.orig[1] - old_pos[1]) <= 80.0).map(|o| o.orig);
            Some((&mut plan.castle_plan.edits, orig))
        } else if plan.military_plan.made.contains(&id) {
            let orig = plan.military_plan.overrides.iter().find(|o| (o.orig[0] - old_pos[0]).hypot(o.orig[1] - old_pos[1]) <= 80.0).map(|o| o.orig);
            Some((&mut plan.military_plan.edits, orig))
        } else if plan.camps_plan.made.contains(&id) {
            let orig = plan.camps_plan.overrides.iter().find(|o| (o.orig[0] - old_pos[0]).hypot(o.orig[1] - old_pos[1]) <= 80.0).map(|o| o.orig);
            Some((&mut plan.camps_plan.edits, orig))
        } else {
            None
        };
        if let Some((edits, ov_orig)) = entry {
            let idx = edits
                .iter()
                .position(|e| {
                    let cur = e.moved.unwrap_or(e.orig);
                    (cur[0] - old_pos[0]).hypot(cur[1] - old_pos[1]) <= 80.0
                })
                .or_else(|| {
                    edits
                        .iter()
                        .position(|e| (e.orig[0] - old_pos[0]).hypot(e.orig[1] - old_pos[1]) <= 80.0)
                });
            if let Some(i) = idx {
                edits[i].moved = Some(new_pos);
            } else {
                edits.push(SiteEdit { orig: ov_orig.unwrap_or(old_pos), moved: Some(new_pos), off: false });
            }
        }
    }
}

use crate::biomes::BiomeGen;
use crate::dressing::{Damage, WreckGen};
use crate::landscape::{BendLineGen, RoadPlace};
use crate::power_net::{PowerNetGen, PowerStyle};
use crate::library::{new_id, GenTarget, GeneratorInstance, GeneratorKind};
use crate::places::PlacesGen;
use crate::shapes::ShapeLayer;
use crate::town::TownRegion;
use crate::world::World;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Terrain,
    Water,
    Places,
    Roads,
    Railways,
    Buildings,
    Airfields,
    Castles,
    Military,
    Camps,
    Power,
    Caves,
    Signs,
    Barriers,
    Fields,
    Biomes,
    SeaIce,
    TownDamage,
    VillageDamage,
    RoadDamage,
    Stands,
    Snow,
    Ivy,
    Bake,
}

/// Where a step is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Land,
    Settlements,
    Nature,
    Details,
    Satellite,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Part::Land => "Land",
            Part::Settlements => "Settlements and roads",
            Part::Nature => "Nature",
            Part::Details => "Details",
            Part::Satellite => "Satellite image",
        }
    }
}

impl Step {
    pub const ALL: [Step; 24] = [
        Step::Terrain, Step::Water, Step::Places, Step::Roads, Step::Railways, Step::Buildings, Step::Airfields, Step::Castles, Step::Military, Step::Camps, Step::Power, Step::Caves, Step::Signs, Step::Barriers, Step::Fields, Step::Biomes, Step::SeaIce,
        Step::TownDamage, Step::VillageDamage, Step::RoadDamage, Step::Stands, Step::Snow, Step::Ivy, Step::Bake,
    ];

    /// The steps whose result this one looks at: made again after it, they make it out of date.
    pub fn goes_by(self) -> &'static [Step] {
        use Step::*;
        match self {
            Terrain => &[],
            Water => &[Terrain],
            Places => &[Terrain, Water],
            Roads => &[Terrain, Water, Places],
            Railways => &[Terrain, Water, Places, Roads],
            Buildings => &[Terrain, Water, Places, Roads, Railways],
            Airfields => &[Terrain, Water, Places, Roads, Railways, Buildings],
            Castles => &[Terrain, Water, Places, Roads, Railways, Buildings, Airfields],
            Military => &[Terrain, Water, Places, Roads, Railways, Buildings, Airfields, Castles],
            Camps => &[Terrain, Water, Places, Roads, Railways, Buildings, Airfields, Castles, Military],
            Power => &[Terrain, Water, Places, Roads, Railways, Buildings, Airfields, Castles, Military, Camps],
            Caves => &[Terrain, Water, Places, Roads, Railways, Buildings, Airfields, Castles, Military, Camps, Power],
            Signs => &[Places, Roads, Buildings],
            Barriers => &[Terrain, Places, Roads, Buildings, Power],
            Fields => &[Terrain, Water, Places, Roads, Railways, Buildings, Airfields, Castles, Military, Camps, Power, Caves],
            Biomes => &[Terrain, Water, Places, Roads, Railways, Buildings, Airfields, Castles, Military, Camps, Power, Caves, Signs, Barriers, Fields],
            SeaIce => &[Terrain, Water, Buildings, Biomes],
            TownDamage | VillageDamage => &[Places, Roads, Buildings],
            RoadDamage => &[Places, Roads, Buildings, Barriers],
            Stands => &[Terrain, Water, Roads, Railways, Buildings, Biomes],
            Snow | Ivy => &[Buildings, Airfields, Castles, Military, Camps],
            Bake => &[Terrain, Water, Roads, Railways, Buildings, Airfields, Castles, Military, Camps, Power, Barriers, Fields, Biomes, SeaIce, TownDamage, VillageDamage, RoadDamage, Stands, Snow],
        }
    }

    pub fn part(self) -> Part {
        match self {
            Step::Terrain | Step::Water => Part::Land,
            Step::Places | Step::Roads | Step::Railways | Step::Buildings | Step::Airfields | Step::Castles | Step::Military | Step::Camps | Step::Power | Step::Signs | Step::Barriers | Step::Caves => Part::Settlements,
            Step::Fields | Step::Biomes | Step::SeaIce => Part::Nature,
            Step::Bake => Part::Satellite,
            _ => Part::Details,
        }
    }

    /// Not every map wants these, so a new plan has them off.
    fn is_extra(self) -> bool {
        matches!(self, Step::Airfields | Step::Castles | Step::Military | Step::Camps | Step::Caves | Step::SeaIce | Step::Snow | Step::Ivy)
    }

    /// Whether one generator of the project does this step.
    pub fn has_generator(self) -> bool {
        !matches!(self, Step::Buildings | Step::Airfields | Step::Castles | Step::Military | Step::Camps | Step::Caves | Step::Signs | Step::Bake)
    }

    pub fn name(self) -> &'static str {
        match self {
            Step::Terrain => "Terrain",
            Step::Water => "Rivers and lakes",
            Step::Places => "Settlements",
            Step::Roads => "Roads and motorways",
            Step::Railways => "Railways and stations",
            Step::Buildings => "Buildings",
            Step::Airfields => "Airfields",
            Step::Castles => "Castles and ruins",
            Step::Military => "Military bases",
            Step::Camps => "Summer camps",
            Step::Fields => "Fields",
            Step::Biomes => "Forests, ground and satellite",
            Step::SeaIce => "Sea ice",
            Step::Power => "High voltage lines",
            Step::Caves => "Caves and mine adits",
            Step::Signs => "Place-name signs",
            Step::Barriers => "Barriers on bends",
            Step::TownDamage => "Road damage in towns",
            Step::VillageDamage => "Road damage in villages",
            Step::RoadDamage => "Road damage outside settlements",
            Step::Stands => "Deer stands",
            Step::Snow => "Snow on roofs",
            Step::Ivy => "Ivy on buildings",
            Step::Bake => "Bake into the satellite",
        }
    }

    /// The generator of a kind this step runs; none for the buildings, which are those of the
    /// places.
    fn is_kind(self, k: &GeneratorKind) -> bool {
        match self {
            Step::Terrain => matches!(k, GeneratorKind::Landform(_)),
            Step::Water | Step::Biomes => matches!(k, GeneratorKind::Biomes(_)),
            Step::Places => matches!(k, GeneratorKind::Places(_)),
            Step::Roads => matches!(k, GeneratorKind::Roads(_)),
            Step::Railways => matches!(k, GeneratorKind::Railways(_)),
            Step::Fields => matches!(k, GeneratorKind::Fields(_)),
            Step::SeaIce => matches!(k, GeneratorKind::SeaIce(_)),
            Step::Power => matches!(k, GeneratorKind::PowerNet(_)),
            Step::Barriers => matches!(k, GeneratorKind::BendLine(b) if b.place == RoadPlace::Outside),
            Step::TownDamage => matches!(k, GeneratorKind::Wrecks(g) if g.place == RoadPlace::Towns),
            Step::VillageDamage => matches!(k, GeneratorKind::Wrecks(g) if g.place == RoadPlace::Villages),
            Step::RoadDamage => matches!(k, GeneratorKind::Wrecks(g) if g.place == RoadPlace::Outside),
            Step::Stands => matches!(k, GeneratorKind::Stands(_)),
            Step::Snow => matches!(k, GeneratorKind::Snow(_)),
            Step::Ivy => matches!(k, GeneratorKind::Ivy(_)),
            Step::Buildings | Step::Airfields | Step::Castles | Step::Military | Step::Camps | Step::Caves | Step::Signs | Step::Bake => false,
        }
    }
}

/// What can be baked into the satellite image, each a layer of its own so that one can be made
/// again, faded or hidden without the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BakePart {
    Water,
    Roads,
    Damage,
    Buildings,
    Trees,
}

impl BakePart {
    /// From the lowest layer up.
    pub const ALL: [BakePart; 5] = [BakePart::Water, BakePart::Roads, BakePart::Damage, BakePart::Buildings, BakePart::Trees];

    pub fn name(self) -> &'static str {
        match self {
            BakePart::Water => "Sea, rivers and lakes",
            BakePart::Roads => "Roads",
            BakePart::Damage => "Road damage and markings",
            BakePart::Buildings => "Buildings and other objects",
            BakePart::Trees => "Trees and bushes",
        }
    }

    /// Its name in the project.
    pub fn key(self) -> &'static str {
        match self {
            BakePart::Water => "water",
            BakePart::Roads => "roads",
            BakePart::Damage => "damage",
            BakePart::Buildings => "buildings",
            BakePart::Trees => "trees",
        }
    }
}

/// Which parts are baked, and the satellite layer of each.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Bakes {
    pub water: bool,
    pub roads: bool,
    pub damage: bool,
    pub buildings: bool,
    pub trees: bool,
    pub made: Vec<(String, u32)>,
}

impl Default for Bakes {
    fn default() -> Self {
        // The biomes paint the ground of forests and the water already.
        Self { water: false, roads: true, damage: true, buildings: true, trees: false, made: Vec::new() }
    }
}

impl Bakes {
    pub fn on(&mut self, p: BakePart) -> &mut bool {
        match p {
            BakePart::Water => &mut self.water,
            BakePart::Roads => &mut self.roads,
            BakePart::Damage => &mut self.damage,
            BakePart::Buildings => &mut self.buildings,
            BakePart::Trees => &mut self.trees,
        }
    }

    pub fn chosen(&self) -> Vec<BakePart> {
        let mut me = self.clone();
        BakePart::ALL.into_iter().filter(|p| *me.on(*p)).collect()
    }

    /// The satellite layer a part was baked into.
    pub fn layer(&self, p: BakePart) -> Option<u32> {
        self.made.iter().find(|m| m.0 == p.key()).map(|m| m.1)
    }

    pub fn set_layer(&mut self, p: BakePart, id: Option<u32>) {
        self.made.retain(|m| m.0 != p.key());
        self.made.extend(id.map(|id| (p.key().to_string(), id)));
    }
}

/// How a step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    /// Not made yet.
    New,
    Done,
    /// Its settings, or a step it goes by, changed since it was made.
    Old,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StepState {
    pub on: bool,
    /// The generator of the project that does it. The water and the biomes are one generator,
    /// kept with the biomes.
    pub generator: Option<u64>,
    /// The settings it was made with, and when: later steps have higher numbers. 0 is never.
    pub key: u64,
    pub at: u32,
}

/// The plan of a map. Its steps are fields by name, so that a version with more of them can
/// still be read by this one.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Planner {
    pub general: GeneralSettings,
    pub terrain: StepState,
    pub water: StepState,
    pub places: StepState,
    pub roads: StepState,
    pub railways: StepState,
    pub buildings: StepState,
    pub airfields: StepState,
    pub castles: StepState,
    pub military: StepState,
    pub camps: StepState,
    pub fields: StepState,
    pub biomes: StepState,
    pub sea_ice: StepState,
    pub power: StepState,
    pub caves: StepState,
    pub signs: StepState,
    pub barriers: StepState,
    pub town_damage: StepState,
    pub village_damage: StepState,
    pub road_damage: StepState,
    pub stands: StepState,
    pub snow: StepState,
    pub ivy: StepState,
    pub bake: StepState,
    pub airfield_plan: airfields::Airfields,
    pub castle_plan: castles::Castles,
    pub military_plan: military::MilitaryPlan,
    pub camps_plan: camps::CampsPlan,
    pub farmland: fields::Farmland,
    pub digs: digs::Digs,
    pub bakes: Bakes,
    /// How many steps were made so far.
    clock: u32,
}

/// The land counts as flat, still to be shaped, up to this many metres between its lowest and
/// highest point.
const FLAT: f32 = 5.0;

/// A number for a text, the same in every version of the editor.
fn number(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

fn json(v: &impl Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn find(w: &World, id: Option<u64>) -> Option<&GeneratorInstance> {
    id.and_then(|id| w.generators.iter().find(|g| g.id == id))
}

/// Whether a generator has something on the map.
fn has_made(g: &GeneratorInstance) -> bool {
    let places = matches!(&g.kind, GeneratorKind::Places(p) if p.places.iter().any(|p| p.town.is_some()));
    places || !g.objects.is_empty() || !g.routes.is_empty() || !g.net_roads.is_empty() || !g.courses.is_empty() || !g.ponds.is_empty() || g.mask_modifier.is_some()
}

impl Planner {
    /// A plan for a map. What the map has already is not made again: its generators become those
    /// of the steps.
    pub fn of(w: &World) -> Self {
        let mut p = Self::default();
        for s in Step::ALL {
            p.step_mut(s).on = !s.is_extra();
        }
        let (lo, hi) = w.base.data.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        p.terrain.on = hi - lo < FLAT;
        p.adopt(w);
        for s in Step::ALL {
            let made = match s {
                Step::Terrain | Step::Airfields | Step::Castles | Step::Military | Step::Camps | Step::Caves | Step::Bake => false,
                Step::Signs => w.objects.iter().any(|(_, o)| crate::town_signs::is_town_sign(w.objects.model_path(o))),
                Step::Buildings => p.towns(w).iter().any(|t| find(w, Some(*t)).is_some_and(has_made)),
                Step::Water => find(w, p.generator(s)).is_some_and(|g| !g.courses.is_empty() || !g.ponds.is_empty()),
                Step::Biomes => find(w, p.generator(s)).is_some_and(|g| g.mask_modifier.is_some() || g.sat_modifier.is_some()),
                _ => find(w, p.generator(s)).is_some_and(has_made),
            };
            if made {
                p.step_mut(s).on = true;
                p.done(w, s);
            }
        }
        p
    }

    pub fn step(&self, s: Step) -> &StepState {
        match s {
            Step::Terrain => &self.terrain,
            Step::Water => &self.water,
            Step::Places => &self.places,
            Step::Roads => &self.roads,
            Step::Railways => &self.railways,
            Step::Buildings => &self.buildings,
            Step::Airfields => &self.airfields,
            Step::Castles => &self.castles,
            Step::Military => &self.military,
            Step::Camps => &self.camps,
            Step::Fields => &self.fields,
            Step::Biomes => &self.biomes,
            Step::SeaIce => &self.sea_ice,
            Step::Power => &self.power,
            Step::Caves => &self.caves,
            Step::Signs => &self.signs,
            Step::Barriers => &self.barriers,
            Step::TownDamage => &self.town_damage,
            Step::VillageDamage => &self.village_damage,
            Step::RoadDamage => &self.road_damage,
            Step::Stands => &self.stands,
            Step::Snow => &self.snow,
            Step::Ivy => &self.ivy,
            Step::Bake => &self.bake,
        }
    }

    pub fn step_mut(&mut self, s: Step) -> &mut StepState {
        match s {
            Step::Terrain => &mut self.terrain,
            Step::Water => &mut self.water,
            Step::Places => &mut self.places,
            Step::Roads => &mut self.roads,
            Step::Railways => &mut self.railways,
            Step::Buildings => &mut self.buildings,
            Step::Airfields => &mut self.airfields,
            Step::Castles => &mut self.castles,
            Step::Military => &mut self.military,
            Step::Camps => &mut self.camps,
            Step::Fields => &mut self.fields,
            Step::Biomes => &mut self.biomes,
            Step::SeaIce => &mut self.sea_ice,
            Step::Power => &mut self.power,
            Step::Caves => &mut self.caves,
            Step::Signs => &mut self.signs,
            Step::Barriers => &mut self.barriers,
            Step::TownDamage => &mut self.town_damage,
            Step::VillageDamage => &mut self.village_damage,
            Step::RoadDamage => &mut self.road_damage,
            Step::Stands => &mut self.stands,
            Step::Snow => &mut self.snow,
            Step::Ivy => &mut self.ivy,
            Step::Bake => &mut self.bake,
        }
    }

    /// The generator whose settings a step has.
    pub fn generator(&self, s: Step) -> Option<u64> {
        self.step(if s == Step::Water { Step::Biomes } else { s }).generator
    }

    /// The generators of the places, which build them.
    pub fn towns(&self, w: &World) -> Vec<u64> {
        match find(w, self.places.generator).map(|g| &g.kind) {
            Some(GeneratorKind::Places(p)) => p.on().filter_map(|p| p.town).filter(|t| find(w, Some(*t)).is_some()).collect(),
            _ => Vec::new(),
        }
    }

    /// Polygons restricting the planner when working inside a shape or shape layer.
    pub fn area_polygons(&self, w: &World) -> Vec<Vec<[f32; 2]>> {
        target_polygons(w, &self.general.target)
    }

    /// Synchronises the target of every planner step generator with `self.general.target`.
    pub fn sync_targets(&mut self, w: &mut World) {
        let target = self.general.target.clone();
        for s in Step::ALL.into_iter().filter(|s| *s != Step::Water && *s != Step::Fields && s.has_generator()) {
            if let Some(id) = self.step(s).generator {
                if let Some(g) = w.generators.iter_mut().find(|g| g.id == id) {
                    g.target = target.clone();
                }
            }
        }
    }

    /// Takes generators of the map for steps that have none, or whose own was deleted. Those
    /// that work on a part of the map stay out of it.
    pub fn adopt(&mut self, w: &World) {
        for s in Step::ALL.into_iter().filter(|s| *s != Step::Water && s.has_generator()) {
            if find(w, self.step(s).generator).is_none_or(|g| !s.is_kind(&g.kind)) {
                let layer = GenTarget::Layer(self.farmland.layer.clone());
                let target = if s == Step::Fields { layer } else { self.general.target.clone() };
                self.step_mut(s).generator = w.generators.iter().find(|g| s.is_kind(&g.kind) && g.target == target).map(|g| g.id);
            }
        }
    }

    /// Makes the generator of a step where there is none, called `name`. True when it did.
    pub fn ensure(&mut self, w: &mut World, s: Step, name: &str) -> bool {
        self.adopt(w);
        if !s.has_generator() || self.generator(s).is_some() {
            return false;
        }
        let mut target = self.general.target.clone();
        let kind = match s {
            Step::Terrain => GeneratorKind::Landform(Default::default()),
            Step::Water | Step::Biomes => GeneratorKind::Biomes(Box::new(BiomeGen { keep_water: true, ..Default::default() })),
            // The roads come first: the planner lets the places build after them.
            Step::Places => GeneratorKind::Places(Box::new(PlacesGen { build: false, ..PlacesGen::for_world(w, TownRegion::Chernarus) })),
            Step::Roads => {
                let mut r = crate::road_plan::RoadsGen::default();
                r.motorway.game_parts = true;
                r.main.game_parts = true;
                r.local.game_parts = true;
                r.field.game_parts = true;
                GeneratorKind::Roads(Box::new(r))
            }
            Step::Railways => GeneratorKind::Railways(Default::default()),
            Step::Fields => {
                target = GenTarget::Layer(self.farmland.layer_in(w));
                GeneratorKind::Fields(Default::default())
            }
            Step::Power => {
                let region = w.generators.iter().find_map(|g| if let GeneratorKind::Places(p) = &g.kind { Some(p.region) } else { None }).unwrap_or_default();
                GeneratorKind::PowerNet(Box::new(PowerNetGen { style: PowerStyle::of(region), ..Default::default() }))
            }
            Step::Barriers => GeneratorKind::BendLine(BendLineGen::crash_barriers()),
            Step::TownDamage => GeneratorKind::Wrecks(WreckGen::damage_in(RoadPlace::Towns, Damage::Medium)),
            Step::VillageDamage => GeneratorKind::Wrecks(WreckGen::damage_in(RoadPlace::Villages, Damage::Light)),
            Step::RoadDamage => GeneratorKind::Wrecks(WreckGen::damage_in(RoadPlace::Outside, Damage::Light)),
            Step::Stands => GeneratorKind::Stands(Default::default()),
            Step::SeaIce => GeneratorKind::SeaIce(Box::default()),
            Step::Snow => GeneratorKind::Snow(Default::default()),
            Step::Ivy => GeneratorKind::Ivy(Default::default()),
            Step::Buildings | Step::Airfields | Step::Castles | Step::Military | Step::Camps | Step::Caves | Step::Signs | Step::Bake => return false,
        };
        let id = new_id();
        w.generators.push(GeneratorInstance::new(id, name.to_string(), kind, target));
        self.step_mut(if s == Step::Water { Step::Biomes } else { s }).generator = Some(id);
        true
    }

    /// A number that changes with the settings of a step.
    pub fn settings(&self, w: &World, s: Step) -> u64 {
        let scope = match s {
            Step::Roads | Step::Railways => json(&(&self.general.target, self.general.connect_outside)),
            _ => json(&self.general.target),
        };
        let own = match s {
            Step::Airfields => Some(json(&airfields::Airfields { made: Vec::new(), layer: String::new(), ..self.airfield_plan.clone() })),
            Step::Castles => Some(json(&castles::Castles { made: Vec::new(), layer: String::new(), ..self.castle_plan.clone() })),
            Step::Military => Some(json(&military::MilitaryPlan { made: Vec::new(), layer: String::new(), ..self.military_plan.clone() })),
            Step::Camps => Some(json(&camps::CampsPlan { made: Vec::new(), layer: String::new(), ..self.camps_plan.clone() })),
            Step::Caves => Some(json(&digs::Digs { made: Vec::new(), layer: String::new(), ..self.digs.clone() })),
            Step::Signs => Some(json(&w.keypoints.iter().filter(|k| crate::keypoints::is_town(&k.kind)).map(|k| (&k.name, &k.text, &k.kind, k.x, k.z)).collect::<Vec<_>>())),
            Step::Bake => Some(json(&self.bakes.chosen().iter().map(|p| p.key()).collect::<Vec<_>>())),
            _ => None,
        };
        if let Some(own) = own {
            return number(&format!("{own}|{scope}"));
        }
        let Some(g) = find(w, self.generator(s)) else {
            let towns = self.towns(w);
            let kinds: Vec<_> = w.generators.iter().filter(|g| s == Step::Buildings && towns.contains(&g.id)).map(|g| (g.id, &g.kind, &g.target)).collect();
            return number(&format!("{}|{scope}", json(&kinds)));
        };
        let body = match (&g.kind, s) {
            // The water has the settings of the biomes that say where it goes.
            (GeneratorKind::Biomes(b), Step::Water) => {
                let biomes: Vec<_> = b.biomes.iter().map(|e| (&e.biome.name, e.on, e.share, e.biome.ponds, e.biome.streams)).collect();
                json(&(biomes, (b.water, &b.ponds, b.streams, &b.river, &b.waters_off), (&b.climate, b.keep_shares, b.region_m, b.min_region_ha, b.seed)))
            }
            // The regions come from the terrain, the areas to keep off from the fields.
            (GeneratorKind::Biomes(b), _) => json(&BiomeGen { regions: None, keep_off: Vec::new(), ..(**b).clone() }),
            // What a place got when it was made does not count.
            (GeneratorKind::Places(p), _) => json(&(p.settings_key(), p.key_points, p.places.iter().map(|p| (&p.name, p.pos, p.size, p.off)).collect::<Vec<_>>())),
            (GeneratorKind::Fields(f), _) => json(&(f, &self.farmland)),
            // Where the lines ran does not count.
            (GeneratorKind::PowerNet(p), _) => json(&PowerNetGen { corridors: Vec::new(), ..(**p).clone() }),
            (k, _) => json(k),
        };
        number(&format!("{body}|{scope}"))
    }

    pub fn state(&self, w: &World, s: Step) -> State {
        let me = self.step(s);
        if !me.on {
            return State::Off;
        }
        let gone = match s {
            Step::Buildings => self.towns(w).is_empty(),
            Step::Airfields => !self.airfield_plan.made.is_empty() && self.airfield_plan.made.iter().all(|d| find(w, Some(*d)).is_none()),
            Step::Castles => !self.castle_plan.made.is_empty() && self.castle_plan.made.iter().all(|d| find(w, Some(*d)).is_none()),
            Step::Military => !self.military_plan.made.is_empty() && self.military_plan.made.iter().all(|d| find(w, Some(*d)).is_none()),
            Step::Camps => !self.camps_plan.made.is_empty() && self.camps_plan.made.iter().all(|d| find(w, Some(*d)).is_none()),
            Step::Caves => !self.digs.made.is_empty() && self.digs.made.iter().all(|d| find(w, Some(*d)).is_none()),
            Step::Signs => false,
            Step::Bake => !self.bakes.made.is_empty() && !w.sat.modifiers.iter().any(|m| self.bakes.made.iter().any(|b| b.1 == m.id)),
            _ => find(w, self.generator(s)).is_none(),
        };
        if me.at == 0 || gone {
            return State::New;
        }
        if s.goes_by().iter().map(|b| self.step(*b)).any(|b| b.on && b.at > me.at) || self.settings(w, s) != me.key {
            return State::Old;
        }
        State::Done
    }

    /// Notes that a step was made with the settings as they are.
    pub fn done(&mut self, w: &World, s: Step) {
        self.clock += 1;
        let (key, at) = (self.settings(w, s), self.clock);
        let me = self.step_mut(s);
        (me.key, me.at) = (key, at);
    }

    /// Notes that generator `id` ran without the planner, by the button of its own.
    pub fn ran(&mut self, w: &World, id: u64) {
        if self.biomes.generator == Some(id) {
            let kept = matches!(find(w, Some(id)).map(|g| &g.kind), Some(GeneratorKind::Biomes(b)) if b.keep_water);
            if !kept || self.water.at == 0 {
                self.done(w, Step::Water);
                self.done(w, Step::Biomes);
                // One run of both, so what lies between them is older than neither.
                if !kept {
                    self.biomes.at = self.water.at;
                }
            } else {
                self.done(w, Step::Biomes);
            }
            return;
        }
        if let Some(s) = Step::ALL.into_iter().find(|s| *s != Step::Water && self.step(*s).generator == Some(id)) {
            return self.done(w, s);
        }
        // One place, airfield or castle built again keeps the rest as they were.
        if self.buildings.at > 0 && self.towns(w).contains(&id) {
            self.buildings.key = self.settings(w, Step::Buildings);
        }
        if self.airfields.at > 0 && self.airfield_plan.made.contains(&id) {
            self.airfields.key = self.settings(w, Step::Airfields);
        }
        if self.castles.at > 0 && self.castle_plan.made.contains(&id) {
            self.castles.key = self.settings(w, Step::Castles);
        }
        if self.military.at > 0 && self.military_plan.made.contains(&id) {
            self.military.key = self.settings(w, Step::Military);
        }
        if self.camps.at > 0 && self.camps_plan.made.contains(&id) {
            self.camps.key = self.settings(w, Step::Camps);
        }
    }

    /// The steps to make so that all that are on are done.
    pub fn left(&self, w: &World) -> Vec<Step> {
        left(&Step::ALL.map(|s| self.state(w, s)))
    }
}

/// The steps to make when they stand like `states`, one for each of [`Step::ALL`]: those that
/// are not made or out of date, and those that go by one of them.
pub fn left(states: &[State]) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    for (s, state) in Step::ALL.into_iter().zip(states) {
        if *state != State::Off && (*state != State::Done || s.goes_by().iter().any(|b| out.contains(b))) {
            out.push(s);
        }
    }
    out
}

/// The plan of a map, begun when it has none.
pub fn plan_of(w: &World) -> Planner {
    let mut p = w.meta.planner.clone().unwrap_or_else(|| Planner::of(w));
    p.adopt(w);
    p
}

/// Puts the airfields on their layer with a generator each, and has the biomes keep off them.
pub fn put_airfields(w: &mut World, p: &mut Planner, sites: &[airfields::AirfieldSite], name: impl Fn(crate::airfield::AirfieldKind, usize) -> String) -> Vec<u64> {
    let made = airfields::put(w, &mut p.airfield_plan, sites, name);
    for g in &mut w.generators {
        if let (true, GeneratorKind::Biomes(b)) = (Some(g.id) == p.biomes.generator, &mut g.kind) {
            if !b.keep_off.contains(&p.airfield_plan.layer) {
                b.keep_off.push(p.airfield_plan.layer.clone());
            }
        }
    }
    made
}

/// Puts the castles on their layer with a generator each, and has the biomes keep off them.
pub fn put_castles(w: &mut World, p: &mut Planner, sites: &[castles::CastleSite], name: impl Fn(crate::castle::CastleSize, usize) -> String) -> Vec<u64> {
    let made = castles::put(w, &mut p.castle_plan, sites, name);
    for g in &mut w.generators {
        if let (true, GeneratorKind::Biomes(b)) = (Some(g.id) == p.biomes.generator, &mut g.kind) {
            if !b.keep_off.contains(&p.castle_plan.layer) {
                b.keep_off.push(p.castle_plan.layer.clone());
            }
        }
    }
    made
}

/// Puts the military bases on their layer with a generator each, and has the biomes keep off them.
pub fn put_military(w: &mut World, p: &mut Planner, sites: &[military::MilitarySite], name: impl Fn(crate::military::MilitarySize, usize) -> String) -> Vec<u64> {
    let made = military::put(w, &mut p.military_plan, sites, name);
    for g in &mut w.generators {
        if let (true, GeneratorKind::Biomes(b)) = (Some(g.id) == p.biomes.generator, &mut g.kind) {
            if !b.keep_off.contains(&p.military_plan.layer) {
                b.keep_off.push(p.military_plan.layer.clone());
            }
        }
    }
    made
}

/// Puts the summer camps on their layer with a generator each, and has the biomes keep off them.
pub fn put_camps(w: &mut World, p: &mut Planner, sites: &[camps::CampSite], name: impl Fn(usize) -> String) -> Vec<u64> {
    let made = camps::put(w, &mut p.camps_plan, sites, name);
    for g in &mut w.generators {
        if let (true, GeneratorKind::Biomes(b)) = (Some(g.id) == p.biomes.generator, &mut g.kind) {
            if !b.keep_off.contains(&p.camps_plan.layer) {
                b.keep_off.push(p.camps_plan.layer.clone());
            }
        }
    }
    made
}

/// Puts the caves and adits on their layer with a generator each, see [`digs::put`], and has the
/// biomes keep off their mouths.
pub fn put_digs(w: &mut World, p: &mut Planner, sites: &[digs::Dig], name: impl Fn(bool, usize) -> String) -> Vec<u64> {
    let made = digs::put(w, &mut p.digs, sites, name);
    for g in &mut w.generators {
        if let (true, GeneratorKind::Biomes(b)) = (Some(g.id) == p.biomes.generator, &mut g.kind) {
            if !b.keep_off.contains(&p.digs.layer) {
                b.keep_off.push(p.digs.layer.clone());
            }
        }
    }
    made
}

/// Puts the outlines of the fields into their shape layer, instead of those there, and has the
/// Fields generator and the biomes know of them.
pub fn put_fields(w: &mut World, p: &Planner, shapes: Vec<crate::shapes::MapShape>) {
    let name = p.farmland.layer.clone();
    match w.shape_layers.iter_mut().find(|l| l.name == name) {
        Some(l) => l.shapes = shapes,
        None => w.shape_layers.push(ShapeLayer { name: name.clone(), visible: true, shapes }),
    }
    for g in &mut w.generators {
        if Some(g.id) == p.fields.generator {
            g.target = GenTarget::Layer(name.clone());
        }
        if let (true, GeneratorKind::Biomes(b)) = (Some(g.id) == p.biomes.generator, &mut g.kind) {
            if !b.keep_off.contains(&name) {
                b.keep_off.push(name.clone());
            }
        }
    }
}
