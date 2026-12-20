//! BMFont (text `.fnt`) bitmap fonts. A game font may be split over several
//! files (e.g. the Chinese fonts come in four parts); they are merged into one
//! glyph table, first file wins.

use super::image::{self, Image};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub xoff: i16,
    pub yoff: i16,
    pub advance: i16,
    /// Index into `Font::pages`.
    pub page: u16,
}

pub struct Font {
    pub line_height: i32,
    pub base: i32,
    pub glyphs: HashMap<u32, Glyph>,
    pub kerning: HashMap<(u32, u32), i16>,
    pub pages: Vec<Image>,
}

/// `key=value` pairs of one line; values may be quoted.
fn fields(line: &str) -> HashMap<&str, &str> {
    let mut out = HashMap::new();
    let mut rest = line;
    while let Some((before_eq, after)) = rest.split_once('=') {
        let key = before_eq.split_whitespace().last().unwrap_or("");
        let (val, next) = if let Some(stripped) = after.strip_prefix('"') {
            stripped.split_once('"').unwrap_or((stripped, ""))
        } else {
            after.split_once(char::is_whitespace).unwrap_or((after, ""))
        };
        out.insert(key, val);
        rest = next;
    }
    out
}

/// One `.fnt` page texture. Some installations carry the atlas under the
/// `.fnt`'s own name while the `.fnt` still points at the original file name
/// (e.g. `hoi_mapfont4.fnt` pointing at `Hoi4_mapfont_tahoma84_merged_0.dds`),
/// so a missing page falls back to the same-named `.dds`.
fn page_image(game_dir: &Path, dir: &str, tex: &str, file: &str, mount: bool) -> Result<Image, String> {
    let load = |rel: &str| if mount { image::load(game_dir, rel) } else { image::load_unmounted(game_dir, rel) };
    match load(&format!("{dir}/{tex}")) {
        Ok(img) => Ok(img),
        Err(e) => load(&format!("{file}.dds")).map_err(|_| e),
    }
}

