//! Phase 1 MCP tool definitions, JSON schemas, permission levels, and `dz-core` handlers.
use crate::protocol::{CallToolResult, McpPermission, ResourceDef, ToolAnnotations, ToolDef};
use dz_core::assets::AssetIndex;
use dz_core::check;
use dz_core::edit::Change;
use dz_core::find::TextFilter;
use dz_core::keypoints::KeyPoint;
use dz_core::map2d::{self, Map2dOptions, Map2dStyle};
use dz_core::model_info::ModelDb;
use dz_core::objects::{Obj, ObjectStore, FLAG_ABSOLUTE, FLAG_UNDERGROUND};
use dz_core::repair;
use dz_core::shapes::{MapShape, ShapeKind, ShapeLayer};
use dz_core::world::{ObjectLayer, SavedView, World};
use dz_core::Job;
use image::{ColorType, ImageEncoder};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;

/// What parts of the open project changed after a core tool ran, so the live editor knows
/// what GPU caches and save flags to mark dirty.
#[derive(Clone, Copy, Debug, Default)]
pub struct CoreDirty {
    pub meta: bool,
    pub objects: bool,
    pub shapes: bool,
    pub keypoints: bool,
}

/// Result of executing a `dz-core` tool against a `World`.
pub struct CoreToolOutcome {
    pub result: CallToolResult,
    /// Optional Undo entry `(label, change)` for the live editor's `History`.
    pub undo: Option<(String, Change)>,
    pub dirty: CoreDirty,
}

impl CoreToolOutcome {
    pub fn ok(result: CallToolResult) -> Self {
        Self { result, undo: None, dirty: CoreDirty::default() }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self { result: CallToolResult::error(msg), undo: None, dirty: CoreDirty::default() }
    }
}

/// Minimum permission level required for each tool.
pub fn required_permission(name: &str) -> McpPermission {
    match name {
        "project_info"
        | "render_map_2d"
        | "viewport_screenshot"
        | "camera_get"
        | "camera_set"
        | "camera_goto"
        | "saved_views_list"
        | "terrain_sample"
        | "terrain_stats"
        | "assets_search"
        | "model_info"
        | "objects_find"
        | "objects_stats"
        | "object_layers_list"
        | "shapes_list"
        | "keypoints_list"
        | "map_check"
        | "selection_get"
        | "selection_set"
        | "library_list"
        | "library_builtin_inspect"
        | "library_generator_inspect"
        | "library_preset_inspect"
        | "library_prefab_inspect"
        | "generators_list"
        | "generator_inspect"
        | "roads_list"
        | "mission_info"
        | "mission_validate"
        | "mission_types_query"
        | "mission_events_list"
        | "mission_spawnables_get"
        | "mission_loot_heatmap"
        | "mission_playerspawns_get"
        | "mission_environment_get" => McpPermission::ReadOnly,

        "project_save" | "map_export" | "map_build_pbo" => McpPermission::Full,

        _ => McpPermission::Edit,
    }
}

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

