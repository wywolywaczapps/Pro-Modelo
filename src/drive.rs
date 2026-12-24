//! Cars that really drive: a body on springs, one at every wheel. The same car can be driven by hand, filmed by an AI as
//! keyframes, or taken to Roblox with its own code.
use crate::{anim::*, mesh::*, scene::*};
use glam::{Mat4, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

/// Something that swings open: a hood, a door, a tailgate.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Open { pub id: u64, /** Degrees around x, y and z. */ pub turn: Vec3 }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Car {
    pub body: u64, pub wheels: Vec<u64>, /** Parts that steer and bounce with a wheel but don't roll, such as calipers. */ pub hubs: Vec<(u64, usize)>, pub opens: Vec<Open>,
    /** Top speed in units a second. */ pub speed: f32, /** Of gravity. */ pub power: f32, /** Bounces a second: 1 is a soft limousine, 3 a race car. */ pub springs: f32, /** 0 never stops bouncing, 1 stops at once. */ pub shocks: f32,
    /** How far a wheel can move, against its radius. */ pub travel: f32, /** Degrees. */ pub steer: f32, pub grip: f32, /** Which wheels pull: all, front or rear. */ pub drive: String,
}
impl Default for Car { fn default() -> Self { Car { body: 0, wheels: vec![], hubs: vec![], opens: vec![], speed: 45.0, power: 0.55, springs: 1.5, shocks: 0.32, travel: 0.42, steer: 32.0, grip: 1.05, drive: "all".into() } } }
impl Car {
    pub fn limit(&mut self) {
        let c = |v: &mut f32, a: f32, b: f32, d: f32| *v = if v.is_finite() { v.clamp(a, b) } else { d };
        c(&mut self.speed, 1.0, 200.0, 45.0); c(&mut self.power, 0.05, 2.0, 0.55); c(&mut self.springs, 0.5, 6.0, 1.5); c(&mut self.shocks, 0.05, 1.5, 0.32); c(&mut self.travel, 0.05, 1.5, 0.42); c(&mut self.steer, 5.0, 60.0, 32.0); c(&mut self.grip, 0.2, 3.0, 1.05);
        if !["all", "front", "rear"].contains(&self.drive.as_str()) { self.drive = "all".into(); }
    }
}

/// Where a part of the car belongs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part { Body, Wheel(usize), Hub(usize), Open(usize) }
/// What every object of the car moves with.
pub fn parts(s: &Scene, c: &Car) -> HashMap<u64, Part> {
    let by: HashMap<u64, Option<u64>> = s.objects.iter().map(|o| (o.id, o.attach)).collect();
    s.objects.iter().filter_map(|o| {
        let mut id = o.id;
        for _ in 0..64 {
            if let Some(i) = c.wheels.iter().position(|w| *w == id) { return Some((o.id, Part::Wheel(i))); }
            if let Some(h) = c.hubs.iter().find(|h| h.0 == id) { return Some((o.id, Part::Hub(h.1))); }
            if let Some(i) = c.opens.iter().position(|w| w.id == id) { return Some((o.id, Part::Open(i))); }
            if id == c.body { return Some((o.id, Part::Body)); }
            id = (*by.get(&id)?)?;
        }
        None
    }).collect()
}
fn box_of(s: &Scene, o: &Object) -> Option<(Vec3, Vec3)> {
    let m = s.eval(o);
    if m.pos.is_empty() { return None; }
    let t = o.mat();
    Some(m.pos.iter().map(|p| t.transform_point3(*p)).fold((Vec3::MAX, Vec3::MIN), |a, p| (a.0.min(p), a.1.max(p))))
}
/// Joins the loose parts of a car: what sits inside a wheel goes with it, the rest with the body.
pub fn gather(s: &mut Scene, mut c: Car) -> Result<(), String> {
    c.limit();
    if c.wheels.len() < 3 || c.wheels.len() > 12 { return Err("name 3 to 12 wheels".into()); }
    let mut all = c.wheels.clone(); all.push(c.body); all.sort_unstable(); all.dedup();
    if all.len() != c.wheels.len() + 1 { return Err("the body and every wheel have to be different objects".into()); }
    let bb = |s: &Scene, id: u64| s.get(id).and_then(|o| box_of(s, o)).ok_or("a wheel or the body has no shape".to_string());
    let body = bb(s, c.body)?;
    let wh: Vec<(Vec3, Vec3)> = c.wheels.iter().map(|w| bb(s, *w)).collect::<Result<_, _>>()?;
    let all = wh.iter().fold(body, |a, b| (a.0.min(b.0), a.1.max(b.1)));
    c.hubs.clear();
    let loose: Vec<(u64, (Vec3, Vec3), String)> = s.objects.iter().filter(|o| o.attach.is_none() && o.id != c.body && !c.wheels.contains(&o.id)).filter_map(|o| Some((o.id, box_of(s, o).or(o.lamp.map(|_| (o.pos, o.pos)))?, o.name.to_lowercase()))).collect();
    for (id, b, name) in loose {
        let m = (b.0 + b.1) * 0.5;
        if m.cmplt(all.0 - 0.3).any() || m.cmpgt(all.1 + 0.6).any() || (b.1 - b.0).max_element() > (all.1 - all.0).max_element() * 1.2 { continue; }
        let to = wh.iter().position(|w| { let (h, r) = ((w.0 + w.1) * 0.5, (w.1.z - w.0.z) * 0.5); (m - h).truncate().extend(0.0).x.abs() < (w.1.x - w.0.x) && Vec2::new(m.y - h.y, m.z - h.z).length() < r * 0.75 && (b.1 - b.0).yz().max_element() < r * 2.02 });
        let still = ["caliper", "knuckle", "hub carrier", "strut", "spring", "shock"].iter().any(|w| name.contains(w));
        s.get_mut(id).unwrap().attach = Some(match to { Some(i) if !still => c.wheels[i], _ => c.body });
        if let (Some(i), true) = (to, still) { c.hubs.push((id, i)); }
    }
    for w in &c.wheels { s.get_mut(*w).unwrap().attach = Some(c.body); }
    for o in &c.opens { if s.get(o.id).is_none() { return Err("one of the parts that open is gone".into()); } let o = s.get_mut(o.id).unwrap(); if o.attach.is_none() { o.attach = Some(c.body); } }
    if s.get(c.body).unwrap().attach.is_some() { return Err("the body can't be attached to something else".into()); }
    s.car = Some(Arc::new(c));
    Ok(())
}
use glam::Vec3Swizzles;

