//! The faction panel (`countryfactionview.gui`): the player's faction, its
//! name and its members' flags. Faction goals, rules, manifestos and
//! influence charts are not modelled.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::Element;
use crate::assets::gui::TextAlign;
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "countryfactionview";

/// Elements for what the engine does not have: manifesto, power projection,
/// initiative, leaving the faction, becoming its leader, the goals and rules
/// tabs, and the influence pie chart (the members' flags grid stays).
const HIDDEN: &[&str] = &[
    "manifest_name",
    "manifest_progress",
    "power_projection_value",
    "faction_initiative",
    "become_leader",
    "tabs",
    "tab_content_parent_view",
    "tab_section_view_full_overlay_container",
    "Background_pie",
    "pie_chart_frame",
    "influence_pie_chart",
    "member_items_container",
    "member_countries",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// The panel's texts, set before its window is drawn.
pub fn set_summary(ui: &mut Ui, f: &Faction) {
    ui.text_overrides.insert("faction_name".into(), f.name.clone());
}

fn remove_named(e: &mut Element, name: &str) {
    e.children.retain(|c| c.name != name);
    for c in &mut e.children {
        remove_named(c, name);
    }
}

/// One faction member: its flag, name and division count.
pub struct Member {
    pub country: u16,
    pub name: String,
    pub flag: Option<Rc<Image>>,
    pub divisions: crate::intel_visibility::IntelCount,
}

/// The player's faction, if any. Owned data, so it can be built before the
/// draw without holding borrows into the world.
pub struct Faction {
    pub leader: u16,
    pub name: String,
    pub members: Vec<Member>,
    pub management: Option<crate::view::presentation::FactionTheaterManagementView>,
    pub editor: TheaterEditor,
}

#[derive(Clone, Debug, Default)]
pub struct TheaterEditor {
    pub open: bool,
    pub theater: u32,
    pub commander: Option<u32>,
    pub members: BTreeSet<u16>,
    pub regions: BTreeSet<u16>,
    pub commander_cursor: usize,
    pub member_cursor: usize,
    pub region_cursor: usize,
    pub error: Option<String>,
}
pub enum EditorAction {
    Changed,
    Commit,
    Remove(u32),
}
pub fn editor_click(button: &str, e: &mut TheaterEditor, v: &crate::view::presentation::FactionView) -> Option<EditorAction> {
    let m = v.theater_management.as_ref()?;
    let cycle = |cursor: &mut usize, len: usize, forward: bool| {
        if len > 0 {
            *cursor = if forward { (*cursor + 1) % len } else { (*cursor + len - 1) % len };
        }
    };
    match button {
        "ft_new" => {
            *e = TheaterEditor { open: true, ..Default::default() };
        }
        "ft_edit" => {
            let next = m.appointments.iter().position(|r| r.0 == e.theater).map_or(0, |i| (i + 1) % m.appointments.len().max(1));
            let row = m.appointments.get(next)?;
            *e = TheaterEditor {
                open: true,
                theater: row.0,
                commander: Some(row.1),
                members: row.2.iter().copied().collect(),
                regions: row.3.iter().copied().collect(),
                ..Default::default()
            };
        }
        "ft_close" => e.open = false,
        "ft_commander_prev" => cycle(&mut e.commander_cursor, m.commanders.len(), false),
        "ft_commander_next" => cycle(&mut e.commander_cursor, m.commanders.len(), true),
        "ft_commander_pick" => e.commander = m.commanders.get(e.commander_cursor % m.commanders.len().max(1)).map(|r| r.0),
        "ft_member_prev" => cycle(&mut e.member_cursor, v.members.len(), false),
        "ft_member_next" => cycle(&mut e.member_cursor, v.members.len(), true),
        "ft_member_pick" => {
            if let Some(row) = v.members.get(e.member_cursor % v.members.len().max(1)) {
                let id = row.appearance.country;
                if !e.members.remove(&id) {
                    e.members.insert(id);
                }
            }
        }
        "ft_region_prev" => cycle(&mut e.region_cursor, m.regions.len(), false),
        "ft_region_next" => cycle(&mut e.region_cursor, m.regions.len(), true),
        "ft_region_pick" => {
            if let Some(&(id, _)) = m.regions.get(e.region_cursor % m.regions.len().max(1))
                && !e.regions.remove(&id)
            {
                e.regions.insert(id);
            }
        }
        "ft_commit" => return Some(EditorAction::Commit),
        "ft_remove" if e.theater != 0 => return Some(EditorAction::Remove(e.theater)),
        _ => return None,
    }
    e.error = None;
    Some(EditorAction::Changed)
}

/// The faction's name from the history files if this is an original faction:
/// either the id is itself a localisation key (`Allies`), or it names a faction
/// template in `common/factions/templates` whose `name` is the key.
fn faction_name(ui: &Ui, game_dir: &std::path::Path, faction_id: &str) -> String {
    let direct = ui.loc.resolve(faction_id);
    if direct != faction_id {
        return direct;
    }
    for name in crate::query::presentation::faction_name_keys(game_dir, faction_id) {
        let resolved = ui.loc.resolve(&name);
        if resolved != name {
            return resolved;
        }
    }
    direct
}

/// The player's faction from the snapshot: everyone whose faction leader is
/// the player's. The faction's name is the one from the history files if this
/// is an original faction, else the leader's country name.
pub fn build(
    ui: &Ui,
    view: Option<&crate::view::presentation::FactionView>,
    front: &mut super::frontend::Frontend,
    game_dir: &std::path::Path,
) -> Option<Faction> {
    let view = view?;
    let name = view
        .history_name
        .as_ref()
        .map(|f| faction_name(ui, game_dir, f))
        .unwrap_or_else(|| super::labels::country_name(&ui.loc, view.appearance.as_ref()));
    let members = view
        .members
        .iter()
        .map(|m| Member {
            country: m.appearance.country,
            name: super::labels::country_name(&ui.loc, Some(&m.appearance)),
            flag: front.live_flag(game_dir, &m.appearance),
            divisions: m.divisions.clone(),
        })
        .collect();
    Some(Faction { leader: view.leader, name, members, management: view.theater_management.clone(), editor: Default::default() })
}

pub fn prepare(ui: &mut Ui) {
    ui.clickable.insert("countries_grid".into());
}

/// The members' flags in the influence grid, one crown on the leader.
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, f: &Faction) {
    let grid = layout_of(ui, "countries_grid");
    ui.clickable.remove("countries_grid");
    let (Some(at), Some(item)) = (grid, windows.get("faction_influence_item")) else { return };
    let (slot_w, slot_h) = (55.0, 80.0);
    for (i, m) in f.members.iter().enumerate() {
        let key = format!("m{}", m.country);
        let mut e = keyed(item, &key, &[HIDDEN]);
        if m.country != f.leader {
            remove_named(&mut e, "leader_items_container");
        } else {
            remove_named(&mut e, "member_items_container");
        }
        if let Some(flag) = &m.flag {
            ui.image_overrides.insert(format!("faction_member_{}", m.country), flag.clone());
        }
        if let Some(b) = find_mut(&mut e, &format!("flag_{key}")) {
            b.name = format!("faction_member_{}", m.country);
            ui.clickable.insert(b.name.clone());
        }
        ui.text_overrides
            .insert(format!("ratio_{key}"), ui.loc.template("ENGINE_FACTION_DIVISIONS", &[("COUNT", &m.divisions.to_string())]));
        let r = Rect { x: at.x + (i % 5) as f32 * slot_w, y: at.y + (i / 5) as f32 * slot_h, w: slot_w, h: slot_h };
        ui.draw_element(canvas, &e, r);
        if ui.hovered.as_deref() == Some(format!("faction_member_{}", m.country).as_str()) {
            super::draw_tooltip(ui, canvas, r.x + slot_w, r.y + slot_h, &m.name);
        }
    }
    draw_editor(ui, canvas, f, at);
}

