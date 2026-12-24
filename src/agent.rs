//! The commands a connected AI can use, checked and applied to the open project. None of them touch files.
use crate::{craft, editor::*, forge::{self, Blob, Section}, mesh::Mesh, modifiers::*, ops, prims::*, scene::*, vfx::Effect};
use base64::Engine;
use glam::Vec3;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub enum Out { Text(String), Shot, /** A picture in base64. */ Pic(String, String), /** The answer comes later. */ Later(std::sync::mpsc::Receiver<R<Done>>) }
/// Slow work, finished on another thread.
pub struct Done { pub text: String, pub image: Option<String>, pub what: Made }
pub enum Made { Film(Vec<u8>, Ref), Reference(Ref), /** A sound to finish with the recordings it needs. */ Sound(Value, Vec<crate::clips::Clip>), /** What a script made, and how it was called. */ Scene(Box<crate::py::Made>, Value), Text }

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Step {
    op: String, object: Option<String>, name: Option<String>,
    shape: Option<Prim>, segments: Option<u32>, rings: Option<u32>, inner: Option<f32>,
    text: Option<String>, vertices: Vec<Vec3>, points: Vec<glam::Vec2>, radius: Option<f32>, far_only: bool, faces: Vec<Vec<u32>>,
    position: Option<Vec3>, rotation: Option<Vec3>, size: Option<Vec3>,
    color: Option<String>, metallic: Option<f32>, roughness: Option<f32>, glow: Option<f32>, opacity: Option<f32>, smooth: Option<bool>, visible: Option<bool>,
    side: Option<String>, action: Option<String>, amount: Option<f32>,
    modifier: Option<String>, settings: Option<serde_json::Map<String, Value>>,
    with: Option<String>, how: Option<String>,
    preset: Option<String>, layers: Vec<serde_json::Map<String, Value>>, length: Option<f32>, scale: Option<f32>,
    keys: Vec<KeyIn>, looped: Option<bool>, to: Option<String>, joint: Option<Vec3>,
    light: Option<crate::light::Bulb>, brightness: Option<f32>, range: Option<f32>, angle: Option<f32>,
    time_of_day: Option<f32>, sun: Option<f32>, shadows: Option<bool>, baseplate: Option<bool>,
    shapes: Vec<Blob>, blend: Option<f32>, detail: Option<u32>, bumps: Option<f32>, bump_size: Option<f32>, seed: Option<u32>,
    sections: Vec<Section>, closed: Option<bool>, curved: Option<bool>, twist: Option<f32>, taper: Option<f32>,
    on: Option<String>, count: Option<usize>, sizes: Option<[f32; 2]>, spacing: Option<f32>, upright: Option<bool>, steep: Option<f32>,
    fur: Option<f32>, scales: Option<f32>, comb: Option<Vec3>, soft: Option<f32>,
    paint: Vec<crate::tex::Layer>, base: Option<String>, repeat: Option<f32>,
    bones: Vec<crate::rig::BoneIn>, act: Option<String>, distance: Option<f32>, direction: Option<Vec3>,
    motion: Option<String>, axis: Option<Vec3>, times: Option<u32>, offset: Option<f32>, start: Option<f32>, end: Option<f32>, face: Option<bool>, coast: Option<bool>,
    wheels: Vec<String>, opens: Vec<OpenIn>,
}
/// A part of a car that swings open.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenIn { object: String, turn: Vec3, joint: Option<Vec3> }
/// A keyframe as an AI gives it: how far from the object's normal place, along the scene's own axes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyIn { time: f32, #[serde(rename = "move")] shift: Option<Vec3>, turn: Option<Vec3>, scale: Option<Vec3>, ease: Option<crate::anim::Ease>, way: Option<crate::anim::Dir> }
type R<T> = Result<T, String>;

pub fn run(ed: &mut Editor, tool: &str, args: &Value) -> R<Out> {
    match tool {
        "get_scene" => Ok(Out::Text(describe(ed))),
        "undo" => { ed.undo(); Ok(Out::Text(ed.toast.last().map(|t| t.0.clone()).unwrap_or_default())) }
        "screenshot" => {
            use std::f32::consts::{FRAC_PI_2 as Q, PI};
            let v = match args["view"].as_str().unwrap_or("current") { "current" => None, "corner" => Some((-0.9, 0.5)), "front" => Some((-Q, 0.0)), "back" => Some((Q, 0.0)), "right" => Some((0.0, 0.0)), "left" => Some((PI, 0.0)), "top" => Some((-Q, 1.5607)), x => return Err(format!("There is no view called {x}")) };
            if let Some((y, p)) = v { ed.cam.view(y, p); ed.frame_all(); }
            if ed.scene.animated() && args.get("time").is_some_and(|t| !t.is_null()) { if !ed.anim { ed.enter_anim(); } ed.play = false; }
            if let Some(t) = args.get("time").filter(|t| !t.is_null()) { ed.fx_t = t.as_f64().filter(|t| (0.0..=600.0).contains(t)).ok_or("time must be from 0 to 600 seconds")?; ed.fx_play = false; if ed.anim { let n = ed.scene.clip.length as f32; let f = ed.fx_t as f32 * crate::anim::FPS; ed.seek(if f > n { f % n } else { f }); } }
            Ok(Out::Shot)
        }
        "build" => {
            let l = args["steps"].as_array().ok_or("build needs a list of steps")?;
            if l.is_empty() || l.len() > 200 { return Err("Give between 1 and 200 steps. For more, use script".into()); }
            let t = perform(ed, l, "Step")?;
            glance(ed, args, t)
        }
        "script" => {
            let scene: Value = serde_json::from_str(&describe(ed)).unwrap_or_default();
            let (l, said) = craft::script(args["code"].as_str().ok_or("script needs code")?, &scene)?;
            let said = if said.is_empty() { said } else { format!("\nPrinted:\n{said}") };
            if l.is_empty() { return Ok(Out::Text(format!("The script ran without making any steps.{said}"))); }
            let t = perform(ed, &l, "Script step")? + said.as_str();
            glance(ed, args, t)
        }
        "python" => {
            // Either a whole script, or changes to the last one. Then what that made is replaced.
            let (code, scene, again) = if let Some(l) = args["edit"].as_array().filter(|l| !l.is_empty()) {
                let (mut code, over) = ed.script.clone();
                if code.is_empty() { return Err("There is no script to change yet. Send all of it as code.".into()); }
                for (i, e) in l.iter().enumerate() {
                    let (a, b) = (e["find"].as_str().unwrap_or(""), e["replace"].as_str().ok_or("every edit needs find and replace")?);
                    match if a.is_empty() { 0 } else { code.matches(a).count() } { 1 => code = code.replacen(a, b, 1), n => return Err(format!("Edit {}: \"{}\" is in the last script {n} times. It has to be there exactly once. Nothing was changed.", i + 1, a.chars().take(60).collect::<String>())) }
                }
                let s = if over { ed.before_script().ok_or("The scene was changed after the last script, so it can't be run again in place. Send a new script that changes what is there.")? } else { ed.scene.resting() };
                (code, s, over)
            } else { (args["code"].as_str().ok_or("python needs code, or edit to change the last script")?.to_string(), ed.scene.resting(), false) };
            ed.script = (code.clone(), again);
            if again { let had: Vec<u64> = scene.objects.iter().map(|o| o.id).collect(); ed.live.cover(ed.scene.objects.iter().map(|o| o.id).filter(|i| !had.contains(i))); }
            let rx = crate::py::run(code, scene);
            let (tx, out) = std::sync::mpsc::channel();
            let a = json!({ "look": args["look"], "again": again });
            std::thread::spawn(move || { let r = rx.recv().unwrap_or_else(|_| Err("Python stopped working. Try again.".into())); let _ = tx.send(r.map(|m| Done { text: String::new(), image: None, what: Made::Scene(Box::new(m), a) })); });
            Ok(Out::Later(out))
        }
        "proportions" if args["compare"] == true => Ok(Out::Text(craft::compare(ed, args["thing"].as_str().ok_or("proportions needs a thing")?)?)),
        "proportions" => Ok(Out::Text(crate::proportions::get(args["thing"].as_str().ok_or("proportions needs a thing")?)?.to_string())),
        "blueprint" => { let only = match args["object"].as_str() { Some(n) => Some(find(ed, &Some(n.into()))?), None => None }; let (t, i) = craft::blueprint(ed, only)?; Ok(Out::Pic(t, jpeg_of(&i, 1500)?)) }
        "roblox_car" => Ok(Out::Text(crate::drive::luau(&ed.scene)?)),
        "check_model" => Ok(Out::Text(craft::check(ed, 8.0).to_string())),
        "redo" => { ed.redo(); Ok(Out::Text(ed.toast.last().map(|t| t.0.clone()).unwrap_or_default())) }
        "look_around" => {
            let mut e = craft::double(ed, time(args)?);
            let only = match args["object"].as_str() { Some(n) => Some(find(ed, &Some(n.into()))?), None => None };
            let mut l = vec![];
            let mut names = vec![];
            if let (Some(a), Some(b)) = (vec3(args, "from")?, vec3(args, "at")?) {
                if a.distance(b) < 1e-3 { return Err("from and at are the same place".into()); }
                craft::aim(&mut e, a, b);
                l.push(crate::soft::picture(&e.frame(), 960, 600)); names.push("your own view");
            } else {
                let want: Vec<&str> = match args["views"].as_array() { Some(v) if !v.is_empty() => v.iter().filter_map(Value::as_str).take(9).collect(), _ => vec!["corner", "front", "right", "back corner", "back", "top"] };
                let (w, h) = if want.len() == 1 { (960, 600) } else if want.len() < 5 { (560, 420) } else { (480, 360) };
                for v in want {
                    let v = craft::VIEWS.iter().find(|x| x.0 == v).ok_or_else(|| format!("There is no view called {v}. There are: {}", craft::VIEWS.map(|v| v.0).join(", ")))?;
                    e.cam.view(v.1, v.2); craft::settle(&mut e); craft::frame(&mut e, only);
                    craft::fit(&mut e, only, w as f32 / h as f32, &[v.1]);
                    l.push(crate::soft::picture(&e.frame(), w, h)); names.push(v.0);
                }
            }
            let across = if l.len() < 5 { l.len().min(2) } else { 3 };
            Ok(Out::Pic(format!("Pictures in reading order, {across} to a row: {}. The user's own view didn't move.", names.join(", ")), jpeg_of(&craft::sheet(&l, across), 1500)?))
        }
        "library" => Ok(Out::Text(library(args["kind"].as_str().unwrap_or("all"), args["name"].as_str())?)),
        "sound" => sound(ed, args),
        "find_sounds" => find_sounds(args),
        "record_video" => record(ed, args),
        "add_reference" => Err("Real didn't get the file. Give a url that leads straight to a picture or video, or the picture itself as data.".into()),
        "see_reference" => see(ed, args),
        _ => Err(format!("This version of Real doesn't know {tool}. Update the app.")),
    }
}