// ---------------------------------------------------------------- Ground to drive on

/// A bump across the road, from `x0` to `x1`, `len` long and `h` high. Ramps end in a drop.
#[derive(Clone, Copy, Debug)]
pub struct Bump { at: f32, len: f32, h: f32, x0: f32, x1: f32, ramp: bool }
impl Bump {
    fn high(&self, x: f32, y: f32) -> f32 {
        let t = (self.at - y) / self.len;
        if !(0.0..=1.0).contains(&t) || x < self.x0 || x > self.x1 { return 0.0; }
        if self.ramp { let t = t; self.h * t * t * (3.0 - 2.0 * t) } else { self.h * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos()) }
    }
    fn mesh(&self) -> Mesh {
        let mut m = Mesh::default(); let n = 16;
        for i in 0..=n { let t = i as f32 / n as f32; let y = self.at - self.len * t; let z = self.high((self.x0 + self.x1) * 0.5, y + if i == n { 1e-4 } else { 0.0 }).max(0.002); for (x, z) in [(self.x0, 0.0), (self.x0, z), (self.x1, z), (self.x1, 0.0)] { m.pos.push(Vec3::new(x, y, z)); } }
        for i in 0..n { let (a, b) = (i * 4, i * 4 + 4); for k in 0..4 { let j = (k + 1) % 4; let mut f = Face::new(&[a + k, a + j, b + j, b + k]); f.smooth = k == 1; m.faces.push(f); } }
        m.faces.push(Face::new(&[3, 2, 1, 0])); let e = n * 4; m.faces.push(Face::new(&[e, e + 1, e + 2, e + 3]));
        m
    }
}
pub const COURSES: [&str; 5] = ["bumps", "jump", "slalom", "circle", "launch"];
/// The bumps of a course for a car this wide with wheels this big. It begins at y = 0 and runs towards -Y.
pub fn course(kind: &str, w: f32, r: f32) -> Vec<Bump> {
    let b = |at: f32, len: f32, h: f32, x0: f32, x1: f32| Bump { at: at * r, len: len * r, h: h * r, x0, x1, ramp: false };
    match kind {
        "bumps" => {
            let mut l = vec![b(-24.0, 2.6, 0.30, -w, w), b(-38.0, 2.6, 0.38, -w, w)];
            for i in 0..4 { let s = if i % 2 == 0 { 1.0 } else { -1.0f32 }; l.push(b(-54.0 - i as f32 * 5.5, 3.0, 0.42, (s * 0.05f32).min(s * w), (s * 0.05f32).max(s * w))); }
            for i in 0..7 { l.push(b(-84.0 - i as f32 * 2.6, 1.7, 0.16, -w, w)); }
            l
        }
        "jump" => vec![Bump { at: -40.0 * r, len: 15.0 * r, h: 2.0 * r, x0: -w, x1: w, ramp: true }],
        _ => vec![],
    }
}

// ---------------------------------------------------------------- The car on its springs

