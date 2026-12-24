//! Edit-mode mesh operations. Each takes a mesh and a selection and leaves both consistent.
use crate::mesh::*;
use glam::{Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum SelMode {
    #[default]
    Vert,
    Edge,
    Face,
}

#[derive(Clone, Default, Debug)]
pub struct Sel {
    pub v: Vec<bool>,
    pub e: HashSet<Edge>,
    pub f: Vec<bool>,
}

impl Sel {
    pub fn none(m: &Mesh) -> Sel {
        Sel { v: vec![false; m.pos.len()], e: HashSet::new(), f: vec![false; m.faces.len()] }
    }
    pub fn all(m: &Mesh) -> Sel {
        Sel { v: vec![true; m.pos.len()], e: m.edges().into_iter().collect(), f: vec![true; m.faces.len()] }
    }
    pub fn from_faces(m: &Mesh, it: impl IntoIterator<Item = usize>) -> Sel {
        let mut s = Sel::none(m);
        it.into_iter().for_each(|i| s.f[i] = true);
        s.flush(m, SelMode::Face);
        s
    }
    pub fn from_verts(m: &Mesh, it: impl IntoIterator<Item = u32>) -> Sel {
        let mut s = Sel::none(m);
        it.into_iter().for_each(|i| s.v[i as usize] = true);
        s.flush(m, SelMode::Vert);
        s
    }
    pub fn from_edges(m: &Mesh, it: impl IntoIterator<Item = Edge>) -> Sel {
        let mut s = Sel::none(m);
        s.e = it.into_iter().map(|e| ek(e[0], e[1])).collect();
        s.flush(m, SelMode::Edge);
        s
    }
    /// Rebuild the other two sets from the set `mode` owns.
    pub fn flush(&mut self, m: &Mesh, mode: SelMode) {
        self.v.resize(m.pos.len(), false);
        self.f.resize(m.faces.len(), false);
        match mode {
            SelMode::Vert => {
                self.e = m.edges().into_iter().filter(|e| self.v[e[0] as usize] && self.v[e[1] as usize]).collect();
                self.f = m.faces.iter().map(|f| f.v.iter().all(|v| self.v[*v as usize])).collect();
            }
            SelMode::Edge => {
                self.v = vec![false; m.pos.len()];
                for e in &self.e {
                    self.v[e[0] as usize] = true;
                    self.v[e[1] as usize] = true;
                }
                self.f = m.faces.iter().map(|f| f.edges().all(|(a, b)| self.e.contains(&ek(a, b)))).collect();
            }
            SelMode::Face => {
                self.v = vec![false; m.pos.len()];
                self.e.clear();
                for (i, f) in m.faces.iter().enumerate() {
                    if self.f[i] {
                        f.v.iter().for_each(|v| self.v[*v as usize] = true);
                        f.edges().for_each(|(a, b)| {
                            self.e.insert(ek(a, b));
                        });
                    }
                }
            }
        }
    }
    pub fn verts(&self) -> Vec<u32> {
        (0..self.v.len() as u32).filter(|i| self.v[*i as usize]).collect()
    }
    pub fn faces(&self) -> Vec<usize> {
        (0..self.f.len()).filter(|i| self.f[*i]).collect()
    }
    pub fn any(&self) -> bool {
        self.v.iter().any(|x| *x)
    }
}

// ---------------------------------------------------------------- extrude / inset

/// Give the selected region its own copy of the vertices it shares with the rest and wall the gap with quads.
/// Returns old -> new vertex.
fn detach_region(m: &mut Mesh, faces: &[usize]) -> HashMap<u32, u32> {
    let inside: HashSet<usize> = faces.iter().copied().collect();
    let ef = m.edge_faces();
    let mut border = vec![];
    for &fi in faces {
        for (a, b) in m.faces[fi].edges() {
            if ef[&ek(a, b)].iter().filter(|x| inside.contains(&(**x as usize))).count() == 1 {
                border.push((a, b, fi));
            }
        }
    }
    let mut map: HashMap<u32, u32> = HashMap::new();
    for &(a, b, _) in &border {
        for x in [a, b] {
            if !map.contains_key(&x) {
                let p = m.pos[x as usize];
                map.insert(x, m.add(p));
            }
        }
    }
    for &fi in faces {
        for v in m.faces[fi].v.iter_mut() {
            if let Some(n) = map.get(v) {
                *v = *n;
            }
        }
    }
    for (a, b, fi) in border {
        let (na, nb) = (map[&a], map[&b]);
        let src = m.faces[fi].clone();
        let mut f = Face::like(&[a, b, nb, na], &src);
        f.smooth = false;
        let (ua, ub) = (src.uv_of(na), src.uv_of(nb));
        f.uv = [ua, ub, ub, ua].into_iter().collect();
        m.faces.push(f);
    }
    map
}

/// Extrude faces when any are selected, otherwise edges, otherwise vertices. Returns the average normal.
pub fn extrude(m: &mut Mesh, s: &mut Sel, offset: Vec3, along_normals: bool, dist: f32) -> Vec3 {
    let faces = s.faces();
    if !faces.is_empty() {
        let n: Vec3 = faces.iter().map(|f| m.face_normal_raw(&m.faces[*f])).sum::<Vec3>().normalize_or(Vec3::Z);
        // An isolated flat sheet keeps its bottom so the result is solid.
        let ef = m.edge_faces();
        let set: HashSet<u32> = faces.iter().map(|f| *f as u32).collect();
        let sheet = faces.iter().all(|f| m.faces[*f].edges().all(|(a, b)| ef[&ek(a, b)].iter().all(|x| set.contains(x))))
            && faces.iter().any(|f| m.faces[*f].edges().any(|(a, b)| ef[&ek(a, b)].len() == 1));
        let bottom: Vec<Face> = if sheet { faces.iter().map(|f| { let mut c = m.faces[*f].clone(); flip(&mut c); c }).collect() } else { vec![] };
        let moved: Vec<u32>;
        if sheet {
            // Also duplicate interior vertices.
            let all: HashSet<u32> = faces.iter().flat_map(|f| m.faces[*f].v.to_vec()).collect();
            let map = detach_region(m, &faces);
            let mut extra = HashMap::new();
            for v in all {
                if !map.contains_key(&v) {
                    let p = m.pos[v as usize];
                    extra.insert(v, m.add(p));
                }
            }
            for f in &faces {
                for v in m.faces[*f].v.iter_mut() {
                    if let Some(x) = extra.get(v) {
                        *v = *x;
                    }
                }
            }
            m.faces.extend(bottom);
        } else {
            detach_region(m, &faces);
        }
        *s = Sel::from_faces(m, faces.iter().copied());
        moved = s.verts();
        let vn = region_normals(m, &faces);
        for v in moved {
            m.pos[v as usize] += offset + if along_normals { vn.get(&v).copied().unwrap_or(n) * dist } else { n * dist };
        }
        m.compact(&|_| true);
        return n;
    }
    if !s.e.is_empty() {
        let ef = m.edge_faces();
        let mut map = HashMap::new();
        let edges: Vec<Edge> = s.e.iter().copied().collect();
        for e in &edges {
            for v in e {
                if !map.contains_key(v) {
                    let p = m.pos[*v as usize] + offset + Vec3::Z * dist;
                    map.insert(*v, m.add(p));
                }
            }
        }
        for e in &edges {
            // Wind opposite to the neighbouring face.
            let (mut a, mut b) = (e[0], e[1]);
            let mut like = Face::new(&[]);
            if let Some(f) = ef.get(e).and_then(|l| l.first()) {
                like = m.faces[*f as usize].clone();
                if like.edges().any(|x| x == (a, b)) {
                    std::mem::swap(&mut a, &mut b);
                }
            }
            m.faces.push(Face::like(&[a, b, map[&b], map[&a]], &like));
        }
        m.loose.retain(|e| !s.e.contains(&ek(e[0], e[1])));
        *s = Sel::from_edges(m, edges.iter().map(|e| [map[&e[0]], map[&e[1]]]));
        return Vec3::Z;
    }
    let vs = s.verts();
    let mut new = vec![];
    for v in vs {
        let p = m.pos[v as usize] + offset + Vec3::Z * dist;
        let n = m.add(p);
        m.loose.push([v, n]);
        new.push(n);
    }
    *s = Sel::from_verts(m, new);
    Vec3::Z
}

fn region_normals(m: &Mesh, faces: &[usize]) -> HashMap<u32, Vec3> {
    let mut l: HashMap<u32, Vec<Vec3>> = HashMap::new();
    for &f in faces {
        let n = m.face_normal(&m.faces[f]);
        for v in &m.faces[f].v {
            let e = l.entry(*v).or_default();
            if !e.iter().any(|x| x.dot(n) > 0.999) {
                e.push(n);
            }
        }
    }
    // Scale so each face moves by the full distance.
    l.into_iter()
        .map(|(v, ns)| {
            let s: Vec3 = ns.iter().sum::<Vec3>().normalize_or_zero();
            let d = ns.iter().map(|n| n.dot(s)).fold(1.0f32, f32::min).max(0.3);
            (v, s / d)
        })
        .collect()
}

/// Extrude every selected face on its own.
pub fn extrude_individual(m: &mut Mesh, s: &mut Sel, dist: f32) {
    let faces = s.faces();
    for &f in &faces {
        let n = m.face_normal(&m.faces[f]);
        detach_region(m, &[f]);
        for v in m.faces[f].v.clone() {
            m.pos[v as usize] += n * dist;
        }
    }
    clean(m);
    *s = Sel::from_faces(m, faces);
}

pub fn inset(m: &mut Mesh, s: &mut Sel, w: f32, depth: f32, individual: bool) {
    let faces = s.faces();
    let groups: Vec<Vec<usize>> = if individual { faces.iter().map(|f| vec![*f]).collect() } else { vec![faces.clone()] };
    for g in groups {
        if g.is_empty() {
            continue;
        }
        let ef = m.edge_faces();
        let set: HashSet<u32> = g.iter().map(|f| *f as u32).collect();
        let mut dirs: HashMap<u32, Vec<Vec3>> = HashMap::new();
        let mut minlen: HashMap<u32, f32> = HashMap::new();
        for &fi in &g {
            let f = &m.faces[fi];
            let n = m.face_normal(f);
            for (a, b) in f.edges() {
                if ef[&ek(a, b)].iter().filter(|x| set.contains(x)).count() == 1 {
                    let d = m.pos[b as usize] - m.pos[a as usize];
                    let inward = n.cross(d).normalize_or_zero();
                    for v in [a, b] {
                        dirs.entry(v).or_default().push(inward);
                        let e = minlen.entry(v).or_insert(f32::MAX);
                        *e = e.min(d.length());
                    }
                }
            }
        }
        let rn = region_normals(m, &g);
        let map = detach_region(m, &g);
        for (old, new) in &map {
            if let Some(d) = dirs.get(old) {
                let off = if d.len() == 2 { (d[0] + d[1]) / (1.0 + d[0].dot(d[1])).max(0.15) } else { d.iter().sum::<Vec3>() / d.len() as f32 };
                m.pos[*new as usize] += off * w;
            }
        }
        if depth != 0.0 {
            let vs: HashSet<u32> = g.iter().flat_map(|f| m.faces[*f].v.to_vec()).collect();
            let back: HashMap<u32, u32> = map.iter().map(|(a, b)| (*b, *a)).collect();
            for v in vs {
                let n = rn.get(back.get(&v).unwrap_or(&v)).copied().unwrap_or(Vec3::ZERO);
                m.pos[v as usize] += n * depth;
            }
        }
    }
    clean(m);
    *s = Sel::from_faces(m, faces);
}

/// Remove unused vertices that ops leave behind.
fn clean(m: &mut Mesh) {
    m.compact(&|_| false);
}

// ---------------------------------------------------------------- bevel

/// Bevel edges by width `w` with `segs` segments. `profile` 0.5 is round.
pub fn bevel(m: &mut Mesh, s: &mut Sel, w: f32, segs: u32, profile: f32) {
    if w <= 0.0 {
        return;
    }
    let ef = m.edge_faces();
    let bev: HashSet<Edge> = s.e.iter().filter(|e| ef.get(*e).is_some_and(|f| f.len() == 2)).copied().collect();
    if bev.is_empty() {
        return;
    }
    let segs = segs.clamp(1, 24);
    let touched: HashSet<u32> = bev.iter().flatten().copied().collect();
    let n0 = m.pos.len();
    let mut origin: Vec<u32> = (0..n0 as u32).collect();
    let orig = m.pos.clone();
    let mut slide: HashMap<(u32, Edge), u32> = HashMap::new();
    // Does the face across `e` have its corner at `v` cut?
    let corner_cut = |m: &Mesh, fi: usize, v: u32| {
        let f = &m.faces[fi];
        f.edges().any(|(a, b)| (a == v || b == v) && bev.contains(&ek(a, b)))
    };
    let mut new_faces: Vec<Face> = Vec::with_capacity(m.faces.len());
    // (face, vertex) -> its single inset vertex, for the bevel strips
    let mut corner: HashMap<(u32, u32), u32> = HashMap::new();
    let src = m.clone();
    for (fi, f) in src.faces.iter().enumerate() {
        let n = f.v.len();
        let nrm = src.face_normal(f);
        let mut nf = Face::like(&[], f);
        for i in 0..n {
            let v = f.v[i];
            if !touched.contains(&v) {
                nf.v.push(v);
                nf.uv.push(f.uv[i]);
                continue;
            }
            let (pv, nv) = (f.v[(i + n - 1) % n], f.v[(i + 1) % n]);
            let (e0, e1) = (ek(pv, v), ek(v, nv));
            let (b0, b1) = (bev.contains(&e0), bev.contains(&e1));
            let p = orig[v as usize];
            let (d0, d1) = (orig[pv as usize] - p, orig[nv as usize] - p);
            let (u0, u1) = (d0.normalize_or_zero(), d1.normalize_or_zero());
            let sin = u0.cross(u1).length().max(0.2);
            let mut slid = |m: &mut Mesh, e: Edge, dir: Vec3, len: f32, dist: f32| -> u32 {
                *slide.entry((v, e)).or_insert_with(|| {
                    origin.push(v);
                    m.add(p + dir * dist.min(len * 0.49))
                })
            };
            match (b0, b1) {
                (true, true) => {
                    // Both edges are cut: move in from both.
                    let (i0, i1) = (u0.cross(nrm).normalize_or_zero(), nrm.cross(u1).normalize_or_zero());
                    let k = (1.0 + i0.dot(i1)).max(0.2);
                    let lim = (d0.length().min(d1.length())) * 0.49;
                    let id = m.add(p + (i0 + i1) / k * w.min(lim));
                    origin.push(v);
                    corner.insert((fi as u32, v), id);
                    nf.v.push(id);
                }
                (true, false) => {
                    let id = slid(m, e1, u1, d1.length(), w / sin);
                    corner.insert((fi as u32, v), id);
                    nf.v.push(id);
                }
                (false, true) => {
                    let id = slid(m, e0, u0, d0.length(), w / sin);
                    corner.insert((fi as u32, v), id);
                    nf.v.push(id);
                }
                (false, false) => {
                    let mut side = |m: &mut Mesh, e: Edge, dir: Vec3, len: f32| -> u32 {
                        let other = ef[&e].iter().find(|x| **x != fi as u32).copied();
                        match other {
                            Some(o) if corner_cut(&src, o as usize, v) => slid(m, e, dir, len, w),
                            _ => v,
                        }
                    };
                    let a = side(m, e0, u0, d0.length());
                    let b = side(m, e1, u1, d1.length());
                    nf.v.push(a);
                    if b != a {
                        nf.v.push(b);
                        nf.uv.push(f.uv[i]);
                    }
                }
            }
            nf.uv.push(f.uv[i]);
        }
        new_faces.push(nf);
    }
    let mut strips = vec![];
    for e in &bev {
        let fs = &ef[e];
        let (mut f1, mut f2) = (fs[0], fs[1]);
        let (a, b) = (e[0], e[1]);
        if !src.faces[f1 as usize].edges().any(|x| x == (a, b)) {
            std::mem::swap(&mut f1, &mut f2);
        }
        let g = |f: u32, v: u32| corner.get(&(f, v)).copied();
        let (Some(a1), Some(b1), Some(a2), Some(b2)) = (g(f1, a), g(f1, b), g(f2, a), g(f2, b)) else { continue };
        let mut arc = |v: u32, p1: u32, p2: u32| -> Vec<u32> {
            let (q1, q2, c) = (m.pos[p1 as usize], m.pos[p2 as usize], orig[v as usize]);
            // The strip bulges towards the original edge line, not the original vertex.
            let axis = (orig[b as usize] - orig[a as usize]).normalize_or_zero();
            let mid = (q1 + q2) * 0.5;
            let ctrl = c + axis * (mid - c).dot(axis);
            let mut l = vec![p1];
            for i in 1..segs {
                let t = i as f32 / segs as f32;
                let k = (profile * 2.0).max(0.0) * std::f32::consts::FRAC_1_SQRT_2;
                let (w0, w1, w2) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t) * k, t * t);
                let p = (q1 * w0 + ctrl * w1 + q2 * w2) / (w0 + w1 + w2);
                origin.push(v);
                l.push(m.add(p));
            }
            l.push(p2);
            l
        };
        let (la, lb) = (arc(a, a1, a2), arc(b, b1, b2));
        for i in 0..segs as usize {
            let mut f = Face::like(&[lb[i], la[i], la[i + 1], lb[i + 1]], &src.faces[f1 as usize]);
            f.smooth = segs > 1 || f.smooth;
            let (ua, ub) = (src.faces[f1 as usize].uv_of(a), src.faces[f1 as usize].uv_of(b));
            f.uv = [ub, ua, ua, ub].into_iter().collect();
            strips.push(f);
        }
    }
    let kept = new_faces.len();
    new_faces.extend(strips);
    let patches = new_faces.len();
    // Whatever is still open around an original vertex becomes its corner patch.
    let he: HashSet<(u32, u32)> = new_faces.iter().flat_map(|f| f.edges().collect::<Vec<_>>()).collect();
    let mut next: HashMap<u32, u32> = HashMap::new();
    for &(x, y) in &he {
        if x != y && origin[x as usize] == origin[y as usize] && !he.contains(&(y, x)) {
            next.insert(y, x);
        }
    }
    while let Some(&start) = next.keys().next() {
        let mut l = vec![];
        let mut c = start;
        while let Some(n) = next.remove(&c) {
            l.push(c);
            c = n;
        }
        if c != start || l.len() < 3 {
            continue;
        }
        let v = origin[start as usize];
        let like = src.faces.iter().find(|f| f.v.contains(&v)).cloned().unwrap_or_default();
        let cen = l.iter().map(|x| m.pos[*x as usize]).sum::<Vec3>() / l.len() as f32;
        let n = (0..l.len()).map(|i| (m.pos[l[i] as usize] - cen).cross(m.pos[l[(i + 1) % l.len()] as usize] - cen)).sum::<Vec3>().normalize_or_zero();
        let flat = l.iter().all(|x| (m.pos[*x as usize] - cen).dot(n).abs() < w * 1e-3);
        if l.len() > 4 && segs > 1 && !flat {
            let id = m.add(cen + (orig[v as usize] - cen) * 0.27);
            origin.push(v);
            for i in 0..l.len() {
                let mut f = Face::like(&[l[i], l[(i + 1) % l.len()], id], &like);
                f.smooth = true;
                new_faces.push(f);
            }
        } else {
            let mut f = Face::like(&l, &like);
            f.smooth = segs > 1 || like.smooth;
            new_faces.push(f);
        }
    }
    m.faces = new_faces;
    // A corner patch lying flat in a face that was only trimmed there is part of that face.
    let ones: HashSet<u32> = touched.iter().copied().filter(|v| bev.iter().filter(|e| e.contains(v)).count() == 1).collect();
    let mut from: Vec<u32> = (0..m.faces.len() as u32).collect();
    if !ones.is_empty() {
        let ef = m.edge_faces();
        for i in patches..m.faces.len() {
            if !ones.contains(&origin[m.faces[i].v[0] as usize]) { continue; }
            let n = m.face_normal(&m.faces[i]);
            let near = |k: usize| m.faces[k].edges().filter_map(|(a, b)| ef.get(&ek(a, b))).flatten().map(|f| *f as usize).filter(|f| *f != k && n.dot(m.face_normal(&m.faces[*f])) > 0.99999).collect::<Vec<_>>();
            // Fans reach the face through the triangles beside them.
            let (mut seen, mut todo) = (vec![i], vec![i]);
            while let Some(k) = todo.pop() { for f in near(k) { if f < kept { from[i] = f as u32; todo.clear(); break; } else if f >= patches && !seen.contains(&f) { seen.push(f); todo.push(f); } } }
        }
        let made: Vec<bool> = (0..m.faces.len()).map(|i| i >= kept && from[i] == i as u32).collect();
        rejoin(m, &from);
        let mut firsts = vec![false; from.len()]; from.iter().for_each(|f| firsts[*f as usize] = true);
        let sel: Vec<usize> = (0..from.len()).filter(|i| firsts[*i]).map(|i| made[i]).enumerate().filter(|x| x.1).map(|x| x.0).collect();
        // Every group with a trimmed face joins into it, so the rest keep their order.
        if m.faces.len() == firsts.iter().filter(|x| **x).count() { clean(m); *s = Sel::from_faces(m, sel); return; }
        let k = m.faces.len(); clean(m); *s = Sel::from_faces(m, (kept.min(k)..m.faces.len()).collect::<Vec<_>>()); return;
    }
    let sel: Vec<usize> = (kept..m.faces.len()).collect();
    clean(m);
    *s = Sel::from_faces(m, sel);
}

