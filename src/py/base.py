# Sets up what a script can import. Runs before every script.
import sys, _real

class _Out:
    encoding = 'utf-8'
    def write(self, s): _real.say(str(s)); return len(s)
    def flush(self): pass
    def isatty(self): return False
sys.stdout = sys.stderr = _Out()

Module = type(sys)
def _module(name, src=None, **more):
    m = Module(name)
    m.__dict__.update(more)
    sys.modules[name] = m
    if '.' in name:
        a, b = name.rsplit('.', 1)
        if a in sys.modules: setattr(sys.modules[a], b, m); sys.modules[a].__path__ = []
    if src: exec(compile(src, '<real ' + name + '>', 'exec'), m.__dict__)
    return m

_module('math', '''
from _real import sin, cos, tan, sinh, cosh, tanh, atan, atan2, asin, acos, sqrt, exp, cbrt, pow, ln as _ln
pi = 3.141592653589793; tau = 2 * pi; e = 2.718281828459045; inf = float('inf'); nan = float('nan')
def log(x, base=None): return _ln(x) if base is None else _ln(x) / _ln(base)
def log2(x): return _ln(x) / _ln(2)
def log10(x): return _ln(x) / _ln(10)
def degrees(x): return x * 180.0 / pi
def radians(x): return x * pi / 180.0
def trunc(x): return int(x)
def floor(x):
    i = int(x)
    return i - 1 if x < i else i
def ceil(x):
    i = int(x)
    return i + 1 if x > i else i
def fabs(x): return float(abs(x))
def fmod(a, b): return a - b * int(a / b)
def modf(x): i = int(x); return (x - i, float(i))
def copysign(a, b): return abs(a) if b >= 0 else -abs(a)
def hypot(*a): return sqrt(sum(x * x for x in a))
def dist(a, b): return sqrt(sum((x - y) ** 2 for x, y in zip(a, b)))
def isnan(x): return x != x
def isinf(x): return x in (inf, -inf)
def isfinite(x): return x == x and x not in (inf, -inf)
def isclose(a, b, rel_tol=1e-9, abs_tol=0.0): return abs(a - b) <= max(rel_tol * max(abs(a), abs(b)), abs_tol)
def fsum(l): return float(sum(l))
def prod(l, start=1):
    for x in l: start *= x
    return start
def gcd(*a):
    r = 0
    for b in a:
        b = abs(b)
        while b: r, b = b, r % b
    return r
def lcm(a, b): return a * b // gcd(a, b) if a and b else 0
def factorial(n): return prod(range(1, n + 1))
def comb(n, k): return factorial(n) // factorial(k) // factorial(n - k)
def perm(n, k=None): return factorial(n) // factorial(n - (n if k is None else k))
''')
_module('random', '''
from math import sqrt, log, cos, sin, pi, tau
class Random:
    def __init__(self, seed=0): self.seed(seed)
    def seed(self, a=None, version=2):
        if isinstance(a, str):
            h = 7
            for c in a: h = (h * 31 + ord(c)) % 2147483647
            a = h
        a = int((a or 0) * (1 if isinstance(a, int) else 1000))
        self._s = (abs(a) * 7919 + 104729) % 2147483646 + 1
        for _ in range(4): self.random()
    def random(self):
        self._s = self._s * 48271 % 2147483647
        return (self._s - 1) / 2147483646
    def uniform(self, a, b): return a + (b - a) * self.random()
    def randint(self, a, b): return a + int(self.random() * (b - a + 1)) if b > a else a
    def randrange(self, a, b=None, step=1):
        if b is None: a, b = 0, a
        return a + step * int(self.random() * ((b - a + step - 1) // step))
    def choice(self, l):
        if not l: raise IndexError('Cannot choose from an empty sequence')
        return l[int(self.random() * len(l))]
    def choices(self, l, weights=None, k=1):
        if not weights: return [self.choice(l) for _ in range(k)]
        r = []
        for _ in range(k):
            x = self.random() * sum(weights)
            for v, w in zip(l, weights):
                x -= w
                if x <= 0: break
            r.append(v)
        return r
    def shuffle(self, l):
        for i in range(len(l) - 1, 0, -1):
            j = int(self.random() * (i + 1)); l[i], l[j] = l[j], l[i]
    def sample(self, l, k): l = list(l); self.shuffle(l); return l[:k]
    def gauss(self, mu=0.0, sigma=1.0): return mu + sigma * sqrt(-2 * log(1 - self.random() * 0.999999)) * cos(tau * self.random())
    normalvariate = gauss
    def triangular(self, a=0.0, b=1.0, c=None): return a + (b - a) * (self.random() + self.random()) / 2
    def getrandbits(self, k): return int(self.random() * 2 ** k)
_r = Random()
seed, random, uniform, randint, randrange, choice, choices, shuffle, sample, gauss, normalvariate, triangular, getrandbits = _r.seed, _r.random, _r.uniform, _r.randint, _r.randrange, _r.choice, _r.choices, _r.shuffle, _r.sample, _r.gauss, _r.normalvariate, _r.triangular, _r.getrandbits
''')
_module('functools', '''
def reduce(f, l, *a):
    it = iter(l); x = a[0] if a else next(it)
    for y in it: x = f(x, y)
    return x
class partial:
    def __init__(self, f, *a, **k): self.func, self.args, self.keywords = f, a, k
    def __call__(self, *a, **k): return self.func(*self.args, *a, **{**self.keywords, **k})
def wraps(f):
    def g(h): h.__name__ = getattr(f, '__name__', 'f'); return h
    return g
def lru_cache(maxsize=128, typed=False):
    def deco(f):
        c = {}
        def g(*a):
            if a not in c: c[a] = f(*a)
            return c[a]
        return g
    if callable(maxsize): return lru_cache()(maxsize)
    return deco
def cache(f): return lru_cache()(f)
cached_property = property
def cmp_to_key(f):
    class K:
        def __init__(self, x): self.x = x
        def __lt__(self, o): return f(self.x, o.x) < 0
    return K
''')
_module('collections', '''
from _collections import deque
class defaultdict(dict):
    def __init__(self, f=None, *a, **k): super().__init__(*a, **k); self.default_factory = f
    def __missing__(self, k):
        if self.default_factory is None: raise KeyError(k)
        self[k] = v = self.default_factory()
        return v
class OrderedDict(dict): pass
class Counter(dict):
    def __init__(self, l=()):
        super().__init__()
        self.update(l)
    def update(self, l):
        for x in l: self[x] = self.get(x, 0) + 1
    def __missing__(self, k): return 0
    def most_common(self, n=None): return sorted(self.items(), key=lambda x: -x[1])[:n]
def namedtuple(name, fields, defaults=()):
    fields = tuple(fields.replace(',', ' ').split()) if isinstance(fields, str) else tuple(fields)
    miss = dict(zip(fields[len(fields) - len(defaults):], defaults))
    def new(cls, *a, **k):
        v = list(a) + [k[f] if f in k else miss[f] for f in fields[len(a):]]
        return tuple.__new__(cls, v)
    d = {'__slots__': (), '_fields': fields, '__new__': new, '__repr__': lambda s: name + '(' + ', '.join(f + '=' + repr(v) for f, v in zip(fields, s)) + ')', '_asdict': lambda s: dict(zip(fields, s)), '_replace': lambda s, **k: type(s)(**{**dict(zip(fields, s)), **k})}
    for i, f in enumerate(fields): d[f] = property(lambda s, i=i: s[i])
    return type(name, (tuple,), d)
''')
_module('collections.abc', 'class Iterable: pass\nclass Sequence: pass\nclass Callable: pass\nclass Mapping: pass')
_module('typing', '''
class _Any:
    def __getitem__(self, k): return self
    def __call__(self, *a, **k): return a[-1] if a else self
    def __or__(self, o): return self
    __ror__ = __or__
Any = Union = Optional = List = Dict = Tuple = Set = Callable = Iterable = Iterator = Sequence = Generator = Type = Literal = Final = _Any()
TYPE_CHECKING = False
def cast(t, x): return x
class NamedTuple: pass
''')
_module('dataclasses', '''
class _F:
    def __init__(self, default=None, factory=None): self.default, self.factory = default, factory
def field(default=None, default_factory=None, **k): return _F(default, default_factory)
def dataclass(cls=None, **k):
    if cls is None: return lambda c: dataclass(c)
    names = list(getattr(cls, '__annotations__', {}))
    miss = {n: getattr(cls, n) for n in names if hasattr(cls, n)}
    def init(self, *a, **k):
        for n, v in zip(names, a): setattr(self, n, v)
        for n in names[len(a):]:
            if n in k: v = k[n]
            elif n in miss: v = miss[n]; v = (v.factory() if v.factory else v.default) if isinstance(v, _F) else v
            else: raise TypeError('missing argument: ' + n)
            setattr(self, n, v)
        if hasattr(self, '__post_init__'): self.__post_init__()
    cls.__init__ = init
    cls.__repr__ = lambda s: cls.__name__ + '(' + ', '.join(n + '=' + repr(getattr(s, n)) for n in names) + ')'
    return cls
def asdict(o): return {n: getattr(o, n) for n in o.__annotations__}
''')
_module('contextlib', '''
class contextmanager:
    def __init__(self, f): self.f = f
    def __call__(self, *a, **k): return _C(self.f(*a, **k))
class _C:
    def __init__(self, g): self.g = g
    def __enter__(self): return next(self.g)
    def __exit__(self, t, v, b):
        try: next(self.g)
        except StopIteration: pass
        return False
''')
_module('copy', '''
def copy(x):
    if hasattr(x, 'copy'): return x.copy()
    return type(x)(x) if isinstance(x, (list, dict, set, tuple)) else x
def deepcopy(x, memo=None):
    if isinstance(x, dict): return {k: deepcopy(v) for k, v in x.items()}
    if isinstance(x, (list, tuple, set)): return type(x)([deepcopy(v) for v in x])
    return copy(x) if hasattr(x, 'copy') else x
''')
_module('os', 'environ = {}\nname = "posix"\nsep = "/"\ndef getcwd(): return "/"\ndef makedirs(*a, **k): pass\ndef listdir(*a): return []')
_module('os.path', 'def join(*a): return "/".join(a)\ndef exists(p): return False\ndef dirname(p): return p.rsplit("/", 1)[0]\ndef basename(p): return p.rsplit("/", 1)[-1]\ndef expanduser(p): return p\ndef abspath(p): return p\nisfile = isdir = exists')
_module('json', '''
def dumps(o, indent=None, **k):
    if o is None: return 'null'
    if o is True: return 'true'
    if o is False: return 'false'
    if isinstance(o, (int, float)): return repr(o)
    if isinstance(o, str): return '"' + o.replace(chr(92), chr(92) * 2).replace('"', chr(92) + '"').replace(chr(10), chr(92) + 'n') + '"'
    if isinstance(o, dict): return '{' + ', '.join(dumps(str(a)) + ': ' + dumps(b) for a, b in o.items()) + '}'
    return '[' + ', '.join(dumps(x) for x in o) + ']'
def loads(s): return eval(s, {'null': None, 'true': True, 'false': False, '__builtins__': {}})
''')
_module('traceback', 'def print_exc(*a, **k): print("An error was caught")\ndef format_exc(): return ""')

