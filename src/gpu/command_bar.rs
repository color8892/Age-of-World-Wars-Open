//! The command bar shown under the map while divisions are selected: the
//! game's own battle-plan and ability icons for the orders the engine has.

use crate::assets::gui::TextAlign;
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};

/// What a button asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// Draw an offensive line off a front line: click the objective
    /// provinces, Enter or right click to finish (key X).
    DrawOffence,
    /// Draw a front line along a border (key Z).
    DrawDefence,
    /// Draw a spearhead: a route one province wide (key Shift+X).
    DrawSpearhead,
    /// Draw a fallback line in our own land.
    DrawFallback,
    /// Pick controlled provinces for an area-defence order.
    DrawAreaDefense,
    /// Cycle the explicitly selected front/offensive parent while drawing an advance.
    CycleParent,
    /// The execute button: front lines deploy, the next advance starts.
    Execute,
    /// Stop executing the plans.
    StopPlans,
    /// March to a province (click it).
    Move,
    /// Hold the current provinces.
    Hold,
    /// The force-attack directive (command power).
    ForceAttack,
    /// The last-stand directive (command power).
    LastStand,
    /// Put the selection into a new army.
    Assign,
    /// Give the selection back to the AI.
    Unassign,
    /// Field exercise for the selection's army.
    Exercise,
    /// Delete the battle plans the selected divisions are in.
    DeletePlan,
    /// Deselect.
    Clear,
}

/// (command, sprite, id) in display order.
pub const BUTTONS: [(Cmd, &str, &str); 17] = [
    (Cmd::DrawDefence, "GFX_BPT_order_draw_defence_btn", "drawdefence"),
    (Cmd::DrawOffence, "GFX_BPT_order_draw_offence_btn", "drawoffence"),
    (Cmd::DrawSpearhead, "GFX_BPT_order_draw_blitz_btn", "drawspearhead"),
    (Cmd::DrawFallback, "GFX_BPT_order_draw_fallback_btn", "drawfallback"),
    (Cmd::DrawAreaDefense, "GFX_BPT_order_area_defense_btn", "drawarea"),
    (Cmd::CycleParent, "GFX_BPT_order_assign_units_btn", "parent"),
    (Cmd::Execute, "GFX_execute_button_play", "execute"),
    (Cmd::StopPlans, "GFX_execute_button_stop", "stopplans"),
    (Cmd::Move, "GFX_BPT_order_reshape_btn", "move"),
    (Cmd::Hold, "GFX_BPT_order_area_defense_btn", "hold"),
    (Cmd::ForceAttack, "GFX_ability_force_attack", "force"),
    (Cmd::LastStand, "GFX_ability_last_stand", "laststand"),
    (Cmd::Assign, "GFX_BPT_order_assign_units_btn", "assign"),
    (Cmd::Unassign, "GFX_BPT_order_unassign_units_btn", "unassign"),
    (Cmd::Exercise, "GFX_exercise_icon", "exercise"),
    (Cmd::DeletePlan, "GFX_BPT_order_delete_btn", "deleteplan"),
    (Cmd::Clear, "GFX_remove_icon", "clear"),
];

const SIZE: f32 = 40.0;
const GAP: f32 = 6.0;

/// The command a button name stands for.
pub fn click(button: &str) -> Option<Cmd> {
    let id = button.strip_prefix("cmdbar_")?;
    BUTTONS.iter().find(|(_, _, i)| *i == id).map(|(c, _, _)| *c)
}

/// The bar's rectangle for a canvas of this size.
pub fn bar_rect(canvas_w: f32, canvas_h: f32) -> Rect {
    let w = 820.0;
    Rect { x: ((canvas_w - w) / 2.0 - 40.0).max(8.0), y: canvas_h - 112.0, w, h: 100.0 }
}

/// Draws the bar: the selection summary on top, the order icons below.
/// `active` is the order waiting for a map click, if any.
pub fn draw(ui: &mut Ui, canvas: &mut Image, summary: &str, active: Option<Cmd>) {
    let bar = bar_rect(canvas.width as f32, canvas.height as f32);
    ui.hits.push(Hit { name: "cmdbar_window".into(), rect: bar });
    ui.draw_surface_sprite(canvas, "GFX_tiled_plain_bg", 1, bar);
    let line_h = ui.font("hoi_16mbs").map_or(16, |f| f.line_height) as f32;
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        summary,
        Rect { x: bar.x + 14.0, y: bar.y + 8.0, w: bar.w - 28.0, h: line_h },
        TextAlign::Left,
        false,
    );
    let total = BUTTONS.len() as f32 * SIZE + (BUTTONS.len() as f32 - 1.0) * GAP;
    let x0 = bar.x + (bar.w - total) / 2.0;
    let y = bar.y + bar.h - SIZE - 12.0;
    let mut hovered_tip = None;
    for (i, (cmd, sprite, id)) in BUTTONS.iter().enumerate() {
        let r = Rect { x: x0 + i as f32 * (SIZE + GAP), y, w: SIZE, h: SIZE };
        let name = format!("cmdbar_{id}");
        let hovered = ui.hovered.as_deref() == Some(name.as_str());
        let lit = hovered || active == Some(*cmd);
        ui.draw_sprite(canvas, sprite, if lit { 2 } else { 1 }, r);
        ui.hits.push(Hit { name, rect: r });
        if hovered {
            hovered_tip = Some((r, *id));
        }
    }
    if let Some((r, id)) = hovered_tip {
        let title = ui.loc.text(&format!("ENGINE_CMD_{}", id.to_uppercase()));
        let hint = ui.loc.text(&format!("ENGINE_CMD_{}_HINT", id.to_uppercase()));
        // Above the bar, so it does not cover the summary line.
        super::draw_tooltip(ui, canvas, r.x - 40.0, bar.y - 52.0, &format!("{title}\n{hint}"));
    }
}

#[cfg(test)]
#[path = "command_bar_unit_tests.rs"]
mod tests;
