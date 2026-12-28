//! Phase 2A MCP tools: user library folders, forest & object presets, and creating/editing
//! custom generators from built-in generators.
use crate::protocol::{CallToolResult, ToolAnnotations, ToolDef};
use dz_core::forest_core::user_presets::UserPreset;
use dz_core::library::{built_in_generators, new_id, GeneratorKind, GeneratorPreset, Library, ObjectPreset, Prefab, PrefabItem};
use dz_core::objects::{FLAG_ABSOLUTE, FLAG_UNDERGROUND};
use dz_core::town::{TownFront, TownRole};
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
            "library_list",
            "Lists the user's library folders, custom generators, forest presets, object presets, prefabs, and all 60 built-in generator templates.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "include_builtins": { "type": "boolean", "default": true }
                }
            }),
        ),
        tool(
            "library_builtin_inspect",
            "Returns the full JSON definition of a built-in generator (by name or index) so its exact parameters can be inspected and patched when creating a custom generator.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Built-in generator name (case-insensitive substring or exact match)." },
                    "index": { "type": "integer", "minimum": 0 }
                }
            }),
        ),
        tool(
            "library_folder_manage",
            "Creates, renames, or deletes a folder in the user's Content Browser library (supports nested paths with '/', e.g. 'Forests/Clearings').",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "rename", "delete"] },
                    "folder": { "type": "string", "description": "Folder path, e.g. 'My Forests/Clearings'." },
                    "new_folder": { "type": "string", "description": "New folder path (required for 'rename')." }
                },
                "required": ["action", "folder"]
            }),
        ),
        tool(
            "library_forest_preset_upsert",
            "Creates or updates a custom forest preset (species/models with weights, density per hectare) in the user's library, optionally placing it in a library folder.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "group": { "type": "string", "default": "Custom" },
                    "density_per_ha": { "type": "number", "default": 400.0 },
                    "weights": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "properties": {
                                "model": { "type": "string", "description": "Model name or P3D path, e.g. 't_piceaabies_2s'." },
                                "weight": { "type": "number", "minimum": 0.01 }
                            },
                            "required": ["model", "weight"]
                        }
                    },
                    "folder": { "type": "string", "description": "Optional library folder path to place the forest preset in." }
                },
                "required": ["name", "weights"]
            }),
        ),
        tool(
            "library_object_preset_upsert",
            "Creates or updates a custom object preset (weighted set of P3D models with scale/rotation settings) in the user's library folder.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "folder": { "type": "string", "default": "" },
                    "items": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "properties": {
                                "model": { "type": "string" },
                                "weight": { "type": "number", "default": 1.0 }
                            },
                            "required": ["model"]
                        }
                    },
                    "scale_min": { "type": "number", "default": 1.0 },
                    "scale_max": { "type": "number", "default": 1.0 },
                    "random_yaw": { "type": "boolean", "default": true },
                    "align": { "type": "boolean", "default": false }
                },
                "required": ["name", "items"]
            }),
        ),
        tool(
            "library_generator_create",
            "Creates a new custom generator in the user's library by cloning a built-in generator (by name or index), optionally deep-merging a JSON patch into its parameters, and placing it in the chosen library folder (auto-creating the folder if needed).",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Name of the new generator in your library." },
                    "builtin": { "type": "string", "description": "Built-in generator name (e.g. 'Forest', 'Village', 'Fence')." },
                    "builtin_index": { "type": "integer", "minimum": 0, "description": "Alternative to 'builtin': index from library_list." },
                    "folder": { "type": "string", "default": "", "description": "Target library folder path (e.g. 'My Forests/Clearings')." },
                    "patch": { "type": "object", "description": "Optional JSON object deep-merged into the generator's `kind` configuration." }
                },
                "required": ["name"]
            }),
        ),
        tool(
            "library_generator_update",
            "Updates an existing custom generator in the user's library: rename it, move it to another folder, or deep-merge a JSON patch into its parameters.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string", "description": "Lookup by current name if 'id' is omitted." },
                    "new_name": { "type": "string" },
                    "folder": { "type": "string", "description": "New folder path (empty string moves to root)." },
                    "patch": { "type": "object", "description": "JSON object deep-merged into the generator's `kind`." }
                }
            }),
        ),
        tool(
            "library_generator_delete",
            "Deletes a custom generator from the user's library by ID or name.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string" }
                }
            }),
        ),
        tool(
            "library_prefab_inspect",
            "Returns the full JSON of a prefab in the user's library (folder, town role 'place', 'front', and all items).",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string" }
                }
            }),
        ),
        tool(
            "library_prefab_upsert",
            "Creates or updates a Prefab in the user's library (e.g. folder '#prefabs/Domy-parcele') from an explicit 'items' list or from placed map object IDs ('from_object_ids'). Supports optional 'place' (TownRole) and 'front' (TownFront) so the Village/Town/City generator can place it as a plot or landmark.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "folder": { "type": "string", "default": "#prefabs", "description": "Library folder path, e.g. '#prefabs/Domy-parcele'." },
                    "place": {
                        "type": "string",
                        "enum": ["Home", "Terrace", "TerraceCorner", "Flats", "Shop", "Kiosk", "Pub", "Church", "Clinic", "Police", "FireStation", "School", "Office", "PetrolStation", "Garage", "Farm", "Works", "Square", "Other"],
                        "description": "Optional TownRole for the Village/Town/City generator."
                    },
                    "front": {
                        "type": "string",
                        "enum": ["Auto", "North", "East", "South", "West"],
                        "default": "Auto",
                        "description": "Side of the prefab that faces the street in the Town generator."
                    },
                    "items": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "model": { "type": "string" },
                                "x": { "type": "number" },
                                "z": { "type": "number" },
                                "elevation": { "type": "number", "default": 0.0 },
                                "yaw": { "type": "number", "default": 0.0 },
                                "pitch": { "type": "number", "default": 0.0 },
                                "roll": { "type": "number", "default": 0.0 },
                                "scale": { "type": "number", "default": 1.0 },
                                "underground": { "type": "boolean", "default": false },
                                "absolute": { "type": "boolean", "default": false }
                            },
                            "required": ["model", "x", "z"]
                        }
                    },
                    "from_object_ids": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 0 },
                        "description": "Alternative to 'items': build the prefab from existing objects on the open map."
                    }
                },
                "required": ["name"]
            }),
        ),
        tool(
            "library_prefab_delete",
            "Deletes a prefab from the user's library by ID or name.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string" }
                }
            }),
        ),
        tool(
            "library_generator_inspect",
            "Returns the full JSON configuration of a custom generator in your user library (by ID or name).",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string" }
                }
            }),
        ),
        tool(
            "library_preset_inspect",
            "Returns full details (all models, weights, density/scale settings) of an object preset or forest preset in your user library.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["object", "forest"], "default": "object" },
                    "id": { "type": "integer", "minimum": 0, "description": "Object preset ID." },
                    "name": { "type": "string", "description": "Preset name (works for both object and forest presets)." }
                }
            }),
        ),
        tool(
            "library_preset_delete",
            "Deletes an object preset or forest preset from your user library.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["object", "forest"], "default": "object" },
                    "id": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string" }
                }
            }),
        ),
        tool(
            "library_prefab_place",
            "Places a prefab from your library onto the open map at (x, z) rotated by 'yaw' degrees, snapped to the terrain, in a single undoable step.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "prefab_id": { "type": "integer", "minimum": 0 },
                    "prefab_name": { "type": "string" },
                    "x": { "type": "number" },
                    "z": { "type": "number" },
                    "yaw": { "type": "number", "default": 0.0, "description": "Rotation in degrees." },
                    "layer": { "type": "integer", "minimum": 0, "description": "Target object layer (defaults to active layer)." }
                },
                "required": ["x", "z"]
            }),
        ),
        tool(
            "library_generator_add_prefab",
            "Adds a prefab from your library into a Village/Town/City (Town) generator's buildings list (either in your user library or on the open map). Optionally overrides its TownRole, weight, or removes non-prefab .p3d buildings of that role.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "generator_id": { "type": "integer", "minimum": 0, "description": "User library Town generator ID." },
                    "generator_name": { "type": "string", "description": "User library Town generator name." },
                    "map_generator_id": { "type": "integer", "minimum": 0, "description": "Alternative: Town generator instance ID on the open map." },
                    "prefab_id": { "type": "integer", "minimum": 0 },
                    "prefab_name": { "type": "string" },
                    "role": {
                        "type": "string",
                        "enum": ["Home", "Terrace", "TerraceCorner", "Flats", "Shop", "Kiosk", "Pub", "Church", "Clinic", "Police", "FireStation", "School", "Office", "PetrolStation", "Garage", "Farm", "Works", "Square", "Other"]
                    },
                    "weight": { "type": "number", "minimum": 0.1 },
                    "only_prefabs_for_role": { "type": "boolean", "default": false, "description": "If true, removes non-prefab .p3d buildings of the same role so only prefabs are placed for it." }
                }
            }),
        ),
    ]
}