/// All MCP tool definitions (Phases 1, 2, and 3) exposed in `tools/list`.
pub fn tool_definitions() -> Vec<ToolDef> {
    let mut defs = vec![
        // --- Project ---
        tool(
            "project_info",
            "Returns metadata and summary statistics for the currently open DayZ map project (name, map_id, terrain size, sea level, counts of objects, layers, shapes, key points, roads, generators, mission status).",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "project_save",
            "Saves the currently open project to disk (requires Full permission mode).",
            false,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        // --- Vision & Camera ---
        tool(
            "render_map_2d",
            "Renders a 2D map PNG (topographic or satellite) with contours, roads, buildings, trees, grid, and key points, returning it as an image.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "size": { "type": "integer", "minimum": 256, "maximum": 2048, "default": 1024, "description": "Output image side in pixels (square, 256..2048)." },
                    "style": { "type": "string", "enum": ["topographic", "satellite"], "default": "topographic" },
                    "roads": { "type": "boolean", "default": true },
                    "buildings": { "type": "boolean", "default": true },
                    "trees": { "type": "boolean", "default": true },
                    "keypoints": { "type": "boolean", "default": true },
                    "contour_interval": { "type": "number", "default": 10.0 },
                    "grid_step": { "type": "number", "default": 1000.0 }
                }
            }),
        ),
        tool(
            "viewport_screenshot",
            "Captures a live PNG screenshot of the open DZ World Editor window (3D/2D viewport).",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "camera_get",
            "Gets the current 3D camera position (x, y, z), yaw and pitch (degrees), movement speed, and view mode.",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "camera_set",
            "Moves the 3D camera to a world position (x, y, z) and orientation (yaw, pitch in degrees). If y is omitted, places the camera 40m above ground at (x, z).",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "z": { "type": "number" },
                    "yaw": { "type": "number", "description": "Yaw angle in degrees." },
                    "pitch": { "type": "number", "description": "Pitch angle in degrees (-89..89)." },
                    "view_mode": { "type": "string", "enum": ["perspective", "top", "split"] }
                },
                "required": ["x", "z"]
            }),
        ),
        tool(
            "camera_goto",
            "Jumps the camera to a named key point, grid square (e.g. '045072'), or coordinates using the editor's Go To resolver.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Place name, grid square, or 'x z' coordinates." }
                },
                "required": ["query"]
            }),
        ),
        tool(
            "saved_views_list",
            "Lists saved camera views in the project.",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "saved_view_save",
            "Saves a named camera view into the project. Uses the current live camera if pos/yaw/pitch are omitted.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "pos": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "yaw": { "type": "number" },
                    "pitch": { "type": "number" }
                },
                "required": ["name"]
            }),
        ),
        // --- Terrain & Surfaces ---
        tool(
            "terrain_sample",
            "Samples terrain height (m), slope (degrees), surface layer index/name, and underwater status at up to 256 (x, z) map points.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "points": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 256,
                        "items": {
                            "type": "array",
                            "items": { "type": "number" },
                            "minItems": 2,
                            "maxItems": 2
                        }
                    }
                },
                "required": ["points"]
            }),
        ),
        tool(
            "terrain_stats",
            "Returns terrain elevation range, sea level, land percentage, surface layers, and terrain modifiers.",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        // --- Assets & Objects ---
        tool(
            "assets_search",
            "Searches P3D models on the P:\\ work drive. Supports everyday words in EN/PL/DE/RU, exclusions (-word), alternatives (comma), and folder filters (in:plants, in:structures).",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search filter text, e.g. 'pine -dead' or 'in:structures house'." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 50 }
                },
                "required": ["query"]
            }),
        ),
        tool(
            "model_info",
            "Returns bounding box, footprint size, and contact point count of a P3D model from the work drive.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "model": { "type": "string", "description": "WRP model path, e.g. 'dz\\plants\\tree\\t_piceaabies_2s.p3d'." }
                },
                "required": ["model"]
            }),
        ),
        tool(
            "objects_find",
            "Searches placed objects on the map by model text filter, layer, bounding box, or radius around a point, with pagination.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Optional model path filter (supports everyday words, -exclude, commas)." },
                    "layer": { "type": "integer", "minimum": 0 },
                    "bbox": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "description": "[min_x, min_z, max_x, max_z] in metres." },
                    "radius": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "[center_x, center_z, radius_m]." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 100 },
                    "offset": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }),
        ),
        tool(
            "objects_stats",
            "Returns total object count, per-layer counts, and the top N most frequently used models.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "top": { "type": "integer", "minimum": 1, "maximum": 100, "default": 25 }
                }
            }),
        ),
        tool(
            "objects_place",
            "Places 1 to 500 objects on the map in a single undoable step.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "objects": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 500,
                        "items": {
                            "type": "object",
                            "properties": {
                                "model": { "type": "string", "description": "P3D model path relative to P:\\" },
                                "x": { "type": "number" },
                                "z": { "type": "number" },
                                "elevation": { "type": "number", "default": 0.0, "description": "Height offset above terrain in metres." },
                                "yaw": { "type": "number", "default": 0.0, "description": "Yaw in degrees." },
                                "pitch": { "type": "number", "default": 0.0, "description": "Pitch in degrees." },
                                "roll": { "type": "number", "default": 0.0, "description": "Roll in degrees." },
                                "scale": { "type": "number", "default": 1.0 },
                                "layer": { "type": "integer", "minimum": 0 },
                                "underground": { "type": "boolean", "default": false }
                            },
                            "required": ["model", "x", "z"]
                        }
                    }
                },
                "required": ["objects"]
            }),
        ),
        tool(
            "objects_transform",
            "Moves, rotates, scales, or moves to another layer a list of objects by ID in a single undoable step.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 1, "maxItems": 2000 },
                    "dx": { "type": "number", "default": 0.0 },
                    "dz": { "type": "number", "default": 0.0 },
                    "delevation": { "type": "number", "default": 0.0 },
                    "dyaw": { "type": "number", "default": 0.0, "description": "Delta yaw in degrees." },
                    "scale_mul": { "type": "number", "default": 1.0 },
                    "set_layer": { "type": "integer", "minimum": 0 }
                },
                "required": ["ids"]
            }),
        ),
        tool(
            "objects_delete",
            "Deletes objects by their IDs in a single undoable step.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 1, "maxItems": 5000 }
                },
                "required": ["ids"]
            }),
        ),
        tool(
            "objects_replace_model",
            "Replaces the P3D model path on the given object IDs in a single undoable step.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "minItems": 1, "maxItems": 5000 },
                    "model": { "type": "string", "description": "Replacement P3D model path." }
                },
                "required": ["ids", "model"]
            }),
        ),
        tool(
            "object_layers_list",
            "Lists all object layers with index, name, visible, locked, active, and object count.",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "object_layer_manage",
            "Creates, renames, locks/unlocks, shows/hides, or activates an object layer.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "rename", "set_visible", "set_locked", "set_active"] },
                    "layer": { "type": "integer", "minimum": 0, "description": "Target layer index (not needed for 'create')." },
                    "name": { "type": "string" },
                    "value": { "type": "boolean" }
                },
                "required": ["action"]
            }),
        ),
        // --- Shapes & Key Points ---
        tool(
            "shapes_list",
            "Lists all shape layers and vector shapes (polygons, polylines, points) on the map.",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "include_points": { "type": "boolean", "default": true }
                }
            }),
        ),
        tool(
            "shape_create",
            "Creates a polygon, polyline, or point shape in the specified (or active) shape layer.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["polygon", "polyline", "point"] },
                    "points": {
                        "type": "array",
                        "minItems": 1,
                        "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                    },
                    "layer": { "type": "integer", "minimum": 0 },
                    "layer_name": { "type": "string", "description": "Creates a new shape layer with this name if 'layer' is omitted and no layers exist." }
                },
                "required": ["kind", "points"]
            }),
        ),
        tool(
            "shape_delete",
            "Deletes a shape by layer index and shape index.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "layer": { "type": "integer", "minimum": 0 },
                    "index": { "type": "integer", "minimum": 0 }
                },
                "required": ["layer", "index"]
            }),
        ),
        tool(
            "shape_update",
            "Updates vertices, name, or polygon holes of an existing shape in a single undoable step.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "layer": { "type": "integer", "minimum": 0 },
                    "index": { "type": "integer", "minimum": 0 },
                    "points": {
                        "type": "array",
                        "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                    },
                    "name": { "type": "string" },
                    "holes": {
                        "type": "array",
                        "items": {
                            "type": "array",
                            "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 }
                        }
                    }
                },
                "required": ["layer", "index"]
            }),
        ),
        tool(
            "shape_layer_manage",
            "Creates, renames, toggles visibility, sets active, or deletes a shape layer with Undo.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["create", "rename", "set_visible", "set_active", "delete"] },
                    "layer": { "type": "integer", "minimum": 0 },
                    "name": { "type": "string" },
                    "value": { "type": "boolean" }
                },
                "required": ["action"]
            }),
        ),
        tool(
            "keypoints_list",
            "Lists all named key points (cities, villages, hills, landmarks) on the map.",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "keypoint_upsert",
            "Adds a new key point or updates an existing key point matched by name.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "text": { "type": "string", "description": "Display label on the map; defaults to name." },
                    "kind": { "type": "string", "default": "NameVillage", "description": "KeyPoint kind, e.g. NameCity, NameVillage, NameLocal, Hill, Airport." },
                    "x": { "type": "number" },
                    "z": { "type": "number" },
                    "width": { "type": "number", "default": 150.0 },
                    "height": { "type": "number", "default": 150.0 }
                },
                "required": ["name", "x", "z"]
            }),
        ),
        tool(
            "keypoint_delete",
            "Deletes a key point by name or index.",
            false,
            true,
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "index": { "type": "integer", "minimum": 0 }
                }
            }),
        ),
        // --- Map Check & Repair ---
        tool(
            "map_check",
            "Runs the full map check (missing models/textures, floating/buried/in-sea/duplicate/overlapping objects, plants in buildings or on roads, tile surface limits, navmesh, mission).",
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
            "map_repair",
            "Drops floating objects safely onto the terrain surface (with Undo). Pass explicit object IDs or omit to drop all floating objects found by map_check.",
            false,
            false,
            json!({
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "integer", "minimum": 0 } }
                }
            }),
        ),
        // --- Selection & Undo (Live) ---
        tool(
            "selection_get",
            "Returns the currently selected object IDs and summary in the live editor.",
            true,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "selection_set",
            "Sets the object selection in the live editor to the given IDs (empty array clears selection).",
            true,
            false,
            json!({
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "maxItems": 5000 }
                },
                "required": ["ids"]
            }),
        ),
        tool(
            "undo",
            "Undoes the last action in the live editor.",
            false,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "redo",
            "Redoes the last undone action in the live editor.",
            false,
            false,
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
    ];
    defs.extend(crate::library_tools::tool_definitions());
    defs.extend(crate::world_gen_tools::tool_definitions());
    defs.extend(crate::mission_tools::tool_definitions());
    defs
}

/// All read-only MCP resources exposed in `resources/list`.
pub fn resource_definitions() -> Vec<ResourceDef> {
    vec![
        ResourceDef {
            uri: "dzwe://project/summary".into(),
            name: "Project summary".into(),
            description: "Metadata and counts of the currently open DayZ map project.".into(),
            mime_type: "application/json".into(),
        },
        ResourceDef {
            uri: "dzwe://project/layers".into(),
            name: "Surface & object layers".into(),
            description: "All surface layers and object layers in the open project.".into(),
            mime_type: "application/json".into(),
        },
        ResourceDef {
            uri: "dzwe://project/keypoints".into(),
            name: "Key points".into(),
            description: "All named places (key points) in the open project.".into(),
            mime_type: "application/json".into(),
        },
    ]
}

