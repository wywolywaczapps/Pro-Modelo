# Blender's operators. They work on what is selected and active, like in Blender.
import bpy, bmesh, _real
from bpy import data, context, _note
from mathutils import Vector, Matrix, Euler
from math import pi, degrees, radians, cos, sin
_F, _C = {'FINISHED'}, {'CANCELLED'}

class _Group:
    def __init__(self, name): self._name = name
    def __getattr__(self, n):
        if n.startswith('__'): raise AttributeError(n)
        near = [k for k in self.__dict__ if any(p in k for p in n.split('_') if len(p) > 3)][:6]
        raise AttributeError("Real has no bpy.ops.%s.%s.%s" % (self._name, n, ' Similar: ' + ', '.join(near) if near else ' Use bmesh or bpy.data instead'))
class _Op:
    def __init__(self, f): self.f = f; self.__doc__ = f.__doc__
    def __call__(self, *a, **k): r = self.f(**k); return r if isinstance(r, set) else _F
    def poll(self, *a): return True
_groups = ('object', 'mesh', 'transform', 'curve', 'material', 'view3d', 'wm', 'outliner', 'anim', 'uv', 'collection', 'screen', 'render', 'export_scene', 'import_scene', 'ed', 'font', 'text', 'image', 'node', 'sculpt', 'armature', 'pose', 'preferences', 'scene', 'graph', 'action', 'surface', 'constraint', 'texture', 'world', 'particle', 'rigidbody', 'paint', 'nla', 'import_mesh', 'export_mesh', 'import_curve')
for _g in _groups: globals()[_g] = _Group(_g)
def _op(where):
    def d(f): setattr(globals()[where], f.__name__.lstrip('_'), _Op(f)); return f
    return d
def _quiet(where, *names):
    for n in names: setattr(globals()[where], n, _Op(lambda **k: _F))
_quiet('view3d', 'view_all', 'view_axis', 'view_selected', 'view_camera', 'snap_cursor_to_center', 'camera_to_view', 'camera_to_view_selected', 'localview', 'toggle_shading')
_quiet('wm', 'redraw_timer', 'save_as_mainfile', 'save_mainfile', 'read_homefile', 'context_set_enum', 'save_userpref')
_quiet('ed', 'undo_push', 'undo', 'flush_edits'); _quiet('outliner', 'orphans_purge', 'item_activate'); _quiet('screen', 'animation_play', 'frame_jump', 'animation_cancel'); _quiet('preferences', 'addon_enable', 'addon_disable'); _quiet('render', 'render', 'opengl', 'view_show'); _quiet('scene', 'new', 'view_layer_add', 'freestyle_lineset_add'); _quiet('export_scene', 'gltf', 'fbx', 'obj'); _quiet('sculpt', 'sculptmode_toggle'); _quiet('mesh', 'customdata_custom_splitnormals_clear', 'customdata_custom_splitnormals_add', 'mark_seam', 'uv_texture_add', 'vertex_color_add', 'select_axis')
_quiet('object', 'convert_to_proxy', 'vertex_group_assign', 'editmode_toggle_', 'visual_transform_apply', 'make_local', 'camera_fit')
def _go(**k): context.scene.frame_set(context.scene.frame_start if not k.get('end') else context.scene.frame_end); return _F
screen.frame_jump = _Op(_go)

# ---------------------------------------------------------------- Adding
def _place(o, location=(0, 0, 0), rotation=(0, 0, 0), scale=(1, 1, 1), align='WORLD', **k):
    for x in data.objects: x._sel = False
    context.collection.objects.link(o); o.location, o.rotation_euler = location, rotation; o._sel = True; context._active = o
    return o
def _shape(name, make, k):
    s = k.pop('scale', None); bad = set(k) - {'location', 'rotation', 'align', 'enter_editmode', 'calc_uvs'}
    if bad: raise TypeError('unknown setting ' + ', '.join(sorted(bad)))
    if context._mode == 'EDIT' and context._active and context._active.type == 'MESH':
        b = context._active.data._b(); _none(b); n = len(b.verts); make(b); m = Matrix.LocRotScale(k.get('location', (0, 0, 0)), Euler(k.get('rotation', (0, 0, 0))), s or (1, 1, 1)); m = context._active.matrix_world.inverted_safe() @ m
        for v in list(b.verts)[n:]: v.co = m @ v._co; v._sel = True
        _up(b); return
    me = data.meshes.new(name); make(me._bm)
    for x in list(me._bm.verts) + list(me._bm.edges) + list(me._bm.faces): x._sel = True
    o = data.objects.new(name, me); _place(o, **k)
    if s: me.transform(Matrix.Diagonal((*s, 1)))
    if k.get('enter_editmode'): context._mode = 'EDIT'
