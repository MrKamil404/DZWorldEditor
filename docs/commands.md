# All Commands (F1)

**All commands** is one search field for the whole editor. Press **F1** (or **Help > All commands**),
type a few letters, and press **Enter**. You do not need to know where a command is in the menus.

It finds:

* every command of the menus and the keyboard, with its key;
* things in your project: object layers, surfaces, forest presets, saved views, key points and
  places, and the models on the map;
* recent projects;
* quick actions on the selection, such as "every 3".

## How to use it

* Type part of a name. Every word you type must be in it, in any order: `exp sat` finds
  *Export: Satellite image...*.
* English names always work, also when the editor is in another language. So a command from this
  page is found by its English name in every language.
* Names that start with what you typed come first.
* **Up** and **Down** choose a row, **Enter** runs it, **Esc** or **F1** closes the list. A click on
  a row runs it too.
* With nothing typed, the commands you used last are on top, with a clock icon.
* A grey row cannot run now. For example *Delete* needs a selection, and *Build PBO* waits until the
  editor has finished its current task.

## Commands with a key

These run exactly as if you pressed their key. The keys below are the defaults; you can change them
in **Edit > Keyboard shortcuts** (Shift+F1), and the list shows your own keys.

### General

| Command | Key | What it does |
| --- | --- | --- |
| New project | Ctrl+N | Starts a new map project. |
| Open project | Ctrl+O | Opens a project folder. |
| Save | Ctrl+S | Saves the project. |
| Save as | Ctrl+Shift+S | Saves the project in another folder. |
| Undo / Redo | Ctrl+Z / Ctrl+Y | Takes back the last change, or does it again. |
| Settings | Ctrl+, | Opens the settings of the editor. |
| Keyboard shortcuts | Shift+F1 | Shows and changes all keys. |
| Build PBO | F7 | Builds the map into a PBO. |
| Build and play | F5 | Builds the map and starts the game on it. |

### Selection

| Command | Key | What it does |
| --- | --- | --- |
| Select all | Ctrl+A | Selects every object you can edit. |
| Find objects | Ctrl+Shift+F | Opens the window that finds objects by model, layer, ground, size and more. |
| Clear the selection | Esc | Selects nothing. |
| Duplicate | Ctrl+D | Copies the selected objects in place. |
| Copy on ahead / behind | Ctrl+Shift+D / Ctrl+Shift+A | Puts a copy of a wall or fence piece at its end or at its start. |
| Join to the neighbour | J | Moves the piece so its end meets the nearest piece. |
| Drop onto surface | End | Drops the objects onto roofs, floors or the ground under them. |
| Hide selected | Ctrl+H | Hides the selected objects in the view (they stay in the project). |
| Show hidden objects | Alt+H | Shows all hidden objects again. |
| Isolate selection | / | Hides everything but the selection, or shows all again. |
| Delete | Delete | Deletes the selection. |
| Frame the selection | F | Moves the camera so the selection fills the view. |
| Underground flag | U | Marks the objects as underground, or takes the mark away. |

### Tools

| Command | Key | What it does |
| --- | --- | --- |
| Select, Sculpt, Paint, Place, Forest, Roads, Shapes, Key points, Satellite | 1 to 9 | Opens that tool. |
| Mission | 0 | Opens the mission editor (only with experimental features on). |
| Object eraser | Shift+Delete | Turns the object eraser of the Place tool on or off. |
| Move / Rotate / Scale / Copy in a row | W / E / R / T | Chooses what the gizmo does. |
| World or local axes | L | Switches the gizmo between world and object axes. |
| Place on top of objects | Shift+End | New objects land on roofs and floors, not only on the ground. |
| Snap to objects | K | Moved objects snap to the objects next to them. |
| Snap by corners or by faces | Shift+K | Chooses how they snap. |
| Snap from base point | Shift+B | Pick a vertex or edge midpoint on the selection and place it on a 3D target. |
| Walk on the map | Alt+W | Drops a DayZ character near the camera to walk around the map. |
| Quick preview | Shift+F5 | Starts walking on the map at the Player start point. |

### View

| Command | Key | What it does |
| --- | --- | --- |
| Go to | Ctrl+G | Opens the field that flies the camera to a place. |
| 3D view / 2D view / side by side | Ctrl+1 / Ctrl+2 / Ctrl+3 | Chooses the view. |
| Camera below the terrain | B | Lets the camera go under the ground. |
| Show grass | G | Shows or hides the grass. |
| Show objects | H | Shows or hides all objects. |
| Show shapes, road lines and terrain markers | Shift+H | Shows or hides shapes, road lines and the circles of terrain modifiers. |
| Search the Content Browser | Ctrl+F | Puts the keyboard in the search field of the Content Browser. |
| Show key help | F2 | Shows the keys of the current tool in the view. |

Some keys are not in the list, because they need the mouse pointer over the map or are held down:
the brush size and strength (`[` `]`, Shift+`[` `]`), copying to the cursor (C, V), flying the
camera, and laying road pieces. While walking on the map, `WASD` moves, `Shift` sprints, `Space`
jumps or climbs, `C` crouches, `Z` goes prone, `F` opens doors or uses ladders, `V` switches
1PP / 3PP, hold right mouse button for focus zoom, `H` teleports to your aim, and `Esc` returns
to the editor.

