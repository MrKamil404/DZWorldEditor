//! Typed views of the Central Economy files. They read from the trees and write back into
//! them, so whatever a view does not know stays where it is.
use super::xml::Element;
use super::Mission;

/// The order of the children of a `<type>` in `types.xml`.
pub const TYPE_ORDER: [&str; 12] = ["nominal", "lifetime", "restock", "min", "quantmin", "quantmax", "cost", "flags", "category", "usage", "value", "tag"];
/// The attributes of `<flags>` of a type.
pub const TYPE_FLAGS: [&str; 6] = ["count_in_cargo", "count_in_hoarder", "count_in_map", "count_in_player", "crafted", "deloot"];

/// One `<type>` of `types.xml`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TypeRow {
    pub name: String,
    pub nominal: Option<i64>,
    pub lifetime: Option<i64>,
    pub restock: Option<i64>,
    pub min: Option<i64>,
    pub quantmin: Option<i64>,
    pub quantmax: Option<i64>,
    pub cost: Option<i64>,
    /// `None` when the type has no `<flags>` or the flag is missing.
    pub flags: [Option<bool>; 6],
    pub category: Vec<String>,
    pub usage: Vec<String>,
    pub value: Vec<String>,
    pub tag: Vec<String>,
    /// Usage and value groups of `cfglimitsdefinitionuser.xml` (`<usage user="..."/>`).
    pub usage_user: Vec<String>,
    pub value_user: Vec<String>,
}

fn flag(e: &Element, k: &str) -> Option<bool> {
    e.attr(k).map(|v| matches!(v.trim(), "1" | "true" | "yes"))
}

impl TypeRow {
    pub fn read(e: &Element) -> Self {
        let f = e.child("flags");
        Self {
            name: e.attr("name").unwrap_or("").to_string(),
            nominal: e.child_i64("nominal"),
            lifetime: e.child_i64("lifetime"),
            restock: e.child_i64("restock"),
            min: e.child_i64("min"),
            quantmin: e.child_i64("quantmin"),
            quantmax: e.child_i64("quantmax"),
            cost: e.child_i64("cost"),
            flags: std::array::from_fn(|i| f.and_then(|f| flag(f, TYPE_FLAGS[i]))),
            category: e.child_attrs("category", "name"),
            usage: e.child_attrs("usage", "name"),
            value: e.child_attrs("value", "name"),
            tag: e.child_attrs("tag", "name"),
            usage_user: e.child_attrs("usage", "user"),
            value_user: e.child_attrs("value", "user"),
        }
    }
    /// Writes the row into the element, changing only what differs.
    pub fn write(&self, e: &mut Element) {
        if e.attr("name") != Some(self.name.as_str()) {
            e.set_attr("name", self.name.clone());
        }
        let nums = [("nominal", self.nominal), ("lifetime", self.lifetime), ("restock", self.restock), ("min", self.min), ("quantmin", self.quantmin), ("quantmax", self.quantmax), ("cost", self.cost)];
        for (k, v) in nums {
            match v {
                Some(v) => e.set_child_num(k, v as f64, &TYPE_ORDER),
                None => e.remove_children(k),
            }
        }
        if self.flags.iter().any(Option::is_some) || e.child("flags").is_some() {
            let f = e.ensure_child_ordered("flags", &TYPE_ORDER);
            for (i, k) in TYPE_FLAGS.iter().enumerate() {
                match self.flags[i] {
                    Some(on) => {
                        if flag(f, k) != Some(on) {
                            f.set_attr(k, if on { "1" } else { "0" });
                        }
                    }
                    None => f.remove_attr(k),
                }
            }
        }
        e.set_child_attrs("category", "name", &self.category, &TYPE_ORDER);
        e.set_child_attrs("usage", "name", &self.usage, &TYPE_ORDER);
        e.set_child_attrs("usage", "user", &self.usage_user, &TYPE_ORDER);
        e.set_child_attrs("value", "name", &self.value, &TYPE_ORDER);
        e.set_child_attrs("value", "user", &self.value_user, &TYPE_ORDER);
        e.set_child_attrs("tag", "name", &self.tag, &TYPE_ORDER);
    }
    /// A new type as the game expects one.
    pub fn new_element(name: &str) -> Element {
        let mut e = Element::new("type").with_attr("name", name);
        let row = TypeRow { name: name.into(), nominal: Some(0), lifetime: Some(3600), restock: Some(0), min: Some(0), quantmin: Some(-1), quantmax: Some(-1), cost: Some(100), flags: [Some(true), Some(false), Some(false), Some(false), Some(false), Some(false)], ..Default::default() };
        row.write(&mut e);
        e
    }
}

/// The order of the children of an `<event>` in `events.xml`.
pub const EVENT_ORDER: [&str; 15] = ["nominal", "min", "max", "lifetime", "restock", "saferadius", "distanceradius", "cleanupradius", "secondary", "flags", "position", "limit", "active", "children", "zone"];
pub const EVENT_FLAGS: [&str; 3] = ["deletable", "init_random", "remove_damaged"];

/// One `<child>` of an event.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EventChild {
    pub kind: String,
    pub min: i64,
    pub max: i64,
    pub lootmin: i64,
    pub lootmax: i64,
    /// `None` = omitted (server default `-1`).
    pub deloot: Option<i64>,
    /// `None` = omitted (server default `true`).
    pub spawnsecondary: Option<bool>,
    /// `None` = omitted (server default `false`).
    pub trace: Option<bool>,
}

/// One `<event>` of `events.xml`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EventRow {
    pub name: String,
    pub nominal: Option<i64>,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub lifetime: Option<i64>,
    pub restock: Option<i64>,
    pub saferadius: Option<i64>,
    pub distanceradius: Option<i64>,
    pub cleanupradius: Option<i64>,
    pub secondary: Option<String>,
    pub flags: [Option<bool>; 3],
    /// `fixed`, `player` or `uniform`.
    pub position: Option<String>,
    /// `child`, `mixed`, `custom` or `parent`.
    pub limit: Option<String>,
    pub active: Option<bool>,
    pub children: Vec<EventChild>,
}

