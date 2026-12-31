//! The settlement network: where the cities, towns, villages and hamlets of a map lie.
//!
//! The generator only chooses the places, names them and hands each to a generator of its own
//! ([`crate::town`]), so a place can be changed afterwards like any other. The names go into the
//! key points of the map, which the game's map, the place-name signs and the mission read.
//!
//! How many places there are was counted on the game's maps: Chernarus has 2 cities, 16 towns and
//! 59 villages on 236 km² (a good quarter of it sea), Livonia 5 towns and 25 villages on 164 km².
//! The nearest neighbour is half of the time within 1.0 km on Chernarus and 1.4 km on Livonia, and
//! hardly ever closer than 500 m.
use crate::edit::Change;
use crate::keypoints::{is_town, KeyPoint};
use crate::library::{new_id, GenTarget, GeneratorInstance, GeneratorKind};
use crate::terrain::{Heightmap, Rect};
use crate::town::{TownGen, TownRegion, TownSize};
use crate::world::World;
use crate::Job;
use anyhow::{bail, Result};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub mod names;
mod site;
#[cfg(test)]
mod tests;

/// One place of the network.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub id: u64,
    pub name: String,
    pub pos: [f32; 2],
    pub size: TownSize,
    /// Changed or fixed by hand: choosing the places again leaves it as it is.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// Left out: nothing is built here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// The generator that builds it, once there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub town: Option<u64>,
    /// The key point written for it: its name and where it lies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<(String, f32, f32)>,
    /// Custom town generator settings edited before the town generator is created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Box<TownGen>>,
}

