import sys, _real, bmesh
from mathutils import Vector, Matrix, Euler, Quaternion, Color
from math import pi, sin, cos, tan, sqrt, degrees, radians, acos, atan2, floor

_notes = {}
def _note(s): _notes[s] = _notes.get(s, 0) + 1
class _Loose:
    # Settings that mean nothing in Real: anything can be read, set and called.
    def __init__(self, **k): self.__dict__.update(k)
    def __getattr__(self, n):
        if n.startswith('__'): raise AttributeError(n)
        v = _Loose(); self.__dict__[n] = v; return v
    def __call__(self, *a, **k): return _Loose()
    def __getitem__(self, k): return self.__dict__.setdefault('_i', {}).setdefault(k, _Loose())
    def __setitem__(self, k, v): self.__dict__.setdefault('_i', {})[k] = v
    def __iter__(self): return iter(())
    def __len__(self): return 0
    def __bool__(self): return True
    def __contains__(self, k): return False

# ---------------------------------------------------------------- Lists of data
class _ID:
    _home = None
    def _start(self, home, name): self.__dict__['_home'] = home; self.__dict__['_n'] = ''; self.__dict__['_p'] = {}; self.name = name
    @property
    def name(self): return self._n
    @name.setter
    def name(self, v):
        v = str(v)[:63]; h = self._home; had = h._by.get(self._n) if h else None
        if h:
            if had is self: del h._by[self._n]
            if v in h._by:
                base, _, tail = v.rpartition('.'); base = base if tail.isdigit() and base else v; i = h._next.get(base, 1)
                while '%s.%03d' % (base, i) in h._by: i += 1
                h._next[base] = i + 1; v = '%s.%03d' % (base, i)
            if had is self: h._by[v] = self
        self.__dict__['_n'] = v
    name_full = property(lambda s: s._n)
    def __getitem__(self, k): return self._p[k]
    def __setitem__(self, k, v): self._p[k] = v
    def __delitem__(self, k): del self._p[k]
    def __contains__(self, k): return k in self._p
    def get(self, k, d=None): return self._p.get(k, d)
    def keys(self): return self._p.keys()
    users = 1; use_fake_user = False; library = None; animation_data = None
    def update_tag(self, **k): pass
    def user_clear(self): pass
    def animation_data_clear(self): self.animation_data = None
    def animation_data_create(self): self.animation_data = self.animation_data or _Anim(); return self.animation_data
    def id_properties_ui(self, n): return _Loose()
    def __repr__(self): return "bpy.data.%s['%s']" % (self._home._kind if self._home else '?', self._n)
class _List:
    def __init__(self, kind, make): self._kind, self._make, self._by, self._next = kind, make, {}, {}; self.active = None
    def _put(self, x, name): x._start(self, name); self._by[x._n] = x; return x
    def new(self, name='', *a, **k): return self._put(self._make(*a, **k), name)
    def remove(self, x, do_unlink=True, **k):
        if self._by.get(x._n) is x: del self._by[x._n]; self._next.clear()
        if hasattr(x, '_gone'): x._gone()
    def get(self, n, d=None): return self._by.get(n, d)
    def __iter__(self): return iter(list(self._by.values()))
    def __len__(self): return len(self._by)
    def __bool__(self): return bool(self._by)
    def __contains__(self, n): return (n if isinstance(n, str) else getattr(n, '_n', None)) in self._by
    def __getitem__(self, k):
        if isinstance(k, (int, slice)): return list(self._by.values())[k]
        if k not in self._by: raise KeyError("bpy_prop_collection[key]: key \"%s\" not found" % k)
        return self._by[k]
    def keys(self): return list(self._by)
    def values(self): return list(self._by.values())
    def items(self): return list(self._by.items())
    def find(self, n): l = list(self._by); return l.index(n) if n in l else -1
    def foreach_get(self, n, out): bmesh._get(self.values(), n, out)
    def load(self, *a, **k): raise RuntimeError("Files can't be opened from a script. Model it, or use the library tool")
class _Named(list):
    # A plain list that also finds things by name.
    def get(self, n, d=None): return next((x for x in self if x.name == n), d)
    def __getitem__(self, k):
        if isinstance(k, str):
            r = self.get(k)
            if r is None: raise KeyError("key \"%s\" not found" % k)
            return r
        return list.__getitem__(self, k)
    def __contains__(self, k): return self.get(k) is not None if isinstance(k, str) else any(x is k for x in self)
    def keys(self): return [x.name for x in self]
    def values(self): return list(self)
    def items(self): return [(x.name, x) for x in self]
    def find(self, n): return next((i for i, x in enumerate(self) if x.name == n), -1)
    def _uni(self, n):
        if self.get(n) is None: return n
        i = 1
        while self.get('%s.%03d' % (n, i)) is not None: i += 1
        return '%s.%03d' % (n, i)

# ---------------------------------------------------------------- Materials
_ALIAS = {'Emission': 'Emission Color', 'Specular': 'Specular IOR Level', 'Transmission': 'Transmission Weight', 'Clearcoat': 'Coat Weight', 'Clearcoat Roughness': 'Coat Roughness', 'Subsurface': 'Subsurface Weight', 'Sheen': 'Sheen Weight', 'Fac': 'Factor'}
class _Socket:
    def __init__(self, node, name, v=0.0): self.node, self.name, self.links = node, name, []; self._v = v; self.identifier = name; self.enabled = True; self.type = 'VALUE'
    @property
    def default_value(self): return self._v
    @default_value.setter
    def default_value(self, v):
        if hasattr(v, '__len__') and not isinstance(v, str):
            v = [float(x) for x in v]; v = v + [1.0] if len(v) == 3 and isinstance(self._v, list) and len(self._v) == 4 else v
        self._v = v
    is_linked = property(lambda s: bool(s.links))
class _Sockets(dict):
    def __init__(self, node, d=()): self.node = node; [self.__setitem__(k, _Socket(node, k, v)) for k, v in dict(d).items()]
    def __missing__(self, k):
        if isinstance(k, int):
            l = list(self.values()); return l[k] if -len(l) <= k < len(l) else self['Input %d' % k]
        a = _ALIAS.get(k, k)
        if a not in self: dict.__setitem__(self, a, _Socket(self.node, a))
        return dict.__getitem__(self, a)
    def get(self, k, d=None): return self[k] if _ALIAS.get(k, k) in self else d
    def __contains__(self, k): return dict.__contains__(self, _ALIAS.get(k, k))
    def __iter__(self): return iter(list(self.values()))
    def new(self, t, n): return self[n]
_PRINCIPLED = {'Base Color': [0.8, 0.8, 0.8, 1.0], 'Metallic': 0.0, 'Roughness': 0.5, 'IOR': 1.45, 'Alpha': 1.0, 'Normal': [0, 0, 0], 'Subsurface Weight': 0.0, 'Subsurface Radius': [1, .2, .1], 'Specular IOR Level': 0.5, 'Specular Tint': [1, 1, 1, 1], 'Anisotropic': 0.0, 'Transmission Weight': 0.0, 'Coat Weight': 0.0, 'Coat Roughness': 0.03, 'Coat Tint': [1, 1, 1, 1], 'Sheen Weight': 0.0, 'Emission Color': [1.0, 1.0, 1.0, 1.0], 'Emission Strength': 0.0}
_NODES = {'ShaderNodeBsdfPrincipled': ('Principled BSDF', _PRINCIPLED), 'ShaderNodeEmission': ('Emission', {'Color': [1, 1, 1, 1], 'Strength': 1.0}), 'ShaderNodeBsdfGlass': ('Glass BSDF', {'Color': [1, 1, 1, 1], 'Roughness': 0.0, 'IOR': 1.5}), 'ShaderNodeBsdfTransparent': ('Transparent BSDF', {'Color': [1, 1, 1, 1]}), 'ShaderNodeBsdfDiffuse': ('Diffuse BSDF', {'Color': [.8, .8, .8, 1], 'Roughness': 0.0}), 'ShaderNodeBsdfGlossy': ('Glossy BSDF', {'Color': [.8, .8, .8, 1], 'Roughness': 0.5}), 'ShaderNodeOutputMaterial': ('Material Output', {'Surface': None, 'Volume': None, 'Displacement': None}), 'ShaderNodeMixShader': ('Mix Shader', {'Factor': 0.5, 'Shader': None, 'Shader_001': None}), 'ShaderNodeValToRGB': ('Color Ramp', {'Factor': 0.5}), 'ShaderNodeRGB': ('RGB', {})}
class _RampPoint:
    def __init__(self, p, c): self.position, self.color = p, c
class _Ramp(_Loose):
    def __init__(self): super().__init__(elements=_RampList([_RampPoint(0.0, (0, 0, 0, 1)), _RampPoint(1.0, (1, 1, 1, 1))]), interpolation='LINEAR')
class _RampList(list):
    def new(self, p): x = _RampPoint(p, (1, 1, 1, 1)); self.append(x); self.sort(key=lambda e: e.position); return x
class _Node(_Loose):
    def __init__(self, t):
        n, i = _NODES.get(t, (t.replace('ShaderNode', ''), {}))
        super().__init__(bl_idname=t, name=n, label='', location=(0, 0), type={'ShaderNodeBsdfPrincipled': 'BSDF_PRINCIPLED', 'ShaderNodeOutputMaterial': 'OUTPUT_MATERIAL', 'ShaderNodeEmission': 'EMISSION'}.get(t, n.upper().replace(' ', '_')), inputs=_Sockets(self, i), outputs=_Sockets(self, {'BSDF' if 'Bsdf' in t else 'Color': [.8, .8, .8, 1]}))
        if t == 'ShaderNodeValToRGB': self.color_ramp = _Ramp()
class _Nodes(_Named):
    active = None
    def new(self, type): n = _Node(type); n.name = self._uni(n.name); self.append(n); return n
    def remove(self, n): self[:] = [x for x in self if x is not n]
class _Link: pass
class _Links(list):
    def new(self, a, b, verify_limits=True):
        if isinstance(a, _Socket) and isinstance(b, _Socket):
            if a in list(a.node.inputs.values()): a, b = b, a
            k = _Link(); k.from_socket, k.to_socket, k.from_node, k.to_node = a, b, a.node, b.node; b.links = [k]; self.append(k); return k
        return _Link()
    def remove(self, k): k.to_socket.links = []; self[:] = [x for x in self if x is not k]
def _tint(s, deep=0):
    # The color that reaches a socket, as far as one plain color can say it.
    v = s._v
    if s.links and deep < 12:
        n = s.links[0].from_node
        if n.bl_idname == 'ShaderNodeValToRGB': l = [e.color for e in n.color_ramp.elements]; return [sum(c[i] for c in l) / len(l) for i in range(4)]
        if n.bl_idname == 'ShaderNodeRGB': return list(s.links[0].from_socket._v)
        l = [_tint(x, deep + 1) for x in n.inputs.values() if x.name in ('Color', 'Color1', 'Color2', 'A', 'B', 'Base Color') and (x.links or isinstance(x._v, list))]
        l = [x for x in l if isinstance(x, list) and len(x) > 2]
        if l: return [sum((c + [1.0])[i] for c in l) / len(l) for i in range(4)]
    return v
