//! Particle effects. A particle's place is worked out from the clock alone, so an effect can be
//! scrubbed, undone and saved without any running simulation.
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum Look { Soft, Spark, Smoke, Flame, Star, Ring, Square }
impl Look { pub const ALL: [Look; 7] = [Look::Soft, Look::Spark, Look::Smoke, Look::Flame, Look::Star, Look::Ring, Look::Square]; }
/// Where particles start.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum Source { Point, Disc, Ring, Ball, Box }
impl Source { pub const ALL: [Source; 5] = [Source::Point, Source::Disc, Source::Ring, Source::Ball, Source::Box]; }

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub name: String,
    pub on: bool,
    pub look: Look,
    pub source: Source,
    /// Full width, depth and height of the source.
    pub area: Vec3,
    /// Particles a second, all the time.
    pub rate: f32,
    /// Particles let out together each time the effect plays, `delay` seconds in.
    pub burst: u32,
    pub delay: f32,
    /// Shortest and longest, in seconds.
    pub life: [f32; 2],
    pub speed: [f32; 2],
    /// Degrees away from straight up. 180 is every direction.
    pub spread: f32,
    /// Upward pull. Negative falls.
    pub gravity: f32,
    pub drag: f32,
    pub swirl: f32,
    /// Degrees a second.
    pub spin: f32,
    /// Lengthens particles along their path.
    pub stretch: f32,
    /// Start, middle and end of a particle's life.
    pub size: [f32; 3],
    #[serde(with = "hex")] pub colors: [[f32; 3]; 3],
    pub opacity: [f32; 3],
    /// 0 covers what is behind, 1 adds light to it.
    pub glow: f32,
    /// How far each particle's hue strays.
    pub vary: f32,
}
impl Default for Layer {
    fn default() -> Self {
        Layer { name: "Particles".into(), on: true, look: Look::Soft, source: Source::Point, area: Vec3::splat(0.5), rate: 30.0, burst: 0, delay: 0.0, life: [1.0, 1.5], speed: [1.0, 1.5], spread: 20.0, gravity: 0.0, drag: 0.0, swirl: 0.0, spin: 0.0, stretch: 0.0, size: [0.2, 0.2, 0.1], colors: [[1.0; 3]; 3], opacity: [1.0, 1.0, 0.0], glow: 0.0, vary: 0.0 }
    }
}
mod hex {
    use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer>(c: &[[f32; 3]; 3], s: S) -> Result<S::Ok, S::Error> { c.map(super::to_hex).serialize(s) }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<[[f32; 3]; 3], D::Error> {
        let v = <[String; 3]>::deserialize(d)?;
        let mut o = [[0.0; 3]; 3];
        for i in 0..3 { o[i] = super::from_hex(&v[i]).map_err(D::Error::custom)?; }
        Ok(o)
    }
}
pub fn to_hex(c: [f32; 3]) -> String { let k = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8); format!("#{:02X}{:02X}{:02X}", k[0], k[1], k[2]) }
pub fn from_hex(s: &str) -> Result<[f32; 3], String> {
    let h = s.trim_start_matches('#');
    let n = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6 && h.is_ascii()).ok_or("color must look like #C0392B")?;
    Ok([16, 8, 0].map(|k| ((n >> k) & 255) as f32 / 255.0))
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
pub struct Effect {
    /// Seconds before bursts play again.
    pub length: f32,
    pub layers: Vec<Layer>,
}
pub const MAX_LAYERS: usize = 8;
/// Most particles one layer keeps alive.
pub const MAX_LIVE: usize = 1500;

pub struct Particle { pub pos: Vec3, pub vel: Vec3, pub size: f32, pub col: [f32; 4], pub rot: f32, pub look: Look, pub glow: f32, pub stretch: f32, pub seed: f32 }

fn rnd(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA77).rotate_left(13);
    x ^= x >> 16; x = x.wrapping_mul(0x7FEB_352D); x ^= x >> 15; x = x.wrapping_mul(0x846C_A68B); x ^= x >> 16;
    (x >> 8) as f32 / 16_777_216.0
}
fn key(k: [f32; 3], u: f32) -> f32 { if u < 0.5 { k[0] + (k[1] - k[0]) * u * 2.0 } else { k[1] + (k[2] - k[1]) * (u * 2.0 - 1.0) } }
fn hue(c: [f32; 3], a: f32) -> [f32; 3] {
    let (s, k) = (a * TAU).sin_cos();
    let v = Vec3::from(c);
    let n = Vec3::splat(3f32.sqrt().recip());
    (v * k + n.cross(v) * s + n * n.dot(v) * (1.0 - k)).clamp(Vec3::ZERO, Vec3::ONE).to_array()
}

