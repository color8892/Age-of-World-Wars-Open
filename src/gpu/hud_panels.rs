use super::{
    HIDDEN_MINIMAP, Labels, MINIMAP, army_ui, construction_ui, decision_ui, deployment_ui, diplomacy_ui, division_designer_ui, doctrine_ui,
    faction_ui, focus_ui, frontend, labels, logistics_ui, navy_air_ui, occupation_ui, officer_ui, politics_ui, production_ui, research_ui,
    settings_ui, state_ui, tension_ui, trade_ui, units, war_ui,
};
use crate::assets::{self, gui::Element, image::Image, ui::Ui};
use crate::game_data::GameData;
use crate::render::{MapMode, Snapshot};
use crate::sim::World;
use glam::Vec2;
use std::collections::HashMap;
use std::path::Path;

/// Day of the year (0..365) on the game's 365-day calendar.
pub(super) fn day_of_year((_, m, d): (u32, u32, u32)) -> f32 {
    const MONTH_START: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    (MONTH_START.get((m.clamp(1, 12) - 1) as usize).copied().unwrap_or(0) + d - 1) as f32
}

/// The top bar's date. The pattern comes from the engine's own table and the
/// month name from the game's month keys (`January` … `December`), so each
/// language pack reads the way it writes dates.
pub(super) fn date_text(ui: &Ui, (y, m, d): (u32, u32, u32)) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let month = MONTHS.get((m.clamp(1, 12) - 1) as usize).copied().unwrap_or("January");
    ui.loc.template("ENGINE_DATE", &[("YEAR", &y.to_string()), ("MONTH", &ui.loc.text(month)), ("DAY", &d.to_string())])
}

pub(super) fn format_amount(v: f64) -> String {
    if v >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.1}K", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

/// Top-bar text for the player country: factories and manpower of the states it
/// holds, divisions on the map, 1936 history values, and zero for systems the
/// simulation does not model yet.
pub(super) fn topbar_values(ui: &Ui, player: u16, data: &GameData, snap: &Snapshot, date: (u32, u32, u32)) -> Vec<(&'static str, String)> {
    let mut dock = 0;
    for s in &data.states {
        // A state counts for whoever holds its main victory-point province.
        let capital = s.victory_points.iter().max_by_key(|v| v.1).map(|v| v.0).or(s.provinces.first().copied());
        if capital.and_then(|p| snap.controller.get(p as usize)).is_some_and(|&c| c == player) {
            dock += s.dockyards;
        }
    }
    // Factories are live: the country AI builds more over time.
    let (civ, mil) = snap.factories.get(player as usize).copied().unwrap_or((0, 0));
    let manpower = snap.manpower.get(player as usize).copied().unwrap_or(0);
    let cap_weather = snap
        .capital
        .get(player as usize)
        .and_then(|&cap| snap.weather.get(cap as usize))
        .copied()
        .unwrap_or(crate::sim::WeatherCondition::Clear);
    vec![
        ("DateText", date_text(ui, date)),
        ("industrial_capacity", format!("{civ}/{mil}/{dock}")),
        ("manpower", format_amount(manpower as f64)),
        ("stability", format!("{}%", snap.stability.get(player as usize).copied().unwrap_or(500) / 10)),
        ("war_support", format!("{}%", snap.war_support.get(player as usize).copied().unwrap_or(500) / 10)),
        ("convoys_count", snap.convoys.get(player as usize).copied().unwrap_or(0).to_string()),
        ("pol_power", format!("{}", snap.political_power.get(player as usize).copied().unwrap_or(0) / 100)),
        ("command_power_value", format!("{}", snap.command_power.get(player as usize).copied().unwrap_or(0) / 100)),
        ("experience_value", format!("{:.1}", snap.army_experience.get(player as usize).copied().unwrap_or(0) as f32 / 100.0)),
        (
            "navy_experience_value",
            format!(
                "{}/{}",
                snap.ships.get(player as usize).copied().unwrap_or(0),
                snap.submarines.get(player as usize).copied().unwrap_or(0)
            ),
        ),
        (
            "air_experience_value",
            format!("{}/{}", snap.fighters.get(player as usize).copied().unwrap_or(0), snap.cas.get(player as usize).copied().unwrap_or(0)),
        ),
        ("fuel_value", format_amount(snap.fuel.get(player as usize).copied().unwrap_or(0) as f64)),
        ("supply_value", cap_weather.name().into()),
        ("threat_value", format!("{:.0}%", snap.tension as f64 / 10.0)),
    ]
}

