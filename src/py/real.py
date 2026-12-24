# What Real can do beyond Blender. The steps are the same as in the build tool and run after the script.
import _real, bpy, bmesh, math
from mathutils import Vector, Matrix
from mathutils.bvhtree import BVHTree
_steps = []
def _plain(v):
    if hasattr(v, 'location') and hasattr(v, 'name'): return v.name
    if isinstance(v, (str, int, float, bool)) or v is None: return v
    if isinstance(v, dict): return {k: _plain(x) for k, x in v.items()}
    return [_plain(x) for x in v]
def step(op, **k): _steps.append({'op': op, **{a: _plain(b) for a, b in k.items()}})
def proportions(thing):
    """Real measurements in meters of a car, person, animal, chair or house."""
    return _real.call('proportions', str(thing))
# ---- Shaping tools. They only save typing: what they make is an ordinary Blender object that can be changed with bpy and bmesh.
_mats = {}
def _hex(c):
    if isinstance(c, str): c = c.lstrip('#'); c = [int(c[i:i + 2], 16) / 255 for i in (0, 2, 4)]; return tuple(x / 12.92 if x <= .04045 else ((x + .055) / 1.055) ** 2.4 for x in c)
    return tuple(c)[:3]
def mat(color=(.6, .6, .6), metallic=0.0, roughness=0.5, glow=0.0, alpha=1.0, name=None):
    """A material. color is a hex string or linear rgb. The same values give the same material."""
    if hasattr(color, 'node_tree'): return color
    if color is None: color = (.6, .6, .6)
    c = _hex(color); k = (c, metallic, roughness, glow, alpha, name); m = _mats.get(k)
    if m is None or m.name not in bpy.data.materials:
        m = bpy.data.materials.new(name or 'Material'); m.use_nodes = True; b = m.node_tree.nodes['Principled BSDF'].inputs; b['Base Color'].default_value = (*c, 1); b['Metallic'].default_value = metallic; b['Roughness'].default_value = roughness; b['Alpha'].default_value = alpha
        if glow: b['Emission Color'].default_value = (*c, 1); b['Emission Strength'].default_value = glow
        _mats[k] = m
    return m
def _new(name, bm, material=None, bevel=0.0, smooth=40):
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:]); me = bpy.data.meshes.new(name); bm.to_mesh(me); bm.free(); o = bpy.data.objects.new(name, me); bpy.context.collection.objects.link(o)
    for m in material if isinstance(material, (list, tuple)) and not (len(material) in (3, 4) and all(isinstance(x, (int, float)) for x in material)) else [material]: me.materials.append(mat(m))
    if smooth: me.shade_smooth(); me.set_sharp_from_angle(angle=math.radians(smooth))
    if bevel: b = o.modifiers.new('Bevel', 'BEVEL'); b.width = bevel; b.segments = 2; b.limit_method = 'ANGLE'; b.angle_limit = math.radians(30)
    return o
def follow(pairs, t):
    """The value at t on a smooth line through (key, value) pairs that never overshoots: widths, heights and radii along a body."""
    p = sorted(pairs)
    if t <= p[0][0]: return p[0][1]
    for i in range(len(p) - 1):
        (a, u), (b, v) = p[i], p[i + 1]
        if t <= b:
            h = b - a; d = (v - u) / h; e = (u - p[i - 1][1]) / (a - p[i - 1][0]) if i else d; g = (p[i + 2][1] - v) / (p[i + 2][0] - b) if i + 2 < len(p) else d
            m0 = d if not i else 0 if e * d <= 0 else 2 / (1 / d + 1 / e); m1 = d if i + 2 >= len(p) else 0 if g * d <= 0 else 2 / (1 / d + 1 / g); x = (t - a) / h
            return u * (1 + 2 * x) * (1 - x) ** 2 + h * m0 * x * (1 - x) ** 2 + v * x * x * (3 - 2 * x) + h * m1 * x * x * (x - 1)
    return p[-1][1]
