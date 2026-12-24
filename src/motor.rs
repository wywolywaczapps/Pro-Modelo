//! What a car sounds like as it drives: a recorded engine that follows its speed, gears and load, with the road, the
//! tires and the springs on top.
use crate::{clips::takes, sfx::RATE};

/// A thirtieth of a second.
pub const BLOCK: usize = RATE as usize / 30;
/// What the car is doing.
#[derive(Clone, Copy, Default, Debug)]
pub struct Now { pub kmh: f32, /** How far the pedal is down. */ pub go: f32, /** How hard a spring was just hit, 0 to 1. */ pub knock: f32, /** How much the tires slip, 0 to 1. */ pub slide: f32 }
/// The top of each gear in km/h.
const GEARS: [f32; 6] = [26.0, 48.0, 78.0, 118.0, 170.0, 260.0];
const GRAIN: usize = 4096;
const HOP: usize = GRAIN / 2;
/// The engine recording rises from this note to that one, in firings a second.
const NOTE: [f32; 2] = [57.0, 68.5];

struct Tape { s: Vec<f32>, at: f32, low: f32 }
impl Tape {
    fn new(name: &str) -> Tape { Tape { s: takes(name).first().map_or(vec![0.0; 2], |t| t.iter().map(|x| (x[0] + x[1]) * 0.5).collect()), at: 0.0, low: 0.0 } }
    fn read(&self, at: f32) -> f32 { let i = at as usize; if i + 1 >= self.s.len() { return 0.0; } let t = at - i as f32; self.s[i] + (self.s[i + 1] - self.s[i]) * t }
    /// Goes round for ever, blending its end into its start.
    fn round(&mut self, speed: f32, soft: f32) -> f32 {
        let n = self.s.len() as f32; let f = (n * 0.2).min(RATE as f32 * 0.4);
        let mut v = self.read(self.at);
        if self.at > n - f { let k = (self.at - (n - f)) / f; v = v * (1.0 - k).sqrt() + self.read(self.at - (n - f)) * k.sqrt(); }
        self.at += speed; if self.at >= n - 1.0 { self.at -= n - f; }
        self.low += (v - self.low) * soft; self.low
    }
}
struct Hit { at: f32, speed: f32, vol: f32, soft: f32, edge: f32, low: f32, deep: f32, gear: bool }
pub struct Motor { engine: Tape, bump: Tape, shift: Tape, wind: Tape, road: Tape, skid: Tape, hits: Vec<Hit>, now: Now, gear: usize, note: f32, load: f32, slide: f32, wait: f32, ready: Vec<f32>, tail: Vec<f32>, low: [f32; 2], deep: f32, rumble: f32, seed: u32, out: f32 }
impl Motor {
    pub fn new() -> Motor {
        let mut engine = Tape::new("Car accelerate");
        // As loud all the way through; how loud it gets is up to the pedal.
        let w = RATE as usize / 8;
        let s = &engine.s; let n = s.len();
        let sum: Vec<f64> = std::iter::once(0.0).chain(s.iter().scan(0.0, |a, x| { *a += (*x * *x) as f64; Some(*a) })).collect();
        engine.s = (0..n).map(|i| { let (a, b) = (i.saturating_sub(w), (i + w).min(n)); s[i] * 0.2 / (((sum[b] - sum[a]) / (b - a).max(1) as f64).sqrt() as f32).max(0.02) }).collect();
        Motor { engine, bump: Tape::new("Suspension bump"), shift: Tape::new("Gear shift"), wind: Tape::new("Wind rush"), road: Tape::new("Gravel road"), skid: Tape::new("Tire skid"), hits: vec![], now: Now::default(), gear: 0, note: 24.0, load: 0.0, slide: 0.0, wait: 0.0, ready: vec![], tail: vec![0.0; HOP], low: [0.0; 2], deep: 0.0, rumble: 0.0, seed: 1, out: 0.0 }
    }
    fn luck(&mut self) -> f32 { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5; self.seed as f32 / u32::MAX as f32 }
    /// The next bit of engine at the note it runs at now, laid over the last one where the two fit best.
    fn grain(&mut self) {
        let n = self.engine.s.len() as f32;
        let (a, b) = (0.25 * RATE as f32, (2.25 * RATE as f32).min(n * 0.8));
        let k = ((self.note - NOTE[0]) / (NOTE[1] - NOTE[0])).clamp(0.05, 0.9) + (self.luck() - 0.5) * 0.1;
        let speed = self.note / (NOTE[0] + (NOTE[1] - NOTE[0]) * k);
        let at = a + (b - a) * k;
        let turn = RATE as f32 / NOTE[0] * 2.0;
        let (mut best, mut top) = (at, f32::MIN);
        for i in 0..160 { let p = at + turn * i as f32 / 160.0; let mut c = 0.0; let mut e = 1e-6; for j in (0..HOP).step_by(12) { let v = self.engine.read(p + j as f32 * speed); c += v * self.tail[j]; e += v * v; } let c = c / e.sqrt(); if c > top { (best, top) = (p, c); } }
        let win = |i: usize| 0.5 - 0.5 * (i as f32 / GRAIN as f32 * std::f32::consts::TAU).cos();
        for i in 0..HOP { let v = self.engine.read(best + i as f32 * speed) * win(i); self.ready.push(self.tail[i] + v); }
        for i in 0..HOP { self.tail[i] = self.engine.read(best + (i + HOP) as f32 * speed) * win(i + HOP); }
    }
    pub fn set(&mut self, n: Now) {
        self.now = n;
        if n.knock > 0.05 && self.hits.len() < 12 { let k = n.knock.min(1.0); let r = self.luck(); self.hits.push(Hit { at: 0.0, speed: 0.55 + 0.12 * r, vol: 0.25 + 0.75 * k, soft: 0.10 + 0.16 * k, edge: 0.0, low: 0.0, deep: 0.0, gear: false }); }
    }
    pub fn block(&mut self) -> Vec<[f32; 2]> {
        let dt = BLOCK as f32 / RATE as f32;
        let v = self.now.kmh.abs();
        self.wait -= dt;
        let top = |g: usize| GEARS[g];
        // Harder on the pedal, it holds a gear for longer.
        let full = 0.62 + 0.34 * self.now.go.abs().min(1.0);
        let old = self.gear;
        if self.wait <= 0.0 { if self.gear + 1 < GEARS.len() && v > top(self.gear) * full { self.gear += 1; } else if self.gear > 0 && v < top(self.gear - 1) * full * 0.72 { self.gear -= 1; } }
        if self.gear != old { self.wait = 0.5; if self.hits.len() < 12 { self.hits.push(Hit { at: 0.0, speed: 1.0, vol: 0.10, soft: 0.25, edge: 0.0, low: 0.0, deep: 0.0, gear: true }); } }
        let to = (76.0 * v / top(self.gear)).max(25.0 + 14.0 * self.now.go.abs() * (1.0 - v / 12.0).max(0.0));
        self.note += (to - self.note) * (1.0 - (-dt * 11.0).exp());
        let pull = if self.wait > 0.35 { 0.1 } else { self.now.go.abs().min(1.0) };
        self.load += (pull - self.load) * (1.0 - (-dt * 9.0).exp());
        self.slide += (self.now.slide.clamp(0.0, 1.0) - self.slide) * (1.0 - (-dt * 12.0).exp());
        while self.ready.len() < BLOCK { self.grain(); }
        let e: Vec<f32> = self.ready.drain(..BLOCK).collect();
        let fast = (v / 110.0).min(1.3);
        let (vol, soft) = (0.62 + 0.3 * self.load + 0.1 * fast, 0.22 + 0.4 * self.load + 0.08 * fast);
        let e: Vec<f32> = e.into_iter().map(|x| { self.low[0] += (x - self.low[0]) * soft; self.low[1] += (self.low[0] - self.low[1]) * (soft * 1.6).min(1.0); let y = self.low[1]; self.deep += (y - self.deep) * 0.035; (self.deep * 0.6 + (y - self.deep) * 1.9) * vol }).collect();
        let mut o = Vec::with_capacity(BLOCK);
        for x in e {
            let w = self.wind.round(0.8 + 0.3 * fast, 0.12) * 0.55 * fast * fast;
            let r = self.road.round(0.7 + 0.5 * fast, 0.12) * 0.7 * fast.sqrt() * (v / 6.0).min(1.0) * 0.35;
            let s = if self.slide > 0.02 { self.skid.round(0.95, 0.4) * 0.5 * self.slide } else { 0.0 };
            let mut h = 0.0;
            for k in &mut self.hits { let t = if k.gear { &self.shift } else { &self.bump }; let q = t.read(k.at); k.edge += (q - k.edge) * (k.soft * 1.6).min(1.0); k.low += (k.edge - k.low) * k.soft; k.at += k.speed; k.deep += (k.low - k.deep) * 0.03; h += (k.at / 90.0).min(1.0) * k.vol * if k.gear { k.low } else { k.deep * 1.1 + (k.low - k.deep) * 2.0 }; }
            let m = x + w + r + s + h;
            self.rumble += (m - self.rumble) * 0.008; let m = (m - self.rumble) * 1.15;
            let m = if m.abs() > 0.6 { m.signum() * (0.6 + 0.35 * ((m.abs() - 0.6) / 0.35).tanh()) } else { m };
            // A little width from the wind.
            self.out = m; o.push([m + w * 0.25, m - w * 0.25]);
        }
        let (a, b) = (self.shift.s.len() as f32, self.bump.s.len() as f32);
        self.hits.retain(|k| k.at < if k.gear { a } else { b });
        o
    }
}
/// A whole drive, one `Now` for every thirtieth of a second.
pub fn drive(l: &[Now]) -> Vec<[f32; 2]> {
    let mut m = Motor::new();
    let mut o = Vec::with_capacity(l.len() * BLOCK);
    for n in l { m.set(*n); o.extend(m.block()); }
    let n = o.len(); let f = (RATE as usize / 5).min(n);
    for i in 0..f { let k = i as f32 / f as f32; for c in 0..2 { o[i][c] *= k.sqrt(); o[n - 1 - i][c] *= k; } }
    o
}