def _glow(s): return max(0.0, s) if s <= 1 else min(3.0, sqrt(s))
class Material(_ID):
    def __init__(self):
        self.use_nodes = True; self.diffuse_color = [.8, .8, .8, 1.0]; self._keep = None; self.metallic = 0.0; self.roughness = 0.4; self.specular_intensity = 0.5; self.blend_method = 'OPAQUE'; self._real = None; self._was = None
        self.node_tree = _Loose(nodes=_Nodes(), links=_Links()); a, b = self.node_tree.nodes.new('ShaderNodeBsdfPrincipled'), self.node_tree.nodes.new('ShaderNodeOutputMaterial'); self.node_tree.links.new(a.outputs[0], b.inputs[0])
    def copy(self):
        m = data.materials.new(self.name); m.use_nodes, m.diffuse_color, m.metallic, m.roughness, m._keep = self.use_nodes, list(self.diffuse_color), self.metallic, self.roughness, self._keep
        for a in self.node_tree.nodes:
            b = m.node_tree.nodes.get(a.name) or m.node_tree.nodes.new(a.bl_idname)
            for k, s in a.inputs.items(): b.inputs[k]._v = list(s._v) if isinstance(s._v, list) else s._v
        return m
    def _look(self):
        c, metal, rough, glow, alpha = list(self.diffuse_color), self.metallic, self.roughness, 0.0, None
        if self.use_nodes:
            by = {n.bl_idname: n for n in reversed(self.node_tree.nodes)}; p = by.get('ShaderNodeBsdfPrincipled'); e = by.get('ShaderNodeEmission'); g = by.get('ShaderNodeBsdfGlass')
            if p:
                i = p.inputs; c = _tint(i['Base Color']); metal, rough, alpha = i['Metallic']._v, i['Roughness']._v, i['Alpha']._v; s, ec = i['Emission Strength']._v, _tint(i['Emission Color'])
                # A color set on the material itself counts as long as its nodes were left alone.
                q = list(self.diffuse_color)
                if [round(x, 3) for x in list(c)[:3]] == [.8, .8, .8] and [round(x, 3) for x in q[:3]] != [.8, .8, .8]: c, metal, rough, alpha = q, self.metallic, self.roughness, min(alpha, q[3])
                t = i['Transmission Weight']._v or 0
                if t > 0.3: alpha = min(alpha, 1 - 0.75 * t)
                if s and s > 0 and max(ec[:3]) > 0.01: c, glow = ec, s
            elif e: c, glow = _tint(e.inputs['Color']), e.inputs['Strength']._v
            elif g: c, metal, rough, alpha = _tint(g.inputs['Color']), 0.0, g.inputs['Roughness']._v, 0.3
            else:
                d = by.get('ShaderNodeBsdfDiffuse') or by.get('ShaderNodeBsdfGlossy')
                if d: c = _tint(d.inputs['Color'])
        c = [max(0.0, min(1.0, float(x))) for x in (list(c) + [1.0])[:4]]
        a = c[3] if alpha is None else alpha
        num = lambda x, d: float(x) if isinstance(x, (int, float)) else d
        return {'name': self.name, 'color': [x ** (1 / 2.2) for x in c[:3]] + [max(0.05, min(1.0, num(a, 1.0)))], 'metallic': num(metal, 0.0), 'roughness': num(rough, 0.5), 'emission': _glow(num(glow, 0.0)), 'keep': self._keep}
def _have_look(m, r, keep):
    c = [x ** 2.2 for x in r['color'][:3]] + [r['color'][3]]; i = m.node_tree.nodes[0].inputs; i['Base Color']._v = c[:3] + [1.0]; i['Alpha']._v = c[3]; i['Metallic']._v = r['metallic']; i['Roughness']._v = r['roughness']; m.diffuse_color = c; m._keep = keep
    if r['emission'] > 0: i['Emission Color']._v = c[:3] + [1.0]; i['Emission Strength']._v = r['emission'] if r['emission'] <= 1 else r['emission'] ** 2

# ---------------------------------------------------------------- Meshes
class _Slots(_Named):
    def append(self, m): list.append(self, m)
    def pop(self, index=-1, **k): return list.pop(self, index)
    def clear(self, **k): self[:] = []
    def get(self, n, d=None): return next((x for x in self if x and x.name == n), d)
class _UVLayer:
    def __init__(self, me, l): self._me, self._l, self.name = me, l, l.name; self.active = True
    @property
    def data(self): return [l[self._l] for f in self._me._b().faces for l in f._loops]
    uv = data
class _UVs:
    def __init__(self, me): self._me = me
    def _all(self): return [_UVLayer(self._me, l) for l in self._me._b().loops.layers.uv.values()]
    def new(self, name='UVMap', do_init=True): return _UVLayer(self._me, self._me._b().loops.layers.uv.new(name))
    def get(self, n, d=None): return next((x for x in self._all() if x.name == n), d)
    @property
    def active(self): l = self._all(); return l[0] if l else None
    def __len__(self): return len(self._all())
    def __iter__(self): return iter(self._all())
    def __getitem__(self, k): return self._all()[k] if isinstance(k, int) else self.get(k)
    def remove(self, l): pass
class _Attr(_Loose):
    # Creases, bevel weights and sharp edges as Blender 4 and later keep them.
    @property
    def data(self): return self.__dict__.get('_got') or self.__dict__.setdefault('_got', _AttrData([_Loose(value=0.0, vector=Vector(), color=[1, 1, 1, 1]) for _ in range(self._n)]))
class _AttrData(list):
    def foreach_set(self, n, v): bmesh._set(self, n, v)
    def foreach_get(self, n, out): bmesh._get(self, n, out)
class _EdgeVal:
    def __init__(self, e, k): self._e, self._k = e, k
    value = property(lambda s: getattr(s._e, s._k), lambda s, v: setattr(s._e, s._k, v))
class _Attrs(_Named):
    _me = None
    def new(self, name, type='FLOAT', domain='POINT'):
        n = len(self._me._b()._len(domain)) if self._me else 0; a = _Attr(name=name, domain=domain, data_type=type, _n=n); k = {'crease_edge': 'crease', 'bevel_weight_edge': 'bevel_weight', 'sharp_edge': 'use_edge_sharp'}.get(name)
        if k and self._me: a._got = _AttrData([_EdgeVal(e, k) for e in self._me._b().edges])
        self.append(a); return a
    active_color = None
class _Loops:
    def __init__(self, me): self._me = me
    def _l(self):
        r = [l for f in self._me._b().faces for l in f._loops]
        for i, l in enumerate(r): l.index = i
        return r
    def __len__(self): return len(self._l())
    def __iter__(self): return iter(self._l())
    def __getitem__(self, i): return self._l()[i]
class Mesh(_ID):
    type = 'MESH'
    def __init__(self): self.materials = _Slots(); self._bm = bmesh.BMesh(); self._src = None; self._cuts = []; self._touched = True; self._angle = None; self.attributes = _Attrs(); self.vertex_colors = _Attrs(); self.color_attributes = _Attrs(); self.attributes._me = self; self._auto = False; self.shape_keys = None
    def _b(self):
        # Reads a mesh that was already in the scene the first time it is needed.
        if self._cuts: self._raw()
        if self._src is not None: s = self._src; self._src = None; self._bm._read(_real.call('kept', {'mesh': s}) if isinstance(s, dict) else _real.call('mesh', s)); self._touched = True
        return self._bm
    def _keep(self, s): self._src = s; self._bm = bmesh.BMesh(); self._touched = True
    def _raw(self):
        # The mesh to hand to Real. Cuts wait until something needs the shape, since many at once take no longer than one.
        l = self._cuts; self._cuts = []
        if l: self._keep(_real.call('carve', {'mesh': self._raw(), 'cuts': l}))
        return self._src if isinstance(self._src, dict) else self._b()._flat()
    vertices = property(lambda s: s._b().verts); edges = property(lambda s: s._b().edges); loops = property(lambda s: _Loops(s)); uv_layers = property(lambda s: _UVs(s))
    @property
    def polygons(self): b = self._b(); _Loops(self)._l(); return b.faces
    faces = polygons
    is_editmode = False; total_vert_sel = property(lambda s: sum(v._sel for v in s._b().verts))
    def from_pydata(self, verts, edges, faces, shade_flat=True):
        b = self._b(); n = len(b.verts); V = [b.verts.new(tuple(p)) for p in verts]
        for i, f in enumerate(faces):
            f = list(f)
            for k in f:
                if not -len(V) <= k < len(V): raise IndexError('face %d uses vertex %d, but there are only %d vertices' % (i, k, len(V)))
            if len(f) < 3 or len(set(f)) != len(f): raise ValueError('face %d needs 3 or more different vertices, it has %r' % (i, f))
            b.faces._make([V[k] for k in f])
        for a, c in edges: b.edges._ensure(V[a], V[c])
    def update(self, **k): pass
    def validate(self, **k): return False
    def calc_loop_triangles(self): self.loop_triangles = [_Loose(vertices=[l.vert.index for l in t]) for t in self._b().calc_loop_triangles()]
    calc_normals = calc_normals_split = free_normals_split = calc_tangents = update
    def clear_geometry(self): self._b().clear()
    def transform(self, m, **k):
        self._b().transform(m)
    def flip_normals(self): [f.normal_flip() for f in self._b().faces]
    def copy(self):
        m = data.meshes.new(self.name); r = self._raw() if self._cuts or isinstance(self._src, dict) else None
        if r: m._src = r
        else: m._bm = self._b().copy()
        m.materials = _Slots(self.materials); m._angle, m._auto = self._angle, self._auto; return m
    def shade_smooth(self): [setattr(f, '_smooth', True) for f in self._b().faces]
    def shade_flat(self): [setattr(f, '_smooth', False) for f in self._b().faces]
    def shade_auto_smooth(self, angle=0.523): self.shade_smooth(); self._angle = degrees(angle)
    set_sharp_from_angle = lambda self, angle=0.523: setattr(self, '_angle', degrees(angle))
    @property
    def use_auto_smooth(self): return self._auto
    @use_auto_smooth.setter
    def use_auto_smooth(self, v): self._auto = v; self._angle = (self._angle or 30.0) if v else None
    @property
    def auto_smooth_angle(self): return radians(self._angle or 30.0)
    @auto_smooth_angle.setter
    def auto_smooth_angle(self, v): self._angle = degrees(v)
    def from_mesh(self, *a): pass

# ---------------------------------------------------------------- Curves and text
class _Pt:
    def __init__(self, co=(0, 0, 0, 1)): self._co = Vector(co); self.radius = 1.0; self.tilt = 0.0; self.weight = 1.0; self.select = False
    @property
    def co(self): return self._co
    @co.setter
    def co(self, v): self._co = Vector(v).to_4d()
class _Bez:
    def __init__(self): self._co, self._l, self._r = Vector(), Vector(), Vector(); self.handle_left_type = self.handle_right_type = 'FREE'; self.radius = 1.0; self.tilt = 0.0; self.select_control_point = self.select_left_handle = self.select_right_handle = False
    co = property(lambda s: s._co, lambda s, v: setattr(s, '_co', Vector(v).to_3d())); handle_left = property(lambda s: s._l, lambda s, v: setattr(s, '_l', Vector(v).to_3d())); handle_right = property(lambda s: s._r, lambda s, v: setattr(s, '_r', Vector(v).to_3d()))
class _Pts(list):
    def __init__(self, make): self._make = make; super().__init__([make()])
    def add(self, count=1): [self.append(self._make()) for _ in range(count)]
    def foreach_set(self, n, v): bmesh._set(self, n, v)
