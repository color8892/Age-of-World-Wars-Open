//! The occupation panel (`countryoccupationview.gui`): the states the player
//! occupies, grouped by the country they were taken from, each with its
//! compliance and the occupation law selected for each occupied country.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::view::government::OccupationView;
use crate::view::state_details::OccupationOptions;
use std::collections::HashMap;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "countryoccupationview";

/// Elements for systems still absent: logs, releasing land and sorting.
const HIDDEN: &[&str] = &[
    "garrison_log_open",
    "equipment_open",
    "foreign_support",
    "invalid_default_law",
    "sort_buttons",
    "show_non_resisting_container",
    "expand",
    "top_bg_locked",
    "occupation_icon",
    "state_info_container",
    "release_button",
    "return_territory_button",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// One occupied state's changing compliance and resistance.
pub struct StateRow {
    pub name: String,
    /// In hundredths of a percent, as the simulation tracks it.
    pub compliance: u16,
    pub resistance: u16,
    pub resistance_target: u16,
    pub garrison_coverage: u16,
}

/// The states taken from one country.
pub struct CountryEntry {
    pub country: u16,
    pub name: String,
    pub flag: Option<Rc<Image>>,
    pub occupied: usize,
    pub total: usize,
    pub states: Vec<StateRow>,
    pub law_name: String,
    pub law_icon: u16,
}

/// The player's occupied territories.
pub struct Occupation {
    pub entries: Vec<CountryEntry>,
    pub default_law_name: String,
    pub default_law_icon: u16,
    pub template_name: String,
    pub garrison_coverage: u16,
    pub tab: Tab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Resistance,
    Compliance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picker {
    Default,
    Country(u16),
    Template,
}

impl Picker {
    pub fn target(self) -> Option<u16> {
        match self {
            Self::Country(c) => Some(c),
            Self::Default | Self::Template => None,
        }
    }
}

pub const PICKER_PAGE_SIZE: usize = 8;

#[derive(Clone, Copy, Debug)]
pub enum Pending {
    Repairs { province: u32, queued_before: u32, damage_before: u32 },
    Law { target: Option<u16>, law: u16 },
    Template { index: u8, template_id: u32 },
}

/// Confirmation uses the published state after the command barrier. Submission
/// never implies that a void legacy handler accepted or completed the request.
pub fn pending_complete(
    pending: Pending,
    state: Option<&crate::view::state_details::StateLiveDetails>,
    options: Option<&OccupationOptions>,
) -> bool {
    match pending {
        Pending::Repairs { province, queued_before, damage_before } => {
            state.filter(|s| s.province == province && s.state_controlled).and_then(|s| s.buildings.as_ref()).is_some_and(|rows| {
                rows.iter().map(|r| r.queued_repairs).sum::<u32>() > queued_before
                    || rows.iter().map(|r| r.damaged_thousandths).sum::<u32>() < damage_before
            })
        }
        Pending::Law { target, law } => options.is_some_and(|o| o.target == target && o.laws.iter().any(|l| l.index == law && l.selected)),
        Pending::Template { index, template_id } => options.is_some_and(|o| {
            o.templates.iter().any(|t| t.index == index && t.template_id == template_id && t.selected && t.error.is_none())
        }),
    }
}

/// Convert a projected choice into the shared validated player protocol. Template
/// identity is carried through the receipt path, so a stale list cannot select a
/// different template that has moved into the same index.
#[cfg(test)]
pub fn selection_action(options: &OccupationOptions, picker: Picker, hit: &str) -> Option<crate::player::Action> {
    if options.target != picker.target() {
        return None;
    }
    if picker == Picker::Template {
        let index = hit.strip_prefix("occupation_template_")?.parse::<u8>().ok()?;
        let choice = options.templates.iter().find(|t| t.index == index && t.error.is_none())?;
        Some(crate::player::Action::TemplateGarrison { index, expected_template_id: choice.template_id })
    } else {
        let index = hit.strip_prefix("occupation_law_")?.parse::<u16>().ok()?;
        options
            .laws
            .iter()
            .find(|l| l.index == index)
            .is_some_and(|l| l.error.is_none())
            .then(|| crate::player::Action::OccupationLaw { target: options.target_tag.clone(), law: index })
    }
}

fn bilingual<'a>(ui: &Ui, chinese: &'a str, english: &'a str) -> &'a str {
    if ui.loc.language.contains("chinese") { chinese } else { english }
}

pub fn picker_page_count(picker: Picker, options: &OccupationOptions) -> usize {
    let count = if picker == Picker::Template { options.templates.len() } else { options.laws.len() };
    count.div_ceil(PICKER_PAGE_SIZE).max(1)
}

/// The caller supplies the clicked button's anchor and read-only options. The
/// modal is bounded to the canvas and paged; unavailable templates stay visible
/// with their reason and have no selectable hit.
pub fn draw_picker(ui: &mut Ui, canvas: &mut Image, anchor: Rect, picker: Picker, options: &OccupationOptions, page: usize) {
    if options.target != picker.target() {
        return;
    }
    let w = 520.0f32.min(canvas.width as f32 - 24.0);
    let h = 336.0f32.min(canvas.height as f32 - 24.0);
    let x = anchor.x.min(canvas.width as f32 - w - 12.0).max(12.0);
    let y = (anchor.y + anchor.h + 4.0).min(canvas.height as f32 - h - 12.0).max(12.0);
    super::division_designer_ui::fill(canvas, Rect { x, y, w, h }, [25, 27, 26, 255]);
    // Block map interaction in the gaps between choices, too.
    ui.hits.push(Hit { name: "occupation_picker_background".into(), rect: Rect { x, y, w, h } });
    let title = if picker == Picker::Template {
        bilingual(ui, "選擇全國駐軍編制", "Choose country garrison template")
    } else {
        bilingual(ui, "選擇佔領法", "Choose occupation law")
    };
    ui.draw_text(canvas, "hoi_20b", title, Rect { x: x + 12.0, y: y + 5.0, w: w - 58.0, h: 28.0 }, TextAlign::Left, false);
    super::division_designer_ui::button(
        ui,
        canvas,
        "occupation_picker_close".into(),
        "×",
        Rect { x: x + w - 38.0, y: y + 5.0, w: 28.0, h: 25.0 },
    );
    let pages = picker_page_count(picker, options);
    let page = page.min(pages - 1);
    let rows: Vec<_> = if picker == Picker::Template {
        options
            .templates
            .iter()
            .map(|t| {
                let reason = t.error.as_ref().map(|reason| {
                    if reason.starts_with("mixed armor") {
                        bilingual(ui, "不支持混合裝甲", "mixed armor unavailable").to_owned()
                    } else {
                        reason.clone()
                    }
                });
                let label =
                    format!("{}{}{}", if t.selected { "✓ " } else { "" }, t.name, reason.map_or(String::new(), |r| format!(" · {r}")));
                (format!("occupation_template_{}", t.index), label, t.error.is_none(), None)
            })
            .collect()
    } else {
        options
            .laws
            .iter()
            .map(|l| {
                (
                    format!("occupation_law_{}", l.index),
                    format!(
                        "{}{}{}",
                        if l.selected { "✓ " } else { "" },
                        if l.error.is_some() { "— " } else { "" },
                        ui.loc.resolve(&l.name_key)
                    ),
                    l.error.is_none(),
                    l.error.clone(),
                )
            })
            .collect()
    };
    let mut law_error_tooltip_at = None;
    for (row, (hit, label, enabled, error)) in rows.iter().skip(page * PICKER_PAGE_SIZE).take(PICKER_PAGE_SIZE).enumerate() {
        let rect = Rect { x: x + 10.0, y: y + 36.0 + row as f32 * 33.0, w: w - 20.0, h: 29.0 };
        if *enabled {
            super::division_designer_ui::button(ui, canvas, hit.clone(), label, rect);
        } else {
            // Unavailable laws keep a hover target for their reason. Templates
            // retain their existing disabled-row behavior without a hit target.
            ui.control_states.insert(hit.clone(), (rect, false, crate::automation::plain_text(label)));
            ui.draw_surface_sprite(canvas, "GFX_main_lobby_button", 1, rect);
            super::politics_ui::dim(canvas, rect);
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                label,
                Rect { x: rect.x + 5.0, y: rect.y + 5.0, w: rect.w - 10.0, h: rect.h - 7.0 },
                TextAlign::Left,
                false,
            );
            if error.is_some() {
                ui.hits.push(Hit { name: hit.clone(), rect });
            }
        }
        if let Some(error) = error.as_deref()
            && ui.hovered.as_deref() == Some(hit.as_str())
        {
            law_error_tooltip_at = Some((rect, error));
        }
    }
    if rows.is_empty() {
        let empty = bilingual(ui, "沒有可選項目", "No available choices");
        ui.draw_text(canvas, "hoi_18mbs", empty, Rect { x: x + 10.0, y: y + 40.0, w: w - 20.0, h: 28.0 }, TextAlign::Left, false);
    }
    if page > 0 {
        super::division_designer_ui::button(
            ui,
            canvas,
            "occupation_picker_prev".into(),
            "ENGINE_SAVEDLG_PREV",
            Rect { x: x + 10.0, y: y + h - 30.0, w: 110.0, h: 24.0 },
        );
    }
    if page + 1 < pages {
        super::division_designer_ui::button(
            ui,
            canvas,
            "occupation_picker_next".into(),
            "ENGINE_SAVEDLG_NEXT",
            Rect { x: x + w - 120.0, y: y + h - 30.0, w: 110.0, h: 24.0 },
        );
    }
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        &format!("{} / {pages}", page + 1),
        Rect { x: x + 130.0, y: y + h - 30.0, w: w - 260.0, h: 24.0 },
        TextAlign::Centre,
        false,
    );
    if let Some((rect, error)) = law_error_tooltip_at {
        super::draw_tooltip(ui, canvas, rect.x, rect.y + rect.h + 4.0, error);
    }
}

