//! Live MCP server bridge embedded in DZ World Editor.
//!
//! Runs a localhost-only HTTP JSON-RPC 2.0 endpoint on a background thread and dispatches
//! requests onto the main UI thread in `App::tick()` so every edit integrates with Undo/Redo,
//! live 3D/2D rendering, camera control, and viewport screenshots.
use crate::app::{App, ViewMode};
use dz_mcp::http::{default_discovery_path, HttpServer};
use dz_mcp::protocol::{
    initialize_result, CallToolResult, RpcRequest, RpcResponse, ERR_INTERNAL,
    ERR_INVALID_PARAMS, ERR_METHOD_NOT_FOUND,
};
use dz_mcp::tools;
use eframe::egui;
use image::{ColorType, ImageEncoder};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct PendingCall {
    req: RpcRequest,
    reply: Sender<Option<RpcResponse>>,
}

struct PendingShot {
    id: Value,
    reply: Sender<Option<RpcResponse>>,
    started: Instant,
}

pub struct McpBridge {
    server: Option<HttpServer>,
    tx: Sender<PendingCall>,
    rx: Receiver<PendingCall>,
    pending_shot: Option<PendingShot>,
    pub last_error: Option<String>,
    pub requests_handled: u64,
    pub last_tool: String,
}

impl Default for McpBridge {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            server: None,
            tx,
            rx,
            pending_shot: None,
            last_error: None,
            requests_handled: 0,
            last_tool: String::new(),
        }
    }
}

impl McpBridge {
    pub fn port(&self) -> Option<u16> {
        self.server.as_ref().map(HttpServer::port)
    }

    pub fn sync_with_settings(&mut self, ctx: &egui::Context, enabled: bool, port: u16) {
        let env_port = std::env::var("DZWE_MCP_PORT").ok().and_then(|s| s.parse::<u16>().ok());
        let want_enabled = enabled || env_port.is_some();
        let want_port = env_port.unwrap_or(port);

        if !want_enabled {
            self.stop();
            return;
        }
        if let Some(s) = &self.server {
            if s.port() == want_port || want_port == 0 {
                return;
            }
            self.stop();
        }
        self.start(ctx, want_port);
    }

    fn start(&mut self, ctx: &egui::Context, port: u16) {
        let tx = self.tx.clone();
        let ctx_bg = ctx.clone();
        let handler: dz_mcp::http::RpcHandler = Arc::new(move |req| {
            let is_notification = req.id.is_none();
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx.send(PendingCall { req, reply: reply_tx }).is_err() {
                return None;
            }
            ctx_bg.request_repaint();
            if is_notification {
                return None;
            }
            match reply_rx.recv_timeout(Duration::from_secs(60)) {
                Ok(resp) => resp,
                Err(_) => Some(RpcResponse::err(
                    Value::Null,
                    ERR_INTERNAL,
                    "Editor timed out while handling MCP request",
                )),
            }
        });

        let discovery = std::env::var_os("DZWE_MCP_DISCOVERY")
            .map(PathBuf::from)
            .unwrap_or_else(default_discovery_path);

        match HttpServer::start(port, crate::updater::version().into(), Some(discovery), handler) {
            Ok(srv) => {
                self.last_error = None;
                self.server = Some(srv);
            }
            Err(e) => {
                self.last_error = Some(e.to_string());
                self.server = None;
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(s) = self.server.take() {
            s.stop();
        }
        self.pending_shot = None;
        self.last_error = None;
    }

    /// Generates a ready-to-paste `mcpServers` JSON snippet for Claude Desktop / Cursor / Antigravity.
    pub fn client_config_snippet(&self) -> String {
        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("dzwe-mcp.exe")))
            .filter(|p| p.is_file())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "dzwe-mcp.exe".into());
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "dz-world-editor": {
                    "command": exe
                }
            }
        }))
        .unwrap_or_default()
    }
}