impl EventRow {
    pub fn read(e: &Element) -> Self {
        let f = e.child("flags");
        Self {
            name: e.attr("name").unwrap_or("").to_string(),
            nominal: e.child_i64("nominal"),
            min: e.child_i64("min"),
            max: e.child_i64("max"),
            lifetime: e.child_i64("lifetime"),
            restock: e.child_i64("restock"),
            saferadius: e.child_i64("saferadius"),
            distanceradius: e.child_i64("distanceradius"),
            cleanupradius: e.child_i64("cleanupradius"),
            secondary: e.child_text("secondary").map(|s| s.trim().to_string()),
            flags: std::array::from_fn(|i| f.and_then(|f| flag(f, EVENT_FLAGS[i]))),
            position: e.child_text("position").map(|s| s.trim().to_string()),
            limit: e.child_text("limit").map(|s| s.trim().to_string()),
            active: e.child_i64("active").map(|v| v != 0),
            children: e.child("children").map(|c| c.children_named("child").map(|c| EventChild {
                kind: c.attr("type").unwrap_or("").to_string(),
                min: c.attr_i64("min").unwrap_or(0),
                max: c.attr_i64("max").unwrap_or(0),
                lootmin: c.attr_i64("lootmin").unwrap_or(0),
                lootmax: c.attr_i64("lootmax").unwrap_or(0),
                deloot: c.attr_i64("deloot"),
                spawnsecondary: c.attr("spawnsecondary").map(|s| !matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no")),
                trace: c.attr("trace").map(is_true),
            }).collect()).unwrap_or_default(),
        }
    }
    pub fn write(&self, e: &mut Element) {
        if e.attr("name") != Some(self.name.as_str()) {
            e.set_attr("name", self.name.clone());
        }
        let nums = [("nominal", self.nominal), ("min", self.min), ("max", self.max), ("lifetime", self.lifetime), ("restock", self.restock), ("saferadius", self.saferadius), ("distanceradius", self.distanceradius), ("cleanupradius", self.cleanupradius)];
        for (k, v) in nums {
            match v {
                Some(v) => e.set_child_num(k, v as f64, &EVENT_ORDER),
                None => e.remove_children(k),
            }
        }
        for (k, v) in [("secondary", &self.secondary), ("position", &self.position), ("limit", &self.limit)] {
            match v {
                Some(v) => {
                    if e.child_text(k).map(|t| t.trim().to_string()).as_deref() != Some(v.as_str()) {
                        e.set_child_text(k, v, &EVENT_ORDER);
                    }
                }
                None => e.remove_children(k),
            }
        }
        match self.active {
            Some(a) => e.set_child_num("active", a as i64 as f64, &EVENT_ORDER),
            None => e.remove_children("active"),
        }
        if self.flags.iter().any(Option::is_some) || e.child("flags").is_some() {
            let f = e.ensure_child_ordered("flags", &EVENT_ORDER);
            for (i, k) in EVENT_FLAGS.iter().enumerate() {
                match self.flags[i] {
                    Some(on) => {
                        if flag(f, k) != Some(on) {
                            f.set_attr(k, if on { "1" } else { "0" });
                        }
                    }
                    None => f.remove_attr(k),
                }
            }
        }
        if !self.children.is_empty() || e.child("children").is_some() {
            let c = e.ensure_child_ordered("children", &EVENT_ORDER);
            let mut n = 0;
            for el in c.children_named_mut("child") {
                if let Some(ch) = self.children.get(n) {
                    if el.attr("type") != Some(ch.kind.as_str()) {
                        el.set_attr("type", ch.kind.clone());
                    }
                    for (k, v) in [("min", ch.min), ("max", ch.max), ("lootmin", ch.lootmin), ("lootmax", ch.lootmax)] {
                        el.set_attr_num(k, v as f64);
                    }
                    match ch.deloot {
                        Some(v) => el.set_attr_num("deloot", v as f64),
                        None => el.remove_attr("deloot"),
                    }
                    match ch.spawnsecondary {
                        Some(b) => el.set_attr("spawnsecondary", if b { "true" } else { "false" }),
                        None => el.remove_attr("spawnsecondary"),
                    }
                    match ch.trace {
                        Some(b) => el.set_attr("trace", if b { "true" } else { "false" }),
                        None => el.remove_attr("trace"),
                    }
                }
                n += 1;
            }
            if n > self.children.len() {
                let mut seen = 0;
                let keep = self.children.len();
                c.retain_elements(|el| {
                    if el.name != "child" {
                        return true;
                    }
                    seen += 1;
                    seen <= keep
                });
            }
            for ch in self.children.iter().skip(n) {
                let mut el = Element::new("child")
                    .with_attr("lootmax", ch.lootmax.to_string())
                    .with_attr("lootmin", ch.lootmin.to_string())
                    .with_attr("max", ch.max.to_string())
                    .with_attr("min", ch.min.to_string())
                    .with_attr("type", ch.kind.clone());
                if let Some(v) = ch.deloot {
                    el.set_attr("deloot", v.to_string());
                }
                if let Some(b) = ch.spawnsecondary {
                    el.set_attr("spawnsecondary", if b { "true" } else { "false" });
                }
                if let Some(b) = ch.trace {
                    el.set_attr("trace", if b { "true" } else { "false" });
                }
                c.push(el);
            }
        }
    }
    pub fn new_element(name: &str) -> Element {
        let mut e = Element::new("event").with_attr("name", name);
        let row = EventRow {
            name: name.into(), nominal: Some(1), min: Some(1), max: Some(1), lifetime: Some(3600), restock: Some(0), saferadius: Some(500), distanceradius: Some(500), cleanupradius: Some(200),
            flags: [Some(false), Some(false), Some(false)], position: Some("fixed".into()), limit: Some("child".into()), active: Some(true), secondary: None, children: Vec::new(),
        };
        row.write(&mut e);
        e
    }
}

/// Every `<type>` of the type files: (file, index of the node in the root, row).
pub fn all_types(m: &Mission) -> Vec<(String, usize, TypeRow)> {
    let mut out = Vec::new();
    for f in m.ce_files("types") {
        if let Some(d) = m.xml(&f) {
            for (i, n) in d.root.children.iter().enumerate() {
                if let super::xml::Node::Element(e) = n {
                    if e.name == "type" {
                        out.push((f.clone(), i, TypeRow::read(e)));
                    }
                }
            }
        }
    }
    out
}

/// Names of all types of the type files.
pub fn type_names(m: &Mission) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for f in m.ce_files("types") {
        if let Some(d) = m.xml(&f) {
            for e in d.root.children_named("type") {
                if let Some(n) = e.attr("name") {
                    out.insert(n.to_ascii_lowercase());
                }
            }
        }
    }
    out
}

/// Names of the events of the event files.
pub fn event_names(m: &Mission) -> Vec<String> {
    let mut out = Vec::new();
    for f in m.ce_files("events") {
        if let Some(d) = m.xml(&f) {
            out.extend(d.root.children_named("event").filter_map(|e| e.attr("name").map(str::to_string)));
        }
    }
    out
}

/// What each event places at its spawns: the `type` of its children, the ones it spawns most
/// first, by the name of the event in lower case. A static event without a group places one of
/// them at each spawn (a car, a wreck, a boat).
pub fn event_child_types(m: &Mission) -> std::collections::HashMap<String, Vec<String>> {
    let mut out = std::collections::HashMap::new();
    for f in m.ce_files("events") {
        let Some(d) = m.xml(&f) else { continue };
        for e in d.root.children_named("event") {
            let r = EventRow::read(e);
            let mut kids: Vec<&EventChild> = r.children.iter().filter(|c| !c.kind.is_empty()).collect();
            // Stable: children with the same numbers keep the order of the file.
            kids.sort_by_key(|c| std::cmp::Reverse(c.max.max(c.min)));
            out.insert(r.name.to_ascii_lowercase(), kids.into_iter().map(|c| c.kind.clone()).collect());
        }
    }
    out
}

/// Names of the presets of `cfgrandompresets.xml`: (cargo, attachments).
pub fn preset_names(m: &Mission) -> (Vec<String>, Vec<String>) {
    let mut cargo = Vec::new();
    let mut att = Vec::new();
    for f in m.ce_files("randompresets") {
        if let Some(d) = m.xml(&f) {
            for e in d.root.elements() {
                let Some(n) = e.attr("name") else { continue };
                match e.name.as_str() {
                    "cargo" => cargo.push(n.to_string()),
                    "attachments" => att.push(n.to_string()),
                    _ => {}
                }
            }
        }
    }
    (cargo, att)
}

/// Group names of `cfgeventgroups.xml`.
pub fn event_group_names(m: &Mission) -> Vec<String> {
    m.xml("cfgeventgroups.xml").map(|d| d.root.children_named("group").filter_map(|g| g.attr("name").map(str::to_string)).collect()).unwrap_or_default()
}