/// Bevel vertices: cut every selected corner.
pub fn bevel_verts(m: &mut Mesh, s: &mut Sel, w: f32) {
    let vs: HashSet<u32> = s.verts().into_iter().collect();
    let src = m.clone();
    let mut cut: HashMap<(u32, u32), u32> = HashMap::new();
    let mut get = |m: &mut Mesh, v: u32, to: u32| -> u32 {
        *cut.entry((v, to)).or_insert_with(|| {
            let (p, q) = (src.pos[v as usize], src.pos[to as usize]);
            let l = p.distance(q);
            m.add(p + (q - p) / l.max(1e-9) * w.min(l * 0.49))
        })
    };
    let mut next: HashMap<u32, u32> = HashMap::new();
    for fi in 0..src.faces.len() {
        let f = &src.faces[fi];
        let n = f.v.len();
        let mut nf = Face::like(&[], f);
        for i in 0..n {
            let v = f.v[i];
            if vs.contains(&v) {
                let a = get(m, v, f.v[(i + n - 1) % n]);
                let b = get(m, v, f.v[(i + 1) % n]);
                nf.v.extend([a, b]);
                nf.uv.extend([f.uv[i], f.uv[i]]);
                next.insert(b, a);
            } else {
                nf.v.push(v);
                nf.uv.push(f.uv[i]);
            }
        }
        m.faces[fi] = nf;
    }
    let first = m.faces.len();
    while let Some(&st) = next.keys().next() {
        let (mut l, mut c) = (vec![], st);
        while let Some(n) = next.remove(&c) {
            l.push(c);
            c = n;
        }
        if c == st && l.len() > 2 {
            m.face(&l);
        }
    }
    clean(m);
    *s = Sel::from_faces(m, first..m.faces.len());
}

