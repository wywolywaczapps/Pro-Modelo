<div align="center">

<img src="assets/logo.png" width="160" alt="Pro Modelo logo">

# PRO MODELO

**Model, sculpt, animate and make visual effects in 3D, on your phone or PC.**

![Rust](https://img.shields.io/badge/Built_with-Rust-orange?style=for-the-badge&logo=rust)
![Android](https://img.shields.io/badge/Android-8%2B-3DDC84?style=for-the-badge&logo=android&logoColor=white)
![iOS](https://img.shields.io/badge/iOS-14%2B-black?style=for-the-badge&logo=apple)
![Windows](https://img.shields.io/badge/Windows-64--bit-0078D6?style=for-the-badge)
![License](https://img.shields.io/badge/License-GPL--3.0-blue?style=for-the-badge)

[**Download**](../../releases) · [**Report a bug**](../../issues) · [**Connect an AI**](mcp/README.md)

<img src="docs/screenshots/editor.png" width="90%" alt="The Pro Modelo editor">

</div>

---

## Contents

- [Features](#features)
- [Screenshots](#screenshots)
- [Install](#install)
- [File formats](#file-formats)
- [Connect an AI](#connect-an-ai)
- [Build from source](#build-from-source)
- [Font](#font)
- [Project layout](#project-layout)
- [Credits and license](#credits-and-license)

## Features

| | |
| --- | --- |
| 🧱 **Modeling** | Extrude, bevel, cut and bridge meshes, with stackable modifiers |
| 🗿 **Sculpting** | Shape models like clay |
| 🎨 **Textures** | Ready-made brick, wood, stone, fur and more |
| 🎬 **Animator** | Automatic keyframes, joints, easings and a timeline |
| ✨ **VFX studio** | Fire, smoke, explosions, magic and rain, tuned layer by layer |
| 💡 **Lighting** | Time of day, lamps, spotlights and sun shadows |
| 🤖 **AI building** | ChatGPT, Claude, Gemini and other MCP clients, with your approval |
| 🎮 **Roblox** | Import and export RBXM, export effects as particle emitters |

## Screenshots

| Menu | Phone |
| --- | --- |
| <img src="docs/screenshots/menu.png" alt="Main menu"> | <img src="docs/screenshots/phone.png" alt="Phone layout"> |
| **Sculpt** | **Animate** |
| <img src="docs/screenshots/sculpt.png" alt="Sculpting"> | <img src="docs/screenshots/animate.png" alt="Animation timeline"> |
| **VFX** | **AI build** |
| <img src="docs/screenshots/vfx.png" alt="VFX studio"> | <img src="docs/screenshots/claude-build.jpg" alt="Model built by an AI"> |

## Install

Get the files from [Releases](../../releases).

| Device | File | How |
| --- | --- | --- |
| Android 8+ | `Real.apk` | Open it and allow installs from your browser |
| iPhone / iPad, iOS 14+ | `Real.ipa` | Sideload with AltStore or Sideloadly |
| Windows 64-bit | `Real.exe` | Run it. Needs OpenGL 3.3 |

## File formats

| | Formats |
| --- | --- |
| **Import** | GLB, GLTF, FBX, OBJ, STL, RBXM, RBXMX |
| **Export** | GLB, FBX, OBJ, STL, RBXM, RBXMX |

Animations export to GLB.

## Connect an AI

1. Deploy the server in [`mcp/`](mcp/) to your own Cloudflare account.
2. In the app, open **View → Connect an AI** and enter your server address.
3. Press **Copy link** and add it to your AI as a custom connector.
4. Press **Approve** when the app asks.

The AI can build, sculpt, animate, add effects and sounds, take screenshots and record videos. It can't open, save or export files on your device. Keep your link private. Full steps: [MCP guide](mcp/README.md).

## Build from source

```bash
git clone https://github.com/wywolywaczapps/Pro-Modelo.git
cd Pro-Modelo
cargo run --release          # desktop
```

| Target | Command | Needs |
| --- | --- | --- |
| Android | `android/build.sh` | Android SDK 35, NDK, JDK, Rust |
| iOS | `ios/build.sh` | macOS with Xcode, Rust |
| Tests | `cargo test --release` | Rust |

GitHub Actions builds the app on every code change to `main`. A new version number in `Cargo.toml` creates a release. To let Android updates install over older versions, add your signing key as the `KEYSTORE_B64` secret.

## Font

The app switches to the Minecraft font when these two files are present:

```
assets/fonts/Minecraft-Regular.ttf
assets/fonts/Minecraft-Bold.ttf
```

Without them it uses Oxanium.

## Project layout

| Path | Contents |
| --- | --- |
| [`src/`](src/) | The app: modeling, sculpting, rigging, animation, VFX, rendering |
| [`android/`](android/) | Android shell and build script |
| [`ios/`](ios/) | iOS shell and build script |
| [`mcp/`](mcp/) | MCP server for AI connections |
| [`assets/`](assets/) | Fonts, icons and sounds |
| [`site/`](site/) | Website |
| [`docs/`](docs/) | Screenshots |

## Credits and license

Pro Modelo is based on [**Real**](https://github.com/nexusrubi/Real) by nexusrubi.
Pro Modelo by **@imnotnathan99** and **IMO™**.

Licensed under [GPL-3.0](LICENSE). Sound credits are in [assets/SOUNDS.md](assets/SOUNDS.md). Fonts keep their own licenses. Minecraft is a trademark of Mojang.
