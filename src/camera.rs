//! Orbit camera with smooth transitions. Z is up.
use glam::{Mat4, Vec2, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub target: Vec3,
    pub dist: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub ortho: bool,
    pub fov: f32,
    /// Width over height of the view, or 0 until it is first shown.
    aspect: f32,
    /// Where an animated move is heading: target, distance, yaw, pitch.
    goal: Option<(Vec3, f32, f32, f32)>,
}
impl Default for Camera {
    fn default() -> Self { Camera { target: Vec3::ZERO, dist: 11.0, yaw: -0.9, pitch: 0.48, ortho: false, fov: 0.72, aspect: 0.0, goal: None } }
}
impl Camera {
    pub fn forward(&self) -> Vec3 { let (sp, cp) = self.pitch.sin_cos(); let (sy, cy) = self.yaw.sin_cos(); -Vec3::new(cp * cy, cp * sy, sp) }
    pub fn right(&self) -> Vec3 { let (s, c) = self.yaw.sin_cos(); Vec3::new(-s, c, 0.0) }
    pub fn up(&self) -> Vec3 { self.right().cross(self.forward()) }
    pub fn eye(&self) -> Vec3 { self.target - self.forward() * self.dist }
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let v = Mat4::look_to_rh(self.eye(), self.forward(), self.up());
        let p = if self.ortho {
            let h = self.dist * (self.fov * 0.5).tan();
            let d = self.dist.max(1.0) * 40.0 + 200.0;
            Mat4::orthographic_rh_gl(-h * aspect, h * aspect, -h, h, -d, d)
        } else {
            Mat4::perspective_rh_gl(self.fov, aspect, (self.dist * 0.01).clamp(0.001, 1.0), self.dist * 60.0 + 500.0)
        };
        p * v
    }
    /// Screen point (0..size, y down) to a ray.
    pub fn ray(&self, p: Vec2, size: Vec2) -> (Vec3, Vec3) {
        let n = Vec2::new(p.x / size.x * 2.0 - 1.0, 1.0 - p.y / size.y * 2.0);
        let t = (self.fov * 0.5).tan();
        let a = size.x / size.y;
        let off = self.right() * n.x * a + self.up() * n.y;
        if self.ortho { (self.eye() + off * t * self.dist - self.forward() * self.dist * 20.0, self.forward()) } else { (self.eye(), (self.forward() + off * t).normalize()) }
    }
    pub fn project(&self, p: Vec3, size: Vec2) -> Option<Vec2> {
        let c = self.view_proj(size.x / size.y) * p.extend(1.0);
        (c.w > 1e-4).then(|| Vec2::new((c.x / c.w * 0.5 + 0.5) * size.x, (0.5 - c.y / c.w * 0.5) * size.y))
    }
    /// World units per pixel at `p`.
    pub fn px(&self, p: Vec3, h: f32) -> f32 {
        let d = if self.ortho { self.dist } else { (p - self.eye()).dot(self.forward()).max(0.01) };
        2.0 * d * (self.fov * 0.5).tan() / h
    }
    pub fn orbit(&mut self, d: Vec2) {
        self.goal = None;
        self.yaw -= d.x * 0.0075;
        self.pitch = (self.pitch + d.y * 0.0075).clamp(-1.5607, 1.5607);
    }
    /// Turn in place, like a first-person view.
    pub fn look(&mut self, d: Vec2) {
        let e = self.eye();
        self.orbit(d * 0.55);
        self.target = e + self.forward() * self.dist;
    }
    pub fn pan(&mut self, d: Vec2, h: f32) {
        self.goal = None;
        let k = self.px(self.target, h);
        self.target += (self.up() * d.y - self.right() * d.x) * k;
    }
    pub fn zoom(&mut self, f: f32) {
        self.goal = None;
        self.dist = (self.dist * f).clamp(0.02, 20000.0);
    }
    /// Joystick movement: x = strafe, y = forward, z = up, over the ground plane.
    pub fn fly(&mut self, v: Vec3, dt: f32) {
        if v == Vec3::ZERO { return; }
        self.goal = None;
        let f = Vec3::new(-self.yaw.cos(), -self.yaw.sin(), 0.0);
        self.target += (self.right() * v.x + f * v.y + Vec3::Z * v.z) * dt * self.dist.max(0.5) * 0.9;
    }
    pub fn view(&mut self, yaw: f32, pitch: f32) {
        let mut y = yaw;
        while y - self.yaw > std::f32::consts::PI { y -= std::f32::consts::TAU; }
        while y - self.yaw < -std::f32::consts::PI { y += std::f32::consts::TAU; }
        let g = self.goal.unwrap_or((self.target, self.dist, 0., 0.));
        self.goal = Some((g.0, g.1, y, pitch));
    }
    /// Tall screens see less to the sides, so things have to be framed from further back.
    fn narrow(&self) -> f32 { if self.aspect > 0.0 { self.aspect.clamp(0.3, 1.0) } else { 1.0 } }
    pub fn set_aspect(&mut self, a: f32) {
        let first = self.aspect == 0.0;
        self.aspect = a;
        let k = self.narrow();
        if first { if let Some(g) = &mut self.goal { g.1 /= k; } }
    }
    pub fn frame(&mut self, lo: Vec3, hi: Vec3) {
        let r = ((hi - lo).length() * 0.5).max(0.05);
        // Keep any turn already under way.
        let (y, p) = self.goal.map_or((self.yaw, self.pitch), |g| (g.2, g.3));
        self.goal = Some(((lo + hi) * 0.5, r / (self.fov * 0.5).sin() * 1.15 / self.narrow(), y, p));
    }
    /// Advance any animated move. True while still moving.
    pub fn tick(&mut self, dt: f32) -> bool {
        let Some(g) = self.goal else { return false };
        let k = 1.0 - (-dt * 13.0).exp();
        self.target = self.target.lerp(g.0, k);
        self.dist += (g.1 - self.dist) * k;
        self.yaw += (g.2 - self.yaw) * k;
        self.pitch += (g.3 - self.pitch) * k;
        if self.target.distance(g.0) < g.1 * 1e-3 && (self.dist - g.1).abs() < g.1 * 1e-3 && (self.yaw - g.2).abs() + (self.pitch - g.3).abs() < 1e-3 {
            (self.target, self.dist, self.yaw, self.pitch) = g;
            self.goal = None;
        }
        true
    }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn framing_keeps_the_chosen_view() {
        let mut c = Camera::default();
        c.view(-std::f32::consts::FRAC_PI_2, 0.0);
        c.frame(Vec3::splat(-1.0), Vec3::splat(1.0));
        for _ in 0..200 { c.tick(0.05); }
        assert!((c.yaw + std::f32::consts::FRAC_PI_2).abs() < 1e-3 && c.pitch.abs() < 1e-3);
    }
}
