//! Pictures of the scene made without the graphics chip, which phones close to apps that aren't on the screen.
//! Follows the look of the shaders in render.rs, without outlines, grid lines and edit marks.
use crate::{light::Day, render::*, scene::Material, vfx};
use glam::{Mat3, Mat4, Vec2, Vec3, Vec4, Vec4Swizzles};
use std::{collections::HashMap, ops::Range};

const N: usize = 9; // numbers per corner in `Geo::tri`
const SUN: usize = 1536;
fn step(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn show(c: Vec3) -> Vec3 { c.clamp(Vec3::ZERO, Vec3::ONE).powf(1.0 / 2.2) }

/// Darkens creases, gaps and the ground right under things, where less light from the sky gets to.
fn corners(dep: &[f32], f: &Frame, w: usize, h: usize, part: Range<usize>) -> Vec<f32> {
    let rows = h;
    let mut out = vec![1.0f32; part.len() * w];
    let inv = f.cam.view_proj(w as f32 / h as f32).inverse();
    // How far away each pixel is.
    let (a, b) = (inv.row(2), inv.row(3));
    let far: Vec<f32> = dep.iter().map(|z| if *z >= 1.0 { f32::MAX } else if f.cam.ortho { a.z * z } else { 1.0 / (b.z * z + b.w) }).collect();
    if f.cam.ortho { return out; }
    // Size of one pixel at a distance of one.
    let px = { let (p, q) = (Vec2::splat(0.0), Vec2::new(w as f32, h as f32)); let (l, r) = (f.cam.ray(Vec2::new(0.0, q.y / 2.0), q).1, f.cam.ray(q / 2.0 + p, q).1); (l / l.dot(r) - r).length() / (q.x / 2.0) };
    let top = part.start;
    for y in part { for x in 0..w {
        let d = far[y * w + x];
        if d > 60.0 { continue; }
        // The flat plane this pixel lies in, from its closest neighbours.
        let at = |i: isize, j: isize| { let (u, v) = (x as isize + i, y as isize + j); if u < 0 || v < 0 || u >= w as isize || v >= rows as isize { f32::MAX } else { far[v as usize * w + u as usize] } };
        let slope = |i: isize, j: isize| { let (p, q) = (at(i, j) - d, d - at(-i, -j)); if p.abs() < q.abs() { p } else { q } };
        let (gx, gy) = (slope(1, 0), slope(0, 1));
        let size = d * px;
        // Surfaces seen almost from the side fade out of it.
        let keep = 1.0 - step(3.0, 10.0, gx.abs().max(gy.abs()) / size);
        if keep <= 0.0 { continue; }
        let turn = ((x * 7 + y * 13) % 16) as f32 * 0.3927;
        let mut dark = 0.0;
        for (reach, k) in [(0.045f32, 0.55f32), (0.22, 0.60)] {
            let r = (reach / size).min(110.0);
            if r < 1.5 { continue; }
            let mut s = 0.0;
            for i in 0..8 {
                let (t, q) = (turn + i as f32 * 0.7854, r * (0.25 + 0.75 * ((i * 5 + x + y * 3) % 8) as f32 / 8.0));
                let (u, v) = ((t.cos() * q).round(), (t.sin() * q).round());
                let e = at(u as isize, v as isize);
                if e == f32::MAX { continue; }
                // How far the neighbour stands out of that plane, towards the viewer.
                let out = d + gx * u + gy * v - e;
                let q = size * (u * u + v * v).sqrt();
                if out > q * 0.12 && out < reach * 2.5 { s += (out / q.max(1e-6)).min(1.0) * (1.0 - out / (reach * 2.5)); }
            }
            dark += k * s / 8.0;
        }
        out[(y - top) * w + x] = 1.0 - dark.min(0.75) * keep;
    } }
    out
}
/// Visit every pixel of a triangle in these rows with its depth and the share each corner has there.
fn fill(c: [Vec4; 3], w: usize, h: usize, rows: &Range<usize>, mut f: impl FnMut(usize, usize, f32, Vec3)) {
    if !c.iter().all(|c| c.is_finite()) { return; }
    let (mut poly, mut n) = ([(Vec4::ZERO, Vec3::ZERO); 4], 0);
    // Cut off what is behind the viewer.
    for i in 0..3 {
        let (a, b) = (c[i], c[(i + 1) % 3]);
        let (da, db) = (a.z + a.w, b.z + b.w);
        if da > 0.0 { poly[n] = (a, Vec3::AXES[i]); n += 1; }
        if (da > 0.0) != (db > 0.0) { let t = da / (da - db); poly[n] = (a.lerp(b, t), Vec3::AXES[i].lerp(Vec3::AXES[(i + 1) % 3], t)); n += 1; }
    }
    for k in 2..n {
        let t = [poly[0], poly[k - 1], poly[k]];
        if t.iter().any(|q| q.0.w < 1e-9) { continue; }
        let p = t.map(|q| Vec2::new((q.0.x / q.0.w * 0.5 + 0.5) * w as f32, (0.5 - q.0.y / q.0.w * 0.5) * h as f32));
        let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
        if area.abs() < 1e-9 || !area.is_finite() { continue; }
        let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
        let (x0, x1) = ((lo.x - 0.5).ceil().max(0.0) as usize, (hi.x + 0.5).floor().clamp(0.0, w as f32) as usize);
        let (y0, y1) = (((lo.y - 0.5).ceil().max(0.0) as usize).max(rows.start), ((hi.y + 0.5).floor().clamp(0.0, h as f32) as usize).min(rows.end));
        for y in y0..y1 {
            for x in x0..x1 {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let b = Vec3::new((p[1] - q).perp_dot(p[2] - q), (p[2] - q).perp_dot(p[0] - q), (p[0] - q).perp_dot(p[1] - q)) / area;
                if b.min_element() < 0.0 { continue; }
                let z = (0..3).map(|i| b[i] * t[i].0.z / t[i].0.w).sum::<f32>();
                if z > 1.0 { continue; }
                let v = Vec3::new(b.x / t[0].0.w, b.y / t[1].0.w, b.z / t[2].0.w);
                let v = v / (v.x + v.y + v.z);
                f(x, y, z, t[0].1 * v.x + t[1].1 * v.y + t[2].1 * v.z);
            }
        }
    }
}

struct Light<'a> { d: Day, f: &'a Frame, map: Vec<f32>, mat: Mat4, off: f32 }
impl Light<'_> {
    fn shade(&self, p: Vec3, n: Vec3) -> f32 {
        if self.map.is_empty() { return 1.0; }
        let c = self.mat.project_point3(p + n * self.off);
        let (x, y) = ((c.x * 0.5 + 0.5) * SUN as f32, (0.5 - c.y * 0.5) * SUN as f32);
        if !(1.0..SUN as f32 - 2.0).contains(&x) || !(1.0..SUN as f32 - 2.0).contains(&y) || c.z < -1.0 { return 1.0; }
        let mut s = 0;
        for j in 0..3 { for i in 0..3 { if c.z.min(0.999) - 0.002 <= self.map[(y as usize + j - 1) * SUN + x as usize + i - 1] { s += 1; } } }
        s as f32 / 9.0
    }
    fn lamps(&self, p: Vec3, n: Vec3) -> Vec3 {
        self.f.lamps.iter().map(|l| {
            let d = l.pos - p;
            let q = d.length_squared() / (l.range * l.range);
            if q >= 1.0 { return Vec3::ZERO; }
            let d = d.normalize_or_zero();
            let mut k = (1.0 - q) * (1.0 - q) * n.dot(d).max(0.0);
            if l.cone > -1.5 { k *= step(l.cone, l.cone * 0.75 + 0.25, -d.dot(l.dir)); }
            l.col * k
        }).sum()
    }
    fn amb(&self, n: Vec3) -> Vec3 { self.d.down.lerp(self.d.up, n.z * 0.5 + 0.5) }
    fn sky(&self, d: Vec3) -> Vec3 { self.d.low.lerp(self.d.top, d.z.clamp(0.0, 1.0).powf(0.55)) }
    /// What a surface mirrors: the sky with soft clouds and the glare around the sun above, the squares of the floor below.
    fn env(&self, p: Vec3, d: Vec3, r: f32, s: f32) -> Vec3 {
        let (l, up, g) = (&self.d, d.z.max(0.0), (1.0 - r) * (1.0 - r));
        let q = d.truncate() / (up + 0.22);
        let n = (q.x * 1.7 + (q.y * 1.3).sin() * 1.2).sin() * (q.y * 2.1 + (q.x * 0.9 + 1.0).sin() * 1.4).sin();
        let c = self.sky(d).lerp(l.up * 1.1 + l.sun * 0.75, step(0.05, 0.75, n) * step(0.03, 0.3, up) * 0.6 * g);
        let f = if self.f.sky.base {
            let t = p.z.max(0.0) / (-d.z).max(1e-3);
            let h = (p.truncate() + d.truncate() * t) / 2.0;
            let k = ((((h * 0.5) - (h * 0.5).floor() - 0.5).abs() * 2.0 - 0.5) / (0.03 + r * 1.5 + t * 0.02)).clamp(-Vec2::ONE, Vec2::ONE);
            let f = Vec3::splat(0.3175 + 0.0825 * k.x * k.y * (1.0 - r * 1.6).max(0.0)) * (l.up + l.sun * l.dir.z.max(0.0) * 0.8) * (1.0 - 0.55 * (-t * 1.4).exp());
            l.low.lerp(f, (-t * 0.02).exp())
        } else { l.down };
        let c = f.lerp(c, step(-0.02 - r * 0.6, 0.02 + r * 0.6, d.z)).lerp(self.amb(d), r * r);
        let (a, w) = (d.dot(l.dir).max(0.0), r.sqrt());
        c + l.sun * (s * a.powf(900.0 - 896.0 * w) * (9.0 - 8.65 * w) + a.powi(10) * 0.5 * g * step(-0.1, 0.1, d.z))
    }
    /// A point on a surface, as seen on the screen. `v` points at the viewer.
    fn lit(&self, m: &Material, a: Vec3, alpha: &mut f32, p: Vec3, n: Vec3, v: Vec3) -> Vec3 {
        let (d, a) = (&self.d, a.max(Vec3::ZERO).powf(2.2));
        let k = n.dot(d.dir).max(0.0);
        let s = if k > 0.0 { self.shade(p, n) } else { 0.0 };
        let back = n * 2.0 * n.dot(v) - v;
        let c = if self.f.shading != Shading::Material {
            a * (self.amb(n) + d.sun * k * s + self.lamps(p, n) + d.up * 0.22 * n.dot(v).max(0.0) + m.emission) + d.sun * s * 0.05 * back.dot(d.dir).max(0.0).powf(24.0)
        } else {
            let (r, nv) = (m.roughness.clamp(0.04, 1.0), n.dot(v).max(1e-3));
            let f0 = Vec3::splat(0.05 - 0.01 * step(0.1, 0.5, r)).lerp(a, m.metallic);
            let fr = f0 + (f0.max(Vec3::splat((1.0 - r) * (0.6 + 0.4 * m.metallic))) - f0) * (1.0 - nv).powi(5);
            if *alpha < 0.999 { *alpha += (1.0 - *alpha) * fr.max_element().clamp(0.0, 1.0); }
            a * (1.0 - m.metallic) * (Vec3::ONE - fr) * (self.amb(n) + d.sun * k * s + self.lamps(p, n) + d.up * 0.12 * nv) + self.env(p, back, r, s) * fr * (1.0 - 0.25 * r) + fr * self.lamps(p, back) * 0.5 + a * m.emission * 2.0
        };
        show(c / (Vec3::ONE + (c - 0.7).max(Vec3::ZERO) * 0.5))
    }
}

