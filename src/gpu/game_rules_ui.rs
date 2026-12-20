//! Native game-rule choices, without accepting arbitrary scripted rule values.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::Action;
#[derive(Default)]
pub struct RulesUi {
    pub page: usize,
    pub option_page: usize,
    pub selected: Option<usize>,
}
const ROWS: usize = 8;
fn button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect) {
    ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, r);
    ui.draw_text(canvas, "hoi_16mbs", label, r, TextAlign::Left, false);
    ui.hits.push(Hit { name: id.into(), rect: r });
}
pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &RulesUi, rows: &[(String, String, Vec<String>)]) {
    ui.hits.clear();
    let area = Rect { x: 20.0, y: 80.0, w: canvas.width as f32 - 40.0, h: canvas.height as f32 - 100.0 };
    super::ui_helpers::fill_rect(canvas, area, [27, 31, 28, 255]);
    ui.hits.push(Hit { name: "rules_window".into(), rect: area });
    ui.draw_surface_sprite(canvas, "GFX_minister_panel", 1, area);
    ui.draw_text(canvas, "hoi_18mbs", "ENGINE_RULES_TITLE", Rect { h: 35.0, ..area }, TextAlign::Centre, false);
    for (i, (id, selected, _)) in rows.iter().enumerate().skip(state.page * ROWS).take(ROWS) {
        let label = format!("{} · {}", ui.loc.resolve(id), ui.loc.resolve(selected));
        button(
            ui,
            canvas,
            &format!("rules_select_{i}"),
            &label,
            Rect { x: area.x + 10.0, y: area.y + 48.0 + (i % ROWS) as f32 * 42.0, w: area.w * 0.48, h: 35.0 },
        );
    }
    if let Some((_, selected, options)) = state.selected.and_then(|i| rows.get(i)) {
        for (i, option) in options.iter().enumerate().skip(state.option_page * ROWS).take(ROWS) {
            let label = format!("{}{}", if selected == option { "✓ " } else { "" }, ui.loc.resolve(option));
            button(
                ui,
                canvas,
                &format!("rules_option_{i}"),
                &label,
                Rect { x: area.x + area.w * 0.52, y: area.y + 48.0 + (i % ROWS) as f32 * 42.0, w: area.w * 0.46, h: 35.0 },
            );
        }
    }
    let y = area.y + area.h - 35.0;
    for (i, (id, label)) in [
        ("rules_prev", "ENGINE_SAVEDLG_PREV"),
        ("rules_next", "ENGINE_SAVEDLG_NEXT"),
        ("rules_options_prev", "ENGINE_SAVEDLG_PREV"),
        ("rules_options_next", "ENGINE_SAVEDLG_NEXT"),
        ("rules_close", "ENGINE_CLOSE"),
    ]
    .iter()
    .enumerate()
    {
        let label = ui.loc.text(label);
        button(ui, canvas, id, &label, Rect { x: area.x + 10.0 + i as f32 * 125.0, y, w: 115.0, h: 30.0 });
    }
}
pub fn click(state: &mut RulesUi, rows: &[(String, String, Vec<String>)], id: &str) -> Option<Action> {
    match id {
        "rules_prev" => state.page = state.page.saturating_sub(1),
        "rules_next" => state.page = (state.page + 1).min(rows.len().div_ceil(ROWS).saturating_sub(1)),
        "rules_options_prev" => state.option_page = state.option_page.saturating_sub(1),
        "rules_options_next" => {
            let len = state.selected.and_then(|i| rows.get(i)).map_or(0, |r| r.2.len());
            state.option_page = (state.option_page + 1).min(len.div_ceil(ROWS).saturating_sub(1));
        }
        _ => {
            if let Some(i) = id.strip_prefix("rules_select_").and_then(|v| v.parse::<usize>().ok()).filter(|i| *i < rows.len()) {
                state.selected = Some(i);
                state.option_page = 0;
            } else if let Some(i) = id.strip_prefix("rules_option_").and_then(|v| v.parse::<usize>().ok()) {
                let (rule, _, options) = rows.get(state.selected?)?;
                return options.get(i).map(|option| Action::GameRuleSet { rule: rule.clone(), option: option.clone() });
            }
        }
    }
    None
}
#[cfg(test)]
#[path = "game_rules_ui_unit_tests.rs"]
mod tests;