impl Layer {
    /// Hold every setting to what the app can draw.
    pub fn limit(&mut self) {
        let f = |v: &mut f32, a: f32, b: f32| *v = if v.is_finite() { v.clamp(a, b) } else { a };
        self.name = self.name.trim().chars().take(40).collect();
        if self.name.is_empty() { self.name = "Particles".into(); }
        for i in 0..3 { f(&mut self.area[i], 0.0, 500.0); f(&mut self.size[i], 0.0, 100.0); f(&mut self.opacity[i], 0.0, 1.0); }
        for (r, a, b) in [(&mut self.life, 0.05, 20.0), (&mut self.speed, 0.0, 500.0)] { f(&mut r[0], a, b); f(&mut r[1], a, b); if r[0] > r[1] { r.swap(0, 1); } }
        f(&mut self.rate, 0.0, 500.0);
        self.burst = self.burst.min(1000);
        f(&mut self.delay, 0.0, 30.0); f(&mut self.spread, 0.0, 180.0); f(&mut self.gravity, -200.0, 200.0); f(&mut self.drag, 0.0, 20.0);
        f(&mut self.swirl, 0.0, 50.0); f(&mut self.spin, -1440.0, 1440.0); f(&mut self.stretch, 0.0, 20.0); f(&mut self.glow, 0.0, 1.0); f(&mut self.vary, 0.0, 1.0);
    }
    /// Particle number `i`, `age` seconds after it was born, in the effect's own space.
    fn one(&self, i: u32, salt: u32, age: f32) -> Option<Particle> {
        let r = |k: u32| rnd(i, k + salt * 64);
        let life = self.life[0] + (self.life[1] - self.life[0]) * r(0);
        if age < 0.0 || age >= life { return None; }
        let u = age / life;
        let (a, h) = (r(1) * TAU, self.area * 0.5);
        let start = match self.source {
            Source::Point => Vec3::ZERO,
            Source::Disc => { let q = r(2).sqrt(); Vec3::new(a.cos() * q, a.sin() * q, 0.0) * h }
            Source::Ring => Vec3::new(a.cos(), a.sin(), 0.0) * h,
            Source::Ball => { let z = r(2) * 2.0 - 1.0; let q = (1.0 - z * z).sqrt(); Vec3::new(a.cos() * q, a.sin() * q, z) * r(3).cbrt() * h }
            Source::Box => (Vec3::new(r(1), r(2), r(3)) * 2.0 - 1.0) * h,
        };
        let z = 1.0 - r(4) * (1.0 - self.spread.to_radians().cos());
        let (q, b) = ((1.0 - z * z).max(0.0).sqrt(), r(5) * TAU);
        let v0 = Vec3::new(b.cos() * q, b.sin() * q, z) * (self.speed[0] + (self.speed[1] - self.speed[0]) * r(6));
        let (w, ph) = (Vec3::new(1.3 + r(7), 1.1 + r(8), 0.9 + r(9)) * 1.7, Vec3::new(r(10), r(11), r(12)) * TAU);
        // Gravity is left to the caller's world, so only the push is here.
        let d = self.drag;
        let at = |t: f32| {
            let e = if d < 0.01 { t } else { (1.0 - (-d * t).exp()) / d };
            let wob = (0..3).map(|k| (w[k] * t + ph[k]).sin() - ph[k].sin()).collect::<Vec<_>>();
            start + v0 * e + Vec3::new(wob[0], wob[1], wob[2] * 0.5) * self.swirl * 0.4 * (t / life).min(1.0)
        };
        let (p, n) = (at(age), at(age + 0.02));
        let col = [0, 1, 2].map(|c| key([self.colors[0][c], self.colors[1][c], self.colors[2][c]], u));
        let col = if self.vary > 0.0 { hue(col, (r(13) - 0.5) * self.vary) } else { col };
        Some(Particle { pos: p, vel: (n - p) / 0.02, size: key(self.size, u) * (0.8 + 0.4 * r(14)), col: [col[0], col[1], col[2], key(self.opacity, u)], rot: if self.spin != 0.0 || self.look == Look::Smoke { r(15) * TAU } else { 0.0 } + self.spin.to_radians() * age, look: self.look, glow: self.glow, stretch: self.stretch, seed: r(16) })
    }
    fn fall(&self, t: f32) -> (f32, f32) {
        let (g, d) = (self.gravity, self.drag);
        if d < 0.01 { (0.5 * g * t * t, g * t) } else { let e = (1.0 - (-d * t).exp()) / d; (g * (t - e) / d, g * e) }
    }
}

