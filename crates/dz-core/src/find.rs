//! Finding objects of the map by what they are and where they stand: the model, the layer, who
//! placed them, the ground under them and how they are turned and sized.
//!
//! The pieces of roads are never found, as they move and go only with their road, and neither is
//! what the tools may not change (hidden or locked layers, layers of others in team work).
use crate::analysis::{Conditions, TerrainMaps};
use crate::model_info::ModelDb;
use crate::noise::Perlin;
use crate::objects::{Obj, ObjectStore};
use crate::world::World;
use rayon::prelude::*;
use std::collections::HashSet;

/// Who put an object on the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlacedBy {
    #[default]
    Anyone,
    /// Placed by hand or imported.
    Hand,
    Generator,
}

/// What the objects looked for are like. Whatever is left empty fits every object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectQuery {
    /// Words of the model path; see [`TextFilter`].
    pub text: String,
    pub layer: Option<u16>,
    pub placed_by: PlacedBy,
    /// The ground at the origin of the object.
    pub ground: Conditions,
    /// Metres between the ground and the bottom of the object; below 0 it is sunk in.
    pub over_ground: Option<[f32; 2]>,
    pub scale: Option<[f32; 2]>,
    /// How far the object leans from upright, in degrees.
    pub tilt: Option<[f32; 2]>,
}

impl ObjectQuery {
    /// Fits every object.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.layer.is_none() && self.placed_by == PlacedBy::Anyone && self.ground.is_empty() && self.over_ground.is_none() && self.scale.is_none() && self.tilt.is_none()
    }
}

/// Text to look for, as typed: every word must be there, a word after a minus must not, and a
/// comma stands between alternatives. `wreck -boat, barrel` finds wrecks other than boats, and
/// barrels. An everyday word also finds the names the game uses for it, in any language of the
/// interface: `pine` and `sosna` find `t_PinusSylvestris` (see [`crate::concepts`]).
///
/// Words with a colon say where to look instead of what (see [`Scope`]): `in:plants sosna` finds
/// pines only in the folders whose name starts with `plants`.
pub struct TextFilter {
    alts: Vec<(Vec<Term>, Vec<Term>)>,
    /// Where to look, from the `in:` and `used:` words.
    pub scope: Scope,
}

/// Where a search looks, from words with a colon. They hold for the whole text, whatever the
/// commas between them:
/// - `in:plants` a folder of the work drive whose name starts with `plants`, at any depth;
///   `in:dz\plants` a path from the top of the drive,
/// - `in:templates`, `in:templates:<library>` the Terrain Builder template libraries of the project,
/// - `in:my:<folder>` a folder of the user in the Content Browser,
/// - `-in:...` anywhere but there,
/// - `generator:<name>`, `preset:<name>`, `prefab:<name>`, `biome:<name>` only the models a
///   generator (of the library, built in or on the map), an object preset, a prefab or a biome
///   places, by a word its name starts with (see [`crate::uses`]); with a minus, all but those,
/// - `used:` only models already on the map, `-used:` only those that are not.
///
/// Several `in:` words look in any of their places.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scope {
    pub inside: Vec<Place>,
    pub outside: Vec<Place>,
    pub used: Option<bool>,
}

/// A place an `in:` word names.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// The start of a folder of the work drive, lower case with backslashes.
    Drive(String),
    /// The template libraries whose name starts with this, or all of them.
    Templates(Option<String>),
    /// The folders of the user whose name, or a part of it, starts with this ("" for all).
    Mine(String),
    /// The generators whose name, or a word of it, starts with this.
    Generator(String),
    Preset(String),
    Prefab(String),
    Biome(String),
}

impl Place {
    /// The place `in:<text>` names, `text` in lower case.
    pub fn parse(text: &str) -> Option<Place> {
        let text = text.trim_start_matches('\\');
        Some(match text.split_once(':') {
            _ if text == "templates" => Place::Templates(None),
            _ if text == "my" => Place::Mine(String::new()),
            Some(("templates", lib)) => Place::Templates(Some(lib.to_string())),
            Some(("my", folder)) => Place::Mine(folder.replace('\\', "/").trim_matches('/').to_string()),
            _ if text.is_empty() || text == "\\" => return None,
            _ => Place::Drive(text.to_string()),
        })
    }
}

/// What a search needs to know of the places that are not folders of the work drive.
#[derive(Clone, Copy, Default)]
pub struct Places<'a> {
    /// The template libraries of the project: (name, models).
    pub templates: &'a [(String, Vec<String>)],
    /// The folders of the user.
    pub folders: &'a [crate::library::AssetFolder],
    /// The user's generators, presets, prefabs and biomes.
    pub library: Option<&'a crate::library::Library>,
    pub built_in_generators: &'a [crate::library::GeneratorPreset],
    pub built_in_objects: &'a [crate::library::ObjectPreset],
    pub built_in_prefabs: &'a [crate::library::Prefab],
    /// The generators placed on the map.
    pub map_generators: &'a [crate::library::GeneratorInstance],
    /// The name the interface shows for a name of the program, when it is translated.
    pub shown: Option<&'a dyn Fn(&str) -> String>,
}

