#![allow(clippy::too_many_arguments, float_literal_f32_fallback)]
mod agent; mod anim; mod live; mod py; mod proportions; mod camera; mod cmds; mod csg; mod editor; mod files; mod io; mod light; mod link; mod mesh; mod modifiers; mod ops; mod panels; mod prims; mod render; mod scene; mod screens; mod sfx; mod skin; mod drive; mod motor; mod rig; mod clips; mod tex; mod forge; mod craft; mod media; mod video; #[rustfmt::skip] mod aac_tables; mod sculpt; #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))] mod soft; mod sound; mod theme; mod timeline; mod vfx; mod viewport;
#[cfg(any(target_os = "android", target_os = "ios"))]
mod mobile;

use cmds::C;
use egui::{self, *};
use egui_phosphor::regular as ph;
use editor::*;
use files::{Pick, MOBILE};
use prims::*;
use scene::{Object, Scene};
use screens::{MenuAct, Start};
use serde::{Deserialize, Serialize};
use std::{path::{Path, PathBuf}, sync::{mpsc::*, Arc, Mutex}};
use theme::*;
use sound::{Fx, Sound};

/// A song the user added. Its file sits in Real's own songs folder.
#[derive(Serialize, Deserialize, Default, Clone)]
struct Song { file: String, title: String, artist: String }

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Settings { songs: Vec<Song>, recent: Vec<String>, hide_fps: bool, mute: bool, no_music: bool, link_host: String, link_key: String, link_on: bool, /** AIs the user approved for this link. */ link_ok: Vec<String>, /** Stop when the app leaves the screen. */ link_rest: bool }
impl Settings {
    fn file() -> Option<PathBuf> { files::settings() }
    fn load() -> Self {
        let mut s: Self = Self::file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if s.link_host.trim().is_empty() { s.link_host = link::HOST.into(); }
        // A phone keeps projects in one folder, and that folder can move when the app updates.
        #[cfg(any(target_os = "android", target_os = "ios"))] { s.recent = files::projects(); }
        s
    }
    fn save(&self) {
        let Some(f) = Self::file() else { return };
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        if std::fs::write(&f, serde_json::to_vec_pretty(self).unwrap()).is_ok() {
            // It holds the private AI link, so keep it readable by this user only.
            #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)); }
        }
    }
    fn used(&mut self, p: &Path) { let s = p.display().to_string(); self.recent.retain(|r| *r != s); self.recent.insert(0, s); self.recent.truncate(8); self.save(); }
}

#[derive(PartialEq, Clone, Copy)]
enum Stage { Loading, Menu, Editor }
#[derive(Clone, PartialEq)]
enum After { Menu, Quit, New(Start), Open(PathBuf) }

/// Real frame times, measured from one drawn frame to the next.
#[derive(Default)]
struct Fps { last: Option<std::time::Instant>, dt: std::collections::VecDeque<f32>, shown: f32, at: f64 }
impl Fps {
    fn tick(&mut self, now: f64) {
        let t = std::time::Instant::now();
        if let Some(l) = self.last.replace(t) { self.dt.push_back((t - l).as_secs_f32()); }
        while self.dt.len() > 90 { self.dt.pop_front(); }
        // Refresh the number four times a second, or it is too quick to read.
        if now - self.at > 0.25 { self.at = now; let (mut n, mut s) = (0, 0.0); for d in self.dt.iter().rev() { n += 1; s += d; if s > 0.5 { break; } } if n > 0 { self.shown = s / n as f32; } }
    }
    fn draw(&self, p: &Painter, at: Pos2) {
        let ms = self.shown.max(1e-5) * 1000.0;
        p.rect_filled(Rect::from_min_size(at - vec2(8.0, 4.0), vec2(68.0, 26.0)), 5.0, Color32::from_black_alpha(190));
        let r = p.text(at, Align2::LEFT_TOP, format!("{:.0}", 1000.0 / ms), mono(15.0), if ms < 20.0 { GREEN } else if ms < 40.0 { YELLOW } else { RED });
        p.text(pos2(r.right() + 5.0, r.bottom() - 1.0), Align2::LEFT_BOTTOM, "FPS", mono(10.5), DIM);
    }
}

/// A picture an AI asked for: taken once the camera has settled.
struct Shot { id: String, at: f64, asked: bool }
/// Work done for an AI while the app is off the screen. Times are of the clock on the wall, which runs on in the phone's sleep.
#[derive(Default)]
struct Away { on: bool, /** When it left, and when it last noted that it is still alive. */ left: Option<std::time::SystemTime>, beat: Option<std::time::SystemTime>, /** The project to go back to if the phone closed the app. */ lost: Option<String>, done: usize, asked: Option<std::time::SystemTime>, seen: Option<std::time::SystemTime>, save: Option<std::time::SystemTime> }
fn passed(t: Option<std::time::SystemTime>) -> f32 { t.and_then(|t| t.elapsed().ok()).map_or(0.0, |d| d.as_secs_f32()) }
/// Seconds without a request before the app lets the phone rest.
const REST: f32 = 3600.0;
const NO: &str = "The user turned this connection down in Real. Don't try again unless they ask you to.";

struct App {
    stage: Stage,
    t0: f64,
    step: usize,
    logo: TextureHandle,
    rd: Option<Arc<Mutex<render::Renderer>>>,
    ed: Editor,
    view: viewport::View,
    panels: panels::Panels,
    side: bool,
    set: Settings,
    jobs: Vec<(String, Receiver<Result<Vec<Object>, String>>)>,
    search: Option<(String, usize)>,
    keys: bool,
    sound: Sound,
    /// What the car being driven is doing, for its sound.
    road: Option<std::sync::Arc<std::sync::Mutex<Option<motor::Now>>>>,
    link: Option<link::Link>,
    link_open: bool,
    shot: Option<Shot>,
    view_rect: Rect,
    sheet: Option<Sheet>,
    time: timeline::Timeline,
    sun_open: bool,
    media: media::Media,
    sun_drag: bool,
    find: String,
    fps: Fps,
    fx: Option<Fx>,
    add_at: Option<egui::Pos2>,
    presses: std::collections::VecDeque<(egui::Modifiers, Key)>,
    uv: bool,
    export: Option<(io::Fmt, bool, f32, u32)>,
    ask: Option<After>,
    quit_ok: bool,
    pending: Vec<PathBuf>,
    music_open: bool,
    music_err: String,
    /// The song popup: when it came up, and which start of a song it is for.
    song: (f64, u32),
    /// Back was pressed with nothing open.
    home: bool,
    /// AIs waiting for a yes or no, with when each asked, and the requests held until then.
    knocks: Vec<(String, f64)>,
    held: std::collections::VecDeque<link::Ask>,
    away: Away,
    /// The last AI turned away. It isn't asked about again for a moment.
    refused: (String, f64),
}