/// What a bulk edit does to the selected types.
#[derive(Clone, Debug, PartialEq)]
pub enum BulkOp {
    /// Multiply a number field (`nominal`, `min`, ...) and round.
    Scale(&'static str, f64),
    /// Add a signed delta to a number field (clamping at >= 0, or skipping unset quant `-1`).
    AddDelta(&'static str, i64),
    /// Set a number field.
    Set(&'static str, i64),
    /// Add or remove a name in a list (`category`, `usage`, `value`, `tag`).
    Add(&'static str, String),
    Remove(&'static str, String),
    /// Set a flag of `<flags>`.
    Flag(usize, bool),
}

impl BulkOp {
    pub fn apply(&self, r: &mut TypeRow) {
        fn field<'a>(r: &'a mut TypeRow, k: &str) -> Option<&'a mut Option<i64>> {
            Some(match k {
                "nominal" => &mut r.nominal,
                "min" => &mut r.min,
                "lifetime" => &mut r.lifetime,
                "restock" => &mut r.restock,
                "quantmin" => &mut r.quantmin,
                "quantmax" => &mut r.quantmax,
                "cost" => &mut r.cost,
                _ => return None,
            })
        }
        fn list<'a>(r: &'a mut TypeRow, k: &str) -> Option<&'a mut Vec<String>> {
            Some(match k {
                "category" => &mut r.category,
                "usage" => &mut r.usage,
                "value" => &mut r.value,
                "tag" => &mut r.tag,
                _ => return None,
            })
        }
        match self {
            BulkOp::Scale(k, f) => {
                if let Some(Some(v)) = field(r, k) {
                    if *v >= 0 {
                        *v = ((*v as f64) * f).round().max(0.0) as i64;
                    }
                }
                // Keep min under nominal.
                if *k == "nominal" || *k == "min" {
                    if let (Some(n), Some(m)) = (r.nominal, r.min.as_mut()) {
                        *m = (*m).min(n);
                    }
                }
            }
            BulkOp::AddDelta(k, delta) => {
                if let Some(Some(v)) = field(r, k) {
                    let is_quant = *k == "quantmin" || *k == "quantmax";
                    if !(is_quant && *v == -1) {
                        let next = *v + *delta;
                        *v = if is_quant { next.clamp(0, 100) } else { next.max(0) };
                    }
                }
                if *k == "nominal" || *k == "min" {
                    if let (Some(n), Some(m)) = (r.nominal, r.min.as_mut()) {
                        *m = (*m).min(n);
                    }
                }
            }
            BulkOp::Set(k, v) => {
                if let Some(slot) = field(r, k) {
                    *slot = Some(*v);
                }
            }
            BulkOp::Add(k, n) => {
                if let Some(l) = list(r, k) {
                    if !l.iter().any(|x| x.eq_ignore_ascii_case(n)) {
                        if *k == "category" {
                            l.clear();
                        }
                        l.push(n.clone());
                    }
                }
            }
            BulkOp::Remove(k, n) => {
                if let Some(l) = list(r, k) {
                    l.retain(|x| !x.eq_ignore_ascii_case(n));
                }
            }
            BulkOp::Flag(i, on) => {
                if let Some(f) = r.flags.get_mut(*i) {
                    *f = Some(*on);
                }
            }
        }
    }
}

/// Starter template for creating a new `<type>` entry in `types.xml`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TypePreset {
    #[default]
    Default,
    Weapon,
    Ammo,
    Clothing,
    Food,
    Medical,
    Tool,
}

impl TypePreset {
    pub const ALL: [TypePreset; 7] = [
        TypePreset::Default,
        TypePreset::Weapon,
        TypePreset::Ammo,
        TypePreset::Clothing,
        TypePreset::Food,
        TypePreset::Medical,
        TypePreset::Tool,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TypePreset::Default => "Default",
            TypePreset::Weapon => "Weapon",
            TypePreset::Ammo => "Ammo / Magazine",
            TypePreset::Clothing => "Clothing",
            TypePreset::Food => "Food",
            TypePreset::Medical => "Medical",
            TypePreset::Tool => "Tool",
        }
    }

    pub fn from_category(cat: &str) -> Self {
        match cat {
            "weapons" => TypePreset::Weapon,
            "magazines" => TypePreset::Ammo,
            "clothes" => TypePreset::Clothing,
            "food" => TypePreset::Food,
            _ => TypePreset::Tool,
        }
    }
}

impl TypeRow {
    /// Copies economy numbers, flags and lists from `src`, keeping `self.name`.
    pub fn copy_profile_from(&mut self, src: &TypeRow) {
        let name = std::mem::take(&mut self.name);
        *self = src.clone();
        self.name = name;
    }

    /// Builds a new `<type>` element seeded with typical DayZ defaults for `preset`.
    pub fn with_preset(name: &str, preset: TypePreset) -> Element {
        let mut e = Self::new_element(name);
        if preset == TypePreset::Default {
            return e;
        }
        let mut r = Self::read(&e);
        match preset {
            TypePreset::Default => {}
            TypePreset::Weapon => {
                r.nominal = Some(5);
                r.min = Some(3);
                r.lifetime = Some(28800);
                r.restock = Some(1800);
                r.category = vec!["weapons".into()];
                r.usage = vec!["Military".into()];
            }
            TypePreset::Ammo => {
                r.nominal = Some(25);
                r.min = Some(15);
                r.lifetime = Some(14400);
                r.restock = Some(0);
                r.quantmin = Some(20);
                r.quantmax = Some(100);
                r.category = vec!["weapons".into()];
                r.usage = vec!["Military".into()];
            }
            TypePreset::Clothing => {
                r.nominal = Some(20);
                r.min = Some(10);
                r.lifetime = Some(14400);
                r.restock = Some(0);
                r.category = vec!["clothes".into()];
                r.usage = vec!["Town".into(), "Village".into()];
            }
            TypePreset::Food => {
                r.nominal = Some(30);
                r.min = Some(18);
                r.lifetime = Some(7200);
                r.restock = Some(0);
                r.quantmin = Some(20);
                r.quantmax = Some(100);
                r.category = vec!["food".into()];
                r.usage = vec!["Town".into(), "Village".into()];
            }
            TypePreset::Medical => {
                r.nominal = Some(20);
                r.min = Some(10);
                r.lifetime = Some(14400);
                r.restock = Some(0);
                r.category = vec!["tools".into()];
                r.usage = vec!["Medic".into()];
            }
            TypePreset::Tool => {
                r.nominal = Some(20);
                r.min = Some(12);
                r.lifetime = Some(14400);
                r.restock = Some(0);
                r.category = vec!["tools".into()];
                r.usage = vec!["Industrial".into(), "Farm".into()];
            }
        }
        r.write(&mut e);
        e
    }
}

/// Imports `<type>` entries from `incoming` into `target`, adding missing types and optionally
/// overwriting existing ones. Returns `(edits, added, updated)`.
pub fn merge_types(m: &mut Mission, target: &str, incoming: &super::xml::XmlDoc, overwrite: bool) -> (Vec<super::MissionEdit>, usize, usize) {
    m.ensure_xml(target, "types");
    let mut existing: std::collections::HashMap<String, (String, usize)> = std::collections::HashMap::new();
    for (f, idx, r) in all_types(m) {
        existing.entry(r.name.to_ascii_lowercase()).or_insert((f, idx));
    }
    let mut edits = Vec::new();
    let mut added = 0usize;
    let mut updated = 0usize;
    for el in incoming.root.children_named("type") {
        let Some(name) = el.attr("name").filter(|s| !s.trim().is_empty()) else { continue };
        let key = name.to_ascii_lowercase();
        if let Some((file, idx)) = existing.get(&key).cloned() {
            if overwrite {
                if let Some(e) = super::element_edit(m, &file, &[idx], |cur| *cur = el.clone()) {
                    edits.push(e);
                    updated += 1;
                }
            }
        } else if let Some(e) = super::insert_child(m, target, &[], None, el.clone()) {
            let new_idx = m.xml(target).map(|d| d.root.children.len().saturating_sub(1)).unwrap_or(0);
            existing.insert(key, (target.to_string(), new_idx));
            edits.push(e);
            added += 1;
        }
    }
    (edits, added, updated)
}

