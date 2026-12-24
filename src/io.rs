//! Import and export. Files use Y-up; Real uses Z-up, so everything is converted on the way through.
use crate::{mesh::*, prims::*, scene::*};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::{collections::HashMap, path::Path, sync::Arc};

pub type Res<T> = Result<T, String>;
fn es<E: std::fmt::Display>(e: E) -> String { e.to_string() }
fn up(p: Vec3) -> Vec3 { Vec3::new(p.x, p.z, -p.y) }
/// Y-up to Z-up.
fn to_z() -> Mat4 { Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) }

#[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
pub const IMPORT_EXT: [&str; 9] = ["glb", "gltf", "fbx", "obj", "stl", "rbxm", "rbxmx", "real", "zip"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fmt { Glb, Fbx, Obj, Stl, Rbxm, Rbxmx, /** Code for a car. */ Luau }
impl Fmt {
    pub const ALL: [Fmt; 6] = [Fmt::Glb, Fmt::Rbxm, Fmt::Rbxmx, Fmt::Fbx, Fmt::Obj, Fmt::Stl];
    pub fn ext(self) -> &'static str { match self { Fmt::Glb => "glb", Fmt::Fbx => "fbx", Fmt::Obj => "obj", Fmt::Stl => "stl", Fmt::Rbxm => "rbxm", Fmt::Rbxmx => "rbxmx", Fmt::Luau => "luau" } }
    pub fn about(self) -> &'static str {
        match self {
            Fmt::Glb => "Best for Roblox Studio's 3D importer, web and engines. Keeps materials and textures.",
            Fmt::Fbx => "For Blender, Unity, Unreal and Maya. Keeps materials and names.",
            Fmt::Obj => "Simple geometry with an .mtl file alongside.",
            Fmt::Stl => "For 3D printing. Shape only.",
            Fmt::Rbxm => "Roblox model you can drag into Studio. Basic shapes become real parts and effects become ParticleEmitters.",
            Fmt::Rbxmx => "Same as RBXM, in readable XML.",
            Fmt::Luau => "Code that makes this car drive in Roblox, with springs, steering and doors that open. Bring the GLB into Studio, then put this in a Script inside it.",
        }
    }
}
#[derive(Clone)]
pub struct ExportOpts { pub only: Option<Vec<u64>>, pub scale: f32, pub max_tris: usize }
impl Default for ExportOpts { fn default() -> Self { ExportOpts { only: None, scale: 1.0, max_tris: 1500 } } }

struct Item<'a> { o: &'a Object, m: Mesh }
fn items<'a>(s: &'a Scene, op: &ExportOpts) -> Vec<Item<'a>> {
    s.objects.iter().filter(|o| match &op.only { Some(l) => l.contains(&o.id), None => o.visible }).map(|o| Item { o, m: s.eval(o) }).filter(|i| !i.m.faces.is_empty()).collect()
}

/// Returns a short human summary.
pub fn export(s: &Scene, path: &Path, f: Fmt, op: &ExportOpts) -> Res<String> {
    let s = &s.resting();
    if f == Fmt::Luau { std::fs::write(path, crate::drive::luau(s)?).map_err(es)?; return Ok("the car's Roblox code".into()); }
    let it = items(s, op);
    let lamps: Vec<&Object> = s.objects.iter().filter(|o| o.lamp.is_some() && match &op.only { Some(l) => l.contains(&o.id), None => o.visible }).collect();
    let fx: Vec<&Object> = s.objects.iter().filter(|o| o.fx.is_some() && match &op.only { Some(l) => l.contains(&o.id), None => o.visible }).collect();
    let roblox = matches!(f, Fmt::Rbxm | Fmt::Rbxmx);
    if it.is_empty() && !fx.is_empty() && !roblox { return Err(format!("{} files can't hold effects. RBXM can", f.ext().to_uppercase())); }
    if it.is_empty() && fx.is_empty() && !(roblox && !lamps.is_empty()) { return Err("Nothing to export: no visible geometry".into()); }
    let n = it.len();
    let tris: usize = it.iter().map(|i| i.m.tri_count()).sum();
    let mut note = format!("{n} object{}, {tris} triangles", if n == 1 { "" } else { "s" });
    match f {
        Fmt::Glb => std::fs::write(path, glb(s, &it, &lamps, op.scale)?).map_err(es)?,
        Fmt::Stl => std::fs::write(path, stl(&it, op.scale)).map_err(es)?,
        Fmt::Obj => obj(&it, op.scale, path)?,
        Fmt::Fbx => std::fs::write(path, fbx(&it, op.scale)).map_err(es)?,
        Fmt::Luau => {}
        Fmt::Rbxm | Fmt::Rbxmx => {
            let (dom, c) = rbx(&it, &fx, &lamps, op);
            let mut b = vec![];
            let kids = dom.root().children().to_vec();
            if f == Fmt::Rbxm { rbx_binary::to_writer(&mut b, &dom, &kids).map_err(es)? } else { rbx_xml::to_writer_default(&mut b, &dom, &kids).map_err(es)? }
            std::fs::write(path, b).map_err(es)?;
            note = format!("{n} object{}, {} parts", if n == 1 { "" } else { "s" }, c.parts);
            if c.reduced > 0 { note += &format!(", {} simplified to fit", c.reduced); }
        }
    }
    if !lamps.is_empty() { note += &if roblox || f == Fmt::Glb { format!(", {} light{}", lamps.len(), if lamps.len() == 1 { "" } else { "s" }) } else { ". Lights were left out, since this format can't hold them".into() }; }
    if s.animated() { note += if f == Fmt::Glb { ", animated" } else { ". Only GLB files hold the animation, so it was left out" }; }
    if !fx.is_empty() { note += &if roblox { format!(", {} effect{}", fx.len(), if fx.len() == 1 { "" } else { "s" }) } else { ". Effects were left out, since this format can't hold them".into() }; }
    Ok(note)
}

// ------------------------------------------------------------------ GLB

