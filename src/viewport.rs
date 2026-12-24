//! The 3D view: input, gizmos, joystick and overlays.
use crate::{cmds::*, editor::*, ops, render::*, theme::*};
use egui::{self, *};
use egui_glow::glow::HasContext;
use egui_phosphor::regular as ph;
use glam::{Vec2 as V2, Vec3 as V3};
use std::sync::{Arc, Mutex};

fn g(p: Pos2, r: Rect) -> V2 { V2::new(p.x - r.left(), p.y - r.top()) }
fn e(p: V2, r: Rect) -> Pos2 { pos2(p.x + r.left(), p.y + r.top()) }

#[derive(Default)]
pub struct View {
    pub mouse: V2,
    pub size: V2,
    drag: Drag,
    stick: V2,
    lift: f32,
    vel: V3,
    a: V2,
    b: V2,
    measure: Option<(V3, V3)>,
    /// Fingers, not a mouse: bigger targets, and drags that start where you press.
    pub touch: bool,
    /// A sheet is up and needs the room.
    pub no_stick: bool,
}
#[derive(Default, Clone, Copy, PartialEq)]
enum Drag { #[default] None, Orbit, Pan, Look, Box, Line, Measure, Sculpt }

impl View {
    pub fn show(&mut self, ui: &mut Ui, ed: &mut Editor, rd: &Option<Arc<Mutex<Renderer>>>, panel_keys: bool) -> Option<C> {
        let r = ui.available_rect_before_wrap();
        let id = Id::new("view3d");
        let resp = ui.interact(r, id, Sense::click_and_drag());
        self.size = V2::new(r.width(), r.height()).max(V2::ONE);
        ed.cam.set_aspect(self.size.x / self.size.y);
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        let mut act = None;
        ui.painter().rect_filled(r, 0.0, BG);

        self.input(ui, ed, &resp, r, dt, panel_keys);
        if ed.cam.tick(dt) { ui.ctx().request_repaint(); }

        if let Some(rd) = rd {
            let f = ed.frame();
            let rd = rd.clone();
            ui.painter().add(egui::PaintCallback { rect: r, callback: Arc::new(egui_glow::CallbackFn::new(move |info, p| {
                let v = info.viewport_in_pixels();
                rd.lock().unwrap().paint(p.gl(), &f, [v.left_px, v.from_bottom_px, v.width_px, v.height_px], p.intermediate_fbo().or_else(|| unsafe { p.gl().get_parameter_framebuffer(egui_glow::glow::DRAW_FRAMEBUFFER_BINDING) }));
            })) });
        }
        self.overlays(ui, ed, &resp, r);
        act = act.or(self.hud(ui, ed, r, dt));
        act
    }

