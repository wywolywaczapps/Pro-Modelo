//! Textures made in code from layers: every pattern repeats without a seam, and raised or sunken parts are lit so they look deep.
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub const SIZE: usize = 512;
pub const MAX_LAYERS: usize = 16;
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind { /** Clouds. */ Noise, /** Long fibres. */ Grain, /** Each cell one tone. */ Cells, /** The lines between cells. */ Cracks, /** The gaps of offset blocks. */ Bricks, /** Each offset block one tone. */ BrickTone, /** The gaps of a square grid. */ Tiles, TileTone, Stripes, Dots, /** Fine specks. */ Speckle, /** Over and under threads. */ Weave, /** Overlapping rounded rows: roofs, fish, dragons. */ Scales, /** Growth rings, stretched along the plank. */ Rings, /** Ridges like marble veins. */ Veins, Fill }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub kind: Kind, pub color: String,
    /// How many repeats across and up.
    pub scale: [f32; 2],
    pub opacity: f32,
    /// How much of the surface it covers, and how hard its edge is.
    pub cover: f32, pub sharp: f32,
    /// How far it wobbles.
    pub warp: f32,
    /// Raised above 0, sunken below.
    pub height: f32,
    pub seed: u32,
}
impl Default for Layer { fn default() -> Self { Layer { kind: Kind::Noise, color: "#FFFFFF".into(), scale: [4.0, 4.0], opacity: 1.0, cover: 0.5, sharp: 0.3, warp: 0.0, height: 0.0, seed: 0 } } }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Texture { pub base: String, pub layers: Vec<Layer>, pub roughness: f32, pub metallic: f32, /** Real size of one repeat. */ pub size: f32 }
impl Default for Texture { fn default() -> Self { Texture { base: "#808080".into(), layers: vec![], roughness: 0.8, metallic: 0.0, size: 1.0 } } }