/// The states controlled by `player` but belonging to someone else, grouped by
/// their rightful owner. None when the player occupies nothing.
pub fn build(
    ui: &Ui,
    view: &OccupationView,
    front: &mut super::frontend::Frontend,
    game_dir: &std::path::Path,
    state_names: &HashMap<u32, String>,
    tab: Tab,
) -> Option<Occupation> {
    let entries = view
        .entries
        .iter()
        .map(|entry| CountryEntry {
            country: entry.appearance.country,
            name: super::labels::country_name(&ui.loc, Some(&entry.appearance)),
            flag: front.live_flag(game_dir, &entry.appearance),
            occupied: entry.states.len(),
            total: entry.total,
            states: entry
                .states
                .iter()
                .map(|st| StateRow {
                    name: state_names.get(&st.id).cloned().unwrap_or_else(|| format!("州 {}", st.id)),
                    compliance: st.compliance,
                    resistance: st.resistance,
                    resistance_target: st.resistance_target,
                    garrison_coverage: st.garrison_coverage,
                })
                .collect(),
            law_name: ui.loc.resolve(&entry.law_key),
            law_icon: entry.law_icon,
        })
        .collect();
    let default_law_name = ui.loc.resolve(&view.default_law_key);
    let default_law_icon = view.default_law_icon;
    let template_name = view.template_name.clone().unwrap_or_else(|| "未選駐軍編制".to_owned());
    let garrison_coverage = view.garrison_coverage;
    let shortage = if garrison_coverage < 1000 { " · 人力/裝備短缺" } else { "" };
    Some(Occupation {
        entries,
        default_law_name,
        default_law_icon,
        template_name: format!("{template_name}{shortage}"),
        garrison_coverage,
        tab,
    })
}

