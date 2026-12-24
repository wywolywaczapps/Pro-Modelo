//! Sounds, films and reference pictures: their windows, and the slow work behind them.
use crate::{agent::{self, Done, Made}, editor::Editor, files::{self, Pick}, scene::*, clips, theme::*};
use egui::*;
use egui_phosphor::regular as ph;
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, sync::{mpsc::*, Arc}, time::Instant};

struct Job { id: Option<String>, rx: Receiver<Result<Done, String>>, at: Instant, film: bool }
#[derive(Default)]
pub struct Media {
    jobs: Vec<Job>,
    /// The last film's answer, for an AI that had to come back for it.
    late: Option<Result<(String, Option<String>), String>>,
    film: Option<(Vec<u8>, Arc<Ref>)>,
    pub film_open: bool, pub sounds_open: bool, pub hide_refs: bool,
    /// What is on the graphics chip: one picture for each reference, and which it is.
    tex: HashMap<u64, (u64, TextureHandle)>,
    ask: (f32, usize, bool),
    find: String, hits: Vec<clips::Hit>, looking: Option<Receiver<Result<Vec<clips::Hit>, String>>>, trouble: Option<String>,
}
/// An answer to send: which request, whether it worked, the words and a picture.
pub type Say = (String, bool, String, Option<String>);
const NAMES: [&str; 3] = ["wide", "tall", "square"];

fn thread<T: Send + 'static>(ctx: &Context, f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Receiver<Result<T, String>> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || { let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("That file is damaged".into())); let _ = tx.send(r); ctx.request_repaint(); });
    rx
}
impl Media {
    /// Phones lose their pictures along with the screen.
    #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
    pub fn forget(&mut self) { self.tex.clear(); }
    pub fn filming(&self) -> bool { self.jobs.iter().any(|j| j.film) }
    pub fn busy(&self) -> bool { !self.jobs.is_empty() }
    pub fn wait(&mut self, id: String, rx: Receiver<Result<Done, String>>, film: bool) { self.jobs.push(Job { id: Some(id), rx, at: Instant::now(), film }); }
    pub fn check(&mut self) -> Result<(String, Option<String>), String> {
        if let Some(r) = self.late.take() { return r; }
        if self.filming() { return Err("Still filming. Ask again with check in about 20 seconds.".into()); }
        Err("Nothing is being filmed.".into())
    }
    pub fn reference(&mut self, ctx: &Context, id: Option<String>, name: String, b: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static) {
        let rx = thread(ctx, move || { let r = agent::reference(name, b()?)?; let (t, i) = agent::show(&r, 0.0, None)?; Ok(Done { text: format!("{t} It is pinned in the studio, where the user can see it too."), image: Some(i), what: Made::Reference(r) }) });
        self.jobs.push(Job { id, rx, at: Instant::now(), film: false });
    }
    /// Takes in finished work. Answers what it can, and says so when something takes long.
    pub fn poll(&mut self, ctx: &Context, ed: &mut Editor) -> Vec<Say> {
        let mut say = vec![];
        for f in std::iter::from_fn(|| files::take(Pick::Reference)) { let n = f.file_name().unwrap_or_default().to_string_lossy().to_string(); ed.say(format!("Opening {n}")); self.reference(ctx, None, n, move || std::fs::read(&f).map_err(|e| e.to_string())); }
        for j in std::mem::take(&mut self.jobs) {
            let r = match j.rx.try_recv() { Ok(r) => r, Err(TryRecvError::Disconnected) => Err("Something went wrong while working on that".into()), Err(TryRecvError::Empty) => { let mut j = j; if j.at.elapsed().as_secs() >= 40 { if let Some(id) = j.id.take() { say.push((id, true, if j.film { "Still filming. Call record_video with check set to true in about 20 seconds to see it." } else { "Still working on it. Look again in a moment, with get_scene for a sound or see_reference for a picture." }.into(), None)); } } self.jobs.push(j); continue; } };
            let r = r.and_then(|d| match d.what { Made::Sound(a, c) => agent::sound_now(ed, &a, &c).map(|t| { if j.id.is_none() { ed.say("Sound added"); } Done { text: t, image: None, what: Made::Text } }), Made::Scene(m, a) => agent::python_now(ed, &m, &a), w => Ok(Done { what: w, ..d }) });
            if r.is_err() { ed.live.stop(); }
            match r {
                Ok(d) => {
                    match d.what {
                        Made::Text | Made::Sound(..) | Made::Scene(..) => {}
                        Made::Film(b, r) => { self.film = Some((b, Arc::new(r))); self.film_open = true; ed.say("The video is ready"); }
                        Made::Reference(mut r) => {
                            let base = r.name.clone();
                            for i in 2.. { if !ed.scene.refs.iter().any(|x| x.name == r.name) { break; } r.name = format!("{base} {i}"); }
                            ed.push("Add Reference");
                            if ed.scene.refs.len() >= 12 { ed.scene.refs.remove(0); }
                            ed.scene.refs.push(Arc::new(r)); self.hide_refs = false;
                        }
                    }
                    match j.id { Some(id) => say.push((id, true, d.text, d.image)), None if j.film => self.late = Some(Ok((d.text, d.image))), None => {} }
                }
                Err(e) => match j.id { Some(id) => say.push((id, false, e, None)), None => { if j.film { self.late = Some(Err(e.clone())); } ed.err(e); } },
            }
        }
        if self.busy() { ctx.request_repaint_after(std::time::Duration::from_millis(200)); }
        say
    }