/// Reads one of the built-in MCP resources from `World`.
pub fn read_resource(uri: &str, w: &World, project_dir: Option<&Path>) -> Result<String, String> {
    match uri {
        "dzwe://project/summary" => {
            let v = build_project_summary(w, project_dir);
            serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
        }
        "dzwe://project/layers" => {
            let counts = w.objects.layer_counts(w.object_layers.len());
            let obj_layers: Vec<Value> = w
                .object_layers
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    json!({
                        "index": i,
                        "name": l.name,
                        "visible": l.visible,
                        "locked": !l.editable,
                        "active": i == w.active_layer as usize,
                        "count": counts.get(i).copied().unwrap_or(0),
                    })
                })
                .collect();
            let surf_layers: Vec<Value> = w
                .layers
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    json!({
                        "index": i,
                        "name": l.name,
                        "texture": l.texture,
                        "color": l.color,
                    })
                })
                .collect();
            serde_json::to_string_pretty(&json!({
                "surface_layers": surf_layers,
                "object_layers": obj_layers,
            }))
            .map_err(|e| e.to_string())
        }
        "dzwe://project/keypoints" => {
            serde_json::to_string_pretty(&w.keypoints).map_err(|e| e.to_string())
        }
        _ => Err(format!("Unknown resource URI: {uri}")),
    }
}

fn build_project_summary(w: &World, project_dir: Option<&Path>) -> Value {
    let size_m = w.height.width_m();
    let (hmin, hmax) = w.height.min_max();
    let shape_count: usize = w.shape_layers.iter().map(|l| l.shapes.len()).sum();
    json!({
        "name": w.meta.name,
        "map_id": w.meta.map_id,
        "author": w.meta.author,
        "project_dir": project_dir.map(|p| p.display().to_string()),
        "terrain_size": w.meta.terrain_size,
        "terrain_cell_m": w.meta.terrain_cell,
        "map_size_m": size_m,
        "sea_level": w.meta.sea_level,
        "height_range": [hmin, hmax],
        "spawn": w.meta.spawn,
        "base_world": w.meta.config.base.class(),
        "has_satellite": w.satellite.is_some(),
        "has_mission": w.mission.is_some(),
        "counts": {
            "objects": w.objects.len(),
            "unique_models": w.objects.models.len(),
            "object_layers": w.object_layers.len(),
            "surface_layers": w.layers.len(),
            "terrain_modifiers": w.modifiers.len(),
            "shape_layers": w.shape_layers.len(),
            "shapes": shape_count,
            "keypoints": w.keypoints.len(),
            "road_routes": w.routes.len(),
            "generators": w.generators.len(),
            "saved_views": w.meta.views.len(),
        }
    })
}

/// Dispatches any core (non-GUI-specific) tool against `World`.
/// Returns `None` if the tool is live-GUI-only and must be handled by `dz-editor`.
pub fn run_core_tool(
    name: &str,
    args: &Value,
    w: &mut World,
    project_dir: Option<&Path>,
    db: &ModelDb,
    assets: &AssetIndex,
    work_drive: Option<&Path>,
) -> Option<CoreToolOutcome> {
    match name {
        "project_info" => Some(CoreToolOutcome::ok(CallToolResult::json(&build_project_summary(
            w,
            project_dir,
        )))),
        "render_map_2d" => Some(tool_render_map_2d(args, w, db)),
        "saved_views_list" => Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
            "views": w.meta.views
        })))),
        "saved_view_save" => Some(tool_saved_view_save(args, w)),
        "terrain_sample" => Some(tool_terrain_sample(args, w)),
        "terrain_stats" => Some(tool_terrain_stats(w)),
        "assets_search" => Some(tool_assets_search(args, assets)),
        "model_info" => Some(tool_model_info(args, db)),
        "objects_find" => Some(tool_objects_find(args, w)),
        "objects_stats" => Some(tool_objects_stats(args, w)),
        "objects_place" => Some(tool_objects_place(args, w)),
        "objects_transform" => Some(tool_objects_transform(args, w)),
        "objects_delete" => Some(tool_objects_delete(args, w)),
        "objects_replace_model" => Some(tool_objects_replace_model(args, w)),
        "object_layers_list" => Some(tool_object_layers_list(w)),
        "object_layer_manage" => Some(tool_object_layer_manage(args, w)),
        "shapes_list" => Some(tool_shapes_list(args, w)),
        "shape_create" => Some(tool_shape_create(args, w)),
        "shape_update" => Some(tool_shape_update(args, w)),
        "shape_delete" => Some(tool_shape_delete(args, w)),
        "shape_layer_manage" => Some(tool_shape_layer_manage(args, w)),
        "keypoints_list" => Some(CoreToolOutcome::ok(CallToolResult::json(&json!({
            "keypoints": w.keypoints
        })))),
        "keypoint_upsert" => Some(tool_keypoint_upsert(args, w)),
        "keypoint_delete" => Some(tool_keypoint_delete(args, w)),
        "map_check" => Some(tool_map_check(args, w, db, work_drive)),
        "map_repair" => Some(tool_map_repair(args, w, db, work_drive)),
        _ => None,
    }
}

fn encode_rgb_png(width: u32, height: u32, rgb: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut out);
    enc.write_image(rgb, width, height, ColorType::Rgb8.into())
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

fn tool_render_map_2d(args: &Value, w: &World, db: &ModelDb) -> CoreToolOutcome {
    let size = args
        .get("size")
        .and_then(|v| v.as_u64())
        .unwrap_or(1024)
        .clamp(256, 2048) as usize;
    let style = match args.get("style").and_then(|v| v.as_str()) {
        Some("satellite") => Map2dStyle::Satellite,
        _ => Map2dStyle::Topographic,
    };
    let opts = Map2dOptions {
        size,
        style,
        roads: args.get("roads").and_then(|v| v.as_bool()).unwrap_or(true),
        buildings: args.get("buildings").and_then(|v| v.as_bool()).unwrap_or(true),
        trees: args.get("trees").and_then(|v| v.as_bool()).unwrap_or(true),
        keypoints: args.get("keypoints").and_then(|v| v.as_bool()).unwrap_or(true),
        contour_interval: args
            .get("contour_interval")
            .and_then(|v| v.as_f64())
            .unwrap_or(10.0) as f32,
        grid_step: args.get("grid_step").and_then(|v| v.as_f64()).unwrap_or(1000.0) as f32,
        ..Default::default()
    };
    let img = map2d::render(w, db, &opts);
    match encode_rgb_png(img.width as u32, img.height as u32, &img.data) {
        Ok(png) => {
            let caption = format!(
                "Rendered {}x{} {:?} 2D map of '{}' ({} m x {} m).",
                img.width,
                img.height,
                style,
                w.meta.name,
                w.height.width_m(),
                w.height.height_m()
            );
            CoreToolOutcome::ok(CallToolResult::image_png(&png, Some(caption)))
        }
        Err(e) => CoreToolOutcome::err(e),
    }
}

