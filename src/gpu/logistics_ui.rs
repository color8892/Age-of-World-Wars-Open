//! The logistics panel (`countrylogisticsview.gui`): per equipment type what
//! the lines make, what the army lacks, the balance and the stockpile; fuel;
//! and factory use.

use super::production_ui::equipment_art;
use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, Len};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui, draw_image};
pub use crate::query::economy_ui::supply_shortage;
use crate::render::Snapshot;
use crate::sim::EquipmentType;
use std::collections::HashMap;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "countrylogisticsview";

/// Elements for what the engine does not have: resources, fuel priorities
/// and the history charts.
const HIDDEN: &[&str] = &[
    "resource_strip_container",
    "resources_grid",
    "efficiency_progressbar",
    "status_progress_marker",
    "army_info",
    "navy_info",
    "air_info",
    "expand_button",
    "details_button",
    "trade_filter_bg",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// Stockpile slots in order, as equipment types.
const SLOTS: [EquipmentType; crate::sim::KINDS] = EquipmentType::LAND;
const PAGE_SIZE: usize = 5;
pub const LAST_PAGE: usize = (crate::sim::KINDS - 1) / PAGE_SIZE;

pub fn page_from_button(button: &str, current: usize) -> Option<usize> {
    match button {
        "logistics_page_prev" => Some(current.saturating_sub(1)),
        "logistics_page_next" => Some((current + 1).min(LAST_PAGE)),
        _ => None,
    }
}

/// An equipment row opens the corresponding production lines.
pub fn equipment_from_button(button: &str) -> Option<EquipmentType> {
    let slot: usize = button.strip_prefix("logistics_equipment_")?.parse().ok()?;
    SLOTS.get(slot).copied()
}

fn find<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    if e.name == name {
        return Some(e);
    }
    e.children.iter().find_map(|c| find(c, name))
}

fn amount(n: f64) -> String {
    if n.abs() >= 10_000.0 { format!("{:.1}K", n / 1000.0) } else { format!("{n:.0}") }
}

/// Before the panel is drawn: fuel and factory numbers.
pub fn set_summary(ui: &mut Ui, snap: &Snapshot, player: u16) {
    let p = player as usize;
    let (fuel, max) = (snap.fuel.get(p).copied().unwrap_or(0), snap.max_fuel.get(p).copied().unwrap_or(0));
    ui.text_overrides.insert("general_info/type_text".into(), format!("燃料 {}/{}", amount(fuel as f64), amount(max as f64)));
    let mil = snap.factories.get(p).map_or(0, |f| f.1);
    let used: u32 = snap.production_lines.get(p).map_or(0, |ls| ls.iter().map(|l| l.factories).sum());
    ui.text_overrides.insert("military_factories_usage".into(), format!("{used}/{mil}"));
    ui.text_overrides.insert("naval_factories_usage".into(), format!("0/{}", snap.dockyards));
    ui.text_overrides.insert("nuke_count".into(), "0".into());
    ui.clickable.insert("materiel_grid".into());
    ui.clickable.insert("viewing_flag".into());
    // Use the unused expansion control's original art as a live shortcut to
    // the worst supplied province; the panel draw replaces its empty label.
    ui.clickable.insert("general_info".into());
}