/// A [`Scope`] made ready to test many models.
pub struct ScopeTest {
    inside: Vec<PlaceTest>,
    outside: Vec<PlaceTest>,
    used: Option<bool>,
}

enum PlaceTest {
    Drive(String),
    Models(HashSet<String>),
    /// Models by [`crate::uses::model_name`].
    Names(HashSet<String>),
}

/// True when folder `name` lies where `start` says: with a `sep` in it, a path from the top that
/// the folder starts with (`dz\plants` takes `dz\plants_bliss` too, `dz\plants\` only that
/// folder and those in it); without one, a part of the folder that starts with it. Spaces of
/// the name count as `_`, as a word of a search holds none.
fn folder_starts(name: &str, start: &str, sep: char) -> bool {
    let name = name.replace(' ', "_");
    if start.contains(sep) {
        format!("{name}{sep}").starts_with(start)
    } else {
        name.split(sep).any(|part| part.starts_with(start))
    }
}

impl PlaceTest {
    fn fits(&self, path: &str) -> bool {
        match self {
            PlaceTest::Drive(start) => folder_starts(path.rsplit_once('\\').map_or("", |p| p.0), start, '\\'),
            PlaceTest::Models(models) => models.contains(path),
            PlaceTest::Names(names) => names.contains(&crate::uses::model_name(path)),
        }
    }
}

impl Scope {
    /// Takes a word that says where to look, in lower case; false for any other word.
    fn take(&mut self, word: &str) -> bool {
        let (minus, rest) = match word.strip_prefix('-') { Some(r) => (true, r), None => (false, word) };
        if rest == "used:" {
            self.used = Some(!minus);
            return true;
        }
        let place = if let Some(place) = rest.strip_prefix("in:") {
            Place::parse(place)
        } else if let Some((key, name)) = rest.split_once(':') {
            let name = name.to_string();
            match key {
                "generator" => (!name.is_empty()).then_some(Place::Generator(name)),
                "preset" => (!name.is_empty()).then_some(Place::Preset(name)),
                "prefab" => (!name.is_empty()).then_some(Place::Prefab(name)),
                "biome" => (!name.is_empty()).then_some(Place::Biome(name)),
                _ => return false,
            }
        } else {
            return false;
        };
        if let Some(p) = place {
            if minus { self.outside.push(p) } else { self.inside.push(p) }
        }
        true
    }
    /// Looks everywhere.
    pub fn is_empty(&self) -> bool {
        self.inside.is_empty() && self.outside.is_empty() && self.used.is_none()
    }
    /// True when it names the template libraries of the project.
    pub fn in_templates(&self) -> bool {
        self.inside.iter().any(|p| matches!(p, Place::Templates(_)))
    }
    pub fn test(&self, places: &Places) -> ScopeTest {
        use crate::uses::{biome_models, generator_models, name_fits, prefab_models, preset_models, Sources};
        let sources = Sources { library: places.library, built_in_objects: places.built_in_objects };
        // A name of the program fits in English or as the interface shows it.
        let fits = |name: &str, word: &str| name_fits(name, word) || places.shown.is_some_and(|shown| name_fits(&shown(name), word));
        let lib = places.library;
        let test = |p: &Place| match p {
            Place::Generator(word) => {
                let kinds = lib.into_iter().flat_map(|l| &l.generators).chain(places.built_in_generators).filter(|g| fits(&g.name, word)).map(|g| &g.kind);
                let placed = places.map_generators.iter().filter(|g| fits(&g.name, word)).map(|g| &g.kind);
                PlaceTest::Names(kinds.chain(placed).flat_map(|k| generator_models(k, &sources)).collect())
            }
            Place::Preset(word) => PlaceTest::Names(lib.into_iter().flat_map(|l| &l.objects).chain(places.built_in_objects).filter(|p| fits(&p.name, word)).flat_map(preset_models).collect()),
            Place::Prefab(word) => PlaceTest::Names(lib.into_iter().flat_map(|l| &l.prefabs).chain(places.built_in_prefabs).filter(|p| fits(&p.name, word)).flat_map(prefab_models).collect()),
            Place::Biome(word) => PlaceTest::Names(crate::biomes::all(lib.map_or(&[][..], |l| &l.biomes[..])).filter(|b| fits(&b.name, word)).flat_map(|b| biome_models(b, &sources)).collect()),
            Place::Drive(start) => PlaceTest::Drive(start.clone()),
            Place::Templates(lib) => PlaceTest::Models(places.templates.iter().filter(|(name, _)| lib.as_ref().is_none_or(|l| name.to_lowercase().replace(' ', "_").starts_with(l.as_str()))).flat_map(|(_, m)| m.iter().map(|m| m.to_lowercase())).collect()),
            Place::Mine(folder) => PlaceTest::Models(places.folders.iter().filter(|f| folder.is_empty() || folder_starts(&f.name.to_lowercase(), folder, '/')).flat_map(|f| f.models.iter().map(|m| m.to_lowercase())).collect()),
        };
        ScopeTest { inside: self.inside.iter().map(test).collect(), outside: self.outside.iter().map(test).collect(), used: self.used }
    }
}

