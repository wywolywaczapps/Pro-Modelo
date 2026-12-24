//! Short interface sounds, made in code and played from their own thread so a slow audio device never stalls the UI.
use std::{f32::consts::TAU, path::{Path, PathBuf}, sync::{mpsc::*, Arc, Mutex}, time::Duration};
use symphonia::core::{audio::SampleBuffer, codecs::Decoder, formats::{FormatOptions, FormatReader}, io::MediaSourceStream, meta::{MetadataRevision, StandardTagKey}, probe::Hint};

/// Quietest first: when several happen in one frame only the last of these is heard.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Fx { Tick, Click, Toggle, Open, Done, Error, Boot }
pub const RATE: u32 = 44_100;

enum Msg { Fx(Fx), Music(bool), Theme(Arc<Vec<f32>>), /** A sound from the project, over the others. */ Tone(Arc<Vec<f32>>), Hush, Songs(Vec<PathBuf>), /** A car being driven. */ Drive(Arc<Mutex<Option<crate::motor::Now>>>) }
/// What the menu is playing: a count that goes up each time something starts, and which added song it is, if one.
pub type Playing = (u32, Option<usize>);
pub struct Sound { tx: Sender<Msg>, last: (f64, Fx), music: bool, now: Arc<Mutex<Playing>> }
/// The song going round and round.
struct Loop { s: Arc<Vec<f32>>, i: usize }
impl Iterator for Loop { type Item = f32; fn next(&mut self) -> Option<f32> { let v = self.s[self.i]; self.i = (self.i + 1) % self.s.len(); Some(v) } }
impl rodio::Source for Loop {
    fn current_frame_len(&self) -> Option<usize> { None }
    fn channels(&self) -> u16 { 2 }
    fn sample_rate(&self) -> u32 { RATE }
    fn total_duration(&self) -> Option<Duration> { None }
}
/// Plays the sound in an audio or video file, decoding as it goes.
pub struct Track { format: Box<dyn FormatReader>, codec: Box<dyn Decoder>, id: u32, buf: Option<SampleBuffer<f32>>, i: usize, rate: u32, ch: u16, pub title: String, pub artist: String }
impl Track {
    pub fn open(p: &Path) -> Option<Track> {
        let mut hint = Hint::new();
        if let Some(e) = p.extension().and_then(|e| e.to_str()) { hint.with_extension(e); }
        let src = MediaSourceStream::new(Box::new(std::fs::File::open(p).ok()?), Default::default());
        let mut pr = symphonia::default::get_probe().format(&hint, src, &FormatOptions { enable_gapless: true, ..Default::default() }, &Default::default()).ok()?;
        let (mut title, mut artist) = (String::new(), String::new());
        let mut read = |m: &MetadataRevision| for t in m.tags() { match t.std_key { Some(StandardTagKey::TrackTitle) => title = t.value.to_string(), Some(StandardTagKey::Artist) => artist = t.value.to_string(), _ => {} } };
        if let Some(m) = pr.metadata.get().as_ref().and_then(|m| m.current()) { read(m); }
        if let Some(m) = pr.format.metadata().current() { read(m); }
        // Videos hold a picture track too; take the first one that can be decoded as sound.
        let (id, codec) = pr.format.tracks().iter().find_map(|t| Some((t.id, symphonia::default::get_codecs().make(&t.codec_params, &Default::default()).ok()?)))?;
        let mut t = Track { format: pr.format, codec, id, buf: None, i: 0, rate: RATE, ch: 2, title, artist };
        if t.fill() { Some(t) } else { None }
    }
    /// Decode the next piece. False at the end.
    fn fill(&mut self) -> bool {
        for _ in 0..2000 {
            let Ok(p) = self.format.next_packet() else { return false };
            if p.track_id() != self.id { continue; }
            match self.codec.decode(&p) {
                Ok(a) if a.frames() > 0 => {
                    let spec = *a.spec();
                    let mut b = SampleBuffer::new(a.capacity() as u64, spec);
                    b.copy_interleaved_ref(a);
                    (self.rate, self.ch, self.i, self.buf) = (spec.rate, spec.channels.count() as u16, 0, Some(b));
                    return true;
                }
                // A damaged piece is skipped.
                Ok(_) | Err(symphonia::core::errors::Error::DecodeError(_)) => {}
                Err(_) => return false,
            }
        }
        false
    }
}
impl Iterator for Track {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.i >= self.buf.as_ref()?.len() && !self.fill() { self.buf = None; return None; }
        let v = self.buf.as_ref()?.samples()[self.i];
        self.i += 1;
        Some(v)
    }
}
impl rodio::Source for Track {
    fn current_frame_len(&self) -> Option<usize> { self.buf.as_ref().map(|b| (b.len() - self.i).max(1)) }
    fn channels(&self) -> u16 { self.ch }
    fn sample_rate(&self) -> u32 { self.rate }
    fn total_duration(&self) -> Option<Duration> { None }
}
impl Sound {
    pub fn new() -> Self {
        let (tx, rx) = channel::<Msg>();
        let now = Arc::new(Mutex::new((0, None)));
        let (back, shown) = (tx.clone(), now.clone());
        std::thread::spawn(move || {
            use Fx::*;
            // No audio device: end quietly, and later sends are ignored.
            let Ok((_out, h)) = rodio::OutputStream::try_default() else { return };
            let bank: Vec<(Fx, Vec<f32>)> = [Tick, Click, Toggle, Open, Done, Error, Boot].map(|f| (f, synth(f))).into();
            let mut tones: Vec<rodio::Sink> = vec![];
            let (mut sink, mut vol, mut on): (Option<rodio::Sink>, f32, bool) = (None, 0.0, false);
            let (mut theme, mut asked): (Option<Arc<Vec<f32>>>, bool) = (None, false);
            let (mut songs, mut at): (Vec<PathBuf>, usize) = (vec![], 0);
            let tell = |i| { let mut n = shown.lock().unwrap(); *n = (n.0 + 1, i); };
            loop {
                let want = if on { 1.0 } else { 0.0 };
                // Wake up often only while the music is fading, now and then to see if a song ended.
                let m = if sink.is_some() && vol != want { rx.recv_timeout(Duration::from_millis(30)) } else if sink.is_some() && on && !songs.is_empty() { rx.recv_timeout(Duration::from_millis(250)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
                match m {
                    Ok(Msg::Fx(f)) => { let _ = h.play_raw(rodio::buffer::SamplesBuffer::new(1, RATE, bank.iter().find(|b| b.0 == f).unwrap().1.clone())); }
                    Ok(Msg::Music(x)) => { on = x; if let Some(s) = sink.as_ref().filter(|_| on) { s.play(); tell(songs.get(at).map(|_| at)); } }
                    Ok(Msg::Tone(s)) => { tones.retain(|t| !t.empty()); if tones.len() < 24 { if let Ok(k) = rodio::Sink::try_new(&h) { k.append(rodio::buffer::SamplesBuffer::new(2, RATE, s.to_vec())); tones.push(k); } } }
                    Ok(Msg::Hush) => tones.clear(),
                    Ok(Msg::Drive(d)) => { let _ = h.play_raw(crate::motor::Live::new(d)); }
                    Ok(Msg::Theme(s)) => theme = Some(s),
                    Ok(Msg::Songs(l)) => if l != songs { let same = l.get(at) == songs.get(at) && !songs.is_empty(); songs = l; if !same { sink = None; at = 0; } },
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(_) => return,
                }
                if !songs.is_empty() && sink.as_ref().is_some_and(|s| s.empty()) { sink = None; at = (at + 1) % songs.len(); }
                if on && sink.is_none() {
                    if let Ok(k) = rodio::Sink::try_new(&h) {
                        // Files that won't open are passed over; with none left, the theme plays.
                        for _ in 0..songs.len() { if let Some(t) = Track::open(&songs[at]) { k.append(t); break; } at = (at + 1) % songs.len(); }
                        if k.empty() { songs.clear(); if let Some(t) = &theme { k.append(Loop { s: t.clone(), i: 0 }); } }
                        if !k.empty() { vol = 0.0; k.set_volume(0.0); tell(songs.get(at).map(|_| at)); sink = Some(k); }
                        else if !asked { asked = true; let b = back.clone(); std::thread::spawn(move || { let _ = b.send(Msg::Theme(Arc::new(song()))); }); }
                    }
                }
                if let Some(s) = &sink {
                    vol = if on { (vol + 0.025).min(1.0) } else { (vol - 0.04).max(0.0) };
                    // Finished records are mastered much louder than the theme.
                    s.set_volume(vol * if songs.is_empty() { 0.55 } else { 0.22 });
                    if vol == 0.0 && !on { s.pause(); }
                }
            }
        });
        Sound { tx, last: (-1.0, Fx::Tick), music: false, now }
    }
    /// Fades the menu music in or out.
    pub fn music(&mut self, on: bool) { if on != self.music { self.music = on; let _ = self.tx.send(Msg::Music(on)); } }
    /// Songs to play in place of the theme.
    pub fn songs(&self, l: Vec<PathBuf>) { let _ = self.tx.send(Msg::Songs(l)); }
    pub fn tone(&self, s: Arc<Vec<f32>>) { let _ = self.tx.send(Msg::Tone(s)); }
    pub fn drive(&self, d: Arc<Mutex<Option<crate::motor::Now>>>) { let _ = self.tx.send(Msg::Drive(d)); }
    pub fn hush(&self) { let _ = self.tx.send(Msg::Hush); }
    pub fn playing(&self) -> Playing { *self.now.lock().unwrap() }
    pub fn play(&mut self, f: Fx, now: f64) {
        // Dragging a slider reports a change every frame; keep that to a light patter.
        let gap = if f == Fx::Tick { 0.045 } else { 0.02 };
        if now - self.last.0 < gap && f <= self.last.1 { return; }
        self.last = (now, f);
        let _ = self.tx.send(Msg::Fx(f));
    }
}

/// A struck tone: sharp attack, exponential decay.
fn hit(o: &mut [f32], at: f32, hz: f32, decay: f32, vol: f32) {
    let s = (at * RATE as f32) as usize;
    for (i, x) in o.iter_mut().skip(s).enumerate() { let t = i as f32 / RATE as f32; *x += (t * hz * TAU).sin() * (-t / decay).exp() * (t / 0.0008).min(1.0) * vol; }
}
fn noise(o: &mut [f32], at: f32, decay: f32, vol: f32) {
    let (s, mut r, mut low) = ((at * RATE as f32) as usize, 0x9E37_79B9u32, 0.0);
    for (i, x) in o.iter_mut().skip(s).enumerate() { r ^= r << 13; r ^= r >> 17; r ^= r << 5; let n = r as f32 / u32::MAX as f32 * 2.0 - 1.0; low += (n - low) * 0.35; *x += (n - low) * (-(i as f32 / RATE as f32) / decay).exp() * vol; }
}
pub fn synth(f: Fx) -> Vec<f32> {
    let len = match f { Fx::Tick => 0.02, Fx::Click => 0.06, Fx::Toggle => 0.09, Fx::Open => 0.16, Fx::Done => 0.32, Fx::Error => 0.26, Fx::Boot => 1.5 };
    let mut o = vec![0.0; (len * RATE as f32) as usize];
    match f {
        Fx::Tick => { noise(&mut o, 0.0, 0.0012, 0.10); hit(&mut o, 0.0, 2600.0, 0.003, 0.05); }
        Fx::Click => { noise(&mut o, 0.0, 0.002, 0.30); hit(&mut o, 0.0, 1850.0, 0.007, 0.16); hit(&mut o, 0.0, 420.0, 0.012, 0.16); }
        Fx::Toggle => { noise(&mut o, 0.0, 0.0018, 0.24); hit(&mut o, 0.0, 1300.0, 0.008, 0.14); noise(&mut o, 0.034, 0.0015, 0.18); hit(&mut o, 0.034, 1950.0, 0.012, 0.14); }
        Fx::Open => { let mut p = 0.0; let n = o.len() as f32; for (i, x) in o.iter_mut().enumerate() { let t = i as f32 / n; p += (420.0 + 760.0 * t) / RATE as f32; *x += (p * TAU).sin() * (t * std::f32::consts::PI).sin().powi(2) * 0.10; } noise(&mut o, 0.0, 0.002, 0.18); }
        Fx::Done => { for (at, hz) in [(0.0, 880.0), (0.07, 1318.5)] { hit(&mut o, at, hz, 0.06, 0.15); hit(&mut o, at, hz * 2.0, 0.03, 0.05); } noise(&mut o, 0.0, 0.002, 0.14); }
        Fx::Error => for at in [0.0, 0.1] { for (k, v) in [(1.0, 0.18), (3.0, 0.06), (5.0, 0.03)] { hit(&mut o, at, 175.0 * k, 0.045, v); } },
        Fx::Boot => { let n = o.len() as f32; for (k, hz) in [110.0f32, 220.0, 329.6, 440.0, 659.3].into_iter().enumerate() { for (i, x) in o.iter_mut().enumerate() { let t = i as f32 / n; let w = ((t - k as f32 * 0.07) / 0.35).clamp(0.0, 1.0); *x += (i as f32 / RATE as f32 * hz * TAU).sin() * w * w * (1.0 - t).powi(2) * 0.09; } } }
    }
    if matches!(f, Fx::Tick | Fx::Click | Fx::Toggle) { o.iter_mut().for_each(|x| *x *= 1.45); }
    // End at silence, so nothing pops.
    let n = o.len();
    for i in 0..n.min(200) { o[n - 1 - i] *= i as f32 / 200.0; }
    o
}
const BPM: f32 = 92.0;
const BARS: usize = 16;
/// The menu theme: slow warm chords, a deep bass, a bell line with echo, and a soft beat that joins halfway.
/// Every note is written round the end of the loop, so it repeats without a seam. Stereo, interleaved.
pub fn song() -> Vec<f32> {
    let rate = RATE as f32;
    let beat = (60.0 / BPM * rate) as usize;
    let n = beat * 4 * BARS;
    let hz = |m: f32| 440.0 * 2f32.powf((m - 69.0) / 12.0);
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    // Am9, Fmaj9, C, G over two bars each.
    let chords: [(f32, [f32; 4]); 4] = [(33.0, [57.0, 60.0, 64.0, 71.0]), (29.0, [57.0, 60.0, 64.0, 67.0]), (36.0, [55.0, 60.0, 64.0, 71.0]), (31.0, [55.0, 59.0, 62.0, 69.0])];
    for bar in (0..BARS).step_by(2) {
        let (root, notes) = chords[bar / 2 % 4];
        let (at, len) = (bar * 4 * beat, beat * 8);
        let tail = beat * 2;
        // Pad: three slightly detuned voices a note, opening and closing over the chord.
        for (k, m) in notes.iter().enumerate() { for d in 0..3 {
            let w = hz(*m) * (1.0 + (d as f32 - 1.0) * 0.0035) / rate * TAU;
            let pan = 0.5 + (d as f32 - 1.0) * 0.32 + (k as f32 - 1.5) * 0.06;
            let mut p = (k * 3 + d) as f32 * 1.7;
            for i in 0..len + tail {
                p += w;
                let t = i as f32 / len as f32;
                let env = (t / 0.22).min(1.0) * (1.0 - ((i as f32 - len as f32) / tail as f32).max(0.0));
                let open = 0.35 + 0.65 * (t.min(1.0) * std::f32::consts::PI).sin();
                let v = (p.sin() + (p * 2.0).sin() * 0.32 * open + (p * 3.0).sin() * 0.16 * open * open) * env * env * 0.021;
                let j = (at + i) % n;
                l[j] += v * (1.0 - pan); r[j] += v * pan;
            }
        } }
        // Bass: a held root with a push on the off-beat.
        for (s, b, v) in [(0.0, 3.0, 1.0), (3.5, 2.0, 0.75), (6.0, 1.75, 0.85)] {
            let w = hz(root) / rate * TAU;
            for i in 0..(b * beat as f32) as usize {
                let t = i as f32 / (b * beat as f32);
                let e = (i as f32 / 900.0).min(1.0) * (1.0 - t).powf(0.7);
                let p = i as f32 * w;
                let x = (p.sin() + (p * 2.0).sin() * 0.35 + (p * 3.0).sin() * 0.10) * e * v * 0.15;
                let j = (at + (s * beat as f32) as usize + i) % n;
                l[j] += x; r[j] += x;
            }
        }
        // Bells: eighth notes that climb and fall through the chord, with gaps to breathe.
        const LINE: [i32; 16] = [0, 2, 3, 5, 3, 2, -1, 4, 0, 2, 5, 6, -1, 5, 3, -1];
        for (q, step) in LINE.iter().enumerate() {
            if *step < 0 || (bar < 4 && q % 2 == 1) { continue; }
            let m = notes[*step as usize % 4] + 12.0 * (1 + *step as usize / 4) as f32;
            let w = hz(m) / rate * TAU;
            let soft = if q % 4 == 0 { 1.0 } else { 0.7 };
            // The echo crosses from side to side.
            for (e, g) in [(0usize, 1.0f32), (3, 0.42), (6, 0.2), (9, 0.09)] {
                let pan = if (q + e / 3) % 2 == 0 { 0.3 } else { 0.7 };
                let st = at + q * beat / 2 + e * beat / 4;
                for i in 0..beat * 2 {
                    let t = i as f32 / rate;
                    let p = i as f32 * w;
                    let x = (p.sin() * (-t * 4.5).exp() + (p * 2.0).sin() * 0.4 * (-t * 9.0).exp() + (p * 4.0).sin() * 0.12 * (-t * 18.0).exp()) * (i as f32 / 60.0).min(1.0) * (1.0 - i as f32 / (beat * 2) as f32) * soft * g * 0.075;
                    let j = (st + i) % n;
                    l[j] += x * (1.0 - pan); r[j] += x * pan;
                }
            }
        }
    }
    // Beat for the second half: a round kick, a brushed clap, quiet hats.
    let mut seed = 0x1234_5678u32;
    let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as f32 / u32::MAX as f32 * 2.0 - 1.0 };
    for b in BARS * 2..BARS * 4 {
        let at = b * beat;
        if b % 2 == 0 { let mut p = 0.0f32; for i in 0..beat / 2 { let t = i as f32 / rate; p += (46.0 + 74.0 * (-t * 32.0).exp()) / rate * TAU; let x = p.sin() * (-t * 9.0).exp() * 0.26; l[(at + i) % n] += x; r[(at + i) % n] += x; } }
        else { let mut low = 0.0; for i in 0..beat / 3 { let t = i as f32 / rate; let q = rnd(); low += (q - low) * 0.45; let x = (q - low) * (-t * 24.0).exp() * 0.07; l[(at + i) % n] += x; r[(at + i) % n] += x * 0.85; } }
        for h in 0..4 { let mut low = 0.0; for i in 0..beat / 8 { let t = i as f32 / rate; let q = rnd(); low += (q - low) * 0.8; let x = (q - low) * (-t * 95.0).exp() * if h == 2 { 0.09 } else { 0.045 }; let j = (at + h * beat / 4 + i) % n; l[j] += x * 0.7; r[j] += x; } }
    }
    // Gentle limiting keeps the peaks round.
    l.into_iter().zip(r).flat_map(|(a, b)| [(a * 1.7).tanh() * 0.62, (b * 1.7).tanh() * 0.62]).collect()
}
#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn sounds_are_audible_and_clean() {
        for f in [Fx::Tick, Fx::Click, Fx::Toggle, Fx::Open, Fx::Done, Fx::Error, Fx::Boot] {
            let s = synth(f);
            let peak = s.iter().fold(0.0f32, |a, x| a.max(x.abs()));
            assert!(peak > 0.03 && peak < 0.7, "{f:?} peaks at {peak}");
            assert!(s.last().unwrap().abs() < 1e-3);
        }
    }
    #[test]
    fn the_song_loops_cleanly() {
        let s = song();
        assert_eq!(s.len() % 2, 0);
        let (peak, rms) = (s.iter().fold(0.0f32, |a, x| a.max(x.abs())), (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt());
        assert!(peak < 0.63 && rms > 0.03, "peak {peak} rms {rms}");
        // The step from the last sample to the first is no bigger than an ordinary one.
        let big = s.chunks(2).zip(s.chunks(2).skip(1)).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0f32, f32::max);
        assert!((s[s.len() - 2] - s[0]).abs() <= big);
        if let Ok(p) = std::env::var("SONG_RAW") { std::fs::write(p, s.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>()).unwrap(); }
    }
    #[test]
    fn reads_sound_files() {
        // A quarter second of WAV made here.
        let p = std::env::temp_dir().join(format!("real-{}.wav", std::process::id()));
        let n = RATE / 4;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n * 2).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes());
        for x in [1u16, 1] { b.extend(x.to_le_bytes()); }
        b.extend(RATE.to_le_bytes()); b.extend((RATE * 2).to_le_bytes());
        for x in [2u16, 16] { b.extend(x.to_le_bytes()); }
        b.extend(b"data"); b.extend((n * 2).to_le_bytes());
        for i in 0..n { b.extend((((i as f32 * 0.06).sin() * 9000.0) as i16).to_le_bytes()); }
        std::fs::write(&p, &b).unwrap();
        let t = Track::open(&p).unwrap();
        assert_eq!((t.rate, t.ch), (RATE, 1));
        assert_eq!(t.count(), n as usize);
        std::fs::write(&p, b"not a song").unwrap();
        assert!(Track::open(&p).is_none());
        let _ = std::fs::remove_file(p);
        // Any real file, for checking formats by hand.
        if let Ok(p) = std::env::var("SONG_FILE") { for p in p.split(':') { let t = Track::open(Path::new(p)).expect(p); let r = t.rate as f32 * t.ch as f32; let (mut n, mut k) = (0, 0.0f32); for v in t { n += 1; k = k.max(v.abs()); } println!("{p}: {:.1}s peak {k:.2}", n as f32 / r); } }
    }
}
