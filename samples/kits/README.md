# Sample bridge and tunnel kit parts

Sample parts for the bridge and tunnel kits of DZ World Editor: a concrete girder bridge (span,
end, pier), a pylon that makes the same bridge hang from cables, and a vaulted concrete tunnel (tube, portal), as glTF files with their textures, and a
Blender file for each part.

Open **Make a kit > Bridge...** or **Tunnel...** in the content browser of the editor and choose
these files for the parts. How they are made, and how to make your own:
[Making models for bridge and tunnel kits](../../docs/model-kits.md).

`make_kit_samples.py` makes all of them again in Blender:

```powershell
& "C:\Program Files\Blender Foundation\Blender 4.2\blender.exe" -b --factory-startup -P make_kit_samples.py -- .
```

The models and textures are made by the script alone, from numbers: no files of anyone else are
in them.