/// Takes over what a script made, as one step to undo, and shows it.
pub fn python_now(ed: &mut Editor, m: &crate::py::Made, args: &Value) -> R<Done> {
    let (was, at) = (ed.anim, ed.at);
    let empty = ed.scene.objects.is_empty();
    ed.leave_anim();
    if args["again"] == true {
        if ed.before_script().is_none() { return Err("The scene was changed while the script ran. Nothing was changed.".into()); }
        ed.undo();
        ed.toast.pop();
    }
    let had = ed.have();
    let done = ed.atomic("AI Python", |ed| { let l = crate::py::adopt(&mut ed.scene, m); ed.sel = m.active.into_iter().filter(|a| l.contains(a)).collect(); Ok(l) })?;
    ed.script.1 = true;
    let list = |l: &[&str]| { let more = l.len().saturating_sub(12); let mut s = l[..l.len().min(12)].join(", "); if more > 0 { s += &format!(" and {more} more"); } s };
    let names: Vec<&str> = done.iter().filter_map(|i| ed.scene.get(*i)).map(|o| o.name.as_str()).collect();
    let mut t = if names.is_empty() && m.gone.is_empty() { "The script ran and changed nothing in the scene.".to_string() } else { format!("Changed: {}.", if names.is_empty() { "nothing".into() } else { list(&names) }) };
    if !m.gone.is_empty() { t += &format!(" Removed: {}.", list(&m.from.iter().filter(|o| m.gone.contains(&o.id)).map(|o| o.name.as_str()).collect::<Vec<_>>())); }
    let moves = done.iter().any(|i| ed.scene.get(*i).is_some_and(|o| !o.keys.is_empty()));
    if let Some((a, b)) = ed.scene.bounds(&|o| o.visible && !o.soft() && (done.is_empty() || done.contains(&o.id))) { let d = b - a; t += &format!("\nSize of it: {:.2} wide (X), {:.2} deep (Y), {:.2} high (Z), from z {:.2} to {:.2}.", d.x, d.y, d.z, a.z, b.z); }
    if !m.said.trim().is_empty() { t += &format!("\nPrinted:\n{}", m.said.trim()); }
    if !m.steps.is_empty() { match perform(ed, &m.steps, "real step") { Ok(s) => t += &format!("\n{s}"), Err(e) => t += &format!("\nThe rest of the script stands, but a step for Real didn't work. {e}") } }
    if moves { ed.enter_anim(); ed.seek(0.0); ed.play = true; } else if was && !ed.anim && ed.mode == Mode::Object { ed.enter_anim(); ed.seek(at); }
    if empty { ed.frame_all(); }
    if crate::live::ON.load(std::sync::atomic::Ordering::Relaxed) { ed.reveal(&had); }
    ed.along = None;
    if let Some(s) = m.thing.as_deref().and_then(|n| craft::compare(ed, n).ok()) { t += &format!("\n{s}"); }
    ed.say("AI changed the scene");
    let (text, image) = match glance(ed, args, t)? { Out::Pic(t, i) => (t, Some(i)), Out::Text(t) => (t, None), _ => unreachable!() };
    Ok(Done { text, image, what: Made::Text })
}
/// What was just made, seen from two sides and checked, so an AI needn't ask for either.
fn glance(ed: &mut Editor, args: &Value, t: String) -> R<Out> {
    if args["look"] == false || ed.scene.objects.is_empty() { return Ok(Out::Text(t)); }
    let mut e = craft::double(ed, if ed.scene.objects.iter().any(|o| o.fx.is_some()) { Some(0.6) } else { None });
    let l: Vec<_> = [craft::VIEWS[4], craft::VIEWS[1]].iter().map(|v| { e.cam.view(v.1, if v.0 == "corner" { 0.32 } else { v.2 }); craft::settle(&mut e); craft::frame(&mut e, None); craft::fit(&mut e, None, 1.2, &[v.1]); crate::soft::picture_at(&e.frame(), 600, 500, false) }).collect();
    let c = craft::check(ed, 1.5);
    let mut bad: Vec<String> = c["floating"].as_array().into_iter().flatten().take(8).map(|f| format!("{} floats{}", f["objects"].as_array().map(|o| o.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default(), if f["gap"].is_number() { format!(", {} from {}", f["gap"], f["nearest"].as_str().unwrap_or("")) } else { String::new() })).collect();
    bad.extend(c["problems"].as_array().into_iter().flatten().take(8).map(|p| format!("{} {}", p["object"].as_str().unwrap_or(""), p["problem"].as_str().unwrap_or(""))));
    let bad = if bad.is_empty() { "No floating parts or holes.".into() } else { format!("Check: {}.", bad.join("; ")) };
    Ok(Out::Pic(format!("{t}\n{bad}\nThe picture shows the whole scene now from the corner and the right."), jpeg_of(&craft::sheet(&l, 2), 1210)?))
}
fn perform(ed: &mut Editor, l: &[Value], word: &str) -> R<String> {
    let steps: Vec<Step> = l.iter().enumerate().map(|(i, v)| Step::deserialize(v).map_err(|e| format!("{word} {}: {e}. Nothing was changed.", i + 1))).collect::<R<_>>()?;
    let n = steps.len();
    let empty = ed.scene.objects.is_empty();
    // Steps work on the scene at rest. An animation just made plays right away.
    let (was, at) = (ed.anim, ed.at);
    let plays = steps.iter().any(|s| matches!(s.op.as_str(), "animate" | "motion" | "follow" | "act" | "drive"));
    ed.leave_anim();
    let done = ed.atomic("AI Build", |ed| {
        let (mut names, mut ids): (Vec<String>, Vec<u64>) = (vec![], vec![]);
        for (i, s) in steps.into_iter().enumerate() {
            let what = s.op.clone();
            let id = step(ed, s).map_err(|e| format!("{word} {} ({what}): {e}. Nothing was changed.", i + 1))?;
            if let Some(id) = id { ids.retain(|x| *x != id); ids.push(id); }
        }
        ids.retain(|i| ed.scene.get(*i).is_some());
        for i in &ids { names.push(ed.scene.get(*i).unwrap().name.clone()); }
        if ids.last().is_some_and(|i| ed.scene.get(*i).unwrap().fx.is_some()) { ed.enter_vfx(); ed.fx_play = true; }
        ed.sel = ids;
        Ok(names)
    });
    if done.is_ok() && plays { ed.enter_anim(); ed.seek(0.0); ed.play = true; } else if was && !ed.vfx && ed.mode == Mode::Object { ed.enter_anim(); ed.seek(at); }
    let told = std::mem::take(&mut ed.told);
    let mut done = done?;
    if empty { ed.frame_all(); }
    let more = done.len().saturating_sub(60);
    done.truncate(60);
    Ok(format!("Did {n} step{}. Objects changed: {}{}", if n == 1 { "" } else { "s" }, if done.is_empty() { "none left".into() } else { done.join(", ") }, if more > 0 { format!(" and {more} more") } else { String::new() }) + told.iter().map(|t| format!("\n{t}")).collect::<String>().as_str())
}
fn vec3(a: &Value, k: &str) -> R<Option<Vec3>> { match a.get(k).filter(|v| !v.is_null()) { Some(v) => Ok(Some(sane(Vec3::deserialize(v).map_err(|_| format!("{k} must be [x, y, z]"))?, k)?)), None => Ok(None) } }
fn time(a: &Value) -> R<Option<f32>> { match a.get("time").filter(|v| !v.is_null()) { Some(t) => Ok(Some(t.as_f64().filter(|t| (0.0..=600.0).contains(t)).ok_or("time must be from 0 to 600 seconds")? as f32)), None => Ok(None) } }

/// Numbers as a person would write them.
fn short(v: Value) -> Value { match v { Value::Number(n) if n.is_f64() => ((n.as_f64().unwrap() * 1000.0).round() / 1000.0).into(), Value::Array(l) => l.into_iter().map(short).collect(), Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, short(v))).collect()), v => v } }
/// Everything ready-made, with its settings, to learn from or start from.
fn library(kind: &str, name: Option<&str>) -> R<String> {
    if let Some(n) = name {
        let f = |l: Option<Value>| l.ok_or_else(|| format!("there is nothing called \"{n}\" there"));
        return Ok(short(match kind { "textures" => f(crate::tex::preset(n).map(|s| json!(s)))?, "effects" => f(crate::vfx::preset(n).map(|s| json!(s)))?, _ => return Err("with a name, kind must be textures or effects".into()) }).to_string());
    }
    Ok(json!({ "textures": crate::tex::PRESETS, "sounds": crate::clips::built_in().iter().map(|e| &e.name).collect::<Vec<_>>(), "effects": crate::vfx::PRESETS, "motions": craft::MOTIONS, "hint": "Ask again with kind and name to see every layer of one of them, as a start for your own." }).to_string())
}

/// Makes or changes a sound out of recordings. Looks online on another thread for those Real doesn't have.
fn sound(ed: &mut Editor, a: &Value) -> R<Out> {
    let mut a = a.clone();
    if a["remove"] == true { return sound_now(ed, &a, &[]).map(Out::Text); }
    if a["recording"].is_null() && a["preset"].is_string() { a["recording"] = a["preset"].take(); }
    if a["name"].is_null() { a["name"] = a["recording"].clone(); }
    let known = |ed: &Editor, q: &str| ed.scene.clips.iter().map(|c| &c.name).chain(crate::clips::built_in().iter().map(|e| &e.name)).find(|n| n.eq_ignore_ascii_case(q.trim())).cloned().or_else(|| crate::clips::near(q).first().filter(|x| x.0 >= 0.7).map(|x| x.1.name.clone()));
    // Every place that names a recording, and what it asks for.
    let mut far = vec![];
    let mut slots: Vec<Option<usize>> = if a["recording"].is_string() { vec![None] } else { vec![] };
    slots.extend(a["layers"].as_array().into_iter().flatten().enumerate().filter(|(_, l)| l["recording"].is_string()).map(|(i, _)| Some(i)));
    for s in slots {
        let v = match s { None => &mut a["recording"], Some(i) => &mut a["layers"][i]["recording"] };
        let q = v.as_str().unwrap_or("").trim().to_string();
        if q.is_empty() { return Err("say which recording, in words such as \"heavy wooden door creak\"".into()); }
        match known(ed, &q) { Some(n) => *v = n.into(), None => far.push((s, q)) }
    }
    if far.is_empty() { return sound_now(ed, &a, &[]).map(Out::Text); }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut clips: Vec<crate::clips::Clip> = vec![];
        let r = (|| { for (s, q) in far { let (n, c) = crate::clips::pick(&q)?; if let Some(c) = c.filter(|c| !clips.contains(c)) { clips.push(c); } *match s { None => &mut a["recording"], Some(i) => &mut a["layers"][i]["recording"] } = n.into(); } Ok(()) })();
        let _ = tx.send(r.map(|()| Done { text: String::new(), image: None, what: Made::Sound(a, clips) }));
    });
    Ok(Out::Later(rx))
}
pub fn sound_now(ed: &mut Editor, a: &Value, clips: &[crate::clips::Clip]) -> R<String> {
    use crate::sfx;
    let name = a["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or("name the sound")?.to_string();
    let old = ed.scene.sounds.iter().position(|s| s.name.eq_ignore_ascii_case(&name));
    if a["remove"] == true { let i = old.ok_or_else(|| format!("there is no sound called \"{name}\""))?; ed.push("Remove Sound"); ed.scene.sounds.remove(i); tidy(ed); return Ok(format!("Removed {name}.")); }
    for c in clips { crate::clips::learn(c)?; }
    let mut s = old.map(|i| (*ed.scene.sounds[i]).clone()).unwrap_or_default();
    if let Some(r) = a["recording"].as_str() { let plays = s.plays; s = sfx::plain(&name, r); s.plays = plays; } else if old.is_none() { s.room = 0.0; }
    let mut fit = a["recording"].is_string() || old.is_none();
    for l in a["layers"].as_array().into_iter().flatten() {
        let n = l["name"].as_str().or(l["recording"].as_str()).ok_or("every layer needs a name")?;
        let at = s.layers.iter().position(|x| x.name.eq_ignore_ascii_case(n));
        fit = true;
        if l["remove"] == true { s.layers.remove(at.ok_or_else(|| format!("there is no layer called \"{n}\""))?); continue; }
        if at.is_none() && !l["recording"].is_string() { return Err(format!("layer \"{n}\" needs a recording, in words such as \"heavy wooden door creak\". Sounds are made from real recordings now, not from kinds and materials")); }
        let mut v = json!(at.map(|i| s.layers[i].clone()).unwrap_or(sfx::Layer { length: 0.0, volume: 1.0, uneven: 0.05, ..Default::default() }));
        for (k, x) in l.as_object().unwrap() { if k != "remove" { v[k] = x.clone(); } }
        v["name"] = n.into();
        let l = serde_json::from_value(v).map_err(|e| format!("layer \"{n}\": {e}"))?;
        match at { Some(i) => s.layers[i] = l, None => s.layers.push(l) }
    }
    let num = |k: &str, v: &mut f32| -> R<()> { if let Some(x) = a.get(k).filter(|x| !x.is_null()) { *v = x.as_f64().ok_or_else(|| format!("{k} must be a number"))? as f32; } Ok(()) };
    if s.layers.is_empty() { return Err("say which recording it is made from, or give layers".into()); }
    if s.layers.len() > sfx::MAX_LAYERS { return Err(format!("a sound can have {} layers at most", sfx::MAX_LAYERS)); }
    s.limit();
    if fit { s.length = s.natural().min(12.0f32.max(if old.is_some() { s.length } else { 0.0 })); }
    if let Some(l) = a["looped"].as_bool() { s.looped = l; }
    num("length", &mut s.length)?; num("volume", &mut s.volume)?; num("room", &mut s.room)?; num("space", &mut s.space)?;
    // One recording asked to last longer carries on instead of leaving silence.
    if a["length"].is_number() && s.layers.len() == 1 && s.layers[0].repeat == 1 && s.layers[0].at == 0.0 && !a["layers"].is_array() { s.layers[0].length = s.length; }
    if let Some(k) = a["seed"].as_u64() { s.seed = k as u32; }
    if let Some(l) = a["plays"].as_array() { s.plays = l.iter().map(|x| x.as_f64().map(|x| x as f32).ok_or("plays must be a list of seconds")).collect::<Result<_, _>>()?; }
    s.name = name;
    s.limit();
    if old.is_none() && ed.scene.sounds.len() >= 60 { return Err("there are already 60 sounds".into()); }
    let s = Arc::new(s);
    if old.is_none_or(|i| ed.scene.sounds[i] != s) {
        ed.push("AI Sound");
        for c in clips { if !ed.scene.clips.iter().any(|x| x.name.eq_ignore_ascii_case(&c.name)) { ed.scene.clips.push(Arc::new(c.clone())); } }
        match old { Some(i) => ed.scene.sounds[i] = s.clone(), None => ed.scene.sounds.push(s.clone()) }
        tidy(ed);
    }
    let t = ed.tone(&s);
    let d = sfx::describe(&t);
    if !ed.play { ed.cues.push(t); }
    let from: Vec<Value> = s.layers.iter().filter(|l| !l.recording.is_empty()).map(|l| { let c = ed.scene.clips.iter().find(|c| c.name.eq_ignore_ascii_case(&l.recording)); let e = crate::clips::built_in().iter().find(|e| e.name.eq_ignore_ascii_case(&l.recording)); let (by, li) = c.map(|c| (c.by.as_str(), c.license.as_str())).or(e.map(|e| (e.by.as_str(), e.license.as_str()))).unwrap_or(("", "")); json!({ "layer": l.name, "recording": l.recording, "by": by, "license": li, "at": l.at, "length": l.length, "speed": l.speed, "volume": l.volume }) }).collect();
    Ok(short(json!({ "sound": s.name, "seconds": s.length, "looped": s.looped, "plays": s.plays, "recordings": from, "heard": d, "note": "Real recordings. The user just heard it. If a recording isn't what you meant, call find_sounds and give its exact title." })).to_string())
}
/// Drops recordings no sound uses any more.
fn tidy(ed: &mut Editor) { let used: Vec<String> = ed.scene.sounds.iter().flat_map(|s| s.layers.iter().map(|l| l.recording.to_lowercase())).collect(); ed.scene.clips.retain(|c| used.contains(&c.name.to_lowercase())); }
/// Recordings to choose from.
fn find_sounds(a: &Value) -> R<Out> {
    let q = a["words"].as_str().map(str::trim).filter(|q| !q.is_empty()).ok_or("give words to look for")?.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let own: Vec<Value> = crate::clips::near(&q).iter().take(8).map(|(_, e)| json!({ "title": e.name, "by": e.by, "license": e.license })).collect();
        let far = crate::clips::search(&q);
        let (l, why) = match far { Ok(l) => (l, None), Err(e) => (vec![], Some(e)) };
        crate::clips::keep(&l);
        let _ = tx.send(Ok(Done { text: json!({ "built_in": own, "online": l, "problem": why, "hint": "Give a title as recording in the sound tool." }).to_string(), image: None, what: Made::Text }));
    });
    Ok(Out::Later(rx))
}

