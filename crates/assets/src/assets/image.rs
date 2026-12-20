//! Texture decoding for the formats the game ships: DDS (uncompressed with
//! channel masks, DXT1/DXT3/DXT5, DX10 variants of those) and TGA (raw or RLE).
//! Only the top mip level is decoded; output is always straight RGBA8.

use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// RGBA8, row-major, top row first.
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn new(width: u32, height: u32) -> Image {
        Image { width, height, rgba: vec![0; (width * height * 4) as usize] }
    }
    /// The RGBA pixel starting at byte offset `i`; zero outside the image.
    pub fn at(&self, i: usize) -> [u8; 4] {
        match self.rgba.get(i..i + 4) {
            Some(&[r, g, b, a]) => [r, g, b, a],
            _ => [0; 4],
        }
    }
    /// Overwrites the RGBA pixel at byte offset `i`; an offset outside the image is ignored.
    pub fn set_at(&mut self, i: usize, pixel: [u8; 4]) {
        put_pixel(&mut self.rgba, i, pixel);
    }
    #[cfg(any(feature = "gui", test))]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        match self.rgba.get(i..i + 4) {
            Some(&[r, g, b, a]) => [r, g, b, a],
            _ => [0; 4],
        }
    }
}

fn rd32(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).and_then(|src| <[u8; 4]>::try_from(src).ok()).map_or(0, u32::from_le_bytes)
}

/// Writes one RGBA pixel at byte offset `o`; an offset outside the image is ignored.
fn put_pixel(rgba: &mut [u8], o: usize, pixel: [u8; 4]) {
    if let Some(dst) = rgba.get_mut(o..o + 4) {
        dst.copy_from_slice(&pixel);
    }
}

/// Loads a texture referenced by game scripts. Scripts often name `.tga` where
/// the shipped file is `.dds` (and vice versa); the game falls back, so do we.
pub fn load(game_dir: &Path, rel: &str) -> Result<Image, String> {
    load_in(game_dir, rel, true)
}

/// Like [`load`], but `root` is read as a plain directory (no DLC mount): the
/// UI root of our own interface, which is not a game install.
pub fn load_unmounted(root: &Path, rel: &str) -> Result<Image, String> {
    load_in(root, rel, false)
}

fn load_in(game_dir: &Path, rel: &str, mount: bool) -> Result<Image, String> {
    let _io = super::usage_log::image_io_begin();
    super::usage_log::record("image_attempt", rel, "attempted");
    let result = load_inner(game_dir, rel, mount);
    match &result {
        Ok(img) => super::usage_log::record("image_success", rel, &format!("{}x{}", img.width, img.height)),
        Err(e) => super::usage_log::record("image_error", rel, e),
    }
    result
}

fn load_inner(game_dir: &Path, rel: &str, mount: bool) -> Result<Image, String> {
    let mounted;
    let game_dir = if mount {
        mounted = crate::data_mount::mount(game_dir)?;
        mounted.root.as_path()
    } else {
        game_dir
    };
    let rel = rel.replace('\\', "/");
    let base = game_dir.join(&rel);
    let mut candidates: Vec<PathBuf> = vec![base.clone()];
    for ext in ["dds", "tga", "png"] {
        candidates.push(base.with_extension(ext));
    }
    for p in candidates {
        if let Ok(bytes) = std::fs::read(&p) {
            super::usage_log::record("image", &rel, &p.to_string_lossy());
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            return match ext.as_str() {
                "dds" => decode_dds(&bytes),
                "tga" => decode_tga(&bytes),
                "png" => decode_png(&bytes),
                _ => Err(format!("{}: unsupported image type", p.display())),
            }
            .map_err(|e| format!("{}: {e}", p.display()));
        }
    }
    Err(format!("{rel}: file not found"))
}

