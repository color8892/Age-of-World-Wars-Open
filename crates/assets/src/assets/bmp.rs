//! Uncompressed BMP reader for the map bitmaps (8-bit indexed and 24-bit).
//! Rows are returned top row first.

use std::path::Path;

pub struct Bmp {
    #[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "Decoded BMP fields are retained for GUI map consumers"))]
    pub width: usize,
    #[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "Decoded BMP fields are retained for GUI map consumers"))]
    pub height: usize,
    /// Pixels, top row first: one palette index (8-bit) or three RGB bytes (24-bit) each.
    #[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "Decoded BMP fields are retained for GUI map consumers"))]
    pub data: Vec<u8>,
    /// RGB palette for 8-bit images.
    #[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "Decoded BMP fields are retained for GUI map consumers"))]
    pub palette: Vec<[u8; 3]>,
}

pub fn load(path: &Path) -> Result<Bmp, String> {
    let f = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let rd32 = |o: usize| f.get(o..o + 4).and_then(|src| <[u8; 4]>::try_from(src).ok()).map_or(0, i32::from_le_bytes);
    if f.len() < 54 || f.get(..2) != Some(b"BM") {
        return Err(format!("{}: not a BMP", path.display()));
    }
    let header_size = rd32(14);
    let bpp = f.get(28..30).and_then(|src| <[u8; 2]>::try_from(src).ok()).map_or(0, u16::from_le_bytes) as usize;
    if rd32(30) != 0 || !(bpp == 8 || bpp == 24) {
        return Err(format!("{}: unsupported BMP ({bpp}-bit or compressed)", path.display()));
    }
    let channels = bpp / 8;
    let crate::map::BmpLayout { offset, width, height, stride, bottom_up } =
        crate::map::bmp_layout(&f, channels).map_err(|why| format!("{}: {why}", path.display()))?;
    let mut palette = Vec::new();
    if bpp == 8 && header_size >= 0 {
        // Palette entries end at the pixel array, which the layout keeps inside the file.
        let start = 14 + aoww_types::cast::to_usize(header_size);
        for i in 0..256 {
            let o = start + i * 4;
            if o + 3 > offset {
                break;
            }
            let Some(&[b, g, r]) = f.get(o..o + 3) else {
                break;
            };
            palette.push([r, g, b]);
        }
    }
    let mut data = vec![0u8; width * height * channels];
    for (y, row) in data.chunks_exact_mut(width * channels).enumerate() {
        let src_y = if bottom_up { height - 1 - y } else { y };
        let Some(src) = f.get(offset + src_y * stride..).and_then(|rest| rest.get(..width * channels)) else {
            return Err(format!("{}: truncated BMP pixel data", path.display()));
        };
        if channels == 3 {
            for (d, s) in row.as_chunks_mut::<3>().0.iter_mut().zip(src.as_chunks::<3>().0) {
                d.copy_from_slice(&[s[2], s[1], s[0]]);
            }
        } else {
            row.copy_from_slice(src);
        }
    }
    Ok(Bmp { width, height, data, palette })
}

#[cfg(test)]
#[path = "bmp_unit_tests.rs"]
mod tests;