/// Phones get a layout made for thumbs, upright or on their side. Tablets and computers are bigger than this either way.
/// Set by the phone shells, which know the real size of the screen.
pub(crate) static PHONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn known() -> bool { PHONE.load(std::sync::atomic::Ordering::Relaxed) }
fn is_phone(ctx: &Context) -> bool { let s = ctx.screen_rect().size(); known() || s.x < 700.0 || is_side(ctx) }
/// A phone on its side. The height is less still while the keyboard is up.
fn is_side(ctx: &Context) -> bool { let s = ctx.screen_rect().size(); if known() { return s.x > s.y; } s.y < 480.0 && s.x < 980.0 && s.x > s.y && s.x > 480.0 }
#[derive(Clone, Copy, PartialEq)]
enum Sheet { Menu(&'static str), Props }
/// Every command there is, by group.
const ALL: &str = "All tools";
const GROUPS: [&str; 10] = ["Add", "Effects", "Object", "Modifiers", "Mesh", "Vertex & Edge", "Face & UV", "Select", "View", "File"];

fn starter(s: Start) -> Scene {
    let mut sc = Scene::default();
    let mut add = |p: Prim, pos: [f32; 3], size: f32, col: [f32; 3]| { let mut o = Object::new(p.name(), build(p, &PrimOpts { size: glam::Vec3::splat(size), ..p.defaults() })); o.prim = Some(p); o.pos = pos.into(); o.mats[0].color = [col[0], col[1], col[2], 1.0]; sc.objects.push(o); };
    match s {
        Start::Cube => add(Prim::Cube, [0., 0., 1.], 2.0, [0.8; 3]),
        Start::Vfx => { let mut o = Object::effect("Fire", vfx::preset("Fire").unwrap()); o.pos.z = 0.1; sc.objects.push(o); /* Glowing things need the dark to show. */ sc.sky.time = 21.0; }
        Start::Sculpt => { let mut m = build(Prim::Cube, &Prim::Cube.defaults()); for _ in 0..5 { m = modifiers::catmull_clark(&m); } let r = 1.2; m.pos.iter_mut().for_each(|p| *p = p.normalize() * r); let mut o = Object::new("Clay", m); o.pos.z = 1.2; o.mats[0].color = [0.76, 0.62, 0.55, 1.0]; sc.objects.push(o); }
        Start::Empty => {}
    }
    sc
}

impl App {
    fn look(ctx: &Context) -> TextureHandle {
        theme::install(ctx);
        let im = image::load_from_memory(include_bytes!("../assets/logo.png")).unwrap().to_rgba8();
        ctx.load_texture("logo", ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], &im), TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR })
    }
    fn new(ctx: &Context, files: Vec<PathBuf>, skip: bool) -> Self {
        let logo = Self::look(ctx);
        let set = Settings::load();
        let a = App { road: None, stage: if skip { Stage::Editor } else { Stage::Loading }, t0: -1.0, step: 0, logo, rd: None, ed: Editor::new(starter(if files.is_empty() { Start::Cube } else { Start::Empty })), view: Default::default(), panels: Default::default(), side: true, set, jobs: vec![], search: None, keys: false, sound: Sound::new(), link: None, link_open: false, shot: None, view_rect: Rect::NOTHING, sheet: None, time: Default::default(), sun_open: false, media: Default::default(), sun_drag: false, find: String::new(), fps: Default::default(), fx: Some(Fx::Boot), add_at: None, presses: Default::default(), uv: false, export: None, ask: None, quit_ok: false, pending: files, music_open: false, music_err: String::new(), song: (-99.0, 0), home: false, knocks: vec![], held: Default::default(), away: Away { lost: if MOBILE { Self::lost() } else { None }, ..Default::default() }, refused: (String::new(), -99.0) };
        a.send_songs();
        a
    }
    /// Carry on in a new drawing context.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn rebind(mut self, ctx: &Context) -> Self { self.logo = Self::look(ctx); self.rd = None; self.step = 0; self.link = None; self.shot = None; self.media.forget(); self }
    /// Whether to keep working for the AI once the app is off the screen.
    #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
    fn stays(&self) -> bool { self.set.link_on && !self.set.link_rest && self.stage != Stage::Loading }
    /// Runs a few times a second while the app is off the screen. Nothing here may touch the graphics chip. False once there is no reason to go on.
    #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
    fn work(&mut self, ctx: &Context, now: f64) -> bool {
        let t = Some(std::time::SystemTime::now());
        if !std::mem::replace(&mut self.away.on, true) { self.away = Away { on: true, left: self.away.left, asked: t, seen: t, beat: t, ..Default::default() }; }
        // The phone may have put the app to sleep anyway. The old connection is dead then, though nothing says so.
        if passed(self.away.seen) > 20.0 { self.link = None; }
        self.away.seen = t;
        if !self.stays() || passed(self.away.asked) > if self.set.link_ok.is_empty() { REST / 4.0 } else { REST } { self.link = None; return false; }
        if passed(self.away.beat) > 5.0 { self.away.beat = t; self.mark(); }
        self.ed.now = now;
        self.agent(ctx, now);
        if let Some(s) = self.shot.take() {
            for _ in 0..400 { if !self.ed.cam.tick(0.05) { break; } }
            // Left from the main menu, the 3D view has never had a size.
            let v = self.view.size;
            let a = if v.min_element() > 1.0 { (v.x / v.y).clamp(0.6, 2.4) } else { 16.0 / 9.0 };
            let i = soft::picture(&self.ed.frame(), if a > 1.0 { 960 } else { (960.0 * a) as usize }, if a > 1.0 { (960.0 / a) as usize } else { 960 });
            match agent::jpeg(&i) { Ok(b) => self.reply(&s.id, true, "The 3D view in Real.".into(), Some(b)), Err(e) => self.reply(&s.id, false, e, None) }
        }
        // The system may end the app at any time, so save soon after each change.
        if MOBILE && self.ed.dirty && self.stage == Stage::Editor && self.away.save.is_some() && passed(self.away.save) > 3.0 { self.away.save = None; self.save(false); }
        true
    }
    /// Notes what is open and that the app is still alive, to pick up from if the phone ends it.
    fn mark(&self) {
        let Some(f) = files::settings().map(|f| f.with_file_name("away.txt")) else { return };
        let p = self.ed.path.as_ref().filter(|_| self.stage == Stage::Editor).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let _ = std::fs::write(f, format!("{}\n{}\n{p}", passed(self.away.left) as u64, self.stays()));
    }
    /// Reads that note after a fresh start, once.
    fn lost() -> Option<String> {
        let f = files::settings()?.with_file_name("away.txt");
        let s = std::fs::read_to_string(&f).ok()?;
        let _ = std::fs::remove_file(f);
        let mut l = s.lines();
        let (secs, stays) = (l.next()?.parse::<u64>().ok()?, l.next()? == "true");
        files::report(&format!("Real {} was closed about {secs} s after it left the screen. Building in the background: {}", env!("CARGO_PKG_VERSION"), if stays { "on" } else { "off" }));
        Some(l.next().unwrap_or("").into())
    }
    /// Goes back to the project that was open when the phone closed the app.
    fn reopen(&mut self, now: f64) {
        let Some(n) = self.away.lost.take().filter(|n| !n.is_empty()) else { return };
        let Some(p) = self.set.recent.iter().map(PathBuf::from).find(|p| p.file_name().is_some_and(|x| *x == *n)) else { return };
        self.open(&p, now);
        if self.ed.path.is_some() { self.ed.say("Real was closed while you were away. Your project is back"); }
    }
    /// The app is on the screen again.
    fn welcome(&mut self) {
        if self.away.left.take().is_some() { if let Some(f) = files::settings() { let _ = std::fs::remove_file(f.with_file_name("away.txt")); } }
        if !std::mem::take(&mut self.away.on) { return; }
        if passed(self.away.seen) > 20.0 { self.link = None; }
        self.ed.toast.clear();
        let n = self.away.done;
        if n > 0 { self.ed.say(format!("AI made {n} change{} while you were away", if n == 1 { "" } else { "s" })); }
    }
    /// The app is leaving the screen and may never come back, so keep the work.
    #[cfg(any(target_os = "android", target_os = "ios", test))]
    fn pause(&mut self) { self.sound.music(false); self.away.left = Some(std::time::SystemTime::now()); if self.ed.modal.is_some() { self.ed.confirm(); } if !self.stays() { /* The system freezes the app next. Hanging up lets the server hold requests until it is back. */ self.link = None; } if self.ed.dirty && self.stage == Stage::Editor && self.ed.modal.is_none() { self.save(false); } self.mark(); }
    /// The phone's back button. False if there is nothing left to go back from.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn back(&mut self) -> bool {
        if std::mem::take(&mut self.music_open) { return true; }
        if self.stage != Stage::Editor { return false; }
        if self.ask.is_some() { self.ask = None; }
        else if self.export.is_some() || self.search.is_some() || self.link_open || self.keys || self.ed.modal.is_some() { return true; }
        else if self.sheet.take().is_none() { self.home = true; }
        true
    }
    fn send_songs(&self) { if let Some(d) = files::songs() { self.sound.songs(self.set.songs.iter().map(|s| d.join(&s.file)).collect()); } }
    /// Copies a song in, so it keeps playing if the original is moved.
    fn add_song(&mut self, p: &Path) {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        let Some(t) = sound::Track::open(p) else { self.music_err = format!("{name} has no sound Real can play"); return };
        let Some(d) = files::songs() else { return };
        let (stem, ext) = (p.file_stem().unwrap_or_default().to_string_lossy().to_string(), p.extension().unwrap_or_default().to_string_lossy().to_string());
        let file = (1..).map(|i| if i == 1 { name.clone() } else { format!("{stem} {i}.{ext}") }).find(|f| !d.join(f).exists()).unwrap();
        if let Err(e) = std::fs::create_dir_all(&d).and_then(|_| std::fs::copy(p, d.join(&file))) { self.music_err = format!("Couldn't keep {name}. {e}"); return; }
        self.music_err.clear();
        self.set.songs.push(Song { file, title: if t.title.is_empty() { stem.chars().take(40).collect() } else { t.title.clone() }, artist: t.artist.clone() });
        self.set.no_music = false;
        self.set.save();
        self.send_songs();
    }
    fn music_window(&mut self, ctx: &Context) {
        if !self.music_open { return; }
        let mut open = true;
        let w = (ctx.screen_rect().width() - 40.0).min(400.0);
        Window::new(RichText::new("Menu music").font(bold(16.0))).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).vscroll(is_side(ctx)).max_height(ctx.screen_rect().height() - if is_side(ctx) { 60.0 } else { 0.0 }).open(&mut open).show(ctx, |ui| {
            ui.set_width(w);
            ui.add_space(4.0);
            let mut on = !self.set.no_music;
            if ui.checkbox(&mut on, "Play music on the main menu").changed() { self.set.no_music = !on; self.set.save(); }
            ui.add_space(6.0);
            if self.set.songs.is_empty() { ui.add(Label::new(RichText::new("Playing Real's own theme. Add songs or videos from this device to hear those instead.").color(DIM)).wrap()); }
            let (mut del, mut edit) = (None, false);
            let playing = self.sound.playing().1.filter(|_| on && self.stage == Stage::Menu);
            ScrollArea::vertical().max_height((ctx.screen_rect().height() - 330.0).max(120.0)).show(ui, |ui| for (i, s) in self.set.songs.iter_mut().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(w, 78.0), Sense::hover());
                ui.painter().rect(r.shrink2(vec2(0.0, 3.0)), 5.0, BG, Stroke::new(1.0, if playing == Some(i) { DIM } else { LINE }), StrokeKind::Inside);
                glyph(ui.painter(), pos2(r.left() + 26.0, r.center().y), ph::MUSIC_NOTES, 20.0, if playing == Some(i) { Color32::WHITE } else { DIM });
                let f = |k: f32| Rect::from_min_size(pos2(r.left() + 52.0, r.top() + 9.0 + k * 31.0), vec2(w - 104.0, 28.0));
                edit |= ui.put(f(0.0), TextEdit::singleline(&mut s.title).id(Id::new(("song", &s.file))).hint_text("Song name").char_limit(80).margin(vec2(8.0, 5.0))).lost_focus();
                edit |= ui.put(f(1.0), TextEdit::singleline(&mut s.artist).id(Id::new(("artist", &s.file))).hint_text("Who made it").char_limit(80).margin(vec2(8.0, 5.0))).lost_focus();
                let q = Rect::from_center_size(pos2(r.right() - 26.0, r.center().y), vec2(40.0, 40.0));
                let b = ui.interact(q, Id::new(("unsong", &s.file)), Sense::click());
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Remove song"));
                glyph(ui.painter(), q.center(), ph::TRASH, 18.0, if b.hovered() { Color32::WHITE } else { DIM });
                if b.on_hover_text("Remove from Real").clicked() { del = Some(i); }
            });
            if !self.music_err.is_empty() { ui.add(Label::new(RichText::new(&self.music_err).color(RED)).wrap()); }
            ui.add_space(8.0);
            if primary(ui, "Add songs").clicked() { files::pick(Pick::Song); }
            ui.add_space(4.0);
            // This is Real's copy; the original stays where it was.
            if let Some(i) = del { let s = self.set.songs.remove(i); self.send_songs(); if let Some(d) = files::songs() { let _ = std::fs::remove_file(d.join(s.file)); } edit = true; }
            if edit { self.set.save(); }
        });
        self.music_open = open && !ctx.input(|i| i.key_pressed(Key::Escape));
        if !self.music_open { self.set.save(); }
    }
    /// "Now playing" slides in from the top like a phone notification whenever a song starts.
    fn song_note(&mut self, ctx: &Context, now: f64) {
        let (n, i) = self.sound.playing();
        if self.song.1 != n { self.song = (now, n); }
        if self.stage != Stage::Menu || self.music_open || !self.knocks.is_empty() { return; }
        const STAY: f32 = 5.5;
        let t = (now - self.song.0) as f32;
        if t > STAY { return; }
        let k = ease(t / 0.45) * ease((STAY - t) / 0.4);
        let theme = Song { title: "Real Theme".into(), artist: "Real".into(), ..Default::default() };
        let s = i.and_then(|i| self.set.songs.get(i)).unwrap_or(&theme);
        let scr = ctx.screen_rect();
        let size = vec2((scr.width() - 24.0).min(320.0), 56.0);
        let r = Rect::from_min_size(pos2(scr.center().x - size.x * 0.5, scr.top() + 12.0 - (1.0 - k) * 80.0), size);
        let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("song note")));
        p.rect(r, 6.0, RAISED, Stroke::new(1.0, LINE), StrokeKind::Inside);
        glyph(&p, pos2(r.left() + 26.0, r.center().y), ph::MUSIC_NOTES, 20.0, DIM);
        let line = |s: &str, f: FontId, c: Color32, y: f32| { let mut j = text::LayoutJob::simple_singleline(s.into(), f, c); j.wrap = text::TextWrapping::truncate_at_width(r.width() - 66.0); p.galley(pos2(r.left() + 50.0, y), ctx.fonts(|f| f.layout_job(j)), c); };
        line(if s.title.is_empty() { "Untitled song" } else { &s.title }, font(14.5), Color32::WHITE, r.top() + 10.0);
        line(if s.artist.is_empty() { "Unknown artist" } else { &s.artist }, font(12.5), DIM, r.top() + 30.0);
        ctx.request_repaint();
    }
    fn go(&mut self, s: Stage, now: f64) { self.stage = s; self.t0 = now; }
    fn start(&mut self, s: Start, now: f64) {
        self.ed = Editor::new(starter(s));
        self.ed.now = now;
        self.go(Stage::Editor, now);
        if s == Start::Vfx { self.ed.enter_vfx(); }
        if s == Start::Sculpt { self.ed.set_mode(Mode::Sculpt); }
        self.ed.frame_all();
    }
    fn open(&mut self, p: &Path, now: f64) {
        match Scene::load(p) {
            Ok(s) => { self.ed = Editor::new(s); self.ed.now = now; self.ed.path = Some(p.into()); self.set.used(p); self.go(Stage::Editor, now); self.ed.frame_all(); }
            Err(e) => { self.go(Stage::Editor, now); self.ed.now = now; self.ed.err(format!("Couldn't open the project. {e}")); }
        }
    }
    fn import(&mut self, p: PathBuf, ctx: &Context) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        self.jobs.push((p.file_name().unwrap_or_default().to_string_lossy().into(), rx));
        std::thread::spawn(move || { let r = std::panic::catch_unwind(|| io::import(&p)).unwrap_or_else(|_| Err("That file is damaged".into())); let _ = tx.send(r); ctx.request_repaint(); });
    }
    fn save(&mut self, ask: bool) -> bool {
        let p = match self.ed.path.clone().filter(|_| !ask) { Some(p) => p, None => { let name = self.ed.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()); match if ask { files::target(name.as_deref().unwrap_or("Untitled"), "real") } else { files::project() } { Some(p) => p, None => return false } } };
        // On a phone, "save as" hands out a copy and carries on with the original.
        if ask && MOBILE { return match self.ed.scene.save(&p) { Ok(()) => { files::written(&p); true } Err(e) => { self.ed.err(format!("Couldn't save. {e}")); false } }; }
        match self.ed.scene.save(&p) { Ok(()) => { self.ed.dirty = false; self.set.used(&p); self.ed.path = Some(p); self.ed.say("Saved"); true } Err(e) => { self.ed.err(format!("Couldn't save. {e}")); false } }
    }
    /// Leave the current scene, checking for unsaved work first.
    fn leave(&mut self, a: After, ctx: &Context, now: f64) {
        if self.ed.dirty && self.stage == Stage::Editor { self.ask = Some(a); } else { self.after(a, ctx, now); }
    }
    fn after(&mut self, a: After, ctx: &Context, now: f64) {
        match a { After::Menu => { self.ed.dirty = false; self.go(Stage::Menu, now) } After::New(s) => self.start(s, now), After::Open(p) => self.open(&p, now), After::Quit => { self.quit_ok = true; ctx.send_viewport_cmd(ViewportCommand::Close); } }
    }
    fn run(&mut self, c: C, ctx: &Context, now: f64) {
        // Picked from the full list while in another mode: go where it works first.
        let fits = cmds::table().iter().filter(|x| x.c == c).fold(0, |a, x| a | x.modes);
        if fits != 0 && fits & cmds::bit(self.ed.mode) == 0 {
            self.ed.set_mode(if fits & cmds::OBJ != 0 { Mode::Object } else if fits & cmds::EDT != 0 { Mode::Edit } else { Mode::Sculpt });
            if fits & cmds::bit(self.ed.mode) == 0 { return; }
        }
        // With keyframes picked, Delete means those.
        if self.ed.anim && c == C::Delete && !self.time.sel.is_empty() { return self.time.delete(&mut self.ed); }
        if cmds::run(&mut self.ed, c, self.view.mouse) { return; }
        match c {
            C::New => self.leave(After::New(Start::Cube), ctx, now),
            C::Open => files::pick(Pick::Open),
            C::Save => { self.save(false); } C::SaveAs => { self.save(true); }
            C::Import => files::pick(Pick::Import),
            C::Export => self.export = Some(self.export.take().unwrap_or((io::Fmt::Glb, false, 1.0, 1500))),
            C::Menu => self.leave(After::Menu, ctx, now),
            C::Search => self.search = Some(Default::default()),
            C::AddMenu => self.add_at = Some(ctx.pointer_hover_pos().unwrap_or(ctx.screen_rect().center())),
            C::Fps => { self.set.hide_fps ^= true; self.set.save(); }
            C::Sound => { self.set.mute ^= true; self.set.save(); let s = if self.set.mute { "Sounds off" } else { "Sounds on" }; self.ed.say(s); }
            C::Music => self.music_open = true,
            C::Link => self.link_open = !self.link_open,
            C::Lighting => self.sun_open = !self.sun_open,
            C::Record => { self.sheet = None; self.media.film_open ^= true; },
            C::Sfx => { self.sheet = None; self.media.sounds_open ^= true; },
            C::AddRef => files::pick(Pick::Reference),
            C::Refs => self.media.hide_refs = !self.media.hide_refs,
            C::Keys => self.keys = !self.keys,
            C::UvWin => self.uv = !self.uv,
            C::Panel => self.side = !self.side,
            _ => {}
        }
    }
    fn menu_items(&self, ui: &mut Ui, m: &str, out: &mut Option<C>) {
        ui.set_min_width(210.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let max = ui.ctx().screen_rect().height() - 90.0;
        ScrollArea::vertical().max_height(max).min_scrolled_height(max).show(ui, |ui| for x in cmds::table().iter().filter(|x| x.menu == m) {
            let en = x.modes & cmds::bit(self.ed.mode) != 0;
            let (r, s) = ui.allocate_exact_size(vec2(ui.available_width().clamp(232.0, 460.0), 28.0), if en { Sense::click() } else { Sense::hover() });
            let h = s.hovered() && en;
            if h { hilite(ui.painter(), r, 1.0); }
            let c = if !en { fade(DIM, 0.45) } else if h { Color32::WHITE } else { TEXT };
            glyph(ui.painter(), r.left_center() + vec2(17.0, 0.0), if self.live(x.c) { ph::CHECK } else { x.icon }, 16.0, if en && !h { DIM } else { c });
            ui.painter().text(r.left_center() + vec2(35.0, 0.0), Align2::LEFT_CENTER, &x.name, font(13.5), c);
            if let Some(q) = x.key { ui.painter().text(r.right_center() - vec2(9.0, 0.0), Align2::RIGHT_CENTER, ui.ctx().format_shortcut(&q), mono(10.5), fade(DIM, 0.8)); }
            s.widget_info(|| WidgetInfo::labeled(WidgetType::Button, en, &x.name));
            if s.clicked() { *out = Some(x.c); ui.close_menu(); }
        });
    }

    /// One sound per frame at most, picked from what the widgets and messages just did.
    fn sounds(&mut self, ctx: &Context, now: f64, toasts: Option<f64>) {
        use egui::output::OutputEvent as E;
        let mut f = self.fx.take();
        let mut add = |x: Fx| if f.is_none_or(|y| x > y) { f = Some(x); };
        ctx.output(|o| for e in &o.events { match e {
            E::Clicked(w) => match w.typ { WidgetType::TextEdit => add(Fx::Tick), WidgetType::Checkbox | WidgetType::RadioButton => add(Fx::Toggle), _ => add(if w.selected.is_some() { Fx::Toggle } else { Fx::Click }) },
            E::ValueChanged(w) if matches!(w.typ, WidgetType::Slider | WidgetType::DragValue) => add(Fx::Tick),
            _ => {}
        } });
        if ctx.input(|i| i.pointer.any_click()) { add(Fx::Tick); }
        if let Some(t) = self.ed.toast.last().filter(|t| Some(t.2) != toasts) { add(if t.1 { Fx::Error } else { Fx::Done }); }
        if let Some(f) = f.filter(|_| !self.set.mute) { self.sound.play(f, now); }
    }

    fn editor(&mut self, ctx: &Context, now: f64) {
        self.ed.now = now;
        if self.ed.scene.objects.iter().any(|o| o.visible && o.fx.is_some()) && self.ed.fx_play && !self.ed.anim { self.ed.fx_t += ctx.input(|i| i.stable_dt).min(0.1) as f64; ctx.request_repaint(); }
        let mut act = None;
        let typing = ctx.wants_keyboard_input();
        // Shortcuts
        if !typing && self.ed.modal.is_none() && self.search.is_none() && self.ask.is_none() && self.export.is_none() && !ctx.input(|i| i.pointer.secondary_down()) {
            let b = cmds::bit(self.ed.mode);
            // Most modifiers first, so Ctrl+Shift+Z never reads as Ctrl+Z.
            let mut l: Vec<_> = cmds::table().iter().filter(|x| x.key.is_some() && x.modes & b != 0).collect();
            l.sort_by_key(|x| { let m = x.key.unwrap().modifiers; -(m.shift as i32 + m.alt as i32 + m.command as i32) });
            // Presses are queued and run one per frame, so fast typing on a slow frame loses nothing.
            ctx.input_mut(|i| i.events.retain(|e| match e {
                egui::Event::Key { key, pressed: true, repeat, modifiers, .. } if l.iter().any(|x| { let k = x.key.unwrap(); k.logical_key == *key && modifiers.matches_exact(k.modifiers) }) => { if !repeat || modifiers.command { self.presses.push_back((*modifiers, *key)); } false }
                _ => true,
            }));
            if let Some((m, key)) = self.presses.pop_front() { act = l.iter().find(|x| { let k = x.key.unwrap(); k.logical_key == key && m.matches_exact(k.modifiers) }).map(|x| x.c); }
            if !self.presses.is_empty() { ctx.request_repaint(); }
            if act.is_none() && ctx.input(|i| i.key_pressed(Key::Delete)) { act = Some(C::Delete); }
            if act.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) { if self.ed.tool != Tool::Move { self.ed.tool = Tool::Move; } self.keys = false; }
            if self.ed.mode == Mode::Sculpt { ctx.input(|i| { if i.key_pressed(Key::OpenBracket) { self.ed.brush_r *= 0.85; } if i.key_pressed(Key::CloseBracket) { self.ed.brush_r *= 1.18; } }); }
        } else if self.ed.modal.is_some() && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Z)) { self.ed.cancel(); }
        // Egui turns these into Copy/Cut/Paste events; nothing to do with them here.

        let phone = is_phone(ctx);
        let side = is_side(ctx);
        self.view.no_stick = phone && if side { typing } else { self.sheet.is_some() };
        self.view.touch = phone || ctx.input(|i| i.any_touches());
        let small = ctx.screen_rect().width() < 900.0;
        if phone { self.phone_bars(ctx, &mut act); } else { TopBottomPanel::top("bar").exact_height(44.0).frame(egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(12, 0))).show_separator_line(false).show(ctx, |ui| {
            let full = ui.max_rect();
            ui.horizontal_centered(|ui| {
                let (r, s) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                screens::logo(ui.painter(), self.logo.id(), r.expand(5.0), 1.0, 0.0, Color32::WHITE);
                if s.on_hover_text("Main menu").clicked() { act = Some(C::Menu); }
                ui.spacing_mut().item_spacing.x = 1.0;
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                { let w = &mut ui.visuals_mut().widgets; for w in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] { w.bg_stroke = Stroke::NONE; } }
                let ed = self.ed.mode == Mode::Edit;
                let l: &[&str] = if small { &["File", "Add", "Edit"] } else if ed { &["File", "Edit", "Add", "Mesh", "Vertex & Edge", "Face & UV", "Select", "View"] } else if self.ed.vfx { &["File", "Edit", "Add", "Effects", "Object", "Select", "View"] } else { &["File", "Edit", "Add", "Object", "Modifiers", "Select", "View"] };
                for m in l { ui.menu_button(*m, |ui| self.menu_items(ui, m, &mut act)); }
                let used = ui.min_rect().right();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary(ui, "Export").clicked() { act = Some(C::Export); }
                    ui.add_space(6.0);
                    for (g, c, t) in [(ph::SIDEBAR_SIMPLE, C::Panel, "Side panel (N)"), (ph::SUN_HORIZON, C::Lighting, "Lighting"), (ph::VIDEO_CAMERA, C::Record, "Record a video"), (ph::SPEAKER_HIGH, C::Sfx, "Sound effects"), (ph::PLUGS_CONNECTED, C::Link, "Connect an AI"), (ph::MAGNIFYING_GLASS, C::Search, "Search commands (F3)"), (ph::ARROW_U_UP_RIGHT, C::Redo, "Redo"), (ph::ARROW_U_UP_LEFT, C::Undo, "Undo")] { if icon(ui, g, c == C::Link && self.link.as_ref().is_some_and(|l| l.state() == link::State::On), 32.0, t).clicked() { act = Some(c); } }
                    // Mode switch sits centred when there is room for it.
                    let w = 345.0;
                    let x = (full.center().x - w / 2.0).max(used + 14.0);
                    if x + w < ui.min_rect().left() - 6.0 {
                        ui.allocate_new_ui(UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, full.top()), vec2(w, 44.0))).layout(Layout::left_to_right(Align::Center)), |ui| self.modes(ui));
                    }
                });
            });
        });
        self.status(ctx); }
        self.ed.tick_anim(ctx.input(|i| i.stable_dt).min(0.1));
        if !(self.ed.anim && self.ed.play) && !std::mem::take(&mut self.ed.going).is_empty() { self.sound.hush(); }
        if self.ed.anim && (!phone || side || self.sheet.is_none()) && !(side && typing) { self.time.show(ctx, &mut self.ed, phone); }
        if self.ed.vfx && (!phone || self.sheet.is_none()) && !(side && typing) { self.clock(ctx, phone); }
        let edge = |m: Margin| egui::Frame::new().fill(PANEL).inner_margin(m);
        SidePanel::right("side").default_width(312.0).width_range(268.0..=460.0).frame(edge(Margin::same(12))).show_animated(ctx, self.side && !small && !phone, |ui| { if let Some(c) = self.panels.show(ui, &mut self.ed, false) { act = Some(c); } });
        if !phone { SidePanel::left("rail").exact_width(70.0).resizable(false).frame(edge(Margin { left: 5, right: 5, top: 8, bottom: 8 })).show(ctx, |ui| if let Some(c) = self.view.rail(ui, &mut self.ed, false, false) { act = Some(c); }); }
        CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(ctx, |ui| {
            let r = ui.available_rect_before_wrap();
            self.view_rect = r;
            let free = !typing && self.search.is_none();
            if let Some(c) = self.view.show(ui, &mut self.ed, &self.rd, free) { act = Some(c); }
            self.chrome(ctx, r, now);
            let p = ui.painter().with_clip_rect(r);
            if !self.set.hide_fps { self.fps.draw(&p, if phone { r.min + vec2(14.0, 12.0) } else { r.right_bottom() - vec2(74.0, 28.0) }); }
            if !phone { for (k, at, al) in [(0, r.left_top() + vec2(12.0, 12.0), Align2::LEFT_TOP), (1, r.right_top() + vec2(-12.0, 12.0), Align2::RIGHT_TOP)] {
                if k == 0 && self.ed.mode == Mode::Sculpt { continue; }
                Area::new(Id::new(("viewbar", k))).order(Order::Middle).pivot(al).fixed_pos(at).show(ctx, |ui| egui::Frame::new().fill(BG).stroke(Stroke::new(1.0, LINE)).corner_radius(6).inner_margin(3).show(ui, |ui| self.viewbar(ui, k == 1, &mut act)));
            } }
            if self.sheet.is_none() || !phone { self.panels.last_op(ctx, &mut self.ed, r); }
        });
        if let Some(p) = self.add_at {
            let r = egui::Area::new(egui::Id::new("add_at")).order(egui::Order::Foreground).fixed_pos(p).constrain(true).show(ctx, |ui| egui::Frame::popup(ui.style()).show(ui, |ui| self.menu_items(ui, "Add", &mut act)));
            if act.is_some() || r.response.clicked_elsewhere() || ctx.input(|i| i.key_pressed(Key::Escape)) { self.add_at = None; }
        }
        self.sun_window(ctx);
        self.media.windows(ctx, &mut self.ed, self.view_rect, phone);
        self.sheets(ctx, now, &mut act);
        if let Some(c) = act {
            self.fx = Some(match c { C::Search | C::AddMenu | C::Export | C::Link | C::Keys => Fx::Open, C::Tab | C::Sculpt | C::ObjMode => Fx::Toggle, _ => Fx::Click });
            self.run(c, ctx, now);
        }
    }

    /// Object, Edit, Sculpt and VFX.
    fn modes(&mut self, ui: &mut Ui) {
        let ed = &mut self.ed;
        let cur = if ed.anim { C::Anim } else if ed.vfx { C::Vfx } else { match ed.mode { Mode::Object => C::ObjMode, Mode::Edit => C::Tab, Mode::Sculpt => C::Sculpt } };
        let l = [(C::ObjMode, "Object", "Place and arrange whole objects"), (C::Tab, "Edit", "Shape points, edges and faces (Tab)"), (C::Sculpt, "Sculpt", "Push and pull like clay"), (C::Vfx, "VFX", "Fire, smoke, magic and other effects"), (C::Anim, "Animate", "Move things over time with keyframes")];
        match segments(ui, "mode", cur, &l.map(|(c, n, t)| (c, n.to_string(), t)), 34.0) {
            Some(C::ObjMode) => { ed.leave_vfx(); ed.leave_anim(); ed.set_mode(Mode::Object); }
            Some(C::Tab) => ed.set_mode(Mode::Edit),
            Some(C::Sculpt) => ed.set_mode(Mode::Sculpt),
            Some(C::Anim) => ed.enter_anim(),
            Some(_) => ed.enter_vfx(),
            None => {}
        }
    }
    fn sun_window(&mut self, ctx: &Context) {
        if !self.sun_open { return; }
        let (mut open, mut sky) = (true, self.ed.scene.sky);
        let r = self.view_rect;
        Window::new(RichText::new("Lighting").font(bold(16.0))).collapsible(false).resizable(false).pivot(Align2::RIGHT_TOP).default_pos(r.right_top() + vec2(-10.0, 10.0)).constrain_to(ctx.screen_rect().shrink(4.0)).open(&mut open).show(ctx, |ui| {
            ui.set_width(236.0);
            ui.spacing_mut().slider_width = 236.0;
            let h = sky.time.floor();
            ui.horizontal(|ui| { ui.label("Time of day"); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(format!("{:02}:{:02}", h, ((sky.time - h) * 60.0) as u32)).font(mono(12.0)).color(Color32::WHITE))); });
            ui.add(Slider::new(&mut sky.time, 0.0..=23.99).show_value(false));
            ui.horizontal(|ui| for (n, t) in [("Morning", 7.5), ("Day", 14.0), ("Sunset", 17.6), ("Night", 22.0)] { ui.spacing_mut().item_spacing.x = 4.0; if ui.small_button(n).clicked() { sky.time = t; } });
            ui.add_space(4.0);
            ui.label("Sun strength");
            ui.add(Slider::new(&mut sky.sun, 0.0..=3.0).show_value(false));
            ui.horizontal(|ui| { ui.checkbox(&mut sky.shadows, "Shadows"); ui.checkbox(&mut sky.base, "Baseplate"); });
            ui.horizontal(|ui| { if btn(ui, "Add light").clicked() { self.ed.add_lamp(light::Bulb::Point); } if btn(ui, "Add spotlight").clicked() { self.ed.add_lamp(light::Bulb::Spot); } });
        });
        self.sun_open = open;
        if sky != self.ed.scene.sky {
            // One undo step for a whole drag.
            if !std::mem::replace(&mut self.sun_drag, true) { self.ed.push("Lighting"); }
            self.ed.scene.sky = sky;
            self.ed.dirty = true;
        }
        if !ctx.input(|i| i.pointer.any_down()) { self.sun_drag = false; }
    }
    /// Play, restart and scrub the effects.
    fn clock(&mut self, ctx: &Context, phone: bool) {
        TopBottomPanel::bottom("clock").exact_height(if phone { 44.0 } else { 36.0 }).frame(egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(8, 0))).show(ctx, |ui| ui.horizontal_centered(|ui| {
            let ed = &mut self.ed;
            let z = if phone { 40.0 } else { 30.0 };
            if icon(ui, if ed.fx_play { ph::PAUSE } else { ph::PLAY }, false, z, if ed.fx_play { "Pause" } else { "Play" }).clicked() { ed.fx_play = !ed.fx_play; }
            if icon(ui, ph::SKIP_BACK, false, z, "Play from the start").clicked() { (ed.fx_t, ed.fx_play) = (0.0, true); }
            let len = ed.active().and_then(|o| o.fx.as_ref()).map_or(3.0, |e| e.length) as f64;
            let mut t = ed.fx_t % len;
            ui.spacing_mut().slider_width = (ui.available_width() - 92.0).max(60.0);
            if ui.add(Slider::new(&mut t, 0.0..=len).show_value(false)).changed() { (ed.fx_t, ed.fx_play) = (t, false); }
            ui.label(RichText::new(format!("{t:.1} / {len:.1} s")).font(mono(11.5)).color(DIM));
        }));
    }
    /// Commands as big tiles, for fingers.
    fn grid(&mut self, ui: &mut Ui, m: &str, out: &mut Option<C>) {
        let all = m == ALL;
        if all { ui.add(TextEdit::singleline(&mut self.find).hint_text("Find a tool").desired_width(f32::INFINITY).margin(vec2(10.0, 7.0))); ui.add_space(4.0); }
        let q = if all { self.find.to_lowercase() } else { String::new() };
        let w = ui.available_width();
        let n = (w / 84.0).floor().max(3.0);
        ScrollArea::vertical().id_salt(m).auto_shrink([false, false]).show(ui, |ui| for m in if all { &GROUPS[..] } else { std::slice::from_ref(&m) } { if all {
            if !cmds::table().iter().any(|x| x.menu == *m && x.name.to_lowercase().contains(&q)) { continue; }
            ui.add_space(6.0); ui.label(RichText::new(*m).font(bold(13.5)));
        } ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            let size = vec2(((w - 6.0) / n - 4.0).floor(), 74.0);
            for x in cmds::table().iter().filter(|x| x.menu == *m && !matches!(x.c, C::Keys | C::Panel | C::AddMenu | C::Search) && x.name.to_lowercase().contains(&q)) {
                let en = all || x.modes & cmds::bit(self.ed.mode) != 0;
                let (r, s) = ui.allocate_exact_size(size, if en { Sense::click() } else { Sense::hover() });
                if !ui.is_rect_visible(r) { continue; }
                let live = self.live(x.c);
                if live || s.is_pointer_button_down_on() { ui.painter().rect_filled(r.shrink(1.0), 5.0, PICK); }
                let a = if en { 1.0 } else { 0.35 };
                glyph(ui.painter(), r.center() - vec2(0.0, 11.0), x.icon, 24.0, fade(if live { Color32::WHITE } else { TEXT }, a));
                let mut j = text::LayoutJob::simple(x.name.trim_end_matches('…').into(), font(11.0), fade(if live { Color32::WHITE } else { DIM }, a), size.x - 8.0);
                j.halign = Align::Center;
                j.wrap.max_rows = 2;
                let g = ui.fonts(|f| f.layout_job(j));
                ui.painter().galley(pos2(r.center().x, r.center().y + 18.0 - g.size().y * 0.5), g, TEXT);
                s.widget_info(|| WidgetInfo::labeled(WidgetType::Button, en, &x.name));
                if s.clicked() { *out = Some(x.c); }
            }
        }); });
    }
    /// Is this toggle on?
    fn live(&self, c: C) -> bool { match c { C::Fps => !self.set.hide_fps, C::Sound => !self.set.mute, C::Music => !self.set.no_music, C::Panel => self.side, C::Refs => !self.media.hide_refs, C::Grid => self.ed.grid, C::Wire => self.ed.wire, C::Xray => self.ed.xray, C::Ortho => self.ed.cam.ortho, C::Vfx => self.ed.vfx, C::Anim => self.ed.anim, C::Base => self.ed.scene.sky.base, C::Shadows => self.ed.scene.sky.shadows, C::Lighting => self.sun_open, C::Snap => self.ed.snap, C::Prop => self.ed.prop_edit, C::ShadeW => self.ed.shading == render::Shading::Wire, C::ShadeS => self.ed.shading == render::Shading::Solid, C::ShadeM => self.ed.shading == render::Shading::Material, _ => false } }

    /// Phone chrome: modes on top; tools, five big buttons and a pull-up sheet within thumb reach.
    fn phone_bars(&mut self, ctx: &Context, act: &mut Option<C>) {
        let bar = |x: i8| egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(x, 0));
        let (side, typing) = (is_side(ctx), ctx.wants_keyboard_input());
        // On its side with the keyboard up there is barely room for the field being typed in.
        if !(side && typing) { TopBottomPanel::top("bar").exact_height(if side { 44.0 } else { 50.0 }).frame(bar(8)).show(ctx, |ui| ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (r, s) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
            screens::logo(ui.painter(), self.logo.id(), r.expand(4.0), 1.0, 0.0, Color32::WHITE);
            if s.clicked() { *act = Some(C::Menu); }
            ui.add_space(6.0);
            self.modes(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (g, c, t) in [(ph::ARROW_U_UP_RIGHT, C::Redo, "Redo"), (ph::ARROW_U_UP_LEFT, C::Undo, "Undo")] { if icon(ui, g, false, 38.0, t).clicked() { *act = Some(c); } }
                if !side { return; }
                for (g, c, t) in [(ph::EXPORT, C::Export, "Export"), (ph::DOWNLOAD_SIMPLE, C::Import, "Import"), (ph::FLOPPY_DISK, C::Save, "Save"), (ph::SUN_HORIZON, C::Lighting, "Lighting")] { if icon(ui, g, c == C::Lighting && self.sun_open, 38.0, t).clicked() { *act = Some(c); } }
                ui.add_space(6.0);
                let on = self.link.as_ref().is_some_and(|l| l.state() == link::State::On);
                if primary(ui, if on { "AI connected" } else { "Connect AI" }).clicked() { *act = Some(C::Link); }
            });
        })); }
        let (vfx, tools) = (self.ed.vfx, match self.ed.mode { Mode::Edit => "Mesh", _ => "Object" });
        let mut nav = |ui: &mut Ui| {
            let r = ui.max_rect();
            let l = [(ph::PLUS, "Add", Sheet::Menu(if vfx { "Effects" } else { "Add" })), (ph::WRENCH, "Tools", Sheet::Menu(tools)), (ph::SLIDERS_HORIZONTAL, "Properties", Sheet::Props), (ph::EYE, "View", Sheet::Menu("View")), (ph::FOLDER_OPEN, "File", Sheet::Menu("File")), (ph::SQUARES_FOUR, "All", Sheet::Menu(ALL))];
            let k = l.len() as f32;
            let z = if side { vec2(r.width(), r.height() / k) } else { vec2(r.width() / k, r.height()) };
            for (i, (g, n, s)) in l.into_iter().enumerate() {
                let q = Rect::from_min_size(r.min + if side { vec2(0.0, i as f32 * z.y) } else { vec2(i as f32 * z.x, 0.0) }, z);
                let p = ui.interact(q, ui.id().with(n), Sense::click());
                p.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, n));
                let on = self.sheet == Some(s);
                let col = if on { Color32::WHITE } else { DIM };
                glyph(ui.painter(), q.center() - vec2(0.0, 9.0), g, 22.0, col);
                ui.painter().text(q.center() + vec2(0.0, 15.0), Align2::CENTER_CENTER, n, font(11.5), col);
                if p.clicked() { self.sheet = if on { None } else { Some(s) }; }
            }
        };
        if side {
            if !typing {
                SidePanel::right("nav side").exact_width(72.0).resizable(false).frame(bar(0)).show(ctx, |ui| nav(ui));
                SidePanel::left("tools side").exact_width(70.0).resizable(false).frame(egui::Frame::new().fill(BG).inner_margin(5)).show(ctx, |ui| if let Some(c) = self.view.rail(ui, &mut self.ed, true, true) { *act = Some(c); });
            }
        } else {
            TopBottomPanel::bottom("nav").exact_height(62.0).frame(bar(0)).show(ctx, |ui| nav(ui));
            TopBottomPanel::bottom("tools").exact_height(58.0).frame(bar(4)).show(ctx, |ui| if let Some(c) = self.view.rail(ui, &mut self.ed, true, false) { *act = Some(c); });
        }
        if let Some(s) = self.sheet {
            let k = ease(since(ctx, Id::new("sheet")) / 0.2).max(0.05);
            let mut body = |ui: &mut Ui| match s {
                Sheet::Props => { ui.add_space(8.0); if let Some(c) = self.panels.show(ui, &mut self.ed, true) { *act = Some(c); } }
                Sheet::Menu(m) => {
                    let l: &[&'static str] = match (m, self.ed.mode) { (ALL, _) => &[ALL], ("File" | "Edit", _) => &["File", "Edit"], ("View" | "Select", _) => &["View", "Select"], ("Add" | "Effects", _) => &["Add", "Effects"], (_, Mode::Edit) => &["Mesh", "Vertex & Edge", "Face & UV"], _ => &["Object", "Modifiers"] };
                    ui.add_space(8.0);
                    if l.len() > 1 { let v: Vec<_> = l.iter().map(|x| (*x, *x)).collect(); if let Some(x) = tabs(ui, "sheet", m, &v) { self.sheet = Some(Sheet::Menu(x)); } ui.add_space(4.0); }
                    self.grid(ui, m, act);
                }
            };
            let full = ctx.screen_rect().size();
            if side { SidePanel::right("sheet side").exact_width((full.x * 0.42).clamp(260.0, 360.0)).resizable(false).frame(bar(12)).show(ctx, |ui| body(ui)); }
            else { TopBottomPanel::bottom("sheet").exact_height(full.y * 0.42 * k).frame(bar(12)).show(ctx, |ui| body(ui)); }
            if act.is_some() && !matches!(s, Sheet::Props | Sheet::Menu("View" | ALL)) { self.sheet = None; }
        }
    }

    /// Selection, snapping and shading options along the top of the view.
    fn viewbar(&mut self, ui: &mut Ui, right: bool, act: &mut Option<C>) {
        let ed = &mut self.ed;
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| { if !right {
            if ed.mode == Mode::Edit {
                for (m, g, t) in [(ops::SelMode::Vert, ph::DOT_OUTLINE, "Vertices (1)"), (ops::SelMode::Edge, ph::LINE_SEGMENT, "Edges (2)"), (ops::SelMode::Face, ph::CUBE_FOCUS, "Faces (3)")] { if icon(ui, g, ed.smode == m, 32.0, t).clicked() { ed.set_smode(m); } }
                ui.add(Separator::default().vertical().spacing(9.0));
            }
            if ed.mode != Mode::Sculpt {
                if icon(ui, ph::MAGNET, ed.snap, 31.0, "Snap while moving (hold Ctrl to flip)").clicked() { ed.snap = !ed.snap; }
                ui.menu_button(RichText::new(if ed.snap_vert { "Vertex".into() } else { format!("{}", ed.snap_step) }).font(mono(11.5)), |ui| {
                    ui.set_min_width(210.0);
                    ui.radio_value(&mut ed.snap_vert, false, "Snap to steps"); ui.radio_value(&mut ed.snap_vert, true, "Snap to vertices");
                    ui.horizontal(|ui| { ui.label("Step"); ui.add(DragValue::new(&mut ed.snap_step).speed(0.01).range(0.001..=100.0)); for s in [0.1, 0.25, 1.0] { if ui.small_button(format!("{s}")).clicked() { ed.snap_step = s; } } });
                }).response.on_hover_text("Snapping options");
                let n = match ed.pivot { Pivot::Median => "Middle", Pivot::Individual => "Own origin", Pivot::Cursor => "3D cursor" };
                ui.menu_button(RichText::new(format!("{}  {n}", ph::DOT_OUTLINE)), |ui| {
                    ui.set_min_width(200.0);
                    ui.label(RichText::new("Turn and scale around").color(DIM));
                    ui.radio_value(&mut ed.pivot, Pivot::Median, "Middle of selection"); ui.radio_value(&mut ed.pivot, Pivot::Individual, "Each object's origin"); ui.radio_value(&mut ed.pivot, Pivot::Cursor, "3D cursor");
                    ui.separator();
                    ui.checkbox(&mut ed.local, "Use the object's own axes");
                }).response.on_hover_text("Pivot and axes");
                if ed.mode == Mode::Edit && icon(ui, ph::WAVES, ed.prop_edit, 31.0, "Proportional editing (O). Scroll while moving to change the radius").clicked() { ed.prop_edit = !ed.prop_edit; }
            }
        } else {
                use render::Shading::*;
                for (m, g, t) in [(Wire, ph::GLOBE_SIMPLE, "Wireframe"), (Solid, ph::CIRCLE_HALF, "Solid"), (Material, ph::PALETTE, "Material")] { if icon(ui, g, ed.shading == m, 32.0, t).clicked() { ed.shading = m; } }
                ui.add(Separator::default().vertical().spacing(9.0));
                if icon(ui, ph::SCAN, ed.xray, 32.0, "X-ray (Alt Z)").clicked() { ed.xray = !ed.xray; }
                if icon(ui, ph::POLYGON, ed.wire, 32.0, "Show wires").clicked() { ed.wire = !ed.wire; }
                if icon(ui, ph::GRID_FOUR, ed.grid, 32.0, "Grid").clicked() { ed.grid = !ed.grid; }
                if icon(ui, ph::PERSPECTIVE, !ed.cam.ortho, 32.0, "Perspective (5)").clicked() { ed.cam.ortho = !ed.cam.ortho; }
                if icon(ui, ph::CORNERS_OUT, false, 32.0, "Frame selected (.)").clicked() { *act = Some(C::FrameSel); }
            }
        });
    }

    /// Bottom strip: the handiest keys for this mode, then counts.
    fn status(&self, ctx: &Context) {
        let ed = &self.ed;
        TopBottomPanel::bottom("status").exact_height(26.0).frame(egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(12, 0))).show(ctx, |ui| {
            let r = ui.max_rect();
            let p = ui.painter();
            let (v, f, t) = ed.stats();
            let k = |n: usize| if n >= 10_000 { format!("{:.1}k", n as f32 / 1000.0) } else { n.to_string() };
            let l = if ed.mode == Mode::Edit { vec![("faces", format!("{}/{}", k(ed.esel.faces().len()), k(ed.esel.f.len()))), ("vertices", format!("{}/{}", k(ed.esel.verts().len()), k(ed.esel.v.len())))] } else { vec![("triangles", k(t)), ("faces", k(f)), ("vertices", k(v))] };
            let mut x = r.right();
            for (n, v) in l { let a = p.text(pos2(x, r.center().y), Align2::RIGHT_CENTER, n, font(12.0), DIM); let b = p.text(pos2(a.left() - 6.0, r.center().y), Align2::RIGHT_CENTER, v, mono(11.5), TEXT); x = b.left() - 18.0; }
            let keys: &[(&str, &str)] = match ed.mode { _ if ed.vfx => &[("G", "Move"), ("R", "Rotate"), ("S", "Scale"), ("X", "Delete"), ("F3", "Search")], Mode::Object => &[("Shift A", "Add"), ("G", "Move"), ("R", "Rotate"), ("S", "Scale"), ("Tab", "Edit shape"), ("F3", "Search")], Mode::Edit => &[("E", "Extrude"), ("I", "Inset"), ("Ctrl B", "Bevel"), ("Ctrl R", "Loop cut"), ("K", "Knife"), ("Tab", "Done")], Mode::Sculpt => &[("Ctrl", "Push in"), ("Shift", "Smooth"), ("[ ]", "Brush size"), ("Tab", "Done")] };
            let (mut q, age) = (r.left(), since(ctx, Id::new(("keys", ed.mode as u8))));
            for (i, (a, b)) in keys.iter().enumerate() {
                let e = ease((age - i as f32 * 0.03) / 0.2);
                let g = p.layout_no_wrap(a.to_string(), mono(10.5), fade(TEXT, e));
                let h = p.layout_no_wrap(b.to_string(), font(12.0), fade(DIM, e));
                let w = g.size().x + 10.0;
                if q + w + h.size().x + 20.0 > x { break; }
                let b = Rect::from_min_size(pos2(q, r.center().y - 8.5), vec2(w, 17.0));
                p.rect_stroke(b, 1.0, Stroke::new(1.0, fade(Color32::from_rgb(58, 58, 62), e)), StrokeKind::Inside);
                p.galley(b.center() - g.size() * 0.5, g, TEXT);
                let hw = h.size().x;
                p.galley(pos2(b.right() + 6.0, r.center().y - h.size().y * 0.5), h, DIM);
                q = b.right() + hw + 22.0;
            }
        });
    }

    /// Hints, messages and progress drawn over the view.
    fn chrome(&mut self, ctx: &Context, r: Rect, now: f64) {
        let ed = &mut self.ed;
        let area = |n: &str, p: Pos2, a: Align2| Area::new(Id::new(n)).order(Order::Middle).pivot(a).fixed_pos(p).constrain_to(r);
        // Hint / live readout
        let hint = match (&ed.modal, ed.tool, ed.mode) {
            (Some(m), ..) if is_phone(ctx) => Some((if m.info.is_empty() { "Ready".into() } else { m.info.clone() }, "Drag to adjust, lift to finish. Two fingers cancel")),
            (Some(m), ..) => Some((m.info.clone(), if matches!(m.kind, ModalKind::Xform { .. }) { "X Y Z lock an axis   type a number   click to place   Esc cancels" } else { "Move the mouse or type a number   click to finish   Esc cancels" })),
            (_, Tool::LoopCut, Mode::Edit) => Some(("Loop cut".into(), "Click an edge to cut a ring across it")),
            (_, Tool::Knife, Mode::Edit) => Some(("Knife".into(), "Drag a line across the mesh. Selected faces are cut, or everything if none are")),
            (_, Tool::Measure, _) => Some(("Measure".into(), "Drag between two points")),
            _ => None,
        };
        if let Some((a, b)) = hint { area("hint", r.center_top() + vec2(0.0, 14.0), Align2::CENTER_TOP).interactable(false).show(ctx, |ui| { ui.set_max_width((r.width() - 60.0).min(520.0)); card(ui, Margin::symmetric(16, 9), |ui| ui.vertical_centered(|ui| { ui.label(RichText::new(a).font(bold(14.0))); ui.label(RichText::new(b).color(DIM).small()); })) }); }
        // Messages
        ed.toast.retain(|t| now - t.2 < if t.1 { 5.0 } else { 2.6 });
        if ed.toast.len() > 3 { let n = ed.toast.len() - 3; ed.toast.drain(..n); }
        let mut y = r.bottom() - if is_phone(ctx) && !is_side(ctx) && self.sheet.is_none() { 150.0 } else { 26.0 };
        for (s, bad, t) in ed.toast.iter().rev() {
            let (age, life) = ((now - t) as f32, if *bad { 5.0 } else { 2.6 });
            let a = ease(age / 0.22) * ((life - age) / 0.3).clamp(0.0, 1.0);
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("toast")));
            let g = p.layout(s.clone(), font(13.5), fade(TEXT, a), 420.0);
            let w = g.size().x + if *bad { 50.0 } else { 30.0 };
            let q = Rect::from_center_size(pos2(r.center().x, y - g.size().y * 0.5 + (1.0 - a) * 14.0), vec2(w, g.size().y + 16.0));
            let q = q.translate(vec2((1.0 - a) * -24.0, 0.0));
            p.add(cut(q, 9.0, fade(BG, a), Stroke::new(1.0, fade(Color32::from_rgb(64, 64, 70), a))));
            if *bad { p.text(q.left_center() + vec2(18.0, 0.0), Align2::CENTER_CENTER, ph::WARNING, font(16.0), fade(AXIS[0], a)); }
            p.galley(q.left_center() + vec2(if *bad { 34.0 } else { 15.0 }, -g.size().y * 0.5), g, Color32::BLACK);
            y -= q.height() + 8.0;
            ctx.request_repaint();
        }
        if ed.live.on() && !ed.live.title.is_empty() {
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("live")));
            let g = p.layout_no_wrap(format!("Building  {}", ed.live.title), font(13.0), TEXT);
            let n = p.layout_no_wrap(format!("{} parts", ed.live.count), font(12.0), DIM);
            let q = Rect::from_center_size(pos2(r.center().x, r.top() + 30.0), vec2(g.size().x + n.size().x + 58.0, 32.0));
            p.add(cut(q, 9.0, BG, Stroke::new(1.0, Color32::from_rgb(64, 64, 70))));
            p.circle_filled(q.left_center() + vec2(16.0, 0.0), 3.0 + (now as f32 * 6.0).sin().abs(), HOT);
            let (a, b) = (q.left_center() + vec2(28.0, -g.size().y * 0.5), q.right_center() - vec2(n.size().x + 14.0, n.size().y * 0.5));
            p.galley(a, g, TEXT);
            p.galley(b, n, DIM);
        }
        // Busy
        if let Some((n, _)) = self.jobs.first() {
            let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("busy")));
            p.rect_filled(r, 0.0, Color32::from_black_alpha(170));
            screens::logo(&p, self.logo.id(), Rect::from_center_size(r.center() - vec2(0., 20.), Vec2::splat(150.)), 0.75 + 0.25 * (now as f32 * 2.4).sin().abs(), now as f32 * 2.0, Color32::WHITE);
            p.text(r.center() + vec2(0., 76.), Align2::CENTER_CENTER, format!("Importing {n}"), font(14.0), TEXT);
            ctx.request_repaint();
        }
    }

    fn sheets(&mut self, ctx: &Context, now: f64, act: &mut Option<C>) {
        if let Some((q, i)) = &mut self.search {
            let (mut close, mut pick) = (ctx.input(|i| i.key_pressed(Key::Escape)), None);
            let b = cmds::bit(self.ed.mode);
            let w: Vec<String> = q.to_lowercase().split_whitespace().map(Into::into).collect();
            let hits: Vec<_> = cmds::table().iter().filter(|x| x.modes & b != 0 && x.c != C::Search && w.iter().all(|w| x.name.to_lowercase().contains(w) || x.menu.to_lowercase().contains(w))).collect();
            let mut hits = hits;
            hits.sort_by_key(|x| !w.first().is_some_and(|w| x.name.to_lowercase().starts_with(w.as_str())));
            ctx.input(|k| { if k.key_pressed(Key::ArrowDown) { *i += 1; } if k.key_pressed(Key::ArrowUp) { *i = i.saturating_sub(1); } });
            *i = (*i).min(hits.len().saturating_sub(1));
            let a = Area::new(Id::new("search")).order(Order::Foreground).pivot(Align2::CENTER_TOP).fixed_pos(ctx.screen_rect().center_top() + vec2(0., (ctx.screen_rect().height() * 0.13).min(110.0))).show(ctx, |ui| card(ui, 10, |ui| {
                ui.set_width((ctx.screen_rect().width() - 40.0).min(440.0));
                let e = ui.add(TextEdit::singleline(q).hint_text("Search commands").font(font(17.0)).desired_width(f32::INFINITY).margin(vec2(10., 9.)));
                e.request_focus();
                if e.changed() { *i = 0; }
                if ui.input(|i| i.key_pressed(Key::Enter)) { pick = hits.get(*i).map(|h| h.c); }
                ScrollArea::vertical().max_height((ctx.screen_rect().height() * 0.87 - 90.0).clamp(60.0, 330.0)).show(ui, |ui| for (n, h) in hits.iter().enumerate() {
                    let (r, s) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                    let on = n == *i;
                    if s.hovered() { ui.painter().rect_filled(r, 0.0, RAISED); }
                    if on { hilite(ui.painter(), r, 1.0); }
                    if on && ui.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp)) { s.scroll_to_me(None); }
                    let c = if on { Color32::WHITE } else { TEXT };
                    glyph(ui.painter(), r.left_center() + vec2(18., 0.), h.icon, 16., DIM);
                    ui.painter().text(r.left_center() + vec2(38., 0.), Align2::LEFT_CENTER, &h.name, font(14.), c);
                    ui.painter().text(r.right_center() - vec2(10., 0.), Align2::RIGHT_CENTER, h.key.map(|k| ctx.format_shortcut(&k)).unwrap_or(h.menu.into()), mono(10.5), DIM);
                    if s.clicked() { pick = Some(h.c); }
                });
                if hits.is_empty() { ui.add_space(8.0); ui.label(RichText::new("No command by that name").color(DIM)); }
            }));
            if a.response.clicked_elsewhere() && !q.is_empty() { close = true; }
            if pick.is_some() { *act = pick; close = true; }
            if close { self.search = None; }
        }
        let win = |t: &str| Window::new(RichText::new(t).font(bold(16.0))).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).vscroll(is_side(ctx)).max_height(ctx.screen_rect().height() - if is_side(ctx) { 60.0 } else { 0.0 });
        if self.keys {
            let mut open = true;
            win("Keyboard shortcuts").open(&mut open).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 40.0).min(560.0));
                ScrollArea::vertical().max_height(ctx.screen_rect().height() * 0.65).show(ui, |ui| {
                    let mut seen = std::collections::HashSet::new();
                    for m in ["Object", "Mesh", "Vertex & Edge", "Face & UV", "Select", "View", "File", "Edit"] {
                        ui.add_space(8.0); ui.label(RichText::new(m).font(bold(14.0)));
                        Grid::new(m).num_columns(4).spacing([18.0, 6.0]).show(ui, |ui| { let l: Vec<_> = cmds::table().iter().filter(|x| x.menu == m && x.key.is_some() && seen.insert(format!("{}{:?}", x.name, x.menu))).collect(); for c in l.chunks(2) { for x in c { ui.add_sized([92.0, 18.0], Label::new(RichText::new(ctx.format_shortcut(&x.key.unwrap())).color(Color32::WHITE))); ui.add_sized([160.0, 18.0], |ui: &mut Ui| ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.label(RichText::new(&x.name).color(DIM))).response); } ui.end_row(); } });
                    }
                    ui.add_space(8.0); ui.label(RichText::new("Moving around").font(bold(14.0)));
                    for s in ["Joystick, or arrow keys and Page Up / Down: move", "Drag empty space: look around. Two fingers: pan and zoom", "Right-drag: look like a first-person game, with W A S D Q E to fly", "Middle-drag: orbit, with Shift to pan. Scroll: zoom", "Alt-click or double-click an edge: select its whole loop"] { ui.label(RichText::new(s).color(DIM)); }
                });
            });
            self.keys = open;
        }
        if self.uv {
            let mut open = true;
            Window::new("UV layout").open(&mut open).default_size([320.0, 350.0]).default_pos(ctx.screen_rect().right_bottom() - vec2(680., 430.)).show(ctx, |ui| {
                let s = ui.available_width().min(ui.available_height()).max(200.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(s), Sense::hover());
                let p = ui.painter().with_clip_rect(r);
                p.rect_filled(r, 4.0, Color32::BLACK);
                for i in 0..=8 { let k = i as f32 / 8.0 * s; let c = Stroke::new(1.0, Color32::from_gray(if i % 4 == 0 { 50 } else { 24 })); p.line_segment([r.min + vec2(k, 0.), r.min + vec2(k, s)], c); p.line_segment([r.min + vec2(0., k), r.min + vec2(s, k)], c); }
                if let Some(o) = self.ed.active() { for (i, f) in o.mesh.faces.iter().enumerate().take(20_000) { let on = self.ed.mode == Mode::Edit && self.ed.esel.f.get(i) == Some(&true); if self.ed.mode == Mode::Edit && !on { continue; } p.add(Shape::closed_line(f.uv.iter().map(|u| r.min + vec2(u.x, 1.0 - u.y) * s).collect(), Stroke::new(1.0, if on { HOT } else { Color32::from_gray(190) }))); } }
            });
            self.uv = open;
        }
        if let Some((mut f, mut only, mut k, mut tris)) = self.export.take() {
            let (mut open, mut go) = (true, false);
            let any = !self.ed.sel.is_empty();
            win("Export").open(&mut open).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 40.0).min(430.0));
                ui.add_space(4.0);
                if let Some(x) = segments(ui, "fmt", f, &io::Fmt::ALL.into_iter().chain(self.ed.scene.car.is_some().then_some(io::Fmt::Luau)).map(|f| (f, f.ext().to_uppercase(), "")).collect::<Vec<_>>(), 34.0) { f = x; }
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(f.about()).color(DIM)).wrap());
                ui.add_space(6.0);
                ui.add_enabled(any, Checkbox::new(&mut only, "Selected objects only"));
                ui.horizontal(|ui| { ui.label("Scale"); ui.add(DragValue::new(&mut k).speed(0.01).range(0.0001..=10000.0)); });
                if matches!(f, io::Fmt::Rbxm | io::Fmt::Rbxmx) {
                    ui.horizontal(|ui| { ui.label("Max triangles per object"); ui.add(DragValue::new(&mut tris).speed(10).range(50..=20000)); });
                    ui.add(Label::new(RichText::new("Roblox files can't hold custom meshes, so edited shapes are rebuilt from wedges. For real meshes, export GLB and bring it in with Studio's 3D importer.").color(DIM)).wrap());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| if primary(ui, "Choose where to save").clicked() { go = true; });
            });
            if ctx.input(|i| i.key_pressed(Key::Escape)) { open = false; }
            if open { self.export = Some((f, only, k, tris)); }
            if go {
                let name = self.ed.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or("model".into());
                if let Some(p) = files::target(&name, f.ext()) {
                    match io::export(&self.ed.scene, &p, f, &io::ExportOpts { only: (only && any).then(|| self.ed.sel.clone()), scale: k, max_tris: tris as usize }) { Ok(s) => { files::written(&p); self.export = None; self.ed.say(format!("Exported {s}")); } Err(e) => self.ed.err(format!("Export failed. {e}")) }
                }
            }
        }
        if let Some(a) = self.ask.clone() {
            let mut done = None;
            win("Save your changes?").show(ctx, |ui| {
                ui.set_width(330.0);
                ui.label(RichText::new("This project has changes that aren't saved yet.").color(DIM));
                ui.add_space(8.0);
                ui.horizontal(|ui| { if primary(ui, "Save").clicked() { done = Some(1); } if btn(ui, "Don't save").clicked() { done = Some(2); } if btn(ui, "Cancel").clicked() { done = Some(0); } });
            });
            match done { Some(0) => self.ask = None, Some(1) => if self.save(false) { self.ask = None; self.after(a, ctx, now); }, Some(_) => { self.ask = None; self.after(a, ctx, now); } None => {} }
        }
    }

    /// Is the user looking at the scene?
    fn watching(&self) -> bool { self.stage == Stage::Editor && !self.away.on && !self.ed.anim }
    /// Requests from ChatGPT, Claude, Gemini or any other AI, relayed by the user's Cloudflare Worker.
    fn agent(&mut self, ctx: &Context, now: f64) {
        if self.set.link_on && self.link.is_none() && !self.set.link_host.is_empty() { self.link = Some(link::Link::start(&self.set.link_host, &self.set.link_key, ctx.clone())); }
        if !self.set.link_on { self.link = None; self.knocks.clear(); self.held.clear(); }
        if self.stage == Stage::Loading { return; }
        while let Some(q) = self.link.as_ref().and_then(|l| l.next()) {
            if !self.set.link_ok.contains(&q.from) && self.refused.0 == q.from && now - self.refused.1 < 20.0 { self.reply(&q.id, false, NO.into(), None); continue; }
            if !self.set.link_ok.contains(&q.from) && !self.knocks.iter().any(|k| k.0 == q.from) { self.knocks.truncate(4); self.knocks.push((q.from.clone(), now)); self.sound.play(Fx::Open, now); }
            self.away.asked = Some(std::time::SystemTime::now());
            if q.tool != "connect" { self.held.push_back(q); }
        }
        // Nothing an AI asks for runs before the user says yes to it.
        for q in std::mem::take(&mut self.held) {
            if !self.set.link_ok.contains(&q.from) {
                if q.at.elapsed().as_secs() < 24 { self.held.push_back(q); ctx.request_repaint_after(std::time::Duration::from_secs(1)); }
                else { self.reply(&q.id, false, "Real is asking the user to approve this connection. Ask them to tap Approve in Real, then try again. Nothing was changed.".into(), None); }
                continue;
            }
            if self.stage == Stage::Menu { self.start(Start::Empty, now); }
            if q.tool == "record_video" && q.args["check"] == true { match self.media.check() { Ok((t, i)) => self.reply(&q.id, true, t, i), Err(e) => self.reply(&q.id, false, e, None) } continue; }
            if q.tool == "record_video" && self.media.filming() { self.reply(&q.id, false, "Another video is being filmed. Call again with check set to true to see it.".into(), None); continue; }
            if q.tool == "add_reference" && (!q.blob.is_empty() || q.args["data"].is_string()) {
                let name = q.args["name"].as_str().unwrap_or("Reference").chars().filter(|c| !c.is_control()).take(60).collect();
                let (b, d) = (q.blob, q.args["data"].as_str().map(String::from));
                self.media.reference(ctx, Some(q.id), name, move || if b.is_empty() { use base64::Engine; let d = d.unwrap_or_default(); base64::engine::general_purpose::STANDARD.decode(d.rsplit(',').next().unwrap_or("").trim()).map_err(|_| "data must be the file in base64".into()) } else { Ok(b) });
                continue;
            }
            let had = self.ed.have();
            let r = if self.ed.modal.is_some() { Err("The user is in the middle of a move. Try again in a moment.".into()) } else { agent::run(&mut self.ed, &q.tool, &q.args) };
            match r {
                Ok(out @ (agent::Out::Text(_) | agent::Out::Pic(..))) => {
                    let (s, i) = match out { agent::Out::Pic(s, i) => (s, Some(i)), agent::Out::Text(s) => (s, None), _ => unreachable!() };
                    if !["get_scene", "check_model", "library", "look_around", "see_reference", "proportions", "blueprint", "find_sounds"].contains(&q.tool.as_str()) { self.away.done += 1; self.away.save = Some(std::time::SystemTime::now()); }
                    if self.watching() && (q.tool == "build" || q.tool == "script") { self.ed.reveal(&had); }
                    if q.tool == "build" || q.tool == "script" || q.tool == "python" { self.ed.say("AI changed the scene"); }
                    self.reply(&q.id, true, s, i);
                }
                Ok(agent::Out::Shot) if self.shot.is_none() => self.shot = Some(Shot { id: q.id, at: now + 0.7, asked: false }),
                Ok(agent::Out::Shot) => self.reply(&q.id, false, "Another picture is being taken. Try again.".into(), None),
                Ok(agent::Out::Later(rx)) => self.media.wait(q.id, rx, true),
                Err(e) => self.reply(&q.id, false, e, None),
            }
        }
        let on = self.watching();
        live::ON.store(on, std::sync::atomic::Ordering::Relaxed);
        if !on && self.ed.live.on() { self.ed.live.stop(); }
        for (id, ok, t, i) in self.media.poll(ctx, &mut self.ed) { self.reply(&id, ok, t, i); }
        if on && self.ed.live.tick(now) { self.ed.keep_up(); }
        if self.ed.live.on() { ctx.request_repaint(); } else if on && self.media.busy() { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }
        match (&mut self.ed.ride, &self.road, self.set.mute || self.away.on) {
            (Some(r), Some(d), false) => { let mut g = d.lock().unwrap(); let had = g.map_or(0.0, |n| n.knock); let mut n = r.sim.sound(); n.knock = n.knock.max(had); *g = Some(n); }
            (Some(r), None, false) => { let d = std::sync::Arc::new(std::sync::Mutex::new(Some(r.sim.sound()))); self.sound.drive(d.clone()); self.road = Some(d); }
            (_, Some(d), _) => { *d.lock().unwrap() = None; self.road = None; }
            _ => {}
        }
        for c in std::mem::take(&mut self.ed.cues) { if !self.set.mute && !self.away.on { self.sound.tone(c); } }
        let Some(s) = &mut self.shot else { return };
        if !s.asked && now >= s.at { s.asked = true; s.at = now; ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default())); }
        let img = ctx.input(|i| i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        let id = s.id.clone();
        if let Some(i) = img.filter(|_| s.asked) {
            let i = i.region(&self.view_rect, Some(ctx.pixels_per_point()));
            let r = agent::jpeg(&i);
            self.shot = None;
            match r { Ok(b) => self.reply(&id, true, "The 3D view in Real.".into(), Some(b)), Err(e) => self.reply(&id, false, e, None) }
        } else if s.asked && now - s.at > 10.0 { self.shot = None; self.reply(&id, false, "Couldn't take a picture of the view.".into(), None); }
        ctx.request_repaint();
    }
    /// Asks about an AI that wants in, as a notification at the top of any screen.
    fn knock(&mut self, ctx: &Context, now: f64) {
        let Some((who, at)) = self.knocks.first().cloned() else { return };
        let k = ease((now - at) as f32 / 0.35);
        if k < 1.0 { ctx.request_repaint(); }
        let w = (ctx.screen_rect().width() - 24.0).min(360.0);
        let mut yes = None;
        Area::new(Id::new("knock")).order(Order::Foreground).anchor(Align2::CENTER_TOP, vec2(0.0, 12.0 - (1.0 - k) * 140.0)).show(ctx, |ui| {
            Frame::new().fill(RAISED).stroke(Stroke::new(1.0, LINE)).corner_radius(6.0).inner_margin(14.0).show(ui, |ui| {
                ui.set_width(w - 28.0);
                ui.label(RichText::new(format!("{who} wants to connect")).font(bold(16.0)).color(Color32::WHITE));
                ui.add(Label::new(RichText::new("It will be able to see and change your open project.").color(DIM)).wrap());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if primary(ui, "Approve").clicked() { yes = Some(true); }
                    if btn(ui, "Cancel").clicked() { yes = Some(false); }
                });
            });
        });
        let Some(yes) = yes else { return };
        self.knocks.remove(0);
        if let Some(n) = self.knocks.first_mut() { n.1 = now; }
        if yes { self.ed.say(format!("{who} connected")); self.set.link_ok.push(who); self.set.save(); }
        else {
            for q in std::mem::take(&mut self.held) { if q.from == who { self.reply(&q.id, false, NO.into(), None); } else { self.held.push_back(q); } }
            self.refused = (who, now);
        }
        ctx.request_repaint();
    }
    fn reply(&self, id: &str, ok: bool, text: String, image: Option<String>) { if let Some(l) = &self.link { l.reply(serde_json::json!({ "id": id, "ok": ok, "text": text, "image": image }).to_string()); } }

    fn link_window(&mut self, ctx: &Context) {
        if !self.link_open { return; }
        let mut open = true;
        if self.set.link_key.is_empty() { self.set.link_key = link::new_key(); }
        Window::new(RichText::new("Connect an AI").font(bold(16.0))).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, Vec2::ZERO).vscroll(is_side(ctx)).max_height(ctx.screen_rect().height() - if is_side(ctx) { 60.0 } else { 0.0 }).open(&mut open).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 40.0).min(460.0));
            ui.add_space(4.0);
            for (n, s) in ["Tap Copy link.", "In ChatGPT, Claude or Gemini, open the settings, find Connectors or Apps, and add a custom one. Paste the link there.", if MOBILE { "Ask the AI to connect, then come back here and tap Approve." } else { "Ask the AI to build something." }, if MOBILE && !self.set.link_rest { "Ask it to build. You can leave Real, and it keeps building in the background." } else if MOBILE { "Ask it to build, then switch back here right away." } else { "Tap Approve when Real asks." }].iter().enumerate() {
                ui.horizontal_top(|ui| { ui.label(RichText::new(format!("{}", n + 1)).font(bold(14.0)).color(Color32::WHITE)); ui.add(Label::new(RichText::new(*s).color(DIM)).wrap()); });
            }
            ui.add_space(10.0);
            let base = link::base(&self.set.link_host);
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(base.is_ok(), |ui| primary(ui, "Copy link")).inner.clicked() { if let Ok(b) = &base { ctx.copy_text(format!("{}/mcp/{}", b.replacen("ws", "http", 1), self.set.link_key)); self.set.link_on = true; self.set.save(); self.ed.say("Link copied"); } }
                if btn(ui, "New link").on_hover_text("The old link stops working").clicked() { self.set.link_key = link::new_key(); self.set.link_ok.clear(); self.knocks.clear(); self.held.clear(); self.link = None; self.set.save(); self.ed.say("New link made. The old one no longer works"); }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if self.set.link_on { if btn(ui, "Disconnect").clicked() { self.set.link_on = false; self.set.save(); } } else if ui.add_enabled_ui(base.is_ok(), |ui| btn(ui, "Connect")).inner.clicked() { self.set.link_on = true; self.link = None; self.set.save(); }
                let (c, s) = match (self.set.link_on, self.link.as_ref().map(|l| l.state())) { (false, _) => (DIM, match &base { Err(e) => e.clone(), _ => "Off".into() }), (_, Some(link::State::On)) => (AXIS[1], "Online".into()), (_, Some(link::State::Failed(e))) => (HOT, e), _ => (DIM, "Connecting".into()) };
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, c);
                ui.add(Label::new(s).wrap());
            });
            if MOBILE {
                let mut on = !self.set.link_rest;
                if ui.checkbox(&mut on, "Build in the background").changed() { self.set.link_rest = !on; self.set.save(); }
                ui.add(Label::new(RichText::new("Uses some battery. Stops after an hour without a request.").color(DIM)).wrap());
            }
            if MOBILE { if let Some(r) = files::settings().and_then(|f| std::fs::read_to_string(f.with_file_name("report.txt")).ok()) { if btn(ui, "Copy problem report").clicked() { ctx.copy_text(r); self.ed.say("Report copied"); } } }
            if !self.set.link_ok.is_empty() {
                ui.add_space(8.0);
                ui.separator();
                ui.label("Approved");
                let mut del = None;
                for (i, n) in self.set.link_ok.iter().enumerate() { ui.push_id(i, |ui| ui.horizontal(|ui| { if btn(ui, "Remove").clicked() { del = Some(i); } ui.label(n); })); }
                if let Some(i) = del { self.set.link_ok.remove(i); self.set.save(); }
            }
            ui.add_space(8.0);
            ui.separator();
            ui.label("Server");
            let e = ui.add_enabled(!self.set.link_on, TextEdit::singleline(&mut self.set.link_host).hint_text(link::HOST).desired_width(f32::INFINITY).margin(vec2(8.0, 6.0)));
            if e.lost_focus() { if self.set.link_host.trim().is_empty() { self.set.link_host = link::HOST.into(); } self.set.save(); }
            ui.add(Label::new(RichText::new("Keep your link private.").color(DIM)).wrap());
            ui.add_space(4.0);
        });
        self.link_open = open && !ctx.input(|i| i.key_pressed(Key::Escape));
    }
}