/// Films the scene on another thread.
fn record(ed: &mut Editor, a: &Value) -> R<Out> {
    let f = |k: &str, d: f32, lo: f32, hi: f32| -> R<f32> { match a.get(k).filter(|v| !v.is_null()) { Some(v) => v.as_f64().map(|v| v as f32).filter(|v| (lo..=hi).contains(v)).ok_or_else(|| format!("{k} must be from {lo} to {hi}")), None => Ok(d) } };
    let clip = ed.scene.clip.length as f32 / crate::anim::FPS;
    let from = f("start", 0.0, 0.0, 120.0)?;
    let secs = f("length", if ed.scene.animated() { clip.min(30.0) } else { 6.0 }, 0.3, 30.0)?;
    let orbit = f("orbit", if ed.scene.animated() || a.get("from").is_some() { 0.0 } else { 360.0 }, -1080.0, 1080.0)?;
    let size = match a["shape"].as_str().unwrap_or("wide") { "wide" => (960, 540), "tall" => (540, 960), "square" => (720, 720), x => return Err(format!("shape can't be \"{x}\"")) };
    let mut e = craft::double(ed, Some(from));
    e.fx_t = from as f64;
    let only = match a["object"].as_str() { Some(n) => Some(find(ed, &Some(n.into()))?), None => None };
    let cam = match (vec3(a, "from")?, vec3(a, "at")?) { (Some(x), Some(y)) if x.distance(y) > 1e-3 => Some((x, y)), (None, None) => None, _ => return Err("give both from and at, in different places".into()) };
    let to = match (vec3(a, "to_from")?, vec3(a, "to_at")?) { (None, None) => None, (x, y) => { let c = cam.ok_or("to_from and to_at need from and at")?; Some((x.unwrap_or(c.0), y.unwrap_or(c.1))) } };
    e.cam.set_aspect(size.0 as f32 / size.1 as f32);
    match cam { Some((x, y)) => craft::aim(&mut e, x, y), None => { if let Some(v) = a["view"].as_str().filter(|v| *v != "current") { let v = craft::VIEWS.iter().find(|x| x.0 == v).ok_or_else(|| format!("There is no view called {v}"))?; e.cam.view(v.1, v.2); craft::settle(&mut e); } if only.is_some() || a["view"].as_str().is_some_and(|v| v != "current") || orbit != 0.0 { craft::frame(&mut e, only); let y = e.cam.yaw; let l: Vec<f32> = if orbit == 0.0 { vec![y] } else { (0..13).map(|i| y + (orbit * i as f32 / 12.0).to_radians()).collect() }; craft::fit(&mut e, only, size.0 as f32 / size.1 as f32, &l); } } }
    let chase = match a["chase"].as_str() { Some(n) => Some(find(ed, &Some(n.into()))?), None => None };
    let loud = a["sound"].as_bool().unwrap_or(true);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = tx.send(film(e, Shoot { from, secs, orbit, size, cam, to, loud, chase })); });
    Ok(Out::Later(rx))
}
pub struct Shoot { pub from: f32, pub secs: f32, pub orbit: f32, pub size: (usize, usize), pub cam: Option<(Vec3, Vec3)>, pub to: Option<(Vec3, Vec3)>, pub loud: bool, /** Something the camera travels along with. */ pub chase: Option<u64> }
pub fn film(mut e: Editor, s: Shoot) -> R<Done> {
    const RATE: u32 = 30;
    let n = (s.secs * RATE as f32).round().max(2.0) as usize;
    let mut out = crate::video::Film::new(s.size.0, s.size.1, RATE)?;
    let (mut few, mut small) = (vec![], vec![]);
    let turn = e.cam;
    let clip = e.scene.clip.length as f32;
    let each = (n / 90).max(2);
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let k = i as f32 / (n - 1) as f32;
        if e.anim { let f = (s.from + t) * crate::anim::FPS; e.seek(if e.scene.clip.looped && clip > 0.0 { f % clip } else { f.min(clip) }); }
        e.fx_t = (s.from + t) as f64;
        let gone = s.chase.and_then(|i| e.scene.get(i)).map_or(Vec3::ZERO, |o| (o.pos - crate::anim::Pose::rest(o).pos) * Vec3::new(1.0, 1.0, 0.0));
        if let (Some(a), Some(b)) = (s.cam, s.to) { let k = k * k * (3.0 - 2.0 * k); // Around what it looks at rather than straight across, which would pass too close.
            let at = a.1.lerp(b.1, k); let (u, v) = (a.0 - a.1, b.0 - b.1); let (r, s) = (u.truncate().length(), v.truncate().length());
            let from = if r > 1e-3 && s > 1e-3 { let (p, q) = (u.y.atan2(u.x), v.y.atan2(v.x)); let mut d = q - p; let t = std::f32::consts::TAU; d -= (d / t).round() * t; let (g, r) = (p + d * k, r + (s - r) * k); Vec3::new(g.cos() * r, g.sin() * r, u.z + (v.z - u.z) * k) } else { u.lerp(v, k) };
            craft::aim(&mut e, at + from, at); }
        if s.orbit != 0.0 { let d = e.cam.dist; let at = e.cam.target; e.cam = turn; let (y, p) = (turn.yaw + (s.orbit * i as f32 / n as f32).to_radians(), turn.pitch); e.cam.view(y, p); craft::settle(&mut e); e.cam.dist = d; e.cam.target = at; }
        let still = e.cam;
        e.cam.target += gone;
        let p = crate::soft::picture_at(&e.frame(), s.size.0, s.size.1, false);
        e.cam = still;
        out.add(&p)?;
        if i % n.div_ceil(9).max(1) == 0 && few.len() < 9 { few.push(half(&p)); }
        if i % each == 0 { small.push(Arc::new(Tex { name: String::new(), bytes: jpeg_bytes(&half(&p), 480)?, id: new_id() })); }
    }
    let sound = s.loud.then(|| mix(&e.scene, s.from, s.secs, e.anim)).flatten();
    let has = sound.is_some();
    let b = out.finish(sound.as_deref())?;
    let text = format!("Filmed {:.1} seconds{}. The picture shows {} moments from it in order, 3 to a row, one every {:.2} seconds. The film is open in Real, where the user can save it as an MP4. Look for popping, sliding feet, stiff timing and bad framing, fix them and film again.", s.secs, if has { " with sound" } else { ", silent" }, few.len(), n.div_ceil(9).max(1) as f32 / RATE as f32);
    Ok(Done { text, image: Some(jpeg_of(&craft::sheet(&few, 3), 1500)?), what: Made::Film(b, Ref { name: "Film".into(), frames: small, every: each as f32 / RATE as f32 }) })
}
/// All the sounds of an animation, laid over each other where they play.
pub fn mix(s: &Scene, from: f32, secs: f32, anim: bool) -> Option<Vec<f32>> {
    let rate = crate::sfx::RATE as f32;
    let n = (secs * rate) as usize * 2;
    let clip = s.clip.length as f32 / crate::anim::FPS;
    let mut o = vec![0.0f32; n];
    let mut any = false;
    for x in &s.sounds {
        if x.plays.is_empty() { continue; }
        let t = x.render();
        let lead = x.lead();
        for p in &x.plays {
            // Heard again each time the animation comes round.
            for r in 0..if anim && s.clip.looped { ((from + secs) / clip.max(0.1)).ceil() as usize } else { 1 } {
                let at = p - lead + r as f32 * clip - from;
                if at >= secs { break; }
                let a = (at * rate).round() as isize * 2;
                // A looped sound goes on until the film or the animation ends.
                let end = if x.looped { n as isize } else { (a + t.len() as isize).min(n as isize) };
                if x.looped && r > 0 { break; }
                for i in a.max(0)..end { o[i as usize] += t[(i - a) as usize % t.len()]; }
                any |= end > 0;
            }
        }
    }
    o.iter_mut().for_each(|v| *v = if v.abs() > 0.7 { v.signum() * (0.7 + 0.28 * ((v.abs() - 0.7) / 0.28).tanh()) } else { *v });
    let f = (rate as usize / 20 * 2).min(n);
    for i in 0..f { o[n - 1 - i] *= i as f32 / f as f32; }
    any.then_some(o)
}
/// A picture or video given as a file, made ready to pin in the studio.
pub fn reference(name: String, b: Vec<u8>) -> R<Ref> {
    if b.len() > 60_000_000 { return Err("that file is too big".into()); }
    let film = b.get(4..8).is_some_and(|x| [&b"ftyp"[..], b"moov", b"wide", b"mdat", b"free"].contains(&x)) && b.get(8..12) != Some(b"avif") && b.get(8..12) != Some(b"heic");
    let pack = |i: &image::RgbImage| -> R<Arc<Tex>> { let mut o = vec![]; image::codecs::jpeg::JpegEncoder::new_with_quality(&mut o, 84).encode_image(i).map_err(|e| e.to_string())?; Ok(Arc::new(Tex { name: name.clone(), bytes: o, id: new_id() })) };
    if !film {
        let i = image::load_from_memory(&b).map_err(|_| "that isn't a picture or video Real can open. PNG, JPEG, WebP, BMP, MP4 and MOV work")?;
        let i = if i.width().max(i.height()) > 1600 { i.resize(1600, 1600, image::imageops::FilterType::Triangle) } else { i };
        return Ok(Ref { frames: vec![pack(&i.to_rgb8())?], name, every: 0.0 });
    }
    let p = crate::files::scratch(&format!("reference-{}.mp4", new_id())).ok_or("there is nowhere to keep that video")?;
    std::fs::write(&p, b).map_err(|e| e.to_string())?;
    let r = crate::video::read(&p, 240, 10.0, 560).or_else(|e| crate::files::stills(&p, 240, 10.0, 560).ok_or(e));
    let _ = std::fs::remove_file(&p);
    let c = r?;
    Ok(Ref { frames: c.frames.iter().map(pack).collect::<R<_>>()?, name, every: c.every })
}
/// What an AI is shown of a reference.
pub fn show(r: &Ref, from: f32, to: Option<f32>) -> R<(String, String)> {
    let im = |t: &Tex| image::load_from_memory(&t.bytes).map(|i| { let i = i.to_rgb8(); egui::ColorImage::from_rgb([i.width() as usize, i.height() as usize], &i) }).map_err(|e| e.to_string());
    if r.frames.len() == 1 { return Ok((format!("The reference picture {}. Match its proportions, silhouette, colors and materials, then compare your own pictures with it.", r.name), jpeg_of(&im(&r.frames[0])?, 1400)?)); }
    let all = r.frames.len() as f32 * r.every;
    let to = to.unwrap_or(all).min(all);
    if from >= to { return Err(format!("that video is {all:.1} seconds long")); }
    let n = (((to - from) / r.every).ceil() as usize).clamp(1, 12);
    let at: Vec<f32> = (0..n).map(|i| from + (to - from) * i as f32 / n as f32).collect();
    let l = at.iter().map(|t| im(&r.frames[((t / r.every) as usize).min(r.frames.len() - 1)])).collect::<R<Vec<_>>>()?;
    let across = if l[0].size[0] > l[0].size[1] { 3 } else { 4 };
    Ok((format!("{n} moments from the reference video {} ({all:.1} seconds long), in order, {across} to a row, at {} seconds. Ask for a shorter stretch with start and end to see its motion closely.", r.name, at.iter().map(|t| format!("{t:.2}")).collect::<Vec<_>>().join(", ")), jpeg_of(&craft::sheet(&l, across), 1600)?))
}
fn see(ed: &mut Editor, a: &Value) -> R<Out> {
    let names = ed.scene.refs.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ");
    let i = match a["name"].as_str() { Some(n) => ed.scene.refs.iter().position(|r| r.name.eq_ignore_ascii_case(n)), None => ed.scene.refs.len().checked_sub(1) };
    let i = i.ok_or_else(|| if names.is_empty() { "There are no references yet. Use add_reference, or ask the user to add one under View".to_string() } else { format!("There is no reference by that name. There are: {names}") })?;
    if a["remove"] == true { ed.push("Remove Reference"); let r = ed.scene.refs.remove(i); return Ok(Out::Text(format!("Removed {}.", r.name))); }
    let f = |k: &str| a[k].as_f64().map(|x| x as f32).filter(|x| *x >= 0.0);
    let (t, p) = show(&ed.scene.refs[i], f("start").unwrap_or(0.0), f("end"))?;
    Ok(Out::Pic(t, p))
}