fn tool_saved_view_save(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
        return CoreToolOutcome::err("Missing 'name'");
    };
    let Some(pos_arr) = args.get("pos").and_then(|v| v.as_array()).filter(|a| a.len() == 3) else {
        return CoreToolOutcome::err("Missing 'pos' [x, y, z]");
    };
    let pos = [
        pos_arr[0].as_f64().unwrap_or(0.0) as f32,
        pos_arr[1].as_f64().unwrap_or(0.0) as f32,
        pos_arr[2].as_f64().unwrap_or(0.0) as f32,
    ];
    let yaw = args.get("yaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let pitch = args.get("pitch").and_then(|v| v.as_f64()).unwrap_or(-20.0) as f32;
    let view = SavedView { name: name.into(), pos, yaw, pitch };
    if let Some(existing) = w.meta.views.iter_mut().find(|v| v.name.eq_ignore_ascii_case(name)) {
        *existing = view.clone();
    } else {
        w.meta.views.push(view.clone());
    }
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "saved": view })),
        undo: None,
        dirty: CoreDirty { meta: true, ..Default::default() },
    }
}

fn tool_terrain_sample(args: &Value, w: &World) -> CoreToolOutcome {
    let Some(pts) = args.get("points").and_then(|v| v.as_array()) else {
        return CoreToolOutcome::err("Missing 'points' array of [x, z]");
    };
    if pts.is_empty() || pts.len() > 256 {
        return CoreToolOutcome::err("'points' must contain 1..=256 entries");
    }
    let map_size = w.height.width_m();
    let mut samples = Vec::with_capacity(pts.len());
    for pt in pts {
        let Some(arr) = pt.as_array().filter(|a| a.len() == 2) else {
            return CoreToolOutcome::err("Each point must be [x, z]");
        };
        let x = arr[0].as_f64().unwrap_or(0.0) as f32;
        let z = arr[1].as_f64().unwrap_or(0.0) as f32;
        let height = w.height.sample(x, z);
        let slope_deg = w.height.slope(x, z).to_degrees();
        let layer_idx = w.mask.sample(x, z, map_size) as usize;
        let layer_name = w.layers.get(layer_idx).map(|l| l.name.as_str()).unwrap_or("");
        samples.push(json!({
            "x": x,
            "z": z,
            "height": height,
            "above_sea": height - w.meta.sea_level,
            "underwater": height < w.meta.sea_level,
            "slope_deg": slope_deg,
            "surface_layer": layer_idx,
            "surface_name": layer_name,
        }));
    }
    CoreToolOutcome::ok(CallToolResult::json(&json!({ "samples": samples })))
}

fn tool_terrain_stats(w: &World) -> CoreToolOutcome {
    let (min_h, max_h) = w.height.min_max();
    let total = w.height.data.len().max(1);
    let mut sum = 0.0f64;
    let mut land = 0usize;
    for &h in &w.height.data {
        sum += h as f64;
        if h >= w.meta.sea_level {
            land += 1;
        }
    }
    let surfaces: Vec<Value> = w
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| json!({ "index": i, "name": l.name, "texture": l.texture, "color": l.color }))
        .collect();
    let modifiers: Vec<Value> = w
        .modifiers
        .iter()
        .enumerate()
        .map(|(i, m)| json!({ "index": i, "name": m.name, "enabled": m.enabled }))
        .collect();
    CoreToolOutcome::ok(CallToolResult::json(&json!({
        "terrain_size": w.meta.terrain_size,
        "terrain_cell_m": w.meta.terrain_cell,
        "map_size_m": w.height.width_m(),
        "sea_level": w.meta.sea_level,
        "min_height": min_h,
        "max_height": max_h,
        "mean_height": sum / total as f64,
        "land_percent": (land as f64 / total as f64) * 100.0,
        "surface_layers": surfaces,
        "terrain_modifiers": modifiers,
    })))
}

fn tool_assets_search(args: &Value, assets: &AssetIndex) -> CoreToolOutcome {
    let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50).clamp(1, 200) as usize;
    let filter = TextFilter::new(query);
    let mut scored: Vec<(u32, &str, &str)> = Vec::new();
    for a in &assets.assets {
        if let Some(rank) = filter.rank(&a.path) {
            scored.push((rank, &a.path, &a.name));
        }
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    let total = scored.len();
    let results: Vec<Value> = scored
        .into_iter()
        .take(limit)
        .map(|(_, path, name)| json!({ "path": path, "name": name }))
        .collect();
    CoreToolOutcome::ok(CallToolResult::json(&json!({
        "query": query,
        "total_matches": total,
        "indexed_assets": assets.assets.len(),
        "results": results,
    })))
}

fn tool_model_info(args: &Value, db: &ModelDb) -> CoreToolOutcome {
    let Some(model) = args.get("model").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else {
        return CoreToolOutcome::err("Missing 'model'");
    };
    let norm = ObjectStore::normalize_path(model);
    let info = db.get(&norm);
    let (hx, hz) = info.footprint();
    CoreToolOutcome::ok(CallToolResult::json(&json!({
        "model": norm,
        "known": info.known,
        "min": info.min,
        "max": info.max,
        "size": [info.max[0] - info.min[0], info.max[1] - info.min[1], info.max[2] - info.min[2]],
        "footprint_half_extents": [hx, hz],
        "bottom": info.bottom(),
        "contact_count": info.contact_count,
    })))
}

fn obj_to_json(id: u32, o: &Obj, w: &World) -> Value {
    json!({
        "id": id,
        "model": w.objects.model_path(o),
        "x": o.x,
        "z": o.z,
        "elevation": o.elevation,
        "origin_y": ObjectStore::origin_y(o, &w.height),
        "yaw": o.yaw,
        "pitch": o.pitch,
        "roll": o.roll,
        "scale": o.scale,
        "layer": o.layer(),
        "underground": (o.flags & FLAG_UNDERGROUND) != 0,
        "absolute": (o.flags & FLAG_ABSOLUTE) != 0,
    })
}

fn tool_objects_find(args: &Value, w: &World) -> CoreToolOutcome {
    let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let filter = if text.trim().is_empty() { None } else { Some(TextFilter::new(text)) };
    let layer = args.get("layer").and_then(|v| v.as_u64()).map(|v| v as u16);
    let bbox = args.get("bbox").and_then(|v| v.as_array()).filter(|a| a.len() == 4).map(|a| {
        [
            a[0].as_f64().unwrap_or(0.0) as f32,
            a[1].as_f64().unwrap_or(0.0) as f32,
            a[2].as_f64().unwrap_or(0.0) as f32,
            a[3].as_f64().unwrap_or(0.0) as f32,
        ]
    });
    let radius = args.get("radius").and_then(|v| v.as_array()).filter(|a| a.len() == 3).map(|a| {
        [
            a[0].as_f64().unwrap_or(0.0) as f32,
            a[1].as_f64().unwrap_or(0.0) as f32,
            a[2].as_f64().unwrap_or(0.0) as f32,
        ]
    });
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 500) as usize;
    let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;

    let mut matched: Vec<(u32, Obj)> = Vec::new();
    let matches_obj = |o: &Obj| -> bool {
        if let Some(l) = layer {
            if o.layer() != l {
                return false;
            }
        }
        if let Some([x0, z0, x1, z1]) = bbox {
            if o.x < x0.min(x1) || o.x > x0.max(x1) || o.z < z0.min(z1) || o.z > z0.max(z1) {
                return false;
            }
        }
        if let Some([cx, cz, r]) = radius {
            let dx = o.x - cx;
            let dz = o.z - cz;
            if dx * dx + dz * dz > r * r {
                return false;
            }
        }
        if let Some(f) = &filter {
            if !f.fits(w.objects.model_path(o)) {
                return false;
            }
        }
        true
    };

    if let Some([x0, z0, x1, z1]) = bbox {
        w.objects.for_each_in(x0.min(x1), z0.min(z1), x0.max(x1), z0.max(z1), |id, o| {
            if matches_obj(o) {
                matched.push((id, *o));
            }
        });
    } else if let Some([cx, cz, r]) = radius {
        w.objects.for_each_in(cx - r, cz - r, cx + r, cz + r, |id, o| {
            if matches_obj(o) {
                matched.push((id, *o));
            }
        });
    } else {
        for (id, o) in w.objects.iter() {
            if matches_obj(o) {
                matched.push((id, *o));
            }
        }
    }

    matched.sort_by_key(|(id, _)| *id);
    let total = matched.len();
    let items: Vec<Value> = matched
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(id, o)| obj_to_json(id, &o, w))
        .collect();
    CoreToolOutcome::ok(CallToolResult::json(&json!({
        "total": total,
        "offset": offset,
        "returned": items.len(),
        "objects": items,
    })))
}

