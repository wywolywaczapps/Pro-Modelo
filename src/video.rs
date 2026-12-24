//! Films: writes MP4 files with sound that phones, browsers and Discord can play, and reads the pictures out of MP4 and MOV files.
use crate::{aac_tables::*, sfx::RATE};
use openh264::{decoder::*, encoder::*, formats::*, OpenH264API, Timestamp};
use std::{f32::consts::PI, path::Path};

// ---------------------------------------------------------------- Sound: AAC

#[derive(Default)]
struct Bits { b: Vec<u8>, n: usize }
impl Bits {
    fn put(&mut self, v: u32, n: usize) { for i in (0..n).rev() { if self.n % 8 == 0 { self.b.push(0); } if v >> i & 1 == 1 { *self.b.last_mut().unwrap() |= 128 >> (self.n % 8); } self.n += 1; } }
    fn add(&mut self, o: &Bits) { for i in 0..o.n { self.put((o.b[i / 8] >> (7 - i % 8) & 1) as u32, 1); } }
}
const N: usize = 2048;
/// Sound as its strength at 1024 pitches.
fn spectrum(z: &[f32], tw: &[(f32, f32)]) -> Vec<f32> {
    let mut a: Vec<(f32, f32)> = (0..N).map(|i| { let (s, c) = (-PI * i as f32 / N as f32).sin_cos(); let w = (PI / N as f32 * (i as f32 + 0.5)).sin() * z[i]; (w * c, w * s) }).collect();
    let mut j = 0;
    for i in 1..N { let mut b = N >> 1; while j & b != 0 { j ^= b; b >>= 1; } j |= b; if i < j { a.swap(i, j); } }
    let mut l = 2;
    while l <= N {
        for s in (0..N).step_by(l) { for k in 0..l / 2 { let (c, d) = tw[k * N / l]; let (p, q) = (a[s + k], a[s + k + l / 2]); let t = (q.0 * c - q.1 * d, q.0 * d + q.1 * c); a[s + k] = (p.0 + t.0, p.1 + t.1); a[s + k + l / 2] = (p.0 - t.0, p.1 - t.1); } }
        l *= 2;
    }
    let n0 = (N as f64 / 2.0 + 1.0) / 2.0;
    (0..N / 2).map(|k| { let (s, c) = (-2.0 * std::f64::consts::PI * n0 * (k as f64 + 0.5) / N as f64).sin_cos(); 2.0 * (a[k].0 * c as f32 - a[k].1 * s as f32) }).collect()
}
/// One ear's part of a frame. `q` sets how finely it is kept.
fn channel(x: &[f32], q: f32) -> Bits {
    let mut sf = [None; 49];
    let mut v = vec![0i32; 1024];
    for b in 0..49 {
        let r = BANDS[b]..BANDS[b + 1];
        let top = x[r.clone()].iter().fold(0.0f32, |a, x| a.max(x.abs()));
        // Too quiet to hear.
        if top < 60.0 || BANDS[b] > 760 { continue; }
        let want = (q * if b < 12 { 15.0 } else if b < 26 { 9.0 } else if b < 38 { 5.0 } else { 2.6 }).max(0.8);
        let s = (4.0 * (top / want.powf(4.0 / 3.0)).log2()).round() as i32 + 100;
        let s = s.clamp(20, 235);
        let k = 2f32.powf(-(s as f32 - 100.0) / 4.0);
        let mut any = false;
        for i in r { v[i] = ((x[i].abs() * k).powf(0.75) + 0.4054).min(8000.0) as i32 * x[i].signum() as i32; any |= v[i] != 0; }
        if any { sf[b] = Some(s); }
    }
    let mut last = None;
    for s in sf.iter_mut().flatten() { if let Some(l) = last { *s = (*s).clamp(l - 60, l + 60); } last = Some(*s); }
    let gain = sf.iter().flatten().next().copied().unwrap_or(100);
    let mut o = Bits::default();
    o.put(gain as u32, 8); o.put(0, 1); o.put(0, 2); o.put(0, 1); o.put(49, 6); o.put(0, 1);
    let mut b = 0;
    while b < 49 { let on = sf[b].is_some(); let mut e = b; while e < 49 && sf[e].is_some() == on { e += 1; } o.put(if on { 11 } else { 0 }, 4); let mut n = e - b; while n >= 31 { o.put(31, 5); n -= 31; } o.put(n as u32, 5); b = e; }
    let mut l = gain;
    for s in sf.iter().flatten() { let d = (s - l + 60) as usize; o.put(SCF_CODE[d], SCF_LEN[d] as usize); l = *s; }
    o.put(0, 3);
    for b in 0..49 { if sf[b].is_none() { continue; } for i in (BANDS[b]..BANDS[b + 1]).step_by(2) {
        let p = [v[i], v[i + 1]];
        let c = (p[0].unsigned_abs().min(16) * 17 + p[1].unsigned_abs().min(16)) as usize;
        o.put(BOOK_CODE[c] as u32, BOOK_LEN[c] as usize);
        for x in p { if x != 0 { o.put((x < 0) as u32, 1); } }
        for x in p { let a = x.unsigned_abs(); if a >= 16 { let n = a.ilog2() as usize; for _ in 0..n - 4 { o.put(1, 1); } o.put(0, 1); o.put(a - (1 << n), n); } }
    } }
    o
}
/// Stereo sound, interleaved, as AAC frames of 1024 samples.
pub fn aac(s: &[f32]) -> Vec<Vec<u8>> {
    let tw: Vec<(f32, f32)> = (0..N / 2).map(|i| { let (s, c) = (-2.0 * PI * i as f32 / N as f32).sin_cos(); (c, s) }).collect();
    let n = s.len() / 2;
    let at = |i: isize, c: usize| if i < 0 || i as usize >= n { 0.0 } else { s[i as usize * 2 + c] * 32767.0 };
    (0..n.div_ceil(1024) + 1).map(|f| {
        let x = [0, 1].map(|c| spectrum(&(0..N).map(|i| at(f as isize * 1024 - 1024 + i as isize, c)).collect::<Vec<_>>(), &tw));
        let mut q = 1.0;
        let l = loop { let l = [channel(&x[0], q), channel(&x[1], q)]; if l.iter().all(|b| b.n < 5900) || q < 0.05 { break l; } q *= 0.75; };
        let mut o = Bits::default();
        o.put(1, 3); o.put(0, 4); o.put(0, 1);
        o.add(&l[0]); o.add(&l[1]);
        o.put(7, 3);
        o.b
    }).collect()
}

