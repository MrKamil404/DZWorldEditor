# Editor guide

This guide walks through the window of DZ World Editor, the views, the tabs and the menus. Each
tab has a page of its own:

* [Objects](objects.md): Select, Place and Forest, snapping objects to each other, rows of walls and fences
* [Terrain](terrain.md): Sculpt
* [Surfaces](surfaces.md): Paint, surfaces from the satellite, map surfaces
* [Roads](roads.md), and [making models for bridge, tunnel and track kits](model-kits.md)
* [Shapes and key points](shapes.md)
* [Satellite image](satellite.md)
* [Generators and the Content Browser](generators.md)
* [Maps of real places](real-places.md)
* [Server mission](mission-editor.md) and [team work](team-work.md)

![The editor with a town in the 3D view](screenshots/town.jpg)

## What you need

Windows 10 or 11 and a graphics card with Vulkan and up-to-date drivers. The editor draws with Vulkan
since 0.9.0; OpenGL alone is no longer enough. If the editor does not start, or closes when you open a
project, update the drivers of the graphics card first. Models, the sky of the game and building a map
need DayZ Tools and the `P:\` work drive.

The start window shows at its side whether they were found. With a project open, notices in the lower
right corner say what is missing:

* **DayZ Tools or DayZ were not found**: install them from Steam, or choose their folders in
  **Settings**.
* **The work drive is not mounted**: **Mount** mounts the folder set in DayZ Tools, and **Another
  folder...** one of your choice, which the editor remembers. Windows forgets the drive when it
  restarts. Mounting needs DayZ Tools.

A notice closes by itself once what it tells about is there, also when you mount the drive in DayZ Tools.

## The start window

The editor starts in a small window with your projects. It fills the screen once a project is open, and
**File > Close project** brings the start window back.

![The start window with the projects](screenshots/start.jpg)

* **Projects**: the pinned and recent projects first, then the others found in your folders of projects.
  Each has a picture of its map; rest the pointer on it to see the 3D view from the last save. Click a
  project to open it. Its menu (three dots or the right button) pins it, opens its folder, lists its
  **Backups** and takes it off the recent ones; it never deletes files. A backup opens as a project of
  its own.
* **New project**: flat ground, a real place, a map of the game, an import or the full copy of a team.
* **What's new**: the changes of this version, the guides and a link to report a problem.

New projects go to `Documents\DZ World Editor`. Choose another folder, add more folders to look in, or
turn on **Open the last project at start** in `Edit > Settings > General > Projects`.

## The window

* **Title bar**: the editor draws its own, with the menus in it: File, Edit,
  View, Build, Team, Language and Help, the name of the project in the middle (a yellow dot while it
  has unsaved changes), *Check for updates* and the buttons of the window. Drag it to move the window,
  double click it to fill the screen. `Edit > Settings > Display > Own title bar` brings back the
  usual Windows title bar.
* **Toolbar**: Save, Undo and Redo, the ten tabs (keys 1-9 and 0), the gizmo (Move, Rotate, Scale, Copy in
  a row, and World or Local axes), snapping (the grid: when on, moving along an arrow or over the
  ground goes by its step, 1 m at first, as Ctrl does while held; the angle step that Ctrl turns
  by; **Ground**, objects that stick to the ground; **Surface**, placing objects on top of other
  objects, `Shift+End`; and **Snap**, objects pulled against the objects next to them, `K`), the
  **Walk** character button (`Alt+W`; click to walk on the map near the camera, or drag it onto the viewport
  to drop the character at a chosen spot — with DayZ character models and animations, 3PP/1PP
  under `V`, DayZ-style focus zoom by holding the right mouse button, collisions, jumping,
  climbing/vaulting over obstacles with `Space`, crouching (`C`), prone (`Z`), ladders and opening
  building doors with `F`, swimming, and teleport to aim with `H`; `Esc` returns to the editor), the views (3D, 2D, 3D | 2D) and **Build** and **Play** (whose dropdown
  also offers **Quick preview** starting at Player start, `Shift+F5`).

  ![Walk mode with a DayZ character standing by the harbour](screenshots/walk-mode.jpg)
* **Tools** (left): the settings of the current tab. The panel is named after the tab.
* **Viewport**: the map in 3D, in 2D, or both side by side, with a thin yellow frame. Right-click in
  the view to open the radial context menu. On a selected object it offers six submenus: **Variants**
  (swap for damaged, holed, ruin, colour, plant, part or `_nolc` free-height variants with 3D
  thumbnails, plus **Random** to pick or mix variants and **Next page** when there are many),
  **Edit** (align to ground, duplicate, reset tilt and scale, move to another layer, delete),
  **Ground** (level terrain or paint surface under the selection), **Create** (prefab, preset or
  forest preset), **Model** (pick for placing, reveal in Content Browser, select all of this model),
  and **Spot** (place selected model, paste here, move camera, set player start). Right-clicking
  empty ground shows the four **Spot** actions directly. Change its size in **Settings > Display >
  Radial menu size**, or switch back to the classic list in **Settings > General > Use radial
  context menu in viewport**.

  ![The radial context menu with six submenus](screenshots/radial-root.jpg)

  ![The radial context menu showing object variants with 3D thumbnails](screenshots/radial-menu.jpg)
* **Outliner** (right): terrain, mask and satellite modifiers, generators, roads and object
  layers. Click one to select it; the **Details** below it shows and changes what is selected.
  The arrow beside an object layer lists its objects: click one to select it, double-click to move
  the camera to it, and right-click for the rest (hide it on the server, move it to another layer,
  delete it).
  The search at the top of the Details leaves only the settings and groups whose names hold the
  words you type, also those in folded groups. The name, **Generate** and the buttons at the bottom
  stay. The search keeps its words when you select something else; the cross clears it.
* **History** (a tab beside the Outliner): every change since the project was opened, oldest at the
  top. Click a step to go back to it. The later steps are undone but stay in the list, dimmed; click
  one to bring them back up to it. A new change takes the place of the undone ones.
* **Performance** (a tab beside History): live frame-time graph (CPU and GPU stacked with 30/60 FPS
  lines), `1% low` FPS, rebuild rate, VRAM usage against the active budget and eviction count,
  drawn vs. hidden objects (and why they were culled or occluded), GPU draw calls and triangles,
  loading queue, and a collapsible CPU breakdown. Includes **Pause**, **Reset**, **Copy report**,
  and a **3D / 2D** switcher.

  ![The Performance tab with live frame-time graph, VRAM budget and culling stats](screenshots/performance-tab.jpg)
* **Content Browser**, **Output Log** and **Build** under the view. The Content Browser holds the
  models of the work drive, the generators, presets and prefabs, with scope buttons
  (`All | P:\ | Lib. | Mine`), a DayZ map origin filter (Chernarus, Livonia, Sakhal, Nasdara, Mods)
  and a Grid / List view switcher. Its search takes words in any order
  and everyday words in any language of the editor (`tree`, `sosna`), and looks through the whole
  drive, or only where a word with a colon says (`in:plants`, `in:templates`, `generator:forest`),
  with suggestions while you type; see [Generators and the Content Browser](generators.md) and its [Search](generators.md#search).
* **Error report**: if the editor closed because of an error, the next start shows a window with the
  report. **Copy the report** puts it on the clipboard, to send it to the author. It stays in
  `%LOCALAPPDATA%\DZWorldEditor` as `last_crash.txt`. The editor sends nothing by itself.
* **Status bar**: the position, height, slope and surface under the pointer, the map and the number
  of objects, and what the renderer draws.

![The title bar with the menus and the toolbar](screenshots/toolbar.jpg)

![The Outliner with the terrain modifiers of a map](screenshots/outliner.jpg)

Every panel is a tab. Drag a tab by its title onto another panel to put
them together, onto the edge of a panel to split it, or out of the window to let it float. Right
click a tab to close it or float it. **View > Window layout** opens closed panels again and has
**Default layout**, which puts everything back. The layout is kept for the next start.

Numbers in the panels are dark fields that fill with blue up to their value: drag across a field to
change it, or click it to type a value and press Enter (Esc leaves it as it was). The tools of a tab
are tiles with their picture over their name; the line under them tells what the chosen one does,
in full under the pointer.

## Views and camera

| | |
| --- | --- |
| 3D view (Ctrl+1) | Hold the right mouse button and fly with WASD, Q and E. Shift is faster, the wheel changes the speed while the right button is held. A click of the wheel takes the camera to the place under the pointer, with Shift it keeps its height. F frames the selection, B lets the camera below the terrain. |
| 2D view (Ctrl+2) | A view from the top. The wheel zooms, the middle or right button pans. A click of the wheel takes the 3D camera there. Close up, it draws the models themselves, as a drone sees them (see the picture below). |
| 3D \| 2D (Ctrl+3) | Both views side by side. The top view can follow the 3D camera, and the two can be swapped or stacked. |

![The harbour of Ostrowiec seen at eye height from the shore](screenshots/harbour.jpg)

![The same shore, looking at the church](screenshots/church.jpg)

Clicking the wheel puts the camera at eye height on what you clicked: the ground, the water or a roof.
Clicked on a wall, it stops in front of it. With **Shift** the camera moves there but stays as high
above the sea as it was; only where the ground or a roof is higher does it go up, so it never ends up
under the surface. It keeps looking the same way. Holding the wheel and dragging still pans.

![The split view](screenshots/split.jpg)

![The 2D view close up: the roofs and streets of Chernogorsk as a drone sees them](screenshots/map-top.jpg)

**View > Measure** (ruler) measures on the map: each click adds a point, and the view shows the
length on the map and along the ground, the climb from the first point to the last and, from three
points, the area they close. Backspace takes the last point back, Esc or a right click ends.
**View > Saved views** keeps places of the 3D camera in the project to go back to with a click.
**View > Go to** (Ctrl+G) flies the camera to a place. Type the name of a key point, a square of the
game's map grid (`045 123`: the east number first, squares of 100 m from the south west corner) or
metres east and north with a comma (`4500, 12300`), and press Enter. Right click a key point, modifier,
generator, road, shape, shape layer or model in the Outliner and choose **Move the camera here** to
fly to it.

The bar at the top of each view chooses the shading (Lit, Satellite, Mask, Wireframe in the 3D view, Hillshade, Height,
Slope — coloured by DayZ vehicle and foot thresholds, Object density, Water flow), the speed of the camera, **Lighting** (sun, shadows, atmosphere), **Show** and **Camera**.
With one of these menus open, point at another to switch to it. A menu closes by itself when you move
the camera or click in the view, and soon after the pointer has left it.
Each visual group (**Terrain look**, **Grass range**, **Sea and waves** in **Camera**, and
**Atmosphere and sky** in **Lighting**) can use either the editor's own sliders or the map's
**Map config** (`CfgWorlds`, falling back to the base world's defaults), with quick **Editor / Map config**
switches and direct **Edit in Map config...** links:
* **Terrain look (Map config)**: applies `fullDetailDist`, `noDetailDist`, `heightBlendingMode`,
  `bicubicMode`, `midDetailTexture`, `terrainNormalTexture` (with its blend distances and power)
  and **Outside terrain** (`OutsideTerrain` beyond the map edges, also toggleable under **Show**).
* **Grass range (Map config)**: uses `clutterDist` and `clutterGrid`.
* **Sea and waves (Map config)**: respects `hasOcean`, `MaxWave`, `waveAmplitude`, `waveFrequency`,
  `waveOctaves`, `wavePersistence` and the ocean `.emat` material (`oceanNiceMaterial` / `oceanStormMaterial` / `oceanMaterial`). The tide slider and cycle always use the map's `MaxTide`.
  A map without a material, such as Chernarus, gets the engine's own sea. The water mirrors the sky and
  fades into the horizon as in the game, and its waves come from the game's texture when `Graphics` is
  on the work drive.

  ![The sea of the game with its sun glints, seen from the harbour of Chernogorsk](screenshots/water.jpg)

* **Sky of the game**: with the game data on the work drive, the 3D view shows the sky as the game
  does: the same clouds, far hills and haze, taken from the weather of the base world. **Overcast**
  in **Lighting** picks the clouds, from a clear sky to a storm, and the height of the sun gives the
  colours of day, sunset and night. The fog on the land and the sea takes the colour of the sky. The
  **Morning**, **Noon**, **Evening** and **Overcast** presets set the clouds too. The menu tells which
  sky is drawn: without the game data it is a simple one, and a base world whose weather cannot be
  read gets the sky of Livonia.

  ![The sky of the game at sunset, with its thin clouds and haze](screenshots/sky.jpg)

  ![The same harbour under a storm sky, with Overcast turned up](screenshots/sky-overcast.jpg)

* **Lighting and Atmosphere (Map config)**: **Lighting** has a **Map config** preset button that
  sets the sun from `startTime`, `startDate` and `latitude`, and **Atmosphere and sky** applies
  `hazeDistCoef`, `hazeFogCoef`, `volFogOffset`, night `starsIntensity`, `atmosphereTexture` and `envTexture`.
  **DayZ game lighting (HDR)** reads DayZ's lighting table and applies filmic tonemapping,
  **Auto exposure**, **Bloom**, and **Sun shafts** so the 3D view closely matches the game.
  Shadows use 3 cascaded shadow maps with terrain self-shadowing.
* **Top view**: can draw the zoom-adaptive **Map config grid (Zoom 1–3)** from `grid_steps` and jump
  to the map's `centerPosition`.
![The Lighting menu: presets, time of day, overcast and the sun](screenshots/lighting-menu.jpg)

![The Show menu](screenshots/show-menu.jpg)

![The Camera menu: field of view, speed, draw distances, terrain look, grass range and the sea](screenshots/camera-menu.jpg)

**Show** and the View menu turn parts of the map on and off: grass (G), objects (H), shapes
(Shift+H), water, outside terrain, the land grid and texture tiles. **Road terrain markers** hides
the circles at the terrain modifiers of roads, and **Terrain modifier markers** those of all the
others: under objects, of generators and stamps. Shift+H hides both too, with the shapes and road
lines. A hidden circle cannot be clicked, so it does not get in the way of the object under it.
**3D view distance** under Shapes (also in the Shapes tool) sets how far from the camera the 3D view
draws shapes, road lines and the circles of terrain modifiers. Selected ones always show, and at the
largest value everything is drawn.

`View > Full screen` (F11) gives the whole screen to the view; move the pointer to an edge for the
panels. `View > View in a separate window` moves the view to a window of its own, for example on
another screen. The minimap in the corner of the 3D view can be dragged bigger or smaller and turned
off in the settings.

## Tabs

### 1 Select

![The Select panel: the selection, rows of walls and fences, and the options](screenshots/select-panel.jpg)

Select, move, turn, scale, copy and delete objects; rows of walls and fences; terrain under objects. See [Objects](objects.md). The surface under objects is in [Surfaces](surfaces.md).

### 2 Sculpt

![The Sculpt panel](screenshots/sculpt-panel.jpg)

Brushes, terrain holes, procedural terrain, erosion, terraces, terrain stamps and terrain modifiers. See [Terrain](terrain.md).

### 3 Paint

![The Paint panel](screenshots/paint-panel.jpg)

Paints the surface mask, reads the mask from the satellite, stamps surfaces under objects, and sets up the map's surfaces and layer materials. See [Surfaces](surfaces.md).

### 4 Place

Places models and object presets with a click or a brush, and includes the **Object eraser** brush (**Shift+Delete** from any tab). See [Objects](objects.md#place).

![The Place tab over Chernogorsk](screenshots/place.jpg)

### 5 Forest

Paints forests from forest presets with a brush, with the forest generator's slope, size and edge
options, and lists the forest generators of the map. See [Objects](objects.md#forest).

![The Forest tab with the brush and tree settings](screenshots/forest-tab.jpg)

### 6 Roads

![The Roads panel](screenshots/roads-panel.jpg)

Roads and railways fitted from the game's own parts, with bridges, crossroads and roundabouts, and (experimental) generated roads with junctions at any angle. See [Roads](roads.md).

### 7 Shapes

![The Shapes panel](screenshots/shapes-panel.jpg)

Polygons, polylines and points, from files or drawn, for generators and masks. See [Shapes and key points](shapes.md).

### 8 Key points

![The Key points panel](screenshots/keypoints-panel.jpg)

Named places of the map, and the signs with their names at the roads into them. See
[Key points](shapes.md#key-points) and [Place-name signs](shapes.md#place-name-signs).

### 9 Satellite

![The Satellite panel](screenshots/satellite-panel.jpg)

Bakes objects, decals and realistic water (ocean, rivers and ponds) into the satellite image, clone and colour brushes, colour correction and a satellite from the mask. See [Satellite image](satellite.md).

### 0 Mission

![The Mission editor](screenshots/mission-overview.jpg)

The server mission of the map: event and player spawns, territories, effect areas and the rest. It is
an experimental feature; see [mission-editor.md](mission-editor.md).

## Generators and the Content Browser

Generators for forests, water, fields, settlements, fences and more, and the Content Browser with the models, presets and library. See [Generators and the Content Browser](generators.md).

## Menus

### File

* **New project**, **Open project**, **Recent projects**, **Save**, **Save as** and **Close project**.
  When creating a new project, choose the starting **Surface layers** and **Map config** (`CfgWorlds` base world) from **Enoch (Livonia)**, **ChernarusPlus**, **Sakhal**, or **Nasdara (Takistan)**.
  The editor asks before changes that are not saved are lost.
* **New project from a real place**: a map of a real square of the Earth, with its satellite
  picture, heights, OpenStreetMap shapes, a surface mask, buildings, roads and generators. See
  [Maps of real places](real-places.md).
* **New project on a game map**: one of the game's own worlds (Chernarus, Livonia...), to place
  objects for a server on it. See [Maps of the game](#maps-of-the-game).
* **Import**: a Terrain Builder or built map folder, a WRP world, and to an open project a heightmap
  (ASC), satellite image, mask image, `layers.cfg`, Terrain Builder layers (TV4L) and objects (TXT),
  DayZ Editor (`.dze`) and Object Spawner JSON (`cfggameplay.json`),
  DayZForests and Road Studio projects, roads from TV4P and shapes (SHP, TV4S).
* **Export**: all files at once or one at a time (heightmap, satellite image, mask, `layers.cfg`,
  objects, DayZ Editor `.dze` and Object Spawner JSON, a 2D player map PNG up to full map resolution
  with contours, roads, buildings, tree/bush canopy, grid and key points in a chosen font and size,
  shapes, server mission).
* **Project settings**: name, size, tile surface limit (**Surfaces per tile**, with **Check tiles**,
  excess-pixel highlighting and configurable **Fix options**) and the other settings of the map.
  **Land cells per tile** sets how much ground one satellite and mask tile covers. **Auto** picks
  tiles about as big as those of the vanilla maps; a map imported with a fine land grid gets
  bigger tiles, as a WRP can name at most 65534 terrain materials.
* **Map config**: the `CfgWorlds` entry written to `config.cpp`: the name the game shows, the world
  the map is built on (**Enoch (Livonia)**, **ChernarusPlus**, **Sakhal**, **Nasdara (Takistan)**,
  or **Another world**), the sea and waves, atmosphere and sky, ambient sound map, navmesh settings,
  terrain blending and clutter, the map centre, latitude and longitude, the grid of the in-game map,
  and the main menu scenes, which can be taken from where the 3D camera stands. Projects built on
  Sakhal or Nasdara remain compatible with older editor versions.

![The Map config window with the config.cpp it writes](screenshots/map-config.jpg)

### Edit

Undo and Redo name what they undo. While you draw a road, line or shape, they take back and
return its points (or road pieces) one by one; the map changes only once no points are left. **Settings** (Ctrl+,) has the paths of DayZ and DayZ Tools, the
display and graphics, backups, **Check and repair object links...** (under **General**; the editor
also checks links once automatically when opening a project and warns about unhealthy backups),
experimental features, **Shortcuts** and **AI / MCP** (a local server for connecting AI assistants
to the running editor; see [AI / MCP](mcp.md)). **Keyboard shortcuts** (Shift+F1)
opens the shortcuts window directly; both let you search, spot conflicts, change every key and set
which modifier keys the brushes use. **Frame limit (FPS)** in the graphics settings caps how many frames
a second the editor draws, so the graphics card runs cooler and quieter. **Memory for models** set to **Auto** reserves 18% of the graphics card's memory (1.5 to 2.5 GB,
leaving up to 24 GB for models — about 9.8 GB on a 12 GB card). Manual limits go up to 16 GB if
the editor takes too much memory next to other programs, or if you want a tighter cap. **Ambient occlusion** (**Low**, **Medium**,
**High**) shades corners, eaves and the ground along walls, each level wider and darker. In the same
**Shadows and effects** section you can toggle **DayZ game lighting (HDR)**, **Auto exposure**,
**Bloom**, **Sun shafts**, and **Project roads onto terrain** (which projects road and ground decal
meshes directly onto the terrain depth buffer so uneven hills never poke through).

![The Settings window, on the paths of the game and DayZ Tools](screenshots/settings.jpg)

![Settings > Graphics showing quality presets, distances, and detected VRAM budget](screenshots/settings-graphics.jpg)

**All commands** (F1, also in the Help menu) is a list you search by typing. It has the commands of
the menus and the keyboard, with their keys. It also finds recent projects, key points and
positions, and the models on the map. The arrow keys choose, Enter runs, Esc closes. With nothing
typed, the commands you used last are on top; those that cannot run now are grey.

Type the name of something in the project to work with it:

* an **object layer**: hide or show it, edit only it, select its objects, or move the selection to it;
* a **surface**: paint with it;
* a **forest preset**: plant trees with it;
* a **saved view**: take the camera there.

Type a number, such as `every 3`, to take one object of every 3 of the selection along their line:
keep those selected, delete them, or give them the model chosen in the Content Browser.

Everything the list can do is in [All commands](commands.md).

**Planner...** makes a whole map step by step with the generators of the editor; see
[Planner](generators.md#planner).

**Find objects** (Ctrl+Shift+F) selects many objects at once; see [Objects](objects.md#find-objects).

The colours of the editor are in **Settings > Display**. **Theme** is *Dark* (the default),
*Light*, *Midnight*, *Olive*, *Like Windows* (light or dark as Windows is set) or *Own colours*,
where you choose the **Background** and the **Text colour** and the rest is made from them.
**Accent colour** (what is chosen or active) is the theme's, the one of Windows, or your own.
**Corner rounding** (**None**, **Small**, **Medium**, **Large**) adjusts the roundness of buttons,
fields, cards, windows and sidebars.
A text or accent colour that could not be seen on the background is made lighter or darker. What
is drawn on the map (gizmos, outlines, labels) keeps its colours in every theme.

### Build

* **Export files for the PBO**, or **with Terrain Builder sources** as well.
* **Build PBO** (F7) and **Build and play** (F5): see *Building a map* in the [README](../README.md).
  Play skips the build when nothing that goes into the PBOs changed since the last one, and writes only the mission.
  When the map changed, it asks whether to build first.
  On a map of the game they are **Write the server mission** and **Write the mission and play**, see
  [Maps of the game](#maps-of-the-game).
* **Generate navmesh** starts the data server and NavMeshGenerator.
* **Check the map** (the **Map check** window) lists what would break the build or the game (errors: models or surface
  textures missing from the work drive, no satellite image, a wrong map id) and what is most
  likely a mistake (warnings: objects hanging over the ground or wholly under it, trees and
  buildings in the sea, objects outside the map, the same object twice in one place, houses
  standing in one another, trees and bushes inside buildings and on roads, very dense areas with 800 or more objects in a 100 m square, roads without parts, a player start in the sea, errors of the mission).
  A click goes to the place and selects the objects; doubled objects, those outside the map and
  plants in the way can be deleted from the list. Two buttons at the top put the whole map right at
  once, and Undo takes it back: **Drop hanging objects** lets them down onto the ground with what
  stands in them, and **Remove plants in the way** deletes trees and bushes inside buildings and on
  roads. Ivy, fallen trees and plants in ruins stay. Locked layers are left alone. A generator that
  is run again may put its plants back. Building checks the map first and waits on errors until they are
  fixed or you choose **Build anyway**; this can be turned off on the Build tab.

![The Map check window with a warning](screenshots/map-check.jpg)

![The Build tab: the steps of a build and its latest output](screenshots/build.jpg)

The **Build** tab at the bottom shows what the build makes, its latest output and these settings:

* **Also built into the mod**: other folders of the work drive (your own buildings, for example).
  Each becomes a PBO of its own with its path as the prefix, binarised or packed as it is.
* **Signing**: a `.biprivatekey` made with DSUtils signs the built PBOs; the public key is copied into
  `Keys` of the mod.
* **Playing**: whether **Play** starts the game client too, **Spawn at Player start** (teleports your
  character to the editor's Player start point on every join when ticked, or uses the mission's
  spawn points when unticked), and other mods to load with the map.

The test server reads the mission's `cfggameplay.json` (`enableCfgGameplayFile = 1`), so its
gameplay settings and Object Spawner files work in the test as they do on a server.

## Maps of the game

**File > New project on a game map** (also in the start window) opens one of the game's own worlds
from `P:\DZ\worlds` as a new project: Chernarus, Livonia and any other world unpacked there. The
editor reads the game's binarised world file, so you see the real ground, satellite image, surfaces,
place names and every object of the map (Chernarus has almost 3 million).

This is for servers: you add objects to the map and change its mission, you do not make a new map.
The world of the game is read-only.

* **What you cannot change.** **Paint**, **Satellite** and **Lines** (roads) are greyed out, and in
  **Sculpt** only **Holes** is enabled: the game keeps its own ground, surfaces, satellite image
  and roads. Generators that only change the ground (surface painting, terrain shape, erosion,
  terraces, terrain along a line) do not run there. Generators that place objects work as on your
  own map.
* **Terrain holes** painted with **Holes** in **Sculpt** (or cut by underground passages) are
  packed into `generated_holes.pbo` in the project's small mod `P:\Mods\@DZWE_<world>`, so the
  game opens them on top of the vanilla world without changing its `.wrp`.
* **The objects of the game** sit in locked layers (with a lock icon). They cannot be selected, moved
  or deleted, and they are never exported. Map groups of the mission still find the game's buildings.
* **What you place** goes to the **My objects** layer (called **Server objects** in older projects),
  or to other layers you make or import. **Every layer marked for export goes to the server**, not
  only the first one: a cloud icon beside a layer shows that it goes there. To keep a layer off the
  server, right-click it and turn off **Include in export**.
* **Hiding objects of the game.** Right-click one of them in the 3D view and choose
  **Hide on the server**. It moves to the layer **Hidden objects of the game**, which is not drawn.
  **Show on the server again** in the same menu, or **Show all on the server again** in the menu of
  that layer, brings them back. To hide many at once, turn on the **Object eraser** in the **Place**
  tab with **Hide objects of the game**: the brush then hides the game's objects under it, and with
  the invert key it shows hidden ones again (turn on the layer of hidden objects first). The arrow
  beside a layer in the Outliner lists its objects with the same choices. The **Remove objects**
  generator hides the game's objects in its area the same way.
* **Snow on buildings** works on the game's buildings too. The snow models go into a small mod of
  the project, `P:\Mods\@DZWE_<world>` (for example `@DZWE_ChernarusPlus`), which the server and the
  players load beside the game. Its name is the **Map ID** in the map settings: give each project on
  the same world its own.
* **Build** (F7) writes the server mission of that world into `mpmissions\dayzOffline.<world>` of the
  game folder: your project's own mission if it has one, otherwise a copy of the server's mission.
  **Play** (F5) then starts a local server and the game on it.
* The mission's places are drawn only in the **Mission** mode.

### How the server places your objects

Choose the way in **Build > Server objects** or in the **Build** tab. The tab also shows what the
chosen way needs, and what Build gives the server: how many objects from which layers, and how many
objects of the game are hidden.

* **Object Spawner** (built into the game). Your objects go into `dzwe_objects.json`, which is listed
  in `objectSpawnersArr` of `cfggameplay.json`. No mods are needed. It places plants and rocks by
  their model and everything else by its class name, so a model without a class in the game's configs
  is not placed. **It cannot hide the game's objects**: hidden objects stay in the game.
* **DayZ Editor Loader** (`.dze`). Your objects and the hidden objects of the game go into
  `EditorFiles\dzwe_objects.dze` in the mission. The server needs the mods **DayZ Editor Loader** and
  **Dabs Framework** from the Steam Workshop. The players need them too, so that hidden objects are
  hidden for them. **Play** finds both mods among the mods of DayZ and starts the server and the game
  with them. It shows an error if one of them is missing. Tick **Binary, as the DayZ Editor saves** to
  write the file in the DayZ Editor's binary form: half the size, and the DayZ Editor reads all of
  it. The Loader reads both forms; JSON can be read and changed in a text editor.

Under **Files** choose how the objects are split into files:

* **One file**: `dzwe_objects.json` or `EditorFiles\dzwe_objects.dze`.
* **A file for each layer**: each layer in a file named after it, such as `dzwe_my_objects.json`.
  A layer read from one of these files keeps the file's name.
* **Parts of ... objects**: `dzwe_objects_01`, `dzwe_objects_02` and so on, each with at most
  that many objects.

The Object Spawner gets every file listed in `cfggameplay.json`; the DayZ Editor Loader reads every
`.dze` in `EditorFiles`, and the hidden objects of the game go into the first one. Files whose name
starts with `dzwe_` belong to the project: Build takes away those it no longer writes, and importing
the objects of a mission skips them.

**Build** and **Play** also save these files in the mission of the project (the `mission` folder
of the project): the `dzwe_` files and their lines in `cfggameplay.json`, or the `.dze` files in
`EditorFiles`. The files of the other way or of another split are taken out. You can see them in the
mission editor and copy the whole mission to your server. A project without a mission of its own
gets them only in the test mission in `DayZ\mpmissions`.

On your own server:

* Object Spawner: copy `dzwe_objects.json` into the mission folder, add it to `objectSpawnersArr` in
  `cfggameplay.json` and set `enableCfgGameplayFile = 1` in the server config.
  **Export > Server mission** does this for the mission of the project too.
* DayZ Editor Loader: copy `EditorFiles\dzwe_objects.dze` into the mission folder and load
  Dabs Framework and DayZ Editor Loader on the server and in the game.
* With snow on buildings, also load the mod `@DZWE_<world>` of the project on the server and in the game.

**File > Import** reads `.dze` files of the DayZ Editor (JSON or binary, as the DayZ Editor saves
them) and Object Spawner files, many at once, or
all the object files of a server mission (see [DayZ Editor and Object Spawner](objects.md#dayz-editor-and-object-spawner)).
On a map of the game, the objects the files hide are hidden in the project too.

### Language

English, Polish, German and Russian, and any language added as a JSON file in the language folder. The
editor starts in the language of Windows when it has it, and in English otherwise.