/// Moves `selected` `(file, child_index)` `<type>` entries into `target_file`.
pub fn move_types(m: &mut Mission, selected: &[(String, usize)], target_file: &str) -> Vec<super::MissionEdit> {
    let mut sorted: Vec<(String, usize)> = selected.iter().filter(|(f, _)| f != target_file).cloned().collect();
    if sorted.is_empty() {
        return Vec::new();
    }
    m.ensure_xml(target_file, "types");
    let mut clones = Vec::new();
    for (f, i) in &sorted {
        if let Some(super::xml::Node::Element(e)) = m.xml(f).and_then(|d| d.root.children.get(*i)) {
            clones.push(e.clone());
        }
    }
    sorted.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    let mut edits = Vec::new();
    for e in clones {
        if let Some(ed) = super::insert_child(m, target_file, &[], None, e) {
            edits.push(ed);
        }
    }
    for (f, i) in sorted {
        if let Some(ed) = super::remove_child(m, &f, &[], i) {
            edits.push(ed);
        }
    }
    edits
}

/// Finds `cfgspawnabletypes.xml` types and `events.xml` events that reference `type_name`.
pub fn type_references(m: &Mission, type_name: &str) -> (Vec<String>, Vec<String>) {
    let want = type_name.trim();
    if want.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut spawnables = Vec::new();
    for f in m.ce_files("spawnabletypes") {
        let Some(d) = m.xml(&f) else { continue };
        for t in d.root.children_named("type") {
            let tname = t.attr("name").unwrap_or("");
            let uses = t.elements().any(|sub| {
                (sub.name == "cargo" || sub.name == "attachments")
                    && sub.children_named("item").any(|it| it.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(want)))
            });
            if uses && !tname.is_empty() && !spawnables.iter().any(|x: &String| x.eq_ignore_ascii_case(tname)) {
                spawnables.push(tname.to_string());
            }
        }
    }
    let mut events = Vec::new();
    for f in m.ce_files("events") {
        let Some(d) = m.xml(&f) else { continue };
        for ev in d.root.children_named("event") {
            let ename = ev.attr("name").unwrap_or("");
            let uses = ev.child("children").is_some_and(|ch| {
                ch.children_named("child").any(|c| c.attr("type").is_some_and(|n| n.eq_ignore_ascii_case(want)))
            });
            if uses && !ename.is_empty() && !events.iter().any(|x: &String| x.eq_ignore_ascii_case(ename)) {
                events.push(ename.to_string());
            }
        }
    }
    spawnables.sort();
    events.sort();
    (spawnables, events)
}

/// `true`, `1` and `yes` are true for the game.
pub fn is_true(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
}

/// The variables of `globals.xml`: (name, type, value). Type 0 is a whole number, 1 a fraction.
pub fn globals(m: &Mission) -> Vec<(String, String, String)> {
    m.xml("db/globals.xml").map(|d| d.root.children_named("var").map(|v| (v.attr("name").unwrap_or("").to_string(), v.attr("type").unwrap_or("0").to_string(), v.attr("value").unwrap_or("").to_string())).collect()).unwrap_or_default()
}

/// What the variables of `globals.xml` do, for the editor.
pub const GLOBALS_HELP: [(&str, &str); 30] = [
    ("AnimalMaxCount", "Most animals alive at once."),
    ("CleanupAvoidance", "Distance in metres from a player within which nothing is cleaned up."),
    ("CleanupLifetimeDeadAnimal", "Seconds a dead animal stays."),
    ("CleanupLifetimeDeadInfected", "Seconds a dead infected stays."),
    ("CleanupLifetimeDeadPlayer", "Seconds a dead player stays."),
    ("CleanupLifetimeDefault", "Seconds other things stay when their type gives no lifetime."),
    ("CleanupLifetimeLimit", "Most things cleaned up in one pass."),
    ("CleanupLifetimeRuined", "Seconds a ruined item stays."),
    ("FlagRefreshFrequency", "Seconds between the refreshes of a territory flag."),
    ("FlagRefreshMaxDuration", "Longest time in seconds a territory flag keeps the base alive."),
    ("FoodDecay", "1 lets food go bad."),
    ("IdleModeCountdown", "Seconds without players before the economy goes idle."),
    ("IdleModeStartup", "1 starts the server idle."),
    ("InitialSpawn", "Percent of the nominal spawned when the server starts."),
    ("LootDamageMax", "Most damage of spawned loot, 0..1."),
    ("LootDamageMin", "Least damage of spawned loot, 0..1."),
    ("LootProxyPlacement", "1 puts loot on the proxies of buildings."),
    ("LootSpawnAvoidance", "Distance in metres from a player within which no loot spawns."),
    ("RespawnAttempt", "Attempts per type and pass to respawn loot."),
    ("RespawnLimit", "Most items of one type respawned in a pass."),
    ("RespawnTypes", "Most types respawned in a pass."),
    ("RestartSpawn", "Percent of the loot spawned again after a restart."),
    ("SpawnInitial", "Items spawned per pass when the server starts."),
    ("TimeHopping", "Seconds of penalty for changing servers."),
    ("TimeLogin", "Seconds of the login countdown."),
    ("TimeLogout", "Seconds of the logout countdown."),
    ("TimePenalty", "Extra seconds of logout after a fight."),
    ("WorldWetTempUpdate", "1 updates the wetness and temperature of the world."),
    ("ZombieMaxCount", "Most infected alive at once."),
    ("ZoneSpawnDist", "Distance in metres from a player at which infected zones spawn."),
];

/// The sections of `economy.xml` and what they hold.
pub const ECONOMY_SECTIONS: [(&str, &str); 8] = [
    ("dynamic", "Loot of types.xml"),
    ("animals", "Animals"),
    ("zombies", "Infected"),
    ("vehicles", "Vehicles"),
    ("randoms", "Random events"),
    ("custom", "Custom spawns"),
    ("building", "Base building"),
    ("player", "Players"),
];

/// Makes `<folder>/<name>` with an empty `<root>` and adds it to `cfgeconomycore.xml` as a
/// file of `kind` (`types`, `events`, `spawnabletypes`, ...). Hands back the undo.
pub fn add_ce_file(m: &mut Mission, folder: &str, name: &str, kind: &str, root: &str) -> Vec<super::MissionEdit> {
    let folder = folder.trim().trim_matches('/');
    let rel = if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
    let mut edits = Vec::new();
    if m.file(&rel).is_none() {
        edits.push(super::file_edit(m, &rel.clone(), |m| m.put(&rel, super::FileData::Xml(super::xml::XmlDoc::new(Element::new(root))))));
    }
    let core = m.key("cfgeconomycore.xml").unwrap_or_else(|| "cfgeconomycore.xml".into());
    let (folder, name, kind) = (folder.to_string(), name.to_string(), kind.to_string());
    edits.push(super::file_edit(m, &core.clone(), |m| {
        let d = m.ensure_xml(&core, "economycore");
        let at = d.root.children.iter().position(|n| matches!(n, super::xml::Node::Element(e) if e.name == "ce" && e.attr("folder") == Some(folder.as_str())));
        let ce = match at {
            Some(i) => match &mut d.root.children[i] {
                super::xml::Node::Element(e) => e,
                _ => unreachable!(),
            },
            None => {
                d.root.push(Element::new("ce").with_attr("folder", folder.clone()));
                d.root.elements_mut().last().unwrap()
            }
        };
        if !ce.children_named("file").any(|f| f.attr("name") == Some(name.as_str())) {
            ce.push(Element::new("file").with_attr("name", name.clone()).with_attr("type", kind.clone()));
        }
    }));
    edits
}