fn editor_button(ui: &mut Ui, canvas: &mut Image, name: &str, text: &str, rect: Rect) {
    super::ui_helpers::fill_rect(canvas, rect, [48, 43, 34, 255]);
    ui.draw_text(canvas, "hoi_16mbs", text, rect, TextAlign::Centre, false);
    ui.hits.push(Hit { name: name.into(), rect });
}
fn draw_editor(ui: &mut Ui, canvas: &mut Image, f: &Faction, at: Rect) {
    let Some(m) = &f.management else {
        return;
    };
    let x = at.x;
    let y = (at.y + 250.0).min(canvas.height as f32 - 260.0).max(at.y);
    ui.draw_text(
        canvas,
        "hoi_18mbs",
        &format!("Theater appointments — initiative {:.1}", m.initiative),
        Rect { x, y, w: 510.0, h: 22.0 },
        TextAlign::Left,
        false,
    );
    for (i, (name, text)) in [("ft_new", "New theater"), ("ft_edit", "Edit next theater"), ("ft_close", "Close editor")].iter().enumerate()
    {
        editor_button(ui, canvas, name, text, Rect { x: x + i as f32 * 170.0, y: y + 25.0, w: 165.0, h: 24.0 });
    }
    let e = &f.editor;
    if !e.open {
        return;
    }
    let commander = m.commanders.get(e.commander_cursor % m.commanders.len().max(1));
    let selected = e.commander.and_then(|id| m.commanders.iter().find(|r| r.0 == id)).map_or("none".into(), |r| ui.loc.resolve(&r.1));
    let member = f.members.get(e.member_cursor % f.members.len().max(1));
    let region = m.regions.get(e.region_cursor % m.regions.len().max(1));
    let choices = [
        ("commander", commander.map_or("No eligible commander".into(), |r| format!("Choose {}", ui.loc.resolve(&r.1)))),
        (
            "member",
            member.map_or("No member".into(), |r| format!("{} {}", if e.members.contains(&r.country) { "[x]" } else { "[ ]" }, r.name)),
        ),
        (
            "region",
            region.map_or("No strategic region".into(), |r| {
                format!("{} {}: {}", if e.regions.contains(&r.0) { "[x]" } else { "[ ]" }, r.0, ui.loc.resolve(&r.1))
            }),
        ),
    ];
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        &format!("Theater {} · commander {} · members {} · regions {}", e.theater, selected, e.members.len(), e.regions.len()),
        Rect { x, y: y + 54.0, w: 510.0, h: 22.0 },
        TextAlign::Left,
        false,
    );
    for (i, (kind, label)) in choices.iter().enumerate() {
        let row = y + 80.0 + i as f32 * 28.0;
        editor_button(ui, canvas, &format!("ft_{kind}_prev"), "<", Rect { x, y: row, w: 32.0, h: 24.0 });
        editor_button(ui, canvas, &format!("ft_{kind}_pick"), label, Rect { x: x + 38.0, y: row, w: 420.0, h: 24.0 });
        editor_button(ui, canvas, &format!("ft_{kind}_next"), ">", Rect { x: x + 464.0, y: row, w: 32.0, h: 24.0 });
    }
    editor_button(ui, canvas, "ft_commit", "Apply selected appointment", Rect { x, y: y + 166.0, w: 280.0, h: 24.0 });
    if e.theater != 0 {
        editor_button(ui, canvas, "ft_remove", "Remove appointment", Rect { x: x + 290.0, y: y + 166.0, w: 206.0, h: 24.0 });
    }
    if let Some(error) = &e.error {
        ui.draw_text(canvas, "hoi_16mbs", error, Rect { x, y: y + 195.0, w: 510.0, h: 48.0 }, TextAlign::Left, false);
    }
}

/// A click on a member's flag: that country (shown in the diplomacy panel).
pub fn click(button: &str) -> Option<u16> {
    button.strip_prefix("faction_member_")?.parse().ok()
}
