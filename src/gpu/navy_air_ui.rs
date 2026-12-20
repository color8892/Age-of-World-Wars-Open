//! The navy and air overviews: `naviesview_window` lists the player's fleets
//! with their ship counts and missions, `air_groups_view` lists the player's
//! air wings grouped into one air group. The rows expose mission orders for
//! the simulation's fleets and wings; individual ships and commanders remain
//! outside this view.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::sim::{AirMission, AirWingType, NavalMission};
use std::collections::HashMap;

/// The two panels' window names.
pub const NAVY_PANEL: &str = "naviesview_window";
pub const AIR_PANEL: &str = "air_groups_view";

/// Non-clickable operation rows; the preview uses the daily simulation's
/// assessment and therefore exposes stale/out-of-range assignments as blocked.
pub fn operation_rows(a: &crate::view::presentation::AirOperationAssessment, loc: &crate::assets::loc::Loc) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    if let Some(blocked) = a.blocked {
        use crate::sim::AirMissionBlock::*;
        let key = match blocked {
            Empty => "ENGINE_AIR_EMPTY",
            Standby => "ENGINE_AIR_STANDBY",
            InvalidMission => "ENGINE_AIR_INVALID_MISSION",
            InvalidBase => "ENGINE_AIR_INVALID_BASE",
            InvalidTarget => "ENGINE_AIR_INVALID_TARGET",
            OutOfRange => "ENGINE_AIR_OUT_OF_RANGE",
            Reserved => "ENGINE_AIR_RESERVED",
            MissingFuelData => "ENGINE_AIR_FUEL_DATA",
            NoFuel => "ENGINE_AIR_NO_FUEL",
            FlightSettled => "ENGINE_AIR_FLIGHT_SETTLED",
            CarrierCombat => "ENGINE_AIR_CARRIER_COMBAT",
        };
        rows.push((String::new(), loc.text(key)));
    }
    rows.extend([
        (String::new(), loc.template("ENGINE_AIR_OPERATIONS", &[("EFF", &a.efficiency.to_string()), ("COUNT", &a.sorties.to_string())])),
        (
            String::new(),
            loc.template(
                "ENGINE_AIR_COVERAGE_WEATHER",
                &[("RANGE", &format!("{:.0}", a.coverage * 100.0)), ("WEATHER", &format!("{:.0}", a.weather * 100.0))],
            ),
        ),
        (
            String::new(),
            loc.template(
                "ENGINE_AIR_DARKNESS",
                &[("NIGHT", &format!("{:.0}", a.night_fraction * 100.0)), ("EFFECT", &format!("{:.0}", a.night_effect * 100.0))],
            ),
        ),
    ]);
    rows
}

/// Frames of `GFX_wing_types_map`, one per simulated wing type.
const WING_FRAMES: &[(AirWingType, u32)] =
    &[(AirWingType::Fighter, 1), (AirWingType::CAS, 2), (AirWingType::StrategicBomber, 3), (AirWingType::Scout, 13)];

/// Elements for what the engine does not have.
const NAVY_HIDDEN: &[&str] = &[
    "btn_close",
    "btn_fleet_color",
    "pride_of_the_fleet_icon",
    "fuel_icon",
    "fuel_efficiency_warning_icon",
    "select_all_btn",
    "air_base_btn",
    "highlight",
    "navy_box",
    "tool_bar_window",
    "automate_home_base_button",
    "btn_advisor_tree",
    "btn_trait_tree",
    "click_to_assign",
    "home_base",
    "home_base_button",
    "home_base_icon",
    "home_base_name",
    "home_base_view",
    "leader_button",
    "leader_desc",
    "leader_enroute",
    "leader_icon",
    "leader_name",
    "leader_stat_attack_icon",
    "leader_stat_attack_text",
    "leader_stat_coordination_icon",
    "leader_stat_coordination_text",
    "leader_stat_defense_icon",
    "leader_stat_defense_text",
    "leader_stat_maneuvering_icon",
    "leader_stat_maneuvering_text",
    "naval_unit_leader_frame",
    "skill_icon",
    "skill_text",
    "traits_grid",
];
const AIR_HIDDEN: &[&str] = &["deselect_btn", "fuel_stocks_icon", "fuel_efficiency_warning_icon", "insigna"];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in NAVY_HIDDEN {
        ui.hidden.insert((*name).into());
    }
    for name in AIR_HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// One fleet: ships by class and its mission.