impl ScopeTest {
    /// True when a model, by its path in lower case, lies where the search looks; `used` when it
    /// is on the map.
    pub fn fits(&self, path: &str, used: bool) -> bool {
        (self.inside.is_empty() || self.inside.iter().any(|p| p.fits(path)))
            && !self.outside.iter().any(|p| p.fits(path))
            && self.used.is_none_or(|u| u == used)
    }
}

/// A typed word and what else it may be found as.
struct Term {
    word: String,
    also: Vec<&'static str>,
}

impl Term {
    fn new(word: &str) -> Self {
        Self { word: word.to_string(), also: crate::concepts::patterns(word) }
    }
    fn found(&self, text: &str) -> bool {
        text.contains(&self.word) || self.also.iter().any(|p| crate::concepts::found(p, text))
    }
    /// How well the word fits a path, 0 best: as a whole word of the file name (0), at the start
    /// of one (1), inside one (3), then only in its folders (5). What it stands for counts one
    /// less well than the word itself, but a file name that starts as the game names that kind
    /// (`t_` for a tree) counts as a whole word, so "tree" finds the trees before a tree root.
    fn rank(&self, text: &str) -> Option<u32> {
        let name = crate::concepts::file_name(text);
        let name = name.strip_suffix(".p3d").unwrap_or(name);
        let in_name = |w: &str| -> Option<u32> {
            let words = name.split(|c: char| !c.is_alphanumeric());
            let mut best = None::<u32>;
            for part in words {
                let r = if part == w || part.strip_prefix(w).is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit())) {
                    0
                } else if part.starts_with(w) {
                    1
                } else {
                    continue;
                };
                best = Some(best.map_or(r, |b| b.min(r)));
            }
            best.or_else(|| name.contains(w).then_some(3))
        };
        let own = in_name(&self.word).or_else(|| text.contains(&self.word).then_some(5));
        let also = self.also.iter().filter_map(|p| match p.strip_prefix('\\') {
            Some(start) => name.starts_with(start).then_some(0),
            None => in_name(p).map(|r| r + 1).or_else(|| text.contains(p).then_some(6)),
        }).min();
        match (own, also) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

impl TextFilter {
    pub fn new(text: &str) -> Self {
        let text = text.to_lowercase().replace('/', "\\");
        let mut scope = Scope::default();
        let alts = text.split(',').filter_map(|part| {
            let words: Vec<&str> = part.split_whitespace().filter(|w| !scope.take(w)).collect();
            let (without, with): (Vec<&str>, Vec<&str>) = words.into_iter().partition(|w| w.starts_with('-'));
            let without: Vec<Term> = without.iter().map(|w| &w[1..]).filter(|w| !w.is_empty()).map(Term::new).collect();
            (!with.is_empty() || !without.is_empty()).then(|| (with.iter().map(|w| Term::new(w)).collect(), without))
        }).collect();
        Self { alts, scope }
    }
    /// No words to look for were typed (there may be a [`Scope`]).
    pub fn is_empty(&self) -> bool {
        self.alts.is_empty()
    }
    pub fn fits(&self, text: &str) -> bool {
        if self.alts.is_empty() {
            return true;
        }
        let text = text.to_lowercase();
        self.alts.iter().any(|(with, without)| with.iter().all(|w| w.found(&text)) && !without.iter().any(|w| w.found(&text)))
    }
    /// How well a path or name fits, lower first, or `None` when it does not fit. Each word
    /// counts by where it is found (see `Term::rank`); the best of the alternatives counts.
    pub fn rank(&self, text: &str) -> Option<u32> {
        if self.alts.is_empty() {
            return Some(0);
        }
        let text = text.to_lowercase();
        self.alts.iter().filter(|(_, without)| !without.iter().any(|w| w.found(&text))).filter_map(|(with, _)| {
            with.iter().map(|w| w.rank(&text)).sum::<Option<u32>>()
        }).min()
    }
}

/// The words with a colon a search knows, with what each is followed by.
pub const SCOPE_WORDS: [&str; 6] = ["in:", "generator:", "preset:", "prefab:", "biome:", "used:"];

/// What a suggestion of [`suggest`] stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    /// One of [`SCOPE_WORDS`].
    Word,
    Drive,
    Templates,
    Mine,
    Generator,
    Preset,
    Prefab,
    Biome,
}

/// A way to end the word being typed in a search.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    /// The whole text of the search with the word ended.
    pub text: String,
    /// What to show: the place or the name.
    pub label: String,
    pub kind: SuggestionKind,
}

/// Most suggestions [`suggest`] gives.
pub const MOST_SUGGESTIONS: usize = 12;