impl Effect {
    pub fn limit(&mut self) {
        self.length = if self.length.is_finite() { self.length.clamp(0.2, 60.0) } else { 3.0 };
        self.layers.truncate(MAX_LAYERS);
        self.layers.iter_mut().for_each(Layer::limit);
    }
    /// Everything alive at `t` seconds, placed in the world.
    pub fn at(&self, t: f64, pos: Vec3, rot: Quat, k: f32, out: &mut Vec<Particle>) {
        for (n, l) in self.layers.iter().enumerate().filter(|l| l.1.on) {
            let mut live = 0;
            let mut push = |i: u32, age: f64| {
                let age = age as f32;
                let Some(mut p) = l.one(i, n as u32, age) else { return };
                if live >= MAX_LIVE { return; }
                live += 1;
                let (z, v) = l.fall(age);
                p.pos = pos + (rot * p.pos + Vec3::Z * z) * k;
                p.vel = (rot * p.vel + Vec3::Z * v) * k;
                p.size *= k;
                out.push(p);
            };
            let old = l.life[1] as f64;
            if l.rate > 0.0 {
                let r = l.rate as f64;
                let last = (t * r).floor() as i64;
                let first = (((t - old) * r).ceil() as i64).max(0).max(last - MAX_LIVE as i64);
                for i in first..=last { push(i as u32, t - i as f64 / r); }
            }
            if l.burst > 0 {
                let len = self.length as f64;
                let t = t - l.delay as f64;
                let last = (t / len).floor() as i64;
                let first = (((t - old) / len).ceil() as i64).max(0);
                for c in (first..=last).rev() { for i in 0..l.burst { push((c as u32).wrapping_mul(4099).wrapping_add(i).wrapping_add(1 << 30), t - c as f64 * len); } }
            }
        }
    }
    /// Roughly the space it fills, from a few moments of it.
    pub fn bounds(&self, pos: Vec3, rot: Quat, k: f32) -> (Vec3, Vec3) {
        let mut l = vec![];
        for i in 1..=8 { self.at(self.length as f64 * i as f64 / 4.0, pos, rot, k, &mut l); }
        l.iter().filter(|p| p.col[3] > 0.02).fold((pos, pos), |(a, b), p| (a.min(p.pos - p.size * 0.5), b.max(p.pos + p.size * 0.5)))
    }
}

/// How a particle is drawn: position, corner, colour, look, glow, seed.
pub const STRIDE: usize = 12;
/// Camera-facing quads, farthest first.
pub fn quads(mut l: Vec<Particle>, eye: Vec3, right: Vec3, up: Vec3, fwd: Vec3) -> Vec<f32> {
    l.retain(|p| p.size > 1e-4 && p.col[3] > 0.003 && p.pos.is_finite());
    l.sort_by(|a, b| (b.pos - eye).dot(fwd).total_cmp(&(a.pos - eye).dot(fwd)));
    if l.len() > 8000 { l.drain(..l.len() - 8000); }
    let mut o = Vec::with_capacity(l.len() * 6 * STRIDE);
    for p in &l {
        let (mut x, mut y) = (right, up);
        let flat = p.vel - fwd * p.vel.dot(fwd);
        let mut long = 1.0;
        if p.stretch > 0.0 && flat.length() > 1e-3 { y = flat.normalize(); x = y.cross(fwd).normalize_or(right); long = 1.0 + p.stretch * flat.length() * 0.15; }
        else if p.rot != 0.0 { let (s, c) = p.rot.sin_cos(); (x, y) = (right * c + up * s, up * c - right * s); }
        let (x, y) = (x * p.size * 0.5, y * p.size * 0.5 * long.min(30.0));
        for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let q = p.pos + x * u + y * v;
            o.extend([q.x, q.y, q.z, u, v, p.col[0], p.col[1], p.col[2], p.col[3], p.look as u8 as f32, p.glow, p.seed]);
        }
    }
    o
}

