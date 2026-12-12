//! The classes of `CfgVehicles`, `CfgWeapons` and `CfgMagazines` in the configs of the work
//! drive, with the model each one shows. Events and loot types name classes
//! (`StaticObj_Wreck_BMP2_DE`, `AK74`, `ACOGOptic`), the editor places and previews models, and
//! this index goes between them both ways.
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
struct ClassInfo {
    name: String,
    parent: Option<String>,
    model: Option<String>,
    scope: Option<i32>,
    /// `0` = CfgVehicles, `1` = CfgWeapons, `2` = CfgMagazines.
    root: Option<u8>,
    display_name: Option<String>,
    inventory_slot: Option<Vec<String>>,
    attachments: Option<Vec<String>>,
    magazines: Option<Vec<String>>,
    /// The parts of the model its doors move (`component` of each class of `class Doors`), lower
    /// case; `Some` when the class has its own `class Doors`, which then stands for its parent's.
    doors: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default)]
pub struct ClassIndex {
    /// By lower-case name.
    classes: HashMap<String, ClassInfo>,
    /// Class names by the model they show (normalised path), filled by `finish`.
    by_model: HashMap<String, Vec<String>>,
    /// Public class names (`scope >= 2`) by lower-case `inventorySlot` name, filled by `finish`.
    by_slot: HashMap<String, Vec<String>>,
    pub files: usize,
}

fn norm_model(m: &str) -> String {
    let n = crate::objects::ObjectStore::normalize_path(m);
    if n.ends_with(".p3d") || n.is_empty() { n } else { format!("{n}.p3d") }
}

