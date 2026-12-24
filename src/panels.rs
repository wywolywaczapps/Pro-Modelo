//! Side panel: outliner, properties, and the "adjust last operation" card.
use crate::{cmds::*, editor::*, modifiers::*, prims::*, scene::*, sculpt::Brush, theme::*};
use egui::{self, *};
use egui_phosphor::regular as ph;
use glam::Vec3;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab { #[default] Object, Mods, Mat, Sculpt, Scene, Fx }
#[derive(Default)]
pub struct Panels { pub tab: Tab, sculpting: bool, filter: String, rename: Option<(u64, String)>, snap: Option<Snap>, open: bool, mat: usize, drag_from: Option<usize>, layer: usize, was: Option<u64> }

fn label(ui: &mut Ui, s: &str) { ui.allocate_ui_with_layout(vec2(94.0, 26.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_size(vec2(94.0, 26.0)); ui.add(Label::new(RichText::new(s).color(DIM)).truncate()); }); }
fn row<R>(ui: &mut Ui, s: &str, f: impl FnOnce(&mut Ui) -> R) -> R { ui.allocate_ui_with_layout(vec2(ui.available_width(), 26.0), Layout::left_to_right(Align::Center), |ui| { label(ui, s); f(ui) }).inner }
fn head(ui: &mut Ui, s: &str) {
    // The first heading needs no rule above it.
    if ui.min_rect().height() > 12.0 { ui.add_space(6.0); ui.add(Separator::default().spacing(10.0)); }
    ui.label(RichText::new(s).font(bold(13.5)).color(TEXT));
}
fn slide(ui: &mut Ui, s: &str, v: &mut f32, r: std::ops::RangeInclusive<f32>) -> bool { row(ui, s, |ui| { ui.spacing_mut().slider_width = (ui.available_width() - 62.0).max(40.0); ui.add(Slider::new(v, r).max_decimals(3).clamping(SliderClamping::Edits)).changed() }) }
fn islide(ui: &mut Ui, s: &str, v: &mut u32, r: std::ops::RangeInclusive<u32>) -> bool { row(ui, s, |ui| { ui.spacing_mut().slider_width = (ui.available_width() - 62.0).max(40.0); ui.add(Slider::new(v, r)).changed() }) }
fn num(ui: &mut Ui, s: &str, v: &mut f32, sp: f32) -> bool { row(ui, s, |ui| ui.add_sized([ui.available_width(), 26.0], DragValue::new(v).speed(sp).max_decimals(3)).changed()) }
fn vec3(ui: &mut Ui, s: &str, v: &mut Vec3, sp: f32, suf: &str) -> bool {
    row(ui, s, |ui| {
        let w = ((ui.available_width() - 8.0) / 3.0).max(30.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut ch = false;
        for i in 0..3 {
            let r = ui.add_sized([w, 26.0], DragValue::new(&mut v[i]).speed(sp).max_decimals(3).suffix(suf));
            let c = r.rect;
            ui.painter().line_segment([c.left_top() + vec2(1.5, 7.0), c.left_bottom() + vec2(1.5, -7.0)], Stroke::new(2.0, AXIS[i]));
            ch |= r.changed();
        }
        ch
    })
}
fn axis(ui: &mut Ui, id: &str, a: &mut u8) -> bool { row(ui, "Axis", |ui| if let Some(x) = segments(ui, id, *a, &[(0, "X".into(), ""), (1, "Y".into(), ""), (2, "Z".into(), "")], 26.0) { *a = x; true } else { false }) }

fn choice<T: PartialEq + Copy + std::fmt::Debug>(ui: &mut Ui, id: &str, v: &mut T, l: &[T]) -> bool {
    let old = *v;
    ComboBox::from_id_salt(id).width(ui.available_width()).selected_text(format!("{old:?}")).show_ui(ui, |ui| for x in l { ui.selectable_value(v, *x, format!("{x:?}")); });
    *v != old
}
impl Panels {
    /// Call before any property widgets each frame.
    fn track(&mut self, ui: &Ui, ed: &Editor) {
        let (press, down, keys) = ui.input(|i| (i.pointer.any_pressed(), i.pointer.any_down(), i.events.iter().any(|e| matches!(e, Event::Key { pressed: true, .. } | Event::Text(_)))));
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if !down && !typing { self.open = false; }
        if (press || (keys && !self.open)) && ed.modal.is_none() { self.snap = Some(ed.snapshot()); if press { self.open = false; } }
    }
    /// Record one undo step for a whole drag or typed edit.
    fn changed(&mut self, ed: &mut Editor, what: &str) {
        if !self.open { let s = self.snap.take().unwrap_or_else(|| ed.snapshot()); ed.commit(what, s); self.open = true; }
        ed.dirty = true;
    }

    pub fn show(&mut self, ui: &mut Ui, ed: &mut Editor, phone: bool) -> Option<C> {
        self.track(ui, ed);
        let mut act = None;
        let h = ui.available_height();
        if !phone { ui.horizontal(|ui| {
            ui.label(RichText::new("Scene").font(bold(15.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(TextEdit::singleline(&mut self.filter).hint_text("Filter").desired_width(120.0).margin(vec2(8.0, 4.0))));
        });
        ScrollArea::vertical().id_salt("outliner").max_height(h * 0.3).min_scrolled_height(h * 0.3).auto_shrink([false, false]).show(ui, |ui| self.outliner(ui, ed));
        ui.add_space(8.0); }
        if ed.mode == Mode::Sculpt { if !matches!(self.tab, Tab::Mat | Tab::Scene) || !self.sculpting { self.tab = Tab::Sculpt; } } else if self.tab == Tab::Sculpt { self.tab = Tab::Object; }
        self.sculpting = ed.mode == Mode::Sculpt;
        // An effect has its own settings in place of modifiers and materials.
        let fx = ed.active().is_some_and(|o| o.fx.is_some());
        let lamp = ed.active().is_some_and(|o| o.lamp.is_some());
        if !self.sculpting {
            let id = ed.sel.last().copied();
            if fx && self.was != id { self.tab = Tab::Fx; self.layer = 0; }
            if ed.vfx && !fx && self.tab != Tab::Scene { self.tab = Tab::Fx; }
            if !fx && !ed.vfx && self.tab == Tab::Fx || fx && matches!(self.tab, Tab::Mods | Tab::Mat) { self.tab = if fx { Tab::Fx } else { Tab::Object }; }
            if lamp && matches!(self.tab, Tab::Mods | Tab::Mat) { self.tab = Tab::Object; }
            self.was = id;
        }
        if !phone && self.tab == Tab::Scene { self.tab = Tab::Object; }
        let mut t = if ed.mode == Mode::Sculpt { vec![(Tab::Sculpt, "Brush")] } else { if fx { vec![(Tab::Fx, "Effect"), (Tab::Object, "Object")] } else if ed.vfx { vec![(Tab::Fx, "Effects")] } else if lamp { vec![(Tab::Object, "Light")] } else { vec![(Tab::Object, "Object"), (Tab::Mods, "Modifiers")] } };
        if !fx && !ed.vfx && !lamp { t.push((Tab::Mat, "Material")); }
        if phone { t.insert(0, (Tab::Scene, "Scene")); }
        if let Some(x) = tabs(ui, "tabs", self.tab, &t) { self.tab = x; }
        if self.tab == Tab::Scene { ui.add_space(6.0); ScrollArea::vertical().id_salt("scene").auto_shrink([false, false]).show(ui, |ui| self.outliner(ui, ed)); return act; }
        ui.add_space(4.0);
        ScrollArea::vertical().id_salt("props").auto_shrink([false, false]).show(ui, |ui| {
            if self.tab == Tab::Sculpt { return self.sculpt(ui, ed, &mut act); }
            if self.tab == Tab::Fx && !fx { return Self::presets(ui, &mut act); }
            let Some(mut o) = ed.active().cloned() else { ui.add_space(20.0); ui.vertical_centered(|ui| ui.label(RichText::new("Select an object to see its settings").color(DIM))); return; };
            let ch = match self.tab { Tab::Object => self.object(ui, ed, &mut o, &mut act), Tab::Mods => self.mods(ui, ed, &mut o), Tab::Fx => self.effect(ui, &mut o), _ => self.mats(ui, ed, &mut o) };
            if let Some(w) = ch { self.changed(ed, w); let (id, was) = (o.id, ed.scene.get(o.id).map(crate::anim::Pose::of)); if let Some(x) = ed.scene.get_mut(id) { *x = o; } if let Some(w) = was { ed.moved(id, w); } if ed.anim { ed.pose(); } }
            ui.add_space(20.0);
        });
        act
    }

    fn outliner(&mut self, ui: &mut Ui, ed: &mut Editor) {
        ui.spacing_mut().item_spacing.y = 1.0;
        let phone = crate::is_phone(ui.ctx());
        let q = if phone { String::new() } else { self.filter.to_lowercase() };
        let rows: Vec<(usize, u64, String, bool, bool, Option<Prim>, bool, u8)> = ed.scene.objects.iter().enumerate().filter(|o| q.is_empty() || o.1.name.to_lowercase().contains(&q)).map(|(i, o)| (i, o.id, o.name.clone(), o.visible, o.locked, o.prim, !o.mods.is_empty(), if o.fx.is_some() { 1 } else if o.lamp.is_some() { 2 } else if o.bone.is_some() { 3 } else { 0 })).collect();
        if rows.is_empty() { ui.add_space(14.0); ui.vertical_centered(|ui| ui.label(RichText::new(if q.is_empty() { "The scene is empty. Use Add to place a shape." } else { "Nothing matches" }).color(DIM))); }
        for (i, id, name, vis, lock, prim, mods, fx) in rows {
            let (r, s) = ui.allocate_exact_size(vec2(ui.available_width(), if phone { 40.0 } else { 28.0 }), Sense::click_and_drag());
            if !ui.is_rect_visible(r) { continue; }
            let sel = ed.sel.contains(&id);
            let act = ed.sel.last() == Some(&id);
            let hov = ui.rect_contains_pointer(r);
            if hov { ui.painter().rect_filled(r, 7.0, RAISED); }
            if sel { hilite(ui.painter(), r, 1.0); }
            let c = if !vis { fade(DIM, 0.6) } else if act { Color32::WHITE } else { TEXT };
            let g = if fx == 1 { ph::SPARKLE } else if fx == 2 { ph::LIGHTBULB } else if fx == 3 { ph::BONE } else { prim.map(prim_icon).unwrap_or(ph::POLYGON) };
            glyph(ui.painter(), r.left_center() + vec2(16.0, 0.0), g, 16.0, fade(DIM, if vis { 1.0 } else { 0.5 }));
            if self.rename.as_ref().is_some_and(|x| x.0 == id) {
                let t = &mut self.rename.as_mut().unwrap().1;
                let e = ui.put(Rect::from_min_max(r.min + vec2(30.0, 2.0), r.max - vec2(60.0, 2.0)), TextEdit::singleline(t).margin(vec2(5.0, 2.0)));
                e.request_focus();
                if ui.input(|i| i.key_pressed(Key::Enter)) || e.clicked_elsewhere() { let (_, n) = self.rename.take().unwrap(); if !n.trim().is_empty() && n != name { ed.push("Rename"); if let Some(o) = ed.scene.get_mut(id) { o.name = n.trim().into(); } } } else if ui.input(|i| i.key_pressed(Key::Escape)) { self.rename = None; }
                continue;
            }
            ui.painter().with_clip_rect(Rect::from_min_max(r.min, r.max - vec2(58.0, 0.0))).text(r.left_center() + vec2(31.0, 0.0), Align2::LEFT_CENTER, &name, font(13.5), c);
            if mods { glyph(ui.painter(), r.right_center() - vec2(64.0, 0.0), ph::WRENCH, 13.0, DIM); }
            let side = |k: f32, g: &str, show: bool, tip: &str| { let q = Rect::from_center_size(r.right_center() - vec2(k, 0.0), vec2(24.0, 24.0)); let s = ui.interact(q, ui.id().with((id, k as i32)), Sense::click()).on_hover_text(tip); if show || hov { glyph(ui.painter(), q.center(), g, 14.5, if s.hovered() { Color32::WHITE } else { DIM }); } s.clicked() };
            let (v, l) = (side(16.0, if vis { ph::EYE } else { ph::EYE_SLASH }, !vis, "Show or hide"), side(41.0, if lock { ph::LOCK_SIMPLE } else { ph::LOCK_SIMPLE_OPEN }, lock, "Lock or unlock"));
            if v { ed.push("Visibility"); ed.scene.get_mut(id).unwrap().visible = !vis; } else if l { ed.push("Lock"); ed.scene.get_mut(id).unwrap().locked = !lock; } else if s.double_clicked() { self.rename = Some((id, name)); } else if s.clicked() { ed.select(id, ui.input(|i| i.modifiers.command || i.modifiers.shift)); }
            // Drag to reorder
            if s.drag_started() { self.drag_from = Some(i); }
            if let Some(f) = self.drag_from { if hov && f != i { ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(2.0, Color32::WHITE)); if ui.input(|i| i.pointer.any_released()) && q.is_empty() { ed.push("Reorder"); let o = ed.scene.objects.remove(f); ed.scene.objects.insert(i.min(ed.scene.objects.len()), o); self.drag_from = None; break; } } }
        }
        if ui.input(|i| i.pointer.any_released()) { self.drag_from = None; }
    }

    fn presets(ui: &mut Ui, act: &mut Option<C>) {
        ui.add_space(4.0);
        ui.label(RichText::new("Pick an effect to start from").color(DIM));
        ui.add_space(4.0);
        for x in table().iter().filter(|x| x.menu == "Effects") {
            let (r, s) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            if s.hovered() { hilite(ui.painter(), r, 1.0); }
            glyph(ui.painter(), r.left_center() + vec2(16.0, 0.0), x.icon, 17.0, DIM);
            ui.painter().text(r.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, &x.name, font(13.5), if s.hovered() { Color32::WHITE } else { TEXT });
            s.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &x.name));
            if s.clicked() { *act = Some(x.c); }
        }
    }
    /// The VFX studio: a stack of particle layers and the settings of one of them.
    fn effect(&mut self, ui: &mut Ui, o: &mut Object) -> Option<&'static str> {
        use crate::vfx::*;
        let mut ch = None;
        let mut e = (**o.fx.as_ref()?).clone();
        head(ui, "Layers");
        let (mut del, mut dup) = (None, None);
        self.layer = self.layer.min(e.layers.len().saturating_sub(1));
        for (i, l) in e.layers.iter_mut().enumerate() {
            let (r, s) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            s.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, i == self.layer, &l.name));
            if i == self.layer { hilite(ui.painter(), r, 1.0); }
            ui.painter().text(r.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, &l.name, font(13.5), if !l.on { fade(DIM, 0.6) } else if i == self.layer { Color32::WHITE } else { TEXT });
            let side = |k: f32, g: &str, tip: &str| { let q = Rect::from_center_size(r.right_center() - vec2(k, 0.0), vec2(28.0, 28.0)); let s = ui.interact(q, ui.id().with(("layer", i, k as i32)), Sense::click()); glyph(ui.painter(), q.center(), g, 15.0, if s.hovered() { Color32::WHITE } else { DIM }); s.on_hover_text(tip).clicked() };
            if side(16.0, ph::TRASH, "Delete layer") { del = Some(i); }
            if side(46.0, ph::COPY, "Copy layer") { dup = Some(i); }
            if side(76.0, if l.on { ph::EYE } else { ph::EYE_SLASH }, "Show or hide") { l.on = !l.on; ch = Some("Show Layer"); }
            if s.clicked() { self.layer = i; }
        }
        if let Some(i) = del { e.layers.remove(i); ch = Some("Delete Layer"); }
        if e.layers.len() < MAX_LAYERS {
            if let Some(i) = dup { let l = e.layers[i].clone(); e.layers.insert(i + 1, l); self.layer = i + 1; ch = Some("Copy Layer"); }
            if btn(ui, "Add layer").clicked() { e.layers.push(Layer::default()); self.layer = e.layers.len() - 1; ch = Some("Add Layer"); }
        }
        if slide(ui, "Loop length", &mut e.length, 0.2..=10.0) { ch = Some("Effect"); }
        if let Some(l) = e.layers.get_mut(self.layer) {
            let mut c = false;
            let pair = |ui: &mut Ui, s: &str, v: &mut [f32; 2], sp: f32, suf: &str| row(ui, s, |ui| { let w = (ui.available_width() - 4.0) / 2.0; ui.spacing_mut().item_spacing.x = 4.0; let mut c = false; for x in v.iter_mut() { c |= ui.add_sized([w, 26.0], DragValue::new(x).speed(sp).max_decimals(2).range(0.0..=500.0).suffix(suf)).changed(); } c });
            let three = |ui: &mut Ui, s: &str, v: &mut [f32; 3], sp: f32, hi: f32| row(ui, s, |ui| { let w = (ui.available_width() - 8.0) / 3.0; ui.spacing_mut().item_spacing.x = 4.0; let mut c = false; for x in v.iter_mut() { c |= ui.add_sized([w, 26.0], DragValue::new(x).speed(sp).max_decimals(2).range(0.0..=hi)).changed(); } c });
            head(ui, "Look");
            c |= row(ui, "Name", |ui| ui.add(TextEdit::singleline(&mut l.name).char_limit(40).desired_width(f32::INFINITY).margin(vec2(8.0, 4.0))).changed());
            c |= row(ui, "Particle", |ui| choice(ui, "look", &mut l.look, &Look::ALL));
            row(ui, "", |ui| { let w = (ui.available_width() - 8.0) / 3.0; ui.spacing_mut().item_spacing.x = 4.0; for s in ["Start", "Middle", "End"] { ui.add_sized([w, 18.0], Label::new(RichText::new(s).color(DIM).small())); } });
            c |= row(ui, "Color", |ui| { let w = (ui.available_width() - 8.0) / 3.0; ui.spacing_mut().item_spacing.x = 4.0; ui.spacing_mut().interact_size.x = w; let mut c = false; for x in &mut l.colors { c |= ui.color_edit_button_rgb(x).changed(); } c });
            c |= three(ui, "Size", &mut l.size, 0.01, 100.0);
            c |= three(ui, "Opacity", &mut l.opacity, 0.01, 1.0);
            c |= slide(ui, "Glow", &mut l.glow, 0.0..=1.0);
            c |= slide(ui, "Color variety", &mut l.vary, 0.0..=1.0);
            head(ui, "Emission");
            c |= slide(ui, "Per second", &mut l.rate, 0.0..=500.0);
            c |= islide(ui, "Burst", &mut l.burst, 0..=500);
            if l.burst > 0 { c |= slide(ui, "Burst delay", &mut l.delay, 0.0..=10.0); }
            c |= pair(ui, "Lifetime", &mut l.life, 0.02, " s");
            c |= row(ui, "Start from", |ui| choice(ui, "source", &mut l.source, &Source::ALL));
            if l.source != Source::Point { c |= vec3(ui, "Area", &mut l.area, 0.02, ""); }
            head(ui, "Motion");
            c |= pair(ui, "Speed", &mut l.speed, 0.05, "");
            c |= slide(ui, "Spread", &mut l.spread, 0.0..=180.0);
            c |= slide(ui, "Gravity", &mut l.gravity, -30.0..=30.0);
            c |= slide(ui, "Drag", &mut l.drag, 0.0..=10.0);
            c |= slide(ui, "Swirl", &mut l.swirl, 0.0..=10.0);
            c |= slide(ui, "Spin", &mut l.spin, -720.0..=720.0);
            c |= slide(ui, "Stretch", &mut l.stretch, 0.0..=5.0);
            if c { ch = Some("Effect"); }
        }
        if ch.is_some() { e.limit(); o.fx = Some(std::sync::Arc::new(e)); }
        ch
    }

    fn object(&mut self, ui: &mut Ui, ed: &mut Editor, o: &mut Object, act: &mut Option<C>) -> Option<&'static str> {
        let mut ch = None;
        head(ui, "Transform");
        if vec3(ui, "Position", &mut o.pos, 0.02, "") { ch = Some("Move"); }
        let mut d = o.rot * (180.0 / std::f32::consts::PI);
        if vec3(ui, "Rotation", &mut d, 0.5, "°") { o.rot = d / (180.0 / std::f32::consts::PI); ch = Some("Rotate"); }
        if vec3(ui, "Scale", &mut o.scale, 0.01, "") { for i in 0..3 { if o.scale[i] == 0.0 { o.scale[i] = 0.001; } } ch = Some("Scale"); }
        if let Some(l) = &mut o.lamp {
            use crate::light::Bulb;
            head(ui, "Light");
            let mut c = row(ui, "Kind", |ui| choice(ui, "bulb", &mut l.kind, &[Bulb::Point, Bulb::Spot]));
            c |= row(ui, "Color", |ui| ui.color_edit_button_rgb(&mut l.color).changed());
            c |= slide(ui, "Brightness", &mut l.power, 0.0..=20.0);
            c |= num(ui, "Reach", &mut l.range, 0.1);
            if l.kind == Bulb::Spot { c |= slide(ui, "Cone", &mut l.angle, 1.0..=170.0); }
            if c { l.limit(); ch = Some("Light"); }
        }
        if !o.soft() {
        let (a, b) = o.mesh.bounds();
        let base = b - a;
        let mut size = base * o.scale.abs();
        if vec3(ui, "Size", &mut size, 0.02, "") { for i in 0..3 { if base[i] > 1e-6 { o.scale[i] = (size[i].max(0.001) / base[i]) * o.scale[i].signum(); } } ch = Some("Resize"); }
        }
        head(ui, "Animation");
        let on = |i: Option<u64>| i.and_then(|i| ed.scene.get(i)).map_or("Nothing".to_string(), |x| x.name.clone());
        let mut at = o.attach;
        row(ui, "Attached to", |ui| ComboBox::from_id_salt("attach").width(ui.available_width()).selected_text(on(at)).show_ui(ui, |ui| {
            ui.selectable_value(&mut at, None, "Nothing");
            for x in ed.scene.objects.iter().filter(|x| !ed.scene.under(x.id, o.id)) { ui.selectable_value(&mut at, Some(x.id), &x.name); }
        }));
        if at != o.attach { o.attach = at; ch = Some("Attach"); }
        if vec3(ui, "Joint", &mut o.joint, 0.02, "") { ch = Some("Joint"); }
        ui.horizontal(|ui| {
            if btn(ui, "Joint to cursor").on_hover_text("Turn this part around the 3D cursor").clicked() { let q = o.quat().inverse() * (ed.cursor - o.pos); for i in 0..3 { o.joint[i] = if o.scale[i].abs() > 1e-6 { q[i] / o.scale[i] } else { 0.0 }; } ch = Some("Joint"); }
            if !o.keys.is_empty() && btn(ui, "Clear keyframes").clicked() { o.keys.clear(); ch = Some("Clear Keyframes"); }
        });
        if o.soft() { return ch; }
        head(ui, "Surface");
        ui.horizontal(|ui| { if btn(ui, "Shade smooth").clicked() { *act = Some(C::Smooth); } if btn(ui, "Shade flat").clicked() { *act = Some(C::Flat); } });
        if slide(ui, "Smooth angle", &mut o.smooth_angle, 0.0..=180.0) { ch = Some("Smooth Angle"); }
        head(ui, "Origin");
        ui.horizontal(|ui| { if btn(ui, "To center").clicked() { *act = Some(C::OriginCenter); } if btn(ui, "To cursor").clicked() { *act = Some(C::OriginCursor); } if btn(ui, "Apply all").on_hover_text("Bake rotation and scale into the mesh").clicked() { *act = Some(C::Apply); } });
        head(ui, "Roblox");
        row(ui, "Mesh ID", |ui| if ui.add(TextEdit::singleline(&mut o.mesh_id).hint_text("Optional").desired_width(f32::INFINITY).margin(vec2(8.0, 4.0))).on_hover_text("Already uploaded this mesh to Roblox? Paste its asset ID and .rbxm export uses one MeshPart instead of building the shape from parts.").changed() { ch = Some("Mesh ID"); });
        let native = o.mesh_id.is_empty() && matches!(o.prim, Some(Prim::Cube | Prim::UvSphere | Prim::IcoSphere | Prim::Cylinder | Prim::Wedge | Prim::CornerWedge)) && o.mods.iter().all(|m| !m.on);
        ui.add(Label::new(RichText::new(if !o.mesh_id.is_empty() { "Exports as a MeshPart" } else if native { "Exports as a native part" } else { "RBXM builds this from wedges. For a clean mesh, export GLB and use Studio's 3D importer." }).color(DIM).small()).wrap());
        if !o.credit.is_empty() { head(ui, "Credit"); ui.add(Label::new(RichText::new(&o.credit).color(DIM).small()).wrap().selectable(true)); }
        let _ = ed;
        ch
    }

    fn mods(&mut self, ui: &mut Ui, ed: &mut Editor, o: &mut Object) -> Option<&'static str> {
        let mut ch = None;
        ui.menu_button(RichText::new(format!("{}  Add modifier", ph::PLUS)), |ui| { ui.set_min_width(190.0); ui.spacing_mut().item_spacing.y = 0.0; for m in Mod::all() { if pick(ui, mod_icon(&m), m.name()).clicked() { let mut m = m; if let Mod::Bevel { width, .. } = &mut m { let (a, b) = o.mesh.bounds(); *width = (b - a).max_element() * 0.04; } o.mods.push(Modifier { on: true, m }); ch = Some("Add Modifier"); ui.close_menu(); } } });
        if o.mods.is_empty() { ui.add_space(6.0); ui.add(Label::new(RichText::new("Modifiers change the shape without touching the original mesh. You can edit or remove them any time.").color(DIM)).wrap()); }
        let n = o.mods.len();
        let (mut del, mut mv, mut app) = (None, None, None);
        for i in 0..n {
            ui.push_id(i, |ui| egui::Frame::new().fill(BG).stroke(Stroke::new(1.0, LINE)).corner_radius(0).inner_margin(9).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let md = &mut o.mods[i];
                ui.horizontal(|ui| {
                    if icon(ui, if md.on { ph::EYE } else { ph::EYE_SLASH }, false, 24.0, "Turn on or off").clicked() { md.on = !md.on; ch = Some("Toggle Modifier"); }
                    let q = ui.allocate_exact_size(vec2(20.0, 24.0), Sense::hover()).0;
                    glyph(ui.painter(), q.center(), mod_icon(&md.m), 15.0, fade(DIM, if md.on { 1.0 } else { 0.4 }));
                    ui.label(RichText::new(md.m.name()).font(bold(13.5)).color(if md.on { TEXT } else { DIM }));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        if icon(ui, ph::X, false, 24.0, "Remove").clicked() { del = Some(i); }
                        if icon(ui, ph::CHECK, false, 24.0, "Apply to the mesh").clicked() { app = Some(i); }
                        if i + 1 < n && icon(ui, ph::CARET_DOWN, false, 24.0, "Run later").clicked() { mv = Some((i, i + 1)); }
                        if i > 0 && icon(ui, ph::CARET_UP, false, 24.0, "Run earlier").clicked() { mv = Some((i, i - 1)); }
                    });
                });
                let mut hide = None;
                let c = match &mut md.m {
                    Mod::Subsurf { levels } => islide(ui, "Levels", levels, 0..=5),
                    Mod::Mirror { axis, merge, clip } => { let mut c = row(ui, "Axis", |ui| { let mut c = false; for k in 0..3 { c |= ui.toggle_value(&mut axis[k], ["X", "Y", "Z"][k]).changed(); } c }); c |= num(ui, "Merge distance", merge, 0.001); c |= ui.checkbox(clip, "Cut at the mirror line").changed(); c }
                    Mod::Array { count, offset, relative } => islide(ui, "Count", count, 1..=50) | vec3(ui, "Offset", offset, 0.02, "") | ui.checkbox(relative, "Offset is in object sizes").changed(),
                    Mod::RadialArray { count, axis: a, angle } => islide(ui, "Count", count, 1..=64) | axis(ui, "ra", a) | slide(ui, "Angle", angle, -360.0..=360.0),
                    Mod::Solidify { thickness, offset } => num(ui, "Thickness", thickness, 0.005) | slide(ui, "Offset", offset, -1.0..=1.0),
                    Mod::Bevel { width, segs, angle } => num(ui, "Width", width, 0.003) | islide(ui, "Segments", segs, 1..=12) | slide(ui, "Angle limit", angle, 0.0..=180.0),
                    Mod::Boolean { op, target } => {
                        let mut c = false;
                        if let Some(x) = segments(ui, "bool", *op, &[(BoolOp::Difference, "Subtract".into(), ""), (BoolOp::Union, "Union".into(), ""), (BoolOp::Intersect, "Intersect".into(), "")], 28.0) { *op = x; c = true; }
                        row(ui, "Object", |ui| ComboBox::from_id_salt("bt").width(ui.available_width() - 8.0).selected_text(target.and_then(|t| ed.scene.get(t)).map(|o| o.name.as_str()).unwrap_or("Choose…")).show_ui(ui, |ui| for x in ed.scene.objects.iter().filter(|x| x.id != o.id) { if ui.selectable_label(*target == Some(x.id), &x.name).clicked() { *target = Some(x.id); hide = Some(x.id); c = true; } }));
                        c
                    }
                    Mod::Decimate { ratio } => slide(ui, "Keep", ratio, 0.01..=1.0),
                    Mod::Remesh { res } => islide(ui, "Detail", res, 8..=160),
                    Mod::Smooth { factor, iters } => slide(ui, "Strength", factor, 0.0..=1.0) | islide(ui, "Repeat", iters, 1..=50),
                    Mod::SimpleDeform { kind, axis: a, amount } => { let mut c = false; if let Some(k) = segments(ui, "sd", *kind, &[(Deform::Twist, "Twist".into(), ""), (Deform::Bend, "Bend".into(), ""), (Deform::Taper, "Taper".into(), ""), (Deform::Stretch, "Stretch".into(), "")], 28.0) { *kind = k; c = true; } c | axis(ui, "sda", a) | slide(ui, "Amount", amount, -360.0..=360.0) }
                    Mod::Displace { strength, scale, seed } => num(ui, "Strength", strength, 0.005) | num(ui, "Noise size", scale, 0.01) | islide(ui, "Seed", seed, 0..=100),
                    Mod::Cast { factor } => slide(ui, "Amount", factor, -1.0..=2.0),
                    Mod::Wireframe { thickness } => num(ui, "Thickness", thickness, 0.002),
                    Mod::Skin { radius, sides, smooth } => num(ui, "Radius", radius, 0.005) | islide(ui, "Sides", sides, 3..=32) | islide(ui, "Smoothing", smooth, 0..=5),
                    Mod::Screw { angle, steps, height } => slide(ui, "Angle", angle, -1440.0..=1440.0) | islide(ui, "Steps", steps, 2..=128) | num(ui, "Height", height, 0.02),
                    Mod::Triangulate => false,
                    Mod::Weld { dist } => num(ui, "Distance", dist, 0.001),
                };
                if c { ch = Some("Modifier"); }
                if let Some(h) = hide { self.changed(ed, "Boolean"); if let Some(x) = ed.scene.get_mut(h) { x.visible = false; } ed.say("The cutter is hidden. Show it again from the scene list."); }
            }));
        }
        if let Some(i) = del { o.mods.remove(i); ch = Some("Remove Modifier"); }
        if let Some((a, b)) = mv { o.mods.swap(a, b); ch = Some("Reorder Modifiers"); }
        if let Some(i) = app { ed.apply_mod(i); return None; }
        ch
    }

    fn mats(&mut self, ui: &mut Ui, ed: &mut Editor, o: &mut Object) -> Option<&'static str> {
        let mut ch = None;
        self.mat = self.mat.min(o.mats.len().saturating_sub(1));
        for i in 0..o.mats.len() {
            let (r, s) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            let on = i == self.mat;
            if s.hovered() { ui.painter().rect_filled(r, 0.0, RAISED); }
            hilite(ui.painter(), r, ui.ctx().animate_bool_with_time(s.id.with("on"), on, 0.16));
            let c = o.mats[i].color;
            ui.painter().circle(r.left_center() + vec2(18.0, 0.0), 8.5, Rgba::from_rgb(c[0].powf(2.2), c[1].powf(2.2), c[2].powf(2.2)), Stroke::new(1.0, Color32::from_white_alpha(50)));
            ui.painter().text(r.left_center() + vec2(36.0, 0.0), Align2::LEFT_CENTER, &o.mats[i].name, font(13.5), TEXT);
            if s.clicked() { self.mat = i; }
        }
        ui.horizontal(|ui| {
            if btn(ui, format!("{}  New", ph::PLUS)).clicked() { let mut m = o.mats.get(self.mat).cloned().unwrap_or_default(); m.name = format!("Material {}", o.mats.len() + 1); o.mats.push(m); self.mat = o.mats.len() - 1; ch = Some("New Material"); }
            if o.mats.len() > 1 && btn(ui, "Remove").clicked() { let k = self.mat; o.mats.remove(k); std::sync::Arc::make_mut(&mut o.mesh).faces.iter_mut().for_each(|f| if f.mat as usize > k || f.mat as usize == k && k > 0 { f.mat -= 1; }); self.mat = 0; ch = Some("Remove Material"); }
            if ed.mode == Mode::Edit && btn(ui, "Assign to selection").clicked() { let k = self.mat as u16; let f = ed.esel.f.clone(); std::sync::Arc::make_mut(&mut o.mesh).faces.iter_mut().zip(f).for_each(|(f, s)| if s { f.mat = k; }); ch = Some("Assign Material"); }
        });
        if o.mats.is_empty() { return ch; }
        let m = &mut o.mats[self.mat];
        ui.add_space(4.0);
        if row(ui, "Name", |ui| ui.add(TextEdit::singleline(&mut m.name).desired_width(f32::INFINITY).margin(vec2(8.0, 4.0))).changed()) { ch = Some("Rename Material"); }
        row(ui, "Color", |ui| {
            let mut c = [m.color[0], m.color[1], m.color[2]].map(|x| (x * 255.0).round() as u8);
            ui.spacing_mut().interact_size.x = 60.0;
            if ui.color_edit_button_srgb(&mut c).changed() { m.color = [c[0] as f32 / 255., c[1] as f32 / 255., c[2] as f32 / 255., m.color[3]]; ch = Some("Color"); }
            let id = Id::new(("hex", o.id, self.mat));
            let now = format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
            let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(now.clone());
            let e = ui.add(TextEdit::singleline(&mut t).desired_width(74.0).margin(vec2(8.0, 4.0)));
            if e.has_focus() { ui.data_mut(|d| d.insert_temp(id, t.clone())); } else { ui.data_mut(|d| d.remove::<String>(id)); }
            if e.lost_focus() && t != now { if let Ok(Ok(h)) = u32::from_str_radix(t.trim().trim_start_matches('#'), 16).map(|h| if t.trim().trim_start_matches('#').len() == 6 { Ok(h) } else { Err(()) }) { m.color = [(h >> 16 & 255) as f32 / 255., (h >> 8 & 255) as f32 / 255., (h & 255) as f32 / 255., m.color[3]]; ch = Some("Color"); } }
        });
        if slide(ui, "Metallic", &mut m.metallic, 0.0..=1.0) | slide(ui, "Roughness", &mut m.roughness, 0.0..=1.0) | slide(ui, "Glow", &mut m.emission, 0.0..=3.0) | slide(ui, "Opacity", &mut m.color[3], 0.05..=1.0) { ch = Some("Material"); }
        row(ui, "Texture", |ui| {
            if let Some(t) = &m.tex { ui.add(Label::new(&t.name).truncate()); if btn(ui, "Remove").clicked() { m.tex = None; ch = Some("Remove Texture"); } }
            else {
                if btn(ui, "Load image…").clicked() { crate::files::pick(crate::files::Pick::Image); }
                if let Some(p) = crate::files::take(crate::files::Pick::Image) { match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| image::load_from_memory(&b).map(|_| b).map_err(|e| e.to_string())) { Ok(bytes) => { m.tex = Some(std::sync::Arc::new(Tex { name: p.file_name().unwrap_or_default().to_string_lossy().into(), bytes, id: new_id() })); m.color = [1., 1., 1., m.color[3]]; ch = Some("Texture"); } Err(e) => ed.err(format!("Couldn't load that image: {e}")) } } }
        });
        let mut skin = None;
        row(ui, "Ready-made", |ui| { ComboBox::from_id_salt("skin").width(ui.available_width() - 8.0).selected_text("Pick a texture").show_ui(ui, |ui| for t in crate::tex::PRESETS { if ui.selectable_label(false, t).clicked() { skin = Some(t); } }); });
        head(ui, "Presets");
        ui.horizontal_wrapped(|ui| for (n, me, ro, gl, al) in [("Plastic", 0.0, 0.45, 0.0, 1.0), ("Metal", 1.0, 0.25, 0.0, 1.0), ("Rubber", 0.0, 0.95, 0.0, 1.0), ("Glass", 0.0, 0.05, 0.0, 0.3), ("Neon", 0.0, 0.5, 1.5, 1.0)] { if btn(ui, n).clicked() { (m.metallic, m.roughness, m.emission, m.color[3]) = (me, ro, gl, al); ch = Some("Material Preset"); } });
        if ed.shading != crate::render::Shading::Material { ui.add_space(6.0); if btn(ui, "Switch to Material view").clicked() { ed.shading = crate::render::Shading::Material; } }
        if let Some(t) = skin {
            let l: Vec<_> = ed.sel.iter().filter_map(|i| ed.scene.get(*i)).filter(|o| !o.soft()).map(|o| serde_json::json!({ "op": "texture", "object": o.name, "preset": t })).collect();
            if let Err(e) = crate::agent::run(ed, "build", &serde_json::json!({ "steps": l, "look": false })) { ed.err(e); }
        }
        ch
    }

    fn sculpt(&mut self, ui: &mut Ui, ed: &mut Editor, act: &mut Option<C>) {
        head(ui, match ed.brush { Brush::Draw => "Draw", Brush::Clay => "Clay", Brush::Inflate => "Inflate", Brush::Crease => "Crease", Brush::Smooth => "Smooth", Brush::Flatten => "Flatten", Brush::Pinch => "Pinch", Brush::Grab => "Grab", Brush::Mask => "Mask" });
        slide(ui, "Size", &mut ed.brush_r, 0.02..=3.0);
        slide(ui, "Strength", &mut ed.brush_s, 0.02..=1.0);
        ui.checkbox(&mut ed.sym, "Mirror across X");
        ui.add_space(4.0);
        ui.add(Label::new(RichText::new("Hold Ctrl to push in, Shift to smooth. Drag outside the model to look around.").color(DIM)).wrap());
        head(ui, "Mask");
        ui.horizontal(|ui| { if btn(ui, "Clear").clicked() { *act = Some(C::None); } if btn(ui, "Invert").clicked() { *act = Some(C::Invert); } });
        head(ui, "Detail");
        let n = ed.active().map(|o| o.mesh.pos.len()).unwrap_or(0);
        ui.label(RichText::new(format!("{n} vertices")).color(DIM));
        ui.horizontal(|ui| {
            if ui.add_enabled(n < 120_000, Button::new("Subdivide")).clicked() { ed.push("Subdivide"); if let Some(o) = ed.active_mut() { o.mesh = std::sync::Arc::new(catmull_clark(&o.mesh)); o.prim = None; } ed.mask.clear(); }
            if btn(ui, "Remesh").on_hover_text("Rebuild with even quads").clicked() { *act = Some(C::Remesh); }
        });
    }

    /// Settings of the operation that just ran.
    pub fn last_op(&mut self, ctx: &Context, ed: &mut Editor, r: Rect) {
        if ed.modal.is_some() { return; }
        let Some((_, op)) = &ed.last else { return };
        let (mut op, old) = (op.clone(), op.clone());
        let mut close = false;
        let k = ease(since(ctx, Id::new(("op", op.name()))) / 0.2);
        Area::new(Id::new("lastop")).order(Order::Middle).pivot(if r.width() < 700.0 { Align2::LEFT_TOP } else { Align2::LEFT_BOTTOM }).fixed_pos(if r.width() < 700.0 { r.left_top() + vec2(8.0, 38.0) } else { r.left_bottom() + vec2(196.0, -18.0 + (1.0 - k) * 16.0) }).show(ctx, |ui| card(ui, 12, |ui| {
            ui.set_opacity(k);
            ui.set_width(252.0);
            ui.horizontal(|ui| { ui.label(RichText::new(op.name()).font(bold(14.0))); ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = icon(ui, ph::X, false, 22.0, "Close").clicked()); });
            match &mut op {
                Op::Add { prim, o, at } => { let l = prim.labels(); if let Some(s) = l.0 { let r = match prim { Prim::IcoSphere => 1..=6, Prim::Stairs | Prim::Grid => 1..=64, Prim::Path => 2..=64, _ => 3..=128 }; islide(ui, s, &mut o.seg, r); } if let Some(s) = l.1 { islide(ui, s, &mut o.rings, if *prim == Prim::Grid { 1..=64 } else { 2..=64 }); } if let Some(s) = l.2 { slide(ui, s, &mut o.inner, 0.0..=0.98); } if *prim != Prim::Vertex { vec3(ui, "Size", &mut o.size, 0.02, ""); o.size = o.size.max(Vec3::splat(0.001)); } vec3(ui, "Position", at, 0.02, ""); }
                Op::Text { s, size, depth, at } => { row(ui, "Text", |ui| ui.add(TextEdit::singleline(s).desired_width(f32::INFINITY).margin(vec2(8.0, 4.0)))); num(ui, "Height", size, 0.02); num(ui, "Depth", depth, 0.01); *size = size.max(0.01); *depth = depth.max(0.001); vec3(ui, "Position", at, 0.02, ""); }
                Op::Extrude { dist } | Op::ExtrudeEach { dist } => { num(ui, "Distance", dist, 0.01); }
                Op::Inset { w, depth, each } => { num(ui, "Width", w, 0.005); num(ui, "Depth", depth, 0.005); ui.checkbox(each, "Each face on its own"); *w = w.max(0.0); }
                Op::Bevel { w, segs, profile } => { num(ui, "Width", w, 0.005); islide(ui, "Segments", segs, 1..=16); slide(ui, "Roundness", profile, 0.0..=1.0); *w = w.max(0.0); }
                Op::BevelVerts { w } => { num(ui, "Width", w, 0.005); *w = w.max(0.0); }
                Op::LoopCut { cuts, slide: s, .. } => { islide(ui, "Cuts", cuts, 1..=24); slide(ui, "Slide", s, -1.0..=1.0); }
                Op::Subdivide { n, smooth } => { islide(ui, "Cuts", n, 1..=5); slide(ui, "Smoothness", smooth, 0.0..=1.0); }
                Op::Bridge { cuts, twist } => { islide(ui, "Cuts", cuts, 0..=16); row(ui, "Twist", |ui| ui.add(DragValue::new(twist).speed(0.05).range(-64..=64))); }
                Op::MergeDist { d } => { num(ui, "Distance", d, 0.001); *d = d.max(0.0); }
                Op::Poke { off } => { num(ui, "Offset", off, 0.005); }
                Op::Fatten { d } => { num(ui, "Amount", d, 0.005); }
                Op::Smooth { f, n } => { slide(ui, "Strength", f, 0.0..=1.0); islide(ui, "Repeat", n, 1..=50); }
                Op::ToSphere { f } => { slide(ui, "Amount", f, 0.0..=1.0); }
                Op::Random { amt, seed } => { num(ui, "Amount", amt, 0.003); islide(ui, "Seed", seed, 0..=100); }
                Op::Spin { axis: a, angle, steps, height } => { axis(ui, "sp", a); slide(ui, "Angle", angle, -360.0..=360.0); islide(ui, "Steps", steps, 1..=64); num(ui, "Height", height, 0.02); }
                Op::TrisToQuads { angle } | Op::DissolveFlat { angle } => { slide(ui, "Max angle", angle, 0.0..=90.0); }
                Op::Unwrap { angle, margin } => { slide(ui, "Max angle", angle, 10.0..=89.0); slide(ui, "Margin", margin, 0.0..=0.1); }
                Op::Slice { p, n, clear, fill, flip } => {
                    row(ui, "Plane", |ui| for (i, s) in ["X", "Y", "Z"].iter().enumerate() { if ui.selectable_label(*n == Vec3::AXES[i], *s).clicked() { *n = Vec3::AXES[i]; } });
                    vec3(ui, "Position", p, 0.02, "");
                    ui.checkbox(clear, "Remove one side");
                    if *clear { ui.horizontal(|ui| { ui.checkbox(flip, "Other side"); ui.checkbox(fill, "Fill the cut"); }); }
                }
                Op::Remesh { res } => { islide(ui, "Detail", res, 8..=160); }
            }
        }));
        if op != old { ed.adjust(op); }
        if close { ed.last = None; }
    }
}

/// A menu row with an icon.
fn pick(ui: &mut Ui, g: &str, name: &str) -> Response {
    let (r, s) = ui.allocate_exact_size(vec2(ui.available_width().max(190.0), 28.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(s.id, s.hovered(), 0.09);
    hilite(ui.painter(), r, h);
    glyph(ui.painter(), r.left_center() + vec2(17.0 + h * 3.0, 0.0), g, 19.0 + h * 3.0, Color32::WHITE);
    ui.painter().text(r.left_center() + vec2(35.0 + h * 3.0, 0.0), Align2::LEFT_CENTER, name, font(13.5), mix(TEXT, Color32::WHITE, h));
    s.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    s
}
