//! Everyday words for the models of the game, in the four languages of the interface, so that a
//! search for "pine", "sosna", "Kiefer" or "сосна" finds the pine trees, whose files are named
//! `t_PinusSylvestris_...`. What the names of the game mean:
//!
//! * Plants are in `dz\plants*\tree` and `\bush`. A tree file starts with `t_`, a bush with `b_`,
//!   a dead tree (fallen or a stump) with `d_`, and the rest is the Latin name of the kind:
//!   `PinusSylvestris` is a pine, `PiceaAbies` a spruce, `BetulaPendula` a birch, `FagusSylvatica`
//!   a beech, `QuercusRobur` an oak.
//! * Buildings and other things are in `dz\structures*`, in folders by kind: `residential`,
//!   `industrial`, `military`, `specific` (churches, towers, cemeteries...), `walls` (walls,
//!   fences and gates, files `Wall_...`), `wrecks`, `furniture`, `signs`, `rail`, `roads`.
//! * Rocks and stones are in `dz\rocks*`.
//!
//! A word is matched by the start of a word typed, so a stem such as `drzew` stands for "drzewo",
//! "drzewa" and "drzewami"; stems of three letters stand only for themselves. Letters with marks are typed either way: `dab` and `dąb` are the same.

/// What a word may also be found as in a path: a pattern starting with `\` is the start of the
/// file name, any other is text anywhere in the path.
struct Concept {
    words: &'static [&'static str],
    patterns: &'static [&'static str],
}

const fn c(words: &'static [&'static str], patterns: &'static [&'static str]) -> Concept {
    Concept { words, patterns }
}

