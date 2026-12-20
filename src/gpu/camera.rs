//! Map camera: looks at a point on the map from the south, tilting toward
//! top-down as it zooms out. World axes: x = east (map column), y = up,
//! z = south (map row).

use glam::{Mat4, Vec2, Vec3, Vec4};

pub const WATER_HEIGHT: f32 = 9.5;
const MIN_DIST: f32 = 25.0;
const MAX_DIST: f32 = 2600.0;
const FOV_Y: f32 = 0.6;

pub struct Camera {
    /// Map point (x, z) under the screen centre.
    pub target: Vec2,
    pub dist: f32,
    pub aspect: f32,
    pub map_size: Vec2,
}

impl Camera {
    pub fn new(map_size: Vec2) -> Camera {
        // Start over Europe.
        Camera { target: Vec2::new(2900.0, 520.0), dist: 700.0, aspect: 16.0 / 9.0, map_size }
    }

    fn pitch(&self) -> f32 {
        let t = ((self.dist.ln() - MIN_DIST.ln()) / (MAX_DIST.ln() - MIN_DIST.ln())).clamp(0.0, 1.0);
        0.95 + (1.45 - 0.95) * t
    }

    pub fn eye(&self) -> Vec3 {
        let p = self.pitch();
        Vec3::new(self.target.x, WATER_HEIGHT + self.dist * p.sin(), self.target.y + self.dist * p.cos())
    }

    pub fn view_proj(&self) -> Mat4 {
        let target = Vec3::new(self.target.x, WATER_HEIGHT, self.target.y);
        let view = glam::camera::rh::view::look_at_mat4(self.eye(), target, Vec3::Y);
        // Depth range 0..1, as wgpu expects.
        let proj = glam::camera::rh::proj::directx::perspective(FOV_Y, self.aspect, self.dist * 0.05, self.dist * 6.0 + 500.0);
        proj * view
    }

    /// Map point under a screen position (pixels), intersecting the water plane.
    /// `x` is not wrapped.
    pub fn pick(&self, screen: Vec2, size: Vec2) -> Option<Vec2> {
        let ndc = Vec2::new(screen.x / size.x * 2.0 - 1.0, 1.0 - screen.y / size.y * 2.0);
        let inv = self.view_proj().inverse();
        let a = inv * Vec4::new(ndc.x, ndc.y, 0.0, 1.0);
        let b = inv * Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
        let (a, b) = (a.truncate() / a.w, b.truncate() / b.w);
        let dy = b.y - a.y;
        if dy.abs() < 1e-6 {
            return None;
        }
        let t = (WATER_HEIGHT - a.y) / dy;
        if t < 0.0 {
            return None;
        }
        let hit = a + (b - a) * t;
        Some(Vec2::new(hit.x, hit.z))
    }

    pub fn zoom(&mut self, factor: f32) {
        self.dist = (self.dist * factor).clamp(MIN_DIST, MAX_DIST);
    }

    pub fn clamp(&mut self) {
        self.target.x = self.target.x.rem_euclid(self.map_size.x);
        self.target.y = self.target.y.clamp(0.0, self.map_size.y);
    }
}

#[cfg(test)]
#[path = "camera_unit_tests.rs"]
mod tests;
