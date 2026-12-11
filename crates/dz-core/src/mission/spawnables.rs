//! DayZ 1.30 `cfgspawnabletypes.xml` and `cfgrandompresets.xml` model, merge, odds, roll
//! simulation, preset refactoring and bulk edits.
//!
//! Server loader rules:
//! - Every `randompresets` file loads before any `spawnabletypes` file. `<cargo>` and
//!   `<attachments>` presets live in separate namespaces; the first definition of a preset name wins.
//! - A block with `preset="x"` takes that preset's items (then appends any inline `<item>`
//!   children) and uses the preset's `chance` unless the block specifies its own. Missing or
//!   negative `chance` means `1.0`.
//! - A block spawns at most one item at runtime: first a gate roll against `block_chance`, then a
//!   uniform `[0, 1)` roll walked against the running sum of item chances in list order.
//! - Later `<type>` definitions merge over earlier ones: `hoarder` / `unique` reset only when
//!   named, `damage` replaces when present, and `cargo` / `attachments` blocks replace all blocks
//!   of that kind when present.

use super::classes::ClassIndex;
use super::xml::{Element, Node};
use super::{element_edit, insert_child, Mission, MissionEdit};
use rand::Rng;
use std::collections::{HashMap, HashSet};

pub const SPAWNABLE_TYPE_ORDER: [&str; 8] = ["hoarder", "unique", "damage", "bind", "subcounter", "spawn", "cargo", "attachments"];
pub const SPAWNABLE_ITEM_ORDER: [&str; 3] = ["damage", "cargo", "attachments"];
pub const MAX_ROLL_DEPTH: usize = 4;
pub const MAX_ROLL_ITEMS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Cargo,
    Attachments,
}