    fn input(&mut self, ui: &mut Ui, ed: &mut Editor, resp: &Response, r: Rect, dt: f32, keys: bool) {
        let pos = ui.input(|i| i.pointer.latest_pos());
        if let Some(p) = pos { self.mouse = g(p, r); }
        let (m, size) = (self.mouse, self.size);
        let md = ui.input(|i| i.modifiers);
        let press = ui.input(|i| i.pointer.press_origin()).map(|p| g(p, r)).unwrap_or(m);
        let delta = { let d = resp.drag_delta(); V2::new(d.x, d.y) };

        // Fingers and trackpads
        if resp.hovered() || resp.dragged() {
            if let Some(t) = ui.input(|i| i.multi_touch()) {
                self.drag = Drag::Pan;
                ed.cam.zoom(1.0 / t.zoom_delta.max(0.01));
                ed.cam.pan(V2::new(t.translation_delta.x, t.translation_delta.y), size.y);
                if ed.modal.is_some() { ed.cancel(); }
                return;
            }
            let (s, z) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            if z != 1.0 { ed.cam.zoom(1.0 / z); } else if s.y != 0.0 {
                if ed.modal.is_some() && ed.prop_edit { ed.prop_r = (ed.prop_r * (1.0 + s.y * 0.004)).clamp(0.01, 1000.0); } else { ed.cam.zoom((-s.y * 0.0035).exp()); }
            }
        }

        if ed.modal.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            let (typed, enter, esc) = ui.input(|i| (i.events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.clone()) } else { None }).collect::<String>(), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            let mut xyz = None;
            for ch in typed.chars() {
                match ch {
                    '0'..='9' | '.' => ed.modal.as_mut().unwrap().num.push(ch),
                    '-' => { let n = &mut ed.modal.as_mut().unwrap().num; if n.starts_with('-') { n.remove(0); } else { n.insert(0, '-'); } }
                    'x' | 'y' | 'z' => xyz = Some(Con::Axis(ch as usize - 'x' as usize)),
                    'X' | 'Y' | 'Z' => xyz = Some(Con::Plane(ch as usize - 'X' as usize)),
                    _ => {}
                }
            }
            if ui.input(|i| i.key_pressed(Key::Backspace)) { ed.modal.as_mut().unwrap().num.pop(); }
            if let Some(c) = xyz { ed.constrain(c); }
            let finger = self.touch && ed.modal.as_ref().is_some_and(|m| !m.drag);
            if finger {
                // The tool was picked from a button, so wait for the finger and measure from there.
                if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) { let q = ed.modal.as_mut().unwrap(); q.start = m; q.drag = true; } else if ui.input(|i| i.key_pressed(Key::Escape)) { ed.cancel(); }
                return;
            }
            ed.modal_update(m, size, md.command, md.shift);
            let drag = ed.modal.as_ref().is_some_and(|m| m.drag);
            let (down, clicked, sec) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_pressed(), i.pointer.secondary_pressed()));
            if esc || sec { ed.cancel(); } else if enter || (drag && !down) || (!drag && clicked) { ed.confirm(); self.drag = Drag::None; }
            ui.ctx().request_repaint();
            return;
        }

        // Keyboard and joystick flight
        let mut want = V3::new(self.stick.x, -self.stick.y, self.lift);
        let held = ui.input(|i| i.pointer.secondary_down()) && self.drag == Drag::Look;
        if keys { ui.input(|i| {
            let k = |k: Key| i.key_down(k) as i32 as f32;
            want.x += k(Key::ArrowRight) - k(Key::ArrowLeft);
            want.y += k(Key::ArrowUp) - k(Key::ArrowDown);
            want.z += k(Key::PageUp) - k(Key::PageDown);
            if held { want += V3::new(k(Key::D) - k(Key::A), k(Key::W) - k(Key::S), k(Key::E) - k(Key::Q)); }
        }); }
        if ed.ride.is_some() && ed.scene.car.is_none() { let r = ed.ride.take().unwrap(); r.end(&mut ed.cam); }
        if let Some(r) = &mut ed.ride {
            if keys { ui.input(|i| { let k = |k: Key| i.key_down(k) as i32 as f32; if !held { want += V3::new(k(Key::D) - k(Key::A), k(Key::W) - k(Key::S), -k(Key::Space)); } }); }
            r.tick(crate::drive::Input { go: want.y.clamp(-1.0, 1.0), steer: want.x.clamp(-1.0, 1.0), brake: if want.z < 0.0 { 1.0 } else { 0.0 } }, dt, &mut ed.cam);
            ui.ctx().request_repaint();
            want = V3::ZERO;
        }
        self.vel = self.vel.lerp(want.clamp_length_max(1.5), 1.0 - (-dt * 12.0).exp());
        if self.vel.length() > 0.004 { ed.cam.fly(self.vel, dt); ui.ctx().request_repaint(); } else { self.vel = V3::ZERO; }

        // Sculpt strokes start on touch-down, not after a drag threshold.
        if ed.mode == Mode::Sculpt {
            let down = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
            if down && self.drag == Drag::None && ui.input(|i| i.pointer.primary_pressed()) {
                if !md.alt && ed.pick_obj(m, size).map(|h| h.0) == ed.sel.last().copied() { self.drag = Drag::Sculpt; ed.sculpt(m, size, true, md.command, md.shift); }
            } else if down && self.drag == Drag::Sculpt { ed.sculpt(m, size, false, md.command, md.shift); ui.ctx().request_repaint(); }
            if !ui.input(|i| i.pointer.primary_down()) && self.drag == Drag::Sculpt { self.drag = Drag::None; ed.stroke = None; }
        }

        if resp.drag_started() {
            let b = |b| ui.input(|i| i.pointer.button_down(b));
            self.a = press;
            self.b = press;
            if self.drag == Drag::Sculpt {} else if b(PointerButton::Middle) { self.drag = if md.shift { Drag::Pan } else { Drag::Orbit } } else if b(PointerButton::Secondary) { self.drag = Drag::Look } else if md.alt { self.drag = if md.shift { Drag::Pan } else { Drag::Orbit } } else if let Some((k, c)) = self.gizmo(ed, press) { ed.begin(k, c, press, true); return; } else {
                self.drag = match ed.tool { Tool::Box => Drag::Box, Tool::Knife => Drag::Line, Tool::Measure => Drag::Measure, _ if md.shift => Drag::Pan, _ => Drag::Orbit };
            }
        }
        if resp.dragged() {
            match self.drag {
                Drag::Orbit => ed.cam.orbit(delta),
                Drag::Pan => ed.cam.pan(delta, size.y),
                Drag::Look => ed.cam.look(delta),
                Drag::Box | Drag::Line => self.b = m,
                Drag::Measure => { let f = |ed: &mut Editor, p: V2| ed.pick_obj(p, size).map(|h| h.1).or_else(|| { let (o, d) = ed.cam.ray(p, size); let t = -o.z / d.z; (t > 0.0).then_some(o + d * t) }); if let (Some(a), Some(b)) = (f(ed, self.a), f(ed, m)) { self.measure = Some((a, b)); } }
                _ => {}
            }
        }
        if resp.drag_stopped() {
            match self.drag {
                Drag::Box => { ed.box_select(self.a, self.b, size, md.shift); }
                Drag::Line if self.a.distance(self.b) > 6.0 => {
                    let ((o1, d1), (o2, d2)) = (ed.cam.ray(self.a, size), ed.cam.ray(self.b, size));
                    let n = if ed.cam.ortho { (o2 - o1).cross(d1) } else { d1.cross(d2) };
                    if ed.run(Op::Slice { p: o1, n, clear: false, fill: true, flip: false }) { ed.tool = Tool::Move; }
                }
                _ => {}
            }
            self.drag = Drag::None;
        }
        if !ui.input(|i| i.pointer.any_down()) && self.drag != Drag::None { self.drag = Drag::None; }

        if resp.clicked() {
            match (ed.tool, ed.mode) {
                (_, Mode::Sculpt) => {}
                (Tool::LoopCut, Mode::Edit) => if let Some(edge) = ed.near_edge(m, size) { if ed.run(Op::LoopCut { edge, cuts: 1, slide: 0.0 }) { ed.smode = ops::SelMode::Edge; ed.tool = Tool::Move; } } else { ed.err("Click an edge to cut across it"); },
                (Tool::Cursor, _) => { let h = ed.pick_obj(m, size).map(|h| h.1); if let Some(p) = h.or_else(|| { let (o, d) = ed.cam.ray(m, size); let t = -o.z / d.z; (t > 0.0).then_some(o + d * t) }) { ed.cursor = p; } }
                (_, Mode::Edit) => ed.click_edit(m, size, md.shift, md.alt),
                _ => ed.click_object(m, size, md.shift || md.command),
            }
        }
        if resp.double_clicked() && ed.mode == Mode::Edit && ed.tool != Tool::Cursor { ed.click_edit(m, size, md.shift, true); }
        if resp.double_clicked() && ed.mode == Mode::Object && ed.sel.len() == 1 && ed.tool != Tool::Cursor { ed.set_mode(Mode::Edit); }
    }

    /// Gizmo handle under a point.
    fn gizmo(&self, ed: &Editor, m: V2) -> Option<(Xf, Option<Con>)> {
        if ed.mode == Mode::Sculpt { return None; }
        let c = ed.pivot_point()?;
        let k = match ed.tool { Tool::Move => Xf::Move, Tool::Rotate => Xf::Rotate, Tool::Scale => Xf::Scale, _ => return None };
        let s = self.size;
        let o = ed.cam.project(c, s)?;
        let l = ed.cam.px(c, s.y) * 88.0;
        let b = ed.basis();
        let seg = |a: V2, b: V2| { let t = ((m - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0); m.distance(a.lerp(b, t)) };
        let mut best: Option<(f32, Option<Con>)> = None;
        let mut put = |d: f32, lim: f32, c: Option<Con>| if d < lim * if self.touch { 1.8 } else { 1.0 } && best.map_or(true, |x| d < x.0) { best = Some((d, c)); };
        if k == Xf::Rotate {
            for i in 0..3 { for w in ring(ed, c, b, i, l, s).windows(2) { if let (Some(a), Some(z)) = (w[0], w[1]) { put(seg(a, z), 11.0, Some(Con::Axis(i))); } } }
            return best.map(|b| (k, b.1));
        }
        put(m.distance(o), 13.0, None);
        for i in 0..3 {
            if let Some(t) = ed.cam.project(c + b.col(i) * l * 1.08, s) { let st = o.lerp(t, 0.2); put(seg(st, t), 13.0, Some(Con::Axis(i))); }
            if k == Xf::Move { if let Some(q) = ed.cam.project(c + (b.col((i + 1) % 3) + b.col((i + 2) % 3)) * l * 0.38, s) { put(m.distance(q) * 0.9, 11.0, Some(Con::Plane(i))); } }
        }
        best.map(|b| (k, b.1))
    }

    fn overlays(&mut self, ui: &mut Ui, ed: &mut Editor, resp: &Response, r: Rect) {
        let p = ui.painter().with_clip_rect(r);
        let s = self.size;
        // Effects have nothing solid to grab, so mark where they start.
        if ed.vfx { for o in ed.scene.objects.iter().filter(|o| o.visible && o.fx.is_some()) { if let Some(c) = ed.cam.project(o.pos, s) { p.circle_stroke(e(c, r), 9.0, Stroke::new(1.0, if ed.sel.contains(&o.id) { Color32::WHITE } else { DIM })); } } }
        // Lights have nothing solid to grab either.
        for (o, l) in ed.scene.objects.iter().filter(|o| o.visible).filter_map(|o| Some((o, o.lamp?))) {
            let on = ed.sel.contains(&o.id);
            let col = if on { HOT } else { Color32::WHITE };
            if let Some(c) = ed.cam.project(o.pos, s) { let c = e(c, r); p.circle(c, 13.0, Color32::from_black_alpha(190), Stroke::new(1.5, col)); glyph(&p, c, if l.kind == crate::light::Bulb::Spot { ph::FLASHLIGHT } else { ph::LIGHTBULB }, 16.0, col); }
            if on && l.kind == crate::light::Bulb::Spot {
                let (d, w) = (l.range.min(6.0), (l.angle.to_radians() * 0.5).tan());
                let at = |v: V3| ed.cam.project(o.pos + o.quat() * v, s).map(|q| e(q, r));
                let ring: Vec<Option<Pos2>> = (0..=32).map(|i| { let a = i as f32 / 32.0 * std::f32::consts::TAU; at(V3::new(a.cos() * w * d, a.sin() * w * d, -d)) }).collect();
                for q in ring.windows(2) { if let (Some(a), Some(b)) = (q[0], q[1]) { p.line_segment([a, b], Stroke::new(1.2, HOT)); } }
                if let Some(c) = at(V3::ZERO) { for i in [0, 8, 16, 24] { if let Some(q) = ring[i] { p.line_segment([c, q], Stroke::new(1.2, HOT)); } } }
            }
        }
        // Bones, while something is being animated and they or their model are picked.
        if ed.anim && !ed.play { for o in ed.scene.objects.iter().filter(|o| o.visible) { if let Some(b) = o.bone { let on = ed.sel.contains(&o.id); if !on && !ed.scene.objects.iter().any(|m| ed.sel.contains(&m.id) && m.skin.as_ref().is_some_and(|k| k.bones.iter().any(|x| x.id == o.id))) && !ed.sel.iter().any(|i| ed.scene.get(*i).is_some_and(|x| x.bone.is_some())) { continue; } if let (Some(a), Some(z)) = (ed.cam.project(o.pos, s), ed.cam.project(o.pos + o.quat() * b, s)) { let c = if on { HOT } else { Color32::WHITE }; p.line_segment([e(a, r), e(z, r)], Stroke::new(2.0, c)); p.circle(e(a, r), 5.0, Color32::BLACK, Stroke::new(1.5, c)); } } } }
        // Where a part turns, and what it follows.
        if ed.anim { for o in ed.scene.objects.iter().filter(|o| ed.sel.contains(&o.id)) { if let (Some(a), Some(b)) = (o.attach.and_then(|i| ed.scene.get(i)).and_then(|x| ed.cam.project(crate::anim::joint_at(x), s)), ed.cam.project(crate::anim::joint_at(o), s)) { p.add(Shape::dashed_line(&[e(a, r), e(b, r)], Stroke::new(1.5, HOT), 6.0, 4.0)); } } }
        // 3D cursor
        if let Some(c) = ed.cam.project(ed.cursor, s) { if ed.cursor != V3::ZERO || ed.tool == Tool::Cursor { let c = e(c, r); p.circle_stroke(c, 8.0, Stroke::new(1.5, Color32::WHITE)); for d in [vec2(1., 0.), vec2(-1., 0.), vec2(0., 1.), vec2(0., -1.)] { p.line_segment([c + d * 5.0, c + d * 13.0], Stroke::new(1.0, DIM)); } } }
        let modal = ed.modal.as_ref().and_then(|m| if let ModalKind::Xform { con, pivot, k, .. } = &m.kind { Some((*con, *pivot, *k)) } else { None });
        if let Some((con, piv, k)) = modal {
            let b = ed.basis();
            for i in 0..3 {
                if match con { Some(Con::Axis(a)) => a == i, Some(Con::Plane(a)) => a != i, None => false } {
                    let l = ed.cam.dist * 30.0;
                    let pts: Vec<Pos2> = (-60..=60).filter_map(|t| ed.cam.project(piv + b.col(i) * l * (t as f32 / 60.0).powi(3), s)).map(|q| e(q, r)).collect();
                    p.add(Shape::line(pts, Stroke::new(1.2, fade(AXIS[i], 0.8))));
                }
            }
            if k != Xf::Move { if let Some(c) = ed.cam.project(piv, s) { p.add(Shape::dashed_line(&[e(c, r), e(self.mouse, r)], Stroke::new(1.0, DIM), 5.0, 4.0)); } }
            if ed.prop_edit && ed.mode == Mode::Edit { if let Some(c) = ed.cam.project(piv, s) { p.circle_stroke(e(c, r), ed.prop_r / ed.cam.px(piv, s.y), Stroke::new(1.0, fade(Color32::WHITE, 0.5))); } }
        } else if ed.modal.is_none() && ed.mode != Mode::Sculpt { self.draw_gizmo(&p, ed, r, resp.hovered()); }

        if self.drag == Drag::Box { let b = Rect::from_two_pos(e(self.a, r), e(self.b, r)); p.rect(b, 2.0, Color32::from_white_alpha(10), Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside); }
        if self.drag == Drag::Line { p.line_segment([e(self.a, r), e(self.b, r)], Stroke::new(1.5, HOT)); for q in [self.a, self.b] { p.circle_filled(e(q, r), 3.5, Color32::WHITE); } }
        if ed.tool == Tool::Measure { if let Some((a, b)) = self.measure { if let (Some(x), Some(y)) = (ed.cam.project(a, s), ed.cam.project(b, s)) {
            let (x, y) = (e(x, r), e(y, r));
            p.line_segment([x, y], Stroke::new(1.5, Color32::WHITE));
            p.circle_filled(x, 3.5, Color32::WHITE); p.circle_filled(y, 3.5, Color32::WHITE);
            let g = p.layout_no_wrap(format!("{:.3}", a.distance(b)), bold(13.0), Color32::BLACK);
            let c = x.lerp(y, 0.5) - vec2(0.0, 18.0);
            p.rect_filled(Rect::from_center_size(c, g.size() + vec2(14.0, 6.0)), 0.0, Color32::WHITE);
            p.galley(c - g.size() * 0.5, g, Color32::BLACK);
        } } }
        if ed.tool == Tool::LoopCut && ed.mode == Mode::Edit && resp.hovered() {
            if let (Some(k), Some(o)) = (ed.near_edge(self.mouse, s), ed.active()) {
                let (ring, _) = ops::edge_ring(&o.mesh, k);
                let m = o.mat();
                let mid: std::collections::HashMap<_, _> = ring.iter().map(|(a, b)| (crate::mesh::ek(*a, *b), m.transform_point3((o.mesh.pos[*a as usize] + o.mesh.pos[*b as usize]) * 0.5))).collect();
                for f in &o.mesh.faces { let q: Vec<Pos2> = f.edges().filter_map(|(a, b)| mid.get(&crate::mesh::ek(a, b))).filter_map(|q| ed.cam.project(*q, s)).map(|q| e(q, r)).collect(); if q.len() == 2 { p.line_segment([q[0], q[1]], Stroke::new(2.0, HOT)); } }
            }
        }
        if ed.mode == Mode::Sculpt && (resp.hovered() || self.drag == Drag::Sculpt) && self.drag != Drag::Orbit {
            if let Some((_, h, n)) = ed.pick_obj(self.mouse, s) {
                let (a, b) = n.any_orthonormal_pair();
                let pts: Vec<Pos2> = (0..=48).filter_map(|i| { let t = i as f32 / 48.0 * std::f32::consts::TAU; ed.cam.project(h + (a * t.cos() + b * t.sin()) * ed.brush_r, s) }).map(|q| e(q, r)).collect();
                p.add(Shape::line(pts, Stroke::new(1.5, Color32::WHITE)));
                if let (Some(x), Some(y)) = (ed.cam.project(h, s), ed.cam.project(h + n * ed.brush_r * ed.brush_s, s)) { p.line_segment([e(x, r), e(y, r)], Stroke::new(1.5, Color32::WHITE)); }
                ui.ctx().set_cursor_icon(CursorIcon::None);
            }
        }
    }
    fn draw_gizmo(&self, p: &Painter, ed: &Editor, r: Rect, hover: bool) {
        let Some(c) = ed.pivot_point() else { return };
        let s = self.size;
        let Some(o) = ed.cam.project(c, s) else { return };
        let hot = if hover && self.drag == Drag::None { self.gizmo(ed, self.mouse) } else { None };
        let is = |c: Option<Con>| hot.is_some_and(|h| h.1 == c);
        let l = ed.cam.px(c, s.y) * 88.0;
        let b = ed.basis();
        let o2 = e(o, r);
        match ed.tool {
            Tool::Move | Tool::Scale => {
                let mut ax: Vec<usize> = (0..3).collect();
                ax.sort_by(|x, y| b.col(*y).dot(ed.cam.forward()).total_cmp(&b.col(*x).dot(ed.cam.forward())));
                for i in ax {
                    let h = is(Some(Con::Axis(i)));
                    let col = if h { Color32::WHITE } else { AXIS[i] };
                    let Some(t) = ed.cam.project(c + b.col(i) * l, s) else { continue };
                    let d = t - o;
                    let k = (d.length() / 88.0).clamp(0.0, 1.0);
                    if k < 0.12 { continue; }
                    let (a, z) = (e(o + d * 0.2, r), e(t, r));
                    p.line_segment([a, z], Stroke::new(if h { 4.0 } else { 3.0 }, col));
                    let u = (z - a).normalized();
                    if ed.tool == Tool::Move { let n = u.rot90(); p.add(Shape::convex_polygon(vec![z + u * 15.0, z + n * 6.5, z - n * 6.5], col, Stroke::NONE)); } else { p.rect_filled(Rect::from_center_size(z, vec2(12.0, 12.0)), 3.0, col); }
                    if ed.tool == Tool::Move {
                        let (x, y) = (b.col((i + 1) % 3), b.col((i + 2) % 3));
                        if b.col(i).dot(ed.cam.forward()).abs() > 0.2 {
                            let q: Vec<Pos2> = [(0.28, 0.28), (0.48, 0.28), (0.48, 0.48), (0.28, 0.48)].iter().filter_map(|(m, n)| ed.cam.project(c + (x * *m + y * *n) * l, s)).map(|q| e(q, r)).collect();
                            let h = is(Some(Con::Plane(i)));
                            if q.len() == 4 { p.add(Shape::convex_polygon(q, fade(AXIS[i], if h { 0.9 } else { 0.35 }), Stroke::new(1.0, AXIS[i]))); }
                        }
                    }
                }
                p.circle(o2, if is(None) { 8.0 } else { 6.0 }, if is(None) { Color32::WHITE } else { fade(Color32::WHITE, 0.85) }, Stroke::new(1.0, Color32::BLACK));
            }
            Tool::Rotate => for i in 0..3 {
                let h = is(Some(Con::Axis(i)));
                for w in ring(ed, c, b, i, l, s).windows(2) { if let (Some(x), Some(y)) = (w[0], w[1]) { p.line_segment([e(x, r), e(y, r)], Stroke::new(if h { 4.0 } else { 2.6 }, if h { Color32::WHITE } else { AXIS[i] })); } }
            },
            _ => { p.circle(o2, 3.5, HOT, Stroke::new(1.0, Color32::BLACK)); }
        }
    }

    /// Joystick, axis ball and tool rail.
    fn hud(&mut self, ui: &mut Ui, ed: &mut Editor, r: Rect, dt: f32) -> Option<C> {
        let mut act = None;
        let ctx = ui.ctx().clone();
        let area = |n: &str, p: Pos2, a: Align2| Area::new(Id::new(n)).order(Order::Middle).pivot(a).fixed_pos(p).constrain_to(r);
        // Joystick
        if !self.no_stick { area("stick", r.left_bottom() + vec2(18.0, -18.0), Align2::LEFT_BOTTOM).show(&ctx, |ui| ui.horizontal(|ui| {
            let rad: f32 = if r.height() < 260.0 { 40.0 } else { 56.0 };
            let (q, s) = ui.allocate_exact_size(vec2(rad * 2.0 + 4.0, rad * 2.0 + 4.0), Sense::click_and_drag());
            let c = q.center();
            let held = s.is_pointer_button_down_on() || s.dragged();
            if held { if let Some(p) = s.interact_pointer_pos() { let d = (p - c) / (rad - 14.0); let d = if d.length() > 1.0 { d.normalized() } else { d }; self.stick = V2::new(d.x, d.y); } } else { self.stick *= (-dt * 18.0).exp(); if self.stick.length() < 0.01 { self.stick = V2::ZERO; } }
            if self.stick != V2::ZERO { ctx.request_repaint(); }
            let p = ui.painter();
            p.circle(c, rad, Color32::from_black_alpha(200), Stroke::new(1.5, Color32::from_gray(70)));
            p.circle_filled(c + vec2(self.stick.x, self.stick.y) * (rad * 0.57), rad * 0.43, Color32::from_gray(if held { 235 } else { 150 }));
            s.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Move joystick"));
            if !held { s.on_hover_text("Drag to move around\nArrow keys work too"); }
            ui.vertical(|ui| {
                ui.add_space(rad - 36.0);
                self.lift = 0.0;
                for (g, d, t) in [(ph::ARROW_UP, 1.0, "Go up (Page Up)"), (ph::ARROW_DOWN, -1.0, "Go down (Page Down)")] {
                    let (q, s) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click_and_drag());
                    let on = s.is_pointer_button_down_on();
                    if on { self.lift = d; ctx.request_repaint(); }
                    ui.painter().circle(q.center(), 16.0, if on { Color32::from_gray(235) } else { Color32::from_black_alpha(200) }, Stroke::new(1.5, Color32::from_gray(70)));
                    ui.painter().text(q.center(), Align2::CENTER_CENTER, g, font(16.0), if on { Color32::BLACK } else { Color32::from_gray(200) });
                    s.on_hover_text(t);
                }
            });
        })); }
        // Driving
        if ed.ride.is_some() || ed.scene.car.is_some() && ed.mode == Mode::Object && !self.no_stick {
            let at = if ed.ride.is_some() { (r.center_top() + vec2(0.0, 14.0), Align2::CENTER_TOP) } else { (r.left_bottom() + vec2(if r.height() < 260.0 { 156.0 } else { 188.0 }, -22.0), Align2::LEFT_BOTTOM) };
            area("drive", at.0, at.1).show(&ctx, |ui| egui::Frame::new().fill(Color32::from_black_alpha(215)).stroke(Stroke::new(1.0, Color32::from_gray(60))).corner_radius(10.0).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| ui.horizontal(|ui| {
                if let Some(x) = &mut ed.ride {
                    ui.add_sized(vec2(78.0, 26.0), Label::new(RichText::new(format!("{:.0} km/h", x.sim.kmh().abs())).font(bold(16.0)).color(Color32::WHITE)));
                    for i in 0..x.sim.want.len() {
                        let Some(o) = ed.scene.car.as_ref().and_then(|c| c.opens.get(i)).and_then(|o| ed.scene.get(o.id)) else { continue };
                        if ui.selectable_label(x.sim.want[i], &o.name).clicked() { x.sim.want[i] ^= true; }
                    }
                    if ui.button("Flip").on_hover_text("Puts it back on its wheels").clicked() { x.sim.right(); }
                    if ui.button("Stop").clicked() { if let Some(x) = ed.ride.take() { x.end(&mut ed.cam); } }
                } else if ui.button(RichText::new("Drive").font(bold(15.0))).on_hover_text("Test the car. Joystick or WASD to drive, down arrow or Space to brake").clicked() {
                    ed.leave_anim(); ed.sel.clear();
                    ed.ride = crate::drive::Ride::new(&ed.scene, ed.cam);
                    if ed.ride.is_none() { ed.err("A wheel or the body of this car is gone"); }
                }
            })));
        }
        // Axis ball
        area("axes", r.right_top() + vec2(-14.0, if r.width() < 700.0 { 12.0 } else { 60.0 }), Align2::RIGHT_TOP).show(&ctx, |ui| {
            let (q, s) = ui.allocate_exact_size(vec2(92.0, 92.0), Sense::click_and_drag());
            if s.dragged() { let d = s.drag_delta() * 1.3; ed.cam.orbit(V2::new(d.x, d.y)); }
            let c = q.center();
            let p = ui.painter();
            if s.hovered() || s.dragged() { p.circle_filled(c, 46.0, Color32::from_white_alpha(12)); }
            let (rt, up, fw) = (ed.cam.right(), ed.cam.up(), ed.cam.forward());
            let mut l: Vec<(f32, Pos2, usize, bool)> = (0..6).map(|i| { let v = V3::AXES[i % 3] * if i < 3 { 1.0 } else { -1.0 }; (v.dot(fw), c + vec2(v.dot(rt), -v.dot(up)) * 34.0, i % 3, i < 3) }).collect();
            l.sort_by(|a, b| b.0.total_cmp(&a.0));
            let near = s.hover_pos().and_then(|h| l.iter().rev().filter(|x| x.1.distance(h) < 11.0).last().or(l.iter().rev().find(|x| x.1.distance(h) < 11.0)).map(|x| (x.2, x.3)));
            for (_, q, i, pos) in &l {
                let hot = near == Some((*i, *pos));
                if *pos { p.line_segment([c, *q], Stroke::new(2.0, AXIS[*i])); p.circle_filled(*q, 9.5, if hot { Color32::WHITE } else { AXIS[*i] }); p.text(*q, Align2::CENTER_CENTER, ["X", "Y", "Z"][*i], bold(11.0), Color32::BLACK); } else { p.circle(*q, 7.0, if hot { Color32::WHITE } else { mix(Color32::BLACK, AXIS[*i], 0.35) }, Stroke::new(1.2, AXIS[*i])); }
            }
            if s.clicked() { act = near.map(|(i, pos)| match (i, pos) { (0, true) => C::Right, (0, false) => C::Left, (1, true) => C::Back, (1, false) => C::Front, (2, true) => C::Top, _ => C::Bottom }); }
        });
        act
    }

    /// Docked tool strip. The bar at its edge slides to the tool in use.
    pub fn rail(&mut self, ui: &mut Ui, ed: &mut Editor, phone: bool, tall: bool) -> Option<C> {
        use crate::sculpt::Brush::{self, *};
        #[derive(Clone, Copy)]
        enum A { B(Brush), T(Tool), C(C), Gap }
        let l: Vec<(A, &str, &str)> = if ed.mode == Mode::Sculpt {
            Brush::ALL.iter().map(|b| { let (g, t) = match b { Draw => (ph::PAINT_BRUSH, "Draw: raise the surface"), Clay => (ph::STACK, "Clay: build up flat layers"), Inflate => (ph::ARROWS_OUT, "Inflate: push outward"), Crease => (ph::CARET_DOUBLE_DOWN, "Crease: cut a sharp line"), Smooth => (ph::WAVES, "Smooth (hold Shift)"), Flatten => (ph::EQUALS, "Flatten"), Pinch => (ph::ARROWS_IN, "Pinch: pull together"), Grab => (ph::HAND_GRABBING, "Grab: move an area"), Mask => (ph::MASK_HAPPY, "Mask: protect an area") }; (A::B(*b), g, t) }).collect()
        } else {
            let mut l = vec![(A::T(Tool::Select), ph::CURSOR, "Select. Drag empty space to look around"), (A::T(Tool::Box), ph::SELECTION, "Box select (B)"), (A::Gap, "", ""), (A::T(Tool::Move), ph::ARROWS_OUT_CARDINAL, "Move (G)"), (A::T(Tool::Rotate), ph::ARROW_CLOCKWISE, "Rotate (R)"), (A::T(Tool::Scale), ph::RESIZE, "Scale (S)"), (A::Gap, "", ""), (A::T(Tool::Cursor), ph::CROSSHAIR, "Place the 3D cursor, where new shapes appear"), (A::T(Tool::Measure), ph::RULER, "Measure")];
            if phone && ed.mode == Mode::Object { l.extend([(A::Gap, "", ""), (A::C(C::Dup), ph::COPY, "Duplicate"), (A::C(C::Delete), ph::TRASH, "Delete")]); }
            if ed.mode == Mode::Edit { l.extend([(A::Gap, "", ""), (A::T(Tool::LoopCut), ph::SPLIT_HORIZONTAL, "Loop cut (Ctrl R)"), (A::T(Tool::Knife), ph::KNIFE, "Knife: drag a line to cut (K)"), (A::C(C::Extrude), ph::ARROW_LINE_UP, "Extrude (E)"), (A::C(C::Inset), ph::FRAME_CORNERS, "Inset faces (I)"), (A::C(C::Bevel), ph::CORNERS_IN, "Bevel (Ctrl B)"), (A::C(C::Subdivide), ph::GRID_FOUR, "Subdivide")]); }
            l
        };
        let flat = phone && !tall;
        let mut act = None;
        let body = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            let size = if flat { vec2(56.0, 50.0) } else { vec2(60.0, 50.0) };
            if phone && ed.mode == Mode::Edit { for (m, g, t) in [(ops::SelMode::Vert, ph::DOT_OUTLINE, "Points"), (ops::SelMode::Edge, ph::LINE_SEGMENT, "Edges"), (ops::SelMode::Face, ph::CUBE_FOCUS, "Faces")] { if tool(ui, g, t, ed.smode == m, size, t).clicked() { ed.set_smode(m); } } ui.separator(); }
            for (a, g, t) in l {
                if let A::Gap = a { ui.separator(); continue; }
                let on = match a { A::B(b) => ed.brush == b, A::T(t) => ed.tool == t, _ => false };
                // The short name is the first word or two of the tip.
                let name = match a { A::T(Tool::Cursor) => "Cursor", A::T(Tool::Box) => "Box", A::T(Tool::LoopCut) => "Loop cut", _ => t.split([':', '(', '.']).next().unwrap().trim().trim_end_matches(" faces") };
                if tool(ui, g, name, on, size, t).clicked() { match a { A::B(b) => ed.brush = b, A::T(t) => ed.tool = t, A::C(c) => act = Some(c), A::Gap => {} } }
            }
        };
        let hide = scroll_area::ScrollBarVisibility::AlwaysHidden;
        if flat { ScrollArea::horizontal().scroll_bar_visibility(hide).show(ui, |ui| ui.horizontal_centered(|ui| body(ui))); } else { ScrollArea::vertical().scroll_bar_visibility(hide).show(ui, |ui| body(ui)); }
        act
    }
}
/// The camera-facing half of a rotation ring.
fn ring(ed: &Editor, c: V3, b: glam::Mat3, i: usize, l: f32, s: V2) -> Vec<Option<V2>> {
    let (x, y) = (b.col((i + 1) % 3), b.col((i + 2) % 3));
    let to = (ed.cam.eye() - c).normalize_or_zero();
    (0..=72).map(|k| { let a = k as f32 / 72.0 * std::f32::consts::TAU; let d = x * a.cos() + y * a.sin(); (d.dot(to) > -0.08).then(|| ed.cam.project(c + d * l, s)).flatten() }).collect()
}
