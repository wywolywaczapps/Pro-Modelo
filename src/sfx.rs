//! Sound effects made from how real things sound: struck bodies ringing in their own uneven tones, air and water as
//! moving noise, engines as trains of small blasts, and a room around it all. No plain beeps.
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

pub const RATE: u32 = 44_100;
const R: f32 = RATE as f32;
pub const MAX_LAYERS: usize = 16;
pub const MAX_SECONDS: f32 = 30.0;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind { /** Something struck. */ Impact, /** Moving air: wind, a pass-by, breath. */ Air, /** A deep pressure wave with a boiling tail. */ Blast, /** Many tiny snaps: fire, gravel, debris. */ Crackle, /** Drops and bubbles. */ Water, /** A motor turning over. */ Engine, /** An animal's throat. */ Growl, /** Two surfaces rubbing. */ Scrape }
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Stuff { Wood, Metal, Glass, Stone, Plastic, Drum, Dirt }
/// One ingredient. Times in seconds, pitches in hertz.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub name: String, pub on: bool,
    /// The recording it plays. Older projects have none, and work theirs out from the settings below.
    #[serde(skip_serializing_if = "String::is_empty")] pub recording: String,
    /// Seconds into the recording to begin, how fast it plays (which also shifts its pitch), and how muffled it is, 0 to 1.
    pub start: f32, pub speed: f32, pub muffle: f32, pub reverse: bool,
    pub kind: Kind, pub material: Stuff,
    pub at: f32, pub length: f32, pub volume: f32,
    /// Start and end. For an impact, the lowest tone of the body; for air, the middle of the noise; for an engine, firings a second.
    pub pitch: [f32; 2],
    /// Share of the length spent fading in, and how fast it dies away after.
    pub attack: f32, pub fade: f32,
    /// 0 dull to 1 bright.
    pub bright: f32,
    /// How rough, dirty or unsteady it is.
    pub rough: f32,
    /// How many times it happens, the time between, and how uneven that is.
    pub repeat: u32, pub gap: f32, pub uneven: f32,
    /// Snaps or drops a second, for crackle and water.
    pub density: f32,
    /// Left -1 to right 1, at the start and end.
    pub pan: [f32; 2],
}
impl Default for Layer {
    fn default() -> Self { Layer { name: "Layer".into(), on: true, recording: String::new(), start: 0.0, speed: 1.0, muffle: 0.0, reverse: false, kind: Kind::Impact, material: Stuff::Wood, at: 0.0, length: 1.0, volume: 0.8, pitch: [200.0, 200.0], attack: 0.0, fade: 1.0, bright: 0.5, rough: 0.3, repeat: 1, gap: 0.5, uneven: 0.1, density: 20.0, pan: [0.0, 0.0] } }
}
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sound {
    pub name: String, pub length: f32, pub volume: f32, pub looped: bool,
    /// How much of the room is heard, and how big the room is, both 0 to 1.
    pub room: f32, pub space: f32,
    pub seed: u32,
    pub layers: Vec<Layer>,
    /// Seconds into the animation at which it plays.
    pub plays: Vec<f32>,
}
impl Default for Sound { fn default() -> Self { Sound { name: "Sound".into(), length: 2.0, volume: 0.8, looped: false, room: 0.2, space: 0.3, seed: 1, layers: vec![], plays: vec![] } } }

