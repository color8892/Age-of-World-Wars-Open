//! On-map unit counters: an atlas built from the game's own counter art, flags
//! and font, plus per-frame instances placed at the game's unit positions.

use crate::assets::image::{self, Image};
use crate::assets::ui::{self, Rect, Ui};
use crate::view::presentation::{CounterView, CountryAppearance};
use std::path::Path;
use std::rc::Rc;

/// One frame of `GFX_onmap_unit_counter`.
pub const CELL: (u32, u32) = (66, 27);
const COLS: u32 = 16;

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DigitGlyph {
    /// Glyph rectangle in the atlas (x, y, w, h), pixels.
    pub rect: [f32; 4],
    /// (x offset, y offset, advance, unused), pixels.
    pub metrics: [f32; 4],
}

pub struct CounterAtlas {
    pub image: Image,
    pub cols: u32,
    pub digits: [DigitGlyph; 11],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CounterInstance {
    /// World position of the counter's anchor (bottom centre).
    pub pos: [f32; 3],
    /// Atlas cell = country index.
    pub cell: u32,
    pub count: u32,
    /// 0..1
    pub strength: f32,
    pub org: f32,
    pub selected: u32,
    /// u32::MAX means no overlay; otherwise a shared transparent NATO cell.
    pub symbol_cell: u32,
}

/// The flag for the ruling ideology, else the plain tag flag, else any flag of the tag.
pub fn load_flag(game_dir: &Path, tag: &str, party: Option<&String>) -> Option<Image> {
    if let Some(p) = party
        && let Ok(img) = image::load(game_dir, &format!("gfx/flags/{tag}_{p}.tga"))
    {
        return Some(img);
    }
    if let Ok(img) = image::load(game_dir, &format!("gfx/flags/{tag}.tga")) {
        return Some(img);
    }
    let mut any: Vec<_> = std::fs::read_dir(game_dir.join("gfx/flags"))
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with(&format!("{tag}_")) && n.ends_with(".tga"))
        .collect();
    any.sort();
    image::load(game_dir, &format!("gfx/flags/{}", any.first()?)).ok()
}

/// How the counters are coloured: the game's own atlas tiles (each country's
/// flag) or a flat country colour. The vanilla panel has more modes (alliance,
/// ideology); these two are the ones this engine draws.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum CounterColor {
    #[default]
    Flag,
    Country,
}

pub fn load_country_flag(game_dir: &Path, appearance: &CountryAppearance) -> Option<Image> {
    appearance
        .flag_paths
        .iter()
        .find_map(|path| image::load(game_dir, path).ok())
        .or_else(|| load_flag(game_dir, &appearance.original_tag, Some(&appearance.party)))
}

/// UI and counter flags share the same resolver and original-mode fallback.
pub fn resolve_country_flag(ui: &Ui, game_dir: &Path, appearance: &CountryAppearance) -> Option<Rc<Image>> {
    if let Some(art) = ui.art_handle() {
        let image = art.borrow_mut().flag(&appearance.flag_cache_key, &appearance.flag_paths, appearance.ui_color, 82, 52);
        return image;
    }
    load_country_flag(game_dir, appearance).map(Rc::new)
}

pub fn build_atlas(ui: &mut Ui, game_dir: &Path, appearances: &[CountryAppearance], color: CounterColor) -> CounterAtlas {
    build_atlas_with_nato(ui, game_dir, appearances, color, false)
}

pub fn build_atlas_with_nato(
    ui: &mut Ui,
    game_dir: &Path,
    appearances: &[CountryAppearance],
    color: CounterColor,
    nato: bool,
) -> CounterAtlas {
    let n = aoww_types::cast::to_u32(appearances.len());
    let symbol_base = nato_symbol_base(appearances.len(), nato);
    let rows = n.div_ceil(COLS) + u32::from(symbol_base.is_some());
    let digit_row = rows * CELL.1;
    let mut atlas = Image::new(COLS * CELL.0, digit_row + 32);
    for (i, appearance) in appearances.iter().enumerate() {
        let country_color = appearance.ui_color;
        let (x, y) = ((aoww_types::cast::to_u32(i) % COLS * CELL.0) as f32, (aoww_types::cast::to_u32(i) / COLS * CELL.1) as f32);
        ui.draw_surface_sprite(&mut atlas, "GFX_onmap_unit_counter", 1, Rect { x, y, w: CELL.0 as f32, h: CELL.1 as f32 });
        let flag = match color {
            CounterColor::Flag => resolve_country_flag(ui, game_dir, appearance),
            CounterColor::Country => None,
        };
        match flag {
            Some(flag) => ui::draw_image(&mut atlas, &flag, Rect { x: x + 4.0, y: y + 4.0, w: 28.0, h: 18.0 }),
            None => {
                // No flag file (or country colours asked for): fill with the UI colour.
                super::ui_helpers::fill_rect(
                    &mut atlas,
                    Rect { x: x + 4.0, y: y + 4.0, w: 28.0, h: 18.0 },
                    [country_color[0], country_color[1], country_color[2], 255],
                );
            }
        }
    }
    if let Some(base) = symbol_base {
        for symbol in 0..5 {
            let cell = base + symbol;
            draw_nato_symbol(&mut atlas, (cell % COLS) * CELL.0, (cell / COLS) * CELL.1, symbol);
        }
    }
    let mut digits = [DigitGlyph::default(); 11];
    if let Some(font) = ui.font("Main_14") {
        let mut pen = 0.0;
        for (d, slot) in digits.iter_mut().enumerate() {
            let ch = if d == 10 { '?' as u32 } else { '0' as u32 + aoww_types::cast::to_u32(d) };
            let Some(g) = font.glyphs.get(&ch) else { continue };
            let Some(page) = font.pages.get(g.page as usize) else { continue };
            ui::draw_region(&mut atlas, page, g.x as f32, g.y as f32, g.w as f32, g.h as f32, pen, digit_row as f32);
            *slot = DigitGlyph {
                rect: [pen, digit_row as f32, g.w as f32, g.h as f32],
                metrics: [g.xoff as f32, g.yoff as f32, g.advance as f32, 0.0],
            };
            pen += g.w as f32 + 2.0;
        }
    }
    CounterAtlas { image: atlas, cols: COLS, digits }
}