pub struct FleetRow {
    pub id: u32,
    pub name: String,
    pub mission: String,
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
}

/// One wing: frame of `GFX_wing_types_map` and its plane count.
pub struct WingRow {
    pub id: u32,
    pub frame: u32,
    pub count: u32,
}

/// The player's fleets and air wings.
pub struct NavyAir {
    pub fleets: Vec<FleetRow>,
    /// The air group: every wing the player flies, and its total.
    pub air_group: Option<(String, Vec<WingRow>)>,
}

/// The player's fleets and air wings, from the world.
pub fn build(view: &crate::view::presentation::NavyAirView) -> NavyAir {
    let fleets = view
        .fleets
        .iter()
        .map(|f| FleetRow {
            id: f.id,
            name: f.name.clone().unwrap_or_else(|| format!("艦隊 {}", f.id + 1)),
            mission: match f.mission {
                crate::sim::NavalMission::Hold => "待命".into(),
                crate::sim::NavalMission::Patrol => "巡邏".into(),
                crate::sim::NavalMission::StrikeForce => "打击舰队".into(),
                crate::sim::NavalMission::ConvoyEscort => "護航".into(),
                crate::sim::NavalMission::ConvoyRaiding => "破交".into(),
                crate::sim::NavalMission::NavalInvasionSupport => "支援登陸".into(),
                crate::sim::NavalMission::Training => "訓練".into(),
                crate::sim::NavalMission::MineLaying => "布雷".into(),
                crate::sim::NavalMission::MineSweeping => "掃雷".into(),
            },
            capitals: f.capitals,
            screens: f.screens,
            submarines: f.submarines,
        })
        .collect();
    let wings: Vec<WingRow> = view
        .wings
        .iter()
        .map(|w| WingRow { id: w.id, frame: WING_FRAMES.iter().find(|(t, _)| *t == w.wing_type).map_or(1, |&(_, f)| f), count: w.count })
        .collect();
    let air_group = (!wings.is_empty()).then(|| (format!("空軍（{} 架）", view.planes), wings));
    NavyAir { fleets, air_group }
}

