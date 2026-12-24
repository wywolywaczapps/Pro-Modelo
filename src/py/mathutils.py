from _real import sin as _sin, cos as _cos, sqrt as _sqrt, acos as _acos, atan2 as _atan2, asin as _asin

def _ax(a):
    if isinstance(a, str): return {'X': (1., 0., 0.), 'Y': (0., 1., 0.), 'Z': (0., 0., 1.)}[a.upper()]
    return tuple(Vector(a).normalized())

class Vector:
    __slots__ = ('_d', '_cb')
    def __init__(self, d=(0.0, 0.0, 0.0)):
        self._d = [float(x) for x in d]
        if len(self._d) < 2: raise ValueError('Vector needs 2 or more numbers')
    @classmethod
    def Fill(cls, n, v=0.0): return cls([v] * n)
    @classmethod
    def Linspace(cls, a, b, n): return cls([a + (b - a) * i / (n - 1) for i in range(n)])
    @property
    def x(self): return self._d[0]
    @x.setter
    def x(self, v): self._d[0] = float(v)
    @property
    def y(self): return self._d[1]
    @y.setter
    def y(self, v): self._d[1] = float(v)
    @property
    def z(self): return self._d[2]
    @z.setter
    def z(self, v): self._d[2] = float(v)
    @property
    def w(self): return self._d[3]
    @w.setter
    def w(self, v): self._d[3] = float(v)
    def __getattr__(self, n):
        if 1 < len(n) < 5 and not n.strip('xyzw'): return Vector([self._d['xyzw'.index(c)] for c in n])
        raise AttributeError("'Vector' object has no attribute '" + n + "'")
    def __setattr__(self, n, v):
        if n not in ('_d', 'x', 'y', 'z', 'w') and 1 < len(n) < 5 and not n.strip('xyzw'):
            for c, q in zip(n, v): self._d['xyzw'.index(c)] = float(q)
        else: object.__setattr__(self, n, v)
    def __len__(self): return len(self._d)
    def __iter__(self): return iter(self._d)
    def __getitem__(self, i):
        r = self._d[i]
        return tuple(r) if isinstance(i, slice) else r
    def __setitem__(self, i, v):
        if isinstance(i, slice): self._d[i] = [float(x) for x in v]
        else: self._d[i] = float(v)
    def __repr__(self): return 'Vector((' + ', '.join('%.4f' % x for x in self._d) + '))'
    def _o(self, o):
        try: d = o._d
        except AttributeError:
            if not hasattr(o, '__len__'): raise TypeError('a Vector and a ' + type(o).__name__ + ' do not go together')
            d = [float(x) for x in o]
        if len(d) != len(self._d): raise ValueError('Vectors must have the same dimensions for this operation')
        return d
    def __add__(self, o): return Vector([a + b for a, b in zip(self._d, self._o(o))])
    __radd__ = __add__
    def __sub__(self, o): return Vector([a - b for a, b in zip(self._d, self._o(o))])
    def __rsub__(self, o): return Vector([b - a for a, b in zip(self._d, self._o(o))])
    def __iadd__(self, o): self._d[:] = [a + b for a, b in zip(self._d, self._o(o))]; return self
    def __isub__(self, o): self._d[:] = [a - b for a, b in zip(self._d, self._o(o))]; return self
    def __mul__(self, o):
        if isinstance(o, (int, float)): return Vector([a * o for a in self._d])
        return Vector([a * b for a, b in zip(self._d, self._o(o))])
    __rmul__ = __mul__
    def __imul__(self, o): self._d[:] = (self * o)._d; return self
    def __truediv__(self, o): return Vector([a / o for a in self._d])
    def __itruediv__(self, o): self._d[:] = [a / o for a in self._d]; return self
    def __neg__(self): return Vector([-a for a in self._d])
    def __pos__(self): return self.copy()
    def __matmul__(self, o):
        if isinstance(o, Matrix): return o.transposed() @ self
        return self.dot(o)
    def __eq__(self, o):
        try: return len(o) == len(self._d) and all(abs(a - b) < 1e-6 for a, b in zip(self._d, o))
        except TypeError: return False
    def __ne__(self, o): return not self == o
    def __lt__(self, o): return self.length < Vector(o).length
    def __hash__(self): return hash(tuple(round(x, 5) for x in self._d))
    def __bool__(self): return any(self._d)
    @property
    def length(self): return _sqrt(sum([a * a for a in self._d]))
    @length.setter
    def length(self, v): self._d[:] = (self.normalized() * v)._d
    magnitude = length
    @property
    def length_squared(self): return sum([a * a for a in self._d])
    is_frozen = False
    def freeze(self): return self
    def copy(self): return Vector(self._d)
    __copy__ = copy
    def __deepcopy__(self, m): return Vector(self._d)
    def normalized(self):
        l = self.length
        return Vector([a / l for a in self._d]) if l > 1e-12 else Vector([0.0] * len(self._d))
    def normalize(self): self._d[:] = self.normalized()._d
    def negate(self): self._d[:] = [-a for a in self._d]
    def zero(self): self._d[:] = [0.0] * len(self._d)
    def dot(self, o): return sum([a * b for a, b in zip(self._d, self._o(o))])
    def cross(self, o):
        a, b = self._d, self._o(o)
        if len(a) == 2: return a[0] * b[1] - a[1] * b[0]
        return Vector((a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]))
    def angle(self, o, fallback=None):
        o = Vector(o); l = self.length * o.length
        if l < 1e-12:
            if fallback is not None: return fallback
            raise ValueError('zero length vectors have no valid angle')
        return _acos(max(-1.0, min(1.0, self.dot(o) / l)))
    def angle_signed(self, o, fallback=None): return _atan2(self.y * o[0] - self.x * o[1], self.x * o[0] + self.y * o[1])
    def lerp(self, o, t): return Vector([a + (b - a) * t for a, b in zip(self._d, self._o(o))])
    def slerp(self, o, t, fallback=None): q = self.rotation_difference(o); return Quaternion(q.axis, q.angle * t) @ self
    def project(self, o): o = Vector(o); return o * (self.dot(o) / max(o.length_squared, 1e-20))
    def reflect(self, n): n = Vector(n).normalized(); return self - n * (2 * self.dot(n))
    def orthogonal(self): return self.cross((1, 0, 0) if abs(self.x) < abs(self.length) * 0.8 else (0, 1, 0))
    def rotation_difference(self, o):
        a, b = self.normalized(), Vector(o).normalized(); d = a.dot(b)
        if d < -0.999999: return Quaternion(a.orthogonal().normalized(), 3.141592653589793)
        c = a.cross(b); return Quaternion((1 + d, *c)).normalized()
    def rotate(self, r):
        m = r if isinstance(r, Matrix) else r.to_matrix()
        self._d[:3] = (m.to_3x3() @ self.to_3d())._d
    def to_2d(self): return Vector(self._d[:2])
    def to_3d(self): return Vector((self._d + [0.0])[:3])
    def to_4d(self): return Vector((self._d + [0.0, 1.0])[:3] + [self._d[3] if len(self._d) > 3 else 1.0])
    def resized(self, n): return Vector((self._d + [0.0] * n)[:n])
    def resize_2d(self): self._d[:] = self._d[:2]
    def resize_3d(self): self._d[:] = (self._d + [0.0])[:3]
    def resize_4d(self): self._d[:] = self.to_4d()._d
    def to_tuple(self, p=None): return tuple(self._d) if p is None else tuple(round(x, p) for x in self._d)
    def to_track_quat(self, track='Z', up='Y'):
        a = 'XYZ'.index(track[-1]); u = 'XYZ'.index(up[-1]); l = self.length
        if a == u: raise ValueError("Can't have the same axis for track and up")
        if l < 1e-12: return Quaternion()
        t = [-x for x in self._d] if track[0] == '-' else self._d
        n = (0.0, -t[2], t[1]) if a == 0 else (t[2], 0.0, -t[0]) if a == 1 else (-t[1], t[0], 0.0); co = t[a] / l
        if sum(abs(x) for x in n) < 1e-4: n = ((0.0, 1.0, 0.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0))[a]
        q = Quaternion(n, _acos(max(-1.0, min(1.0, co)))); m = q.to_matrix()._m; f = [m[i][2] for i in range(3)]
        g = (0.5 * _atan2(f[2], f[1]) if u == 1 else -0.5 * _atan2(f[1], f[2])) if a == 0 else (-0.5 * _atan2(f[2], f[0]) if u == 0 else 0.5 * _atan2(f[0], f[2])) if a == 1 else (0.5 * _atan2(-f[1], -f[0]) if u == 0 else -0.5 * _atan2(-f[0], -f[1]))
        k = _sin(g) / l; return Quaternion((_cos(g), t[0] * k, t[1] * k, t[2] * k)) @ q