#[derive(Clone, Copy, Default, Debug)]
pub struct Wheel { /** From the middle of the car to the hub at rest. */ at: Vec3, r: f32, front: bool, pulls: bool, /** How far up it is pushed. */ pub up: f32, pub spin: f32, turns: f32, pub down: bool }
#[derive(Clone)]
pub struct Sim { pub mid: Vec3, pub p: Vec3, pub q: Quat, v: Vec3, w: Vec3, pub wheels: Vec<Wheel>, pub turn: f32, box_: Vec3, k: f32, c: Car, pub ground: Vec<Bump>, pub open: Vec<f32>, pub want: Vec<bool>, /** Units in a metre. */ m: f32, /** The hardest a spring was hit, and how far tires slip, 0 to 1, since last asked. */ pub knock: f32, pub slide: f32, calm: f32, pub go: f32 }
#[derive(Clone, Copy, Default)]
pub struct Input { pub go: f32, pub steer: f32, pub brake: f32 }
impl Sim {
    pub fn new(s: &Scene, c: &Car) -> Option<Sim> {
        let l: Vec<(Vec3, Vec3)> = c.wheels.iter().filter_map(|w| s.get(*w).and_then(|o| box_of(s, o))).collect();
        if l.len() != c.wheels.len() || l.len() < 3 { return None; }
        let b = box_of(s, s.get(c.body)?)?;
        let hub: Vec<Vec3> = l.iter().map(|w| (w.0 + w.1) * 0.5).collect();
        let r = l.iter().map(|w| (w.1.z - w.0.z) * 0.5).sum::<f32>() / l.len() as f32;
        let mut mid = hub.iter().sum::<Vec3>() / hub.len() as f32;
        // Weight sits low, a little above the hubs.
        mid.z += r * 0.45;
        let y = hub.iter().map(|h| h.y).sum::<f32>() / hub.len() as f32;
        let wheels = hub.iter().map(|h| { let front = h.y < y - 1e-4; Wheel { at: *h - mid, r, front, pulls: match c.drive.as_str() { "front" => front, "rear" => !front, _ => true }, down: true, ..Default::default() } }).collect();
        // 1.4 times as wide as the wheels are apart is about how far a real body's weight reaches.
        Some(Sim { mid, p: mid, q: Quat::IDENTITY, v: Vec3::ZERO, w: Vec3::ZERO, wheels, turn: 0.0, box_: (b.1 - b.0).max(Vec3::splat(r)), k: 0.0, c: c.clone(), ground: vec![], open: vec![0.0; c.opens.len()], want: vec![false; c.opens.len()], m: r / 0.37, knock: 0.0, slide: 0.0, calm: 0.0, go: 0.0 })
    }
    pub fn speed(&self) -> f32 { self.v.dot(self.q * -Vec3::Y) }
    /// Kilometres an hour, as if the wheels were the size of a real car's.
    pub fn kmh(&self) -> f32 { self.speed() / self.m * 3.6 }
    fn high(&self, x: f32, y: f32) -> f32 { self.ground.iter().map(|b| b.high(x, y)).fold(0.0, f32::max) }
    /// The ground as a round wheel feels it.
    fn under(&self, x: f32, y: f32, r: f32, f: Vec2) -> f32 {
        if self.ground.is_empty() { return 0.0; }
        (-3..=3).map(|i| { let d = i as f32 / 3.0 * 0.8 * r; self.high(x + f.x * d, y + f.y * d) - (r - (r * r - d * d).sqrt()) }).fold(0.0, f32::max)
    }
    pub fn sound(&mut self) -> crate::motor::Now { let n = crate::motor::Now { kmh: self.kmh(), go: self.go, knock: self.knock, slide: self.slide }; self.knock = 0.0; n }
    pub fn tick(&mut self, i: Input, dt: f32) {
        self.go = i.go; self.slide = 0.0; self.calm -= dt; let quiet = self.calm > 0.0; let had = self.knock;
        for (o, w) in self.open.iter_mut().zip(&self.want) { *o += (*w as i32 as f32 - *o) * (1.0 - (-dt * 4.0).exp()); if (*o - *w as i32 as f32).abs() < 0.001 { *o = *w as i32 as f32; } }
        let n = (dt.min(0.1) / 0.004).ceil().max(1.0) as usize;
        for _ in 0..n { self.step(i, dt.min(0.1) / n as f32); }
        // One hit is one thump, not one for each moment it lasts.
        if quiet { self.knock = had; } else if self.knock > 0.12 { self.calm = 0.14; } else { self.knock = 0.0; }
    }
    fn step(&mut self, i: Input, dt: f32) {
        let c = &self.c;
        let g = 9.81 * self.m;
        let top = c.speed;
        let v = self.v.dot(self.q * -Vec3::Y);
        // The faster it goes, the less the wheels turn.
        let max = c.steer.to_radians() / (1.0 + (v.abs() / (9.0 * self.m)).powi(2) * 0.55);
        let to = i.steer.clamp(-1.0, 1.0) * max;
        self.turn += (to - self.turn).clamp(-dt * 2.2, dt * 2.2);
        let nw = self.wheels.len() as f32;
        // Per unit of weight, so the car needs none.
        let om = std::f32::consts::TAU * c.springs;
        let (ks, cs) = (om * om / nw, 2.0 * c.shocks * om / nw);
        let mut f = Vec3::new(0.0, 0.0, -g);
        let mut t = Vec3::ZERO;
        let pulls = self.wheels.iter().filter(|w| w.pulls).count().max(1) as f32;
        let up = self.q * Vec3::Z;
        let base = self.wheels.iter().map(|w| w.at.y).fold((f32::MAX, f32::MIN), |a, y| (a.0.min(y), a.1.max(y)));
        for k in 0..self.wheels.len() {
            let w = self.wheels[k];
            let hub = self.p + self.q * w.at;
            // Inside wheels turn a little more, so nothing drags.
            let st = if w.front && self.turn.abs() > 1e-4 { let l = (base.1 - base.0).max(0.1); let r = l / self.turn.tan() ; (l / (r - w.at.x * -1.0)).atan() } else if w.front { self.turn } else { 0.0 };
            let dir = self.q * Quat::from_rotation_z(-st) * -Vec3::Y;
            let flat = dir.truncate().normalize_or_zero();
            let h = self.under(hub.x, hub.y, w.r, flat);
            let trav = c.travel * w.r;
            let x = h + w.r - hub.z;
            let hv = self.v + self.w.cross(self.q * w.at);
            let was = w.up;
            let nu = if x > -trav { x.min(trav) } else { (was - dt * 4.0 * self.m).max(-trav) };
            let w = &mut self.wheels[k];
            w.up = nu; w.down = x > -trav; w.turns = st;
            let mut spin = v / w.r;
            if w.down {
                let vs = (nu - was) / dt;
                let mut load = g / nw + ks * x + cs * vs.clamp(-6.0 * self.m, 6.0 * self.m);
                // Rubber stops at the end.
                if x > trav * 0.8 { load += ks * 7.0 * (x - trav * 0.8) - cs * hv.z.min(0.0); }
                if vs > 0.0 { self.knock = self.knock.max(((vs / self.m - 0.45) / 2.2).clamp(0.0, 1.0)); }
                let load = load.clamp(0.0, g * 3.0);
                let side = Vec3::new(-flat.y, flat.x, 0.0); let fw = flat.extend(0.0);
                let cv = hv;
                let (vf, vl) = (cv.dot(fw), cv.dot(side));
                let mut long = 0.0;
                if w.pulls && i.go != 0.0 {
                    let left = (1.0 - (v.abs() / if i.go * v < 0.0 { 1e9 } else if i.go > 0.0 { top } else { top * 0.25 }).powi(2)).max(0.0);
                    long += i.go * c.power * g * left / pulls;
                }
                let stop = i.brake.max(if i.go * v < -0.3 * self.m { i.go.abs() } else { 0.0 });
                long -= vf.signum() * (stop * 0.95 * g / nw).min(vf.abs() / dt / nw);
                if i.go == 0.0 { long -= vf * 0.12 / nw; }
                let lat = -vl * 14.0 / nw;
                let lim = c.grip * load;
                let mut push = Vec2::new(long, lat);
                if push.length() > lim { if hv.length() > 2.0 * self.m { self.slide = self.slide.max((push.length() / lim.max(1e-3) - 1.0).min(1.0) * 0.8); } push = push.normalize() * lim; }
                let force = up * load + fw * push.x + side * push.y;
                f += force;
                t += (self.q * (w.at + Vec3::Z * (nu - w.r * 0.55))).cross(force);
                spin = vf / w.r;
                if stop > 0.9 && vf.abs() > 6.0 * self.m && lim < stop * 0.95 * g / nw { spin *= 0.4; }
            } else if i.go != 0.0 && w.pulls { spin += i.go * 8.0; }
            w.spin = (w.spin + spin * dt) % std::f32::consts::TAU;
        }
        f -= self.v * self.v.length() * 0.0006 / self.m;
        self.v += f * dt;
        // Turning weight of a box, worked out in the car's own directions.
        let b = self.box_ * 0.9;
        let inr = Vec3::new(b.y * b.y + b.z * b.z, b.x * b.x + b.z * b.z, b.x * b.x + b.y * b.y) / 12.0;
        let lt = self.q.inverse() * t;
        self.w += self.q * (lt / inr) * dt;
        self.w *= (-dt * 0.25).exp();
        self.p += self.v * dt;
        self.q = (Quat::from_scaled_axis(self.w * dt) * self.q).normalize();
        // Never through the ground, whatever happens.
        let low = self.high(self.p.x, self.p.y) + self.wheels[0].r * 0.5;
        if self.p.z < low { self.p.z = low; self.v.z = self.v.z.max(0.0); }
        self.k += dt;
        if !self.p.is_finite() || !self.q.is_finite() || !self.w.is_finite() || (self.q * Vec3::Z).z < 0.15 { self.right(); }
    }
    /// Back on its wheels.
    pub fn right(&mut self) {
        let f = self.q * -Vec3::Y; let yaw = if f.is_finite() { f.x.atan2(-f.y) } else { 0.0 };
        if !self.p.is_finite() { self.p = self.mid; }
        self.p.z = self.high(self.p.x, self.p.y) + self.mid.z; self.q = Quat::from_rotation_z(yaw); self.v = Vec3::ZERO; self.w = Vec3::ZERO;
    }
    /// How the body has moved from where it was built.
    pub fn body(&self) -> Mat4 { Mat4::from_translation(self.p) * Mat4::from_quat(self.q) * Mat4::from_translation(-self.mid) }
    /// How a part has moved against the body.
    pub fn own(&self, s: &Scene, p: Part) -> Mat4 {
        match p {
            Part::Body => Mat4::IDENTITY,
            Part::Wheel(i) | Part::Hub(i) => { let w = &self.wheels[i]; let h = self.mid + w.at; Mat4::from_translation(h + Vec3::Z * w.up) * Mat4::from_rotation_z(-w.turns) * if matches!(p, Part::Wheel(_)) { Mat4::from_rotation_x(w.spin) } else { Mat4::IDENTITY } * Mat4::from_translation(-h) }
            Part::Open(i) => { let o = &self.c.opens[i]; let j = s.get(o.id).map_or(Vec3::ZERO, joint_at); Mat4::from_translation(j) * Mat4::from_quat(turned(o.turn * self.open[i])) * Mat4::from_translation(-j) }
        }
    }
}
fn turned(d: Vec3) -> Quat { let r = d * std::f32::consts::PI / 180.0; Quat::from_euler(glam::EulerRot::ZYX, r.z, r.y, r.x) }