fn glb(sc: &Scene, it: &[Item], lamps: &[&Object], k: f32) -> Res<Vec<u8>> {
    use serde_json::json;
    let mut bin: Vec<u8> = vec![];
    let (mut views, mut acc, mut meshes, mut nodes, mut mats, mut imgs, mut texs) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    let mut texmap: HashMap<u64, usize> = HashMap::new();
    let mut view = |bin: &mut Vec<u8>, d: &[u8], target: Option<u32>| { while bin.len() % 4 != 0 { bin.push(0); } let mut v = json!({"buffer":0,"byteOffset":bin.len(),"byteLength":d.len()}); if let Some(t) = target { v["target"] = json!(t); } bin.extend(d); views.push(v); views.len() - 1 };
    const MOST: usize = 18_000;
    let mut extra: Vec<(usize, String, serde_json::Value)> = vec![];
    for i in it {
        let base = mats.len();
        for m in &i.o.mats {
            let c = m.color.map(|x| x.max(0.0));
            let lin = |x: f32| x.powf(2.2);
            let mut j = json!({"name":m.name,"pbrMetallicRoughness":{"baseColorFactor":[lin(c[0]),lin(c[1]),lin(c[2]),c[3]],"metallicFactor":m.metallic,"roughnessFactor":m.roughness}});
            if c[3] < 0.999 { j["alphaMode"] = json!("BLEND"); }
            if m.emission > 0.0 { let e = m.emission.min(1.0); j["emissiveFactor"] = json!([lin(c[0]) * e, lin(c[1]) * e, lin(c[2]) * e]); }
            if let Some(t) = &m.tex {
                let ti = match texmap.get(&t.id) { Some(x) => *x, None => {
                    // glTF only allows PNG and JPEG.
                    let (mime, bytes) = match image::guess_format(&t.bytes) { Ok(image::ImageFormat::Png) => ("image/png", t.bytes.clone()), Ok(image::ImageFormat::Jpeg) => ("image/jpeg", t.bytes.clone()), _ => { let im = image::load_from_memory(&t.bytes).map_err(es)?; let mut o = std::io::Cursor::new(vec![]); im.write_to(&mut o, image::ImageFormat::Png).map_err(es)?; ("image/png", o.into_inner()) } };
                    let v = view(&mut bin, &bytes, None);
                    imgs.push(json!({"bufferView":v,"mimeType":mime,"name":t.name}));
                    texs.push(json!({"source":imgs.len()-1,"sampler":0}));
                    texmap.insert(t.id, texs.len() - 1);
                    texs.len() - 1
                } };
                j["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index":ti});
            }
            mats.push(j);
        }
        let cn = corner_normals(&i.m, i.o.smooth_angle);
        let mut prims = vec![];
        for mi in 0..i.o.mats.len().max(1) {
            let mut map: HashMap<[u32; 8], u32> = HashMap::new();
            let (mut p, mut n, mut u, mut idx) = (vec![], vec![], vec![], vec![]);
            let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
            for (fi, f) in i.m.faces.iter().enumerate() {
                if (f.mat as usize).min(i.o.mats.len().max(1) - 1) != mi { continue; }
                for t in i.m.triangulate_face(f) { for c in t {
                    let (a, b, w) = (up(i.m.pos[f.v[c] as usize]), up(cn[fi][c]), f.uv[c]);
                    let key = [a.x, a.y, a.z, b.x, b.y, b.z, w.x, w.y].map(f32::to_bits);
                    let next = map.len() as u32;
                    idx.push(*map.entry(key).or_insert_with(|| { p.extend(a.to_array()); n.extend(b.to_array()); u.extend([w.x, 1.0 - w.y]); lo = lo.min(a); hi = hi.max(a); next }));
                } }
            }
            if idx.is_empty() { continue; }
            // Roblox takes no mesh of more than 20,000 triangles, so a big skin on a car goes in pieces that meet exactly.
            let whole = sc.car.is_none() || idx.len() <= MOST * 3;
            for (piece, idx) in if whole { vec![idx] } else { idx.chunks(MOST * 3).map(<[u32]>::to_vec).collect() }.into_iter().enumerate() {
            let (p, n, u, idx, lo, hi) = if whole { (std::mem::take(&mut p), std::mem::take(&mut n), std::mem::take(&mut u), idx, lo, hi) } else {
                let mut new: HashMap<u32, u32> = HashMap::new();
                let (mut a, mut b, mut c, mut lo, mut hi) = (vec![], vec![], vec![], Vec3::MAX, Vec3::MIN);
                let idx = idx.iter().map(|i| { let next = new.len() as u32; *new.entry(*i).or_insert_with(|| { let i = *i as usize; let q = Vec3::from_slice(&p[i * 3..]); (lo, hi) = (lo.min(q), hi.max(q)); a.extend(q.to_array()); b.extend_from_slice(&n[i * 3..i * 3 + 3]); c.extend_from_slice(&u[i * 2..i * 2 + 2]); next }) }).collect::<Vec<u32>>();
                (a, b, c, idx, lo, hi)
            };
            let by = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
            let cnt = p.len() / 3;
            let (vp, vn, vu) = (view(&mut bin, &by(&p), Some(34962)), view(&mut bin, &by(&n), Some(34962)), view(&mut bin, &by(&u), Some(34962)));
            let vi = view(&mut bin, &idx.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(), Some(34963));
            let b = acc.len();
            acc.push(json!({"bufferView":vp,"componentType":5126,"count":cnt,"type":"VEC3","min":lo.to_array(),"max":hi.to_array()}));
            acc.push(json!({"bufferView":vn,"componentType":5126,"count":cnt,"type":"VEC3"}));
            acc.push(json!({"bufferView":vu,"componentType":5126,"count":cnt,"type":"VEC2"}));
            acc.push(json!({"bufferView":vi,"componentType":5125,"count":idx.len(),"type":"SCALAR"}));
            let mut pr = json!({"attributes":{"POSITION":b,"NORMAL":b+1,"TEXCOORD_0":b+2},"indices":b+3});
            if !i.o.mats.is_empty() { pr["material"] = json!(base + mi); }
            if piece == 0 { prims.push(pr); } else { extra.push((nodes.len(), format!("{} piece {}", i.o.name, piece + 1), pr)); }
            }
        }
        meshes.push(json!({"name":i.o.name,"primitives":prims}));
        let q = i.o.quat();
        let s = i.o.scale * k;
        nodes.push(json!({"name":i.o.name,"mesh":meshes.len()-1,"translation":up(i.o.pos*k).to_array(),"rotation":[q.x,q.z,-q.y,q.w],"scale":[s.x,s.z,s.y]}));
    }
    // Lights shine down their own axis there, but down is not the same axis.
    let aim = |q: Quat| Quat::from_xyzw(q.x, q.z, -q.y, q.w) * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    let mut bulbs = vec![];
    for o in lamps {
        let l = o.lamp.unwrap();
        let mut b = json!({"name":o.name,"color":l.color.map(|c| c.powf(2.2)),"intensity":l.power*l.range*l.range*k*k/16.0,"range":l.range*k,"type":if l.kind == crate::light::Bulb::Spot { "spot" } else { "point" }});
        if l.kind == crate::light::Bulb::Spot { b["spot"] = json!({"innerConeAngle":l.angle.to_radians()*0.35,"outerConeAngle":l.angle.to_radians()*0.5}); }
        nodes.push(json!({"name":o.name,"translation":up(o.pos*k).to_array(),"rotation":aim(o.quat()).to_array(),"extensions":{"KHR_lights_punctual":{"light":bulbs.len()}}}));
        bulbs.push(b);
    }
    let roots = nodes.len();
    for (of, name, pr) in extra {
        meshes.push(json!({"name":name,"primitives":[pr]}));
        nodes.push(json!({"name":name,"mesh":meshes.len()-1}));
        let at = nodes.len() - 1;
        match nodes[of].get_mut("children").and_then(|c| c.as_array_mut()) { Some(c) => c.push(json!(at)), None => nodes[of]["children"] = json!([at]) }
    }
    // Attached parts and easings have no equal in the format, so every moving object is recorded 30 times a second.
    let mut anim = None;
    if sc.animated() {
        use crate::anim::*;
        let moving = |o: &Object| { let mut i = Some(o.id); for _ in 0..64 { let Some(x) = i.and_then(|i| sc.get(i)) else { break }; if !x.keys.is_empty() { return true; } i = x.attach; } false };
        let all: Vec<(usize, u64, bool)> = it.iter().map(|i| i.o).chain(lamps.iter().copied()).enumerate().filter(|x| moving(x.1)).map(|(n, o)| (n, o.id, o.lamp.is_some())).collect();
        let last = sc.clip.length;
        let mut fr: Vec<u32> = (0..=last).step_by(2).collect();
        if fr.last() != Some(&last) { fr.push(last); }
        let poses: Vec<_> = fr.iter().map(|f| posed(sc, *f as f32, &Default::default())).collect();
        if !all.is_empty() {
            let mut put = |v: Vec<f32>, t: &str| { let n = v.len() / match t { "SCALAR" => 1, "VEC3" => 3, _ => 4 }; let b = view(&mut bin, &v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(), None); let mut a = json!({"bufferView":b,"componentType":5126,"count":n,"type":t}); if t == "SCALAR" { a["min"] = json!([v[0]]); a["max"] = json!([v[n - 1]]); } acc.push(a); acc.len() - 1 };
            let time = put(fr.iter().map(|f| *f as f32 / FPS).collect(), "SCALAR");
            let (mut ch, mut sa) = (vec![], vec![]);
            for (node, id, lamp) in all {
                let (mut p, mut r, mut s) = (vec![], vec![], vec![]);
                let mut was: Option<Quat> = None;
                for x in &poses {
                    let x = x[&id];
                    let q = if lamp { aim(x.rot) } else { Quat::from_xyzw(x.rot.x, x.rot.z, -x.rot.y, x.rot.w) };
                    let q = if was.is_some_and(|w| w.dot(q) < 0.0) { -q } else { q };
                    was = Some(q);
                    p.extend(up(x.pos * k).to_array()); r.extend(q.to_array()); s.extend([x.scale.x * k, x.scale.z * k, x.scale.y * k]);
                }
                for (path, v, t) in [("translation", p, "VEC3"), ("rotation", r, "VEC4"), ("scale", s, "VEC3")] {
                    if lamp && path == "scale" { continue; }
                    let o = put(v, t);
                    ch.push(json!({"sampler":sa.len(),"target":{"node":node,"path":path}}));
                    sa.push(json!({"input":time,"output":o,"interpolation":"LINEAR"}));
                }
            }
            anim = Some(json!([{"name":"Animation","channels":ch,"samplers":sa}]));
        }
    }
    while bin.len() % 4 != 0 { bin.push(0); }
    let mut j = json!({"asset":{"version":"2.0","generator":"Real"},"scene":0,"scenes":[{"nodes":(0..roots).collect::<Vec<_>>()}],"nodes":nodes,"meshes":meshes,"accessors":acc,"bufferViews":views,"buffers":[{"byteLength":bin.len()}]});
    if let Some(a) = anim { j["animations"] = a; }
    if !bulbs.is_empty() { j["extensionsUsed"] = json!(["KHR_lights_punctual"]); j["extensions"] = json!({"KHR_lights_punctual":{"lights":bulbs}}); }
    if !mats.is_empty() { j["materials"] = json!(mats); }
    if !texs.is_empty() { j["textures"] = json!(texs); j["images"] = json!(imgs); j["samplers"] = json!([{"magFilter":9729,"minFilter":9987,"wrapS":10497,"wrapT":10497}]); }
    let mut js = serde_json::to_vec(&j).map_err(es)?;
    while js.len() % 4 != 0 { js.push(b' '); }
    let mut o = b"glTF".to_vec();
    o.extend(2u32.to_le_bytes());
    o.extend((28 + js.len() as u32 + bin.len() as u32).to_le_bytes());
    o.extend((js.len() as u32).to_le_bytes()); o.extend(b"JSON"); o.extend(js);
    o.extend((bin.len() as u32).to_le_bytes()); o.extend(b"BIN\0"); o.extend(bin);
    Ok(o)
}