class Color(Vector):
    __slots__ = ()
    def __init__(self, d=(0.0, 0.0, 0.0)): Vector.__init__(self, d)
    r = Vector.x; g = Vector.y; b = Vector.z
    @property
    def hsv(self):
        r, g, b = self._d[:3]; v = max(r, g, b); c = v - min(r, g, b)
        h = 0 if c == 0 else ((g - b) / c % 6 if v == r else (b - r) / c + 2 if v == g else (r - g) / c + 4) / 6
        return (h, c / v if v else 0, v)
    @hsv.setter
    def hsv(self, t):
        h, s, v = t; h = h % 1 * 6; i = int(h); f = h - i; p, q, w = v * (1 - s), v * (1 - s * f), v * (1 - s * (1 - f))
        self._d[:3] = [(v, w, p), (q, v, p), (p, v, w), (p, q, v), (w, p, v), (v, p, q)][i % 6]
    h = property(lambda s: s.hsv[0], lambda s, x: setattr(s, 'hsv', (x, *s.hsv[1:])))
    s = property(lambda s: s.hsv[1], lambda s, x: setattr(s, 'hsv', (s.hsv[0], x, s.hsv[2])))
    v = property(lambda s: s.hsv[2], lambda s, x: setattr(s, 'hsv', (*s.hsv[:2], x)))
    def copy(self): return Color(self._d)
    def from_srgb_to_scene_linear(self): return Color([x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in self._d])
    def from_scene_linear_to_srgb(self): return Color([x * 12.92 if x <= 0.0031308 else 1.055 * x ** (1 / 2.4) - 0.055 for x in self._d])

