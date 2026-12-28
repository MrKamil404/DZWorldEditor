//! Phase 3 MCP tools: DayZ Server Mission & Central Economy (CE) inspection, validation,
//! batch `types.xml` editing, `events.xml`, `cfgspawnabletypes.xml`, and loot heatmaps.
use crate::protocol::{CallToolResult, ToolAnnotations, ToolDef};
use crate::tools::{CoreDirty, CoreToolOutcome};
use dz_core::edit::Change;
use dz_core::mission::ce::{self, TypeRow, TYPE_FLAGS};
use dz_core::mission::dist;
use dz_core::mission::gen as mission_gen;
use dz_core::mission::places::{self, PlaceKind};
use dz_core::mission::spawnables;
use dz_core::mission::validate;
use dz_core::mission::xml::Node;
use dz_core::mission::{FileData, Mission, MissionEdit};
use dz_core::model_info::ModelDb;
use dz_core::world::World;
use image::{ColorType, ImageEncoder};
use serde_json::{json, Value};

fn tool(name: &str, description: &str, read_only: bool, destructive: bool, input_schema: Value) -> ToolDef {
    ToolDef {
        name: name.into(),
        description: description.into(),
        input_schema,
        annotations: Some(ToolAnnotations {
            read_only_hint: Some(read_only),
            destructive_hint: Some(destructive),
        }),
    }
}

pub fn tool_definitions() -> Vec<ToolDef> {
    vec![
        tool(
            "mission_info",
            "Returns summary information about the project's server mission (folder name, files, total types, events, spawnable types, presets, globals).",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "mission_validate",
            "Runs the mission validator and returns all Central Economy and XML/JSON errors and warnings.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "max_issues": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 }
                }
            }),
        ),
        tool(
            "mission_types_query",
            "Searches Central Economy types across all types.xml files by name substring, category, usage, value (tier), or nominal range.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Case-insensitive substring filter on item class name." },
                    "category": { "type": "string" },
                    "usage": { "type": "string", "description": "e.g. Military, Police, Town, Village." },
                    "value": { "type": "string", "description": "e.g. Tier1, Tier2, Tier3, Tier4." },
                    "min_nominal": { "type": "integer" },
                    "max_nominal": { "type": "integer" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 },
                    "offset": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }),
        ),
        tool(
            "mission_types_patch",
            "Updates or batch-scales matching entries in types.xml (preserving XML comments and formatting, with Undo). Filter by explicit 'names' array or by category/usage/value.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "names": { "type": "array", "items": { "type": "string" }, "description": "Exact item class names to patch (case-insensitive)." },
                    "category": { "type": "string" },
                    "usage": { "type": "string" },
                    "value": { "type": "string" },
                    "set_nominal": { "type": "integer", "minimum": 0 },
                    "nominal_mul": { "type": "number", "minimum": 0.0, "description": "Multiply existing nominal (rounded, clamped >= 0)." },
                    "set_min": { "type": "integer", "minimum": 0 },
                    "min_mul": { "type": "number", "minimum": 0.0 },
                    "set_lifetime": { "type": "integer", "minimum": 0 },
                    "set_restock": { "type": "integer", "minimum": 0 },
                    "add_usage": { "type": "string" },
                    "remove_usage": { "type": "string" },
                    "add_value": { "type": "string" },
                    "remove_value": { "type": "string" },
                    "flags": {
                        "type": "object",
                        "description": "Optional flag overrides: count_in_cargo, count_in_hoarder, count_in_map, count_in_player, crafted, deloot (booleans)."
                    }
                }
            }),
        ),
        tool(
            "mission_events_list",
            "Lists Central Economy events from events.xml (name, nominal, min, max, lifetime, active, children).",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "filter": { "type": "string", "description": "Optional case-insensitive substring filter on event name." }
                }
            }),
        ),
        tool(
            "mission_spawnables_get",
            "Inspects cfgspawnabletypes.xml entries (attachments, cargo, presets, damage) for a specific type name or substring filter.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Case-insensitive substring or exact item class name." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 25 }
                }
            }),
        ),
        tool(
            "mission_loot_heatmap",
            "Computes the loot distribution heatmap for a given item class name and returns a PNG image.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "type_name": { "type": "string", "description": "Item class name from types.xml, e.g. 'AKM' or 'BandageDressing'." }
                },
                "required": ["type_name"]
            }),
        ),
        tool(
            "mission_mapgrouppos_generate",
            "Generates/updates mapgrouppos.xml (and optional mapgroupcluster files) from all buildings currently placed on the map so new villages/prefabs spawn loot, with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "clusters": { "type": "boolean", "default": false, "description": "Also generate mapgroupcluster XML files." }
                }
            }),
        ),
        tool(
            "mission_playerspawns_get",
            "Lists all player spawn points from cfgplayerspawnpoints.xml (index, group, x, z).",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "mission_playerspawns_patch",
            "Adds new player spawn points and/or removes existing ones by index in cfgplayerspawnpoints.xml, with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "add": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "x": { "type": "number" },
                                "z": { "type": "number" },
                                "section": { "type": "string", "default": "fresh" },
                                "group": { "type": "string", "default": "spawnpoints" }
                            },
                            "required": ["x", "z"]
                        }
                    },
                    "remove_indices": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 0 },
                        "description": "Indices returned by mission_playerspawns_get to remove."
                    }
                }
            }),
        ),
        tool(
            "mission_environment_get",
            "Lists all animal and infected territory zones from env/*_territories.xml and cfgenvironment.xml.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "filter": { "type": "string", "description": "Optional case-insensitive substring filter on file/group/zone name." }
                }
            }),
        ),
        tool(
            "mission_environment_patch",
            "Adds new animal/infected territory zones or removes existing ones by index in env/*_territories.xml, with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "add": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "file": { "type": "string", "default": "env/zombie_territories.xml", "description": "Territory file path inside mission, e.g. 'env/zombie_territories.xml'." },
                                "territory": { "type": "integer", "minimum": 0, "default": 0 },
                                "name": { "type": "string", "default": "InfectedVillage" },
                                "x": { "type": "number" },
                                "z": { "type": "number" },
                                "radius": { "type": "number", "default": 80.0 },
                                "smin": { "type": "integer", "default": 0 },
                                "smax": { "type": "integer", "default": 0 },
                                "dmin": { "type": "integer", "default": 5 },
                                "dmax": { "type": "integer", "default": 12 }
                            },
                            "required": ["x", "z"]
                        }
                    },
                    "remove_indices": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 0 },
                        "description": "Indices returned by mission_environment_get to remove."
                    }
                }
            }),
        ),
    ]
}

