//! Boolean operations. Faces are cut only where the two shapes touch, and every piece is then kept or dropped by
//! whether it lies inside the other shape.
use crate::{mesh::*, modifiers::BoolOp, ops};
use glam::{DVec2, DVec3, Vec2};
use std::collections::HashMap;

type Pt = (DVec3, Vec2);
/// A flat convex piece of a face.
struct Poly { v: Vec<Pt>, n: DVec3, w: f64, face: usize }
/// Splits convex, flat pieces off the faces of a mesh. Bent or hollow faces become triangles.
fn polys(m: &Mesh, flat: f32) -> Vec<Poly> {
    let mut out = vec![];
    for (i, f) in m.faces.iter().enumerate() {
        let mut add = |c: &[usize]| {
            let v: Vec<Pt> = c.iter().map(|i| (m.pos[f.v[*i] as usize].as_dvec3(), f.uv[*i])).collect();
            let n: DVec3 = (1..v.len() - 1).map(|k| (v[k].0 - v[0].0).cross(v[k + 1].0 - v[0].0)).sum();
            if n.length_squared() < 1e-24 { return; }
            let n = n.normalize();
            out.push(Poly { n, w: n.dot(v[0].0), v, face: i });
        };
        let n = m.face_normal(f);
        let k = f.v.len();
        let p = |i: usize| m.pos[f.v[i % k] as usize];
        let whole = k == 3 || (0..k).all(|i| (p(i + 1) - p(i)).cross(p(i + 2) - p(i + 1)).dot(n) > 1e-9 && (p(i) - p(0)).dot(n).abs() < flat);
        if whole { add(&(0..k).collect::<Vec<_>>()) } else { m.triangulate_face(f).iter().for_each(|t| add(t)) }
    }
    out
}
type Bb = (DVec3, DVec3);
fn bb(p: &Poly, e: f64) -> Bb { let (a, b) = p.v.iter().fold((DVec3::MAX, DVec3::MIN), |b, v| (b.0.min(v.0), b.1.max(v.0))); (a - e, b + e) }
fn meet(a: &Bb, b: &Bb) -> bool { a.0.cmple(b.1).all() && b.0.cmple(a.1).all() }
/// Boxes in boxes, to find neighbours quickly.
struct Tree { nodes: Vec<(Bb, usize, usize)>, order: Vec<usize> }
impl Tree {
    fn new(b: &[Bb]) -> Tree {
        let mut t = Tree { nodes: vec![], order: (0..b.len()).collect() };
        // Children come right after each other, so a node only needs the first one's place.
        let mut todo = vec![(0usize, 0usize, b.len())];
        t.nodes.push(((DVec3::MAX, DVec3::MIN), 0, 0));
        while let Some((at, i, j)) = todo.pop() {
            let all = t.order[i..j].iter().fold((DVec3::MAX, DVec3::MIN), |a, k| (a.0.min(b[*k].0), a.1.max(b[*k].1)));
            if j - i <= 6 { t.nodes[at] = (all, i, j); continue; }
            let d = all.1 - all.0;
            let ax = if d.x >= d.y && d.x >= d.z { 0 } else if d.y >= d.z { 1 } else { 2 };
            let mid = (i + j) / 2;
            t.order[i..j].select_nth_unstable_by(mid - i, |x, y| (b[*x].0[ax] + b[*x].1[ax]).total_cmp(&(b[*y].0[ax] + b[*y].1[ax])));
            let l = t.nodes.len();
            t.nodes.push((all, 0, 0)); t.nodes.push((all, 0, 0));
            t.nodes[at] = (all, usize::MAX, l);
            todo.push((l, i, mid)); todo.push((l + 1, mid, j));
        }
        t
    }
    fn near(&self, q: &Bb, b: &[Bb], out: &mut Vec<usize>) {
        out.clear();
        let mut todo = vec![0usize];
        while let Some(i) = todo.pop() {
            let n = &self.nodes[i];
            if !meet(&n.0, q) { continue; }
            if n.1 == usize::MAX { todo.push(n.2); todo.push(n.2 + 1); } else { out.extend(self.order[n.1..n.2].iter().filter(|k| meet(&b[**k], q))); }
        }
    }
}

