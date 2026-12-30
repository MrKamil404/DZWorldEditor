# Objects

## Select

![A church selected: its model, position, rotation and layer in the Details, and the objects of the map in the Outliner](screenshots/select-object.jpg)

Click selects an object, a drag selects with a box, a lasso or a brush (**Drag selects**). The brush
selects every object it passes over while the button is held; its radius is under the buttons, and
the brush keys ([ and ]) change it too. Shift or Ctrl with a click turns one
object on or off. Shift+Alt with a drag adds what the box or lasso holds (with nothing selected yet,
Shift alone does too), and Ctrl with a drag takes it out of the selection (the box turns red). W, E, R and T switch the
gizmo between move, rotate, scale and copy in a row, L between world and local axes. With objects selected, a drag
with Shift held turns them, Ctrl+Shift turns them by steps (the wheel changes the step) and Alt
scales them.

* **Select whole roads and generators** picks a road or a generator as a whole instead of its
  objects.
* **Move objects by dragging them**: an object held by its shape slides over the ground.
* **Gizmo and turn centre** chooses where the gizmo stands and what the selection turns about: the average of the object positions (the default), the middle of the box that holds them, or the first selected object. Only positions count; the models are not looked into. **Shift and drag turns about the press** makes a Shift drag turn the selection about the spot of the ground where the button went down.
* **Stick to the ground** tilts moved objects with the ground; **Align to the ground** does it now.
* **Drop onto surface** (`End`) drops the selected objects onto the surface of objects under them
  (such as roofs, tables or floors), or onto the terrain when nothing is below.
* **Hide selected** (`Ctrl+H`), **Isolate selection** (`/`) and **Show hidden** (`Alt+H`, also in
  the Edit menu) temporarily hide objects in the view while you work on a tight interior or dense
  area. Hidden objects stay in the project and come back when shown or when the project is reopened.
* **Duplicate** (Ctrl+D) and **Delete**. C copies the selection to the cursor, V copies the last
  selection there again.
* **Copy direction**: click it, then click another object. The selection turns the way that object
  faces, so a broken wall lines up with the wall next to it. With *Stick to the ground* only the
  heading is taken and the objects tilt with the ground.
* **Reset scale** sets the selected objects back to their own size.
* **Stands on the ground**: walls, fences, rail tracks, sidewalks and some other models
  (about 200 in vanilla) have `placement = slopelandcontact`. The game puts their land contact
  points on the ground and does not use the elevation, so the editor shows them on the ground too.
  The Details panel says so, and where BI made a copy without land contact (`_nolc`) its button
  puts that copy in place, which keeps the elevation it is given.
