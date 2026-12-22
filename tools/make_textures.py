"""Generates every surface texture of the game. All of it is original.

Run with Blender's Python, which includes numpy:
  blender -b --python tools/make_textures.py
"""
import os
import numpy as np
import bpy

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../crates/client/assets/textures")
N = 1024
os.makedirs(OUT, exist_ok=True)
yy, xx = np.mgrid[0:N, 0:N] / N


def noise(seed, power=2.0, low=1, high=N):
    """Smooth random field that repeats seamlessly, scaled to 0..1."""
    rng = np.random.default_rng(seed)
    f = np.fft.fft2(rng.standard_normal((N, N)))
    k = np.hypot(np.fft.fftfreq(N)[:, None], np.fft.fftfreq(N)[None, :]) * N
    f *= np.where((k >= low) & (k <= high), 1 / np.maximum(k, 1) ** (power / 2 + 0.5), 0)
    v = np.real(np.fft.ifft2(f))
    lo, hi = np.percentile(v, [0.5, 99.5])
    return np.clip((v - lo) / (hi - lo), 0, 1)


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def save(name, rgb, srgb, alpha=None):
    h, w = rgb.shape[:2]
    img = bpy.data.images.new(name, w, h, alpha=alpha is not None, float_buffer=False)
    img.colorspace_settings.name = "sRGB" if srgb else "Non-Color"
    px = np.ones((h, w, 4), np.float32)
    px[..., :3] = np.clip(rgb, 0, 1)
    if alpha is not None:
        px[..., 3] = np.clip(alpha, 0, 1)
        img.alpha_mode = "CHANNEL_PACKED"
    img.pixels.foreach_set(px[::-1].ravel())
    img.filepath_raw = os.path.join(OUT, name + ".png")
    img.file_format = "PNG"
    img.save()


def surface(name, height, color, rough, metal=0.0, metres=4.0, depth=0.03):
    """Writes colour, normal and occlusion/roughness/metal maps from a height field."""
    scale = depth / (metres / N)
    dx = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) / 2 * scale
    dy = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) / 2 * scale
    n = np.dstack([-dx, dy, np.ones_like(dx)])
    n /= np.linalg.norm(n, axis=2, keepdims=True)
    blur = np.real(np.fft.ifft2(np.fft.fft2(height) * np.exp(
        -(np.hypot(np.fft.fftfreq(N)[:, None], np.fft.fftfreq(N)[None, :]) * 40) ** 2)))
    ao = np.clip(1 - np.maximum(blur - height, 0) * 1.6, 0.25, 1)
    save(name + "_color", color * ao[..., None] ** 0.6, True)
    save(name + "_normal", n * 0.5 + 0.5, False)
    save(name + "_orm", np.dstack([ao, np.broadcast_to(rough, (N, N)),
                                   np.broadcast_to(metal, (N, N))]), False)


def tint(value, dark, light):
    return np.array(dark) + (np.array(light) - np.array(dark)) * value[..., None]


def blocks(rows, widths, seed, joint, stagger=True):
    """Rows of rectangular blocks: distance to the nearest joint, and a value per block."""
    rng = np.random.default_rng(seed)
    dist, tone = np.zeros((N, N)), np.zeros((N, N))
    warp = (noise(seed + 50, 2, 2, 40) - 0.5) * 0.006
    y = (yy + warp) % 1 * rows
    row = np.floor(y).astype(int) % rows
    for r in range(rows):
        count = widths[r % len(widths)]
        cuts = (np.arange(count) + rng.uniform(-0.16, 0.16, count)) / count
        cuts = np.sort((cuts + (rng.random() if stagger else 0)) % 1)
        edges = np.concatenate([[cuts[-1] - 1], cuts, [cuts[0] + 1]])
        x = (xx + warp.T) % 1
        cell = np.searchsorted(cuts, x, side="right")
        d = np.minimum(x - edges[cell], edges[cell + 1] - x)
        tones = rng.random(count + 1)
        tones[-1] = tones[0]
        m = row == r
        dy = np.minimum(y % 1, 1 - y % 1) / rows
        dist[m] = np.minimum(d, dy)[m]
        tone[m] = tones[cell][m]
    return smooth(joint * 0.35, joint, dist), tone


