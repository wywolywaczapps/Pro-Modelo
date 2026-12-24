//! Runs the app inside a thin Android or iOS shell. The shell owns the screen, touches, keyboard and file
//! pickers; everything here happens on its drawing thread.
use crate::{files::{self, Pick}, App};
use egui::*;
use egui_glow::glow;
use std::{cell::RefCell, ffi::c_void, path::PathBuf, sync::{Arc, Mutex}, time::Instant};

/// Things only the shell can do, in order.
static ASKS: Mutex<Vec<String>> = Mutex::new(vec![]);
pub fn ask(s: String) { ASKS.lock().unwrap().push(s); }

struct Host { ctx: Context, painter: egui_glow::Painter, gl: Arc<glow::Context>, app: App, events: Vec<Event>, finger: Option<u64>, t0: Instant, size: [f32; 2], scale: f32, inset: [f32; 4], shot: bool }
thread_local! { static HOST: RefCell<Option<Host>> = const { RefCell::new(None) }; }
fn with<R: Default>(f: impl FnOnce(&mut Host) -> R) -> R { HOST.with(|h| h.borrow_mut().as_mut().map(f).unwrap_or_default()) }

/// The drawing surface is new. Also called when the system threw the old one away, which keeps the open project.
fn start(load: impl FnMut(&str) -> *const c_void) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::panic::set_hook(Box::new(|p| { eprintln!("{p}"); files::report(&format!("Stopped by a mistake in Real: {p}")); })));
    let gl = Arc::new(unsafe { glow::Context::from_loader_function(load) });
    // The library asks for low precision, which phone chips take at its word: letters then come out sliced, because
    // half a number's worth of digits can't point at one letter in a wide sheet of them.
    let painter = egui_glow::Painter::new(gl.clone(), "#define mediump highp\n", None, true).or_else(|_| egui_glow::Painter::new(gl.clone(), "", None, true));
    let painter = match painter { Ok(p) => p, Err(e) => panic!("Graphics setup failed: {e}") };
    let ctx = Context::default();
    HOST.with(|h| {
        let mut h = h.borrow_mut();
        let old = h.take();
        let (t0, size, scale, inset) = old.as_ref().map_or((Instant::now(), [1.0; 2], 1.0, [0.0; 4]), |o| (o.t0, o.size, o.scale, o.inset));
        let app = match old { Some(o) => o.app.rebind(&ctx), None => App::new(&ctx, vec![], false) };
        *h = Some(Host { ctx, painter, gl, app, events: vec![], finger: None, t0, size, scale, inset, shot: false });
    });
}
/// Pixels, pixels per point, and the edges covered by bars, notches and the keyboard: left, top, right, bottom.
fn resize(w: f32, h: f32, scale: f32, mut inset: [f32; 4]) {
    with(|a| {
        let scale = scale.max(0.5);
        let phone = w.min(h) / scale < 500.0;
        crate::PHONE.store(phone, std::sync::atomic::Ordering::Relaxed);
        // Bars and keyboards never cover nearly everything. If they claim to, the system is mid-change.
        if w - inset[0] - inset[2] < w * 0.4 { (inset[0], inset[2]) = (0.0, 0.0); }
        if h - inset[1] - inset[3] < h * 0.2 { (inset[1], inset[3]) = (0.0, 0.0); }
        a.size = [w.max(1.0), h.max(1.0)];
        // A phone's screen is small, so fit more on it.
        a.scale = if phone { scale * 0.8 } else { scale };
        a.inset = inset;
    })
}

