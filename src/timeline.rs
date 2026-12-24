//! The animator's timeline: a row of keyframes for every animated object.
use crate::{anim::{Key, *}, editor::*, theme::*};
use egui::*;
use egui_phosphor::regular as ph;

/// An original row of keys and which of them are being moved.
type Held = (u64, Vec<Key>, Vec<u32>);
#[derive(Default)]
pub struct Timeline {
    /// Picked keys: object and frame.
    pub sel: Vec<(u64, u32)>,
    clip: Vec<(u64, Key)>,
    zoom: f32,
    off: f32,
    held: Option<(Snap, Vec<Held>, f32, i32)>,
    boxed: Option<(Pos2, Pos2)>,
    scrub: bool,
}
impl Timeline {
    pub fn delete(&mut self, ed: &mut Editor) {
        if self.sel.is_empty() { return ed.err("Tap a keyframe first"); }
        ed.push("Delete Keyframes");
        for o in &mut ed.scene.objects { let id = o.id; o.keys.retain(|k| !self.sel.contains(&(id, k.f))); }
        self.sel.clear();
        ed.pose();
    }
    fn copy(&mut self, ed: &mut Editor) {
        if self.sel.is_empty() { return ed.err("Tap a keyframe first"); }
        self.clip = self.sel.iter().filter_map(|(id, f)| Some((*id, *ed.scene.get(*id)?.keys.iter().find(|k| k.f == *f)?))).collect();
        let n = self.clip.len();
        ed.say(if n == 1 { "Copied 1 keyframe".into() } else { format!("Copied {n} keyframes") });
    }
    /// Place the copied keys at the playhead. Keys from one object go on whichever object is selected.
    fn paste(&mut self, ed: &mut Editor) {
        let Some(first) = self.clip.iter().map(|k| k.1.f).min() else { return ed.err("Copy some keyframes first") };
        let one = self.clip.iter().all(|k| k.0 == self.clip[0].0).then(|| ed.sel.last().copied()).flatten();
        ed.push("Paste Keyframes");
        let at = ed.now_f();
        self.sel.clear();
        for (id, k) in &self.clip {
            let id = one.unwrap_or(*id);
            let f = k.f - first + at;
            if f > ed.scene.clip.length { continue; }
            if let Some(o) = ed.scene.get_mut(id) { put_key(&mut o.keys, Key { f, ..*k }); self.sel.push((id, f)); }
        }
        ed.pose();
    }
    /// Go to the nearest key before or after the playhead.
    fn hop(&mut self, ed: &mut Editor, on: bool) {
        let at = ed.now_f();
        let l = ed.scene.objects.iter().filter(|o| ed.sel.is_empty() || ed.sel.contains(&o.id)).flat_map(|o| &o.keys).map(|k| k.f);
        let f = if on { l.filter(|f| *f > at).min().unwrap_or(ed.scene.clip.length) } else { l.filter(|f| *f < at).max().unwrap_or(0) };
        ed.play = false;
        ed.seek(f as f32);
    }