fn tool_objects_stats(args: &Value, w: &World) -> CoreToolOutcome {
    let top = args.get("top").and_then(|v| v.as_u64()).unwrap_or(25).clamp(1, 100) as usize;
    let counts = w.objects.layer_counts(w.object_layers.len());
    let layers: Vec<Value> = w
        .object_layers
        .iter()
        .enumerate()
        .map(|(i, l)| json!({ "index": i, "name": l.name, "count": counts.get(i).copied().unwrap_or(0) }))
        .collect();
    let mut hist = w.objects.histogram();
    hist.sort_by(|a, b| b.1.cmp(&a.1));
    let top_models: Vec<Value> = hist
        .into_iter()
        .take(top)
        .map(|(m, count)| {
            let path = w.objects.models.get(m as usize).map(|r| r.path.as_str()).unwrap_or("");
            json!({ "model": path, "count": count })
        })
        .collect();
    CoreToolOutcome::ok(CallToolResult::json(&json!({
        "total_objects": w.objects.len(),
        "unique_models": w.objects.models.len(),
        "layers": layers,
        "top_models": top_models,
    })))
}

fn tool_objects_place(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(items) = args.get("objects").and_then(|v| v.as_array()) else {
        return CoreToolOutcome::err("Missing 'objects' array");
    };
    if items.is_empty() || items.len() > 500 {
        return CoreToolOutcome::err("'objects' must contain 1..=500 entries");
    }
    let default_layer = w.active_layer;
    let max_layer = w.object_layers.len().saturating_sub(1) as u16;
    let mut changes: Vec<(u32, Option<Obj>, Option<Obj>)> = Vec::with_capacity(items.len());
    let mut placed_ids: Vec<u32> = Vec::with_capacity(items.len());

    for item in items {
        let Some(model) = item.get("model").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else {
            return CoreToolOutcome::err("Each object must have a non-empty 'model' path");
        };
        let Some(x) = item.get("x").and_then(|v| v.as_f64()).map(|v| v as f32) else {
            return CoreToolOutcome::err("Each object must have numeric 'x'");
        };
        let Some(z) = item.get("z").and_then(|v| v.as_f64()).map(|v| v as f32) else {
            return CoreToolOutcome::err("Each object must have numeric 'z'");
        };
        let elevation = item.get("elevation").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let yaw = item.get("yaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let pitch = item.get("pitch").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let roll = item.get("roll").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let scale = (item.get("scale").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32).clamp(0.05, 50.0);
        let layer = item
            .get("layer")
            .and_then(|v| v.as_u64())
            .map(|l| (l as u16).min(max_layer))
            .unwrap_or(default_layer);
        let underground = item.get("underground").and_then(|v| v.as_bool()).unwrap_or(false);

        let model_idx = w.objects.intern(model);
        let mut obj = Obj {
            x,
            z,
            elevation,
            yaw,
            pitch,
            roll,
            scale,
            model: model_idx,
            flags: if underground { FLAG_UNDERGROUND } else { 0 },
        };
        obj.set_layer(layer);
        let id = w.objects.insert(obj);
        placed_ids.push(id);
        changes.push((id, None, Some(obj)));
    }

    let label = format!("MCP: Place {} object(s)", placed_ids.len());
    CoreToolOutcome {
        result: CallToolResult::json(&json!({
            "placed": placed_ids.len(),
            "ids": placed_ids,
        })),
        undo: Some((label, Change::Objects(changes))),
        dirty: CoreDirty { objects: true, ..Default::default() },
    }
}

fn tool_objects_transform(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(ids_val) = args.get("ids").and_then(|v| v.as_array()) else {
        return CoreToolOutcome::err("Missing 'ids' array");
    };
    let dx = args.get("dx").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let dz = args.get("dz").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let delev = args.get("delevation").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let dyaw = args.get("dyaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let scale_mul = args.get("scale_mul").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
    let max_layer = w.object_layers.len().saturating_sub(1) as u16;
    let set_layer = args.get("set_layer").and_then(|v| v.as_u64()).map(|l| (l as u16).min(max_layer));

    let mut seen = HashSet::new();
    let mut changes = Vec::new();
    for v in ids_val {
        let Some(id) = v.as_u64().map(|n| n as u32) else { continue };
        if !seen.insert(id) {
            continue;
        }
        let Some(&before) = w.objects.get(id) else { continue };
        let mut after = before;
        after.x += dx;
        after.z += dz;
        after.elevation += delev;
        after.yaw = (after.yaw + dyaw).rem_euclid(360.0);
        after.scale = (after.scale * scale_mul).clamp(0.05, 50.0);
        if let Some(l) = set_layer {
            after.set_layer(l);
        }
        if after != before {
            w.objects.update(id, after);
            changes.push((id, Some(before), Some(after)));
        }
    }

    let count = changes.len();
    let undo = if count > 0 {
        Some((format!("MCP: Transform {count} object(s)"), Change::Objects(changes)))
    } else {
        None
    };
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "transformed": count })),
        undo,
        dirty: CoreDirty { objects: count > 0, ..Default::default() },
    }
}

fn tool_objects_delete(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(ids_val) = args.get("ids").and_then(|v| v.as_array()) else {
        return CoreToolOutcome::err("Missing 'ids' array");
    };
    let ids: Vec<u32> = ids_val.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect();
    let removed = w.objects.remove_many(&ids);
    let count = removed.len();
    let changes: Vec<(u32, Option<Obj>, Option<Obj>)> = removed.into_iter().map(|(id, o)| (id, Some(o), None)).collect();
    let undo = if count > 0 {
        Some((format!("MCP: Delete {count} object(s)"), Change::Objects(changes)))
    } else {
        None
    };
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "deleted": count })),
        undo,
        dirty: CoreDirty { objects: count > 0, ..Default::default() },
    }
}

fn tool_objects_replace_model(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(ids_val) = args.get("ids").and_then(|v| v.as_array()) else {
        return CoreToolOutcome::err("Missing 'ids' array");
    };
    let Some(model) = args.get("model").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else {
        return CoreToolOutcome::err("Missing 'model'");
    };
    let new_idx = w.objects.intern(model);
    let mut seen = HashSet::new();
    let mut changes = Vec::new();
    for v in ids_val {
        let Some(id) = v.as_u64().map(|n| n as u32) else { continue };
        if !seen.insert(id) {
            continue;
        }
        let Some(&before) = w.objects.get(id) else { continue };
        if before.model != new_idx {
            let mut after = before;
            after.model = new_idx;
            w.objects.update(id, after);
            changes.push((id, Some(before), Some(after)));
        }
    }
    let count = changes.len();
    let undo = if count > 0 {
        Some((format!("MCP: Replace model on {count} object(s)"), Change::Objects(changes)))
    } else {
        None
    };
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "replaced": count, "model": ObjectStore::normalize_path(model) })),
        undo,
        dirty: CoreDirty { objects: count > 0, ..Default::default() },
    }
}

