use super::{diplomacy_ui, logistics_ui, production_ui, war_ui};
use crate::assets::{self, gui::Element, image::Image, ui::Ui};
use crate::render::{MapMode, Snapshot};
use crate::sim::World;
use glam::Vec2;
use std::collections::HashMap;

/// Rename the entry button and its text override together.
pub(super) fn draw_context_entries(ui: &mut Ui, canvas: &mut Image, template: &assets::gui::Element, pos: Vec2, entries: &[(&str, &str)]) {
    for (i, (id, label)) in entries.iter().enumerate() {
        let key = format!("m{i}");
        let mut entry = keyed_entry(template, &key);
        if let Some(button) = find_mut_named(&mut entry, &format!("button_{key}")) {
            button.name = (*id).to_owned();
            ui.clickable.insert((*id).to_owned());
        }
        let label = ui.loc.text(label);
        ui.text_overrides.insert((*id).to_owned(), label);
        ui.draw_element(canvas, &entry, assets::ui::Rect { x: pos.x, y: pos.y + 27.0 * i as f32, w: 250.0, h: 25.0 });
    }
}

/// An alert icon under the top bar, as in `interface/alerts.gui`.
#[derive(Clone)]
pub struct Alert {
    /// Frame of `GFX_global_alert_icons` (1-based).
    pub(super) frame: u32,
    /// Pulses with the red glow (urgent).
    pub(super) red: bool,
    /// Stable identity of the alert's condition, for dismissing and restoring.
    pub(super) key: String,
    pub(super) tooltip: String,
    pub(super) panel: &'static str,
    /// Dismissed by the player: drawn dimmed at the end of the row.
    pub(super) dismissed: bool,
}

/// Whether a saved dismissal covers an alert key. Settings written before the
/// request kind joined the key hold `diplomacy_request_{from}`, which still
/// covers every `diplomacy_request_{from}_{kind}`.
pub(super) fn alert_key_matches(dismissed: &str, key: &str) -> bool {
    dismissed == key
        || (dismissed.starts_with("diplomacy_request_")
            && dismissed.matches('_').count() == 2
            && key.strip_prefix(dismissed).is_some_and(|rest| rest.starts_with('_')))
}

/// Alerts for conditions the simulation models, each shown with the game's
/// icon for a matching alert. `lost_30d`: provinces the player lost over the
/// last 30 days (negative = gained).
pub(super) fn alerts(player: u16, world: &World, snap: &Snapshot, lost_30d: i64, loc: &assets::loc::Loc) -> Vec<Alert> {
    use crate::view::app::AlertCondition;
    let mut out = Vec::new();
    for condition in crate::query::app::alerts(world, snap, player, lost_30d) {
        match condition {
            AlertCondition::Diplomacy { from, kind: kind_id, country_key, kind_key, days_left } => {
                let kind = loc.text(kind_key);
                let days = days_left.to_string();
                out.push(Alert {
                    frame: 14,
                    red: false,
                    key: format!("diplomacy_request_{}_{}", from, kind_id),
                    tooltip: loc.template("ENGINE_ALERT_DIPLOMACY", &[("COUNTRY", &country_key), ("KIND", &kind), ("DAYS", &days)]),
                    panel: diplomacy_ui::PANEL,
                    dismissed: false,
                });
            }
            AlertCondition::LosingWar { lost, wars } => {
                out.push(Alert {
                    frame: 13,
                    red: true,
                    key: "war_bad".into(),
                    tooltip: loc.template("ENGINE_ALERT_WAR_BAD", &[("LOST", &lost.to_string()), ("WARS", &wars.to_string())]),
                    panel: war_ui::PANEL,
                    dismissed: false,
                });
            }
            AlertCondition::War { wars } => {
                out.push(Alert {
                    frame: 12,
                    red: false,
                    key: "war".into(),
                    tooltip: loc.template("ENGINE_ALERT_WAR", &[("WARS", &wars.to_string())]),
                    panel: war_ui::PANEL,
                    dismissed: false,
                });
            }
            AlertCondition::Equipment { divisions, strength_percent } => {
                out.push(Alert {
                    frame: 42,
                    red: true,
                    key: "equipment".into(),
                    tooltip: loc.template(
                        "ENGINE_ALERT_EQUIPMENT",
                        &[("DIVS", &divisions.to_string()), ("STRENGTH", &strength_percent.to_string())],
                    ),
                    panel: production_ui::PANEL,
                    dismissed: false,
                });
            }
            AlertCondition::Supply { disconnected_hubs } => {
                out.push(Alert {
                    frame: 56,
                    red: true,
                    key: "supply".into(),
                    tooltip: loc.template("ENGINE_ALERT_SUPPLY", &[("CUT", &disconnected_hubs.to_string())]),
                    panel: logistics_ui::PANEL,
                    dismissed: false,
                });
            }
        }
    }
    out
}