/// Placeholder badges for systems not simulated yet (decisions, intelligence, factions...).
pub(super) const HIDDEN_TOPBAR: &[&str] = &[
    "observer_flag_overlay",
    "decision_view_alert_glow",
    "decisionview_amount_timeout_bg",
    "decisionview_amount_timeout_items",
    "decisionview_amount_to_take_bg",
    "decisionview_amount_to_take_items",
    "intelview_ops_prepared_or_completed_bg",
    "intelview_ops_prepared_or_completed_items",
    "intelview_ops_available_bg",
    "intelview_ops_available_items",
    "prototype_rewards_aquired_bg",
    "prototype_rewards_aquired",
    "initiative_text",
    "faction_icon",
    "non_delivering_contracts",
    "non_delivering_contract_amount",
    "ongoing_contract_amount",
];

/// Controls whose system is not ported: they stay on screen like the rest of the
/// original art, and a click says which system is missing instead of naming the
/// control. `aoww ui --audit` reads this list to mark them "notice only".
pub(super) const UNSUPPORTED_SHOWN: &[(&str, &str)] = &[
    // These intelligence features still depend on systems not ported yet.
    ("operations_tab_button", "情報行動目前僅接入抵抗聯絡與煽動抵抗"),
];

/// Controls the original windows use only as display frames (an icon with a
/// tooltip, no action in the game either). They stay on screen like the rest of
/// the original art, but a click on them is ignored instead of answering with
/// the generic "not wired" note.
pub(super) const DISPLAY_ONLY: &[&str] = &[
    // The war overview's icon frames; their numbers are separate elements.
    "attacker_casualty",
    "attacker_divisions",
    "attacker_ic",
    "attacker_participants",
    "defender_casualty",
    "defender_divisions",
    "defender_ic",
    "defender_participants",
    // The state view draws the controller's flag into this frame.
    "controller_flag",
    // The designer's division symbol: engine art, no picker behind it.
    "div_templ_symbol_button",
    // The decorative strip underneath the settings tabs.
    "tabs_bottom",
];

/// Map-mode buttons of `MapmodesInterface_Ingame` (the layout without the La
/// Resistance DLC): button number, icon-strip frame, and the map mode it shows
/// here. The game assigns the frames in code; these follow the order of the
/// strips (big: army, air, navy; small: ..., terrain = 10, supply = 16).
pub(super) const MAPMODE_BUTTONS: &[(u32, u32, Option<MapMode>)] = &[
    (1, 1, Some(MapMode::Political)),
    (2, 3, Some(MapMode::Naval)),
    (3, 2, Some(MapMode::Air)),
    (5, 16, Some(MapMode::Supply)),
    (6, 10, Some(MapMode::Terrain)),
    (7, 7, Some(MapMode::Resistance)),
    (8, 8, Some(MapMode::Compliance)),
    (9, 9, Some(MapMode::Resources)),
    (10, 6, Some(MapMode::Infrastructure)),
    (11, 11, Some(MapMode::Factions)),
];

/// Elements of the map-mode window for systems or DLC layouts not used here.
pub(super) const HIDDEN_MAPMODES: &[&str] = &[
    "4_button_mapmode",
    "social_view_interface_window",
    "mapmode_button_4",
    "mapmode_button_4_s",
    "mapmode_button_4_s_bg",
    "mapmode_button_4_bg",
    "mapmode_button_12_s",
    "mapmode_button_12_s_bg",
    "tutorial_highlight_default_mapmode",
    "logistics_tutorial_glow_1",
    "logistics_tutorial_glow_2",
];

/// Shows each map-mode button's icon, pressed for the current mode.
pub(super) fn set_mapmode_buttons(ui: &mut Ui, mode: MapMode) {
    if mode == MapMode::Radar {
        ui.hidden.remove("mapmode_button_radar_bg");
    } else {
        ui.hidden.insert("mapmode_button_radar_bg".into());
    }
    for &(n, frame, m) in MAPMODE_BUTTONS {
        let (plain, pressed) = (format!("mapmode_button_{n}"), format!("mapmode_button_{n}_s"));
        let pressed_bg = format!("mapmode_button_{n}_s_bg");
        ui.frame_overrides.insert(plain.clone(), frame);
        ui.frame_overrides.insert(pressed.clone(), frame);
        if m == Some(mode) {
            ui.hidden.insert(plain);
            ui.hidden.remove(&pressed);
            ui.hidden.remove(&pressed_bg);
        } else {
            ui.hidden.remove(&plain);
            ui.hidden.insert(pressed);
            ui.hidden.insert(pressed_bg);
        }
    }
}

