//! Country names written across each country's territory, as on the game's
//! political map: set in the game's map font, following the country's long
//! axis along a gentle curve, letter-spaced to fill large countries.

use crate::assets::font::Font;
use crate::assets::image::Image;
use crate::map::MapData;
use crate::view::presentation::{CountryAppearance, LabelRegion};
use std::collections::HashSet;
use std::path::Path;

/// Pixel sampling step for the shape analysis (every 4th pixel each way).
const SAMPLE: usize = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlyphInstance {
    /// Glyph centre on the map (x may lie outside 0..width; the shader wraps it).
    pub center: [f32; 2],
    /// Half the glyph's width along the text direction, and half its height
    /// along "up" (north-ish), both in map pixels.
    pub axis_x: [f32; 2],
    pub axis_y: [f32; 2],
    /// Atlas rectangle, normalised (u0, v0, u1, v1).
    pub uv: [f32; 4],
}

pub struct Labels {
    pub font: Font,
    names: Vec<Vec<char>>,
    /// Sampled map pixels of each province.
    samples: Vec<Vec<(u16, u16)>>,
}

/// Runtime display names prefer cosmetic keys, then fall back to the real country.
pub fn country_name(loc: &crate::assets::loc::Loc, appearance: Option<&CountryAppearance>) -> String {
    let Some(appearance) = appearance else {
        return String::new();
    };
    for key in &appearance.name_keys {
        if loc.entries.contains_key(key) {
            return loc.resolve(key);
        }
    }
    loc.resolve(&appearance.original_tag)
}

pub fn live_country_names(loc: &crate::assets::loc::Loc, appearances: &[CountryAppearance]) -> Vec<String> {
    appearances.iter().map(|c| country_name(loc, Some(c))).collect()
}

impl Labels {
    pub fn new(
        game_dir: &Path,
        gfx: &crate::assets::gfx::GfxDb,
        language: &str,
        names: Vec<String>,
        map: &MapData,
    ) -> Result<Labels, String> {
        // Fonts are defined under the selected layout root, a plain directory for our own UI.
        let (font_root, own_font) = crate::assets::ui_source::active_root(game_dir);
        let names: Vec<Vec<char>> = names.into_iter().map(|n| n.chars().filter(|c| !c.is_control()).collect()).collect();
        let needed: HashSet<u32> = names.iter().flatten().map(|&c| c as u32).collect();
        let def = gfx.fonts.get("tahoma_60").ok_or("map font tahoma_60 not defined")?;
        // A language pack can name font files this installation does not carry
        // (this one's English pack asks for `Hoi4_mapfont_tahoma84_merged_0.dds`,
        // which no font here ships): try the language's files, then the font's
        // own, then every other defined font, instead of failing the whole frame.
        let mut tries: Vec<(&str, &[String])> = vec![("tahoma_60", def.files_for(language)), ("tahoma_60", &def.files)];
        tries.extend(gfx.fonts.iter().filter(|(n, _)| n.as_str() != "tahoma_60").map(|(n, d)| (n.as_str(), d.files.as_slice())));
        let mut font = None;
        let mut failures: Vec<String> = Vec::new();
        for (name, files) in tries {
            if files.is_empty() {
                continue;
            }
            match Font::load_subset(&font_root, files, &needed, !own_font) {
                Ok(f) => {
                    if font.is_none() {
                        font = Some(f);
                        if !failures.is_empty() {
                            eprintln!("warning: the {language} map font did not load ({}), using {name} instead", failures.join("; "));
                        }
                        break;
                    }
                }
                Err(e) => failures.push(format!("{name}: {e}")),
            }
        }
        let Some(mut font) = font else {
            return Err(format!("no usable map font: {}", failures.join("; ")));
        };
        // The original map font stores black ink on white in its colour channels (alpha only
        // holds a faint halo): move the ink coverage into alpha. Our fonts already keep it there.
        if !own_font && let Some(page) = font.pages.first_mut() {
            for px in page.rgba.as_chunks_mut::<4>().0 {
                let ink = if px[3] == 0 && px[0] == 0 { 0 } else { 255 - px[0] };
                px.copy_from_slice(&[255, 255, 255, ink]);
            }
        }
        let mut samples = vec![Vec::new(); map.num_provinces()];
        for y in (0..map.height).step_by(SAMPLE) {
            for x in (0..map.width).step_by(SAMPLE) {
                let Some(&p) = map.pixels.get(y * map.width + x) else { continue };
                if let Some(bucket) = samples.get_mut(p as usize) {
                    bucket.push((aoww_types::cast::to_u16(x), aoww_types::cast::to_u16(y)));
                }
            }
        }
        Ok(Labels { font, names, samples })
    }