/// Draws the alert icons from the vanilla `alerts.gui` window: one
/// `global_alerticon_window` per alert at `alerticon_startposition_extended`,
/// each `alerticon_offset` further right. Records `alert_N` click areas.
pub(super) fn draw_alerts(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, alerts: &[Alert]) {
    let px = |len: &assets::gui::Len| match len {
        assets::gui::Len::Px(v) => *v,
        _ => 0.0,
    };
    let (start_x, start_y) = windows.get("alerticon_startposition_extended").map(|e| (px(&e.pos.0), px(&e.pos.1))).unwrap_or((718.0, 38.0));
    let offset_x = windows.get("alerticon_offset").map(|e| px(&e.pos.0)).unwrap_or(48.0);
    let Some(win) = windows.get("global_alerticon_window") else { return };
    let (w, h) = ui.sprite_size("GFX_global_alert_icons").unwrap_or((43.0, 38.0));
    for (i, a) in alerts.iter().enumerate() {
        let key = format!("a{i}");
        let mut e = keyed_entry(win, &key);
        if let Some(icon) = find_mut_named(&mut e, &format!("icon_{key}")) {
            icon.name = format!("alert_{i}");
            icon.frame = a.frame;
        }
        // Only the glow the simulation warrants is drawn.
        if let Some(glow) = find_mut_named(&mut e, &format!("red_alert_glow_{key}")) {
            glow.sprite = (!a.dismissed && a.red).then(|| "GFX_red_alert_glow".to_owned());
        }
        if let Some(glow) = find_mut_named(&mut e, &format!("yellow_alert_glow_{key}")) {
            glow.sprite = None;
        }
        let r = assets::ui::Rect { x: start_x + offset_x * i as f32, y: start_y, w, h };
        ui.draw_element(canvas, &e, r);
        if a.dismissed {
            // A dismissed alert shows darkened, without its glow.
            let y0 = aoww_types::cast::f64_to_u32(f64::from(r.y.max(0.0)));
            let y1 = aoww_types::cast::f64_to_u32(f64::from((r.y + h).max(0.0))).min(canvas.height);
            let x0 = aoww_types::cast::f64_to_u32(f64::from(r.x.max(0.0)));
            let x1 = aoww_types::cast::f64_to_u32(f64::from((r.x + w).max(0.0))).min(canvas.width);
            for y in y0..y1 {
                for x in x0..x1 {
                    let o = (y as usize * canvas.width as usize + x as usize) * 4;
                    if let Some(px) = canvas.rgba.get_mut(o..o + 3) {
                        for ch in px {
                            *ch = aoww_types::cast::to_u8(*ch as u32 * 2 / 5);
                        }
                    }
                }
            }
        }
        if ui.hovered.as_deref() == Some(format!("alert_{i}").as_str()) {
            if a.dismissed {
                let tooltip = ui.loc.template("ENGINE_ALERT_DISMISSED", &[("DETAIL", &a.tooltip)]);
                draw_tooltip(ui, canvas, r.x, r.y + h + 4.0, &tooltip);
            } else {
                draw_tooltip(ui, canvas, r.x, r.y + h + 4.0, &a.tooltip);
            }
        }
    }
}

/// A tooltip with the game's own tiled mini-dialog background and font.
pub(crate) fn draw_tooltip(ui: &mut Ui, canvas: &mut Image, x: f32, y: f32, text: &str) {
    const FONT: &str = "hoi_16mbs";
    const BG: &str = "GFX_mini_tooltip";
    let Some(font) = ui.font(FONT) else { return };
    let max_w = 420.0;
    let line_h = font.line_height.max(1) as f32;
    let (tw, lines) = wrap_lines(&font, text, max_w);
    let (bw, bh) = (tw + 20.0, lines as f32 * line_h + 12.0);
    let x = x.min(canvas.width as f32 - bw - 4.0).max(0.0);
    let y = y.min(canvas.height as f32 - bh - 4.0).max(0.0);
    ui.draw_surface_sprite(canvas, BG, 1, assets::ui::Rect { x, y, w: bw, h: bh });
    let r = assets::ui::Rect { x: x + 10.0, y: y + 6.0, w: tw, h: bh };
    let first_label = ui.labels.len();
    ui.draw_text(canvas, FONT, text, r, assets::gui::TextAlign::Left, true);
    ui.transient_labels.extend(first_label..ui.labels.len());
}

