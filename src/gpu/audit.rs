//! Which controls of the selected `.gui` windows this engine reacts to.
//!
//! The click dispatch lives in `App::click` (see `gpu/mod.rs`) and in the
//! per-panel `*_ui::click` functions. This module mirrors that routing, so a
//! layout can be checked without starting a game. Use `ui --audit --ui own`
//! or `ui --audit --ui original` with `--out FILE` to select the inventory.
//! Tests require each visible control to have a handler or a documented reason
//! for remaining inactive.

use super::{
    DISPLAY_ONLY, UNSUPPORTED_SHOWN, army_ui, construction_ui, decision_ui, deployment_ui, diplomacy_ui, division_designer_ui, doctrine_ui,
    event_ui, faction_ui, frontend, help_ui, logistics_ui, mapmode_for, navy_air_ui, occupation_ui, officer_ui, panel_for, politics_ui,
    production_ui, research_ui, settings_ui, state_ui, tension_ui, trade_ui, war_ui,
};
use crate::assets::gui::Element;
use crate::assets::ui::Ui;
use crate::render::Snapshot;
use crate::tech::TechData;
use std::collections::HashMap;

/// What a click on a control does today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// The dispatcher runs a command or changes what is shown.
    Wired,
    /// A panel's `hide_unsupported` (or one of the hidden lists in `gpu/mod.rs`)
    /// removes it: the original window has it, this engine does not show it.
    Hidden,
    /// Shown, and clicking says the system behind it is not ported yet.
    Notice,
    /// A display frame of the original window (`gpu/mod.rs::DISPLAY_ONLY`): it
    /// stays on screen, and a click on it is ignored.
    DisplayOnly,
    /// Drawn and clickable with nothing behind it: the dispatcher falls through
    /// to the generic `按钮「X」功能尚未接入` note. These are the gaps to close.
    Dead,
}

impl Status {
    /// The label used in `docs/ui-controls.md`.
    pub fn label(self) -> &'static str {
        match self {
            Status::Wired => "Wired",
            Status::Hidden => "Hidden",
            Status::Notice => "Hint only",
            Status::DisplayOnly => "Display only",
            Status::Dead => "Not wired",
        }
    }
}