/// Makes `env/<name>.xml` and adds it to `cfgenvironment.xml`. Hands back the undo.
pub fn add_territory_file(m: &mut Mission, name: &str) -> Vec<super::MissionEdit> {
    let rel = format!("env/{name}.xml");
    let mut edits = Vec::new();
    if m.file(&rel).is_none() {
        edits.push(super::file_edit(m, &rel.clone(), |m| m.put(&rel, super::FileData::Xml(super::xml::XmlDoc::new(Element::new("territory-type").with_child(Element::new("territory").with_attr("color", "4291543295")))))));
    }
    let env = m.key("cfgenvironment.xml").unwrap_or_else(|| "cfgenvironment.xml".into());
    edits.push(super::file_edit(m, &env.clone(), |m| {
        let d = m.ensure_xml(&env, "env");
        let t = d.root.ensure_child("territories");
        if !t.children_named("file").any(|f| f.attr("path").is_some_and(|p| p.eq_ignore_ascii_case(&rel))) {
            let at = t.children.iter().rposition(|n| matches!(n, super::xml::Node::Element(e) if e.name == "file")).map(|i| i + 1).unwrap_or(0);
            t.children.insert(at, super::xml::Node::Element(Element::new("file").with_attr("path", rel.clone())));
        }
    }));
    edits
}

/// Formats seconds as a compact human-readable duration (`30s`, `15m`, `4h`, `1d 12h`).
pub fn format_duration(secs: i64) -> String {
    if secs <= 0 {
        return "0s".into();
    }
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    let rem_s = secs % 60;
    let mut parts = Vec::new();
    if days > 0 {
        parts.push(format!("{days}d"));
    }
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if mins > 0 && days == 0 {
        parts.push(format!("{mins}m"));
    }
    if rem_s > 0 && days == 0 && hours == 0 {
        parts.push(format!("{rem_s}s"));
    }
    if parts.is_empty() {
        format!("{secs}s")
    } else {
        parts.join(" ")
    }
}

/// Multi-file effective `<type>` after merging all `types` files in load order (DayZ 1.30 rules).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectiveType {
    pub row: TypeRow,
    /// File key that supplied each `TYPE_ORDER` slot:
    /// `0=nominal, 1=lifetime, 2=restock, 3=min, 4=quantmin, 5=quantmax, 6=cost, 7=flags, 8=category, 9=usage, 10=value, 11=tag`.
    pub sources: [Option<String>; 12],
    /// All definitions across files in load order: `(file, child_index, row)`.
    pub defs: Vec<(String, usize, TypeRow)>,
    pub distinct_files: usize,
}

/// Merges `<type>` definitions across `db/types.xml` and `<ce type="types">` in load order.
/// Mirrors DayZ 1.30 server loading rules: scalars, flags and category replace when present;
/// `usage`/`value` replace only when at least one known flag (or user group) resolves;
/// `tag` replaces when non-empty.
pub fn effective_types(m: &Mission) -> Vec<EffectiveType> {
    use std::collections::{HashMap, HashSet};
    let known_u: HashSet<String> = m.limits("usageflags").into_iter().map(|s| s.to_ascii_lowercase()).collect();
    let known_v: HashSet<String> = m.limits("valueflags").into_iter().map(|s| s.to_ascii_lowercase()).collect();
    let user_u: HashMap<String, Vec<String>> = m.user_limits("usageflags").into_iter().map(|(k, v)| (k.to_ascii_lowercase(), v)).collect();
    let user_v: HashMap<String, Vec<String>> = m.user_limits("valueflags").into_iter().map(|(k, v)| (k.to_ascii_lowercase(), v)).collect();

    let resolves = |plain: &[String], groups: &[String], known: &HashSet<String>, umap: &HashMap<String, Vec<String>>| -> bool {
        if known.is_empty() && umap.is_empty() {
            return !plain.is_empty() || !groups.is_empty();
        }
        if plain.iter().any(|p| known.contains(&p.to_ascii_lowercase())) {
            return true;
        }
        groups.iter().any(|g| {
            umap.get(&g.to_ascii_lowercase())
                .is_some_and(|members| members.iter().any(|x| known.contains(&x.to_ascii_lowercase())))
        })
    };

    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, EffectiveType> = HashMap::new();
    for (file, idx, def) in all_types(m) {
        let key = def.name.to_ascii_lowercase();
        let entry = map.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            EffectiveType {
                row: TypeRow { name: def.name.clone(), ..Default::default() },
                sources: Default::default(),
                defs: Vec::new(),
                distinct_files: 0,
            }
        });
        entry.row.name = def.name.clone();
        if let Some(v) = def.nominal { entry.row.nominal = Some(v); entry.sources[0] = Some(file.clone()); }
        if let Some(v) = def.lifetime { entry.row.lifetime = Some(v); entry.sources[1] = Some(file.clone()); }
        if let Some(v) = def.restock { entry.row.restock = Some(v); entry.sources[2] = Some(file.clone()); }
        if let Some(v) = def.min { entry.row.min = Some(v); entry.sources[3] = Some(file.clone()); }
        if let Some(v) = def.quantmin { entry.row.quantmin = Some(v); entry.sources[4] = Some(file.clone()); }
        if let Some(v) = def.quantmax { entry.row.quantmax = Some(v); entry.sources[5] = Some(file.clone()); }
        if let Some(v) = def.cost { entry.row.cost = Some(v); entry.sources[6] = Some(file.clone()); }
        if def.flags.iter().any(Option::is_some) {
            entry.row.flags = def.flags;
            entry.sources[7] = Some(file.clone());
        }
        if !def.category.is_empty() {
            entry.row.category = def.category.clone();
            entry.sources[8] = Some(file.clone());
        }
        if resolves(&def.usage, &def.usage_user, &known_u, &user_u) {
            entry.row.usage = def.usage.clone();
            entry.row.usage_user = def.usage_user.clone();
            entry.sources[9] = Some(file.clone());
        }
        if resolves(&def.value, &def.value_user, &known_v, &user_v) {
            entry.row.value = def.value.clone();
            entry.row.value_user = def.value_user.clone();
            entry.sources[10] = Some(file.clone());
        }
        if !def.tag.is_empty() {
            entry.row.tag = def.tag.clone();
            entry.sources[11] = Some(file.clone());
        }
        if entry.defs.last().is_none_or(|(prev_f, _, _)| prev_f != &file) {
            entry.distinct_files += 1;
        }
        entry.defs.push((file, idx, def));
    }
    order.into_iter().filter_map(|k| map.remove(&k)).collect()
}

/// Finds `cfgrandompresets.xml` preset `(kind, name)` pairs referencing `type_name`.
pub fn type_preset_references(m: &Mission, type_name: &str) -> Vec<(String, String)> {
    let want = type_name.trim();
    if want.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for f in m.ce_files("randompresets") {
        let Some(d) = m.xml(&f) else { continue };
        for p in d.root.elements() {
            if p.name != "cargo" && p.name != "attachments" {
                continue;
            }
            let pname = p.attr("name").unwrap_or("");
            let uses = p.children_named("item").any(|it| it.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(want)));
            if uses && !pname.is_empty() && !out.iter().any(|(k, n): &(String, String)| k == &p.name && n.eq_ignore_ascii_case(pname)) {
                out.push((p.name.clone(), pname.to_string()));
            }
        }
    }
    out.sort();
    out
}

/// Valid DayZ 1.30 dynamic event name prefixes (case-sensitive).
pub const EVENT_SPAWNER_PREFIXES: [&str; 8] = ["Vehicle", "Static", "Loot", "Infected", "Animal", "Ambient", "Item", "Trajectory"];