* **Create prefab** makes a reusable group of the selected objects in the library. It keeps where
  each object stands, so the group is placed again as it is. With **What it is** in its Details,
  the generator of villages and towns builds with it too (see
  [Your own plots and places](generators.md#your-own-plots-and-places)).
* **Create preset** makes an object preset of the library from the models of the selected objects,
  to place or paint them again in the same mix. Each model gets a weight by how often it comes
  (in percent), the size range is that of the selected objects, **Random rotation** is on unless
  they all face one way (as a fence does), and **Align to slope** is on when they lean with the
  ground.
* **Create forest preset** makes a forest preset from the trees and bushes of the selection (at
  least three): each kind by how often it comes, and as many a hectare as stand there. Select a
  piece of a forest you like and paint the same forest elsewhere with the **Forest** tool.

  All three are in the right-click menu of the view and in **All commands** (F1) too. What they make
  opens in the Details to be renamed and changed, and goes into the folder of the library open in
  the Content Browser. The wand button after the name names it by what its models are, such as
  *Spruce and birch* or *Fence*; it is next to the name of every object preset, forest preset and
  prefab of the library.
* **Rows of walls and fences**, a section of its own, lays copies of the selection end to end:

  ![A row of walls laid round a corner with the copy gizmo](screenshots/rows.jpg)

  * **Copy on ahead** (Ctrl+Shift+D) and **Copy on behind** (Ctrl+Shift+A), the arrow buttons, put a
    copy of the selection right next to it along its long side and select the copy. Press again to
    lay a row of walls or fences piece by piece.
  * **Copy in a row** (T, the fourth gizmo button) shows two arrows where the selection ends along its
    long side. Drag an arrow out: an outline shows each copy that fits up to the cursor. Pull aside to
    turn the row about the end of the selection; with Ctrl it turns by the angle step (the wheel
    changes the step). When you let go the copies are laid and the last one is selected, so the next
    drag goes on from there, round a corner if you like. The green ring turns the selection about the
    point where it joins the wall or fence next to it: grab it and the selection first moves back to
    meet that end, then turns about it (with Ctrl by the angle step), so it stays joined.
  * **Join to the neighbour** (J) moves the selection so its end meets the end of the object next to
    it, for example after turning it with the usual gizmo.
  * **Copies of** is the selected objects, or an object preset: then each copy takes a model of the
    preset, drawn by its weights. A preset of a fence with its broken version at a small weight
    lays a row with a broken piece now and then. The copies step on by the length of the selection,
    so the models of the preset should be as long as it. The outlines while dragging show the
    models the copies will get.
  * **Gap** sets the metres between copies and between joined neighbours; negative values overlap
    them.
  * **Row direction** turns the way the row goes (and its arrows) from the long side of the first
    object, by any angle: drag the slider, type a value, or click 0°, 90°, 180° or -90°. For models
    whose copies belong another way, such as posts or gates.
  * **Turn copies by 180° at random** and **Random turn ±°** turn the new copies about their own
    middle, so a row shows both sides of a wall or looks less straight. The outlines while dragging
    show the turns the copies will get.
* **Terrain under objects** adds a terrain modifier that levels the ground under the selection and
  follows the objects when they move. The sculpted terrain stays untouched.

The **Details** under the outliner show the selected objects: position, angles and size, typed in,
**Underground** and **Fixed height, ignores the terrain** (the height is then measured from sea
level). **Replace model** puts another model in place of the selected objects: choose models in the
Content Browser, or drop one on it. Where the objects stand, how they are turned and their size stay;
with several models each object takes one of them.

**Terrain under objects** in the Details is the same as in the Select tool. It also shows how many of
the selected objects have the ground levelled under them, and takes the modifiers away again.
**Surface under objects** paints a surface under the selected objects: choose the surface, or leave the
one assigned to each model in the asset browser. Painting again under the objects
you painted last replaces that surface. It does not move with the objects: after moving them, paint again.

**Change together**, in the Details of several selected objects, changes all of them in one step:

* **At random** turns, sizes, moves and raises each object by an amount of its own, within the limits
  you set.
* **The same for all** gives them all the same yaw, scale or height over the ground.
* **A part** keeps only some of them selected, or deletes that part. **At random** takes a percent
  of them. **Every N-th** takes one object of every N along the line they stand in, so it works on a
  fence or a row of lamps along a curved road too. **Start at** chooses which object of each group is
  taken. To give every third lamp another model, keep every third selected, then use **Replace model**.

## Find objects

**Edit > Find objects** (Ctrl+Shift+F) finds objects that meet all the conditions you set, and shows
how many there are and of which models. **Select**, **Add** and **Take out** change the selection.

* **Text**: part of the model name or folder. Every word must be in it. A word after a minus must not,
  and a comma stands between alternatives: `wreck -boat, barrel`. Everyday words in any language of
  the editor also find the names of the game: `pine` or `sosna` finds `t_PinusSylvestris`.
  `in:` limits the models to a folder of the drive, the project templates or one of your folders:
  `in:templates` finds the objects whose model is in a template library, and `generator:forest`
  those whose model a generator places (also `preset:`, `prefab:` and `biome:`). See
  [Search](generators.md#search) and [Where to look](generators.md#where-to-look).
* **Objects**: the layer, who placed them (you or a generator), only inside areas selected in the
  Shapes tool, how high they are over the ground, how far they lean, and their scale.
* **Ground under them**: height, slope, hollows and ridges, wetness, distance to water and to roads.
* **Found models**: click one to select only its objects.

For example, `tree` with **Distance to roads** 0 to 4 finds trees that stand too close to a road.
Pieces of roads, hidden objects and locked layers are left out.

## Place

Choose a model in the Content Browser and click on the terrain, or drag models, presets or prefabs
onto the map. Hovering in **Places one** mode or dragging from the Content Browser shows a live 3D
ghost preview of the object. Click an already-selected item in the Content Browser again to deselect
it and return to a normal cursor.
Turn on **Place on top of objects** (in the Place panel, the **Surface** button next to **Ground**
in the toolbar, or `Shift+End`) to snap newly placed or dragged models directly onto roofs, floors,
shelves or other objects instead of the ground.
**Paints** (next to **Places one**) places objects as you drag, with radius, spacing and **Density** (objects per 100 m² of the zone you paint). What you paint with the button held is one zone: each part of it gets its objects once, and holding still adds nothing more. **Skip spots taken by other objects** keeps the brush out of buildings and other larger objects. Random rotation, align to
slope and a scale range apply to every object placed: each object gets a random size in the range.
An **object preset** places one of several models with its own settings; while one is chosen,
**Rotation and size** shows and changes the preset's settings.

**Turning before placing.** In **Places one** mode hold `Shift` over the view and move the mouse
sideways: no button is needed. The ghost stays where the cursor was when you pressed `Shift` and
turns with the mouse. Hold `Alt` as well to turn it slowly, or `Ctrl` to turn it by the angle step.
Click (with `Shift` still held) to place the object there with exactly that turn; let `Shift` go and
the cursor jumps to the ghost, which then follows it again with the new turn. `Esc` gives back the turn it had. Once you
turn it, **Random rotation** turns off by itself, and the next objects (from a preset or a prefab
too) are placed with the same turn. The **Rotation** field shows the turn and lets you type one.
Tick **Random rotation** again to go back to random turns.

**Placing precisely.** Hold `Alt` in **Places one** mode and the ghost follows the mouse five times
slower, as objects do when you move them with `Alt`; a small ring shows where the cursor really is.
Click with `Alt` held to place the object where the ghost is. Let `Alt` go and the cursor jumps to
the ghost, so nothing moves.

**Snap** (the magnet button in the toolbar, or `K`) pulls moved and placed objects against nearby
objects in 3D, with live visual markers showing the matched vertex (diamond), edge midpoint
(triangle), edge, 3D face quad, or alignment guide. Click the magnet icon to toggle snapping, or
click its label to open the **Snap** menu with presets (**Auto**, **Walls**, **Props**, **Grid**),
individual targets (**Vertices and corners**, **Edges and midpoints**, **Faces and surfaces**,
**Smart guides**, **Grid**), **Align rotation to target**, **Snap base** (**Closest**, **Origin**,
**Center**), **Snap reach**, **Stick to the ground** and **Place on top of objects**.

* **Hold `Ctrl`** while moving or placing to temporarily invert snapping without changing the toggle.
* **Press `Tab`** when several targets are in reach to cycle through them cleanly.
* **Press `Shift+B`** with objects selected to pick any vertex or edge midpoint on your selection as
  an interactive base point, then click where that exact point should land in 3D (right-click or
  `Esc` cancels).
* Snapping works when dragging over the ground, along single gizmo axes (`X`, `Y`, `Z`), in
  **Places one** mode, for prefabs, and when dragging models or prefabs from the Content Browser.
  Trees, bushes, road pieces and decals are not snapped to.

![A wall turned flat against the next one by Snap in Faces mode; the side it lies against in red](screenshots/snap.jpg)

![The Snap menu opened from the magnet pill in the toolbar](screenshots/snap-menu.jpg)

**Object eraser** takes objects off the map with a brush. **Erase objects** (or Shift+Delete from any
tab) turns it on, and while it is on the button erases objects instead of placing them. **Share taken
away** below 100 % thins the objects out, **Only the model under the brush** takes away only the
model the stroke began on, and **Keep objects of roads and generators** leaves what they made. A
stroke is one step of Undo. On a map of the game, **Hide objects of the game** makes the brush hide
the game's objects under it on the server instead; with the invert key it shows hidden ones again.

Forests have a tab of their own, **Forest** (key `5`); see [below](#forest).

## Forest

The **Forest** tab (key `5`) paints forests with a brush and lists the forest generators of the
map.

![A forest painted with the brush, birches along its edge, and the Forest tab with its options and forest presets](screenshots/forest-brush.jpg)

**Forest brush.** Pick a forest preset in the **Forest** field, click one in the Content Browser
or under **Forest presets**, or press **Paint with the brush** in its details. Then paint where the
trees should grow. Each tree is chosen by the weights of the preset and gets the size range of its
species and a random turn, as the forest generator plants them. Choosing a forest sets **Density**
and **Spacing** from the preset's trees per hectare; you can change them after. A stroke is one step
to undo. `Ctrl` with the brush takes away trees and bushes only, never buildings. Trees of the preset
that are not on your `P:\` drive are left out, and the panel says how many.

Strokes painted one after another are one forest. As the brush moves, the edge is worked out
around it for the outline of everything painted so far, so what you see while painting is what
stays, and a new stroke next to (or alongside) an earlier one carries the forest on with no edge
between them. Only trees within reach of the brush change; the far side of the forest stays as it
was. Trees standing there already, and trees the edge took away, count towards the
density, so painting over a forest again does not plant it twice. Any other change (an undo, an edit
elsewhere) or other settings start a new forest; where it meets trees already standing there is no
edge either.

Under the brush settings are the forest generator's own options, as the generator shows them:

* **Trees**: **Scale** (left at 1 to 1, each species keeps its sizes), **Clearings** and **Clearing
  size m**, **Max slope**, **Height m** (how high the ground may lie), **Edge padding m** (kept free
  along the edges of the map) and **Seed**. **More conditions** keeps the trees to hollows or ridges,
  to wet or dry ground, or to a distance from water and roads, as in the other generators.
* **Ground under the trees**: paints a surface under the trees, as a mask modifier of the forest.
  With **Forest floor by kind of tree** (on in new generators) each tree of a forest gets the floor
  it stands on in the vanilla maps: needles under spruce, pine and larch, leaves under beech, oak
  and birch, snowy forest floor under trees in snow. Lone trees and bushes get the **Surface** you
  choose. The editor finds the floor among the layers of your project, also when they come from
  Livonia or have names of your own, and tells you when the project has no layer for it. A surface
  chosen for a species, or for a model in the asset browser (**Surface under it**), comes first.
  Forest generators made in older versions keep their ground as it was.
* **More presets**: further presets planted where you paint as well, such as undergrowth, each with
  its density, spacing, sizes, distance from the trees and its own clearings and slope.
* **Forest edge**: **Edge width m**, **Edge density** (trees per hectare in the band), **Jagged
  edge m** (the line of the forest wanders in from the round outline of the brush), **Blend inward
  m** (the forest grows to full density behind the band), **Edge patch size m** and **Patch
  coverage** (the band grows in patches), and **Edge preset** with further edge presets and their
  share. **Add ring** puts a ring of another preset behind the band, with its own width and density:
  bushes at the edge, then birches, then the old forest. Add as many as you need, from the edge
  inwards; **Blend inward m** mixes them where they meet.
* **Keep free of trees**: surfaces of the mask with a margin, and margins from roads and buildings.

What only shapes and masks have (zones from the mask, satellite colours, *Beyond the outline* and
DayZForests projects) is left out.

**On the map** shows the forest generators of the map, as rows with the same menu as in the
Outliner (click one to change it in the Details). **Forest presets** shows the forest presets as
tiles with the same pictures and menu as in the Content Browser. Both fold away. Drag a preset onto a shape to grow a forest generator
there, double-click it to edit it, or click it to paint with it.

## DayZ Editor and Object Spawner

`File > Import` and `File > Export` also read and write **DayZ Editor** (`.dze`) and
**Object Spawner JSON** (`cfggameplay.json`) object lists, so scenes built in-game can be brought
into the map or exported back out for a server.

The editor reads `.dze` files both as JSON and in the binary form the DayZ Editor saves them in.
Export can write the binary form too: tick **Binary, as the DayZ Editor saves** under the DayZ Editor
format.
Objects marked as only for the DayZ Editor are left out, as the DayZ Editor Loader does.

You can import many files at once:

* **DayZ Editor / Object Spawner (.dze, .json)...**: pick as many files as you like.
* Drag `.dze` files, Object Spawner `.json` files or a mission folder onto the window.
* **DayZ objects of a mission folder...**: pick a server mission folder. The editor imports every
  file listed in `objectSpawnersArr` of its `cfggameplay.json` and every `.dze` in its `EditorFiles`
  folder and the folders in it.
* **DayZ objects of the project's mission**: the same for the mission of the project.

Each file goes into a new object layer named after the file, and the whole import is one step to
undo. The editor skips its own files (`dzwe_*.json` and `EditorFiles\dzwe_*.dze`), because Build
writes them from the objects of a project. It warns you when a DayZ Editor file was made on another
map.

On a map of the game (opened from its WRP), the objects of the game that the `.dze` files hide are
hidden in the project too, in the layer of hidden objects.

[Back to the guide](guide.md)