    pub fn atlas(&self) -> &Image {
        static EMPTY: Image = Image { width: 0, height: 0, rgba: Vec::new() };
        self.font.pages.first().unwrap_or(&EMPTY)
    }

    /// Updates country display names in place when the loaded font already
    /// contains every needed glyph, avoiding a font reload and atlas upload.
    pub fn try_update_names(&mut self, names: Vec<String>) -> bool {
        let chars: Vec<Vec<char>> = names.into_iter().map(|n| n.chars().filter(|c| !c.is_control()).collect()).collect();
        if chars.iter().flatten().any(|&c| !self.font.glyphs.contains_key(&(c as u32))) {
            return false;
        }
        self.names = chars;
        true
    }

    /// Glyphs for every country's name: over the contiguous territory holding
    /// its capital, and over any other territory at least as large (colonies).
    pub fn layout(&self, map: &MapData, regions: &[LabelRegion]) -> Vec<GlyphInstance> {
        let mut out = Vec::new();
        for region in regions {
            let Some(name) = self.names.get(region.country).filter(|n| !n.is_empty()) else { continue };
            self.place(map, &region.provinces, name, &mut out);
        }
        out
    }

    fn place(&self, map: &MapData, provs: &[u32], name: &[char], out: &mut Vec<GlyphInstance>) {
        let w = map.width as f32;
        let pts: Vec<(f32, f32)> =
            provs.iter().flat_map(|&p| self.samples.get(p as usize).into_iter().flatten()).map(|&(x, y)| (x as f32, y as f32)).collect();
        if pts.len() < 6 {
            return;
        }
        // Circular mean of x (the map wraps), then unwrap every point around it.
        let (mut sx, mut cx) = (0.0f64, 0.0f64);
        for &(x, _) in &pts {
            let a = x as f64 / w as f64 * std::f64::consts::TAU;
            sx += a.sin();
            cx += a.cos();
        }
        let ref_x = aoww_types::cast::f64_to_f32(sx.atan2(cx).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * w as f64);
        let pts: Vec<(f32, f32)> = pts.into_iter().map(|(x, y)| (x + ((ref_x - x) / w).round() * w, y)).collect();

        // Principal axis.
        let m = pts.len() as f32;
        let (mx, my) = pts.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
        let (mx, my) = (mx / m, my / m);
        let (mut cxx, mut cyy, mut cxy) = (0.0f32, 0.0f32, 0.0f32);
        for &(x, y) in &pts {
            let (dx, dy) = (x - mx, y - my);
            cxx += dx * dx;
            cyy += dy * dy;
            cxy += dx * dy;
        }
        let (cxx, cyy, cxy) = (cxx / m, cyy / m, cxy / m);
        let tr = cxx + cyy;
        let disc = ((cxx - cyy) * (cxx - cyy) / 4.0 + cxy * cxy).sqrt();
        let (l1, l2) = (tr / 2.0 + disc, (tr / 2.0 - disc).max(1e-3));
        // Roundish countries get horizontal names, like in the game.
        let mut theta = 0.5 * (2.0 * cxy).atan2(cxx - cyy);
        if (l1 / l2).sqrt() < 1.35 {
            theta = 0.0;
        }
        let mut u = (theta.cos(), theta.sin());
        if u.0 < 0.0 {
            u = (-u.0, -u.1);
        }
        // Chinese (and other CJK) names on north-south countries are set
        // vertically, upright characters top to bottom, as the game does;
        // other text stays within ~70 degrees of horizontal to remain readable.
        let cjk = name.iter().all(|&c| c as u32 >= 0x2E80);
        let vertical = cjk && u.1.atan2(u.0).abs() > 0.8;
        if vertical {
            if u.1 < 0.0 {
                u = (-u.0, -u.1);
            }
        } else {
            let max_tilt = 1.22f32;
            let ang = u.1.atan2(u.0).clamp(-max_tilt, max_tilt);
            u = (ang.cos(), ang.sin());
        }
        let v = (-u.1, u.0);

        // Project, bin along the axis, and fit the centre line.
        let proj: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| ((x - mx) * u.0 + (y - my) * u.1, (x - mx) * v.0 + (y - my) * v.1)).collect();
        let mut ss: Vec<f32> = proj.iter().map(|p| p.0).collect();
        ss.sort_by(|a, b| a.total_cmp(b));
        let pct = |q: f32| ss.get(aoww_types::cast::f32_to_usize((ss.len() - 1) as f32 * q)).copied().unwrap_or(0.0);
        let (s_lo, s_hi) = (pct(0.04), pct(0.96));
        let len = s_hi - s_lo;
        if len < 4.0 {
            return;
        }
        const BINS: usize = 12;
        let mut lo = [f32::MAX; BINS];
        let mut hi = [f32::MIN; BINS];
        let mut cnt = [0u32; BINS];
        for &(s, t) in &proj {
            if s < s_lo || s > s_hi {
                continue;
            }
            let b = aoww_types::cast::f32_to_usize((s - s_lo) / len * BINS as f32).min(BINS - 1);
            if let (Some(l), Some(h), Some(c)) = (lo.get_mut(b), hi.get_mut(b), cnt.get_mut(b)) {
                *l = l.min(t);
                *h = h.max(t);
                *c += 1;
            }
        }
        // Least-squares quadratic t(s) = a + b s + c s^2 through the bin midpoints.
        let mut ata = [[0.0f64; 3]; 3];
        let mut atb = [0.0f64; 3];
        let mut thick = Vec::new();
        for (b, ((&l, &h), &c)) in lo.iter().zip(&hi).zip(&cnt).enumerate() {
            if c == 0 {
                continue;
            }
            let s = (s_lo + (b as f32 + 0.5) / BINS as f32 * len) as f64;
            let t = ((l + h) / 2.0) as f64;
            let wgt = c as f64;
            let row = [1.0, s, s * s];
            for (i, (ata_row, atb_i)) in ata.iter_mut().zip(&mut atb).enumerate() {
                let r_i = row.get(i).copied().unwrap_or(0.0);
                for (j, cell) in ata_row.iter_mut().enumerate() {
                    *cell += wgt * r_i * row.get(j).copied().unwrap_or(0.0);
                }
                *atb_i += wgt * r_i * t;
            }
            if (2..BINS - 2).contains(&b) {
                thick.push(h - l + SAMPLE as f32);
            }
        }
        let coef = solve3(ata, atb).unwrap_or([0.0; 3]);
        let (a, mut b1, mut c2) =
            (aoww_types::cast::f64_to_f32(coef[0]), aoww_types::cast::f64_to_f32(coef[1]), aoww_types::cast::f64_to_f32(coef[2]));
        // Limit the bend (sagitta at most 12% of the length) and the slope.
        let half = len / 2.0;
        let smid = (s_lo + s_hi) / 2.0;
        let sag = (c2 * half * half).abs();
        if sag > 0.12 * len {
            c2 *= 0.12 * len / sag;
        }
        b1 = b1.clamp(-0.4, 0.4);
        let curve = |s: f32| a + b1 * s + c2 * s * s;
        let slope = |s: f32| b1 + 2.0 * c2 * s;
        thick.sort_by(|a, b| a.total_cmp(b));
        let thick = thick.get(thick.len() / 2).copied().unwrap_or_else(|| (4.0 * l2.sqrt()).max(4.0));

