//! The models a generator, an object preset, a prefab or a biome places, for the `generator:`,
//! `preset:`, `prefab:` and `biome:` words of a search (see [`crate::find::Scope`]).
//!
//! Each kind of generator keeps its models in its own way: paths with `.p3d` (`dz\rocks\stone1.p3d`),
//! plant names without a folder (`t_BetulaPendula_2f`, as in forest presets), forest presets by
//! name, and object presets by number in a `preset` field. So the models are read from the saved
//! form of the generator, which every kind has and which new kinds get too:
//! - every text that looks like the name of a model file: it ends in `.p3d`, or holds a folder
//!   or an `_` as the names of the game do and no space,
//! - every text that is the name of a forest preset, for the plants of that preset,
//! - every number in a field whose name holds `preset`, for the models of that object preset.
//!
//! Models are compared by file name, in lower case without the folder and `.p3d`
//! ([`model_name`]), as forest presets name their plants that way.
use crate::biomes::Biome;
use crate::library::{GeneratorKind, Library, ObjectPreset, Prefab};
use serde_json::Value;
use std::collections::HashSet;

/// The name a model is compared by: the file name in lower case, without the folder and `.p3d`.
pub fn model_name(path: &str) -> String {
    forest_core::species::normalize_model_name(path)
}

/// What the presets of a generator are looked up in.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    /// The user's library: object presets and forest presets.
    pub library: Option<&'a Library>,
    /// The object presets the program comes with.
    pub built_in_objects: &'a [ObjectPreset],
}

impl Sources<'_> {
    fn object_preset(&self, id: u64) -> Option<&ObjectPreset> {
        self.library.and_then(|l| l.objects.iter().find(|p| p.id == id)).or_else(|| self.built_in_objects.iter().find(|p| p.id == id))
    }
}

/// True when a text of a generator looks like the name of a model file.
fn looks_like_model(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty() && t.len() < 260 && (t.to_ascii_lowercase().ends_with(".p3d") || (!t.contains(' ') && (t.contains('\\') || t.contains('_'))))
}

fn walk(v: &Value, key: &str, s: &Sources, out: &mut HashSet<String>) {
    match v {
        Value::String(text) => {
            if looks_like_model(text) {
                out.insert(model_name(text));
            } else if let Some(p) = crate::gen::find_forest_preset(text, s.library.map_or(&[][..], |l| &l.forest_presets[..])) {
                out.extend(p.weights.iter().map(|(m, _)| model_name(m)));
            }
        }
        Value::Number(n) if key.contains("preset") => {
            if let Some(p) = n.as_u64().and_then(|id| s.object_preset(id)) {
                out.extend(preset_models(p));
            }
        }
        Value::Array(items) => items.iter().for_each(|i| walk(i, key, s, out)),
        Value::Object(fields) => fields.iter().for_each(|(k, v)| walk(v, &k.to_ascii_lowercase(), s, out)),
        _ => {}
    }
}

fn read<T: serde::Serialize>(thing: &T, s: &Sources) -> HashSet<String> {
    let mut out = HashSet::new();
    if let Ok(v) = serde_json::to_value(thing) {
        walk(&v, "", s, &mut out);
    }
    out
}

/// The models a generator places, by [`model_name`].
pub fn generator_models(kind: &GeneratorKind, s: &Sources) -> HashSet<String> {
    read(kind, s)
}

/// The models a biome places: its forests, edges, stones and beaches.
pub fn biome_models(b: &Biome, s: &Sources) -> HashSet<String> {
    read(b, s)
}

/// The models of an object preset, by [`model_name`].
pub fn preset_models(p: &ObjectPreset) -> impl Iterator<Item = String> + '_ {
    p.items.iter().map(|(m, _)| model_name(m))
}

/// The models of a prefab, by [`model_name`].
pub fn prefab_models(p: &Prefab) -> impl Iterator<Item = String> + '_ {
    p.items.iter().map(|i| model_name(&i.model))
}

/// True when a name fits a word of a search, both in lower case: the name, or one of its words,
/// starts with it; letters with marks count as without (`las` fits "Las mieszany").
pub fn name_fits(name: &str, word: &str) -> bool {
    let name = crate::concepts::fold(name);
    let word = crate::concepts::fold(word);
    name.starts_with(&word) || name.replace(' ', "_").starts_with(&word) || name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{built_in_generators, built_in_objects, FenceGen};

    #[test]
    fn every_kind_of_generator_tells_its_models() {
        let objects = built_in_objects();
        let s = Sources { library: None, built_in_objects: &objects };
        // A model by path, and an object preset by number.
        let fence = GeneratorKind::Fence(FenceGen { model: r"DZ\structures\walls\wall_tin_5.p3d".into(), ..Default::default() });
        assert!(generator_models(&fence, &s).contains("wall_tin_5"));
        let preset = objects.iter().find(|p| !p.items.is_empty()).unwrap();
        let fence = GeneratorKind::Fence(FenceGen { model: String::new(), preset: Some(preset.id), ..Default::default() });
        let found = generator_models(&fence, &s);
        assert!(preset.items.iter().all(|(m, _)| found.contains(&model_name(m))), "{found:?}");
        // The built-in forest generator names a forest preset, whose plants have no folder.
        let gens = built_in_generators();
        let forest = gens.iter().find(|g| matches!(g.kind, GeneratorKind::Forest(_))).unwrap();
        let found = generator_models(&forest.kind, &s);
        assert!(found.iter().any(|m| m.starts_with("t_")), "{found:?}");
        // Generators of the terrain place nothing.
        let terrain = gens.iter().find(|g| matches!(g.kind, GeneratorKind::Terraces { .. })).map(|g| generator_models(&g.kind, &s));
        assert!(terrain.is_none_or(|t| t.is_empty()));
        // Every biome the program comes with has plants.
        for b in crate::biomes::built_in_biomes() {
            assert!(biome_models(b, &s).iter().any(|m| m.starts_with("t_") || m.starts_with("b_")), "{}", b.name);
        }
    }

    #[test]
    fn names_fit_by_any_of_their_words() {
        assert!(name_fits("Las mieszany", "las"));
        assert!(name_fits("Las mieszany", "mies"));
        assert!(name_fits("Forest camp", "forest_c"));
        assert!(name_fits("Łąka", "laka"));
        assert!(!name_fits("Forest camp", "amp"));
    }
}
