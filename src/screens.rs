//! Loading screen and main menu.
use crate::theme::*;
use egui::*;
use egui_phosphor::regular as ph;

/// The logo as a soft cloth: strands stream in from the tail and keep drifting, the head holds still.
pub fn logo(p: &Painter, tex: TextureId, r: Rect, reveal: f32, time: f32, tint: Color32) {
    const N: usize = 26;
    let mut m = Mesh::with_texture(tex);
    for y in 0..=N {
        for x in 0..=N {
            let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
            let along = u * 0.72 + (1.0 - v) * 0.28;
            let k = ease(((reveal * 1.45 - along) / 0.45).clamp(0.0, 1.0));
            let loose = (1.0 - along).powi(2);
            let s = r.width();
            let wave = (time * 1.9 + u * 5.0 + v * 3.0).sin() * 0.016 * loose * s;
            let off = vec2(-(1.0 - k) * s * 0.38, (1.0 - k) * s * 0.16 + (1.0 - k) * (time * 4.0 + v * 9.0).sin() * s * 0.05);
            m.colored_vertex_tex(r.min + vec2(u, v) * r.size() + off + vec2(wave * 0.4, wave), pos2(u, v), fade(tint, k));
        }
    }
    let w = N as u32 + 1;
    for y in 0..N as u32 {
        for x in 0..N as u32 {
            let i = y * w + x;
            m.add_triangle(i, i + 1, i + w);
            m.add_triangle(i + 1, i + w + 1, i + w);
        }
    }
    p.add(m);
}
trait V { fn colored_vertex_tex(&mut self, p: Pos2, uv: Pos2, c: Color32); }
impl V for Mesh { fn colored_vertex_tex(&mut self, pos: Pos2, uv: Pos2, color: Color32) { self.vertices.push(epaint::Vertex { pos, uv, color }); } }

/// Dark cloth bands echoing the logo, each woven with fine bright strands and carrying sparks.
fn ribbons(p: &Painter, r: Rect, t: f32, a: f32, lean: Vec2) {
    let s = r.height();
    for i in 0..5 {
        let f = i as f32;
        let near = 0.4 + f * 0.25;
        let base = r.top() + s * (0.12 + f * 0.23) - lean.y * 16.0 * near;
        let w = s * (0.095 + 0.025 * (f * 1.7).sin());
        const N: usize = 90;
        let q = |x: f32| { let x = x + lean.x * 0.012 * near; base + (x * 4.6 - t * 0.16 + f * 0.42).sin() * s * 0.12 + (x * 2.1 + t * 0.09 + f).sin() * s * 0.05 - x * s * 0.22 };
        // Centre and half-width vector at x.
        let at = |x: f32| { let d = (q(x + 0.01) - q(x)) / (0.01 * r.width()); let twist = 0.55 + 0.45 * (x * 5.0 - t * 0.3 + f * 1.9).sin(); (pos2(r.left() + x * r.width(), q(x)), vec2(-d, 1.0).normalized() * w * 0.5 * (0.3 + 0.7 * (x * std::f32::consts::PI).sin()) * (0.45 + 0.55 * twist)) };
        let pts: Vec<_> = (0..=N).map(|k| at(k as f32 / N as f32)).collect();
        let mut m = Mesh::default();
        for (k, (c, n)) in pts.iter().enumerate() {
            let x = k as f32 / N as f32;
            let g = (8.0 + 16.0 * (x * 3.0 + f * 1.3 - t * 0.22).sin().max(0.0)) * a;
            // Lit along the top edge, falling into shadow below, with feathered rims.
            let soft = n.normalized() * 1.5;
            for (q, c2) in [(*c - *n - soft, Color32::TRANSPARENT), (*c - *n, Color32::from_gray((g * 1.8) as u8)), (*c - *n * 0.35, Color32::from_gray(g as u8)), (*c + *n, Color32::from_gray((g * 0.45) as u8)), (*c + *n + soft, Color32::TRANSPARENT)] { m.colored_vertex(q, c2); }
            if k > 0 { let i = k as u32 * 5; for j in 0..4 { m.add_triangle(i - 5 + j, i - 4 + j, i + j); m.add_triangle(i - 4 + j, i + 1 + j, i + j); } }
        }
        p.add(m);
        for j in 0..5 {
            let v = j as f32 / 4.0 * 1.7 - 0.85;
            for k in 0..N {
                let x = k as f32 / N as f32;
                // A pulse of light runs down every strand at its own pace.
                let pulse = (1.0 - ((x - (t * (0.05 + 0.013 * j as f32) + f * 0.37 + j as f32 * 0.21).fract() * 1.4 + 0.2).abs() * 7.0)).max(0.0);
                let l = (0.05 + 0.42 * pulse * pulse) * a * (x * std::f32::consts::PI).sin();
                let (c0, n0) = pts[k]; let (c1, n1) = pts[k + 1];
                p.line_segment([c0 + n0 * v, c1 + n1 * v], Stroke::new(1.0, fade(Color32::from_gray(200), l)));
            }
        }
        for j in 0..7 {
            let h = |k: f32| ((f * 12.99 + j as f32 * 78.23 + k * 37.7).sin() * 43758.547).fract().abs();
            let x = (h(1.0) + t * (0.014 + 0.03 * h(2.0))).fract();
            let (c, n) = at(x);
            let o = c + n * (h(3.0) * 3.4 - 1.7) + vec2(0.0, (t * (0.5 + h(4.0)) + h(5.0) * 6.0).sin() * 7.0);
            let l = a * (x * std::f32::consts::PI).sin() * (0.35 + 0.65 * (t * (0.8 + h(6.0)) + h(7.0) * 6.0).sin().max(0.0));
            let col = if j == 0 { HOT } else { Color32::WHITE };
            glow(p, o, 7.0, fade(col, l * 0.20));
            p.circle_filled(o, 0.7 + h(8.0) * 0.8, fade(col, l * 0.8));
        }
    }
}
/// Soft round light.
fn glow(p: &Painter, c: Pos2, r: f32, col: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(c, col);
    const N: u32 = 28;
    // Two rings give a rounder falloff than one straight ramp.
    for (k, a) in [(0.45, 0.32), (1.0, 0.0)] { for i in 0..N { m.colored_vertex(c + Vec2::angled(i as f32 / N as f32 * std::f32::consts::TAU) * r * k, fade(col, a)); } }
    for i in 0..N { let j = (i + 1) % N; m.add_triangle(0, 1 + i, 1 + j); m.add_triangle(1 + i, 1 + N + i, 1 + j); m.add_triangle(1 + j, 1 + N + i, 1 + N + j); }
    p.add(m);
}