/// Phase: 0 down, 1 move, 2 up, 3 cancelled. The first finger also acts as the mouse.
fn touch(phase: i32, id: u64, x: f32, y: f32) {
    with(|a| {
        let pos = pos2(x, y) / a.scale;
        let phase = [TouchPhase::Start, TouchPhase::Move, TouchPhase::End, TouchPhase::Cancel][phase.clamp(0, 3) as usize];
        a.events.push(Event::Touch { device_id: TouchDeviceId(0), id: TouchId(id), phase, pos, force: None });
        let press = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        match phase {
            TouchPhase::Start if a.finger.is_none() => { a.finger = Some(id); a.events.extend([Event::PointerMoved(pos), press(true)]); }
            TouchPhase::Move if a.finger == Some(id) => a.events.push(Event::PointerMoved(pos)),
            TouchPhase::End if a.finger == Some(id) => { a.finger = None; a.events.extend([press(false), Event::PointerGone]); }
            TouchPhase::Cancel if a.finger == Some(id) => { a.finger = None; /* Let go somewhere harmless, or the press would last forever. */ a.events.extend([Event::PointerMoved(pos2(-1e4, -1e4)), Event::PointerButton { pos: pos2(-1e4, -1e4), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }, Event::PointerGone]); }
            _ => {}
        }
    })
}
fn text(s: String) { let s: String = s.chars().filter(|c| !c.is_control()).collect(); if !s.is_empty() { with(|a| a.events.push(Event::Text(s))) } }
/// 0 backspace, 1 enter, 2 back.
fn key(k: i32) {
    with(|a| {
        if k == 2 && !a.app.back() { ask("home".into()); return; }
        let key = [Key::Backspace, Key::Enter, Key::Escape][k.clamp(0, 2) as usize];
        for pressed in [true, false] { a.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }); }
    })
}
fn picked(kind: &str, p: PathBuf) { files::chosen(match kind { "open" => Pick::Open, "image" => Pick::Image, "song" => Pick::Song, "reference" => Pick::Reference, _ => Pick::Import }, p); }
fn pause() { with(|a| a.app.pause()) }
/// Called a few times a second while off the screen. False when the shell may let the app sleep.
fn work() -> bool {
    // A mistake while building must not take the open project down with it. The hook above has already noted it.
    std::panic::catch_unwind(|| with(|a| { let now = a.t0.elapsed().as_secs_f64(); a.app.work(&a.ctx, now) })).unwrap_or(true)
}