// ---------------------------------------------------------------- Writing

fn atom(n: &[u8; 4], l: &[&[u8]]) -> Vec<u8> { let k: usize = l.iter().map(|x| x.len()).sum(); let mut o = ((k + 8) as u32).to_be_bytes().to_vec(); o.extend(n); for x in l { o.extend(*x); } o }
fn be(l: &[u32]) -> Vec<u8> { l.iter().flat_map(|x| x.to_be_bytes()).collect() }
/// Takes pictures one at a time and becomes a finished film.
pub struct Film { enc: Encoder, w: usize, h: usize, fps: u32, sps: Vec<u8>, pps: Vec<u8>, v: Vec<(Vec<u8>, bool)> }
impl Film {
    /// Sizes are rounded down to even numbers.
    pub fn new(w: usize, h: usize, fps: u32) -> Result<Film, String> {
        let (w, h) = (w & !1, h & !1);
        let bits = (w * h) as f32 * fps as f32 * 0.16;
        let c = EncoderConfig::new().bitrate(BitRate::from_bps(bits as u32)).max_frame_rate(FrameRate::from_hz(fps as f32)).skip_frames(false).rate_control_mode(RateControlMode::Quality).usage_type(UsageType::ScreenContentRealTime).intra_frame_period(IntraFramePeriod::from_num_frames(fps * 2)).qp(QpRange::new(12, 34)).num_threads(1);
        Ok(Film { enc: Encoder::with_api_config(OpenH264API::from_source(), c).map_err(|e| e.to_string())?, w, h, fps, sps: vec![], pps: vec![], v: vec![] })
    }
    pub fn add(&mut self, i: &egui::ColorImage) -> Result<(), String> {
        let rgb: Vec<u8> = i.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
        if i.size[0] != self.w || i.size[1] != self.h { return Err("the picture has the wrong size".into()); }
        let y = YUVBuffer::from_rgb8_source(RgbSliceU8::new(&rgb, (self.w, self.h)));
        let o = self.enc.encode_at(&y, Timestamp::from_millis(self.v.len() as u64 * 1000 / self.fps as u64)).map_err(|e| e.to_string())?.to_vec();
        let (mut d, mut key) = (vec![], false);
        for n in nals(&o) { match n[0] & 31 { 7 => self.sps = n.to_vec(), 8 => self.pps = n.to_vec(), k => { key |= k == 5; d.extend((n.len() as u32).to_be_bytes()); d.extend(n); } } }
        self.v.push((d, key));
        Ok(())
    }
    /// The film with this sound, stereo and interleaved, or none.
    pub fn finish(self, sound: Option<&[f32]>) -> Result<Vec<u8>, String> {
        if self.v.is_empty() || self.sps.len() < 4 { return Err("nothing was filmed".into()); }
        let a = sound.map(aac).unwrap_or_default();
        let top = atom(b"ftyp", &[b"isom", &512u32.to_be_bytes(), b"isomiso2avc1mp41"]);
        let (n, fps) = (self.v.len(), self.fps);
        let mut data = vec![];
        // A second of pictures, then a second of sound, so players never have to look far ahead.
        let (mut vc, mut ac): (Vec<(usize, u32)>, Vec<(usize, u32)>) = (vec![], vec![]);
        let (mut vi, mut ai, mut t) = (0, 0, 0);
        let base = top.len() + 8;
        while vi < n || ai < a.len() {
            t += 1;
            let e = ((t * fps) as usize).min(n);
            if e > vi { vc.push((base + data.len(), (e - vi) as u32)); for x in &self.v[vi..e] { data.extend(&x.0); } vi = e; }
            let e = if vi == n { a.len() } else { ((t * RATE / 1024) as usize).min(a.len()) };
            if e > ai { ac.push((base + data.len(), (e - ai) as u32)); for x in &a[ai..e] { data.extend(x); } ai = e; }
        }
        let ms = (n as u64 * 1000 / fps as u64) as u32;
        let full = |n: &[u8; 4], l: &[u32]| atom(n, &[&be(l)]);
        let grid = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];
        let stsc = |c: &[(usize, u32)]| { let mut l = vec![0, c.len() as u32]; for (i, x) in c.iter().enumerate() { l.extend([i as u32 + 1, x.1, 1]); } full(b"stsc", &l) };
        let stco = |c: &[(usize, u32)]| { let mut l = vec![0, c.len() as u32]; l.extend(c.iter().map(|x| x.0 as u32)); full(b"stco", &l) };
        let trak = |id: u32, size: [u32; 2], loud: u32, rate: u32, len: u32, skip: u32, kind: &[u8; 4], head: Vec<u8>, desc: Vec<u8>, stts: Vec<u32>, sizes: Vec<u32>, sync: Option<Vec<u32>>, chunks: &[(usize, u32)]| {
            let mut k = vec![3, 0, 0, id, 0, ms, 0, 0, 0, loud]; k.extend(grid); k.extend([size[0] << 16, size[1] << 16]);
            let mut z = vec![0, 0, sizes.len() as u32]; z.extend(sizes);
            let mut st = vec![atom(b"stsd", &[&be(&[0, 1]), &desc]), full(b"stts", &stts)];
            if let Some(s) = sync { let mut l = vec![0, s.len() as u32]; l.extend(s); st.push(full(b"stss", &l)); }
            st.extend([stsc(chunks), full(b"stsz", &z), stco(chunks)]);
            let stbl = atom(b"stbl", &[&st.concat()]);
            let dinf = atom(b"dinf", &[&atom(b"dref", &[&be(&[0, 1]), &full(b"url ", &[1])])]);
            let mdia = atom(b"mdia", &[&full(b"mdhd", &[0, 0, 0, rate, len, 0x55C4_0000]), &atom(b"hdlr", &[&[0; 8], kind, &[0; 12], b"Real\0"]), &atom(b"minf", &[&head, &dinf, &stbl])]);
            atom(b"trak", &[&full(b"tkhd", &k), &atom(b"edts", &[&full(b"elst", &[0, 1, ms, skip, 0x10000])]), &mdia])
        };
        let (w, h) = (self.w as u32, self.h as u32);
        let avcc = atom(b"avcC", &[&[1, self.sps[1], self.sps[2], self.sps[3], 0xFF, 0xE1], &(self.sps.len() as u16).to_be_bytes(), &self.sps, &[1], &(self.pps.len() as u16).to_be_bytes(), &self.pps]);
        let colr = atom(b"colr", &[b"nclx", &[0, 6, 0, 6, 0, 6, 0]]);
        let avc1 = atom(b"avc1", &[&be(&[0, 1, 0, 0, 0, 0, w << 16 | h, 0x48_0000, 0x48_0000, 0, 1 << 16]), &[0; 30], &[0, 24, 0xFF, 0xFF], &avcc, &colr]);
        let mut parts = vec![{ let mut k = vec![0, 0, 0, 1000, ms, 0x10000, 0x0100_0000, 0, 0]; k.extend(grid); k.extend([0, 0, 0, 0, 0, 0, 3]); full(b"mvhd", &k) }];
        parts.push(trak(1, [w, h], 0, fps * 512, n as u32 * 512, 0, b"vide", full(b"vmhd", &[1, 0, 0]), avc1, vec![0, 1, n as u32, 512], self.v.iter().map(|x| x.0.len() as u32).collect(), Some(self.v.iter().enumerate().filter(|x| x.1.1).map(|x| x.0 as u32 + 1).collect()), &vc));
        if !a.is_empty() {
            // Low complexity, 44.1 kHz, stereo.
            let esds = atom(b"esds", &[&[0; 4], &[3, 25, 0, 2, 0, 4, 17, 0x40, 0x15, 0, 0x18, 0], &256_000u32.to_be_bytes(), &192_000u32.to_be_bytes(), &[5, 2, 0x12, 0x10, 6, 1, 2]]);
            let mp4a = atom(b"mp4a", &[&be(&[0, 1, 0, 0, 2 << 16 | 16, 0, RATE << 16]), &esds]);
            parts.push(trak(2, [0, 0], 0x0100_0000, RATE, a.len() as u32 * 1024, 1024, b"soun", full(b"smhd", &[0, 0]), mp4a, vec![0, 1, a.len() as u32, 1024], a.iter().map(|x| x.len() as u32).collect(), None, &ac));
        }
        Ok([top, atom(b"mdat", &[&data]), atom(b"moov", &[&parts.concat()])].concat())
    }
}
/// Splits a raw stream at its start codes.
fn nals(b: &[u8]) -> Vec<&[u8]> {
    let mut at: Vec<usize> = vec![];
    let mut i = 0;
    while i + 3 <= b.len() { if b[i..i + 3] == [0, 0, 1] { at.push(i); i += 3; } else { i += 1; } }
    (0..at.len()).map(|k| { let mut e = *at.get(k + 1).unwrap_or(&b.len()); if k + 1 < at.len() { while e > 0 && b[e - 1] == 0 { e -= 1; } } &b[at[k] + 3..e] }).filter(|n| !n.is_empty()).collect()
}