        // Size: the text height is limited by the thickness, its length by the extent.
        let f = &self.font;
        let glyphs: Vec<_> = name.iter().filter_map(|&ch| f.glyphs.get(&(ch as u32)).map(|g| (ch, *g))).collect();
        if glyphs.is_empty() {
            return;
        }
        let natural: f32 = glyphs.iter().map(|(_, g)| g.advance as f32).sum();
        let (top, bottom) = glyphs
            .iter()
            .filter(|(_, g)| g.h > 0)
            .fold((f32::MAX, f32::MIN), |acc, (_, g)| (acc.0.min(g.yoff as f32), acc.1.max((g.yoff as i32 + g.h as i32) as f32)));
        if top >= bottom {
            return;
        }
        let ink_h = bottom - top;
        let target_len = 0.72 * len;
        // Short names in big countries get moderate letters, spread wide apart.
        let k = (0.6 * thick / ink_h).min(target_len / natural).min(0.2 * len / ink_h).min(200.0 / ink_h);
        if ink_h * k < 2.5 {
            return;
        }
        let n = glyphs.len();
        let spare = target_len - natural * k;
        let gap = if n > 1 && spare > 0.0 { (spare / (n - 1) as f32).min(2.5 * ink_h * k) } else { 0.0 };
        let total = natural * k + gap * (n.saturating_sub(1)) as f32;

