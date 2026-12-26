# Sample kits: bridge, tunnel and track parts, and a place-name sign

Sample parts for the bridge, tunnel, track and underground kits of DZ World Editor: a concrete girder bridge
(span, end, pier), a pylon that makes the same bridge hang from cables, a vaulted concrete tunnel
(tube, portal), a timber railway track (track, buffer stop, level crossing, track on bridges) and a
timbered mine adit (corridor, portal, end cap), as glTF files with their textures, and a Blender
file for each part.

Open **Make a kit > Bridge...**, **Tunnel...**, **Railway track...** or **Underground...** in the
content browser of the editor and choose these files for the parts. How they are made, and how to
make your own: [Making models for bridge, tunnel and track kits](../../docs/model-kits.md).

The folder `sign` has a style of [place-name signs](../../docs/shapes.md#place-name-signs) with its
own textures, a village sign of old planks:

* `village-sign-of-planks.dzkit` is the ready kit. Add it with **Make a kit > Import kits...** or drop
  it on the editor's window, then choose it in **Key points > Place-name signs > Look**.
* `front.png`, `end.png` (for those who leave), `back.png`, `post.png` and `normal.png` are its
  pictures, and `look.json` its sizes, colours and font.
* `make_sign_sample.py` makes the pictures again (Python with numpy and Pillow).

How to make your own: [Signs with your own textures](../../docs/model-kits.md#signs-with-your-own-textures).

`make_kit_samples.py` makes all the parts of the other kits again in Blender (name parts after the folder, such as
`track-track track-buffer`, to make only those):

```powershell
& "C:\Program Files\Blender Foundation\Blender 4.2\blender.exe" -b --factory-startup -P make_kit_samples.py -- .
```

The models and textures are made by the script alone, from numbers: no files of anyone else are
in them.
