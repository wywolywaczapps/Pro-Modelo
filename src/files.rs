//! Choosing files. A computer shows a dialog and waits; a phone asks its shell, and the answer comes in later.
use std::{path::{Path, PathBuf}, sync::Mutex};

pub const MOBILE: bool = cfg!(any(target_os = "android", target_os = "ios"));
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick { Open, Import, Image, Song, Reference }
pub const SONGS: [&str; 8] = ["mp3", "m4a", "mp4", "mov", "aac", "wav", "flac", "ogg"];
static PICKED: Mutex<Vec<(Pick, PathBuf)>> = Mutex::new(vec![]);

/// Next file chosen for this purpose, if any.
pub fn take(p: Pick) -> Option<PathBuf> { let mut l = PICKED.lock().unwrap(); let i = l.iter().position(|x| x.0 == p)?; Some(l.remove(i).1) }
pub fn chosen(p: Pick, f: PathBuf) { PICKED.lock().unwrap().push((p, f)); }

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod os {
    use super::*;
    pub fn pick(p: Pick) {
        let d = rfd::FileDialog::new();
        match p {
            Pick::Open => if let Some(f) = d.add_filter("Real project", &["real"]).pick_file() { chosen(p, f) },
            Pick::Import => for f in d.add_filter("3D models", &crate::io::IMPORT_EXT).pick_files().unwrap_or_default() { chosen(p, f) },
            Pick::Song => for f in d.add_filter("Songs and videos", &SONGS).pick_files().unwrap_or_default() { chosen(p, f) },
            Pick::Reference => for f in d.add_filter("Pictures and videos", &["png", "jpg", "jpeg", "webp", "bmp", "mp4", "mov", "m4v"]).pick_files().unwrap_or_default() { chosen(p, f) },
            Pick::Image => if let Some(f) = d.add_filter("Image", &["png", "jpg", "jpeg", "webp", "bmp", "tga"]).pick_file() { chosen(p, f) },
        }
    }
    /// Where to write a new file.
    pub fn target(name: &str, ext: &str) -> Option<PathBuf> {
        let what = if ext == "real" { "Real project" } else { ext };
        let p = rfd::FileDialog::new().add_filter(what, &[ext]).set_file_name(format!("{name}.{ext}")).save_file()?;
        Some(if p.extension().is_none() { p.with_extension(ext) } else { p })
    }
    pub fn written(_: &Path) {}
    pub fn project() -> Option<PathBuf> { target("Untitled", "real") }
    pub fn settings() -> Option<PathBuf> { dirs::config_dir().map(|d| d.join("real").join("settings.json")) }
}
#[cfg(any(target_os = "android", target_os = "ios"))]
mod os {
    use super::*;
    use std::sync::OnceLock;
    /// Private settings folder, projects folder, and scratch folder.
    static DIRS: OnceLock<[PathBuf; 3]> = OnceLock::new();
    pub fn set_dirs(d: [PathBuf; 3]) { for p in &d { let _ = std::fs::create_dir_all(p); } let _ = DIRS.set(d); }
    pub fn dir(i: usize) -> &'static Path { &DIRS.get().expect("folders are set at startup")[i] }
    pub fn pick(p: Pick) { crate::mobile::ask(match p { Pick::Open => "open", Pick::Import => "import", Pick::Image => "image", Pick::Song => "song", Pick::Reference => "reference" }.into()); }
    /// Written to scratch first; `written` then lets the person choose where it goes.
    pub fn target(name: &str, ext: &str) -> Option<PathBuf> { Some(dir(2).join(format!("{name}.{ext}"))) }
    pub fn written(p: &Path) { crate::mobile::ask(format!("give:{}", p.display())); }
    /// Projects save straight into the app's own folder, under the first free name.
    pub fn project() -> Option<PathBuf> { (1..).map(|i| dir(1).join(if i == 1 { "Untitled.real".into() } else { format!("Untitled {i}.real") })).find(|p| !p.exists()) }
    pub fn settings() -> Option<PathBuf> { Some(dir(0).join("settings.json")) }
    /// Every saved project, newest first.
    pub fn projects() -> Vec<String> {
        let mut l: Vec<_> = std::fs::read_dir(dir(1)).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "real")).map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.path().display().to_string())).collect();
        l.sort_by(|a, b| b.cmp(a));
        l.into_iter().map(|x| x.1).take(8).collect()
    }
}
pub use os::*;
/// Keeps a few lines about something that went wrong, for the user to pass on.
pub fn report(s: &str) {
    let Some(f) = settings().map(|f| f.with_file_name("report.txt")) else { return };
    let old = std::fs::read_to_string(&f).unwrap_or_default();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let all = format!("[{t}] {s}\n{old}");
    let _ = std::fs::write(f, all.chars().take(16_000).collect::<String>());
}
/// A place for a passing file.
pub fn scratch(name: &str) -> Option<PathBuf> {
    #[cfg(any(target_os = "android", target_os = "ios"))] let d = dir(2).to_path_buf();
    #[cfg(not(any(target_os = "android", target_os = "ios")))] let d = std::env::temp_dir().join("real");
    std::fs::create_dir_all(&d).ok()?;
    Some(d.join(name))
}
/// Pictures of a video in a format only the phone itself can read.
pub fn stills(p: &Path, most: usize, fps: f32, side: u32) -> Option<crate::video::Clip> {
    #[cfg(any(target_os = "android", target_os = "ios"))] { crate::mobile::stills(p, most, fps, side) }
    #[cfg(not(any(target_os = "android", target_os = "ios")))] { let _ = (p, most, fps, side); None }
}
/// Where added songs are kept.
pub fn songs() -> Option<PathBuf> { settings().and_then(|f| Some(f.parent()?.join("songs"))) }