_module('mathutils', SRC_mathutils)
_module('mathutils.noise', '''
import _real
from mathutils import Vector
def noise(p, noise_basis=''): return _real.noise(p[0], p[1], p[2], 3)
perlin = noise
def cell(p): return _real.noise(float(int(p[0])) + .37, float(int(p[1])) + .71, float(int(p[2])) + .13, 9)
def noise_vector(p, noise_basis=''): return Vector([_real.noise(p[0], p[1], p[2], s) for s in (3, 11, 29)])
def fractal(p, H, lacunarity, octaves, noise_basis=''):
    r, k, a = 0.0, 1.0, 1.0
    for _ in range(max(1, int(octaves))):
        r += noise((p[0] * k, p[1] * k, p[2] * k)) * a
        k *= lacunarity; a *= lacunarity ** -H
    return r
def turbulence(p, octaves, hard, noise_basis='', amplitude_scale=0.5, frequency_scale=2.0):
    r, k, a = 0.0, 1.0, 1.0
    for _ in range(max(1, int(octaves))):
        n = noise((p[0] * k, p[1] * k, p[2] * k)); r += (abs(n) if hard else n) * a
        k *= frequency_scale; a *= amplitude_scale
    return r
hetero_terrain = lambda p, H, l, o, off=0, **k: fractal(p, H, l, o) + off
multi_fractal = lambda p, H, l, o, **k: fractal(p, H, l, o) + 1
def random(): import random as r; return r.random()
def seed_set(s): import random as r; r.seed(s)
def random_unit_vector(size=3): import random as r; return Vector([r.gauss() for _ in range(size)]).normalized()
def random_vector(size=3): import random as r; return Vector([r.uniform(-1, 1) for _ in range(size)])
''')
_module('mathutils.geometry', '''
import _real
from mathutils import Vector
def normal(*v):
    v = v[0] if len(v) == 1 else v
    n = Vector((0, 0, 0))
    for i in range(len(v)): n += Vector(v[i]).cross(Vector(v[(i + 1) % len(v)]))
    return n.normalized()
def area_tri(a, b, c): return (Vector(b) - Vector(a)).cross(Vector(c) - Vector(a)).length / 2
def interpolate_bezier(a, h1, h2, b, n):
    a, h1, h2, b = Vector(a), Vector(h1), Vector(h2), Vector(b)
    r = []
    for i in range(n):
        t = i / max(1, n - 1); s = 1 - t
        r.append(a * (s * s * s) + h1 * (3 * s * s * t) + h2 * (3 * s * t * t) + b * (t * t * t))
    return r
def intersect_point_line(p, a, b):
    p, a, b = Vector(p), Vector(a), Vector(b); d = b - a
    t = (p - a).dot(d) / max(d.dot(d), 1e-20)
    return a + d * t, t
def intersect_line_line(a, b, c, d):
    a, b, c, d = [Vector(x).to_3d() for x in (a, b, c, d)]
    u, v, w = b - a, d - c, a - c
    A, B, C, D, E = u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w)
    q = A * C - B * B
    if abs(q) < 1e-12: return None
    return a + u * ((B * E - C * D) / q), c + v * ((A * E - B * D) / q)
def intersect_line_line_2d(a, b, c, d):
    r = intersect_line_line((*a[:2], 0), (*b[:2], 0), (*c[:2], 0), (*d[:2], 0))
    return r[0].to_2d() if r else None
def intersect_line_plane(a, b, co, no, flip=False):
    a, b, co, no = Vector(a), Vector(b), Vector(co), Vector(no); d = b - a; q = d.dot(no)
    return None if abs(q) < 1e-12 else a + d * ((co - a).dot(no) / q)
def distance_point_to_plane(p, co, no): return (Vector(p) - Vector(co)).dot(Vector(no).normalized())
def intersect_ray_tri(a, b, c, ray, origin, clip=True):
    a, b, c, ray, o = [Vector(x) for x in (a, b, c, ray, origin)]
    e, f = b - a, c - a; h = ray.cross(f); q = e.dot(h)
    if abs(q) < 1e-12: return None
    s = o - a; u = s.dot(h) / q; k = s.cross(e); v = ray.dot(k) / q
    if clip and (u < 0 or v < 0 or u + v > 1): return None
    return o + ray * (f.dot(k) / q)
def tessellate_polygon(loops):
    r = _real.call('fill', {'loops': [[[p[0], p[1]] for p in l] for l in loops]})
    return [tuple(t) for t in r['f']]
def convex_hull_2d(p):
    s = sorted(range(len(p)), key=lambda i: (p[i][0], p[i][1])); o = []
    for part in (s, s[::-1]):
        k = []
        for i in part:
            while len(k) > 1 and (p[k[-1]][0] - p[k[-2]][0]) * (p[i][1] - p[k[-2]][1]) - (p[k[-1]][1] - p[k[-2]][1]) * (p[i][0] - p[k[-2]][0]) <= 0: k.pop()
            k.append(i)
        o += k[:-1]
    return o
''')
_module('mathutils.kdtree', '''
from mathutils import Vector
class KDTree:
    def __init__(self, n): self._l = []
    def insert(self, co, index): self._l.append((Vector(co), index))
    def balance(self): pass
    def find_n(self, co, n):
        co = Vector(co)
        return sorted(((p, i, (p - co).length) for p, i in self._l), key=lambda x: x[2])[:n]
    def find(self, co, filter=None):
        l = [x for x in self.find_n(co, len(self._l) if filter else 1) if not filter or filter(x[1])]
        return l[0] if l else (None, None, None)
    def find_range(self, co, r): return [x for x in self.find_n(co, len(self._l)) if x[2] <= r]
''')
_module('mathutils.bvhtree', '''
import _real
from mathutils import Vector
class BVHTree:
    @classmethod
    def FromPolygons(cls, v, f, all_triangles=False, epsilon=0.0):
        s = cls(); s._m = {'v': [float(x) for p in v for x in p], 'f': [list(q) for q in f]}
        return s
    @classmethod
    def FromBMesh(cls, bm, epsilon=0.0): bm._index(); return cls.FromPolygons([v.co for v in bm.verts], [[v.index for v in f.verts] for f in bm.faces])
    @classmethod
    def FromObject(cls, o, depsgraph=None, **k): return cls.FromBMesh(o._evaluated_bm())
    def ray_cast(self, o, d, distance=1e9):
        if not hasattr(self, '_t'): self._t = _real.call('tree', {'mesh': self._m})
        r = _real.call('tree_ray', {'tree': self._t, 'from': list(o), 'dir': list(d), 'far': distance})
        return (Vector(r[0]), Vector(r[1]), r[2], r[3]) if r else (None, None, None, None)
    def find_nearest(self, co, distance=1e9):
        r = _real.call('near', {'mesh': self._m, 'at': [list(co)]})[0]
        return (Vector(r[0]), Vector(r[1]), r[2], r[3]) if r and r[3] <= distance else (None, None, None, None)
''')
_module('bmesh', SRC_bmesh)
bpy = _module('bpy', SRC_bpy)
_module('bpy.ops', SRC_bpy_ops)
_module('real', SRC_real)
_module('bpy_extras')
_module('bpy_extras.object_utils', 'import bpy\ndef object_data_add(context, data, operator=None, name=None):\n    o = bpy.data.objects.new(name or data.name, data); bpy.context.collection.objects.link(o); return o')
_module('numpy', 'raise ImportError("numpy isn\'t in Real. Use math, mathutils and lists")') if False else None
sys.path = []
exec(compile(SRC_end, '<real end>', 'exec'), globals())