class _Spline:
    def __init__(self, type): self.type = type; self.points = _Pts(_Pt) if type != 'BEZIER' else []; self.bezier_points = _Pts(_Bez) if type == 'BEZIER' else []; self.use_cyclic_u = self.use_cyclic_v = self.use_endpoint_u = self.use_bezier_u = False; self.order_u = 4; self.resolution_u = None; self.use_smooth = True; self.material_index = 0; self.tilt_interpolation = self.radius_interpolation = 'LINEAR'
    def _handles(self):
        p = self.bezier_points; n = len(p); r = []
        for i, b in enumerate(p):
            a = p[i - 1]._co if i or self.use_cyclic_u else None; c = p[(i + 1) % n]._co if i < n - 1 or self.use_cyclic_u else None
            a = a if a is not None else b._co * 2 - c if c is not None else b._co; c = c if c is not None else b._co * 2 - a
            u, v = b._co - a, c - b._co; lu, lv = u.length or 1.0, v.length or 1.0; t = u / lu + v / lv; t = t.normalized()
            L, R = b._l, b._r
            if b.handle_left_type in ('AUTO', 'AUTO_CLAMPED'): L = b._co - t * lu * 0.39
            if b.handle_right_type in ('AUTO', 'AUTO_CLAMPED'): R = b._co + t * lv * 0.39
            if b.handle_left_type == 'VECTOR': L = b._co - u / 3
            if b.handle_right_type == 'VECTOR': R = b._co + v / 3
            if b.handle_left_type == 'ALIGNED' and (b._co - b._l).length > 1e-9: R = b._co + (b._co - b._l).normalized() * (b._r - b._co).length
            r.append((L, R))
        return r
    def _walk(self, res):
        # Points with their radius and tilt along the way.
        res = max(1, self.resolution_u or res); cyc = self.use_cyclic_u
        if self.type == 'BEZIER':
            p, h = self.bezier_points, self._handles(); n = len(p); o = []
            if n == 1: return [(p[0]._co, 1, 0)]
            for i in range(n if cyc else n - 1):
                a, b = p[i], p[(i + 1) % n]
                for k in range(res):
                    t = k / res; s = 1 - t; o.append((a._co * (s ** 3) + h[i][1] * (3 * s * s * t) + h[(i + 1) % n][0] * (3 * s * t * t) + b._co * t ** 3, a.radius * s + b.radius * t, a.tilt * s + b.tilt * t))
            if not cyc: o.append((p[-1]._co.copy(), p[-1].radius, p[-1].tilt))
            return o
        p = [(q._co.to_3d(), q.radius, q.tilt, q._co._d[3]) for q in self.points]; n = len(p)
        if self.type == 'POLY' or n < 3: return [q[:3] for q in p]
        k = min(self.order_u, n); m = n + (k - 1 if cyc else 0)
        if cyc: knots = list(range(m + k))
        elif self.use_endpoint_u: knots = [0] * k + list(range(1, m - k + 1)) + [m - k + 1] * k
        else: knots = list(range(m + k))
        lo, hi = knots[k - 1], knots[m]; o = []; steps = res * n if cyc else res * (n - 1) - 1
        for s in range(steps + (0 if cyc else 1)):
            u = min(lo + (hi - lo) * s / steps, hi - 1e-9); N = [1.0 if knots[i] <= u < knots[i + 1] else 0.0 for i in range(m + k - 1)]
            for d in range(2, k + 1): N = [((u - knots[i]) / (knots[i + d - 1] - knots[i]) * N[i] if N[i] else 0.0) + ((knots[i + d] - u) / (knots[i + d] - knots[i + 1]) * N[i + 1] if N[i + 1] else 0.0) for i in range(m + k - d)]
            w = [(N[i] * (p[i % n][3] or 1.0), p[i % n]) for i in range(m) if N[i]]; t = sum(x[0] for x in w) or 1.0; c = Vector((0, 0, 0)); r = l = 0.0
            for x, q in w: c += q[0] * (x / t); r += q[1] * x / t; l += q[2] * x / t
            o.append((c, r, l))
        return o
class _Splines(_Named):
    def new(self, type='POLY'): s = _Spline(type); self.append(s); return s
    def remove(self, s): self[:] = [x for x in self if x is not s]
    active = property(lambda s: s[-1] if s else None)
class Curve(_ID):
    def __init__(self, type='CURVE'):
        self.type = type; self.splines = _Splines(); self.materials = _Slots(); self.dimensions = '3D' if type == 'CURVE' else '2D'; self.bevel_depth = self.extrude = self.offset = 0.0; self.bevel_resolution = 4; self.bevel_mode = 'ROUND'; self.bevel_factor_start, self.bevel_factor_end = 0.0, 1.0; self.resolution_u = 12; self.render_resolution_u = 0; self.fill_mode = 'FULL' if type == 'CURVE' else 'BOTH'; self.use_fill_caps = False; self.bevel_object = self.taper_object = None; self.twist_mode = 'MINIMUM'; self.use_path = False
        self.body = 'Text'; self.size = 1.0; self.align_x = 'LEFT'; self.align_y = 'TOP_BASELINE'; self.font = None; self.space_character = self.space_line = 1.0; self.shear = 0.0
    def copy(self):
        c = data.curves.new(self.name, self.type); keep = ('_home', '_n', '_p', 'splines', 'materials'); c.__dict__.update({k: v for k, v in self.__dict__.items() if k not in keep}); c.materials = _Slots(self.materials)
        for s in self.splines:
            t = c.splines.new(s.type); t.__dict__.update({k: v for k, v in s.__dict__.items() if 'points' not in k})
            for l, m in ((s.points, t.points), (s.bezier_points, t.bezier_points)):
                m[:] = []
                for p in l: q = type(p)(); q.__dict__.update({k: v.copy() if isinstance(v, Vector) else v for k, v in p.__dict__.items()}); m.append(q)
        return c
    def transform(self, m):
        for s in self.splines:
            for p in s.points: p.co = m @ p._co.to_3d()
            for p in s.bezier_points: p.co, p.handle_left, p.handle_right = m @ p._co, m @ p._l, m @ p._r
    def update(self): pass
    def _bmesh(self):
        b = bmesh.BMesh()
        if self.type == 'FONT':
            d = 2 * (self.extrude + self.bevel_depth); y = 0.0
            for line in self.body.split('\n'):
                if line.strip():
                    m = _real.call('text', {'text': line, 'size': self.size, 'depth': max(d, 0.001)}); V, _ = b._read(m)
                    for v in V: x, u, z = v._co; v.co = (x, z, -u)
                    x0, x1 = min(v._co.x for v in V), max(v._co.x for v in V); y0 = min(v._co.y for v in V); off = {'LEFT': -x0, 'CENTER': -(x0 + x1) / 2, 'RIGHT': -x1}.get(self.align_x, -x0)
                    for v in V: v._co += Vector((off, -y0 + y, 0))
                y -= self.size * self.space_line
            if len(b.verts):
                y0, y1 = min(v._co.y for v in b.verts), max(v._co.y for v in b.verts); k = {'CENTER': -(y0 + y1) / 2, 'TOP': -y1, 'BOTTOM': -y0}.get(self.align_y, 0.0)
                for v in b.verts: v._co.y += k
            return b
        prof = None
        if self.bevel_object and self.bevel_mode in ('OBJECT', 'ROUND'):
            q = self.bevel_object.data; s = q.splines[0]; prof = [(c.x, c.y) for c, r, t in s._walk(q.resolution_u)]; closed = s.use_cyclic_u
        elif self.bevel_depth > 0 or self.extrude > 0:
            d, e = self.bevel_depth, self.extrude; k = 2 + self.bevel_resolution
            if d <= 0: prof, closed = [(0, -e), (0, e)], False
            elif self.fill_mode == 'HALF': prof, closed = [(cos(pi * i / (2 * k) * 2) * d, sin(pi * i / (2 * k) * 2) * d) for i in range(k + 1)], False
            else: n = 2 * k; prof, closed = [(cos(2 * pi * i / n) * d, sin(2 * pi * i / n) * d + (e if 0 < i < n / 2 else -e if i > n / 2 else 0)) for i in range(n)], True
        flat = self.dimensions == '2D'; fill = flat and self.fill_mode in ('BOTH', 'FULL', 'FRONT', 'BACK') and any(s.use_cyclic_u for s in self.splines) and not self.bevel_object
        if fill:
            L = [[c for c, r, t in s._walk(self.resolution_u)] for s in self.splines if s.use_cyclic_u]; r = _real.call('fill', {'loops': [[[c.x, c.y] for c in l] for l in L]}); e = self.extrude; P = r['v']
            if e > 0 or self.bevel_depth > 0:
                e += self.bevel_depth; A = [b.verts.new((x, y, -e)) for x, y in P]; B = [b.verts.new((x, y, e)) for x, y in P]
                for t in r['f']: b.faces._make([A[i] for i in t[::-1]]); b.faces._make([B[i] for i in t])
                at = 0
                for l in L:
                    n = len(l)
                    for i in range(n): j = (i + 1) % n; b.faces._make([A[at + i], A[at + j], B[at + j], B[at + i]])
                    at += n
                bmesh.ops.join_triangles(b, faces=list(b.faces), angle_face_threshold=0.01); bmesh.ops.recalc_face_normals(b, faces=list(b.faces))
            else:
                V = [b.verts.new((x, y, 0)) for x, y in P]; [b.faces._make([V[i] for i in t]) for t in r['f']]
            return b
        for s in self.splines:
            w = s._walk(self.render_resolution_u or self.resolution_u); cyc = s.use_cyclic_u
            w = [q for i, q in enumerate(w) if not i or (q[0] - w[i - 1][0]).length > 1e-7]
            if cyc and len(w) > 1 and (w[0][0] - w[-1][0]).length < 1e-7: w.pop()
            if prof is None:
                V = [b.verts.new(c) for c, r, t in w]; [b.edges._ensure(V[i], V[(i + 1) % len(V)]) for i in range(len(V) if cyc and len(V) > 2 else len(V) - 1)]; continue
            if len(w) < 2: continue
            taper = [c.y for c, r, t in self.taper_object.data.splines[0]._walk(12)] if self.taper_object else None; n = len(w); fr = _frames([q[0] for q in w], cyc, flat); R = []
            for i, (c, rad, tilt) in enumerate(w):
                if taper: x = i / max(1, n - 1) * (len(taper) - 1); k = min(int(x), len(taper) - 2); rad = rad * (taper[k] + (taper[k + 1] - taper[k]) * (x - k))
                X, Y = fr[i]
                if tilt: X, Y = X * cos(tilt) + Y * sin(tilt), Y * cos(tilt) - X * sin(tilt)
                R.append([b.verts.new(c + (X * p[0] + Y * p[1]) * rad) for p in prof])
            m = len(prof)
            for i in range(n if cyc else n - 1):
                A, B = R[i], R[(i + 1) % n]
                for j in range(m if closed else m - 1): k = (j + 1) % m; f = b.faces._make([A[j], A[k], B[k], B[j]]); f._smooth = s.use_smooth; f.material_index = s.material_index
            if not cyc and closed and (self.use_fill_caps or self.bevel_object is None and self.bevel_depth > 0): b.faces._make(R[0][::-1]); b.faces._make(list(R[-1]))
        if prof: bmesh.ops.recalc_face_normals(b, faces=list(b.faces)) if closed else None
        return b
def _frames(p, cyc, flat=False):
    # Side and up along a path, turning as little as possible.
    n = len(p); T = []
    for i in range(n):
        a = p[i - 1] if i or cyc else p[0]; c = p[(i + 1) % n] if i < n - 1 or cyc else p[-1]; t = (p[i] - a).normalized() + (c - p[i]).normalized(); T.append(t.normalized() if t.length > 1e-6 else (c - a).normalized())
    up = Vector((0, 0, 1)); t = T[0]
    x = t.cross(up); x = x.normalized() if x.length > 1e-3 else Vector((1, 0, 0)) if abs(t.x) < 0.9 else Vector((0, 1, 0)); x = (x - t * x.dot(t)).normalized(); r = [(x, x.cross(t).normalized())]
    for i in range(1, n):
        if flat: x = T[i].cross(up).normalized()
        else: x = T[i - 1].rotation_difference(T[i]) @ x; x = (x - T[i] * x.dot(T[i])).normalized()
        r.append((x, x.cross(T[i]).normalized()))
    if cyc and not flat and n > 2:
        e = T[-1].rotation_difference(T[0]) @ r[-1][0]; a = atan2(e.dot(r[0][1]), e.dot(r[0][0]))
        for i in range(n): k = -a * i / n; X, Y = r[i]; r[i] = (X * cos(k) + Y * sin(k), Y * cos(k) - X * sin(k))
    return r

class _Meta:
    def __init__(self, type): self.type = type; self._co = Vector(); self.radius = 2.0 if type == 'BALL' else 2.0; self.stiffness = 2.0; self.size_x = self.size_y = self.size_z = 1.0; self.use_negative = False; self.rotation = Quaternion(); self.hide = False
    co = property(lambda s: s._co, lambda s, v: setattr(s, '_co', Vector(v)))
