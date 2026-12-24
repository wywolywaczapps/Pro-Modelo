//! Sculpt brushes. Everything works in object space.
use crate::mesh::*;
use glam::Vec3;
use smallvec::SmallVec;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Brush { Draw, Clay, Inflate, Crease, Smooth, Flatten, Pinch, Grab, Mask }
impl Brush {
    pub const ALL: [Brush; 9] = [Brush::Draw, Brush::Clay, Brush::Inflate, Brush::Crease, Brush::Smooth, Brush::Flatten, Brush::Pinch, Brush::Grab, Brush::Mask];
}
pub struct Stroke {
    pub nb: Vec<SmallVec<[u32; 6]>>,
    pub nrm: Vec<Vec3>,
    /// Grab: vertices caught at the start, per mirrored side.
    pub grabbed: Vec<(u32, f32, Vec3)>,
    pub start: Vec3,
}
impl Stroke {
    pub fn new(m: &Mesh, start: Vec3) -> Self { Stroke { nb: m.neighbors(), nrm: m.vertex_normals(), grabbed: vec![], start } }
}
fn falloff(d: f32) -> f32 { let t = 1.0 - d.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// One dab at `c`. `sym` mirrors across X.
pub fn dab(m: &mut Mesh, st: &mut Stroke, mask: &mut Vec<f32>, b: Brush, c: Vec3, r: f32, strength: f32, invert: bool, sym: bool) {
    mask.resize(m.pos.len(), 0.0);
    let sides: &[f32] = if sym { &[1.0, -1.0] } else { &[1.0] };
    let sg = if invert { -1.0 } else { 1.0 };
    if b == Brush::Grab {
        let d = c - st.start;
        if st.grabbed.is_empty() {
            for s in sides {
                let c0 = st.start * Vec3::new(*s, 1., 1.);
                for (i, p) in m.pos.iter().enumerate() { let q = p.distance(c0) / r; if q < 1.0 { st.grabbed.push((i as u32, falloff(q) * s, *p)); } }
            }
        }
        let mut acc: std::collections::HashMap<u32, Vec3> = Default::default();
        for (i, w, o) in &st.grabbed { *acc.entry(*i).or_insert(*o) += d * Vec3::new(w.signum(), 1., 1.) * w.abs() * (1.0 - mask[*i as usize]); }
        acc.into_iter().for_each(|(i, p)| m.pos[i as usize] = p);
        return;
    }
    for s in sides {
        let c = c * Vec3::new(*s, 1., 1.);
        let hit: Vec<(usize, f32)> = m.pos.iter().enumerate().filter_map(|(i, p)| { let d = p.distance_squared(c); (d < r * r).then(|| (i, falloff(d.sqrt() / r) * strength)) }).collect();
        if hit.is_empty() { continue; }
        let n = hit.iter().map(|(i, w)| st.nrm[*i] * *w).sum::<Vec3>().normalize_or(Vec3::Z);
        let tw: f32 = hit.iter().map(|h| h.1).sum();
        let plane = hit.iter().map(|(i, w)| m.pos[*i] * *w).sum::<Vec3>() / tw.max(1e-9);
        let old: Vec<Vec3> = if b == Brush::Smooth { hit.iter().map(|(i, _)| st.nb[*i].iter().map(|k| m.pos[*k as usize]).sum::<Vec3>() / st.nb[*i].len().max(1) as f32).collect() } else { vec![] };
        for (k, (i, w)) in hit.into_iter().enumerate() {
            let w = w * if b == Brush::Mask { 1.0 } else { 1.0 - mask[i] };
            let p = &mut m.pos[i];
            let k1 = r * 0.12 * w * sg;
            match b {
                Brush::Draw => *p += n * k1,
                Brush::Clay => { let h = (*p - plane).dot(n); *p += n * ((r * 0.12 * sg - h).clamp(-r * 0.2, r * 0.2)) * w * 0.5; }
                Brush::Inflate => *p += st.nrm[i] * k1,
                Brush::Crease => { let t = c - *p; *p += (t - n * t.dot(n)) * w * 0.25 - n * k1; }
                Brush::Smooth => *p = p.lerp(old[k], (w * 1.5).min(1.0)),
                Brush::Flatten => *p -= n * (*p - plane).dot(n) * w * 0.6,
                Brush::Pinch => { let t = c - *p; *p += (t - n * t.dot(n)) * w * 0.3 * sg; }
                Brush::Mask => mask[i] = (mask[i] + w * 0.5 * sg).clamp(0.0, 1.0),
                Brush::Grab => {}
            }
        }
    }
}
/// Refresh normals after a dab.
pub fn refresh(m: &Mesh, st: &mut Stroke) { st.nrm = m.vertex_normals(); }