    pub fn windows(&mut self, ctx: &Context, ed: &mut Editor, area: Rect, phone: bool) { self.references(ctx, ed, area, phone); self.film(ctx, ed, phone); self.sounds(ctx, ed); }
    fn paint(&mut self, ui: &mut Ui, r: &Arc<Ref>, key: u64, w: f32, h: f32) -> Response {
        let i = if r.every > 0.0 { ui.ctx().request_repaint_after(std::time::Duration::from_secs_f32(r.every / 2.0)); (ui.input(|i| i.time) / r.every as f64) as usize % r.frames.len() } else { 0 };
        let t = &r.frames[i];
        if self.tex.get(&key).is_none_or(|x| x.0 != t.id) {
            if let Ok(im) = image::load_from_memory(&t.bytes) {
                let im = if im.width().max(im.height()) > 1024 { im.thumbnail(1024, 1024) } else { im }.to_rgb8();
                let c = ColorImage::from_rgb([im.width() as usize, im.height() as usize], &im);
                match self.tex.get_mut(&key) { Some(x) => { x.0 = t.id; x.1.set(c, TextureOptions::LINEAR); } None => { self.tex.insert(key, (t.id, ui.ctx().load_texture("reference", c, TextureOptions::LINEAR))); } }
            }
        }
        let Some((_, x)) = self.tex.get(&key) else { return ui.label("") };
        let z = x.size_vec2();
        ui.add(Image::new((x.id(), z * (w / z.x).min(h / z.y))).corner_radius(3.0))
    }
    /// Pinned over the 3D view, to work from.
    fn references(&mut self, ctx: &Context, ed: &mut Editor, area: Rect, phone: bool) {
        if self.hide_refs { return; }
        let mut gone = None;
        for (i, r) in ed.scene.refs.clone().iter().enumerate() {
            let w = if phone { 132.0 } else { 260.0 };
            let at = area.right_top() + vec2(-10.0 - i as f32 * 18.0, (if phone { 118.0 } else { 146.0 }) + i as f32 * 34.0);
            let key = r.frames[0].id;
            Window::new(&r.name).id(Id::new(("reference", key))).title_bar(false).resizable(false).pivot(Align2::RIGHT_TOP).default_pos(at).constrain_to(area.shrink(4.0)).frame(Frame::new().fill(RAISED).stroke(Stroke::new(1.0, LINE)).corner_radius(5.0).inner_margin(5.0)).show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 3.0);
                let id = Id::new(("reference size", key));
                let k = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(1.0);
                let p = self.paint(ui, r, key, w * k, w * k * 1.2);
                let w = p.rect.width();
                ui.horizontal(|ui| {
                    ui.add_sized([(w - 80.0).max(20.0), 20.0], Label::new(RichText::new(&r.name).font(font(11.0)).color(DIM)).truncate().selectable(false));
                    if icon(ui, ph::MINUS, false, 24.0, "Smaller").clicked() { ui.data_mut(|d| d.insert_temp(id, (k / 1.3).max(0.6))); }
                    if icon(ui, ph::PLUS, false, 24.0, "Bigger").clicked() { ui.data_mut(|d| d.insert_temp(id, (k * 1.3).min(3.0))); }
                    if icon(ui, ph::X, false, 24.0, "Remove").clicked() { gone = Some(i); }
                });
            });
        }
        if let Some(i) = gone { ed.push("Remove Reference"); let r = ed.scene.refs.remove(i); self.tex.remove(&r.frames[0].id); }
    }
    /// Filming, and the finished film.
    fn film(&mut self, ctx: &Context, ed: &mut Editor, phone: bool) {
        if !self.film_open { return; }
        let mut open = true;
        let w = (ctx.screen_rect().width() - 48.0).min(if phone { 330.0 } else { 420.0 });
        Window::new(RichText::new("Video").font(bold(16.0))).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).open(&mut open).show(ctx, |ui| ScrollArea::vertical().max_height(ctx.screen_rect().height() - 110.0).show(ui, |ui| {
            ui.set_width(w);
            if let Some((b, r)) = self.film.clone().filter(|_| !self.filming()) {
                let h = (ctx.screen_rect().height() - 240.0).max(110.0);
                ui.vertical_centered(|ui| self.paint(ui, &r, 0, w, h));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if primary(ui, "Save video").clicked() {
                        let n = ed.path.as_ref().and_then(|p| p.file_stem()).map_or("Real".into(), |s| s.to_string_lossy().to_string());
                        if let Some(p) = files::target(&n, "mp4") { match std::fs::write(&p, &b) { Ok(()) => { files::written(&p); ed.say("Video saved"); } Err(e) => ed.err(format!("Couldn't save the video. {e}")) } }
                    }
                    ui.label(RichText::new(format!("{:.1} MB", b.len() as f32 / 1e6)).color(DIM));
                });
                ui.separator();
            }
            if self.filming() { ui.horizontal(|ui| { ui.spinner(); ui.label("Filming…"); }); return; }
            if self.ask.0 == 0.0 { self.ask = (if ed.scene.animated() { (ed.scene.clip.length as f32 / 60.0).min(30.0) } else { 6.0 }, 0, !ed.scene.animated()); }
            ui.horizontal(|ui| { ui.label("Length"); ui.add(DragValue::new(&mut self.ask.0).speed(0.05).range(0.5..=30.0).max_decimals(1).suffix(" s")); });
            if let Some(s) = segments(ui, "film shape", self.ask.1, &[(0, "Wide".into(), "960 x 540"), (1, "Tall".into(), "For phones"), (2, "Square".into(), "720 x 720")], 32.0) { self.ask.1 = s; }
            ui.checkbox(&mut self.ask.2, "Circle around the scene");
            ui.add_space(4.0);
            if primary(ui, "Record").clicked() {
                let a = json!({ "length": self.ask.0, "shape": NAMES[self.ask.1], "orbit": if self.ask.2 { 360 } else { 0 } });
                match agent::run(ed, "record_video", &a) { Ok(agent::Out::Later(rx)) => self.jobs.push(Job { id: None, rx, at: Instant::now(), film: true }), Err(e) => ed.err(e), _ => {} }
            }
        }));
        self.film_open = open;
    }
    fn sounds(&mut self, ctx: &Context, ed: &mut Editor) {
        if !self.sounds_open { return; }
        if let Some(r) = self.looking.as_ref().and_then(|r| r.try_recv().ok()) { self.looking = None; match r { Ok(l) => { self.trouble = l.is_empty().then(|| "Nothing free was found online. Try other words.".into()); clips::keep(&l); self.hits = l; } Err(e) => { self.hits.clear(); self.trouble = Some(e); } } }
        let mut open = true;
        let w = (ctx.screen_rect().width() - 40.0).min(380.0);
        let mut run: Option<Value> = None;
        Window::new(RichText::new("Sound effects").font(bold(16.0))).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).open(&mut open).show(ctx, |ui| ScrollArea::vertical().max_height(ctx.screen_rect().height() - 110.0).show(ui, |ui| {
            ui.set_width(w);
            if ed.scene.sounds.is_empty() { ui.add(Label::new(RichText::new("Real recordings. Search for more, or have your AI put sounds together.").color(DIM)).wrap()); }
            for s in ed.scene.sounds.clone() {
                let row = Frame::new().fill(BG).stroke(Stroke::new(1.0, LINE)).corner_radius(5.0).inner_margin(6.0).show(ui, |ui| {
                    ui.set_width(w - 12.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        if icon(ui, ph::PLAY, false, 32.0, "Play").clicked() { let t = ed.tone(&s); ed.cues.push(t); }
                        ui.add_sized([w - 156.0, 20.0], |ui: &mut Ui| ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(RichText::new(&s.name).color(Color32::WHITE)).truncate())).response);
                        if icon(ui, ph::PLUS_CIRCLE, false, 32.0, "Play it at the playhead in the animation").clicked() { let mut l = s.plays.clone(); l.push((ed.at / 6.0).round() / 10.0); run = Some(json!({ "name": s.name, "plays": l })); }
                        if icon(ui, ph::DOWNLOAD_SIMPLE, false, 32.0, "Save as WAV").clicked() { if let Some(p) = files::target(&s.name, "wav") { match std::fs::write(&p, s.wav()) { Ok(()) => { files::written(&p); ed.say("Sound saved"); } Err(e) => ed.err(format!("Couldn't save the sound. {e}")) } } }
                        if icon(ui, ph::TRASH, false, 32.0, "Remove").clicked() { run = Some(json!({ "name": s.name, "remove": true })); }
                    });
                    if !s.plays.is_empty() { ui.horizontal_wrapped(|ui| { ui.label(RichText::new("Plays at").font(font(12.0)).color(DIM)); for (i, t) in s.plays.iter().enumerate() { if ui.small_button(format!("{t:.1} s  {}", ph::X)).on_hover_text("Take out").clicked() { let mut l = s.plays.clone(); l.remove(i); run = Some(json!({ "name": s.name, "plays": l })); } } }); }
                });
                row.response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, &s.name));
            }
            ui.add_space(4.0);
            ui.separator();
            let e = ui.horizontal(|ui| {
                let e = ui.add(TextEdit::singleline(&mut self.find).hint_text("Find a recording").desired_width(w - 104.0).margin(vec2(8.0, 7.0)));
                let go = ui.add_enabled_ui(!self.find.trim().is_empty() && self.looking.is_none(), |ui| btn(ui, "Search")).inner.clicked();
                go || (e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.find.trim().is_empty())
            }).inner;
            if e && self.looking.is_none() { let q = self.find.clone(); self.looking = Some(thread(ui.ctx(), move || clips::search(&q))); }
            let mut add = |ui: &mut Ui, title: &str, about: String| {
                ui.horizontal(|ui| {
                    if icon(ui, ph::PLUS, false, 30.0, "Add and play").clicked() { let n = (1..).map(|i| if i == 1 { title.to_string() } else { format!("{title} {i}") }).find(|n| !ed.scene.sounds.iter().any(|s| s.name == *n)).unwrap(); run = Some(json!({ "name": n, "recording": title })); }
                    ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 0.0; ui.add(Label::new(RichText::new(title).color(Color32::WHITE)).truncate()); ui.add(Label::new(RichText::new(about).font(font(11.0)).color(DIM)).truncate()); });
                });
            };
            let near = clips::near(&self.find);
            let all: Vec<&clips::Entry> = if self.find.trim().is_empty() { clips::built_in().iter().collect() } else { near.iter().map(|x| x.1).collect() };
            for h in &self.hits { add(ui, &h.title, format!("{:.1} s, {}, {}", h.seconds, h.by, h.license)); }
            for e in all { add(ui, &e.name, format!("Built in, {}, {}", e.by, e.license)); }
            if self.looking.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label("Searching Wikimedia Commons…"); }); }
            if let Some(e) = &self.trouble { ui.add(Label::new(RichText::new(e).color(DIM)).wrap()); }
        }));
        if let Some(a) = run { let quiet = a.get("recording").is_none(); match agent::run(ed, "sound", &a) { Err(e) => ed.err(e), Ok(agent::Out::Later(rx)) => { ed.say("Getting the recording"); self.jobs.push(Job { id: None, rx, at: Instant::now(), film: false }); } _ => {} } if quiet { ed.cues.clear(); } }
        self.sounds_open = open;
    }
}
pub fn dropped(p: &std::path::Path) -> bool { p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "webp", "bmp", "mp4", "mov", "m4v"].contains(&e.to_lowercase().as_str())) }
pub fn pinned(p: PathBuf) { files::chosen(Pick::Reference, p); }
