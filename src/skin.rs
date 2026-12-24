//! The heavy work behind the shaping tools of scripts: smooth skins drawn with guide lines, many cuts in one go, and
//! looking up points on a surface.
use crate::{csg, mesh::*, modifiers::BoolOp};
use glam::Vec3;

/// A line through points that stays smooth and never overshoots, with `n` steps between them. It may bend sharply at some.
pub fn smooth(p: &[Vec3], n: usize, sharp: &[usize]) -> Vec<Vec3> {
    let k = p.len();
    let d: Vec<f32> = p.windows(2).map(|w| w[0].distance(w[1]).max(1e-6)).collect();
    let mut out = vec![Vec3::ZERO; (k - 1) * n + 1];
    for c in 0..3 {
        let e: Vec<f32> = (0..k - 1).map(|i| (p[i + 1][c] - p[i][c]) / d[i]).collect();
        // The slope coming into each point and the one leaving it.
        let s: Vec<(f32, f32)> = (0..k).map(|i| if i == 0 { (e[0], e[0]) } else if i == k - 1 { (e[k - 2], e[k - 2]) } else if sharp.contains(&i) { (e[i - 1], e[i]) } else if e[i - 1] * e[i] <= 0.0 { (0.0, 0.0) } else {
            let top = 3.0 * e[i - 1].abs().min(e[i].abs());
            let m = ((e[i - 1] * d[i] + e[i] * d[i - 1]) / (d[i] + d[i - 1])).clamp(-top, top);
            (m, m)
        }).collect();
        for i in 0..k - 1 { for j in 0..n {
            let t = j as f32 / n as f32; let u = 1.0 - t;
            out[i * n + j][c] = p[i][c] * (1.0 + 2.0 * t) * u * u + d[i] * s[i].1 * t * u * u + p[i + 1][c] * t * t * (3.0 - 2.0 * t) - d[i] * s[i + 1].0 * t * t * u;
        } }
        out[(k - 1) * n][c] = p[k - 1][c];
    }
    out
}
const FLIP: Vec3 = Vec3::new(-1.0, 1.0, 1.0);
/// Points of half a skin, in columns from the lowest guide line to the top. The other half mirrors it over x = 0.
pub fn grid(lines: &[Vec<Vec3>], along: usize, across: usize, creases: &[usize]) -> Vec<Vec<Vec3>> {
    // Over the middle the skin has to run on smoothly, so its mirror image takes part.
    let l: Vec<Vec<Vec3>> = lines.iter().map(|l| {
        let w = l.len();
        let mut q = vec![l[1] * FLIP]; q.extend(l); q.push(l[w - 2] * FLIP);
        let s = smooth(&q, along, &[]);
        s[along..s.len() - along].to_vec()
    }).collect();
    (0..l[0].len()).map(|j| {
        let mut c: Vec<Vec3> = l.iter().map(|l| l[j]).collect();
        c.push(c[c.len() - 2] * FLIP);
        let mut s = smooth(&c, across, creases); s.truncate((l.len() - 1) * across + 1); s
    }).collect()
}
/// A hollow shell with both halves from the points of one.
pub fn shell(c: &[Vec<Vec3>], thick: f32) -> Mesh {
    let (m, n) = (c.len(), c[0].len());
    let mid = |j: usize, i: usize| j == 0 || j == m - 1 || i == n - 1;
    let mut nn = vec![vec![Vec3::Z; n]; m];
    for j in 0..m { for i in 0..n {
        let a = (if j < m - 1 { c[j + 1][i] } else { c[j - 1][i] * FLIP }) - (if j > 0 { c[j - 1][i] } else { c[1][i] * FLIP });
        let b = (if i < n - 1 { c[j][i + 1] } else { c[j][i - 1] * FLIP }) - (if i > 0 { c[j][i - 1] } else { c[j][0] });
        nn[j][i] = b.cross(a).try_normalize().unwrap_or(Vec3::Z);
    } }
    for (j, k) in [(0, 1), (m - 1, m - 2)] { nn[j][n - 1] = nn[k][n - 2]; }
    for j in 0..m { for i in 0..n { if mid(j, i) { nn[j][i] = Vec3::new(0.0, nn[j][i].y, nn[j][i].z).try_normalize().unwrap_or(Vec3::Z); } } }
    let at = c.iter().flatten().sum::<Vec3>() / (m * n) as f32;
    let out: i32 = (0..m).step_by(3).flat_map(|j| (0..n).step_by(3).map(move |i| (j, i))).map(|(j, i)| if nn[j][i].dot(c[j][i] - Vec3::new(0.0, at.y, at.z)) > 0.0 { 1 } else { -1 }).sum();
    let turn = if out < 0 { -1.0 } else { 1.0 };
    let mut r = Mesh::default();
    let mut s: Vec<Vec<Vec<u32>>> = vec![];
    for k in 0..4 {
        let (off, side) = (if k < 2 { 0.0 } else { thick }, if k % 2 == 0 { 1.0 } else { -1.0f32 });
        let mut g = vec![vec![0u32; n]; m];
        for j in 0..m { for i in 0..n {
            g[j][i] = if side < 0.0 && mid(j, i) { s[k - 1][j][i] } else {
                let mut q = c[j][i] - nn[j][i] * off * turn;
                q.x = if mid(j, i) { 0.0 } else { q.x.max(0.0005) * side };
                r.pos.push(q); r.pos.len() as u32 - 1
            };
        } }
        // Outside faces look out, inside faces look in.
        let back = (turn < 0.0) ^ (side < 0.0) ^ (k >= 2);
        for j in 0..m - 1 { for i in 0..n - 1 {
            let mut q: Vec<u32> = vec![];
            for v in [g[j][i], g[j][i + 1], g[j + 1][i + 1], g[j + 1][i]] { if !q.contains(&v) { q.push(v); } }
            if q.len() < 3 { continue; }
            if back { q.reverse(); }
            let mut f = Face::new(&q); f.smooth = true; r.faces.push(f);
        } }
        s.push(g);
    }
    // The rim along the bottom.
    for (a, b, side) in [(0, 2, false), (1, 3, true)] { for j in 0..m - 1 {
        let mut q = [s[a][j][0], s[a][j + 1][0], s[b][j + 1][0], s[b][j][0]];
        if side ^ (turn < 0.0) { q.reverse(); }
        let mut f = Face::new(&q); f.smooth = true; r.faces.push(f);
    } }
    r
}