/// One row per equipment type (after the panel has been drawn).
pub fn draw(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    snap: &Snapshot,
    player: u16,
    flag: Option<Rc<Image>>,
    page: usize,
) {
    let grid = layout_of(ui, "materiel_grid");
    let summary = layout_of(ui, "general_info");
    ui.clickable.remove("materiel_grid");
    ui.clickable.remove("general_info");
    ui.clickable.remove("viewing_flag");
    // The flag sprite has no size of its own: 41×26 as in the game.
    if let (Some(flag), Some(r)) = (flag, layout_of(ui, "viewing_flag")) {
        draw_image(canvas, &flag, Rect { x: r.x, y: r.y, w: 41.0, h: 26.0 });
    }
    if let (Some(at), Some(panel)) = (summary, windows.get(PANEL))
        && let Some(source) = find(panel, "expand_button")
    {
        let (count, _) = supply_shortage(snap, player);
        let mut button = source.clone();
        button.name = "supply_shortage_jump_button".into();
        button.pos = (Len::Px(8.0), Len::Px(40.0));
        button.size = (Len::Px(104.0), Len::Px(23.0));
        button.text = Some(if count == 0 {
            ui.loc.text("ENGINE_SUPPLY_NORMAL_BUTTON")
        } else {
            ui.loc.template("ENGINE_SUPPLY_SHORTAGE_BUTTON", &[("COUNT", &count.to_string())])
        });
        button.max_width = Some(100.0);
        button.max_height = Some(20.0);
        ui.draw_element(canvas, &button, at);
        if ui.hovered.as_deref() == Some("supply_shortage_jump_button") {
            let tip = if count == 0 {
                ui.loc.text("ENGINE_SUPPLY_MAP_TOOLTIP")
            } else {
                ui.loc.template("ENGINE_SUPPLY_JUMP_TOOLTIP", &[("COUNT", &count.to_string())])
            };
            super::draw_tooltip(ui, canvas, at.x + 8.0, at.y + 64.0, &tip);
        }
    }
    let (Some(at), Some(entry)) = (grid, windows.get("logistics_overview_land_equipment_entry")) else { return };
    let page = page.min(LAST_PAGE);
    super::division_designer_ui::button(
        ui,
        canvas,
        "logistics_page_prev".into(),
        "<",
        Rect { x: at.x + 340.0, y: at.y - 28.0, w: 45.0, h: 23.0 },
    );
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        &format!("{} / {}", page + 1, LAST_PAGE + 1),
        Rect { x: at.x + 388.0, y: at.y - 28.0, w: 65.0, h: 23.0 },
        crate::assets::gui::TextAlign::Centre,
        false,
    );
    super::division_designer_ui::button(
        ui,
        canvas,
        "logistics_page_next".into(),
        ">",
        Rect { x: at.x + 455.0, y: at.y - 28.0, w: 45.0, h: 23.0 },
    );
    let mut tooltip = None;
    for (row, (i, &t)) in SLOTS.iter().enumerate().skip(page * PAGE_SIZE).take(PAGE_SIZE).enumerate() {
        let key = format!("eq{i}");
        let mut e = keyed(entry, &key, &[HIDDEN]);
        let (name, icon) = equipment_art(t);
        if let Some(ic) = find_mut(&mut e, &format!("equipment_icon_{key}")) {
            ic.sprite = Some(icon.into());
        }
        let facts = crate::query::economy_ui::logistics_equipment(snap, player, i, t);
        let (produced, need, stock) = (facts.produced_weekly, facts.need as f64, facts.stock as f64);
        // The bar: how much of what is needed the stockpile covers.
        if let Some(b) = find_mut(&mut e, &format!("status_progressbar_{key}")) {
            let share = if need <= 0.0 { 1.0 } else { aoww_types::cast::f64_to_f32((stock / need).min(1.0)) };
            if let Len::Px(w) = b.size.0 {
                b.size.0 = Len::Px(w * share);
            } else {
                b.size.0 = Len::Px(40.0 * share);
            }
        }
        ui.text_overrides.insert(format!("equipment_type_{key}"), ui.loc.resolve(name));
        ui.text_overrides.insert(format!("produced_{key}"), amount(produced));
        ui.text_overrides.insert(format!("needs_{key}"), amount(need));
        ui.text_overrides.insert(format!("balance_{key}"), amount(stock - need));
        ui.text_overrides.insert(format!("in_stock_{key}"), amount(stock));
        // The list's top margin (33) leaves room for the column headers.
        let rect = Rect { x: at.x, y: at.y + 33.0 + 58.0 * row as f32, w: 565.0, h: 57.0 };
        ui.draw_element(canvas, &e, rect);
        let button_name = format!("logistics_equipment_{i}");
        ui.hits.push(Hit { name: button_name.clone(), rect });
        if ui.hovered.as_deref() == Some(&button_name) {
            let (field, training, deficit) = (facts.field, facts.training, facts.deficit);
            tooltip = Some((
                rect.x + 80.0,
                rect.y + 50.0,
                ui.loc.template(
                    "ENGINE_LOGISTICS_ROW_TOOLTIP",
                    &[
                        ("FIELD", &amount(field as f64)),
                        ("TRAINING", &amount(training as f64)),
                        ("STOCK", &amount(stock)),
                        ("SHORT", &amount(deficit as f64)),
                    ],
                ),
            ));
        }
    }
    if let Some((x, y, tip)) = tooltip {
        super::draw_tooltip(ui, canvas, x, y, &tip);
    }
}

#[cfg(test)]
#[path = "logistics_ui_unit_tests.rs"]
mod tests;