impl App {
    /// Tab switches modes in the editor, so take it before egui also moves focus into a text box.
    fn keys(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        if self.stage != Stage::Editor || ctx.wants_keyboard_input() || self.ed.modal.is_some() || self.search.is_some() || self.ask.is_some() || self.export.is_some() { return; }
        raw.events.retain(|e| match e {
            egui::Event::Key { key: Key::Tab, pressed, repeat, modifiers, .. } => { if *pressed && !repeat { self.presses.push_back((*modifiers, Key::Tab)); } false }
            _ => true,
        });
    }
    fn frame(&mut self, ctx: &Context, gl: &Arc<egui_glow::glow::Context>) {
        let now = ctx.input(|i| i.time);
        if self.t0 < 0.0 { self.t0 = now; }
        self.welcome();
        self.fps.tick(now);
        // A live counter needs live frames; let the machine rest when the window is in the background.
        if self.stage == Stage::Editor && !self.set.hide_fps && ctx.input(|i| i.focused) { ctx.request_repaint(); }
        let toasts = self.ed.toast.last().map(|t| t.2);
        let t = (now - self.t0) as f32;
        // The renderer compiles behind the loading screen, once its first frames are up.
        if self.rd.is_none() && self.step < 1000 && (self.stage != Stage::Loading || self.step > 2) {
            match render::Renderer::new(gl) { Ok(r) => self.rd = Some(Arc::new(Mutex::new(r))), Err(e) => { eprintln!("Graphics setup failed: {e}"); self.ed.now = now; self.ed.err("The 3D view needs OpenGL 3.3. Update your graphics driver."); self.step = 1000; } }
        }
        self.step += 1;
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_ok && self.ed.dirty && self.stage == Stage::Editor { ctx.send_viewport_cmd(ViewportCommand::CancelClose); self.ask = Some(After::Quit); }
        let title = format!("{}{} - Real", if self.ed.dirty { "• " } else { "" }, self.ed.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or("Untitled".into()));
        if ctx.input(|i| i.viewport().title.as_deref() != Some(&title)) && self.stage == Stage::Editor { ctx.send_viewport_cmd(ViewportCommand::Title(title)); }
        if std::mem::take(&mut self.home) { self.leave(After::Menu, ctx, now); }
        for k in [Pick::Open, Pick::Import] { while let Some(p) = files::take(k) { self.pending.push(p); } }
        for p in ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>()) { if media::dropped(&p) { media::pinned(p) } else { self.pending.push(p) } }
        if self.stage != Stage::Loading { for p in std::mem::take(&mut self.pending) { if p.extension().is_some_and(|e| files::SONGS.iter().any(|s| e.eq_ignore_ascii_case(s))) { self.add_song(&p); self.music_open = true; } else if p.extension().is_some_and(|e| e == "real") { self.leave(After::Open(p), ctx, now); } else { if self.stage != Stage::Editor { self.start(Start::Empty, now); } self.import(p, ctx); } } }
        let mut done = vec![];
        self.jobs.retain(|(n, r)| match r.try_recv() { Ok(x) => { done.push((n.clone(), x)); false } Err(TryRecvError::Empty) => true, Err(_) => false });
        for (n, r) in done { match r { Ok(o) => { let c = o.len(); self.ed.insert(o, &format!("Import {n}"), None); self.ed.say(format!("Imported {c} object{}", if c == 1 { "" } else { "s" })); } Err(e) => self.ed.err(format!("Couldn't import {n}. {e}")) } }
        while let Some(p) = files::take(Pick::Song) { self.add_song(&p); }
        let full = CentralPanel::default().frame(egui::Frame::new().fill(BG));
        match self.stage {
            Stage::Loading => {
                let ready = self.rd.is_some() || self.step >= 1000;
                let skip = t > 0.4 && ready && ctx.input(|i| i.pointer.any_pressed() || i.key_pressed(Key::Escape) || i.key_pressed(Key::Space));
                let what = if !ready { "Preparing graphics" } else if t < screens::LOAD_TIME { "Setting up your workspace" } else { "Ready" };
                let mut fin = false;
                full.show(ctx, |ui| fin = screens::loading(ui, self.logo.id(), t, if ready { 1.0 } else { 0.4 }, what));
                if fin || skip {
                    self.go(Stage::Menu, now);
                    self.reopen(now);
                }
            }
            Stage::Menu => {
                let mut a = None;
                full.show(ctx, |ui| a = screens::menu(ui, self.logo.id(), t, &self.set.recent, !self.set.no_music));
                match a {
                    Some(MenuAct::New(s)) => self.start(s, now),
                    Some(MenuAct::Open) => self.run(C::Open, ctx, now),
                    Some(MenuAct::Import) => self.run(C::Import, ctx, now),
                    Some(MenuAct::Recent(p)) => self.open(Path::new(&p), now),
                    Some(MenuAct::Link) => self.link_open = true,
                    Some(MenuAct::Music) => self.music_open ^= true,
                    Some(MenuAct::Quit) => self.after(After::Quit, ctx, now),
                    None => {}
                }
            }
            Stage::Editor => {
                self.editor(ctx, now);
                // Fade in from black
                let a = 1.0 - ease(t / 0.45);
                if a > 0.0 { ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("fade"))).rect_filled(ctx.screen_rect(), 0.0, Color32::from_black_alpha((a * 255.0) as u8)); ctx.request_repaint(); }
            }
        }
        self.agent(ctx, now);
        if self.stage == Stage::Editor { self.link_window(ctx); }
        if self.stage != Stage::Loading { self.knock(ctx, now); }
        self.sound.music(self.stage == Stage::Menu && !self.set.no_music && ctx.input(|i| i.focused));
        if self.stage != Stage::Loading { self.music_window(ctx); self.song_note(ctx, now); }
        self.sounds(ctx, now, toasts);
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const HELP: &str = "Real - 3D building and modeling

  real [files...]                 open a .real project or import models
  real --convert <in> <out>       convert between formats without a window
  real --skip-intro               go straight to the editor

