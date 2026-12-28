//! Invented names of places, made the way real ones are in each country: a root with the ending
//! that goes with it, now and then with a word such as Old or Upper before it.
//!
//! Names of the game's own maps are not used, so nobody takes a new village for an old one.
use crate::town::{TownRegion, TownSize};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::collections::HashSet;

/// Roots and the endings that go with them. A name in Slavic languages has a gender, by which the
/// word before it changes, so each ending says which it is.
struct Words {
    roots: &'static [&'static str],
    /// (ending, gender: masculine 0, feminine 1, neuter 2, plural 3; for towns rather than villages)
    ends: &'static [(&'static str, usize, bool)],
    /// Words before a name, in the four forms.
    before: &'static [[&'static str; 4]],
    /// Whole names, for the smallest places.
    whole: &'static [&'static str],
}

const RUSSIAN: Words = Words {
    roots: &["Berez", "Osin", "Lipov", "Yelan", "Zhurav", "Sokol", "Vorob", "Medved", "Lisits", "Barsuk", "Gorbat", "Klyuch", "Ozer", "Rechn", "Kamysh", "Bolot", "Granit", "Glin", "Pesch", "Zaton", "Yasen", "Kalin", "Ryabin", "Malin", "Vishn", "Grush", "Melnich", "Kuznets", "Goncharn", "Rybach", "Pastukh", "Bogdan", "Fedor", "Ivash", "Matve", "Nikit", "Prokhor", "Stepan", "Tikhon", "Yegor", "Zakhar"],
    ends: &[("ovo", 2, false), ("ovka", 1, false), ("ino", 2, false), ("inka", 1, false), ("ovsk", 0, true), ("insk", 0, true), ("ovgrad", 0, true), ("ichi", 3, false), ("ishche", 2, false), ("ovy Dvory", 3, false)],
    before: &[["Stary", "Staraya", "Staroye", "Starye"], ["Novy", "Novaya", "Novoye", "Novye"], ["Verkhny", "Verkhnyaya", "Verkhneye", "Verkhniye"], ["Nizhny", "Nizhnyaya", "Nizhneye", "Nizhniye"], ["Maly", "Malaya", "Maloye", "Malye"], ["Bolshoy", "Bolshaya", "Bolshoye", "Bolshiye"]],
    whole: &["Zaimka", "Vyselki", "Khutor Dalny", "Pochinok", "Zarechye", "Podgorye", "Zaozerye", "Otrada", "Privolye", "Krutoy Log", "Tikhy Ugol", "Lesnaya Storozhka", "Mokry Lug", "Dalniye Vyselki", "Mostki", "Peschanka", "Ovrazhki", "Zimovye", "Rodniki", "Kosogor"],
};

const POLISH: Words = Words {
    roots: &["Brzez", "Olsz", "Lip", "Dęb", "Sosn", "Jawor", "Grab", "Kalin", "Wierzb", "Jesion", "Modrzew", "Jarzęb", "Wron", "Sokoł", "Żuraw", "Bocian", "Zając", "Borsuk", "Kamion", "Żwir", "Glin", "Strumień", "Młyn", "Kowal", "Garnc", "Rybak", "Bogdan", "Janisz", "Mirosz", "Racisz", "Stanisz", "Wojcisz", "Zdzisz"],
    ends: &[("owo", 2, false), ("ówka", 1, false), ("owa", 1, false), ("ów", 0, true), ("owice", 3, false), ("ówek", 0, false), ("owiec", 0, true), ("ogród", 0, true)],
    before: &[["Stary", "Stara", "Stare", "Stare"], ["Nowy", "Nowa", "Nowe", "Nowe"], ["Górny", "Górna", "Górne", "Górne"], ["Dolny", "Dolna", "Dolne", "Dolne"], ["Mały", "Mała", "Małe", "Małe"], ["Wielki", "Wielka", "Wielkie", "Wielkie"]],
    whole: &["Zarzecze", "Podlesie", "Zagórze", "Przysiółek", "Kolonia Leśna", "Pustkowie", "Zacisze", "Smolarnia", "Leśniczówka", "Podgórze", "Zadębie", "Stawiska", "Piaski", "Wygoda", "Nadrzecze", "Przełęcz", "Kopanina", "Rudawka", "Mostowo", "Ostoja"],
};

/// Names of places on the game's maps, in lower case, that these words could make by chance.
const TAKEN: &[&str] = &["berezino", "gorka", "kalinka", "zalesie", "polana", "podlesie", "lipina", "olszanka", "grabin", "sosnovka", "kamenka", "brena", "huta", "borek"];

/// Makes names that are not on the map yet.
pub struct Names {
    words: &'static Words,
    used: HashSet<String>,
}

impl Names {
    /// For places built as on the maps of `region`; `used` are the names the map has already.
    pub fn new(region: TownRegion, used: impl IntoIterator<Item = String>) -> Self {
        let words = match region {
            TownRegion::Livonia => &POLISH,
            _ => &RUSSIAN,
        };
        Self { words, used: used.into_iter().map(|n| n.trim().to_lowercase()).chain(TAKEN.iter().map(|s| s.to_string())).collect() }
    }

    /// The next name, for a place of this size.
    pub fn next(&mut self, size: TownSize, rng: &mut StdRng) -> String {
        for _ in 0..200 {
            let name = self.one(size, rng);
            if self.used.insert(name.to_lowercase()) {
                return name;
            }
        }
        // Every name is on the map already: they get numbers.
        let base = self.one(size, rng);
        let name = (2..).map(|k| format!("{base} {k}")).find(|n| !self.used.contains(&n.to_lowercase())).unwrap_or(base);
        self.used.insert(name.to_lowercase());
        name
    }

    fn one(&self, size: TownSize, rng: &mut StdRng) -> String {
        let w = self.words;
        if size == TownSize::Hamlet && rng.gen_bool(0.55) {
            return w.whole.choose(rng).copied().unwrap_or("").to_string();
        }
        let town = matches!(size, TownSize::City | TownSize::SmallTown);
        // Towns mostly take the endings of towns, and villages hardly ever.
        let of_towns = rng.gen_bool(if town { 0.75 } else { 0.06 });
        let ends: Vec<_> = w.ends.iter().filter(|e| e.2 == of_towns).collect();
        let (Some(root), Some(end)) = (w.roots.choose(rng), ends.choose(rng)) else { return String::new() };
        // Roots that end like the ending begins would stutter.
        let root = root.strip_suffix("ov").filter(|_| end.0.starts_with("ov")).unwrap_or(root);
        let name = format!("{root}{}", end.0);
        match w.before.choose(rng) {
            Some(b) if rng.gen_bool(if town { 0.12 } else { 0.2 }) => format!("{} {name}", b[end.1]),
            _ => name,
        }
    }
}

/// `text` in letters the names in the files of the game can have.
pub fn plain(text: &str) -> String {
    text.chars()
        .filter_map(|c| {
            Some(match c {
                'ą' => 'a', 'ć' => 'c', 'ę' => 'e', 'ł' => 'l', 'ń' => 'n', 'ó' => 'o', 'ś' => 's', 'ź' | 'ż' => 'z',
                'Ą' => 'A', 'Ć' => 'C', 'Ę' => 'E', 'Ł' => 'L', 'Ń' => 'N', 'Ó' => 'O', 'Ś' => 'S', 'Ź' | 'Ż' => 'Z',
                c if c.is_ascii_alphanumeric() => c,
                _ => return None,
            })
        })
        .collect()
}
