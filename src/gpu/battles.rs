//! Battle overlay data: attack arrows and land-combat map icons built from the
//! game's `land_combat_mapicon` art (`interface/mapicons.gui`) and font.

use super::units::DigitGlyph;
use crate::assets::image::Image;
use crate::assets::ui::{self, Rect, Ui};
use crate::render::Snapshot;

/// Digits 0-9, then '%'.
pub const GLYPHS: usize = 11;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BattleInstance {
    /// Attacked province and the attacking one (map pixels, unwrapped next to `pos`).
    pub pos: [f32; 2],
    pub from: [f32; 2],
    /// Attack progress, percent.
    pub progress: u32,
    /// 0: others' battle, 1: the player attacks, 2: the player defends.
    pub side: u32,
}

pub struct BattleAtlas {
    pub image: Image,
    /// Combat icon and direction indicator rectangles (x, y, w, h).
    pub icon: [f32; 4],
    pub indicator: [f32; 4],
    pub glyphs: [DigitGlyph; GLYPHS],
}

/// The combat icon as the game layers it (bronze button, then the frame with
/// the progress box), the direction indicator, and the digits of `hoi_16mbs`.
pub fn build_atlas(ui: &mut Ui) -> BattleAtlas {
    let (bw, bh) = ui.sprite_size("GFX_mapicon_land_combat").unwrap_or((38.0, 37.0));
    let (fw, fh) = ui.sprite_size("GFX_mapicon_land_combat_frame").unwrap_or((38.0, 37.0));
    let (iw, ih) = ui.sprite_size("GFX_battle_indicator_direction").unwrap_or((70.0, 70.0));
    let (cw, ch) = (bw.max(fw), bh.max(fh));
    let font = ui.font("hoi_16mbs");
    let glyph_w: f32 =
        font.as_ref().map_or(0.0, |f| "0123456789%".chars().filter_map(|c| f.glyphs.get(&(c as u32))).map(|g| g.w as f32 + 2.0).sum());
    let width = aoww_types::cast::f32_to_u32((cw + iw + 2.0).max(glyph_w).ceil());
    let row = ch.max(ih) + 1.0;
    let mut atlas = Image::new(width, aoww_types::cast::f32_to_u32((row + 24.0).ceil()));
    let icon = Rect { x: 0.0, y: 0.0, w: cw, h: ch };
    ui.draw_sprite(&mut atlas, "GFX_mapicon_land_combat", 1, Rect { w: bw, h: bh, ..icon });
    ui.draw_surface_sprite(&mut atlas, "GFX_mapicon_land_combat_frame", 1, Rect { w: fw, h: fh, ..icon });
    let indicator = Rect { x: cw + 2.0, y: 0.0, w: iw, h: ih };
    ui.draw_sprite(&mut atlas, "GFX_battle_indicator_direction", 1, indicator);

    let mut glyphs = [DigitGlyph::default(); GLYPHS];
    if let Some(f) = font {
        let mut pen = 0.0;
        for (slot, c) in glyphs.iter_mut().zip("0123456789%".chars()) {
            let Some(g) = f.glyphs.get(&(c as u32)) else { continue };
            let Some(page) = f.pages.get(g.page as usize) else { continue };
            ui::draw_region(&mut atlas, page, g.x as f32, g.y as f32, g.w as f32, g.h as f32, pen, row);
            *slot = DigitGlyph {
                rect: [pen, row, g.w as f32, g.h as f32],
                metrics: [g.xoff as f32, g.yoff as f32, g.advance as f32, f.line_height as f32],
            };
            pen += g.w as f32 + 2.0;
        }
    }
    BattleAtlas {
        image: atlas,
        icon: [icon.x, icon.y, icon.w, icon.h],
        indicator: [indicator.x, indicator.y, indicator.w, indicator.h],
        glyphs,
    }
}

/// One instance per ongoing battle, placed at the provinces' unit positions.
/// Battles in the fog of war are left out unless the player is fighting them.
pub fn instances(snap: &Snapshot, positions: &[[f32; 3]], map_width: f32, flags: &[u32], player: u16) -> Vec<BattleInstance> {
    snap.battles
        .iter()
        .filter(|b| {
            let seen = flags.get(b.province as usize).is_none_or(|&f| f & 1 != 0);
            seen || b.attacker == player || b.defender == player
        })
        .filter_map(|b| {
            let &[x, _, z] = positions.get(b.province as usize)?;
            let &[fx, _, fz] = positions.get(b.from as usize)?;
            let fx = fx + ((x - fx) / map_width).round() * map_width;
            let side = if b.attacker == player {
                1
            } else if b.defender == player {
                2
            } else {
                0
            };
            Some(BattleInstance { pos: [x, z], from: [fx, fz], progress: (b.progress as u32 / 10).min(100), side })
        })
        .collect()
}