def cells(count, seed):
    """Seamless cells around scattered points: border distance and a value per cell."""
    rng = np.random.default_rng(seed)
    g = np.stack(np.meshgrid(np.arange(count), np.arange(count)), -1).reshape(-1, 2)
    shift = np.where(g[:, 1:] % 2 == 1, 0.5, 0.0) * [[1, 0]]
    p = (g + 0.5 + shift + rng.uniform(-0.2, 0.2, g.shape)) / count
    tones = rng.random(len(p))
    first, second = np.full((N, N), 9.0), np.full((N, N), 9.0)
    tone = np.zeros((N, N))
    for (px, py), t in zip(p, tones):
        dx = np.abs(xx - px % 1)
        dy = np.abs(yy - py % 1)
        d = np.hypot(np.minimum(dx, 1 - dx), np.minimum(dy, 1 - dy))
        near = d < first
        second = np.where(near, first, np.minimum(second, d))
        tone = np.where(near, t, tone)
        first = np.where(near, d, first)
    return (second - first) * count, tone


grit, soft, broad = noise(1, 1.2), noise(2, 2.6), noise(3, 3.4, 1, 12)

# Weathered cathedral stone, with soot running down from the joints.
body, tone = blocks(8, [5, 4, 6, 5], 10, 0.0085)
pits = smooth(0.72, 0.9, noise(12, 1.0, 20))
streaks = np.clip(noise(13, 2.2, 1, 90)[:, :] * 0.6 + np.repeat(noise(14, 1.6)[:1], N, 0) * 0.6 - 0.35, 0, 1)
h = body * (0.72 + tone * 0.16 + soft * 0.16) - pits * 0.04 * body + grit * 0.04
c = tint(tone * 0.45 + soft * 0.35 + grit * 0.2, (0.20, 0.19, 0.20), (0.50, 0.47, 0.45))
c *= (0.35 + 0.65 * body)[..., None] * (1 - streaks * 0.55)[..., None]
surface("stone", h, c, np.clip(0.62 + grit * 0.2 - streaks * 0.22, 0, 1), depth=0.045)

# Street setts, with water standing in the low parts.
edge, tone = cells(16, 20)
dome = smooth(0.0, 0.55, edge) ** 0.7
low = smooth(0.42, 0.62, noise(21, 3.2, 1, 9))
h = dome * (0.7 + 0.2 * tone) + grit * 0.05
level = 0.34 + low * 0.34
wet = smooth(-0.03, 0.05, level - h)
h = np.maximum(h, level)
c = tint(tone * 0.5 + grit * 0.5, (0.085, 0.085, 0.10), (0.24, 0.23, 0.24))
c *= (0.45 + 0.55 * dome)[..., None] * (1 - wet * 0.6)[..., None]
surface("street", h, c, np.clip(0.42 + grit * 0.16 - low * 0.1, 0, 1) * (1 - wet) + 0.06 * wet, depth=0.035)

# Overlapping slates.
rows, per_row = 16, 10
r = np.floor(yy * rows)
fy = yy * rows - r
sx = xx * per_row + (r % 2) * 0.5
ident = (np.floor(sx) % per_row + r * per_row).astype(int)
tone = np.random.default_rng(30).random(rows * per_row)[ident]
gap = smooth(0.0, 0.05, np.minimum(sx % 1, 1 - sx % 1))
h = (0.25 + 0.6 * fy + tone * 0.1) * (0.5 + 0.5 * gap) + grit * 0.05
c = tint(tone * 0.6 + grit * 0.4, (0.06, 0.07, 0.09), (0.19, 0.20, 0.24)) * (0.5 + 0.5 * gap)[..., None]
surface("slate", h, c, 0.30 + grit * 0.22, depth=0.04)

# Paving for floors indoors: large worn slabs.
body, tone = blocks(4, [4], 40, 0.005)
h = body * (0.8 + tone * 0.06 + soft * 0.1) + grit * 0.03
c = tint(tone * 0.5 + soft * 0.3 + grit * 0.2, (0.13, 0.125, 0.14), (0.33, 0.31, 0.32)) * (0.4 + 0.6 * body)[..., None]
surface("paving", h, c, np.clip(0.26 + soft * 0.3 + (1 - body) * 0.3, 0, 1), depth=0.02)

# Black iron with rust breaking through.
rust = smooth(0.52, 0.78, noise(50, 2.0, 2) * 0.7 + grit * 0.3)
c = tint(grit, (0.045, 0.045, 0.055), (0.12, 0.12, 0.14)) * (1 - rust[..., None]) \
    + tint(noise(51, 1.4), (0.13, 0.045, 0.018), (0.36, 0.15, 0.06)) * rust[..., None]
