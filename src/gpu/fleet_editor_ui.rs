//! Player-owned physical ship selection, new fleets and transfers to an existing fleet.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::{player::Action, view::presentation::NavalYardView};
use std::collections::BTreeSet;
#[derive(Default)]
pub struct FleetEditorUi {
    pub ships: BTreeSet<u64>,
    pub page: usize,
    pub create: bool,
    pub port: Option<u32>,
    pub destination: Option<u32>,
    pub pending: bool,
    pub error: Option<String>,
}
const ROWS: usize = 7;
fn button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect) {
    ui.draw_surface_sprite(canvas, "GFX_standard_button_142", 1, r);
    ui.draw_text(canvas, "hoi_16mbs", label, r, TextAlign::Left, false);
    ui.hits.push(Hit { name: id.into(), rect: r });
}
pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &FleetEditorUi, yard: &NavalYardView, fleets: &[(u32, u32)]) {
    ui.hits.clear();
    let r = Rect { x: 20.0, y: 80.0, w: canvas.width as f32 - 40.0, h: canvas.height as f32 - 100.0 };
    super::ui_helpers::fill_rect(canvas, r, [27, 31, 28, 255]);
    ui.hits.push(Hit { name: "fleet_editor_window".into(), rect: r });
    let title = ui.loc.text("ENGINE_FLEET_EDITOR");
    ui.draw_text(canvas, "hoi_18mbs", &title, Rect { h: 30.0, ..r }, TextAlign::Centre, false);
    let mode = ui.loc.text(if state.create { "ENGINE_FLEET_CREATE" } else { "ENGINE_FLEET_TRANSFER" });
    button(ui, canvas, "fleet_editor_mode", &mode, Rect { x: r.x + 12.0, y: r.y + 35.0, w: 260.0, h: 30.0 });
    let target = if state.create {
        format!(
            "{} {}",
            ui.loc.text("ENGINE_FLEET_PORT"),
            state.port.or_else(|| yard.ports.first().map(|p| p.0)).map_or("???".into(), |p| p.to_string())
        )
    } else {
        state.destination.map_or_else(|| ui.loc.text("ENGINE_FLEET_RESERVE"), |id| format!("{} #{id}", ui.loc.text("ENGINE_FLEET_TARGET")))
    };
    button(ui, canvas, "fleet_editor_destination", &target, Rect { x: r.x + 280.0, y: r.y + 35.0, w: r.w - 292.0, h: 30.0 });
    let pages = yard.ships.len().div_ceil(ROWS).max(1);
    let page = state.page.min(pages - 1);
    for (index, ship) in yard.ships.iter().skip(page * ROWS).take(ROWS).enumerate() {
        let label = format!(
            "{}#{} {} · {} · {:.0}/{:.0}",
            if state.ships.contains(&ship.id) { "✓ " } else { "" },
            ship.id,
            ui.loc.resolve(&ship.name),
            ship.status,
            ship.hp,
            ship.hp_max
        );
        button(
            ui,
            canvas,
            &format!("fleet_editor_ship_{}", ship.id),
            &label,
            Rect { x: r.x + 12.0, y: r.y + 80.0 + index as f32 * 40.0, w: r.w - 24.0, h: 34.0 },
        );
    }
    let y = r.y + r.h - 70.0;
    let info =
        state.error.clone().unwrap_or_else(|| format!("{} · {} {}", state.ships.len(), ui.loc.text("ENGINE_FLEET_TARGETS"), fleets.len()));
    ui.draw_text(canvas, "hoi_16mbs", &info, Rect { x: r.x + 12.0, y: y - 32.0, w: r.w - 24.0, h: 30.0 }, TextAlign::Left, false);
    for (i, (id, key)) in [
        ("fleet_editor_prev", "ENGINE_SAVEDLG_PREV"),
        ("fleet_editor_next", "ENGINE_SAVEDLG_NEXT"),
        ("fleet_editor_submit", "ENGINE_NAME_CONFIRM"),
        ("fleet_editor_close", "ENGINE_CLOSE"),
    ]
    .iter()
    .enumerate()
    {
        let label = ui.loc.text(key);
        button(ui, canvas, id, &label, Rect { x: r.x + 12.0 + i as f32 * 150.0, y, w: 140.0, h: 30.0 });
    }
}
pub fn click(state: &mut FleetEditorUi, yard: &NavalYardView, fleets: &[(u32, u32)], id: &str) -> Result<Option<Action>, String> {
    if state.pending {
        return Ok(None);
    }
    state.ships.retain(|id| yard.ships.iter().any(|ship| ship.id == *id));
    match id {
        "fleet_editor_mode" => {
            state.create = !state.create;
            state.error = None;
        }
        "fleet_editor_prev" => state.page = state.page.saturating_sub(1),
        "fleet_editor_next" => state.page = (state.page + 1).min(yard.ships.len().div_ceil(ROWS).saturating_sub(1)),
        "fleet_editor_destination" => {
            if state.create {
                state.port = state
                    .port
                    .and_then(|port| yard.ports.iter().position(|p| p.0 == port))
                    .and_then(|i| yard.ports.get(i + 1))
                    .or_else(|| yard.ports.first())
                    .map(|p| p.0);
            } else {
                state.destination = state
                    .destination
                    .and_then(|fleet| fleets.iter().position(|f| f.0 == fleet))
                    .and_then(|i| fleets.get(i + 1))
                    .map(|f| f.0)
                    .or_else(|| if state.destination.is_none() { fleets.first().map(|f| f.0) } else { None });
            }
        }
        "fleet_editor_submit" => {
            if state.ships.is_empty() {
                return Err("Select at least one physical ship".into());
            }
            let ships = state.ships.iter().copied().collect();
            return if state.create {
                Ok(Some(Action::FleetCreate {
                    port: state.port.or_else(|| yard.ports.first().map(|p| p.0)).ok_or("No available port")?,
                    ships,
                }))
            } else {
                Ok(Some(Action::FleetTransfer { ships, fleet_id: state.destination }))
            };
        }
        _ => {
            if let Some(id) =
                id.strip_prefix("fleet_editor_ship_").and_then(|id| id.parse().ok()).filter(|id| yard.ships.iter().any(|s| s.id == *id))
                && !state.ships.insert(id)
            {
                state.ships.remove(&id);
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
#[path = "fleet_editor_ui_unit_tests.rs"]
mod tests;