/// Cuts many shapes out of one. Those that stay clear of each other go in one pass.
pub fn carve(m: Mesh, mut cuts: Vec<(BoolOp, Mesh)>) -> Mesh {
    let mut m = m;
    while !cuts.is_empty() {
        let (op, mut tool) = cuts.remove(0);
        if op == BoolOp::Difference {
            let mut boxes = vec![tool.bounds()];
            let mut late = vec![];
            for (o, c) in cuts {
                let b = c.bounds();
                // Something that has to wait must not be overtaken by what comes after it and touches it.
                let clear = |l: &[(Vec3, Vec3)]| l.iter().all(|a| a.0.cmpgt(b.1 + 1e-4).any() || b.0.cmpgt(a.1 + 1e-4).any());
                let waits: Vec<(Vec3, Vec3)> = late.iter().map(|(_, c): &(BoolOp, Mesh)| c.bounds()).collect();
                if o == op && clear(&boxes) && clear(&waits) && !late.iter().any(|l| l.0 != op) { tool.append(&c, 0); boxes.push(b); } else { late.push((o, c)); }
            }
            cuts = late;
        }
        m = csg::boolean(&m, &tool, op);
    }
    m
}

/// A surface to look things up on, with boxes in boxes so that a ray only meets what lies near it.
pub struct Surf { tri: Vec<([Vec3; 3], [Vec3; 3], Vec3)>, nodes: Vec<(Vec3, Vec3, usize, usize)>, pub lo: Vec3, pub hi: Vec3 }
impl Surf {
    pub fn new(l: &[Mesh]) -> Surf {
        let mut tri = vec![];
        for m in l {
            let vn = m.vertex_normals();
            for f in &m.faces { let n = m.face_normal(f); for t in m.triangulate_face(f) { let i = t.map(|k| f.v[k] as usize); tri.push((i.map(|i| m.pos[i]), i.map(|i| vn[i]), n)); } }
        }
        let bb = |l: &[([Vec3; 3], [Vec3; 3], Vec3)]| l.iter().flat_map(|t| t.0).fold((Vec3::MAX, Vec3::MIN), |a, p| (a.0.min(p), a.1.max(p)));
        let (lo, hi) = bb(&tri);
        let mut nodes = vec![(lo, hi, 0, 0)];
        let mut todo = vec![(0, 0, tri.len())];
        while let Some((at, i, j)) = todo.pop() {
            let (a, b) = bb(&tri[i..j]);
            if j - i <= 6 { nodes[at] = (a, b, i, j); continue; }
            let d = b - a; let ax = if d.x >= d.y && d.x >= d.z { 0 } else if d.y >= d.z { 1 } else { 2 };
            let mid = (i + j) / 2;
            let c = |t: &([Vec3; 3], [Vec3; 3], Vec3)| t.0[0][ax] + t.0[1][ax] + t.0[2][ax];
            tri[i..j].select_nth_unstable_by(mid - i, |x, y| c(x).total_cmp(&c(y)));
            let k = nodes.len();
            nodes.push((a, b, 0, 0)); nodes.push((a, b, 0, 0));
            nodes[at] = (a, b, usize::MAX, k);
            todo.push((k, i, mid)); todo.push((k + 1, mid, j));
        }
        Surf { tri, nodes, lo, hi }
    }
    /// The nearest point along a ray and the smooth way the surface faces there.
    pub fn shoot(&self, o: Vec3, d: Vec3) -> Option<(Vec3, Vec3)> {
        let d = d.normalize_or_zero();
        let inv = d.map(|x| if x.abs() < 1e-12 { 1e12f32.copysign(x) } else { 1.0 / x });
        let mut best: Option<(f32, usize)> = None;
        let mut todo = vec![0usize];
        while let Some(k) = todo.pop() {
            let (lo, hi, i, j) = self.nodes[k];
            let (a, b) = ((lo - 1e-5 - o) * inv, (hi + 1e-5 - o) * inv);
            let (t0, t1) = (a.min(b).max_element().max(0.0), a.max(b).min_element());
            if t0 > t1 || best.is_some_and(|b| b.0 < t0) { continue; }
            if i == usize::MAX { todo.push(j); todo.push(j + 1); continue; }
            for (q, t) in self.tri[i..j].iter().enumerate() { if let Some(h) = ray_tri(o, d, t.0[0], t.0[1], t.0[2]) { if best.is_none_or(|b| h < b.0) { best = Some((h, i + q)); } } }
        }
        let (t, i) = best?;
        let (p, (v, w, n)) = (o + d * t, self.tri[i]);
        let mut s = Vec3::ZERO;
        for k in 0..3 { if w[k].dot(n) > 0.75 { s += w[k] / (v[k].distance(p) + 1e-5); } }
        Some((p, s.try_normalize().unwrap_or(n)))
    }
}
