# Surfaces

![Painting surfaces](screenshots/paint.jpg)

![The Paint panel: the brush, the surface layers and the surfaces in the game](screenshots/paint-panel.jpg)

Paints the surface mask with the layers of the project, which come from the surfaces of
`P:\dz\surfaces*` or a `layers.cfg`. The brush has the same shapes as in Sculpt, with edge noise and
spray; the **Eyedropper** (or Alt) picks the surface under the pointer, and **Paint only on** limits
the brush to one surface. **Paint only where** limits it by the ground: height, slope, hollows and
ridges, wetness, and the distance to water and to roads. Switch on the conditions you need and paint
freely: mud stays in the hollows, rock on the steep slopes, gravel along the roads. The number at the
right of each condition is the ground under the cursor, which helps to choose the range, and **Ragged
edges** breaks up the border. Erasing ignores the conditions. **Surface under objects** stamps a surface under the objects, buildings by
their footprint. With the **Geometry** patch shape, **Only what is above the ground** follows only the
parts of each object above the terrain, so a rock sunk half into the ground paints round what shows
of it, as baking into the satellite does. The lists of surfaces show the texture of each and have a search field.

**Object eraser** takes objects off the map with a brush. **Erase objects** (or Shift+Delete from any
tab) turns it on, and while it is on the button erases objects in place of painting. **Share taken
away** below 100 % thins the objects out, **Only the model under the brush** takes away only the
model the stroke began on, and **Keep objects of roads and generators** leaves what they made. A
stroke is one step of Undo.

The game knows a surface by its texture, not by the name of the layer. So the generators, the forests
and **Surface under objects** find a layer by its texture first, then by its material, then by its
name: a renamed layer still works, and a surface chosen under a model in the asset browser fits every
project. Each new layer gets a colour of its own on the mask. When two layers have one colour, or one
texture, the **Surface layers** section says so; **Give each layer a colour of its own** fixes the
colours and leaves the painted ground as it is. Trees of a forest without a surface of their own
have the forest floor of their kind (see [Forests](objects.md)). **Give plants the floor of their
kind...** under **Surface under objects**, or **By kind of plant** in the asset browser's menu of the
surface under models, gives every tree, bush, stump and fallen trunk a forest floor from the layers
of the open project: one floor for all conifers and one for all other plants, of those the mask
uses most, so a texture tile holds few kinds of forest floor. When the project has no layer for a
floor, it offers to add the vanilla one of the map's world, as the Biomes generator does. It asks
first when that replaces surfaces you chose.

To cover a whole map or a drawn area at once, with the forests, rocks and satellite that go with
it, use the [Biomes generator](generators.md#biomes).

The game can draw only a limited number of surfaces on one texture tile. The brush does not add a
surface to a tile that already has as many as the project allows (up to six), so what you paint is
what the game shows. The *Mask* shading of the view shows the mask in its colours, as above.

Tick **Show the texture tile under the brush** (under **Surface layers**) to see why the brush
refuses a surface. The tile under the brush gets an outline: green while it has room, amber when it
is full, red when it is over the limit. A thin outline around it shows the strip it shares with its
neighbours, which counts too. A box in the top right corner of the view lists the tile's surfaces,
with their share of the tile, and says whether the brush can add the chosen surface there.

To check or lower the limit on an existing map, open `File > Project settings` and set **Surfaces
per tile** (changing the limit does not alter the mask on its own). Click **Check tiles** to find
tiles over the limit and turn on **Highlight excess pixels** to mark the exact over-limit pixels in
both the 2D and 3D views alongside the tile outlines. Under **Fix options**, choose how excess
pixels are replaced (**Nearest kept surface**, **Most used surface on tile**, or a specific
**Layer**), mark surfaces as **Protect** or **Remove first** globally or for a single tile, and fix
either **All tiles over the limit** or only the selected tile.

**Surfaces as the game shows them** (on by default, in `Edit > Settings` under the surface blending, and in the Camera menu of the 3D view)
draws the ground with the surfaces the built map will have. The game keeps the mask of each
texture tile in blocks of 4 by 4 metres with at most two surfaces each, so specks of a third surface
at an edge go, and edges follow those blocks. Surfaces blend only between neighbouring pixels, as
in the game, so a single painted pixel still shows. The view and the *Mask* shading show exactly that,
worked out by the same code as the build.

**Hard mask pixels** (off by default, in the same two places) draws each pixel of the mask as one
surface, with hard edges and no blending between surfaces. Use it to see exactly what is painted where.

![Surfaces from the satellite: Colour groups with the picture the mask will be made from, and what each colour becomes](screenshots/surfaces-from-satellite.jpg)

**Surfaces from the satellite** reads the mask from the satellite image, in one of three ways:
* **Colour groups**: brightness and contrast (legacy) push the image to a few strong colours, as
  *Image > Adjustments > Brightness/Contrast* with *Use Legacy* does in Photoshop. Good for
  pictures made of flat colours.
* **Natural colours**: for a real satellite photo. Each pixel gets the kind of ground its colour
  looks like: dense forest, leafy forest, grass, pale grass, soil, fields, rock, and roads and
  roofs. Each kind is first given the surface whose name fits it (`forest_con`, `cp_conifer...`,
  `grass`, `stubble`...). Brightness moves the line between them: lighter makes less forest and
  more grass and rock.
* **Picked colours**: your own list of up to 16 colours, each with its surface. Each pixel takes
  the colour nearest to its own (by how different they look), so four colours make a mask of
  four surfaces. **Find colours** finds the given number of colours that stand for the picture
  best. Click the preview to add the colour of that place (**Show the picture** shows the
  satellite there to pick from), change a colour with its colour button, or remove it with the
  cross. Brightness and contrast are not used here.

The preview shows the classes, and each one can be given a surface. Smoothing takes away specks.
The result is a mask modifier.

**Material...** next to a layer opens its `.rvmat`: the colour and relief textures, a `_nopx` made from
a normal map and a height map, repeats, lighting and the raw text. Layer textures can come from
anywhere (PAA or pictures); export copies them into `<map>\data\surfaces` with their relief and
material.

![Surfaces in the game: the layer's surface, with the buttons to change it or make a new one](screenshots/surfaces-in-game.jpg)

![The window of a new surface: its class name, the surface it is built on, footsteps, and physics and sounds](screenshots/new-surface.jpg)

**Map surfaces** (`CfgSurfaces`), lower in the panel, says which surface of the game each layer gets
in the game: its grass, footstep sounds and physics. A texture that no surface of the game is named
after has no grass in the game; **Make a surface for this layer** gives it one, built on a surface of
the game, with its own grass (with previews), sounds and physics. **Change it for this map** changes a
surface of the game for this map. **Read the map's CfgSurfaces...** takes the surfaces of an existing
config into the project. Export writes them to `surfaces/config.cpp` of the map, and the build packs
it as `surfaces.pbo`.

[Back to the guide](guide.md)