class Euler:
    __slots__ = ('_d', 'order')
    def __init__(self, d=(0.0, 0.0, 0.0), order='XYZ'): self._d = [float(x) for x in d]; self.order = order
    x = property(lambda s: s._d[0], lambda s, v: s.__setitem__(0, v)); y = property(lambda s: s._d[1], lambda s, v: s.__setitem__(1, v)); z = property(lambda s: s._d[2], lambda s, v: s.__setitem__(2, v))
    def __len__(self): return 3
    def __iter__(self): return iter(self._d)
    def __getitem__(self, i): return self._d[i]
    def __setitem__(self, i, v):
        if isinstance(i, slice): self._d[i] = [float(x) for x in v]
        else: self._d[i] = float(v)
    def __eq__(self, o): return all(abs(a - b) < 1e-6 for a, b in zip(self, o))
    def __repr__(self): return 'Euler((' + ', '.join('%.4f' % x for x in self._d) + "), '" + self.order + "')"
    def copy(self): return Euler(self._d, self.order)
    def zero(self): self._d[:] = [0.0] * 3
    def to_matrix(self):
        m = Matrix.Identity(3)
        for a in self.order: m = Matrix.Rotation(self._d['XYZ'.index(a)], 3, a) @ m
        return m
    def to_quaternion(self): return self.to_matrix().to_quaternion()
    def rotate_axis(self, a, v): self._d[:] = (self.to_matrix() @ Matrix.Rotation(v, 3, a)).to_euler(self.order)._d
    def rotate(self, r): self._d[:] = ((r if isinstance(r, Matrix) else r.to_matrix()).to_3x3() @ self.to_matrix()).to_euler(self.order)._d

