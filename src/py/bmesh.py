import sys, _real
from mathutils import Vector, Matrix
from math import pi, sin, cos, radians, degrees

class _Lay:
    # A named layer of values for vertices, edges, faces or corners.
    def __init__(self, name, kind): self.name, self.kind = name, kind
class _Kinds(dict):
    def __init__(self, kind): self.kind = kind
    def new(self, name=''): name = name or self.kind; self[name] = l = _Lay(name, self.kind); return l
    def verify(self): return next(iter(self.values()), None) or self.new({'uv': 'UVMap', 'crease': 'crease_edge', 'bevel_weight': 'bevel_weight_edge'}.get(self.kind, self.kind))
    def remove(self, l): self.pop(l.name, None)
    def get(self, n, d=None): return dict.get(self, n, d)
    @property
    def active(self): return next(iter(self.values()), None)
    def __getitem__(self, k): return list(self.values())[k] if isinstance(k, int) else dict.__getitem__(self, k)
class _Layers:
    def __init__(self): self._k = {}
    def __getattr__(self, n):
        if n.startswith('__'): raise AttributeError(n)
        k = self.__dict__['_k']
        if n not in k: k[n] = _Kinds(n)
        return k[n]

class _Elem:
    __slots__ = ('index', '_sel', 'hide', 'tag', 'is_valid', '_lay', '_bm')
    def _init(self, bm): self.index = -1; self._sel = self.hide = self.tag = False; self.is_valid = True; self._lay = None; self._bm = bm
    def __getitem__(self, l):
        v = self._lay.get(l.name) if self._lay else None
        if v is None:
            v = {'float': 0.0, 'int': 0, 'bool': False, 'string': b'', 'crease': 0.0, 'bevel_weight': 0.0, 'deform': None, 'float_vector': Vector((0, 0, 0)), 'color': (1, 1, 1, 1), 'float_color': (1, 1, 1, 1)}.get(l.kind)
            if l.kind == 'deform': v = {}; self[l] = v
        return v
    def __setitem__(self, l, v):
        if self._lay is None: self._lay = {}
        self._lay[l.name] = v
    def copy_from(self, o): self._lay = dict(o._lay) if o._lay else None
class BMVert(_Elem):
    __slots__ = ('_co', '_e')
    def __init__(self, bm, co): self._init(bm); self._co = Vector(co); self._e = {}
    @property
    def co(self): return self._co
    @co.setter
    def co(self, v): self._co._d[:] = [float(x) for x in v]
    @property
    def link_edges(self): return list(self._e.values())
    @property
    def link_faces(self):
        r = {}
        for e in self._e.values():
            for f in e._f: r[f] = 1
        return list(r)
    @property
    def link_loops(self): return [l for f in self.link_faces for l in f.loops if l.vert is self]
    @property
    def normal(self):
        n = Vector((0, 0, 0))
        for f in self.link_faces: n += f.normal * f.calc_area()
        return n.normalized() if n.length > 1e-12 else self._co.normalized()
    @property
    def select(self): return self._sel
    @select.setter
    def select(self, v): self._sel = bool(v)
    def select_set(self, v): self._sel = bool(v)
    @property
    def is_boundary(self): return any(e.is_boundary for e in self._e.values())
    @property
    def is_manifold(self): return bool(self._e) and all(e.is_manifold for e in self._e.values())
    @property
    def is_wire(self): return bool(self._e) and all(not e._f for e in self._e.values())
    def normal_update(self): pass
    def calc_edge_angle(self, fallback=None): a, b = [e.other_vert(self)._co - self._co for e in self.link_edges[:2]]; return pi - a.angle(b)
    def calc_shell_factor(self): return 1.0
    # As Blender's Mesh.vertices offers them.
    undeformed_co = co
    groups = ()
    def __repr__(self): return '<BMVert %d %r>' % (self.index, self._co)
class BMEdge(_Elem):
    __slots__ = ('verts', '_f', 'seam', '_smooth')
    def __init__(self, bm, a, b): self._init(bm); self.verts = (a, b); self._f = {}; self.seam = False; self._smooth = True
    smooth = property(lambda s: s._smooth, lambda s, v: setattr(s, '_smooth', bool(v)))
    use_edge_sharp = property(lambda s: not s._smooth, lambda s, v: setattr(s, '_smooth', not v))
    @property
    def link_faces(self): return list(self._f)
    @property
    def link_loops(self): return [l for f in self._f for l in f.loops if l.edge is self]
    @property
    def select(self): return self._sel
    @select.setter
    def select(self, v): self.select_set(v)
    def select_set(self, v):
        self._sel = bool(v)
        for x in self.verts: x._sel = bool(v)
    def other_vert(self, v): a, b = self.verts; return b if v is a else a if v is b else None
    def calc_length(self): return (self.verts[0]._co - self.verts[1]._co).length
    is_boundary = property(lambda s: len(s._f) == 1); is_manifold = property(lambda s: len(s._f) == 2); is_wire = property(lambda s: not s._f); is_contiguous = is_manifold
    def calc_face_angle(self, fallback=None):
        if len(self._f) != 2:
            if fallback is not None: return fallback
            raise ValueError('BMEdge.calc_face_angle(): edge does not use 2 faces')
        a, b = self._f; return a.normal.angle(b.normal, 0.0)
    def calc_face_angle_signed(self, fallback=None):
        a = self.calc_face_angle(fallback)
        return a if self.is_convex else -a
    @property
    def is_convex(self):
        if len(self._f) != 2: return False
        a, b = self._f; return (b.calc_center_median() - a.calc_center_median()).dot(a.normal) < 0
    def normal_update(self): pass
    # As Blender's Mesh.edges offers them.
    vertices = property(lambda s: (s.verts[0].index, s.verts[1].index)); key = property(lambda s: tuple(sorted(s.vertices)))
    crease = property(lambda s: (s._lay or {}).get('crease_edge', 0.0), lambda s, v: s.__setitem__(CREASE, float(v))); bevel_weight = property(lambda s: (s._lay or {}).get('bevel_weight_edge', 0.0), lambda s, v: s.__setitem__(WEIGHT, float(v)))
    use_seam = property(lambda s: s.seam, lambda s, v: setattr(s, 'seam', v)); is_loose = is_wire
CREASE = _Lay('crease_edge', 'float'); WEIGHT = _Lay('bevel_weight_edge', 'float')
class _UV:
    __slots__ = ('uv', 'select', 'pin_uv')
    def __init__(self, uv): self.uv = Vector(uv); self.select = self.pin_uv = False
class BMLoop:
    __slots__ = ('face', 'vert', '_uv', '_lay', 'tag', 'index', 'is_valid')
    def __init__(self, f, v): self.face, self.vert, self._uv, self._lay, self.tag, self.index, self.is_valid = f, v, None, None, False, 0, True
    def _at(self): return self.face._loops.index(self)
    @property
    def link_loop_next(self): l = self.face._loops; return l[(self._at() + 1) % len(l)]
    @property
    def link_loop_prev(self): return self.face._loops[self._at() - 1]
    @property
    def edge(self): return self.vert._e[self.link_loop_next.vert]
    @property
    def link_loops(self): return [l for l in self.edge.link_loops if l is not self]
    @property
    def link_loop_radial_next(self): l = self.link_loops; return l[0] if l else self
    def calc_angle(self): c = self.vert._co; return (self.link_loop_next.vert._co - c).angle(self.link_loop_prev.vert._co - c, 0.0)
    def calc_normal(self): return self.face.normal
    @property
    def is_convex(self): c = self.vert._co; return (c - self.link_loop_prev.vert._co).cross(self.link_loop_next.vert._co - c).dot(self.face.normal) > 0
    def __getitem__(self, l):
        if l.kind == 'uv':
            if self._uv is None: self._uv = _UV((0, 0))
            return self._uv
        return (self._lay or {}).get(l.name, (1.0, 1.0, 1.0, 1.0))
    def __setitem__(self, l, v):
        if self._lay is None: self._lay = {}
        self._lay[l.name] = v
    vertex_index = property(lambda s: s.vert.index); normal = property(lambda s: s.face.normal)
