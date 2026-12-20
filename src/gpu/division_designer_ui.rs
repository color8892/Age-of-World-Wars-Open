//! A playable subset of the original division designer. The original window
//! supplies its frame and buttons; the battalion controls reflect the types
//! currently represented by the simulation.

use crate::assets::gui::{Element, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
pub use crate::query::designers::DivisionDesignerQueries as DesignerData;
use crate::query::designers::{self, SUPPORT_NAMES};
use crate::sim::DivisionTemplate;
#[cfg(test)]
use crate::units_data::UnitData;

pub const PANEL: &str = "countrydivisiondesignerview";

pub fn refit_lines(preview: &designers::DivisionRefitPreview, chinese: bool) -> [String; 3] {
    if chinese {
        [
            format!("改編 {} 師：待補 {} 人 · 退回 {} 人", preview.divisions, preview.personnel_shortage, preview.manpower_returned),
            format!("兵種經驗保留 {:.1}%；實際新兵補入另行稀釋", preview.experience_retention * 100.0),
            format!("重置 {} 項訓練人力預約；相容裝備保留，缺貨待補", preview.training_reservations_reset),
        ]
    } else {
        [
            format!(
                "Refit {} divisions: {} men missing / {} returned",
                preview.divisions, preview.personnel_shortage, preview.manpower_returned
            ),
            format!("Type XP retained {:.1}%; recruits dilute XP on arrival", preview.experience_retention * 100.0),
            format!("{} training reservations reset; compatible gear stays", preview.training_reservations_reset),
        ]
    }
}

/// Elements for what the engine does not have: the per-equipment rows with
/// their reinforcement checkboxes, the equipment-tag picker, the image picker,
/// the 3D model viewport and its "use default model" checkbox, and the
/// equipment-category filter. `div_templ_symbol_button` is not here: the
/// engine keeps the window's own division symbol (see `DISPLAY_ONLY`).
const HIDDEN: &[&str] = &[
    "is_allowed_button",
    "niche_button",
    "division_equipment_btn",
    "best_match_button",
    "toggle_model_selector_button",
    "reset_equipment_categories_filter_button",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

#[derive(Clone)]
pub struct DesignerUi {
    pub source: Option<u8>,
    pub draft: DivisionTemplate,
    pub editing_name: bool,
    pub return_panel: &'static str,
    pub line_cell: Option<usize>,
    pub equipment_view: bool,
    pub equipment_page: usize,
    pub line_page: usize,
    pub support_page: usize,
    pub models: Option<super::template_equipment_ui::PolicyUi>,
}

impl DesignerUi {
    pub fn new(source: Option<u8>, template: DivisionTemplate, return_panel: &'static str) -> Self {
        Self {
            source,
            draft: template,
            editing_name: false,
            return_panel,
            line_cell: None,
            equipment_view: false,
            equipment_page: 0,
            line_page: 0,
            support_page: 0,
            models: None,
        }
    }

    pub fn reset(&mut self, original: Option<&DivisionTemplate>) {
        self.draft = designers::division_reset(original);
        self.editing_name = false;
        self.line_cell = None;
        self.equipment_page = 0;
        self.line_page = 0;
        self.support_page = 0;
        self.models = None;
    }
    #[cfg(test)]
    pub fn line_grid(&self, units: &UnitData) -> Result<DivisionTemplate, String> {
        designers::division_grid(&self.draft, units)
    }
    #[cfg(test)]
    pub fn line_candidate(
        &self,
        code: usize,
        units: &UnitData,
        templates: &[DivisionTemplate],
        tech: &crate::tech::TechData,
        researched: &[bool],
    ) -> Result<DivisionTemplate, &'static str> {
        designers::division_line_candidate(&self.draft, self.source, self.line_cell, code, units, templates, tech, researched)
    }
    #[cfg(test)]
    pub fn choose_line(
        &mut self,
        code: usize,
        units: &UnitData,
        templates: &[DivisionTemplate],
        tech: &crate::tech::TechData,
        researched: &[bool],
    ) -> Result<(), &'static str> {
        self.draft = self.line_candidate(code, units, templates, tech, researched)?;
        self.line_cell = None;
        Ok(())
    }
    pub fn choose_line_from(&mut self, code: usize, queries: &designers::DivisionSnapshotQueries<'_>) -> Result<(), &'static str> {
        self.draft = queries.line_candidate(&self.draft, self.source, self.line_cell, code)?;
        self.line_cell = None;
        Ok(())
    }
    #[cfg(test)]
    pub fn equipment_needs(&self, units: &UnitData) -> Vec<(String, i64)> {
        designers::division_equipment_needs(&self.draft, units)
    }
    pub fn adjust(&mut self, index: usize, delta: i8) {
        designers::division_adjust(&mut self.draft, index, delta);
    }
    #[cfg(test)]
    pub fn support_enabled(&self, index: usize) -> bool {
        designers::division_support_enabled(&self.draft, index)
    }
    #[cfg(test)]
    pub fn support_unlocked(
        &self,
        index: usize,
        templates: &[DivisionTemplate],
        tech: &crate::tech::TechData,
        researched: &[bool],
    ) -> bool {
        designers::division_support_unlocked(self.source, index, templates, tech, researched)
    }
    pub fn toggle_support(&mut self, index: usize) -> bool {
        designers::division_toggle_support(&mut self.draft, index)
    }
    pub fn valid(&self) -> bool {
        designers::division_valid(&self.draft)
    }
    pub fn set_priority(&mut self, index: u8) {
        designers::division_set_priority(&mut self.draft, index);
    }
    pub fn toggle_foreign_equipment(&mut self) {
        designers::division_toggle_foreign_equipment(&mut self.draft);
    }
}

/// Keep only the original artwork and controls that have engine actions.
pub fn window(original: &Element) -> Element {
    let mut win = original.clone();
    win.children.retain(|c| {
        matches!(c.name.as_str(), "Background" | "division_title" | "close_button" | "save_button" | "reset_button" | "duplicate_button")
    });
    win
}

pub(super) fn fill(canvas: &mut Image, rect: Rect, color: [u8; 4]) {
    super::ui_helpers::fill_rect(canvas, rect, color);
}

pub(super) fn button(ui: &mut Ui, canvas: &mut Image, name: String, label: &str, rect: Rect) {
    let hovered = ui.hovered.as_deref() == Some(&name);
    fill(canvas, rect, if hovered { [85, 75, 53, 255] } else { [48, 43, 34, 255] });
    ui.draw_text(canvas, "hoi_18mbs", label, rect, TextAlign::Centre, false);
    ui.hits.push(Hit { name, rect });
}

const LINE_LABELS: [&str; 23] = [
    "+",
    "ENGINE_LINE_INF",
    "ENGINE_LINE_CAV",
    "ENGINE_LINE_ART",
    "ENGINE_LINE_MOT",
    "ENGINE_LINE_LT",
    "ENGINE_LINE_MT",
    "ENGINE_LINE_HT",
    "ENGINE_LINE_LSP",
    "ENGINE_LINE_MSP",
    "ENGINE_LINE_HSP",
    "ENGINE_LINE_LTD",
    "ENGINE_LINE_MTD",
    "ENGINE_LINE_HTD",
    "ENGINE_LINE_MAR",
    "ENGINE_LINE_CMD",
    "ENGINE_LINE_MTN",
    "ENGINE_LINE_RAN",
    "ENGINE_LINE_PAR",
    "ENGINE_LINE_BIC",
    "ENGINE_LINE_IRR",
    "ENGINE_LINE_MIL",
    "ENGINE_LINE_PEN",
];

fn line_label(ui: &Ui, code: usize) -> String {
    ui.loc.text(LINE_LABELS.get(code).copied().unwrap_or_else(|| DivisionTemplate::LINE_NAMES.get(code).copied().unwrap_or("+"))).to_owned()
}

#[allow(clippy::too_many_arguments)]
fn draw_line_panel(ui: &mut Ui, canvas: &mut Image, state: &DesignerUi, data: &DesignerData<'_>, x: f32, y: f32) {
    fill(canvas, Rect { x: x + 65.0, y: y + 175.0, w: 455.0, h: 430.0 }, [29, 31, 30, 245]);
    button(ui, canvas, "designer_tab_line".into(), "ENGINE_DESIGNER_LINE_TAB", Rect { x: x + 70.0, y: y + 178.0, w: 140.0, h: 28.0 });
    button(
        ui,
        canvas,
        "designer_tab_equipment".into(),
        "ENGINE_DESIGNER_EQUIPMENT_TAB",
        Rect { x: x + 220.0, y: y + 178.0, w: 140.0, h: 28.0 },
    );
    button(ui, canvas, "designer_models_open".into(), "ENGINE_MODEL_TAB", Rect { x: x + 370.0, y: y + 178.0, w: 140.0, h: 28.0 });
    if state.equipment_view {
        let needs = data.equipment_needs(&state.draft);
        let pages = needs.len().div_ceil(14).max(1);
        let page = state.equipment_page.min(pages - 1);
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            "ENGINE_DESIGNER_FULL_REQUIREMENTS",
            Rect { x: x + 78.0, y: y + 214.0, w: 420.0, h: 28.0 },
            TextAlign::Left,
            false,
        );
        for (row, (name, count)) in needs.iter().skip(page * 14).take(14).enumerate() {
            let yy = y + 250.0 + row as f32 * 21.0;
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                &ui.loc.text(name).to_owned(),
                Rect { x: x + 78.0, y: yy, w: 335.0, h: 21.0 },
                TextAlign::Left,
                false,
            );
            ui.draw_text(canvas, "hoi_16mbs", &count.to_string(), Rect { x: x + 420.0, y: yy, w: 78.0, h: 21.0 }, TextAlign::Right, false);
        }
        if page > 0 {
            button(
                ui,
                canvas,
                "designer_equipment_prev".into(),
                "ENGINE_SAVEDLG_PREV",
                Rect { x: x + 78.0, y: y + 562.0, w: 125.0, h: 27.0 },
            );
        }
        if page + 1 < pages {
            button(
                ui,
                canvas,
                "designer_equipment_next".into(),
                "ENGINE_SAVEDLG_NEXT",
                Rect { x: x + 368.0, y: y + 562.0, w: 125.0, h: 27.0 },
            );
        }
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &format!("{} / {pages}", page + 1),
            Rect { x: x + 212.0, y: y + 562.0, w: 140.0, h: 27.0 },
            TextAlign::Centre,
            false,
        );
        return;
    }
    if let Some(cell) = state.line_cell {
        let title =
            ui.loc.template("ENGINE_DESIGNER_CELL_TITLE", &[("COL", &(cell / 5 + 1).to_string()), ("ROW", &(cell % 5 + 1).to_string())]);
        ui.draw_text(canvas, "hoi_18mbs", &title, Rect { x: x + 78.0, y: y + 214.0, w: 420.0, h: 25.0 }, TextAlign::Left, false);
        for (i, code) in (1..DivisionTemplate::LINE_NAMES.len()).skip(state.line_page * 22).take(22).enumerate() {
            let rect = Rect { x: x + 75.0 + (i % 2) as f32 * 218.0, y: y + 246.0 + (i / 2) as f32 * 26.0, w: 210.0, h: 23.0 };
            let name = line_label(ui, code);
            let available = data.line_candidate(&state.draft, state.source, state.line_cell, code);
            let label = match available {
                Err("ENGINE_DESIGNER_LINE_LOCKED") => format!("{name} · {}", ui.loc.text("未解锁")),
                Err(_) => format!("{name} · {}", ui.loc.text("ENGINE_DESIGNER_UNAVAILABLE")),
                Ok(_) => name,
            };
            fill(canvas, rect, if available.is_ok() { [48, 43, 34, 255] } else { [29, 31, 30, 245] });
            ui.draw_text(canvas, "hoi_16mbs", &label, rect, TextAlign::Centre, false);
            if available.is_ok() {
                ui.hits.push(Hit { name: format!("designer_line_{code}"), rect });
            }
        }
        let remove = Rect { x: x + 75.0, y: y + 543.0, w: 210.0, h: 26.0 };
        if data.line_candidate(&state.draft, state.source, state.line_cell, 0).is_ok() {
            button(ui, canvas, "designer_line_0".into(), "ENGINE_DESIGNER_REMOVE_LINE", remove);
        } else {
            ui.draw_text(canvas, "hoi_16mbs", "ENGINE_DESIGNER_LAST_LINE", remove, TextAlign::Centre, false);
        }
        button(ui, canvas, "designer_line_cancel".into(), "ENGINE_DESIGNER_BACK", Rect { x: x + 293.0, y: y + 543.0, w: 210.0, h: 26.0 });
        if state.line_page > 0 {
            button(ui, canvas, "designer_line_prev".into(), "ENGINE_SAVEDLG_PREV", Rect { x: x + 75.0, y: y + 575.0, w: 110.0, h: 24.0 });
        }
        if (state.line_page + 1) * 22 + 1 < DivisionTemplate::LINE_NAMES.len() {
            button(ui, canvas, "designer_line_next".into(), "ENGINE_SAVEDLG_NEXT", Rect { x: x + 393.0, y: y + 575.0, w: 110.0, h: 24.0 });
        }
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            "ENGINE_DESIGNER_GROUP_HELP",
            Rect { x: x + 190.0, y: y + 575.0, w: 195.0, h: 24.0 },
            TextAlign::Centre,
            false,
        );
        return;
    }
    match data.grid(&state.draft) {
        Ok(grid) => {
            for column in 0..5 {
                ui.draw_text(
                    canvas,
                    "hoi_16mbs",
                    &(column + 1).to_string(),
                    Rect { x: x + 75.0 + column as f32 * 87.0, y: y + 215.0, w: 80.0, h: 20.0 },
                    TextAlign::Centre,
                    false,
                );
                for row in 0..5 {
                    let cell = column * 5 + row;
                    let rect = Rect { x: x + 75.0 + column as f32 * 87.0, y: y + 243.0 + row as f32 * 48.0, w: 80.0, h: 42.0 };
                    let cell_val = grid.line_layout.get(cell).copied().unwrap_or(0);
                    fill(canvas, rect, if cell_val == 0 { [37, 38, 35, 255] } else { [65, 57, 40, 255] });
                    ui.draw_text(canvas, "hoi_16mbs", &line_label(ui, cell_val as usize), rect, TextAlign::Centre, true);
                    ui.hits.push(Hit { name: format!("designer_cell_{cell}"), rect });
                }
            }
            ui.draw_text(
                canvas,
                "hoi_18mbs",
                "ENGINE_DESIGNER_GRID_HELP",
                Rect { x: x + 78.0, y: y + 497.0, w: 420.0, h: 52.0 },
                TextAlign::Left,
                true,
            );
            if state.draft.line_layout.is_empty() {
                ui.draw_text(
                    canvas,
                    "hoi_16mbs",
                    "ENGINE_DESIGNER_INFERRED_GRID",
                    Rect { x: x + 78.0, y: y + 557.0, w: 420.0, h: 36.0 },
                    TextAlign::Left,
                    true,
                );
            }
        }
        Err(_) => ui.draw_text(
            canvas,
            "hoi_18mbs",
            "ENGINE_DESIGNER_GRID_UNAVAILABLE",
            Rect { x: x + 78.0, y: y + 245.0, w: 420.0, h: 110.0 },
            TextAlign::Left,
            true,
        ),
    }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &DesignerUi, data: DesignerData<'_>) {
    let x = (canvas.width as f32 - 1200.0) / 2.0;
    let y = (canvas.height as f32 - 720.0) / 2.0;
    if let Some(policy) = &state.models
        && let Some(queries) = data.live()
    {
        for i in 0..3 {
            ui.text_overrides.remove(&format!("designer_refit_{i}"));
        }
        super::template_equipment_ui::draw(ui, canvas, policy, queries, x, y);
        return;
    }
    let name = if state.editing_name { format!("{}▏", state.draft.name) } else { state.draft.name.clone() };
    ui.draw_text(canvas, "hoi_20b", "编制名称（点击编辑）", Rect { x: x + 70.0, y: y + 73.0, w: 340.0, h: 30.0 }, TextAlign::Left, false);
    button(ui, canvas, "designer_name".into(), &name, Rect { x: x + 70.0, y: y + 106.0, w: 450.0, h: 34.0 });

    if let Some(preview) = data.refit_preview(&state.draft, state.source) {
        let lines = refit_lines(&preview, ui.loc.language.contains("chinese"));
        fill(canvas, Rect { x: x + 590.0, y: y + 53.0, w: 510.0, h: 51.0 }, [29, 31, 30, 245]);
        for (i, line) in lines.iter().enumerate() {
            ui.text_overrides.insert(format!("designer_refit_{i}"), line.clone());
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                line,
                Rect { x: x + 600.0, y: y + 54.0 + i as f32 * 16.0, w: 490.0, h: 17.0 },
                TextAlign::Left,
                false,
            );
        }
    } else {
        for i in 0..3 {
            ui.text_overrides.remove(&format!("designer_refit_{i}"));
        }
        if state.source.is_some() {
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                if ui.loc.language.contains("chinese") { "當前改編預覽不可用" } else { "Refit preview unavailable" },
                Rect { x: x + 600.0, y: y + 70.0, w: 490.0, h: 25.0 },
                TextAlign::Left,
                false,
            );
        }
    }

    if state.source.is_some() {
        button(ui, canvas, "designer_save_copy".into(), "ENGINE_DESIGNER_SAVE_COPY", Rect { x: x + 70.0, y: y + 143.0, w: 450.0, h: 28.0 });
    }
    button(
        ui,
        canvas,
        "foreign_equipment_allowed_button".into(),
        if state.draft.foreign_equipment { "允许使用外国装备" } else { "不允许使用外国装备" },
        Rect { x: x + 600.0, y: y + 106.0, w: 490.0, h: 34.0 },
    );

    draw_line_panel(ui, canvas, state, &data, x, y);

    let support_shift = 36.0;
    fill(canvas, Rect { x: x + 590.0, y: y + 175.0, w: 510.0, h: 430.0 + support_shift }, [29, 31, 30, 245]);
    let slots = state.draft.support_slots_used();
    let heading = format!("{}  {slots} / {}", ui.loc.text("支援連"), DivisionTemplate::SUPPORT_SLOTS);
    ui.draw_text(canvas, "hoi_20b", &heading, Rect { x: x + 600.0, y: y + 183.0, w: 490.0, h: 30.0 }, TextAlign::Left, false);
    let support_page = state.support_page.min((SUPPORT_NAMES.len() - 1) / 14);
    for (cell, (i, name)) in SUPPORT_NAMES.iter().enumerate().skip(support_page * 14).take(14).enumerate() {
        let crate::view::designers::SupportChoice { enabled, unlocked, compatible, allowed } =
            data.support_choice(&state.draft, state.source, i);
        let status = if enabled {
            "已加入"
        } else if !unlocked {
            "未解锁"
        } else if !compatible {
            "支援類型衝突"
        } else if slots >= DivisionTemplate::SUPPORT_SLOTS {
            "五格已满"
        } else {
            "可加入"
        };
        let text = format!("{} · {}", ui.loc.text(name), ui.loc.text(status));
        let rect = Rect { x: x + 600.0 + (cell % 2) as f32 * 250.0, y: y + 225.0 + (cell / 2) as f32 * 36.0, w: 240.0, h: 31.0 };
        if allowed {
            button(ui, canvas, format!("designer_support_{i}"), &text, rect);
        } else {
            fill(canvas, rect, [29, 31, 30, 245]);
            ui.draw_text(canvas, "hoi_18mbs", &text, rect, TextAlign::Centre, false);
        }
    }
    if support_page > 0 {
        button(ui, canvas, "designer_support_prev".into(), "ENGINE_SAVEDLG_PREV", Rect { x: x + 870.0, y: y + 185.0, w: 100.0, h: 24.0 });
    }
    if (support_page + 1) * 14 < SUPPORT_NAMES.len() {
        button(ui, canvas, "designer_support_next".into(), "ENGINE_SAVEDLG_NEXT", Rect { x: x + 990.0, y: y + 185.0, w: 100.0, h: 24.0 });
    }
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        if slots > DivisionTemplate::SUPPORT_SLOTS {
            "支援连超过五格，请先移除多余的连"
        } else {
            "点击已加入的支援连可移除"
        },
        Rect { x: x + 600.0, y: y + 445.0 + support_shift, w: 490.0, h: 25.0 },
        TextAlign::Left,
        false,
    );
    // Deleting an edited template (only when it is not in use; the simulation
    // refuses otherwise and the panel says so).
    if state.source.is_some() {
        button(ui, canvas, "delete_button".into(), "刪除編制", Rect { x: x + 600.0, y: y + 475.0 + support_shift, w: 200.0, h: 28.0 });
    }
    let stats = data.stats(&state.draft, state.source);
    let costs = stats.equipment;
    let xp_cost = stats.xp_cost;
    let xp_status = ui.loc.template(
        "ENGINE_DESIGNER_XP_COST",
        &[("COST", &xp_cost.to_string()), ("CURRENT", &format!("{:.1}", stats.army_experience as f32 / 100.0))],
    );
    for (i, line) in [
        ui.loc.template("ENGINE_DESIGNER_COST", &[("MEN", &stats.manpower.to_string()), ("DAYS", &stats.training_days.to_string())]),
        ui.loc
            .template("ENGINE_DESIGNER_GUNS", &[("A", &costs[0].to_string()), ("B", &costs[1].to_string()), ("C", &costs[2].to_string())]),
        ui.loc.template("ENGINE_DESIGNER_VEHICLES", &[("A", &costs[3].to_string()), ("B", &costs[4].to_string())]),
        ui.loc.template(
            "ENGINE_DESIGNER_FAMILIES",
            &[("A", &costs[5].to_string()), ("B", &costs[6].to_string()), ("C", &costs[7].to_string()), ("D", &costs[8].to_string())],
        ),
        xp_status,
    ]
    .into_iter()
    .enumerate()
    {
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            &line,
            Rect { x: x + 600.0, y: y + 504.0 + support_shift + i as f32 * 20.0, w: 490.0, h: 20.0 },
            TextAlign::Left,
            false,
        );
    }
}

#[cfg(test)]
#[path = "division_designer_ui_unit_tests.rs"]
mod tests;
