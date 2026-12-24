//! One table drives the menus, the shortcuts and the command search.
use crate::{editor::*, modifiers::*, ops, ops::{MergeAt, SelMode}, prims::*, render::Shading};
use egui::{Key, KeyboardShortcut, Modifiers};
use egui_phosphor::regular as ph;
use glam::Vec2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum C {
    New, Open, Save, SaveAs, Import, Export, Menu, Undo, Redo, Search, AddMenu, Fps, Sound, Music, Link, Keys, Vfx, Effect(u8), FxPlay, Anim, AddKey, Attach, Detach, Record, Sfx, AddRef, Refs, Lamp(bool), Base, Shadows, Lighting,
    Add(Prim), Text, Dup, Delete, DelV, DelE, DelF, Dissolve, DissolveFlat, Join, SepLoose, Separate, Hide, Unhide, Apply, ApplyMods, OriginCenter, OriginCursor, CursorSel, CursorZero,
    Smooth, Flat, Sub, Union, Inter, AddMod(u8), Tab, Sculpt, ObjMode, SV, SE, SF, All, None, Invert, Grow, Shrink, Linked, Bounds, NonManifold, BoxSel,
    Move, Rotate, Scale, Extrude, ExtrudeEach, Inset, Bevel, BevelV, Loop, Knife, Subdivide, Bridge, Fill, GridFill, FillHoles, Connect, MergeC, MergeF, MergeL, MergeAll, MergeD, Split, Tri, Quads, Poke, FlipN, RecalcN, Fatten, SmoothV, ToSphere, Random, Spin, Slice,
    Remesh, UvSmart, UvBox, UvView, UvCyl, UvSphere, UvWin,
    Front, Back, Right, Left, Top, Bottom, Ortho, FrameSel, FrameAll, Xray, Wire, Grid, Checker, ShadeW, ShadeS, ShadeM, Panel, Prop, Snap, Mirror(u8),
}
pub struct Cmd { pub c: C, pub name: String, pub icon: &'static str, pub menu: &'static str, pub key: Option<KeyboardShortcut>, pub modes: u8 }
pub const OBJ: u8 = 1; pub const EDT: u8 = 2; pub const SCU: u8 = 4; pub const ANY: u8 = 7;
pub fn bit(m: Mode) -> u8 { match m { Mode::Object => OBJ, Mode::Edit => EDT, Mode::Sculpt => SCU } }

