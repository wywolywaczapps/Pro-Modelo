#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
fn main() {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if let Err(e) = real::desktop() { eprintln!("{e}"); std::process::exit(1); }
}
