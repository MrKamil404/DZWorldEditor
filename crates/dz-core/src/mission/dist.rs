//! DayZ 1.30 loot distribution analysis.
//!
//! Computes every place on the map where a given `<type>` from `types.xml` can spawn:
//! 1. **Buildings** (`mapgroupproto.xml` + `mapgrouppos.xml` + `areaflags.map`, skipped when `deloot="1"`)
//! 2. **Event objects** (`events.xml` + `cfgeventspawns.xml` + `cfgeventgroups.xml` with `lootmax > 0` and `deloot` match)
//! 3. **Event children** (active non-infected events that spawn the type directly as `<child>` or inside an event group)
//! 4. **Infected** (active `Infected*` events whose `<child>` is the type or a parent container in `cfgspawnabletypes`, mapped to `env/` territory circles)
//! 5. **Clusters** (`mapclusterproto.xml` + `mapgroupcluster*.xml` matching active event children)
//! 6. **Dispatch** (`<dispatch><proxy>` entries in `mapgroupproto.xml` across buildings and event objects)
//! 7. **Containers** (parent items in `cfgspawnabletypes.xml` / `cfgrandompresets.xml` that carry the type in cargo/attachments)

use super::ce::{self, EffectiveType};
use super::spawnables::{self, BlockKind, SpwBlock};
use super::xml::Element;
use super::{FileData, FlagLayer, Mission};
use std::collections::{HashMap, HashSet};

pub const CELL_SIZE: f32 = 100.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DistLayer {
    Buildings = 0,
    EventObjects = 1,
    EventChild = 2,
    Infected = 3,
    Clusters = 4,
    Dispatch = 5,
    Containers = 6,
}