pub const LOAD_TIME: f32 = 2.3;
/// `done` is real progress, 0..1. Returns true once finished.
pub fn loading(ui: &mut Ui, tex: TextureId, t: f32, done: f32, what: &str) -> bool {
    let r = ui.max_rect();
    let p = ui.painter();
    p.rect_filled(r, 0.0, BG);
    let k = (t / LOAD_TIME).min(1.0) * done;
    let out = ease((t - LOAD_TIME - 0.15) / 0.4);
    let s = r.height().min(r.width()) * 0.36 * (1.0 + out * 0.08);
    let c = r.center() - vec2(0.0, r.height() * 0.05);
    logo(p, tex, Rect::from_center_size(c, Vec2::splat(s)), ease(t / 1.5), t, fade(Color32::WHITE, 1.0 - out));
    let y = c.y + s * 0.5 + 30.0;
    let (n, cw, gap) = (32, 7.0, 3.0);
    let w = n as f32 * (cw + gap) - gap;
    let a = ease((t - 0.3) / 0.5) * (1.0 - out);
    // Progress fills cell by cell; the newest one glows.
    for i in 0..n {
        let f = (k * n as f32 - i as f32).clamp(0.0, 1.0);
        let head = f * (1.0 - ((k * n as f32 - i as f32 - 1.0) / 4.0).clamp(0.0, 1.0));
        let q = Rect::from_min_size(pos2(c.x - w / 2.0 + i as f32 * (cw + gap), y), vec2(cw, 9.0));
        p.rect_filled(q, 0.0, fade(mix(mix(RAISED, Color32::from_gray(210), f), HOT, if k < 1.0 { head } else { 0.0 }), a));
    }
    p.text(pos2(c.x - w / 2.0, y + 26.0), Align2::LEFT_CENTER, what, font(13.0), fade(DIM, a));
    p.text(pos2(c.x + w / 2.0, y + 26.0), Align2::RIGHT_CENTER, format!("{:>3.0}%", k * 100.0), mono(12.0), fade(TEXT, a));
    ui.ctx().request_repaint();
    t > LOAD_TIME + 0.55 && done >= 1.0
}