fn find(ed: &Editor, n: &Option<String>) -> R<u64> {
    let n = n.as_deref().ok_or("name the object")?;
    ed.scene.objects.iter().find(|o| o.name == n).or_else(|| ed.scene.objects.iter().find(|o| o.name.eq_ignore_ascii_case(n))).map(|o| o.id).ok_or_else(|| {
        let l: Vec<_> = ed.scene.objects.iter().take(40).map(|o| o.name.as_str()).collect();
        format!("there is no object called \"{n}\". The scene has: {}", if l.is_empty() { "nothing".into() } else { l.join(", ") })
    })
}
fn sane(v: Vec3, what: &str) -> R<Vec3> { if v.is_finite() && v.abs().max_element() <= 1e5 { Ok(v) } else { Err(format!("{what} is out of range")) } }
/// Changes an effect's layers. A layer that is already there keeps whatever isn't mentioned.
fn effect(e: &mut Effect, l: Vec<serde_json::Map<String, Value>>, length: Option<f32>) -> R<()> {
    if let Some(n) = length { e.length = n; }
    for mut set in l {
        let name = set.get("name").and_then(Value::as_str).ok_or("every layer needs a name")?.trim().to_string();
        let old = e.layers.iter().position(|x| x.name.eq_ignore_ascii_case(&name));
        if set.remove("remove") == Some(Value::Bool(true)) { e.layers.remove(old.ok_or_else(|| format!("there is no layer called \"{name}\""))?); continue; }
        let mut v = serde_json::to_value(old.map(|i| e.layers[i].clone()).unwrap_or_default()).unwrap();
        for (k, x) in set { v[k] = x; }
        let n = serde_json::from_value(v).map_err(|m| format!("layer \"{name}\": {m}"))?;
        match old { Some(i) => e.layers[i] = n, None => e.layers.push(n) }
    }
    if e.layers.is_empty() { return Err("an effect needs a preset or at least one layer".into()); }
    if e.layers.len() > crate::vfx::MAX_LAYERS { return Err(format!("an effect can have {} layers at most", crate::vfx::MAX_LAYERS)); }
    e.limit();
    Ok(())
}
fn unit(v: f32, what: &str) -> R<f32> { if (0.0..=1.0).contains(&v) { Ok(v) } else { Err(format!("{what} must be from 0 to 1")) } }
fn color(s: &str) -> R<[f32; 3]> {
    let h = s.trim_start_matches('#');
    let n = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6 && h.is_ascii()).ok_or("color must look like #C0392B")?;
    Ok([16, 8, 0].map(|k| ((n >> k) & 255) as f32 / 255.0))
}

/// Everything about placing and painting that several steps share.
fn dress(ed: &mut Editor, id: u64, s: &Step, rename: bool) -> R<()> {
    let name = s.name.as_deref().map(str::trim).filter(|n| rename && !n.is_empty()).map(|n| n.chars().take(80).collect::<String>());
    let name = name.map(|n| if ed.scene.get(id).unwrap().name == n { n } else { ed.scene.unique_name(&n) });
    let o = ed.scene.get_mut(id).unwrap();
    if let Some(n) = name { o.name = n; }
    if let Some(r) = s.rotation { o.rot = sane(r, "rotation")? / (180.0 / std::f32::consts::PI); }
    if let Some(k) = s.scale {
        if o.fx.is_none() { return Err("scale is for effects. Use size for other objects".into()); }
        o.scale = Vec3::splat(Some(k).filter(|k| (0.01..=100.0).contains(k)).ok_or("scale must be from 0.01 to 100")?);
    }
    if let Some(l) = &mut o.lamp {
        if s.size.is_some() { return Err("lights take range and brightness, not size".into()); }
        if let Some(c) = &s.color { l.color = color(c)?; }
        if let Some(k) = s.light { l.kind = k; }
        if let Some(v) = s.brightness { l.power = v; }
        if let Some(v) = s.range { l.range = v; }
        if let Some(v) = s.angle { l.angle = v; }
        l.limit();
    }
    if o.fx.is_some() && (s.size.is_some() || s.color.is_some()) { return Err("effects take scale and layer colors, not size and color".into()); }
    if let Some(z) = s.size {
        let z = sane(z, "size")?;
        if z.min_element() < 0.0 { return Err("size can't be negative".into()); }
        let (a, b) = o.mesh.bounds();
        for i in 0..3 { let k = b[i] - a[i]; if k > 1e-6 { o.scale[i] = z[i].max(1e-3) / k; } }
    }
    if let Some(p) = s.position {
        // Positions mean the middle of the shape, wherever its origin happens to be.
        let (a, b) = o.mesh.bounds();
        o.pos = sane(p, "position")? - o.quat() * ((a + b) * 0.5 * o.scale);
    }
    if let Some(v) = s.visible { o.visible = v; }
    if s.color.is_some() || s.metallic.is_some() || s.roughness.is_some() || s.glow.is_some() || s.opacity.is_some() {
        let c = s.color.as_deref().map(color).transpose()?;
        for m in &mut o.mats {
            if let Some(c) = c { m.color[..3].copy_from_slice(&c); }
            if let Some(v) = s.metallic { m.metallic = unit(v, "metallic")?; }
            if let Some(v) = s.roughness { m.roughness = unit(v, "roughness")?; }
            if let Some(v) = s.glow { m.emission = Some(v).filter(|v| (0.0..=100.0).contains(v)).ok_or("glow must be from 0 to 100")?; }
            if let Some(v) = s.opacity { m.color[3] = unit(v, "opacity")?; }
        }
    }
    if let Some(v) = s.smooth { Arc::make_mut(&mut o.mesh).faces.iter_mut().for_each(|f| f.smooth = v); }
    Ok(())
}
fn put(ed: &mut Editor, base: &str, m: Mesh, prim: Option<Prim>, s: &Step) -> R<Option<u64>> {
    let mut o = Object::new(&ed.scene.unique_name(base), m);
    o.prim = prim;
    let id = o.id;
    ed.scene.objects.push(o);
    dress(ed, id, s, true)?;
    Ok(Some(id))
}

/// A drawn outline has to be a simple loop: enough corners, and no edge crossing another.
fn outline_ok(p: &[glam::Vec2]) -> R<()> {
    let n = p.len();
    if !(3..=400).contains(&n) || p.iter().any(|q| !q.is_finite() || q.abs().max_element() > 1e5) { return Err("an outline needs 3 to 400 points".into()); }
    let turn = |a: glam::Vec2, b: glam::Vec2, c: glam::Vec2| (b - a).perp_dot(c - a);
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if a.distance(b) < 1e-6 { return Err(format!("outline points {i} and {} are in the same place", (i + 1) % n)); }
        for j in i + 2..n {
            if i == 0 && j == n - 1 { continue; }
            let (c, d) = (p[j], p[(j + 1) % n]);
            if turn(a, b, c) * turn(a, b, d) < 0.0 && turn(c, d, a) * turn(c, d, b) < 0.0 { return Err(format!("the outline crosses itself near points {i} and {j}")); }
        }
    }
    Ok(())
}

/// Settings from the outside, held to the same limits as the sliders.
fn limit(m: &mut Mod) -> R<()> {
    use Mod::*;
    fn f(v: &mut f32, a: f32, b: f32) { *v = if v.is_finite() { v.clamp(a, b) } else { a }; }
    match m {
        Subsurf { levels } => *levels = (*levels).min(4),
        Mirror { merge, .. } => f(merge, 0.0, 1.0),
        Array { count, offset, .. } => { *count = (*count).clamp(1, 200); *offset = sane(*offset, "offset")?; }
        RadialArray { count, axis, angle } => { *count = (*count).clamp(1, 200); *axis = (*axis).min(2); f(angle, -3600.0, 3600.0); }
        Solidify { thickness, offset } => { f(thickness, -1e3, 1e3); f(offset, -1.0, 1.0); }
        Mod::Bevel { width, segs, angle } => { f(width, 0.0, 1e3); *segs = (*segs).clamp(1, 12); f(angle, 0.0, 180.0); }
        Decimate { ratio } => f(ratio, 0.01, 1.0),
        Remesh { res } => *res = (*res).clamp(8, 120),
        Smooth { factor, iters } => { f(factor, 0.0, 1.0); *iters = (*iters).min(50); }
        SimpleDeform { axis, amount, .. } => { *axis = (*axis).min(2); f(amount, -3600.0, 3600.0); }
        Displace { strength, scale, .. } => { f(strength, -1e3, 1e3); f(scale, 0.001, 1e3); }
        Cast { factor } => f(factor, -2.0, 2.0),
        Wireframe { thickness } => f(thickness, 0.0001, 1e3),
        Skin { radius, sides, smooth } => { f(radius, 0.0001, 1e3); *sides = (*sides).clamp(3, 32); *smooth = (*smooth).min(3); }
        Screw { angle, steps, height } => { f(angle, -36000.0, 36000.0); *steps = (*steps).clamp(1, 256); f(height, -1e4, 1e4); }
        Weld { dist } => f(dist, 0.0, 1e3),
        Boolean { .. } | Triangulate => {}
    }
    Ok(())
}
fn modifier(name: &str, set: Option<serde_json::Map<String, Value>>) -> R<Mod> {
    let mut found = None;
    for m in Mod::all() {
        let v = serde_json::to_value(&m).unwrap();
        let tag = v.as_str().map(String::from).or_else(|| v.as_object().and_then(|o| o.keys().next().cloned())).unwrap();
        if tag == name && name != "Boolean" { found = Some(v); }
    }
    let mut v = found.ok_or_else(|| format!("there is no modifier called \"{name}\""))?;
    for (k, x) in set.unwrap_or_default() {
        let Some(o) = v.get_mut(name).and_then(Value::as_object_mut) else { return Err(format!("{name} has no settings")) };
        if !o.contains_key(&k) { return Err(format!("{name} has no setting \"{k}\". It has: {}", o.keys().cloned().collect::<Vec<_>>().join(", "))); }
        o.insert(k, x);
    }
    let mut m: Mod = serde_json::from_value(v).map_err(|e| format!("bad settings for {name}: {e}"))?;
    limit(&mut m)?;
    Ok(m)
}