// ---------------------------------------------------------------- cuts

/// The strip of quads crossed by a loop cut through `e`: edges ordered so the first ends all lie on one side.
pub fn edge_ring(m: &Mesh, e: Edge) -> (Vec<(u32, u32)>, HashSet<u32>) {
    let ef = m.edge_faces();
    let mut out: Vec<(u32, u32)> = vec![(e[0], e[1])];
    let mut faces = HashSet::new();
    for side in 0..2 {
        let (mut a, mut b) = (e[0], e[1]);
        let mut from = None;
        if side == 1 {
            from = ef.get(&ek(a, b)).and_then(|l| l.first().copied());
        }
        loop {
            let Some(l) = ef.get(&ek(a, b)) else { break };
            let Some(&f) = l.iter().find(|x| Some(**x) != from) else { break };
            let v = &m.faces[f as usize].v;
            if l.len() > 2 || v.len() != 4 || !faces.insert(f) {
                break;
            }
            let i = v.iter().position(|x| *x == a).unwrap();
            // The neighbour of `a` that is not `b`.
            let (na, nb) = if v[(i + 1) % 4] == b { (v[(i + 3) % 4], v[(i + 2) % 4]) } else { (v[(i + 1) % 4], v[(i + 2) % 4]) };
            (a, b) = (na, nb);
            from = Some(f);
            if ek(a, b) == ek(e[0], e[1]) {
                return (out, faces);
            }
            out.push((a, b));
        }
    }
    (out, faces)
}

pub fn loop_cut(m: &mut Mesh, s: &mut Sel, e: Edge, cuts: u32, slide: f32) {
    let (ring, faces) = edge_ring(m, e);
    let cuts = cuts.clamp(1, 64) as usize;
    let mut pts: HashMap<Edge, (u32, Vec<u32>)> = HashMap::new();
    for (a, b) in ring {
        let (pa, pb) = (m.pos[a as usize], m.pos[b as usize]);
        let l = (1..=cuts)
            .map(|i| {
                let t = i as f32 / (cuts + 1) as f32;
                let t = (t + slide * 0.5 / cuts as f32).clamp(0.001, 0.999);
                m.add(pa.lerp(pb, t))
            })
            .collect();
        pts.insert(ek(a, b), (a, l));
    }
    let old = std::mem::take(&mut m.faces);
    let mut sel = vec![];
    for (fi, f) in old.into_iter().enumerate() {
        let n = f.v.len();
        let k = f.edges().position(|(a, b)| pts.contains_key(&ek(a, b)));
        let Some(k) = k else {
            m.faces.push(f);
            continue;
        };
        let along = |a: u32, b: u32| -> Vec<u32> {
            let (st, l) = &pts[&ek(a, b)];
            if *st == a { l.clone() } else { l.iter().rev().copied().collect() }
        };
        if faces.contains(&(fi as u32)) {
            // corners p,q (cut edge) r,s
            let c: Vec<usize> = (0..4).map(|i| (k + i) % 4).collect();
            let g = |i: usize| (f.v[c[i]], f.uv[c[i]]);
            let ((p, up), (q, uq), (r, ur), (t, ut)) = (g(0), g(1), g(2), g(3));
            let mut top = vec![p];
            top.extend(along(p, q));
            top.push(q);
            let mut bot = vec![t];
            bot.extend(along(t, r));
            bot.push(r);
            let d = (cuts + 1) as f32;
            for i in 0..=cuts {
                let mut nf = Face::like(&[top[i], top[i + 1], bot[i + 1], bot[i]], &f);
                let (x, y) = (i as f32 / d, (i + 1) as f32 / d);
                nf.uv = [up.lerp(uq, x), up.lerp(uq, y), ut.lerp(ur, y), ut.lerp(ur, x)].into_iter().collect();
                m.faces.push(nf);
                if i > 0 {
                    sel.push([top[i], bot[i]]);
                }
            }
        } else {
            let mut nf = Face::like(&[], &f);
            for i in 0..n {
                let (a, b) = (f.v[i], f.v[(i + 1) % n]);
                nf.v.push(a);
                nf.uv.push(f.uv[i]);
                if pts.contains_key(&ek(a, b)) {
                    for x in along(a, b) {
                        nf.v.push(x);
                        nf.uv.push(f.uv[i].lerp(f.uv[(i + 1) % n], 0.5));
                    }
                }
            }
            m.faces.push(nf);
        }
    }
    *s = Sel::from_edges(m, sel);
}

/// Split the selected edges once and the selected faces into quads.
pub fn subdivide(m: &mut Mesh, s: &mut Sel, times: u32, smooth: f32) {
    for _ in 0..times.clamp(1, 6) {
        let vn = if smooth != 0.0 { m.vertex_normals() } else { vec![] };
        let mut mid: HashMap<Edge, u32> = HashMap::new();
        let mut sv: HashSet<u32> = s.verts().into_iter().collect();
        for e in s.e.iter().copied().collect::<Vec<_>>() {
            let (a, b) = (m.pos[e[0] as usize], m.pos[e[1] as usize]);
            let mut p = (a + b) * 0.5;
            if smooth != 0.0 {
                let (na, nb) = (vn[e[0] as usize], vn[e[1] as usize]);
                p += (na * (a - p).dot(na) + nb * (b - p).dot(nb)) * 0.5 * smooth;
            }
            let id = m.add(p);
            sv.insert(id);
            mid.insert(e, id);
        }
        let old = std::mem::take(&mut m.faces);
        let mut picked = vec![];
        for (fi, f) in old.into_iter().enumerate() {
            let n = f.v.len();
            let mids: Vec<Option<u32>> = f.edges().map(|(a, b)| mid.get(&ek(a, b)).copied()).collect();
            if mids.iter().all(|x| x.is_none()) {
                m.faces.push(f);
                continue;
            }
            if s.f[fi] {
                let mu: Vec<Vec2> = (0..n).map(|i| (f.uv[i] + f.uv[(i + 1) % n]) * 0.5).collect();
                let mid: Vec<u32> = mids.iter().map(|x| x.unwrap()).collect();
                if n == 3 {
                    for i in 0..3 {
                        let p = (i + 2) % 3;
                        let mut q = Face::like(&[f.v[i], mid[i], mid[p]], &f);
                        q.uv = [f.uv[i], mu[i], mu[p]].into_iter().collect();
                        picked.push(m.faces.len());
                        m.faces.push(q);
                    }
                    let mut q = Face::like(&mid, &f);
                    q.uv = mu.into_iter().collect();
                    picked.push(m.faces.len());
                    m.faces.push(q);
                } else {
                    let c = mid.iter().map(|x| m.pos[*x as usize]).sum::<Vec3>() / n as f32;
                    let c = m.add(c);
                    sv.insert(c);
                    let cu = f.uv.iter().sum::<Vec2>() / n as f32;
                    for i in 0..n {
                        let p = (i + n - 1) % n;
                        let mut q = Face::like(&[f.v[i], mid[i], c, mid[p]], &f);
                        q.uv = [f.uv[i], mu[i], cu, mu[p]].into_iter().collect();
                        picked.push(m.faces.len());
                        m.faces.push(q);
                    }
                }
            } else {
                let mut nf = Face::like(&[], &f);
                for i in 0..n {
                    nf.v.push(f.v[i]);
                    nf.uv.push(f.uv[i]);
                    if let Some(x) = mids[i] {
                        nf.v.push(x);
                        nf.uv.push((f.uv[i] + f.uv[(i + 1) % n]) * 0.5);
                    }
                }
                // Two opposite cut edges on a quad: split it across.
                let c: Vec<usize> = (0..n).filter(|i| mids[*i].is_some()).collect();
                if n == 4 && c.len() == 2 && c[1] - c[0] == 2 {
                    split_face(m, nf, mids[c[0]].unwrap(), mids[c[1]].unwrap());
                } else {
                    m.faces.push(nf);
                }
            }
        }
        let loose = std::mem::take(&mut m.loose);
        for e in loose {
            match mid.get(&ek(e[0], e[1])) {
                Some(x) => m.loose.extend([[e[0], *x], [*x, e[1]]]),
                None => m.loose.push(e),
            }
        }
        *s = Sel::from_verts(m, sv);
    }
}

