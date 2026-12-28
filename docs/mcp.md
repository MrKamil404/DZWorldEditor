# AI / MCP server

DZ World Editor has a built-in **Model Context Protocol (MCP)** server. It lets an AI assistant
(Claude Desktop, Claude Code, Cursor, Antigravity, VS Code) see and edit the open map live, with
every change added to the editor's **Undo** history (`Ctrl+Z`).

## Turning it on

1. Open **Edit > Settings > AI / MCP** (or click the MCP status badge in the bottom status bar).
2. Turn on **Enable MCP server**.
3. Pick an **Access level**:
   * **Read-only**: inspect the project, sample heights and slopes, search models and placed
     objects, browse your library and mission files, move the camera, take 2D/3D screenshots and
     run checks. Nothing on the map is changed.
   * **Edit (with Undo)**: also place, move, rotate, scale, replace or delete objects; manage
     layers, shapes and key points; create folders, forest/object presets, prefabs and custom
     generators in your library; attach and run map generators; add, edit or clear terrain
     modifiers and sculpt the ground; paint surfaces and regenerate the satellite; create, edit
     and grade roads; and edit mission files (`types.xml`, `mapgrouppos.xml`, player spawns,
     territories).
   * **Full (includes Save)**: also save the project to disk, export to `P:\<map_id>` and build
     PBOs with AddonBuilder.
4. Click **Copy MCP config** and paste the JSON into your AI client's MCP configuration file:

```json
{
  "mcpServers": {
    "dz-world-editor": {
      "command": "path\\to\\dzwe-mcp.exe"
    }
  }
}
```

## How it connects

The editor listens only on `127.0.0.1` (default port `37920`) and writes a random per-session
token to `%LOCALAPPDATA%\DZWorldEditor\mcp-live.json`. Requests from other hosts or browser
origins are rejected.

The companion `dzwe-mcp.exe` program bridges standard `stdio` MCP clients to the running editor
automatically. You can start your AI client before opening DZ World Editor: as soon as you open
the editor with MCP enabled, tool calls start working.

## Examples of what you can ask

* *"Check the map for floating objects and drop them to the ground."*
* *"Take a screenshot of the 3D view and render a 2D map so we can plan a new village."*
* *"Create a folder `#prefabs/House-plots`, save my selected objects as a prefab with role `Home`, and attach it to my Village generator."*
* *"Paint `cp_gravel` inside the village yard polygon and update the satellite image from the mask."*
* *"Build an `asf2` road between these two towns and flatten the terrain under it."*
* *"Clear all terrain modifiers whose name contains `Test`."*
* *"Regenerate `mapgrouppos.xml` for the new buildings and increase military Tier 3 weapon nominals by 20%."*

## Available tools (85)

### Project, views, objects, shapes, key points and checks
* **Project**: `project_info`, `project_save`
* **Views and camera**: `render_map_2d` (returns a PNG image), `viewport_screenshot` (returns a
  live 3D/2D PNG screenshot), `camera_get`, `camera_set`, `camera_goto`, `saved_views_list`,
  `saved_view_save`
* **Assets and objects**: `assets_search` (supports everyday words in four languages, `in:` and
  `-exclude`), `model_info`, `objects_find`, `objects_stats`, `objects_place`,
  `objects_transform`, `objects_delete`, `objects_replace_model`, `object_layers_list`,
  `object_layer_manage`
* **Shapes and key points**: `shapes_list`, `shape_create`, `shape_update`, `shape_delete`,
  `shape_layer_manage`, `keypoints_list`, `keypoint_upsert`, `keypoint_delete`
* **Quality and history**: `map_check`, `map_repair`, `selection_get`, `selection_set`, `undo`,
  `redo`

### Terrain, surfaces and satellite
* **Terrain**: `terrain_sample`, `terrain_stats`, `terrain_modifier_add`,
  `terrain_modifier_update`, `terrain_modifier_delete`, `terrain_modifiers_clear`, `terrain_sculpt`
* **Surfaces and satellite**: `surface_auto_paint`, `surface_paint_area`, `surface_paint_shape`,
  `surface_layer_manage`, `satellite_update`

### Library, prefabs, generators, roads and build
* **Library folders and presets**: `library_list`, `library_builtin_inspect`,
  `library_folder_manage`, `library_forest_preset_upsert`, `library_object_preset_upsert`,
  `library_preset_inspect`, `library_preset_delete`
* **Prefabs**: `library_prefab_inspect`, `library_prefab_upsert`, `library_prefab_place`,
  `library_prefab_delete`, `library_generator_add_prefab`
* **Custom and map generators**: `library_generator_inspect`, `library_generator_create`,
  `library_generator_update`, `library_generator_delete`, `generators_list`, `generator_inspect`,
  `generator_attach`, `generator_update`, `generator_run`, `generator_delete`
* **Roads**: `roads_list`, `road_create`, `road_update`, `road_flatten_terrain`, `road_delete`
* **Export and build**: `map_export`, `map_build_pbo`

### Server mission and Central Economy
* **Overview and checks**: `mission_info`, `mission_validate`
* **Loot economy (`types.xml`)**: `mission_types_query`, `mission_types_patch`
* **Events, spawnables and heatmap**: `mission_events_list`, `mission_spawnables_get`,
  `mission_loot_heatmap` (returns a PNG heatmap)
* **Buildings, player spawns and territories**: `mission_mapgrouppos_generate`,
  `mission_playerspawns_get`, `mission_playerspawns_patch`, `mission_environment_get`,
  `mission_environment_patch`

### Read-only resources
* `dzwe://project/summary`
* `dzwe://project/layers`
* `dzwe://project/keypoints`
