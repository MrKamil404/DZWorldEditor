# Changelog

## 1.0.0

### New

**Start, interface and AI**

- **Vanilla map presets when creating a new project.** Choose the starting **Surface layers** and **Map config** (`CfgWorlds` base world) from **Enoch (Livonia)**, **ChernarusPlus**, **Sakhal**, or **Nasdara (Takistan)** in the **New project** window (for both flat ground and real places).
- **A start window with your projects.** The editor starts in a small window that lists the projects on this computer with pictures of their maps; rest the pointer on one to see its last 3D view. Pin projects, search them, open a backup as a project of its own, or make a new project there. It also shows what is new and whether DayZ Tools, DayZ and the work drive were found. The window fills the screen once a project is open, and **File > Close project** brings the list back. New projects go to `Documents\DZ World Editor`; change the folder, add others, or turn on **Open the last project at start** in **Settings > General**.
- **Walk on the map with a DayZ character.** Click the **Walk** button in the toolbar (or press `Alt+W`) to walk around your map near the camera, or drag the button onto the viewport to drop the character at a chosen spot. **Quick preview** (`Shift+F5`, in the **Play** menu) starts at the Player start point. Includes DayZ character models and animations, collisions, jumping, climbing/vaulting (`Space`), crouch (`C`), prone (`Z`), ladders and building doors (`F`), swimming, 1PP/3PP toggle (`V`), DayZ-style focus zoom (hold right mouse button), and teleport to aim (`H`).
- **Live AI / MCP server (85 tools).** Connect an AI assistant (Claude, Cursor, Antigravity, VS Code) to the running editor over the Model Context Protocol in **Edit > Settings > AI / MCP**. Includes 85 tools for inspecting the map, taking 2D/3D screenshots, sculpting terrain, painting surfaces and satellite, managing objects, prefabs, generators, roads and the server mission, all with Undo and access-level controls.
- **Radial context menu in the viewport with object variants.** Right-clicking in the 3D or 2D view opens an animated circular menu with icons and nested submenus: **Variants** (damaged, holed, ruin, colour, plant, paint, part and `_nolc` free-height variants across the work drive with 3D thumbnails, **Random** mix and **Next page** pagination), **Edit** (align to ground, duplicate, reset tilt and scale, move to layer, delete), **Ground** (level terrain or paint surface under selection), **Create** (prefab, preset, forest preset), **Model** (pick for placing, show in browser, select same model) and **Spot** (place model, paste here, move camera, set player start — shown directly when clicking empty ground). Adjust the ring size in **Settings > Display > Radial menu size**, or switch back to the classic list menu in **Settings > General**.
- **History of changes.** A new **History** tab beside the Outliner lists every change of the project. Click a step to go back to it; the steps undone that way stay in the list, dimmed, and a click brings them back. A new change takes their place, as after Undo.
- **Performance tab.** A new **Performance** tab beside History shows a live CPU/GPU frame-time graph with 30/60 FPS reference lines, `1% low` FPS, rebuilds per second, VRAM usage against the active budget with an eviction counter, an object visibility breakdown (drawn meshes/LODs, impostors, proxies, placeholders, grass vs. objects culled by range, frustum, screen size, terrain/building occlusion, or hidden manually), GPU draw calls and triangles, loading queue, and a collapsible CPU prepare timing breakdown. Switch between 3D and 2D views, pause the graph, reset peaks, or copy a diagnostic report to the clipboard.
- **Search in the Details.** A field at the top of the Details finds settings and groups by their names, including those in folded groups. The rest is hidden while you search, while the name, **Generate** and the buttons at the bottom stay. Matching a group name shows all of its settings.
- **Corner rounding in the interface.** Choose between **None**, **Small**, **Medium** and **Large** corner rounding for buttons, fields, cards, windows and sidebars in **Settings > Display > Corner rounding**.
- **Camera position saved with the project.** Saving a project remembers where the 3D camera is, so reopening the project starts in the same spot.
- **Notices about missing paths at the start.** When DayZ Tools or DayZ is not found, the start window shows it, and with a project open a notice offers a button to open Settings. When the work drive is not mounted, another notice offers to mount the folder set in DayZ Tools with one click, or a folder of your choice. Mounting needs DayZ Tools, and models and textures load right after.
- **A report after an error.** When the editor closes because of an error, it writes what went wrong to `crash.txt` in `%LOCALAPPDATA%\DZWorldEditor`. The next start shows the report in a window so you can copy it and send it to the author. Errors in background work are written too. The editor sends nothing by itself.

**Lighting, graphics and editing**

- **DayZ game lighting (HDR), filmic post-effects, and 3-cascade shadows.** The 3D view reads DayZ's lighting tables (`lighting_default.txt`, `lighting_sakhal.txt`, `lighting_nasdara.txt`) and renders in linear HDR with DayZ's Hable filmic tonemapping, **Auto exposure**, 5-level HDR **Bloom**, volumetric **Sun shafts** (God rays), ambient-only HBAO+ contact occlusion, directional Mie atmospheric fog, and 3-cascade shadow maps with terrain self-shadowing. Diagnostic shading modes (Mask, Satellite, Height, Slope, Flow, Density) keep exact sRGB colours. Toggle each effect in **Lighting** or **Settings > Graphics > Shadows and effects**.
- **Terrain-projected roads and ground decals.** Road parts, generated roads, and ground decals are projected directly onto the rendered terrain depth buffer so uneven hills never poke through and Z-fighting is eliminated at every LOD and slope, while bridges and buildings still sit cleanly on top. Toggle it in **Settings > Graphics > Project roads onto terrain**.
- **3D snapping with visual markers, presets, base point, and smart guides.** Snapping now works in full 3D across ground movement, single gizmo axes (`X`, `Y`, `Z`), **Place one**, prefabs, and Content Browser drag-and-drop, with height filtering and base-sliced outlines that ignore overhanging roofs. A single magnet pill in the toolbar (`K`) opens the **Snap** menu with quick presets (**Auto**, **Walls**, **Props**, **Grid**), composable targets (**Vertices and corners**, **Edges and midpoints**, **Faces and surfaces**, **Smart guides**, **Grid**), **Align rotation to target** (including 3D wall/roof normal alignment), **Snap base**, **Snap reach**, **Stick to the ground**, and **Place on top of objects**. Hold `Ctrl` to temporarily invert snapping, press `Tab` to cycle competing targets, and press `Shift+B` to pick an interactive base point on the selection. Elongated walls and fences connect end-to-end automatically, and colour/shape-coded 3D markers show every matched feature live.
- **Terrain holes eraser and cell grid.** In **Sculpt > Holes**, switch between **Cut** and **Eraser** to restore previously cut terrain hole cells directly without holding Ctrl (Ctrl still temporarily inverts the active mode). **Show cell grid** is enabled by default while using **Holes**, displaying the exact single terrain cells you are cutting or restoring.
- **Raise or lower the whole terrain.** The **Sculpt** tab has a new section, **Raise or lower the terrain**, that moves the whole map up or down by the metres you set. Roads, water, bridges and objects at a fixed height go along; the sea stays. The change is permanent (written into the terrain itself), with one Undo until you close the project.
- **Select and edit several terrain modifiers at once.** With the **Select** tool you can add or remove terrain modifiers with **Shift+click**, **Ctrl+click**, a box, lasso, or the selection brush, and pick several in the Outliner as well. Pressing **Delete** (or the **Delete** buttons) removes the selected terrain modifiers too, and you can edit their shared settings together in the Details.
- **Hide the circles of terrain modifiers.** **Show > Terrain modifier markers** turns off the circles at terrain modifiers under objects, generators and stamps. **Shift+H** hides them too, together with shapes, road lines and road markers. Hidden circles cannot be clicked by accident, including those of roads.
- **Terrain and surface under objects in the Details.** With one or more objects selected, the Details include **Terrain under objects** (level the ground under them, change margin and blend, or remove it) and **Surface under objects** (paint a chosen surface, or keep the one assigned to each model; painting again replaces the previous paint). Unavailable on maps of the game, where the ground stays as it is.
- **Join two classic roads.** Select a road with **Edit routes**, click **Join to a road** and then the end of another road of the same type. The two become one road without a gap or end pieces between them, keeping the first road's name and settings. One Undo parts them again.
- **One-time object link repair dialog and backup health check.** Opening a project checks whether generators, classic roads or terrain modifiers are missing object links. If any are found, a dialog offers automatic relinking (including from shape/route targets and model lists) and checks backup health. You can also run it any time from **Settings > General > Check and repair object links...**.

**Map planner and generators**

