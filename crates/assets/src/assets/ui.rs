//! CPU compositor for `.gui` windows using the game's own sprites, fonts and
//! localisation. Used to verify the asset pipeline (and as a reference for the
//! GPU renderer): lays out an element tree and draws it into an RGBA image.

use super::art::{ArtMode, ArtResolver, ArtStats, Metadata, PlaceholderRole, ResolvedSprite};
use super::font::Font;
use super::gfx::{GfxDb, SpriteKind};
use super::gui::{Element, Len, TextAlign};
use super::image::{self, Image};
use super::loc::Loc;
#[cfg(feature = "gui")]
use std::cell::RefMut;
use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

pub struct Ui {
    game_dir: PathBuf,
    /// `game_dir` is our own UI root, not a game install: read it without DLC mounting.
    own_root: bool,
    /// With our own UI: the data pack, where pictures the UI root lacks are read from.
    content_root: Option<PathBuf>,
    art: Option<Rc<RefCell<ArtResolver>>>,
    original_ui_image_reads: u64,
    pub gfx: GfxDb,
    pub loc: Loc,
    textures: HashMap<String, Option<Rc<Image>>>,
    fonts: HashMap<String, Option<Rc<Font>>>,
    pub missing: Vec<String>,
    /// Element names not to draw (with their children).
    pub hidden: HashSet<String>,
    /// Element name (or `parent/name`) -> literal text replacing the element's own text key.
    pub text_overrides: HashMap<String, String>,
    /// Names of the windows being drawn, innermost last.
    parents: Vec<String>,
    /// Element name -> image drawn instead of the element's sprite (fitted, centred).
    pub image_overrides: HashMap<String, Rc<Image>>,
    /// Logical dimensions of raster-bounded direct picture overrides.
    pub image_override_sizes: HashMap<String, (f32, f32)>,
    /// Generated sprite overrides re-resolve at their actual draw size. The Rc
    /// identity prevents a later caller-owned image replacement using stale art.
    generated_override_sources: HashMap<String, (String, u32, Weak<Image>)>,
    /// Element name -> sprite frame (1-based) chosen by game code, e.g. which
    /// map mode an icon-strip button shows.
    pub frame_overrides: HashMap<String, u32>,
    /// Element name -> pixel offset the element is drawn at (sliders move
    /// their thumb), applied to the laid-out rect.
    pub pos_offsets: HashMap<String, [f32; 2]>,
    /// Non-button elements that still take clicks (e.g. the minimap picture).
    pub clickable: HashSet<String>,
    /// Clickable elements laid out by the last draw, in draw order (topmost last).
    pub hits: Vec<Hit>,
    /// Authored sounds of controls in the current draw; click, hover.
    pub sound_bindings: HashMap<String, (Option<String>, Option<String>)>,
    pub labels: Vec<(String, Rect)>,
    /// Actual button and text bounds from each root window's most recent draw.
    /// Recorded after native layout; contextual overlays need not guess its height.
    pub window_content_bounds: HashMap<String, Rect>,
    /// Tooltip/notice text stays readable, but is not a button's own label.
    #[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "Transient label markers are consumed by GUI automation"))]
    pub transient_labels: HashSet<usize>,
    #[cfg_attr(
        not(feature = "gui"),
        expect(dead_code, reason = "Drawn control metadata is consumed by GUI interaction and accessibility")
    )]
    pub control_states: HashMap<String, (Rect, bool, String)>,
    /// Button drawn in its hover frame.
    pub hovered: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub name: String,
    pub rect: Rect,
}

