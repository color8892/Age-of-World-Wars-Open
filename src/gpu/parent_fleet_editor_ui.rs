//! Player GUI for parent fleets, independent of physical ship transfers.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::Action;
use std::collections::BTreeSet;

use crate::query::naval_organization::{ParentFleetPanel, ParentFleetRow};

#[derive(Default)]
pub struct ParentFleetEditorUi {
    pub selected_parent: Option<u32>,
    pub selected_taskforces: BTreeSet<u32>,
    pub selected_admiral: Option<Option<u32>>,
    pub name: String,
    pub pending: bool,
    pub page: usize,
    pub error: Option<String>,
}

impl ParentFleetEditorUi {
    pub fn type_text(&mut self, text: &str) {
        if self.pending {
            return;
        }
        for c in text.chars().filter(|c| !c.is_control()) {
            if self.name.len() + c.len_utf8() <= 256 {
                self.name.push(c);
            }
        }
    }
    pub fn backspace(&mut self) {
        if !self.pending {
            self.name.pop();
        }
    }
}

fn button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, rect: Rect) {
    ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, rect);
    ui.draw_text(canvas, "hoi_16mbs", label, rect, TextAlign::Left, false);
    ui.hits.push(Hit { name: id.into(), rect });
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &ParentFleetEditorUi, panel: &ParentFleetPanel) {
    ui.hits.clear();
    let r = Rect { x: 20.0, y: 80.0, w: canvas.width as f32 - 40.0, h: canvas.height as f32 - 100.0 };
    ui.hits.push(Hit { name: "parent_fleet_window".into(), rect: r });
    let title = ui.loc.text("ENGINE_PARENT_FLEET_TITLE");
    ui.draw_text(canvas, "hoi_18mbs", &title, Rect { h: 30.0, ..r }, TextAlign::Centre, false);
    let coverage =
        ui.loc.text(if panel.hierarchy_known { "ENGINE_PARENT_FLEET_COVERAGE_KNOWN" } else { "ENGINE_PARENT_FLEET_COVERAGE_UNKNOWN" });
    ui.draw_text(canvas, "hoi_16mbs", &coverage, Rect { x: r.x + 12.0, y: r.y + 34.0, w: r.w - 24.0, h: 26.0 }, TextAlign::Left, false);

    let split = r.x + r.w * 0.5;
    let page_size = 5;
    let offset = state.page.saturating_mul(page_size);
    button(ui, canvas, "parent_fleet_close", "×", Rect { x: r.x + r.w - 40.0, y: r.y, w: 32.0, h: 30.0 });
    let name = format!("{}: {} ▌", ui.loc.text("ENGINE_PARENT_FLEET_NAME"), state.name);
    ui.draw_text(canvas, "hoi_16mbs", &name, Rect { x: r.x + 12.0, y: r.y + 64.0, w: r.w - 24.0, h: 30.0 }, TextAlign::Left, false);
    button(ui, canvas, "parent_fleet_prev", "<", Rect { x: r.x + 12.0, y: r.y + r.h - 116.0, w: 64.0, h: 30.0 });
    button(ui, canvas, "parent_fleet_next", ">", Rect { x: r.x + 88.0, y: r.y + r.h - 116.0, w: 64.0, h: 30.0 });
    button(ui, canvas, "parent_fleet_new", "+", Rect { x: r.x + 164.0, y: r.y + r.h - 116.0, w: 64.0, h: 30.0 });
    let trait_note = state.selected_parent.and_then(|id| panel.parents.iter().find(|p| p.id == id)).and_then(|p| trait_summary(p, &ui.loc));
    if let Some(note) = trait_note {
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &note,
            Rect { x: r.x + 248.0, y: r.y + r.h - 116.0, w: (r.w - 260.0).max(0.0), h: 30.0 },
            TextAlign::Left,
            false,
        );
    }
    for (i, parent) in panel.parents.iter().skip(offset).take(page_size).enumerate() {
        let id = format!("parent_fleet_parent_{}", parent.id);
        let assigned = parent.admiral.map(|id| format!("#{id}")).unwrap_or_else(|| "—".into());
        let label = format!(
            "{}#{} · {} {} · {} · {} {}",
            if state.selected_parent == Some(parent.id) { "✓ " } else { "" },
            parent.id,
            ui.loc.text("ENGINE_PARENT_FLEET_ADMIRAL"),
            assigned,
            parent.name,
            parent.taskforces.len(),
            ui.loc.text("ENGINE_PARENT_FLEET_TASKFORCES")
        );
        button(ui, canvas, &id, &label, Rect { x: r.x + 12.0, y: r.y + 100.0 + i as f32 * 36.0, w: split - r.x - 24.0, h: 32.0 });
    }
    for (i, (id, label)) in panel.taskforces.iter().skip(offset).take(page_size).enumerate() {
        let hit = format!("parent_fleet_taskforce_{id}");
        let text = format!("{}TF #{id} · {label}", if state.selected_taskforces.contains(id) { "✓ " } else { "" });
        button(ui, canvas, &hit, &text, Rect { x: split + 8.0, y: r.y + 100.0 + i as f32 * 36.0, w: r.x + r.w - split - 20.0, h: 32.0 });
    }
    for (i, (id, label)) in panel
        .admirals
        .iter()
        .skip(offset.saturating_sub(panel.taskforces.len()))
        .take(page_size.saturating_sub(panel.taskforces.len().saturating_sub(offset).min(page_size)))
        .enumerate()
    {
        let hit = format!("parent_fleet_admiral_{id}");
        let text = format!("{}Admiral #{id} · {label}", if state.selected_admiral == Some(Some(*id)) { "✓ " } else { "" });
        button(
            ui,
            canvas,
            &hit,
            &text,
            Rect {
                x: split + 8.0,
                y: r.y + 100.0 + panel.taskforces.len().saturating_sub(offset).min(page_size) as f32 * 36.0 + i as f32 * 36.0,
                w: r.x + r.w - split - 20.0,
                h: 32.0,
            },
        );
    }
    let skill_note = state.selected_parent.and_then(|id| panel.parents.iter().find(|p| p.id == id)).map(|p| {
        format!(
            "{} {} · {} {} · {}",
            ui.loc.text("ENGINE_ADMIRAL_DAMAGE"),
            p.damage_bonus.as_deref().unwrap_or("?"),
            ui.loc.text("ENGINE_ADMIRAL_DEFENSE"),
            p.defense_bonus.as_deref().unwrap_or("?"),
            ui.loc.text("ENGINE_ADMIRAL_NAMED_SCOPE")
        )
    });
    let note = state.error.as_deref().map(str::to_owned).or(skill_note).unwrap_or_else(|| ui.loc.text("ENGINE_PARENT_FLEET_SCOPE_NOTE"));
    ui.draw_text(canvas, "hoi_16mbs", &note, Rect { x: r.x + 12.0, y: r.y + r.h - 76.0, w: r.w - 24.0, h: 24.0 }, TextAlign::Left, false);
    let controls = [
        ("parent_fleet_create", "ENGINE_PARENT_FLEET_CREATE"),
        ("parent_fleet_rename", "ENGINE_PARENT_FLEET_RENAME"),
        ("parent_fleet_reassign", "ENGINE_PARENT_FLEET_REASSIGN"),
        ("parent_fleet_bind_admiral", "ENGINE_PARENT_FLEET_BIND_ADMIRAL"),
        ("parent_fleet_clear_admiral", "ENGINE_PARENT_FLEET_CLEAR_ADMIRAL"),
        ("parent_fleet_remove", "ENGINE_PARENT_FLEET_REMOVE"),
    ];
    for (i, (id, key)) in controls.iter().enumerate() {
        let label = ui.loc.text(key);
        button(
            ui,
            canvas,
            id,
            &label,
            Rect {
                x: r.x + 10.0 + i as f32 * ((r.w - 20.0) / controls.len() as f32),
                y: r.y + r.h - 42.0,
                w: (r.w - 24.0) / controls.len() as f32,
                h: 30.0,
            },
        );
    }
}