fn step(ed: &mut Editor, s: Step) -> R<Option<u64>> {
    if ed.scene.objects.len() >= 5000 && matches!(s.op.as_str(), "add" | "text" | "mesh" | "outline" | "lathe" | "pipe" | "duplicate" | "effect" | "sculpt" | "loft" | "sweep" | "along" | "scatter") { return Err("the scene is full".into()); }
    match s.op.as_str() {
        "add" => {
            let p = s.shape.ok_or("say which shape to add")?;
            let mut o = p.defaults();
            if let Some(n) = s.segments { o.seg = n.clamp(1, 128); }
            if let Some(n) = s.rings { o.rings = n.clamp(1, 64); }
            if let Some(n) = s.inner { o.inner = Some(n).filter(|n| (0.0..=0.98).contains(n)).ok_or("inner must be from 0 to 0.98")?; }
            put(ed, p.name(), build(p, &o), Some(p), &s)
        }
        "text" => {
            let t = s.text.as_deref().map(str::trim).filter(|t| !t.is_empty() && t.chars().count() <= 200).ok_or("text must have 1 to 200 characters")?;
            let m = text(t, 1.0, 0.2);
            if m.faces.is_empty() { return Err("the font has none of those characters".into()); }
            put(ed, "Text", m, None, &s)
        }
        "mesh" => {
            let n = s.vertices.len();
            if n < 3 || n > 100_000 || s.faces.is_empty() || s.faces.len() > 200_000 { return Err("a mesh needs 3 to 100,000 vertices and 1 to 200,000 faces".into()); }
            let mut m = Mesh::default();
            for v in &s.vertices { m.pos.push(sane(*v, "a vertex")?); }
            for (i, f) in s.faces.iter().enumerate() {
                let mut u = f.clone(); u.sort_unstable(); u.dedup();
                if f.len() < 3 || f.len() > 256 || u.len() != f.len() || *u.last().unwrap() as usize >= n { return Err(format!("face {i} must use at least 3 different vertices, numbered 0 to {}", n - 1)); }
                m.face(f);
            }
            ops::uv_box(&mut m, None, 0.5);
            put(ed, "Mesh", m, None, &s)
        }
        "outline" => {
            let mut p = s.points.clone();
            if p.len() > 1 && p[0].distance(p[p.len() - 1]) < 1e-5 { p.pop(); }
            outline_ok(&p)?;
            let d = s.amount.unwrap_or(1.0);
            if !(1e-4..=1e4).contains(&d) { return Err("amount, the thickness, must be above 0".into()); }
            if (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f32>() < 0.0 { p.reverse(); }
            let (mut m, n) = (Mesh::default(), p.len() as u32);
            for z in [0.0, d] { m.pos.extend(p.iter().map(|q| q.extend(z))); }
            m.face(&(0..n).rev().collect::<Vec<_>>());
            m.face(&(n..n * 2).collect::<Vec<_>>());
            for i in 0..n { let j = (i + 1) % n; m.face(&[i, j, j + n, i + n]); }
            ops::uv_box(&mut m, None, 0.5);
            put(ed, "Shape", m, None, &s)
        }
        "lathe" => {
            let mut p = s.points.clone();
            if !(2..=256).contains(&p.len()) || p.iter().any(|q| !q.is_finite() || q.x < 0.0 || q.abs().max_element() > 1e5) { return Err("a lathe needs 2 to 256 points as [radius, height], with radius 0 or more".into()); }
            // Close both ends on the axis, so the result is always solid.
            if p[0].x > 1e-6 { p.insert(0, glam::Vec2::new(0.0, p[0].y)); }
            let e = p[p.len() - 1];
            if e.x > 1e-6 { p.push(glam::Vec2::new(0.0, e.y)); }
            p.dedup_by(|a, b| a.distance(*b) < 1e-6);
            if p.len() < 3 || p[1..p.len() - 1].iter().any(|q| q.x <= 1e-6) { return Err("only the first and last points of a lathe may touch the axis".into()); }
            let (n, r) = (s.segments.unwrap_or(32).clamp(3, 128), p.len() as u32 - 2);
            let mut m = Mesh::default();
            m.pos.push(Vec3::new(0.0, 0.0, p[0].y));
            for q in &p[1..p.len() - 1] { for i in 0..n { let a = i as f32 / n as f32 * std::f32::consts::TAU; m.pos.push(Vec3::new(a.cos() * q.x, a.sin() * q.x, q.y)); } }
            m.pos.push(Vec3::new(0.0, 0.0, p[p.len() - 1].y));
            let (at, top) = (|k: u32, i: u32| 1 + k * n + i % n, 1 + r * n);
            for i in 0..n {
                m.face(&[0, at(0, i + 1), at(0, i)]);
                for k in 1..r { m.face(&[at(k - 1, i), at(k - 1, i + 1), at(k, i + 1), at(k, i)]); }
                m.face(&[at(r - 1, i), at(r - 1, i + 1), top]);
            }
            if m.volume() < 0.0 { m.faces.iter_mut().for_each(|f| { f.v.reverse(); f.uv.reverse(); }); }
            m.faces.iter_mut().for_each(|f| f.smooth = true);
            ops::uv_box(&mut m, None, 0.5);
            put(ed, "Turned", m, None, &s)
        }
        "pipe" => {
            let n = s.vertices.len();
            if !(2..=512).contains(&n) { return Err("a pipe needs 2 to 512 vertices along its path".into()); }
            let mut m = Mesh::default();
            for v in &s.vertices { m.pos.push(sane(*v, "a vertex")?); }
            if s.vertices.windows(2).any(|w| w[0].distance(w[1]) < 1e-5) { return Err("two vertices in a row are in the same place".into()); }
            m.loose = (1..n as u32).map(|i| [i - 1, i]).collect();
            let mut o = Object::new("Pipe", m);
            let radius = Some(s.radius.unwrap_or(0.1)).filter(|r| (1e-4..=1e3).contains(r)).ok_or("radius must be above 0")?;
            o.mods.push(Modifier { on: true, m: Mod::Skin { radius, sides: s.segments.unwrap_or(16).clamp(3, 32), smooth: if s.smooth == Some(false) { 0 } else { 2 } } });
            let m = ed.scene.eval(&o);
            if m.faces.is_empty() { return Err("that path has no length".into()); }
            put(ed, "Pipe", m, None, &s)
        }
        "effect" => {
            let start = match s.preset.as_deref() { Some(p) => Some(crate::vfx::preset(p).ok_or_else(|| format!("there is no preset called \"{p}\". There are: {}", crate::vfx::PRESETS.join(", ")))?), None => None };
            let id = match &s.object {
                Some(_) => { let id = find(ed, &s.object)?; if ed.scene.get(id).unwrap().fx.is_none() { return Err("that object isn't an effect. Leave object out to make a new one".into()); } id }
                None => {
                    if ed.scene.objects.iter().filter(|o| o.fx.is_some()).count() >= 40 { return Err("there are already 40 effects".into()); }
                    let o = Object::effect(&ed.scene.unique_name(s.preset.as_deref().unwrap_or("Effect")), Effect { length: 3.0, layers: vec![] });
                    let id = o.id; ed.scene.objects.push(o); id
                }
            };
            let mut e = start.unwrap_or_else(|| (**ed.scene.get(id).unwrap().fx.as_ref().unwrap()).clone());
            effect(&mut e, s.layers.clone(), s.length)?;
            ed.scene.get_mut(id).unwrap().fx = Some(Arc::new(e));
            dress(ed, id, &s, true)?;
            Ok(Some(id))
        }
        "light" => {
            let id = match &s.object {
                Some(_) => { let id = find(ed, &s.object)?; if ed.scene.get(id).unwrap().lamp.is_none() { return Err("that object isn't a light. Leave object out to make a new one".into()); } id }
                None => {
                    if ed.scene.objects.iter().filter(|o| o.lamp.is_some()).count() >= 40 { return Err("there are already 40 lights".into()); }
                    let k = s.light.unwrap_or(crate::light::Bulb::Point);
                    let o = Object::light(&ed.scene.unique_name(if k == crate::light::Bulb::Spot { "Spotlight" } else { "Light" }), crate::light::Lamp::new(k));
                    let id = o.id; ed.scene.objects.push(o); id
                }
            };
            dress(ed, id, &s, true)?;
            Ok(Some(id))
        }
        "lighting" => {
            let k = &mut ed.scene.sky;
            if let Some(t) = s.time_of_day { k.time = Some(t).filter(|t| (0.0..=24.0).contains(t)).ok_or("time_of_day must be from 0 to 24")?; }
            if let Some(v) = s.sun { k.sun = Some(v).filter(|t| (0.0..=5.0).contains(t)).ok_or("sun must be from 0 to 5")?; }
            if let Some(v) = s.shadows { k.shadows = v; }
            if let Some(v) = s.baseplate { k.base = v; }
            k.limit();
            Ok(None)
        }
        "attach" => {
            let id = find(ed, &s.object)?;
            if s.to.is_none() && s.joint.is_none() { return Err("give to, joint or both".into()); }
            if let Some(n) = &s.to {
                let to = if n.is_empty() { None } else { Some(find(ed, &s.to)?) };
                if to.is_some_and(|t| ed.scene.under(t, id)) { return Err("that would attach an object to itself".into()); }
                ed.scene.get_mut(id).unwrap().attach = to;
            }
            joint(ed.scene.get_mut(id).unwrap(), s.joint)?;
            Ok(Some(id))
        }
        "animate" => {
            use crate::anim::*;
            if let Some(n) = s.length { ed.scene.clip.length = (Some(n).filter(|n| (0.1..=120.0).contains(n)).ok_or("length must be from 0.1 to 120 seconds")? * FPS).round() as u32; }
            if let Some(v) = s.looped { ed.scene.clip.looped = v; }
            if s.object.is_none() && s.keys.is_empty() { return if s.length.is_some() || s.looped.is_some() { Ok(None) } else { Err("give an object and its keys".into()) }; }
            let id = find(ed, &s.object)?;
            joint(ed.scene.get_mut(id).unwrap(), s.joint)?;
            if s.keys.len() > 1000 { return Err("that is too many keys".into()); }
            let r = ed.scene.get(id).unwrap().quat();
            let mut l: Vec<(f32, Vec3, Key)> = vec![];
            for k in &s.keys {
                if !(0.0..=120.0).contains(&k.time) { return Err("key times must be from 0 to 120 seconds".into()); }
                let turn = sane(k.turn.unwrap_or_default(), "turn")?;
                let t = turn / (180.0 / std::f32::consts::PI);
                let q = glam::Quat::from_euler(glam::EulerRot::ZYX, t.z, t.y, t.x);
                let scale = sane(k.scale.unwrap_or(Vec3::ONE), "scale")?;
                if scale.min_element() < 0.0 { return Err("scale can't be negative".into()); }
                l.push((k.time, turn, Key { f: (k.time * FPS).round() as u32, pos: r.inverse() * sane(k.shift.unwrap_or_default(), "move")?, rot: (r.inverse() * q * r).normalize(), scale: scale.max(Vec3::splat(1e-3)), ease: k.ease.unwrap_or_default(), dir: k.way.unwrap_or_default() }));
            }
            l.sort_by_key(|k| k.2.f);
            if let Some(w) = l.windows(2).find(|w| w[0].2.f == w[1].2.f) { return Err(format!("two keys share the time {}", w[0].0)); }
            // Turns take the shortest way round, so a bigger one needs a stop in between.
            if let Some(w) = l.windows(2).find(|w| (w[1].1 - w[0].1).abs().max_element() >= 180.0) { return Err(format!("the turn between {} and {} seconds is 180 degrees or more. Add a key in between, such as every 90 degrees", w[0].0, w[1].0)); }
            if let Some(k) = l.last() { ed.scene.clip.length = ed.scene.clip.length.max(k.2.f); }
            ed.scene.get_mut(id).unwrap().keys = l.into_iter().map(|k| k.2).collect();
            Ok(Some(id))
        }
        "sculpt" => {
            if s.shapes.is_empty() || s.shapes.len() > 200 { return Err("give between 1 and 200 shapes".into()); }
            let coat = forge::Coat { base: s.color.clone().unwrap_or("#CCCCCC".into()), soft: s.soft.filter(|x| (0.0..=1000.0).contains(x)), fur: s.fur.filter(|x| x.is_finite()).unwrap_or(0.0).clamp(0.0, 100.0), count: s.count, scales: s.scales.filter(|x| x.is_finite()).unwrap_or(0.0).clamp(0.0, 100.0), comb: s.comb.map(|c| sane(c, "comb")).transpose()?.unwrap_or(Vec3::ZERO) };
            let (m, skin) = forge::sculpt(&s.shapes, s.blend.unwrap_or(0.1).clamp(0.0, 100.0), s.detail.unwrap_or(80), s.bumps.filter(|b| b.is_finite()).unwrap_or(0.0).clamp(-100.0, 100.0), s.bump_size.filter(|b| b.is_finite()).unwrap_or(0.5).max(0.01), s.seed.unwrap_or(1), &coat)?;
            let id = put(ed, "Sculpt", m, None, &s)?;
            if let (Some(b), Some(i)) = (skin, id) { for x in &mut ed.scene.get_mut(i).unwrap().mats { x.color = [1.0, 1.0, 1.0, x.color[3]]; if s.roughness.is_none() { x.roughness = 0.85; } x.tex = Some(Arc::new(Tex { name: "Coat".into(), bytes: b.clone(), id: new_id() })); } }
            Ok(id)
        }
        "loft" => {
            if s.sections.len() > 200 { return Err("that is too many sections".into()); }
            let sides = s.segments.unwrap_or(28).clamp(3, 128) as usize;
            let m = forge::loft(&s.sections, sides, if s.curved == Some(false) { 1 } else { 8 }, s.closed.unwrap_or(false), s.smooth.unwrap_or(true))?;
            put(ed, "Body", m, None, &s)
        }
        "sweep" => {
            outline_ok(&s.points)?;
            let p = path(&s, 0)?;
            let m = forge::sweep(&s.points, &p, s.closed.unwrap_or(false), s.twist.filter(|t| t.is_finite()).unwrap_or(0.0), s.taper.unwrap_or(1.0).clamp(0.0, 100.0))?;
            put(ed, "Sweep", m, None, &s)
        }
        "along" | "scatter" => {
            let id = find(ed, &s.object)?;
            let o = ed.scene.get(id).unwrap().clone();
            if o.soft() { return Err("effects and lights can't be copied this way".into()); }
            let n = s.count.unwrap_or(20).clamp(1, 5000);
            let at = if s.op == "along" { let p = path(&s, n)?; craft::along(&p, s.closed.unwrap_or(false), s.upright.unwrap_or(false)) } else {
                let on = ed.scene.get(find(ed, &s.on)?).unwrap();
                if on.soft() || on.id == id { return Err("on must be another object with a surface".into()); }
                let mut m = ed.scene.eval(on); m.transform(on.mat());
                let z = s.sizes.unwrap_or([0.8, 1.2]);
                if !z.iter().all(|z| (0.001..=1000.0).contains(z)) || z[0] > z[1] { return Err("sizes must be [smallest, biggest]".into()); }
                craft::scatter(&m, n, s.seed.unwrap_or(1), z, s.upright.unwrap_or(false), s.spacing.unwrap_or(0.0).max(0.0), s.steep.unwrap_or(60.0))
            };
            if at.is_empty() { return Err("there was nowhere to put them".into()); }
            let (m, mats) = craft::copies(&ed.scene, &o, &at)?;
            if s.position.is_some() || s.rotation.is_some() || s.size.is_some() { return Err("the copies go where the path or surface is, so leave out position, rotation and size".into()); }
            let name = s.name.clone().unwrap_or(format!("{} copies", o.name));
            let mut k = Object::new(&ed.scene.unique_name(&name), m);
            (k.mats, k.smooth_angle) = (mats, o.smooth_angle);
            let new = k.id;
            ed.scene.objects.push(k);
            dress(ed, new, &s, false)?;
            Ok(Some(new))
        }
        "texture" => {
            let id = find(ed, &s.object)?;
            if ed.scene.get(id).unwrap().soft() { return Err("effects and lights can't have textures".into()); }
            if s.preset.as_deref() == Some("None") { let o = ed.scene.get_mut(id).unwrap(); o.mats.iter_mut().for_each(|m| m.tex = None); dress(ed, id, &s, false)?; return Ok(Some(id)); }
            let mut t = match &s.preset { Some(p) => crate::tex::preset(p).ok_or_else(|| format!("there is no texture called \"{p}\". There are: {}", crate::tex::PRESETS.join(", ")))?, None => { if s.paint.is_empty() { return Err("give a preset or paint layers".into()); } Default::default() } };
            if let Some(b) = &s.base { t.base = b.clone(); }
            t.layers.extend(s.paint.iter().cloned());
            if let Some(k) = s.repeat { t.size = k; }
            t.check()?;
            // The same texture is drawn once and shared.
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            serde_json::to_string(&(&t.base, &t.layers)).unwrap().hash(&mut h);
            let name = format!("{} {:08x}", s.preset.as_deref().unwrap_or("Custom"), h.finish() as u32);
            let tex = ed.scene.objects.iter().flat_map(|o| &o.mats).filter_map(|m| m.tex.as_ref()).find(|x| x.name == name).cloned().unwrap_or_else(|| Arc::new(crate::tex::tex(&name, &t)));
            let o = ed.scene.get_mut(id).unwrap();
            let k = o.scale.abs().max(Vec3::splat(1e-6));
            let m = Arc::make_mut(&mut o.mesh);
            // Laid on at its real size, however the object is stretched. Swept parts keep running along their length.
            m.pos.iter_mut().for_each(|p| *p *= k);
            ops::uv_box(m, None, 1.0 / t.size);
            m.pos.iter_mut().for_each(|p| *p /= k);
            o.prim = None;
            for x in &mut o.mats { x.tex = Some(tex.clone()); x.color = [1.0, 1.0, 1.0, x.color[3]]; (x.roughness, x.metallic) = (t.roughness, t.metallic); }
            dress(ed, id, &s, false)?;
            Ok(Some(id))
        }
        "motion" => {
            use crate::anim::*;
            let id = find(ed, &s.object)?;
            joint(ed.scene.get_mut(id).unwrap(), s.joint)?;
            let len = ed.scene.clip.length as f32 / FPS;
            let (a, b) = (s.start.unwrap_or(0.0), s.end.unwrap_or(len));
            if !(0.0..=120.0).contains(&a) || !(0.0..=120.0).contains(&b) { return Err("start and end must be from 0 to 120 seconds".into()); }
            let o = ed.scene.get(id).unwrap();
            let l = craft::motion(&craft::Motion { kind: s.motion.as_deref().ok_or("say which motion")?, axis: s.axis.unwrap_or(Vec3::Z), amount: s.amount.filter(|a| a.is_finite()), times: s.times.unwrap_or(1), offset: s.offset.filter(|o| o.is_finite()).unwrap_or(0.0), from: a, to: b }, o.quat())?;
            ed.scene.clip.length = ed.scene.clip.length.max(l.last().map_or(0, |k| k.f));
            ed.scene.get_mut(id).unwrap().keys = l;
            Ok(Some(id))
        }
        "rig" => { let id = find(ed, &s.object)?; if s.bones.is_empty() { let to = find(ed, &s.to).map_err(|_| "give bones, or to with a model whose bones this should share")?; crate::rig::share(&mut ed.scene, id, to)?; return Ok(Some(id)); } crate::rig::rig(&mut ed.scene, id, &s.bones)?; Ok(Some(id)) }
        "act" => {
            let id = find(ed, &s.object)?;
            let a = s.start.unwrap_or(0.0);
            let b = s.end.unwrap_or((ed.scene.clip.length as f32 / crate::anim::FPS).max(a + 0.5));
            if !(0.0..=120.0).contains(&a) || !(0.0..=120.0).contains(&b) { return Err("start and end must be from 0 to 120 seconds".into()); }
            let land = crate::rig::act(&mut ed.scene, id, &crate::rig::Act { kind: s.act.as_deref().ok_or("say which act")?, from: a, to: b, times: s.times, amount: s.amount.filter(|a| a.is_finite()).unwrap_or(1.0), distance: s.distance.filter(|d| (0.0..=1000.0).contains(d)).unwrap_or(0.0), dir: s.direction.map(|d| sane(d, "direction")).transpose()?.unwrap_or(-Vec3::Y) })?;
            if !land.is_empty() { ed.told.push(format!("{} lands its feet at {} seconds. Give those as plays to a footstep sound.", s.object.as_deref().unwrap_or(""), land.iter().take(60).map(|t| t.to_string()).collect::<Vec<_>>().join(", "))); }
            Ok(Some(id))
        }
        "car" => {
            let body = find(ed, &s.object)?;
            let mut c = match s.settings { Some(m) => { if let Some(k) = m.keys().find(|k| !["speed", "power", "springs", "shocks", "travel", "steer", "grip", "drive"].contains(&k.as_str())) { return Err(format!("a car has no setting called {k}")); } crate::drive::Car::deserialize(Value::Object(m)).map_err(|e| format!("settings: {e}"))? } None => Default::default() };
            c.body = body;
            c.wheels = s.wheels.iter().map(|w| find(ed, &Some(w.clone()))).collect::<R<_>>()?;
            for o in &s.opens { let id = find(ed, &Some(o.object.clone()))?; joint(ed.scene.get_mut(id).unwrap(), o.joint)?; c.opens.push(crate::drive::Open { id, turn: sane(o.turn, "turn")? }); }
            crate::drive::gather(&mut ed.scene, c)?;
            ed.told.push("It is a car now. The user can press Drive in Real, the drive op makes test drives, and roblox_car gives its Roblox code.".into());
            Ok(Some(body))
        }
        "drive" => {
            let secs = s.length.unwrap_or(8.0);
            if !(1.0..=30.0).contains(&secs) { return Err("length must be from 1 to 30 seconds".into()); }
            let t = crate::drive::film(&mut ed.scene, s.act.as_deref().unwrap_or("bumps"), secs, s.amount.filter(|a| a.is_finite()), s.on.as_deref() != Some("nothing"))?;
            ed.told.push(t);
            Ok(ed.scene.car.as_ref().map(|c| c.body))
        }
        "follow" => {
            use crate::anim::*;
            let id = find(ed, &s.object)?;
            joint(ed.scene.get_mut(id).unwrap(), s.joint)?;
            let (a, b) = (s.start.unwrap_or(0.0), s.end.unwrap_or(ed.scene.clip.length as f32 / FPS));
            if !(0.0..=120.0).contains(&a) || !(0.0..=120.0).contains(&b) || b - a < 0.1 { return Err("start and end must be from 0 to 120 seconds, with end after start".into()); }
            let p = path(&s, (((b - a) * 20.0) as usize).clamp(24, 900))?;
            let l = craft::follow(&p, s.closed.unwrap_or(false), ed.scene.get(id).unwrap(), a, b, s.face.unwrap_or(true), s.coast.unwrap_or(false));
            ed.scene.clip.length = ed.scene.clip.length.max(l.last().map_or(0, |k| k.f));
            ed.scene.get_mut(id).unwrap().keys = l;
            Ok(Some(id))
        }
        "edit" => { let id = find(ed, &s.object)?; dress(ed, id, &s, true)?; Ok(Some(id)) }
        "duplicate" => {
            let mut o = ed.scene.get(find(ed, &s.object)?).unwrap().clone();
            o.id = new_id();
            o.name = ed.scene.unique_name(&o.name);
            let id = o.id;
            ed.scene.objects.push(o);
            dress(ed, id, &s, true)?;
            Ok(Some(id))
        }
        "delete" => { let id = find(ed, &s.object)?; ed.scene.objects.retain(|o| o.id != id); ed.sel.retain(|i| *i != id); Ok(None) }
        "modifier" => {
            let id = find(ed, &s.object)?;
            if ed.scene.get(id).unwrap().soft() { return Err("effects and lights can't have modifiers".into()); }
            let m = modifier(s.modifier.as_deref().ok_or("say which modifier")?, s.settings)?;
            let o = ed.scene.get_mut(id).unwrap();
            if o.mods.len() >= 12 { return Err("that object already has 12 modifiers".into()); }
            o.mods.push(Modifier { on: true, m });
            // Stacked modifiers multiply, so check the total before anything tries to draw it.
            let mut size = ed.scene.get(id).unwrap().mesh.tri_count() as f64;
            for m in &ed.scene.get(id).unwrap().mods { size *= match &m.m { Mod::Subsurf { levels } => 4f64.powi(*levels as i32), Mod::Array { count, .. } | Mod::RadialArray { count, .. } => *count as f64, Mod::Mirror { axis, .. } => 2f64.powi(axis.iter().filter(|a| **a).count() as i32), Mod::Screw { steps, .. } => *steps as f64 * 2.0, Mod::Wireframe { .. } => 8.0, Mod::Skin { sides, .. } => *sides as f64 * 3.0, Mod::Bevel { segs, .. } => 3.0 + *segs as f64 * 2.0, Mod::Solidify { .. } => 2.5, _ => 1.0 }; }
            if size > 3e6 { return Err("that would make too many triangles. Use lower settings".into()); }
            Ok(Some(id))
        }
        "boolean" => {
            let (a, b) = (find(ed, &s.object)?, find(ed, &s.with)?);
            if a == b { return Err("a boolean needs two different objects".into()); }
            if [a, b].iter().any(|i| ed.scene.get(*i).unwrap().mesh.tri_count() > 60_000) { return Err("those objects are too detailed for a boolean. Decimate them first".into()); }
            let op = match s.how.as_deref() { Some("subtract") | None => BoolOp::Difference, Some("union") => BoolOp::Union, Some("intersect") => BoolOp::Intersect, Some(x) => return Err(format!("how can't be \"{x}\"")) };
            ed.sel = vec![b, a];
            let n = ed.toast.len();
            ed.quick_bool(op);
            if let Some(t) = ed.toast.get(n).filter(|t| t.1) { return Err(t.0.to_lowercase()); }
            dress(ed, a, &s, true)?;
            Ok(Some(a))
        }
        "faces" => {
            let id = find(ed, &s.object)?;
            if ed.scene.get(id).unwrap().soft() { return Err("effects and lights have no faces".into()); }
            let side = s.side.as_deref().unwrap_or("all");
            let d = match side { "top" => Vec3::Z, "bottom" => -Vec3::Z, "right" => Vec3::X, "left" => -Vec3::X, "back" => Vec3::Y, "front" => -Vec3::Y, "all" => Vec3::ZERO, x => return Err(format!("there is no side called \"{x}\"")) };
            let m = ed.scene.get(id).unwrap().mesh.clone();
            let f: Vec<usize> = (0..m.faces.len()).filter(|i| side == "all" || m.face_normal(&m.faces[*i]).dot(d) > 0.7).collect();
            // The outermost of them, such as only the very top of a stack.
            let far = |i: usize| { let f = &m.faces[i]; f.v.iter().map(|v| m.pos[*v as usize].dot(d)).sum::<f32>() / f.v.len() as f32 };
            let f = if s.far_only && side != "all" { let k = f.iter().map(|i| far(*i)).fold(f32::MIN, f32::max); let e = m.bounds(); let e = (e.1 - e.0).max_element() * 1e-3; f.into_iter().filter(|i| far(*i) > k - e).collect() } else { f };
            if f.is_empty() { return Err(format!("no faces point to the {side}")); }
            let amt = s.amount.unwrap_or(0.1);
            if !amt.is_finite() || amt.abs() > 1e4 { return Err("amount is out of range".into()); }
            ed.sel = vec![id];
            ed.set_mode(Mode::Edit);
            ed.esel = ops::Sel::from_faces(&m, f.iter().copied());
            let n = ed.toast.len();
            let ok = match s.action.as_deref() {
                Some("extrude") => ed.run(Op::Extrude { dist: amt }),
                Some("scale") => {
                    if amt <= 0.0 { return Err("amount, the scale, must be above 0".into()); }
                    let v = ed.esel.verts();
                    let o = ed.scene.get_mut(id).unwrap();
                    let c = v.iter().map(|i| o.mesh.pos[*i as usize]).sum::<Vec3>() / v.len().max(1) as f32;
                    let k = Arc::make_mut(&mut o.mesh);
                    for i in &v { let p = &mut k.pos[*i as usize]; *p = c + (*p - c) * amt; }
                    true
                }
                Some("inset") => ed.run(Op::Inset { w: amt.max(0.0), depth: 0.0, each: false }),
                Some("bevel") => ed.run(Op::Bevel { w: amt.max(0.0), segs: 3, profile: 0.5 }),
                Some("subdivide") => { if f.len() > 50_000 { return Err("that object is already very detailed".into()); } ed.run(Op::Subdivide { n: 1, smooth: 0.0 }) }
                Some("delete") => { ed.delete_elems(ops::SelMode::Face); true }
                x => return Err(format!("action can't be \"{}\"", x.unwrap_or("empty"))),
            };
            let why = ed.toast.get(n).filter(|t| t.1).map(|t| t.0.to_lowercase());
            ed.set_mode(Mode::Object);
            if !ok || why.is_some() { return Err(why.unwrap_or("that didn't work on those faces".into())); }
            ed.scene.get_mut(id).unwrap().prim = None;
            Ok(Some(id))
        }
        x => Err(format!("there is no step called \"{x}\"")),
    }
}

/// The path a step gives, smooth unless it says otherwise. `n` is how many points to end up with, or 0 to suit its length.
fn path(s: &Step, n: usize) -> R<Vec<Vec3>> {
    if s.vertices.len() < 2 || s.vertices.len() > 5000 { return Err("vertices must give between 2 and 5000 points of the path".into()); }
    for v in &s.vertices { sane(*v, "a path point")?; }
    let closed = s.closed.unwrap_or(false);
    if closed && s.vertices.len() < 3 { return Err("a closed path needs 3 points or more".into()); }
    if n == 0 && s.curved == Some(false) { return Ok(s.vertices.clone()); }
    let n = if n > 0 { n } else { (s.vertices.len() * 8).clamp(16, 1500) };
    if n == 1 { return Ok(vec![s.vertices[0], s.vertices[0] + (s.vertices[1] - s.vertices[0]) * 1e-3]); }
    let p = if s.curved == Some(false) { let mut l = vec![]; let k = s.vertices.len(); for i in 0..if closed { k } else { k - 1 } { for j in 0..24 { l.push(s.vertices[i].lerp(s.vertices[(i + 1) % k], j as f32 / 24.0)); } } if !closed { l.push(s.vertices[k - 1]); } forge::even(&l, closed, n) } else { forge::curve(&s.vertices, closed, n) };
    if p.len() < 2 { return Err("that path has no length".into()); }
    Ok(p)
}

fn hex(c: [f32; 3]) -> String { let c = c.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8); format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]) }
/// Put the point a part turns around at this place in the scene.
fn joint(o: &mut Object, at: Option<Vec3>) -> R<()> {
    let Some(p) = at else { return Ok(()) };
    let q = o.quat().inverse() * (sane(p, "joint")? - o.pos);
    for i in 0..3 { o.joint[i] = if o.scale[i].abs() > 1e-6 { q[i] / o.scale[i] } else { 0.0 }; }
    Ok(())
}

