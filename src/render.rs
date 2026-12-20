//! Software map renderer: samples the province-id bitmap for every screen pixel
//! (rows rendered in parallel) and colours it by the current map mode.

use crate::map::MapData;
use crate::sim::{NONE, Static};
use rayon::prelude::*;

pub use crate::map_colors::province_colors;
use crate::map_colors::{BACKGROUND, rgb, scale};
pub use crate::view::{MapMode, Snapshot};
#[cfg(feature = "gui")]
pub use crate::view::{TargetedRow, Unit};

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    /// Map coordinates of the top-left screen pixel.
    pub x: f64,
    pub y: f64,
    /// Screen pixels per map pixel.
    pub zoom: f64,
}

pub fn render(st: &Static, snap: &Snapshot, colors: &[u32], cam: Camera, buf: &mut [u32], w: usize, h: usize) {
    let map: &MapData = &st.map;
    let (mw, mh) = (aoww_types::cast::to_i64(map.width), aoww_types::cast::to_i64(map.height));
    let step = aoww_types::cast::f64_to_i64((1.0 / cam.zoom).ceil().max(1.0));
    let owner = |id: u16| snap.controller.get(id as usize).copied().unwrap_or(NONE);
    let Some(frame) = buf.get_mut(..w * h) else { return };
    frame.par_chunks_mut(w).enumerate().for_each(|(sy, row)| {
        let my = aoww_types::cast::f64_to_i64((cam.y + sy as f64 / cam.zoom).floor());
        if my < 0 || my >= mh {
            row.fill(BACKGROUND);
            return;
        }
        let base = aoww_types::cast::to_usize(my * mw);
        let below = if my + step < mh { Some(aoww_types::cast::to_usize((my + step) * mw)) } else { None };
        for (sx, out) in row.iter_mut().enumerate() {
            let mx = aoww_types::cast::f64_to_i64((cam.x + sx as f64 / cam.zoom).floor()).rem_euclid(mw);
            let pixel = |at: usize| map.pixels.get(at).copied().unwrap_or_default();
            let id = pixel(base + aoww_types::cast::to_usize(mx));
            let right = pixel(base + aoww_types::cast::to_usize((mx + step) % mw));
            let down = below.map(|b| pixel(b + aoww_types::cast::to_usize(mx))).unwrap_or(id);
            let mut c = colors.get(id as usize).copied().unwrap_or(BACKGROUND);
            let (o, orr, od) = (owner(id), owner(right), owner(down));
            if (o != orr && id != right) || (o != od && id != down) {
                c = scale(c, 1, 3);
            } else if cam.zoom >= 0.75 && (id != right || id != down) {
                c = scale(c, 3, 4);
            }
            *out = c;
        }
    });

    // Division markers at province centroids.
    if cam.zoom < 0.35 {
        return;
    }
    let size = if cam.zoom >= 1.5 { 3 } else { 2 };
    for (p, &count) in snap.divisions.iter().enumerate() {
        if count == 0 {
            continue;
        }
        let Some(&(cx, cy)) = map.centroid.get(p) else { continue };
        let sx = aoww_types::cast::f64_to_i64((cx as f64 - cam.x).rem_euclid(mw as f64) * cam.zoom);
        let sy = aoww_types::cast::f64_to_i64((cy as f64 - cam.y) * cam.zoom);
        let o = snap.controller.get(p).copied().unwrap_or(NONE);
        let fill = if o == NONE {
            0xffffff
        } else {
            scale(
                rgb(snap.country_ui_colors.get(o as usize).or_else(|| st.country_ui_color.get(o as usize)).copied().unwrap_or([128; 3])),
                5,
                4,
            )
        };
        let r = size + (count.min(8) as i64) / 3;
        let (wi, hi) = (aoww_types::cast::to_i64(w), aoww_types::cast::to_i64(h));
        for y in sy - r..=sy + r {
            for x in sx - r..=sx + r {
                if x < 0 || y < 0 || x >= wi || y >= hi {
                    continue;
                }
                let edge = y == sy - r || y == sy + r || x == sx - r || x == sx + r;
                if let Some(slot) = buf.get_mut(aoww_types::cast::to_usize(y) * w + aoww_types::cast::to_usize(x)) {
                    *slot = if edge { 0x000000 } else { fill };
                }
            }
        }
    }
}

pub fn write_png(path: &std::path::Path, buf: &[u32], w: usize, h: usize) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), aoww_types::cast::to_u32(w), aoww_types::cast::to_u32(h));
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    let pixels = buf.get(..w * h).ok_or("frame buffer is smaller than the image")?;
    let data: Vec<u8> = pixels
        .iter()
        .flat_map(|&c| {
            let [_, r, g, b] = c.to_be_bytes();
            [r, g, b]
        })
        .collect();
    writer.write_image_data(&data).map_err(|e| e.to_string())
}
