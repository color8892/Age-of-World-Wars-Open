//! The doctrine view (`country_doctrine_view.gui`): the grand doctrines the
//! player's country has chosen, one folder tab per branch. Sub-doctrine
//! tracks and milestone unlocks use backend rules; this panel also spends reserved mastery.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::Element;
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use std::collections::HashMap;

/// The panel's window name.
pub const PANEL: &str = "country_doctrine_view";

/// Native controls replaced by semantic projections. The grand-doctrine list
/// and the reserve controls below consume the current backend; the native
/// sub-doctrine layout and its XP label are not wired to that projection.
///
/// `Ui::hidden` is keyed by name and applies to every window, so only names
/// that appear in this window may be listed: hiding `select_button` here also
/// hid the front end's scenario and country-select buttons.
const HIDDEN: &[&str] = &["tracks_container", "low_resolution_doctrine_list_pos", "doctrine_list_start_offset", "xp_cost_text"];

/// The branches shown, in tab order, with their tab sprites.
pub const FOLDERS: &[(&str, &str, &str)] = &[
    ("land", "land_doctrine_folder", "GFX_landdoctrine_tab_large"),
    ("naval", "naval_doctrine_folder", "GFX_navaldoctrine_tab_large"),
    ("air", "air_doctrine_folder", "GFX_airdoctrine_tab_large"),
    ("special_forces", "special_forces_doctrine_folder", "GFX_landdoctrine_tab_large"),
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// One branch's chosen grand doctrine: localised name and icon sprite.
pub struct GrandDoctrine {
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
}

/// One branch: its tab label and the doctrine chosen in it, if any.
pub struct Folder {
    pub label: String,
    pub tab_sprite: &'static str,
    pub doctrine: Option<GrandDoctrine>,
}

/// The player's grand doctrines, the folder tab shown, and whether the
/// selection list is open (what `grand_doctrine_button` prompts).
pub struct Doctrine {
    pub folders: Vec<Folder>,
    pub folder: usize,
    pub picker: bool,
    /// The grand doctrines of the folder shown, for the selection list.
    pub choices: Vec<Choice>,
    pub banks: Vec<crate::view::presentation::DoctrineBankView>,
    pub bank_page: usize,
    pub sub_choices: Vec<crate::view::presentation::DoctrineSubView>,
    pub sub_page: usize,
}

/// One grand doctrine the player may adopt.
pub struct Choice {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    /// Already the country's doctrine for this folder.
    pub chosen: bool,
}

/// The chosen grand doctrines from the world, resolved against the doctrine
/// data for names and icons.
pub fn build(ui: &Ui, view: &crate::view::presentation::DoctrineView, picker: bool) -> Doctrine {
    let folders = FOLDERS
        .iter()
        .enumerate()
        .map(|(i, &(_, label_key, tab))| {
            let doctrine = view.adopted.get(i).and_then(Option::as_ref).map(|n| GrandDoctrine {
                name: ui.loc.resolve(&n.name_key),
                description: ui.loc.resolve(&format!("{}_DESC", n.name_key)),
                icon: n.icon.clone(),
            });
            Folder { label: ui.loc.resolve(label_key), tab_sprite: tab, doctrine }
        })
        .collect();
    let mut choices: Vec<Choice> = view
        .choices
        .iter()
        .map(|n| Choice { id: n.id.clone(), name: ui.loc.resolve(&n.name_key), icon: n.icon.clone(), chosen: n.chosen })
        .collect();
    choices.sort_by(|a, b| a.name.cmp(&b.name));
    Doctrine {
        folders,
        folder: view.folder,
        picker,
        choices,
        banks: view.banks.clone(),
        bank_page: 0,
        sub_choices: view.sub_choices.clone(),
        sub_page: 0,
    }
}

/// The window copy with the folder's doctrine filled in (or the empty-branch
/// note), before the window is drawn.
pub fn prepare_window(ui: &mut Ui, window: &Element, d: &Doctrine) -> Element {
    let mut w = window.clone();
    let folder = d.folders.get(d.folder);
    let has_doctrine = folder.is_some_and(|f| f.doctrine.is_some());
    for (name, hidden) in [("grand_doctrine", !has_doctrine), ("no_grand_doctrine_info", has_doctrine)] {
        if hidden {
            ui.hidden.insert(name.into());
        } else {
            ui.hidden.remove(name);
        }
    }
    if let Some(f) = folder
        && let Some(doc) = &f.doctrine
    {
        ui.text_overrides.insert("grand_doctrine_name".into(), doc.name.clone());
        ui.text_overrides.insert("bonus_text".into(), doc.description.clone());
        set_sprite(&mut w, "grand_doctrine_icon", doc.icon.as_deref());
    }
    w
}

fn set_sprite(e: &mut Element, name: &str, sprite: Option<&str>) {
    if e.name == name {
        e.sprite = sprite.map(str::to_owned);
    }
    for c in &mut e.children {
        set_sprite(c, name, sprite);
    }
}

pub fn prepare(ui: &mut Ui) {
    ui.clickable.insert("folders_grid".into());
}

/// The folder tabs, and the selection list while it is open.
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, d: &Doctrine) {
    draw_banks(ui, canvas, d);
    if !d.picker {
        draw_subs(ui, canvas, d);
    }
    let grid = layout_of(ui, "folders_grid");
    ui.clickable.remove("folders_grid");
    let (Some(at), Some(tab)) = (grid, windows.get("doctrine_folder_tab")) else { return };
    for (i, f) in d.folders.iter().enumerate() {
        let key = format!("f{i}");
        let mut e = keyed(tab, &key, &[HIDDEN]);
        if let Some(b) = find_mut(&mut e, &format!("folder_button_{key}")) {
            b.name = format!("doctrine_folder_{i}");
            b.sprite = Some(f.tab_sprite.to_owned());
            b.frame = if i == d.folder { 1 } else { 2 };
            ui.clickable.insert(b.name.clone());
        }
        ui.text_overrides.insert(format!("folder_name_{key}"), f.label.clone());
        ui.draw_element(canvas, &e, Rect { x: at.x + 256.0 * i as f32, y: at.y, w: 256.0, h: 62.0 });
    }
    if !d.picker {
        return;
    }
    // The selection list: one item per grand doctrine of this folder, stacked
    // under the folder tabs. (The vanilla window only has a position marker for
    // it, which resolves outside the panel in this engine's layout.)
    let Some(item) = windows.get("doctrine_list_item") else { return };
    for (i, c) in d.choices.iter().enumerate() {
        let key = format!("d{i}");
        let mut e = keyed(item, &key, &[HIDDEN]);
        if let Some(b) = find_mut(&mut e, &format!("select_button_{key}")) {
            b.name = format!("choose_grand_doctrine_{}", c.id);
            ui.clickable.insert(b.name.clone());
        }
        if let Some(icon) = find_mut(&mut e, &format!("doctrine_icon_{key}")) {
            icon.sprite = c.icon.clone();
        }
        // The game marks the adopted doctrine with this frame; the rows that are
        // not adopted drop it. No text is involved, so it reads the same in every
        // language.
        if !c.chosen {
            remove(&mut e, &format!("selected_frame_{key}"));
        }
        ui.text_overrides.insert(format!("doctrine_name_{key}"), c.name.clone());
        ui.draw_element(canvas, &e, Rect { x: at.x + 24.0, y: at.y + 74.0 + 85.0 * i as f32, w: 250.0, h: 75.0 });
    }
}