/// Merges dynamic events across `db/events.xml` and `<ce type="events">` in load order (DayZ 1.30 rules).
/// An `<active>0</active>` entry removes any earlier event of that exact name.
/// Returns `(source_files, merged_row)`.
pub fn effective_events(m: &Mission) -> Vec<(Vec<String>, EventRow)> {
    use std::collections::HashMap;
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, (Vec<String>, EventRow)> = HashMap::new();
    for file in m.ce_files("events") {
        let Some(d) = m.xml(&file) else { continue };
        for el in d.root.children_named("event") {
            let r = EventRow::read(el);
            if r.name.is_empty() {
                continue;
            }
            if r.active == Some(false) {
                map.remove(&r.name);
                order.retain(|n| n != &r.name);
                continue;
            }
            if let Some((files, acc)) = map.get_mut(&r.name) {
                if !files.contains(&file) {
                    files.push(file.clone());
                }
                if r.nominal.is_some() { acc.nominal = r.nominal; }
                if r.min.is_some() { acc.min = r.min; }
                if r.max.is_some() { acc.max = r.max; }
                if r.lifetime.is_some() { acc.lifetime = r.lifetime; }
                if r.restock.is_some() { acc.restock = r.restock; }
                if r.saferadius.is_some() { acc.saferadius = r.saferadius; }
                if r.distanceradius.is_some() { acc.distanceradius = r.distanceradius; }
                if r.cleanupradius.is_some() { acc.cleanupradius = r.cleanupradius; }
                if r.secondary.is_some() { acc.secondary = r.secondary.clone(); }
                if r.position.is_some() { acc.position = r.position.clone(); }
                if r.limit.is_some() { acc.limit = r.limit.clone(); }
                if r.active.is_some() { acc.active = r.active; }
                // Engine rule: <flags> falls back to 0 when omitted in an override.
                acc.flags = r.flags;
                for ch in r.children {
                    if let Some(old) = acc.children.iter_mut().find(|c| c.kind == ch.kind) {
                        *old = ch;
                    } else {
                        acc.children.push(ch);
                    }
                }
            } else {
                order.push(r.name.clone());
                map.insert(r.name.clone(), (vec![file.clone()], r));
            }
        }
    }
    order.into_iter().filter_map(|k| map.remove(&k)).collect()
}

/// Returns DayZ 1.30 spawner rule warnings for `r` (messages are untranslated keys for `i18n::t`).
pub fn event_spawner_warnings(m: &Mission, r: &EventRow) -> Vec<&'static str> {
    let mut out = Vec::new();
    if r.name.is_empty() {
        return out;
    }
    if !EVENT_SPAWNER_PREFIXES.iter().any(|p| r.name.starts_with(p)) {
        out.push("Event name does not start with a recognised spawner prefix (Vehicle, Static, Loot, Infected, Animal, Ambient, Item, Trajectory), so the server ignores it.");
        return out;
    }
    if r.active == Some(false) {
        return out;
    }
    let pos_mode = r.position.as_deref().unwrap_or("fixed");
    let lim_mode = r.limit.as_deref().unwrap_or("mixed");
    let needs_pos = r.name.starts_with("Vehicle") || r.name.starts_with("Static") || r.name.starts_with("Item");
    let always_needs_children = r.name.starts_with("Infected") || r.name.starts_with("Animal") || r.name.starts_with("Ambient") || r.name.starts_with("Trajectory");
    let is_loot = r.name.starts_with("Loot");

    let mut has_pos = false;
    let mut has_group = false;
    for f in m.ce_files("eventspawns") {
        let Some(d) = m.xml(&f) else { continue };
        for ev in d.root.children_named("event") {
            if ev.attr("name") == Some(r.name.as_str()) {
                for p in ev.children_named("pos") {
                    has_pos = true;
                    if p.attr("group").is_some_and(|g| !g.is_empty()) {
                        has_group = true;
                    }
                }
            }
        }
    }

    if needs_pos && pos_mode != "player" && !has_pos {
        out.push("Disabled at start: no positions in cfgeventspawns.xml.");
    }
    if !is_loot && (lim_mode == "parent" || lim_mode == "mixed") && r.max.unwrap_or(0) <= 0 {
        out.push("Disabled at start: limit is parent/mixed with max = 0.");
    }
    if !is_loot && (lim_mode == "child" || lim_mode == "mixed") && !r.children.is_empty() && r.children.iter().all(|c| c.max <= 0) {
        out.push("Disabled at start: every child has max = 0.");
    }
    if r.children.is_empty() && (always_needs_children || (needs_pos && !has_group)) {
        out.push("Disabled at start: event has no children.");
    }
    if let (Some(n), Some(mi)) = (r.nominal, r.min) {
        if lim_mode != "custom" && mi > n {
            out.push("min is above nominal (lowered to nominal unless limit is custom).");
        }
    }
    out
}

/// Renames an event group in `cfgeventgroups.xml` and updates all matching `group="..."` attributes
/// in `cfgeventspawns.xml` (and `<ce type="eventspawns">` files).
pub fn rename_event_group(m: &mut Mission, old_name: &str, new_name: &str) -> Vec<super::MissionEdit> {
    let old_t = old_name.trim();
    let new_t = new_name.trim();
    if old_t.is_empty() || new_t.is_empty() || old_t == new_t {
        return Vec::new();
    }
    let mut edits = Vec::new();
    if let Some(gf) = m.key("cfgeventgroups.xml") {
        let idxs: Vec<usize> = m.xml(&gf).map(|d| {
            d.root.children.iter().enumerate().filter_map(|(i, n)| match n {
                super::xml::Node::Element(e) if e.name == "group" && e.attr("name").is_some_and(|a| a.eq_ignore_ascii_case(old_t)) => Some(i),
                _ => None,
            }).collect()
        }).unwrap_or_default();
        for i in idxs {
            if let Some(ed) = super::element_edit(m, &gf, &[i], |e| e.set_attr("name", new_t.to_string())) {
                edits.push(ed);
            }
        }
    }
    for sf in m.ce_files("eventspawns") {
        let hits: Vec<(usize, usize)> = m.xml(&sf).map(|d| {
            let mut v = Vec::new();
            for (ei, en) in d.root.children.iter().enumerate() {
                let super::xml::Node::Element(ev) = en else { continue };
                if ev.name != "event" { continue; }
                for (pi, pn) in ev.children.iter().enumerate() {
                    let super::xml::Node::Element(pos) = pn else { continue };
                    if pos.name == "pos" && pos.attr("group").is_some_and(|g| g.eq_ignore_ascii_case(old_t)) {
                        v.push((ei, pi));
                    }
                }
            }
            v
        }).unwrap_or_default();
        for (ei, pi) in hits {
            if let Some(ed) = super::element_edit(m, &sf, &[ei, pi], |e| e.set_attr("group", new_t.to_string())) {
                edits.push(ed);
            }
        }
    }
    edits
}

/// DayZ 1.30 `messages.xml` constants and typed representation.
pub const MAX_MESSAGE_BYTES: usize = 1151;
pub const MAX_MESSAGE_MINUTES: i64 = 525_600;
pub const COUNTDOWN_STEPS: [i64; 12] = [90, 60, 45, 30, 20, 15, 10, 5, 4, 3, 2, 1];
pub const MESSAGE_ORDER: [&str; 7] = ["delay", "repeat", "deadline", "onconnect", "shutdown", "time", "text"];

#[derive(Clone, Debug, PartialEq, Default)]
pub struct MessageRow {
    pub delay: i64,
    pub repeat: i64,
    pub deadline: i64,
    pub onconnect: bool,
    pub shutdown: bool,
    pub time: String,
    pub text: String,
}

/// Parsed `<time>` specification (`HH:MM[:SS] [DD[.MM[.YYYY]]]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageSchedule {
    Daily,
    Monthly,
    Yearly,
    Once,
}

