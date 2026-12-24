//! What an AI can do beyond single steps: scripts, ready motions, copies along paths and over surfaces, checking a model for mistakes, and looking at it from anywhere.
use crate::{anim::*, editor::Editor, forge, mesh::*, ops, scene::*};
use glam::{Mat4, Quat, Vec3};
use serde_json::{json, Map, Value};
use std::sync::Arc;

type R<T> = Result<T, String>;

// ---------------------------------------------------------------- Scripts

pub const MOST: usize = 5000;
fn plain(d: rhai::Dynamic, depth: usize) -> R<Value> {
    if depth > 12 { return Err("that is nested too deeply".into()); }
    if d.is_unit() { return Ok(Value::Null); }
    if let Ok(b) = d.as_bool() { return Ok(b.into()); }
    if let Ok(i) = d.as_int() { return Ok(i.into()); }
    if let Ok(f) = d.as_float() { if !f.is_finite() { return Err("a number came out as infinite or undefined".into()); } return Ok(if f.fract() == 0.0 && f.abs() < 1e9 { (f as i64).into() } else { f.into() }); }
    if d.is_string() { return Ok(d.into_string().unwrap().into()); }
    if d.is_char() { return Ok(d.as_char().unwrap().to_string().into()); }
    if d.is_array() { return Ok(Value::Array(d.into_array().unwrap().into_iter().map(|x| plain(x, depth + 1)).collect::<R<_>>()?)); }
    if let Some(m) = d.try_cast::<rhai::Map>() { return Ok(Value::Object(m.into_iter().map(|(k, v)| Ok((k.to_string(), plain(v, depth + 1)?))).collect::<R<Map<_, _>>>()?)); }
    Err("only numbers, text, lists and maps can be used in a step".into())
}
fn dynamic(v: &Value) -> rhai::Dynamic {
    match v {
        Value::Null => rhai::Dynamic::UNIT, Value::Bool(b) => (*b).into(), Value::String(s) => s.clone().into(),
        Value::Number(n) => n.as_i64().map(Into::into).unwrap_or_else(|| n.as_f64().unwrap_or(0.0).into()),
        Value::Array(l) => l.iter().map(dynamic).collect::<rhai::Array>().into(),
        Value::Object(m) => m.iter().map(|(k, v)| (k.as_str().into(), dynamic(v))).collect::<rhai::Map>().into(),
    }
}
/// Runs a script and returns the building steps it asked for, and what it printed. It has no files, no network and no clock; only `step` reaches the scene.
pub fn script(code: &str, scene: &Value) -> R<(Vec<Value>, String)> {
    use std::sync::Mutex;
    if code.len() > 200_000 { return Err("the script is too long".into()); }
    let (steps, said) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(String::new())));
    let mut e = rhai::Engine::new();
    e.set_max_operations(20_000_000).set_max_array_size(200_000).set_max_map_size(2000).set_max_string_size(100_000).set_max_call_levels(48).set_max_expr_depths(128, 64).disable_symbol("eval");
    let t = std::time::Instant::now();
    e.on_progress(move |n| (n % 4096 == 0 && t.elapsed().as_secs() >= 6).then(|| "it ran for too long".into()));
    let s = steps.clone();
    e.register_fn("step", move |m: rhai::Map| -> Result<(), Box<rhai::EvalAltResult>> {
        let mut l = s.lock().unwrap();
        if l.len() >= MOST { return Err(format!("a script can make {MOST} steps at most").into()); }
        l.push(plain(m.into(), 0)?);
        Ok(())
    });
    let p = said.clone();
    e.on_print(move |x| { let mut s = p.lock().unwrap(); if s.len() < 4000 { s.push_str(x); s.push('\n'); } });
    e.on_debug(|_, _, _| {});
    // Whole numbers and fractions mix freely, as an AI would expect.
    e.register_fn("rad", |x: f64| x.to_radians()).register_fn("rad", |x: i64| (x as f64).to_radians()).register_fn("deg", |x: f64| x.to_degrees()).register_fn("deg", |x: i64| (x as f64).to_degrees());
    for (n, f) in [("sin", f64::sin as fn(f64) -> f64), ("cos", f64::cos), ("tan", f64::tan), ("sqrt", f64::sqrt)] { e.register_fn(n, move |x: i64| f(x as f64)); }
    e.register_fn("lerp", |a: f64, b: f64, t: f64| a + (b - a) * t);
    // Chance that comes out the same every time.
    let seed = Arc::new(Mutex::new(0x9E37_79B9_7F4A_7C15u64));
    let k = seed.clone();
    let next = move || { let mut s = k.lock().unwrap(); *s ^= *s << 13; *s ^= *s >> 7; *s ^= *s << 17; (*s >> 11) as f64 / (1u64 << 53) as f64 };
    let n = next.clone();
    e.register_fn("rand", move || n());
    let n = next.clone();
    e.register_fn("rand", move |a: f64, b: f64| a + (b - a) * n());
    e.register_fn("rand", move |a: i64, b: i64| a as f64 + (b - a) as f64 * next());
    e.register_fn("seed", move |x: i64| *seed.lock().unwrap() = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut scope = rhai::Scope::new();
    scope.push_constant("scene", dynamic(scene));
    e.run_with_scope(&mut scope, code).map_err(|x| format!("The script stopped: {x}. Nothing was changed."))?;
    drop(e);
    let (a, b) = (std::mem::take(&mut *steps.lock().unwrap()), std::mem::take(&mut *said.lock().unwrap()));
    Ok((a, b))
}

// ---------------------------------------------------------------- Motion