fn lim(v: &mut f32, a: f32, b: f32) { *v = if v.is_finite() { v.clamp(a, b) } else { a }; }
impl Sound {
    pub fn limit(&mut self) {
        lim(&mut self.length, 0.05, MAX_SECONDS); lim(&mut self.volume, 0.0, 1.0); lim(&mut self.room, 0.0, 1.0); lim(&mut self.space, 0.0, 1.0);
        self.name = self.name.chars().filter(|c| !c.is_control()).take(60).collect();
        self.layers.truncate(MAX_LAYERS);
        self.plays.retain(|t| (0.0..=120.0).contains(t));
        self.plays.truncate(200);
        for l in &mut self.layers {
            lim(&mut l.at, 0.0, MAX_SECONDS); lim(&mut l.length, if l.recording.is_empty() { 0.005 } else { 0.0 }, MAX_SECONDS); lim(&mut l.start, 0.0, 60.0); lim(&mut l.speed, 0.1, 6.0); lim(&mut l.muffle, 0.0, 1.0); lim(&mut l.volume, 0.0, 2.0);
            for p in &mut l.pitch { lim(p, 1.0, 16_000.0); }
            lim(&mut l.attack, 0.0, 1.0); lim(&mut l.fade, 0.0, 20.0); lim(&mut l.bright, 0.0, 1.0); lim(&mut l.rough, 0.0, 1.0);
            l.repeat = l.repeat.clamp(1, 200); lim(&mut l.gap, 0.01, 10.0); lim(&mut l.uneven, 0.0, 1.0); lim(&mut l.density, 0.1, 2000.0);
            for p in &mut l.pan { lim(p, -1.0, 1.0); }
        }
    }
    /// Seconds before its first strike is heard. Sounds are started this much early, so they land on the beat.
    pub fn lead(&self) -> f32 { self.layers.iter().filter(|l| l.on && !l.recording.is_empty()).flat_map(|l| crate::clips::takes(&l.recording).into_iter().map(move |t| early(l, &t))).fold(0.0, f32::max) }
    /// How long it needs to be for everything in it to be heard.
    pub fn natural(&self) -> f32 {
        let f = |l: &Layer| l.at + (l.repeat - 1) as f32 * l.gap + if l.length > 0.0 { l.length } else { crate::clips::takes(&l.recording).iter().map(|t| (t.len() as f32 / R - l.start).max(0.05) / l.speed).fold(0.05, f32::max) };
        self.layers.iter().filter(|l| l.on).map(f).fold(0.05, f32::max).min(MAX_SECONDS)
    }
    /// Stereo, interleaved.
    pub fn render(&self) -> Vec<f32> {
        let n = (self.length * R) as usize;
        let tail = if self.looped { 0 } else { (self.room * (0.4 + self.space * 3.0) * R) as usize };
        let mut o = vec![[0.0f32; 2]; n + tail];
        let lead = self.lead();
        for (i, l) in self.layers.iter().enumerate().filter(|(_, l)| l.on) {
            let mut r = Rng(self.seed.wrapping_mul(7919).wrapping_add(i as u32 * 104_729) | 1);
            let mut at = l.at;
            let tapes = if l.recording.is_empty() { vec![] } else { crate::clips::takes(&l.recording) };
            let mut last = None;
            for k in 0..l.repeat {
                let mut s = (at * R) as usize;
                if s >= n { break; }
                let m = ((l.length * R) as usize).min(n + tail - s).max(1);
                // No two hits are ever quite the same.
                let v = if l.repeat > 1 { 1.0 - r.up() * 0.35 * l.uneven.max(0.15) } else { 1.0 };
                let tune = 1.0 + if k > 0 { r.both() * 0.08 * (0.3 + l.uneven) } else { 0.0 };
                if !l.recording.is_empty() {
                    if tapes.is_empty() { break; }
                    let t = if tapes.len() > 1 { let mut t = r.0 as usize % tapes.len(); if Some(t) == last { t = (t + 1) % tapes.len(); } last = Some(t); r.up(); &tapes[t] } else { &tapes[0] };
                    // Every layer strikes together, however long its recording takes to get going.
                    s += ((lead - early(l, t)).max(0.0) * R) as usize;
                    if s >= n + tail { break; }
                    let b = tape(l, t, tune, n + tail - s);
                    let m = b.len();
                    for (j, x) in b.iter().enumerate() {
                        let p = l.pan[0] + (l.pan[1] - l.pan[0]) * j as f32 / m as f32;
                        let g = v * l.volume;
                        o[s + j][0] += x[0] * g * (1.0 - p).min(1.0); o[s + j][1] += x[1] * g * (1.0 + p).min(1.0);
                    }
                    at += l.gap * (1.0 + r.both() * l.uneven);
                    continue;
                }
                let b = one(l, m, tune, &mut r);
                for (j, x) in b.iter().enumerate() {
                    let p = l.pan[0] + (l.pan[1] - l.pan[0]) * j as f32 / m as f32;
                    let a = (p + 1.0) * PI / 4.0;
                    // Close the end so nothing pops.
                    let g = x * v * l.volume * ((m - j) as f32 / 300.0).min(1.0);
                    o[s + j][0] += g * a.cos() * 1.3; o[s + j][1] += g * a.sin() * 1.3;
                }
                at += l.gap * (1.0 + r.both() * l.uneven);
            }
        }
        if self.room > 0.0 { room(&mut o, self.room, self.space, self.looped); }
        if self.looped { let f = (n / 8).min(RATE as usize / 2); let c = o.clone(); for i in 0..f { let t = i as f32 / f as f32; for k in 0..2 { o[i][k] = c[i][k] * t.sqrt() + c[n - f + i][k] * (1.0 - t).sqrt(); } } o.truncate(n - f); }
        // Loud parts bend instead of clipping, the way air and speakers do.
        let top = o.iter().flatten().fold(1e-6f32, |a, x| a.max(x.abs()));
        // Recordings keep the strength they were given, so a quiet sound stays quiet.
        if self.layers.iter().any(|l| !l.recording.is_empty()) { return o.into_iter().flatten().map(|x| { let x = x * self.volume; if x.abs() > 0.6 { x.signum() * (0.6 + 0.32 * ((x.abs() - 0.6) / 0.32).tanh()) } else { x } }).collect(); }
        let k = 1.5 / top;
        o.into_iter().flatten().map(|x| (x * k).tanh() / 1.5f32.tanh() * 0.89 * self.volume).collect()
    }
    /// A WAV file, 16 bit stereo.
    pub fn wav(&self) -> Vec<u8> { wav(&self.render()) }
}
pub fn wav(s: &[f32]) -> Vec<u8> {
    let n = s.len() as u32 * 2;
    let mut b = Vec::with_capacity(n as usize + 44);
    for x in [&b"RIFF"[..], &(36 + n).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &2u16.to_le_bytes(), &RATE.to_le_bytes(), &(RATE * 4).to_le_bytes(), &4u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &n.to_le_bytes()] { b.extend_from_slice(x); }
    for x in s { b.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()); }
    b
}