/// Deep-merges `patch` into `target` (objects merge recursively; arrays and scalars replace).
pub fn json_merge(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(t), Value::Object(p)) => {
            for (k, v) in p {
                if let Some(existing) = t.get_mut(k) {
                    json_merge(existing, v);
                } else {
                    t.insert(k.clone(), v.clone());
                }
            }
        }
        (t, p) => *t = p.clone(),
    }
}

fn clean_folder(s: &str) -> String {
    s.trim()
        .replace('\\', "/")
        .trim_matches('/')
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

fn ensure_folder(lib: &mut Library, folder: &str) {
    let f = clean_folder(folder);
    if f.is_empty() {
        return;
    }
    // Add all parent prefixes so nested folders appear cleanly in the tree.
    let mut prefix = String::new();
    for part in f.split('/') {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(part);
        if !lib.library_folders.iter().any(|x| x.eq_ignore_ascii_case(&prefix)) {
            lib.library_folders.push(prefix.clone());
        }
    }
}

fn find_builtin<'a>(builtins: &'a [GeneratorPreset], args: &Value) -> Result<&'a GeneratorPreset, String> {
    if let Some(idx) = args.get("builtin_index").or_else(|| args.get("index")).and_then(|v| v.as_u64()) {
        return builtins
            .get(idx as usize)
            .ok_or_else(|| format!("Built-in generator index {idx} out of range (0..{})", builtins.len()));
    }
    let Some(name) = args
        .get("builtin")
        .or_else(|| args.get("name"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err("Provide 'builtin' (name) or 'builtin_index'".into());
    };
    let lower = name.to_ascii_lowercase();
    builtins
        .iter()
        .find(|g| g.name.eq_ignore_ascii_case(name))
        .or_else(|| builtins.iter().find(|g| g.kind.type_name().eq_ignore_ascii_case(name)))
        .or_else(|| builtins.iter().find(|g| g.name.to_ascii_lowercase().contains(&lower)))
        .ok_or_else(|| format!("No built-in generator matching '{name}'"))
}