impl Font {
    /// `files` are paths relative to `game_dir` without extension, as in
    /// `fontfiles = { ... }`. With `mount` false, `game_dir` is a plain
    /// directory (our own UI root) rather than a game install.
    pub fn load_in(game_dir: &Path, files: &[String], mount: bool) -> Result<Font, String> {
        use rayon::prelude::{IntoParallelRefIterator, ParallelIterator};
        struct ParsedFontText<'a> {
            file: &'a str,
            dir: String,
            line_height: i32,
            base: i32,
            page_specs: Vec<(u16, String)>,
            glyphs: Vec<(u32, Glyph)>,
            kerning: Vec<((u32, u32), i16)>,
        }
        let parsed: Vec<Option<ParsedFontText<'_>>> = files
            .par_iter()
            .map(|file| {
                let text = crate::pdx::read_text(&game_dir.join(format!("{file}.fnt"))).ok()?;
                let dir = Path::new(file).parent().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                let mut line_height = 0;
                let mut base = 0;
                let mut page_specs: Vec<(u16, String)> = Vec::new();
                let mut glyphs: Vec<(u32, Glyph)> = Vec::new();
                let mut kerning: Vec<((u32, u32), i16)> = Vec::new();
                for line in text.lines() {
                    let tag = line.split_whitespace().next().unwrap_or("");
                    let f = fields(line);
                    let num = |k: &str| f.get(k).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
                    let u16_f = |k: &str| f.get(k).and_then(|v| v.parse::<u16>().ok()).unwrap_or(0);
                    let u32_f = |k: &str| f.get(k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                    let i16_f = |k: &str| f.get(k).and_then(|v| v.parse::<i16>().ok()).unwrap_or(0);
                    match tag {
                        "common" => {
                            line_height = num("lineHeight");
                            base = num("base");
                        }
                        "page" => {
                            let tex = f.get("file").copied().unwrap_or("");
                            page_specs.push((u16_f("id"), tex.to_owned()));
                        }
                        "char" => glyphs.push((
                            u32_f("id"),
                            Glyph {
                                x: u16_f("x"),
                                y: u16_f("y"),
                                w: u16_f("width"),
                                h: u16_f("height"),
                                xoff: i16_f("xoffset"),
                                yoff: i16_f("yoffset"),
                                advance: i16_f("xadvance"),
                                page: u16_f("page"),
                            },
                        )),
                        "kerning" => {
                            kerning.push(((u32_f("first"), u32_f("second")), i16_f("amount")));
                        }
                        _ => {}
                    }
                }
                Some(ParsedFontText { file: file.as_str(), dir, line_height, base, page_specs, glyphs, kerning })
            })
            .collect();

        let mut font = Font { line_height: 0, base: 0, glyphs: HashMap::new(), kerning: HashMap::new(), pages: Vec::new() };
        let mut loaded_any = false;
        for pf in parsed.into_iter().flatten() {
            if !loaded_any {
                font.line_height = pf.line_height;
                font.base = pf.base;
                loaded_any = true;
            }
            let mut local_pages: HashMap<u16, u16> = HashMap::new();
            for (local_id, tex) in pf.page_specs {
                let img = page_image(game_dir, &pf.dir, &tex, pf.file, mount)?;
                local_pages.insert(local_id, aoww_types::cast::to_u16(font.pages.len()));
                font.pages.push(img);
            }
            // Old-style fonts have no `page` line: the texture sits next to the .fnt.
            if local_pages.is_empty() {
                let rel = format!("{}.dds", pf.file);
                let img = if mount { image::load(game_dir, &rel) } else { image::load_unmounted(game_dir, &rel) }?;
                local_pages.insert(0, aoww_types::cast::to_u16(font.pages.len()));
                font.pages.push(img);
            }
            for (pair, amount) in pf.kerning {
                font.kerning.entry(pair).or_insert(amount);
            }
            for (id, mut g) in pf.glyphs {
                let Some(&page) = local_pages.get(&g.page) else { continue };
                g.page = page;
                font.glyphs.entry(id).or_insert(g);
            }
        }
        if !loaded_any {
            return Err(format!("no font files found for {files:?}"));
        }
        Ok(font)
    }

