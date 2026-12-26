# Making models for bridge, tunnel and track kits

A kit makes the bridges or tunnels of generated roads, or the track of generated railways, out of
your own models (see [Roads](roads.md#generated-roads-experimental) for how to make a kit and give
it to a bridge, a tunnel or a railway). This page says how to model the parts so they fit any road
and look right in the game.

Kits are an experimental feature: turn on `Edit > Settings > General > Show experimental features`.

## Sample models

The folder [`samples/kits`](https://github.com/MrKamil404/DZWorldEditor/tree/main/samples/kits) of
the repository has a sample bridge, a sample tunnel and a sample railway track, made the way this
page describes:

| File | Part | What it is |
| --- | --- | --- |
| `bridge-span.gltf` | Span | 20 m of a concrete girder bridge: road, walkways, railings, three girders |
| `bridge-end.gltf` | End | 6 m of deck on the bank, on a wall with wing walls |
| `bridge-pier.gltf` | Pier | a cap beam on two round columns and a footing |
| `bridge-tower.gltf` | Pylon | two legs 45 m over the road with struts between them, for a bridge hanging from cables |
| `tunnel-tube.gltf` | Tube | 12 m of a vaulted concrete tunnel with walkways and lamps |
| `tunnel-portal.gltf` | Portal | the head wall round the entrance and the first 3.5 m of the tunnel |
| `track-track.gltf` | Track | 12 m of track: gravel ballast, timber sleepers every 0.65 m, two rails 1.5 m apart |
| `track-buffer.gltf` | Buffer stop | a steel frame on the rails with a timber beam across |
| `track-crossing.gltf` | Level crossing | 4 m of timber boards between and beside the rails, as high as their tops |
| `track-deck.gltf` | Track on bridges | 12 m of sleepers and rails without ballast |
| `underground-corridor.gltf` | Corridor | 8 m of timbered mine adit with rock shell, timber frames, narrow-gauge rails and lamps |
| `underground-portal.gltf` | Portal | 4 m timbered mine entrance with heavy lintel and retaining wing walls |
| `underground-end.gltf` | End cap | dead-end timber bulkhead and rockfall closing a mine face |

Each part also has a `.blend` file to open in Blender, change and export again. The textures are
in `textures`. To try them, open **Make a kit > Bridge...** (or **Tunnel...**, or **Railway
track...**) in the content browser and choose the files for the parts. For the bridge the window
should show a road 7.0 m wide at a height of 0.0 m, for the track rails 1.50 m apart with their
tops 0.65 m over the ground, and no lines about anything it had to make up.

The kit windows with the sample parts:

![The bridge kit window with the sample span, end and pier](screenshots/kit-bridge.jpg)

![The tunnel kit window with the sample tube and portal](screenshots/kit-tunnel.jpg)

![The track kit window with the sample track, buffer stop and level crossing](screenshots/kit-track.jpg)

`make_kit_samples.py` is the Blender script that made them. Change its sizes and run it again:

```powershell
& "C:\Program Files\Blender Foundation\Blender 4.2\blender.exe" -b --factory-startup -P make_kit_samples.py -- out
```

## The rules

These are the things the editor needs to fit a part to a road.

* **Metres.** One unit of the file is one metre. A model made in other units (game tiles often
  have one unit to a tile) can be fixed with **Scale** in the kit window, and the window warns
  when the road comes out narrower than 2.5 m, wider than 40 m, or a tube lower than 3.5 m.
* **The road runs forward.** In Blender that is along +Y: the road begins at the lowest Y and
  ends at the highest. A part whose road runs sideways is turned a quarter for you (the window
  says so), but it is clearer to model it the right way.
* **The middle of the road is at X = 0.** The editor lays the part along the middle of the road.
* **Put the top of the road at Z = 0.** Any height works, but 0 makes the rest easy to read.
  Track parts are different: there Z = 0 is the ground (see [Track parts](#track-parts)).
* **Mark the ends of the road** with empties named `LB` and `PB` (left and right edge where the
  road begins) and `LE` and `PE` (where it ends). Left is -X. They say how long the part is, how
  wide its road is and how high. Without them the editor puts them at the ends of what is driven
  on, which works for simple shapes.
* **Nothing in front of the start or past the end.** A part reaches from its start to its end.
  What sticks out goes over the next part, or out of a tunnel into the open.

## How parts are laid

Knowing this tells you where detail is worth it and where it gets stretched.

* **Along the road**, spans and tubes are laid one after another and stretched a little so a whole
  number of them fills the bridge or tunnel. Ends and portals are laid at both ends, the far one
  turned round, and squeezed when the bridge is too short for both.
* **Across the road**, only the road between `LB` and `PB` is stretched, so it is as wide as the
  paved road of the bridge. What stands outside them (walkways, railings, the edges of the deck)
  keeps its size and is moved out with the road's edge, and further out by the **Walkways** of the
  bridge. So put `LB` and `PB` on the edges of the driven road, and model walkways and railings
  outside them. In a tunnel the whole part is stretched to the road with its walkways.
* **Up and down**, nothing is stretched, except the pier: its top third stays as it is, and its
  lower two thirds reach down to the ground, half a metre into it. Put the detail (cap, bearings)
  in the top third and keep the rest plain.
* **Curves.** A part is bent to follow the road point by point: a long face with no points in
  between stays straight and cuts the corner. Add loops across the road every 2 m or so, on the
  drawn meshes and on the roadway.
* **The road's own surface is laid on top.** The editor lays the road's texture over the road of
  a span (with kerbs to the walkways when the bridge has **Walkways**) and through the tubes, and
  sinks the part a few centimetres under it, so the bridge has the same asphalt as the road. Still
  model a road surface in the part: it shows when **Surface of its own** of the bridge is ticked,
  and then the editor lays nothing over it.
* **Piers** stand where two spans meet, and where a span meets an end, centred on that point. They
  are left out where they would stand on another road.

## Bridge parts

* **Span** (needed): a length of bridge with its road on top. 10 to 25 m is a good length. The
  deck, the road surface, walkways, railings, and what holds the deck up between piers (girders,
  arches, trusses).
* **End** (may be left out): where the bridge meets the bank. Its start lies on the bank, its end
  where the first span begins. Under its deck, model what the bank holds it on (a wall, wing
  walls); they go down into the ground, so make them deep enough (5 m or more).
* **Pier** (may be left out): drawn as it stands under the span, at the same road height, around
  Y = 0. Make it as tall as you like; the lower two thirds are stretched to the ground anyway.
* **Pylon** (may be left out): with it, the bridge hangs from cables, like the big suspension
  bridges. See below.

## Bridges hanging from cables

A bridge kit with a **Pylon** makes a suspension bridge. You model the pylon; the editor makes the
rest, so it fits any length of bridge:

* Two pylons stand on the bridge. **Pylons at** in the bridge's settings says where, in hundredths
  of its length from each end (22 by default). No piers stand between them.
* The **main cables** hang from the top of one pylon to the other, as low as 1.5 m over the road in
  the middle, and go down from the pylons to a concrete block past each end of the bridge, where
  they are anchored. The higher the pylons, the deeper the cables hang. Their thickness follows the
  length between the pylons.
* A **hanger** goes from each cable straight down to the road every few metres.
* **Cables** in the bridge's settings sets their material (bridge steel by default).

How to model the pylon:

* Draw it standing over the road, at the same road height as the span (Z = 0 for the road), its
  middle at Y = 0. The road goes between its legs: keep the legs outside the deck, and anything
  across the road (struts) high enough for traffic.
* Mark where each cable lies on it with an empty: `LC` on the left (-X) and `PC` on the right.
  Put them over the edge of the deck, where the hangers should hold it: the hangers go straight
  down from the cables. Without them the cables lie on the highest point of each side.
* What is over the road stays as it is. Of what is under the road, the top third stays as it is
  (a strut under the deck), and the rest is stretched to the ground, half a metre into it. Make
  the legs go down 15 to 20 m.
* The pylon is not stretched across the road: it keeps its size and is moved out with the edges
  of the road, as walkways are.
* The bridge looks right on a straight road. Cables of a bent bridge follow the road.
* For proportions like the big bridges, make the bridge about twelve times as long as the pylons
  are high over the road. The sample pylon is 45 m high, for a bridge of about 550 m.

## Tunnel parts

* **Tube** (needed): a length of tunnel with its road inside. Model the floor, the road, the
  walkways, the walls and the roof, and the outside of the lining. Seen along the road, the
  outside of the tube is the tunnel's outline: the terrain is taken out round it and put back
  round the entrances, so keep it close to the lining and leave out anything that sticks out (the
  upper outline is made convex, so a wide footing makes the hole wider).
* **Portal** (may be left out): the entrance. Its start is the mouth of the tunnel and its end
  where the first tube begins. Make the head wall wider and taller than the tube, so it hides the
  edge of the hole in the terrain; the sample's is 18 m wide and 10 m high. Let the lining go on
  behind it with the same outline as the tube, so they meet without a seam. Without a portal the
  tunnel gets an **Entrance** wall of its own.
* Of what looks up inside a tube, the lowest big piece is taken as the road, not the roof. A mesh
  named `roadway` settles it for sure.

## Track parts

A track kit lays the track of a generated railway (`Rail_Track...`) out of your own models, in
place of the sleepers and rails the editor makes. The railway still runs where you drew it, with
its switches, bridges and tunnels.

* **Z = 0 is the ground**, not the top of the track. The track is laid on the ground and follows
  it; what is lower than 0 goes into the ground. So model the ballast down to about a metre under
  0, and it meets the ground where the ground leans across the track.
* **The rails**: the editor takes the highest points near the middle of the track (between 0.2 m
  and 1.6 m from it) as the tops of the rails. The kit window says how far apart they are and how
  high (**Rails ... m apart, their tops ... m over the ground**) and warns when they are less
  than 0.5 m or more than 2.2 m apart. Keep anything higher than the rails (signs, posts) out of
  the track part.
* `LB`, `PB`, `LE`, `PE` give the start and the end of the part along the track. Their height
  does not matter.

The parts:

* **Track** (needed): a length of track with its ballast, sleepers and rails, laid one after
  another along the railway and bent with it. Make it 10 to 20 m long, with loops every 2 m or so
  for the curves. The sample is 12 m.
* **Buffer stop** (may be left out): stands at the free ends of railways that have **Buffer
  stops** ticked. Draw it standing on the end of a track that comes from -Y and ends at Y = 0,
  on the rails at the height of the track part. Without it the editor makes its own buffer stop.
* **Level crossing** (may be left out): laid on the track where a road crosses the railway,
  stretched along the track to the width of the road. The track keeps its height there, as at
  real crossings: the editor brings the road up to the rails, level to 1.15 m outside the rails
  (1.9 m from the middle of a standard track) and down from there at a gentle slope (7 %). Draw
  the crossing like a track, with the ground at Z = 0: boards between the rails and beside them,
  as high as the tops of the rails, with gaps for the wheels, out to 1.15 m outside the rails.
  The rails and sleepers come from the track part, so leave them out. Without it the editor lays
  concrete or timber slabs.
* **Track on bridges** (may be left out): the track as it lies on the deck of a bridge or the
  floor of a tunnel: sleepers and rails without ballast, drawn with the deck at Z = 0. Without it
  the editor lays its own sleepers and rails there.

At a switch, where one track leaves another, the leaving track sets off along the line and is
laid a little lower where the two overlap, so their rails meet. The sleepers of the line stay as
they are; draw them long enough for a few centimetres of gap at each end.

The window shows the kit as a short railway with a switch, a level crossing and buffer stops, the
way the generator lays it.

## Underground parts

An underground kit lays caves, mine adits, bunkers or sewers along a polyline with the **Underground
passage** generator (see [Generators](generators.md)). Model parts the same way as a tunnel (floor
at Z = 0, `LB`/`PB`/`LE`/`PE` marking the start and end of the floor, `roadway` for the walkable
floor and `UCX_` convex parts for the hollow walls, floor and roof):

* **Corridor** (needed): a segment of passage (8–12 m long) tiled and bent along the polyline.
* **Portal** (may be left out): the entrance mouth placed where an open end emerges from a hillside.
* **End cap** (may be left out): a dead-end wall, bulkhead or rockfall placed at closed ends.

## Names of meshes

| Name | What it does |
| --- | --- |
| `roadway` (anywhere in the name) | What is driven and walked on: the road and the walkways. Not drawn. Without it, the drawn faces that look up are used. |
| `UCX_...` | Collision: each separate piece of such a mesh is one closed convex part. Without them, the editor makes convex parts from the drawn meshes, cutting bent or hollow pieces into several. |
| `..._LOD1`, `..._LOD2` | Simpler looks for further away. Without them, the editor makes **Further LODs** by simplifying the closest one. |
| an empty (no mesh) | A memory point of the model, such as `LB`, `PB`, `LE`, `PE`, and `LC`, `PC` on a pylon. |
| anything else | Drawn in the closest LOD. |

### Collision

Your own `UCX_` meshes give the best collision:

* Make each one a **closed convex** piece: a box, a wedge, an octagonal column. A hollow or bent
  shape (an arch, a U) must be cut into several.
* **Cut them every 4 to 5 m along the road.** On a curve each piece is made again from its corners;
  a long piece would cut across the inside of the curve.
* Railings need collision too: a thin box along each one keeps players and cars on the bridge.
* A tunnel vault is a row of curved pieces: the samples cut it into six sectors in each 4 m.

## Materials and textures

Use a Principled BSDF (Blender) or any PBR material (glTF, FBX from Substance or Unreal). The
editor makes the game's textures and a `Super` material (`.rvmat`) from it:

| Your material | Game texture |
| --- | --- |
| Base colour (with alpha, if some of it can be seen through) | `_co` (`_ca`) |
| Normal map | `_nohq` |
| Roughness and metallic | `_smdi` (shine and glossiness) |
| Ambient occlusion | `_as` |

* Normal maps are taken as OpenGL has them (Blender, glTF, Substance's OpenGL export). For
  DirectX ones (Unreal) tick **Normal maps made for DirectX (Unreal)** in the kit window.
* Pictures become a power of two on each side, no more than 4096. 1024 to 2048 for a few metres
  of surface is plenty.
* A material without pictures becomes a plain colour, which is fine for metal railings.
* Give the same material to every part that uses it: the kit keeps its textures once.
* Map the textures by world size (box projection), so they keep their size when the part is
  stretched a little.

## How much detail

A bridge lays the same span many times, and a tunnel the same tube, so keep them light: a few
thousand triangles for a span or a tube, and a `_LOD1` with about half of them. Round shapes need
fewer sides than you think at the distance a bridge is seen from; the sample columns have eight.

## Saving the files

* **glTF** (`.glb`, or `.gltf` with its `.bin` and pictures) is the best: it is always in metres,
  and it keeps the PBR material with its pictures. In Blender: *File > Export > glTF 2.0*, with
  *Apply Modifiers* on.
* **FBX** and **OBJ** work too. The editor reads FBX in its own units and axes; check the length
  and width the kit window shows.
* **P3D** as Object Builder saves it (MLOD) works when you already have the model. Its LODs and
  properties are kept and only what is missing is added; its textures and `.rvmat` files are read
  from the work drive and copied into the kit. A binarised P3D (ODOL) cannot be used.

## Signs with your own textures

A style of the [place-name signs](shapes.md#place-name-signs) is a kit too, but it needs no models:
the editor makes the board and the posts, and writes the name on them. Open **Key points >
Place-name signs > Own style > New...**, or **New sign style...** in the content browser, and choose
the pictures under **Pictures**. All of them are optional:

| Picture | What it is for |
| --- | --- |
| **Front** | The board. The name is written over it, and the border too when it has a width. |
| **Front for those who leave** | The same board with your own bar. What differs from the front lies over the name. Without it the bar is drawn in the colour you choose. |
| **Back** | The back of the board, as you see it from behind. |
| **Posts** | Goes once round a post; its height is one metre of the post. |
| **Normal map of the front** | OpenGL, as Blender makes it, or tick **Normal maps made for DirectX (Unreal)**. |

Pictures can be PNG, TGA, JPG, BMP, TIF or PAA. Make the board about as wide for its height as the
sign will be: a front of 1024 × 256 is right for a board four times as long as it is high. A longer
board stretches it. Sides are changed to the nearest powers of two, up to 1024. **Thickness**,
**Thickness of the posts** and **Square posts** turn sheet metal on pipes into planks on timber.
**Wear** takes only the paint of the name and the border off a board with a picture; the dirt and
rust of the board itself belong in the picture.

There is a sample in [`samples/kits/sign`](https://github.com/MrKamil404/DZWorldEditor/tree/main/samples/kits/sign): a village sign of old planks. Add
`village-sign-of-planks.dzkit` with **Make a kit > Import kits...** or drop it on the editor's window,
then choose it as the **Look** of the signs. Its pictures lie beside it, to paint over and to choose
in a style of your own.

The project keeps a copy of the kit its signs with pictures are made of, so they are made the same
on the computers of your team.

## Sharing kits

A kit is one file (`.dzkit`) with its models, textures and settings. To give a kit to someone,
select it in the content browser (**Library > Presets**) and choose **Export...** in its
right-click menu, or press **Export...** in the kit window. They add it with **Make a kit >
Import kits...**, or by dropping the `.dzkit` files on the editor's window. The kit is then in
their library, ready for their bridges, tunnels and railways.

Kits, like presets, can be put into folders of **Library > Presets**: drag them onto a folder, or
choose **Move to library folder** in their right-click menu. Forest presets of the library go
into folders the same way.

## Checking a kit

The kit window tells you what it made of your files:

* **Road ... m wide at a height of ... m** and **Span ... m long**: check that they are what you
  modelled. A wrong width or height means the empties or the roadway are not where you think.
* The lines under them list what it had to make up (collision, road ends, LODs) and what looks wrong (the
  size). With the sample files there are none.
* The preview shows a short bridge over a dip, a short tunnel, or a short railway, laid the way the
  generator lays them.

Then give the kit to a bridge or tunnel on a curved road, or to a curved railway over hills, look
at it from below and from inside, and **Build** (`F7`).

[Back to the guide](guide.md)