/// Runs a library tool against `Library` and `built_in_generators()`.
/// Returns `Some((result, dirty))` if the tool name belongs to the library module.
pub fn run_library_tool(
    name: &str,
    args: &Value,
    lib: &mut Library,
    builtins: &[GeneratorPreset],
) -> Option<(CallToolResult, bool)> {
    match name {
        "library_list" => {
            let include_builtins = args.get("include_builtins").and_then(|v| v.as_bool()).unwrap_or(true);
            let user_gens: Vec<Value> = lib
                .generators
                .iter()
                .map(|g| {
                    json!({
                        "id": g.id,
                        "name": g.name,
                        "folder": g.folder,
                        "type": g.kind.type_name(),
                    })
                })
                .collect();
            let forests: Vec<Value> = lib
                .forest_presets
                .iter()
                .map(|p| {
                    let home = lib.homes.get(&format!("forest:{}", p.name)).cloned().unwrap_or_default();
                    json!({
                        "name": p.name,
                        "group": p.group,
                        "folder": home,
                        "density_per_ha": p.density_per_ha,
                        "species_count": p.weights.len(),
                        "weights": p.weights,
                    })
                })
                .collect();
            let objects: Vec<Value> = lib
                .objects
                .iter()
                .map(|o| {
                    json!({
                        "id": o.id,
                        "name": o.name,
                        "folder": o.folder,
                        "item_count": o.items.len(),
                    })
                })
                .collect();
            let prefabs: Vec<Value> = lib
                .prefabs
                .iter()
                .map(|p| {
                    json!({
                        "id": p.id,
                        "name": p.name,
                        "folder": p.folder,
                        "place": p.place,
                        "front": p.front,
                        "item_count": p.items.len(),
                    })
                })
                .collect();
            let bi: Vec<Value> = if include_builtins {
                builtins
                    .iter()
                    .enumerate()
                    .map(|(i, g)| {
                        json!({
                            "index": i,
                            "name": g.name,
                            "folder": g.folder,
                            "type": g.kind.type_name(),
                        })
                    })
                    .collect()
            } else {
                Vec::new()
            };
            Some((
                CallToolResult::json(&json!({
                    "library_folders": lib.library_folders,
                    "generators": user_gens,
                    "forest_presets": forests,
                    "object_presets": objects,
                    "prefabs": prefabs,
                    "built_in_generators": bi,
                })),
                false,
            ))
        }
        "library_builtin_inspect" => match find_builtin(builtins, args) {
            Ok(g) => Some((
                CallToolResult::json(&json!({
                    "name": g.name,
                    "folder": g.folder,
                    "type": g.kind.type_name(),
                    "kind": g.kind,
                })),
                false,
            )),
            Err(e) => Some((CallToolResult::error(e), false)),
        },
        "library_folder_manage" => {
            let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
                return Some((CallToolResult::error("Missing 'action'"), false));
            };
            let folder = clean_folder(args.get("folder").and_then(|v| v.as_str()).unwrap_or(""));
            if folder.is_empty() {
                return Some((CallToolResult::error("'folder' must be non-empty"), false));
            }
            match action {
                "create" => {
                    ensure_folder(lib, &folder);
                    Some((CallToolResult::json(&json!({ "created": folder, "folders": lib.library_folders })), true))
                }
                "rename" => {
                    let new_folder = clean_folder(args.get("new_folder").and_then(|v| v.as_str()).unwrap_or(""));
                    if new_folder.is_empty() {
                        return Some((CallToolResult::error("Missing 'new_folder'"), false));
                    }
                    let remap = |s: &str| -> String {
                        if s.eq_ignore_ascii_case(&folder) {
                            new_folder.clone()
                        } else if let Some(rest) = s
                            .to_ascii_lowercase()
                            .strip_prefix(&format!("{}/", folder.to_ascii_lowercase()))
                        {
                            let suffix = &s[s.len() - rest.len()..];
                            format!("{new_folder}/{suffix}")
                        } else {
                            s.to_string()
                        }
                    };
                    for f in &mut lib.library_folders {
                        *f = remap(f);
                    }
                    ensure_folder(lib, &new_folder);
                    for g in &mut lib.generators {
                        g.folder = remap(&g.folder);
                    }
                    for o in &mut lib.objects {
                        o.folder = remap(&o.folder);
                    }
                    for p in &mut lib.prefabs {
                        p.folder = remap(&p.folder);
                    }
                    for v in lib.homes.values_mut() {
                        *v = remap(v);
                    }
                    Some((CallToolResult::json(&json!({ "renamed_from": folder, "to": new_folder })), true))
                }
                "delete" => {
                    let prefix = format!("{}/", folder.to_ascii_lowercase());
                    let matches = |s: &str| {
                        s.eq_ignore_ascii_case(&folder) || s.to_ascii_lowercase().starts_with(&prefix)
                    };
                    let before = lib.library_folders.len();
                    lib.library_folders.retain(|f| !matches(f));
                    for g in &mut lib.generators {
                        if matches(&g.folder) {
                            g.folder.clear();
                        }
                    }
                    for o in &mut lib.objects {
                        if matches(&o.folder) {
                            o.folder.clear();
                        }
                    }
                    for p in &mut lib.prefabs {
                        if matches(&p.folder) {
                            p.folder.clear();
                        }
                    }
                    lib.homes.retain(|_, v| !matches(v));
                    Some((
                        CallToolResult::json(&json!({
                            "deleted": folder,
                            "removed_entries": before.saturating_sub(lib.library_folders.len()),
                        })),
                        true,
                    ))
                }
                other => Some((CallToolResult::error(format!("Unknown action '{other}'")), false)),
            }
        }
        "library_forest_preset_upsert" => {
            let Some(preset_name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return Some((CallToolResult::error("Missing 'name'"), false));
            };
            let Some(w_arr) = args.get("weights").and_then(|v| v.as_array()).filter(|a| !a.is_empty()) else {
                return Some((CallToolResult::error("Missing non-empty 'weights' array"), false));
            };
            let mut weights = Vec::with_capacity(w_arr.len());
            for item in w_arr {
                let Some(m) = item.get("model").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                    return Some((CallToolResult::error("Each weight entry needs a 'model' string"), false));
                };
                let w = item.get("weight").and_then(|v| v.as_f64()).unwrap_or(1.0).max(0.01) as f32;
                weights.push((m.to_string(), w));
            }
            let group = args
                .get("group")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Custom")
                .to_string();
            let density_per_ha = args.get("density_per_ha").and_then(|v| v.as_f64()).unwrap_or(400.0).max(1.0) as f32;
            let preset = UserPreset {
                group,
                name: preset_name.into(),
                density_per_ha,
                weights,
            };
            let updated = if let Some(existing) = lib.forest_presets.iter_mut().find(|p| p.name.eq_ignore_ascii_case(preset_name)) {
                *existing = preset.clone();
                true
            } else {
                lib.forest_presets.push(preset.clone());
                false
            };
            let folder = clean_folder(args.get("folder").and_then(|v| v.as_str()).unwrap_or(""));
            if !folder.is_empty() {
                ensure_folder(lib, &folder);
                lib.homes.insert(format!("forest:{preset_name}"), folder.clone());
            }
            Some((
                CallToolResult::json(&json!({
                    "updated": updated,
                    "folder": folder,
                    "preset": preset,
                })),
                true,
            ))
        }
        "library_object_preset_upsert" => {
            let Some(preset_name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return Some((CallToolResult::error("Missing 'name'"), false));
            };
            let Some(items_arr) = args.get("items").and_then(|v| v.as_array()).filter(|a| !a.is_empty()) else {
                return Some((CallToolResult::error("Missing non-empty 'items' array"), false));
            };
            let mut items = Vec::with_capacity(items_arr.len());
            for it in items_arr {
                let Some(m) = it.get("model").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                    return Some((CallToolResult::error("Each item needs a 'model' path"), false));
                };
                let w = it.get("weight").and_then(|v| v.as_f64()).unwrap_or(1.0).max(0.01) as f32;
                items.push((dz_core::objects::ObjectStore::normalize_path(m), w));
            }
            let folder = clean_folder(args.get("folder").and_then(|v| v.as_str()).unwrap_or(""));
            ensure_folder(lib, &folder);
            let scale_min = args.get("scale_min").and_then(|v| v.as_f64()).unwrap_or(1.0).clamp(0.05, 50.0) as f32;
            let scale_max = args.get("scale_max").and_then(|v| v.as_f64()).unwrap_or(1.0).clamp(scale_min as f64, 50.0) as f32;
            let random_yaw = args.get("random_yaw").and_then(|v| v.as_bool()).unwrap_or(true);
            let align = args.get("align").and_then(|v| v.as_bool()).unwrap_or(false);

            let (id, updated) = if let Some(existing) = lib.objects.iter_mut().find(|o| o.name.eq_ignore_ascii_case(preset_name)) {
                existing.folder = folder.clone();
                existing.items = items;
                existing.scale_min = scale_min;
                existing.scale_max = scale_max;
                existing.random_yaw = random_yaw;
                existing.align = align;
                (existing.id, true)
            } else {
                let id = new_id();
                lib.objects.push(ObjectPreset {
                    id,
                    name: preset_name.into(),
                    folder: folder.clone(),
                    items,
                    scale_min,
                    scale_max,
                    random_yaw,
                    align,
                });
                (id, false)
            };
            Some((
                CallToolResult::json(&json!({ "id": id, "name": preset_name, "folder": folder, "updated": updated })),
                true,
            ))
        }
        "library_generator_create" => {
            let Some(new_name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return Some((CallToolResult::error("Missing 'name'"), false));
            };
            let base = match find_builtin(builtins, args) {
                Ok(b) => b,
                Err(e) => return Some((CallToolResult::error(e), false)),
            };
            let mut kind = base.kind.clone();
            if let Some(patch) = args.get("patch") {
                let mut kind_val = match serde_json::to_value(&kind) {
                    Ok(v) => v,
                    Err(e) => return Some((CallToolResult::error(format!("Serialize kind failed: {e}")), false)),
                };
                json_merge(&mut kind_val, patch);
                kind = match serde_json::from_value(kind_val) {
                    Ok(k) => k,
                    Err(e) => return Some((CallToolResult::error(format!("Invalid 'patch' for generator kind: {e}")), false)),
                };
            }
            let folder = clean_folder(args.get("folder").and_then(|v| v.as_str()).unwrap_or(""));
            ensure_folder(lib, &folder);
            let id = new_id();
            let preset = GeneratorPreset {
                id,
                name: new_name.into(),
                folder: folder.clone(),
                kind,
            };
            let summary = json!({
                "id": preset.id,
                "name": preset.name,
                "folder": preset.folder,
                "type": preset.kind.type_name(),
                "based_on": base.name,
            });
            lib.generators.push(preset);
            Some((CallToolResult::json(&summary), true))
        }
        "library_generator_update" => {
            let idx = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                lib.generators.iter().position(|g| g.id == id)
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                lib.generators.iter().position(|g| g.name.eq_ignore_ascii_case(name))
            } else {
                return Some((CallToolResult::error("Provide 'id' or 'name'"), false));
            };
            let Some(i) = idx else {
                return Some((CallToolResult::error("Generator not found in user library"), false));
            };
            if let Some(new_name) = args.get("new_name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                lib.generators[i].name = new_name.into();
            }
            if let Some(folder_raw) = args.get("folder").and_then(|v| v.as_str()) {
                let folder = clean_folder(folder_raw);
                ensure_folder(lib, &folder);
                lib.generators[i].folder = folder;
            }
            if let Some(patch) = args.get("patch") {
                let mut kind_val = match serde_json::to_value(&lib.generators[i].kind) {
                    Ok(v) => v,
                    Err(e) => return Some((CallToolResult::error(format!("Serialize kind failed: {e}")), false)),
                };
                json_merge(&mut kind_val, patch);
                match serde_json::from_value(kind_val) {
                    Ok(k) => lib.generators[i].kind = k,
                    Err(e) => return Some((CallToolResult::error(format!("Invalid 'patch': {e}")), false)),
                }
            }
            let g = &lib.generators[i];
            Some((
                CallToolResult::json(&json!({
                    "id": g.id,
                    "name": g.name,
                    "folder": g.folder,
                    "type": g.kind.type_name(),
                })),
                true,
            ))
        }
        "library_generator_delete" => {
            let idx = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                lib.generators.iter().position(|g| g.id == id)
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                lib.generators.iter().position(|g| g.name.eq_ignore_ascii_case(name))
            } else {
                return Some((CallToolResult::error("Provide 'id' or 'name'"), false));
            };
            let Some(i) = idx else {
                return Some((CallToolResult::error("Generator not found in user library"), false));
            };
            let removed = lib.generators.remove(i);
            Some((CallToolResult::json(&json!({ "deleted_id": removed.id, "name": removed.name })), true))
        }
        "library_prefab_inspect" => {
            let found = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                lib.prefabs.iter().find(|p| p.id == id)
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                lib.prefabs.iter().find(|p| p.name.eq_ignore_ascii_case(name))
            } else {
                return Some((CallToolResult::error("Provide 'id' or 'name'"), false));
            };
            match found {
                Some(p) => Some((CallToolResult::json(p), false)),
                None => Some((CallToolResult::error("Prefab not found in user library"), false)),
            }
        }
        "library_prefab_upsert" => Some(handle_prefab_upsert(args, lib, None)),
        "library_prefab_delete" => {
            let idx = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                lib.prefabs.iter().position(|p| p.id == id)
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                lib.prefabs.iter().position(|p| p.name.eq_ignore_ascii_case(name))
            } else {
                return Some((CallToolResult::error("Provide 'id' or 'name'"), false));
            };
            let Some(i) = idx else {
                return Some((CallToolResult::error("Prefab not found in user library"), false));
            };
            let removed = lib.prefabs.remove(i);
            Some((CallToolResult::json(&json!({ "deleted_id": removed.id, "name": removed.name })), true))
        }
        "library_generator_inspect" => {
            let found = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                lib.generators.iter().find(|g| g.id == id)
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                lib.generators.iter().find(|g| g.name.eq_ignore_ascii_case(name))
            } else {
                return Some((CallToolResult::error("Provide 'id' or 'name'"), false));
            };
            match found {
                Some(g) => Some((
                    CallToolResult::json(&json!({
                        "id": g.id,
                        "name": g.name,
                        "folder": g.folder,
                        "type": g.kind.type_name(),
                        "kind": g.kind,
                    })),
                    false,
                )),
                None => Some((CallToolResult::error("Generator not found in user library"), false)),
            }
        }
        "library_preset_inspect" => {
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("object");
            if kind == "forest" {
                let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
                    return Some((CallToolResult::error("Provide 'name' for forest preset"), false));
                };
                match lib.forest_presets.iter().find(|p| p.name.eq_ignore_ascii_case(name)) {
                    Some(p) => {
                        let folder = lib.homes.get(&format!("forest:{}", p.name)).cloned().unwrap_or_default();
                        Some((CallToolResult::json(&json!({ "kind": "forest", "folder": folder, "preset": p })), false))
                    }
                    None => Some((CallToolResult::error(format!("Forest preset '{name}' not found")), false)),
                }
            } else {
                let found = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                    lib.objects.iter().find(|o| o.id == id)
                } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                    lib.objects.iter().find(|o| o.name.eq_ignore_ascii_case(name))
                } else {
                    return Some((CallToolResult::error("Provide 'id' or 'name'"), false));
                };
                match found {
                    Some(o) => Some((CallToolResult::json(&json!({ "kind": "object", "preset": o })), false)),
                    None => Some((CallToolResult::error("Object preset not found in user library"), false)),
                }
            }
        }
        "library_preset_delete" => {
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("object");
            if kind == "forest" {
                let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
                    return Some((CallToolResult::error("Provide 'name' for forest preset"), false));
                };
                let Some(i) = lib.forest_presets.iter().position(|p| p.name.eq_ignore_ascii_case(name)) else {
                    return Some((CallToolResult::error(format!("Forest preset '{name}' not found")), false));
                };
                let removed = lib.forest_presets.remove(i);
                lib.homes.remove(&format!("forest:{}", removed.name));
                Some((CallToolResult::json(&json!({ "deleted": removed.name, "kind": "forest" })), true))
            } else {
                let idx = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                    lib.objects.iter().position(|o| o.id == id)
                } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                    lib.objects.iter().position(|o| o.name.eq_ignore_ascii_case(name))
                } else {
                    return Some((CallToolResult::error("Provide 'id' or 'name'"), false));
                };
                let Some(i) = idx else {
                    return Some((CallToolResult::error("Object preset not found in user library"), false));
                };
                let removed = lib.objects.remove(i);
                Some((CallToolResult::json(&json!({ "deleted_id": removed.id, "name": removed.name, "kind": "object" })), true))
            }
        }
        "library_generator_add_prefab" => {
            if args.get("map_generator_id").is_some() {
                // Handled by mcp_bridge when targeting an open map generator instance.
                return None;
            }
            let Some(prefab) = find_prefab(lib, args).cloned() else {
                return Some((CallToolResult::error("Prefab not found in user library (provide 'prefab_id' or 'prefab_name')"), false));
            };
            let gen_idx = if let Some(id) = args.get("generator_id").and_then(|v| v.as_u64()) {
                lib.generators.iter().position(|g| g.id == id)
            } else if let Some(name) = args.get("generator_name").and_then(|v| v.as_str()) {
                lib.generators.iter().position(|g| g.name.eq_ignore_ascii_case(name))
            } else {
                return Some((CallToolResult::error("Provide 'generator_id', 'generator_name', or 'map_generator_id'"), false));
            };
            let Some(gi) = gen_idx else {
                return Some((CallToolResult::error("Generator not found in user library"), false));
            };
            let GeneratorKind::Town(town) = &mut lib.generators[gi].kind else {
                return Some((CallToolResult::error("Target generator is not a Village/Town/City (Town) generator"), false));
            };
            match apply_prefab_to_town(town, &prefab, args) {
                Ok(summary) => Some((CallToolResult::json(&summary), true)),
                Err(e) => Some((CallToolResult::error(e), false)),
            }
        }
        _ => None,
    }
}

