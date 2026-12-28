# Roads

![Drawing roads](screenshots/roads.jpg)

![The Roads panel: new road, road type, route settings and roundabouts](screenshots/roads-panel.jpg)

* **Road** lays a road or a railway of the chosen type. Clicks set the points (**Points**), the road
  follows the pointer (**Live**), or it is laid one part at a time (**Piece by piece**: Space lays the
  part, Z and X choose another, S curves to the other side).
* Every vanilla road type of Chernarus, Livonia, Sakhal and Takistan is available, and crossroads
  (`kr_*`): a road begun or ended at a free arm of a crossroad starts from that arm.
* **Roundabout** places a round roundabout of the given diameter.
* **Route across terrain** finds a path over the hills, avoiding the **forbidden areas** (shapes).
* **Grade the terrain under the road** with width, shoulder, embankments and cuttings, ditches and
  the greatest climb. Roads keep their bridges, and where a road crosses a railway the track gets a
  level crossing.
* **Objects** places objects along a line (fences, walls), **Line** draws a plain line, and **Edit
  routes** moves the points of existing roads.
* **Join to a road** (Edit routes, with a road selected) makes one road of two. Click it, then the end
  of the other road, marked with a blue ring. The end pieces between them go and the gap is laid with
  pieces of the road; a few pieces next to it may be laid again so that it closes. Both roads must be
  of the same type, and their ends should point roughly towards each other. Railways cannot be joined
  this way.

![A stone bridge over a river, selected: its model, position and layer in the Details](screenshots/bridge-selected.jpg)

## A network of roads

The **Road network** generator (in **Built-in > Generators**) joins the cities, towns, villages and
hamlets of a map with roads. It knows the places of the
[settlement network](generators.md#settlement-network), the towns you put on the map yourself and
the roads that are there already.

* **Main roads** run between towns, **local roads** go to villages and **tracks** to hamlets. Each
  kind has its own road type, steepest climb, tightest curve, earthworks, and longest bridge and
  tunnel.
* **Made as** says for each kind whether it is a generated road or made of the parts of the game.
  Roads of game parts cross valleys on generated bridges and go through hills in
  generated tunnels too, unless you tick **Bridges of the game on roads of game parts**.
* **Longest way round** says when two places get a road of their own although they are joined
  already. **Shared roads** makes roads run together and branch, or go straight. **Roads out of the
  map** run on to its edge.
* The network is drawn on the map before it is made. Click a road, there or in the list, to leave it
  out or bring it back; the list also changes its kind. **Add** joins two places you click.

Generate lays all the roads at once and levels the ground under them, at least 12 m wide. Run the
towns afterwards, or again: their houses then stand along these roads.

### Motorways

Switch on **Lay a motorway** in the **Motorways** group of a road network. The motorway crosses the
map past the biggest towns. It has two carriageways of two lanes, each one way, with a green strip
between them and crash barriers in the middle and on high banks.

* Other roads go over it on viaducts. Nothing crosses it on the level.
* Towns of the size set in **Interchanges at**, and bigger ones, get an interchange: a viaduct with
  four slip roads. Elsewhere roads only go over the motorway.
* **Made as** parts of the game lays the carriageways of game parts. What the game has no parts for,
  the viaducts and slip roads, is generated.

To draw a motorway yourself, choose **Motorway** in the Roads panel. It is there for classic and for
generated roads. Click its points as for any road; both carriageways are laid at once, and are
edited and deleted together. A generated road drawn across a motorway goes over it on a viaduct.
Tick **Interchange at motorways** and it gets the four slip roads too. Classic roads drawn by hand
across a motorway, and motorways drawn across roads that are there, get no viaduct.

## Generated roads (experimental)

![Generated roads of a test island seen from above: the Generated roads panel, and the points of the roads](screenshots/generated-roads.jpg)

![Generated roads winding over hills, with a road running into a tunnel](screenshots/generated-switchbacks.jpg)

![A generated road ends at a tunnel portal in a hillside](screenshots/generated-road-hill.jpg)

![Inside the portal: the tunnel mouth of a generated road, with its walls and road surface](screenshots/generated-tunnel.jpg)

![Bridges of generated roads over a gorge with a lake, seen from above: the roads, their points and the junctions](screenshots/generated-bridges-top.jpg)

![A generated road on a long bridge across the gorge, on piers](screenshots/generated-bridge-gorge.jpg)

![The piers of a generated bridge standing in the water](screenshots/generated-bridge-piers.jpg)

![Two generated bridges side by side, with the guard rail of one of them](screenshots/generated-bridge-deck.jpg)

With **Edit > Settings > General > Show experimental features** on, the top of the Roads panel has
two choices: **Classic roads** (everything above) and **Generated roads**. Both can be used on the
same map. The choice is also there without that setting on a map that has generated roads, such as
those of a road network or the planner, so that you can change them.

Generated roads are not made of the game's fixed parts. The editor makes its own road models, so a
road follows any curve and roads meet at any angle.

* **New road** works as for classic roads: click the points of the road, Enter finishes it,
  Backspace takes the last point back, Esc cancels, and the angle snap key keeps whole angle steps.
  The road bends smoothly through the points. A point put on another road or on one of its points
  joins the road there; where three or more roads meet, a junction is made with rounded corners.
* Two ways to draw it, as for classic roads. **Live** shows the road as it will be while you draw
  it. **By points** lays it when you press Enter, and puts bridges where the line meets a gorge or
  water. With **Route across terrain** on, the road is found through the clicked points instead:
  within the steepest grade, round water and forbidden areas, with the same **Route settings** as
  classic roads. It joins the roads it crosses. The road found gets points of its own and is edited
  like any other.
* **Edit routes** works as for classic routes: click a road to select it, drag its points, the +
  in its middle adds a point, Ctrl+click beyond an end goes on from it, Delete or Backspace removes
  the marked point (or the road when no point is marked). The selected road's type can be changed.
  Click a junction's point to set its **Corner radius** (for all its corners, or for each one on its
  own) and the lines where its roads enter. At any other point, **Bend** sets how wide the road bends.