def curve(points, steps=8, closed=False):
    """A smooth line through points, flat or in space."""
    p = [Vector(tuple(q) + (0,) * (3 - len(q))) for q in points]; k, o, two = len(p), [], len(points[0]) == 2
    g = lambda i: p[i % k] if closed else p[max(0, min(k - 1, i))]
    for i in range(k if closed else k - 1):
        a, b, c, d = g(i - 1), g(i), g(i + 1), g(i + 2)
        for j in range(steps): t = j / steps; o.append((b * 2 + (c - a) * t + (a * 2 - b * 5 + c * 4 - d) * t * t + (b * 3 - a - c * 3 + d) * t ** 3) * .5)
    if not closed: o.append(p[-1])
    return [(q.x, q.y) for q in o] if two else o
def rect(width, height, radius=0.0, at=(0, 0), steps=5):
    """Outline of a rectangle, with round corners if radius is given."""
    w, h = width / 2, height / 2; r = min(radius, w, h)
    if r <= 0: return [(at[0] + x * w, at[1] + y * h) for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    return [(at[0] + sx * (w - r) + r * math.cos(a), at[1] + sy * (h - r) + r * math.sin(a)) for sx, sy, s in ((-1, -1, 2), (1, -1, 3), (1, 1, 0), (-1, 1, 1)) for a in [(s + i / steps) * math.pi / 2 for i in range(steps + 1)]]
def circle(radius, at=(0, 0), steps=32, squash=1.0): return [(at[0] + radius * math.cos(2 * math.pi * i / steps), at[1] + radius * squash * math.sin(2 * math.pi * i / steps)) for i in range(steps)]
def _even(p, n, closed):
    p = [Vector(q) for q in p]; q = p + [p[0]] if closed else p; d = [0.0]
    for a, b in zip(q, q[1:]): d.append(d[-1] + (b - a).length)
    o, j = [], 0
    for i in range(n):
        t = d[-1] * i / (n if closed else n - 1)
        while j < len(d) - 2 and d[j + 1] < t: j += 1
        o.append(q[j].lerp(q[j + 1], (t - d[j]) / max(1e-9, d[j + 1] - d[j])))
    return o
def loft(name, sections, material=None, mirror=False, closed=False, caps=True, smooth=35, bevel=0.0):
    """A skin over cross sections, each a list of [x, y, z] in the same order. mirror: each section is only the +X half, from the bottom middle to the top middle, and is copied to -X. closed: the last section joins the first."""
    s = [[Vector(p) for p in q] for q in sections]; n = max(len(q) for q in s); s = [q if len(q) == n else _even(q, n, not mirror) for q in s]
    if mirror:
        a, b = all(abs(q[0].x) < 1e-5 for q in s), all(abs(q[-1].x) < 1e-5 for q in s)
        s = [q + [Vector((-p.x, p.y, p.z)) for p in (q[1:] if a else q)[::-1][1 if b else 0:]] for q in s]
    bm = bmesh.new(); g = [[bm.verts.new(p) for p in q] for q in s]; m = len(g[0])
    for a, b in list(zip(g, g[1:])) + ([(g[-1], g[0])] if closed else []):
        for i in range(m): bm.faces.new((a[i], a[(i + 1) % m], b[(i + 1) % m], b[i]))
    if caps and not closed: bm.faces.new(g[0]); bm.faces.new(g[-1][::-1])
    bmesh.ops.remove_doubles(bm, verts=bm.verts[:], dist=1e-6); return _new(name, bm, material, bevel, smooth)
def sheet(name, f, across=24, along=24, thickness=0.003, material=None, smooth=50):
    """Bent sheet metal, cloth or terrain: f(u, v) gives [x, y, z] for u and v from 0 to 1. Press ribs, creases and dents by adding to it."""
    bm = bmesh.new(); g = [[bm.verts.new(f(i / across, j / along)) for i in range(across + 1)] for j in range(along + 1)]
    for a, b in zip(g, g[1:]):
        for i in range(across): bm.faces.new((a[i], a[i + 1], b[i + 1], b[i]))
    o = _new(name, bm, material, 0, smooth)
    if thickness: m = o.modifiers.new('Sheet', 'SOLIDIFY'); m.thickness = thickness
    return o
def rib(t, start, end, edge=0.25):
    """0 outside start to end and 1 inside, with soft edges: multiply it by a depth to press a rib, step or dome into a sheet."""
    if not start < t < end: return 0.0
    x = min(1.0, min(t - start, end - t) / max(1e-6, (end - start) * edge)); return x * x * (3 - 2 * x)
def sweep(name, path, profile=0.02, material=None, closed=False, up=(0, 0, 1), sides=12, smooth=40, bevel=0.0):
    """Carries a shape along a path. profile: a radius, a function of 0 to 1 giving the radius for tapering, or an outline of [right, up] points for rails, trims, gutters and frames."""
    p = [Vector(q) for q in path]; n = len(p); up = Vector(up); bm = bmesh.new(); rows = []; ref = None; flat = isinstance(profile, (list, tuple))
    for i, c in enumerate(p):
        a, b = p[i - 1] if closed or i else p[0], p[(i + 1) % n] if closed or i < n - 1 else p[-1]; t = (b - a).normalized()
        if flat or ref is None: r = t.cross(up if abs(t.dot(up)) < .98 else Vector((0, 1, 0)))
        else: r = ref - t * ref.dot(t)
        r = r.normalized(); ref = r; w = r.cross(t); k = 1.0
        if flat and 0 < i < n - 1 or flat and closed: d = (c - a).normalized().dot(t); k = 1 / max(.4, d)
        if flat: rows.append([bm.verts.new(c + r * x * k + w * y) for x, y in profile])
        else: q = profile(i / max(1, n - 1)) if callable(profile) else profile; rows.append([bm.verts.new(c + (r * math.cos(2 * math.pi * j / sides) + w * math.sin(2 * math.pi * j / sides)) * q) for j in range(sides)])
    m = len(rows[0])
    for a, b in list(zip(rows, rows[1:])) + ([(rows[-1], rows[0])] if closed else []):
        for j in range(m): bm.faces.new((a[j], a[(j + 1) % m], b[(j + 1) % m], b[j]))
    if not closed: bm.faces.new(rows[0]); bm.faces.new(rows[-1][::-1])
    return _new(name, bm, material, bevel, smooth)
def body(name, lines, material=None, along=8, across=6, creases=(), shape=None, thickness=0.02, smooth=30):
    """One smooth, seamless skin for a car, boat, helmet or machine, drawn with guide lines the way designers do it. lines: from the lowest to the top middle. Each runs from the middle of the front (x = 0) around the +X side to the middle of the back (x = 0), with the same number of points, so point 4 of every line belongs to the same place along the body. The last line runs over the top at x = 0. The other side is mirrored. creases: numbers of lines that stay sharp edges. shape: a function that gets [x, y, z] and gives it back changed, for bulges such as fenders. It is a hollow shell, open underneath."""
    L = [[[float(c) for c in q] for q in l] for l in lines]; w = len(L[0])
    for i, l in enumerate(L):
        if len(l) != w: raise ValueError('line %d has %d points, the first has %d' % (i, len(l), w))
    C = _real.call('skin', {'lines': L, 'along': along, 'across': across, 'creases': list(creases)}); m, n = len(C), len(C[0])
    for j in range(m):
        c = C[j]
        for i in range(n):
            mid = j in (0, m - 1) or i == n - 1
            if shape: c[i] = [float(v) for v in shape(c[i])]
            if mid: c[i][0] = 0.0
    me = bpy.data.meshes.new(name); me._keep(_real.call('shell', {'grid': C, 'thickness': thickness})); o = bpy.data.objects.new(name, me); me.materials.append(mat(material)); me._angle = float(smooth); bpy.context.collection.objects.link(o); return o
def _inset(outline, d):
    n = len(outline); a = sum(outline[i][0] * outline[(i + 1) % n][1] - outline[(i + 1) % n][0] * outline[i][1] for i in range(n)); k = d if a > 0 else -d; o = []
    for i in range(n):
        p, q, r = outline[i - 1], outline[i], outline[(i + 1) % n]; u, v = (q[0] - p[0], q[1] - p[1]), (r[0] - q[0], r[1] - q[1]); lu, lv = math.hypot(*u) or 1e-9, math.hypot(*v) or 1e-9; x, y = -u[1] / lu - v[1] / lv, u[0] / lu + v[0] / lv; l = max(.6, x * x + y * y); o.append((q[0] + x * 2 * k / l, q[1] + y * 2 * k / l))
    return o
_AX = {'X': Matrix.Rotation(math.pi / 2, 4, 'Y'), 'Y': Matrix.Rotation(-math.pi / 2, 4, 'X'), 'Z': Matrix()}
def lathe(name, profile, material=None, at=(0, 0, 0), axis='Z', steps=48, smooth=35):
    """Turns [radius, height] pairs around an axis: wheels, rims, bottles, columns, lamps, knobs, bolts. Start and end at radius 0 to close it."""
    bm = bmesh.new(); g = []
    for r, h in profile: g.append([bm.verts.new((r * math.cos(2 * math.pi * i / steps), r * math.sin(2 * math.pi * i / steps), h)) for i in range(steps)] if r > 1e-6 else [bm.verts.new((0, 0, h))])
    ring = profile[0] == profile[-1]
    for a, b in zip(g, g[1:]):
        for i in range(steps):
            j = (i + 1) % steps; f = [a[i], a[j], b[j], b[i]] if len(a) > 1 < len(b) else [a[0], b[j], b[i]] if len(b) > 1 else [a[i], a[j], b[0]] if len(a) > 1 else None
            if f: bm.faces.new(f)
    if ring: bmesh.ops.remove_doubles(bm, verts=bm.verts[:], dist=1e-6)
    else: [bm.faces.new(q) for q in (g[0], g[-1]) if len(q) > 1]
    o = _new(name, bm, material, 0, smooth); o.matrix_world = Matrix.Translation(at) @ _AX[axis[-1].upper()]; return o
def _put(axis): return {'X': lambda u, v, d: (d, u, v), 'Y': lambda u, v, d: (u, d, v), 'Z': lambda u, v, d: (u, v, d)}[axis[-1].upper()]
def plate(name, outline, thickness, axis='Z', at=(0, 0, 0), material=None, bevel=0.004, holes=()):
    """A drawn outline with a thickness, from at along the axis. Outlines are [x, y] for Z, [x, z] for Y and [y, z] for X. holes: more outlines, cut out."""
    f = _put(axis); bm = bmesh.new(); a = [bm.verts.new(f(u, v, 0)) for u, v in outline]; b = [bm.verts.new(f(u, v, thickness)) for u, v in outline]; n = len(a); bm.faces.new(a); bm.faces.new(b[::-1])
    for i in range(n): bm.faces.new((a[i], b[i], b[(i + 1) % n], a[(i + 1) % n]))
    o = _new(name, bm, material, 0, 35); o.location = at
    for h in holes: cut(o, h, axis, (at['XYZ'.index(axis[-1].upper())] - abs(thickness), at['XYZ'.index(axis[-1].upper())] + abs(thickness) * 2), at)
    if bevel: k = o.modifiers.new('Bevel', 'BEVEL'); k.width = bevel; k.segments = 2; k.limit_method = 'ANGLE'
    return o
def cut(object, shape, axis='Z', span=None, at=(0, 0, 0), material=None, how='DIFFERENCE'):
    """Cuts a hole with an outline (span: from and to along the axis, through everything if left out) or with another object, which is used up. material: what the cut walls are made of."""
    if isinstance(shape, (list, tuple)):
        i = 'XYZ'.index(axis[-1].upper()); lo, hi = span or (-1000, 1000); f = _put(axis); at = [0 if j == i else at[j] for j in range(3)]; bm = bmesh.new(); a = [bm.verts.new(f(u, v, lo)) for u, v in shape]; b = [bm.verts.new(f(u, v, hi)) for u, v in shape]; n = len(a); bm.faces.new(a); bm.faces.new(b[::-1])
        for j in range(n): bm.faces.new((a[j], b[j], b[(j + 1) % n], a[(j + 1) % n]))
        c = _new('Cutter', bm, None, 0, 0); c.location = at
    else: c = shape
    if material is not None or not isinstance(shape, (list, tuple)): use = [mat(material)] if material is not None else list(c.data.materials)
    else: use = [object.data.materials[0]] if len(object.data.materials) else []
    if use: c.data.materials.clear(); [c.data.materials.append(m) for m in object.data.materials if m not in use]; k = len(c.data.materials); [c.data.materials.append(m) for m in use]
    if use and (material is not None or isinstance(shape, (list, tuple))):
        for f in c.data.polygons: f.material_index = k
        if use[0] not in list(object.data.materials): object.data.materials.append(use[0])
    ms = list(object.data.materials); ix = [ms.index(m) if m in ms else 0 for m in c.data.materials] or [0]; bpy.context.view_layer.update()
    b = c._evaluated_bm(); b.transform(object.matrix_world.inverted_safe() @ c.matrix_world)
    for f in b.faces: f.material_index = ix[min(f.material_index, len(ix) - 1)]
    object.data._cuts.append({'how': {'DIFFERENCE': 'Difference', 'UNION': 'Union', 'INTERSECT': 'Intersect'}[how], 'mesh': b._flat()}); bpy.data.objects.remove(c, do_unlink=True); return object
def box(name, size, at=(0, 0, 0), material=None, bevel=0.005, turn=(0, 0, 0)):
    """A block, for the few things that really are one."""
    bm = bmesh.new(); bmesh.ops.create_cube(bm, size=1, matrix=Matrix.Diagonal((*size, 1))); o = _new(name, bm, material, bevel, 35); o.location = at; o.rotation_euler = [math.radians(a) for a in turn]; return o
def blob(name, size, at=(0, 0, 0), material=None, power=3.0, steps=32):
    """A soft body: 2 is an egg, 3 to 5 a cushion, 8 nearly a block. Cushions, mirrors, helmets, pebbles."""
    bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=steps, v_segments=steps // 2, radius=1)
    for v in bm.verts: k = sum(abs(c) ** power for c in v.co) ** (-1 / power); v.co = Vector([v.co[i] * k * size[i] / 2 for i in range(3)])
    o = _new(name, bm, material, 0, 60); o.location = at; return o
def _all(o):
    if hasattr(o, 'location'): return [o]
    return [y for x in o if x is not None for y in _all(x)]
def mirror(*objects, axis='X', at=0.0):
    """Copies of objects on the other side of the middle, with L in names turned into R."""
    bpy.context.view_layer.update(); i = 'XYZ'.index(axis[-1].upper()); v = [1, 1, 1]; v[i] = -1; t = [0, 0, 0]; t[i] = 2 * at; M = Matrix.Translation(t) @ Matrix.Diagonal((*v, 1)); out = []
    for o in _all(objects): n = o.copy(); n.data = o.data.copy(); n.name = o.name[:-1] + {'L': 'R', 'R': 'L'}[o.name[-1]] if o.name[-2:] in (' L', ' R') else o.name; bpy.context.collection.objects.link(n); n.matrix_world = M @ o.matrix_world; out.append(n)
    return out
def around(object, count, center=(0, 0, 0), axis='Z', angle=360.0):
    """Copies turned around a center, the object itself included: spokes, bolts, petals, columns."""
    bpy.context.view_layer.update(); c = Vector(center); out = [object]; w = object.matrix_world.copy(); d = angle / count if abs(angle) >= 359.9 else angle / max(1, count - 1)
    for i in range(1, count): n = object.copy(); bpy.context.collection.objects.link(n); n.matrix_world = Matrix.Translation(c) @ Matrix.Rotation(math.radians(d * i), 4, axis) @ Matrix.Translation(-c) @ w; out.append(n)
    return out
def join(name, *objects):
    """Many small parts as one object. Keeps big scenes fast."""
    l = _all(objects); bpy.ops.object.select_all(action='DESELECT')
    for o in l:
        bpy.context.view_layer.objects.active = o
        for m in list(o.modifiers): bpy.ops.object.modifier_apply(modifier=m.name)
    for o in l: o.select_set(True)
    bpy.context.view_layer.objects.active = l[0]; bpy.ops.object.join(); l[0].name = name; return l[0]
def _clip(p, k, v, up):
    o = []
    for i in range(len(p)):
        a, b = p[i], p[(i + 1) % len(p)]; x, y = (a[k] - v) * up, (b[k] - v) * up
        if x >= 0: o.append(a)
        if (x > 0) != (y > 0) and x != 0 and y != 0: t = x / (x - y); q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]; q[k] = v; o.append(tuple(q))
    return o