class BMFace(_Elem):
    __slots__ = ('_v', '_loops', 'material_index', '_smooth', '_nor')
    def __init__(self, bm, v): self._init(bm); self._v = v; self._loops = [BMLoop(self, x) for x in v]; self.material_index = 0; self._smooth = False
    verts = property(lambda s: list(s._v)); loops = property(lambda s: list(s._loops))
    smooth = property(lambda s: s._smooth, lambda s, v: setattr(s, '_smooth', bool(v))); use_smooth = smooth
    @property
    def edges(self): v = self._v; return [v[i]._e[v[(i + 1) % len(v)]] for i in range(len(v))]
    @property
    def select(self): return self._sel
    @select.setter
    def select(self, v): self.select_set(v)
    def select_set(self, v):
        self._sel = bool(v)
        for e in self.edges: e.select_set(v)
    def _raw(self):
        x = y = z = 0.0; p = self._v[0]._co._d; q = [v._co._d for v in self._v]; b = q[-1]; bx, by, bz = b[0] - p[0], b[1] - p[1], b[2] - p[2]
        for c in q:
            cx, cy, cz = c[0] - p[0], c[1] - p[1], c[2] - p[2]
            x += by * cz - bz * cy; y += bz * cx - bx * cz; z += bx * cy - by * cx
            bx, by, bz = cx, cy, cz
        return Vector((x, y, z))
    @property
    def normal(self): return self._raw().normalized()
    def calc_area(self): return self._raw().length / 2
    area = property(calc_area)
    def calc_perimeter(self): return sum(e.calc_length() for e in self.edges)
    def calc_center_median(self):
        n = len(self._v); return Vector([sum([v._co._d[k] for v in self._v]) / n for k in range(3)])
    center = property(calc_center_median)
    def calc_center_bounds(self): return Vector([(min(v._co._d[k] for v in self._v) + max(v._co._d[k] for v in self._v)) / 2 for k in range(3)])
    def calc_center_median_weighted(self):
        w = [(a.calc_length() + b.calc_length(), v._co) for v, a, b in zip(self._v, self.edges, self.edges[-1:] + self.edges[:-1])]; s = sum(x[0] for x in w) or 1.0
        r = Vector((0, 0, 0))
        for k, c in w: r += c * (k / s)
        return r
    def calc_tangent_edge(self): e = max(self.edges, key=lambda e: e.calc_length()); return (e.verts[1]._co - e.verts[0]._co).normalized()
    def calc_tangent_edge_pair(self): return self.calc_tangent_edge()
    def normal_update(self): pass
    def normal_flip(self): self._v.reverse(); self._loops.reverse()
    def flip(self): self.normal_flip()
    def copy(self, verts=True, edges=True): v = [self._bm.verts.new(x._co) for x in self._v] if verts else self._v; f = self._bm.faces.new(v); f.material_index, f._smooth = self.material_index, self._smooth; return f
    # As Blender's Mesh.polygons offers them.
    vertices = property(lambda s: [v.index for v in s._v])
    @property
    def loop_start(self): return self._loops[0].index
    loop_total = property(lambda s: len(s._v)); loop_indices = property(lambda s: [l.index for l in s._loops])
    edge_keys = property(lambda s: [e.key for e in s.edges])
    def __repr__(self): return '<BMFace %d with %d verts>' % (self.index, len(self._v))

class _Seq:
    def __init__(self, bm): self._bm = bm; self._d = {}; self._l = None; self.layers = _Layers(); self.active = None
    def _table(self):
        if self._l is None:
            self._l = list(self._d)
            for i, x in enumerate(self._l): x.index = i
        return self._l
    def __len__(self): return len(self._d)
    def __iter__(self): return iter(list(self._table()))
    def __contains__(self, x): return x in self._d
    def __getitem__(self, i): return self._table()[i]
    def ensure_lookup_table(self): self._l = None; self._table()
    index_update = ensure_lookup_table
    def sort(self, key=None, reverse=False): self._d = dict.fromkeys(sorted(self._d, key=key, reverse=reverse)); self._l = None
    def _add(self, x): self._d[x] = True; self._l = None
    def _drop(self, x): self._d.pop(x, None); self._l = None; x.is_valid = False
    def foreach_get(self, n, out): _get(self._table(), n, out)
    def foreach_set(self, n, v): _set(self._table(), n, v)
def _get(l, n, out):
    i = 0
    for x in l:
        v = getattr(x, n)
        for q in (v if hasattr(v, '__len__') else (v,)): out[i] = q; i += 1
def _set(l, n, v):
    if not l: return
    k = len(v) // len(l)
    if k == 1 and not hasattr(getattr(l[0], n, 0), '__len__'):
        for x, q in zip(l, v): setattr(x, n, q)
    else:
        for i, x in enumerate(l): setattr(x, n, v[i * k:i * k + k])
class _Verts(_Seq):
    def new(self, co=(0.0, 0.0, 0.0), example=None): v = BMVert(self._bm, co); v.index = len(self._d); self._d[v] = True; self._l = None; return v
    def remove(self, v):
        for e in v.link_edges: self._bm.edges.remove(e)
        self._drop(v)
class _Edges(_Seq):
    def _ensure(self, a, b):
        e = a._e.get(b)
        if e is None: e = BMEdge(self._bm, a, b); a._e[b] = e; b._e[a] = e; e.index = len(self._d); self._d[e] = True; self._l = None
        return e
    def new(self, v, example=None):
        a, b = v
        if a is b: raise ValueError('edges.new(verts): both verts are the same')
        if b in a._e: raise ValueError('edges.new(): this edge exists')
        return self._ensure(a, b)
    def get(self, v, fallback=None): a, b = v; return a._e.get(b, fallback)
    def remove(self, e):
        for f in e.link_faces: self._bm.faces.remove(f)
        a, b = e.verts; a._e.pop(b, None); b._e.pop(a, None); self._drop(e)
class _Faces(_Seq):
    def new(self, v, example=None):
        v = list(v)
        if len(v) < 3: raise ValueError('faces.new(verts): a face needs 3 or more verts')
        if len(set(v)) != len(v): raise ValueError('faces.new(verts): found the same (BMVert) used multiple times')
        for x in v:
            if not isinstance(x, BMVert) or not x.is_valid: raise ValueError('faces.new(verts): expected BMVerts that still exist')
        if self.get(v): raise ValueError('faces.new(verts): face already exists')
        return self._make(v, example)
    def _make(self, v, example=None):
        f = BMFace(self._bm, v); n = len(v)
        for i in range(n): self._bm.edges._ensure(v[i], v[(i + 1) % n])._f[f] = True
        if example: f.material_index, f._smooth = example.material_index, example._smooth
        f.index = len(self._d); self._d[f] = True; self._l = None
        return f
    def get(self, v, fallback=None):
        v = list(v); e = v[0]._e.get(v[1]); s = set(v)
        if e:
            for f in e._f:
                if len(f._v) == len(v) and set(f._v) == s: return f
        return fallback
    def remove(self, f):
        for e in f.edges: e._f.pop(f, None)
        self._drop(f)

