//! Editor state and every command that changes it.
use crate::{camera::Camera, mesh::*, modifiers::*, ops, ops::{MergeAt, Sel, SelMode}, prims::*, render::*, scene::*, sculpt::*};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Object, Edit, Sculpt }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool { Select, Box, Move, Rotate, Scale, Cursor, Measure, LoopCut, Knife }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pivot { Median, Individual, Cursor }

#[derive(Clone)]
pub struct Snap { scene: Scene, sel: Vec<u64>, mode: Mode, esel: Sel, smode: SelMode }

/// Operations with settings that can be tweaked after the fact.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Add { prim: Prim, o: PrimOpts, at: Vec3 },
    Text { s: String, size: f32, depth: f32, at: Vec3 },
    Extrude { dist: f32 },
    ExtrudeEach { dist: f32 },
    Inset { w: f32, depth: f32, each: bool },
    Bevel { w: f32, segs: u32, profile: f32 },
    BevelVerts { w: f32 },
    LoopCut { edge: Edge, cuts: u32, slide: f32 },
    Subdivide { n: u32, smooth: f32 },
    Bridge { cuts: u32, twist: i32 },
    MergeDist { d: f32 },
    Poke { off: f32 },
    Fatten { d: f32 },
    Smooth { f: f32, n: u32 },
    ToSphere { f: f32 },
    Random { amt: f32, seed: u32 },
    Spin { axis: u8, angle: f32, steps: u32, height: f32 },
    TrisToQuads { angle: f32 },
    DissolveFlat { angle: f32 },
    Unwrap { angle: f32, margin: f32 },
    Slice { p: Vec3, n: Vec3, clear: bool, fill: bool, flip: bool },
    Remesh { res: u32 },
}
impl Op {
    pub fn name(&self) -> String {
        use Op::*;
        match self {
            Add { prim, .. } => format!("Add {}", prim.name()), Text { .. } => "Add Text".into(), Extrude { .. } => "Extrude".into(), ExtrudeEach { .. } => "Extrude Individual".into(),
            Inset { .. } => "Inset Faces".into(), Bevel { .. } => "Bevel".into(), BevelVerts { .. } => "Bevel Vertices".into(), LoopCut { .. } => "Loop Cut".into(), Subdivide { .. } => "Subdivide".into(),
            Bridge { .. } => "Bridge Loops".into(), MergeDist { .. } => "Merge by Distance".into(), Poke { .. } => "Poke Faces".into(), Fatten { .. } => "Shrink / Fatten".into(), Smooth { .. } => "Smooth".into(),
            ToSphere { .. } => "To Sphere".into(), Random { .. } => "Randomize".into(), Spin { .. } => "Spin".into(), TrisToQuads { .. } => "Tris to Quads".into(), DissolveFlat { .. } => "Dissolve Flat".into(),
            Unwrap { .. } => "Smart UV Unwrap".into(), Slice { .. } => "Slice".into(), Remesh { .. } => "Remesh".into(),
        }
    }
    /// The number a mouse drag changes.
    fn main(&mut self) -> Option<&mut f32> {
        use Op::*;
        match self { Extrude { dist } | ExtrudeEach { dist } => Some(dist), Inset { w, .. } | Bevel { w, .. } | BevelVerts { w } => Some(w), Fatten { d } => Some(d), LoopCut { slide, .. } => Some(slide), _ => None }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Xf { Move, Rotate, Scale }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Con { Axis(usize), Plane(usize) }
enum Orig { Objs(Vec<(u64, Vec3, Quat, Vec3)>), Verts { id: u64, mesh: Arc<Mesh>, w: Vec<(u32, f32)> } }
pub struct Modal {
    pub kind: ModalKind,
    pub start: Vec2,
    pub num: String,
    /// Started by dragging a gizmo handle: letting go confirms.
    pub drag: bool,
    before: Snap,
    pub info: String,
    /// A new op to undo entirely on cancel.
    fresh: bool,
}
pub enum ModalKind {
    Xform { k: Xf, con: Option<Con>, pivot: Vec3, #[allow(private_interfaces)] orig: Orig },
    /// Dragging the main setting of the last op. `axis` is a world point and direction to measure along.
    Op { axis: Option<(Vec3, Vec3)>, center: Vec3 },
}

/// A model bent by its bones, as last drawn.
struct Bent { geo: Arc<Geo>, skin: Arc<crate::rig::Skin>, at: Vec<u32>, ties: Vec<crate::rig::Pull>, pose: Vec<Mat4>, out: Arc<Geo>, bb: (Vec3, Vec3), ver: u64 }
struct Cached { mesh: Arc<Mesh>, mods: Vec<Modifier>, angle: f32, deps: Vec<(Arc<Mesh>, Mat4)>, lines: bool, mask: u64, eval: Arc<Mesh>, geo: Arc<Geo>, ver: u64, bb: (Vec3, Vec3) }

pub struct Editor {
    pub scene: Scene,
    /// Selected ids; the last is the active object.
    pub sel: Vec<u64>,
    pub mode: Mode,
    pub smode: SelMode,
    pub esel: Sel,
    undo: Vec<(String, Snap)>,
    redo: Vec<(String, Snap)>,
    pub last: Option<(Snap, Op)>,
    pub modal: Option<Modal>,
    pub tool: Tool,
    pub cam: Camera,
    pub shading: Shading,
    pub xray: bool,
    pub wire: bool,
    pub grid: bool,
    pub checker: bool,
    pub snap: bool,
    pub snap_vert: bool,
    pub snap_step: f32,
    pub pivot: Pivot,
    pub local: bool,
    pub prop_edit: bool,
    pub prop_r: f32,
    pub cursor: Vec3,
    pub brush: Brush,
    pub brush_r: f32,
    pub brush_s: f32,
    pub sym: bool,
    pub mask: Vec<f32>,
    pub mask_ver: u64,
    pub stroke: Option<Stroke>,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub toast: Vec<(String, bool, f64)>,
    pub now: f64,
    /// The last script an AI sent, and whether what it made stands in the scene.
    pub script: (String, bool),
    /// What an AI is building right now.
    /** The car being driven by hand. */ pub ride: Option<crate::drive::Ride>,
    pub live: crate::live::Live,
    /// Whether the view still moves along with what an AI builds. It stops once the user turns it.
    pub along: Option<Camera>,
    /// In the VFX studio.
    pub vfx: bool,
    /// The effects clock, in seconds.
    pub fx_t: f64,
    pub fx_play: bool,
    /// The animator is open.
    pub anim: bool,
    pub play: bool,
    /// Where the playhead is, in frames.
    pub at: f32,
    /// Sounds waiting to be played, and those already worked out.
    pub cues: Vec<Arc<Vec<f32>>>,
    /// Endless sounds that are playing now.
    pub going: std::collections::HashSet<String>,
    tones: Vec<(Arc<crate::sfx::Sound>, Arc<Vec<f32>>)>,
    bent: HashMap<u64, Bent>,
    /// What a build has to say besides its picture.
    pub told: Vec<String>,
    cache: HashMap<u64, Cached>,
    ver: u64,
    ov: Option<(Arc<Mesh>, u64, Arc<Overlay>)>,
}

impl Editor {
    pub fn new(scene: Scene) -> Self {
        Editor {
            sel: scene.objects.last().map(|o| o.id).into_iter().collect(), scene, mode: Mode::Object, smode: SelMode::Vert, esel: Sel::default(), undo: vec![], redo: vec![], last: None, modal: None, tool: Tool::Move,
            cam: Camera::default(), shading: Shading::Material, xray: false, wire: false, grid: true, checker: false, snap: false, snap_vert: false, snap_step: 0.25, pivot: Pivot::Median, local: false, prop_edit: false, prop_r: 1.0, cursor: Vec3::ZERO,
            brush: Brush::Draw, brush_r: 0.4, brush_s: 0.5, sym: true, mask: vec![], mask_ver: 0, stroke: None, path: None, dirty: false, toast: vec![], now: 0.0, script: Default::default(), ride: None, live: Default::default(), along: None, vfx: false, fx_t: 0.0, fx_play: true, anim: false, play: false, at: 0.0, cues: vec![], going: Default::default(), tones: vec![], bent: Default::default(), told: vec![], cache: HashMap::new(), ver: 1, ov: None,
        }
    }
    pub fn say(&mut self, s: impl Into<String>) { self.toast.push((s.into(), false, self.now)); }
    pub fn err(&mut self, s: impl Into<String>) { self.toast.push((s.into(), true, self.now)); }
    pub fn active(&self) -> Option<&Object> { self.sel.last().and_then(|i| self.scene.get(*i)) }
    pub fn active_mut(&mut self) -> Option<&mut Object> { let i = *self.sel.last()?; self.scene.get_mut(i) }

    // ---- history
    pub fn snapshot(&self) -> Snap { Snap { scene: self.scene.clone(), sel: self.sel.clone(), mode: self.mode, esel: self.esel.clone(), smode: self.smode } }
    fn restore(&mut self, s: Snap) { self.scene = s.scene; self.sel = s.sel; self.mode = s.mode; self.esel = s.esel; self.smode = s.smode; self.stroke = None; if self.anim { self.pose(); } else { self.scene.unpose(); } }
    pub fn commit(&mut self, name: &str, before: Snap) {
        self.undo.push((name.into(), before));
        if self.undo.len() > 200 { self.undo.remove(0); }
        self.redo.clear();
        self.last = None;
        self.dirty = true;
    }
    /// Run several changes as one undo step. If any fails, nothing changes.
    pub fn atomic<T>(&mut self, name: &str, f: impl FnOnce(&mut Self) -> Result<T, String>) -> Result<T, String> {
        let before = self.snapshot();
        let (undo, redo, last, toasts, dirty) = (std::mem::take(&mut self.undo), std::mem::take(&mut self.redo), self.last.take(), self.toast.len(), self.dirty);
        self.set_mode(Mode::Object);
        let r = f(self);
        self.toast.truncate(toasts);
        self.undo = undo;
        self.scene.sweep();
        if r.is_ok() { self.commit(name, before); } else { self.restore(before); (self.redo, self.last, self.dirty) = (redo, last, dirty); }
        r
    }
    pub fn push(&mut self, name: &str) { let s = self.snapshot(); self.commit(name, s); }
    /// The scene as it was before the last script, if nothing happened since.
    pub fn before_script(&self) -> Option<Scene> { self.undo.last().filter(|u| u.0 == "AI Python" && self.redo.is_empty()).map(|u| u.1.scene.resting()) }
    pub fn undo(&mut self) {
        if self.modal.is_some() { return self.cancel(); }
        match self.undo.pop() { Some((n, s)) => { let c = self.snapshot(); self.redo.push((n.clone(), c)); self.restore(s); self.last = None; self.dirty = true; self.say(format!("Undid {n}")); } None => self.say("Nothing to undo") }
    }
    pub fn redo(&mut self) {
        if self.modal.is_some() { return; }
        match self.redo.pop() { Some((n, s)) => { let c = self.snapshot(); self.undo.push((n.clone(), c)); self.restore(s); self.last = None; self.dirty = true; self.say(format!("Redid {n}")); } None => self.say("Nothing to redo") }
    }

    // ---- adjustable ops
    pub fn run(&mut self, op: Op) -> bool {
        let before = self.snapshot();
        if let Err(e) = self.apply(&op) { self.restore(before); self.err(e); return false; }
        self.commit(&op.name(), before.clone());
        self.last = Some((before, op));
        true
    }
    /// Re-run the last op with new settings.
    pub fn adjust(&mut self, op: Op) {
        let Some((before, _)) = self.last.take() else { return };
        self.restore(before.clone());
        if let Err(e) = self.apply(&op) { self.err(e); }
        self.last = Some((before, op));
    }
    fn edit(&mut self, f: impl FnOnce(&mut Mesh, &mut Sel)) -> Result<(), String> {
        let id = *self.sel.last().ok_or("Select an object first")?;
        let o = self.scene.get_mut(id).ok_or("Select an object first")?;
        let m = Arc::make_mut(&mut o.mesh);
        f(m, &mut self.esel);
        o.prim = None;
        self.esel.flush(&self.scene.get(id).unwrap().mesh, SelMode::Vert.min_for(&self.esel));
        Ok(())
    }
    fn apply(&mut self, op: &Op) -> Result<(), String> {
        use Op::*;
        let add = |s: &mut Self, name: &str, m: Mesh, prim: Option<Prim>, at: Vec3| {
            if s.mode == Mode::Edit {
                let inv = s.active().map(|o| o.mat().inverse()).unwrap_or(Mat4::IDENTITY);
                let mut m = m;
                m.transform(inv * Mat4::from_translation(at));
                return s.edit(|t, sel| { let n = t.pos.len() as u32; t.append(&m, 0); *sel = Sel::from_verts(t, n..t.pos.len() as u32); });
            }
            let mut o = Object::new(&s.scene.unique_name(name), m);
            o.prim = prim;
            o.pos = at;
            s.sel = vec![o.id];
            s.mode = Mode::Object;
            s.scene.objects.push(o);
            Ok(())
        };
        match op {
            Add { prim, o, at } => return add(self, prim.name(), build(*prim, o), Some(*prim), *at),
            Text { s, size, depth, at } => { let m = text(s, *size, *depth); if m.faces.is_empty() { return Err("Type some letters for the text".into()); } return add(self, s, m, None, *at); }
            Remesh { res } => { let o = self.active_mut().ok_or("Select an object first")?; o.mesh = Arc::new(remesh(&o.mesh, *res)); o.prim = None; self.esel = Sel::none(&self.active().unwrap().mesh); self.mask.clear(); return Ok(()); }
            _ => {}
        }
        if self.mode != Mode::Edit { return Err("Switch to Edit mode (Tab) to use this".into()); }
        if !matches!(op, LoopCut { .. } | Slice { .. }) && !self.esel.any() { return Err("Nothing is selected".into()); }
        let faces = self.esel.f.iter().any(|f| *f);
        if matches!(op, ExtrudeEach { .. } | Inset { .. } | Poke { .. } | Unwrap { .. }) && !faces { return Err("Select at least one face first".into()); }
        let (cur, m) = (self.cursor, self.active().map(|o| o.mat()).unwrap_or(Mat4::IDENTITY));
        let mut fail = None;
        self.edit(|t, s| match op {
            Extrude { dist } => { ops::extrude(t, s, Vec3::ZERO, true, *dist); }
            ExtrudeEach { dist } => ops::extrude_individual(t, s, *dist),
            Inset { w, depth, each } => ops::inset(t, s, *w, *depth, *each),
            Bevel { w, segs, profile } => { if s.e.is_empty() { fail = Some("Select some edges to bevel"); } ops::bevel(t, s, *w, *segs, *profile) }
            BevelVerts { w } => ops::bevel_verts(t, s, *w),
            LoopCut { edge, cuts, slide } => ops::loop_cut(t, s, *edge, *cuts, *slide),
            Subdivide { n, smooth } => ops::subdivide(t, s, *n, *smooth),
            Bridge { cuts, twist } => if !ops::bridge(t, s, *cuts, *twist) { fail = Some("Select two separate edge loops or faces to bridge"); },
            MergeDist { d } => { ops::merge_by_distance(t, s, *d); }
            Poke { off } => ops::poke(t, s, *off),
            Fatten { d } => ops::shrink_fatten(t, s, *d),
            Smooth { f, n } => { let v = s.v.clone(); ops::smooth_verts(t, Some(&v), *f, *n) }
            ToSphere { f } => ops::to_sphere(t, s, *f),
            Random { amt, seed } => ops::randomize(t, s, *amt, *seed),
            Spin { axis, angle, steps, height } => { let i = m.inverse(); ops::spin(t, s, i.transform_point3(cur), i.transform_vector3(Vec3::AXES[*axis as usize]), angle.to_radians(), *steps, *height) }
            TrisToQuads { angle } => ops::tris_to_quads(t, s, *angle),
            DissolveFlat { angle } => ops::dissolve_limited(t, s, *angle),
            Unwrap { angle, margin } => { let f = s.faces(); ops::uv_smart(t, &f, *angle, *margin) }
            Slice { p, n, clear, fill, flip } => {
                let only = faces && s.f.iter().any(|f| !*f);
                let i = m.inverse();
                let n = m.transpose().transform_vector3(*n) * if *flip { -1.0 } else { 1.0 };
                ops::bisect(t, s, i.transform_point3(*p), n, only, *clear, *fill)
            }
            _ => {}
        })?;
        match fail { Some(f) => Err(f.into()), None => Ok(()) }
    }
    /// Run an op, then let the mouse set its main value.
    pub fn run_drag(&mut self, op: Op, mouse: Vec2) {
        let Some((c, n)) = self.sel_frame() else { return self.err("Nothing is selected") };
        let axis = matches!(op, Op::Extrude { .. } | Op::ExtrudeEach { .. } | Op::Fatten { .. }).then_some((c, n));
        let before = self.snapshot();
        if self.run(op) { self.modal = Some(Modal { kind: ModalKind::Op { axis, center: c }, start: mouse, num: String::new(), drag: false, before, info: String::new(), fresh: true }); }
    }
    /// World centre and average normal of the edit selection.
    fn sel_frame(&self) -> Option<(Vec3, Vec3)> {
        let o = self.active()?;
        let vs = self.esel.verts();
        if vs.is_empty() { return None; }
        let c = vs.iter().map(|v| o.mesh.pos[*v as usize]).sum::<Vec3>() / vs.len() as f32;
        let n: Vec3 = self.esel.faces().iter().map(|f| o.mesh.face_normal_raw(&o.mesh.faces[*f])).sum();
        let m = o.mat();
        Some((m.transform_point3(c), m.inverse().transpose().transform_vector3(n.normalize_or(Vec3::Z)).normalize_or(Vec3::Z)))
    }

    // ---- modal transforms
    pub fn pivot_point(&self) -> Option<Vec3> {
        if self.pivot == Pivot::Cursor { return Some(self.cursor); }
        if self.anim { let p: Vec<Vec3> = self.sel.iter().filter_map(|i| self.scene.get(*i)).map(crate::anim::joint_at).collect(); return (!p.is_empty()).then(|| p.iter().sum::<Vec3>() / p.len() as f32); }
        if self.mode == Mode::Edit { return self.sel_frame().map(|x| x.0); }
        let p: Vec<Vec3> = self.sel.iter().filter_map(|i| self.scene.get(*i)).map(|o| o.pos).collect();
        (!p.is_empty()).then(|| p.iter().sum::<Vec3>() / p.len() as f32)
    }
    /// Orientation of the gizmo axes.
    pub fn basis(&self) -> glam::Mat3 { if self.local { self.active().map(|o| glam::Mat3::from_quat(o.quat())).unwrap_or_default() } else { glam::Mat3::IDENTITY } }
    pub fn begin(&mut self, k: Xf, con: Option<Con>, mouse: Vec2, drag: bool) {
        let Some(pivot) = self.pivot_point().filter(|_| self.mode != Mode::Sculpt) else { return self.err("Nothing is selected") };
        let orig = if self.mode == Mode::Edit {
            let o = self.active().unwrap();
            let sel = self.esel.verts();
            if sel.is_empty() { return self.err("Nothing is selected"); }
            let mut w: Vec<(u32, f32)> = sel.iter().map(|v| (*v, 1.0)).collect();
            if self.prop_edit {
                let m = o.mat();
                let sp: Vec<Vec3> = sel.iter().map(|v| m.transform_point3(o.mesh.pos[*v as usize])).collect();
                for i in 0..o.mesh.pos.len() {
                    if self.esel.v[i] { continue; }
                    let p = m.transform_point3(o.mesh.pos[i]);
                    let d = sp.iter().map(|q| q.distance_squared(p)).fold(f32::MAX, f32::min).sqrt() / self.prop_r;
                    if d < 1.0 { let t = 1.0 - d; w.push((i as u32, t * t * (3.0 - 2.0 * t))); }
                }
            }
            Orig::Verts { id: o.id, mesh: o.mesh.clone(), w }
        } else {
            // Attached parts come along. The animator works that out by itself.
            let mut ids = self.sel.clone();
            if !self.anim && self.pivot != Pivot::Individual { ids.extend(self.scene.below(&self.sel)); }
            let l: Vec<_> = ids.iter().filter_map(|i| self.scene.get(*i)).filter(|o| !o.locked).map(|o| (o.id, o.pos, o.quat(), o.scale)).collect();
            if l.is_empty() { return self.err("That object is locked"); }
            Orig::Objs(l)
        };
        self.play = false;
        let before = self.snapshot();
        self.modal = Some(Modal { kind: ModalKind::Xform { k, con, pivot, orig }, start: mouse, num: String::new(), drag, before, info: String::new(), fresh: false });
    }
    pub fn modal_update(&mut self, mouse: Vec2, size: Vec2, snap_flip: bool, fine: bool) {
        let Some(mut md) = self.modal.take() else { return };
        let snap = self.snap != snap_flip;
        let num: Option<f32> = md.num.parse().ok();
        let slow = if fine { 0.1 } else { 1.0 };
        match &md.kind {
            ModalKind::Op { axis, center } => {
                if let Some((_, op)) = &self.last {
                    let mut op = op.clone();
                    let s = self.active().map(|o| o.scale.abs().max_element()).unwrap_or(1.0).max(1e-6);
                    let v = num.unwrap_or_else(|| {
                        let px = self.cam.px(*center, size.y) * slow;
                        let d = mouse - md.start;
                        let raw = match axis {
                            Some((p, n)) => { let k = 1.0 / px.max(1e-9); let a = self.cam.project(*p, size).unwrap_or_default(); let b = self.cam.project(*p + *n * px * 50.0, size).unwrap_or_default(); let dir = b - a; if dir.length() < 8.0 { -d.y * px } else { d.dot(dir) / dir.length_squared() * 50.0 * px * (k * px) } }
                            None => d.length() * px,
                        } / s;
                        if snap { (raw / self.snap_step).round() * self.snap_step } else { raw }
                    });
                    if let Some(x) = op.main() {
                        *x = if axis.is_some() { v } else { v.max(0.0) };
                        md.info = format!("{}  {:.3}", self.last.as_ref().unwrap().1.name(), *x);
                    }
                    if self.last.as_ref().unwrap().1 != op { self.adjust(op); }
                }
            }
            ModalKind::Xform { k, con, pivot, orig } => {
                let b = self.basis();
                let ax = |i: usize| b.col(i);
                let an = |c: &Option<Con>| match c { None => String::new(), Some(Con::Axis(i)) => format!(" along {}", ["X", "Y", "Z"][*i]), Some(Con::Plane(i)) => format!(" locking {}", ["X", "Y", "Z"][*i]) };
                let mask = |f: f32| match con { None => Vec3::splat(f), Some(Con::Axis(i)) => { let mut v = Vec3::ONE; v[*i] = f; v } Some(Con::Plane(i)) => { let mut v = Vec3::splat(f); v[*i] = 1.0; v } };
                let t;
                let (mut dq, mut ds, mut dp) = (Quat::IDENTITY, Vec3::ONE, Vec3::ZERO);
                match k {
                    Xf::Move => {
                        let hit = |m: Vec2| -> Vec3 {
                            let (o, d) = self.cam.ray(m, size);
                            match con {
                                Some(Con::Axis(i)) => { let a = ax(*i); let w = o - *pivot; let (bb, dd, e) = (a.dot(d), a.dot(w), d.dot(w)); let den = 1.0 - bb * bb; if den < 1e-4 { Vec3::ZERO } else { a * ((dd - bb * e) / den) } }
                                Some(Con::Plane(i)) => { let n = ax(*i); let q = d.dot(n); if q.abs() < 1e-3 { Vec3::ZERO } else { o + d * ((*pivot - o).dot(n) / q) - *pivot } }
                                None => { let n = self.cam.forward(); o + d * ((*pivot - o).dot(n) / d.dot(n)) - *pivot }
                            }
                        };
                        dp = (hit(mouse) - hit(md.start)) * slow;
                        if let Some(n) = num { dp = match con { Some(Con::Axis(i)) => ax(*i) * n, Some(Con::Plane(i)) => (0..3).filter(|j| j != i).map(|j| ax(j) * n).sum(), None => ax(0) * n }; } else if snap {
                            if self.snap_vert {
                                if let Some(v) = self.snap_target(mouse, size, orig) { let d = v - *pivot; dp = match con { Some(Con::Axis(i)) => ax(*i) * d.dot(ax(*i)), Some(Con::Plane(i)) => d - ax(*i) * d.dot(ax(*i)), None => d }; }
                            } else { let l = b.transpose() * dp; dp = b * ((l / self.snap_step).round() * self.snap_step); }
                        }
                        t = Mat4::from_translation(dp);
                        let l = b.transpose() * dp;
                        md.info = format!("Move{}  X {:.3}  Y {:.3}  Z {:.3}", an(con), l.x, l.y, l.z);
                    }
                    Xf::Rotate => {
                        let c = self.cam.project(*pivot, size).unwrap_or(size * 0.5);
                        let mut a = (md.start - c).angle_to(mouse - c);
                        if !a.is_finite() { a = 0.0; }
                        let axis = match con { Some(Con::Axis(i) | Con::Plane(i)) => ax(*i), None => self.cam.forward() };
                        if axis.dot(self.cam.forward()) < 0.0 { a = -a; }
                        a *= slow;
                        if snap { let st = 15f32.to_radians(); a = (a / st).round() * st; }
                        if let Some(n) = num { a = n.to_radians(); }
                        dq = Quat::from_axis_angle(axis, a);
                        t = Mat4::from_translation(*pivot) * Mat4::from_quat(dq) * Mat4::from_translation(-*pivot);
                        md.info = format!("Rotate{}  {:.1}°", an(con), a.to_degrees());
                    }
                    Xf::Scale => {
                        let c = self.cam.project(*pivot, size).unwrap_or(size * 0.5);
                        let mut f = if md.drag { 1.0 + ((mouse - md.start).x - (mouse - md.start).y) * 0.008 * slow } else { let r = (mouse - c).length() / (md.start - c).length().max(12.0); 1.0 + (r - 1.0) * slow };
                        if snap { f = (f * 10.0).round() / 10.0; }
                        if let Some(n) = num { f = n; }
                        if f.abs() < 1e-4 { f = 1e-4; }
                        ds = mask(f);
                        let bm = Mat4::from_mat3(b);
                        t = Mat4::from_translation(*pivot) * bm * Mat4::from_scale(ds) * bm.transpose() * Mat4::from_translation(-*pivot);
                        md.info = format!("Scale{}  {:.3}", an(con), f);
                    }
                }
                if !md.num.is_empty() { md.info += &format!("   [{}]", md.num); }
                match orig {
                    Orig::Objs(l) => {
                        let each = self.pivot == Pivot::Individual;
                        for (id, p, q, s) in l {
                            let Some(o) = self.scene.get_mut(*id) else { continue };
                            o.pos = if each && *k != Xf::Move { *p } else { t.transform_point3(*p) };
                            if *k == Xf::Rotate { o.set_quat(dq * *q); }
                            if *k == Xf::Scale {
                                let r = glam::Mat3::from_quat(*q).transpose() * b;
                                let mut m = Vec3::ONE;
                                for i in 0..3 { for j in 0..3 { m[i] += (ds[j] - 1.0) * r.col(j)[i] * r.col(j)[i]; } }
                                o.scale = *s * m;
                            }
                        }
                    }
                    Orig::Verts { id, mesh, w } => if let Some(o) = self.scene.get_mut(*id) {
                        let m = o.mat();
                        let l = m.inverse() * t * m;
                        let mut n = (**mesh).clone();
                        for (v, f) in w {
                            let p = mesh.pos[*v as usize];
                            n.pos[*v as usize] = if *f >= 1.0 { l.transform_point3(p) } else if *k == Xf::Rotate { let q = Quat::IDENTITY.slerp(dq, *f); m.inverse().transform_point3(*pivot + q * (m.transform_point3(p) - *pivot)) } else { p.lerp(l.transform_point3(p), *f) };
                        }
                        o.mesh = Arc::new(n);
                        o.prim = None;
                    },
                }
                let _ = dp;
            }
        }
        if matches!(md.kind, ModalKind::Xform { .. }) { self.follow(); }
        self.modal = Some(md);
    }
    fn snap_target(&self, mouse: Vec2, size: Vec2, orig: &Orig) -> Option<Vec3> {
        let mut best: Option<(f32, Vec3)> = None;
        for o in self.scene.objects.iter().filter(|o| o.visible) {
            let mut skip: std::collections::HashSet<u32> = Default::default();
            match orig { Orig::Objs(l) => if l.iter().any(|x| x.0 == o.id) { continue }, Orig::Verts { id, w, .. } => if *id == o.id { skip = w.iter().map(|x| x.0).collect() } }
            let m = o.mat();
            for (i, p) in o.mesh.pos.iter().enumerate() {
                if skip.contains(&(i as u32)) { continue; }
                let p = m.transform_point3(*p);
                if let Some(s) = self.cam.project(p, size) { let d = s.distance(mouse); if d < 28.0 && best.map_or(true, |b| d < b.0) { best = Some((d, p)); } }
            }
        }
        best.map(|b| b.1)
    }
    pub fn constrain(&mut self, c: Con) {
        if let Some(Modal { kind: ModalKind::Xform { con, .. }, .. }) = &mut self.modal { *con = if *con == Some(c) { None } else { Some(c) }; }
    }
    pub fn confirm(&mut self) {
        if let Some(m) = self.modal.take() {
            if let ModalKind::Xform { k, .. } = m.kind { if self.anim { let l: Vec<u64> = self.sel.iter().copied().filter(|i| self.scene.get(*i).is_some_and(|o| !o.locked)).collect(); self.key_at(&l); } self.commit(match k { Xf::Move => "Move", Xf::Rotate => "Rotate", Xf::Scale => "Scale" }, m.before); }
        }
    }
    pub fn cancel(&mut self) {
        if let Some(m) = self.modal.take() { if m.fresh { self.undo.pop(); self.last = None; } self.restore(m.before); }
    }

    // ---- modes and object commands
    pub fn set_mode(&mut self, m: Mode) {
        if self.mode == m { return; }
        if self.modal.is_some() { self.confirm(); }
        if m != Mode::Object {
            // With nothing picked, the obvious choice is the newest shape in view.
            if self.active().is_none() { self.sel = self.scene.objects.iter().rev().find(|o| o.visible && !o.locked && !o.soft()).map(|o| o.id).into_iter().collect(); }
            let Some(o) = self.active() else { return self.err("Add a shape first") };
            if o.fx.is_some() { return self.err("That's an effect. Its settings are in the VFX tab"); }
            if o.locked { return self.err("That object is locked"); }
            if o.lamp.is_some() { return self.err("That's a light. Its settings are in the panel"); }
            let id = o.id;
            self.leave_anim();
            self.sel = vec![id];
        }
        self.mode = m;
        if m != Mode::Object { self.leave_vfx(); }
        self.last = None;
        self.mask.clear();
        self.mask_ver += 1;
        if let Some(o) = self.active() { self.esel = if m == Mode::Edit { Sel::all(&o.mesh) } else { Sel::none(&o.mesh) }; }
        if matches!(self.tool, Tool::LoopCut | Tool::Knife) || m == Mode::Sculpt { self.tool = Tool::Move; }
    }
    pub fn set_smode(&mut self, m: SelMode) {
        let old = self.smode;
        self.smode = m;
        let Some(o) = self.active() else { return };
        let mesh = o.mesh.clone();
        // Going to a narrower mode keeps only complete elements.
        let from = if (m as u8) > (old as u8) { m } else { old };
        self.esel.flush(&mesh, from);
    }
    pub fn click_edit(&mut self, mouse: Vec2, size: Vec2, add: bool, looped: bool) {
        let Some(o) = self.active() else { return };
        let (mesh, m) = (o.mesh.clone(), o.mat());
        let hit = self.pick(mouse, size);
        if !add && !looped { self.esel = Sel::none(&mesh); }
        if looped {
            let Some(e) = self.near_edge(mouse, size) else { return };
            if self.smode == SelMode::Face {
                let (_, faces) = ops::edge_ring(&mesh, e);
                if !add { self.esel = Sel::none(&mesh); }
                faces.iter().for_each(|f| self.esel.f[*f as usize] = true);
                return self.esel.flush(&mesh, SelMode::Face);
            }
            if !add { self.esel = Sel::none(&mesh); }
            let l = ops::edge_loop(&mesh, e);
            if self.smode == SelMode::Vert { l.iter().flatten().for_each(|v| self.esel.v[*v as usize] = true); } else { self.esel.e.extend(l); }
            return self.esel.flush(&mesh, self.smode);
        }
        match (self.smode, hit) {
            (_, None) => {}
            (SelMode::Vert, Some(Pick::Vert(v))) => self.esel.v[v as usize] ^= true,
            (SelMode::Edge, Some(Pick::Edge(e))) => if !self.esel.e.remove(&e) { self.esel.e.insert(e); },
            (SelMode::Face, Some(Pick::Face(f))) => self.esel.f[f] ^= true,
            _ => {}
        }
        let _ = m;
        self.esel.flush(&mesh, self.smode);
    }
    /// What is under the pointer in Edit mode.
    pub fn pick(&self, mouse: Vec2, size: Vec2) -> Option<Pick> {
        let o = self.active()?;
        let m = o.mat();
        let (ro, rd) = self.cam.ray(mouse, size);
        let inv = m.inverse();
        let (lo, ld) = (inv.transform_point3(ro), inv.transform_vector3(rd));
        let hit = o.mesh.raycast(lo, ld);
        let see = self.xray || self.shading == Shading::Wire;
        match self.smode {
            SelMode::Face => hit.map(|h| Pick::Face(h.1)),
            SelMode::Vert => {
                let mut c: Vec<(f32, u32)> = o.mesh.pos.iter().enumerate().filter_map(|(i, p)| { let s = self.cam.project(m.transform_point3(*p), size)?; let d = s.distance(mouse); (d < 18.0).then_some((d, i as u32)) }).collect();
                c.sort_by(|a, b| a.0.total_cmp(&b.0));
                let eye = inv.transform_point3(self.cam.eye());
                c.iter().take(16).find(|(_, v)| { let p = o.mesh.pos[*v as usize]; see || self.cam.ortho || o.mesh.raycast(eye, p - eye).map_or(true, |h| h.0 > 0.998) }).map(|x| Pick::Vert(x.1))
            }
            SelMode::Edge => self.near_edge(mouse, size).map(Pick::Edge),
        }
    }
    pub fn near_edge(&self, mouse: Vec2, size: Vec2) -> Option<Edge> {
        let o = self.active()?;
        let m = o.mat();
        let sp: Vec<Option<Vec2>> = o.mesh.pos.iter().map(|p| self.cam.project(m.transform_point3(*p), size)).collect();
        let eye = m.inverse().transform_point3(self.cam.eye());
        let see = self.xray || self.shading == Shading::Wire || self.cam.ortho;
        let mut c: Vec<(f32, Edge, f32)> = o.mesh.edges().into_iter().filter_map(|e| {
            let (a, b) = (sp[e[0] as usize]?, sp[e[1] as usize]?);
            let t = ((mouse - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
            let d = mouse.distance(a.lerp(b, t));
            (d < 22.0).then_some((d, e, t))
        }).collect();
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        c.iter().take(16).find(|(_, e, t)| { let p = o.mesh.pos[e[0] as usize].lerp(o.mesh.pos[e[1] as usize], *t); see || o.mesh.raycast(eye, p - eye).map_or(true, |h| h.0 > 0.995) }).map(|x| x.1)
    }
    /// Closest visible object under the pointer, with the world hit point.
    pub fn pick_obj(&mut self, mouse: Vec2, size: Vec2) -> Option<(u64, Vec3, Vec3)> {
        let (ro, rd) = self.cam.ray(mouse, size);
        let mut best: Option<(f32, u64, Vec3)> = None;
        for o in self.scene.objects.iter().filter(|o| o.visible) {
            let mesh = self.cache.get(&o.id).map(|c| c.eval.clone()).unwrap_or(o.mesh.clone());
            if o.bone.is_some() && !self.anim { continue; } if o.soft() { if self.cam.project(o.pos, size).is_some_and(|s| s.distance(mouse) < if o.bone.is_some() { 12.0 } else { 22.0 }) { let d = (o.pos - ro).dot(rd); if best.map_or(true, |b| d < b.0) { best = Some((d, o.id, Vec3::Z)); } } continue; }
            let i = o.mat().inverse();
            let (lo, ld) = (i.transform_point3(ro), i.transform_vector3(rd));
            let mut h = mesh.raycast(lo, ld).map(|h| (h.0, mesh.face_normal(&mesh.faces[h.1])));
            if mesh.faces.is_empty() { for p in &o.mesh.pos { let w = o.mat().transform_point3(*p); if self.cam.project(w, size).is_some_and(|s| s.distance(mouse) < 14.0) { h = Some(((w - ro).dot(rd), Vec3::Z)); } } }
            if let Some(h) = h { if best.map_or(true, |b| h.0 < b.0) { best = Some((h.0, o.id, i.transpose().transform_vector3(h.1).normalize_or(Vec3::Z))); } }
        }
        best.map(|b| (b.1, ro + rd * b.0, b.2))
    }
    pub fn click_object(&mut self, mouse: Vec2, size: Vec2, add: bool) {
        match self.pick_obj(mouse, size) {
            Some((id, ..)) => self.select(id, add),
            None => if !add { self.sel.clear(); },
        }
    }
    pub fn select(&mut self, id: u64, add: bool) {
        if self.mode != Mode::Object { if self.sel.last() != Some(&id) { self.set_mode(Mode::Object); } else { return; } }
        if add { if self.sel.last() == Some(&id) { self.sel.pop(); } else { self.sel.retain(|x| *x != id); self.sel.push(id); } } else { self.sel = vec![id]; }
        self.last = None;
    }
    pub fn box_select(&mut self, a: Vec2, b: Vec2, size: Vec2, add: bool) {
        let (lo, hi) = (a.min(b), a.max(b));
        let inside = |p: Option<Vec2>| p.is_some_and(|p| p.cmpge(lo).all() && p.cmple(hi).all());
        if self.mode == Mode::Object {
            if !add { self.sel.clear(); }
            for o in self.scene.objects.iter().filter(|o| o.visible) {
                let (a, b) = o.mesh.bounds();
                let m = o.mat();
                if (o.mesh.pos.iter().any(|p| inside(self.cam.project(m.transform_point3(*p), size))) || inside(self.cam.project(m.transform_point3((a + b) * 0.5), size))) && !self.sel.contains(&o.id) { self.sel.push(o.id); }
            }
            return;
        }
        let Some(o) = self.active() else { return };
        let (mesh, m) = (o.mesh.clone(), o.mat());
        if !add { self.esel = Sel::none(&mesh); }
        let see = self.xray || self.shading == Shading::Wire;
        let eye = m.inverse().transform_point3(self.cam.eye());
        let fwd = m.inverse().transform_vector3(self.cam.forward());
        let front: Vec<bool> = mesh.faces.iter().map(|f| see || { let n = mesh.face_normal(f); if self.cam.ortho { n.dot(fwd) < 0.0 } else { n.dot(mesh.center(f) - eye) < 0.0 } }).collect();
        let mut vis = vec![see || mesh.faces.is_empty(); mesh.pos.len()];
        for (f, k) in mesh.faces.iter().zip(&front) { if *k { f.v.iter().for_each(|v| vis[*v as usize] = true); } }
        for e in &mesh.loose { vis[e[0] as usize] = true; vis[e[1] as usize] = true; }
        let sp: Vec<bool> = mesh.pos.iter().enumerate().map(|(i, p)| vis[i] && inside(self.cam.project(m.transform_point3(*p), size))).collect();
        match self.smode {
            SelMode::Vert => sp.iter().enumerate().filter(|x| *x.1).for_each(|x| self.esel.v[x.0] = true),
            SelMode::Edge => self.esel.e.extend(mesh.edges().into_iter().filter(|e| sp[e[0] as usize] && sp[e[1] as usize])),
            SelMode::Face => for (i, f) in mesh.faces.iter().enumerate() { if front[i] && inside(self.cam.project(m.transform_point3(mesh.center(f)), size)) { self.esel.f[i] = true; } },
        }
        self.esel.flush(&mesh, self.smode);
    }

    pub fn delete_objects(&mut self) {
        if self.sel.is_empty() { return self.err("Nothing is selected"); }
        self.push("Delete");
        let s = std::mem::take(&mut self.sel);
        let n = self.scene.objects.len();
        self.scene.objects.retain(|o| !s.contains(&o.id) || o.locked);
        if self.scene.objects.len() == n { self.undo.pop(); self.sel = s; self.err("Locked objects can't be deleted"); }
        self.scene.sweep();
    }
    pub fn duplicate(&mut self) -> bool {
        if self.sel.is_empty() { self.err("Nothing is selected"); return false; }
        self.push("Duplicate");
        // Bones come along with their model.
        for id in self.sel.clone() { for b in self.scene.get(id).and_then(|o| o.skin.clone()).iter().flat_map(|k| &k.bones) { if !self.sel.contains(&b.id) { self.sel.insert(0, b.id); } } }
        let old: Vec<u64> = self.sel.iter().copied().filter(|i| self.scene.get(*i).is_some()).collect();
        let mut ns = vec![];
        for id in self.sel.clone() { if let Some(o) = self.scene.get(id) { let mut c = o.clone(); c.id = new_id(); c.locked = false; c.name = self.scene.unique_name(&o.name); ns.push(c.id); self.scene.objects.push(c); } }
        // Copies follow the copy of what the original followed.
        for (i, id) in ns.iter().enumerate() { let o = self.scene.get_mut(*id).unwrap(); if let Some(j) = o.attach.and_then(|a| old.iter().position(|x| *x == a)) { let _ = i; o.attach = Some(ns[j]); } if let Some(k) = &mut o.skin { for b in &mut Arc::make_mut(k).bones { if let Some(j) = old.iter().position(|x| *x == b.id) { b.id = ns[j]; } } } }
        self.sel = ns;
        true
    }
    /// Tools that need meshes stop here when an effect is selected.
    fn has_fx(&mut self) -> bool { let y = self.sel.iter().any(|i| self.scene.get(*i).is_some_and(|o| o.soft())); if y { self.err("Effects and lights can't be joined or cut"); } y }
    pub fn add_effect(&mut self, name: &str) {
        let Some(e) = crate::vfx::preset(name) else { return };
        if self.mode != Mode::Object { self.set_mode(Mode::Object); }
        self.push(&format!("Add {name}"));
        let mut o = Object::effect(&self.scene.unique_name(name), e);
        o.pos = self.cursor;
        // Weather falls from above.
        if matches!(name, "Rain" | "Snow") { o.pos.z += 5.0; } else if matches!(name, "Magic" | "Fireflies" | "Explosion") { o.pos.z += 1.0; }
        self.sel = vec![o.id];
        self.scene.objects.push(o);
        self.enter_vfx();
        (self.fx_t, self.fx_play) = (0.0, true);
    }
    pub fn add_lamp(&mut self, k: crate::light::Bulb) {
        if self.mode != Mode::Object { self.set_mode(Mode::Object); }
        let n = match k { crate::light::Bulb::Point => "Light", crate::light::Bulb::Spot => "Spotlight" };
        self.push(&format!("Add {n}"));
        let mut o = Object::light(&self.scene.unique_name(n), crate::light::Lamp::new(k));
        o.pos = self.cursor + Vec3::Z * 4.0;
        self.sel = vec![o.id];
        self.scene.objects.push(o);
    }
    /// Starts without the arrows, which would sit right on top of the effect.
    pub fn enter_vfx(&mut self) { self.set_mode(Mode::Object); self.leave_anim(); if !self.vfx { self.tool = Tool::Select; } self.vfx = true; }
    pub fn leave_vfx(&mut self) { if self.vfx { self.tool = Tool::Move; } self.vfx = false; }
    pub fn join(&mut self) {
        if self.has_fx() { return; }
        if self.sel.len() < 2 { return self.err("Select two or more objects to join"); }
        self.push("Join");
        let id = *self.sel.last().unwrap();
        let inv = self.scene.get(id).unwrap().mat().inverse();
        let others: Vec<Object> = self.sel.iter().filter(|x| **x != id).filter_map(|i| self.scene.get(*i).cloned()).collect();
        let parts: Vec<(Mesh, Vec<Material>)> = others.iter().map(|o| { let mut m = self.scene.eval(o); m.transform(inv * o.mat()); (m, o.mats.clone()) }).collect();
        let t = self.scene.get_mut(id).unwrap();
        for (m, mats) in parts { let off = t.mats.len() as u16; Arc::make_mut(&mut t.mesh).append(&m, off); t.mats.extend(mats); }
        t.prim = None;
        self.scene.objects.retain(|o| !others.iter().any(|x| x.id == o.id));
        self.sel = vec![id];
    }
    pub fn separate_loose(&mut self) {
        let Some(o) = self.active().cloned() else { return self.err("Select an object first") };
        let (lab, n) = o.mesh.islands();
        if n < 2 { return self.err("It's already a single piece"); }
        if n > 2000 { return self.err("Too many loose pieces to separate"); }
        self.push("Separate Loose Parts");
        self.mode = Mode::Object;
        let mut parts = vec![Mesh { pos: o.mesh.pos.clone(), ..Default::default() }; n];
        for f in &o.mesh.faces { parts[lab[f.v[0] as usize] as usize].faces.push(f.clone()); }
        for e in &o.mesh.loose { parts[lab[e[0] as usize] as usize].loose.push(*e); }
        self.scene.objects.retain(|x| x.id != o.id);
        self.sel.clear();
        for mut m in parts {
            if m.faces.is_empty() && m.loose.is_empty() { continue; }
            m.compact(&|_| false);
            let mut c = o.clone();
            c.id = new_id(); c.prim = None; c.name = self.scene.unique_name(&o.name); c.mesh = Arc::new(m);
            self.sel.push(c.id);
            self.scene.objects.push(c);
        }
        self.origin_to_center(false);
    }
    pub fn separate_sel(&mut self) {
        if !self.esel.f.iter().any(|f| *f) { return self.err("Select some faces to separate"); }
        if self.esel.f.iter().all(|f| *f) { return self.err("Leave some faces unselected"); }
        self.push("Separate");
        let Some(o) = self.active().cloned() else { return };
        let mut out = Mesh::default();
        let _ = self.edit(|m, s| out = ops::separate(m, s));
        let mut c = o.clone();
        c.id = new_id(); c.prim = None; c.name = self.scene.unique_name(&o.name); c.mesh = Arc::new(out);
        self.scene.objects.push(c);
    }
    pub fn origin_to_center(&mut self, undo: bool) {
        if undo { self.push("Set Origin"); }
        for id in self.sel.clone() { if let Some(o) = self.scene.get_mut(id) { let (a, b) = o.mesh.bounds(); let c = (a + b) * 0.5; o.pos = o.mat().transform_point3(c); Arc::make_mut(&mut o.mesh).pos.iter_mut().for_each(|p| *p -= c); } }
    }
    pub fn origin_to_cursor(&mut self) {
        self.push("Set Origin");
        let w = self.cursor;
        for id in self.sel.clone() { if let Some(o) = self.scene.get_mut(id) { let c = o.mat().inverse().transform_point3(w); o.pos = w; o.prim = None; Arc::make_mut(&mut o.mesh).pos.iter_mut().for_each(|p| *p -= c); } }
    }
    pub fn apply_xform(&mut self) {
        self.push("Apply Transforms");
        for id in self.sel.clone() { if let Some(o) = self.scene.get_mut(id).filter(|o| !o.soft()) { if o.rot != Vec3::ZERO { o.prim = None; } let m = Mat4::from_scale_rotation_translation(o.scale, o.quat(), Vec3::ZERO); Arc::make_mut(&mut o.mesh).transform(m); o.rot = Vec3::ZERO; o.scale = Vec3::ONE; } }
    }
    pub fn apply_mods(&mut self) {
        self.push("Apply Modifiers");
        for id in self.sel.clone() { let Some(o) = self.scene.get(id).filter(|o| !o.mods.is_empty()) else { continue }; let m = self.scene.eval(o); let o = self.scene.get_mut(id).unwrap(); o.mesh = Arc::new(m); o.mods.clear(); o.prim = None; }
        if let Some(o) = self.active() { self.esel = Sel::none(&o.mesh); }
    }
    pub fn apply_mod(&mut self, i: usize) {
        self.push("Apply Modifier");
        let Some(o) = self.active().cloned() else { return };
        let mut one = o.clone();
        one.mods = vec![o.mods[i].clone()];
        one.mods[0].on = true;
        let m = self.scene.eval(&one);
        let a = self.active_mut().unwrap();
        a.mesh = Arc::new(m); a.mods.remove(i); a.prim = None;
        self.esel = Sel::none(&self.active().unwrap().mesh);
    }
    /// Cut, join or intersect the active object with the others right away.
    pub fn quick_bool(&mut self, op: BoolOp) {
        if self.has_fx() { return; }
        if self.sel.len() < 2 { return self.err("Select the cutters first, then the object to keep"); }
        self.push(match op { BoolOp::Difference => "Subtract", BoolOp::Union => "Union", BoolOp::Intersect => "Intersect" });
        let id = *self.sel.last().unwrap();
        let mut t = self.scene.eval(self.scene.get(id).unwrap());
        let inv = self.scene.get(id).unwrap().mat().inverse();
        let mut mats = self.scene.get(id).unwrap().mats.clone();
        for x in self.sel.iter().filter(|x| **x != id) { let o = self.scene.get(*x).unwrap(); let mut m = self.scene.eval(o); m.transform(inv * o.mat()); let off = mats.len() as u16; m.faces.iter_mut().for_each(|f| f.mat += off); mats.extend(o.mats.clone()); t = crate::csg::boolean(&t, &m, op); }
        if t.faces.is_empty() { let (_, s) = self.undo.pop().unwrap(); self.restore(s); return self.err("Those shapes leave nothing behind"); }
        let s = std::mem::take(&mut self.sel);
        self.scene.objects.retain(|o| o.id == id || !s.contains(&o.id));
        let o = self.scene.get_mut(id).unwrap();
        o.mesh = Arc::new(t); o.mods.clear(); o.mats = mats; o.prim = None;
        self.sel = vec![id];
    }
    pub fn shade(&mut self, smooth: bool) {
        self.push(if smooth { "Shade Smooth" } else { "Shade Flat" });
        let (edit, f) = (self.mode == Mode::Edit && self.esel.any(), self.esel.f.clone());
        for id in self.sel.clone() { if let Some(o) = self.scene.get_mut(id) { Arc::make_mut(&mut o.mesh).faces.iter_mut().enumerate().for_each(|(i, x)| if !edit || f[i] { x.smooth = smooth; }); } }
    }
    /// Run a simple edit-mode command with undo.
    pub fn do_edit(&mut self, name: &str, f: impl FnOnce(&mut Mesh, &mut Sel) -> Result<(), &'static str>) {
        if self.mode != Mode::Edit { return self.err("Switch to Edit mode (Tab) to use this"); }
        let before = self.snapshot();
        let mut r = Ok(());
        let _ = self.edit(|m, s| r = f(m, s));
        match r { Ok(()) => self.commit(name, before), Err(e) => { self.restore(before); self.err(e); } }
    }
    pub fn delete_elems(&mut self, w: SelMode) { self.do_edit("Delete", |m, s| if s.any() { ops::delete(m, s, w); Ok(()) } else { Err("Nothing is selected") }); }
    pub fn dissolve(&mut self) { let k = self.smode; self.do_edit("Dissolve", |m, s| if s.any() { ops::dissolve(m, s, k); Ok(()) } else { Err("Nothing is selected") }); }
    pub fn merge(&mut self, at: MergeAt) { self.do_edit("Merge", |m, s| if s.verts().len() > 1 { ops::merge(m, s, at); Ok(()) } else { Err("Select two or more vertices") }); }
    pub fn select_all(&mut self, on: bool) {
        if self.mode == Mode::Object { self.sel = if on { self.scene.objects.iter().filter(|o| o.visible).map(|o| o.id).collect() } else { vec![] }; return; }
        if let Some(o) = self.active() { self.esel = if on { Sel::all(&o.mesh) } else { Sel::none(&o.mesh) }; }
        if self.mode == Mode::Sculpt { self.mask.clear(); self.mask_ver += 1; }
    }
    pub fn invert_sel(&mut self) {
        if self.mode == Mode::Object { self.sel = self.scene.objects.iter().filter(|o| o.visible && !self.sel.contains(&o.id)).map(|o| o.id).collect(); return; }
        if self.mode == Mode::Sculpt { self.mask.iter_mut().for_each(|m| *m = 1.0 - *m); self.mask_ver += 1; return; }
        let Some(m) = self.active().map(|o| o.mesh.clone()) else { return };
        match self.smode { SelMode::Vert => self.esel.v.iter_mut().for_each(|v| *v = !*v), SelMode::Face => self.esel.f.iter_mut().for_each(|v| *v = !*v), SelMode::Edge => self.esel.e = m.edges().into_iter().filter(|e| !self.esel.e.contains(e)).collect() }
        self.esel.flush(&m, self.smode);
    }
    pub fn grow(&mut self, more: bool) {
        let Some(m) = self.active().map(|o| o.mesh.clone()) else { return };
        let nb = m.neighbors();
        let v = self.esel.v.clone();
        self.esel.v = (0..v.len()).map(|i| if more { v[i] || nb[i].iter().any(|n| v[*n as usize]) } else { v[i] && nb[i].iter().all(|n| v[*n as usize]) }).collect();
        self.esel.flush(&m, SelMode::Vert);
    }
    pub fn linked(&mut self) {
        let Some(m) = self.active().map(|o| o.mesh.clone()) else { return };
        let (l, _) = m.islands();
        let on: std::collections::HashSet<u32> = self.esel.verts().iter().map(|v| l[*v as usize]).collect();
        self.esel = Sel::from_verts(&m, (0..l.len() as u32).filter(|v| on.contains(&l[*v as usize])));
    }
    pub fn select_by(&mut self, f: impl Fn(&Mesh) -> Sel) { if let Some(o) = self.active() { self.esel = f(&o.mesh); } }
    pub fn insert(&mut self, objs: Vec<Object>, what: &str, fit: Option<f32>) {
        self.push(what);
        self.mode = Mode::Object;
        self.sel = objs.iter().map(|o| o.id).collect();
        for mut o in objs { o.name = self.scene.unique_name(if o.name.is_empty() { "Mesh" } else { &o.name }); self.scene.objects.push(o); }
        let ids = self.sel.clone();
        if let Some((a, b)) = self.scene.bounds(&|o| ids.contains(&o.id)) {
            let s = (b - a).max_element();
            // Downloaded models come in every scale imaginable.
            if let Some(f) = fit.filter(|_| s > 0.0) {
                let k = f / s;
                let c = Vec3::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5, a.z);
                for id in &ids { let o = self.scene.get_mut(*id).unwrap(); o.pos = (o.pos - c) * k; o.scale *= k; }
            }
            self.frame_sel();
        }
    }
    pub fn frame_sel(&mut self) {
        let b = if self.mode == Mode::Edit && self.esel.any() {
            self.active().map(|o| { let m = o.mat(); self.esel.verts().iter().map(|v| m.transform_point3(o.mesh.pos[*v as usize])).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p))) })
        } else { let s = self.sel.clone(); self.scene.bounds(&|o| s.contains(&o.id)) }.or_else(|| self.scene.bounds(&|o| o.visible));
        if let Some((a, b)) = b { self.cam.frame(a, b); }
    }
    pub fn frame_all(&mut self) { if let Some((a, b)) = self.scene.bounds(&|o| o.visible) { self.cam.frame(a, b); } }

    // ---- sculpting
    pub fn sculpt(&mut self, mouse: Vec2, size: Vec2, start: bool, invert: bool, smooth: bool) {
        let Some(o) = self.active() else { return };
        let (id, m) = (o.id, o.mat());
        let i = m.inverse();
        let (ro, rd) = self.cam.ray(mouse, size);
        let (lo, ld) = (i.transform_point3(ro), i.transform_vector3(rd));
        let b = if smooth { Brush::Smooth } else { self.brush };
        let hit = if let (Brush::Grab, Some(s)) = (b, &self.stroke) {
            let n = i.transform_vector3(self.cam.forward());
            Some(lo + ld * ((s.start - lo).dot(n) / ld.dot(n)))
        } else { o.mesh.raycast(lo, ld).map(|h| lo + ld * h.0) };
        let Some(c) = hit else { return };
        if start || self.stroke.is_none() { let mesh = self.active().unwrap().mesh.clone(); self.push("Sculpt"); self.stroke = Some(Stroke::new(&mesh, c)); }
        let r = self.brush_r / o_scale(m);
        let (st, br, sym) = (self.brush_s, b, self.sym);
        let mut s = self.stroke.take().unwrap();
        let o = self.scene.get_mut(id).unwrap();
        o.prim = None;
        let mesh = Arc::make_mut(&mut o.mesh);
        dab(mesh, &mut s, &mut self.mask, br, c, r, st, invert, sym);
        refresh(mesh, &mut s);
        self.stroke = Some(s);
        self.mask_ver += 1;
    }

    // ---- drawing
    pub fn stats(&self) -> (usize, usize, usize) {
        let l: Vec<&Object> = if self.sel.is_empty() { self.scene.objects.iter().filter(|o| o.visible).collect() } else { self.sel.iter().filter_map(|i| self.scene.get(*i)).collect() };
        l.iter().map(|o| self.cache.get(&o.id).map(|c| &c.eval).unwrap_or(&o.mesh)).fold((0, 0, 0), |a, m| (a.0 + m.pos.len(), a.1 + m.faces.len(), a.2 + m.tri_count()))
    }
    /// The sound itself, worked out once and kept.
    pub fn tone(&mut self, s: &Arc<crate::sfx::Sound>) -> Arc<Vec<f32>> {
        // Where it plays doesn't change how it sounds.
        let same = |a: &crate::sfx::Sound| a.layers == s.layers && (a.length, a.volume, a.looped, a.room, a.space, a.seed) == (s.length, s.volume, s.looped, s.room, s.space, s.seed);
        if let Some(t) = self.tones.iter().find(|t| same(&t.0)) { return t.1.clone(); }
        if self.tones.len() > 40 { self.tones.remove(0); }
        let t = Arc::new(s.render());
        self.tones.push((s.clone(), t.clone()));
        t
    }
    /// The objects and shapes there are, to find out later what is new.
    pub fn have(&self) -> std::collections::HashMap<u64, usize> { self.scene.objects.iter().map(|o| (o.id, Arc::as_ptr(&o.mesh) as usize)).collect() }
    /// Lets the parts that weren't there before appear one by one.
    pub fn reveal(&mut self, had: &std::collections::HashMap<u64, usize>) {
        let l: Vec<_> = self.scene.objects.iter().filter(|o| o.visible && !o.soft() && !had.contains_key(&o.id)).map(|o| (o.id, o.name.clone())).collect();
        self.live.done(&l);
    }
    /// Keeps what is being built in view until the user takes over.
    pub fn keep_up(&mut self) {
        if self.along.is_none() && self.scene.objects.is_empty() { self.along = Some(self.cam); }
        let Some(was) = self.along else { return };
        if (was.yaw - self.cam.yaw).abs() + (was.pitch - self.cam.pitch).abs() > 1e-3 { self.along = None; return; }
        let b = |o: &Object| { let (a, b) = o.mesh.bounds(); let m = o.mat(); (0..8).map(|i| m.transform_point3(Vec3::new(if i & 1 > 0 { a.x } else { b.x }, if i & 2 > 0 { a.y } else { b.y }, if i & 4 > 0 { a.z } else { b.z }))).fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p), b.max(p))) };
        let l = self.live.parts.iter().filter(|o| !o.mesh.pos.is_empty()).map(b).reduce(|x, y| (x.0.min(y.0), x.1.max(y.1)));
        if let Some((a, b)) = l { self.cam.frame(a, b); self.along = Some(self.cam); }
    }
    pub fn frame(&mut self) -> Frame {
        let edit_id = (self.mode != Mode::Object).then(|| self.sel.last().copied()).flatten();
        let mut objs = vec![];
        let moved: HashMap<u64, Mat4> = self.ride.as_ref().map_or_else(HashMap::new, |r| self.scene.objects.iter().filter_map(|o| Some((o.id, r.at(&self.scene, o)?))).collect());
        for o in self.scene.objects.iter().chain(&self.live.parts).chain(self.ride.iter().flat_map(|r| &r.track)).filter(|o| o.visible) {
            if o.soft() || self.live.hides(o.id) { continue; }
            let lines = self.shading == Shading::Wire || self.wire || o.mesh.faces.is_empty();
            let deps: Vec<(Arc<Mesh>, Mat4)> = o.mods.iter().filter_map(|m| if let Mod::Boolean { target: Some(t), .. } = m.m { self.scene.get(t) } else { None }).flat_map(|t| std::iter::once((t.mesh.clone(), o.mat().inverse() * t.mat())).chain(t.mods.iter().filter_map(|m| if let Mod::Boolean { target: Some(t), .. } = m.m { self.scene.get(t) } else { None }).map(|t| (t.mesh.clone(), t.mat())))).collect();
            let sculpting = self.mode == Mode::Sculpt && edit_id == Some(o.id);
            let mask = if sculpting { self.mask_ver } else { 0 };
            let ok = self.cache.get(&o.id).is_some_and(|c| Arc::ptr_eq(&c.mesh, &o.mesh) && c.mods == o.mods && c.angle == o.smooth_angle && (c.lines || !lines) && c.mask == mask && c.deps.len() == deps.len() && c.deps.iter().zip(&deps).all(|(a, b)| Arc::ptr_eq(&a.0, &b.0) && a.1 == b.1));
            if !ok {
                self.ver += 1;
                let same = self.cache.get(&o.id).filter(|c| Arc::ptr_eq(&c.mesh, &o.mesh) && c.mods == o.mods && deps.is_empty()).map(|c| c.eval.clone());
                let eval = same.unwrap_or_else(|| if o.mods.iter().any(|m| m.on) && !(sculpting && self.stroke.is_some()) { Arc::new(self.scene.eval(o)) } else { o.mesh.clone() });
                let mut g = geo(&eval, o.smooth_angle, (sculpting && self.mask.len() == eval.pos.len()).then_some(&self.mask[..]), lines);
                if eval.faces.is_empty() { g.batches.clear(); }
                self.cache.insert(o.id, Cached { mesh: o.mesh.clone(), mods: o.mods.clone(), angle: o.smooth_angle, deps, lines, mask, bb: eval.bounds(), eval, geo: Arc::new(g), ver: self.ver });
            }
            let c = &self.cache[&o.id];
            let k = self.live.grown(o.id);
            if k < 1.0 {
                let up = o.mat().transpose().transform_vector3(Vec3::Z);
                self.ver += 1;
                objs.push(DrawObj { id: o.id, ver: self.ver, model: o.mat(), geo: Some(Arc::new(geo(&crate::live::part(&c.eval, up, k), o.smooth_angle, None, false))), mats: o.mats.clone(), selected: false, active: false, wire: true, bb: c.bb });
                continue;
            }
            if let (Some(k), false) = (&o.skin, lines) {
                if let Some(m) = crate::rig::moves(&self.scene, o, k) {
                    let b = match self.bent.get_mut(&o.id) { Some(b) if Arc::ptr_eq(&b.geo, &c.geo) && b.skin == *k => b, _ => { let b = Bent { geo: c.geo.clone(), skin: k.clone(), at: crate::rig::corners(&c.eval), ties: k.weigh(&c.eval), pose: vec![], out: c.geo.clone(), bb: c.bb, ver: 0 }; self.bent.insert(o.id, b); self.bent.get_mut(&o.id).unwrap() } };
                    if b.pose != m { let (g, bb) = crate::rig::bend(&b.geo, &b.at, &b.ties, &m); self.ver += 1; (b.out, b.bb, b.pose, b.ver) = (Arc::new(g), bb, m, self.ver); }
                    objs.push(DrawObj { id: o.id, ver: b.ver, model: o.mat(), geo: Some(b.out.clone()), mats: o.mats.clone(), selected: self.sel.contains(&o.id), active: self.sel.last() == Some(&o.id), wire: self.wire, bb: b.bb });
                    continue;
                }
            }
            objs.push(DrawObj { id: o.id, ver: c.ver, model: moved.get(&o.id).copied().unwrap_or_else(|| o.mat()), geo: Some(c.geo.clone()), mats: o.mats.clone(), selected: self.sel.contains(&o.id), active: self.sel.last() == Some(&o.id), wire: self.wire, bb: c.bb });
        }
        let ids: std::collections::HashSet<u64> = self.scene.objects.iter().chain(&self.live.parts).chain(self.ride.iter().flat_map(|r| &r.track)).map(|o| o.id).collect();
        self.cache.retain(|k, _| ids.contains(k));
        self.bent.retain(|k, _| ids.contains(k));
        let overlay = if self.mode == Mode::Edit { self.overlay() } else { Arc::default() };
        let mut l = vec![];
        for o in self.scene.objects.iter().filter(|o| o.visible) { if let Some(e) = &o.fx { e.at(if self.anim { (self.at / crate::anim::FPS) as f64 } else { self.fx_t }, o.pos, o.quat(), o.even(), &mut l); } }
        let mut lamps: Vec<LampDraw> = self.scene.objects.iter().filter(|o| o.visible).filter_map(|o| Some((o, o.lamp?))).map(|(o, l)| LampDraw { pos: o.pos, dir: o.quat() * -Vec3::Z, col: Vec3::from(l.color.map(|c| c.powf(2.2))) * l.power, range: l.range, cone: if l.kind == crate::light::Bulb::Spot { (l.angle.to_radians() * 0.5).cos() } else { -2.0 } }).collect();
        let t = self.cam.target;
        lamps.sort_by(|a, b| (a.pos.distance(t) - a.range).total_cmp(&(b.pos.distance(t) - b.range)));
        lamps.truncate(MAX_LAMPS);
        let fx = crate::vfx::quads(l, self.cam.eye(), self.cam.right(), self.cam.up(), self.cam.forward());
        Frame { cam: self.cam, objs, overlay, shading: self.shading, xray: self.xray, grid: self.grid, checker: self.checker, point_size: 8.0, outline: self.mode == Mode::Object, fx, sky: self.scene.sky, lamps }
    }
    fn overlay(&mut self) -> Arc<Overlay> {
        let Some(o) = self.active() else { return Arc::default() };
        let mesh = o.mesh.clone();
        let m = o.mat();
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.esel.v.hash(&mut h); self.esel.f.hash(&mut h); (self.smode as u8).hash(&mut h);
        self.esel.e.iter().fold(0u64, |a, e| a.wrapping_add((e[0] as u64 * 0x9E3779B9 + 1).wrapping_mul(e[1] as u64 * 0x85EBCA77 + 3))).hash(&mut h);
        m.to_cols_array().map(f32::to_bits).hash(&mut h);
        let key = h.finish();
        if let Some((a, k, r)) = &self.ov { if Arc::ptr_eq(a, &mesh) && *k == key { return r.clone(); } }
        let mut r = Overlay::default();
        let w: Vec<Vec3> = mesh.pos.iter().map(|p| m.transform_point3(*p)).collect();
        let hot = [1.0, 0.52, 0.18, 1.0];
        let cold = [0.02, 0.02, 0.03, 0.85];
        for (i, f) in mesh.faces.iter().enumerate() {
            if self.esel.f.get(i) == Some(&true) { for t in mesh.triangulate_face(f) { for c in t { Overlay::v(&mut r.tris, w[f.v[c] as usize], [1.0, 0.45, 0.12, 0.28]); } } }
            if self.smode == SelMode::Face { let c = m.transform_point3(mesh.center(f)); Overlay::v(&mut r.points, c, if self.esel.f[i] { hot } else { cold }); }
        }
        for e in mesh.edges() {
            let on = self.esel.e.contains(&e);
            for v in e { let c = if on || (self.smode == SelMode::Vert && self.esel.v[v as usize]) { hot } else { cold }; Overlay::v(&mut r.lines, w[v as usize], c); }
        }
        if self.smode == SelMode::Vert { for (i, p) in w.iter().enumerate() { Overlay::v(&mut r.points, *p, if self.esel.v[i] { hot } else { cold }); } }
        let r = Arc::new(r);
        self.ov = Some((mesh, key, r.clone()));
        r
    }
}
fn o_scale(m: Mat4) -> f32 { let s = m.to_scale_rotation_translation().0.abs(); ((s.x + s.y + s.z) / 3.0).max(1e-6) }

