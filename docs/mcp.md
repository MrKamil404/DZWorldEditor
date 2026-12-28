# AI / MCP Server

DZ World Editor includes a built-in **Model Context Protocol (MCP)** server so AI assistants (Claude Desktop, Claude Code, Cursor, Antigravity, VS Code Copilot) can inspect and edit the open map live, with full Undo/Redo support.

## Turning it on

1. Open **Edit > Settings > AI / MCP**.
2. Turn on **Enable MCP server**.
3. Choose an **Access level**:
   - **Read-only**: inspect the map, sample terrain, search models and objects, browse your library and mission files, move the camera, take 2D/3D screenshots, and run checks.
   - **Edit (with Undo)**: also place, transform, replace or delete objects, manage layers, shapes, key points, library folders, forest/object presets, custom generators, map generators, terrain modifiers, surface auto-painting, roads, and mission `types.xml`, plus undo/redo.
   - **Full (includes Save)**: also save the project, export to `P:\<map_id>`, and build PBOs with AddonBuilder.
4. Click **Copy MCP config** and paste the JSON into your AI client's MCP configuration file.

The server listens only on `127.0.0.1` (default port `37920`) and requires a random per-session token written to `%LOCALAPPDATA%\DZWorldEditor\mcp-live.json`. The companion `dzwe-mcp.exe` binary bridges standard `stdio` MCP clients to the running editor automatically.

## Available tools (62 tools across Phases 1–3)

### Phase 1 — Project, Views, Terrain, Objects, Shapes, Key Points & Checks
- **Project**: `project_info`, `project_save`
- **Views & camera**: `render_map_2d` (returns PNG), `viewport_screenshot` (returns live 3D/2D PNG), `camera_get`, `camera_set`, `camera_goto`, `saved_views_list`, `saved_view_save`
- **Terrain**: `terrain_sample`, `terrain_stats`
- **Assets & objects**: `assets_search`, `model_info`, `objects_find`, `objects_stats`, `objects_place`, `objects_transform`, `objects_delete`, `objects_replace_model`, `object_layers_list`, `object_layer_manage`
- **Shapes & key points**: `shapes_list`, `shape_create`, `shape_delete`, `keypoints_list`, `keypoint_upsert`, `keypoint_delete`
- **Quality & history**: `map_check`, `map_repair`, `selection_get`, `selection_set`, `undo`, `redo`

### Phase 2 — User Library, Generators, Terrain Modifiers, Roads & Build
- **User library & folders**: `library_list`, `library_builtin_inspect`, `library_folder_manage`, `library_forest_preset_upsert`, `library_object_preset_upsert`, `library_prefab_inspect`, `library_prefab_upsert`, `library_prefab_delete`, `library_generator_create`, `library_generator_update`, `library_generator_delete`, `library_generator_add_prefab`
- **Map generators**: `generators_list`, `generator_attach`, `generator_run`, `generator_delete`
- **Terrain & surfaces**: `terrain_modifier_add`, `surface_auto_paint`
- **Roads**: `roads_list`, `road_delete`
- **Export & build**: `map_export`, `map_build_pbo`

### Phase 3 — Server Mission & Central Economy (CE)
- **Inspection & validation**: `mission_info`, `mission_validate`
- **Loot economy (`types.xml`)**: `mission_types_query`, `mission_types_patch`
- **Events & spawnables**: `mission_events_list`, `mission_spawnables_get`
- **Visualisation**: `mission_loot_heatmap` (returns PNG)

### Resources
- `dzwe://project/summary`, `dzwe://project/layers`, `dzwe://project/keypoints`