## Commands of the menus

| Group | Command | What it does |
| --- | --- | --- |
| File | New project from a real place... | Makes a map from a real place on Earth. See [Real places](real-places.md). |
| File | Close project | Goes back to the start window with your projects. |
| File | Project settings... | Size, name and other settings of the map. |
| File | Map config... | The `CfgWorlds` settings of the map: sky, sea, lighting and more. |
| File | Open project folder | Opens the project folder in Explorer. |
| File | Back up now | Makes a backup of the project now. |
| File | Open backups folder | Opens the folder with the backups in Explorer. |
| File | Exit | Closes the editor. |
| Import | Heightmap, satellite image, mask image, `layers.cfg`, TV4L, objects TXT, DayZ Editor / Object Spawner files, mission objects, DayZForests, Road Studio, TV4P roads, shapes, Terrain Builder or built map folder, WRP | The same as the **Import** menu. |
| Export | All files, heightmap, satellite image, mask image, `layers.cfg`, objects TXT, DayZ Editor files, 2D player map, shapes, server mission | The same as the **Export** menu. |
| Build | Export files for the PBO | Writes the files of the map without packing them. |
| Build | Export with Terrain Builder sources | The same, plus the files Terrain Builder needs. |
| Build | Check the map | Looks for problems before a build. |
| Build | Generate navmesh... | Makes the navigation mesh for the AI. |
| Selection | Align to the ground | Tilts the selected objects to the ground under them. |
| Selection | Reset scale | Sets the selected objects back to their own size. |
| Selection | Create prefab | Makes a prefab of the selection in the library. |
| Selection | Create preset | Makes an object preset of the library from the models of the selection, each by how often it comes. |
| Selection | Create forest preset | Makes a forest preset from the trees and bushes of the selection, as densely as they stand. |
| Selection | Randomize | Turns, sizes and moves each selected object by a random amount, with the limits set in the Details. |
| Shapes | Find water courses | Draws the lines where water runs down the terrain, in a new shape layer. |
| View | Measure | Turns the measuring tool on or off. |
| View | Full screen | The view takes the whole screen (F11). |
| View | View in a separate window | Moves the view into a window of its own. |
| View | Default layout | Puts the panels back where they were at first. |
| View | Land grid, Texture tiles, Contour lines, Minimap, Shadows, Water | Shows or hides that part of the view. |
| View | Keep this view | Saves where the camera is as a saved view. |
| View | Clear thumbnail cache | Deletes the saved model pictures, so the Content Browser makes them again. |
| Help | About | Shows the version of the editor. |

## Things in your project

Type a name from your project, and the list offers what you can do with it. These rows are shown
only when you type something.

### Object layers

Type the name of an object layer (or `layer` and part of its name):

| Command | What it does |
| --- | --- |
| Hide layer *name* / Show layer *name* | Hides or shows the objects of the layer. |
| Edit only layer *name* | Only this layer can be edited; it becomes the active layer. |
| Select the objects of layer *name* | Selects all objects of the layer. |
| Move the selection to layer *name* | Moves the selected objects to the layer. |

### Surfaces, forests and saved views

| Type | Row | What it does |
| --- | --- | --- |
| The name of a surface layer | Paint: *name* | Opens the Paint tool with this surface. |
| The name of a forest preset | Forest: *name* | Opens the Forest tool with this preset. |
| The name of a saved view | Saved views: *name* | Takes the camera to this view. |

### Places

The same text as in **Go to** (Ctrl+G) flies the camera to a place:

* the name of a key point, such as a town: `Novaya`;
* a position in metres, east first: `4520 10230` or `4520, 10230`;
* a square of the in-game map grid of 100 m: `045 123` or `045123`.

### Models on the map

Type at least three letters of a model name, for example `wreck`. Everyday words work too, as in
the [search of the Content Browser](generators.md#search): `sosna` finds the pines. The list shows up to six models of
the map that fit, with how many there are. Words with a colon narrow them down, as in the Content
Browser ([Where to look](generators.md#where-to-look)): `generator:forest` lists only the models a
generator places. **Select objects** selects all objects of that model.
**Find objects** opens the Find objects window with your text, for more conditions.

### Recent projects

Part of the folder name of a recent project offers **Open project** for it.

## Every N-th object

Select a row of objects, such as a fence, the lamps along a road or a line of trees. Then type
`every` and a number, for example `every 3`:

| Command | What it does |
| --- | --- |
| Select 1 of every 3 objects | Only one object of every three stays selected. |
| Delete 1 of every 3 objects | Deletes one object of every three; the others stay selected. |
| Replace 1 of every 3 objects with *model* | Puts the model chosen in the Content Browser in place of one object of every three. |

The number can be from 2 to 100. The objects are counted along the line they stand in, from one end
to the other, so a curved fence works too. The first object of each group is taken.

To start from another object of each group (for example the 2nd, 5th, 8th...), use **Change
together > A part > Every N-th** in the Details of the selection and set **Start at**. See
[Objects](objects.md).

The replacement keeps where the objects stand, how they are turned and their size, as **Replace
model** in the Details does. Everything can be taken back with Undo.