/// Tells how often a point is wrapped by a shape, by counting what lies above it in some direction.
struct Inside { x: DVec3, y: DVec3, d: DVec3, lo: DVec2, cell: f64, n: usize, bins: Vec<Vec<u32>>, tri: Vec<[DVec3; 3]> }
impl Inside {
    fn new(l: &[Poly], d: DVec3) -> Inside {
        let d = d.normalize();
        let x = d.cross(DVec3::Z).normalize(); let y = d.cross(x);
        let tri: Vec<[DVec3; 3]> = l.iter().flat_map(|p| (1..p.v.len() - 1).map(|k| [p.v[0].0, p.v[k].0, p.v[k + 1].0].map(|q| DVec3::new(q.dot(x), q.dot(y), q.dot(d)))).collect::<Vec<_>>()).collect();
        let (lo, hi) = tri.iter().flatten().fold((DVec2::MAX, DVec2::MIN), |a, p| (a.0.min(p.truncate()), a.1.max(p.truncate())));
        let n = ((tri.len() as f64).sqrt() as usize).clamp(1, 200);
        let cell = ((hi - lo).max_element() / n as f64).max(1e-9) * 1.0001;
        let mut bins = vec![vec![]; n * n];
        for (i, t) in tri.iter().enumerate() {
            let (a, b) = t.iter().fold((DVec2::MAX, DVec2::MIN), |a, p| (a.0.min(p.truncate()), a.1.max(p.truncate())));
            let (a, b) = ((a - lo) / cell, (b - lo) / cell);
            for v in a.y as usize..=(b.y as usize).min(n - 1) { for u in a.x as usize..=(b.x as usize).min(n - 1) { bins[v * n + u].push(i as u32); } }
        }
        Inside { x, y, d, lo, cell, n, bins, tri }
    }
    fn has(&self, p: DVec3) -> bool {
        let q = DVec3::new(p.dot(self.x), p.dot(self.y), p.dot(self.d));
        let c = (q.truncate() - self.lo) / self.cell;
        if c.min_element() < 0.0 || c.max_element() >= self.n as f64 { return false; }
        let mut k = 0;
        for i in &self.bins[c.y as usize * self.n + c.x as usize] {
            let [a, b, c] = self.tri[*i as usize];
            let e = |a: DVec3, b: DVec3| (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x);
            let (u, v, w) = (e(b, c), e(c, a), e(a, b));
            if !(u >= 0.0 && v >= 0.0 && w >= 0.0 || u < 0.0 && v < 0.0 && w < 0.0) { continue; }
            let s = u + v + w;
            if s != 0.0 && (a.z * u + b.z * v + c.z * w) / s > q.z { k += if s > 0.0 { 1 } else { -1 }; }
        }
        k != 0
    }
}

/// Cuts a piece along a line, if the line really runs through it between `a` and `b`.
fn cut(p: &[Pt], a: DVec3, b: DVec3, n: DVec3, eps: f64) -> Option<(Vec<Pt>, Vec<Pt>)> {
    let l = b - a;
    let side = l.cross(n).normalize_or_zero();
    if side == DVec3::ZERO { return None; }
    let d: Vec<f64> = p.iter().map(|v| (v.0 - a).dot(side)).collect();
    if !d.iter().any(|x| *x > eps) || !d.iter().any(|x| *x < -eps) { return None; }
    let (mut f, mut g, mut on) = (vec![], vec![], vec![]);
    for i in 0..p.len() {
        let j = (i + 1) % p.len();
        if d[i] >= -eps { f.push(p[i]); }
        if d[i] <= eps { g.push(p[i]); }
        if d[i].abs() <= eps { on.push(p[i].0); }
        if d[i] > eps && d[j] < -eps || d[i] < -eps && d[j] > eps {
            let t = d[i] / (d[i] - d[j]);
            let x = (p[i].0.lerp(p[j].0, t), p[i].1.lerp(p[j].1, t as f32));
            f.push(x); g.push(x); on.push(x.0);
        }
    }
    // Where the line crosses the piece, against where the cut is.
    let u = l.normalize();
    let (lo, hi) = on.iter().fold((f64::MAX, f64::MIN), |r, q| { let t = (*q - a).dot(u); (r.0.min(t), r.1.max(t)) });
    if hi.min(l.length()) - lo.max(0.0) <= eps { return None; }
    (f.len() > 2 && g.len() > 2).then_some((f, g))
}