fn type_row_json(file: &str, r: &TypeRow) -> Value {
    let mut flags = serde_json::Map::new();
    for (i, k) in TYPE_FLAGS.iter().enumerate() {
        if let Some(v) = r.flags[i] {
            flags.insert((*k).into(), Value::Bool(v));
        }
    }
    json!({
        "file": file,
        "name": r.name,
        "nominal": r.nominal,
        "min": r.min,
        "lifetime": r.lifetime,
        "restock": r.restock,
        "quantmin": r.quantmin,
        "quantmax": r.quantmax,
        "cost": r.cost,
        "category": r.category,
        "usage": r.usage,
        "value": r.value,
        "tag": r.tag,
        "flags": flags,
    })
}

fn matches_type_filter(
    r: &TypeRow,
    names: Option<&[String]>,
    name_sub: Option<&str>,
    category: Option<&str>,
    usage: Option<&str>,
    value: Option<&str>,
    min_nom: Option<i64>,
    max_nom: Option<i64>,
) -> bool {
    if let Some(ns) = names {
        if !ns.iter().any(|n| r.name.eq_ignore_ascii_case(n)) {
            return false;
        }
    }
    if let Some(sub) = name_sub {
        if !r.name.to_ascii_lowercase().contains(&sub.to_ascii_lowercase()) {
            return false;
        }
    }
    if let Some(cat) = category {
        if !r.category.iter().any(|c| c.eq_ignore_ascii_case(cat)) {
            return false;
        }
    }
    if let Some(u) = usage {
        if !r.usage.iter().any(|x| x.eq_ignore_ascii_case(u)) {
            return false;
        }
    }
    if let Some(v) = value {
        if !r.value.iter().any(|x| x.eq_ignore_ascii_case(v)) {
            return false;
        }
    }
    if let Some(lo) = min_nom {
        if r.nominal.unwrap_or(0) < lo {
            return false;
        }
    }
    if let Some(hi) = max_nom {
        if r.nominal.unwrap_or(0) > hi {
            return false;
        }
    }
    true
}

