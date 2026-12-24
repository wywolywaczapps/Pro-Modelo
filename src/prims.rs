//! Primitive shapes. Z is up.
use crate::mesh::*;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Prim {
    Plane, Cube, Circle, UvSphere, IcoSphere, Cylinder, Cone, Torus, Grid, Wedge, CornerWedge, Pyramid, Tube, Capsule, Stairs, Arch, Gear, Path, Vertex,
}
use Prim::*;

impl Prim {
    pub const ALL: [Prim; 19] = [
        Plane, Cube, Circle, UvSphere, IcoSphere, Cylinder, Cone, Torus, Grid, Wedge, CornerWedge, Pyramid, Tube, Capsule, Stairs, Arch, Gear, Path, Vertex,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Plane => "Plane", Cube => "Cube", Circle => "Circle", UvSphere => "UV Sphere", IcoSphere => "Ico Sphere", Cylinder => "Cylinder",
            Cone => "Cone", Torus => "Torus", Grid => "Grid", Wedge => "Wedge", CornerWedge => "Corner Wedge", Pyramid => "Pyramid", Tube => "Tube",
            Capsule => "Capsule", Stairs => "Stairs", Arch => "Arch", Gear => "Gear", Path => "Path", Vertex => "Single Vertex",
        }
    }
    pub fn defaults(self) -> PrimOpts {
        let (seg, rings, inner) = match self {
            UvSphere => (32, 16, 0.0), IcoSphere => (2, 0, 0.0), Torus => (48, 16, 0.25), Grid => (10, 10, 0.0), Tube => (32, 1, 0.7),
            Capsule => (32, 8, 0.0), Stairs => (8, 0, 0.0), Arch => (16, 0, 0.6), Gear => (12, 0, 0.75), Path => (6, 0, 0.0), Cone => (32, 0, 0.0),
            _ => (32, 1, 0.0),
        };
        PrimOpts { size: Vec3::splat(2.0), seg, rings, inner }
    }
    /// Which options this shape uses: (segments, rings, inner) labels.
    pub fn labels(self) -> (Option<&'static str>, Option<&'static str>, Option<&'static str>) {
        match self {
            UvSphere => (Some("Segments"), Some("Rings"), None),
            IcoSphere => (Some("Subdivisions"), None, None),
            Torus => (Some("Major segments"), Some("Minor segments"), Some("Thickness")),
            Grid => (Some("X cuts"), Some("Y cuts"), None),
            Tube => (Some("Vertices"), None, Some("Inner radius")),
            Arch => (Some("Segments"), None, Some("Opening")),
            Capsule => (Some("Segments"), Some("Cap rings"), None),
            Stairs => (Some("Steps"), None, None),
            Gear => (Some("Teeth"), None, Some("Root radius")),
            Path => (Some("Points"), None, None),
            Circle | Cylinder => (Some("Vertices"), None, None),
            Cone => (Some("Vertices"), None, Some("Top radius")),
            _ => (None, None, None),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct PrimOpts {
    pub size: Vec3,
    pub seg: u32,
    pub rings: u32,
    pub inner: f32,
}

fn ring(m: &mut Mesh, n: u32, r: f32, z: f32) -> Vec<u32> {
    (0..n).map(|i| { let a = TAU * i as f32 / n as f32; m.add(Vec3::new(a.cos() * r, a.sin() * r, z)) }).collect()
}
/// Quads joining two rings, `a` below `b`, facing outward.
fn wall(m: &mut Mesh, a: &[u32], b: &[u32], smooth: bool) {
    let n = a.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let mut f = Face::new(&[a[i], a[j], b[j], b[i]]);
        f.smooth = smooth;
        m.faces.push(f);
    }
}
fn fan(m: &mut Mesh, r: &[u32], tip: u32, up: bool, smooth: bool) {
    let n = r.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let mut f = Face::new(&if up { [r[i], r[j], tip] } else { [r[j], r[i], tip] });
        f.smooth = smooth;
        m.faces.push(f);
    }
}
fn rev(v: &[u32]) -> Vec<u32> { v.iter().rev().copied().collect() }

