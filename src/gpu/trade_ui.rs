//! The trade panel (`countrytradeview.gui`): the player's resources as one
//! card each (produced, imported, exported, consumed, surplus), and the
//! countries selling the selected resource, most first. A click on a row
//! buys 8 units for 1 civilian factory a day; the card's cancel button
//! cancels that resource's imports.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::Element;
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use crate::render::Snapshot;
use std::collections::HashMap;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "countrytradeview";

/// Elements for what the engine does not have: the buy popup (a row click
/// buys one deal) and the list's filters.
const HIDDEN: &[&str] = &["country_filters", "buy_needed_amount_button", "trade_reset"];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// The selected resource tab (index in `res::NAMES`), the list scroll, and how
/// the seller list is ordered (a click on the active sort button flips it).
#[derive(Default)]
pub struct TradeUi {
    pub selected: usize,
    pub scroll: usize,
    pub sort: SortKey,
    /// Lowest first instead of the game's default (most first).
    pub ascending: bool,
}

impl TradeUi {
    /// A click on a sort button: order by that column, flipped if it is
    /// already the one in use.
    pub fn sort_by(&mut self, key: SortKey) {
        if self.sort == key {
            self.ascending = !self.ascending;
        } else {
            self.sort = key;
            self.ascending = false;
        }
    }
}

/// The column the seller list is sorted by (the panel's four sort buttons).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortKey {
    /// Units still on the seller's offer; the game's own default.
    #[default]
    Offer,
    Country,
    /// Units the player already buys from that seller.
    Bought,
    /// Convoys the route needs.
    Convoys,
}

impl SortKey {
    pub fn from_button(b: &str) -> Option<SortKey> {
        Some(match b {
            "sort_export" => SortKey::Offer,
            "sort_country" => SortKey::Country,
            "sort_request" => SortKey::Bought,
            "sort_convoys" => SortKey::Convoys,
            _ => return None,
        })
    }
}

/// Orders the seller rows as the panel's sort buttons ask. The seller's id
/// breaks ties, so the order never depends on the order the offers arrived in.
pub fn sort_rows(rows: &mut [Row], key: SortKey, ascending: bool) {
    rows.sort_by(|a, b| {
        let ord = match key {
            SortKey::Offer => a.offer.cmp(&b.offer),
            SortKey::Bought => a.bought.cmp(&b.bought),
            SortKey::Convoys => a.convoys.total_cmp(&b.convoys),
            SortKey::Country => a.name.cmp(&b.name),
        };
        let ord = if ascending { ord } else { ord.reverse() };
        ord.then(a.seller.cmp(&b.seller))
    });
}

/// One row of the seller list.
pub struct Row {
    pub seller: u16,
    pub name: String,
    pub flag: Option<Rc<Image>>,
    /// Units of the selected resource still on their offer.
    pub offer: i32,
    /// Units of it the player already buys from them.
    pub bought: i32,
    /// Convoys one deal from them needs (the route runs over sea).
    pub convoys: f32,
}

/// The panel window with its card and tab containers renamed: other panels
/// hide elements called `resources` and `filters` globally, which would hide
/// these too. Returns the copy and registers the renamed containers as
/// clickable, so `draw` can measure them.
pub fn prepare_window(ui: &mut Ui, win: &Element) -> Element {
    let mut w = win.clone();
    rename(&mut w, "resources", "trade_resources");
    rename(&mut w, "filters", "trade_filters");
    for name in ["trade_resources", "trade_filters", "trade_grid"] {
        ui.clickable.insert(name.into());
    }
    w
}

fn rename(e: &mut Element, from: &str, to: &str) {
    if e.name == from {
        e.name = to.into();
    }
    for c in &mut e.children {
        rename(c, from, to);
    }
}