pub enum Pick { Vert(u32), Edge(Edge), Face(usize) }

impl SelMode {
    /// The most specific mode that still describes everything selected.
    fn min_for(self, s: &Sel) -> SelMode {
        if s.f.iter().any(|f| *f) && { let mut c = 0; s.v.iter().for_each(|v| c += *v as usize); c > 0 } { SelMode::Face } else if !s.e.is_empty() { SelMode::Edge } else { SelMode::Vert }
    }
}

#[cfg(test)]
mod t {
    use super::*;
    fn ed() -> Editor { let mut e = Editor::new(Scene::default()); e.run(Op::Add { prim: Prim::Cube, o: Prim::Cube.defaults(), at: Vec3::ZERO }); e }
    #[test]
    fn undo_redo_and_adjust() {
        let mut e = ed();
        e.set_mode(Mode::Edit);
        e.set_smode(SelMode::Face);
        e.esel = Sel::from_faces(&e.active().unwrap().mesh.clone(), [1]);
        assert!(e.run(Op::Extrude { dist: 1.0 }));
        assert!((e.active().unwrap().mesh.volume() - 12.0).abs() < 1e-3);
        e.adjust(Op::Extrude { dist: 2.0 });
        assert!((e.active().unwrap().mesh.volume() - 16.0).abs() < 1e-3);
        e.undo();
        assert!((e.active().unwrap().mesh.volume() - 8.0).abs() < 1e-3);
        e.redo();
        assert!((e.active().unwrap().mesh.volume() - 16.0).abs() < 1e-3);
    }
    #[test]
    fn typed_move_along_axis_and_cancel() {
        let mut e = ed();
        let size = Vec2::new(800., 600.);
        e.begin(Xf::Move, Some(Con::Axis(2)), Vec2::new(400., 300.), false);
        e.modal.as_mut().unwrap().num = "3.5".into();
        e.modal_update(Vec2::new(500., 100.), size, false, false);
        e.confirm();
        assert!((e.active().unwrap().pos - Vec3::Z * 3.5).length() < 1e-5);
        e.begin(Xf::Rotate, Some(Con::Axis(2)), Vec2::new(500., 300.), false);
        e.modal.as_mut().unwrap().num = "90".into();
        e.modal_update(Vec2::new(500., 100.), size, false, false);
        assert!((e.active().unwrap().rot.z.to_degrees() - 90.0).abs() < 1e-3);
        e.cancel();
        assert_eq!(e.active().unwrap().rot, Vec3::ZERO);
        // Dragging right on screen moves the object right on screen.
        let p0 = e.cam.project(e.active().unwrap().pos, size).unwrap();
        e.begin(Xf::Move, None, p0, true);
        e.modal_update(p0 + Vec2::new(60., 0.), size, false, false);
        let p1 = e.cam.project(e.active().unwrap().pos, size).unwrap();
        assert!((p1 - p0 - Vec2::new(60., 0.)).length() < 0.5, "{p0} {p1}");
    }
    #[test]
    fn picking_and_modes() {
        let mut e = ed();
        let size = Vec2::new(800., 600.);
        e.sel.clear();
        e.click_object(size * 0.5, size, false);
        assert_eq!(e.sel.len(), 1);
        e.set_mode(Mode::Edit);
        e.set_smode(SelMode::Face);
        e.click_edit(size * 0.5, size, false, false);
        assert_eq!(e.esel.faces().len(), 1);
        e.set_smode(SelMode::Vert);
        assert_eq!(e.esel.verts().len(), 4);
        e.box_select(Vec2::ZERO, size, size, false);
        assert_eq!(e.esel.verts().len(), 7, "the hidden corner stays unselected");
        e.set_mode(Mode::Object);
        e.duplicate();
        e.active_mut().unwrap().pos = Vec3::ONE;
        e.select_all(true);
        e.quick_bool(BoolOp::Union);
        assert!((e.active().unwrap().mesh.volume() - 15.0).abs() < 1e-2);
        e.undo();
        assert_eq!(e.scene.objects.len(), 2);
    }
}
