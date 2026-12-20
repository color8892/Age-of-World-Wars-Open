//! Navigation tabs of our own interface (`ui/interface/topbar.gui`).
//! Each item is a button named as `PANEL_BUTTONS` opens panels by; the item of
//! the open panel shows its indicator pill and the filled icon.
use super::{army_ui, construction_ui, diplomacy_ui, navy_air_ui, politics_ui, production_ui, research_ui};
use crate::assets::ui::Ui;

/// (button, panel it opens, Material Symbols icon).
pub(super) const ITEMS: &[(&str, &str, &str)] = &[
    ("technology_button", research_ui::PANEL, "science"),
    ("production_button", production_ui::PANEL, "factory"),
    ("construction_button", construction_ui::PANEL, "construction"),
    ("diplomacy_button", diplomacy_ui::PANEL, "handshake"),
    ("army_button", army_ui::PANEL, "shield"),
    ("navy_button", navy_air_ui::NAVY_PANEL, "directions_boat"),
    ("air_button", navy_air_ui::AIR_PANEL, "flight"),
    ("politics_button", politics_ui::PANEL, "account_balance"),
];

/// Light the item whose panel is open; every other item shows the plain icon.
pub(super) fn sync(ui: &mut Ui, panel: Option<&str>) {
    for &(button, target, icon) in ITEMS {
        let selected = panel == Some(target);
        let indicator = format!("{button}_indicator");
        if selected {
            ui.hidden.remove(&indicator);
        } else {
            ui.hidden.insert(indicator);
        }
        let sprite = if selected { format!("GFX_m3_icon_{icon}_selected") } else { format!("GFX_m3_icon_{icon}") };
        ui.set_sprite_image_override(&format!("{button}_icon"), &sprite, 1);
    }
}

#[cfg(test)]
#[path = "bottom_nav_unit_tests.rs"]
mod tests;