_cap = lambda t: {'cap_ends': t != 'NOTHING', 'cap_tris': t == 'TRIFAN'}
_op('mesh')(lambda **k: None)
@_op('mesh')
def primitive_cube_add(size=2.0, **k): _shape('Cube', lambda b: bmesh.ops.create_cube(b, size=size), k)
@_op('mesh')
def primitive_plane_add(size=2.0, **k): _shape('Plane', lambda b: bmesh.ops.create_grid(b, x_segments=1, y_segments=1, size=size / 2), k)
@_op('mesh')
def primitive_grid_add(x_subdivisions=10, y_subdivisions=10, size=2.0, **k): _shape('Grid', lambda b: bmesh.ops.create_grid(b, x_segments=x_subdivisions, y_segments=y_subdivisions, size=size / 2), k)
@_op('mesh')
def primitive_circle_add(vertices=32, radius=1.0, fill_type='NOTHING', **k): _shape('Circle', lambda b: bmesh.ops.create_circle(b, segments=vertices, radius=radius, **_cap(fill_type)), k)
@_op('mesh')
def primitive_cylinder_add(vertices=32, radius=1.0, depth=2.0, end_fill_type='NGON', **k): _shape('Cylinder', lambda b: bmesh.ops.create_cone(b, segments=vertices, radius1=radius, radius2=radius, depth=depth, **_cap(end_fill_type)), k)
@_op('mesh')
def primitive_cone_add(vertices=32, radius1=1.0, radius2=0.0, depth=2.0, end_fill_type='NGON', **k): _shape('Cone', lambda b: bmesh.ops.create_cone(b, segments=vertices, radius1=radius1, radius2=radius2, depth=depth, **_cap(end_fill_type)), k)
@_op('mesh')
def primitive_uv_sphere_add(segments=32, ring_count=16, radius=1.0, **k): _shape('Sphere', lambda b: bmesh.ops.create_uvsphere(b, u_segments=segments, v_segments=ring_count, radius=radius), k)
@_op('mesh')
def primitive_ico_sphere_add(subdivisions=2, radius=1.0, **k): _shape('Icosphere', lambda b: bmesh.ops.create_icosphere(b, subdivisions=subdivisions, radius=radius), k)
@_op('mesh')
def primitive_torus_add(major_segments=48, minor_segments=12, major_radius=1.0, minor_radius=0.25, mode='MAJOR_MINOR', abso_major_rad=1.25, abso_minor_rad=0.75, generate_uvs=True, **k):
    if mode == 'EXT_INT': major_radius, minor_radius = (abso_major_rad + abso_minor_rad) / 2, (abso_major_rad - abso_minor_rad) / 2
    def make(b):
        R = [[b.verts.new(((major_radius + minor_radius * cos(2 * pi * j / minor_segments)) * cos(2 * pi * i / major_segments), (major_radius + minor_radius * cos(2 * pi * j / minor_segments)) * sin(2 * pi * i / major_segments), minor_radius * sin(2 * pi * j / minor_segments))) for j in range(minor_segments)] for i in range(major_segments)]
        for i in range(major_segments):
            A, B = R[i], R[(i + 1) % major_segments]
            for j in range(minor_segments): q = (j + 1) % minor_segments; b.faces._make([A[j], B[j], B[q], A[q]])
    _shape('Torus', make, k)
@_op('mesh')
def primitive_monkey_add(**k): bmesh.ops.create_monkey(None)
@_op('object')
def add(type='EMPTY', **k): return empty_add(**k) if type == 'EMPTY' else primitive_plane_add(**k)
@_op('object')
def empty_add(type='PLAIN_AXES', radius=1.0, **k): _place(data.objects.new('Empty', None), **k)
@_op('object')
def light_add(type='POINT', radius=1.0, **k): _place(data.objects.new({'POINT': 'Point', 'SUN': 'Sun', 'SPOT': 'Spot', 'AREA': 'Area'}[type], data.lights.new(type.title(), type)), **k)
@_op('object')
def camera_add(**k): o = _place(data.objects.new('Camera', data.cameras.new('Camera')), **k); context.scene.camera = context.scene.camera or o
@_op('object')
def text_add(radius=1.0, **k): c = data.curves.new('Text', 'FONT'); c.size = radius; _place(data.objects.new('Text', c), **k)
@_op('object')
def metaball_add(type='BALL', radius=2.0, **k): m = data.metaballs.new('Mball'); e = m.elements.new(type); e.radius = radius; _place(data.objects.new('Mball', m), **k)
@_op('object')
def armature_add(**k): bpy._noarm()
@_op('object')
def lattice_add(radius=1.0, **k): o = _place(data.objects.new('Lattice', data.lattices.new('Lattice')), **k); s = k.get('scale'); o.scale = s if s else (radius, radius, radius)
def _curve(name, k, fill):
    c = data.curves.new(name, 'CURVE'); s = c.splines.new(fill['type']); fill['do'](s); s.use_cyclic_u = fill.get('cyclic', False); s.use_endpoint_u = fill.get('end', False); s.order_u = 4
    r = k.pop('radius', 1.0); sc = k.pop('scale', None)
    for p in s.points: p._co = Vector((p._co.x * r, p._co.y * r, p._co.z * r, p._co.w))
    for p in s.bezier_points: p.co, p.handle_left, p.handle_right = p._co * r, p._l * r, p._r * r
    o = _place(data.objects.new(name, c), **k)
    if k.get('enter_editmode'): context._mode = 'EDIT'
    return o
def _bz(l):
    def do(s):
        s.bezier_points.add(len(l) - 1)
        for p, (c, a, b) in zip(s.bezier_points, l): p.co, p.handle_left, p.handle_right = c, a, b; p.handle_left_type = p.handle_right_type = 'ALIGNED'
    return do
def _pt(l):
    def do(s):
        s.points.add(len(l) - 1)
        for p, c in zip(s.points, l): p.co = c
    return do
@_op('curve')
def primitive_bezier_curve_add(**k): _curve('BezierCurve', k, {'type': 'BEZIER', 'do': _bz([((-1, 0, 0), (-1.5, -.5, 0), (-.5, .5, 0)), ((1, 0, 0), (0, 0, 0), (2, 0, 0))])})
@_op('curve')
def primitive_bezier_circle_add(**k): h = .5522848; _curve('BezierCircle', k, {'type': 'BEZIER', 'cyclic': True, 'do': _bz([((-1, 0, 0), (-1, -h, 0), (-1, h, 0)), ((0, 1, 0), (-h, 1, 0), (h, 1, 0)), ((1, 0, 0), (1, h, 0), (1, -h, 0)), ((0, -1, 0), (h, -1, 0), (-h, -1, 0))])})
@_op('curve')
def primitive_nurbs_path_add(**k): _curve('NurbsPath', k, {'type': 'NURBS', 'end': True, 'do': _pt([(x, 0, 0) for x in (-2, -1, 0, 1, 2)])})
@_op('curve')
def primitive_nurbs_curve_add(**k): _curve('NurbsCurve', k, {'type': 'NURBS', 'do': _pt([(-1, 0, 0), (-.5, 1, 0), (.5, 1, 0), (1, 0, 0)])})
@_op('curve')
def primitive_nurbs_circle_add(**k): _curve('NurbsCircle', k, {'type': 'NURBS', 'cyclic': True, 'do': _pt([(0, -1, 0, 1), (1, -1, 0, .354), (1, 0, 0, 1), (1, 1, 0, .354), (0, 1, 0, 1), (-1, 1, 0, .354), (-1, 0, 0, 1), (-1, -1, 0, .354)])})
@_op('curve')
def handle_type_set(type='AUTOMATIC'):
    t = {'AUTOMATIC': 'AUTO', 'VECTOR': 'VECTOR', 'ALIGNED': 'ALIGNED', 'FREE_ALIGN': 'FREE'}.get(type, 'AUTO')
    for s in context._active.data.splines:
        for p in s.bezier_points: p.handle_left_type = p.handle_right_type = t