class _Metas(_Named):
    active = property(lambda s: s[-1])
    def new(self, type='BALL'): m = _Meta(type); self.append(m); return m
class MetaBall(_ID):
    type = 'META'
    def __init__(self): self.elements = _Metas(); self.materials = _Slots(); self.resolution = 0.4; self.render_resolution = 0.2; self.threshold = 0.6
    def _bmesh(self):
        b = bmesh.BMesh(); l = []
        for e in self.elements:
            r = e.radius * 0.575 * (1.2 - self.threshold * 1 / 3); d = {'how': 'Cut' if e.use_negative else 'Add', 'at': list(e._co)}
            if e.type in ('ELLIPSOID', 'CUBE'): d.update(form='Ball' if e.type == 'ELLIPSOID' else 'Box', size=[2 * r * e.size_x, 2 * r * e.size_y, 2 * r * e.size_z])
            else: d.update(form='Ball', size=[2 * r] * 3)
            l.append(d)
        if l: b._read(_real.call('blobs', {'shapes': l, 'blend': 0.3, 'detail': 70}))
        return b
class Light(_ID):
    def __init__(self, type='POINT'): self.type = type; self.energy = 10.0 if type != 'SUN' else 1.0; self.color = Color((1, 1, 1)); self.spot_size = radians(45); self.spot_blend = 0.15; self.shadow_soft_size = 0.25; self.size = self.size_y = 1.0; self.shape = 'SQUARE'; self.angle = 0.0; self.use_shadow = True; self.use_nodes = False; self.node_tree = _Loose()
    def copy(self): l = data.lights.new(self.name, self.type); l.energy, l.color, l.spot_size = self.energy, self.color.copy(), self.spot_size; return l
    def _lamp(self):
        w = float(self.energy); p = max(0.2, min(20.0, w / (150.0 if self.type != 'AREA' else 120.0)))
        c = [max(0.0, min(1.0, x)) ** (1 / 2.2) for x in self.color]; r = max(4.0, min(60.0, sqrt(max(w, 1.0)) * 0.7))
        return {'kind': 'Point' if self.type == 'POINT' else 'Spot', 'color': c, 'power': p, 'range': r, 'angle': degrees(self.spot_size) if self.type == 'SPOT' else 130.0}
class Camera(_ID):
    type = 'PERSP'
    def __init__(self): self.lens = 50.0; self.type = 'PERSP'; self.ortho_scale = 6.0; self.clip_start, self.clip_end = 0.1, 1000.0; self.sensor_width = 36.0; self.dof = _Loose(); self.angle = 0.69
class _LatPt:
    def __init__(self, co): self.co = Vector(co); self._d = Vector(co)
    co_deform = property(lambda s: s._d, lambda s, v: setattr(s, '_d', Vector(v)))
class Lattice(_ID):
    type = 'LATTICE'
    def __init__(self): self.__dict__['_u'] = [2, 2, 2]; self.interpolation_type_u = self.interpolation_type_v = self.interpolation_type_w = 'KEY_BSPLINE'; self._make()
    def _make(self): u, v, w = self._u; f = lambda i, n: i / (n - 1) - 0.5 if n > 1 else 0.0; self.points = [_LatPt((f(i, u), f(j, v), f(k, w))) for k in range(w) for j in range(v) for i in range(u)]
    def _set(k): return property(lambda s: s._u[k], lambda s, n: (s._u.__setitem__(k, n), s._make())[0])
    points_u, points_v, points_w = _set(0), _set(1), _set(2)
    def _bend(self, p):
        W = []
        for a, n, t in zip(p, self._u, (self.interpolation_type_u, self.interpolation_type_v, self.interpolation_type_w)):
            x = (a + 0.5) * (n - 1); i = max(0, min(n - 2, floor(x))) if n > 1 else 0; f = x - i
            if n == 1: W.append([(0, 1.0)]); continue
            if t == 'KEY_LINEAR' or n == 2: W.append([(i, 1 - f), (i + 1, f)]); continue
            b = ((1 - f) ** 3 / 6, (3 * f ** 3 - 6 * f * f + 4) / 6, (-3 * f ** 3 + 3 * f * f + 3 * f + 1) / 6, f ** 3 / 6); W.append([(max(0, min(n - 1, i - 1 + k)), b[k]) for k in range(4)])
        d = Vector((0, 0, 0)); u, v = self._u[:2]
        for k, c in W[2]:
            for j, b in W[1]:
                for i, a in W[0]: q = self.points[k * u * v + j * u + i]; d += (q._d - q.co) * (a * b * c)
        return p + d

# ---------------------------------------------------------------- Modifiers
_MODS = {
    'SUBSURF': dict(levels=1, render_levels=2, subdivision_type='CATMULL_CLARK', quality=3, use_creases=True, show_only_control_edges=True, use_limit_surface=True, boundary_smooth='ALL', uv_smooth=''),
    'MIRROR': dict(use_axis=[True, False, False], use_bisect_axis=[False] * 3, use_bisect_flip_axis=[False] * 3, use_clip=False, use_mirror_merge=True, merge_threshold=0.001, mirror_object=None, use_mirror_u=False, use_mirror_v=False, bisect_threshold=0.001),
    'ARRAY': dict(count=2, fit_type='FIXED_COUNT', fit_length=0.0, curve=None, use_relative_offset=True, relative_offset_displace=Vector((1, 0, 0)), use_constant_offset=False, constant_offset_displace=Vector((1, 0, 0)), use_object_offset=False, offset_object=None, use_merge_vertices=False, merge_threshold=0.01, start_cap=None, end_cap=None),
    'SOLIDIFY': dict(thickness=0.01, offset=-1.0, use_even_offset=False, use_quality_normals=False, use_rim=True, use_rim_only=False, material_offset=0, material_offset_rim=0, solidify_mode='EXTRUDE', thickness_clamp=0.0, edge_crease_inner=0.0, edge_crease_outer=0.0, edge_crease_rim=0.0, use_flip_normals=False, nonmanifold_thickness_mode='', bevel_convex=0.0),
    'BEVEL': dict(width=0.1, segments=1, profile=0.5, limit_method='ANGLE', angle_limit=radians(30), affect='EDGES', offset_type='OFFSET', use_clamp_overlap=True, harden_normals=False, miter_outer='', miter_inner='', loop_slide=True, material=-1, vertex_group='', mark_seam=False, mark_sharp=False, width_pct=0.0, spread=0.1, profile_type='SUPERELLIPSE'),
    'BOOLEAN': dict(operation='DIFFERENCE', object=None, solver='EXACT', operand_type='OBJECT', collection=None, use_self=False, use_hole_tolerant=False, double_threshold=1e-6, material_mode=''),
    'DECIMATE': dict(ratio=1.0, decimate_type='COLLAPSE', angle_limit=0.087, iterations=0, use_collapse_triangulate=False, vertex_group='', use_dissolve_boundaries=False, use_symmetry=False),
    'REMESH': dict(mode='VOXEL', voxel_size=0.1, octree_depth=4, scale=0.9, use_smooth_shade=False, adaptivity=0.0, use_remove_disconnected=True, threshold=1.0, sharpness=1.0),
    'SMOOTH': dict(factor=0.5, iterations=1, use_x=True, use_y=True, use_z=True, vertex_group=''),
    'LAPLACIANSMOOTH': dict(lambda_factor=0.01, lambda_border=0.01, iterations=1, use_volume_preserve=True, use_normalized=True, vertex_group=''),
    'CORRECTIVE_SMOOTH': dict(factor=0.5, iterations=5, smooth_type='', use_only_smooth=False, scale=1.0),
    'SIMPLE_DEFORM': dict(deform_method='TWIST', angle=radians(45), factor=radians(45), deform_axis='X', limits=[0.0, 1.0], origin=None, lock_x=False, lock_y=False, lock_z=False, vertex_group=''),
    'DISPLACE': dict(strength=1.0, mid_level=0.5, texture=None, direction='NORMAL', texture_coords='LOCAL', texture_coords_object=None, space='LOCAL', vertex_group=''),
    'CAST': dict(factor=0.5, cast_type='SPHERE', size=0.0, radius=0.0, use_x=True, use_y=True, use_z=True, use_radius_as_size=True, object=None),
    'WIREFRAME': dict(thickness=0.02, offset=0.0, use_replace=True, use_even_offset=True, use_boundary=False, use_relative_offset=False, use_crease=False, material_offset=0),
    'SKIN': dict(branch_smoothing=0.0, use_smooth_shade=False, use_x_symmetry=True, use_y_symmetry=False, use_z_symmetry=False),
    'SCREW': dict(angle=2 * pi, steps=16, render_steps=16, screw_offset=0.0, iterations=1, axis='Z', object=None, use_merge_vertices=False, merge_threshold=0.01, use_smooth_shade=True, use_normal_calculate=False, use_normal_flip=False, use_object_screw_offset=False, use_stretch_u=False, use_stretch_v=False),
    'TRIANGULATE': dict(quad_method='', ngon_method='', min_vertices=4, keep_custom_normals=False), 'WELD': dict(merge_threshold=0.001, mode='ALL', vertex_group=''),
    'SHRINKWRAP': dict(target=None, offset=0.0, wrap_method='NEAREST_SURFACEPOINT', wrap_mode='ON_SURFACE', use_project_x=False, use_project_y=False, use_project_z=False, use_negative_direction=False, use_positive_direction=True, project_limit=0.0, subsurf_levels=0, vertex_group='', cull_face='OFF', auxiliary_target=None),
    'LATTICE': dict(object=None, strength=1.0, vertex_group=''), 'CURVE': dict(object=None, deform_axis='POS_X', vertex_group=''), 'EDGE_SPLIT': dict(split_angle=radians(30), use_edge_angle=True, use_edge_sharp=True), 'WEIGHTED_NORMAL': dict(weight=50, mode='', keep_sharp=False, use_face_influence=False, thresh=0.01),
    'WAVE': dict(height=0.5, width=1.5, narrowness=1.5, speed=0.25, use_normal=False, use_x=True, use_y=True, use_cyclic=True, time_offset=0.0),
}
_MODNAMES = {'SUBSURF': 'Subdivision', 'SIMPLE_DEFORM': 'SimpleDeform', 'EDGE_SPLIT': 'EdgeSplit', 'WEIGHTED_NORMAL': 'WeightedNormal', 'LAPLACIANSMOOTH': 'Laplacian Smooth', 'CORRECTIVE_SMOOTH': 'CorrectiveSmooth'}
class Modifier:
    def __init__(self, name, type):
        if type not in _MODS and type not in ('ARMATURE', 'PARTICLE_SYSTEM', 'CLOTH', 'COLLISION', 'SOFT_BODY', 'FLUID', 'OCEAN', 'BUILD', 'HOOK', 'UV_PROJECT', 'DATA_TRANSFER', 'NORMAL_EDIT', 'MASK', 'SMOKE', 'EXPLODE'): raise TypeError("Real has no %s modifier. It has: %s" % (type, ', '.join(sorted(_MODS))))
        self.__dict__['_ok'] = False; self.name, self.type, self.show_viewport, self.show_render, self.show_expanded, self.show_in_editmode, self.show_on_cage = name, type, True, True, True, True, False
        for k, v in _MODS.get(type, {}).items(): self.__dict__[k] = v.copy() if hasattr(v, 'copy') else v
        self._native = self._made = None; self._ok = type in _MODS
    def __setattr__(self, k, v):
        if self._ok and k not in self.__dict__: raise AttributeError("'%s' modifier has no attribute '%s'. It has: %s" % (self.type, k, ', '.join(_MODS[self.type])))
        if isinstance(self.__dict__.get(k), Vector): v = Vector(v)
        if self.type == 'SIMPLE_DEFORM' and k in ('angle', 'factor') if 'type' in self.__dict__ else False: self.__dict__['angle'] = self.__dict__['factor'] = v
        self.__dict__[k] = v
    def __repr__(self): return "<%s modifier '%s'>" % (self.type, self.name)