/// What a driver does on a course.
fn driver(kind: &str, s: &Sim, t: f32, secs: f32, fast: f32) -> Input {
    let v = s.speed();
    let hold = |w: f32| ((w - v) / (1.5 * s.m)).clamp(-1.0, 1.0);
    let f = s.q * -Vec3::Y; let yaw = f.x.atan2(-f.y);
    let lane = |x: f32| ((x - s.p.x) * 0.10 / s.m - yaw * 1.3 ).clamp(-1.0, 1.0);
    match kind {
        "slalom" => { let g = hold(fast); Input { go: g.max(0.0), brake: 0.0, steer: if t > 1.2 { (0.9 * ((t - 1.2) * std::f32::consts::TAU / 2.6).cos()).clamp(-1.0, 1.0) * 0.8 } else { 0.0 } } }
        "circle" => Input { go: hold(fast).max(0.0), brake: 0.0, steer: if t > 0.6 { 0.75 } else { 0.0 } },
        "launch" => if t < 0.7 { Input { brake: 1.0, ..Default::default() } } else if t < 0.7 + (secs - 0.7) * 0.5 { Input { go: 1.0, steer: lane(s.mid.x), brake: 0.0 } } else { Input { brake: 1.0, steer: lane(s.mid.x), go: 0.0 } },
        _ => Input { go: hold(fast), steer: lane(s.mid.x), brake: 0.0 },
    }
}
/// Drives a course and leaves the ride as keyframes. Tells what the springs did.
pub fn film(s: &mut Scene, kind: &str, secs: f32, fast: Option<f32>, track: bool) -> Result<String, String> {
    if !COURSES.contains(&kind) { return Err(format!("act for drive is one of: {}", COURSES.join(", "))); }
    let c = s.car.clone().ok_or("there is no car yet. Use the car op first")?;
    let mut m = Sim::new(s, &c).ok_or("a wheel or the body is gone. Use the car op again")?;
    let r = m.wheels[0].r;
    let wide = m.wheels.iter().map(|w| w.at.x.abs()).fold(0.0, f32::max) + r;
    m.ground = course(kind, wide, r);
    m.ground.iter_mut().for_each(|b| { b.at += m.mid.y; b.x0 += m.mid.x; b.x1 += m.mid.x; });
    let fast = fast.unwrap_or(match kind { "bumps" => 6.5, "jump" => 12.0, "slalom" => 11.0, _ => 8.0 } * m.m).clamp(0.5, c.speed);
    let role = parts(s, &c);
    let own: Vec<(u64, Part)> = c.wheels.iter().enumerate().map(|(i, w)| (*w, Part::Wheel(i))).chain(c.hubs.iter().map(|h| (h.0, Part::Hub(h.1)))).filter(|(id, _)| role.contains_key(id)).collect();
    let n = (secs * 30.0).round().max(2.0) as usize;
    let mut keys: HashMap<u64, Vec<Key>> = HashMap::new();
    let mut heard = vec![];
    let (mut squash, mut air, mut lean) = (0.0f32, 0, 0.0f32);
    for i in 0..=n {
        let mut put = |o: &Object, l: Mat4| {
            let (rest, j) = (Pose::rest(o), o.joint * o.scale);
            let (_, q, _) = l.to_scale_rotation_translation();
            let rot = (rest.rot.inverse() * q * rest.rot).normalize();
            let pos = rest.rot.inverse() * (l.transform_point3(rest.pos) - rest.pos) - j + rot * j;
            keys.entry(o.id).or_default().push(Key { f: i as u32 * 2, pos, rot, ease: Ease::Linear, ..Default::default() });
        };
        put(s.get(c.body).ok_or("the body is gone")?, m.body());
        for (id, p) in &own { put(s.get(*id).unwrap(), m.own(s, *p)); }
        for w in &m.wheels { squash = squash.max(w.up.abs()); }
        air += m.wheels.iter().all(|w| !w.down) as i32;
        let u = m.q.inverse() * Vec3::Z; lean = lean.max(u.x.abs().max(u.y.abs()).asin().to_degrees());
        let d = driver(kind, &m, i as f32 / 30.0, secs, fast);
        m.tick(d, 1.0 / 30.0);
        if i < n { heard.push(m.sound()); }
    }
    for (id, k) in keys { s.get_mut(id).unwrap().keys = k; }
    // Nobody drives with the hood up.
    for o in &c.opens { if let Some(o) = s.get_mut(o.id) { o.keys.clear(); } }
    s.objects.retain(|o| !o.name.starts_with("Test Track"));
    if track { s.objects.extend(m.ground.iter().enumerate().map(|(i, b)| tile(b, i))); }
    // It sounds like it drives, too.
    let c = crate::clips::Clip { name: "Drive sound".into(), by: "SnapJunkie, Tom Haigh, Trigger Rally".into(), license: "CC BY 3.0".into(), link: "soundbible.com/1456-Car-Accelerating.html".into(), bytes: crate::clips::shrink(&crate::motor::drive(&heard)) };
    crate::clips::learn(&c)?;
    s.clips.retain(|x| x.name != c.name); s.clips.push(Arc::new(c));
    s.sounds.retain(|x| x.name != "Drive");
    let mut x = crate::sfx::Sound { name: "Drive".into(), length: secs, volume: 0.9, room: 0.0, plays: vec![0.0], layers: vec![crate::sfx::Layer { name: "Car".into(), recording: "Drive sound".into(), length: 0.0, ..Default::default() }], ..Default::default() };
    x.limit();
    s.sounds.push(Arc::new(x));
    s.clip = Clip { length: n as u32 * 2, looped: false };
    Ok(format!("Drove {kind} for {secs} seconds and {:.1} units. Wheels moved up to {:.3} on their springs, the body leaned up to {lean:.1} degrees{}. It has its own engine and suspension sound already. Film it with record_video and chase set to the body.", m.p.distance(m.mid), squash, if air > 0 { format!(", and it flew for {:.1} seconds", air as f32 / 30.0) } else { String::new() }))
}
fn tile(b: &Bump, i: usize) -> Object {
    let mut o = Object::new(&format!("Test Track {}", i + 1), b.mesh());
    o.mats = vec![Material { name: "Track".into(), color: if i % 2 == 0 { [0.95, 0.66, 0.08, 1.0] } else { [0.13, 0.13, 0.14, 1.0] }, roughness: 0.7, ..Default::default() }];
    o
}

