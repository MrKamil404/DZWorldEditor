"""Makes the sample bridge, tunnel and track kit parts of DZ World Editor in Blender.

Run it with Blender (4.2 or newer):

    blender -b --factory-startup -P make_kit_samples.py -- <out folder> [part ...]

It writes, into the out folder (only the parts named, when some are):

- bridge-span.gltf, bridge-end.gltf, bridge-pier.gltf: the parts of a concrete girder bridge;
- bridge-tower.gltf: a pylon, to make the same bridge hang from cables;
- tunnel-tube.gltf, tunnel-portal.gltf: the parts of a concrete tunnel;
- track-track.gltf, track-buffer.gltf, track-crossing.gltf, track-deck.gltf: the parts of a
  railway track (ballast, timber sleepers and steel rails 1.5 m apart), its buffer stop, a level
  crossing of timber boards and the track as it lies on bridges;
- textures/: the pictures they share (concrete, asphalt, gravel and timber: colour, normal and
  roughness);
- <part>.blend: each part on its own, to change and export again (one file each, as the names
  LB, PB, LE, PE and roadway must be the same in every part).

Everything is made the way the editor reads kit parts best (see docs/model-kits.md):

- metres, the road running along +Y (forward in Blender), its middle on X = 0 and its top at
  Z = 0 (for track parts, the ground at Z = 0);
- empties LB and PB (left and right where the road begins, at the lowest Y) and LE and PE
  (where it ends);
- a mesh named `roadway`: what is driven and walked on, not drawn;
- `UCX_` meshes: the collision, each one a closed convex part, cut every few metres along the
  road so it follows the road where a part is bent;
- `_LOD1` meshes: a simpler look for further away;
- loops every 2 m along the road, so a part bends smoothly with the road;
- materials made of a Principled BSDF with colour, normal and roughness pictures, or plain
  values (metal).
"""

import math
import os
import sys

import bmesh
import bpy
import numpy as np

ARGS = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
OUT = os.path.abspath(ARGS[0] if ARGS else os.path.join(os.path.dirname(__file__), "out"))
ONLY = ARGS[1:]
TEX = os.path.join(OUT, "textures")
os.makedirs(TEX, exist_ok=True)

# Sizes, m. The road is 7 m wide: LB and PB are on its edges.
ROAD = 3.5
WALK = 5.0      # outer edge of the bridge's walkways
EDGE = 5.3      # outer edge of the bridge's deck
DECK = 0.6      # deck slab under the road
GIRDER = 1.7    # underside of the girders
SPAN = 20.0
END = 6.0
STEP = 2.0      # loops along the road
CUT = 5.0       # length of each collision part along the road

# The pylon of a bridge hanging from cables: two legs beside the deck, struts between them.
LEG_IN = 5.45   # inner face of the legs, just outside the deck
PYLON = 45.0    # top of the legs over the road
PYLON_FOOT = -20.0
CABLE_X = 5.15  # where the cables lie: over the edge of the deck, outside the railing

# The tunnel: walls and a round vault over the road and two walkways.
INNER = 4.6     # half the inner width, and the radius of the vault
LINING = 0.45   # thickness of the lining
SPRING = 2.8    # height where the vault begins
TUBE = 12.0
PORTAL = 5.0
FACADE = 1.2    # thickness of the portal's head wall
FRONT = 0.3     # how far the band round the opening stands out of it
FACE_HALF = 9.0
FACE_TOP = 10.0


# --- Pictures ----------------------------------------------------------------------------------

def noise(size, beta, seed):
    """Tiling noise with a 1/f^beta spectrum, from 0 to 1."""
    rng = np.random.default_rng(seed)
    f = np.fft.fftfreq(size)
    fx, fy = np.meshgrid(f, f)
    r = np.sqrt(fx * fx + fy * fy)
    r[0, 0] = 1.0
    spectrum = np.fft.fft2(rng.standard_normal((size, size))) / r ** beta
    spectrum[0, 0] = 0.0
    n = np.real(np.fft.ifft2(spectrum))
    return (n - n.min()) / (n.max() - n.min())


def normal_map(height, strength):
    """An OpenGL normal map (green up) of a tiling height field."""
    dx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    dy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    n = np.stack([-dx, -dy, np.ones_like(height)], axis=-1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)
    return n * 0.5 + 0.5


def save(name, rgb, colour, fmt="PNG"):
    """Saves an image (rows from the bottom, as Blender has them) into textures/."""
    size = rgb.shape[0]
    img = bpy.data.images.new(name, size, size, alpha=False)
    img.colorspace_settings.name = "sRGB" if colour else "Non-Color"
    rgba = np.concatenate([np.clip(rgb, 0, 1), np.ones((size, size, 1))], axis=-1).astype(np.float32)
    img.pixels.foreach_set(rgba.ravel())
    ext = "jpg" if fmt == "JPEG" else "png"
    img.filepath_raw = os.path.join(TEX, f"{name}.{ext}")
    img.file_format = fmt
    if fmt == "JPEG":
        bpy.context.scene.render.image_settings.quality = 95
    img.save()
    img.filepath = "//textures/" + f"{name}.{ext}"
    return img