class _Mods(_Named):
    def new(self, name='', type=''): m = Modifier(self._uni(name or _MODNAMES.get(type, type.title())), type); self.append(m); return m
    def remove(self, m): self[:] = [x for x in self if x is not m]
    def move(self, a, b): self.insert(b, self.pop(a))
    active = property(lambda s: s[-1] if s else None)

def _bounds(l): return ([min(v._co._d[i] for v in l) for i in range(3)], [max(v._co._d[i] for v in l) for i in range(3)])
def _native(o, m):
    # What Real's own modifier would be, or None when the script has to work it out itself.
    t, V = m.type, lambda n, **k: {'mod': {n: k}}
    if t == 'SUBSURF' and m.subdivision_type != 'SIMPLE': return V('Subsurf', levels=max(0, min(5, max(m.levels, min(m.render_levels, 2)))))
    if t == 'MIRROR' and not m.mirror_object and not any(m.use_bisect_axis): return V('Mirror', axis=[bool(x) for x in m.use_axis], merge=m.merge_threshold if m.use_mirror_merge else 0.0, clip=bool(m.use_clip))
    if t == 'ARRAY' and not m.use_object_offset and m.fit_type == 'FIXED_COUNT' and not (m.use_relative_offset and m.use_constant_offset) and not m.use_merge_vertices: return V('Array', count=max(1, m.count), offset=list(m.relative_offset_displace if m.use_relative_offset else m.constant_offset_displace if m.use_constant_offset else (0, 0, 0)), relative=bool(m.use_relative_offset))
    if t == 'SOLIDIFY': return V('Solidify', thickness=m.thickness, offset=max(-1.0, min(1.0, m.offset)))
    if t == 'BEVEL' and m.affect == 'EDGES' and m.limit_method in ('ANGLE', 'NONE') and abs(m.profile - 0.5) < 0.01 and 0 < m.width:
        return V('Bevel', width=m.width, segs=max(1, min(12, m.segments)), angle=degrees(m.angle_limit) if m.limit_method == 'ANGLE' else 0.1)
    if t == 'BOOLEAN' and m.object: return {**V('Boolean', op={'DIFFERENCE': 'Difference', 'UNION': 'Union', 'INTERSECT': 'Intersect'}[m.operation], target=None), 'obj': m.object}
    if t == 'DECIMATE' and m.decimate_type == 'COLLAPSE': return V('Decimate', ratio=max(0.01, min(1.0, m.ratio)))
    if t in ('SMOOTH', 'CORRECTIVE_SMOOTH'): return V('Smooth', factor=max(0.0, min(1.0, m.factor)), iters=min(100, m.iterations))
    if t == 'LAPLACIANSMOOTH': return V('Smooth', factor=max(0.0, min(1.0, abs(m.lambda_factor))), iters=min(100, m.iterations))
    if t == 'DISPLACE' and m.texture is not None: return V('Displace', strength=m.strength * 0.5, scale=max(0.01, float(getattr(m.texture, 'noise_scale', 0.25) or 0.25)) * 2, seed=len(m.texture.name))
    if t == 'CAST' and m.cast_type == 'SPHERE': return V('Cast', factor=m.factor)
    if t == 'WIREFRAME': return V('Wireframe', thickness=max(1e-4, m.thickness * 0.72))
    if t == 'SCREW' and m.axis == 'Z' and not m.object: return V('Screw', angle=degrees(m.angle) * m.iterations, steps=max(1, min(256, max(m.steps, m.render_steps) * m.iterations)), height=m.screw_offset * m.iterations)
    if t == 'TRIANGULATE': return {'mod': 'Triangulate'}
    if t == 'WELD': return V('Weld', dist=m.merge_threshold)
    if t == 'REMESH': return V('Remesh', res=0)
    return None
def _step(o, m, b):
    # Applies one modifier to a mesh.
    n = _native(o, m); t = m.type
    if t == 'REMESH':
        if not len(b.verts): return b
        lo, hi = _bounds(b.verts); size = max(h - l for l, h in zip(lo, hi)); res = size / max(m.voxel_size, 1e-4) if m.mode == 'VOXEL' else 2 ** m.octree_depth; n = {'mod': {'Remesh': {'res': int(max(8, min(160, res)))}}}
    if n:
        s = dict(n)
        if 'obj' in s: c = s.pop('obj')._evaluated_bm(); c.transform(o.matrix_world.inverted_safe() @ m.object.matrix_world); s['other'] = c._flat()
        r = bmesh.BMesh(); r._read(_real.call('eval', {'mesh': b._flat(), 'mods': [s]})); return r
    al = {'geom': list(b.verts) + list(b.edges) + list(b.faces)}
    if t == 'SUBSURF': bmesh.ops.subdivide_edges(b, edges=list(b.edges), cuts=2 ** m.levels - 1)
    elif t == 'MIRROR':
        M = (o.matrix_world.inverted_safe() @ m.mirror_object.matrix_world) if m.mirror_object else Matrix()
        for i, a in enumerate('XYZ'):
            if not m.use_axis[i]: continue
            if m.use_bisect_axis[i]: k = -1 if m.use_bisect_flip_axis[i] else 1; bmesh.ops.bisect_plane(b, plane_co=M.translation, plane_no=M.col[i].to_3d() * -k, clear_outer=True)
            bmesh.ops.mirror(b, geom=list(b.verts) + list(b.edges) + list(b.faces), matrix=M, axis=a, merge_dist=m.merge_threshold if m.use_mirror_merge else 0)
    elif t == 'ARRAY':
        lo, hi = _bounds(b.verts); d = Vector((0, 0, 0))
        if m.use_relative_offset: d += Vector([r * (h - l) for r, l, h in zip(m.relative_offset_displace, lo, hi)])
        if m.use_constant_offset: d += m.constant_offset_displace
        M = Matrix.Translation(d)
        if m.use_object_offset and m.offset_object: M = M @ (o.matrix_world.inverted_safe() @ m.offset_object.matrix_world)
        n = m.count
        if m.fit_type == 'FIT_LENGTH': n = int(m.fit_length / max(d.length, 1e-6)) + 1
        elif m.fit_type == 'FIT_CURVE' and m.curve: p = [q[0] for s in m.curve.data.splines for q in s._walk(12)]; n = int(sum((a - c).length for a, c in zip(p, p[1:])) / max(d.length, 1e-6)) + 1
        base, T = b._flat(), Matrix()
        for _ in range(min(n, 2000) - 1):
            T = M @ T; V, F = b._read(base)
            for v in V: v.co = T @ v._co
        if m.use_merge_vertices: bmesh.ops.remove_doubles(b, verts=list(b.verts), dist=m.merge_threshold)
    elif t == 'BEVEL':
        if m.affect == 'VERTICES': bmesh.ops.bevel(b, geom=list(b.verts), offset=m.width, segments=m.segments, affect='VERTICES')
        else:
            e = [x for x in b.edges if len(x._f) == 2 and (x.bevel_weight > 0 if m.limit_method == 'WEIGHT' else x.calc_face_angle(0) > (m.angle_limit if m.limit_method == 'ANGLE' else 0.001) - 1e-4)]
            if e: bmesh.ops.bevel(b, geom=e, offset=m.width, segments=m.segments, profile=m.profile, clamp_overlap=m.use_clamp_overlap)
    elif t == 'DECIMATE': bmesh.ops.dissolve_limit(b, angle_limit=m.angle_limit, verts=list(b.verts), edges=list(b.edges)) if m.decimate_type == 'DISSOLVE' else _note('Decimate can only collapse or go planar')
    elif t == 'SKIN':
        r = [x for v in b.verts for x in [(v._lay or {}).get('skin_radius')] if x]; r = sum(r) / len(r) if r else 0.25; c = bmesh.BMesh(); c._read(_real.call('eval', {'mesh': b._flat(), 'mods': [{'mod': {'Skin': {'radius': r, 'sides': 8, 'smooth': 0}}}]})); return c
    elif t == 'SCREW': bmesh.ops.spin(b, geom=al['geom'], cent=(0, 0, 0), axis=[float(a == m.axis) for a in 'XYZ'], angle=m.angle * m.iterations, steps=max(1, m.steps * m.iterations), dvec=[m.screw_offset / max(1, m.steps) * (a == m.axis) for a in 'XYZ'])
    elif t == 'DISPLACE': n = {v: v.normal for v in b.verts}; k = m.strength * (1 - m.mid_level); ax = {'X': (1, 0, 0), 'Y': (0, 1, 0), 'Z': (0, 0, 1)}.get(m.direction); [v.co.__iadd__((Vector(ax) if ax else q) * k) for v, q in n.items()]
    elif t == 'SHRINKWRAP' and m.target:
        T = o.matrix_world.inverted_safe() @ m.target.matrix_world; c = m.target._evaluated_bm(); c.transform(T); s = {'mod': 'Shrinkwrap', 'other': c._flat(), 'offset': m.offset}
        if m.wrap_method == 'PROJECT': s['project'] = 'x' if m.use_project_x else 'y' if m.use_project_y else 'z' if m.use_project_z else 'n'
        r = bmesh.BMesh(); r._read(_real.call('eval', {'mesh': b._flat(), 'mods': [s]})); return r
    elif t == 'LATTICE' and m.object:
        T = m.object.matrix_world.inverted_safe() @ o.matrix_world; I = T.inverted_safe()
        for v in b.verts: p = T @ v._co; v.co = I @ p.lerp(m.object.data._bend(p), m.strength)
    elif t == 'CURVE' and m.object:
        T = m.object.matrix_world.inverted_safe() @ o.matrix_world; I = T.inverted_safe(); s = m.object.data.splines[0]; w = s._walk(m.object.data.resolution_u); P = [q[0] for q in w]
        if s.use_cyclic_u: P.append(P[0])
        F = _frames(P, False); L = [0.0]; k = 'XYZ'.index(m.deform_axis[-1]); g = -1 if m.deform_axis[:3] == 'NEG' else 1
        for a, c in zip(P, P[1:]): L.append(L[-1] + (c - a).length)
        for v in b.verts:
            p = T @ v._co; x = p[k] * g; i = 0
            while i < len(L) - 2 and L[i + 1] < x: i += 1
            f = (x - L[i]) / max(1e-9, L[i + 1] - L[i]); q = max(0.0, min(1.0, f)); a, c = p[(k + 1) % 3], p[(k + 2) % 3]; X = F[i][0].lerp(F[i + 1][0], q); Y = F[i][1].lerp(F[i + 1][1], q); v.co = I @ (P[i] + (P[i + 1] - P[i]) * f + X * -a * g + Y * c)
    elif t == 'SIMPLE_DEFORM': _deform(o, m, b)
    elif t == 'WAVE':
        for v in b.verts: x, y, z = v._co; r = (sqrt(x * x + y * y) if m.use_x and m.use_y else x if m.use_x else y); v._co.z += m.height * cos(r / max(1e-3, m.width) * pi)
    elif t == 'EDGE_SPLIT': o.data._angle = degrees(m.split_angle) if hasattr(o.data, '_angle') else None
    elif t == 'CAST': _note('Cast can only go towards a sphere')
    elif t != 'WEIGHTED_NORMAL': _note('The %s modifier on %s had no effect' % (t, o.name))
    return b