fn imp_gltf(doc: gltf::Document, bufs: Vec<gltf::buffer::Data>, imgs: Vec<gltf::image::Data>) -> Res<Vec<Object>> {
    let mut tex: HashMap<usize, Arc<Tex>> = HashMap::new();
    for i in doc.images() {
        let name = i.name().unwrap_or("texture").to_string();
        let raw = match i.source() { gltf::image::Source::View { view, .. } => bufs.get(view.buffer().index()).and_then(|b| b.get(view.offset()..view.offset() + view.length())).map(|b| b.to_vec()), _ => None };
        let bytes = match raw { Some(b) => b, None => {
            let d = &imgs[i.index()];
            use gltf::image::Format::*;
            let c = match d.format { R8 => image::ColorType::L8, R8G8 => image::ColorType::La8, R8G8B8 => image::ColorType::Rgb8, R8G8B8A8 => image::ColorType::Rgba8, _ => continue };
            let mut o = std::io::Cursor::new(vec![]);
            image::write_buffer_with_format(&mut o, &d.pixels, d.width, d.height, c, image::ImageFormat::Png).map_err(es)?;
            o.into_inner()
        } };
        tex.insert(i.index(), Arc::new(Tex { name, bytes, id: new_id() }));
    }
    let gam = |x: f32| x.max(0.0).powf(1.0 / 2.2);
    let mats: Vec<Material> = doc.materials().enumerate().map(|(i, m)| {
        let p = m.pbr_metallic_roughness();
        let (mut c, mut t) = (p.base_color_factor(), p.base_color_texture());
        let (mut met, mut rough) = (p.metallic_factor(), p.roughness_factor());
        if let Some(s) = m.pbr_specular_glossiness() { c = s.diffuse_factor(); t = s.diffuse_texture(); met = 0.0; rough = 1.0 - s.glossiness_factor(); }
        // A metal map is not read, so full metal with a map would render black.
        if p.metallic_roughness_texture().is_some() { met = 0.0; rough = 0.6; }
        let e = m.emissive_factor().into_iter().fold(0.0, f32::max);
        Material { name: m.name().map(Into::into).unwrap_or(format!("Material {i}")), color: [gam(c[0]), gam(c[1]), gam(c[2]), if m.alpha_mode() == gltf::material::AlphaMode::Blend { c[3] } else { 1.0 }], metallic: met, roughness: rough, emission: if m.emissive_texture().is_some() { 0.0 } else { e }, tex: t.and_then(|t| tex.get(&t.texture().source().index()).cloned()) }
    }).collect();
    let mut out = vec![];
    let Some(sc) = doc.default_scene().or(doc.scenes().next()) else { return Err("The file has no scene".into()) };
    let mut stack: Vec<(gltf::Node, Mat4)> = sc.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((n, pm)) = stack.pop() {
        let w = pm * Mat4::from_cols_array_2d(&n.transform().matrix());
        stack.extend(n.children().map(|c| (c, w)));
        let Some(me) = n.mesh() else { continue };
        let mut m = Mesh::default();
        let mut used: Vec<Material> = vec![];
        for p in me.primitives() {
            use gltf::mesh::Mode::*;
            let r = p.reader(|b| bufs.get(b.index()).map(|d| &d[..]));
            let Some(pos) = r.read_positions() else { continue };
            let base = m.pos.len() as u32;
            // Vertices come in already converted to Z-up.
            m.pos.extend(pos.map(|p| Vec3::new(p[0], -p[2], p[1])));
            let cnt = m.pos.len() as u32 - base;
            let uv: Vec<Vec2> = r.read_tex_coords(0).map(|u| u.into_f32().map(|u| Vec2::new(u[0], 1.0 - u[1])).collect()).unwrap_or_default();
            let idx: Vec<u32> = r.read_indices().map(|i| i.into_u32().collect()).unwrap_or_else(|| (0..cnt).collect());
            let mi = used.len() as u16;
            used.push(p.material().index().and_then(|i| mats.get(i).cloned()).unwrap_or_default());
            let tris: Vec<[u32; 3]> = match p.mode() {
                Triangles => idx.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
                TriangleStrip => idx.windows(3).enumerate().map(|(i, c)| if i % 2 == 0 { [c[0], c[1], c[2]] } else { [c[1], c[0], c[2]] }).collect(),
                TriangleFan => idx.windows(2).skip(1).map(|c| [idx[0], c[0], c[1]]).collect(),
                _ => continue,
            };
            // Shared indices with differing normals mean hard edges; angle-based smoothing recovers them.
            for t in tris {
                if t.iter().any(|i| *i >= cnt) { continue; }
                let mut f = Face::new(&t.map(|i| i + base));
                if !uv.is_empty() { f.uv = t.iter().map(|i| uv.get(*i as usize).copied().unwrap_or_default()).collect(); }
                f.mat = mi;
                f.smooth = true;
                m.faces.push(f);
            }
        }
        if m.faces.is_empty() { continue; }
        tidy(&mut m);
        let mut o = Object::new(n.name().or(me.name()).unwrap_or("Mesh"), m);
        o.mats = used;
        o.smooth_angle = 45.0;
        o.set_mat(to_z() * w * to_z().inverse());
        out.push(o);
    }
    out.reverse();
    Ok(out)
}
/// Join split vertices (UVs live on corners, so nothing is lost).
fn tidy(m: &mut Mesh) {
    let (a, b) = m.bounds();
    m.weld((b - a).max_element() * 1e-6, None);
    m.compact(&|_| false);
}

// ------------------------------------------------------------------ OBJ / STL

