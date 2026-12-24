//! Python for AIs, written the way it is in Blender. `src/py` holds Blender's modules; this file runs them and does their heavy lifting with Real's own tools.
//! A script sees no files, no network and no other program, and works on a copy of the scene that is only taken over once it finished.
use crate::{csg, mesh::*, modifiers::*, ops::{self, Sel, SelMode}, scene::*};
use glam::{Vec2, Vec3};
use rustpython_vm as vm;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{cell::RefCell, collections::HashMap, sync::{mpsc, Arc, Mutex, OnceLock}, time::Duration};
use vm::{builtins::*, AsObject, PyObjectRef, PyResult, VirtualMachine};

type R<T> = Result<T, String>;
/// Seconds a script may take.
const LONGEST: u64 = 60;
const FILES: [(&str, &str); 7] = [("base", include_str!("py/base.py")), ("mathutils", include_str!("py/mathutils.py")), ("bmesh", include_str!("py/bmesh.py")), ("bpy", include_str!("py/bpy.py")), ("bpy_ops", include_str!("py/bpy_ops.py")), ("real", include_str!("py/real.py")), ("end", include_str!("py/end.py"))];

/// What a script left behind.
pub struct Made { pub objects: Vec<Object>, pub gone: Vec<u64>, pub steps: Vec<Value>, pub said: String, pub active: Option<u64>, pub length: Option<u32>, pub sky: Option<crate::light::Sky>, /** The scene it started from. */ pub from: Vec<Object>, /** What the script looked up the measurements of. */ pub thing: Option<String> }

#[derive(Default)]
struct Desk { thing: Option<String>, scene: Scene, said: String, out: Option<Value>, skins: Vec<Skin>, /** Meshes scripts only hold a number of, so big ones needn't go back and forth. */ kept: Vec<Arc<Mesh>>, surfs: Vec<crate::skin::Surf> }
/// Triangles of a shape, the way their face looks and its number, kept for shooting many rays at it.
type Skin = Vec<([Vec3; 3], Vec3, usize)>;
thread_local! { static DESK: RefCell<Desk> = RefCell::default(); }

// ---------------------------------------------------------------- Values

fn plain(o: &PyObjectRef, vm: &VirtualMachine, deep: usize) -> PyResult<Value> {
    if deep > 40 { return Err(vm.new_value_error("that is nested too deeply")); }
    if vm.is_none(o) { return Ok(Value::Null); }
    if o.class().is(vm.ctx.types.bool_type) { return Ok(o.clone().try_to_bool(vm)?.into()); }
    if let Some(f) = o.downcast_ref::<PyFloat>() { let f = f.to_f64(); if !f.is_finite() { return Err(vm.new_value_error("a number came out as infinite or undefined")); } return Ok(f.into()); }
    if o.downcast_ref::<PyInt>().is_some() { return Ok(o.try_to_value::<i64>(vm)?.into()); }
    if let Some(s) = o.downcast_ref::<PyStr>() { return Ok(s.to_string_lossy().to_string().into()); }
    if let Some(l) = o.downcast_ref::<PyList>() { let l: Vec<_> = l.borrow_vec().to_vec(); return Ok(Value::Array(l.iter().map(|x| plain(x, vm, deep + 1)).collect::<PyResult<_>>()?)); }
    if let Some(l) = o.downcast_ref::<PyTuple>() { return Ok(Value::Array(l.as_slice().iter().map(|x| plain(x, vm, deep + 1)).collect::<PyResult<_>>()?)); }
    if let Ok(d) = o.clone().downcast::<PyDict>() { let mut m = Map::new(); for (k, v) in d { m.insert(k.str(vm)?.to_string_lossy().to_string(), plain(&v, vm, deep + 1)?); } return Ok(Value::Object(m)); }
    // Vectors, colors and anything else that lists numbers.
    let l: Vec<PyObjectRef> = o.try_to_value(vm).map_err(|_| vm.new_type_error(format!("a {} can't be used there", o.class().name())))?;
    Ok(Value::Array(l.iter().map(|x| plain(x, vm, deep + 1)).collect::<PyResult<_>>()?))
}
fn python(v: &Value, vm: &VirtualMachine) -> PyObjectRef {
    match v {
        Value::Null => vm.ctx.none(), Value::Bool(b) => vm.ctx.new_bool(*b).into(), Value::String(s) => vm.ctx.new_str(s.as_str()).into(),
        Value::Number(n) => match n.as_i64() { Some(i) => vm.ctx.new_int(i).into(), None => vm.ctx.new_float(n.as_f64().unwrap_or(0.0)).into() },
        Value::Array(l) => vm.ctx.new_list(l.iter().map(|x| python(x, vm)).collect()).into(),
        Value::Object(m) => { let d = vm.ctx.new_dict(); for (k, x) in m { let _ = d.set_item(k.as_str(), python(x, vm), vm); } d.into() }
    }
}

#[vm::pymodule]
mod _real {
    use super::vm::{function::ArgIntoFloat as F, PyObjectRef, PyResult, VirtualMachine};
    #[pyfunction] fn call(name: String, a: PyObjectRef, vm: &VirtualMachine) -> PyResult<PyObjectRef> {
        let v = super::plain(&a, vm, 0)?;
        #[cfg(test)] let t = std::time::Instant::now();
        #[cfg(test)] if std::env::var("SLOW").is_ok() { eprint!("{name} {} ", v["op"]); }
        let r = super::native(&name, v);
        #[cfg(test)] if std::env::var("SLOW").is_ok() { eprintln!("{:.0?}", t.elapsed()); }
        r.map(|v| super::python(&v, vm)).map_err(|e| vm.new_runtime_error(e))
    }
    #[pyfunction] fn say(s: String) { super::say(&s) }
    #[pyfunction] fn f32(x: F) -> f64 { x.into_float() as f32 as f64 }
    #[pyfunction] fn sin(x: F) -> f64 { x.into_float().sin() }
    #[pyfunction] fn cos(x: F) -> f64 { x.into_float().cos() }
    #[pyfunction] fn tan(x: F) -> f64 { x.into_float().tan() }
    #[pyfunction] fn sinh(x: F) -> f64 { x.into_float().sinh() }
    #[pyfunction] fn cosh(x: F) -> f64 { x.into_float().cosh() }
    #[pyfunction] fn tanh(x: F) -> f64 { x.into_float().tanh() }
    #[pyfunction] fn atan(x: F) -> f64 { x.into_float().atan() }
    #[pyfunction] fn atan2(y: F, x: F) -> f64 { y.into_float().atan2(x.into_float()) }
    #[pyfunction] fn asin(x: F, vm: &VirtualMachine) -> PyResult<f64> { real(x.into_float().asin(), vm) }
    #[pyfunction] fn acos(x: F, vm: &VirtualMachine) -> PyResult<f64> { real(x.into_float().acos(), vm) }
    #[pyfunction] fn sqrt(x: F, vm: &VirtualMachine) -> PyResult<f64> { real(x.into_float().sqrt(), vm) }
    #[pyfunction] fn ln(x: F, vm: &VirtualMachine) -> PyResult<f64> { let x = x.into_float(); if x <= 0.0 { return Err(vm.new_value_error("math domain error")); } Ok(x.ln()) }
    #[pyfunction] fn exp(x: F) -> f64 { x.into_float().exp() }
    #[pyfunction] fn cbrt(x: F) -> f64 { x.into_float().cbrt() }
    #[pyfunction] fn pow(x: F, y: F, vm: &VirtualMachine) -> PyResult<f64> { real(x.into_float().powf(y.into_float()), vm) }
    #[pyfunction] fn noise(x: F, y: F, z: F, seed: u32) -> f64 { crate::modifiers::noise(glam::Vec3::new(x.into_float() as f32, y.into_float() as f32, z.into_float() as f32), seed) as f64 }
    fn real(x: f64, vm: &VirtualMachine) -> PyResult<f64> { if x.is_nan() { Err(vm.new_value_error("math domain error")) } else { Ok(x) } }
}
fn say(s: &str) { DESK.with_borrow_mut(|d| if d.said.len() < if cfg!(test) { 60000 } else { 6000 } { d.said.push_str(s); }) }