pub const PRESETS: [&str; 12] = ["Fire", "Smoke", "Explosion", "Sparks", "Magic", "Portal", "Aura", "Fountain", "Rain", "Snow", "Fireflies", "Confetti"];
pub fn preset(name: &str) -> Option<Effect> {
    let c = |a: &str, b: &str, d: &str| [a, b, d].map(|s| from_hex(s).unwrap());
    let l = |n: &str| Layer { name: n.into(), ..Default::default() };
    let e = |length: f32, layers: Vec<Layer>| Some(Effect { length, layers });
    let v = Vec3::new;
    match PRESETS.iter().find(|p| p.eq_ignore_ascii_case(name)).copied()? {
        "Fire" => e(3.0, vec![
            Layer { look: Look::Smoke, source: Source::Disc, area: v(0.5, 0.5, 0.0), rate: 12.0, life: [2.0, 3.0], speed: [0.9, 1.3], spread: 10.0, swirl: 0.7, spin: 25.0, size: [0.5, 1.1, 1.7], colors: c("#2A2522", "#3A3835", "#4A4A4C"), opacity: [0.0, 0.28, 0.0], ..l("Smoke") },
            Layer { look: Look::Flame, source: Source::Disc, area: v(0.7, 0.7, 0.0), rate: 60.0, life: [0.6, 1.1], speed: [1.3, 2.1], spread: 9.0, swirl: 0.35, size: [0.75, 0.65, 0.12], colors: c("#FFC64A", "#FF7A1A", "#C22A08"), opacity: [0.0, 0.75, 0.0], glow: 0.85, ..l("Flames") },
            Layer { look: Look::Spark, source: Source::Disc, area: v(0.6, 0.6, 0.0), rate: 14.0, life: [1.0, 1.9], speed: [1.5, 2.8], spread: 16.0, swirl: 1.4, stretch: 0.6, size: [0.06, 0.05, 0.02], colors: c("#FFE08A", "#FF9A3C", "#FF4A12"), opacity: [1.0, 1.0, 0.0], glow: 1.0, ..l("Embers") },
        ]),
        "Smoke" => e(4.0, vec![Layer { look: Look::Smoke, source: Source::Disc, area: v(0.5, 0.5, 0.0), rate: 22.0, life: [2.5, 4.0], speed: [0.9, 1.4], spread: 10.0, drag: 0.15, swirl: 0.8, spin: 18.0, size: [0.4, 1.3, 2.2], colors: c("#8A8A8E", "#77777C", "#626268"), opacity: [0.0, 0.42, 0.0], ..l("Smoke") }]),
        "Explosion" => e(2.5, vec![
            Layer { look: Look::Smoke, source: Source::Ball, area: v(0.8, 0.8, 0.8), rate: 0.0, burst: 40, delay: 0.05, life: [1.2, 2.2], speed: [1.5, 5.0], spread: 180.0, gravity: 0.7, drag: 2.6, spin: 30.0, size: [0.7, 2.0, 2.6], colors: c("#5A4030", "#3A3634", "#2C2C2E"), opacity: [0.7, 0.45, 0.0], ..l("Smoke") },
            Layer { look: Look::Flame, source: Source::Ball, area: v(0.5, 0.5, 0.5), rate: 0.0, burst: 60, life: [0.35, 0.8], speed: [2.0, 8.0], spread: 180.0, drag: 4.0, spin: 60.0, size: [0.7, 1.5, 0.5], colors: c("#FFF0B0", "#FF8A20", "#B02406"), opacity: [1.0, 0.8, 0.0], glow: 0.9, ..l("Fireball") },
            Layer { look: Look::Spark, rate: 0.0, burst: 90, life: [0.6, 1.4], speed: [6.0, 14.0], spread: 180.0, gravity: -9.0, drag: 1.0, stretch: 1.2, size: [0.09, 0.07, 0.02], colors: c("#FFFFFF", "#FFC04A", "#FF5A14"), opacity: [1.0, 1.0, 0.0], glow: 1.0, ..l("Sparks") },
            Layer { look: Look::Soft, rate: 0.0, burst: 1, life: [0.22, 0.22], speed: [0.0, 0.0], size: [1.0, 7.0, 8.0], colors: c("#FFFFFF", "#FFD890", "#FF8030"), opacity: [1.0, 0.6, 0.0], glow: 1.0, ..l("Flash") },
        ]),
        "Sparks" => e(1.5, vec![Layer { look: Look::Spark, rate: 20.0, burst: 45, life: [0.5, 1.1], speed: [3.0, 7.0], spread: 40.0, gravity: -9.8, stretch: 1.3, size: [0.07, 0.06, 0.02], colors: c("#FFFFFF", "#FFC860", "#FF6A1A"), opacity: [1.0, 1.0, 0.0], glow: 1.0, ..l("Sparks") }]),
        "Magic" => e(3.0, vec![
            Layer { look: Look::Soft, source: Source::Ball, area: v(1.0, 1.0, 1.0), rate: 30.0, life: [1.0, 1.8], speed: [0.1, 0.5], spread: 180.0, gravity: 0.5, swirl: 1.2, size: [0.1, 0.45, 0.1], colors: c("#5A6CFF", "#A04AFF", "#3A1A9A"), opacity: [0.0, 0.35, 0.0], glow: 1.0, ..l("Haze") },
            Layer { look: Look::Star, source: Source::Ball, area: v(1.4, 1.4, 1.4), rate: 38.0, life: [0.7, 1.6], speed: [0.1, 0.5], spread: 180.0, gravity: 0.7, swirl: 1.6, spin: 70.0, size: [0.0, 0.26, 0.0], colors: c("#FFFFFF", "#9CC4FF", "#B06CFF"), opacity: [1.0, 1.0, 0.0], glow: 1.0, vary: 0.12, ..l("Glints") },
        ]),
        "Portal" => e(3.0, vec![
            Layer { look: Look::Soft, source: Source::Ring, area: v(2.6, 2.6, 0.0), rate: 130.0, life: [0.6, 1.1], speed: [0.1, 0.5], spread: 60.0, swirl: 0.6, size: [0.4, 0.3, 0.05], colors: c("#B8F0FF", "#2AA8FF", "#2040E0"), opacity: [0.0, 0.7, 0.0], glow: 1.0, ..l("Rim") },
            Layer { look: Look::Smoke, source: Source::Disc, area: v(2.2, 2.2, 0.0), rate: 26.0, life: [1.2, 2.0], speed: [0.0, 0.1], spread: 90.0, swirl: 0.5, spin: 90.0, size: [0.6, 1.2, 0.6], colors: c("#1A50C0", "#3080FF", "#102880"), opacity: [0.0, 0.3, 0.0], glow: 0.9, ..l("Surface") },
            Layer { look: Look::Spark, source: Source::Ring, area: v(2.6, 2.6, 0.0), rate: 26.0, life: [0.7, 1.5], speed: [0.8, 2.0], spread: 35.0, swirl: 1.0, stretch: 0.8, size: [0.07, 0.06, 0.0], colors: c("#FFFFFF", "#80D8FF", "#3060FF"), opacity: [1.0, 1.0, 0.0], glow: 1.0, ..l("Sparks") },
        ]),
        "Aura" => e(3.0, vec![
            Layer { look: Look::Flame, source: Source::Ring, area: v(1.7, 1.7, 0.0), rate: 170.0, life: [0.7, 1.2], speed: [1.5, 2.6], spread: 4.0, size: [0.55, 0.45, 0.1], colors: c("#FFF6B0", "#FFC52A", "#FF7A00"), opacity: [0.0, 0.5, 0.0], glow: 1.0, ..l("Energy") },
            Layer { look: Look::Spark, source: Source::Disc, area: v(2.0, 2.0, 0.0), rate: 22.0, life: [0.8, 1.5], speed: [1.5, 3.5], spread: 3.0, stretch: 1.4, size: [0.06, 0.06, 0.0], colors: c("#FFFFFF", "#FFE890", "#FFB020"), opacity: [1.0, 1.0, 0.0], glow: 1.0, ..l("Streaks") },
        ]),
        "Fountain" => e(3.0, vec![
            Layer { look: Look::Soft, rate: 220.0, life: [1.2, 1.5], speed: [6.0, 7.0], spread: 9.0, gravity: -9.8, stretch: 0.7, size: [0.1, 0.13, 0.16], colors: c("#E8F8FF", "#9CD4F8", "#6CB4E8"), opacity: [0.9, 0.75, 0.2], glow: 0.25, ..l("Water") },
            Layer { look: Look::Smoke, rate: 24.0, life: [0.8, 1.4], speed: [4.0, 6.0], spread: 14.0, gravity: -7.0, size: [0.2, 0.6, 0.9], colors: c("#FFFFFF", "#D8EEFA", "#C0E0F4"), opacity: [0.0, 0.16, 0.0], ..l("Mist") },
        ]),
        "Rain" => e(3.0, vec![Layer { look: Look::Spark, source: Source::Box, area: v(8.0, 8.0, 0.5), rate: 480.0, life: [0.65, 0.7], speed: [0.0, 0.0], gravity: -22.0, stretch: 3.0, size: [0.08, 0.08, 0.08], colors: c("#C8DCF0", "#C8DCF0", "#C8DCF0"), opacity: [0.2, 0.65, 0.65], ..l("Rain") }]),
        "Snow" => e(4.0, vec![Layer { look: Look::Soft, source: Source::Box, area: v(8.0, 8.0, 0.5), rate: 160.0, life: [5.0, 7.0], speed: [0.0, 0.1], spread: 180.0, gravity: -1.1, drag: 1.4, swirl: 1.5, size: [0.17, 0.17, 0.15], colors: c("#FFFFFF", "#FFFFFF", "#E8F0FF"), opacity: [0.0, 0.95, 0.0], ..l("Snow") }]),
        "Fireflies" => e(4.0, vec![Layer { look: Look::Soft, source: Source::Box, area: v(5.0, 5.0, 1.6), rate: 9.0, life: [3.0, 5.0], speed: [0.05, 0.2], spread: 180.0, swirl: 2.6, size: [0.05, 0.16, 0.05], colors: c("#F4FF8A", "#C8FF4A", "#7ACF20"), opacity: [0.0, 1.0, 0.0], glow: 1.0, ..l("Fireflies") }]),
        _ => e(3.0, vec![Layer { look: Look::Square, rate: 0.0, burst: 140, life: [2.0, 3.0], speed: [6.0, 10.0], spread: 28.0, gravity: -5.0, drag: 1.3, swirl: 1.6, spin: 320.0, size: [0.12, 0.12, 0.1], colors: c("#F05A5A", "#F05A5A", "#F05A5A"), opacity: [1.0, 1.0, 0.0], vary: 1.0, ..l("Confetti") }]),
    }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn presets_run_and_stay_within_reason() {
        for n in PRESETS {
            let e = preset(n).unwrap();
            let mut k = e.clone(); k.limit();
            assert!(k == e, "{n} is outside the limits");
            let s = serde_json::to_string(&e).unwrap();
            let b: Effect = serde_json::from_str(&s).unwrap();
            assert_eq!(b.layers.len(), e.layers.len());
            let mut seen = 0;
            for i in 0..40 {
                let mut l = vec![];
                e.at(i as f64 * 0.17, Vec3::ZERO, Quat::IDENTITY, 1.0, &mut l);
                seen = seen.max(l.len());
                assert!(l.len() <= MAX_LIVE * e.layers.len());
                for p in &l { assert!(p.pos.is_finite() && p.size >= 0.0 && p.col.iter().all(|c| (0.0..=1.0).contains(c)), "{n}"); }
            }
            assert!(seen > 3, "{n} shows nothing");
            let (a, z) = e.bounds(Vec3::ZERO, Quat::IDENTITY, 1.0);
            assert!((z - a).max_element() < 40.0, "{n} fills {:?}", z - a);
        }
    }
    #[test]
    fn a_moment_always_looks_the_same() {
        let e = preset("explosion").unwrap();
        let go = |t| { let mut l = vec![]; e.at(t, Vec3::X, Quat::IDENTITY, 2.0, &mut l); l.iter().map(|p| p.pos).collect::<Vec<_>>() };
        assert_eq!(go(0.4), go(0.4));
        assert!(go(-1.0).is_empty() && go(2.3).len() < go(0.3).len());
    }
}