class BMesh:
    def __init__(self): self.verts, self.edges, self.faces = _Verts(self), _Edges(self), _Faces(self); self.loops = _Seq(self); self.select_mode = {'VERT'}; self.select_history = _History(); self.is_valid = True; self.is_wrapped = False
    def free(self): pass
    def clear(self): self.__init__()
    def normal_update(self): pass
    def _len(self, d): return self.verts if d == 'POINT' else self.edges if d == 'EDGE' else self.faces if d == 'FACE' else [l for f in self.faces for l in f._loops]
    def _index(self): self.verts._table(); self.edges._table(); self.faces._table()
    def select_flush(self, v):
        for e in self.edges:
            if all(x._sel == bool(v) for x in e.verts): e._sel = bool(v)
        for f in self.faces:
            if all(x._sel == bool(v) for x in f._v): f._sel = bool(v)
    def select_flush_mode(self): self.select_flush(True)
    def copy(self): b = BMesh(); b._read(self._flat()); _carry(self, b); return b
    def transform(self, m, filter=None):
        for v in self.verts: v.co = m @ v._co
    def calc_loop_triangles(self):
        r = []
        for f in self.faces: l = f._loops; r += [(l[0], l[i], l[i + 1]) for i in range(1, len(l) - 1)]
        return r
    def calc_volume(self, signed=False):
        v = 0.0
        for f in self.faces:
            a = f._v[0]._co
            for i in range(1, len(f._v) - 1): v += a.dot(f._v[i]._co.cross(f._v[i + 1]._co))
        return v / 6 if signed else abs(v / 6)
    def from_mesh(self, me, face_normals=True, vertex_normals=True, use_shape_key=False, shape_key_index=0):
        me = getattr(me, '_mesh', me); s = me._b(); n = len(self.verts); self._read(s._flat()); _carry(s, self)
    def to_mesh(self, me): me._bm = self.copy(); me._src = None; me._cuts = []; me._touched = True
    def from_object(self, o, depsgraph=None): self._read(o._evaluated_bm()._flat())
    # ---- to and from Real
    def _flat(self):
        self._index(); m = {'v': [x for v in self.verts._l for x in v._co._d], 'f': [[v.index for v in f._v] for f in self.faces._l], 'm': [int(f.material_index) for f in self.faces._l], 's': [f._smooth for f in self.faces._l]}
        m['e'] = [[a.index, b.index] for a, b in [e.verts for e in self.edges._l if not e._f]]
        m['c'] = [[e.verts[0].index, e.verts[1].index, e.crease] for e in self.edges._l if e._lay and e.crease > 0]
        if any(l._uv for f in self.faces._l for l in f._loops): m['uv'] = [[x for l in f._loops for x in (l._uv.uv if l._uv else (0.0, 0.0))] for f in self.faces._l]
        return m
    def _read(self, m):
        # Adds a mesh to what is here.
        p = m['v']; V = [self.verts.new(p[i:i + 3]) for i in range(0, len(p), 3)]
        uv = m.get('uv') or None; mt, sm = m.get('m') or [], m.get('s') or []; F = []
        for i, f in enumerate(m['f']):
            f = self.faces._make([V[k] for k in f])
            if i < len(mt): f.material_index = mt[i]
            if i < len(sm): f._smooth = sm[i]
            if uv:
                u = uv[i]
                for k, l in enumerate(f._loops): l._uv = _UV(u[k * 2:k * 2 + 2])
            F.append(f)
        for a, b in m.get('e') or []: self.edges._ensure(V[a], V[b])
        for a, b, w in m.get('c') or []: self.edges._ensure(V[a], V[b]).crease = w
        if uv: self.loops.layers.uv.verify()
        return V, F
    def _run(self, op, geom=(), **k):
        # One of Real's own tools. Vertices, edges and faces that are still there afterwards stay the same objects.
        self._index(); q = {'op': op, 'mesh': self._flat(), 'sv': [], 'se': [], 'sf': [], **k}
        for g in geom:
            if not g.is_valid: raise ReferenceError('BMesh data has been removed')
            if isinstance(g, BMVert): q['sv'].append(g.index)
            elif isinstance(g, BMEdge): q['se'].append([g.verts[0].index, g.verts[1].index])
            else: q['sf'].append(g.index)
        r = _real.call('op', q); m = r['mesh']
        if op in ('ring', 'loop'): return r['say']
        import mathutils
        old = {}
        for v in self.verts._l: old.setdefault(tuple(_f32(x) for x in v._co._d), []).append(v)
        p = m['v']; keep, V, fresh = {}, [], []
        for i in range(0, len(p), 3):
            l = old.get((p[i], p[i + 1], p[i + 2])); v = l.pop(0) if l else None
            if v is None: v = BMVert(self, p[i:i + 3]); fresh.append(v)
            V.append(v); keep[v] = True
        faces = {tuple(sorted(id(x) for x in f._v)): f for f in self.faces._l}; edges = dict((frozenset(e.verts), e) for e in self.edges._l)
        for v in self.verts._l:
            v._e = {}
            if v not in keep: v.is_valid = False
        for v in V: v._sel = False
        self.verts._d = keep; self.verts._l = None; self.edges._d = {}; self.edges._l = None
        was, before = r.get('was'), self.faces._l
        nf, F, uv = {}, [], m.get('uv') or None; newf = []; newe = []; at = self.edges
        def edge(a, b):
            e = a._e.get(b)
            if e is None:
                e = edges.pop(frozenset((a, b)), None)
                if e: e._f = {}; e._sel = False; a._e[b] = b._e[a] = e; at._d[e] = True; at._l = None
                else: e = at._ensure(a, b); newe.append(e)
            return e
        for i, f in enumerate(m['f']):
            v = [V[k] for k in f]; o = faces.pop(tuple(sorted(id(x) for x in v)), None)
            if not o and was and was[i] >= 0: o = before[was[i]]; faces.pop(tuple(sorted(id(x) for x in o._v)), None)
            if o: 
                if o._v != v:
                    by = {l.vert: l for l in o._loops}; o._v = v; o._loops = [by.get(x) or BMLoop(o, x) for x in v]
                o._sel = False
            else: o = BMFace(self, v); newf.append(o)
            o.material_index = m['m'][i]; o._smooth = m['s'][i]
            if uv:
                for k, l in enumerate(o._loops): l._uv = _UV(uv[i][k * 2:k * 2 + 2])
            for k in range(len(v)): edge(v[k], v[(k + 1) % len(v)])._f[o] = True
            nf[o] = True; F.append(o)
        for f in faces.values(): f.is_valid = False
        for a, b in m.get('e') or []: edge(V[a], V[b])
        for e in edges.values(): e.is_valid = False
        self.faces._d = nf; self.faces._l = None; self._index()
        for i in r['sv']: V[i]._sel = True
        for a, b in r['se']:
            e = V[a]._e.get(V[b])
            if e: e._sel = True
        for i in r['sf']: F[i]._sel = True
        s = {'verts': [V[i] for i in r['sv']], 'edges': [V[a]._e[V[b]] for a, b in r['se'] if V[b] in V[a]._e], 'faces': [F[i] for i in r['sf']], 'new_verts': fresh, 'new_edges': newe, 'new_faces': newf}
        s['geom'] = s['new_verts'] + s['new_edges'] + s['new_faces']
        return s
