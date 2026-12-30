# Terrain

![Sculpting terrain](screenshots/sculpt.jpg)

![The Sculpt panel: the tools, the brush and the terrain stamps](screenshots/sculpt-panel.jpg)

Raise, Lower, Smooth, Flatten, Noise, Ramp, **Set height**, **Rain**, **Landslide** and
**Terrain holes**; the tools are
icons, and the tip says what each one does. **Set height** paints the ground to a height you copy
from the map: right click the terrain (or Alt+click) to copy its height, then paint; the copied
height can also be typed in. The brush is round, square,
diamond or a picture of your own, with radius, falloff, strength, edge noise and spray. Ctrl inverts
the tool, Shift smooths. `[` and `]` change the size, Shift+`[` and Shift+`]` the strength; with the
wheel, Shift changes the size, Alt the strength and Ctrl the edge noise. These modifier keys can be
changed in the keyboard shortcuts.

**Rain** (hydraulic erosion) and **Landslide** (thermal erosion) wear down the ground under the
brush, for example to make terrain shaped by hand look natural. Rain washes gullies into the slopes
and lays what it carries below them; **Erosion rate** sets how much it digs and **Deposition** how
much it leaves behind. Landslide lets ground steeper than the **Slope limit** slide down. Both work
as long as the button is held, faster with more **Strength**, and each stroke is one step to undo.
They are the same erosion as the generators, which wear down the whole map or whole shapes.

## Ground for a 3D model (caves, tunnel mouths)

![The Holes tool: the holes of the map listed under Ground for a 3D model](screenshots/ground-holes.jpg)

![The Holes tool with Cut holes and Eraser modes and the single-cell terrain grid](screenshots/holes-grid.jpg)

A hole in the terrain needs a model that fills it, such as a cave or the mouth of a tunnel. The
**Terrain holes** tool lets you switch between **Cut** (red brush) and **Eraser** (green brush, to
restore cut hole cells — holding Ctrl still temporarily inverts the active mode), and shows the
terrain cell grid automatically while active (**Show cell grid**, enabled by default). It also
helps you make the matching 3D model in Blender:

1. Paint the hole. Under **Ground for a 3D model** the holes of the map are listed; click one to
   choose it and fly there.
2. Set **Ground round the hole** (how many metres of ground round it to take) and click
   **Export the ground (OBJ)...**. Choose a folder. The editor writes `ground_1.obj`, its
   `ground_1.mtl`, the picture of the ground `ground_1_co.png` (for Blender) and the same picture
   as `ground_1_co.paa` (for the model in the game).
3. In Blender, use **File > Import > Wavefront (.obj)** with the default settings. The ground has
   the same triangles as the game's terrain, and the hole is left open. The edge of the hole comes as
   its own object, `hole_edge`, so the edge of your model can be snapped to it. Make the model
   round the origin of Blender, as it came in, and do not move it.
4. Export the model as a P3D into a folder inside `P:\<map id>` (for example `P:\<map id>\caves`).
5. Back in the editor, the export is listed under **Exported ground**. Drop the model on
   **Finished model** and click **Put the model in place**. It stands where the ground came from,
   unturned, at a fixed height and with the underground flag.

**Export again** writes the files once more from the same place, for example after you changed the
hole. The place is kept in the project, so the model always goes back to the same spot. Turn on the
folder of the model in the Build panel, so it is packed with the map.

Larger changes of the terrain are generators (terrain shape — including hills, mountains, highlands,
moraine, islands, volcanic caldera, fjords, sand desert and karst — plus erosion and terraces) and
modifiers, which stay editable: they are listed in the outliner and can be changed, hidden or
deleted later.

**Terrain stamps** lay a form of the ground: a crater, hill, ridge, quarry, embankment, valley,
volcano, dunes, plateau/mesa, bomb crater field, trench, cliff, levee/dyke or pond basin. Use the
**Modifier / Brush** switch at the top of the section to pick how stamps work:

* **Modifier**: click a stamp, then on the map (Esc cancels); they are also in the Content Browser
  under *Built-in > Modifiers > Terrain stamps*, to drag onto the map. A stamp is a terrain
  modifier: with the Select tool, a click on its dot or inside its square selects it (as does the
  outliner), and its details set its size, height (below 0 turns it upside down) and turn, and its
  effect. Stamps shape the ground itself: roads, rivers, ponds and pads are laid on top of them,
  and graded roads over a stamp follow it again when it changes.
  *Offset* adds the form to the ground as it is, *Flatten* lays it on a fixed level, *Fill* and
  *Cut* only raise or only lower.
* **Brush**: click any built-in or custom stamp to use it directly as the Sculpt brush tip (click
  it again to return to the regular brush shape). **Raise** follows the stamp's signed relief (for
  example, a crater or valley digs down and raises its rim) and **Lower** inverts it; the other
  sculpt tools use the stamp as a weight mask.

Your own stamps are grey pictures (white high, black low) added with **Add pictures…**, or a piece
of the map kept with **Keep the terrain of the selected polygon**, with a search box to filter them.
They are kept in `%LOCALAPPDATA%\DZWorldEditor\stamps`.

**Raise or lower the terrain**: near the bottom of the Sculpt tab. Set the metres and click **Raise** or **Lower** to move
the whole map up or down. Roads, ponds, rivers, bridges, objects at a fixed height and the places of the server mission go
along; the sea stays at its level, so this also makes more or less land. The change is permanent: it is written into the
terrain itself, not laid over it like a terrain modifier. It is one step to undo, until you close the project.

**Terrain resolution**: the bottom of the Sculpt tab lets you resample the heightmap grid (`512`, `1024`, `2048` or `4096`)
with bicubic or linear interpolation while keeping the exact same map size in metres. Terrain holes
are remapped to the same world positions and all non-destructive terrain modifiers are re-applied.
Resizing clears undo history, so make a backup first.

When a terrain modifier is deleted (also the levelling of a road or the terrain change of a
generator), **Keep the terrain as it is for good** writes the shape it gave the ground into the
sculpted terrain, the heightmap that is exported as ASC. Without it the ground goes back to how it
was before the modifier. Projects with terrain stamps still open in versions before 0.2.6.1, only
without the stamps.

[Back to the guide](guide.md)