#[derive(Clone, Copy, PartialEq)]
enum At { In, Out, /** On a face of the other shape that looks the same way. */ Same, Against }
/// The faces of `m` cut along the surface of `o`: whole faces that stay clear of it, and pieces with their place.
fn pieces(m: &Mesh, pm: &[Poly], po: &[Poly], eps: f64) -> (Vec<(usize, At)>, Vec<(usize, Vec<Pt>, At)>) {
    let bo: Vec<Bb> = po.iter().map(|p| bb(p, eps)).collect();
    let tree = Tree::new(&bo);
    let ins: Vec<Inside> = [DVec3::new(0.3127, 0.5411, 0.7806), DVec3::new(-0.6133, 0.2719, 0.7411), DVec3::new(0.4517, -0.7793, 0.4342)].iter().map(|d| Inside::new(po, *d)).collect();
    let inside = |p: DVec3| ins.iter().filter(|i| i.has(p)).count() > 1;
    let mut touched = vec![false; m.faces.len()];
    let mut cuts: Vec<(Vec<(DVec3, DVec3)>, Vec<usize>)> = Vec::with_capacity(pm.len());
    let mut l = vec![];
    for p in pm {
        tree.near(&bb(p, eps), &bo, &mut l);
        let (mut seg, mut flat) = (vec![], vec![]);
        for &k in &l {
            let o = &po[k];
            let d: Vec<f64> = o.v.iter().map(|v| p.n.dot(v.0) - p.w).collect();
            if d.iter().all(|x| x.abs() <= eps) { flat.push(k); continue; }
            if d.iter().all(|x| *x > eps) || d.iter().all(|x| *x < -eps) { continue; }
            let mut on = vec![];
            for i in 0..d.len() {
                let j = (i + 1) % d.len();
                if d[i].abs() <= eps { on.push(o.v[i].0); }
                if d[i] > eps && d[j] < -eps || d[i] < -eps && d[j] > eps { on.push(o.v[i].0.lerp(o.v[j].0, d[i] / (d[i] - d[j]))); }
            }
            if on.len() < 2 { continue; }
            let (mut a, mut b) = (on[0], on[1]);
            for x in &on { for y in &on { if x.distance_squared(*y) > a.distance_squared(b) { (a, b) = (*x, *y); } } }
            if a.distance(b) > eps { seg.push((a, b)); }
        }
        // Only what reaches into this face matters.
        let hit = seg.iter().any(|(a, b)| through(&p.v, p.n, *a, *b, eps));
        if hit || !flat.is_empty() { touched[p.face] = true; }
        cuts.push((seg, flat));
    }
    // Neighbours that stay clear of the other shape are all on the same side of it.
    let ef = m.edge_faces();
    let mut group = vec![usize::MAX; m.faces.len()];
    let mut whole = vec![];
    let mut first = vec![None; m.faces.len()];
    pm.iter().enumerate().for_each(|(i, p)| first[p.face] = first[p.face].or(Some(i)));
    for i in 0..m.faces.len() {
        if touched[i] || group[i] != usize::MAX { continue; }
        let Some(p) = first[i] else { group[i] = i; continue };
        let at = if inside(center(&pm[p].v)) { At::In } else { At::Out };
        let mut todo = vec![i];
        group[i] = i;
        while let Some(f) = todo.pop() {
            whole.push((f, at));
            for (a, b) in m.faces[f].edges() { for g in &ef[&ek(a, b)] { let g = *g as usize; if !touched[g] && group[g] == usize::MAX && first[g].is_some() { group[g] = i; todo.push(g); } } }
        }
    }
    let mut out = vec![];
    for (p, (seg, flat)) in pm.iter().zip(&cuts) {
        if !touched[p.face] { continue; }
        let mut l = vec![p.v.clone()];
        for (a, b) in seg { for i in 0..l.len() { if let Some((f, g)) = cut(&l[i], *a, *b, p.n, eps) { l[i] = f; l.push(g); } } }
        for v in l {
            let c = center(&v);
            let lies = flat.iter().map(|k| &po[*k]).find(|o| (0..o.v.len()).all(|i| (o.v[(i + 1) % o.v.len()].0 - o.v[i].0).cross(c - o.v[i].0).dot(o.n) >= -1e-12));
            let at = match lies { Some(o) => if o.n.dot(p.n) > 0.0 { At::Same } else { At::Against }, None => if inside(c) { At::In } else { At::Out } };
            out.push((p.face, v, at));
        }
    }
    (whole, out)
}
fn center(v: &[Pt]) -> DVec3 { v.iter().map(|p| p.0).sum::<DVec3>() / v.len() as f64 }
/// Does some of the line from `a` to `b` lie in this flat piece?
fn through(p: &[Pt], n: DVec3, a: DVec3, b: DVec3, eps: f64) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for i in 0..p.len() {
        let e = p[(i + 1) % p.len()].0 - p[i].0;
        let inw = n.cross(e).normalize_or_zero();
        let (x, y) = ((a - p[i].0).dot(inw), (b - p[i].0).dot(inw));
        if x < -eps && y < -eps { return false; }
        if (x < -eps) != (y < -eps) { let t = x / (x - y); if x < y { t0 = t0.max(t) } else { t1 = t1.min(t) } }
    }
    (t1 - t0) * a.distance(b) > eps
}

