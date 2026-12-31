# Generators and the Content Browser

![The generator library](screenshots/generators.jpg)

![The Content Browser with scope tabs, map origin filter, and list view](screenshots/content-browser-list.jpg)

The Content Browser at the bottom holds:

* **Work drive**: every model of `P:\`, with thumbnails and a search.
* **Built-in**: generators, object presets, prefabs and modifiers that come with the editor. They
  cannot be changed, only duplicated. Forest presets are in **Built-in > Presets > Forests**, object
  presets (walls and fences with rare damaged pieces, rocks, wrecks, debris, street props) in
  **Built-in > Presets**, and ready-made scenes (*Bus stop*, *Forest camp*, *Hunting post*, *Road
  checkpoint*, *Military outpost*, *Transformer station*) in **Built-in > Prefabs**.
* **Library** (**My library**): your own generators, presets, prefabs and biomes, in folders.
  **Models with a surface** is nested here so you can quickly find models that paint a ground
  surface beneath them. Presets and prefabs
  can be made from objects selected on the map: **Create preset**, **Create forest preset** and
  **Create prefab** in the Select tool (see [Objects](objects.md)). The wand button after the name
  of a preset or a prefab in the Details names it by what its models are.
  To share them, right-click an item (or a folder, or the Library) and choose **Export to a file**.
  This makes a `.dzwelib` file. **Import from a file** adds the contents of such a file as new items,
  next to what you already have. A generator takes the object presets it uses along with it.
* **Project templates** (in the Library): the Terrain Builder template libraries (`.tml`) of the
  project, one folder each. Drag models onto one to add them to its file.
* **My folders**: models and presets you collect yourself.
  It also keeps favourites: shortcuts to folders of the work drive, of the library or of the
  built-in groups, and to generators, prefabs, forest presets, roads, biomes and modifiers.

### Search

Type a few words in the search field above the grid:

* The words can be in any order, and each must be in the name or the folder: `pine big` finds
  `t_PinusSylvestris_big`.
* A word after a minus leaves models out, and a comma stands between alternatives:
  `wreck -boat, barrel` finds wrecks other than boats, and barrels.
* **Everyday words** work in English, Polish, German and Russian, also for the cryptic names of
  the game. `tree`, `drzewo` or `Baum` finds the trees (`t_...`), `bush` or `krzak` the bushes
  (`b_...`), `pine`, `sosna` or `Kiefer` the pines (`PinusSylvestris`), `oak` or `dąb` the oaks
  (`Quercus`), `fence` or `płot` the fences, and so on for the kinds of trees, buildings and
  things. Letters with marks can be typed without them: `dab` is the same as `dąb`.
* The best fits come first: a whole word of the file name, then the start of a word, then a word
  inside another, then only the folder. Among equal fits, models already on the map come first.
* On the work drive the search looks through the whole drive. Models in the open folder come
  first, then those in the template libraries of the project, then those in other folders; the
  line above the grid says how many there are of each.

Above the grid, the scope buttons (`All | P:\ | Lib. | Mine`) narrow the tree on the left. Next to
the search, a list chooses **All models**, **Trees and bushes** or **Other models**, a map origin
filter picks models by DayZ map (Chernarus, Livonia, Sakhal, Nasdara, Mods), and a **Grid / List**
switch toggles between thumbnails and a compact list with full untruncated names and origin badges.
The **proxy** button shows or hides models in folders named `proxy` (in any
case), and those folders in the tree. They hold the small parts that buildings and vehicles place
on themselves, like doors and lights. A `proxy` folder you open yourself always shows what is in
it. The choice is kept for the next start.

#### Where to look

A word with a colon says where to look instead of what to look for. It holds for the whole
search, whatever the commas, and the line above the grid shows it (for example
`32 models found · only in plants`).

| Word | Looks |
| --- | --- |
| `in:plants` | only in folders of the drive whose name starts with `plants`, at any depth (`DZ\plants`, `DZ\plants_bliss`) |
| `in:balticrus\structures` | only in folders from the top of the drive that start like this (`/` works too) |
| `in:dz\plants\` | only in this folder and the folders inside it: with a `\` at the end, `DZ\plants_bliss` is left out |
| `in:templates` | only in the Terrain Builder template libraries of the project; `in:templates:trees` in those whose name starts with `trees` |
| `in:my:Trees` | only in your folder `Trees` and the folders inside it; `in:my` in all your folders |
| `-in:dz\gear` | anywhere but there |
| `generator:forest` | only the models a generator places: one of the library, a built-in one or one on the map |
| `preset:`, `prefab:`, `biome:` | the same for object presets, prefabs and biomes: `prefab:camp`, `biome:taiga` |
| `-generator:...` | all models but those (also `-preset:`, `-prefab:`, `-biome:`) |
| `used:` | only models already on the map; `-used:` only those that are not |

* Several `in:` words look in any of their places: `in:plants in:rocks stone`.
* Without other words, a place shows all its models: `in:templates`, `generator:forest`.
* A name fits by a word it starts with, in English and in the language of the editor
  (`prefab:camp` and `prefab:obóz`), and letters with marks can be typed without them. For a
  name of several words, type one of them or put `_` for the spaces (`generator:mixed_forest`).
* This keeps a search short when the work drive holds much more than the map uses: open the
  **Project templates**, or type `in:templates`, to look only at the models of the map's libraries.

**Suggestions.** While you type such a word, a list under the search field (or above it, near the
bottom of the window) suggests how to end it:

* the words themselves: `gen` suggests `generator:`, `in` suggests `in:`;
* after `in:`, the template libraries, your folders and the folders of the drive; a folder of the
  drive is put with a `\` at the end, for only that folder;
* after `generator:`, `preset:`, `prefab:` and `biome:`, their names.

Choose with the arrow keys and take it with **Tab** or **Enter**, or click it. **Esc** hides the list.

The same words, also those with a colon, work in **Find objects** (Ctrl+Shift+F) and in the models
of **All commands** (F1): `generator:forest` there finds the objects of the map whose model that
generator places.

### Favourites in My folders

A shortcut only points to a folder or an item. It does not copy anything, and removing it does
not delete what it leads to.

* To keep a folder, right-click it (in the tree on the left or in the grid) and choose
  **Add to My folders**, or open it and click the star next to the **Up** button. The star turns
  gold when the folder is already in My folders.
* To keep an item, right-click it and choose **Add to folder**.
* You can also drag folders and items onto **My folders** or onto one of your folders.
* Choose **My folders** at the top of the menu to keep the shortcut at the top, or pick one of
  your folders. Shortcuts to folders show in the tree under the folder they are in, with an arrow.
* Drag a shortcut, model or preset from one of your folders to another to move it there. Hold
  **Ctrl** while dropping to keep it in both.
* Right-click a shortcut and choose **Remove from this folder** to take it away.

Shortcuts are saved with your library, so they are there in every project. A shortcut whose
folder or item is gone (for example a deleted library folder) is not shown.

A generator is dropped on a shape, a road or the map (or select the shape first and double-click
the generator). It appears in the outliner, where its settings can be changed and it can be run
again.

Every field that holds a model or a preset (in generators, the Place tool, rows of walls and
fences, the bridge model) looks the same: a picture on the left, larger under the pointer, then
the name or a list with a search field, and three small buttons under it: take the one selected in
the Content Browser, show it in the Content Browser, and clear. Drop a model or a preset from the
Content Browser on the picture to use it. The list of forest presets says where each comes from:
this generator, the library, an object preset, or the built-in group.

![A forest generator and its settings in the Details](screenshots/forest.jpg)

To plant a forest by hand instead, use the brush of the **Forest** tab (key `5`): it has the same
options as the forest generator, and the tab also lists the forest generators of the map and the
forest presets to drag onto a shape. See [Forest](objects.md#forest).

The Forest generator can grow rings of other presets behind its edge, see
[Forest edge](objects.md#forest).

The rules of Surface painting, the Scatter generator and the Forest generator have **More
conditions** besides height and slope: hollows and ridges (how far the ground lies below the ground
round it), wetness (where water runs and gathers), and the distance to water and to roads, each with
ragged edges if wanted. Moss in wet hollows, reeds along the water, dry grass on the crests, verges
by the roads. Surface painting also has **Biome presets**: the surfaces of one of the
[biomes](#biomes) as rules, matched to your layers, with missing layers of the game added if you want.

### Running several generators

**Generate** can be pressed while another generator, a build or an import is running. The generator
then waits and starts by itself when the work before it is done, with the settings it has by then.
**Waiting** in the status bar shows how many are waiting. Click it for the list in the order they
run; the X takes one out. **Cancel** stops the current task and empties the queue. A
cancelled generator changes nothing on the map. One that writes models to the work drive (water,
snow, underground, Biomes) first comes to a safe end; the status bar shows **Stopping** meanwhile.

## Biomes

![The Biomes generator shows where each biome goes before anything is made. The orange shape has a biome of its own](screenshots/biomes.jpg)

![The same map made: forest of Chernarus, dry steppe and winter on the heights](screenshots/biomes-map.jpg)

The **Biomes** generator divides the map between biomes, such as a winter forest, a desert or a
swamp, and makes the ground, forests, rocks and satellite of each, so that they fit together. It is
in **Built-in > Generators**.

**The whole map.** Drop it on the map. The biomes are laid out by the climate: it is colder high up
and on the cold side of the map, and wetter in valleys and near water. **Show the biomes on the
map** colours the map before anything is made, and each biome shows the part of the land it gets.
Press **Generate** when you like it.

**Your own areas.** Draw a polygon and give it a biome: drag a biome from **Built-in > Presets >
Biomes** onto it, choose **Biome** in the Details of the shape, or select shapes and click **Give it
to the selected shapes** under a biome. A shape with a biome always gets that one, whatever the
climate. Where shapes lie on each other, the smallest wins. **Shape layer** gives a biome to all
polygons of a layer. With **Share** at 0 a biome is only made in its shapes.

**One area only.** Dropped on a polygon of a map without a Biomes generator of its own, a biome or
the generator fills that polygon and leaves the rest of the map as it is.

| Settings | |
| --- | --- |
| What to make | Surface mask, forests and bushes, rocks and stones, satellite image, ponds and lakes, streams and rivers. Switch off what you do not want; what an earlier run made of it goes |
| Keep the water that was made | Running the generator again leaves its rivers and lakes where they are, whatever was built since. The planner switches it on |
| Ponds and lakes | How many in a square kilometre, their length from and to, how many of them are large lakes, how much longer than wide they may be and how uneven the shore is. They go only where the ground under them slopes less than **Steepest ground °**, low places first, and keep **Distance m** from each other and from roads and buildings. **In hollows** sets what share of them fill the natural hollows of the ground first, shaped by where the water would stand; streams run into them and out again, and the rest go on flat, low land. The water is the model of the **Pond** generator and **Modify the terrain** digs the basin, so they reach the game on Build. Each biome sets how many ponds it has and the look of their water in **Edit the biome**: the Swamp has three times as many, the Desert almost none, and the cold biomes have ice. The satellite shows their water, and no tree or rock stands in them. **Bed and shore**, **Stones along the water** and **Reeds and bushes at the water** work as in the Pond generator |
| Streams and rivers | Streams where water gathers on the terrain, found as the **River** generator finds them on an area (see below), with its water, bed and banks. Only streams that reach the sea or run into another stream that does are made. Each biome sets how wide its streams are in **Edit the biome**: 0 for none (the Desert has none), 2 twice as wide. In the cold biomes whose ponds are ice the streams are frozen too. No tree or rock stands in them |
| Biomes | Which biomes there are and the share of each. **Edit the biome** changes its climate, surfaces, forests and stones |
| Climate | Temperature at the sea, how much colder it gets higher up and on one side, how wet the map is. **Rain shadow** shares out the rain by the wind (**Wind from °**) and the hills: slopes facing the wind are wetter, the land behind the ranges drier; 0 gives even rain. **Keep the shares** gives every biome its part of the land; without it only the climate decides |
| Regions and borders | Size of the regions, the smallest one, and how wide, ragged and patchy the borders are. A stray patch of one biome in another that would bring more surfaces to a texture tile than the game allows goes to the biome round it, whole, so the limit does not cut it along the edge of the tile. Patches larger than the smallest region, and shapes you gave a biome, stay |
| Forests, rocks | How much forest and how many rocks, size of woods and clearings, bushes along the edge. Under each tree the mask gets the surface you chose for its model in the asset browser, else the **Ground under the trees** of its forest, which fits the climate of the biome (snowy forest floor in winter, the birch floor of Sakhal). The floor under trees is kept first when a tile has more surfaces than the game allows, so the satellite draws the forest there too. A forest without ground under the trees gets only the surfaces you chose |
| Coast and beaches | **Paint beaches** paints a beach surface along the sea, up to **Beach height above sea m** and only where the ground is not steeper than **Steepest beach °**, with a ragged upper edge (**Ragged edge m**). **Beach surface** picks the layer; else each biome uses its own. No plants grow on the beach, and **Keep trees from sea m** keeps trees and bushes away from the water. **Place beach objects** adds small coastal stones, driftwood, reeds or sea ice, coastal shrubs, and optional rare boats and buoys in natural height bands along the shore: choose **By biome** (with per-biome **Beach style** in **Edit the biome**), a map style (**Chernarus**, **Livonia**, **Sakhal**, **Sakhal (volcanic)**, **Takistan (Nasdara)**), or **Custom** to pick your own presets. Thirteen ready coastal presets are in **Content Browser > Built-in > Presets > Beaches and coast** |
| What is there already | Distance from roads, buildings and other objects. Your own trees and rocks stay; **Replace the trees and bushes there** and **Replace the rocks there** take them away until the generator is deleted. **Nothing grows on** keeps trees, rocks and ponds off the polygons of the shape layers you choose, such as fields |
| Satellite | The same settings as [Satellite from the mask](satellite.md). Each biome can have a **Satellite style** of its own in **Edit the biome**; the others take the style chosen here. Central Europe comes with Chernarus, Summer countryside with Livonia, and Arctic and volcanic, Winter forest, Taiga and First snow with Sakhal. **Dry grass** in **Edit the biome** turns the grass of these styles to straw. Where two styles meet, they mix in a narrow, ragged band. On shapes the satellite fades into the image round them over half the **Width of the border m**, as one biome into another |

**See the water first.** **Show the rivers and lakes on the map**, under **Rivers and lakes on the
map**, draws the rivers, lakes and ponds as they would be made, before anything is made. To leave
one out, click it on the map or untick it in the list; do the same again to bring it back. Point at
one to see what it is. Clicks work with the Select tool and while editing shapes, roads or key
points, also where objects stand on the water. To select those objects, hold **Shift** or draw a box. The list
has the largest first, and the button beside each takes the camera to it. Blue ones are made, red
ones are off. A stream that runs into a river that is off is not made either and is drawn orange.
The place of a water that is off stays land, and the others do not move. What is off is saved with
the project and can be undone. When you change the settings or the terrain so much that a water goes
elsewhere, it is made there again. Press **Generate** to apply the changes to a map already made.
There are no rivers where no valley leads down to the sea.

There are twelve biomes: Central Europe (Chernarus), Summer countryside (Livonia), Arctic and
volcanic (Sakhal), Desert and steppe (Takistan), Alpine mountains, Winter forest, Taiga in late
autumn, Dry steppe, Dry steppe (Chernarus and Livonia), Mediterranean coast, Swamp and First snow
(early winter). The two dry steppes look like a real one: dry grass with patches of bare soil, no
trees on the flat land, woods only in the ravines and along the water. **Dry steppe** uses the files
of Nasdara and suits a warmer map; the other needs only those of Chernarus and Livonia. In the Alpine
mountains and on Sakhal the plants change with height, so they need a map with hills. **Fit the heights
to the map** moves these belts and the snow up or down with the highest point of the map; without it
they stay at the heights written in each biome, made for land up to 400 m above the sea. It is on in
new generators and off in those of older projects. First snow sits
between Central Europe and the Winter forest: brown grass with thin snow in patches and in
hollows, whole snow only on the heights, dark spruces below and snowy ones above. **Save as my biome** keeps a changed one in your library. It is then in the Content Browser next to the others and goes into `.dzwelib` files. Duplicating a built-in biome or clicking **Edit** on a saved library biome opens its full biome editor in **Details**.

Good to know:

* The biomes use surfaces and plants of the game. Surfaces the project does not have are offered
  before the first run.
* Running it again replaces what it made before, and one undo takes a whole run back.
* One generator plants up to 4.8 million trees and bushes. On a very large map the forests get
  thinner to stay under that; the panel says so.
* The game draws up to six surfaces on a texture tile. **Free surfaces per tile** (2 by default)
  leaves slots free on every tile for hand painting, so with the limit at 6 the generator uses at
  most 4 surfaces per tile. Where several biomes meet on one tile, water beds stay first, then
  forest floors and the main surface of each biome, then water banks, and secondary detail
  surfaces drop first with softened edges.
* The weather and temperature of the server do not change with the biome: the game has one climate
  for the whole map.
* On a map of the game only the forests and rocks are made.

## Villages, towns and cities

**Hamlet**, **Village**, **Small town** and **City** (in **Built-in > Generators**) build a whole
place at once: streets, buildings, plots with fences, yards and what stands along the streets.
How far houses stand from the road, how the streets branch and which side of a building looks at
the road were measured on Chernarus, Livonia and Sakhal.

![A small town made by the generator: the square with a church, the main street and side streets](screenshots/gen-town.jpg)

Drop one on the map and press **Generate**. It fills a circle round the point; the rings show its
radius, its middle and its edge. Dropped on a polygon it fills that shape instead.

* **Kind of place** and **Built like on** choose the size and the map whose buildings, fences and
  roads are used. Changing one of them fills in all other settings; your prefabs stay. **Seed**
  gives another place with the same settings.
  * **Chernarus and Sakhal** mixes the two, as both maps are in the same country. **Livonia** is
    built in the Polish way, with its own fences, benches, bins, signs and monuments.
* **Streets** are classic roads, laid from the road parts of the game. Each of them is a road of
  its own: you can select it, change its line or its type, or delete it. Generating the place
  again lays all of them anew, so make such changes last. Layouts: *Along one street*, *Branching
  streets* and *Blocks*. Side streets start at the edge of the street they leave, as on the maps
  of the game, and keep below the **steepest street** you allow.
  * **Regular blocks** (for *Blocks*) says how even the streets of a city are. Low, they bend, meet
    at all angles and make blocks of all sizes, as in towns that grew over the centuries. High, they
    are straight as if drawn with a ruler. Cities built like Livonia and Chernarus start low, those
    like Sakhal higher; this and the numbers of streets come from the maps of 15 real towns.
  * **Main roads out** is how many main roads leave the place. The main street makes two of them, the
    others start near the middle.
  * **Open square in the middle** is paved, with trees in grates, benches, lamps and a monument or a
    fountain. **Town hall on the square** says how often one of the offices, a town hall if there is
    one, stands at its far end and looks at the street across it.
  * With **Build along roads that are already there**, a road through the place becomes its main
    street. With **Join a road nearby**, the main street is led on to the nearest road outside.
* **Bridges** take the streets over a river, so the place is built on both of its banks. A street
  that comes to water looks for a short way over it with even ground on both sides, and goes on
  beyond. Where no street gets over by itself, one is led to the other bank. Bridges are level, as
  high as the higher bank, and the street climbs to them.
  * Choose the bridge for main streets, side streets and lanes on their own. **Bridge of the game**
    is part of the street and comes in pieces of one length; it is as wide as the road, or the
    model you choose. The wooden bridge for narrow roads is one piece long, so lanes only cross
    small rivers with it. With **No bridges** such streets end at the water.
  * **Generated bridge** is a short [generated road](roads.md) between two streets, exactly as long
    as it has to be. Choose what it is built of, or a kit of your own models, and how wide its
    walkways are. It can be changed like any other generated road.
  * **Most bridges**, **Longest bridge m** and **Apart at least m** say how many there are. Where the
    water is wider than the longest bridge, the place ends at it, as it does with **Bridges over
    rivers** off.
  * Rivers and lakes made by the generators of the editor are known by their exact outline. Of water
    built from the models of the game only the box round each model is known, so houses stay
    further away from it.
* **Middle, round it, edge**: houses stand closer to each other and to the road in the middle.
  Each of the three parts has its own distances, share of empty plots and terraced houses.
  * **Overgrown empty plots** says how many of the empty plots have bushes and young trees on them.
  * **Houses askew to the road** is the share of houses with a garden that stand clearly turned off
    the line of the road, by up to the angle below it. Neighbours are often turned alike.
    **Random turn** moves all houses a little.
* **Terraced houses** is the share of blocks that have them. No two blocks are alike: the houses
  take the whole block, about half of it, one side of a street, two sides or only a corner, and
  houses with gardens stand on the rest. **Whole blocks of them** says how many blocks they close
  on all sides; set it to 0 for short rows like those on Chernarus, or higher for an old town.
  Where a row goes round the corner of two streets, a corner house joins its two sides. It needs
  streets that meet about square and room on the corner; shops and offices keep away from it.
  The houses between two corners are chosen so that their widths fill the street, wall to wall.
  Where no choice fits, or a row gets long, a way into the yards stays open, wide enough for a
  car. The more different terraced houses there are under **Buildings**, the more rows close.
  * Behind each row lie long yards, and two rows never stand back to back without them. Two or
    three houses share a yard. A path of old panels leads along the back doors, then comes the
    court, and at the back of many yards lie small fenced gardens with greenhouses, firewood and
    hutches.
* **Housing estates** are where blocks of flats stand: on a lawn of their own, with paths to the
  entrances, a playground, garages, trees and a car park by the street. Set how many estates there
  are and how many blocks each has. **Blocks of flats** in the settings above puts single blocks
  between the houses too; it is 0 in new places.
  * **Scattered blocks** is the share of estates whose blocks stand freely, each at an angle of its
    own, with winding paths between them. In the others the blocks stand in straight rows. At 0 all
    estates have rows, at 100 % none has.
  * **Between the blocks m** says how far apart they stand; each estate takes a value between the
    two. Where streets leave too little room they stand closer.
* **Industrial districts** build fenced industrial zones on the edge of a town beside a main or
  side street, with a concrete yard, a central driving lane of concrete panels, a wide industrial
  gate with a guardhouse, aligned factory halls and workshops, smokestacks, tank batteries, pipe
  runs, transformer stations, parallel shipping container lanes, material stockpiles, floodlights
  and parked trucks.
  * **District style** picks *Mixed* (a coherent profile per district), *Heavy factory*, *Logistics
    and containers*, or *Sawmill and timber yard*. Small towns and cities start with one industrial
    district; hamlets and villages start with none.
* **Buildings** are listed by what they are for. Choose where each may stand and how often it
  comes. **Front** is the side that looks at the road. *Automatic* takes the side the game's maps
  turn to the road; for your own models it takes the side with the most doors. If a model of yours
  stands with its back to the road, choose its front here. **Main streets**, **Side streets** and
  **Lanes and dirt roads** say along which roads a building may stand: terraced houses, blocks of
  flats and most services keep away from lanes and dirt roads unless you allow it.
  * Each building has a button that moves it to another kind. **New kind** makes a kind of your
    own, such as *Town hall* or *Market*: give it a name, say how many there are and which kind it
    is **treated like** (where it stands, whether it has a car park and what stands round it).
* **Shops, services and farms** sets how many shops, pubs, churches, schools, police stations and
  so on the place has. The most important ones stand by the square and the main street. Farms stand
  on the edge.
  * A **Factory** is two or three halls and workshops round a fenced yard, away from the middle.
  * **Parks** are lawns by a street with paths, benches, old trees and a monument, each in another
    part of the place.
  * **Cemeteries** are walled graveyards with rows of graves, crosses, tombstones, a chapel and old
    trees. **Churchyard cemeteries** sets how often a church also gets a small graveyard beside it.
* **Car parks and details** is about shops, pubs, offices, clinics, stations and schools. A car park
  lies beside the building with its own way in from the road, painted bays and wrecks in some of
  them. Big shops stand back from the street behind theirs, with a way past the shop to a yard for
  deliveries; **In front of big shops** says how often. **Kerbs round them** lays kerbs along car
  parks and petrol stations on paved streets. The size of the building decides how many bays it has, between **Fewest bays** and **Most
  bays**. **Details round them** sets how much stands there: tables and sunshades at pubs, pallets,
  crates and containers behind shops, fire engines before a fire station, police cars and concrete
  blocks at the police, tyres round garages. Town halls and offices have a paved forecourt with
  benches, lamps and flags, and a place has only one town hall. Hospitals have an ambulance by the
  entrance and a way for cars to the back. Behind them lies a garden with benches, or a camp with
  tents, ambulances before the garages and army lorries by the kerb. Shops have containers, pallets,
  rubbish and now and then an old bus at the back.
* **Petrol stations** (in **Shops, services and farms**) stand on main roads, on a hard surface
  with two ways in, so a car drives through past the pumps. Some have a garage for repairs.
* **Plots and fences**, **In the yards** and **Along the streets** set the rest: how many plots are
  fenced and with what, sheds, outdoor toilets, greenhouses, fruit trees, firewood, power poles,
  street lamps, bus stops, water pumps and road signs.
  * How big plots are is set for houses, terraced houses, blocks of flats, and shops and services,
    each on its own. **Depth m** is the length from the road to the back. With **Set the width** you
    choose the width along the road too. Give terraced houses a large depth for long yards behind
    them, and houses a large width for wide gardens. Where there is less room, plots are smaller.
  * **Houses in a second row** is the share of houses with another one behind them, on a plot of its
    own at the end of a dirt way between two older plots. They stand only where there is enough land.
  * **Shared courtyards** says how many yards behind terraced houses belong to all neighbours:
    bins, a row of sheds, parked cars, garages and a sandbox. The others look like the yard of one
    house. **Small gardens at the back** says how many rows have gardens at the far end.
  * **Cars at the kerb per 100 m** parks wrecks along the paved streets in the middle, and half as
    many round it. None stands at a crossing, a gate or a bus stop.
  * Each fence has a **Wicket** and a **Gate for cars**. The wicket stands near the path to the
    door and the gate where the drive is, both only where whole fence pieces fit beside them.
  * Fences keep clear of houses, sheds and wrecks: a piece that would go through one is left out.
    Their good side looks out of the plot, the posts and rails stand inside.
  * **Fences of shops, clinics and stations** are a list of their own: wire mesh, brick and concrete.
    With none in the list they get the same fences as houses.
  * **Pavements** line main and side streets with a hard surface, in the parts of the place you
    choose. They turn the corners at crossings and stop at lanes and dirt roads. Choose the pavement
    for main streets and for side streets: *Wide*, *Narrow*, *None* or *Automatic*, which is wide in
    the middle of towns and narrow elsewhere. **From the middle m** is how far the kerb stands from
    the middle of the road, for each kind of road. *Auto* puts it at the edge of the road, however
    wide that is. Set a larger distance to leave a strip between the road and the pavement, or a
    smaller one to bring the pavement on to a wide shoulder. The arrow beside it goes back to
    *Auto*.
  * **Different fence at the front** uses a neater fence along the street and a simpler wire or
    wooden fence on the sides and back. **Damaged fence panels** and **Open gates** break up uniform
    fences with broken sections and ajar gates.
  * **Weeds along fences** and **Footpaths and driveways** add nettles, walkways and driveway kerbs
    inside residential yards. **Ivy on buildings** defaults to 0% so it does not double up with the
    dedicated Ivy on buildings generator.
  * **Roadside parking strips** line paved central streets with continuous parallel (0°), angled
    (45°) or perpendicular (90°) parking bays, white bay lines (**Parking bay lines**), optional
    pedestrian railings (**Railings along parking**), and curb-extension sidewalk islands paired
    with zebra crossings, while stepping the whole pavement cleanly behind them.
  * **Pedestrian crossings** add zebra crossings and signs near bus stops, junctions and public
    buildings on paved streets.
  * **Trees by the pavement** stand behind it, in a grate, and never in the pavement itself.
  * **Wires between poles** hang the wires on the wooden poles of the game. Poles stand behind the
    pavement. At the end of a line and where lines meet stand the poles made for that, and the lines
    of side streets join the one of the street they leave.
* **Ground**: no building stands on ground steeper than **Max slope**, in water or on another
  building. The ground under buildings and streets is levelled, plants in the way are taken away
  and the yards, roadsides and the middle get their surfaces. **Building pad margin m** and
  **Building pad falloff m** stay tight by default (0.2 m and 1.4 m) and clamp automatically against
  nearby roads and neighbouring buildings.
  * The surface under a street is as wide as the street with its pavements. **Past the road's edge
    m** makes it wider, or narrower below 0.
  * **Skipped surfaces** are left alone: nothing is built or painted on them and their trees stay.
    **+ Forest floors** adds those of the map that are named like the ground of a forest, so the
    woods you already have are not cut down.

### Your own plots and places

The generator can build with your prefabs: a farmhouse with its yard, a town hall with its
promenade, a playground.

1. Lay the place out on the map, select its objects and press **Create prefab** (see
   [Objects](objects.md)).
2. In the Details of the prefab choose **What it is**: a house, a shop, offices, a petrol station, a
   square, a housing estate and so on. *Other place* is for anything else. The generator then
   knows where it belongs and how often it comes.
3. **Side by the road** is the side that looks at the street. *Automatic* finds it from the gates,
   or from the front of the main building. The text below says what was recognised: the size, the
   side by the road, the fence and its ways in.
4. In the settings of the village or town tick it under **Prefabs**, or drop it there. The number is
   its weight against the models of the same kind. It starts so high that about every second place
   of that kind is your prefab.
5. The list beside the number says what it is in this place. Choose another kind there, or
   **+ New kind** to give the prefab a number of its own. A prefab that does not say what it is gets
   the kind of its buildings, if they are models of the game.

How many there are of each kind is set under **Shops, services and farms**: with 3 shops there are
three, and some of them are your prefab. Houses have no number, they fill the streets. To see only
your prefab, set the weight of the other models of that kind to 0 or delete them.

What happens to its fence:

* **With a fence all round**, the prefab is a plot. Plots are rarely the same shape as yours, so the
  fence is laid anew along the borders of each one, with your fence, wickets and gates. What stands
  by the fence moves with it and turns along it; the house and what stands by it stay together.
  Neighbours share the fence between them.
* **Without a fence**, or with fences only here and there, the prefab is copied as it is, and the
  generator adds no fence. This suits a town hall on a promenade.

A changed prefab is taken anew when you press **Generate** again. The project keeps a copy of the
prefabs it uses, so it can be opened on another computer without your library.

Good to know:

* Moving, copying or deleting the generator takes its streets with it. When you delete it, you can
  keep the streets as roads of their own.
* One undo takes a whole run back, and the trees that were in the way return.
* On maps of the game the ground and surfaces stay as they are; only streets and buildings are
  placed.
* The generator needs the game's road and building models on the work drive.

## Settlement network

Chooses where the cities, small towns, villages and hamlets of a map lie, and names them. It is in
**Built-in > Generators**. A place gets flat and dry land, near water and in valleys if you like,
with open land between it and the next one.

* **Built like on** is the map of the game the places look like. The names are made up in the
  style of that region; they are not names from the maps of the game.
* **How many** cities, towns, villages and hamlets there are. **As many as suit the map** counts them
  from the land of your map and how close places lie on the maps of the game.
* The places are drawn on the map before anything is made. Drag one to move it, click it to leave
  it out. The list of **Places** has the name and the size of each, a lock, and a menu with
  **Another name** and **Delete**. **Add** puts a place where you click. Places you changed or locked
  stay when you choose others with another **Seed**.
* Towns that stand on the map already stay, and new places keep away from them.

**Generate** makes a town generator for each place (see
[Villages, towns and cities](#villages-towns-and-cities)) and writes its name into the key points,
from which the map in the game, the place-name signs and the mission know it. The town generators
are ordinary ones: change or run each by itself. With **Build the places right away** they all run
one after another. Leave it off to lay roads first, so that the houses stand along them.

When you delete the network, you can keep its places.

## Road network

Joins the places of a map with roads: see [Roads](roads.md#a-network-of-roads).

## Railway network

The **Railways** generator connects settlements with a railway network built from the game's
track parts, sized to each settlement (from village halts to full city stations with platforms,
warehouses and freight sidings). Choose which settlement types to connect (or pick a custom list),
add optional reachable map-edge exits, automatic road level crossings where tracks cross classic
roads, and buffer stops on dead ends. Station models use drag-and-drop model slots, and the map
preview lets you toggle lines, draw custom tracks and drag station markers to reposition them.
On maps with multiple islands or disconnected landmasses, separate networks are built on each; click
**Rebuild** to recompute the preview layout from scratch.

## Planner

**Edit > Planner...** makes a whole map step by step with the generators of the editor:

| Step | What it runs |
| --- | --- |
| Terrain | [Realistic terrain](#realistic-terrain); off when the map has its terrain |
| Rivers and lakes | [Biomes](#biomes), only their water |
| Settlements | [Settlement network](#settlement-network) |
| Roads and motorways | [Road network](roads.md#a-network-of-roads) (defaults to **Parts of the game**) |
| Railways and stations | [Railway network](#railway-network) |
| Buildings | the towns, villages and hamlets of the settlement network |
| Military bases | [Military bases](#military-bases), placed away from settlements with live map preview |
| Summer camps | [Summer camps](#summer-camps), placed in woodland clearings with live map preview |
| Airfields | [Airfields](#airfields), on flat open land away from settlements and roads |
| Castles | [Medieval castles](#medieval-castles), on prominent hilltops away from towns |
| High voltage lines | [High voltage network](#high-voltage-network) |
| Caves and mine adits | the Cave and Mine adit generators, on hillsides the planner finds; off to begin with |
| Place-name signs | the signs of the **Key points** tab |
| Barriers on bends | Crash barriers on bends, on paved roads between the settlements |
| Fields | the field generator, on outlines laid round the settlements, above the beach |
| Forests, ground and satellite | [Biomes](#biomes), round all that was built |
| Sea ice | [Sea ice](#sea-ice), floating floes and coastal shelves on sea water; off to begin with |
| Road damage in towns, in villages, outside settlements | three generators of wrecks and road decals, each with settings of its own |
| Deer stands | [Deer stands](#deer-stands) |
| Snow on roofs | Snow on buildings; off to begin with |
| Ivy on buildings | Ivy on buildings; off to begin with |
| Bake into the satellite | draws roads, road damage, buildings, trees and water into the satellite image |

* The **General** page lets you run the planner on the **Whole map** or limit it to a polygon
  shape or layer (**Works on**, **Use selected shape**), with an option to **Connect roads and
  railways to existing ones outside the shape**.
* Steps that manage sites split their entries into **On the map** and **Planned**. Click any item to
  edit its full generator settings inline, jump to it with **Show on the map**, run it alone with
  **Generate this item**, or revert changes with **Reset custom settings**.
* Click a step to see its settings and, on the map, what it will make. They are the same settings
  as in the Details of its generator.
* The tick before a step says whether it is made. The mark after it says how it stands: not made
  yet, made, or out of date, when its settings or a step it builds on changed. New road damage in
  villages makes only the satellite out of date, new roads nearly everything after them.
* **Generate this step** makes one step. **Generate all** makes every ticked step, **Generate the
  rest** those that are not up to date and those that build on them. **Cancel** stops the step at work
  and those after it; what is made stays.
* A run of several steps first clears away what these steps made before, so the same settings give
  the same map again. What you placed yourself stays.
* Each step is one step to undo.
* If the biomes need surfaces that the project does not have, the planner asks about them before it
  begins, not in the middle.

The outlines of the fields go into a shape layer of their own. After you changed them by hand, switch
on **Keep the outlines there are**, and the fields are sown on them as they are. **Reach from places
m** and **Share of the good land** say how much land is farmed.

Every cave and adit is a line of the layer **Caves and adits** with a generator of its own. Move a
line or change its generator as you like; with **Keep those there are** the planner digs them again
where they are. Forests and fields keep off their mouths. The work drive has to be set.

**Bake into the satellite** makes a layer for each ticked part: **Sea, rivers and lakes**, **Roads**,
**Road damage and markings**, **Buildings and other objects**, **Trees and bushes**. **Bake** beside
a part bakes it alone, for example the roads before the buildings are there. A part baked again
replaces its own layer and keeps its opacity. The layers are in the list of the Satellite tool, where
you can fade or hide them.

A step that finds nothing to work on, such as damage in villages on a map without villages, is passed
over and the others go on.

Everything a step makes is an ordinary generator of the project. You can go on with it in the
Details without the planner.

On maps of the game the ground stays as it is, so the terrain, the water, the caves, the fields and the
baking are left out.

## High voltage network

**High voltage network** joins the towns of the map with high voltage lines. Drop it on the map. It is
in **Built-in > Generators > Lines and roads**, and a step of the [planner](#planner).

* **Kind of line** takes the towers, wires and lengths of Chernarus (100 m between towers, turns of
  10°), Livonia (tall towers 239 m apart, corners of 30°) or Sakhal.
* Every line runs between two transformer stations at the edge of the towns, with their fence, gate
  and house. **One line comes from beyond the map** brings the power in from the edge.
* **Leads to places from** says how big a place has to be. Without a place of that size the biggest
  ones are used.
* The lines go round houses, lakes and steep ground. **Free of trees to each side m** is the strip that
  forests of the Biomes generator leave under them. Make the lines before the forests: trees that
  stand already are not cut down.

## Deer stands

**Deer stands** puts deer stands at the edges of the forests on the map, looking over open land, and
feeders inside the forests. Drop it on the map or on a polygon after the forests are made. The
distances from houses, roads and each other are those measured on Chernarus and Livonia; change them
in the Details, as well as the models and how many there are for a square kilometre.

## Military bases

**Military base**, **Military outpost** and **Military complex** (in **Built-in > Generators**)
build complete military installations of different sizes and roles, based on Chernarus, Livonia and
Sakhal patterns:

* **Base role:** *Barracks garrison* (HQ, flagpole apron, L/U barracks courtyards, garages, irregular
  walled perimeter and watchtowers), *Field tent camp* (military and medical tents tucked into L/U
  Hesco bastion bays with camouflage nets, broken wire/Hesco edges and camp gear), *Roadblock
  checkpoint* (open roadside guardhouse, chicane concrete blocks, pillbox, sandbag arcs and convoy
  wrecks), *Command and radar* (tall/mobile radars, antennas, bunkers and spotlights), and *Motor
  pool and training* (heavy garages, parked armoured wrecks, obstacle course and firing range).
* **Base size and layout:** choose *Small outpost*, *Medium base* or *Large complex* and an
  *Automatic* or explicit spatial layout (*Walled compound*, *Twin zones*, *Defensive perimeter*,
  *Roadside linear*). Each **Seed** produces a distinct irregular polygon, road network, building
  cluster angles and detail mix.
* **Natural woodland and ground:** bases keep natural grass across most of the compound, painting
  dirt/gravel locally under roads and building yards and concrete only on small HQ or garage aprons.
  **Trees and bushes** weaves vanilla trees, bushes and weeds into open pockets and along perimeter
  flanks, while selective clearing leaves surrounding forests intact. **Access road** links the
  curved internal roads out through the gate to the nearest road on the map.
* **Element prefabs and fence spacing:** replace default buildings and perimeter segments with your
  own library prefabs and tune perimeter **Fence spacing**. Larger prefabs are placed without
  overlap and automatically expand the ground and perimeter beyond the initial radius.

## Summer camps

The **Summer camp** generator builds holiday camps modelled after the ones on Chernarus and
Livonia. Drop **Summer camp (Chernarus)** or **Summer camp (Livonia)** from the Content Browser
onto a point on the map or onto a polygon shape, then press **Generate**.

* **Camp style**: **Chernarus pioneer** mixes brown, red and white cabins with a canteen pub,
  medical clinic, camp archway gate, name sign, picnic tables under sunshades, panel walkways and
  mesh fencing. **Livonia woodland** uses one cabin colour across the camp, timber shelters, large
  tables with benches on both sides, wooden fences partly open to the forest and dirt tracks.
* **Layout & organicness**: leave **Layout** on **Automatic** so each seed picks a different camp
  plan (cluster pattern, zone placement, mirror, and sports area), or choose **Forest clearing**,
  **Curved promenade**, **Organic horseshoe**, **L-shape by pitch** or **Twin glades**. **Organic
  layout** controls curves, cluster spacing, slight angle variation and open pockets with shade
  trees.
* **Zones & details**: toggle the canteen, medical clinic, **Sports area** (volleyball court with
  net posts or mini-football pitch with goals), **Campfire ring**, **Outdoor picnic terrace**,
  **Perimeter fence and gate**, **Access road** (automatically aimed at and joined to a nearby
  road), **Internal walkways**, **Camp details** (cabin lamps, benches, water pump, noticeboards
  with camp schedule, toilets, shed, dumpster bay, woodpiles and entrance wrecks) and **Trees
  inside camp**. Replace default elements with your own library prefabs (expanding the camp
  perimeter dynamically without overlap) and adjust perimeter **Fence spacing**.
* **Ground**: levels terrain pads under cabins, buildings and the sports court, clears existing
  trees and bushes (returned on undo) and paints grass yards, dirt paths and entrance gravel.

## Airfields

**Civilian airfield**, **Bush airstrip**, **Military airfield** and **Heavy airbase** (in **Built-in >
Generators**) build complete airfields in the style of Chernarus, Livonia or Sakhal. Drop one onto a
point or a polygon shape and press **Generate**.

* **Runway and lighting:** set **Runway length**, **Runway width**, an optional **Fixed runway
  heading**, and **Custom runway number** (**Threshold A** and **Threshold B**, each from `00` to
  `99`). Adjust **Surface decay and grass** and toggle edge, navigation and PAPI lights.
* **Military airbases:** combine an ATC and HQ compound, fire station, fused service hangars, a
  green hangar facing the apron, reinforced fuel tanks standing on natural grass with narrow concrete
  access strips, barracks, a fortified Hesco tent camp, a medical evacuation camp, a motor pool and
  hardened aircraft shelters (HAS) arranged along a shared central taxiway spine with branching
  driveways to each bunker door (with no concrete under the earth berms).
* **Civilian airfields:** pair the control tower and hangar facing the runway (like Krasnostav or
  Balota, or the Sakhal terminal and hangars), add diagonal taxiway connectors with a grassy infield,
  support garages, fuel tanks, parked evacuation vehicles and a medical camp.
* **Fitted perimeter and road keep-outs:** after placing all buildings, taxiways and concrete pads,
  the generator fits a non-rectangular 8-vertex perimeter fence and grass ground around the whole
  complex with a safety margin. Both the editor outline and road keep-out zones match this exact
  perimeter so generated roads route around the airfield.
* **Element prefabs and fence spacing:** replace default **Hangars**, **Shelters**, **Barracks**, **Camps and tents**,
  **Vehicles and wrecks**, **Airfield details** and **Perimeter fence** with your own library prefabs
  (or fence preset) and tune **Fence spacing**. Larger prefabs are placed without overlap and automatically expand the ground
  and perimeter fence.
* **Ground and access:** levels a runway plateau, clears trees on the grounds and approach paths,
  paints concrete aprons and grass grounds, optionally adds an **Airport** keypoint, and links the
  main gate to a nearby road.

## Runways

**Concrete runway**, **Asphalt runway** and **Grass airstrip** (in **Built-in > Generators**) build
standalone runways on either a point or a drawn polyline (the line's ends set the centre, length and
heading).

* **Panels and markings:** lays modular `15 × 15 m` and `7.5 × 15 m` concrete slabs, aligned joint
  grass overlays, threshold stripes, **Custom runway number** (`00–99` on **Threshold A** and
  **Threshold B**), centrelines, touchdown zone skidmarks, cracks and decay.
* **Taxiway and lighting:** optionally builds a parallel taxiway on the left or right side with
  connectors, edge and navigation lights, and PAPI lights (or grass landmark markers for bush strips).
* **Ground:** levels a runway plateau, clears approach paths and paints concrete and grass surfaces.

## Medieval castles

**Medieval castle** and **Castle ruins** (in **Built-in > Generators**) build hilltop stone keeps and
ruined fortresses in the style of Chernarus and Livonia. Drop one on a point or polygon shape and
press **Generate**.

* **Layout and walls:** combines a central stone keep tower, gatehouse, inner and outer baileys,
  inline wall bastions, matched corner pieces, wooden platforms and stairs, and ruin debris.
* **Ground and details:** keeps natural grass across the courtyard and grounds, scatters courtyard
  details and trees, clears existing foliage inside the walls, and can add a keypoint.

## Sea ice

**Sea ice field** and **Coastal ice shelf** (in **Built-in > Generators**) place floating sea ice
floes, coastal pack ice shelves and pressure ridges over sea water in the style of Sakhal. Drop one
on the map or on a polygon shape and press **Generate**.

* **Controls:** adjust **Seed**, density, floe scale, shelf width along the coastline and open-water
  drift so ice packs naturally around shores without intruding onto dry land.

## Realistic terrain

The **Realistic terrain** generator shapes the ground the way the Earth does. Rock is pushed up
into ranges and rivers wear it down: water gathers, runs downhill and cuts deeper the more of it
there is, so the valleys branch like a tree and every ridge falls evenly to the valley floors. It
is in **Built-in > Generators > Terrain**. Drop it on the map for the whole map, or on a polygon:
then only the inside changes and the result fades into the terrain round it over **Edge blend in
a shape**.

**Steps.** The generator works through a list of steps from the top. Each one can be switched off,
moved up or down, deleted, and has its own settings. **Add a step** puts a new one in its usual
place. Smooth, Height curve, Sharpen ridges, Terraces, Scree and Detail work at the full
resolution of the map, so they always come after the other steps, in their order in the list. **Preset** takes the steps of a ready mix:
Young mountains, Old worn hills, Plateau with gorges, Coastal hills, Rolling lowland or Land of the
biomes, which also switches on **Shape the land by biome**, see below.

| Step | What it does |
| --- | --- |
| Base ground | Starts from the terrain there now, or, with **Start from a new shape**, from a shape of the **Terrain shape** generator. Small bumps give the water its first ways |
| Coastline | A line of a shape layer is a coast: the land lies on its left as it was drawn and the sea on its right (**Land on the right of the line** turns that round). The line does not have to reach the edges of the map; it is carried on straight past its ends. A polygon is an island, and holes in it are lakes and bays. **Ragged coast m** makes bays and points along the drawn line, **Shore width m** and **Cliffs** set how the land rises from the water, **Sea depth m** and **Shelf width m** how the sea floor falls away. **Draw a coast** and **Draw an island** open the Shapes tab on the layer (made first when there is none) with the line or the polygon tool |
| Uplift | Raises ranges: along the ridge lines and inside the areas of a shape layer, where the uplift map is painted, or from noise. The land also rises away from the sea, so the rivers find their way out |
| River erosion | Rivers cut branching valleys. **Keeps rising** gives young, sharp ranges; **Rock layers** make benches and cliffs; **Soil creep** rounds the ridges meanwhile. By default every hollow fills up at the end so each stream reaches the sea; tick **Keep lakes** to leave hollows over **Smallest lake ha** and **Least depth m** empty for the **Lakes in hollows** generator |
| Warp | Pushes the shapes about with noise, so ranges and coasts look less regular |
| Slopes | Soil creeps down and rounds the hills, as in old ranges |
| Valley floors | Big rivers lay down flat floors that widen downstream |
| Smooth | Smooths the ground everywhere, or only in the valleys or only on the ridges |
| Height curve | Above 0 flatter lowlands and steeper peaks, below 0 rounder, higher hills. The sea and the highest point stay |
| Sharpen ridges | Makes the crests of the ridges higher and sharper |
| Terraces | Steps and ledges of harder rock on the slopes |
| Scree | Slopes steeper than a limit slide down into scree |
| Detail | Fine gullies of droplet erosion, scree on steep slopes and fine roughness, at the full resolution of the map. It always comes last |

**Ridges and areas.** Choose a shape layer: its lines are ridges and its polygons are areas that
rise. A line with heights at its points rises to those heights.

**Painted uplift.** **Paint the uplift** paints on the map where the ground rises; hold Ctrl to
take it away and press Esc to stop. Choose a brush shape (**Round**, **Square**, **Diamond**), one of
your custom brush pictures, or any built-in or custom terrain stamp while painting. Signed terrain
stamps raise along positive relief and lower along negative relief (reversed with Ctrl). The brush
size and strength change with the same keys and wheel as the other brushes, and each stroke is one
step to undo.

**Preview.** While the generator is chosen, a small picture in its Details shows the valleys
worked out on a coarse grid, with the streams in blue. It follows every change after a moment.
**Generate** makes the full result, in some seconds on the default grid. **Grid of the valleys**
sets how fine the valleys are worked out; each finer grid takes about four times longer.

**With the Biomes generator.** The valleys are found with the same code as the streams of the
Biomes and River generators, so their streams run in the valleys cut here. **Run the biomes again
after the terrain** runs the Biomes generators of the project once the terrain is made. **Climate
of** can follow the climate of a Biomes generator: with a **Rain shadow**, slopes facing the wind
get more rain and their valleys are cut deeper, and the same rain makes them greener in the biomes.
Under **Preset** stands the preset that suits the biomes of the map, such as Rolling lowland for a
swamp; **Use it** takes its steps. The Biomes generator names the same preset under its list. When
the biomes need very different land, such as mountains and a swamp, it is Land of the biomes.

**Shape the land by biome.** Each biome gets land of its own: high and sharp in the Alpine mountains,
flat with wet hollows in a swamp, dunes in a desert, soft hills in Livonia. It is all one land: the
rivers run on from one biome to the next, and the mountains come down to the plain through foothills.
**Width of the change m** sets how wide these are. It needs a Biomes generator on the map;
regions (**Size of regions m**) of 2500 m and more give mountains room. Sand dunes lie across the wind of the climate.

* **See it first.** The preview shows the land in the colours of its biomes. **Show the biomes on the
  map** lays them over the map too, and the Biomes generator shows and makes the same regions,
  whichever of the two runs first.
* **Change the land of a biome** in the Biomes generator, **Edit the biome > Shape of the land**:
  the height of the hills, how hard the rivers cut, rounding, valley floors, sharp crests, rock
  benches, small bumps, dunes and wet hollows. 1 leaves a step as it is, 2 doubles it. The values
  are saved with your own biomes in the library too. **Back to the usual shape** takes the changes
  back.
* **The biomes stay on the land made for them.** The Biomes generator keeps the regions the land was
  shaped for, and their borders follow the land: mountain biomes run out along the spurs, wet and low
  ones up the valleys. When you change its list, its climate or its regions afterwards, it says that
  the terrain should be run again. **Lay the regions out again** forgets the kept regions. Polygons
  given to a biome always win.
* It works best from flat or low land. On land that already has mountains, the old ones stay in it
  unless **Base ground** starts from a new shape.
* On a map without a sea the land leans towards one place on the edge of the map, in the lowest
  biomes there.
* It is off in older projects, so their terrain keeps its shape.

Good to know:

* Running it again starts from the terrain it started from last time, as long as what it made is
  still there, so runs do not pile up. Once you sculpt or run another terrain generator, the next
  run starts from the terrain as it is then.
* One undo takes a whole run back.
* The result is the heightmap of the map, so Build takes it into the game like any other terrain.

Some generators with their settings in the Details, as they stand on a real map:

![A Wrecks and road decals generator: places per km, jams, crashes and the lane they stand in](screenshots/gen-wrecks.jpg)

![A Fence generator: the preset, the spacing, and how the pieces join at corners](screenshots/gen-fence.jpg)

![A Vineyard generator: row and plant spacing, jitter, missing plants and the ground surface](screenshots/gen-vineyard.jpg)

![A Ponds and lakes generator: water style, depth, blend and the width of the bank](screenshots/gen-ponds.jpg)

| Generators | |
| --- | --- |
| Whole landscape | [Biomes](#biomes): ground, forests, rocks and satellite by climate or by shape |
| Vegetation | Forest (including orchard, windthrow, tundra and dead forest presets), orchard and vineyard rows, tree alleys, area and line scatter |
| Water | Rivers and streams with water of their own, along your line or found on the terrain, with bridges and fords where they cross roads, shaped to the bed, with gravel, grass, stones and reeds on the banks, packed into the map on Build (or the game's straight and bend models, as before), ponds and lakes that dig their own basins, dams that fill the valley behind them, lakes in the hollows of the terrain, wetlands and marshes |
| Settlements and lines | [Hamlets, villages, small towns and cities](#villages-towns-and-cities), groups of buildings, grid areas (cemetery, parking lot, container yard), fence, power line, cableway and ski lift, trenches, tourist trail |
| Terrain | [Realistic terrain](#realistic-terrain), terrain shape (including volcanic island, fjords, sand desert and karst), hydraulic and thermal erosion, terraces, terrain along a line |
| Surfaces and clean-up | Rule-based surface painting (with biome presets), removing objects by category or name |
| Landscape | Coast, cliffs and rocks, fields, wetland and marsh |
| Along roads | Road verges with bushes and signs, railway surroundings, wrecks and road decals, road damage zones, roadblocks and checkpoints, tree alleys, objects on bends (guardrails), tourist trails |
| Round buildings | Things round the buildings already on the map, snow and ivy on buildings |
| Under the ground | Cave, mine adit, underground bunker |

* **Coast** paints beaches by the water and sand on the shallow sea floor (a layer named like sand,
  or else gravel), rock on steep shores, lays stones along the water and can lay the beaches to a
  gentle slope. It works on the whole map or inside polygons.
* **River** and **Stream** make water of their own, a model fitted to the river and packed into
  the map on Build. The water always runs downhill and never rises, whichever way you drew the
  line, and **Uneven width** lets its width change a little along it. **Modify the terrain** cuts
  the bed: rounded under the water (**Depth of the water m**), with the water **Water under the
  banks m** lower than the ground beside it and banks no steeper than **Steepest bank °**. **Water
  style** is the flowing water of a Chernarus river or stream, or the still water of a pond style,
  also ice. **Bed and shore** paints gravel under the water and grass on the banks, and **Stones
  along the water** and **Reeds and bushes at the water** line both banks, as along the rivers of
  Chernarus. Rivers made before 0.9 keep the game's straight and bend pieces until you tick **Water
  mesh of its own**.

  ![A River generator: water style, width, the bed, and the groups for roads, streams found on the terrain and the banks](screenshots/gen-river.jpg)

  On a line the river follows the line. Put on a polygon or the
  whole map, they find where water runs on the terrain instead: a stream begins where enough water
  gathers (**Wetness where a stream begins**), is left out when shorter than **Shortest stream m**,
  starts narrow (**Width where it begins**) and widens as it gathers water. A stream that runs into
  another meets its water. Only streams that reach the sea, or run into one that does, are made:
  water that would end in a hollow or at the edge of the map is left out.
  **Steepest stream °** leaves out steeper mountain stretches, so streams begin below steep slopes
  instead of running down them like waterfalls (0 removes the limit).
  Under **Where it crosses a road**, a road of the road network that the water crosses is put on a
  bridge from bank to bank (wooden, unless you choose another kind) where the water is wider than
  **Bridge where the water is wider than m**, and through a ford where it is narrower: there the
  road follows the ground, the banks are gentle and the water shallow, so you can drive through.
  Bridges and fords become part of the road, so you can change or remove them on the road. Roads
  drawn as classic routes are not changed: build them again and they bridge the water themselves.
  Under **Levees**, **Earth banks along the river** raises a bank of earth along the river to keep
  its floods in, on **Both banks** or on one (left or right, looking downstream). Its top stands
  **Height over the water m** above the water, **From the water m** away from its edge, with a top
  **Width of the top m** wide and faces at **Slope of the faces °**. Where the ground is already
  higher, it stays as it is, so levees show on flat ground by the river. They stop at the ends of
  the river and are left out where a road or railway of the road network crosses it, so the road
  keeps its way. The same settings are in the streams of the Biomes generator. Levees are part of
  the river's bed: an older version opens the project with the bed and without them.

  ![Streams found on the terrain of a whole map, joining on their way to the sea](screenshots/rivers-terrain.jpg)

  ![A road of the road network on a wooden bridge over a river made by the generator](screenshots/river-bridge.jpg)
* **Ponds and lakes** fits a water model to each polygon and can dig its basin. Under **Bed and
  shore** it paints a surface under the water and a ragged strip of another round it into the mask,
  and it lays stones along the water and clumps of reeds and bushes at the water line. Left on
  Automatic, the surfaces and models come from the water style: mud and tall grass by a Chernarus
  pond, stones and gravel by a clear Livonia lake, gravel and a dark beach by a Sakhal ice lake, mud
  and green grass by a Takistan pond. Choose your own surfaces and models to change them. The same
  settings are in the ponds of the Biomes generator. On a map of the game only the stones and reeds
  are made.
* **Lakes in hollows** finds the closed hollows of the map (places water has no way out of) and
  fills them with lakes and ponds: water models (packed by Build in `generated_ponds`), bed and
  shore in the mask, stones and reeds along the water, water on the satellite image, and trees or
  rocks under the water taken off the map. Drop it on the map for the whole map, or on a polygon.
  Set **Smallest lake ha**, **Largest hollow ha**, **Least depth m**, **How full** (how close the
  water stands to where it would spill over), **Water height m** (raises or lowers all of them), **Most lakes**,
  **Keep from roads m** and **Water look from biomes** (takes each lake's water look from the
  biome at its centre when a **Biomes** generator is present). Hollows at the sea or held only by
  the edge of the map are left out; islands inside a lake become holes in the water mesh. Large
  lakes and dam reservoirs are split into seamless 100 m water tiles so they stay visible when
  their centre is out of view. When a **Lakes in hollows** generator is selected, the viewport
  previews the outlines of the hollows it will fill.
  Rivers run into the lakes and start again where they leave; **Biomes** keeps trees out of them
  and paints their bed, shore and water. **Realistic terrain** fills every hollow unless **Keep
  lakes** is ticked on its river erosion step.
* **Dam** raises a dam along a line and fills the valley behind it with water. Draw the
  line across a valley, from one side to the other, and drop the generator on it.
  * **Type** says what the dam is built of:
    * **Earth dam**: a bank of earth with sloped faces.
    * **Stone weir**: the low stone weir of the game (`Dam_Stone_40`), in 40 m pieces end to end
      at the height of the top. Where the valley is deeper than the weir (8 m), earth is filled in
      under it, with faces at **Slope of the faces °**.
    * **Concrete dam**: the concrete dam pieces of the game (`Dam_Concrete_20`), 20 m each, at the
      height of the top, with the floodgate piece where the river goes through. More pieces stand
      under each one down to the ground, as on the dams of Chernarus.
    * **Large concrete dam**: a concrete gravity dam made for your valley, with a road on its top
      and a spillway where the river goes through. **Body** says what it is made of:
      * **Generated**: models made for your valley. The face to the water is upright, the face
        below slopes out by **Lower face out per metre of height**, and the top is **Width of the
        top m** wide, with low walls on both sides. The spillway is **Spillway width m** wide,
        its sill a little over the water, and the road crosses it on a deck on piers. The models
        go into the `generated_dams` folder of the map, which Build packs, and they are made
        again where they are missing.
      * **Kirov dam of Takistan**: the buttress dam of the game's Takistan pieces
        (`KirovDam_*`), 70 m high, in bays of 49 m out from its spillway at the river. In a
        valley less deep than that, its lower part stays under the ground. These pieces come
        with the game in its `nasdara` folder, apart from the base game.

      The power house is not made: place one yourself at the foot of the dam, for example the
      game's `KirovDam_PowerPlant` with its penstocks (`KirovDam_Penstock_*`).

    The pieces are whole: the first and the last reach a little past the ends of the line into
    the sides of the valley. They face the water.
  * The top of the dam is as high as the lower end of the line, where the dam meets the side of
    the valley, or as high as you set with **Set the height of the top**. **Width of the top m**
    and **Slope of the faces °** shape the body of the dam, which is made like a road's
    embankment.
  * The water stands **Water under the top m** lower than the top. It fills the ground under that
    height that is joined to the foot of the dam, up the valley, where the ground is higher. Tick
    **Water on the other side** to hold it on the other side of the line.
  * The water is a lake of the **Ponds and lakes** generator, with the same **Water style** and
    **Bed and shore**, so it reaches the game on Build in the same way. The status bar says how
    high it stands and how much it covers.
  * **Floodgate where the river goes through** (earth and concrete dams) puts the floodgate piece
    of the game in the top of the dam, facing the water, where a river crosses the line (or else at the lowest point of the
    valley). When the dam is higher than the piece, plain dam pieces stand under it down to the
    ground.
  * A river of the **River** or **Biomes** generator that runs into the dam ends in its water and
    starts again at the foot of the dam, below the floodgate. Its bed is not cut under the water
    or through the dam. Rivers drawn before the dam are made again when the dam is made; Biomes
    asks you to run it again.
  * Trees, bushes, rocks and other objects under the water are taken off the map, as by the
    **Remove** generator: not locked ones, nor those of other generators and roads. They come back
    when the water no longer covers them. The bed and the shore are painted on the mask as for a
    lake of **Ponds and lakes**. When the project has a satellite image, the water and its shore
    are painted into it too, in a satellite modifier of the dam, in the style of the **Biomes** of
    the map (or of the Satellite tool when there is none). Run **Biomes** again for its streams to
    go through the dam; it also keeps its trees and rocks out of the water of dams.
  * The generator stops and says why when the ground behind the dam is above its water, when the
    water would run off the edge of the map, or when it would cover more than **Most water ha**.
  * On a map of the game the ground and the mask stay as they are: only the water, stones and
    reeds are made.
* **Cliffs and rocks** sets rocks of the game on steep slopes, facing down the slope and sunk into
  it, with a rock surface under them.
* **Fields** cuts polygons into fields with balks between them, each sown with one of the chosen
  surfaces, and lays hay bales along them. Draw a polygon in the Shapes tab and drop the generator
  on it, or on a whole layer of polygons. With **Satellite image** on it also paints them into the
  satellite as that of Chernarus shows them. Each part can be switched off.
  * **Multi surface (follow satellite lines)**: under **Surface mask**, paints the other chosen
    strip surfaces along the lighter and darker lines made by the satellite generator instead of
    filling each field with one surface. Pick at least two surfaces in **Surfaces of the strips**.
    **Line surface share** sets how much of each field uses the extra surfaces along the lines, and
    **Spray edges** breaks up the borders of the bands into scattered patches like a spray.
  * **Ready layouts** set everything at once: Chernarus, Narrow strips, Large fields, Patchwork and
    Terraces on a slope. Change what you like afterwards.
  * **Number and size**: **Number of fields** cuts each polygon into about that many; 0 goes by
    **Strip width m** and **Field length m** (a length of 0 leaves whole strips). **Share of fields
    made** leaves some of them out, and **Steepest slope** those on steep ground.
  * **Direction and shape**: the strips run along the longest side, along the contours of the slope or
    in a fixed direction. **Bend** curves them, **Uneven borders** makes the borders wander and
    **Slant of the ends** leans the short sides.
  * **Satellite**: **Crops** (by the surface, mixed, green, ripe, mown or ploughed), how strongly the
    **Rows** show, the share of fields **Worked across**, the **Difference between fields**, and the
    shares of borders with a hedge or a track. Hedges and tracks are only drawn, no bushes are placed.
    Put the **Brightness** up to about 2 when the rest of the satellite is painted with Colours or
    Textures. **Width of the border m** and **Ragged border m** fade the fields into the satellite
    round them, as in Satellite from the mask.

  The project needs a satellite image, and one made later lies over the fields: drag its modifier
  under them in the outliner. Generators saved before version 0.9.0 do not paint the satellite until
  you switch it on.

  ![A Fields generator: the fields on the satellite of the Chernarus style, and its settings](screenshots/fields.jpg)

  ![Narrow strips, Large fields, Patchwork, Terraces on a slope, bent strips and a share of the fields](screenshots/fields-styles.jpg)
* **Orchard, Vineyard, and Tree alley** lay regular rows of fruit trees or vines inside polygons
  (with natural jitter, missing trees and ground surface), or a row of trees along both sides, only
  the left side, or only the right side of a road or line.
* **Wetland and marsh** uses terrain wetness and hollows to paint mud or peat and place reeds,
  willows and fallen logs.
* **Grid areas (*Cemetery*, *Parking lot*, *Container yard*)** fill polygons with regular rows and
  aisles, optional aisle props, position and rotation jitter, 180° flips and noise-clustered gaps so
  the layout looks natural rather than rigid.
* **Roadblock and checkpoint** snaps and aligns to a road, line or map point in military, civilian
  or mixed styles, placing barriers, wrecks, sandbags, hedgehogs, barbed wire and an optional guard
  shed.
* **Trenches** carves a zigzag trench into the terrain along a line, paints dirt on the mask and
  adds parapet sandbags, timbers/crates and barbed wire in front.
* **Tourist trail** follows a polyline or road (with smooth Bezier curves and side offset like
  roads), paints a narrow ragged footpath, clears trees and bushes from the corridor (restoring them
  if the generator is removed or re-run) and places colored trail marker poles, a start map board
  and resting benches.
* **Objects on bends** places objects only along the curved stretches of a road or line (defaulting to
  metal highway guardrails with sloped end pieces on the outer side of bends). Set **Max curve radius**,
  **Min bend angle**, **Side of the bend** (outer, inner or both), **From the middle**, **Extend ends**,
  **Merge gaps** and **Spacing**. Drop it on a road (classic or generated), a drawn line, or the whole map.
  On the whole map, **Which roads of the map** keeps to roads in towns and cities, in villages or
  outside settlements, and **On the map, measure from the edge of the road** puts the objects equally
  close to narrow and wide roads. **Crash barriers on bends** is set up that way for the roads between
  the settlements.
* **Road verges** follows roads or lines: a verge surface, bushes beyond it and now and then a
  sign, a row of posts (poles, lamps) and stops with a platform. Dropped on the map, it follows
  every road, every railway or both.
* **Railway surroundings** is the same generator set up for tracks: a gravel ballast verge,
  bushes, signals, a row of telegraph poles and now and then a small station with its platform.
* **Wrecks and road decals** puts places with wrecks along roads: a jam of cars in a lane, a crash
  of two or three, or a car left on the verge, with oil stains under them, and cracks, patches and
  tyre marks on paved roads. Cars face the way the traffic of their lane goes; **Turn of the
  wrecks** turns them all (for models that face another way), and the random turn of cars in a
  jam and on the verge can be set. **Most metres from the middle** limits how far decals lie from
  the middle of the road, and **Keep decals inside the road** keeps wide ones nearer the middle so
  their edges stay on the road. **Debris** throws rubble and other models beside the road: how many
  **Per km**, **Nearest to the middle m** and **Furthest from the middle m**. On the whole map, **Which
  roads of the map** keeps to roads in towns and cities, in villages or outside settlements, so each
  can have damage of its own.
* **Things round buildings** dresses the buildings already on the map by their kind: woodpiles,
  bins and kennels at houses, pallets, barrels and tyres at works, sandbags and crates at military
  buildings, hay and logs at farms. Some stand against the walls, along them, the others free
  nearby; none inside another building or on a road. The game's models do not say where their
  doors are, so a thing can end up in front of one: move it, or run again with another seed.
* **Snow on buildings** lays a layer of snow on the roofs, sills, porches and ledges of the
  buildings and other things already on the map (in **Built-in > Generators > Objects in areas**).
  Drop it on the map, or on a polygon to cover only what is inside it. Under **Put snow on** choose
  the groups: *Buildings*, *Other structures and props* (sheds, shelters, containers, tanks, tents,
  piles of wood, crates, rubbish), *Wrecks*, *Walls and fences* and *Rocks and stones*. Trees and
  bushes never get snow. The snow is made from each thing's own model: it lies where snow falls
  from above, not under eaves, runs deep against chimneys and walls, thins out on steep roofs and
  comes down softly to nothing at the edges and where a roof gets too steep. It bridges gaps
  narrower than 30 cm (between logs, boards or the parts of a car), lies on glass (a windscreen,
  a sunroof) as on the roof round it, and leaves out bits too small or too thin to see well.
  Through an open window in a roof it falls on the floor inside, and comes down to nothing round the edge.
  Where a roof, a shelter or another thing is over
  something (a car under a carport, timbers half under a shed), no snow lies under it; trees,
  wires and poles do not keep snow off. Set **Snow depth**,
  **Max roof slope** (steeper roofs stay bare) and **Soft edge**. **Smooth edges** shades the snow smoothly over gentle bends, like *Shade Auto Smooth* in Blender, and keeps sharp edges sharp; turned off, every face of the snow is flat, like *Shade Flat*. Each kind of building gets one
  snow model, with LODs, written into `P:\<map id>\generated_snow`; Build packs that folder into
  `generated_snow.pbo`. The snow has its own texture; **Snow textures of Sakhal** uses the game's
  instead (Sakhal is part of the Frostline DLC). Without it, **Own texture and material** sets the look:
  pick a **Colour texture** (a `.paa`, or a PNG, TGA or JPG, which is turned into one), and under
  **Material settings** the normal map (`_nohq`), the shine (`_smdi`) and the numbers of the
  material. The editor makes the `.rvmat` from them; what you leave empty is as on the snow of
  Sakhal. The `_nohq` and `_smdi` next to the colour texture you pick are filled in for you. **Own
  material (.rvmat)** takes your own material instead; it has to be a text file, not a binarised
  one. **Texture repeat m** sets how many metres one repeat of the texture covers. Build packs your
  files with the snow, so the map needs no other mod. Run the generator again after a change. Steps on the snow sound like steps on snow and
  leave the same puffs of snow as on Sakhal, on any map and with either texture. No stash can be
  dug in the snow on a roof. Run the generator again after you add buildings.
  **Icicles at the eaves** hangs icicles from the low edges of roofs: houses, sheds, shelters and
  porches. They hang in groups with gaps between them, many short ones and a few long ones.
  **Longest icicle m** and **Amount of icicles** set how they look. There are none on tanks,
  containers, pallets, walls, bridges or wrecks, none at gables, and none where the roof does not
  come out over the wall, is too steep for snow or is less than about 2 m over the ground. They
  end above the head of a player who walks under them, and nobody bumps into them. They are part
  of the snow model of the building, so the map gets no more objects. Off unless you turn it on.

  ![Icicles at the eaves of a house and of a shelter, none at its gable](screenshots/icicles.jpg)

  Glass gets snow only when it is nearly flat (a sunroof, a glass roof), and then it is seen
  from inside too; windscreens and side windows stay clear. Parts that open (the doors,
  boot lid or bonnet of a wreck, as the game's config of the thing names them) get no snow, and
  none lies under them, so nothing is left hanging in the air when one is opened.
  To keep snow off some things, as with the satellite bake: turn off **Snow on its objects** in the
  menu of an object layer, right click a model in the Outliner or the Content Browser and choose
  **Leave out > Snow**, or add a part of a model path (such as `\wrecks\`) under
  **Left out of the snow** in the generator's settings. The list belongs to the map, so every snow
  generator uses it. Things left out get no snow, but still keep it off what is under them.
  Run the generator again to take the snow off them.

  The settings of the Snow on buildings generator in the Details, from the top down: what gets snow, the depth and the soft edge, and your own texture and material.

  ![Snow on buildings: the things that get snow, snow depth, the steepest roof and smooth edges](screenshots/snow-1.jpg)

  ![Snow on buildings: snow depth, soft edge, Snow textures of Sakhal and Own texture and material](screenshots/snow-2.jpg)

  ![Snow on buildings: the colour texture, the material settings and the texture repeat](screenshots/snow-3.jpg)
* **Ivy on buildings** grows vanilla ivy and dry climbing vines from the game
  (`dz\plants_bliss\building\ivy_*.p3d`) on buildings and other structures already on the map (in
  **Built-in > Generators > Objects in areas**). Drop it on the map for the whole world, or on a
  polygon to cover only the buildings inside it. Plants take root where a wall meets the ground. Each
  has a bushy base and a few tongues that climb the wall, thinner towards the top, and no piece hangs
  in the air. Windows, doors, interior rooms and walls pressed against a neighbouring building stay
  free, and so do walls that start high over the ground. *Ivy density* sets how many plants there are
  and how wide they grow, *Prefer lower walls* how high they climb. With *Ivy on roofs*, ivy that
  reaches the eaves goes on over the edge of the roof. Because it uses only vanilla game models, it
  needs no extra mod or PBO. Under **Left out of the ivy** you can skip specific models or folders.
* **Underground passage** (**Cave**, **Mine adit**, **Underground bunker**, or a custom
  **Underground** `.dzkit`) lays a hollow, walkable underground passage along a polyline: natural
  rock caves with 3D organic rock walls, timbered mine adits with wooden frames, lagging, optional
  narrow-gauge mine rails and lamps, or reinforced concrete bunkers. Open entrances cut terrain
  holes with a terrain-matched collar, add underground darkness and transition zones to
  `cfgundergroundtriggers.json` in the mission, and write their models to
  `P:\<map id>\generated_underground` (packed into `generated_underground.pbo` at Build).
* **Cableway and ski lift** builds a lift along a line drawn up a slope, from the game's own models (in
  **Built-in > Generators > Objects along lines**). **Style** is a *Ski lift* or an *Industrial
  cableway*. A station stands at each end of the line and towers between them, **Tower spacing m**
  apart; the ski lift rounds this to whole 20 m, the length of its rope. **Span ropes** hangs the ropes
  from tower to tower, tilted with the slope. The industrial cableway can have **Hanging carts** too,
  **Cart spacing m** apart.
* **Road damage zones** are the same generator laid on polygons: draw a shape over a part of the
  map and drop *Road damage zone: light*, *medium* or *heavy* (in **Built-in > Generators > Objects
  in areas**) on it. Only the roads inside the polygon are hurt, classic and generated ones;
  bridges and tunnels are left alone. Light has cracks here and there, medium many breaks, a few
  wrecks and some dirt, heavy shell craters, burn marks, crashed cars and rubble. Zones can lie one
  inside another, such as a bombed quarter in a town that is worn all over: each adds its damage
  and leaves the places another zone has used. Dropped on a shape layer, one generator makes a zone
  of each of its polygons. How much of everything there is, and which models, can be changed in the
  Details.
* **Group of buildings** (called Settlement before) scatters buildings round a point without
  streets. For a village or a town use [Villages, towns and cities](#villages-towns-and-cities).
  It can take the game's buildings of a village, town, farm, industrial area or military base from the work drive, gives each building a yard with its own surface, and fences
  some of the plots, leaving the side to the street open.
* **Fence** sets wall or fence pieces along a line. With *Join the pieces at corners*, two more
  options help thick walls: *Close the corners of thick walls* lets the pieces on both sides of a
  corner reach past it by half the thickness of the wall, so the outer edge closes (where a wall has a
  pillar at one end, the pillar stands centred on the corner and the other wall ends in its middle).
  The panel shows how thick the pieces are at their ends, and *Set the reach at corners by hand* lets
  you choose how far the piece before and the piece after a corner reach past it; *Corner object*
  stands a post or corner piece (for example `Wall_IndVar1_Pole` or `Wall_CBrk_Corner`) on every
  corner and stops the pieces at its sides. Both can be used together.

  *End stretches with shorter pieces* fills the end of each stretch, where a whole piece does not
  fit, with shorter pieces instead of pushing all pieces over each other. They come from the
  *Shorter piece* you choose, the other pieces of the preset, and the same fence in other lengths
  from the game (`Wall_IndFnc_3` for `Wall_IndFnc_9`, `Wall_Fen3_4` for `Wall_Fen3_8`, ...).
  When no combination fits, the stretch is laid as before.

  *One fence on shared borders* (on by default) lays a single fence where neighbouring plots
  meet. When a Fence generator works on a layer of plots, the first plot gets the fence on the
  border it shares with the next one. When two Fence generators meet, the older one keeps the
  fence. Group of buildings fences its yards the same way.

  *Wickets, gates and gaps* puts openings into the fence. Add one with a button, then click the
  fence on the map to place it (or type its distance from the start of the line):
  * **Wicket** and **Gate** leave a gap with their own object, or two leaves of a gate. A gate can
    also go wherever a road or track crosses the fence.
  * **Empty gap** leaves the fence open, as wide as you set (0 is one fence piece).
  * **Damaged stretch** lays damaged pieces in place of the whole ones, as long as you set (0 is the
    one piece nearest to the point). If you leave *Damaged piece* empty, it takes the damaged pieces
    of the fence's object preset. A preset can keep its damaged piece at a small weight, such as 1
    for the whole piece and 0.1 for the damaged one (or 0.01 for almost never), so it shows up
    rarely elsewhere and always in the stretch. Without damaged pieces in the preset, the editor looks for the game's
    damaged copies of the pieces on the work drive (`Wall_Fen3_D` for `Wall_Fen3_4`,
    `Wall_Fen1_5_Hole` for `Wall_Fen1_5`, ...).

  *Postboxes and bins at wickets and gates* stands one of the game's postboxes or bins
  (`Misc_PostBox1`, `Garbage_Bin`, `Garbage_Bin2`, or models and presets of your own) beside the
  wickets and gates; *Share* sets how many of them get one. It stands outside the fence, facing
  away from it. Outside a closed outline is away from its middle; on an open line it is the right
  side, and *Inside the fence* turns it round. The game's postbox and bins face the right way by
  themselves; *Turn °* turns models of your own that do not.

  Projects with gaps and damaged stretches still open in 0.7.0, which lays a whole fence there.

[Back to the guide](guide.md)
