//! Interface translations.
//!
//! Text is written in English in the code. `assets/lang/catalog.json` holds the built-in
//! languages; any `<code>.json` file in the user's `lang` folder adds or overrides one, so a
//! new language needs no rebuild. A missing entry falls back to English.
use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

const CATALOG_DEFLATE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/catalog.json.deflate"));

fn catalog_json() -> String {
    use std::io::Read;
    let mut out = String::new();
    flate2::read::DeflateDecoder::new(CATALOG_DEFLATE)
        .read_to_string(&mut out)
        .expect("embedded catalog.json deflate is valid");
    out
}

/// The languages the editor comes with, in the order of the menu. Each but English has its
/// text in the catalog.
const BUILT_IN: [(&str, &str); 4] = [("pl", "Polski"), ("en", "English"), ("de", "Deutsch"), ("ru", "Русский")];

#[derive(Default)]
struct State {
    /// code -> (english -> translated)
    tables: HashMap<String, HashMap<String, String>>,
    names: Vec<(String, String)>,
    current: String,
}

fn state() -> &'static RwLock<State> {
    static S: OnceLock<RwLock<State>> = OnceLock::new();
    S.get_or_init(|| {
        let catalog = catalog_json();
        let raw: HashMap<String, HashMap<String, String>> = serde_json::from_str(&catalog).expect("catalog.json is valid");
        let mut tables: HashMap<String, HashMap<String, String>> = HashMap::new();
        for (en, per) in raw {
            for (code, text) in per {
                tables.entry(code).or_default().insert(en.clone(), text);
            }
        }
        RwLock::new(State {
            tables,
            names: BUILT_IN.iter().map(|(c, n)| (c.to_string(), n.to_string())).collect(),
            current: "en".into(),
        })
    })
}

/// The language code of the system, such as `pl` for `pl-PL`; `None` when it cannot be read.
#[cfg(windows)]
fn system_code() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 {
        return None;
    }
    let name = String::from_utf16_lossy(&buf[..n as usize - 1]);
    name.split(['-', '_']).next().map(|c| c.to_lowercase())
}

#[cfg(not(windows))]
fn system_code() -> Option<String> {
    None
}

/// The language to start with: that of the system when the editor has it, else English.
/// Call it after the user languages are loaded.
pub fn detect() -> String {
    pick(system_code().as_deref(), &languages())
}

fn pick(system: Option<&str>, available: &[(String, String)]) -> String {
    system.filter(|c| available.iter().any(|(a, _)| a == c)).unwrap_or("en").to_string()
}

/// Loads user languages: `lang/fr.json` = `{"__name__": "Français", "File": "Fichier"}`.
pub fn load_user_languages(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut s = state().write().unwrap();
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Some(code) = p.file_stem().map(|c| c.to_string_lossy().to_string()) else { continue };
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Ok(mut table) = serde_json::from_str::<HashMap<String, String>>(&text) else { continue };
        let name = table.remove("__name__").unwrap_or_else(|| code.clone());
        s.tables.entry(code.clone()).or_default().extend(table);
        if !s.names.iter().any(|(c, _)| *c == code) {
            s.names.push((code, name));
        }
    }
}

pub fn languages() -> Vec<(String, String)> {
    state().read().unwrap().names.clone()
}
/// A message of the road engine (`road-core`, which writes them in Polish) in the language of
/// the interface; other text stays as it is.
pub fn road(text: &str) -> String {
    use dayz_road_tool::i18n::Language;
    let lang = match current().as_str() {
        "pl" => Language::Polish,
        "de" => Language::German,
        "ru" => Language::Russian,
        _ => Language::English,
    };
    lang.tr(text)
}

pub fn current() -> String {
    state().read().unwrap().current.clone()
}
pub fn set_language(code: &str) {
    let mut s = state().write().unwrap();
    if s.names.iter().any(|(c, _)| c == code) {
        s.current = code.to_string();
    }
}

/// Translated text for the current language.
pub fn t(text: &str) -> String {
    let s = state().read().unwrap();
    s.tables.get(&s.current).and_then(|m| m.get(text)).cloned().unwrap_or_else(|| text.to_string())
}