const CONCEPTS: &[Concept] = &[
    // Plants.
    c(&["tree", "drzew", "baum", "bäum", "дерев"], &["\\t_", "tree"]),
    c(&["bush", "shrub", "krzak", "krzew", "busch", "strauch", "sträuch", "куст"], &["\\b_", "bush"]),
    c(&["dead", "martw", "uschni", "suche", "tot", "мертв", "сух"], &["\\d_", "dead", "dry"]),
    c(&["stump", "pień", "pnia", "pnie", "pniak", "stumpf", "пень", "пня"], &["stump"]),
    c(&["fallen", "powalon", "zwalon", "umgestürzt", "поваленн"], &["fallen"]),
    c(&["pine", "sosn", "kiefer", "сосн"], &["pinus"]),
    c(&["spruce", "świerk", "fichte", "ель", "ели", "ёлк"], &["picea"]),
    c(&["fir", "jodł", "tanne", "пихт"], &["abiesalba", "abies_alba", "\\t_abies", "\\b_abies"]),
    c(&["birch", "brzoz", "birke", "берёз"], &["betula"]),
    c(&["oak", "dąb", "dęby", "dębu", "eiche", "дуб"], &["quercus"]),
    c(&["beech", "buk", "buche", "бук"], &["fagus"]),
    c(&["alder", "olch", "olsz", "erle", "ольх"], &["alnus"]),
    c(&["willow", "wierzb", "weide", "ива", "ивы"], &["salix"]),
    c(&["larch", "modrzew", "lärche", "лиственниц"], &["larix"]),
    c(&["maple", "klon", "ahorn", "клён"], &["acer"]),
    c(&["ash", "jesion", "esche", "ясен"], &["fraxinus"]),
    c(&["apple", "jabło", "jabłoń", "apfel", "яблон"], &["malus"]),
    c(&["pear", "grusz", "birne", "груш"], &["pyrus"]),
    c(&["plum", "cherry", "śliw", "wiśn", "czereśn", "pflaume", "kirsch", "слив", "вишн"], &["prunus"]),
    c(&["poplar", "topol", "pappel", "топол"], &["populus"]),
    c(&["linden", "lime tree", "lipa", "lipy", "linde", "лип"], &["tilia"]),
    c(&["hazel", "leszczyn", "hasel", "лещин", "орешник"], &["corylus"]),
    c(&["juniper", "jałowc", "jałowiec", "wacholder", "можжевел"], &["juniperus"]),
    c(&["elder", "holunder", "бузин"], &["sambucus"]),
    c(&["hawthorn", "głóg", "głog", "weißdorn", "боярышник"], &["crataegus"]),
    c(&["grass", "traw", "gras", "трав"], &["grass", "clutter"]),
    // Rocks.
    c(&["rock", "stone", "skał", "kamie", "kamyk", "stein", "fels", "камен", "скал", "валун"], &["rock", "stone"]),
    // Buildings.
    c(&["building", "budyn", "budowl", "gebäude", "здани", "строени"], &["\\house", "residential", "industrial", "structures"]),
    c(&["house", "home", "dom", "haus", "häus", "дом"], &["house", "residential"]),
    c(&["church", "kości", "cerkie", "cerkw", "kirche", "церк", "храм"], &["church"]),
    c(&["tower", "wież", "turm", "башн", "вышк"], &["tower"]),
    c(&["ruin", "развалин"], &["ruin"]),
    c(&["farm", "barn", "gospodar", "stodo", "bauernhof", "scheune", "ферм", "амбар"], &["farm", "barn"]),
    c(&["garage", "garaż", "гараж"], &["garage"]),
    c(&["shed", "szop", "schuppen", "сара"], &["shed"]),
    c(&["hospital", "szpital", "krankenhaus", "больниц"], &["hospital", "medical"]),
    c(&["police", "polic", "polizei", "полиц"], &["police"]),
    c(&["school", "szkoł", "schule", "школ"], &["school"]),
    c(&["factory", "industr", "fabryk", "przemys", "fabrik", "завод", "промышл"], &["industrial", "factory"]),
    c(&["military", "army", "wojsk", "militär", "воен"], &["military"]),
    c(&["cemetery", "grave", "cmentarz", "grób", "grob", "friedhof", "grab", "кладбищ", "могил"], &["cemetery", "grave", "tomb"]),
    c(&["fuel", "gas station", "petrol", "stacj", "paliw", "tankstelle", "заправ"], &["fuel"]),
    // Walls and fences.
    c(&["fence", "płot", "ogrodz", "zaun", "забор", "огражд"], &["fen", "fence"]),
    c(&["wall", "mur", "mury", "ścian", "mauer", "wand", "стен"], &["wall"]),
    c(&["gate", "bram", "furtk", "tor", "ворот"], &["gate"]),
    // Things.
    c(&["wreck", "car", "vehicle", "wrak", "samoch", "pojazd", "auto", "wrack", "fahrzeug", "машин", "обломк", "автомоб"], &["wreck"]),
    c(&["boat", "ship", "łód", "łodz", "statek", "statk", "boot", "schiff", "лодк", "корабл"], &["boat", "ship"]),
    c(&["plane", "aircraft", "samolot", "flugzeug", "самолёт"], &["aircraft", "plane"]),
    c(&["train", "wagon", "pociąg", "lokomoty", "zug", "поезд", "вагон"], &["train", "wagon", "locomotive"]),
    c(&["container", "kontener", "контейнер"], &["container"]),
    c(&["barrel", "beczk", "fass", "бочк"], &["barrel"]),
    c(&["crate", "box", "skrzyn", "pudł", "kiste", "ящик"], &["crate", "box"]),
    c(&["bench", "ławk", "bank", "скамей", "лавк"], &["bench"]),
    c(&["table", "stół", "stoł", "tisch", "стол"], &["table"]),
    c(&["chair", "krzes", "stuhl", "стул"], &["chair"]),
    c(&["bed", "łóżk", "bett", "кроват"], &["bed"]),
    c(&["lamp", "light", "latar", "lampe", "laterne", "фонар", "ламп"], &["lamp", "light"]),
    c(&["pole", "power line", "słup", "mast", "strommast", "столб"], &["pole", "power"]),
    c(&["sign", "znak", "tablic", "schild", "знак", "табличк"], &["sign"]),
    c(&["bridge", "most", "brücke", "мост"], &["bridge"]),
    c(&["road", "drog", "straße", "strasse", "дорог"], &["road"]),
    c(&["rail", "kolej", "bahn", "schiene", "gleis", "рельс", "железн"], &["rail"]),
    c(&["pier", "molo", "pomost", "steg", "пирс", "причал"], &["pier"]),
    c(&["well", "studni", "brunnen", "колод"], &["well"]),
    c(&["tank", "czołg", "panzer", "танк"], &["tank"]),
];