pub fn parse_message_time(text: &str) -> Option<MessageSchedule> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let (time_part, date_part) = match trimmed.split_once(' ') {
        Some((t, d)) => (t.trim(), d.trim()),
        None => (trimmed, ""),
    };
    let t_toks: Vec<&str> = time_part.split([':', '.', '/']).collect();
    if !(2..=3).contains(&t_toks.len()) || t_toks.iter().any(|s| s.is_empty() || s.len() > 4 || !s.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let hour: u32 = t_toks[0].parse().ok()?;
    let min: u32 = t_toks[1].parse().ok()?;
    let sec: u32 = match t_toks.get(2) {
        Some(s) => s.parse().ok()?,
        None => 0,
    };
    if hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    if date_part.is_empty() {
        return Some(MessageSchedule::Daily);
    }
    let d_toks: Vec<&str> = date_part.split([':', '.', '/']).collect();
    if !(1..=3).contains(&d_toks.len()) || d_toks.iter().any(|s| s.is_empty() || s.len() > 4 || !s.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let day: u32 = d_toks[0].parse().ok()?;
    if !(1..=31).contains(&day) {
        return None;
    }
    if let Some(m_s) = d_toks.get(1) {
        let month: u32 = m_s.parse().ok()?;
        if !(1..=12).contains(&month) {
            return None;
        }
    }
    if let Some(y_s) = d_toks.get(2) {
        let year: u32 = y_s.parse().ok()?;
        if !(2000..=2999).contains(&year) {
            return None;
        }
    }
    Some(match d_toks.len() {
        1 => MessageSchedule::Monthly,
        2 => MessageSchedule::Yearly,
        _ => MessageSchedule::Once,
    })
}

impl MessageRow {
    pub fn read(e: &Element) -> Self {
        Self {
            delay: e.child_i64("delay").unwrap_or(0).max(0),
            repeat: e.child_i64("repeat").unwrap_or(0).max(0),
            deadline: e.child_i64("deadline").unwrap_or(0).max(0),
            onconnect: e.child_i64("onconnect").unwrap_or(0) != 0,
            shutdown: e.child_i64("shutdown").unwrap_or(0) != 0,
            time: e.child_text("time").unwrap_or_default().trim().to_string(),
            text: e.child_text("text").unwrap_or_default(),
        }
    }

    pub fn write(&self, e: &mut Element) {
        for (k, v) in [("delay", self.delay), ("repeat", self.repeat), ("deadline", self.deadline)] {
            if v == 0 {
                e.remove_children(k);
            } else {
                e.set_child_num(k, v as f64, &MESSAGE_ORDER);
            }
        }
        for (k, on) in [("onconnect", self.onconnect), ("shutdown", self.shutdown)] {
            if on {
                e.set_child_num(k, 1.0, &MESSAGE_ORDER);
            } else {
                e.remove_children(k);
            }
        }
        if self.time.trim().is_empty() {
            e.remove_children("time");
        } else {
            e.set_child_text("time", self.time.trim(), &MESSAGE_ORDER);
        }
        e.set_child_text("text", &self.text, &MESSAGE_ORDER);
    }

    pub fn is_active(&self) -> bool {
        !self.text.trim().is_empty() && (self.onconnect || self.repeat > 0 || self.deadline > 0 || !self.time.trim().is_empty())
    }

    pub fn warnings(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.text.trim().is_empty() {
            out.push("Message has no text, so the server skips it.");
        } else if self.text.len() > MAX_MESSAGE_BYTES {
            out.push("Text is longer than 1151 bytes; the server crops the rest.");
        }
        if !self.onconnect && self.repeat == 0 && self.deadline == 0 && self.time.trim().is_empty() {
            out.push("No mode is active (enable onconnect, repeat, deadline or time).");
        }
        if !self.time.trim().is_empty() && parse_message_time(&self.time).is_none() {
            out.push("Time must be HH:MM[:SS] optionally followed by DD[.MM[.YYYY]].");
        }
        if self.shutdown && self.deadline == 0 && self.time.trim().is_empty() {
            out.push("shutdown only runs with a deadline or scheduled time.");
        }
        if self.delay > 0 && !self.onconnect {
            out.push("delay only applies to onconnect messages.");
        }
        out
    }

    pub fn preview_text(&self, server_name: &str, port: &str, tmin: &str) -> String {
        self.text
            .replace("#name", server_name)
            .replace("#port", port)
            .replace("#tmin", tmin)
    }
}

/// CE file kinds supported by `cfgeconomycore.xml`: `(type, default_root)`.
pub const CE_KINDS: [(&str, &str); 5] = [
    ("types", "types"),
    ("messages", "messages"),
    ("events", "events"),
    ("spawnabletypes", "spawnabletypes"),
    ("randompresets", "randompresets"),
];

/// Folders currently referenced by `<ce folder="...">` in `cfgeconomycore.xml`.
pub fn ce_folders(m: &Mission) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(core) = m.xml("cfgeconomycore.xml") {
        for ce in core.root.children_named("ce") {
            let f = ce.attr("folder").unwrap_or("").trim_matches(['/', '\\']).to_string();
            if !f.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(&f)) {
                out.push(f);
            }
        }
    }
    out
}