impl DistLayer {
    pub const ALL: [DistLayer; 7] = [
        DistLayer::Buildings,
        DistLayer::EventObjects,
        DistLayer::EventChild,
        DistLayer::Infected,
        DistLayer::Clusters,
        DistLayer::Dispatch,
        DistLayer::Containers,
    ];
    pub const MAP_LAYERS: [DistLayer; 6] = [
        DistLayer::Buildings,
        DistLayer::EventObjects,
        DistLayer::EventChild,
        DistLayer::Infected,
        DistLayer::Clusters,
        DistLayer::Dispatch,
    ];
    pub fn label(self) -> &'static str {
        match self {
            DistLayer::Buildings => "Buildings",
            DistLayer::EventObjects => "Event objects",
            DistLayer::EventChild => "Event children",
            DistLayer::Infected => "Infected",
            DistLayer::Clusters => "Clusters",
            DistLayer::Dispatch => "Dispatch",
            DistLayer::Containers => "Containers",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DistPoint {
    pub layer: DistLayer,
    pub x: f32,
    pub z: f32,
    pub tier_mask: u32,
    pub points: u32,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DistZone {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DistCell {
    pub col: u32,
    pub row: u32,
    pub count: u32,
    pub points: u32,
    pub tier_mask: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DistBreakdownRow {
    pub layer: DistLayer,
    pub label: String,
    pub detail: String,
    pub count: u32,
    pub points: u32,
    pub tier_mask: u32,
    pub x: f32,
    pub z: f32,
}

#[derive(Clone, Debug, Default)]
pub struct DistReport {
    pub type_name: String,
    pub found: bool,
    pub nominal: Option<i64>,
    pub nominal_zero: bool,
    pub deloot: bool,
    pub ignored: bool,
    pub areaflags_ok: bool,
    pub world_size: f32,
    pub cell_size: f32,
    pub grid_cols: u32,
    pub value_names: Vec<String>,
    pub player_events: Vec<String>,
    pub layer_counts: [u32; 7],
    pub layer_cells: [u32; 7],
    pub points: Vec<DistPoint>,
    pub zones: Vec<DistZone>,
    pub cells: Vec<DistCell>,
    pub rows: Vec<DistBreakdownRow>,
}

impl DistReport {
    /// Builds a radially smoothed 0..=255 heatmap grid at 25×25 m resolution (row 0 on the south
    /// edge) using Gaussian splatting around each point so single spawns render as smooth circles
    /// rather than squares or diamonds.
    pub fn heatmap_u8(&self, layers: &[bool; 7], tier_mask: u32) -> (usize, usize, Vec<u8>) {
        const HEAT_CELL_M: f32 = 25.0;
        const RADIUS_M: f32 = 75.0;
        const SIGMA_M: f32 = 30.0;
        let n = ((self.world_size / HEAT_CELL_M).ceil() as usize).max(1);
        let mut acc = vec![0.0_f32; n * n];
        let inv_2s2 = 1.0 / (2.0 * SIGMA_M * SIGMA_M);
        let r2 = RADIUS_M * RADIUS_M;
        let reach = (RADIUS_M / HEAT_CELL_M).ceil() as isize;
        let mut any = false;

        for pt in &self.points {
            if !layers[pt.layer as usize] {
                continue;
            }
            if tier_mask != 0 && pt.tier_mask != 0 && (pt.tier_mask & tier_mask) == 0 {
                continue;
            }
            any = true;
            let cx = (pt.x.max(0.0) / HEAT_CELL_M).floor() as isize;
            let cz = (pt.z.max(0.0) / HEAT_CELL_M).floor() as isize;
            let weight = (pt.points.max(1) as f32).sqrt();
            for dz in -reach..=reach {
                let rz = cz + dz;
                if rz < 0 || (rz as usize) >= n {
                    continue;
                }
                let py = (rz as f32 + 0.5) * HEAT_CELL_M - pt.z;
                for dx in -reach..=reach {
                    let rx = cx + dx;
                    if rx < 0 || (rx as usize) >= n {
                        continue;
                    }
                    let px = (rx as f32 + 0.5) * HEAT_CELL_M - pt.x;
                    let d2 = px * px + py * py;
                    if d2 <= r2 {
                        acc[rz as usize * n + rx as usize] += weight * (-d2 * inv_2s2).exp();
                    }
                }
            }
        }

        if !any {
            return (n, n, vec![0u8; n * n]);
        }
        let max_v = acc.iter().copied().fold(0.0_f32, f32::max).max(1e-4);
        let out = acc
            .into_iter()
            .map(|v| {
                let norm = (v / max_v).clamp(0.0, 1.0);
                if norm < 0.03 {
                    0
                } else {
                    (norm.powf(0.65) * 255.0).round() as u8
                }
            })
            .collect();
        (n, n, out)
    }
}

struct LimitsIndex {
    cats: HashMap<String, usize>,
    tags: HashMap<String, usize>,
    usages: HashMap<String, usize>,
    values: HashMap<String, usize>,
    user_usage: HashMap<String, u64>,
    user_value: HashMap<String, u64>,
    value_names: Vec<String>,
}

impl LimitsIndex {
    fn from_mission(m: &Mission) -> Self {
        let mut idx = Self {
            cats: HashMap::new(),
            tags: HashMap::new(),
            usages: HashMap::new(),
            values: HashMap::new(),
            user_usage: HashMap::new(),
            user_value: HashMap::new(),
            value_names: m.limits("valueflags"),
        };
        for (i, n) in m.limits("categories").into_iter().enumerate() {
            idx.cats.insert(n.to_ascii_lowercase(), i);
        }
        for (i, n) in m.limits("tags").into_iter().enumerate() {
            idx.tags.insert(n.to_ascii_lowercase(), i);
        }
        for (i, n) in m.limits("usageflags").into_iter().enumerate() {
            idx.usages.insert(n.to_ascii_lowercase(), i);
        }
        for (i, n) in idx.value_names.iter().enumerate() {
            idx.values.insert(n.to_ascii_lowercase(), i);
        }
        for (g, members) in m.user_limits("usageflags") {
            idx.user_usage.insert(g.to_ascii_lowercase(), mask_of(&idx.usages, &members));
        }
        for (g, members) in m.user_limits("valueflags") {
            idx.user_value.insert(g.to_ascii_lowercase(), mask_of(&idx.values, &members));
        }
        idx
    }

    fn effective_usage(&self, plain: &[String], groups: &[String]) -> u64 {
        let mut mask = mask_of(&self.usages, plain);
        for g in groups {
            if let Some(&m) = self.user_usage.get(&g.to_ascii_lowercase()) {
                mask |= m;
            }
        }
        mask
    }

    fn effective_value(&self, plain: &[String], groups: &[String]) -> u64 {
        let mut mask = mask_of(&self.values, plain);
        for g in groups {
            if let Some(&m) = self.user_value.get(&g.to_ascii_lowercase()) {
                mask |= m;
            }
        }
        mask
    }
}

fn mask_of(table: &HashMap<String, usize>, names: &[String]) -> u64 {
    let mut mask = 0u64;
    for n in names {
        if let Some(&i) = table.get(&n.to_ascii_lowercase()) {
            if i < 64 {
                mask |= 1u64 << i;
            }
        }
    }
    mask
}

struct ProtoCompiled {
    name: String,
    usage_mask: u64,
    has_value: bool,
    value_mask: u64,
    accepting_points: u32,
    has_dispatch_target: bool,
}

fn parse_pos_xz(e: &Element) -> Option<(f32, f32)> {
    if let Some(p) = e.attr("pos") {
        let mut it = p.split_whitespace().filter_map(|s| s.parse::<f32>().ok());
        let x = it.next()?;
        let _y = it.next()?;
        let z = it.next()?;
        return Some((x, z));
    }
    Some((e.attr_f32("x")?, e.attr_f32("z")?))
}

/// Computes the full loot distribution report for `type_name`.
pub fn compute_distribution(m: &Mission, type_name: &str, world_size: f32) -> DistReport {
    let want_key = type_name.trim().to_ascii_lowercase();
    let lim = LimitsIndex::from_mission(m);
    let eff: Option<EffectiveType> = ce::effective_types(m).into_iter().find(|e| e.row.name.to_ascii_lowercase() == want_key);
    let areaflags = m.areaflags();
    let world_size = areaflags.map(|a| a.world_width.max(a.world_height) as f32).unwrap_or(world_size).max(1.0);
    let grid_cols = ((world_size / CELL_SIZE).ceil() as u32).max(1);

    let rep = DistReport {
        type_name: eff.as_ref().map(|e| e.row.name.clone()).unwrap_or_else(|| type_name.trim().to_string()),
        found: eff.is_some(),
        nominal: eff.as_ref().and_then(|e| e.row.nominal),
        nominal_zero: eff.as_ref().is_some_and(|e| e.row.nominal.unwrap_or(0) <= 0),
        deloot: eff.as_ref().is_some_and(|e| e.row.flags[5].unwrap_or(false)),
        ignored: spawnables::ignored_names(m).contains(&want_key),
        areaflags_ok: areaflags.is_some(),
        world_size,
        cell_size: CELL_SIZE,
        grid_cols,
        value_names: lim.value_names.clone(),
        ..Default::default()
    };

    if want_key.is_empty() {
        return rep;
    }

    let (t_cat, t_tag, t_usage, t_value) = match &eff {
        Some(e) => {
            let cat = e.row.category.first().and_then(|c| lim.cats.get(&c.to_ascii_lowercase()).copied());
            let tag = mask_of(&lim.tags, &e.row.tag);
            let usage = lim.effective_usage(&e.row.usage, &e.row.usage_user);
            let value = lim.effective_value(&e.row.value, &e.row.value_user);
            (cat, tag, usage, value)
        }
        None => (None, 0, 0, 0),
    };

    // Compile mapgroupproto.xml groups against T's category/tags/dispatch.
    let mut protos: HashMap<String, ProtoCompiled> = HashMap::new();
    if let Some(d) = m.xml("mapgroupproto.xml") {
        for g in d.root.children_named("group") {
            let gname = g.attr("name").unwrap_or("").to_string();
            if gname.is_empty() {
                continue;
            }
            let usages: Vec<String> = g.children_named("usage").filter_map(|u| u.attr("name").map(str::to_string)).collect();
            let values: Vec<String> = g.children_named("value").filter_map(|v| v.attr("name").map(str::to_string)).collect();
            let mut accepting_points = 0u32;
            if eff.is_some() {
                for c in g.children_named("container") {
                    let c_cats: Vec<String> = c.children_named("category").filter_map(|x| x.attr("name").map(str::to_string)).collect();
                    let c_tags: Vec<String> = c.children_named("tag").filter_map(|x| x.attr("name").map(str::to_string)).collect();
                    let cat_ok = match t_cat {
                        Some(ci) => ci < 64 && (mask_of(&lim.cats, &c_cats) & (1u64 << ci)) != 0,
                        None => true,
                    };
                    let c_tag_mask = mask_of(&lim.tags, &c_tags);
                    let tag_ok = t_tag == 0 || (t_tag & c_tag_mask) != 0;
                    if cat_ok && tag_ok {
                        accepting_points += c.children_named("point").count() as u32;
                    }
                }
            }
            let has_dispatch_target = g.child("dispatch").is_some_and(|disp| {
                disp.children_named("proxy").any(|p| p.attr("type").is_some_and(|t| t.eq_ignore_ascii_case(&want_key)))
            });
            protos.insert(
                gname.to_ascii_lowercase(),
                ProtoCompiled {
                    name: gname,
                    usage_mask: mask_of(&lim.usages, &usages),
                    has_value: !values.is_empty(),
                    value_mask: mask_of(&lim.values, &values),
                    accepting_points,
                    has_dispatch_target,
                },
            );
        }
    }

    let pass_uv = |proto: &ProtoCompiled, x: f32, z: f32| -> Option<u32> {
        let (map_u, map_v) = match areaflags {
            Some(af) => af.cell_at(x, z).map(|(cx, cy)| (af.get(FlagLayer::Usage, cx, cy) as u64, af.get(FlagLayer::Value, cx, cy) as u64)).unwrap_or((0, 0)),
            None => (0, 255),
        };
        let u = proto.usage_mask | map_u;
        if t_usage != 0 && (t_usage & u) == 0 {
            return None;
        }
        let v = if proto.has_value { proto.value_mask } else { map_v };
        if t_value != 0 && (t_value & v) == 0 {
            return None;
        }
        Some((v & 0xFF) as u32)
    };

    struct DistAcc {
        rep: DistReport,
        row_map: HashMap<(DistLayer, String), usize>,
        cell_map: HashMap<(u32, u32), DistCell>,
        layer_cells_set: [HashSet<(u32, u32)>; 7],
    }

    impl DistAcc {
        fn cell_of(&self, x: f32, z: f32) -> (u32, u32) {
            let col = ((x.max(0.0) / CELL_SIZE).floor() as u32).min(self.rep.grid_cols - 1);
            let row = ((z.max(0.0) / CELL_SIZE).floor() as u32).min(self.rep.grid_cols - 1);
            (col, row)
        }
        fn add_record(&mut self, layer: DistLayer, key: &str, label: &str, detail: &str, x: f32, z: f32, tier_mask: u32, pts: u32) {
            let li = layer as usize;
            self.rep.layer_counts[li] += 1;
            let (col, row) = self.cell_of(x, z);
            self.layer_cells_set[li].insert((col, row));
            let c = self.cell_map.entry((col, row)).or_insert(DistCell { col, row, count: 0, points: 0, tier_mask: 0 });
            c.count += 1;
            c.points += pts;
            c.tier_mask |= tier_mask;
            self.rep.points.push(DistPoint { layer, x, z, tier_mask, points: pts, label: label.to_string() });
            let rk = (layer, key.to_ascii_lowercase());
            let ri = *self.row_map.entry(rk).or_insert_with(|| {
                let idx = self.rep.rows.len();
                self.rep.rows.push(DistBreakdownRow {
                    layer,
                    label: label.to_string(),
                    detail: detail.to_string(),
                    count: 0,
                    points: 0,
                    tier_mask: 0,
                    x,
                    z,
                });
                idx
            });
            self.rep.rows[ri].count += 1;
            self.rep.rows[ri].points += pts;
            self.rep.rows[ri].tier_mask |= tier_mask;
        }
    }

    let deloot_flag = rep.deloot;
    let mut acc = DistAcc {
        rep,
        row_map: HashMap::new(),
        cell_map: HashMap::new(),
        layer_cells_set: Default::default(),
    };

    // 1. Buildings + 6. Dispatch (part 1: mapgrouppos.xml)
    if let Some(pos_doc) = m.xml("mapgrouppos.xml") {
        for g in pos_doc.root.children_named("group") {
            let gname = g.attr("name").unwrap_or("");
            let Some(proto) = protos.get(&gname.to_ascii_lowercase()) else { continue };
            let Some((x, z)) = parse_pos_xz(g) else { continue };
            if eff.is_some() && !deloot_flag && proto.accepting_points > 0 {
                if let Some(tier) = pass_uv(proto, x, z) {
                    let detail = format!("{} pts", proto.accepting_points);
                    acc.add_record(DistLayer::Buildings, &proto.name, &proto.name, &detail, x, z, tier, proto.accepting_points);
                }
            }
            if proto.has_dispatch_target {
                acc.add_record(DistLayer::Dispatch, &proto.name, &proto.name, "dispatch", x, z, 0, 0);
            }
        }
    }

    // Event groups lookup: lower_name -> children.
    struct DistGroupChild {
        kind: String,
        x: f32,
        z: f32,
        lootmax: i64,
        deloot: i64,
    }
    let mut event_groups: HashMap<String, Vec<DistGroupChild>> = HashMap::new();
    if let Some(gd) = m.xml("cfgeventgroups.xml") {
        for g in gd.root.children_named("group") {
            let Some(gn) = g.attr("name") else { continue };
            let kids = g.children_named("child").map(|c| DistGroupChild {
                kind: c.attr("type").unwrap_or("").to_string(),
                x: c.attr_f32("x").unwrap_or(0.0),
                z: c.attr_f32("z").unwrap_or(0.0),
                lootmax: c.attr_i64("lootmax").unwrap_or(0),
                deloot: c.attr_i64("deloot").unwrap_or(-1),
            }).collect();
            event_groups.insert(gn.to_ascii_lowercase(), kids);
        }
    }

    // Event spawns lookup: lower_event -> Vec<(x, z, Option<group>)>.
    let mut event_spawns: HashMap<String, Vec<(f32, f32, Option<String>)>> = HashMap::new();
    for sf in m.ce_files("eventspawns") {
        let Some(sd) = m.xml(&sf) else { continue };
        for ev in sd.root.children_named("event") {
            let Some(en) = ev.attr("name") else { continue };
            let entry = event_spawns.entry(en.to_ascii_lowercase()).or_default();
            for p in ev.children_named("pos") {
                if let Some((x, z)) = parse_pos_xz(p) {
                    entry.push((x, z, p.attr("group").map(str::to_string)));
                }
            }
        }
    }

    // 7. Containers (cfgspawnabletypes.xml + cfgrandompresets.xml)
    let presets = spawnables::preset_map(m);
    let mut parent_items: HashSet<String> = HashSet::new();
    for (_, _, row) in spawnables::all_spawnable_rows(m) {
        let mut matches = 0u32;
        let mut parts = Vec::new();
        for b in &row.blocks {
            let (bc, items) = spawnables::resolve_block(b, &presets);
            for it in &items {
                if it.name.eq_ignore_ascii_case(&want_key) {
                    matches += 1;
                    parent_items.insert(row.name.to_ascii_lowercase());
                    if parts.len() < 3 {
                        let ic = it.chance.unwrap_or(1.0);
                        let tag = if b.preset.is_empty() { b.kind.tag().to_string() } else { format!("{} {}", b.kind.tag(), b.preset) };
                        parts.push(format!("{tag} {:.2}×{:.2}", bc, ic));
                    }
                }
            }
        }
        if matches > 0 {
            let li = DistLayer::Containers as usize;
            acc.rep.layer_counts[li] += 1;
            acc.rep.rows.push(DistBreakdownRow {
                layer: DistLayer::Containers,
                label: row.name,
                detail: parts.join("; "),
                count: matches,
                points: 0,
                tier_mask: 0,
                x: 0.0,
                z: 0.0,
            });
        }
    }

    // 2. EventObjects + 3. EventChild + 4. Infected + 5. Clusters + 6. Dispatch (part 2)
    let active_events = ce::effective_events(m);
    let mut infected_events: HashMap<String, String> = HashMap::new();
    let mut cluster_des: HashSet<String> = HashSet::new();

    for (_, ev) in &active_events {
        let ev_low = ev.name.to_ascii_lowercase();
        let is_infected = ev_low.starts_with("infected");
        let spawns = event_spawns.get(&ev_low);

        // EventChild (direct child on non-infected event)
        if !is_infected && ev.children.iter().any(|c| c.kind.eq_ignore_ascii_case(&want_key)) {
            let pos_mode = ev.position.as_deref().unwrap_or("fixed");
            if pos_mode == "fixed" {
                if let Some(sp) = spawns {
                    for &(x, z, _) in sp {
                        acc.add_record(DistLayer::EventChild, &ev.name, &ev.name, "child", x, z, 0, 0);
                    }
                }
            } else if pos_mode == "player" || pos_mode == "uniform" {
                acc.rep.player_events.push(ev.name.clone());
            }
            cluster_des.insert(ev_low.clone());
        }

        // Infected events
        if is_infected {
            let hit = ev.children.iter().any(|c| c.kind.eq_ignore_ascii_case(&want_key) || parent_items.contains(&c.kind.to_ascii_lowercase()));
            if hit {
                infected_events.insert(ev_low.clone(), ev.name.clone());
            }
        }

        // EventObjects, grouped EventChild, Dispatch on events
        if let Some(sp) = spawns {
            for (px, pz, grp_opt) in sp {
                if let Some(gn) = grp_opt {
                    if let Some(kids) = event_groups.get(&gn.to_ascii_lowercase()) {
                        for k in kids {
                            if !is_infected && k.kind.eq_ignore_ascii_case(&want_key) {
                                acc.add_record(DistLayer::EventChild, &ev.name, &ev.name, gn, px + k.x, pz + k.z, 0, 0);
                            }
                            if let Some(proto) = protos.get(&k.kind.to_ascii_lowercase()) {
                                if eff.is_some() && k.lootmax > 0 && (!deloot_flag || k.deloot != 0) && proto.accepting_points > 0 {
                                    if let Some(tier) = pass_uv(proto, px + k.x, pz + k.z) {
                                        let key = format!("{} / {}", ev.name, k.kind);
                                        let detail = format!("{} pts", proto.accepting_points);
                                        acc.add_record(DistLayer::EventObjects, &key, &key, &detail, px + k.x, pz + k.z, tier, proto.accepting_points);
                                    }
                                }
                                if proto.has_dispatch_target {
                                    acc.add_record(DistLayer::Dispatch, &proto.name, &proto.name, &ev.name, px + k.x, pz + k.z, 0, 0);
                                }
                            }
                        }
                    }
                } else {
                    for c in &ev.children {
                        if let Some(proto) = protos.get(&c.kind.to_ascii_lowercase()) {
                            if eff.is_some() && c.lootmax > 0 && (!deloot_flag || c.deloot.unwrap_or(-1) != 0) && proto.accepting_points > 0 {
                                if let Some(tier) = pass_uv(proto, *px, *pz) {
                                    let key = format!("{} / {}", ev.name, c.kind);
                                    let detail = format!("{} pts", proto.accepting_points);
                                    acc.add_record(DistLayer::EventObjects, &key, &key, &detail, *px, *pz, tier, proto.accepting_points);
                                }
                            }
                            if proto.has_dispatch_target {
                                acc.add_record(DistLayer::Dispatch, &proto.name, &proto.name, &ev.name, *px, *pz, 0, 0);
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Infected territory circles
    if !infected_events.is_empty() {
        for tf in m.territory_files() {
            let Some(td) = m.xml(&tf) else { continue };
            for t in td.root.children_named("territory") {
                for z in t.children_named("zone") {
                    let zname = z.attr("name").unwrap_or("");
                    let Some(ev_name) = infected_events.get(&zname.to_ascii_lowercase()) else { continue };
                    let (Some(zx), Some(zz)) = (z.attr_f32("x"), z.attr_f32("z")) else { continue };
                    let zr = z.attr_f32("r").unwrap_or(50.0);
                    acc.rep.zones.push(DistZone { x: zx, z: zz, radius: zr, label: ev_name.clone() });
                    let li = DistLayer::Infected as usize;
                    acc.rep.layer_counts[li] += 1;
                    let rk = (DistLayer::Infected, ev_name.to_ascii_lowercase());
                    let ri = *acc.row_map.entry(rk).or_insert_with(|| {
                        let idx = acc.rep.rows.len();
                        acc.rep.rows.push(DistBreakdownRow {
                            layer: DistLayer::Infected,
                            label: ev_name.clone(),
                            detail: format!("r={zr:.0} m"),
                            count: 0,
                            points: 0,
                            tier_mask: 0,
                            x: zx,
                            z: zz,
                        });
                        idx
                    });
                    acc.rep.rows[ri].count += 1;
                }
            }
        }
    }

    // 5. Clusters (mapclusterproto.xml + mapgroupcluster*.xml)
    if !cluster_des.is_empty() {
        let mut cluster_to_de: HashMap<String, String> = HashMap::new();
        if let Some(cp) = m.xml("mapclusterproto.xml") {
            for cl in cp.root.children_named("cluster") {
                let Some(cname) = cl.attr("name") else { continue };
                if let Some(de) = cl.child("de").and_then(|d| d.attr("name")) {
                    if cluster_des.contains(&de.to_ascii_lowercase()) {
                        cluster_to_de.entry(cname.to_ascii_lowercase()).or_insert_with(|| de.to_string());
                    }
                }
            }
        }
        if !cluster_to_de.is_empty() {
            for (k, mf) in &m.files {
                let kl = k.to_ascii_lowercase();
                if !kl.starts_with("mapgroupcluster") || !kl.ends_with(".xml") {
                    continue;
                }
                let scan_doc = |d: &super::xml::XmlDoc, add: &mut dyn FnMut(&str, &str, f32, f32)| {
                    for g in d.root.children_named("group") {
                        let Some(gn) = g.attr("name") else { continue };
                        if let Some(de) = cluster_to_de.get(&gn.to_ascii_lowercase()) {
                            if let Some((x, z)) = parse_pos_xz(g) {
                                add(gn, de, x, z);
                            }
                        }
                    }
                };
                let mut handle = |gn: &str, de: &str, x: f32, z: f32| {
                    acc.add_record(DistLayer::Clusters, gn, gn, de, x, z, 0, 0);
                };
                match &mf.data {
                    FileData::Xml(d) => scan_doc(d, &mut handle),
                    FileData::Disk => {
                        if let Some(origin) = &mf.origin {
                            if let Ok(text) = std::fs::read_to_string(origin) {
                                scan_cluster_lines(&text, &cluster_to_de, &mut handle);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let mut rep = acc.rep;
    for (i, set) in acc.layer_cells_set.iter().enumerate() {
        rep.layer_cells[i] = set.len() as u32;
    }
    rep.cells = acc.cell_map.into_values().collect();
    rep.cells.sort_by(|a, b| a.row.cmp(&b.row).then(a.col.cmp(&b.col)));
    rep.rows.sort_by(|a, b| (a.layer as u8).cmp(&(b.layer as u8)).then(b.count.cmp(&a.count)).then(a.label.cmp(&b.label)));
    rep
}

/// Fast line scanner for huge `mapgroupcluster*.xml` files kept lazily on disk.
fn scan_cluster_lines(text: &str, cluster_to_de: &HashMap<String, String>, mut on_hit: impl FnMut(&str, &str, f32, f32)) {
    for line in text.lines() {
        let Some(name_start) = line.find("name=\"") else { continue };
        let rest = &line[name_start + 6..];
        let Some(name_end) = rest.find('"') else { continue };
        let gname = &rest[..name_end];
        let Some(de) = cluster_to_de.get(&gname.to_ascii_lowercase()) else { continue };
        let Some(pos_start) = line.find("pos=\"") else { continue };
        let pos_rest = &line[pos_start + 5..];
        let Some(pos_end) = pos_rest.find('"') else { continue };
        let mut it = pos_rest[..pos_end].split_whitespace().filter_map(|s| s.parse::<f32>().ok());
        if let (Some(x), Some(_y), Some(z)) = (it.next(), it.next(), it.next()) {
            on_hit(gname, de, x, z);
        }
    }
}

/// Computes the set of lower-case `<type>` names that have at least one plausible placement
/// (building container in `mapgroupproto.xml`, event `<child>`, `<dispatch>`, or parent in
/// `cfgspawnabletypes`/`cfgrandompresets`), used by `validate::check` to flag `NO_PLACEMENT`.
pub fn placed_type_set(m: &Mission) -> HashSet<String> {
    let lim = LimitsIndex::from_mission(m);
    let mut proto_cats: u64 = 0;
    let mut proto_all_cats = false;
    let mut proto_tags: u64 = 0;
    let mut proto_has_untagged = false;
    let mut out = HashSet::new();

    if let Some(d) = m.xml("mapgroupproto.xml") {
        for g in d.root.children_named("group") {
            for c in g.children_named("container") {
                if c.children_named("point").next().is_none() {
                    continue;
                }
                let cats: Vec<String> = c.children_named("category").filter_map(|x| x.attr("name").map(str::to_string)).collect();
                if cats.is_empty() {
                    proto_all_cats = true;
                } else {
                    proto_cats |= mask_of(&lim.cats, &cats);
                }
                let tags: Vec<String> = c.children_named("tag").filter_map(|x| x.attr("name").map(str::to_string)).collect();
                if tags.is_empty() {
                    proto_has_untagged = true;
                } else {
                    proto_tags |= mask_of(&lim.tags, &tags);
                }
            }
            if let Some(disp) = g.child("dispatch") {
                for p in disp.children_named("proxy") {
                    if let Some(t) = p.attr("type") {
                        out.insert(t.to_ascii_lowercase());
                    }
                }
            }
        }
    }

    for (_, ev) in ce::effective_events(m) {
        for c in ev.children {
            if !c.kind.is_empty() {
                out.insert(c.kind.to_ascii_lowercase());
            }
        }
    }
    if let Some(gd) = m.xml("cfgeventgroups.xml") {
        for g in gd.root.children_named("group") {
            for c in g.children_named("child") {
                if let Some(t) = c.attr("type") {
                    out.insert(t.to_ascii_lowercase());
                }
            }
        }
    }
    let presets = spawnables::preset_map(m);
    for (_, _, row) in spawnables::all_spawnable_rows(m) {
        for b in &row.blocks {
            let (_, items) = spawnables::resolve_block(b, &presets);
            collect_spw_item_names(&items, &mut out);
        }
    }
    for (_, (_, b)) in &presets {
        collect_spw_item_names(&b.items, &mut out);
    }

    for eff in ce::effective_types(m) {
        let key = eff.row.name.to_ascii_lowercase();
        if out.contains(&key) {
            continue;
        }
        let cat_ok = if eff.row.category.is_empty() {
            true
        } else if proto_all_cats {
            true
        } else {
            (mask_of(&lim.cats, &eff.row.category) & proto_cats) != 0
        };
        let tag_ok = if eff.row.tag.is_empty() || proto_has_untagged {
            true
        } else {
            (mask_of(&lim.tags, &eff.row.tag) & proto_tags) != 0
        };
        if cat_ok && tag_ok && (proto_cats != 0 || proto_all_cats) {
            out.insert(key);
        }
    }
    let _ = SpwBlock::default;
    let _ = BlockKind::Cargo;
    out
}

fn collect_spw_item_names(items: &[spawnables::SpwItem], out: &mut HashSet<String>) {
    for it in items {
        if !it.name.is_empty() {
            out.insert(it.name.to_ascii_lowercase());
        }
        for sub in &it.blocks {
            collect_spw_item_names(&sub.items, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::xml;

    #[test]
    fn distribution_matches_buildings_events_and_containers() {
        let mut m = crate::mission::templates::new_mission(&crate::world::WorldMeta::new("T", 256, 4.0));
        m.put("db/types.xml", FileData::Xml(xml::parse(br#"<types>
            <type name="AKM"><nominal>4</nominal><category name="weapons"/><usage name="Military"/><value name="Tier3"/></type>
            <type name="Mag_AKM_30Rnd"><nominal>10</nominal><category name="weapons"/><usage name="Military"/><value name="Tier3"/></type>
        </types>"#).unwrap()));
        m.put("mapgroupproto.xml", FileData::Xml(xml::parse(br#"<prototype>
            <group name="Land_Barracks">
                <usage name="Military"/>
                <container name="lootFloor"><category name="weapons"/><point pos="0 0 0" range="0.5" height="1"/></container>
            </group>
        </prototype>"#).unwrap()));
        m.put("mapgrouppos.xml", FileData::Xml(xml::parse(br#"<map><group name="Land_Barracks" pos="500 10 500" rpy="0 0 0" a="90"/></map>"#).unwrap()));
        m.put("cfgspawnabletypes.xml", FileData::Xml(xml::parse(br#"<spawnabletypes><type name="AKM"><attachments><item name="Mag_AKM_30Rnd" chance="0.5"/></attachments></type></spawnabletypes>"#).unwrap()));
        if let Some(af) = m.areaflags_mut() {
            if let Some((cx, cy)) = af.cell_at(500.0, 500.0) {
                af.set(FlagLayer::Value, cx, cy, 1 << 2); // Tier3
            }
        }
        let rep = compute_distribution(&m, "Mag_AKM_30Rnd", 1024.0);
        assert!(rep.found);
        assert_eq!(rep.layer_counts[DistLayer::Buildings as usize], 1);
        assert_eq!(rep.layer_counts[DistLayer::Containers as usize], 1);
        assert_eq!(rep.cells.len(), 1);
        let (cols, rows, heat) = rep.heatmap_u8(&[true; 7], 0);
        assert_eq!(heat.len(), cols * rows);
        assert!(heat.iter().any(|&v| v > 0));
        let (_, _, filtered_empty) = rep.heatmap_u8(&[false; 7], 0);
        assert!(filtered_empty.iter().all(|&v| v == 0));
    }
}