    pub fn show(&mut self, ctx: &Context, ed: &mut Editor, phone: bool) {
        for o in &mut ed.scene.objects { if o.rest.is_none() { o.rest = Some(Pose::of(o)); } }
        if ed.modal.is_some() { self.sel.clear(); }
        self.sel.retain(|(id, f)| ed.scene.get(*id).is_some_and(|o| o.keys.iter().any(|k| k.f == *f)));
        if ed.play { ctx.request_repaint(); }
        let h = if phone { 142.0 } else { 196.0 };
        TopBottomPanel::bottom("timeline").exact_height(h).frame(Frame::new().fill(BG).inner_margin(Margin { left: 8, right: 8, top: 2, bottom: 4 })).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ScrollArea::horizontal().id_salt("timeline tools").scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| ui.horizontal(|ui| self.tools(ui, ed, if phone { 36.0 } else { 32.0 })));
            self.rows(ui, ed, phone);
        });
    }
    fn tools(&mut self, ui: &mut Ui, ed: &mut Editor, z: f32) {
        ui.spacing_mut().item_spacing.x = 1.0;
        if icon(ui, ph::SKIP_BACK, false, z, "To the start").clicked() { ed.seek(0.0); }
        if icon(ui, ph::CARET_LEFT, false, z, "Previous keyframe").clicked() { self.hop(ed, false); }
        if icon(ui, if ed.play { ph::PAUSE } else { ph::PLAY }, ed.play, z, if ed.play { "Pause" } else { "Play" }).clicked() { ed.toggle_play(); }
        if icon(ui, ph::CARET_RIGHT, false, z, "Next keyframe").clicked() { self.hop(ed, true); }
        if icon(ui, ph::REPEAT, ed.scene.clip.looped, z, "Loop").clicked() { ed.scene.clip.looped ^= true; ed.dirty = true; }
        ui.add_space(8.0);
        if icon(ui, ph::DIAMOND, false, z, "Add keyframe").clicked() { if ed.sel.is_empty() { ed.err("Select an object to key"); } else { ed.push("Add Keyframe"); let l = ed.sel.clone(); ed.key_at(&l); } }
        if icon(ui, ph::TRASH, false, z, "Delete keyframes").clicked() { self.delete(ed); }
        if icon(ui, ph::COPY, false, z, "Copy keyframes").clicked() { self.copy(ed); }
        if icon(ui, ph::CLIPBOARD_TEXT, false, z, "Paste keyframes").clicked() { self.paste(ed); }
        ui.add_space(8.0);
        // Easing of the picked keys, or of whichever key the selection is coming from.
        let at = ed.now_f();
        let l: Vec<(u64, u32)> = if !self.sel.is_empty() { self.sel.clone() } else { ed.sel.iter().filter_map(|i| Some((*i, ed.scene.get(*i)?.keys.iter().rev().find(|k| k.f <= at)?.f))).collect() };
        let cur = l.first().and_then(|(i, f)| ed.scene.get(*i)?.keys.iter().find(|k| k.f == *f)).map(|k| (k.ease, k.dir));
        ui.add_enabled_ui(cur.is_some(), |ui| {
            let (mut e, mut d) = cur.unwrap_or_default();
            ComboBox::from_id_salt("ease").width(84.0).selected_text(format!("{e:?}")).show_ui(ui, |ui| for x in Ease::ALL { ui.selectable_value(&mut e, x, format!("{x:?}")); });
            ui.add_space(3.0);
            let n = |d: Dir| match d { Dir::In => "In", Dir::Out => "Out", Dir::InOut => "In and out" };
            ComboBox::from_id_salt("ease way").width(92.0).selected_text(n(d)).show_ui(ui, |ui| for x in [Dir::In, Dir::Out, Dir::InOut] { ui.selectable_value(&mut d, x, n(x)); });
            if cur.is_some_and(|c| c != (e, d)) {
                ed.push("Easing");
                for (i, f) in &l { if let Some(k) = ed.scene.get_mut(*i).and_then(|o| o.keys.iter_mut().find(|k| k.f == *f)) { (k.ease, k.dir) = (e, d); } }
                ed.pose();
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new(format!("{:.2}", ed.at / FPS)).font(mono(12.5)).color(Color32::WHITE));
        ui.label(RichText::new(" / ").color(DIM));
        let mut s = ed.scene.clip.length as f32 / FPS;
        // Never shorter than its last key.
        let last = ed.scene.objects.iter().flat_map(|o| &o.keys).map(|k| k.f).max().unwrap_or(0).max(6) as f32 / FPS;
        if ui.add(DragValue::new(&mut s).speed(0.02).range(last..=MAX as f32 / FPS).max_decimals(2).suffix(" s")).on_hover_text("Length").changed() { ed.scene.clip.length = (s * FPS).round() as u32; ed.dirty = true; if ed.at > ed.scene.clip.length as f32 { ed.seek(ed.scene.clip.length as f32); } }
        ui.add_space(8.0);
        if icon(ui, ph::MAGNIFYING_GLASS_MINUS, false, z, "Zoom out").clicked() { self.zoom /= 1.6; }
        if icon(ui, ph::MAGNIFYING_GLASS_PLUS, false, z, "Zoom in").clicked() { self.zoom *= 1.6; }
    }
    fn rows(&mut self, ui: &mut Ui, ed: &mut Editor, phone: bool) {
        let r = ui.available_rect_before_wrap();
        let len = ed.scene.clip.length as f32;
        let names = if phone { 92.0 } else { 150.0 };
        let (x0, x1) = (r.left() + names + 10.0, r.right() - 14.0);
        self.zoom = self.zoom.clamp(1.0, (len / 20.0).max(1.0));
        let shown = len / self.zoom;
        if ed.play && !(self.off..=self.off + shown).contains(&ed.at) { self.off = ed.at; }
        if ui.rect_contains_pointer(r) { let (d, z) = ui.input(|i| (i.smooth_scroll_delta.x, i.zoom_delta())); if z != 1.0 { self.zoom = (self.zoom * z).max(1.0); } self.off -= d / (x1 - x0) * shown; }
        self.off = self.off.clamp(0.0, len - shown);
        let off = self.off;
        let x = |f: f32| x0 + (f - off) / shown * (x1 - x0);
        let f = |p: f32| off + (p - x0) / (x1 - x0) * shown;
        // Ruler
        let ruler = Rect::from_min_max(pos2(r.left() + names, r.top()), pos2(r.right(), r.top() + 20.0));
        let s = ui.interact(ruler.expand2(vec2(0.0, 2.0)), Id::new("ruler"), Sense::click_and_drag());
        if let Some(p) = s.interact_pointer_pos().filter(|_| s.is_pointer_button_down_on() || s.clicked()) { ed.play = false; ed.seek(f(p.x).round()); }
        s.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Playhead"));
        let step = [6.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0f32].into_iter().find(|s| s / shown * (x1 - x0) > 46.0).unwrap_or(2400.0);
        let p = ui.painter().with_clip_rect(Rect::from_min_max(pos2(r.left() + names, r.top()), r.max));
        let mut t = (off / step).floor() * step;
        while t <= off + shown + 0.5 {
            let c = x(t);
            p.line_segment([pos2(c, r.top() + 14.0), pos2(c, r.bottom())], Stroke::new(1.0, fade(LINE, 0.8)));
            if (c - x(ed.at)).abs() > 7.0 || c > x(ed.at) + 7.0 { p.text(pos2(c + 3.0, r.top() + 1.0), Align2::LEFT_TOP, format!("{:.*}", if step < 60.0 { if step < 30.0 { 2 } else { 1 } } else { 0 }, t / FPS), mono(10.0), DIM); }
            t += step;
        }
        // Rows
        let h = if phone { 26.0 } else { 24.0 };
        let ids: Vec<u64> = ed.scene.objects.iter().filter(|o| !o.keys.is_empty() || ed.sel.contains(&o.id)).map(|o| o.id).collect();
        let area = Rect::from_min_max(pos2(r.left(), r.top() + 22.0), r.max);
        if ids.is_empty() { ui.painter().text(area.center(), Align2::CENTER_CENTER, "Select a part, move the playhead, then move the part", font(13.0), DIM); }
        ui.allocate_new_ui(UiBuilder::new().max_rect(area), |ui| ScrollArea::vertical().id_salt("rows").auto_shrink([false, false]).show(ui, |ui| {
            let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), h * ids.len() as f32), Sense::hover());
            let lane = Rect::from_min_max(pos2(r.left() + names, area.top()), area.max);
            let y = |i: usize| all.top() + h * (i as f32 + 0.5);
            let s = ui.interact(lane, Id::new("lanes"), Sense::click_and_drag());
            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            let hit = |ed: &Editor, q: Pos2| { let mut b: Option<(f32, (u64, u32))> = None; for (i, id) in ids.iter().enumerate() { if (y(i) - q.y).abs() > h * 0.5 { continue; } for k in &ed.scene.get(*id).unwrap().keys { let d = (x(k.f as f32) - q.x).abs(); if d < if phone { 16.0 } else { 9.0 } && b.is_none_or(|b| d < b.0) { b = Some((d, (*id, k.f))); } } } b.map(|b| b.1) };
            let row = |q: Pos2| ids.get(((q.y - all.top()) / h).floor().max(0.0) as usize).copied();
            if s.clicked() { if let Some(q) = s.interact_pointer_pos() {
                ed.play = false;
                match hit(ed, q) {
                    Some(k) => { if !add { self.sel.clear(); } if let Some(i) = self.sel.iter().position(|x| *x == k) { self.sel.remove(i); } else { self.sel.push(k); } ed.select(k.0, false); ed.seek(k.1 as f32); }
                    None => { self.sel.clear(); if let Some(id) = row(q) { ed.select(id, false); } ed.seek(f(q.x).round()); }
                }
            } }
            if s.drag_started() { if let Some(q) = ui.input(|i| i.pointer.press_origin()) {
                ed.play = false;
                if (q.x - x(ed.at)).abs() < 12.0 && hit(ed, q).is_none() { self.scrub = true; }
                else if let Some(k) = hit(ed, q) {
                    if !self.sel.contains(&k) { self.sel = vec![k]; }
                    let l = ed.scene.objects.iter().filter_map(|o| { let m: Vec<u32> = self.sel.iter().filter(|s| s.0 == o.id).map(|s| s.1).collect(); (!m.is_empty()).then(|| (o.id, o.keys.clone(), m)) }).collect();
                    self.held = Some((ed.snapshot(), l, q.x, 0));
                } else { self.boxed = Some((q, q)); }
            } }
            if let Some(q) = s.interact_pointer_pos().filter(|_| s.dragged()) {
                if self.scrub { ed.seek(f(q.x).round()); }
                if let Some((_, l, from, by)) = &mut self.held {
                    let (lo, hi) = l.iter().flat_map(|x| &x.2).fold((u32::MAX, 0), |a, f| (a.0.min(*f), a.1.max(*f)));
                    let d = (((q.x - *from) / (x1 - x0) * shown).round() as i32).clamp(-(lo as i32), len as i32 - hi as i32);
                    if d != *by {
                        *by = d;
                        self.sel.clear();
                        for (id, keys, moved) in l.iter() {
                            let Some(o) = ed.scene.get_mut(*id) else { continue };
                            o.keys = keys.iter().copied().filter(|k| !moved.contains(&k.f)).collect();
                            for k in keys.iter().filter(|k| moved.contains(&k.f)) { let f = (k.f as i32 + d) as u32; put_key(&mut o.keys, Key { f, ..*k }); self.sel.push((*id, f)); }
                        }
                        ed.pose();
                    }
                }
                if let Some(b) = &mut self.boxed { b.1 = q; }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                self.scrub = false;
                if let Some((snap, _, _, d)) = self.held.take() { if d != 0 { ed.commit("Move Keyframes", snap); } }
                if let Some((a, b)) = self.boxed.take() {
                    let b = Rect::from_two_pos(a, b);
                    if !add { self.sel.clear(); }
                    for (i, id) in ids.iter().enumerate() { for k in &ed.scene.get(*id).unwrap().keys { let k = (*id, k.f); if b.contains(pos2(x(k.1 as f32), y(i))) && !self.sel.contains(&k) { self.sel.push(k); } } }
                }
            }
            for (i, id) in ids.iter().enumerate() {
                let o = ed.scene.get(*id).unwrap();
                let on = ed.sel.contains(id);
                let q = Rect::from_min_size(pos2(r.left(), all.top() + h * i as f32), vec2(r.width(), h));
                if !ui.is_rect_visible(q) { continue; }
                if on { ui.painter().rect_filled(q.shrink2(vec2(0.0, 1.0)), 4.0, RAISED); }
                let left = Rect::from_min_max(q.min, pos2(q.left() + names - 4.0, q.bottom()));
                ui.painter().with_clip_rect(left.intersect(ui.clip_rect())).text(q.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, &o.name, font(13.0), if on { Color32::WHITE } else { DIM });
                let l = p.with_clip_rect(lane.expand2(vec2(6.0, 0.0)).intersect(ui.clip_rect()));
                for w in o.keys.windows(2) { l.line_segment([pos2(x(w[0].f as f32), y(i)), pos2(x(w[1].f as f32), y(i))], Stroke::new(2.0, if w[0].ease == Ease::Hold { LINE } else { Color32::from_gray(64) })); }
                for k in &o.keys {
                    let (c, z) = (pos2(x(k.f as f32), y(i)), if phone { 7.0 } else { 6.0 });
                    let pick = self.sel.contains(&(*id, k.f));
                    l.add(Shape::convex_polygon(vec![c - vec2(0.0, z), c + vec2(z, 0.0), c + vec2(0.0, z), c - vec2(z, 0.0)], if pick { HOT } else { TEXT }, Stroke::new(1.0, BG)));
                }
                if ui.interact(left, Id::new(("row", id)), Sense::click()).clicked() { let id = *id; ed.select(id, add); }
            }
            if let Some((a, b)) = self.boxed { ui.painter().rect(Rect::from_two_pos(a, b).intersect(lane), 2.0, Color32::from_white_alpha(10), Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside); }
        }));
        let c = x(ed.at);
        p.line_segment([pos2(c, r.top() + 8.0), pos2(c, r.bottom())], Stroke::new(1.5, HOT));
        p.rect_filled(Rect::from_center_size(pos2(c, r.top() + 6.0), vec2(10.0, 11.0)), 2.0, HOT);
    }
}