pub fn boolean(a: &Mesh, b: &Mesh, op: BoolOp) -> Mesh {
    #[cfg(test)] if let Ok(p) = std::env::var("DUMPS") { if !std::path::Path::new(&p).exists() { std::fs::write(p, serde_json::to_vec(&(a, b, op)).unwrap()).unwrap(); } }
    if a.faces.is_empty() || b.faces.is_empty() { return match op { BoolOp::Difference => a.clone(), BoolOp::Union => { let mut m = a.clone(); m.append(b, 0); m } BoolOp::Intersect => Mesh::default() }; }
    let (x, y) = (a.bounds(), b.bounds());
    let size = (x.1 - x.0).max_element().max((y.1 - y.0).max_element()) as f64;
    let eps = 1e-6f64.max(size * 4e-7);
    let (pa, pb) = (polys(a, eps as f32), polys(b, eps as f32));
    let mut m = Mesh::default();
    let mut from: Vec<u32> = vec![];
    let mut at: HashMap<[u32; 3], u32> = HashMap::new();
    let mut point = |m: &mut Mesh, p: glam::Vec3| *at.entry(p.to_array().map(f32::to_bits)).or_insert_with(|| m.add(p));
    for (i, (s, pieces)) in [(a, pieces(a, &pa, &pb, eps)), (b, pieces(b, &pb, &pa, eps))].into_iter().enumerate() {
        let keep = |t: At| match (op, i) { (BoolOp::Union, 0) => t == At::Out || t == At::Same, (BoolOp::Union, _) => t == At::Out, (BoolOp::Difference, 0) => t == At::Out || t == At::Against, (BoolOp::Intersect, 0) => t == At::In || t == At::Same, _ => t == At::In };
        let turn = op == BoolOp::Difference && i == 1;
        let base = i as u32 * a.faces.len() as u32;
        let (whole, cut) = pieces;
        for (k, t) in whole { if keep(t) {
            let mut f = s.faces[k].clone();
            f.v.iter_mut().for_each(|v| *v = point(&mut m, s.pos[*v as usize]));
            if turn { f.v.reverse(); f.uv.reverse(); }
            m.faces.push(f); from.push(base + k as u32);
        } }
        for (k, v, t) in cut { if keep(t) {
            let mut f = Face::like(&v.iter().map(|p| point(&mut m, p.0.as_vec3())).collect::<Vec<_>>(), &s.faces[k]);
            f.uv = v.iter().map(|p| p.1).collect();
            if turn { f.v.reverse(); f.uv.reverse(); }
            m.faces.push(f); from.push(base + k as u32);
        } }
        // Sharp edges of the first shape stay marked.
        if i == 0 { for (e, w) in &s.crease { let k = ek(point(&mut m, s.pos[e[0] as usize]), point(&mut m, s.pos[e[1] as usize])); if k[0] != k[1] { m.crease.push((k, *w)); } } }
    }
    // Faces that shrink to nothing disappear while welding, so their place is kept with them.
    let mats: Vec<u16> = from.iter().map(|f| *f as usize).map(|f| if f < a.faces.len() { a.faces[f].mat } else { b.faces[f - a.faces.len()].mat }).collect();
    let few = from.len() < 65000;
    if few { m.faces.iter_mut().enumerate().for_each(|(i, f)| f.mat = i as u16); }
    m.weld(eps as f32 * 6.0, None);
    heal(&mut m);
    if whole(a) && whole(b) {
        let thin = size as f32 * 2e-4;
        for i in 0..12 { seal(&mut m, thin); if !unsliver(&mut m, thin, (i < 8) as i32) { break; } }
    }
    if few {
        let l: Vec<u32> = m.faces.iter().map(|f| from[f.mat as usize]).collect();
        m.faces.iter_mut().for_each(|f| f.mat = mats[f.mat as usize]);
        ops::rejoin(&mut m, &l);
    }
    untwin(&mut m);
    m.compact(&|_| false);
    m
}
/// Closed, or close enough that its open sides must be cracks.
fn whole(m: &Mesh) -> bool { let e = m.edge_faces(); e.values().filter(|l| l.len() != 2).count() * 30 <= e.len() }
/// Takes out hair-thin faces where more edges meet up without them.
fn unsliver(m: &mut Mesh, thin: f32, give: i32) -> bool {
    let mut ef: HashMap<Edge, i32> = m.edge_faces().into_iter().map(|(e, l)| (e, l.len() as i32)).collect();
    let dead: Vec<bool> = m.faces.iter().map(|f| {
        let e: Vec<Edge> = f.edges().map(|(a, b)| ek(a, b)).collect();
        let bad = |n: i32| if n == 0 { 0 } else { (n - 2).abs() };
        if e.iter().all(|e| ef[e] == 2) || e.iter().map(|e| bad(ef[e] - 1) - bad(ef[e])).sum::<i32>() >= give { return false; }
        let p = |i: usize| m.pos[f.v[i % f.v.len()] as usize];
        let area = (1..f.v.len() - 1).map(|i| (p(i) - p(0)).cross(p(i + 1) - p(0))).sum::<glam::Vec3>().length() / 2.0;
        if area > thin * (0..f.v.len()).map(|i| p(i).distance(p(i + 1))).sum::<f32>() { return false; }
        for e in e { *ef.get_mut(&e).unwrap() -= 1; }
        true
    }).collect();
    let mut i = 0;
    m.faces.retain(|_| { i += 1; !dead[i - 1] });
    dead.contains(&true)
}
/// Two faces back to back on the same points hold nothing between them. Both go, and what was around them still meets.
fn untwin(m: &mut Mesh) {
    let key = |f: &Face| { let mut k = f.v.to_vec(); k.sort_unstable(); k };
    let mut n: HashMap<Vec<u32>, Vec<usize>> = HashMap::new();
    for (i, f) in m.faces.iter().enumerate() { if f.v.len() < 6 { n.entry(key(f)).or_default().push(i); } }
    let mut dead = vec![false; m.faces.len()];
    for l in n.into_values().filter(|l| l.len() == 2) {
        let e: Vec<(u32, u32)> = m.faces[l[0]].edges().collect();
        if m.faces[l[1]].edges().all(|(a, b)| e.contains(&(b, a))) { dead[l[0]] = true; dead[l[1]] = true; }
    }
    let mut i = 0;
    m.faces.retain(|_| { i += 1; !dead[i - 1] });
}

