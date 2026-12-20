//! Persistent operative mission modal; production consumes semantic queries only.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::query::operative_missions::OperativeMissionQueries;
use crate::sim::Command;
use crate::view::operative_missions::OperativeMissionDraft;

const PAGE: usize = 7;
#[derive(Clone, Default)]
pub struct OperativeMissionUi {
    pub draft: OperativeMissionDraft,
    pub target_page: usize,
    pub anchor_page: usize,
}
impl OperativeMissionUi {
    pub fn open(slot: u8, target: Option<u16>, q: &OperativeMissionQueries<'_>) -> Self {
        let draft = q.open(slot, target);
        let target_page = q.targets().iter().position(|c| Some(c.country) == draft.target).unwrap_or(0) / PAGE;
        let anchor_page = draft.target.and_then(|t| q.anchors(t).iter().position(|a| Some(a.state) == draft.state)).unwrap_or(0) / PAGE;
        Self { draft, target_page, anchor_page }
    }
    pub fn click(&mut self, key: &str, q: &OperativeMissionQueries<'_>) -> Result<Option<Command>, String> {
        match key {
            "intel_mission_assign" => return q.plan(&self.draft).map(Some),
            "intel_mission_recall" => return q.recall(self.draft.slot).map(Some),
            "intel_mission_targets_prev" => self.target_page = self.target_page.saturating_sub(1),
            "intel_mission_targets_next" => self.target_page = (self.target_page + 1).min(q.targets().len().saturating_sub(1) / PAGE),
            "intel_mission_anchors_prev" => self.anchor_page = self.anchor_page.saturating_sub(1),
            "intel_mission_anchors_next" => {
                self.anchor_page = (self.anchor_page + 1).min(self.draft.target.map_or(0, |t| q.anchors(t).len().saturating_sub(1) / PAGE))
            }
            _ => {
                if let Some(code) = key.strip_prefix("intel_mission_kind_") {
                    q.choose_mission(&mut self.draft, code.parse().map_err(|_| "unknown operative mission")?)?;
                    self.target_page = q.targets().iter().position(|c| Some(c.country) == self.draft.target).unwrap_or(0) / PAGE;
                    self.anchor_page = 0;
                } else if let Some(target) = key.strip_prefix("intel_mission_target_") {
                    q.choose_target(&mut self.draft, target.parse().map_err(|_| "unknown mission target")?)?;
                    self.anchor_page = 0;
                } else if let Some(state) = key.strip_prefix("intel_mission_anchor_") {
                    q.choose_anchor(&mut self.draft, state.parse().map_err(|_| "unknown mission state")?)?;
                }
            }
        }
        Ok(None)
    }
}
fn kind_label(code: u8) -> &'static str {
    match code {
        0 => "ENGINE_INTEL_MISSION_COUNTER",
        1 => "ENGINE_INTEL_MISSION_TRADE",
        2 => "ENGINE_INTEL_MISSION_PRESSURE",
        3 => "ENGINE_INTEL_MISSION_IDEOLOGY",
        _ => "ENGINE_INTEL_MISSION_IDLE",
    }
}
pub fn error_key(reason: &str) -> &'static str {
    if reason.contains("already assigned") {
        "ENGINE_INTEL_MISSION_BUSY"
    } else if reason.contains("network") {
        "ENGINE_INTEL_MISSION_NETWORK_REQUIRED"
    } else if reason.contains("agency") {
        "ENGINE_INTEL_MISSION_AGENCY_REQUIRED"
    } else if reason.contains("ready") {
        "ENGINE_INTEL_MISSION_NOT_READY"
    } else if reason.contains("state") {
        "ENGINE_INTEL_MISSION_NO_STATE"
    } else {
        "ENGINE_INTEL_MISSION_UNAVAILABLE"
    }
}
fn disabled(ui: &mut Ui, canvas: &mut Image, key: String, label: &str, rect: Rect, reason: &str) {
    super::division_designer_ui::button(ui, canvas, key.clone(), label, rect);
    ui.hits.retain(|h| h.name != key);
    ui.control_states.insert(key, (rect, false, ui.loc.text(error_key(reason))));
    super::politics_ui::dim(canvas, rect);
}
fn pager(ui: &mut Ui, canvas: &mut Image, page: usize, len: usize, x: f32, y: f32, prefix: &str) {
    use super::division_designer_ui::button;
    if page > 0 {
        button(ui, canvas, format!("{prefix}_prev"), "ENGINE_SAVEDLG_PREV", Rect { x, y, w: 135.0, h: 28.0 });
    }
    if (page + 1) * PAGE < len {
        button(ui, canvas, format!("{prefix}_next"), "ENGINE_SAVEDLG_NEXT", Rect { x: x + 143.0, y, w: 135.0, h: 28.0 });
    }
}
pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &OperativeMissionUi, q: &OperativeMissionQueries<'_>) {
    use super::division_designer_ui::{button, fill};
    let x = (canvas.width as f32 - 1000.0) / 2.0;
    let y = ((canvas.height as f32 - 620.0) / 2.0).max(35.0);
    let rect = |dx, dy, w, h| Rect { x: x + dx, y: y + dy, w, h };
    ui.clear_controls();
    ui.hits.push(Hit {
        name: "intel_mission_background".into(),
        rect: Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 },
    });
    fill(canvas, rect(0.0, 0.0, 1000.0, 620.0), [25, 30, 28, 255]);
    ui.draw_text(canvas, "hoi_20b", "ENGINE_INTEL_MISSION_TITLE", rect(22.0, 16.0, 800.0, 30.0), TextAlign::Left, false);
    button(ui, canvas, "intel_mission_close".into(), "ENGINE_DESIGNER_BACK", rect(840.0, 14.0, 138.0, 30.0));
    let Some(preview) = q.preview(&state.draft) else {
        return;
    };
    let current = preview
        .assigned
        .as_ref()
        .map(|p| {
            let code = match p.key.as_str() {
                "counter_intelligence" => 0,
                "control_trade" => 1,
                "diplomatic_pressure" => 2,
                "boost_ideology" => 3,
                _ => 255,
            };
            let tag = q.targets().iter().find(|t| t.country == p.target).map_or_else(|| p.target.to_string(), |t| t.original_tag.clone());
            format!(
                "{} ({tag}){}",
                ui.loc.text(kind_label(code)),
                if p.active { String::new() } else { format!(" / {}", ui.loc.text("ENGINE_INTEL_MISSION_PAUSED")) }
            )
        })
        .unwrap_or_else(|| ui.loc.text("ENGINE_INTEL_MISSION_IDLE"));
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        &format!("{} — {}: {current}", preview.operative_name, ui.loc.text("ENGINE_INTEL_MISSION_CURRENT")),
        rect(22.0, 57.0, 950.0, 27.0),
        TextAlign::Left,
        false,
    );
    for code in 0..4 {
        let label = format!("{}{}", if state.draft.mission == code { "▶ " } else { "" }, ui.loc.text(kind_label(code)));
        button(ui, canvas, format!("intel_mission_kind_{code}"), &label, rect(22.0 + code as f32 * 239.0, 96.0, 232.0, 34.0));
    }
    ui.draw_text(canvas, "hoi_18mbs", "ENGINE_INTEL_MISSION_TARGET", rect(22.0, 151.0, 300.0, 28.0), TextAlign::Left, false);
    ui.draw_text(canvas, "hoi_18mbs", "ENGINE_INTEL_MISSION_ANCHOR", rect(348.0, 151.0, 300.0, 28.0), TextAlign::Left, false);
    let targets = q.targets();
    let target_page = state.target_page.min(targets.len().saturating_sub(1) / PAGE);
    for (i, target) in targets.iter().skip(target_page * PAGE).take(PAGE).enumerate() {
        let name = target
            .name_keys
            .iter()
            .map(|k| ui.loc.resolve(k))
            .find(|name| !target.name_keys.contains(name))
            .unwrap_or_else(|| target.original_tag.clone());
        let label = format!("{}{} ({})", if state.draft.target == Some(target.country) { "▶ " } else { "" }, name, target.original_tag);
        button(ui, canvas, format!("intel_mission_target_{}", target.country), &label, rect(22.0, 186.0 + i as f32 * 40.0, 300.0, 33.0));
    }
    pager(ui, canvas, target_page, targets.len(), x + 22.0, y + 478.0, "intel_mission_targets");
    let anchors = state.draft.target.map_or_else(Vec::new, |t| q.anchors(t));
    if state.draft.mission == 0 {
        ui.draw_text(canvas, "hoi_18mbs", "ENGINE_INTEL_MISSION_HOME", rect(348.0, 192.0, 300.0, 62.0), TextAlign::Left, false);
    } else {
        let page = state.anchor_page.min(anchors.len().saturating_sub(1) / PAGE);
        for (i, anchor) in anchors.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let name = ui.loc.resolve(&anchor.name);
            let label = format!("{}{} ({:.1})", if state.draft.state == Some(anchor.state) { "▶ " } else { "" }, name, anchor.strength);
            button(ui, canvas, format!("intel_mission_anchor_{}", anchor.state), &label, rect(348.0, 186.0 + i as f32 * 40.0, 300.0, 33.0));
        }
        pager(ui, canvas, page, anchors.len(), x + 348.0, y + 478.0, "intel_mission_anchors");
    }
    let values = [
        ("ENGINE_INTEL_MISSION_DAILY", format!("+{:.1}", preview.daily_first)),
        ("ENGINE_INTEL_MISSION_DAILY_TENSION", format!("-{:.1}%", preview.daily_second * 100.0)),
        ("ENGINE_INTEL_MISSION_RISK", format!("{:.1}%", preview.detection_chance * 100.0)),
        ("ENGINE_INTEL_MISSION_DEFENSE", format!("{:.1}", preview.target_defense)),
        ("ENGINE_INTEL_MISSION_COVERAGE", format!("{:.1}%", preview.network_coverage * 100.0)),
        ("ENGINE_INTEL_MISSION_INFLUENCE", format!("{:.1}", preview.trade_influence)),
        ("ENGINE_INTEL_MISSION_ACCEPTANCE", format!("+{:.1}", preview.diplomatic_acceptance)),
        ("ENGINE_INTEL_MISSION_TENSION", format!("-{:.1}%", preview.diplomatic_tension_reduction * 100.0)),
    ];
    for (i, (label, value)) in values.iter().enumerate() {
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            &format!("{}: {value}", ui.loc.text(label)),
            rect(680.0, 178.0 + i as f32 * 37.0, 295.0, 32.0),
            TextAlign::Left,
            false,
        );
    }
    ui.draw_text(canvas, "hoi_16mbs", "ENGINE_INTEL_MISSION_STACKING", rect(680.0, 481.0, 295.0, 53.0), TextAlign::Left, false);
    if let Some(reason) = &preview.blocker {
        ui.draw_text(canvas, "hoi_18mbs", error_key(reason), rect(22.0, 535.0, 950.0, 27.0), TextAlign::Left, false);
        disabled(ui, canvas, "intel_mission_assign".into(), "ENGINE_INTEL_MISSION_ASSIGN", rect(752.0, 575.0, 222.0, 30.0), reason);
    } else {
        button(ui, canvas, "intel_mission_assign".into(), "ENGINE_INTEL_MISSION_ASSIGN", rect(752.0, 575.0, 222.0, 30.0));
    }
    if preview.can_recall {
        button(ui, canvas, "intel_mission_recall".into(), "ENGINE_INTEL_MISSION_RECALL", rect(22.0, 575.0, 260.0, 30.0));
    }
}

#[cfg(test)]
#[path = "operative_missions_ui_unit_tests.rs"]
mod tests;