/// Controls `App::click` handles by name rather than through a panel's `click`.
///
/// This mirrors the arms of `App::click`, `click_menu`, `click_unit_orders`,
/// `click_politics`, `click_occupation` and `click_designer`: keep it in sync
/// with those when a control is wired by name.
const ROUTED: &[&str] = &[
    "fleet_refuel_open",
    "searf_close",
    "searf_prev",
    "searf_next",
    "searf_less",
    "searf_more",
    "searf_fill",
    "searf_review",
    "searf_launch",
    "searf_back",
    "button_allied_plans",
    "increase_multisample_button",
    "decrease_multisample_button",
    "increase_refreshrate_button",
    "decrease_refreshrate_button",
    "increase_tex_quality_button",
    "decrease_tex_quality_button",
    "full_map_res_checkbox",
    "hq_shaders_checkbox",
    "cities_checkbox",
    "shadows_checkbox",
    "water_refl_checkbox",
    // Window routing: the top bar, the map-mode menu, the in-game menu.
    "menu_button",
    "mapmodes_all",
    "open_find_view_button",
    "close",
    "close_button",
    "pause_button_date",
    "pause_button_date_paused",
    "button_speedup",
    "button_speeddown",
    "add_national_goal_button",
    "open_designer_button",
    // The front end and the in-game menu.
    "single_player_button",
    "credits_button",
    "nudge_button",
    "exit_button",
    "back_button",
    "select_button",
    "menu_close_button",
    "menu_save_button",
    "menu_load_button",
    "menu_playthrough_stats_button",
    "menu_resign_button",
    "menu_quit_button",
    // The settings window, from the main menu and the in-game menu.
    "settings_button",
    "menu_gamesettings_button",
    "settings_tab_1",
    "settings_tab_2",
    "settings_tab_3",
    "settings_tab_4",
    "decrease_mode_button",
    "increase_mode_button",
    "decrease_resolution_button",
    "increase_resolution_button",
    "decrease_ui_scaling_button",
    "increase_ui_scaling_button",
    "ui_scale_reset",
    "event_sounds_checkbox",
    "musicplayer_button",
    "playlist_button",
    "music_next_button",
    "music_pause_button",
    "audio_open",
    "audio_close",
    "audio_next",
    "audio_previous",
    "audio_pause",
    "audio_page_next",
    "audio_page_previous",
    "audio_all_stations",
    "audio_station_next",
    "audio_station_previous",
    "vsync_checkbox",
    "trees_checkbox",
    "buildings_checkbox",
    "units_checkbox",
    "rivers_checkbox",
    "weather_checkbox",
    "ApplyButton",
    "BackButton",
    // The dismissed alerts list and the help window in the top bar.
    "dismissed_alerts_button",
    "help_button",
    // The army panel's own section: engine-drawn rows and buttons.
    "army_new",
    "army_add_selected",
    // The settings' autosave interval, language, and corner scrolling.
    "decrease_autosave_button",
    "increase_autosave_button",
    "decrease_language_button",
    "increase_language_button",
    "corner_scrolling_checkbox",
    // The wired settings sliders (gamma, scroll speed, zoom speed); their
    // renamed steppers and thumbs route through the same names.
    "gamma_slider",
    "scrollspeed_slider",
    "zoomspeed_slider",
    // The air and navy panels (`click_unit_orders`).
    "air_pick_wing",
    "air_create_fighter",
    "air_create_cas",
    "air_target",
    "air_embark_menu",
    "air_embark_close",
    "air_embark_prev",
    "air_embark_next",
    "air_rebase",
    "air_disband",
    "fleet_split_named",
    "fleet_ships_prev",
    "fleet_ships_next",
    "air_close",
    "fleet_new_menu",
    "fleet_create_surface",
    "fleet_create_sub",
    "fleet_target",
    "fleet_rebase",
    "fleet_disband",
    "fleet_close",
    // The occupation panel, and the politics button that opens it.
    "select_law_button",
    "garrison_template_button",
    "resistance_tab_button",
    "compliance_tab_button",
    "leave_faction_button",
    "manage_occupied_button",
    // The map-mode window's display switches.
    "button_fog",
    "day_night_toggle",
    "player_counters_toggle",
    "button_counters_color_mode",
    // The focus view and the state view.
    "drop_focus_button",
    "scorched_earth_state_button",
    // The division designer.
    "save_button",
    "save_and_deploy_button",
    "cancel_button",
    "reset_button",
    "duplicate_button",
    "delete_button",
    "designer_name",
    "designer_models_open",
    // Its priority strip and foreign-equipment checkbox write the draft.
    "priority_button_1",
    "priority_button_2",
    "priority_button_3",
    "foreign_equipment_allowed_button",
];

/// Prefixes of the controls whose name carries the row they belong to
/// (`close_production_line_7`, `recruit_3`, ...). Same source as `ROUTED`.
const ROUTED_PREFIXES: &[&str] = &[
    "searf_port_",
    "searf_cancel_",
    // The top bar, the alerts, the finds and the map-mode menu.
    "focus_",
    "select_mapmode_",
    "state_country_",
    "button_speedstep",
    "bookmark_",
    "pick_",
    "ctx_",
    "alert_",
    // The army panel's per-army buttons (`army_general_<id>`, ...).
    "army_general_",
    "army_front_",
    "army_move_",
    "army_exec_",
    "army_disband_",
    "army_pick_general_",
    "army_promote_leader_",
    "army_medal_award",
    "find_result_",
    // The panels whose rows the dispatcher numbers.
    "edit_template_",
    "air_pick_",
    "air_wing_",
    "air_mission_",
    "air_model_",
    "air_create_batch_",
    "air_embark_ship_",
    "air_carrier_stance_",
    "raid_leader_target_",
    "fleet_reserve_ship_",
    "fleet_select_",
    "fleet_mission_",
    "occupation_select_",
    "occupation_law_",
    "designer_plus_",
    "designer_minus_",
    "designer_support_",
    "designer_model_",
    "tank_",
    "event_option_",
    "audio_track_",
    "audio_station_",
];