/// Processes any queued MCP requests on the main UI thread. Called from `App::tick()`.
pub fn poll(app: &mut App) {
    // Expire a screenshot wait if the backend never delivered one.
    if let Some(ps) = &app.mcp.pending_shot {
        if ps.started.elapsed() > Duration::from_secs(10) {
            if let Some(ps) = app.mcp.pending_shot.take() {
                let res = CallToolResult::error("Timed out waiting for viewport screenshot");
                let _ = ps.reply.send(Some(RpcResponse::ok(ps.id, serde_json::to_value(res).unwrap_or_default())));
            }
        }
    }

    let mut batch = Vec::new();
    while let Ok(call) = app.mcp.rx.try_recv() {
        batch.push(call);
    }
    for call in batch {
        handle_request(app, call);
    }
}

/// Delivers a captured egui screenshot to a waiting `viewport_screenshot` MCP call.
pub fn deliver_screenshot(app: &mut App, image: &egui::ColorImage) -> bool {
    let Some(ps) = app.mcp.pending_shot.take() else {
        return false;
    };
    let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    let mut png = Vec::new();
    let res = match image::codecs::png::PngEncoder::new(&mut png).write_image(
        &rgba,
        image.width() as u32,
        image.height() as u32,
        ColorType::Rgba8.into(),
    ) {
        Ok(()) => CallToolResult::image_png(
            &png,
            Some(format!("Live DZ World Editor viewport ({}x{}).", image.width(), image.height())),
        ),
        Err(e) => CallToolResult::error(format!("PNG encode failed: {e}")),
    };
    let _ = ps.reply.send(Some(RpcResponse::ok(ps.id, serde_json::to_value(res).unwrap_or_default())));
    true
}

fn handle_request(app: &mut App, call: PendingCall) {
    let Some(id) = call.req.id.clone() else {
        // Notification (e.g. notifications/initialized) — no reply expected.
        let _ = call.reply.send(None);
        return;
    };

    app.mcp.requests_handled += 1;
    let params = call.req.params.unwrap_or(Value::Null);

    let resp = match call.req.method.as_str() {
        "initialize" => RpcResponse::ok(id, initialize_result(crate::updater::version())),
        "ping" => RpcResponse::ok(id, json!({})),
        "tools/list" => RpcResponse::ok(id, json!({ "tools": tools::tool_definitions() })),
        "resources/list" => RpcResponse::ok(id, json!({ "resources": tools::resource_definitions() })),
        "resources/read" => {
            let uri = params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            match &app.doc {
                Some(doc) => match tools::read_resource(uri, &doc.world, doc.dir.as_deref()) {
                    Ok(text) => RpcResponse::ok(
                        id,
                        json!({
                            "contents": [{
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": text
                            }]
                        }),
                    ),
                    Err(e) => RpcResponse::err(id, ERR_INVALID_PARAMS, e),
                },
                None => RpcResponse::err(id, ERR_INTERNAL, "No project is currently open in DZ World Editor"),
            }
        }
        "tools/call" => {
            let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
                let _ = call.reply.send(Some(RpcResponse::err(id, ERR_INVALID_PARAMS, "Missing tool 'name'")));
                return;
            };
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            app.mcp.last_tool = name.to_string();

            // Enforce configured permission level.
            let needed = tools::required_permission(name);
            let granted = app.settings.mcp.permission;
            if !granted.allows(needed) {
                let msg = format!(
                    "Tool '{name}' requires {needed:?} permission, but MCP is set to {granted:?} in Edit > Settings > AI / MCP."
                );
                let res = CallToolResult::error(msg);
                let _ = call.reply.send(Some(RpcResponse::ok(id, serde_json::to_value(res).unwrap_or_default())));
                return;
            }

            // Live viewport screenshot is asynchronous (captured on next frame).
            if name == "viewport_screenshot" {
                if app.mcp.pending_shot.is_some() {
                    let res = CallToolResult::error("Another viewport_screenshot is already in progress");
                    let _ = call.reply.send(Some(RpcResponse::ok(id, serde_json::to_value(res).unwrap_or_default())));
                    return;
                }
                app.mcp.pending_shot = Some(PendingShot {
                    id,
                    reply: call.reply,
                    started: Instant::now(),
                });
                app.ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                app.ctx.request_repaint();
                return;
            }

            let res = dispatch_tool(app, name, &args);
            app.ctx.request_repaint();
            RpcResponse::ok(id, serde_json::to_value(res).unwrap_or_default())
        }
        other => RpcResponse::err(id, ERR_METHOD_NOT_FOUND, format!("Unknown method: {other}")),
    };

    let _ = call.reply.send(Some(resp));
}

