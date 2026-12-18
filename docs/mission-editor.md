# Mission editor

The **Mission** mode (key 9) edits the server mission of the map: the folder the server
reads from `mpmissions\dayzOffline.<world>`. The mission lives in `mission\` of the project
and is written there exactly as the server reads it. The mission editor is an experimental
feature: turn it on with *Edit > Settings > General > Show experimental features*.

![The mission editor with the loot table](screenshots/mission.jpg)

The left panel of the Mission mode chooses what the map shows (event spawns, player spawns,
territories, effect areas, safe positions, underground triggers, breadcrumbs, map groups, area flags)
and the tool the map uses: select and move, or place one of these. **3D view distance** (default
`800 m`, `50–15000 m`, saved in editor settings) limits how far from the camera mission markers and
event-group model previews are drawn in the 3D view, keeping large missions smooth. **Mission
editor** opens the window with a grouped left sidebar and an **Overview** dashboard showing clickable
counts and the mission files.

![The Overview tab of the Mission editor: the counts of the mission and its files](screenshots/mission-overview.jpg)

* **New mission for this map** makes every file a server needs, with the game's defaults,
  a blank `areaflags.map` over the map and one player spawn at the map's spawn point.
* **New mission with the economy of the game** starts from the economy of a world of the game
  (`DZ\worlds\<world>\ce`): its loot, events and prototypes, with map groups made from this map's
  buildings and infected zones at its villages and towns. Vehicles, events and area flags are still
  to be placed on the map.
* **Import a mission** reads a mission folder as it is.
* **Adapt a mission of another map** keeps the economy of a mission (types, events, globals,
  weather, prototypes...) and drops what was placed on the other map: event spawns, player
  spawns, territory zones, effect areas, triggers, map groups, cluster files, area flags and
  persistence.
* **Export** (Mission editor, or *File > Export > Server mission*) writes the folder anywhere;
  **Play** starts the test server with it.

The map carries its own Central Economy, as the worlds of the game do: export writes the project's
mission to `<map>\ce` with a config of its own, `ceFiles` of the world config points at it, and the
build packs it as `ce.pbo`. A `ce` folder the editor did not write is left alone.

Files nobody edited are copied byte for byte. Edited files are rewritten with the indentation
and line ends they had; comments and elements the editor does not know stay where they were.
Every vanilla mission of BohemiaInteractive/DayZ-Central-Economy reads and writes back without
losing anything (`DZWE_CE_DIR=<checkout> cargo test -p dz-core mission`).

## Zones from the map

**Zones from the map** on the Overview tab makes the player spawns, the animal territories, the
infected zones and the spawns of crashes, convoys and vehicles of the mission from what the map
looks like: its sea, forests, fields, buildings and roads. One click is one step of undo.

Infected and animals only appear in the game when the map has a navmesh. Without it the server
logs "Unable to load navmesh" and places none of them. The card warns you and has a
**Generate navmesh...** button; the next build packs the navmesh into the map. If you saved
the navmesh under another name (NavMeshGenerator often leaves out `.nm`), the build renames it
`navmesh.nm`, the name the game reads.

* **Preset**: **Vanilla** makes as much of everything for the land of the map as Chernarus has.
  **Hardcore** has fewer animals to hunt and vehicles to find, more wolves, bears and infected,
  fewer crashes and convoys, and players spawn in fewer groups far apart. **PvP** has more crashes,
  convoys and vehicles, fewer wolves, bears and infected and more spawn groups closer together. A preset only sets the
  numbers below; change any of them after it.
* **Player spawns**: groups of spawn positions along the coast, near towns, on flat open ground
  that is not in the water, in the forest or on a building. A map without sea gets them along its
  edge. Islands get none. Each group is named after its nearest town key point (`WestCherno`, as
  the game names them). The same places get a second set of positions for players that change
  servers (`hop`) or travel (`travel`). **Groups**, **Spawns per group** and **Between groups** set
  how many there are and how far apart.
* **Animals**: red deer, roe deer, wild boar, wolves and bears in the forests, cattle, sheep and
  goats, pigs and hens at the villages, hares on the fields and foxes at the forest edge. Each herd
  gets its own territory with zones to graze, rest and drink (wolves hunt instead of graze). The
  files are added to `cfgenvironment.xml` with the animal they hold, as the game's missions have
  them. Islands of at least 4 km² get animals too. **Density** 1 makes as many herds for the land
  of the map as Chernarus has (35 red deer herds, 24 wolf packs, 882 hare zones... on 181 km²).
  Deer, boar, wolves and bears follow the forest instead: a map with less forest than Chernarus
  (trees on 61% of its land) gets fewer of them. They rest in the forest and graze on the meadows
  right at its edge. Small woods count too. Animals drink at ponds, lakes and rivers, not at the
  sea, and no zone reaches into the water or onto the beach.
  **Wolves and bears** makes more or fewer of them than of the other animals.
* **Where it lives**: next to each animal a habitat preset says where its territories lie and
  where it feeds and rests. Every animal of the game has its own, chosen from field studies of
  the real animal; pick another one for any animal, including the animals of a mod:
  * **Forest and its edge** (red deer), **Woods and fields** (roe deer), **Forest by water**
    (wild boar), **Remote forest** (wolves), **Mountain forest** (bears);
  * **Pastures by villages** (cattle), **Hill pastures** (sheep and goats), **Farmyards** (pigs),
    **In villages** (hens), **Fields and meadows** (hares), **Edges and scrub** (foxes);
  * for animals of mods and other maps: **Rocky highland** (mouflons, wild goats),
    **Open country** (reindeer, bison), **Riverbanks and wetlands** (monitor lizards, beavers)
    and **Edges of towns** (stray dogs).

  An animal of a mod gets a guess from its name (a mouflon the rocky highland, a reindeer the
  open country), else the habitat of the animal it is laid out like. Each habitat lists the
  places it likes best first; where the map has none of them near a territory, the next ones
  are used. Forest habitats get as many herds for the forest of the map as Chernarus has for
  its forest.
* **Infected**: zones in `env/zombie_territories.xml` over the buildings of the map, a territory
  for each kind, as the game has them. What a building is comes from the folder of its model:
  * **Towns** (`InfectedCity`): blocks of flats, tenements and shops;
  * **Villages** (`InfectedVillage`): houses of villages;
  * **Lone buildings** (`InfectedSolitude`): lone houses and farms in the wild;
  * **Military** (`InfectedArmy`), **Industry**, **Medical**, **Police**, **Firefighters**,
    **Churches**, **Prison** and **Castles** (`InfectedSpooky`): their own buildings.

  Towns and villages within about 2 km of the coast get the `Tier1` kinds, where players start,
  and big military bases inland `InfectedArmyHard`. On Chernarus this gives about as many zones
  of each kind as the game's own (840 against 768). **Infected in a zone** sets their `dmin` and
  `dmax`: 1 is as on Chernarus. Kinds the mission has no event for are left out and listed.
  Police, medics and firefighters keep to their station and its yard (30 to 45 m instead of the
  50 m of Chernarus), and a zone by the sea or a pond is made smaller so that it stays on land.
* **Tiers** (off at first): paints the `Tier` value flags of the mission (`Tier1` to `Tier4` as
  `cfglimitsdefinition.xml` lists them) into `areaflags.map`, so that the loot of each tier spawns
  in its part of the map. Each cell gets one tier; tiers painted by hand are replaced, other value
  flags such as `Unique` stay.
  * **Count from**: the coast (Tier1 along the sea, higher tiers further inland, as on
    Chernarus), the edge of the map, or the fresh player spawns. **Auto** takes the coast, or the
    spawns on a map without sea.
  * Each tier is a band with its **share of the land**, from the start outwards (Chernarus:
    20 %, 38 %, 42 %). With four tiers or more, the highest one goes round the **big military
    bases** far from the start instead (as Tier4 round the north-west airfield and Tisy), within
    **Round the base** metres of their buildings.
  * **Smooth edges** makes the borders between the bands soft curves instead of the line of the
    coast. On Chernarus the result has the same tier as the game's own on three quarters of the
    land.
* **Events**: spawn positions in `cfgeventspawns.xml` for the events of `db/events.xml`:
  * helicopter crashes on clearings and fields near a road, away from towns;
  * military convoys on roads outside towns: 4 to 6 wrecks one after another along the road, as a
    group in `cfgeventgroups.xml`;
  * police situations on roads at the edge of towns: police and civilian cars with a roadblock at
    each end, also as a group;
  * cars and motorbikes parked at the side of the roads in towns and villages, trucks in yards next
    to the road, and boats on the shore.

  **Crashes and convoys** and **Vehicles** set how many: 1 is as many for the land as on Chernarus
  (95 helicopter crashes, 23 convoys, 111 trucks...). An event that the mission does not have in
  `db/events.xml` gets no spawns; the card lists them. A mission made with the economy of the game
  has them all.
* **Animals and events of the mission**: animals and events the mission has that are not
  the game's own (from another map such as Sakhal or Nasdara, or from a mod) are listed under the
  game's ones.
  * An animal is laid out like the animal of the game whose zones it needs, worked out from its
    `behavior` in `cfgenvironment.xml`: reindeer like red deer, dogs like wolves, mouflons like
    sheep, monitor lizards like hares (with their own zone name). Pick another one in its list.
    When the mission has animals in `cfgenvironment.xml`, only those are ticked at first: the
    game's animals it leaves out (red deer on Sakhal) stay unticked.
  * An event with fixed spawns gets a place: on clearings near roads, beside the roads of towns,
    in yards or on the sea. Boats go on the sea, vehicles and police cars beside roads, crashes
    and crates on clearings. Events with no guess (bonfires, containers) have no place until you
    pick one. The number is how many spawns it gets at a density of 1: what the mission has, or
    6 for each of its `nominal`.
* **Replace what is there** clears the spawn groups, the territories of the files it writes, the
  infected zones of the kinds it places and the spawns (and groups) of the events it places before it adds the new ones. Turn it off to add to
  them. A different **Seed** gives other places.

On Chernarus itself the zones and spawns come out in the same numbers and much in the same places
as the game's own. The forests and buildings are counted from the objects of the map and the roads
from its roads, so place them first. A headless run that also draws the result:
`cargo run --release -p dz-core --example mission_zones -- <project folder> picture.png` (add
`events` at the end to draw only the events).

## Some of the tabs

![The Player spawns tab: the parameters of fresh spawns and their groups](screenshots/mission-players.jpg)

![The Weather tab: overcast, fog, rain, wind, snowfall and storms](screenshots/mission-weather.jpg)

![The Economy tab: the global numbers of the economy, with what each does](screenshots/mission-economy.jpg)

![The Gameplay tab: the settings of cfggameplay.json](screenshots/mission-gameplay.jpg)

## Files

| File | What it controls | Where to edit it |
|---|---|---|
| `init.c` | Starts the economy, resets the date, gives new characters their items | init.c tab: date reset, time of day at server start, health of starting items, CE export calls, the whole script |
| `cfgeconomycore.xml` | Root classes, defaults and logging of the economy; extra files in `ce` folders | Economy tab, Files tab (*Create CE file* / *Unregister CE*) |
| `cfgenvironment.xml` | Which `env` files each animal and infected territory uses | Territories tab |
| `cfgeventgroups.xml` | Objects an event spawns together (trains with wagons) | Events tab, Files tab |
| `cfgeventspawns.xml` | Where each event may spawn, with zones and groups | Events tab, *Event spawn* tool on the map |
| `cfgplayerspawnpoints.xml` | Spawns of fresh players, after hopping and after travel, with their parameters | Player spawns tab, *Player spawn* tool, groups from key points, zones from the map |
| `cfgrandompresets.xml` | Named sets of cargo and attachments with chances | Spawnable types tab (*Random presets*) |
| `cfgspawnabletypes.xml` | Cargo, attachments, damage and hoarder flag items spawn with | Spawnable types tab (*Spawnable types*) |
| `cfgweather.xml` | Overcast, fog, rain, wind, snowfall, storms | Weather tab |
| `cfgignorelist.xml` | Types the cleanup leaves alone | Files tab (also flagged in Distribution and Spawnable types) |
| `cfglimitsdefinition.xml` | Names of categories, tags, usage and value flags | Economy tab (limits); their order is the bit order of `areaflags.map` |
| `cfglimitsdefinitionuser.xml` | Named groups of usage and value flags | Economy tab |
| `cfggameplay.json` | Stamina, base building, map, UI and other gameplay settings | Gameplay tab |
| `cfgeffectarea.json` | Contaminated and other effect areas, safe positions | Effect areas tab, *Effect area* and *Safe position* tools, areas from shapes |
| `cfgundergroundtriggers.json` | Trigger boxes darkening the view underground, breadcrumbs | Effect areas tab, *Underground trigger* tool |
| `mapgroupproto.xml` | Loot points of each building class | Map groups tab; 3D loot point editor from the Content Browser right-click menu |
| `mapgrouppos.xml` | Buildings of the map that hold loot, with position and angles | Map groups tab: made from the placed objects |
| `mapclusterproto.xml` | Loot of clusters (fruit trees, stones) and the models that are clusters | Map groups tab |
| `mapgroupcluster*.xml` | Cluster objects of the map | Made from the placed objects; otherwise copied as they are |
| `mapgroupdirt.xml` | Dirt piles; usually empty | Files tab |
| `db/types.xml` (and type files of `ce` folders) | Every item: nominal, min, lifetime, restock, quantities, cost, flags, category, usage, value, tags | Loot tab: prefix search, filters, merged view, model tooltips, bulk edit, Distribution jump |
| `db/events.xml` (and event files of `ce` folders) | Dynamic events and their children | Events tab: children (`deloot`, `secondary`, `trace`), spawner warnings, map spawns with camera jump |
| `db/globals.xml` | Global numbers of the economy | Economy tab, with what each does |
| `db/economy.xml` | Which parts start, load, respawn and save | Economy tab |
| `db/messages.xml` (and message files of `ce` folders) | Server messages and scheduled restarts | Messages tab |
| `env/*.xml` | Territory zones of animals and infected | Territories tab, *Territory zone* tool, zones from key points, zones from the map |
| `areaflags.map` | Usage and value flags over the map | Area flags tab, *Paint area flags* tool, fill from shapes |
| `storage_*` | Persistence: what is on the map now | Overview: size, wipe; export copies it only when asked |

Anything else (mod configs, `config.cpp`, `pra\...`) is kept and copied. The Files tab edits
every XML and JSON file as a tree and `.c` files as text.

## areaflags.map

Little-endian: cells across, cells down, world width and height in metres (four `u32`), then
the usage layer (`u32` bits per cell, then the cells) and the value layer (bits per cell, then
the cells). Rows start at the south edge (z = 0). Cells smaller than a byte fill it from the low
bits. Bit *n* of a usage cell is the *n*-th usage flag of `cfglimitsdefinition.xml`, bit *n* of a
value cell its *n*-th value flag. The game uses 32 bits for usage and the next power of two of
the number of value flags (8 for five, 4 for four).

## mapgrouppos.xml

`pos` is the position of the object as the WRP stores it; `rpy` is roll, pitch and yaw in
degrees, the yaw turning from the north towards the east (`atan2(dir.x, dir.z)` of the model's
direction vector); `a` is 90° less the yaw, wrapped to (-180, 180]. Checked against the
binarised Chernarus WRP.

## mapgroupproto.xml (3D loot point editor)

![The Map groups tab: the prototypes of mapgroupproto.xml and the buildings of the map](screenshots/mission-mapgroups.jpg)

When the project has a server mission, right-click any building model in the **Content Browser**
and choose **Edit loot points (mapgroupproto.xml)...** (or **Add to mapgroupproto.xml...** when
the building has no entry yet) to open a standalone 3D preview and editor window:

* **3D navigation**: uses the same GPU 3D fly-camera as the main terrain view — hold RMB and fly
  with WASD/QE (Shift for faster movement, wheel while holding RMB for speed), wheel to zoom, MMB
  to pan, `F` to frame the selected point, or use the **Iso**, **Top**, **Front**, **Side** and
  **Inside** camera presets to fly straight inside rooms.
* **Cut roof**: slides a horizontal clip plane down through the building in real time so upper
  floors and interiors are easy to inspect.
* **Placing and editing points**: the 3D view renders both the building and its visual **Proxies**
  (furniture, tables, shelves). Turn on **Click 3D to add** and click any floor, table or shelf
  (with a live target ring) to place a `<point>` in model coordinates (relative to the model's
  bounding centre, matching DayZ). On the selected point, drag the 3D **X/Y/Z gizmo** arrows to
  fine-tune its position, drag the horizontal **range ring** to resize `range`, or drag the top
  **H** handle to adjust `height` clearance; drag the divider between the left inspector and the 3D
  view to resize the layout. Edit group `lootmax`, `deloot`, `usage` and `value` flags, containers (`lootFloor`,
  `lootshelves`...) with `categories` and `tags`, and each point's `pos`, `range`, `height` and
  outdoor `flags="32"`, then click **Save to mapgroupproto.xml**.

## Checks

![The Check tab with the warnings of a mission](screenshots/mission-check.jpg)

The Check tab looks at the references between files: categories, tags, usage and value flags
the limits do not define, presets, event groups and files that are named but missing, events
with fixed positions but no spawns, spawner prefixes and `min`/`max` rules, zones naming no event,
places outside the map, duplicate types or presets, negative numbers or out-of-range quantities,
attachment slot compatibility and public `scope` against `CfgVehicles` on the work drive,
message `<time>` syntax and the 1151-byte text limit, prototypes for the buildings in
`mapgrouppos.xml`, and whether `areaflags.map` fits the map and the 32-bit flag limits.

## Static events and event groups

![The Events tab: the list of events of events.xml](screenshots/mission-events.jpg)

Static events (`StaticMilitaryConvoy`, `StaticTrain`, `StaticPoliceSituation`...) have no
`<children>` in `events.xml`. Each `<pos>` of the event in `cfgeventspawns.xml` names a
`group` of `cfgeventgroups.xml` and gives the absolute height `y`; the game places every
`<child>` of the group at the spawn plus its `x`, `z` offset (along the axes of the map; every
vanilla group spawn has `a="0"`), at `y` over the spawn when the child has one, else on the
ground, turned by its `a`. `deloot="1"` with `lootmin`/`lootmax` gives the object loot of the
dynamic event; `spawnsecondary="false"` keeps the secondary event (infected) away from it.
The `<zone>` of the event sets the infected around each spawn.

The map draws the objects of the group around each spawn (filled: with loot). The Events tab
lists the groups an event places and edits them as a table; a group can be made from props
placed on the map: select them, name the group, and the first object becomes the spawn. Class
names are guessed from the models (`StaticObj_`/`Land_`, optionally `_DE`) and can be changed.

The class of each object gives its model through `CfgVehicles` of the configs of the work
drive (read once in the background, inheritance included). The Mission mode draws what every
event places as its model at each spawn: every object of the group of a spawn, and at a spawn
without a group the object the event spawns most of (the car of `VehicleSedan`, the wreck of
`StaticHeliCrash`). In 3D these models are tinted amber, the colour of
the event spawns; the 2D view outlines each of them in that colour (lighter when it holds loot),
so you can tell them from the objects of the map. **Objects of events as models** in the
Mission panel turns them off. In the asset browser the context menu of a prefab
makes a new event group laid out as the prefab (its middle stands at the spawn) or adds it to a
group; the class of each object is the one the configs give
the model (the `_DE` variant when asked for). The mission editor can be a window of its own
(the pop-out button in the title bar), outside the program and on another screen.

## Loot distribution map (Distribution tab)

![The Distribution tab, with the list of items to analyze](screenshots/mission-distribution.jpg)

The **Distribution** tab shows where any item from `types.xml` can spawn across the map. Start typing
in **Type** to filter the live list of items below it and click any entry (or click **Analyze**) to compute its spawns:

* **Sources checked**: buildings (`mapgroupproto.xml`, `mapgrouppos.xml` and `areaflags.map`),
  static event objects (`deloot` / `lootmax`), direct event children, infected territory zones,
  clusters (`mapclusterproto.xml` and `mapgroupcluster*.xml`), dispatch proxies and parent
  containers in `cfgspawnabletypes.xml` and `cfgrandompresets.xml`.
* **Map overlay**: toggle **Show on map**, **Heatmap (25 m)** (rendered smoothly over the 2D/3D
  terrain in green–yellow–red, matching **Object density**) and **Markers** to view individual
  points over the heatmap. Filter by **Layers** or **Value tiers**, and click **Next instance**
  or the crosshair button on any source row to fly the camera there.
* You can also jump straight here from any type's details pane via the **Distribution** button.

## Spawnable types & random presets (Spawnable types tab)

![The Spawnable types tab](screenshots/mission-spawnable.jpg)

Dedicated editor for `cfgspawnabletypes.xml` and `cfgrandompresets.xml` files:

* Switch between **Spawnable types** and **Random presets** (`<cargo>` and `<attachments>`).
* Edit `hoarder`, `unique`, `<damage min max/>` (showing the file's default range), `<bind name/>`,
  `<subcounter min max/>` and `<spawn batch/>`.
* Edit `<cargo>` and `<attachments>` blocks with `chance`, preset linking, per-item `quantmin`/`quantmax`,
  `equip`, per-item `<damage>`, and nested child blocks.
* **Exact item odds & roll preview**: each item displays its resolved DayZ 1.30 spawn percentage;
  click **Preview (Roll)** to simulate a full spawn roll through nested presets and `cfgignorelist.xml`.
* **Slot compatibility**: attachment blocks check items against `CfgVehicles` attachment and
  magazine slots on the work drive (`ClassIndex`), and offer **Add by slot...** to pick fitting
  attachments or magazines.
* **Refactor presets & bulk edits**: **Merged view** previews the final merged result across all
  loaded files; **Extract** moves a block's inline items into `cfgrandompresets.xml`; **Inline**
  expands a preset into inline items; **Rename with refs** updates both the preset and every
  referencing block; **Bulk edit** scales chances, replaces/removes items or clears `<damage>` across
  files.

## Types, Events, Messages and CE files upgrades

* **Types prefix search & filters**: search supports `c:` (category), `u:` / `u:@` (usage / user
  group), `v:` / `v:@` (value / user group), `t:` (tag) and `f:` (flags). Filter by **Overridden**,
  **Spawning**, **No spawn** or **No category**; toggle **Merged** to inspect load-order merges
  and per-field source files, and **Human time** to read `lifetime` and `restock` in minutes/hours/days.
  Bulk editing also supports **Add delta** (`+/-`), and **Used in** provides clickable links into
  **Spawnable types** and **Events**.
* **Events**: edit `deloot`, `spawnsecondary` and `trace` flags on `<child>` entries, preview merged
  multi-file events, see spawner prefix/configuration warnings, rename an event group across both
  `cfgeventgroups.xml` and `cfgeventspawns.xml`, and jump straight to any map spawn from the
  event's spawn list via its crosshair button.
* **Messages**: choose any `<ce type="messages">` file, schedule messages with `<time>`
  (`HH:MM[:SS] [DD[.MM[.YYYY]]]`), insert `#name`, `#port` and `#tmin` tokens with live preview,
  watch the 1151-byte UTF-8 counter and see ignored-field warnings.
* **Files**: create and register any CE XML kind (`types`, `messages`, `events`, `spawnabletypes`,
  `randompresets`) in any folder via **Create CE file**, or unregister a `<ce>` entry from
  `cfgeconomycore.xml` without deleting the XML file.