/// Greedy line breaking like `Ui::draw_text` (spaces for Latin text, anywhere
/// for CJK): the widest line and the line count, so a background can be sized
/// before the text is drawn.
pub(super) fn wrap_lines(font: &crate::assets::font::Font, text: &str, max_w: f32) -> (f32, usize) {
    let mut width = 0i32;
    let mut widest = 0i32;
    let mut lines = 1usize;
    let mut last_space: Option<i32> = None;
    for c in text.chars() {
        if c == '\n' {
            widest = widest.max(width);
            lines += 1;
            width = 0;
            last_space = None;
            continue;
        }
        let adv = font.glyphs.get(&(c as u32)).map_or(0, |g| g.advance as i32);
        if width + adv > aoww_types::cast::f64_to_i32(f64::from(max_w)) && width > 0 {
            widest = widest.max(width);
            let cjk = (c as u32) >= 0x2E80;
            if !cjk && let Some(i) = last_space {
                width -= i + 1;
            } else {
                width = 0;
            }
            lines += 1;
            last_space = None;
        }
        if c == ' ' {
            last_space = Some(width);
        }
        width += adv;
    }
    (widest.max(width) as f32, lines)
}

pub(super) const MAPMODE_MENU: &[(MapMode, &str)] = &[
    (MapMode::Political, "政治"),
    (MapMode::Naval, "海軍"),
    (MapMode::Air, "空军"),
    (MapMode::Supply, "補給"),
    (MapMode::Terrain, "地形"),
    (MapMode::Resistance, "抵抗風險"),
    (MapMode::Compliance, "順從度"),
    (MapMode::Resources, "資源總量"),
    (MapMode::Infrastructure, "基礎設施"),
    (MapMode::Factions, "陣營"),
    (MapMode::Radar, "雷達覆蓋（灰：0%，綠：100%）"),
];

/// A copy of `e` whose named descendants are renamed with a key suffix, so
/// one template can be drawn many times with separate clicks and overrides.
pub(super) fn keyed_entry(e: &Element, key: &str) -> Element {
    let mut c = e.clone();
    if !c.name.is_empty() {
        c.name = format!("{}_{key}", c.name);
    }
    c.children = e.children.iter().map(|ch| keyed_entry(ch, key)).collect();
    c
}

pub(super) fn find_mut_named<'a>(e: &'a mut Element, name: &str) -> Option<&'a mut Element> {
    if e.name == name {
        return Some(e);
    }
    e.children.iter_mut().find_map(|c| find_mut_named(c, name))
}

/// Small interactive list beside the original map-mode toolbar.
pub(super) fn draw_toolbar_list(ui: &mut Ui, canvas: &mut Image, anchor: assets::ui::Rect, title: &str, entries: &[(String, String)]) {
    draw_toolbar_list_width(ui, canvas, anchor, title, entries, 248.0);
}