/// The fleets list.
pub fn draw_navy(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, n: &NavyAir) {
    let grid = layout_of(ui, "detailed_fleet_box");
    ui.clickable.remove("detailed_fleet_box");
    let (Some(at), Some(entry)) = (grid, windows.get("fleet_view_header")) else { return };
    for (i, f) in n.fleets.iter().enumerate() {
        let key = format!("f{i}");
        let mut e = keyed(entry, &key, &[NAVY_HIDDEN, AIR_HIDDEN]);
        if let Some(b) = find_mut(&mut e, &format!("fleet_name_{key}")) {
            b.name = format!("fleet_select_{}", f.id);
            ui.clickable.insert(b.name.clone());
            ui.text_overrides.insert(b.name.clone(), f.name.clone());
        }
        if let Some(b) = find_mut(&mut e, &format!("insigna_{key}")) {
            b.name = format!("fleet_select_{}", f.id);
        }
        ui.text_overrides.insert(format!("taskforce_count_{key}"), format!("{} 艘", f.capitals + f.screens + f.submarines));
        ui.text_overrides.insert(
            format!("active_in_regions_{key}"),
            format!("{}：主力 {} · 護衛 {} · 潛艇 {}", f.mission, f.capitals, f.screens, f.submarines),
        );
        let card_w = if at.w > 0.0 { at.w } else { 492.0 };
        ui.draw_element(canvas, &e, Rect { x: at.x, y: at.y + 165.0 * i as f32, w: card_w, h: 166.0 });
    }
    let compact = at.w > 0.0 && at.w <= 460.0;
    let new_button = if compact {
        Rect { x: at.x, y: at.y - 76.0, w: 222.0, h: 30.0 }
    } else {
        Rect { x: at.x + 495.0, y: at.y + 8.0, w: 120.0, h: 30.0 }
    };
    super::ui_helpers::fill_rect(canvas, new_button, [51, 46, 36, 255]);
    ui.draw_text(canvas, "hoi_18mbs", "新建舰队", new_button, TextAlign::Centre, false);
    ui.hits.push(Hit { name: "fleet_new_menu".into(), rect: new_button });
    let yard_button =
        if compact { Rect { x: at.x + 234.0, y: new_button.y, w: 222.0, h: 30.0 } } else { Rect { y: new_button.y + 36.0, ..new_button } };
    super::ui_helpers::fill_rect(canvas, yard_button, [51, 46, 36, 255]);
    ui.draw_text(canvas, "hoi_18mbs", "船塢 / 艦艇", yard_button, TextAlign::Centre, false);
    ui.hits.push(Hit { name: "naval_yard_menu".into(), rect: yard_button });
    let invasion_button = if compact {
        Rect { x: at.x, y: new_button.y + 36.0, w: 222.0, h: 30.0 }
    } else {
        Rect { y: new_button.y + 72.0, w: 140.0, ..new_button }
    };
    let label = ui.loc.text("ENGINE_INV_TITLE");
    super::ui_helpers::fill_rect(canvas, invasion_button, [51, 46, 36, 255]);
    ui.draw_text(canvas, "hoi_18mbs", &label, invasion_button, TextAlign::Centre, false);
    ui.control_states.insert("invasion_open".into(), (invasion_button, true, label));
    ui.hits.push(Hit { name: "invasion_open".into(), rect: invasion_button });
    super::division_designer_ui::button(
        ui,
        canvas,
        "naval_designer_open".into(),
        "ENGINE_NAVAL_OPEN",
        if compact {
            Rect { x: at.x + 234.0, y: new_button.y + 36.0, w: 222.0, h: 30.0 }
        } else {
            Rect { y: new_button.y + 108.0, w: 140.0, ..new_button }
        },
    );
}

/// The air group entry with its wings.
pub fn draw_air(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, n: &NavyAir) {
    let Some(list) = layout_of(ui, "air_group_view_entries") else {
        ui.clickable.remove("air_group_view_entries");
        return;
    };
    ui.clickable.remove("air_group_view_entries");
    let compact = list.w > 0.0 && list.w <= 460.0;
    let launch = if compact {
        Rect { x: list.x, y: list.y + 4.0, w: 180.0, h: 34.0 }
    } else {
        Rect { x: list.x + 590.0, y: list.y + 78.0, w: 155.0, h: 34.0 }
    };
    let label = ui.loc.text("ENGINE_PARA_TITLE");
    ui.draw_surface_sprite(canvas, "GFX_main_lobby_button", 1, launch);
    ui.draw_text(canvas, "hoi_18mbs", &label, launch, TextAlign::Centre, false);
    ui.control_states.insert("paradrop_open".into(), (launch, true, label));
    ui.hits.push(Hit { name: "paradrop_open".into(), rect: launch });
    let (Some(entry), Some(wing)) = (windows.get("air_group_view_entry"), windows.get("wing_entry_compact")) else { return };
    let (name, wings): (&str, &[WingRow]) =
        n.air_group.as_ref().map(|(name, wings)| (name.as_str(), wings.as_slice())).unwrap_or(("空軍（0 架）", &[]));
    // The vanilla window starts under the top bar; the game's code shifts it
    // below, so the list is drawn with the same offset here.
    let y0 = if compact { list.y + 46.0 } else { list.y + 70.0 };
    let cols = if compact { 9 } else { 10 };
    let bg_w = if compact { 456.0 } else { 580.0 };
    let rows = wings.len().div_ceil(cols);
    let bg = Rect { x: list.x, y: y0, w: bg_w, h: 43.0 + rows as f32 * 34.0 };
    super::ui_helpers::fill_rect(canvas, bg, [17, 20, 22, 245]);
    let mut e = keyed(entry, "g0", &[NAVY_HIDDEN, AIR_HIDDEN]);
    if let Some(b) = find_mut(&mut e, "select_btn_g0") {
        b.name = "air_pick_wing".into();
    }
    ui.text_overrides.insert("unit_name_g0".into(), name.to_owned());
    ui.draw_element(canvas, &e, Rect { x: list.x, y: y0, w: bg_w, h: 88.0 });
    for (i, w) in wings.iter().enumerate() {
        let key = format!("w{i}");
        let mut we = keyed(wing, &key, &[NAVY_HIDDEN, AIR_HIDDEN]);
        if let Some(b) = find_mut(&mut we, &format!("wing_button_{key}")) {
            b.frame = w.frame;
            b.name = format!("air_wing_{}", w.id);
        }
        ui.text_overrides.insert(format!("planes_count_{key}"), w.count.to_string());
        ui.draw_element(
            canvas,
            &we,
            Rect { x: list.x + 10.0 + 46.0 * (i % cols) as f32, y: y0 + 40.0 + 34.0 * (i / cols) as f32, w: 46.0, h: 34.0 },
        );
    }
}

