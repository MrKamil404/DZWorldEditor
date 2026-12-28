//! Phase 2B MCP tools: map generator instances, non-destructive terrain modifiers,
//! rule-based surface auto-painting, road routes, map export, and PBO build.
use crate::library_tools::json_merge;
use crate::protocol::{CallToolResult, ToolAnnotations, ToolDef};
use crate::tools::{CoreDirty, CoreToolOutcome};
use dz_core::build;
use dz_core::edit::Change;
use dz_core::export::{self, ExportOptions};
use dz_core::gen;
use dz_core::library::{new_id, GenTarget, GeneratorInstance, GeneratorPreset, Library};
use dz_core::model_info::ModelDb;
use dz_core::objects::Obj;
use dz_core::satgen::{self, SatGenSettings, SatGenStyle};
use dz_core::world::{ModMode, ModShape, SurfaceLayer, TerrainModifier, World};
use dz_core::Job;
use serde_json::{json, Value};
use std::path::Path;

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
        // --- Map Generators ---
        tool(
            "generators_list",
            "Lists all generator instances currently attached to the open map (id, name, type, target, object count).",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "generator_attach",
            "Attaches a generator (from your user library by id/name, or from built-in generators by name) to a map target (whole map, shape layer, single shape, road route, or point), and optionally queues it to run immediately in the live editor.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "library_id": { "type": "integer", "minimum": 0, "description": "ID of a custom generator in your library." },
                    "library_name": { "type": "string", "description": "Name of a custom generator in your library." },
                    "builtin": { "type": "string", "description": "Built-in generator name if not using a user library generator." },
                    "name": { "type": "string", "description": "Optional custom instance name on the map." },
                    "target": {
                        "type": "object",
                        "description": "Where the generator applies: { kind: 'map' } | { kind: 'layer', layer: '...' } | { kind: 'shape', layer: '...', index: 0 } | { kind: 'route', id: 123 } | { kind: 'point', x: 100, z: 200 }.",
                        "properties": {
                            "kind": { "type": "string", "enum": ["map", "layer", "shape", "route", "point"] },
                            "layer": { "type": "string" },
                            "index": { "type": "integer", "minimum": 0 },
                            "id": { "type": "integer", "minimum": 0 },
                            "x": { "type": "number" },
                            "z": { "type": "number" }
                        },
                        "required": ["kind"]
                    },
                    "patch": { "type": "object", "description": "Optional JSON patch merged into the instance's `kind` parameters." },
                    "run": { "type": "boolean", "default": true, "description": "Queue the generator to run immediately in the live editor." }
                },
                "required": ["target"]
            }),
        ),
        tool(
            "generator_run",
            "Queues an existing map generator instance to run in the live editor.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 }
                },
                "required": ["id"]
            }),
        ),
        tool(
            "generator_delete",
            "Deletes a generator instance from the map (optionally also deleting the objects it placed) in a single undoable step.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "delete_objects": { "type": "boolean", "default": true }
                },
                "required": ["id"]
            }),
        ),
        tool(
            "generator_inspect",
            "Returns the full JSON configuration of a generator instance attached to the open map (by ID or name).",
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
            "generator_update",
            "Updates an existing generator instance on the open map (rename, change target, or deep-merge a JSON 'patch' into its parameters) and optionally re-runs it immediately, with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string", "description": "Lookup by current name if 'id' is omitted." },
                    "new_name": { "type": "string" },
                    "target": { "type": "object" },
                    "patch": { "type": "object", "description": "JSON object deep-merged into the generator's `kind`." },
                    "run": { "type": "boolean", "default": false }
                }
            }),
        ),
        // --- Terrain & Surfaces ---
        tool(
            "terrain_modifier_add",
            "Adds a non-destructive terrain modifier (circle or rectangle; flatten, offset, fill, or cut) and recomposes the terrain heightmap with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "default": "MCP Modifier" },
                    "shape": { "type": "string", "enum": ["circle", "rect"], "default": "circle" },
                    "mode": { "type": "string", "enum": ["flatten", "offset", "fill", "cut"], "default": "flatten" },
                    "x": { "type": "number" },
                    "z": { "type": "number" },
                    "yaw": { "type": "number", "default": 0.0, "description": "Yaw in degrees (used by rect)." },
                    "radius": { "type": "number", "default": 40.0, "description": "Radius in metres (for circle)." },
                    "half_x": { "type": "number", "default": 30.0, "description": "Half-width X in metres (for rect)." },
                    "half_z": { "type": "number", "default": 30.0, "description": "Half-depth Z in metres (for rect)." },
                    "target": { "type": "number", "description": "Target height in metres (optional; defaults to terrain height at (x, z))." },
                    "amount": { "type": "number", "default": 0.0, "description": "Metres offset added to target or terrain." },
                    "falloff": { "type": "number", "default": 12.0, "description": "Blend distance in metres." }
                },
                "required": ["x", "z"]
            }),
        ),
        tool(
            "terrain_modifier_update",
            "Updates an existing terrain modifier's position, size, target height, amount, falloff, mode, enabled state, or name and recomposes terrain with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string", "description": "Lookup by current name if 'id' is omitted." },
                    "new_name": { "type": "string" },
                    "enabled": { "type": "boolean" },
                    "x": { "type": "number" },
                    "z": { "type": "number" },
                    "yaw": { "type": "number" },
                    "radius": { "type": "number" },
                    "half_x": { "type": "number" },
                    "half_z": { "type": "number" },
                    "mode": { "type": "string", "enum": ["flatten", "offset", "fill", "cut"] },
                    "target": { "type": "number" },
                    "amount": { "type": "number" },
                    "falloff": { "type": "number" }
                }
            }),
        ),
        tool(
            "terrain_modifier_delete",
            "Deletes one or more terrain modifiers by ID, IDs list, or name and recomposes the heightmap with Undo.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "ids": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
                    "name": { "type": "string", "description": "Deletes all modifiers with this exact name (case-insensitive)." }
                }
            }),
        ),
        tool(
            "terrain_modifiers_clear",
            "Removes all terrain modifiers at once (or only those matching an optional name substring / disabled filter) and recomposes terrain with Undo.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "name_contains": { "type": "string", "description": "Optional case-insensitive substring filter." },
                    "only_disabled": { "type": "boolean", "default": false }
                }
            }),
        ),
        tool(
            "terrain_sculpt",
            "Directly sculpts the base heightmap (flatten, smooth, raise, lower, or set_height) inside a circle, rectangle, or along a polyline, with falloff and Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "op": { "type": "string", "enum": ["flatten", "smooth", "raise", "lower", "set_height"], "default": "smooth" },
                    "shape": { "type": "string", "enum": ["circle", "rect", "polyline"], "default": "circle" },
                    "x": { "type": "number" },
                    "z": { "type": "number" },
                    "radius": { "type": "number", "default": 40.0 },
                    "half_x": { "type": "number", "default": 30.0 },
                    "half_z": { "type": "number", "default": 30.0 },
                    "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 } },
                    "width": { "type": "number", "default": 12.0, "description": "Half-width for polyline sculpt." },
                    "falloff": { "type": "number", "default": 10.0 },
                    "target": { "type": "number", "description": "Target height for flatten/set_height (defaults to height at centre)." },
                    "amount": { "type": "number", "default": 2.0, "description": "Metres for raise/lower." },
                    "iterations": { "type": "integer", "minimum": 1, "maximum": 20, "default": 3, "description": "Passes for smooth." }
                },
                "required": ["op"]
            }),
        ),
        tool(
            "surface_auto_paint",
            "Repaints the terrain surface mask using default height/slope rules (with Undo).",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "seed": { "type": "integer", "minimum": 0, "default": 1 }
                }
            }),
        ),
        tool(
            "surface_paint_area",
            "Paints a specific surface layer (by index or name, e.g. 'cp_gravel', 'cp_dirt') onto the surface mask inside a circle or rectangle, with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "surface": { "type": "string", "description": "Surface layer name (case-insensitive substring or exact match)." },
                    "surface_index": { "type": "integer", "minimum": 0 },
                    "shape": { "type": "string", "enum": ["circle", "rect"], "default": "circle" },
                    "x": { "type": "number" },
                    "z": { "type": "number" },
                    "radius": { "type": "number", "default": 25.0 },
                    "half_x": { "type": "number", "default": 20.0 },
                    "half_z": { "type": "number", "default": 20.0 },
                    "yaw": { "type": "number", "default": 0.0 }
                },
                "required": ["x", "z"]
            }),
        ),
        tool(
            "surface_paint_shape",
            "Paints a specific surface layer (by index or name) inside an existing polygon shape (or all polygons on a shape layer), respecting polygon holes, with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "surface": { "type": "string", "description": "Surface layer name (e.g. 'cp_gravel', 'cp_dirt')." },
                    "surface_index": { "type": "integer", "minimum": 0 },
                    "layer": { "type": "integer", "minimum": 0, "description": "Shape layer index." },
                    "index": { "type": "integer", "minimum": 0, "description": "Shape index within the layer; omit to paint all polygons in that shape layer." }
                },
                "required": ["layer"]
            }),
        ),
        tool(
            "surface_layer_manage",
            "Adds, renames, updates texture/material/color, reorders, or removes a surface layer in the project, with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["add", "update", "move", "delete"] },
                    "index": { "type": "integer", "minimum": 0 },
                    "to_index": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string" },
                    "texture": { "type": "string" },
                    "material": { "type": "string" },
                    "color": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 255 }, "minItems": 3, "maxItems": 3 }
                },
                "required": ["action"]
            }),
        ),
        tool(
            "satellite_update",
            "Regenerates the satellite image from the current surface mask (style: 'colours', 'textures', 'chernarus', 'livonia', 'sakhal') so new painted villages, fields, and surfaces appear on the satellite.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "style": { "type": "string", "enum": ["colours", "textures", "chernarus", "livonia", "sakhal"], "default": "textures" },
                    "size": { "type": "integer", "minimum": 512, "maximum": 8192, "description": "Optional satellite resolution in pixels (defaults to current satellite size or mask size)." }
                }
            }),
        ),
        // --- Roads ---
        tool(
            "roads_list",
            "Lists all road routes (game road pieces) and generated road network edges on the map.",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "road_create",
            "Creates and fits a new road route along waypoints [[x, z], ...] using a road family (e.g. 'asf2', 'asf3', 'grav', 'mud', 'path'), optionally grading terrain under it.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "points": {
                        "type": "array",
                        "minItems": 2,
                        "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                    },
                    "family": { "type": "string", "default": "asf2", "description": "Road family, e.g. 'asf2', 'asf3', 'grav', 'mud', 'path'." },
                    "terrain_route": { "type": "boolean", "default": true },
                    "grade": { "type": "boolean", "default": true, "description": "Flatten/grade terrain under the road." }
                },
                "required": ["points"]
            }),
        ),
        tool(
            "road_update",
            "Updates an existing road route's waypoints, family, or name and refits its road pieces in the live editor.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "points": {
                        "type": "array",
                        "minItems": 2,
                        "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                    },
                    "family": { "type": "string" },
                    "name": { "type": "string" }
                },
                "required": ["id"]
            }),
        ),
        tool(
            "road_flatten_terrain",
            "Enables and runs 'Terrain under the road' grading along an existing road route by ID.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 },
                    "grade_width": { "type": "number", "minimum": 1.0 },
                    "grade_falloff": { "type": "number", "minimum": 0.0 }
                },
                "required": ["id"]
            }),
        ),
        tool(
            "road_delete",
            "Deletes a road route by ID (and its placed road piece objects) with Undo.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "minimum": 0 }
                },
                "required": ["id"]
            }),
        ),
        // --- Export & Build ---
        tool(
            "map_export",
            "Exports the map to the work drive (P:\\<map_id>): layers, WRP world, configs, and/or Terrain Builder source files. Requires Full permission mode.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "layers": { "type": "boolean", "default": true },
                    "world": { "type": "boolean", "default": true },
                    "config": { "type": "boolean", "default": true },
                    "source": { "type": "boolean", "default": false }
                }
            }),
        ),
        tool(
            "map_build_pbo",
            "Packs and binarises the exported map into PBOs using DayZ Tools AddonBuilder and returns logs/warnings. Requires Full permission mode.",
            false,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
    ]
}