fn dispatch_tool(app: &mut App, name: &str, args: &Value) -> CallToolResult {
    // Tools that work without a project or act on live editor GUI state directly.
    match name {
        "camera_get" => {
            let mode = match app.view_mode {
                ViewMode::Perspective => "perspective",
                ViewMode::Top => "top",
                ViewMode::Split => "split",
            };
            return CallToolResult::json(&json!({
                "pos": app.camera.pos,
                "yaw_deg": app.camera.yaw.to_degrees(),
                "pitch_deg": app.camera.pitch.to_degrees(),
                "speed": app.camera.speed,
                "view_mode": mode,
                "top_center": app.top_center,
                "top_mpp": app.top_mpp,
            }));
        }
        "camera_set" => {
            let Some(x) = args.get("x").and_then(|v| v.as_f64()).map(|v| v as f32) else {
                return CallToolResult::error("Missing numeric 'x'");
            };
            let Some(z) = args.get("z").and_then(|v| v.as_f64()).map(|v| v as f32) else {
                return CallToolResult::error("Missing numeric 'z'");
            };
            let y = args.get("y").and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or_else(|| {
                app.doc
                    .as_ref()
                    .map(|d| d.world.height.sample(x, z).max(d.world.meta.sea_level) + 40.0)
                    .unwrap_or(50.0)
            });
            app.camera.pos = [x, y, z];
            if let Some(yaw) = args.get("yaw").and_then(|v| v.as_f64()) {
                app.camera.yaw = (yaw as f32).to_radians();
            }
            if let Some(pitch) = args.get("pitch").and_then(|v| v.as_f64()) {
                app.camera.pitch = (pitch as f32).clamp(-89.0, 89.0).to_radians();
            }
            if let Some(vm) = args.get("view_mode").and_then(|v| v.as_str()) {
                app.view_mode = match vm {
                    "top" => ViewMode::Top,
                    "split" => ViewMode::Split,
                    _ => ViewMode::Perspective,
                };
            }
            app.top_center = [x, z];
            return CallToolResult::json(&json!({
                "pos": app.camera.pos,
                "yaw_deg": app.camera.yaw.to_degrees(),
                "pitch_deg": app.camera.pitch.to_degrees(),
            }));
        }
        "camera_goto" => {
            let Some(query) = args.get("query").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()) else {
                return CallToolResult::error("Missing 'query'");
            };
            let Some(doc) = &app.doc else {
                return CallToolResult::error("No project is currently open");
            };
            let found = dz_core::goto::find(&doc.world, query);
            let Some(first) = found.into_iter().next() else {
                return CallToolResult::error(format!("Nothing matching '{query}' found on the map"));
            };
            let spot = first.spot;
            let label = first.label.clone();
            crate::goto::fly_to(app, spot);
            return CallToolResult::json(&json!({
                "label": label,
                "x": spot.x,
                "z": spot.z,
                "radius": spot.radius,
                "camera_pos": app.camera.pos,
            }));
        }
        "selection_get" => {
            let ids: Vec<u32> = app.selection.iter().copied().collect();
            let sample: Vec<Value> = if let Some(doc) = &app.doc {
                ids.iter()
                    .take(50)
                    .filter_map(|&id| {
                        let o = doc.world.objects.get(id)?;
                        Some(json!({
                            "id": id,
                            "model": doc.world.objects.model_path(o),
                            "x": o.x,
                            "z": o.z,
                            "layer": o.layer(),
                        }))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            return CallToolResult::json(&json!({
                "count": ids.len(),
                "ids": ids.iter().take(500).copied().collect::<Vec<_>>(),
                "objects": sample,
            }));
        }
        "selection_set" => {
            let Some(arr) = args.get("ids").and_then(|v| v.as_array()) else {
                return CallToolResult::error("Missing 'ids' array");
            };
            let Some(doc) = &app.doc else {
                return CallToolResult::error("No project is currently open");
            };
            app.selection.clear();
            for v in arr {
                if let Some(id) = v.as_u64().map(|n| n as u32) {
                    if doc.world.objects.get(id).is_some() {
                        app.selection.insert(id);
                    }
                }
            }
            app.selection_rev += 1;
            return CallToolResult::json(&json!({ "selected": app.selection.len() }));
        }
        "undo" => {
            if app.doc.is_none() {
                return CallToolResult::error("No project is currently open");
            }
            app.undo();
            return CallToolResult::json(&json!({ "undone": true }));
        }
        "redo" => {
            if app.doc.is_none() {
                return CallToolResult::error("No project is currently open");
            }
            app.redo();
            return CallToolResult::json(&json!({ "redone": true }));
        }
        "project_save" => {
            if app.doc.is_none() {
                return CallToolResult::error("No project is currently open");
            }
            if app.doc.as_ref().and_then(|d| d.dir.as_ref()).is_none() {
                return CallToolResult::error("Project has not been saved to a folder yet; save it once from the editor UI first");
            }
            let ok = app.save(None);
            return CallToolResult::json(&json!({ "saved": ok }));
        }
        "generator_run" => {
            let Some(id) = args.get("id").and_then(|v| v.as_u64()) else {
                return CallToolResult::error("Missing 'id'");
            };
            let exists = app
                .doc
                .as_ref()
                .is_some_and(|d| d.world.generators.iter().any(|g| g.id == id));
            if !exists {
                return CallToolResult::error(format!("Generator {id} not found on the open map"));
            }
            app.queue_generator(id);
            return CallToolResult::json(&json!({ "queued": true, "id": id }));
        }
        "road_create" => {
            if app.doc.is_none() {
                return CallToolResult::error("No project is currently open");
            }
            if app.task.is_some() {
                return CallToolResult::error("Another background task is still running in the editor");
            }
            let Some(pts_arr) = args.get("points").and_then(|v| v.as_array()).filter(|a| a.len() >= 2) else {
                return CallToolResult::error("'points' must contain at least 2 [x, z] waypoints");
            };
            let mut points = Vec::with_capacity(pts_arr.len());
            for pt in pts_arr {
                let Some(a) = pt.as_array().filter(|a| a.len() == 2) else {
                    return CallToolResult::error("Each point must be [x, z]");
                };
                points.push([a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32]);
            }
            let family = args
                .get("family")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("asf2")
                .to_string();
            let terrain_route = args.get("terrain_route").and_then(|v| v.as_bool()).unwrap_or(true);
            let grade = args.get("grade").and_then(|v| v.as_bool()).unwrap_or(true);
            let routing = app.line.routing.clone();
            let req = app.route_request(family.clone(), points.clone(), terrain_route, routing);
            app.start_route(req, None, None, grade);
            return CallToolResult::json(&json!({
                "started": true,
                "family": family,
                "waypoints": points.len(),
                "grade": grade,
            }));
        }
        "road_update" => {
            let Some(id) = args.get("id").and_then(|v| v.as_u64()) else {
                return CallToolResult::error("Missing 'id'");
            };
            if app.task.is_some() {
                return CallToolResult::error("Another background task is still running in the editor");
            }
            let Some(doc) = &mut app.doc else {
                return CallToolResult::error("No project is currently open");
            };
            let Some(idx) = doc.world.routes.iter().position(|r| r.id == id) else {
                return CallToolResult::error(format!("Road route {id} not found"));
            };
            let before_pts = doc.world.routes[idx].points.clone();
            let mut needs_refit = false;
            if let Some(pts_arr) = args.get("points").and_then(|v| v.as_array()) {
                if pts_arr.len() < 2 {
                    return CallToolResult::error("'points' must contain at least 2 [x, z] waypoints");
                }
                let mut points = Vec::with_capacity(pts_arr.len());
                for pt in pts_arr {
                    let Some(a) = pt.as_array().filter(|a| a.len() == 2) else {
                        return CallToolResult::error("Each point must be [x, z]");
                    };
                    points.push([a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32]);
                }
                doc.world.routes[idx].points = points;
                needs_refit = true;
            }
            if let Some(fam) = args.get("family").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                doc.world.routes[idx].family = fam.to_string();
                needs_refit = true;
            }
            if let Some(name) = args.get("name").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                doc.world.routes[idx].name = name.to_string();
            }
            if needs_refit {
                app.fit_route_again(idx, before_pts);
            }
            return CallToolResult::json(&json!({ "updated": true, "id": id, "refitting": needs_refit }));
        }
        "road_flatten_terrain" => {
            let Some(id) = args.get("id").and_then(|v| v.as_u64()) else {
                return CallToolResult::error("Missing 'id'");
            };
            let idx = {
                let Some(doc) = &mut app.doc else {
                    return CallToolResult::error("No project is currently open");
                };
                let Some(idx) = doc.world.routes.iter().position(|r| r.id == id) else {
                    return CallToolResult::error(format!("Road route {id} not found"));
                };
                doc.world.routes[idx].grade = true;
                if let Some(w) = args.get("grade_width").and_then(|v| v.as_f64()) {
                    doc.world.routes[idx].grade_width = (w as f32).max(1.0);
                }
                if let Some(f) = args.get("grade_falloff").and_then(|v| v.as_f64()) {
                    doc.world.routes[idx].grade_falloff = (f as f32).max(0.0);
                }
                idx
            };
            app.route_grading_changed(idx);
            return CallToolResult::json(&json!({ "flattened": true, "id": id }));
        }
        _ => {}
    }

    // Phase 2A: User Library tools (work even without an open project!).
    if name == "library_prefab_place" {
        let Some(doc) = &mut app.doc else {
            return CallToolResult::error("No project is currently open in DZ World Editor");
        };
        let outcome = dz_mcp::library_tools::handle_prefab_place(args, &app.library, &mut doc.world);
        if let Some((label, change)) = outcome.undo {
            doc.history.push(label, change);
        }
        if outcome.dirty.objects {
            doc.dirty.objects = true;
            app.selection_rev += 1;
            app.outliner_rev += 1;
        }
        return outcome.result;
    }
    if name == "library_prefab_upsert" {
        let world_ref = app.doc.as_ref().map(|d| &d.world);
        let (result, dirty) = dz_mcp::library_tools::handle_prefab_upsert(args, &mut app.library, world_ref);
        if dirty {
            app.lib_dirty = true;
            let _ = app.library.save(&crate::library_ui::library_path());
        }
        return result;
    }
    if name == "library_generator_add_prefab" && args.get("map_generator_id").is_some() {
        let Some(gid) = args.get("map_generator_id").and_then(|v| v.as_u64()) else {
            return CallToolResult::error("Invalid 'map_generator_id'");
        };
        let Some(prefab) = dz_mcp::library_tools::find_prefab(&app.library, args).cloned() else {
            return CallToolResult::error("Prefab not found in user library (provide 'prefab_id' or 'prefab_name')");
        };
        let Some(doc) = &mut app.doc else {
            return CallToolResult::error("No project is currently open");
        };
        let Some(gi) = doc.world.generators.iter().position(|g| g.id == gid) else {
            return CallToolResult::error(format!("Map generator {gid} not found"));
        };
        let before = doc.world.generators.clone();
        let dz_core::library::GeneratorKind::Town(town) = &mut doc.world.generators[gi].kind else {
            return CallToolResult::error("Target map generator is not a Village/Town/City (Town) generator");
        };
        return match dz_mcp::library_tools::apply_prefab_to_town(town, &prefab, args) {
            Ok(summary) => {
                doc.history.push(
                    format!("MCP: Add prefab '{}' to Town generator", prefab.name),
                    dz_core::edit::Change::Generators(before),
                );
                app.outliner_rev += 1;
                CallToolResult::json(&summary)
            }
            Err(e) => CallToolResult::error(e),
        };
    }
    if let Some((result, dirty)) =
        dz_mcp::library_tools::run_library_tool(name, args, &mut app.library, &app.built_in)
    {
        if dirty {
            app.lib_dirty = true;
            let _ = app.library.save(&crate::library_ui::library_path());
        }
        return result;
    }

    // Fill live camera into `saved_view_save` if caller omitted pos.
    let mut patched_args;
    let effective_args = if name == "saved_view_save" && args.get("pos").is_none() {
        patched_args = args.clone();
        if let Some(obj) = patched_args.as_object_mut() {
            obj.insert("pos".into(), json!(app.camera.pos));
            obj.entry("yaw").or_insert_with(|| json!(app.camera.yaw.to_degrees()));
            obj.entry("pitch").or_insert_with(|| json!(app.camera.pitch.to_degrees()));
        }
        &patched_args
    } else {
        args
    };

    let work_drive = app.settings.tools.work_drive.clone();
    let wd_opt = (!work_drive.as_os_str().is_empty()).then_some(work_drive.as_path());
    let tools_paths = app.settings.tools.clone();
    let assets = app.assets.clone();
    let db = app.db.clone();

    // Phase 2B: Map generators, terrain modifiers, surface auto-paint, roads, export/build.
    let p2_res = if let Some(doc) = &mut app.doc {
        dz_mcp::world_gen_tools::run_phase2_tool(
            name,
            args,
            &mut doc.world,
            &app.library,
            &app.built_in,
            &db,
            &tools_paths,
        )
    } else {
        None
    };
    if let Some(p2) = p2_res {
        if let Some(doc) = &mut app.doc {
            if let Some((label, change)) = p2.core.undo {
                doc.history.push(label, change);
            }
            if p2.core.dirty.objects {
                doc.dirty.objects = true;
                let existing: Vec<u32> = app
                    .selection
                    .iter()
                    .copied()
                    .filter(|id| doc.world.objects.get(*id).is_some())
                    .collect();
                app.selection = existing.into_iter().collect();
                app.selection_rev += 1;
            }
            if p2.core.dirty.meta || p2.core.dirty.objects {
                app.outliner_rev += 1;
            }
        }
        if p2.height_changed {
            app.whole_height_changed();
        }
        if p2.mask_changed {
            if let Some(r) = app.doc.as_ref().map(|d| d.world.height.full_rect()) {
                app.mask_changed(r);
            }
        }
        if p2.satellite_changed {
            if let Some((w, h)) = app.doc.as_ref().and_then(|d| d.world.satellite.as_ref().map(|s| (s.width, s.height))) {
                app.satellite_changed(dz_core::satmod::PixelRect { x0: 0, y0: 0, x1: w, y1: h });
            }
        }
        if p2.layers_changed {
            app.push_palette();
        }
        if let Some(gid) = p2.queue_generator {
            app.queue_generator(gid);
        }
        return p2.core.result;
    }

    let Some(doc) = &mut app.doc else {
        return CallToolResult::error("No project is currently open in DZ World Editor");
    };
    let dir = doc.dir.clone();

    let outcome_opt = tools::run_core_tool(
        name,
        effective_args,
        &mut doc.world,
        dir.as_deref(),
        &db,
        &assets,
        wd_opt,
    )
    .or_else(|| dz_mcp::mission_tools::run_mission_tool(name, args, &mut doc.world, &db));

    let Some(outcome) = outcome_opt else {
        return CallToolResult::error(format!("Unknown tool: {name}"));
    };

    if let Some((label, change)) = outcome.undo {
        doc.history.push(label, change);
    }
    if outcome.dirty.objects {
        doc.dirty.objects = true;
        let existing: Vec<u32> = app
            .selection
            .iter()
            .copied()
            .filter(|id| doc.world.objects.get(*id).is_some())
            .collect();
        app.selection = existing.into_iter().collect();
        app.selection_rev += 1;
        app.outliner_rev += 1;
    } else if outcome.dirty.shapes || outcome.dirty.keypoints || outcome.dirty.meta {
        app.outliner_rev += 1;
    }

    outcome.result
}