* A click on a generated road with the **Select** tool shows it in the Details, with **Edit route**
  and **Delete route**.
* **Several roads at once**: Shift+click adds a road to the selected ones, or takes it out. With a
  double click it adds the road from junction to junction. The road type, the railway settings, the
  terrain under the road and deleting then work on all of them.
* **Several points at once**: Shift+click marks more points, and so does a box drawn from an empty
  place. A double click on a road (or **Select the whole road**) selects it from junction to
  junction. Moving, raising and deleting then work on all of it.
* **Raising a road**: drag the green arrows over a marked point up or down in the 3D view, or set
  **Raised by**. The terrain under the road goes with it and comes down to the next points. Use it
  for a gentler way onto a bridge or into a tunnel.
* The road type (asf1, asf2, grav...) gives the width, the texture, the sound and grip of the
  surface and how the in-game map shows the road, all taken from the game's own road parts.
* A junction is built as a single seamless surface with one composite texture (colour, normal and
  specular maps) made from the game's own road textures, instead of many stacked layers. The widest
  through road leads (with paved roads taking priority over gravel and dirt); when a road of its
  type goes on straight across (turning up to 45 degrees), it runs through the junction as one road
  with its centre line. Same-type side roads and Y junctions blend smoothly into seamless,
  stripe-free asphalt paving. Side roads of another paved type (`asf3` into `asf1`, `city` into
  `asf2`) carry their own paving up to the main carriageway edge and meet it along a worn asphalt
  seam, while gravel and dirt roads spill organically onto the asphalt edge with wheel tracks. One
  continuous outer shoulder runs round every rounded corner, matching the roads on both sides.
  The junction looks the same in the game as in the editor.