@_op('curve')
def cyclic_toggle(direction='CYCLIC_U'):
    for s in context._active.data.splines: s.use_cyclic_u = not s.use_cyclic_u
_quiet('curve', 'select_all', 'spline_type_set', 'smooth')
@_op('object')
def modifier_add(type='SUBSURF'): context._active.modifiers.new('', type)
@_op('object')
def modifier_remove(modifier=''): m = context._active.modifiers; m.remove(m[modifier])
@_op('object')
def modifier_move_to_index(modifier='', index=0): m = context._active.modifiers; m.move(m.find(modifier), index)
@_op('object')
def modifier_move_up(modifier=''): m = context._active.modifiers; i = m.find(modifier); m.move(i, max(0, i - 1))
@_op('object')
def modifier_move_down(modifier=''): m = context._active.modifiers; i = m.find(modifier); m.move(i, min(len(m) - 1, i + 1))
def _bake(o, b):
    me = o.data
    if not isinstance(me, bpy.Mesh): n = data.meshes.new(o.name); n.materials = bpy._Slots(me.materials); o.__dict__['data'] = me = n
    me._bm = b; me._src = None; me._cuts = []; me._touched = True
@_op('object')
def modifier_apply(modifier='', report=False, merge_customdata=True, single_user=False, **k):
    o = context._active
    if o is None: raise RuntimeError('Operator bpy.ops.object.modifier_apply.poll() failed, there is no active object')
    m = o.modifiers.get(modifier)
    if m is None: raise RuntimeError("%s has no modifier called '%s'. It has: %s" % (o.name, modifier, ', '.join(x.name for x in o.modifiers) or 'none'))
    b = bpy._step(o, m, o._bm()); _bake(o, b); o.modifiers.remove(m)
    if _real.call('live', None): bpy._show(o)
@_op('object')
def convert(target='MESH', keep_original=False, **k):
    for o in context.selected_objects or [context._active]:
        if o.type in ('MESH', 'CURVE', 'FONT', 'META'): _bake(o, o._evaluated_bm()); o.modifiers[:] = []
@_op('object')
def shade_smooth(use_auto_smooth=False, auto_smooth_angle=0.523, keep_sharp_edges=True):
    for o in context.selected_objects or [context._active]:
        if isinstance(o.data, bpy.Mesh): o.data.shade_smooth(); o.data._angle = degrees(auto_smooth_angle) if use_auto_smooth else o.data._angle
@_op('object')
def shade_smooth_by_angle(angle=0.523, keep_sharp_edges=True):
    for o in context.selected_objects or [context._active]:
        if isinstance(o.data, bpy.Mesh): o.data.shade_auto_smooth(angle)
@_op('object')
def shade_auto_smooth(angle=0.523, **k): shade_smooth_by_angle(angle)
@_op('object')
def shade_flat(**k): [o.data.shade_flat() for o in context.selected_objects if isinstance(o.data, bpy.Mesh)]

# ---------------------------------------------------------------- Selecting, joining, parenting
def _all(l, action):
    s = lambda x: action == 'SELECT' or action == 'INVERT' and not x._sel or action == 'TOGGLE' and not any(y._sel for y in l)
    r = [s(x) for x in l]
    for x, v in zip(l, r): x._sel = v
@_op('object')
def select_all(action='TOGGLE'): _all([o for o in data.objects if o._colls and not o._hid], action)
@_op('object')
def select_by_type(type='MESH', extend=False): [setattr(o, '_sel', o.type == type or extend and o._sel) for o in data.objects]
@_op('object')
def select_pattern(pattern='*', case_sensitive=False, extend=True):
    p = pattern.strip('*').lower()
    for o in data.objects: n = o.name.lower(); o._sel = (p in n if pattern[:1] == '*' else n.startswith(p) if pattern[-1:] == '*' else n == p) or extend and o._sel
@_op('object')
def delete(use_global=False, confirm=False): [data.objects.remove(o) for o in context.selected_objects]
@_op('object')
def mode_set(mode='OBJECT', toggle=False):
    if mode != 'OBJECT' and context._active is None: raise RuntimeError('Operator bpy.ops.object.mode_set.poll() failed, there is no active object')
    context._mode = mode
@_op('object')
def editmode_toggle(): context._mode = 'OBJECT' if context._mode == 'EDIT' else 'EDIT'
@_op('object')
def join():
    a = context._active; l = [o for o in context.selected_objects if o is not a and o.type in ('MESH', 'CURVE', 'FONT')]
    if a is None: raise RuntimeError('join needs an active object')
    if not isinstance(a.data, bpy.Mesh): _bake(a, a._bm())
    b = a.data._b(); i = a.matrix_world.inverted_safe()
    for o in l:
        # Blender drops the modifiers of the others. Here their result is kept, so nothing goes missing.
        c = o._evaluated_bm(); m = i @ o.matrix_world; c.transform(m); f = c._flat(); at = {}
        if m.is_negative: f['f'] = [x[::-1] for x in f['f']]; f.pop('uv', None)
        for k, x in enumerate(o.data.materials):
            if x not in a.data.materials: a.data.materials.append(x)
            at[k] = next(q for q, y in enumerate(a.data.materials) if y is x)
        f['m'] = [at.get(q, 0) for q in f['m']]; b._read(f); data.objects.remove(o)
@_op('object')
def duplicate(linked=False, mode='TRANSLATION'):
    was = context.selected_objects; new = {}
    for o in was:
        n = o.copy(); new[o] = n; n.data = o.data if linked or o.data is None or not hasattr(o.data, 'copy') else o.data.copy(); [c.objects.link(n) for c in o._colls]; o._sel = False; n._sel = True
    for o, n in new.items():
        if o._par in new: n.__dict__['_par'] = new[o._par]
    if context._active in new: context._active = new[context._active]