/// Ways to end the last word of a search `text`: a word with a colon while one is being typed
/// (`gen` → `generator:`), then what may follow it: for `in:` the template libraries, the
/// folders of the user and the folders of the work drive (`drive_folders`, lower case with
/// backslashes), for `generator:` and the like their names, spaces written as `_`. Nothing when
/// the word is done or fits nothing.
pub fn suggest<'a>(text: &str, places: &Places, drive_folders: impl Iterator<Item = &'a str>) -> Vec<Suggestion> {
    let start = text.rfind(|c: char| c.is_whitespace() || c == ',').map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let (before, word) = text.split_at(start);
    let (minus, word) = match word.strip_prefix('-') { Some(w) => ("-", w), None => ("", word) };
    let lower = word.to_lowercase().replace('/', "\\");
    let mut out: Vec<Suggestion> = Vec::new();
    let mut add = |value: String, label: String, kind: SuggestionKind| {
        let text = format!("{before}{minus}{value}");
        if !out.iter().any(|s| s.text == text) && out.len() < MOST_SUGGESTIONS {
            out.push(Suggestion { text, label, kind });
        }
    };
    let Some((key, value)) = lower.split_once(':') else {
        // A word with a colon being typed.
        if lower.chars().count() >= 2 {
            for w in SCOPE_WORDS.iter().filter(|w| w.starts_with(&lower)) {
                add(w.to_string(), w.to_string(), SuggestionKind::Word);
            }
        }
        return out;
    };
    let shown = |name: &str| places.shown.map_or_else(|| name.to_string(), |f| f(name));
    let written = |name: &str| name.trim().replace(' ', "_");
    let names = |key: &str, kind: SuggestionKind, list: Vec<String>, add: &mut dyn FnMut(String, String, SuggestionKind)| {
        let mut list: Vec<String> = list.into_iter().filter(|n| value.is_empty() || crate::uses::name_fits(n, value)).collect();
        list.sort_by_key(|n| n.to_lowercase());
        list.dedup();
        for n in list {
            add(format!("{key}:{}", written(&n)), n, kind);
        }
    };
    let lib = places.library;
    match key {
        "in" => {
            let in_place = |p: &str| p.starts_with(value) || value.starts_with(p);
            if in_place("templates") && !places.templates.is_empty() {
                let lib_word = value.strip_prefix("templates:");
                if lib_word.is_none() && "templates".starts_with(value) {
                    add("in:templates".into(), shown("project templates"), SuggestionKind::Templates);
                }
                for (name, _) in places.templates {
                    if lib_word.is_none_or(|w| written(name).to_lowercase().starts_with(w)) {
                        add(format!("in:templates:{}", written(name)), name.clone(), SuggestionKind::Templates);
                    }
                }
            }
            if in_place("my") && places.folders.iter().any(|f| !f.name.is_empty()) {
                let folder_word = value.strip_prefix("my:");
                if folder_word.is_none() && "my".starts_with(value) {
                    add("in:my".into(), shown("My folders"), SuggestionKind::Mine);
                }
                for f in places.folders.iter().filter(|f| !f.name.is_empty()) {
                    if folder_word.is_none_or(|w| folder_starts(&f.name.to_lowercase(), &w.replace('\\', "/"), '/')) {
                        add(format!("in:my:{}", written(&f.name)), f.name.clone(), SuggestionKind::Mine);
                    }
                }
            }
            // Folders of the drive: those at the top while nothing is typed, else those that fit,
            // the shorter paths first; each ends in a backslash to mean only that folder.
            let mut found: Vec<&str> = drive_folders.filter(|f| !f.is_empty() && if value.is_empty() { !f.contains('\\') } else { let (parent, last) = f.rsplit_once('\\').unwrap_or(("", f)); if value.contains('\\') { format!("{f}\\").starts_with(value) } else { last.starts_with(value) && !parent.split('\\').any(|p| p.starts_with(value)) } }).collect();
            found.sort_by_key(|f| (f.matches('\\').count(), f.len(), *f));
            for f in found {
                add(format!("in:{f}\\"), f.to_string(), SuggestionKind::Drive);
            }
        }
        "generator" => {
            let list = lib.into_iter().flat_map(|l| &l.generators).chain(places.built_in_generators).map(|g| shown(&g.name)).chain(places.map_generators.iter().map(|g| g.name.clone())).collect();
            names("generator", SuggestionKind::Generator, list, &mut add);
        }
        "preset" => {
            let list = lib.into_iter().flat_map(|l| &l.objects).chain(places.built_in_objects).map(|p| shown(&p.name)).collect();
            names("preset", SuggestionKind::Preset, list, &mut add);
        }
        "prefab" => {
            let list = lib.into_iter().flat_map(|l| &l.prefabs).chain(places.built_in_prefabs).map(|p| shown(&p.name)).collect();
            names("prefab", SuggestionKind::Prefab, list, &mut add);
        }
        "biome" => {
            let list = crate::biomes::all(lib.map_or(&[][..], |l| &l.biomes[..])).map(|b| shown(&b.name)).collect();
            names("biome", SuggestionKind::Biome, list, &mut add);
        }
        _ => {}
    }
    // The word is already all there is to it.
    let same = |t: &str| t.to_lowercase().replace('/', "\\");
    out.retain(|s| same(&s.text) != same(text));
    out
}