/// The car being driven right now, heard as it goes. Ends once the driver lets go of `live`.
pub struct Live { pub from: std::sync::Arc<std::sync::Mutex<Option<Now>>>, m: Motor, b: Vec<[f32; 2]>, i: usize, off: bool }
impl Live { pub fn new(from: std::sync::Arc<std::sync::Mutex<Option<Now>>>) -> Live { Live { from, m: Motor::new(), b: vec![], i: 0, off: false } } }
impl Iterator for Live {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.i >= self.b.len() * 2 {
            if self.off { return None; }
            let n = { let mut g = self.from.lock().unwrap(); let n = *g; if let Some(x) = g.as_mut() { x.knock = 0.0; } n };
            match n { Some(n) => { self.m.set(n); self.b = self.m.block(); } None => { self.b = self.m.block(); let n = self.b.len() as f32; for (i, x) in self.b.iter_mut().enumerate() { let k = 1.0 - i as f32 / n; x[0] *= k; x[1] *= k; } self.off = true; } }
            self.i = 0;
        }
        let v = self.b[self.i / 2][self.i % 2]; self.i += 1; Some(v)
    }
}
impl rodio::Source for Live {
    fn current_frame_len(&self) -> Option<usize> { None }
    fn channels(&self) -> u16 { 2 }
    fn sample_rate(&self) -> u32 { RATE }
    fn total_duration(&self) -> Option<std::time::Duration> { None }
}
#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn an_engine_climbs_and_never_breaks_up() {
        let l: Vec<Now> = (0..240).map(|i| Now { kmh: i as f32 * 0.5, go: 0.8, knock: if i % 60 == 30 { 0.8 } else { 0.0 }, slide: 0.0 }).collect();
        let t = std::time::Instant::now(); let o = drive(&l); println!("{:?} for 8 s", t.elapsed());
        assert_eq!(o.len(), 240 * BLOCK);
        assert!(o.iter().flatten().all(|x| x.is_finite() && x.abs() < 1.3));
        for (i, c) in o.chunks(BLOCK * 10).enumerate().skip(1).take(21) { let r = (c.iter().map(|x| x[0] * x[0]).sum::<f32>() / c.len() as f32).sqrt(); assert!(r > 0.02, "silent at {i}: {r}"); }
        // Loud, but not so loud that it breaks up.
        let hot = o.iter().filter(|x| x[0].abs() > 0.75).count() as f32 / o.len() as f32; println!("{hot} too loud"); assert!(hot < 0.004, "{hot}");
        // No clicks: one step is never a big jump.
        let (i, j) = o.windows(2).map(|w| (w[0][0] - w[1][0]).abs()).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap(); println!("biggest step {j} at frame {:.2}", i as f32 / BLOCK as f32); assert!(j < 0.35, "{j}");
    }
}