/// Insert vertices that sit in the middle of a neighbour's open edge, so the result is watertight.
fn heal(m: &mut Mesh) {
    for _ in 0..4 {
        let ef = m.edge_faces();
        let open: Vec<Edge> = ef.iter().filter(|(_, l)| l.len() == 1).map(|e| *e.0).collect();
        if open.is_empty() { return; }
        let mut vs: Vec<u32> = open.iter().flatten().copied().collect();
        vs.sort_unstable();
        vs.dedup();
        vs.sort_by(|a, b| m.pos[*a as usize].x.total_cmp(&m.pos[*b as usize].x));
        let mut ins: std::collections::HashMap<Edge, Vec<(f32, u32)>> = Default::default();
        for e in open {
            let (a, b) = (m.pos[e[0] as usize], m.pos[e[1] as usize]);
            let d = b - a;
            let l2 = d.length_squared().max(1e-20);
            let (lo, hi) = (a.x.min(b.x) - 1e-4, a.x.max(b.x) + 1e-4);
            let st = vs.partition_point(|v| m.pos[*v as usize].x < lo);
            for &v in &vs[st..] {
                let p = m.pos[v as usize];
                if p.x > hi { break; }
                let t = (p - a).dot(d) / l2;
                if v != e[0] && v != e[1] && t > 1e-6 && t < 1.0 - 1e-6 && p.distance_squared(a + d * t) < 1e-9 { ins.entry(e).or_default().push((t, v)); }
            }
        }
        if ins.is_empty() { return; }
        ins.values_mut().for_each(|l| l.sort_by(|a, b| a.0.total_cmp(&b.0)));
        let mut more = vec![];
        for f in &mut m.faces {
            if !f.edges().any(|(a, b)| ins.contains_key(&ek(a, b))) { continue; }
            let mut nf = Face::like(&[], f);
            let n = f.v.len();
            let mut twice = false;
            for i in 0..n {
                let (a, b) = (f.v[i], f.v[(i + 1) % n]);
                nf.v.push(a);
                nf.uv.push(f.uv[i]);
                if let Some(l) = ins.get(&ek(a, b)) {
                    let mut l: Vec<(f32, u32)> = l.iter().map(|(t, v)| if a < b { (*t, *v) } else { (1.0 - t, *v) }).collect();
                    l.sort_by(|a, b| a.0.total_cmp(&b.0));
                    for (t, v) in l { if !f.v.contains(&v) { twice |= nf.v.contains(&v); nf.v.push(v); nf.uv.push(f.uv[i].lerp(f.uv[(i + 1) % n], t)); } }
                }
            }
            // A sliver can be so thin that a point lies on both of its sides. It falls apart there.
            while twice {
                let k = nf.v.len();
                let Some((i, j)) = (0..k).flat_map(|i| (i + 1..k).map(move |j| (i, j))).filter(|x| nf.v[x.0] == nf.v[x.1]).min_by_key(|x| x.1 - x.0) else { break };
                let mut o = Face::like(&nf.v[i..j], f);
                o.uv = nf.uv[i..j].iter().copied().collect();
                nf.v.drain(i..j); nf.uv.drain(i..j);
                if o.v.len() > 2 { more.push(o); }
            }
            *f = nf;
        }
        m.faces.extend(more);
        m.faces.retain(|f| f.v.len() > 2);
    }
}