/// The map mode a map-mode button selects, if it is one we support.
pub(super) fn mapmode_for(button: &str) -> Option<MapMode> {
    if button == "button_radar" {
        return Some(MapMode::Radar);
    }
    let n: u32 = button.strip_prefix("mapmode_button_")?.trim_end_matches("_s").parse().ok()?;
    MAPMODE_BUTTONS.iter().find(|b| b.0 == n).and_then(|b| b.2)
}

/// The trade panel's seller rows for one resource: every country still
/// offering units of it, most first, with names and flags.
pub(super) fn trade_rows_for(
    ui: &Ui,
    snap: &Snapshot,
    world: &World,
    front: &mut frontend::Frontend,
    game_dir: &Path,
    player: u16,
    state: &trade_ui::TradeUi,
) -> Vec<trade_ui::Row> {
    let mut rows: Vec<trade_ui::Row> = crate::query::economy_ui::trade_offers(snap, player, state.selected)
        .into_iter()
        .map(|offer| {
            let c = offer.seller;
            trade_ui::Row {
                seller: c,
                name: country_name(&ui.loc, world, c),
                flag: live_flag(front, game_dir, world, c),
                offer: offer.offer,
                bought: offer.bought,
                convoys: offer.convoys,
            }
        })
        .collect();
    // The panel's sort buttons; without one the game shows most first.
    trade_ui::sort_rows(&mut rows, state.sort, state.ascending);
    rows
}

/// The world-tension window's rows: one per logged change of the world tension,
/// newest last in the log (the window decides how to order them).
pub(super) fn tension_rows_for(
    ui: &Ui,
    world: &World,
    front: &mut frontend::Frontend,
    game_dir: &Path,
    log: &[crate::sim::TensionEntry],
    state: &tension_ui::TensionUi,
) -> Vec<tension_ui::Row> {
    let name = |c: u16| -> String { country_name(&ui.loc, world, c) };
    let mut rows: Vec<tension_ui::Row> = log
        .iter()
        .map(|e| {
            let (y, m, d) = aoww_core::sim::world_day::date_of(e.day);
            tension_ui::Row {
                name: name(e.a),
                flag: live_flag(front, game_dir, world, e.a),
                date: format!("{y}.{m}.{d}"),
                value: e.delta,
                reason: tension_reason(ui, e, &name),
            }
        })
        .collect();
    tension_ui::sort_rows(&mut rows, state.sort, state.ascending);
    if state.sort == tension_ui::Sort::Date && !state.ascending {
        // The log is chronological; the window shows the newest first.
        rows.reverse();
    }
    rows
}

/// The tension window's reason column, from the game's own strings: a script's
/// own name for the change, else the key the vanilla window uses for that
/// cause, with `$TARGET$`/`$COUNTRY$` filled in.
pub(super) fn tension_reason(ui: &Ui, e: &crate::sim::TensionEntry, name: &dyn Fn(u16) -> String) -> String {
    use crate::sim::TensionCause;
    if !e.label.is_empty() {
        // Scripts pass a localisation key; a plain string would be shown as is.
        return ui.loc.resolve(&e.label);
    }
    let (key, country) = match e.cause {
        TensionCause::Justify => ("GENERATE_WAR_GOAL_THREAT", e.b),
        // A guarantor entering the war declared war on the attacker, which is
        // how the game's own log reads.
        TensionCause::DeclareWar | TensionCause::Guarantee => ("THREAT_CB_WAR", e.b),
        // `a` is the country that capitulated, `b` the one that annexed it.
        TensionCause::Capitulation => ("THREAT_ANNEX_COUNTRY", e.a),
        TensionCause::Script | TensionCause::Other => return String::new(),
    };
    if e.cause != TensionCause::Capitulation && !e.cause.takes_target() {
        return String::new();
    }
    let target = name(country);
    ui.loc.resolve(key).replace("$TARGET$", &target).replace("$COUNTRY$", &target)
}

/// Top-bar button -> panel window it opens (as in the game).
pub(super) const PANEL_BUTTONS: &[(&str, &str)] = &[
    ("threat_button", tension_ui::PANEL),
    ("threat_value_button", tension_ui::PANEL),
    ("player_flag", politics_ui::PANEL),
    ("politics_button", politics_ui::PANEL),
    ("decisionview_button", decision_ui::PANEL),
    ("intel_agency_button", "countryintelligenceagencyview"),
    ("technology_button", research_ui::PANEL),
    ("diplomacy_button", diplomacy_ui::PANEL),
    ("trade_button", trade_ui::PANEL),
    ("construction_button", construction_ui::PANEL),
    ("production_button", production_ui::PANEL),
    ("deployment_button", deployment_ui::PANEL),
    ("logistics_button", logistics_ui::PANEL),
    ("officer_corp_button", officer_ui::PANEL),
    ("army_button", army_ui::PANEL),
    ("faction_button", faction_ui::PANEL),
    ("navy_button", navy_air_ui::NAVY_PANEL),
    ("air_button", navy_air_ui::AIR_PANEL),
];