pub fn table() -> &'static [Cmd] {
    static T: std::sync::OnceLock<Vec<Cmd>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let (n, c, s, a) = (Modifiers::NONE, Modifiers::COMMAND, Modifiers::SHIFT, Modifiers::ALT);
        let cs = Modifiers { shift: true, ..c };
        let mut v = vec![];
        let mut add = |c, name: &str, icon, menu, modes, key: Option<(Modifiers, Key)>| v.push(Cmd { c, name: name.into(), icon, menu, modes, key: key.map(|k| KeyboardShortcut::new(k.0, k.1)) });
        use Key as K;
        add(C::New, "New", ph::FILE_PLUS, "File", ANY, Some((c, K::N)));
        add(C::Open, "Open…", ph::FOLDER_OPEN, "File", ANY, Some((c, K::O)));
        add(C::Save, "Save", ph::FLOPPY_DISK, "File", ANY, Some((c, K::S)));
        add(C::SaveAs, "Save as…", ph::FLOPPY_DISK, "File", ANY, Some((cs, K::S)));
        add(C::Import, "Import model…", ph::DOWNLOAD_SIMPLE, "File", ANY, Some((c, K::I)));
        add(C::Export, "Export…", ph::EXPORT, "File", ANY, Some((c, K::E)));
        add(C::Menu, "Main menu", ph::HOUSE, "File", ANY, None);
        add(C::Undo, "Undo", ph::ARROW_U_UP_LEFT, "Edit", ANY, Some((c, K::Z)));
        add(C::Redo, "Redo", ph::ARROW_U_UP_RIGHT, "Edit", ANY, Some((cs, K::Z)));
        add(C::Search, "Search commands", ph::MAGNIFYING_GLASS, "Edit", ANY, Some((n, K::F3)));
        add(C::AddMenu, "Add menu at pointer", ph::PLUS, "Edit", ANY, Some((s, K::A)));
        add(C::Keys, "Keyboard shortcuts", ph::KEYBOARD, "Edit", ANY, Some((n, K::F1)));
        for p in Prim::ALL { add(C::Add(p), p.name(), prim_icon(p), "Add", ANY, None); }
        add(C::Text, "Text", ph::TEXT_T, "Add", ANY, None);
        add(C::Lamp(false), "Light", ph::LIGHTBULB, "Add", ANY, None);
        add(C::Lamp(true), "Spotlight", ph::FLASHLIGHT, "Add", ANY, None);
        for (i, n) in crate::vfx::PRESETS.iter().enumerate() { add(C::Effect(i as u8), n, fx_icon(n), "Effects", ANY, None); }
        add(C::Move, "Move", ph::ARROWS_OUT_CARDINAL, "Object", OBJ, Some((n, K::G)));
        add(C::Rotate, "Rotate", ph::ARROW_CLOCKWISE, "Object", OBJ, Some((n, K::R)));
        add(C::Scale, "Scale", ph::RESIZE, "Object", OBJ, Some((n, K::S)));
        add(C::Dup, "Duplicate", ph::COPY, "Object", OBJ, Some((s, K::D)));
        add(C::Delete, "Delete", ph::TRASH, "Object", OBJ, Some((n, K::X)));
        add(C::Attach, "Attach to last selected", ph::LINK_SIMPLE, "Object", OBJ, Some((c, K::P)));
        add(C::Detach, "Detach", ph::LINK_BREAK, "Object", OBJ, None);
        add(C::Join, "Join", ph::LINK, "Object", OBJ, Some((c, K::J)));
        add(C::SepLoose, "Separate loose parts", ph::SCISSORS, "Object", OBJ, None);
        add(C::Sub, "Boolean subtract", ph::SUBTRACT, "Object", OBJ, None);
        add(C::Union, "Boolean union", ph::UNITE, "Object", OBJ, None);
        add(C::Inter, "Boolean intersect", ph::INTERSECT, "Object", OBJ, None);
        for (i, x) in ["X", "Y", "Z"].iter().enumerate() { add(C::Mirror(i as u8), &format!("Mirror {x}"), ph::FLIP_HORIZONTAL, "Object", OBJ, None); }
        add(C::Smooth, "Shade smooth", ph::CIRCLE_HALF, "Object", ANY, None);
        add(C::Flat, "Shade flat", ph::DIAMOND, "Object", ANY, None);
        add(C::Apply, "Apply transforms", ph::CHECK_SQUARE, "Object", OBJ, Some((c, K::A)));
        add(C::ApplyMods, "Apply all modifiers", ph::STACK, "Object", OBJ, None);
        add(C::OriginCenter, "Origin to center", ph::CROSSHAIR, "Object", OBJ, None);
        add(C::OriginCursor, "Origin to cursor", ph::CROSSHAIR_SIMPLE, "Object", OBJ, None);
        add(C::CursorSel, "Cursor to selection", ph::TARGET, "Object", OBJ | EDT, None);
        add(C::CursorZero, "Cursor to world center", ph::GPS_FIX, "Object", OBJ | EDT, None);
        add(C::Remesh, "Remesh", ph::ATOM, "Object", OBJ | SCU, None);
        add(C::Hide, "Hide", ph::EYE_SLASH, "Object", OBJ, Some((n, K::H)));
        add(C::Unhide, "Show all", ph::EYE, "Object", OBJ, Some((a, K::H)));
        for (i, m) in Mod::all().iter().enumerate() { add(C::AddMod(i as u8), m.name(), mod_icon(m), "Modifiers", ANY, None); }
        add(C::Move, "Move", ph::ARROWS_OUT_CARDINAL, "Mesh", EDT, Some((n, K::G)));
        add(C::Rotate, "Rotate", ph::ARROW_CLOCKWISE, "Mesh", EDT, Some((n, K::R)));
        add(C::Scale, "Scale", ph::RESIZE, "Mesh", EDT, Some((n, K::S)));
        add(C::Extrude, "Extrude", ph::ARROW_LINE_UP, "Mesh", EDT, Some((n, K::E)));
        add(C::ExtrudeEach, "Extrude individual", ph::ARROWS_OUT_LINE_VERTICAL, "Mesh", EDT, Some((a, K::E)));
        add(C::Inset, "Inset faces", ph::FRAME_CORNERS, "Mesh", EDT, Some((n, K::I)));
        add(C::Bevel, "Bevel edges", ph::CORNERS_IN, "Mesh", EDT, Some((c, K::B)));
        add(C::BevelV, "Bevel vertices", ph::OCTAGON, "Mesh", EDT, Some((cs, K::B)));
        add(C::Loop, "Loop cut", ph::SPLIT_HORIZONTAL, "Mesh", EDT, Some((c, K::R)));
        add(C::Knife, "Knife", ph::KNIFE, "Mesh", EDT, Some((n, K::K)));
        add(C::Slice, "Slice in half", ph::SQUARE_HALF, "Mesh", EDT, None);
        add(C::Subdivide, "Subdivide", ph::GRID_FOUR, "Mesh", EDT, None);
        add(C::Dup, "Duplicate", ph::COPY, "Mesh", EDT, Some((s, K::D)));
        add(C::Separate, "Separate to new object", ph::SCISSORS, "Mesh", EDT, Some((n, K::P)));
        add(C::Split, "Split off faces", ph::SCISSORS, "Mesh", EDT, Some((n, K::Y)));
        add(C::Spin, "Spin around cursor", ph::SPIRAL, "Mesh", EDT, None);
        add(C::Delete, "Delete selected", ph::TRASH, "Mesh", EDT, Some((n, K::X)));
        add(C::DelV, "Delete vertices", ph::TRASH, "Mesh", EDT, None);
        add(C::DelE, "Delete edges", ph::TRASH, "Mesh", EDT, None);
        add(C::DelF, "Delete faces only", ph::TRASH, "Mesh", EDT, None);
        add(C::Dissolve, "Dissolve", ph::DROP, "Mesh", EDT, Some((c, K::X)));
        add(C::DissolveFlat, "Dissolve flat areas", ph::DROP, "Mesh", EDT, None);
        add(C::Fill, "Make edge / face", ph::BOUNDING_BOX, "Vertex & Edge", EDT, Some((n, K::F)));
        add(C::Connect, "Connect vertices", ph::LINE_SEGMENT, "Vertex & Edge", EDT, Some((n, K::J)));
        add(C::Bridge, "Bridge loops", ph::BRIDGE, "Vertex & Edge", EDT, None);
        add(C::GridFill, "Grid fill", ph::GRID_FOUR, "Vertex & Edge", EDT, None);
        add(C::FillHoles, "Fill all holes", ph::PAINT_BUCKET, "Vertex & Edge", EDT, None);
        add(C::MergeC, "Merge at center", ph::ARROWS_IN, "Vertex & Edge", EDT, Some((n, K::M)));
        add(C::MergeF, "Merge at first", ph::ARROWS_IN, "Vertex & Edge", EDT, None);
        add(C::MergeL, "Merge at last", ph::ARROWS_IN, "Vertex & Edge", EDT, None);
        add(C::MergeAll, "Collapse edges", ph::ARROWS_IN, "Vertex & Edge", EDT, None);
        add(C::MergeD, "Merge by distance", ph::ARROWS_IN, "Vertex & Edge", EDT, None);
        add(C::SmoothV, "Smooth vertices", ph::WAVES, "Vertex & Edge", EDT, None);
        add(C::Fatten, "Shrink / fatten", ph::ARROWS_OUT, "Vertex & Edge", EDT, Some((a, K::S)));
        add(C::ToSphere, "To sphere", ph::SPHERE, "Vertex & Edge", EDT, None);
        add(C::Random, "Randomize", ph::SPARKLE, "Vertex & Edge", EDT, None);
        add(C::Tri, "Triangulate", ph::TRIANGLE, "Face & UV", EDT, Some((c, K::T)));
        add(C::Quads, "Tris to quads", ph::SQUARES_FOUR, "Face & UV", EDT, Some((a, K::J)));
        add(C::Poke, "Poke faces", ph::DOT, "Face & UV", EDT, None);
        add(C::FlipN, "Flip normals", ph::SWAP, "Face & UV", EDT, None);
        add(C::RecalcN, "Recalculate normals", ph::ARROWS_CLOCKWISE, "Face & UV", EDT, Some((s, K::N)));
        add(C::UvSmart, "Smart UV unwrap", ph::CHECKERBOARD, "Face & UV", EDT, Some((n, K::U)));
        add(C::UvBox, "UV cube projection", ph::CUBE, "Face & UV", EDT, None);
        add(C::UvCyl, "UV cylinder projection", ph::CYLINDER, "Face & UV", EDT, None);
        add(C::UvSphere, "UV sphere projection", ph::SPHERE, "Face & UV", EDT, None);
        add(C::UvView, "UV project from view", ph::EYE, "Face & UV", EDT, None);
        add(C::All, "Select all", ph::SELECTION_ALL, "Select", ANY, Some((n, K::A)));
        add(C::None, "Select none", ph::SELECTION, "Select", ANY, Some((a, K::A)));
        add(C::Invert, "Invert", ph::SELECTION_INVERSE, "Select", ANY, None);
        add(C::BoxSel, "Box select", ph::SELECTION, "Select", OBJ | EDT, Some((n, K::B)));
        add(C::Linked, "Select linked", ph::LINK, "Select", EDT, Some((n, K::L)));
        add(C::Grow, "Grow", ph::ARROWS_OUT, "Select", EDT, Some((c, K::Plus)));
        add(C::Shrink, "Shrink", ph::ARROWS_IN, "Select", EDT, Some((c, K::Minus)));
        add(C::Bounds, "Open edges", ph::LINE_SEGMENTS, "Select", EDT, None);
        add(C::NonManifold, "Problem edges", ph::WARNING, "Select", EDT, None);
        add(C::Tab, "Toggle Edit mode", ph::VECTOR_THREE, "View", ANY, Some((n, K::Tab)));
        add(C::Sculpt, "Sculpt mode", ph::PAINT_BRUSH, "View", OBJ | EDT, Some((Modifiers::CTRL, K::Tab)));
        add(C::Record, "Record a video", ph::VIDEO_CAMERA, "View", ANY, None);
        add(C::Sfx, "Sound effects", ph::SPEAKER_HIGH, "View", ANY, None);
        add(C::AddRef, "Add reference", ph::IMAGE, "View", ANY, None);
        add(C::Refs, "Show references", ph::IMAGES, "View", ANY, None);
        add(C::Vfx, "VFX studio", ph::SPARKLE, "View", ANY, None);
        add(C::Anim, "Animator", ph::FILM_STRIP, "View", ANY, None);
        add(C::AddKey, "Add keyframe", ph::DIAMOND, "View", OBJ, Some((n, K::K)));
        add(C::FxPlay, "Play or pause", ph::PLAY, "View", ANY, Some((n, K::Space)));
        add(C::ObjMode, "Object mode", ph::CUBE, "View", EDT | SCU, None);
        add(C::SV, "Vertex select", ph::DOT, "View", EDT, Some((n, K::Num1)));
        add(C::SE, "Edge select", ph::LINE_SEGMENT, "View", EDT, Some((n, K::Num2)));
        add(C::SF, "Face select", ph::CUBE_FOCUS, "View", EDT, Some((n, K::Num3)));
        add(C::Front, "Front view", ph::SQUARE_HALF_BOTTOM, "View", ANY, Some((n, K::Num1)));
        add(C::Right, "Right view", ph::ALIGN_RIGHT, "View", ANY, Some((n, K::Num3)));
        add(C::Top, "Top view", ph::ALIGN_TOP, "View", ANY, Some((n, K::Num7)));
        add(C::Back, "Back view", ph::SQUARE_HALF, "View", ANY, None);
        add(C::Left, "Left view", ph::ALIGN_LEFT, "View", ANY, None);
        add(C::Bottom, "Bottom view", ph::ALIGN_BOTTOM, "View", ANY, None);
        add(C::Ortho, "Perspective / orthographic", ph::PERSPECTIVE, "View", ANY, Some((n, K::Num5)));
        add(C::FrameSel, "Frame selected", ph::CORNERS_OUT, "View", ANY, Some((n, K::Period)));
        add(C::FrameAll, "Frame everything", ph::CORNERS_OUT, "View", ANY, Some((n, K::Home)));
        add(C::ShadeW, "Wireframe view", ph::GLOBE_SIMPLE, "View", ANY, None);
        add(C::ShadeS, "Solid view", ph::CIRCLE_HALF, "View", ANY, None);
        add(C::ShadeM, "Material view", ph::PALETTE, "View", ANY, None);
        add(C::Xray, "X-ray", ph::SCAN, "View", ANY, Some((a, K::Z)));
        add(C::Wire, "Show wires", ph::POLYGON, "View", ANY, None);
        add(C::Grid, "Show grid", ph::GRID_FOUR, "View", ANY, None);
        add(C::Lighting, "Lighting…", ph::SUN_HORIZON, "View", ANY, None);
        add(C::Base, "Show baseplate", ph::CHECKERBOARD, "View", ANY, None);
        add(C::Shadows, "Shadows", ph::SUN, "View", ANY, None);
        add(C::Checker, "Checker texture", ph::CHECKERBOARD, "View", ANY, None);
        add(C::UvWin, "UV layout", ph::IMAGE, "View", ANY, None);
        add(C::Fps, "FPS counter", ph::GAUGE, "View", ANY, None);
        add(C::Sound, "Interface sounds", ph::SPEAKER_HIGH, "View", ANY, None);
        add(C::Music, "Menu music", ph::MUSIC_NOTES, "View", ANY, None);
        add(C::Link, "Connect an AI", ph::PLUGS_CONNECTED, "View", ANY, None);
        add(C::Panel, "Side panel", ph::SIDEBAR_SIMPLE, "View", ANY, Some((n, K::N)));
        add(C::Prop, "Proportional editing", ph::WAVES, "View", EDT, Some((n, K::O)));
        add(C::Snap, "Snapping", ph::MAGNET, "View", OBJ | EDT, None);
        v
    })
}
pub fn fx_icon(n: &str) -> &'static str {
    match n { "Fire" => ph::FLAME, "Smoke" => ph::CLOUD, "Explosion" => ph::FIRE, "Sparks" => ph::LIGHTNING, "Magic" => ph::MAGIC_WAND, "Portal" => ph::CIRCLE_DASHED, "Aura" => ph::SUN, "Fountain" => ph::DROP, "Rain" => ph::CLOUD_RAIN, "Snow" => ph::SNOWFLAKE, "Confetti" => ph::CONFETTI, _ => ph::SPARKLE }
}
pub fn prim_icon(p: Prim) -> &'static str {
    use Prim::*;
    match p { Plane => ph::SQUARE, Cube => ph::CUBE, Circle => ph::CIRCLE, UvSphere => ph::GLOBE, IcoSphere => ph::SPHERE, Cylinder => ph::CYLINDER, Cone => ph::TRAFFIC_CONE, Pyramid => ph::TRIANGLE, Torus => ph::RECORD, Grid => ph::GRID_FOUR, Wedge => ph::ANGLE, CornerWedge => ph::TENT, Tube => ph::PIPE, Capsule => ph::PILL, Stairs => ph::STAIRS, Arch => ph::BRIDGE, Gear => ph::GEAR_SIX, Path => ph::PATH, Vertex => ph::DOT }
}

