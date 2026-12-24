//! Non-destructive modifiers: each maps an input mesh to an output mesh.
use crate::{csg, mesh::*, ops};
use glam::{Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum BoolOp { Difference, Union, Intersect }
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Deform { Twist, Bend, Taper, Stretch }

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Mod {
    Subsurf { levels: u32 },
    Mirror { axis: [bool; 3], merge: f32, clip: bool },
    Array { count: u32, offset: Vec3, relative: bool },
    RadialArray { count: u32, axis: u8, angle: f32 },
    Solidify { thickness: f32, offset: f32 },
    Bevel { width: f32, segs: u32, angle: f32 },
    Boolean { op: BoolOp, target: Option<u64> },
    Decimate { ratio: f32 },
    Remesh { res: u32 },
    Smooth { factor: f32, iters: u32 },
    SimpleDeform { kind: Deform, axis: u8, amount: f32 },
    Displace { strength: f32, scale: f32, seed: u32 },
    Cast { factor: f32 },
    Wireframe { thickness: f32 },
    Skin { radius: f32, sides: u32, smooth: u32 },
    Screw { angle: f32, steps: u32, height: f32 },
    Triangulate,
    Weld { dist: f32 },
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Modifier { pub on: bool, pub m: Mod }

impl Mod {
    pub fn all() -> Vec<Mod> {
        use Mod::*;
        vec![
            Subsurf { levels: 2 }, Mirror { axis: [true, false, false], merge: 0.001, clip: true }, Array { count: 3, offset: Vec3::new(1.1, 0., 0.), relative: true },
            RadialArray { count: 6, axis: 2, angle: 360.0 }, Solidify { thickness: 0.1, offset: -1.0 }, Bevel { width: 0.08, segs: 3, angle: 30.0 },
            Boolean { op: BoolOp::Difference, target: None }, Decimate { ratio: 0.5 }, Remesh { res: 40 }, Smooth { factor: 0.5, iters: 4 },
            SimpleDeform { kind: Deform::Twist, axis: 2, amount: 45.0 }, Displace { strength: 0.2, scale: 1.0, seed: 1 }, Cast { factor: 0.5 },
            Wireframe { thickness: 0.05 }, Skin { radius: 0.1, sides: 12, smooth: 2 }, Screw { angle: 360.0, steps: 32, height: 0.0 }, Triangulate, Weld { dist: 0.001 },
        ]
    }
    pub fn name(&self) -> &'static str {
        use Mod::*;
        match self {
            Subsurf { .. } => "Subdivision Surface", Mirror { .. } => "Mirror", Array { .. } => "Array", RadialArray { .. } => "Radial Array", Solidify { .. } => "Solidify",
            Bevel { .. } => "Bevel", Boolean { .. } => "Boolean", Decimate { .. } => "Decimate", Remesh { .. } => "Remesh", Smooth { .. } => "Smooth",
            SimpleDeform { .. } => "Simple Deform", Displace { .. } => "Displace", Cast { .. } => "Cast to Sphere", Wireframe { .. } => "Wireframe", Skin { .. } => "Pipe / Skin",
            Screw { .. } => "Screw / Lathe", Triangulate => "Triangulate", Weld { .. } => "Weld",
        }
    }
    /// `other` is the Boolean target already moved into this object's space.
    pub fn apply(&self, m: &Mesh, other: Option<&Mesh>) -> Mesh {
        use Mod::*;
        let mut o = m.clone();
        match self {
            Subsurf { levels } => { for _ in 0..(*levels).min(5) { o = catmull_clark(&o); } if *levels > 0 { limit(&mut o); } }
            Mirror { axis, merge, clip } => for a in 0..3 { if axis[a] { mirror(&mut o, a, *merge, *clip); } },
            Array { count, offset, relative } => {
                let (a, b) = m.bounds();
                let step = if *relative { *offset * (b - a) } else { *offset };
                for i in 1..(*count).clamp(1, 1000) { let mut c = m.clone(); c.pos.iter_mut().for_each(|p| *p += step * i as f32); o.append(&c, 0); }
            }
            RadialArray { count, axis, angle } => {
                let n = (*count).clamp(1, 1000);
                let full = (angle.abs() - 360.0).abs() < 0.01;
                for i in 1..n {
                    let t = angle.to_radians() * i as f32 / if full { n } else { n - 1 } as f32;
                    let mut c = m.clone();
                    c.transform(Mat4::from_quat(Quat::from_axis_angle(Vec3::AXES[*axis as usize], t)));
                    o.append(&c, 0);
                }
            }
            Solidify { thickness, offset } => o = solidify(m, *thickness, *offset),
            Bevel { width, segs, angle } => {
                let ef = m.edge_faces();
                let c = angle.to_radians().cos();
                let e: Vec<Edge> = ef.iter().filter(|(_, l)| l.len() == 2 && m.face_normal(&m.faces[l[0] as usize]).dot(m.face_normal(&m.faces[l[1] as usize])) < c).map(|x| *x.0).collect();
                let mut s = ops::Sel::from_edges(m, e);
                ops::bevel(&mut o, &mut s, *width, *segs, 0.5);
            }
            Boolean { op, .. } => if let Some(t) = other { o = csg::boolean(m, t, *op); },
            Decimate { ratio } => o = decimate(m, *ratio),
            Remesh { res } => o = remesh(m, *res),
            Smooth { factor, iters } => ops::smooth_verts(&mut o, None, *factor, (*iters).min(100)),
            SimpleDeform { kind, axis, amount } => deform(&mut o, *kind, *axis as usize, *amount),
            Displace { strength, scale, seed } => {
                let n = m.vertex_normals();
                for i in 0..o.pos.len() { let p = o.pos[i] / scale.max(0.001); o.pos[i] += n[i] * (noise(p, *seed) + 0.5 * noise(p * 2.03, seed + 7)) * *strength; }
            }
            Cast { factor } => { let s = ops::Sel::all(&Mesh { pos: m.pos.clone(), ..Default::default() }); ops::to_sphere(&mut o, &s, *factor); }
            Wireframe { thickness } => o = pipes(m, thickness * 0.5, 4, 0, true),
            Skin { radius, sides, smooth } => o = pipes(m, *radius, *sides, *smooth, false),
            Screw { angle, steps, height } => {
                let mut s = ops::Sel::all(&o);
                s.f.iter_mut().for_each(|f| *f = false);
                o.faces.clear();
                o.loose = s.e.iter().copied().collect();
                ops::spin(&mut o, &mut s, Vec3::ZERO, Vec3::Z, angle.to_radians(), *steps, *height);
            }
            Triangulate => o = m.triangulated(),
            Weld { dist } => { o.weld(*dist, None); }
        }
        o
    }
}

pub fn catmull_clark(m: &Mesh) -> Mesh {
    let nv = m.pos.len();
    let ef = m.edge_faces();
    let mut o = Mesh { pos: vec![Vec3::ZERO; nv], faces: Vec::with_capacity(m.faces.len() * 4), ..Default::default() };
    // How long each edge stays sharp.
    let hard: HashMap<Edge, f32> = m.crease.iter().filter(|c| c.1 > 0.0).map(|(e, w)| (*e, 10.0 * w.min(1.0).powi(2))).collect();
    let mut sharp: HashMap<u32, (u32, f32, Vec3)> = HashMap::new();
    let cen: Vec<Vec3> = m.faces.iter().map(|f| m.center(f)).collect();
    let mut val = vec![0u32; nv];
    let mut fsum = vec![Vec3::ZERO; nv];
    let mut esum = vec![Vec3::ZERO; nv];
    let mut bsum = vec![Vec3::ZERO; nv];
    let mut bn = vec![0u32; nv];
    for (f, c) in m.faces.iter().zip(&cen) { for v in &f.v { fsum[*v as usize] += *c; val[*v as usize] += 1; } }
    let mut ep: HashMap<Edge, u32> = HashMap::with_capacity(ef.len());
    let fbase = nv as u32;
    o.pos.extend(&cen);
    for (e, l) in &ef {
        let (a, b) = (m.pos[e[0] as usize], m.pos[e[1] as usize]);
        let mid = (a + b) * 0.5;
        let p = if l.len() == 2 { (a + b + cen[l[0] as usize] + cen[l[1] as usize]) * 0.25 } else { bsum[e[0] as usize] += mid; bsum[e[1] as usize] += mid; bn[e[0] as usize] += 1; bn[e[1] as usize] += 1; mid };
        let p = match hard.get(e) { Some(h) if l.len() == 2 => { for v in e { let x = sharp.entry(*v).or_default(); *x = (x.0 + 1, x.1 + h, x.2 + mid); } p.lerp(mid, h.min(1.0)) } _ => p };
        esum[e[0] as usize] += mid;
        esum[e[1] as usize] += mid;
        ep.insert(*e, o.add(p));
    }
    for i in 0..nv {
        let n = val[i] as f32;
        o.pos[i] = if val[i] == 0 { m.pos[i] } else if bn[i] > 0 { if bn[i] == 2 { m.pos[i] * 0.5 + bsum[i] * 0.25 } else { m.pos[i] } } else { (fsum[i] / n + 2.0 * esum[i] / n + m.pos[i] * (n - 3.0)) / n };
        if let Some((k, h, s)) = sharp.get(&(i as u32)) {
            let edges = k + bn[i];
            if edges >= 2 { let to = if edges == 2 { m.pos[i] * 0.5 + (*s + bsum[i]) * 0.25 } else { m.pos[i] }; o.pos[i] = o.pos[i].lerp(to, (h / *k as f32).min(1.0)); }
        }
    }
    for (e, h) in &hard { if let (Some(p), true) = (ep.get(e), *h > 1.0) { let w = ((h - 1.0) / 10.0).sqrt(); o.crease.push((ek(e[0], *p), w)); o.crease.push((ek(e[1], *p), w)); } }
    for (i, f) in m.faces.iter().enumerate() {
        let n = f.v.len();
        let c = fbase + i as u32;
        let cu = f.uv.iter().sum::<Vec2>() / n as f32;
        for k in 0..n {
            let (p, x) = ((k + n - 1) % n, (k + 1) % n);
            let mut q = Face::like(&[f.v[k], ep[&ek(f.v[k], f.v[x])], c, ep[&ek(f.v[p], f.v[k])]], f);
            q.uv = [f.uv[k], (f.uv[k] + f.uv[x]) * 0.5, cu, (f.uv[k] + f.uv[p]) * 0.5].into_iter().collect();
            q.smooth = true;
            o.faces.push(q);
        }
    }
    let mut used = m.loose.clone();
    for e in used.drain(..) { let p = o.add((m.pos[e[0] as usize] + m.pos[e[1] as usize]) * 0.5); o.loose.push([e[0], p]); o.loose.push([p, e[1]]); }
    o
}

/// Moves the points of a subdivided mesh to where they would end up after endless levels, like Blender does.
fn limit(m: &mut Mesh) {
    let n = m.pos.len();
    let mut e = vec![(0u32, Vec3::ZERO); n];
    let mut f = vec![Vec3::ZERO; n];
    let mut rim = vec![(0u32, Vec3::ZERO); n];
    for q in &m.faces { if let [a, b, c, d] = q.v[..] { for (x, y) in [(a, c), (b, d), (c, a), (d, b)] { f[x as usize] += m.pos[y as usize]; } } }
    let hard: HashSet<Edge> = m.crease.iter().map(|c| c.0).collect();
    for (k, l) in m.edge_faces() {
        for (x, y) in [(k[0], k[1]), (k[1], k[0])] {
            let (x, y) = (x as usize, m.pos[y as usize]);
            e[x].0 += 1; e[x].1 += y;
            if l.len() != 2 || hard.contains(&k) { rim[x].0 += 1; rim[x].1 += y; }
        }
    }
    let old = m.pos.clone();
    for i in 0..n {
        let k = e[i].0 as f32;
        m.pos[i] = match rim[i].0 { 0 if k >= 3.0 => (old[i] * k * k + e[i].1 * 4.0 + f[i]) / (k * (k + 5.0)), 2 => (old[i] * 4.0 + rim[i].1) / 6.0, _ => old[i] };
    }
}

fn mirror(m: &mut Mesh, a: usize, merge: f32, clip: bool) {
    if clip && m.pos.iter().any(|p| p[a] > merge) && m.pos.iter().any(|p| p[a] < -merge) {
        // Keep the positive half so both sides never overlap.
        let mut s = ops::Sel::none(m);
        ops::bisect(m, &mut s, Vec3::ZERO, -Vec3::AXES[a], false, true, false);
    }
    let n = m.pos.len();
    let mut c = m.clone();
    c.pos.iter_mut().for_each(|p| p[a] = -p[a]);
    c.faces.iter_mut().for_each(flip);
    // Faces lying on the mirror plane would double up.
    m.append(&c, 0);
    let mut map: Vec<u32> = (0..m.pos.len() as u32).collect();
    for i in 0..n { if m.pos[i][a].abs() <= merge.max(1e-5) { m.pos[i][a] = 0.0; map[i + n] = i as u32; } }
    m.remap(&map);
    let keep = map.clone();
    m.compact(&|v| keep[v as usize] == v);
}

fn solidify(m: &Mesh, t: f32, off: f32) -> Mesh {
    let mut nl: Vec<SmallVec<[Vec3; 4]>> = vec![SmallVec::new(); m.pos.len()];
    for f in &m.faces { let n = m.face_normal(f); for v in &f.v { let l = &mut nl[*v as usize]; if !l.iter().any(|x| x.dot(n) > 0.999) { l.push(n); } } }
    let vn: Vec<Vec3> = nl.iter().map(|l| { let s = l.iter().sum::<Vec3>().normalize_or_zero(); s / l.iter().map(|n| n.dot(s)).fold(1.0, f32::min).max(0.3) }).collect();
    let (hi, lo) = (t * (off + 1.0) * 0.5, t * (off - 1.0) * 0.5);
    let n = m.pos.len() as u32;
    let mut o = Mesh::default();
    o.pos.extend(m.pos.iter().zip(&vn).map(|(p, d)| *p + *d * hi));
    o.pos.extend(m.pos.iter().zip(&vn).map(|(p, d)| *p + *d * lo));
    o.faces = m.faces.clone();
    let ef = m.edge_faces();
    for f in &m.faces {
        let mut b = f.clone();
        b.v.iter_mut().for_each(|v| *v += n);
        flip(&mut b);
        o.faces.push(b);
        for (x, y) in f.edges() {
            if ef[&ek(x, y)].len() == 1 { let mut q = Face::like(&[y, x, x + n, y + n], f); let (ux, uy) = (f.uv_of(x), f.uv_of(y)); q.uv = [uy, ux, ux, uy].into_iter().collect(); q.smooth = false; o.faces.push(q); }
        }
    }
    o.compact(&|_| false);
    o
}

fn deform(m: &mut Mesh, k: Deform, ax: usize, amt: f32) {
    let (a, b) = m.bounds();
    let len = (b[ax] - a[ax]).max(1e-6);
    let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
    for p in &mut m.pos {
        let t = (p[ax] - a[ax]) / len - 0.5;
        match k {
            Deform::Twist => { let (s, c) = (amt.to_radians() * t).sin_cos(); let (x, y) = (p[u], p[v]); p[u] = x * c - y * s; p[v] = x * s + y * c; }
            Deform::Taper => { let f = 1.0 + amt / 45.0 * t; p[u] *= f; p[v] *= f; }
            Deform::Stretch => { let f = 1.0 + amt / 45.0; p[ax] *= f; let q = 1.0 - (1.0 - 1.0 / f.max(0.05).sqrt()) * (1.0 - 4.0 * t * t); p[u] *= q; p[v] *= q; }
            Deform::Bend => {
                let an = amt.to_radians();
                if an.abs() > 1e-4 { let r = len / an; let th = an * t; let d = r - p[u]; let mid = (a[ax] + b[ax]) * 0.5; p[ax] = mid + d * th.sin(); p[u] = r - d * th.cos(); }
            }
        }
    }
}

/// Smooth value noise in -1..1.
pub fn noise(p: Vec3, seed: u32) -> f32 {
    let c = p.floor();
    let f = p - c;
    let f = f * f * (3.0 - 2.0 * f);
    let g = |x: i32, y: i32, z: i32| ops::hash(((c.x as i32 + x) as u32).wrapping_mul(73856093) ^ ((c.y as i32 + y) as u32).wrapping_mul(19349663) ^ ((c.z as i32 + z) as u32).wrapping_mul(83492791), seed);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let y = |z| l(l(g(0, 0, z), g(1, 0, z), f.x), l(g(0, 1, z), g(1, 1, z), f.x), f.y);
    l(y(0), y(1), f.z)
}

/// Tubes along edges. `each` gives every edge its own strut plus joints, otherwise edges are chained into paths.
fn pipes(m: &Mesh, r: f32, sides: u32, smooth: u32, each: bool) -> Mesh {
    let sides = sides.clamp(3, 64);
    let edges = m.edges();
    let mut o = Mesh::default();
    let paths: Vec<(Vec<Vec3>, bool)> = if each { edges.iter().map(|e| (vec![m.pos[e[0] as usize], m.pos[e[1] as usize]], false)).collect() } else { ops::chains(&edges).into_iter().map(|(l, c)| (l.iter().map(|v| m.pos[*v as usize]).collect(), c)).collect() };
    for (mut p, closed) in paths {
        for _ in 0..smooth.min(5) {
            // Corner cutting, ends pinned.
            let n = p.len();
            let mut q = vec![];
            for i in 0..if closed { n } else { n - 1 } { let (a, b) = (p[i], p[(i + 1) % n]); if i == 0 && !closed { q.push(a); } else { q.push(a.lerp(b, 0.25)); } if i == n - 2 && !closed { q.push(b); } else { q.push(a.lerp(b, 0.75)); } }
            p = q;
        }
        p.dedup_by(|a, b| a.distance_squared(*b) < 1e-12);
        let n = p.len();
        if n < 2 { continue; }
        if each { let d = (p[1] - p[0]).normalize_or_zero() * r * 0.98; p[0] -= d; p[1] += d; }
        let tan = |i: usize| { let (a, b) = if closed { (p[(i + n - 1) % n], p[(i + 1) % n]) } else { (p[i.saturating_sub(1)], p[(i + 1).min(n - 1)]) }; (b - a).normalize_or(Vec3::Z) };
        let mut x = tan(0).any_orthonormal_vector();
        let mut last = tan(0);
        let mut rings = vec![];
        for i in 0..n {
            let t = tan(i);
            x = Quat::from_rotation_arc(last, t) * x;
            x = (x - t * x.dot(t)).normalize_or_zero();
            last = t;
            let y = t.cross(x);
            let miter = if n > 2 && (closed || (i > 0 && i < n - 1)) { let d = (p[(i + 1) % n] - p[i]).normalize_or_zero(); 1.0 / d.dot(t).max(0.4) } else { 1.0 };
            rings.push((0..sides).map(|k| { let a = std::f32::consts::TAU * (k as f32 + 0.5) / sides as f32; let mut d = x * a.cos() + y * a.sin(); if miter > 1.001 { let bend = ((p[(i + 1) % n] - p[i]).normalize_or_zero() - (p[i] - p[(i + n - 1) % n]).normalize_or_zero()).normalize_or_zero(); d += bend * d.dot(bend) * (miter - 1.0); } o.add(p[i] + d * r) }).collect::<Vec<_>>());
        }
        let k = sides as usize;
        for i in 0..if closed { n } else { n - 1 } {
            let (a, b) = (&rings[i], &rings[(i + 1) % n]);
            for j in 0..k { let l = (j + 1) % k; let mut f = Face::new(&[a[j], a[l], b[l], b[j]]); f.smooth = !each; let (u, w) = (j as f32 / k as f32, (j + 1) as f32 / k as f32); let (v0, v1) = (i as f32, i as f32 + 1.0); f.uv = [Vec2::new(u, v0), Vec2::new(w, v0), Vec2::new(w, v1), Vec2::new(u, v1)].into_iter().collect(); o.faces.push(f); }
        }
        if !closed { let mut a = rings[0].clone(); a.reverse(); o.face(&a); let b = rings[n - 1].clone(); o.face(&b); }
    }
    o
}

/// Quadric edge-collapse simplification.
pub fn decimate(m: &Mesh, ratio: f32) -> Mesh {
    let mut t = m.triangulated();
    let target = ((t.faces.len() as f32 * ratio.clamp(0.0, 1.0)) as usize).max(4);
    if t.faces.len() <= target { return t; }
    type Q = [f64; 10];
    let add = |a: &mut Q, b: &Q| (0..10).for_each(|i| a[i] += b[i]);
    let quad = |n: Vec3, d: f64, w: f64| -> Q { let (a, b, c) = (n.x as f64, n.y as f64, n.z as f64); [a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d].map(|x| x * w) };
    let cost = |q: &Q, p: Vec3| { let (x, y, z) = (p.x as f64, p.y as f64, p.z as f64); q[0] * x * x + 2. * q[1] * x * y + 2. * q[2] * x * z + 2. * q[3] * x + q[4] * y * y + 2. * q[5] * y * z + 2. * q[6] * y + q[7] * z * z + 2. * q[8] * z + q[9] };
    let nv = t.pos.len();
    let mut qs = vec![[0.0; 10]; nv];
    let ef = t.edge_faces();
    let mut vf: Vec<Vec<u32>> = vec![vec![]; nv];
    for (i, f) in t.faces.iter().enumerate() {
        let r = t.face_normal_raw(f);
        let n = r.normalize_or_zero();
        let q = quad(n, -n.dot(t.pos[f.v[0] as usize]) as f64, r.length() as f64 + 1e-9);
        for v in &f.v { add(&mut qs[*v as usize], &q); vf[*v as usize].push(i as u32); }
    }
    for (e, l) in &ef {
        // Hold boundaries, material borders and UV seams in place.
        let f0 = &t.faces[l[0] as usize];
        let seam = l.len() != 2 || { let g = &t.faces[l[1] as usize]; g.mat != f0.mat || e.iter().any(|v| f0.uv_of(*v).distance_squared(g.uv_of(*v)) > 1e-8) };
        if seam {
            let (a, b) = (t.pos[e[0] as usize], t.pos[e[1] as usize]);
            let n = (b - a).cross(t.face_normal(f0)).normalize_or_zero();
            let q = quad(n, -n.dot(a) as f64, (b - a).length_squared() as f64 * if l.len() == 2 { 0.5 } else { 10.0 });
            e.iter().for_each(|v| add(&mut qs[*v as usize], &q));
        }
    }
    #[derive(PartialEq, PartialOrd)] struct K(f64);
    impl Eq for K {} impl Ord for K { fn cmp(&self, o: &K) -> std::cmp::Ordering { self.0.total_cmp(&o.0) } }
    let mut ver = vec![0u32; nv];
    let mut alive = vec![true; t.faces.len()];
    let mut n = t.faces.len();
    let eval = |qs: &Vec<Q>, pos: &Vec<Vec3>, a: u32, b: u32| { let mut q = qs[a as usize]; add(&mut q, &qs[b as usize]); let (pa, pb) = (pos[a as usize], pos[b as usize]); [pa, pb, (pa + pb) * 0.5].into_iter().map(|p| (cost(&q, p).max(0.0) + pa.distance_squared(pb) as f64 * 1e-7, p)).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap() };
    let mut heap = BinaryHeap::new();
    for e in ef.keys() { heap.push(Reverse((K(eval(&qs, &t.pos, e[0], e[1]).0), e[0], e[1], 0u32, 0u32))); }
    while n > target {
        let Some(Reverse((_, a, b, va, vb))) = heap.pop() else { break };
        if ver[a as usize] != va || ver[b as usize] != vb { continue; }
        let (_, p) = eval(&qs, &t.pos, a, b);
        // Skip collapses that pinch the surface or flip a triangle.
        let ring = |x: u32| -> std::collections::HashSet<u32> { vf[x as usize].iter().filter(|f| alive[**f as usize]).flat_map(|f| t.faces[*f as usize].v.to_vec()).filter(|v| *v != x).collect() };
        let shared = vf[a as usize].iter().filter(|f| alive[**f as usize] && t.faces[**f as usize].v.contains(&b)).count();
        if ring(a).intersection(&ring(b)).count() != shared { continue; }
        let bad = [a, b].iter().any(|x| vf[*x as usize].iter().any(|f| {
            let f = &t.faces[*f as usize];
            if !alive[vf[*x as usize][0] as usize] && f.v.is_empty() { return false; }
            if f.v.contains(&a) && f.v.contains(&b) { return false; }
            let g = |r: bool| { let q: Vec<Vec3> = f.v.iter().map(|v| if r && v == x { p } else { t.pos[*v as usize] }).collect(); (q[1] - q[0]).cross(q[2] - q[0]) };
            let (o, w) = (g(false), g(true));
            o.dot(w) <= 0.1 * o.length() * w.length()
        }));
        if bad { continue; }
        t.pos[a as usize] = p;
        let qb = qs[b as usize];
        add(&mut qs[a as usize], &qb);
        for f in std::mem::take(&mut vf[b as usize]) {
            if !alive[f as usize] { continue; }
            if t.faces[f as usize].v.contains(&a) { alive[f as usize] = false; n -= 1; continue; }
            t.faces[f as usize].v.iter_mut().for_each(|v| if *v == b { *v = a });
            vf[a as usize].push(f);
        }
        let al = &alive;
        vf[a as usize].retain(|f| al[*f as usize]);
        ver[a as usize] += 1;
        ver[b as usize] = u32::MAX;
        let nb: std::collections::HashSet<u32> = vf[a as usize].iter().flat_map(|f| t.faces[*f as usize].v.to_vec()).filter(|v| *v != a).collect();
        for v in nb {
            let al = &alive;
            vf[v as usize].retain(|f| al[*f as usize]);
            heap.push(Reverse((K(eval(&qs, &t.pos, a, v).0), a, v, ver[a as usize], ver[v as usize])));
        }
    }
    let mut i = 0;
    t.faces.retain(|_| { i += 1; alive[i - 1] });
    t.compact(&|_| false);
    t
}

/// Voxel remesh: solid voxels, softened, then surface nets.
pub fn remesh(m: &Mesh, res: u32) -> Mesh {
    let (lo, hi) = m.bounds();
    let size = (hi - lo).max_element();
    if size <= 0.0 || m.faces.is_empty() { return m.clone(); }
    let h = size / res.clamp(6, 200) as f32;
    let o = lo - h * 3.0 + Vec3::new(0.00131, 0.00237, 0.0) * h;
    let d = ((hi - o) / h).ceil().as_uvec3() + 4;
    let (nx, ny, nz) = (d.x as usize, d.y as usize, d.z as usize);
    let id = |x: usize, y: usize, z: usize| x + nx * (y + ny * z);
    let mut hits: Vec<SmallVec<[f32; 4]>> = vec![SmallVec::new(); nx * ny];
    let t = m.triangulated();
    for f in &t.faces {
        let [a, b, c] = [0, 1, 2].map(|i| (t.pos[f.v[i] as usize] - o) / h);
        let (mn, mx) = (a.min(b).min(c), a.max(b).max(c));
        for y in mn.y.ceil() as usize..=(mx.y as usize).min(ny - 1) { for x in mn.x.ceil() as usize..=(mx.x as usize).min(nx - 1) {
            let p = Vec2::new(x as f32, y as f32);
            let e = |a: Vec3, b: Vec3| (b.truncate() - a.truncate()).perp_dot(p - a.truncate());
            let (u, v, w) = (e(b, c), e(c, a), e(a, b));
            let s = u + v + w;
            if s != 0.0 && ((u >= 0. && v >= 0. && w >= 0.) || (u <= 0. && v <= 0. && w <= 0.)) { hits[x + nx * y].push((a.z * u + b.z * v + c.z * w) / s); }
        } }
    }
    let mut g = vec![0f32; nx * ny * nz];
    for y in 0..ny { for x in 0..nx {
        let l = &mut hits[x + nx * y];
        l.sort_by(f32::total_cmp);
        for w in l.chunks_exact(2) { for z in 0..nz { let zf = z as f32; if zf > w[0] - 0.5 && zf < w[1] + 0.5 { g[id(x, y, z)] += (zf - w[0] + 0.5).clamp(0., 1.).min((w[1] - zf + 0.5).clamp(0., 1.)); } } }
    } }
    for _ in 0..2 { for ax in [1, nx, nx * ny] {
        let s = g.clone();
        for i in ax..g.len() - ax { g[i] = s[i] * 0.5 + (s[i - ax] + s[i + ax]) * 0.25; }
    } }
    let mut out = nets(&g, [nx, ny, nz], o, h, 0.5);
    ops::uv_box(&mut out, None, 1.0 / size);
    out
}
/// A skin of quads around everything above `iso` in a grid of values.
pub fn nets(g: &[f32], [nx, ny, nz]: [usize; 3], o: Vec3, h: f32, iso: f32) -> Mesh {
    let id = |x: usize, y: usize, z: usize| x + nx * (y + ny * z);
    let mut out = Mesh::default();
    let mut cell = vec![u32::MAX; g.len()];
    let co: Vec<(usize, usize, usize)> = (0..8).map(|i| (i & 1, i >> 1 & 1, i >> 2)).collect();
    for z in 0..nz - 1 { for y in 0..ny - 1 { for x in 0..nx - 1 {
        let v: Vec<f32> = co.iter().map(|c| g[id(x + c.0, y + c.1, z + c.2)] - iso).collect();
        if v.iter().all(|a| *a > 0.) || v.iter().all(|a| *a <= 0.) { continue; }
        let (mut s, mut n) = (Vec3::ZERO, 0.0);
        for i in 0..8 { for b in [1, 2, 4] { let j = i | b; if j != i && (v[i] > 0.) != (v[j] > 0.) { let t = v[i] / (v[i] - v[j]); let p = |k: usize| Vec3::new(co[k].0 as f32, co[k].1 as f32, co[k].2 as f32); s += p(i).lerp(p(j), t); n += 1.0; } } }
        cell[id(x, y, z)] = out.add(o + (Vec3::new(x as f32, y as f32, z as f32) + s / n) * h);
    } } }
    for z in 1..nz - 1 { for y in 1..ny - 1 { for x in 1..nx - 1 {
        let a = g[id(x, y, z)] > iso;
        for (st, u, w) in [(1, nx, nx * ny), (nx, nx * ny, 1), (nx * ny, 1, nx)] {
            let i = id(x, y, z);
            if a == (g[i + st] > iso) { continue; }
            let q = [cell[i - u - w], cell[i - w], cell[i], cell[i - u]];
            if q.contains(&u32::MAX) { continue; }
            let mut f = Face::new(&q);
            if !a { flip(&mut f); }
            f.smooth = true;
            out.faces.push(f);
        }
    } } }
    out
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::prims::*;
    #[test]
    fn every_modifier_gives_valid_closed_meshes() {
        let cube = build(Prim::Cube, &Prim::Cube.defaults());
        let mut other = cube.clone();
        other.pos.iter_mut().for_each(|p| *p += Vec3::new(1.0, 0.9, 0.8));
        for md in Mod::all() {
            let o = md.apply(&cube, Some(&other));
            o.check();
            assert!(!o.faces.is_empty(), "{}", md.name());
            if !matches!(md, Mod::Screw { .. } | Mod::Skin { .. }) { assert!(o.is_closed() && o.volume() > 0.05 || matches!(md, Mod::Wireframe { .. }) && o.is_closed(), "{} closed {} vol {}", md.name(), o.is_closed(), o.volume()); }
        }
        let plane = build(Prim::Plane, &Prim::Plane.defaults());
        let s = Mod::Solidify { thickness: 0.2, offset: -1.0 }.apply(&plane, None);
        assert!(s.is_closed() && (s.volume() - 0.8).abs() < 1e-3);
        let path = build(Prim::Path, &Prim::Path.defaults());
        let s = Mod::Skin { radius: 0.1, sides: 8, smooth: 2 }.apply(&path, None);
        assert!(s.is_closed() && s.volume() > 0.0);
    }
    #[test]
    fn decimate_keeps_shape() {
        let s = build(Prim::UvSphere, &Prim::UvSphere.defaults());
        let d = decimate(&s, 0.25);
        d.check();
        assert!(d.faces.len() <= s.tri_count() / 4 + 4, "{}", d.faces.len());
        assert!(d.is_closed() && (d.volume() - s.volume()).abs() < 0.25, "{} {}", d.volume(), s.volume());
    }
    #[test]
    fn remesh_volume() {
        let s = build(Prim::UvSphere, &Prim::UvSphere.defaults());
        let r = remesh(&s, 40);
        r.check();
        assert!(r.is_closed() && (r.volume() - s.volume()).abs() < 0.25, "{} {} {}", r.is_closed(), r.volume(), s.volume());
    }
}
