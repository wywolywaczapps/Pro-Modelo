//! Real recordings: the ones Real ships with, and any others found on Wikimedia Commons.
use crate::sfx::RATE;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, io::Read, sync::{Arc, Mutex, OnceLock}, time::Duration};
use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, formats::FormatOptions, io::MediaSourceStream, probe::Hint};

type R<T> = Result<T, String>;
type Tape = Arc<Vec<[f32; 2]>>;
/// Longest part of a recording that is kept, in seconds.
const KEEP: usize = 40;

#[derive(Deserialize)]
pub struct Entry { pub name: String, pub tags: String, pub by: String, pub license: String, sizes: Vec<usize>, #[serde(skip)] at: usize }
/// A recording kept with the project.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Clip { pub name: String, pub by: String, pub license: String, pub link: String, #[serde(with = "crate::scene::b64")] pub bytes: Vec<u8> }

static PACK: &[u8] = include_bytes!("../assets/sounds.bin");
pub fn built_in() -> &'static [Entry] {
    static L: OnceLock<Vec<Entry>> = OnceLock::new();
    L.get_or_init(|| {
        let n = u32::from_le_bytes(PACK[..4].try_into().unwrap()) as usize;
        let mut l: Vec<Entry> = serde_json::from_slice(&PACK[4..4 + n]).unwrap();
        let mut at = 4 + n;
        for e in &mut l { e.at = at; at += e.sizes.iter().sum::<usize>(); }
        l
    })
}
fn tapes() -> &'static Mutex<HashMap<String, Vec<Tape>>> { static T: OnceLock<Mutex<HashMap<String, Vec<Tape>>>> = OnceLock::new(); T.get_or_init(Default::default) }
/// Every take of a recording, ready to play. Decoded once.
pub fn takes(name: &str) -> Vec<Tape> {
    let k = name.to_lowercase();
    if let Some(t) = tapes().lock().unwrap().get(&k) { return t.clone(); }
    let Some(e) = built_in().iter().find(|e| e.name.eq_ignore_ascii_case(name)) else { return vec![] };
    let mut at = e.at;
    let l: Vec<Tape> = e.sizes.iter().filter_map(|n| { let b = &PACK[at..at + n]; at += n; decode(b.to_vec(), "ogg").ok().map(Arc::new) }).collect();
    tapes().lock().unwrap().insert(k, l.clone());
    l
}
/// Makes a project's own recording playable under its name.
pub fn learn(c: &Clip) -> R<()> {
    let k = c.name.to_lowercase();
    if built_in().iter().any(|e| e.name.eq_ignore_ascii_case(&c.name)) { return Ok(()); }
    let t = Arc::new(decode(c.bytes.clone(), "")?);
    tapes().lock().unwrap().insert(k, vec![t]);
    Ok(())
}

/// Reads a sound file, evens out its loudness and cuts silence from its start and end.
pub fn decode(b: Vec<u8>, ext: &str) -> R<Vec<[f32; 2]>> {
    let bad = |_| "That recording can't be opened".to_string();
    let mut hint = Hint::new();
    if !ext.is_empty() { hint.with_extension(ext); }
    let src = MediaSourceStream::new(Box::new(std::io::Cursor::new(b)), Default::default());
    let mut f = symphonia::default::get_probe().format(&hint, src, &FormatOptions { enable_gapless: true, ..Default::default() }, &Default::default()).map_err(bad)?.format;
    let (id, mut codec) = f.tracks().iter().find_map(|t| Some((t.id, symphonia::default::get_codecs().make(&t.codec_params, &DecoderOptions::default()).ok()?))).ok_or("That recording can't be opened")?;
    let (mut o, mut rate): (Vec<[f32; 2]>, u32) = (vec![], RATE);
    while let Ok(p) = f.next_packet() {
        if p.track_id() != id { continue; }
        let Ok(a) = codec.decode(&p) else { continue };
        if a.frames() == 0 { continue; }
        let (spec, n) = (*a.spec(), a.spec().channels.count().max(1));
        rate = spec.rate.max(1000);
        let mut s = SampleBuffer::<f32>::new(a.capacity() as u64, spec);
        s.copy_interleaved_ref(a);
        o.extend(s.samples().chunks_exact(n).map(|c| [c[0], c[if n > 1 { 1 } else { 0 }]]));
        // Enough to find the best part of a long one in.
        if o.len() > rate as usize * 200 { break; }
    }
    if o.is_empty() { return Err("That recording is empty".into()); }
    for x in o.iter_mut().flatten() { if !x.is_finite() { *x = 0.0; } }
    let top = o.iter().flatten().fold(0.0f32, |a, x| a.max(x.abs()));
    if top < 1e-4 { return Err("That recording is silent".into()); }
    let loud = |x: &[f32; 2]| x[0].abs().max(x[1].abs()) > top * 0.02;
    let a = o.iter().position(loud).unwrap_or(0).saturating_sub(rate as usize / 200);
    let z = (o.iter().rposition(loud).unwrap_or(0) + rate as usize / 20).min(o.len()).min(a + rate as usize * KEEP);
    // As loud as it seems to the ear, not as its highest spike says.
    let w = (rate as usize / 12).max(1);
    let strong = o[a..z].chunks(w).map(|c| c.iter().map(|x| (x[0] * x[0] + x[1] * x[1]) * 0.5).sum::<f32>() / w as f32).fold(0.0f32, f32::max).sqrt();
    let k = (0.17 / strong.max(1e-6)).min(0.8 / top);
    let step = rate as f64 / RATE as f64;
    let n = ((z - a) as f64 / step) as usize;
    Ok((0..n.max(1)).map(|i| { let x = a as f64 + i as f64 * step; let j = x as usize; let t = (x - j as f64) as f32; let (p, q) = (o[j.min(z - 1)], o[(j + 1).min(z - 1)]); [(p[0] + (q[0] - p[0]) * t) * k, (p[1] + (q[1] - p[1]) * t) * k] }).collect())
}

