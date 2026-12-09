# Sample bridge, tunnel and track kit parts

Sample parts for the bridge, tunnel, track and underground kits of DZ World Editor: a concrete girder bridge
(span, end, pier), a pylon that makes the same bridge hang from cables, a vaulted concrete tunnel
(tube, portal), a timber railway track (track, buffer stop, level crossing, track on bridges) and a
timbered mine adit (corridor, portal, end cap), as glTF files with their textures, and a Blender
file for each part.

Open **Make a kit > Bridge...**, **Tunnel...**, **Railway track...** or **Underground...** in the
content browser of the editor and choose these files for the parts. How they are made, and how to
make your own: [Making models for bridge, tunnel and track kits](../../docs/model-kits.md).

`make_kit_samples.py` makes all of them again in Blender (name parts after the folder, such as
`track-track track-buffer`, to make only those):

```powershell
& "C:\Program Files\Blender Foundation\Blender 4.2\blender.exe" -b --factory-startup -P make_kit_samples.py -- .
```

The models and textures are made by the script alone, from numbers: no files of anyone else are
in them.