impl BlockKind {
    pub fn tag(self) -> &'static str {
        match self {
            BlockKind::Cargo => "cargo",
            BlockKind::Attachments => "attachments",
        }
    }
    pub fn from_tag(tag: &str) -> Option<Self> {
        if tag.eq_ignore_ascii_case("cargo") {
            Some(BlockKind::Cargo)
        } else if tag.eq_ignore_ascii_case("attachments") {
            Some(BlockKind::Attachments)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DamageRange {
    pub min: Option<f32>,
    pub max: Option<f32>,
}

impl DamageRange {
    pub fn read(e: &Element) -> Self {
        Self { min: e.attr_f32("min"), max: e.attr_f32("max") }
    }
    pub fn write(&self, e: &mut Element) {
        match self.min {
            Some(v) => e.set_attr_f32("min", v),
            None => e.remove_attr("min"),
        }
        match self.max {
            Some(v) => e.set_attr_f32("max", v),
            None => e.remove_attr("max"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SpwItem {
    pub name: String,
    pub chance: Option<f32>,
    pub quantmin: Option<f32>,
    pub quantmax: Option<f32>,
    pub equip: bool,
    pub damage: Option<DamageRange>,
    pub blocks: Vec<SpwBlock>,
}

impl SpwItem {
    pub fn read(e: &Element) -> Self {
        let equip = e.attr("equip").is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
        let damage = e.child("damage").map(DamageRange::read);
        let blocks = e.elements().filter_map(|sub| SpwBlock::try_read(sub)).collect();
        Self {
            name: e.attr("name").unwrap_or("").to_string(),
            chance: e.attr_f32("chance"),
            quantmin: e.attr_f32("quantmin"),
            quantmax: e.attr_f32("quantmax"),
            equip,
            damage,
            blocks,
        }
    }

    pub fn write(&self, e: &mut Element) {
        if e.attr("name") != Some(self.name.as_str()) {
            e.set_attr("name", self.name.clone());
        }
        match self.chance {
            Some(v) => e.set_attr_f32("chance", v),
            None => e.remove_attr("chance"),
        }
        match self.quantmin {
            Some(v) => e.set_attr_f32("quantmin", v),
            None => e.remove_attr("quantmin"),
        }
        match self.quantmax {
            Some(v) => e.set_attr_f32("quantmax", v),
            None => e.remove_attr("quantmax"),
        }
        if self.equip {
            e.set_attr("equip", "true");
        } else {
            e.remove_attr("equip");
        }
        match &self.damage {
            Some(d) => {
                let el = e.ensure_child_ordered("damage", &SPAWNABLE_ITEM_ORDER);
                d.write(el);
            }
            None => e.remove_children("damage"),
        }
        sync_blocks(e, &self.blocks, &SPAWNABLE_ITEM_ORDER);
    }

    pub fn to_element(&self) -> Element {
        let mut e = Element::new("item");
        self.write(&mut e);
        e
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpwBlock {
    pub kind: BlockKind,
    /// Only used when this block is a top-level preset in `cfgrandompresets.xml`.
    pub name: String,
    pub preset: String,
    pub chance: Option<f32>,
    pub items: Vec<SpwItem>,
}

impl Default for SpwBlock {
    fn default() -> Self {
        Self {
            kind: BlockKind::Cargo,
            name: String::new(),
            preset: String::new(),
            chance: Some(1.0),
            items: Vec::new(),
        }
    }
}

impl SpwBlock {
    pub fn try_read(e: &Element) -> Option<Self> {
        let kind = BlockKind::from_tag(&e.name)?;
        Some(Self {
            kind,
            name: e.attr("name").unwrap_or("").to_string(),
            preset: e.attr("preset").unwrap_or("").to_string(),
            chance: e.attr_f32("chance"),
            items: e.children_named("item").map(SpwItem::read).collect(),
        })
    }

    pub fn write(&self, e: &mut Element, is_preset: bool) {
        e.name = self.kind.tag().to_string();
        if is_preset {
            if e.attr("name") != Some(self.name.as_str()) {
                e.set_attr("name", self.name.clone());
            }
            e.remove_attr("preset");
        } else {
            e.remove_attr("name");
            if self.preset.trim().is_empty() {
                e.remove_attr("preset");
            } else if e.attr("preset") != Some(self.preset.trim()) {
                e.set_attr("preset", self.preset.trim().to_string());
            }
        }
        match self.chance {
            Some(v) => e.set_attr_f32("chance", v),
            None => e.remove_attr("chance"),
        }
        let mut n = 0usize;
        for el in e.children_named_mut("item") {
            if let Some(item) = self.items.get(n) {
                item.write(el);
            }
            n += 1;
        }
        if n > self.items.len() {
            let mut seen = 0usize;
            let keep = self.items.len();
            e.retain_elements(|el| {
                if el.name != "item" {
                    return true;
                }
                seen += 1;
                seen <= keep
            });
        }
        for item in self.items.iter().skip(n) {
            e.push(item.to_element());
        }
    }

    pub fn to_element(&self, is_preset: bool) -> Element {
        let mut e = Element::new(self.kind.tag());
        self.write(&mut e, is_preset);
        e
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SpwRow {
    pub name: String,
    pub hoarder: bool,
    pub unique: bool,
    pub damage: Option<DamageRange>,
    pub bind: Option<String>,
    pub subcounter: Option<(Option<i64>, Option<i64>)>,
    pub spawn_batch: Option<i64>,
    pub blocks: Vec<SpwBlock>,
}

impl SpwRow {
    pub fn read(e: &Element) -> Self {
        let damage = e.child("damage").map(DamageRange::read);
        let bind = e.child("bind").and_then(|b| b.attr("name").map(str::to_string));
        let subcounter = e.child("subcounter").map(|s| (s.attr_i64("min"), s.attr_i64("max")));
        let spawn_batch = e.child("spawn").and_then(|s| s.attr_i64("batch"));
        let blocks = e.elements().filter_map(SpwBlock::try_read).collect();
        Self {
            name: e.attr("name").unwrap_or("").to_string(),
            hoarder: e.child("hoarder").is_some(),
            unique: e.child("unique").is_some(),
            damage,
            bind,
            subcounter,
            spawn_batch,
            blocks,
        }
    }

    pub fn write(&self, e: &mut Element) {
        if e.attr("name") != Some(self.name.as_str()) {
            e.set_attr("name", self.name.clone());
        }
        if self.hoarder {
            e.ensure_child_ordered("hoarder", &SPAWNABLE_TYPE_ORDER);
        } else {
            e.remove_children("hoarder");
        }
        if self.unique {
            e.ensure_child_ordered("unique", &SPAWNABLE_TYPE_ORDER);
        } else {
            e.remove_children("unique");
        }
        match &self.damage {
            Some(d) => {
                let el = e.ensure_child_ordered("damage", &SPAWNABLE_TYPE_ORDER);
                d.write(el);
            }
            None => e.remove_children("damage"),
        }
        match &self.bind {
            Some(b) if !b.trim().is_empty() => {
                e.ensure_child_ordered("bind", &SPAWNABLE_TYPE_ORDER).set_attr("name", b.trim().to_string());
            }
            _ => e.remove_children("bind"),
        }
        match self.subcounter {
            Some((mn, mx)) => {
                let el = e.ensure_child_ordered("subcounter", &SPAWNABLE_TYPE_ORDER);
                match mn {
                    Some(v) => el.set_attr_num("min", v as f64),
                    None => el.remove_attr("min"),
                }
                match mx {
                    Some(v) => el.set_attr_num("max", v as f64),
                    None => el.remove_attr("max"),
                }
            }
            None => e.remove_children("subcounter"),
        }
        match self.spawn_batch {
            Some(b) => e.ensure_child_ordered("spawn", &SPAWNABLE_TYPE_ORDER).set_attr_num("batch", b as f64),
            None => e.remove_children("spawn"),
        }
        sync_blocks(e, &self.blocks, &SPAWNABLE_TYPE_ORDER);
    }

    pub fn to_element(&self) -> Element {
        let mut e = Element::new("type");
        self.write(&mut e);
        e
    }
}

fn sync_blocks(e: &mut Element, blocks: &[SpwBlock], _order: &[&str]) {
    let mut n = 0usize;
    for el in e.elements_mut() {
        if BlockKind::from_tag(&el.name).is_some() {
            if let Some(b) = blocks.get(n) {
                b.write(el, false);
            }
            n += 1;
        }
    }
    if n > blocks.len() {
        let mut seen = 0usize;
        let keep = blocks.len();
        e.retain_elements(|el| {
            if BlockKind::from_tag(&el.name).is_none() {
                return true;
            }
            seen += 1;
            seen <= keep
        });
    }
    for b in blocks.iter().skip(n) {
        e.push(b.to_element(false));
    }
}

/// All `<type>` entries in `spawnabletypes` files: `(file, child_index, row)`.
pub fn all_spawnable_rows(m: &Mission) -> Vec<(String, usize, SpwRow)> {
    let mut out = Vec::new();
    for f in m.ce_files("spawnabletypes") {
        let Some(d) = m.xml(&f) else { continue };
        for (i, n) in d.root.children.iter().enumerate() {
            if let Node::Element(e) = n {
                if e.name == "type" {
                    out.push((f.clone(), i, SpwRow::read(e)));
                }
            }
        }
    }
    out
}

/// All presets in `randompresets` files: `(file, child_index, block)`.
pub fn all_preset_rows(m: &Mission) -> Vec<(String, usize, SpwBlock)> {
    let mut out = Vec::new();
    for f in m.ce_files("randompresets") {
        let Some(d) = m.xml(&f) else { continue };
        for (i, n) in d.root.children.iter().enumerate() {
            if let Node::Element(e) = n {
                if let Some(b) = SpwBlock::try_read(e) {
                    out.push((f.clone(), i, b));
                }
            }
        }
    }
    out
}

/// First-wins preset lookup: `(BlockKind, lower_name) -> (file, SpwBlock)`.
pub fn preset_map(m: &Mission) -> HashMap<(BlockKind, String), (String, SpwBlock)> {
    let mut map = HashMap::new();
    for (f, _, b) in all_preset_rows(m) {
        if b.name.is_empty() {
            continue;
        }
        map.entry((b.kind, b.name.to_ascii_lowercase())).or_insert((f, b));
    }
    map
}

/// Set of lower-case names in `cfgignorelist.xml`.
pub fn ignored_names(m: &Mission) -> HashSet<String> {
    m.xml("cfgignorelist.xml")
        .map(|d| d.root.children_named("type").filter_map(|e| e.attr("name").map(|s| s.to_ascii_lowercase())).collect())
        .unwrap_or_default()
}

/// Default root-level `<damage min max/>` of a spawnabletypes file, if any.
pub fn file_default_damage(m: &Mission, file: &str) -> Option<DamageRange> {
    m.xml(file).and_then(|d| d.root.child("damage")).map(DamageRange::read)
}

/// Effective spawnable definition of `type_name` merged across all `spawnabletypes` files in load order.
pub fn merge_spawnable_type(m: &Mission, type_name: &str) -> Option<SpwRow> {
    let want = type_name.trim();
    if want.is_empty() {
        return None;
    }
    let mut acc: Option<SpwRow> = None;
    for (_, _, row) in all_spawnable_rows(m) {
        if !row.name.eq_ignore_ascii_case(want) {
            continue;
        }
        match &mut acc {
            None => acc = Some(row),
            Some(cur) => {
                cur.name = row.name;
                if row.hoarder {
                    cur.hoarder = true;
                }
                if row.unique {
                    cur.unique = true;
                }
                if row.damage.is_some() {
                    cur.damage = row.damage;
                }
                if row.bind.is_some() {
                    cur.bind = row.bind;
                }
                if row.subcounter.is_some() {
                    cur.subcounter = row.subcounter;
                }
                if row.spawn_batch.is_some() {
                    cur.spawn_batch = row.spawn_batch;
                }
                let has_cargo = row.blocks.iter().any(|b| b.kind == BlockKind::Cargo);
                let has_att = row.blocks.iter().any(|b| b.kind == BlockKind::Attachments);
                if has_cargo {
                    cur.blocks.retain(|b| b.kind != BlockKind::Cargo);
                }
                if has_att {
                    cur.blocks.retain(|b| b.kind != BlockKind::Attachments);
                }
                cur.blocks.extend(row.blocks);
            }
        }
    }
    acc
}

/// Resolves effective `(chance, items)` of a block using `presets` (preset items first, then inline items).
pub fn resolve_block(block: &SpwBlock, presets: &HashMap<(BlockKind, String), (String, SpwBlock)>) -> (f32, Vec<SpwItem>) {
    let mut fallback = -1.0f32;
    let mut items = Vec::new();
    if !block.preset.trim().is_empty() {
        if let Some((_, p)) = presets.get(&(block.kind, block.preset.trim().to_ascii_lowercase())) {
            fallback = p.chance.unwrap_or(-1.0);
            items.extend(p.items.clone());
        }
    }
    items.extend(block.items.clone());
    let raw = block.chance.unwrap_or(fallback);
    let chance = if raw < 0.0 { 1.0 } else { raw };
    (chance, items)
}

/// Exact DayZ 1.30 per-item spawn probability in `[0.0, 1.0]` for each item of `items` in order.
pub fn item_odds(items: &[SpwItem], block_chance: f32) -> Vec<f32> {
    let gate = block_chance.clamp(0.0, 1.0);
    let mut sum = 0.0f32;
    let mut reached = 0.0f32;
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let c = it.chance.unwrap_or(1.0);
        sum += c;
        let top = sum.clamp(0.0, 1.0);
        let share = (top - reached).max(0.0);
        out.push(gate * share);
        if top > reached {
            reached = top;
        }
    }
    out
}

pub fn format_percent(fraction: f32) -> String {
    let pct = fraction * 100.0;
    if pct <= 0.0 {
        "0%".into()
    } else if pct < 0.1 {
        "<0.1%".into()
    } else if pct < 10.0 {
        format!("{:.1}%", (pct * 10.0).round() / 10.0)
    } else {
        format!("{}%", pct.round() as i64)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RolledItem {
    pub depth: usize,
    pub kind: BlockKind,
    pub parent: String,
    pub name: String,
    pub equip: bool,
    pub quant: Option<(f32, f32)>,
}

/// Effective quantity percent range `(min_pct, max_pct)` per DayZ 1.30 rules.
pub fn quant_range(item: &SpwItem) -> Option<(f32, f32)> {
    let mut qmax = item.quantmax.unwrap_or(-1.0);
    let mut qmin = item.quantmin.unwrap_or(-1.0);
    if qmax != -1.0 {
        qmax = qmax.clamp(0.0, 100.0);
    }
    if qmin != -1.0 {
        if qmax == -1.0 {
            qmax = 100.0;
        }
        qmin = qmin.clamp(0.0, qmax);
    }
    (qmin >= 0.0 && qmax >= 0.0).then_some((qmin, qmax))
}

/// Simulates DayZ 1.30 spawnabletypes roll on `row` (up to `MAX_ROLL_DEPTH` levels).
pub fn roll_preview(m: &Mission, row: &SpwRow, rng: &mut impl Rng) -> Vec<RolledItem> {
    let presets = preset_map(m);
    let ignored = ignored_names(m);
    let mut out = Vec::new();
    roll_blocks(&row.name, &row.blocks, 0, &presets, &ignored, rng, &mut out);
    out
}

fn roll_blocks(
    parent_name: &str,
    blocks: &[SpwBlock],
    depth: usize,
    presets: &HashMap<(BlockKind, String), (String, SpwBlock)>,
    ignored: &HashSet<String>,
    rng: &mut impl Rng,
    out: &mut Vec<RolledItem>,
) {
    if depth >= MAX_ROLL_DEPTH || out.len() >= MAX_ROLL_ITEMS {
        return;
    }
    for b in blocks {
        if out.len() >= MAX_ROLL_ITEMS {
            break;
        }
        let (chance, items) = resolve_block(b, presets);
        let filtered: Vec<&SpwItem> = items.iter().filter(|it| !it.name.is_empty() && !ignored.contains(&it.name.to_ascii_lowercase())).collect();
        if filtered.is_empty() {
            continue;
        }
        let gate: f32 = rng.gen();
        if gate > chance {
            continue;
        }
        let roll: f32 = rng.gen();
        let mut sum = 0.0f32;
        let mut picked: Option<&SpwItem> = None;
        for it in filtered {
            sum += it.chance.unwrap_or(1.0);
            if sum >= roll {
                picked = Some(it);
                break;
            }
        }
        let Some(item) = picked else { continue };
        out.push(RolledItem {
            depth,
            kind: b.kind,
            parent: parent_name.to_string(),
            name: item.name.clone(),
            equip: item.equip,
            quant: quant_range(item),
        });
        if !item.blocks.is_empty() {
            roll_blocks(&item.name, &item.blocks, depth + 1, presets, ignored, rng, out);
        }
    }
}

/// Live checks for a single spawnable type or preset row (returns plain English warnings for `i18n::t`).
pub fn row_checks(m: &Mission, row: &SpwRow, is_preset: Option<BlockKind>, classes: Option<&ClassIndex>) -> Vec<String> {
    let mut issues = Vec::new();
    let presets = preset_map(m);
    let ignored = ignored_names(m);
    let ce_types = super::ce::type_names(m);

    if is_preset.is_none() && !ce_types.is_empty() && !ce_types.contains(&row.name.to_ascii_lowercase()) {
        issues.push(format!("{} is not in types.xml (the server skips it).", row.name));
    }
    for (bi, b) in row.blocks.iter().enumerate() {
        if !b.preset.trim().is_empty() && !presets.contains_key(&(b.kind, b.preset.trim().to_ascii_lowercase())) {
            issues.push(format!("Block #{}: {} preset '{}' not found in cfgrandompresets.xml.", bi + 1, b.kind.tag(), b.preset));
        }
        if b.preset.trim().is_empty() && b.items.is_empty() {
            issues.push(format!("Block #{} ({}) has no preset and no items.", bi + 1, b.kind.tag()));
        }
        let (_, eff_items) = resolve_block(b, &presets);
        check_item_list(m, &row.name, b.kind, &eff_items, &ignored, &ce_types, classes, &mut issues);
    }
    issues
}

fn check_item_list(
    _m: &Mission,
    holder_name: &str,
    block_kind: BlockKind,
    items: &[SpwItem],
    ignored: &HashSet<String>,
    ce_types: &HashSet<String>,
    classes: Option<&ClassIndex>,
    issues: &mut Vec<String>,
) {
    let mut sum = 0.0f32;
    for it in items {
        if it.name.trim().is_empty() {
            issues.push(format!("{}: an item has an empty class name.", holder_name));
            continue;
        }
        if ignored.contains(&it.name.to_ascii_lowercase()) {
            issues.push(format!("{}: {} is listed in cfgignorelist.xml (dropped at spawn).", holder_name, it.name));
        }
        if !ce_types.is_empty() && !ce_types.contains(&it.name.to_ascii_lowercase()) {
            issues.push(format!("{}: {} is not in types.xml.", holder_name, it.name));
        }
        if let Some(idx) = classes {
            if !idx.is_known(&it.name) {
                issues.push(format!("{}: {} is not in game configs.", holder_name, it.name));
            } else if !idx.is_public(&it.name) {
                issues.push(format!("{}: {} has scope < 2 (not public).", holder_name, it.name));
            } else if block_kind == BlockKind::Attachments && !holder_name.is_empty() {
                if let Some(false) = idx.item_fits_holder(holder_name, &it.name) {
                    issues.push(format!("{} does not fit any attachment/magazine slot of {}.", it.name, holder_name));
                }
            }
        }
        sum += it.chance.unwrap_or(1.0);
        if !it.blocks.is_empty() {
            for sub in &it.blocks {
                check_item_list(_m, &it.name, sub.kind, &sub.items, ignored, ce_types, classes, issues);
            }
        }
    }
    if sum > 1.001 && items.len() > 1 {
        issues.push(format!("{}: item chances sum to {:.2} (> 1.0, later items never roll).", holder_name, sum));
    }
}

/// Extracts a block's inline items into a new preset in `preset_file` (`cfgrandompresets.xml`) and
/// replaces the block's inline items with `preset="<preset_name>"`.
pub fn extract_block_to_preset(
    m: &mut Mission,
    spw_file: &str,
    row_idx: usize,
    block_idx: usize,
    preset_file: &str,
    preset_name: &str,
) -> Vec<MissionEdit> {
    let Some(mut row) = m.xml(spw_file).and_then(|d| d.root.children.get(row_idx)).and_then(|n| match n {
        Node::Element(e) => Some(SpwRow::read(e)),
        _ => None,
    }) else {
        return Vec::new();
    };
    let Some(block) = row.blocks.get_mut(block_idx) else { return Vec::new() };
    let new_preset = SpwBlock {
        kind: block.kind,
        name: preset_name.trim().to_string(),
        preset: String::new(),
        chance: block.chance,
        items: std::mem::take(&mut block.items),
    };
    block.preset = preset_name.trim().to_string();
    let mut edits = Vec::new();
    m.ensure_xml(preset_file, "randompresets");
    if let Some(ed) = insert_child(m, preset_file, &[], None, new_preset.to_element(true)) {
        edits.push(ed);
    }
    if let Some(ed) = element_edit(m, spw_file, &[row_idx], |e| row.write(e)) {
        edits.push(ed);
    }
    edits
}

/// Inlines the referenced preset's items into `block_idx` and clears `preset="..."`.
pub fn inline_preset_in_block(m: &mut Mission, spw_file: &str, row_idx: usize, block_idx: usize) -> Vec<MissionEdit> {
    let presets = preset_map(m);
    let Some(mut row) = m.xml(spw_file).and_then(|d| d.root.children.get(row_idx)).and_then(|n| match n {
        Node::Element(e) => Some(SpwRow::read(e)),
        _ => None,
    }) else {
        return Vec::new();
    };
    let Some(block) = row.blocks.get_mut(block_idx) else { return Vec::new() };
    let key = (block.kind, block.preset.trim().to_ascii_lowercase());
    let Some((_, preset)) = presets.get(&key) else { return Vec::new() };
    let mut combined = preset.items.clone();
    combined.extend(std::mem::take(&mut block.items));
    block.items = combined;
    if block.chance.is_none() {
        block.chance = preset.chance;
    }
    block.preset.clear();
    element_edit(m, spw_file, &[row_idx], |e| row.write(e)).into_iter().collect()
}

/// Renames a preset in `randompresets` files and updates every `preset="..."` attribute of matching kind.
pub fn rename_preset_with_refs(m: &mut Mission, kind: BlockKind, old_name: &str, new_name: &str) -> Vec<MissionEdit> {
    let old_t = old_name.trim();
    let new_t = new_name.trim();
    if old_t.is_empty() || new_t.is_empty() || old_t == new_t {
        return Vec::new();
    }
    let mut edits = Vec::new();
    for f in m.ce_files("randompresets") {
        let hits: Vec<usize> = m.xml(&f).map(|d| {
            d.root.children.iter().enumerate().filter_map(|(i, n)| match n {
                Node::Element(e) if BlockKind::from_tag(&e.name) == Some(kind) && e.attr("name").is_some_and(|a| a.eq_ignore_ascii_case(old_t)) => Some(i),
                _ => None,
            }).collect()
        }).unwrap_or_default();
        for i in hits {
            if let Some(ed) = element_edit(m, &f, &[i], |e| e.set_attr("name", new_t.to_string())) {
                edits.push(ed);
            }
        }
    }
    for f in m.ce_files("spawnabletypes") {
        let hits: Vec<usize> = m.xml(&f).map(|d| {
            d.root.children.iter().enumerate().filter_map(|(i, n)| match n {
                Node::Element(e) if e.name == "type" => Some(i),
                _ => None,
            }).collect()
        }).unwrap_or_default();
        for i in hits {
            let changed = m.xml(&f).and_then(|d| d.root.children.get(i)).is_some_and(|n| {
                let Node::Element(e) = n else { return false };
                let r = SpwRow::read(e);
                r.blocks.iter().any(|b| b.kind == kind && b.preset.eq_ignore_ascii_case(old_t))
                    || r.blocks.iter().any(|b| has_nested_preset(&b.items, kind, old_t))
            });
            if changed {
                if let Some(ed) = element_edit(m, &f, &[i], |e| {
                    let mut r = SpwRow::read(e);
                    rename_preset_in_blocks(&mut r.blocks, kind, old_t, new_t);
                    r.write(e);
                }) {
                    edits.push(ed);
                }
            }
        }
    }
    edits
}

fn has_nested_preset(items: &[SpwItem], kind: BlockKind, name: &str) -> bool {
    items.iter().any(|it| {
        it.blocks.iter().any(|b| (b.kind == kind && b.preset.eq_ignore_ascii_case(name)) || has_nested_preset(&b.items, kind, name))
    })
}

fn rename_preset_in_blocks(blocks: &mut [SpwBlock], kind: BlockKind, old_name: &str, new_name: &str) {
    for b in blocks {
        if b.kind == kind && b.preset.eq_ignore_ascii_case(old_name) {
            b.preset = new_name.to_string();
        }
        for it in &mut b.items {
            rename_preset_in_blocks(&mut it.blocks, kind, old_name, new_name);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SpwBulkOp {
    ScaleChance(f32),
    ReplaceItem { old_name: String, new_name: String },
    RemoveItem(String),
    ClearDamage,
}

/// Applies `op` across `spawnabletypes` (or `randompresets` when `presets_mode` is true) rows in `file_scope`.
pub fn bulk_spawnables(m: &mut Mission, presets_mode: bool, file_scope: Option<&str>, op: &SpwBulkOp) -> Vec<MissionEdit> {
    let files = m.ce_files(if presets_mode { "randompresets" } else { "spawnabletypes" });
    let mut edits = Vec::new();
    for f in files {
        if file_scope.is_some_and(|s| s != f) {
            continue;
        }
        let Some(indices): Option<Vec<usize>> = m.xml(&f).map(|d| {
            d.root.children.iter().enumerate().filter_map(|(i, n)| match n {
                Node::Element(e) if (!presets_mode && e.name == "type") || (presets_mode && BlockKind::from_tag(&e.name).is_some()) => Some(i),
                _ => None,
            }).collect()
        }) else { continue };
        let mut changed = false;
        let before = m.file(&f).cloned();
        if let Some(d) = m.xml_mut(&f) {
            for i in indices {
                let Some(Node::Element(e)) = d.root.children.get_mut(i) else { continue };
                if presets_mode {
                    let Some(mut b) = SpwBlock::try_read(e) else { continue };
                    let before_b = b.clone();
                    apply_bulk_block(&mut b, op);
                    if b != before_b {
                        b.write(e, true);
                        changed = true;
                    }
                } else {
                    let mut r = SpwRow::read(e);
                    let before_r = r.clone();
                    if matches!(op, SpwBulkOp::ClearDamage) {
                        r.damage = None;
                    }
                    for b in &mut r.blocks {
                        apply_bulk_block(b, op);
                    }
                    if r != before_r {
                        r.write(e);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            m.touch(&f);
            if let Some(b) = before {
                edits.push(MissionEdit::File(f, Some(Box::new(b))));
            }
        }
    }
    edits
}

fn apply_bulk_block(b: &mut SpwBlock, op: &SpwBulkOp) {
    match op {
        SpwBulkOp::ScaleChance(factor) => {
            if let Some(c) = b.chance.as_mut() {
                if *c >= 0.0 {
                    *c = (*c * factor).clamp(0.0, 1.0);
                }
            }
            for it in &mut b.items {
                if let Some(c) = it.chance.as_mut() {
                    if *c >= 0.0 {
                        *c = (*c * factor).clamp(0.0, 1.0);
                    }
                }
                for sub in &mut it.blocks {
                    apply_bulk_block(sub, op);
                }
            }
        }
        SpwBulkOp::ReplaceItem { old_name, new_name } => {
            for it in &mut b.items {
                if it.name.eq_ignore_ascii_case(old_name) {
                    it.name = new_name.clone();
                }
                for sub in &mut it.blocks {
                    apply_bulk_block(sub, op);
                }
            }
        }
        SpwBulkOp::RemoveItem(name) => {
            b.items.retain(|it| !it.name.eq_ignore_ascii_case(name));
            for it in &mut b.items {
                for sub in &mut it.blocks {
                    apply_bulk_block(sub, op);
                }
            }
        }
        SpwBulkOp::ClearDamage => {
            for it in &mut b.items {
                it.damage = None;
                for sub in &mut it.blocks {
                    apply_bulk_block(sub, op);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::xml;
    use rand::{rngs::StdRng, SeedableRng};

    #[test]
    fn merge_odds_roll_and_preset_refactor_work() {
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 4.0));
        m.put("cfgrandompresets.xml", super::super::FileData::Xml(xml::parse(br#"<randompresets><cargo name="Snacks" chance="0.5"><item name="Apple" chance="0.4"/><item name="Pear" chance="0.6"/></cargo></randompresets>"#).unwrap()));
        m.put("cfgspawnabletypes.xml", super::super::FileData::Xml(xml::parse(br#"<spawnabletypes><type name="Bag"><cargo preset="Snacks"/></type></spawnabletypes>"#).unwrap()));

        let merged = merge_spawnable_type(&m, "Bag").unwrap();
        let presets = preset_map(&m);
        let (chance, items) = resolve_block(&merged.blocks[0], &presets);
        assert!((chance - 0.5).abs() < 1e-5);
        let odds = item_odds(&items, chance);
        assert!((odds[0] - 0.2).abs() < 1e-5);
        assert!((odds[1] - 0.3).abs() < 1e-5);

        let mut rng = StdRng::seed_from_u64(42);
        let rolled = roll_preview(&m, &merged, &mut rng);
        assert!(rolled.len() <= 1);

        rename_preset_with_refs(&mut m, BlockKind::Cargo, "Snacks", "Fruit");
        let after = merge_spawnable_type(&m, "Bag").unwrap();
        assert_eq!(after.blocks[0].preset, "Fruit");

        inline_preset_in_block(&mut m, "cfgspawnabletypes.xml", 0, 0);
        let inlined = merge_spawnable_type(&m, "Bag").unwrap();
        assert!(inlined.blocks[0].preset.is_empty());
        assert_eq!(inlined.blocks[0].items.len(), 2);

        extract_block_to_preset(&mut m, "cfgspawnabletypes.xml", 0, 0, "cfgrandompresets.xml", "Fruit2");
        let extracted = merge_spawnable_type(&m, "Bag").unwrap();
        assert_eq!(extracted.blocks[0].preset, "Fruit2");
        assert!(extracted.blocks[0].items.is_empty());

        // Merging a second file with only <unique/> must not clear <hoarder/> from the first.
        m.put("cfgspawnabletypes.xml", super::super::FileData::Xml(xml::parse(br#"<spawnabletypes><type name="Crate"><hoarder/></type></spawnabletypes>"#).unwrap()));
        crate::mission::ce::add_ce_file(&mut m, "custom", "spw_override.xml", "spawnabletypes", "spawnabletypes");
        m.put("custom/spw_override.xml", super::super::FileData::Xml(xml::parse(br#"<spawnabletypes><type name="Crate"><unique/></type></spawnabletypes>"#).unwrap()));
        let crate_merged = merge_spawnable_type(&m, "Crate").unwrap();
        assert!(crate_merged.hoarder && crate_merged.unique);
    }
}