// ---------------------------------------------------------------- Meshes on their way in and out

/// A mesh as the scripts hold it.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Flat { v: Vec<f32>, f: Vec<Vec<u32>>, uv: Vec<Vec<f32>>, m: Vec<u16>, s: Vec<bool>, e: Vec<Edge>, c: Vec<(u32, u32, f32)>, #[serde(skip_serializing)] kept: Option<usize> }
fn flat(m: &Mesh) -> Flat {
    let uv = m.faces.iter().any(|f| f.uv.iter().any(|u| *u != Vec2::ZERO));
    Flat { v: m.pos.iter().flat_map(|p| p.to_array()).collect(), f: m.faces.iter().map(|f| f.v.to_vec()).collect(), uv: if uv { m.faces.iter().map(|f| f.uv.iter().flat_map(|u| u.to_array()).collect()).collect() } else { vec![] }, m: m.faces.iter().map(|f| f.mat).collect(), s: m.faces.iter().map(|f| f.smooth).collect(), e: m.loose.clone(), c: m.crease.iter().map(|(e, w)| (e[0], e[1], *w)).collect(), kept: None }
}
fn round(l: Flat) -> R<Mesh> {
    let n = (l.v.len() / 3) as u32;
    if n > 2_000_000 || l.f.len() > 2_000_000 { return Err("that mesh is too big".into()); }
    if l.v.iter().any(|x| !x.is_finite() || x.abs() > 1e6) { return Err("a vertex is at an impossible place".into()); }
    let mut m = Mesh { pos: l.v.chunks_exact(3).map(Vec3::from_slice).collect(), ..Default::default() };
    for (i, v) in l.f.iter().enumerate() {
        if v.len() < 3 { return Err(format!("face {i} has fewer than 3 vertices")); }
        if let Some(b) = v.iter().find(|x| **x >= n) { return Err(format!("face {i} uses vertex {b}, but there are only {n}")); }
        let mut k = v.clone(); k.sort_unstable(); k.dedup();
        if k.len() != v.len() { return Err(format!("face {i} uses a vertex twice")); }
        let mut f = Face::new(v);
        if let Some(u) = l.uv.get(i).filter(|u| u.len() == v.len() * 2) { f.uv = u.chunks_exact(2).map(Vec2::from_slice).collect(); }
        f.mat = l.m.get(i).copied().unwrap_or(0).min(255); f.smooth = l.s.get(i).copied().unwrap_or(false);
        m.faces.push(f);
    }
    m.loose = l.e.iter().filter(|e| e[0] < n && e[1] < n && e[0] != e[1]).map(|e| ek(e[0], e[1])).collect();
    m.crease = l.c.iter().filter(|c| c.0 < n && c.1 < n && c.0 != c.1 && c.2 > 0.0).map(|c| (ek(c.0, c.1), c.2.min(1.0))).collect();
    Ok(m)
}
fn keep(m: Mesh) -> Value { DESK.with_borrow_mut(|d| { d.kept.push(Arc::new(m)); json!({ "kept": d.kept.len() - 1 }) }) }
fn take(v: &mut Value, k: &str) -> R<Mesh> {
    if let Some(i) = v[k]["kept"].as_u64() { return DESK.with_borrow(|d| d.kept.get(i as usize).map(|m| (**m).clone()).ok_or("that mesh is gone".into())); }
    round(serde_json::from_value(v[k].take()).map_err(|e| format!("not a mesh: {e}"))?)
}
fn num(v: &Value, k: &str, d: f32) -> f32 { v[k].as_f64().map_or(d, |x| x as f32) }
fn vec(v: &Value, k: &str) -> Vec3 { Vec3::deserialize(&v[k]).unwrap_or_default() }

