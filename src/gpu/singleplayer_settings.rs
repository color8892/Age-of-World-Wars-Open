//! Explicit local settings projections. No World changes or platform input.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Rect, Ui},
};
/// Offscreen sessions never read wall time; a fixture is explicit and local.
pub fn session_clock(enabled: bool, native_window: bool, fixture: Option<u64>) -> Option<u64> {
    if !enabled {
        None
    } else if let Some(seconds) = fixture {
        Some(seconds)
    } else if native_window {
        Some(utc_seconds())
    } else {
        None
    }
}
fn utc_seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}
pub fn clock_text(seconds: u64) -> String {
    let minutes = seconds / 60;
    format!("UTC {:02}:{:02}", (minutes / 60) % 24, minutes % 60)
}
pub fn draw_clock(ui: &mut Ui, canvas: &mut Image, seconds: u64) {
    let text = clock_text(seconds);
    let y = canvas.height.saturating_sub(28) as f32;
    ui.draw_text(canvas, "hoi_18mbs", &text, Rect { x: 12.0, y, w: 140.0, h: 24.0 }, TextAlign::Left, false);
}
pub fn tooltip_anchor(locked: bool, size: (u32, u32), cursor: [f32; 2]) -> (f32, f32) {
    if locked { (size.0 as f32, size.1 as f32) } else { (cursor[0] + 16.0, cursor[1] + 16.0) }
}
pub fn regions(data: &crate::strategic_regions::RegionData, hovered: u32, all: bool) -> Vec<&crate::strategic_regions::Region> {
    data.regions.iter().filter(|region| all || region.provinces.contains(&hovered)).collect()
}
/// Nearest actual province to a wrapped mean of the region's public geography.
pub fn region_anchor(provinces: &[u32], positions: &[[f32; 3]], width: f32) -> Option<u32> {
    let points = provinces.iter().filter_map(|&p| positions.get(p as usize).map(|v| (p, *v))).collect::<Vec<_>>();
    let reference = points.first()?.1[0];
    if !width.is_finite() || width <= 0.0 {
        return None;
    }
    let unwrap = |x: f32| x + ((reference - x) / width).round() * width;
    let (x, z) = points.iter().fold((0.0, 0.0), |(x, z), (_, p)| (x + unwrap(p[0]), z + p[2]));
    let n = points.len() as f32;
    points
        .iter()
        .min_by(|(_, a), (_, b)| {
            let distance = |v: &[f32; 3]| (unwrap(v[0]) - x / n).powi(2) + (v[2] - z / n).powi(2);
            distance(a).total_cmp(&distance(b))
        })
        .map(|(p, _)| *p)
}
/// NATO's generic military-unit rectangular frame, not a guessed branch symbol.
/// It overlays only the flag area; count window and strength/org bars remain.
pub fn nato_generic(image: &mut Image, x: u32, y: u32) {
    for yy in 0..10 {
        for xx in 0..20 {
            if (xx == 0 || xx == 19 || yy == 0 || yy == 9) && x + xx < image.width && y + yy < image.height {
                let i = (((y + yy) * image.width + x + xx) * 4) as usize;
                if let Some(dst) = image.rgba.get_mut(i..i + 4) {
                    dst.copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
    }
}
#[cfg(test)]
#[path = "singleplayer_settings_unit_tests.rs"]
mod tests;