/// Code that makes the car drive in Roblox, once its GLB is brought in. Nobody has to touch the parts: it finds them by name.
pub fn luau(s: &Scene) -> Result<String, String> {
    let c = s.car.as_ref().ok_or("There is no car in this scene yet")?;
    let m = Sim::new(s, c).ok_or("A wheel or the body of this car is gone")?;
    let role = parts(s, c);
    let q = |t: &str| format!("\"{}\"", t.chars().filter(|c| !c.is_control()).flat_map(|c| if c == '"' || c == '\\' { vec!['\\', c] } else { vec![c] }).collect::<String>());
    let names = |p: Part| s.objects.iter().filter(|o| o.fx.is_none() && o.lamp.is_none() && role.get(&o.id) == Some(&p)).map(|o| q(&o.name)).collect::<Vec<_>>().join(", ");
    let of = |id: u64| s.get(id).map_or("", |o| &o.name);
    // To the right, up and back.
    let v = |v: Vec3| format!("Vector3.new({:.4}, {:.4}, {:.4})", -v.x, v.z, v.y);
    let hubs = m.mid - Vec3::Z * m.wheels[0].r * 0.45;
    let (mut w, mut o) = (String::new(), String::new());
    for (i, x) in m.wheels.iter().enumerate() { w += &format!("\t{{ name = {}, front = {}, pulls = {}, spin = {{ {} }}, hub = {{ {} }} }},\n", q(of(c.wheels[i])), x.front, x.pulls, names(Part::Wheel(i)), names(Part::Hub(i))); }
    for (i, x) in c.opens.iter().enumerate() { let (a, t) = turned(x.turn).to_axis_angle(); o += &format!("\t{{ name = {}, at = {}, axis = {}, angle = {t:.4}, parts = {{ {} }} }},\n", q(of(x.id)), v(s.get(x.id).map_or(Vec3::ZERO, joint_at) - hubs), v(a), names(Part::Open(i))); }
    let ends = |f: bool| { let l: Vec<Vec3> = m.wheels.iter().filter(|w| w.front == f).map(|w| w.at).collect(); l.iter().sum::<Vec3>() / l.len().max(1) as f32 };
    let mut t = include_str!("drive.luau").to_string();
    let name: String = of(c.body).chars().filter(|c| !c.is_control()).collect();
    for (k, x) in [("NAME", name), ("SPEED", format!("{:.2}", c.speed)), ("POWER", format!("{:.2}", c.power)), ("SPRINGS", format!("{:.2}", c.springs)), ("SHOCKS", format!("{:.2}", c.shocks)), ("TRAVEL", format!("{:.2}", c.travel)), ("STEER", format!("{:.0}", c.steer)), ("GRIP", format!("{:.2}", c.grip)), ("WHEELS", w), ("OPENS", o), ("SIZE", format!("Vector3.new({:.4}, {:.4}, {:.4})", m.box_.x, m.box_.z, m.box_.y)), ("BASE", format!("{:.4}", (ends(true) - ends(false)).length()))] { t = t.replacen(&format!("%{k}%"), &x, 1); }
    Ok(t)
}

