//! Uses the Minecraft font when its files are in assets/fonts, and Oxanium until then.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=assets/fonts");
    println!("cargo:rustc-check-cfg=cfg(minecraft)");
    let out = env::var("OUT_DIR").unwrap();
    let pair = ["assets/fonts/Minecraft-Regular.ttf", "assets/fonts/Minecraft-Bold.ttf"];
    let found = pair.iter().all(|p| Path::new(p).exists());
    let use_ = if found { pair } else { ["assets/fonts/Oxanium-Medium.ttf", "assets/fonts/Oxanium-Bold.ttf"] };
    if found { println!("cargo:rustc-cfg=minecraft"); }
    fs::copy(use_[0], Path::new(&out).join("ui.ttf")).unwrap();
    fs::copy(use_[1], Path::new(&out).join("uib.ttf")).unwrap();
}