pub use crate::query::presentation::unit_positions;

/// Counters for every province holding divisions, back to front, each placed on
/// the copy of the map nearest the camera (the map wraps horizontally). Other
/// countries' divisions under the fog of war (`flags` bit 0 clear) are hidden.
#[allow(clippy::too_many_arguments)]
pub fn instances(
    counters: &[CounterView],
    positions: &[[f32; 3]],
    map_width: f32,
    camera_x: f32,
    selected: &dyn Fn(usize) -> bool,
) -> Vec<CounterInstance> {
    instances_with_nato(counters, positions, map_width, camera_x, selected, 0, false)
}

pub fn nato_symbol_base(countries: usize, nato: bool) -> Option<u32> {
    let rows = u32::try_from(countries).ok()?.div_ceil(COLS);
    // At most one 1056x27 extra row (~112 KiB), within conservative 2048px
    // texture limits. No country x kind multiplication or per-frame upload.
    (nato && rows.checked_add(1)?.checked_mul(CELL.1)?.checked_add(32)? <= 2048).then_some(rows * COLS)
}
pub fn draw_nato_symbol(image: &mut Image, x: u32, y: u32, symbol: u32) {
    super::singleplayer_settings::nato_generic(image, x + 9, y + 8);
    let mut pixel = |px: u32, py: u32| {
        if x + px < image.width && y + py < image.height {
            let i = (((y + py) * image.width + x + px) * 4) as usize;
            if let Some(pixel) = image.rgba.get_mut(i..i + 4) {
                pixel.copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    };
    match symbol {
        1 | 4 => {
            for step in 0..8 {
                let xx = 10 + step * 2;
                pixel(xx, 9 + step);
                pixel(xx, 16 - step);
            }
            if symbol == 4 {
                for xx in [13, 23] {
                    pixel(xx, 20);
                    pixel(xx + 1, 20);
                }
            }
        }
        2 => {
            for yy in 9..17 {
                for xx in 11..27 {
                    let d = ((xx as f32 - 18.5) / 7.5).powi(2) + ((yy as f32 - 12.5) / 3.5).powi(2);
                    if (0.65..=1.35).contains(&d) {
                        pixel(xx, yy);
                    }
                }
            }
        }
        3 => {
            for step in 0..8 {
                pixel(10 + step * 2, 16 - step);
            }
        }
        _ => {}
    }
}
#[allow(clippy::too_many_arguments)]
pub fn instances_with_nato(
    counters: &[CounterView],
    positions: &[[f32; 3]],
    map_width: f32,
    camera_x: f32,
    selected: &dyn Fn(usize) -> bool,
    countries: usize,
    nato: bool,
) -> Vec<CounterInstance> {
    let symbol_base = nato_symbol_base(countries, nato);
    let mut out: Vec<CounterInstance> = counters
        .iter()
        .filter_map(|counter| {
            let p = counter.province;
            let &[x, y, z] = positions.get(p)?;
            let x = x + ((camera_x - x) / map_width).round() * map_width;
            Some(CounterInstance {
                pos: [x, y, z],
                cell: counter.country as u32,
                symbol_cell: symbol_base.map_or(u32::MAX, |base| base + counter.kind.map_or(0, |kind| kind as u32 + 1)),
                count: match &counter.count {
                    crate::intel_visibility::IntelCount::Exact(n) => aoww_types::cast::to_u32((*n).min(u32::MAX as u64 - 1)),
                    _ => u32::MAX,
                },
                strength: counter.strength.unwrap_or(-1.0),
                org: counter.org.unwrap_or(-1.0),
                selected: selected(p) as u32,
            })
        })
        .collect();
    out.sort_by(|a, b| a.pos[2].total_cmp(&b.pos[2]));
    out
}

#[cfg(test)]
#[path = "units_nato_tests.rs"]
mod nato_tests;