fn describe(ed: &Editor) -> String {
    let scene = ed.scene.resting();
    let r = |v: Vec3| v.to_array().map(|x| (x as f64 * 1000.0).round() / 1000.0);
    let deg = 180.0 / std::f32::consts::PI;
    let more = |o: &Object, mut v: Value| {
        if let Some(a) = o.attach.and_then(|a| scene.get(a)) { v["attached_to"] = json!(a.name); }
        if o.joint != Vec3::ZERO { v["joint"] = json!(r(crate::anim::joint_at(o))); }
        if !o.keys.is_empty() {
            let q = o.quat();
            v["keys"] = o.keys.iter().map(|k| { let (z, y, x) = (q * k.rot * q.inverse()).normalize().to_euler(glam::EulerRot::ZYX); json!({ "time": (k.f as f64 / 60.0 * 1000.0).round() / 1000.0, "move": r(q * k.pos), "turn": r(Vec3::new(x, y, z) * deg), "scale": r(k.scale), "ease": k.ease, "way": k.dir }) }).collect();
        }
        v
    };
    let l: Vec<Value> = scene.objects.iter().take(400).map(|o| {
        if let Some(b) = o.bone { let q = o.quat(); let v = more(o, json!({ "name": o.name, "bone": true, "from": r(o.pos), "to": r(o.pos + q * b) })); return if o.keys.len() > 12 { let mut v = v; v["keys"] = json!(format!("{} keys", o.keys.len())); v } else { v }; }
        if let Some(l) = &o.lamp { return more(o, json!({ "name": o.name, "light": l.kind, "position": r(o.pos), "rotation": r(o.rot * deg), "color": hex(l.color), "brightness": l.power, "range": l.range, "angle": l.angle, "visible": o.visible, "selected": ed.sel.contains(&o.id) })); }
        if let Some(e) = &o.fx { return more(o, json!({ "name": o.name, "position": r(o.pos), "rotation": r(o.rot * (180.0 / std::f32::consts::PI)), "scale": o.even(), "visible": o.visible, "selected": ed.sel.contains(&o.id), "effect": **e })); }
        let (a, b) = o.mesh.bounds();
        let c = o.mats.first().map(|m| m.color).unwrap_or([1.0; 4]);
        more(o, json!({
            "name": o.name, "position": r(o.pos + o.quat() * ((a + b) * 0.5 * o.scale)), "rotation": r(o.rot * (180.0 / std::f32::consts::PI)), "size": r((b - a) * o.scale.abs()),
            "color": hex([c[0], c[1], c[2]]), "texture": o.mats.first().and_then(|m| m.tex.as_ref()).map(|t| &t.name),
            "shape": o.prim.map(|p| format!("{p:?}")), "modifiers": o.mods.iter().map(|m| &m.m).collect::<Vec<_>>(), "faces": o.mesh.faces.len(), "visible": o.visible, "selected": ed.sel.contains(&o.id), "has_bones": o.skin.is_some(),
        }))
    }).collect();
    let k = scene.sky;
    json!({ "object_count": scene.objects.len(), "lighting": { "time_of_day": k.time, "sun": k.sun, "shadows": k.shadows, "baseplate": k.base }, "animation": { "length": scene.clip.length as f64 / 60.0, "looped": scene.clip.looped }, "sounds": scene.sounds.iter().map(|s| json!({ "name": s.name, "length": s.length, "looped": s.looped, "plays": s.plays, "layers": s.layers.iter().map(|l| &l.name).collect::<Vec<_>>() })).collect::<Vec<_>>(), "references": scene.refs.iter().map(|r| json!({ "name": r.name, "seconds": r.frames.len() as f32 * r.every })).collect::<Vec<_>>(), "objects": l }).to_string()
}