fn draw_banks(ui: &mut Ui, canvas: &mut Image, d: &Doctrine) {
    use super::division_designer_ui::{button, fill};
    const PAGE: usize = 6;
    if d.banks.is_empty() {
        return;
    }
    let x = (canvas.width as f32 - 442.0).max(0.0);
    let y = (canvas.height as f32 - 286.0).max(0.0);
    let rect = |dx, dy, w, h| Rect { x: x + dx, y: y + dy, w, h };
    fill(canvas, rect(0.0, 0.0, 430.0, 274.0), [24, 28, 27, 255]);
    ui.draw_text(canvas, "hoi_18mbs", "ENGINE_DOCTRINE_BANK", rect(12.0, 8.0, 406.0, 26.0), crate::assets::gui::TextAlign::Left, false);
    let page = d.bank_page.min(d.banks.len().saturating_sub(1) / PAGE);
    for (i, b) in d.banks.iter().skip(page * PAGE).take(PAGE).enumerate() {
        let name = ui.loc.resolve(&b.track);
        let label = format!("{name}: {:.1}", b.reserve_milli as f64 / 1000.0);
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &label,
            rect(12.0, 42.0 + i as f32 * 32.0, 294.0, 28.0),
            crate::assets::gui::TextAlign::Left,
            false,
        );
        if b.withdrawable_milli > 0 {
            button(
                ui,
                canvas,
                format!("doctrine_bank_use_{}::{}", b.withdrawable_milli, b.track),
                "ENGINE_DOCTRINE_BANK_USE",
                rect(314.0, 42.0 + i as f32 * 32.0, 104.0, 28.0),
            );
        }
    }
    if page > 0 {
        button(ui, canvas, "doctrine_bank_prev".into(), "ENGINE_SAVEDLG_PREV", rect(12.0, 238.0, 128.0, 28.0));
    }
    if (page + 1) * PAGE < d.banks.len() {
        button(ui, canvas, "doctrine_bank_next".into(), "ENGINE_SAVEDLG_NEXT", rect(290.0, 238.0, 128.0, 28.0));
    }
}