@_op('object')
def duplicate_move(OBJECT_OT_duplicate=None, TRANSFORM_OT_translate=None): duplicate(**(OBJECT_OT_duplicate or {})); translate(**(TRANSFORM_OT_translate or {}))
object.duplicate_move_linked = _Op(lambda OBJECT_OT_duplicate=None, TRANSFORM_OT_translate=None: (duplicate(linked=True), translate(**(TRANSFORM_OT_translate or {}))) and _F)
@_op('object')
def parent_set(type='OBJECT', keep_transform=False, **k):
    p = context._active
    for o in context.selected_objects:
        if o is not p: w = o.matrix_world; o.parent = p; o.matrix_parent_inverse = p.matrix_world.inverted_safe(); o.matrix_world = w
@_op('object')
def parent_clear(type='CLEAR'):
    for o in context.selected_objects: w = o.matrix_world; o.parent = None; o.matrix_parent_inverse = Matrix(); o.matrix_world = w if type == 'CLEAR_KEEP_TRANSFORM' else o.matrix_basis
@_op('object')
def transform_apply(location=True, rotation=True, scale=True, properties=True, isolate_users=False):
    for o in context.selected_objects or [context._active]:
        d = o.data
        if not hasattr(d, 'transform'): continue
        if sum(1 for x in data.objects if x.data is d) > 1: d = o.data = d.copy()
        L, R, S = o._loc.copy(), o._q(), o._sc.copy(); one = Vector((1, 1, 1)); m = Matrix.LocRotScale(L if location else None, R if rotation else None, S if scale else None); keep = Matrix.LocRotScale(None if location else L, None if rotation else R, None if scale else S)
        if rotation and not scale: m = R.to_4x4(); m = Matrix.Translation(L) @ m if location else m
        kids = [(c, c.matrix_world) for c in o.children]; w = o.matrix_basis; d.transform(keep.inverted_safe() @ w)
        if isinstance(d, bpy.Mesh) and (keep.inverted_safe() @ w).is_negative: d.flip_normals()
        o.matrix_basis = keep
        for c, x in kids: c.matrix_world = x
@_op('object')
def origin_set(type='ORIGIN_GEOMETRY', center='MEDIAN'):
    for o in context.selected_objects or [context._active]:
        d = o.data
        if not isinstance(d, bpy.Mesh):
            if type in ('ORIGIN_GEOMETRY', 'ORIGIN_CENTER_OF_MASS') and hasattr(d, 'transform') and d.splines: pts = [p[0] for s in d.splines for p in s._walk(d.resolution_u)]; c = sum(pts, Vector((0, 0, 0))) / len(pts)
            else: continue
        else:
            v = list(d._b().verts)
            if not v: continue
            if type == 'ORIGIN_CURSOR': c = o.matrix_world.inverted_safe() @ Vector(context.scene.cursor.location)
            elif center == 'BOUNDS': a, b = bpy._bounds(v); c = (Vector(a) + Vector(b)) / 2
            else: c = sum((x._co for x in v), Vector((0, 0, 0))) / len(v)
        kids = [(k, k.matrix_world) for k in o.children]; d.transform(Matrix.Translation(-c))
        if type != 'GEOMETRY_ORIGIN': o.location = o._loc + o._q() @ Vector([a * b for a, b in zip(c, o._sc)])
        for k, w in kids: k.matrix_world = w
@_op('object')
def material_slot_add(): context._active.data.materials.append(None)
@_op('object')
def material_slot_remove(): context._active.data.materials.pop(context._active.active_material_index)
@_op('object')
def material_slot_assign():
    for f in context._active.data._b().faces:
        if f._sel: f.material_index = context._active.active_material_index
@_op('object')
def make_links_data(type='OBDATA'):
    for o in context.selected_objects:
        if o is context._active: continue
        if type == 'OBDATA': o.data = context._active.data
        elif type == 'MATERIAL': o.data.materials = bpy._Slots(context._active.data.materials)
        elif type == 'MODIFIERS': o.modifiers[:] = context._active.copy().modifiers
@_op('object')
def make_single_user(type='', object=False, obdata=False, **k):
    for o in context.selected_objects: o.data = o.data.copy() if obdata and hasattr(o.data, 'copy') else o.data
@_op('object')
def location_clear(**k): [setattr(o, 'location', (0, 0, 0)) for o in context.selected_objects]
@_op('object')
def rotation_clear(**k): [setattr(o, 'rotation_euler', (0, 0, 0)) for o in context.selected_objects]
@_op('object')
def scale_clear(**k): [setattr(o, 'scale', (1, 1, 1)) for o in context.selected_objects]
@_op('object')
def hide_view_set(unselected=False): [o.hide_set(True) for o in context.selected_objects]
@_op('object')
def hide_view_clear(select=True): [o.hide_set(False) for o in data.objects]
@_op('object')
def voxel_remesh():
    o = context._active; m = bpy.Modifier('r', 'REMESH'); m.voxel_size = getattr(o.data, 'remesh_voxel_size', 0.1); _bake(o, bpy._step(o, m, o._bm()))
@_op('object')
def constraint_add(type=''): context._active.constraints.new(type)
@_op('object')
def move_to_collection(collection_index=0, is_new=False, new_collection_name=''):
    c = data.collections.new(new_collection_name) if is_new else data.collections[collection_index - 1]
    if is_new: context.scene.collection.children.link(c)
    for o in context.selected_objects: [k.objects.unlink(o) for k in list(o._colls)]; c.objects.link(o)
@_op('object')
def quick_smoke(**k): raise RuntimeError('For smoke, fire and magic use the effect op: real.effect(preset="Smoke", at=[0, 0, 0])')
quick_explode = quick_smoke; object.quick_explode = object.quick_smoke; object.quick_liquid = object.quick_smoke; object.particle_system_add = object.quick_smoke
@_op('collection')
def create(name='Collection'): c = data.collections.new(name); context.scene.collection.children.link(c); [c.objects.link(o) for o in context.selected_objects]
@_op('material')
def new(): m = data.materials.new('Material'); context._active.active_material = m if context._active else None
@_op('anim')
def keyframe_insert(type='LocRotScale', **k):
    for o in context.selected_objects:
        for p in (['location'] if 'Loc' in type else []) + ([{'QUATERNION': 'rotation_quaternion'}.get(o.rotation_mode, 'rotation_euler')] if 'Rot' in type else []) + (['scale'] if 'Scal' in type else []): o.keyframe_insert(p)
anim.keyframe_insert_menu = anim.keyframe_insert; anim.keyframe_insert_by_name = anim.keyframe_insert