def _deform(o, m, b):
    if not len(b.verts): return
    ax = 'XYZ'.index(m.deform_axis); T = (m.origin.matrix_world.inverted_safe() @ o.matrix_world) if m.origin else Matrix(); I = T.inverted_safe(); k = m.deform_method; P = [T @ v._co for v in b.verts]
    along = ax if k != 'BEND' else (2 if ax < 2 else 0); lo, hi = min(p[along] for p in P), max(p[along] for p in P); r = hi - lo; l0, l1 = lo + r * m.limits[0], lo + r * m.limits[1]; f = m.angle / max(l1 - l0, 1e-6)
    if abs(f) < 1e-9: return
    i, j = (ax + 1) % 3, (ax + 2) % 3
    for v, p in zip(b.verts, P):
        c = max(l0, min(l1, p[along])); d = p[along] - c
        if k == 'TWIST': t = c * f; s, q = sin(t), cos(t); p[i], p[j] = p[i] * q - p[j] * s, p[i] * s + p[j] * q
        elif k == 'TAPER': s = c * f; p[i] += p[i] * s; p[j] += p[j] * s
        elif k == 'STRETCH': s = c * c * f - f + 1; p[i] *= s; p[j] *= s; p[ax] *= 1 + f
        else:
            t = c * f; s, q = sin(t), cos(t); side = 1 if ax != 1 else 0; h = p[side]; p[along] = -(h - 1 / f) * s + d * q; p[side] = (h - 1 / f) * q + 1 / f + d * s
        v.co = I @ p

# ---------------------------------------------------------------- Animation
class _KP:
    def __init__(self, f, v): self.co = Vector((f, v)); self.interpolation = _prefs.keyframe_new_interpolation_type; self.easing = 'AUTO'; self.handle_left_type = self.handle_right_type = 'AUTO_CLAMPED'; self.handle_left = self.handle_right = Vector((f, v)); self.select_control_point = False
class _FMods(list):
    def new(self, type): m = _Loose(type=type); self.append(m); return m
class _KPs(list):
    def insert(self, frame, value, options=None, keyframe_type=''):
        k = next((x for x in self if x.co.x == frame), None)
        if k: k.co.y = value; return k
        k = _KP(frame, value); self.append(k); self.sort(key=lambda x: x.co.x); return k
    def add(self, n=1): [self.append(_KP(0, 0)) for _ in range(n)]
class FCurve:
    def __init__(self, p, i): self.data_path, self.array_index, self.keyframe_points, self.modifiers, self.extrapolation = p, i, _KPs(), _FMods(), 'CONSTANT'
    def update(self): self.keyframe_points.sort(key=lambda x: x.co.x)
    def evaluate(self, f):
        k = self.keyframe_points
        if not k: return 0.0
        a, b = k[0].co.x, k[-1].co.x; more = 0.0
        if any(m.type == 'CYCLES' for m in self.modifiers) and b > a and not a <= f <= b: n = floor((f - a) / (b - a)); f -= n * (b - a)
        elif self.extrapolation == 'LINEAR' and len(k) > 1 and not a <= f <= b: p, q = (k[0], k[1]) if f < a else (k[-2], k[-1]); return p.co.y + (q.co.y - p.co.y) * (f - p.co.x) / (q.co.x - p.co.x)
        if f <= a: return k[0].co.y
        for p, q in zip(k, k[1:]):
            if f < q.co.x: return p.co.y + (q.co.y - p.co.y) * _ease(p, (f - p.co.x) / (q.co.x - p.co.x))
        return k[-1].co.y
class _FCurves(list):
    def new(self, data_path, index=0, action_group=''): c = FCurve(data_path, index); self.append(c); return c
    def find(self, data_path, index=0): return next((c for c in self if c.data_path == data_path and c.array_index == index), None)
    def remove(self, c): self[:] = [x for x in self if x is not c]
class Action(_ID):
    def __init__(self): self.fcurves = _FCurves()
    frame_range = property(lambda s: Vector((min(k.co.x for c in s.fcurves for k in c.keyframe_points), max(k.co.x for c in s.fcurves for k in c.keyframe_points))))
class _Anim:
    def __init__(self): self.action = None; self.drivers = []; self.nla_tracks = _Loose()
_EASE = {'BEZIER': ('Sine', 'InOut'), 'LINEAR': ('Linear', 'InOut'), 'CONSTANT': ('Hold', 'In'), 'SINE': 'Sine', 'QUAD': 'Quad', 'CUBIC': 'Cubic', 'QUART': 'Cubic', 'QUINT': 'Expo', 'EXPO': 'Expo', 'CIRC': 'Quad', 'BACK': 'Back', 'BOUNCE': 'Bounce', 'ELASTIC': 'Elastic'}
def _how(k):
    e = _EASE.get(k.interpolation, ('Sine', 'InOut'))
    if isinstance(e, tuple): return e
    return e, {'EASE_IN': 'In', 'EASE_OUT': 'Out', 'EASE_IN_OUT': 'InOut'}.get(k.easing, 'Out' if e in ('Back', 'Bounce', 'Elastic') else 'In')
def _ease(k, t):
    e, d = _how(k)
    if e == 'Hold': return 0.0
    if e == 'Linear': return t
    def en(x):
        if e == 'Sine': return 1 - cos(x * pi / 2)
        if e == 'Quad': return x * x
        if e == 'Back': return x * x * (2.70158 * x - 1.70158)
        if e == 'Expo': return 0.0 if x <= 0 else 2 ** (10 * x - 10)
        if e == 'Bounce':
            y = 1 - x
            for a, b, c in ((1 / 2.75, 0, 0), (2 / 2.75, 1.5, .75), (2.5 / 2.75, 2.25, .9375), (9, 2.625, .984375)):
                if y < a: return 1 - (7.5625 * (y - b / 2.75) ** 2 + c)
        if e == 'Elastic': return 0.0 if x <= 0 else 1.0 if x >= 1 else -(2 ** (10 * x - 10)) * sin((x * 10 - 10.75) * 2 * pi / 3)
        return x ** 3
    return en(t) if d == 'In' else 1 - en(1 - t) if d == 'Out' else en(2 * t) / 2 if t < .5 else 1 - en(2 - 2 * t) / 2

# ---------------------------------------------------------------- Objects
class _VG:
    def __init__(self, n, i, o): self.name, self.index, self._o, self._w = n, i, o, {}; self.lock_weight = False
    def add(self, index, weight, type='REPLACE'): self._w.update((i, weight) for i in index)
    def remove(self, index): [self._w.pop(i, None) for i in index]
    def weight(self, i): return self._w[i]
class _VGs(_Named):
    def new(self, name='Group'): g = _VG(self._uni(name), len(self), None); self.append(g); return g
    active = property(lambda s: s[-1] if s else None)
class _Cons(_Named):
    def new(self, type): c = _Loose(type=type, name=type.title().replace('_', ' '), target=None, influence=1.0, mute=False, track_axis='TRACK_Z' if type != 'DAMPED_TRACK' else 'TRACK_Y', up_axis='UP_Y'); self.append(c); return c
    def remove(self, c): self[:] = [x for x in self if x is not c]
class _Slot:
    def __init__(self, o, i): self._o, self._i = o, i
    link = 'DATA'
    @property
    def material(self): return self._o.data.materials[self._i]
    @material.setter
    def material(self, m): self._o.data.materials[self._i] = m
    name = property(lambda s: s.material.name if s.material else '')