fn obj(it: &[Item], k: f32, path: &Path) -> Res<()> {
    use std::fmt::Write;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("model");
    let (mut o, mut ml) = (format!("# Real\nmtllib {stem}.mtl\n"), String::new());
    let (mut bv, mut bt) = (1u32, 1u32);
    for (n, i) in it.iter().enumerate() {
        let _ = writeln!(o, "o {}", i.o.name.replace(' ', "_"));
        let w = i.o.mat();
        let mut m = i.m.clone();
        m.transform(w);
        for p in &m.pos { let p = up(*p * k); let _ = writeln!(o, "v {} {} {}", p.x, p.y, p.z); }
        for f in &m.faces { for u in &f.uv { let _ = writeln!(o, "vt {} {}", u.x, u.y); } }
        let mut cur = (u16::MAX, false);
        for f in &m.faces {
            if cur != (f.mat, f.smooth) || cur.0 == u16::MAX { let _ = writeln!(o, "usemtl m{n}_{}\ns {}", f.mat, if f.smooth { "1" } else { "off" }); cur = (f.mat, f.smooth); }
            o += "f";
            for v in &f.v { let _ = write!(o, " {}/{}", v + bv, bt); bt += 1; }
            o += "\n";
        }
        bv += m.pos.len() as u32;
        for (j, mt) in i.o.mats.iter().enumerate() {
            let c = mt.color;
            let _ = writeln!(ml, "newmtl m{n}_{j}\nKd {} {} {}\nd {}\nNs {}", c[0], c[1], c[2], c[3], (1.0 - mt.roughness) * 900.0);
            if let Some(t) = &mt.tex {
                let e = match image::guess_format(&t.bytes) { Ok(image::ImageFormat::Jpeg) => "jpg", _ => "png" };
                let f = format!("{stem}_m{n}_{j}.{e}");
                std::fs::write(path.with_file_name(&f), &t.bytes).map_err(es)?;
                let _ = writeln!(ml, "map_Kd {f}");
            }
        }
    }
    std::fs::write(path, o).map_err(es)?;
    std::fs::write(path.with_extension("mtl"), ml).map_err(es)
}
fn imp_obj(path: &Path) -> Res<Vec<Object>> {
    let b = std::fs::read(path).map_err(es)?;
    let s = String::from_utf8_lossy(&b);
    let mut mats: HashMap<String, Material> = HashMap::new();
    let (mut v, mut vt) = (vec![], vec![]);
    struct G { name: String, faces: Vec<(Vec<(usize, Option<usize>)>, String, bool)> }
    let mut gs = vec![G { name: path.file_stem().and_then(|s| s.to_str()).unwrap_or("Mesh").into(), faces: vec![] }];
    let (mut mt, mut smooth) = (String::new(), false);
    for l in s.lines() {
        let mut w = l.split_whitespace();
        let Some(c) = w.next() else { continue };
        let rest = l.trim()[c.len()..].trim().to_string();
        let nums = || rest.split_whitespace().map(|x| x.parse().unwrap_or(0.0)).collect::<Vec<f32>>();
        match c {
            "v" => { let n = nums(); if n.len() < 3 { return Err("Broken vertex line".into()); } v.push(Vec3::new(n[0], -n[2], n[1])); }
            "vt" => { let n = nums(); vt.push(Vec2::new(*n.first().unwrap_or(&0.), *n.get(1).unwrap_or(&0.))); }
            "o" | "g" => { if gs.last().unwrap().faces.is_empty() { gs.last_mut().unwrap().name = rest; } else if c == "o" { gs.push(G { name: rest, faces: vec![] }); } }
            "s" => smooth = rest != "off" && rest != "0",
            "usemtl" => mt = rest,
            "mtllib" => if let Ok(t) = std::fs::read_to_string(path.with_file_name(&rest)) {
                let mut cur = String::new();
                for l in t.lines() {
                    let l = l.trim();
                    let Some((k, r)) = l.split_once(char::is_whitespace) else { continue };
                    let r = r.trim();
                    if k == "newmtl" { cur = r.into(); mats.insert(cur.clone(), Material { name: r.into(), ..Default::default() }); }
                    let Some(m) = mats.get_mut(&cur) else { continue };
                    match k {
                        "Kd" => { let n: Vec<f32> = r.split_whitespace().filter_map(|x| x.parse().ok()).collect(); if n.len() >= 3 { m.color[..3].copy_from_slice(&n[..3]); } }
                        "d" => m.color[3] = r.parse().unwrap_or(1.0),
                        "map_Kd" => if let Ok(b) = std::fs::read(path.with_file_name(r)) { m.tex = Some(Arc::new(Tex { name: r.into(), bytes: b, id: new_id() })); m.color = [1., 1., 1., m.color[3]]; },
                        _ => {}
                    }
                }
            },
            "f" => {
                let ix = |x: &str, n: usize| x.parse::<i64>().ok().and_then(|i| if i > 0 { Some(i as usize - 1) } else { (n as i64 + i).try_into().ok() });
                let f: Vec<_> = w.filter_map(|t| { let mut p = t.split('/'); let a = ix(p.next()?, v.len()).filter(|a| *a < v.len())?; Some((a, p.next().and_then(|x| ix(x, vt.len())))) }).collect();
                if f.len() > 2 { gs.last_mut().unwrap().faces.push((f, mt.clone(), smooth)); }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for g in gs.into_iter().filter(|g| !g.faces.is_empty()) {
        let mut m = Mesh::default();
        let mut map = HashMap::new();
        let mut names: Vec<String> = vec![];
        for (f, mt, sm) in g.faces {
            let ids: Vec<u32> = f.iter().map(|(a, _)| *map.entry(*a).or_insert_with(|| m.add(v[*a]))).collect();
            let mut n = Face::new(&ids);
            n.uv = f.iter().map(|(_, t)| t.and_then(|t| vt.get(t).copied()).unwrap_or_default()).collect();
            n.smooth = sm;
            n.mat = names.iter().position(|x| *x == mt).unwrap_or_else(|| { names.push(mt); names.len() - 1 }) as u16;
            m.faces.push(n);
        }
        let id: Vec<u32> = (0..m.pos.len() as u32).collect();
        m.remap(&id);
        let mut o = Object::new(&g.name, m);
        o.mats = names.iter().map(|n| mats.get(n).cloned().unwrap_or_default()).collect();
        out.push(o);
    }
    Ok(out)
}

fn stl(it: &[Item], k: f32) -> Vec<u8> {
    let mut o = vec![0u8; 80];
    let mut t = vec![];
    let mut n = 0u32;
    for i in it {
        let mut m = i.m.clone();
        m.transform(i.o.mat());
        // STL is Z-up already.
        for f in &m.faces { for c in m.triangulate_face(f) {
            let p = c.map(|c| m.pos[f.v[c] as usize] * k);
            let nn = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            for v in [nn, p[0], p[1], p[2]] { v.to_array().iter().for_each(|x| t.extend(x.to_le_bytes())); }
            t.extend([0, 0]);
            n += 1;
        } }
    }
    o.extend(n.to_le_bytes());
    o.extend(t);
    o
}
fn imp_stl(b: &[u8], name: &str) -> Res<Vec<Object>> {
    let mut m = Mesh::default();
    let n = b.get(80..84).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize).unwrap_or(0);
    if n > 0 && b.len() >= 84 + n * 50 {
        for t in b[84..].chunks_exact(50).take(n) {
            let f = |i: usize| f32::from_le_bytes(t[i * 4..i * 4 + 4].try_into().unwrap());
            let v: Vec<u32> = (1..4).map(|k| m.add(Vec3::new(f(k * 3), f(k * 3 + 1), f(k * 3 + 2)))).collect();
            m.face(&v);
        }
    } else {
        let s = String::from_utf8_lossy(b);
        let v: Vec<Vec3> = s.lines().filter_map(|l| { let r = l.trim().strip_prefix("vertex")?; let n: Vec<f32> = r.split_whitespace().filter_map(|x| x.parse().ok()).collect(); (n.len() == 3).then(|| Vec3::new(n[0], n[1], n[2])) }).collect();
        if v.len() < 3 { return Err("Not a readable STL file".into()); }
        for t in v.chunks_exact(3) { let f: Vec<u32> = t.iter().map(|p| m.add(*p)).collect(); m.face(&f); }
    }
    if m.pos.iter().any(|p| !p.is_finite()) { return Err("The STL has invalid coordinates".into()); }
    tidy(&mut m);
    Ok(vec![Object::new(name, m)])
}

// ------------------------------------------------------------------ FBX

fn imp_fbx(path: &Path) -> Res<Vec<Object>> {
    let opts = ufbx::LoadOpts { target_axes: ufbx::CoordinateAxes::right_handed_z_up(), target_unit_meters: 1.0, space_conversion: ufbx::SpaceConversion::AdjustTransforms, ..Default::default() };
    let sc = ufbx::load_file(path.to_str().ok_or("Bad path")?, opts).map_err(|e| format!("Could not read FBX: {}", e.description))?;
    let mut out = vec![];
    for n in sc.nodes.iter() {
        let Some(me) = &n.mesh else { continue };
        let mut m = Mesh::default();
        m.pos = me.vertices.iter().map(|v| Vec3::new(v.x as f32, v.y as f32, v.z as f32)).collect();
        for (i, f) in me.faces.iter().enumerate() {
            let r = f.index_begin as usize..(f.index_begin + f.num_indices) as usize;
            let v: Vec<u32> = r.clone().map(|k| me.vertex_indices[k]).collect();
            if v.len() == 2 { m.loose.push(ek(v[0], v[1])); }
            if v.len() < 3 { continue; }
            let mut g = Face::new(&v);
            if me.vertex_uv.exists { g.uv = r.map(|k| { let u = me.vertex_uv[k]; Vec2::new(u.x as f32, u.y as f32) }).collect(); }
            g.mat = me.face_material.get(i).copied().unwrap_or(0).min(65535) as u16;
            g.smooth = me.face_smoothing.get(i).copied().unwrap_or(true);
            m.faces.push(g);
        }
        let id: Vec<u32> = (0..m.pos.len() as u32).collect();
        m.remap(&id);
        if m.faces.is_empty() && m.loose.is_empty() { continue; }
        let g = &n.geometry_to_world;
        let w = Mat4::from_cols_array(&[g.m00, g.m10, g.m20, 0., g.m01, g.m11, g.m21, 0., g.m02, g.m12, g.m22, 0., g.m03, g.m13, g.m23, 1.].map(|x| x as f32));
        let mut o = Object::new(&n.element.name, m);
        let mats: Vec<Material> = n.materials.iter().map(|m| {
            let c = if m.pbr.base_color.has_value { &m.pbr.base_color } else { &m.fbx.diffuse_color };
            let v = c.value_vec4;
            let t = m.pbr.base_color.texture.as_ref().or(m.fbx.diffuse_color.texture.as_ref()).and_then(|t| {
                let mut b = t.content.to_vec();
                if b.is_empty() {
                    // Look beside the FBX for the image.
                    let f = t.filename.to_string();
                    let name = f.rsplit(['/', '\\']).next().unwrap_or("").to_string();
                    let dir = path.parent()?;
                    b = [dir.join(&name), dir.join("textures").join(&name), dir.join("../textures").join(&name)].iter().find_map(|p| std::fs::read(p).ok())?;
                }
                image::guess_format(&b).ok()?;
                Some(Arc::new(Tex { name: t.element.name.to_string(), bytes: b, id: new_id() }))
            });
            let col = if t.is_some() { [1.0; 4] } else { [v.x as f32, v.y as f32, v.z as f32, 1.0] };
            Material { name: m.element.name.to_string(), color: col, metallic: if m.pbr.metalness.has_value { m.pbr.metalness.value_vec4.x as f32 } else { 0.0 }, roughness: if m.pbr.roughness.has_value { m.pbr.roughness.value_vec4.x as f32 } else { 0.5 }, emission: 0.0, tex: t }
        }).collect();
        if !mats.is_empty() { o.mats = mats; }
        o.smooth_angle = 45.0;
        o.set_mat(w);
        out.push(o);
    }
    Ok(out)
}

/// Minimal binary FBX 7.4 writer.
struct Fb(Vec<u8>);
enum P<'a> { I(i32), L(i64), D(f64), S(&'a str), Da(Vec<f64>), Ia(Vec<i32>) }
impl Fb {
    fn node(&mut self, name: &str, props: &[P], kids: impl FnOnce(&mut Fb), has_kids: bool) {
        let at = self.0.len();
        self.0.extend([0; 12]);
        self.0.push(name.len() as u8);
        self.0.extend(name.as_bytes());
        let ps = self.0.len();
        for p in props {
            match p {
                P::I(v) => { self.0.push(b'I'); self.0.extend(v.to_le_bytes()); }
                P::L(v) => { self.0.push(b'L'); self.0.extend(v.to_le_bytes()); }
                P::D(v) => { self.0.push(b'D'); self.0.extend(v.to_le_bytes()); }
                P::S(s) => { self.0.push(b'S'); self.0.extend((s.len() as u32).to_le_bytes()); self.0.extend(s.as_bytes()); }
                P::Da(v) => { self.0.push(b'd'); for x in [v.len() as u32, 0, v.len() as u32 * 8] { self.0.extend(x.to_le_bytes()); } v.iter().for_each(|x| self.0.extend(x.to_le_bytes())); }
                P::Ia(v) => { self.0.push(b'i'); for x in [v.len() as u32, 0, v.len() as u32 * 4] { self.0.extend(x.to_le_bytes()); } v.iter().for_each(|x| self.0.extend(x.to_le_bytes())); }
            }
        }
        let pl = (self.0.len() - ps) as u32;
        kids(self);
        if has_kids { self.0.extend([0; 13]); }
        let end = self.0.len() as u32;
        self.0[at..at + 4].copy_from_slice(&end.to_le_bytes());
        self.0[at + 4..at + 8].copy_from_slice(&(props.len() as u32).to_le_bytes());
        self.0[at + 8..at + 12].copy_from_slice(&pl.to_le_bytes());
    }
    fn leaf(&mut self, n: &str, p: &[P]) { self.node(n, p, |_| {}, false) }
    fn p70(&mut self, f: impl FnOnce(&mut Fb)) { self.node("Properties70", &[], f, true) }
    fn v3(&mut self, n: &str, t: &str, v: Vec3) { self.leaf("P", &[P::S(n), P::S(t), P::S(""), P::S("A"), P::D(v.x as f64), P::D(v.y as f64), P::D(v.z as f64)]) }
    fn int(&mut self, n: &str, v: i32) { self.leaf("P", &[P::S(n), P::S("int"), P::S("Integer"), P::S(""), P::I(v)]) }
}
fn fbx(it: &[Item], k: f32) -> Vec<u8> {
    let mut b = Fb(b"Kaydara FBX Binary  \0\x1a\0".to_vec());
    b.0.extend(7400u32.to_le_bytes());
    b.node("FBXHeaderExtension", &[], |b| { b.leaf("FBXHeaderVersion", &[P::I(1003)]); b.leaf("FBXVersion", &[P::I(7400)]); b.leaf("Creator", &[P::S("Real")]); }, true);
    b.node("GlobalSettings", &[], |b| { b.leaf("Version", &[P::I(1000)]); b.p70(|b| {
        for (n, v) in [("UpAxis", 1), ("UpAxisSign", 1), ("FrontAxis", 2), ("FrontAxisSign", 1), ("CoordAxis", 0), ("CoordAxisSign", 1)] { b.int(n, v); }
        b.leaf("P", &[P::S("UnitScaleFactor"), P::S("double"), P::S("Number"), P::S(""), P::D(100.0)]);
    }) }, true);
    let nm: usize = it.iter().map(|i| i.o.mats.len()).sum();
    b.node("Definitions", &[], |b| { b.leaf("Version", &[P::I(100)]); b.leaf("Count", &[P::I((it.len() * 2 + nm + 1) as i32)]); for (n, c) in [("GlobalSettings", 1), ("Geometry", it.len()), ("Model", it.len()), ("Material", nm)] { b.node("ObjectType", &[P::S(n)], |b| b.leaf("Count", &[P::I(c as i32)]), true); } }, true);
    let mut links: Vec<(i64, i64)> = vec![];
    let mut id = 1000i64;
    b.node("Objects", &[], |b| for i in it {
        let (g, m) = (id, id + 1);
        id += 2;
        links.push((m, 0));
        links.push((g, m));
        let cn = corner_normals(&i.m, i.o.smooth_angle);
        b.node("Geometry", &[P::L(g), P::S(&format!("{}\0\x01Geometry", i.o.name)), P::S("Mesh")], |b| {
            b.leaf("GeometryVersion", &[P::I(124)]);
            b.leaf("Vertices", &[P::Da(i.m.pos.iter().flat_map(|p| up(*p).to_array().map(|x| x as f64)).collect())]);
            b.leaf("PolygonVertexIndex", &[P::Ia(i.m.faces.iter().flat_map(|f| f.v.iter().enumerate().map(|(k, v)| if k + 1 == f.v.len() { !(*v as i32) } else { *v as i32 }).collect::<Vec<_>>()).collect())]);
            b.node("LayerElementNormal", &[P::I(0)], |b| { b.leaf("Version", &[P::I(101)]); b.leaf("Name", &[P::S("")]); b.leaf("MappingInformationType", &[P::S("ByPolygonVertex")]); b.leaf("ReferenceInformationType", &[P::S("Direct")]); b.leaf("Normals", &[P::Da(cn.iter().flatten().flat_map(|n| up(*n).to_array().map(|x| x as f64)).collect())]); }, true);
            b.node("LayerElementUV", &[P::I(0)], |b| { b.leaf("Version", &[P::I(101)]); b.leaf("Name", &[P::S("UVMap")]); b.leaf("MappingInformationType", &[P::S("ByPolygonVertex")]); b.leaf("ReferenceInformationType", &[P::S("Direct")]); b.leaf("UV", &[P::Da(i.m.faces.iter().flat_map(|f| f.uv.iter().flat_map(|u| [u.x as f64, u.y as f64]).collect::<Vec<_>>()).collect())]); }, true);
            b.node("LayerElementSmoothing", &[P::I(0)], |b| { b.leaf("Version", &[P::I(102)]); b.leaf("Name", &[P::S("")]); b.leaf("MappingInformationType", &[P::S("ByPolygon")]); b.leaf("ReferenceInformationType", &[P::S("Direct")]); b.leaf("Smoothing", &[P::Ia(i.m.faces.iter().map(|f| f.smooth as i32).collect())]); }, true);
            b.node("LayerElementMaterial", &[P::I(0)], |b| { b.leaf("Version", &[P::I(101)]); b.leaf("Name", &[P::S("")]); b.leaf("MappingInformationType", &[P::S("ByPolygon")]); b.leaf("ReferenceInformationType", &[P::S("IndexToDirect")]); b.leaf("Materials", &[P::Ia(i.m.faces.iter().map(|f| f.mat as i32).collect())]); }, true);
            b.node("Layer", &[P::I(0)], |b| { b.leaf("Version", &[P::I(100)]); for t in ["LayerElementNormal", "LayerElementUV", "LayerElementSmoothing", "LayerElementMaterial"] { b.node("LayerElement", &[], |b| { b.leaf("Type", &[P::S(t)]); b.leaf("TypedIndex", &[P::I(0)]); }, true); } }, true);
        }, true);
        let q = i.o.quat();
        let (z, y, x) = Quat::from_xyzw(q.x, q.z, -q.y, q.w).to_euler(glam::EulerRot::ZYX);
        b.node("Model", &[P::L(m), P::S(&format!("{}\0\x01Model", i.o.name)), P::S("Mesh")], |b| {
            b.leaf("Version", &[P::I(232)]);
            b.p70(|b| { b.v3("Lcl Translation", "Lcl Translation", up(i.o.pos * k)); b.v3("Lcl Rotation", "Lcl Rotation", Vec3::new(x, y, z) * (180.0 / std::f32::consts::PI)); let s = i.o.scale * k; b.v3("Lcl Scaling", "Lcl Scaling", Vec3::new(s.x, s.z, s.y)); });
        }, true);
        for mt in &i.o.mats {
            let mid = id;
            id += 1;
            links.push((mid, m));
            b.node("Material", &[P::L(mid), P::S(&format!("{}\0\x01Material", mt.name)), P::S("")], |b| {
                b.leaf("Version", &[P::I(102)]);
                b.leaf("ShadingModel", &[P::S("phong")]);
                b.p70(|b| { b.v3("DiffuseColor", "Color", Vec3::new(mt.color[0], mt.color[1], mt.color[2])); b.leaf("P", &[P::S("Opacity"), P::S("double"), P::S("Number"), P::S(""), P::D(mt.color[3] as f64)]); });
            }, true);
        }
    }, true);
    b.node("Connections", &[], |b| for (c, p) in &links { b.leaf("C", &[P::S("OO"), P::L(*c), P::L(*p)]); }, true);
    b.0.extend([0; 13]);
    b.0.extend([0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e, 0, 0, 0, 0]);
    while b.0.len() % 16 != 0 { b.0.push(0); }
    b.0.extend(7400u32.to_le_bytes());
    b.0.extend([0; 120]);
    b.0.extend([0xf8, 0x5a, 0x8c, 0x6a, 0xde, 0xf5, 0xd9, 0x7e, 0xec, 0xe9, 0x0c, 0xe3, 0x75, 0x8f, 0x29, 0x0b]);
    b.0
}