pub fn jpeg(i: &egui::ColorImage) -> R<String> { jpeg_of(i, 1100) }
fn jpeg_of(i: &egui::ColorImage, most: u32) -> R<String> { Ok(base64::engine::general_purpose::STANDARD.encode(jpeg_bytes(i, most)?)) }
pub fn jpeg_bytes(i: &egui::ColorImage, most: u32) -> R<Vec<u8>> {
    let rgb: Vec<u8> = i.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    let im = image::RgbImage::from_raw(i.size[0] as u32, i.size[1] as u32, rgb).filter(|i| i.width() > 0 && i.height() > 0).ok_or("The view has no size")?;
    let im = image::DynamicImage::ImageRgb8(im);
    let im = if im.width().max(im.height()) > most { im.resize(most, most, image::imageops::FilterType::Triangle) } else { im };
    let mut b = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 82).encode_image(&im).map_err(|e| e.to_string())?;
    Ok(b)
}
fn half(i: &egui::ColorImage) -> egui::ColorImage {
    let [w, h] = [i.size[0] / 2, i.size[1] / 2];
    egui::ColorImage { size: [w, h], pixels: (0..w * h).map(|k| { let p = k / w * 2 * i.size[0] + k % w * 2; let c = [p, p + 1, p + i.size[0], p + i.size[0] + 1].map(|p| i.pixels[p]); let a = |f: fn(&egui::Color32) -> u8| (c.iter().map(|c| f(c) as u32).sum::<u32>() / 4) as u8; egui::Color32::from_rgb(a(|c| c.r()), a(|c| c.g()), a(|c| c.b())) }).collect() }
}

