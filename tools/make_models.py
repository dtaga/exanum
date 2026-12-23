"""Models every gothic piece, character and weapon of the game. All of it is original.

  blender -b --python tools/make_models.py [-- preview.png]

Coordinates are the game's: Y up, metres. Pieces for walls face +Z with their back at Z = 0;
characters and weapons face -Z. Texture coordinates are metres / 4 everywhere; the game's
materials scale them. Material names are what the game looks up.
"""
import math
import os
import random
import sys
import bmesh
import bpy
from mathutils import Vector as V

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../crates/client/assets/models.glb")
bpy.ops.wm.read_factory_settings(use_empty=True)
TAU = math.tau


def material(name):
    return bpy.data.materials.get(name) or bpy.data.materials.new(name)


class Piece:
    def __init__(self, name):
        self.name, self.verts, self.faces, self.mats, self.slots = name, [], [], [], []

    def add(self, verts, faces, mat):
        if mat not in self.slots:
            self.slots.append(mat)
        base = len(self.verts)
        self.verts += [V(v) for v in verts]
        self.faces += [[base + i for i in f] for f in faces]
        self.mats += [self.slots.index(mat)] * len(faces)

    def loft(self, rings, mat):
        """A closed skin through rings of equally many points."""
        n = len(rings[0])
        verts = [p for r in rings for p in r]
        faces = [[r * n + i, r * n + (i + 1) % n, (r + 1) * n + (i + 1) % n, (r + 1) * n + i]
                 for r in range(len(rings) - 1) for i in range(n)]
        faces += [list(range(n))[::-1], list(range(len(verts) - n, len(verts)))]
        self.add(verts, faces, mat)

    def box(self, lo, hi, mat="stone"):
        (a, b, c), (d, e, f) = lo, hi
        self.loft([[(a, y, c), (d, y, c), (d, y, f), (a, y, f)] for y in (b, e)], mat)

    def lathe(self, at, profile, sides=8, mat="stone", turn=0.5, axis="y"):
        """Spins (radius, distance along the axis) pairs around an axis."""
        rings = []
        for r, h in profile:
            r = max(r, 0.001)
            ring = []
            for i in range(sides):
                a = (i + turn) / sides * TAU
                p = (r * math.cos(a), h, r * math.sin(a))
                ring.append(V(at) + V(p if axis == "y" else (p[0], p[2], h)))
            rings.append(ring)
        self.loft(rings, mat)

    def tube(self, path, radius, mat, sides=6):
        path = [V(p) for p in path]
        rings, side = [], None
        for i, p in enumerate(path):
            t = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
            if side is None:
                side = t.cross(V((0, 0, 1)) if abs(t.z) < 0.9 else V((0, 1, 0))).normalized()
            side = (side - t * side.dot(t)).normalized()
            up = t.cross(side)
            r = radius[i] if isinstance(radius, (list, tuple)) else radius
            rings.append([p + side * r * math.cos(k / sides * TAU) + up * r * math.sin(k / sides * TAU)
                          for k in range(sides)])
        self.loft(rings, mat)

    def moulding(self, path, width, z0, z1, mat="stone", closed=False):
        """A chamfered band along a path in the XY plane."""
        rings, n = [], len(path)
        for i, p in enumerate(path):
            a = path[(i - 1) % n] if closed else path[max(i - 1, 0)]
            b = path[(i + 1) % n] if closed else path[min(i + 1, n - 1)]
            t = V((b[0] - a[0], b[1] - a[1], 0)).normalized()
            s = V((-t.y, t.x, 0)) * width / 2
            p = V((p[0], p[1], 0))
            c = (z1 - z0) * 0.4
            rings.append([p - s + V((0, 0, z0)), p - s + V((0, 0, z1 - c)), p - s * 0.4 + V((0, 0, z1)),
                          p + s * 0.4 + V((0, 0, z1)), p + s + V((0, 0, z1 - c)), p + s + V((0, 0, z0))])
        if closed:
            rings.append(rings[0])
        self.loft(rings, mat)

    def slab(self, outline, z0, z1, mat):
        self.loft([[(x, y, z) for x, y in outline] for z in (z0, z1)], mat)

    def finish(self, bevel=0.0, angle=35, voxel=0.0, keep=0.4):
        mesh = bpy.data.meshes.new(self.name)
        # Blender is Z up; the exporter turns this back.
        mesh.from_pydata([(v.x, -v.z, v.y) for v in self.verts], [], self.faces)
        for s in self.slots:
            mesh.materials.append(material(s))
        mesh.polygons.foreach_set("material_index", self.mats)
        bm = bmesh.new()
        bm.from_mesh(mesh)
        bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=0.0002)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(mesh)
        bm.free()
        obj = bpy.data.objects.new(self.name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        if voxel:
            m = obj.modifiers.new("fuse", "REMESH")
            m.mode, m.voxel_size = "VOXEL", voxel
            m = obj.modifiers.new("soften", "SMOOTH")
            m.factor, m.iterations = 0.5, 3
            m = obj.modifiers.new("reduce", "DECIMATE")
            m.ratio = keep
        if bevel:
            m = obj.modifiers.new("edges", "BEVEL")
            m.width, m.segments, m.limit_method, m.angle_limit = bevel, 1, "ANGLE", math.radians(40)
            m.use_clamp_overlap = True
        obj.modifiers.new("triangles", "TRIANGULATE")
        graph = bpy.context.evaluated_depsgraph_get()
        done = bpy.data.meshes.new_from_object(obj.evaluated_get(graph), depsgraph=graph)
        obj.modifiers.clear()
        obj.data = done
        bpy.data.meshes.remove(mesh)
        done.name = self.name
        done.shade_smooth()
        done.set_sharp_from_angle(angle=math.radians(angle))
        uv = (done.uv_layers.new(name="UVMap") if not done.uv_layers else done.uv_layers[0]).data
        for face in done.polygons:
            n = face.normal
            for li in face.loop_indices:
                x, y, z = done.vertices[done.loops[li].vertex_index].co
                if abs(n.z) >= max(abs(n.x), abs(n.y)):
                    c = (x, y)
                elif abs(n.x) > abs(n.y):
                    c = (y, z)
                else:
                    c = (x, z)
                uv[li].uv = (c[0] / 4, c[1] / 4)
        return obj


def lancet(w, spring, x=0.0, y=0.0, steps=9):
    """Outline of a pointed arch: up the left side, over the point, down the right."""
    pts = [(x - w / 2, y), (x - w / 2, y + spring)]
    pts += [(x + w / 2 - w * math.cos(a), y + spring + w * math.sin(a))
            for a in [math.pi / 3 * i / steps for i in range(1, steps + 1)]]
    return pts + [(2 * x - p, q) for p, q in pts[-2::-1]]


def circle(r, x, y, n=24, turn=0.0):
    return [(x + r * math.cos((i + turn) / n * TAU), y + r * math.sin((i + turn) / n * TAU)) for i in range(n)]


def foil(r, x, y, lobes, n=6):
    """A trefoil, quatrefoil and so on."""
    pts = []
    for l in range(lobes):
        a = l / lobes * TAU + math.pi / 2
        cx, cy = x + r * 0.5 * math.cos(a), y + r * 0.5 * math.sin(a)
        spread = math.pi / 2 + math.pi / lobes * 0.6
        pts += [(cx + r * 0.5 * math.cos(a + s), cy + r * 0.5 * math.sin(a + s))
                for s in [spread * (2 * i / n - 1) for i in range(n + 1)]]
    return pts


def window(p, w, spring, x=0.0, y=0.0, frame=0.16, depth=0.22):
    """A tall window with a mullion, two smaller lights and a quatrefoil above them."""
    p.moulding(lancet(w + frame, spring, x, y), frame, 0, depth)
    p.moulding(lancet(w + frame * 2.8, spring, x, y), frame * 0.6, 0, depth * 0.6)
    p.slab(lancet(w, spring, x, y), 0.01, 0.05, "glass")
    p.box((x - w / 2 - frame * 1.8, y - 0.16, 0), (x + w / 2 + frame * 1.8, y, depth * 1.15))
    if w > 0.9:
        half, bar = w / 2, w * 0.05
        for s in (-1, 1):
            p.moulding(lancet(half, spring - half * 0.35, x + s * half / 2, y), bar, 0.04, depth * 0.62)
        p.moulding(foil(half * 0.42, x, y + spring + half * 0.72, 4), bar, 0.04, depth * 0.62, closed=True)
        for i in range(1, int(spring / 0.8)):
            p.box((x - w / 2, y + i * 0.8, 0.03), (x + w / 2, y + i * 0.8 + 0.03, 0.09), "iron")


def pinnacle(p, x, y, z, w, h, mat="stone"):
    """A square turret with gablets and a crocketed spire."""
    b = h * 0.36
    p.box((x - w / 2, y, z - w / 2), (x + w / 2, y + b, z + w / 2), mat)
    p.box((x - w * 0.6, y + b, z - w * 0.6), (x + w * 0.6, y + b + w * 0.14, z + w * 0.6), mat)
    for k in range(4):
        a = k * math.pi / 2
        s, c = round(math.sin(a)), round(math.cos(a))
        tri = [(-w * 0.55, 0), (w * 0.55, 0), (0, w * 1.05)]
        p.loft([[(x + u * c + d * s, y + b + w * 0.1 + v, z - u * s + d * c) for u, v in tri]
                for d in (w * 0.35, w * 0.58)], mat)
    top, foot = y + h, y + b + w * 0.14
    p.lathe((x, 0, z), [(w * 0.56, foot), (w * 0.05, top - w * 0.35)], 4, mat)
    p.lathe((x, 0, z), [(w * 0.05, top - w * 0.4), (w * 0.2, top - w * 0.22), (w * 0.05, top - w * 0.1), (0, top)], 6, mat)
    for i in range(1, 6):
        t = i / 6.5
        r, yy = w * 0.4 * (1 - t) + 0.02, foot + (top - foot) * t
        for k in range(4):
            a = k * math.pi / 2 + math.pi / 4
            q = V((x + r * 1.38 * math.cos(a), yy, z + r * 1.38 * math.sin(a)))
            p.lathe(q, [(0, -w * 0.05), (w * 0.09 * (1.2 - t), w * 0.02), (0, w * 0.13)], 4, mat)


def column(name, w, h):
    """A cluster of shafts around a core, within a square of width w."""
    p = Piece(name)
    r = w / 2
    p.box((-r, 0, -r), (r, 0.35, r))
    p.lathe((0, 0, 0), [(r * 1.0, 0.35), (r * 0.98, 0.5), (r * 0.8, 0.62), (r * 0.72, 0.75)], 8)
    p.lathe((0, 0, 0), [(r * 0.62, 0.6), (r * 0.62, h - 0.9)], 8)
    for i in range(8):
        a = (i + 0.0) / 8 * TAU
        d, s = (0.72, 0.17) if i % 2 == 0 else (0.62, 0.12)
        c = (r * d * math.cos(a), 0, r * d * math.sin(a))
        p.lathe(c, [(r * s * 1.6, 0.6), (r * s, 0.95), (r * s, h - 1.05), (r * s * 1.7, h - 0.7)], 8)
    if h > 6:
        p.lathe((0, 0, 0), [(r * 0.94, h * 0.5), (r, h * 0.5 + 0.08), (r * 0.94, h * 0.5 + 0.16)], 8)
    p.lathe((0, 0, 0), [(r * 0.7, h - 0.95), (r * 0.8, h - 0.8), (r * 0.78, h - 0.6), (r * 1.05, h - 0.28)], 8)
    for i in range(8):
        a = (i + 0.5) / 8 * TAU
        c = V((r * 0.86 * math.cos(a), h - 0.62, r * 0.86 * math.sin(a)))
        p.lathe(c, [(0.02, 0), (r * 0.17, 0.16), (r * 0.09, 0.3), (0, 0.32)], 5)
    p.box((-r, h - 0.3, -r), (r, h, r))
    return p.finish(0.012)


# --- Walls -------------------------------------------------------------------------------
p = Piece("window_tall")
window(p, 1.7, 4.2)
p.finish(0.008)

p = Piece("window_small")
window(p, 0.85, 1.35, frame=0.12, depth=0.16)
p.finish(0.006)

p = Piece("rose")
R = 2.1
p.slab(circle(R, 0, 0, 36), 0.01, 0.05, "glass")
for r, w, d in [(R + 0.1, 0.24, 0.3), (R + 0.36, 0.16, 0.18), (R * 0.36, 0.09, 0.18)]:
    p.moulding(circle(r, 0, 0, 48), w, 0.02, d, closed=True)
p.moulding(foil(R * 0.3, 0, 0, 6), 0.05, 0.04, 0.14, closed=True)
for i in range(12):
    a = i / 12 * TAU
    u = V((math.cos(a), math.sin(a)))
    p.moulding([tuple(u * R * 0.36), tuple(u * R * 0.98)], 0.07, 0.04, 0.16)
    m = V((math.cos(a + TAU / 24), math.sin(a + TAU / 24)))
    p.moulding(circle(R * 0.19, *(m * R * 0.78), 14), 0.05, 0.04, 0.14, closed=True)
p.finish(0.006)

# Surround of a doorway W wide and H high: jamb shafts, lintel, pointed tympanum and gable.
for name, W, H in [("portal", 5.0, 6.0), ("portal_small", 5.0, 4.0), ("portal_gallery", 3.0, 3.5)]:
    p = Piece(name)
    k = W / 5
    for s in (-1, 1):
        for i in range(3):
            x = s * (W / 2 + 0.12 + 0.24 * i)
            p.lathe((x, 0, 0.09 + 0.03 * (2 - i)), [(0.13, 0), (0.13, 0.22), (0.08, 0.34), (0.08, H - 0.4), (0.13, H - 0.12), (0.13, H)], 8)
    p.box((-W / 2 - 0.8, H, 0), (W / 2 + 0.8, H + 0.26, 0.26))
    tall = 0.42 if name != "portal" else 0.86
    for i in range(3):
        arc = [(x, H + 0.26 + y * tall) for x, y in lancet(W + 0.24 + 0.48 * i, 0.02, steps=14)]
        p.moulding(arc, 0.2, 0, 0.3 - 0.07 * i)
    p.slab([(x, H + 0.26 + y * tall) for x, y in lancet(W, 0.02, steps=14)], 0.01, 0.05, "glass")
    p.moulding(foil(W * 0.15, 0, H + 0.26 + W * 0.33 * tall, 3), 0.08, 0.04, 0.2, closed=True)
    p.finish(0.01)

# One bay of the buildings around the district: 7 m wide, 19 m to the cornice.
for name, seed in [("facade_a", 1), ("facade_b", 2)]:
    p = Piece(name)
    p.box((-3.5, 0, -0.5), (3.5, 19, 0))
    p.box((-3.5, 0, 0), (3.5, 0.7, 0.12))
    for x in (-3.5, 3.5):
        s = 1 if x < 0 else -1
        a, b = sorted((x, x + s * 0.42))
        for y0, y1, d in [(0, 5.4, 0.24), (5.4, 11.8, 0.2), (11.8, 19, 0.16)]:
            p.box((a, y0, 0), (b, y1, d))
    for y, d in [(5.4, 0.22), (11.8, 0.2), (18.5, 0.5), (18.9, 0.7)]:
        p.box((-3.5, y, 0), (3.5, y + 0.18, d))
    for i in range(9):
        x = -3.1 + i * 0.775
        p.moulding(lancet(0.6, 0.1, x, 17.5), 0.09, 0, 0.3)
    if seed == 1:
        p.moulding(lancet(3.2, 2.0, 0, 0), 0.3, 0, 0.24)
        p.moulding(lancet(2.5, 2.0, 0, 0), 0.22, 0, 0.17)
        p.slab(lancet(2.3, 2.0, 0, 0), 0.0, 0.03, "wood")
        for y in (0.7, 1.9):
            p.box((-1.1, y, 0.02), (1.1, y + 0.1, 0.06), "iron")
        window(p, 2.0, 2.9, 0, 6.6)
        for x in (-1.2, 1.2):
            window(p, 1.2, 2.4, x, 13.0)
    else:
        for x in (-1.45, 1.45):
            window(p, 1.3, 2.1, x, 1.3)
            window(p, 1.3, 2.7, x, 6.9)
        window(p, 2.2, 1.7, 0, 13.0)
    # Steep slate roof, gable and turrets.
    p.loft([[(-3.5, 19, z) for z in (-9, 0.5)] + [(-3.5, 28, -5.0)], [(3.5, 19, z) for z in (-9, 0.5)] + [(3.5, 28, -5.0)]], "slate")
    p.slab([(-2.1, 19.05), (2.1, 19.05), (0, 24.5)], -3.0, 0.45, "stone")
    p.moulding([(-2.2, 19.05), (0, 24.8), (2.2, 19.05)], 0.3, 0.3, 0.65)
    window(p, 0.9, 1.3, 0, 19.7)
    pinnacle(p, -3.5, 19, 0.0, 0.8, 5.5 + seed)
    p.finish()

p = Piece("pinnacle")
pinnacle(p, 0, 0, 0, 0.8, 5.2)
p.finish(0.01)

column("pillar_tall", 1.2, 12.0)
column("pillar_low", 1.0, 4.5)

# Ribs across the nave, from a pillar at x = -5 to one at x = 5 with the point at 11.9.
p = Piece("rib")
arc = [(x, 7.2 + (y * 4.65 / (10 * 0.866))) for x, y in lancet(10, 0.0, steps=16)]
for w, a, b in [(0.42, -0.14, 0.14), (0.2, -0.26, 0.26)]:
    p.loft([[(x + nx * w * o, y + ny * w * o, z) for o, z in [(-0.5, a), (0.5, a), (0.5, b), (-0.5, b)]]
            for (x, y), (nx, ny) in zip(arc, [((0 - x) / 10, (7.2 - y) / 10 + 0.6) for x, y in arc])], "stone")
p.lathe((0, 11.2, 0), [(0, -0.5), (0.16, -0.32), (0.34, -0.1), (0.3, 0.3)], 8)
p.finish(0.01)

# --- Beasts and saints -------------------------------------------------------------------
p = Piece("gargoyle")
p.tube([(0, -0.05, -0.1), (0, 0.0, 0.35), (0, 0.12, 0.75), (0, 0.32, 1.02), (0, 0.42, 1.18)], [0.24, 0.27, 0.22, 0.15, 0.13], "stone", 10)
p.tube([(0, 0.44, 1.12), (0, 0.45, 1.3), (0, 0.38, 1.5), (0, 0.36, 1.6)], [0.15, 0.18, 0.11, 0.05], "stone", 10)
p.tube([(0, 0.32, 1.2), (0, 0.24, 1.36), (0, 0.22, 1.5)], [0.09, 0.08, 0.03], "stone", 8)
for s in (-1, 1):
    p.tube([(s * 0.09, 0.56, 1.24), (s * 0.18, 0.74, 1.16), (s * 0.2, 0.86, 1.0)], [0.055, 0.04, 0.012], "stone")
    p.tube([(s * 0.13, 0.5, 1.2), (s * 0.3, 0.56, 1.12)], [0.06, 0.012], "stone")
    p.tube([(s * 0.2, 0.05, 0.2), (s * 0.36, 0.1, 0.4), (s * 0.34, -0.22, 0.32), (s * 0.32, -0.26, 0.5)], [0.17, 0.16, 0.08, 0.07], "stone", 8)
    p.tube([(s * 0.18, 0.12, 0.75), (s * 0.27, -0.05, 0.82), (s * 0.24, -0.24, 0.86), (s * 0.24, -0.26, 1.02)], [0.12, 0.09, 0.07, 0.06], "stone", 8)
    root, tips = V((s * 0.14, 0.22, 0.62)), [V((s * 0.5, 1.15, 0.45)), V((s * 0.75, 0.85, 0.05)), V((s * 0.7, 0.45, -0.1)), V((s * 0.4, 0.2, 0.05))]
    for t in tips[:3]:
        p.tube([root, root.lerp(t, 0.5) + V((s * 0.06, 0.06, 0)), t], [0.05, 0.04, 0.015], "stone")
    skin = [root] + tips
    o = V((s * 0.03, 0, 0.02))
    p.loft([[v - o for v in skin], [v + o for v in skin]], "stone")
p.box((-0.3, -0.42, -0.1), (0.3, -0.24, 0.95))
p.finish(voxel=0.028, keep=0.35, angle=60)


def oval(x, y, z, rx, rz, n=14, front=1.0):
    return [(x + rx * math.cos(i / n * TAU), y, z + rz * math.sin(i / n * TAU) * (front if math.sin(i / n * TAU) < 0 else 1)) for i in range(n)]


def folds(x, y, z, rx, rz, depth, n=28, count=7, shift=0.0):
    ring = []
    for i in range(n):
        a = i / n * TAU
        k = 1 + depth * math.sin(a * count + shift)
        ring.append((x + rx * k * math.cos(a), y, z + rz * k * math.sin(a)))
    return ring


# A hooded guardian leaning on a sword, for the monuments. 3.6 m tall.
p = Piece("statue")
p.loft([folds(0, y, 0, rx, rz, d, shift=y) for y, rx, rz, d in
        [(0, 0.62, 0.55, 0.09), (0.5, 0.55, 0.48, 0.09), (1.4, 0.42, 0.36, 0.06), (2.0, 0.4, 0.32, 0.03), (2.6, 0.5, 0.33, 0.02), (2.85, 0.36, 0.28, 0.0), (2.95, 0.2, 0.2, 0.0)]], "stone")
p.loft([oval(0, 2.82, 0, 0.26, 0.26), oval(0, 3.05, -0.02, 0.25, 0.27), oval(0, 3.3, 0.0, 0.2, 0.23), oval(0, 3.5, 0.06, 0.09, 0.1), oval(0, 3.62, 0.1, 0.02, 0.02)], "stone")
for s in (-1, 1):
    p.tube([(s * 0.44, 2.6, 0), (s * 0.56, 2.05, -0.12), (s * 0.3, 1.75, -0.42), (0, 1.78, -0.56)], [0.17, 0.16, 0.12, 0.08], "stone", 10)
p.box((-0.07, 0.05, -0.6), (0.07, 1.55, -0.55))
p.box((-0.32, 1.52, -0.62), (0.32, 1.6, -0.52))
p.tube([(0, 1.6, -0.57), (0, 1.95, -0.57)], 0.045, "stone", 8)
p.box((-0.75, -0.05, -0.75), (0.75, 0.08, 0.75))
p.finish(voxel=0.035, keep=0.35, angle=55)

# --- Street furniture --------------------------------------------------------------------
p = Piece("lantern")
p.box((-0.12, -0.3, 0), (0.12, 0.35, 0.05), "iron")
p.tube([(0, -0.2, 0.03), (0, 0.05, 0.3), (0, 0.32, 0.5), (0, 0.34, 0.72)], 0.028, "iron")
p.tube([(0, 0.28, 0.03), (0, 0.34, 0.4), (0, 0.34, 0.72)], 0.022, "iron")
p.lathe((0, 0, 0.72), [(0.02, 0.36), (0.03, 0.22), (0.22, 0.06), (0.24, 0.02)], 6, "iron")
p.lathe((0, 0, 0.72), [(0.11, -0.42), (0.17, 0.03)], 6, "lamp")
p.lathe((0, 0, 0.72), [(0.02, -0.58), (0.13, -0.46), (0.13, -0.42)], 6, "iron")
for i in range(6):
    a = (i + 0.5) / 6 * TAU
    c, s = math.cos(a), math.sin(a)
    p.tube([(0.12 * c, -0.44, 0.72 + 0.12 * s), (0.19 * c, 0.04, 0.72 + 0.19 * s)], 0.012, "iron", 4)
p.finish()

p = Piece("brazier")
p.lathe((0, 0, 0), [(0.3, 0), (0.3, 0.06), (0.05, 0.14), (0.05, 0.8), (0.12, 0.86), (0.34, 1.05), (0.38, 1.2), (0.32, 1.18), (0.1, 1.02)], 10, "iron")
p.lathe((0, 0, 0), [(0.28, 1.1), (0.2, 1.24), (0.0, 1.3)], 7, "lamp")
p.finish()


# Neon signs: an invented script on hanging boards, and three emblems.
def glyph(p, x, y, s, rng, z=0.16):
    nodes = [(-0.5, 1), (0.5, 1), (-0.5, 0), (0.5, 0), (-0.5, -1), (0.5, -1), (0, 1), (0, 0), (0, -1)]
    strokes = [(0, 1), (2, 3), (4, 5), (0, 2), (2, 4), (1, 3), (3, 5), (6, 7), (7, 8), (0, 7), (7, 5), (1, 7), (7, 4)]
    for a, b in rng.sample(strokes, 5):
        (ax, ay), (bx, by) = nodes[a], nodes[b]
        p.tube([(x + ax * s * 0.7, y + ay * s * 0.55, z), (x + bx * s * 0.7, y + by * s * 0.55, z)], s * 0.045, "neon", 6)


rng = random.Random(77)
for i in range(3):
    p = Piece(f"sign_{i}")
    n, s = [5, 4, 6][i], [0.95, 1.2, 0.7][i]
    h = n * s * 1.45
    for a, b in [((-s * 0.68, -0.15, 0), (s * 0.68, h + 0.15, 0.1))]:
        p.box(a, b, "iron")
    for x in (-s * 0.72, s * 0.72):
        p.tube([(x, -0.2, 0.09), (x, h + 0.2, 0.09)], 0.035, "trim_neon", 6)
    for y in (0.2, h - 0.2):
        p.box((-s * 0.4, y, -0.5), (-s * 0.32, y + 0.06, 0), "iron")
        p.box((s * 0.32, y, -0.5), (s * 0.4, y + 0.06, 0), "iron")
    for k in range(n):
        glyph(p, 0, s * 0.72 + k * s * 1.45, s, rng)
    p.finish()

p = Piece("sign_wide")
p.box((-3.4, -0.75, 0), (3.4, 0.75, 0.1), "iron")
for y in (-0.8, 0.8):
    p.tube([(-3.4, y, 0.08), (3.4, y, 0.08)], 0.04, "trim_neon")
for k in range(6):
    glyph(p, -2.75 + k * 1.1, 0, 0.95, rng)
p.finish()

p = Piece("emblem_eye")
lid = [(1.3 * math.cos(math.pi * i / 16), 0.75 * math.sin(math.pi * i / 16)) for i in range(17)]
p.tube([(x, y, 0.2) for x, y in lid], 0.05, "neon")
p.tube([(x, -y, 0.2) for x, y in lid], 0.05, "neon")
p.tube([(x, y, 0.2) for x, y in circle(0.42, 0, 0, 20)] + [(0.42, 0, 0.2)], 0.05, "trim_neon")
p.tube([(0, 0.25, 0.2), (0, -0.25, 0.2)], 0.07, "neon")
for i in range(7):
    a = math.pi * (0.2 + 0.6 * i / 6)
    p.tube([(1.45 * math.cos(a), 0.55 + 0.45 * math.sin(a), 0.2), (1.75 * math.cos(a), 0.55 + 0.85 * math.sin(a), 0.2)], 0.035, "trim_neon")
p.box((-0.05, -0.8, 0.02), (0.05, 0.8, 0.14), "iron")
p.box((-1.35, -0.05, 0.02), (1.35, 0.05, 0.14), "iron")
p.finish()

p = Piece("emblem_arch")
p.tube([(x, y, 0.2) for x, y in lancet(1.6, 1.4)], 0.055, "neon")
p.tube([(x, y, 0.2) for x, y in lancet(1.05, 1.25, 0, 0.1)], 0.04, "trim_neon")
p.tube([(x, y + 1.6, 0.2) for x, y in foil(0.36, 0, 0, 4)], 0.04, "neon")
p.box((-0.8, 0.5, 0.02), (0.8, 0.6, 0.14), "iron")
p.finish()

p = Piece("banner")
rows, cols = 14, 8
for side in (0,):
    front, back = [], []
    grid = [[(-0.7 + 1.4 * c / cols, -4.4 * r / rows - (0.5 * (1 - abs(2 * c / cols - 1)) if r == rows else 0),
              0.22 + 0.05 * math.sin(c * 1.7 + r * 0.5) * (r / rows)) for c in range(cols + 1)] for r in range(rows + 1)]
    n = cols + 1
    verts = [q for r in grid for q in r] + [(x, y, z - 0.02) for r in grid for x, y, z in r]
    off = n * (rows + 1)
    faces = []
    for r in range(rows):
        for c in range(cols):
            i = r * n + c
            faces += [[i, i + 1, i + n + 1, i + n], [off + i, off + i + n, off + i + n + 1, off + i + 1]]
    edge = [c for c in range(n)] + [r * n + n - 1 for r in range(1, rows + 1)] + [rows * n + c for c in range(n - 2, -1, -1)] + [r * n for r in range(rows - 1, 0, -1)]
    faces += [[edge[i], off + edge[i], off + edge[(i + 1) % len(edge)], edge[(i + 1) % len(edge)]] for i in range(len(edge))]
    p.add(verts, faces, "banner")
p.tube([(-0.85, 0.03, 0.21), (0.85, 0.03, 0.21)], 0.035, "iron")
p.tube([(x, y - 1.7, 0.27) for x, y in lancet(0.7, 0.5)], 0.02, "trim_neon")
for x in (-0.75, 0.75):
    p.box((x - 0.03, 0, 0), (x + 0.03, 0.06, 0.22), "iron")
p.finish()

# A cable with small lamps, hanging between x = -5 and x = 5.
p = Piece("cable")
sag = lambda x: -1.1 * (1 - (x / 5) ** 2)
p.tube([(x, sag(x), 0) for x in [i * 0.5 - 5 for i in range(21)]], 0.02, "iron", 5)
for x in (-3.6, -1.8, 0, 1.8, 3.6):
    p.lathe((x, sag(x), 0), [(0.03, 0.0), (0.05, -0.1), (0.01, -0.12)], 6, "iron")
    p.lathe((x, sag(x), 0), [(0.02, -0.11), (0.08, -0.2), (0.02, -0.29)], 8, "lamp")
p.finish()

# --- Skyline -----------------------------------------------------------------------------
for i, (w, h, tiers) in enumerate([(26, 95, 4), (34, 150, 5), (20, 120, 6)]):
    p = Piece(f"tower_{i}")
    y, width = 0.0, w
    for t in range(tiers):
        tall = h * (0.42 if t == 0 else 0.58 * (0.62 ** (t - 1)) / sum(0.62 ** k for k in range(tiers - 1)))
        r = width / 2
        p.box((-r, y, -r), (r, y + tall, r), "tower")
        ribs = 4
        for k in range(ribs + 1):
            u = -r + width * k / ribs
            for a, b in [((u - 0.7, y, r), (u + 0.7, y + tall + 2, r + 1.2)), ((u - 0.7, y, -r - 1.2), (u + 0.7, y + tall + 2, -r)),
                         ((r, y, u - 0.7), (r + 1.2, y + tall + 2, u + 0.7)), ((-r - 1.2, y, u - 0.7), (-r, y + tall + 2, u + 0.7))]:
                p.box(a, b, "far_stone")
        p.box((-r - 1.4, y + tall - 1.5, -r - 1.4), (r + 1.4, y + tall, r + 1.4), "far_stone")
        for sx in (-1, 1):
            for sz in (-1, 1):
                p.lathe((sx * r, 0, sz * r), [(width * 0.09, y + tall), (width * 0.09, y + tall + width * 0.2), (0.1, y + tall + width * 0.75)], 4, "far_stone")
        y += tall
        width *= 0.7
    p.lathe((0, 0, 0), [(width * 0.8, y), (width * 0.55, y + width * 0.8), (0.15, y + width * 3.2)], 8, "far_stone")
    p.lathe((0, 0, 0), [(0.1, y + width * 3.2 - 1), (0.5, y + width * 3.2), (0.1, y + width * 3.2 + 1)], 6, "beacon")
    p.finish()

# --- The figure: hood, mantle and long coat, from -0.9 to 0.95 -----------------------------
p = Piece("figure_body")
p.loft([folds(0, y, z, rx, rz, d, 24, 6) for y, z, rx, rz, d in
        [(-0.02, 0, 0.21, 0.155, 0.0), (0.1, 0, 0.185, 0.14, 0.0), (0.3, 0, 0.225, 0.155, 0.0), (0.44, 0, 0.215, 0.14, 0.0), (0.52, 0, 0.09, 0.09, 0.0)]], "cloth")
p.loft([folds(0, y, z, rx, rz, d, 28, 7) for y, z, rx, rz, d in
        [(0.2, 0.02, 0.33, 0.24, 0.1), (0.3, 0.02, 0.315, 0.225, 0.07), (0.43, 0.01, 0.255, 0.18, 0.02), (0.53, 0.01, 0.13, 0.13, 0.0)]], "mantle")
p.loft([oval(0, y, z, rx, rz) for y, z, rx, rz in
        [(0.47, 0.02, 0.14, 0.14), (0.58, 0.01, 0.145, 0.16), (0.7, 0.01, 0.15, 0.17), (0.8, 0.03, 0.12, 0.14), (0.88, 0.08, 0.06, 0.07), (0.94, 0.14, 0.012, 0.012)]], "mantle")
p.tube([(x, y, -0.15 - 0.035 * (1 - (x / 0.11) ** 2)) for x, y in lancet(0.19, 0.1, 0, 0.55, 6)], 0.011, "trim_metal", 5)
# Hem of the mantle, crossed straps and pouches.
p.tube([(x, y, z) for x, y, z in folds(0, 0.205, 0.02, 0.332, 0.242, 0.07, 28, 7)] + [folds(0, 0.205, 0.02, 0.332, 0.242, 0.07, 28, 7)[0]], 0.009, "trim_metal", 5)
p.tube([(0.2, 0.42, -0.11), (0.02, 0.24, -0.2), (-0.19, 0.05, -0.13)], 0.026, "leather", 6)
p.lathe((0.0, 0.29, -0.215), [(0.035, -0.012), (0.045, 0.0), (0.03, 0.012), (0.01, 0.016)], 8, "trim_metal", axis="z")
face = [(x, y, -0.165 - 0.03 * (1 - (x / 0.09) ** 2)) for x, y in lancet(0.17, 0.09, 0, 0.555, 5)]
p.loft([[(x, y, z + 0.05) for x, y, z in face], [(x * 0.9, y, z) for x, y, z in face]], "dark")
for s in (-1, 1):
    p.loft([[(s * 0.018, 0.655, z), (s * 0.068, 0.672, z + 0.012), (s * 0.066, 0.652, z + 0.012), (s * 0.02, 0.638, z)] for z in (-0.19, -0.212)], "accent")
    p.lathe((s * 0.255, 0.4, 0.0), [(0.11, -0.07), (0.115, 0.0), (0.075, 0.07), (0.01, 0.1)], 9, "iron")
    p.tube([(s * 0.22, 0.42, 0), (s * 0.33, 0.17, 0.05) if s > 0 else (-0.31, 0.16, -0.12), (0.17, 0.13, -0.17) if s > 0 else (0.11, 0.16, -0.44)], [0.075, 0.06, 0.045], "cloth", 9)
    p.lathe((0.17, 0.13, -0.18) if s > 0 else (0.11, 0.17, -0.46), [(0.01, -0.05), (0.05, -0.02), (0.05, 0.03), (0.01, 0.06)], 7, "leather")
p.loft([folds(0, y, 0, 0.22, 0.17, 0, 20) for y in (-0.01, 0.06)], "leather")
p.box((-0.05, -0.01, -0.19), (0.05, 0.065, -0.165), "accent")
p.tube([(-0.2, 0.42, -0.1), (0.0, 0.22, -0.18), (0.2, 0.04, -0.12)], 0.022, "accent", 6)
for x in (-0.13, 0.13):
    p.box((x - 0.04, -0.09, -0.2), (x + 0.04, 0.0, -0.15), "leather")
p.finish(0.004, angle=50)

p = Piece("figure_coat")
rings = []
for y, r, d in [(0.02, 0.2, 0.0), (-0.2, 0.25, 0.05), (-0.45, 0.3, 0.09), (-0.68, 0.335, 0.12)]:
    outer = []
    for i in range(25):
        a = math.radians(-60 + 300 * i / 24)
        k = r * (1 + d * math.sin(i * 1.3))
        outer.append((k * math.cos(a), y - 0.03 * math.cos(i * 1.3) * d * 8, k * 0.82 * math.sin(a) + 0.01))
    inner = [(x * 0.94, yy, z * 0.94) for x, yy, z in outer[::-1]]
    rings.append(outer + inner)
p.loft(rings, "mantle")
p.finish(angle=60)

# A leg hangs from its hip at the origin.
p = Piece("figure_leg")
p.tube([(0, 0.05, 0), (0, -0.4, -0.02), (0, -0.5, 0.0)], [0.095, 0.07, 0.065], "cloth", 9)
p.loft([oval(0, y, z, rx, rz, 10) for y, z, rx, rz in [(-0.42, 0, 0.085, 0.09), (-0.6, 0.01, 0.07, 0.08), (-0.76, 0, 0.06, 0.07), (-0.85, -0.05, 0.062, 0.14)]], "leather")
p.box((-0.055, -0.5, -0.105), (0.055, -0.38, -0.07), "iron")
p.finish(0.006, angle=50)

# --- The horde. Arms hang from their shoulder at the origin, legs from their hip. ---------
# A starved runner with an iron spine and blades for hands.
p = Piece("ghoul_body")
p.loft([oval(0, y, z, rx, rz, 14) for y, z, rx, rz in
        [(-0.12, 0.08, 0.1, 0.08), (0.02, 0.09, 0.13, 0.1), (0.14, 0.05, 0.09, 0.08), (0.3, -0.05, 0.16, 0.13), (0.42, -0.13, 0.19, 0.13), (0.5, -0.19, 0.1, 0.08)]], "leather")
for i in range(5):
    y, z, w = 0.16 + 0.065 * i, 0.03 - 0.045 * i, 0.12 + 0.018 * i
    p.tube([(-w, y, z + 0.07), (-w * 0.9, y - 0.02, z - 0.08), (0, y - 0.04, z - 0.15), (w * 0.9, y - 0.02, z - 0.08), (w, y, z + 0.07)], 0.013, "iron", 5)
    p.lathe((0, y + 0.02, z + 0.13), [(0.03, -0.02), (0.035, 0.0), (0.008, 0.1)], 5, "iron", axis="z")
p.loft([oval(0, y, z, rx, rz, 12) for y, z, rx, rz in
        [(0.44, -0.3, 0.05, 0.07), (0.5, -0.31, 0.085, 0.12), (0.58, -0.28, 0.1, 0.13), (0.66, -0.24, 0.07, 0.09), (0.69, -0.22, 0.02, 0.03)]], "cloth")
p.box((-0.06, 0.43, -0.43), (0.06, 0.5, -0.34), "iron")
for i in range(5):
    p.lathe((-0.045 + 0.0225 * i, 0.44, -0.425), [(0.001, -0.05), (0.01, 0.0)], 4, "trim_metal")
for s in (-1, 1):
    p.lathe((s * 0.04, 0.565, -0.405), [(0.005, -0.03), (0.022, -0.015), (0.022, 0.02)], 7, "accent", axis="z")
    p.lathe((s * 0.2, 0.42, -0.12), [(0.06, -0.05), (0.075, 0.0), (0.03, 0.06)], 7, "iron")
p.lathe((0, 0.32, -0.17), [(0.005, -0.03), (0.035, -0.015), (0.035, 0.02)], 8, "accent", axis="z")
for a, x in [(0.3, -0.1), (0.42, 0.02), (0.28, 0.1)]:
    p.loft([[(x - 0.05, 0.0, 0.0), (x + 0.05, 0.0, 0.0), (x + 0.05, 0.0, 0.015), (x - 0.05, 0.0, 0.015)],
            [(x - 0.04, -a, -0.03), (x + 0.02, -a + 0.06, -0.03), (x + 0.02, -a + 0.06, -0.02), (x - 0.04, -a, -0.02)]], "cloth")
p.finish(0.003, angle=50)

p = Piece("ghoul_arm")
p.tube([(0, 0, 0), (0, -0.3, 0.05), (0, -0.33, 0.03), (0, -0.62, -0.16)], [0.045, 0.032, 0.036, 0.026], "leather", 8)
p.tube([(0.03, -0.05, 0.03), (0.035, -0.3, 0.085), (0.03, -0.55, -0.07)], 0.01, "iron", 5)
p.lathe((0, -0.32, 0.05), [(0.04, -0.03), (0.045, 0.0), (0.04, 0.03)], 7, "iron")
for x in (-0.035, 0.0, 0.035):
    p.loft([[(x - 0.007, -0.6, -0.17), (x + 0.007, -0.6, -0.17), (x + 0.007, -0.64, -0.13), (x - 0.007, -0.64, -0.13)],
            [(x * 1.3 - 0.006, -0.72, -0.27), (x * 1.3 + 0.006, -0.72, -0.27), (x * 1.3 + 0.006, -0.76, -0.22), (x * 1.3 - 0.006, -0.76, -0.22)],
            [(x * 1.5 - 0.002, -0.76, -0.47), (x * 1.5 + 0.002, -0.76, -0.47), (x * 1.5 + 0.002, -0.765, -0.465), (x * 1.5 - 0.002, -0.765, -0.465)]], "trim_metal")
p.finish(0.002, angle=45)

p = Piece("ghoul_leg")
p.tube([(0, 0.03, 0), (0, -0.36, -0.14), (0, -0.4, -0.12), (0, -0.72, 0.08), (0, -0.84, 0.0)], [0.06, 0.042, 0.046, 0.026, 0.03], "leather", 8)
p.tube([(0.035, -0.02, 0.0), (0.04, -0.36, -0.11), (0.03, -0.7, 0.09)], 0.011, "iron", 5)
for x in (-0.03, 0.03):
    p.loft([[(x - 0.02, y, z) for y, z in [(-0.8, 0.02), (-0.87, 0.02)]] + [(x + 0.02, y, z) for y, z in [(-0.87, 0.02), (-0.8, 0.02)]],
            [(x - 0.008, y, -0.16) for y in (-0.85, -0.87)] + [(x + 0.008, y, -0.16) for y in (-0.87, -0.85)]], "iron")
p.finish(0.003, angle=50)

# A blank iron mask and a halo, worn over the hooded figure.
p = Piece("cultist_mask")
p.loft([[(x * k, 0.55 + (y - 0.55) * k, z) for x, y in lancet(0.2, 0.13, 0, 0.535, 6)] for k, z in [(1.0, -0.17), (0.97, -0.215), (0.6, -0.245)]], "trim_metal")
for s in (-1, 1):
    p.box((s * 0.045 - 0.03, 0.665, -0.245), (s * 0.045 + 0.03, 0.679, -0.22), "accent")
for i in range(4):
    p.box((-0.004, 0.56 + 0.022 * i, -0.252), (0.004, 0.573 + 0.022 * i, -0.235), "dark")
p.moulding(circle(0.27, 0, 0.7, 32), 0.022, 0.14, 0.165, "accent", closed=True)
for i in range(12):
    a = i / 12 * TAU
    c, s = math.cos(a), math.sin(a)
    p.tube([(0.29 * c, 0.7 + 0.29 * s, 0.15), (0.36 * c, 0.7 + 0.36 * s, 0.15)], [0.012, 0.003], "trim_metal", 5)
p.finish(0.002, angle=45)

# Two and a half metres of furnace and plate, from -1.3 to 1.3.
p = Piece("brute_body")
p.loft([oval(0, y, z, rx, rz, 16) for y, z, rx, rz in
        [(-0.42, 0, 0.36, 0.3), (-0.2, 0, 0.42, 0.36), (0.15, 0.0, 0.5, 0.4), (0.5, 0.02, 0.6, 0.42), (0.78, 0.03, 0.5, 0.36), (0.9, 0.0, 0.22, 0.22)]], "iron")
for y, rx, rz in [(-0.3, 0.42, 0.36), (0.0, 0.49, 0.41), (0.3, 0.57, 0.44)]:
    ring = oval(0, y, 0, rx, rz, 22)
    p.tube(ring + ring[:1], 0.035, "trim_metal", 6)
# The furnace door in its chest.
p.box((-0.2, 0.08, -0.46), (0.2, 0.52, -0.36), "dark")
for i in range(5):
    p.box((-0.15 + 0.065 * i, 0.13, -0.475), (-0.11 + 0.065 * i, 0.47, -0.45), "accent")
p.tube([(x, y, -0.47) for x, y in lancet(0.44, 0.34, 0, 0.06, 6)], 0.025, "trim_metal", 6)
# A small head behind a visor, low between the shoulders.
p.lathe((0, 0.95, -0.16), [(0.17, -0.12), (0.2, 0.02), (0.17, 0.18), (0.06, 0.27)], 8, "iron")
p.box((-0.12, 0.98, -0.365), (0.12, 1.015, -0.33), "accent")
for i in range(5):
    p.box((-0.1 + 0.045 * i, 0.86, -0.36), (-0.08 + 0.045 * i, 0.95, -0.33), "dark")
for s in (-1, 1):
    p.lathe((s * 0.66, 0.7, 0), [(0.3, -0.16), (0.32, 0.0), (0.24, 0.16), (0.08, 0.26)], 10, "iron")
    for a in (-0.7, 0.0, 0.7):
        p.lathe((s * (0.7 + 0.06 * abs(a)), 0.86, a * 0.28), [(0.05, 0.0), (0.035, 0.1), (0.002, 0.28)], 6, "trim_metal")
    p.lathe((s * 0.24, 0.6, 0.42), [(0.09, 0), (0.09, 0.6), (0.12, 0.62), (0.12, 0.68), (0.07, 0.68)], 9, "iron")
    p.lathe((s * 0.24, 0.6, 0.42), [(0.065, 0.66), (0.06, 0.69)], 9, "accent")
p.loft([folds(0, y, 0, 0.44, 0.38, d, 28, 7) for y, d in ((-0.36, 0.0), (-0.75, 0.1))], "mantle")
p.finish(0.006, angle=45)

p = Piece("brute_arm")
p.tube([(0, 0, 0), (0, -0.5, 0.04), (0, -0.56, 0.0), (0, -1.0, -0.14)], [0.16, 0.13, 0.16, 0.18], "cloth", 10)
p.lathe((0, -0.52, 0.02), [(0.17, -0.1), (0.2, 0.0), (0.17, 0.1)], 10, "iron")
p.lathe((0, -0.86, -0.1), [(0.21, -0.17), (0.24, -0.1), (0.2, 0.18)], 10, "iron")
p.box((-0.18, -1.33, -0.36), (0.18, -1.02, 0.04), "iron")
for i in range(3):
    p.lathe((-0.11 + 0.11 * i, -1.2, -0.36), [(0.002, -0.14), (0.04, 0.0), (0.05, 0.04)], 6, "trim_metal", axis="z")
p.box((-0.12, -1.06, -0.3), (0.12, -1.02, -0.26), "accent")
p.finish(0.012, angle=45)

p = Piece("brute_leg")
p.tube([(0, 0.05, 0), (0, -0.4, -0.04), (0, -0.8, 0.0)], [0.2, 0.17, 0.15], "cloth", 10)
p.lathe((0, -0.4, -0.04), [(0.19, -0.1), (0.22, 0.0), (0.18, 0.1)], 9, "iron")
p.lathe((0, -0.66, 0), [(0.2, -0.16), (0.17, 0.12)], 9, "iron")
p.box((-0.17, -0.92, -0.3), (0.17, -0.78, 0.16), "iron")
p.finish(0.01, angle=45)

# --- Weapons: barrel along -Z, grip near the origin --------------------------------------
p = Piece("shotgun")
for x in (-0.024, 0.024):
    p.lathe((x, 0.02, 0), [(0.012, -0.5), (0.023, -0.5), (0.026, -0.47), (0.022, -0.44), (0.022, 0.0), (0.027, 0.02)][::1], 12, "iron", axis="z")
p.box((-0.042, -0.035, -0.02), (0.042, 0.05, 0.15), "iron")
p.box((-0.036, -0.03, -0.32), (0.036, 0.002, -0.08), "grip")
for z in (-0.3, -0.24, -0.18, -0.12):
    p.box((-0.039, -0.034, z), (0.039, -0.004, z + 0.018), "iron")
p.loft([[(x, y, z) for x, y in [(-w, a), (w, a), (w, b), (-w, b)]] for z, w, a, b in [(0.14, 0.028, -0.035, 0.035), (0.24, 0.022, -0.09, -0.01), (0.42, 0.026, -0.15, -0.03), (0.48, 0.028, -0.17, -0.03)]], "grip")
p.tube([(0, -0.03, 0.04), (0, -0.075, 0.06), (0, -0.075, 0.11), (0, -0.04, 0.13)], 0.006, "iron")
p.tube([(-0.0, 0.052, -0.42), (0.0, 0.052, 0.0)], 0.006, "glow", 6)
for s in (-1, 1):
    p.tube([(s * 0.03, 0.05, 0.1), (s * 0.034, 0.085, 0.13), (s * 0.03, 0.085, 0.155)], 0.008, "iron")
p.finish(0.003)

p = Piece("nailgun")
p.box((-0.05, -0.045, -0.06), (0.05, 0.05, 0.2), "iron")
for i in range(4):
    a = i / 4 * TAU + math.pi / 4
    p.lathe((0.03 * math.cos(a), 0.005 + 0.03 * math.sin(a), 0), [(0.007, -0.46), (0.014, -0.46), (0.014, -0.05)], 8, "iron", axis="z")
for z in (-0.42, -0.28, -0.14):
    p.lathe((0, 0.005, 0), [(0.052, z), (0.056, z + 0.012), (0.052, z + 0.026)], 10, "trim_metal", axis="z")
p.lathe((0, -0.09, 0.05), [(0.01, -0.035), (0.075, -0.03), (0.075, 0.03), (0.01, 0.035)], 14, "iron", axis="z")
for i in range(3):
    p.tube([(-0.056, 0.03 - 0.022 * i, -0.04), (-0.056, 0.03 - 0.022 * i, 0.16)], 0.006, "glow")
    p.tube([(-0.046, 0.058, -0.03 + i * 0.07), (0.046, 0.058, -0.03 + i * 0.07)], 0.008, "glow")
p.loft([[(x, y, z) for x, y in [(-w, a), (w, a), (w, b), (-w, b)]] for z, w, a, b in [(0.2, 0.03, -0.03, 0.03), (0.3, 0.022, -0.08, 0.0), (0.44, 0.028, -0.13, 0.0)]], "grip")
p.finish(0.003)

p = Piece("launcher")
p.lathe((0, 0.01, 0), [(0.05, -0.5), (0.088, -0.52), (0.092, -0.47), (0.07, -0.42), (0.066, -0.1), (0.08, -0.08), (0.08, 0.1), (0.055, 0.2), (0.066, 0.28), (0.04, 0.28)], 10, "iron", axis="z")
for i in range(5):
    a = i / 5 * TAU + 0.3
    p.loft([[V((0, 0.01, z)) + V((math.cos(a + o) * r, math.sin(a + o) * r, 0)) for o, r in [(-0.12, 0.06), (0.12, 0.06), (0.06, h), (-0.06, h)]] for z, h in [(-0.52, 0.12), (-0.44, 0.1), (-0.36, 0.068)]], "trim_metal")
for z in (-0.34, -0.26, -0.18):
    p.lathe((0, 0.01, 0), [(0.066, z), (0.074, z + 0.008), (0.066, z + 0.03)], 10, "glow", axis="z")
p.box((-0.025, -0.15, 0.04), (0.025, -0.05, 0.1), "grip")
p.box((-0.022, -0.13, -0.22), (0.022, -0.05, -0.16), "grip")
p.box((-0.012, 0.085, -0.06), (0.012, 0.125, 0.06), "iron")
p.lathe((0, 0.13, 0), [(0.012, -0.05), (0.022, -0.05), (0.022, 0.05), (0.012, 0.05)], 10, "iron", axis="z")
p.finish(0.003)

p = Piece("rocket")
p.lathe((0, 0, 0), [(0.005, -0.26), (0.04, -0.18), (0.06, -0.08), (0.06, 0.14), (0.045, 0.2)], 10, "iron", axis="z")
p.lathe((0, 0, 0), [(0.045, 0.19), (0.03, 0.26)], 10, "glow", axis="z")
for i in range(4):
    a = i / 4 * TAU
    p.loft([[V((math.cos(a) * r - math.sin(a) * o, math.sin(a) * r + math.cos(a) * o, z)) for r, z in [(0.05, 0.02), (0.05, 0.2), (0.13, 0.24), (0.13, 0.16)]] for o in (-0.006, 0.006)], "trim_metal")
p.finish()

p = Piece("nail")
p.lathe((0, 0, 0), [(0.004, -0.3), (0.02, -0.2), (0.02, 0.26), (0.03, 0.28), (0.03, 0.3)], 6, "glow", axis="z")
p.finish()

# --- Pickups, about half a metre, centred ------------------------------------------------
p = Piece("pickup_health")
p.lathe((0, 0, 0), [(0.1, -0.24), (0.15, -0.2), (0.17, -0.05), (0.12, 0.08), (0.05, 0.14), (0.05, 0.2)], 10, "glow")
for y in (-0.24, -0.06, 0.13):
    r = {-0.24: 0.16, -0.06: 0.182, 0.13: 0.075}[y]
    p.lathe((0, 0, 0), [(r * 0.8, y - 0.012), (r, y), (r, y + 0.018), (r * 0.8, y + 0.03)], 10, "trim_metal")
p.lathe((0, 0, 0), [(0.05, 0.19), (0.07, 0.23), (0.01, 0.32)], 8, "iron")
p.finish()

p = Piece("pickup_armor")
rings = []
for y, rx, rz in [(-0.24, 0.17, 0.12), (-0.08, 0.2, 0.14), (0.1, 0.25, 0.16), (0.22, 0.2, 0.13), (0.27, 0.11, 0.1)]:
    rings.append([(rx * math.cos(i / 14 * TAU), y, rz * math.sin(i / 14 * TAU) * (1.2 if i in (10, 11) else 1)) for i in range(14)])
p.loft(rings, "iron")
for s in (-1, 1):
    p.lathe((s * 0.24, 0.17, 0), [(0.1, -0.06), (0.11, 0.0), (0.06, 0.07), (0.01, 0.09)], 9, "trim_metal")
p.tube([(0, 0.2, -0.2), (0, -0.2, -0.17)], 0.014, "glow")
p.tube([(-0.12, 0.1, -0.19), (0.12, 0.1, -0.19)], 0.014, "glow")
p.finish(0.006)

for name in ("shells", "nails", "rockets"):
    p = Piece("pickup_" + name)
    p.box((-0.26, -0.18, -0.17), (0.26, 0.06, 0.17), "wood")
    for x in (-0.2, 0.16):
        p.box((x, -0.19, -0.18), (x + 0.045, 0.07, 0.18), "iron")
    p.box((-0.12, -0.12, -0.185), (0.12, 0.0, -0.17), "trim_metal")
    if name == "shells":
        for i in range(5):
            for z in (-0.07, 0.07):
                p.lathe((-0.18 + i * 0.09, 0, z), [(0.034, 0.02), (0.034, 0.17), (0.02, 0.19)], 8, "glow")
    elif name == "nails":
        for i in range(8):
            for z in (-0.08, 0, 0.08):
                p.lathe((-0.2 + i * 0.056, 0, z), [(0.012, 0.0), (0.012, 0.18), (0.0, 0.25)], 5, "glow")
    else:
        for x in (-0.12, 0.12):
            p.lathe((x, 0, 0), [(0.06, 0.0), (0.06, 0.2), (0.0, 0.36)], 8, "glow")
    p.finish(0.005)

print("triangles", {o.name: sum(len(f.vertices) - 2 for f in o.data.polygons) for o in bpy.data.objects})
bpy.ops.export_scene.gltf(filepath=OUT, export_format="GLB", export_yup=True, export_tangents=True,
                          export_animations=False, export_materials="EXPORT")

if "--" in sys.argv:
    # A contact sheet, to look at the pieces without starting the game.
    scene = bpy.context.scene
    show = [o for o in bpy.data.objects if not o.name.startswith("tower")]
    for i, o in enumerate(show):
        size = max(o.dimensions)
        mid = sum((V(c) for c in o.bound_box), V()) / 8
        o.scale = [1.7 / size] * 3
        o.location = V(((i % 8) * 2.0, 0, -(i // 8) * 2.0)) - mid * (1.7 / size)
        if o.name.startswith(("figure", "statue", "shotgun", "nailgun", "launcher", "rocket", "pickup")):
            o.rotation_euler.z = math.radians(215)
            m = o.rotation_euler.to_matrix() @ (mid * (1.7 / size))
            o.location = V(((i % 8) * 2.0, 0, -(i // 8) * 2.0)) - m
        else:
            o.rotation_euler.z = math.radians(-30)
            m = o.rotation_euler.to_matrix() @ (mid * (1.7 / size))
            o.location = V(((i % 8) * 2.0, 0, -(i // 8) * 2.0)) - m
    rows = (len(show) + 7) // 8
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
    scene.collection.objects.link(cam)
    cam.data.type, cam.data.ortho_scale = "ORTHO", max(16, rows * 2)
    cam.location, cam.rotation_euler = (7, -30, -(rows - 1)), (math.radians(90), 0, 0)
    scene.camera = cam
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.show_cavity = True
    scene.display.shading.color_type = "RANDOM"
    scene.render.resolution_x, scene.render.resolution_y = 1800, int(1800 * rows * 2 / 16)
    scene.render.filepath = sys.argv[sys.argv.index("--") + 1]
    bpy.ops.render.render(write_still=True)
