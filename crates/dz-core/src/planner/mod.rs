//! The planner: a whole map made step by step with the generators there are.
//!
//! It makes nothing itself. It knows the order of the steps, which generator of the project does
//! each, and whether what a step made still fits its settings and the steps before it. The one
//! thing of its own are the outlines of the fields round the places ([`fields`]), which the
//! Fields generator then sows.
//!
//! The rivers and lakes come from the Biomes generator, which runs twice: first for its water
//! alone, so that places and roads know it, and at the end for all the rest, round what was
//! built. The second time it keeps the water ([`crate::biomes::BiomeGen::keep_water`]).
pub mod fields;
#[cfg(test)]
mod tests;

use crate::biomes::BiomeGen;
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
    Buildings,
    Fields,
    Biomes,
}

impl Step {
    pub const ALL: [Step; 7] = [Step::Terrain, Step::Water, Step::Places, Step::Roads, Step::Buildings, Step::Fields, Step::Biomes];

    pub fn name(self) -> &'static str {
        match self {
            Step::Terrain => "Terrain",
            Step::Water => "Rivers and lakes",
            Step::Places => "Settlements",
            Step::Roads => "Roads and motorways",
            Step::Buildings => "Buildings",
            Step::Fields => "Fields",
            Step::Biomes => "Forests, ground and satellite",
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
            Step::Fields => matches!(k, GeneratorKind::Fields(_)),
            Step::Buildings => false,
        }
    }
}

/// How a step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    /// Not made yet.
    New,
    Done,
    /// Its settings, or a step before it, changed since it was made.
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
    pub terrain: StepState,
    pub water: StepState,
    pub places: StepState,
    pub roads: StepState,
    pub buildings: StepState,
    pub fields: StepState,
    pub biomes: StepState,
    pub farmland: fields::Farmland,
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
            p.step_mut(s).on = true;
        }
        let (lo, hi) = w.base.data.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        p.terrain.on = hi - lo < FLAT;
        p.adopt(w);
        for s in Step::ALL {
            let made = match s {
                Step::Terrain => false,
                Step::Buildings => p.towns(w).iter().any(|t| find(w, Some(*t)).is_some_and(has_made)),
                Step::Water => find(w, p.generator(s)).is_some_and(|g| !g.courses.is_empty() || !g.ponds.is_empty()),
                Step::Biomes => find(w, p.generator(s)).is_some_and(|g| g.mask_modifier.is_some() || g.sat_modifier.is_some()),
                _ => find(w, p.generator(s)).is_some_and(has_made),
            };
            if made {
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
            Step::Buildings => &self.buildings,
            Step::Fields => &self.fields,
            Step::Biomes => &self.biomes,
        }
    }

    pub fn step_mut(&mut self, s: Step) -> &mut StepState {
        match s {
            Step::Terrain => &mut self.terrain,
            Step::Water => &mut self.water,
            Step::Places => &mut self.places,
            Step::Roads => &mut self.roads,
            Step::Buildings => &mut self.buildings,
            Step::Fields => &mut self.fields,
            Step::Biomes => &mut self.biomes,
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

    /// Takes generators of the map for steps that have none, or whose own was deleted. Those
    /// that work on a part of the map stay out of it.
    pub fn adopt(&mut self, w: &World) {
        for s in Step::ALL.into_iter().filter(|s| !matches!(s, Step::Water | Step::Buildings)) {
            if find(w, self.step(s).generator).is_none_or(|g| !s.is_kind(&g.kind)) {
                let layer = GenTarget::Layer(self.farmland.layer.clone());
                let target = if s == Step::Fields { layer } else { GenTarget::Map };
                self.step_mut(s).generator = w.generators.iter().find(|g| s.is_kind(&g.kind) && g.target == target).map(|g| g.id);
            }
        }
    }

    /// Makes the generator of a step where there is none, called `name`. True when it did.
    pub fn ensure(&mut self, w: &mut World, s: Step, name: &str) -> bool {
        self.adopt(w);
        if s == Step::Buildings || self.generator(s).is_some() {
            return false;
        }
        let mut target = GenTarget::Map;
        let kind = match s {
            Step::Terrain => GeneratorKind::Landform(Default::default()),
            Step::Water | Step::Biomes => GeneratorKind::Biomes(Box::new(BiomeGen { keep_water: true, ..Default::default() })),
            // The roads come first: the planner lets the places build after them.
            Step::Places => GeneratorKind::Places(Box::new(PlacesGen { build: false, ..PlacesGen::for_world(w, TownRegion::Chernarus) })),
            Step::Roads => GeneratorKind::Roads(Default::default()),
            Step::Fields => {
                target = GenTarget::Layer(self.farmland.layer_in(w));
                GeneratorKind::Fields(Default::default())
            }
            Step::Buildings => return false,
        };
        let id = new_id();
        w.generators.push(GeneratorInstance::new(id, name.to_string(), kind, target));
        self.step_mut(if s == Step::Water { Step::Biomes } else { s }).generator = Some(id);
        true
    }

    /// A number that changes with the settings of a step.
    pub fn settings(&self, w: &World, s: Step) -> u64 {
        let Some(g) = find(w, self.generator(s)) else {
            let towns = self.towns(w);
            let kinds: Vec<_> = w.generators.iter().filter(|g| s == Step::Buildings && towns.contains(&g.id)).map(|g| (g.id, &g.kind, &g.target)).collect();
            return number(&json(&kinds));
        };
        number(&match (&g.kind, s) {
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
            (k, _) => json(k),
        })
    }

    pub fn state(&self, w: &World, s: Step) -> State {
        let me = self.step(s);
        if !me.on {
            return State::Off;
        }
        let gone = if s == Step::Buildings { self.towns(w).is_empty() } else { find(w, self.generator(s)).is_none() };
        if me.at == 0 || gone {
            return State::New;
        }
        let before = Step::ALL.iter().take_while(|b| **b != s);
        if before.map(|b| self.step(*b)).any(|b| b.on && b.at > me.at) || self.settings(w, s) != me.key {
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
        // One place built again keeps the rest as they were.
        if self.buildings.at > 0 && self.towns(w).contains(&id) {
            self.buildings.key = self.settings(w, Step::Buildings);
        }
    }

    /// The steps to make so that all that are on are done, from the first one that is not.
    pub fn left(&self, w: &World) -> Vec<Step> {
        let mut out: Vec<Step> = Vec::new();
        for s in Step::ALL {
            let state = self.state(w, s);
            if state != State::Off && (!out.is_empty() || state != State::Done) {
                out.push(s);
            }
        }
        out
    }
}

/// The plan of a map, begun when it has none.
pub fn plan_of(w: &World) -> Planner {
    let mut p = w.meta.planner.clone().unwrap_or_else(|| Planner::of(w));
    p.adopt(w);
    p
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