        // Walk the curve by arc length from its middle.
        let point = |s: f32| {
            let t = curve(s);
            (mx + s * u.0 + t * v.0, my + s * u.1 + t * v.1)
        };
        let mut prev = (smid - half * 1.2, 0.0f32);
        let mut arc = vec![prev];
        let steps = 96;
        for i in 1..=steps {
            let s = smid - half * 1.2 + 2.4 * half * i as f32 / steps as f32;
            let (p0, p1) = (point(prev.0), point(s));
            let d = ((p1.0 - p0.0).powi(2) + (p1.1 - p0.1).powi(2)).sqrt();
            prev = (s, prev.1 + d);
            arc.push(prev);
        }
        let mid_arc = arc.get(steps / 2).map_or(0.0, |p| p.1);
        let s_at = |a: f32| -> f32 {
            let i = arc.partition_point(|&(_, l)| l < a).clamp(1, arc.len() - 1);
            let (Some(&(s0, l0)), Some(&(s1, l1))) = (arc.get(i - 1), arc.get(i)) else {
                return smid;
            };
            s0 + (s1 - s0) * ((a - l0) / (l1 - l0).max(1e-4)).clamp(0.0, 1.0)
        };
        let v_mid = (top + bottom) / 2.0;
        let Some(page) = f.pages.first() else {
            return;
        };
        let (aw, ah) = (page.width as f32, page.height as f32);
        let mut pen = mid_arc - total / 2.0;
        for (_, g) in glyphs {
            let adv = g.advance as f32 * k;
            if g.w > 0 && g.h > 0 && vertical {
                // Upright glyph centred on the curve.
                let (px, py) = point(s_at(pen + adv / 2.0));
                out.push(GlyphInstance {
                    center: [px, py],
                    axis_x: [g.w as f32 * k / 2.0, 0.0],
                    axis_y: [0.0, -(g.h as f32) * k / 2.0],
                    uv: [g.x as f32 / aw, g.y as f32 / ah, (g.x + g.w) as f32 / aw, (g.y + g.h) as f32 / ah],
                });
            } else if g.w > 0 && g.h > 0 {
                let s = s_at(pen + adv / 2.0);
                let (px, py) = point(s);
                let sl = slope(s);
                let tl = (1.0 + sl * sl).sqrt();
                let tan = ((u.0 + sl * v.0) / tl, (u.1 + sl * v.1) / tl);
                let up = (tan.1, -tan.0);
                let along = (g.xoff as f32 + g.w as f32 / 2.0 - g.advance as f32 / 2.0) * k;
                let down = (g.yoff as f32 + g.h as f32 / 2.0 - v_mid) * k;
                out.push(GlyphInstance {
                    center: [px + tan.0 * along - up.0 * down, py + tan.1 * along - up.1 * down],
                    axis_x: [tan.0 * g.w as f32 * k / 2.0, tan.1 * g.w as f32 * k / 2.0],
                    axis_y: [up.0 * g.h as f32 * k / 2.0, up.1 * g.h as f32 * k / 2.0],
                    uv: [g.x as f32 / aw, g.y as f32 / ah, (g.x + g.w) as f32 / aw, (g.y + g.h) as f32 / ah],
                });
            }
            pen += adv + gap;
        }
    }
}

fn solve3(mut m: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let piv = (col..3).max_by(|&i, &j| {
            let a = m.get(i).and_then(|r| r.get(col)).copied().unwrap_or(0.0).abs();
            let b_val = m.get(j).and_then(|r| r.get(col)).copied().unwrap_or(0.0).abs();
            a.total_cmp(&b_val)
        })?;
        if m.get(piv).and_then(|r| r.get(col)).copied().unwrap_or(0.0).abs() < 1e-9 {
            return None;
        }
        m.swap(col, piv);
        b.swap(col, piv);
        let col_row = *m.get(col)?;
        let b_col = *b.get(col)?;
        let pivot = *col_row.get(col)?;
        for (r, (row, b_r)) in m.iter_mut().zip(&mut b).enumerate() {
            if r != col {
                let f = row.get(col).copied().unwrap_or(0.0) / pivot;
                for (cell, &col_cell) in row.iter_mut().zip(&col_row).skip(col) {
                    *cell -= f * col_cell;
                }
                *b_r -= f * b_col;
            }
        }
    }
    Some([b[0] / m[0][0], b[1] / m[1][1], b[2] / m[2][2]])
}

#[cfg(test)]
#[path = "labels_cosmetic_tests.rs"]
mod cosmetic_tests;