pub fn find_prefab<'a>(lib: &'a Library, args: &Value) -> Option<&'a Prefab> {
    if let Some(id) = args.get("prefab_id").and_then(|v| v.as_u64()) {
        lib.prefabs.iter().find(|p| p.id == id)
    } else if let Some(name) = args.get("prefab_name").and_then(|v| v.as_str()) {
        lib.prefabs.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    } else {
        None
    }
}

pub fn apply_prefab_to_town(
    town: &mut dz_core::town::TownGen,
    prefab: &Prefab,
    args: &Value,
) -> Result<Value, String> {
    town.add_prefab(prefab);
    let Some(idx) = town
        .buildings
        .iter()
        .position(|b| b.prefab.as_ref().is_some_and(|p| p.id == prefab.id))
    else {
        return Err("Failed to attach prefab to Town generator".into());
    };
    if let Some(role_val) = args.get("role") {
        let role: TownRole =
            serde_json::from_value(role_val.clone()).map_err(|e| format!("Invalid 'role': {e}"))?;
        town.set_kind(idx, role, None);
    }
    let role = town.buildings[idx].role;
    if let Some(w) = args.get("weight").and_then(|v| v.as_f64()) {
        town.buildings[idx].weight = (w as f32).clamp(0.1, 100.0);
    }
    let weight = town.buildings[idx].weight;
    let mut removed_models = 0usize;
    if args.get("only_prefabs_for_role").and_then(|v| v.as_bool()).unwrap_or(false) {
        let before = town.buildings.len();
        town.buildings.retain(|b| b.role != role || b.prefab.is_some());
        removed_models = before.saturating_sub(town.buildings.len());
    }
    Ok(json!({
        "added_prefab_id": prefab.id,
        "prefab_name": prefab.name,
        "role": role,
        "weight": weight,
        "removed_non_prefab_models": removed_models,
        "total_buildings": town.buildings.len(),
    }))
}