class Object(_ID):
    def __init__(self, object_data=None):
        d = self.__dict__; d['_loc'], d['_sc'], d['_eul'], d['_quat'], d['_aa'] = Vector((0, 0, 0)), Vector((1, 1, 1)), Euler(), Quaternion(), [0.0, 0.0, 1.0, 0.0]; d['_pi'] = Matrix(); d['_par'] = None; d['data'] = object_data
        self.rotation_mode = 'XYZ'; self.modifiers = _Mods(); self.constraints = _Cons(); self.vertex_groups = _VGs(); self.hide_viewport = self.hide_render = self.hide_select = False; self._hid = False; self._sel = False; self._colls = []; self._id = None; self._soft = False; self.display_type = 'TEXTURED'; self.empty_display_type = 'PLAIN_AXES'; self.empty_display_size = 1.0; self.pass_index = 0; self.parent_type = 'OBJECT'; self._smooth = None; self.color = [1, 1, 1, 1]; self.show_name = self.show_in_front = self.show_wire = False; self.track_axis = 'POS_Y'; self.instance_type = 'NONE'; self.instance_collection = None; self.active_material_index = 0; self.cycles = _Loose(); self.visible_shadow = True; self.game = _Loose(); self._keys0 = 0; self.rigid_body = None; self.pose = None; self.delta_location = Vector((0, 0, 0))
    type = property(lambda s: 'EMPTY' if s.data is None else 'LIGHT' if isinstance(s.data, Light) else 'CAMERA' if isinstance(s.data, Camera) else s.data.type)
    location = property(lambda s: s._loc, lambda s, v: s._loc._d.__setitem__(slice(0, 3), Vector(v).to_3d()._d)); scale = property(lambda s: s._sc, lambda s, v: s._sc._d.__setitem__(slice(0, 3), Vector((v, v, v) if isinstance(v, (int, float)) else v).to_3d()._d))
    @property
    def rotation_euler(self): return self._eul
    @rotation_euler.setter
    def rotation_euler(self, v): self._eul._d[:] = [float(x) for x in v]
    @property
    def rotation_quaternion(self): return self._quat
    @rotation_quaternion.setter
    def rotation_quaternion(self, v): self._quat._d[:] = [float(x) for x in v]
    rotation_axis_angle = property(lambda s: s._aa, lambda s, v: s._aa.__setitem__(slice(0, 4), list(v)))
    def _q(self): return self._quat.to_matrix() if self.rotation_mode == 'QUATERNION' else Quaternion(self._aa[1:], self._aa[0]).to_matrix() if self.rotation_mode == 'AXIS_ANGLE' else Euler(self._eul, self.rotation_mode).to_matrix()
    @property
    def matrix_basis(self): return Matrix.LocRotScale(self._loc, self._q(), self._sc)
    @matrix_basis.setter
    def matrix_basis(self, m):
        l, q, s = m.to_4x4().decompose(); self.location, self.scale = l, s
        if self.rotation_mode == 'QUATERNION': self.rotation_quaternion = q
        elif self.rotation_mode == 'AXIS_ANGLE': a, t = q.to_axis_angle(); self._aa[:] = [t, *a]
        else: self.rotation_euler = q.to_euler(self.rotation_mode)
    matrix_parent_inverse = property(lambda s: s._pi, lambda s, m: s.__dict__.__setitem__('_pi', m.copy()))
    @property
    def matrix_local(self): return self._pi @ self.matrix_basis if self._par else self.matrix_basis
    @matrix_local.setter
    def matrix_local(self, m): self.matrix_basis = self._pi.inverted_safe() @ m if self._par else m
    def _aimed(self, w):
        for c in self.constraints:
            t = c.target
            if t is None or c.mute: continue
            if c.type in ('TRACK_TO', 'DAMPED_TRACK', 'LOCKED_TRACK'):
                d = t.matrix_world.to_translation() - w.to_translation()
                if d.length > 1e-6: a = c.track_axis.replace('TRACK_', '').replace('NEGATIVE_', '-'); w = Matrix.LocRotScale(w.to_translation(), d.to_track_quat(a, c.up_axis[-1] if c.up_axis[-1] != a[-1] else 'XYZ'[('XYZ'.index(a[-1]) + 1) % 3]), w.to_scale())
            elif c.type == 'COPY_LOCATION': w = w.copy(); w.translation = t.matrix_world.to_translation()
            elif c.type == 'COPY_ROTATION': w = Matrix.LocRotScale(w.to_translation(), t.matrix_world.to_quaternion(), w.to_scale())
            elif c.type in ('CHILD_OF', 'COPY_TRANSFORMS'): w = t.matrix_world @ w if c.type == 'CHILD_OF' else t.matrix_world
            else: _note('The %s constraint has no effect' % c.type)
        return w
    @property
    def matrix_world(self): m = self._par.matrix_world @ self.matrix_local if self._par else self.matrix_basis; return self._aimed(m) if self.constraints else m
    @matrix_world.setter
    def matrix_world(self, m): self.matrix_local = self._par.matrix_world.inverted_safe() @ m if self._par else m
    @property
    def parent(self): return self._par
    @parent.setter
    def parent(self, p):
        q = p
        while q is not None:
            if q is self: raise RuntimeError('%s cannot be its own parent' % self.name)
            q = q._par
        self.__dict__['_par'] = p
    children = property(lambda s: [o for o in data.objects if o._par is s])
    @property
    def children_recursive(self): r = []; [r.extend([c] + c.children_recursive) for c in self.children]; return r
    material_slots = property(lambda s: _Named(_Slot(s, i) for i in range(len(getattr(s.data, 'materials', ())))))
    @property
    def active_material(self): m = getattr(self.data, 'materials', None); return m[min(self.active_material_index, len(m) - 1)] if m else None
    @active_material.setter
    def active_material(self, v):
        m = self.data.materials
        if m: m[min(self.active_material_index, len(m) - 1)] = v
        else: m.append(v)
    active_material_slot = None
    def select_set(self, v, view_layer=None): self._sel = bool(v)
    def select_get(self, view_layer=None): return self._sel
    def hide_set(self, v, view_layer=None): self._hid = bool(v)
    def hide_get(self, view_layer=None): return self._hid
    def visible_get(self, **k): return not (self._hid or self.hide_viewport)
    users_collection = property(lambda s: tuple(s._colls)); users_scene = property(lambda s: (context.scene,) if s._colls else ())
    mode = property(lambda s: context.mode_of(s))
    def _gone(self):
        for c in list(self._colls): c.objects.unlink(self)
        for o in data.objects:
            if o._par is self: w = o.matrix_world; o.parent = None; o.matrix_world = w
            for m in o.modifiers:
                if m.type == 'BOOLEAN' and m.object is self: m.object = None
        if context._active is self: context._active = None
    def copy(self):
        o = data.objects.new(self.name, self.data)
        for k in ('_loc', '_sc', '_eul', '_quat', '_pi'): o.__dict__[k] = self.__dict__[k].copy()
        o._aa[:] = self._aa; o.rotation_mode = self.rotation_mode; o.__dict__['_par'] = self._par; o._smooth = self._smooth; o.hide_viewport, o.hide_render, o._hid = self.hide_viewport, self.hide_render, self._hid; o.display_type = self.display_type; o._p.update(self._p)
        for m in self.modifiers: n = o.modifiers.new(m.name, m.type); n.__dict__.update({k: v.copy() if isinstance(v, (Vector, list)) else v for k, v in m.__dict__.items()})
        for c in self.constraints: n = o.constraints.new(c.type); n.__dict__.update(c.__dict__)
        if self.animation_data: o.animation_data_create().action = self.animation_data.action
        return o
    # ---- its shape
    def _bm(self):
        d = self.data
        return d._b().copy() if isinstance(d, Mesh) else d._bmesh() if isinstance(d, (Curve, MetaBall)) else bmesh.BMesh()
    def _evaluated_bm(self):
        b = self._bm()
        for m in self.modifiers:
            if m.show_viewport or m.show_render: b = _step(self, m, b)
        return b
    def evaluated_get(self, dg=None): return _Eval(self)
    def to_mesh(self, **k): m = Mesh(); m._start(None, self.name); m._bm = self._bm(); m.materials = _Slots(getattr(self.data, 'materials', ())); return m
    def to_mesh_clear(self): pass
    def _corners(self):
        l = list(self._evaluated_bm().verts)
        if not l: return (Vector((0, 0, 0)), Vector((0, 0, 0)))
        a, b = _bounds(l); return Vector(a), Vector(b)
    @property
    def bound_box(self): (a, b) = self._corners(); return [Vector((x, y, z)) for x, y, z in ((a.x, a.y, a.z), (a.x, a.y, b.z), (a.x, b.y, b.z), (a.x, b.y, a.z), (b.x, a.y, a.z), (b.x, a.y, b.z), (b.x, b.y, b.z), (b.x, b.y, a.z))]
    @property
    def dimensions(self): a, b = self._corners(); return _Dim(self, [(q - p) * abs(s) for p, q, s in zip(a, b, self._sc)])
    @dimensions.setter
    def dimensions(self, v):
        a, b = self._corners()
        for i in range(3):
            if b[i] - a[i] > 1e-9: self._sc[i] = float(v[i]) / (b[i] - a[i])
    def ray_cast(self, origin, direction, distance=1e9, depsgraph=None):
        from mathutils.bvhtree import BVHTree
        p, n, i, d = BVHTree.FromBMesh(self._evaluated_bm()).ray_cast(origin, direction, distance); return (p is not None, p or Vector(), n or Vector(), -1 if i is None else i)
    def closest_point_on_mesh(self, origin, distance=1e9, depsgraph=None):
        from mathutils.bvhtree import BVHTree
        p, n, i, d = BVHTree.FromBMesh(self._evaluated_bm()).find_nearest(origin, distance); return (p is not None, p or Vector(), n or Vector(), -1 if i is None else i)
    def shape_key_add(self, name='', from_mix=False): raise RuntimeError("Real has no shape keys. Animate the object or give it bones with real.rig")
    def convert_space(self, pose_bone=None, matrix=None, from_space='WORLD', to_space='WORLD'): return matrix
    def update_from_editmode(self): return True
    def shade_smooth(self): self.data.shade_smooth()
    # ---- its keys
    def _val(self, p): return {'location': self._loc, 'scale': self._sc, 'rotation_euler': self._eul, 'rotation_quaternion': self._quat, 'rotation_axis_angle': self._aa}.get(p)
    def keyframe_insert(self, data_path, index=-1, frame=None, group='', options=None, **k):
        v = self._val(data_path); frame = context.scene.frame_current if frame is None else frame
        if v is None: _note('Real can only animate location, rotation and scale, not %s' % data_path); return True
        a = self.animation_data_create(); a.action = a.action or data.actions.new(self.name + 'Action')
        for i in range(len(v)) if index < 0 else (index,): c = a.action.fcurves.find(data_path, index=i) or a.action.fcurves.new(data_path, index=i); c.keyframe_points.insert(frame, v[i])
        return True
    def keyframe_delete(self, data_path, index=-1, frame=None, group=''):
        for c in self.animation_data.action.fcurves if self.animation_data and self.animation_data.action else ():
            if c.data_path == data_path: c.keyframe_points[:] = [k for k in c.keyframe_points if k.co.x != frame]
        return True
    def driver_add(self, *a, **k): _note('Drivers have no effect. Use keyframes'); return _Loose()
    def _at(self, f):
        # The own matrix at a frame.
        if not (self.animation_data and self.animation_data.action): return self.matrix_basis
        o = {k: list(self._val(k)) for k in ('location', 'scale', 'rotation_euler', 'rotation_quaternion', 'rotation_axis_angle')}
        for c in self.animation_data.action.fcurves:
            if c.data_path in o: o[c.data_path][c.array_index] = c.evaluate(f)
        m = self.rotation_mode; r = Quaternion(o['rotation_quaternion']) if m == 'QUATERNION' else Quaternion(o['rotation_axis_angle'][1:], o['rotation_axis_angle'][0]) if m == 'AXIS_ANGLE' else Euler(o['rotation_euler'], m)
        return Matrix.LocRotScale(o['location'], r, o['scale'])
class _Dim(Vector):
    __slots__ = ('_o',)
    def __init__(self, o, d): Vector.__init__(self, d); object.__setattr__(self, '_o', o)
    def __setitem__(self, i, v): self._d[i] = float(v); self._o.dimensions = self._d
    x = property(lambda s: s._d[0], lambda s, v: s.__setitem__(0, v)); y = property(lambda s: s._d[1], lambda s, v: s.__setitem__(1, v)); z = property(lambda s: s._d[2], lambda s, v: s.__setitem__(2, v))
    def __setattr__(self, n, v): object.__setattr__(self, n, v)
class _Eval:
    # An object with its modifiers applied, for reading.
    def __init__(self, o): self.__dict__['original'] = o; self.__dict__['_m'] = None
    def __getattr__(self, n):
        if n == 'data': return self.to_mesh()
        return getattr(self.original, n)
    def to_mesh(self, **k):
        if self._m is None: m = Mesh(); m._start(None, self.original.name); m._bm = self.original._evaluated_bm(); m.materials = _Slots(getattr(self.original.data, 'materials', ())); self.__dict__['_m'] = m
        return self._m
    def to_mesh_clear(self): self.__dict__['_m'] = None

# ---------------------------------------------------------------- Collections, scene and context
_made, _shown = [], []
def _show(o):
    # Lets the user see a part as soon as it is there. Never gets in the way of the script.
    if not o._colls or o.type not in ('MESH', 'CURVE', 'FONT'): return
    try:
        l, q, s = o.matrix_world.decompose(); a = getattr(o.data, '_angle', None)
        _real.call('show', {'key': id(o), 'name': o.name, 'at': l, 'rot': q.to_euler('XYZ'), 'scale': s, 'mesh': o.data._raw() if o.type == 'MESH' else o._bm()._flat(), 'mats': [x._look() if x else {'name': 'Material', 'color': [.8, .8, .8, 1], 'metallic': 0, 'roughness': .5, 'emission': 0} for x in o.data.materials], 'angle': a if a is not None else o._smooth})
    except Exception: pass
def _watch(o):
    if not _real.call('live', None): return
    l = _made[:]; _made[:] = [o]
    for x in l: _show(x); _shown.append([x, x.matrix_world.copy()])
    # Parts are often put in place only after a few more were made.
    del _shown[:-24]
    for s in _shown:
        m = s[0].matrix_world
        if m != s[1]:
            s[1] = m.copy(); l, q, k = m.decompose(); _real.call('move', {'key': id(s[0]), 'at': l, 'rot': q.to_euler('XYZ'), 'scale': k})
class _Members:
    def __init__(self, c): self._c, self._l = c, []
    def link(self, o):
        if any(x is o for x in self._l): raise RuntimeError("Object '%s' already in collection '%s'" % (o.name, self._c.name))
        self._l.append(o)
        if isinstance(o, Object): o._colls.append(self._c); _watch(o)
    def unlink(self, o):
        self._l = [x for x in self._l if x is not o]
        if isinstance(o, Object): o._colls = [c for c in o._colls if c is not self._c]
    def __iter__(self): return iter(list(self._l))
    def __len__(self): return len(self._l)
    def __getitem__(self, k): return self._l[k] if isinstance(k, (int, slice)) else _Named(self._l)[k]
    def __contains__(self, k): return k in _Named(self._l)
    def get(self, n, d=None): return _Named(self._l).get(n, d)
    def keys(self): return [x.name for x in self._l]
    def values(self): return list(self._l)
    def items(self): return [(x.name, x) for x in self._l]
    # On the scene and the view layer
    @property
    def active(self): return context._active
    @active.setter
    def active(self, o): context._active = o
    @property
    def selected(self): return context.selected_objects
class Collection(_ID):
    def __init__(self): self.objects, self.children = _Members(self), _Members(self); self.hide_viewport = self.hide_render = False; self.color_tag = 'NONE'
    @property
    def all_objects(self): return list(self.objects) + [o for c in self.children for o in c.all_objects]
    children_recursive = property(lambda s: [x for c in s.children for x in [c] + c.children_recursive])
class _Every(_Members):
    # All objects in the scene, wherever they are linked.
    def __init__(self): self._c = None
    _l = property(lambda s: [o for o in data.objects if o._colls])
    def link(self, o): context.scene.collection.objects.link(o)
    def unlink(self, o): o._gone()