/// The controls the panels' own `click` classifiers handle. These are the very
/// calls `App::click` makes, so a name they accept is wired by construction.
fn panel_click(button: &str) -> bool {
    if production_ui::click(button, false, false, &production_ui::ProductionUi::default()).is_some() {
        return true;
    }
    // The technology tree's controls only answer while the tree is open.
    let tree = research_ui::ResearchUi { tree_open: true, ..Default::default() };
    if research_ui::click(button, false, &tree, &Snapshot::default(), 0, &TechData::default()).is_some() {
        return true;
    }
    politics_ui::click(button, &politics_ui::PoliticsUi::default()).is_some()
        || deployment_ui::click(button).is_some()
        || decision_ui::click(button).is_some()
        || faction_ui::click(button).is_some()
        || diplomacy_ui::click(button).is_some()
        || construction_ui::click(button).is_some()
        || doctrine_ui::click(button).is_some()
        || war_ui::click(button).is_some()
        || trade_ui::click(button).is_some()
        || event_ui::click(button).is_some()
        || officer_ui::click(button).is_some()
        || tension_ui::click(button).is_some()
        || super::intelligence_ui::click(button).is_some()
}

/// Controls that are shown on purpose and answer with an explicit "not in the
/// engine yet" note (`frontend::UNSUPPORTED`, `politics_ui::UNSUPPORTED`,
/// `UNSUPPORTED_SHOWN`).
pub fn notice(button: &str) -> bool {
    frontend::UNSUPPORTED.contains(&button)
        || politics_ui::UNSUPPORTED.contains(&button)
        || settings_ui::UNSUPPORTED.contains(&button)
        || UNSUPPORTED_SHOWN.iter().any(|(name, _)| *name == button)
}

/// Whether the click dispatcher reacts to `button` at all.
pub fn wired(button: &str) -> bool {
    if settings_ui::SINGLEPLAYER_CONTROLS.contains(&button) {
        return true;
    }
    panel_for(button).is_some()
        || mapmode_for(button).is_some()
        || matches!(button, "mapmode_button_12" | "mapmode_button_12_s")
        || settings_ui::SLIDERS.iter().any(|slider| button == *slider || button.starts_with(&format!("{slider}_")))
        || ROUTED.contains(&button)
        || ROUTED_PREFIXES.iter().any(|p| button.starts_with(p))
        || panel_click(button)
}

/// The status of a drawn control.
pub fn classify(button: &str) -> Status {
    if wired(button) {
        Status::Wired
    } else if DISPLAY_ONLY.contains(&button) {
        Status::DisplayOnly
    } else if notice(button) {
        Status::Notice
    } else {
        Status::Dead
    }
}

/// The windows this engine can put on screen: what `compose_overlay` draws
/// (map, map modes, top bar and one panel at a time) plus the front end and the
/// in-game menu that `frontend::draw` draws.
pub fn audited_windows() -> Vec<&'static str> {
    vec![
        "frontend_background",
        "mainmenu_panel_bottom",
        "gamesetup_scenario_window",
        "gamesetup_interesting_countries_window",
        "ingamemenu",
        settings_ui::PANEL,
        help_ui::PANEL,
        "topbar",
        "mini_map_interface",
        "MapmodesInterface_Ingame",
        "nationalfocusview",
        production_ui::PANEL,
        research_ui::PANEL,
        construction_ui::PANEL,
        trade_ui::PANEL,
        deployment_ui::PANEL,
        division_designer_ui::PANEL,
        logistics_ui::PANEL,
        politics_ui::PANEL,
        decision_ui::PANEL,
        state_ui::PANEL,
        occupation_ui::PANEL,
        officer_ui::PANEL,
        "countryintelligenceagencyview",
        doctrine_ui::PANEL,
        faction_ui::PANEL,
        diplomacy_ui::PANEL,
        war_ui::PANEL,
        army_ui::PANEL,
        navy_air_ui::NAVY_PANEL,
        navy_air_ui::AIR_PANEL,
        tension_ui::PANEL,
    ]
}