fn tool_object_layers_list(w: &World) -> CoreToolOutcome {
    let counts = w.objects.layer_counts(w.object_layers.len());
    let layers: Vec<Value> = w
        .object_layers
        .iter()
        .enumerate()
        .map(|(i, l)| {
            json!({
                "index": i,
                "name": l.name,
                "visible": l.visible,
                "locked": !l.editable,
                "active": i == w.active_layer as usize,
                "count": counts.get(i).copied().unwrap_or(0),
            })
        })
        .collect();
    CoreToolOutcome::ok(CallToolResult::json(&json!({ "layers": layers })))
}

fn tool_object_layer_manage(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
        return CoreToolOutcome::err("Missing 'action'");
    };
    let before = w.object_layers.clone();
    match action {
        "create" => {
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("New layer");
            let idx = w.object_layers.len();
            w.object_layers.push(ObjectLayer {
                name: name.into(),
                visible: true,
                editable: true,
                export: true,
                satellite: true,
                snow: true,
                deleted: false,
                owner: String::new(),
                game: false,
                hidden: false,
            });
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "created": idx, "name": name })),
                undo: Some(("MCP: Create object layer".into(), Change::ObjectLayers(before))),
                dirty: CoreDirty { meta: true, ..Default::default() },
            }
        }
        "rename" => {
            let Some(idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return CoreToolOutcome::err("Missing 'layer' index");
            };
            let Some(name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return CoreToolOutcome::err("Missing 'name'");
            };
            let Some(layer) = w.object_layers.get_mut(idx) else {
                return CoreToolOutcome::err(format!("Layer {idx} out of range"));
            };
            layer.name = name.into();
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "layer": idx, "name": name })),
                undo: Some(("MCP: Rename object layer".into(), Change::ObjectLayers(before))),
                dirty: CoreDirty { meta: true, ..Default::default() },
            }
        }
        "set_visible" => {
            let Some(idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return CoreToolOutcome::err("Missing 'layer' index");
            };
            let val = args.get("value").and_then(|v| v.as_bool()).unwrap_or(true);
            let Some(layer) = w.object_layers.get_mut(idx) else {
                return CoreToolOutcome::err(format!("Layer {idx} out of range"));
            };
            layer.visible = val;
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "layer": idx, "visible": val })),
                undo: Some(("MCP: Toggle layer visibility".into(), Change::ObjectLayers(before))),
                dirty: CoreDirty { meta: true, objects: true, ..Default::default() },
            }
        }
        "set_locked" => {
            let Some(idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return CoreToolOutcome::err("Missing 'layer' index");
            };
            let val = args.get("value").and_then(|v| v.as_bool()).unwrap_or(false);
            let Some(layer) = w.object_layers.get_mut(idx) else {
                return CoreToolOutcome::err(format!("Layer {idx} out of range"));
            };
            layer.editable = !val;
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "layer": idx, "locked": val })),
                undo: Some(("MCP: Toggle layer lock".into(), Change::ObjectLayers(before))),
                dirty: CoreDirty { meta: true, ..Default::default() },
            }
        }
        "set_active" => {
            let Some(idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return CoreToolOutcome::err("Missing 'layer' index");
            };
            if idx >= w.object_layers.len() {
                return CoreToolOutcome::err(format!("Layer {idx} out of range"));
            }
            w.active_layer = idx as u16;
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "active_layer": idx })),
                undo: None,
                dirty: CoreDirty { meta: true, ..Default::default() },
            }
        }
        other => CoreToolOutcome::err(format!("Unknown action '{other}'")),
    }
}

fn tool_shapes_list(args: &Value, w: &World) -> CoreToolOutcome {
    let include_points = args.get("include_points").and_then(|v| v.as_bool()).unwrap_or(true);
    let layers: Vec<Value> = w
        .shape_layers
        .iter()
        .enumerate()
        .map(|(li, layer)| {
            let shapes: Vec<Value> = layer
                .shapes
                .iter()
                .enumerate()
                .map(|(si, s)| {
                    if include_points {
                        json!({
                            "index": si,
                            "kind": format!("{:?}", s.kind).to_lowercase(),
                            "point_count": s.points.len(),
                            "points": s.points,
                        })
                    } else {
                        json!({
                            "index": si,
                            "kind": format!("{:?}", s.kind).to_lowercase(),
                            "point_count": s.points.len(),
                        })
                    }
                })
                .collect();
            json!({
                "index": li,
                "name": layer.name,
                "visible": layer.visible,
                "shapes": shapes,
            })
        })
        .collect();
    CoreToolOutcome::ok(CallToolResult::json(&json!({ "layers": layers })))
}

fn tool_shape_create(args: &Value, w: &mut World) -> CoreToolOutcome {
    let kind = match args.get("kind").and_then(|v| v.as_str()) {
        Some("polygon") => ShapeKind::Polygon,
        Some("polyline") => ShapeKind::Polyline,
        Some("point") => ShapeKind::Point,
        _ => return CoreToolOutcome::err("Invalid 'kind' (expected polygon, polyline, or point)"),
    };
    let Some(pts_arr) = args.get("points").and_then(|v| v.as_array()) else {
        return CoreToolOutcome::err("Missing 'points'");
    };
    let mut points = Vec::with_capacity(pts_arr.len());
    for pt in pts_arr {
        let Some(a) = pt.as_array().filter(|a| a.len() == 2) else {
            return CoreToolOutcome::err("Each point must be [x, z]");
        };
        points.push([
            a[0].as_f64().unwrap_or(0.0) as f32,
            a[1].as_f64().unwrap_or(0.0) as f32,
        ]);
    }
    if points.len() < kind.min_points() {
        return CoreToolOutcome::err(format!("{kind:?} requires at least {} points", kind.min_points()));
    }
    let before = w.shape_layers.clone();
    let layer_idx = if let Some(l) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) {
        if l >= w.shape_layers.len() {
            return CoreToolOutcome::err(format!("Shape layer {l} out of range"));
        }
        l
    } else if w.shape_layers.is_empty() {
        let name = args
            .get("layer_name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Shapes");
        w.shape_layers.push(ShapeLayer {
            name: name.into(),
            visible: true,
            shapes: Vec::new(),
        });
        0
    } else {
        w.active_shape_layer.min(w.shape_layers.len() - 1)
    };
    let shape_idx = w.shape_layers[layer_idx].shapes.len();
    w.shape_layers[layer_idx].shapes.push(MapShape {
        kind,
        points,
        attributes: Vec::new(),
        holes: Vec::new(),
        heights: Vec::new(),
        spline: None,
    });
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "layer": layer_idx, "index": shape_idx })),
        undo: Some(("MCP: Create shape".into(), Change::Shapes(before))),
        dirty: CoreDirty { shapes: true, ..Default::default() },
    }
}

fn tool_shape_delete(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(layer) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
        return CoreToolOutcome::err("Missing 'layer'");
    };
    let Some(index) = args.get("index").and_then(|v| v.as_u64()).map(|n| n as usize) else {
        return CoreToolOutcome::err("Missing 'index'");
    };
    if layer >= w.shape_layers.len() || index >= w.shape_layers[layer].shapes.len() {
        return CoreToolOutcome::err("Shape index out of range");
    }
    let before = w.shape_layers.clone();
    w.shape_layers[layer].shapes.remove(index);
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "deleted": true, "layer": layer, "index": index })),
        undo: Some(("MCP: Delete shape".into(), Change::Shapes(before))),
        dirty: CoreDirty { shapes: true, ..Default::default() },
    }
}