#[derive(Clone, PartialEq, Debug)]
pub enum MenuAct { New(Start), Open, Import, Recent(String), Link, Music, Quit }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Start { Cube, Empty, Sculpt, Vfx }

pub fn menu(ui: &mut Ui, tex: TextureId, t: f32, recent: &[String], music: bool) -> Option<MenuAct> {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, BG);
    ribbons(&p, r, t, ease(t / 1.4), Vec2::ZERO);
    // A phone on its side: columns like a computer, sized for thumbs.
    let side = r.height() < 480.0 && r.width() > r.height();
    let narrow = r.width() < 860.0 && !side;
    let pad = (r.width() * 0.075).clamp(24.0, 130.0);
    let short = if narrow { 0.72 } else { (r.height() / 760.0).clamp(0.62, 1.0) };
    let x = r.left() + pad;
    let mut out = None;
    // Everything arrives in a short cascade.
    let enter = |i: f32| ease((t - 0.08 - i * 0.055) / 0.55);
    let top = if narrow { r.top() + 22.0 } else { (r.center().y - 300.0 * short).max(r.top() + 4.0) };
    let ls = 150.0 * short;
    logo(&p, tex, Rect::from_min_size(pos2(x - ls * 0.11, top), Vec2::splat(ls)), ease(t / 0.9), t, fade(Color32::WHITE, ease(t / 0.5)));
    p.text(pos2(x - 3.0, top + ls + 50.0 * short), Align2::LEFT_CENTER, "Real", wide(70.0 * short), fade(Color32::WHITE, enter(1.0)));
    let mut y = top + ls + 118.0 * short;
    let rows = [(ph::PLUS, "New project", MenuAct::New(Start::Cube)), (ph::FOLDER_OPEN, "Open project", MenuAct::Open), (ph::DOWNLOAD_SIMPLE, "Import a model", MenuAct::Import), (ph::PLUGS_CONNECTED, "Connect an AI", MenuAct::Link), (ph::POWER, "Quit", MenuAct::Quit)];
    for (i, (g, s, a)) in rows.into_iter().enumerate() {
        let e = enter(2.0 + i as f32);
        if (narrow || crate::files::MOBILE) && a == MenuAct::Quit { continue; }
        let h = if narrow { 46.0 } else if side { 40.0 } else { 46.0 * short };
        let w = if narrow { r.width() - pad * 2.0 } else if side { 220.0 } else { 310.0 };
        let rc = Rect::from_min_size(pos2(x, y), vec2(w, h));
        let q = ui.interact(rc, ui.id().with(("menu", i)), Sense::click());
        q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, s));
        let c = fade(if q.hovered() || q.has_focus() { Color32::WHITE } else { Color32::from_gray(190) }, e);
        glyph(&p, rc.left_center() + vec2(11.0, 0.0), g, 21.0 * short.max(0.9), c);
        p.text(rc.left_center() + vec2(38.0, 0.0), Align2::LEFT_CENTER, s, font(19.0 * short.max(0.9)), c);
        if q.clicked() { out = Some(a); }
        if q.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        y += h + 4.0;
    }
    let room = ((r.bottom() - y - 100.0) / 2.0).min(170.0);
    if !narrow || room > 90.0 {
        let cw = (if narrow { r.width() - pad * 2.0 } else { (r.width() - pad * 2.0 - if side { 250.0 } else { 380.0 }).min(540.0) } - 14.0) / 2.0;
        let ch = if narrow { room } else { 196.0 * short };
        let cx = r.right() - pad - cw * 2.0 - 14.0;
        let mut cy = if narrow { y + 22.0 } else { top + 10.0 * short };
        p.text(pos2(cx, cy), Align2::LEFT_CENTER, "Start with", wide(13.5), fade(TEXT, enter(3.0)));
        cy += 24.0;
        let cards = [(Start::Cube, "Cube", "A block to shape"), (Start::Sculpt, "Sculpt", "A soft ball of clay"), (Start::Vfx, "VFX", "Fire, smoke and magic"), (Start::Empty, "Empty", "Nothing but the grid")];
        for (i, (st, n, d)) in cards.into_iter().enumerate() {
            let e = enter(3.5 + i as f32);
            let rc = Rect::from_min_size(pos2(cx + (i % 2) as f32 * (cw + 14.0), cy + (i / 2) as f32 * (ch + 14.0)), vec2(cw, ch));
            let q = ui.interact(rc, ui.id().with(("card", i)), Sense::click());
            q.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, n));
            let o = ease(ui.ctx().animate_bool_with_time(q.id, q.hovered() || q.has_focus(), 0.18));
            let b = rc;
            p.rect_filled(b, 6.0, fade(BG, e));
            let inside = p.with_clip_rect(b.shrink(1.0));
            art(&inside, st, b.center() - vec2(0.0, 24.0 * short), 40.0 * short, t * 0.35, e, 0.0);
            p.rect_stroke(b, 6.0, Stroke::new(1.0, fade(mix(LINE, Color32::from_gray(120), o), e)), StrokeKind::Inside);
            let mut m = Mesh::default();
            let f = Rect::from_min_max(pos2(b.left() + 2.0, b.bottom() - 66.0), b.right_bottom() - vec2(2.0, 12.0));
            for (q, a) in [(f.left_top(), 0.0), (f.right_top(), 0.0), (f.right_bottom(), 0.9), (f.left_bottom(), 0.9)] { m.colored_vertex(q, fade(BG, a * e)); }
            m.add_triangle(0, 1, 2); m.add_triangle(0, 2, 3);
            p.add(m);
            p.text(b.left_bottom() + vec2(16.0, -35.0), Align2::LEFT_CENTER, n, bold(17.0), fade(TEXT, e));
            p.text(b.left_bottom() + vec2(16.0, -16.0), Align2::LEFT_CENTER, d, font(if narrow || side { 11.5 } else { 13.0 }), fade(DIM, e));
            if q.clicked() { out = Some(MenuAct::New(st)); }
            if q.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        }
        cy += 2.0 * (ch + 14.0) + 16.0;
        if !recent.is_empty() && !narrow {
            p.text(pos2(cx, cy), Align2::LEFT_CENTER, "Recent", wide(13.5), fade(TEXT, enter(8.0)));
            cy += 18.0;
            for (i, f) in recent.iter().take(4).enumerate() {
                let rc = Rect::from_min_size(pos2(cx, cy), vec2(cw * 2.0 + 14.0, 32.0));
                if rc.bottom() > r.bottom() - 10.0 { break; }
                let q = ui.interact(rc, ui.id().with(("rec", i)), Sense::click());
                let o = ui.ctx().animate_bool_with_time(q.id, q.hovered(), 0.12);
                let e = enter(8.5 + i as f32);
                p.rect_filled(rc.expand2(vec2(10.0, 0.0)), 8.0, fade(HOVER, o * e));
                let path = std::path::Path::new(f);
                let g = p.text(rc.left_center(), Align2::LEFT_CENTER, path.file_stem().and_then(|s| s.to_str()).unwrap_or(f), font(14.0), fade(TEXT, e));
                p.with_clip_rect(rc).text(pos2(g.right() + 12.0, rc.center().y), Align2::LEFT_CENTER, path.parent().map(|p| p.display().to_string()).unwrap_or_default(), font(12.0), fade(DIM, e * 0.8));
                if q.clicked() { out = Some(MenuAct::Recent(f.clone())); }
                cy += 32.0;
            }
        }
    }
    let q = Rect::from_center_size(if side { pos2(r.right() - 28.0, r.top() + 28.0) } else { pos2(r.right() - pad.min(60.0) - 6.0, r.top() + 42.0) }, vec2(44.0, 44.0));
    let s = ui.interact(q, ui.id().with("music"), Sense::click());
    s.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, music, "Menu music"));
    glyph(&p, q.center(), if music { ph::MUSIC_NOTES } else { ph::SPEAKER_SLASH }, 22.0, fade(if s.hovered() { Color32::WHITE } else { DIM }, enter(2.0)));
    if s.on_hover_text("Menu music").clicked() { out = Some(MenuAct::Music); }
    p.text(pos2(r.right() - pad, r.bottom() - 26.0), Align2::RIGHT_CENTER, concat!("v", env!("CARGO_PKG_VERSION")), mono(11.0), fade(DIM, 0.7 * enter(9.0)));
    ui.ctx().request_repaint();
    out
}