#[cfg(test)]
mod t {
    use super::*;
    fn go(ed: &mut Editor, v: Value) -> R<String> { match run(ed, "build", &json!({ "steps": v }))? { Out::Text(s) | Out::Pic(s, _) => Ok(s), _ => panic!() } }
    #[test]
    fn animates_and_lights() {
        let mut e = Editor::new(Scene::default());
        go(&mut e, json!([
            { "op": "add", "shape": "Cube", "name": "Arm", "position": [0, 0, 1], "size": [1, 1, 2], "rotation": [0, 0, 90] },
            { "op": "add", "shape": "Cube", "name": "Hand", "position": [0, 0, 2.5], "size": [1, 1, 1] },
            { "op": "attach", "object": "Hand", "to": "Arm" },
            { "op": "animate", "object": "Arm", "joint": [0, 0, 0], "length": 1, "looped": false, "keys": [{ "time": 1, "turn": [0, 90, 0], "ease": "Back", "way": "Out" }, { "time": 0 }] },
            { "op": "light", "light": "Spot", "name": "Beam", "position": [0, 0, 6], "color": "#FF0000", "brightness": 5, "range": 20 },
            { "op": "lighting", "time_of_day": 20, "shadows": false },
        ])).unwrap();
        assert!(e.anim && e.play);
        e.seek(60.0);
        // Falling over around its foot takes the hand along.
        let hand = e.scene.objects.iter().find(|o| o.name == "Hand").unwrap();
        assert!(hand.pos.distance(Vec3::new(2.5, 0.0, 0.0)) < 1e-3, "{}", hand.pos);
        let v: Value = serde_json::from_str(&describe(&e)).unwrap();
        assert_eq!(v["objects"][1]["position"], json!([0.0, 0.0, 2.5]));
        assert_eq!((&v["objects"][1]["attached_to"], &v["objects"][0]["keys"][1]["turn"][1], &v["lighting"]["time_of_day"]), (&json!("Arm"), &json!(90.0), &json!(20.0)));
        assert_eq!(v["objects"][2]["color"], "#FF0000");
        let keys = |e: &Editor| e.scene.objects[0].keys.len();
        for (bad, why) in [
            (json!({ "op": "animate", "object": "Arm", "keys": [{ "time": 0 }, { "time": 1, "turn": [0, 0, 360] }] }), "180"),
            (json!({ "op": "animate", "object": "Arm", "keys": [{ "time": 500 }] }), "120"),
            (json!({ "op": "attach", "object": "Arm", "to": "Hand" }), "itself"),
            (json!({ "op": "faces", "object": "Beam" }), "no faces"),
            (json!({ "op": "lighting", "time_of_day": 99 }), "24"),
        ] { let m = go(&mut e, json!([bad])).unwrap_err(); assert!(m.contains(why), "{m}"); assert_eq!(keys(&e), 2); }
        // Building while the animator is open changes the model, not the pose.
        go(&mut e, json!([{ "op": "edit", "object": "Hand", "position": [0, 0, 3.5] }])).unwrap();
        e.leave_anim();
        assert!(e.scene.objects[1].pos.distance(Vec3::Z * 3.5) < 1e-4);
    }
    #[test]
    fn builds_as_one_undo() {
        let mut e = Editor::new(Scene::default());
        go(&mut e, json!([
            { "op": "add", "shape": "Cube", "name": "Body", "position": [1, 2, 3], "size": [4, 2, 6], "rotation": [0, 0, 90], "color": "#FF8000" },
            { "op": "add", "shape": "Cylinder", "name": "Hole", "position": [1, 2, 3], "size": [1, 1, 9] },
            { "op": "boolean", "object": "Body", "with": "Hole", "how": "subtract" },
            { "op": "faces", "object": "Body", "side": "top", "action": "extrude", "amount": 0.5 },
            { "op": "modifier", "object": "Body", "modifier": "Mirror", "settings": { "axis": [false, true, false] } },
            { "op": "text", "text": "Hi", "position": [0, 0, 5] },
            { "op": "mesh", "name": "Tri", "vertices": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "faces": [[0, 1, 2]] },
            { "op": "duplicate", "object": "Tri", "position": [9, 9, 9] },
        ])).unwrap();
        assert_eq!(e.scene.objects.len(), 4);
        let b = &e.scene.objects[0];
        assert_eq!(b.mods.len(), 1);
        assert!(b.mats.iter().all(|m| m.color[0] == 1.0 || b.mats.len() > 1));
        for o in &e.scene.objects { e.scene.eval(o).check(); }
        assert!(describe(&e).contains("\"position\":[9.0,9.0,9.0]"), "{}", describe(&e));
        e.undo();
        assert!(e.scene.objects.is_empty());
    }
    #[test]
    fn modeled_shapes_are_solid() {
        let mut e = Editor::new(Scene::default());
        go(&mut e, json!([
            { "op": "outline", "name": "L", "points": [[0, 0], [0, 3], [1, 3], [1, 1], [3, 1], [3, 0]], "amount": 0.5 },
            { "op": "lathe", "name": "Vase", "points": [[0.6, 0], [1, 0.8], [0.4, 1.8], [0.6, 2.2]], "segments": 24 },
            { "op": "lathe", "name": "Down", "points": [[0, 2], [1, 1], [0, 0]] },
            { "op": "pipe", "name": "Hose", "vertices": [[0, 0, 0], [0, 0, 2], [2, 0, 2]], "radius": 0.2 },
            { "op": "mesh", "name": "Box", "vertices": [[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,1],[1,0,1],[1,1,1],[0,1,1]], "faces": [[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]] },
            { "op": "faces", "object": "Box", "side": "top", "action": "extrude", "amount": 1 },
            { "op": "faces", "object": "Box", "side": "top", "action": "scale", "amount": 0.5, "far_only": true },
            { "op": "faces", "object": "Box", "side": "top", "action": "extrude", "amount": 1, "far_only": true },
        ])).unwrap();
        for o in &e.scene.objects { assert!(o.mesh.is_closed() && o.mesh.volume() > 0.01, "{} {} {}", o.name, o.mesh.is_closed(), o.mesh.volume()); o.mesh.check(); assert!(o.prim.is_none()); }
        let b = e.scene.objects.last().unwrap();
        assert!((b.mesh.bounds().1.z - 3.0).abs() < 1e-3 && (e.scene.objects[0].mesh.volume() - 2.5).abs() < 1e-3);
        for bad in [json!({ "op": "outline", "points": [[0, 0], [1, 1], [1, 0], [0, 1]] }), json!({ "op": "lathe", "points": [[-1, 0], [1, 1]] }), json!({ "op": "pipe", "vertices": [[0, 0, 0]] })] { assert!(go(&mut e, json!([bad])).is_err()); }
    }
    #[test]
    fn effects_can_be_made_and_tuned() {
        let mut e = Editor::new(Scene::default());
        go(&mut e, json!([
            { "op": "effect", "preset": "Fire", "name": "Torch", "position": [0, 0, 2], "scale": 0.5, "layers": [{ "name": "Smoke", "remove": true }, { "name": "flames", "rate": 90, "colors": ["#80FFFF", "#2080FF", "#1020A0"] }] },
            { "op": "effect", "name": "Beam", "length": 2, "layers": [{ "name": "Core", "look": "Star", "source": "Ring", "rate": 1e9 }] },
        ])).unwrap();
        let f = e.scene.objects[0].fx.clone().unwrap();
        assert_eq!((f.layers.len(), f.layers[0].rate, f.layers[0].look), (2, 90.0, crate::vfx::Look::Flame));
        assert_eq!(e.scene.objects[1].fx.as_ref().unwrap().layers[0].rate, 500.0);
        assert!(e.vfx && describe(&e).contains("#2080FF"));
        go(&mut e, json!([{ "op": "effect", "object": "Torch", "layers": [{ "name": "Embers", "gravity": 3 }] }])).unwrap();
        assert_eq!((e.scene.objects.len(), e.scene.objects[0].fx.as_ref().unwrap().layers[1].gravity, e.scene.objects[0].scale.x), (2, 3.0, 0.5));
        assert!(!e.frame().fx.is_empty() || e.fx_t == 0.0);
        run(&mut e, "screenshot", &json!({ "view": "front", "time": 1.5 })).unwrap();
        assert!(!e.fx_play && !e.frame().fx.is_empty());
        for bad in [json!({ "op": "effect" }), json!({ "op": "effect", "preset": "Soup" }), json!({ "op": "effect", "layers": [{ "name": "A", "wobble": 1 }] }), json!({ "op": "effect", "layers": [{ "rate": 1 }] }), json!({ "op": "modifier", "object": "Torch", "modifier": "Subsurf" }), json!({ "op": "faces", "object": "Torch", "action": "extrude" }), json!({ "op": "edit", "object": "Torch", "size": [1, 1, 1] })] { assert!(go(&mut e, json!([bad])).is_err(), "{bad}"); }
        let p = std::env::temp_dir().join("real-fx-test.real");
        e.scene.save(&p).unwrap();
        assert!(Scene::load(&p).unwrap().objects[0].fx == e.scene.objects[0].fx);
    }
    #[test]
    fn bad_steps_change_nothing() {
        let mut e = Editor::new(Scene::default());
        go(&mut e, json!([{ "op": "add", "shape": "Cube" }])).unwrap();
        let good = json!({ "op": "add", "shape": "Cube", "name": "X" });
        for bad in [json!({ "op": "add" }), json!({ "op": "add", "shape": "Blob" }), json!({ "op": "zap" }), json!({ "op": "edit", "object": "Nope" }), json!({ "op": "edit", "object": "Cube", "size": [1e39, 1, 1] }), json!({ "op": "edit", "object": "Cube", "color": "red" }), json!({ "op": "edit", "object": "Cube", "colour": "#fff" }), json!({ "op": "mesh", "vertices": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "faces": [[0, 1, 7]] }), json!({ "op": "modifier", "object": "Cube", "modifier": "Array", "settings": { "cuont": 3 } }), json!({ "op": "boolean", "object": "Cube", "with": "Cube" }), json!({ "op": "faces", "object": "Cube", "side": "top", "action": "melt" })] {
            let r = go(&mut e, json!([good, bad]));
            assert!(r.is_err_and(|m| m.contains("Step 2") && m.contains("Nothing was changed")), "{bad}");
            assert_eq!(e.scene.objects.len(), 1, "{bad}");
        }
        // Huge requests are held back, not attempted.
        assert!(go(&mut e, json!([{ "op": "modifier", "object": "Cube", "modifier": "Subsurf", "settings": { "levels": 99 } }, { "op": "modifier", "object": "Cube", "modifier": "Subsurf", "settings": { "levels": 99 } }, { "op": "modifier", "object": "Cube", "modifier": "Array", "settings": { "count": 9999 } }])).is_err());
        e.undo();
        assert!(e.scene.objects.is_empty());
    }
}
#[cfg(test)]
mod more {
    use super::*;
    fn text(o: R<Out>) -> String { match o.unwrap() { Out::Text(t) | Out::Pic(t, _) => t, _ => panic!() } }
    fn keep(n: &str, i: &str) { if let Ok(d) = std::env::var("REAL_KEEP") { std::fs::write(format!("{d}/{n}.jpg"), base64::engine::general_purpose::STANDARD.decode(i).unwrap()).unwrap(); } }
    #[test]
    fn new_tools_work() {
        let mut e = Editor::new(Scene::default());
        text(run(&mut e, "build", &json!({ "steps": [
            { "op": "sculpt", "name": "Rock", "shapes": [{ "form": "Ball", "at": [0, 0, 0.6], "size": [2, 1.6, 1.4] }, { "form": "Ball", "at": [0.9, 0.3, 0.4], "size": [1, 1, 0.9] }], "blend": 0.3, "bumps": 0.12, "bump_size": 0.5, "detail": 50 },
            { "op": "texture", "object": "Rock", "preset": crate::tex::PRESETS[0], "repeat": 1.5 },
            { "op": "sweep", "name": "Rail", "points": [[-0.05, -0.05], [0.05, -0.05], [0.05, 0.05], [-0.05, 0.05]], "vertices": [[-4, 0, 2], [0, 4, 3], [4, 0, 2], [0, -4, 1]], "closed": true, "color": "#888888", "metallic": 1 },
            { "op": "loft", "name": "Car", "sections": [{ "at": [0, -0.6, 0.3], "size": [0.3, 0.2] }, { "at": [0, 0, 0.3], "size": [0.6, 0.5] }, { "at": [0, 0.6, 0.3], "size": [0.5, 0.3] }], "color": "#c03030" },
            { "op": "follow", "object": "Car", "vertices": [[-4, 0, 2], [0, 4, 3], [4, 0, 2], [0, -4, 1]], "closed": true, "start": 0, "end": 3, "coast": true },
            { "op": "add", "shape": "Cube", "name": "Post", "size": [0.1, 0.1, 1] },
            { "op": "along", "object": "Post", "name": "Posts", "vertices": [[-3, 3, 0], [3, 3, 0]], "count": 12, "upright": true },
            { "op": "scatter", "object": "Post", "on": "Rock", "name": "Moss", "count": 20, "sizes": [0.1, 0.3], "seed": 4 },
            { "op": "motion", "object": "Post", "motion": "Spin", "times": 2 },
        ] })));
        assert!(e.play && e.scene.objects.len() == 6 && e.scene.objects.iter().find(|o| o.name == "Rock").unwrap().mats[0].tex.is_some());
        let t = text(run(&mut e, "script", &json!({ "code": "for i in 0..300 { step(#{ op: \"add\", shape: \"Cube\", name: `S${i}`, position: [i % 20, i / 20, 5], size: [0.5, 0.5, 0.5] }); }" })));
        assert!(t.contains("Did 300 steps") && t.contains("240 more"), "{t}");
        let n = e.scene.objects.len();
        assert!(run(&mut e, "script", &json!({ "code": "step(#{ op: \"add\", shape: \"Cube\" }); step(#{ op: \"nope\" });" })).is_err() && e.scene.objects.len() == n);
        text(run(&mut e, "undo", &json!({}))); assert!(e.scene.objects.len() == 6);
        text(run(&mut e, "redo", &json!({}))); assert!(e.scene.objects.len() == 306);
        text(run(&mut e, "undo", &json!({})));
        assert!(text(run(&mut e, "check_model", &json!({}))).contains("floating"));
        let cam = (e.cam.yaw, e.cam.dist);
        match run(&mut e, "look_around", &json!({})).unwrap() { Out::Pic(_, i) => keep("around", &i), _ => panic!() }
        assert!(cam == (e.cam.yaw, e.cam.dist));
        text(run(&mut e, "library", &json!({}))); assert!(text(run(&mut e, "library", &json!({ "kind": "textures", "name": crate::tex::PRESETS[1] }))).contains("layers"));
        let s = text(run(&mut e, "sound", &json!({ "name": "Clank", "recording": "metal gate slam", "plays": [0.5, 1.5], "layers": [{ "name": "ring", "recording": "Bell", "at": 0.05, "speed": 1.4, "volume": 0.4, "length": 1.0 }] })));
        assert!(s.contains("heard") && !s.contains("99999") && e.scene.sounds.len() == 1 && e.cues.len() == 1, "{s}");
        assert!(run(&mut e, "sound", &json!({ "name": "Clank", "layers": [{ "name": "beep", "kind": "Impact" }] })).is_err_and(|e| e.contains("recording")));
        let t = std::time::Instant::now();
        let Out::Later(rx) = run(&mut e, "record_video", &json!({ "length": 2, "orbit": 90 })).unwrap() else { panic!() };
        let d = rx.recv().unwrap().unwrap();
        eprintln!("film: {:?}", t.elapsed());
        keep("film", d.image.as_ref().unwrap());
        let Made::Film(b, r) = d.what else { panic!() };
        assert!(d.text.contains("with sound") && r.frames.len() == 30, "{} {}", d.text, r.frames.len());
        if let Ok(k) = std::env::var("REAL_KEEP") { std::fs::write(format!("{k}/made.mp4"), &b).unwrap(); }
        // A film can be brought back as a reference, and the project keeps everything.
        let v = reference("clip.mp4".into(), b).unwrap();
        assert!((v.frames.len() as f32 * v.every - 2.0).abs() < 0.2, "{} {}", v.frames.len(), v.every);
        e.scene.refs.push(Arc::new(v));
        match run(&mut e, "see_reference", &json!({ "start": 0.5, "end": 1.5 })).unwrap() { Out::Pic(_, i) => keep("ref", &i), _ => panic!() }
        assert!(reference("x".into(), vec![1, 2, 3]).is_err());
        let p = std::env::temp_dir().join(format!("more-{}.real", new_id()));
        e.scene.save(&p).unwrap(); let s = Scene::load(&p).unwrap(); std::fs::remove_file(&p).unwrap();
        assert!(s.sounds.len() == 1 && s.refs.len() == 1 && s.sounds[0].plays == [0.5, 1.5]);
    }
}