* **Road catalog** (right-click any road in the Content Browser, or click **Road catalog...** while editing a road or junction):
  * **Roads**: add new custom road types (or customize an existing road type's generated look: width, texture repeat, paved/unpaved, in-game map kind, roadway surface, texture from `P:` or an imported picture, and `.rvmat` material) as well as manage classic 3D road parts. Custom roads work directly in **Generated roads** (including junctions, bridges, tunnels, terrain grading and Build) and in **Classic roads** once 3D parts are added.
  * **Road decals & markings**: manage custom road decals (imported pictures or `.p3d`/`.paa`/image files from `P:`) and browse existing game road decals on `P:` with live thumbnails.
  * **Junction lines**: add custom junction entry lines from pictures or work drive textures with configurable thickness and tiling.
  * **Road signs**: manage custom `.p3d` road sign models (from `P:` or the Content Browser) and browse all game traffic signs with 3D model thumbnails.
* For each junction, choose the line painted where each road enters from a visual picker with previews: none, a stop line (P-12),
  a give-way line of triangles (P-13), blocks (P-14), or any custom line added in the **Road catalog**. It covers the incoming lane (the right
  half, as traffic keeps right) from the middle line to the edge of the paving where it lies, also
  where the rounded corner makes the road wider, and lies along the edge of the road it enters,
  also when the roads meet at an angle. **Distance from the edge** moves it back from that edge, **Angle** turns it,
  **Sideways** moves it along itself, **Length** makes it longer or shorter (0 is the whole incoming
  lane) and **Thickness** makes it thicker or thinner. Triangles and blocks keep their size: a longer
  give-way line gets more of them.
* **Signs where the roads come in**: click any node of the roads and add signs to each road that
  comes to it: give way (A-7), stop (B-20), priority road (D-1) and its end (D-2), crossroads with a
  minor road (A-6a) and more, all the game's own models, or the model chosen in the Content
  Browser. A sign stands on the right of the coming driver (or on the left), beside the road and
  off the junction's paving, facing the driver. **Before the line** moves it back along the road
  (it follows the road's bends), **Beside the road** further out, **Turn** turns it. Signs move with
  the roads and go into the map at Build as objects of their models.
* **Markings on the road**: select a road and add markings anywhere along it from a visual picker with
  live previews: built-in arrows (straight on, left, right, straight on or left, straight on or right),
  a pedestrian crossing (P-10), a solid (P-2) or dashed (P-1) line, custom decals from the **Road
  catalog**, existing game decals on `P:` (`dz\structures\roads\decals`), any `.p3d`/`.paa`/image
  file from the work drive, or a picture of one's own (PAA, PNG, JPG, TGA or BMP).
  **Along the road** and **From the middle** place it (to the right is positive, as the road was
  drawn), **Angle** turns it, **Width** and **Length** size it (a width of 0 is the road's paved
  width). Markings bend with the road. A crossing that is made wider and a dashed line that is made
  longer get more stripes and dashes, not stretched ones. The paint of lines, arrows and crossings is
  old and worn, as on the game's own roads; pictures of one's own stay as they are.
* A picture of one's own is taken into the project (the `pictures` folder beside `project.dzwe`),
  wherever the file was: it goes with the project, its backups and [team work](team-work.md), and
  Build packs it into the map. The same picture taken twice is kept once.
* **Terrain under the road**: as under classic roads. Switch it on for new roads, or for the
  selected road up to the junctions at its ends, and set the width, the embankments and cuttings,
  the ditches, the height smoothing, the steepest climb and how much the road is raised. Roads meet
  at one height at their junctions. The ground follows the roads and your sculpting by itself. The
  ground under bridges and over tunnels stays as it is. Nothing is burned into your sculpted terrain:
  each road is listed among the **Terrain modifiers** in the Outliner, where it can be switched off
  or taken away.
* **Generators** (fences, roadsides, tree alleys, wrecks...) work on these roads as on classic ones:
  drop one on a road, or choose the road in the generator's **Works on**. They leave out bridges
  and tunnels.
* Baking objects into the satellite takes these roads too with **Road parts too** ticked, and painting
  the surface under objects with **Under road parts** ticked.
* **Bridges**: select a road and set **The road runs** to **On a bridge**. The deck runs level or in
  an even slope from one end to the other while the ground falls away under it, so put the road's
  points on the banks. Kinds: beams, arches, steel girders, steel truss and wooden, all made with
  the game's own textures. Set the **Material**, the **Railing** (or none), the distance **Between
  piers**, the **Rise** of its middle (for a road over another road), **Walkways** on both sides,
  how low it must be to be **Solid below**, and whether it has a **Surface of its own** (planks,
  stone or concrete) instead of the road's.
![The Bridge kit window: the parts, what the bridge is driven on like, and a preview](screenshots/kit-bridge.jpg)

* **Bridge kits** make bridges of your own models. Open **New bridge kit...** (in the **Kind** list of
  a bridge, or **Make a kit > Bridge...** in the right-click menu of the content browser under
  **Built-in > Presets > Bridges** or **Library > Presets**) and choose an FBX, OBJ, glTF or P3D file for each part:
  * **Span**: a length of bridge with its road on top, laid along the road. Spans are laid one
    after another, stretched a little so a whole number of them fills the bridge, and bent with
    the road. The ends of its road say how long, wide and high it is.
  * **End of the bridge** (may be left out): where the bridge meets the bank, its start on the bank
    and its end where the first span begins. One is laid at each end, the far one turned round.
  * **Pier** (may be left out): drawn under the span, as it stands under it. One stands where two
    spans meet, and its lower two thirds reach down to the ground. Piers keep off roads below.
  * **Pylon** (may be left out): makes a bridge that hangs from cables. Two pylons stand on the
    bridge, where **Pylons at** says (in hundredths of its length from each end), and the editor
    hangs the main cables between them, down to blocks past both ends, with hangers to the road.
    Set their material with **Cables**. See [Bridges hanging from cables](model-kits.md#bridges-hanging-from-cables).

  The editor makes the P3D models itself: the LODs, the collision (one convex part for each
  piece, or your `UCX_` meshes), what is driven on (faces looking up, or a mesh named `roadway`),
  the ends of the road (or your empties `LB`, `PB`, `LE` and `PE`) and the textures with their
  `.rvmat`. Meshes ending in `_LOD1`, `_LOD2` are further LODs; without them simpler ones are made.
  How to model the parts, with sample files: [Making models for kits](model-kits.md).
  A P3D must be as Object Builder saves it (MLOD); a binarised one (ODOL) is refused. Its LODs,
  selections and named properties are kept as they are, and only what a part needs and it lacks is
  added (a geometry LOD, view and fire geometry, the roadway, the road ends). Its textures and
  `.rvmat` files are read from the work drive and copied into the kit; those of the game (`dz\...`)
  stay as they are. A P3D of the work drive can also start a kit: right-click it in the content
  browser and choose **Make a kit**.
  The file is read in metres. If the model was made smaller or bigger (game tiles often have
  1 unit to a tile), set its **Scale**: the window warns when the road of the span comes out
  narrower than 2.5 m or wider than 40 m, or the tube lower than 3.5 m, and says what to set.
  Set what it is **Driven on like** and **Bullets stopped like**. The window shows
  the kit as a short bridge over a dip while you change it, and lists what it made up or left out.
  **Save to the library** keeps the kit for all your projects. When a bridge takes it, the kit is
  copied into the project (folder `kits`), so it goes with backups, team work and Build. The kits
  of the library are also listed under **Library > Presets**. The road of a part is made as wide as
  the paved road; walkways and railings beside it keep their size and move out with the
  **Walkways** of the bridge. The road's own surface is laid over the kit's road, with kerbs when
  it has **Walkways**; tick **Surface of its own** to show the road surface of the kit's models
  instead. Older versions of the editor show such a bridge as one of beams.
* **Tunnels**: set **The road runs** to **Through a tunnel** and put the ends of the road at the
  foot of the hill, on both sides. Kinds: vaulted, rectangular and round. Set the **Walls**, the
  **Entrance** (wall, stepped wall or frame) and its material, the **Height**, **Walkways**, the
  **Dip** of its middle and **Lamps every** so many metres. With **Dug into the slope** the road
  goes into the hill between walls, and the tunnel begins where there is enough earth over it. The
  terrain holes are made by themselves, and the ground round the entrance is put back and painted
  like the surfaces there. No grass grows on that part. They follow the road and the terrain, and
  holes painted by hand stay as they are.
* **Tunnel kits** make tunnels of your own models, the same way as bridge kits. Open **New tunnel
  kit...** (in the **Kind** list of a tunnel, or **Make a kit > Tunnel...** in the right-click menu of
  the content browser under **Built-in > Presets > Tunnels** or **Library > Presets**) and choose a file for each part:
  * **Tube**: a length of tunnel with its road inside, laid along the road. Tubes are laid one
    after another through the hill, stretched so a whole number of them fills the tunnel, and bent
    with the road. Of the faces looking up, the lowest big one is its road, not the roof over it.
  * **Portal** (may be left out): the entrance, its start outside and its end where the first tube
    begins. One is laid at each end, the far one turned round. Without it the tunnel gets an
    **Entrance** wall of its own there.

  The outline of the tube, seen along the road, says where the terrain is taken out and where the
  ground is put back round the tunnel, so the holes fit your model. With **Dug into the slope** the
  road still runs between walls of the **Entrance material** up to where the tubes begin. The
  window shows the kit as a short tunnel on flat ground. The road's own surface runs through the
  tubes. The kit's tunnels are buildings to the
  game, like the built-in ones, so rain and sun stay out. Older versions of the editor show such a
  tunnel as a vaulted one.
* Roads joined end to end make one bridge or tunnel and are set together. Markings, signs and
  walkways work on them too.
* Lamps glow but do not light the road. With **Underground trigger** ticked on a tunnel, the editor
  adds underground darkness and transition triggers for it to the project's mission
  (`cfgundergroundtriggers.json`) automatically, keeping manual triggers untouched. If the project
  has no mission yet, the Output Log reminds you to add one. Exposed ground patches around tunnel
  portals bake at full sharpness and scatter surface-matched clutter so grass continues smoothly up
  to the portal.
* After a change the editor makes the models again in the background, so editing goes on
  without waiting: the views show the new ones as soon as they are ready. Only what changed is
  painted again; moving a line or a sign paints nothing. The finished models are saved with the
  project (`road_cache.dzrc`), so reopening the project shows the roads at once without rebuilding
  them. Click **Rebuild roads** (in the Generated roads or Selected road panel) to make them fresh
  on demand; in the **Build** tab, **Rebuild generated roads** chooses whether Build rebuilds them
  fresh or packs the saved models as they are.
* **End pieces**: free road ends (where a road stops without meeting another) automatically get a
  fading end cap whose centre line and paving taper cleanly into the terrain, just like the game's
  `*_6konec` parts, for both vanilla and custom road types.
* **Railways (`Rail_Track*`)**: choosing `Rail_Track` (wooden sleepers), `Rail_TrackE` (concrete
  sleepers) or `Rail_TrackSmall` (narrow gauge) generates full 3D railway track models—ballast
  embankment, sleepers, twin steel rails, walkable gravel roadway and collision—using the game's
  own textures. At road–rail crossings the track keeps its height and the road comes up to the
  rails at a gentle slope, between low walls of the crossing's concrete (or timber), with
  concrete slabs or timber planks over the track as wide as the road's asphalt, and railway
  bridges and tunnels carry sleepers and rails across their decks and floors. Dirt and gravel
  roads come up on a concrete approach instead, and the road ends before it; **Level
  crossings** in the Selected road panel chooses this for each road (Automatic, Concrete
  approach, The road comes up). The game's railway crossing signs (St Andrew's crosses) stand
  on the right of the road before every level crossing by themselves, with the posts 80, 160
  and 240 m before it where the road runs that far; **Railway crossing
  signs** in the same panel turns them off for a road, and a crossing sign you set yourself
  stands alone.
* **Switches**: where railways meet, the two that run on most straight are the line, and the
  others leave it. A leaving track sets off along the line, lies on the line's sleepers while the
  two overlap (the sleepers there are made longer to carry both) and then turns away. A switch
  lever stands beside the line, on the side away from the leaving track.
* **Track kits** make the track of a railway out of your own models. Open **New track kit...** (in
  the **Railway track** list of a selected railway, or **Make a kit > Railway track...** in the
  right-click menu of the content browser under **Built-in > Presets > Railway tracks** or
  **Library > Presets**) and choose a file for each part:
  * **Track**: a length of track with its ballast, drawn with the ground at height 0. Tracks are
    laid one after another, bent with the railway and following the ground.
  * **Buffer stop** (may be left out): stands at free ends of railways with **Buffer stops** ticked.
  * **Level crossing** (may be left out): boards laid on the track where a road crosses the
    railway, as high as the tops of the rails. The editor brings the road up to them.
  * **Track on bridges** (may be left out): the track on bridges and in tunnels, without ballast.

  Parts left out are made by the editor. The kit window shows the rails it found (how far apart,
  how high) and a short railway with a switch, a level crossing and buffer stops. Choose the kit
  in the **Railway track** list of the **Selected road** panel; with several railways selected it
  is given to all of them. How to model the parts: [Track parts](model-kits.md#track-parts).
* **Sharing kits**: a kit is one `.dzkit` file. **Export...** (in the kit window, or the right-click
  menu of a kit in the content browser) saves it to give to others; **Make a kit > Import kits...**,
  or dropping `.dzkit` files on the editor's window, adds them to your library.
* **Auto signs & signals**: open the **Auto signs & signals** section in the Generated Roads panel
  to automatically place priority and give-way/stop signs (with matching entry lines) at road
  junctions, traffic lights (`Misc_TrafficLights`) at larger paved intersections, railway signals
  (`Rail_Signals`) at track switches, and crossing signs, optional barriers and 80 / 160 / 240 m
  advance markers at road–rail crossings. Every slot uses a visual 3D preview picker covering
  built-in presets, vanilla signs on `P:\` and custom `.p3d` models added in **Road catalog > Road
  signs**.
* **Terrain Builder export**: exporting objects (**File > Export**, with **Include generated roads**
  ticked) or **Build > Export with Terrain Builder sources** puts generated roads, bridges, tunnels,
  railways and signs in the `.txt` object list and writes a `.tml` template library ready to import
  into Terrain Builder.
* **Build (F7)** writes the models and the textures made for their junctions, end pieces and markings
  (corners, paving, fading road ends, paint and pictures, each with a material that makes the light
  fall on them as on the roads) into `P:\<map>\generated_roads`,
  `generated_bridges` and `generated_tunnels`, and puts the models into the map, like the game's
  road parts: they lie on the terrain. Each of these folders becomes a PBO of its own. The game
  cannot use a PBO over 2 GB, so a folder that would get near that goes on in another one
  (`generated_roads_2`...).
* **Where the textures come from.** Roads between junctions, railways, signs, bridges and the walls
  of tunnels use the game's own files, named by their path; nothing is copied. The textures of
  junctions, end pieces and markings, and of the ground round tunnels, are made from the game's
  textures and materials: they are changed (cut, scaled, mirrored, evened out, given edges that
  fade out) and packed into your map. The originals belong to Bohemia Interactive and are part of
  the game, under its end user licence. Build writes `NOTICE.txt` beside the new textures, with the
  textures they come from, what was changed and what they may be used for, and packs it into the
  map too. Use them for DayZ only and not for commercial purposes: when you publish the map, say in
  its description where they come from (for example, "Road junction textures are made from DayZ
  textures by Bohemia Interactive, changed"), do not sell the map or access to it, and do not offer
  the textures as your own or under a licence of your own. The editor does not give you any rights
  to them: if you are not sure that you may share them, ask Bohemia Interactive before you publish
  the map.

[Back to the guide](guide.md)