/// How solid a particle is at a point of its square, and how white-hot.
fn puff(look: i32, uv: Vec2, seed: f32) -> (f32, f32) {
    let h = |p: Vec2| { let mut p = (p * Vec2::new(0.1031, 0.1030)).fract_gl(); p += p.dot(Vec2::new(p.y, p.x) + 33.33); ((p.x + p.y) * p.x).rem_euclid(1.0) };
    let n = |p: Vec2| { let (i, f) = (p.floor(), p.fract_gl()); let f = f * f * (Vec2::splat(3.0) - f * 2.0); let m = |a: f32, b: f32, t: f32| a + (b - a) * t; m(m(h(i), h(i + Vec2::X), f.x), m(h(i + Vec2::Y), h(i + Vec2::ONE), f.x), f.y) };
    let fbm = |p: Vec2| n(p) * 0.55 + n(p * 2.1 + 7.0) * 0.3 + n(p * 4.3 + 19.0) * 0.15;
    let (r, s) = (uv.length(), Vec2::new(seed * 83.0, seed * 47.0));
    match look {
        0 => ((1.0 - r).max(0.0).powf(1.6), 1.0 - step(0.0, 0.45, r)),
        1 => (((1.0 - r).max(0.0).powf(1.1) * 1.8).min(1.0), 1.0 - step(0.1, 0.7, r)),
        2 => { let f = fbm(uv * 1.9 + s); ((1.0 - step(0.15, 1.0, r + (f - 0.5) * 0.95)) * (0.55 + 0.6 * f) * (1.0 - step(0.8, 1.0, r)), 0.0) }
        3 => {
            let x = uv.x + (fbm(Vec2::new(uv.y * 1.6, s.x)) - 0.5) * 0.5;
            let w = 0.72 - 0.62 * step(-0.7, 0.95, uv.y);
            let d = Vec2::new(x / w, (uv.y + 0.25).min(0.0) * 1.5).length();
            ((1.0 - step(0.1, 1.0, d)) * (1.0 - step(0.35, 1.0, uv.y)) * (1.0 - step(0.75, 1.0, r)) * (0.6 + 0.6 * fbm(uv * 2.2 + s)), (1.0 - step(0.0, 0.6, d)) * (1.0 - step(-0.6, 0.3, uv.y)))
        }
        4 => { let q = uv.abs(); let g = (1.0 - q.x * 9.0 * (q.y + 0.12) - q.y).max(0.0) + (1.0 - q.y * 9.0 * (q.x + 0.12) - q.x).max(0.0); ((g * 0.8).clamp(0.0, 1.0) * (1.0 - step(0.6, 1.0, r)), 1.0 - step(0.0, 0.25, r)) }
        5 => (1.0 - step(0.0, 0.16, (r - 0.8).abs()), 0.0),
        _ => (1.0 - step(0.92, 1.0, uv.abs().max_element()), 0.0),
    }
}