fn words(s: &str) -> Vec<String> { s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 && !["the", "and", "of", "on", "in", "with", "sound", "sounds", "effect", "sfx", "real", "realistic", "loop", "recording"].contains(w)).map(|w| w.strip_suffix('s').filter(|x| x.len() > 3).unwrap_or(w).to_string()).collect() }
/// How well words fit a recording: 1 is every word.
fn fit(q: &[String], name: &str, tags: &str) -> f32 {
    if q.is_empty() { return 0.0; }
    let (n, t) = (words(name), words(tags));
    let like = |l: &[String], w: &String| l.iter().any(|x| x == w || (w.len() > 4 && x.len() > 3 && (x.starts_with(w.as_str()) || w.starts_with(x.as_str()))));
    let s: f32 = q.iter().map(|w| if like(&n, w) { 1.0 } else if like(&t, w) { 0.7 } else { 0.0 }).sum();
    s / q.len() as f32 + if n.iter().all(|w| q.contains(w)) { 0.05 } else { 0.0 }
}
/// Built-in recordings that fit, best first.
pub fn near(q: &str) -> Vec<(f32, &'static Entry)> {
    let w = words(q);
    let mut l: Vec<_> = built_in().iter().map(|e| (if e.name.eq_ignore_ascii_case(q.trim()) { 2.0 } else { fit(&w, &e.name, &e.tags) }, e)).filter(|x| x.0 > 0.3).collect();
    l.sort_by(|a, b| b.0.total_cmp(&a.0));
    l
}