/// Translation with `{0}`, `{1}`... placeholders.
pub fn tf(text: &str, args: &[&str]) -> String {
    let mut out = t(text);
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_system_language_is_used_only_when_it_is_available() {
        let have = vec![("pl".to_string(), "Polski".to_string()), ("en".to_string(), "English".to_string())];
        assert_eq!(pick(Some("pl"), &have), "pl");
        assert_eq!(pick(Some("fr"), &have), "en");
        assert_eq!(pick(None, &have), "en");
    }

    fn collect(dir: &Path, out: &mut BTreeSet<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                collect(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                let bytes = text.as_bytes();
                for start in [ "t(\"", "tf(\"" ] {
                    let mut at = 0;
                    while let Some(found) = text[at..].find(start) {
                        let pos = at + found;
                        let prev = if pos == 0 { b' ' } else { bytes[pos - 1] };
                        at = pos + start.len();
                        if prev.is_ascii_alphanumeric() || prev == b'_' {
                            continue;
                        }
                        if let Some(end) = text[at..].find('"') {
                            out.insert(text[at..at + end].to_string());
                        }
                    }
                }
            }
        }
    }

    /// Whether the catalog has `key` in every built-in language.
    fn complete(raw: &HashMap<String, HashMap<String, String>>, key: &str) -> bool {
        raw.get(key).is_some_and(|m| BUILT_IN.iter().all(|(code, _)| *code == "en" || m.contains_key(*code)))
    }

    #[test]
    fn every_interface_string_is_translated() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut keys = BTreeSet::new();
        collect(&src, &mut keys);
        // Strings that exist only inside this test's own needles.
        keys.remove("");
        let catalog = catalog_json();
        let raw: HashMap<String, HashMap<String, String>> = serde_json::from_str(&catalog).unwrap();
        let missing: Vec<_> = keys.iter().filter(|k| !complete(&raw, k)).collect();
        assert!(missing.is_empty(), "{} untranslated: {missing:#?}", missing.len());
    }

    /// Names the interface shows from lists of the core, which the search for text in `t(`
    /// calls above cannot find.
    #[test]
    fn names_from_the_core_are_translated() {
        let catalog = catalog_json();
        let raw: HashMap<String, HashMap<String, String>> = serde_json::from_str(&catalog).unwrap();
        let built_in_objs = dz_core::library::built_in_objects();
        let built_in_pfs = dz_core::library::built_in_prefabs();
        let landform_steps = dz_core::landform::StepKind::all();
        let names = dz_core::real_terrain::SHAPE_CLASSES.iter().map(|c| c.name)
            .chain(dz_core::satgen::NATURAL_NAMES)
            .chain(dz_core::satgen::CLASS_NAMES)
            .chain(dz_core::landscape::FIELD_STYLES)
            .chain(dz_core::library::BUILT_IN_OBJECT_CATEGORIES.iter().copied())
            .chain(built_in_objs.iter().map(|p| p.name.as_str()))
            .chain(built_in_pfs.iter().map(|p| p.name.as_str()))
            .chain(dz_core::terrain_stamps::StampForm::ALL.iter().map(|f| f.name()))
            .chain(dz_core::gen::TerrainKind::ALL.iter().map(|k| k.name()))
            .chain(dz_core::rivers::RiverSource::ALL.iter().map(|s| s.name()))
            .chain(dz_core::town_signs::styles().into_iter().map(|s| s.1))
            .chain(dz_core::town_signs::PICTURES.map(|p| p.1))
            .chain(dz_core::landform::PRESETS)
            .chain(dz_core::town::TownRegion::ALL.iter().map(|v| v.name()))
            .chain(dz_core::town::TownSize::ALL.iter().map(|v| v.name()))
            .chain(dz_core::road_plan::RoadClass::ALL.iter().map(|v| v.name()))
            .chain(dz_core::rail_plan::RailStopMode::ALL.iter().map(|v| v.name()))
            .chain(dz_core::town::TownLayout::ALL.iter().map(|v| v.name()))
            .chain(dz_core::town::TownFront::ALL.iter().map(|v| v.name()))
            .chain(dz_core::town::TownRole::ALL.iter().map(|v| v.name()))
            .chain(dz_core::town::TownPavement::ALL.iter().map(|v| v.name()))
            .chain(dz_core::landscape::RoadPlace::ALL.iter().map(|v| v.name()))
            .chain(dz_core::power_net::PowerStyle::ALL.iter().map(|v| v.name()))
            .chain(dz_core::planner::BakePart::ALL.iter().map(|v| v.name()))
            .chain(dz_core::planner::Step::ALL.iter().flat_map(|v| [v.name(), v.part().name()]))
            .chain(dz_core::camp::CampStyle::ALL.iter().map(|v| v.name()))
            .chain(dz_core::camp::CampLayout::ALL.iter().map(|v| v.name()))
            .chain(dz_core::camp::CampSport::ALL.iter().map(|v| v.name()))
            .chain(["Summer camp", "Summer camp (Chernarus)", "Summer camp (Livonia)"])
            .chain(dz_core::military::MilitaryStyle::ALL.iter().map(|v| v.name()))
            .chain(dz_core::military::MilitarySize::ALL.iter().map(|v| v.name()))
            .chain(dz_core::military::MilitaryPurpose::ALL.iter().map(|v| v.name()))
            .chain(dz_core::military::MilitaryLayout::ALL.iter().map(|v| v.name()))
            .chain(["Military base", "Military outpost", "Military complex"])
            .chain(dz_core::concepts::labels().map(|l| -> &str { l }))
            .chain(landform_steps.iter().flat_map(|k| [k.name(), k.summary()]))
            .chain(dz_core::road_net::signs::PRESETS.iter().map(|(n, _)| *n))
            .chain(dz_core::road_net::marks::KINDS.iter().map(|k| k.name))
            .chain(dz_core::road_net::bridge::KINDS.iter().map(|k| k.name))
            .chain(dz_core::road_net::tunnel::KINDS.iter().map(|k| k.name))
            .chain(dz_core::road_net::bridge::RAILS.iter().chain(dz_core::road_net::tunnel::PORTALS).map(|(_, n)| *n))
            .chain(dz_core::road_net::structure::MATERIALS.iter().map(|m| m.name))
            .chain(dz_core::road_net::kit::SURFACES.iter().chain(dz_core::road_net::kit::PENETRATIONS).map(|(_, n)| *n))
            .chain(dz_core::road_net::kit::KINDS.iter().map(|k| k.1))
            .chain(dz_core::mission::auto::KINDS.iter().map(|k| k.label))
            .chain(dz_core::mission::auto::EVENTS.iter().map(|k| k.label))
            .chain(dz_core::mission::auto::OWN_PLACES.iter().map(|p| p.label()))
            .chain(dz_core::mission::auto::infected::INFECTED.iter().flat_map(|k| [k.label, k.over]))
            .chain(dz_core::mission::auto::tiers::Start::ALL.iter().flat_map(|k| [k.label(), k.hint()]))
            .chain(dz_core::mission::auto::habitat::HABITATS.iter().flat_map(|h| [h.label, h.about]))
            .chain(dz_core::mission::auto::Preset::ALL.iter().flat_map(|p| [p.name(), p.summary()]))
            .chain(crate::commands::names().map(|n| -> &str { n }))
            .chain(["Road signs", "Road markings", "On the ground", "On a bridge", "Through a tunnel", "Bridge or tunnel"])
            .chain(dz_core::biomes::built_in_biomes().iter().flat_map(|b| {
                let of = b.surfaces.iter().map(|s| s.surface.role.as_str()).chain(b.forests.iter().flat_map(|f| [f.name.as_str(), f.floor.role.as_str()]));
                [b.name.as_str(), b.summary.as_str()].into_iter().chain(of).filter(|s| !s.is_empty())
            }));
        let missing: Vec<&str> = names.filter(|n| !complete(&raw, n)).collect();
        assert!(missing.is_empty(), "untranslated: {missing:?}");
    }

    #[test]
    fn placeholders_survive_translation() {
        let catalog = catalog_json();
        let raw: HashMap<String, HashMap<String, String>> = serde_json::from_str(&catalog).unwrap();
        for (en, per) in &raw {
            for (code, text) in per {
                for i in 0..4 {
                    let p = format!("{{{i}}}");
                    assert_eq!(en.contains(&p), text.contains(&p), "{code}: {en} -> {text}");
                }
            }
        }
    }
}