struct Rng(u32);
impl Rng {
    fn up(&mut self) -> f32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; self.0 as f32 / u32::MAX as f32 }
    fn both(&mut self) -> f32 { self.up() * 2.0 - 1.0 }
}
/// Lets a band of tones through. Stays steady while the band moves.
#[derive(Default, Clone, Copy)]
struct Band { a: f32, b: f32 }
impl Band {
    /// Low, middle and high part of the sound. `q` is how narrow.
    fn run(&mut self, x: f32, hz: f32, q: f32) -> (f32, f32, f32) {
        let g = (PI * hz.clamp(10.0, R * 0.45) / R).tan();
        let k = 1.0 / q.max(0.1);
        let h = (x - (g + k) * self.a - self.b) / (1.0 + g * (g + k));
        let m = g * h + self.a; self.a = g * h + m;
        let l = g * m + self.b; self.b = g * m + l;
        (l, m, h)
    }
}
/// Slow drifting between -1 and 1, like gusts.
struct Drift { a: f32, b: f32, t: f32, hz: f32 }
impl Drift {
    fn new(r: &mut Rng, hz: f32) -> Drift { Drift { a: r.both(), b: r.both(), t: 0.0, hz } }
    fn next(&mut self, r: &mut Rng) -> f32 { self.t += self.hz / R; if self.t >= 1.0 { self.t -= 1.0; self.a = self.b; self.b = r.both(); } let t = self.t * self.t * (3.0 - 2.0 * self.t); self.a + (self.b - self.a) * t }
}
/// How a body rings: tones over the lowest, how loud, and seconds until the lowest dies away at 200 Hz.
fn body(m: Stuff) -> (&'static [f32], f32, f32, f32) {
    // Ratios, ring time, loss of high tones, share of contact noise.
    match m {
        Stuff::Wood => (&[1.0, 2.57, 4.0, 4.95, 6.27, 8.15, 9.9, 12.4], 0.075, 1.0, 0.55),
        Stuff::Metal => (&[1.0, 1.52, 2.41, 2.76, 3.61, 4.33, 5.40, 6.28, 7.35, 8.93, 10.4, 12.7, 14.9, 17.8], 0.9, 0.32, 0.25),
        Stuff::Glass => (&[1.0, 2.32, 3.1, 4.25, 5.63, 6.63, 8.2, 9.38, 11.7], 0.35, 0.45, 0.3),
        Stuff::Stone => (&[1.0, 1.83, 2.9, 3.7, 5.2, 6.9, 8.8], 0.03, 0.8, 0.9),
        Stuff::Plastic => (&[1.0, 2.1, 3.4, 4.7, 6.3], 0.04, 1.2, 0.5),
        Stuff::Drum => (&[1.0, 1.59, 2.14, 2.30, 2.65, 2.92, 3.5], 0.32, 0.9, 0.35),
        Stuff::Dirt => (&[1.0, 1.7, 2.6], 0.02, 1.0, 1.5),
    }
}
fn one(l: &Layer, n: usize, tune: f32, r: &mut Rng) -> Vec<f32> {
    let mut o = vec![0.0f32; n];
    let len = n as f32 / R;
    let hz = |t: f32| l.pitch[0] * (l.pitch[1] / l.pitch[0]).powf(t) * tune;
    // Rise, then die away. A fade of 0 holds.
    let env = |i: usize| { let t = i as f32 / n as f32; let a = if t < l.attack { let k = t / l.attack; k * k * (3.0 - 2.0 * k) } else { 1.0 }; let d = ((t - l.attack) / (1.0 - l.attack).max(1e-3)).clamp(0.0, 1.0); a * (-d * l.fade * 3.0).exp() * (1.0 - d.powi(8)) };
    match l.kind {
        Kind::Impact => {
            let (m, ring, loss, touch) = body(l.material);
            for k in m {
                // Every body is a little out of true, and each hit wakes its tones differently.
                let f = hz(0.0) * k * (1.0 + r.both() * 0.018 * (0.4 + l.rough));
                if f > R * 0.45 { continue; }
                let life = ring * (200.0 / f.max(40.0)).powf(loss * 0.6) * (0.75 + r.up() * 0.5) / l.fade.max(0.05) * (l.length * 2.0).clamp(0.4, 4.0);
                let v = (0.35 + r.up() * 0.65) * k.powf(-1.5 + l.bright * 1.35);
                let (bend, w0, beat) = (l.pitch[1] / l.pitch[0], r.up() * TAU, 0.3 + r.up() * 3.0);
                let mut p = w0;
                for (i, x) in o.iter_mut().enumerate() {
                    let t = i as f32 / R;
                    let e = (-t / life).exp();
                    if e < 1e-4 { break; }
                    p += TAU * f * bend.powf(1.0 - (-t * 14.0).exp()) / R;
                    // Paired tones close together beat, which is what makes metal shimmer.
                    let s = if l.material == Stuff::Metal { 1.0 + 0.25 * (TAU * beat * t + w0).sin() } else { 1.0 };
                    *x += p.sin() * e * v * s * (t * 2500.0).min(1.0);
                }
            }
            // The contact itself: a short burst of scraping surfaces.
            let (mut b, mut c) = (Band::default(), Band::default());
            let dur = 0.003 + l.rough * 0.03;
            for (i, x) in o.iter_mut().enumerate() { let t = i as f32 / R; let e = (-t / dur).exp(); if e < 1e-4 { break; } let w = r.both(); let (lo, ..) = b.run(w, 500.0 + l.bright * 9000.0, 0.7); let (_, mid, _) = c.run(lo, hz(0.0).clamp(120.0, 2500.0) * 2.0, 0.6); *x += (lo * 0.5 + mid) * e * touch * 2.2; }
        }
        Kind::Air => {
            let mut b = [Band::default(); 3];
            let (mut d, mut g) = (Drift::new(r, 0.9 + l.rough * 5.0), Drift::new(r, 0.35 + l.rough * 2.0));
            let (mut brown, q) = (0.0, 0.5 + (1.0 - l.bright) * 1.6);
            for (i, x) in o.iter_mut().enumerate() {
                let f = hz(i as f32 / n as f32) * 2f32.powf(d.next(r) * l.rough * 0.9);
                let w = r.both(); brown = brown * 0.985 + w * 0.12;
                let s = b[0].run(w * 0.5 + brown, f, q).1 + b[1].run(w, f * 2.3, 1.2).1 * 0.35 * l.bright + b[2].run(brown, f * 0.45, 0.8).0 * 0.4;
                *x = s * env(i) * (1.0 + g.next(r) * l.rough * 0.7).max(0.05);
            }
        }
        Kind::Blast => {
            let (mut b, mut c, mut lo, mut p) = (Band::default(), Band::default(), 0.0f32, 0.0f32);
            let mut g = Drift::new(r, 18.0);
            for (i, x) in o.iter_mut().enumerate() {
                let t = i as f32 / R; let k = t / len;
                let w = r.both(); lo = lo * 0.992 + w * 0.09;
                // The fireball cools: bright at first, then only the deep part is left.
                let cut = 90.0 + (600.0 + l.bright * 9000.0) * (-k * 9.0).exp() + 500.0 * l.bright * (-k * 2.5).exp();
                let boil = 1.0 + g.next(r) * 0.55 * l.rough.max(0.2);
                p += TAU * (hz(k).clamp(18.0, 400.0)) * (1.0 + 2.5 * (-t * 28.0).exp()) / R;
                let crack = (-t * 260.0).exp() * w * (0.6 + l.bright * 1.6);
                *x = (b.run(w * 0.45 + lo * 1.6, cut, 0.7).0 * boil * (-k * (2.0 + l.fade * 2.5)).exp() * 1.4 + p.sin() * (-k * (4.0 + l.fade * 3.0)).exp() * 0.9 + c.run(crack, 5200.0, 0.6).0) * (t * 1500.0).min(1.0) * (1.0 - k.powi(6));
            }
        }
        Kind::Crackle | Kind::Water => {
            let mut at = 0.0f32;
            while (at as usize) < n {
                let s = at as usize;
                let e = env(s);
                if l.kind == Kind::Water {
                    // A drop traps a bubble, which rings and rises as it shrinks.
                    let big = r.up().powi(2);
                    let f = hz(s as f32 / n as f32) * (0.5 + r.up() * 1.9) / (0.6 + big);
                    let (life, up, v) = (0.006 + 6.0 / f.max(80.0) * (0.5 + r.up()), r.up() * (0.1 + l.rough * 0.9), e * (0.25 + r.up()) * (0.4 + big));
                    let mut p = 0.0;
                    for (j, x) in o[s..].iter_mut().take((life * 7.0 * R) as usize).enumerate() { let t = j as f32 / R; p += TAU * f * (1.0 + up * t / life * 0.35) / R; *x += p.sin() * (-t / life).exp() * v * (t * 1800.0).min(1.0) * 0.6; }
                } else {
                    let (f, v) = (hz(s as f32 / n as f32) * (0.35 + r.up() * 2.2), e * (r.up().powf(3.0 - l.rough * 2.0) + 0.08));
                    let (life, mut b) = (0.0008 + r.up() * 0.006 * (1.2 - l.bright), Band::default());
                    for (j, x) in o[s..].iter_mut().take((life * 9.0 * R) as usize + 4).enumerate() { let t = j as f32 / R; let w = r.both() * (-t / life).exp(); let (lo, mid, _) = b.run(w, f, 1.6); *x += (mid * 1.8 + lo * 0.4) * v; }
                }
                at += R / l.density * -(r.up().max(1e-4)).ln();
            }
            if l.kind == Kind::Water && l.density > 60.0 { let mut b = Band::default(); for (i, x) in o.iter_mut().enumerate() { *x += b.run(r.both(), 1200.0 + l.bright * 5000.0, 0.5).1 * env(i) * 0.22 * (l.density / 600.0).min(1.0); } }
        }
        Kind::Engine => {
            // Each firing is a small blast into a pipe, and no two are alike.
            let (mut ph, mut v, mut t0, mut b, mut c, mut e2) = (0.0f32, 1.0f32, 0.0f32, [Band::default(); 3], Band::default(), Drift::new(r, 7.0));
            for (i, x) in o.iter_mut().enumerate() {
                let f = hz(i as f32 / n as f32) * (1.0 + e2.next(r) * 0.04 * l.rough);
                ph += f / R;
                if ph >= 1.0 { ph -= 1.0; v = 1.0 - r.up() * (0.15 + l.rough * 0.5); t0 = 0.0; }
                t0 += 1.0 / R;
                let w = r.both();
                let push = (-t0 * (f * 5.0).max(60.0)).exp() * v * (t0 * 3000.0).min(1.0);
                let s = push * (1.0 + w * (0.3 + l.rough));
                let y = b[0].run(s, 95.0 + f * 0.6, 2.2).1 * 1.6 + b[1].run(s, 240.0 + f * 1.4, 2.5).1 + b[2].run(s, 620.0 + l.bright * 1800.0, 1.5).1 * (0.3 + l.bright);
                *x = ((y * 2.4).tanh() + c.run(w, 2600.0, 0.8).1 * 0.09 * l.rough * (0.4 + push)) * env(i);
            }
        }
        Kind::Growl => {
            let (mut ph, mut b, mut d, mut j) = (0.0f32, [Band::default(); 4], Drift::new(r, 9.0), Drift::new(r, 32.0));
            let mut m = Drift::new(r, 2.2);
            for (i, x) in o.iter_mut().enumerate() {
                let k = i as f32 / n as f32;
                let f = hz(k) * (1.0 + d.next(r) * 0.12 * l.rough + j.next(r) * 0.22 * l.rough);
                ph = (ph + f / R).fract();
                let w = r.both();
                // Folds of the throat snapping shut, with breath leaking through.
                let s = (1.0 - ph).powi(3) * 2.0 - 0.5 + w * (0.15 + l.rough * 0.5) * (1.0 - ph);
                let open = 1.0 + m.next(r) * 0.25 + (k * PI).sin() * 0.45;
                let y = b[0].run(s, 330.0 * open, 4.0).1 + b[1].run(s, 860.0 * open, 5.0).1 * 0.6 + b[2].run(s, 2100.0, 4.0).1 * 0.35 * l.bright + b[3].run(s, 140.0, 1.0).0 * 0.6;
                *x = (y * 1.8).tanh() * env(i);
            }
        }
        Kind::Scrape => {
            let (m, ..) = body(l.material);
            let mut b = vec![Band::default(); m.len().min(7)];
            let (mut st, mut hold, mut d, mut pr) = (0.0f32, 0.0f32, Drift::new(r, 11.0), Drift::new(r, 3.0));
            for (i, x) in o.iter_mut().enumerate() {
                hold -= 1.0;
                // Surfaces catch and slip.
                if hold <= 0.0 { st = r.both(); hold = R / (900.0 + l.bright * 7000.0) * (0.3 + r.up() * 1.4 * (0.4 + l.rough)); }
                let s = st * (1.0 + d.next(r) * l.rough) * (0.7 + pr.next(r) * 0.3) + r.both() * 0.25;
                let f = hz(i as f32 / n as f32);
                let q = if l.material == Stuff::Metal || l.material == Stuff::Glass { 14.0 } else { 3.0 };
                *x = b.iter_mut().zip(m).map(|(b, k)| b.run(s, (f * k).min(15_000.0), q).1 / (1.0 + k * (0.5 - l.bright * 0.4))).sum::<f32>() * env(i);
            }
        }
    }
    // Every layer arrives equally loud, so volume means the same for all of them.
    let top = o.iter().fold(1e-6f32, |a, x| a.max(x.abs()));
    o.iter_mut().for_each(|x| *x /= top);
    o
}

