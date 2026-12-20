//! Unicode army/group rename dialog; errors keep the user's draft intact.
use crate::assets::{
    gui::TextAlign,
    image::Image,
    ui::{Hit, Rect, Ui},
};
use crate::player::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Army(u32),
    Group(u32),
}

pub struct NameEditUi {
    pub target: Target,
    pub text: String,
    pub pending: bool,
    pub error: Option<String>,
}

impl NameEditUi {
    pub fn new(target: Target, text: String) -> Self {
        Self { target, text, pending: false, error: None }
    }

    pub fn type_text(&mut self, input: &str) {
        if self.pending {
            return;
        }
        // Count Unicode scalar values, matching the authoritative army-name contract.
        let available = 128usize.saturating_sub(self.text.chars().count());
        self.text.extend(input.chars().filter(|c| !c.is_control()).take(available));
        self.error = None;
    }

    pub fn backspace(&mut self) {
        if !self.pending {
            self.text.pop();
            self.error = None;
        }
    }
    pub fn clear(&mut self) {
        if !self.pending {
            self.text.clear();
            self.error = None;
        }
    }

    pub fn action(&self) -> Result<Action, String> {
        if self.pending {
            return Err("ENGINE_NAME_PENDING".into());
        }
        let name = self.text.trim();
        if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
            return Err("ENGINE_NAME_INVALID".into());
        }
        Ok(match self.target {
            Target::Army(army_id) => Action::ArmyRename { army_id, name: name.into() },
            Target::Group(group_id) => Action::ArmyGroupRename { group_id, name: name.into() },
        })
    }
}

fn fill(canvas: &mut Image, r: Rect, color: [u8; 4]) {
    super::ui_helpers::fill_rect(canvas, r, color);
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, state: &NameEditUi) {
    ui.hits.clear();
    let w = (canvas.width as f32 - 32.0).min(650.0);
    let r = Rect { x: (canvas.width as f32 - w) / 2.0, y: (canvas.height as f32 - 235.0) / 2.0, w, h: 235.0 };
    fill(canvas, r, [30, 34, 31, 255]);
    ui.hits.push(Hit { name: "name_edit_window".into(), rect: r });
    let title = ui.loc.text(match state.target {
        Target::Army(_) => "ENGINE_NAME_ARMY",
        Target::Group(_) => "ENGINE_NAME_GROUP",
    });
    ui.draw_text(canvas, "hoi_16mbs", &title, Rect { x: r.x + 14.0, y: r.y + 10.0, w: r.w - 28.0, h: 26.0 }, TextAlign::Left, false);
    let input = Rect { x: r.x + 14.0, y: r.y + 48.0, w: r.w - 28.0, h: 60.0 };
    fill(canvas, input, [15, 19, 17, 255]);
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        &format!("{}|", state.text),
        Rect { x: input.x + 8.0, y: input.y + 8.0, w: input.w - 16.0, h: input.h - 16.0 },
        TextAlign::Left,
        true,
    );
    let hint = state
        .error
        .as_deref()
        .map(|e| if e.starts_with("ENGINE_") { ui.loc.text(e) } else { e.into() })
        .unwrap_or_else(|| ui.loc.text(if state.pending { "ENGINE_NAME_PENDING" } else { "ENGINE_NAME_HINT" }));
    ui.draw_text(canvas, "hoi_16mbs", &hint, Rect { x: r.x + 14.0, y: r.y + 118.0, w: r.w - 28.0, h: 52.0 }, TextAlign::Left, true);
    for (id, key, x, enabled) in [
        ("name_edit_confirm", "ENGINE_NAME_CONFIRM", r.x + 14.0, state.action().is_ok()),
        ("name_edit_cancel", "ENGINE_NAME_CANCEL", r.x + r.w - 164.0, !state.pending),
    ] {
        let at = Rect { x, y: r.y + r.h - 48.0, w: 150.0, h: 32.0 };
        fill(canvas, at, if enabled { [73, 67, 46, 255] } else { [42, 42, 39, 255] });
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &ui.loc.text(key),
            Rect { x: at.x + 8.0, y: at.y + 5.0, w: at.w - 16.0, h: 22.0 },
            TextAlign::Left,
            false,
        );
        if enabled {
            ui.hits.push(Hit { name: id.into(), rect: at });
        }
    }
}

#[cfg(test)]
#[path = "name_edit_ui_unit_tests.rs"]
mod tests;