pub fn mod_icon(m: &Mod) -> &'static str {
    use Mod::*;
    match m { Subsurf { .. } => ph::CIRCLES_THREE_PLUS, Mirror { .. } => ph::FLIP_HORIZONTAL, Array { .. } => ph::DOTS_THREE_OUTLINE, RadialArray { .. } => ph::FLOWER, Solidify { .. } => ph::STACK, Mod::Bevel { .. } => ph::CORNERS_IN, Boolean { .. } => ph::UNITE, Decimate { .. } => ph::TRIANGLE, Remesh { .. } => ph::ATOM, Smooth { .. } => ph::WAVES, SimpleDeform { .. } => ph::SPIRAL, Displace { .. } => ph::MOUNTAINS, Cast { .. } => ph::SPHERE, Wireframe { .. } => ph::GLOBE_SIMPLE, Skin { .. } => ph::PIPE, Screw { .. } => ph::SCREWDRIVER, Triangulate => ph::TRIANGLE_DASHED, Weld { .. } => ph::DROP }
}

/// Run everything that only touches the editor. Returns false if the app has to handle it.
pub fn run(ed: &mut Editor, c: C, mouse: Vec2) -> bool {
    use std::f32::consts::{FRAC_PI_2 as Q, PI};
    if ed.modal.is_some() && !matches!(c, C::Undo) { return true; }
    let edit = ed.mode == Mode::Edit;
    // A sensible first size for drags and settings.
    let unit = ed.active().map(|o| { let (a, b) = o.mesh.bounds(); (b - a).max_element().max(0.01) }).unwrap_or(1.0);
    // New shapes are placed, not sculpted into the current one.
    if ed.mode == Mode::Sculpt && matches!(c, C::Add(_) | C::Text) { ed.set_mode(Mode::Object); }
    // These rework the shape itself, which has to be done at rest.
    if matches!(c, C::Apply | C::ApplyMods | C::OriginCenter | C::OriginCursor | C::Join | C::SepLoose | C::Mirror(_) | C::Sub | C::Union | C::Inter | C::Remesh) { ed.leave_anim(); }
    match c {
        C::Undo => ed.undo(), C::Redo => ed.redo(),
        C::AddMod(_) | C::Remesh | C::OriginCenter | C::OriginCursor if ed.active().is_some_and(|o| o.soft()) => ed.err("That works on shapes"),
        C::Add(p) => { let mut o = p.defaults(); if edit { o.size *= unit * 0.25; } let at = ed.cursor; ed.run(Op::Add { prim: p, o, at }); }
        C::Text => { let at = ed.cursor; ed.run(Op::Text { s: "Real".into(), size: 1.5, depth: 0.3, at }); }
        C::Dup => if edit { ed.do_edit("Duplicate", |m, s| if s.any() { ops::duplicate(m, s); Ok(()) } else { Err("Nothing is selected") }); if ed.esel.any() { ed.begin(Xf::Move, None, mouse, false); } } else if ed.duplicate() { ed.begin(Xf::Move, None, mouse, false) },
        C::Delete => if edit { let k = ed.smode; ed.delete_elems(k) } else { ed.delete_objects() },
        C::DelV => ed.delete_elems(SelMode::Vert), C::DelE => ed.delete_elems(SelMode::Edge), C::DelF => ed.delete_elems(SelMode::Face),
        C::Dissolve => ed.dissolve(), C::DissolveFlat => { ed.run(Op::DissolveFlat { angle: 5.0 }); }
        C::Join => ed.join(), C::SepLoose => ed.separate_loose(), C::Separate => ed.separate_sel(),
        C::Hide => { ed.push("Hide"); for i in ed.sel.clone() { if let Some(o) = ed.scene.get_mut(i) { o.visible = false; } } ed.sel.clear(); }
        C::Unhide => { ed.push("Show All"); ed.scene.objects.iter_mut().for_each(|o| o.visible = true); }
        C::Apply => ed.apply_xform(), C::ApplyMods => ed.apply_mods(), C::OriginCenter => ed.origin_to_center(true), C::OriginCursor => ed.origin_to_cursor(),
        C::CursorSel => { let p = ed.pivot; ed.pivot = Pivot::Median; if let Some(x) = ed.pivot_point() { ed.cursor = x; } ed.pivot = p; }
        C::CursorZero => ed.cursor = glam::Vec3::ZERO,
        C::Smooth => ed.shade(true), C::Flat => ed.shade(false),
        C::Sub => ed.quick_bool(BoolOp::Difference), C::Union => ed.quick_bool(BoolOp::Union), C::Inter => ed.quick_bool(BoolOp::Intersect),
        C::Mirror(a) => { ed.push("Mirror"); let Some(p) = ed.pivot_point() else { return true }; for i in ed.sel.clone() { if let Some(o) = ed.scene.get_mut(i) { let mut s = glam::Vec3::ONE; s[a as usize] = -1.0; let t = glam::Mat4::from_translation(p) * glam::Mat4::from_scale(s) * glam::Mat4::from_translation(-p); let m = t * o.mat(); o.set_mat(m); if o.rot != glam::Vec3::ZERO || !matches!(o.prim, Some(Prim::Cube | Prim::UvSphere | Prim::Cylinder)) { o.prim = None; } } } }
        C::AddMod(i) => if ed.active().is_some() { ed.push("Add Modifier"); let mut m = Mod::all()[i as usize].clone(); if let Mod::Bevel { width, .. } = &mut m { *width = unit * 0.04; } ed.active_mut().unwrap().mods.push(Modifier { on: true, m }); } else { ed.err("Select an object first") },
        C::Tab => { let m = if ed.mode == Mode::Object { Mode::Edit } else { Mode::Object }; ed.set_mode(m) }
        C::Sculpt => ed.set_mode(Mode::Sculpt), C::ObjMode => { ed.leave_vfx(); ed.leave_anim(); ed.set_mode(Mode::Object) }
        C::Vfx => ed.enter_vfx(),
        C::Effect(i) => ed.add_effect(crate::vfx::PRESETS[i as usize]),
        C::FxPlay => if ed.anim { ed.toggle_play() } else { ed.fx_play = !ed.fx_play },
        C::Anim => ed.enter_anim(),
        C::AddKey => if ed.sel.is_empty() { ed.err("Select an object to key") } else { ed.set_mode(Mode::Object); if !ed.anim { ed.enter_anim(); } ed.push("Add Keyframe"); let l = ed.sel.clone(); ed.key_at(&l); },
        C::Attach => ed.attach_sel(), C::Detach => ed.detach_sel(),
        C::Lamp(spot) => ed.add_lamp(if spot { crate::light::Bulb::Spot } else { crate::light::Bulb::Point }),
        C::Base => { ed.push("Baseplate"); ed.scene.sky.base ^= true; } C::Shadows => { ed.push("Shadows"); ed.scene.sky.shadows ^= true; }
        C::SV => ed.set_smode(SelMode::Vert), C::SE => ed.set_smode(SelMode::Edge), C::SF => ed.set_smode(SelMode::Face),
        C::All => ed.select_all(true), C::None => ed.select_all(false), C::Invert => ed.invert_sel(), C::Grow => ed.grow(true), C::Shrink => ed.grow(false), C::Linked => ed.linked(),
        C::Bounds => { ed.set_smode(SelMode::Edge); ed.select_by(|m| ops::Sel::from_edges(m, m.edge_faces().iter().filter(|x| x.1.len() == 1).map(|x| *x.0))) }
        C::NonManifold => { ed.set_smode(SelMode::Edge); ed.select_by(|m| ops::Sel::from_edges(m, m.edge_faces().iter().filter(|x| x.1.len() != 2).map(|x| *x.0))) }
        C::BoxSel => ed.tool = Tool::Box,
        C::Move => ed.begin(Xf::Move, None, mouse, false), C::Rotate => ed.begin(Xf::Rotate, None, mouse, false), C::Scale => ed.begin(Xf::Scale, None, mouse, false),
        C::Extrude => if ed.esel.f.iter().any(|f| *f) { ed.run_drag(Op::Extrude { dist: 0.0 }, mouse) } else if ed.run(Op::Extrude { dist: 0.0 }) { ed.last = None; ed.begin(Xf::Move, None, mouse, false) },
        C::ExtrudeEach => ed.run_drag(Op::ExtrudeEach { dist: 0.0 }, mouse),
        C::Inset => ed.run_drag(Op::Inset { w: 0.0, depth: 0.0, each: false }, mouse),
        C::Bevel => ed.run_drag(Op::Bevel { w: 0.0, segs: 3, profile: 0.5 }, mouse),
        C::BevelV => ed.run_drag(Op::BevelVerts { w: 0.0 }, mouse),
        C::Fatten => ed.run_drag(Op::Fatten { d: 0.0 }, mouse),
        C::Loop => ed.tool = Tool::LoopCut, C::Knife => ed.tool = Tool::Knife,
        C::Slice => { let p = ed.active().map(|o| { let (a, b) = o.mesh.bounds(); o.mat().transform_point3((a + b) * 0.5) }).unwrap_or_default(); ed.run(Op::Slice { p, n: glam::Vec3::Z, clear: true, fill: true, flip: false }); }
        C::Subdivide => { ed.run(Op::Subdivide { n: 1, smooth: 0.0 }); }
        C::Bridge => { ed.run(Op::Bridge { cuts: 0, twist: 0 }); }
        C::Fill => ed.do_edit("Make Face", |m, s| if ops::fill(m, s) { Ok(()) } else { Err("Select two or more vertices to join") }),
        C::GridFill => ed.do_edit("Grid Fill", |m, s| if ops::grid_fill(m, s) { Ok(()) } else { Err("Select a closed loop with an even number of edges") }),
        C::FillHoles => ed.do_edit("Fill Holes", |m, _| if ops::fill_all_holes(m) > 0 { Ok(()) } else { Err("There are no holes to fill") }),
        C::Connect => ed.do_edit("Connect", |m, s| { ops::connect(m, s); Ok(()) }),
        C::MergeC => ed.merge(MergeAt::Center), C::MergeF => ed.merge(MergeAt::First), C::MergeL => ed.merge(MergeAt::Last), C::MergeAll => ed.merge(MergeAt::Collapse),
        C::MergeD => { let a = ed.active().map(|o| o.mesh.pos.len()).unwrap_or(0); if ed.run(Op::MergeDist { d: 0.001 }) { let b = ed.active().map(|o| o.mesh.pos.len()).unwrap_or(0); ed.say(format!("Merged {} vertices", a - b)); } }
        C::Split => ed.do_edit("Split", |m, s| { ops::split(m, s); Ok(()) }),
        C::Tri => ed.do_edit("Triangulate", |m, s| { ops::triangulate(m, s); Ok(()) }),
        C::Quads => { ed.run(Op::TrisToQuads { angle: 40.0 }); }
        C::Poke => { ed.run(Op::Poke { off: 0.0 }); }
        C::FlipN => ed.do_edit("Flip Normals", |m, s| { for f in s.faces() { crate::mesh::flip(&mut m.faces[f]); } Ok(()) }),
        C::RecalcN => ed.do_edit("Recalculate Normals", |m, s| { let f = s.f.clone(); ops::recalc_normals(m, Some(&f), false); Ok(()) }),
        C::SmoothV => { ed.run(Op::Smooth { f: 0.5, n: 1 }); } C::ToSphere => { ed.run(Op::ToSphere { f: 1.0 }); }
        C::Random => { ed.run(Op::Random { amt: unit * 0.03, seed: 1 }); }
        C::Spin => { ed.run(Op::Spin { axis: 2, angle: 180.0, steps: 12, height: 0.0 }); }
        C::Remesh => { ed.run(Op::Remesh { res: 48 }); }
        C::UvSmart => { ed.run(Op::Unwrap { angle: 66.0, margin: 0.02 }); }
        C::UvBox => ed.do_edit("Cube Projection", |m, s| { let f = s.faces(); ops::uv_box(m, Some(&f), 0.5); Ok(()) }),
        C::UvCyl | C::UvSphere => ed.do_edit("UV Projection", |m, s| { let f = s.faces(); ops::uv_round(m, &f, c == C::UvSphere); Ok(()) }),
        C::UvView => { let (r, u) = (ed.cam.right(), ed.cam.up()); let i = ed.active().map(|o| o.mat().transpose()).unwrap_or_default(); ed.do_edit("Project From View", |m, s| { let f = s.faces(); ops::uv_plane(m, &f, i.transform_vector3(r), i.transform_vector3(u)); Ok(()) }) }
        C::Front => ed.cam.view(-Q, 0.0), C::Back => ed.cam.view(Q, 0.0), C::Right => ed.cam.view(0.0, 0.0), C::Left => ed.cam.view(PI, 0.0), C::Top => ed.cam.view(-Q, 1.5607), C::Bottom => ed.cam.view(-Q, -1.5607),
        C::Ortho => ed.cam.ortho = !ed.cam.ortho, C::FrameSel => ed.frame_sel(), C::FrameAll => ed.frame_all(),
        C::ShadeW => ed.shading = Shading::Wire, C::ShadeS => ed.shading = Shading::Solid, C::ShadeM => ed.shading = Shading::Material,
        C::Xray => ed.xray = !ed.xray, C::Wire => ed.wire = !ed.wire, C::Grid => ed.grid = !ed.grid, C::Checker => ed.checker = !ed.checker, C::Prop => { ed.prop_edit = !ed.prop_edit; let s = if ed.prop_edit { "Proportional editing on" } else { "Proportional editing off" }; ed.say(s) } C::Snap => ed.snap = !ed.snap,
        _ => return false,
    }
    true
}