# ---------------------------------------------------------------- Moving what is selected
def _lim(v, c): return [a if u else d for a, u, d in zip(v, c, (0, 0, 0))] if any(c) else v
def _targets():
    if context._mode == 'EDIT' and isinstance(context._active.data, bpy.Mesh): return [v for v in context._active.data._b().verts if v._sel], context._active.matrix_world.to_3x3()
    return None, None
def _mid(l): return sum(l, Vector((0, 0, 0))) / max(1, len(l))
def _prop(v, k, move):
    # Proportional editing: what is near comes along, less the further it is.
    if not k.get('use_proportional_edit'): return [(x, 1.0) for x in v]
    r = k.get('proportional_size', 1.0); all_ = list(context._active.data._b().verts); s = set(v); o = []
    for x in all_:
        d = 0.0 if x in s else min((x._co - y._co).length for y in v)
        if d < r: t = 1 - d / r; f = k.get('proportional_edit_falloff', 'SMOOTH'); o.append((x, 1.0 if x in s else 3 * t * t - 2 * t ** 3 if f == 'SMOOTH' else t if f == 'LINEAR' else (1 - (d / r) ** 2) ** .5 if f == 'SPHERE' else t * t if f == 'SHARP' else t * (2 - t)))
    return o
def _tops(l): s = set(l); return [o for o in l if not any(p in s for p in _ups(o))]
def _ups(o):
    while o._par: o = o._par; yield o
@_op('transform')
def translate(value=(0, 0, 0), constraint_axis=(False,) * 3, orient_type='GLOBAL', orient_matrix=None, **k):
    d = Vector(_lim(value, constraint_axis)); v, m = _targets()
    if orient_type == 'NORMAL' and v: n = _mid([f.normal for f in context._active.data._b().faces if f._sel] or [x.normal for x in v]).normalized(); d = m @ (n.to_track_quat('Z', 'Y') @ d)
    if v is None:
        for o in _tops(context.selected_objects): w = o.matrix_world; w.translation = w.to_translation() + d; o.matrix_world = w
    else:
        d = d if orient_type == 'LOCAL' else m.inverted_safe() @ d
        for x, f in _prop(v, k, None): x._co += d * f
@_op('transform')
def resize(value=(1, 1, 1), constraint_axis=(False,) * 3, center_override=None, orient_type='GLOBAL', **k):
    s = Vector([a if u else 1 for a, u in zip(value, constraint_axis)] if any(constraint_axis) else value); v, m = _targets()
    if v is None:
        l = _tops(context.selected_objects); c = Vector(center_override) if center_override else _mid([o.matrix_world.to_translation() for o in l])
        for o in l:
            w = o.matrix_world; t = c + (w.to_translation() - c) * s; q = Matrix.Diagonal(s) @ w.to_3x3()
            if len(l) == 1 and center_override is None: o.scale = o._sc * s; continue
            w = q.to_4x4(); w.translation = t; o.matrix_world = w
    elif v:
        w = context._active.matrix_world; c = w.inverted_safe() @ Vector(center_override) if center_override else _mid([x._co for x in v]); M = m.inverted_safe() @ Matrix.Diagonal(s) @ m if orient_type != 'LOCAL' else Matrix.Diagonal(s)
        for x, f in _prop(v, k, None): x.co = x._co.lerp(c + M @ (x._co - c), f)
@_op('transform')
def rotate(value=0.0, orient_axis='Z', constraint_axis=(False,) * 3, center_override=None, orient_type='GLOBAL', **k):
    v, m = _targets(); ax = 'XYZ'[list(constraint_axis).index(True)] if any(constraint_axis) else orient_axis; R = Matrix.Rotation(value, 3, ax)
    if v is None:
        l = _tops(context.selected_objects); c = Vector(center_override) if center_override else _mid([o.matrix_world.to_translation() for o in l])
        for o in l: w = o.matrix_world; q = (R @ w.to_3x3()).to_4x4(); q.translation = c + R @ (w.to_translation() - c); o.matrix_world = q
    elif v:
        c = context._active.matrix_world.inverted_safe() @ Vector(center_override) if center_override else _mid([x._co for x in v]); M = m.inverted_safe() @ R @ m
        for x, f in _prop(v, k, None): x.co = x._co.lerp(c + M @ (x._co - c), f)
@_op('transform')
def mirror(constraint_axis=(True, False, False), **k): resize(value=[-1 if u else 1 for u in constraint_axis], constraint_axis=constraint_axis)
@_op('transform')
def shrink_fatten(value=0.0, **k): v, m = _targets(); n = [(x, x.normal) for x in v]; [x._co.__iadd__(q * value) for x, q in n]
@_op('transform')
def tosphere(value=1.0, **k):
    v, m = _targets(); c = _mid([x._co for x in v]); r = sum((x._co - c).length for x in v) / max(1, len(v))
    for x in v: x.co = x._co.lerp(c + (x._co - c).normalized() * r, value)
@_op('transform')
def edge_crease(value=0.0, **k):
    for e in _bm().edges:
        if e._sel: e.crease = max(0.0, min(1.0, e.crease + value))
@_op('transform')
def edge_bevelweight(value=0.0, **k):
    for e in _bm().edges:
        if e._sel: e.bevel_weight = max(0.0, min(1.0, e.bevel_weight + value))
@_op('transform')
def edge_slide(value=0.0, **k):
    _note('edge_slide needs a mouse. Give loop_cut a slide instead')
@_op('transform')
def bend(value=0.0, **k): raise RuntimeError('Use a SIMPLE_DEFORM modifier with deform_method BEND')

# ---------------------------------------------------------------- Edit mode
def _bm():
    o = context._active
    if o is None or not isinstance(o.data, bpy.Mesh): raise RuntimeError('Operator bpy.ops.mesh needs an active mesh object')
    if context._mode != 'EDIT': raise RuntimeError("Operator bpy.ops.mesh poll() failed, context is incorrect. Call bpy.ops.object.mode_set(mode='EDIT') first")
    return o.data._b()
def _sel(b): return [v for v in b.verts if v._sel], [e for e in b.edges if e._sel], [f for f in b.faces if f._sel]
def _none(b):
    for l in (b.verts, b.edges, b.faces):
        for x in l: x._sel = False
def _up(b):
    # Edges and faces follow the vertices.
    for e in b.edges: e._sel = e.verts[0]._sel and e.verts[1]._sel
    for f in b.faces: f._sel = all(v._sel for v in f._v)