/// Creates or updates a Prefab in `lib.prefabs`, optionally building items from `from_object_ids`
/// on an open `World`.
pub fn handle_prefab_upsert(
    args: &Value,
    lib: &mut Library,
    world: Option<&dz_core::world::World>,
) -> (CallToolResult, bool) {
    let Some(name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
        return (CallToolResult::error("Missing 'name'"), false);
    };
    let folder = clean_folder(args.get("folder").and_then(|v| v.as_str()).unwrap_or("#prefabs"));
    let place: Option<TownRole> = match args.get("place") {
        Some(v) if !v.is_null() => match serde_json::from_value(v.clone()) {
            Ok(r) => Some(r),
            Err(e) => return (CallToolResult::error(format!("Invalid 'place' TownRole: {e}")), false),
        },
        _ => None,
    };
    let front: TownFront = match args.get("front") {
        Some(v) if !v.is_null() => match serde_json::from_value(v.clone()) {
            Ok(f) => f,
            Err(e) => return (CallToolResult::error(format!("Invalid 'front' TownFront: {e}")), false),
        },
        _ => TownFront::Auto,
    };

    let items: Vec<PrefabItem> = if let Some(ids_arr) = args.get("from_object_ids").and_then(|v| v.as_array()) {
        let Some(w) = world else {
            return (CallToolResult::error("'from_object_ids' requires an open project"), false);
        };
        let mut objs = Vec::new();
        for v in ids_arr {
            if let Some(id) = v.as_u64().map(|n| n as u32) {
                if let Some(o) = w.objects.get(id) {
                    objs.push((w.objects.model_path(o).to_string(), *o));
                }
            }
        }
        if objs.is_empty() {
            return (CallToolResult::error("No matching objects found for 'from_object_ids'"), false);
        }
        Prefab::from_objects(0, name.into(), &objs, &w.height).items
    } else if let Some(arr) = args.get("items").and_then(|v| v.as_array()).filter(|a| !a.is_empty()) {
        let mut out = Vec::with_capacity(arr.len());
        for it in arr {
            let Some(m) = it.get("model").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return (CallToolResult::error("Each prefab item needs a non-empty 'model'"), false);
            };
            let Some(x) = it.get("x").and_then(|v| v.as_f64()).map(|n| n as f32) else {
                return (CallToolResult::error("Each prefab item needs numeric 'x'"), false);
            };
            let Some(z) = it.get("z").and_then(|v| v.as_f64()).map(|n| n as f32) else {
                return (CallToolResult::error("Each prefab item needs numeric 'z'"), false);
            };
            let mut flags = 0u32;
            if it.get("underground").and_then(|v| v.as_bool()).unwrap_or(false) {
                flags |= FLAG_UNDERGROUND;
            }
            if it.get("absolute").and_then(|v| v.as_bool()).unwrap_or(false) {
                flags |= FLAG_ABSOLUTE;
            }
            out.push(PrefabItem {
                model: dz_core::objects::ObjectStore::normalize_path(m),
                x,
                z,
                elevation: it.get("elevation").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                yaw: it.get("yaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                pitch: it.get("pitch").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                roll: it.get("roll").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                scale: (it.get("scale").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32).clamp(0.05, 50.0),
                flags,
            });
        }
        out
    } else {
        return (CallToolResult::error("Provide non-empty 'items' or 'from_object_ids'"), false);
    };

    ensure_folder(lib, &folder);
    let item_count = items.len();
    let (id, updated) = if let Some(existing) = lib.prefabs.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name)) {
        existing.folder = folder.clone();
        existing.place = place;
        existing.front = front;
        existing.items = items;
        (existing.id, true)
    } else {
        let id = new_id();
        lib.prefabs.push(Prefab {
            id,
            name: name.into(),
            folder: folder.clone(),
            place,
            front,
            items,
        });
        (id, false)
    };
    (
        CallToolResult::json(&json!({
            "id": id,
            "name": name,
            "folder": folder,
            "place": place,
            "front": front,
            "item_count": item_count,
            "updated": updated,
        })),
        true,
    )
}

