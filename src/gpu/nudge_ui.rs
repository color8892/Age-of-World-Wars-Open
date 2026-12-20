//! Nudge map tool opened from the main menu: inspect provinces and nudge unit anchor offsets.

use super::ui_helpers::{fill_rect, m3_button, m3_panel_frame};
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Rect, Ui},
};
use std::collections::BTreeMap;

pub struct NudgeUi {
    pub province: u32,
    pub offsets: BTreeMap<u32, (f32, f32)>,
    pub status: Option<String>,
}

impl Default for NudgeUi {
    fn default() -> Self {
        Self { province: 1, offsets: BTreeMap::new(), status: None }
    }
}

pub struct ProvinceInfo {
    pub id: u32,
    pub total_provinces: u32,
    pub state_name: String,
    pub centroid: (f32, f32),
    pub unit_anchor: (f32, f32),
    pub is_sea: bool,
    pub is_coastal: bool,
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &NudgeUi, info: &ProvinceInfo) {
    ui.clear_controls();
    let w = (canvas.width as f32 - 80.0).clamp(520.0, 760.0);
    let h = (canvas.height as f32 - 80.0).clamp(400.0, 520.0);
    let area = Rect { x: ((canvas.width as f32 - w) * 0.5).max(0.0), y: ((canvas.height as f32 - h) * 0.5).max(0.0), w, h };

    let title = ui.loc.text("M3_NUDGE_TITLE");
    m3_panel_frame(ui, canvas, "nudge_window", &title, area);

    let zh = ui.loc.language.contains("chinese");
    let card = Rect { x: area.x + 24.0, y: area.y + 68.0, w: area.w - 48.0, h: 164.0 };
    fill_rect(canvas, card, [53, 50, 42, 255]);

    let kind = if info.is_sea {
        if zh { "海域" } else { "Sea" }
    } else if info.is_coastal {
        if zh { "沿海陸地" } else { "Coastal Land" }
    } else if zh {
        "內陸"
    } else {
        "Inland"
    };
    let delta = state.offsets.get(&info.id).copied().unwrap_or((0.0, 0.0));
    let lines = [
        format!("{}: {} / {} ({})", if zh { "省份" } else { "Province" }, info.id, info.total_provinces.saturating_sub(1), kind),
        format!("{}: {}", if zh { "所屬州" } else { "State" }, info.state_name),
        format!("{}: ({:.1}, {:.1})", if zh { "質心座標" } else { "Centroid" }, info.centroid.0, info.centroid.1),
        format!(
            "{}: ({:.1}, {:.1})  [{:+.1}, {:+.1}]",
            if zh { "單位錨點" } else { "Unit Anchor" },
            info.unit_anchor.0,
            info.unit_anchor.1,
            delta.0,
            delta.1
        ),
        format!("{}: {}", if zh { "已修改省份數" } else { "Modified Provinces" }, state.offsets.len()),
    ];
    for (i, line) in lines.iter().enumerate() {
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            line,
            Rect { x: card.x + 16.0, y: card.y + 12.0 + i as f32 * 28.0, w: card.w - 32.0, h: 24.0 },
            TextAlign::Left,
            false,
        );
    }

    let nav_y = area.y + 248.0;
    let nav_buttons = [
        ("nudge_prev_100", "-100"),
        ("nudge_prev_10", "-10"),
        ("nudge_prev_1", "-1"),
        ("nudge_next_1", "+1"),
        ("nudge_next_10", "+10"),
        ("nudge_next_100", "+100"),
    ];
    let btn_w = (area.w - 48.0 - 5.0 * 10.0) / 6.0;
    for (i, (id, label)) in nav_buttons.iter().enumerate() {
        m3_button(ui, canvas, id, label, Rect { x: area.x + 24.0 + i as f32 * (btn_w + 10.0), y: nav_y, w: btn_w, h: 34.0 }, false, true);
    }

    let nudge_y = area.y + 298.0;
    let nudge_buttons = [
        ("nudge_dx_m5", "X -5"),
        ("nudge_dx_m1", "X -1"),
        ("nudge_dx_p1", "X +1"),
        ("nudge_dx_p5", "X +5"),
        ("nudge_dy_m5", "Y -5"),
        ("nudge_dy_m1", "Y -1"),
        ("nudge_dy_p1", "Y +1"),
        ("nudge_dy_p5", "Y +5"),
    ];
    let n_w = (area.w - 48.0 - 7.0 * 8.0) / 8.0;
    for (i, (id, label)) in nudge_buttons.iter().enumerate() {
        m3_button(ui, canvas, id, label, Rect { x: area.x + 24.0 + i as f32 * (n_w + 8.0), y: nudge_y, w: n_w, h: 34.0 }, false, true);
    }

    if let Some(status) = &state.status {
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            status,
            Rect { x: area.x + 24.0, y: area.y + 348.0, w: area.w - 48.0, h: 24.0 },
            TextAlign::Left,
            false,
        );
    }

    let footer_y = area.y + area.h - 52.0;
    let reset_label = if zh { "重置當前" } else { "Reset" };
    let apply_label = if zh { "記錄偏移" } else { "Record" };
    let close_label = ui.loc.text("ENGINE_CLOSE");
    m3_button(ui, canvas, "nudge_reset", reset_label, Rect { x: area.x + 24.0, y: footer_y, w: 120.0, h: 34.0 }, false, true);
    m3_button(ui, canvas, "nudge_apply", apply_label, Rect { x: area.x + 156.0, y: footer_y, w: 120.0, h: 34.0 }, false, true);
    m3_button(ui, canvas, "nudge_close", &close_label, Rect { x: area.x + area.w - 136.0, y: footer_y, w: 112.0, h: 34.0 }, true, true);
}

