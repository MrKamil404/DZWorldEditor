"""Makes the pictures of the sample sign kit: a board of old planks with iron straps on posts of
timber. Needs Python with numpy and Pillow:

    python make_sign_sample.py

Everything is made from numbers: no files of anyone else are in them.
"""
import os

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
rng = np.random.default_rng(7)


def noise(w, h, sx, sy, octaves=4):
    """Soft noise -1 to 1, `sx` and `sy` pixels across its largest spots; joins up at its sides."""
    out, a, total = np.zeros((h, w)), 1.0, 0.0
    for _ in range(octaves):
        nx, ny = max(1, round(w / sx)), max(1, round(h / sy))
        g = rng.uniform(-1, 1, (ny, nx))
        x, y = np.arange(w) * nx / w, np.arange(h) * ny / h
        x0, y0 = x.astype(int), y.astype(int)
        fx, fy = x - x0, y - y0
        fx, fy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
        at = lambda j, i: g[np.ix_(j % ny, i % nx)]
        top = at(y0, x0) * (1 - fx) + at(y0, x0 + 1) * fx
        low = at(y0 + 1, x0) * (1 - fx) + at(y0 + 1, x0 + 1) * fx
        out += a * (top * (1 - fy)[:, None] + low * fy[:, None])
        total += a
        a *= 0.55
        sx, sy = max(sx / 2, 1.5), max(sy / 2, 1.5)
    return out / total


