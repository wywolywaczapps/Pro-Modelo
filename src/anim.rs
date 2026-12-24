//! Animation: keyframes on objects, parts attached to parts, and playing it all back.
//!
//! A key stores how far an object is from its rest pose, along the rest pose's own axes, so a model can be moved or
//! edited afterwards and its animation comes along. While the animator is open, objects show the posed transform and
//! `Object::rest` holds the real one.
use crate::{editor::*, scene::*};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const FPS: f32 = 60.0;
/// Two minutes.
pub const MAX: u32 = 7200;

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Ease { Linear, #[default] Sine, Quad, Cubic, Expo, Back, Bounce, Elastic, Hold }
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Dir { In, Out, #[default] InOut }
impl Ease {
    pub const ALL: [Ease; 9] = [Ease::Linear, Ease::Sine, Ease::Quad, Ease::Cubic, Ease::Expo, Ease::Back, Ease::Bounce, Ease::Elastic, Ease::Hold];
    fn enter(self, t: f32) -> f32 {
        use std::f32::consts::{FRAC_PI_2, TAU};
        match self {
            Ease::Linear => t, Ease::Hold => 0.0, Ease::Sine => 1.0 - (t * FRAC_PI_2).cos(), Ease::Quad => t * t, Ease::Cubic => t * t * t,
            Ease::Expo => if t <= 0.0 { 0.0 } else { 2f32.powf(10.0 * t - 10.0) },
            Ease::Back => t * t * (2.70158 * t - 1.70158),
            Ease::Elastic => if t <= 0.0 || t >= 1.0 { t } else { -2f32.powf(10.0 * t - 10.0) * ((t * 10.0 - 10.75) * TAU / 3.0).sin() },
            Ease::Bounce => { let x = 1.0 - t; let k = 7.5625; 1.0 - if x < 1.0 / 2.75 { k * x * x } else if x < 2.0 / 2.75 { let x = x - 1.5 / 2.75; k * x * x + 0.75 } else if x < 2.5 / 2.75 { let x = x - 2.25 / 2.75; k * x * x + 0.9375 } else { let x = x - 2.625 / 2.75; k * x * x + 0.984375 } }
        }
    }
    pub fn at(self, d: Dir, t: f32) -> f32 {
        if self == Ease::Hold { return if t >= 1.0 { 1.0 } else { 0.0 }; }
        match d { Dir::In => self.enter(t), Dir::Out => 1.0 - self.enter(1.0 - t), Dir::InOut => if t < 0.5 { self.enter(t * 2.0) * 0.5 } else { 1.0 - self.enter(2.0 - t * 2.0) * 0.5 } }
    }
}

/// `ease` shapes the way from this key to the next one.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Key { pub f: u32, pub pos: Vec3, pub rot: Quat, pub scale: Vec3, #[serde(default)] pub ease: Ease, #[serde(default)] pub dir: Dir }
impl Default for Key { fn default() -> Self { Key { f: 0, pos: Vec3::ZERO, rot: Quat::IDENTITY, scale: Vec3::ONE, ease: Ease::Sine, dir: Dir::InOut } } }

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Clip { pub length: u32, pub looped: bool }
impl Default for Clip { fn default() -> Self { Clip { length: 120, looped: true } } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose { pub pos: Vec3, pub rot: Quat, pub scale: Vec3 }
impl Pose {
    pub fn of(o: &Object) -> Pose { Pose { pos: o.pos, rot: o.quat(), scale: o.scale } }
    pub fn rest(o: &Object) -> Pose { o.rest.unwrap_or_else(|| Pose::of(o)) }
    pub fn put(self, o: &mut Object) {
        // Leave the typed angles alone unless the pose really differs.
        if o.quat().dot(self.rot).abs() < 1.0 - 1e-7 { o.set_quat(self.rot); }
        (o.pos, o.scale) = (self.pos, self.scale);
    }
    /// Carry `p` along with something that went from `a` to `self`. Size is not passed on.
    fn carry(self, a: Pose, p: Pose) -> Pose { let q = (self.rot * a.rot.inverse()).normalize(); Pose { pos: self.pos + q * (p.pos - a.pos), rot: (q * p.rot).normalize(), scale: p.scale } }
}

pub fn sample(k: &[Key], f: f32) -> Key {
    let Some(first) = k.first() else { return Key::default() };
    let i = k.partition_point(|x| x.f as f32 <= f);
    if i == 0 { return *first; }
    let a = k[i - 1];
    let Some(b) = k.get(i) else { return a };
    let t = a.ease.at(a.dir, (f - a.f as f32) / (b.f - a.f) as f32);
    let q = if a.rot.dot(b.rot) < 0.0 { -b.rot } else { b.rot };
    // Slerp only covers 0 to 1, and some easings overshoot.
    let (ax, an) = (a.rot.inverse() * q).normalize().to_axis_angle();
    Key { f: f as u32, pos: a.pos + (b.pos - a.pos) * t, rot: (a.rot * Quat::from_axis_angle(ax, an * t)).normalize(), scale: a.scale + (b.scale - a.scale) * t, ..a }
}
pub fn put_key(l: &mut Vec<Key>, k: Key) { match l.binary_search_by_key(&k.f, |x| x.f) { Ok(i) => l[i] = k, Err(i) => l.insert(i, k) } }

/// Where every object is at a moment. Those in `fixed` stay where they are now, and what is attached to them follows.
pub fn posed(s: &Scene, f: f32, fixed: &HashSet<u64>) -> HashMap<u64, Pose> {
    fn go(by: &HashMap<u64, &Object>, f: f32, fixed: &HashSet<u64>, out: &mut HashMap<u64, Pose>, id: u64, depth: u32) -> Option<Pose> {
        if let Some(p) = out.get(&id) { return Some(*p); }
        let o = *by.get(&id)?;
        let r = Pose::rest(o);
        let p = if fixed.contains(&id) { Pose::of(o) } else {
            let k = sample(&o.keys, f);
            let j = o.joint * r.scale;
            let own = if o.keys.is_empty() { r } else { Pose { pos: r.pos + r.rot * (j + k.pos - k.rot * (k.scale * j)), rot: (r.rot * k.rot).normalize(), scale: r.scale * k.scale } };
            match o.attach.filter(|_| depth < 64).and_then(|a| Some((go(by, f, fixed, out, a, depth + 1)?, Pose::rest(by[&a])))) { Some((p, pr)) => p.carry(pr, own), None => own }
        };
        out.insert(id, p);
        Some(p)
    }
    let by: HashMap<u64, &Object> = s.objects.iter().map(|o| (o.id, o)).collect();
    let mut out = HashMap::new();
    for o in &s.objects { go(&by, f, fixed, &mut out, o.id, 0); }
    out
}
/// The key that would put `o` where it is now.
fn key_for(s: &Scene, o: &Object, at: &HashMap<u64, Pose>) -> Key {
    let (r, now) = (Pose::rest(o), Pose::of(o));
    let now = match o.attach.and_then(|a| Some((*at.get(&a)?, Pose::rest(s.get(a)?)))) { Some((p, pr)) => pr.carry(p, now), None => now };
    let back = r.rot.inverse();
    let div = |a: f32, b: f32| if b.abs() > 1e-9 { a / b } else { 1.0 };
    let (rot, scale) = ((back * now.rot).normalize(), Vec3::new(div(now.scale.x, r.scale.x), div(now.scale.y, r.scale.y), div(now.scale.z, r.scale.z)));
    let j = o.joint * r.scale;
    Key { pos: back * (now.pos - r.pos) - j + rot * (scale * j), rot, scale, ..Default::default() }
}

impl Scene {
    pub fn animated(&self) -> bool { self.objects.iter().any(|o| !o.keys.is_empty()) }
    /// The scene with nothing posed, for saving and exporting.
    pub fn resting(&self) -> Scene { let mut s = self.clone(); s.unpose(); s }
    pub fn unpose(&mut self) { for o in &mut self.objects { if let Some(r) = o.rest.take() { r.put(o); } } }
    pub fn under(&self, id: u64, top: u64) -> bool { let mut i = Some(id); for _ in 0..200 { match i { Some(x) if x == top => return true, Some(x) => i = self.get(x).and_then(|o| o.attach), None => return false } } true }
    /// Everything attached to any of these, directly or not.
    pub fn below(&self, ids: &[u64]) -> Vec<u64> { self.objects.iter().filter(|o| !ids.contains(&o.id) && o.attach.is_some() && ids.iter().any(|t| self.under(o.id, *t))).map(|o| o.id).collect() }
}

impl Editor {
    pub fn enter_anim(&mut self) {
        self.set_mode(Mode::Object);
        self.leave_vfx();
        self.anim = true;
        self.pose();
    }
    pub fn leave_anim(&mut self) { if std::mem::take(&mut self.anim) { self.play = false; self.scene.unpose(); } }
    /// The frame the playhead is on.
    pub fn now_f(&self) -> u32 { self.at.round().max(0.0) as u32 }
    pub fn seek(&mut self, f: f32) { self.at = f.clamp(0.0, self.scene.clip.length as f32); if self.modal.is_none() { self.pose(); } }
    pub fn pose(&mut self) { self.pose_but(&HashSet::new()); }
    fn pose_but(&mut self, fixed: &HashSet<u64>) {
        for o in &mut self.scene.objects { if o.rest.is_none() { o.rest = Some(Pose::of(o)); } }
        let at = posed(&self.scene, self.at, fixed);
        for o in &mut self.scene.objects { if !fixed.contains(&o.id) { at[&o.id].put(o); } }
    }
    /// Mid-drag: let attached parts follow what is being moved.
    pub fn follow(&mut self) { if self.anim { self.pose_but(&self.sel.iter().copied().collect()); } }
    /// Advance playback.
    pub fn tick_anim(&mut self, dt: f32) {
        if !(self.anim && self.play && self.modal.is_none()) { return; }
        let n = self.scene.clip.length.max(1) as f32;
        let t = self.at + dt * FPS;
        // Sounds whose moment has just come. One that keeps going is started once and stopped with the playback.
        for s in self.scene.sounds.clone() { let lead = s.lead(); for p in &s.plays { let f = ((p - lead) * FPS).max(0.0); if (f >= self.at && f < t || t >= n && self.scene.clip.looped && f < t - n) && !(s.looped && !self.going.insert(s.name.clone())) { let x = self.tone(&s); let x = if s.looped { let k = ((120.0 / s.length) as usize).clamp(1, 60); std::sync::Arc::new(x.repeat(k)) } else { x }; self.cues.push(x); } } }
        if t >= n && !self.scene.clip.looped { self.play = false; }
        self.seek(if t < n { t } else if self.scene.clip.looped { t % n } else { n });
    }
    pub fn toggle_play(&mut self) { if !self.play && self.at >= self.scene.clip.length as f32 { self.at = 0.0; } self.play = !self.play; }
    /// Key these objects where they stand. A first key later on also gets one at the start to move away from.
    pub fn key_at(&mut self, ids: &[u64]) {
        let f = self.now_f();
        self.at = f as f32;
        let at = posed(&self.scene, self.at, &ids.iter().copied().collect());
        for id in ids {
            let Some(o) = self.scene.get(*id) else { continue };
            let mut k = key_for(&self.scene, o, &at);
            k.f = f;
            let o = self.scene.get_mut(*id).unwrap();
            if let Some(p) = o.keys.iter().rev().find(|p| p.f <= f).or(o.keys.first()) { (k.ease, k.dir) = (p.ease, p.dir); }
            if o.keys.is_empty() && f > 0 { o.keys.push(Key::default()); }
            put_key(&mut o.keys, k);
        }
        self.pose();
    }
    /// After an object's transform was typed in: key it, or bring along whatever is attached.
    pub fn moved(&mut self, id: u64, was: Pose) {
        let Some(now) = self.scene.get(id).map(Pose::of).filter(|p| *p != was) else { return };
        if self.anim { self.play = false; return self.key_at(&[id]); }
        for c in self.scene.below(&[id]) { let o = self.scene.get_mut(c).unwrap(); let p = now.carry(was, Pose::of(o)); p.put(o); }
    }
    /// Attach the rest of the selection to the last thing selected.
    pub fn attach_sel(&mut self) {
        let Some((top, l)) = self.sel.clone().split_last().map(|(a, b)| (*a, b.to_vec())).filter(|x| !x.1.is_empty()) else { return self.err("Select the parts first, then what they should follow") };
        if l.iter().any(|i| self.scene.under(top, *i)) { return self.err("Those are already attached the other way around"); }
        self.push("Attach");
        for i in l { self.scene.get_mut(i).unwrap().attach = Some(top); }
        if self.anim { self.pose(); }
        let n = self.scene.get(top).unwrap().name.clone();
        self.say(format!("Attached to {n}"));
    }
    pub fn detach_sel(&mut self) { self.push("Detach"); for i in self.sel.clone() { if let Some(o) = self.scene.get_mut(i) { o.attach = None; } } if self.anim { self.pose(); } }
}
/// The point a part turns around, in the world.
pub fn joint_at(o: &Object) -> Vec3 { o.pos + o.quat() * (o.joint * o.scale) }

#[cfg(test)]
mod t {
    use super::*;
    use crate::prims::*;
    fn arm() -> (Editor, u64, u64) {
        let mut e = Editor::new(Scene::default());
        for p in [Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0)] { e.run(Op::Add { prim: Prim::Cube, o: Prim::Cube.defaults(), at: p }); }
        let (a, b) = (e.scene.objects[0].id, e.scene.objects[1].id);
        e.scene.get_mut(a).unwrap().pos = Vec3::ZERO; e.scene.get_mut(b).unwrap().pos = Vec3::new(3.0, 0.0, 0.0);
        (e, a, b)
    }
    #[test]
    fn eases_start_and_end_right() {
        for e in Ease::ALL { for d in [Dir::In, Dir::Out, Dir::InOut] { assert!(e.at(d, 0.0).abs() < 1e-3 && (e.at(d, 1.0) - 1.0).abs() < 1e-3, "{e:?} {d:?}"); } }
        assert!((Ease::Sine.at(Dir::InOut, 0.5) - 0.5).abs() < 1e-5);
    }
    #[test]
    fn keys_play_and_attached_parts_follow() {
        let (mut e, a, b) = arm();
        e.sel = vec![b, a]; e.attach_sel();
        e.sel = vec![a];
        e.enter_anim(); e.seek(60.0);
        let was = Pose::of(e.scene.get(a).unwrap());
        e.scene.get_mut(a).unwrap().set_quat(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        e.moved(a, was);
        assert_eq!(e.scene.get(a).unwrap().keys.iter().map(|k| k.f).collect::<Vec<_>>(), [0, 60]);
        let at = |e: &Editor, i| e.scene.get(i).unwrap().pos;
        assert!(at(&e, b).distance(Vec3::new(0.0, 3.0, 0.0)) < 1e-3, "{}", at(&e, b));
        // The child's own key is kept in its parent's space.
        let was = Pose::of(e.scene.get(b).unwrap());
        e.scene.get_mut(b).unwrap().pos += Vec3::Z; e.moved(b, was);
        assert!(e.scene.get(b).unwrap().keys[1].pos.distance(Vec3::Z) < 1e-3);
        e.seek(30.0);
        assert!(at(&e, b).distance(Vec3::new(2.1213, 2.1213, 0.5)) < 1e-2, "{}", at(&e, b));
        // Saved and exported scenes, and the scene after leaving, are at rest.
        assert!(e.scene.resting().get(b).unwrap().pos.distance(Vec3::new(3.0, 0.0, 0.0)) < 1e-4);
        let p = std::env::temp_dir().join("real-anim-test.real");
        e.scene.save(&p).unwrap();
        let l = Scene::load(&p).unwrap();
        assert!(l.get(b).unwrap().keys == e.scene.get(b).unwrap().keys && l.get(b).unwrap().attach == Some(a) && l.get(b).unwrap().pos.x > 2.99);
        e.leave_anim();
        assert!(at(&e, b).distance(Vec3::new(3.0, 0.0, 0.0)) < 1e-4);
        // Undo from outside the animator still lands at rest.
        e.undo();
        assert!(at(&e, b).distance(Vec3::new(3.0, 0.0, 0.0)) < 1e-4 && e.scene.get(b).unwrap().keys.is_empty());
    }
    #[test]
    fn joints_and_moved_models() {
        let (mut e, a, _) = arm();
        // Turn around the top of the cube.
        e.scene.get_mut(a).unwrap().joint = Vec3::Z;
        e.scene.get_mut(a).unwrap().keys = vec![Key::default(), Key { f: 60, rot: Quat::from_rotation_y(std::f32::consts::PI * 0.5), ..Default::default() }];
        e.enter_anim(); e.seek(60.0);
        assert!(joint_at(e.scene.get(a).unwrap()).distance(Vec3::Z) < 1e-4);
        e.leave_anim();
        e.scene.get_mut(a).unwrap().pos = Vec3::X * 5.0;
        e.enter_anim(); e.seek(60.0);
        assert!(joint_at(e.scene.get(a).unwrap()).distance(Vec3::new(5.0, 0.0, 1.0)) < 1e-4);
        // Attaching in a circle is refused.
        let (mut e, a, b) = arm();
        e.sel = vec![b, a]; e.attach_sel(); e.sel = vec![a, b]; e.attach_sel();
        assert_eq!((e.scene.get(a).unwrap().attach, e.scene.get(b).unwrap().attach), (None, Some(a)));
    }
}