/// Removes a `<file .../>` entry from `cfgeconomycore.xml` (and optionally deletes the file from `m`).
pub fn remove_ce_file(m: &mut Mission, rel: &str, delete_file: bool) -> Vec<super::MissionEdit> {
    let rel_norm = rel.replace('\\', "/");
    let mut edits = Vec::new();
    if let Some(core) = m.key("cfgeconomycore.xml") {
        edits.push(super::file_edit(m, &core.clone(), |m| {
            let Some(d) = m.xml_mut(&core) else { return };
            for n in d.root.children.iter_mut() {
                let super::xml::Node::Element(ce) = n else { continue };
                if ce.name != "ce" { continue; }
                let folder = ce.attr("folder").unwrap_or("").trim_matches(['/', '\\']).to_string();
                ce.retain_elements(|f| {
                    if f.name != "file" { return true; }
                    let name = f.attr("name").unwrap_or("");
                    let full = if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") };
                    !full.eq_ignore_ascii_case(&rel_norm)
                });
            }
            d.root.retain_elements(|ce| ce.name != "ce" || ce.children_named("file").next().is_some());
        }));
    }
    if delete_file && m.file(&rel_norm).is_some() {
        edits.push(super::file_edit(m, &rel_norm.clone(), |m| { m.remove(&rel_norm); }));
    }
    edits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_tell_what_they_place() {
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 16.0));
        let events = m.ce_files("events")[0].clone();
        let d = m.xml_mut(&events).unwrap();
        d.root.push(super::super::xml::parse_str(r#"<event name="VehicleSedan"><children><child type="Sedan_Wine" min="0" max="1"/><child type="Sedan" min="0" max="3"/><child type="Sedan_Black" min="0" max="3"/></children></event>"#).unwrap().root);
        let kids = event_child_types(&m);
        assert_eq!(kids["vehiclesedan"], ["Sedan", "Sedan_Black", "Sedan_Wine"]);
    }
    use crate::mission::xml;

    #[test]
    fn new_ce_and_territory_files_are_registered() {
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 4.0));
        add_ce_file(&mut m, "custom", "types_mod.xml", "types", "types");
        assert!(m.ce_files("types").contains(&"custom/types_mod.xml".to_string()));
        add_territory_file(&mut m, "wolf_territories");
        assert!(m.territory_files().contains(&"env/wolf_territories.xml".to_string()));
        assert!(crate::mission::validate::check(&m, None).iter().all(|i| i.level != crate::mission::validate::Level::Error));
    }

    #[test]
    fn type_rows_change_only_what_differs() {
        let src = r#"<types><type name="ACOGOptic"><nominal>10</nominal><lifetime>14400</lifetime><restock>1800</restock><min>6</min><quantmin>-1</quantmin><quantmax>-1</quantmax><cost>100</cost><flags count_in_cargo="0" count_in_hoarder="0" count_in_map="1" count_in_player="0" crafted="0" deloot="0"/><category name="weapons"/><usage name="Military"/><usage user="TownVillage"/><value name="Tier3"/><extra foo="1"/></type></types>"#;
        let mut d = xml::parse(src.as_bytes()).unwrap();
        let e = d.root.child_mut("type").unwrap();
        let before = e.clone();
        let mut r = TypeRow::read(e);
        assert_eq!(r.nominal, Some(10));
        assert_eq!(r.usage, vec!["Military"]);
        assert_eq!(r.usage_user, vec!["TownVillage"]);
        assert_eq!(r.flags[2], Some(true));
        r.write(e);
        assert_eq!(*e, before, "writing an unchanged row changes nothing");
        r.nominal = Some(20);
        r.usage.push("Police".into());
        r.tag.push("shelves".into());
        r.flags[5] = Some(true);
        r.write(e);
        let again = TypeRow::read(e);
        assert_eq!(again, r);
        assert!(e.child("extra").is_some(), "unknown elements stay");
        let names: Vec<_> = e.elements().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["nominal", "lifetime", "restock", "min", "quantmin", "quantmax", "cost", "flags", "category", "usage", "usage", "usage", "value", "tag", "extra"]);
        BulkOp::Scale("nominal", 0.5).apply(&mut r);
        assert_eq!(r.nominal, Some(10));
        assert_eq!(r.min, Some(6));
        BulkOp::Scale("nominal", 0.2).apply(&mut r);
        assert_eq!(r.min, Some(2));
    }

    #[test]
    fn merge_move_presets_and_references_work() {
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 4.0));
        add_ce_file(&mut m, "custom", "types_extra.xml", "types", "types");
        let inc = xml::parse(br#"<types><type name="NewRifle"><nominal>4</nominal></type></types>"#).unwrap();
        let (edits, added, updated) = merge_types(&mut m, "db/types.xml", &inc, false);
        assert_eq!((edits.len(), added, updated), (1, 1, 0));
        let idx = m.xml("db/types.xml").unwrap().root.children.iter().position(|n| matches!(n, xml::Node::Element(e) if e.attr("name") == Some("NewRifle"))).unwrap();
        let mv = move_types(&mut m, &[("db/types.xml".into(), idx)], "custom/types_extra.xml");
        assert_eq!(mv.len(), 2);
        assert!(all_types(&m).iter().any(|(f, _, r)| f == "custom/types_extra.xml" && r.name == "NewRifle"));

        let w = TypeRow::with_preset("AKM", TypePreset::Weapon);
        assert_eq!(TypeRow::read(&w).category, vec!["weapons"]);
    }

    #[test]
    fn event_rows_round_trip() {
        let mut e = EventRow::new_element("VehicleTest");
        let mut r = EventRow::read(&e);
        assert_eq!(r.position.as_deref(), Some("fixed"));
        r.children.push(EventChild { kind: "OffroadHatchback".into(), min: 1, max: 1, lootmin: 0, lootmax: 0, ..Default::default() });
        r.children.push(EventChild { kind: "Sedan_02".into(), min: 0, max: 2, lootmin: 0, lootmax: 0, ..Default::default() });
        r.write(&mut e);
        assert_eq!(EventRow::read(&e), r);
        r.children.remove(0);
        r.write(&mut e);
        assert_eq!(EventRow::read(&e), r);
        let names: Vec<_> = e.elements().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["nominal", "min", "max", "lifetime", "restock", "saferadius", "distanceradius", "cleanupradius", "flags", "position", "limit", "active", "children"]);
    }

    #[test]
    fn effective_types_merges_and_tracks_sources() {
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 4.0));
        m.put("db/types.xml", super::super::FileData::Xml(xml::parse(br#"<types><type name="AKM"><nominal>4</nominal><lifetime>14400</lifetime><category name="weapons"/><usage name="Military"/></type></types>"#).unwrap()));
        add_ce_file(&mut m, "custom", "mod_types.xml", "types", "types");
        m.put("custom/mod_types.xml", super::super::FileData::Xml(xml::parse(br#"<types><type name="akm"><nominal>12</nominal><tag name="floor"/></type></types>"#).unwrap()));
        let eff = effective_types(&m);
        assert_eq!(eff.len(), 1);
        assert_eq!(eff[0].distinct_files, 2);
        assert_eq!(eff[0].row.nominal, Some(12));
        assert_eq!(eff[0].row.lifetime, Some(14400));
        assert_eq!(eff[0].row.usage, vec!["Military"]);
        assert_eq!(eff[0].sources[0].as_deref(), Some("custom/mod_types.xml"));
        assert_eq!(eff[0].sources[1].as_deref(), Some("db/types.xml"));
        assert_eq!(eff[0].sources[11].as_deref(), Some("custom/mod_types.xml"));
        let mut r = eff[0].row.clone();
        BulkOp::AddDelta("nominal", -3).apply(&mut r);
        assert_eq!(r.nominal, Some(9));
        assert_eq!(format_duration(5400), "1h 30m");
    }

    #[test]
    fn messages_and_ce_removal_work() {
        assert_eq!(parse_message_time("06:00"), Some(MessageSchedule::Daily));
        assert_eq!(parse_message_time("18:30:00 15.08.2026"), Some(MessageSchedule::Once));
        assert_eq!(parse_message_time("25:00"), None);
        let msg = MessageRow { delay: 5, repeat: 15, deadline: 0, onconnect: false, shutdown: true, time: String::new(), text: "Hi #name".into() };
        assert_eq!(msg.warnings().len(), 2);
        assert_eq!(msg.preview_text("MyServer", "2302", "10"), "Hi MyServer");

        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 4.0));
        add_ce_file(&mut m, "custom", "extra_msg.xml", "messages", "messages");
        assert!(m.ce_files("messages").contains(&"custom/extra_msg.xml".to_string()));
        remove_ce_file(&mut m, "custom/extra_msg.xml", true);
        assert!(!m.ce_files("messages").contains(&"custom/extra_msg.xml".to_string()));
        assert!(m.file("custom/extra_msg.xml").is_none());

        // Empty folder must not produce a leading slash or duplicate entry.
        m.put("root_spw.xml", super::super::FileData::Xml(xml::parse(b"<spawnabletypes/>").unwrap()));
        add_ce_file(&mut m, "", "root_spw.xml", "spawnabletypes", "spawnabletypes");
        assert!(m.file("/root_spw.xml").is_none());
        assert!(m.file("root_spw.xml").is_some());
    }

    #[test]
    fn event_group_rename_updates_spawns() {
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 4.0));
        m.put("cfgeventgroups.xml", super::super::FileData::Xml(xml::parse(br#"<eventgroupdef><group name="OldGrp"><child type="Land_Wreck"/></group></eventgroupdef>"#).unwrap()));
        m.put("cfgeventspawns.xml", super::super::FileData::Xml(xml::parse(br#"<eventposdef><event name="StaticConvoy"><pos x="10" z="20" a="0" group="OldGrp"/></event></eventposdef>"#).unwrap()));
        let edits = rename_event_group(&mut m, "OldGrp", "NewGrp");
        assert_eq!(edits.len(), 2);
        assert_eq!(event_group_names(&m), vec!["NewGrp"]);
        let pos = m.xml("cfgeventspawns.xml").unwrap().root.child("event").unwrap().child("pos").unwrap();
        assert_eq!(pos.attr("group"), Some("NewGrp"));
    }
}