- **A planner for whole maps.** **Edit > Planner...** builds a map step by step with the editor's generators: terrain, rivers and lakes, settlements, roads, railways and stations, buildings, airfields, castles, military bases, summer camps, fields, high voltage lines, place-name signs, crash barriers on bends, road damage (in towns, villages and outside roads, each with its own settings), deer stands, optional caves/mine adits, snow on roofs and ivy, then forests, sea ice, ground and layered satellite baking (roads, road damage, buildings, trees and water, each layer adjustable on its own). Leave out steps you do not want, preview settlements, roads, railways, water, airfields, castles, military bases, summer camps, power lines and caves/mine adits directly on the map before generating (drag markers to move or click to switch them off/on), and undo each step on its own. A **General** page lets you run the planner on the **Whole map** or inside a polygon shape/layer (optionally connecting new roads and railways to existing ones outside the shape). Site steps split items into **On the map** and **Planned** lists, with inline per-element generator settings, **Generate this item**, **Show on the map**, and **Reset custom settings**. Changing one step marks only dependent steps out of date. Works on new and existing maps.
- **Railway network and stations.** New **Railways** generator and planner step that connects settlements by type (cities, small towns, villages, hamlets) or from a custom list. Builds stations sized for each settlement (from village halts to full city stations with platforms, warehouses and freight sidings), optional reachable map-edge exits, road level crossings where tracks cross classic roads, and buffer stops on free dead ends. Station models use drag-and-drop model slots, and the interactive map preview lets you toggle lines, draw custom tracks and drag station markers to reposition them.
- **Settlement network.** Chooses where cities, towns, villages and hamlets lie and names them in the style of Chernarus, Livonia or Sakhal. Drag, rename, lock or leave out places before building.
- **Road network and motorways.** Joins the places of a map with main roads, local roads and tracks, each generated or made of game parts. Can lay a motorway with two carriageways, crash barriers, viaducts and interchanges. **Motorway** is also a road type in the Roads panel. The planner and road network need no experimental features, and the generated roads they make can be edited in the Roads panel.
- **Villages, towns and cities.** New generators **Hamlet**, **Village**, **Small town** and **City** build whole places like those of Chernarus, Livonia, Sakhal, or Chernarus and Sakhal mixed. Streets are classic roads you can edit individually, with bridges (game or generated) over rivers. Includes town squares, terraced houses with shared backyards, housing estates (rows or scattered blocks), drive-through petrol stations, civic compounds (town hall, police, fire station, hospital, school, pubs), standalone and churchyard cemeteries, fenced **industrial districts** (*Mixed*, *Heavy factory*, *Logistics and containers*, *Sawmill and timber yard*), roadside parking strips with bay lines, railings and sidewalk islands, zebra crossings, varied residential yard archetypes with driveways, dual fencing, damaged panels, ajar gates and weeds, optional building ivy (0% by default), tighter clamped building pads (0.2 m / 1.4 m), pavements, power poles with insulator-to-insulator wires, lamps, trees, bus stops, signs, **Skipped surfaces** to protect forests, and support for your own **Prefabs** (choose **What it is** in a prefab's Details). The old **Settlement** generator is now called **Group of buildings**.
- **Military bases.** New generators **Military base**, **Military outpost** and **Military complex** build organic military installations in five roles (*Barracks garrison*, *Field tent camp*, *Roadblock checkpoint*, *Command and radar*, *Motor pool and training*), three sizes and four layouts, with grass/gravel yards, walls/Hesco bastions, watchtowers, woodland pockets and an access road. Supports custom per-element prefabs (with dynamic perimeter expansion beyond the initial radius so elements never overlap) and configurable perimeter **Fence spacing**.
- **Summer camps.** New **Summer camp** generator in **Chernarus pioneer** and **Livonia woodland** styles, with wooden cabins, canteen/dining shelter, medical clinic, sports court (volleyball or mini-football), campfire ring, picnic terrace, irregular perimeter fences with camp gates and signs, access road, walkways, utilities and shade trees. Supports custom per-element prefabs with dynamic perimeter expansion and configurable perimeter **Fence spacing**.
- **Airfields (civilian and military).** New generators **Civilian airfield**, **Bush airstrip**, **Military airfield** and **Heavy airbase** build complete Chernarus, Livonia and Sakhal airfields with non-rectangular fitted perimeters, grass grounds, fused service hangars, ATC and HQ compounds, fire stations, barracks, Hesco tent camps, medical evacuation camps, fuel tanks on grass with narrow access strips, and hardened aircraft shelters along a shared central taxiway spine with branching driveways. Supports custom runway numbers (`00–99` on both thresholds), per-element **Prefabs** that automatically expand the ground and perimeter fence without overlap, configurable perimeter **Fence spacing**, and road keep-out zones so generated roads route around airfields.
- **Runways.** New standalone generators **Concrete runway**, **Asphalt runway** and **Grass airstrip** build runways on either a point or a drawn line, with modular concrete panels, aligned joint grass overlays, custom runway numbers (`00–99`), touchdown zone skidmarks, optional parallel taxiways with connectors, edge and PAPI lights, and grass ground painting.
- **Medieval castles.** New generators **Medieval castle** and **Castle ruins** build hilltop stone keeps and ruined fortresses in Chernarus and Livonia styles, with inline wall bastions, matched corner walls, gatehouses, inner and outer baileys, wooden platforms and stairs, ruins, courtyard details and natural grass grounds.
- **Sea ice.** New generators **Sea ice field** and **Coastal ice shelf** generate floating sea ice floes, coastal pack ice shelves and pressure ridges over sea water, with density, floe scale and coastline controls.
- **High voltage network.** Joins the towns of a map with high voltage lines of Chernarus, Livonia or Sakhal from one fenced transformer station to the next, avoiding houses, lakes and steep ground. Forests generated later leave a clear strip underneath.
- **Deer stands.** Places deer stands at forest edges overlooking open land and feeders inside forests, spaced like on vanilla maps.
- **Generators along roads choose where.** **Wrecks and road decals** and **Objects on bends** add **Which roads of the map** (everywhere, towns and cities, villages, or outside settlements). **Objects on bends** can also measure from the road edge and skip dirt roads, and adds the **Crash barriers on bends** preset.
- **Signs with the names of places.** **Key points > Place-name signs** generates entry and struck-through exit signs (including Polish and Cyrillic letters) along roads into your cities and villages, packed with the map on Build. Includes Chernarus, Livonia, Poland (green and pre-2005 white), Czechia, Germany, France, Russia, and custom `.dzkit` styles with your own colours, font, board size and textures (sample in `samples/kits/sign`). **Make the models only** creates signs in the Content Browser for manual placement.
- **Icicles at the eaves.** **Snow on buildings** can hang icicles from the low edges of roofs on houses, sheds, shelters and porches, with length and density controls. Tanks, containers, pallets, walls and wrecks get none.
- **Generators wait in a queue.** Clicking **Generate** while another task is running queues the generator instead of dropping the click. The status bar shows how many are waiting; click it to view or remove items. **Cancel** stops the current task and clears the queue; items added afterwards stay. Queued generators use the settings they have when they start.

**Biomes and terrain generation**

- **Dry steppe (Chernarus and Livonia).** New biome modelled after the steppe north of the Black Sea, with dry grass, bare soil patches, oak woods and blackthorn in ravines, and willows/poplars by water, using no Nasdara files. **Edit the biome** also adds **Dry grass** to turn satellite grass to straw in any Chernarus, Livonia or Sakhal style biome.
- **Each biome shapes its own land.** With **Land of the biomes** (or **Shape the land by biome** in Realistic terrain), Alpine mountains rise high and sharp, swamps flatten with wet hollows, deserts form dunes, and Livonia gets soft hills, with foothills, continuous rivers and ridge/valley borders. **Show the biomes on the map** previews the same layout in both generators.
- **Change the land of a biome.** **Edit the biome** adds **Shape of the land** (hill height, river cutting, rounding, valley floors, sharp crests, rock benches, small bumps, dunes and wet hollows), saved with your custom biomes.
- **Biomes fit the height of the map.** Forest belts and snow move up or down with the map's highest point when **Fit the heights to the map** is enabled (on for new generators).
- **The terrain that suits your biomes.** Realistic terrain names the preset matching the map's biomes and offers **Use it** to apply it. Biomes names it too.
- **Choose which rivers and lakes are made.** Biomes previews its rivers, lakes and ponds before generating. Click one on the map (or untick it in the list) to toggle it without shifting the others; tributaries of disabled rivers are disabled too. Re-running on a finished map reproduces the same water in the same places.

### Changed

- **Multi-landmass road and railway networks with Rebuild.** Road and railway networks now build separate networks on every disconnected island or landmass instead of stopping at wide sea straits. Both generator panels also include a **Rebuild** button to recompute the preview layout from scratch.
- **Longer caves and mine adits up to 1500 m.** Planner caves and mine adits can now be configured up to 1500 m long. Generated and moved passages stay inside the map borders and keep clear of themselves and other passages so they do not intersect.
- **Modernized Content Browser.** Adds a scope switcher (`All | P:\ | Lib. | Mine`), cleaner tree scopes (**Models with a surface** nested under **My library**), a map origin filter (Chernarus, Livonia, Sakhal, Nasdara, Mods), a dynamic toolbar, and a **List view** with full untruncated names and origin badges.
- **Modernized tool sidebars, inline-label sliders, and asset slots.** Sidebars now use compact layouts, dark segmented mode switches, inline-label sliders, unified asset slots, and an inline scale reset button in the Details **Transform** section (leaving only selection mode and drag shape in the **Select** panel).
- **Unified sidebar buttons in Settings and the Mission editor.** Navigation sidebars in **Settings** and the **Mission editor** now share the launcher's sidebar button style with an active accent bar on the left.
- **Proxies enabled by default.** Proxy parts (and proxy-only models) now render by default in the 3D view.
- **Generate and Seed stay pinned at the top of a generator's Details.** Every generator with a seed also gets a dice button to pick another seed without scrolling.
- **Menus over the view close by themselves.** **Lighting**, **Show**, **Camera** and **Top view** close when you move the camera, scroll, click in the view, or leave the menu for half a second; pointing at another button switches menus. The **Perspective** label is removed from the bar.
- **Wireframe is a display mode.** Moved from its own switch to the shading mode list alongside Lit and Mask in the 3D view.
- **Wider ground under roads.** Roads level the ground 12 m wide by default instead of 9 m.
- **Painted ground goes with its generator.** Moving everything a generator made (or moving a copied generator) moves its painted ground surface with it.
- **Terrain resolution is always available.** Resampling the terrain grid in **Sculpt** no longer requires **Show experimental features**.
- **Ivy on buildings grows from the ground.** Ivy roots at the foot of a wall with a bushy base and climbing shoots facing away from the wall, avoids unglazed/boarded windows and doors, and grows over the eaves when **Ivy on roofs** and **Green ivy on walls** are enabled.
- **Seven biomes are closer to nature.** Existing projects keep their biomes as saved; re-add a biome to get the updated version:
  - **Dry steppe** (Nasdara): bare soil and gravel patches, greener grass and ash groves only in hollows, less scrub, no oleanders, cooler climate. New Biomes generators default to the Chernarus/Livonia dry steppe instead.
  - **Swamp**: mostly open tall grass and reeds; moss only under trees.
  - **Taiga in late autumn**: pine forests, bogs with small pines and pools in wet lows, dry brown grass, colder climate.
  - **Arctic and volcanic (Sakhal)**: more birch than spruce, low thickets above the forest, bare volcanic ground higher up.
  - **Alpine mountains**: beech at the bottom, spruce and larch above, dwarf thickets, mountain grass and rock; snow only near the top.
  - **Desert and steppe (Takistan)**: less scrub, palms and poplars in oases, no garden plants.
  - **Mediterranean coast**: oleanders only by the water, dry scrub on slopes, no garden plants.

### Performance

- **Smaller executable.** Release builds of `DZWorldEditor.exe` are about 28% smaller (from ~74 MB down to ~53 MB) by compressing embedded translations and changelog, using Windows system fonts, and optimizing UI code for size while keeping full speed on generators and map processing.
- **Faster map builds (Build / F7).** Unchanged PBOs are skipped instead of rebuilt, remaining PBOs build and sign in parallel with a streaming PBO writer, and `navmesh` and `ce` pack directly without copying through AddonBuilder. Unchanged configs and mission files are also left untouched on export.
- **Smoother editor on large maps.** Outliner rows outside the viewport are no longer built, distant roads and shapes draw with fewer points, the **Generated roads** tool stays responsive with many roads and bridges, and road pathfinding is faster on large maps.
- **Faster Fields generator painting.** Hundreds of fields on a large map now paint in seconds instead of checking every field for each pixel.
- **Faster map planner and generators.** Independent settlements in **Planner > Buildings** now build in parallel batches with a single combined terrain and mask GPU upload at the end; `KeepOut` and `polygon_tiles` use parallel scanline rasterization (and a 4 m grid for large sites like airfields, castles, military bases and camps); **Biomes** reuses an incremental spatial grid instead of rebuilding it repeatedly; `forest-core` uses a faster spatial hash grid; building footprint resolution and model prewarming run in parallel; road water corridors use scanline rasterization; and **Railways** routes and builds independent track chains in parallel.
- **Faster model streaming and lower CPU culling overhead.** Models now stream in distance-priority order across up to 8 worker threads with a per-frame GPU upload budget (8 models / 3 ms) to eliminate load-in stutters, skipping picking-mesh builds on coarse LODs. Terrain horizon occlusion now precomputes visible sectors in parallel on all CPU cores; frustum culling uses pre-normalized planes, early 2D distance checks, and deferred placement matrices; distant plant impostors skip CPU depth-buffer checks; and ±15% LOD hysteresis prevents LOD thrashing during camera movement.
- **Faster 3D viewport and smarter VRAM usage.** **Memory for models** set to **Auto** now reserves 18% of VRAM (1.5–2.5 GB, up to 24 GB usable — about 9.8 GB on a 12 GB card instead of 8 GB), tracks resource sizes with 64 KiB alignment instead of power-of-two rounding, keeps unused models for 20 seconds before eviction, and adds **10 GB**, **12 GB** and **16 GB** manual options with detected VRAM shown in Settings. Camera movement and dense scenes are smoother with no loss in quality: wider view margin and adaptive rebuild thresholds, horizon reuse tolerance, a 2-level 8×8 Hi-Z depth buffer for CPU occlusion, a padded grass exclusion cache, per-cascade CSM shadow culling (skipping tiny props in far cascades and guarding disabled shadows), GPU render-pass state and draw-uniform caching, and front-to-back opaque sorting for Early-Z. Also fixed unnecessary every-frame draw list rebuilds when looking at empty areas.

### Fixed

- **Saving without object changes no longer disconnects generators, roads and modifiers from their objects.** Background saves (and autosaves) that skipped unchanged objects wrote `project.dzwe` from a lightweight copy without objects, clearing object lists. Background saves now keep object references intact, and compacting removed object slots remaps generator, route and modifier references too.
- **Character animations, MLOD door shading and proxy-only models.** Fixed ANIMSET6 leg rotations with scale keys, MLOD open-door rvmat shading, and rendering of proxy-only models (instead of orange placeholder boxes).
- **Sunlit HBAO+ contact occlusion.** Fixed ambient occlusion strength on sunlit surfaces so contact shadows remain visible in direct light.
- **Radial menu variants and pagination.** Fixed finding cross-folder, ruin, plant and paint variants, and cleared the Next page slice cleanly.
- **Holes grid accuracy and visibility.** The **Sculpt > Holes** grid now matches single terrain cells and stands out clearly, with a separate **Cut holes** label.
- **Dragging library items onto folder tiles in the Content Browser.** Dropping a preset, generator, prefab or biome onto a folder tile in grid or list view now moves it into that folder instead of dropping into the open background.
- **Loot points behind walls and translucent spawn cylinders.** Points, range rings, height stalks and the gizmo inside a building are now occluded by walls, roofs and furniture. Each loot point shows a translucent 3D cylinder matching its range and height, clipped against walls, furniture and ceilings.
- **Model search matches specific model names again.** Typing names with underscores or digits (such as `house_1w05`) no longer expands to the whole category, while everyday words like `house` or `dom` still do.
- **No more stray triangles inside buildings where furniture proxies sit.** Placeholder triangles with textures or materials are now always skipped even when proxies are hidden.
- **Biomes and beach presets folders.** **Biomes**, **Bridges**, and **Beaches and coast** in **Built-in > Presets** each show their own items again.
- **Toolbar buttons in a small window.** Buttons collapse to icons when space is tight, and snapping collapses under a single magnet button.
- **An opened project is not shown as changed.** Projects taking road types from Terrain Builder no longer appear modified immediately after opening.
- **Unsaved changes are not lost without a question.** Opening, creating or importing a project asks whether to save first, and **New project** / **Save as** ask before overwriting another project.
- **Rivers and lakes of the Biomes generator answer the pointer.** Clicking or hovering water toggles it regardless of objects above it; hold **Shift** or drag a box to select what is there.
- **Nothing vanishes after undoing a change of the whole terrain.** Ground and objects no longer disappear after undoing an imported heightmap or generated terrain.
- **Sculpt tools in even rows.** **Holes** sits directly with the other sculpt tools without a blank gap.
- **No pits at the edge of the map.** Droplet erosion in Realistic terrain and Erosion no longer digs deep pits along map edges.
- **No more X of biomes on a flat map.** Biomes now form natural seed-based patches instead of diagonal bands on flat ground.
- **Undo and Redo while drawing shapes or roads.** Ctrl+Z and Redo (plus toolbar, **Edit** menu and **All commands**) now step through points or road pieces one by one while drawing, instead of undoing earlier map changes.
- **Cancel really stops a generator.** Cancelled generators leave nothing half-written on the map and release the queue promptly; generators writing models to the work drive show **Stopping** while finishing safely.
- **Undo of Surface painting takes back only the painting.** No longer also reverts the change made just before it.
- **Generators and placement accuracy.** Big cities now always get a hospital when the region has one; fields keep off beaches; trees no longer grow out of rocks; rocks and forests respect full road and building footprints (including long buildings); deer stands work on maps with big trees; biome trees and rocks keep out of whole fences and barriers; wrecks no longer overlap; the planner reproduces the same caves on regeneration.
- **Bridges and power lines.** Piers of generated bridges keep off classic roads underneath; classic road bridges show with a folder work drive and sit 3 cm higher to avoid grass at their ends; generators along classic roads skip bridges; power line wires meet insulators accurately.
- **Planner defaults, positions and signs window.** **Planner > Roads** now defaults to **Parts of the game** for motorways, main roads, local roads and field tracks. Manually moved settlements, airfields, castles, military bases, camps and caves now stay at their moved positions across **Generate**, **Generate this step** and **Generate all again**. Opening **Place-name signs** in the Planner no longer widens the window horizontally.
- **Planner railways over motorways and gentler earthworks.** Railways crossing motorways now run on viaducts instead of at grade, build bridges and tunnels reliably (including on relaxed terrain routes), and produce gentler, bounded embankments and cuttings instead of steep vertical cliffs.
- **Terrain edge pillars and military wall gaps.** Fixed swapped `[x, z, height]` coordinates in the **Summer camp**, **Military base** and **Airfield** generators that caused terrain pillars near map edges, and prevented military perimeter wall panels from colliding with each other and leaving gaps.
- **Military outpost tents.** Fixed `mil_tent_big1_*` entrance orientation by 180° so tents face into the camp courtyard.
- **Snow under a roof window lies on the floor.** Snow falling through an open roof window (such as in `Shed_Closed`) now slopes down to the floor instead of floating flat above it.
- **Active tool brush hidden in walk mode.** Switching into **Walk** mode no longer leaves the active sculpt, paint or place brush circle drawn on the ground.
- **Missing surfaces dialog stops on Cancel and supports remapping.** In the missing surfaces prompt shown before running **Biomes** or **Planner**, clicking **Cancel** now stops generation instead of proceeding, and you can map missing surfaces onto existing project layers (**Replace with**) instead of adding new ones (**Apply selected** / **Apply without adding**).

### Good to know

- Projects saved in 1.0.0 still open in 0.9.3. New settings are ignored there: rivers and lakes you switched off come back when you run Biomes again, and Realistic terrain no longer shapes land by biome.
- 0.9.3 opens a project with a **Hamlet**, **Village**, **Small town**, **City**, **Military base**, **Summer camp**, **Airfield**, **Runway**, **Castle**, **Sea ice** or **Railways** generator without that generator; its placed buildings, streets and tracks stay, but saving in 0.9.3 removes the generator from 1.0.0 as well.
- The first time you open a project in 1.0.0, the editor checks object links once and offers automatic repair if any older autosave disconnected them.

## 0.9.3

### New

- **Every N-th object of a selection.** In the Details of several selected objects, **Change together > A part** now has **Every N-th** beside **At random**. It takes one object of every N along the line they stand in, so it works on a fence or a row of lamps along a curved road too. **Start at** chooses which object of each group is taken. **Keep selected** keeps those selected and **Delete** deletes them. To give every third lamp another model, keep every third selected, then use **Replace model**.
- **More in All commands (F1).** Type the name of something in your project to work with it:
  - an **object layer**: hide or show it, edit only it, select its objects, or move the selection to it;
  - a **surface**: open the Paint tool with it;
  - a **forest preset**: open the Forest tool with it;
  - a **saved view**: take the camera there.

  Type `every 3` (or another number) with objects selected to select, delete or replace one object of every three. The list also has **Back up now**, **Open backups folder**, **Keep this view**, **Find water courses**, **Clear thumbnail cache** and **Exit**.
- **A smarter search in the Content Browser.** Words can be in any order (`pine big`), a minus leaves models out and a comma stands between alternatives (`wreck -boat, barrel`). Everyday words in English, Polish, German and Russian find the cryptic names of the game: `tree`, `drzewo` or `Baum` finds the trees (`t_...`), `pine` or `sosna` the pines (`PinusSylvestris`), `fence` or `płot` the fences. The best fits come first, and models already on the map come first among equal ones. On the work drive the search looks through the whole drive: the open folder first, then the other folders. **Find objects** and the models in **All commands** understand the same words. See [Search](docs/generators.md#search).
- **Say where to look in a search.** Words with a colon in the search of the Content Browser narrow it down, which helps when the work drive holds much more than the map uses:
  - `in:plants` looks only in folders whose name starts with `plants`, `in:dz\plants\` only in that folder, and `-in:` anywhere but there;
  - `in:templates` looks only in the Terrain Builder template libraries of the project (`in:templates:<name>` in one of them), and `in:my:Trees` in one of your folders;
  - `generator:Forest` shows only the models a generator places (of the library, built in or on the map), and `preset:`, `prefab:` and `biome:` do the same for object presets, prefabs and biomes. Names work in English and in the language of the editor;
  - `used:` shows only models already on the map, and `-used:` only those that are not.

  While you type one of these words, a list under the search field suggests how to end it: folders, template libraries and names. Take one with Tab, Enter or a click. The line above the grid tells where the search looks. **Find objects** and the models in **All commands** (F1) understand these words too. See [Where to look](docs/generators.md#where-to-look).
- **Project templates first.** On the work drive, models of the project's template libraries now come right after the open folder. Searches inside the project templates and inside your folders put the best fits first, as on the drive.
- **Presets from the selection.** Next to **Create prefab**, the Select tool has **Create preset** and **Create forest preset**, also in the right-click menu of the view and in All commands (F1).
  - **Create preset** makes an object preset from the models of the selected objects: each model weighs as much as it comes (in percent), the sizes are those of the objects, it turns them at random unless they all face one way, and it aligns them to the slope when they lean with it.
  - **Create forest preset** makes a forest preset from the selected trees and bushes, as densely as they stand. Select a piece of forest you like and paint the same forest elsewhere with the Forest tool.
  - **A name from the models.** The wand button after the name of an object preset, a forest preset or a prefab names it by what its models are, such as "Spruce and birch" or "Fence", in the language of the interface.

  What they make opens in the Details and goes into the library folder open in the Content Browser. See [Select](docs/objects.md#select).
- **Dams.** The new **Dam** generator raises an earth dam along a line drawn across a valley and fills the valley behind it with water, up to a little under the top of the dam. The water is a lake like those of **Ponds and lakes**, with the same water styles, bed, shore, stones and reeds, so it reaches the game on Build. The floodgate piece of the game stands in the top of the dam where the river goes through, and a river of the **River** or **Biomes** generator ends in the lake and starts again at the foot of the dam. Instead of earth, the dam can be a **Stone weir** or a **Concrete dam** of the game's own pieces, laid along the line at the height of the top and facing the water, with earth filled in under a weir in a deep valley and concrete pieces stacked down to the ground. A **Large concrete dam** is a concrete gravity dam with a road on its top and a spillway at the river: made for your valley as detailed models of its own, which Build packs, or built of the pieces of the Kirov dam of Takistan. Place the power house yourself, for example the game's `KirovDam_PowerPlant`. The water and body of a dam take the trees and rocks under them off the map, and the lake and its shore are painted on the mask and on the satellite image. Biomes run again keeps its forest out of the lake. It holds the water up the valley, or on the other side of the line if you tick it, and says why when it cannot: the ground behind is too high, or the water would run off the map or cover too much. See [Dam](docs/generators.md).
- **Lakes in hollows.** The new **Lakes in hollows** generator finds closed hollows on the map (places where water has no way out) and fills them with lakes and ponds: water models packed by Build in `generated_ponds`, bed and shore on the mask, stones and reeds along the water, water on the satellite image, and trees or rocks under the water taken off the map. Set **How full**, **Water height m**, **Least depth m**, **Smallest lake ha**, **Largest hollow ha**, **Most lakes** and **Keep from roads m**. With **Water look from biomes** turned on, each lake takes the water look of the biome at its centre (for example ice in cold biomes) when a **Biomes** generator is present. Islands inside a lake become holes in the water mesh: their centre stays dry on the mask and satellite image, trees and rocks can stand on them, and their shore gets stones and reeds. While the generator is selected, the viewport previews the outlines of the hollows (blue) and islands (yellow) before you click **Generate**. Rivers run into the lakes and start again where they leave, and mission animal zones treat generated ponds and lakes as fresh water. See [Lakes in hollows](docs/generators.md).
- **Ivy on buildings.** The new **Ivy on buildings** generator places vanilla ivy patches and dry climbing vines from the game (`dz\plants_bliss\building\ivy_*.p3d`) onto the exterior walls and roofs of buildings and other structures already on the map (for the whole map or inside shapes). On walls, ivy climbs upwards in continuous stems rooted at the ground while avoiding windows, doors, interior rooms and shared party walls between adjoining buildings; on roofs, patches align to the slope. Because it uses only vanilla game models, it needs no extra mod or PBO and works on maps of the game too. Under **Left out of the ivy** you can skip specific models or folders. See [Ivy on buildings](docs/generators.md).
- **Keep lakes in Realistic terrain.** The river erosion step of **Realistic terrain** now has a **Keep lakes** option (off by default) with **Smallest lake ha** and **Least depth m**, leaving large, deep hollows empty for **Lakes in hollows** instead of filling every hollow.
- **Ponds in hollows in Biomes.** Under **Biomes > Ponds and lakes**, the new **In hollows** slider puts that share of the biome's ponds into natural hollows of the ground first, before streams run into them and out again. The rest go on flat, low land as before.
- **Levees.** The **River** generator (and the streams of **Biomes**) can raise earth banks along the river to keep its floods in, on both banks or one, a set height over the water and a set distance from it. Where the ground is higher they are not needed and it stays as it is; they stop at the ends of the river and leave room where a road or railway crosses it. See [River](docs/generators.md). A project with levees opens in older versions, without the levees.
- **More detailed generated bridges.** Generated steel truss, wooden trestle, beam, arch and girder bridges have been rebuilt with realistic structural details.
- **More detailed generated tunnels.** Generated tunnels have been rebuilt with more detailed cuttings, portals and interior details.
- **Rebuilt underground passages (Cave, Mine adit, Concrete bunker).** Open entrances now run in hillside cuttings until the ground covers the roof, matching road tunnels: concrete retaining walls with coping, pilasters, weep holes and guardrails for bunkers, timber-cribbed walls for mines, and sculpted rock ravines for caves. Portals hug the slope with threshold aprons that close terrain hole edges, dead ends use clean planar rock or bulkhead geometry without stretched UVs (natural rock cliff for caves, full-height timber cribbing and rail bumper for mines, steel blast door with locking wheel for bunkers), and interiors add continuous curved lagging, ribs, dado bands, pipes, cable trays, emergency cabinets and lamps. Custom underground kits also get exact outline hole cutting, hillside cuttings, fallback portals/bulkheads and flush dead-end cap placement.
- **A page for All commands.** Everything the list can do, with the keys and what each command does, is in [All commands (F1)](docs/commands.md).

### Changed

- **Redesigned full screen mode (F11).** Full screen now shows discreet clickable handles at the four screen edges instead of popping panels open on every brush of the border. Optional edge-hover opening (toggleable from the top bar or **View > Open panels on edge hover**) waits briefly before opening, stays disabled while dragging or orbiting the camera, and skips the top-left view header zone. Side and bottom panels have compact headers with pin and close buttons, can be resized by dragging their inner edge, and shift the view header, FPS counter, minimap and compass out of the way instead of covering them. Press **Shift+F11** (or use the eye button) for **Clean view**, which hides all overlays and handles for an unobstructed 3D view (**Shift+F11** or **Esc** brings the interface back).
- **A random part** in **Change together** is now called **A part**, as it can also take every N-th object.

### Fixed

- **Full screen (F11) no longer leaves a black strip at the bottom or covers dialogs.** Entering full screen from a maximised borderless window on Windows now un-maximises the window first so the view fills the entire monitor including the taskbar area (and restores the maximised window when leaving full screen). Full screen edge panels also stay below floating windows and dialogs (**Find**, **Go to**, **All commands**, **Mission**).
- **Large projects no longer crash while opening.** Opening a project whose satellite image streams in the background (above 4096 px) could crash immediately when refreshing road bridges and tunnels before the satellite pixels finished loading.
- **Large lakes and reservoirs stay visible when their centre leaves the view.** Generated water bodies larger than 150 m are now split into seamless 100 × 100 m tiles with world-space UVs (for **Lakes**, **Dam**, **Biomes** and **Pond**), so neither the game nor the editor hides a whole lake when its centre is off-camera. The 3D view also keeps a wider margin around each grid cell (80 m instead of 30 m) when culling objects. Compact ponds stay a single file.
- **Projects that build the same map keep each other's water and caves.** Two projects with the same map ID share the folders of generated water (ponds, lakes, rivers) and underground models on the work drive. Running a generator in one used to delete the models of the other. Now each project deletes only the models it made and no longer uses, and a list in the folder (`owners.dzwe`) says which project uses which. Models made before this version are no longer deleted at all, as no project is noted for them. The Biomes generator now also keeps the outlines of its ponds, so their water models are made again when they are missing, as those of the Pond and River generators already were. Run Biomes once to have them kept.
- **A search for firs no longer finds spruces.** `fir`, `jodła` or `Tanne` found the spruces too, as the Latin name of the spruce, *Picea abies*, holds *abies*, the Latin name of the firs.
- **Textures on vertical faces of generated bridges.** Fixed UV mapping on vertical faces of generated bridge boxes.

### Good to know

- Projects saved in 0.9.3 still open in 0.9.2.1 and older versions. **Dam**, **Lakes in hollows** and **Ivy on buildings** generators are left out there, and the new **Keep lakes**, **In hollows**, **Water look from biomes**, **Left out of the ivy** and island hole fields are safely ignored.

## 0.9.2.1

### New

- **See the objects of each layer in the Outliner.** The arrow beside an object layer lists its objects by model name, with their position. Click one to select it, double-click to move the camera to it, and right-click for more: **Move the camera here**, **Select**, **Hide on the server** / **Show on the server again** (objects of the game), **Move to layer**, **Show in asset browser** and **Delete**. The list stays quick even on a layer of the game with millions of trees.
- **Hide objects of the game with a brush.** On a map of the game (Chernarus, Livonia...), turn on **Place > Object eraser** and tick **Hide objects of the game**: the brush hides the game's objects under it on the server (DayZ Editor Loader) instead of taking your own objects away. **Radius**, **Share taken away** and **Only the model under the brush** work as usual, and each stroke is one step of Undo. Hold the invert key to show hidden objects again (turn on the layer **Hidden objects of the game** first).

### Fixed

- **Objects from DayZ Editor files keep their rotation and place.** Objects that a `.dze` (or Object Spawner) file names by their P3D path instead of a class, such as `dz\structures_sakhal\...\geoplant_mainhall_left.p3d`, were turned by a fraction of a degree (the file has radians, read as degrees) and stood away from where they belong, so the parts of big buildings came apart. They now import as the DayZ Editor shows them, and Export and Build write them the same way the DayZ Editor does. If you built server objects named by P3D path with an older version, build again.
- **Lists opened in the Outliner keep their height.** A list opened near the bottom of the Outliner (the objects of a layer, the shapes of a shape layer) showed only two or three rows; it now shows up to sixteen and the Outliner scrolls.

- **No cliffs or trenches along map edges in the Realistic terrain generator.** Open map borders were previously kept frozen during river erosion, slope diffusion, valley floors, height scaling, and scree passes, leaving a steep wall or trench where the map meets the outside terrain. River erosion now runs with a temporary margin around open edges and all edge passes update the border smoothly with the interior.
- **Asset Browser thumbnails now match how buildings look on the map.** The thumbnail and 3D preview renderer now handles `Multi` layered materials (masks on the second UV set, UV tiling, macro, detail, and ambient shadow maps), `Super`, `Tree`, `Glass`, and `Water` materials, skips hidden depth/shadow passes, and uses `LOD 0` instead of `LOD 1`. Cached thumbnails are versioned so old thumbnails re-render automatically.
- **More natural river courses and configurable river starts.** Auto-found rivers now smooth out tight grid zig-zags, add gentle meanders on ruler-straight flat runs, and drop duplicate parallel channels running side by side while keeping side tributaries. Both the **River** and **Biomes** generators also gain a **River start** option: **Tapered spring** (default, tapers cleanly to a tip tucked under the bed), **Source pond** (widens into a small natural source pool), or **Flat end**.

## 0.9.2

### New

- **Multi-surface mask mode for the Fields generator.** Under **What to make > Surface mask**, the new **Multi surface (follow satellite lines)** option paints the other chosen strip surfaces along the lighter and darker lines generated on the satellite instead of filling each field with a single surface. **Line surface share** controls how much of each field uses the extra surfaces, and **Spray edges** breaks up the borders of the bands into scattered patches like a spray. Existing projects keep the previous single-surface behavior until you switch it on.
- **Linked generators and modifiers in Details and Outliner.** Selecting an object or shape now shows its linked generators and modifiers directly in **Details** as expandable inline sections, with quick **Generate**, visibility toggle, and delete actions without losing your selection. Individual shapes in **Outliner > Shape layers** can also be expanded to show their linked generators and modifiers, can be renamed (double-click, context menu, or **Name** in **Details**), and display in a taller list.
- **Delete selected shapes with `Del`.** Pressing **Del** now deletes selected shapes in **Select** and other modes as well. When generators or modifiers depend on a deleted shape (or its layer), the delete confirmation dialog warns you and lets you choose what to remove or keep in one undoable step.
- **Beach objects in the Biomes generator and built-in coastal presets.** Under **Coast and beaches**, enabling **Place beach objects** places small coastal stones, driftwood, reeds or sea ice, coastal shrubs, and optional rare boats and buoys along sea beaches in natural height bands. Choose **By biome** (with per-biome **Beach style** in **Edit the biome**), a map style (**Chernarus**, **Livonia**, **Sakhal**, **Sakhal (volcanic)**, **Takistan (Nasdara)**), or **Custom** to pick your own presets. Thirteen ready coastal presets are also available in **Content Browser > Built-in > Presets > Beaches and coast**.
- **Terrain stamps as brushes in Sculpt and Painted uplift.** **Sculpt > Terrain stamps** now has a **Modifier / Brush** switch so any built-in or custom terrain stamp can be painted directly with the sculpt brush (**Raise** follows the stamp's signed relief, **Lower** inverts it). **Realistic terrain > Painted uplift** also lets you pick brush shapes (**Round**, **Square**, **Diamond**), custom brush pictures, and terrain stamps while painting the uplift map.

### Changed

- **Object eraser moved to the Place tab.** **Object eraser** (and its **Shift+Delete** shortcut) now lives under **Place** right below **Place objects** instead of in **Paint**. While it is on, clicks erase objects instead of placing them, and the placement ghost preview is hidden.
- **Compact layer actions in the Outliner.** The **New layer**, **Edit all**, and **Show all** buttons in **Shape layers** and **Object layers** are now compact icon buttons aligned to the right of each section header.
- **Sakhal and Nasdara (Takistan) in Map config > Built on.** You can now pick **Sakhal** (`DZ_Worlds_Sakhal`) and **Nasdara (Takistan)** (`DZ_Worlds_Nasdara`) directly as a map's base world in **File > Map config** instead of typing them under **Another world**. Projects saved with them remain compatible with older editor versions.

### Fixed

- **Crash when collapsing or expanding the Outliner.** Toggling **Collapse all** / **Expand all** in the Outliner while scrolled down could close the editor when the **Objects** list was clipped outside the viewport during the animation. The visible row range is now guarded against empty or inverted clip rectangles.
- **Improved Sakhal satellite style.** Replaced the Sakhal forest and meadow satellite samples with cleaner ground patches for more uniform results in **Satellite from the mask** and the **Biomes** generator.
- **Sakhal sea ice renders with its own material.** Sea ice models (`dz\water_sakhal\Ice_Sea\...`) are no longer treated as water surfaces, so they display with their real ice texture instead of the water shader.
- **Duplicated and custom biomes in the library can now be edited.** Duplicating a built-in biome or clicking **Edit** on a saved library biome in the Content Browser now opens its full biome editor directly in **Details**.
- **Classic road parts now align when using binarized (ODOL) models.** Projects whose road parts on the work drive are binarized (`.p3d` in ODOL format, including DLC and extracted game parts) previously placed each segment offset by its model center, causing stair-stepping on curves and gaps at end pieces or turns. Binarized road models are now measured from the same origin as source (MLOD) models so segments, end caps, crossroads, and roundabouts join cleanly both in the editor and in the built map.
- **Fence and wall ground seating with MLOD models and the Fence generator.** LandContact points are now read from unbinarized (MLOD) models as well as binarized (ODOL) ones, and the Fence generator now seats each piece using its LandContact height, matching manual placement and preventing fences from hovering or sinking after building.

## 0.9.1

### Changed

- **Choose a map style for plant forest floors.** Clicking **Give plants the floor of their kind...** (in **Paint > Surface under objects** or from the asset browser) now opens a **Forest floor style** dialog first. You can keep the **Current project**'s most-used forest floors, match **By each plant's map** (Chernarus, Livonia, Sakhal, and Takistan/Nasdara plants each get their own map's floors, and snowy plants get snowy floors), or pick a single game map style: **Chernarus**, **Livonia**, **Sakhal**, **Sakhal (snow)** or **Takistan (Nasdara)**. Missing layers for the chosen style are offered to add before assigning.

### Performance

- **Large projects open much faster, without freezing the window, and use less memory.** Model metadata (`.p3d` bounds, placement and land contact) is now preloaded in parallel off the UI thread and cached on disk between editor starts instead of reading thousands of `.p3d` files one by one on the first frame. High-resolution satellite images (`satellite.rgb` above 4096 px) open immediately using a cached 4096×4096 preview (`satellite.preview`) while the full image and modifier layers (`mask.mods`, `satellite.mods`) stream in the background after the map is already on screen, without buffering a second copy in memory. Mission `areaflags.map` is loaded only when needed, and terrain LOD, mask and satellite textures are prepared off the UI thread.

### Fixed

- **Spline control points can be moved after editing a curve handle.** Dragging a Bezier curve handle could leave the handle drag active after release, so later attempts to move a point or use the gizmo kept changing that curve handle instead. Re-entering edit mode did not clear it. The drag state is now reset when the edit finishes, when a new point, gizmo or edge drag starts, and when opening another world.

## 0.9.0

### New

- **Realistic terrain generator.** It shapes the ground the way the Earth does: rock is pushed up into ranges and rivers wear it down into branching valleys. It works on the whole map or inside a polygon, from a list of steps you can switch off and reorder (coastline, uplift, river erosion, smoothing, height curve, sharp ridges, terraces, scree, fine detail and more), with five presets. Draw a coast or an island as a line or a polygon, give ridge lines and areas that rise, or paint on the map where the ground goes up. A small preview follows every change, and the Biomes generator can run again afterwards, so its streams follow the new valleys.
- **Start time of the mission (experimental mission editor).** The **init.c** tab can set the hour and minute the server starts at, next to the date.
- **Object eraser.** A brush in the **Paint** tab takes objects off the map (**Shift+Delete** from any tab). It can take only a share of them to thin a wood out, only the model the stroke began on, and it can keep what roads and generators made. One stroke is one step of Undo.
- **Select with a brush.** **Drag selects** in the **Select** tab has a third choice beside the box and the lasso: every object the brush passes over is selected.
- **Biomes generator.** It divides the map between biomes and makes the ground, forests, rocks and satellite of each, so that they fit together. It works on the whole map by the climate (colder high up, wetter in valleys and near water), or in the polygons you draw. A shape with a biome of its own always gets that one. The map shows the biomes in colours before anything is made, and each of its parts can be switched off. Your own trees and rocks stay unless you choose to replace them. Sea shores get beaches, and trees keep back from the water. **Rain shadow** makes slopes facing the wind wetter and the land behind the ranges drier. **Free surfaces per tile** leaves room on every texture tile for your own painting (2 by default). Where a tile would hold more surfaces than the game allows, the beds of streams and the forest floor under trees stay first, and a small stray patch of one biome in another goes to the biome round it, whole, instead of being cut off along the edge of the tile.
- **Eleven ready biomes.** Six new ones, Winter forest, Taiga in late autumn, First snow (early winter, between Central Europe and the winter), Dry steppe, Mediterranean coast and Swamp, join Central Europe, Summer countryside, Arctic and volcanic, Desert and steppe, and Alpine mountains. You can change each of them, save your own in the library and share them in `.dzwelib` files.
- **Plants of Takistan (Nasdara)** in the forest brush and the Forest generator, with forest presets such as palm oasis, olive grove and desert scrub.
- **New renderer.** The views, model previews and the whole window are now drawn with Vulkan (through wgpu) instead of OpenGL.
- **The sky of the game in the 3D view.** With the game data on the work drive, the editor now draws the sky as DayZ does: the same clouds, high thin clouds, far hills and haze, read from the weather of the map's base world (Chernarus or Livonia). **Overcast** in **Lighting** goes through the cloud stages of the game, from a clear sky to a storm, and the clouds turn slowly. The height of the sun gives the colours of day, sunrise, sunset and night, and the fog on the land and the sea takes the colour of the sky.
- **Water like in the game.** The sea, lakes and ponds have the colours, waves and sun glints of DayZ. The water follows the sky: blue-grey at noon, dark under heavy clouds and pink at sunset. It fades into the horizon, and shallow water shows the net of light on the bottom. With the game data on the work drive the waves come from the game's own texture.
- **Lighting presets set the clouds too.** **Morning**, **Noon**, **Evening** and **Overcast** now change the clouds together with the sun. The **Lighting** menu tells whether the sky of the game or the simple sky is drawn.
- **Your own snow on buildings.** The **Snow on buildings** generator takes your own texture (`.paa`, or a picture that is turned into one). The editor makes the `.rvmat` from the settings there: normal map (`_nohq`), shine (`_smdi`), specular and Fresnel, which start as on the snow of Sakhal. You can also choose your own `.rvmat`. **Texture repeat m** sets the size of the texture. Build packs your files with the snow.
- **A satellite painted with the textures of the surfaces.** **Satellite from the mask** has a new choice, **Paint with: Textures**. It uses the textures themselves, toned to the colours of the surfaces, without a repeat that shows, and lets the surfaces grow into each other at the edges, so the image looks much more like a photo.
- **A satellite that looks like Chernarus, Livonia or Sakhal.** **Paint with: Chernarus**, **Livonia** or **Sakhal**, in **Satellite from the mask** and in the Biomes generator, paints the ground in the colours and grain of the satellite image of that map: dark forests and meadows on Chernarus, greener meadows and pale stubble on Livonia, brown tundra, snow and snowy forests on Sakhal. In the Biomes generator each biome can have a style of its own, so snowy mountains look like Sakhal beside the green valleys of Chernarus. A satellite made on shapes, by Satellite from the mask, the Biomes generator or the Fields generator, fades into the image round them in a ragged band instead of ending on a sharp line.
- **Ponds and lakes in the Biomes generator.** It finds flat, low ground for them and gives them uneven shapes, from small ponds to lakes, with the water model and basin of the Pond generator. You choose how many, how large, how long and how uneven they are, how flat the ground must be and how far they keep from roads and buildings. Each biome has its own number of ponds and look of the water.
- **Bed and shore of ponds and lakes.** The Pond generator and the ponds of the Biomes generator paint a surface under the water and a ragged strip of shore round it into the mask, and lay stones and clumps of reeds along the water. Each water style comes with surfaces and models of its own world; you can choose others, and how wide, ragged and full the shore is.
- **Fields on the satellite.** The **Fields** generator now also paints its fields into the satellite image, with rows, ploughed soil, hedges and tracks as on Chernarus. Draw a polygon and drop the generator on it. You set how many fields there are and how large, their direction (also along the contours of a slope), bend, uneven borders, crops, rows and hedges, or start from one of five ready layouts. Generators already in your projects work as before until you switch this on.
- **Rivers and streams with water of their own.** The River and Stream generators now make a water mesh fitted to the line, as the river of Livonia has, instead of laying the game's 24 m pieces. The water always runs downhill, whichever way you drew the line, and its width changes a little along the river. The bed is cut like the rivers of Chernarus: rounded under the water, with sloped banks and a low bank where the ground lies lower than the water. The water uses the flowing water of Chernarus (river or stream) or the still water of any pond style, also ice. Build packs it into the map with the ponds. Gravel is painted under the water and on its first metre, tall grass on the banks, and stones, reeds, burdock and bushes stand along both sides, as along the rivers of Chernarus; you can choose other surfaces and models and how wide and full the banks are. Rivers already in your projects keep the game's pieces; **Water mesh of its own** switches them over.
- **Streams found on the terrain.** Put the River generator on a polygon or the whole map and it finds where water runs: streams start narrow where water gathers, widen as they go and meet the water of the stream they run into. Only streams that reach the sea, or run into one that does, are made. **Steepest stream °** leaves out steep mountain stretches, so streams begin below steep slopes instead of running down them like waterfalls. The Biomes generator has **Streams and rivers** too, and each biome sets how wide its streams are (none in the desert, frozen in the cold biomes).
- **Bridges and fords.** Where a river crosses a road of the road network, the road now runs over a wooden bridge from bank to bank; where a narrow stream crosses it, through a ford with gentle banks and shallow water. You can choose the kind of bridge and from what width of water it is built, or switch it off. The bridges and fords are part of the road afterwards.
- **Jump with the wheel.** Click the mouse wheel in the 3D or 2D view to take the camera to that place, at eye height above the ground, water or roof. With Shift it keeps its height. Dragging with the wheel still pans.
- **Forest floor by kind of tree.** Trees of a forest get the floor they stand on in Chernarus and Livonia: needles under spruce, pine and larch, leaves under beech, oak and birch, snowy forest floor under trees in snow. This works in the Forest generator (**Ground under the trees > Forest floor by kind of tree**), in **Surface under objects** and in the asset browser, which shows the floor of each tree as "(automatic)". The editor finds the floor among the layers of your project, also when they come from Livonia or have names of your own. A surface you chose for a species or a model always comes first, also in the Biomes generator, whose forests otherwise keep the floor of their biome.
- **Give plants the floor of their kind.** A button in **Surface under objects**, and **By kind of plant** in the asset browser's menu of the surface under models, give every tree, bush, stump and fallen trunk the forest floor of its kind at once. All conifers get one floor and all other plants another, of those the mask uses most, so a tile holds fewer surfaces. A floor the project has no layer for is offered to add. If that replaces surfaces you chose yourself, the editor asks first.
- **Surfaces are known by their texture.** The game knows a surface by its texture, so the generators, the forests and **Surface under objects** now find a layer by its texture first, then by its material, then by its name. A renamed layer keeps working, and a surface chosen under a model in the asset browser fits every project.
- **Warnings about layers.** The **Surface layers** section tells you when two layers have the same mask colour or the same texture. **Give each layer a colour of its own** fixes the colours and leaves the painted ground as it is.
- **See the texture tile under the brush.** Tick **Show the texture tile under the brush** under **Surface layers** to see why the brush refuses a surface. The tile under the brush gets an outline: green while it has room, amber when it is full, red when it is over the limit. A box in the corner of the view lists its surfaces, with their share of the tile, and says whether the brush can add the chosen one.
- **Frame limit.** **Edit > Settings > Graphics > Frame limit (FPS)** caps how many frames a second the editor draws: 30, 60, 90, 120 or 144. The graphics card then runs cooler and quieter. It is off by default.

### Performance

- **Turning the camera low in a town is smooth.** Models and textures behind the camera no longer drop out of the card's memory and load again at every turn, and the lists of objects and grass are worked out on all processor cores.
- **Memory for models** set to **Auto** now goes by the memory of your graphics card: all of it but 4 GB, from 1.5 to 12 GB. Cards that share the memory of the computer keep to 1.5 GB. If the editor takes too much memory next to other programs, choose a lower limit in the graphics settings. The limit now counts the memory really taken, so the same number holds fewer textures than before.
- The minimap is no longer worked out again each time a model loads.
- **The editor stays responsive while generators run** and place many objects.
- **Closing is quick.** A large project no longer freezes the window on exit. The editor now asks first if a save, a backup or another task is still running.

### Fixed

- **Maps built on Chernarus start again.** The game showed *Addon '..._world' requires addon 'DZ_Worlds_Chernarusplus'*: the map now asks for the addon the game really has, `DZ_Worlds_Chernarusplus_World`. Build the map again.
- **New surface layers get colours of their own.** Layers added by hand, by the Biomes generator or on import of a WRP or a `layers.cfg` without colours all got the same red, so the mask could not tell them apart. Existing projects can be fixed with **Give each layer a colour of its own**.
- **Generators paint all the surfaces they should.** A surface that was painted over completely still counted on its texture tile, so the sixth surface of a tile was left out and a straight edge showed.
- **Forests are complete right after the start.** The Forest generator waits until the list of models on the work drive is read. Before, it could run without finding its trees.
- **Broadleaf forest is no longer guessed as a road.** **Satellite from the mask** gave surfaces such as `cp_broadleaf_dense1` the grey of asphalt. Press **Guess from the names** to get the new colours.
- **Building materials look as in the game.** Roofs and cabs take the right texture, black bars, dark windows and patchy roofs are gone, and walls, roofs and cars have the colours, rust and dirt they have in the game, also when buildings are drawn on the satellite map.
- **Models seen from afar keep their materials.** Models whose last level of detail is empty, such as some sheds, no longer lose their materials.
- **Cliff rocks stand upright.** The **Cliffs** generator no longer leans its rocks over with the slope, and sinks them deeper on steep ground, so their downhill side does not hang in the air. A Cliffs generator you already have places them this way the next time it runs.
- **The camera speed is kept** between starts of the editor.
- **No empty window at the start.** The editor's window no longer flashes empty and disappears before the editor opens.
- **Ambient occlusion levels differ.** **Low**, **Medium** and **High** in the graphics settings looked almost the same. Each level now reaches further and shades more: from thin shadows in corners to wide, soft ones under eaves, in gateways and along walls. Leaves and grass are shaded more gently, so they no longer turn into dark specks. The dark horizontal lines it drew over flat ground, roads and water are gone.

### Good to know

- **The editor now needs a graphics card with Vulkan.** OpenGL 3.3 alone is no longer enough. If the editor does not start, or closes when you open a project, update the drivers of the graphics card.
- Solid faces of models are now seen only from the front, as in the game. A wall or roof made with one side only is invisible from behind.
- Without the game data on the work drive the editor draws its own simple sky. Base worlds whose weather cannot be read, such as Sakhal without its config on the drive, get the sky of Livonia.
- The sky is only a preview in the editor. It does not change what Build packs into the map.
- Dropping a biome on the map now adds a Biomes generator. Before, it added Surface painting with the rules of the biome. **Surface painting** still has its biome presets.
- Projects saved in 0.9.0 still open in 0.8.3. Biomes and Realistic terrain generators are left out there; the ground they made stays. Rivers with water of their own lose that water there. An own texture or material of the snow is left out there.
- Forest generators made before 0.9.0 keep their ground under the trees as it was: **Forest floor by kind of tree** is off in them and on in new ones. If you chose surfaces for trees of a forest in the asset browser before, the editor asks once whether to keep them.
- Surfaces chosen under models in the asset browser are now kept by their texture. 0.8.3 does not find surfaces chosen this way.

## 0.8.3

### Performance

- **Non-blocking project saves and lighter backups.** Saving and autosaving now run on a background thread so the editor stays responsive, and both saves and backups clone only the parts of the world that actually need writing instead of copying the entire world on the UI thread.
- **Incremental `data/layers/` export.** Exporting terrain tiles now hashes tile pixels and skips re-encoding unchanged `.paa` and `.rvmat` files, removing only stale files left over from earlier exports.
- **Smoother 3D viewport and generator UI.** The viewport releases the renderer lock before running CPU occlusion and ground clutter placement, uses a spatial grid for road clutter blocking, reuses a single terrain pick per frame across tools and overlays, and caches generator panel context instead of rebuilding it every frame.
- **Faster undo, import, export and lower memory use.** Undoing terrain modifier changes recomposes only the affected area instead of the whole map; `ObjectStore` periodically compacts removed slots when undo history does not reference them; WRP tile stitching decodes tiles in bounded parallel batches; and `.asc` heightmap export streams rows through a `BufWriter`.
- **Parallel generators and fewer allocations.** Forest mask classification, road water-obstacle rasterization, terrain modifier recomposition and railway track building now run in parallel; roadside, tree alley, guardrail and trail-clearing generators use a spatial segment grid instead of quadratic loops; and A* routing and forest dart throwing avoid hot-loop heap allocations.
- **Unified BI parsers and dedicated release build profile.** Shared `.odol` and `.paa` readers between `forest-core` and `road-core` remove duplicate code, and release binaries are now built with a dedicated `dist` profile (`codegen-units = 1`).

### Good to know

- Projects saved in 0.8.3 remain fully compatible with 0.8.2 (no project format changes).

## 0.8.2

### New

- **Bulk DayZ Editor and Object Spawner import, binary `.dze` support and server file splitting.**
  - Import multiple DayZ Editor (`.dze`, both text and binary) and Object Spawner (`.json`) files at once by dropping them onto the window or picking a mission folder (including `.dze` files inside `EditorFiles` subfolders).
  - **Export** and **Build** can now write DayZ Editor files in the binary format saved by DayZ Editor, save object files directly into the project's mission on **Build** and **Play**, and split server object files per layer or into smaller parts.
  - On game-map projects, **Build** shows which layers and how many objects are written for the server (in a collapsible list), and the default first layer is now named **My objects**.
- **Leave models and layers out of Snow on buildings.** You can now exclude individual models or whole layers from the **Snow on buildings** generator, just like satellite baking. A model's right-click **Leave out** menu now covers both satellite baking and snow.
- **Refreshed Build tab and updated bridge steel materials.** The **Build** tab now matches the layout of the other editor panels with clearer sections and an output log frame, and generated bridges use updated materials with new steel textures.

### Performance

- **Smoother 3D viewport and asset loading.** Hovering in **Place** mode now uses its own preview buffer instead of copying and re-uploading the whole scene on every frame; OpenGL uniform locations are cached once at startup; model footprints and outlines are computed on background worker threads; building proxies load through a bounded worker pool; DXT textures skip redundant RGBA copies; satellite painting throttles full mipmap rebuilds; and the sea mesh is frustum-culled when off-screen.
- **Faster UI panels on large maps.** The Mission editor's **Types** tab and the **Asset Browser** cache their filtered lists instead of rebuilding them every frame, and the **Outliner** virtualizes its **Objects** list and avoids quadratic modifier lookups.
- **Faster saves, exports, routing and lower memory growth.** Saving streams `height.f32` without allocating a full byte copy and skips rewriting unchanged `satellite.mods` / `mask.mods`; mask block export avoids per-block heap allocations; road routing cost fields, earthwork grading and multi-tile mask recomposition run in parallel; `thermal_erosion` double-buffers instead of cloning the heightmap each step; `find` uses the spatial grid when searching inside areas; Undo memory tracking uses exact tile sizes; and CPU picking/occluder meshes are freed together with evicted GPU models.

### Fixed

- **Skewed railway level crossings.** Concrete and timber crossing slabs now keep straight, unsheared textures at any angle, align cleanly with sharp road angles (down to ~10°) so roads no longer stick out past the slabs, and span the full width of the track and ballast embankment.
- **Snow on windscreens and vehicle wrecks.** Glass now holds snow only when nearly flat (no stiff band on steep windscreens), snow on glass is visible from the inside, and openable parts such as wreck boots no longer collect snow on or underneath them.
- **DayZ Editor import layers and undo.** Each imported file keeps its own layer, and hiding game objects is undone together with the import.
- **Team work merge for exclusion lists.** Lists of models left out of satellite baking and snow now merge model by model in team work.

### Good to know

- Projects saved in 0.8.2 still open in 0.8.1 (snow exclusion lists are simply ignored by 0.8.1).

## 0.8.1

### New

- **Custom pond and lake meshes with game water styles.** The **Ponds and lakes** generator now builds a custom `.p3d` water mesh fitted to each polygon instead of laying `pond_50x50` tiles side by side, so small ponds and irregular shorelines fit cleanly without sticking out. Choose a **Water style** from the game's maps: *Chernarus (lake)*, *Chernarus (mossy pond)*, *Livonia (pond)*, *Livonia (clear)*, *Sakhal (ice lake)* (walkable frozen ice), *Sakhal (volcanic)*, and *Takistan (muddy)*. The 3D view previews each style with its tint, clarity, ripples and game surface textures (such as Sakhal ice and Chernarus moss), and Build packs the meshes into `generated_ponds.pbo`.
- **Smooth spline polygons and lines in Shapes.** Tick **Smooth curve (spline)** when drawing a **Polygon** or **Polyline** to place a few control points and get a rounded curve live as you draw. Drag, add or delete control points afterwards, pull the blue Bezier tangent handles on any selected control point to shape individual arcs (hold **Alt** to break a corner, or click **Reset handles**), adjust **Curve detail**, convert any existing shape with **Smooth (spline)**, or freeze it with **Bake to vertices**. Works with 3D heights, every generator (ponds, rivers, forests, fences, tunnels), SHP export and team work.
- **Open project folder.** **File > Open project folder** (also in **All commands**) opens the current project's folder directly in Windows Explorer.
- **Mission editor: loot distribution analyzer and 2D/3D GPU heatmap (experimental).** New **Distribution** tab (and **Distribution** button on any type) computes every place a `<type>` can spawn across buildings (`mapgroupproto.xml`, `mapgrouppos.xml`, `areaflags.map`), static event objects, direct event children, infected territory zones, clusters, dispatch proxies and parent containers in `cfgspawnabletypes.xml` / `cfgrandompresets.xml`. Toggle layers and value tiers, cycle or jump the camera to individual sources, and preview a smooth 25×25 m green–yellow–red heatmap directly on the 2D and 3D terrain (matching **Object density**).
- **Mission editor: dedicated Spawnable types & Random presets editor (experimental).** Full editor for `cfgspawnabletypes.xml` and `cfgrandompresets.xml` supporting DayZ 1.30 `hoarder`, `unique`, `<damage min max/>`, `<bind name/>`, `<subcounter min max/>`, `<spawn batch/>`, `<cargo>` and `<attachments>` blocks with nested child blocks, exact per-item spawn odds, **Preview (Roll)** drop simulation, attachment and magazine slot compatibility checks with **Add by slot...** from `CfgVehicles`, **Merged view**, **Extract** / **Inline** / **Rename with refs** preset refactoring and bulk operations.
- **Mission editor: upgraded Loot (`types.xml`), Events, Messages, Files and Check (experimental).**
  - **Loot (types):** two-row search bar supporting prefixes (`c:`, `u:`, `u:@`, `v:`, `v:@`, `t:`, `f:`), state filters (*Overridden*, *Spawning*, *No spawn*, *No category*), **Merged** multi-file view with field sources, **Human time** formatting, larger `256×256` 3D model hover tooltips on the list, cleaner two-column numeric editor with tag summaries in section headers, **Add delta (`+/-`)** in bulk edits and clickable **Used in** jumps.
  - **Events:** edit `deloot`, `spawnsecondary` and `trace` on `<child>` entries, merged multi-file view, DayZ 1.30 spawner warnings, group rename updating `cfgeventspawns.xml`, creating empty groups, and an expanded list of map spawns with one-click camera jump.
  - **Messages:** edit any `<ce type="messages">` file, schedule `<time>` (`HH:MM[:SS] [DD[.MM[.YYYY]]]`), insert `#name` / `#port` / `#tmin` tokens with live preview, track the `1151`-byte UTF-8 limit and see ignored-field warnings.
  - **Files & Check:** create and register any CE XML file kind (`types`, `messages`, `events`, `spawnabletypes`, `randompresets`) via **Create CE file** or detach entries with **Unregister CE**, plus extended validation against `CfgVehicles` (`ClassIndex`), 32-bit flag limits, attachment slots, preset references and message schedules.

### Fixed

- **Natural pond banks, neighbouring ponds and small ponds.** Pond terrain modifiers now slope smoothly into hillsides instead of creating a wide flat shelf with a sharp drop, adjacent ponds no longer bury each other's basins when placed side by side, and small ponds automatically scale their shore blend so they reach full depth in the middle.
- **Map config window no longer slows down the editor.** The `world\config.cpp` preview is now cached and only renders visible lines instead of rebuilding the config and road tunnel holes on every frame.
- **Imported missions stay inside the project folder and are included in backups.** Importing or adapting a mission now detaches it from the source folder, names it after the current map (`dayzOffline.<map_id>`) and copies it straight into `<project>\mission\` when the project is saved, so the original folder (such as vanilla Chernarus) is never modified. Mission **Overview** now labels the field **Export folder name**, warns with a one-click fix when the suffix does not match the current map, and adds **Open mission folder**. Project backups (including `.team/before-merge` before a team merge) now include the `mission` folder as well.

### Good to know

- Projects saved in 0.8.1 still open in 0.8.0 (the new pond style and spline control point fields are ignored by 0.8.0; spline shapes still appear with their smooth sampled vertices, existing placed pond meshes stay as objects, and to pack them in 0.8.0 add `generated_ponds` in Build).
- Existing pond generators from earlier versions keep their settings and generate custom fitted meshes the next time you run them.

## 0.8.0

### New

- **Objects for a server on the game's own maps.** **File > New project on a game map** opens Chernarus, Livonia or another world from the work drive, with its ground, satellite image, place names and all its objects. Place your own objects on it, also with generators, hide objects of the game, and paint **Terrain holes** in **Sculpt** (packed into `generated_holes.pbo` in the project's small mod so the map's `.wrp` stays untouched). Build writes the server mission, and the objects are placed by the game's **Object Spawner** or by **DayZ Editor Loader** (`.dze`, needed to hide objects). The game's ground, surfaces, roads and objects cannot be changed. See [Maps of the game](docs/guide.md#maps-of-the-game).
- **Your own bridges, tunnels and railway tracks (experimental).** A kit makes the bridges, tunnels or railway tracks of generated roads out of your FBX, OBJ, glTF or P3D (MLOD) models. The editor makes what is missing: LODs, collision, the road surface to drive on, textures and materials. **Make a kit** is in the right-click menu of the content browser, with a live preview, and kits are saved to your library. A bridge with a *Pylon* part hangs from cables. A track kit has a track, buffer stop, level crossing and track on bridges, chosen in the **Railway track** list or the **Railway tracks** folder of the content browser. Share kits as `.dzkit` files with **Export...** and **Make a kit > Import kits...** (or by dropping `.dzkit` files on the window). Sample models are in [`samples/kits`](https://github.com/MrKamil404/DZWorldEditor/tree/main/samples/kits). See [Making models for kits](docs/model-kits.md).
- **Switches, level crossings and crossing signs on generated railways (experimental).** Where railways meet at a switch, the leaving track sets off along the main line on longer sleepers, with a switch lever beside it. At level crossings the track keeps its height and the road comes up to the rails at a gentle slope between low concrete or timber walls, with crossing slabs as wide as the road's asphalt (also where they cross at a slant). Dirt and gravel roads come up on a concrete approach and end before it, chosen per road with **Level crossings** in the Selected road panel. The game's railway crossing signs (St Andrew's crosses) and the countdown posts 80, 160 and 240 m before the track (G-1) stand by themselves beside roads approaching a crossing, turned off per road with **Railway crossing signs**. The status bar shows how far making generated roads got and what stage it is on.
- **Saved generated roads (no rebuild on startup).** Generated road, bridge, tunnel and railway models are saved with the project (`road_cache.dzrc`), so reopening a project shows them right away without rebuilding, and an editor update does not change existing roads on its own. Click **Rebuild roads** in the Roads panel to rebuild them on demand, and use **Rebuild generated roads** in the **Build** tab to choose whether Build packs the saved models or rebuilds them fresh.
- **Folders for kits and forest presets in the library.** Kits of bridges, tunnels and tracks and forest presets can be moved into folders of **Library > Presets**, by dragging or with **Move to library folder**.
- **Zones from the map (experimental).** The mission editor can fill a mission from what the map looks like: player spawns on the coast, animal territories with a habitat for every animal, infected zones over the buildings, helicopter crashes, convoys, police roadblocks, vehicles and boats, and, if you want, loot tiers. Choose *Vanilla*, *Hardcore* or *PvP* and change any number. Animals and events of other maps and mods are included. See [Mission editor](docs/mission-editor.md#zones-from-the-map).
- **See what every event places (experimental).** In the Mission mode every event spawn shows its car, wreck or crash, tinted amber.
- **Play without waiting and Spawn at Player start.** **Play** starts the game at once when the map has not changed since the last build, and writes only the mission. When the map has changed, it asks whether to build first. In **Build > Playing**, **Spawn at Player start** teleports your character to the editor's Player start point on every join; untick it to use the mission's or vanilla spawn points.
- **Faster generated roads, kits and 3D view, and smaller road PBOs.** Road, bridge, tunnel, kit and PAA generation runs in parallel with an incremental per-piece road cache, welded mesh vertices and DXT1 specular maps for smaller PBOs. The 3D view runs SSAO at half resolution and frustum-culls road overlays, signs, mission ghosts and clutter blocks.
- **Sharp ground patches with matching clutter around terrain holes.** The ground collars restoring terrain around road tunnel portals and underground passage entrances now bake at full sharpness (up to 2048 px) and automatically scatter surface-matched grass and clutter on their exposed ground.
- **Gaps and damaged stretches in fences.** The Fence generator's *Wickets, gates and gaps* can now leave an **Empty gap** or lay a **Damaged stretch** at a place you click on the fence. A damaged stretch takes the damaged pieces of the fence's object preset (keep them at a small weight, and they show up rarely elsewhere), or else the game's damaged copies of the pieces, or a model you choose.
- **Shorter pieces at the end of a fence.** With *End stretches with shorter pieces*, the Fence generator fills the end of each stretch with shorter pieces (your own, from the preset, or the same fence in another length from the game) instead of pushing all pieces over each other.
- **Postboxes and bins at gates.** *Postboxes and bins at wickets and gates* stands a postbox or bin beside all or some of the wickets and gates of a Fence generator, outside the fence and facing away from it.
- **Ground for caves and tunnel mouths.** The **Terrain holes** tool can export the ground round a hole as an OBJ with its picture, to make a cave or the mouth of a tunnel on it in Blender. The edges match the hole the game leaves. Drop the finished P3D on the export in the list and click **Put the model in place**: it goes back to exactly the same spot. See [Terrain](docs/terrain.md#ground-for-a-3d-model-caves-tunnel-mouths).
- **Underground passages (caves, mine adits, concrete bunkers) and 3D shape sinking.** New polyline generators (**Cave**, **Mine adit**, **Underground bunker**) build hollow, walkable underground passages with faceted 3D rock walls, timbered mine sets with narrow-gauge rails and lamps, or reinforced concrete bunker corridors. Open entrances cut terrain holes with seamless satellite-matched ground patches (restored when the generator is deleted), add underground lighting zones to `cfgundergroundtriggers.json`, and pack into `generated_underground.pbo` at Build. Shapes now support optional 3D heights (**Place on ground** toggle, 3D X/Y/Z move gizmo per point or whole shape, multi-vertex selection via Shift+click, box select and Ctrl+A) so passages can be sunk below terrain directly.
- **Cableway and ski lift generator.** New polyline generator (**Cableway and ski lift**) places vanilla ski lift or industrial cableway stations, slope-matched intermediate towers, pitched ropes and hanging carts along a hillside polyline.
- **Snow on buildings.** A new generator lays a layer of snow on the roofs, sills and ledges of the buildings on the map, or inside a polygon. You choose what gets snow: buildings, other structures and props (sheds, containers, tanks, tents, piles of wood, rubbish), wrecks, walls and fences, rocks. Nothing gets snow under a roof or a shelter, and trees and bushes are left out. **Smooth edges** chooses smooth or flat shading of the snow. You choose how deep the snow is, the steepest roof that holds it and how softly it ends at the edges. The snow is made from each building's own model, so it fits every building, and Build packs it with the map (`generated_snow.pbo`). It ends softly where a roof or a car's body bends down, bridges narrow gaps between logs and boards, lies on windscreens and sunroofs, and has no flaps, cracks or loose bits round beams, bonnets and hips of roofs. Walking on the snow sounds and leaves puffs of snow like on Sakhal, on any map and with either texture, and no stash can be dug in it. See [Generators](docs/generators.md).
- **One fence between neighbouring plots.** Where two plots of a Fence generator meet, or a fence runs along an older Fence generator, only one fence is laid. Settlement fences its yards the same way. Turn it off with *One fence on shared borders*.
- **Mission editor: non-overlapping area flags, territory tools and loot type tools (experimental).**
  - **Area flags (`areaflags.map`):** tick flags to keep in a non-overlapping group so painting clears the rest, and use **Carve overlapping** to remove existing overlaps across the map.
  - **Territories:** distinct colours by zone kind (such as military vs. village infected), filtering the map to the active territory file (**Selected only**), clicking and dragging anywhere inside a territory circle, and **AI Usage** presets (*Rest*, *Graze*, *Water*, *HuntingGround*, or *Dynamic event*).
  - **Loot (`types.xml`):** sortable columns (including *Value*), flag and issue filters, full-row selection with larger item previews, starter presets for new types, importing and merging external `types.xml` files, scanning the work drive for missing item classes, copying/pasting settings, moving selected types between files, and showing references in `cfgspawnabletypes.xml` and `events.xml`.

### Fixed

- A build that fails or is cancelled leaves the mod as the last good build left it. **Cancel** stops AddonBuilder at once. Build folders outside the work drive are refused.
- A navmesh saved under another name (often without `.nm`) is renamed `navmesh.nm` and packed into the map.
- Towns of the game's maps count as towns for zones and spawn groups from key points and on the 2D map.
- Russian place names are read correctly.
- Objects turned straight up or down are loaded turned the right way.
- The test server reads the mission's `cfggameplay.json`, so its settings work in the test.
- The About window shows the author and the licence.
- Right-clicking in the 3D view and choosing **Set player start here**, **Place selected model here** or **Move camera here** now uses the clicked ground position.
- Bridges built from custom kits keep their road surface on the bridge deck instead of conforming it to the terrain underneath.
- Inner curves of generated road junctions no longer show radial texture striping.
- **Ctrl+Z / Ctrl+Y** now undo and redo changes inside the 3D loot point editor (`mapgroupproto.xml`), including loot points, containers and dispatch proxies.

### Good to know

- A project on a game map is for 0.8.0 and newer. 0.7.0 opens it but does not know it is a game map, so do not edit or build it there.
- Older versions show a bridge made of a kit as a beam bridge, a tunnel made of a kit as a vaulted tunnel, and a railway made of a track kit as the editor's own track. Level crossing approach and crossing sign choices on roads are ignored by older versions.
- Putting kits and forest presets into folders of **Library > Presets** is saved in `library.json`. Older versions open the library, but if they save it, those folder assignments are lost.
- The first **Play** after updating asks whether to build, because the editor does not know what the old build was made from.
- A project with gaps or damaged stretches still opens in 0.7.0, which lays a whole fence there.
- A project with exported ground still opens in 0.7.0, without the list of exported ground. The models already put in place stay.
- A project with *Snow on buildings* generators still opens in 0.7.0, without those generators. The snow they placed stays; to have it in the game, turn on the `generated_snow` folder in the Build panel of 0.7.0.
- Fence generators and settlements from earlier versions lay one fence on shared borders when you run them again.

## 0.7.0

### New

- **Generated roads (experimental).** Turn on **Edit > Settings > General > Show experimental features** and choose **Generated roads** at the top of the Roads panel. The editor makes its own road models, so a road follows any curve and roads meet at any angle. Classic and generated roads can be used on the same map.
  - Draw roads **Live** or **By points**, or let **Route across terrain** find the way. A click with the **Select** tool shows a road in the Details, with a button to edit it. Edit its points, select several roads or points at once, round corners and raise roads together with their terrain.
  - Junctions are one seamless surface made from the game's road textures, and look the same in the game as in the editor.
  - Stop and give-way lines, arrows, pedestrian crossings, solid and dashed lines and pictures of your own can be painted on the roads. The game's traffic signs can be set where roads come in, and **Auto signs & signals** places signs, traffic lights, railway signals and crossing signs for the whole network.
  - **Terrain under the road** grades the ground, and each road is listed among the **Terrain modifiers**. Generators, baking into the satellite and the surface under objects work on these roads too.
  - **Bridges** (beams, arches, steel girders, steel truss, wooden) and **tunnels** (vaulted, rectangular, round) are made with the game's textures, with their own settings. Tunnels make their terrain holes by themselves and can add underground triggers to the mission.
  - **Railways** are built as 3D tracks with ballast, sleepers and rails, with switches and level crossings. Free ends of roads fade into the ground.
  - Build (F7) packs the models into PBOs of their own (`generated_roads`, `generated_bridges`, `generated_tunnels`), each under 2 GB. They are also written for Terrain Builder, as an object list with a `.tml` library.
  - In team work, generated roads are merged road by road and junction by junction.
- **Road catalog.** Right-click a road in the Content Browser and choose **Road catalog...** to make your own road types (width, texture, surface, material and how the in-game map shows it) and to add your own road decals, junction lines and sign models. Pictures you import are kept in the project and packed into the map.
- **Road damage zones.** Draw a polygon and drop *Road damage zone: light*, *medium* or *heavy* on it. Only the roads inside are hurt: cracks, wrecks, shell craters, burn marks and rubble. Zones can lie one inside another. The wrecks and road decals generator can now also throw debris beside the road.
- **Objects on bends.** A new generator that places objects only along the curves of a road or line, such as guardrails on the outer side of bends.
- **Brushes that keep to the ground you choose.** **Paint only where** limits the surface brush, and the clone, adjust and colour brushes of the satellite and **Fill shapes**, to a height, slope, hollows or ridges, wetness, or a distance from water and roads.
- **Forest rings and conditions.** **Add ring** grows rings of other presets behind the edge of a forest, each with its own width and density. Forests can also keep to ground of a chosen height, wetness, hollows or distance from water and roads. Both work in the generator and in the forest brush.
- **Rain and Landslide brushes** in Sculpt wear down only the ground under the brush: hydraulic and thermal erosion.
- **Find objects** (Ctrl+Shift+F) selects objects by model name, layer, who placed them, size, lean, height over the ground and the ground they stand on, such as all trees closer than 4 m to a road.
- **Change together.** With several objects selected, the Details can turn, size, move and raise each at random, give all the same yaw, scale or height, and keep or delete a random part of them.
- **Map check puts things right.** It now also finds trees and bushes inside buildings and on roads, and hanging houses and trees it missed before. **Drop hanging objects** and **Remove plants in the way** fix the whole map with one click.
- **All commands** (F1) is a list you search by typing. It runs any command, opens recent projects, goes to places and selects models on the map.
- **Themes.** **Settings > Display** has *Dark*, *Light*, *Midnight*, *Olive*, *Like Windows* and your own colours, and an accent colour of the theme, of Windows or your own.
- **Russian interface.**
- **A notice while the project is saved or autosaved**, so a short pause does not look like a freeze.

### Fixed

- Roads, objects and grass no longer disappear from the view after you change the terrain resolution in Sculpt.
- The edge of forests grown from mask zones now lies where it should.
- The density of further forest presets and of the forest edge now works over its whole range. With the forest brush, undergrowth no longer thins out the forest where strokes overlap.
- Deleting objects from the Map check list no longer asks to delete the road that is selected.
- Generator rules with conditions such as wetness or distance to water get smoother edges.
- Shapefiles of layers named in Cyrillic or other alphabets no longer overwrite each other.
- The top view no longer shows a round glare on shiny models such as roads.
- Models that lay faces over one another, such as crossroads, are drawn in the right order.

### Good to know

- **F1 now opens All commands.** Keyboard shortcuts moved to Shift+F1.
- **Generated roads are experimental** and may still change. Check them in the game before you publish a map.
- **Textures of generated junctions.** The textures of junctions, road ends, markings and the ground round tunnels are changed copies of DayZ textures, which belong to Bohemia Interactive. Use them for DayZ only and not for commercial purposes, and say where they come from in the description of a published map. Build writes `NOTICE.txt` beside them. If you are not sure that you may share them, ask Bohemia Interactive. See [Roads](https://mrkamil404.github.io/DZWorldEditor/roads#generated-roads-experimental).
- Projects from 0.6.1 open in 0.7.0. *Wrecks and road decals* laid on a polygon now use the roads inside it. In 0.6.1 they followed its outline, so look at them after you run them again.
- **Going back to 0.6.1:** a project saved in 0.7.0 opens there, but without generated roads, custom road types, road pictures, *Objects on bends* generators (the objects they placed stay) and forest rings and conditions. If 0.6.1 saves the project, these are lost, so keep a copy. Road damage zones stay as they are until you run them again there: 0.6.1 lays the damage along the outline of the polygon.
- Your library and `.dzwelib` files work in 0.6.1 without the *Objects on bends* presets. If 0.6.1 saves the library, those presets are lost.
- **Team work:** everyone should update to 0.7.0. Version 0.6.1 leaves generated roads, custom road types and *Objects on bends* generators out of a merge.

## 0.6.1

### New

- **Favourites in My folders.** Keep shortcuts to the folders and items you use most in **My folders** in the Content Browser.
  - A shortcut can lead to any folder of the work drive (`P:\`), a folder or group of the library, a built-in group or category, the project's template libraries, or **Models with a surface**.
  - Besides models and presets, generators, prefabs, forest presets, road types, surface biomes and terrain modifiers can now be kept in your folders too.
  - To keep a folder, right-click it and choose **Add to My folders**, or open it and click the new **star** next to **Up**. The star turns gold when the folder is already in My folders.
  - To keep an item, right-click it and choose **Add to folder**, or use **Add to folder** in its details.
  - You can also drag folders and items onto **My folders** or onto one of your folders. Shortcuts can lie at the top of My folders or in any folder in it.
  - Shortcuts to folders show in the tree with an arrow, and in the grid as folders with an arrow in the corner. Click one to go to the folder it leads to.
  - **Remove from this folder** takes away only the shortcut. The folder or item it leads to stays.
  - When you rename a library folder, its shortcuts follow it. When you delete a folder or an item, its shortcuts go with it.
- **Show or hide proxy models.** The new **proxy** button next to the search in the Content Browser hides models in folders named `proxy` (in any case), and those folders. They hold small parts that buildings and vehicles place on themselves, such as doors and lights. A `proxy` folder you open yourself always shows what is in it.

### Fixed

- **Objects lying almost on the ground no longer flicker with it.** Quays, concrete slabs, rails and other flat objects a few millimetres above the ground showed patches of the ground through them in the 3D view, and the patches jumped as the camera moved. This happened far from the middle of the map, even close to the camera and on the highest graphics settings. The 3D view now keeps positions exact everywhere on the map.

### Good to know

- **Dragging between your folders now moves.** A model, preset or shortcut dragged from one of your folders to another moves there. Before, it was copied. Hold **Ctrl** while dropping to keep it in both folders.
- Shortcuts are saved with your library (`library.json`), so they are the same in every project. Version 0.6.0 still opens this library, but if it saves the library, the shortcuts are lost.
- The **proxy** choice is saved in your editor settings (`settings.json`). Proxy models are shown until you hide them.
- Projects from 0.6.0 open in 0.6.1, and projects saved in 0.6.1 open in 0.6.0. The project format did not change.

## 0.6.0

### New

- **Forest tab (key 5): paint forests with a brush.**
  - Pick a forest preset and paint where the trees should grow. Each tree is chosen by the weights of the preset and gets the sizes of its species, as the forest generator plants them. Choosing a forest sets **Density** and **Spacing** from its trees per hectare.
  - The brush has the forest generator's own options, in the same panel the generator uses: size of the trees, clearings, max slope, margin from the edges of the map, seed, **Ground under the trees**, **More presets** (undergrowth), **Forest edge** (band width and density, jagged edge, blend inward, patches, edge presets with their share) and **Keep free of trees** (surfaces, roads, buildings).
  - Strokes painted one after another are one forest: the edge follows the outline of all of them, also when you paint strokes side by side, so there are no seams inside the forest. The edge is shaped as you paint, so the forest keeps the shape you see, and only trees near the brush change.
  - Trees already standing count towards the density, so painting over a forest does not plant it twice.
  - **Ctrl** with the forest brush takes away trees and bushes only, never buildings.
  - **On the map** lists the forest generators of the map, with the same menu as in the Outliner. **Forest presets** shows the forest presets as tiles with pictures: drag one onto a shape to grow a forest generator there, double-click it to edit it, click it to paint with it. Both sections fold away.
  - Clicking a forest preset in the Content Browser, or **Paint with the brush** in its details, opens the Forest tab with it.
- **Snap to objects.**
  - The new **Snap** button next to **Ground** and **Surface** in the toolbar (key **K**) pulls a moved or placed object against the objects next to it, by the outline of their models.
  - Its value chooses how (or press **Shift+K**): **Corners** brings a corner onto a corner or a side of the next object, so walls and fences meet end to end. **Faces** turns the object (up to 45°) so its side lies flat against the side of the next one, wall against wall, and lets it slide along; the side it lies against shows in red.
  - Works when dragging objects over the ground and for the ghost and the click of **Place one**. Trees, bushes, road pieces and decals are not snapped to.
- **Turn an object before placing it.** In **Place one** mode, hold **Shift** and move the mouse: the ghost stays put and turns (**Shift+Alt** slowly, **Shift+Ctrl** by the angle step). Click to place it there with that turn; **Esc** gives back the turn it had. **Random rotation** turns off by itself, and the next objects, presets and prefabs get the same turn. The new **Rotation** field shows the turn and lets you type one.
- **Place precisely.** Hold **Alt** in **Place one** mode and the ghost follows the mouse five times slower; a click places it where the ghost is.
- **Max slope** for the object brush of the Place tab.

### Fixed

- **The ghost of Place one shows exactly what the click places.** Before, a random turn, size or model of the ghost could differ from the placed object.
- **Object presets land on roofs and floors** with **Place on top of objects**, as single models already did.

### Good to know

- Projects from 0.5.3 and earlier open in 0.6.0, and projects saved in 0.6.0 open in 0.5.3. The project format did not change: painted forests are ordinary objects (and a mask modifier for the ground under the trees).
- **The tab keys follow the toolbar:** 1 Select, 2 Sculpt, 3 Paint, 4 Place, **5 Forest**, **6 Roads**, **7 Shapes**, **8 Key points**, **9 Satellite**, **0 Mission**. Roads, Shapes, Key points, Satellite and Mission each moved one key on.
- **New keys:** **K** turns Snap on and off, **Shift+K** switches between Corners and Faces. If you gave any of these keys to something else, check **Keyboard shortcuts** (F1).
- The **Place** tab now has a cube icon; the tree is the Forest tab. With ten tabs, their names show under the icons only when the window is wider than 1700 points.
- **Snap** and its mode are saved in your editor settings (`settings.json`). The settings of the Forest tab are kept until you close the editor.

## 0.5.3

### New

- **3D view distance for shapes, road lines and terrain modifier markers.**
  - A new **3D view distance** slider in **View** (under Shapes) and in the **Shapes** tool sets how far from the camera the 3D view draws shapes, road lines and the circles of terrain modifiers.
  - Selected ones always show. At the largest value everything is drawn, as before.
- **Hide road terrain markers.** **View > Road terrain markers** turns off the circles at the terrain modifiers of roads. **Shift+H** hides them too, together with shapes and road lines.
- **Land cells per tile in File > Project settings > Tile surfaces.**
  - Sets how much ground one satellite and mask tile covers. Bigger tiles mean fewer files and fewer terrain materials.
  - **Auto** picks tiles about as big as those of the vanilla maps. The tooltip of each choice shows how many tiles you get and how big they are.
- **Mission editor (experimental): new look and faster browsing.**
  - The Mission editor tabs now use the same cards, buttons and search boxes as the rest of the editor.
  - Loot types show a picture of their item, also for weapons, attachments and magazines (`CfgWeapons` and `CfgMagazines`).
  - The type, event and file lists have a search box, and JSON files (such as `cfggameplay.json`) have one too, so you can find a setting in a large file.

### Fixed

- **Big painted maps export again.** Maps with a lot of surface painting no longer stop with "Too many terrain materials". Materials are now shared per tile, so the map stays under the game's limit of 65534 terrain materials.
- **Imported maps with a fine land grid build again.** A map imported from Terrain Builder or a WRP with a small land cell (for example 4096 × 5 m with a 20 m land grid) used to get 65536 texture tiles and failed to build. Such maps now get bigger tiles automatically, and the import reads the tile grid of the map from its files.
- **Tiles over the limit list in a column.** The list after **Check tiles** is now easy to read and no longer runs off the side.
- **Project settings keeps its width.** The window no longer grows to the whole screen after **Check tiles**.

### Good to know

- **Imported maps with a fine land grid: run Check tiles again.** The tile grid of these maps changes, so open **File > Project settings**, press **Check tiles** and then build.
- Projects from 0.5.2 and earlier open in 0.5.3. Projects saved in 0.5.3 open in 0.5.2 and older too. A project with a non-Auto **Land cells per tile** falls back to the old tile grid there.
- The new **3D view distance** is saved in your editor settings (`settings.json`).

## 0.5.2

### New

- **Thumbnail cache controls in Settings > General.**
  - Added **Clear thumbnail cache** to delete cached object thumbnails from disk and memory so updated models on `P:` immediately render fresh previews in the Content Browser.
  - Added **Regenerate thumbnails on startup** to automatically clear the on-disk thumbnail cache each time the editor starts.

### Good to know

- Projects from 0.5.1 and earlier open in 0.5.2, and projects saved in 0.5.2 open in 0.5.1, 0.5.0, and 0.4.4 as well.
- The new **Regenerate thumbnails on startup** option is saved in your editor settings (`settings.json`) and is off by default.

## 0.5.1

### Fixed

- **Clearer AddonBuilder logs and tool-path handling during Build.**
  - Passed `-toolsDirectory` to `AddonBuilder.exe` so it always uses `Binarize.exe`, `CfgConvert.exe`, and `FileBank.exe` from the DayZ Tools folder set in **Settings > Paths** instead of falling back to Steam/registry detection.
  - Passed `-binarizeFullLogs` to `AddonBuilder.exe` so binarization errors are no longer silenced by `-noLogs` and can be diagnosed directly from the build logs.

### Good to know

- Projects from 0.5.0 and earlier open in 0.5.1, and projects saved in 0.5.1 open in 0.5.0 and 0.4.4 as well.

## 0.5.0

### New

- **Six new built-in landscape and line generators.**
  - **Orchard, Vineyard, and Tree alley**: fills polygons with regular rows of fruit trees or vines (with jitter, missing slots, and ground surface) and adds a linear **Tree alley** generator with **Both**, **Left**, or **Right** side placement and optional stagger.
  - **Wetland and marsh**: uses terrain wetness and hollows to paint mud or peat and scatter reeds, willows, and fallen logs.
  - **Roadblock and checkpoint**: snaps and aligns to roads, lines, or map points in **Military**, **Civilian**, or **Mixed** styles, placing barriers, wrecks, sandbags, hedgehogs, barbed wire, and an optional guard shed.
  - **Grid areas (*Cemetery*, *Parking lot*, *Container yard*)**: fills polygons with rows, aisles, and optional aisle props, with position/rotation jitter, 180° flips, missing share, and noise-clustered gaps so layouts look natural.
  - **Trenches**: carves a zigzag trench modifier along a line, paints dirt/soil on the mask, and places parapet sandbags, timbers/crates, and barbed wire in front.
  - **Tourist trail**: follows a polyline or road using road-style smooth Bezier curves and side offset, paints a ragged footpath on the mask, clears trees and bushes from the corridor (restorable on re-run or delete), and places colored trail marker poles, a start map board, and resting benches.
- **Built-in presets and prefabs in the Content Browser.**
  - **Built-in Object Presets** (`Built-in > Presets`): ready-to-use wall and fence sets across Chernarus, Livonia, and Sakhal (with low weights on damaged/hole pieces), plus rocks and boulders, civilian and military wrecks, debris/pallets, hay bales, street lamps, signs, poles, and shoreline bushes.
  - **Built-in Prefabs** (`Built-in > Prefabs`): *Bus stop*, *Forest camp*, *Hunting post*, *Road checkpoint*, *Military outpost*, and *Transformer station*.
  - **Surface Painting biome presets**: five ready-made biome rule sets (*Chernarus / Central Europe*, *Livonia / Summer*, *Sakhal / Winter & Volcanic*, *Desert / Steppe*, and *Alpine*) that automatically match your project's layers and offer to add missing vanilla layers.
  - **New forest presets**: *Orchard*, *Summer orchard*, *Windthrow / Clear-cut*, *Tundra / Mountain pine*, *Winter tundra*, and *Dead / Burned forest*.
- **New terrain stamps and terrain shapes.**
  - **Six new terrain stamps**: *Plateau / Mesa*, *Bomb crater field*, *Trench*, *Cliff*, *Levee / Dyke*, and *Pond basin*.
  - **Four new terrain shapes** in the **Terrain** generator: *Volcanic island* (caldera), *Fjords*, *Sand desert* (erg), and *Karst* (sinkholes).
- **Experimental terrain resolution resizing.**
  - Added **Terrain resolution (experimental)** at the bottom of the **Sculpt** tab (available when **Edit > Settings > General > Show experimental features** is enabled) to resample the heightmap grid (`512`, `1024`, `2048`, or `4096`) with bicubic or linear interpolation while keeping the exact map size in metres, remapping terrain holes, and re-applying all terrain modifiers.

### Good to know

- Projects from 0.4.4 and earlier open in 0.5.0.
- Projects saved in 0.5.0 also open in 0.4.4: the new generators and new terrain shapes are saved in `extra_generators` so older versions skip them cleanly instead of failing to load.
- Resizing the terrain grid clears undo history — make a backup of your project first.

## 0.4.4

### New

- **Live Map config preview in the 3D and 2D views.**
  - Every visual group in the viewport now lets you choose between **Editor settings** and **Map config (CfgWorlds)** — either all at once from the **Preview source** switch in **Camera** or the top bar of **File > Map config**, or individually per group, with direct **Edit in Map config...** links and live readouts of active values and loaded work-drive textures.
  - **Terrain look (Map config)**: previews `fullDetailDist`, `noDetailDist`, `heightBlendingMode`, `bicubicMode`, middle-distance detail (`midDetailTexture`), global terrain normal maps (`terrainNormalTexture`, `satelliteNormalBlendStart`, `satelliteNormalBlendEnd`, `terrainNormalPower`), and **Outside terrain** (`OutsideTerrain`, including `enableTerrainSynth`, satellite, texture, and relief, also toggleable under **Show**).
  - **Sea and waves (Map config)**: respects `hasOcean`, uses `MaxWave`, `waveAmplitude`, `waveFrequency`, `waveOctaves`, and `wavePersistence` in the ocean shader, and parses DayZ `.emat` ocean materials (`oceanMaterial`, `oceanNiceMaterial`, and `oceanStormMaterial`, switching automatically by overcast). The tide slider and tide cycle now always use the map's `MaxTide`.
  - **Lighting, atmosphere, and sky (Map config)**: **Lighting** adds a **Map config** button that sets the sun from `startTime`, `startDate` (using the base world's own start date when unset), and `latitude`, plus an **Atmosphere and sky** source applying `hazeDistCoef`, `hazeFogCoef`, height-based volumetric fog (`volFogOffset`), night stars (`starsIntensity`), `atmosphereTexture`, and `envTexture` reflections.
  - **Main menu scenes (`cfgCharacterScenes`)**: clicking **Look from here** now also applies the scene's date/time, overcast, and fog to the 3D view alongside camera position and FOV.
  - **Top view and navigation**: projects now open centered on `centerPosition`, and **Top view** adds **Map config grid (Zoom 1–3)** (switching automatically between the map's `grid_steps` as you zoom) and **Go to map centre**.
- **Clearer graphics and camera controls.**
  - Renamed the object LOD slider to **Object full detail distance** so it is distinct from terrain `fullDetailDist`.
  - **Settings > Graphics** now shows a clear notice with a quick **Use Editor slider** button whenever **Surface texture range** is currently overridden by **Map config**.

### Good to know

- Projects from 0.4.3 and earlier open in 0.4.4, and projects saved in 0.4.4 open in 0.4.3 as well.
- The new preview source choices (`Editor` by default, so existing views look unchanged until you switch to `Map config`) are saved in your editor settings (`settings.json`).

## 0.4.3

### New

- **Tile surface limit controls in Project settings.**
  - Changing **Surfaces per tile** no longer alters your mask automatically; instead, the editor
    prompts you to run **Check tiles**.
  - **Highlight excess pixels**: checking tiles can now mark the exact over-limit pixels directly in
    the 2D and 3D views alongside the tile outlines, making stray pixels easy to find.
  - **Configurable Fix options**: choose how excess pixels are replaced (**Nearest kept surface**,
    **Most used surface on the tile**, or a specific **Layer**), set per-surface priority
    (**Auto**, **Protect**, or **Remove first**) globally or per tile, and fix either **All tiles
    over the limit** or only the selected tile.
- **3D view distance for mission points and faster 2D/3D mission view.**
  - Added a **3D view distance** slider (`50 m – 15000 m`, default `800 m`, saved in settings) in
    **Mission > Show on the map** to control how far from the camera mission markers and event-group
    model previews are drawn in the 3D view.
  - Distant points beyond the chosen distance are skipped before sampling terrain or projecting
    rings, and the 2D view now culls off-screen markers and draws zone rings directly, keeping large
    missions with hundreds of points smooth.
- **Unified editor UI across windows and left-panel tool tabs.**
  - **Project settings**, **Settings**, and **Keyboard shortcuts**: redesigned with native sections,
    dark cards, segmented controls, and `PopupWindow` chrome (pop-out, minimize, maximize).
    **Shortcuts** is now also accessible as a tab inside **Settings**, with live search, a custom
    shortcut counter, a conflict banner, keycap buttons, per-row reset, and segmented brush
    modifiers.
  - **Mission editor & Mission panel**: switched **Mission editor** from two top rows of tabs to a
    grouped left navigation sidebar (like **Settings**), added an **Overview** dashboard with 8
    clickable metric cards and a file inventory table, and unified the **Mission** side panel with
    aligned map visibility toggles, colored tool icons, and a **Selected** inspector.
  - **Select, Sculpt, Paint, Place, Roads, and Shapes tabs**: unified status cards, segmented icon
    and glyph switches, `ValueField` sliders (including `Angle step`, `Scale`, `Copied height`,
    `Diameter`, and `Deck at m`), full-width dropdowns, responsive **Surface layers** and **Terrain
    stamps** tile grids (with search and bounded scrolling for **Your stamps**), and consistent
    icon buttons across **Surfaces in the game**, **Surfaces from the satellite**, **Surface under
    objects**, **Selected shape**, and **Piece by piece** roads.

### Fixed

- **Exported terrain layer masks and satellite tiles match Terrain Builder.**
  - Fixed exported `M_*_lca.paa` / `S_*_lco.paa` tiles to include proper PAA `CXAM` and `GALF`
    metadata and mipmaps, keep full satellite brightness, follow Terrain Builder's 5/6-surface slot
    order, and spread blue/alpha mask channels smoothly across surface edges so terrain transitions
    in the game match the editor.
  - Matched relief-based surface blending in the editor viewport to how the game reads `_nopx`
    height data.
- **Sculpt slider clipping and window auto-resize loops.**
  - Fixed right-edge clipping of brush slider values (`Radius`, `Strength`, `Falloff`, `Edge noise`)
    in the **Sculpt** tab caused by an oversized **Terrain stamps** grid.
  - Fixed vertical auto-growth in **Mission editor > Files** and horizontal auto-growth in
    **Settings**, plus consistent left text alignment on full-width menu buttons.

### Good to know

- Projects from 0.4.2 and earlier open in 0.4.3, and projects saved in 0.4.3 open in 0.4.2 as well.
  The new **3D view distance** setting is stored in your editor settings (`settings.json`) and
  defaults to `800 m`.

## 0.4.2

### New

- **Outliner layer & modifier management upgrades.**
  - **Drag-and-drop reordering with real stacking order**: drag terrain, mask, and satellite
    modifiers, object layers, routes, and generators up or down in the Outliner. Reordering
    modifiers immediately changes how they stack on top of each other (higher in the list draws on
    top) and supports Undo/Redo.
  - **Inline renaming**: double-click or right-click (**Rename**) any terrain, mask, or satellite
    modifier, generator, or route in the Outliner to give it a custom name. Renamed items are saved
    in the project and shared in Team Work.
  - **Convert mask & satellite modifiers to editable brush**: right-click a generated modifier
    (such as surface under objects, baked objects, or painted water) or click **Convert to brush**
    in its details panel to bake it into a hand-editable brush layer, with a clear confirmation
    warning that its generator settings will no longer be editable afterward.
  - **Cleaner Outliner rows**: quick eye visibility toggles, type badges, and consistent hover and
    selection styling across all Outliner sections.
- **3D `<dispatch>` proxy editor in Loot points (`mapgroupproto.xml`).**
  - Edit `<dispatch>` groups (`DE chance`) and `<proxy>` items (car wheels, doors, hoods, trunks,
    etc.) directly inside the 3D Loot points window, with live 3D GPU preview of each proxy model
    resolved from `CfgVehicles` (toggleable via **Dispatch** in the toolbar).
  - **3D Move & Rotate gizmos**: click a proxy in 3D or in the list to move it along **X / Y / Z**
    or switch to **Rotate** (`R` or toolbar button) to turn it with **Pitch / Yaw / Roll** rings
    (with **Shift** 5° angle snapping and live degree readout).
  - **Alt precision mode**: hold **Alt** while dragging any gizmo handle (move, rotate, range, or
    height) to slow movement 5× for fine placement, matching the main 3D map viewport.
- **Minimize, Maximize, and Pop-out buttons on popup windows.**
  - Floating editor windows (**Loot points**, **Mission editor**, **Map config**, **Project
    settings**, **Map check**, **Road catalog**, **Material**, **Surface**, **Team work**, **Merge**,
    and **Keyboard shortcuts**) now have **Pop-out** (detach into an independent OS window for
    multi-monitor setups), **Minimize** (collapse to title bar), and **Maximize / Restore** buttons
    right next to Close (`X`), plus double-click on the title bar to maximize or restore.

### Fixed

- **Team Work visual diff legend placement.** Moved the Team Work change-summary pill to the
  top-center of the 3D viewport so it no longer hides behind the bottom-left minimap.

### Good to know

- Projects from 0.4.1 and earlier open in 0.4.2, and projects saved in 0.4.2 open in 0.4.1 as well.
  Custom modifier names and converted brush layers are stored in the standard project fields and
  sync across Team Work.

## 0.4.1

### New

- **Realistic water painting in Satellite (`Water`).** Paint depth-graded ocean, river, and pond
  water directly into the satellite image as a modifier (with Undo, Outliner visibility, blending,
  export, and Team Work support):
  - **Ocean / sea**: paints below sea level with shallow-to-deep color transitions, subtle wind
    ripples, and optional **Shoreline foam**.
  - **Rivers and ponds**: rasterizes placed water models with real depth-to-bed shading and ripples.
  - **Terrain & above-water awareness**: clips underground water geometry (**Only what is above the
    ground**) and leaves piers, bridges, rocks, boats, and buildings standing above the water
    untouched (**Leave out objects above water**).
  - Choose between **Natural**, **Coastal**, and **Murky** styles plus a **Blending** slider.
- **2D player map export upgrades (`File > Export > 2D player map (PNG)...`).**
  - **Full map resolution**: choose **Full map** (native satellite width or 1 px/m) and presets up
    to `20480 px` (supported up to `32768 px`).
  - **Place name font and size**: pick any common Windows font, the built-in pixel font, or browse
    for a custom `.ttf` / `.otf` / `.ttc` font file (with full Unicode/Polish character support),
    and choose **Small**, **Medium**, or **Large** label size.
  - **Separate buildings and vegetation**: **Building footprints** now draws only buildings, while
    the new **Trees and bushes** option draws all placed trees and bushes as forest canopy on the
    map (so tree lines, groves, and forests on non-forest mask layers appear on topographic maps).
  - **With satellite modifiers**: in Satellite style, toggle whether baked satellite modifiers are
    included — turn off **Building footprints** to keep only what is baked into the satellite.
- **Unified UI in Export, Key points, and Satellite Bake objects.**
  - **Export files** window now uses the editor's native sections, aligned rows, value fields,
    segmented controls, and accent footer bar.
  - **Key points** tab now shows a count in the list header, full-height scrollable list with type
    labels and double-click camera jump, and a dedicated **Selected key point** section with
    `ValueField` controls, `Position` vector row, and **Go to** / **Delete** buttons.
  - **Bake objects** in Satellite is organized into collapsible **What to bake**, **Left out when
    baking the whole map** (with compact removable chips), and **Appearance** subsections, plus a
    primary **Bake** button.

### Fixed

- **Vector row alignment (`Position`, `Rotation`, etc.).** Fixed a 3 px left shift in `vector_row`
  so X/Y/Z coordinate fields line up cleanly with the value column of surrounding rows.
- **Tree and bush detection for bare model names.** Vegetation models stored by filename only (such
  as `t_betulapendula_2f.p3d` or `b_corylusavellana_2s.p3d`) are now consistently recognized as
  plants across the 2D map exporter and editor.

### Good to know

- Projects from 0.4.0 and earlier open in 0.4.1, and projects saved in 0.4.1 open in 0.4.0 as well;
  painted satellite water is stored as a standard satellite modifier.

## 0.4.0

### New

- **3D loot point editor for `mapgroupproto.xml`.** Right-click any building in the Content Browser
  and choose **Loot points...** to inspect and edit its loot containers and spawn points in a
  dedicated 3D GPU preview window (requires a mission folder):
  - **Fly camera** with the same controls as the main 3D view (`RMB + WASD/QE`, wheel to zoom,
    `MMB` to pan) plus quick camera presets (**Iso**, **Top**, **Front**, **Side**, **Inside**).
  - **Visual proxies** (furniture, tables, shelves) are shown inside the building and can be
    toggled on/off, along with a horizontal **Cut roof** slice slider to see inside rooms and floors.
  - **Interactive 3D gizmo** for the selected loot point: move along **X / Y / Z** axes, resize
    **range** by dragging the horizontal ring, and adjust **height** clearance by dragging the top
    **H** handle.
  - **Click 3D to add** places a new loot point directly onto the building floor, shelf, or table
    surface under the cursor.
  - Edit prototype class, max loot, dynamic event loot (`deloot`), usage/value flags, containers,
    categories, tags, and individual point settings, then save directly to `mapgroupproto.xml`.
- **Place on top of objects and Drop onto surface.**
  - **Place on top of objects** snaps newly placed objects onto roofs, floors, tables, and other
    objects instead of only the terrain. Works in **Place one** mode and when dragging assets from
    the Content Browser. Toggle it from the new **Surface** button next to **Ground** in the
    toolbar, the Place panel, or its shortcut (`Shift+End`).
  - **Drop onto surface** (`Edit > Drop onto surface`, default `End`) drops already selected
    objects onto the highest object surface or terrain underneath.
- **3D ghost preview when placing or dragging objects.** Hovering in **Place one** mode or dragging
  models, presets, or prefabs from the Content Browser onto the map now shows a live translucent 3D
  preview of the object (respecting surface snapping, rotation, and scale) instead of a flat
  circle.
- **Hide and isolate objects.** Temporarily hide selected objects (`Ctrl+H`), isolate the current
  selection (`/`), or show all hidden objects again (`Alt+H`).
- **DayZ Editor (`.dze`) and Object Spawner JSON (`cfggameplay.json`) import and export.** Import
  and export object layouts directly in DayZ Editor `.dze` format and vanilla Object Spawner JSON
  from `File > Import` and `File > Export`.
- **2D player map PNG export.** Export a clean top-down 2D map image with hillshade, elevation
  contours, roads, railways, buildings, DayZ coordinate grid, and key point labels.
- **DayZ slope thresholds and object density heatmap.**
  - The slope overlay highlights exact DayZ walkability and climb thresholds.
  - New **Object density** shading mode visualizes crowded areas on the map, paired with a dense
    area warning in **Map Check**.
- **Expanded `CfgWorlds` settings (`File > Map config...`).** Configure sea waves, atmosphere,
  sound map, and navmesh settings directly in the GUI, written to `config.cpp` on export.
- **Config-driven clutter (grass) draw distance.** In `3D View > Camera`, switch grass draw
  distance between the editor setting and your map's `Map config` (`CfgWorlds`) value.
- **Team Work visual diff overlay.** Preview incoming Team Work patches directly on the 2D and 3D
  map (added, moved, and removed objects highlighted in color) before applying them.
- **Manage recent projects.** Remove individual entries (`×`) or clear the whole recent projects
  list from `File > Recent projects` and from the welcome screen.

### Fixed

- **Content Browser deselection.** Clicking an already-selected item in the Content Browser again
  (or clearing the selection) deselects it and clears the active object in the Place tool, leaving a
  normal cursor with no ghost preview or brush circle.
- **Welcome screen recent projects** are centered neatly under the action buttons.
- **Loot point coordinates** match DayZ Central Economy's 90-degree building frame when mapping
  `mapgroupproto.xml` points to P3D model space.
- **Loot point editor window** keeps a stable height and resizes cleanly in both axes without
  drifting or clipping.

### Good to know

- Projects from 0.3.0 and earlier open in 0.4.0. A project saved in 0.4.0 also opens in 0.3.0; any
  new `CfgWorlds` settings default gracefully on older versions.
- All new `Map config` fields and `mapgroupproto.xml` edits are saved, diffed, and merged in Team
  Work.
- The **Drop onto surface** (`End`) shortcut drops currently selected objects; **Place on top of
  objects** (`Shift+End`) toggles snapping for newly placed and dragged objects.

## 0.3.0

### New

- **Maps of real places.** `File > New project from a real place` (or **Real place** in the New
  project window) makes a map of a real square of the Earth, of one of the DayZ map sizes. Find the
  place by name or by its latitude and longitude and choose it on a satellite picture. The editor
  downloads:
  - the **satellite picture**: Esri World Imagery or Sentinel-2 cloudless for the whole world,
    the open orthophotos of Poland (Geoportal), Czechia (ČÚZK), Austria (basemap.at) and the USA
    (USGS), or your own tile server. The window shows the licence of each source;
  - the **heights** (AWS Terrain Tiles);
  - the **OpenStreetMap shapes**: roads, railways, rivers and streams, lakes, forests (leafy and
    conifer apart), fields, meadows, scrub, built-up land, sand, rock and buildings, each kind in
    a shape layer of its own, with clearings as holes of the forests.

  Then it can paint the **surface mask** from the picture and from the shapes, place the game's
  **buildings** in the outlines of the real ones, build the **roads** from the game's road pieces,
  and add **forest, field, river and stream generators**, run one after another when the map
  opens. The map's latitude and longitude are set to the place. No account or API key is needed.
  See [docs/real-places.md](docs/real-places.md).
- **Surfaces from the satellite has two new ways**, and is now in the **Paint** tab:
  - **Natural colours** tells forest, grass, fields, soil, rock and roads apart in a real photo;
  - **Picked colours** is your own list of colours, each with its surface: four colours make a
    mask of four surfaces. **Find colours** finds them, a click on the preview adds one.
- **Decals can be baked into the satellite** (**Decals too** in Bake objects): road damage,
  manholes, crossings and the marks under wrecks, with their see-through parts.
- **Merge brush modifiers.** Right click a modifier of a brush in the outliner: **Merge down**, or
  **Merge all brush modifiers**. The image and the mask stay as they were. In team work only your
  own are merged.
- **Rows of walls and fences from a preset.** **Copies of** takes the copies from an object preset,
  each a model drawn by its weights, so a broken fence comes now and then.
- **Fields of models and presets look alike everywhere**, as in Unreal: a picture (larger under the
  pointer) that takes what is dragged from the Content Browser, a list with a search and pictures,
  and buttons to take the one selected in the Content Browser, show it there, or clear the field.
  Lists of surfaces show the texture of each.
- **Surface under objects: only what is above the ground.** With the outline of the model, a rock
  sunk half into the ground paints only round what shows of it.
- **Shapes can have holes**, which the mask and the generators leave out.
- **The guide has a page for each part** of the editor, see [docs/guide.md](docs/guide.md).

### Fixed

- **The editor's own icon** shows on the taskbar and in Alt+Tab, not the default one.
- **Gates and wickets** take only the gap they fill in a fence, not the whole swing of their leaf.
- **Surface under objects** follows objects that are tilted or turned over, instead of an outline
  mirrored and set aside.
- **A forest generator** leaves out shapes whose outline crosses itself instead of planting nothing.
- **Errors of the road tools** are shown in the language of the interface, not in Polish.
- **Changing the work drive** in the settings reads models, thumbnails, the list of models and road
  pieces from the new one at once, without a restart.
- **Rows in lists of presets** take the whole width of the list.

### Good to know

- Projects of 0.2.9.1 and earlier open in 0.3.0. A project saved in 0.3.0 opens in 0.2.9.1 too,
  without what is new: holes of shapes and the place a map of a real place was made from.
- Esri's satellite pictures may not be published in a map: use them to trace and for tests.
- Roads built from OpenStreetMap get no crossroad pieces where they cross: fix those with the
  Roads tab. A road that cannot be fitted stays a shape, and the Output Log says how many.
- Holes of shapes are not yet written to shape files for Terrain Builder, nor used by the
  satellite tools.

## 0.2.9.1

### New

- **Select the objects inside a shape.** Select one or more polygons in Shapes and click **Select
  objects inside** in Details (or in the right-click menu of the map). The objects inside are
  selected and the Select tool opens, ready to move or delete them. Hold Shift to add them to what
  is already selected.
- **Shift+Alt with a drag adds to the selection** with a box or a lasso. Shift alone still turns the
  selection while something is selected, so it could not add before.
- **Models that stand on the ground say so.** Walls, fences, rail tracks, sidewalks, timber piles
  and about 200 other vanilla models have `placement = slopelandcontact`: the game puts them on the
  ground and does not use their elevation, so they cannot be raised. Details now shows
  **Stands on the ground** for them. Where BI made a copy that can be raised (`_nolc`, for example
  `Sidewalk3_Border_nolc`), a button puts that copy in place of the selected objects, right where
  they were shown.

### Fixed

- **Ctrl with a box or a lasso takes objects out of the selection**, the same as Ctrl with a click.
  Before, it added them. The box turns red while it takes objects out.
- **Place: the scale range works with object presets.** A preset places its models with its own
  scale range, and the panel showed the range of the tool instead, which was not used. While a
  preset is chosen, **Rotation and size** now shows and changes the preset's settings. Without a
  preset, each placed object gets a random size in the range, as before.

### Good to know

- Projects open in this version and in 0.2.9 alike; the project format did not change.
- Swapping a model for its `_nolc` copy is one undo step (Ctrl+Z).

## 0.2.9

### New

- **A new look.** Darker panels on a darker ground, one blue for what is active, the Segoe UI
  font of Windows, and a thin yellow frame round the view.
- **Every panel is a tab.** Drag a tab by its title onto another panel to put them together, onto
  the edge of a panel to split it, or out of the window to let it float. Right click a tab to close
  or float it. **View > Window layout** opens closed panels again and has **Default layout**. Your
  layout is kept for the next start.
- **The editor draws its own title bar**, with the menus, the name of the project (a yellow dot
  while it has unsaved changes) and the buttons of the window. Drag it to move the window, double
  click it to fill the screen; the edges of the window resize it.
  `Edit > Settings > Display > Own title bar` brings back the usual Windows title bar.
- **A new toolbar:** the modes as icons over their names, the gizmo, the views as 3D / 2D / 3D | 2D,
  and **Build** (with its key) and **Play** at the right.
- **Snap to the grid.** A new switch in the toolbar: while it is on, moving along an arrow of the
  gizmo or over the ground goes by whole steps of the grid (1 m at first; the step can be changed
  next to the switch). Without it, Ctrl does the same while held, as before. The angle step and
  **Ground** (objects stick to the ground) sit next to it.
- **Tidier panels:**
  - Numbers are dark fields that fill with blue up to their value: drag across a field to change
    it, or click it to type a value.
  - Names sit in one column and values in the next; every other row is a shade lighter.
    Switches are in the column of values.
  - The tools of Sculpt, Shapes, Roads and Key points are tiles with their picture over their name.
  - The line telling what a tool does is one quiet line; the whole text shows under the pointer
    (or in full with *Show key help* on).
- **Outliner:** rows as wide as the panel with an icon in the colour of their kind (roads,
  generators, layers, models...), the number of objects at the right, and icons to show and edit
  layers. The team filter sits in the bar over it.
- **Details:** the model with its folder at the top, then **Transform** with Location, Rotation and
  Scale as X, Y and Z fields in the colours of the axes, then **Placement** (layer, ground).
- **Paint:** the brush shows the colour, name and number of the layer it paints, with the
  eyedropper beside it. Shape, Spray and where the strokes go are rows of their own.
- **Content Browser:** quieter blue-grey folders, names cut to the width of their tile, the tile
  size next to the search, and the bar over it all on one line.
- The status bar tells when the project was last saved.

### Fixed

- **The mask colour of a surface layer can be changed again.** The colour button in the menu of a
  layer closed the menu as soon as you clicked the picker. The picker is now in a submenu of its
  own, and the colour square at the top of the Paint panel opens it too.
- **A changed mask colour can be undone** with Ctrl+Z.
- A warning shows when two surface layers have the same colour, which the mask of the map cannot
  tell apart.
- "1 objects selected" reads "1 object selected", and values that round to zero no longer show a
  minus ("-0.0", "-0.000").
- A long message keeps to one line of the status bar; all of it shows under the pointer.
- The README and the guide show the new look, with a new picture of the forest generator.

### Good to know

- Projects are saved as before: projects of 0.2.9 open in 0.2.8 and the other way round.
- The window layout of older versions is read once: panels you had on another side start there.
  An older version still opens with its own layout, ignoring the tabs.
- In full screen (F11) the panels still slide in from the edges as before; tabs floated out of the
  window are not shown there.

## 0.2.8

### New

- **Team work is no longer experimental.** The **Team** menu is always there; you no longer need
  *Show experimental features*. Only the mission editor stays experimental.
- **Team work warns you about the work of others.** Deleting a modifier, road or generator that
  someone else made first asks whether to delete it anyway, and names who made it. Changing their
  things (moving their road, running their generator again, editing objects on a layer of theirs
  that you unlocked) shows a message once, with a reminder that Ctrl+Z undoes it.
- **Rows of walls and fences:**
  - **Row direction** turns the way the row goes, and its arrows, by any angle from the long side
    of the first object: a slider, a typed value, or 0°, 90°, 180° and -90°. For models whose
    copies belong another way, such as posts or gates.
  - **Turn copies by 180° at random** and **Random turn ±°** turn the new copies about their own
    middle, so a row shows both sides of a wall or looks less straight. The outlines while
    dragging show these turns.
- **Wrecks and road decals:**
  - **Turn of the wrecks** turns every wreck by a chosen angle, for models that face the wrong way.
    The random turn of cars in a jam and on the verge can be set too.
  - **Most metres from the middle** limits how far decals lie from the middle of the road, and
    **Keep decals inside the road** (on by default) keeps wide decals nearer the middle so their
    edges stay on the road.

### Fixed

- **Camera below the terrain** moved from the Show menu to the Camera menu of the 3D view. It is
  still in the View menu and on the B key.
- Messages of the forest generator and the updater, and errors when reading files (Terrain
  Builder exports, SHP, GeoJSON, models, textures), were partly in Polish in the English
  interface. They are in English now.
- The README, the guide and the screenshots show the editor as it is now.

### Good to know

- Projects saved in 0.2.8 still open in 0.2.7.2. The older version leaves out the new settings
  of the wrecks generator.
- When you run a wrecks generator again, its decals are laid out differently than before: they
  now keep inside the road.

## 0.2.7.2

### New

- **Rows of walls and fences.** A new section of the Select panel and a fourth gizmo, **Copy in a
  row** (T), lay copies of the selection end to end along its long side:
  - Drag one of the red arrows at the ends of the selection. Outlines show each copy that fits up to
    the cursor. Pull aside to turn the row, or hold Ctrl to turn it by the angle step. When you let
    go, the copies are laid and the last one is selected, so you can go on from there.
  - The green ring turns the selection about the point where it joins the wall next to it. The
    selection first moves back to meet that wall, so it stays joined.
  - **Join to the neighbour** (J) moves the selection so its end meets the end of the object next
    to it.
  - The arrow buttons, or Ctrl+Shift+D and Ctrl+Shift+A, lay one copy ahead or behind.
  - **Gap** sets the space between copies and between joined neighbours. Negative values overlap
    them.
- **Copy direction** (Select panel): click it, then click another object, and the selection turns
  the way that object faces. Useful to line up a broken wall with the wall next to it.
- **Reset scale** (Select panel) sets the selected objects back to their own size.
- **Fence corners.** With *Join the pieces at corners* the fence generator has two more options:
  - **Close the corners of thick walls**: the pieces reach past each corner, so the outer edge
    closes. Where a wall has a pillar at one end, the pillar stands centred on the corner and the
    other wall ends inside it. The panel shows how thick the pieces are at their ends, and you can
    set the reach at corners by hand.
  - **Corner object**: a post or corner piece (for example `Wall_IndVar1_Pole`) stands on every
    corner, and the pieces stop at its sides.
  - The start and end point of a closed line, such as the outline of a polygon, now counts as a
    corner too.

### Good to know

- Projects saved in 0.2.7.2 still open in 0.2.7.1. The older version builds fences without the
  new corner options.

## 0.2.7.1

### New

- **Share your library.** Right-click generators, presets or prefabs in the library and choose
  **Export to a file** to save them as a `.dzwelib` file. Do the same on a folder, on one of the
  groups, or on the Library itself to export everything in it. **Import from a file** adds the
  contents of such a file as new items, next to what you already have, so nothing is overwritten.
  A generator takes the object presets it uses along with it. Models are not in the file, only
  their paths, so the other person needs the same models on their work drive.

### Fixed

- Fence generator: the model fields no longer push their buttons out of view in a narrow panel.
  The model box now sits under its label, across the full width, and still takes dragged models.
  The label line holds only **Use selected** and the clear button. The gate and wicket header
  shrinks to keep its buttons visible.

## 0.2.7

### New

- **Terrain stamps.** Lay craters, hills, ridges, quarries, embankments, valleys, volcanoes and dunes
  on the map from the Sculpt tab or the Content Browser. You can also make your own stamps from grey
  pictures, or keep a piece of your map as a stamp. Stamps shape the ground that roads, rivers, ponds
  and pads are laid on, and graded roads over a stamp follow it again when the stamp changes.
- Terrain modifiers can now be selected on the map with the Select tool.
- **Keep the terrain of a deleted modifier.** When you delete a terrain modifier, a road's levelling or a
  generator's terrain change, you can keep the shape it gave the ground. It is written into the sculpted
  terrain that is exported as ASC. One step to undo.
- **Set height brush** in the Sculpt tab. The sculpt, shape, road and place tools now have drawn icons.
- **Go to** a key point, a position or a map grid square. You can also move the camera to things
  from the outliner.
- **Gizmo placement.** Choose where the gizmo stands and what a selection turns about. The Select
  panel has icon buttons.
- **Placing brush** paints a whole zone with a density, and can skip spots that other objects already use.
- **Fences:** wickets and gate leaves turn up to 180°, and the fence closes round them. End objects can
  stand inside the line.
- **Satellite bake:** leave objects out by layer, model or path.
- The interface starts in your system language when it is available, otherwise in English.

### Fixed

- Map tiles always use the TerrainX shader, so the game no longer swaps in gravel for them.
- Mask edges keep their two surfaces when the mask is compressed.
- Roads, tracks, plants and model paths now follow the work drive you chose, not only `P:`.
- The wrecks generator no longer puts tyre marks among its road decals.
- The view can show surfaces the way the game does, and it can show hard mask pixels.

### Good to know

- **Projects stay compatible.** Projects from older versions open in 0.2.7.
- Projects saved with terrain stamps also open in 0.2.6 and older. Those versions simply leave the
  stamps out instead of refusing the project.