/// The civilian factories row (total, on deals and consumer goods, free):
/// set before the window draws, its boxes are part of the template.
pub fn set_summary(ui: &mut Ui, snap: &Snapshot) {
    ui.text_overrides.insert("factories_total".into(), format!("{}", snap.civs.1));
    ui.text_overrides.insert("factories_used".into(), format!("{}", (snap.civs.1 - snap.civs.0).max(0)));
    ui.text_overrides.insert("factories_available".into(), format!("{}", snap.civs.0));
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, snap: &Snapshot, rows: &[Row], state: &TradeUi) {
    let card_at = layout_of(ui, "trade_resources");
    let tabs_at = layout_of(ui, "trade_filters");
    let list_at = layout_of(ui, "trade_grid");
    let (Some(card_at), Some(tabs_at), Some(list_at)) = (card_at, tabs_at, list_at) else { return };
    let (Some(card), Some(tab)) = (windows.get("resources_info_entry"), windows.get("resources_filter_entry")) else { return };
    let entry = windows.get("country_trade_entry");

    // The resource cards (seven with coal), left to right in the game's strip order.
    let compact = card_at.w > 0.0 && card_at.w <= 460.0;
    let (card_offset, card_step, card_w) = if compact { (72.0, 54.0, 52.0) } else { (101.0, 79.0, 79.0) };
    let (tab_step, tab_w) = if compact { (64.0, 62.0) } else { (79.0, 74.0) };
    for r in 0..crate::sim::res::N {
        let key = format!("r{r}");
        let Some(&(produced, imported, exported, need, _)) = snap.resources.get(r) else { continue };
        let balance = produced - exported + imported;
        let mut e = keyed(card, &key, &[HIDDEN]);
        if let Some(icon) = find_mut(&mut e, &format!("resources_icon_{key}")) {
            icon.frame = aoww_types::cast::to_u32(r + 1);
        }
        let set = |ui: &mut Ui, name: &str, v: String| ui.text_overrides.insert(format!("{name}_{key}"), v);
        set(ui, "balance", format!("{balance}"));
        set(ui, "produced", format!("{produced}"));
        set(ui, "imported", format!("{imported}"));
        set(ui, "exported", format!("{exported}"));
        set(ui, "special_project", "0".into());
        set(ui, "production_line", format!("{need}"));
        set(ui, "needed", format!("{}", balance - need));
        let x = card_at.x + card_offset + card_step * r as f32;
        ui.draw_element(canvas, &e, Rect { x, y: card_at.y, w: card_w, h: 156.0 });
    }

    // The resource tabs; the selected one lit (the button's second frame).
    for r in 0..crate::sim::res::N {
        let key = format!("tab{r}");
        let mut e = keyed(tab, &key, &[HIDDEN]);
        if let Some(icon) = find_mut(&mut e, &format!("icon_{key}")) {
            icon.frame = aoww_types::cast::to_u32(r + 1);
        }
        if let Some(b) = find_mut(&mut e, &format!("background_{key}")) {
            b.name = format!("res_tab_{r}");
            b.frame = if state.selected == r { 2 } else { 1 };
        }
        ui.draw_element(canvas, &e, Rect { x: tabs_at.x + tab_step * r as f32, y: tabs_at.y + 4.0, w: tab_w, h: 50.0 });
        ui.clickable.insert(format!("res_tab_{r}"));
    }

    // The countries selling the selected resource, most first.
    let Some(entry) = entry else { return };
    let bottom = (list_at.y + list_at.h).min(canvas.height as f32);
    let list_w = if list_at.w > 0.0 { list_at.w } else { 648.0 };
    for (vis, row) in rows.iter().skip(state.scroll).enumerate() {
        let y = list_at.y + 45.0 * vis as f32;
        if y + 45.0 > bottom {
            break;
        }
        let key = format!("c{}", row.seller);
        let mut e = keyed(entry, &key, &[HIDDEN]);
        e.name = format!("trade_buy_{}", row.seller);
        ui.clickable.insert(e.name.clone());
        if let Some(flag) = &row.flag {
            ui.image_overrides.insert(format!("country_flag_{key}"), flag.clone());
        }
        let unit = snap.res_units.get(state.selected).copied().unwrap_or(1).max(1);
        let bought = format!("{} ({})", row.bought / unit, row.bought);
        ui.text_overrides.insert(format!("country_{key}"), row.name.clone());
        ui.text_overrides.insert(format!("available_export_{key}"), format!("{}", row.offer));
        ui.text_overrides.insert(format!("exported_{key}"), if row.bought > 0 { bought } else { String::new() });
        ui.text_overrides.insert(
            format!("convoys_{key}"),
            if row.convoys > 0.0 { format!("{}", aoww_types::cast::f32_to_i32(row.convoys.ceil())) } else { String::new() },
        );
        ui.draw_element(canvas, &e, Rect { x: list_at.x, y, w: list_w, h: 45.0 });
    }
}

/// A click in the trade panel: which resource is selected, a deal to buy,
/// imports to cancel, or a column to sort the seller list by.
pub enum Action {
    Select(usize),
    Buy(u16),
    CancelOf(usize),
    Sort(SortKey),
}

pub fn click(button: &str) -> Option<Action> {
    if let Some(r) = button.strip_prefix("res_tab_") {
        return r.parse().ok().map(Action::Select);
    }
    if let Some(r) = button.strip_prefix("cancel_imports_r") {
        return r.parse().ok().map(Action::CancelOf);
    }
    if let Some(key) = SortKey::from_button(button) {
        return Some(Action::Sort(key));
    }
    button.strip_prefix("trade_buy_").and_then(|s| s.parse().ok()).map(Action::Buy)
}

#[cfg(test)]
#[path = "trade_ui_unit_tests.rs"]
mod tests;
