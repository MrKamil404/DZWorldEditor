# DZ World Editor

**A complete DayZ map editor in one program.** Shape the terrain, paint surfaces, place objects, draw roads and railways,
generate forests and rivers, edit the server mission, then build the map and start it in the game, without leaving the editor.

![A town in the 3D view](docs/screenshots/town.jpg)

[**Download the latest release**](https://github.com/MrKamil404/DZWorldEditor/releases/latest) · [Support the project](https://buymeacoffee.com/mrkamil404) · Written in Rust · Windows 10/11 · English, Polish, German and Russian

## Features

- **Live 3D and 2D views** of the whole map with real DayZ models, textures, satellite image, water, DayZ HDR filmic lighting (with Auto exposure, Bloom, Sun shafts, HBAO+ and 3-cascade shadows), terrain-projected roads and decals, and config-driven clutter draw distance; DayZ slope and object density heatmaps, a split view, a minimap, full screen and a view in a window of its own. Project saves remember your 3D camera position
- **Walk mode** (`Alt+W`, or drag the **Walk** button onto the view): walk your map as a DayZ character with animations, collisions, jumping/climbing, crouching, prone, ladders, opening doors (`F`), swimming, focus zoom (hold right mouse button) and 1PP/3PP view (`V`)
- **Performance tab**: live CPU/GPU frame-time graph, `1% low` FPS, VRAM budget & evictions, object culling breakdown and copyable diagnostic report right beside Outliner and History
- **All commands** (F1): a list you search by typing, for any command with its key, a place, a model on the map, an object layer (hide, show, select, move the selection to it), a surface to paint with, a forest preset or a saved view; `every 3` keeps, deletes or replaces one object of every three along a fence or a row of lamps, see [docs/commands.md](docs/commands.md)
- **Getting around**: go to a key point, a map grid square or a position, saved camera views, a ruler for lengths, climbs and areas, and the sun at any time of day
- **Sky of the game**: the 3D view shows the clouds, far hills, haze and colours of the game's own sky, from a clear day to a storm and from sunrise to night
- **Maps of real places**: choose a place on the Earth and a DayZ map size, and the editor downloads its satellite picture (worldwide, or open orthophotos of Poland, Czechia, Austria and the USA), heights and OpenStreetMap shapes, paints the surface mask from the picture and the shapes, places the game's buildings in the outlines of the real ones, builds the roads from the game's road pieces and adds forest, field, river and stream generators. No account or API key is needed, see [docs/real-places.md](docs/real-places.md)
- **Terrain** sculpting brushes (with rain and landslide erosion), terrain holes (with Cut/Eraser mode, automatic single-cell grid, and ground round them exported to Blender as OBJ and the finished cave or tunnel mouth put back in place), procedural terrain (including volcanic islands, fjords, sand desert and karst), hydraulic and thermal erosion, terraces, 14 built-in terrain stamps (craters, hills, mesas, bomb fields, trenches, cliffs, levees, pond basins, plus your own pictures or pieces of terrain) and non-destructive modifiers
- **Surface painting** with a brush that can keep to ground of a chosen height, slope, wetness or distance to water and roads (the satellite brushes can too), per-tile limits that match what the game can render (up to six surfaces per tile, with excess-pixel highlighting and configurable tile fixes in Project settings) and a view that shows the surfaces as the built map will. Layers are known by their texture, as the game knows them, each gets a mask colour of its own, and trees, bushes and stumps get the forest floor of their kind
- **Map surfaces** (`CfgSurfaces`): new surfaces for your own textures and changes to the game's, with grass, sounds and physics, and a material window for each layer
- **Satellite image** editing: bake objects, roads, water and decals into it, paint realistic ocean, river and pond water (with depth shading, ripples, shoreline foam, and above-water object awareness), a clone brush, a satellite painted from the surface mask (in the colours of the surfaces, with their textures, or in the look of Chernarus, Livonia or Sakhal) and a surface mask read from the satellite (by colour groups, by the natural colours of a real photo, or by colours you pick), all as modifiers that can be hidden, deleted or, for brush strokes, merged
- **Object placement** from a searchable Content Browser with scope tabs (`All | P:\ | Lib. | Mine`), map origin filter and list view (everyday words in four languages, and `in:plants`, `in:templates` or `generator:forest` to say where to look), with gizmos, angle snapping, full 3D snapping (presets, visual markers, smart guides, interactive base point `Shift+B` and surface snapping), turning an object with Shift before placing it, a radial context menu with 3D thumbnails of object variants, hide/isolate selection, painting objects with a brush, a Forest tab that paints forests from forest presets, prefabs, object and forest presets made from the selected objects, replacing models and undo
- **Find objects**: select objects by model, layer, size and the ground they stand on, and turn, size, move or thin them out together (a random part, or every N-th object along their line)
- **Rows of walls and fences**: drag copies out in a row with the copy gizmo, turn them about their joint, join them to the next piece with a gap, copy the direction of another object, and take the copies from an object preset (a broken fence now and then)
- **Roads and railways** fitted from the game's own parts, with embankments, bridges, level crossings and roundabouts
- **Generated roads** (experimental): road models the editor makes itself, with any curve and junctions at any angle, painted lines and signs, bridges and tunnels (also made of your own FBX, OBJ, glTF or P3D models, and bridges hanging from cables between your own pylons; see [docs/model-kits.md](docs/model-kits.md) and the samples in [samples/kits](samples/kits)) and railways with switches (their track also made of your own models), kits shared as `.dzkit` files, see [docs/roads.md](docs/roads.md#generated-roads-experimental)
- **Every vanilla road type** of Chernarus, Livonia, Sakhal and Takistan, and **crossroads** (`kr_*`) that roads start from or that go into a road, and a **Road catalog** for road types of your own
- **Biomes** for the whole map or for areas you draw: winter forest, first snow, taiga, steppe, desert, Mediterranean coast, swamp and more, laid out by climate, each with its ground, forests, rocks, ponds and lakes, and satellite; every part can be switched off and every biome edited and saved, see [docs/generators.md](docs/generators.md#biomes)
- **Planner**: a whole map made step by step, from the terrain through rivers, settlements, roads, buildings, airfields, castles, power lines and fields to forests, sea ice, road damage, deer stands and the baked satellite, each step with its settings, a preview on the map and an undo of its own, see [docs/generators.md](docs/generators.md#planner)
- **Settlement network, road network and railway network**: places for cities, towns, villages and hamlets chosen by the land and named in the style of the region; main roads, local roads and tracks with motorways, viaducts and interchanges; and railway networks with stations sized for each settlement, level crossings and buffer stops — including across multiple landmasses, see [docs/generators.md](docs/generators.md#settlement-network), [docs/roads.md](docs/roads.md#a-network-of-roads) and [docs/generators.md](docs/generators.md#railway-network)
- **Realistic terrain**: land shaped as the Earth shapes it, rock pushed up into ranges and worn by rivers into branching valleys, for the whole map or a shape, from a list of steps (coastline drawn as lines or polygons, uplift, river erosion, smoothing, height curve, sharp ridges, terraces, scree and more) with presets, ridge lines, areas and a painted uplift map, with a quick preview; on request each biome shapes its own land, from alps to swamps and dunes; the Biomes generator runs again afterwards so its streams follow the new valleys, see [docs/generators.md](docs/generators.md#realistic-terrain)
- **Villages, towns and cities** from one generator: streets built of the game's road parts that cross rivers on bridges, houses with their front to the road, terraces, housing estates, industrial districts, a square with a church, shops, civic compounds, cemeteries, roadside parking, zebra crossings and petrol stations, your own prefabs as plots and places, fenced plots with sheds and gardens, power poles, lamps and road signs, in the way of Chernarus, Livonia or Sakhal, with settings for all of it, see [docs/generators.md](docs/generators.md#villages-towns-and-cities)
- **Military bases** (outposts, medium bases and large complexes): barracks garrisons, field tent camps, roadblock checkpoints, command and radar sites, and motor pools with organic perimeters, grass/gravel yards, woodland pockets and access roads, see [docs/generators.md](docs/generators.md#military-bases)
- **Summer camps** (Chernarus pioneer resorts and Livonia woodland camps): wooden cabins with verandas facing into organic clearings, curved promenades, horseshoes or L-shapes, canteens or dining shelters, medical clinics, volleyball courts and football pitches, campfire rings, picnic terraces with sunshades, irregular perimeter fences with camp gates and signs, access roads, walkways, utilities and shade trees, see [docs/generators.md](docs/generators.md#summer-camps)
- **Airfields and runways** (civilian airfields, bush airstrips, military airfields, heavy airbases, and standalone concrete/asphalt/grass runways): fitted non-rectangular perimeters, custom runway numbers (`00–99`), grass grounds, fused service hangars, ATC/HQ compounds, Hesco tent camps, fuel tanks on grass with narrow access strips, hardened aircraft shelters along a shared branching taxiway spine, per-element **Prefabs**, and road keep-out zones, see [docs/generators.md](docs/generators.md#airfields) and [docs/generators.md](docs/generators.md#runways)
- **Medieval castles** (keeps and castle ruins in Chernarus and Livonia styles): hilltop stone keeps with inline wall bastions, matched corner walls, gatehouses, inner and outer baileys, wooden platforms, courtyard details and grass grounds, see [docs/generators.md](docs/generators.md#medieval-castles)
- **Sea ice** (sea ice fields and coastal ice shelves): floating sea ice floes, coastal pack ice shelves and pressure ridges over sea water, see [docs/generators.md](docs/generators.md#sea-ice)
- **Generators and built-in library** for forests (with orchard, windthrow, tundra and dead forest presets, rings of other presets behind the edge and conditions of the ground), orchards, vineyards, tree alleys, rivers, ponds, dams that fill the valley behind them, lakes in the hollows of the terrain, wetlands and marshes, coasts and beaches, cliffs, farm fields (with their number, size, direction, bend and crops, also painted into the satellite), road verges, railway surroundings, wrecks and road decals, road damage zones, roadblocks and checkpoints, objects on bends such as guardrails, grid areas (cemeteries, parking lots, container yards), trenches, tourist trails, things round buildings, snow on buildings, ivy on buildings, groups of buildings, fences (with closed corners, corner posts, wickets and gates, gaps and damaged stretches, shorter pieces at the ends, one fence between neighbouring plots, and postboxes and bins at gates), power lines, cableways and ski lifts, caves, mine adits and bunkers under the ground, plus built-in object presets, prefabs and Surface Painting biome presets
- **Library sharing**: export generators, presets, prefabs and your own biomes as `.dzwelib` files and import them on another computer
- **Objects for a server on the game's own maps**: open Chernarus, Livonia or another world of the game from the work drive with its ground, satellite image, place names and all its objects, place your own objects on it (also with generators, snow on buildings included), hide the game's objects, and edit the mission. Build writes them into the server mission, placed by the Object Spawner (`cfggameplay.json`) or by the DayZ Editor Loader (`.dze`, which can also hide objects). The game's ground, surfaces and objects stay as they are, see [docs/guide.md](docs/guide.md#maps-of-the-game)
- **Key points** for named places on the map, compatible with Terrain Builder, with signs with the names of cities and villages at their roads, in the look of the game, of several countries or your own
- **Map config**: the `CfgWorlds` entry of the map, with its base world, map grid, clutter, sea waves, atmosphere, ambient sound map, navmesh settings and main menu scenes
- **Terrain Builder, DayZ Editor and 2D map export**: import Terrain Builder projects, built WRP worlds, DayZ Editor (`.dze`) and Object Spawner JSON (`cfggameplay.json`), and export a 2D player map PNG (up to full map resolution) with contours, roads, separate building footprints and tree/bush canopy, grid, and place names in a chosen font and size
- **One-click build and test**: export, binarise with AddonBuilder and start a local server and client, after a **map check** that finds missing models and textures, floating, buried and doubled objects, plants growing in buildings and on roads, and more
- **Everything in the mod**: the map's own surfaces and Central Economy, extra folders such as your own buildings, and signed PBOs
- **Themes and UI**: dark, light and others, one that follows Windows, your own colours, any accent colour and adjustable corner rounding
- **Automatic backups and object link repair**: background backups, a built-in updater, and automatic checking/repair of missing generator, road or modifier object links (`Settings > General > Check and repair object links...`)
- **Mission editor** (experimental): the economy, loot with prefix search and merged multi-file view, loot distribution heatmap on the 2D/3D map, dedicated `cfgspawnabletypes.xml` and `cfgrandompresets.xml` editor with roll preview and slot checks, events, spawns, player spawns, animal territories, infected zones, loot tiers, crashes, convoys and vehicles made from the layout of the map with Vanilla, Hardcore and PvP presets, a standalone 3D loot point editor for `mapgroupproto.xml` from the Content Browser, scheduled messages, and the rest of the server mission, see [docs/mission-editor.md](docs/mission-editor.md)
- **Team work**: several people work on their own copies, preview incoming patches directly on the map (Visual Diff), and merge their changes in order through a shared folder, see [docs/team-work.md](docs/team-work.md)
- **AI / MCP server**: connect an AI assistant (Claude, Cursor, Antigravity, VS Code) to the running editor over the Model Context Protocol (`Edit > Settings > AI / MCP`), with 85 tools for inspecting the map, taking 2D/3D screenshots, sculpting terrain, painting surfaces and satellite, managing objects, prefabs, generators, roads and the server mission, all with Undo and access-level controls, see [docs/mcp.md](docs/mcp.md)

The [editor guide](docs/guide.md) describes the window, the views and the menus, with a page for each part: [objects](docs/objects.md), [terrain](docs/terrain.md), [surfaces](docs/surfaces.md), [roads](docs/roads.md), [shapes and key points](docs/shapes.md), [satellite image](docs/satellite.md), [generators and the Content Browser](docs/generators.md), [maps of real places](docs/real-places.md), [all commands (F1)](docs/commands.md) and [AI / MCP server](docs/mcp.md).

## Screenshots

![The start window with the projects](docs/screenshots/start.jpg)

| | |
| --- | --- |
| ![Top-down map view](docs/screenshots/map2d.jpg) | ![The split view](docs/screenshots/split.jpg) |
| **2D map view** with roads and town plans | **3D and 2D side by side** in the split view |
| ![Painting surfaces](docs/screenshots/paint.jpg) | ![Sculpting terrain](docs/screenshots/sculpt.jpg) |
| **Surface layers**, here with the mask shown on the terrain | **Sculpting** with non-destructive terrain tools |
| ![Drawing roads](docs/screenshots/roads.jpg) | ![The satellite tools](docs/screenshots/satellite.jpg) |
| **Roads** with graded beds, embankments and roundabouts | **Satellite image** baking and clone brush |
| ![The generator library](docs/screenshots/generators.jpg) | ![Key points](docs/screenshots/keypoints.jpg) |
| **Generators** in the Content Browser | **Key points** imported from Terrain Builder |
| ![The mission editor](docs/screenshots/mission.jpg) | ![A stone bridge over a river](docs/screenshots/bridge.jpg) |
| **Mission editor** with the loot table of a mission | **Bridges and rivers** from a Terrain Builder project |
| ![A forest generator](docs/screenshots/forest.jpg) | ![A row of walls](docs/screenshots/rows.jpg) |
| **Forest generator** filling an area, its settings in the Details | **Rows of walls and fences** laid with the copy gizmo |
| ![A forest painted with the brush](docs/screenshots/forest-brush.jpg) | ![A wall snapped flat against another](docs/screenshots/snap.jpg) |
| **Forest brush** with the forest generator's options and an edge of birches | **Snap by faces**: a wall turned flat against the next one, the side it meets in red |
| ![The New project window for a real place](docs/screenshots/realplace.jpg) | ![A map of a real place](docs/screenshots/realplace-map.jpg) |
| **A map of a real place**: choosing Zakopane on the Polish orthophoto | **The map that comes out**, with the game's buildings in the outlines of the real ones and forests from OpenStreetMap |
| ![Walk mode with a DayZ character](docs/screenshots/walk-mode.jpg) | ![Radial context menu with object variants](docs/screenshots/radial-menu.jpg) |
| **Walk mode**: explore your map as a DayZ character with animations, collisions and doors | **Radial context menu**: swap sibling model variants with 3D thumbnails in one click |

*Screenshots show the Balticrus map, imported from its Terrain Builder project, and a map of Zakopane made from the open data of GUGiK and OpenStreetMap.*

## Getting started

1. Install [DayZ](https://store.steampowered.com/app/221100/DayZ/) and DayZ Tools, and mount the `P:\` work drive. If the drive is not mounted when the editor starts, a notice offers to mount it.
2. Download `DZWorldEditor.exe` from the [latest release](https://github.com/MrKamil404/DZWorldEditor/releases/latest) and run it.
3. Check the DayZ and DayZ Tools folders in `Edit > Settings`.
4. In the start window choose **New project**: flat ground, a real place, or an import of a Terrain Builder project. Your projects are listed there with pictures of their maps.

You need Windows 10 or 11 and a graphics card with Vulkan and up-to-date drivers. The model library and building a map need DayZ Tools and the `P:\` drive.

## Working on a map

| Key | Tab | What it does |
| --- | --- | --- |
| 1 | Select | Select objects (box, lasso or brush), W/E/R/T gizmo, rows of walls and fences, terrain modifier under the selection, prefabs |
| 2 | Sculpt | Raise, lower, smooth, flatten, noise, ramp, set height, rain and landslide erosion, terrain holes and terrain stamps (as modifiers or brushes); Ctrl inverts, Shift smooths |
| 3 | Paint | Paint mask surfaces, with layers from `P:\dz\surfaces*`; surfaces from the satellite; the map's own surfaces and layer materials |
| 4 | Place | Click, paint a zone with a brush, drag a model from the library, or use the object eraser brush (Shift+Delete) |
| 5 | Forest | Paint forests from forest presets, with max slope, size, a forest edge and rings behind it; the forest generators of the map |
| 6 | Roads | Roads, railways and objects along a line, by points, live or piece by piece; generated roads (experimental) |
| 7 | Shapes | Draw polygons, lines and points that generators can work on |
| 8 | Key points | Add, move and edit named places |
| 9 | Satellite | Bake objects and realistic water into the satellite image, clone brush, colour correction, satellite from the mask |
| 0 | Mission | The server mission on the map (experimental) |

**3D camera:** hold the right mouse button and use WASD/QE. Shift goes faster, and the wheel changes speed while the right button is held. Click the wheel to jump to the place under the pointer; with Shift the camera keeps its height.
**2D view:** the wheel zooms, and the middle or right button pans. A click of the wheel takes the 3D camera there.
**Views:** Ctrl+1 is the 3D view, Ctrl+2 the 2D view and Ctrl+3 both side by side; F11 is full screen.

**F1** lists every command: type part of its name, a place, a model or a layer of the map, and press Enter. All it can do is in [docs/commands.md](docs/commands.md). **Ctrl+Shift+F** finds objects by model, layer, ground, size and more, and selects them all.

Every shortcut can be changed in `Edit > Keyboard shortcuts` (Shift+F1) or `Edit > Settings > Shortcuts`. F2 shows the keys of the current tool in the view.

Generators are in the Content Browser at the bottom of the window. Drop one on a shape or a road, or select the shape first and double-click the generator.

| Generators | |
| --- | --- |
| Whole landscape | Biomes: ground, forests, rocks, beach objects, ponds and lakes, streams and rivers, and satellite by climate or by shape |
| Vegetation | Forest (including orchard, windthrow, tundra and dead forest presets), orchards, vineyards, tree alleys, area and line scatter |
| Water | Rivers and streams with water of their own, along a line or found on the terrain, with a bed, banks, bridges and fords; ponds and lakes that dig their own basins; dams; lakes in the hollows of the terrain; wetlands and marshes; sea ice |
| Settlements and lines | Settlement network, road network, railway network and stations, high voltage network, crash barriers on bends, hamlets, villages, small towns and cities (with industrial districts), military bases, airfields, runways, castles, summer camps, groups of buildings, grid areas (cemetery, parking lot, container yard), fence, power line, cableway and ski lift, trenches, tourist trail |
| Terrain | Realistic terrain (uplift and river erosion), terrain shape (including volcanic island, fjords, sand desert and karst), hydraulic and thermal erosion, terraces, terrain along a line |
| Surfaces and clean-up | Rule-based surface painting (with biome presets), removing objects by category or name |
| Landscape | Coast, cliffs and rocks, fields, wetland and marsh |
| Along roads | Road verges with bushes and signs, railway surroundings, wrecks and road decals, road damage zones, roadblocks and checkpoints, tree alleys, objects on bends (guardrails), tourist trails |
| Round buildings | Things round the buildings already on the map, snow with icicles and ivy on buildings |
| Under the ground | Cave, mine adit, underground bunker |

## Importing

`File > Import` accepts a Terrain Builder folder (ASC, mask, satellite image, `layers.cfg`, object layers, shapes, TV4P with roads and key points, `holes.cfg`),
a built map on `P:\` (source WRP with its tiles), a WRP world on its own, and DayZForests and Road Studio (`.dzroad`) projects.
Single parts (heightmap, satellite image, mask, `layers.cfg`, TV4L layers, object TXT files, TV4P roads and shapes) can be added to an open project.
Binarised worlds (`OPRW`) cannot be opened.

`File > Export` writes the same parts back out for Terrain Builder, and the server mission when the project has one.

## Building a map

**Build** (F7) exports the map to `P:\<map id>` and binarises its `world`, `data` and `navmesh` folders with AddonBuilder,
one PBO each, into `P:\Mods\@<map id>\Addons`. The map's own surfaces go into `surfaces.pbo` and its own Central Economy
(the project's mission) into `ce.pbo`. Generated roads, bridges and tunnels get PBOs of their own (`generated_roads`,
`generated_bridges`, `generated_tunnels`). Anything else in the folder belongs to your mod and is left alone.
The new PBOs go into `Addons` only when all of them are built and signed. If the build fails or you cancel it, or a PBO
cannot be replaced because the game is running, the mod stays as the last good build left it.

On the Build tab, **Also built into the mod** adds other folders of the work drive, such as your own buildings: each
becomes a PBO of its own, binarised or packed as it is. **Signing** signs the PBOs with a `.biprivatekey` made with
DSUtils, and copies the public key into `Keys` of the mod.

**Play** (F5) also creates a test mission, or uses the project's own mission, and starts a `DayZDiag` server and client. Additional mod folders can be added on the Build tab.
Play builds the map only when it needs to:

* The map was never built: it is built first, as with Build.
* Nothing that goes into the PBOs changed since the last build: the game starts at once on that build. Only the
  mission is written again, so changes to the mission alone never need a build.
* The map changed since the last build (objects, terrain, surfaces, roads, configs, snow, files in the packed folders,
  and so on): the editor asks whether to **Build and play** or **Play without building**, on the last build.

The editor keeps what each build was made from in `P:\temp\dzwe_<map id>\last_build.json`. A build made by an older
version of the editor has none, so the first Play after updating asks too.

`File > Map config` sets the world config written to `config.cpp`: the name the game shows, the world it is built on (**Enoch (Livonia)**, **ChernarusPlus**, **Sakhal**, **Nasdara (Takistan)**, or **Another world**),
latitude and longitude, the grid of the in-game map and the scenes behind the main menu, which can be taken from the 3D camera.

The navmesh is prepared separately with `Build > Generate navmesh`: the editor starts the data server and NavMeshGenerator,
and the mesh is generated and saved as `navmesh.nm` in that tool. Without a navmesh the map runs, but AI does not walk.

## Backups

Besides autosave, the editor keeps complete copies of a saved project in the background. By default it makes one every 30 minutes, when
something has changed, and keeps the newest 10 in a `backups` folder inside the project. Files that did not change are shared between copies, so a backup of
a large map usually takes very little space.

The interval, the number of copies and the folder are in `Edit > Settings > Backups`. To restore a backup, choose **Backups...** in the menu of the project in the start window. It opens as a project of its own.

## Experimental features

The mission editor, drawing generated roads by hand and model kits are turned on with `Edit > Settings > General > Show experimental features`.
They work, but may still change. The planner and the road network, with their generated roads and motorways, need no setting.

## Building from source

```bash
cargo build --release -p dz-editor
```

The program is `target/release/DZWorldEditor.exe`. Run the tests with:

```bash
cargo test --workspace --release
```

## Adding a language

The editor starts in the language of Windows when it has it, and in English otherwise. A file `%LOCALAPPDATA%\DZWorldEditor\lang\<code>.json` of the form
`{"__name__": "Language name", "File": "Translation"}` appears in the Language menu without rebuilding the program.
`Language > Open language folder` opens that folder.

## Releases

A `v*` tag runs `.github/workflows/release.yml`, which tests the code and publishes `DZWorldEditor.exe`.
The program checks for the latest release at start and can install it.

## License

Copyright (C) 2026 MrKamil404.

DZ World Editor is free software under the [GNU General Public License version 3](LICENSE), with no warranty.
The [NOTICE](NOTICE) file adds two terms allowed by section 7 of the license. A changed version or a program
built from this one must:

- show **Based on DZ World Editor by MrKamil404** with a link to this repository in its About window and in its README,
- say that it was changed, by whom and when, and not present itself as the original DZ World Editor.

## Support

DZ World Editor is free to use. If it helps you build your map, you can support further development:

<a href="https://buymeacoffee.com/mrkamil404"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy Me a Coffee" height="42"></a>