// ---------------------------------------------------------------- Reading

fn u(b: &[u8], i: usize) -> Option<usize> { Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize) }
fn find<'a>(mut b: &'a [u8], n: &[u8; 4]) -> Vec<&'a [u8]> {
    let mut o = vec![];
    while b.len() >= 8 {
        let mut k = u(b, 0).unwrap(); let mut h = 8;
        if k == 1 { let Some(x) = b.get(8..16) else { break }; k = u64::from_be_bytes(x.try_into().unwrap()) as usize; h = 16; }
        if k == 0 { k = b.len(); }
        if k < h || k > b.len() { break; }
        if &b[4..8] == n { o.push(&b[h..k]); }
        b = &b[k..];
    }
    o
}
fn dig<'a>(b: &'a [u8], p: &[&[u8; 4]]) -> Option<&'a [u8]> { let mut b = b; for n in p { b = find(b, n).into_iter().next()?; } Some(b) }
/// Pictures of a video, evenly spaced in time, and seconds between them.
pub struct Clip { pub frames: Vec<image::RgbImage>, pub every: f32 }
pub const OTHER: &str = "This video uses a format Real can't read here. Save it as H.264 MP4 and try again";
/// Up to `most` pictures, no more than `fps` a second, no wider or taller than `side`.
pub fn read(p: &Path, most: usize, fps: f32, side: u32) -> Result<Clip, String> {
    let bad = || "This video is damaged".to_string();
    if std::fs::metadata(p).map_err(|e| e.to_string())?.len() > 400_000_000 { return Err("This video is too big. Trim it to under 400 MB".into()); }
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    let moov = dig(&b, &[b"moov"]).ok_or("That isn't an MP4 or MOV video")?;
    let trak = find(moov, b"trak").into_iter().find(|t| dig(t, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)) == Some(b"vide")).ok_or("That file has no video in it")?;
    let st = dig(trak, &[b"mdia", b"minf", b"stbl"]).ok_or_else(bad)?;
    let t = |n: &[u8; 4]| dig(st, &[n]);
    let desc = t(b"stsd").and_then(|s| s.get(8..)).ok_or_else(bad)?;
    let avcc = find(desc, b"avc1").into_iter().chain(find(desc, b"avc3")).next().and_then(|a| dig(a.get(78..)?, &[b"avcC"])).ok_or(OTHER)?;
    let len = (avcc.get(4).ok_or_else(bad)? & 3) as usize + 1;
    // How the camera was held: phones film sideways and note the turn here.
    let turn = dig(trak, &[b"tkhd"]).and_then(|k| { let o = if k[0] == 1 { 52 } else { 40 }; Some((u(k, o)? as u32 as i32, u(k, o + 4)? as u32 as i32)) }).map_or(0, |(a, c)| if c > 0 { 1 } else if c < 0 { 3 } else if a < 0 { 2 } else { 0 });
    let scale = dig(trak, &[b"mdia", b"mdhd"]).and_then(|k| u(k, if k[0] == 1 { 20 } else { 12 })).filter(|x| *x > 0).ok_or_else(bad)? as f64;
    let list = |b: &[u8]| -> Option<Vec<(usize, usize)>> { let n = u(b, 4)?; (0..n.min(5_000_000)).map(|i| Some((u(b, 8 + i * 8)?, u(b, 12 + i * 8)?))).collect() };
    let sz = t(b"stsz").ok_or_else(bad)?;
    let (each, n) = (u(sz, 4).ok_or_else(bad)?, u(sz, 8).ok_or_else(bad)?);
    if n == 0 || n > 1_000_000 { return Err(bad()); }
    let mut time = Vec::with_capacity(n);
    let mut at = 0i64;
    for (c, d) in list(t(b"stts").ok_or_else(bad)?).ok_or_else(bad)? { for _ in 0..c.min(n - time.len()) { time.push(at); at += d as i64; } }
    time.resize(n, at);
    // Pictures may be stored out of order.
    if let Some(l) = t(b"ctts").and_then(list) { let mut i = 0; for (c, d) in l { for _ in 0..c.min(n - i) { time[i] += d as u32 as i32 as i64; i += 1; } } }
    let mut order: Vec<i64> = time.clone(); order.sort();
    let wide = t(b"co64");
    let co = wide.or(t(b"stco")).ok_or_else(bad)?;
    let chunks: Vec<usize> = (0..u(co, 4).ok_or_else(bad)?.min(n)).map_while(|i| if wide.is_some() { Some(u(co, 8 + i * 8)? << 32 | u(co, 12 + i * 8)?) } else { u(co, 8 + i * 4) }).collect();
    let sc = t(b"stsc").ok_or_else(bad)?;
    let runs: Vec<(usize, usize)> = (0..u(sc, 4).ok_or_else(bad)?.min(n)).map_while(|i| Some((u(sc, 8 + i * 12)?, u(sc, 12 + i * 12)?))).collect();
    let mut parts = Vec::with_capacity(n);
    for (i, c) in chunks.iter().enumerate() { let mut o = *c; let k = runs.iter().rev().find(|r| r.0 <= i + 1).map_or(1, |r| r.1); for _ in 0..k { if parts.len() == n { break; } let z = if each > 0 { each } else { u(sz, 12 + parts.len() * 4).ok_or_else(bad)? }; parts.push((o, z)); o += z; } }
    let secs = ((order[n - 1] - order[0]) as f64 / scale).max(0.04);
    let every = (secs / most.max(1) as f64).max(1.0 / fps as f64);
    let mut dec = Decoder::with_api_config(OpenH264API::from_source(), DecoderConfig::new().flush_after_decode(Flush::NoFlush)).map_err(|e| e.to_string())?;
    let mut head = vec![];
    let mut i = 5;
    for more in [31, 255] { let k = (avcc.get(i).ok_or_else(bad)? & more) as usize; i += 1; for _ in 0..k { let z = (*avcc.get(i).ok_or_else(bad)? as usize) << 8 | *avcc.get(i + 1).ok_or_else(bad)? as usize; head.extend([0, 0, 0, 1]); head.extend(avcc.get(i + 2..i + 2 + z).ok_or_else(bad)?); i += 2 + z; } }
    let (mut out, mut shown) = (vec![], 0usize);
    let mut take = |y: &DecodedYUV, out: &mut Vec<image::RgbImage>| {
        let s = (order[shown.min(n - 1)] - order[0]) as f64 / scale;
        shown += 1;
        if s + 1e-6 < out.len() as f64 * every || out.len() >= most { return; }
        let (w, h) = y.dimensions();
        let mut b = vec![0; w * h * 3];
        y.write_rgb8(&mut b);
        let Some(i) = image::RgbImage::from_raw(w as u32, h as u32, b) else { return };
        let k = (side as f32 / w.max(h) as f32).min(1.0);
        let i = image::imageops::thumbnail(&i, ((w as f32 * k) as u32).max(2), ((h as f32 * k) as u32).max(2));
        out.push(match turn { 1 => image::imageops::rotate90(&i), 2 => image::imageops::rotate180(&i), 3 => image::imageops::rotate270(&i), _ => i });
    };
    for (o, z) in parts {
        let Some(s) = b.get(o..o + z) else { break };
        let mut d = std::mem::take(&mut head);
        let mut i = 0;
        while i + len < s.len() { let k = s[i..i + len].iter().fold(0, |a, x| a << 8 | *x as usize); i += len; let Some(x) = s.get(i..i + k) else { break }; d.extend([0, 0, 0, 1]); d.extend(x); i += k; }
        if let Ok(Some(y)) = dec.decode(&d) { take(&y, &mut out); }
    }
    if let Ok(l) = dec.flush_remaining() { for y in &l { take(y, &mut out); } }
    if out.is_empty() { return Err(OTHER.into()); }
    Ok(Clip { frames: out, every: every as f32 })
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn a_film_survives_being_written_and_read() {
        let dir = std::env::temp_dir().join(format!("real-film-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.mp4");
        let mut m = Film::new(320, 180, 30).unwrap();
        for i in 0..60 { let k = (i * 4) as u8; m.add(&egui::ColorImage { size: [320, 180], pixels: (0..320 * 180).map(|p| if p % 320 < 160 { egui::Color32::from_rgb(k, 40, 200) } else { egui::Color32::from_rgb(230, 220, 30) }).collect() }).unwrap(); }
        // A sweep and some noise, to try the whole range.
        let mut r = 1u32;
        let s: Vec<f32> = (0..RATE * 2).flat_map(|i| { let t = i as f32 / RATE as f32; r ^= r << 13; r ^= r >> 17; r ^= r << 5; let x = (t * t * 900.0 * PI * 2.0 + t * 700.0).sin() * 0.4; [x, x * 0.5 + (r as f32 / u32::MAX as f32 - 0.5) * 0.05] }).collect();
        std::fs::write(&f, m.finish(Some(&s)).unwrap()).unwrap();
        let c = read(&f, 20, 10.0, 160).unwrap();
        assert!(c.frames.len() == 20 && (c.every - 0.1).abs() < 0.01, "{} {}", c.frames.len(), c.every);
        assert_eq!(c.frames[0].dimensions(), (160, 90));
        for (i, f) in c.frames.iter().enumerate() { let (a, b) = (f.get_pixel(40, 45), f.get_pixel(120, 45)); let k = i as i32 * 12; assert!((a[0] as i32 - k).abs() < 14 && (a[2] as i32 - 200).abs() < 14 && b[0] > 210 && b[2] < 60, "{i}: {a:?} {b:?}"); }
        // Another decoder hears what went in.
        let d: Vec<f32> = crate::sound::Track::open(&f).unwrap().collect();
        assert!(d.len() > s.len() - 4096, "{} {}", d.len(), s.len());
        let (mut best, mut off) = (f32::MIN, 0);
        for o in (0..4400).step_by(2) { let c: f32 = (20_000..24_000).step_by(2).map(|i| s[i] * d[i + o]).sum(); if c > best { (best, off) = (c, o); } }
        let (mut e, mut p, mut g) = (0.0f32, 0.0f32, 0.0f32);
        for i in 8000..s.len() - 8000 { let (a, b) = (s[i], d[i + off]); e += (a - b) * (a - b); p += a * a; g += a * b; }
        println!("late by {} samples, loudness {:.3}, {:.1} dB clean, {} bytes", off / 2, g / p, 10.0 * (p / e).log10(), std::fs::metadata(&f).unwrap().len());
        assert!((g / p - 1.0).abs() < 0.05 && p / e > 60.0);
        for bad in [&b"nonsense"[..], &std::fs::read(&f).unwrap()[..3000]] { let q = dir.join("b.mp4"); std::fs::write(&q, bad).unwrap(); assert!(read(&q, 4, 4.0, 64).is_err()); }
        if let Ok(k) = std::env::var("REAL_FILM") { std::fs::copy(&f, k).unwrap(); }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
#[cfg(test)]
mod other {
    /// Films made by other programs, given by hand.
    #[test]
    fn reads_given_files() { for f in std::env::var("REAL_READ").unwrap_or_default().split(',').filter(|f| !f.is_empty()) { let c = super::read(f.as_ref(), 8, 10.0, 320).unwrap(); println!("read {f}: {} frames {:?} every {}", c.frames.len(), c.frames[0].dimensions(), c.every); let (w, h) = c.frames[0].dimensions(); let mut s = image::RgbImage::new(w * c.frames.len() as u32, h); for (i, x) in c.frames.iter().enumerate() { image::imageops::replace(&mut s, x, i as i64 * w as i64, 0); } s.save(format!("{f}.png")).unwrap(); } }
}