/// Split a face between two of its own vertices.
fn split_face(m: &mut Mesh, f: Face, a: u32, b: u32) -> bool {
    let n = f.v.len();
    let (Some(i), Some(j)) = (f.v.iter().position(|x| *x == a), f.v.iter().position(|x| *x == b)) else {
        m.faces.push(f);
        return false;
    };
    if (i + 1) % n == j || (j + 1) % n == i || i == j {
        m.faces.push(f);
        return false;
    }
    for (s, e) in [(i, j), (j, i)] {
        let mut nf = Face::like(&[], &f);
        let mut k = s;
        loop {
            nf.v.push(f.v[k]);
            nf.uv.push(f.uv[k]);
            if k == e {
                break;
            }
            k = (k + 1) % n;
        }
        m.faces.push(nf);
    }
    true
}

/// Connect selected vertices across the faces they share (J).
pub fn connect(m: &mut Mesh, s: &mut Sel) {
    let sel = s.v.clone();
    let mut edges = vec![];
    for f in std::mem::take(&mut m.faces) {
        let c: Vec<u32> = f.v.iter().filter(|v| sel[**v as usize]).copied().collect();
        if c.len() == 2 {
            if split_face(m, f, c[0], c[1]) {
                edges.push([c[0], c[1]]);
            }
        } else {
            m.faces.push(f);
        }
    }
    *s = Sel::from_verts(m, (0..sel.len() as u32).filter(|i| sel[*i as usize]));
}

/// Slice faces with a plane. `faces`: None cuts everything. Optionally drop one side and cap the hole.
pub fn bisect(m: &mut Mesh, s: &mut Sel, p: Vec3, n: Vec3, only_sel: bool, clear: bool, fill: bool) {
    let n = n.normalize_or(Vec3::Z);
    let d: Vec<f32> = m.pos.iter().map(|q| { let x = (*q - p).dot(n); if x.abs() < 1e-5 { 0.0 } else { x } }).collect();
    let active: Vec<bool> = (0..m.faces.len()).map(|i| !only_sel || s.f[i]).collect();
    let mut cut: HashMap<Edge, u32> = HashMap::new();
    for (i, f) in m.faces.clone().iter().enumerate() {
        if !active[i] {
            continue;
        }
        for (a, b) in f.edges() {
            let (da, db) = (d[a as usize], d[b as usize]);
            if da * db < 0.0 && !cut.contains_key(&ek(a, b)) {
                let q = m.pos[a as usize].lerp(m.pos[b as usize], da / (da - db));
                let id = m.add(q);
                cut.insert(ek(a, b), id);
            }
        }
    }
    let on = |v: u32| v as usize >= d.len() || d[v as usize] == 0.0;
    let mut line = vec![];
    for (i, f) in std::mem::take(&mut m.faces).into_iter().enumerate() {
        let c = f.v.len();
        let mut nf = Face::like(&[], &f);
        for j in 0..c {
            let (a, b) = (f.v[j], f.v[(j + 1) % c]);
            nf.v.push(a);
            nf.uv.push(f.uv[j]);
            if let Some(x) = cut.get(&ek(a, b)) {
                let t = (d[a as usize] / (d[a as usize] - d[b as usize])).clamp(0.0, 1.0);
                nf.v.push(*x);
                nf.uv.push(f.uv[j].lerp(f.uv[(j + 1) % c], t));
            }
        }
        if active[i] {
            let o: Vec<u32> = nf.v.iter().filter(|v| on(**v)).copied().collect();
            if o.len() == 2 {
                line.push(o.clone());
                split_face(m, nf, o[0], o[1]);
                continue;
            }
        }
        m.faces.push(nf);
    }
    if clear {
        let side = |m: &Mesh, f: &Face| f.v.iter().map(|v| (m.pos[*v as usize] - p).dot(n)).sum::<f32>();
        let keep: Vec<bool> = m.faces.iter().map(|f| side(m, f) <= 1e-5).collect();
        let mut k = keep.iter();
        m.faces.retain(|_| *k.next().unwrap());
        let used: HashSet<Edge> = m.edges().into_iter().collect();
        let edges: Vec<Edge> = line.iter().map(|l| ek(l[0], l[1])).filter(|e| used.contains(e)).collect();
        *s = Sel::from_edges(m, edges);
        if fill {
            fill_holes_sel(m, s);
        }
        let sv = s.verts();
        let map = m.compact(&|_| false);
        *s = Sel::from_verts(m, sv.iter().filter_map(|v| map[*v as usize]));
    } else {
        let used: HashSet<Edge> = m.edges().into_iter().collect();
        *s = Sel::from_edges(m, line.iter().map(|l| ek(l[0], l[1])).filter(|e| used.contains(e)));
    }
}

// ---------------------------------------------------------------- loops, bridging, filling

/// Chain edges into ordered vertex loops. The bool is "closed".
pub fn chains(edges: &[Edge]) -> Vec<(Vec<u32>, bool)> {
    let mut adj: HashMap<u32, Vec<u32>> = HashMap::new();
    for e in edges {
        adj.entry(e[0]).or_default().push(e[1]);
        adj.entry(e[1]).or_default().push(e[0]);
    }
    let mut left: HashSet<Edge> = edges.iter().map(|e| ek(e[0], e[1])).collect();
    let mut keys: Vec<u32> = adj.keys().copied().collect();
    keys.sort_by_key(|k| (adj[k].len() != 1, *k));
    let mut out = vec![];
    for k in keys {
        while let Some(&n) = adj[&k].iter().find(|n| left.contains(&ek(k, **n))) {
            let mut l = vec![k, n];
            left.remove(&ek(k, n));
            let mut c = n;
            while let Some(&x) = adj[&c].iter().find(|x| left.contains(&ek(c, **x))) {
                left.remove(&ek(c, x));
                if x == k {
                    c = x;
                    break;
                }
                l.push(x);
                c = x;
            }
            out.push((l, c == k));
        }
    }
    out
}

pub fn bridge(m: &mut Mesh, s: &mut Sel, cuts: u32, twist: i32) -> bool {
    // With faces selected, bridge their outlines and remove them.
    let faces = s.faces();
    if !faces.is_empty() {
        let ef = m.edge_faces();
        let border: Vec<Edge> = s.e.iter().filter(|e| ef.get(*e).map_or(true, |l| l.iter().filter(|f| s.f[**f as usize]).count() < 2)).copied().collect();
        let mut i = 0;
        let f = s.f.clone();
        m.faces.retain(|_| { i += 1; !f[i - 1] });
        *s = Sel::from_edges(m, border);
    }
    let ch = chains(&s.e.iter().copied().collect::<Vec<_>>());
    if ch.len() < 2 {
        return false;
    }
    let first = m.faces.len();
    for w in ch.windows(2) {
        let ((mut a, closed), (mut b, cb)) = (w[0].clone(), w[1].clone());
        if closed != cb {
            continue;
        }
        if a.len() < b.len() {
            std::mem::swap(&mut a, &mut b);
        }
        let (na, nb) = (a.len(), b.len());
        // Best alignment: try both directions and, for loops, every offset.
        let mut best = (f32::MAX, false, 0usize);
        for r in [false, true] {
            for o in 0..if closed { nb } else { 1 } {
                let c: f32 = (0..na)
                    .map(|i| {
                        let j = i * nb / na;
                        let j = if r { (nb - 1 - j + o) % nb } else { (j + o) % nb };
                        m.pos[a[i] as usize].distance_squared(m.pos[b[j] as usize])
                    })
                    .sum();
                if c < best.0 {
                    best = (c, r, o);
                }
            }
        }
        if closed {
            best.2 = (best.2 as i32 + twist).rem_euclid(nb as i32) as usize;
        }
        let bi = |i: usize| { let j = i * nb / na; if best.1 { b[(nb - 1 - j + best.2) % nb] } else { b[(j + best.2) % nb] } };
        let cuts = cuts.min(32) as usize;
        let rows: Vec<Vec<u32>> = (0..na)
            .map(|i| {
                let (p, q) = (a[i], bi(i));
                let mut l = vec![p];
                for c in 1..=cuts {
                    let x = m.pos[p as usize].lerp(m.pos[q as usize], c as f32 / (cuts + 1) as f32);
                    l.push(m.add(x));
                }
                l.push(q);
                l
            })
            .collect();
        for i in 0..if closed { na } else { na - 1 } {
            let j = (i + 1) % na;
            for c in 0..=cuts {
                let mut v: Vec<u32> = vec![rows[i][c], rows[j][c], rows[j][c + 1], rows[i][c + 1]];
                v.dedup();
                if v.first() == v.last() { v.pop(); }
                if v.len() > 2 {
                    m.face(&v);
                }
            }
        }
    }
    orient_new(m, first);
    m.weld(1e-6, None);
    clean(m);
    let sel: Vec<usize> = (first.min(m.faces.len())..m.faces.len()).collect();
    *s = Sel::from_faces(m, sel);
    true
}

/// Match winding of faces added after `first` with the faces they touch.
fn orient_new(m: &mut Mesh, first: usize) {
    let he: HashSet<(u32, u32)> = m.faces[..first].iter().flat_map(|f| f.edges().collect::<Vec<_>>()).collect();
    let mut bad = 0i32;
    for f in &m.faces[first..] {
        for (a, b) in f.edges() {
            if he.contains(&(a, b)) { bad += 1 }
            if he.contains(&(b, a)) { bad -= 1 }
        }
    }
    if bad > 0 {
        m.faces[first..].iter_mut().for_each(flip);
    }
}

