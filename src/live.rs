//! Shows what an AI builds while it is still building: every part appears as soon as the script has made it, and grows from the floor up.
use crate::{mesh::Mesh, scene::Object};
use std::{collections::{HashMap, HashSet, VecDeque}, sync::{atomic::AtomicBool, Mutex}};

/// Is anyone watching? Scripts only send parts then.
pub static ON: AtomicBool = AtomicBool::new(false);
static MOVED: Mutex<Vec<(u64, [glam::Vec3; 3])>> = Mutex::new(vec![]);
static SENT: Mutex<Vec<(u64, Object)>> = Mutex::new(vec![]);
/// Called by a running script. `key` stays the same for the same part.
pub fn send(key: u64, o: Object) { SENT.lock().unwrap_or_else(|e| e.into_inner()).push((key, o)); }
/// Puts a part somewhere else.
pub fn place(key: u64, pos: glam::Vec3, rot: glam::Vec3, scale: glam::Vec3) { MOVED.lock().unwrap_or_else(|e| e.into_inner()).push((key, [pos, rot, scale])); }
pub fn forget() { SENT.lock().unwrap_or_else(|e| e.into_inner()).clear(); MOVED.lock().unwrap_or_else(|e| e.into_inner()).clear(); }
/// How long a part takes to grow, in seconds.
const GROW: f64 = 0.45;

#[derive(Default)]
pub struct Live {
    queue: VecDeque<(u64, Object)>,
    /// Parts of a script that is still running.
    pub parts: Vec<Object>,
    ids: HashMap<u64, u64>,
    /// Finished parts that weren't shown yet.
    late: VecDeque<u64>,
    hidden: HashSet<u64>,
    born: HashMap<u64, f64>,
    next: f64,
    now: f64,
    /// What is being worked on, and how many parts there are.
    pub title: String,
    pub count: usize,
}
impl Live {
    pub fn on(&self) -> bool { !(self.queue.is_empty() && self.parts.is_empty() && self.late.is_empty() && self.born.is_empty()) }
    #[cfg(test)]
    pub fn idle(&self) -> bool { self.queue.is_empty() && self.born.is_empty() }
    pub fn hides(&self, id: u64) -> bool { self.hidden.contains(&id) }
    /// How much of a part has grown, from 0 to 1.
    pub fn grown(&self, id: u64) -> f32 { self.born.get(&id).map_or(1.0, |t| ((self.now - t) / GROW).clamp(0.0, 1.0) as f32) }
    /// Moves on. Says whether another part appeared.
    pub fn tick(&mut self, now: f64) -> bool {
        self.now = now;
        self.queue.extend(std::mem::take(&mut *SENT.lock().unwrap_or_else(|e| e.into_inner())));
        for (k, t) in std::mem::take(&mut *MOVED.lock().unwrap_or_else(|e| e.into_inner())) {
            let id = self.ids.get(&k).copied();
            for o in self.queue.iter_mut().filter(|q| q.0 == k).map(|q| &mut q.1).chain(self.parts.iter_mut().filter(|p| Some(p.id) == id)) { [o.pos, o.rot, o.scale] = t; }
        }
        self.born.retain(|_, t| now - *t < GROW);
        let mut new = false;
        self.next = self.next.max(now - 0.25);
        while self.next <= now {
            // The more there is to show, the faster it goes.
            let n = self.queue.len() + self.late.len();
            if n == 0 { break; }
            self.next += (4.0 / n as f64).clamp(0.02, 0.16);
            new = true;
            if let Some((k, mut o)) = self.queue.pop_front() {
                self.title = o.name.clone();
                let first = !self.ids.contains_key(&k);
                o.id = *self.ids.entry(k).or_insert(o.id);
                match self.parts.iter_mut().find(|p| p.id == o.id) { Some(p) => *p = o, None => { if first { self.born.insert(o.id, now); self.count += 1; } self.parts.push(o); } }
            } else if let Some(id) = self.late.pop_front() { self.hidden.remove(&id); self.born.insert(id, now); self.count += 1; }
        }
        new
    }
    /// The real parts are in the scene. Those that were already shown stay, the rest come one by one.
    pub fn done(&mut self, l: &[(u64, String)]) {
        self.queue.extend(std::mem::take(&mut *SENT.lock().unwrap_or_else(|e| e.into_inner())));
        let seen: HashSet<String> = self.parts.drain(..).map(|p| p.name).collect();
        self.queue.clear(); self.ids.clear(); self.born.clear(); self.hidden.clear();
        if seen.is_empty() { self.count = 0; }
        for (id, n) in l { if !seen.contains(n) { self.late.push_back(*id); self.hidden.insert(*id); } }
    }
    /// Hides what is about to be built again.
    pub fn cover(&mut self, l: impl Iterator<Item = u64>) { if ON.load(std::sync::atomic::Ordering::Relaxed) { self.hidden.extend(l); self.count = 0; } }
    /// Shows everything at once.
    pub fn stop(&mut self) { forget(); *self = Live { now: self.now, next: self.now, ..Default::default() }; }
}
/// The part of a shape that has grown so far, from the bottom up.
pub fn part(m: &Mesh, up: glam::Vec3, k: f32) -> Mesh {
    let h: Vec<f32> = m.faces.iter().map(|f| f.v.iter().map(|v| m.pos[*v as usize].dot(up)).sum::<f32>() / f.v.len() as f32).collect();
    let mut s = h.clone();
    s.sort_by(f32::total_cmp);
    let top = s.get((s.len() as f32 * k) as usize).copied().unwrap_or(f32::MAX);
    let mut i = 0;
    let faces = m.faces.iter().filter(|_| { i += 1; h[i - 1] < top }).cloned().collect();
    Mesh { pos: m.pos.clone(), faces, ..Default::default() }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn parts_come_one_by_one() {
        let o = |n: &str| Object::new(n, crate::prims::build(crate::prims::Prim::Cube, &crate::prims::PrimOpts { size: glam::Vec3::ONE, seg: 8, rings: 4, inner: 0.5 }));
        let mut l = Live::default();
        l.done(&[(1, "A".into()), (2, "B".into())]);
        assert!(l.hides(1) && l.hides(2) && l.on());
        l.tick(10.0);
        assert!(!l.hides(1) && l.grown(1) < 0.1);
        for i in 0..60 { l.tick(10.0 + i as f64 / 30.0); }
        assert!(!l.hides(2) && l.grown(2) == 1.0 && !l.on());
        let m = o("C").mesh;
        assert_eq!(part(&m, glam::Vec3::Z, 0.0).faces.len(), 0);
        assert!(part(&m, glam::Vec3::Z, 0.5).faces.len() < 6);
    }
}