/// Closes cracks that are only as wide as a rounding error.
fn seal(m: &mut Mesh, thin: f32) {
    // Open sides, in the direction a face that closes them would run.
    let mut next: HashMap<u32, Vec<(u32, usize)>> = HashMap::new();
    let mut n: HashMap<(u32, u32), i32> = HashMap::new();
    for f in &m.faces { for (a, b) in f.edges() { *n.entry((a, b)).or_default() += 1; } }
    for (i, f) in m.faces.iter().enumerate() { for (a, b) in f.edges() { if !n.contains_key(&(b, a)) { next.entry(b).or_default().push((a, i)); } } }
    let mut from: Vec<u32> = next.keys().copied().collect();
    from.sort_unstable();
    for s in from {
        while next.get(&s).is_some_and(|l| !l.is_empty()) {
            // Walk until a point comes back, and take that ring.
            let (mut path, mut c) = (vec![], s);
            let ring = loop {
                let Some((to, f)) = next.get_mut(&c).and_then(|l| l.pop()) else { break None };
                path.push((c, f));
                c = to;
                if let Some(k) = path.iter().position(|p| p.0 == c) { break Some(path.split_off(k)); }
            };
            // The rest of the way there is still open.
            for i in 0..path.len() { let to = path.get(i + 1).map_or(c, |p| p.0); next.entry(path[i].0).or_default().push((to, path[i].1)); }
            let Some(r) = ring else { if let Some(l) = next.get_mut(&s) { l.clear(); } break };
            if r.len() < 3 { continue; }
            let p = |i: usize| m.pos[r[i % r.len()].0 as usize];
            let area = (1..r.len() - 1).map(|i| (p(i) - p(0)).cross(p(i + 1) - p(0))).sum::<glam::Vec3>().length() / 2.0;
            let round: f32 = (0..r.len()).map(|i| p(i).distance(p(i + 1))).sum();
            if area < round * thin { let f = Face::like(&r.iter().map(|x| x.0).collect::<Vec<_>>(), &m.faces[r[0].1]); m.faces.push(f); }
        }
    }
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::prims::*;
    use glam::Vec3;
    #[test]
    fn boolean_volumes() {
        let a = build(Prim::Cube, &Prim::Cube.defaults());
        let mut b = a.clone();
        b.pos.iter_mut().for_each(|p| *p += Vec3::splat(1.0));
        for (op, v) in [(BoolOp::Union, 15.0), (BoolOp::Difference, 7.0), (BoolOp::Intersect, 1.0)] {
            let m = boolean(&a, &b, op);
            m.check();
            assert!((m.volume() - v).abs() < 1e-3, "{op:?} {}", m.volume());
            assert!(m.is_closed(), "{op:?} open");
        }
        // Drill a hole with a cylinder
        let mut c = build(Prim::Cylinder, &PrimOpts { size: Vec3::new(1., 1., 4.), ..Prim::Cylinder.defaults() });
        c.transform(glam::Mat4::from_rotation_z(0.1));
        let m = boolean(&a, &c, BoolOp::Difference);
        m.check();
        let want = 8.0 - c.volume() / 2.0;
        assert!((m.volume() - want).abs() < 0.01, "{} {want}", m.volume());
        assert!(m.is_closed());
        let s = build(Prim::UvSphere, &PrimOpts { size: Vec3::splat(2.6), ..Prim::UvSphere.defaults() });
        let m = boolean(&a, &s, BoolOp::Difference);
        m.check();
        assert!(m.volume() > 0.1 && m.volume() < 3.0);
    }
    /// Looks into a cut that went wrong, written by the script tests.
    #[test]
    #[ignore = "a tool, not a check"]
    fn dump() {
        let (a, b, op): (Mesh, Mesh, BoolOp) = serde_json::from_slice(&std::fs::read(std::env::var("DUMP").unwrap()).unwrap()).unwrap();
        println!("in {} {} closed {} {}", a.faces.len(), b.faces.len(), a.is_closed(), b.is_closed());
        let m = boolean(&a, &b, op);
        let l: Vec<_> = m.edge_faces().into_iter().filter(|e| e.1.len() != 2).collect();
        println!("open {}", l.len());
        for (n, m) in [("a", &a), ("b", &b)] { println!("{n} bad {:?}", m.edge_faces().into_iter().filter(|e| e.1.len() != 2).take(4).collect::<Vec<_>>()); }
        for (e, f) in l.iter().take(16) { println!("{:?} {} {} faces {:?}", e, m.pos[e[0] as usize], m.pos[e[1] as usize], f.iter().map(|f| m.faces[*f as usize].v.to_vec()).collect::<Vec<_>>()); }
    }
    #[test]
    fn smooth_shapes_stay_closed() {
        for k in 0..12 {
            let f = k as f32;
            let mut a = build(Prim::UvSphere, &PrimOpts { size: Vec3::splat(2.0), seg: 64, rings: 48, ..Prim::UvSphere.defaults() });
            a.pos.iter_mut().for_each(|p| *p *= Vec3::new(0.97, 2.4, 0.6) );
            let mut b = build(Prim::Cylinder, &PrimOpts { size: Vec3::new(0.92, 0.92, 0.5), seg: 48, ..Prim::Cylinder.defaults() });
            b.transform(glam::Mat4::from_translation(Vec3::new(0.7, -1.5 + f * 0.13, -0.2)) * glam::Mat4::from_rotation_y(1.5708));
            assert!(a.is_closed() && b.is_closed());
            for op in [BoolOp::Difference, BoolOp::Union, BoolOp::Intersect] {
                let m = boolean(&a, &b, op);
                m.check();
                let open: Vec<_> = m.edge_faces().into_iter().filter(|e| e.1.len() != 2).map(|e| (m.pos[e.0[0] as usize], m.pos[e.0[1] as usize], e.1.len())).collect();
                assert!(m.is_closed(), "{k} {op:?} {} open: {:?}", open.len(), &open[..open.len().min(6)]);
            }
        }
    }
}