/// F: make an edge from two vertices, or a face from the selected loop.
pub fn fill(m: &mut Mesh, s: &mut Sel) -> bool {
    let vs = s.verts();
    if vs.len() == 2 {
        let e = ek(vs[0], vs[1]);
        if s.e.contains(&e) {
            return false;
        }
        m.loose.push(e);
        s.flush(m, SelMode::Vert);
        return true;
    }
    if vs.len() < 3 {
        return false;
    }
    let ef = m.edge_faces();
    let open: Vec<Edge> = s.e.iter().filter(|e| ef.get(*e).map_or(0, |l| l.len()) < 2).copied().collect();
    let first = m.faces.len();
    let ch = chains(&open);
    for (l, closed) in &ch {
        if l.len() > 2 && (*closed || ch.len() == 1) {
            m.face(l);
        }
    }
    if m.faces.len() == first {
        // Loose vertices: order them around their centre.
        let c = vs.iter().map(|v| m.pos[*v as usize]).sum::<Vec3>() / vs.len() as f32;
        let mut n = Vec3::ZERO;
        for i in 0..vs.len() {
            for j in 0..i {
                let x = (m.pos[vs[i] as usize] - c).cross(m.pos[vs[j] as usize] - c);
                n += if x.dot(n) < 0.0 { -x } else { x };
            }
        }
        let n = n.normalize_or(Vec3::Z);
        let ax = n.any_orthonormal_vector();
        let ay = n.cross(ax);
        let mut o = vs.clone();
        o.sort_by(|a, b| {
            let f = |v: &u32| { let q = m.pos[*v as usize] - c; q.dot(ay).atan2(q.dot(ax)) };
            f(a).total_cmp(&f(b))
        });
        m.face(&o);
    }
    orient_new(m, first);
    drop_covered_loose(m);
    let r = first..m.faces.len();
    uv_box(m, Some(&r.clone().collect::<Vec<_>>()), 0.5);
    *s = Sel::from_faces(m, r);
    true
}

fn drop_covered_loose(m: &mut Mesh) {
    let ef = m.edge_faces();
    m.loose.retain(|e| !ef.contains_key(&ek(e[0], e[1])));
}

fn fill_holes_sel(m: &mut Mesh, s: &Sel) {
    let ef = m.edge_faces();
    let open: Vec<Edge> = s.e.iter().filter(|e| ef.get(*e).map_or(0, |l| l.len()) == 1).copied().collect();
    let he: HashSet<(u32, u32)> = m.faces.iter().flat_map(|f| f.edges().collect::<Vec<_>>()).collect();
    for (mut l, closed) in chains(&open) {
        if closed && l.len() > 2 {
            if he.contains(&(l[0], l[1])) {
                l.reverse();
            }
            let first = m.faces.len();
            m.face(&l);
            uv_box(m, Some(&[first]), 0.5);
        }
    }
}

/// Close every open boundary loop in the mesh.
pub fn fill_all_holes(m: &mut Mesh) -> usize {
    let n = m.faces.len();
    let s = Sel::all(m);
    fill_holes_sel(m, &s);
    m.faces.len() - n
}

/// Fill the selected loop with a grid of quads (needs an even number of edges).
pub fn grid_fill(m: &mut Mesh, s: &mut Sel) -> bool {
    let ch = chains(&s.e.iter().copied().collect::<Vec<_>>());
    let Some((l, true)) = ch.first().cloned() else { return false };
    let n = l.len();
    if n < 4 || n % 2 == 1 {
        return false;
    }
    let w = n / 4;
    let h = n / 2 - w;
    // Walk: bottom (w), right (h), top (w), left (h)
    let at = |i: usize| l[i % n];
    let mut g = vec![vec![0u32; w + 1]; h + 1];
    for x in 0..=w { g[0][x] = at(x); g[h][x] = at(n - h - x); }
    for y in 0..=h { g[y][w] = at(w + y); g[y][0] = at(n - y); }
    for y in 1..h {
        for x in 1..w {
            let p = |v: u32| m.pos[v as usize];
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let c = p(g[y][0]).lerp(p(g[y][w]), u) + p(g[0][x]).lerp(p(g[h][x]), u.max(v).min(v))
                - p(g[0][0]).lerp(p(g[0][w]), u).lerp(p(g[h][0]).lerp(p(g[h][w]), u), v);
            g[y][x] = m.add(c);
        }
    }
    let first = m.faces.len();
    for y in 0..h { for x in 0..w { m.face(&[g[y][x], g[y][x + 1], g[y + 1][x + 1], g[y + 1][x]]); } }
    orient_new(m, first);
    drop_covered_loose(m);
    let r = first..m.faces.len();
    uv_box(m, Some(&r.clone().collect::<Vec<_>>()), 0.5);
    *s = Sel::from_faces(m, r);
    true
}

/// Alt-click loop: follow edges straight through four-way junctions, or around a boundary.
pub fn edge_loop(m: &Mesh, e: Edge) -> Vec<Edge> {
    let ef = m.edge_faces();
    let nb = m.neighbors();
    let boundary = |e: Edge| ef.get(&e).map_or(0, |l| l.len()) < 2;
    let start = ek(e[0], e[1]);
    let mut out = vec![start];
    for (a, b) in [(e[0], e[1]), (e[1], e[0])] {
        let (mut p, mut c) = (a, b);
        loop {
            let cur = ek(p, c);
            let nx = if boundary(start) {
                nb[c as usize].iter().copied().find(|n| *n != p && boundary(ek(c, *n)))
            } else if nb[c as usize].len() == 4 {
                let l = &ef[&cur];
                nb[c as usize].iter().copied().find(|n| *n != p && ef.get(&ek(c, *n)).is_some_and(|k| k.iter().all(|f| !l.contains(f))))
            } else {
                None
            };
            let Some(n) = nx else { break };
            if out.contains(&ek(c, n)) {
                break;
            }
            out.push(ek(c, n));
            (p, c) = (c, n);
        }
    }
    out
}

// ---------------------------------------------------------------- merge, delete, dissolve

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MergeAt { Center, First, Last, Collapse }

pub fn merge(m: &mut Mesh, s: &mut Sel, at: MergeAt) {
    let vs = s.verts();
    if vs.len() < 2 {
        return;
    }
    let mut groups = vec![vs.clone()];
    if at == MergeAt::Collapse {
        let mut uf = Uf::new(m.pos.len());
        s.e.iter().for_each(|e| uf.union(e[0], e[1]));
        let mut g: HashMap<u32, Vec<u32>> = HashMap::new();
        vs.iter().for_each(|v| g.entry(uf.find(*v)).or_default().push(*v));
        groups = g.into_values().collect();
    }
    let mut map: Vec<u32> = (0..m.pos.len() as u32).collect();
    let mut keep = vec![];
    for g in groups {
        let p = match at {
            MergeAt::First => m.pos[g[0] as usize],
            MergeAt::Last => m.pos[*g.last().unwrap() as usize],
            _ => g.iter().map(|v| m.pos[*v as usize]).sum::<Vec3>() / g.len() as f32,
        };
        m.pos[g[0] as usize] = p;
        g.iter().for_each(|v| map[*v as usize] = g[0]);
        keep.push(g[0]);
    }
    m.remap(&map);
    let mm = m.compact(&|v| map[v as usize] == v);
    *s = Sel::from_verts(m, keep.iter().filter_map(|k| mm[*k as usize]));
}

pub fn merge_by_distance(m: &mut Mesh, s: &mut Sel, d: f32) -> usize {
    let n = m.weld(d, Some(&s.v));
    *s = Sel::none(m);
    n
}

pub fn delete(m: &mut Mesh, s: &mut Sel, what: SelMode) {
    match what {
        SelMode::Vert => {
            m.faces.retain(|f| !f.v.iter().any(|v| s.v[*v as usize]));
            m.loose.retain(|e| !s.v[e[0] as usize] && !s.v[e[1] as usize]);
        }
        SelMode::Edge => {
            m.faces.retain(|f| !f.edges().any(|(a, b)| s.e.contains(&ek(a, b))));
            m.loose.retain(|e| !s.e.contains(&ek(e[0], e[1])));
        }
        SelMode::Face => {
            let mut i = 0;
            m.faces.retain(|_| { i += 1; !s.f[i - 1] });
        }
    }
    let sv = s.v.clone();
    m.compact(&|v| !sv[v as usize]);
    *s = Sel::none(m);
}

/// Remove edges/vertices while keeping the surface, by joining the faces around them.
pub fn dissolve(m: &mut Mesh, s: &mut Sel, mode: SelMode) {
    let mut uf = Uf::new(m.faces.len());
    let ef = m.edge_faces();
    let mut hit = vec![false; m.faces.len()];
    let mut join = |l: &[u32]| {
        for w in l.windows(2) {
            uf.union(w[0], w[1]);
            hit[w[0] as usize] = true;
            hit[w[1] as usize] = true;
        }
    };
    match mode {
        SelMode::Face => {
            for (e, l) in &ef {
                if s.e.contains(e) && l.len() == 2 && l.iter().all(|f| s.f[*f as usize]) {
                    join(l);
                }
            }
        }
        SelMode::Edge => s.e.iter().filter_map(|e| ef.get(e)).filter(|l| l.len() == 2).for_each(|l| join(l)),
        SelMode::Vert => {
            let mut vf: HashMap<u32, Vec<u32>> = HashMap::new();
            for (i, f) in m.faces.iter().enumerate() {
                f.v.iter().filter(|v| s.v[**v as usize]).for_each(|v| vf.entry(*v).or_default().push(i as u32));
            }
            vf.values().for_each(|l| join(l));
        }
    }
    let mut groups: HashMap<u32, Vec<usize>> = HashMap::new();
    for i in 0..m.faces.len() {
        if hit[i] {
            groups.entry(uf.find(i as u32)).or_default().push(i);
        }
    }
    let mut dead = vec![false; m.faces.len()];
    let mut add = vec![];
    for g in groups.values() {
        let he: HashSet<(u32, u32)> = g.iter().flat_map(|f| m.faces[*f].edges().collect::<Vec<_>>()).collect();
        let mut next = HashMap::new();
        let mut simple = true;
        for &(a, b) in &he {
            if !he.contains(&(b, a)) {
                simple &= next.insert(a, b).is_none();
            }
        }
        let Some(&st) = next.keys().min() else { continue };
        let (mut l, mut c) = (vec![], st);
        while let Some(n) = next.remove(&c) {
            l.push(c);
            c = n;
        }
        if !simple || !next.is_empty() || c != st {
            continue; // Not a disc: leave it alone.
        }
        let uvs: HashMap<u32, Vec2> = g.iter().flat_map(|f| { let f = &m.faces[*f]; f.v.iter().copied().zip(f.uv.iter().copied()).collect::<Vec<_>>() }).collect();
        let mut nf = Face::like(&l, &m.faces[g[0]]);
        nf.uv = l.iter().map(|v| uvs[v]).collect();
        g.iter().for_each(|f| dead[*f] = true);
        add.push(nf);
    }
    let mut i = 0;
    m.faces.retain(|_| { i += 1; !dead[i - 1] });
    m.faces.extend(add);
    // Two-edge vertices left on dissolved edges carry no shape.
    if mode != SelMode::Face {
        let nb = m.neighbors();
        let two = |v: u32| s.v[v as usize] && nb[v as usize].len() == 2;
        let min_ok: Vec<bool> = m.faces.iter().map(|f| f.v.iter().filter(|v| !two(**v)).count() >= 3).collect();
        let mut blocked = HashSet::new();
        m.faces.iter().zip(&min_ok).filter(|x| !*x.1).for_each(|x| blocked.extend(x.0.v.iter().copied()));
        for f in &mut m.faces {
            let keep: SmallVec<[bool; 8]> = f.v.iter().map(|v| !two(*v) || blocked.contains(v)).collect();
            let mut k = keep.iter();
            f.v.retain(|_| *k.next().unwrap());
            let mut k = keep.iter();
            f.uv.retain(|_| *k.next().unwrap());
        }
    }
    let sv = s.v.clone();
    let map = m.compact(&|v| !sv[v as usize]);
    *s = Sel::from_verts(m, (0..sv.len()).filter(|i| sv[*i]).filter_map(|i| map[i]));
}