class _History(list):
    def add(self, x): self.append(x)
    active = property(lambda s: s[-1] if s else None)
    def validate(self): pass
from _real import f32 as _f32
def _carry(a, b):
    # Values on layers, which plain meshes don't hold.
    a._index(); b._index()
    for s, t in ((a.verts, b.verts), (a.edges, b.edges), (a.faces, b.faces)):
        k = len(t._l) - len(s._l)
        if s is a.edges:
            if k: continue
            look = {(x.verts[0].index, x.verts[1].index): x for x in t._l}
            pair = [(x, look.get((x.verts[0].index, x.verts[1].index)) or look.get((x.verts[1].index, x.verts[0].index))) for x in s._l]
        else: pair = list(zip(s._l, t._l[k:])) if k >= 0 else []
        for x, y in pair:
            if y is None: continue
            y._sel, y.hide = x._sel, x.hide
            if x._lay: y._lay = dict(x._lay)
            if s is a.edges: y._smooth, y.seam = x._smooth, x.seam
        for n, l in s.layers._k.items():
            for q in l: getattr(t.layers, n)[q] = l[q]
    for n, l in a.loops.layers._k.items():
        for q in l: getattr(b.loops.layers, n)[q] = l[q]

def new(use_operators=True): return BMesh()
def from_edit_mesh(me): return me._b()
def update_edit_mesh(me, loop_triangles=True, destructive=True): me._touched = True

def _split(geom): return [g for g in geom if isinstance(g, BMVert)], [g for g in geom if isinstance(g, BMEdge)], [g for g in geom if isinstance(g, BMFace)]
def _verts(l):
    r = {}
    for g in l:
        for v in ((g,) if isinstance(g, BMVert) else g.verts): r[v] = 1
    return list(r)
def _mat(m): return m if m is not None else Matrix()

class _Ops: pass
ops = _Ops()
def _op(f): setattr(ops, f.__name__, f); return f

# ---- Shapes, with Blender's sizes
def _shape(bm, v, f, m, uv=False):
    V = [bm.verts.new(m @ Vector(p)) for p in v]; F = [bm.faces._make([V[i] for i in q]) for q in f]
    return {'verts': V, 'faces': F}
@_op
def create_cube(bm, size=1.0, matrix=None, calc_uvs=False):
    h = size / 2; r = _shape(bm, [(x, y, z) for x in (-h, h) for y in (-h, h) for z in (-h, h)], [(0, 1, 3, 2), (2, 3, 7, 6), (6, 7, 5, 4), (4, 5, 1, 0), (2, 6, 4, 0), (7, 3, 1, 5)], _mat(matrix)); return {'verts': r['verts']}
@_op
def create_grid(bm, x_segments=1, y_segments=1, size=1.0, matrix=None, calc_uvs=False):
    nx, ny = max(1, x_segments), max(1, y_segments); v = [(-size + 2 * size * i / nx, -size + 2 * size * j / ny, 0) for j in range(ny + 1) for i in range(nx + 1)]; w = nx + 1
    return {'verts': _shape(bm, v, [(j * w + i, j * w + i + 1, j * w + w + i + 1, j * w + w + i) for j in range(ny) for i in range(nx)], _mat(matrix))['verts']}
@_op
def create_circle(bm, cap_ends=False, cap_tris=False, segments=32, radius=1.0, matrix=None, calc_uvs=False):
    m = _mat(matrix); V = [bm.verts.new(m @ Vector((-sin(2 * pi * i / segments) * -radius, cos(2 * pi * i / segments) * radius, 0))) for i in range(segments)][::-1]
    if cap_ends:
        if cap_tris: c = bm.verts.new(m @ Vector((0, 0, 0))); [bm.faces._make([c, V[i], V[(i + 1) % segments]]) for i in range(segments)]; V.append(c)
        else: bm.faces._make(list(V))
    else: [bm.edges._ensure(V[i], V[(i + 1) % segments]) for i in range(segments)]
    return {'verts': V}
@_op
def create_cone(bm, cap_ends=False, cap_tris=False, segments=32, radius1=1.0, radius2=0.0, depth=2.0, matrix=None, calc_uvs=False, diameter1=None, diameter2=None):
    n, h, m = max(3, segments), depth / 2, _mat(matrix); radius1 = diameter1 if diameter1 is not None else radius1; radius2 = diameter2 if diameter2 is not None else radius2
    def ring(r, z): return [bm.verts.new(m @ Vector((0, 0, z)))] if abs(r) < 1e-7 else [bm.verts.new(m @ Vector((sin(2 * pi * i / n) * r, cos(2 * pi * i / n) * r, z))) for i in range(n)]
    a, b = ring(radius1, -h), ring(radius2, h)
    for i in range(n):
        j = (i + 1) % n
        if len(a) > 1 and len(b) > 1: bm.faces._make([a[j], a[i], b[i], b[j]])
        elif len(a) > 1: bm.faces._make([a[j], a[i], b[0]])
        elif len(b) > 1: bm.faces._make([a[0], b[i], b[j]])
    if cap_ends:
        for l, z, fl in ((a, -h, False), (b, h, True)):
            if len(l) < 2: continue
            l2 = l[::-1] if fl else l
            if cap_tris: c = bm.verts.new(m @ Vector((0, 0, z))); [bm.faces._make([c, l2[i], l2[(i + 1) % n]]) for i in range(n)]
            else: bm.faces._make(list(l2))
    return {'verts': a + b}
@_op
def create_uvsphere(bm, u_segments=32, v_segments=16, radius=1.0, matrix=None, calc_uvs=False, diameter=None):
    radius = diameter if diameter is not None else radius; m = _mat(matrix); u, w = max(3, u_segments), max(3, v_segments)
    top = bm.verts.new(m @ Vector((0, 0, radius))); R = [[bm.verts.new(m @ Vector((cos(2 * pi * i / u) * sin(pi * j / w) * radius, sin(2 * pi * i / u) * sin(pi * j / w) * radius, cos(pi * j / w) * radius))) for i in range(u)] for j in range(1, w)]; end = bm.verts.new(m @ Vector((0, 0, -radius)))
    for i in range(u):
        k = (i + 1) % u; bm.faces._make([top, R[0][i], R[0][k]]); bm.faces._make([end, R[-1][k], R[-1][i]])
        for j in range(w - 2): bm.faces._make([R[j][i], R[j + 1][i], R[j + 1][k], R[j][k]])
    return {'verts': [top] + [v for r in R for v in r] + [end]}
@_op
def create_icosphere(bm, subdivisions=1, radius=1.0, matrix=None, calc_uvs=False, diameter=None):
    radius = diameter if diameter is not None else radius; m = _mat(matrix)
    p = [Vector(x) for x in ((0.0, 0.0, -1.0), (0.7236, -0.52572, -0.447215), (-0.276385, -0.85064, -0.447215), (-0.894425, 0.0, -0.447215), (-0.276385, 0.85064, -0.447215), (0.7236, 0.52572, -0.447215), (0.276385, -0.85064, 0.447215), (-0.7236, -0.52572, 0.447215), (-0.7236, 0.52572, 0.447215), (0.276385, 0.85064, 0.447215), (0.894425, 0.0, 0.447215), (0.0, 0.0, 1.0))]
    f = [(0, 1, 2), (1, 0, 5), (0, 2, 3), (0, 3, 4), (0, 4, 5), (1, 5, 10), (2, 1, 6), (3, 2, 7), (4, 3, 8), (5, 4, 9), (1, 10, 6), (2, 6, 7), (3, 7, 8), (4, 8, 9), (5, 9, 10), (6, 10, 11), (7, 6, 11), (8, 7, 11), (9, 8, 11), (10, 9, 11)]
    for _ in range(min(7, subdivisions) - 1):
        c, o = {}, []
        def mid(a, b):
            k = (a, b) if a < b else (b, a)
            if k not in c: p.append((p[a] + p[b]).normalized()); c[k] = len(p) - 1
            return c[k]
        for a, b, d in f: x, y, z = mid(a, b), mid(b, d), mid(d, a); o += [(a, x, z), (b, y, x), (d, z, y), (x, y, z)]
        f = o
    return {'verts': _shape(bm, [q * radius for q in p], f, m)['verts']}