fn h(x: i32, y: i32, s: u32) -> f32 {
    let mut a = (x as u32).wrapping_mul(0x27d4_eb2d) ^ (y as u32).wrapping_mul(0x1656_67b1) ^ s.wrapping_mul(0x9e37_79b9);
    a = (a ^ (a >> 15)).wrapping_mul(0x85eb_ca6b); a = (a ^ (a >> 13)).wrapping_mul(0xc2b2_ae35);
    (a ^ (a >> 16)) as f32 / u32::MAX as f32
}
fn step(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a).max(1e-5)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
/// Smooth noise that repeats every `px` by `py`.
fn noise(x: f32, y: f32, px: i32, py: i32, s: u32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (f, g) = (x - i, y - j);
    let (f, g) = (f * f * f * (f * (f * 6.0 - 15.0) + 10.0), g * g * g * (g * (g * 6.0 - 15.0) + 10.0));
    let v = |a: i32, b: i32| h((i as i32 + a).rem_euclid(px), (j as i32 + b).rem_euclid(py), s);
    let (p, q) = (v(0, 0) + (v(1, 0) - v(0, 0)) * f, v(0, 1) + (v(1, 1) - v(0, 1)) * f);
    p + (q - p) * g
}
fn fbm(u: f32, v: f32, kx: f32, ky: f32, s: u32) -> f32 {
    let (mut a, mut t, mut n) = (0.5, 0.0, 0.0);
    let (mut x, mut y) = (kx.round().max(1.0), ky.round().max(1.0));
    for o in 0..5 { t += noise(u * x, v * y, x as i32, y as i32, s + o * 31) * a; n += a; a *= 0.52; x *= 2.0; y *= 2.0; }
    t / n
}
/// Nearest and second nearest point of a jittered grid, and which cell is nearest.
fn cells(u: f32, v: f32, kx: i32, ky: i32, s: u32) -> (f32, f32, f32) {
    let (x, y) = (u * kx as f32, v * ky as f32);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (mut a, mut b, mut id) = (9.0f32, 9.0f32, 0.0);
    for dj in -1..=1 { for di in -1..=1 {
        let c = ((i + di).rem_euclid(kx), (j + dj).rem_euclid(ky));
        let p = ((i + di) as f32 + 0.1 + 0.8 * h(c.0, c.1, s), (j + dj) as f32 + 0.1 + 0.8 * h(c.0, c.1, s + 5));
        let d = ((p.0 - x).powi(2) + (p.1 - y).powi(2)).sqrt();
        if d < a { b = a; a = d; id = h(c.0, c.1, s + 9); } else if d < b { b = d; }
    } }
    (a, b, id)
}
/// How strongly a layer shows at a point, 0 to 1.
fn mask(l: &Layer, u: f32, v: f32) -> f32 {
    let s = l.seed.wrapping_mul(977) + 13;
    let (mut u, mut v) = (u, v);
    if l.warp > 0.0 { let (a, b) = (fbm(u, v, 5.0, 5.0, s + 400) - 0.5, fbm(u, v, 5.0, 5.0, s + 500) - 0.5); u += a * l.warp * 0.25; v += b * l.warp * 0.25; }
    let [kx, ky] = l.scale.map(|k| k.round().max(1.0));
    let soft = (1.0 - l.sharp) * 0.5 + 0.01;
    // Turns an even 0 to 1 value into a patch covering the asked share.
    let cut = |x: f32| step(1.0 - l.cover - soft, 1.0 - l.cover + soft, x);
    let wide = |x: f32| ((x - 0.5) * 1.9 + 0.5).clamp(0.0, 1.0);
    let gap = |odd: bool| {
        let y = v * ky; let j = y.floor();
        let x = u * kx + if odd && j.rem_euclid(2.0) >= 1.0 { 0.5 } else { 0.0 };
        let (f, g) = (x - x.floor(), y - j);
        // The same width across and up, whatever the block's shape.
        let d = (f.min(1.0 - f) / kx).min(g.min(1.0 - g) / ky) * kx.min(ky);
        let id = h((x.floor() as i32).rem_euclid(kx as i32), (j as i32).rem_euclid(ky as i32), s);
        (1.0 - step(l.cover * 0.12, l.cover * 0.12 + soft * 0.12, d), id)
    };
    match l.kind {
        Kind::Fill => 1.0,
        Kind::Noise => cut(wide(fbm(u, v, kx, ky, s))),
        Kind::Grain => cut(wide(fbm(u, v, kx * 12.0, ky, s) * 0.75 + fbm(u, v, kx * 40.0, ky * 2.0, s + 3) * 0.25)),
        Kind::Cells => cut(cells(u, v, kx as i32, ky as i32, s).2),
        Kind::Cracks => { let (a, b, _) = cells(u, v, kx as i32, ky as i32, s); 1.0 - step(l.cover * 0.16, l.cover * 0.16 + soft * 0.3, b - a) }
        Kind::Bricks => gap(true).0,
        Kind::BrickTone => cut(gap(true).1),
        Kind::Tiles => gap(false).0,
        Kind::TileTone => cut(gap(false).1),
        Kind::Stripes => cut(0.5 - 0.5 * ((u * kx + v * if l.scale[1] < 1.0 { 0.0 } else { ky - 1.0 }) * std::f32::consts::TAU).cos()),
        Kind::Dots => { let (x, y) = ((u * kx).fract() - 0.5, (v * ky).fract() - 0.5); 1.0 - step(l.cover * 0.5 - soft * 0.25, l.cover * 0.5 + soft * 0.25, (x * x + y * y).sqrt()) }
        Kind::Speckle => { let k = kx.max(8.0) as i32 * 8; let (a, _, id) = cells(u, v, k, k, s); if id > 1.0 - l.cover { 1.0 - step(0.15, 0.5, a) } else { 0.0 } }
        Kind::Weave => {
            let (x, y) = (u * kx * 2.0, v * ky * 2.0);
            let over = (x.floor() + y.floor()).rem_euclid(2.0) < 1.0;
            let (f, g) = (x.fract(), y.fract());
            let (a, b) = if over { (f, g) } else { (g, f) };
            ((a * std::f32::consts::PI).sin() * 0.55 + 0.45) * (1.0 - (b * 2.0 - 1.0).powi(6))
        }
        Kind::Scales => {
            // Rows overlap downward, so look from the top row that reaches this point.
            let y = v * ky;
            let mut m = 0.0;
            for k in (0..=1).rev() {
                let j = y.floor() + k as f32;
                let x = u * kx + if j.rem_euclid(2.0) >= 1.0 { 0.5 } else { 0.0 };
                let (f, g) = (x - x.floor() - 0.5, y - j);
                // From the tip of the scale below, -0.5, up to its hidden root.
                let d = (f * f * 3.2 + ((g - 0.35).min(0.0) / 0.85).powi(2)).sqrt();
                if d < 1.0 { m = (1.0 - d.powi(4)) * (0.45 + 0.55 * (1.0 - (g + 0.5).clamp(0.0, 1.0))); break; }
            }
            m * l.cover * 2.0
        }
        Kind::Rings => { let w = fbm(u, v, 3.0, 2.0, s) * 1.6 + fbm(u, v, 9.0, 2.0, s + 3) * 0.25; let x = (u * kx + w * 2.2).rem_euclid(1.0); cut(x * x) }
        Kind::Veins => { let w = fbm(u, v, kx, ky, s); 1.0 - step(0.0, 0.02 + l.cover * 0.12 * (1.2 - l.sharp), (w - 0.5).abs()) }
    }.clamp(0.0, 1.0)
}
fn rgb(s: &str) -> Vec3 { let n = u32::from_str_radix(s.trim().trim_start_matches('#'), 16).unwrap_or(0x808080); Vec3::new((n >> 16 & 255) as f32, (n >> 8 & 255) as f32, (n & 255) as f32) / 255.0 }