fn parse_target(v: &Value) -> Result<GenTarget, String> {
    let Some(kind) = v.get("kind").and_then(|x| x.as_str()) else {
        return Err("Missing 'target.kind'".into());
    };
    match kind {
        "map" => Ok(GenTarget::Map),
        "layer" => {
            let layer = v.get("layer").and_then(|x| x.as_str()).unwrap_or("").trim();
            if layer.is_empty() {
                return Err("target.kind='layer' requires 'target.layer'".into());
            }
            Ok(GenTarget::Layer(layer.into()))
        }
        "shape" => {
            let layer = v.get("layer").and_then(|x| x.as_str()).unwrap_or("").trim();
            let index = v.get("index").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            if layer.is_empty() {
                return Err("target.kind='shape' requires 'target.layer'".into());
            }
            Ok(GenTarget::Shape { layer: layer.into(), index })
        }
        "route" => {
            let Some(id) = v.get("id").and_then(|x| x.as_u64()) else {
                return Err("target.kind='route' requires 'target.id'".into());
            };
            Ok(GenTarget::Route(id))
        }
        "point" => {
            let Some(x) = v.get("x").and_then(|x| x.as_f64()).map(|n| n as f32) else {
                return Err("target.kind='point' requires 'target.x'".into());
            };
            let Some(z) = v.get("z").and_then(|x| x.as_f64()).map(|n| n as f32) else {
                return Err("target.kind='point' requires 'target.z'".into());
            };
            Ok(GenTarget::Point([x, z]))
        }
        other => Err(format!("Unknown target.kind '{other}'")),
    }
}

fn target_to_json(t: &GenTarget) -> Value {
    match t {
        GenTarget::Map => json!({ "kind": "map" }),
        GenTarget::Layer(l) => json!({ "kind": "layer", "layer": l }),
        GenTarget::Shape { layer, index } => json!({ "kind": "shape", "layer": layer, "index": index }),
        GenTarget::Route(id) => json!({ "kind": "route", "id": id }),
        GenTarget::Point([x, z]) => json!({ "kind": "point", "x": x, "z": z }),
    }
}

/// Runs Phase 2B tools against `World` (and `Library`/`builtins` when attaching generators).
/// Returns `(outcome, Option<queue_generator_id>, height_changed, mask_changed)`.
pub struct Phase2Outcome {
    pub core: CoreToolOutcome,
    pub queue_generator: Option<u64>,
    pub height_changed: bool,
    pub mask_changed: bool,
    pub satellite_changed: bool,
    pub layers_changed: bool,
}