fn native(name: &str, mut a: Value) -> R<Value> {
    let bad = |e: serde_json::Error| e.to_string();
    Ok(match name {
        "start" => DESK.with_borrow(|d| json!({ "length": d.scene.clip.length, "sky": d.scene.sky, "objects": d.scene.objects.iter().map(|o| {
            let (x, y, z) = (o.rot.x, o.rot.y, o.rot.z);
            json!({ "id": o.id, "name": o.name, "at": o.pos, "rot": [x, y, z], "scale": o.scale, "mods": o.mods, "mats": o.mats.iter().map(|m| json!({ "name": m.name, "color": m.color, "metallic": m.metallic, "roughness": m.roughness, "emission": m.emission, "tex": m.tex.is_some() })).collect::<Vec<_>>(), "visible": o.visible, "attach": o.attach, "angle": o.smooth_angle, "lamp": o.lamp, "soft": o.soft(), "keys": o.keys.len() })
        }).collect::<Vec<_>>() })),
        "mesh" => DESK.with_borrow(|d| { let o = d.scene.get(a.as_u64().unwrap_or(0)).ok_or("that object is gone")?; Ok::<_, String>(serde_json::to_value(flat(&o.mesh)).map_err(bad)?) })?,
        "finish" => { DESK.with_borrow_mut(|d| d.out = Some(a)); Value::Null }
        "eval" => {
            // Modifiers in their order; those that need another object come with its mesh.
            let mut m = take(&mut a, "mesh")?;
            for s in a["mods"].as_array_mut().into_iter().flatten() {
                let other = if s["other"].is_object() { Some(take(s, "other")?) } else { None };
                m = if s["mod"] == "Shrinkwrap" { let mut o = m; shrinkwrap(&mut o, other.as_ref().ok_or("Shrinkwrap needs a target")?, num(s, "offset", 0.0), s["project"].as_str()); o } else { Mod::deserialize(&s["mod"]).map_err(bad)?.apply(&m, other.as_ref()) };
                if m.faces.len() > 1_500_000 { return Err("that makes too many faces. Use fewer levels".into()); }
            }
            serde_json::to_value(flat(&m)).map_err(bad)?
        }
        "op" => edit(a)?,
        "kept" => serde_json::to_value(flat(&take(&mut a, "mesh")?)).map_err(bad)?,
        "skin" => {
            let l: Vec<Vec<Vec3>> = serde_json::from_value(a["lines"].take()).map_err(|_| "every guide line needs points of 3 numbers")?;
            let (u, w) = (a["along"].as_u64().unwrap_or(8).clamp(1, 40) as usize, a["across"].as_u64().unwrap_or(6).clamp(1, 40) as usize);
            if l.len() < 2 || l[0].len() < 3 || l.iter().any(|x| x.len() != l[0].len()) { return Err("it needs 2 or more guide lines with 3 or more points each".into()); }
            if l.iter().flatten().any(|p| !p.is_finite()) || l.len() * l[0].len() * u * w > 300_000 { return Err("that is too much detail. Lower along or across".into()); }
            json!(crate::skin::grid(&l, u, w, &serde_json::from_value::<Vec<usize>>(a["creases"].take()).unwrap_or_default()))
        }
        "shell" => {
            let g: Vec<Vec<Vec3>> = serde_json::from_value(a["grid"].take()).map_err(|_| "shape has to give back [x, y, z]")?;
            if g.iter().flatten().any(|p| !p.is_finite()) { return Err("shape gave back a point at an impossible place".into()); }
            keep(crate::skin::shell(&g, num(&a, "thickness", 0.02)))
        }
        "carve" => {
            let m = take(&mut a, "mesh")?;
            let mut l = vec![];
            for c in a["cuts"].as_array_mut().into_iter().flatten() { l.push((BoolOp::deserialize(&c["how"]).map_err(bad)?, take(c, "mesh")?)); }
            keep(crate::skin::carve(m, l))
        }
        "surface" => {
            let mut l = vec![];
            for c in a["of"].as_array_mut().into_iter().flatten() { let mut m = take(c, "mesh")?; let r: [[f32; 4]; 4] = serde_json::from_value(c["to"].take()).map_err(bad)?; m.transform(glam::Mat4::from_cols_array_2d(&r).transpose()); l.push(m); }
            let s = crate::skin::Surf::new(&l);
            if s.lo.x > s.hi.x { return Err("there is nothing there to put things on".into()); }
            DESK.with_borrow_mut(|d| { let v = json!([d.surfs.len(), s.lo, s.hi]); d.surfs.push(s); v })
        }
        "shoot" => {
            let l: Vec<(Vec3, Vec3)> = serde_json::from_value(a["rays"].take()).map_err(bad)?;
            DESK.with_borrow(|d| { let s = d.surfs.get(a["on"].as_u64().unwrap_or(0) as usize).ok_or("no such surface")?; Ok::<_, String>(json!(l.iter().map(|(o, r)| s.shoot(*o, *r)).collect::<Vec<_>>())) })?
        }
        "boolean" => { let (x, y) = (take(&mut a, "mesh")?, take(&mut a, "other")?);
            serde_json::to_value(flat(&csg::boolean(&x, &y, BoolOp::deserialize(&a["how"]).map_err(bad)?))).map_err(bad)? }
        "text" => serde_json::to_value(flat(&crate::prims::text(a["text"].as_str().unwrap_or("").get(..).unwrap_or(""), num(&a, "size", 1.0), num(&a, "depth", 0.0)))).map_err(bad)?,
        "fill" => { let l: Vec<Vec<Vec2>> = serde_json::from_value(a["loops"].take()).map_err(bad)?; let (pts, tri) = crate::prims::fill_loops(l); json!({ "v": pts, "f": tri.iter().map(|t| t.to_vec()).collect::<Vec<_>>() }) }
        "hull" => { let l: Vec<Vec3> = serde_json::from_value(a).map_err(bad)?; json!(hull(&l).ok_or("those points are all in one plane")?) }
        "ray" => { let m = take(&mut a, "mesh")?; match m.raycast(vec(&a, "from"), vec(&a, "dir").normalize_or_zero()) { Some((t, f)) if t <= num(&a, "far", 1e9) => json!([vec(&a, "from") + vec(&a, "dir").normalize_or_zero() * t, m.face_normal(&m.faces[f]), f, t]), _ => Value::Null } }
        "tree" => {
            let m = take(&mut a, "mesh")?;
            let l: Skin = m.faces.iter().enumerate().flat_map(|(i, f)| m.triangulate_face(f).into_iter().map(|t| (t.map(|k| m.pos[f.v[k] as usize]), m.face_normal(f), i)).collect::<Vec<_>>()).collect();
            DESK.with_borrow_mut(|d| { d.skins.push(l); json!(d.skins.len() - 1) })
        }
        "tree_ray" => {
            let (o, r) = (vec(&a, "from"), vec(&a, "dir").normalize_or_zero());
            DESK.with_borrow(|d| {
                let s = d.skins.get(a["tree"].as_u64().unwrap_or(0) as usize).ok_or("no such tree")?;
                let mut best: Option<(f32, usize)> = None;
                for (i, (t, ..)) in s.iter().enumerate() { if let Some(h) = ray_tri(o, r, t[0], t[1], t[2]) { if best.is_none_or(|b| h < b.0) { best = Some((h, i)); } } }
                Ok::<_, String>(best.filter(|b| b.0 <= num(&a, "far", 1e9)).map_or(Value::Null, |(h, i)| json!([o + r * h, s[i].1, s[i].2, h])))
            })?
        }
        "near" => { let m = take(&mut a, "mesh")?; let l: Vec<Vec3> = serde_json::from_value(a["at"].take()).map_err(bad)?; json!(l.iter().map(|p| nearest(&m, *p).map(|(q, f)| json!([q, m.face_normal(&m.faces[f]), f, q.distance(*p)]))).collect::<Vec<_>>()) }
        "blobs" => { let l: Vec<crate::forge::Blob> = serde_json::from_value(a["shapes"].take()).map_err(bad)?; let (m, _) = crate::forge::sculpt(&l, num(&a, "blend", 0.3), num(&a, "detail", 60.0) as u32, 0.0, 1.0, 1, &crate::forge::Coat { base: "#CCCCCC".into(), soft: None, fur: 0.0, scales: 0.0, count: None, comb: Vec3::Y })?; serde_json::to_value(flat(&m)).map_err(bad)? }
        "proportions" => { let v = crate::proportions::get(a.as_str().unwrap_or(""))?; DESK.with_borrow_mut(|d| if d.thing.is_none() { d.thing = v["thing"].as_str().map(String::from); }); v }
        "live" => json!(crate::live::ON.load(std::sync::atomic::Ordering::Relaxed)),
        "move" => { crate::live::place(a["key"].as_u64().unwrap_or(0), vec(&a, "at"), vec(&a, "rot"), vec(&a, "scale")); Value::Null }
        "show" => {
            let m = take(&mut a, "mesh")?;
            let mut o = Object::new(a["name"].as_str().unwrap_or("Part"), m);
            (o.pos, o.rot, o.scale) = (vec(&a, "at"), vec(&a, "rot"), vec(&a, "scale"));
            let l: Vec<Look> = serde_json::from_value(a["mats"].take()).map_err(bad)?;
            if !l.is_empty() { o.mats = l.into_iter().map(|m| Material { name: m.name, color: m.color, metallic: m.metallic, roughness: m.roughness, emission: m.emission, ..Default::default() }).collect(); }
            let top = o.mats.len().saturating_sub(1) as u16;
            Arc::make_mut(&mut o.mesh).faces.iter_mut().for_each(|f| f.mat = f.mat.min(top));
            if let Some(k) = a["angle"].as_f64() { o.smooth_angle = k as f32; }
            crate::live::send(a["key"].as_u64().unwrap_or(0), o);
            Value::Null
        }
        _ => return Err(format!("Real can't do {name}")),
    })
}
/// One of Real's mesh tools on a selection. Answers with the mesh and what is selected afterwards.
fn edit(mut a: Value) -> R<Value> {
    let mut m = take(&mut a, "mesh")?;
    let n = m.pos.len() as u32;
    let mut s = Sel::none(&m);
    let (sv, se, sf): (Vec<u32>, Vec<Edge>, Vec<usize>) = (serde_json::from_value(a["sv"].take()).unwrap_or_default(), serde_json::from_value(a["se"].take()).unwrap_or_default(), serde_json::from_value(a["sf"].take()).unwrap_or_default());
    sv.iter().filter(|v| **v < n).for_each(|v| s.v[*v as usize] = true);
    sf.iter().filter(|f| **f < m.faces.len()).for_each(|f| s.f[*f] = true);
    s.e = se.iter().map(|e| ek(e[0], e[1])).collect();
    // Whatever was named also holds the smaller parts it is made of.
    for (i, f) in m.faces.iter().enumerate() { if s.f[i] { f.v.iter().for_each(|v| s.v[*v as usize] = true); f.edges().for_each(|(x, y)| { s.e.insert(ek(x, y)); }); } }
    for e in s.e.clone() { for v in e { if v >= n { return Err("an edge is gone".into()); } s.v[v as usize] = true; } }
    let (w, k) = (num(&a, "amount", 0.0), a["count"].as_u64().unwrap_or(1).min(200) as u32);
    let (mut say, mut was) = (Value::Null, Vec::<i64>::new());
    match a["op"].as_str().unwrap_or("") {
        "bevel" => ops::bevel(&mut m, &mut s, w, k.min(24), num(&a, "profile", 0.5)),
        "bevel_verts" => ops::bevel_verts(&mut m, &mut s, w),
        "inset" => {
            // The faces in the middle are still the ones that were there before, so they are followed by a number.
            let mats: Vec<u16> = m.faces.iter().map(|f| f.mat).collect();
            let few = mats.len() < 65000;
            if few { m.faces.iter_mut().enumerate().for_each(|(i, f)| f.mat = i as u16); }
            ops::inset(&mut m, &mut s, w, num(&a, "depth", 0.0), a["each"] == true);
            if few {
                let mut seen = vec![false; mats.len()];
                was = m.faces.iter_mut().map(|f| { let i = f.mat as usize; f.mat = mats[i]; if std::mem::replace(&mut seen[i], true) { -1 } else { i as i64 } }).collect();
            }
        }
        "subdivide" => { if m.faces.len() * 4usize.pow(k.min(10)) > 3_000_000 { return Err("that is too many cuts".into()); } let mut left = k + 1; let mut t = 0; while left > 1 { left = left.div_ceil(2); t += 1; } ops::subdivide(&mut m, &mut s, t, num(&a, "smooth", 0.0)) }
        "loop_cut" => ops::loop_cut(&mut m, &mut s, *se.first().ok_or("say which edge to cut across")?, k, num(&a, "slide", 0.0)),
        "ring" => say = json!(ops::edge_ring(&m, ek(se[0][0], se[0][1])).0),
        "loop" => say = json!(ops::edge_loop(&m, ek(se[0][0], se[0][1]))),
        "bisect" => ops::bisect(&mut m, &mut s, vec(&a, "at"), vec(&a, "normal"), a["only"] == true, a["clear"] == true, a["fill"] == true),
        "bridge" => { let e = s.e.clone(); if !ops::bridge(&mut m, &mut s, k.saturating_sub(1), num(&a, "twist", 0.0) as i32) { return Err(format!("those {} edges aren't two separate loops", e.len())); } }
        "fill" => { if !ops::fill(&mut m, &mut s) { return Err("those can't be filled. Pick one closed loop of edges".into()); } }
        "grid_fill" => { if !ops::grid_fill(&mut m, &mut s) { return Err("a grid needs one closed loop with an even number of edges, or two loops with as many".into()); } }
        "fill_holes" => { ops::fill_all_holes(&mut m); }
        "triangulate" => ops::triangulate(&mut m, &mut s),
        "quads" => ops::tris_to_quads(&mut m, &mut s, num(&a, "angle", 40.0)),
        "poke" => ops::poke(&mut m, &mut s, w),
        "normals" => ops::recalc_normals(&mut m, (!sf.is_empty()).then_some(&s.f[..]), a["inside"] == true),
        "smooth" => ops::smooth_verts(&mut m, Some(&s.v), num(&a, "factor", 0.5), k),
        "spin" => ops::spin(&mut m, &mut s, vec(&a, "at"), vec(&a, "axis"), num(&a, "angle", 0.0), k.max(1), w),
        "dissolve" => ops::dissolve(&mut m, &mut s, match a["mode"].as_str() { Some("edge") => SelMode::Edge, Some("face") => SelMode::Face, _ => SelMode::Vert }),
        "dissolve_limit" => ops::dissolve_limited(&mut m, &mut s, num(&a, "angle", 5.0)),
        "connect" => ops::connect(&mut m, &mut s),
        "uv" => { let f = if sf.is_empty() { (0..m.faces.len()).collect() } else { sf.clone() }; match a["how"].as_str() { Some("cube") => ops::uv_box(&mut m, Some(&f), num(&a, "scale", 1.0)), Some("round") => ops::uv_round(&mut m, &f, false), Some("sphere") => ops::uv_round(&mut m, &f, true), _ => ops::uv_smart(&mut m, &f, num(&a, "angle", 66.0), num(&a, "margin", 0.02)) } }
        o => return Err(format!("Real has no mesh tool called {o}")),
    }
    s.flush(&m, if s.f.iter().any(|x| *x) { SelMode::Face } else if !s.e.is_empty() { SelMode::Edge } else { SelMode::Vert });
    Ok(json!({ "mesh": flat(&m), "sv": s.verts(), "se": s.e, "sf": s.faces(), "say": say, "was": was }))
}
/// The closest point of the surface, and its face.
fn nearest(m: &Mesh, p: Vec3) -> Option<(Vec3, usize)> {
    let mut best = (f32::MAX, None);
    for (i, f) in m.faces.iter().enumerate() {
        for t in m.triangulate_face(f) {
            let q = close(p, t.map(|k| m.pos[f.v[k] as usize]));
            let d = q.distance_squared(p);
            if d < best.0 { best = (d, Some((q, i))); }
        }
    }
    best.1
}
fn close(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let n = ab.cross(ac);
    let q = n.length_squared();
    if q > 1e-20 {
        let v = ap.cross(ac).dot(n) / q; let w = ab.cross(ap).dot(n) / q;
        if v >= 0.0 && w >= 0.0 && v + w <= 1.0 { return a + ab * v + ac * w; }
    }
    let side = |x: Vec3, y: Vec3| { let d = y - x; x + d * ((p - x).dot(d) / d.length_squared().max(1e-20)).clamp(0.0, 1.0) };
    [side(a, b), side(b, c), side(c, a)].into_iter().min_by(|x, y| x.distance_squared(p).total_cmp(&y.distance_squared(p))).unwrap()
}
/// Lays the mesh onto another one: to the closest point, or straight along an axis or its own normals.
fn shrinkwrap(m: &mut Mesh, on: &Mesh, offset: f32, project: Option<&str>) {
    let n = m.vertex_normals();
    for (i, p) in m.pos.iter_mut().enumerate() {
        match project {
            None => if let Some((q, f)) = nearest(on, *p) { *p = q + on.face_normal(&on.faces[f]) * offset; },
            Some(k) => {
                let d = match k { "x" => Vec3::X, "y" => Vec3::Y, "z" => Vec3::Z, _ => n[i] };
                let hit = [d, -d].into_iter().filter_map(|d| on.raycast(*p, d).map(|h| (h.0, d, h.1))).min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((t, d, f)) = hit { let nf = on.face_normal(&on.faces[f]); *p += d * t; *p += nf * offset; }
            }
        }
    }
}
/// The tightest closed skin around some points: its triangles, by point.
pub fn hull(p: &[Vec3]) -> Option<Vec<[usize; 3]>> {
    let size = p.iter().fold((Vec3::MAX, Vec3::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
    let eps = (size.1 - size.0).max_element().max(1e-9) * 1e-5;
    let far = |f: &dyn Fn(Vec3) -> f32| (0..p.len()).max_by(|a, b| f(p[*a]).total_cmp(&f(p[*b])));
    let a = far(&|v| -v.x)?;
    let b = far(&|v| v.distance(p[a]))?;
    let l = (p[b] - p[a]).normalize_or_zero();
    let c = far(&|v| (v - p[a]).cross(l).length())?;
    let n = (p[b] - p[a]).cross(p[c] - p[a]).normalize_or_zero();
    let d = far(&|v| (v - p[a]).dot(n).abs())?;
    if (p[d] - p[a]).dot(n).abs() < eps { return None; }
    let mid = (p[a] + p[b] + p[c] + p[d]) * 0.25;
    let out = |t: [usize; 3]| if (p[t[1]] - p[t[0]]).cross(p[t[2]] - p[t[0]]).dot(p[t[0]] - mid) < 0.0 { [t[0], t[2], t[1]] } else { t };
    let mut f = vec![out([a, b, c]), out([a, b, d]), out([a, c, d]), out([b, c, d])];
    for i in 0..p.len() {
        if [a, b, c, d].contains(&i) { continue; }
        let see: Vec<bool> = f.iter().map(|t| { let n = (p[t[1]] - p[t[0]]).cross(p[t[2]] - p[t[0]]).normalize_or_zero(); (p[i] - p[t[0]]).dot(n) > eps }).collect();
        if !see.contains(&true) { continue; }
        let mut rim: HashMap<(usize, usize), bool> = HashMap::new();
        for (t, _) in f.iter().zip(&see).filter(|x| *x.1) { for k in 0..3 { let (x, y) = (t[k], t[(k + 1) % 3]); if rim.remove(&(y, x)).is_none() { rim.insert((x, y), true); } } }
        let mut k = 0;
        f.retain(|_| { k += 1; !see[k - 1] });
        let mut rim: Vec<_> = rim.into_keys().collect(); rim.sort_unstable();
        f.extend(rim.into_iter().map(|(x, y)| [x, y, i]));
    }
    Some(f)
}

// ---------------------------------------------------------------- Running

type Ask = (String, Scene, mpsc::Sender<R<Made>>);
/// Runs a script on a thread of its own and answers when it is done.
pub fn run(code: String, scene: Scene) -> mpsc::Receiver<R<Made>> {
    static DOOR: OnceLock<Mutex<mpsc::Sender<Ask>>> = OnceLock::new();
    let (tx, rx) = mpsc::channel();
    let door = DOOR.get_or_init(|| {
        let (a, b) = mpsc::channel::<Ask>();
        std::thread::Builder::new().name("python".into()).stack_size(96 << 20).spawn(move || for (code, scene, tx) in b {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&code, scene))).unwrap_or_else(|_| Err("The script broke something inside Real. Nothing was changed. Try doing it another way.".into()));
            let _ = tx.send(r);
        }).expect("no thread for Python");
        Mutex::new(a)
    });
    let _ = door.lock().unwrap_or_else(|e| e.into_inner()).send((code, scene, tx));
    rx
}
fn work(code: &str, scene: Scene) -> R<Made> {
    if code.len() > 400_000 { return Err("the script is too long".into()); }
    let from = scene.objects.clone();
    let sky = scene.sky;
    DESK.with_borrow_mut(|d| *d = Desk { scene, ..Default::default() });
    let (stop, hears) = vm::signal::user_signal_channel();
    let (done, wait) = mpsc::channel::<()>();
    std::thread::spawn(move || if let Err(mpsc::RecvTimeoutError::Timeout) = wait.recv_timeout(Duration::from_secs(LONGEST)) { let _ = stop.send(Box::new(|vm| Err(vm.new_exception_msg(vm.ctx.exceptions.keyboard_interrupt.to_owned(), format!("it ran for more than {LONGEST} seconds").into())))); });
    let b = vm::Interpreter::builder(Default::default());
    let m = _real::module_def(&b.ctx);
    let py = b.add_native_module(m).init_hook(move |vm| vm.set_user_signal_channel(hears)).build();
    let r = py.enter(|vm| {
        let run = |src: &str, name: &str, scope: &vm::scope::Scope| vm.run_string(scope.clone(), src, name);
        let base = vm.new_scope_with_builtins();
        for (name, src) in FILES {
            // While working on these files, a test can take them as they are now.
            #[cfg(test)] let src = std::env::var("REAL_PY").ok().and_then(|d| std::fs::read_to_string(format!("{d}/{name}.py")).ok()).unwrap_or(src.into());
            #[cfg(test)] let src = src.as_str();
            base.globals.set_item(format!("SRC_{name}").as_str(), vm.ctx.new_str(src).into(), vm).map_err(|e| wrong(vm, e, ""))?;
        }
        run("exec(compile(SRC_base, '<real base>', 'exec'), globals())", "<real>", &base).map_err(|e| wrong(vm, e, ""))?;
        let own = vm.new_scope_with_builtins();
        let _ = own.globals.set_item("__name__", vm.ctx.new_str("__main__").into(), vm);
        let _ = own.globals.set_item("bpy", base.globals.get_item("bpy", vm).map_err(|e| wrong(vm, e, ""))?, vm);
        run(code, "<script>", &own).map_err(|e| wrong(vm, e, code))?;
        run("END()", "<real end>", &base).map_err(|e| wrong(vm, e, code))?;
        Ok::<_, String>(())
    });
    drop(py);
    drop(done);
    let mut d = DESK.take();
    if let Err(e) = r { let said = d.said.trim(); return Err(format!("The script stopped. Nothing was changed.\n{e}{}", if said.is_empty() { String::new() } else { format!("\nPrinted before that:\n{said}") })); }
    let out = d.out.take().ok_or("the script ended before it was finished")?;
    collect(out, d, from, sky)
}
/// What went wrong and in which line, without the insides of Real.
fn wrong(vm: &VirtualMachine, e: PyBaseExceptionRef, code: &str) -> String {
    let mut s = String::new();
    let _ = vm.write_exception(&mut s, &e);
    let own: Vec<usize> = s.lines().filter(|l| l.contains("\"<script>\"")).filter_map(|l| l.split("line ").nth(1)?.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()).collect();
    let last = s.lines().rev().find(|l| !l.trim().is_empty() && !l.starts_with(' ')).unwrap_or("It failed").to_string();
    if own.is_empty() { return if code.is_empty() { s } else { let t: Vec<&str> = s.lines().rev().take(8).collect(); t.into_iter().rev().collect::<Vec<_>>().join("\n") }; }
    let lines: Vec<&str> = code.lines().collect();
    own.iter().rev().take(4).rev().map(|n| format!("line {n}: {}\n", lines.get(n - 1).map_or("", |l| l.trim()))).collect::<String>() + last.as_str()
}