impl Texture {
    pub fn check(&mut self) -> Result<(), String> {
        for c in std::iter::once(&self.base).chain(self.layers.iter().map(|l| &l.color)) { let k = c.trim_start_matches('#'); if k.len() != 6 || !k.chars().all(|c| c.is_ascii_hexdigit()) { return Err(format!("color must look like #C0392B, not {c}")); } }
        if self.layers.len() > MAX_LAYERS { return Err(format!("a texture can have {MAX_LAYERS} layers at most")); }
        let f = |v: &mut f32, a: f32, b: f32| *v = if v.is_finite() { v.clamp(a, b) } else { a };
        f(&mut self.roughness, 0.0, 1.0); f(&mut self.metallic, 0.0, 1.0); f(&mut self.size, 0.01, 1e4);
        for l in &mut self.layers { for k in &mut l.scale { f(k, 1.0, 128.0); } f(&mut l.opacity, 0.0, 1.0); f(&mut l.cover, 0.0, 1.0); f(&mut l.sharp, 0.0, 1.0); f(&mut l.warp, 0.0, 4.0); f(&mut l.height, -4.0, 4.0); }
        Ok(())
    }
    /// The finished picture as a JPEG.
    pub fn draw(&self) -> Vec<u8> {
        let n = SIZE;
        let base = rgb(&self.base).powf(2.2);
        let l: Vec<(&Layer, Vec3)> = self.layers.iter().map(|l| (l, rgb(&l.color).powf(2.2))).collect();
        let cpu = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
        let rows: Vec<(Vec3, f32)> = std::thread::scope(|s| (0..cpu).map(|c| { let l = &l; s.spawn(move || {
            let mut o = Vec::with_capacity(n * n / cpu + n);
            for y in n * c / cpu..n * (c + 1) / cpu { for x in 0..n {
                let (u, v) = (x as f32 / n as f32, 1.0 - y as f32 / n as f32);
                let (mut k, mut z) = (base, 0.0);
                for (l, c) in l { let m = mask(l, u, v); k = k.lerp(*c, m * l.opacity); z += m * l.height; }
                o.push((k, z));
            } }
            o
        }) }).collect::<Vec<_>>().into_iter().flat_map(|t| t.join().unwrap()).collect());
        let at = |x: usize, y: usize| rows[(y % n) * n + x % n].1;
        let mut im = image::RgbImage::new(n as u32, n as u32);
        for y in 0..n { for x in 0..n {
            // Lit from the upper left, as pictures of real walls and floors usually are.
            let (dx, dy) = (at(x + 1, y) - at(x + n - 1, y), at(x, y + 1) - at(x, y + n - 1));
            let k = (1.0 + (dx + dy) * 1.6).clamp(0.35, 1.7);
            let c = (rows[y * n + x].0 * k).clamp(Vec3::ZERO, Vec3::ONE).powf(1.0 / 2.2) * 255.0;
            im.put_pixel(x as u32, y as u32, image::Rgb([c.x as u8, c.y as u8, c.z as u8]));
        } }
        let mut b = vec![];
        let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 88).encode_image(&im);
        b
    }
}