fn resolve_surface_index(args: &Value, w: &World) -> Result<u8, String> {
    if let Some(i) = args.get("surface_index").and_then(|v| v.as_u64()) {
        let idx = i as usize;
        if idx >= w.layers.len() {
            return Err(format!("surface_index {idx} out of range (0..{})", w.layers.len()));
        }
        return Ok(idx as u8);
    }
    let Some(name) = args.get("surface").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
        return Err("Provide 'surface' (name) or 'surface_index'".into());
    };
    let lower = name.to_ascii_lowercase();
    w.layers
        .iter()
        .position(|l| l.name.eq_ignore_ascii_case(name))
        .or_else(|| w.layers.iter().position(|l| l.name.to_ascii_lowercase().contains(&lower)))
        .or_else(|| w.layers.iter().position(|l| l.texture.to_ascii_lowercase().contains(&lower)))
        .map(|i| i as u8)
        .ok_or_else(|| format!("No surface layer matching '{name}'"))
}

fn dist_to_segment(px: f32, pz: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dz = b[1] - a[1];
    let len2 = dx * dx + dz * dz;
    if len2 < 1e-6 {
        return (px - a[0]).hypot(pz - a[1]);
    }
    let t = (((px - a[0]) * dx + (pz - a[1]) * dz) / len2).clamp(0.0, 1.0);
    let cx = a[0] + t * dx;
    let cz = a[1] + t * dz;
    (px - cx).hypot(pz - cz)
}