def concrete_pictures(size=1024):
    """Cast concrete: blotches, fine grain, small pores and the lines of the boards it was cast
    in (four boards to the picture, which covers 4 m)."""
    blotch = noise(size, 1.6, 1)
    grain = noise(size, 0.6, 2)
    pores = noise(size, 0.2, 3) > 0.83
    v = (np.arange(size) % (size // 4)) / (size // 4)
    board = np.exp(-((np.minimum(v, 1 - v) * size / 4) ** 2) / 2.0)[:, None] * np.ones((1, size))
    grey = 0.56 + (blotch - 0.5) * 0.14 + (grain - 0.5) * 0.06 - pores * 0.10 - board * 0.08
    colour = np.stack([grey * 1.0, grey * 0.985, grey * 0.95], axis=-1)
    height = blotch * 0.3 + grain * 0.6 - pores * 0.8 - board * 1.2
    rough = 0.82 + (grain - 0.5) * 0.12 - board * 0.05
    return colour, normal_map(height, 3.0), np.repeat(rough[..., None], 3, axis=-1)


def asphalt_pictures(size=1024):
    """Asphalt: dark binder with light stones and worn patches."""
    worn = noise(size, 1.8, 11)
    fine = noise(size, 0.4, 12)
    stones = noise(size, 0.15, 13)
    light = np.clip((stones - 0.7) * 4.0, 0, 1)
    grey = 0.15 + (worn - 0.5) * 0.06 + light * 0.16 + (fine - 0.5) * 0.04
    colour = np.stack([grey, grey, grey * 1.03], axis=-1)
    height = light * 1.0 + fine * 0.4 - (stones < 0.25) * 0.5
    rough = 0.9 - light * 0.15 + (worn - 0.5) * 0.06
    return colour, normal_map(height, 4.0), np.repeat(rough[..., None], 3, axis=-1)


def pbr_material(name, colour, normal, rough):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nodes, links = m.node_tree.nodes, m.node_tree.links
    bsdf = nodes["Principled BSDF"]
    tex = lambda img, x, y: (lambda n: (setattr(n, "image", img), setattr(n, "location", (x, y)), n)[2])(nodes.new("ShaderNodeTexImage"))
    c = tex(colour, -700, 300)
    links.new(c.outputs["Color"], bsdf.inputs["Base Color"])
    r = tex(rough, -700, 0)
    links.new(r.outputs["Color"], bsdf.inputs["Roughness"])
    n = tex(normal, -700, -300)
    nm = nodes.new("ShaderNodeNormalMap")
    nm.location = (-300, -300)
    links.new(n.outputs["Color"], nm.inputs["Color"])
    links.new(nm.outputs["Normal"], bsdf.inputs["Normal"])
    bsdf.inputs["Metallic"].default_value = 0.0
    return m


def plain_material(name, rgb, metallic, roughness):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    bsdf = m.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*rgb, 1.0)
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = roughness
    return m


# --- Meshes ------------------------------------------------------------------------------------

class Part:
    """The meshes of one part, built face by face."""

    def __init__(self):
        self.objects = []

    def mesh(self, name, build, material=None, smooth=False):
        bm = bmesh.new()
        build(bm)
        bm.normal_update()
        for f in bm.faces:
            f.smooth = smooth and f.smooth
        uv = bm.loops.layers.uv.new("UVMap")
        for f in bm.faces:
            # Pictures laid on from the side the face looks to, 4 m to a picture.
            n = [abs(c) for c in f.normal]
            for loop in f.loops:
                x, y, z = loop.vert.co
                loop[uv].uv = (x / 4.0, y / 4.0) if n[2] >= max(n[0], n[1]) else ((y / 4.0, z / 4.0) if n[0] >= n[1] else (x / 4.0, z / 4.0))
        me = bpy.data.meshes.new(name)
        bm.to_mesh(me)
        bm.free()
        if material:
            me.materials.append(material)
        o = bpy.data.objects.new(name, me)
        self.objects.append(o)
        return o

    def empty(self, name, at):
        o = bpy.data.objects.new(name, None)
        o.empty_display_type = "PLAIN_AXES"
        o.empty_display_size = 0.5
        o.location = at
        self.objects.append(o)


def closed(bm, faces_from):
    """Faces turned outwards: a closed piece whose volume comes out below zero is turned round."""
    faces = faces_from
    vol = 0.0
    for f in faces:
        p = [v.co for v in f.verts]
        for k in range(1, len(p) - 1):
            vol += p[0].dot(p[k].cross(p[k + 1]))
    if vol < 0:
        for f in faces:
            f.normal_flip()


def along(y0, y1, step):
    n = max(1, round((y1 - y0) / step))
    return [y0 + (y1 - y0) * k / n for k in range(n + 1)]


def prism(bm, poly, y0, y1, step=STEP, smooth_from=None, smooth_to=None, caps=True):
    """A closed polygon (x, z) swept along Y from y0 to y1 with loops every `step` m. The edges
    from `smooth_from` to `smooth_to` (indices of the polygon) share their points and are drawn
    smooth; the rest are flat."""
    ys = along(y0, y1, step)
    n = len(poly)
    faces = []
    smooth = lambda k: smooth_from is not None and smooth_from <= k < smooth_to
    shared = {}
    for k in range(n):
        a, b = poly[k], poly[(k + 1) % n]
        if smooth(k):
            ra = shared.setdefault(k, [bm.verts.new((a[0], y, a[1])) for y in ys])
            rb = shared.setdefault(k + 1, [bm.verts.new((b[0], y, b[1])) for y in ys])
        else:
            ra = [bm.verts.new((a[0], y, a[1])) for y in ys]
            rb = [bm.verts.new((b[0], y, b[1])) for y in ys]
        for i in range(len(ys) - 1):
            f = bm.faces.new((ra[i], rb[i], rb[i + 1], ra[i + 1]))
            f.smooth = smooth(k)
            faces.append(f)
    if caps:
        for y, pts in ((y0, poly[::-1]), (y1, poly)):
            faces.append(bm.faces.new([bm.verts.new((p[0], y, p[1])) for p in pts]))
    closed(bm, faces)


def column(bm, poly, z0, z1):
    """A closed polygon (x, y) standing from z0 to z1, its sides smooth."""
    lo = [bm.verts.new((p[0], p[1], z0)) for p in poly]
    hi = [bm.verts.new((p[0], p[1], z1)) for p in poly]
    faces = []
    for k in range(len(poly)):
        f = bm.faces.new((lo[k], lo[(k + 1) % len(poly)], hi[(k + 1) % len(poly)], hi[k]))
        f.smooth = True
        faces.append(f)
    faces.append(bm.faces.new([bm.verts.new((p[0], p[1], z0)) for p in poly[::-1]]))
    faces.append(bm.faces.new([bm.verts.new((p[0], p[1], z1)) for p in poly]))
    closed(bm, faces)


def hexa(bm, c):
    """A closed piece of six faces from eight corners, as a box has them: c[i][j][k] with i
    along x, j along y and k along z."""
    v = [[[bm.verts.new(c[i][j][k]) for k in range(2)] for j in range(2)] for i in range(2)]
    q = [
        (v[0][0][0], v[0][1][0], v[0][1][1], v[0][0][1]), (v[1][0][0], v[1][0][1], v[1][1][1], v[1][1][0]),
        (v[0][0][0], v[0][0][1], v[1][0][1], v[1][0][0]), (v[0][1][0], v[1][1][0], v[1][1][1], v[0][1][1]),
        (v[0][0][0], v[1][0][0], v[1][1][0], v[0][1][0]), (v[0][0][1], v[0][1][1], v[1][1][1], v[1][0][1]),
    ]
    closed(bm, [bm.faces.new(f) for f in q])


def box(bm, lo, hi):
    hexa(bm, [[[(x, y, z) for z in (lo[2], hi[2])] for y in (lo[1], hi[1])] for x in (lo[0], hi[0])])


def rect(x0, x1, z0, z1):
    return [(x0, z0), (x1, z0), (x1, z1), (x0, z1)]


def strip(bm, x0, x1, z, y0, y1, step=STEP):
    """A flat strip looking up, with loops every `step` m."""
    ys = along(y0, y1, step)
    a = [bm.verts.new((x0, y, z)) for y in ys]
    b = [bm.verts.new((x1, y, z)) for y in ys]
    for i in range(len(ys) - 1):
        bm.faces.new((a[i], b[i], b[i + 1], a[i + 1]))


def cuts(y0, y1, length=CUT):
    ys = along(y0, y1, length)
    return list(zip(ys, ys[1:]))


def ends(part, y0, y1):
    for name, x, y in (("LB", -ROAD, y0), ("PB", ROAD, y0), ("LE", -ROAD, y1), ("PE", ROAD, y1)):
        part.empty(name, (x, y, 0.0))


# --- The bridge --------------------------------------------------------------------------------

def deck_profile():
    """The deck seen along the road: the slab, the road sunk between two raised walkways."""
    return [(-EDGE, -DECK), (EDGE, -DECK), (EDGE, 0.2), (ROAD, 0.2), (ROAD, -0.1), (-ROAD, -0.1), (-ROAD, 0.2), (-EDGE, 0.2)]


def railing(bm, y0, y1, lod):
    for side in (-1, 1):
        x = side * WALK
        if lod == 0:
            box(bm, (x - 0.05, y0, 1.15), (x + 0.05, y1, 1.25))
            box(bm, (x - 0.04, y0, 0.66), (x + 0.04, y1, 0.72))
            for y in along(y0 + 1.0, y1 - 1.0, 2.0):
                box(bm, (x - 0.06, y - 0.06, 0.2), (x + 0.06, y + 0.06, 1.25))
        else:
            box(bm, (x - 0.05, y0, 0.2), (x + 0.05, y1, 1.25))


def deck(part, mats, y0, y1, lod, suffix):
    step = STEP if lod == 0 else 4.0
    part.mesh("road" + suffix, lambda bm: prism(bm, rect(-ROAD, ROAD, -0.1, 0.0), y0, y1, step), mats["asphalt"])
    part.mesh("deck" + suffix, lambda bm: prism(bm, deck_profile(), y0, y1, step), mats["concrete"])
    part.mesh("railing" + suffix, lambda bm: railing(bm, y0, y1, lod), mats["metal"])


def deck_roadway(part, y0, y1):
    def build(bm):
        strip(bm, -ROAD, ROAD, 0.0, y0, y1)
        strip(bm, -WALK, -ROAD, 0.2, y0, y1)
        strip(bm, ROAD, WALK, 0.2, y0, y1)
    part.mesh("roadway", build)


def deck_collision(part, y0, y1):
    for k, (a, b) in enumerate(cuts(y0, y1)):
        part.mesh(f"UCX_deck_{k}", lambda bm: box(bm, (-EDGE, a, -DECK), (EDGE, b, 0.0)))
        for side, name in ((-1, "L"), (1, "R")):
            lo, hi = sorted((side * ROAD, side * EDGE))
            part.mesh(f"UCX_walk{name}_{k}", lambda bm: box(bm, (lo, a, 0.0), (hi, b, 0.2)))
            part.mesh(f"UCX_rail{name}_{k}", lambda bm: box(bm, (side * WALK - 0.06, a, 0.2), (side * WALK + 0.06, b, 1.25)))


def bridge_span(mats):
    p = Part()
    for lod, suffix in ((0, ""), (1, "_LOD1")):
        deck(p, mats, 0.0, SPAN, lod, suffix)

        def girders(bm, lod=lod):
            if lod == 0:
                for x in (-3.0, 0.0, 3.0):
                    prism(bm, [(x - 0.35, -GIRDER), (x + 0.35, -GIRDER), (x + 0.35, -1.55), (x + 0.15, -1.45), (x + 0.15, -DECK), (x - 0.15, -DECK), (x - 0.15, -1.45), (x - 0.35, -1.55)], 0.0, SPAN)
            else:
                prism(bm, rect(-3.35, 3.35, -GIRDER, -DECK), 0.0, SPAN, 4.0)
        p.mesh("girders" + suffix, girders, mats["concrete"])
    deck_roadway(p, 0.0, SPAN)
    deck_collision(p, 0.0, SPAN)
    for k, (a, b) in enumerate(cuts(0.0, SPAN)):
        p.mesh(f"UCX_girders_{k}", lambda bm: box(bm, (-3.35, a, -GIRDER), (3.35, b, -DECK)))
    ends(p, 0.0, SPAN)
    return p


def bridge_end(mats):
    """The bridge's end on the bank: the deck on a wall under the first span's end, with wing
    walls going back into the bank. Y = 0 is on the bank, Y = END where the first span begins."""
    p = Part()
    seat = END - 0.8
    for lod, suffix in ((0, ""), (1, "_LOD1")):
        deck(p, mats, 0.0, END, lod, suffix)

        def walls(bm):
            box(bm, (-EDGE, seat, -6.0), (EDGE, END, -DECK))
            for side in (-1, 1):
                x0, x1 = sorted((side * (EDGE - 0.4), side * EDGE))
                hexa(bm, [[[(x, y, z) for z in ((-1.5 if y == 0.0 else -6.0), -DECK)] for y in (0.0, seat)] for x in (x0, x1)])
            for side in (-1, 1):
                box(bm, (side * WALK - 0.2, 0.0, 0.2), (side * WALK + 0.2, 0.4, 1.35))
        p.mesh("abutment" + suffix, walls, mats["concrete"])
    deck_roadway(p, 0.0, END)
    deck_collision(p, 0.0, END)
    p.mesh("UCX_seat", lambda bm: box(bm, (-EDGE, seat, -6.0), (EDGE, END, -DECK)))
    for side, name in ((-1, "L"), (1, "R")):
        x0, x1 = sorted((side * (EDGE - 0.4), side * EDGE))
        p.mesh(f"UCX_wing{name}", lambda bm: hexa(bm, [[[(x, y, z) for z in ((-1.5 if y == 0.0 else -6.0), -DECK)] for y in (0.0, seat)] for x in (x0, x1)]))
    ends(p, 0.0, END)
    return p


def octagon(cx, r):
    return [(cx + r * math.cos(math.pi * (k + 0.5) / 4), r * math.sin(math.pi * (k + 0.5) / 4)) for k in range(8)]


def bridge_pier(mats):
    """A pier under the joint of two spans (Y = 0): a cap beam under the girders and two
    columns on a footing. Its top third stays as it is; the rest is stretched to the ground."""
    p = Part()
    top, cap, foot = -GIRDER, -2.9, -12.5

    def cap_beam(bm):
        hexa(bm, [[[(sx * (4.0 if z == cap else 4.6), y, z) for z in (cap, top)] for y in (-0.9, 0.9)] for sx in (-1, 1)])

    for lod, suffix in ((0, ""), (1, "_LOD1")):
        def build(bm, lod=lod):
            cap_beam(bm)
            for x in (-2.6, 2.6):
                if lod == 0:
                    column(bm, octagon(x, 0.6), foot, cap)
                else:
                    box(bm, (x - 0.55, -0.55, foot), (x + 0.55, 0.55, cap))
            box(bm, (-4.0, -1.5, foot - 0.8), (4.0, 1.5, foot))
        p.mesh("pier" + suffix, build, mats["concrete"], smooth=(lod == 0))
    p.mesh("UCX_cap", cap_beam)
    for k, x in enumerate((-2.6, 2.6)):
        p.mesh(f"UCX_column_{k}", lambda bm: column(bm, octagon(x, 0.6), foot, cap))
    p.mesh("UCX_footing", lambda bm: box(bm, (-4.0, -1.5, foot - 0.8), (4.0, 1.5, foot)))
    return p


def leg(side):
    """The corners of a leg, as hexa takes them: its inner face upright, the outer one leaning
    in, and thinner along the road at the top."""
    def share(z):
        return (z - PYLON_FOOT) / (PYLON - PYLON_FOOT)

    def xs(z):
        return sorted((side * LEG_IN, side * (LEG_IN + 2.6 - 1.2 * share(z))))

    def deep(z):
        return 1.6 - 0.5 * share(z)

    return [[[(xs(z)[i], (-1 if j == 0 else 1) * deep(z), z) for z in (PYLON_FOOT, PYLON)] for j in range(2)] for i in range(2)]


def bridge_tower(mats):
    """A pylon of a bridge hanging from cables, standing over the road at Y = 0: two legs beside
    the deck from 20 m under the road to 45 m over it, struts between them over the traffic and
    one under the deck, and a saddle on each leg the cable lies on (empties LC and PC). The
    editor keeps what is over the road and the top third of what is under it as it is, and
    stretches the rest to the ground."""
    p = Part()
    struts = [(-3.4, -1.8), (12.0, 14.0), (27.0, 29.0), (41.0, PYLON)]

    def build(bm, lod):
        for side in (-1, 1):
            hexa(bm, leg(side))
            # The saddle, reaching in over the edge of the deck.
            x0, x1 = sorted((side * (CABLE_X - 0.5), side * (LEG_IN + 1.4)))
            box(bm, (x0, -0.8, PYLON), (x1, 0.8, PYLON + 1.0))
            # The footing.
            x0, x1 = sorted((side * (LEG_IN - 0.4), side * (LEG_IN + 3.0)))
            box(bm, (x0, -1.4, PYLON_FOOT - 1.0), (x1, 1.4, PYLON_FOOT))
        for lo, hi in struts:
            box(bm, (-LEG_IN, -0.6, lo), (LEG_IN, 0.6, hi))
            if lod == 0 and hi < PYLON:
                # A haunch under each strut, where it meets the legs.
                for side in (-1, 1):
                    x0, x1 = sorted((side * LEG_IN, side * (LEG_IN - 1.2)))
                    hexa(bm, [[[(x, y, z) for z in ((lo - 1.2 if x == side * LEG_IN else lo), lo)] for y in (-0.6, 0.6)] for x in (x0, x1)])

    for lod, suffix in ((0, ""), (1, "_LOD1")):
        p.mesh("pylon" + suffix, lambda bm, lod=lod: build(bm, lod), mats["concrete"])
    for side, name in ((-1, "L"), (1, "R")):
        p.mesh(f"UCX_leg{name}", lambda bm, side=side: hexa(bm, leg(side)))
        x0, x1 = sorted((side * (CABLE_X - 0.5), side * (LEG_IN + 1.4)))
        p.mesh(f"UCX_saddle{name}", lambda bm, x0=x0, x1=x1: box(bm, (x0, -0.8, PYLON), (x1, 0.8, PYLON + 1.0)))
    for k, (lo, hi) in enumerate(struts):
        p.mesh(f"UCX_strut_{k}", lambda bm, lo=lo, hi=hi: box(bm, (-LEG_IN, -0.6, lo), (LEG_IN, 0.6, hi)))
    p.empty("LC", (-CABLE_X, 0.0, PYLON + 1.0))
    p.empty("PC", (CABLE_X, 0.0, PYLON + 1.0))
    return p


# --- The tunnel --------------------------------------------------------------------------------

def vault(r, segments, right_to_left=True):
    """The vault from its right springing over the top to its left one."""
    pts = [(r * math.cos(math.pi * k / segments), SPRING + r * math.sin(math.pi * k / segments)) for k in range(segments + 1)]
    return pts if right_to_left else pts[::-1]


def lining_profile(segments):
    """The lining seen along the road: outside from the right foot over the top to the left
    one, then inside back again. The vault's points come in two smooth runs."""
    outer = vault(INNER + LINING, segments)
    inner = vault(INNER, segments, right_to_left=False)
    poly = [(INNER + LINING, -0.6)] + outer + [(-(INNER + LINING), -0.6), (-INNER, -0.6)] + inner + [(INNER, -0.6)]
    return poly, (1, 1 + segments), (4 + segments, 4 + 2 * segments)


def lining(bm, y0, y1, segments, step):
    poly, outer, inner = lining_profile(segments)
    # Two sweeps, one for each smooth run, would split the piece: sweep it once and smooth the
    # inside, which is what is seen.
    prism(bm, poly, y0, y1, step, smooth_from=inner[0], smooth_to=inner[1])


def tunnel_floor(part, mats, y0, y1, step, suffix):
    part.mesh("road" + suffix, lambda bm: prism(bm, rect(-ROAD, ROAD, -0.3, 0.0), y0, y1, step), mats["asphalt"])

    def walks(bm):
        prism(bm, rect(ROAD, INNER, -0.3, 0.25), y0, y1, step)
        prism(bm, rect(-INNER, -ROAD, -0.3, 0.25), y0, y1, step)
        prism(bm, rect(-INNER, INNER, -0.6, -0.3), y0, y1, step)
    part.mesh("walkways" + suffix, walks, mats["concrete"])


def tunnel_roadway(part, y0, y1):
    def build(bm):
        strip(bm, -ROAD, ROAD, 0.0, y0, y1)
        strip(bm, -INNER, -ROAD, 0.25, y0, y1)
        strip(bm, ROAD, INNER, 0.25, y0, y1)
    part.mesh("roadway", build)


def sector(k, n, r0, r1):
    a0, a1 = math.pi * k / n, math.pi * (k + 1) / n
    p = lambda r, a: (r * math.cos(a), SPRING + r * math.sin(a))
    return [p(r0, a0), p(r1, a0), p(r1, a1), p(r0, a1)]


def tunnel_collision(part, y0, y1, prefix=""):
    for k, (a, b) in enumerate(cuts(y0, y1, 4.0)):
        part.mesh(f"UCX_{prefix}floor_{k}", lambda bm: box(bm, (-(INNER + LINING), a, -0.6), (INNER + LINING, b, 0.0)))
        for side, name in ((-1, "L"), (1, "R")):
            lo, hi = sorted((side * ROAD, side * INNER))
            part.mesh(f"UCX_{prefix}walk{name}_{k}", lambda bm: box(bm, (lo, a, 0.0), (hi, b, 0.25)))
            lo, hi = sorted((side * INNER, side * (INNER + LINING)))
            part.mesh(f"UCX_{prefix}wall{name}_{k}", lambda bm: box(bm, (lo, a, 0.0), (hi, b, SPRING)))
        for s in range(6):
            part.mesh(f"UCX_{prefix}vault{s}_{k}", lambda bm: prism(bm, sector(s, 6, INNER, INNER + LINING), a, b, 100.0))


def lamps(bm, y0, y1):
    """Lamp housings on the walls, every 6 m."""
    z = SPRING + 0.8
    x = math.sqrt(INNER * INNER - 0.8 * 0.8)
    for y in along(y0 + 3.0, y1 - 3.0, 6.0):
        for side in (-1, 1):
            lo, hi = sorted((side * (x - 0.25), side * (x + 0.05)))
            box(bm, (lo, y - 0.35, z), (hi, y + 0.35, z + 0.18))


def tunnel_tube(mats):
    p = Part()
    for lod, segments, step, suffix in ((0, 16, STEP, ""), (1, 8, 4.0, "_LOD1")):
        p.mesh("lining" + suffix, lambda bm, s=segments, st=step: lining(bm, 0.0, TUBE, s, st), mats["concrete"], smooth=True)
        tunnel_floor(p, mats, 0.0, TUBE, step, suffix)
    p.mesh("lamps", lambda bm: lamps(bm, 0.0, TUBE), mats["lamp"])
    tunnel_roadway(p, 0.0, TUBE)
    tunnel_collision(p, 0.0, TUBE)
    ends(p, 0.0, TUBE)
    return p


def head_wall(segments):
    """The portal's head wall seen along the road: a block with the tunnel's opening in it."""
    inner = vault(INNER, segments, right_to_left=False)
    return [(-FACE_HALF, -0.6), (-INNER, -0.6)] + inner + [(INNER, -0.6), (FACE_HALF, -0.6), (FACE_HALF, FACE_TOP), (-FACE_HALF, FACE_TOP)]


def ring(segments):
    """The band round the opening, standing out of the head wall."""
    outer = vault(INNER + 0.8, segments)
    inner = vault(INNER, segments, right_to_left=False)
    return [(INNER + 0.8, -0.6)] + outer + [(-(INNER + 0.8), -0.6), (-INNER, -0.6)] + inner + [(INNER, -0.6)]


def tunnel_portal(mats):
    """The entrance: the band round the opening at the mouth (Y = 0), the head wall just behind
    it, and the lining going in to where the first tube begins (Y = PORTAL). Nothing of it
    stands in front of LB and PB."""
    p = Part()
    wall = (FRONT, FRONT + FACADE)
    for lod, segments, step, suffix in ((0, 16, STEP, ""), (1, 8, 4.0, "_LOD1")):
        def face(bm, s=segments):
            prism(bm, head_wall(s), *wall, 100.0)
            prism(bm, ring(s), 0.0, FRONT + 0.05, 100.0)
            prism(bm, rect(-FACE_HALF - 0.4, FACE_HALF + 0.4, FACE_TOP, FACE_TOP + 0.5), FRONT - 0.2, wall[1] + 0.3, 100.0)
        p.mesh("headwall" + suffix, face, mats["concrete"])
        p.mesh("lining" + suffix, lambda bm, s=segments, st=step: lining(bm, wall[1], PORTAL, s, st), mats["concrete"], smooth=True)
        tunnel_floor(p, mats, 0.0, PORTAL, step, suffix)
    tunnel_roadway(p, 0.0, PORTAL)
    tunnel_collision(p, wall[1], PORTAL, "tube_")
    for side, name in ((-1, "L"), (1, "R")):
        lo, hi = sorted((side * INNER, side * FACE_HALF))
        p.mesh(f"UCX_face{name}", lambda bm: box(bm, (lo, wall[0], -0.6), (hi, wall[1], FACE_TOP)))
    for s in range(6):
        def over(bm, s=s):
            a, b = sector(s, 6, INNER, INNER)[0], sector(s, 6, INNER, INNER)[3]
            prism(bm, [a, b, (b[0], FACE_TOP), (a[0], FACE_TOP)], *wall, 100.0)
        p.mesh(f"UCX_over{s}", over)
    p.mesh("UCX_parapet", lambda bm: box(bm, (-FACE_HALF - 0.4, FRONT - 0.2, FACE_TOP), (FACE_HALF + 0.4, wall[1] + 0.3, FACE_TOP + 0.5)))
    for k, (a, b) in enumerate(cuts(0.0, wall[1], 100.0)):
        p.mesh(f"UCX_floor_{k}", lambda bm: box(bm, (-(INNER + LINING), a, -0.6), (INNER + LINING, b, 0.0)))
        for side, name in ((-1, "L"), (1, "R")):
            lo, hi = sorted((side * ROAD, side * INNER))
            p.mesh(f"UCX_walk{name}_{k}", lambda bm: box(bm, (lo, a, 0.0), (hi, b, 0.25)))
    ends(p, 0.0, PORTAL)
    return p


# --- The track ---------------------------------------------------------------------------------

TRACK = 12.0        # length of a track part
GAUGE = 1.5         # between the middles of the rails
CROWN = 1.6         # half the width of the top of the ballast
BALLAST = 0.35      # top of the ballast over the ground
TOE = 2.8           # half the width where the ballast meets the ground
SLEEPER = (1.3, 0.13, 0.30, 0.48)  # half length, half width, bottom, top
SLEEPERS = 0.65     # between sleepers
RAIL_H = 0.17       # rail from its foot to its top
CROSSING = 4.0      # length of a crossing part
DECK_SLEEPER = 0.18 # top of the sleepers of the track on bridges


def gravel_pictures(size=1024):
    """Crushed stone of the ballast: grey stones of many sizes with dark gaps between them."""
    big = noise(size, 0.35, 21)
    small = noise(size, 0.18, 22)
    tint = noise(size, 1.4, 23)
    stones = np.clip((big - 0.35) * 2.2, 0, 1) * 0.7 + np.clip((small - 0.3) * 2.0, 0, 1) * 0.3
    grey = 0.24 + stones * 0.34 + (tint - 0.5) * 0.08
    colour = np.stack([grey * 1.02, grey, grey * 0.94], axis=-1)
    rough = 0.9 - stones * 0.1
    return colour, normal_map(stones * 1.6, 5.0), np.repeat(rough[..., None], 3, axis=-1)


def timber_pictures(size=1024):
    """Weathered timber: grain along the picture's u (across the track, as sleepers lie), dark
    splits and a grey cast."""
    grain = noise(size, 0.25, 31)
    long = np.repeat(grain.mean(axis=1, keepdims=True), size, axis=1)
    rings = (np.sin(np.arange(size) / size * 60 * math.pi)[:, None] * 0.5 + 0.5) * np.ones((1, size))
    splits = (noise(size, 0.15, 32) > 0.9) * 1.0
    blotch = noise(size, 1.5, 33)
    shade = 0.34 + (long - 0.5) * 0.2 + rings * 0.05 + (blotch - 0.5) * 0.1 - splits * 0.15
    colour = np.stack([shade * 1.0, shade * 0.86, shade * 0.72], axis=-1)
    height = rings * 0.4 + long * 0.6 - splits * 1.0
    rough = 0.85 + (blotch - 0.5) * 0.1
    return colour, normal_map(height, 3.0), np.repeat(rough[..., None], 3, axis=-1)


def rail_profile(x):
    """A flat-bottomed rail seen along it, its foot on Z = 0, standing at X = x."""
    half = [(0.075, 0.0), (0.075, 0.015), (0.012, 0.035), (0.012, 0.12), (0.036, 0.13), (0.036, RAIL_H)]
    right = [(x + a, z) for a, z in half]
    left = [(x - a, z) for a, z in reversed(half)]
    return right + left


def raised(poly, z):
    return [(x, h + z) for x, h in poly]


def rails(bm, y0, y1, z, lod):
    for side in (-1, 1):
        x = side * GAUGE * 0.5
        if lod == 0:
            prism(bm, raised(rail_profile(x), z), y0, y1)
        else:
            prism(bm, rect(x - 0.04, x + 0.04, z, z + RAIL_H), y0, y1, 4.0)


def sleepers(bm, y0, y1, bottom, top, lod):
    hl, hw = SLEEPER[0], SLEEPER[1]
    if lod == 0:
        for y in along(y0 + SLEEPERS * 0.5, y1 - SLEEPERS * 0.5, SLEEPERS):
            box(bm, (-hl, y - hw, bottom), (hl, y + hw, top))
    else:
        box(bm, (-hl, y0, bottom), (hl, y1, top - 0.03))


def track_ends(part, y0, y1):
    for name, x, y in (("LB", -CROWN, y0), ("PB", CROWN, y0), ("LE", -CROWN, y1), ("PE", CROWN, y1)):
        part.empty(name, (x, y, 0.0))


def ballast_profile():
    """The ballast seen along the track: its top, its slopes to the ground and on down a metre
    into it, so it meets the ground where that leans."""
    return [(-3.4, -1.0), (3.4, -1.0), (TOE, 0.0), (CROWN, BALLAST), (-CROWN, BALLAST), (-TOE, 0.0)]


def track_track(mats):
    """A length of track on the ground: ballast, sleepers bedded in it and two rails."""
    p = Part()
    for lod, suffix in ((0, ""), (1, "_LOD1")):
        step = STEP if lod == 0 else 4.0
        p.mesh("ballast" + suffix, lambda bm: prism(bm, ballast_profile(), 0.0, TRACK, step), mats["gravel"])
        p.mesh("sleepers" + suffix, lambda bm, lod=lod: sleepers(bm, 0.0, TRACK, SLEEPER[2], SLEEPER[3], lod), mats["timber"])
        p.mesh("rails" + suffix, lambda bm, lod=lod: rails(bm, 0.0, TRACK, SLEEPER[3], lod), mats["metal"])
    p.mesh("roadway", lambda bm: strip(bm, -CROWN, CROWN, BALLAST, 0.0, TRACK))
    for k, (a, b) in enumerate(cuts(0.0, TRACK, 4.0)):
        p.mesh(f"UCX_ballast_{k}", lambda bm: prism(bm, ballast_profile(), a, b, b - a))
    track_ends(p, 0.0, TRACK)
    return p


def track_buffer(mats):
    """A buffer stop at the end of a track coming from -Y that ends at Y = 0: a steel frame on
    the rails with a timber beam across at the height of the buffers."""
    p = Part()
    top = SLEEPER[3] + RAIL_H
    beam = (top + 0.85, top + 1.2)

    def frame(bm):
        for side in (-1, 1):
            x = side * GAUGE * 0.5
            # A leg from the rail up to the beam, a sill along the rail, and a strut rising from
            # its far end to the leg in steps.
            box(bm, (x - 0.07, -0.62, top), (x + 0.07, -0.42, beam[1]))
            box(bm, (x - 0.06, -2.4, top), (x + 0.06, -0.62, top + 0.12))
            for k in range(6):
                y0, y1 = -2.4 + k * 0.3, -2.4 + (k + 1) * 0.3
                z0, z1 = top + (beam[0] - top) * k / 6, top + (beam[0] - top) * (k + 1) / 6
                box(bm, (x - 0.05, y0, z0), (x + 0.05, y1, z1 + 0.1))
    p.mesh("frame", frame, mats["metal"])
    p.mesh("beam", lambda bm: box(bm, (-1.05, -0.42, beam[0]), (1.05, -0.12, beam[1])), mats["timber"])
    p.mesh("buffers", lambda bm: [box(bm, (s * 0.85 - 0.15, -0.12, beam[0] + 0.05), (s * 0.85 + 0.15, 0.0, beam[1] - 0.05)) for s in (-1, 1)], mats["paint"])
    p.mesh("UCX_beam", lambda bm: box(bm, (-1.05, -0.62, beam[0]), (1.05, 0.0, beam[1])))
    for side, name in ((-1, "L"), (1, "R")):
        x = side * GAUGE * 0.5
        p.mesh(f"UCX_leg{name}", lambda bm: box(bm, (x - 0.07, -0.62, top), (x + 0.07, -0.42, beam[0])))
    return p


def track_crossing(mats):
    """A level crossing: timber boards on the sleepers between the rails and beside them, as
    high as the rails' tops, with gaps for the wheels. The track keeps its height at a crossing
    and the editor brings the road up to the boards' outer edges, 1.15 m outside the rails."""
    p = Part()
    level = SLEEPER[3] + RAIL_H
    inner = GAUGE * 0.5 - 0.08
    outer = GAUGE * 0.5 + 0.08
    edge = GAUGE * 0.5 + 1.15
    low = BALLAST - 0.1

    def boards(bm):
        box(bm, (-inner, 0.0, SLEEPER[3]), (inner, CROSSING, level))
        for side in (-1, 1):
            a, b = sorted((side * outer, side * edge))
            box(bm, (a, 0.0, low), (b, CROSSING, level))
    p.mesh("boards", boards, mats["timber"])
    p.mesh("roadway", lambda bm: [strip(bm, x0, x1, level, 0.0, CROSSING) for x0, x1 in ((-edge, -outer), (-inner, inner), (outer, edge))])
    p.mesh("UCX_boards", lambda bm: box(bm, (-edge, 0.0, low), (edge, CROSSING, level)))
    track_ends(p, 0.0, CROSSING)
    return p


def track_deck(mats):
    """The track as it lies on a bridge or in a tunnel: sleepers on the deck (Z = 0) and rails."""
    p = Part()
    for lod, suffix in ((0, ""), (1, "_LOD1")):
        p.mesh("sleepers" + suffix, lambda bm, lod=lod: sleepers(bm, 0.0, TRACK, 0.0, DECK_SLEEPER, lod), mats["timber"])
        p.mesh("rails" + suffix, lambda bm, lod=lod: rails(bm, 0.0, TRACK, DECK_SLEEPER, lod), mats["metal"])
    p.mesh("roadway", lambda bm: strip(bm, -SLEEPER[0], SLEEPER[0], DECK_SLEEPER, 0.0, TRACK))
    for k, (a, b) in enumerate(cuts(0.0, TRACK, 4.0)):
        p.mesh(f"UCX_sleepers_{k}", lambda bm: box(bm, (-SLEEPER[0], a, 0.0), (SLEEPER[0], b, DECK_SLEEPER)))
    track_ends(p, 0.0, TRACK)
    return p


# --- The underground mine adit -----------------------------------------------------------------

UG_LEN = 8.0        # length of a corridor segment
UG_PORTAL = 4.0     # length of the entrance portal
UG_HALF = 2.0       # half interior width (4.0 m clear)
UG_HIGH = 3.4       # interior crown height
UG_WALL = 0.65      # rock shell thickness
UG_GAUGE = 0.75     # narrow-gauge mine rail spacing


def ug_arch(r_x, r_z, segments, right_to_left=True):
    pts = [(r_x * math.cos(math.pi * k / segments), (math.sin(math.pi * k / segments) ** 0.75) * r_z) for k in range(segments + 1)]
    return pts if right_to_left else pts[::-1]


def ug_shell_profile(segments):
    outer = ug_arch(UG_HALF + UG_WALL, UG_HIGH + UG_WALL, segments)
    inner = ug_arch(UG_HALF + 0.25, UG_HIGH + 0.2, segments, right_to_left=False)
    poly = [(UG_HALF + UG_WALL, -0.5)] + outer + [(-(UG_HALF + UG_WALL), -0.5), (-(UG_HALF + 0.25), -0.5)] + inner + [(UG_HALF + 0.25, -0.5)]
    return poly


def ug_ends(part, y0, y1):
    for name, x, y in (("LB", -UG_HALF, y0), ("PB", UG_HALF, y0), ("LE", -UG_HALF, y1), ("PE", UG_HALF, y1)):
        part.empty(name, (x, y, 0.0))


def ug_mine_sets(bm, y0, y1, step, lod):
    ys = along(y0 + step * 0.5, y1 - step * 0.5, step)
    w_bot, w_top, cap_z = UG_HALF - 0.08, UG_HALF - 0.28, UG_HIGH - 0.14
    for y in ys:
        for side in (-1, 1):
            x0, x1 = sorted((side * (w_bot - 0.12), side * (w_bot + 0.12)))
            box(bm, (x0, y - 0.12, -0.1), (x1, y + 0.12, cap_z))
            if lod == 0:
                bx0, bx1 = sorted((side * (w_top - 0.5), side * w_top))
                box(bm, (bx0, y - 0.08, cap_z - 0.45), (bx1, y + 0.08, cap_z - 0.05))
        box(bm, (-(w_top + 0.2), y - 0.13, cap_z - 0.13), (w_top + 0.2, y + 0.13, cap_z + 0.13))
    if lod == 0:
        for fx in (-0.6, 0.0, 0.6):
            x = w_top * fx
            box(bm, (x - 0.18, y0, cap_z + 0.13), (x + 0.18, y1, cap_z + 0.2))


def ug_rails(bm, y0, y1, lod):
    if lod == 0:
        for y in along(y0 + 0.4, y1 - 0.4, 0.8):
            box(bm, (-0.6, y - 0.07, 0.0), (0.6, y + 0.07, 0.07))
    for side in (-1, 1):
        x = side * UG_GAUGE * 0.5
        box(bm, (x - 0.03, y0, 0.07), (x + 0.03, y1, 0.15))


def ug_collision(part, y0, y1, prefix=""):
    for k, (a, b) in enumerate(cuts(y0, y1, 4.0)):
        part.mesh(f"UCX_{prefix}floor_{k}", lambda bm: box(bm, (-(UG_HALF + UG_WALL), a, -0.5), (UG_HALF + UG_WALL, b, 0.0)))
        for side, name in ((-1, "L"), (1, "R")):
            lo, hi = sorted((side * UG_HALF, side * (UG_HALF + UG_WALL)))
            part.mesh(f"UCX_{prefix}wall{name}_{k}", lambda bm: box(bm, (lo, a, 0.0), (hi, b, UG_HIGH * 0.7)))
        part.mesh(f"UCX_{prefix}roof_{k}", lambda bm: box(bm, (-(UG_HALF + UG_WALL), a, UG_HIGH - 0.1), (UG_HALF + UG_WALL, b, UG_HIGH + UG_WALL)))


def underground_corridor(mats):
    """8 m of a timbered mine adit: excavated rock shell, gravel floor, timber frames and narrow-gauge rails."""
    p = Part()
    for lod, segments, step, suffix in ((0, 10, 2.0, ""), (1, 6, 4.0, "_LOD1")):
        p.mesh("rock" + suffix, lambda bm, s=segments, st=step: prism(bm, ug_shell_profile(s), 0.0, UG_LEN, st), mats["gravel"], smooth=(lod == 0))
        p.mesh("floor" + suffix, lambda bm, st=step: prism(bm, rect(-(UG_HALF + 0.3), UG_HALF + 0.3, -0.5, 0.0), 0.0, UG_LEN, st), mats["gravel"])
        p.mesh("timber" + suffix, lambda bm, lod=lod: ug_mine_sets(bm, 0.0, UG_LEN, 2.65, lod), mats["timber"])
        p.mesh("rails" + suffix, lambda bm, lod=lod: ug_rails(bm, 0.0, UG_LEN, lod), mats["metal"])
    p.mesh("lamps", lambda bm: [box(bm, (-0.1, y - 0.14, UG_HIGH - 0.32), (0.1, y + 0.14, UG_HIGH - 0.2)) for y in (2.0, 6.0)], mats["lamp"])
    p.mesh("roadway", lambda bm: strip(bm, -UG_HALF, UG_HALF, 0.0, 0.0, UG_LEN))
    ug_collision(p, 0.0, UG_LEN)
    ug_ends(p, 0.0, UG_LEN)
    return p


def underground_portal(mats):
    """4 m timbered mine entrance with heavy portal beam and retaining wing walls."""
    p = Part()
    for lod, segments, step, suffix in ((0, 10, 2.0, ""), (1, 6, 4.0, "_LOD1")):
        p.mesh("rock" + suffix, lambda bm, s=segments, st=step: prism(bm, ug_shell_profile(s), 0.6, UG_PORTAL, st), mats["gravel"], smooth=(lod == 0))
        p.mesh("floor" + suffix, lambda bm, st=step: prism(bm, rect(-(UG_HALF + 0.3), UG_HALF + 0.3, -0.5, 0.0), 0.0, UG_PORTAL, st), mats["gravel"])
        def portal_timber(bm, lod=lod):
            # Heavy entrance frame + retaining wing walls.
            box(bm, (-(UG_HALF + 1.4), 0.0, UG_HIGH - 0.15), (UG_HALF + 1.4, 0.7, UG_HIGH + 0.55))
            for side in (-1, 1):
                lo, hi = sorted((side * UG_HALF, side * (UG_HALF + 0.7)))
                box(bm, (lo, 0.0, -0.5), (hi, 0.7, UG_HIGH + 0.55))
                wlo, whi = sorted((side * (UG_HALF + 0.7), side * (UG_HALF + 2.1)))
                box(bm, (wlo, 0.1, -0.5), (whi, 0.7, UG_HIGH * 0.75))
            ug_mine_sets(bm, 1.0, UG_PORTAL, 2.5, lod)
        p.mesh("timber" + suffix, portal_timber, mats["timber"])
        p.mesh("rails" + suffix, lambda bm, lod=lod: ug_rails(bm, 0.0, UG_PORTAL, lod), mats["metal"])
    p.mesh("roadway", lambda bm: strip(bm, -UG_HALF, UG_HALF, 0.0, 0.0, UG_PORTAL))
    ug_collision(p, 0.0, UG_PORTAL, "portal_")
    ug_ends(p, 0.0, UG_PORTAL)
    return p


def underground_end(mats):
    """Dead-end timber bulkhead and rockfall closing the end of an adit."""
    p = Part()
    p.mesh("bulkhead", lambda bm: box(bm, (-(UG_HALF + 0.5), 0.0, -0.4), (UG_HALF + 0.5, 0.6, UG_HIGH + 0.4)), mats["timber"])
    p.mesh("rubble", lambda bm: box(bm, (-(UG_HALF - 0.1), -0.9, 0.0), (UG_HALF - 0.1, 0.0, 0.9)), mats["gravel"])
    p.mesh("UCX_end", lambda bm: box(bm, (-(UG_HALF + 0.5), -0.4, -0.4), (UG_HALF + 0.5, 0.6, UG_HIGH + 0.4)))
    return p


# --- Putting it together -----------------------------------------------------------------------

def load(name, colour):
    img = bpy.data.images.load(os.path.join(TEX, name))
    img.colorspace_settings.name = "sRGB" if colour else "Non-Color"
    return img


def materials(track):
    if track:
        return {
            "gravel": pbr_material("Gravel", load("gravel_color.jpg", True), load("gravel_normal.jpg", False), load("gravel_roughness.jpg", False)),
            "timber": pbr_material("Timber", load("timber_color.jpg", True), load("timber_normal.jpg", False), load("timber_roughness.jpg", False)),
            "metal": plain_material("Rail steel", (0.42, 0.38, 0.34), 0.85, 0.55),
            "paint": plain_material("Red paint", (0.55, 0.08, 0.06), 0.0, 0.6),
            "lamp": plain_material("Lamp", (0.95, 0.85, 0.62), 0.0, 0.3),
        }
    return {
        "concrete": pbr_material("Concrete", load("concrete_color.jpg", True), load("concrete_normal.jpg", False), load("concrete_roughness.jpg", False)),
        "asphalt": pbr_material("Asphalt", load("asphalt_color.jpg", True), load("asphalt_normal.jpg", False), load("asphalt_roughness.jpg", False)),
        "metal": plain_material("Galvanised steel", (0.62, 0.64, 0.66), 0.9, 0.45),
        "lamp": plain_material("Lamp", (0.9, 0.88, 0.8), 0.0, 0.3),
    }


PARTS = (
    ("bridge-span", bridge_span), ("bridge-end", bridge_end), ("bridge-pier", bridge_pier), ("bridge-tower", bridge_tower),
    ("tunnel-tube", tunnel_tube), ("tunnel-portal", tunnel_portal),
    ("track-track", track_track), ("track-buffer", track_buffer), ("track-crossing", track_crossing), ("track-deck", track_deck),
    ("underground-corridor", underground_corridor), ("underground-portal", underground_portal), ("underground-end", underground_end),
)


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    parts = [(n, m) for n, m in PARTS if not ONLY or n in ONLY]
    pictures = {"concrete": concrete_pictures, "asphalt": asphalt_pictures, "gravel": gravel_pictures, "timber": timber_pictures}
    wanted = set()
    for name, _ in parts:
        wanted |= {"gravel", "timber"} if (name.startswith("track-") or name.startswith("underground-")) else {"concrete", "asphalt"}
    os.makedirs(TEX, exist_ok=True)
    for kind in sorted(wanted):
        c, n, r = pictures[kind]()
        save(f"{kind}_color", c, True, "JPEG")
        save(f"{kind}_normal", n, False, "JPEG")
        save(f"{kind}_roughness", r[::2, ::2], False, "JPEG")
    for name, make in parts:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        scene = bpy.context.scene
        scene.unit_settings.system = "METRIC"
        scene.unit_settings.scale_length = 1.0
        part = make(materials(name.startswith("track-") or name.startswith("underground-")))
        for o in part.objects:
            scene.collection.objects.link(o)
        bpy.ops.object.select_all(action="DESELECT")
        for o in part.objects:
            o.select_set(True)
        bpy.ops.export_scene.gltf(
            filepath=os.path.join(OUT, f"{name}.gltf"),
            export_format="GLTF_SEPARATE",
            export_texture_dir="textures",
            use_selection=True,
            export_apply=True,
            export_yup=True,
        )
        # In the .blend, collision, the roadway and the far LOD are hidden.
        bpy.ops.object.select_all(action="DESELECT")
        for o in part.objects:
            if o.name.startswith("UCX_"):
                o.display_type = "WIRE"
                o.hide_set(True)
            elif "_LOD" in o.name or o.name == "roadway":
                o.hide_set(True)
        bpy.ops.wm.save_as_mainfile(filepath=os.path.join(OUT, f"{name}.blend"), relative_remap=True, compress=True)
        print("MADE", name, len(part.objects), "objects")
    print("DONE", OUT)


main()