fn tool_shape_update(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(layer) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
        return CoreToolOutcome::err("Missing 'layer'");
    };
    let Some(index) = args.get("index").and_then(|v| v.as_u64()).map(|n| n as usize) else {
        return CoreToolOutcome::err("Missing 'index'");
    };
    if layer >= w.shape_layers.len() || index >= w.shape_layers[layer].shapes.len() {
        return CoreToolOutcome::err("Shape index out of range");
    }
    let before = w.shape_layers.clone();
    let shape = &mut w.shape_layers[layer].shapes[index];
    if let Some(pts_arr) = args.get("points").and_then(|v| v.as_array()) {
        let mut points = Vec::with_capacity(pts_arr.len());
        for pt in pts_arr {
            let Some(a) = pt.as_array().filter(|a| a.len() == 2) else {
                return CoreToolOutcome::err("Each point must be [x, z]");
            };
            points.push([
                a[0].as_f64().unwrap_or(0.0) as f32,
                a[1].as_f64().unwrap_or(0.0) as f32,
            ]);
        }
        if points.len() < shape.kind.min_points() {
            return CoreToolOutcome::err(format!("{:?} requires at least {} points", shape.kind, shape.kind.min_points()));
        }
        shape.points = points;
        shape.spline = None;
    }
    if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
        shape.set_name(name.to_string());
    }
    if let Some(holes_arr) = args.get("holes").and_then(|v| v.as_array()) {
        let mut holes = Vec::with_capacity(holes_arr.len());
        for ring_v in holes_arr {
            let Some(r_arr) = ring_v.as_array() else {
                return CoreToolOutcome::err("Each hole must be an array of [x, z] points");
            };
            let mut ring = Vec::with_capacity(r_arr.len());
            for pt in r_arr {
                let Some(a) = pt.as_array().filter(|a| a.len() == 2) else {
                    return CoreToolOutcome::err("Each hole point must be [x, z]");
                };
                ring.push([
                    a[0].as_f64().unwrap_or(0.0) as f32,
                    a[1].as_f64().unwrap_or(0.0) as f32,
                ]);
            }
            if ring.len() >= 3 {
                holes.push(ring);
            }
        }
        shape.holes = holes;
    }
    let pt_count = shape.points.len();
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "updated": true, "layer": layer, "index": index, "point_count": pt_count })),
        undo: Some(("MCP: Update shape".into(), Change::Shapes(before))),
        dirty: CoreDirty { shapes: true, ..Default::default() },
    }
}

fn tool_shape_layer_manage(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
        return CoreToolOutcome::err("Missing 'action'");
    };
    let before = w.shape_layers.clone();
    match action {
        "create" => {
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Shapes");
            let idx = w.shape_layers.len();
            w.shape_layers.push(ShapeLayer { name: name.into(), visible: true, shapes: Vec::new() });
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "created": idx, "name": name })),
                undo: Some(("MCP: Create shape layer".into(), Change::Shapes(before))),
                dirty: CoreDirty { shapes: true, ..Default::default() },
            }
        }
        "rename" => {
            let Some(idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return CoreToolOutcome::err("Missing 'layer'");
            };
            let Some(name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return CoreToolOutcome::err("Missing 'name'");
            };
            let Some(l) = w.shape_layers.get_mut(idx) else {
                return CoreToolOutcome::err(format!("Shape layer {idx} out of range"));
            };
            l.name = name.into();
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "layer": idx, "name": name })),
                undo: Some(("MCP: Rename shape layer".into(), Change::Shapes(before))),
                dirty: CoreDirty { shapes: true, ..Default::default() },
            }
        }
        "set_visible" => {
            let Some(idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return CoreToolOutcome::err("Missing 'layer'");
            };
            let val = args.get("value").and_then(|v| v.as_bool()).unwrap_or(true);
            let Some(l) = w.shape_layers.get_mut(idx) else {
                return CoreToolOutcome::err(format!("Shape layer {idx} out of range"));
            };
            l.visible = val;
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "layer": idx, "visible": val })),
                undo: Some(("MCP: Toggle shape layer visibility".into(), Change::Shapes(before))),
                dirty: CoreDirty { shapes: true, ..Default::default() },
            }
        }
        "set_active" => {
            let Some(idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return CoreToolOutcome::err("Missing 'layer'");
            };
            if idx >= w.shape_layers.len() {
                return CoreToolOutcome::err(format!("Shape layer {idx} out of range"));
            }
            w.active_shape_layer = idx;
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "active_shape_layer": idx })),
                undo: None,
                dirty: CoreDirty { meta: true, ..Default::default() },
            }
        }
        "delete" => {
            let Some(idx) = args.get("layer").and_then(|v| v.as_u64()).map(|n| n as usize) else {
                return CoreToolOutcome::err("Missing 'layer'");
            };
            if idx >= w.shape_layers.len() {
                return CoreToolOutcome::err(format!("Shape layer {idx} out of range"));
            }
            let removed = w.shape_layers.remove(idx);
            if w.active_shape_layer >= w.shape_layers.len() && !w.shape_layers.is_empty() {
                w.active_shape_layer = w.shape_layers.len() - 1;
            }
            CoreToolOutcome {
                result: CallToolResult::json(&json!({ "deleted": removed.name, "shapes_removed": removed.shapes.len() })),
                undo: Some(("MCP: Delete shape layer".into(), Change::Shapes(before))),
                dirty: CoreDirty { shapes: true, ..Default::default() },
            }
        }
        other => CoreToolOutcome::err(format!("Unknown action '{other}'")),
    }
}

fn tool_keypoint_upsert(args: &Value, w: &mut World) -> CoreToolOutcome {
    let Some(name) = args.get("name").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
        return CoreToolOutcome::err("Missing 'name'");
    };
    let Some(x) = args.get("x").and_then(|v| v.as_f64()).map(|v| v as f32) else {
        return CoreToolOutcome::err("Missing 'x'");
    };
    let Some(z) = args.get("z").and_then(|v| v.as_f64()).map(|v| v as f32) else {
        return CoreToolOutcome::err("Missing 'z'");
    };
    let text = args
        .get("text")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);
    let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("NameVillage");
    let width = args.get("width").and_then(|v| v.as_f64()).unwrap_or(150.0) as f32;
    let height = args.get("height").and_then(|v| v.as_f64()).unwrap_or(150.0) as f32;

    let before = w.keypoints.clone();
    let kp = KeyPoint {
        name: name.into(),
        text: text.into(),
        kind: kind.into(),
        x,
        z,
        width,
        height,
        ..Default::default()
    };
    let (index, updated) = if let Some(i) = w.keypoints.iter().position(|k| k.name.eq_ignore_ascii_case(name)) {
        w.keypoints[i] = kp.clone();
        (i, true)
    } else {
        w.keypoints.push(kp.clone());
        (w.keypoints.len() - 1, false)
    };
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "index": index, "updated": updated, "keypoint": kp })),
        undo: Some(("MCP: Upsert key point".into(), Change::KeyPoints(before))),
        dirty: CoreDirty { keypoints: true, ..Default::default() },
    }
}