/// Places a prefab from `lib.prefabs` onto `w` at `(x, z)` rotated by `yaw` degrees.
pub fn handle_prefab_place(
    args: &Value,
    lib: &Library,
    w: &mut dz_core::world::World,
) -> crate::tools::CoreToolOutcome {
    let Some(prefab) = find_prefab(lib, args) else {
        return crate::tools::CoreToolOutcome::err(
            "Prefab not found in user library (provide 'prefab_id' or 'prefab_name')",
        );
    };
    let Some(x) = args.get("x").and_then(|v| v.as_f64()).map(|n| n as f32) else {
        return crate::tools::CoreToolOutcome::err("Missing numeric 'x'");
    };
    let Some(z) = args.get("z").and_then(|v| v.as_f64()).map(|n| n as f32) else {
        return crate::tools::CoreToolOutcome::err("Missing numeric 'z'");
    };
    let yaw = args.get("yaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let max_layer = w.object_layers.len().saturating_sub(1) as u16;
    let layer = args
        .get("layer")
        .and_then(|v| v.as_u64())
        .map(|l| (l as u16).min(max_layer))
        .unwrap_or(w.active_layer);

    let placed_pairs = prefab.objects_at(x, z, yaw, &w.height);
    let mut ids = Vec::with_capacity(placed_pairs.len());
    let mut changes = Vec::with_capacity(placed_pairs.len());
    for (model_path, mut obj) in placed_pairs {
        obj.model = w.objects.intern(&model_path);
        obj.set_layer(layer);
        let id = w.objects.insert(obj);
        ids.push(id);
        changes.push((id, None, Some(obj)));
    }
    crate::tools::CoreToolOutcome {
        result: CallToolResult::json(&json!({
            "prefab": prefab.name,
            "placed": ids.len(),
            "ids": ids,
            "x": x,
            "z": z,
            "yaw": yaw,
            "layer": layer,
        })),
        undo: Some((
            format!("MCP: Place prefab '{}'", prefab.name),
            dz_core::edit::Change::Objects(changes),
        )),
        dirty: crate::tools::CoreDirty { objects: !ids.is_empty(), ..Default::default() },
    }
}

/// Helper to return built-in generators (used in tests and fallback paths).
pub fn default_builtins() -> Vec<GeneratorPreset> {
    built_in_generators()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_folder_forest_preset_and_custom_generator_from_builtin() {
        let mut lib = Library::default();
        let builtins = built_in_generators();

        // 1. Create a nested folder
        let (res, dirty) = run_library_tool(
            "library_folder_manage",
            &json!({ "action": "create", "folder": "My Forests/Clearings" }),
            &mut lib,
            &builtins,
        )
        .unwrap();
        assert!(dirty && res.is_error.is_none());
        assert!(lib.library_folders.contains(&"My Forests".to_string()));
        assert!(lib.library_folders.contains(&"My Forests/Clearings".to_string()));

        // 2. Create a custom forest preset for clearings
        let (res, dirty) = run_library_tool(
            "library_forest_preset_upsert",
            &json!({
                "name": "Stump Clearing",
                "density_per_ha": 180.0,
                "folder": "My Forests/Clearings",
                "weights": [
                    { "model": "t_piceaabies_stump", "weight": 60.0 },
                    { "model": "b_corylusavellana_1f", "weight": 40.0 }
                ]
            }),
            &mut lib,
            &builtins,
        )
        .unwrap();
        assert!(dirty && res.is_error.is_none());
        assert_eq!(lib.forest_presets.len(), 1);
        assert_eq!(lib.homes.get("forest:Stump Clearing").map(String::as_str), Some("My Forests/Clearings"));

        // 3. Create a custom Forest generator from built-in using the new preset
        let (res, dirty) = run_library_tool(
            "library_generator_create",
            &json!({
                "name": "Spruce Clearing Generator",
                "builtin": "Forest",
                "folder": "My Forests/Clearings",
                "patch": {
                    "Forest": {
                        "preset": "Stump Clearing"
                    }
                }
            }),
            &mut lib,
            &builtins,
        )
        .unwrap();
        assert!(dirty && res.is_error.is_none());
        assert_eq!(lib.generators.len(), 1);
        assert_eq!(lib.generators[0].folder, "My Forests/Clearings");

        // 4. Rename folder and verify generator moved with it
        let (res, dirty) = run_library_tool(
            "library_folder_manage",
            &json!({ "action": "rename", "folder": "My Forests", "new_folder": "Biomes Custom" }),
            &mut lib,
            &builtins,
        )
        .unwrap();
        assert!(dirty && res.is_error.is_none());
        assert_eq!(lib.generators[0].folder, "Biomes Custom/Clearings");
        assert_eq!(lib.homes.get("forest:Stump Clearing").map(String::as_str), Some("Biomes Custom/Clearings"));
    }

    #[test]
    fn creates_prefab_in_folder_and_attaches_to_town_generator() {
        let mut lib = Library::default();
        let builtins = built_in_generators();

        // 1. Create a prefab in #prefabs/Domy-parcele
        let (res, dirty) = run_library_tool(
            "library_prefab_upsert",
            &json!({
                "name": "Dom Parcela 1",
                "folder": "#prefabs/Domy-parcele",
                "place": "Home",
                "front": "North",
                "items": [
                    { "model": "dz\\structures\\residential\\houses\\house_1w01.p3d", "x": 0.0, "z": 0.0, "yaw": 0.0 },
                    { "model": "dz\\structures\\residential\\misc\\misc_woodpile1.p3d", "x": 6.0, "z": -3.0, "yaw": 90.0 }
                ]
            }),
            &mut lib,
            &builtins,
        )
        .unwrap();
        assert!(dirty && res.is_error.is_none());
        assert_eq!(lib.prefabs.len(), 1);
        assert_eq!(lib.prefabs[0].folder, "#prefabs/Domy-parcele");
        assert_eq!(lib.prefabs[0].place, Some(TownRole::Home));

        // 2. Create a custom Town generator from built-in Village
        let (res, dirty) = run_library_tool(
            "library_generator_create",
            &json!({ "name": "Moja Wioska", "builtin": "Village", "folder": "#generators/Miasta" }),
            &mut lib,
            &builtins,
        )
        .unwrap();
        assert!(dirty && res.is_error.is_none());

        // 3. Attach prefab to the Town generator (and use only prefabs for Home role)
        let (res, dirty) = run_library_tool(
            "library_generator_add_prefab",
            &json!({
                "generator_name": "Moja Wioska",
                "prefab_name": "Dom Parcela 1",
                "role": "Home",
                "only_prefabs_for_role": true
            }),
            &mut lib,
            &builtins,
        )
        .unwrap();
        assert!(dirty && res.is_error.is_none());
        let GeneratorKind::Town(town) = &lib.generators[0].kind else { panic!("expected Town") };
        let home_entries: Vec<_> = town.buildings.iter().filter(|b| b.role == TownRole::Home).collect();
        assert_eq!(home_entries.len(), 1);
        assert!(home_entries[0].prefab.is_some());
    }
}