pub fn click(state: &mut ParentFleetEditorUi, panel: &ParentFleetPanel, id: &str) -> Result<Option<Action>, String> {
    if state.pending {
        return Ok(None);
    }
    state.selected_parent = state.selected_parent.filter(|p| panel.parents.iter().any(|row| row.id == *p));
    state.selected_taskforces.retain(|tf| panel.taskforces.iter().any(|(id, _)| id == tf));
    state.selected_admiral = state.selected_admiral.filter(|choice| choice.is_none_or(|a| panel.admirals.iter().any(|(id, _)| *id == a)));
    match id {
        "parent_fleet_prev" => {
            state.page = state.page.saturating_sub(1);
            return Ok(None);
        }
        "parent_fleet_next" => {
            let max = panel.parents.len().max(panel.taskforces.len() + panel.admirals.len());
            state.page = (state.page + 1).min(max.saturating_sub(1) / 5);
            return Ok(None);
        }
        "parent_fleet_new" => {
            state.selected_parent = None;
            state.selected_admiral = None;
            state.name.clear();
            return Ok(None);
        }
        "parent_fleet_remove" => {
            return Ok(Some(Action::ParentFleetRemove { parent: state.selected_parent.ok_or("Select an owned parent fleet")? }));
        }
        "parent_fleet_create" => {
            let name = state.name.trim();
            if name.is_empty() {
                return Err("Enter a parent fleet name".into());
            }
            if state.selected_taskforces.is_empty() {
                return Err("Select at least one physical task force".into());
            }
            return Ok(Some(Action::ParentFleetCreate {
                name: name.to_owned(),
                taskforces: state.selected_taskforces.iter().copied().collect(),
            }));
        }
        "parent_fleet_rename" => {
            let parent = state.selected_parent.ok_or("Select an owned parent fleet")?;
            let name = state.name.trim();
            if name.is_empty() {
                return Err("Enter a parent fleet name".into());
            }
            return Ok(Some(Action::ParentFleetRename { parent, name: name.to_owned() }));
        }
        "parent_fleet_reassign" => {
            let parent = state.selected_parent.ok_or("Select an owned parent fleet")?;
            if state.selected_taskforces.is_empty() {
                return Err("Select at least one physical task force".into());
            }
            return Ok(Some(Action::ParentFleetReassign { parent, taskforces: state.selected_taskforces.iter().copied().collect() }));
        }
        "parent_fleet_bind_admiral" => {
            let parent = state.selected_parent.ok_or("Select an owned parent fleet")?;
            let admiral = state.selected_admiral.flatten().ok_or("Select an eligible admiral")?;
            return Ok(Some(Action::ParentFleetAdmiral { parent, admiral: Some(admiral) }));
        }
        "parent_fleet_clear_admiral" => {
            return Ok(Some(Action::ParentFleetAdmiral {
                parent: state.selected_parent.ok_or("Select an owned parent fleet")?,
                admiral: None,
            }));
        }
        _ => {}
    }
    if let Some(parent) =
        id.strip_prefix("parent_fleet_parent_").and_then(|s| s.parse::<u32>().ok()).and_then(|id| panel.parents.iter().find(|p| p.id == id))
    {
        state.selected_parent = Some(parent.id);
        state.name = parent.name.clone();
        state.selected_admiral = Some(parent.admiral);
        state.selected_taskforces.clear();
    } else if let Some(tf) = id
        .strip_prefix("parent_fleet_taskforce_")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|id| panel.taskforces.iter().any(|(tf, _)| tf == id))
    {
        if !state.selected_taskforces.insert(tf) {
            state.selected_taskforces.remove(&tf);
        }
    } else if let Some(admiral) = id
        .strip_prefix("parent_fleet_admiral_")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|id| panel.admirals.iter().any(|(a, _)| a == id))
    {
        state.selected_admiral = Some(Some(admiral));
    }
    Ok(None)
}

fn trait_summary(row: &ParentFleetRow, loc: &crate::assets::loc::Loc) -> Option<String> {
    let (applied, unknown) = row.trait_status?;
    let mut parts = vec![
        format!("{} {}", loc.text("ENGINE_ADMIRAL_TRAITS_APPLIED"), applied),
        format!("{} {}", loc.text("ENGINE_ADMIRAL_TRAITS_PENDING"), unknown),
    ];
    parts.extend(
        row.trait_bonuses
            .iter()
            .take(3)
            .map(|(key, value)| format!("{} {}", loc.text(&format!("MODIFIER_{}", key.to_ascii_uppercase())), value)),
    );
    if row.trait_bonuses.len() > 3 {
        parts.push(format!("+{}", row.trait_bonuses.len() - 3));
    }
    Some(parts.join(" · "))
}

#[cfg(test)]
#[path = "parent_fleet_editor_ui_unit_tests.rs"]
mod tests;