/// The word with the marks taken off its letters, in lower case.
pub fn fold(word: &str) -> String {
    word.to_lowercase().chars().map(|ch| match ch {
        'ą' => 'a', 'ć' => 'c', 'ę' => 'e', 'ł' => 'l', 'ń' => 'n', 'ó' => 'o', 'ś' => 's', 'ź' | 'ż' => 'z',
        'ä' => 'a', 'ö' => 'o', 'ü' => 'u', 'ß' => 's',
        'ё' => 'е',
        other => other,
    }).collect()
}

/// What a typed word may also be found as in a path, beside itself.
pub fn patterns(word: &str) -> Vec<&'static str> {
    let w = fold(word);
    // Specific model identifiers (e.g. `house_1w05`, `wall_ind`, `rock2`) contain digits or
    // separators; expanding them to a broad concept would match every model of that kind.
    if w.is_empty() || !w.chars().all(char::is_alphabetic) {
        return Vec::new();
    }
    let chars = w.chars().count();
    let mut out: Vec<&'static str> = Vec::new();
    for concept in CONCEPTS {
        let fits = concept.words.iter().any(|stem| {
            let stem = fold(stem);
            // A whole word, a word that starts with the stem ("drzewa"), or a word being typed
            // that the stem starts with ("kief"). Stems shorter than four letters ("fir", "car")
            // only stand for themselves, or "first" and "cargo" would find trees and wrecks.
            w == stem || (stem.chars().count() >= 4 && w.starts_with(&stem)) || (chars >= 4 && stem.starts_with(&w))
        });
        if fits {
            for p in concept.patterns {
                if !out.contains(p) { out.push(p); }
            }
        }
    }
    out
}

/// Whether `pattern` (from [`patterns`]) is in `path`, lower case.
pub fn found(pattern: &str, path: &str) -> bool {
    match pattern.strip_prefix('\\') {
        Some(start) => file_name(path).starts_with(start),
        None => path.contains(pattern),
    }
}

/// The file name of a path, without the folders.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// The words of [`CONCEPTS`] that tell only what kind of thing it is, not which: a name of a
/// set of models takes them only when nothing tells more, and "building" never, as the file
/// name of a building tells more.
const GENERAL: [&str; 4] = ["tree", "bush", "dead", "building"];

/// The English name of a concept, as a name of a set of models shows it.
fn label(c: &Concept) -> &'static str {
    match c.words[0] {
        "dead" => "dead tree",
        "fallen" => "fallen tree",
        "fuel" => "fuel station",
        w => w,
    }
}

/// The names of the concepts in English, for the translations of [`ModelsName`].
pub fn labels() -> impl Iterator<Item = &'static str> {
    CONCEPTS.iter().map(label)
}

