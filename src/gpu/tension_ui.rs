//! The world-tension window (`worldtensionwindowpopup.gui`): the history behind
//! `World::tension`, one row per change, with the country that caused it.
//!
//! The vanilla window also lists the current wars behind `show_wars_button`;
//! this engine already has the war overview window, so that button opens it.

use super::ui_helpers::{keyed, layout_of};
use crate::assets::gui::Element;
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use std::collections::HashMap;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "world_tension_popup";

/// Elements the engine does not fill: the row's "tracking" arrow (the game
/// marks entries still in effect).
const HIDDEN: &[&str] = &["tracking_icon"];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// The column the list is sorted by (the window's three sort buttons).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// Newest first: what the game shows first.
    #[default]
    Date,
    Country,
    /// The size of the change, largest first.
    Value,
}

/// The panel's own state.
#[derive(Default)]
pub struct TensionUi {
    pub sort: Sort,
    /// Smallest first instead of the game's default.
    pub ascending: bool,
    pub scroll: usize,
}

impl TensionUi {
    /// A click on a sort button: that column, flipped if it is already in use.
    pub fn sort_by(&mut self, key: Sort) {
        if self.sort == key {
            self.ascending = !self.ascending;
        } else {
            self.sort = key;
            self.ascending = false;
        }
        self.scroll = 0;
    }
}

/// One row of the list: who, when, how much and why.
pub struct Row {
    pub name: String,
    pub flag: Option<Rc<Image>>,
    pub date: String,
    pub value: i32,
    pub reason: String,
}

/// Orders the rows as the window's sort buttons ask. Ties keep the order they
/// came in (the log is chronological), so the sort is stable.
pub fn sort_rows(rows: &mut [Row], sort: Sort, ascending: bool) {
    rows.sort_by(|a, b| {
        let ord = match sort {
            Sort::Date => std::cmp::Ordering::Equal,
            Sort::Country => a.name.cmp(&b.name),
            Sort::Value => a.value.cmp(&b.value),
        };
        if ascending { ord } else { ord.reverse() }
    });
}

/// A click in the window.
pub enum Action {
    Sort(Sort),
    /// `show_wars_button`: show the current wars (the engine's own window).
    ShowWars,
}

pub fn click(button: &str) -> Option<Action> {
    Some(match button {
        "sort_date_button" => Action::Sort(Sort::Date),
        "sort_country_button" => Action::Sort(Sort::Country),
        "sort_value_button" => Action::Sort(Sort::Value),
        "show_wars_button" => Action::ShowWars,
        _ => return None,
    })
}

/// Makes the list container clickable so `draw` can measure it.
pub fn prepare(ui: &mut Ui) {
    ui.clickable.insert("tension_entries_wnd".into());
}

/// Fills the list with the tension history (after the window has been drawn).
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, rows: &[Row], state: &TensionUi) {
    let list_at = layout_of(ui, "tension_entries_wnd");
    ui.clickable.remove("tension_entries_wnd");
    let (Some(list_at), Some(entry)) = (list_at, windows.get("world_tension_entry")) else { return };
    // The window carries the game's own "no entries" text (`NO_THREAT_SOURCES_WINDOW`);
    // it is only blanked while there are rows to show.
    if !rows.is_empty() {
        ui.text_overrides.insert("no_surces_info".into(), String::new());
    }
    for (i, row) in rows.iter().enumerate().skip(state.scroll) {
        let y = list_at.y + 6.0 + 44.0 * (i - state.scroll) as f32;
        if y + 41.0 > list_at.y + list_at.h {
            break;
        }
        let key = format!("t{i}");
        let e = keyed(entry, &key, &[HIDDEN]);
        if let Some(flag) = &row.flag {
            ui.image_overrides.insert(format!("country_flag_{key}"), flag.clone());
        }
        ui.text_overrides.insert(format!("country_name_{key}"), row.name.clone());
        ui.text_overrides.insert(format!("date_{key}"), row.date.clone());
        ui.text_overrides.insert(format!("value_{key}"), format!("{:+.1}%", row.value as f64 / 10.0));
        ui.text_overrides.insert(format!("reason_{key}"), row.reason.clone());
        ui.draw_element(canvas, &e, Rect { x: list_at.x + 28.0, y, w: 465.0, h: 44.0 });
    }
}

#[cfg(test)]
#[path = "tension_ui_unit_tests.rs"]
mod tests;