// ------------------------------------------------------------------ Roblox

struct RbxCount { parts: usize, reduced: usize }
/// A Roblox emitter for one layer. Swirl and colour variety have no equivalent there.
fn emitter(l: &crate::vfx::Layer, k: f32) -> rbx_dom_weak::InstanceBuilder {
    use crate::vfx::{Look, Source};
    use rbx_dom_weak::types::*;
    let seq = |v: [f32; 3], f: &dyn Fn(f32) -> f32| NumberSequence { keypoints: [0.0, 0.5, 1.0].iter().zip(v).map(|(t, v)| NumberSequenceKeypoint::new(*t, f(v), 0.0)).collect() };
    let tex = match l.look { Look::Smoke => "smoke_main", Look::Flame => "fire_main", Look::Ring => "explosion01_shockwave_main", Look::Soft => "forcefield_glow_main", _ => "sparkles_main" };
    let mut a = Attributes::new();
    if l.burst > 0 { a.insert("EmitCount".into(), Variant::Float64(l.burst as f64)); a.insert("EmitDelay".into(), Variant::Float64(l.delay as f64)); }
    rbx_dom_weak::InstanceBuilder::new("ParticleEmitter").with_name(l.name.as_str())
        .with_property("Texture", ContentId::from(format!("rbxasset://textures/particles/{tex}.dds")))
        .with_property("Color", ColorSequence { keypoints: [0.0, 0.5, 1.0].iter().zip(l.colors).map(|(t, c)| ColorSequenceKeypoint::new(*t, Color3::new(c[0], c[1], c[2]))).collect() })
        .with_property("Size", seq(l.size, &|v| v * k)).with_property("Transparency", seq(l.opacity, &|v| 1.0 - v))
        .with_property("Lifetime", NumberRange::new(l.life[0], l.life[1])).with_property("Speed", NumberRange::new(l.speed[0] * k, l.speed[1] * k))
        .with_property("Rate", l.rate).with_property("Enabled", l.on && l.rate > 0.0)
        .with_property("SpreadAngle", Vector2::new(l.spread, l.spread)).with_property("Acceleration", Vector3::new(0.0, l.gravity * k, 0.0))
        // Roblox counts drag in halvings a second.
        .with_property("Drag", l.drag / std::f32::consts::LN_2)
        .with_property("RotSpeed", NumberRange::new(l.spin, l.spin)).with_property("Rotation", if l.spin != 0.0 || l.look == Look::Smoke { NumberRange::new(0.0, 360.0) } else { NumberRange::new(0.0, 0.0) })
        .with_property("LightEmission", l.glow).with_property("LightInfluence", 0.0f32)
        .with_property("EmissionDirection", Enum::from_u32(1))
        .with_property("Orientation", Enum::from_u32(if l.stretch > 0.0 { 2 } else { 0 }))
        .with_property("Shape", Enum::from_u32(match l.source { Source::Ball => 1, Source::Disc | Source::Ring => 2, _ => 0 }))
        .with_property("ShapeStyle", Enum::from_u32((l.source == Source::Ring) as u32))
        .with_property("Attributes", a)
}
fn rbx(it: &[Item], fx: &[&Object], lamps: &[&Object], op: &ExportOpts) -> (rbx_dom_weak::WeakDom, RbxCount) {
    use rbx_dom_weak::{types::*, InstanceBuilder as B, WeakDom};
    let mut cnt = RbxCount { parts: 0, reduced: 0 };
    let k = op.scale;
    let v3 = |v: Vec3| Vector3::new(v.x, v.y, v.z);
    let part = |class: &str, name: &str, pos: Vec3, r: glam::Mat3, size: Vec3, m: &Material| {
        let r = r.transpose(); // rows
        let c = m.color.map(|x| (x.clamp(0., 1.) * 255.0).round() as u8);
        let mat = if m.emission > 0.0 { 288 } else if m.color[3] < 0.7 { 1568 } else if m.metallic > 0.5 { 1088 } else if m.roughness < 0.3 { 272 } else { 272 };
        B::new(class).with_name(name).with_property("Anchored", true).with_property("Size", v3(size.max(Vec3::splat(0.001))))
            .with_property("CFrame", CFrame::new(v3(pos), Matrix3::new(v3(r.x_axis), v3(r.y_axis), v3(r.z_axis))))
            .with_property("Color", Color3uint8::new(c[0], c[1], c[2])).with_property("Transparency", 1.0 - m.color[3])
            .with_property("Material", Enum::from_u32(mat)).with_property("TopSurface", Enum::from_u32(0)).with_property("BottomSurface", Enum::from_u32(0))
    };
    let mut model = B::new("Model").with_name("Real Model");
    let conv = |q: Quat| glam::Mat3::from_quat(Quat::from_xyzw(q.x, q.z, -q.y, q.w));
    for o in fx {
        // An emitter fills the part it sits in, so each layer gets its own unseen one.
        let mut g = B::new("Model").with_name(o.name.as_str());
        let s = o.even() * k;
        for l in &o.fx.as_ref().unwrap().layers {
            let a = if l.source == crate::vfx::Source::Point { Vec3::ZERO } else { l.area * s };
            let hide = Material { color: [1.0, 1.0, 1.0, 0.0], ..Default::default() };
            g.add_child(part("Part", &l.name, up(o.pos * k), conv(o.quat()), Vec3::new(a.x, a.z, a.y).max(Vec3::splat(0.05)), &hide).with_property("CanCollide", false).with_property("CanQuery", false).with_property("CanTouch", false).with_property("CastShadow", false).with_child(emitter(l, s)));
        }
        model.add_child(g);
    }
    for o in lamps {
        let l = o.lamp.unwrap();
        let spot = l.kind == crate::light::Bulb::Spot;
        let c = l.color;
        // Studio stops lights at 60 studs.
        let mut b = B::new(if spot { "SpotLight" } else { "PointLight" }).with_property("Brightness", l.power).with_property("Range", (l.range * k).min(60.0)).with_property("Color", Color3::new(c[0], c[1], c[2])).with_property("Shadows", true);
        if spot { b = b.with_property("Angle", l.angle).with_property("Face", Enum::from_u32(4)); }
        let hide = Material { color: [1.0, 1.0, 1.0, 0.0], ..Default::default() };
        model.add_child(part("Part", &o.name, up(o.pos * k), conv(o.quat()), Vec3::splat(0.2), &hide).with_property("CanCollide", false).with_property("CanQuery", false).with_property("CanTouch", false).with_property("CastShadow", false).with_child(b));
    }
    for i in it {
        let o = i.o;
        let mt = o.mats.first().cloned().unwrap_or_default();
        let (lo, hi) = i.m.bounds();
        let c = o.mat().transform_point3((lo + hi) * 0.5) * k;
        let d = (hi - lo) * o.scale.abs() * k;
        let size = Vec3::new(d.x, d.z, d.y);
        let r = conv(o.quat());
        let id: String = o.mesh_id.chars().filter(|c| c.is_ascii_digit()).collect();
        if !id.is_empty() {
            cnt.parts += 1;
            model.add_child(part("MeshPart", &o.name, up(c), r, size, &mt).with_property("MeshId", ContentId::from(format!("rbxassetid://{id}"))).with_property("InitialSize", v3(size)));
            continue;
        }
        let plain = o.mods.iter().all(|m| !m.on) && o.scale.min_element() > 0.0;
        let round = |a: f32, b: f32| (a - b).abs() < 0.01 * a.max(b);
        let native = match o.prim.filter(|_| plain) {
            Some(Prim::Cube) => Some(part("Part", &o.name, up(c), r, size, &mt)),
            Some(Prim::UvSphere | Prim::IcoSphere) if round(d.x, d.y) && round(d.y, d.z) => Some(part("Part", &o.name, up(c), r, size, &mt).with_property("Shape", Enum::from_u32(0))),
            // Roblox cylinders lie along X.
            Some(Prim::Cylinder) if round(d.x, d.y) => Some(part("Part", &o.name, up(c), r * glam::Mat3::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(size.y, size.x, size.z), &mt).with_property("Shape", Enum::from_u32(2))),
            Some(Prim::Wedge) => Some(part("WedgePart", &o.name, up(c), r, size, &mt)),
            Some(Prim::CornerWedge) => Some(part("CornerWedgePart", &o.name, up(c), r, size, &mt)),
            _ => None,
        };
        if let Some(p) = native { cnt.parts += 1; model.add_child(p); continue; }
        // Anything else: thin blocks for rectangles, wedge pairs for triangles.
        let mut m = i.m.clone();
        if m.tri_count() > op.max_tris { m = crate::modifiers::decimate(&m, op.max_tris as f32 / m.tri_count() as f32); cnt.reduced += 1; }
        m.transform(o.mat());
        m.pos.iter_mut().for_each(|p| *p = up(*p * k));
        let mut g = B::new("Model").with_name(o.name.as_str());
        let th = 0.05f32.min(size.max_element() * 0.02).max(0.001);
        for f in &m.faces {
            let n = m.face_normal(f);
            if n == Vec3::ZERO { continue; }
            let mt = o.mats.get(f.mat as usize).unwrap_or(&mt);
            let p: Vec<Vec3> = f.v.iter().map(|v| m.pos[*v as usize]).collect();
            if p.len() == 4 {
                let (a, b) = (p[1] - p[0], p[3] - p[0]);
                if a.normalize_or_zero().dot(b.normalize_or_zero()).abs() < 1e-3 && (p[0] + a + b).distance(p[2]) < 1e-3 * a.length() {
                    let (x, z) = (a.normalize(), b.normalize());
                    let y = z.cross(x);
                    g.add_child(part("Part", "Face", (p[0] + p[2]) * 0.5 - n * th * 0.5, glam::Mat3::from_cols(x, y, z), Vec3::new(a.length(), th, b.length()), mt));
                    cnt.parts += 1;
                    continue;
                }
            }
            for t in m.triangulate_face(f) {
                let mut q = t.map(|c| p[c]);
                // Longest side opposite q[0], so the altitude lands inside it.
                for _ in 0..3 { let l = |a: usize, b: usize| q[a].distance_squared(q[b]); if l(1, 2) >= l(0, 1) && l(1, 2) >= l(0, 2) { break; } q.rotate_left(1); }
                let [a, b, c] = q;
                let e = (c - b).normalize_or_zero();
                let d = b + e * (a - b).dot(e);
                let h = a - d;
                if h.length() < 1e-5 { continue; }
                for s in [b, c] {
                    let w = s - d;
                    if w.length() < 1e-5 { continue; }
                    let (y, z) = (h.normalize(), -w.normalize());
                    g.add_child(part("WedgePart", "Face", (a + s) * 0.5 - n * th * 0.5, glam::Mat3::from_cols(y.cross(z), y, z), Vec3::new(th, h.length(), w.length()), mt));
                    cnt.parts += 1;
                }
            }
        }
        model.add_child(g);
    }
    let mut dom = WeakDom::new(B::new("DataModel"));
    let r = dom.root_ref();
    dom.insert(r, model);
    (dom, cnt)
}