def _cells(outline, nu, nv):
    # The outline cut into small cells, so it can follow a curve.
    us, vs = [p[0] for p in outline], [p[1] for p in outline]; u0, u1, v0, v1 = min(us), max(us), min(vs), max(vs); out = []
    for i in range(nu):
        s = _clip(outline, 0, u0 + (u1 - u0) * i / nu, 1) if i else outline; s = _clip(s, 0, u0 + (u1 - u0) * (i + 1) / nu, -1) if i < nu - 1 else s
        for j in range(nv):
            c = _clip(s, 1, v0 + (v1 - v0) * j / nv, 1) if j else s; c = _clip(c, 1, v0 + (v1 - v0) * (j + 1) / nv, -1) if j < nv - 1 else c
            if len(c) > 2: out.append(c)
    return out
def _fine(pts, step, closed):
    o = []
    for i in range(len(pts) if closed else len(pts) - 1):
        a, b = pts[i], pts[(i + 1) % len(pts)]; n = max(1, int(math.ceil(math.hypot(b[0] - a[0], b[1] - a[1]) / step - 1e-6))); o += [(a[0] + (b[0] - a[0]) * j / n, a[1] + (b[1] - a[1]) * j / n) for j in range(n)]
    return o if closed else o + [tuple(pts[-1])]