Reads:  glb gltf fbx obj stl rbxm rbxmx real
Writes: glb fbx obj stl rbxm rbxmx real";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
struct Desk(App);
#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl eframe::App for Desk {
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) { self.0.keys(ctx, raw); }
    fn clear_color(&self, _: &Visuals) -> [f32; 4] { [0.0, 0.0, 0.0, 1.0] }
    fn update(&mut self, ctx: &Context, fr: &mut eframe::Frame) { if let Some(gl) = fr.gl() { self.0.frame(ctx, gl); } }
}
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn desktop() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help" | "-h") => { println!("{HELP}"); return Ok(()); }
        Some("--convert") => {
            let r = (|| -> Result<String, String> {
                let (a, b) = (args.get(1).ok_or(HELP)?, args.get(2).ok_or(HELP)?);
                let s = Scene { objects: io::import(Path::new(a))?, ..Default::default() };
                let e = Path::new(b).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                if e == "real" { s.save(Path::new(b))?; return Ok(format!("{} objects", s.objects.len())); }
                io::export(&s, Path::new(b), io::Fmt::ALL.into_iter().find(|f| f.ext() == e).ok_or(format!("Can't write .{e}"))?, &Default::default())
            })();
            match r { Ok(s) => println!("Wrote {s}"), Err(e) => { eprintln!("{e}"); std::process::exit(1); } }
            return Ok(());
        }
        _ => {}
    }
    let skip = args.iter().any(|a| a == "--skip-intro");
    // The phone layout in a phone-sized window, for working on it from a computer.
    if args.iter().any(|a| a == "--phone") { PHONE.store(true, std::sync::atomic::Ordering::Relaxed); }
    let size = if args.iter().any(|a| a == "--phone") { [390.0, 844.0] } else { [1440.0, 900.0] };
    let files = args.into_iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect();
    let ic = image::load_from_memory(include_bytes!("../assets/icon.png")).unwrap().to_rgba8();
    let vp = ViewportBuilder::default().with_title("Real").with_app_id("real").with_inner_size(size).with_min_inner_size([360.0, 480.0]).with_icon(IconData { width: ic.width(), height: ic.height(), rgba: ic.into_raw() }).with_drag_and_drop(true);
    let opts = eframe::NativeOptions { viewport: vp, renderer: eframe::Renderer::Glow, ..Default::default() };
    eframe::run_native("Real", opts, Box::new(move |cc| Ok(Box::new(Desk(App::new(&cc.egui_ctx, files, skip))))))
}