@_op
def create_vert(bm, co=(0, 0, 0)): return {'vert': [bm.verts.new(co)]}
@_op
def create_monkey(bm, matrix=None, calc_uvs=False): raise RuntimeError("Suzanne isn't in Real. Model a head of your own")

# ---- Moving
@_op
def transform(bm, matrix, space=None, verts=(), use_shapekey=False):
    m = matrix if space is None else space.inverted() @ matrix @ space
    if len(m) == 3: m = m.to_4x4()
    for v in verts: v.co = m @ v._co
@_op
def translate(bm, vec=(0, 0, 0), space=None, verts=(), use_shapekey=False):
    d = Vector(vec) if space is None else space.to_3x3().inverted() @ Vector(vec)
    for v in verts: v._co += d
@_op
def rotate(bm, cent=(0, 0, 0), matrix=None, verts=(), space=None, use_shapekey=False):
    c = Vector(cent); m = (matrix if isinstance(matrix, Matrix) else matrix.to_matrix()).to_3x3()
    for v in verts: v.co = c + m @ (v._co - c)
@_op
def scale(bm, vec=(1, 1, 1), space=None, verts=(), use_shapekey=False):
    s = Vector(vec); i = space.inverted() if space else None
    for v in verts: v.co = (i @ ((space @ v._co) * s)) if space else v._co * s

# ---- Making and taking away
def _walls(bm, rim, new):
    # Quads between a border and its copy.
    r = []
    for a, b, f in rim: r.append(bm.faces._make([a, b, new[b], new[a]], f)); r[-1]._smooth = f._smooth if f else False
    return r
@_op
def extrude_face_region(bm, geom=(), edges_exclude=(), use_keep_orig=False, use_normal_flip=False, use_normal_from_adjacent=False, use_dissolve_ortho_edges=False, use_select_history=False):
    v, e, f = _split(geom); f = list(dict.fromkeys(f))
    if not f:
        if e: return extrude_edge_only(bm, edges=e)
        r = extrude_vert_indiv(bm, verts=v); return {'geom': r['verts'] + r['edges']}
    inside = set(f); count = {}; rim = []
    for x in f:
        for ed in x.edges: count[ed] = count.get(ed, 0) + 1
    for x in f:
        for i, ed in enumerate(x.edges):
            if count[ed] == 1: rim.append((x._v[i], x._v[(i + 1) % len(x._v)], x))
    loose = all(len(ed._f) == 1 for ed, c in count.items() if c == 1)
    new = {}
    for x in f:
        for a in x._v:
            if a not in new: new[a] = bm.verts.new(a._co)
    made = []
    for x in f:
        n = bm.faces._make([new[a] for a in x._v], x); made.append(n)
        for a, b in zip(x._loops, n._loops): b._uv = _UV(a._uv.uv) if a._uv else None
        if x._lay: n._lay = dict(x._lay)
    for ed in count:
        a, b = ed.verts; k = new[a]._e.get(new[b])
        if k: k._lay = dict(ed._lay) if ed._lay else None; k._smooth = ed._smooth
    side = _walls(bm, rim, new)
    if loose and not use_normal_flip and f[0]._bm: pass
    if loose:
        # A sheet turns into a solid, so its old side faces the other way.
        for x in f: x.normal_flip()
    elif not use_keep_orig:
        for x in f: bm.faces.remove(x)
        for ed in list(count):
            if ed.is_valid and not ed._f: bm.edges.remove(ed)
        for a in new:
            if a.is_valid and not a._e: bm.verts.remove(a)
    for x in made: x.select_set(True)
    return {'geom': list(new.values()) + list({ed: 1 for x in made for ed in x.edges}) + made, 'side': side}
@_op
def extrude_discrete_faces(bm, faces=(), use_normal_flip=False, use_select_history=False):
    r = []
    for f in list(faces): r += [g for g in extrude_face_region(bm, geom=[f])['geom'] if isinstance(g, BMFace)]
    return {'faces': r}
@_op
def extrude_edge_only(bm, edges=(), use_normal_flip=False, use_select_history=False):
    new, r = {}, []
    for v in _verts(edges): new[v] = bm.verts.new(v._co)
    for e in list(edges):
        a, b = e.verts; f = next(iter(e._f), None)
        if f:
            l = f._v; i = l.index(a)
            if l[(i + 1) % len(l)] is b: a, b = b, a
        r.append(bm.faces._make([a, b, new[b], new[a]], f))
    return {'geom': list(new.values()) + [new[e.verts[0]]._e[new[e.verts[1]]] for e in edges] + r}
@_op
def extrude_vert_indiv(bm, verts=(), use_select_history=False):
    r = [(v, bm.verts.new(v._co)) for v in list(verts)]; return {'verts': [b for a, b in r], 'edges': [bm.edges._ensure(a, b) for a, b in r]}
@_op
def delete(bm, geom=(), context='VERTS'):
    if isinstance(context, int): context = {1: 'VERTS', 2: 'EDGES', 3: 'FACES_ONLY', 4: 'EDGES_FACES', 5: 'FACES', 6: 'FACES_KEEP_BOUNDARY'}[context]
    v, e, f = _split(geom)
    if context == 'VERTS':
        for x in _verts(geom):
            if x.is_valid: bm.verts.remove(x)
        return
    near = _verts(geom); ed = list({k: 1 for x in f for k in x.edges}) + e
    if context in ('EDGES', 'EDGES_FACES'):
        for x in e:
            if x.is_valid: bm.edges.remove(x)
    if context != 'EDGES':
        for x in f:
            if x.is_valid: bm.faces.remove(x)
    if context in ('FACES', 'EDGES', 'FACES_KEEP_BOUNDARY'):
        for x in ed:
            if x.is_valid and not x._f: bm.edges.remove(x)
        for x in near:
            if x.is_valid and not x._e: bm.verts.remove(x)
@_op
def duplicate(bm, geom=(), dest=None, use_select_history=False, use_edge_flip_from_face=False):
    to = dest or bm; v, e, f = _split(geom); m = {x: to.verts.new(x._co) for x in _verts(geom)}; g, vm, fm = list(m.values()), dict(m), {}
    for x in m: 
        if x._lay: m[x]._lay = dict(x._lay)
    for x in list(e) + [k for q in f for k in q.edges]:
        n = to.edges._ensure(m[x.verts[0]], m[x.verts[1]]); vm[x] = n; n._lay = dict(x._lay) if x._lay else None; n._smooth = x._smooth
    for x in f:
        n = to.faces._make([m[a] for a in x._v], x); fm[x] = n; g.append(n)
        for a, b in zip(x._loops, n._loops): b._uv = _UV(a._uv.uv) if a._uv else None
    return {'geom': g + [x for x in dict.fromkeys(vm[k] for k in vm if isinstance(k, BMEdge))], 'geom_orig': list(geom), 'vert_map': vm, 'face_map': fm, 'edge_map': vm, 'boundary_map': {}, 'isovert_map': {}}
