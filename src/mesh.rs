//! Polygon mesh: shared vertices, n-gon faces with per-corner UVs, plus loose edges.
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::collections::{HashMap, HashSet};

pub type Idx = SmallVec<[u32; 4]>;
pub type Edge = [u32; 2];

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
pub struct Face {
    pub v: Idx,
    /// One UV per corner. Always the same length as `v`.
    pub uv: SmallVec<[Vec2; 4]>,
    pub mat: u16,
    pub smooth: bool,
}

impl Face {
    pub fn new(v: &[u32]) -> Self {
        Face { v: v.iter().copied().collect(), uv: v.iter().map(|_| Vec2::ZERO).collect(), mat: 0, smooth: false }
    }
    pub fn like(v: &[u32], f: &Face) -> Self {
        let mut n = Face::new(v);
        n.mat = f.mat;
        n.smooth = f.smooth;
        n
    }
    pub fn edges(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let n = self.v.len();
        (0..n).map(move |i| (self.v[i], self.v[(i + 1) % n]))
    }
    pub fn uv_of(&self, v: u32) -> Vec2 {
        self.v.iter().position(|x| *x == v).map(|i| self.uv[i]).unwrap_or(Vec2::ZERO)
    }
}

pub fn ek(a: u32, b: u32) -> Edge {
    if a < b { [a, b] } else { [b, a] }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
pub struct Mesh {
    pub pos: Vec<Vec3>,
    pub faces: Vec<Face>,
    #[serde(default)]
    pub loose: Vec<Edge>,
    /// Edges that subdivision keeps sharp, from 0 to 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub crease: Vec<(Edge, f32)>,
}

impl Mesh {
    pub fn add(&mut self, p: Vec3) -> u32 {
        self.pos.push(p);
        self.pos.len() as u32 - 1
    }
    pub fn face(&mut self, v: &[u32]) {
        self.faces.push(Face::new(v));
    }
    pub fn face_normal_raw(&self, f: &Face) -> Vec3 {
        // Newell's method; length is twice the area.
        let mut n = Vec3::ZERO;
        for (a, b) in f.edges() {
            let (a, b) = (self.pos[a as usize], self.pos[b as usize]);
            n += a.cross(b);
        }
        // Translate to a local origin when far away to keep precision.
        if f.v.len() >= 3 {
            let o = self.pos[f.v[0] as usize];
            if o.length_squared() > 1.0 {
                n = Vec3::ZERO;
                for (a, b) in f.edges() {
                    n += (self.pos[a as usize] - o).cross(self.pos[b as usize] - o);
                }
            }
        }
        n
    }
    pub fn face_normal(&self, f: &Face) -> Vec3 {
        self.face_normal_raw(f).normalize_or_zero()
    }
    pub fn center(&self, f: &Face) -> Vec3 {
        f.v.iter().map(|v| self.pos[*v as usize]).sum::<Vec3>() / f.v.len().max(1) as f32
    }
    pub fn vertex_normals(&self) -> Vec<Vec3> {
        let mut n = vec![Vec3::ZERO; self.pos.len()];
        for f in &self.faces {
            let fnm = self.face_normal_raw(f);
            for v in &f.v {
                n[*v as usize] += fnm;
            }
        }
        n.iter_mut().for_each(|x| *x = x.normalize_or_zero());
        n
    }
    pub fn edges(&self) -> Vec<Edge> {
        let mut set = HashSet::with_capacity(self.faces.len() * 2);
        let mut out = Vec::with_capacity(self.faces.len() * 2);
        for f in &self.faces {
            for (a, b) in f.edges() {
                if set.insert(ek(a, b)) {
                    out.push(ek(a, b));
                }
            }
        }
        for e in &self.loose {
            if set.insert(ek(e[0], e[1])) {
                out.push(ek(e[0], e[1]));
            }
        }
        out
    }
    pub fn edge_faces(&self) -> HashMap<Edge, SmallVec<[u32; 2]>> {
        let mut m: HashMap<Edge, SmallVec<[u32; 2]>> = HashMap::with_capacity(self.faces.len() * 2);
        for (i, f) in self.faces.iter().enumerate() {
            for (a, b) in f.edges() {
                m.entry(ek(a, b)).or_default().push(i as u32);
            }
        }
        m
    }
    pub fn neighbors(&self) -> Vec<SmallVec<[u32; 6]>> {
        let mut n = vec![SmallVec::new(); self.pos.len()];
        for [a, b] in self.edges() {
            n[a as usize].push(b);
            n[b as usize].push(a);
        }
        n
    }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        if self.pos.is_empty() {
            return (Vec3::ZERO, Vec3::ZERO);
        }
        self.pos.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)))
    }
    /// Corner indices (into the face) of a triangulation of face `f`.
    pub fn triangulate_face(&self, f: &Face) -> SmallVec<[[usize; 3]; 2]> {
        let n = f.v.len();
        let mut out = SmallVec::new();
        if n < 3 {
            return out;
        }
        if n == 3 {
            out.push([0, 1, 2]);
            return out;
        }
        let nrm = self.face_normal(f);
        let p = |i: usize| self.pos[f.v[i] as usize];
        let ok = |a: usize, b: usize, c: usize| (p(b) - p(a)).cross(p(c) - p(a)).dot(nrm) > 0.0;
        if n == 4 {
            if ok(0, 1, 2) && ok(0, 2, 3) {
                out.push([0, 1, 2]);
                out.push([0, 2, 3]);
            } else {
                out.push([1, 2, 3]);
                out.push([1, 3, 0]);
            }
            return out;
        }
        // Ear clipping in the face plane.
        let ax = nrm.any_orthonormal_vector();
        let ay = nrm.cross(ax);
        let pts: Vec<Vec2> = (0..n).map(|i| Vec2::new(p(i).dot(ax), p(i).dot(ay))).collect();
        let mut idx: Vec<usize> = (0..n).collect();
        while idx.len() > 3 {
            let m = idx.len();
            let mut best: Option<(usize, f32)> = None;
            for i in 0..m {
                let (a, b, c) = (pts[idx[(i + m - 1) % m]], pts[idx[i]], pts[idx[(i + 1) % m]]);
                let area = (b - a).perp_dot(c - a);
                if area <= 1e-12 {
                    continue;
                }
                let inside = idx.iter().any(|&j| {
                    let q = pts[j];
                    if q == a || q == b || q == c {
                        return false;
                    }
                    (b - a).perp_dot(q - a) >= 0.0 && (c - b).perp_dot(q - b) >= 0.0 && (a - c).perp_dot(q - c) >= 0.0
                });
                if inside {
                    continue;
                }
                let per = (b - a).length_squared() + (c - b).length_squared() + (a - c).length_squared();
                let q = area / per.max(1e-20);
                if best.map_or(true, |x| q > x.1) {
                    best = Some((i, q));
                }
            }
            let i = best.map(|x| x.0).unwrap_or(1);
            let m = idx.len();
            out.push([idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]]);
            idx.remove(i);
        }
        out.push([idx[0], idx[1], idx[2]]);
        out
    }
    pub fn tri_count(&self) -> usize {
        self.faces.iter().map(|f| f.v.len().saturating_sub(2)).sum()
    }
    /// Drop vertices nothing refers to (loose points with `keep` set survive).
    pub fn compact(&mut self, keep_isolated: &dyn Fn(u32) -> bool) -> Vec<Option<u32>> {
        let mut used = vec![false; self.pos.len()];
        for f in &self.faces {
            f.v.iter().for_each(|v| used[*v as usize] = true);
        }
        for e in &self.loose {
            used[e[0] as usize] = true;
            used[e[1] as usize] = true;
        }
        let mut map = vec![None; self.pos.len()];
        let mut np = Vec::with_capacity(self.pos.len());
        for i in 0..self.pos.len() {
            if used[i] || keep_isolated(i as u32) {
                map[i] = Some(np.len() as u32);
                np.push(self.pos[i]);
            }
        }
        self.pos = np;
        for f in &mut self.faces {
            f.v.iter_mut().for_each(|v| *v = map[*v as usize].unwrap());
        }
        for e in &mut self.loose {
            *e = ek(map[e[0] as usize].unwrap(), map[e[1] as usize].unwrap());
        }
        self.crease = self.crease.iter().filter_map(|(e, w)| Some((ek((*map.get(e[0] as usize)?)?, (*map.get(e[1] as usize)?)?), *w))).collect();
        map
    }
    /// Remap vertices, removing collapsed corners and degenerate faces.
    pub fn remap(&mut self, map: &[u32]) {
        for f in &mut self.faces {
            f.v.iter_mut().for_each(|v| *v = map[*v as usize]);
            let n = f.v.len();
            let mut nv = Idx::new();
            let mut nu = SmallVec::new();
            for i in 0..n {
                if f.v[i] != f.v[(i + 1) % n] {
                    nv.push(f.v[i]);
                    nu.push(f.uv[i]);
                }
            }
            f.v = nv;
            f.uv = nu;
        }
        self.faces.retain(|f| {
            f.v.len() >= 3 && {
                let mut s: Idx = f.v.clone();
                s.sort_unstable();
                s.windows(2).all(|w| w[0] != w[1])
            }
        });
        for e in &mut self.loose {
            *e = ek(map[e[0] as usize], map[e[1] as usize]);
        }
        self.loose.retain(|e| e[0] != e[1]);
        self.crease.iter_mut().for_each(|(e, _)| *e = ek(map[e[0] as usize], map[e[1] as usize]));
        self.crease.retain(|(e, _)| e[0] != e[1]);
    }
    /// Merge vertices closer than `d`. `only` restricts which vertices may merge.
    pub fn weld(&mut self, d: f32, only: Option<&[bool]>) -> usize {
        let d = d.max(1e-7);
        let cell = |p: Vec3| ((p.x / d).floor() as i64, (p.y / d).floor() as i64, (p.z / d).floor() as i64);
        let mut grid: HashMap<(i64, i64, i64), SmallVec<[u32; 2]>> = HashMap::new();
        let mut map: Vec<u32> = (0..self.pos.len() as u32).collect();
        let mut merged = 0;
        for i in 0..self.pos.len() {
            if only.is_some_and(|o| !o[i]) {
                continue;
            }
            let p = self.pos[i];
            let c = cell(p);
            let mut hit = None;
            'o: for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        if let Some(l) = grid.get(&(c.0 + x, c.1 + y, c.2 + z)) {
                            for j in l {
                                if self.pos[*j as usize].distance_squared(p) <= d * d {
                                    hit = Some(*j);
                                    break 'o;
                                }
                            }
                        }
                    }
                }
            }
            match hit {
                Some(j) => {
                    map[i] = j;
                    merged += 1;
                }
                None => grid.entry(c).or_default().push(i as u32),
            }
        }
        if merged > 0 {
            self.remap(&map);
            let m2 = map.clone();
            self.compact(&|v| m2[v as usize] == v);
        }
        merged
    }
    pub fn append(&mut self, o: &Mesh, mat_offset: u16) {
        let b = self.pos.len() as u32;
        self.pos.extend_from_slice(&o.pos);
        self.faces.extend(o.faces.iter().map(|f| {
            let mut f = f.clone();
            f.v.iter_mut().for_each(|v| *v += b);
            f.mat += mat_offset;
            f
        }));
        self.loose.extend(o.loose.iter().map(|e| [e[0] + b, e[1] + b]));
        self.crease.extend(o.crease.iter().map(|(e, w)| ([e[0] + b, e[1] + b], *w)));
    }
    pub fn transform(&mut self, m: glam::Mat4) {
        self.pos.iter_mut().for_each(|p| *p = m.transform_point3(*p));
        if m.determinant() < 0.0 {
            self.faces.iter_mut().for_each(flip);
        }
    }
    pub fn triangulated(&self) -> Mesh {
        let mut m = Mesh { pos: self.pos.clone(), faces: Vec::with_capacity(self.tri_count()), loose: self.loose.clone(), crease: self.crease.clone() };
        for f in &self.faces {
            if f.v.len() == 3 {
                m.faces.push(f.clone());
                continue;
            }
            for t in self.triangulate_face(f) {
                let mut n = Face::like(&[f.v[t[0]], f.v[t[1]], f.v[t[2]]], f);
                n.uv = t.iter().map(|i| f.uv[*i]).collect();
                m.faces.push(n);
            }
        }
        m
    }
    /// Connected components, as a label per vertex.
    pub fn islands(&self) -> (Vec<u32>, usize) {
        let mut uf = Uf::new(self.pos.len());
        for f in &self.faces {
            for v in &f.v[1..] {
                uf.union(f.v[0], *v);
            }
        }
        for e in &self.loose {
            uf.union(e[0], e[1]);
        }
        let mut ids = HashMap::new();
        let lab = (0..self.pos.len() as u32)
            .map(|i| {
                let r = uf.find(i);
                let n = ids.len() as u32;
                *ids.entry(r).or_insert(n)
            })
            .collect();
        (lab, ids.len())
    }
    /// Ray/mesh hit: (distance, face index).
    pub fn raycast(&self, o: Vec3, d: Vec3) -> Option<(f32, usize)> {
        let mut best: Option<(f32, usize)> = None;
        for (i, f) in self.faces.iter().enumerate() {
            let tris = self.triangulate_face(f);
            for t in tris {
                let [a, b, c] = t.map(|k| self.pos[f.v[k] as usize]);
                if let Some(h) = ray_tri(o, d, a, b, c) {
                    if best.map_or(true, |x| h < x.0) {
                        best = Some((h, i));
                    }
                }
            }
        }
        best
    }
    #[cfg(test)]
    pub fn check(&self) {
        for f in &self.faces {
            assert!(f.v.len() >= 3, "degenerate face");
            assert_eq!(f.v.len(), f.uv.len());
            f.v.iter().for_each(|v| assert!((*v as usize) < self.pos.len()));
        }
        assert!(self.pos.iter().all(|p| p.is_finite()));
    }
    /// Closed and consistently wound?
    #[cfg(test)]
    pub fn is_closed(&self) -> bool {
        let mut he = HashMap::new();
        for f in &self.faces {
            for e in f.edges() {
                *he.entry(e).or_insert(0) += 1;
            }
        }
        he.iter().all(|((a, b), n)| *n == 1 && he.get(&(*b, *a)) == Some(&1))
    }
    pub fn volume(&self) -> f32 {
        let mut v = 0.0;
        for f in &self.faces {
            for t in self.triangulate_face(f) {
                let [a, b, c] = t.map(|k| self.pos[f.v[k] as usize]);
                v += a.dot(b.cross(c)) / 6.0;
            }
        }
        v
    }
}

pub fn flip(f: &mut Face) {
    f.v.reverse();
    f.uv.reverse();
}

pub fn ray_tri(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - a;
    let u = s.dot(p) * inv;
    if !(-1e-6..=1.000001).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < -1e-6 || u + v > 1.000001 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 1e-6).then_some(t)
}

pub struct Uf(Vec<u32>);
impl Uf {
    pub fn new(n: usize) -> Self {
        Uf((0..n as u32).collect())
    }
    pub fn find(&mut self, mut a: u32) -> u32 {
        while self.0[a as usize] != a {
            self.0[a as usize] = self.0[self.0[a as usize] as usize];
            a = self.0[a as usize];
        }
        a
    }
    pub fn union(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a as usize] = b;
    }
}