pub fn click(state: &mut NudgeUi, id: &str, max_province: u32, unit_pos: &mut [[f32; 3]]) -> bool {
    let max_p = max_province.max(1);
    let step_prov = |p: u32, delta: i32| -> u32 {
        let next = (p as i64 + delta as i64).clamp(1, max_p as i64);
        aoww_types::cast::to_u32(next)
    };
    let mut apply_delta = |dx: f32, dy: f32| {
        if let Some(pos) = unit_pos.get_mut(state.province as usize) {
            pos[0] += dx;
            pos[1] += dy;
            let entry = state.offsets.entry(state.province).or_insert((0.0, 0.0));
            entry.0 += dx;
            entry.1 += dy;
            state.status = Some(format!("Province {} -> ({:.1}, {:.1})", state.province, pos[0], pos[1]));
        }
    };
    match id {
        "nudge_prev_100" => state.province = step_prov(state.province, -100),
        "nudge_prev_10" => state.province = step_prov(state.province, -10),
        "nudge_prev_1" => state.province = step_prov(state.province, -1),
        "nudge_next_1" => state.province = step_prov(state.province, 1),
        "nudge_next_10" => state.province = step_prov(state.province, 10),
        "nudge_next_100" => state.province = step_prov(state.province, 100),
        "nudge_dx_m5" => apply_delta(-5.0, 0.0),
        "nudge_dx_m1" => apply_delta(-1.0, 0.0),
        "nudge_dx_p1" => apply_delta(1.0, 0.0),
        "nudge_dx_p5" => apply_delta(5.0, 0.0),
        "nudge_dy_m5" => apply_delta(0.0, -5.0),
        "nudge_dy_m1" => apply_delta(0.0, -1.0),
        "nudge_dy_p1" => apply_delta(0.0, 1.0),
        "nudge_dy_p5" => apply_delta(0.0, 5.0),
        "nudge_reset" => {
            if let Some((dx, dy)) = state.offsets.remove(&state.province)
                && let Some(pos) = unit_pos.get_mut(state.province as usize)
            {
                pos[0] -= dx;
                pos[1] -= dy;
            }
            state.status = Some(format!("Reset province {}", state.province));
        }
        "nudge_apply" => {
            let delta = state.offsets.get(&state.province).copied().unwrap_or((0.0, 0.0));
            state.status =
                Some(format!("Recorded #{} ({:+.1}, {:+.1}), total {} edited", state.province, delta.0, delta.1, state.offsets.len()));
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
#[path = "nudge_ui_unit_tests.rs"]
mod tests;