/// Softens the stair steps along edges and leaves the rest sharp.
fn smooth(p: &[Vec3], w: usize, h: usize) -> Vec<Vec3> {
    split(h, |rows| rows.flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| {
        let c = p[y * w + x];
        if x == 0 || y == 0 || x + 1 == w || y + 1 == h { return c; }
        let l = |c: Vec3| c.dot(Vec3::new(0.3, 0.59, 0.11));
        let (n, s, e, o) = (p[(y - 1) * w + x], p[(y + 1) * w + x], p[y * w + x + 1], p[y * w + x - 1]);
        let (ln, ls, le, lo, lc) = (l(n), l(s), l(e), l(o), l(c));
        let r = ln.max(ls).max(le).max(lo).max(lc) - ln.min(ls).min(le).min(lo).min(lc);
        if r < 0.06 { return c; }
        // Blend across the edge, toward the side that differs most.
        let (a, b) = if (ln - ls).abs() >= (le - lo).abs() { if (ln - lc).abs() > (ls - lc).abs() { (n, (e + o) * 0.5) } else { (s, (e + o) * 0.5) } } else if (le - lc).abs() > (lo - lc).abs() { (e, (n + s) * 0.5) } else { (o, (n + s) * 0.5) };
        c * 0.62 + a * 0.26 + b * 0.12
    }).collect())
}