pub const MOTIONS: [&str; 11] = ["Spin", "Bob", "Sway", "Swing", "Pulse", "Shake", "Bounce", "Wave", "PopIn", "DropIn", "FadeOut"];
pub struct Motion<'a> { pub kind: &'a str, pub axis: Vec3, pub amount: Option<f32>, pub times: u32, pub offset: f32, pub from: f32, pub to: f32 }
/// Keys for a ready motion, measured along the scene's axes for something resting at `r`.
pub fn motion(m: &Motion, r: Quat) -> R<Vec<Key>> {
    let name = MOTIONS.iter().find(|k| k.eq_ignore_ascii_case(m.kind)).ok_or_else(|| format!("there is no motion called \"{}\". There are: {}", m.kind, MOTIONS.join(", ")))?;
    let (a, b) = ((m.from * FPS).round(), (m.to * FPS).round());
    if b - a < 2.0 { return Err("that motion has no time to happen in".into()); }
    let n = m.times.clamp(1, 200) as f32;
    let ax = m.axis.normalize_or(Vec3::Z);
    let put = |f: f32, p: Vec3, q: Quat, s: Vec3, ease: Ease, dir: Dir| Key { f: f.round() as u32, pos: r.inverse() * p, rot: (r.inverse() * q * r).normalize(), scale: s.max(Vec3::splat(1e-3)), ease, dir };
    let turn = |d: f32| Quat::from_axis_angle(ax, d.to_radians());
    let amt = |d: f32| m.amount.unwrap_or(d);
    let wide = |s: f32| { let k = ax.abs(); Vec3::ONE + (Vec3::ONE - k) * (1.0 / s.max(0.05).sqrt() - 1.0) + k * (s - 1.0) };
    let l: Vec<Key> = match *name {
        "Spin" => { let q = (n * 4.0) as u32; let sign = if amt(1.0) < 0.0 { -1.0 } else { 1.0 }; (0..=q).map(|i| put(a + (b - a) * i as f32 / q as f32, Vec3::ZERO, turn((i as f32 + m.offset * 4.0) * 90.0 * sign), Vec3::ONE, Ease::Linear, Dir::InOut)).collect() }
        "Bounce" => { let q = n as u32; let h = amt(1.0); (0..q).flat_map(|i| { let t = |k: f32| a + (b - a) * (i as f32 + k) / n; let p = |k: f32, z: f32, s: f32, d: Dir| put(t(k), ax * z, Quat::IDENTITY, wide(s), Ease::Quad, d); [p(0.0, 0.0, 0.78, Dir::Out), p(0.08, 0.0, 1.12, Dir::Out), p(0.5, h, 1.0, Dir::In), p(0.94, 0.0, 1.1, Dir::Out)] }).chain([put(b, Vec3::ZERO, Quat::IDENTITY, wide(0.78), Ease::Quad, Dir::Out)]).collect() }
        "PopIn" => vec![put(0.0, Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO, Ease::Hold, Dir::InOut), put(a.max(1.0), Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO, Ease::Back, Dir::Out), put(b.max(a + 2.0), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, Ease::Sine, Dir::InOut)],
        "DropIn" => { let h = amt(8.0); let t = a + (b - a) * 0.62; vec![put(0.0, ax * h, Quat::IDENTITY, Vec3::ZERO, Ease::Hold, Dir::InOut), put(a.max(1.0), ax * h, Quat::IDENTITY, Vec3::ONE, Ease::Quad, Dir::In), put(t, Vec3::ZERO, Quat::IDENTITY, wide(1.1), Ease::Quad, Dir::Out), put(t + (b - t) * 0.25, Vec3::ZERO, Quat::IDENTITY, wide(0.75), Ease::Elastic, Dir::Out), put(b, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, Ease::Sine, Dir::InOut)] }
        "FadeOut" => vec![put(a, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, Ease::Back, Dir::In), put(b, Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO, Ease::Hold, Dir::InOut)],
        _ => {
            let q = (n * 12.0).min(900.0).min(b - a) as u32;
            (0..=q).map(|i| {
                let t = i as f32 / q as f32;
                let w = (t * n + m.offset) * std::f32::consts::TAU;
                let h = |k: u32| ops::hash(if i == q { 0 } else { i }, k);
                let (p, r, s) = match *name {
                    "Bob" => (ax * w.sin() * amt(0.3), Quat::IDENTITY, Vec3::ONE),
                    "Sway" => (ax * w.sin() * amt(0.3), Quat::from_axis_angle(ax.cross(Vec3::Z).normalize_or(Vec3::X), (w - 0.7).sin() * -0.06), Vec3::ONE),
                    // Gravity: quick through the middle, slow at the ends.
                    "Swing" => (Vec3::ZERO, turn(w.sin() * amt(30.0)), Vec3::ONE),
                    "Wave" => (Vec3::ZERO, turn((w.sin() + (w * 2.0 + 0.6).sin() * 0.22) * amt(15.0)), Vec3::ONE),
                    "Pulse" => (Vec3::ZERO, Quat::IDENTITY, Vec3::splat(1.0 + (w.sin() * 0.5 + 0.5).powi(2) * amt(0.15))),
                    _ => (Vec3::new(h(1), h(2), h(3)) * amt(0.05), Quat::from_euler(glam::EulerRot::ZYX, h(4) * amt(0.05) * 0.6, h(5) * amt(0.05) * 0.6, h(6) * amt(0.05) * 0.6), Vec3::ONE),
                };
                put(a + (b - a) * t, p, r, s, Ease::Linear, Dir::InOut)
            }).collect()
        }
    };
    let mut l = l; l.dedup_by_key(|k| k.f);
    Ok(l)
}
/// Keys that carry something along a path, nose first. Its own front, -Y, points the way it goes.
pub fn follow(path: &[Vec3], closed: bool, o: &Object, from: f32, to: f32, face: bool, weight: bool) -> Vec<Key> {
    let f = forge::frames(path, closed);
    let n = path.len();
    let rest = Pose::rest(o);
    let m = o.mesh.bounds();
    // The point carried: its joint if it has one, else the middle of its underside.
    let own = if o.joint != Vec3::ZERO { o.joint } else { Vec3::new((m.0.x + m.1.x) * 0.5, (m.0.y + m.1.y) * 0.5, m.0.z) };
    let j = o.joint * rest.scale;
    // Falling speeds it up and climbing slows it down, as on a coaster.
    let top = path.iter().map(|p| p.z).fold(f32::MIN, f32::max);
    let mut at = vec![0.0f32];
    let k = if closed { n + 1 } else { n };
    for i in 1..k { let (a, b) = (path[i - 1], path[i % n]); let v = if weight { (2.0 * 9.8 * (top - (a.z + b.z) * 0.5) + 6.0).sqrt() } else { 1.0 }; at.push(at[i - 1] + a.distance(b) / v); }
    let all = at[k - 1].max(1e-6);
    let mut l: Vec<Key> = (0..k).map(|i| {
        let g = f[i % n];
        let q = if face { Quat::from_mat3(&glam::Mat3::from_cols(-g[0], -g[1], g[2])).normalize() } else { rest.rot };
        let pos = path[i % n] - q * (own * rest.scale);
        // Solve for the key that puts it there.
        let rot = (rest.rot.inverse() * q).normalize();
        Key { f: ((from + (to - from) * at[i] / all) * FPS).round() as u32, pos: rest.rot.inverse() * (pos - rest.pos) - j + rot * j, rot, scale: Vec3::ONE, ease: Ease::Linear, dir: Dir::InOut }
    }).collect();
    l.dedup_by_key(|k| k.f);
    l
}