class Quaternion:
    __slots__ = ('_d',)
    def __init__(self, a=(1.0, 0.0, 0.0, 0.0), angle=None):
        if angle is not None:
            x = Vector(a).normalized(); s = _sin(angle / 2); self._d = [_cos(angle / 2), x[0] * s, x[1] * s, x[2] * s]
        elif len(a) == 3:
            l = Vector(a).length; self._d = Quaternion(a, l)._d if l > 1e-12 else [1.0, 0.0, 0.0, 0.0]
        else: self._d = [float(x) for x in a]
    w = property(lambda s: s._d[0], lambda s, v: s.__setitem__(0, v)); x = property(lambda s: s._d[1], lambda s, v: s.__setitem__(1, v)); y = property(lambda s: s._d[2], lambda s, v: s.__setitem__(2, v)); z = property(lambda s: s._d[3], lambda s, v: s.__setitem__(3, v))
    def __len__(self): return 4
    def __iter__(self): return iter(self._d)
    def __getitem__(self, i): return self._d[i]
    def __setitem__(self, i, v):
        if isinstance(i, slice): self._d[i] = [float(x) for x in v]
        else: self._d[i] = float(v)
    def __repr__(self): return 'Quaternion((' + ', '.join('%.4f' % x for x in self._d) + '))'
    def __eq__(self, o): return all(abs(a - b) < 1e-6 for a, b in zip(self, o))
    def __matmul__(self, o):
        if isinstance(o, Quaternion):
            a, b, c, d = self._d; e, f, g, h = o._d
            return Quaternion((a * e - b * f - c * g - d * h, a * f + b * e + c * h - d * g, a * g - b * h + c * e + d * f, a * h + b * g - c * f + d * e))
        return self.to_matrix() @ Vector(o)
    def __mul__(self, k): return Quaternion([x * k for x in self._d]) if isinstance(k, (int, float)) else self @ k
    def __neg__(self): return Quaternion([-x for x in self._d])
    def dot(self, o): return sum(a * b for a, b in zip(self, o))
    @property
    def magnitude(self): return _sqrt(sum(x * x for x in self._d))
    def normalized(self): m = self.magnitude or 1.0; return Quaternion([x / m for x in self._d])
    def normalize(self): self._d[:] = self.normalized()._d
    def conjugated(self): return Quaternion((self._d[0], -self._d[1], -self._d[2], -self._d[3]))
    def inverted(self): return self.normalized().conjugated()
    def invert(self): self._d[:] = self.inverted()._d
    def copy(self): return Quaternion(self._d)
    def rotate(self, r): self._d[:] = (r.to_quaternion() @ self)._d if not isinstance(r, Quaternion) else (r @ self)._d
    def to_quaternion(self): return self.copy()
    @property
    def angle(self): return 2 * _acos(max(-1.0, min(1.0, self.normalized()._d[0])))
    @property
    def axis(self):
        v = Vector(self._d[1:]); return v.normalized() if v.length > 1e-9 else Vector((1, 0, 0))
    def to_axis_angle(self): return self.axis, self.angle
    def to_matrix(self):
        w, x, y, z = self.normalized()._d
        return Matrix(((1 - 2 * (y * y + z * z), 2 * (x * y - w * z), 2 * (x * z + w * y)), (2 * (x * y + w * z), 1 - 2 * (x * x + z * z), 2 * (y * z - w * x)), (2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y))))
    def to_euler(self, order='XYZ', compat=None): return self.to_matrix().to_euler(order)
    def rotation_difference(self, o): return self.inverted() @ o
    def slerp(self, o, t):
        a, b = self.normalized(), o.normalized(); d = a.dot(b)
        if d < 0: b, d = -b, -d
        if d > 0.9995: return Quaternion([p + (q - p) * t for p, q in zip(a, b)]).normalized()
        k = _acos(d); s = _sin(k); u, v = _sin((1 - t) * k) / s, _sin(t * k) / s
        return Quaternion([p * u + q * v for p, q in zip(a, b)])

class _Row(Vector):
    # A row that writes through to its matrix.
    __slots__ = ()
    def __init__(self, l): self._d = l