fn imp_rbx(b: &[u8], xml: bool) -> Res<Vec<Object>> {
    use rbx_dom_weak::types::Variant as V;
    let dom = if xml { rbx_xml::from_reader_default(b).map_err(es)? } else { rbx_binary::from_reader(b).map_err(es)? };
    let mut out = vec![];
    for i in dom.descendants() {
        let g = |n: &str| i.properties.get(&n.into());
        let (Some(V::Vector3(s)), Some(V::CFrame(cf))) = (g("Size").or(g("size")), g("CFrame")) else { continue };
        let shape = match g("Shape").or(g("shape")) { Some(V::Enum(e)) => e.to_u32(), Some(V::EnumItem(e)) => e.value, _ => 1 };
        let mut rot = glam::Mat3::from_cols_array(&[cf.orientation.x.x, cf.orientation.x.y, cf.orientation.x.z, cf.orientation.y.x, cf.orientation.y.y, cf.orientation.y.z, cf.orientation.z.x, cf.orientation.z.y, cf.orientation.z.z]).transpose();
        let mut size = Vec3::new(s.x, s.y, s.z);
        let prim = match (i.class.as_str(), shape) {
            ("WedgePart", _) | ("Part", 3) => Prim::Wedge,
            ("CornerWedgePart", _) | ("Part", 4) => Prim::CornerWedge,
            ("Part", 0) => { size = Vec3::splat(size.min_element()); Prim::UvSphere }
            ("Part", 2) => { rot *= glam::Mat3::from_rotation_z(-std::f32::consts::FRAC_PI_2); size = Vec3::new(size.y.min(size.z), size.x, size.y.min(size.z)); Prim::Cylinder }
            _ => Prim::Cube, // Meshes and unions store their shape on Roblox's servers; show the box.
        };
        let q = Quat::from_mat3(&rot);
        let mut o = Object::new(&i.name, build(prim, &prim.defaults()));
        o.prim = Some(prim);
        o.scale = Vec3::new(size.x, size.z, size.y) * 0.5;
        o.pos = Vec3::new(cf.position.x, -cf.position.z, cf.position.y);
        o.set_quat(Quat::from_xyzw(q.x, -q.z, q.y, q.w));
        let c = match g("Color").or(g("Color3uint8")) { Some(V::Color3uint8(c)) => [c.r, c.g, c.b].map(|x| x as f32 / 255.0), Some(V::Color3(c)) => [c.r, c.g, c.b], _ => [0.64, 0.64, 0.65] };
        let a = if let Some(V::Float32(t)) = g("Transparency") { 1.0 - t } else { 1.0 };
        o.mats[0].color = [c[0], c[1], c[2], a];
        if let Some(V::Content(_) | V::ContentId(_)) = g("MeshId").or(g("MeshContent")) { if let Some(V::ContentId(c)) = g("MeshId") { o.mesh_id = c.as_str().chars().filter(|c| c.is_ascii_digit()).collect(); } }
        out.push(o);
    }
    Ok(out)
}