    /// Loads only the glyphs in `needed`, packed into a single page. For huge
    /// fonts such as the Chinese map font (eleven 4096x4000 pages): each source
    /// page is decoded only if it holds a needed glyph, and dropped right after.
    #[cfg(feature = "gui")]
    pub fn load_subset(game_dir: &Path, files: &[String], needed: &std::collections::HashSet<u32>, mount: bool) -> Result<Font, String> {
        let mut font = Font { line_height: 0, base: 0, glyphs: HashMap::new(), kerning: HashMap::new(), pages: Vec::new() };
        // (glyph id, glyph with its source page), grouped by source page path.
        let mut wanted: HashMap<String, Vec<(u32, Glyph)>> = HashMap::new();
        // Page path -> the file actually used, when the `.fnt` names a texture
        // this installation does not have (see `page_image`).
        let mut page_cache: HashMap<String, String> = HashMap::new();
        let mut taken = std::collections::HashSet::new();
        let mut loaded_any = false;
        for file in files {
            let Ok(text) = crate::pdx::read_text(&game_dir.join(format!("{file}.fnt"))) else { continue };
            let dir = Path::new(file).parent().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            let mut page_files: HashMap<u16, String> = HashMap::new();
            let mut glyphs = Vec::new();
            for line in text.lines() {
                let tag = line.split_whitespace().next().unwrap_or("");
                let f = fields(line);
                let num = |k: &str| f.get(k).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
                let u16_f = |k: &str| f.get(k).and_then(|v| v.parse::<u16>().ok()).unwrap_or(0);
                let u32_f = |k: &str| f.get(k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                let i16_f = |k: &str| f.get(k).and_then(|v| v.parse::<i16>().ok()).unwrap_or(0);
                match tag {
                    "common" if !loaded_any => {
                        font.line_height = num("lineHeight");
                        font.base = num("base");
                    }
                    "page" => {
                        page_files.insert(u16_f("id"), format!("{dir}/{}", f.get("file").copied().unwrap_or("")));
                    }
                    "char" if needed.contains(&u32_f("id")) => glyphs.push((
                        u32_f("id"),
                        Glyph {
                            x: u16_f("x"),
                            y: u16_f("y"),
                            w: u16_f("width"),
                            h: u16_f("height"),
                            xoff: i16_f("xoffset"),
                            yoff: i16_f("yoffset"),
                            advance: i16_f("xadvance"),
                            page: u16_f("page"),
                        },
                    )),
                    "kerning" => {
                        let (a, b) = (u32_f("first"), u32_f("second"));
                        if needed.contains(&a) && needed.contains(&b) {
                            font.kerning.entry((a, b)).or_insert(i16_f("amount"));
                        }
                    }
                    _ => {}
                }
            }
            if page_files.is_empty() {
                page_files.insert(0, format!("{file}.dds"));
            }
            for (id, g) in glyphs {
                if !taken.insert(id) {
                    continue;
                }
                if let Some(path) = page_files.get(&g.page) {
                    let path = page_cache
                        .entry(path.clone())
                        .or_insert_with(|| if game_dir.join(path).is_file() { path.clone() } else { format!("{file}.dds") })
                        .clone();
                    wanted.entry(path).or_default().push((id, g));
                }
            }
            loaded_any = true;
        }
        if !loaded_any {
            return Err(format!("no font files found for {files:?}"));
        }

        // Shelf-pack every wanted glyph (with a 1px gap) into one page.
        const WIDTH: u32 = 2048;
        let mut all: Vec<(&String, u32, Glyph)> = wanted.iter().flat_map(|(p, gs)| gs.iter().map(move |&(id, g)| (p, id, g))).collect();
        all.sort_by_key(|&(_, id, g)| (std::cmp::Reverse(g.h), id));
        let mut placed: HashMap<u32, (u32, u32)> = HashMap::new();
        let (mut x, mut y, mut row_h) = (0u32, 0u32, 0u32);
        for &(_, id, g) in &all {
            let (w, h) = (g.w as u32 + 1, g.h as u32 + 1);
            if x + w > WIDTH {
                (x, y, row_h) = (0, y + row_h, 0);
            }
            placed.insert(id, (x, y));
            x += w;
            row_h = row_h.max(h);
        }
        let mut page = Image::new(WIDTH, (y + row_h).max(1));
        #[expect(clippy::iter_over_hash_type, reason = "each glyph is copied to its own placed rectangle")]
        for (path, gs) in &wanted {
            let src = if mount { image::load(game_dir, path)? } else { image::load_unmounted(game_dir, path)? };
            for &(id, g) in gs {
                let Some(&(dx, dy)) = placed.get(&id) else { continue };
                for row in 0..g.h as u32 {
                    let (sy, ty) = (g.y as u32 + row, dy + row);
                    if sy >= src.height {
                        break;
                    }
                    let w = (g.w as u32).min(src.width.saturating_sub(g.x as u32));
                    let s = ((sy * src.width + g.x as u32) * 4) as usize;
                    let d = ((ty * WIDTH + dx) * 4) as usize;
                    if let (Some(to), Some(from)) = (page.rgba.get_mut(d..d + w as usize * 4), src.rgba.get(s..s + w as usize * 4)) {
                        to.copy_from_slice(from);
                    }
                }
                font.glyphs.insert(id, Glyph { x: aoww_types::cast::to_u16(dx), y: aoww_types::cast::to_u16(dy), page: 0, ..g });
            }
        }
        font.pages.push(page);
        Ok(font)
    }

    pub fn measure(&self, text: &str) -> i32 {
        let mut w = 0;
        let mut prev = None;
        for ch in text.chars() {
            let c = ch as u32;
            if let Some(g) = self.glyphs.get(&c) {
                if let Some(p) = prev {
                    w += *self.kerning.get(&(p, c)).unwrap_or(&0) as i32;
                }
                w += g.advance as i32;
            }
            prev = Some(c);
        }
        w
    }
}
