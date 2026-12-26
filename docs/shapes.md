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
through in red. The signs say the **Text** of the key point, with Polish and Cyrillic letters too. Each sign stands on the right of the driver who reads it, a little outside the last
houses.

![Place-name signs: a green sign of Poland, an older white one for those who leave, and one made of a kit with the texture of planks](screenshots/town-signs.jpg)

* **Look**: the signs of Livonia or of Chernarus, painted boards as in Poland (green, or the white
  ones used until 2005), Czechia, Germany, France or Russia, or a style of your own. By default the
  letters of the name decide: names in Cyrillic get the signs of Chernarus, others those of Livonia.
  The boards of the countries are drawn as such signs commonly look, not to their exact standards,
  and they are as old as those of the game: faded, rusty, with chipped paint and a bullet hole here
  and there.
* **Own style**: **New...** opens a window where you make a style from the chosen one: colours, font,
  size of the board and letters, border, round corners, posts, wear. It can have pictures of your
  own too, such as a board of wood (see
  [Signs with your own textures](model-kits.md#signs-with-your-own-textures)). The preview beside it
  shows both signs as you change them.
* **Cities**, **Villages** and **Local places** choose the types of key points that get signs.
* **Signs for those who leave** turns the signs with the struck-through name on or off.
* **On dirt roads too**: when off, dirt and gravel roads get signs only where no paved road leads out
  of the place.

**Make the models only** makes the signs of the chosen places without placing them, and opens their
folder in the Content Browser. Drag them onto the map or place them with the Place tool, as any other
model. **Models of its signs only** in **Selected key point** does it for one place. Build packs these
models too. You can make them in several styles. **Delete unused sign models** takes away the ones
that nothing on the map uses.

All styles are also in the Content Browser, under the built-in presets in **Place-name signs**, where
you see them before you choose one. Your own styles are kits: they are kept in your library, and you
share them as `.dzkit` files with **Export...** and **Import kits...**.

Signs you place by hand stay when you generate or remove the others, and a road that already has one
gets no more. Generating again replaces the signs it made before, so do it after you rename a place, move its key
point or change its roads. **Signs of this place** in **Selected key point** does it for one place.
Roads that have signs of the game already get no more. The signs are ordinary objects that you can
move or delete, and Ctrl+Z takes them back. Their models are made in the `generated_signs` folder of
the map on the work drive, and Build packs them with the map.

[Back to the guide](guide.md)
