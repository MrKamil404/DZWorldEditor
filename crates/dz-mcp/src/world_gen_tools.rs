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
use dz_core::world::{ModMode, ModShape, TerrainModifier, World};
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
        // --- Roads ---
        tool(
            "roads_list",
            "Lists all road routes (game road pieces) and generated road network edges on the map.",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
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
    }
}
