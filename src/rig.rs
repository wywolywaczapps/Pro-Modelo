//! Bones inside a one-piece model, and natural movement for anything with legs, arms, wings or a tail.
use crate::{anim::*, mesh::Mesh, render::Geo, scene::*};
use glam::{Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, f32::consts::{PI, TAU}, sync::Arc};

type R<T> = Result<T, String>;
/// A bone as the skin was tied to it: its ends and thickness in the model's own space.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Bone { pub id: u64, pub a: Vec3, pub b: Vec3, pub r: f32, #[serde(default)] pub up: Option<u16> }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Skin { pub bones: Vec<Bone> }
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoneIn { pub name: String, pub from: Vec3, pub to: Vec3, #[serde(default)] pub parent: Option<String>, #[serde(default)] pub thickness: Option<f32> }
/// Up to four bones a point follows, and how much.
pub type Pull = ([u16; 4], [f32; 4]);

fn off(p: Vec3, b: &Bone) -> f32 { let d = b.b - b.a; let t = ((p - b.a).dot(d) / d.length_squared().max(1e-12)).clamp(0.0, 1.0); p.distance(b.a + d * t) }
impl Skin {
    /// The bones a point is tied to. Only neighbours share a point, so one leg never drags the other.
    fn ties(&self, p: Vec3) -> Pull {
        let x: Vec<f32> = self.bones.iter().map(|b| off(p, b) / b.r).collect();
        let Some(m) = (0..x.len()).min_by(|a, b| x[*a].total_cmp(&x[*b])) else { return ([0; 4], [0.0; 4]) };
        let kin = |i: usize| i == m || self.bones[i].up == Some(m as u16) || self.bones[m].up == Some(i as u16) || (self.bones[i].up.is_some() && self.bones[i].up == self.bones[m].up);
        let mut l: Vec<(u16, f32)> = (0..x.len()).filter(|i| kin(*i)).map(|i| (i as u16, (-((x[i] - x[m]) / (0.22 * x[m].max(1.0))).powi(2)).exp())).filter(|x| x.1 > 0.01).collect();
        l.sort_by(|a, b| b.1.total_cmp(&a.1));
        l.truncate(4);
        let s: f32 = l.iter().map(|x| x.1).sum();
        let mut o = ([0; 4], [0.0; 4]);
        for (i, x) in l.iter().enumerate() { o.0[i] = x.0; o.1[i] = x.1 / s; }
        o
    }
    pub fn weigh(&self, m: &Mesh) -> Vec<Pull> {
        let mut w: Vec<Pull> = m.pos.iter().map(|p| self.ties(*p)).collect();
        // Even out what is left of the borders.
        let e = m.edges();
        for _ in 0..4 {
            let mut near: Vec<Vec<u32>> = vec![vec![]; w.len()];
            for [a, b] in &e { let (x, y) = (&w[*a as usize], &w[*b as usize]); if x != y { near[*a as usize].push(*b); near[*b as usize].push(*a); } }
            let old = w.clone();
            for (i, l) in near.iter().enumerate().filter(|x| !x.1.is_empty()) {
                let mut t: Vec<(u16, f32)> = vec![];
                let mut add = |p: &Pull, k: f32| for j in 0..4 { if p.1[j] > 0.0 { match t.iter_mut().find(|x| x.0 == p.0[j]) { Some(x) => x.1 += p.1[j] * k, None => t.push((p.0[j], p.1[j] * k)) } } };
                add(&old[i], 1.0);
                for n in l { add(&old[*n as usize], 1.0 / l.len() as f32); }
                t.sort_by(|a, b| b.1.total_cmp(&a.1)); t.truncate(4);
                let s: f32 = t.iter().map(|x| x.1).sum();
                w[i] = ([0; 4], [0.0; 4]);
                for (j, x) in t.iter().enumerate() { w[i].0[j] = x.0; w[i].1[j] = x.1 / s; }
            }
        }
        w
    }
    pub fn nearest(&self, p: Vec3) -> Option<u64> { self.bones.iter().min_by(|a, b| (off(p, a) / a.r).total_cmp(&(off(p, b) / b.r))).map(|b| b.id) }
}
/// How each bone has moved the skin, in the model's own space. Nothing if no bone has moved.
pub fn moves(s: &Scene, o: &Object, k: &Skin) -> Option<Vec<Mat4>> {
    let full = |p: Pose| Mat4::from_rotation_translation(p.rot, p.pos);
    let r = Pose::rest(o);
    let rest = Mat4::from_scale_rotation_translation(r.scale, r.rot, r.pos);
    let back = o.mat().inverse();
    let l: Vec<Mat4> = k.bones.iter().map(|b| s.get(b.id).map_or(Mat4::IDENTITY, |x| { let r = Pose::rest(x); back * full(Pose::of(x)) * Mat4::from_scale(x.scale / r.scale.max(Vec3::splat(1e-6))) * full(r).inverse() * rest })).collect();
    (!l.iter().all(|m| m.abs_diff_eq(Mat4::IDENTITY, 1e-5))).then_some(l)
}
/// Bends what is drawn. `at` says which point of the mesh each corner is.
pub fn bend(g: &Geo, at: &[u32], w: &[Pull], m: &[Mat4]) -> (Geo, (Vec3, Vec3)) {
    let mix: Vec<Mat4> = w.iter().map(|p| { let mut t = Mat4::ZERO; for j in 0..4 { if p.1[j] > 0.0 { t += m[p.0[j] as usize] * p.1[j]; } } t }).collect();
    let mut o = Geo { tri: g.tri.clone(), batches: g.batches.clone(), lines: vec![] };
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    for (c, i) in o.tri.chunks_exact_mut(9).zip(at) {
        let t = &mix[*i as usize];
        let p = t.transform_point3(Vec3::new(c[0], c[1], c[2]));
        let n = t.transform_vector3(Vec3::new(c[3], c[4], c[5])).normalize_or(Vec3::Z);
        (lo, hi) = (lo.min(p), hi.max(p));
        c[..6].copy_from_slice(&[p.x, p.y, p.z, n.x, n.y, n.z]);
    }
    (o, (lo, hi))
}
/// The mesh point behind each drawn corner, in the order `geo` draws them.
pub fn corners(m: &Mesh) -> Vec<u32> {
    let mut order: Vec<usize> = (0..m.faces.len()).collect();
    order.sort_by_key(|i| m.faces[*i].mat);
    order.into_iter().flat_map(|i| { let f = &m.faces[i]; m.triangulate_face(f).into_iter().flat_map(|t| t.map(|c| f.v[c])).collect::<Vec<_>>() }).collect()
}

/// Puts bones in a model. Loose parts resting on it, such as eyes, are tied to the closest bone.
pub fn rig(s: &mut Scene, id: u64, l: &[BoneIn]) -> R<()> {
    let o = s.get(id).ok_or("no such object")?.clone();
    if o.soft() || o.mesh.faces.is_empty() { return Err("bones go in a model".into()); }
    if !(1..=80).contains(&l.len()) { return Err("give between 1 and 80 bones".into()); }
    let old: Vec<u64> = o.skin.iter().flat_map(|k| k.bones.iter().map(|b| b.id)).collect();
    for x in &mut s.objects { if x.attach.is_some_and(|a| old.contains(&a)) { x.attach = Some(id); } }
    s.objects.retain(|x| !old.contains(&x.id));
    let mut m = s.eval(&o);
    let back = o.mat().inverse();
    if back.is_nan() { return Err("the model is flat in one direction".into()); }
    let mut k: Vec<Bone> = vec![];
    for (i, b) in l.iter().enumerate() {
        if !b.from.is_finite() || !b.to.is_finite() || b.from.distance(b.to) < 1e-4 || b.from.abs().max(b.to.abs()).max_element() > 1e5 { return Err(format!("bone {} needs a from and a to in different places", b.name)); }
        if l[..i].iter().any(|x| x.name.eq_ignore_ascii_case(&b.name)) { return Err(format!("two bones are called {}", b.name)); }
        let up = match &b.parent { Some(p) => Some(l.iter().position(|x| x.name.eq_ignore_ascii_case(p)).filter(|j| *j < i).ok_or_else(|| format!("bone {} hangs from {p}, which has to come earlier in the list", b.name))?),
            None if i == 0 => None, None => (0..i).min_by(|x, y| { let d = |j: usize| { let q = Bone { id: 0, a: l[j].from, b: l[j].to, r: 1.0, up: None }; off(b.from, &q) }; d(*x).total_cmp(&d(*y)) }) };
        let mut x = Object::new(&if s.objects.iter().any(|o| o.name.eq_ignore_ascii_case(b.name.trim())) { s.unique_name(&format!("{} bone", b.name.trim())) } else { b.name.trim().to_string() }, Mesh::default());
        x.pos = b.from;
        x.bone = Some(b.to - b.from);
        x.attach = Some(up.map_or(id, |j| k[j].id));
        k.push(Bone { id: x.id, a: back.transform_point3(b.from), b: back.transform_point3(b.to), r: 1.0, up: up.map(|j| j as u16) });
        s.objects.push(x);
    }
    // How thick the model is around each bone, so thin legs don't grab the belly.
    let grow = o.even().max(1e-6);
    let size = { let b = m.bounds(); (b.1 - b.0).length() };
    for b in &mut k { b.r = size * 0.1; }
    for _ in 0..3 {
        let mut d: Vec<Vec<f32>> = vec![vec![]; k.len()];
        let step = (m.pos.len() / 20_000).max(1);
        for p in m.pos.iter().step_by(step) { let i = (0..k.len()).min_by(|a, b| (off(*p, &k[*a]) / k[*a].r).total_cmp(&(off(*p, &k[*b]) / k[*b].r))).unwrap(); d[i].push(off(*p, &k[i])); }
        for (i, d) in d.iter_mut().enumerate() { if d.len() > 3 { d.sort_by(f32::total_cmp); k[i].r = d[d.len() / 2].max(size * 0.004); } else { k[i].r = (k[i].a.distance(k[i].b) * 0.25).max(size * 0.004); } }
    }
    for (b, i) in k.iter_mut().zip(l) { if let Some(t) = i.thickness.filter(|t| t.is_finite() && *t > 0.0) { b.r = t / grow; } }
    let skin = Skin { bones: k };
    // Eyes, claws, collars and the like.
    m.transform(o.mat());
    let (lo, hi) = m.bounds();
    let slack = (hi - lo) * 0.06;
    let ties: Vec<(u64, u64)> = s.objects.iter().filter(|x| x.id != id && x.bone.is_none() && (x.attach == Some(id) || x.attach.is_none())).filter_map(|x| {
        let (a, b) = if x.soft() { (x.pos, x.pos) } else { let mut m = (*x.mesh).clone(); if m.pos.is_empty() { return None; } m.transform(x.mat()); m.bounds() };
        let c = (a + b) * 0.5;
        (x.attach == Some(id) || (c.cmpge(lo - slack).all() && c.cmple(hi + slack).all() && (b - a).length() < (hi - lo).length() * 0.45)).then(|| skin.nearest(back.transform_point3(c)).map(|n| (x.id, n))).flatten()
    }).collect();
    for (x, b) in ties { s.get_mut(x).unwrap().attach = Some(b); }
    s.get_mut(id).unwrap().skin = Some(Arc::new(skin));
    Ok(())
}
/// Lets another mesh, such as spikes, claws or a wing's skin, bend with a model that already has bones.
pub fn share(s: &mut Scene, id: u64, with: u64) -> R<()> {
    if id == with { return Err("give another model in to".into()); }
    let k = s.get(with).and_then(|o| o.skin.clone()).ok_or("the model in to has no bones yet")?;
    let (a, b) = (s.get(id).ok_or("no such object")?, s.get(with).unwrap());
    if a.soft() { return Err("effects, lights and bones can't bend. Attach them instead".into()); }
    let m = a.mat().inverse() * b.mat();
    if m.is_nan() { return Err("the model is flat in one direction".into()); }
    let grow = b.even() / a.even().max(1e-6);
    let bones = k.bones.iter().map(|b| Bone { a: m.transform_point3(b.a), b: m.transform_point3(b.b), r: b.r * grow, ..*b }).collect();
    let o = s.get_mut(id).unwrap();
    o.skin = Some(Arc::new(Skin { bones }));
    o.attach = Some(with);
    Ok(())
}
impl Scene {
    /// Bones whose model is gone go too, and a model with a bone missing lets the rest go.
    pub fn sweep(&mut self) {
        if !self.objects.iter().any(|o| o.bone.is_some() || o.skin.is_some()) { return; }
        let live: std::collections::HashSet<u64> = self.objects.iter().filter_map(|o| o.skin.as_ref()).flat_map(|k| k.bones.iter().map(|b| b.id)).collect();
        self.objects.retain(|o| o.bone.is_none() || live.contains(&o.id));
    }
}

// ---------------------------------------------------------------- Acting

pub const ACTS: [&str; 10] = ["Walk", "Run", "Trot", "Idle", "Jump", "Fly", "Swim", "Attack", "Wave", "Roar"];
pub struct Act<'a> { pub kind: &'a str, pub from: f32, pub to: f32, pub times: Option<u32>, pub amount: f32, pub distance: f32, pub dir: Vec3 }
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Role { Leg, Arm, Tail, Head, Wing, Jaw, Ear, Body }
fn role(n: &str) -> Role {
    let mut w: Vec<String> = vec![];
    let mut was = ' ';
    for c in n.chars() { if !c.is_alphabetic() { was = ' '; continue; } if was == ' ' || (c.is_uppercase() && was.is_lowercase()) { w.push(String::new()); } w.last_mut().unwrap().extend(c.to_lowercase()); was = c; }
    let has = |l: &[&str]| w.iter().any(|x| l.contains(&x.trim_end_matches('s')) || l.contains(&x.as_str()));
    if has(&["wing", "wingtip", "feather"]) { Role::Wing } else if has(&["tail", "tailtip"]) { Role::Tail }
    else if has(&["leg", "thigh", "shin", "calf", "knee", "foot", "feet", "paw", "hoof", "hock", "ankle", "toe", "foreleg", "hindleg", "metatarsal", "boot", "shoe", "claw"]) { Role::Leg }
    else if has(&["jaw", "mouth"]) { Role::Jaw } else if has(&["ear"]) { Role::Ear }
    else if has(&["arm", "forearm", "hand", "elbow", "wrist", "fist", "finger"]) { Role::Arm } else if has(&["head", "neck", "skull"]) { Role::Head } else { Role::Body }
}
struct Chain { parts: Vec<u64>, at: Vec<Vec3>, tip: Vec3 }
fn sway(t: f32) -> f32 { (t * TAU).sin() }
fn soft(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
/// A value that goes through these points smoothly.
fn through(l: &[(f32, f32)], t: f32) -> f32 { let i = l.partition_point(|x| x.0 <= t); if i == 0 { return l[0].1; } if i == l.len() { return l[i - 1].1; } let (a, b) = (l[i - 1], l[i]); a.1 + (b.1 - a.1) * soft((t - a.0) / (b.0 - a.0)) }

/// Moves a whole body. `top` is a model with bones in it, or the part everything else is attached to.
/// Says when feet land.
pub fn act(s: &mut Scene, top: u64, a: &Act) -> R<Vec<f32>> {
    let kind = *ACTS.iter().find(|k| k.eq_ignore_ascii_case(a.kind)).ok_or_else(|| format!("there is no action called \"{}\". There are: {}", a.kind, ACTS.join(", ")))?;
    let secs = a.to - a.from;
    if secs < 0.2 { return Err("that action has no time to happen in".into()); }
    let fwd = Vec3::new(a.dir.x, a.dir.y, 0.0).normalize_or(-Vec3::Y);
    let side = fwd.cross(Vec3::Z);
    let flat = |v: Vec3| Vec2::new(v.dot(fwd), v.z);
    let skin = s.get(top).and_then(|o| o.skin.clone());
    let list: Vec<u64> = match &skin { Some(k) => k.bones.iter().map(|b| b.id).collect(), None => std::iter::once(top).chain(s.below(&[top])).collect() };
    let list: Vec<u64> = list.into_iter().filter(|i| s.get(*i).is_some_and(|o| o.bone.is_some() || !o.soft())).collect();
    if list.len() < 2 { return Err("this has no parts to move. Give it bones with rig, or attach its legs, arms, head and tail to it first".into()); }
    let roles: HashMap<u64, Role> = list.iter().map(|i| (*i, if *i == top { Role::Body } else { role(&s.get(*i).unwrap().name) })).collect();
    let box_of = |s: &Scene, i: u64| { let o = s.get(i).unwrap(); let mut m = (*o.mesh).clone(); m.transform(o.mat()); m.bounds() };
    // Chains run from the body outward.
    let mut chains: HashMap<Role, Vec<Chain>> = HashMap::new();
    for i in &list {
        let o = s.get(*i).unwrap();
        let r = roles[i];
        if r == Role::Body || o.attach.is_some_and(|p| roles.get(&p) == Some(&r)) { continue; }
        let mut c = vec![*i];
        while c.len() < 12 { let at = *c.last().unwrap(); let Some(n) = list.iter().find(|x| roles[x] == r && s.get(**x).unwrap().attach == Some(at) && !c.contains(x)) else { break }; c.push(*n); }
        chains.entry(r).or_default().push(Chain { parts: c, at: vec![], tip: Vec3::ZERO });
    }
    // Where everything bends. Parts without a joint get one where they meet what they hang from.
    for (r, l) in &mut chains { for c in l { for (n, i) in c.parts.iter().enumerate() {
        let o = s.get(*i).unwrap();
        if o.bone.is_none() && o.joint == Vec3::ZERO {
            let (lo, hi) = box_of(s, *i); let m = (lo + hi) * 0.5;
            let up = o.attach.map(|p| if n > 0 { c.tip } else { let b = box_of(s, p); (b.0 + b.1) * 0.5 }).unwrap_or(m + Vec3::Z);
            let faces = [Vec3::new(m.x, m.y, hi.z), Vec3::new(m.x, m.y, lo.z), Vec3::new(lo.x, m.y, m.z), Vec3::new(hi.x, m.y, m.z), Vec3::new(m.x, lo.y, m.z), Vec3::new(m.x, hi.y, m.z)];
            let at = if *r == Role::Leg { faces[0] } else { *faces.iter().min_by(|a, b| a.distance(up).total_cmp(&b.distance(up))).unwrap() };
            let o = s.get_mut(*i).unwrap();
            o.joint = o.quat().inverse() * (at - o.pos) / o.scale.max(Vec3::splat(1e-6));
        }
        let o = s.get(*i).unwrap();
        let j = joint_at(o);
        c.at.push(j);
        c.tip = match o.bone { Some(b) => j + o.quat() * b, None => { let (lo, hi) = box_of(s, *i); let m = (lo + hi) * 0.5; if *r == Role::Leg { Vec3::new(m.x, m.y, lo.z) } else { m * 2.0 - j } } };
    } } }
    let mut legs = chains.remove(&Role::Leg).unwrap_or_default();
    let none = vec![];
    let (arms, tails, heads, wings) = (chains.get(&Role::Arm).unwrap_or(&none), chains.get(&Role::Tail).unwrap_or(&none), chains.get(&Role::Head).unwrap_or(&none), chains.get(&Role::Wing).unwrap_or(&none));
    let jaws: Vec<u64> = chains.get(&Role::Jaw).into_iter().flatten().map(|c| c.parts[0]).collect();
    let ears: Vec<u64> = chains.get(&Role::Ear).into_iter().flatten().map(|c| c.parts[0]).collect();
    // The part of the body that carries the rest.
    let root = *list.iter().find(|i| roles[i] == Role::Body && s.get(**i).unwrap().attach.is_none_or(|p| !list.contains(&p))).ok_or("one part has to be the body, such as Hips or Body, with the others hanging from it")?;
    let spine: Vec<u64> = list.iter().copied().filter(|i| *i != root && roles[i] == Role::Body && s.get(*i).unwrap().bone.is_some_and(|b| b.length() > 1e-3) && s.get(*i).unwrap().attach == Some(root)).take(1).collect();
    let mid = if legs.is_empty() { Vec3::ZERO } else { legs.iter().map(|l| l.at[0]).sum::<Vec3>() / legs.len() as f32 };
    legs.sort_by(|a, b| b.at[0].dot(fwd).total_cmp(&a.at[0].dot(fwd)));
    let n = legs.len();
    let two = n <= 2;
    let left = |p: Vec3| (p - mid).dot(side) < 0.0;
    let gait = if kind == "Trot" && two { "Run" } else { kind };
    // Each leg: when in the stride it lands, and whether it is a front one.
    let row: Vec<usize> = (0..n).map(|i| if n == 4 { i / 2 } else { legs[..i].iter().filter(|l| left(l.at[0]) == left(legs[i].at[0])).count() }).collect();
    let phase = |i: usize| -> f32 { let l = if left(legs[i].at[0]) { 0.0 } else { 0.5 }; let front = row[i] == 0; match n { 0..=2 => l, 4 => match gait { "Walk" => l + if front { 0.25 } else { 0.0 }, "Run" => l * 0.24 + if front { 0.5 } else { 0.0 }, _ => l + if front { 0.5 } else { 0.0 } }, _ => l + if row[i] % 2 == 1 { 0.5 } else { 0.0 } } };
    let tall = if n > 0 { legs.iter().map(|l| (l.at[0].z - l.tip.z).abs()).sum::<f32>() / n as f32 } else { let (a, b) = s.bounds(&|o| list.contains(&o.id) || o.id == top).unwrap_or((Vec3::ZERO, Vec3::ONE)); (b.z - a.z) * 0.5 }.max(1e-3);
    let amt = a.amount.clamp(0.05, 4.0);
    let steps = matches!(gait, "Walk" | "Run" | "Trot");
    if steps && n == 0 { return Err("nothing here is named as a leg. Name the parts Leg, Thigh, Shin, Foot, Paw and so on, with Left or Right".into()); }
    let (duty, mut stride, lift, want) = match gait { "Run" if two => (0.36, 1.15, 0.34, 0.62), "Run" => (0.32, 1.25, 0.34, 0.5), "Trot" => (0.5, 0.95, 0.24, 0.62), _ => (0.62, if two { 0.78 } else { 0.72 }, 0.15, 1.05) };
    stride *= tall * amt.min(1.3);
    // Bigger bodies step slower.
    let want = want * match gait { "Idle" => 3.6, "Fly" => 0.75, "Swim" => 1.4, "Wave" => 0.55, _ => 1.0 } * if steps || gait == "Fly" { (tall / 0.9).sqrt().clamp(0.7, 1.7) } else { 1.0 };
    let once = matches!(gait, "Jump" | "Attack" | "Roar");
    let mut turns = a.times.unwrap_or_else(|| if once { 1 } else { (secs / want).round().max(1.0) as u32 }).clamp(1, 240);
    if a.distance > 0.0 && steps { let need = a.distance / (stride / duty); if a.times.is_none() { turns = need.round().max(1.0) as u32; } stride = (a.distance / turns as f32 * duty).min(tall * 1.5); }
    let turn = secs / turns as f32;
    // Low enough that no leg has to be longer than it is.
    let reach = |l: &Chain| { let k = l.at.len(); if k < 2 { return (l.tip.z - l.at[0].z).abs(); } let end = if k > 2 { l.at[2] } else { l.tip }; flat(l.at[1] - l.at[0]).length() + flat(end - l.at[1]).length() };
    let end = |l: &Chain| if l.at.len() > 2 { l.at[2] } else { l.tip };
    let mut drop = 0.0f32;
    if steps { for l in legs.iter().filter(|l| l.at.len() > 1) { let h = l.at[0].z - end(l).z; let m = reach(l) * 0.985; let x = stride * 0.5 * if l.at.len() > 2 { 0.86 } else { 1.0 } + (end(l) - l.at[0]).dot(fwd).abs() * 0.5; drop = drop.max(h - (m * m - x * x).max(h * h * 0.5).sqrt()); } drop = drop.clamp(0.0, tall * 0.2); }
    let spin = |d: f32| Quat::from_axis_angle(side, d.to_radians());
    let roll = |d: f32| Quat::from_axis_angle(fwd, d.to_radians());
    let yaw = |d: f32| Quat::from_rotation_z(d.to_radians());

    let (f0, f1) = ((a.from * FPS).round(), (a.to * FPS).round());
    let each = 2.0;
    let q = ((f1 - f0) / each).round().max(4.0) as usize;
    if q > 3600 { return Err("that is too long. Make a shorter piece that loops".into()); }
    let mut new: HashMap<u64, Vec<Key>> = HashMap::new();
    // Carry on from where the body was left.
    let was: HashMap<u64, Key> = list.iter().filter_map(|i| { let o = s.get(*i)?; (o.keys.first()?.f as f32) .lt(&f0).then(|| (*i, sample(&o.keys, f0))) }).collect();
    let pre: HashMap<u64, Key> = was.keys().filter_map(|i| Some((*i, sample(&s.get(*i)?.keys, (f0 - 3.0).max(0.0))))).collect();
    let place = |f: f32| { let o = s.get(root).unwrap(); let p = Pose::rest(o).rot * sample(&o.keys, f).pos; Vec3::new(p.x, p.y, 0.0) };
    // It takes a moment to stop.
    let settle = (secs * 0.45).min(0.55);
    let pace = if was.contains_key(&root) && f0 > 4.0 { (place(f0) - place(f0 - 3.0)) * (FPS / 3.0) } else { Vec3::ZERO };
    let from = if was.contains_key(&root) { place(f0) } else { Vec3::ZERO };
    let base = from + if steps { Vec3::ZERO } else { pace * settle * 0.42 };
    let old = if was.is_empty() || steps { None } else { Some(posed(s, f0, &Default::default())) };
    let start = s.clone();
    let older = old.as_ref().filter(|_| f0 >= 3.0).map(|_| posed(s, f0 - 3.0, &Default::default()));
    // How each foot steps out of its last place: when it starts, where it was, how it was moving and how it was tilted.
    struct Tread { begin: f32, at: Vec3, vel: Vec3, tilt: f32, toe: f32, air: bool }
    let treads: Vec<Option<Tread>> = {
        let at = |o: &HashMap<u64, crate::anim::Pose>, i: u64, p: Vec3| { let w = o.get(&i)?; let r = Pose::rest(start.get(i)?); let d = (w.rot * r.rot.inverse()).normalize(); Some((w.pos + d * (p - r.pos), d)) };
        let mut turn = 0;
        legs.iter().map(|l| {
            let k = l.parts.len();
            let pivot = if k > 3 { l.at[3] } else { l.tip };
            let o = old.as_ref()?;
            let (p, _) = at(o, l.parts[k.min(3) - 1], pivot)?;
            let vel = older.as_ref().and_then(|x| at(x, l.parts[k.min(3) - 1], pivot)).map_or(Vec3::ZERO, |x| (p - x.0) * (FPS / 3.0));
            let lean = |d: Quat| { let d = if d.w < 0.0 { -d } else { d }; d.to_scaled_axis().dot(side).to_degrees() };
            let tilt = if k > 2 { lean(at(o, l.parts[2], pivot)?.1) } else { 0.0 };
            let toe = if k > 3 { lean(at(o, l.parts[3], pivot)?.1) - tilt } else { 0.0 };
            // A foot in the air finishes its step first. The others wait their turn.
            let air = p.z - pivot.z > tall * 0.025;
            let begin = if air { 0.0 } else { turn += 1; settle * 0.38 * turn as f32 / n as f32 };
            Some(Tread { begin, at: p, vel: if air { vel } else { Vec3::ZERO }, tilt, toe, air })
        }).collect()
    };
    let on_leg: std::collections::HashSet<u64> = if steps { Default::default() } else { legs.iter().flat_map(|l| l.parts.iter().copied()).collect() };
    // Eases out of what came before.
    let ease = |i: u64, mut k: Key| -> Key {
        let Some(w) = was.get(&i).filter(|_| !on_leg.contains(&i)) else { return k };
        let t = (k.f as f32 - f0) / FPS / settle;
        if t >= 1.0 { return k; }
        let e = soft(t);
        if i == root && !steps {
            let back = Pose::rest(s.get(root).unwrap()).rot.inverse();
            let (p, z) = (w.pos, back * (pace * settle));
            k.pos = p.lerp(k.pos, e) + z * (t * (1.0 - t) * (1.0 - t));
        } else { k.pos = w.pos.lerp(k.pos, e); }
        k.rot = if w.rot.dot(k.rot) < 0.0 { (-w.rot).slerp(k.rot, e) } else { w.rot.slerp(k.rot, e) };
        // What was turning keeps turning for a moment.
        if let Some(b) = pre.get(&i).filter(|_| f0 >= 3.0) {
            let d = w.rot * b.rot.inverse();
            let d = if d.w < 0.0 { -d } else { d }.to_scaled_axis() * (FPS / 3.0 * settle);
            k.rot = (Quat::from_scaled_axis(d.clamp_length_max(1.5) * (t * (1.0 - t) * (1.0 - t))) * k.rot).normalize();
        }
        k
    };
    let mut work = s.clone();
    work.unpose();
    for i in &list { work.get_mut(*i).unwrap().keys.clear(); }
    if let Some(o) = work.get_mut(top) { o.keys.clear(); }
    for step in 0..=q {
        let f = f0 + (f1 - f0) * step as f32 / q as f32;
        let t = step as f32 / q as f32 * turns as f32;
        // A loop ends exactly as it began.
        let u = if step == q { if once { 1.0 } else { 0.0 } } else { t.fract() };
        let along = if a.distance > 0.0 { fwd * (a.distance * step as f32 / q as f32) } else { Vec3::ZERO } + base;
        let mut put: HashMap<u64, (Vec3, Quat)> = HashMap::new();
        let set = |put: &mut HashMap<u64, (Vec3, Quat)>, c: &[u64], g: &dyn Fn(usize) -> Quat| for (i, p) in c.iter().enumerate() { put.insert(*p, (Vec3::ZERO, g(i))); };
        // Body.
        let up = Vec3::Z * tall;
        let mut shift = Vec3::Z * -drop;
        let turned;
        let mut air = 0.0;
        let mut grip = 1.0f32;
        match gait {
            "Walk" => { shift += up * 0.022 * amt * -(u * 2.0 * TAU + if two { 0.4 } else { 0.9 }).cos(); if two { shift += side * (tall * -0.035 * sway(u + 0.02)); turned = yaw(-6.0 * amt * (u * TAU).cos()) * roll(2.5 * sway(u + 0.02)) * spin(-3.0); } else { shift += side * (tall * 0.02 * sway(u + 0.1)); turned = roll(2.2 * sway(u + 0.1)) * spin(1.2 * sway(u * 2.0 + 0.1)) * yaw(1.6 * sway(u)); } }
            "Run" if two => { shift += up * 0.06 * amt * (u * 2.0 * TAU - duty * TAU).cos() * -1.0; turned = yaw(-9.0 * amt * (u * TAU).cos()) * spin(-13.0); }
            "Run" => { shift += up * (0.1 * amt * sway(u + 0.62) - 0.02); turned = spin(6.5 * amt * sway(u + 0.88)); }
            "Trot" => { shift += up * 0.045 * amt * -(u * 2.0 * TAU - 0.8).cos(); turned = spin(0.8 * sway(u * 2.0)) * yaw(1.2 * sway(u)); }
            "Idle" | "Wave" => { let b = if gait == "Wave" { step as f32 / q as f32 * (secs / 3.6).round().max(1.0) } else { u }; shift += up * -0.014 * amt * (1.0 - (b * TAU).cos()) + side * (tall * 0.012 * sway(b)); turned = roll(0.7 * sway(b)); }
            "Jump" => { let h = tall * 0.9 * amt; let v = ((u - 0.34) / 0.38).clamp(0.0, 1.0); air = 4.0 * v * (1.0 - v); shift = up * through(&[(0.0, 0.0), (0.2, -0.3), (0.34, 0.03), (0.72, 0.0), (0.82, -0.26), (1.0, 0.0)], u) + Vec3::Z * h * air; turned = spin(through(&[(0.0, 0.0), (0.2, -9.0), (0.36, 10.0), (0.6, 0.0), (0.74, -7.0), (0.84, -8.0), (1.0, 0.0)], u)); }
            "Fly" => { shift = up * (if n > 0 { 0.6 } else { 0.0 } + 0.09 * amt * sway(u + 0.42)); turned = spin(-6.0 + 3.0 * sway(u + 0.2)); grip = 0.0; }
            "Swim" => { shift = up * 0.03 * sway(u); turned = yaw(5.0 * amt * sway(u)); grip = 0.0; }
            "Attack" => { shift = fwd * (tall * amt * through(&[(0.0, 0.0), (0.32, -0.28), (0.46, 0.5), (0.62, 0.42), (1.0, 0.0)], u)) + up * through(&[(0.0, 0.0), (0.32, -0.16), (0.46, -0.05), (0.62, -0.08), (1.0, 0.0)], u); turned = spin(through(&[(0.0, 0.0), (0.32, 7.0), (0.46, -9.0), (0.62, -7.0), (1.0, 0.0)], u)) * if two { yaw(through(&[(0.0, 0.0), (0.32, -22.0), (0.46, 24.0), (0.62, 18.0), (1.0, 0.0)], u)) } else { Quat::IDENTITY }; }
            _ => { let h = through(&[(0.0, 0.0), (0.22, -0.4), (0.4, 1.0), (0.8, 1.0), (1.0, 0.0)], u); shift = up * -0.07 * h.abs() - fwd * (tall * 0.08 * h); turned = spin(if two { 6.0 } else { 5.0 } * h); }
        }
        let go = if gait == "Jump" { fwd * (a.distance * soft((u - 0.34) / 0.38) / turns as f32 + a.distance * (t.floor().min(turns as f32 - 1.0)) / turns as f32) + base } else { along };
        put.insert(root, (shift + go, turned));
        // Chest against the hips on two legs, and the back folding and stretching in a gallop.
        for c in &spine { put.insert(*c, (Vec3::ZERO, match gait { "Walk" if two => yaw(11.0 * amt * (u * TAU).cos()) * roll(-2.5 * sway(u + 0.02)), "Run" if two => yaw(18.0 * amt * (u * TAU).cos()), "Run" => spin(-11.0 * amt * sway(u + 0.88)), "Trot" => yaw(-2.0 * sway(u)), "Idle" => spin(0.9 * (1.0 - (u * TAU).cos())), "Roar" => spin(6.0 * through(&[(0.0, 0.0), (0.22, -0.6), (0.4, 1.0), (0.8, 1.0), (1.0, 0.0)], u)), "Swim" => yaw(-7.0 * amt * sway(u - 0.12)), _ => Quat::IDENTITY })); }
        // The head stays level while the body moves under it.
        let pitch = { let v = turned * fwd; v.z.atan2(v.dot(fwd)).to_degrees() };
        for c in heads { let k = c.parts.len() as f32; let g = |i: usize| { let lag = i as f32 * 0.05; match gait {
            "Walk" => spin((-pitch + 3.2 * amt * sway(u * 2.0 - 0.05 - lag)) / k) * yaw(if two { -4.0 * (u * TAU).cos() / k } else { 1.5 * sway(u - lag) / k }), "Run" | "Trot" => spin((-pitch * 0.85 + 4.0 * amt * sway(u * if two { 2.0 } else { 1.0 } + 0.3 - lag)) / k),
            "Idle" => yaw(through(&[(0.0, 0.0), (0.12, 0.0), (0.24, 17.0), (0.46, 15.0), (0.6, -13.0), (0.82, -11.0), (0.94, 0.0), (1.0, 0.0)], u) * amt / k) * spin(1.6 * sway(u - lag)),
            "Attack" => spin(through(&[(0.0, 0.0), (0.32, 24.0), (0.46, -22.0), (0.62, -12.0), (1.0, 0.0)], (u - lag * 0.4).max(0.0)) / k), "Roar" => { let h = through(&[(0.0, 0.0), (0.22, -20.0), (0.4, 34.0), (0.8, 31.0), (1.0, 0.0)], (u - lag * 0.4).max(0.0)); spin(h * amt / k) * yaw(if (0.4..0.8).contains(&u) { 2.2 * (u * 60.0).sin() } else { 0.0 }) }
            "Jump" => spin(-pitch * 0.8 / k), "Fly" => spin((-pitch + 2.0 * sway(u + 0.6)) / k), "Swim" => yaw(-5.0 * sway(u + 0.05) / k), _ => Quat::IDENTITY } }; set(&mut put, &c.parts, &g); }
        let gape = match gait { "Roar" => through(&[(0.0, 0.0), (0.24, 4.0), (0.38, 30.0), (0.8, 27.0), (0.95, 0.0), (1.0, 0.0)], u), "Attack" => through(&[(0.0, 0.0), (0.28, 26.0), (0.42, 28.0), (0.48, 0.0), (1.0, 0.0)], u), "Run" => 6.0 + 3.0 * sway(u), "Idle" => 1.5 * (1.0 - (u * TAU).cos()), _ => 0.0 };
        for j in &jaws { put.insert(*j, (Vec3::ZERO, spin(-gape))); }
        for e in &ears { put.insert(*e, (Vec3::ZERO, spin(match gait { "Walk" | "Trot" => 4.0 * sway(u * 2.0 - 0.2), "Run" => 14.0 + 5.0 * sway(u - 0.2), "Roar" | "Attack" => 18.0 * (u * PI).sin(), _ => through(&[(0.0, 0.0), (0.7, 0.0), (0.73, 14.0), (0.77, 0.0), (1.0, 0.0)], u) }))); }
        for c in tails { let k = c.parts.len() as f32; let g = |i: usize| { let l = i as f32; let w = (0.6 + l / k) * amt; match gait {
            "Walk" => yaw(6.5 * w * sway(u - l * 0.11)) * spin(-1.6 * w * sway(u * 2.0 - l * 0.12)), "Run" | "Trot" => yaw(3.0 * w * sway(u - l * 0.12)) * spin(7.0 * w * sway(u - l * 0.12)), "Swim" => yaw(17.0 * w * sway(u - 0.15 - l * 0.13)),
            "Fly" => spin(-5.0 * w * sway(u + 0.3 - l * 0.12)), "Jump" => spin(through(&[(0.0, 0.0), (0.2, 9.0), (0.4, -14.0), (0.75, 12.0), (1.0, 0.0)], (u - l * 0.03).max(0.0)) * w), "Attack" | "Roar" => spin(-9.0 * w * (u * PI).sin().max(0.0)) * yaw(4.0 * w * (sway(u * 2.0 - l * 0.12) - sway(-l * 0.12)) * (u * PI).sin()), _ => yaw(8.0 * w * sway(u - l * 0.1)) } }; set(&mut put, &c.parts, &g); }
        for c in wings { let out = if left(c.at[0]) { -1.0 } else { 1.0 }; let k = c.parts.len() as f32; let g = |i: usize| { let l = i as f32; match gait { "Fly" => roll(-out * (34.0 / k.sqrt() * amt * sway(u + 0.25 - l * 0.13) + 5.0)) * spin(-7.0 * sway(u - l * 0.1)), "Roar" => roll(-out * 26.0 / k * (u * PI).sin().max(0.0)), "Jump" => roll(-out * 30.0 / k * (u * PI).sin().max(0.0)), "Swim" => roll(-out * 9.0 * sway(u - l * 0.1)), _ => roll(-out * 2.5 * sway(u * if steps { 2.0 } else { 1.0 } - l * 0.1)) } }; set(&mut put, &c.parts, &g); }
        for c in arms { let l = left(c.at[0]); let out = if l { -1.0 } else { 1.0 };
            let hang = { let d = (c.tip - c.at[0]).normalize_or(-Vec3::Z); if d.z > -0.75 && !matches!(gait, "Fly" | "Swim") { Quat::from_rotation_arc(d, (side * out * 0.16 - Vec3::Z).normalize()) } else { Quat::IDENTITY } };
            let w = u + if l { 0.0 } else { 0.5 };
            // Opposite to the leg on its side, which is furthest forward as it lands.
            let (a0, a1) = match gait { "Walk" => (-23.0 * amt * (w * TAU).cos(), 12.0 - 9.0 * amt * (w * TAU - 0.5).cos()), "Run" => (-42.0 * amt * (w * TAU).cos() - 8.0, 82.0 - 16.0 * (w * TAU).cos()), "Jump" => (through(&[(0.0, 0.0), (0.2, -48.0), (0.4, 130.0), (0.7, 60.0), (0.84, -12.0), (1.0, 0.0)], u), 18.0), "Attack" if !l => (through(&[(0.0, 0.0), (0.32, 158.0), (0.46, 48.0), (0.62, 30.0), (1.0, 0.0)], u), through(&[(0.0, 8.0), (0.32, 62.0), (0.46, 6.0), (1.0, 8.0)], u)), "Attack" => (through(&[(0.0, 0.0), (0.32, 24.0), (0.46, -30.0), (1.0, 0.0)], u), 38.0), "Roar" => (-16.0 * (u * PI).sin(), 40.0 * (u * PI).sin()), "Swim" => (0.0, 0.0), _ => (1.5 * sway(w), 7.0) };
            let raise = match gait { "Wave" if !l || arms.len() == 1 => { let e = step as f32 / q as f32 * secs; soft(e / 0.4) * soft((secs - e) / 0.4) } _ => 0.0 };
            let g = |i: usize| if raise > 0.0 { let r = if i == 0 { roll(-out * 142.0 * raise) } else if i == 1 { roll(-out * (24.0 + 26.0 * sway(u)) * raise) } else { roll(-out * 12.0 * sway(u - 0.12) * raise) }; if i == 0 { r * hang } else { r } } else if gait == "Roar" && i == 0 { roll(-out * 32.0 * (u * PI).sin().max(0.0)) * spin(a0) * hang } else { match i { 0 => spin(a0) * hang, 1 => spin(a1), _ => Quat::IDENTITY } };
            set(&mut put, &c.parts, &g); }
        // Pose the body, then reach for the ground with each leg.
        for (i, (p, r)) in &put { let o = work.get_mut(*i).unwrap(); o.keys = vec![ease(*i, key(f, o, *p, *r))]; }
        let now = posed(&work, f, &Default::default());
        for (i, l) in legs.iter().enumerate() {
            let p0 = work.get(l.parts[0]).unwrap().attach.filter(|p| now.contains_key(p));
            let (hip, held) = match p0 { Some(p) => { let (r, w) = (Pose::rest(work.get(p).unwrap()), now[&p]); let d = (w.rot * r.rot.inverse()).normalize(); (w.pos + d * (l.at[0] - r.pos), d) } None => (l.at[0] + shift + go, Quat::IDENTITY) };
            let w = (u + 1.0 - phase(i).fract()).fract();
            let k = l.parts.len();
            // Where the foot is in its step: along the ground, off the ground, and its tilt.
            let (x, z, tilt) = if steps {
                let h = lift * tall * amt.min(1.4);
                if w < duty { let v = w / duty; (stride * (0.5 - v), 0.0, if k > 2 { through(&[(0.0, 9.0), (0.14, 0.0), (0.68, 0.0), (1.0, -34.0)], v) } else { 0.0 }) }
                else { let v = (w - duty) / (1.0 - duty); 
                    // Leaves and meets the ground at the ground's own speed, so it neither skids nor stops dead.
                    let m = -(1.0 - duty) / duty * 0.85; let (v2, v3) = (v * v, v * v * v);
                    let e = (3.0 * v2 - 2.0 * v3) - 0.5 + m * (v3 - 2.0 * v2 + v) + m * (v3 - v2);
                    (stride * e, h * (PI * v.powf(0.86)).sin().max(0.0).powf(1.25), through(&[(0.0, -34.0), (0.35, if two { -44.0 } else { -58.0 }), (0.85, 12.0), (1.0, 9.0)], v)) }
            } else if gait == "Jump" { (0.0, 0.0, through(&[(0.0, 0.0), (0.24, 0.0), (0.36, -48.0), (0.6, -20.0), (0.72, 0.0), (1.0, 0.0)], u)) } else { (0.0, 0.0, 0.0) };
            let body = along * if gait == "Jump" { 0.0 } else { 1.0 };
            let pivot = if k > 3 { l.at[3] } else { l.tip };
            let ground = pivot + body + fwd * x + Vec3::Z * z;
            let ground = if gait == "Jump" { pivot + go + Vec3::Z * (Vec3::Z * tall * 0.9 * amt * air).z + Vec3::Z * tall * 0.24 * air } else { ground };
            // Legs in the air trail behind instead.
            let trail = pivot + (hip - l.at[0]) + fwd * tall * -0.55 + up * if two { 0.12 } else { 0.42 } + fwd * (tall * 0.05 * sway(u + 0.1));
            let ground = trail.lerp(ground, grip);
            let mut tilt = tilt * grip - 55.0 * (1.0 - grip);
            // One last step to stand square, a foot at a time.
            let mut ground = ground;
            let mut curl = None;
            if let Some(p) = &treads[i] {
                let v = (((f - f0) / FPS - p.begin) / (settle * 0.62)).clamp(0.0, 1.0);
                if v < 1.0 {
                    let far = Vec3::new(p.at.x - ground.x, p.at.y - ground.y, 0.0).length();
                    let hop = (far * 0.3).min(tall * 0.16) * if p.air { 0.35 } else { 1.0 };
                    let e = soft(v);
                    ground = p.at.lerp(ground, e) + Vec3::Z * hop * (PI * v).sin() + p.vel * (settle * 0.62 * v * (1.0 - v) * (1.0 - v));
                    ground.z = ground.z.max(pivot.z.min(p.at.z));
                    tilt = p.tilt + (tilt - p.tilt) * e - 26.0 * (hop / (tall * 0.16)) * (PI * v).sin();
                    curl = Some(p.toe * (1.0 - e));
                }
            }
            if k == 1 { let (d0, d) = (flat(l.tip - l.at[0]), flat(ground - hip)); let r = Quat::from_axis_angle(side, turn_of(d0, d)); put.insert(l.parts[0], (Vec3::ZERO, held.inverse() * r)); continue; }
            let foot = if k > 2 { ground + spin(tilt) * (l.at[2] - pivot) } else { ground };
            let (u0, l0) = (flat(l.at[1] - l.at[0]), flat(end(l) - l.at[1]));
            let (a1, a2) = (u0.length().max(1e-5), l0.length().max(1e-5));
            let d = flat(foot - hip);
            let len = d.length().clamp((a1 - a2).abs() * 1.02 + 1e-5, (a1 + a2) * 0.9995);
            let bent = flat(end(l) - l.at[0]).perp_dot(u0) / (a1 * a2).max(1e-9);
            let bend = if bent.abs() > 0.02 { bent.signum() } else if !two && row[i] == 0 { -1.0 } else { 1.0 };
            let at = d.y.atan2(d.x) + bend * ((a1 * a1 + len * len - a2 * a2) / (2.0 * a1 * len)).clamp(-1.0, 1.0).acos();
            let knee = Vec2::from_angle(at) * a1;
            let (r1, r2) = (turn_of(u0, knee), turn_of(l0, d.normalize_or(-Vec2::Y) * len - knee));
            let ax = |r: f32| Quat::from_axis_angle(side, r);
            put.insert(l.parts[0], (Vec3::ZERO, held.inverse() * ax(r1)));
            put.insert(l.parts[1], (Vec3::ZERO, ax(r1).inverse() * ax(r2)));
            if k > 2 { put.insert(l.parts[2], (Vec3::ZERO, ax(r2).inverse() * spin(tilt))); }
            if k > 3 { let toe = curl.unwrap_or(if steps && w >= duty { -48.0 * (PI * (w - duty) / (1.0 - duty)).sin() } else { 0.0 }); put.insert(l.parts[3], (Vec3::ZERO, spin(tilt).inverse() * spin(toe * grip - 60.0 * (1.0 - grip)))); }
        }
        for (i, (p, r)) in put { let k = ease(i, key(f, work.get(i).unwrap(), p, r)); new.entry(i).or_default().push(k); }
    }
    for (i, l) in new {
        let k = &mut s.get_mut(i).unwrap().keys;
        k.retain(|k| (k.f as f32) < f0 || k.f as f32 > f1);
        k.extend(l);
        k.sort_by_key(|k| k.f); k.dedup_by_key(|k| k.f);
    }
    s.clip.length = s.clip.length.max(f1 as u32);
    let mut land: Vec<f32> = if steps { (0..n).flat_map(|i| (0..turns).map(move |t| (i, t))).map(|(i, t)| a.from + (t as f32 + phase(i).fract()) * turn).collect() } else if gait == "Jump" { (0..turns).map(|t| a.from + (t as f32 + 0.72) * turn).collect() } else { vec![] };
    for (p, l) in treads.iter().zip(&legs) { let Some(p) = p else { continue }; let to = if l.parts.len() > 3 { l.at[3] } else { l.tip } + base; if p.air || Vec3::new(p.at.x - to.x, p.at.y - to.y, 0.0).length() > tall * 0.08 { land.push(a.from + p.begin + settle * 0.62); } }
    land.sort_by(f32::total_cmp); land.dedup_by(|a, b| *a - *b < 0.03);
    Ok(land.into_iter().map(|t| (t * 100.0).round() / 100.0).collect())
}
/// The turn from one flat direction to another, the short way.
fn turn_of(a: Vec2, b: Vec2) -> f32 { let r = b.y.atan2(b.x) - a.y.atan2(a.x); (r + PI).rem_euclid(TAU) - PI }
fn key(f: f32, o: &Object, p: Vec3, q: Quat) -> Key { let r = o.quat(); Key { f: f.round() as u32, pos: r.inverse() * p, rot: (r.inverse() * q * r).normalize(), scale: Vec3::ONE, ease: Ease::Linear, dir: Dir::InOut } }

#[cfg(test)]
mod t {
    use super::*;
    use crate::forge::*;
    fn dog() -> (Scene, u64) {
        let limb = |a: [f32; 3], b: [f32; 3], r: f32| Blob { form: Form::Limb, at: a.into(), to: Some(b.into()), radius: r, ..Default::default() };
        let mut l = vec![limb([0.0, 0.7, 1.0], [0.0, -0.6, 1.0], 0.25), limb([0.0, -0.6, 1.1], [0.0, -1.1, 1.5], 0.15)];
        let mut b = vec![("Hips", [0.0, 0.7, 1.0], [0.0, 0.1, 1.0]), ("Chest", [0.0, 0.1, 1.0], [0.0, -0.6, 1.0]), ("Head", [0.0, -0.6, 1.1], [0.0, -1.1, 1.5])];
        for (n, x) in [("Left", 0.2), ("Right", -0.2)] { for (m, y, k) in [("Front", -0.5, 0.06), ("Back", 0.6, -0.08)] {
            let names: [&'static str; 3] = [Box::leak(format!("{m} thigh {n}").into_boxed_str()), Box::leak(format!("{m} shin {n}").into_boxed_str()), Box::leak(format!("{m} paw {n}").into_boxed_str())];
            for (n, a, c) in [(names[0], [x, y, 0.9], [x, y + k, 0.5]), (names[1], [x, y + k, 0.5], [x, y, 0.1]), (names[2], [x, y, 0.1], [x, y - 0.12, 0.03])] { l.push(limb(a, c, 0.06)); b.push((n, a, c)); }
        } }
        let (m, _) = sculpt(&l, 0.05, 60, 0.0, 1.0, 1, &Coat { base: "#888888".into(), ..Default::default() }).unwrap();
        let mut s = Scene::default();
        let o = Object::new("Dog", m); let id = o.id; s.objects.push(o);
        rig(&mut s, id, &b.iter().map(|(n, a, c)| BoneIn { name: n.to_string(), from: (*a).into(), to: (*c).into(), parent: None, thickness: None }).collect::<Vec<_>>()).unwrap();
        (s, id)
    }
    #[test]
    fn feet_stay_put_and_loops_close() {
        for kind in ["Walk", "Trot", "Run"] {
            let (mut s, id) = dog();
            act(&mut s, id, &Act { kind, from: 0.0, to: 4.0, times: None, amount: 1.0, distance: 8.0, dir: Vec3::ZERO }).unwrap();
            let paw = s.objects.iter().find(|o| o.name == "Front paw Left").unwrap().id;
            let tip = |s: &Scene, f: f32| { let p = posed(s, f, &Default::default())[&paw]; p.pos + p.rot * Vec3::new(0.0, -0.12, -0.07) };
            let l: Vec<Vec3> = (0..240).map(|f| tip(&s, f as f32)).collect();
            assert!(l.iter().all(|p| p.z > -0.03), "{kind} sinks {:?}", l.iter().map(|p| p.z).fold(9.0, f32::min));
            // While it is down it doesn't slide.
            let still = l.windows(2).filter(|w| w[0].z < 0.045 && w[1].z < 0.045).map(|w| (w[1].y - w[0].y).abs()).collect::<Vec<_>>();
            assert!(still.len() > 40, "{kind} {}", still.len());
            let slid = still.iter().filter(|d| **d > 0.012).count();
            assert!(slid * 6 < still.len(), "{kind} slides {slid} of {}", still.len());
            assert!(l.iter().any(|p| p.z > 0.12) && (l[0].y - l[239].y) > 7.0, "{kind}");
        }
        for kind in ACTS {
            let (mut s, id) = dog();
            act(&mut s, id, &Act { kind, from: 0.0, to: 2.0, times: None, amount: 1.0, distance: 0.0, dir: Vec3::ZERO }).unwrap();
            assert!(s.animated());
            for o in s.objects.iter().filter(|o| !o.keys.is_empty()) { let (a, b) = (o.keys[0], *o.keys.last().unwrap()); assert!(a.pos.distance(b.pos) < 0.02 && a.rot.dot(b.rot).abs() > 0.999, "{kind} {}", o.name); assert!(o.keys.iter().all(|k| k.rot.is_finite() && k.pos.is_finite())); }
        }
    }
    #[test]
    fn skin_follows_bones_and_only_its_own() {
        let (s, id) = dog();
        let mut e = crate::editor::Editor::new(s);
        let k = e.scene.objects.iter().find(|o| o.name == "Front shin Left").unwrap().id;
        e.scene.get_mut(k).unwrap().keys = vec![Key { rot: Quat::from_rotation_x(1.2), ..Default::default() }];
        let still = e.frame().objs[0].geo.clone().unwrap();
        e.enter_anim();
        let moved = e.frame().objs[0].geo.clone().unwrap();
        let (mut near, mut far) = (0.0f32, 0.0f32);
        for (a, b) in still.tri.chunks(9).zip(moved.tri.chunks(9)) { let d = Vec3::from_slice(a).distance(Vec3::from_slice(b)); if a[0] > 0.1 && a[1] < 0.0 && a[2] < 0.2 { near = near.max(d); } if a[0] < -0.05 || a[1] > 0.3 { far = far.max(d); } }
        assert!(near > 0.2 && far < 0.01, "{near} {far}");
        // Saved, copied and deleted together.
        let p = std::env::temp_dir().join(format!("rig-{}.real", new_id()));
        e.scene.save(&p).unwrap(); let b = Scene::load(&p).unwrap(); std::fs::remove_file(&p).unwrap();
        assert_eq!(b.get(id).unwrap().skin, e.scene.get(id).unwrap().skin);
        let n = e.scene.objects.len();
        e.leave_anim(); e.sel = vec![id]; e.duplicate();
        assert_eq!(e.scene.objects.len(), n * 2);
        let c = e.scene.get(*e.sel.last().unwrap()).unwrap().skin.clone().unwrap();
        assert!(c.bones.iter().all(|b| e.scene.get(b.id).is_some()) && c.bones[0].id != b.get(id).unwrap().skin.as_ref().unwrap().bones[0].id);
        e.sel.truncate(1); e.sel = vec![id]; e.delete_objects();
        assert_eq!(e.scene.objects.len(), n);
    }
}