def _pick(b, l):
    _none(b)
    for x in l:
        if x.is_valid: x.select_set(True)
    if not any(isinstance(x, bmesh.BMFace) for x in l): _up(b)
def _kind():
    t = context.scene.tool_settings.mesh_select_mode; return 'FACE' if t[2] else 'EDGE' if t[1] else 'VERT'
@_op('mesh')
def select_mode(use_extend=False, use_expand=False, type='VERT', action='TOGGLE'): context.scene.tool_settings.mesh_select_mode = tuple(type == k for k in ('VERT', 'EDGE', 'FACE'))
@_op('mesh')
def select_all(action='TOGGLE'):
    b = _bm(); on = {'SELECT': True, 'DESELECT': False}.get(action)
    if action == 'INVERT':
        k = _kind(); l = list(b.faces if k == 'FACE' else b.edges if k == 'EDGE' else b.verts); keep = [x for x in l if not x._sel]; _pick(b, keep); return
    if on is None: on = not any(v._sel for v in b.verts)
    for l in (b.verts, b.edges, b.faces):
        for x in l: x._sel = on
@_op('mesh')
def select_more(use_face_step=True): b = _bm(); _pick(b, list({f: 1 for v in b.verts if v._sel for f in v.link_faces}))
@_op('mesh')
def select_less(use_face_step=True): b = _bm(); out = {v for f in b.faces if not f._sel for v in f._v}; _pick(b, [f for f in b.faces if f._sel and not any(v in out for v in f._v)])
@_op('mesh')
def select_linked(**k):
    b = _bm(); todo = [v for v in b.verts if v._sel]; seen = set(todo)
    while todo:
        for w in todo.pop()._e:
            if w not in seen: seen.add(w); todo.append(w)
    _pick(b, list(seen))
@_op('mesh')
def select_non_manifold(extend=True, use_wire=True, use_boundary=True, use_multi_face=True, use_non_contiguous=True, use_verts=True): b = _bm(); _pick(b, [e for e in b.edges if use_boundary and len(e._f) == 1 or use_wire and not e._f or use_multi_face and len(e._f) > 2])
@_op('mesh')
def select_face_by_sides(number=4, type='EQUAL', extend=True): b = _bm(); _pick(b, [f for f in b.faces if extend and f._sel or {'EQUAL': len(f._v) == number, 'LESS': len(f._v) < number, 'GREATER': len(f._v) > number, 'NOTEQUAL': len(f._v) != number}[type]])
@_op('mesh')
def edges_select_sharp(sharpness=0.523): b = _bm(); _pick(b, [e for e in b.edges if len(e._f) == 2 and e.calc_face_angle(0) > sharpness])
@_op('mesh')
def faces_select_linked_flat(sharpness=0.0175):
    b = _bm(); todo = [f for f in b.faces if f._sel]; seen = set(todo)
    while todo:
        f = todo.pop()
        for e in f.edges:
            for g in e._f:
                if g not in seen and f.normal.angle(g.normal, 0.0) <= sharpness: seen.add(g); todo.append(g)
    _pick(b, list(seen))
@_op('mesh')
def region_to_loop(): b = _bm(); f = {x for x in b.faces if x._sel}; _pick(b, [e for e in b.edges if sum(1 for g in e._f if g in f) == 1])
@_op('mesh')
def loop_multi_select(ring=False):
    b = _bm(); r = []
    for e in [e for e in b.edges if e._sel]:
        for a, c in b._run('ring' if ring else 'loop', [e]): k = b.verts[a]._e.get(b.verts[c]); r.append(k) if k else None
    _pick(b, r)
@_op('mesh')
def select_random(ratio=0.5, seed=0, action='SELECT'):
    import random; g = random.Random(seed); b = _bm(); k = _kind(); _pick(b, [x for x in (b.faces if k == 'FACE' else b.edges if k == 'EDGE' else b.verts) if g.random() < ratio])
@_op('mesh')
def hide(unselected=False): pass
@_op('mesh')
def reveal(select=True): pass
def _region(l=None):
    b = _bm(); v, e, f = _sel(b); r = bmesh.ops.extrude_face_region(b, geom=f or e or v); g = r['geom']; n = [x for x in g if isinstance(x, bmesh.BMFace)] if f else [x for x in g if isinstance(x, bmesh.BMVert)]; nor = _mid([x.normal for x in f]).normalized() if f else None
    _pick(b, n); return b, nor
def _after(TRANSFORM_OT_translate, nor):
    k = dict(TRANSFORM_OT_translate or {})
    if k: translate(**k)
@_op('mesh')
def extrude_region_move(MESH_OT_extrude_region=None, TRANSFORM_OT_translate=None): _after(TRANSFORM_OT_translate, _region()[1])
extrude_context_move = extrude_region_move; mesh.extrude_context_move = mesh.extrude_region_move
@_op('mesh')
def extrude_region(**k): _region()
@_op('mesh')
def extrude_edges_move(MESH_OT_extrude_edges_indiv=None, TRANSFORM_OT_translate=None):
    b = _bm(); r = bmesh.ops.extrude_edge_only(b, edges=[e for e in b.edges if e._sel]); _pick(b, [x for x in r['geom'] if isinstance(x, bmesh.BMVert)]); _after(TRANSFORM_OT_translate, None)
@_op('mesh')
def extrude_vertices_move(MESH_OT_extrude_verts_indiv=None, TRANSFORM_OT_translate=None): b = _bm(); r = bmesh.ops.extrude_vert_indiv(b, verts=[v for v in b.verts if v._sel]); _pick(b, r['verts']); _after(TRANSFORM_OT_translate, None)
@_op('mesh')
def extrude_region_shrink_fatten(MESH_OT_extrude_region=None, TRANSFORM_OT_shrink_fatten=None): _region(); shrink_fatten(value=-(TRANSFORM_OT_shrink_fatten or {}).get('value', 0.0) * -1)
@_op('mesh')
def extrude_faces_move(MESH_OT_extrude_faces_indiv=None, TRANSFORM_OT_shrink_fatten=None):
    b = _bm(); v = (TRANSFORM_OT_shrink_fatten or {}).get('value', 0.0); r = bmesh.ops.extrude_discrete_faces(b, faces=[f for f in b.faces if f._sel])['faces']
    for f in r: d = f.normal * v; [x._co.__iadd__(d) for x in f._v]
    _pick(b, r)