// ---------------------------------------------------------------- Copies

/// One mesh made of many copies of `o`, each placed by a matrix that acts on the world.
pub fn copies(s: &Scene, o: &Object, at: &[Mat4]) -> R<(Mesh, Vec<Material>)> {
    let mut m = s.eval(o);
    if m.tri_count() * at.len() > 1_500_000 { return Err("that would make too many triangles. Use fewer copies or a simpler object".into()); }
    // Its own place is dropped, so it stands on its underside.
    m.transform(Mat4::from_scale_rotation_translation(o.scale, o.quat(), Vec3::ZERO));
    let (a, b) = m.bounds();
    m.transform(Mat4::from_translation(-Vec3::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5, a.z)));
    let mut out = Mesh::default();
    for x in at { let mut k = m.clone(); k.transform(*x); out.append(&k, 0); }
    Ok((out, o.mats.clone()))
}
pub fn along(path: &[Vec3], closed: bool, upright: bool) -> Vec<Mat4> {
    forge::frames(path, closed).iter().zip(path).map(|(g, p)| {
        let (r, u, d) = if upright { let d = Vec3::new(g[1].x, g[1].y, 0.0).normalize_or(Vec3::Y); (d.cross(Vec3::Z), Vec3::Z, d) } else { (g[0], g[2], g[1]) };
        Mat4::from_cols(r.extend(0.0), d.extend(0.0), u.extend(0.0), p.extend(1.0))
    }).collect()
}
/// Random places on a surface, no two closer than `gap`.
pub fn scatter(on: &Mesh, count: usize, seed: u32, size: [f32; 2], stand: bool, gap: f32, steep: f32) -> Vec<Mat4> {
    let t = on.triangulated();
    let mut sum = vec![];
    let mut all = 0.0f64;
    let tri = |i: usize| { let f = &t.faces[i].v; [0, 1, 2].map(|k| t.pos[f[k] as usize]) };
    for i in 0..t.faces.len() { let [a, b, c] = tri(i); let n = (b - a).cross(c - a); let ok = n.normalize_or_zero().z >= steep.to_radians().cos() || steep >= 180.0; all += if ok { n.length() as f64 } else { 0.0 }; sum.push(all); }
    if all <= 0.0 { return vec![]; }
    let mut o: Vec<(Vec3, Mat4)> = vec![];
    let mut k = 0;
    let mut r = || { k += 1; ops::hash(k, seed.wrapping_add(77)) * 0.5 + 0.5 };
    for _ in 0..count * 12 {
        if o.len() >= count { break; }
        let pick = r() as f64 * all;
        let i = sum.partition_point(|x| *x < pick).min(sum.len() - 1);
        let [a, b, c] = tri(i);
        let (mut u, mut v) = (r(), r());
        if u + v > 1.0 { (u, v) = (1.0 - u, 1.0 - v); }
        let p = a + (b - a) * u + (c - a) * v;
        let (spin, s) = (r() * std::f32::consts::TAU, size[0] + (size[1] - size[0]) * r());
        if gap > 0.0 && o.iter().any(|q| q.0.distance(p) < gap) { continue; }
        let n = (b - a).cross(c - a).normalize_or(Vec3::Z);
        let q = if stand { Quat::IDENTITY } else { Quat::from_rotation_arc(Vec3::Z, n) } * Quat::from_rotation_z(spin);
        o.push((p, Mat4::from_scale_rotation_translation(Vec3::splat(s), q, p)));
    }
    o.into_iter().map(|x| x.1).collect()
}

// ---------------------------------------------------------------- Checking

