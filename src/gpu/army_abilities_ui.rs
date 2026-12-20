//! Paid army abilities menu using semantic views and actual command requests.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::sim::ArmyAbilityScope;
use crate::view::army_abilities::ArmyAbilitiesPanel;

#[derive(Clone)]
pub enum Pending {
    Activate { scope: ArmyAbilityScope, ability: String },
}

#[derive(Default)]
pub struct ArmyAbilitiesUi {
    pub open: bool,
    pub dirty: bool,
    pub version: Option<u64>,
    pub view: ArmyAbilitiesPanel,
    pub scope: usize,
    pub scope_page: usize,
    pub ability_page: usize,
    pub requested: Option<Pending>,
    pub pending: Option<Pending>,
    pub feedback: String,
}
impl ArmyAbilitiesUi {
    pub fn handle_action(&mut self, name: &str) -> bool {
        match name {
            "army_abilities_open" => {
                self.open = true;
                self.dirty = true;
                self.feedback.clear();
            }
            "army_abilities_close" => self.open = false,
            "army_abilities_scope_prev" => self.scope_page = self.scope_page.saturating_sub(1),
            "army_abilities_scope_next" => self.scope_page = (self.scope_page + 1).min(self.view.scopes.len().saturating_sub(1) / 8),
            "army_abilities_prev" => self.ability_page = self.ability_page.saturating_sub(1),
            "army_abilities_next" => {
                if let Some(scope) = self.view.scopes.get(self.scope) {
                    self.ability_page = (self.ability_page + 1).min(scope.abilities.len().saturating_sub(1) / 5);
                }
            }
            _ => {
                if let Some(id) = name.strip_prefix("army_abilities_scope_").and_then(|id| id.parse::<usize>().ok()) {
                    if id < self.view.scopes.len() {
                        self.scope = id;
                        self.ability_page = 0;
                        self.feedback.clear();
                    }
                } else if let Some(id) = name.strip_prefix("army_abilities_use_").and_then(|id| id.parse::<usize>().ok()) {
                    if self.pending.is_none()
                        && self.requested.is_none()
                        && let Some(scope) = self.view.scopes.get(self.scope)
                        && let Some(ability) = scope.abilities.get(id)
                        && ability.blocked.is_none()
                        && let Ok(command_scope) = ArmyAbilityScope::from_player(&scope.kind, scope.id)
                    {
                        self.requested = Some(Pending::Activate { scope: command_scope, ability: ability.id.clone() });
                    }
                } else {
                    return false;
                }
            }
        }
        true
    }

    pub fn refresh(&mut self, view: ArmyAbilitiesPanel, version: u64, loc: &crate::assets::loc::Loc) {
        self.view = view;
        self.version = Some(version);
        self.dirty = false;
        self.scope = self.scope.min(self.view.scopes.len().saturating_sub(1));
        self.scope_page = self.scope_page.min(self.view.scopes.len().saturating_sub(1) / 8);
        if let Some(Pending::Activate { scope, ability }) = self.pending.take() {
            let row = self.view.scopes.iter().find(|s| s.kind == scope.kind() && s.id == scope.id());
            let applied = if ability.starts_with("hq_deploy:") {
                row.is_some_and(|s| s.abilities.iter().any(|a| a.id == "hq_withdraw"))
            } else if let Some(id) = ability.strip_prefix("ability_cancel:") {
                row.is_some_and(|s| {
                    !s.abilities.iter().any(|a| a.id == ability)
                        && s.abilities.iter().find(|a| a.id == id).is_none_or(|a| a.active_hours_left == 0)
                })
            } else if ability == "hq_withdraw" {
                row.is_some_and(|s| s.abilities.iter().find(|a| a.id == ability).is_none_or(|a| a.blocked.is_some()))
            } else if ability.starts_with("hq_proximity:") || ability.starts_with("hq_root:") {
                row.is_some_and(|s| s.abilities.iter().any(|a| a.id == ability && a.strength_per_mille == 1000))
            } else {
                row.and_then(|s| s.abilities.iter().find(|a| a.id == ability)).is_some_and(|a| a.active_hours_left > 0)
            };
            self.feedback = loc.text(if applied { "ENGINE_ABILITIES_APPLIED" } else { "ENGINE_ABILITIES_NOT_APPLIED" });
        }
    }
}

