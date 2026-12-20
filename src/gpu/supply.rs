//! Supply overlay data: railway segments between supply-node positions, and
//! supply hub icons with their "supply / demand" labels, built from the game's
//! hub art (`interface/supply.gfx`, `GFX_on_map_supply_values_bg`) and font.

use super::units::DigitGlyph;
use crate::assets::image::Image;
use crate::assets::ui::{self, Rect, Ui};
use crate::map::MapData;
use crate::render::Snapshot;
use crate::sim::{NONE, RAIL_LAND, RAIL_NAVAL, RAIL_NONE};

/// One hub icon cell (`supply_hub_button_bg_strip_small` frames are 36x36).
pub const ICON: (u32, u32) = (36, 36);
pub const ICON_COLS: u32 = 12;
/// Atlas cells.
pub const HUB: u32 = 0;
pub const HUB_DISCONNECTED: u32 = 1;
pub const CAPITAL: u32 = 2;
/// Hub supplied by sea (network cut off from the capital but on the coast).
pub const HUB_NAVAL: u32 = 3;
/// Label glyphs: digits 0-9, then '.', then '/'.
pub const GLYPHS: usize = 12;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RailInstance {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub level: f32,
    /// 1 when both ends are supplied (by rail from the capital or by sea).
    pub connected: f32,
    /// Positive when any built level on this segment is currently damaged.
    pub damaged: f32,
    /// Positive when either endpoint is within the post-capture rail cooldown.
    pub conversion: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct IconInstance {
    pub pos: [f32; 2],
    pub cell: u32,
    /// Supply available at the hub and demanded around it, in tenths.
    pub supply: u32,
    pub demand: u32,
}

pub struct SupplyAtlas {
    pub image: Image,
    /// Label background rectangle in the atlas (x, y, w, h).
    pub label_bg: [f32; 4],
    pub glyphs: [DigitGlyph; GLYPHS],
}

/// Hub icons as the game draws them on the supply map: a round button for a
/// hub (hexagonal for the capital) with the supply crates, blue crates for a
/// hub supplied by sea, and a red cross over grey crates when cut off. A
/// second row holds the label background and the label font's glyphs.
pub fn build_atlas(ui: &mut Ui) -> SupplyAtlas {
    let (w, h) = (ICON.0 as f32, ICON.1 as f32);
    let (bw, bh) = ui.sprite_size("GFX_on_map_supply_values_bg").unwrap_or((52.0, 32.0));
    let font = ui.font("hoi_16mbs");
    let glyph_w: f32 =
        font.as_ref().map_or(0.0, |f| "0123456789./".chars().filter_map(|c| f.glyphs.get(&(c as u32))).map(|g| g.w as f32 + 2.0).sum());
    let width = (ICON.0 * ICON_COLS).max(aoww_types::cast::f32_to_u32((bw + 2.0 + glyph_w).ceil()));
    let row = ICON.1 as f32;
    let mut atlas = Image::new(width, ICON.1 + aoww_types::cast::f32_to_u32(bh.max(24.0).ceil()));
    let cell = |i: u32| Rect { x: i as f32 * w, y: 0.0, w, h };
    ui.draw_surface_sprite(&mut atlas, "GFX_supply_hub_button_bg_strip", 2, cell(HUB));
    ui.draw_sprite(&mut atlas, "GFX_supply_hub_icon_strip", 1, cell(HUB));
    ui.draw_surface_sprite(&mut atlas, "GFX_supply_hub_button_bg_strip", 2, cell(HUB_DISCONNECTED));
    ui.draw_sprite(&mut atlas, "GFX_supply_hub_icon_strip", 2, cell(HUB_DISCONNECTED));
    ui.draw_sprite(&mut atlas, "GFX_supply_hub_disconnected", 1, cell(HUB_DISCONNECTED));
    ui.draw_surface_sprite(&mut atlas, "GFX_supply_hub_button_bg_strip", 4, cell(CAPITAL));
    ui.draw_sprite(&mut atlas, "GFX_supply_hub_icon_strip", 1, cell(CAPITAL));
    ui.draw_surface_sprite(&mut atlas, "GFX_supply_hub_button_bg_strip", 2, cell(HUB_NAVAL));
    ui.draw_sprite(&mut atlas, "GFX_supply_hub_icon_strip", 3, cell(HUB_NAVAL));
    for level in 1u32..=2 {
        for base in [HUB, HUB_DISCONNECTED, CAPITAL, HUB_NAVAL] {
            let target = cell(base + level * 4);
            match base {
                HUB => {
                    ui.draw_surface_sprite(&mut atlas, "GFX_supply_hub_button_bg_strip", 2, target);
                    ui.draw_sprite(&mut atlas, "GFX_supply_hub_icon_strip", 1, target);
                }
                HUB_DISCONNECTED => {
                    ui.draw_surface_sprite(&mut atlas, "GFX_supply_hub_button_bg_strip", 2, target);
                    ui.draw_sprite(&mut atlas, "GFX_supply_hub_icon_strip", 2, target);
                    ui.draw_sprite(&mut atlas, "GFX_supply_hub_disconnected", 1, target);
                }
                CAPITAL => {
                    ui.draw_surface_sprite(&mut atlas, "GFX_supply_hub_button_bg_strip", 4, target);
                    ui.draw_sprite(&mut atlas, "GFX_supply_hub_icon_strip", 1, target);
                }
                HUB_NAVAL => {
                    ui.draw_surface_sprite(&mut atlas, "GFX_supply_hub_button_bg_strip", 2, target);
                    ui.draw_sprite(&mut atlas, "GFX_supply_hub_icon_strip", 3, target);
                }
                _ => unreachable!(),
            }
            // The vanilla strip has the horse, half-motorized and fully
            // motorized states in the same three frames.
            ui.draw_sprite(
                &mut atlas,
                "GFX_supply_hub_motorization_strip",
                level + 1,
                Rect { x: target.x + 21.0, y: target.y + 1.0, w: 14.0, h: 14.0 },
            );
        }
    }
    ui.draw_surface_sprite(&mut atlas, "GFX_on_map_supply_values_bg", 1, Rect { x: 0.0, y: row, w: bw, h: bh });

    let mut glyphs = [DigitGlyph::default(); GLYPHS];
    if let Some(f) = font {
        let mut pen = bw + 2.0;
        for (slot, ch) in glyphs.iter_mut().zip("0123456789./".chars()) {
            let Some(g) = f.glyphs.get(&(ch as u32)) else { continue };
            let Some(page) = f.pages.get(g.page as usize) else { continue };
            ui::draw_region(&mut atlas, page, g.x as f32, g.y as f32, g.w as f32, g.h as f32, pen, row);
            *slot = DigitGlyph {
                rect: [pen, row, g.w as f32, g.h as f32],
                metrics: [g.xoff as f32, g.yoff as f32, g.advance as f32, f.line_height as f32],
            };
            pen += g.w as f32 + 2.0;
        }
    }
    SupplyAtlas { image: atlas, label_bg: [0.0, row, bw, bh], glyphs }
}

/// Railway segments, each end unwrapped next to the other across the date line.
pub fn rails(map: &MapData, snap: &Snapshot, player: u16) -> Vec<RailInstance> {
    let w = map.width as f32;
    let connected = |p: u32| snap.rail_connected.get(p as usize).is_some_and(|&c| c != RAIL_NONE);
    let n = map.defs.len();
    if snap.railway_start.len() != n + 1
        || snap.railway_adj.len() != snap.railway_levels.len()
        || snap.railway_adj.len() != snap.railway_damage.len()
        || snap.railway_conversion_cooldown.len() != n
        || snap.railway_start.last().copied().unwrap_or(0) as usize != snap.railway_adj.len()
        || map.node_pos.len() < n
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    for u in 0..n {
        let (Some(&start), Some(&end)) = (snap.railway_start.get(u), snap.railway_start.get(u + 1)) else {
            return Vec::new();
        };
        let (start, end) = (start as usize, end as usize);
        if start > end {
            return Vec::new();
        }
        let (Some(adjacent), Some(levels), Some(damages)) =
            (snap.railway_adj.get(start..end), snap.railway_levels.get(start..end), snap.railway_damage.get(start..end))
        else {
            return Vec::new();
        };
        for ((&v, &level), &damage) in adjacent.iter().zip(levels).zip(damages) {
            let v = v as usize;
            if u >= v || v >= n || (level == 0 && damage == 0) {
                continue;
            }
            // This renderer has no optional fields for foreign damage, cooldown
            // or connectivity. Omit those segments until a guarded route view
            // supplies them, rather than serializing an unknown status as zero.
            if player == NONE || snap.controller.get(u).copied() != Some(player) || snap.controller.get(v).copied() != Some(player) {
                continue;
            }
            let (Some(&a), Some(&b)) = (map.node_pos.get(u), map.node_pos.get(v)) else {
                continue;
            };
            let mut b = b;
            b.0 += ((a.0 - b.0) / w).round() * w;
            out.push(RailInstance {
                a: [a.0, a.1],
                b: [b.0, b.1],
                level: level.saturating_add(damage) as f32,
                connected: (connected(aoww_types::cast::to_u32(u)) && connected(aoww_types::cast::to_u32(v))) as u32 as f32,
                damaged: (damage > 0) as u8 as f32,
                conversion: (snap.railway_conversion_cooldown.get(u).is_some_and(|&cooldown| cooldown > 0)
                    || snap.railway_conversion_cooldown.get(v).is_some_and(|&cooldown| cooldown > 0)) as u8
                    as f32,
            });
        }
    }
    out
}

/// Copies only geometry and fields admitted by the semantic foreign projection.
pub fn foreign_overlay(map: &MapData, rows: &[crate::query::client::ForeignSupplyIntel]) -> (Vec<RailInstance>, Vec<IconInstance>) {
    let mut rails = Vec::new();
    let mut hubs = Vec::new();
    let width = map.width as f32;
    for row in rows {
        for &(from, to, level, damage) in &row.railways {
            let Some(&(x, y)) = map.node_pos.get(from as usize) else {
                continue;
            };
            let Some(&(mut bx, by)) = map.node_pos.get(to as usize) else {
                continue;
            };
            bx += ((x - bx) / width).round() * width;
            rails.push(RailInstance {
                a: [x, y],
                b: [bx, by],
                level: level.map_or(1.0, |v| v as f32),
                connected: -1.0,
                damaged: damage.map_or(-1.0, |v| if v > 0 { 1.0 } else { 0.0 }),
                conversion: -1.0,
            });
        }
        for &(province, _level, capacity) in &row.hubs {
            let Some(&(x, y)) = map.node_pos.get(province as usize) else {
                continue;
            };
            hubs.push(IconInstance {
                pos: [x, y],
                cell: HUB,
                supply: capacity.map_or(u32::MAX, |v| aoww_types::cast::f32_to_u32((v.max(0.0) * 10.0).round().min(9999.0))),
                demand: u32::MAX,
            });
        }
    }
    (rails, hubs)
}

/// Compact legend for the supply-map railway overlay.
pub fn draw_rail_legend(ui: &mut Ui, canvas: &mut Image) {
    const FONT: &str = "hoi_16mbs";
    const BG: &str = "GFX_mini_tooltip";
    // compose_overlay has already drawn the actual native toolbar in logical
    // coordinates. Keep its buttons AND captions clear in every art/scale mode.
    // Standalone legend previews have no toolbar and retain their old baseline.
    let y = ui.window_content_bounds.get("topbar").map_or(62.0, |r| (r.y + r.h + 6.0).ceil());
    let (x, width) = (12.0, 244.0);
    let font = ui.font(FONT);
    let line_h = font.as_ref().map_or(16.0, |font| font.line_height.max(1) as f32);
    let row_h = line_h.max(15.0);
    let rows_y = y + 6.0 + line_h + 8.0;
    let help_y = rows_y + 4.0 * row_h + 6.0;
    let help = ui.loc.text("ENGINE_SUPPLY_MOTORIZATION_HELP");
    let help_lines = font.as_ref().map_or(1, |font| super::wrap_lines(font, &help, width - 20.0).1);
    let help_h = help_lines as f32 * line_h;
    let height = help_y + help_h + 8.0 - y;
    if (canvas.width as f32) < width + 16.0 || (canvas.height as f32) < y + height + 8.0 {
        return;
    }
    ui.draw_surface_sprite(canvas, BG, 1, Rect { x, y, w: width, h: height });
    ui.draw_text(
        canvas,
        FONT,
        "ENGINE_SUPPLY_LEGEND_TITLE",
        Rect { x: x + 10.0, y: y + 6.0, w: width - 20.0, h: line_h },
        crate::assets::gui::TextAlign::Left,
        false,
    );
    let rows = [
        ([26, 20, 17, 255], false, "ENGINE_SUPPLY_LEGEND_OPEN"),
        ([158, 31, 25, 255], false, "ENGINE_SUPPLY_LEGEND_DISCONNECTED"),
        ([250, 123, 18, 255], true, "ENGINE_SUPPLY_LEGEND_BOMBED"),
        ([91, 153, 240, 255], true, "ENGINE_SUPPLY_LEGEND_CONVERTING"),
    ];
    for (i, (color, dashed, label)) in rows.into_iter().enumerate() {
        let label_y = rows_y + i as f32 * row_h;
        let sy = aoww_types::cast::f32_to_u32(label_y + (line_h - 3.0).max(0.0) / 2.0);
        let x0 = aoww_types::cast::f32_to_u32(x);
        for sx in (x0 + 12..x0 + 36).step_by(6) {
            if !dashed || (sx - x0) % 12 < 6 {
                for py in sy..sy + 3 {
                    for px in sx..(sx + 6).min(canvas.width) {
                        if px < canvas.width && py < canvas.height {
                            let at = ((py * canvas.width + px) * 4) as usize;
                            canvas.set_at(at, color);
                        }
                    }
                }
            }
        }
        ui.draw_text(
            canvas,
            FONT,
            label,
            Rect { x: x + 45.0, y: label_y, w: width - 54.0, h: line_h },
            crate::assets::gui::TextAlign::Left,
            false,
        );
    }
    // Contextual help belongs to this mode, not the unrelated action/error notice.
    ui.draw_text(
        canvas,
        FONT,
        "ENGINE_SUPPLY_MOTORIZATION_HELP",
        Rect { x: x + 10.0, y: help_y, w: width - 20.0, h: help_h },
        crate::assets::gui::TextAlign::Left,
        true,
    );
}

/// Hub icons for hubs on held land, plus every capital. Each shows the supply
/// the hub's province can give and the demand of the controller's divisions
/// in its state, in tenths of supply points (an infantry division needs
/// about 10).
pub fn hubs(map: &MapData, snap: &Snapshot, prov_state: &[u32], player: u16) -> Vec<IconInstance> {
    let held = |p: u32| player != NONE && snap.controller.get(p as usize).copied() == Some(player);
    // Divisions per (state, controller) pair, keyed by state.
    let mut state_demand: std::collections::HashMap<(u32, u16), i32> = std::collections::HashMap::new();
    for (p, &need) in snap.supply_demand.iter().enumerate() {
        let s = prov_state.get(p).copied().unwrap_or(u32::MAX);
        if need > 0 && s != u32::MAX && held(aoww_types::cast::to_u32(p)) {
            *state_demand.entry((s, player)).or_default() += need;
        }
    }
    // Hundredths of supply points to tenths.
    let label = |p: u32| {
        let supply = aoww_types::cast::to_u32(snap.supply.get(p as usize).copied().unwrap_or(0).max(0) / 10);
        let s = prov_state.get(p as usize).copied().unwrap_or(u32::MAX);
        let demand = state_demand.get(&(s, snap.controller.get(p as usize).copied().unwrap_or(NONE))).copied().unwrap_or(0).max(0) / 10;
        (supply.min(9999), aoww_types::cast::to_u32(demand).min(9999))
    };
    let capitals: Vec<u32> = snap.capital.iter().copied().filter(|&p| p != u32::MAX && held(p)).collect();
    let mut out: Vec<IconInstance> = map
        .supply_nodes
        .iter()
        .filter(|&&(_, p)| held(p) && !capitals.contains(&p))
        .filter_map(|&(_, p)| {
            let &(x, y) = map.node_pos.get(p as usize)?;
            let mut cell = match snap.rail_connected.get(p as usize).copied().unwrap_or(RAIL_NONE) {
                RAIL_LAND => HUB,
                RAIL_NAVAL => HUB_NAVAL,
                _ => HUB_DISCONNECTED,
            };
            let level = if snap.hub_motorization_owner.get(p as usize).copied() == snap.controller.get(p as usize).copied() {
                snap.hub_motorization.get(p as usize).copied().unwrap_or(0).min(2)
            } else {
                0
            };
            cell += level as u32 * 4;
            let (supply, demand) = label(p);
            Some(IconInstance { pos: [x, y], cell, supply, demand })
        })
        .collect();
    out.extend(capitals.iter().filter_map(|&p| {
        let &(x, y) = map.node_pos.get(p as usize)?;
        let (supply, demand) = label(p);
        let level = if snap.hub_motorization_owner.get(p as usize).copied() == snap.controller.get(p as usize).copied() {
            snap.hub_motorization.get(p as usize).copied().unwrap_or(0).min(2)
        } else {
            0
        };
        Some(IconInstance { pos: [x, y], cell: CAPITAL + level as u32 * 4, supply, demand })
    }));
    // Back to front.
    out.sort_by(|a, b| a.pos[1].total_cmp(&b.pos[1]));
    out
}

#[cfg(test)]
#[path = "supply_unit_tests.rs"]
mod tests;