#[derive(Deserialize)]
struct Left {
    id: Option<u64>, key: u64, name: String, at: Vec3, rot: Vec3, scale: Vec3, #[serde(default)] mesh: Option<usize>, #[serde(default)] mods: Vec<ModIn>, #[serde(default)] mats: Vec<Look>, visible: bool, #[serde(default)] attach: Option<u64>, #[serde(default)] angle: Option<f32>,
    #[serde(default)] lamp: Option<crate::light::Lamp>, #[serde(default)] keys: Option<Vec<crate::anim::Key>>,
}
#[derive(Deserialize)]
struct ModIn { on: bool, #[serde(rename = "mod")] m: Value, target: Option<u64> }
#[derive(Deserialize)]
struct Look { name: String, color: [f32; 4], metallic: f32, roughness: f32, emission: f32, #[serde(default)] keep: Option<(u64, usize)> }

fn collect(mut out: Value, d: Desk, from: Vec<Object>, sky: crate::light::Sky) -> R<Made> {
    let list: Vec<Left> = serde_json::from_value(out["objects"].clone()).map_err(|e| format!("The script left something Real can't read: {e}. Nothing was changed."))?;
    let shapes: Vec<Flat> = serde_json::from_value(out["meshes"].take()).map_err(|e| format!("The script left a mesh Real can't read: {e}. Nothing was changed."))?;
    let shapes: Vec<R<Arc<Mesh>>> = shapes.into_iter().map(|m| match m.kept { Some(i) => d.kept.get(i).map(|m| (**m).clone()).ok_or("a mesh is gone".into()), None => round(m) }.map(|mut m| { m.compact(&|_| false); Arc::new(m) })).collect();
    let ids: HashMap<u64, u64> = list.iter().map(|l| (l.key, l.id.unwrap_or_else(new_id))).collect();
    let old: HashMap<u64, &Object> = from.iter().map(|o| (o.id, o)).collect();
    let mut objects = vec![];
    for l in list {
        let was = l.id.and_then(|i| old.get(&i));
        let mut o = was.map_or_else(|| Object::new(&l.name, Mesh::default()), |o| (*o).clone());
        o.id = ids[&l.key];
        if ![l.at, l.rot, l.scale].iter().all(|v| v.is_finite() && v.abs().max_element() < 1e6) { return Err(format!("{} ended up at an impossible place. Nothing was changed.", l.name)); }
        (o.name, o.pos, o.rot, o.scale, o.visible) = (l.name.chars().take(80).collect(), l.at, l.rot, l.scale, l.visible);
        if let Some(m) = l.mesh.and_then(|i| shapes.get(i)) { let m = m.as_ref().map_err(|e| format!("{}: {e}. Nothing was changed.", l.name))?; if o.mesh != *m { o.mesh = m.clone(); o.prim = None; } }
        if !o.soft() {
            o.mods = l.mods.into_iter().map(|m| { let mut k = Mod::deserialize(&m.m).map_err(|e| format!("{}: {e}", l.name))?; if let Mod::Boolean { target, .. } = &mut k { *target = m.target.and_then(|t| ids.get(&t).copied()); } Ok(Modifier { on: m.on, m: k }) }).collect::<R<_>>()?;
            if !l.mats.is_empty() { o.mats = l.mats.into_iter().map(|m| match m.keep.and_then(|(i, k)| old.get(&i)?.mats.get(k).cloned()) { Some(k) => Material { name: m.name, color: m.color, metallic: m.metallic, roughness: m.roughness, emission: m.emission, ..k }, None => Material { name: m.name, color: m.color.map(|c| c.clamp(0.0, 1.0)), metallic: m.metallic.clamp(0.0, 1.0), roughness: m.roughness.clamp(0.0, 1.0), emission: m.emission.clamp(0.0, 100.0), tex: None } }).collect(); }
            let top = o.mats.len().saturating_sub(1) as u16;
            if o.mesh.faces.iter().any(|f| f.mat > top) { Arc::make_mut(&mut o.mesh).faces.iter_mut().for_each(|f| f.mat = f.mat.min(top)); }
        }
        if let Some(a) = l.angle { o.smooth_angle = a.clamp(0.0, 180.0); }
        if let Some(mut k) = l.lamp { k.limit(); o.lamp = Some(k); }
        o.attach = l.attach.and_then(|k| ids.get(&k).copied()).filter(|a| *a != o.id);
        if let Some(k) = l.keys { o.keys = k.into_iter().filter(|k| k.pos.is_finite() && k.rot.is_finite() && k.scale.is_finite()).map(|k| crate::anim::Key { rot: k.rot.normalize(), ..k }).collect(); }
        objects.push(o);
    }
    let gone = from.iter().map(|o| o.id).filter(|i| !objects.iter().any(|o| o.id == *i)).collect();
    let mut now = sky;
    if let Some(t) = out["sun"].as_f64() { now.sun = t as f32; now.limit(); }
    let active = out["active"].as_u64().and_then(|k| ids.get(&k).copied());
    Ok(Made { objects, gone, steps: out["steps"].as_array().cloned().unwrap_or_default(), thing: d.thing, said: d.said, active, length: out["length"].as_u64().map(|l| (l as u32).clamp(1, crate::anim::MAX)), sky: (now != sky).then_some(now), from })
}
/// Takes a finished script over into the scene, leaving alone whatever the user changed meanwhile.
pub fn adopt(s: &mut Scene, m: &Made) -> Vec<u64> {
    let same = |a: &Object, b: &Object| Arc::ptr_eq(&a.mesh, &b.mesh) && (&a.name, a.pos, a.rot, a.scale, a.visible, a.attach, a.smooth_angle, a.lamp) == (&b.name, b.pos, b.rot, b.scale, b.visible, b.attach, b.smooth_angle, b.lamp) && a.mods == b.mods && a.keys == b.keys && a.mats.len() == b.mats.len() && a.mats.iter().zip(&b.mats).all(|(x, y)| (&x.name, x.color, x.metallic, x.roughness, x.emission) == (&y.name, y.color, y.metallic, y.roughness, y.emission));
    let mut touched = vec![];
    s.objects.retain(|o| !m.gone.contains(&o.id));
    for o in &m.objects {
        if m.from.iter().find(|f| f.id == o.id).is_some_and(|f| same(f, o)) { continue; }
        let mut o = o.clone();
        match s.objects.iter().position(|x| x.id == o.id) { Some(i) => { let (parent, joint) = (o.attach, s.objects[i].joint); o.attach = parent; o.joint = joint; s.objects[i] = o.clone(); } None => { o.name = s.unique_name(&o.name); s.objects.push(o.clone()); } }
        touched.push(o.id);
    }
    let have: std::collections::HashSet<u64> = s.objects.iter().map(|o| o.id).collect();
    for o in &mut s.objects { if o.attach.is_some_and(|a| !have.contains(&a)) { o.attach = None; } for k in &mut o.mods { if let Mod::Boolean { target, .. } = &mut k.m { if target.is_some_and(|t| !have.contains(&t)) { *target = None; } } } }
    if let Some(l) = m.length { s.clip.length = l; }
    if let Some(k) = m.sky { s.sky = k; }
    touched
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::{agent, editor::Editor};
    fn go(e: &mut Editor, code: &str) -> R<String> {
        let m = run(code.into(), e.scene.resting()).recv().unwrap()?;
        agent::python_now(e, &m, &json!({ "look": false })).map(|d| d.text)
    }
    #[test]
    fn last_script_can_be_changed() {
        let mut e = Editor::new(Scene::default());
        let mut call = |a: Value| -> R<String> {
            let agent::Out::Later(rx) = agent::run(&mut e, "python", &a)? else { panic!() };
            let d = rx.recv().unwrap()?;
            let agent::Made::Scene(m, a) = d.what else { panic!() };
            agent::python_now(&mut e, &m, &a).map(|d| format!("{} {:?}", d.text, e.scene.objects.iter().map(|o| (o.name.clone(), o.pos.x)).collect::<Vec<_>>()))
        };
        assert!(call(json!({ "edit": [{ "find": "a", "replace": "b" }] })).unwrap_err().contains("no script"));
        call(json!({ "look": false, "code": "import bpy\nbpy.ops.mesh.primitive_cube_add(location=(2, 0, 0))" })).unwrap();
        // A change that fails leaves everything, and can be put right.
        assert!(call(json!({ "look": false, "edit": [{ "find": "(2, 0, 0)", "replace": "(5, 0, 0, oops)" }] })).unwrap_err().contains("line 2"));
        let t = call(json!({ "look": false, "edit": [{ "find": ", oops", "replace": "" }] })).unwrap();
        assert!(t.contains("[(\"Cube\", 5.0)]"), "{t}");
    }
    #[test]
    fn shaping_tools_work() {
        let mut e = Editor::new(Scene::default());
        go(&mut e, r##"
import real, bpy, math
steel = real.mat('#8a9096', 1, .3); red = real.mat('#b3121d', .3, .2); dark = real.mat('#0a0a0b', 0, .6); wood = real.mat('#7a4a26', 0, .55)
W = [(-1, .30), (-.5, .42), (.4, .45), (1, .28)]; H = [(-1, .35), (0, .62), (1, .40)]
S = []
for i in range(41):
    y = -1 + i / 20; w, h = real.follow(W, y), real.follow(H, y); S.append([(0, y, .2), (w * .9, y, .2), (w, y, .25), (w, y, h * .8 + .1), (w * .85, y, h + .15), (0, y, h + .18)])
b = real.loft('Hull', S, red, mirror=True)
real.cut(b, real.circle(.2, (0, .5)), 'X', (-1, 1), material=dark)
s = real.on(b)
s.panel(real.rect(.3, .1, .02, (0, .4)), '-Y', material=dark, name='Panel'); s.seam([(-.6, .3), (-.6, .6), (.6, .6)], '+X', material=dark); s.trim([(-.8, .33), (.8, .33)], '+X', .01, steel); s.bolts([(x / 10, .32) for x in range(-3, 4)], '-Y', .02, steel); s.letters('REAL', (0, .5), '-Y', .1, steel)
t = real.sweep('Pipe L', real.curve([(.5, -1, .1), (.7, 0, .3), (.5, 1, .1)]), lambda t: .03 - .01 * t, steel); real.mirror(t)
real.sweep('Frame', [(-.7, -1.2, .1), (.7, -1.2, .1), (.7, 1.2, .1), (-.7, 1.2, .1)], [(-.03, -.03), (.03, -.03), (.03, .03), (-.03, .03)], steel, closed=True)
real.lathe('Knob', [(0, 0), (.1, 0), (.12, .05), (.06, .1), (0, .1)], steel, (0, 0, .85)); w = real.lathe('Tire', [(.12, -.05), (.2, -.05), (.2, .05), (.12, .05), (.12, -.05)], dark, (.6, .8, .2), 'X'); 
sp = real.around(real.box('Spoke', (.02, .02, .24), (.6, .8, .2), steel, .002), 3, (.6, .8, .2), 'X', 120)
real.join('Spokes', sp)
real.plate('Lid', real.rect(.5, .4, .05), .02, 'Z', (1.3, 0, .4), wood, holes=[real.circle(.08)])
real.sheet('Rib', lambda u, v: (1 + .6 * u, .6 + .6 * v, .2 + .03 * real.rib(u * 5 % 1, .2, .8) * real.rib(v, .1, .9, .1)), 60, 24, .003, steel)
real.blob('Pillow', (.4, .3, .15), (1.3, -.6, .3), '#ddccaa')
print(len(bpy.data.objects), [x.co[:] for x in b.data.vertices][:1])
"##).unwrap();
        let g = |n: &str| e.scene.objects.iter().find(|o| o.name == n).unwrap_or_else(|| panic!("no {n}"));
        let size = |n: &str| { let (a, b) = e.scene.bounds(&|o| o.name == n).unwrap(); b - a };
        assert_eq!(e.scene.objects.len(), 15);
        assert!(g("Hull").mesh.is_closed() && g("Lid").mesh.is_closed() && g("Tire").mesh.is_closed());
        assert!((size("Tire") - Vec3::new(0.1, 0.4, 0.4)).abs().max_element() < 0.01, "{}", size("Tire"));
        assert!((e.scene.bounds(&|o| o.name == "Pipe R").unwrap().1.x + 0.47).abs() < 0.02);
        assert!(size("Spokes").z > 0.2 && size("Frame").x > 1.4 && size("Letters").x > 0.2);
    }
    #[test]
    fn proportions_are_checked() {
        let car = |hood: f32| format!(r#"
import bpy, bmesh, real
s = real.proportions('car')['size']; H = {hood}
def solid(n, pts, w):
    bm = bmesh.new(); a = [bm.verts.new((-w / 2, y, z)) for y, z in pts]; b = [bm.verts.new((w / 2, y, z)) for y, z in pts]; k = len(pts); bm.faces.new(a); bm.faces.new(b[::-1])
    for i in range(k): bm.faces.new((a[i], b[i], b[(i + 1) % k], a[(i + 1) % k]))
    me = bpy.data.meshes.new(n); bm.to_mesh(me); o = bpy.data.objects.new(n, me); bpy.context.collection.objects.link(o)
solid('Body', [(0, .2), (0, .75), (H, .96), (H + .86, 1.45), (3.3, 1.45), (4.05, 1.08), (4.75, 1.0), (4.75, .2)], 1.8)
for x in (-.79, .79):
    for y in (.88, 3.68): bpy.ops.mesh.primitive_cylinder_add(radius=.33, depth=.22, location=(x, y, .33), rotation=(0, 1.5708, 0))
"#);
        let mut e = Editor::new(Scene::default());
        let t = go(&mut e, &car(1.45)).unwrap();
        assert!(t.contains("the proportions fit"), "{t}");
        let mut e = Editor::new(Scene::default());
        let t = go(&mut e, &car(1.95)).unwrap();
        assert!(t.contains("The hood is too long"), "{t}");
    }
    /// Films a script being built, the way the app shows it: SCRIPT=x.py OUT=dir EYE=x,y,z,x,y,z.
    #[test]
    #[ignore = "a tool, not a check"]
    fn film() {
        let mut e = Editor::new(Scene::default());
        let v: Vec<f32> = std::env::var("EYE").unwrap().split(',').map(|x| x.parse().unwrap()).collect();
        crate::craft::aim(&mut e, Vec3::from_slice(&v), Vec3::from_slice(&v[3..6]));
        crate::live::ON.store(true, std::sync::atomic::Ordering::Relaxed);
        let t = std::time::Instant::now();
        let m = run(std::fs::read_to_string(std::env::var("SCRIPT").unwrap()).unwrap(), e.scene.resting()).recv().unwrap().unwrap();
        println!("ran in {:.1?}", t.elapsed());
        let (out, mut n, mut done) = (std::env::var("OUT").unwrap(), 0, false);
        while n < 900 {
            let now = 1.0 + n as f64 / 24.0;
            e.live.tick(now);
            if !done && e.live.idle() { done = true; let had = e.have(); let cam = e.cam; agent::python_now(&mut e, &m, &json!({ "look": false })).unwrap(); let _ = had; e.cam = cam; }
            else if done && !e.live.on() { break; }
            let i = crate::soft::picture_at(&e.frame(), 960, 576, false);
            image::RgbImage::from_raw(960, 576, i.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect()).unwrap().save(format!("{out}/{n:04}.jpg")).unwrap();
            n += 1;
        }
        println!("{n} pictures in {:.1?}", t.elapsed());
    }
    /// Pictures of a saved scene as it plays: SCENE=x.real OUT=dir EYE=from,at CHASE=object PART=0/4 SECS=8.
    #[test]
    #[ignore = "a tool, not a check"]
    fn reel() {
        let g = |k: &str| std::env::var(k).unwrap_or_default();
        let mut e = Editor::new(Scene::load(std::path::Path::new(&g("SCENE"))).unwrap());
        // One or more shots, each from its own second: 0:from,at;3:from,at
        let v: Vec<(f32, Vec<f32>)> = g("EYE").split(';').map(|x| { let (t, x) = x.split_once(':').unwrap_or(("0", x)); (t.parse().unwrap(), x.split(',').map(|x| x.parse().unwrap()).collect()) }).collect();
        let (i, k) = g("PART").split_once('/').map_or((0, 1), |(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
        let n = (g("SECS").parse::<f32>().unwrap() * 30.0) as usize;
        if g("PART") == "wav" { if let Some(m) = agent::mix(&e.scene, 0.0, n as f32 / 30.0, true) { std::fs::write(g("OUT"), m.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()).unwrap(); } return; }
        e.enter_anim();
        for f in (0..n).filter(|f| f * k / n == i) {
            e.seek(f as f32 * 2.0);
            let gone = e.scene.objects.iter().find(|o| o.name == g("CHASE")).map_or(Vec3::ZERO, |o| (o.pos - crate::anim::Pose::rest(o).pos) * Vec3::new(1.0, 1.0, 0.0));
            let v = &v.iter().rev().find(|x| x.0 <= f as f32 / 30.0).unwrap().1;
            crate::craft::aim(&mut e, Vec3::from_slice(v) + gone, Vec3::from_slice(&v[3..6]) + gone);
            let p = crate::soft::picture_at(&e.frame(), 2560, 1440, false);
            let p = image::RgbImage::from_raw(2560, 1440, p.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect()).unwrap();
            image::imageops::thumbnail(&p, 1280, 720).save(format!("{}/{f:04}.jpg", g("OUT"))).unwrap();
        }
    }
    /// Runs a script from a file and keeps pictures of what it made: SCRIPT=x.py OUT=dir.
    #[test]
    #[ignore = "a tool, not a check"]
    fn file() {
        use base64::Engine;
        let mut e = Editor::new(Scene::default());
        let out = std::env::var("OUT").unwrap();
        for f in std::env::var("SCRIPT").unwrap().split(',') {
            let t = std::time::Instant::now();
            match go(&mut e, &std::fs::read_to_string(f).unwrap()) { Ok(s) => println!("{f} in {:.1?}:\n{s}", t.elapsed()), Err(s) => { println!("{f} FAILED in {:.1?}:\n{s}", t.elapsed()); return; } }
        }
        let views = std::env::var("VIEWS").ok().map(|v| json!(v.split(',').collect::<Vec<_>>()));
        for (n, t, a) in [("look", "look_around", json!({ "views": views })), ("plan", "blueprint", json!({}))] {
            match agent::run(&mut e, t, &a) { Ok(agent::Out::Pic(s, i)) => { if n == "plan" { println!("{}", s.chars().take(1500).collect::<String>()); } std::fs::write(format!("{out}/{n}.jpg"), base64::engine::general_purpose::STANDARD.decode(i).unwrap()).unwrap() } Ok(_) => {} Err(x) => println!("{x}") }
        }
        println!("{}", crate::craft::check(&e, 5.0));
        // SHOTS: name=eye x,y,z,at x,y,z;...
        for l in std::env::var("SHOTS").unwrap_or_default().split(';').filter(|l| !l.is_empty()) {
            let (n, v) = l.split_once('=').unwrap();
            let v: Vec<f32> = v.split(',').map(|x| x.trim().parse().unwrap()).collect();
            let mut d = crate::craft::double(&e, Some(v.get(6).copied().unwrap_or(0.0)));
            crate::craft::aim(&mut d, Vec3::from_slice(&v), Vec3::from_slice(&v[3..6]));
            let i = crate::soft::picture(&d.frame(), 1500, 900);
            let b: Vec<u8> = i.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
            image::RgbImage::from_raw(1500, 900, b).unwrap().save(format!("{out}/{n}.png")).unwrap();
        }
        std::fs::write(format!("{out}/scene.json"), serde_json::to_vec(&e.scene).unwrap()).unwrap();
        e.scene.save(std::path::Path::new(&format!("{out}/scene.real"))).unwrap();
    }
}