impl Rect {
    #[cfg(feature = "gui")]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

fn blend(dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
    let a = src[3] as u32;
    if a == 0 {
        return dst;
    }
    let inv = 255 - a;
    let mut out = dst;
    for ((value, &over), &under) in out.iter_mut().zip(&src).zip(&dst).take(3) {
        *value = aoww_types::cast::to_u8((over as u32 * a + under as u32 * inv) / 255);
    }
    out[3] = (a + dst[3] as u32 * inv / 255).min(255) as u8;
    out
}

/// Draws `src` region (sx, sy, sw, sh) scaled to (dx, dy, dw, dh), nearest sampling.
#[allow(clippy::too_many_arguments)]
fn blit(canvas: &mut Image, src: &Image, sx: f32, sy: f32, sw: f32, sh: f32, dx: f32, dy: f32, dw: f32, dh: f32, tint: [u8; 4]) {
    if sw <= 0.0 || sh <= 0.0 || dw <= 0.0 || dh <= 0.0 {
        return;
    }
    let x0 = aoww_types::cast::f32_to_i64(dx.round().max(0.0));
    let y0 = aoww_types::cast::f32_to_i64(dy.round().max(0.0));
    let x1 = aoww_types::cast::f32_to_i64((dx + dw).round()).min(i64::from(canvas.width));
    let y1 = aoww_types::cast::f32_to_i64((dy + dh).round()).min(i64::from(canvas.height));
    for y in y0..y1 {
        let v = sy + ((y as f32 + 0.5 - dy) / dh * sh).floor().clamp(0.0, (sh - 1.0).max(0.0));
        for x in x0..x1 {
            let u = sx + ((x as f32 + 0.5 - dx) / dw * sw).floor().clamp(0.0, (sw - 1.0).max(0.0));
            let (u, v) = (aoww_types::cast::f32_to_u32(u), aoww_types::cast::f32_to_u32(v));
            if u >= src.width || v >= src.height {
                continue;
            }
            let mut p = src.pixel(u, v);
            for (value, &t) in p.iter_mut().zip(&tint) {
                *value = aoww_types::cast::to_u8(*value as u32 * t as u32 / 255);
            }
            let o = (aoww_types::cast::to_usize(y) * aoww_types::cast::to_usize(canvas.width) + aoww_types::cast::to_usize(x)) * 4;
            let blended = blend(canvas.at(o), p);
            canvas.set_at(o, blended);
        }
    }
}

/// Draws a whole image scaled into `dst` (nearest sampling, alpha blended).
pub fn draw_image(canvas: &mut Image, src: &Image, dst: Rect) {
    blit(canvas, src, 0.0, 0.0, src.width as f32, src.height as f32, dst.x, dst.y, dst.w, dst.h, [255; 4]);
}

/// Copies a region of `src` to `(dx, dy)` at 1:1 scale.
#[allow(clippy::too_many_arguments)]
#[cfg(feature = "gui")]
pub fn draw_region(canvas: &mut Image, src: &Image, sx: f32, sy: f32, sw: f32, sh: f32, dx: f32, dy: f32) {
    blit(canvas, src, sx, sy, sw, sh, dx, dy, sw, sh, [255; 4]);
}

/// Repeats the source region over the destination at 1:1 scale.
#[allow(clippy::too_many_arguments)]
fn tile(canvas: &mut Image, src: &Image, sx: f32, sy: f32, sw: f32, sh: f32, dx: f32, dy: f32, dw: f32, dh: f32) {
    if sw <= 0.0 || sh <= 0.0 || dw <= 0.0 || dh <= 0.0 {
        return;
    }
    if sw < 1.0 || sh < 1.0 {
        // A subpixel centre cannot be repeated safely. Stretch its bounded
        // representative source pixel instead of dropping the entire centre.
        let x = (sx + sw * 0.5).floor().clamp(0.0, src.width.saturating_sub(1) as f32);
        let y = (sy + sh * 0.5).floor().clamp(0.0, src.height.saturating_sub(1) as f32);
        blit(canvas, src, x, y, 1.0, 1.0, dx, dy, dw, dh, [255; 4]);
        return;
    }
    let mut y = 0.0;
    while y < dh {
        let h = sh.min(dh - y);
        let mut x = 0.0;
        while x < dw {
            let w = sw.min(dw - x);
            blit(canvas, src, sx, sy, w, h, dx + x, dy + y, w, h, [255; 4]);
            x += sw;
        }
        y += sh;
    }
}

impl Ui {
    /// Match the selected layout to its file resolver. Own UI files live
    /// outside the mounted pack, which can still supply content pictures.
    pub fn from_active_layout(game_dir: &Path, gfx: GfxDb, loc: Loc) -> Self {
        let (root, own) = super::ui_source::active_root(game_dir);
        let mut ui = Self::new(&root, gfx, loc);
        ui.set_own_root(own);
        if own {
            ui.set_content_root(game_dir);
        }
        ui
    }

    pub fn new(game_dir: &Path, gfx: GfxDb, loc: Loc) -> Ui {
        Ui {
            game_dir: game_dir.to_owned(),
            own_root: false,
            content_root: None,
            art: None,
            original_ui_image_reads: 0,
            gfx,
            loc,
            textures: HashMap::new(),
            fonts: HashMap::new(),
            missing: Vec::new(),
            hidden: HashSet::new(),
            text_overrides: HashMap::new(),
            image_overrides: HashMap::new(),
            image_override_sizes: HashMap::new(),
            generated_override_sources: HashMap::new(),
            frame_overrides: HashMap::new(),
            pos_offsets: HashMap::new(),
            clickable: HashSet::new(),
            hits: Vec::new(),
            sound_bindings: HashMap::new(),
            labels: Vec::new(),
            transient_labels: HashSet::new(),
            control_states: HashMap::new(),
            window_content_bounds: HashMap::new(),
            parents: Vec::new(),
            hovered: None,
        }
    }