/// The control kind as `Ui::draw_element` reads it: these take clicks.
fn is_button(e: &Element) -> bool {
    matches!(e.kind.as_str(), "buttontype" | "guibuttontype" | "checkboxtype")
}

/// The controls the engine draws without a handler, with what each would need.
///
/// Empty today: every visible control is wired, hidden, notice-only or
/// display-only. Anything that turns up as `未接通` is a new gap: wire it, hide
/// it, or add it here with the reason it is not.
const DEAD_REASONS: &[(&str, &str)] = &[];

/// Why a drawn control is not handled, if it is a known gap.
pub fn reason(button: &str) -> Option<&'static str> {
    DEAD_REASONS.iter().find(|(name, _)| *name == button).map(|(_, why)| *why)
}

fn collect(e: &Element, hidden_above: bool, ui: &Ui, out: &mut Vec<(String, Status)>) {
    let hidden = hidden_above || ui.hidden.contains(&e.name);
    if !e.name.is_empty() && is_button(e) {
        let status = if hidden { Status::Hidden } else { classify(&e.name) };
        out.push((e.name.clone(), status));
    }
    for child in &e.children {
        collect(child, hidden, ui, out);
    }
}

/// The status to report when one name appears several times in a window: what
/// the player can actually click wins over a copy that is hidden.
fn best(a: Status, b: Status) -> Status {
    let rank = |s| match s {
        Status::Wired => 0,
        Status::Notice => 1,
        Status::DisplayOnly => 2,
        Status::Dead => 3,
        Status::Hidden => 4,
    };
    if rank(a) <= rank(b) { a } else { b }
}

/// One window's controls, sorted by name, without duplicates.
pub fn window_controls(window_name: &str, window: &Element, ui: &Ui) -> Vec<(String, Status)> {
    let mut out = Vec::new();
    collect(window, false, ui, &mut out);
    let mut by_name: std::collections::BTreeMap<String, Status> = std::collections::BTreeMap::new();
    for (name, status) in out {
        by_name.entry(name).and_modify(|old| *old = best(*old, status)).or_insert(status);
    }
    by_name
        .into_iter()
        .map(|(name, status)| {
            // The intelligence panel reuses the top bar's `faction_button`
            // name, but its click reports that spymaster is unimplemented.
            let status = if window_name == help_ui::PANEL && help_ui::HIDDEN.contains(&name.as_str()) {
                Status::Hidden
            } else if window_name == "countryintelligenceagencyview" && name == "faction_button" && status == Status::Wired {
                Status::Notice
            } else {
                status
            };
            (name, status)
        })
        .collect()
}

/// Every audited window with its controls, in the order of `audited_windows()`.
pub fn inventory(ui: &Ui, windows: &HashMap<String, Element>) -> Vec<(String, Vec<(String, Status)>)> {
    audited_windows()
        .into_iter()
        .filter_map(|name| windows.get(name).map(|e| (name.to_owned(), window_controls(name, e, ui))))
        .filter(|(_, controls)| !controls.is_empty())
        .collect()
}