impl Default for Place {
    fn default() -> Self {
        Self { id: 0, name: String::new(), pos: [0.0; 2], size: TownSize::Village, kept: false, off: false, town: None, label: None, settings: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlacesGen {
    pub seed: u64,
    /// The map the places are built like, which also decides their names.
    pub region: TownRegion,
    pub cities: u32,
    pub towns: u32,
    pub villages: u32,
    pub hamlets: u32,
    /// Metres of open land left between the edges of two places.
    pub apart: f32,
    /// Metres from the edge of a place to the edge of the map.
    pub border: f32,
    /// Steepest ground, in degrees, that counts as fit for building.
    pub max_slope: f32,
    /// How much places are drawn to the sea, lakes and rivers, and into valleys, 0..1.
    pub water: f32,
    pub valleys: f32,
    /// Writes the names into the key points of the map.
    pub key_points: bool,
    /// Builds the places right after they are put on the map.
    pub build: bool,
    pub places: Vec<Place>,
    /// Places no longer in the list that still stand on the map, until the generator runs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<Place>,
    /// The settings the places were chosen with: see [`PlacesGen::settings_key`].
    #[serde(skip_serializing_if = "String::is_empty")]
    pub chosen: String,
}

impl Default for PlacesGen {
    fn default() -> Self {
        Self { seed: 1, region: TownRegion::Chernarus, cities: 1, towns: 3, villages: 12, hamlets: 6, apart: 350.0, border: 120.0, max_slope: 9.0, water: 0.5, valleys: 0.5, key_points: true, build: true, places: Vec::new(), gone: Vec::new(), chosen: String::new() }
    }
}

/// The metres round the middle of a place of this size that it covers.
pub fn radius(size: TownSize) -> f32 {
    match size {
        TownSize::Hamlet => 120.0,
        TownSize::Village => 220.0,
        TownSize::SmallTown => 330.0,
        TownSize::City => 480.0,
    }
}

/// The key point type of a place of this size.
fn key_kind(size: TownSize) -> &'static str {
    match size {
        TownSize::Hamlet => "NameLocal",
        TownSize::Village => "NameVillage",
        TownSize::SmallTown => "NameCity",
        TownSize::City => "NameCityCapital",
    }
}

/// A place that is on the map without this generator.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub name: String,
    pub pos: [f32; 2],
    pub radius: f32,
    pub size: TownSize,
}

/// The towns and named places of the map that generator `id` did not make.
pub fn standing(w: &World, id: Option<u64>) -> Vec<Standing> {
    let network = id.and_then(|id| w.generators.iter().find(|g| g.id == id)).and_then(|g| if let GeneratorKind::Places(g) = &g.kind { Some(&**g) } else { None });
    outside(w, &network.into_iter().collect::<Vec<_>>())
}

/// Every place of the map: those of its settlement networks, built or not, and all others.
pub fn everywhere(w: &World) -> Vec<Standing> {
    let networks: Vec<&PlacesGen> = w.generators.iter().filter_map(|g| if let GeneratorKind::Places(g) = &g.kind { Some(&**g) } else { None }).collect();
    let mut out: Vec<Standing> = networks.iter().flat_map(|g| g.on()).map(|p| Standing { name: p.name.clone(), pos: p.pos, radius: radius(p.size), size: p.size }).collect();
    out.extend(outside(w, &networks));
    out
}

/// The towns and named places that none of `networks` made.
fn outside(w: &World, networks: &[&PlacesGen]) -> Vec<Standing> {
    let (mut mine, mut labels) = (HashSet::new(), Vec::new());
    for g in networks {
        for p in g.places.iter().chain(&g.gone) {
            mine.extend(p.town);
            labels.extend(p.label.clone());
        }
    }
    let mut out: Vec<Standing> = Vec::new();
    for g in w.generators.iter().filter(|g| !mine.contains(&g.id)) {
        if let (GeneratorKind::Town(t), GenTarget::Point(p)) = (&g.kind, &g.target) {
            out.push(Standing { name: g.name.clone(), pos: *p, radius: t.radius, size: t.size });
        }
    }
    for k in w.keypoints.iter().filter(|k| is_town(&k.kind)) {
        if labels.iter().any(|l| is_label(k, l)) {
            continue;
        }
        let pos = [k.x, k.z];
        if out.iter().any(|s| (s.pos[0] - pos[0]).hypot(s.pos[1] - pos[1]) < s.radius) {
            continue;
        }
        let size = match crate::keypoints::tb_kind(&k.kind) { "NameCityCapital" => TownSize::City, "NameCity" => TownSize::SmallTown, _ => TownSize::Village };
        out.push(Standing { name: if k.text.trim().is_empty() { k.name.clone() } else { k.text.clone() }, pos, radius: radius(size), size });
    }
    out
}

/// Whether a key point is the one written as `label`.
fn is_label(k: &KeyPoint, label: &(String, f32, f32)) -> bool {
    k.name == label.0 && (k.x - label.1).abs() < 0.5 && (k.z - label.2).abs() < 0.5
}

impl PlacesGen {
    /// Settings with as many places as suit the land of the map.
    pub fn for_world(w: &World, region: TownRegion) -> Self {
        let mut g = Self { region, ..Default::default() };
        g.fit_counts(w);
        g
    }

    /// Sets how many places there are by how much land the map has.
    /// Counts suitable for the map's dry land, or for the given polygon area when non-empty.
    pub fn fit_counts(&mut self, w: &World) {
        self.fit_counts_in(w, &[]);
    }

    pub fn fit_counts_in(&mut self, w: &World, area: &[Vec<[f32; 2]>]) {
        let cell = w.height.cell;
        let cols = w.height.cols;
        let dry = w.height.data.iter().enumerate().filter(|(k, h)| {
            if **h <= w.meta.sea_level {
                return false;
            }
            if area.is_empty() {
                return true;
            }
            let p = [(k % cols) as f32 * cell, (k / cols) as f32 * cell];
            crate::planner::in_polygons(area, p)
        }).count();
        let km2 = dry as f32 * cell * cell / 1e6;
        let of = |per_100: f32| (km2 * per_100 / 100.0).round() as u32;
        (self.cities, self.towns, self.villages, self.hamlets) = (of(1.0), of(4.0).max(u32::from(km2 > 12.0)), of(16.0).max(1), of(7.0));
    }

    pub fn count(&self, size: TownSize) -> u32 {
        match size {
            TownSize::Hamlet => self.hamlets,
            TownSize::Village => self.villages,
            TownSize::SmallTown => self.towns,
            TownSize::City => self.cities,
        }
    }

