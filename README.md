# Real

A 3D building and modeling app written in Rust.

![Editor](docs/screenshots/editor.png)

![Animator](docs/screenshots/animate.png)

![VFX studio](docs/screenshots/vfx.png)

| | |
|---|---|
| ![Menu](docs/screenshots/menu.png) | ![Sculpting](docs/screenshots/sculpt.png) |

## Run it

```
cargo run --release
```

The first build takes a few minutes. You need [Rust](https://rustup.rs) and a graphics driver with OpenGL 3.3.
On Linux, also install: `sudo apt install libasound2-dev libxkbcommon-x11-0`

## Phones and Windows

Download them from [real-mcp.dev](https://real-mcp.dev).

Every push to `main` builds all three. To release a new version, change the number in `Cargo.toml`, `android/AndroidManifest.xml` (raise `versionCode` too) and `ios/Info.plist`. The release is made once every build passes, and the website picks it up by itself. Set the `KEYSTORE_B64` repository secret so Android can update over the older version.

- **Android 8 or newer:** open the APK and allow installing from that app. To build it yourself, see `android/build.sh`.
- **iPhone and iPad, iOS 14 or newer:** the IPA is not signed, so install it with a sideloading tool that signs it with your Apple ID. To build it yourself on a Mac, run `ios/build.sh`.

An approved AI can keep building while Real is in the background on a phone. The Connect AI window has a switch for it. It uses some battery, and stops after an hour without a request.

On a phone, projects save inside the app. Use Save As to put a copy somewhere else.

## What it does

- **Shapes:** 19 primitives plus 3D text, with settings you can still change after placing them
- **Edit mode:** extrude, inset, bevel, loop cut, straight-line knife, bridge, fill, merge, dissolve, spin, proportional editing, snapping, UV unwrapping
- **Sculpt mode:** nine brushes, mirroring, masking, remeshing
- **VFX studio:** twelve effects to start from, such as fire, explosions, magic and rain, each made of particle layers you can tune live, with play, pause and scrubbing
- **Python:** AIs model with Blender-style scripts, and you watch every part appear while they build
- **Sound effects:** real recordings such as thunder, engines and footsteps, played in time with the animation and saved as WAV
- **Video:** record the scene with its animation, effects and sounds as an MP4
- **References:** pin pictures and videos in the studio to work from
- **Driving:** make a model a car, press **Drive** and steer it with the joystick or WASD over a test track, with a real spring at every wheel and recorded engine sound. Export the car as GLB and LUAU to drive it in Roblox
- **Animator:** a timeline with keyframes for every part, nine easings, parts that follow other parts, and joints to turn around. Move a part and it keys itself
- **Lighting:** time of day, sun, shadows, lamps and spotlights, over a checkered baseplate
- **Modifiers:** 18, including subdivision surface, mirror, array, boolean, solidify, decimate and remesh
- **Materials:** color, metal, roughness, glow, opacity, your own textures and 26 ready-made ones
- **Import:** GLB, GLTF, FBX, OBJ, STL, RBXM, RBXMX
- **Export:** GLB, FBX, OBJ, STL, RBXM, RBXMX

## Getting around

| Do this | To |
|---|---|
| Joystick, or arrow keys and Page Up / Down | Move |
| Drag empty space | Look around |
| Right-drag, with W A S D Q E | Fly |
| Middle-drag, with Shift to pan | Orbit |
| Scroll | Zoom |
| F3 | Search every command |

The FPS counter, interface sounds and menu music can be turned off in the View menu. The counter keeps the view drawing constantly, so turn it off to save battery.

## Phone layout

Windows narrower than 700 points switch to a layout made for touch. Turn the phone on its side and the tools and menus move to the left and right edges. Try it on a computer with `cargo run --release -- --phone`.

## Menu music

The note button on the main menu turns the music on or off and lets you add your own songs or videos. Fill in the name and who made it, and a "Now playing" popup shows them when the song starts. Songs stay on your device.

## Animating

1. Open **Animate** and pick a part.
2. Drag the playhead to a time, then move, turn or scale the part. That adds a keyframe.
3. Drag keyframes to change their timing, and pick an easing for how it moves to the next one.

To make a hand follow an arm, select the hand, then the arm, and choose **Attach to last selected**. Set **Joint** in the properties to turn an arm around the shoulder.

GLB files keep the animation and the lights. RBXM files keep the lights. Other formats leave both out.

## Roblox

RBXM files can't hold custom meshes. Plain blocks, wedges, balls and cylinders export as real Parts; other shapes are rebuilt from wedges. For a clean mesh, export GLB and use the 3D importer in Roblox Studio. If the mesh is already uploaded, enter its asset ID on the object and it exports as one MeshPart.

Effects export to RBXM as ParticleEmitters using Roblox's own particle textures, so they look close but not identical, and swirl and color variety are left out. Bursts store their size as an `EmitCount` attribute, to use with `:Emit()`. GLB, FBX, OBJ and STL can't hold effects.

## Build with ChatGPT, Claude or Gemini

Real comes with an MCP server that lets ChatGPT, Claude, Gemini and other AIs build in your open project. They can sculpt creatures with blended colors and fur, write scripts for big or exact builds, animate, light, make textures, effects and sounds, film the result and watch it back, work from reference pictures and videos, and check their models for floating parts and holes. See [mcp](mcp/README.md).

## Convert without opening a window

```
real --convert model.fbx model.glb
```

Fonts: Oxanium, Michroma and JetBrains Mono, under the SIL Open Font License (see `assets/fonts`).
