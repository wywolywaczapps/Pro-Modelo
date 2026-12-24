//! Daylight and lamps.
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// The world's own light, kept with the project.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Sky { /** Hour of the day. */ pub time: f32, pub sun: f32, pub shadows: bool, pub base: bool }
impl Default for Sky { fn default() -> Self { Sky { time: 14.0, sun: 1.0, shadows: true, base: true } } }

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Bulb { Point, Spot }
/// A lamp. Spots shine down their own Z.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Lamp { pub kind: Bulb, pub color: [f32; 3], pub power: f32, pub range: f32, /** Width of a spot's cone in degrees. */ pub angle: f32 }
impl Lamp {
    pub fn new(kind: Bulb) -> Lamp { Lamp { kind, color: [1.0, 0.86, 0.66], power: 2.0, range: 12.0, angle: 60.0 } }
    pub fn limit(&mut self) {
        let f = |v: f32, a: f32, b: f32| if v.is_finite() { v.clamp(a, b) } else { a };
        self.color = self.color.map(|c| f(c, 0.0, 1.0));
        (self.power, self.range, self.angle) = (f(self.power, 0.0, 100.0), f(self.range, 0.1, 1000.0), f(self.angle, 1.0, 170.0));
    }
}

/// Everything the shaders need, in linear light.
#[derive(Clone, Copy, Default)]
pub struct Day { pub dir: Vec3, pub sun: Vec3, pub up: Vec3, pub down: Vec3, pub top: Vec3, pub low: Vec3 }
impl Sky {
    pub fn limit(&mut self) { self.time = if self.time.is_finite() { self.time.rem_euclid(24.0) } else { 14.0 }; self.sun = if self.sun.is_finite() { self.sun.clamp(0.0, 5.0) } else { 1.0 }; }
    pub fn day(&self) -> Day {
        let v = Vec3::new;
        let a = (self.time - 6.0) / 12.0 * std::f32::consts::PI;
        let s = a.sin();
        let step = |a: f32, b: f32, x: f32| { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
        let (day, dusk) = (step(-0.12, 0.3, s), (-(s / 0.22).powi(2)).exp());
        let (dir, sun) = if s > 0.0 { (v(a.cos() * 0.75, -0.45, s.max(0.05)), v(1.3, 0.5, 0.18).lerp(v(1.0, 0.95, 0.86), step(0.0, 0.5, s)) * step(0.0, 0.12, s) * self.sun) } else { (v(0.4, -0.5, 0.9), v(0.05, 0.07, 0.13) * step(0.0, 0.12, -s) * self.sun) };
        Day {
            dir: dir.normalize(), sun, up: v(0.03, 0.04, 0.075).lerp(v(0.40, 0.45, 0.52), day), down: v(0.015, 0.016, 0.022).lerp(v(0.21, 0.20, 0.19), day),
            top: v(0.004, 0.006, 0.018).lerp(v(0.09, 0.26, 0.66), day), low: v(0.012, 0.018, 0.04).lerp(v(0.50, 0.68, 0.88), day).lerp(v(0.85, 0.36, 0.14), dusk * 0.65),
        }
    }
}