/// Split the rows of a picture among the processor's cores.
fn split<T: Send>(rows: usize, f: impl Fn(Range<usize>) -> Vec<T> + Sync) -> Vec<T> {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
    std::thread::scope(|s| { let l: Vec<_> = (0..n).map(|i| { let f = &f; s.spawn(move || f(rows * i / n..rows * (i + 1) / n)) }).collect(); l.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect() })
}
fn mat(o: &DrawObj, i: u16) -> Material { o.mats.get(i as usize).or(o.mats.last()).cloned().unwrap_or_default() }

pub fn picture(f: &Frame, w: usize, h: usize) -> egui::ColorImage { picture_at(f, w, h, true) }
/// Pictures opened for drawing, kept while they are in use.
static OPEN: std::sync::Mutex<Vec<(u64, Option<std::sync::Arc<image::RgbaImage>>)>> = std::sync::Mutex::new(vec![]);
/// `fine` smooths edges by drawing at twice the size. Without it, a cheaper pass softens only the steps.
pub fn picture_at(f: &Frame, w: usize, h: usize, fine: bool) -> egui::ColorImage {
    let day = f.sky.day();
    // The scene as the sun sees it.
    let mut b: Option<(Vec3, Vec3)> = None;
    for o in &f.objs { for i in 0..8 { let p = o.model.transform_point3(Vec3::new(if i & 1 == 0 { o.bb.0.x } else { o.bb.1.x }, if i & 2 == 0 { o.bb.0.y } else { o.bb.1.y }, if i & 4 == 0 { o.bb.0.z } else { o.bb.1.z })); if p.is_finite() { b = Some(b.map_or((p, p), |(a, c)| (a.min(p), c.max(p)))); } } }
    let mut l = Light { d: day, f, map: vec![], mat: Mat4::IDENTITY, off: 0.0 };
    if let Some((lo, hi)) = b.filter(|_| f.sky.shadows) {
        let (c, r) = ((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(0.1) * 1.02);
        l.mat = Mat4::orthographic_rh_gl(-r, r, -r, r, 0.0, r * 4.0) * Mat4::look_to_rh(c + day.dir * r * 2.0, -day.dir, if day.dir.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z });
        l.off = r * 3.0 / SUN as f32;
        l.map = split(SUN, |rows| {
            let mut z = vec![1.0f32; rows.len() * SUN];
            for o in &f.objs {
                let (Some(g), m) = (&o.geo, l.mat * o.model) else { continue };
                for b in &g.batches {
                    if mat(o, b.0).color[3] < 0.5 { continue; }
                    for t in g.tri[b.1 as usize * N..(b.1 + b.2) as usize * N].chunks_exact(3 * N) { fill([0, 1, 2].map(|i| m * Vec3::from_slice(&t[i * N..]).extend(1.0)), SUN, SUN, &rows, |x, y, d, _| { let q = &mut z[(y - rows.start) * SUN + x]; *q = q.min(d); }); }
                }
            }
            z
        });
    }
    let mut tex: HashMap<u64, Option<std::sync::Arc<image::RgbaImage>>> = HashMap::new();
    for t in f.objs.iter().flat_map(|o| &o.mats).filter_map(|m| m.tex.as_ref()) { tex.entry(t.id).or_insert_with(|| {
        let mut l = OPEN.lock().unwrap();
        if let Some(x) = l.iter().find(|x| x.0 == t.id) { return x.1.clone(); }
        if l.len() > 24 { l.remove(0); }
        let i = image::load_from_memory(&t.bytes).ok().map(|i| std::sync::Arc::new(i.to_rgba8()));
        l.push((t.id, i.clone()));
        i
    }); }
    // Twice the size each way, then averaged, for smooth edges.
    let z = if fine { 2 } else { 1 };
    let (bw, bh) = (w * z, h * z);
    let vp = f.cam.view_proj(w as f32 / h as f32);
    let (eye, fwd) = (f.cam.eye(), f.cam.forward());
    let far = |o: &DrawObj| (o.model.transform_point3((o.bb.0 + o.bb.1) * 0.5) - eye).dot(fwd);
    let mut clear: Vec<&DrawObj> = f.objs.iter().filter(|o| o.mats.iter().any(|m| m.color[3] < 0.999)).collect();
    clear.sort_by(|a, b| far(b).total_cmp(&far(a)));
    let fog = (f.cam.dist * 4.0).max(260.0);
    let px = split(bh, |rows| {
        let mut col = Vec::with_capacity(rows.len() * bw);
        let mut dep = Vec::with_capacity(rows.len() * bw);
        for y in rows.clone() { for x in 0..bw {
            let (o, d) = f.cam.ray(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), Vec2::new(bw as f32, bh as f32));
            let s = d.dot(day.dir).max(0.0);
            let (mut c, mut z) = (l.sky(d) + day.sun * (s.powf(900.0) * 4.0 + s.powf(24.0) * 0.12), 1.0);
            let t = -o.z / d.z;
            let p = o + d * t;
            if f.sky.base && t > 0.0 && p.x.abs() < PLATE && p.y.abs() < PLATE {
                let q = vp * p.extend(1.0);
                if q.z > -q.w {
                    let odd = ((p.x / 2.0).floor() + (p.y / 2.0).floor()).rem_euclid(2.0);
                    // Squares smaller than a pixel blend into one grey.
                    let k = odd + (0.5 - odd) * step(0.3, 1.0, f.cam.px(p, bh as f32) / d.z.abs().max(1e-3) / 2.0);
                    let g = Vec3::splat(0.235 + 0.165 * k) * (l.amb(Vec3::Z) + day.sun * day.dir.z.max(0.0) * l.shade(p, Vec3::Z) + l.lamps(p, Vec3::Z));
                    let e = (p - eye).length() / fog;
                    (c, z) = (g.lerp(day.low, 1.0 - (-e * e).exp()), q.z / q.w);
                }
            }
            col.push(show(c));
            dep.push(z);
        } }
        let mut draw = |o: &DrawObj, solid: bool| {
            let Some(g) = &o.geo else { return };
            let (m, nm) = (vp * o.model, Mat3::from_mat4(o.model).inverse().transpose());
            for b in &g.batches {
                let mt = mat(o, b.0);
                if (mt.color[3] >= 0.999) != solid || mt.color[3] < 0.05 { continue; }
                let im = mt.tex.as_ref().and_then(|t| tex.get(&t.id)?.as_ref());
                for t in g.tri[b.1 as usize * N..(b.1 + b.2) as usize * N].chunks_exact(3 * N) {
                    let at = |i: usize, k: usize| Vec3::from_slice(&t[i * N + k..]);
                    fill([0, 1, 2].map(|i| m * at(i, 0).extend(1.0)), bw, bh, &rows, |x, y, z, s| {
                        let i = (y - rows.start) * bw + x;
                        if z > dep[i] { return; }
                        let mix = |k: usize| at(0, k) * s.x + at(1, k) * s.y + at(2, k) * s.z;
                        let p = o.model.transform_point3(mix(0));
                        let v = if f.cam.ortho { -fwd } else { (eye - p).normalize_or(-fwd) };
                        let n = (nm * mix(3)).normalize_or(v);
                        let back = n.dot(v) < 0.0;
                        let (mut a, uv) = (Vec4::from(mt.color), mix(6).truncate());
                        if let Some(im) = im { let q = |u: f32, n: u32| ((u.rem_euclid(1.0) * n as f32) as u32).min(n - 1); a *= Vec4::from(im.get_pixel(q(uv.x, im.width()), q(1.0 - uv.y, im.height())).0.map(|c| c as f32 / 255.0)); }
                        if a.w < 0.05 { return; }
                        let col3 = a.xyz();
                        let mut c = l.lit(&mt, col3, &mut a.w, p, if back { -n } else { n }, v);
                        if back { c *= 0.8; }
                        col[i] = col[i].lerp(c, if solid && im.is_none() { 1.0 } else { a.w });
                        if solid { dep[i] = z; }
                    });
                }
            }
        };
        for o in &f.objs { draw(o, true); }
        for o in &clear { draw(o, false); }
        for t in f.fx.chunks_exact(vfx::STRIDE * 3) {
            let v = |i: usize| &t[i * vfx::STRIDE..];
            let (c, glow) = (Vec4::from_slice(&t[5..]), t[10]);
            fill([0, 1, 2].map(|i| vp * Vec3::from_slice(v(i)).extend(1.0)), bw, bh, &rows, |x, y, z, s| {
                let i = (y - rows.start) * bw + x;
                if z > dep[i] { return; }
                let uv = Vec2::from_slice(&v(0)[3..]) * s.x + Vec2::from_slice(&v(1)[3..]) * s.y + Vec2::from_slice(&v(2)[3..]) * s.z;
                let (a, core) = puff(t[9] as i32, uv, t[11]);
                let a = a.clamp(0.0, 1.0) * c.w;
                col[i] = (col[i] * (1.0 - a * (1.0 - glow)) + c.xyz().lerp(Vec3::ONE, core * 0.55 * glow) * a).min(Vec3::ONE);
            });
        }
        col.into_iter().zip(dep).collect()
    });
    let (mut px, dep): (Vec<Vec3>, Vec<f32>) = px.into_iter().unzip();
    if fine && f.shading == Shading::Material { 
        let k = split(bh, |rows| corners(&dep, f, bw, bh, rows));
        // The dots repeat every 4 pixels, so the average of 4 x 4 of the same surface has none.
        let k = split(bh, |rows| rows.flat_map(|y| (0..bw).map(move |x| (x, y))).map(|(x, y)| {
            let (z, mut s, mut n) = (dep[y * bw + x], 0.0, 0.0);
            for v in y.saturating_sub(2)..(y + 2).min(bh) { for u in x.saturating_sub(2)..(x + 2).min(bw) { let i = v * bw + u; if (dep[i] - z).abs() < (1.0 - z) * 0.03 + 1e-7 { s += k[i]; n += 1.0; } } }
            if n > 0.0 { s / n } else { k[y * bw + x] }
        }).collect());
        px.iter_mut().zip(k).for_each(|(c, k)| *c *= k);
    }
    let rgb = |c: Vec3| egui::Color32::from_rgb((c.x * 255.0) as u8, (c.y * 255.0) as u8, (c.z * 255.0) as u8);
    if !fine { return egui::ColorImage { size: [w, h], pixels: smooth(&px, w, h).into_iter().map(rgb).collect() }; }
    let pixels = (0..w * h).map(|i| { let (x, y) = (i % w * 2, i / w * 2); let c = (px[y * bw + x] + px[y * bw + x + 1] + px[(y + 1) * bw + x] + px[(y + 1) * bw + x + 1]) * 63.75; egui::Color32::from_rgb(c.x as u8, c.y as u8, c.z as u8) }).collect();
    egui::ColorImage { size: [w, h], pixels }
}

#[cfg(test)]
mod t {
    #[test]
    fn draws_what_is_there() {
        use crate::{editor::Editor, scene::*};
        let mut s = crate::starter(crate::Start::Cube);
        s.objects[0].mats = vec![Material { color: [1.0, 0.1, 0.1, 1.0], ..Default::default() }];
        let mut e = Editor::new(s);
        e.frame_all();
        while e.cam.tick(0.1) {}
        let i = super::picture(&e.frame(), 160, 90);
        let (mid, sky) = (i.pixels[45 * 160 + 80], i.pixels[80]);
        assert!(mid.r() > mid.g() + 60, "{mid:?}");
        assert!(sky.b() >= sky.r(), "{sky:?}");
    }
}