struct Piece { of: usize, tri: Vec<[Vec3; 3]>, lo: Vec3, hi: Vec3, closed: bool }
fn point_tri(p: Vec3, [a, b, c]: [Vec3; 3]) -> f32 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 { return p.distance(a); }
    let bp = p - b; let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 { return p.distance(b); }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { return p.distance(a + ab * (d1 / (d1 - d3))); }
    let cp = p - c; let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 { return p.distance(c); }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { return p.distance(a + ac * (d2 / (d2 - d6))); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 { return p.distance(b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)))); }
    let k = 1.0 / (va + vb + vc);
    p.distance(a + ab * (vb * k) + ac * (vc * k))
}
fn crosses(e: [Vec3; 2], t: [Vec3; 3]) -> bool { let d = e[1] - e[0]; let l = d.length(); l > 1e-9 && ray_tri(e[0], d / l, t[0], t[1], t[2]).is_some_and(|x| x <= l) }
fn apart(a: &Piece, b: &Piece) -> f32 { (a.lo - b.hi).max(b.lo - a.hi).max(Vec3::ZERO).length() }
/// The distance between two pieces, or 0 as soon as they are within `near`.
fn gap(a: &Piece, b: &Piece, near: f32) -> f32 {
    let pick = |x: &Piece, y: &Piece, reach: f32| -> Vec<[Vec3; 3]> { let l: Vec<_> = x.tri.iter().filter(|t| { let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2])); (lo - y.hi).max(y.lo - hi).max(Vec3::ZERO).length() <= reach }).copied().collect(); let k = l.len().div_ceil(500).max(1); l.into_iter().step_by(k).collect() };
    let reach = apart(a, b) + near + (a.hi - a.lo).max_element().min((b.hi - b.lo).max_element()) * 0.5;
    let (p, q) = (pick(a, b, reach), pick(b, a, reach));
    let mut best = f32::MAX;
    for s in &p { for t in &q {
        for i in 0..3 {
            if crosses([s[i], s[(i + 1) % 3]], *t) || crosses([t[i], t[(i + 1) % 3]], *s) { return 0.0; }
            best = best.min(point_tri(s[i], *t)).min(point_tri(t[i], *s));
            // Long thin parts that pass close by without a corner near.
            let m = (s[i] + s[(i + 1) % 3]) * 0.5; best = best.min(point_tri(m, *t));
        }
        if best <= near { return 0.0; }
    } }
    // One wholly inside the other.
    let inside = |x: &Piece, y: &Piece| y.closed && x.lo.cmpge(y.lo).all() && x.hi.cmple(y.hi).all() && { let d = Vec3::new(0.137, 0.271, 0.953).normalize(); y.tri.iter().filter(|t| ray_tri(x.tri[0][0], d, t[0], t[1], t[2]).is_some()).count() % 2 == 1 };
    if inside(a, b) || inside(b, a) { return 0.0; }
    best
}
/// Finds parts that float, holes, and skins turned inside out.
pub fn check(ed: &Editor, secs: f32) -> Value {
    let s = ed.scene.resting();
    let list: Vec<&Object> = s.objects.iter().filter(|o| o.visible && !o.soft()).collect();
    let r = |v: Vec3| v.to_array().map(|x| (x as f64 * 100.0).round() / 100.0);
    let mut wrong = vec![];
    let mut pieces: Vec<Piece> = vec![];
    let mut tris = 0;
    for (i, o) in list.iter().enumerate() {
        let mut m = s.eval(o);
        if m.faces.is_empty() { continue; }
        m.transform(o.mat());
        tris += m.tri_count();
        let ef = m.edge_faces();
        let open = ef.values().filter(|f| f.len() == 1).count();
        // Flat things such as leaves and signs are open on purpose.
        let (lo, hi) = m.bounds();
        if open > 0 && open * 4 < ef.len() && (hi - lo).min_element() > (hi - lo).max_element() * 0.02 { wrong.push(json!({ "object": o.name, "problem": format!("has holes: {open} open edges. Close them, or use Solidify if it is meant to be a thin shell") })); }
        if open == 0 && m.volume() < -1e-6 && o.scale.min_element() > 0.0 { wrong.push(json!({ "object": o.name, "problem": "is inside out. List face corners counter-clockwise as seen from outside" })); }
        let (isle, n) = m.islands();
        let many = n > 400;
        let mut l: Vec<Piece> = (0..if many { 1 } else { n }).map(|_| Piece { of: i, tri: vec![], lo: Vec3::MAX, hi: Vec3::MIN, closed: open == 0 }).collect();
        let of: Vec<usize> = m.faces.iter().map(|f| if many { 0 } else { isle[f.v[0] as usize] as usize }).collect();
        for (f, k) in m.faces.iter().zip(of) { let Some(p) = l.get_mut(k) else { continue }; for t in m.triangulate_face(f) { let t = t.map(|c| m.pos[f.v[c] as usize]); for v in t { p.lo = p.lo.min(v); p.hi = p.hi.max(v); } p.tri.push(t); } }
        pieces.extend(l.into_iter().filter(|p| !p.tri.is_empty()));
    }
    if pieces.is_empty() { return json!({ "summary": "There is nothing to check yet." }); }
    let size = pieces.iter().fold((Vec3::MAX, Vec3::MIN), |a, p| (a.0.min(p.lo), a.1.max(p.hi)));
    let near = ((size.1 - size.0).length() * 0.0015).clamp(0.002, 0.05);
    let n = pieces.len();
    let mut u = Uf::new(n + 1);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| pieces[*a].lo.x.total_cmp(&pieces[*b].lo.x));
    let t0 = std::time::Instant::now();
    let mut partly = false;
    for (k, &a) in order.iter().enumerate() {
        if pieces[a].lo.z <= near { u.union(a as u32, n as u32); }
        for &b in &order[k + 1..] {
            if pieces[b].lo.x > pieces[a].hi.x + near { break; }
            if u.find(a as u32) == u.find(b as u32) || apart(&pieces[a], &pieces[b]) > near { continue; }
            if t0.elapsed().as_secs_f32() > secs { partly = true; break; }
            if gap(&pieces[a], &pieces[b], near) <= near { u.union(a as u32, b as u32); }
        }
    }
    let ground = u.find(n as u32);
    let mut groups: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
    for i in 0..n { groups.entry(u.find(i as u32)).or_default().push(i); }
    let held = groups.contains_key(&ground);
    let base = if held { ground } else { *groups.iter().max_by_key(|g| g.1.len()).unwrap().0 };
    let mut float = vec![];
    let mut count = 0;
    for (g, l) in &groups {
        if *g == base { continue; }
        count += 1;
        if float.len() >= 40 { continue; }
        let (lo, hi) = l.iter().fold((Vec3::MAX, Vec3::MIN), |a, i| (a.0.min(pieces[*i].lo), a.1.max(pieces[*i].hi)));
        let mut c: Vec<(f32, usize, usize)> = l.iter().take(12).flat_map(|i| groups[&base].iter().map(|j| (apart(&pieces[*i], &pieces[*j]), *i, *j))).collect();
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        let best = c.iter().take(4).map(|x| (gap(&pieces[x.1], &pieces[x.2], near), x.2)).min_by(|a, b| a.0.total_cmp(&b.0));
        let mut names: Vec<&str> = l.iter().map(|i| list[pieces[*i].of].name.as_str()).collect(); names.dedup(); names.truncate(6);
        let mut v = json!({ "objects": names, "center": r((lo + hi) * 0.5), "size": r(hi - lo) });
        if l.len() == 1 && pieces.iter().filter(|p| p.of == pieces[l[0]].of).count() > 1 { v["note"] = "one loose piece of this object".into(); }
        if let Some((d, j)) = best { v["gap"] = ((d as f64 * 1000.0).round() / 1000.0).into(); v["nearest"] = list[pieces[j].of].name.clone().into(); }
        float.push(v);
    }
    let clean = count == 0 && wrong.is_empty();
    json!({
        "summary": if clean { format!("Clean: all {n} pieces are connected, with no holes.") } else { format!("{count} floating group{} and {} mesh problem{}. Fix them and check again.", if count == 1 { "" } else { "s" }, wrong.len(), if wrong.len() == 1 { "" } else { "s" }) },
        "floating": float, "problems": wrong, "triangles": tris, "objects": list.len(), "size": r(size.1 - size.0),
        "note": if partly { "The scene is very big, so not every pair of parts was compared." } else if !held { "Nothing reaches the floor at z = 0, so parts were compared with the biggest group." } else { "Things meant to fly, such as birds or planets, are fine to leave floating." },
    })
}

