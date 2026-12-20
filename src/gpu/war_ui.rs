//! The war overview (`waroverview_window.gui`): one side lists the player's
//! faction, the other the countries it is fighting. Warscore, surrender
//! progress, wargoal columns and casualty counts are not modelled.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::Element;
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use std::collections::HashMap;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "waroverview_window";

/// Elements for what the engine does not have: warscore, its progress bar,
/// the war dropdown, the participant filters, and the unmodelled columns'
/// header buttons.
const HIDDEN: &[&str] = &[
    "warscore_progressbar_disabled",
    "warscore_progressbar",
    "warscore_progressbar_frame",
    "waroverview_wars_box",
    "filter_minors",
    "filter_capitulated",
    "filter_callable",
    "attacker_wargoal",
    "attacker_capitulation",
    "attacker_warscore",
    "defender_wargoal",
    "defender_capitulation",
    "defender_warscore",
    // Per-entry columns with no modelled data behind them. `keyed` leaves
    // these unrenamed so the hidden set applies to every row.
    "call",
    "surrender_flag",
    "surrender_progressbar",
    "surrender_progress_frame",
    "wargoal",
    "major_country_overlay",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// One country on a side of the war.
pub struct Side {
    pub country: u16,
    pub name: String,
    pub flag: Option<Rc<Image>>,
    pub divisions: crate::intel_visibility::IntelCount,
    /// Civilian and military factories.
    pub ic: crate::intel_visibility::IntelCount,
}

/// The player's wars: its faction on one side, its enemies on the other.
pub struct War {
    pub header: String,
    pub own: Vec<Side>,
    pub enemies: Vec<Side>,
    pub own_divisions: crate::intel_visibility::IntelCount,
    pub enemy_divisions: crate::intel_visibility::IntelCount,
}

/// The countries at war with `player`, with the player's faction on its side.
/// None when the player is at peace.
pub fn build(
    ui: &Ui,
    view: Option<&crate::view::presentation::WarView>,
    front: &mut super::frontend::Frontend,
    game_dir: &std::path::Path,
) -> Option<War> {
    let view = view?;
    let mut side = |countries: &[crate::view::presentation::CountryMilitaryView]| -> Vec<Side> {
        countries
            .iter()
            .map(|m| Side {
                country: m.appearance.country,
                name: super::labels::country_name(&ui.loc, Some(&m.appearance)),
                flag: front.live_flag(game_dir, &m.appearance),
                divisions: m.divisions.clone(),
                ic: m.factories.clone(),
            })
            .collect()
    };
    let header = if view.enemy_count == 1 {
        format!("與{}的戰爭", super::labels::country_name(&ui.loc, view.first_enemy.as_ref()))
    } else {
        format!("與 {} 個國家交戰中", view.enemy_count)
    };
    Some(War {
        header,
        own: side(&view.own),
        enemies: side(&view.enemies),
        own_divisions: view.own_divisions.clone(),
        enemy_divisions: view.enemy_divisions.clone(),
    })
}

pub fn prepare(ui: &mut Ui) {
    for grid in ["attacker_grid", "defender_grid"] {
        ui.clickable.insert(grid.into());
    }
}

fn draw_side(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, at: Rect, rows: &[Side], prefix: &str) {
    let Some(entry) = windows.get("war_ally_entry") else { return };
    for (i, s) in rows.iter().enumerate() {
        let key = format!("{}{}", prefix, s.country);
        let mut e = keyed(entry, &key, &[HIDDEN]);
        if let Some(flag) = &s.flag {
            ui.image_overrides.insert(format!("war_country_{}", s.country), flag.clone());
        }
        if let Some(b) = find_mut(&mut e, &format!("country_flag_{key}")) {
            b.name = format!("war_country_{}", s.country);
            // The override draws at the element's size; the vanilla sprite is
            // a masked flag whose file is larger than the entry's row.
            b.size = (crate::assets::gui::Len::Px(41.0), crate::assets::gui::Len::Px(26.0));
            ui.clickable.insert(b.name.clone());
        }
        ui.text_overrides.insert(format!("country_name_{key}"), s.name.clone());
        ui.text_overrides.insert(format!("divisions_{key}"), s.divisions.to_string());
        ui.text_overrides.insert(format!("ic_{key}"), s.ic.to_string());
        ui.text_overrides.insert(format!("warscore_{key}"), String::new());
        ui.text_overrides.insert(format!("casualties_{key}"), String::new());
        ui.draw_element(canvas, &e, Rect { x: at.x + 2.0, y: at.y + 42.0 * i as f32, w: 552.0, h: 41.0 });
    }
}

/// The panel's texts, set before its window is drawn.
pub fn set_summary(ui: &mut Ui, w: &War) {
    ui.text_overrides.insert("header_desc".into(), w.header.clone());
    let own_total = &w.own_divisions;
    let enemy_total = &w.enemy_divisions;
    ui.text_overrides.insert("attacker_fielded_man".into(), format!("我方兵力：{own_total} 個師"));
    ui.text_overrides.insert("defender_fielded_man".into(), format!("敵方兵力：{enemy_total} 個師"));
    ui.text_overrides.insert("attacker_losses".into(), String::new());
    ui.text_overrides.insert("defender_losses".into(), String::new());
}

/// The two participant lists.
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, w: &War) {
    let attacker = layout_of(ui, "attacker_grid");
    let defender = layout_of(ui, "defender_grid");
    ui.clickable.remove("attacker_grid");
    ui.clickable.remove("defender_grid");
    if let Some(at) = attacker {
        draw_side(ui, canvas, windows, at, &w.own, "a");
    }
    if let Some(at) = defender {
        draw_side(ui, canvas, windows, at, &w.enemies, "d");
    }
}

/// A click on a participant's flag: that country (in the diplomacy panel).
pub fn click(button: &str) -> Option<u16> {
    button.strip_prefix("war_country_")?.parse().ok()
}