    /// Mark the root as our own UI directory (fonts and pictures are plain files there).
    pub fn set_own_root(&mut self, own: bool) {
        self.own_root = own;
    }

    /// Where game content pictures come from when the UI root does not hold them.
    pub fn set_content_root(&mut self, root: &Path) {
        self.content_root = Some(root.to_owned());
    }
    pub fn own_root(&self) -> bool {
        self.own_root
    }

    /// Original mode retains the legacy path and does not require an art directory.
    /// Configuration is atomic: a failed reload leaves the old resolver in place.
    pub fn configure_art(&mut self, mode: ArtMode, art_dir: &Path) -> Result<(), String> {
        let art = if mode == ArtMode::Original {
            None
        } else {
            let definitions = std::fs::read_to_string(art_dir.join("icons.pdx")).map_err(|e| format!("art/icons.pdx: {e}"))?;
            let mappings = std::fs::read_to_string(art_dir.join("icon-mappings.pdx")).map_err(|e| format!("art/icon-mappings.pdx: {e}"))?;
            let metadata =
                std::fs::read_to_string(art_dir.join("sprite-metadata.tsv")).map_err(|e| format!("art/sprite-metadata.tsv: {e}"))?;
            let combined = format!("{definitions}\n{mappings}");
            Some(Rc::new(RefCell::new(ArtResolver::new(mode, art_dir, &combined, &metadata)?)))
        };
        self.art = art;
        self.textures.clear();
        self.generated_override_sources.clear();
        Ok(())
    }