/// How far an object leans from upright, in degrees.
pub fn tilt(o: &Obj) -> f32 {
    (o.pitch.to_radians().cos() * o.roll.to_radians().cos()).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The objects that fit the query, inside one of the outlines `areas` when there are any.
/// `maps` hold what the conditions on the ground need, `places` the places `in:` words may name.
pub fn find(w: &World, q: &ObjectQuery, areas: Option<&[Vec<[f32; 2]>]>, db: &ModelDb, maps: &TerrainMaps, places: &Places) -> Vec<u32> {
    let text = TextFilter::new(&q.text);
    let scope = text.scope.test(places);
    let models: Vec<bool> = w.objects.models.iter().map(|m| text.fits(&m.path) && scope.fits(&m.path.to_lowercase(), true)).collect();
    // The bottom of each model, read only when it is asked for.
    let infos: Vec<_> = if q.over_ground.is_some() { w.objects.models.par_iter().zip(&models).map(|(m, fits)| if *fits { db.get(&m.path) } else { Default::default() }).collect() } else { Vec::new() };
    let roads: HashSet<u32> = w.routes.iter().flat_map(|r| r.objects.iter().copied()).collect();
    let made: HashSet<u32> = if q.placed_by == PlacedBy::Anyone { HashSet::new() } else { w.generators.iter().flat_map(|g| g.objects.iter().copied()).collect() };
    let boxes: Option<Vec<[f32; 4]>> = areas.map(|a| a.iter().map(|ring| ring.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])).collect());
    let inside = |x: f32, z: f32| match (areas, &boxes) {
        (Some(a), Some(b)) => a.iter().zip(b).any(|(ring, b)| x >= b[0] && z >= b[1] && x <= b[2] && z <= b[3] && crate::shapes::point_in_polygon(ring, x, z)),
        _ => true,
    };
    let within = |r: &Option<[f32; 2]>, v: &dyn Fn() -> f32| r.is_none_or(|r| { let v = v(); v >= r[0] && v <= r[1] });
    let noise = Perlin::new(0);
    let fits = |id: u32, o: &Obj| {
        models[o.model as usize]
            && q.layer.is_none_or(|l| l == o.layer())
            && w.object_interactive(o)
            && !roads.contains(&id)
            && match q.placed_by { PlacedBy::Anyone => true, PlacedBy::Hand => !made.contains(&id), PlacedBy::Generator => made.contains(&id) }
            && within(&q.scale, &|| o.scale)
            && within(&q.tilt, &|| tilt(o))
            && inside(o.x, o.z)
            && within(&q.over_ground, &|| {
                let info = &infos[o.model as usize];
                ObjectStore::origin_y(o, &w.height) + crate::model_info::shown_lift(o, info, &w.height) + info.bottom() * o.scale - w.height.sample(o.x, o.z)
            })
            && q.ground.test(&w.height, maps, &noise, o.x, o.z)
    };
    match &boxes {
        Some(bs) if bs.is_empty() => Vec::new(),
        Some(bs) => {
            let union = bs.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |u, b| [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])]);
            let mut in_box: Vec<(u32, Obj)> = Vec::new();
            w.objects.for_each_in(union[0], union[1], union[2], union[3], |id, o| in_box.push((id, *o)));
            in_box.into_par_iter().filter(|(id, o)| fits(*id, o)).map(|(id, _)| id).collect()
        }
        None => {
            let all: Vec<(u32, &Obj)> = w.objects.iter().collect();
            all.into_par_iter().filter(|(id, o)| fits(*id, o)).map(|(id, _)| id).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{Landmarks, Needs};

    #[test]
    fn words_go_in_any_order_and_better_fits_come_first() {
        let f = TextFilter::new("big pine");
        assert!(f.fits(r"dz\plants\tree\t_pinussylvestris_big.p3d"));
        assert!(!f.fits(r"dz\plants\tree\t_piceaabies_big.p3d"));
        let paths = [
            r"dz\structures\furniture\kitchen\barrel_cover.p3d",
            r"dz\structures\misc\barrels\stand.p3d",
            r"dz\structures\industrial\misc\barrel_green.p3d",
            r"dz\structures\industrial\misc\barrelsrow.p3d",
        ];
        let f = TextFilter::new("barrel");
        let mut ranked: Vec<(u32, &str)> = paths.iter().filter_map(|p| Some((f.rank(p)?, *p))).collect();
        ranked.sort();
        let names: Vec<&str> = ranked.iter().map(|(_, p)| crate::concepts::file_name(p)).collect();
        assert_eq!(names, ["barrel_cover.p3d", "barrel_green.p3d", "barrelsrow.p3d", "stand.p3d"]);
    }

    #[test]
    fn everyday_words_find_models_in_every_language() {
        let pine = r"dz\plants\tree\t_pinussylvestris_3f.p3d";
        let bush = r"dz\plants\bush\b_corylusavellana_1f.p3d";
        for word in ["pine", "sosna", "Kiefer", "сосна", "tree", "drzewa"] {
            assert!(TextFilter::new(word).fits(pine), "{word}");
        }
        assert!(!TextFilter::new("tree").fits(bush));
        assert!(TextFilter::new("krzak").fits(bush));
        assert!(TextFilter::new("drzewo -sosna").rank(pine).is_none());
        // The word itself counts more than what it stands for, but less than the start the game
        // gives the names of that kind, and a word inside another counts least.
        assert!(TextFilter::new("pine").rank(pine) < TextFilter::new("pine").rank(r"dz\gear\medical\epinephrine.p3d"));
        let f = TextFilter::new("drzewo");
        assert!(f.rank(pine) < f.rank(r"dz\plants\misc\tree_root_01_1.p3d"));
    }
    use crate::world::WorldMeta;

    fn put(w: &mut World, model: &str, x: f32, z: f32) -> u32 {
        let model = w.objects.intern(model);
        w.objects.insert(Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 })
    }
    fn look(w: &World, q: ObjectQuery) -> Vec<u32> {
        find(w, &q, None, &ModelDb::new("missing"), &TerrainMaps::default(), &Places::default())
    }

    #[test]
    fn words_alternatives_and_exceptions() {
        let f = TextFilter::new("Wreck -boat, barrel");
        assert!(!f.fits(r"dz\structures\wrecks\ships\wreck_boat.p3d"));
        assert!(f.fits(r"dz\structures\wrecks\wreck_uaz.p3d") && f.fits("Barrel_Green.p3d"));
        assert!(!f.fits("wreck_boat1.p3d") && !f.fits("house.p3d"));
        assert!(TextFilter::new("  , ").fits("anything"));
        // A word to leave out on its own takes everything else.
        assert!(TextFilter::new("-house").fits("tree") && !TextFilter::new("-house").fits("house_1"));
        // A minus still being typed leaves nothing out.
        assert!(TextFilter::new("tree -").fits("tree"));
        assert!(TextFilter::new("plants/tree").fits(r"dz\plants\tree\t_x.p3d"));
    }

    #[test]
    fn words_with_a_colon_say_where_to_look() {
        let f = TextFilter::new("in:plants sosna");
        assert!(f.fits(r"dz\plants\tree\t_pinussylvestris_1f.p3d"));
        assert_eq!(f.scope.inside, vec![Place::Drive("plants".into())]);
        let t = f.scope.test(&Places::default());
        // A folder at any depth whose name starts with the word, never the file name.
        assert!(t.fits(r"dz\plants\tree\t_pine.p3d", false));
        assert!(t.fits(r"dz\plants_bliss\tree\t_pine.p3d", false));
        assert!(!t.fits(r"dz\structures\plants_pot.p3d", false));
        // A path with a backslash counts from the top of the drive.
        let t = TextFilter::new("in:balticrus/str").scope.test(&Places::default());
        assert!(t.fits(r"balticrus\structures\house.p3d", false));
        assert!(!t.fits(r"dz\balticrus\structures\house.p3d", false));
        // Commas do not cut the places off: both folders, and only the word "rock".
        let f = TextFilter::new("in:plants,in:rocks rock");
        let t = f.scope.test(&Places::default());
        assert!(t.fits(r"dz\rocks\rock_a.p3d", false) && t.fits(r"dz\plants\x.p3d", false) && !t.fits(r"dz\gear\x.p3d", false));
        assert!(f.fits(r"dz\rocks\rock_a.p3d") && !f.fits(r"dz\plants\x.p3d"));
        // Anywhere but, and on the map or not.
        let t = TextFilter::new("-in:dz/gear -used:").scope.test(&Places::default());
        assert!(t.fits(r"dz\plants\x.p3d", false) && !t.fits(r"dz\plants\x.p3d", true) && !t.fits(r"dz\gear\x.p3d", false));
        assert!(TextFilter::new("used:").scope.test(&Places::default()).fits("a.p3d", true));
        // Only places: nothing to look for, but a scope.
        let f = TextFilter::new("in:plants");
        assert!(f.is_empty() && !f.scope.is_empty());
    }

    #[test]
    fn templates_and_folders_of_the_user_are_places_too() {
        let templates = vec![("Balticrus_Trees".to_string(), vec![r"dz\plants\tree\t_pine.p3d".to_string()]), ("Rocks".to_string(), vec![r"dz\rocks\rock_a.p3d".to_string()])];
        let folders = vec![crate::library::AssetFolder { name: "Trees/Pines".into(), models: vec![r"DZ\plants\tree\t_Spruce.p3d".into()], presets: Vec::new(), links: Vec::new() }];
        let places = Places { templates: &templates, folders: &folders, ..Default::default() };
        let fits = |text: &str, path: &str| TextFilter::new(text).scope.test(&places).fits(path, false);
        assert!(fits("in:templates", r"dz\rocks\rock_a.p3d"));
        assert!(fits("in:templates:baltic", r"dz\plants\tree\t_pine.p3d"));
        assert!(!fits("in:templates:baltic", r"dz\rocks\rock_a.p3d"));
        assert!(!fits("in:templates", r"dz\gear\x.p3d"));
        assert!(fits("in:my:pines", r"dz\plants\tree\t_spruce.p3d"));
        assert!(fits("in:my:trees", r"dz\plants\tree\t_spruce.p3d"));
        assert!(fits("in:my", r"dz\plants\tree\t_spruce.p3d"));
        assert!(!fits("in:my:rocks", r"dz\plants\tree\t_spruce.p3d"));
        assert!(!fits("-in:templates", r"dz\rocks\rock_a.p3d"));
        assert!(TextFilter::new("in:templates:rocks").scope.in_templates());
    }

    #[test]
    fn generators_presets_prefabs_and_biomes_are_places_too() {
        let gens = crate::library::built_in_generators();
        let objects = crate::library::built_in_objects();
        let prefabs = crate::library::built_in_prefabs();
        let fence = crate::library::FenceGen { model: r"dz\structures\walls\wall_tin_5.p3d".into(), ..Default::default() };
        let placed = vec![crate::library::GeneratorInstance { id: 1, name: "Płot przy drodze".into(), kind: crate::library::GeneratorKind::Fence(fence), target: crate::library::GenTarget::Map, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() }];
        let shown = |n: &str| if n == "Forest camp" { "Obóz w lesie".to_string() } else { n.to_string() };
        let places = Places { built_in_generators: &gens, built_in_objects: &objects, built_in_prefabs: &prefabs, map_generators: &placed, shown: Some(&shown), ..Default::default() };
        let fits = |text: &str, path: &str| TextFilter::new(text).scope.test(&places).fits(path, false);
        // A generator on the map, by a word of its name, with or without the marks.
        assert!(fits("generator:plot", r"dz\structures\walls\wall_tin_5.p3d"));
        assert!(!fits("generator:plot", r"dz\structures\walls\wall_tin_6.p3d"));
        assert!(!fits("-generator:plot", r"dz\structures\walls\wall_tin_5.p3d"));
        // A built-in prefab, by its name in the language of the interface.
        let camp = prefabs.iter().find(|p| p.name == "Forest camp").expect("the Forest camp prefab");
        let model = camp.items[0].model.to_lowercase();
        assert!(fits("prefab:obóz", &model) && fits("prefab:camp", &model));
        // A built-in object preset, and a biome by its plants, which have no folder.
        let preset = objects.iter().find(|p| !p.items.is_empty()).unwrap();
        let word = preset.name.split(' ').next().unwrap().to_lowercase();
        assert!(fits(&format!("preset:{word}"), &preset.items[0].0.to_lowercase()));
        let biome = &crate::biomes::built_in_biomes()[0];
        let plant = &biome.forests[0].plants[0].0;
        let word = biome.name.split(' ').next().unwrap().to_lowercase();
        assert!(fits(&format!("biome:{word}"), &format!(r"dz\plants\tree\{}.p3d", crate::uses::model_name(plant))));
        // A name that fits nothing finds nothing.
        assert!(!fits("generator:zzz", r"dz\structures\walls\wall_tin_5.p3d"));
    }

    #[test]
    fn the_word_being_typed_is_suggested_an_end() {
        let templates = vec![("Balticrus Trees".to_string(), Vec::new())];
        let folders = vec![crate::library::AssetFolder { name: "Moje drzewa".into(), ..Default::default() }];
        let prefabs = crate::library::built_in_prefabs();
        let places = Places { templates: &templates, folders: &folders, built_in_prefabs: &prefabs, ..Default::default() };
        let drive = ["dz", r"dz\plants", r"dz\plants\tree", r"dz\plants_bliss", r"dz\rocks", "balticrus", r"balticrus\plants"];
        let texts = |text: &str| suggest(text, &places, drive.iter().copied()).into_iter().map(|s| s.text).collect::<Vec<_>>();
        // The words with a colon, after the words before.
        assert_eq!(texts("sosna gen"), vec!["sosna generator:"]);
        assert_eq!(texts("sosna -pre"), vec!["sosna -preset:", "sosna -prefab:"]);
        assert!(texts("sosna g").is_empty());
        // Places for in:, the top of the drive while nothing is typed.
        let all = texts("in:");
        assert!(all.contains(&"in:templates".to_string()) && all.contains(&"in:templates:Balticrus_Trees".to_string()) && all.contains(&"in:my:Moje_drzewa".to_string()));
        assert!(all.contains(&"in:dz\\".to_string()) && !all.contains(&"in:dz\\plants\\".to_string()));
        // A folder of the drive at the highest level it fits, shorter paths first.
        assert_eq!(texts("tree in:pla"), vec!["tree in:dz\\plants\\", "tree in:dz\\plants_bliss\\", "tree in:balticrus\\plants\\"]);
        assert_eq!(texts("in:dz/plants/"), vec!["in:dz\\plants\\tree\\"]);
        assert_eq!(texts("in:templates:b"), vec!["in:templates:Balticrus_Trees"]);
        assert_eq!(texts("in:my:moje"), vec!["in:my:Moje_drzewa"]);
        // Names, spaces written as _, and what the suggestions put fits again.
        let camp = texts("prefab:camp");
        assert!(camp.contains(&"prefab:Forest_camp".to_string()), "{camp:?}");
        let t = TextFilter::new("prefab:Forest_camp").scope.test(&places);
        let model = prefabs.iter().find(|p| p.name == "Forest camp").unwrap().items[0].model.to_lowercase();
        assert!(t.fits(&model, false));
        let t = TextFilter::new("in:dz\\plants\\ in:my:Moje_drzewa").scope.test(&places);
        assert!(t.fits(r"dz\plants\t.p3d", false) && t.fits(r"dz\plants\tree\t.p3d", false) && !t.fits(r"dz\plants_bliss\t.p3d", false));
        // No template libraries, no suggestion of them.
        let bare = Places::default();
        assert!(!suggest("in:", &bare, drive.iter().copied()).iter().any(|s| s.kind != SuggestionKind::Drive));
        // A word that is done gets nothing more.
        assert!(texts("in:templates:Balticrus_Trees").is_empty());
    }

    #[test]
    fn conditions_are_combined() {
        let mut w = World::new(WorldMeta::new("t", 64, 10.0), 0.0);
        for j in 0..64 { for i in 0..64 { w.base.set(i, j, i as f32 * 10.0); } }
        w.recompose(None);
        let (low, high, rock) = (put(&mut w, "a\\t_spruce.p3d", 100.0, 100.0), put(&mut w, "a\\t_spruce.p3d", 500.0, 100.0), put(&mut w, "a\\rock.p3d", 500.0, 200.0));
        assert_eq!(look(&w, ObjectQuery::default()), vec![low, high, rock]);
        let ground = Conditions { height: Some([400.0, 900.0]), ..Default::default() };
        assert_eq!(look(&w, ObjectQuery { ground: ground.clone(), ..Default::default() }), vec![high, rock]);
        assert_eq!(look(&w, ObjectQuery { text: "spruce".into(), ground, ..Default::default() }), vec![high]);
        let square = vec![vec![[450.0, 150.0], [550.0, 150.0], [550.0, 250.0], [450.0, 250.0]]];
        assert_eq!(find(&w, &ObjectQuery::default(), Some(&square), &ModelDb::new("missing"), &TerrainMaps::default(), &Places::default()), vec![rock]);
        assert!(find(&w, &ObjectQuery::default(), Some(&[]), &ModelDb::new("missing"), &TerrainMaps::default(), &Places::default()).is_empty());
    }

    #[test]
    fn objects_near_a_road_are_found() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 5.0);
        let (near, _far) = (put(&mut w, "tree.p3d", 100.0, 103.0), put(&mut w, "tree.p3d", 100.0, 150.0));
        let marks = Landmarks { roads: vec![vec![[0.0, 100.0], [250.0, 100.0]]], ..Default::default() };
        let maps = TerrainMaps::new(&w, &marks, Needs { roads: true, ..Default::default() }, 20.0);
        let q = ObjectQuery { ground: Conditions { road_dist: Some([0.0, 6.0]), ..Default::default() }, ..Default::default() };
        assert_eq!(find(&w, &q, None, &ModelDb::new("missing"), &maps, &Places::default()), vec![near]);
    }

    #[test]
    fn size_lean_height_layer_and_maker() {
        let mut w = World::new(WorldMeta::new("t", 64, 10.0), 50.0);
        let ids: Vec<u32> = (0..4).map(|i| put(&mut w, "crate.p3d", 100.0 + i as f32 * 20.0, 100.0)).collect();
        let edit = |w: &mut World, id: u32, f: &dyn Fn(&mut Obj)| { let mut o = *w.objects.get(id).unwrap(); f(&mut o); w.objects.update(id, o); };
        edit(&mut w, ids[0], &|o| o.scale = 2.0);
        edit(&mut w, ids[1], &|o| o.pitch = 30.0);
        edit(&mut w, ids[2], &|o| o.elevation = 3.0);
        assert_eq!(look(&w, ObjectQuery { scale: Some([1.5, 3.0]), ..Default::default() }), vec![ids[0]]);
        assert_eq!(look(&w, ObjectQuery { tilt: Some([20.0, 90.0]), ..Default::default() }), vec![ids[1]]);
        assert_eq!(look(&w, ObjectQuery { over_ground: Some([0.5, 100.0]), ..Default::default() }), vec![ids[2]]);
        w.generators.push(crate::library::GeneratorInstance { id: 1, name: String::new(), kind: crate::library::GeneratorKind::Forest(Default::default()), target: crate::library::GenTarget::Map, objects: vec![ids[3]], modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
        assert_eq!(look(&w, ObjectQuery { placed_by: PlacedBy::Generator, ..Default::default() }), vec![ids[3]]);
        assert_eq!(look(&w, ObjectQuery { placed_by: PlacedBy::Hand, ..Default::default() }), ids[..3].to_vec());
        // What tools may not touch is not found.
        w.object_layers[0].editable = false;
        assert!(look(&w, ObjectQuery::default()).is_empty());
    }
}