// ---------------------------------------------------------------- Looking

pub const VIEWS: [(&str, f32, f32); 8] = [("front", -std::f32::consts::FRAC_PI_2, 0.12), ("right", 0.0, 0.12), ("back", std::f32::consts::FRAC_PI_2, 0.12), ("left", std::f32::consts::PI, 0.12), ("corner", -0.9, 0.5), ("back corner", 2.2, 0.5), ("top", -std::f32::consts::FRAC_PI_2, 1.5607), ("low", -1.1, 0.02)];
/// Something else to draw with, so the user's own view and playhead stay put.
pub fn double(ed: &Editor, time: Option<f32>) -> Editor {
    let mut e = Editor::new(ed.scene.resting());
    (e.cam, e.shading, e.sel, e.fx_t) = (ed.cam, ed.shading, vec![], time.map_or(ed.fx_t, |t| t as f64));
    if let Some(t) = time.filter(|_| e.scene.animated()) { e.enter_anim(); let n = e.scene.clip.length as f32; let f = t * FPS; e.seek(if f > n { f % n } else { f }); }
    e
}
/// Put the camera at `from`, looking at `at`.
pub fn aim(e: &mut Editor, from: Vec3, at: Vec3) {
    let d = from - at;
    e.cam.view(d.y.atan2(d.x), (d.z / d.length().max(1e-4)).clamp(-1.0, 1.0).asin());
    settle(e);
    e.cam.target = at; e.cam.dist = d.length().max(0.05);
}
pub fn settle(e: &mut Editor) { for _ in 0..400 { if !e.cam.tick(0.05) { break; } } }
pub fn frame(e: &mut Editor, only: Option<u64>) { if let Some((a, b)) = e.scene.bounds(&|o| o.visible && only.is_none_or(|i| i == o.id)) { e.cam.frame(a, b); } settle(e); }
/// Numbers, as rows of 5 dots.
const DIGITS: [(char, [u8; 7]); 12] = [('0', [14, 17, 19, 21, 25, 17, 14]), ('1', [4, 12, 4, 4, 4, 4, 14]), ('2', [14, 17, 1, 2, 4, 8, 31]), ('3', [31, 2, 4, 2, 1, 17, 14]), ('4', [2, 6, 10, 18, 31, 2, 2]), ('5', [31, 16, 30, 1, 1, 17, 14]), ('6', [6, 8, 16, 30, 17, 17, 14]), ('7', [31, 1, 2, 4, 8, 8, 8]), ('8', [14, 17, 17, 14, 17, 17, 14]), ('9', [14, 17, 17, 15, 1, 2, 12]), ('.', [0, 0, 0, 0, 0, 12, 12]), ('-', [0, 0, 0, 31, 0, 0, 0])];
fn digits(o: &mut egui::ColorImage, x: i32, y: i32, s: &str, c: egui::Color32) {
    let k = 2;
    let [w, h] = o.size;
    for (i, ch) in s.chars().enumerate() { if let Some(d) = DIGITS.iter().find(|d| d.0 == ch) { for (r, row) in d.1.iter().enumerate() { for b in 0..5 { if row >> (4 - b) & 1 == 1 { for q in 0..k * k { let (px, py) = (x + i as i32 * 6 * k + b * k + q % k, y + r as i32 * k + q / k); if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h { o.pixels[py as usize * w + px as usize] = c; } } } } } } }
}
/// Straight-on views from the side, front, top and back at one scale, over a grid with measurements.
pub fn blueprint(ed: &Editor, only: Option<u64>) -> Result<(String, egui::ColorImage), String> {
    let mut e = double(ed, None);
    e.scene.objects.iter_mut().for_each(|o| if only.is_some_and(|i| i != o.id) { o.visible = false; });
    e.scene.sky.base = false;
    e.scene.objects.iter_mut().for_each(|o| if o.fx.is_some() { o.visible = false; });
    let (lo, hi) = e.scene.bounds(&|o| o.visible && !o.soft()).ok_or("there is nothing to measure yet")?;
    let d = hi - lo;
    let (w, h) = (750usize, 500usize);
    // One scale for all, so parts can be compared between views.
    let px = ((w as f32 - 110.0) / d.x.max(d.y)).min((h as f32 - 90.0) / d.z.max(d.x.min(d.y)).max(0.01)).min(1e5);
    let raw = 60.0 / px; let ten = 10f32.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|k| *k >= raw).unwrap();
    let dp = if step >= 1.0 { 0 } else { (-step.log10()).ceil() as usize };
    use std::f32::consts::{FRAC_PI_2 as Q, PI};
    let mut l = vec![];
    for (yaw, pitch) in [(0.0, 0.0), (-Q, 0.0), (0.0, 1.5607), (PI, 0.0)] {
        e.cam.ortho = true; e.cam.view(yaw, pitch); settle(&mut e);
        e.cam.ortho = true; e.cam.target = (lo + hi) * 0.5; e.cam.dist = h as f32 / px / 2.0 / (e.cam.fov * 0.5).tan();
        let (r, u) = (e.cam.right(), if pitch > 1.0 { -Vec3::X } else { Vec3::Z });
        let u = if pitch > 1.0 { let v = e.cam.up(); if v.x.abs() > 0.5 { Vec3::X * v.x.signum() } else { Vec3::Y * v.y.signum() } } else { u };
        let mut f = e.frame(); f.grid = false; f.outline = false;
        let mut p = crate::soft::picture(&f, w, h);
        let axis = |v: Vec3| if v.x.abs() > 0.5 { (0, v.x.signum()) } else if v.y.abs() > 0.5 { (1, v.y.signum()) } else { (2, v.z.signum()) };
        let ((ax, sx), (ay, sy)) = (axis(r), axis(u));
        let mid = (lo + hi) * 0.5;
        let line = egui::Color32::from_rgb(70, 170, 255);
        let mix = |c: &mut egui::Color32, k: f32| *c = egui::Color32::from_rgb(((c.r() as f32) * (1.0 - k) + line.r() as f32 * k) as u8, ((c.g() as f32) * (1.0 - k) + line.g() as f32 * k) as u8, ((c.b() as f32) * (1.0 - k) + line.b() as f32 * k) as u8);
        for i in -60i32..=60 {
            let at = i as f32 * step;
            let x = w as f32 / 2.0 + (at - mid[ax]) * sx * px;
            if x > 40.0 && x < w as f32 - 4.0 { for y in 0..h - 20 { mix(&mut p.pixels[y * w + x as usize], if i == 0 { 0.7 } else { 0.28 }); } let s = format!("{at:.dp$}"); digits(&mut p, x as i32 - s.len() as i32 * 6, h as i32 - 17, &s, egui::Color32::WHITE); }
            let y = h as f32 / 2.0 - (at - mid[ay]) * sy * px;
            if y > 4.0 && y < h as f32 - 22.0 { for x in 44..w { mix(&mut p.pixels[y as usize * w + x], if i == 0 { 0.7 } else { 0.28 }); } digits(&mut p, 2, y as i32 - 7, &format!("{at:.dp$}"), egui::Color32::WHITE); }
        }
        l.push(p);
    }
    let m: Vec<String> = e.scene.objects.iter().filter(|o| o.visible && !o.soft()).filter_map(|o| { let (a, b) = e.scene.bounds(&|x| x.id == o.id)?; let c = (a + b) * 0.5; let s = b - a; Some((s.length(), format!("{}: size {:.2} x {:.2} x {:.2}, middle {:.2}, {:.2}, {:.2}", o.name, s.x, s.y, s.z, c.x, c.y, c.z))) }).collect::<Vec<_>>().into_iter().map(|x| x.1).take(60).collect();
    Ok((format!("Blueprint without perspective, all at one scale. Top left: right side, with Y across and Z up. Top right: front, X across and Z up. Bottom left: from above. Bottom right: left side. A grid line every {step:.dp$}, bright lines are zero.\nWhole: {:.2} wide (X), {:.2} deep (Y), {:.2} high (Z). Sizes are X x Y x Z.\n{}", d.x, d.y, d.z, m.join("\n")), sheet(&l, 2)))
}
/// The highest point along the length, near the middle of the width, and what stands on wheels.
fn outline(ed: &Editor) -> Option<(Vec3, Vec3, Vec<f32>, Vec<(f32, f32, f32)>)> {
    let l: Vec<_> = ed.scene.objects.iter().filter(|o| o.visible && !o.soft()).filter_map(|o| Some((o, ed.scene.bounds(&|x| x.id == o.id)?))).collect();
    let (lo, hi) = l.iter().map(|x| x.1).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
    let d = hi - lo;
    // Round things on the floor that are thinner than high are wheels.
    let mut wheels: Vec<(f32, f32, f32)> = vec![];
    for (_, (a, b)) in &l {
        let s = *b - *a;
        if s.z > d.z * 0.15 && s.z < d.z * 0.75 && (s.y / s.z - 1.0).abs() < 0.08 && s.x < s.z * 0.8 && a.z < lo.z + d.z * 0.04 {
            let c = (*a + *b) * 0.5;
            match wheels.iter_mut().find(|w| (w.0 - c.y).abs() < s.z * 0.3 && (w.1 - c.x).abs() < s.z * 0.5) { Some(w) => if s.z < w.2 { *w = (c.y, c.x, s.z) }, None => wheels.push((c.y, c.x, s.z)) }
        }
    }
    let n = 400;
    let mut top = vec![lo.z; n];
    let bin = d.y.max(1e-6) / n as f32;
    let mid = (lo.x + hi.x) * 0.5;
    for (o, (a, b)) in &l {
        if (*b - *a).max_element() < d.y * 0.04 || a.x > mid + d.x * 0.2 || b.x < mid - d.x * 0.2 { continue; }
        let (m, e) = (o.mat(), ed.scene.eval(o));
        for f in &e.faces { for t in e.triangulate_face(f) {
            let p = t.map(|i| m.transform_point3(e.pos[f.v[i] as usize]));
            if p.iter().all(|p| p.x - mid > d.x * 0.2) || p.iter().all(|p| mid - p.x > d.x * 0.2) { continue; }
            for k in 0..3 {
                let (q, r) = (p[k], p[(k + 1) % 3]);
                let (q, r) = if q.y < r.y { (q, r) } else { (r, q) };
                for i in ((q.y - lo.y) / bin) as usize..=(((r.y - lo.y) / bin) as usize).min(n - 1) {
                    let y = (lo.y + (i as f32 + 0.5) * bin).clamp(q.y, r.y);
                    top[i] = top[i].max(q.z + (r.z - q.z) * if r.y - q.y > 1e-6 { (y - q.y) / (r.y - q.y) } else { 1.0 });
                }
            }
        } }
    }
    Some((lo, hi, top, wheels))
}
/// Measures the scene the way the table does and says what differs from the real thing.
pub fn compare(ed: &Editor, thing: &str) -> Result<String, String> {
    let want = crate::proportions::get(thing)?;
    let name = want["thing"].as_str().unwrap_or(thing).to_string();
    let (lo, hi, top, mut w) = outline(ed).ok_or("there is nothing to measure yet")?;
    let (d, n) = (hi - lo, top.len());
    let mut l: Vec<(&str, f32)> = vec![("length", d.y), ("height", d.z)];
    let real = |k: &str| want["size"][k].as_f64().map(|v| v as f32);
    if real("wheelbase").is_none() { l.push(("width", d.x)); }
    w.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let (Some(a), Some(b), Some(_)) = (w.first(), w.last(), real("wheelbase")) {
        if b.0 - a.0 > a.2 {
            l.extend([("wheelbase", b.0 - a.0), ("tire_diameter", b.2), ("front_overhang", a.0 - lo.y), ("rear_overhang", hi.y - b.0)]);
            if let Some(o) = w.iter().find(|x| (x.0 - a.0).abs() < 0.1 && (x.1 - a.1).abs() > a.2) { l.push(("track_width", (o.1 - a.1).abs())); }
        }
        // The windshield: from the roof forward and down until it gets flat.
        let roof = top[n / 4..n * 3 / 4].iter().copied().fold(f32::MIN, f32::max);
        let bin = d.y / n as f32;
        if let Some(t) = top.iter().position(|z| *z > lo.z + (roof - lo.z) * 0.945) {
            let s = (n / 80).max(1);
            let mut i = t;
            while i > s && (top[i] - top[i - s]) / (s as f32 * bin) > 0.22 { i -= 1; }
            if t - i > s * 2 { l.extend([("windshield_base_from_front", (i as f32 - s as f32 * 0.5).max(0.0) * bin), ("windshield_top_from_front", t as f32 * bin), ("hood_rear_edge_z", top[i.saturating_sub(s)] - lo.z)]); }
        }
    }
    let long = real("length").unwrap_or(1.0).max(real("height").unwrap_or(0.0));
    // A model of another size is fine as long as its parts fit each other.
    let k = if real("wheelbase").is_some() { d.y / real("length").unwrap_or(d.y) } else { d.z / real("height").unwrap_or(d.z) };
    let k = if (k - 1.0).abs() < 0.12 { 1.0 } else { k };
    let mut bad: Vec<(f32, String)> = l.iter().filter_map(|(n, v)| {
        let r = real(n)? * k;
        let off = v - r;
        if off.abs() < (r * 0.05).max(long * k * 0.012) { return None; }
        let how = match (*n, off > 0.0) {
            ("windshield_base_from_front", true) => " The hood is too long: move the windshield, cabin and front doors forward.", ("windshield_base_from_front", false) => " The hood is too short: move the windshield and cabin back.",
            ("front_overhang", true) => " Too much sticks out ahead of the front wheels.", ("rear_overhang", true) => " Too much sticks out behind the rear wheels.", ("wheelbase", true) => " The wheels are too far apart.", ("wheelbase", false) => " The wheels are too close together.",
            ("tire_diameter", true) => " The wheels are too big.", ("tire_diameter", false) => " The wheels are too small.", ("windshield_top_from_front", true) => " The roof begins too far back.", ("windshield_top_from_front", false) => " The roof begins too far forward.", _ => "",
        };
        Some((off.abs() / r, format!("{n} is {v:.2}, real is {r:.2}, so {:.2} too {}.{how}", off.abs(), if off > 0.0 { "much" } else { "little" })))
    }).collect();
    bad.sort_by(|a, b| b.0.total_cmp(&a.0));
    let all = l.iter().map(|(n, v)| format!("{n} {v:.2}")).collect::<Vec<_>>().join(", ");
    Ok(if bad.is_empty() { format!("Compared with a real {name}: the proportions fit. Measured: {all}.") } else { format!("Compared with a real {name}, fix these first:\n- {}\nMeasured: {all}.", bad.into_iter().map(|b| b.1).collect::<Vec<_>>().join("\n- ")) })
}
/// Moves closer or further until everything just fits, seen from each of `yaws`.
pub fn fit(e: &mut Editor, only: Option<u64>, aspect: f32, yaws: &[f32]) {
    let mut p: Vec<Vec3> = vec![];
    let list: Vec<&Object> = e.scene.objects.iter().filter(|o| o.visible && !o.soft() && only.is_none_or(|i| i == o.id)).collect();
    for o in list { let m = e.scene.eval(o); let k = m.pos.len().div_ceil(300).max(1); let t = o.mat(); p.extend(m.pos.iter().step_by(k).map(|v| t.transform_point3(*v))); }
    if p.is_empty() { return; }
    let (y0, p0) = (e.cam.yaw, e.cam.pitch);
    let mut need = 0.0f32;
    let mut mid = e.cam.target;
    for pass in 0..3 {
        need = 0.0;
        let mut b = (glam::Vec2::MAX, glam::Vec2::MIN);
        for y in yaws {
            e.cam.yaw = *y;
            let (f, r, u, t) = (e.cam.forward(), e.cam.right(), e.cam.up(), (e.cam.fov * 0.5).tan() * 0.88);
            for v in &p { let d = *v - mid; let (x, h, z) = (d.dot(r), d.dot(u), d.dot(f)); need = need.max((x.abs() / aspect).max(h.abs()) / t - z); b.0 = b.0.min(glam::Vec2::new(x, h)); b.1 = b.1.max(glam::Vec2::new(x, h)); }
        }
        let c = (b.0 + b.1) * 0.5;
        if pass < 2 { if yaws.len() == 1 { mid += e.cam.right() * c.x + e.cam.up() * c.y; } else { mid.z += c.y; } }
    }
    (e.cam.yaw, e.cam.pitch, e.cam.target, e.cam.dist) = (y0, p0, mid, need.max(0.05));
}
pub fn sheet(l: &[egui::ColorImage], across: usize) -> egui::ColorImage {
    let [w, h] = l[0].size;
    let (nx, ny) = (across.min(l.len()), l.len().div_ceil(across));
    let (sw, sh) = (nx * (w + 4) - 4, ny * (h + 4) - 4);
    let mut o = egui::ColorImage::new([sw, sh], egui::Color32::BLACK);
    for (i, p) in l.iter().enumerate() { let (x, y) = (i % across * (w + 4), i / across * (h + 4)); for r in 0..h { o.pixels[(y + r) * sw + x..][..w].copy_from_slice(&p.pixels[r * w..][..w]); } }
    o
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn scripts_build_and_stay_in_their_box() {
        let (l, said) = script("for i in 0..3 { let a = rad(i * 90); step(#{ op: \"add\", shape: \"Cube\", name: `Box ${i}`, position: [cos(a) * 2, sin(a) * 2.0, 1] }); } print(scene.objects.len());", &json!({ "objects": [1, 2] })).unwrap();
        assert!(l.len() == 3 && l[0]["position"] == json!([2, 0, 1]) && l[2]["name"] == "Box 2" && said.trim() == "2", "{l:?} {said}");
        for bad in ["loop {}", "let a = []; loop { a.push(a); }", "import \"x\" as y;", "eval(\"1\")", "step(1)", "step(#{ a: 1.0 / 0.0 })", "fn f() { f() } f()", "let s = \"a\"; loop { s += s; }"] { let t = std::time::Instant::now(); assert!(script(bad, &json!({})).is_err(), "{bad}"); assert!(t.elapsed().as_secs() < 8, "{bad}"); }
    }
    fn cube(n: &str, at: Vec3, size: Vec3) -> Object { let mut o = Object::new(n, crate::prims::build(crate::prims::Prim::Cube, &crate::prims::Prim::Cube.defaults())); let (a, b) = o.mesh.bounds(); o.scale = size / (b - a); o.pos = at; o }
    #[test]
    fn finds_what_floats() {
        let mut s = Scene::default();
        s.objects = vec![cube("Floor", Vec3::Z * 0.5, Vec3::new(10., 10., 1.)), cube("Leg", Vec3::new(0., 0., 2.), Vec3::new(0.2, 0.2, 2.0)), cube("Top", Vec3::Z * 3.1, Vec3::new(3., 3., 0.2)), cube("Cup", Vec3::new(1., 1., 3.8), Vec3::splat(0.4)), cube("Inside", Vec3::Z * 0.5, Vec3::splat(0.2))];
        let mut e = Editor::new(s);
        let v = check(&e, 8.0);
        assert!(v["floating"].as_array().unwrap().len() == 1 && v["floating"][0]["objects"][0] == "Cup" && v["floating"][0]["nearest"] == "Top" && (v["floating"][0]["gap"].as_f64().unwrap() - 0.4).abs() < 0.01, "{v}");
        e.scene.objects[3].pos.z -= 0.4;
        assert!(check(&e, 8.0)["summary"].as_str().unwrap().starts_with("Clean"));
        // Many copies in one mesh are looked at one by one.
        let post = cube("Post", Vec3::ZERO, Vec3::new(0.1, 0.1, 1.0));
        let p: Vec<Vec3> = (0..20).map(|i| Vec3::new(i as f32 * 0.4 - 4.0, 0.0, if i == 2 { 2.0 } else { 1.0 })).collect();
        let (m, _) = copies(&e.scene, &post, &along(&p, false, true)).unwrap();
        e.scene.objects.push(Object::new("Fence", m));
        let v = check(&e, 8.0);
        assert!(v["floating"].as_array().unwrap().iter().filter(|f| f["objects"][0] == "Fence").count() == 1 && v["floating"][0]["note"].is_string(), "{v}");
    }
    #[test]
    fn motions_loop_and_paths_carry() {
        for k in MOTIONS {
            let l = motion(&Motion { kind: k, axis: Vec3::Z, amount: None, times: 2, offset: 0.1, from: 0.0, to: 2.0 }, Quat::from_rotation_x(0.5)).unwrap();
            assert!(l.windows(2).all(|w| w[0].f < w[1].f) && l.last().unwrap().f == 120, "{k}");
            if !["PopIn", "DropIn", "FadeOut"].contains(&k) { let (a, b) = (l[0], l[l.len() - 1]); assert!(a.pos.distance(b.pos) < 1e-3 && a.scale.distance(b.scale) < 1e-3 && a.rot.dot(b.rot).abs() > 0.9999, "{k} jumps"); }
        }
        let ring: Vec<Vec3> = (0..80).map(|i| { let a = i as f32 / 80.0 * std::f32::consts::TAU; Vec3::new(a.cos() * 5.0, a.sin() * 5.0, 3.0 + a.sin()) }).collect();
        let mut s = Scene::default();
        let mut c = cube("Car", Vec3::new(7., 1., 2.), Vec3::ONE); c.rot = Vec3::new(0.0, 0.0, 0.7);
        c.keys = follow(&ring, true, &c, 0.0, 4.0, true, true);
        let id = c.id;
        s.clip.length = 240; s.objects.push(c);
        let mut e = Editor::new(s);
        e.enter_anim();
        let mut was = None;
        for f in 0..240 {
            e.seek(f as f32);
            let o = e.scene.get(id).unwrap();
            let foot = o.mat().transform_point3(Vec3::new(0.0, 0.0, o.mesh.bounds().0.z));
            let d = ring.iter().map(|p| p.distance(foot)).fold(9.0, f32::min);
            assert!(d < 0.25, "{f}: {d}");
            if let Some(w) = was { let go: Vec3 = foot - w; if go.length() > 0.02 { let nose = o.quat() * -Vec3::Y; assert!(nose.dot(go.normalize()) > 0.95, "{f} {nose} {go}"); } }
            was = Some(foot);
        }
    }
}