    #[cfg(feature = "gui")]
    pub fn art_mode(&self) -> ArtMode {
        self.art.as_ref().map_or(ArtMode::Original, |a| a.borrow().mode())
    }
    pub fn art_stats(&self) -> Option<Ref<'_, ArtStats>> {
        self.art.as_ref().map(|a| Ref::map(a.borrow(), |r| &r.stats))
    }
    #[cfg(feature = "gui")]
    pub fn art_mut(&self) -> Option<RefMut<'_, ArtResolver>> {
        self.art.as_ref().map(|a| a.borrow_mut())
    }
    /// Shared with frontend flags. Reconfiguration replaces this handle; consumers
    /// must replace theirs, clear frontend caches, and rebuild dependent atlases.
    pub fn art_handle(&self) -> Option<Rc<RefCell<ArtResolver>>> {
        self.art.clone()
    }
    #[cfg(feature = "gui")]
    pub fn clear_art_pixel_cache(&self) {
        if let Some(art) = &self.art {
            art.borrow_mut().clear_pixel_cache();
        }
    }
    #[cfg(feature = "gui")]
    pub fn clear_original_ui_pixel_cache(&mut self) {
        self.textures.clear();
    }
    pub fn original_ui_image_reads(&self) -> u64 {
        self.original_ui_image_reads
    }
    /// This answers whether the selected mode has a drawable result, not whether
    /// placeholder dimensions are known. Check art_stats for unknown dimensions.
    pub fn has_sprite(&self, name: &str) -> bool {
        !name.is_empty() && (self.art.is_some() || self.gfx.sprites.contains_key(name))
    }

    /// Direct UI pictures use their normalized path as a distinct semantic key.
    /// Font and map loaders call image::load independently and are unaffected.
    pub fn texture(&mut self, path: &str) -> Option<Rc<Image>> {
        if path.is_empty() {
            return None;
        }
        if let Some(art) = &self.art {
            let key = format!("image:{}", path.replace('\\', "/"));
            return art.borrow_mut().resolve(&key, "").map(|r| r.image);
        }
        self.original_texture(path)
    }

    /// Logical size may differ from bounded raster dimensions in art modes.
    #[cfg(feature = "gui")]
    pub fn texture_size(&mut self, path: &str) -> Option<(f32, f32)> {
        if let Some(art) = &self.art {
            let key = format!("image:{}", path.replace('\\', "/"));
            let result = art.borrow_mut().resolve(&key, "")?;
            return Some((result.metadata.width as f32, result.metadata.height as f32));
        }
        self.original_texture(path).map(|img| (img.width as f32, img.height as f32))
    }

    fn original_texture(&mut self, path: &str) -> Option<Rc<Image>> {
        if !self.textures.contains_key(path) {
            self.original_ui_image_reads += 1;
            let loaded = if self.own_root {
                image::load_unmounted(&self.game_dir, path)
                    .or_else(|e| self.content_root.as_ref().map_or(Err(e), |root| image::load(root, path)))
            } else {
                image::load(&self.game_dir, path)
            };
            let img = match loaded {
                Ok(i) => Some(Rc::new(i)),
                Err(e) => {
                    self.missing.push(e);
                    None
                }
            };
            self.textures.insert(path.to_owned(), img);
        }
        self.textures.get(path).and_then(|t| t.clone())
    }

    /// Identical geometry and pixels are returned to both sizing and drawing.
    pub fn resolve_sprite(&mut self, name: &str) -> Option<ResolvedSprite> {
        self.resolve_sprite_with_role(name, PlaceholderRole::Auto)
    }
    pub fn resolve_sprite_with_role(&mut self, name: &str, role: PlaceholderRole) -> Option<ResolvedSprite> {
        if name.is_empty() {
            return None;
        }
        if let Some(art) = &self.art {
            return art.borrow_mut().resolve_with_role(name, "", role);
        }
        let sprite = self.gfx.sprites.get(name)?.clone();
        let image = self.original_texture(&sprite.texture)?;
        Some(ResolvedSprite {
            metadata: Metadata { width: image.width, height: image.height, frames: sprite.frames, kind: sprite.kind },
            image,
            unknown_dimensions: false,
            generated: false,
        })
    }

    /// Assign one sprite frame as an image override while preserving its native
    /// logical size even when the art raster is bounded or is a multi-frame strip.
    pub fn set_sprite_image_override(&mut self, element: &str, name: &str, frame: u32) -> bool {
        super::usage_log::record("sprite", name, "attempted");
        let Some(sprite) = self.resolve_sprite(name) else {
            super::usage_log::record("sprite_missing", name, "missing");
            self.clear_image_override(element);
            return false;
        };
        let frames = sprite.metadata.frames;
        if frames == 0 || sprite.image.width < frames {
            super::usage_log::record("sprite_missing", name, "invalid frame strip");
            self.clear_image_override(element);
            return false;
        }
        let selected = frame.clamp(1, frames) - 1;
        let image = if frames == 1 {
            sprite.image.clone()
        } else {
            // Integer boundaries avoid overflow and guarantee source bounds even
            // when an original strip width is not divisible by its frame count.
            let x0 = aoww_types::cast::to_u32(u64::from(sprite.image.width) * u64::from(selected) / u64::from(frames));
            let x1 = aoww_types::cast::to_u32(u64::from(sprite.image.width) * u64::from(selected + 1) / u64::from(frames));
            if x1 <= x0 {
                super::usage_log::record("sprite_missing", name, "empty frame");
                self.clear_image_override(element);
                return false;
            }
            let width = x1 - x0;
            let mut result = Image::new(width, sprite.image.height);
            let dst_stride = width as usize * 4;
            let src_stride = sprite.image.width as usize * 4;
            for y in 0..sprite.image.height as usize {
                let src = y * src_stride + x0 as usize * 4;
                let dst = y * dst_stride;
                if let (Some(to), Some(from)) = (result.rgba.get_mut(dst..dst + dst_stride), sprite.image.rgba.get(src..src + dst_stride)) {
                    to.copy_from_slice(from);
                }
            }
            Rc::new(result)
        };
        let logical_size = sprite.metadata.logical_frame_size();
        self.generated_override_sources.remove(element);
        if sprite.generated {
            self.generated_override_sources.insert(element.to_owned(), (name.to_owned(), frame, Rc::downgrade(&image)));
        }
        self.image_overrides.insert(element.to_owned(), image);
        self.image_override_sizes.insert(element.to_owned(), logical_size);
        super::usage_log::record("sprite_resolved", name, if sprite.unknown_dimensions { "unknown_dimensions" } else { "success" });
        true
    }

    pub fn clear_image_override(&mut self, element: &str) {
        self.image_overrides.remove(element);
        self.image_override_sizes.remove(element);
        self.generated_override_sources.remove(element);
    }

    pub fn font(&mut self, name: &str) -> Option<Rc<Font>> {
        if !self.fonts.contains_key(name) {
            let font = self.gfx.fonts.get(name).and_then(|def| {
                let files = def.files_for(&self.loc.language).to_vec();
                match Font::load_in(&self.game_dir, &files, !self.own_root) {
                    Ok(f) => Some(Rc::new(f)),
                    Err(e) => {
                        self.missing.push(format!("font {name}: {e}"));
                        None
                    }
                }
            });
            self.fonts.insert(name.to_owned(), font);
        }
        self.fonts.get(name).and_then(|f| f.clone())
    }

    /// Native size of one frame of a sprite.
    pub fn sprite_size(&mut self, name: &str) -> Option<(f32, f32)> {
        let resolved = self.resolve_sprite(name)?;
        Some(resolved.metadata.logical_frame_size())
    }

    pub fn draw_sprite(&mut self, canvas: &mut Image, name: &str, frame: u32, r: Rect) {
        self.draw_sprite_with_role(canvas, name, frame, r, PlaceholderRole::Auto);
    }
    /// Captioned controls and decoration surfaces never contain generated letters.
    pub fn draw_surface_sprite(&mut self, canvas: &mut Image, name: &str, frame: u32, r: Rect) {
        self.draw_sprite_with_role(canvas, name, frame, r, PlaceholderRole::Surface);
    }
    pub fn draw_sprite_with_role(&mut self, canvas: &mut Image, name: &str, frame: u32, r: Rect, role: PlaceholderRole) {
        if name.is_empty() {
            return;
        }
        super::usage_log::record("sprite", name, "attempted");
        let resolved = if let Some(art) = &self.art {
            art.borrow_mut().resolve_for_height(name, "", role, Some(r.h))
        } else {
            self.resolve_sprite_with_role(name, role)
        };
        let Some(resolved) = resolved else {
            super::usage_log::record("sprite_missing", name, "missing");
            self.missing.push(format!("sprite {name}"));
            return;
        };
        super::usage_log::record("sprite_resolved", name, if resolved.unknown_dimensions { "unknown_dimensions" } else { "success" });
        let tex = resolved.image;
        let frames = resolved.metadata.frames;
        // Original data can have non-divisible strips; keep its previous fractional width.
        let fw = tex.width as f32 / frames as f32;
        let fx = fw * (frame.clamp(1, frames) - 1) as f32;
        let th = tex.height as f32;
        let white = [255; 4];
        match resolved.metadata.kind {
            SpriteKind::Cornered { border: (bx, by), tiled } if bx > 0 || by > 0 => {
                // Source edges retain their native pixel span; destination edges shrink
                // symmetrically when the target is smaller than the two borders.
                let logical_fw = resolved.metadata.width as f32 / frames as f32;
                let logical_h = resolved.metadata.height as f32;
                let (border_x, border_y) = ((bx as f32).min(logical_fw / 2.0), (by as f32).min(logical_h / 2.0));
                let (sx, sy) = (border_x * fw / logical_fw, border_y * th / logical_h);
                let (dx, dy) = (border_x.min(r.w.max(0.0) / 2.0), border_y.min(r.h.max(0.0) / 2.0));
                let xs = [
                    (fx, sx, r.x, dx),
                    (fx + sx, fw - 2.0 * sx, r.x + dx, (r.w - 2.0 * dx).max(0.0)),
                    (fx + fw - sx, sx, r.x + r.w - dx, dx),
                ];
                let ys = [(0.0, sy, r.y, dy), (sy, th - 2.0 * sy, r.y + dy, (r.h - 2.0 * dy).max(0.0)), (th - sy, sy, r.y + r.h - dy, dy)];
                for (j, &(y0, sh, y1, dh)) in ys.iter().enumerate() {
                    for (i, &(x0, sw, x1, dw)) in xs.iter().enumerate() {
                        if tiled && i == 1 && j == 1 {
                            tile(canvas, &tex, x0, y0, sw, sh, x1, y1, dw, dh);
                        } else {
                            blit(canvas, &tex, x0, y0, sw, sh, x1, y1, dw, dh, white);
                        }
                    }
                }
            }
            _ => blit(canvas, &tex, fx, 0.0, fw, th, r.x, r.y, r.w, r.h, white),
        }
    }

    #[cfg(feature = "gui")]
    pub fn clear_controls(&mut self) {
        self.hits.clear();
        self.sound_bindings.clear();
        self.labels.clear();
        self.transient_labels.clear();
        self.control_states.clear();
        self.window_content_bounds.clear();
    }

    /// Draws localised, markup-aware text inside `r`, wrapping at `r.w` if `wrap`.
    /// The game's own entries win; the engine's table covers the rest (`Loc::text`).
    pub fn draw_text(&mut self, canvas: &mut Image, font_name: &str, key: &str, r: Rect, align: TextAlign, wrap: bool) {
        self.draw_text_page(canvas, font_name, key, r, align, wrap, 0, usize::MAX);
    }
    /// Uses the identical markup and font wrap as draw_text; only selected full
    /// lines are painted. Returns total lines so event pagination cannot lose text.
    #[expect(clippy::too_many_arguments, reason = "Keep the existing text pagination API shared with the desktop renderer.")]
    pub fn draw_text_page(
        &mut self,
        canvas: &mut Image,
        font_name: &str,
        key: &str,
        r: Rect,
        align: TextAlign,
        wrap: bool,
        first: usize,
        limit: usize,
    ) -> usize {
        let text = self.loc.text(key);
        let def = self.gfx.fonts.get(font_name).cloned().unwrap_or_default();
        let Some(font) = self.font(font_name) else { return 0 };
        self.labels.push((text.clone(), r));
        let base_color = def.color;

        // Split into styled runs, dropping icons (`£name£`) and code calls (`[...]`).
        let mut glyphs: Vec<(char, [u8; 4])> = Vec::new();
        let mut color = base_color;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '§' => match chars.next() {
                    Some('!') | None => color = base_color,
                    Some(code) => {
                        color = def.text_colors.get(&code).map(|c| [c[0], c[1], c[2], 255]).unwrap_or(base_color);
                    }
                },
                '£' => {
                    while let Some(&n) = chars.peek() {
                        chars.next();
                        if n == '£' || n.is_whitespace() {
                            break;
                        }
                    }
                }
                _ => glyphs.push((c, color)),
            }
        }

        // Greedy line breaking: at spaces for Latin text, anywhere for CJK.
        let mut lines: Vec<Vec<(char, [u8; 4])>> = vec![Vec::new()];
        let mut width = 0i32;
        for (c, col) in glyphs {
            if c == '\n' {
                lines.push(Vec::new());
                width = 0;
                continue;
            }
            let adv = font.glyphs.get(&(c as u32)).map_or(0, |g| g.advance as i32);
            if wrap
                && width + adv > aoww_types::cast::f32_to_i32(r.w)
                && let Some(line) = lines.last_mut().filter(|line| !line.is_empty())
            {
                let cjk = (c as u32) >= 0x2E80;
                let split = if cjk { None } else { line.iter().rposition(|&(ch, _)| ch == ' ') };
                let carry: Vec<_> = match split {
                    Some(i) => line.drain(i..).skip(1).collect(),
                    None => Vec::new(),
                };
                width = carry.iter().map(|&(ch, _)| font.glyphs.get(&(ch as u32)).map_or(0, |g| g.advance as i32)).sum();
                lines.push(carry);
            }
            if let Some(line) = lines.last_mut() {
                line.push((c, col));
            }
            width += adv;
        }

        let line_h = font.line_height.max(1) as f32;
        let total = lines.len();
        if limit != usize::MAX {
            let visible = lines
                .iter()
                .skip(first)
                .take(limit)
                .map(|line| line.iter().map(|(ch, _)| *ch).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            if let Some(label) = self.labels.last_mut() {
                label.0 = visible;
            }
        }
        for (li, line) in lines.iter().skip(first).take(limit).enumerate() {
            let s: String = line.iter().map(|&(c, _)| c).collect();
            let natural = font.measure(&s) as f32;
            // A single line wider than its box is scaled down to fit (e.g. the
            // top bar's "civ/mil/dock" factories once they reach three digits),
            // instead of running into the neighbouring field.
            let scale = if !wrap && r.w > 0.0 && natural > r.w { r.w / natural } else { 1.0 };
            let w = natural * scale;
            let mut x = match align {
                TextAlign::Left => r.x,
                TextAlign::Centre => r.x + (r.w - w) / 2.0,
                TextAlign::Right => r.x + r.w - w,
            };
            let y = r.y + li as f32 * line_h + line_h * (1.0 - scale) / 2.0;
            for &(c, col) in line {
                let Some(g) = font.glyphs.get(&(c as u32)) else { continue };
                let Some(page) = font.pages.get(g.page as usize) else { continue };
                if g.w > 0 && g.h > 0 {
                    blit(
                        canvas,
                        page,
                        g.x as f32,
                        g.y as f32,
                        g.w as f32,
                        g.h as f32,
                        x + g.xoff as f32 * scale,
                        y + g.yoff as f32 * scale,
                        g.w as f32 * scale,
                        g.h as f32 * scale,
                        col,
                    );
                }
                x += g.advance as f32 * scale;
            }
        }
        total
    }

    /// Lays out and draws `e` inside `parent`.
    pub fn draw_element(&mut self, canvas: &mut Image, e: &Element, parent: Rect) {
        if self.hidden.contains(&e.name) {
            return;
        }
        let root_window = self.parents.is_empty();
        let (first_hit, first_label) = (self.hits.len(), self.labels.len());
        // An image override without a sprite (or with a missing one) keeps its own size.
        let image_size = self
            .image_overrides
            .get(&e.name)
            .map(|i| self.image_override_sizes.get(&e.name).copied().unwrap_or((i.width as f32, i.height as f32)));
        // Runtime flags/charts have no native sprite dimensions. A generated
        // fallback must not replace the real override's layout dimensions.
        let mut size_for = |name: &str| {
            self.resolve_sprite(name)
                .filter(|sprite| image_size.is_none() || !sprite.unknown_dimensions)
                .map(|sprite| sprite.metadata.logical_frame_size())
        };
        let sprite_size = e.sprite.as_deref().and_then(&mut size_for);
        let bg_size = e.background.as_deref().and_then(size_for);
        let native = sprite_size.or(bg_size).or(image_size).map(|(w, h)| (w * e.scale, h * e.scale));
        let text_box = e.max_width.zip(e.max_height);
        let (aw, ah) = native.or(text_box).unwrap_or((0.0, 0.0));
        // As in the game, a percentage or negative size of a container is
        // relative to the room left in the parent from the element's own
        // position ("100%%" fills to the parent's edge, "-4" stops 4 short).
        let fill = |len: Len, pos: Len, parent: f32, anchored: f32, auto: f32| -> f32 {
            let offset = if anchored == 0.0 { pos.resolve(parent, 0.0).max(0.0) } else { 0.0 };
            match len {
                Len::Percent(p) => (parent * p / 100.0 - offset).max(0.0),
                Len::Px(v) if v < 0.0 => (parent + v - offset).max(0.0),
                _ => len.resolve(parent, auto),
            }
        };
        let w = fill(e.size.0, e.pos.0, parent.w, e.orientation.0, aw);
        let h = fill(e.size.1, e.pos.1, parent.h, e.orientation.1, ah);
        let x = parent.x + e.orientation.0 * parent.w + e.pos.0.resolve(parent.w, 0.0) - e.origo.0 * w;
        let y = parent.y + e.orientation.1 * parent.h + e.pos.1.resolve(parent.h, 0.0) - e.origo.1 * h;
        let (x, y) = match self.pos_offsets.get(&e.name) {
            Some(&[dx, dy]) => (x + dx, y + dy),
            None => (x, y),
        };
        let r = Rect { x, y, w, h };

        let is_button = matches!(e.kind.as_str(), "buttontype" | "guibuttontype" | "checkboxtype");
        if (is_button || self.clickable.contains(&e.name)) && !e.name.is_empty() {
            self.hits.push(Hit { name: e.name.clone(), rect: r });
            self.sound_bindings.insert(e.name.clone(), (e.click_sound.clone(), e.hover_sound.clone()));
        }
        // Button sprites keep their hover state in the second frame.
        // Icon strips (map-mode buttons) get their frame from the caller instead.
        let hovered = is_button && self.hovered.as_deref() == Some(e.name.as_str());
        let frame = match self.frame_overrides.get(&e.name) {
            Some(&f) => f,
            None if hovered => e.frame + 1,
            None => e.frame,
        };

        // Resolve runtime/scoped captions before artwork. A source icon used
        // by another element can keep its label through an independent role.
        let scoped = self.parents.last().map(|p| format!("{p}/{}", e.name));
        let text =
            scoped.and_then(|k| self.text_overrides.get(&k)).or_else(|| self.text_overrides.get(&e.name)).or(e.text.as_ref()).cloned();
        let captioned = e.font.is_some() && text.as_ref().is_some_and(|t| !t.is_empty());
        let semantic_background = e.name.eq_ignore_ascii_case("background")
            || e.name.to_ascii_lowercase().split('_').any(|part| part == "bg" || part == "background");
        let surface = semantic_background || matches!(e.kind.as_str(), "containerwindowtype" | "windowtype") || (is_button && captioned);
        if let Some(bg) = &e.background {
            self.draw_surface_sprite(canvas, bg, 1, r);
        }
        if let Some(img) = self.image_overrides.get(&e.name).cloned() {
            let s = (r.w / img.width as f32).min(r.h / img.height as f32);
            let (w, h) = (img.width as f32 * s, img.height as f32 * s);
            if let Some((name, selected, _)) = self
                .generated_override_sources
                .get(&e.name)
                .filter(|(_, _, source)| source.upgrade().is_some_and(|source| Rc::ptr_eq(&source, &img)))
                .cloned()
            {
                let logical = self.image_override_sizes.get(&e.name).copied().unwrap_or((img.width as f32, img.height as f32));
                let fit = (r.w / logical.0).min(r.h / logical.1);
                let (w, h) = (logical.0 * fit, logical.1 * fit);
                self.draw_sprite_with_role(
                    canvas,
                    &name,
                    selected,
                    Rect { x: r.x + (r.w - w) / 2.0, y: r.y + (r.h - h) / 2.0, w, h },
                    if surface { PlaceholderRole::Surface } else { PlaceholderRole::Auto },
                );
            } else {
                draw_image(canvas, &img, Rect { x: r.x + (r.w - w) / 2.0, y: r.y + (r.h - h) / 2.0, w, h });
            }
        } else if let Some(s) = &e.sprite {
            self.draw_sprite_with_role(canvas, s, frame, r, if surface { PlaceholderRole::Surface } else { PlaceholderRole::Auto });
        }
        if let (Some(font), Some(text)) = (&e.font, &text)
            && !text.is_empty()
        {
            let line_h = self.font(font).map_or(12, |f| f.line_height) as f32;
            let tr = if is_button {
                Rect { x: r.x + e.text_offset.0, y: r.y + (r.h - line_h) / 2.0 + e.text_offset.1, w: r.w, h: line_h }
            } else {
                let (mw, mh) = (e.max_width.unwrap_or(r.w), e.max_height.unwrap_or(line_h));
                Rect { x: r.x + e.text_offset.0, y: r.y + e.text_offset.1, w: mw, h: mh }
            };
            let wrap = e.kind == "textboxtype" || (!is_button && tr.h > line_h * 1.5);
            self.draw_text(canvas, font, text, tr, e.align, wrap);
        }
        self.parents.push(e.name.clone());
        for child in &e.children {
            self.draw_element(canvas, child, r);
        }
        self.parents.pop();
        // Icon strips use frame overrides to choose the icon itself, so the
        // regular "next frame" hover image would show a different icon.
        // Outline their hit area instead to keep hover feedback visible.
        if hovered && self.frame_overrides.contains_key(&e.name) {
            let x0 = aoww_types::cast::f32_to_u32(r.x.max(0.0));
            let y0 = aoww_types::cast::f32_to_u32(r.y.max(0.0));
            let x1 = aoww_types::cast::f32_to_u32((r.x + r.w).min(canvas.width as f32));
            let y1 = aoww_types::cast::f32_to_u32((r.y + r.h).min(canvas.height as f32));
            if x1 > x0 && y1 > y0 {
                for x in x0..x1 {
                    for y in [y0, y1 - 1] {
                        canvas.set_at(((y * canvas.width + x) * 4) as usize, [210, 182, 110, 255]);
                    }
                }
                for y in y0..y1 {
                    for x in [x0, x1 - 1] {
                        canvas.set_at(((y * canvas.width + x) * 4) as usize, [210, 182, 110, 255]);
                    }
                }
            }
        }
        if root_window {
            let bounds = self
                .hits
                .get(first_hit..)
                .unwrap_or_default()
                .iter()
                .map(|hit| hit.rect)
                .chain(self.labels.get(first_label..).unwrap_or_default().iter().map(|(_, rect)| *rect))
                .filter(|r| r.x.is_finite() && r.y.is_finite() && r.w.is_finite() && r.h.is_finite() && r.w > 0.0 && r.h > 0.0)
                .fold(None::<Rect>, |bounds, r| {
                    Some(match bounds {
                        None => r,
                        Some(b) => {
                            let (x, y) = (b.x.min(r.x), b.y.min(r.y));
                            Rect { x, y, w: (b.x + b.w).max(r.x + r.w) - x, h: (b.y + b.h).max(r.y + r.h) - y }
                        }
                    })
                });
            if let Some(bounds) = bounds {
                self.window_content_bounds.insert(e.name.clone(), bounds);
            } else {
                self.window_content_bounds.remove(&e.name);
            }
        }
    }
}

#[cfg(test)]
#[path = "ui_unit_tests.rs"]
mod art_integration_tests;