def step(v, a, b):
    t = np.clip((v - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def blend(rgb, colour, a):
    a = np.clip(a, 0, 1)[..., None]
    return rgb * (1 - a) + np.asarray(colour, float) * a


def wood(w, h, planks):
    """Weathered planks along x: colour and height."""
    rgb, high = np.zeros((h, w, 3)), np.zeros((h, w))
    edges = np.linspace(0, h, planks + 1).astype(int)
    for a, b in zip(edges, edges[1:]):
        n = b - a
        y, x = np.mgrid[0:n, 0:w]
        # Rings pushed apart by a knot or two.
        way = y + noise(w, n, 380, n, 3) * n * 0.30
        for _ in range(rng.integers(1, 3)):
            kx, ky, r = rng.uniform(0.08, 0.92) * w, rng.uniform(0.25, 0.75) * n, rng.uniform(5, 10)
            d = np.hypot((x - kx) / 2.2, y - ky)
            way += np.sign(y - ky) * r * 1.6 * np.exp(-(d / (r * 2.2)) ** 2)
        rings = 0.5 + 0.5 * np.sin(way * 0.62 + noise(w, n, 500, 30, 3) * 5)
        fibre = noise(w, n, 170, 3, 4)
        crack = step(noise(w, n, 420, 5, 3), 0.42, 0.56) * step(noise(w, n, 200, n, 2), -0.1, 0.35)
        tone = rng.uniform(-10, 10)
        base = np.stack([118 + tone + rings * 22, 101 + tone + rings * 19, 80 + tone + rings * 15], -1)
        base += fibre[..., None] * 26
        # The sun made it grey in patches.
        grey = step(noise(w, n, 300, n, 3), -0.5, 0.6)
        base = blend(base, [128, 125, 116], grey * 0.55)
        base = blend(base, [30, 24, 18], crack * 0.85)
        near = np.minimum(y, n - 1 - y) + noise(w, n, 60, 20, 2) * 1.6
        gap = step(near, 4.5, 0.8)
        base = blend(base, [18, 14, 10], gap * 0.95)
        rgb[a:b], high[a:b] = base, rings * 0.12 + fibre * 0.16 - crack * 0.9 - gap * 1.5
    return rgb, high


def dirt(rgb, w, h):
    runs = step(noise(w, h, 40, h, 4) + noise(w, h, 50, 60, 4) * 0.7, 0.05, 0.9)
    rgb = blend(rgb, [44, 38, 28], runs * 0.6)
    fine = noise(w, h, 9, 7, 3)
    moss = step(noise(w, h, 90, 50, 5) + np.linspace(-0.5, 0.15, h)[:, None] + fine * 0.3, 0.08, 0.45)
    return blend(rgb, np.array([70, 76, 42]) + fine[..., None] * 24, moss * 0.6)


def strap(rgb, high, x, width):
    """An iron strap across the planks, rusty, with bolts."""
    h, w = high.shape
    y, xs = np.mgrid[0:h, 0:w]
    on = step(width / 2 - np.abs(xs - x) + noise(w, h, 40, 40, 2) * 1.5, -0.8, 0.8)
    rust = noise(w, h, 26, 26, 5)
    iron = blend(np.full((h, w, 3), [70.0, 44.0, 30.0]), [134, 72, 36], step(rust, -0.1, 0.5))
    iron = blend(iron, [38, 30, 27], step(-rust, 0.1, 0.5) * 0.8)
    # Its rust ran onto the wood.
    halo = step(width * 1.1 - np.abs(xs - x) + noise(w, h, 30, 90, 3) * width * 0.7, 0, width * 0.6)
    rgb = blend(rgb, [92, 54, 30], halo * 0.5)
    rgb = rgb * (1 - on[..., None]) + iron * on[..., None]
    high = high * (1 - on) + (1.6 + rust * 0.2) * on
    for ky in (0.14, 0.5, 0.86):
        d = np.hypot(xs - x, y - ky * h)
        bolt = step(width * 0.27 - d, -0.8, 0.8)
        rgb = rgb * (1 - bolt[..., None]) + (np.array([104.0, 70.0, 50.0]) + rust[..., None] * 34) * bolt[..., None]
        rgb = blend(rgb, [16, 12, 10], step(2.2 - np.abs(d - width * 0.32), 0, 2) * 0.7)
        high = high * (1 - bolt) + (2.9 - (d / width) ** 2 * 5) * bolt
    return rgb, high


def save(name, rgb):
    Image.fromarray(np.clip(rgb, 0, 255).astype(np.uint8)).save(os.path.join(HERE, name), optimize=True)


def normals(high, strength):
    """A normal map with green up (OpenGL), as Blender makes them."""
    soft = high
    for axis in (0, 1):
        soft = (np.roll(soft, 1, axis) + soft * 2 + np.roll(soft, -1, axis)) / 4
    dx, dy = np.gradient(soft, axis=1), np.gradient(soft, axis=0)
    n = np.stack([-dx * strength, dy * strength, np.ones_like(dx)], -1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)
    return (n * 0.5 + 0.5) * 255


def main():
    w, h = 1024, 256
    planks, high = wood(w, h, 3)
    front, front_high = dirt(planks, w, h), high
    for x in (62, w - 62):
        front, front_high = strap(front, front_high, x, 40)
    save("front.png", front)
    save("normal.png", normals(front_high, 1.6))

    # For those who leave: the same board with a red bar a brush has put across it.
    y, x = np.mgrid[0:h, 0:w]
    line = np.abs((y - h / 2) + (x - w / 2) * (h * 0.62 / (w * 0.72)))
    line += noise(w, h, 60, 60, 4) * 9
    inside = step(w * 0.375 - np.abs(x - w / 2) + noise(w, h, 90, 8, 3) * 30, -6, 6)
    bristle = step(noise(w, h, 260, 4, 3), -0.62, -0.05)
    paint = step(21 - line, -1.5, 1.5) * inside * (0.35 + 0.65 * bristle) * step(high, -0.7, -0.2)
    save("end.png", blend(front, [136, 30, 24], paint * 0.9))

    back, _ = wood(w, h, 3)
    save("back.png", dirt(back * 0.86, w, h))

    # Once round a post across, a metre of it up: the grain goes up.
    post, _ = wood(512, 256, 4)
    save("post.png", np.rot90(post * 0.92))


main()