/// Hides that also remove a *handled* control, as `window/control`.
///
/// `Ui::hidden` is keyed by name and applies to every window, so a panel that
/// hides a name also removes the same name from unrelated windows (the doctrine
/// panel once hid `select_button`, which took away the front end's scenario and
/// country-select buttons). Only names that occur in that panel's own window
/// may be hidden.
pub fn conflicts(ui: &Ui, windows: &HashMap<String, Element>) -> Vec<String> {
    let mut out = Vec::new();
    for name in audited_windows() {
        let Some(e) = windows.get(name) else { continue };
        let mut found = Vec::new();
        collect(e, false, ui, &mut found);
        for (control, _) in found {
            // The map-mode buttons come in a pressed/unpressed pair and
            // `set_mapmode_buttons` hides the half that does not apply; that is
            // deliberate, unlike a panel hiding a name it does not own.
            if control.starts_with("mapmode_button_") {
                continue;
            }
            if ui.hidden.contains(&control) && wired(&control) {
                out.push(format!("{name}/{control}"));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// A markdown report of the inventory, for `docs/ui-controls.md`.
pub fn markdown(ui: &Ui, windows: &HashMap<String, Element>) -> String {
    let inventory = inventory(ui, windows);
    let count = |s: Status| inventory.iter().flat_map(|(_, c)| c).filter(|(_, x)| *x == s).count();
    let mut out = String::new();
    out.push_str("# UI control list (auto-generated)\n\n");
    let source = if ui.own_root() { "own" } else { "original" };
    out.push_str(&format!(
        "Generated by `aoww ui --audit --ui {source}` from the selected layout and click handlers. Single-player filters apply before counting. See `docs/gui.md#ui-function-audit` for the status definitions.\n\n"
    ));
    out.push_str(&format!(
        "Wired {}, hidden {}, hint only {}, display only {}, not wired {}.\n\n",
        count(Status::Wired),
        count(Status::Hidden),
        count(Status::Notice),
        count(Status::DisplayOnly),
        count(Status::Dead)
    ));
    out.push_str("The list covers the retained windows. Some panels hide or replace controls according to game state. Panel code creates numbered rows such as `close_production_line_7` and `recruit_3` at runtime. Those rows appear below as prefixes.\n\n");
    for (window, controls) in &inventory {
        out.push_str(&format!("## {window}\n\n| Control | Status | Notes |\n| --- | --- | --- |\n"));
        for (name, status) in controls {
            let why = if *status == Status::Dead { reason(name).unwrap_or("TBD") } else { "" };
            out.push_str(&format!("| `{name}` | {} | {why} |\n", status.label()));
        }
        out.push('\n');
    }
    // Controls whose name carries a row id: they are drawn from the simulation
    // data, so they have no fixed name in the `.gui` files.
    out.push_str("<a id=\"行內控制項名字裡帶編號\"></a>\n");
    out.push_str("## Inline controls (numbered in their names)\n\n");
    out.push_str("These controls are generated by panel code from data. The layout files contain only templates, so they are listed by prefix. Each prefix is recognized by the routing in `App::click` or by the `click` classifier of the corresponding panel.\n\n");
    out.push_str("| Prefix / name | Owner |\n| --- | --- |\n");
    for (prefix, owner) in ROW_CONTROLS {
        out.push_str(&format!("| `{prefix}` | {owner} |\n"));
    }
    out
}

/// Controls generated from the data, with the code that recognizes them.
const ROW_CONTROLS: &[(&str, &str)] = &[
    (
        "tank_designer_open / tank_chassis_<index> / tank_parent_<id> / tank_slot_<slot> / tank_module_pick_<module> / tank_upgrade_<upgrade>:<delta> / tank_name / tank_save / tank_reset / tank_close",
        "Tank chassis, variants, module and upgrade drafts, XP preview and saving new models (`tank_designer_ui`, `click_production`)",
    ),
    (
        "air_designer_open / air_frame_<index> / air_slot_<slot> / air_module_pick_<module> / air_name / air_save / air_reset / air_close",
        "Airframes, module drafts, XP preview and saving new models (`air_designer_ui`, `click_production`)",
    ),
    ("focus_<index>", "National focus tree (`App::click`)"),
    ("select_mapmode_<index>", "Map mode menu (`App::click`)"),
    ("bookmark_<index> / pick_<TAG>", "Scenarios and country selection (`click_menu`)"),
    ("ctx_state / ctx_country", "Province right-click menu (`App::click`)"),
    ("alert_<index>", "Alerts (`App::click`)"),
    ("find_result_<index>", "Search countries and states (`App::click`)"),
    ("close_production_line_<id>", "Production lines (`production_ui::click`)"),
    ("factories_add_1x_5x_10x_ / factories_sub_ / factories_grid_<id>", "Factory allocation (`production_ui::click`)"),
    ("choose_eq<type> / <category>_button", "Equipment types and categories (`production_ui::click`)"),
    (
        "equipment_button_<line> / choose_model_<design> / prod_picker_prev / prod_picker_next / prod_picker_cancel",
        "Switching, creating and paging production models (`production_ui::click`, `choose_production`)",
    ),
    ("research_slot_<n> / tech_<index> / <folder>_tab", "Technologies (`research_ui::click`)"),
    (
        "recruit_<template> / cancel_train_<index> / cancel_run_<index>_<count> / training_priority_<index>_<count>_<level> / training_location_<index>_<count>",
        "Recruitment, reinforcement priority and deployment location (`deployment_ui::click`)",
    ),
    ("lawgroup_<group> / law_<idea>", "Laws (`politics_ui::click`)"),
    ("event_option_<n>", "Event options (`event_ui::click`)"),
    (
        "edit_template_<index> / designer_cell_<n> / designer_line_<code> / designer_tab_line / designer_tab_equipment / designer_support_<n>",
        "Division template battalions, equipment requirements and support companies (`click_deployment`, `click_designer`)",
    ),
    (
        "designer_models_open / designer_model_pick_<id> / designer_model_category_<kind> / designer_model_mode / designer_model_auto / designer_model_apply / designer_model_back / designer_model_prev / designer_model_next",
        "Model preferences, strict issuing, automatic upgrading and paging for saved templates (`template_equipment_ui`, `click_designer`)",
    ),
    (
        "air_pick_ / air_wing_ / air_mission_<n> / air_embark_ship_<id>、fleet_select_ / fleet_mission_<n>",
        "Air force and navy panels (`click_unit_orders`)",
    ),
    ("occupation_select_<country> / occupation_law_<law>", "Occupation laws (`click_occupation`)"),
    ("advisor_open_<slot>_<seat> / advisor_pick_<character>_<advisor>_<seat>", "Officer corps advisors (`click_officer`)"),
    ("political_advisor_open_<seat> / political_advisor_pick_<character>_<advisor>_<seat>", "Political advisors (`click_politics`)"),
    (
        "exiles_grid / exile_reinstate_<country> / exile_equip_<country>",
        "Government-in-exile management, reinstatement and providing equipment (`politics_ui::click`, `click_politics`)",
    ),
];

/// Writes the report to `out` (`aoww ui --audit --out FILE`), and lists the
/// controls that are drawn but not handled, one `dead: WINDOW/CONTROL` per line.
pub fn write_report(game_dir: &std::path::Path, language: &str, out: &std::path::Path) -> Result<(), String> {
    let (ui, windows) = super::new_ui(game_dir, language);
    let inventory = inventory(&ui, &windows);
    let count = |s: Status| inventory.iter().flat_map(|(_, c)| c).filter(|(_, x)| *x == s).count();
    let text = markdown(&ui, &windows);
    std::fs::write(out, text).map_err(|e| format!("Failed to write {}: {e}", out.display()))?;
    println!(
        "controls: {} wired, {} hidden, {} notice-only, {} display-only, {} dead",
        count(Status::Wired),
        count(Status::Hidden),
        count(Status::Notice),
        count(Status::DisplayOnly),
        count(Status::Dead)
    );
    for (window, controls) in &inventory {
        for (name, status) in controls {
            if *status == Status::Dead {
                println!("dead: {window}/{name}");
            }
        }
    }
    for conflict in conflicts(&ui, &windows) {
        println!("conflict: {conflict} is handled but hidden by name");
    }
    Ok(())
}

#[cfg(test)]
#[path = "audit_unit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "audit_audio_registry_tests.rs"]
mod audio_registry_tests;