fn heatmap_to_png(width: usize, height: usize, grid: &[u8]) -> Result<Vec<u8>, String> {
    let mut rgb = vec![0u8; width * height * 3];
    for (i, &v) in grid.iter().enumerate() {
        let p = i * 3;
        if v == 0 {
            rgb[p] = 18;
            rgb[p + 1] = 22;
            rgb[p + 2] = 28;
        } else {
            // Simple heat ramp: dark blue -> green -> yellow -> red
            let t = v as f32 / 255.0;
            rgb[p] = ((t * 2.0 - 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            rgb[p + 1] = ((1.0 - (t - 0.5).abs() * 2.0).clamp(0.0, 1.0) * 230.0) as u8;
            rgb[p + 2] = ((1.0 - t * 2.0).clamp(0.0, 1.0) * 220.0) as u8;
        }
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgb, width as u32, height as u32, ColorType::Rgb8.into())
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

fn patch_mission_types(m: &mut Mission, args: &Value) -> Result<(usize, Vec<MissionEdit>), String> {
    let names: Option<Vec<String>> = args
        .get("names")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect());
    let category = args.get("category").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let usage = args.get("usage").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let value = args.get("value").and_then(|v| v.as_str()).filter(|s| !s.is_empty());

    if names.is_none() && category.is_none() && usage.is_none() && value.is_none() {
        return Err("Provide at least one filter ('names', 'category', 'usage', or 'value')".into());
    }

    let set_nominal = args.get("set_nominal").and_then(|v| v.as_i64());
    let nominal_mul = args.get("nominal_mul").and_then(|v| v.as_f64());
    let set_min = args.get("set_min").and_then(|v| v.as_i64());
    let min_mul = args.get("min_mul").and_then(|v| v.as_f64());
    let set_lifetime = args.get("set_lifetime").and_then(|v| v.as_i64());
    let set_restock = args.get("set_restock").and_then(|v| v.as_i64());
    let add_usage = args.get("add_usage").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let remove_usage = args.get("remove_usage").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let add_value = args.get("add_value").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let remove_value = args.get("remove_value").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let flags_obj = args.get("flags").and_then(|v| v.as_object());

    // Find all matching (file, element_index) pairs first.
    let matches: Vec<(String, usize)> = ce::all_types(m)
        .into_iter()
        .filter(|(_, _, r)| {
            matches_type_filter(r, names.as_deref(), None, category, usage, value, None, None)
        })
        .map(|(f, idx, _)| (f, idx))
        .collect();

    if matches.is_empty() {
        return Ok((0, Vec::new()));
    }

    // Group by file so each modified XML file gets one MissionEdit snapshot for Undo.
    let mut by_file: std::collections::BTreeMap<String, Vec<usize>> = std::collections::BTreeMap::new();
    for (f, idx) in matches {
        by_file.entry(f).or_default().push(idx);
    }

    let mut edits = Vec::new();
    let mut modified_count = 0usize;

    for (rel, indices) in by_file {
        let Some(mf) = m.files.get_mut(&rel) else { continue };
        let before = mf.clone();
        let FileData::Xml(doc) = &mut mf.data else { continue };

        let mut type_elems: Vec<&mut dz_core::mission::xml::Element> = doc
            .root
            .children
            .iter_mut()
            .filter_map(|n| match n {
                Node::Element(e) if e.name == "type" => Some(e),
                _ => None,
            })
            .collect();

        let mut file_changed = false;
        for idx in indices {
            let Some(el) = type_elems.get_mut(idx) else { continue };
            let mut row = TypeRow::read(el);
            let orig = row.clone();

            if let Some(n) = set_nominal {
                row.nominal = Some(n.max(0));
            } else if let Some(mul) = nominal_mul {
                if let Some(cur) = row.nominal {
                    row.nominal = Some(((cur as f64) * mul).round().max(0.0) as i64);
                }
            }
            if let Some(n) = set_min {
                row.min = Some(n.max(0));
            } else if let Some(mul) = min_mul {
                if let Some(cur) = row.min {
                    row.min = Some(((cur as f64) * mul).round().max(0.0) as i64);
                }
            }
            if let Some(l) = set_lifetime {
                row.lifetime = Some(l.max(0));
            }
            if let Some(r) = set_restock {
                row.restock = Some(r.max(0));
            }
            if let Some(u) = add_usage {
                if !row.usage.iter().any(|x| x.eq_ignore_ascii_case(u)) {
                    row.usage.push(u.to_string());
                }
            }
            if let Some(u) = remove_usage {
                row.usage.retain(|x| !x.eq_ignore_ascii_case(u));
            }
            if let Some(v) = add_value {
                if !row.value.iter().any(|x| x.eq_ignore_ascii_case(v)) {
                    row.value.push(v.to_string());
                }
            }
            if let Some(v) = remove_value {
                row.value.retain(|x| !x.eq_ignore_ascii_case(v));
            }
            if let Some(fo) = flags_obj {
                for (i, k) in TYPE_FLAGS.iter().enumerate() {
                    if let Some(b) = fo.get(*k).and_then(|v| v.as_bool()) {
                        row.flags[i] = Some(b);
                    }
                }
            }
            // Keep min <= nominal when both are present.
            if let (Some(nom), Some(mn)) = (row.nominal, row.min) {
                if mn > nom {
                    row.min = Some(nom);
                }
            }

            if row != orig {
                row.write(el);
                file_changed = true;
                modified_count += 1;
            }
        }

        if file_changed {
            mf.dirty = true;
            m.rev += 1;
            edits.push(MissionEdit::File(rel, Some(Box::new(before))));
        }
    }

    Ok((modified_count, edits))
}

/// Runs Phase 3 mission/CE tools against `World.mission`.
pub fn run_mission_tool(name: &str, args: &Value, w: &mut World, db: &ModelDb) -> Option<CoreToolOutcome> {
    let is_mission_tool = matches!(
        name,
        "mission_info"
            | "mission_validate"
            | "mission_types_query"
            | "mission_types_patch"
            | "mission_events_list"
            | "mission_spawnables_get"
            | "mission_loot_heatmap"
            | "mission_mapgrouppos_generate"
            | "mission_playerspawns_get"
            | "mission_playerspawns_patch"
            | "mission_environment_get"
            | "mission_environment_patch"
    );
    if !is_mission_tool {
        return None;
    }
    if name == "mission_mapgrouppos_generate" {
        if w.mission.is_none() {
            return Some(CoreToolOutcome::err(
                "This project has no server mission attached yet. Add or import a mission in the Mission tab first.",
            ));
        }
        let clusters = args.get("clusters").and_then(|v| v.as_bool()).unwrap_or(false);
        let (objects, _) = dz_core::export::wrp_objects(w, db);
        let m = w.mission.as_mut().unwrap();
        let (edits, report) = mission_gen::map_groups(m, &objects, clusters);
        let undo = (!edits.is_empty()).then(|| ("MCP: Generate mapgrouppos.xml".into(), Change::Mission(edits)));
        return Some(CoreToolOutcome {
            result: CallToolResult::json(&json!({
                "groups": report.groups,
                "clusters": report.clusters,
                "missing_prototypes": report.without_proto.len(),
            })),
            undo,
            dirty: CoreDirty { meta: true, ..Default::default() },
        });
    }
    let world_size = w.height.width_m();
    let Some(m) = w.mission.as_mut() else {
        return Some(CoreToolOutcome::err(
            "This project has no server mission attached yet. Add or import a mission in the Mission tab first.",
        ));
    };

    match name {
        "mission_info" => {
            let files: Vec<&str> = m.files.keys().map(String::as_str).collect();
            let types_count = ce::all_types(m).len();
            let events_count = ce::event_names(m).len();
            let spawnables_count = spawnables::all_spawnable_rows(m).len();
            let (cargo_presets, attach_presets) = ce::preset_names(m);
            let globals: Vec<Value> = ce::globals(m)
                .into_iter()
                .map(|(k, v, t)| json!({ "name": k, "value": v, "type": t }))
                .collect();
            Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
                "name": m.name,
                "file_count": files.len(),
                "files": files,
                "types_count": types_count,
                "events_count": events_count,
                "spawnables_count": spawnables_count,
                "cargo_presets_count": cargo_presets.len(),
                "attachment_presets_count": attach_presets.len(),
                "globals": globals,
            }))))
        }
        "mission_validate" => {
            let max_issues = args.get("max_issues").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 500) as usize;
            let issues = validate::check(m, Some(world_size));
            let items: Vec<Value> = issues
                .iter()
                .take(max_issues)
                .map(|i| {
                    json!({
                        "level": format!("{:?}", i.level).to_lowercase(),
                        "file": i.file,
                        "message": i.message(),
                    })
                })
                .collect();
            Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
                "total": issues.len(),
                "issues": items,
            }))))
        }
        "mission_types_query" => {
            let name_sub = args.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let category = args.get("category").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let usage = args.get("usage").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let value = args.get("value").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let min_nom = args.get("min_nominal").and_then(|v| v.as_i64());
            let max_nom = args.get("max_nominal").and_then(|v| v.as_i64());
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 500) as usize;
            let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;

            let matched: Vec<(String, TypeRow)> = ce::all_types(m)
                .into_iter()
                .filter(|(_, _, r)| {
                    matches_type_filter(r, None, name_sub, category, usage, value, min_nom, max_nom)
                })
                .map(|(f, _, r)| (f, r))
                .collect();
            let total = matched.len();
            let rows: Vec<Value> = matched
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|(f, r)| type_row_json(&f, &r))
                .collect();
            Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
                "total": total,
                "offset": offset,
                "returned": rows.len(),
                "types": rows,
            }))))
        }
        "mission_types_patch" => match patch_mission_types(m, args) {
            Ok((count, edits)) => {
                let undo = if !edits.is_empty() {
                    Some((format!("MCP: Patch {count} mission type(s)"), Change::Mission(edits)))
                } else {
                    None
                };
                Some(CoreToolOutcome {
                    result: CallToolResult::json(&json!({ "modified": count })),
                    undo,
                    dirty: CoreDirty { meta: count > 0, ..Default::default() },
                })
            }
            Err(e) => Some(CoreToolOutcome::err(e)),
        },
        "mission_events_list" => {
            let filter = args.get("filter").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
            let events: Vec<Value> = ce::effective_events(m)
                .into_iter()
                .filter(|(_, e)| filter.is_empty() || e.name.to_ascii_lowercase().contains(&filter))
                .map(|(files, e)| {
                    json!({
                        "name": e.name,
                        "files": files,
                        "nominal": e.nominal,
                        "min": e.min,
                        "max": e.max,
                        "lifetime": e.lifetime,
                        "restock": e.restock,
                        "active": e.active,
                        "children_count": e.children.len(),
                    })
                })
                .collect();
            Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
                "count": events.len(),
                "events": events,
            }))))
        }
        "mission_spawnables_get" => {
            let sub = args.get("name").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(25).clamp(1, 100) as usize;
            let rows: Vec<Value> = spawnables::all_spawnable_rows(m)
                .into_iter()
                .filter(|(_, _, r)| sub.is_empty() || r.name.to_ascii_lowercase().contains(&sub))
                .take(limit)
                .map(|(file, _, r)| {
                    let blocks: Vec<Value> = r
                        .blocks
                        .iter()
                        .map(|b| {
                            json!({
                                "kind": b.kind.tag(),
                                "chance": b.chance,
                                "preset": b.preset,
                                "items": b.items.iter().map(|it| json!({ "name": it.name, "chance": it.chance })).collect::<Vec<_>>(),
                            })
                        })
                        .collect();
                    json!({
                        "file": file,
                        "name": r.name,
                        "hoarder": r.hoarder,
                        "blocks": blocks,
                    })
                })
                .collect();
            Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
                "count": rows.len(),
                "spawnables": rows,
            }))))
        }
        "mission_loot_heatmap" => {
            let Some(type_name) = args.get("type_name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return Some(CoreToolOutcome::err("Missing 'type_name'"));
            };
            let report = dist::compute_distribution(m, type_name, world_size);
            let (gw, gh, grid) = report.heatmap_u8(&[true; 7], u32::MAX);
            if gw == 0 || gh == 0 || grid.is_empty() {
                return Some(CoreToolOutcome::err(format!(
                    "No loot distribution data available for '{type_name}'"
                )));
            }
            match heatmap_to_png(gw, gh, &grid) {
                Ok(png) => Some(CoreToolOutcome::ok(CallToolResult::image_png(
                    &png,
                    Some(format!("Loot distribution heatmap for '{type_name}' ({gw}x{gh}).")),
                ))),
                Err(e) => Some(CoreToolOutcome::err(e)),
            }
        }
        "mission_playerspawns_get" => {
            let list = places::collect(m, &[PlaceKind::PlayerSpawn]);
            let items: Vec<Value> = list
                .iter()
                .enumerate()
                .map(|(i, p)| json!({ "index": i, "group": p.group, "label": p.label, "x": p.x, "z": p.z }))
                .collect();
            Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
                "count": items.len(),
                "spawns": items,
            }))))
        }
        "mission_playerspawns_patch" => {
            let mut edits = Vec::new();
            let mut removed = 0usize;
            let mut added = 0usize;
            if let Some(rm) = args.get("remove_indices").and_then(|v| v.as_array()) {
                let list = places::collect(m, &[PlaceKind::PlayerSpawn]);
                let mut idxs: Vec<usize> = rm.iter().filter_map(|v| v.as_u64().map(|n| n as usize)).collect();
                idxs.sort_unstable();
                idxs.dedup();
                for i in idxs.into_iter().rev() {
                    if let Some(p) = list.get(i) {
                        if let Some(e) = places::remove(m, &p.at) {
                            edits.push(e);
                            removed += 1;
                        }
                    }
                }
            }
            if let Some(add_arr) = args.get("add").and_then(|v| v.as_array()) {
                for item in add_arr {
                    let Some(x) = item.get("x").and_then(|v| v.as_f64()).map(|n| n as f32) else { continue };
                    let Some(z) = item.get("z").and_then(|v| v.as_f64()).map(|n| n as f32) else { continue };
                    let section = item.get("section").and_then(|v| v.as_str()).unwrap_or("fresh");
                    let group = item.get("group").and_then(|v| v.as_str()).unwrap_or("spawnpoints");
                    let e = places::add_player_spawn(m, section, group, x, z);
                    if !e.is_empty() {
                        edits.extend(e);
                        added += 1;
                    }
                }
            }
            let undo = (!edits.is_empty()).then(|| ("MCP: Patch player spawns".into(), Change::Mission(edits)));
            Some(CoreToolOutcome {
                result: CallToolResult::json(&json!({ "added": added, "removed": removed })),
                undo,
                dirty: CoreDirty { meta: added > 0 || removed > 0, ..Default::default() },
            })
        }
        "mission_environment_get" => {
            let filter = args.get("filter").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
            let list = places::collect(m, &[PlaceKind::Territory]);
            let items: Vec<Value> = list
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    filter.is_empty()
                        || p.group.to_ascii_lowercase().contains(&filter)
                        || p.label.to_ascii_lowercase().contains(&filter)
                })
                .map(|(i, p)| {
                    json!({
                        "index": i,
                        "group": p.group,
                        "label": p.label,
                        "x": p.x,
                        "z": p.z,
                        "radius": p.radius,
                    })
                })
                .collect();
            Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
                "count": items.len(),
                "zones": items,
            }))))
        }
        "mission_environment_patch" => {
            let mut edits = Vec::new();
            let mut removed = 0usize;
            let mut added = 0usize;
            if let Some(rm) = args.get("remove_indices").and_then(|v| v.as_array()) {
                let list = places::collect(m, &[PlaceKind::Territory]);
                let mut idxs: Vec<usize> = rm.iter().filter_map(|v| v.as_u64().map(|n| n as usize)).collect();
                idxs.sort_unstable();
                idxs.dedup();
                for i in idxs.into_iter().rev() {
                    if let Some(p) = list.get(i) {
                        if let Some(e) = places::remove(m, &p.at) {
                            edits.push(e);
                            removed += 1;
                        }
                    }
                }
            }
            if let Some(add_arr) = args.get("add").and_then(|v| v.as_array()) {
                for item in add_arr {
                    let Some(x) = item.get("x").and_then(|v| v.as_f64()).map(|n| n as f32) else { continue };
                    let Some(z) = item.get("z").and_then(|v| v.as_f64()).map(|n| n as f32) else { continue };
                    let file = item.get("file").and_then(|v| v.as_str()).unwrap_or("env/zombie_territories.xml");
                    let territory = item.get("territory").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let zname = item.get("name").and_then(|v| v.as_str()).unwrap_or("InfectedVillage");
                    let radius = item.get("radius").and_then(|v| v.as_f64()).unwrap_or(80.0).max(5.0) as f32;
                    let smin = item.get("smin").and_then(|v| v.as_i64()).unwrap_or(0);
                    let smax = item.get("smax").and_then(|v| v.as_i64()).unwrap_or(0);
                    let dmin = item.get("dmin").and_then(|v| v.as_i64()).unwrap_or(5);
                    let dmax = item.get("dmax").and_then(|v| v.as_i64()).unwrap_or(12);
                    let el = places::zone(zname, x, z, radius, smin, smax, dmin, dmax);
                    let e = places::add_zone(m, file, territory, el);
                    if !e.is_empty() {
                        edits.extend(e);
                        added += 1;
                    }
                }
            }
            let undo = (!edits.is_empty()).then(|| ("MCP: Patch environment zones".into(), Change::Mission(edits)));
            Some(CoreToolOutcome {
                result: CallToolResult::json(&json!({ "added": added, "removed": removed })),
                undo,
                dirty: CoreDirty { meta: added > 0 || removed > 0, ..Default::default() },
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dz_core::mission::Mission;
    use dz_core::world::WorldMeta;

    fn world_with_mission() -> World {
        let mut w = World::new(WorldMeta::new("MTest", 64, 4.0), 10.0);
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<types>
    <type name="AKM">
        <nominal>10</nominal>
        <lifetime>14400</lifetime>
        <restock>1800</restock>
        <min>5</min>
        <cost>100</cost>
        <flags count_in_cargo="0" count_in_hoarder="0" count_in_map="1" count_in_player="0" crafted="0" deloot="0"/>
        <category name="weapons"/>
        <usage name="Military"/>
        <value name="Tier3"/>
    </type>
    <type name="Apple">
        <nominal>50</nominal>
        <lifetime>3600</lifetime>
        <min>20</min>
        <category name="food"/>
        <usage name="Town"/>
    </type>
</types>"#;
        let tmp = tempfile::tempdir().unwrap();
        let mdir = tmp.path().join("dayzOffline.MTest");
        std::fs::create_dir_all(mdir.join("db")).unwrap();
        std::fs::write(mdir.join("db/types.xml"), xml).unwrap();
        let m = Mission::load(&mdir).unwrap();
        w.mission = Some(Box::new(m));
        w
    }

    #[test]
    fn queries_and_patches_mission_types() {
        let mut w = world_with_mission();
        let db = ModelDb::new(std::path::PathBuf::new());

        // Query military weapons
        let q = run_mission_tool("mission_types_query", &json!({ "usage": "Military" }), &mut w, &db).unwrap();
        assert!(q.result.is_error.is_none());
        let v: Value = match &q.result.content[0] {
            crate::protocol::ContentBlock::Text { text } => serde_json::from_str(text).unwrap(),
            _ => panic!("expected text"),
        };
        assert_eq!(v["total"], 1);
        assert_eq!(v["types"][0]["name"], "AKM");

        // Scale nominal by 1.5x and add Tier4
        let p = run_mission_tool(
            "mission_types_patch",
            &json!({ "usage": "Military", "nominal_mul": 1.5, "add_value": "Tier4" }),
            &mut w,
            &db,
        )
        .unwrap();
        assert!(p.result.is_error.is_none());
        assert!(p.undo.is_some());

        let all = ce::all_types(w.mission.as_ref().unwrap());
        let akm = all.iter().find(|(_, _, r)| r.name == "AKM").unwrap();
        assert_eq!(akm.2.nominal, Some(15));
        assert!(akm.2.value.iter().any(|v| v == "Tier4"));
    }
}