fn draw_subs(ui: &mut Ui, canvas: &mut Image, d: &Doctrine) {
    use super::division_designer_ui::{button, fill};
    const PAGE: usize = 5;
    if d.sub_choices.is_empty() {
        return;
    }
    let width = (canvas.width as f32 - 470.0).max(340.0);
    let y = (canvas.height as f32 - 286.0).max(0.0);
    let rect = |dx, dy, w, h| Rect { x: 12.0 + dx, y: y + dy, w, h };
    fill(canvas, rect(0.0, 0.0, width, 274.0), [24, 28, 27, 255]);
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        "ENGINE_DOCTRINE_SUB",
        rect(12.0, 8.0, width - 24.0, 26.0),
        crate::assets::gui::TextAlign::Left,
        false,
    );
    let page = d.sub_page.min(d.sub_choices.len().saturating_sub(1) / PAGE);
    for (i, s) in d.sub_choices.iter().skip(page * PAGE).take(PAGE).enumerate() {
        let label = format!("{} · {}", ui.loc.resolve(&s.track), ui.loc.resolve(&s.name_key));
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &label,
            rect(12.0, 38.0 + i as f32 * 39.0, width - 136.0, 20.0),
            crate::assets::gui::TextAlign::Left,
            false,
        );
        let info = if s.chosen {
            format!(
                "{}/{} · {:.1}{}",
                s.unlocked,
                s.rewards,
                s.mastery_milli as f64 / 1000.0,
                if s.completed { format!(" · {}", ui.loc.text("ENGINE_DOCTRINE_COMPLETE")) } else { String::new() }
            )
        } else {
            format!("{} {} XP", s.xp_cost, s.xp_type)
        };
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &info,
            rect(12.0, 58.0 + i as f32 * 39.0, width - 136.0, 18.0),
            crate::assets::gui::TextAlign::Left,
            false,
        );
        if s.selectable {
            button(
                ui,
                canvas,
                format!("doctrine_sub_choose_{}::{}", s.track, s.doctrine),
                "ENGINE_DOCTRINE_SUB_SELECT",
                rect(width - 116.0, 42.0 + i as f32 * 39.0, 104.0, 28.0),
            );
        } else {
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                if s.chosen { "ENGINE_DOCTRINE_SUB_CURRENT" } else { "ENGINE_TANK_LOCKED_SHORT" },
                rect(width - 116.0, 42.0 + i as f32 * 39.0, 104.0, 28.0),
                crate::assets::gui::TextAlign::Left,
                false,
            );
        }
    }
    if page > 0 {
        button(ui, canvas, "doctrine_sub_prev".into(), "ENGINE_SAVEDLG_PREV", rect(12.0, 238.0, 128.0, 28.0));
    }
    if (page + 1) * PAGE < d.sub_choices.len() {
        button(ui, canvas, "doctrine_sub_next".into(), "ENGINE_SAVEDLG_NEXT", rect(width - 140.0, 238.0, 128.0, 28.0));
    }
}

/// Drops the named element (and its children) from a window copy.
fn remove(e: &mut Element, name: &str) {
    e.children.retain(|c| c.name != name);
    for c in &mut e.children {
        remove(c, name);
    }
}

/// What a click in the view means.
pub enum Action {
    /// Show the folder at this index.
    Folder(usize),
    /// `grand_doctrine_button`: open or close the selection list.
    TogglePicker,
    /// Adopt the grand doctrine with this id.
    Choose(String),
    UseBank {
        track: String,
        amount: f64,
    },
    BankPage(i8),
    ChooseSub {
        track: String,
        doctrine: String,
    },
    SubPage(i8),
}

pub fn click(button: &str) -> Option<Action> {
    if button == "doctrine_sub_prev" {
        return Some(Action::SubPage(-1));
    }
    if button == "doctrine_sub_next" {
        return Some(Action::SubPage(1));
    }
    if let Some((track, doctrine)) = button.strip_prefix("doctrine_sub_choose_").and_then(|s| s.split_once("::")) {
        if track.is_empty() || doctrine.is_empty() {
            return None;
        }
        return Some(Action::ChooseSub { track: track.into(), doctrine: doctrine.into() });
    }
    if button == "doctrine_bank_prev" {
        return Some(Action::BankPage(-1));
    }
    if button == "doctrine_bank_next" {
        return Some(Action::BankPage(1));
    }
    if let Some((amount, track)) = button.strip_prefix("doctrine_bank_use_").and_then(|s| s.split_once("::")) {
        let milli = amount.parse::<u32>().ok()?;
        if milli == 0 || track.is_empty() {
            return None;
        }
        return Some(Action::UseBank { track: track.into(), amount: milli as f64 / 1000.0 });
    }
    if let Some(i) = button.strip_prefix("doctrine_folder_").and_then(|k| k.parse().ok()) {
        return Some(Action::Folder(i));
    }
    if button == "grand_doctrine_button" {
        return Some(Action::TogglePicker);
    }
    button.strip_prefix("choose_grand_doctrine_").map(|id| Action::Choose(id.to_owned()))
}

#[cfg(test)]
#[path = "doctrine_ui_unit_tests.rs"]
mod tests;