/// A drive by hand, going on in the 3D view. Nothing in the scene changes.
pub struct Ride { pub sim: Sim, pub part: HashMap<u64, Part>, pub track: Vec<Object>, back: crate::camera::Camera, look: f32 }
impl Ride {
    pub fn new(s: &Scene, cam: crate::camera::Camera) -> Option<Ride> {
        let c = s.car.as_ref()?;
        let mut sim = Sim::new(s, c)?;
        let r = sim.wheels[0].r;
        let wide = sim.wheels.iter().map(|w| w.at.x.abs()).fold(0.0, f32::max) + r;
        let mut l = course("bumps", wide, r);
        // A ramp waits next to the bumps.
        l.push(Bump { at: -46.0 * r, len: 15.0 * r, h: 2.0 * r, x0: wide * 2.0, x1: wide * 4.0, ramp: true });
        l.iter_mut().for_each(|b| { b.at += sim.mid.y; b.x0 += sim.mid.x; b.x1 += sim.mid.x; });
        let track = l.iter().enumerate().map(|(i, b)| tile(b, i)).collect();
        sim.ground = l;
        Some(Ride { part: parts(s, c), sim, track, back: cam, look: 0.0 })
    }
    pub fn tick(&mut self, i: Input, dt: f32, cam: &mut crate::camera::Camera) {
        self.sim.tick(i, dt);
        let f = self.sim.q * -Vec3::Y;
        let to = (-f.y).atan2(-f.x);
        if self.look == 0.0 { self.look = to; cam.dist = self.sim.box_.y * 1.55; cam.pitch = 0.24; cam.yaw = to; }
        let mut d = to - self.look; d -= (d / std::f32::consts::TAU).round() * std::f32::consts::TAU;
        let k = d * (1.0 - (-dt * 4.0).exp());
        self.look += k; cam.yaw += k;
        cam.target = self.sim.p + Vec3::Z * self.sim.box_.z * 0.25;
    }
    pub fn end(self, cam: &mut crate::camera::Camera) { *cam = self.back; }
    /// Where an object of the car is right now.
    pub fn at(&self, s: &Scene, o: &Object) -> Option<Mat4> { let p = *self.part.get(&o.id)?; Some(self.sim.body() * self.sim.own(s, p) * o.mat()) }
}

