//! Shared element traversal and hit registration; panel policy stays at callers.
use crate::assets::{
    gui::{Element, TextAlign},
    image::Image,
    ui::{Hit, Rect, Ui},
};

pub(super) fn find_mut<'a>(e: &'a mut Element, name: &str) -> Option<&'a mut Element> {
    if e.name == name {
        return Some(e);
    }
    e.children.iter_mut().find_map(|c| find_mut(c, name))
}

pub(super) fn layout_of(ui: &mut Ui, name: &str) -> Option<Rect> {
    let i = ui.hits.iter().position(|h| h.name == name)?;
    Some(ui.hits.remove(i).rect)
}

/// Clone a row, suffixing all named elements except each panel's hidden names.
pub(super) fn keyed(e: &Element, key: &str, hidden: &[&[&str]]) -> Element {
    let mut c = e.clone();
    if !c.name.is_empty() && !hidden.iter().any(|names| names.contains(&c.name.as_str())) {
        c.name = format!("{}_{key}", c.name);
    }
    c.children = e.children.iter().map(|child| keyed(child, key, hidden)).collect();
    c
}

pub(super) fn fill_rect(canvas: &mut Image, rect: Rect, color: [u8; 4]) {
    let x0 = aoww_types::cast::f64_to_u32(f64::from(rect.x.max(0.0))).min(canvas.width);
    let y0 = aoww_types::cast::f64_to_u32(f64::from(rect.y.max(0.0))).min(canvas.height);
    let x1 = aoww_types::cast::f64_to_u32(f64::from((rect.x + rect.w).max(0.0))).min(canvas.width);
    let y1 = aoww_types::cast::f64_to_u32(f64::from((rect.y + rect.h).max(0.0))).min(canvas.height);
    for y in y0..y1 {
        let row_start = (y as usize) * (canvas.width as usize) * 4;
        for x in x0..x1 {
            let offset = row_start + (x as usize) * 4;
            if let Some(pixel) = canvas.rgba.get_mut(offset..offset + 4) {
                pixel.copy_from_slice(&color);
            }
        }
    }
}

pub(super) fn m3_panel_frame(ui: &mut Ui, canvas: &mut Image, id: &str, title: &str, area: Rect) {
    fill_rect(canvas, Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 }, [15, 14, 11, 180]);
    fill_rect(canvas, area, [42, 39, 32, 255]);
    fill_rect(canvas, Rect { x: area.x, y: area.y, w: area.w, h: 52.0 }, [33, 31, 25, 255]);
    ui.hits.push(Hit { name: id.into(), rect: area });
    ui.draw_text(
        canvas,
        "hoi_24header",
        title,
        Rect { x: area.x + 24.0, y: area.y + 12.0, w: area.w - 48.0, h: 30.0 },
        TextAlign::Left,
        false,
    );
}

pub(super) fn m3_button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, rect: Rect, primary: bool, enabled: bool) {
    let hovered = enabled && ui.hovered.as_deref() == Some(id);
    let bg = if !enabled {
        [53, 50, 42, 255]
    } else if primary {
        if hovered { [242, 207, 134, 255] } else { [233, 193, 108, 255] }
    } else if hovered {
        [90, 86, 70, 255]
    } else {
        [74, 71, 57, 255]
    };
    fill_rect(canvas, rect, bg);
    ui.control_states.insert(id.into(), (rect, enabled, crate::automation::plain_text(label)));
    let font = if primary && enabled && ui.gfx.fonts.contains_key("m3_label_on_primary") { "m3_label_on_primary" } else { "hoi_16mbs" };
    ui.draw_text(
        canvas,
        font,
        label,
        Rect { x: rect.x + 8.0, y: rect.y + 6.0, w: (rect.w - 16.0).max(0.0), h: (rect.h - 10.0).max(0.0) },
        TextAlign::Centre,
        false,
    );
    if enabled {
        ui.hits.push(Hit { name: id.into(), rect });
    }
}

pub(super) fn button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect, enabled: bool) {
    ui.control_states.insert(id.into(), (r, enabled, crate::automation::plain_text(label)));
    ui.draw_surface_sprite(canvas, "GFX_main_lobby_button", if enabled && ui.hovered.as_deref() == Some(id) { 2 } else { 1 }, r);
    if !enabled {
        super::politics_ui::dim(canvas, r);
    }
    ui.draw_text(canvas, "hoi_16mbs", label, Rect { x: r.x + 7.0, y: r.y + 7.0, w: r.w - 14.0, h: r.h - 10.0 }, TextAlign::Left, false);
    if enabled {
        ui.hits.push(Hit { name: id.into(), rect: r });
    }
}

#[cfg(test)]
#[path = "ui_helpers_unit_tests.rs"]
mod tests;