class Scene(_ID):
    def __init__(self):
        self.collection = Collection(); self.objects = _Every(); self.render = _Loose(fps=24, fps_base=1.0, resolution_x=1920, resolution_y=1080, engine='CYCLES', filepath=''); self.frame_start, self.frame_end, self.frame_current = 1, 250, 1; self._ended = False; self.camera = None; self.unit_settings = _Loose(system='METRIC', scale_length=1.0, length_unit='METERS'); self.tool_settings = _Loose(mesh_select_mode=(True, False, False)); self.cursor = _Loose(location=Vector((0, 0, 0)), rotation_euler=Euler()); self.world = None; self.cycles = _Loose(); self.eevee = _Loose(); self.view_settings = _Loose(); self.display_settings = _Loose(); self.display = _Loose(); self.gravity = Vector((0, 0, -9.81)); self.use_gravity = True; self.timeline_markers = _Loose(); self.sync_mode = ''; self.sequence_editor = None; self.rigidbody_world = None; self.view_layers = [None]
    def __setattr__(self, k, v):
        if k == 'frame_end': self.__dict__['_ended'] = '_ended' in self.__dict__
        self.__dict__[k] = v if k != 'name' else self.__dict__.get('_n'); 
        if k == 'name': _ID.name.fset(self, v)
    def frame_set(self, f, subframe=0.0):
        self.frame_current = f
        for o in data.objects:
            if o.animation_data and o.animation_data.action:
                for c in o.animation_data.action.fcurves:
                    v = o._val(c.data_path)
                    if v is not None: v[c.array_index] = c.evaluate(f + subframe)
    def ray_cast(self, depsgraph, origin, direction, distance=1e9):
        best = (False, Vector(), Vector(), -1, None, Matrix())
        for o in data.objects:
            if o._colls and o.type in ('MESH', 'CURVE', 'FONT', 'META') and o.visible_get():
                m = o.matrix_world; i = m.inverted_safe(); a = i @ Vector(origin); d = i.to_3x3() @ Vector(direction); h, p, n, k = o.ray_cast(a, d)
                if h: w = m @ p; l = (w - Vector(origin)).length
                if h and l <= distance: distance = l; best = (True, w, (i.transposed().to_3x3() @ n).normalized(), k, o, m)
        return best
    def update(self): pass
class _Layer:
    name = 'ViewLayer'; use_pass_z = False
    def __init__(self): self.objects = _Every(); self.layer_collection = _LayerColl(); self.active_layer_collection = self.layer_collection
    def update(self): pass
    depsgraph = property(lambda s: _Dep())
    cycles = eevee = _Loose()
class _LayerColl:
    exclude = hide_viewport = False
    def __init__(self, c=None): self._c = c
    collection = property(lambda s: s._c or context.scene.collection); name = property(lambda s: s.collection.name)
    @property
    def children(self): return _Named(_LayerColl(c) for c in self.collection.children)
class _Dep:
    objects = property(lambda s: [_Eval(o) for o in data.objects if o._colls]); object_instances = property(lambda s: [_Loose(object=_Eval(o), matrix_world=o.matrix_world, is_instance=False) for o in data.objects if o._colls])
    def update(self): pass
class _Override:
    def __init__(self, k): self.k = k
    def __enter__(self):
        self.was = (context._active, [o for o in data.objects if o._sel]); k = self.k; a = k.get('active_object') or k.get('object'); s = k.get('selected_objects') or k.get('selected_editable_objects')
        if a: context._active = a
        if s: [setattr(o, '_sel', any(o is x for x in s)) for o in data.objects]
        return context
    def __exit__(self, *a): context._active = self.was[0]; [setattr(o, '_sel', any(o is x for x in self.was[1])) for o in data.objects]; return False
class _Context:
    def __init__(self): self._active = None; self._mode = 'OBJECT'; self._tool = {'VERT'}; self.preferences = _Loose(addons={}, edit=_prefs); self.window = _Loose(); self.window_manager = _Loose(); self.screen = _Loose(areas=[]); self.area = _Loose(type='VIEW_3D', ui_type='VIEW_3D'); self.region = _Loose(); self.space_data = _Loose(); self.region_data = _Loose()
    @property
    def active_object(self): return self._active
    object = active_object
    selected_objects = property(lambda s: [o for o in data.objects if o._sel and o._colls]); selected_editable_objects = selected_objects; editable_objects = visible_objects = property(lambda s: [o for o in data.objects if o._colls])
    objects_in_mode = property(lambda s: [s._active] if s._mode != 'OBJECT' and s._active else [])
    mode = property(lambda s: {'EDIT': 'EDIT_' + (s._active.type if s._active else 'MESH')}.get(s._mode, s._mode))
    edit_object = property(lambda s: s._active if s._mode == 'EDIT' else None)
    def mode_of(self, o): return self._mode if o is self._active else 'OBJECT'
    collection = property(lambda s: s.view_layer.active_layer_collection.collection)
    layer_collection = property(lambda s: s.view_layer.layer_collection)
    tool_settings = property(lambda s: s.scene.tool_settings)
    def evaluated_depsgraph_get(self): return _Dep()
    def temp_override(self, **k): return _Override(k)
    def copy(self): return {'active_object': self._active, 'object': self._active, 'selected_objects': self.selected_objects}
_prefs = _Loose(keyframe_new_interpolation_type='BEZIER')
class World(_ID):
    def __init__(self): self.use_nodes = True; self.color = Color((.05, .05, .05)); self.node_tree = _Loose(nodes=_Nodes(), links=_Links()); n = self.node_tree.nodes.new('ShaderNodeBackground'); n.name = 'Background'; n.inputs['Color']._v = [.05, .05, .05, 1.0]; n.inputs['Strength']._v = 1.0; self.node_tree.nodes.new('ShaderNodeOutputWorld').name = 'World Output'; self.light_settings = _Loose(); self.mist_settings = _Loose()
class Texture(_ID):
    def __init__(self, type='CLOUDS'): self.type = type; self.noise_scale = 0.25; self.noise_depth = 2; self.intensity = self.contrast = 1.0
class _Data:
    def __init__(self):
        L = _List
        self.objects = L('objects', Object); self.meshes = L('meshes', Mesh); self.materials = L('materials', Material); self.curves = L('curves', Curve); self.lights = L('lights', Light); self.cameras = L('cameras', Camera); self.collections = L('collections', Collection); self.actions = L('actions', Action); self.metaballs = L('metaballs', MetaBall); self.lattices = L('lattices', Lattice); self.worlds = L('worlds', World); self.textures = L('textures', Texture); self.scenes = L('scenes', Scene); self.images = L('images', _noimage); self.node_groups = L('node_groups', _nogroup); self.armatures = L('armatures', _noarm); self.texts = L('texts', _Loose); self.fonts = L('fonts', _Loose); self.linestyles = L('linestyles', _Loose); self.particles = L('particles', _Loose); self.brushes = L('brushes', _Loose); self.libraries = _Loose(); self.shape_keys = L('shape_keys', _Loose); self.speakers = L('speakers', _Loose); self.filepath = ''; self.is_saved = False
    def orphans_purge(self, **k): pass
    def batch_remove(self, l): [x._home.remove(x) for x in l]
def _noimage(*a, **k): raise RuntimeError("Pictures can't be made in a script. Color the parts with materials, or use the texture settings of the build tool")
def _nogroup(*a, **k): raise RuntimeError("Real has no node groups or geometry nodes. Do the same with bmesh or modifiers")
def _noarm(*a, **k): raise RuntimeError("For bones, use real.rig(object, bones=[{'name': 'Thigh', 'from': [x, y, z], 'to': [x, y, z], 'parent': 'Hip'}]) and real.act for walking")
context = _Context(); data = _Data()
_scene = data.scenes.new('Scene'); _scene.collection._start(None, 'Scene Collection'); context.scene = _scene; context.view_layer = _Layer(); _scene.view_layers = _Named([context.view_layer]); _scene.world = data.worlds.new('World')
app = _Loose(version=(4, 2, 0), version_string='4.2.0', background=True, binary_path='', tempdir='/', handlers=_Loose(frame_change_pre=[], frame_change_post=[], load_post=[], depsgraph_update_post=[]))
class _Props:
    def __getattr__(self, n): return lambda *a, **k: k.get('default')
props = _Props()
class _Base:
    def report(self, t, s): print(s)
types = _Loose(Operator=_Base, Panel=type('Panel', (), {}), PropertyGroup=type('PropertyGroup', (), {}), Menu=type('Menu', (), {}), Object=Object, Mesh=Mesh, Material=Material, Curve=Curve, Collection=Collection, Scene=Scene, Light=Light, Camera=Camera, Context=_Context, Modifier=Modifier, Action=Action)
utils = _Loose(register_class=lambda c: None, unregister_class=lambda c: None)
path = _Loose(abspath=lambda p: p); msgbus = _Loose()

# ---------------------------------------------------------------- What is already in the scene
def _load():
    s = _real.call('start', None); by = {}; mats = {}
    for r in s['objects']:
        lamp = r['lamp']; soft = r['soft'] and not lamp
        if lamp: d = data.lights.new(r['name'], 'POINT' if lamp['kind'] == 'Point' else 'SPOT'); d.energy = lamp['power'] * 150; d.color = Color([c ** 2.2 for c in lamp['color']]); d.spot_size = radians(lamp['angle'])
        elif soft: d = None
        else:
            d = data.meshes.new(r['name']); d._src = r['id']; d._touched = False; d._angle = None
            for i, m in enumerate(r['mats']):
                k = repr(sorted((a, repr(b)) for a, b in m.items()))
                if k not in mats or m['tex']: mats[k] = x = data.materials.new(m['name']); _have_look(x, m, (r['id'], i)); x._was = (x._look(), {**{a: m[a] for a in ('name', 'color', 'metallic', 'roughness', 'emission')}, 'keep': (r['id'], i)})
                d.materials.append(mats[k])
        o = data.objects.new(r['name'], d); o._id, o._soft, o._keys0, o._lamp0 = r['id'], soft, r['keys'], lamp; o.location, o.rotation_euler, o.scale = r['at'], r['rot'], r['scale']; o._smooth = r['angle']; o.hide_viewport = not r['visible']; _scene.collection.objects.link(o); by[r['id']] = o; o._raw = r
        for m in r['mods']: o.modifiers.append(_from_real(m))
    for r in s['objects']:
        o = by[r['id']]; p = by.get(r['attach'])
        if p: w = o.matrix_world; o.__dict__['_par'] = p; o.matrix_parent_inverse = p.matrix_world.inverted_safe()
        for m in o.modifiers:
            if m.type == 'BOOLEAN' and m._native: m.object = by.get(m._native['Boolean']['target'])
    for o in data.objects: o._m0 = o.matrix_world
    _scene._len = s['length']; _scene._sun = None
def _from_real(r):
    k = r['m']; n, v = (k, {}) if isinstance(k, str) else next(iter(k.items())); t = {'Subsurf': 'SUBSURF', 'Mirror': 'MIRROR', 'Array': 'ARRAY', 'Solidify': 'SOLIDIFY', 'Bevel': 'BEVEL', 'Boolean': 'BOOLEAN', 'Decimate': 'DECIMATE', 'Smooth': 'SMOOTH', 'Displace': 'DISPLACE', 'Cast': 'CAST', 'Wireframe': 'WIREFRAME', 'Screw': 'SCREW', 'Triangulate': 'TRIANGULATE', 'Weld': 'WELD', 'Remesh': 'REMESH', 'SimpleDeform': 'SIMPLE_DEFORM', 'Skin': 'SKIN', 'RadialArray': 'ARRAY'}[n]
    m = Modifier(_MODNAMES.get(t, t.title()), t); m.show_viewport = r['on']
    for a, b in {'Subsurf': {'levels': 'levels'}, 'Mirror': {'axis': 'use_axis', 'merge': 'merge_threshold', 'clip': 'use_clip'}, 'Array': {'count': 'count'}, 'Solidify': {'thickness': 'thickness', 'offset': 'offset'}, 'Bevel': {'width': 'width', 'segs': 'segments'}, 'Decimate': {'ratio': 'ratio'}, 'Weld': {'dist': 'merge_threshold'}}.get(n, {}).items(): setattr(m, b, v[a])
    if n == 'Boolean': m.operation = v['op'].upper()
    m._made = _state(m); m._native = k; return m
def _state(m): return repr([(k, m.__dict__[k]) for k in _MODS[m.type] if k not in ('object',)])
_load()
