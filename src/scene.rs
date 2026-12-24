//! Scene data: objects, materials, project files.
use crate::{mesh::*, modifiers::*, prims::*};
use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::sync::{atomic::{AtomicU64, Ordering}, Arc};

static NEXT: AtomicU64 = AtomicU64::new(1);
pub fn new_id() -> u64 { NEXT.fetch_add(1, Ordering::Relaxed) }

/// Encoded image (PNG/JPEG/...), stored in the project as base64.
#[derive(Serialize, Deserialize, Debug)]
pub struct Tex { pub name: String, #[serde(with = "b64")] pub bytes: Vec<u8>, #[serde(skip, default = "new_id")] pub id: u64 }
pub(crate) mod b64 {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&STANDARD.encode(b)) }
    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<u8>, D::Error> { STANDARD.decode(String::deserialize(d)?).map_err(serde::de::Error::custom) }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Material { pub name: String, pub color: [f32; 4], pub metallic: f32, pub roughness: f32, pub emission: f32, pub tex: Option<Arc<Tex>> }
impl Default for Material {
    fn default() -> Self { Material { name: "Material".into(), color: [0.8, 0.8, 0.8, 1.0], metallic: 0.0, roughness: 0.5, emission: 0.0, tex: None } }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Object {
    pub id: u64,
    pub name: String,
    pub mesh: Arc<Mesh>,
    pub pos: Vec3,
    /// XYZ Euler, radians.
    pub rot: Vec3,
    pub scale: Vec3,
    pub mods: Vec<Modifier>,
    pub mats: Vec<Material>,
    pub visible: bool,
    pub locked: bool,
    /// Set while the mesh is still an untouched primitive, so it can export as a native Roblox part.
    pub prim: Option<Prim>,
    pub smooth_angle: f32,
    /// Roblox asset id to use instead of building the shape out of parts.
    #[serde(default)] pub mesh_id: String,
    /// Author and licence of imported models.
    #[serde(default)] pub credit: String,
    /// Particles instead of a mesh.
    #[serde(default)] pub fx: Option<Arc<crate::vfx::Effect>>,
    /// A light instead of a mesh.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub lamp: Option<crate::light::Lamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub keys: Vec<crate::anim::Key>,
    /// What this follows when animated or moved.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub attach: Option<u64>,
    /// The point it turns around, in its own unscaled space.
    #[serde(default)] pub joint: Vec3,
    /// A bone instead of a mesh, and where its far end is.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub bone: Option<Vec3>,
    /// The bones that bend this model.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub skin: Option<Arc<crate::rig::Skin>>,
    /// The real transform, while the animator shows a posed one.
    #[serde(skip)] pub rest: Option<crate::anim::Pose>,
}
impl Object {
    pub fn new(name: &str, mesh: Mesh) -> Self {
        Object { id: new_id(), name: name.into(), mesh: Arc::new(mesh), pos: Vec3::ZERO, rot: Vec3::ZERO, scale: Vec3::ONE, mods: vec![], mats: vec![Material::default()], visible: true, locked: false, prim: None, smooth_angle: 60.0, mesh_id: String::new(), credit: String::new(), fx: None, lamp: None, keys: vec![], attach: None, joint: Vec3::ZERO, bone: None, skin: None, rest: None }
    }
    pub fn effect(name: &str, e: crate::vfx::Effect) -> Self { Object { fx: Some(Arc::new(e)), ..Self::new(name, Mesh::default()) } }
    pub fn light(name: &str, l: crate::light::Lamp) -> Self { Object { lamp: Some(l), ..Self::new(name, Mesh::default()) } }
    /// Has no shape of its own.
    pub fn soft(&self) -> bool { self.fx.is_some() || self.lamp.is_some() || self.bone.is_some() }
    /// One number for effects, which have no separate width and height.
    pub fn even(&self) -> f32 { let s = self.scale.abs(); (s.x + s.y + s.z) / 3.0 }
    pub fn quat(&self) -> Quat { Quat::from_euler(EulerRot::ZYX, self.rot.z, self.rot.y, self.rot.x) }
    pub fn set_quat(&mut self, q: Quat) { let (z, y, x) = q.to_euler(EulerRot::ZYX); self.rot = Vec3::new(x, y, z); }
    pub fn mat(&self) -> Mat4 { Mat4::from_scale_rotation_translation(self.scale, self.quat(), self.pos) }
    /// Take a matrix, baking whatever scale/rotate/translate cannot express.
    pub fn set_mat(&mut self, m: Mat4) {
        let (s, r, t) = m.to_scale_rotation_translation();
        let ok = s.is_finite() && r.is_finite() && s.min_element().abs() > 1e-9 && Mat4::from_scale_rotation_translation(s, r, t).abs_diff_eq(m, 1e-3 * (1.0 + s.abs().max_element()));
        if ok && s.min_element() > 0.0 { self.scale = s; self.set_quat(r); self.pos = t; } else {
            let mut o = (*self.mesh).clone();
            o.transform(Mat4::from_translation(-t) * m);
            self.mesh = Arc::new(o);
            (self.pos, self.rot, self.scale) = (t, Vec3::ZERO, Vec3::ONE);
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Scene {
    pub objects: Vec<Object>, #[serde(default)] pub sky: crate::light::Sky, #[serde(default)] pub clip: crate::anim::Clip,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub sounds: Vec<Arc<crate::sfx::Sound>>,
    /// Recordings the sounds use that Real doesn't come with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub clips: Vec<Arc<crate::clips::Clip>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub refs: Vec<Arc<Ref>>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub car: Option<Arc<crate::drive::Car>>,
}
/// A picture or video to work from, pinned in the studio.
#[derive(Serialize, Deserialize, Debug)]
pub struct Ref { pub name: String, pub frames: Vec<Arc<Tex>>, /** Seconds between pictures, or 0 for a still. */ pub every: f32 }
impl Scene {
    pub fn get(&self, id: u64) -> Option<&Object> { self.objects.iter().find(|o| o.id == id) }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Object> { self.objects.iter_mut().find(|o| o.id == id) }
    pub fn unique_name(&self, base: &str) -> String {
        if !self.objects.iter().any(|o| o.name == base) { return base.into(); }
        let stem = base.rsplit_once('.').filter(|x| x.1.len() == 3 && x.1.parse::<u32>().is_ok()).map_or(base, |x| x.0);
        (1..).map(|i| format!("{stem}.{i:03}")).find(|n| !self.objects.iter().any(|o| &o.name == n)).unwrap()
    }
    pub fn eval(&self, o: &Object) -> Mesh { self.eval_n(o, o.mods.len(), 0) }
    /// Evaluate the first `n` modifiers.
    pub fn eval_n(&self, o: &Object, n: usize, depth: u32) -> Mesh {
        let mut m = (*o.mesh).clone();
        for md in o.mods.iter().take(n).filter(|m| m.on) {
            let other = if let Mod::Boolean { target: Some(t), .. } = &md.m {
                self.get(*t).filter(|x| x.id != o.id && depth < 4).map(|x| { let mut k = self.eval_n(x, x.mods.len(), depth + 1); k.transform(o.mat().inverse() * x.mat()); k })
            } else { None };
            m = md.m.apply(&m, other.as_ref());
        }
        m
    }
    pub fn bounds(&self, f: &dyn Fn(&Object) -> bool) -> Option<(Vec3, Vec3)> {
        let mut b: Option<(Vec3, Vec3)> = None;
        for o in self.objects.iter().filter(|o| f(o)) {
            let m = o.mat();
            if let Some(e) = &o.fx { let (p, q) = e.bounds(o.pos, o.quat(), o.even()); b = Some(b.map_or((p, q), |(a, c)| (a.min(p), c.max(q)))); }
            if o.lamp.is_some() { let (p, q) = (o.pos - 0.3, o.pos + 0.3); b = Some(b.map_or((p, q), |(a, c)| (a.min(p), c.max(q)))); }
            for p in &o.mesh.pos { let p = m.transform_point3(*p); b = Some(b.map_or((p, p), |(a, c)| (a.min(p), c.max(p)))); }
        }
        b
    }
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        let tmp = path.with_extension("real.tmp");
        let f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut z = flate2::write::GzEncoder::new(std::io::BufWriter::new(f), flate2::Compression::fast());
        serde_json::to_writer(&mut z, &self.resting()).map_err(|e| e.to_string())?;
        z.finish().map_err(|e| e.to_string())?.into_inner().map_err(|e| e.to_string())?;
        std::fs::rename(tmp, path).map_err(|e| e.to_string())
    }
    pub fn load(path: &std::path::Path) -> Result<Scene, String> {
        let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut s: Scene = serde_json::from_reader(std::io::BufReader::new(flate2::read::GzDecoder::new(f))).map_err(|e| format!("Not a Real project: {e}"))?;
        s.sky.limit();
        s.clip.length = s.clip.length.clamp(1, crate::anim::MAX);
        for x in &mut s.sounds { Arc::make_mut(x).limit(); }
        s.clips.retain(|c| crate::clips::learn(c).is_ok());
        for o in &mut s.objects {
            if let Some(e) = &mut o.fx { Arc::make_mut(e).limit(); }
            if let Some(l) = &mut o.lamp { l.limit(); }
            o.keys.retain(|k| k.pos.is_finite() && k.rot.is_finite() && k.scale.is_finite() && k.rot.length_squared() > 1e-6);
            o.keys.iter_mut().for_each(|k| k.rot = k.rot.normalize());
            o.keys.sort_by_key(|k| k.f);
            o.keys.dedup_by_key(|k| k.f);
            NEXT.fetch_max(o.id + 1, Ordering::Relaxed);
            let n = o.mesh.pos.len() as u32;
            if o.mesh.faces.iter().any(|f| f.v.len() != f.uv.len() || f.v.iter().any(|v| *v >= n)) || o.mesh.loose.iter().chain(o.mesh.crease.iter().map(|c| &c.0)).flatten().any(|v| *v >= n) { return Err(format!("{} is damaged", o.name)); }
        }
        Ok(s)
    }
}

/// Normal for every face corner: flat faces use their own, smooth ones average neighbours within `angle`.
pub fn corner_normals(m: &Mesh, angle: f32) -> Vec<SmallVec<[Vec3; 4]>> {
    let c = angle.to_radians().cos();
    let raw: Vec<Vec3> = m.faces.iter().map(|f| m.face_normal_raw(f)).collect();
    let un: Vec<Vec3> = raw.iter().map(|n| n.normalize_or_zero()).collect();
    let mut vf: Vec<SmallVec<[u32; 6]>> = vec![SmallVec::new(); m.pos.len()];
    for (i, f) in m.faces.iter().enumerate() { if f.smooth { f.v.iter().for_each(|v| vf[*v as usize].push(i as u32)); } }
    m.faces.iter().enumerate().map(|(i, f)| f.v.iter().map(|v| {
        if !f.smooth { return un[i]; }
        vf[*v as usize].iter().filter(|j| un[**j as usize].dot(un[i]) >= c).map(|j| raw[*j as usize]).sum::<Vec3>().normalize_or(un[i])
    }).collect()).collect()
}