fn parse_config_string(bytes: &[u8], text: &str, start: usize) -> (String, usize) {
    let mut i = start + 1;
    let mut out = String::new();
    while i < bytes.len() {
        if bytes[i] == b'"' {
            if bytes.get(i + 1) == Some(&b'"') {
                out.push('"');
                i += 2;
                continue;
            }
            return (out, i + 1);
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, bytes.len())
}

fn parse_config_list(bytes: &[u8], text: &str, start: usize) -> (Vec<String>, usize) {
    let mut i = start;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut items = Vec::new();
    if bytes.get(i) == Some(&b'{') {
        i += 1;
        while i < bytes.len() && bytes[i] != b'}' {
            if bytes[i] == b'"' {
                let (s, next) = parse_config_string(bytes, text, i);
                let low = s.trim().to_ascii_lowercase();
                if !low.is_empty() {
                    items.push(low);
                }
                i = next;
            } else {
                i += 1;
            }
        }
        while i < bytes.len() && bytes[i] != b';' {
            i += 1;
        }
        return (items, i);
    }
    let end = text[i..].find(';').map(|e| i + e).unwrap_or(bytes.len());
    let val = text[i..end].trim().trim_matches('"').to_ascii_lowercase();
    if !val.is_empty() {
        items.push(val);
    }
    (items, end)
}

impl ClassIndex {
    /// Reads the classes of `CfgVehicles`, `CfgWeapons` and `CfgMagazines` from the text of a config.
    pub fn add_config(&mut self, text: &str) {
        let text = crate::layers_cfg::strip_comments(text);
        let b = text.as_bytes();
        // Names of the classes open around the cursor; `None` for other braces.
        let mut stack: Vec<Option<String>> = Vec::new();
        let mut pending: Option<String> = None;
        let mut i = 0;
        let word = |i: usize| -> (String, usize) {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            (text[i..j].to_string(), j)
        };
        let skip_ws = |mut i: usize| {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            i
        };
        while i < b.len() {
            match b[i] {
                b'"' => {
                    i += 1;
                    while i < b.len() {
                        if b[i] == b'"' {
                            if b.get(i + 1) == Some(&b'"') {
                                i += 2;
                                continue;
                            }
                            break;
                        }
                        i += 1;
                    }
                    i += 1;
                }
                b'{' => {
                    stack.push(pending.take());
                    i += 1;
                }
                b'}' => {
                    stack.pop();
                    i += 1;
                }
                c if c.is_ascii_alphabetic() || c == b'_' => {
                    let prev_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
                    let (w, j) = word(i);
                    i = j;
                    if !prev_ok {
                        continue;
                    }
                    let root_idx = match stack.first().and_then(|s| s.as_deref()) {
                        Some("cfgvehicles") => Some(0u8),
                        Some("cfgweapons") => Some(1u8),
                        Some("cfgmagazines") => Some(2u8),
                        _ => None,
                    };
                    if w == "class" {
                        let k = skip_ws(i);
                        let (name, k) = word(k);
                        if name.is_empty() {
                            continue;
                        }
                        let mut k = skip_ws(k);
                        let mut parent = None;
                        if b.get(k) == Some(&b':') {
                            let (p, k2) = word(skip_ws(k + 1));
                            parent = (!p.is_empty()).then(|| p.to_ascii_lowercase());
                            k = skip_ws(k2);
                        }
                        i = k;
                        let lower = name.to_ascii_lowercase();
                        if b.get(k) == Some(&b'{') {
                            // `class Doors` of a class of CfgVehicles: its own doors.
                            if root_idx == Some(0) && stack.len() == 2 && lower == "doors" {
                                if let Some(Some(cls)) = stack.get(1) {
                                    if let Some(e) = self.classes.get_mut(cls) {
                                        e.doors = Some(Vec::new());
                                    }
                                }
                            }
                            pending = Some(lower.clone());
                            // Only the classes right inside CfgVehicles/CfgWeapons/CfgMagazines are objects/items.
                            if let (Some(r), 1) = (root_idx, stack.len()) {
                                let e = self.classes.entry(lower).or_insert_with(|| ClassInfo { name: name.clone(), ..Default::default() });
                                e.root.get_or_insert(r);
                                if parent.is_some() {
                                    e.parent = parent;
                                }
                            }
                        }
                    } else if root_idx == Some(0) && stack.len() == 4 && w.eq_ignore_ascii_case("component") && stack.get(2).is_some_and(|d| d.as_deref() == Some("doors")) {
                        // `component = "Doors1";` of a door: the part of the model it moves.
                        let k = skip_ws(i);
                        if b.get(k) != Some(&b'=') {
                            continue;
                        }
                        let k = skip_ws(k + 1);
                        let (value, end) = if b.get(k) == Some(&b'"') {
                            let (s, next) = parse_config_string(b, &text, k);
                            (s, text[next..].find(';').map(|e| next + e).unwrap_or(b.len()))
                        } else {
                            let end = text[k..].find(';').map(|e| k + e).unwrap_or(b.len());
                            (text[k..end].trim().to_string(), end)
                        };
                        i = end;
                        if let Some(Some(cls)) = stack.get(1) {
                            if let Some(e) = self.classes.get_mut(cls) {
                                let v = value.trim().to_ascii_lowercase();
                                if !v.is_empty() {
                                    e.doors.get_or_insert_with(Vec::new).push(v);
                                }
                            }
                        }
                    } else if root_idx.is_some() && stack.len() == 2 {
                        let wl = w.to_ascii_lowercase();
                        if !matches!(wl.as_str(), "model" | "scope" | "displayname" | "inventoryslot" | "attachments" | "magazines") {
                            continue;
                        }
                        let mut k = skip_ws(i);
                        if b.get(k) == Some(&b'[') && b.get(k + 1) == Some(&b']') {
                            k = skip_ws(k + 2);
                        }
                        let append = b.get(k) == Some(&b'+') && b.get(k + 1) == Some(&b'=');
                        if append {
                            k += 2;
                        } else if b.get(k) == Some(&b'=') {
                            k += 1;
                        } else {
                            continue;
                        }
                        k = skip_ws(k);
                        if matches!(wl.as_str(), "inventoryslot" | "attachments" | "magazines") {
                            let (list, end) = parse_config_list(b, &text, k);
                            i = end;
                            if let Some(Some(cls)) = stack.last() {
                                if let Some(e) = self.classes.get_mut(cls) {
                                    let slot = match wl.as_str() {
                                        "inventoryslot" => &mut e.inventory_slot,
                                        "attachments" => &mut e.attachments,
                                        _ => &mut e.magazines,
                                    };
                                    if append {
                                        slot.get_or_insert_with(Vec::new).extend(list);
                                    } else {
                                        *slot = Some(list);
                                    }
                                }
                            }
                        } else {
                            let (value, end) = if b.get(k) == Some(&b'"') {
                                let (s, next) = parse_config_string(b, &text, k);
                                let end = text[next..].find(';').map(|e| next + e).unwrap_or(b.len());
                                (s, end)
                            } else {
                                let end = text[k..].find(';').map(|e| k + e).unwrap_or(b.len());
                                (text[k..end].trim().trim_matches('"').to_string(), end)
                            };
                            i = end;
                            if let Some(Some(cls)) = stack.last() {
                                if let Some(e) = self.classes.get_mut(cls) {
                                    match wl.as_str() {
                                        "model" => e.model = Some(value),
                                        "scope" => e.scope = value.parse().ok(),
                                        "displayname" => e.display_name = Some(value),
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                }
                _ => i += 1,
            }
        }
    }

    /// Reads every `config.cpp` below the folders given.
    pub fn scan(dirs: &[std::path::PathBuf]) -> Self {
        use rayon::prelude::*;
        let mut files = Vec::new();
        let mut stack: Vec<std::path::PathBuf> = dirs.to_vec();
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    stack.push(p);
                } else if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("config.cpp")) {
                    files.push(p);
                }
            }
        }
        // Each file on its own, then together; a later definition fills what an earlier lacks.
        let parts: Vec<ClassIndex> = files.par_iter().filter_map(|p| {
            let bytes = std::fs::read(p).ok()?;
            let mut one = ClassIndex::default();
            one.add_config(&String::from_utf8_lossy(&bytes));
            one.files = 1;
            Some(one)
        }).collect();
        let mut idx = Self::default();
        for part in parts {
            idx.files += part.files;
            for (k, v) in part.classes {
                let e = idx.classes.entry(k).or_insert_with(|| ClassInfo { name: v.name.clone(), ..Default::default() });
                if v.parent.is_some() {
                    e.parent = v.parent;
                }
                if v.model.is_some() {
                    e.model = v.model;
                }
                if v.scope.is_some() {
                    e.scope = v.scope;
                }
                if v.root.is_some() {
                    e.root = v.root;
                }
                if v.display_name.is_some() {
                    e.display_name = v.display_name;
                }
                if v.inventory_slot.is_some() {
                    e.inventory_slot = v.inventory_slot;
                }
                if v.attachments.is_some() {
                    e.attachments = v.attachments;
                }
                if v.magazines.is_some() {
                    e.magazines = v.magazines;
                }
                if v.doors.is_some() {
                    e.doors = v.doors;
                }
            }
        }
        idx.finish();
        idx
    }

    /// The configs of the game on the work drive: `DZ` and the other top folders, without the
    /// packed mods.
    pub fn scan_work_drive(root: &Path) -> Self {
        let mut dirs = Vec::new();
        if let Ok(rd) = std::fs::read_dir(root) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                if e.path().is_dir() && !n.starts_with('$') && !matches!(n.as_str(), "system volume information" | "mods" | "temp" | "profiles" | "bin") {
                    dirs.push(e.path());
                }
            }
        }
        Self::scan(&dirs)
    }

    /// Fills the lookup by model and by inventory slot, the inherited values included.
    pub fn finish(&mut self) {
        self.by_model.clear();
        self.by_slot.clear();
        let names: Vec<String> = self.classes.keys().cloned().collect();
        for n in &names {
            if let Some(m) = self.model_of(n) {
                self.by_model.entry(m).or_default().push(n.clone());
            }
            if let Some(e) = self.classes.get(n) {
                if self.scope_of(e).is_some_and(|s| s >= 2) {
                    let display = e.name.clone();
                    for slot in self.slots_of(n) {
                        self.by_slot.entry(slot).or_default().push(display.clone());
                    }
                }
            }
        }
        for v in self.by_model.values_mut() {
            v.sort();
        }
        for v in self.by_slot.values_mut() {
            v.sort();
            v.dedup();
        }
    }

    pub fn len(&self) -> usize {
        self.classes.len()
    }
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }

    pub fn is_known(&self, class: &str) -> bool {
        self.classes.contains_key(&class.to_ascii_lowercase())
    }

    pub fn is_public(&self, class: &str) -> bool {
        self.classes.get(&class.to_ascii_lowercase()).is_some_and(|e| self.scope_of(e).is_some_and(|s| s >= 2))
    }

    pub fn display_name(&self, class: &str) -> Option<&str> {
        let mut c = class.to_ascii_lowercase();
        for _ in 0..24 {
            let e = self.classes.get(&c)?;
            if let Some(d) = e.display_name.as_deref().filter(|s| !s.trim().is_empty()) {
                return Some(d);
            }
            c = e.parent.clone()?;
        }
        None
    }

    fn inherited_list(&self, class: &str, pick: fn(&ClassInfo) -> Option<&Vec<String>>) -> Vec<String> {
        let mut c = class.to_ascii_lowercase();
        for _ in 0..24 {
            let Some(e) = self.classes.get(&c) else { break };
            if let Some(list) = pick(e) {
                return list.clone();
            }
            let Some(p) = e.parent.as_ref() else { break };
            c = p.clone();
        }
        Vec::new()
    }

    /// Lower-case `inventorySlot` names the item fits.
    pub fn slots_of(&self, class: &str) -> Vec<String> {
        self.inherited_list(class, |e| e.inventory_slot.as_ref())
    }

    /// Lower-case `attachments[]` slot names the holder class offers.
    pub fn holder_slots(&self, class: &str) -> Vec<String> {
        self.inherited_list(class, |e| e.attachments.as_ref())
    }

    /// `magazines[]` class names a weapon takes (empty when not in `CfgWeapons`), preserving
    /// canonical class casing when known in the index.
    pub fn weapon_magazines(&self, class: &str) -> Vec<String> {
        let is_weapon = self.classes.get(&class.to_ascii_lowercase()).is_some_and(|e| e.root == Some(1));
        if !is_weapon {
            return Vec::new();
        }
        self.inherited_list(class, |e| e.magazines.as_ref())
            .into_iter()
            .map(|m| self.classes.get(&m).map(|e| e.name.clone()).unwrap_or(m))
            .collect()
    }

    /// `Some(true)` if `item` fits an attachment slot or magazine well of `holder`,
    /// `Some(false)` if `holder` defines slots/magazines and `item` fits none,
    /// `None` if `holder` has no attachment slots or magazines in config.
    pub fn item_fits_holder(&self, holder: &str, item: &str) -> Option<bool> {
        let holder_slots = self.holder_slots(holder);
        let mags = self.weapon_magazines(holder);
        if holder_slots.is_empty() && mags.is_empty() {
            return None;
        }
        if mags.iter().any(|m| m.eq_ignore_ascii_case(item)) {
            return Some(true);
        }
        let item_slots = self.slots_of(item);
        Some(item_slots.iter().any(|s| holder_slots.contains(s)))
    }

    /// Every public (`scope >= 2`) class that fits `slot_lower`, sorted.
    pub fn classes_for_slot(&self, slot_lower: &str) -> Vec<String> {
        self.by_slot.get(&slot_lower.to_ascii_lowercase()).cloned().unwrap_or_default()
    }

    /// The model a class shows, looked up through its parents; a normalised path.
    pub fn model_of(&self, class: &str) -> Option<String> {
        let mut c = class.to_ascii_lowercase();
        for _ in 0..24 {
            let e = self.classes.get(&c)?;
            if let Some(m) = e.model.as_deref().filter(|m| !m.trim().is_empty()) {
                return Some(norm_model(m));
            }
            c = e.parent.clone()?;
        }
        None
    }

    /// The parts of its model that the doors of a class move (`component` of `class Doors`, lower
    /// case), looked up through its parents.
    pub fn doors_of(&self, class: &str) -> Vec<String> {
        let mut c = class.to_ascii_lowercase();
        for _ in 0..24 {
            let Some(e) = self.classes.get(&c) else { break };
            if let Some(d) = &e.doors {
                return d.clone();
            }
            let Some(p) = e.parent.clone() else { break };
            c = p;
        }
        Vec::new()
    }

    /// The parts of `model` moved by the doors of any class showing it (see [`Self::doors_of`]).
    pub fn door_parts(&self, model: &str) -> Vec<String> {
        let mut out: Vec<String> = self.by_model.get(&norm_model(model)).into_iter().flatten().flat_map(|c| self.doors_of(c)).collect();
        out.sort();
        out.dedup();
        out
    }

    /// The name of a class as written in the configs.
    pub fn name(&self, class: &str) -> Option<&str> {
        self.classes.get(&class.to_ascii_lowercase()).map(|e| e.name.as_str())
    }

    /// Classes showing a model, best first: public ones (`scope = 2`), then the variants for
    /// dynamic events (`_DE`) when `de` asks for them, then the shortest name.
    pub fn classes_for_model(&self, model: &str, de: bool) -> Vec<String> {
        let Some(list) = self.by_model.get(&norm_model(model)) else { return Vec::new() };
        let scope = |n: &str| self.classes.get(n).and_then(|e| self.scope_of(e)).unwrap_or(0);
        let mut v: Vec<&String> = list.iter().collect();
        v.sort_by_key(|n| {
            let is_de = n.ends_with("_de");
            (if scope(n) >= 2 { 0 } else { 1 }, if is_de == de { 0 } else { 1 }, n.len())
        });
        v.into_iter().map(|n| self.classes[n].name.clone()).collect()
    }

    fn scope_of(&self, e: &ClassInfo) -> Option<i32> {
        let mut e = e;
        for _ in 0..24 {
            if let Some(s) = e.scope {
                return Some(s);
            }
            e = self.classes.get(e.parent.as_ref()?)?;
        }
        None
    }

    /// Public (`scope >= 2`) item classes with a rough loot category guess (`weapons`, `magazines`,
    /// `clothes`, `food`, `tools`, `explosives`, `vehiclesparts`), sorted by class name.
    pub fn item_classes(&self) -> Vec<(String, &'static str)> {
        let classify = |start: &ClassInfo| -> Option<&'static str> {
            let mut cur = start;
            let mut cat: Option<&'static str> = None;
            for _ in 0..24 {
                let low = cur.name.to_ascii_lowercase();
                if cat.is_none() {
                    cat = match low.as_str() {
                        "rifle_base" | "pistol_base" | "boltactionrifle_base" | "shotgun_base" | "weapon_base" | "launcher_base" => Some("weapons"),
                        "magazine_base" | "ammunition_base" => Some("magazines"),
                        "clothing_base" => Some("clothes"),
                        "edible_base" => Some("food"),
                        "explosivesbase" | "grenade_base" => Some("explosives"),
                        "carwheel" | "cardoor" | "carscript" => Some("vehiclesparts"),
                        _ => None,
                    };
                }
                if matches!(low.as_str(), "inventory_base" | "weapon_base" | "magazine_base" | "clothing_base" | "edible_base") {
                    return Some(cat.unwrap_or("tools"));
                }
                cur = self.classes.get(cur.parent.as_ref()?)?;
            }
            None
        };
        let mut out: Vec<(String, &'static str)> = self.classes.values()
            .filter(|e| self.scope_of(e).is_some_and(|s| s >= 2) && !e.name.ends_with("_DE"))
            .filter_map(|e| {
                let cat = classify(e)?;
                Some((e.name.clone(), cat))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}

/// The model a class most likely shows when no config names it: the class without `Land_`,
/// `StaticObj_` and `_DE`, as a model file name.
pub fn guess_stem(class: &str) -> String {
    let l = class.to_ascii_lowercase();
    let l = l.strip_prefix("land_").or_else(|| l.strip_prefix("staticobj_")).unwrap_or(&l);
    let l = l.strip_suffix("_de").unwrap_or(l);
    l.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: &str = r#"
class CfgPatches { class DZ_Structures_Wrecks { units[]={}; }; };
class CfgVehicles
{
    class HouseNoDestruct;
    // class Commented: X { model = "nope.p3d"; };
    class StaticObj_Wreck_BMP2 : HouseNoDestruct
    {
        scope = 1;
        model = "DZ\structures\Wrecks\Vehicles\Wreck_BMP2.p3d";
        class AnimationSources { class Door { source = "user"; model = "inner"; }; };
    };
    class StaticObj_Wreck_BMP2_DE : HouseNoDestruct
    {
        scope = 2;
        storageCategory = 4;
        model = "DZ\structures\Wrecks\Vehicles\Wreck_BMP2.p3d";
    };
    class Land_Wreck_V3S : HouseNoDestruct { scope = 1; model = "\DZ\structures\Wrecks\Vehicles\Wreck_V3S"; };
    class Land_Wreck_V3S_DE : Land_Wreck_V3S { scope = 2; displayName = "a ""quoted"" {name}"; };
};
class CfgModels { class Wreck_BMP2 { sections[] = {"a"}; }; };
"#;

    #[test]
    fn the_doors_of_a_class_name_the_parts_they_move() {
        let mut idx = ClassIndex::default();
        idx.add_config(r#"
class CfgVehicles
{
    class HouseNoDestruct;
    class Land_Wreck_Lada_Green: HouseNoDestruct
    {
        model = "\DZ\structures\Wrecks\Vehicles\Wreck_Lada_Green.p3d";
        class Doors
        {
            class Doors1 { displayName = "door 1"; component = "Doors1"; initOpened = 0.3; };
            class Doors5 { component = "Doors5"; };
        };
    };
    class Land_Wreck_Lada_Red: Land_Wreck_Lada_Green
    {
        model = "\DZ\structures\Wrecks\Vehicles\Wreck_Lada_Red.p3d";
    };
    class Land_Wreck_Van: Land_Wreck_Lada_Green
    {
        model = "DZ\structures\Wrecks\Vehicles\Wreck_Van";
        class Doors
        {
            class DoorsTwin1 { component = "DoorsTwin1"; };
        };
    };
    class Land_Shed: HouseNoDestruct { model = "\DZ\shed.p3d"; };
};
"#);
        idx.finish();
        assert_eq!(idx.door_parts(r"dz\structures\wrecks\vehicles\wreck_lada_green.p3d"), ["doors1", "doors5"]);
        assert_eq!(idx.door_parts(r"dz\structures\wrecks\vehicles\wreck_lada_red.p3d"), ["doors1", "doors5"], "from its parent");
        assert_eq!(idx.door_parts(r"dz\structures\wrecks\vehicles\wreck_van.p3d"), ["doorstwin1"], "its own doors stand for its parent's");
        assert!(idx.door_parts(r"dz\shed.p3d").is_empty());
    }

    #[test]
    fn classes_find_their_models() {
        let mut idx = ClassIndex::default();
        idx.add_config(CFG);
        idx.finish();
        assert_eq!(idx.model_of("staticobj_wreck_bmp2_de").as_deref(), Some("dz\\structures\\wrecks\\vehicles\\wreck_bmp2.p3d"));
        assert_eq!(idx.model_of("Land_Wreck_V3S_DE").as_deref(), Some("dz\\structures\\wrecks\\vehicles\\wreck_v3s.p3d"));
        assert!(idx.model_of("Wreck_BMP2").is_none(), "CfgModels is not CfgVehicles");
        assert_eq!(idx.classes_for_model("DZ\\structures\\Wrecks\\Vehicles\\Wreck_BMP2.p3d", true), vec!["StaticObj_Wreck_BMP2_DE", "StaticObj_Wreck_BMP2"]);
        assert_eq!(idx.classes_for_model("dz/structures/wrecks/vehicles/wreck_v3s.p3d", false)[0], "Land_Wreck_V3S_DE");
        assert_eq!(guess_stem("StaticObj_Wreck_Decal_Small2_DE"), "wreck_decal_small2");
    }

    #[test]
    fn slots_and_compatibility() {
        const SLOT_CFG: &str = r#"
class CfgWeapons {
    class Rifle_Base { scope = 0; attachments[] = {"weaponOpticsAK"}; };
    class AKM : Rifle_Base { scope = 2; magazines[] = {"Mag_AKM_30Rnd"}; displayName = "AKM"; };
};
class CfgVehicles {
    class Inventory_Base { scope = 0; };
    class KobraOptic : Inventory_Base { scope = 2; inventorySlot[] = {"weaponOpticsAK"}; };
    class Apple : Inventory_Base { scope = 2; };
};
class CfgMagazines {
    class Magazine_Base { scope = 0; };
    class Mag_AKM_30Rnd : Magazine_Base { scope = 2; };
};
"#;
        let mut idx = ClassIndex::default();
        idx.add_config(SLOT_CFG);
        idx.finish();
        assert!(idx.is_public("AKM"));
        assert!(!idx.is_public("Rifle_Base"));
        assert_eq!(idx.display_name("AKM"), Some("AKM"));
        assert_eq!(idx.item_fits_holder("AKM", "KobraOptic"), Some(true));
        assert_eq!(idx.item_fits_holder("AKM", "Mag_AKM_30Rnd"), Some(true));
        assert_eq!(idx.item_fits_holder("AKM", "Apple"), Some(false));
        assert_eq!(idx.item_fits_holder("Apple", "KobraOptic"), None);
        assert_eq!(idx.classes_for_slot("weaponOpticsAK"), vec!["KobraOptic"]);
        assert_eq!(idx.weapon_magazines("AKM"), vec!["Mag_AKM_30Rnd"]);
    }

    /// Reads the configs of the work drive when `DZWE_WORK_DRIVE` names it.
    #[test]
    fn work_drive_classes() {
        let Ok(root) = std::env::var("DZWE_WORK_DRIVE") else { return };
        let t = std::time::Instant::now();
        let idx = ClassIndex::scan(&[Path::new(&root).join("DZ")]);
        eprintln!("{} classes from {} configs in {:?}", idx.len(), idx.files, t.elapsed());
        for c in ["StaticObj_Wreck_BMP2_DE", "Land_Wreck_V3S_DE", "StaticObj_Wreck_Decal_Small2_DE", "StaticObj_Wreck_Train_742_Red_DE", "StaticObj_Roadblock_Wood_Long_DE"] {
            assert!(idx.model_of(c).is_some(), "{c}");
        }
    }
}