pub fn air_mission_name(m: AirMission) -> &'static str {
    match m {
        AirMission::None => "停止任务",
        AirMission::AirSuperiority => "夺取制空权",
        AirMission::CloseAirSupport => "近距空中支援",
        AirMission::StrategicBombing => "战略轰炸",
        AirMission::Interception => "攔截",
        AirMission::LogisticsStrike => "戰略破壞補給",
        AirMission::AirSupply => "空運補給",
        AirMission::PortStrike => "港口打擊",
        AirMission::NavalStrike => "海軍打擊",
        AirMission::Training => "訓練",
        AirMission::Recon => "偵察",
        AirMission::NavalPatrol => "海上巡邏",
        AirMission::NavalKamikaze => "自殺攻擊",
        AirMission::NavalMineLaying => "海上布雷",
        AirMission::NavalMineSweeping => "海上掃雷",
    }
}

pub fn naval_mission_name(m: NavalMission) -> &'static str {
    match m {
        NavalMission::Hold => "待命",
        NavalMission::Patrol => "巡邏",
        NavalMission::StrikeForce => "打击舰队",
        NavalMission::ConvoyEscort => "護航",
        NavalMission::ConvoyRaiding => "破交",
        NavalMission::NavalInvasionSupport => "支援登陸",
        NavalMission::Training => "訓練",
        NavalMission::MineLaying => "布雷",
        NavalMission::MineSweeping => "掃雷",
    }
}

/// Copied public order state; a return destination is not proof of docking.
pub fn fleet_hold_status(hold: Option<&crate::view::presentation::FleetHoldOrders>) -> String {
    match hold {
        Some(order) if order.stay => "原地待命 · 保持實際位置".into(),
        Some(order) if order.blocked => "返最近港待命 · 無可達港口，等待中".into(),
        Some(order) => order.port.map_or_else(|| "返最近港待命 · 目的港未知".into(), |port| format!("返最近港待命 · 目的省份 {port}")),
        None => "待命 · 歷史／內部指令，未記錄返港或原地意圖".into(),
    }
}

#[cfg(test)]
pub fn air_missions(wing_type: AirWingType) -> &'static [(u8, AirMission)] {
    crate::query::presentation::air_missions(wing_type)
}

pub fn naval_missions() -> &'static [(u8, NavalMission)] {
    crate::query::presentation::naval_missions()
}

#[cfg(test)]
#[path = "navy_air_ui_unit_tests.rs"]
mod tests;

/// Native explicit names remain literal; unnamed/old wings keep the established fallback.
pub fn air_wing_title(id: u32, name: Option<&str>, count: u32, batches: &str) -> String {
    let label = name.map(str::to_owned).unwrap_or_else(|| format!("機隊 {}", id + 1));
    format!("{label} · {count}架{batches}")
}

#[cfg(test)]
#[path = "navy_air_ui_named_title_tests.rs"]
mod named_title_tests;