/// Puts faces that belong together, going by `from`, back into as few as possible. One with a hole keeps the cuts it needs.
pub fn rejoin(m: &mut Mesh, from: &[u32]) {
    let mut groups: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, k) in from.iter().enumerate() { groups.entry(*k).or_default().push(i); }
    let mut dead = vec![false; m.faces.len()];
    let mut loosened = HashSet::new();
    for g in groups.into_values().filter(|g| g.len() > 1) {
        let mut l: Vec<Option<Vec<(u32, Vec2)>>> = g.iter().map(|i| Some(m.faces[*i].v.iter().copied().zip(m.faces[*i].uv.iter().copied()).collect())).collect();
        let edges = |p: &[(u32, Vec2)]| -> Vec<(u32, u32)> { (0..p.len()).map(|i| (p[i].0, p[(i + 1) % p.len()].0)).collect() };
        let mut owner: HashMap<(u32, u32), usize> = HashMap::new();
        for (i, p) in l.iter().enumerate() { for e in edges(p.as_ref().unwrap()) { owner.insert(e, i); } }
        for i in 0..l.len() {
            let Some(mut p) = l[i].take() else { continue };
            let mut no: HashSet<usize> = HashSet::new();
            while let Some((j, q)) = edges(&p).into_iter().find_map(|(a, b)| { let j = *owner.get(&(b, a))?; if j == i || no.contains(&j) { return None; } let q = l[j].as_ref().and_then(|o| one_of(&p, o)); if q.is_none() { no.insert(j); } q.map(|q| (j, q)) }) {
                p = q;
                l[j] = None;
                dead[g[j]] = true;
                for e in edges(&p) { owner.insert(e, i); }
                // What didn't fit before may fit now.
                no.clear();
            }
            l[i] = Some(p);
        }
        for (i, p) in g.iter().zip(l) { let Some(p) = p else { continue }; let f = &mut m.faces[*i]; if f.v.len() != p.len() || !f.v.iter().zip(&p).all(|x| *x.0 == x.1.0) { f.v = p.iter().map(|x| x.0).collect(); f.uv = p.iter().map(|x| x.1).collect(); loosened.extend(p.iter().map(|x| x.0)); } }
    }
    let mut i = 0;
    m.faces.retain(|_| { i += 1; !dead[i - 1] });
    // Points left halfway along straight edges say nothing about the shape.
    let nb = m.neighbors();
    let idle: HashSet<u32> = loosened.into_iter().filter(|v| { let n = &nb[*v as usize]; n.len() == 2 && { let p = m.pos[*v as usize]; let (a, b) = ((m.pos[n[0] as usize] - p).normalize_or_zero(), (m.pos[n[1] as usize] - p).normalize_or_zero()); a.dot(b) < -0.999999 } }).collect();
    if idle.is_empty() { return; }
    let keep: HashSet<u32> = m.faces.iter().filter(|f| f.v.iter().filter(|v| !idle.contains(v)).count() < 3).flat_map(|f| f.v.to_vec()).collect();
    for f in &mut m.faces { if f.v.iter().any(|v| idle.contains(v) && !keep.contains(v)) { let l: Vec<(u32, Vec2)> = f.v.iter().copied().zip(f.uv.iter().copied()).filter(|x| !idle.contains(&x.0) || keep.contains(&x.0)).collect(); f.v = l.iter().map(|x| x.0).collect(); f.uv = l.iter().map(|x| x.1).collect(); } }
}
/// Two polygons as one, if that has a single outline without touching itself.
fn one_of(a: &[(u32, Vec2)], b: &[(u32, Vec2)]) -> Option<Vec<(u32, Vec2)>> {
    let e = |l: &[(u32, Vec2)]| -> Vec<(u32, u32)> { (0..l.len()).map(|i| (l[i].0, l[(i + 1) % l.len()].0)).collect() };
    let (ea, eb) = (e(a), e(b));
    let (sa, sb): (HashSet<_>, HashSet<_>) = (ea.iter().copied().collect(), eb.iter().copied().collect());
    let mut next: HashMap<u32, (u32, Vec2)> = HashMap::with_capacity(a.len() + b.len());
    for (l, p, o) in [(&ea, a, &sb), (&eb, b, &sa)] { for (x, q) in l.iter().zip(p) { if !o.contains(&(x.1, x.0)) && next.insert(x.0, (x.1, q.1)).is_some() { return None; } } }
    let n = next.len();
    if n < 3 || n == a.len() + b.len() { return None; }
    let st = *a.iter().map(|x| &x.0).find(|x| next.contains_key(x))?;
    let (mut c, mut out) = (st, Vec::with_capacity(n));
    loop {
        let (to, uv) = next.remove(&c)?;
        out.push((c, uv));
        c = to;
        if c == st { break; }
    }
    (out.len() == n).then_some(out)
}

/// Join flat neighbouring faces everywhere (limited dissolve).
pub fn dissolve_limited(m: &mut Mesh, s: &mut Sel, angle: f32) {
    let ef = m.edge_faces();
    let c = angle.to_radians().cos();
    let e: Vec<Edge> = ef.iter().filter(|(_, l)| l.len() == 2 && m.face_normal(&m.faces[l[0] as usize]).dot(m.face_normal(&m.faces[l[1] as usize])) >= c).map(|(e, _)| *e).filter(|e| s.e.contains(e)).collect();
    let mut t = Sel::from_edges(m, e);
    dissolve(m, &mut t, SelMode::Edge);
    *s = t;
}

// ---------------------------------------------------------------- face tools

pub fn triangulate(m: &mut Mesh, s: &mut Sel) {
    let mut sel = vec![];
    let old = m.clone();
    m.faces.clear();
    for (i, f) in old.faces.iter().enumerate() {
        if s.f[i] && f.v.len() > 3 {
            for t in old.triangulate_face(f) {
                let mut n = Face::like(&[f.v[t[0]], f.v[t[1]], f.v[t[2]]], f);
                n.uv = t.iter().map(|k| f.uv[*k]).collect();
                sel.push(m.faces.len());
                m.faces.push(n);
            }
        } else {
            if s.f[i] { sel.push(m.faces.len()); }
            m.faces.push(f.clone());
        }
    }
    *s = Sel::from_faces(m, sel);
}

pub fn tris_to_quads(m: &mut Mesh, s: &mut Sel, angle: f32) {
    let ef = m.edge_faces();
    let lim = angle.to_radians().cos();
    let mut cand: Vec<(f32, Edge)> = ef
        .iter()
        .filter(|(_, l)| l.len() == 2 && l.iter().all(|f| s.f[*f as usize] && m.faces[*f as usize].v.len() == 3))
        .filter_map(|(e, l)| {
            let (f, g) = (&m.faces[l[0] as usize], &m.faces[l[1] as usize]);
            let d = m.face_normal(f).dot(m.face_normal(g));
            let o = |x: &Face| x.v.iter().copied().find(|v| !e.contains(v)).unwrap();
            // Prefer pairs whose corners are close to square.
            let q = [e[0], o(f), e[1], o(g)].map(|v| m.pos[v as usize]);
            let mut err = 0.0f32;
            for i in 0..4 { err = err.max((q[(i + 3) % 4] - q[i]).normalize_or_zero().dot((q[(i + 1) % 4] - q[i]).normalize_or_zero()).abs()); }
            (d >= lim && err < 0.95).then_some((err, *e))
        })
        .collect();
    cand.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut used = HashSet::new();
    let mut pick = vec![];
    for (_, e) in cand {
        let l = &ef[&e];
        if l.iter().all(|f| !used.contains(f)) {
            used.extend(l.iter().copied());
            pick.push((e, l[0], l[1]));
        }
    }
    let mut add = vec![];
    for (e, f, g) in &pick {
        let (f, g) = (&m.faces[*f as usize], &m.faces[*g as usize]);
        let i = f.v.iter().position(|v| !e.contains(v)).unwrap();
        let o = g.v.iter().copied().find(|v| !e.contains(v)).unwrap();
        let (a, b, c) = (f.v[i], f.v[(i + 1) % 3], f.v[(i + 2) % 3]);
        let mut n = Face::like(&[a, b, o, c], f);
        n.uv = [f.uv[i], f.uv[(i + 1) % 3], g.uv_of(o), f.uv[(i + 2) % 3]].into_iter().collect();
        add.push(n);
    }
    let sel = s.f.clone();
    let mut keep = vec![];
    let mut picked = vec![];
    for (i, f) in std::mem::take(&mut m.faces).into_iter().enumerate() {
        if !used.contains(&(i as u32)) {
            if sel[i] { picked.push(keep.len()); }
            keep.push(f);
        }
    }
    picked.extend(keep.len()..keep.len() + add.len());
    keep.extend(add);
    m.faces = keep;
    *s = Sel::from_faces(m, picked);
}