@_op
def split(bm, geom=(), dest=None, use_only_faces=False): r = duplicate(bm, geom=geom, dest=dest); delete(bm, geom=geom, context='FACES'); return r
@_op
def spin(bm, geom=(), cent=(0, 0, 0), axis=(0, 0, 1), dvec=(0, 0, 0), angle=0.0, space=None, steps=1, use_merge=False, use_normal_flip=False, use_duplicate=False):
    last, all_ = list(geom), []; full = use_merge or abs(abs(angle) - 2 * pi) < 1e-5; first = _verts(geom); flip = angle < 0
    m = Matrix.Rotation(angle / steps, 3, Vector(axis))
    for k in range(steps):
        r = (duplicate if use_duplicate else extrude_face_region)(bm, geom=last); last = [g for g in r['geom'] if isinstance(g, (BMVert, BMEdge) if not _split(geom)[2] else (BMVert, BMEdge, BMFace))]; all_ += r['geom']
        rotate(bm, cent=cent, matrix=m, verts=_split(last)[0]); translate(bm, vec=dvec, verts=_split(last)[0])
    if full and not use_duplicate: remove_doubles(bm, verts=first + _split(last)[0], dist=1e-4)
    return {'geom_last': [g for g in last if g.is_valid]}
@_op
def mirror(bm, geom=(), matrix=None, merge_dist=0.0, axis='X', mirror_u=False, mirror_v=False, use_shapekey=False):
    m = _mat(matrix); r = duplicate(bm, geom=geom); v, e, f = _split(r['geom']); k = 'XYZ'.index(axis); i = m.inverted()
    for x in v: p = i @ x._co; p[k] = -p[k]; x.co = m @ p
    for x in f: x.normal_flip()
    if merge_dist > 0: remove_doubles(bm, verts=[x for x in _verts(geom) + v if abs((i @ x._co)[k]) <= merge_dist], dist=merge_dist * 2)
    return {'geom': [g for g in r['geom'] if g.is_valid]}
@_op
def symmetrize(bm, input=(), direction='-X', dist=1e-4, use_shapekey=False):
    k = 'XYZ'.index(direction[-1]); keep = 1 if direction[0] == '-' else -1; n = Vector((0, 0, 0)); n[k] = -keep
    bisect_plane(bm, geom=list(bm.verts) + list(bm.edges) + list(bm.faces), plane_co=(0, 0, 0), plane_no=n, clear_outer=True)
    return mirror(bm, geom=list(bm.verts) + list(bm.edges) + list(bm.faces), axis='XYZ'[k], merge_dist=dist)
