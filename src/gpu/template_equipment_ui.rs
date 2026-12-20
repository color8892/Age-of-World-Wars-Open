//! Saved-template model policies; no changes to equipment allocation rules.
use crate::assets::gui::TextAlign;
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::query::designers::{self, DesignerQueries};
use crate::sim::CountryId;
#[cfg(test)]
use crate::sim::World;
use crate::sim::{Command, DivisionTemplate, EquipmentType};
use crate::view::designers::ModelPolicyDraft;
pub use crate::view::designers::ModelPolicyRow as Row;

const PAGE_SIZE: usize = 7;

fn category_label(ui: &Ui, ty: EquipmentType) -> String {
    let key = match ty {
        EquipmentType::InfantryWeapons => "ENGINE_MODEL_WEAPONS",
        EquipmentType::SupportEquipment => "ENGINE_MODEL_SUPPORT",
        EquipmentType::Artillery => "ENGINE_MODEL_ARTILLERY",
        EquipmentType::Tanks => "ENGINE_MODEL_TANKS",
        EquipmentType::Motorized => "ENGINE_MODEL_MOTORIZED",
        EquipmentType::AntiTank => "ENGINE_MODEL_ANTI_TANK",
        EquipmentType::AntiAir => "ENGINE_MODEL_ANTI_AIR",
        EquipmentType::RocketArtillery => "ENGINE_MODEL_ROCKETS",
        EquipmentType::Mechanized => "ENGINE_MODEL_MECHANIZED",
        _ => return ui.loc.resolve(ty.id()),
    };
    ui.loc.text(key)
}

#[derive(Clone)]
pub struct PolicyUi {
    pub draft: ModelPolicyDraft,
    pub page: usize,
}

impl std::ops::Deref for PolicyUi {
    type Target = ModelPolicyDraft;
    fn deref(&self) -> &ModelPolicyDraft {
        &self.draft
    }
}
impl std::ops::DerefMut for PolicyUi {
    fn deref_mut(&mut self) -> &mut ModelPolicyDraft {
        &mut self.draft
    }
}