/// Draws a frame. Returns milliseconds until the next one is due, plus 1024 while a text field wants the keyboard, plus 2048 while an AI may go on building off the screen.
fn frame() -> i32 {
    with(|a| {
        let s = a.scale;
        let rect = Rect::from_min_max(pos2(a.inset[0], a.inset[1]) / s, pos2(a.size[0] - a.inset[2], a.size[1] - a.inset[3]) / s);
        let mut raw = RawInput { screen_rect: Some(rect), time: Some(a.t0.elapsed().as_secs_f64()), max_texture_side: Some(a.painter.max_texture_side().min(2048)), focused: true, events: std::mem::take(&mut a.events), ..Default::default() };
        let v = raw.viewports.entry(ViewportId::ROOT).or_default();
        v.native_pixels_per_point = Some(s);
        v.focused = Some(true);
        a.app.keys(&a.ctx, &mut raw);
        let (app, gl) = (&mut a.app, a.gl.clone());
        let out = a.ctx.run(raw, |ctx| app.frame(ctx, &gl));
        let px = [a.size[0] as u32, a.size[1] as u32];
        let shapes = a.ctx.tessellate(out.shapes, out.pixels_per_point);
        a.painter.clear(px, [0.0, 0.0, 0.0, 1.0]);
        a.painter.paint_and_update_textures(px, out.pixels_per_point, &shapes, &out.textures_delta);
        let mut wait = 250;
        if let Some(v) = out.viewport_output.get(&ViewportId::ROOT) {
            wait = v.repaint_delay.as_millis().min(250) as i32;
            for c in &v.commands { match c { ViewportCommand::Screenshot(_) => a.shot = true, ViewportCommand::Close => ask("home".into()), _ => {} } }
        }
        if std::mem::take(&mut a.shot) { a.events.push(Event::Screenshot { viewport_id: ViewportId::ROOT, user_data: Default::default(), image: Arc::new(a.painter.read_screen_rgba(px)) }); wait = 0; }
        for c in out.platform_output.commands { match c { OutputCommand::CopyText(t) => ask(format!("copy:{t}")), OutputCommand::OpenUrl(u) => ask(format!("url:{}", u.url)), _ => {} } }
        wait + if a.ctx.wants_keyboard_input() { 1024 } else { 0 } + if a.app.stays() { 2048 } else { 0 }
    })
}
/// Has the phone read a video Real can't, such as one filmed on an iPhone. It leaves numbered pictures and returns the seconds between them.
pub fn stills(p: &std::path::Path, most: usize, fps: f32, side: u32) -> Option<crate::video::Clip> {
    let d = files::scratch(&format!("stills-{}", crate::scene::new_id()))?;
    std::fs::create_dir_all(&d).ok()?;
    let every = os_stills(&p.display().to_string(), &d.display().to_string(), most as i32, fps, side as i32);
    let frames: Vec<_> = (0..most).map_while(|i| Some(image::load_from_memory(&std::fs::read(d.join(format!("{i}.jpg"))).ok()?).ok()?.to_rgb8())).collect();
    let _ = std::fs::remove_dir_all(&d);
    (every > 0.0 && !frames.is_empty()).then_some(crate::video::Clip { frames, every })
}
#[cfg(target_os = "ios")]
fn os_stills(p: &str, d: &str, most: i32, fps: f32, side: i32) -> f32 {
    use std::ffi::{c_char, CString};
    extern "C" { fn real_stills(path: *const c_char, dir: *const c_char, most: i32, fps: f32, side: i32) -> f32; }
    let (Ok(p), Ok(d)) = (CString::new(p), CString::new(d)) else { return 0.0 };
    unsafe { real_stills(p.as_ptr(), d.as_ptr(), most, fps, side) }
}
#[cfg(target_os = "android")]
fn os_stills(p: &str, d: &str, most: i32, fps: f32, side: i32) -> f32 {
    use jni::objects::{JClass, JValue};
    let Some(core) = android::CORE.get() else { return 0.0 };
    let r = (|| {
        let vm = unsafe { jni::JavaVM::from_raw(ndk_context::android_context().vm().cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let (p, d) = (env.new_string(p).ok()?, env.new_string(d).ok()?);
        let c: &JClass = core.as_obj().into();
        let v = env.call_static_method(c, "stills", "(Ljava/lang/String;Ljava/lang/String;IFI)F", &[(&p).into(), (&d).into(), JValue::Int(most), JValue::Float(fps), JValue::Int(side)]);
        if env.exception_check().unwrap_or(true) { let _ = env.exception_clear(); return None; }
        v.ok()?.f().ok()
    })();
    r.unwrap_or(0.0)
}
fn next_ask() -> Option<String> { let mut l = ASKS.lock().unwrap(); if l.is_empty() { None } else { Some(l.remove(0)) } }

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use jni::{objects::{JClass, JObject, JString}, sys::{jfloat, jint, jstring}, JNIEnv};
    use std::ffi::{c_char, c_int, CString};
    #[link(name = "EGL")] extern "C" { fn eglGetProcAddress(n: *const c_char) -> *const c_void; }
    #[link(name = "log")] extern "C" { fn __android_log_write(p: c_int, tag: *const c_char, s: *const c_char) -> c_int; }
    #[link(name = "GLESv3")] extern "C" {}
    extern "C" { fn dlsym(h: *mut c_void, n: *const c_char) -> *const c_void; }
    fn log(s: &str) { let s = CString::new(s.replace('\0', " ")).unwrap(); unsafe { __android_log_write(6, c"Real".as_ptr(), s.as_ptr()); } }
    /// Kept because a thread of our own can't look up the app's classes.
    pub static CORE: std::sync::OnceLock<jni::objects::GlobalRef> = std::sync::OnceLock::new();
    fn st(env: &mut JNIEnv, s: &JString) -> String { env.get_string(s).map(|s| s.into()).unwrap_or_default() }

    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_init(mut env: JNIEnv, me: JClass, ctx: JObject, set: JString, docs: JString, tmp: JString) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        let d = [&set, &docs, &tmp].map(|s| PathBuf::from(st(&mut env, s)));
        ONCE.call_once(|| {
            if let Ok(c) = env.new_global_ref(&me) { let _ = CORE.set(c); }
            std::panic::set_hook(Box::new(|i| log(&i.to_string())));
            files::set_dirs(d);
            // The sound library looks these up. The reference is kept for the life of the process.
            let g = env.new_global_ref(ctx).unwrap();
            unsafe { ndk_context::initialize_android_context(env.get_java_vm().unwrap().get_java_vm_pointer().cast(), g.as_obj().as_raw().cast()); }
            std::mem::forget(g);
        });
    }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_start(_: JNIEnv, _: JClass) {
        start(|n| { let n = CString::new(n).unwrap(); unsafe { let p = eglGetProcAddress(n.as_ptr()); if p.is_null() { dlsym(std::ptr::null_mut(), n.as_ptr()) } else { p } } });
    }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_resize(_: JNIEnv, _: JClass, w: jfloat, h: jfloat, s: jfloat, l: jfloat, t: jfloat, r: jfloat, b: jfloat) { resize(w, h, s, [l, t, r, b]); }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_touch(_: JNIEnv, _: JClass, phase: jint, id: jint, x: jfloat, y: jfloat) { touch(phase, id as u64, x, y); }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_text(mut env: JNIEnv, _: JClass, s: JString) { let s = st(&mut env, &s); text(s); }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_key(_: JNIEnv, _: JClass, k: jint) { key(k); }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_picked(mut env: JNIEnv, _: JClass, kind: JString, p: JString) { let (k, p) = (st(&mut env, &kind), st(&mut env, &p)); picked(&k, p.into()); }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_pause(_: JNIEnv, _: JClass) { pause(); }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_work(_: JNIEnv, _: JClass) -> jni::sys::jboolean { work() as u8 }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_frame(_: JNIEnv, _: JClass) -> jint { frame() }
    #[no_mangle] pub extern "system" fn Java_app_real_studio_Core_ask(env: JNIEnv, _: JClass) -> jstring { next_ask().and_then(|s| env.new_string(s).ok()).map_or(std::ptr::null_mut(), |s| s.into_raw()) }
}