@_op('mesh')
def extrude_repeat(steps=10, offset=(0, 0, 0), **k):
    for _ in range(steps): _region(); translate(value=offset)
@_op('mesh')
def inset(thickness=0.0, depth=0.0, use_boundary=True, use_individual=False, use_outset=False, use_even_offset=True, **k): b = _bm(); f = [x for x in b.faces if x._sel]; (bmesh.ops.inset_individual if use_individual else bmesh.ops.inset_region)(b, faces=f, thickness=thickness, depth=depth, use_even_offset=use_even_offset); _pick(b, b._inner)
@_op('mesh')
def bevel(offset=0.0, segments=1, profile=0.5, affect='EDGES', offset_type='OFFSET', offset_pct=0.0, clamp_overlap=False, vertex_only=False, **k):
    b = _bm(); v, e, f = _sel(b); r = bmesh.ops.bevel(b, geom=v if affect == 'VERTICES' or vertex_only else e, offset=offset, segments=segments, profile=profile, affect='VERTICES' if vertex_only else affect, clamp_overlap=clamp_overlap); _pick(b, r['faces'])
@_op('mesh')
def subdivide(number_cuts=1, smoothness=0.0, ngon=True, fractal=0.0, seed=0, **k): b = _bm(); e = [x for x in b.edges if x._sel]; r = bmesh.ops.subdivide_edges(b, edges=e, cuts=number_cuts, smooth=smoothness, fractal=fractal, seed=seed); [v.__setattr__('_sel', True) for v in r['geom'] if v.is_valid and isinstance(v, bmesh.BMVert)]; _up(b)
@_op('mesh')
def loopcut_slide(MESH_OT_loopcut=None, TRANSFORM_OT_edge_slide=None):
    k = dict(MESH_OT_loopcut or {}); i = k.get('edge_index', 0); b = _bm(); r = b._run('loop_cut', [b.edges[i]], count=k.get('number_cuts', 1), slide=(TRANSFORM_OT_edge_slide or {}).get('value', 0.0)); _pick(b, r['edges'] or r['verts'])
@_op('mesh')
def loopcut(number_cuts=1, edge_index=0, **k): loopcut_slide({'number_cuts': number_cuts, 'edge_index': edge_index})
@_op('mesh')
def bisect(plane_co=(0, 0, 0), plane_no=(0, 0, 1), use_fill=False, clear_inner=False, clear_outer=False, **k):
    b = _bm(); i = context._active.matrix_world.inverted_safe(); c, n = i @ Vector(plane_co), (context._active.matrix_world.to_3x3().transposed() @ Vector(plane_no)).normalized(); r = bmesh.ops.bisect_plane(b, plane_co=c, plane_no=n, clear_inner=clear_inner, clear_outer=clear_outer)['geom_cut']; e = [x for x in r if isinstance(x, bmesh.BMEdge)]
    if use_fill and e: b._run('fill_holes', ())
    _pick(b, [x for x in r if x.is_valid])
@_op('mesh')
def delete(type='VERT'): b = _bm(); v, e, f = _sel(b); bmesh.ops.delete(b, geom={'VERT': v, 'EDGE': e, 'FACE': f, 'EDGE_FACE': e + f, 'ONLY_FACE': f}[type], context={'VERT': 'VERTS', 'EDGE': 'EDGES', 'FACE': 'FACES', 'EDGE_FACE': 'EDGES_FACES', 'ONLY_FACE': 'FACES_ONLY'}[type]); _none(b)
@_op('mesh')
def dissolve_faces(use_verts=False): b = _bm(); bmesh.ops.dissolve_faces(b, faces=_sel(b)[2])
@_op('mesh')
def dissolve_edges(**k): b = _bm(); bmesh.ops.dissolve_edges(b, edges=_sel(b)[1])
@_op('mesh')
def dissolve_verts(**k): b = _bm(); bmesh.ops.dissolve_verts(b, verts=_sel(b)[0])
@_op('mesh')
def dissolve_limited(angle_limit=0.0873, **k): b = _bm(); v, e, f = _sel(b); bmesh.ops.dissolve_limit(b, angle_limit=angle_limit, verts=v, edges=e)
@_op('mesh')
def remove_doubles(threshold=1e-4, use_unselected=False, **k): b = _bm(); bmesh.ops.remove_doubles(b, verts=_sel(b)[0], dist=threshold); _up(b)
@_op('mesh')
def merge(type='CENTER', uvs=False): b = _bm(); v = _sel(b)[0]; bmesh.ops.pointmerge(b, verts=v, merge_co=v[0]._co.copy() if type == 'FIRST' else v[-1]._co.copy() if type == 'LAST' else _mid([x._co for x in v]))
@_op('mesh')
def normals_make_consistent(inside=False): b = _bm(); b._run('normals', [f for f in b.faces if f._sel], inside=inside)
@_op('mesh')
def flip_normals(**k): [f.normal_flip() for f in _bm().faces if f._sel]
@_op('mesh')
def edge_face_add(): b = _bm(); v, e, f = _sel(b); r = bmesh.ops.contextual_create(b, geom=e if len(e) >= 3 else v); _pick(b, r['faces'] or r['edges'])
@_op('mesh')
def fill(use_beauty=True): b = _bm(); r = bmesh.ops.contextual_create(b, geom=_sel(b)[1]); _pick(b, r['faces'])
@_op('mesh')
def fill_grid(span=1, offset=0, use_interp_simple=False): b = _bm(); _pick(b, bmesh.ops.grid_fill(b, edges=_sel(b)[1])['faces'])
@_op('mesh')
def fill_holes(sides=4): _bm()._run('fill_holes', ())
@_op('mesh')
def bridge_edge_loops(type='SINGLE', number_cuts=0, twist_offset=0, **k): b = _bm(); r = b._run('bridge', _sel(b)[1], count=number_cuts + 1, twist=twist_offset); _pick(b, r['new_faces'])
@_op('mesh')
def quads_convert_to_tris(**k): b = _bm(); _pick(b, bmesh.ops.triangulate(b, faces=_sel(b)[2])['faces'])
@_op('mesh')
def tris_convert_to_quads(face_threshold=0.698, shape_threshold=0.698, **k): b = _bm(); bmesh.ops.join_triangles(b, faces=_sel(b)[2], angle_face_threshold=face_threshold)
@_op('mesh')
def poke(offset=0.0, **k): b = _bm(); _pick(b, bmesh.ops.poke(b, faces=_sel(b)[2], offset=offset)['faces'])
@_op('mesh')
def vertices_smooth(factor=0.0, repeat=1, wait_for_input=False, **k): b = _bm(); [bmesh.ops.smooth_vert(b, verts=_sel(b)[0], factor=factor or 0.5) for _ in range(repeat)]
@_op('mesh')
def faces_shade_smooth(): [setattr(f, '_smooth', True) for f in _bm().faces if f._sel]
@_op('mesh')
def faces_shade_flat(): [setattr(f, '_smooth', False) for f in _bm().faces if f._sel]
@_op('mesh')
def mark_sharp(clear=False, use_verts=False): [setattr(e, '_smooth', clear) for e in _bm().edges if e._sel]
@_op('mesh')
def duplicate(mode=1): b = _bm(); v, e, f = _sel(b); _pick(b, bmesh.ops.duplicate(b, geom=v + e + f)['geom'])
@_op('mesh')
def duplicate_move(MESH_OT_duplicate=None, TRANSFORM_OT_translate=None): duplicate_mesh(); translate(**(TRANSFORM_OT_translate or {}))
duplicate_mesh = mesh.duplicate
@_op('mesh')
def split(): b = _bm(); v, e, f = _sel(b); _pick(b, bmesh.ops.split(b, geom=f)['geom'])
@_op('mesh')
def edge_split(type='EDGE'): b = _bm(); bmesh.ops.split_edges(b, edges=_sel(b)[1])
@_op('mesh')
def separate(type='SELECTED'):
    o = context._active; b = _bm() if type == 'SELECTED' else o.data._b(); parts = []
    if type == 'SELECTED': parts = [[f for f in b.faces if f._sel]]
    elif type == 'MATERIAL': d = {}; [d.setdefault(f.material_index, []).append(f) for f in b.faces]; parts = list(d.values())[1:]
    else:
        left = dict.fromkeys(b.faces)
        while left:
            todo = [next(iter(left))]; left.pop(todo[0]); g = []
            while todo:
                f = todo.pop(); g.append(f)
                for v in f._v:
                    for q in v.link_faces:
                        if q in left: left.pop(q); todo.append(q)
            parts.append(g)
        parts = parts[1:]
    for p in parts:
        if not p: continue
        c = bmesh.BMesh(); bmesh.ops.duplicate(b, geom=p, dest=c); bmesh.ops.delete(b, geom=p, context='FACES'); n = o.copy(); m = data.meshes.new(o.data.name); m._bm = c; m.materials = bpy._Slots(o.data.materials); m._angle = o.data._angle; n.data = m; n._sel = True; [k.objects.link(n) for k in o._colls]