impl PolicyUi {
    pub fn open(queries: &DesignerQueries<'_>, index: Option<u8>, draft: &DivisionTemplate) -> Result<Self, &'static str> {
        Ok(Self { draft: queries.policy_open(index, draft)?, page: 0 })
    }
    pub fn load_category(&mut self, queries: &DesignerQueries<'_>, kind: usize) {
        if queries.policy_load_category(&mut self.draft, kind) {
            self.page = 0;
        }
    }
    pub fn rows(&self, queries: &DesignerQueries<'_>) -> Vec<Row> {
        queries.policy_rows(&self.draft)
    }
    pub fn choose(&mut self, queries: &DesignerQueries<'_>, id: u32) -> Result<(), &'static str> {
        queries.policy_choose(&mut self.draft, id)
    }
    fn remove_priority(&mut self, id: u32) {
        designers::policy_remove_priority(&mut self.draft, id);
    }
    fn toggle_block(&mut self, queries: &DesignerQueries<'_>, id: u32) -> Result<(), &'static str> {
        queries.policy_toggle_block(&mut self.draft, id)
    }
    fn move_priority(&mut self, id: u32, up: bool) {
        designers::policy_move_priority(&mut self.draft, id, up);
    }
    pub fn command(&self, queries: &DesignerQueries<'_>) -> Result<Command, &'static str> {
        queries.policy_submission(&self.draft)?;
        Ok(Command::Army(crate::sim::ArmyCommand::SetTemplateEquipmentPriority {
            owner: CountryId(queries.owner()),
            index: self.index,
            expected: self.expected.clone(),
            kind: self.kind,
            order: self.order.clone(),
            blocked: self.blocked.clone(),
            automatic: self.automatic,
            strict: self.strict,
        }))
    }

    /// Only these actions run while the policy picker is open.
    pub fn click(&mut self, queries: &DesignerQueries<'_>, name: &str) -> Result<Option<Command>, &'static str> {
        match name {
            "designer_model_apply" => return self.command(queries).map(Some),
            "designer_model_mode" => designers::policy_toggle_mode(&mut self.draft),
            "designer_model_auto" => designers::policy_toggle_automatic(&mut self.draft),
            "designer_model_prev" => self.page = self.page.saturating_sub(1),
            "designer_model_next" => self.page = (self.page + 1).min(self.rows(queries).len().div_ceil(PAGE_SIZE).saturating_sub(1)),
            _ => {
                if let Some(kind) = name.strip_prefix("designer_model_category_").and_then(|n| n.parse().ok()) {
                    self.load_category(queries, kind);
                } else if let Some(id) = name.strip_prefix("designer_model_pick_").and_then(|n| n.parse().ok()) {
                    self.choose(queries, id)?;
                } else if let Some(id) = name.strip_prefix("designer_model_block_").and_then(|n| n.parse().ok()) {
                    self.toggle_block(queries, id)?;
                } else if let Some(id) = name.strip_prefix("designer_model_remove_").and_then(|n| n.parse().ok()) {
                    self.remove_priority(id);
                } else if let Some(id) = name.strip_prefix("designer_model_up_").and_then(|n| n.parse().ok()) {
                    self.move_priority(id, true);
                } else if let Some(id) = name.strip_prefix("designer_model_down_").and_then(|n| n.parse().ok()) {
                    self.move_priority(id, false);
                }
            }
        }
        Ok(None)
    }
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &PolicyUi, queries: &DesignerQueries<'_>, x: f32, y: f32) {
    use super::division_designer_ui::{button, fill};
    ui.hits.retain(|h| h.name == "close_button");
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        if state.expected.foreign_equipment { "允许使用外国装备" } else { "不允许使用外国装备" },
        Rect { x: x + 600.0, y: y + 106.0, w: 490.0, h: 30.0 },
        TextAlign::Left,
        false,
    );
    fill(canvas, Rect { x: x + 65.0, y: y + 175.0, w: 1035.0, h: 430.0 }, [29, 31, 30, 255]);
    ui.draw_text(canvas, "hoi_20b", "ENGINE_MODEL_TITLE", Rect { x: x + 78.0, y: y + 181.0, w: 990.0, h: 28.0 }, TextAlign::Left, false);
    let costs = queries.policy_costs(&state.draft);
    for kind in EquipmentType::ALL.iter().copied().filter_map(|t| t.stock_slot().map(|k| (t, k))) {
        let (ty, k) = kind;
        let width = 995.0 / crate::sim::KINDS as f32;
        let rect = Rect { x: x + 78.0 + k as f32 * width, y: y + 215.0, w: width - 5.0, h: 27.0 };
        if costs.get(k).is_some_and(|&n| n > 0) {
            let label = format!("{}{}", if k == state.kind { "● " } else { "" }, category_label(ui, ty));
            button(ui, canvas, format!("designer_model_category_{k}"), &label, rect);
        } else {
            ui.draw_text(canvas, "hoi_16mbs", &category_label(ui, ty), rect, TextAlign::Centre, false);
        }
    }
    let (stock, captured) = queries.policy_stock(state.kind);
    let summary = ui.loc.template("ENGINE_MODEL_STOCK", &[("OWN", &stock.to_string()), ("FOREIGN", &captured.to_string())]);
    ui.draw_text(canvas, "hoi_18mbs", &summary, Rect { x: x + 78.0, y: y + 247.0, w: 990.0, h: 24.0 }, TextAlign::Left, false);
    for (label, xx, width) in [
        ("ENGINE_MODEL_NAME", 78.0, 240.0),
        ("ENGINE_MODEL_PRODUCER", 328.0, 100.0),
        ("ENGINE_MODEL_OWN_STOCK", 438.0, 70.0),
        ("ENGINE_MODEL_CAPTURED", 518.0, 70.0),
        ("ENGINE_MODEL_STATUS", 598.0, 195.0),
        ("ENGINE_MODEL_ORDER", 805.0, 263.0),
    ] {
        ui.draw_text(canvas, "hoi_16mbs", label, Rect { x: x + xx, y: y + 277.0, w: width, h: 22.0 }, TextAlign::Left, false);
    }
    let rows = state.rows(queries);
    let pages = rows.len().div_ceil(PAGE_SIZE).max(1);
    let page = state.page.min(pages - 1);
    for (i, row) in rows.iter().skip(page * PAGE_SIZE).take(PAGE_SIZE).enumerate() {
        let rect = Rect { x: x + 78.0, y: y + 303.0 + i as f32 * 29.0, w: 990.0, h: 26.0 };
        let name = format!("designer_model_pick_{}", row.id);
        fill(
            canvas,
            rect,
            if row.id == state.design {
                [80, 70, 43, 255]
            } else if row.refusal.is_some() {
                [35, 37, 35, 255]
            } else if ui.hovered.as_deref() == Some(&name) {
                [67, 64, 48, 255]
            } else {
                [43, 44, 39, 255]
            },
        );
        if row.refusal.is_none() {
            ui.hits.push(Hit { name, rect: Rect { w: 750.0, ..rect } });
        }
        let producer = ui.loc.resolve(
            row.producer_keys.iter().find(|key| ui.loc.entries.contains_key(*key)).map_or(row.producer_fallback.as_str(), String::as_str),
        );
        let status = if state.blocked.contains(&row.id) {
            "ENGINE_MODEL_BLOCKED"
        } else {
            row.refusal.unwrap_or(if row.producer != queries.owner() {
                "ENGINE_MODEL_CAPTURED_TYPE"
            } else if !row.production_ready {
                "ENGINE_MODEL_TECH_PENDING"
            } else if row.obsolete {
                "ENGINE_MODEL_OBSOLETE"
            } else {
                "ENGINE_MODEL_READY"
            })
        };
        for (text, xx, width) in [
            (ui.loc.resolve(&row.name), 78.0, 240.0),
            (producer, 328.0, 100.0),
            (row.stock.to_string(), 438.0, 70.0),
            (row.captured.to_string(), 518.0, 70.0),
            (ui.loc.text(status), 598.0, 195.0),
        ] {
            ui.draw_text(canvas, "hoi_16mbs", &text, Rect { x: x + xx, y: rect.y + 2.0, w: width, h: 23.0 }, TextAlign::Left, false);
        }
        if let Some(rank) = state.order.iter().position(|&id| id == row.id) {
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                &(rank + 1).to_string(),
                Rect { x: x + 805.0, y: rect.y, w: 28.0, h: 26.0 },
                TextAlign::Centre,
                false,
            );
            if rank > 0 {
                button(
                    ui,
                    canvas,
                    format!("designer_model_up_{}", row.id),
                    "ENGINE_MODEL_MOVE_UP",
                    Rect { x: x + 838.0, y: rect.y, w: 35.0, h: 26.0 },
                );
            }
            if rank + 1 < state.order.len() {
                button(
                    ui,
                    canvas,
                    format!("designer_model_down_{}", row.id),
                    "ENGINE_MODEL_MOVE_DOWN",
                    Rect { x: x + 878.0, y: rect.y, w: 35.0, h: 26.0 },
                );
            }
            button(
                ui,
                canvas,
                format!("designer_model_remove_{}", row.id),
                "ENGINE_MODEL_REMOVE_PRIORITY",
                Rect { x: x + 918.0, y: rect.y, w: 65.0, h: 26.0 },
            );
        } else if row.refusal.is_none() {
            button(
                ui,
                canvas,
                format!("designer_model_pick_{}", row.id),
                "ENGINE_MODEL_ADD_PRIORITY",
                Rect { x: x + 918.0, y: rect.y, w: 65.0, h: 26.0 },
            );
        }
        if state.blocked.contains(&row.id) || row.refusal.is_none() || row.refusal == Some("ENGINE_MODEL_FOREIGN_BLOCKED") {
            button(
                ui,
                canvas,
                format!("designer_model_block_{}", row.id),
                if state.blocked.contains(&row.id) { "ENGINE_MODEL_ALLOW" } else { "ENGINE_MODEL_BLOCK" },
                Rect { x: x + 993.0, y: rect.y, w: 75.0, h: 26.0 },
            );
        }
    }
    if rows.is_empty() {
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            "ENGINE_MODEL_EMPTY",
            Rect { x: x + 78.0, y: y + 318.0, w: 980.0, h: 60.0 },
            TextAlign::Left,
            true,
        );
    }
    let clear = Rect { x: x + 78.0, y: y + 513.0, w: 255.0, h: 26.0 };
    button(
        ui,
        canvas,
        "designer_model_pick_0".into(),
        if state.order.is_empty() && state.blocked.is_empty() { "ENGINE_MODEL_DEFAULT_SELECTED" } else { "ENGINE_MODEL_DEFAULT" },
        clear,
    );
    let selected = ui
        .loc
        .template("ENGINE_MODEL_COUNTS", &[("PRIORITY", &state.order.len().to_string()), ("BLOCKED", &state.blocked.len().to_string())]);
    ui.draw_text(canvas, "hoi_16mbs", &selected, Rect { x: x + 343.0, y: y + 513.0, w: 430.0, h: 26.0 }, TextAlign::Left, false);
    if page > 0 {
        button(ui, canvas, "designer_model_prev".into(), "ENGINE_SAVEDLG_PREV", Rect { x: x + 788.0, y: y + 513.0, w: 80.0, h: 26.0 });
    }
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        &format!("{} / {pages}", page + 1),
        Rect { x: x + 873.0, y: y + 513.0, w: 90.0, h: 26.0 },
        TextAlign::Centre,
        false,
    );
    if page + 1 < pages {
        button(ui, canvas, "designer_model_next".into(), "ENGINE_SAVEDLG_NEXT", Rect { x: x + 968.0, y: y + 513.0, w: 100.0, h: 26.0 });
    }
    if !state.order.is_empty() {
        button(
            ui,
            canvas,
            "designer_model_mode".into(),
            if state.strict { "ENGINE_MODEL_ONLY" } else { "ENGINE_MODEL_PREFER" },
            Rect { x: x + 78.0, y: y + 547.0, w: 290.0, h: 29.0 },
        );
        button(
            ui,
            canvas,
            "designer_model_auto".into(),
            if state.automatic { "ENGINE_MODEL_AUTO_ON" } else { "ENGINE_MODEL_AUTO_OFF" },
            Rect { x: x + 378.0, y: y + 547.0, w: 360.0, h: 29.0 },
        );
    }
    if queries.policy_current(&state.draft) {
        button(ui, canvas, "designer_model_apply".into(), "ENGINE_MODEL_APPLY", Rect { x: x + 748.0, y: y + 547.0, w: 160.0, h: 29.0 });
    }
    button(ui, canvas, "designer_model_back".into(), "ENGINE_DESIGNER_BACK", Rect { x: x + 918.0, y: y + 547.0, w: 150.0, h: 29.0 });
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        if state.strict && !state.order.is_empty() { "ENGINE_MODEL_ONLY_HELP" } else { "ENGINE_MODEL_PREFER_HELP" },
        Rect { x: x + 78.0, y: y + 584.0, w: 995.0, h: 21.0 },
        TextAlign::Left,
        false,
    );
}

#[cfg(test)]
#[path = "template_equipment_ui_unit_tests.rs"]
mod tests;
