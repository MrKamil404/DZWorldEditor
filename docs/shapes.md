# Shapes and key points

## Shapes

![The Shapes panel: the drawing tools, the selected shape and the water courses from the terrain](screenshots/shapes-panel.jpg)

Polygons, lines and points that generators work on, in layers. They can be imported from SHP and
TV4S files and exported to SHP.

**Select objects inside** (in Details, or the right-click menu of the map) selects the objects that
stand inside the selected polygons and opens the Select tool, to move or delete them. Hold Shift to
add them to what is already selected.

**Biome** in the Details of a polygon sets what the [Biomes generator](generators.md#biomes) makes
there. It is kept as an attribute of the shape, so it is exported to SHP with it.

Individual shapes in **Outliner > Shape layers** can be renamed by double-clicking, from the
context menu, or via **Name** in **Details**. Expand a shape in the Outliner (or select a shape or
object and look in **Details**) to see its linked generators and modifiers inline, with quick
**Generate**, visibility toggle, and delete actions. Press **Del** to delete selected shapes in
**Select** or other modes; if any generators or modifiers depend on a deleted shape or its layer,
a confirmation dialog warns you and lets you choose what to remove or keep in one undoable step.

**Water courses from the terrain** finds the lines along which water runs down the hills and adds
them as a new shape layer, ready for the River or Stream generator. *Wetness* sets how much water
must gather for a course to start, *Shortest* leaves out the short ones. The **Water flow** shading
of the view shows the same: blue where water runs and gathers, darker where more of it does.

## Key points

![Key points](screenshots/keypoints.jpg)

![The Key points panel](screenshots/keypoints-panel.jpg)

Named places of the map (cities, villages, hills...) as Terrain Builder has them. **Add** places a
new one, **Edit** selects, moves and deletes them; **Import...** reads them from a file. Search the
list by name, text or type, double-click a key point (or click **Go to** in **Selected key point**)
to fly the camera there, and edit its type, text, position, angle, size and properties. They are
written to the `Names` of the world config on export, so the in-game map shows them.

### Place-name signs

**Generate signs** puts signs with the names of your cities and villages at the roads into them, as
on Chernarus and Livonia. Drivers who come in see the name, and those who leave see it struck
through in red. The signs say the **Text** of the key point, in capitals, with Polish and Cyrillic
letters too. Each sign stands on the right of the driver who reads it, a little outside the last
houses.

* **Look**: the signs of Livonia or of Chernarus. By default the letters of the name decide: names
  in Cyrillic get the signs of Chernarus. As in the game, cities and villages have the same kind of
  sign.
* **Cities**, **Villages** and **Local places** choose the types of key points that get signs.
* **Signs for those who leave** turns the signs with the struck-through name on or off.
* **On dirt roads too**: when off, dirt and gravel roads get signs only where no paved road leads out
  of the place.

Generating again replaces the signs made before, so do it after you rename a place, move its key
point or change its roads. **Signs of this place** in **Selected key point** does it for one place.
Roads that have signs of the game already get no more. The signs are ordinary objects that you can
move or delete, and Ctrl+Z takes them back. Their models are made in the `generated_signs` folder of
the map on the work drive, and Build packs them with the map.

[Back to the guide](guide.md)