    /// The settings that decide which places are chosen, as text.
    pub fn settings_key(&self) -> String {
        format!("{} {:?} {} {} {} {} {} {} {} {} {}", self.seed, self.region, self.cities, self.towns, self.villages, self.hamlets, self.apart, self.border, self.max_slope, self.water, self.valleys)
    }

    /// The places in the list were not chosen with the settings as they are now.
    pub fn out_of_date(&self) -> bool {
        self.chosen != self.settings_key()
    }

    /// Takes what was chosen with the settings as they are.
    pub fn take(&mut self, c: Chosen) {
        (self.places, self.gone, self.chosen) = (c.places, c.gone, self.settings_key());
    }

    /// For a copy of the generator: places of its own, not those the first one made.
    pub fn forget_made(&mut self) {
        self.gone.clear();
        for p in &mut self.places {
            (p.town, p.label) = (None, None);
        }
    }

    /// Takes a place out of the list. What it made goes when the generator runs.
    pub fn remove(&mut self, id: u64) {
        if let Some(k) = self.places.iter().position(|p| p.id == id) {
            let p = self.places.remove(k);
            if p.town.is_some() || p.label.is_some() {
                self.gone.push(p);
            }
        }
    }

    /// Takes the key points it wrote off the map, except those someone has changed since.
    pub fn take_labels(&self, points: &mut Vec<KeyPoint>) {
        let labels: Vec<_> = self.places.iter().chain(&self.gone).filter_map(|p| p.label.as_ref()).collect();
        points.retain(|k| !labels.iter().any(|l| is_label(k, l)));
    }

    /// Leaves out the places whose generators `towns` were deleted by hand.
    pub fn leave_out(&mut self, towns: &[u64]) {
        let deleted = |p: &Place| p.town.is_some_and(|t| towns.contains(&t));
        self.places.iter_mut().filter(|p| deleted(p)).for_each(|p| (p.off, p.town) = (true, None));
        self.gone.iter_mut().filter(|p| deleted(p)).for_each(|p| p.town = None);
    }