#[cfg(target_os = "ios")]
mod ios {
    use super::*;
    use std::ffi::{c_char, CStr, CString};
    extern "C" { fn dlsym(h: *mut c_void, n: *const c_char) -> *const c_void; }
    unsafe fn st(p: *const c_char) -> String { CStr::from_ptr(p).to_string_lossy().into_owned() }
    #[no_mangle] pub unsafe extern "C" fn real_init(set: *const c_char, docs: *const c_char, tmp: *const c_char) { files::set_dirs([st(set).into(), st(docs).into(), st(tmp).into()]); }
    #[no_mangle] pub extern "C" fn real_start() { start(|n| { let n = CString::new(n).unwrap(); unsafe { dlsym(-2isize as *mut c_void, n.as_ptr()) } }); }
    #[no_mangle] pub extern "C" fn real_resize(w: f32, h: f32, s: f32, l: f32, t: f32, r: f32, b: f32) { resize(w, h, s, [l, t, r, b]); }
    #[no_mangle] pub extern "C" fn real_touch(phase: i32, id: u64, x: f32, y: f32) { touch(phase, id, x, y); }
    #[no_mangle] pub unsafe extern "C" fn real_text(s: *const c_char) { text(st(s)); }
    #[no_mangle] pub extern "C" fn real_key(k: i32) { key(k); }
    #[no_mangle] pub unsafe extern "C" fn real_picked(kind: *const c_char, p: *const c_char) { picked(&st(kind), st(p).into()); }
    #[no_mangle] pub unsafe extern "C" fn real_report(s: *const c_char) { files::report(&CStr::from_ptr(s).to_string_lossy()); }
    #[no_mangle] pub extern "C" fn real_pause() { pause(); }
    #[no_mangle] pub extern "C" fn real_work() -> bool { work() }
    #[no_mangle] pub extern "C" fn real_frame() -> i32 { frame() }
    /// Copies the next request into `buf`. False if there is none.
    #[no_mangle] pub unsafe extern "C" fn real_ask(buf: *mut c_char, len: usize) -> bool {
        let Some(s) = next_ask() else { return false };
        let n = s.len().min(len - 1);
        std::ptr::copy_nonoverlapping(s.as_ptr(), buf.cast(), n);
        *buf.add(n) = 0;
        true
    }
}