#[cfg(test)]
mod away {
    use super::*;
    use tungstenite::Message;
    /// Stands in for the server and an AI that builds and looks while the app is off the screen.
    #[test]
    fn builds_off_the_screen() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let ai = std::thread::spawn(move || {
            let mut w = tungstenite::accept(l.accept().unwrap().0).unwrap();
            let mut go = |tool: &str, args: serde_json::Value| -> serde_json::Value {
                w.send(Message::text(serde_json::json!({ "id": tool, "tool": tool, "args": args, "from": "Try" }).to_string())).unwrap();
                loop { if let Message::Text(t) = w.read().unwrap() { if let Ok(v) = serde_json::from_str(&t) { return v; } } }
            };
            let b = go("build", serde_json::json!({ "steps": [{ "op": "add", "shape": "Cone", "name": "Hat", "position": [0, 0, 3] }] }));
            let s = go("screenshot", serde_json::json!({ "view": "front" }));
            (b, s)
        });
        let ctx = Context::default();
        let mut a = App::new(&ctx, vec![], true);
        a.set = Settings { link_host: format!("localhost:{port}"), link_key: "ab".repeat(20), link_on: true, link_ok: vec!["Try".into()], ..Default::default() };
        a.stage = Stage::Menu;
        let t = std::time::Instant::now();
        while !ai.is_finished() && t.elapsed().as_secs() < 30 { assert!(a.work(&ctx, t.elapsed().as_secs_f64())); std::thread::sleep(std::time::Duration::from_millis(20)); }
        assert!(ai.is_finished(), "no answer, link {:?}, {} done", a.link.as_ref().map(|l| l.state()), a.away.done);
        let (b, s) = ai.join().unwrap();
        assert_eq!((&b["ok"], &s["ok"]), (&true.into(), &true.into()), "{b} {}", s["text"]);
        assert!(s["image"].as_str().unwrap().len() > 5000);
        assert!(a.ed.scene.objects.iter().any(|o| o.name == "Hat"));
        a.welcome();
        assert!(a.ed.toast.last().unwrap().0.contains("while you were away"));
        a.set.link_rest = true;
        assert!(!a.work(&ctx, 40.0) && a.link.is_none());
    }
    /// The phone ends the app while it is away, and it is opened again.
    #[cfg(target_os = "linux")]
    #[test]
    fn comes_back_to_the_project() {
        let d = std::env::temp_dir().join(format!("real-away-{}", std::process::id()));
        std::fs::create_dir_all(d.join("real")).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &d);
        let (ctx, p, note) = (Context::default(), d.join("My house.real"), d.join("real/away.txt"));
        let mut a = App::new(&ctx, vec![], true);
        a.set = Settings { link_on: true, link_host: "localhost:1".into(), ..Default::default() };
        a.stage = Stage::Editor;
        a.ed.path = Some(p.clone());
        a.ed.dirty = true;
        a.pause();
        assert!(p.exists() && !a.ed.dirty);
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "0\ntrue\nMy house.real");
        // Coming back by itself leaves nothing behind.
        a.welcome();
        assert!(!note.exists());
        a.pause();
        drop(a);
        let mut b = App::new(&ctx, vec![], false);
        b.stage = Stage::Menu;
        b.set.recent = vec![p.display().to_string()];
        b.away.lost = App::lost();
        b.reopen(1.0);
        assert!(b.stage == Stage::Editor && b.ed.path == Some(p) && !note.exists());
        assert!(b.ed.toast.last().unwrap().0.contains("Your project is back"));
        assert!(std::fs::read_to_string(d.join("real/report.txt")).unwrap().contains("was closed about"));
        let _ = std::fs::remove_dir_all(d);
    }
}
