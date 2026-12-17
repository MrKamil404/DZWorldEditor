# Satellite image

![The satellite tools](screenshots/satellite.jpg)

![The Satellite panel with the clone brush and the tools under it](screenshots/satellite-panel.jpg)

* **Bake objects** draws the objects as seen from above into the satellite image, organized into
  **What to bake** (selected objects or all, trees and bushes, road parts, water parts, and decals),
  **Left out when baking the whole map** (quick toggles and removable path chips such as `\wrecks\`),
  and **Appearance** (**Only what is above the ground** and **Blending**). **Decals too** paints road
  damage, manholes, crossings and the marks under wrecks with the see-through parts of their
  pictures, over the roads baked with them; only what stands clearly above a decal (a car, a roof, a
  tree) hides it. Baking the whole map can leave things out, so wrecks, rubbish or fences do
  not end up in the image: turn off **Bake into the satellite** in the menu of an object layer (the
  layers of a built map are sorted by kind), or right click a model in the Outliner or the Content
  Browser and choose **Leave out of the satellite bake**. Objects you select by hand are always baked.
* **Water** paints realistic ocean, river and pond water into the satellite image as a modifier:
  **Ocean / sea** shades water below sea level by depth with subtle ripples and optional
  **Shoreline foam**; **Rivers and ponds** paints placed water models by depth to the terrain bed.
  **Only what is above the ground** clips water meshes buried under hills, and **Leave out objects
  above water** keeps piers, bridges, rocks, boats and buildings standing above the water untouched.
  Choose **Natural**, **Coastal** or **Murky** style and **Blending**.
* **Clone brush** copies from another place of the satellite image or from a picture you load.
  Choose the source in the preview, then paint on the map.
* **Paint only where** limits the clone, adjust and colour brushes, and **Fill shapes**, to ground of a
  chosen height, slope, wetness, or distance to water and roads, as for the
  [surface brush](surfaces.md). Erasing ignores it.

* **Colour correction** changes the colours of the whole image or of shapes, and can be changed
  later. **Use legacy** makes brightness and contrast work as Photoshop's legacy mode.
* **Satellite from the mask** paints the image from the surfaces of the mask, with ragged soft edges
  between them, lighter and darker patches, the shading of the hills and water under the sea level.
  **Paint with** chooses how:
  * **Colours** gives each surface its colour with the light and dark pattern of its texture.
  * **Textures** paints with the textures themselves, which looks the most like a photo. No repeat of
    the texture shows, meadows are greener in some places and drier in others, and at the edges the
    surfaces grow into each other in uneven tongues. The textures of the game are dark and brown, so
    they are toned to the colours of the surfaces; **Colour of the texture** takes more of their own
    colour. A larger **Texture size m** shows more of the texture, and a wide **Edge between surfaces
    m** can wash out narrow paths. The textures are read from the work drive.
  * **Chernarus**, **Livonia** and **Sakhal** make it look like the satellite image of that map of
    the game. Chernarus has dark forests with the grain of their crowns and a soft shade beside
    them, and meadows greener in one place and drier in another. Livonia is greener, with pale
    stubble and a narrower shade by the forests. Sakhal has brown tundra, snow and forests with
    snow in their clearings, and its trees shade nothing. Farm fields come from the
    [Fields generator](generators.md), put on the polygons where you want them. The forests are
    where the mask has a forest surface, so paint one under your trees. The image is as dark as
    that of the game, which brightens it when it draws the ground. Small pieces of the satellite
    images of these maps are read from the work drive; without them simple patterns take their
    place.

  Each surface gets its colour in **Colours of the surfaces**: guessed from its name, or taken from
  the satellite image the map already has. A project without a satellite image gets one. It works on
  the whole map or on shapes. On shapes it fades into the image round them over **Width of the border
  m**, and the old image reaches into the new one in uneven tongues as far as **Ragged border m**, so
  there is no sharp line where they meet.

![Satellite from the mask, painted with the textures of the surfaces](screenshots/satellite-from-mask.jpg)

![Another map painted with Colours (left) and with Textures (right)](screenshots/satellite-from-mask-styles.jpg)

![The same map painted with Chernarus, with the forests of the Biomes generator on it](screenshots/satellite-from-mask-chernarus.jpg)

![Biomes of Livonia (left) and Sakhal (right) painted with Livonia and Sakhal](screenshots/satellite-from-mask-livonia-sakhal.jpg)

Every bake, clone stroke, correction and generated image is a **satellite modifier** in the
outliner: it can be hidden or deleted, and what it covered comes back. Everything the satellite and
mask modifiers make is part of the map when it is built.

Brushes can leave many modifiers behind. Right click a modifier of a brush (clone, adjust or colour
brush on the satellite, brush strokes on the mask) in the outliner and choose **Merge down** to
merge it into the one right under it, if that one is of the same brush and both are shown, or
**Merge all brush modifiers** to merge each run of neighbouring modifiers of one brush into one.
The image and the mask stay as they were; the merged modifier keeps the name of the lowest one, and
undo splits them again. In team work only your own modifiers are merged: merging takes the upper
one away, and a modifier of someone else would then go from their copy too.

[Back to the guide](guide.md)