/// First echoes off the walls, then a dense tail that loses its high tones, different in each ear.
/// How long a recording takes to strike. Slow swells have no strike to wait for.
fn early(l: &Layer, t: &[[f32; 2]]) -> f32 {
    if l.reverse || l.start > 0.0 { return 0.0; }
    let w = RATE as usize / 200;
    let e: Vec<f32> = t.chunks(w).take(200).map(|c| c.iter().flatten().fold(0.0f32, |a, x| a.max(x.abs()))).collect();
    let top = t.iter().flatten().fold(0.0f32, |a, x| a.max(x.abs()));
    let k = e.iter().position(|x| *x > top * 0.5).unwrap_or(0) as f32 * 0.005 / l.speed;
    if k < 0.3 { k } else { 0.0 }
}
/// A recording as the layer wants it: cut, sped up or slowed, turned around, muffled, and faded at its ends.
fn tape(l: &Layer, t: &[[f32; 2]], tune: f32, room: usize) -> Vec<[f32; 2]> {
    let from = ((l.start * R) as usize).min(t.len().saturating_sub(200));
    let t = &t[from..];
    let speed = (l.speed * tune).max(0.05) as f64;
    let own = ((t.len() as f64 / speed) as usize).max(1);
    let want = if l.length > 0.0 { (l.length * R) as usize } else { own };
    // Overlap copies where more is wanted than there is.
    let lap = (own / 5).min(RATE as usize / 2);
    let turn = own - lap;
    let n = want.min(room).max(1);
    let get = |i: usize| -> [f32; 2] { let i = if l.reverse { own - 1 - i } else { i }; let x = i as f64 * speed; let j = x as usize; let k = (x - j as f64) as f32; let (a, b) = (t[j.min(t.len() - 1)], t[(j + 1).min(t.len() - 1)]); [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k] };
    let fill = want > own + own / 20;
    let mut o: Vec<[f32; 2]> = (0..n).map(|i| {
        if !fill || turn < 50 { return if i < own { get(i) } else { [0.0; 2] }; }
        let i = if i < own { i } else { lap + (i - lap) % turn };
        if i >= turn { let k = (i - turn) as f32 / lap as f32; let (a, b) = (get(i), get(i - turn)); let (p, q) = ((1.0 - k).sqrt(), k.sqrt()); [a[0] * p + b[0] * q, a[1] * p + b[1] * q] } else { get(i) }
    }).collect();
    if l.muffle > 0.0 { let hz = 18_000.0 * 0.012f32.powf(l.muffle); let mut b = [Band::default(); 2]; for x in &mut o { for k in 0..2 { x[k] = b[k].run(x[k], hz, 0.7).0; } } }
    let (up, down) = (((l.attack * n as f32) as usize).max(40), (n / 4).min(RATE as usize / 40).max(1));
    for i in 0..n { let g = (i as f32 / up as f32).min(1.0) * ((n - i) as f32 / down as f32).min(1.0); o[i][0] *= g; o[i][1] *= g; }
    o
}
fn room(o: &mut [[f32; 2]], wet: f32, space: f32, looped: bool) {
    let size = 0.35 + space * 1.9;
    let t60 = 0.25 + space * space * 4.5;
    let len = [1117usize, 1399, 1723, 2053, 2389, 2777, 3181, 3571].map(|n| (n as f32 * size) as usize + 1);
    let mut line: Vec<Vec<f32>> = len.iter().map(|n| vec![0.0; *n]).collect();
    let gain = len.map(|n| 10f32.powf(-3.0 * n as f32 / R / t60));
    let (mut low, mut at) = ([0.0f32; 8], [0usize; 8]);
    let dry = o.to_vec();
    let early: Vec<(usize, f32, usize)> = [(7.1, 0.6, 0), (11.3, 0.5, 1), (17.9, 0.42, 1), (23.7, 0.36, 0), (31.1, 0.28, 1), (41.9, 0.22, 0)].map(|(ms, g, k): (f32, f32, usize)| ((ms * size * R / 1000.0) as usize, g, k)).into();
    for pass in 0..if looped { 2 } else { 1 } {
        for i in 0..o.len() {
            let x = (dry[i][0] + dry[i][1]) * 0.5;
            let mut v = [0.0f32; 8];
            for k in 0..8 { v[k] = line[k][at[k]]; low[k] += (v[k] - low[k]) * (0.62 - space * 0.3); v[k] = low[k] * gain[k]; }
            let s = v.iter().sum::<f32>() * 0.25;
            for k in 0..8 { line[k][at[k]] = x + v[k] - s; at[k] = (at[k] + 1) % len[k]; }
            if looped && pass == 0 { continue; }
            let mut w = [v[0] - v[2] + v[4] - v[6], v[1] - v[3] + v[5] - v[7]];
            for (d, g, k) in &early { let j = if i >= *d { i - d } else if looped { i + dry.len() - d.min(&dry.len()) } else { continue }; w[*k] += dry[j.min(dry.len() - 1)][1 - k] * g; }
            for k in 0..2 { o[i][k] = dry[i][k] * (1.0 - wet * 0.5) + w[k] * wet * 0.75; }
        }
    }
}