/// A name for a set of models, from what they are: see [`name_of`]. The words are English names
/// of concepts ([`labels`]), to be shown in the language of the interface.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelsName {
    One(&'static str),
    Two(&'static str, &'static str),
    /// Many kinds, this one the most.
    Mix(&'static str),
    /// Nothing known of: the file name of the model that comes the most, as words.
    File(String),
}

/// A name for models (path or file name, weight) by what they are: the kinds that make up at
/// least a sixth of them by weight, the most first, one or two by name and more as a mix of the
/// first. Kinds in general (trees, bushes) count only when nothing tells more. `None` for no models.
pub fn name_of(models: &[(String, f32)]) -> Option<ModelsName> {
    let total: f32 = models.iter().map(|m| m.1.max(0.0)).sum();
    if models.is_empty() || total <= 0.0 {
        return None;
    }
    let paths: Vec<(String, f32)> = models.iter().map(|(m, w)| (m.to_lowercase().replace('/', "\\"), w.max(0.0))).collect();
    let mut shares: Vec<(f32, usize)> = CONCEPTS.iter().enumerate().map(|(i, c)| {
        let w: f32 = paths.iter().filter(|(p, _)| c.patterns.iter().any(|pat| found(pat, p))).map(|p| p.1).sum();
        (w / total, i)
    }).filter(|s| s.0 > 0.0).collect();
    shares.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let pick = |general: bool| -> Vec<&'static str> {
        shares.iter().filter(|(share, i)| *share >= 1.0 / 6.0 && GENERAL.contains(&CONCEPTS[*i].words[0]) == general).map(|(_, i)| label(&CONCEPTS[*i])).collect()
    };
    let mut kinds = pick(false);
    if kinds.is_empty() {
        kinds = pick(true);
        kinds.retain(|k| *k != "building");
    }
    Some(match kinds.as_slice() {
        [] => {
            let top = paths.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or("", |p| file_name(&p.0));
            let words = top.trim_end_matches(".p3d").replace('_', " ");
            let mut chars = words.trim().chars();
            ModelsName::File(chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default())
        }
        [one] => ModelsName::One(one),
        [a, b] => ModelsName::Two(a, b),
        [a, ..] => ModelsName::Mix(a),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_of_models_is_named_by_what_it_is() {
        let m = |v: &[(&str, f32)]| v.iter().map(|(p, w)| (p.to_string(), *w)).collect::<Vec<_>>();
        assert_eq!(name_of(&m(&[("t_PiceaAbies_3f", 60.0), ("t_BetulaPendula_2f", 30.0), ("b_x", 10.0)])), Some(ModelsName::Two("spruce", "birch")));
        assert_eq!(name_of(&m(&[(r"dz\plants\tree\t_pinussylvestris_2f.p3d", 1.0)])), Some(ModelsName::One("pine")));
        assert_eq!(name_of(&m(&[("t_piceaabies_1f", 1.0), ("t_betulapendula_1f", 1.0), ("t_quercusrobur_1f", 1.0), ("t_fagussylvatica_1f", 1.0)])).map(|n| matches!(n, ModelsName::Mix(_))), Some(true));
        // Trees of no kind known are trees; things of no kind known are named by their file.
        assert_eq!(name_of(&m(&[("t_unknownus_1f", 1.0)])), Some(ModelsName::One("tree")));
        assert_eq!(name_of(&m(&[(r"dz\structures\misc\misc_odd_thing.p3d", 1.0)])), Some(ModelsName::File("Misc odd thing".into())));
        assert_eq!(name_of(&[]), None);
        // A spruce (Picea abies) is no fir (Abies alba).
        assert!(!patterns("jodła").iter().any(|p| found(p, "t_piceaabies_3f.p3d")));
        assert!(patterns("jodła").iter().any(|p| found(p, r"mod\plants\t_abiesalba_2f.p3d")));
        assert!(labels().all(|l| !l.is_empty() && l == l.to_lowercase()));
    }

    #[test]
    fn everyday_words_find_the_names_of_the_game() {
        assert_eq!(patterns("sosna"), vec!["pinus"]);
        assert_eq!(patterns("Kiefer"), vec!["pinus"]);
        assert_eq!(patterns("сосна"), vec!["pinus"]);
        assert_eq!(patterns("dab"), patterns("dąb"));
        assert!(patterns("drzewa").contains(&"\\t_"));
        assert!(patterns("kief").contains(&"pinus"));
        assert!(patterns("zzz").is_empty());
        assert!(patterns("first").is_empty() && patterns("cargo").is_empty());
        // Specific model names with digits or underscores must not expand to the whole category.
        assert!(patterns("house_1w05").is_empty());
        assert!(patterns("house1").is_empty());
        assert!(patterns("wall_ind").is_empty());
        assert!(patterns("house").contains(&"house"));
        assert!(patterns("houses").contains(&"house"));
        assert!(found("\\t_", r"dz\plants\tree\t_pinussylvestris_3f.p3d"));
        assert!(!found("\\t_", r"dz\structures\houses\boat_t_1.p3d"));
    }

    #[test]
    fn every_concept_has_words_and_patterns_in_lower_case() {
        for c in CONCEPTS {
            assert!(!c.words.is_empty() && !c.patterns.is_empty());
            for w in c.words.iter().chain(c.patterns) {
                assert_eq!(*w, w.to_lowercase(), "{w}");
            }
        }
    }
}