fn text(ui: &mut Ui, canvas: &mut Image, value: &str, r: Rect) {
    ui.draw_text(canvas, "hoi_16mbs", value, r, TextAlign::Left, true);
}
fn fill(canvas: &mut Image, r: Rect, color: [u8; 4]) {
    super::ui_helpers::fill_rect(canvas, r, color);
}
fn button(ui: &mut Ui, canvas: &mut Image, id: &str, label: &str, r: Rect, enabled: bool) {
    ui.control_states.insert(id.into(), (r, enabled, crate::automation::plain_text(label)));
    let color = if !enabled {
        [30, 30, 30, 255]
    } else if ui.hovered.as_deref() == Some(id) {
        [90, 78, 52, 255]
    } else {
        [48, 43, 34, 255]
    };
    fill(canvas, r, color);
    text(ui, canvas, label, r);
    if enabled {
        ui.hits.push(Hit { name: id.into(), rect: r });
    }
}
pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &ArmyAbilitiesUi) {
    if !state.open {
        return;
    }
    let x = ((canvas.width as f32 - 990.0) / 2.0).max(8.0);
    let y = 100.0;
    let r = |dx, dy, w, h| Rect { x: x + dx, y: y + dy, w, h };
    ui.clear_controls();
    ui.hits.push(Hit {
        name: "army_abilities_backdrop".into(),
        rect: Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 },
    });
    fill(canvas, r(-12.0, -12.0, 984.0, 568.0), [26, 29, 27, 255]);
    let title = ui.loc.text("ENGINE_ABILITIES_TITLE");
    let close = ui.loc.text("ENGINE_ABILITIES_CLOSE");
    text(ui, canvas, &title, r(0.0, 0.0, 830.0, 24.0));
    button(ui, canvas, "army_abilities_close", &close, r(850.0, 0.0, 110.0, 24.0), true);
    text(ui, canvas, &format!("CP {:.1} · hour {}", state.view.command_power as f64 / 100.0, state.view.hour), r(0.0, 30.0, 960.0, 24.0));
    button(ui, canvas, "army_abilities_scope_prev", "◀", r(0.0, 62.0, 36.0, 24.0), state.scope_page > 0);
    button(ui, canvas, "army_abilities_scope_next", "▶", r(42.0, 62.0, 36.0, 24.0), (state.scope_page + 1) * 8 < state.view.scopes.len());
    for (index, scope) in state.view.scopes.iter().enumerate().skip(state.scope_page * 8).take(8) {
        let commander = scope.commander_name_key.as_deref().map(|key| ui.loc.resolve(key)).unwrap_or_default();
        let label = format!("{} #{} {} · {}", scope.kind, scope.id, scope.name, commander);
        button(ui, canvas, &format!("army_abilities_scope_{index}"), &label, r(0.0, 96.0 + (index % 8) as f32 * 38.0, 325.0, 32.0), true);
    }
    if let Some(scope) = state.view.scopes.get(state.scope) {
        text(ui, canvas, &format!("{} · {} battalions", scope.name, scope.battalions), r(345.0, 62.0, 610.0, 24.0));
        button(ui, canvas, "army_abilities_prev", "◀", r(870.0, 62.0, 36.0, 24.0), state.ability_page > 0);
        button(ui, canvas, "army_abilities_next", "▶", r(912.0, 62.0, 36.0, 24.0), (state.ability_page + 1) * 5 < scope.abilities.len());
        for (index, ability) in scope.abilities.iter().enumerate().skip(state.ability_page * 5).take(5) {
            let dy = 100.0 + (index % 5) as f32 * 76.0;
            let name = ui.loc.resolve(&ability.name_key);
            let cost = ability.cost_cp.map(|cp| format!("{:.1}", cp as f64 / 100.0)).unwrap_or_else(|| "???".into());
            let detail = if ability.active_hours_left > 0 {
                format!("{name} · {}h · {}%", ability.active_hours_left, ability.strength_per_mille / 10)
            } else {
                format!("{name} · CP {cost} · {}h", ability.duration_hours.unwrap_or(0))
            };
            button(
                ui,
                canvas,
                &format!("army_abilities_use_{index}"),
                &detail,
                r(345.0, dy, 610.0, 28.0),
                ability.blocked.is_none() && state.pending.is_none() && state.requested.is_none(),
            );
            if let Some(reason) = &ability.blocked {
                text(ui, canvas, reason, r(345.0, dy + 30.0, 610.0, 34.0));
            }
        }
    }
    text(ui, canvas, &state.feedback, r(0.0, 500.0, 960.0, 40.0));
}

#[cfg(test)]
#[path = "army_abilities_ui_unit_tests.rs"]
mod tests;