fn tool_keypoint_delete(args: &Value, w: &mut World) -> CoreToolOutcome {
    let idx = if let Some(i) = args.get("index").and_then(|v| v.as_u64()).map(|n| n as usize) {
        if i < w.keypoints.len() { Some(i) } else { None }
    } else if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
        w.keypoints.iter().position(|k| k.name.eq_ignore_ascii_case(name))
    } else {
        return CoreToolOutcome::err("Provide either 'name' or 'index'");
    };
    let Some(i) = idx else {
        return CoreToolOutcome::err("Key point not found");
    };
    let before = w.keypoints.clone();
    let removed = w.keypoints.remove(i);
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "deleted": removed.name, "index": i })),
        undo: Some(("MCP: Delete key point".into(), Change::KeyPoints(before))),
        dirty: CoreDirty { keypoints: true, ..Default::default() },
    }
}

fn tool_map_check(args: &Value, w: &World, db: &ModelDb, work_drive: Option<&Path>) -> CoreToolOutcome {
    let max_issues = args.get("max_issues").and_then(|v| v.as_u64()).unwrap_or(100).clamp(1, 500) as usize;
    let job = Job::default();
    let issues = check::check(w, db, work_drive, &job);
    let errors = issues.iter().filter(|i| i.level() == check::Level::Error).count();
    let warnings = issues.iter().filter(|i| i.level() == check::Level::Warning).count();
    let infos = issues.iter().filter(|i| i.level() == check::Level::Info).count();
    let items: Vec<Value> = issues
        .iter()
        .take(max_issues)
        .map(|i| {
            json!({
                "level": format!("{:?}", i.level()).to_lowercase(),
                "kind": format!("{:?}", i.kind),
                "at": i.at,
                "name": i.name,
                "count": i.count,
                "objects": i.objects.iter().take(50).copied().collect::<Vec<_>>(),
                "objects_total": i.objects.len(),
            })
        })
        .collect();
    CoreToolOutcome::ok(CallToolResult::json(&json!({
        "total": issues.len(),
        "errors": errors,
        "warnings": warnings,
        "info": infos,
        "issues": items,
    })))
}

fn tool_map_repair(args: &Value, w: &mut World, db: &ModelDb, work_drive: Option<&Path>) -> CoreToolOutcome {
    let ids: Vec<u32> = if let Some(arr) = args.get("ids").and_then(|v| v.as_array()) {
        arr.iter().filter_map(|v| v.as_u64().map(|n| n as u32)).collect()
    } else {
        let job = Job::default();
        check::check(w, db, work_drive, &job)
            .into_iter()
            .filter(|i| i.kind == check::IssueKind::Floating)
            .flat_map(|i| i.objects)
            .collect()
    };
    let moved = repair::drop_to_ground(w, db, &ids);
    let mut changes = Vec::with_capacity(moved.len());
    for (id, before, after) in moved {
        w.objects.update(id, after);
        changes.push((id, Some(before), Some(after)));
    }
    let count = changes.len();
    let undo = if count > 0 {
        Some((format!("MCP: Drop {count} object(s) to ground"), Change::Objects(changes)))
    } else {
        None
    };
    CoreToolOutcome {
        result: CallToolResult::json(&json!({ "dropped_to_ground": count })),
        undo,
        dirty: CoreDirty { objects: count > 0, ..Default::default() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dz_core::world::WorldMeta;
    use std::path::PathBuf;

    fn test_world() -> World {
        let mut w = World::new(WorldMeta::new("McpTest", 64, 4.0), 10.0);
        w.meta.name = "MCP Test Map".into();
        w.meta.author = "Tester".into();
        w
    }

    #[test]
    fn tool_definitions_have_unique_names_and_valid_schemas() {
        let defs = tool_definitions();
        assert!(defs.len() >= 25);
        let mut names = HashSet::new();
        for d in &defs {
            assert!(names.insert(d.name.clone()), "duplicate tool: {}", d.name);
            assert!(!d.description.is_empty());
            assert_eq!(d.input_schema["type"], "object");
        }
    }

    #[test]
    fn core_tools_place_find_transform_delete_and_render_2d() {
        let mut w = test_world();
        let db = ModelDb::new(PathBuf::new());
        let assets = dz_core::assets::from_paths(vec![
            "dz\\plants\\tree\\t_piceaabies_2s.p3d".into(),
            "dz\\structures\\residential\\house_1w01.p3d".into(),
        ]);

        // Place 2 objects
        let placed = run_core_tool(
            "objects_place",
            &json!({
                "objects": [
                    { "model": "dz\\plants\\tree\\t_piceaabies_2s.p3d", "x": 50.0, "z": 60.0, "yaw": 45.0 },
                    { "model": "dz\\structures\\residential\\house_1w01.p3d", "x": 100.0, "z": 120.0 }
                ]
            }),
            &mut w,
            None,
            &db,
            &assets,
            None,
        )
        .unwrap();
        assert!(placed.result.is_error.is_none());
        assert!(placed.undo.is_some());
        assert_eq!(w.objects.len(), 2);

        // Search assets
        let found_assets = run_core_tool("assets_search", &json!({ "query": "house" }), &mut w, None, &db, &assets, None).unwrap();
        let txt = match &found_assets.result.content[0] {
            crate::protocol::ContentBlock::Text { text } => text,
            _ => panic!("expected text"),
        };
        assert!(txt.contains("house_1w01.p3d"));

        // Find objects in radius
        let found = run_core_tool("objects_find", &json!({ "radius": [50.0, 60.0, 10.0] }), &mut w, None, &db, &assets, None).unwrap();
        let v: Value = match &found.result.content[0] {
            crate::protocol::ContentBlock::Text { text } => serde_json::from_str(text).unwrap(),
            _ => panic!("expected text"),
        };
        assert_eq!(v["total"], 1);
        let id0 = v["objects"][0]["id"].as_u64().unwrap() as u32;

        // Transform object
        let tr = run_core_tool("objects_transform", &json!({ "ids": [id0], "dx": 5.0, "dyaw": 90.0 }), &mut w, None, &db, &assets, None).unwrap();
        assert!(tr.undo.is_some());
        assert!((w.objects.get(id0).unwrap().x - 55.0).abs() < 1e-3);

        // Shape & Keypoint
        let sh = run_core_tool("shape_create", &json!({ "kind": "polygon", "points": [[10,10],[20,10],[20,20]] }), &mut w, None, &db, &assets, None).unwrap();
        assert!(sh.result.is_error.is_none());
        assert_eq!(w.shape_layers[0].shapes.len(), 1);

        let kp = run_core_tool("keypoint_upsert", &json!({ "name": "TestTown", "x": 80.0, "z": 80.0 }), &mut w, None, &db, &assets, None).unwrap();
        assert!(kp.result.is_error.is_none());
        assert_eq!(w.keypoints.len(), 1);

        // Render 2D map PNG
        let img = run_core_tool("render_map_2d", &json!({ "size": 256 }), &mut w, None, &db, &assets, None).unwrap();
        assert!(img.result.is_error.is_none());
        assert!(img.result.content.iter().any(|c| matches!(c, crate::protocol::ContentBlock::Image { mime_type, data } if mime_type == "image/png" && data.starts_with("iVBOR"))));

        // Delete object
        let del = run_core_tool("objects_delete", &json!({ "ids": [id0] }), &mut w, None, &db, &assets, None).unwrap();
        assert!(del.undo.is_some());
        assert_eq!(w.objects.len(), 1);
    }
}