/// Put a vertex in the middle of each face and fan to it.
pub fn poke(m: &mut Mesh, s: &mut Sel, offset: f32) {
    let mut sel = vec![];
    for (i, f) in std::mem::take(&mut m.faces).into_iter().enumerate() {
        if !s.f[i] {
            m.faces.push(f);
            continue;
        }
        let n = f.v.len();
        let c = m.center(&f) + m.face_normal(&f) * offset;
        let c = m.add(c);
        let cu = f.uv.iter().sum::<Vec2>() / n as f32;
        for k in 0..n {
            let mut t = Face::like(&[f.v[k], f.v[(k + 1) % n], c], &f);
            t.uv = [f.uv[k], f.uv[(k + 1) % n], cu].into_iter().collect();
            sel.push(m.faces.len());
            m.faces.push(t);
        }
    }
    *s = Sel::from_faces(m, sel);
}

/// Make windings agree across each island and point outward.
pub fn recalc_normals(m: &mut Mesh, only: Option<&[bool]>, inside: bool) {
    let ef = m.edge_faces();
    let n = m.faces.len();
    let ok = |i: usize| only.map_or(true, |o| o[i]);
    let mut seen = vec![false; n];
    for st in 0..n {
        if seen[st] || !ok(st) {
            continue;
        }
        let mut q = VecDeque::from([st]);
        let mut isl = vec![];
        seen[st] = true;
        while let Some(i) = q.pop_front() {
            isl.push(i);
            let es: Vec<(u32, u32)> = m.faces[i].edges().collect();
            for (a, b) in es {
                let l = &ef[&ek(a, b)];
                if l.len() != 2 {
                    continue;
                }
                for &j in l {
                    let j = j as usize;
                    if j != i && !seen[j] && ok(j) {
                        seen[j] = true;
                        if m.faces[j].edges().any(|e| e == (a, b)) {
                            flip(&mut m.faces[j]);
                        }
                        q.push_back(j);
                    }
                }
            }
        }
        let c = isl.iter().map(|i| m.center(&m.faces[*i])).sum::<Vec3>() / isl.len() as f32;
        let vol: f32 = isl.iter().map(|i| { let f = &m.faces[*i]; m.face_normal_raw(f).dot(m.center(f) - c) }).sum();
        if (vol < 0.0) != inside {
            isl.iter().for_each(|i| flip(&mut m.faces[*i]));
        }
    }
}

pub fn smooth_verts(m: &mut Mesh, only: Option<&[bool]>, factor: f32, iters: u32) {
    let nb = m.neighbors();
    for _ in 0..iters {
        let old = m.pos.clone();
        for i in 0..old.len() {
            if only.map_or(true, |o| o[i]) && !nb[i].is_empty() {
                let a = nb[i].iter().map(|x| old[*x as usize]).sum::<Vec3>() / nb[i].len() as f32;
                m.pos[i] = old[i].lerp(a, factor);
            }
        }
    }
}

pub fn shrink_fatten(m: &mut Mesh, s: &Sel, d: f32) {
    let n = m.vertex_normals();
    for v in s.verts() {
        m.pos[v as usize] += n[v as usize] * d;
    }
}

pub fn to_sphere(m: &mut Mesh, s: &Sel, f: f32) {
    let vs = s.verts();
    let c = vs.iter().map(|v| m.pos[*v as usize]).sum::<Vec3>() / vs.len().max(1) as f32;
    let r = vs.iter().map(|v| m.pos[*v as usize].distance(c)).sum::<f32>() / vs.len().max(1) as f32;
    for v in vs {
        let p = &mut m.pos[v as usize];
        *p = p.lerp(c + (*p - c).normalize_or_zero() * r, f);
    }
}

pub fn randomize(m: &mut Mesh, s: &Sel, amt: f32, seed: u32) {
    for v in s.verts() {
        m.pos[v as usize] += Vec3::new(hash(v, seed), hash(v, seed + 71), hash(v, seed + 137)) * amt;
    }
}
/// Repeatable noise in -1..1.
pub fn hash(i: u32, seed: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ seed.wrapping_mul(0x85EB_CA77);
    x ^= x >> 15; x = x.wrapping_mul(0x2C1B_3C6D); x ^= x >> 12; x = x.wrapping_mul(0x297A_2D39); x ^= x >> 15;
    x as f32 / u32::MAX as f32 * 2.0 - 1.0
}

pub fn duplicate(m: &mut Mesh, s: &mut Sel) {
    let mut map = HashMap::new();
    for v in s.verts() {
        let p = m.pos[v as usize];
        map.insert(v, m.add(p));
    }
    let faces = s.faces();
    let covered: HashSet<Edge> = faces.iter().flat_map(|f| m.faces[*f].edges().map(|(a, b)| ek(a, b)).collect::<Vec<_>>()).collect();
    for f in faces {
        let mut c = m.faces[f].clone();
        c.v.iter_mut().for_each(|v| *v = map[v]);
        m.faces.push(c);
    }
    for e in &s.e {
        if !covered.contains(e) {
            m.loose.push([map[&e[0]], map[&e[1]]]);
        }
    }
    *s = Sel::from_verts(m, map.into_values());
}

/// Cut the selected faces out into their own mesh.
pub fn separate(m: &mut Mesh, s: &mut Sel) -> Mesh {
    let mut out = Mesh { pos: m.pos.clone(), crease: m.crease.clone(), ..Default::default() };
    out.faces = s.faces().into_iter().map(|f| m.faces[f].clone()).collect();
    out.compact(&|_| false);
    let mut i = 0;
    let f = s.f.clone();
    m.faces.retain(|_| { i += 1; !f[i - 1] });
    clean(m);
    *s = Sel::none(m);
    out
}

/// Detach without leaving the object (split / rip).
pub fn split(m: &mut Mesh, s: &mut Sel) {
    let faces = s.faces();
    let mut map: HashMap<u32, u32> = HashMap::new();
    for f in &faces {
        for k in 0..m.faces[*f].v.len() {
            let v = m.faces[*f].v[k];
            let n = match map.get(&v) { Some(n) => *n, None => { let p = m.pos[v as usize]; let n = m.add(p); map.insert(v, n); n } };
            m.faces[*f].v[k] = n;
        }
    }
    clean(m);
    *s = Sel::from_faces(m, faces);
}

/// Sweep the selection around an axis. `height` turns it into a screw.
pub fn spin(m: &mut Mesh, s: &mut Sel, center: Vec3, axis: Vec3, angle: f32, steps: u32, height: f32) {
    let steps = steps.clamp(1, 512);
    let axis = axis.normalize_or(Vec3::Z);
    let faces = s.faces();
    if !faces.is_empty() {
        for _ in 0..steps {
            extrude(m, s, Vec3::ZERO, false, 0.0);
            let t = Mat4::from_translation(center + axis * height / steps as f32) * Mat4::from_quat(Quat::from_axis_angle(axis, angle / steps as f32)) * Mat4::from_translation(-center);
            for v in s.verts() { m.pos[v as usize] = t.transform_point3(m.pos[v as usize]); }
        }
        return;
    }
    let edges: Vec<Edge> = s.e.iter().copied().collect();
    if edges.is_empty() { return; }
    let vs: Vec<u32> = edges.iter().flatten().copied().collect::<HashSet<_>>().into_iter().collect();
    let closed = (angle.abs() - std::f32::consts::TAU).abs() < 1e-3 && height == 0.0;
    let mut prev: HashMap<u32, u32> = vs.iter().map(|v| (*v, *v)).collect();
    let first = prev.clone();
    let mut sel = vec![];
    let base = m.pos.clone();
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let x = Mat4::from_translation(center + axis * height * t) * Mat4::from_quat(Quat::from_axis_angle(axis, angle * t)) * Mat4::from_translation(-center);
        let cur: HashMap<u32, u32> = if closed && i == steps { first.clone() } else { vs.iter().map(|v| (*v, m.add(x.transform_point3(base[*v as usize])))).collect() };
        for e in &edges {
            sel.push(m.faces.len());
            let mut f = Face::new(&[prev[&e[0]], prev[&e[1]], cur[&e[1]], cur[&e[0]]]);
            f.smooth = true;
            m.faces.push(f);
        }
        prev = cur;
    }
    drop_covered_loose(m);
    m.weld(1e-5, None);
    let mut mask = vec![false; m.faces.len()];
    for i in sel { if i < mask.len() { mask[i] = true; } }
    recalc_normals(m, None, false);
    *s = Sel::from_faces(m, (0..mask.len()).filter(|i| mask[*i]));
}

// ---------------------------------------------------------------- UVs