/// Decodes the first PNG frame to straight RGBA8, including palette and tRNS.
pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("PNG output size overflow")?;
    if size > 256 * 1024 * 1024 {
        return Err("PNG is too large".into());
    }
    let mut raw = vec![0; size];
    let info = reader.next_frame(&mut raw).map_err(|e| e.to_string())?;
    if info.width == 0 || info.height == 0 || u64::from(info.width) * u64::from(info.height) > 67_108_864 {
        return Err("PNG dimensions are too large".into());
    }
    if info.bit_depth != png::BitDepth::Eight {
        return Err("unsupported PNG bit depth".into());
    }
    let data = raw.get(..info.buffer_size()).ok_or("PNG frame is shorter than its reported size")?;
    let mut rgba = Vec::with_capacity(info.width as usize * info.height as usize * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(data),
        png::ColorType::Rgb => {
            for p in data.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for &v in data {
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for p in data.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
        }
        png::ColorType::Indexed => return Err("PNG palette was not expanded".into()),
    }
    Ok(Image { width: info.width, height: info.height, rgba })
}

// ------------------------------------------------------------------- DDS

pub fn decode_dds(b: &[u8]) -> Result<Image, String> {
    let (Some(b"DDS "), Some(fourcc), Some(payload)) = (b.get(..4), b.get(84..88), b.get(128..)) else {
        return Err("not a DDS file".into());
    };
    let height = rd32(b, 12);
    let width = rd32(b, 16);
    let pf_flags = rd32(b, 80);
    let bits = rd32(b, 88);
    let masks = [rd32(b, 92), rd32(b, 96), rd32(b, 100), rd32(b, 104)];
    const DDPF_ALPHAPIXELS: u32 = 0x1;
    const DDPF_FOURCC: u32 = 0x4;

    if pf_flags & DDPF_FOURCC != 0 {
        let (data, kind) = match fourcc {
            b"DXT1" => (payload, Bc::Bc1),
            b"DXT3" => (payload, Bc::Bc2),
            b"DXT5" => (payload, Bc::Bc3),
            b"DX10" => {
                let Some(data) = b.get(148..) else {
                    return Err("truncated DX10 header".into());
                };
                match rd32(b, 128) {
                    70..=72 => (data, Bc::Bc1),
                    73..=75 => (data, Bc::Bc2),
                    76..=78 => (data, Bc::Bc3),
                    27..=29 => return decode_masked(data, width, height, 32, [0xff, 0xff00, 0xff0000, 0xff00_0000]),
                    87 | 90 | 91 => {
                        return decode_masked(data, width, height, 32, [0xff0000, 0xff00, 0xff, 0xff00_0000]);
                    }
                    f => return Err(format!("unsupported DXGI format {f}")),
                }
            }
            other => return Err(format!("unsupported FourCC {:?}", String::from_utf8_lossy(other))),
        };
        return decode_bc(data, width, height, kind);
    }
    let mut masks = masks;
    if pf_flags & DDPF_ALPHAPIXELS == 0 {
        masks[3] = 0;
    }
    decode_masked(payload, width, height, bits, masks)
}

fn decode_masked(data: &[u8], width: u32, height: u32, bits: u32, masks: [u32; 4]) -> Result<Image, String> {
    let bpp = (bits / 8) as usize;
    if !(1..=4).contains(&bpp) {
        return Err(format!("unsupported bit depth {bits}"));
    }
    let need = width as usize * height as usize * bpp;
    let Some(data) = data.get(..need) else {
        return Err("truncated pixel data".into());
    };
    let chan = |v: u32, m: u32| -> u8 {
        if m == 0 {
            return 255;
        }
        let shift = m.trailing_zeros();
        let max = m >> shift;
        aoww_types::cast::to_u8(((v & m) >> shift) * 255 / max)
    };
    let mut img = Image::new(width, height);
    for (out, px) in img.rgba.as_chunks_mut::<4>().0.iter_mut().zip(data.chunks_exact(bpp)) {
        let mut v = 0u32;
        for (k, &byte) in px.iter().enumerate() {
            v |= (byte as u32) << (8 * k);
        }
        for (channel, &mask) in out.iter_mut().zip(&masks) {
            *channel = chan(v, mask);
        }
    }
    Ok(img)
}

#[derive(Clone, Copy, PartialEq)]
enum Bc {
    Bc1,
    Bc2,
    Bc3,
}

fn rgb565(c: u16) -> [u8; 3] {
    let r = ((c >> 11) & 31) as u32;
    let g = ((c >> 5) & 63) as u32;
    let b = (c & 31) as u32;
    [aoww_types::cast::to_u8(r * 255 / 31), aoww_types::cast::to_u8(g * 255 / 63), aoww_types::cast::to_u8(b * 255 / 31)]
}