/// Small lit solids for the cards.
fn art(p: &Painter, s: Start, c: Pos2, k: f32, t: f32, a: f32, hot: f32) {
    use crate::prims::*;
    let show = |pr: Prim, o: PrimOpts, c: Pos2, k: f32, t: f32, base: [f32; 3], wire: f32| {
        let m = build(pr, &o);
        let (sn, cs) = t.sin_cos();
        let turn = |v: glam::Vec3| glam::Vec3::new(v.x * cs - v.y * sn, v.x * sn + v.y * cs, v.z);
        let q: Vec<glam::Vec3> = m.pos.iter().map(|v| turn(*v)).collect();
        // Seen from the front and a little above.
        let flat = |v: glam::Vec3| c + vec2(v.x, -v.z * 0.93 - v.y * 0.37) * k;
        let (eye, sun) = (glam::Vec3::new(0.0, -0.93, 0.37), glam::Vec3::new(-0.55, -0.6, 0.75).normalize());
        let mut mesh = Mesh::default();
        let mut lines = vec![];
        for f in &m.faces {
            let l: Vec<glam::Vec3> = f.v.iter().map(|v| q[*v as usize]).collect();
            if l.len() < 3 { continue; }
            let n = (0..l.len()).map(|i| l[i].cross(l[(i + 1) % l.len()])).sum::<glam::Vec3>().normalize_or_zero();
            let rim = n.dot(eye);
            if rim <= 0.0 { continue; }
            let lit = 0.16 + 0.84 * n.dot(sun).max(0.0);
            // Warm light wraps the edges when the card is live.
            let edge = (1.0 - rim).powi(3) * (0.18 + hot * 0.9);
            let ch = |i: usize, h: f32| ((base[i] * lit + h * edge).min(1.0) * 255.0) as u8;
            let col = fade(Color32::from_rgb(ch(0, 1.0), ch(1, 0.55), ch(2, 0.25)), a);
            let b = mesh.vertices.len() as u32;
            for v in &l { mesh.colored_vertex(flat(*v), col); }
            for i in 2..l.len() as u32 { mesh.add_triangle(b, b + i - 1, b + i); }
            for i in 0..l.len() { lines.push([flat(l[i]), flat(l[(i + 1) % l.len()])]); }
        }
        p.add(mesh);
        for l in lines { p.line_segment(l, Stroke::new(1.0, fade(mix(Color32::WHITE, HOT, hot * 0.5), a * wire))); }
    };
    let d = |p: Prim| p.defaults();
    match s {
        Start::Cube => show(Prim::Cube, d(Prim::Cube), c, k * 0.86, t + 0.5, [0.80; 3], 0.55),
        Start::Sculpt => show(Prim::IcoSphere, PrimOpts { seg: 4, ..d(Prim::IcoSphere) }, c, k * 1.12, t, [0.80, 0.62, 0.54], 0.045),
        Start::Vfx => {
            // The real thing, drawn small.
            let mut l = vec![];
            crate::vfx::preset("Fire").unwrap().at(t as f64 * 2.9 + 2.0, glam::Vec3::ZERO, glam::Quat::IDENTITY, 1.0, &mut l);
            for q in &l { if q.look != crate::vfx::Look::Smoke { let [r, g, b, o] = q.col; let v = Color32::from_rgba_premultiplied((r * o * 110.0) as u8, (g * o * 110.0) as u8, (b * o * 110.0) as u8, 0); glow(p, c + vec2(q.pos.x, 0.75 - q.pos.z) * k * 1.05, (q.size * k * 0.85).max(1.5), fade(v, a)); } }
        }
        Start::Empty => { let n = c + vec2(0.0, k * 0.3); for (v, col) in [(glam::Vec3::X, AXIS[0]), (glam::Vec3::Y, AXIS[1]), (glam::Vec3::Z, AXIS[2])] { let (sn, cs) = (t + 0.5).sin_cos(); let v = glam::Vec3::new(v.x * cs - v.y * sn, v.x * sn + v.y * cs, v.z); let e = n + vec2(v.x, -v.z * 0.93 - v.y * 0.37) * k * 1.25; p.line_segment([n, e], Stroke::new(2.0, fade(col, a))); p.circle_filled(e, 4.0, fade(col, a)); } p.circle_filled(n, 3.0, fade(Color32::WHITE, a)); }
    }
}