/// A sound that is one recording as it is.
pub fn plain(name: &str, recording: &str) -> Sound {
    let mut s = Sound { name: name.into(), room: 0.0, layers: vec![Layer { name: recording.into(), recording: recording.into(), length: 0.0, volume: 1.0, ..Default::default() }], ..Default::default() };
    s.length = s.natural();
    s
}

/// The picture of a sound, for an AI that can't listen: loudness and pitch over time, in words and numbers.
pub fn describe(s: &[f32]) -> serde_json::Value {
    let m: Vec<f32> = s.chunks_exact(2).map(|c| (c[0] + c[1]) * 0.5).collect();
    let n = (m.len() / 16).max(1);
    let rms = |c: &[f32]| (c.iter().map(|x| x * x).sum::<f32>() / c.len().max(1) as f32).sqrt();
    let share = |c: &[f32], a: f32, b: f32| { let (mut p, mut q, mut e) = (Band::default(), Band::default(), 0.0); for x in c { let h = p.run(*x, a, 0.7).2; let y = q.run(h, b, 0.7).0; e += y * y; } e };
    let l: Vec<_> = m.chunks(n).take(16).map(|c| { let b = [share(c, 20.0, 200.0), share(c, 200.0, 1000.0), share(c, 1000.0, 4000.0), share(c, 4000.0, 16_000.0)]; let t = b.iter().sum::<f32>().max(1e-9); serde_json::json!({ "loud": (rms(c) * 1000.0).round() / 1000.0, "bass": (b[0] / t * 100.0).round(), "low_mid": (b[1] / t * 100.0).round(), "high_mid": (b[2] / t * 100.0).round(), "treble": (b[3] / t * 100.0).round() }) }).collect();
    serde_json::json!({ "seconds": m.len() as f32 / R, "each_slice_seconds": n as f32 / R, "slices": l })
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn every_recording_plays_clean() {
        for e in crate::clips::built_in() {
            let s = plain(&e.name, &e.name);
            let o = s.render();
            assert!(o.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{}", e.name);
            assert!(o.iter().fold(0.0f32, |a, x| a.max(x.abs())) > 0.14, "{}", e.name);
            assert!(o[o.len() - 100..].iter().all(|x| x.abs() < 0.05), "{} pops at the end", e.name);
        }
        let mut s = Sound { layers: vec![Layer { length: f32::NAN, ..Default::default() }; 40], length: 1e9, ..Default::default() };
        s.limit();
        assert!(s.layers.len() == MAX_LAYERS && s.length <= MAX_SECONDS && s.render().iter().all(|x| x.is_finite()));
    }
    #[test]
    fn steps_differ_and_edits_work() {
        let step = Layer { name: "Steps".into(), recording: "Footsteps gravel".into(), length: 0.0, repeat: 4, gap: 0.5, uneven: 0.0, ..Default::default() };
        let mut s = Sound { room: 0.0, layers: vec![step.clone()], ..Default::default() };
        s.length = s.natural();
        assert!((1.5..2.2).contains(&s.length), "{}", s.length);
        let o = s.render();
        let part = |k: usize| &o[(k as f32 * 0.5 * R) as usize * 2..][..6000];
        let differ = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
        assert!(differ(part(0), part(1)) > 0.005 && differ(part(1), part(2)) > 0.005);
        // Slower is longer, and a longer length fills up without gaps.
        let slow = Sound { layers: vec![Layer { speed: 0.5, repeat: 1, ..step.clone() }], ..s.clone() }.natural();
        let fast = Sound { layers: vec![Layer { repeat: 1, ..step }], ..s.clone() }.natural();
        assert!(slow > fast * 1.8, "{slow} {fast}");
        let long = Sound { length: 6.0, looped: true, room: 0.0, layers: vec![Layer { recording: "Gas leak".into(), length: 6.0, ..Default::default() }], ..Default::default() }.render();
        assert!(long.chunks(4410).all(|c| c.iter().any(|x| x.abs() > 0.002)));
    }
}