@_op
def remove_doubles(bm, verts=(), dist=0.0, use_connected=False): return _weld(bm, _pairs(list(verts), dist))
def _pairs(l, d):
    d = max(d, 1e-9); g, r = {}, {}
    for v in l:
        if not v.is_valid: continue
        c = [int(x // d) for x in v._co._d]; hit = None
        for i in (0, 1, -1):
            for j in (0, 1, -1):
                for k in (0, 1, -1):
                    for o in g.get((c[0] + i, c[1] + j, c[2] + k), ()):
                        if (o._co - v._co).length_squared <= d * d: hit = o; break
                    if hit: break
                if hit: break
            if hit: break
        if hit: r[v] = hit
        else: g.setdefault(tuple(c), []).append(v)
    return r
@_op
def find_doubles(bm, verts=(), keep_verts=(), dist=0.0, use_connected=False): return {'targetmap': _pairs(list(keep_verts) + [v for v in verts if v not in keep_verts], dist)}
@_op
def weld_verts(bm, targetmap=None, use_centroid=False): return _weld(bm, targetmap or {})
def _weld(bm, m):
    if not m: return {}
    def go(v):
        while v in m and m[v] is not v: v = m[v]
        return v
    near = {f: 1 for v in m for f in v.link_faces}; wires = [e for v in m for e in v.link_edges if not e._f]; todo = []; marks = {}
    for f in near:
        l = []
        for a in f._loops:
            t = go(a.vert)
            if not l or l[-1][0] is not t: l.append((t, a._uv))
        while len(l) > 1 and l[0][0] is l[-1][0]: l.pop()
        todo.append((f, l))
    for v in m:
        for e in v.link_edges:
            if e._lay: marks[(go(e.verts[0]), go(e.verts[1]))] = dict(e._lay)
    for f, _ in todo: bm.faces.remove(f)
    for e in wires:
        a, b = go(e.verts[0]), go(e.verts[1])
        if a is not b: bm.edges._ensure(a, b)
    for f, l in todo:
        v = [x[0] for x in l]
        if len(v) > 2 and len(set(v)) == len(v) and not bm.faces.get(v):
            n = bm.faces._make(v, f); n._sel = f._sel; n._lay = f._lay
            for k, x in zip(n._loops, l): k._uv = x[1]
    for (a, b), k in marks.items():
        e = a._e.get(b)
        if e and not e._lay: e._lay = k
    for v in m:
        if v.is_valid and m[v] is not v: bm.verts.remove(v)
    return {}
@_op
def pointmerge(bm, verts=(), merge_co=(0, 0, 0)): verts = list(verts); verts[0].co = merge_co; _weld(bm, {v: verts[0] for v in verts[1:]})
@_op
def collapse(bm, edges=(), uvs=False):
    for e in list(edges):
        if e.is_valid: a, b = e.verts; pointmerge(bm, verts=[a, b], merge_co=(a._co + b._co) / 2)
@_op
def contextual_create(bm, geom=(), mat_nr=0, use_smooth=False):
    v, e, f = _split(geom); v = _verts(geom); n = set(bm.faces)
    if len(v) == 2: return {'faces': [], 'edges': [bm.edges._ensure(*v)]}
    if e or len(v) > 4:
        r = bm._run('fill', geom); fs = [x for x in bm.faces if x not in n]
    else:
        c = sum((x._co for x in v), Vector((0, 0, 0))) / len(v)
        if len(v) == 4:
            a, b, c2, d = [x._co for x in v]
            if (b - a).cross(c2 - b).dot((c2 - b).cross(d - c2)) < 0: v[2], v[3] = v[3], v[2]
        fs = [bm.faces.new(v)]
    for x in fs: x.material_index, x._smooth = mat_nr, use_smooth
    return {'faces': fs, 'edges': []}

# ---- Real's own tools behind Blender's names
@_op
def bevel(bm, geom=(), offset=0.0, offset_type='OFFSET', segments=1, profile=0.5, profile_type='SUPERELLIPSE', affect='EDGES', clamp_overlap=True, vertex_only=None, **k):
    v, e, f = _split(geom)
    if vertex_only or affect == 'VERTICES' or affect == 0: r = bm._run('bevel_verts', v or _verts(geom), amount=offset)
    else:
        e = e or [x for q in f for x in q.edges]; s = set(v) if v and not e else set(); e = e or [x for x in bm.edges if x.verts[0] in s and x.verts[1] in s]
        if not e: return {'faces': [], 'edges': [], 'verts': []}
        if clamp_overlap:
            pass # Real holds back each corner on its own, so one short edge doesn't undo all of it.
        r = bm._run('bevel', e, amount=offset, count=max(1, segments), profile=profile)
    return {'faces': r['new_faces'], 'edges': r['new_edges'], 'verts': r['new_verts']}
@_op
def inset_region(bm, faces=(), thickness=0.0, depth=0.0, use_boundary=True, use_even_offset=False, use_outset=False, faces_exclude=(), use_interpolate=True, use_relative_offset=False, use_edge_rail=False): r = bm._run('inset', faces, amount=thickness if use_even_offset else thickness * 0.7071, depth=depth, each=False); _last(bm, r); return {'faces': [f for f in r['new_faces'] if f not in set(r['faces'])]}
def _last(bm, r): bm._inner = r['faces']
@_op
def inset_individual(bm, faces=(), thickness=0.0, depth=0.0, use_even_offset=False, use_interpolate=True, use_relative_offset=False): r = bm._run('inset', faces, amount=thickness if use_even_offset else thickness * 0.7071, depth=depth, each=True); _last(bm, r); return {'faces': [f for f in r['new_faces'] if f not in set(r['faces'])]}
@_op
def subdivide_edges(bm, edges=(), cuts=1, smooth=0.0, use_grid_fill=True, fractal=0.0, seed=0, use_only_quads=False, use_single_edge=False, along_normal=0.0, **k):
    edges = list(edges); full = set(edges); quad = {f for e in edges for f in e._f}
    if edges and cuts in (1, 3, 7, 15) and (smooth or len(edges) > 60) and all(set(f.edges) <= full for f in quad): r = bm._run('subdivide', edges, count=cuts, smooth=smooth)
    else: r = _cut_edges(bm, edges, cuts)
    if fractal:
        import random; g = random.Random(seed)
        for v in r['new_verts']: v._co += Vector([g.uniform(-fractal, fractal) * 0.2 for _ in range(3)])
    return {'geom_inner': r['new_verts'] + r['new_edges'], 'geom_split': r['new_verts'] + r['new_edges'], 'geom': r['geom']}
def _cut_edges(bm, edges, cuts):
    # New points on some edges, joined straight across faces where two cut edges face each other.
    pts, faces, ne = {}, {f: 1 for e in edges for f in e._f}, []; inner = []
    for e in edges: a, b = e.verts; pts[e] = [bm.verts.new(a._co.lerp(b._co, (i + 1) / (cuts + 1))) for i in range(cuts)]
    for f in list(faces):
        ed = f.edges; hit = [i for i, e in enumerate(ed) if e in pts]; v = f._v; n = len(v)
        def along(i): p = pts[ed[i]]; return p if ed[i].verts[0] is v[i] else p[::-1]
        if n == 4 and len(hit) == 4:
            A = [v[0]] + along(0) + [v[1]]; B = [v[3]] + along(2)[::-1] + [v[2]]; L = [v[0]] + along(3)[::-1] + [v[3]]; R = [v[1]] + along(1) + [v[2]]; m = cuts + 1; G = [A]
            for j in range(1, m):
                row = [L[j]]
                for i in range(1, m):
                    a, b = i / m, j / m; c = L[j]._co.lerp(R[j]._co, a) + A[i]._co.lerp(B[i]._co, b) - v[0]._co.lerp(v[1]._co, a).lerp(v[3]._co.lerp(v[2]._co, a), b); w = bm.verts.new(c); inner.append(w); row.append(w)
                G.append(row + [R[j]])
            G.append(B); q = [[G[j][i], G[j][i + 1], G[j + 1][i + 1], G[j + 1][i]] for j in range(m) for i in range(m)]
        elif n == 3 and len(hit) == 3:
            m = cuts + 1; A = [v[0]] + along(0) + [v[1]]; L = [v[0]] + along(2)[::-1] + [v[2]]; R = [v[1]] + along(1) + [v[2]]; G = [A]
            for j in range(1, m):
                row = [L[j]]
                for i in range(1, m - j): w = bm.verts.new(L[j]._co.lerp(R[j]._co, i / (m - j))); inner.append(w); row.append(w)
                G.append(row + [R[j]])
            G.append([v[2]]); q = [[G[j][i], G[j][i + 1], G[j + 1][i]] for j in range(m) for i in range(m - j)] + [[G[j][i + 1], G[j + 1][i + 1], G[j + 1][i]] for j in range(m) for i in range(m - j - 1)]
        elif n == 4 and len(hit) == 2 and (hit[1] - hit[0]) == 2:
            i, j = hit; A = [v[i]] + along(i) + [v[(i + 1) % 4]]; B = ([v[j]] + along(j) + [v[(j + 1) % 4]])[::-1]
            q = [[A[k], A[k + 1], B[k + 1], B[k]] for k in range(cuts + 1)]
        else: q = [[y for i in range(n) for y in [v[i]] + (along(i) if i in hit else [])]]
        faces[f] = q
    for f, q in faces.items():
        bm.faces.remove(f)
        for l in q: bm.faces._make(l, f)
    for e in edges:
        a, b = e.verts; l = [a] + pts[e] + [b]; lay = e._lay
        if e.is_valid: bm.edges.remove(e)
        for x, y in zip(l, l[1:]): k = bm.edges._ensure(x, y); k._lay = dict(lay) if lay else None; ne.append(k)
    nv = [v for l in pts.values() for v in l] + inner; s = set(nv); ne += [e for v in nv for e in v.link_edges if e.other_vert(v) in s]
    ne = list(dict.fromkeys(ne)); return {'new_verts': nv, 'new_edges': ne, 'geom': nv + ne}
@_op
def subdivide_edgering(bm, edges=(), cuts=1, **k): r = _cut_edges(bm, list(edges), cuts); return {'faces': list({f: 1 for v in r['new_verts'] for f in v.link_faces})}
@_op
def bisect_edges(bm, edges=(), cuts=1, edge_percents=None): r = _cut_edges(bm, list(edges), cuts); return {'geom_split': r['geom']}
@_op
def bisect_plane(bm, geom=(), dist=1e-5, plane_co=(0, 0, 0), plane_no=(0, 0, 1), use_snap_center=False, clear_outer=False, clear_inner=False):
    n = Vector(plane_no).normalized(); c = Vector(plane_co); all_ = len(_split(geom)[2]) == len(bm.faces) or not geom
    bm._run('bisect', () if all_ else geom, at=list(c), normal=list(n if clear_outer or not clear_inner else -n), only=not all_, clear=clear_outer or clear_inner)
    on = [v for v in bm.verts if abs((v._co - c).dot(n)) < 1e-4]; s = set(on); cut = on + [e for e in bm.edges if e.verts[0] in s and e.verts[1] in s]
    return {'geom_cut': cut, 'geom': list(bm.verts) + list(bm.edges) + list(bm.faces)}
@_op
def bridge_loops(bm, edges=(), use_pairs=False, use_cyclic=False, use_merge=False, merge_factor=0.5, twist_offset=0): r = bm._run('bridge', edges, count=1, twist=twist_offset); return {'faces': r['new_faces'], 'edges': r['new_edges']}
@_op
def holes_fill(bm, edges=(), sides=0): r = bm._run('fill_holes', ()); return {'faces': r['new_faces']}
@_op
def edgeloop_fill(bm, edges=(), mat_nr=0, use_smooth=False): return contextual_create(bm, geom=list(edges), mat_nr=mat_nr, use_smooth=use_smooth)
edgenet_fill = _op(lambda bm, edges=(), **k: contextual_create(bm, geom=list(edges))); ops.edgenet_fill = edgenet_fill
@_op
def grid_fill(bm, edges=(), mat_nr=0, use_smooth=False, use_interp_simple=False): return {'faces': bm._run('grid_fill', edges)['new_faces']}
@_op
def triangle_fill(bm, edges=(), use_beauty=True, use_dissolve=False, normal=(0, 0, 0)): n = contextual_create(bm, geom=list(edges))['faces']; r = triangulate(bm, faces=n); return {'geom': r['faces']}
@_op
def triangulate(bm, faces=(), quad_method='BEAUTY', ngon_method='BEAUTY'): r = bm._run('triangulate', faces); return {'faces': r['faces'], 'edges': r['new_edges'], 'face_map': {}, 'face_map_double': {}}
@_op
def join_triangles(bm, faces=(), angle_face_threshold=0.7, angle_shape_threshold=0.7, **k): return {'faces': bm._run('quads', faces, angle=degrees(angle_face_threshold))['new_faces']}
@_op
def poke(bm, faces=(), offset=0.0, center_mode='MEDIAN', use_relative_offset=False): r = bm._run('poke', faces, amount=offset); return {'verts': r['new_verts'], 'faces': r['new_faces']}
@_op
def recalc_face_normals(bm, faces=()): bm._run('normals', faces)
@_op
def reverse_faces(bm, faces=(), flip_multires=False): [f.normal_flip() for f in faces]
@_op
def smooth_vert(bm, verts=(), factor=0.5, mirror_clip_x=False, mirror_clip_y=False, mirror_clip_z=False, clip_dist=0.0, use_axis_x=True, use_axis_y=True, use_axis_z=True):
    n = {v: sum((e.other_vert(v)._co for e in v.link_edges), Vector((0, 0, 0))) / max(1, len(v._e)) for v in verts if v._e}
    for v, p in n.items(): q = v._co.lerp(p, factor); v.co = [q[i] if u else v._co[i] for i, u in enumerate((use_axis_x, use_axis_y, use_axis_z))]
@_op
def smooth_laplacian_vert(bm, verts=(), lambda_factor=0.5, **k): smooth_vert(bm, verts=verts, factor=min(1.0, lambda_factor))
@_op
def dissolve_verts(bm, verts=(), use_face_split=False, use_boundary_tear=False): bm._run('dissolve', verts, mode='vert')
@_op
def dissolve_edges(bm, edges=(), use_verts=False, use_face_split=False, **k): return {'region': bm._run('dissolve', edges, mode='edge')['new_faces']}
@_op
def dissolve_faces(bm, faces=(), use_verts=False): return {'region': bm._run('dissolve', faces, mode='face')['new_faces']}
@_op
def dissolve_limit(bm, angle_limit=0.0873, use_dissolve_boundaries=False, verts=(), edges=(), delimit=set()): bm._run('dissolve_limit', list(verts) + list(edges), angle=degrees(angle_limit)); return {'region': list(bm.faces)}
@_op
def dissolve_degenerate(bm, dist=1e-5, edges=()): remove_doubles(bm, verts=_verts(edges), dist=dist)
@_op
def connect_verts(bm, verts=(), faces_exclude=(), check_degenerate=False): return {'edges': bm._run('connect', verts)['new_edges']}
connect_vert_pair = _op(lambda bm, verts=(), **k: connect_verts(bm, verts=verts)); ops.connect_vert_pair = connect_vert_pair
@_op
def split_edges(bm, edges=(), verts=(), use_verts=False):
    e = set(edges)
    for v in _verts(edges):
        left, first = set(v.link_faces), True
        while left:
            g, todo = [], [left.pop()]
            while todo:
                f = todo.pop(); g.append(f)
                for k in f.edges:
                    if v in k.verts and k not in e:
                        for o in k._f:
                            if o in left: left.discard(o); todo.append(o)
            if first: first = False; continue
            n = bm.verts.new(v._co)
            for f in g: vs = [n if x is v else x for x in f._v]; uv = [l._uv for l in f._loops]; bm.faces.remove(f); q = bm.faces._make(vs, f); [setattr(l, '_uv', u) for l, u in zip(q._loops, uv)]
    return {'edges': list(edges)}
@_op
def solidify(bm, geom=(), thickness=0.0):
    f = _split(geom)[2]; m = {v: v.normal for v in _verts(f)}; r = extrude_face_region(bm, geom=f); new = _split(r['geom'])[0]
    by = {tuple(v._co): n for v, n in m.items()}
    for v in new: v.co = v._co - by.get(tuple(v._co), Vector((0, 0, 0))) * thickness
    recalc_face_normals(bm, faces=list(bm.faces)); return r
@_op
def wireframe(bm, faces=(), thickness=0.02, offset=0.0, **k):
    r = _real.call('eval', {'mesh': bm._flat(), 'mods': [{'mod': {'Wireframe': {'thickness': thickness}}}]}); bm.clear(); return {'faces': bm._read(r)[1]}
@_op
def convex_hull(bm, input=(), use_existing_faces=False):
    v = _verts(input); t = _real.call('hull', [list(x._co) for x in v]); f = []
    for q in t:
        q = [v[i] for i in q]; f.append(bm.faces.get(q) or bm.faces._make(q))
    used = {x for q in f for x in q._v}; return {'geom': f + [e for q in f for e in q.edges], 'geom_interior': [x for x in v if x not in used], 'geom_unused': [], 'geom_holes': []}
@_op
def offset_edgeloops(bm, edges=(), use_cap_endpoint=False): return {'edges': list(edges)}
@_op
def beautify_fill(bm, faces=(), edges=(), **k): return {'geom': list(faces)}
@_op
def region_extend(bm, geom=(), use_contract=False, use_faces=False, use_face_step=False): return {'geom': list({f: 1 for v in _verts(geom) for f in v.link_faces})}
@_op
def average_vert_facedata(bm, verts=()): pass
@_op
def object_load_bmesh(bm, scene=None, object=None): bm.to_mesh(object.data)
class _U: pass
utils = _U()
def _edge_split(e, v, fac):
    bm = e._bm; o = e.other_vert(v); r = _cut_edges(bm, [e], 1); n = r['new_verts'][0]; n.co = v._co.lerp(o._co, fac); return v._e[n], n
def _face_split(f, a, b, coords=(), use_exist=True, example=None):
    bm = f._bm; l = f._v; i, j = sorted((l.index(a), l.index(b))); p, q = l[i:j + 1], l[j:] + l[:i + 1]; bm.faces.remove(f); x, y = bm.faces._make(p, f), bm.faces._make(q, f); return y, x._loops[-1]
utils.edge_split = _edge_split; utils.face_split = _face_split
utils.face_flip = lambda f: f.normal_flip(); utils.vert_splice = lambda a, b: _weld(a._bm, {a: b}); utils.vert_collapse_edge = lambda v, e: _weld(v._bm, {v: e.other_vert(v)}); utils.face_join = lambda l, d=True: dissolve_faces(l[0]._bm, faces=l)['region'][0]
def _dis(v): e = v.link_edges; dissolve_verts(v._bm, verts=[v]); return True
utils.vert_dissolve = _dis
types = _U(); types.BMVert, types.BMEdge, types.BMFace, types.BMesh, types.BMLoop, types.BMLayerItem = BMVert, BMEdge, BMFace, BMesh, BMLoop, _Lay
geometry = _U(); geometry.intersect_face_point = lambda f, p: all((f._v[(i + 1) % len(f._v)]._co - v._co).cross(Vector(p) - v._co).dot(f.normal) >= 0 for i, v in enumerate(f._v))
sys.modules['bmesh.ops'] = ops; sys.modules['bmesh.types'] = types; sys.modules['bmesh.utils'] = utils; sys.modules['bmesh.geometry'] = geometry
