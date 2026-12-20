//! Staged physical aircraft composition; semantic queries own stock and validation.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::{Action, AircraftBatch};
use crate::query::client::{AirBatchQueries, AirBatchView};
use std::collections::BTreeMap;

const PAGE: usize = 6;
#[derive(Clone)]
pub struct AirBatchesUi {
    pub wing: u32,
    pub counts: BTreeMap<Option<u32>, u32>,
    pub page: usize,
    pub editing: Option<Option<u32>>,
    pub input: String,
    pub policy_update_pending: bool,
}
impl AirBatchesUi {
    pub fn open(q: &AirBatchQueries<'_>) -> Result<Self, String> {
        let v = q.view()?;
        Ok(Self {
            wing: v.wing,
            counts: v.rows.iter().filter(|r| r.held > 0).map(|r| (r.model, r.held)).collect(),
            page: 0,
            editing: None,
            input: String::new(),
            policy_update_pending: false,
        })
    }
    pub fn total(&self) -> u64 {
        self.counts.values().map(|&n| n as u64).sum()
    }
    pub fn type_text(&mut self, text: &str) {
        if self.editing.is_some() {
            for c in text.chars().filter(char::is_ascii_digit) {
                if self.input.len() < 10 {
                    self.input.push(c);
                }
            }
        }
    }
    pub fn backspace(&mut self) {
        if self.editing.is_some() {
            self.input.pop();
        }
    }
    pub fn set_count(&mut self, v: &AirBatchView, model: Option<u32>, count: u32) -> Result<(), String> {
        let row = v.rows.iter().find(|r| r.model == model).ok_or("ENGINE_AIR_BATCH_UNAVAILABLE")?;
        if count > row.available {
            return Err("ENGINE_AIR_BATCH_STOCK".into());
        }
        if count == 0 {
            self.counts.remove(&model);
        } else {
            self.counts.insert(model, count);
        }
        Ok(())
    }
    pub fn action(&self, q: &AirBatchQueries<'_>) -> Result<Action, String> {
        let v = q.view()?;
        if self.wing != v.wing || self.total() != v.count as u64 {
            return Err("ENGINE_AIR_BATCH_TOTAL".into());
        }
        for (&model, &count) in &self.counts {
            if !v.rows.iter().any(|r| r.model == model && count <= r.available) {
                return Err("ENGINE_AIR_BATCH_STOCK".into());
            }
        }
        let pairs: Vec<_> = self.counts.iter().map(|(&model, &count)| (model, count)).collect();
        q.validate_assign(&pairs)?;
        Ok(Action::AirModels {
            wing_id: self.wing,
            batches: pairs.into_iter().map(|(model, count)| AircraftBatch { model, count }).collect(),
        })
    }
    pub fn click(&mut self, q: &AirBatchQueries<'_>, key: &str) -> Result<Option<Action>, String> {
        let v = q.view()?;
        if let Some(rule) = key.strip_prefix("air_batches_reinforce_") {
            let rule: u8 = rule.parse().map_err(|_| "unknown air reinforcement rule")?;
            q.validate_reinforcement(rule)?;
            let name = crate::sim::AIR_REINFORCEMENT_RULES.get(rule as usize).ok_or("unknown air reinforcement rule")?.0.into();
            self.policy_update_pending = true;
            return Ok(Some(Action::AirReinforcement { wing_id: self.wing, rule: name }));
        }
        match key {
            "air_batches_apply" => return self.action(q).map(Some),
            "air_batches_split" => {
                let pairs: Vec<_> = self.counts.iter().map(|(&m, &n)| (m, n)).collect();
                q.validate_split(&pairs)?;
                return Ok(Some(Action::AirSplit {
                    wing_id: self.wing,
                    batches: pairs.into_iter().map(|(model, count)| AircraftBatch { model, count }).collect(),
                    name: None,
                }));
            }
            "air_batches_reset" => *self = Self::open(q)?,
            "air_batches_clear" => {
                self.counts.clear();
                self.editing = None;
                self.input.clear();
            }
            "air_batches_prev" => self.page = self.page.saturating_sub(1),
            "air_batches_next" => self.page = self.page.saturating_add(1).min(v.rows.len().saturating_sub(1) / PAGE),
            "air_batches_number_accept" => {
                let model = self.editing.ok_or("ENGINE_AIR_BATCH_UNAVAILABLE")?;
                let count = self.input.parse::<u32>().map_err(|_| "ENGINE_AIR_BATCH_NUMBER")?;
                self.set_count(&v, model, count)?;
                self.editing = None;
            }
            "air_batches_number_cancel" => self.editing = None,
            _ => {
                let Some((operation, model)) = key.strip_prefix("air_batches_row_").and_then(|s| s.split_once(':')) else {
                    return Ok(None);
                };
                let model =
                    if model == "anonymous" { None } else { Some(model.parse::<u32>().map_err(|_| "ENGINE_AIR_BATCH_UNAVAILABLE")?) };
                let old = self.counts.get(&model).copied().unwrap_or(0);
                match operation {
                    "edit" => {
                        if !v.rows.iter().any(|r| r.model == model) {
                            return Err("ENGINE_AIR_BATCH_UNAVAILABLE".into());
                        }
                        self.editing = Some(model);
                        self.input = old.to_string();
                    }
                    "minus" => self.set_count(&v, model, old.saturating_sub(1))?,
                    "plus" => self.set_count(&v, model, old.checked_add(1).ok_or("ENGINE_AIR_BATCH_NUMBER")?)?,
                    "fill" => {
                        let room = (v.count as u64).saturating_sub(self.total().saturating_sub(old as u64));
                        let available = v.rows.iter().find(|r| r.model == model).ok_or("ENGINE_AIR_BATCH_UNAVAILABLE")?.available;
                        self.set_count(&v, model, aoww_types::cast::to_u32(room.min(available as u64)))?;
                    }
                    _ => {}
                }
            }
        }
        Ok(None)
    }
}
pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &AirBatchesUi, v: &AirBatchView) {
    use super::division_designer_ui::{button, fill};
    let x = (canvas.width as f32 - 960.0) / 2.0;
    let y = ((canvas.height as f32 - 590.0) / 2.0).max(20.0);
    let rect = |dx, dy, w, h| Rect { x: x + dx, y: y + dy, w, h };
    ui.clear_controls();
    ui.hits.push(Hit {
        name: "air_batches_background".into(),
        rect: Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 },
    });
    fill(canvas, rect(0.0, 0.0, 960.0, 590.0), [24, 28, 27, 255]);
    ui.draw_text(canvas, "hoi_20b", "ENGINE_AIR_BATCH_TITLE", rect(20.0, 14.0, 740.0, 30.0), TextAlign::Left, false);
    button(ui, canvas, "air_batches_close".into(), "ENGINE_DESIGNER_BACK", rect(800.0, 14.0, 140.0, 30.0));
    let total = format!("{}: {} / {}", ui.loc.text("ENGINE_AIR_BATCH_TOTAL_LABEL"), state.total(), v.count);
    ui.draw_text(canvas, "hoi_18mbs", &total, rect(20.0, 56.0, 900.0, 27.0), TextAlign::Left, false);
    ui.draw_text(canvas, "hoi_16mbs", "ENGINE_AIR_BATCH_HELP", rect(20.0, 89.0, 920.0, 37.0), TextAlign::Left, true);
    let page = state.page.min(v.rows.len().saturating_sub(1) / PAGE);
    for (i, r) in v.rows.iter().skip(page * PAGE).take(PAGE).enumerate() {
        let model = r.model.map_or_else(|| "anonymous".into(), |m| m.to_string());
        let name = if r.model.is_none() { ui.loc.text("ENGINE_AIR_BATCH_ANONYMOUS") } else { r.name.clone() };
        let label = format!("{name} · {} {}", ui.loc.text("ENGINE_AIR_BATCH_AVAILABLE"), r.available);
        let dy = 137.0 + i as f32 * 47.0;
        ui.draw_text(canvas, "hoi_16mbs", &label, rect(20.0, dy, 550.0, 32.0), TextAlign::Left, false);
        button(ui, canvas, format!("air_batches_row_minus:{model}"), "-", rect(574.0, dy, 35.0, 32.0));
        button(
            ui,
            canvas,
            format!("air_batches_row_edit:{model}"),
            &state.counts.get(&r.model).copied().unwrap_or(0).to_string(),
            rect(617.0, dy, 90.0, 32.0),
        );
        button(ui, canvas, format!("air_batches_row_plus:{model}"), "+", rect(715.0, dy, 35.0, 32.0));
        button(ui, canvas, format!("air_batches_row_fill:{model}"), "ENGINE_AIR_BATCH_FILL", rect(762.0, dy, 178.0, 32.0));
    }
    for (i, key) in
        ["ENGINE_AIR_REINFORCE_RESERVE", "ENGINE_AIR_REINFORCE_REGULAR", "ENGINE_AIR_REINFORCE_ELITE", "ENGINE_AIR_REINFORCE_SPECIALIZED"]
            .iter()
            .enumerate()
    {
        let label = format!("{}{}", if v.reinforcement_rule == aoww_types::cast::to_u8(i) { "● " } else { "" }, ui.loc.text(key));
        button(ui, canvas, format!("air_batches_reinforce_{i}"), &label, rect(20.0 + i as f32 * 230.0, 432.0, 220.0, 30.0));
    }
    ui.draw_text(canvas, "hoi_16mbs", "ENGINE_AIR_REINFORCE_HELP", rect(20.0, 407.0, 920.0, 22.0), TextAlign::Left, false);
    if page > 0 {
        button(ui, canvas, "air_batches_prev".into(), "ENGINE_SAVEDLG_PREV", rect(20.0, 475.0, 130.0, 30.0));
    }
    if (page + 1) * PAGE < v.rows.len() {
        button(ui, canvas, "air_batches_next".into(), "ENGINE_SAVEDLG_NEXT", rect(160.0, 475.0, 130.0, 30.0));
    }
    if state.editing.is_some() {
        button(ui, canvas, "air_batches_number_cancel".into(), "ENGINE_DESIGNER_BACK", rect(400.0, 475.0, 130.0, 30.0));
        ui.draw_text(canvas, "hoi_18mbs", &format!("{} |", state.input), rect(540.0, 475.0, 180.0, 30.0), TextAlign::Left, false);
        button(ui, canvas, "air_batches_number_accept".into(), "ENGINE_AIR_BATCH_NUMBER_APPLY", rect(730.0, 475.0, 210.0, 30.0));
    }
    button(ui, canvas, "air_batches_clear".into(), "ENGINE_AIR_BATCH_CLEAR", rect(20.0, 540.0, 180.0, 32.0));
    button(ui, canvas, "air_batches_reset".into(), "ENGINE_TANK_RESET", rect(210.0, 540.0, 180.0, 32.0));
    if state.total() > 0
        && state.total() < v.count as u64
        && state.counts.iter().all(|(m, n)| v.rows.iter().any(|r| &r.model == m && *n <= r.held))
    {
        button(ui, canvas, "air_batches_split".into(), "ENGINE_AIR_BATCH_SPLIT", rect(760.0, 540.0, 180.0, 32.0));
    }
    if state.total() == v.count as u64 && state.counts.iter().all(|(m, n)| v.rows.iter().any(|r| &r.model == m && *n <= r.available)) {
        button(ui, canvas, "air_batches_apply".into(), "ENGINE_AIR_BATCH_APPLY", rect(760.0, 540.0, 180.0, 32.0));
    }
}

#[cfg(test)]
#[path = "air_batches_ui_unit_tests.rs"]
mod tests;