/// Extrude a CCW outline in the XZ plane (seen from -Y) along Y, from -1 to 1.
fn prism(m: &mut Mesh, pts: &[(f32, f32)]) {
    let a: Vec<u32> = pts.iter().map(|p| m.add(Vec3::new(p.0, -1.0, p.1))).collect();
    let b: Vec<u32> = pts.iter().map(|p| m.add(Vec3::new(p.0, 1.0, p.1))).collect();
    m.face(&a);
    m.face(&rev(&b));
    let n = a.len();
    for i in 0..n {
        let j = (i + 1) % n;
        m.face(&[a[j], a[i], b[i], b[j]]);
    }
}

/// Builds in a -1..1 box, then scales by size / 2.
pub fn build(p: Prim, o: &PrimOpts) -> Mesh {
    let mut m = Mesh::default();
    let seg = o.seg.clamp(3, 512);
    let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    match p {
        Plane => {
            m.pos = vec![v(-1., -1., 0.), v(1., -1., 0.), v(1., 1., 0.), v(-1., 1., 0.)];
            m.face(&[0, 1, 2, 3]);
        }
        Cube => {
            m.pos = (0..8).map(|i| v([-1., 1., 1., -1.][i % 4], [-1., -1., 1., 1.][i % 4], if i < 4 { -1. } else { 1. })).collect();
            for f in [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]] { m.face(&f); }
        }
        Circle => { let r = ring(&mut m, seg, 1.0, 0.0); m.face(&r); }
        Cylinder => {
            let a = ring(&mut m, seg, 1.0, -1.0);
            let b = ring(&mut m, seg, 1.0, 1.0);
            wall(&mut m, &a, &b, true);
            m.face(&rev(&a));
            m.face(&b);
        }
        Cone => {
            let a = ring(&mut m, seg, 1.0, -1.0);
            m.face(&rev(&a));
            if o.inner > 0.001 {
                let b = ring(&mut m, seg, o.inner, 1.0);
                wall(&mut m, &a, &b, true);
                m.face(&b);
            } else {
                let t = m.add(v(0., 0., 1.));
                fan(&mut m, &a, t, true, true);
            }
        }
        UvSphere => {
            let rings = o.rings.clamp(2, 256);
            let bot = m.add(v(0., 0., -1.));
            let rs: Vec<Vec<u32>> = (1..rings).map(|i| { let a = PI * i as f32 / rings as f32; ring(&mut m, seg, a.sin(), -a.cos()) }).collect();
            let top = m.add(v(0., 0., 1.));
            fan(&mut m, &rs[0], bot, false, true);
            for w in rs.windows(2) { wall(&mut m, &w[0], &w[1], true); }
            fan(&mut m, rs.last().unwrap(), top, true, true);
        }
        Capsule => {
            let h = o.rings.clamp(1, 64);
            let bot = m.add(v(0., 0., -1.));
            let mut rs = vec![];
            for i in 1..=h { let a = PI / 2.0 * i as f32 / h as f32; rs.push(ring(&mut m, seg, a.sin() * 0.5, -0.5 - a.cos() * 0.5)); }
            for i in (1..=h).rev() { let a = PI / 2.0 * i as f32 / h as f32; rs.push(ring(&mut m, seg, a.sin() * 0.5, 0.5 + a.cos() * 0.5)); }
            let top = m.add(v(0., 0., 1.));
            fan(&mut m, &rs[0], bot, false, true);
            for w in rs.windows(2) { wall(&mut m, &w[0], &w[1], true); }
            fan(&mut m, rs.last().unwrap(), top, true, true);
        }
        IcoSphere => {
            let t = (1.0 + 5f32.sqrt()) / 2.0;
            for (a, b) in [(-1., t), (1., t), (-1., -t), (1., -t)] { m.add(v(a, b, 0.)); }
            for (a, b) in [(-1., t), (1., t), (-1., -t), (1., -t)] { m.add(v(0., a, b)); }
            for (a, b) in [(-1., t), (1., t), (-1., -t), (1., -t)] { m.add(v(b, 0., a)); }
            m.pos.iter_mut().for_each(|p| *p = p.normalize());
            for f in [[0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]] { m.face(&f); }
            for _ in 1..o.seg.clamp(1, 7) {
                let mut mid: HashMap<Edge, u32> = HashMap::new();
                let old = std::mem::take(&mut m.faces);
                for f in old {
                    let mut g = |a: u32, b: u32| *mid.entry(ek(a, b)).or_insert_with(|| { let p = (m.pos[a as usize] + m.pos[b as usize]).normalize(); m.pos.push(p); m.pos.len() as u32 - 1 });
                    let (a, b, c) = (f.v[0], f.v[1], f.v[2]);
                    let (ab, bc, ca) = (g(a, b), g(b, c), g(c, a));
                    for t in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] { m.face(&t); }
                }
            }
            if m.volume() < 0.0 { m.faces.iter_mut().for_each(flip); }
            m.faces.iter_mut().for_each(|f| f.smooth = true);
        }
        Torus => {
            let r = o.inner.clamp(0.01, 0.5);
            let n2 = o.rings.clamp(3, 256);
            for i in 0..seg { for j in 0..n2 {
                let (a, b) = (TAU * i as f32 / seg as f32, TAU * j as f32 / n2 as f32);
                let d = 1.0 - r + r * b.cos();
                m.add(v(a.cos() * d, a.sin() * d, r * b.sin()));
            } }
            for i in 0..seg { for j in 0..n2 {
                let (i2, j2) = ((i + 1) % seg, (j + 1) % n2);
                let mut f = Face::new(&[i * n2 + j, i2 * n2 + j, i2 * n2 + j2, i * n2 + j2]);
                f.smooth = true;
                m.faces.push(f);
            } }
        }
        Grid => {
            let (nx, ny) = (o.seg.clamp(1, 512), o.rings.clamp(1, 512));
            for y in 0..=ny { for x in 0..=nx { m.add(v(x as f32 / nx as f32 * 2. - 1., y as f32 / ny as f32 * 2. - 1., 0.)); } }
            let w = nx + 1;
            for y in 0..ny { for x in 0..nx { let i = y * w + x; m.face(&[i, i + 1, i + 1 + w, i + w]); } }
        }
        // Same orientation as a Roblox WedgePart: tall at the back (+Y here), slope towards the front.
        Wedge => {
            m.pos = vec![v(-1., -1., -1.), v(1., -1., -1.), v(1., 1., -1.), v(-1., 1., -1.), v(-1., 1., 1.), v(1., 1., 1.)];
            // Roblox wedges are tall towards +Z(world), which is -Y in Z-up space.
            m.pos.iter_mut().for_each(|p| p.y = -p.y);
            for f in [&[0u32, 1, 2, 3][..], &[0, 4, 5, 1], &[3, 2, 5, 4], &[0, 3, 4], &[1, 5, 2]] { m.face(f); }
        }
        CornerWedge => {
            m.pos = vec![v(-1., -1., -1.), v(1., -1., -1.), v(1., 1., -1.), v(-1., 1., -1.), v(1., 1., 1.)];
            for f in [&[0u32, 3, 2, 1][..], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]] { m.face(f); }
        }
        Pyramid => {
            m.pos = vec![v(-1., -1., -1.), v(1., -1., -1.), v(1., 1., -1.), v(-1., 1., -1.), v(0., 0., 1.)];
            for f in [&[0u32, 3, 2, 1][..], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]] { m.face(f); }
        }
        Tube => {
            let i = o.inner.clamp(0.01, 0.99);
            let r = [ring(&mut m, seg, 1.0, -1.0), ring(&mut m, seg, 1.0, 1.0), ring(&mut m, seg, i, 1.0), ring(&mut m, seg, i, -1.0)];
            for k in 0..4 { let (a, b) = (r[k].clone(), r[(k + 1) % 4].clone()); wall(&mut m, &a, &b, k % 2 == 0); }
        }
        Stairs => {
            let n = o.seg.clamp(1, 200);
            let mut pts = vec![(-1.0, -1.0), (1.0, -1.0)];
            for i in (0..n).rev() {
                let (x0, z) = (-1.0 + 2.0 * i as f32 / n as f32, -1.0 + 2.0 * (i + 1) as f32 / n as f32);
                if i == n - 1 { pts.push((1.0, z)); }
                pts.push((x0, z));
                if i > 0 { pts.push((x0, z - 2.0 / n as f32)); }
            }
            prism(&mut m, &pts);
        }
        Arch => {
            let r = o.inner.clamp(0.05, 0.95);
            let mut pts = vec![(r, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (-r, -1.0)];
            for i in 0..=seg { let a = PI - PI * i as f32 / seg as f32; pts.push((a.cos() * r, a.sin() * r)); }
            prism(&mut m, &pts);
        }
        Gear => {
            let n = seg * 4;
            let ri = o.inner.clamp(0.2, 0.98);
            let mut lay = |z: f32| -> Vec<u32> { (0..n).map(|i| { let a = TAU * i as f32 / n as f32; let r = if i % 4 < 2 { 1.0 } else { ri }; m.add(v(a.cos() * r, a.sin() * r, z)) }).collect() };
            let (a, b) = (lay(-1.0), lay(1.0));
            wall(&mut m, &a, &b, false);
            m.face(&rev(&a));
            m.face(&b);
        }
        Path => {
            let n = o.seg.clamp(2, 256);
            for i in 0..n { let t = i as f32 / (n - 1) as f32; m.add(v(t * 2. - 1., (t * TAU).sin() * 0.5, 0.)); }
            m.loose = (0..n - 1).map(|i| [i, i + 1]).collect();
        }
        Vertex => { m.add(Vec3::ZERO); }
    }
    m.pos.iter_mut().for_each(|p| *p *= o.size * 0.5);
    crate::ops::uv_box(&mut m, None, 1.0 / o.size.max_element().max(0.001));
    if p == Plane { m.faces[0].uv = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].into_iter().collect(); }
    m
}