// ------------------------------------------------------------------ entry

pub fn import(path: &Path) -> Res<Vec<Object>> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Mesh").to_string();
    let read = || std::fs::read(path).map_err(es);
    let out = match ext.as_str() {
        "glb" | "gltf" => { let (d, b, i) = gltf::import(path).map_err(|e| match e { gltf::Error::Validation(v) => format!("glTF uses something Real can't read ({})", v.first().map(|x| x.1.to_string()).unwrap_or_default()), e => e.to_string() })?; imp_gltf(d, b, i)? }
        "fbx" => imp_fbx(path)?,
        "obj" => imp_obj(path)?,
        "stl" => imp_stl(&read()?, &name)?,
        "rbxm" | "rbxl" => imp_rbx(&read()?, false)?,
        "rbxmx" | "rbxlx" => imp_rbx(&read()?, true)?,
        "real" => { let mut s = Scene::load(path)?; let map: HashMap<u64, u64> = s.objects.iter().map(|o| (o.id, new_id())).collect(); for o in &mut s.objects { o.id = map[&o.id]; for m in &mut o.mods { if let crate::modifiers::Mod::Boolean { target, .. } = &mut m.m { *target = target.and_then(|t| map.get(&t).copied()); } } } s.objects }
        "zip" => return Err("Unzip the download first, then import the .glb, .gltf or .fbx inside".into()),
        e => return Err(format!("Real can't open .{e} files")),
    };
    if out.is_empty() { return Err("No models found in that file".into()); }
    if out.iter().any(|o| !o.pos.is_finite() || o.mesh.pos.iter().any(|p| !p.is_finite())) { return Err("The file has invalid coordinates".into()); }
    Ok(out)
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::modifiers::*;
    fn scene() -> Scene {
        let mut s = Scene::default();
        for (i, p) in [Prim::Cube, Prim::UvSphere, Prim::Cylinder, Prim::Wedge, Prim::CornerWedge, Prim::Torus, Prim::Gear].into_iter().enumerate() {
            let mut o = Object::new(p.name(), build(p, &p.defaults()));
            o.prim = Some(p);
            o.pos = Vec3::new(i as f32 * 3.0, i as f32, 0.5);
            o.rot = Vec3::new(0.3, 0.2 * i as f32, 0.9);
            o.scale = Vec3::splat(1.0 + i as f32 * 0.1);
            o.mats[0].color = [0.9, 0.3, 0.1, 1.0];
            s.objects.push(o);
        }
        s
    }
    fn world(s: &[Object]) -> (Vec3, Vec3, f32) {
        let sc = Scene { objects: s.to_vec(), ..Default::default() };
        let (a, b) = sc.bounds(&|_| true).unwrap();
        (a, b, s.iter().map(|o| { let mut m = (*o.mesh).clone(); m.transform(o.mat()); m.volume() }).sum())
    }
    #[test]
    fn round_trips() {
        let d = std::env::temp_dir().join(format!("real-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut s = scene();
        let png = { let mut o = std::io::Cursor::new(vec![]); image::RgbImage::from_pixel(4, 4, image::Rgb([200, 10, 10])).write_to(&mut o, image::ImageFormat::Png).unwrap(); o.into_inner() };
        s.objects[0].mats[0].tex = Some(Arc::new(Tex { name: "t".into(), bytes: png, id: new_id() }));
        let want = world(&s.objects);
        for f in [Fmt::Glb, Fmt::Fbx, Fmt::Obj, Fmt::Stl] {
            let p = d.join(format!("a.{}", f.ext()));
            export(&s, &p, f, &Default::default()).unwrap();
            let r = import(&p).unwrap();
            let got = world(&r);
            assert!(got.0.distance(want.0) < 0.02 && got.1.distance(want.1) < 0.02, "{f:?} bounds {got:?} {want:?}");
            assert!((got.2 - want.2).abs() < 0.05, "{f:?} volume {} {}", got.2, want.2);
            if f != Fmt::Stl { assert_eq!(r.len(), 7, "{f:?}"); }
            if f == Fmt::Glb || f == Fmt::Obj { assert!(r[0].mats[0].tex.is_some(), "{f:?} texture"); }
            if f == Fmt::Glb || f == Fmt::Fbx { let c = r[1].mats[0].color; assert!((c[0] - 0.9).abs() < 0.01 && (c[1] - 0.3).abs() < 0.01, "{f:?} {c:?}"); assert_eq!(r[1].name, "UV Sphere"); }
        }
        // Native Roblox shapes survive the trip exactly.
        s.objects.truncate(5);
        let want = world(&s.objects);
        for f in [Fmt::Rbxm, Fmt::Rbxmx] {
            let p = d.join(format!("a.{}", f.ext()));
            export(&s, &p, f, &Default::default()).unwrap();
            let r = import(&p).unwrap();
            assert_eq!(r.len(), 5, "{f:?}");
            assert_eq!(r.iter().map(|o| o.prim).collect::<Vec<_>>(), s.objects.iter().map(|o| o.prim).collect::<Vec<_>>());
            let got = world(&r);
            assert!(got.0.distance(want.0) < 0.05 && got.1.distance(want.1) < 0.05 && (got.2 - want.2).abs() < 0.1, "{f:?} {got:?} {want:?}");
        }
        let target = Some(s.objects[1].id);
        s.objects[0].mods.push(Modifier { on: true, m: Mod::Boolean { op: BoolOp::Union, target } });
        let p = d.join("a.real");
        s.save(&p).unwrap();
        let l = Scene::load(&p).unwrap();
        assert_eq!(l.objects[0].mesh, s.objects[0].mesh);
        assert_eq!(l.objects[0].mods, s.objects[0].mods);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn roblox_shell_matches_surface() {
        // A torus has no native part: its wedges must sit on the surface.
        let mut s = Scene::default();
        s.objects.push(Object::new("T", build(Prim::Torus, &Prim::Torus.defaults())));
        let (dom, c) = rbx(&items(&s, &ExportOpts { max_tris: 100000, ..Default::default() }), &[], &[], &ExportOpts { max_tris: 100000, ..Default::default() });
        let mut b = vec![];
        rbx_binary::to_writer(&mut b, &dom, dom.root().children()).unwrap();
        let r = imp_rbx(&b, false).unwrap();
        assert_eq!(r.len(), c.parts);
        let (a, z, _) = world(&r);
        let (a2, z2, _) = world(&s.objects);
        assert!(a.distance(a2) < 0.05 && z.distance(z2) < 0.05, "{a} {a2} {z} {z2}");
        assert!(r.iter().all(|o| o.prim == Some(Prim::Wedge) || o.prim == Some(Prim::Cube)));
    }
    #[test]
    fn effects_reach_roblox() {
        let mut s = Scene::default();
        for p in crate::vfx::PRESETS { s.objects.push(Object::effect(p, crate::vfx::preset(p).unwrap())); }
        let d = std::env::temp_dir();
        assert!(export(&s, &d.join("fx.glb"), Fmt::Glb, &Default::default()).is_err());
        for f in [Fmt::Rbxm, Fmt::Rbxmx] {
            let p = d.join(format!("fx.{}", f.ext()));
            assert!(export(&s, &p, f, &Default::default()).unwrap().contains("12 effects"));
            let b = std::fs::read(&p).unwrap();
            let dom = if f == Fmt::Rbxm { rbx_binary::from_reader(&b[..]).unwrap() } else { rbx_xml::from_reader_default(&b[..]).unwrap() };
            let l: Vec<_> = dom.descendants().filter(|i| i.class == "ParticleEmitter").collect();
            assert_eq!(l.len(), s.objects.iter().map(|o| o.fx.as_ref().unwrap().layers.len()).sum::<usize>());
            for i in &l { for k in ["Color", "Size", "Transparency", "Lifetime", "Speed", "Rate", "Texture", "SpreadAngle", "Acceleration"] { assert!(i.properties.contains_key(&k.into()), "{} has no {k}", i.name); } }
        }
    }
    #[test]
    fn animations_and_lights_reach_files() {
        use crate::{anim::*, light::*};
        let mut s = Scene::default();
        let mut a = Object::new("Arm", build(Prim::Cube, &Prim::Cube.defaults()));
        a.keys = vec![Key::default(), Key { f: 61, pos: Vec3::Z * 2.0, rot: Quat::from_rotation_z(1.5), ..Default::default() }];
        let mut b = Object::new("Hand", build(Prim::Cube, &Prim::Cube.defaults()));
        (b.attach, b.pos) = (Some(a.id), Vec3::X * 3.0);
        s.objects = vec![a, b, Object::light("Lamp", Lamp::new(Bulb::Point)), Object::light("Beam", Lamp::new(Bulb::Spot))];
        s.clip.length = 61;
        let d = std::env::temp_dir();
        let n = export(&s, &d.join("anim.glb"), Fmt::Glb, &Default::default()).unwrap();
        assert!(n.contains("2 lights") && n.contains("animated"), "{n}");
        let (doc, bufs, _) = gltf::import(d.join("anim.glb")).unwrap();
        let an = doc.animations().next().unwrap();
        assert_eq!(an.channels().count(), 6);
        let hand = an.channels().find(|c| c.target().node().name() == Some("Hand")).unwrap();
        let rd = hand.reader(|b| Some(&bufs[b.index()]));
        let t: Vec<f32> = rd.read_inputs().unwrap().collect();
        assert!((t[t.len() - 1] - 61.0 / 60.0).abs() < 1e-5);
        let Some(gltf::animation::util::ReadOutputs::Translations(p)) = rd.read_outputs() else { panic!() };
        let e = Quat::from_rotation_z(1.5) * (Vec3::X * 3.0) + Vec3::Z * 2.0;
        assert!(Vec3::from(p.last().unwrap()).distance(up(e)) < 1e-3);
        let n = export(&s, &d.join("anim.rbxm"), Fmt::Rbxm, &Default::default()).unwrap();
        assert!(n.contains("left out"), "{n}");
        let dom = rbx_binary::from_reader(&std::fs::read(d.join("anim.rbxm")).unwrap()[..]).unwrap();
        assert_eq!(dom.descendants().filter(|i| i.class == "PointLight" || i.class == "SpotLight").count(), 2);
    }
    #[test]
    fn bad_files_fail_cleanly() {
        let d = std::env::temp_dir().join(format!("real-bad-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for e in ["glb", "fbx", "obj", "stl", "rbxm", "rbxmx", "real", "zip", "xyz"] { let p = d.join(format!("x.{e}")); std::fs::write(&p, b"garbage").unwrap(); assert!(import(&p).is_err(), "{e}"); }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