    /// The places that are built.
    pub fn on(&self) -> impl Iterator<Item = &Place> {
        self.places.iter().filter(|p| !p.off)
    }
}

/// What the choice of places has to know about a map, for working on another thread.
pub struct Survey {
    height: Heightmap,
    sea: f32,
    marks: crate::analysis::Landmarks,
    standing: Vec<Standing>,
    /// The texts of the key points.
    texts: Vec<String>,
    /// Optional shape polygons restricting where places may be chosen.
    pub area: Vec<Vec<[f32; 2]>>,
}

impl Survey {
    /// The map without what was built for places and roads, so that the same settings give the
    /// same places when generator `id` runs again.
    pub fn of(w: &World, id: Option<u64>) -> Self {
        let mut marks = crate::analysis::Landmarks::of(w);
        // Rivers with water of their own are known by their course.
        marks.water_points.extend(w.generators.iter().flat_map(|g| &g.courses).flat_map(|c| c.points.iter().map(|p| [p[0], p[1]])));
        let mut texts: Vec<String> = w.keypoints.iter().map(|k| k.text.clone()).collect();
        let gen = id.and_then(|id| w.generators.iter().find(|g| g.id == id));
        if let Some(GeneratorKind::Places(g)) = gen.map(|g| &g.kind) {
            texts.retain(|t| !g.places.iter().chain(&g.gone).any(|p| p.name == *t));
        }
        let area = gen
            .map(|g| crate::planner::target_polygons(w, &g.target))
            .unwrap_or_default();
        // The land as it is without the ground levelled for places and roads.
        let built: Vec<u64> = w.generators.iter().filter(|g| matches!(g.kind, GeneratorKind::Town(_)) || !g.routes.is_empty()).flat_map(|g| crate::owned::own_modifiers(w, g.id)).collect();
        Self { height: w.land_without(&built), sea: w.meta.sea_level, marks, standing: standing(w, id), texts, area }
    }
}

/// What was chosen, and how many places found no room.
#[derive(Clone, Debug, Default)]
pub struct Chosen {
    pub places: Vec<Place>,
    pub gone: Vec<Place>,
    pub missing: u32,
}

/// Chooses the places on the land of a map: big ones first, each on the best ground that is far
/// enough from the others. Places kept by hand stay.
pub fn choose(land: &Survey, g: &PlacesGen, job: &Job) -> Result<Chosen> {
    job.stage("Looking for good places");
    let others = &land.standing;
    let texts = &land.texts;
    let land = site::Land::read(land, g);
    let area = land.area();
    if area < 40_000.0 {
        bail!("There is no land above the sea to build on");
    }
    let mut taken: Vec<([f32; 2], f32, TownSize)> = others.iter().map(|s| (s.pos, s.radius, s.size)).collect();
    let mut places: Vec<Place> = g.places.iter().filter(|p| p.kept || p.off).cloned().collect();
    // Where a place was left out by hand, no other one comes.
    taken.extend(places.iter().map(|p| (p.pos, radius(p.size), p.size)));
    // The generators of the places there were go on with the places chosen now, those of the same
    // size first: what was set in them is not lost by moving a place.
    let mut spare: Vec<Place> = g.places.iter().filter(|p| !p.kept && !p.off).chain(&g.gone).filter(|p| p.town.is_some() || p.label.is_some()).cloned().collect();
    let mut rng = StdRng::seed_from_u64(g.seed);
    let mut missing = 0;
    let mut found: Vec<(TownSize, [f32; 2])> = Vec::new();
    for size in [TownSize::City, TownSize::SmallTown, TownSize::Village, TownSize::Hamlet] {
        job.check()?;
        let (r, wanted) = (radius(size), g.count(size));
        let have = places.iter().filter(|p| p.size == size).count() as u32;
        let mut left = wanted.saturating_sub(have);
        if left == 0 {
            continue;
        }
        let spots = land.spots(g, r, 0.5, || rng.gen::<f32>());
        // Places of a kind lie spread over the land, closer together only when it runs out.
        let mut spread = 0.72 * (area / wanted.max(1) as f32).sqrt();
        for least in [0.85, 0.8, 0.72, 0.6, 0.5] {
            for s in &spots {
                if left == 0 {
                    break;
                }
                let free = taken.iter().all(|(p, q, z)| {
                    let d = (p[0] - s.pos[0]).hypot(p[1] - s.pos[1]);
                    d > r + q + g.apart && (*z != size || d > spread)
                });
                if free && s.share >= least {
                    taken.push((s.pos, r, size));
                    found.push((size, s.pos));
                    left -= 1;
                }
            }
            spread *= 0.75;
        }
        missing += left;
    }
    let used = others.iter().map(|s| s.name.clone()).chain(places.iter().map(|p| p.name.clone())).chain(texts.iter().cloned());
    let mut names = names::Names::new(g.region, used);
    for (size, pos) in found {
        let before = spare.iter().position(|p| p.size == size).map(|k| spare.remove(k));
        let name = names.next(size, &mut rng);
        places.push(match before {
            Some(b) => Place { name, pos, ..b },
            None => Place { id: new_id(), name, pos, size, ..Default::default() },
        });
    }
    Ok(Chosen { places, gone: spare, missing })
}

/// Another name for a place, in the style of the region.
pub fn another_name(w: &World, g: &PlacesGen, size: TownSize, seed: u64) -> String {
    let used = g.places.iter().map(|p| p.name.clone()).chain(w.keypoints.iter().map(|k| k.text.clone()));
    names::Names::new(g.region, used).next(size, &mut StdRng::seed_from_u64(seed))
}

/// What [`put`] changed.
#[derive(Default)]
pub struct Put {
    /// In the order they undo.
    pub changes: Vec<Change>,
    pub height: Option<Rect>,
    pub mask: Option<Rect>,
    /// The generators of the places, the biggest first.
    pub towns: Vec<u64>,
    /// Those of them with nothing on the map yet.
    pub empty: Vec<u64>,
}

/// Makes a generator and a key point for each place of generator `id`, changes those of places
/// that were moved, renamed or resized, and takes away those of places that are gone. What a
/// moved place had built goes too, to be built anew where it lies now. Takes the places
/// `chosen` first, if there are any.
pub fn put(w: &mut World, id: u64, chosen: Option<Chosen>) -> Put {
    let Some(GeneratorKind::Places(g)) = w.generators.iter().find(|g| g.id == id).map(|g| g.kind.clone()) else { return Put::default() };
    let mut g = *g;
    let has_chosen = chosen.is_some();
    if let Some(c) = chosen {
        g.take(c);
    }
    let (generators, keypoints) = (w.generators.clone(), w.keypoints.clone());
    g.take_labels(&mut w.keypoints);
    let mut gone: Vec<u64> = std::mem::take(&mut g.gone).iter().filter_map(|p| p.town).collect();
    let mut changed = Vec::new();
    for p in &mut g.places {
        // A generator deleted by hand is made anew.
        let town = p.town.and_then(|t| w.generators.iter().find(|x| x.id == t)).and_then(|x| if let GeneratorKind::Town(t) = &x.kind { Some((x.id, t, &x.target)) } else { None });
        p.town = town.map(|t| t.0);
        if p.off {
            gone.extend(p.town.take());
        } else if let Some((t, town, target)) = town {
            let needs_renew = has_chosen && !p.kept && p.settings.is_none() && (town.size, town.region) != (p.size, g.region);
            if *target != GenTarget::Point(p.pos) || needs_renew {
                changed.push(t);
            }
        }
    }
    let taken = crate::owned::take_off(w, &gone, &changed);
    let mut out = Put { height: taken.height, mask: taken.mask, changes: taken.changes, ..Default::default() };
    let seed = g.seed;
    for (k, p) in g.places.iter_mut().enumerate().filter(|(_, p)| !p.off) {
        match p.town.and_then(|t| w.generators.iter_mut().find(|x| x.id == t)) {
            Some(x) => {
                x.name = p.name.clone();
                x.target = GenTarget::Point(p.pos);
                if let GeneratorKind::Town(t) = &mut x.kind {
                    if let Some(custom) = p.settings.take() {
                        *t = custom;
                    } else if has_chosen && !p.kept && (t.size, t.region) != (p.size, g.region) {
                        t.renew(g.region, p.size);
                    }
                }
            }
            None => {
                let t = if let Some(custom) = p.settings.take() {
                    *custom
                } else {
                    let mut t = TownGen::preset(g.region, p.size);
                    t.seed = (seed.wrapping_mul(6364136223846793005).wrapping_add(k as u64 * 7919 + 1) >> 20).max(1);
                    t
                };
                let town = new_id();
                w.generators.push(GeneratorInstance::new(town, p.name.clone(), GeneratorKind::Town(Box::new(t)), GenTarget::Point(p.pos)));
                p.town = Some(town);
            }
        }
    }
    for p in &mut g.places {
        p.label = None;
        if p.off || !g.key_points {
            continue;
        }
        let (r, plain) = (radius(p.size), format!("Settlement_{}", names::plain(&p.name)));
        let name = std::iter::once(plain.clone()).chain((2..).map(|k| format!("{plain}{k}"))).find(|n| !w.keypoints.iter().any(|k| k.name == *n)).unwrap_or(plain);
        w.keypoints.push(KeyPoint { name: name.clone(), kind: key_kind(p.size).into(), x: p.pos[0], z: p.pos[1], width: r, height: r, text: p.name.clone(), ..Default::default() });
        p.label = Some((name, p.pos[0], p.pos[1]));
    }
    let mut order: Vec<&Place> = g.on().collect();
    order.sort_by(|a, b| radius(b.size).total_cmp(&radius(a.size)));
    out.towns = order.iter().filter_map(|p| p.town).collect();
    out.empty = out.towns.iter().copied().filter(|t| w.generators.iter().any(|x| x.id == *t && x.objects.is_empty() && x.routes.is_empty())).collect();
    if let Some(x) = w.generators.iter_mut().find(|x| x.id == id) {
        x.kind = GeneratorKind::Places(Box::new(g));
    }
    out.changes.retain(|c| !matches!(c, Change::Generators(_)));
    out.changes.push(Change::Generators(generators));
    if w.keypoints != keypoints {
        out.changes.push(Change::KeyPoints(keypoints));
    }
    out
}