/// Fills flat outlines, with those inside others as holes. The corners stay in the order they came.
pub fn fill_loops(cs: Vec<Vec<Vec2>>) -> (Vec<Vec2>, Vec<[u32; 3]>) {
    let inside = |c: &[Vec2], p: Vec2| { let mut r = false; for i in 0..c.len() { let (a, b) = (c[i], c[(i + 1) % c.len()]); if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x { r = !r; } } r };
    let mut from = vec![0u32];
    for c in &cs { from.push(from.last().unwrap() + c.len() as u32); }
    let deep: Vec<usize> = (0..cs.len()).map(|i| (0..cs.len()).filter(|j| *j != i && cs[i].len() > 2 && inside(&cs[*j], cs[i][0])).count()).collect();
    let mut out = vec![];
    for o in (0..cs.len()).filter(|i| deep[*i] % 2 == 0 && cs[*i].len() > 2) {
        let mut ids: Vec<u32> = (from[o]..from[o + 1]).collect();
        let mut starts = vec![];
        for h in (0..cs.len()).filter(|h| deep[*h] == deep[o] + 1 && cs[*h].len() > 2 && inside(&cs[o], cs[*h][0])) { starts.push(ids.len()); ids.extend(from[h]..from[h + 1]); }
        let all: Vec<Vec2> = cs.iter().flatten().copied().collect();
        let flat: Vec<f64> = ids.iter().flat_map(|i| { let p = all[*i as usize]; [p.x as f64, p.y as f64] }).collect();
        let Ok(tri) = earcutr::earcut(&flat, &starts, 2) else { continue };
        for t in tri.chunks_exact(3) { let [a, b, c] = [ids[t[0]], ids[t[1]], ids[t[2]]]; let p = |i: u32| all[i as usize]; out.push(if (p(b) - p(a)).perp_dot(p(c) - p(a)) < 0.0 { [a, c, b] } else { [a, b, c] }); }
    }
    (cs.into_iter().flatten().collect(), out)
}

