use super::*;

pub(super) fn box_fill(canvas: &mut Image, r: Rect, color: [u8; 4]) {
    crate::gpu::ui_helpers::fill_rect(canvas, r, color);
}

pub(super) const PANEL_W: f32 = 550.0;
pub(super) const PANEL_H: f32 = 780.0;
pub(super) const INK: [u8; 4] = [22, 26, 24, 255];

pub(super) fn available_font<'a>(ui: &mut Ui, requested: &'a str) -> &'a str {
    if ui.font(requested).is_some() {
        return requested;
    }
    for fallback in ["hoi_16mbs", "hoi_18mbs", "hoi_18"] {
        if ui.font(fallback).is_some() {
            return fallback;
        }
    }
    requested
}
pub(super) fn body_text(ui: &mut Ui, canvas: &mut Image, text: &str, r: Rect) {
    let font = available_font(ui, "hoi_14mbs");
    ui.draw_text(canvas, font, text, r, TextAlign::Left, true);
}
pub(super) fn line(ui: &mut Ui, canvas: &mut Image, font: &str, text: &str, x: f32, y: f32, w: f32, align: TextAlign) {
    let font = available_font(ui, font);
    let h = ui.font(font).map_or(16, |f| f.line_height) as f32;
    ui.draw_text(canvas, font, text, Rect { x, y, w, h }, align, false);
}

pub(super) fn heading(ui: &mut Ui, canvas: &mut Image, key: &str, x: f32, y: f32, w: f32) {
    box_fill(canvas, Rect { x, y, w, h: 26.0 }, INK);
    line(ui, canvas, "hoi_18mbs", key, x + 10.0, y + 4.0, w - 20.0, TextAlign::Left);
}

/// A button in the game's lobby-button art; greyed out and inert when disabled.
pub(super) fn btn(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect, enabled: bool) {
    if !id.is_empty() {
        ui.control_states.insert(id.into(), (r, enabled, crate::automation::plain_text(label)));
    }
    let hovered = enabled && ui.hovered.as_deref() == Some(id);
    ui.draw_surface_sprite(canvas, "GFX_main_lobby_button", if hovered { 2 } else { 1 }, r);
    if !enabled {
        crate::gpu::politics_ui::dim(canvas, r);
    }
    let lh = ui.font("hoi_16mbs").map_or(16, |f| f.line_height) as f32;
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        label,
        Rect { x: r.x + 6.0, y: r.y + (r.h - lh) / 2.0, w: r.w - 12.0, h: lh },
        TextAlign::Centre,
        false,
    );
    if enabled && !id.is_empty() {
        ui.hits.push(Hit { name: id.to_owned(), rect: r });
    }
}

pub(super) fn bar(canvas: &mut Image, r: Rect, done: f32, color: [u8; 4]) {
    box_fill(canvas, r, [50, 54, 50, 255]);
    box_fill(canvas, Rect { w: r.w * done.clamp(0.0, 1.0), ..r }, color);
}