surface("iron", soft * 0.4 + rust * 0.35 + grit * 0.1, c, 0.34 + rust * 0.42 + grit * 0.1, 0.9 - rust * 0.75, depth=0.012)

# Old planks.
planks = 8
p = np.floor(xx * planks)
grain = noise(60, 1.6)[:, (np.arange(N) * 1) % N]
grain = np.real(np.fft.ifft2(np.fft.fft2(np.random.default_rng(61).standard_normal((N, N))) * np.exp(
    -(np.fft.fftfreq(N)[:, None] * N / 5) ** 2 - (np.fft.fftfreq(N)[None, :] * N / 160) ** 2)))
grain = (grain - grain.min()) / np.ptp(grain)
tone = np.random.default_rng(62).random(planks)[p.astype(int) % planks]
gap = smooth(0.0, 0.05, np.minimum(xx * planks % 1, 1 - xx * planks % 1))
h = gap * (0.7 + 0.1 * tone) + grain * 0.25
c = tint(np.clip(grain * 0.7 + tone * 0.4, 0, 1), (0.055, 0.035, 0.025), (0.25, 0.16, 0.10)) * (0.3 + 0.7 * gap)[..., None]
surface("wood", h, c, 0.55 + grain * 0.2, depth=0.02)

# Heavy cloth: a coarse weave with creases running down it.
weave = 0.5 + 0.25 * np.sin(xx * N * np.pi / 8) + 0.25 * np.sin(yy * N * np.pi / 8)
crease = np.real(np.fft.ifft2(np.fft.fft2(np.random.default_rng(65).standard_normal((N, N))) * np.exp(
    -(np.fft.fftfreq(N)[:, None] * N / 3) ** 2 - (np.fft.fftfreq(N)[None, :] * N / 14) ** 2)))
crease = (crease - crease.min()) / np.ptp(crease)
worn = smooth(0.55, 0.85, soft * 0.6 + grit * 0.4)
c = tint(weave * 0.35 + crease * 0.65, (0.05, 0.05, 0.06), (0.34, 0.33, 0.36)) * (1 + worn * 0.5)[..., None]
surface("cloth", crease * 0.8 + weave * 0.05, c, 0.78 - worn * 0.15, metres=1.0, depth=0.035)

# Stained glass: glowing panes between black lead.
edge, tone = cells(16, 70)
pane = smooth(0.05, 0.13, edge)
# Mostly amber, with a few red and teal panes, so that a window reads as one light.
palette = np.array([[1.0, 0.45, 0.09], [1.0, 0.56, 0.16], [0.95, 0.38, 0.07], [1.0, 0.66, 0.28], [0.85, 0.3, 0.05],
                    [1.0, 0.5, 0.12], [0.7, 0.07, 0.04], [0.9, 0.42, 0.1], [0.06, 0.4, 0.44], [0.35, 0.05, 0.16]])
c = palette[(tone * len(palette)).astype(int) % len(palette)]
c = c * (0.45 + 0.55 * soft)[..., None] * pane[..., None]
save("stained", c, True)

# Lit windows of distant towers.
rng = np.random.default_rng(80)
cols, rows = 32, 48
lit = rng.random((rows, cols))
floors = rng.random(rows)[:, None] * 0.35
on = (lit + floors > 0.86)
hue = rng.random((rows, cols))
colors = np.where(hue[..., None] < 0.62, [1.0, 0.55, 0.2], np.where(hue[..., None] < 0.88, [0.2, 0.75, 0.9], [1.0, 0.15, 0.3]))
grid = colors * (on * rng.uniform(0.25, 1, (rows, cols)))[..., None]
r, q = (yy * rows).astype(int), (xx * cols).astype(int)
fx, fy = xx * cols % 1, yy * rows % 1
hole = (np.abs(fx - 0.5) < 0.2) & (np.abs(fy - 0.5) < 0.34)
save("windows", grid[r, q] * hole[..., None], True)
# A ball of fire or smoke, for cards that face the camera.
r = np.hypot(xx - 0.5, yy - 0.5) * 2
curl = noise(90, 2.4, 3)
body = np.clip(1.25 - r * 1.15 - (1 - curl) * 0.95 * (0.35 + r), 0, 1)
body = smooth(0.0, 0.55, body)
fire = np.dstack([body ** 0.8, body ** 1.7, body ** 3.2])
save("puff_fire", fire, True, body)
save("puff_smoke", tint(curl, (0.25, 0.25, 0.27), (0.7, 0.68, 0.7)), True, body * 0.75)
print("textures done")