class Surface:
    def __init__(self, *objects):
        bpy.context.view_layer.update(); l = [{'mesh': o.data._raw() if o.type == 'MESH' and not o.modifiers else o._evaluated_bm()._flat(), 'to': [list(r) for r in o.matrix_world]} for o in objects]
        self.id, a, b = _real.call('surface', {'of': l}); self.lo, self.hi = Vector(a), Vector(b)
    def cast(self, o, d): return self.shoot([[list(o), list(d)]])[0]
    def shoot(self, rays): return [(Vector(h[0]), Vector(h[1])) if h else None for h in _real.call('shoot', {'on': self.id, 'rays': rays})]
    def hits(self, pts, side='-Y', around=None):
        """[(point, normal)] on the surface for flat points. Where there is nothing, the closest hit is carried on."""
        far = (self.hi - self.lo).length + 1; mid = (self.lo + self.hi) / 2; rays = []
        if around is None:
            d = Vector({'X': (1, 0, 0), 'Y': (0, 1, 0), 'Z': (0, 0, 1)}[side[-1]]) * (-1 if side[0] == '-' else 1) if isinstance(side, str) else Vector(side).normalized()
            if abs(d.z) > 0.99: u, w = Vector((1, 0, 0)), Vector((0, 1, 0))
            else:
                u = Vector((d.y, -d.x, 0)).normalized(); u = -u if (u.x if abs(u.x) > abs(u.y) else u.y) < 0 else u; w = d.cross(u); w = -w if w.z < 0 else w
            b = d * (mid.dot(d) + far); rays = [[list(b + u * p[0] + w * p[1]), list(-d)] for p in pts]
        else:
            for p in pts: a = math.radians(p[0]); d = Vector((math.sin(a), -math.cos(a), 0)); rays.append([[around[0] + d.x * far, around[1] + d.y * far, p[1]], list(-d)])
        r = self.shoot(rays)
        ok = [i for i, h in enumerate(r) if h]
        if not ok: raise ValueError('none of these points lie over the shape when seen from %s' % (side if around is None else 'around %s' % (tuple(around),)))
        for i, h in enumerate(r):
            if not h:
                j = min(ok, key=lambda j: (pts[j][0] - pts[i][0]) ** 2 + (pts[j][1] - pts[i][1]) ** 2); q, n = r[j]; e, s = Vector(rays[i][0]), Vector(rays[i][1]).normalized(); r[i] = (e + s * (q - e).dot(s), n)
        return r
    def at(self, u, v, side='-Y', lift=0.0, around=None): p, n = self.hits([(u, v)], side, around)[0]; return p + n * lift
    def split(self, body, outline, side, name='Panel', gap=0.004, depth=0.018, material=None, sink=0.0, bevel=0.0):
        """Cuts a door, hood, lid or window out of a body and puts it back as its own part that follows the same curves, with a real gap around it. Make self with on(body) before the first split and use it for all. sink sets it deeper, as glass is. Gives the part."""
        side = side if side[0] in '+-' else '+' + side; k = 'XYZ'.index(side[-1]); us, vs = [p[0] for p in outline], [p[1] for p in outline]
        near = [(u, v) for u in [min(us) + (max(us) - min(us)) * i / 6 for i in range(7)] for v in [min(vs) + (max(vs) - min(vs)) * i / 6 for i in range(7)] if _within(outline, u, v)] + [tuple(p) for p in outline]
        q = [p[k] for p, _ in self.hits(near, side)]; e = 0.06; cut(body, outline, side, (min(q) - e, max(q) + 0.3) if side[0] == '+' else (min(q) - 0.3, max(q) + e))
        w, h = max(us) - min(us), max(vs) - min(vs); return self.panel(_inset(outline, gap), side, -sink, depth + sink, material if material is not None else body.data.materials[0], name, bevel, cells=(max(1, min(48, int(w / .028) + 1)), max(1, min(48, int(h / .028) + 1))))
    def panel(self, outline, side='-Y', lift=0.004, sink=0.01, material=None, name='Panel', bevel=0.0, around=None, holes=(), cells=None):
        """A plate with any outline that follows the surface: badges, lamps, plates, pads, hatches, windows. lift: how far it stands out, sink: how far it goes in."""
        s = self; outline = [tuple(p) for p in outline]; k = 57.3 / 0.9 if around else 1; w = (max(p[0] for p in outline) - min(p[0] for p in outline)) / k; h = max(p[1] for p in outline) - min(p[1] for p in outline)
        c = 0.05 if min(w, h) > 0.05 else 0.06; nu, nv = cells or (max(1, min(40, int(math.ceil(w / c)))), max(1, min(40, int(math.ceil(h / c)))))
        ids, pts, fs = {}, [], []
        for q in _cells(outline, nu, nv):
            f = []
            for p in q:
                key = (round(p[0], 5), round(p[1], 5))
                if key not in ids: ids[key] = len(pts); pts.append(key)
                if ids[key] not in f: f.append(ids[key])
            if len(f) > 2: fs.append(f)
        hit = s.hits(pts, side, around); bm = bmesh.new(); A = [bm.verts.new(p + n * lift) for p, n in hit]; B = [bm.verts.new(p - n * sink) for p, n in hit]; n = {}
        for f in fs:
            for i in range(len(f)): n[(f[i], f[(i + 1) % len(f)])] = 1
            bm.faces.new([A[i] for i in f]); bm.faces.new([B[i] for i in f[::-1]])
        for a, b in n:
            if (b, a) not in n: bm.faces.new((A[a], B[a], B[b], A[b]))
        return _new(name, bm, material, bevel)
    def seam(self, points, side='-Y', width=0.005, material=None, name='Seam', closed=False, around=None, lift=0.0008, step=0.04):
        """A thin gap line along the surface: doors, hoods, hatches, plates of armor, planks."""
        s = self; p = _fine([tuple(q) for q in points], step * (57 if around else 1), closed); h = s.hits(p, side, around); bm = bmesh.new(); L, R = [], []; n = len(h)
        for i, (q, m) in enumerate(h):
            a, b = h[(i - 1) % n if closed else max(0, i - 1)][0], h[(i + 1) % n if closed else min(n - 1, i + 1)][0]; t = (b - a).cross(m).normalized() * width / 2; L.append(bm.verts.new(q + m * lift + t)); R.append(bm.verts.new(q + m * lift - t))
        for i in range(n if closed else n - 1): j = (i + 1) % n; bm.faces.new((L[i], L[j], R[j], R[i]))
        # One-sided strips have to face outwards.
        f = bm.faces[:][0] if n > 1 else None; o = None
        bm.normal_update()
        if f and f.normal.dot(h[0][1]) < 0: bmesh.ops.reverse_faces(bm, faces=bm.faces[:])
        me = bpy.data.meshes.new(name); bm.to_mesh(me); bm.free(); o = bpy.data.objects.new(name, me); bpy.context.collection.objects.link(o)
        me.materials.append(mat(material))
        return o
    def trim(self, points, side='-Y', radius=0.005, material=None, name='Trim', closed=False, around=None, lift=None, flat=1.0, step=0.04):
        """A round strip along the surface: chrome lines, frames, piping, cables, rails. flat below 1 presses it flatter."""
        s = self; h = s.hits(_fine([tuple(q) for q in points], step * (57 if around else 1), closed), side, around); lift = radius * 0.3 * flat if lift is None else lift; bm = bmesh.new(); rows = []; n = len(h)
        for i, (q, m) in enumerate(h):
            a, b = h[(i - 1) % n if closed else max(0, i - 1)][0], h[(i + 1) % n if closed else min(n - 1, i + 1)][0]; t = (b - a).cross(m).normalized() * radius; rows.append([bm.verts.new(q + m * (lift + radius * flat * math.sin(x)) + t * math.cos(x)) for x in [math.pi / 4 * k for k in range(8)]])
        for i in range(n if closed else n - 1):
            a, b = rows[i], rows[(i + 1) % n]
            for k in range(8): j = (k + 1) % 8; bm.faces.new((a[k], a[j], b[j], b[k]))
        if not closed: bm.faces.new(rows[0]); bm.faces.new(rows[-1][::-1])
        return _new(name, bm, material, 0, 60)
    def bolts(self, points, side='-Y', size=0.012, material=None, kind='hex', name='Bolts', around=None):
        """Bolt heads, rivets ('round') or screws ('screw') at points, each standing straight up from the surface."""
        s = self; bm = bmesh.new()
        for p, n in s.hits([tuple(q) for q in points], side, around):
            M = Matrix.Translation(p) @ n.to_track_quat('Z', 'Y').to_matrix().to_4x4()
            if kind == 'round': bmesh.ops.create_uvsphere(bm, u_segments=12, v_segments=6, radius=size / 2, matrix=M @ Matrix.Diagonal((1, 1, .6, 1)))
            else:
                bmesh.ops.create_cone(bm, cap_ends=True, segments=20, radius1=size * .62, radius2=size * .6, depth=size * .16, matrix=M @ Matrix.Translation((0, 0, size * .08))); bmesh.ops.create_cone(bm, cap_ends=True, segments=6 if kind == 'hex' else 16, radius1=size * .5, radius2=size * .42, depth=size * .4, matrix=M @ Matrix.Translation((0, 0, size * .34)))
        return _new(name, bm, material, 0, 25)
    def letters(self, text, at, side='-Y', size=0.06, material=None, lift=0.003, name='Letters', around=None):
        """Raised letters on a surface, such as a plate, a badge or a sign."""
        s = self; (p, n), (q, _) = s.hits([at, (at[0] + (1 if around else .01), at[1])], side, around); x = (q - p).normalized(); up = n.cross(x)
        if up.z < 0: x, up = -x, -up
        c = bpy.data.curves.new(name, 'FONT'); c.body = text; c.size = size; c.extrude = lift; c.align_x = 'CENTER'; c.align_y = 'CENTER'; o = bpy.data.objects.new(name, c); bpy.context.collection.objects.link(o)
        c.materials.append(mat(material))
        M = Matrix((x, up, x.cross(up))).transposed().to_4x4(); M.translation = p + n * lift * .5; o.matrix_world = M; return o
def _within(o, u, v):
    c = False
    for i in range(len(o)):
        a, b = o[i], o[i - 1]
        if (a[1] > v) != (b[1] > v) and u < (b[0] - a[0]) * (v - a[1]) / (b[1] - a[1]) + a[0]: c = not c
    return c
def on(*objects):
    """The surface of finished objects, to lay details onto: on(body).panel(...), .seam, .trim, .bolts, .letters, .at. Points are flat as seen from side: [x, z] from -Y or +Y, [y, z] from -X or +X, [x, y] from +Z or -Z. With around=(x, y) they are [degrees, z] around an upright axis. Make it once per body and use it for every detail."""
    return Surface(*_all(objects))
def __getattr__(n):
    if n.startswith('__'): raise AttributeError(n)
    def f(object=None, **k): step(n, **({'object': object} if object is not None else {}), **k)
    return f