fn decode_bc_block_row(data: &[u8], by: usize, bw: usize, width: usize, strip_height: usize, kind: Bc, strip_rgba: &mut [u8]) {
    let block_size = if kind == Bc::Bc1 { 8 } else { 16 };
    for bx in 0..bw {
        let start = (by * bw + bx) * block_size;
        let Some(blk) = data.get(start..start + block_size) else {
            continue;
        };
        let mut block = [0u8; 16];
        for (dst, &src) in block.iter_mut().zip(blk) {
            *dst = src;
        }
        let first = block.first_chunk::<8>().copied().unwrap_or_default();
        let second = block.last_chunk::<8>().copied().unwrap_or_default();
        let (alpha_blk, color_blk) = if kind == Bc::Bc1 { ([0u8; 8], first) } else { (first, second) };
        let c0 = u16::from_le_bytes([color_blk[0], color_blk[1]]);
        let c1 = u16::from_le_bytes([color_blk[2], color_blk[3]]);
        let (p0, p1) = (rgb565(c0), rgb565(c1));
        let mix = |a: u8, b: u8, wa: u32, wb: u32| aoww_types::cast::to_u8((a as u32 * wa + b as u32 * wb) / (wa + wb));
        let mut palette = [[0u8; 4]; 4];
        palette[0] = [p0[0], p0[1], p0[2], 255];
        palette[1] = [p1[0], p1[1], p1[2], 255];
        if c0 > c1 || kind != Bc::Bc1 {
            palette[2] = [mix(p0[0], p1[0], 2, 1), mix(p0[1], p1[1], 2, 1), mix(p0[2], p1[2], 2, 1), 255];
            palette[3] = [mix(p0[0], p1[0], 1, 2), mix(p0[1], p1[1], 1, 2), mix(p0[2], p1[2], 1, 2), 255];
        } else {
            palette[2] = [mix(p0[0], p1[0], 1, 1), mix(p0[1], p1[1], 1, 1), mix(p0[2], p1[2], 1, 1), 255];
            palette[3] = [0, 0, 0, 0];
        }
        let idx = u32::from_le_bytes([color_blk[4], color_blk[5], color_blk[6], color_blk[7]]);

        let mut alphas = [255u8; 16];
        match kind {
            Bc::Bc1 => {}
            Bc::Bc2 => {
                for (pair, &byte) in alphas.as_chunks_mut::<2>().0.iter_mut().zip(&alpha_blk) {
                    let [low, high] = pair;
                    *low = (byte & 0xf) * 17;
                    *high = ((byte >> 4) & 0xf) * 17;
                }
            }
            Bc::Bc3 => {
                let (a0, a1) = (alpha_blk[0] as u32, alpha_blk[1] as u32);
                let ap: [u8; 8] = std::array::from_fn(|k| {
                    let i = aoww_types::cast::to_u32(k);
                    match k {
                        0 => aoww_types::cast::to_u8(a0),
                        1 => aoww_types::cast::to_u8(a1),
                        _ if a0 > a1 => aoww_types::cast::to_u8(((8 - i) * a0 + (i - 1) * a1) / 7),
                        2..=5 => aoww_types::cast::to_u8(((6 - i) * a0 + (i - 1) * a1) / 5),
                        6 => 0,
                        _ => 255,
                    }
                });
                let mut bitsv = 0u64;
                for (k, &byte) in alpha_blk.iter().skip(2).enumerate() {
                    bitsv |= (byte as u64) << (8 * k);
                }
                for (i, a) in alphas.iter_mut().enumerate() {
                    *a = ap.get(((bitsv >> (3 * i)) & 7) as usize).copied().unwrap_or(0);
                }
            }
        }
        for py in 0..strip_height {
            for px in 0..4 {
                let x = bx * 4 + px;
                if x >= width {
                    continue;
                }
                let i = py * 4 + px;
                let mut c = palette.get(((idx >> (2 * i)) & 3) as usize).copied().unwrap_or_default();
                if kind != Bc::Bc1 {
                    c[3] = alphas.get(i).copied().unwrap_or(255);
                }
                put_pixel(strip_rgba, (py * width + x) * 4, c);
            }
        }
    }
}