pub(super) fn panel_for(button: &str) -> Option<&'static str> {
    PANEL_BUTTONS.iter().find(|(name, _)| *name == button).map(|(_, panel)| *panel)
}

/// Elements of the focus window that the game fills or shows from code
/// (continuous focuses, search, zoom, filters, tutorial glows).
pub(super) const HIDDEN_FOCUSVIEW: &[&str] = &[
    "continuous_focus_window",
    "find_view",
    "zoom_slider_container",
    "filter_container",
    "filter_grid_main_container",
    "shortcut_grid_container",
    "toggle_shortcuts",
    "search_tooltip",
    "focus_tree_scripted_window_container",
    "tutorial_glow_1",
    "tutorial_glow_2",
    "tutorial_glow_3",
    "tutorial_glow_4",
    "drop_continuous_focus_button",
    "continuous_glow",
    "continuous_small_glow",
    "nat_spirit_glow_overlay",
    // The political power cost of changing focus: not modelled.
    "focus_cost",
];

/// Localised state names by the game's state id.
pub(super) fn state_names(ui: &Ui, data: &GameData) -> HashMap<u32, String> {
    data.states.iter().map(|s| (s.id, ui.loc.resolve(&format!("STATE_{}", s.id)))).collect()
}

/// The player's focus tree as the focus window shows it.
pub(super) fn focus_view<'a>(
    world: &'a World,
    snap: &'a Snapshot,
    player: u16,
    scroll: Vec2,
    state_name: &'a dyn Fn(u32) -> Option<String>,
) -> Option<focus_ui::FocusView<'a>> {
    let focus = crate::query::app::focus_panel(&crate::query::RULES, world, snap, player)?;
    Some(focus_ui::FocusView {
        bypass: focus.bypass,
        tree: focus.tree,
        done: focus.done,
        current: focus.current,
        allowed: focus.allowed,
        scroll,
        state_name,
    })
}

/// The politics panel's "active goal": the current focus's icon and name, and
/// the focus window's title.
pub(super) fn set_focus_overrides(ui: &mut Ui, world: &World, snap: &Snapshot, data: &GameData, player: u16) {
    let country = data.countries.get(player as usize).map_or_else(String::new, |c| ui.loc.resolve(&c.tag));
    ui.text_overrides.insert("national_focus_title".into(), format!("{country} 國策"));
    match crate::query::app::active_focus(&crate::query::RULES, world, snap, player) {
        Some(f) => {
            let name = focus_ui::focus_name(ui, &f.name_key);
            ui.text_overrides.insert("active_goal/title".into(), format!("{name}（還剩 {} 天）", f.days_left));
            ui.set_sprite_image_override("goal_icon", &f.icon_key, 1);
        }
        _ => {
            ui.text_overrides.insert("active_goal/title".into(), "未选择国策（点右侧按钮或按 N）".into());
            ui.clear_image_override("goal_icon");
        }
    }
}

pub(super) fn new_ui(game_dir: &Path, language: &str) -> (Ui, HashMap<String, Element>) {
    let (root, _) = assets::ui_source::active_root(game_dir);
    let gfx = assets::gfx::load_for_ui(game_dir);
    let loc = assets::loc::Loc::load_for_ui(game_dir, language);
    let windows = assets::gui::load_all(&root);
    new_ui_from_sources(game_dir, gfx, loc, windows)
}