/// A recording on Wikimedia Commons.
#[derive(Clone, Debug, Serialize)]
pub struct Hit { pub title: String, pub by: String, pub license: String, pub seconds: f32, #[serde(skip)] pub link: String, #[serde(skip)] pub file: String }
const AGENT: &str = concat!("RealApp/", env!("CARGO_PKG_VERSION"), " (https://real-mcp.dev)");
fn ask() -> ureq::Agent { ureq::AgentBuilder::new().user_agent(AGENT).timeout(Duration::from_secs(20)).redirects(3).build() }
fn wrong(e: ureq::Error) -> String { match e { ureq::Error::Status(429, _) => "Wikimedia is busy right now. Try again in a minute, or use a built-in recording".into(), ureq::Error::Status(n, _) => format!("Wikimedia answered with error {n}"), _ => "Couldn't reach Wikimedia. Check the internet connection, or use a built-in recording".into() } }
pub fn search(q: &str) -> R<Vec<Hit>> {
    let q: String = q.chars().filter(|c| c.is_alphanumeric() || " -'".contains(*c)).take(80).collect();
    if q.trim().is_empty() { return Err("Say what to look for".into()); }
    let mut l = vec![];
    // Fewer words find more, so drop the first ones if nothing comes up.
    let w: Vec<&str> = q.split_whitespace().collect();
    for from in 0..w.len().min(3) {
        let s = format!("filetype:audio {} -pronunciation -intitle:LL", w[from..].join(" "));
        let r = ask().get("https://commons.wikimedia.org/w/api.php").query("action", "query").query("format", "json").query("formatversion", "2").query("generator", "search").query("gsrnamespace", "6").query("gsrlimit", "40").query("gsrsearch", &s).query("prop", "videoinfo").query("viprop", "url|size|mime|extmetadata|derivatives").query("viextmetadatafilter", "LicenseShortName|Artist").call().map_err(wrong)?;
        let mut b = String::new();
        r.into_reader().take(4_000_000).read_to_string(&mut b).map_err(|_| "Wikimedia's answer broke off")?;
        l = hits(&serde_json::from_str(&b).map_err(|_| "Wikimedia's answer didn't make sense")?);
        if !l.is_empty() { break; }
    }
    Ok(l)
}
/// Takes out what isn't a sound effect, or can't be used freely.
fn hits(v: &serde_json::Value) -> Vec<Hit> {
    let mut l: Vec<(u64, Hit)> = v["query"]["pages"].as_array().into_iter().flatten().filter_map(|p| {
        let i = &p["videoinfo"][0];
        let full = p["title"].as_str()?.trim_start_matches("File:");
        let title = full.rsplit_once('.').map_or(full, |x| x.0).replace('_', " ");
        let low = title.to_lowercase();
        // Single spoken words, and music.
        let b = low.as_bytes();
        if low.starts_with("ll-q") || (b.len() > 3 && b[2] == b'-' && b[..2].iter().all(u8::is_ascii_lowercase)) { return None; }
        if ["symphon", "sonata", " song", "anthem", "interview", "speech", "spoken", "podcast", "lecture", "hymn", "waltz", "concerto", "suite", "opus", "orchestra", "quartet", "piano"].iter().any(|x| low.contains(x)) { return None; }
        let license = plain(i["extmetadata"]["LicenseShortName"]["value"].as_str()?);
        let k = license.to_lowercase();
        let free = k.starts_with("cc0") || k.starts_with("public domain") || (k.starts_with("cc by ") && !k.contains("sa") && !k.contains("nc"));
        let seconds = i["duration"].as_f64()? as f32;
        if !free || !(0.15..240.0).contains(&seconds) { return None; }
        // The MP3 copy is small. Without one, the file itself, if it is in a form Real can open.
        let small = i["derivatives"].as_array().into_iter().flatten().filter_map(|d| d["src"].as_str()).find(|s| s.split('?').next().unwrap_or("").ends_with(".mp3"));
        let own = i["url"].as_str().filter(|_| i["size"].as_u64().unwrap_or(u64::MAX) < 8_000_000 && ["mp3", "ogg", "oga", "wav", "flac"].iter().any(|e| full.to_lowercase().ends_with(e)));
        let file = small.or(own)?.to_string();
        if !file.starts_with("https://upload.wikimedia.org/") { return None; }
        Some((p["index"].as_u64().unwrap_or(99), Hit { title, by: plain(i["extmetadata"]["Artist"]["value"].as_str().unwrap_or("Unknown")), license, seconds, link: i["descriptionurl"].as_str().unwrap_or("").into(), file }))
    }).collect();
    l.sort_by_key(|x| x.0);
    l.into_iter().map(|x| x.1).take(12).collect()
}
/// Text without its HTML.
fn plain(s: &str) -> String {
    let (mut o, mut tag) = (String::new(), false);
    for c in s.chars() { match c { '<' => tag = true, '>' => tag = false, c if !tag && !c.is_control() => o.push(c), _ => {} } }
    o.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").trim().chars().take(80).collect()
}
pub fn fetch(h: &Hit) -> R<Clip> {
    let r = ask().get(&h.file).call().map_err(wrong)?;
    let mut b = vec![];
    r.into_reader().take(9_000_000).read_to_end(&mut b).map_err(|_| "The download broke off")?;
    // Only opened recordings go into the project.
    let t = decode(b.clone(), "")?;
    if b.len() > 1_500_000 { b = shrink(&t); }
    Ok(Clip { name: h.title.chars().take(60).collect(), by: h.by.clone(), license: h.license.clone(), link: h.link.clone(), bytes: b })
}
/// One channel at half the detail, so long recordings don't swell the project.
pub fn shrink(t: &[[f32; 2]]) -> Vec<u8> {
    let m: Vec<i16> = t.chunks(2).map(|c| (c.iter().map(|x| (x[0] + x[1]) * 0.5).sum::<f32>() / c.len() as f32 * 32000.0) as i16).collect();
    let (n, r) = (m.len() as u32 * 2, RATE / 2);
    let mut b = Vec::with_capacity(n as usize + 44);
    for x in [&b"RIFF"[..], &(36 + n).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(), &r.to_le_bytes(), &(r * 2).to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &n.to_le_bytes()] { b.extend_from_slice(x); }
    for x in m { b.extend_from_slice(&x.to_le_bytes()); }
    b
}

static SEEN: Mutex<Vec<Hit>> = Mutex::new(vec![]);
/// Remembers what was found, so it can be asked for by title.
pub fn keep(l: &[Hit]) { let mut s = SEEN.lock().unwrap(); s.extend(l.iter().cloned()); let n = s.len().saturating_sub(200); s.drain(..n); }
/// What `sound` should play for these words: something built in if it fits well, or else the best one found online.
pub fn pick(q: &str) -> R<(String, Option<Clip>)> {
    let seen = SEEN.lock().unwrap().iter().rev().find(|h| h.title.eq_ignore_ascii_case(q.trim())).cloned();
    if let Some(h) = seen { let c = fetch(&h)?; return Ok((c.name.clone(), Some(c))); }
    let l = near(q);
    if let Some((s, e)) = l.first() { if *s >= 0.7 { return Ok((e.name.clone(), None)); } }
    let found = search(q).and_then(|h| { let mut why = format!("Nothing free was found for \"{q}\". Use other words"); for x in h.iter().take(3) { match fetch(x) { Ok(c) => return Ok(c), Err(e) => why = e } } Err(why) });
    match (found, l.first()) { (Ok(c), _) => Ok((c.name.clone(), Some(c))), (Err(_), Some((s, e))) if *s >= 0.5 => Ok((e.name.clone(), None)), (Err(e), _) => Err(e) }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn every_recording_opens() {
        assert!(built_in().len() > 60);
        for e in built_in() {
            let l = takes(&e.name);
            assert_eq!(l.len(), e.sizes.len(), "{}", e.name);
            for t in &l { assert!(t.len() > 1000 && t.iter().flatten().all(|x| x.is_finite() && x.abs() <= 1.0) && t.iter().flatten().any(|x| x.abs() > 0.15), "{} {}", e.name, t.len()); }
        }
    }
    #[test]
    fn words_find_the_right_one() {
        for (q, n) in [("wolf growl", "Dog growl"), ("heavy wooden door creak", "Door creak"), ("explosion", "Explosion"), ("footsteps on gravel", "Footsteps gravel"), ("glass shattering", "Glass break"), ("crow caw", "Crow"), ("thunder", "Thunder"), ("sword clash", "Blade hit metal")] { let l = near(q); assert_eq!(l.first().map(|x| x.1.name.as_str()), Some(n), "{q} {:?}", l.iter().map(|x| (x.0, &x.1.name)).take(3).collect::<Vec<_>>()); }
        assert!(near("elephant trumpeting").first().is_none_or(|x| x.0 < 0.7));
    }
    /// Asks the real thing. Run by hand: cargo test --lib live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        let l = search(&std::env::var("LOOK").unwrap_or("wolf howl".into()));
        println!("{l:#?}");
        let (n, c) = pick("wolf howling at night").unwrap();
        let c = c.unwrap();
        println!("{n} by {} ({}), {} bytes, {:.1} s", c.by, c.license, c.bytes.len(), decode(c.bytes.clone(), "").unwrap().len() as f32 / RATE as f32);
    }
    #[test]
    fn only_free_effects_are_offered() {
        let f = |t: &str, l: &str, d: f32, i: u32| serde_json::json!({ "title": format!("File:{t}"), "index": i, "videoinfo": [{ "duration": d, "size": 90000, "url": "https://upload.wikimedia.org/a.ogg", "descriptionurl": "https://commons.wikimedia.org/wiki/File:A", "derivatives": [{ "src": "https://upload.wikimedia.org/a.ogg.mp3" }], "extmetadata": { "LicenseShortName": { "value": l }, "Artist": { "value": "<a href=\"x\">Ann &amp; Bo</a>" } } }] });
        let v = serde_json::json!({ "query": { "pages": [f("Lion roar.ogg", "CC0", 4.0, 2), f("Lion_big.wav", "CC BY 4.0", 4.0, 1), f("LL-Q1860 (eng)-lion.wav", "CC0", 1.0, 3), f("En-lion.ogg", "Public domain", 1.0, 4), f("Lion b.ogg", "CC BY-SA 4.0", 3.0, 5), f("Lion song.ogg", "CC0", 3.0, 6), f("Lion long.ogg", "CC0", 900.0, 7)] } });
        let l = hits(&v);
        assert_eq!(l.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Lion big", "Lion roar"]);
        assert!(l[0].by == "Ann & Bo" && l[0].file.ends_with(".mp3"));
    }
}