@_op('mesh')
def solidify(thickness=0.01): b = _bm(); bmesh.ops.solidify(b, geom=_sel(b)[2], thickness=thickness)
@_op('mesh')
def wireframe(thickness=0.01, **k): b = _bm(); bmesh.ops.wireframe(b, faces=_sel(b)[2], thickness=thickness)
@_op('mesh')
def convex_hull(**k): b = _bm(); bmesh.ops.convex_hull(b, input=_sel(b)[0])
@_op('mesh')
def symmetrize(direction='NEGATIVE_X', threshold=1e-4): b = _bm(); bmesh.ops.symmetrize(b, input=[], direction=('-' if direction[0] == 'N' else '') + direction[-1], dist=threshold)
@_op('mesh')
def spin(steps=12, dupli=False, angle=1.5708, center=(0, 0, 0), axis=(0, 0, 1), **k): b = _bm(); v, e, f = _sel(b); i = context._active.matrix_world.inverted_safe(); r = bmesh.ops.spin(b, geom=v + e + f, cent=i @ Vector(center), axis=i.to_3x3() @ Vector(axis), angle=angle, steps=steps, use_duplicate=dupli); _pick(b, r['geom_last'])
@_op('mesh')
def screw(steps=9, turns=1, center=(0, 0, 0), axis=(0, 0, 1), **k): b = _bm(); v, e, f = _sel(b); bmesh.ops.spin(b, geom=v + e + f, cent=center, axis=axis, angle=2 * pi * turns, steps=steps * turns)
@_op('mesh')
def vert_connect_path(): b = _bm(); bmesh.ops.connect_verts(b, verts=_sel(b)[0])
mesh.vert_connect = mesh.vert_connect_path
@_op('mesh')
def intersect_boolean(operation='DIFFERENCE', **k): raise RuntimeError('Use a BOOLEAN modifier with a second object')
@_op('mesh')
def delete_loose(use_verts=True, use_edges=True, use_faces=False):
    b = _bm(); [b.edges.remove(e) for e in b.edges if use_edges and not e._f]; [b.verts.remove(v) for v in b.verts if use_verts and not v._e]
@_op('mesh')
def dissolve_degenerate(threshold=1e-4): b = _bm(); bmesh.ops.remove_doubles(b, verts=list(b.verts), dist=threshold)
@_op('mesh')
def knife_project(**k): raise RuntimeError('The knife needs a mouse. Use bmesh.ops.bisect_plane or a BOOLEAN modifier')
def _uv(how, **k):
    o = context._active; b = o.data._b(); b.loops.layers.uv.verify(); b._run('uv', [f for f in b.faces if f._sel] if context._mode == 'EDIT' else (), how=how, **k)
@_op('uv')
def smart_project(angle_limit=1.15, island_margin=0.0, **k): _uv('smart', angle=degrees(angle_limit) if angle_limit < 6.3 else angle_limit, margin=max(0.01, island_margin))
@_op('uv')
def unwrap(method='', margin=0.001, **k): _uv('smart')
@_op('uv')
def cube_project(cube_size=1.0, **k): _uv('cube', scale=cube_size)
@_op('uv')
def cylinder_project(**k): _uv('round')
@_op('uv')
def sphere_project(**k): _uv('sphere')
_quiet('uv', 'select_all', 'pack_islands', 'average_islands_scale', 'follow_active_quads')