pub(super) fn new_ui_from_sources(
    game_dir: &Path,
    gfx: assets::gfx::GfxDb,
    loc: assets::loc::Loc,
    mut windows: HashMap<String, Element>,
) -> (Ui, HashMap<String, Element>) {
    if let Some(window) = windows.get_mut(officer_ui::PANEL) {
        officer_ui::wire_doctrine_buttons(window);
    }
    // These controls require platform accounts or network services. Remove
    // them from the in-memory layout tree while leaving original assets intact.
    frontend::remove_online_elements(&mut windows);
    settings_ui::remove_online_elements(&mut windows);
    assets::gui::remove_named_elements(
        &mut windows,
        &[
            "reopen_ingame_lobby_container",
            "reopen_ingame_lobby",
            "reopen_ingame_lobby_label",
            "handle_pinged",
            "offensive_ping",
            "defensive_ping",
        ],
    );
    let mut ui = Ui::from_active_layout(game_dir, gfx, loc);
    for name in HIDDEN_TOPBAR.iter().chain(HIDDEN_MAPMODES).chain(HIDDEN_MINIMAP).chain(HIDDEN_FOCUSVIEW) {
        ui.hidden.insert((*name).into());
    }
    ui.clickable.insert(MINIMAP.into());
    production_ui::hide_unsupported(&mut ui);
    research_ui::hide_unsupported(&mut ui);
    politics_ui::hide_unsupported(&mut ui);
    deployment_ui::hide_unsupported(&mut ui);
    construction_ui::hide_unsupported(&mut ui);
    diplomacy_ui::hide_unsupported(&mut ui);
    logistics_ui::hide_unsupported(&mut ui);
    decision_ui::hide_unsupported(&mut ui);
    trade_ui::hide_unsupported(&mut ui);
    faction_ui::hide_unsupported(&mut ui);
    war_ui::hide_unsupported(&mut ui);
    occupation_ui::hide_unsupported(&mut ui);
    doctrine_ui::hide_unsupported(&mut ui);
    state_ui::hide_unsupported(&mut ui);
    navy_air_ui::hide_unsupported(&mut ui);
    army_ui::hide_unsupported(&mut ui);
    division_designer_ui::hide_unsupported(&mut ui);
    officer_ui::hide_unsupported(&mut ui);
    tension_ui::hide_unsupported(&mut ui);
    // The top bar's ratio bars are progress bars; not filled from the simulation yet.
    for bar in ["industrial_ratio_bar", "convoys_ratio_bar", "fuel_ratio_bar", "supply_ratio_bar"] {
        ui.hidden.insert(bar.into());
    }
    set_mapmode_buttons(&mut ui, MapMode::Political);
    (ui, windows)
}

pub(super) fn country_name(loc: &assets::loc::Loc, world: &World, country: u16) -> String {
    labels::country_name(loc, crate::query::presentation::country_appearance(world, country).as_ref())
}

pub(super) fn live_flag(front: &mut frontend::Frontend, game_dir: &Path, world: &World, country: u16) -> Option<std::rc::Rc<Image>> {
    crate::query::presentation::country_appearance(world, country).and_then(|appearance| front.live_flag(game_dir, &appearance))
}

pub(super) fn state_view(
    ui: &Ui,
    snap: &Snapshot,
    world: &World,
    data: &GameData,
    front: &mut frontend::Frontend,
    game_dir: &Path,
    names: &HashMap<u32, String>,
    player: u16,
    province: u32,
) -> Option<state_ui::StateInfo> {
    let details = crate::query::economy_ui::state_details(&crate::query::RULES, world, snap, player, province)?;
    let live = crate::query::state_details::state_live_details(&crate::query::RULES, world, player, province)?;
    let mut country = |id: u16| {
        data.countries.get(id as usize)?;
        Some(state_ui::Country { id, name: country_name(&ui.loc, world, id), flag: live_flag(front, game_dir, world, id) })
    };
    Some(state_ui::build(ui, &details, &live, &mut country, names))
}

pub(super) fn new_labels(game_dir: &Path, ui: &Ui, world: &World) -> Result<Labels, String> {
    let names = labels::live_country_names(&ui.loc, &crate::query::presentation::country_appearances(world));
    Labels::new(game_dir, &ui.gfx, &ui.loc.language, names, crate::query::app::map_geometry(world))
}

pub(super) fn set_live_player_flag(ui: &mut Ui, game_dir: &Path, world: &World, player: u16) {
    if let Some(flag) = crate::query::presentation::country_appearance(world, player)
        .and_then(|appearance| units::resolve_country_flag(ui, game_dir, &appearance))
    {
        ui.image_overrides.insert("player_flag".into(), flag);
    } else {
        ui.image_overrides.remove("player_flag");
    }
}

#[cfg(test)]
pub(super) fn set_player_flag(ui: &mut Ui, game_dir: &Path, data: &GameData, player: u16) {
    let tag = &data.countries[player as usize].tag;
    if let Some(flag) = units::load_flag(game_dir, tag, data.history[player as usize].ruling_party.as_ref()) {
        ui.image_overrides.insert("player_flag".into(), std::rc::Rc::new(flag));
    }
}

/// Draws a modal settings window with no click targets from the screen below.
pub(super) fn draw_modal_settings(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    settings: &settings_ui::SettingsUi,
    viewport: super::ui_scale::Viewport,
) {
    ui.clear_controls();
    settings.prepare(ui);
    ui.text_overrides.insert("ui_scaling_value".into(), super::ui_scale::scale_label(viewport, settings.ui_scale));
    settings_ui::draw(ui, canvas, windows, settings);
}