pub fn window(win: &Element, occupation: Option<&Occupation>) -> Element {
    let mut w = win.clone();
    if let Some(o) = occupation
        && let Some(icon) = find_mut(&mut w, "select_law_icon")
    {
        icon.frame = o.default_law_icon as u32;
    }
    if let Some(o) = occupation {
        for (name, active) in [("resistance_tab_button", o.tab == Tab::Resistance), ("compliance_tab_button", o.tab == Tab::Compliance)] {
            if let Some(button) = find_mut(&mut w, name) {
                button.frame = if active { 1 } else { 2 };
            }
        }
    }
    w
}

pub fn prepare(ui: &mut Ui, occupation: Option<&Occupation>) {
    ui.clickable.insert("occupation_territories_list".into());
    if let Some(o) = occupation {
        ui.text_overrides.insert("selected_law".into(), o.default_law_name.clone());
        ui.text_overrides
            .insert("garrison_template_text".into(), format!("駐軍：{}（補給 {}%）", o.template_name, o.garrison_coverage / 10));
    }
}

/// The country entries and, under each, its states.
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, o: &Occupation) {
    let list = layout_of(ui, "occupation_territories_list");
    ui.clickable.remove("occupation_territories_list");
    let (Some(at), Some(country_entry), Some(state_entry)) =
        (list, windows.get("occupied_territory_country_entry"), windows.get("occupied_territory_state_entry"))
    else {
        return;
    };
    let bottom = at.y + at.h.max(120.0);
    let mut y = at.y;
    for e in o.entries.iter() {
        if y + 120.0 > bottom {
            break;
        }
        let key = format!("c{}", e.country);
        let mut ce = keyed(country_entry, &key, &[HIDDEN]);
        ui.hidden.insert(format!("garrison_{key}"));
        if let Some(flag) = &e.flag {
            ui.image_overrides.insert(format!("occupied_flag_{}", e.country), flag.clone());
        }
        if let Some(b) = find_mut(&mut ce, &format!("flag_{key}")) {
            b.name = format!("occupied_flag_{}", e.country);
            b.size = (crate::assets::gui::Len::Px(41.0), crate::assets::gui::Len::Px(26.0));
        }
        ui.text_overrides.insert(format!("country_name_{key}"), e.name.clone());
        ui.text_overrides.insert(format!("occupied_state_count_{key}"), format!("{}/{}", e.occupied, e.total));
        ui.text_overrides.insert(format!("selected_law_{key}"), e.law_name.clone());
        if let Some(button) = find_mut(&mut ce, &format!("select_law_button_{key}")) {
            button.name = format!("occupation_select_{}", e.country);
            button.pos.1 = crate::assets::gui::Len::Px(22.0);
        }
        if let Some(label) = find_mut(&mut ce, &format!("selected_law_{key}")) {
            label.pos.1 = crate::assets::gui::Len::Px(28.0);
        }
        if let Some(icon) = find_mut(&mut ce, &format!("select_law_icon_{key}")) {
            icon.pos.1 = crate::assets::gui::Len::Px(23.0);
            icon.frame = e.law_icon as u32;
        }
        ui.draw_element(canvas, &ce, Rect { x: at.x, y, w: 519.0, h: 120.0 });
        y += 46.0;
        for (j, s) in e.states.iter().enumerate() {
            if y + 60.0 > bottom {
                break;
            }
            let skey = format!("{key}s{j}");
            let se = keyed(state_entry, &skey, &[HIDDEN]);
            for name in ["select_law_button", "selected_law", "select_law_icon", "garrison"] {
                ui.hidden.insert(format!("{name}_{skey}"));
            }
            let detail = match o.tab {
                Tab::Resistance => {
                    format!("抵抗 {}% → {}% · 駐軍 {}%", s.resistance / 100, s.resistance_target / 100, s.garrison_coverage / 10)
                }
                Tab::Compliance => format!("順從 {}% · 駐軍 {}%", s.compliance / 100, s.garrison_coverage / 10),
            };
            ui.text_overrides.insert(format!("state_name_{skey}"), s.name.clone());
            ui.draw_element(canvas, &se, Rect { x: at.x + 4.0, y, w: 519.0, h: 60.0 });
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                &detail,
                Rect { x: at.x + 27.0, y: y + 30.0, w: 465.0, h: 25.0 },
                crate::assets::gui::TextAlign::Left,
                false,
            );
            y += 60.0;
        }
        y += 8.0;
    }
}

#[cfg(test)]
#[path = "occupation_ui_unit_tests.rs"]
mod tests;