pub fn run_phase2_tool(
    name: &str,
    args: &Value,
    w: &mut World,
    lib: &Library,
    builtins: &[GeneratorPreset],
    db: &ModelDb,
    tools_paths: &build::ToolPaths,
) -> Option<Phase2Outcome> {
    let wrap = |core: CoreToolOutcome| Phase2Outcome {
        core,
        queue_generator: None,
        height_changed: false,
        mask_changed: false,
        satellite_changed: false,
        layers_changed: false,
    };
    match name {
        "generators_list" => {
            let items: Vec<Value> = w
                .generators
                .iter()
                .map(|g| {
                    json!({
                        "id": g.id,
                        "name": g.name,
                        "type": g.kind.type_name(),
                        "target": target_to_json(&g.target),
                        "object_count": g.objects.len(),
                        "has_terrain_modifier": g.modifier.is_some(),
                        "has_mask_modifier": g.mask_modifier.is_some(),
                        "has_sat_modifier": g.sat_modifier.is_some(),
                    })
                })
                .collect();
            Some(wrap(CoreToolOutcome::ok(CallToolResult::json(&json!({ "generators": items })))))
        }
        "generator_attach" => {
            let target = match args.get("target").ok_or_else(|| "Missing 'target'".to_string()).and_then(parse_target) {
                Ok(t) => t,
                Err(e) => return Some(wrap(CoreToolOutcome::err(e))),
            };
            let source: Option<&GeneratorPreset> = if let Some(id) = args.get("library_id").and_then(|v| v.as_u64()) {
                lib.generators.iter().find(|g| g.id == id)
            } else if let Some(lname) = args.get("library_name").and_then(|v| v.as_str()) {
                lib.generators.iter().find(|g| g.name.eq_ignore_ascii_case(lname))
            } else if let Some(bname) = args.get("builtin").and_then(|v| v.as_str()) {
                let lower = bname.to_ascii_lowercase();
                builtins
                    .iter()
                    .find(|g| g.name.eq_ignore_ascii_case(bname))
                    .or_else(|| builtins.iter().find(|g| g.name.to_ascii_lowercase().contains(&lower)))
            } else {
                return Some(wrap(CoreToolOutcome::err(
                    "Provide 'library_id', 'library_name', or 'builtin'",
                )));
            };
            let Some(preset) = source else {
                return Some(wrap(CoreToolOutcome::err("Matching generator preset not found")));
            };
            let mut kind = preset.kind.clone();
            if let Some(patch) = args.get("patch") {
                let mut kv = match serde_json::to_value(&kind) {
                    Ok(v) => v,
                    Err(e) => return Some(wrap(CoreToolOutcome::err(format!("Serialize kind failed: {e}")))),
                };
                json_merge(&mut kv, patch);
                kind = match serde_json::from_value(kv) {
                    Ok(k) => k,
                    Err(e) => return Some(wrap(CoreToolOutcome::err(format!("Invalid 'patch': {e}")))),
                };
            }
            let inst_name = args
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&preset.name)
                .to_string();
            let before = w.generators.clone();
            let id = new_id();
            w.generators.push(GeneratorInstance {
                id,
                name: inst_name.clone(),
                kind,
                target: target.clone(),
                objects: Vec::new(),
                modifier: None,
                removed: Vec::new(),
                mask_modifier: None,
                sat_modifier: None,
                holes: Vec::new(),
                courses: Vec::new(),
                river_modifier: None,
                ponds: Vec::new(),
                routes: Vec::new(),
                net_roads: Vec::new(),
            });
            let run = args.get("run").and_then(|v| v.as_bool()).unwrap_or(true);
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({
                        "id": id,
                        "name": inst_name,
                        "target": target_to_json(&target),
                        "queued_to_run": run,
                    })),
                    undo: Some((format!("MCP: Attach generator '{inst_name}'"), Change::Generators(before))),
                    dirty: CoreDirty { meta: true, ..Default::default() },
                },
                queue_generator: run.then_some(id),
                height_changed: false,
                mask_changed: false,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "generator_inspect" => {
            let found = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                w.generators.iter().find(|g| g.id == id)
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                w.generators.iter().find(|g| g.name.eq_ignore_ascii_case(name))
            } else {
                return Some(wrap(CoreToolOutcome::err("Provide 'id' or 'name'")));
            };
            match found {
                Some(g) => Some(wrap(CoreToolOutcome::ok(CallToolResult::json(&json!({
                    "id": g.id,
                    "name": g.name,
                    "type": g.kind.type_name(),
                    "target": target_to_json(&g.target),
                    "object_count": g.objects.len(),
                    "kind": g.kind,
                }))))),
                None => Some(wrap(CoreToolOutcome::err("Map generator not found"))),
            }
        }
        "generator_update" => {
            let idx = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                w.generators.iter().position(|g| g.id == id)
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                w.generators.iter().position(|g| g.name.eq_ignore_ascii_case(name))
            } else {
                return Some(wrap(CoreToolOutcome::err("Provide 'id' or 'name'")));
            };
            let Some(i) = idx else {
                return Some(wrap(CoreToolOutcome::err("Map generator not found")));
            };
            let before = w.generators.clone();
            if let Some(new_name) = args.get("new_name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                w.generators[i].name = new_name.into();
            }
            if let Some(tv) = args.get("target") {
                match parse_target(tv) {
                    Ok(t) => w.generators[i].target = t,
                    Err(e) => return Some(wrap(CoreToolOutcome::err(e))),
                }
            }
            if let Some(patch) = args.get("patch") {
                let mut kv = match serde_json::to_value(&w.generators[i].kind) {
                    Ok(v) => v,
                    Err(e) => return Some(wrap(CoreToolOutcome::err(format!("Serialize kind failed: {e}")))),
                };
                json_merge(&mut kv, patch);
                match serde_json::from_value(kv) {
                    Ok(k) => w.generators[i].kind = k,
                    Err(e) => return Some(wrap(CoreToolOutcome::err(format!("Invalid 'patch': {e}")))),
                }
            }
            let id = w.generators[i].id;
            let name = w.generators[i].name.clone();
            let target = target_to_json(&w.generators[i].target);
            let run = args.get("run").and_then(|v| v.as_bool()).unwrap_or(false);
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({ "id": id, "name": name, "target": target, "queued_to_run": run })),
                    undo: Some((format!("MCP: Update generator '{name}'"), Change::Generators(before))),
                    dirty: CoreDirty { meta: true, ..Default::default() },
                },
                queue_generator: run.then_some(id),
                height_changed: false,
                mask_changed: false,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "generator_delete" => {
            let Some(id) = args.get("id").and_then(|v| v.as_u64()) else {
                return Some(wrap(CoreToolOutcome::err("Missing 'id'")));
            };
            let Some(idx) = w.generators.iter().position(|g| g.id == id) else {
                return Some(wrap(CoreToolOutcome::err(format!("Generator {id} not found"))));
            };
            let delete_objects = args.get("delete_objects").and_then(|v| v.as_bool()).unwrap_or(true);
            let before_gens = w.generators.clone();
            let removed = w.generators.remove(idx);
            let mut changes = vec![Change::Generators(before_gens)];
            let mut deleted_objs = 0usize;
            if delete_objects && !removed.objects.is_empty() {
                let rem = w.objects.remove_many(&removed.objects);
                deleted_objs = rem.len();
                let obj_changes: Vec<(u32, Option<Obj>, Option<Obj>)> =
                    rem.into_iter().map(|(oid, o)| (oid, Some(o), None)).collect();
                changes.push(Change::Objects(obj_changes));
            }
            Some(wrap(CoreToolOutcome {
                result: CallToolResult::json(&json!({
                    "deleted_id": id,
                    "name": removed.name,
                    "deleted_objects": deleted_objs,
                })),
                undo: Some((format!("MCP: Delete generator '{}'", removed.name), Change::Group(changes))),
                dirty: CoreDirty { meta: true, objects: deleted_objs > 0, ..Default::default() },
            }))
        }
        "terrain_modifier_add" => {
            let Some(x) = args.get("x").and_then(|v| v.as_f64()).map(|v| v as f32) else {
                return Some(wrap(CoreToolOutcome::err("Missing 'x'")));
            };
            let Some(z) = args.get("z").and_then(|v| v.as_f64()).map(|v| v as f32) else {
                return Some(wrap(CoreToolOutcome::err("Missing 'z'")));
            };
            let mod_name = args
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("MCP Modifier")
                .to_string();
            let shape = match args.get("shape").and_then(|v| v.as_str()) {
                Some("rect") => ModShape::Rect {
                    half_x: args.get("half_x").and_then(|v| v.as_f64()).unwrap_or(30.0).max(1.0) as f32,
                    half_z: args.get("half_z").and_then(|v| v.as_f64()).unwrap_or(30.0).max(1.0) as f32,
                },
                _ => ModShape::Circle {
                    radius: args.get("radius").and_then(|v| v.as_f64()).unwrap_or(40.0).max(1.0) as f32,
                },
            };
            let mode = match args.get("mode").and_then(|v| v.as_str()) {
                Some("offset") => ModMode::Offset,
                Some("fill") => ModMode::Fill,
                Some("cut") => ModMode::Cut,
                _ => ModMode::Flatten,
            };
            let yaw = args.get("yaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let target = args.get("target").and_then(|v| v.as_f64()).map(|v| v as f32);
            let amount = args.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let falloff = args.get("falloff").and_then(|v| v.as_f64()).unwrap_or(12.0).max(0.0) as f32;

            let before = w.modifiers.clone();
            let id = new_id();
            w.modifiers.push(TerrainModifier {
                id,
                name: mod_name.clone(),
                enabled: true,
                x,
                z,
                yaw,
                shape,
                mode,
                target,
                amount,
                falloff,
                attached: None,
                follow: false,
            });
            w.recompose(None);
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({ "id": id, "name": mod_name, "x": x, "z": z })),
                    undo: Some((format!("MCP: Add terrain modifier '{mod_name}'"), Change::Modifiers(before))),
                    dirty: CoreDirty { meta: true, ..Default::default() },
                },
                queue_generator: None,
                height_changed: true,
                mask_changed: false,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "terrain_modifier_update" => {
            let idx = if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                w.modifiers.iter().position(|m| m.id == id)
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                w.modifiers.iter().position(|m| m.name.eq_ignore_ascii_case(name))
            } else {
                return Some(wrap(CoreToolOutcome::err("Provide 'id' or 'name'")));
            };
            let Some(i) = idx else {
                return Some(wrap(CoreToolOutcome::err("Terrain modifier not found")));
            };
            let before = w.modifiers.clone();
            let m = &mut w.modifiers[i];
            if let Some(s) = args.get("new_name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                m.name = s.into();
            }
            if let Some(en) = args.get("enabled").and_then(|v| v.as_bool()) {
                m.enabled = en;
            }
            if let Some(x) = args.get("x").and_then(|v| v.as_f64()) {
                m.x = x as f32;
            }
            if let Some(z) = args.get("z").and_then(|v| v.as_f64()) {
                m.z = z as f32;
            }
            if let Some(yaw) = args.get("yaw").and_then(|v| v.as_f64()) {
                m.yaw = yaw as f32;
            }
            if let Some(r) = args.get("radius").and_then(|v| v.as_f64()) {
                m.shape = ModShape::Circle { radius: (r as f32).max(1.0) };
            } else if args.get("half_x").is_some() || args.get("half_z").is_some() {
                let (cur_hx, cur_hz) = match m.shape {
                    ModShape::Rect { half_x, half_z } => (half_x, half_z),
                    _ => (30.0, 30.0),
                };
                m.shape = ModShape::Rect {
                    half_x: args.get("half_x").and_then(|v| v.as_f64()).map(|n| n as f32).unwrap_or(cur_hx).max(1.0),
                    half_z: args.get("half_z").and_then(|v| v.as_f64()).map(|n| n as f32).unwrap_or(cur_hz).max(1.0),
                };
            }
            if let Some(mode) = args.get("mode").and_then(|v| v.as_str()) {
                m.mode = match mode {
                    "offset" => ModMode::Offset,
                    "fill" => ModMode::Fill,
                    "cut" => ModMode::Cut,
                    _ => ModMode::Flatten,
                };
            }
            if let Some(t) = args.get("target") {
                m.target = t.as_f64().map(|n| n as f32);
            }
            if let Some(a) = args.get("amount").and_then(|v| v.as_f64()) {
                m.amount = a as f32;
            }
            if let Some(f) = args.get("falloff").and_then(|v| v.as_f64()) {
                m.falloff = (f as f32).max(0.0);
            }
            let id = m.id;
            let mname = m.name.clone();
            w.recompose(None);
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({ "updated": true, "id": id, "name": mname })),
                    undo: Some((format!("MCP: Update terrain modifier '{mname}'"), Change::Modifiers(before))),
                    dirty: CoreDirty { meta: true, ..Default::default() },
                },
                queue_generator: None,
                height_changed: true,
                mask_changed: false,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "terrain_modifier_delete" => {
            let before = w.modifiers.clone();
            let before_len = w.modifiers.len();
            if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                w.modifiers.retain(|m| m.id != id);
            } else if let Some(ids) = args.get("ids").and_then(|v| v.as_array()) {
                let set: std::collections::HashSet<u64> = ids.iter().filter_map(|v| v.as_u64()).collect();
                w.modifiers.retain(|m| !set.contains(&m.id));
            } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                w.modifiers.retain(|m| !m.name.eq_ignore_ascii_case(name));
            } else {
                return Some(wrap(CoreToolOutcome::err("Provide 'id', 'ids', or 'name'")));
            }
            let removed = before_len.saturating_sub(w.modifiers.len());
            if removed > 0 {
                w.recompose(None);
            }
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({ "deleted": removed, "remaining": w.modifiers.len() })),
                    undo: (removed > 0).then(|| (format!("MCP: Delete {removed} terrain modifier(s)"), Change::Modifiers(before))),
                    dirty: CoreDirty { meta: removed > 0, ..Default::default() },
                },
                queue_generator: None,
                height_changed: removed > 0,
                mask_changed: false,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "terrain_modifiers_clear" => {
            let before = w.modifiers.clone();
            let before_len = w.modifiers.len();
            let sub = args.get("name_contains").and_then(|v| v.as_str()).map(|s| s.to_ascii_lowercase());
            let only_disabled = args.get("only_disabled").and_then(|v| v.as_bool()).unwrap_or(false);
            w.modifiers.retain(|m| {
                let name_match = sub.as_ref().is_none_or(|s| m.name.to_ascii_lowercase().contains(s));
                let dis_match = !only_disabled || !m.enabled;
                !(name_match && dis_match)
            });
            let removed = before_len.saturating_sub(w.modifiers.len());
            if removed > 0 {
                w.recompose(None);
            }
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({ "cleared": removed, "remaining": w.modifiers.len() })),
                    undo: (removed > 0).then(|| (format!("MCP: Clear {removed} terrain modifier(s)"), Change::Modifiers(before))),
                    dirty: CoreDirty { meta: removed > 0, ..Default::default() },
                },
                queue_generator: None,
                height_changed: removed > 0,
                mask_changed: false,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "terrain_sculpt" => {
            let op = args.get("op").and_then(|v| v.as_str()).unwrap_or("smooth");
            let shape = args.get("shape").and_then(|v| v.as_str()).unwrap_or("circle");
            let falloff = args.get("falloff").and_then(|v| v.as_f64()).unwrap_or(10.0).max(0.0) as f32;
            let amount = args.get("amount").and_then(|v| v.as_f64()).unwrap_or(2.0) as f32;
            let iterations = args.get("iterations").and_then(|v| v.as_u64()).unwrap_or(3).clamp(1, 20) as usize;

            let (cx, cz, radius, hx, hz, poly): (f32, f32, f32, f32, f32, Vec<[f32; 2]>) = if shape == "polyline" {
                let Some(pts) = args.get("points").and_then(|v| v.as_array()).filter(|a| a.len() >= 2) else {
                    return Some(wrap(CoreToolOutcome::err("shape='polyline' requires 'points' (>=2)")));
                };
                let mut v = Vec::with_capacity(pts.len());
                for p in pts {
                    let Some(a) = p.as_array().filter(|a| a.len() == 2) else {
                        return Some(wrap(CoreToolOutcome::err("Each point must be [x, z]")));
                    };
                    v.push([a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32]);
                }
                let width = args.get("width").and_then(|v| v.as_f64()).unwrap_or(12.0).max(1.0) as f32;
                (v[0][0], v[0][1], width, width, width, v)
            } else {
                let Some(x) = args.get("x").and_then(|v| v.as_f64()).map(|n| n as f32) else {
                    return Some(wrap(CoreToolOutcome::err("Missing 'x'")));
                };
                let Some(z) = args.get("z").and_then(|v| v.as_f64()).map(|n| n as f32) else {
                    return Some(wrap(CoreToolOutcome::err("Missing 'z'")));
                };
                let r = args.get("radius").and_then(|v| v.as_f64()).unwrap_or(40.0).max(1.0) as f32;
                let hx = args.get("half_x").and_then(|v| v.as_f64()).unwrap_or(30.0).max(1.0) as f32;
                let hz = args.get("half_z").and_then(|v| v.as_f64()).unwrap_or(30.0).max(1.0) as f32;
                (x, z, r, hx, hz, Vec::new())
            };

            let target = args
                .get("target")
                .and_then(|v| v.as_f64())
                .map(|n| n as f32)
                .unwrap_or_else(|| w.base.sample(cx, cz));

            let (min_x, min_z, max_x, max_z) = if shape == "polyline" {
                let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for p in &poly {
                    x0 = x0.min(p[0]);
                    z0 = z0.min(p[1]);
                    x1 = x1.max(p[0]);
                    z1 = z1.max(p[1]);
                }
                let pad = radius + falloff;
                (x0 - pad, z0 - pad, x1 + pad, z1 + pad)
            } else if shape == "rect" {
                (cx - hx - falloff, cz - hz - falloff, cx + hx + falloff, cz + hz + falloff)
            } else {
                (cx - radius - falloff, cz - radius - falloff, cx + radius + falloff, cz + radius + falloff)
            };

            let before = w.base.data.clone();
            let cell = w.base.cell;
            let cols = w.base.cols;
            let rows = w.base.rows;
            let i0 = ((min_x / cell).floor().max(0.0) as usize).min(cols.saturating_sub(1));
            let i1 = ((max_x / cell).ceil().max(0.0) as usize).min(cols.saturating_sub(1));
            let j0 = ((min_z / cell).floor().max(0.0) as usize).min(rows.saturating_sub(1));
            let j1 = ((max_z / cell).ceil().max(0.0) as usize).min(rows.saturating_sub(1));

            let weight_at = |wx: f32, wz: f32| -> f32 {
                let d_out = if shape == "polyline" {
                    let mut d = f32::MAX;
                    for seg in poly.windows(2) {
                        d = d.min(dist_to_segment(wx, wz, seg[0], seg[1]));
                    }
                    (d - radius).max(0.0)
                } else if shape == "rect" {
                    let dx = ((wx - cx).abs() - hx).max(0.0);
                    let dz = ((wz - cz).abs() - hz).max(0.0);
                    dx.hypot(dz)
                } else {
                    ((wx - cx).hypot(wz - cz) - radius).max(0.0)
                };
                if d_out <= 0.0 {
                    1.0
                } else if falloff > 1e-3 && d_out < falloff {
                    let t = 1.0 - d_out / falloff;
                    t * t * (3.0 - 2.0 * t)
                } else {
                    0.0
                }
            };

            let mut touched = 0usize;
            if op == "smooth" {
                for _ in 0..iterations {
                    let prev = w.base.data.clone();
                    for j in j0..=j1 {
                        for i in i0..=i1 {
                            let wt = weight_at(i as f32 * cell, j as f32 * cell);
                            if wt <= 0.0 {
                                continue;
                            }
                            let mut sum = 0.0f32;
                            let mut cnt = 0.0f32;
                            for dj in -1i32..=1 {
                                for di in -1i32..=1 {
                                    let ni = (i as i32 + di).clamp(0, cols as i32 - 1) as usize;
                                    let nj = (j as i32 + dj).clamp(0, rows as i32 - 1) as usize;
                                    sum += prev[nj * cols + ni];
                                    cnt += 1.0;
                                }
                            }
                            let avg = sum / cnt;
                            let cur = prev[j * cols + i];
                            w.base.data[j * cols + i] = cur + (avg - cur) * wt;
                            touched += 1;
                        }
                    }
                }
            } else {
                for j in j0..=j1 {
                    for i in i0..=i1 {
                        let wt = weight_at(i as f32 * cell, j as f32 * cell);
                        if wt <= 0.0 {
                            continue;
                        }
                        let cur = w.base.data[j * cols + i];
                        let next = match op {
                            "flatten" | "set_height" => cur + (target - cur) * wt,
                            "raise" => cur + amount * wt,
                            "lower" => cur - amount * wt,
                            _ => cur,
                        };
                        w.base.data[j * cols + i] = next;
                        touched += 1;
                    }
                }
            }
            w.recompose(None);
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({ "op": op, "shape": shape, "vertices_modified": touched })),
                    undo: Some((format!("MCP: Terrain sculpt ({op})"), Change::WholeHeight(before))),
                    dirty: CoreDirty::default(),
                },
                queue_generator: None,
                height_changed: true,
                mask_changed: false,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "surface_auto_paint" => {
            let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(1);
            let before = w.mask.data.clone();
            let rules = gen::default_paint_rules(w);
            let job = Job::default();
            w.mask.data = gen::auto_paint(w, &rules, seed, None, &Default::default(), &job);
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({
                        "painted": true,
                        "rules_applied": rules.len(),
                        "seed": seed,
                    })),
                    undo: Some(("MCP: Auto-paint surfaces".into(), Change::WholeMask(before))),
                    dirty: CoreDirty::default(),
                },
                queue_generator: None,
                height_changed: false,
                mask_changed: true,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "surface_paint_area" => {
            let surf = match resolve_surface_index(args, w) {
                Ok(s) => s,
                Err(e) => return Some(wrap(CoreToolOutcome::err(e))),
            };
            let Some(cx) = args.get("x").and_then(|v| v.as_f64()).map(|n| n as f32) else {
                return Some(wrap(CoreToolOutcome::err("Missing 'x'")));
            };
            let Some(cz) = args.get("z").and_then(|v| v.as_f64()).map(|n| n as f32) else {
                return Some(wrap(CoreToolOutcome::err("Missing 'z'")));
            };
            let shape = args.get("shape").and_then(|v| v.as_str()).unwrap_or("circle");
            let radius = args.get("radius").and_then(|v| v.as_f64()).unwrap_or(25.0).max(0.5) as f32;
            let hx = args.get("half_x").and_then(|v| v.as_f64()).unwrap_or(20.0).max(0.5) as f32;
            let hz = args.get("half_z").and_then(|v| v.as_f64()).unwrap_or(20.0).max(0.5) as f32;
            let yaw = (args.get("yaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32).to_radians();
            let (sy, cy) = yaw.sin_cos();

            let before = w.mask.data.clone();
            let mw = w.mask.width;
            let mh = w.mask.height;
            let size = w.height.width_m().max(1.0);
            let reach = if shape == "rect" { hx.hypot(hz) } else { radius };
            let px0 = (((cx - reach) / size * mw as f32).floor().max(0.0) as usize).min(mw.saturating_sub(1));
            let px1 = (((cx + reach) / size * mw as f32).ceil().max(0.0) as usize).min(mw.saturating_sub(1));
            let pz0 = (((size - (cz + reach)) / size * mh as f32).floor().max(0.0) as usize).min(mh.saturating_sub(1));
            let pz1 = (((size - (cz - reach)) / size * mh as f32).ceil().max(0.0) as usize).min(mh.saturating_sub(1));

            let mut painted = 0usize;
            for py in pz0..=pz1 {
                let wz = size * (1.0 - (py as f32 + 0.5) / mh as f32);
                for px in px0..=px1 {
                    let wx = size * ((px as f32 + 0.5) / mw as f32);
                    let inside = if shape == "rect" {
                        let dx = wx - cx;
                        let dz = wz - cz;
                        let lx = dx * cy - dz * sy;
                        let lz = dx * sy + dz * cy;
                        lx.abs() <= hx && lz.abs() <= hz
                    } else {
                        (wx - cx).hypot(wz - cz) <= radius
                    };
                    if inside {
                        w.mask.data[py * mw + px] = surf;
                        painted += 1;
                    }
                }
            }
            let surf_name = w.layers.get(surf as usize).map(|l| l.name.clone()).unwrap_or_default();
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({ "surface": surf_name, "surface_index": surf, "pixels_painted": painted })),
                    undo: (painted > 0).then(|| (format!("MCP: Paint surface '{surf_name}'"), Change::WholeMask(before))),
                    dirty: CoreDirty::default(),
                },
                queue_generator: None,
                height_changed: false,
                mask_changed: painted > 0,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "surface_paint_shape" => {
            let surf = match resolve_surface_index(args, w) {
                Ok(s) => s,
                Err(e) => return Some(wrap(CoreToolOutcome::err(e))),
            };
            let Some(layer_idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return Some(wrap(CoreToolOutcome::err("Missing 'layer'")));
            };
            let Some(slayer) = w.shape_layers.get(layer_idx) else {
                return Some(wrap(CoreToolOutcome::err(format!("Shape layer {layer_idx} out of range"))));
            };
            let shapes: Vec<dz_core::shapes::MapShape> = if let Some(si) = args.get("index").and_then(|v| v.as_u64()).map(|n| n as usize) {
                match slayer.shapes.get(si) {
                    Some(s) if s.kind == dz_core::shapes::ShapeKind::Polygon => vec![s.clone()],
                    Some(_) => return Some(wrap(CoreToolOutcome::err("Target shape is not a polygon"))),
                    None => return Some(wrap(CoreToolOutcome::err(format!("Shape index {si} out of range")))),
                }
            } else {
                slayer
                    .shapes
                    .iter()
                    .filter(|s| s.kind == dz_core::shapes::ShapeKind::Polygon)
                    .cloned()
                    .collect()
            };
            if shapes.is_empty() {
                return Some(wrap(CoreToolOutcome::err("No polygon shapes found to paint")));
            }
            let before = w.mask.data.clone();
            let mw = w.mask.width;
            let mh = w.mask.height;
            let size = w.height.width_m().max(1.0);
            let mut painted = 0usize;
            for shape in &shapes {
                let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for p in &shape.points {
                    x0 = x0.min(p[0]);
                    z0 = z0.min(p[1]);
                    x1 = x1.max(p[0]);
                    z1 = z1.max(p[1]);
                }
                let px0 = ((x0 / size * mw as f32).floor().max(0.0) as usize).min(mw.saturating_sub(1));
                let px1 = ((x1 / size * mw as f32).ceil().max(0.0) as usize).min(mw.saturating_sub(1));
                let pz0 = (((size - z1) / size * mh as f32).floor().max(0.0) as usize).min(mh.saturating_sub(1));
                let pz1 = (((size - z0) / size * mh as f32).ceil().max(0.0) as usize).min(mh.saturating_sub(1));
                for py in pz0..=pz1 {
                    let wz = size * (1.0 - (py as f32 + 0.5) / mh as f32);
                    for px in px0..=px1 {
                        let wx = size * ((px as f32 + 0.5) / mw as f32);
                        if shape.contains(wx, wz) {
                            w.mask.data[py * mw + px] = surf;
                            painted += 1;
                        }
                    }
                }
            }
            let surf_name = w.layers.get(surf as usize).map(|l| l.name.clone()).unwrap_or_default();
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({
                        "surface": surf_name,
                        "surface_index": surf,
                        "polygons": shapes.len(),
                        "pixels_painted": painted,
                    })),
                    undo: (painted > 0).then(|| (format!("MCP: Paint shape with '{surf_name}'"), Change::WholeMask(before))),
                    dirty: CoreDirty::default(),
                },
                queue_generator: None,
                height_changed: false,
                mask_changed: painted > 0,
                satellite_changed: false,
                layers_changed: false,
            })
        }
        "surface_layer_manage" => {
            let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
                return Some(wrap(CoreToolOutcome::err("Missing 'action'")));
            };
            let before = w.layers.clone();
            match action {
                "add" => {
                    let Some(lname) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                        return Some(wrap(CoreToolOutcome::err("Missing 'name'")));
                    };
                    let texture = args.get("texture").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let material = args.get("material").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let color = args
                        .get("color")
                        .and_then(|v| v.as_array())
                        .filter(|a| a.len() == 3)
                        .map(|a| [a[0].as_u64().unwrap_or(120) as u8, a[1].as_u64().unwrap_or(140) as u8, a[2].as_u64().unwrap_or(80) as u8])
                        .unwrap_or([120, 140, 80]);
                    let idx = w.layers.len();
                    w.layers.push(SurfaceLayer { name: lname.into(), texture, material, color });
                    Some(Phase2Outcome {
                        core: CoreToolOutcome {
                            result: CallToolResult::json(&json!({ "added": idx, "name": lname })),
                            undo: Some((format!("MCP: Add surface layer '{lname}'"), Change::SurfaceLayers(before))),
                            dirty: CoreDirty { meta: true, ..Default::default() },
                        },
                        queue_generator: None,
                        height_changed: false,
                        mask_changed: false,
                        satellite_changed: false,
                        layers_changed: true,
                    })
                }
                "update" => {
                    let Some(idx) = args.get("index").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                        return Some(wrap(CoreToolOutcome::err("Missing 'index'")));
                    };
                    let Some(layer) = w.layers.get_mut(idx) else {
                        return Some(wrap(CoreToolOutcome::err(format!("Surface layer {idx} out of range"))));
                    };
                    if let Some(n) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) {
                        layer.name = n.into();
                    }
                    if let Some(t) = args.get("texture").and_then(|v| v.as_str()) {
                        layer.texture = t.into();
                    }
                    if let Some(m) = args.get("material").and_then(|v| v.as_str()) {
                        layer.material = m.into();
                    }
                    if let Some(c) = args.get("color").and_then(|v| v.as_array()).filter(|a| a.len() == 3) {
                        layer.color = [c[0].as_u64().unwrap_or(0) as u8, c[1].as_u64().unwrap_or(0) as u8, c[2].as_u64().unwrap_or(0) as u8];
                    }
                    let lname = layer.name.clone();
                    Some(Phase2Outcome {
                        core: CoreToolOutcome {
                            result: CallToolResult::json(&json!({ "updated": idx, "name": lname })),
                            undo: Some((format!("MCP: Update surface layer '{lname}'"), Change::SurfaceLayers(before))),
                            dirty: CoreDirty { meta: true, ..Default::default() },
                        },
                        queue_generator: None,
                        height_changed: false,
                        mask_changed: false,
                        satellite_changed: false,
                        layers_changed: true,
                    })
                }
                "move" => {
                    let Some(from) = args.get("index").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                        return Some(wrap(CoreToolOutcome::err("Missing 'index'")));
                    };
                    let Some(to) = args.get("to_index").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                        return Some(wrap(CoreToolOutcome::err("Missing 'to_index'")));
                    };
                    if from >= w.layers.len() || to >= w.layers.len() {
                        return Some(wrap(CoreToolOutcome::err("Surface layer index out of range")));
                    }
                    let item = w.layers.remove(from);
                    w.layers.insert(to, item);
                    Some(Phase2Outcome {
                        core: CoreToolOutcome {
                            result: CallToolResult::json(&json!({ "moved_from": from, "to": to })),
                            undo: Some(("MCP: Reorder surface layers".into(), Change::SurfaceLayers(before))),
                            dirty: CoreDirty { meta: true, ..Default::default() },
                        },
                        queue_generator: None,
                        height_changed: false,
                        mask_changed: false,
                        satellite_changed: false,
                        layers_changed: true,
                    })
                }
                "delete" => {
                    let Some(idx) = args.get("index").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                        return Some(wrap(CoreToolOutcome::err("Missing 'index'")));
                    };
                    if w.layers.len() <= 1 || idx >= w.layers.len() {
                        return Some(wrap(CoreToolOutcome::err("Cannot delete surface layer (out of range or last layer)")));
                    }
                    let removed = w.layers.remove(idx);
                    Some(Phase2Outcome {
                        core: CoreToolOutcome {
                            result: CallToolResult::json(&json!({ "deleted": removed.name, "remaining": w.layers.len() })),
                            undo: Some((format!("MCP: Delete surface layer '{}'", removed.name), Change::SurfaceLayers(before))),
                            dirty: CoreDirty { meta: true, ..Default::default() },
                        },
                        queue_generator: None,
                        height_changed: false,
                        mask_changed: false,
                        satellite_changed: false,
                        layers_changed: true,
                    })
                }
                other => Some(wrap(CoreToolOutcome::err(format!("Unknown action '{other}'")))),
            }
        }
        "satellite_update" => {
            let style = match args.get("style").and_then(|v| v.as_str()) {
                Some("colours") => SatGenStyle::Colours,
                Some("chernarus") => SatGenStyle::Chernarus,
                Some("livonia") => SatGenStyle::Livonia,
                Some("sakhal") => SatGenStyle::Sakhal,
                _ => SatGenStyle::Textures,
            };
            let default_size = w
                .satellite
                .as_ref()
                .map(|s| s.width)
                .unwrap_or_else(|| w.mask.width.clamp(512, 4096));
            let size = args
                .get("size")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(512, 8192))
                .unwrap_or(default_size);
            let settings = SatGenSettings::for_style(style);
            let colours: Vec<[u8; 3]> = w.layers.iter().map(|l| l.color).collect();
            let mpp = w.height.width_m() / size.max(1) as f32;
            let (looks, missing) = satgen::read_looks(&tools_paths.work_drive, &w.layers, &colours, &settings, mpp);
            let job = Job::default();
            let tiles = satgen::from_mask(w, &looks, &settings, size, size, None, &job);
            // Composite tiles into an RgbImage.
            let mut img = dz_core::terrain::RgbImage::new(size, size, [70, 90, 55]);
            for ((tx, ty), tile) in tiles {
                let bx = tx as usize * 256;
                let by = ty as usize * 256;
                for ly in 0..256 {
                    let y = by + ly;
                    if y >= size {
                        break;
                    }
                    for lx in 0..256 {
                        let x = bx + lx;
                        if x >= size {
                            break;
                        }
                        let src = (ly * 256 + lx) * 4;
                        if src + 3 < tile.len() && tile[src + 3] > 0 {
                            let dst = (y * size + x) * 3;
                            img.data[dst] = tile[src];
                            img.data[dst + 1] = tile[src + 1];
                            img.data[dst + 2] = tile[src + 2];
                        }
                    }
                }
            }
            w.satellite = Some(img);
            Some(Phase2Outcome {
                core: CoreToolOutcome {
                    result: CallToolResult::json(&json!({
                        "updated": true,
                        "style": format!("{style:?}"),
                        "size": size,
                        "missing_textures": missing,
                    })),
                    undo: None,
                    dirty: CoreDirty { meta: true, ..Default::default() },
                },
                queue_generator: None,
                height_changed: false,
                mask_changed: false,
                satellite_changed: true,
                layers_changed: false,
            })
        }
        "roads_list" => {
            let routes: Vec<Value> = w
                .routes
                .iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "name": r.name,
                        "family": r.family,
                        "waypoints": r.points.len(),
                        "objects": r.objects.len(),
                        "grade": r.grade,
                    })
                })
                .collect();
            Some(wrap(CoreToolOutcome::ok(CallToolResult::json(&json!({
                "routes": routes,
                "generated_road_edges": w.road_net.edges.len(),
            })))))
        }
        "road_delete" => {
            let Some(id) = args.get("id").and_then(|v| v.as_u64()) else {
                return Some(wrap(CoreToolOutcome::err("Missing 'id'")));
            };
            let Some(idx) = w.routes.iter().position(|r| r.id == id) else {
                return Some(wrap(CoreToolOutcome::err(format!("Road route {id} not found"))));
            };
            let before_routes = w.routes.clone();
            let removed = w.routes.remove(idx);
            let rem_objs = w.objects.remove_many(&removed.objects);
            let obj_changes: Vec<(u32, Option<Obj>, Option<Obj>)> =
                rem_objs.into_iter().map(|(oid, o)| (oid, Some(o), None)).collect();
            let deleted_objs = obj_changes.len();
            let undo = Change::Group(vec![Change::Routes(before_routes), Change::Objects(obj_changes)]);
            Some(wrap(CoreToolOutcome {
                result: CallToolResult::json(&json!({
                    "deleted_id": id,
                    "name": removed.name,
                    "deleted_objects": deleted_objs,
                })),
                undo: Some((format!("MCP: Delete road '{}'", removed.name), undo)),
                dirty: CoreDirty { meta: true, objects: deleted_objs > 0, ..Default::default() },
            }))
        }
        "map_export" => {
            let root = tools_paths.work_drive.clone();
            if root.as_os_str().is_empty() || !Path::new(&root).exists() {
                return Some(wrap(CoreToolOutcome::err(
                    "Work drive (P:\\) is not configured or not mounted",
                )));
            }
            let opts = ExportOptions {
                root,
                layers: args.get("layers").and_then(|v| v.as_bool()).unwrap_or(true),
                world: args.get("world").and_then(|v| v.as_bool()).unwrap_or(true),
                config: args.get("config").and_then(|v| v.as_bool()).unwrap_or(true),
                source: args.get("source").and_then(|v| v.as_bool()).unwrap_or(false),
                rebuild_roads: false,
            };
            let job = Job::default();
            match export::run(w, db, &opts, &job) {
                Ok(report) => {
                    let logs = job.take_log();
                    Some(wrap(CoreToolOutcome::ok(CallToolResult::json(&json!({
                        "exported": true,
                        "report": format!("{report:?}"),
                        "logs": logs,
                    })))))
                }
                Err(e) => Some(wrap(CoreToolOutcome::err(format!("Export failed: {e}")))),
            }
        }
        "map_build_pbo" => {
            let job = Job::default();
            let res = build::build_pbo(tools_paths, &w.meta.map_id, &w.meta.build_folders, &job);
            let logs = job.take_log();
            match res {
                Ok(out) => Some(wrap(CoreToolOutcome::ok(CallToolResult::json(&json!({
                    "built": true,
                    "output": format!("{out:?}"),
                    "logs": logs,
                }))))),
                Err(e) => Some(wrap(CoreToolOutcome::ok(CallToolResult::json(&json!({
                    "built": false,
                    "error": e.to_string(),
                    "logs": logs,
                }))))),
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dz_core::library::built_in_generators;
    use dz_core::world::WorldMeta;
    use std::path::PathBuf;

    #[test]
    fn attaches_generator_adds_terrain_modifier_and_auto_paints() {
        let mut w = World::new(WorldMeta::new("P2Test", 64, 4.0), 10.0);
        let lib = Library::default();
        let builtins = built_in_generators();
        let db = ModelDb::new(PathBuf::new());
        let tp = build::ToolPaths::default();

        // Attach built-in Forest generator to whole map
        let out = run_phase2_tool(
            "generator_attach",
            &json!({ "builtin": "Forest", "target": { "kind": "map" }, "run": true }),
            &mut w,
            &lib,
            &builtins,
            &db,
            &tp,
        )
        .unwrap();
        assert!(out.core.result.is_error.is_none());
        assert!(out.queue_generator.is_some());
        assert_eq!(w.generators.len(), 1);

        // Add terrain modifier
        let m = run_phase2_tool(
            "terrain_modifier_add",
            &json!({ "name": "Base Pad", "shape": "circle", "mode": "flatten", "x": 128.0, "z": 128.0, "radius": 30.0, "target": 25.0 }),
            &mut w,
            &lib,
            &builtins,
            &db,
            &tp,
        )
        .unwrap();
        assert!(m.height_changed);
        assert_eq!(w.modifiers.len(), 1);
        assert!((w.height.sample(128.0, 128.0) - 25.0).abs() < 0.5);

        // Auto-paint surfaces
        let p = run_phase2_tool("surface_auto_paint", &json!({ "seed": 3 }), &mut w, &lib, &builtins, &db, &tp).unwrap();
        assert!(p.mask_changed);
        assert!(p.core.undo.is_some());

        // Update, delete & clear terrain modifiers
        let mod_id = w.modifiers[0].id;
        let upd = run_phase2_tool("terrain_modifier_update", &json!({ "id": mod_id, "target": 30.0 }), &mut w, &lib, &builtins, &db, &tp).unwrap();
        assert!(upd.height_changed && (w.height.sample(128.0, 128.0) - 30.0).abs() < 0.5);
        let clr = run_phase2_tool("terrain_modifiers_clear", &json!({}), &mut w, &lib, &builtins, &db, &tp).unwrap();
        assert!(clr.height_changed && w.modifiers.is_empty());

        // Direct terrain sculpt
        let sc = run_phase2_tool("terrain_sculpt", &json!({ "op": "raise", "shape": "circle", "x": 64.0, "z": 64.0, "radius": 20.0, "amount": 5.0 }), &mut w, &lib, &builtins, &db, &tp).unwrap();
        assert!(sc.height_changed && (w.height.sample(64.0, 64.0) - 15.0).abs() < 0.5);

        // Surface paint area & shape
        w.layers.push(SurfaceLayer { name: "cp_gravel".into(), texture: String::new(), material: String::new(), color: [160, 160, 160] });
        let pa = run_phase2_tool("surface_paint_area", &json!({ "surface": "cp_gravel", "shape": "circle", "x": 64.0, "z": 64.0, "radius": 20.0 }), &mut w, &lib, &builtins, &db, &tp).unwrap();
        assert!(pa.mask_changed);
        let gravel_idx = (w.layers.len() - 1) as u8;
        assert_eq!(w.mask.sample(64.0, 64.0, w.height.width_m()), gravel_idx);
    }
}
