# Runs after the script: turns Blender's scene into Real's.
def END():
    import bmesh, real
    from bpy import _note, _notes, data, context
    from math import degrees, sqrt
    from mathutils import Matrix, Vector
    S = context.scene; meshes, seen, out, key = [], {}, [], {}
    cut = {}; users = {}
    for o in data.objects:
        key[id(o)] = len(key) + 1
        if o.data is not None: users[id(o.data)] = users.get(id(o.data), 0) + 1
        for m in o.modifiers:
            if m.type == 'BOOLEAN' and m.object: cut[id(m.object)] = 1
    live = [o for o in data.objects if o._colls or id(o) in cut]
    for o in data.objects:
        if not o._colls and id(o) not in cut and o.type != 'CAMERA': _note('%s was never linked to a collection, so it is not in the scene' % o.name)
    for o in live:
        if any(c.hide_viewport or c.hide_render for c in o._colls): o._hid = True
    parents = {id(o._par) for o in live if o._par}
    moves = lambda o: bool(o.animation_data and o.animation_data.action and any(c.keyframe_points and o._val(c.data_path) is not None for c in o.animation_data.action.fcurves))
    fps = float(S.render.fps) if isinstance(S.render.fps, (int, float)) else 24.0; F0 = min([S.frame_start] + [k.co.x for o in live if moves(o) for c in o.animation_data.action.fcurves for k in c.keyframe_points]); last = 0
    if any(moves(o) for o in live): S.frame_set(S.frame_start)
    for o in live:
        t = o.type; new = o._id is None; e = {'id': o._id, 'key': key[id(o)], 'name': o.name, 'visible': not (o.hide_viewport or o.hide_render or o._hid or id(o) in cut and o.display_type in ('WIRE', 'BOUNDS')) and bool(o._colls)}
        if t == 'CAMERA':
            _note('Cameras are left out. Real shows the scene from your own view'); continue
        if t == 'LATTICE': continue
        if t == 'LIGHT' and o.data.type == 'SUN': _note("Sun lights are left out. Real has its own sun: use real.lighting(time=17.5)"); continue
        if t == 'EMPTY' and new and id(o) not in parents: continue
        w = o.matrix_world; e['attach'] = key[id(o._par)] if o._par and not (o._par.type in ('CAMERA', 'LATTICE') or o._par.type == 'LIGHT' and o._par.data.type == 'SUN') else None
        B = None; r = getattr(o, '_raw', None); same = r and o._m0 == w
        l, q, s = w.decompose()
        if same: e['at'], e['rot'], e['scale'] = r['at'], r['rot'], r['scale']
        else: e['at'], e['rot'], e['scale'] = l, q.to_euler('XYZ'), s
        shape = t in ('MESH', 'CURVE', 'FONT', 'META')
        if shape:
            me = o.data; mesh = t == 'MESH'; mods = [m for m in o.modifiers if m.show_viewport or m.show_render]; keep = []
            # Everything up to the last modifier that Real doesn't have is worked out here.
            nat = []
            for m in mods: nat.append(m._native if m._native is not None and m._made == __import__('bpy')._state(m) and (m.type != 'BOOLEAN' or m.object) else (lambda n: n if n is None or m.type != 'REMESH' else None)(__import__('bpy')._native(o, m)))
            at = max([i + 1 for i, n in enumerate(nat) if n is None], default=0)
            skew = not same and max(abs(a - b) for x, y in zip(w, Matrix.LocRotScale(l, q, s)) for a, b in zip(x, y)) > 1e-3 * max(1.0, max(abs(x) for x in l)); neg = not same and w.to_3x3().determinant() < 0
            if at or skew or neg:
                B = o._bm()
                for m in mods[:len(mods) if skew or neg else at]: B = __import__('bpy')._step(o, m, B)
                if skew or neg:
                    at = len(mods); M = Matrix.LocRotScale(l, None, None); B.transform(M.inverted_safe() @ w)
                    if neg: [f.normal_flip() for f in B.faces]
                    e['rot'], e['scale'] = (0, 0, 0), (1, 1, 1)
            for m, n in list(zip(mods, nat))[at:]:
                n = dict(n) if 'mod' in (n if isinstance(n, dict) else {}) else {'mod': n}; keep.append({'on': True, 'mod': n['mod'], 'target': key[id(m.object)] if m.type == 'BOOLEAN' else None})
            e['mods'] = keep + [{'on': False, 'mod': m._native, 'target': None} for m in o.modifiers if m not in mods and m._native is not None]
            if B is not None or not mesh or (me._src is None or isinstance(me._src, dict) or me._cuts) and (me._touched or new):
                if B is None and id(me) in seen: e['mesh'] = seen[id(me)]
                else:
                    f = me._raw() if B is None and mesh else (B if B is not None else o._bm())._flat(); e['mesh'] = len(meshes); meshes.append(f)
                    if B is None: seen[id(me)] = e['mesh']
            elif new:
                # A copy of something that was already there.
                e['mesh'] = seen.setdefault(id(me), len(meshes))
                if e['mesh'] == len(meshes): meshes.append(me._raw())
            e['mats'] = [(x._was[1] if x._was and x._was[0] == x._look() else x._look()) if x else {'name': 'Material', 'color': [.8, .8, .8, 1], 'metallic': 0, 'roughness': .5, 'emission': 0} for x in me.materials]
            a = getattr(me, '_angle', None); e['angle'] = a if a is not None else o._smooth
        elif t == 'EMPTY' and new: e['mesh'] = len(meshes); meshes.append({'v': [], 'f': []})
        elif t == 'LIGHT':
            k = o.data._lamp(); z = getattr(o, '_lamp0', None)
            if z is not None and abs(o.data.energy - z['power'] * 150) < 1e-3: k = {**z, 'color': k['color'] if max(abs(a - b) for a, b in zip(k['color'], z['color'])) > 1e-4 else z['color']}
            e['lamp'] = k; e['scale'] = (1, 1, 1) if new else e['scale']
        if moves(o):
            e['keys'], n = KEYS(o, w, fps, F0); last = max(last, n)
        out.append(e)
    for s in _notes: _real.say('Note: %s%s\n' % (s, ' (%d times)' % _notes[s] if _notes[s] > 1 else ''))
    ended = round((S.frame_end - F0) * 60 / fps) if S._ended and last else 0
    _real.call('finish', {'objects': out, 'meshes': meshes, 'steps': real._steps, 'active': key.get(id(context._active)) if context._active else None, 'length': (ended or max(last, S._len if any(o._keys0 for o in live) else 0)) if last else None})

