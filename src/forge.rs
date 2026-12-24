//! The mesh engine: shapes blended into one smooth skin, sections joined into a body, and profiles run along curves.
use crate::{mesh::*, modifiers::nets, ops};
use glam::{Mat3, Quat, Vec2, Vec3};
use serde::Deserialize;

#[derive(Clone, Copy, PartialEq, Debug, Default, Deserialize)]
pub enum Form { #[default] Ball, Limb, Box, Cylinder, Ring }
#[derive(Clone, Copy, PartialEq, Debug, Default, Deserialize)]
pub enum How { #[default] Add, Cut, Keep, /** Leaves the shape alone and only colors what is inside. */ Paint }
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Blob {
    pub form: Form, pub how: How,
    pub at: Vec3, /** The other end of a limb. */ pub to: Option<Vec3>,
    /// Full width, depth and height of a ball, box or cylinder.
    pub size: Vec3, pub rotation: Vec3,
    /// Thickness of a limb at each end, or of a ring and its tube.
    pub radius: f32, pub end_radius: Option<f32>,
    /// How far it melts into what is already there.
    pub blend: Option<f32>,
    /// Rounds the edges of boxes and cylinders.
    pub round: f32,
    /// Also made on the other side of x = 0.
    pub mirror: bool,
    pub color: Option<String>,
    /// Length of the fur here, times the coat's.
    pub fur: Option<f32>,
}
impl Default for Blob { fn default() -> Self { Blob { form: Form::Ball, how: How::Add, at: Vec3::ZERO, to: None, size: Vec3::ONE, rotation: Vec3::ZERO, radius: 0.2, end_radius: None, blend: None, round: 0.0, mirror: false, color: None, fur: None } } }

struct Sh { b: Blob, q: Quat, lo: Vec3, hi: Vec3, k: f32 }
fn dist(s: &Sh, p: Vec3) -> f32 {
    let b = &s.b;
    if b.form == Form::Limb {
        // A cone with round ends.
        let (a, c) = (b.at, b.to.unwrap_or(b.at));
        let (r1, r2) = (b.radius, b.end_radius.unwrap_or(b.radius));
        let d = c - a; let l = d.length_squared().max(1e-9);
        let t = ((p - a).dot(d) / l).clamp(0.0, 1.0);
        // Lean toward the thicker end, so the sides stay straight.
        let t = (t + (p - a - d * t).length() * (r2 - r1) / l).clamp(0.0, 1.0);
        return (p - a - d * t).length() - (r1 + (r2 - r1) * t);
    }
    let q = s.q.inverse() * (p - b.at);
    let h = b.size * 0.5;
    match b.form {
        Form::Ball => { let k = (q / h).length(); let g = (q / (h * h)).length(); if g < 1e-6 { -h.min_element() } else { k * (k - 1.0) / g } }
        Form::Box => { let r = b.round.min(h.min_element()); let d = q.abs() - h + r; d.max(Vec3::ZERO).length() + d.max_element().min(0.0) - r }
        Form::Cylinder => { let r = b.round.min(h.min_element()); let e = Vec2::new(q.x / h.x, q.y / h.y).length(); let w = h.x.min(h.y); let d = Vec2::new((e - 1.0) * w + r, q.z.abs() - h.z + r); d.max(Vec2::ZERO).length() + d.max_element().min(0.0) - r }
        _ => { let t = b.end_radius.unwrap_or(b.radius * 0.25); Vec2::new(q.truncate().length() - b.radius, q.z).length() - t }
    }
}
fn melt(a: f32, b: f32, k: f32) -> f32 { if k <= 1e-6 { return a.min(b); } let h = (k - (a - b).abs()).max(0.0) / k; a.min(b) - h * h * k * 0.25 }

/// Colors and fur over a sculpted skin.
#[derive(Default)]
pub struct Coat { pub base: String, /** How gently colors run into each other. */ pub soft: Option<f32>, pub fur: f32, /** Size of overlapping scales. */ pub scales: f32, pub count: Option<usize>, /** The way the fur lies. */ pub comb: Vec3 }
const WIDE: u32 = 128; const TALL: u32 = 16;
fn hex(s: &str) -> Result<[f32; 3], String> { let h = s.trim_start_matches('#'); let n = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6).ok_or_else(|| format!("\"{s}\" isn't a hex color"))?; Ok([(n >> 16) as f32, (n >> 8 & 255) as f32, (n & 255) as f32]) }
/// Every pair of colors gets a strip that runs from one to the other, darker at one edge and lighter at the other.
fn palette(c: &[[f32; 3]]) -> Vec<u8> {
    let rows: Vec<_> = (0..c.len()).flat_map(|a| (a..c.len()).map(move |b| (a, b))).collect();
    let i = image::RgbImage::from_fn(WIDE, TALL * rows.len() as u32, |x, y| { let (a, b) = rows[(y / TALL) as usize]; let t = x as f32 / (WIDE - 1) as f32; let l = 0.55 + 0.75 * ((y % TALL) as f32 + 0.5) / TALL as f32; image::Rgb([0, 1, 2].map(|k| ((c[a][k] + (c[b][k] - c[a][k]) * t) * l + (l - 1.0).max(0.0) * 26.0).clamp(0.0, 255.0) as u8)) });
    let mut o = vec![];
    i.write_to(&mut std::io::Cursor::new(&mut o), image::ImageFormat::Png).unwrap();
    o
}
/// Blends the shapes and wraps them in one skin. `detail` is the number of cells along the longest side.
pub fn sculpt(l: &[Blob], blend: f32, detail: u32, bumps: f32, bump_size: f32, seed: u32, coat: &Coat) -> Result<(Mesh, Option<Vec<u8>>), String> {
    let mut v = vec![];
    for (i, b) in l.iter().enumerate() {
        let ok = b.at.is_finite() && b.size.is_finite() && b.rotation.is_finite() && b.to.is_none_or(|t| t.is_finite()) && [b.radius, b.end_radius.unwrap_or(0.1), b.round, b.blend.unwrap_or(0.0)].iter().all(|x| x.is_finite() && (0.0..=1e4).contains(x)) && b.at.abs().max_element() < 1e4;
        if !ok { return Err(format!("shape {i} is out of range")); }
        if !matches!(b.form, Form::Limb | Form::Ring) && b.size.min_element() <= 1e-4 { return Err(format!("shape {i} needs a size above 0")); }
        if b.form == Form::Limb && b.to.is_none() { return Err(format!("shape {i} is a Limb, so it needs to")); }
        if matches!(b.form, Form::Limb | Form::Ring) && b.radius <= 1e-4 { return Err(format!("shape {i} needs a radius above 0")); }
        for side in 0..if b.mirror { 2 } else { 1 } {
            let mut b = b.clone();
            if side == 1 { b.at.x = -b.at.x; if let Some(t) = &mut b.to { t.x = -t.x; } b.rotation.y = -b.rotation.y; b.rotation.z = -b.rotation.z; }
            let r = b.rotation.to_array().map(f32::to_radians);
            let q = Quat::from_euler(glam::EulerRot::ZYX, r[2], r[1], r[0]);
            let k = b.blend.unwrap_or(blend).max(0.0);
            let (lo, hi) = match b.form {
                Form::Limb => { let (t, r) = (b.to.unwrap(), b.radius.max(b.end_radius.unwrap_or(0.0))); (b.at.min(t) - r, b.at.max(t) + r) }
                Form::Ring => { let r = b.radius + b.end_radius.unwrap_or(b.radius * 0.25); (b.at - r, b.at + r) }
                _ => { let m = Mat3::from_quat(q); let h = b.size * 0.5; let e = m.x_axis.abs() * h.x + m.y_axis.abs() * h.y + m.z_axis.abs() * h.z; (b.at - e, b.at + e) }
            };
            v.push(Sh { b, q, lo, hi, k });
        }
    }
    let solid: Vec<&Sh> = v.iter().filter(|s| s.b.how == How::Add).collect();
    if solid.is_empty() { return Err("give at least one shape to add".into()); }
    let (lo, hi) = solid.iter().fold((Vec3::MAX, Vec3::MIN), |a, s| (a.0.min(s.lo - s.k * 0.25), a.1.max(s.hi + s.k * 0.25)));
    let (lo, hi) = (lo - bumps.abs(), hi + bumps.abs());
    let h = (hi - lo).max_element() / detail.clamp(12, 180) as f32;
    let o = lo - h * 2.0 + Vec3::new(0.0131, 0.0237, 0.0173) * h;
    let d = ((hi - o) / h).ceil().as_uvec3() + 3;
    let (nx, ny, nz) = (d.x as usize, d.y as usize, d.z as usize);
    let at = |p: Vec3| {
        let mut f = 1e6f32;
        for s in &v {
            // Too far away to matter here.
            let far = (s.lo - p).max(p - s.hi).max(Vec3::ZERO).length();
            match s.b.how {
                How::Add => if far - s.k < f { f = melt(f, dist(s, p), s.k); },
                How::Cut => if -far + s.k > f { f = -melt(-f, dist(s, p), s.k); },
                How::Keep => f = -melt(-f, -dist(s, p), s.k),
                How::Paint => {}
            }
        }
        if bumps != 0.0 && f.abs() < h * 4.0 + bumps.abs() * 2.0 { let q = p / bump_size.max(1e-3); f -= bumps * (noise3(q, seed) + noise3(q * 2.1, seed + 7) * 0.5 + noise3(q * 4.3, seed + 19) * 0.25) / 1.75; }
        f
    };
    let cpu = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
    let g: Vec<f32> = std::thread::scope(|s| (0..cpu).map(|c| { let at = &at; s.spawn(move || { let mut l = Vec::with_capacity(nx * ny * (nz / cpu + 1)); for z in nz * c / cpu..nz * (c + 1) / cpu { for y in 0..ny { for x in 0..nx { l.push(-at(o + Vec3::new(x as f32, y as f32, z as f32) * h)); } } } l }) }).collect::<Vec<_>>().into_iter().flat_map(|t| t.join().unwrap()).collect());
    let mut m = nets(&g, [nx, ny, nz], o, h, 0.0);
    if m.faces.is_empty() { return Err("nothing was left of the shapes".into()); }
    // Pull every point onto the true surface, which keeps small features crisp.
    for p in &mut m.pos { for _ in 0..3 { let f = at(*p); let e = h * 0.25; let n = Vec3::new(at(*p + Vec3::X * e) - f, at(*p + Vec3::Y * e) - f, at(*p + Vec3::Z * e) - f) / e; let q = n.length_squared(); if q < 0.05 { break; } let s = n * (f / q); *p -= s.clamp_length_max(h * 0.5); } }
    if v.iter().all(|s| s.b.color.is_none()) && coat.fur <= 0.0 && coat.scales <= 0.0 { ops::uv_box(&mut m, None, 1.0 / (hi - lo).max_element()); return Ok((m, None)); }
    let mut names: Vec<String> = vec![coat.base.to_uppercase()];
    let of: Vec<Option<usize>> = v.iter().map(|s| s.b.color.as_ref().map(|c| { let c = c.to_uppercase(); names.iter().position(|n| *n == c).unwrap_or_else(|| { names.push(c); names.len() - 1 }) })).collect();
    if names.len() > 10 { return Err("one sculpt can have 10 colors at most".into()); }
    let cols = names.iter().map(|n| hex(n)).collect::<Result<Vec<_>, _>>()?;
    let soft = coat.soft.unwrap_or(blend * 0.3).max(h * 0.8);
    // How much of each color, and how long the fur, at a point of the skin.
    let mix = |p: Vec3| -> ([f32; 10], f32) {
        let d: Vec<f32> = v.iter().map(|s| dist(s, p)).collect();
        let near = v.iter().zip(&d).filter(|(s, _)| s.b.how == How::Add).fold(f32::MAX, |a, x| a.min(*x.1));
        let (mut w, mut all, mut fur) = ([0.0f32; 10], 0.0, 0.0);
        for (i, s) in v.iter().enumerate().filter(|x| x.1.b.how == How::Add) { let k = (-(d[i] - near) / soft).exp(); w[of[i].unwrap_or(0)] += k; fur += k * s.b.fur.unwrap_or(1.0); all += k; }
        w.iter_mut().for_each(|x| *x /= all); fur /= all;
        for (i, s) in v.iter().enumerate().filter(|x| matches!(x.1.b.how, How::Paint | How::Cut)) {
            let t = ((-d[i] / soft + if s.b.how == How::Cut { 1.0 } else { 0.5 }).clamp(0.0, 1.0)).powi(2); let t = t * (3.0 - 2.0 * t.sqrt());
            if let Some(c) = of[i] { w.iter_mut().for_each(|x| *x *= 1.0 - t); w[c] += t; }
            if let Some(k) = s.b.fur { fur += (k - fur) * t; }
        }
        (w, fur.clamp(0.0, 5.0))
    };
    let n = cols.len();
    let rows = (n * (n + 1) / 2) as f32;
    // `light` runs from 0, dark, to 1.
    let place = |w: &[&[f32; 10]], light: &[f32], f: &mut Face| {
        let mut s: Vec<(f32, usize)> = (0..n).map(|c| (w.iter().map(|x| x[c]).sum(), c)).collect();
        s.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (a, b) = if n == 1 { (0, 0) } else { (s[0].1.min(s[1].1), s[0].1.max(s[1].1)) };
        let row = (a * n - a * (a + 1) / 2 + b) as f32;
        for (k, uv) in f.uv.iter_mut().enumerate() { let t = if a == b { 0.0 } else { w[k][b] / (w[k][a] + w[k][b]).max(1e-6) }; *uv = Vec2::new((0.5 + t * (WIDE as f32 - 1.0)) / WIDE as f32, 1.0 - (row + 0.06 + 0.88 * light[k].clamp(0.0, 1.0)) / rows); }
    };
    let all: Vec<([f32; 10], f32)> = std::thread::scope(|s| m.pos.chunks(m.pos.len() / cpu + 1).map(|c| { let mix = &mix; s.spawn(move || c.iter().map(|p| mix(*p)).collect::<Vec<_>>()) }).collect::<Vec<_>>().into_iter().flat_map(|t| t.join().unwrap()).collect());
    let size = (hi - lo).max_element();
    // Uneven tone, as skin and fur have.
    let tone = |p: Vec3| 0.55 + 0.1 * noise3(p / size * 14.0, seed + 3) + 0.07 * noise3(p / size * 60.0, seed + 5);
    for f in &mut m.faces { let id: Vec<usize> = f.v.iter().map(|i| *i as usize).collect(); let w: Vec<&[f32; 10]> = id.iter().map(|i| &all[*i].0).collect(); let l: Vec<f32> = id.iter().map(|i| tone(m.pos[*i])).collect(); place(&w, &l, f); }
    if coat.scales > 0.0 {
        let tris: Vec<([Vec3; 3], f32)> = m.faces.iter().flat_map(|f| (1..f.v.len() - 1).map(|k| [f.v[0], f.v[k], f.v[k + 1]])).map(|t| { let t = t.map(|i| m.pos[i as usize]); (t, (t[1] - t[0]).cross(t[2] - t[0]).length() * 0.5) }).collect();
        let mut sum = 0.0;
        let run: Vec<f32> = tris.iter().map(|t| { sum += t.1; sum }).collect();
        let most = coat.count.unwrap_or(16_000).clamp(1, 30_000);
        let s0 = coat.scales.max((sum / most as f32).sqrt() * 0.9);
        let mut r = { let mut k = 0u32; move || { k += 1; unit(k, seed.wrapping_add(431)) } };
        let comb = coat.comb.normalize_or(Vec3::new(0.0, 1.0, -0.15).normalize());
        // Close together but never piled up.
        let cell = s0 * 0.62;
        let mut taken: std::collections::HashMap<[i32; 3], Vec<(Vec3, f32)>> = Default::default();
        let mut made = 0;
        for _ in 0..most * 14 {
            if made >= most { break; }
            let pick = r() * sum;
            let ([a, b, c], _) = tris[run.partition_point(|x| *x < pick).min(tris.len() - 1)];
            let (mut x, mut y) = (r(), r()); if x + y > 1.0 { (x, y) = (1.0 - x, 1.0 - y); }
            let p = a + (b - a) * x + (c - a) * y;
            let (w, k) = mix(p);
            if k < 0.15 { continue; }
            let len = s0 * k.min(2.5) * (0.92 + 0.16 * r());
            let g = (p / cell).floor().as_ivec3();
            let gap = len * 0.6;
            let z = (gap / cell).ceil() as i32;
            if (-z..=z).any(|i| (-z..=z).any(|j| (-z..=z).any(|k| taken.get(&[g.x + i, g.y + j, g.z + k]).is_some_and(|l| l.iter().any(|q| q.0.distance(p) < gap.min(q.1).max(gap * 0.6)))))) { continue; }
            taken.entry(g.to_array()).or_default().push((p, gap));
            made += 1;
            let nrm = (b - a).cross(c - a).normalize_or(Vec3::Z);
            let go = (comb - nrm * comb.dot(nrm)).normalize_or(nrm.any_orthonormal_vector());
            let side = nrm.cross(go);
            let at = m.pos.len() as u32;
            let q = |f: f32, s: f32, u: f32| p + go * (f * len) + side * (s * len) + nrm * (u * len);
            m.pos.extend([q(-0.45, 0.0, -0.09), q(0.0, -0.47, -0.04), q(0.0, 0.47, -0.04), q(0.42, -0.3, 0.0), q(0.42, 0.3, 0.0), q(0.74, 0.0, 0.02), q(0.16, 0.0, 0.085)]);
            let t = tone(p) - 0.08 + 0.42 * (r() - 0.5);
            for (v, l) in [([0u32, 1, 6], [-0.45f32, -0.3, 0.12]), ([1, 3, 6], [-0.3, 0.05, 0.12]), ([3, 5, 6], [0.05, 0.32, 0.12]), ([5, 4, 6], [0.32, 0.05, 0.12]), ([4, 2, 6], [0.05, -0.3, 0.12]), ([2, 0, 6], [-0.3, -0.45, 0.12])] {
                let mut f = Face::new(&v.map(|i| at + i));
                let l = l.map(|x| t + x);
                place(&[&w; 3], &l, &mut f);
                m.faces.push(f);
            }
        }
    }
    if coat.fur > 0.0 {
        let tris: Vec<([u32; 3], f32)> = m.faces.iter().flat_map(|f| (1..f.v.len() - 1).map(|k| [f.v[0], f.v[k], f.v[k + 1]])).map(|t| { let [a, b, c] = t.map(|i| m.pos[i as usize]); (t, (b - a).cross(c - a).length() * 0.5) }).collect();
        let area: f32 = tris.iter().map(|t| t.1).sum();
        let many = coat.count.unwrap_or((area / (coat.fur * 0.16).powi(2)) as usize).clamp(1, 30000);
        let (each, mut left) = (area / many as f32, 0.0);
        let mut r = { let mut k = 0u32; move || { k += 1; unit(k, seed.wrapping_add(901)) } };
        let comb = coat.comb.normalize_or(Vec3::new(0.0, 1.0, -0.5).normalize());
        for (t, a) in tris {
            left += a / each;
            while left > 0.0 {
                if r() > left { left = 0.0; break; }
                left -= 1.0;
                let [a, b, c] = t.map(|i| m.pos[i as usize]);
                let (mut x, mut y) = (r(), r()); if x + y > 1.0 { (x, y) = (1.0 - x, 1.0 - y); }
                let p = a + (b - a) * x + (c - a) * y;
                let nrm = (b - a).cross(c - a).normalize_or(Vec3::Z);
                let (w, k) = mix(p);
                let len = coat.fur * k * (0.65 + 0.7 * r());
                if len < coat.fur * 0.06 { continue; }
                // Lies along the skin and lifts a little toward its tip.
                let flat = (comb - nrm * comb.dot(nrm)).normalize_or(nrm.any_orthonormal_vector());
                let side = nrm.cross(flat);
                let turn = (r() - 0.5) * 0.7;
                let (go, side) = ((flat * turn.cos() + side * turn.sin()), (side * turn.cos() - flat * turn.sin()));
                let lift = 0.16 + 0.22 * r();
                let wide = len * (0.055 + 0.035 * r());
                let tip = p + go * len + nrm * len * lift * 0.7;
                let root = p - nrm * len * 0.05 - go * len * 0.1;
                let at = m.pos.len() as u32;
                // Fine and flat, so the light falls on it as on the skin below.
                m.pos.extend([root - side * wide, root + nrm * wide * 0.9, root + side * wide, tip]);
                let shade = tone(p) - 0.1 + 0.22 * r();
                for (v, l) in [(&[0u32, 1, 3][..], &[-0.1f32, -0.02, 0.2][..]), (&[1, 2, 3], &[-0.02, -0.1, 0.2]), (&[2, 0, 3], &[-0.05, -0.05, 0.1]), (&[2, 1, 0], &[-0.1; 3])] {
                    let mut f = Face::new(&v.iter().map(|i| at + i).rev().collect::<Vec<_>>());
                    f.smooth = true;
                    let l: Vec<f32> = l.iter().rev().map(|x| shade + x).collect();
                    place(&vec![&w; v.len()], &l, &mut f);
                    m.faces.push(f);
                }
            }
        }
    }
    Ok((m, Some(palette(&cols))))
}
/// An even spread from 0 to 1.
fn unit(i: u32, seed: u32) -> f32 { ops::hash(i, seed) * 0.5 + 0.5 }
fn noise3(p: Vec3, s: u32) -> f32 {
    let (i, f) = (p.floor(), p - p.floor());
    let f = f * f * (Vec3::splat(3.0) - f * 2.0);
    let v = |x: i32, y: i32, z: i32| unit((i.x as i32 + x).wrapping_mul(73_856_093) as u32 ^ (i.y as i32 + y).wrapping_mul(19_349_663) as u32 ^ (i.z as i32 + z).wrapping_mul(83_492_791) as u32, s);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let q = |z| l(l(v(0, 0, z), v(1, 0, z), f.x), l(v(0, 1, z), v(1, 1, z), f.x), f.y);
    l(q(0), q(1), f.z) * 2.0 - 1.0
}

/// A smooth curve through the points, evenly spaced along its length. Fewer than `n` points come back only for a dead path.
pub fn curve(p: &[Vec3], closed: bool, n: usize) -> Vec<Vec3> {
    let k = p.len();
    if k < 3 && !closed || k < 3 { return even(p, closed, n); }
    let at = |i: isize| if closed { p[i.rem_euclid(k as isize) as usize] } else if i < 0 { p[0] * 2.0 - p[1] } else if i >= k as isize { p[k - 1] * 2.0 - p[k - 2] } else { p[i as usize] };
    let mut l = vec![];
    for i in 0..if closed { k } else { k - 1 } as isize {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        // Centripetal, so tight corners don't loop back on themselves.
        let t = |a: Vec3, b: Vec3| a.distance(b).sqrt().max(1e-4);
        let (t0, t1) = (0.0, t(a, b)); let t2 = t1 + t(b, c); let t3 = t2 + t(c, d);
        for j in 0..24 { let t = t1 + (t2 - t1) * j as f32 / 24.0; let m = |p: Vec3, q: Vec3, u: f32, v: f32| p * ((v - t) / (v - u)) + q * ((t - u) / (v - u)); let (x, y, z) = (m(a, b, t0, t1), m(b, c, t1, t2), m(c, d, t2, t3)); let (x, y) = (m(x, y, t0, t2), m(y, z, t1, t3)); l.push(m(x, y, t1, t2)); }
    }
    if !closed { l.push(p[k - 1]); }
    even(&l, closed, n)
}
pub fn even(p: &[Vec3], closed: bool, n: usize) -> Vec<Vec3> {
    let mut l = p.to_vec();
    if closed && !p.is_empty() { l.push(p[0]); }
    let mut s = vec![0.0f32];
    for w in l.windows(2) { s.push(s.last().unwrap() + w[0].distance(w[1])); }
    let (all, mut i) = (*s.last().unwrap(), 0);
    if all < 1e-6 || l.len() < 2 { return vec![]; }
    let m = if closed { n } else { n - 1 }.max(1) as f32;
    (0..n).map(|k| { let d = all * k as f32 / m; while i + 2 < s.len() && s[i + 1] < d { i += 1; } l[i].lerp(l[i + 1], ((d - s[i]) / (s[i + 1] - s[i]).max(1e-9)).clamp(0.0, 1.0)) }).collect()
}
/// Which way is right and up at each point of a path. Level where it can be; upside down through a loop.
pub fn frames(p: &[Vec3], closed: bool) -> Vec<[Vec3; 3]> {
    let n = p.len();
    let dir = |i: usize| { let a = if i == 0 { if closed { p[n - 1] } else { p[0] } } else { p[i - 1] }; let b = if i + 1 == n { if closed { p[0] } else { p[n - 1] } } else { p[i + 1] }; (b - a).normalize_or(Vec3::Y) };
    let d0 = dir(0);
    let flat = |d: Vec3| (Vec3::Z - d * d.z).normalize_or_zero();
    let mut up = if flat(d0) == Vec3::ZERO { Vec3::X } else { flat(d0) };
    let mut o = vec![];
    for i in 0..n {
        let d = dir(i);
        // Carried along from the last one, then eased back to level while the right way up.
        up = (up - d * up.dot(d)).normalize_or(up);
        let f = flat(d);
        let k = (1.0 - d.z.abs()).max(0.0) * up.dot(f).max(0.0);
        if k > 0.02 { up = up.lerp(f, (k * 0.5).min(0.5)); up = (up - d * up.dot(d)).normalize_or(up); }
        o.push([d.cross(up).normalize_or(Vec3::X), d, up]);
    }
    if closed && n > 8 {
        // Come round to where it began without a twist.
        let (a, b) = (o[0], o[n - 1]);
        let t = b[2] - a[1] * b[2].dot(a[1]);
        let ang = t.dot(a[0]).atan2(t.dot(a[2]));
        for (i, f) in o.iter_mut().enumerate() { let q = Quat::from_axis_angle(f[1], -ang * i as f32 / n as f32); f[0] = q * f[0]; f[2] = q * f[2]; }
        let b = o[n - 1][2]; if b.dot(o[0][2]) < 0.5 { for (i, f) in o.iter_mut().enumerate() { let q = Quat::from_axis_angle(f[1], ang * 2.0 * i as f32 / n as f32); f[0] = q * f[0]; f[2] = q * f[2]; } }
    }
    o
}
/// Joins rings of points into a skin, with caps at open ends.
fn skin(rings: Vec<Vec<Vec3>>, closed: bool, smooth: bool) -> Mesh {
    let (mut m, k, n) = (Mesh::default(), rings[0].len(), rings.len());
    for r in &rings { for p in r { m.add(*p); } }
    let id = |i: usize, j: usize| ((i % n) * k + j % k) as u32;
    // Around and along in true lengths, so textures don't stretch.
    let mut along = vec![0.0f32];
    for i in 0..n { along.push(along[i] + rings[i][0].distance(rings[(i + 1) % n][0])); }
    let around: Vec<f32> = (0..=k).scan(0.0, |a, j| { let v = *a; *a += rings[n / 2][j % k].distance(rings[n / 2][(j + 1) % k]); Some(v) }).collect();
    for i in 0..if closed { n } else { n - 1 } { for j in 0..k {
        let mut f = Face::new(&[id(i, j), id(i, j + 1), id(i + 1, j + 1), id(i + 1, j)]);
        f.uv = [(j, i), (j + 1, i), (j + 1, i + 1), (j, i + 1)].map(|(a, b)| Vec2::new(around[a], along[b])).into_iter().collect();
        f.smooth = smooth;
        m.faces.push(f);
    } }
    if !closed { let a: Vec<u32> = (0..k as u32).rev().collect(); let b: Vec<u32> = (0..k as u32).map(|j| ((n - 1) * k) as u32 + j).collect(); let c = m.faces.len(); m.face(&a); m.face(&b); ops::uv_box(&mut m, Some(&[c, c + 1]), 1.0); }
    if m.volume() < 0.0 { m.faces.iter_mut().for_each(flip); }
    m
}
/// Runs a flat outline along a path. Outline x is to the right, y is up.
pub fn sweep(profile: &[Vec2], path: &[Vec3], closed: bool, twist: f32, taper: f32) -> Result<Mesh, String> {
    if path.len() < 2 { return Err("that path has no length".into()); }
    let f = frames(path, closed);
    let n = path.len();
    let area: f32 = (0..profile.len()).map(|i| profile[i].perp_dot(profile[(i + 1) % profile.len()])).sum();
    let o: Vec<Vec2> = if area < 0.0 { profile.iter().rev().copied().collect() } else { profile.to_vec() };
    Ok(skin((0..n).map(|i| { let t = i as f32 / (n - 1).max(1) as f32; let r = Vec2::from_angle((twist * t).to_radians()); let k = 1.0 + (taper - 1.0) * t; o.iter().map(|p| { let p = r.rotate(*p) * k.max(1e-3); path[i] + f[i][0] * p.x + f[i][2] * p.y }).collect() }).collect(), closed, o.len() > 12))
}
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Section { pub at: Vec3, /** Full width and height. */ pub size: Vec2, /** 0 is square, 1 is round. */ pub round: f32, /** Degrees turned about the way it runs. */ pub turn: f32 }
impl Default for Section { fn default() -> Self { Section { at: Vec3::ZERO, size: Vec2::ONE, round: 1.0, turn: 0.0 } } }
/// A smooth body through cross sections: hulls, car bodies, limbs, wings.
pub fn loft(s: &[Section], sides: usize, steps: usize, closed: bool, smooth: bool) -> Result<Mesh, String> {
    if s.len() < 2 { return Err("a loft needs at least 2 sections".into()); }
    if s.iter().any(|x| !x.at.is_finite() || x.at.abs().max_element() > 1e5 || !x.size.is_finite() || x.size.min_element() < 0.0 || x.size.max_element() > 1e5 || !x.round.is_finite() || !x.turn.is_finite()) { return Err("a section is out of range".into()); }
    if let Some(i) = s.windows(2).position(|w| w[0].at.distance(w[1].at) < 1e-5) { return Err(format!("sections {i} and {} are in the same place", i + 1)); }
    let k = s.len();
    let at = |i: isize| if closed { &s[i.rem_euclid(k as isize) as usize] } else { &s[i.clamp(0, k as isize - 1) as usize] };
    let (mut pos, mut sh) = (vec![], vec![]);
    for i in 0..if closed { k } else { k - 1 } as isize { for j in 0..steps {
        let t = j as f32 / steps as f32;
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        // Follows the sections without swinging past them.
        let f = |a: f32, b: f32, c: f32, d: f32| { let m = |x: f32, y: f32| if x * y <= 0.0 { 0.0 } else { 2.0 * x * y / (x + y) }; let (p, q, r) = (b - a, c - b, d - c); let (u, v) = (if p == 0.0 { q } else { m(p, q) }, if r == 0.0 { q } else { m(q, r) }); let (t2, t3) = (t * t, t * t * t); b * (2.0 * t3 - 3.0 * t2 + 1.0) + u * (t3 - 2.0 * t2 + t) + c * (3.0 * t2 - 2.0 * t3) + v * (t3 - t2) };
        pos.push(Vec3::new(f(a.at.x, b.at.x, c.at.x, d.at.x), f(a.at.y, b.at.y, c.at.y, d.at.y), f(a.at.z, b.at.z, c.at.z, d.at.z)));
        sh.push([f(a.size.x, b.size.x, c.size.x, d.size.x), f(a.size.y, b.size.y, c.size.y, d.size.y), f(a.round, b.round, c.round, d.round), f(a.turn, b.turn, c.turn, d.turn)]);
    } }
    if !closed { let e = &s[k - 1]; pos.push(e.at); sh.push([e.size.x, e.size.y, e.round, e.turn]); }
    let f = frames(&pos, closed);
    let rings = pos.iter().zip(&sh).zip(&f).map(|((p, s), f)| {
        // 2 is a circle, higher powers go toward a rectangle.
        let e = 2.0 / (2.0 + (1.0 - s[2].clamp(0.0, 1.0)).powi(2) * 14.0);
        let r = Vec2::from_angle(s[3].to_radians());
        (0..sides).map(|j| { let a = (j as f32 + 0.5) / sides as f32 * std::f32::consts::TAU; let (y, x) = a.sin_cos(); let q = r.rotate(Vec2::new(x.signum() * x.abs().powf(e) * s[0].max(1e-4) * 0.5, y.signum() * y.abs().powf(e) * s[1].max(1e-4) * 0.5)); *p + f[0] * q.x + f[2] * q.y }).collect()
    }).collect();
    Ok(skin(rings, closed, smooth))
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn blends_cuts_and_closes() {
        let ball = |x: f32| Blob { at: Vec3::X * x, size: Vec3::splat(2.0), ..Default::default() };
        let t = std::time::Instant::now();
        let one = sculpt(&[ball(0.0)], 0.0, 60, 0.0, 1.0, 0, &Coat::default()).unwrap().0;
        one.check();
        assert!(one.is_closed() && (one.volume() - 4.18879).abs() < 0.03, "{}", one.volume());
        assert!(one.pos.iter().all(|p| (p.length() - 1.0).abs() < 0.01));
        let two = sculpt(&[ball(-0.9), ball(0.9)], 0.6, 90, 0.0, 1.0, 0, &Coat::default()).unwrap().0;
        assert!(two.is_closed() && two.islands().1 == 1 && two.volume() > 7.5);
        let cut = sculpt(&[ball(0.0), Blob { form: Form::Cylinder, how: How::Cut, size: Vec3::new(0.8, 0.8, 4.0), ..Default::default() }], 0.0, 80, 0.0, 1.0, 0, &Coat::default()).unwrap().0;
        assert!(cut.is_closed() && cut.volume() < one.volume() - 0.8);
        let half = sculpt(&[ball(0.0), Blob { form: Form::Box, how: How::Keep, at: Vec3::Z * 2.0, size: Vec3::splat(4.0), ..Default::default() }], 0.0, 60, 0.0, 1.0, 0, &Coat::default()).unwrap().0;
        assert!((half.volume() - 2.09).abs() < 0.08, "{}", half.volume());
        let rock = sculpt(&[ball(0.0)], 0.0, 80, 0.2, 0.5, 3, &Coat::default()).unwrap().0;
        assert!(rock.edge_faces().values().all(|f| f.len() % 2 == 0), "no holes");
        let arms = sculpt(&[ball(0.0), Blob { form: Form::Limb, at: Vec3::X * 0.5, to: Some(Vec3::new(3.0, 0.0, 1.0)), radius: 0.3, end_radius: Some(0.1), mirror: true, ..Default::default() }], 0.3, 100, 0.0, 1.0, 0, &Coat::default()).unwrap().0;
        let (a, b) = arms.bounds();
        assert!(arms.islands().1 == 1 && (a.x + b.x).abs() < 0.02 && b.x > 3.0, "{a} {b}");
        println!("sculpted 6 in {:?}", t.elapsed());
        assert!(sculpt(&[Blob { how: How::Cut, ..Default::default() }], 0.0, 30, 0.0, 1.0, 0, &Coat::default()).is_err());
    }
    #[test]
    fn sweeps_and_lofts() {
        let sq = [Vec2::new(-0.1, -0.1), Vec2::new(0.1, -0.1), Vec2::new(0.1, 0.1), Vec2::new(-0.1, 0.1)];
        let ring: Vec<Vec3> = (0..8).map(|i| { let a = i as f32 / 8.0 * std::f32::consts::TAU; Vec3::new(a.cos() * 5.0, a.sin() * 5.0, 1.0 + (a * 2.0).sin()) }).collect();
        let p = curve(&ring, true, 120);
        let step: Vec<f32> = (0..120).map(|i| p[i].distance(p[(i + 1) % 120])).collect();
        assert!(step.iter().fold(0.0f32, |a, b| a.max(*b)) < step.iter().fold(9.0f32, |a, b| a.min(*b)) * 1.1);
        let m = sweep(&sq, &p, true, 0.0, 1.0).unwrap();
        m.check();
        assert!(m.is_closed() && (m.volume() / (step.iter().sum::<f32>() * 0.04) - 1.0).abs() < 0.03, "{}", m.volume());
        let f = frames(&p, true);
        for i in 0..120 { assert!(f[i][2].dot(f[(i + 1) % 120][2]) > 0.95 && f[i][2].z > 0.7, "{i} {:?}", f[i]); }
        // Through a vertical loop, up points at its middle and never flips.
        let l: Vec<Vec3> = (0..=60).map(|i| { let a = i as f32 / 60.0 * std::f32::consts::TAU; Vec3::new(i as f32 * 0.02, a.sin() * 3.0, 3.0 - a.cos() * 3.0) }).collect();
        let f = frames(&l, false);
        for w in f.windows(2) { assert!(w[0][2].dot(w[1][2]) > 0.9); }
        assert!(f[30][2].z < -0.9, "{:?}", f[30]);
        let b = loft(&[Section { size: Vec2::new(0.4, 0.4), ..Default::default() }, Section { at: Vec3::Y * 2.0, size: Vec2::new(1.6, 1.0), round: 0.3, ..Default::default() }, Section { at: Vec3::Y * 5.0, size: Vec2::new(0.2, 0.6), ..Default::default() }], 24, 10, false, true).unwrap();
        b.check();
        let (lo, hi) = b.bounds();
        assert!(b.is_closed() && b.volume() > 1.0 && (hi.x - lo.x - 1.6).abs() < 0.05, "{} {lo} {hi}", b.volume());
    }
}