class Matrix:
    __slots__ = ('_m',)
    def __init__(self, rows=None):
        self._m = [[float(x) for x in r] for r in rows] if rows is not None else [[float(i == j) for j in range(4)] for i in range(4)]
    @classmethod
    def Identity(cls, n=4): return cls([[float(i == j) for j in range(n)] for i in range(n)])
    @classmethod
    def Translation(cls, v): m = cls(); m.translation = v; return m
    @classmethod
    def Diagonal(cls, v): return cls([[v[i] if i == j else 0.0 for j in range(len(v))] for i in range(len(v))])
    @classmethod
    def Scale(cls, f, n, axis=None):
        m = cls.Identity(n)
        if axis is None:
            for i in range(min(n, 3)): m._m[i][i] = float(f)
        else:
            a = _ax(axis)
            for i in range(3):
                for j in range(3): m._m[i][j] += (f - 1) * a[i] * a[j]
        return m
    @classmethod
    def Rotation(cls, t, n, axis=None):
        if n == 2: return cls(((_cos(t), -_sin(t)), (_sin(t), _cos(t))))
        x, y, z = _ax(axis); c, s = _cos(t), _sin(t); k = 1 - c
        m = cls(((x * x * k + c, x * y * k - z * s, x * z * k + y * s), (x * y * k + z * s, y * y * k + c, y * z * k - x * s), (x * z * k - y * s, y * z * k + x * s, z * z * k + c)))
        return m.to_4x4() if n == 4 else m
    @classmethod
    def LocRotScale(cls, l, r, s):
        m = (r.to_matrix() if r is not None and not isinstance(r, Matrix) else r.to_3x3() if r is not None else cls.Identity(3))
        if s is not None: m = m @ cls.Diagonal(s)
        m = m.to_4x4()
        if l is not None: m.translation = l
        return m
    @classmethod
    def OrthoProjection(cls, axis, n): a = _ax(axis); return cls([[float(i == j) - a[i] * a[j] for j in range(3)] for i in range(3)]).resized(n)
    @classmethod
    def Shear(cls, plane, n, f): m = cls.Identity(n); m._m[0][-1 if n < 4 else 2] = f if isinstance(f, (int, float)) else f[0]; return m
    def __len__(self): return len(self._m)
    def __iter__(self): return iter([_Row(r) for r in self._m])
    def __getitem__(self, i): return [_Row(r) for r in self._m[i]] if isinstance(i, slice) else _Row(self._m[i])
    def __setitem__(self, i, v): self._m[i][:] = [float(x) for x in v]
    def __repr__(self): return 'Matrix((' + ', '.join('(' + ', '.join('%.4f' % x for x in r) + ')' for r in self._m) + '))'
    def __eq__(self, o): return isinstance(o, Matrix) and all(abs(a - b) < 1e-6 for r, s in zip(self._m, o._m) for a, b in zip(r, s))
    row = property(lambda s: [_Row(r) for r in s._m])
    @property
    def col(self): return _Cols(self)
    def copy(self): return Matrix(self._m)
    def __matmul__(self, o):
        if isinstance(o, Matrix):
            t = list(zip(*o._m)); return Matrix([[sum([a * b for a, b in zip(r, c)]) for c in t] for r in self._m])
        d = list(o); n = len(self._m)
        if n == 4 and len(d) == 3:
            x, y, z = d; return Vector([r[0] * x + r[1] * y + r[2] * z + r[3] for r in self._m[:3]])
        if len(d) != n: raise ValueError('a %dx%d matrix and a vector with %d numbers do not go together' % (n, n, len(d)))
        return Vector([sum([a * b for a, b in zip(r, d)]) for r in self._m])
    def __mul__(self, k):
        if isinstance(k, (Matrix, Vector)): raise TypeError('use @ to multiply matrices and vectors')
        return Matrix([[x * k for x in r] for r in self._m])
    __rmul__ = __mul__
    def __add__(self, o): return Matrix([[a + b for a, b in zip(r, s)] for r, s in zip(self._m, o._m)])
    def __sub__(self, o): return Matrix([[a - b for a, b in zip(r, s)] for r, s in zip(self._m, o._m)])
    def resized(self, n):
        m = Matrix.Identity(n)
        for i in range(min(n, len(self._m))):
            for j in range(min(n, len(self._m))): m._m[i][j] = self._m[i][j]
        return m
    def to_4x4(self): return self.resized(4)
    def to_3x3(self): return self.resized(3)
    def to_2x2(self): return self.resized(2)
    def resize_4x4(self): self._m = self.to_4x4()._m
    def transposed(self): return Matrix(list(zip(*self._m)))
    def transpose(self): self._m = self.transposed()._m
    @property
    def translation(self): return _Move(self)
    @translation.setter
    def translation(self, v):
        for i in range(3): self._m[i][3] = float(v[i])
    def to_translation(self): return Vector([r[3] for r in self._m[:3]])
    def determinant(self):
        m = [r[:] for r in self._m]; n = len(m); d = 1.0
        for i in range(n):
            p = max(range(i, n), key=lambda k: abs(m[k][i]))
            if abs(m[p][i]) < 1e-20: return 0.0
            if p != i: m[i], m[p] = m[p], m[i]; d = -d
            d *= m[i][i]
            for k in range(i + 1, n):
                f = m[k][i] / m[i][i]
                if f: m[k] = [a - f * b for a, b in zip(m[k], m[i])]
        return d
    def inverted(self, fallback=None):
        n = len(self._m); m = [r[:] + [float(i == j) for j in range(n)] for i, r in enumerate(self._m)]
        for i in range(n):
            p = max(range(i, n), key=lambda k: abs(m[k][i]))
            if abs(m[p][i]) < 1e-14:
                if fallback is not None: return fallback
                raise ValueError('Matrix.invert(ed): matrix does not have an inverse')
            m[i], m[p] = m[p], m[i]; q = m[i][i]; m[i] = [a / q for a in m[i]]
            for k in range(n):
                f = m[k][i]
                if k != i and f: m[k] = [a - f * b for a, b in zip(m[k], m[i])]
        return Matrix([r[n:] for r in m])
    def inverted_safe(self): return self.inverted(Matrix.Identity(len(self._m)))
    def invert(self): self._m = self.inverted()._m
    def to_scale(self):
        c = [Vector([self._m[i][j] for i in range(3)]).length for j in range(3)]
        return Vector([-x for x in c] if self.to_3x3().determinant() < 0 else c)
    def normalized(self):
        s = self.to_scale(); return Matrix([[self._m[i][j] / (s[j] or 1.0) if j < 3 and i < 3 else self._m[i][j] for j in range(len(self._m))] for i in range(len(self._m))])
    def to_quaternion(self):
        m = self.to_3x3().normalized()._m; t = m[0][0] + m[1][1] + m[2][2]
        if t > 0: s = _sqrt(t + 1) * 2; q = (s / 4, (m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s)
        elif m[0][0] > m[1][1] and m[0][0] > m[2][2]: s = _sqrt(1 + m[0][0] - m[1][1] - m[2][2]) * 2; q = ((m[2][1] - m[1][2]) / s, s / 4, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s)
        elif m[1][1] > m[2][2]: s = _sqrt(1 + m[1][1] - m[0][0] - m[2][2]) * 2; q = ((m[0][2] - m[2][0]) / s, (m[0][1] + m[1][0]) / s, s / 4, (m[1][2] + m[2][1]) / s)
        else: s = _sqrt(1 + m[2][2] - m[0][0] - m[1][1]) * 2; q = ((m[1][0] - m[0][1]) / s, (m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, s / 4)
        return Quaternion(q).normalized()
    def to_euler(self, order='XYZ', compat=None):
        m = self.to_3x3().normalized()._m
        i, j, k = ['XYZ'.index(a) for a in order]; p = 1 if (j - i) % 3 == 1 else -1
        r = [0.0] * 3; c = _sqrt(m[i][i] ** 2 + m[j][i] ** 2)
        r[j] = _atan2(-p * m[k][i], c)
        if c > 1e-6: r[i] = _atan2(p * m[k][j], m[k][k]); r[k] = _atan2(p * m[j][i], m[i][i])
        else: r[i] = _atan2(-p * m[j][k], m[j][j])
        return Euler(r, order)
    def decompose(self): return self.to_translation(), self.to_quaternion(), self.to_scale()
    def to_matrix(self): return self
    @property
    def is_negative(self): return self.to_3x3().determinant() < 0

class _Cols:
    def __init__(self, m): self.m = m
    def __len__(self): return len(self.m._m)
    def __getitem__(self, j): return Vector([r[j] for r in self.m._m])
    def __setitem__(self, j, v):
        for r, x in zip(self.m._m, v): r[j] = float(x)
    def __iter__(self): return iter([self[j] for j in range(len(self))])
class _Move(Vector):
    __slots__ = ('_of',)
    def __init__(self, m): self._d = [r[3] for r in m._m[:3]]; self._of = m
    def __setitem__(self, i, v): Vector.__setitem__(self, i, v); self._of.translation = self._d
    x = property(lambda s: s._d[0], lambda s, v: s.__setitem__(0, v)); y = property(lambda s: s._d[1], lambda s, v: s.__setitem__(1, v)); z = property(lambda s: s._d[2], lambda s, v: s.__setitem__(2, v))
    def __iadd__(self, o): self._d = (self + o)._d; self._of.translation = self._d; return self