pub(super) fn draw_toolbar_list_width(
    ui: &mut Ui,
    canvas: &mut Image,
    anchor: assets::ui::Rect,
    title: &str,
    entries: &[(String, String)],
    width: f32,
) {
    let row_h = 25.0;
    let height = 34.0 + entries.len() as f32 * row_h;
    let x = (anchor.x - width - 6.0).clamp(0.0, (canvas.width as f32 - width).max(0.0));
    let y = anchor.y.clamp(0.0, (canvas.height as f32 - height).max(0.0));
    let x0 = aoww_types::cast::f64_to_u32(f64::from(x.max(0.0)));
    let y0 = aoww_types::cast::f64_to_u32(f64::from(y.max(0.0)));
    let x1 = aoww_types::cast::f64_to_u32(f64::from((x + width).max(0.0)));
    let y1 = aoww_types::cast::f64_to_u32(f64::from((y + height).max(0.0)));
    for py in y0..y1.min(canvas.height) {
        for px in x0..x1.min(canvas.width) {
            let edge = px == x0 || py == y0 || px + 1 == x1 || py + 1 == y1;
            let color = if edge { [140, 120, 80, 255] } else { [18, 20, 24, 245] };
            let offset = (py as usize * canvas.width as usize + px as usize) * 4;
            if let Some(slot) = canvas.rgba.get_mut(offset..offset + 4) {
                slot.copy_from_slice(&color);
            }
        }
    }
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        title,
        assets::ui::Rect { x: x + 10.0, y: y + 7.0, w: width - 20.0, h: 22.0 },
        assets::gui::TextAlign::Left,
        false,
    );
    for (i, (id, label)) in entries.iter().enumerate() {
        let rect = assets::ui::Rect { x: x + 5.0, y: y + 32.0 + i as f32 * row_h, w: width - 10.0, h: row_h };
        if ui.hovered.as_deref() == Some(id) {
            let ry0 = aoww_types::cast::f64_to_u32(f64::from(rect.y.max(0.0)));
            let ry1 = aoww_types::cast::f64_to_u32(f64::from((rect.y + rect.h).max(0.0))).min(canvas.height);
            let rx0 = aoww_types::cast::f64_to_u32(f64::from(rect.x.max(0.0)));
            let rx1 = aoww_types::cast::f64_to_u32(f64::from((rect.x + rect.w).max(0.0))).min(canvas.width);
            for py in ry0..ry1 {
                for px in rx0..rx1 {
                    let offset = (py as usize * canvas.width as usize + px as usize) * 4;
                    if let Some(slot) = canvas.rgba.get_mut(offset..offset + 4) {
                        slot.copy_from_slice(&[65, 60, 47, 255]);
                    }
                }
            }
        }
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            label,
            assets::ui::Rect { x: rect.x + 7.0, y: rect.y + 4.0, w: rect.w - 14.0, h: row_h - 4.0 },
            assets::gui::TextAlign::Left,
            false,
        );
        if !id.is_empty() {
            ui.hits.push(assets::ui::Hit { name: id.clone(), rect });
        }
    }
}

/// Where the minimap picture was drawn by the last compose.
pub(super) fn minimap_rect(ui: &Ui) -> Option<assets::ui::Rect> {
    ui.hits.iter().find(|h| h.name == MINIMAP).map(|h| h.rect)
}

pub(super) const MINIMAP: &str = "worldmap_bg";

/// Minimap camera-box decorations that are drawn by the engine instead.
pub(super) const HIDDEN_MINIMAP: &[&str] = &[
    "camera_quad_wrap",
    "camera_quad_wrap_top",
    "camera_quad_wrap_bottom",
    "camera_quad_left",
    "camera_quad_right",
    "camera_quad_top",
    "camera_quad_bottom",
    "circle",
    "handle",
];

/// The camera's view on the minimap: a light box; `v` is (x0, y0, x1, y1) as
/// fractions of the map (x may run past 0..1, the map wraps).
pub(super) fn draw_view_box(canvas: &mut Image, mm: assets::ui::Rect, v: [f32; 4]) {
    let (x0, x1) = (mm.x + v[0] * mm.w, mm.x + v[2] * mm.w);
    let (y0, y1) = (mm.y + v[1].clamp(0.0, 1.0) * mm.h, mm.y + v[3].clamp(0.0, 1.0) * mm.h);
    let mut put = |x: f32, y: f32| {
        // Wrap horizontally inside the minimap.
        let x = mm.x + (x - mm.x).rem_euclid(mm.w);
        let (xi, yi) = (aoww_types::cast::f64_to_i64(f64::from(x)), aoww_types::cast::f64_to_i64(f64::from(y)));
        if xi >= 0 && yi >= 0 && xi < i64::from(canvas.width) && yi < i64::from(canvas.height) {
            let o = (aoww_types::cast::to_usize(yi) * canvas.width as usize + aoww_types::cast::to_usize(xi)) * 4;
            if let Some(slot) = canvas.rgba.get_mut(o..o + 4) {
                slot.copy_from_slice(&[235, 230, 210, 255]);
            }
        }
    };
    let mut x = x0;
    while x <= x1 {
        put(x, y0);
        put(x, y1);
        x += 1.0;
    }
    let mut y = y0;
    while y <= y1 {
        put(x0, y);
        put(x1, y);
        y += 1.0;
    }
}