/// Extruded text from the bundled bold font.
pub fn text(s: &str, size: f32, depth: f32) -> Mesh { letters(include_bytes!("../assets/fonts/Oxanium-Bold.ttf"), s, size, depth) }
pub fn letters(font: &[u8], s: &str, size: f32, depth: f32) -> Mesh {
    let face = ttf_parser::Face::parse(font, 0).unwrap();
    struct B { c: Vec<Vec<Vec2>>, x: f32, k: f32 }
    impl B { fn p(&self, x: f32, y: f32) -> Vec2 { Vec2::new(self.x + x * self.k, y * self.k) } fn last(&self) -> Vec2 { *self.c.last().unwrap().last().unwrap() } }
    impl ttf_parser::OutlineBuilder for B {
        fn move_to(&mut self, x: f32, y: f32) { let p = self.p(x, y); self.c.push(vec![p]); }
        fn line_to(&mut self, x: f32, y: f32) { let p = self.p(x, y); self.c.last_mut().unwrap().push(p); }
        fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
            let (s, c, e) = (self.last(), self.p(a, b), self.p(x, y));
            for i in 1..=4 { let t = i as f32 / 4.0; self.c.last_mut().unwrap().push(s.lerp(c, t).lerp(c.lerp(e, t), t)); }
        }
        fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
            let (s, c1, c2, e) = (self.last(), self.p(a, b), self.p(c, d), self.p(x, y));
            for i in 1..=5 { let t = i as f32 / 5.0; let (p, q, r) = (s.lerp(c1, t), c1.lerp(c2, t), c2.lerp(e, t)); self.c.last_mut().unwrap().push(p.lerp(q, t).lerp(q.lerp(r, t), t)); }
        }
        fn close(&mut self) { let c = self.c.last_mut().unwrap(); if c.len() > 1 && c[0].distance(*c.last().unwrap()) < 1e-5 { c.pop(); } }
    }
    let k = size / face.units_per_em() as f32;
    let mut m = Mesh::default();
    let mut pen = 0.0;
    let area = |c: &[Vec2]| (0..c.len()).map(|i| c[i].perp_dot(c[(i + 1) % c.len()])).sum::<f32>() * 0.5;
    let inside = |c: &[Vec2], p: Vec2| { let mut r = false; for i in 0..c.len() { let (a, b) = (c[i], c[(i + 1) % c.len()]); if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x { r = !r; } } r };
    for ch in s.chars() {
        let Some(g) = face.glyph_index(ch) else { continue };
        let mut b = B { c: vec![], x: pen, k };
        face.outline_glyph(g, &mut b);
        pen += face.glyph_hor_advance(g).unwrap_or(500) as f32 * k;
        let mut cs = b.c;
        cs.retain(|c| c.len() > 2);
        // Fonts disagree on winding, so go by nesting: a contour inside an odd number of others is a hole.
        let deep: Vec<usize> = (0..cs.len()).map(|i| (0..cs.len()).filter(|j| *j != i && inside(&cs[*j], cs[i][0])).count()).collect();
        for (c, d) in cs.iter_mut().zip(&deep) { if (area(c) > 0.0) != (d % 2 == 0) { c.reverse(); } }
        for o in (0..cs.len()).filter(|i| deep[*i] % 2 == 0) {
            let holes: Vec<usize> = (0..cs.len()).filter(|h| deep[*h] == deep[o] + 1 && inside(&cs[o], cs[*h][0])).collect();
            let mut pts: Vec<Vec2> = cs[o].clone();
            let mut starts = vec![];
            for h in &holes { starts.push(pts.len()); pts.extend(&cs[*h]); }
            let flat: Vec<f64> = pts.iter().flat_map(|p| [p.x as f64, p.y as f64]).collect();
            let Ok(tri) = earcutr::earcut(&flat, &starts, 2) else { continue };
            let base = m.pos.len() as u32;
            let n = pts.len() as u32;
            for z in [0.0, depth] { pts.iter().for_each(|p| m.pos.push(p.extend(z))); }
            for t in tri.chunks(3) {
                let (a, mut b2, mut c) = (t[0], t[1], t[2]);
                if (pts[b2] - pts[a]).perp_dot(pts[c] - pts[a]) < 0.0 { std::mem::swap(&mut b2, &mut c); }
                let (a, b2, c) = (a as u32 + base, b2 as u32 + base, c as u32 + base);
                m.face(&[c, b2, a]);
                m.face(&[a + n, b2 + n, c + n]);
            }
            let mut from = 0;
            for end in starts.iter().copied().chain([pts.len()]) {
                for i in from..end { let j = if i + 1 == end { from } else { i + 1 }; let (i, j) = (i as u32 + base, j as u32 + base); m.face(&[i, j, j + n, i + n]); }
                from = end;
            }
        }
    }
    let (a, b) = m.bounds();
    let c = (a + b) * 0.5;
    // Stand it upright, facing -Y.
    m.pos.iter_mut().for_each(|p| { let q = *p - c; *p = Vec3::new(q.x, -q.z, q.y); });
    crate::ops::uv_box(&mut m, None, 1.0);
    m
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn solids_are_closed_and_face_outward() {
        for p in Prim::ALL {
            let m = build(p, &p.defaults());
            m.check();
            if !matches!(p, Plane | Circle | Grid | Path | Vertex) {
                assert!(m.is_closed(), "{p:?} open");
                assert!(m.volume() > 0.1, "{p:?} inside out: {}", m.volume());
            }
        }
        let t = text("Real 8", 1.0, 0.2);
        t.check();
        assert!(t.is_closed() && t.volume() > 0.0);
    }
}