def KEYS(o, w, fps, F0):
    import bpy
    from mathutils import Matrix
    A = o.animation_data.action.fcurves; C = [c for c in A if o._val(c.data_path) is not None and c.keyframe_points]; S = bpy.context.scene; P = o._par.matrix_world @ o._pi if o._par else Matrix()
    rest = P @ o._at(S.frame_start) if not o.constraints else w; l0, q0, s0 = rest.decompose(); back = q0.inverted(); times = sorted({k.co.x for c in C for k in c.keyframe_points})
    loops = any(m.type == 'CYCLES' for c in C for m in c.modifiers) or any(c.extrapolation == 'LINEAR' for c in C)
    if loops: times = sorted(set(times) | {float(f) for f in range(int(F0), S.frame_end + 1, 2)})
    r = []
    def put(f, how):
        l, q, s = (P @ o._at(f)).decompose(); k = (back @ q).normalized(); d = back @ (l - l0)
        if r and sum(a * b for a, b in zip(r[-1]['_q'], k)) < 0: k = -k
        f = max(0, round((f - F0) * 60 / fps)); e = {'f': f, 'pos': d, 'rot': [k.x, k.y, k.z, k.w], 'scale': [a / b if abs(b) > 1e-9 else 1.0 for a, b in zip(s, s0)], 'ease': how[0], 'dir': how[1], '_q': k}
        if r and r[-1]['f'] == f: r.pop()
        r.append(e)
    for a, b in zip(times, times[1:]):
        ks = [next((k for k in c.keyframe_points if k.co.x == a), None) for c in C]; hows = {bpy._how(k) for k in ks if k}
        turn = max((abs(c.evaluate(b) - c.evaluate(a)) for c in C if c.data_path == 'rotation_euler'), default=0.0)
        many = sum(1 for c in C if c.data_path == 'rotation_euler' and abs(c.evaluate(b) - c.evaluate(a)) > 1e-4)
        whole = all(k is not None and any(q.co.x == b for q in c.keyframe_points) or abs(c.evaluate(a) - c.evaluate(b)) < 1e-6 and abs(c.evaluate((a + b) / 2) - c.evaluate(a)) < 1e-6 for c, k in zip(C, ks))
        if loops or not whole or len(hows) != 1 or turn > 2.4 or many > 1 and turn > 0.6:
            # Big turns and curves that don't share their keys are followed step by step.
            n = max(2, min(400, int((b - a) * 60 / fps / 4) + 1, ), int(turn / 1.0) + 1)
            for i in range(n): put(a + (b - a) * i / n, ('Linear', 'InOut'))
        else: put(a, next(iter(hows)))
    put(times[-1], ('Linear', 'InOut'))
    for e in r: del e['_q']
    return r, r[-1]['f']
