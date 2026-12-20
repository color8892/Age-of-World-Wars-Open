//! One UI coordinate contract. Map/camera input remains in physical pixels.
use super::*;

pub(super) fn validated(value: f32) -> f32 {
    if value.is_finite() && (0.8..=1.5).contains(&value) { value } else { 1.0 }
}

/// Nearest sampling at a physical pixel's center. Rendering and UI alpha input
/// must share this exact rule; continuous rectangle geometry is a separate use.
fn sample_axis(pixel: u32, source: u32, destination: u32) -> u32 {
    aoww_types::cast::f64_to_u32(((f64::from(pixel) + 0.5) * f64::from(source) / f64::from(destination)).floor()).min(source - 1)
}

fn blend_row(dst_row: &mut [u8], y: u32, dst_width: u32, dst_height: u32, src: &Image) {
    let sy = if src.height == dst_height { y } else { sample_axis(y, src.height, dst_height) };
    for (x, dst_px) in dst_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let sx = if src.width == dst_width {
            aoww_types::cast::to_u32(x)
        } else {
            sample_axis(aoww_types::cast::to_u32(x), src.width, dst_width)
        };
        let p = src.pixel(sx, sy);
        let inv = 255 - p[3] as u32;
        for (dst_c, &src_c) in dst_px.iter_mut().zip(&p) {
            *dst_c = (src_c as u32 + *dst_c as u32 * inv / 255).min(255) as u8;
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Viewport {
    pub physical: (u32, u32),
    pub logical: (u32, u32),
}
impl Viewport {
    pub fn new(physical: (u32, u32), requested: f32) -> Self {
        Self::fit(physical, requested, (1280, 720))
    }
    pub(super) fn settings(physical: (u32, u32), requested: f32) -> Self {
        Self::fit(physical, requested, (1280, 800))
    }
    fn fit(physical: (u32, u32), requested: f32, minimum: (u32, u32)) -> Self {
        let physical = (physical.0.max(1), physical.1.max(1));
        // Existing layouts are exercised at 1280x720. Shrinking the window fits
        // that workspace down instead of stranding its modal controls offscreen.
        let scale = validated(requested).min(physical.0 as f32 / minimum.0 as f32).min(physical.1 as f32 / minimum.1 as f32);
        let logical = (
            aoww_types::cast::f32_to_u32((physical.0 as f32 / scale).ceil()),
            aoww_types::cast::f32_to_u32((physical.1 as f32 / scale).ceil()),
        );
        Self { physical, logical }
    }
    pub fn identity(self) -> bool {
        self.logical == self.physical
    }
    pub fn logical_point(self, p: Vec2) -> Vec2 {
        p * Vec2::new(self.logical.0 as f32 / self.physical.0 as f32, self.logical.1 as f32 / self.physical.1 as f32)
    }
    pub fn logical_pixel(self, p: Vec2) -> Option<(u32, u32)> {
        // Reject before casting: Rust's truncating float casts can otherwise
        // turn a negative fractional cursor into pixel zero.
        if !p.is_finite() || p.x < 0.0 || p.y < 0.0 || p.x >= self.physical.0 as f32 || p.y >= self.physical.1 as f32 {
            return None;
        }
        Some((
            sample_axis(aoww_types::cast::f32_to_u32(p.x.floor()), self.logical.0, self.physical.0),
            sample_axis(aoww_types::cast::f32_to_u32(p.y.floor()), self.logical.1, self.physical.1),
        ))
    }
    pub fn physical_rect(self, r: [f32; 4]) -> [f32; 4] {
        let x = self.physical.0 as f32 / self.logical.0 as f32;
        let y = self.physical.1 as f32 / self.logical.1 as f32;
        [r[0] * x, r[1] * y, r[2] * x, r[3] * y]
    }
    pub fn blend(self, dst: &mut Image, src: &Image) {
        // CPU-composited overlays are premultiplied. Do not pass them through
        // sprite blit, which would multiply their RGB by alpha a second time.
        if dst.width == 0 || dst.height == 0 || src.width == 0 || src.height == 0 {
            return;
        }
        let row_bytes = dst.width as usize * 4;
        if dst.height >= 128 {
            use rayon::prelude::{IndexedParallelIterator, ParallelIterator, ParallelSliceMut};
            dst.rgba.par_chunks_mut(row_bytes).enumerate().for_each(|(y, row)| {
                blend_row(row, aoww_types::cast::to_u32(y), dst.width, dst.height, src);
            });
        } else {
            for (y, row) in dst.rgba.chunks_mut(row_bytes).enumerate() {
                blend_row(row, aoww_types::cast::to_u32(y), dst.width, dst.height, src);
            }
        }
    }
    pub fn present(self, src: &Image) -> Image {
        if self.identity() {
            return src.clone();
        }
        let mut dst = Image::new(self.physical.0, self.physical.1);
        self.blend(&mut dst, src);
        dst
    }
}

impl App {
    pub(super) fn ui_viewport(&self) -> Viewport {
        let physical = self.renderer.as_ref().map_or(self.config.size, |r| r.size());
        if matches!(self.screen, frontend::Screen::Countries) {
            Viewport::fit(physical, self.config.ui_scale, (1856, 900))
        } else if self.settings.is_some() {
            Viewport::settings(physical, self.config.ui_scale)
        } else {
            Viewport::new(physical, self.config.ui_scale)
        }
    }
    pub(super) fn ui_cursor(&self) -> Vec2 {
        self.ui_viewport().logical_point(self.cursor)
    }
}

pub(super) fn scale_label(viewport: Viewport, requested: f32) -> String {
    let actual = viewport.physical.0 as f32 / viewport.logical.0 as f32;
    if (actual - requested).abs() < 0.002 {
        format!("{:.0}%", requested * 100.0)
    } else {
        format!("{:.0}% → {:.0}%", requested * 100.0, actual * 100.0)
    }
}

#[cfg(test)]
#[path = "ui_scale_unit_tests.rs"]
mod tests;