fn decode_bc(data: &[u8], width: u32, height: u32, kind: Bc) -> Result<Image, String> {
    let bw = width.div_ceil(4) as usize;
    let bh = height.div_ceil(4) as usize;
    let block_size = if kind == Bc::Bc1 { 8 } else { 16 };
    if data.len() < bw * bh * block_size {
        return Err("truncated block data".into());
    }
    let mut img = Image::new(width, height);
    if width == 0 || height == 0 {
        return Ok(img);
    }
    let w = width as usize;
    let h = height as usize;
    let strip_bytes = w * 4 * 4;
    if height >= 128 {
        use rayon::prelude::{IndexedParallelIterator, ParallelIterator, ParallelSliceMut};
        img.rgba.par_chunks_mut(strip_bytes).enumerate().for_each(|(by, strip_rgba)| {
            let strip_height = (h - by * 4).min(4);
            decode_bc_block_row(data, by, bw, w, strip_height, kind, strip_rgba);
        });
    } else {
        for (by, strip_rgba) in img.rgba.chunks_mut(strip_bytes).enumerate() {
            let strip_height = (h - by * 4).min(4);
            decode_bc_block_row(data, by, bw, w, strip_height, kind, strip_rgba);
        }
    }
    Ok(img)
}

// ------------------------------------------------------------------- TGA

pub fn decode_tga(b: &[u8]) -> Result<Image, String> {
    let Some(hdr) = b.first_chunk::<18>() else {
        return Err("truncated TGA header".into());
    };
    let id_len = hdr[0] as usize;
    let cmap_type = hdr[1];
    let img_type = hdr[2];
    let cmap_len = u16::from_le_bytes([hdr[5], hdr[6]]) as usize;
    let cmap_bits = hdr[7] as usize;
    let width = u16::from_le_bytes([hdr[12], hdr[13]]) as u32;
    let height = u16::from_le_bytes([hdr[14], hdr[15]]) as u32;
    let bpp = hdr[16] as usize / 8;
    let top_down = hdr[17] & 0x20 != 0;
    let mut pos = 18 + id_len + if cmap_type == 1 { cmap_len * cmap_bits.div_ceil(8) } else { 0 };
    if !matches!(img_type, 2 | 3 | 10 | 11) || !(1..=4).contains(&bpp) {
        return Err(format!("unsupported TGA type {img_type} / {} bpp", bpp * 8));
    }
    let n = (width * height) as usize;
    let mut raw = Vec::with_capacity(n * bpp);
    if img_type >= 9 {
        while raw.len() < n * bpp {
            let h = *b.get(pos).ok_or("truncated RLE data")?;
            pos += 1;
            let count = (h & 0x7f) as usize + 1;
            if h & 0x80 != 0 {
                let px = b.get(pos..pos + bpp).ok_or("truncated RLE data")?;
                for _ in 0..count {
                    raw.extend_from_slice(px);
                }
                pos += bpp;
            } else {
                let px = b.get(pos..pos + count * bpp).ok_or("truncated RLE data")?;
                raw.extend_from_slice(px);
                pos += count * bpp;
            }
        }
        raw.truncate(n * bpp);
    } else {
        raw.extend_from_slice(b.get(pos..pos + n * bpp).ok_or("truncated pixel data")?);
    }
    let mut img = Image::new(width, height);
    for y in 0..height as usize {
        let src_y = if top_down { y } else { height as usize - 1 - y };
        for x in 0..width as usize {
            let at = (src_y * width as usize + x) * bpp;
            let Some(src) = raw.get(at..at + bpp) else {
                continue;
            };
            let mut s = [0u8; 4];
            for (dst, &byte) in s.iter_mut().zip(src) {
                *dst = byte;
            }
            let c = match bpp {
                1 => [s[0], s[0], s[0], 255],
                2 => {
                    let v = u16::from_le_bytes([s[0], s[1]]);
                    let f = |c: u16| aoww_types::cast::to_u8((c & 31) * 255 / 31);
                    [f(v >> 10), f(v >> 5), f(v), if v & 0x8000 != 0 { 255 } else { 0 }]
                }
                3 => [s[2], s[1], s[0], 255],
                _ => [s[2], s[1], s[0], s[3]],
            };
            put_pixel(&mut img.rgba, (y * width as usize + x) * 4, c);
        }
    }
    Ok(img)
}

#[cfg(test)]
#[path = "image_png_tests.rs"]
mod png_tests;
