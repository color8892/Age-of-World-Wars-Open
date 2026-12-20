//! The officer corps panel (`countryofficercorpview.gui`): the country's
//! army, navy and air chiefs, its high command (three chairs) and
//! theorists, each drawn from their character (portrait, name). A click on
//! an office opens the game's idea picker listing the characters who could
//! fill that seat, with their cost and what their traits do; a click on one
//! appoints them.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::Element;
use crate::assets::gui::Len;
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use crate::characters::CharacterData;
use crate::ideas_data::IdeaData;
use crate::render::Snapshot;
use std::collections::HashMap;

/// The panel's window name.
pub const PANEL: &str = "countryofficercorpview";

/// Native spirit widgets are replaced by the engine selector below. Other
/// hidden widgets include the HQ ribbon and the preferred tactic.
const HIDDEN: &[&str] = &[
    "army_hq_templates_toggle_container",
    "captured_generals_container",
    "deployed_hq_icon",
    "deployed_counter",
    "preferred_tactic_container",
    "army_spirits_view",
    "navy_spirits_view",
    "air_spirits_view",
    "modifiers_grid",
    "special_forces_doctrine_button",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// Native doctrine entries are containers with identically named `button`
/// children. Give only those actionable children unique engine IDs, preserving
/// their native geometry and sprites without modifying source .gui files.
pub fn wire_doctrine_buttons(window: &mut Element) {
    for name in ["land_doctrine_button", "naval_doctrine_button", "air_doctrine_button"] {
        if let Some(container) = find_mut(window, name)
            && let Some(button) = find_mut(container, "button")
        {
            button.name = name.into();
        }
    }
}

/// The office whose candidates are listed (slot, seat) and how far the
/// list is scrolled.
#[derive(Default)]
pub struct OfficerUi {
    pub picker: Option<(usize, u32)>,
    pub scroll: usize,
    pub spirit_slot: Option<usize>,
    pub spirit_page: usize,
    /// The country's preferred tactic and the command power (hundredths) choosing one costs, set by the
    /// app each frame for the command card.
    pub tactic: Option<String>,
    pub tactic_cost: i32,
}

/// The offices in display order, each with its grid, entry template and
/// slot width in the gui.
const SLOTS: [(&str, &str, &str, &str, f32); 5] = [
    ("army_chief", "army_chief_advisors", "army_chief_entry", "陆军司令", 70.0),
    ("navy_chief", "navy_chief_advisors", "navy_chief_entry", "海军司令", 70.0),
    ("air_chief", "air_chief_advisors", "air_chief_entry", "空军司令", 70.0),
    ("high_command", "high_command_advisors", "high_command_entry", "高级司令部", 60.0),
    ("theorist", "theorist_advisors", "country_view_advisor_entry", "理论家", 70.0),
];

/// The trait modifiers the simulation models, with localisation keys for the
/// candidate list's effect line.
const EFFECTS: [(&str, &str); 8] = [
    ("army_attack_factor", "陆军攻击"),
    ("army_defence_factor", "陆军防御"),
    ("army_org_factor", "陆军组织"),
    ("stability_factor", "稳定度"),
    ("war_support_factor", "战争支持"),
    ("research_speed_factor", "研究速度"),
    ("industrial_capacity_factory", "工厂产出"),
    ("political_power_gain", "政治点数"),
];

pub fn prepare(ui: &mut Ui) {
    for (_, grid, _, _, _) in SLOTS {
        ui.clickable.insert(grid.into());
    }
    // `draw_spirits` places the spirit slots and the command card by these two containers.
    ui.clickable.insert("high_command".into());
    ui.clickable.insert("air_header".into());
}

/// What one advisor's traits do, as a short line: the modelled modifiers
/// summed, as percents.
pub(crate) fn effects(ideas: &IdeaData, token: &str, loc: &crate::assets::loc::Loc) -> String {
    let Some(def) = ideas.ideas.get(token) else { return String::new() };
    let mut out = String::new();
    for (k, label) in EFFECTS {
        let Some(v) = def.modifiers.get(k).copied().filter(|v| *v != 0.0) else { continue };
        let label = loc.text(label);
        let sign = if v > 0.0 { "+" } else { "" };
        if k.ends_with("_factor") {
            out.push_str(&format!("{}{}%{} ", sign, aoww_types::cast::f32_to_i32((v * 100.0).round()), label));
        } else {
            out.push_str(&format!("{}{} {} ", sign, v, label));
        }
    }
    out.trim_end().to_owned()
}

pub fn draw(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    snap: &Snapshot,
    characters: &CharacterData,
    ideas: &IdeaData,
    state: &OfficerUi,
) {
    // The offices in display order: holders in their seats, then the add
    // button for the next free one.
    let mut grids: Vec<(usize, Rect, &Element, f32)> = Vec::new();
    for (slot, grid, template, _, width) in SLOTS.iter() {
        let Some(at) = layout_of(ui, grid) else { continue };
        let Some(entry) = windows.get(*template) else { continue };
        let Some(k) = snap.advisor_slots.iter().position(|(s, _, _)| s == slot) else { continue };
        grids.push((k, at, entry, *width));
    }
    for &(k, at, entry, width) in &grids {
        let Some((_, holders, _)) = snap.advisor_slots.get(k) else { continue };
        for (i, &ci) in holders.iter().enumerate() {
            draw_holder(ui, canvas, entry, characters, at, width, i, k, ci);
        }
        let seat = aoww_types::cast::to_u32(holders.len());
        if SLOTS.get(k).is_some_and(|s| seat < crate::characters::CharacterData::seat_count(s.0)) {
            draw_holder(ui, canvas, entry, characters, at, width, seat as usize, k, u32::MAX);
        }
    }
    // The picker: the game's idea window with the slot's candidates, their
    // cost and effect line.
    let Some((k, seat)) = state.picker else { return };
    let (Some(window), Some(entry)) = (windows.get("political_ideas_window"), windows.get("political_selectable_idea_entry_list")) else {
        return;
    };
    let Some((_, _, candidates)) = snap.advisor_slots.get(k) else { return };
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    let mut window = window.clone();
    if let (Some(t), Some(slot_def)) = (find_mut(&mut window, "title"), SLOTS.get(k)) {
        t.text = Some(ui.loc.text(slot_def.3));
    }
    ui.clickable.insert("grid".into());
    ui.draw_element(canvas, &window, full);
    ui.clickable.remove("grid");
    let Some(mut at) = layout_of(ui, "grid") else { return };
    if at.h <= 0.0 {
        at.h += 590.0 - 50.0 + 8.0;
    }
    for (i, &(ci, ai)) in candidates.iter().skip(state.scroll).enumerate() {
        let Some(ch) = characters.characters.get(ci as usize) else { continue };
        let Some(advisor) = ch.advisors.get(ai as usize) else { continue };
        let key = format!("cand{ci}");
        let mut e = keyed(entry, &key, &[]);
        if let Some(gfx) = &ch.portrait
            && let Some(icon) = find_mut(&mut e, &format!("icon_{key}"))
        {
            icon.sprite = Some(gfx.clone());
        }
        if let Some(t) = find_mut(&mut e, &format!("traits_container_{key}")) {
            t.pos = (Len::Px(84.0), Len::Px(0.0));
        }
        if let Some(t) = find_mut(&mut e, &format!("name_{key}")) {
            t.pos.1 = Len::Px(15.0);
        }
        if let Some(b) = find_mut(&mut e, &format!("idea_entry_bg_{key}")) {
            b.name = format!("advisor_pick_{ci}_{ai}_{seat}");
        }
        ui.text_overrides.insert(format!("name_{key}"), ui.loc.resolve(&ch.name));
        ui.text_overrides.insert(format!("traits_{key}"), effects(ideas, &advisor.token, &ui.loc));
        ui.text_overrides.insert(format!("cost_{key}"), snap.advisor_costs.get(&(ci, ai)).copied().unwrap_or(advisor.cost).to_string());
        ui.text_overrides.insert(format!("stats_{key}"), String::new());
        let r = Rect { x: at.x + 16.0, y: at.y + 10.0 + 76.0 * i as f32, w: 462.0, h: 74.0 };
        if r.y + r.h > at.y + at.h {
            break;
        }
        ui.draw_element(canvas, &e, r);
    }
}

/// One office drawn at seat `i`: the holder's portrait and name, or the add
/// button for an empty seat. Clicking either opens (or closes) the picker
/// for that seat.
fn draw_holder(
    ui: &mut Ui,
    canvas: &mut Image,
    entry: &Element,
    characters: &CharacterData,
    at: Rect,
    width: f32,
    i: usize,
    k: usize,
    ci: u32,
) {
    let x = at.x + width * i as f32;
    if x + width > at.x + at.w {
        return;
    }
    let key = format!("s{k}_{i}");
    let mut e = keyed(entry, &key, &[]);
    if ci != u32::MAX
        && let Some(ch) = characters.characters.get(ci as usize)
    {
        if let Some(gfx) = &ch.portrait
            && let Some(b) = find_mut(&mut e, &format!("button_{key}"))
        {
            b.sprite = Some(gfx.clone());
        }
        ui.text_overrides.insert(format!("leader_text_{key}"), ui.loc.resolve(&ch.name));
    } else if let Some(t) = find_mut(&mut e, &format!("leader_text_{key}")) {
        t.text = Some(String::new());
    }
    if let Some(b) = find_mut(&mut e, &format!("button_{key}")) {
        b.name = format!("advisor_open_{k}_{i}");
    }
    ui.draw_element(canvas, &e, Rect { x, y: at.y, w: width, h: at.h });
}

/// A click in the officer corps: open or close an office's candidate list,
/// or appoint a character to a seat.
pub enum Action {
    Toggle {
        slot: usize,
        seat: u32,
    },
    Hire {
        character: u32,
        advisor: u32,
        seat: u32,
    },
    /// The rosters live in the army and navy/air overviews.
    SpiritSlot(usize),
    SpiritPage(bool),
    SpiritChoose(String),
    OpenArmy,
    OpenNavy,
    /// Existing doctrine panel folder (land=0, naval=1, air=2).
    OpenDoctrine(usize),
    CycleTactic,
    RecruitLeader,
    RecruitNavyLeader,
}

pub fn click(button: &str) -> Option<Action> {
    match button {
        "commander_roster_army" | "commander_roster_division" => return Some(Action::OpenArmy),
        "commander_roster_navy" | "commander_roster_ship" => return Some(Action::OpenNavy),
        "land_doctrine_button" => return Some(Action::OpenDoctrine(0)),
        "naval_doctrine_button" => return Some(Action::OpenDoctrine(1)),
        "air_doctrine_button" => return Some(Action::OpenDoctrine(2)),
        "officer_tactic_cycle" => return Some(Action::CycleTactic),
        "officer_recruit_leader" => return Some(Action::RecruitLeader),
        "officer_recruit_navy" => return Some(Action::RecruitNavyLeader),
        _ => {}
    }
    if let Some(rest) = button.strip_prefix("military_spirit_slot_") {
        return Some(Action::SpiritSlot(rest.parse().ok()?));
    }
    if button == "military_spirit_prev" {
        return Some(Action::SpiritPage(false));
    }
    if button == "military_spirit_next" {
        return Some(Action::SpiritPage(true));
    }
    if let Some(id) = button.strip_prefix("military_spirit_pick_") {
        return Some(Action::SpiritChoose(id.to_owned()));
    }
    if let Some(rest) = button.strip_prefix("advisor_open_") {
        let (k, s) = rest.split_once('_')?;
        return Some(Action::Toggle { slot: k.parse().ok()?, seat: s.parse().ok()? });
    }
    let rest = button.strip_prefix("advisor_pick_")?;
    let mut parts = rest.split('_');
    let (Some(c), Some(a), Some(s), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return None };
    Some(Action::Hire { character: c.parse().ok()?, advisor: a.parse().ok()?, seat: s.parse().ok()? })
}

#[cfg(test)]
#[path = "officer_ui_doctrine_entry_tests.rs"]
mod doctrine_entry_tests;

/// Engine selector; action IDs feed the ordinary player-action receipt route.
pub fn draw_spirits(ui: &mut Ui, canvas: &mut Image, rows: &[crate::sim::MilitarySpiritOption], state: &OfficerUi) {
    use super::ui_helpers::button;
    use crate::assets::gui::TextAlign;
    // Inside the drawer, under the three service cards: the five spirit slots, then the command card. The
    // list of choices for an open slot opens to the left of the drawer.
    let (Some(high), Some(air)) = (super::ui_helpers::layout_of(ui, "high_command"), super::ui_helpers::layout_of(ui, "air_header")) else {
        return;
    };
    ui.clickable.remove("high_command");
    ui.clickable.remove("air_header");
    let width = 456.0_f32.min(canvas.width as f32);
    let below_top = air.y + air.h + 10.0;
    let needed_height = crate::sim::MILITARY_SPIRIT_SLOTS.len() as f32 * 27.0 + 62.0;
    let (x, top) = if below_top + needed_height <= canvas.height as f32 {
        (high.x.max(0.0), below_top)
    } else if high.x < canvas.width as f32 * 0.5 {
        ((air.x + air.w + 16.0).min((canvas.width as f32 - width).max(0.0)), high.y.max(60.0))
    } else {
        ((high.x - width - 16.0).max(8.0), high.y.max(60.0))
    };
    for (i, (category, _)) in crate::sim::MILITARY_SPIRIT_SLOTS.iter().enumerate() {
        let held = rows.iter().find(|r| r.category == *category && r.held).map_or("—", |r| r.id.as_str());
        let label = format!("{}: {}", ui.loc.resolve(category), ui.loc.resolve(held));
        button(ui, canvas, &format!("military_spirit_slot_{i}"), &label, Rect { x, y: top + i as f32 * 27.0, w: width, h: 25.0 }, true);
    }
    let english = ui.loc.language.contains("english");
    let cy = top + crate::sim::MILITARY_SPIRIT_SLOTS.len() as f32 * 27.0 + 8.0;
    let tactic = state.tactic.as_deref().map_or_else(|| "—".to_owned(), |t| ui.loc.resolve(t));
    let label = match (english, state.tactic_cost) {
        (true, c) => format!("Preferred tactic: {tactic} ({:.0} command power per change)", c as f64 / 100.0),
        (false, c) => format!("偏好戰術：{tactic}（每次更換 {:.0} 指揮點數）", c as f64 / 100.0),
    };
    button(ui, canvas, "officer_tactic_cycle", &label, Rect { x, y: cy, w: width, h: 25.0 }, true);
    let col = (width - 8.0) / 2.0;
    button(
        ui,
        canvas,
        "officer_recruit_leader",
        if english { "Recruit army leader" } else { "招募軍長" },
        Rect { x, y: cy + 29.0, w: col, h: 25.0 },
        true,
    );
    button(
        ui,
        canvas,
        "officer_recruit_navy",
        if english { "Recruit navy leader" } else { "招募海軍將領" },
        Rect { x: x + col + 8.0, y: cy + 29.0, w: col, h: 25.0 },
        true,
    );
    let picker_w = 350.0_f32.min(canvas.width as f32);
    let x = if high.x < canvas.width as f32 * 0.5 && x + width + 16.0 + picker_w <= canvas.width as f32 {
        x + width + 16.0
    } else {
        (x - 16.0 - picker_w).max(0.0)
    };
    let width = picker_w;
    let Some(slot_def) = state.spirit_slot.and_then(|i| crate::sim::MILITARY_SPIRIT_SLOTS.get(i)) else {
        return;
    };
    let category = slot_def.0;
    let choices: Vec<_> = rows.iter().filter(|r| r.category == category).collect();
    let page = state.spirit_page.min(choices.len().saturating_sub(1) / 4);
    let mut y = 340.0;
    if choices.is_empty() {
        ui.draw_text(canvas, "hoi_16mbs", "No visible ideas in this slot", Rect { x, y, w: width, h: 24.0 }, TextAlign::Left, false);
        y += 28.0;
    }
    for r in choices.iter().skip(page * 4).take(4) {
        let label = format!(
            "{} [{}]",
            ui.loc.resolve(&r.id),
            r.cost_hundredths.map_or_else(|| "—".into(), |v| format!("{:.1} {} XP", v as f64 / 100.0, r.branch))
        );
        button(ui, canvas, &format!("military_spirit_pick_{}", r.id), &label, Rect { x, y, w: width, h: 25.0 }, r.reason.is_none());
        y += 26.0;
        if let Some(reason) = &r.reason {
            ui.draw_text(canvas, "hoi_16mbs", reason, Rect { x, y, w: width, h: 22.0 }, TextAlign::Left, false);
        }
        y += 22.0;
    }
    button(ui, canvas, "military_spirit_prev", "<", Rect { x, y, w: 70.0, h: 24.0 }, page > 0);
    button(ui, canvas, "military_spirit_next", ">", Rect { x: x + 80.0, y, w: 70.0, h: 24.0 }, (page + 1) * 4 < choices.len());
}

#[cfg(test)]
#[path = "officer_ui_military_spirit_input_tests.rs"]
mod military_spirit_input_tests;