#[cfg(test)]
mod t {
    use super::*;
    pub fn cart() -> Scene {
        let mut s = Scene::default(); s.objects.clear();
        let mut b = Object::new("Body", crate::prims::build(crate::prims::Prim::Cube, &crate::prims::Prim::Cube.defaults())); b.scale = Vec3::new(1.8, 4.4, 1.0) / box_of(&Scene::default(), &b).map_or(Vec3::ONE, |x| x.1 - x.0); b.pos = Vec3::new(0.0, 0.0, 0.9);
        let id = b.id; s.objects.push(b);
        let mut l = vec![];
        for y in [-1.4, 1.4] { for x in [-0.8, 0.8] { let mut w = Object::new("Wheel", crate::prims::build(crate::prims::Prim::Cylinder, &crate::prims::Prim::Cylinder.defaults())); let d = box_of(&s, &w).unwrap(); let d = d.1 - d.0; w.scale = Vec3::new(0.74 / d.x, 0.74 / d.y, 0.25 / d.z); w.rot.y = std::f32::consts::FRAC_PI_2; w.pos = Vec3::new(x, y, 0.37); l.push(w.id); s.objects.push(w); } }
        gather(&mut s, Car { body: id, wheels: l, ..Default::default() }).unwrap();
        s
    }
    #[test]
    fn it_sits_still_and_drives() {
        let s = cart(); let c = s.car.clone().unwrap();
        let mut m = Sim::new(&s, &c).unwrap();
        for _ in 0..240 { m.tick(Input::default(), 1.0 / 60.0); }
        assert!(m.p.distance(m.mid) < 0.02, "drifts {:?}", m.p - m.mid);
        for _ in 0..180 { m.tick(Input { go: 1.0, ..Default::default() }, 1.0 / 60.0); }
        assert!(m.p.y < -10.0 && m.p.x.abs() < 0.1, "{:?}", m.p);
        let v = m.speed(); assert!(v > 8.0 && v < 45.0, "{v}");
        for _ in 0..30 { m.tick(Input { steer: 1.0, ..Default::default() }, 1.0 / 60.0); }
        assert!((m.q * -Vec3::Y).x < -0.1 || (m.q * -Vec3::Y).x > 0.1, "doesn't turn");
        // To the right, seen from the driver's seat facing -Y, is -X.
        assert!((m.q * -Vec3::Y).x < 0.0, "turns the wrong way");
        for _ in 0..300 { m.tick(Input { brake: 1.0, ..Default::default() }, 1.0 / 60.0); }
        assert!(m.v.length() < 0.1, "doesn't stop: {:?}", m.v);
        assert!((m.q * Vec3::Z).z > 0.999);
    }
    #[test]
    fn courses_become_keys() {
        for k in COURSES { let mut s = cart(); let t = film(&mut s, k, 6.0, None, true).unwrap(); println!("{t}"); let b = s.get(s.car.as_ref().unwrap().body).unwrap(); assert_eq!(b.keys.len(), 181); assert!(b.keys.iter().all(|k| k.pos.is_finite() && k.pos.z.abs() < 4.0), "{k}"); assert!((b.quat() * b.keys[180].rot * Vec3::Z).z > 0.9, "{k} ends on its side");
            // The wheels stay with the car.
            let p = posed(&s, 300.0, &Default::default()); let w = s.car.as_ref().unwrap().wheels[0]; assert!((p[&w].pos.distance(p[&b.id].pos) - s.get(w).unwrap().pos.distance(b.pos)).abs() < 0.25, "{k} loses a wheel"); }
        let mut s = cart(); assert!(film(&mut s, "jump", 6.0, None, true).unwrap().contains("flew"));
    }
    #[test]
    fn stiff_springs_move_less() {
        let go = |f: f32| { let mut s = cart(); let mut c = (**s.car.as_ref().unwrap()).clone(); c.springs = f; s.car = Some(Arc::new(c)); let mut m = Sim::new(&s, s.car.as_ref().unwrap()).unwrap(); m.ground = course("bumps", 1.5, 0.37); let mut z: f32 = 0.0; for _ in 0..500 { m.tick(Input { go: ((6.0 - m.speed()) / 1.5).clamp(-1.0, 1.0), ..Default::default() }, 1.0 / 60.0); z = z.max(m.wheels.iter().map(|w| w.up).fold(0.0, f32::max)); } z };
        assert!(go(1.0) > go(4.0), "{} {}", go(1.0), go(4.0));
    }
    #[test]
    fn roblox_code_names_every_wheel() {
        let mut s = cart(); let w = s.car.as_ref().unwrap().wheels.clone();
        for (i, w) in w.iter().enumerate() { s.get_mut(*w).unwrap().name = format!("Wheel \"{i}\""); }
        let t = luau(&s).unwrap();
        assert!(!t.contains('%') || !t.contains("%WHEELS%") && !t.contains("%BASE%") && !t.contains("%SIZE%"));
        for i in 0..4 { assert!(t.contains(&format!("name = \"Wheel \\\"{i}\\\"\", front = {}", i < 2)), "{t}"); }
        if let Ok(p) = std::env::var("CAR") { let s = Scene::load(std::path::Path::new(&p)).unwrap(); std::fs::write(std::env::var("OUT").unwrap(), luau(&s).unwrap()).unwrap(); let l: String = s.objects.iter().filter_map(|o| { let (a, b) = box_of(&s, o)?; let (m, d) = ((a + b) * 0.5, b - a); Some(format!("{{{:?},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4}}},", o.name, m.x, m.y, m.z, d.x, d.y, d.z)) }).collect(); std::fs::write(std::env::var("NAMES").unwrap(), format!("{{{l}}}")).unwrap(); }
        s.car = None; assert!(luau(&s).is_err());
    }
    #[test]
    fn big_skins_go_out_in_pieces_roblox_takes() {
        let mut s = cart(); let id = s.car.as_ref().unwrap().body;
        let mut m = Mesh::default(); let n = 150u32;
        for y in 0..=n { for x in 0..=n { m.pos.push(Vec3::new(x as f32 * 0.01, y as f32 * 0.01, (x as f32 * 0.1).sin() * 0.05)); } }
        for y in 0..n { for x in 0..n { let a = y * (n + 1) + x; let mut f = Face::new(&[a, a + 1, a + n + 2, a + n + 1]); f.smooth = true; m.faces.push(f); } }
        let had = m.tri_count(); s.get_mut(id).unwrap().mesh = Arc::new(m);
        let p = std::env::temp_dir().join(format!("real-pieces-{}.glb", std::process::id()));
        crate::io::export(&s, &p, crate::io::Fmt::Glb, &Default::default()).unwrap();
        let l = crate::io::import(&p).unwrap(); let _ = std::fs::remove_file(&p);
        let b: Vec<&Object> = l.iter().filter(|o| o.name.starts_with("Body")).collect();
        assert_eq!(b.len(), 3); assert!(b.iter().all(|o| o.mesh.tri_count() <= 20_000)); assert_eq!(b.iter().map(|o| o.mesh.tri_count()).sum::<usize>(), had);
        let mid = |o: &Object| box_of(&s, o).unwrap(); let (lo, hi) = b.iter().map(|o| mid(o)).fold((Vec3::MAX, Vec3::MIN), |a, x| (a.0.min(x.0), a.1.max(x.1)));
        let was = box_of(&s, s.get(id).unwrap()).unwrap(); assert!(lo.distance(was.0) < 1e-3 && hi.distance(was.1) < 1e-3, "{lo} {hi} {was:?}");
    }
}