/// Cube projection.
pub fn uv_box(m: &mut Mesh, faces: Option<&[usize]>, k: f32) {
    let all: Vec<usize>;
    let list = match faces { Some(f) => f, None => { all = (0..m.faces.len()).collect(); &all } };
    for &i in list {
        let n = m.face_normal(&m.faces[i]);
        let a = n.abs();
        let uv = m.faces[i].v.iter().map(|v| {
            let p = m.pos[*v as usize];
            let q = if a.z >= a.x && a.z >= a.y { Vec2::new(p.x, p.y * n.z.signum()) } else if a.x >= a.y { Vec2::new(p.y * n.x.signum(), p.z) } else { Vec2::new(-p.x * n.y.signum(), p.z) };
            q * k + 0.5
        }).collect();
        m.faces[i].uv = uv;
    }
}
pub fn uv_plane(m: &mut Mesh, faces: &[usize], right: Vec3, up: Vec3) {
    let p = |v: u32| { let q = m.pos[v as usize]; Vec2::new(q.dot(right), q.dot(up)) };
    let (mut a, mut b) = (Vec2::MAX, Vec2::MIN);
    faces.iter().flat_map(|f| &m.faces[*f].v).for_each(|v| { a = a.min(p(*v)); b = b.max(p(*v)); });
    let k = 1.0 / (b - a).max_element().max(1e-6);
    let uvs: Vec<_> = faces.iter().map(|f| m.faces[*f].v.iter().map(|v| (p(*v) - a) * k).collect()).collect();
    faces.iter().zip(uvs).for_each(|(f, u)| m.faces[*f].uv = u);
}
/// Cylinder (`sphere` false) or sphere projection around Z.
pub fn uv_round(m: &mut Mesh, faces: &[usize], sphere: bool) {
    let (a, b) = m.bounds();
    let c = (a + b) * 0.5;
    for &i in faces {
        let mut uv: SmallVec<[Vec2; 4]> = m.faces[i].v.iter().map(|v| {
            let p = m.pos[*v as usize] - c;
            let u = p.y.atan2(p.x) / std::f32::consts::TAU + 0.5;
            let w = if sphere { (p.normalize_or_zero().z).asin() / std::f32::consts::PI + 0.5 } else { (p.z + c.z - a.z) / (b.z - a.z).max(1e-6) };
            Vec2::new(u, w)
        }).collect();
        // Keep faces that straddle the seam in one piece.
        let hi = uv.iter().map(|u| u.x).fold(0.0, f32::max);
        uv.iter_mut().for_each(|u| if hi - u.x > 0.5 { u.x += 1.0 });
        m.faces[i].uv = uv;
    }
}
/// Smart unwrap: grow charts of similar facing, flatten each, then shelf-pack into 0..1.
pub fn uv_smart(m: &mut Mesh, faces: &[usize], angle: f32, margin: f32) {
    let ef = m.edge_faces();
    let lim = angle.to_radians().cos();
    let want: HashSet<usize> = faces.iter().copied().collect();
    let mut order = faces.to_vec();
    order.sort_by(|a, b| m.face_normal_raw(&m.faces[*b]).length_squared().total_cmp(&m.face_normal_raw(&m.faces[*a]).length_squared()));
    let mut seen = HashSet::new();
    let mut charts: Vec<(Vec<usize>, Vec2, Vec<SmallVec<[Vec2; 4]>>)> = vec![];
    for st in order {
        if !seen.insert(st) { continue; }
        let n = m.face_normal(&m.faces[st]);
        let mut q = VecDeque::from([st]);
        let mut l = vec![];
        while let Some(i) = q.pop_front() {
            l.push(i);
            for (a, b) in m.faces[i].edges() {
                for &j in &ef[&ek(a, b)] {
                    let j = j as usize;
                    if want.contains(&j) && !seen.contains(&j) && m.face_normal(&m.faces[j]).dot(n) > lim { seen.insert(j); q.push_back(j); }
                }
            }
        }
        let up = if n.z.abs() > 0.9 { Vec3::Y } else { Vec3::Z };
        let r = up.cross(n).normalize_or(Vec3::X);
        let u = n.cross(r);
        let mut uv: Vec<SmallVec<[Vec2; 4]>> = l.iter().map(|f| m.faces[*f].v.iter().map(|v| { let p = m.pos[*v as usize]; Vec2::new(p.dot(r), p.dot(u)) }).collect()).collect();
        let (a, b) = uv.iter().flatten().fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        uv.iter_mut().flatten().for_each(|p| *p -= a);
        charts.push((l, b - a, uv));
    }
    if charts.is_empty() { return; }
    charts.sort_by(|a, b| b.1.y.total_cmp(&a.1.y));
    let area: f32 = charts.iter().map(|c| c.1.x * c.1.y).sum();
    let widest = charts.iter().map(|c| c.1.x).fold(0.0, f32::max);
    let mar = margin * area.sqrt().max(1e-6);
    // Try a few sheet widths and keep the squarest packing.
    let pack = |w: f32| { let (mut x, mut y, mut h, mut mx) = (0.0f32, 0.0f32, 0.0f32, 0.0f32); let mut at = vec![]; for c in &charts { if x > 0.0 && x + c.1.x > w { y += h + mar; x = 0.0; h = 0.0; } at.push(Vec2::new(x, y)); x += c.1.x + mar; h = h.max(c.1.y); mx = mx.max(x - mar); } (mx.max(y + h), at) };
    let best = (0..12).map(|i| pack((area.sqrt() * (0.9 + i as f32 * 0.1)).max(widest))).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    for ((l, _, uv), at) in charts.into_iter().zip(best.1) {
        for (f, mut u) in l.into_iter().zip(uv) {
            u.iter_mut().for_each(|p| *p = (*p + at) / best.0.max(1e-9));
            m.faces[f].uv = u;
        }
    }
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::prims::*;
    fn cube() -> Mesh { build(Prim::Cube, &Prim::Cube.defaults()) }
    fn solid(m: &Mesh, vol: f32) {
        m.check();
        assert!(m.is_closed(), "not closed: {} v {} f", m.pos.len(), m.faces.len());
        assert!((m.volume() - vol).abs() < 0.02 * vol.max(1.0), "volume {} want {vol}", m.volume());
    }
    #[test]
    fn extrude_and_inset() {
        let mut m = cube();
        let mut s = Sel::from_faces(&m, [1]);
        extrude(&mut m, &mut s, Vec3::ZERO, false, 1.0);
        solid(&m, 12.0);
        assert_eq!((m.pos.len(), m.faces.len()), (12, 10));
        inset(&mut m, &mut s, 0.5, 0.0, false);
        solid(&m, 12.0);
        extrude(&mut m, &mut s, Vec3::Z * -1.0, false, 0.0);
        solid(&m, 11.0);
        let mut m = cube();
        let mut s = Sel::all(&m);
        extrude_individual(&mut m, &mut s, 0.5);
        solid(&m, 8.0 + 6.0 * 2.0);
        let mut p = build(Prim::Plane, &Prim::Plane.defaults());
        let mut s = Sel::all(&p);
        extrude(&mut p, &mut s, Vec3::ZERO, false, 1.0);
        solid(&p, 4.0);
    }
    #[test]
    fn bevels_stay_closed() {
        for segs in [1, 4] {
            let mut m = cube();
            let mut s = Sel::all(&m);
            bevel(&mut m, &mut s, 0.2, segs, 0.5);
            m.check();
            assert!(m.is_closed());
            assert!(m.volume() < 8.0 && m.volume() > 7.0, "{}", m.volume());
            // one edge only: the ends must close too
            let mut m = cube();
            let mut s = Sel::from_edges(&m, [[4, 5]]);
            bevel(&mut m, &mut s, 0.2, segs, 0.5);
            m.check();
            assert!(m.is_closed(), "single edge, {segs} segs");
        }
        let mut m = cube();
        let mut s = Sel::from_faces(&m, [1]);
        bevel(&mut m, &mut s, 0.2, 3, 0.5);
        m.check();
        assert!(m.is_closed());
        let mut m = cube();
        let mut s = Sel::all(&m);
        bevel_verts(&mut m, &mut s, 0.3);
        solid(&m, 8.0 - 8.0 * 0.3f32.powi(3) / 6.0);
    }
    #[test]
    fn cutting() {
        let mut m = cube();
        let mut s = Sel::none(&m);
        loop_cut(&mut m, &mut s, [0, 4], 2, 0.0);
        solid(&m, 8.0);
        assert_eq!((m.pos.len(), m.faces.len()), (16, 14));
        let mut m = cube();
        let mut s = Sel::from_faces(&m, [1]);
        subdivide(&mut m, &mut s, 2, 0.0);
        solid(&m, 8.0);
        assert_eq!(s.faces().len(), 16);
        let mut m = cube();
        let mut s = Sel::none(&m);
        bisect(&mut m, &mut s, Vec3::Z * 0.5, Vec3::Z, false, true, true);
        solid(&m, 6.0);
        let mut m = cube();
        let mut s = Sel::none(&m);
        bisect(&mut m, &mut s, Vec3::ZERO, Vec3::new(1., 0.3, 0.2), false, false, false);
        solid(&m, 8.0);
    }
    #[test]
    fn topology_tools() {
        let mut m = cube();
        let mut s = Sel::all(&m);
        triangulate(&mut m, &mut s);
        assert_eq!(m.faces.len(), 12);
        tris_to_quads(&mut m, &mut s, 40.0);
        assert_eq!(m.faces.len(), 6);
        solid(&m, 8.0);
        subdivide(&mut m, &mut s, 2, 0.0);
        dissolve_limited(&mut m, &mut s, 5.0);
        solid(&m, 8.0);
        assert_eq!((m.pos.len(), m.faces.len()), (8, 6));
        // bridge two opposite faces: a square hole all the way through
        let mut m = cube();
        let mut s = Sel::from_faces(&m, [0, 1]);
        inset(&mut m, &mut s, 0.5, 0.0, true);
        assert!(bridge(&mut m, &mut s, 0, 0));
        solid(&m, 6.0);
        // delete + fill
        let mut m = cube();
        let mut s = Sel::from_faces(&m, [2]);
        delete(&mut m, &mut s, SelMode::Face);
        assert!(!m.is_closed());
        assert_eq!(fill_all_holes(&mut m), 1);
        solid(&m, 8.0);
        m.faces[1].v.reverse();
        m.faces[3].v.reverse();
        recalc_normals(&mut m, None, false);
        solid(&m, 8.0);
        let mut s = Sel::from_faces(&m, [0]);
        merge(&mut m, &mut s, MergeAt::Center);
        m.check();
        assert!(m.is_closed());
        assert_eq!(m.pos.len(), 5);
    }
    #[test]
    fn grids_and_spin() {
        let mut m = build(Prim::Circle, &PrimOpts { seg: 16, ..Prim::Circle.defaults() });
        m.loose = m.edges();
        m.faces.clear();
        let mut s = Sel::all(&m);
        assert!(grid_fill(&mut m, &mut s));
        m.check();
        assert_eq!(m.faces.len(), 16);
        let mut m = Mesh { pos: vec![Vec3::new(1., 0., -1.), Vec3::new(1., 0., 1.)], loose: vec![[0, 1]], ..Default::default() };
        let mut s = Sel::all(&m);
        spin(&mut m, &mut s, Vec3::ZERO, Vec3::Z, std::f32::consts::TAU, 16, 0.0);
        assert_eq!((m.pos.len(), m.faces.len()), (32, 16));
        let u = cube();
        let mut v = u.clone();
        uv_smart(&mut v, &(0..6).collect::<Vec<_>>(), 66.0, 0.02);
        assert!(v.faces.iter().flat_map(|f| &f.uv).all(|p| p.x >= -1e-4 && p.y >= -1e-4 && p.x <= 1.001 && p.y <= 1.001));
    }
}