pub const PRESETS: [&str; 26] = ["Brick", "Stone wall", "Cobblestone", "Concrete", "Asphalt", "Planks", "Wood", "Bark", "Grass", "Dirt", "Sand", "Snow", "Rock", "Marble", "Tiles", "Roof tiles", "Brushed metal", "Rusty metal", "Metal plates", "Fabric", "Leather", "Scales", "Fur", "Water", "Lava", "Camo"];
pub fn preset(name: &str) -> Option<Texture> {
    use Kind::*;
    let name = PRESETS.iter().find(|p| p.eq_ignore_ascii_case(name))?;
    // Kind, color, scale, opacity, cover, sharp, warp, height
    let l = |k: Kind, c: &str, s: [f32; 2], o: f32, cover: f32, sharp: f32, warp: f32, height: f32| Layer { kind: k, color: c.into(), scale: s, opacity: o, cover, sharp, warp, height, seed: 0 };
    let t = |base: &str, roughness: f32, metallic: f32, size: f32, layers: Vec<Layer>| Texture { base: base.into(), roughness, metallic, size, layers: layers.into_iter().enumerate().map(|(i, l)| Layer { seed: if matches!(l.kind, Bricks | BrickTone | Tiles | TileTone | Cells | Cracks) { 1 } else { i as u32 }, ..l }).collect() };
    Some(match *name {
        "Brick" => t("#9C4A36", 0.9, 0.0, 1.6, vec![l(BrickTone, "#7A3427", [6., 12.], 0.75, 0.5, 0.2, 0., 0.), l(BrickTone, "#B96A4C", [6., 12.], 0.5, 0.25, 0.7, 0., 0.), l(Noise, "#5E2A20", [14., 14.], 0.4, 0.45, 0.1, 0., 0.2), l(Speckle, "#D39A7E", [10., 10.], 0.4, 0.15, 0.5, 0., 0.1), l(Bricks, "#B8AFA3", [6., 12.], 1.0, 0.6, 0.8, 0.12, -1.1), l(Noise, "#6E655C", [30., 30.], 0.25, 0.4, 0.1, 0., 0.25)]),
        "Stone wall" => t("#87847D", 0.92, 0.0, 2.0, vec![l(Cells, "#6A6862", [5., 7.], 0.7, 0.5, 0.2, 0.35, 0.), l(Cells, "#A19C90", [5., 7.], 0.6, 0.25, 0.6, 0.35, 0.), l(Noise, "#4F4D49", [12., 12.], 0.45, 0.45, 0.1, 0., 0.7), l(Cracks, "#3B3936", [5., 7.], 0.95, 0.5, 0.5, 0.35, -1.6), l(Noise, "#5F6B47", [5., 5.], 0.35, 0.3, 0.3, 0., 0.)]),
        "Cobblestone" => t("#7C7870", 0.85, 0.0, 2.0, vec![l(Cells, "#5F5C57", [9., 9.], 0.8, 0.5, 0.1, 0.1, 0.), l(Cells, "#9A958A", [9., 9.], 0.6, 0.3, 0.5, 0.1, 0.), l(Noise, "#4A4742", [24., 24.], 0.3, 0.4, 0.1, 0., 0.3), l(Cracks, "#2E2B27", [9., 9.], 1.0, 0.9, 0.0, 0.1, -2.2)]),
        "Concrete" => t("#9B9A96", 0.9, 0.0, 2.5, vec![l(Noise, "#83827E", [3., 3.], 0.6, 0.5, 0.0, 0., 0.), l(Noise, "#B1AFA9", [14., 14.], 0.35, 0.4, 0.1, 0., 0.15), l(Speckle, "#6B6A66", [10., 10.], 0.55, 0.12, 0.5, 0., -0.5), l(Veins, "#6E6C68", [3., 3.], 0.35, 0.04, 0.9, 0.8, -0.3)]),
        "Asphalt" => t("#38383A", 0.95, 0.0, 2.0, vec![l(Speckle, "#6B6B6E", [14., 14.], 0.7, 0.45, 0.5, 0., 0.8), l(Speckle, "#1D1D1F", [11., 11.], 0.7, 0.4, 0.5, 0., -0.6), l(Noise, "#29292B", [3., 3.], 0.5, 0.45, 0.0, 0., 0.)]),
        "Planks" => t("#96693F", 0.7, 0.0, 2.0, vec![l(TileTone, "#75502F", [6., 1.], 0.7, 0.5, 0.1, 0., 0.), l(TileTone, "#B08355", [6., 1.], 0.5, 0.25, 0.5, 0., 0.), l(Grain, "#5B3B20", [5., 2.], 0.6, 0.45, 0.2, 0.15, -0.35), l(Rings, "#6B4626", [9., 1.], 0.35, 0.3, 0.3, 0.5, 0.), l(Tiles, "#23150B", [6., 1.], 1.0, 0.12, 0.9, 0.02, -1.6)]),
        "Wood" => t("#A87546", 0.6, 0.0, 1.5, vec![l(Rings, "#7A4E2A", [7., 1.], 0.65, 0.45, 0.1, 0.5, -0.1), l(Grain, "#5E3A1C", [4., 2.], 0.45, 0.42, 0.2, 0.3, -0.2), l(Noise, "#C08D59", [4., 1.], 0.35, 0.4, 0.0, 0., 0.)]),
        "Bark" => t("#5A4633", 0.95, 0.0, 1.2, vec![l(Grain, "#2B1F15", [2., 4.], 0.95, 0.5, 0.35, 1.2, -2.0), l(Grain, "#87705A", [3., 5.], 0.6, 0.3, 0.4, 1.0, 0.9), l(Noise, "#5D6A3C", [4., 4.], 0.35, 0.3, 0.3, 0., 0.)]),
        "Grass" => t("#4C7A2C", 0.95, 0.0, 2.0, vec![l(Noise, "#35591D", [5., 5.], 0.75, 0.5, 0.0, 0., 0.), l(Grain, "#6FA33B", [4., 22.], 0.75, 0.42, 0.4, 1.4, 0.8), l(Grain, "#23420F", [5., 26.], 0.75, 0.38, 0.4, 2.0, -0.9), l(Speckle, "#A7C065", [8., 8.], 0.4, 0.08, 0.5, 0., 0.3)]),
        "Dirt" => t("#6B4B32", 0.97, 0.0, 2.0, vec![l(Noise, "#4C3321", [6., 6.], 0.75, 0.5, 0.1, 0.4, -0.5), l(Noise, "#87664A", [16., 16.], 0.5, 0.4, 0.2, 0., 0.6), l(Speckle, "#A08A70", [7., 7.], 0.7, 0.12, 0.6, 0., 1.0)]),
        "Sand" => t("#D9BC86", 0.95, 0.0, 2.5, vec![l(Stripes, "#C4A46C", [1., 12.], 0.5, 0.5, 0.0, 0.9, 1.1), l(Noise, "#E8D1A1", [6., 6.], 0.5, 0.45, 0.0, 0., 0.), l(Speckle, "#A98B58", [16., 16.], 0.35, 0.3, 0.5, 0., 0.15)]),
        "Snow" => t("#E9F0F6", 0.75, 0.0, 3.0, vec![l(Noise, "#C6D6E6", [3., 3.], 0.6, 0.45, 0.0, 0., 0.9), l(Speckle, "#FFFFFF", [16., 16.], 0.9, 0.15, 0.6, 0., 0.2)]),
        "Rock" => t("#77726A", 0.95, 0.0, 2.0, vec![l(Noise, "#4E4A45", [4., 4.], 0.8, 0.5, 0.1, 1.0, -1.5), l(Noise, "#A19A8E", [9., 9.], 0.55, 0.4, 0.2, 0.6, 1.4), l(Veins, "#2C2926", [3., 3.], 0.8, 0.1, 0.7, 1.2, -1.2), l(Speckle, "#C0B9AB", [12., 12.], 0.3, 0.15, 0.5, 0., 0.2)]),
        "Marble" => t("#ECEAE6", 0.15, 0.0, 2.0, vec![l(Noise, "#CFCCC8", [2., 3.], 0.8, 0.45, 0.0, 1.0, 0.), l(Veins, "#77757A", [2., 3.], 0.75, 0.22, 0.4, 1.4, 0.), l(Veins, "#A9A29A", [5., 4.], 0.45, 0.1, 0.5, 1.2, 0.)]),
        "Tiles" => t("#DDE3E6", 0.2, 0.0, 1.6, vec![l(TileTone, "#C5D0D6", [4., 4.], 0.7, 0.5, 0.0, 0., 0.), l(Noise, "#F5F8F9", [5., 5.], 0.4, 0.4, 0.0, 0., 0.), l(Tiles, "#8B8F91", [4., 4.], 1.0, 0.28, 0.85, 0., -1.2)]),
        "Roof tiles" => t("#4F2219", 0.85, 0.0, 1.8, vec![l(Scales, "#B9583C", [8., 8.], 1.0, 0.6, 0.5, 0.03, 1.7), l(BrickTone, "#6F2D20", [8., 8.], 0.45, 0.4, 0.2, 0., 0.), l(Noise, "#D98A66", [12., 12.], 0.25, 0.35, 0.1, 0., 0.15)]),
        "Brushed metal" => t("#B9BDC2", 0.35, 1.0, 1.0, vec![l(Grain, "#8E9399", [14., 1.], 0.55, 0.5, 0.0, 0., -0.12), l(Grain, "#DDE1E5", [18., 1.], 0.5, 0.35, 0.2, 0., 0.1)]),
        "Rusty metal" => t("#6F7377", 0.7, 0.5, 2.0, vec![l(Noise, "#94989C", [9., 9.], 0.4, 0.4, 0.1, 0., 0.1), l(Noise, "#7B3B17", [4., 4.], 0.95, 0.52, 0.55, 0.8, 0.7), l(Noise, "#B9622A", [8., 8.], 0.75, 0.38, 0.4, 0.8, 0.5), l(Speckle, "#3D1D0D", [10., 10.], 0.8, 0.2, 0.5, 0., -0.6)]),
        "Metal plates" => t("#6B7178", 0.45, 0.8, 2.0, vec![l(TileTone, "#565C63", [2., 2.], 0.6, 0.5, 0.0, 0., 0.), l(Grain, "#8D949B", [10., 2.], 0.3, 0.4, 0.2, 0., 0.05), l(Dots, "#A7AEB5", [16., 16.], 0.45, 0.22, 0.8, 0., 0.9), l(Tiles, "#1C1F23", [2., 2.], 1.0, 0.1, 0.9, 0., -1.8), l(Noise, "#3A3E43", [6., 6.], 0.35, 0.35, 0.3, 0.5, 0.)]),
        "Fabric" => t("#2F4B7C", 0.95, 0.0, 0.6, vec![l(Weave, "#5B7DB8", [28., 28.], 0.9, 0.5, 0.3, 0.02, 0.8), l(Noise, "#21365C", [6., 6.], 0.3, 0.45, 0.0, 0., 0.)]),
        "Leather" => t("#6A3D22", 0.55, 0.0, 0.8, vec![l(Noise, "#4B2914", [4., 4.], 0.6, 0.5, 0.0, 0., 0.), l(Cells, "#7D4C2C", [26., 26.], 0.4, 0.5, 0.0, 0.3, 0.), l(Cracks, "#331A0C", [26., 26.], 0.8, 0.5, 0.1, 0.3, -1.0)]),
        "Scales" => t("#12301F", 0.45, 0.0, 1.0, vec![l(Scales, "#3F8F5A", [10., 10.], 1.0, 0.6, 0.5, 0., 1.8), l(BrickTone, "#1F5A3A", [10., 10.], 0.35, 0.4, 0.1, 0., 0.), l(Noise, "#9BC26A", [5., 5.], 0.3, 0.35, 0.1, 0., 0.)]),
        "Fur" => t("#A9713D", 0.95, 0.0, 1.0, vec![l(Noise, "#8A5729", [4., 4.], 0.6, 0.5, 0.0, 0., 0.), l(Grain, "#5D3816", [6., 7.], 0.7, 0.42, 0.3, 0.8, -0.8), l(Grain, "#DBA769", [7., 8.], 0.7, 0.36, 0.3, 0.9, 0.7)]),
        "Water" => t("#1D6C94", 0.08, 0.0, 3.0, vec![l(Noise, "#0E4A6E", [4., 4.], 0.8, 0.5, 0.0, 0.8, 0.), l(Cracks, "#8FD3E8", [6., 6.], 0.55, 0.25, 0.1, 1.6, 0.4), l(Cracks, "#E3F7FC", [6., 6.], 0.35, 0.06, 0.6, 1.6, 0.2)]),
        "Lava" => t("#FF7A12", 0.8, 0.0, 2.5, vec![l(Noise, "#FFD23C", [5., 5.], 0.7, 0.4, 0.1, 0.6, 0.), l(Noise, "#C22A05", [7., 7.], 0.6, 0.4, 0.1, 0.6, 0.), l(Noise, "#1B1210", [4., 4.], 1.0, 0.56, 0.75, 1.4, 1.4), l(Noise, "#3A2A25", [14., 14.], 0.4, 0.3, 0.2, 0., 0.5)]),
        _ => t("#6B7048", 0.9, 0.0, 2.0, vec![l(Noise, "#3E4A2C", [4., 5.], 1.0, 0.5, 0.97, 0.5, 0.), l(Noise, "#8E8258", [4., 4.], 1.0, 0.38, 0.97, 0.5, 0.), l(Noise, "#23251B", [6., 5.], 1.0, 0.28, 0.97, 0.5, 0.)]),
    })
}
/// What a texture was made from, kept in its name so it can be changed later.
pub fn tex(name: &str, t: &Texture) -> crate::scene::Tex { crate::scene::Tex { name: name.into(), bytes: t.draw(), id: crate::scene::new_id() } }

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn every_preset_draws_and_repeats() {
        let mut sheet = image::RgbImage::new(256 * 7, 256 * 4);
        for (i, p) in PRESETS.iter().enumerate() {
            let mut t = preset(p).unwrap();
            t.check().unwrap();
            let im = image::load_from_memory(&t.draw()).unwrap().to_rgb8();
            // The seam looks like anywhere else.
            let d = |x: u32, y: u32| (0..512).map(|k| { let (a, b) = (im.get_pixel(x, k), im.get_pixel(y, k)); (0..3).map(|c| a[c].abs_diff(b[c]) as f32).sum::<f32>() }).sum::<f32>();
            let (seam, usual) = (d(511, 0), (1..16).map(|k| d(k * 32 - 1, k * 32)).fold(0.0, f32::max));
            assert!(seam <= usual * 1.6 + 2500.0, "{p}: {seam} {usual}");
            image::imageops::replace(&mut sheet, &image::imageops::thumbnail(&im, 252, 252), i as i64 % 7 * 256, i as i64 / 7 * 256);
        }
        if let Ok(f) = std::env::var("REAL_SHEET") { sheet.save(f).unwrap(); }
    }
}
