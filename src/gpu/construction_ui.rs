//! The construction panel (`countryconstructionsview.gui`): the queue of
//! factories being built, and the buildings to pick before clicking a state
//! on the map, as in the game.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, Len, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::render::Snapshot;
use std::collections::HashMap;

/// The panel's window name.
pub const PANEL: &str = "countryconstructionsview";

/// Elements for what the engine does not have: trade, the CIC bank,
/// province, state and facility buildings, repairs, scorched earth.
const HIDDEN: &[&str] = &[
    "count_container",
    "speed_container",
    "cic_bank_icon",
    "cic_bank_value",
    "resource_strip_container",
    "temp",
    "possible_state_constructions",
    "possible_province_constructions",
    "possible_facility_constructions",
    "minimize",
    "expand",
    "new_glow",
    "relative_flag",
    "ongoing_contruction_anim",
    "scorched_icon",
    "increase_amount",
    "decrease_amount",
    "queued",
    "overlay",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// The panel's own state: the factory type picked for placing on the map
/// (true: military), and the first queue row shown.
#[derive(Default)]
pub struct ConstructionUi {
    /// The building kind picked for placing on the map.
    pub picking: Option<crate::country_ai::BuildingKind>,
    /// First province of a player-selected railway route.
    pub railway_start: Option<u32>,
    pub scroll: usize,
    pub catalog_open: bool,
    pub catalog_queue: bool,
    pub catalog_page: usize,
    pub catalog_province: Option<u32>,
    /// Revision of the actual last composed panel, never a later guessed queue.
    pub catalog_revision: Option<u64>,
}

fn repair_button(ui: &mut Ui, canvas: &mut Image, rect: Rect, label: &str) {
    let color = if ui.hovered.as_deref() == Some("repair_damaged_button") { [85, 75, 53, 255] } else { [48, 43, 34, 255] };
    let x0 = aoww_types::cast::f32_to_u32(rect.x.max(0.0));
    let y0 = aoww_types::cast::f32_to_u32(rect.y.max(0.0));
    let x1 = aoww_types::cast::f32_to_u32((rect.x + rect.w).min(canvas.width as f32));
    let y1 = aoww_types::cast::f32_to_u32((rect.y + rect.h).min(canvas.height as f32));
    for y in y0..y1 {
        for x in x0..x1 {
            let offset = ((y * canvas.width + x) * 4) as usize;
            if let Some(dst) = canvas.rgba.get_mut(offset..offset + 4) {
                dst.copy_from_slice(&color);
            }
        }
    }
    ui.draw_text(canvas, "hoi_18mbs", label, rect, TextAlign::Centre, false);
    ui.hits.push(Hit { name: "repair_damaged_button".into(), rect });
}

/// Before the panel is drawn: the header numbers, and the list containers
/// made to report their layout.
pub fn set_summary(ui: &mut Ui, snap: &Snapshot, catalog: Option<&crate::query::catalog_construction::Panel>) {
    let used: i64 =
        snap.build_queue.iter().map(|q| q.3).sum::<i64>() + catalog.map_or(0, |p| p.projects.iter().map(|r| r.factories).sum::<i64>());
    ui.text_overrides.insert("available_factories_value".into(), format!("{used}/{}", snap.build_free));
    ui.text_overrides.insert("local_factories_value".into(), snap.build_free.to_string());
    ui.text_overrides.insert("traded_factories_value".into(), "0".into());
    ui.clickable.insert("item_grid".into());
    ui.clickable.insert("shared_item_grid".into());
}

/// The queue and the building buttons (after the panel has been drawn).
pub fn draw(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    snap: &Snapshot,
    state_name: &dyn Fn(u32) -> String,
    state: &ConstructionUi,
    catalog: &crate::query::catalog_construction::Panel,
) {
    let grid = layout_of(ui, "item_grid");
    let shared = layout_of(ui, "shared_item_grid");
    ui.clickable.remove("item_grid");
    ui.clickable.remove("shared_item_grid");

    if state.catalog_open {
        if let Some(at) = grid.or(shared) {
            draw_catalog(ui, canvas, at, state, catalog);
        }
        return;
    }

    // The buildings to pick, one button per kind (the game's own icon
    // frames); the picked one glows. The railway occupies a third row below
    // panel: state buildings first, defensive ones after.
    if let (Some(at), Some(entry)) = (shared, windows.get("start_construction_entry")) {
        for (i, kind) in crate::country_ai::BuildingKind::ALL.into_iter().enumerate() {
            let key = format!("k{i}");
            let mut e = keyed(entry, &key, &[HIDDEN]);
            if let Some(b) = find_mut(&mut e, &format!("start_construction_button_{key}")) {
                b.frame = snap.building_icon_frames.iter().find(|(k, _)| *k == kind).map_or(kind.icon_frame(), |(_, frame)| *frame);
                b.name = format!("build_{i}");
            }
            if state.picking != Some(kind) {
                ui.hidden.insert(format!("start_construction_overlay_{key}"));
            } else {
                ui.hidden.remove(&format!("start_construction_overlay_{key}"));
            }
            let rect = Rect { x: at.x + 46.0 * (i % 4) as f32, y: at.y + 46.0 * (i / 4) as f32, w: 46.0, h: 44.0 };
            ui.draw_element(canvas, &e, rect);
            if ui.hovered.as_deref() == Some(format!("build_{i}").as_str()) {
                super::draw_tooltip(ui, canvas, rect.x, rect.y + rect.h, &ui.loc.text(building_label(kind)));
            }
        }
        let rows = crate::country_ai::BuildingKind::ALL.len().div_ceil(4);
        let (btn_x, btn_y, btn_w) =
            if at.w >= 400.0 { (at.x + 196.0, at.y, at.w - 196.0) } else { (at.x, at.y + rows as f32 * 46.0 + 2.0, 184.0) };
        repair_button(ui, canvas, Rect { x: btn_x, y: btn_y, w: btn_w, h: 36.0 }, &format!("修復受損建築 ({})", snap.build_repairable));
        let label = catalog_text(ui, "Special buildings", "特殊建築");
        super::ui_helpers::button(ui, canvas, "catalog_open", label, Rect { x: btn_x, y: btn_y + 42.0, w: btn_w, h: 34.0 }, true);
    }

    // The queue: state, building, progress and the factories on it today.
    let (Some(at), Some(entry)) = (grid, windows.get("production_building_line_entry")) else { return };
    let card_w = if at.w > 0.0 { at.w } else { 400.0 };
    let bottom = canvas.height as f32 - 20.0;
    for (i, &(s, kind, done, factories, repair, province, target)) in snap.build_queue.iter().enumerate().skip(state.scroll) {
        let y = at.y + 52.0 * (i - state.scroll) as f32;
        if y + 52.0 > bottom {
            break;
        }
        let key = format!("b{i}");
        if repair {
            ui.hidden.remove(&format!("repair_{key}"));
        } else {
            ui.hidden.insert(format!("repair_{key}"));
        }
        let mut e = keyed(entry, &key, &[HIDDEN]);
        if let Some(p) = find_mut(&mut e, &format!("picture_{key}")) {
            p.frame = snap.building_icon_frames.iter().find(|(k, _)| *k == kind).map_or(kind.icon_frame(), |(_, frame)| *frame);
        }
        if let Some(b) = find_mut(&mut e, &format!("progress_{key}")) {
            b.size.0 = Len::Px(60.0 * done.clamp(0.0, 1.0));
        }
        for (child, button) in [("increase_priority", "bup"), ("decrease_priority", "bdown"), ("close_production_line", "bcancel")] {
            if let Some(b) = find_mut(&mut e, &format!("{child}_{key}")) {
                b.name = format!("{button}_{i}");
            }
        }
        let location = if kind == crate::country_ai::BuildingKind::Railway { format!("{province}–{target}") } else { state_name(s) };
        ui.text_overrides.insert(format!("location_{key}"), location);
        ui.text_overrides.insert(format!("factories_{key}"), factories.to_string());
        ui.draw_element(canvas, &e, Rect { x: at.x, y, w: card_w, h: 52.0 });
    }
}

/// What a click in the panel means.
pub enum Action {
    CatalogOpen,
    CatalogQueue,
    CatalogPage(bool),
    CatalogBuild(usize),
    CatalogRepair(usize),
    CatalogInfo(usize),
    CatalogUp(u16),
    CatalogDown(u16),
    CatalogCancel(u16),
    Pick(crate::country_ai::BuildingKind),
    QueueRepairs,
    Up(u16),
    Down(u16),
    Cancel(u16),
}

/// The engine's own name for a building kind, for the picker's tooltip.
pub fn building_label(kind: crate::country_ai::BuildingKind) -> &'static str {
    match kind {
        crate::country_ai::BuildingKind::CivilFactory => "民用工厂",
        crate::country_ai::BuildingKind::MilitaryFactory => "军用工厂",
        crate::country_ai::BuildingKind::Dockyard => "船塢",
        crate::country_ai::BuildingKind::AirBase => "空軍基地",
        crate::country_ai::BuildingKind::Refinery => "合成煉油廠",
        crate::country_ai::BuildingKind::Infrastructure => "基礎設施",
        crate::country_ai::BuildingKind::LandFort => "陸上要塞",
        crate::country_ai::BuildingKind::CoastalFort => "海岸炮台",
        crate::country_ai::BuildingKind::Railway => "鐵路（選擇起點和終點）",
        crate::country_ai::BuildingKind::AntiAir => "州防空",
        crate::country_ai::BuildingKind::Radar => "雷達站",
        crate::country_ai::BuildingKind::LandFacility => "陸軍實驗設施",
        crate::country_ai::BuildingKind::AirFacility => "航空實驗設施",
        crate::country_ai::BuildingKind::NavalFacility => "海軍實驗設施",
        crate::country_ai::BuildingKind::NuclearFacility => "核研究設施",
        crate::country_ai::BuildingKind::NuclearReactor => "核反應堆",
        crate::country_ai::BuildingKind::HeavyWaterReactor => "重水反應堆",
        crate::country_ai::BuildingKind::CommercialReactor => "商用核反應堆",
        crate::country_ai::BuildingKind::NavalBase => "海軍基地",
        crate::country_ai::BuildingKind::SupplyHub => "補給樞紐",
        crate::country_ai::BuildingKind::RocketSite => "火箭發射基地",
        crate::country_ai::BuildingKind::EnergyInfrastructure => "能源基礎設施",
        crate::country_ai::BuildingKind::IndustrialInfrastructure => "工業基礎設施",
    }
}

pub fn click(button: &str) -> Option<Action> {
    match button {
        "catalog_open" => return Some(Action::CatalogOpen),
        "catalog_queue" => return Some(Action::CatalogQueue),
        "catalog_prev" => return Some(Action::CatalogPage(false)),
        "catalog_next" => return Some(Action::CatalogPage(true)),
        _ => {}
    }
    for (prefix, make) in [
        ("catalog_build_", Action::CatalogBuild as fn(usize) -> Action),
        ("catalog_repair_", Action::CatalogRepair),
        ("catalog_info_", Action::CatalogInfo),
    ] {
        if let Some(i) = button.strip_prefix(prefix).and_then(|n| n.parse().ok()) {
            return Some(make(i));
        }
    }
    for (prefix, make) in [
        ("catalog_up_", Action::CatalogUp as fn(u16) -> Action),
        ("catalog_down_", Action::CatalogDown),
        ("catalog_cancel_", Action::CatalogCancel),
    ] {
        if let Some(i) = button.strip_prefix(prefix).and_then(|n| n.parse().ok()) {
            return Some(make(i));
        }
    }
    if button == "repair_damaged_button" {
        return Some(Action::QueueRepairs);
    }
    if let Some(i) = button.strip_prefix("build_").and_then(|n| n.parse::<usize>().ok())
        && let Some(&kind) = crate::country_ai::BuildingKind::ALL.get(i)
    {
        return Some(Action::Pick(kind));
    }
    {}
    let (kind, i) = button.split_once('_')?;
    let i: u16 = i.parse().ok()?;
    Some(match kind {
        "bup" => Action::Up(i),
        "bdown" => Action::Down(i),
        "bcancel" => Action::Cancel(i),
        _ => return None,
    })
}

pub(super) const CATALOG_PAGE_SIZE: usize = 3;
pub(super) fn catalog_text(ui: &Ui, en: &'static str, zh: &'static str) -> &'static str {
    if ui.loc.language.contains("chinese") { zh } else { en }
}
fn catalog_button(ui: &mut Ui, canvas: &mut Image, id: &str, en: &'static str, zh: &'static str, rect: Rect, enabled: bool) {
    let label = catalog_text(ui, en, zh);
    super::ui_helpers::button(ui, canvas, id, label, rect, enabled);
}
pub(super) fn draw_catalog(
    ui: &mut Ui,
    canvas: &mut Image,
    at: Rect,
    state: &ConstructionUi,
    panel: &crate::query::catalog_construction::Panel,
) {
    let x = at.x.min((canvas.width as f32 - 400.0).max(0.0));
    let y = at.y.min((canvas.height as f32 - 382.0).max(80.0));
    let area = Rect { x, y, w: 400.0, h: 362.0 };
    for py in aoww_types::cast::f32_to_u32(area.y.max(0.0))..aoww_types::cast::f32_to_u32((area.y + area.h).min(canvas.height as f32)) {
        for px in aoww_types::cast::f32_to_u32(area.x.max(0.0))..aoww_types::cast::f32_to_u32((area.x + area.w).min(canvas.width as f32)) {
            let i = ((py * canvas.width + px) * 4) as usize;
            if let Some(dst) = canvas.rgba.get_mut(i..i + 4) {
                dst.copy_from_slice(&[35, 38, 37, 255]);
            }
        }
    }
    catalog_button(ui, canvas, "catalog_open", "Standard buildings", "常規建築", Rect { x, y, w: 184.0, h: 32.0 }, true);
    catalog_button(
        ui,
        canvas,
        "catalog_queue",
        if state.catalog_queue { "Building choices" } else { "Special queue" },
        if state.catalog_queue { "建築選項" } else { "特殊工程佇列" },
        Rect { x: x + 190.0, y, w: 200.0, h: 32.0 },
        true,
    );
    let heading = if state.catalog_queue {
        catalog_text(ui, "Paid special-building projects", "已排特殊建築工程").to_owned()
    } else {
        panel.location_error.clone().unwrap_or_else(|| match panel.state_id {
            Some(id) => format!(
                "{} / {} {}",
                ui.loc.resolve(&format!("STATE_{id}")),
                catalog_text(ui, "Province", "省份"),
                panel.province.unwrap_or(0)
            ),
            None => catalog_text(ui, "Click the map to choose a state/province", "點選地圖選擇州／省份").into(),
        })
    };
    ui.draw_text(canvas, "hoi_16mbs", &heading, Rect { x: x + 4.0, y: y + 37.0, w: 386.0, h: 23.0 }, TextAlign::Left, false);
    let total = if state.catalog_queue { panel.projects.len() } else { panel.choices.len() };
    let pages = total.div_ceil(CATALOG_PAGE_SIZE).max(1);
    let page = state.catalog_page.min(pages - 1);
    let start = page * CATALOG_PAGE_SIZE;
    if state.catalog_queue {
        for (n, row) in panel.projects.iter().skip(start).take(CATALOG_PAGE_SIZE).enumerate() {
            let top = y + 66.0 + n as f32 * 84.0;
            let title = format!(
                "{} · {} · {}",
                ui.loc.resolve(&row.id),
                ui.loc.resolve(&format!("STATE_{}", row.state_id)),
                if row.repair { catalog_text(ui, "Repair", "修復") } else { catalog_text(ui, "Build", "建造") }
            );
            ui.draw_text(canvas, "hoi_16mbs", &title, Rect { x: x + 4.0, y: top, w: 384.0, h: 20.0 }, TextAlign::Left, false);
            let details = format!(
                "{}/{} · {} {}",
                row.progress,
                row.cost.map_or_else(|| "?".into(), |v| v.to_string()),
                row.factories,
                catalog_text(ui, "factories", "工廠")
            );
            ui.draw_text(canvas, "hoi_16mbs", &details, Rect { x: x + 4.0, y: top + 21.0, w: 384.0, h: 18.0 }, TextAlign::Left, false);
            for (j, prefix, en, zh, enabled) in [
                (0, "up", "Up", "優先", row.index > 0),
                (1, "down", "Down", "后移", row.index as usize + 1 < total),
                (2, "cancel", "Cancel", "取消", true),
            ] {
                catalog_button(
                    ui,
                    canvas,
                    &format!("catalog_{prefix}_{}", row.index),
                    en,
                    zh,
                    Rect { x: x + 4.0 + j as f32 * 126.0, y: top + 41.0, w: 120.0, h: 30.0 },
                    enabled,
                );
            }
        }
    } else {
        for (i, row) in panel.choices.iter().enumerate().skip(start).take(CATALOG_PAGE_SIZE) {
            let top = y + 66.0 + (i - start) as f32 * 84.0;
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                &ui.loc.resolve(&row.id),
                Rect { x: x + 4.0, y: top, w: 384.0, h: 20.0 },
                TextAlign::Left,
                false,
            );
            let unknown = || "?".to_owned();
            let details = format!(
                "{}/{} · {} {} · {} {}",
                row.levels.map_or_else(unknown, |v| v.to_string()),
                row.limit.map_or_else(unknown, |v| v.to_string()),
                catalog_text(ui, "damage", "損壞"),
                row.damage_milli.map_or_else(unknown, |v| format!("{:.1}", v as f32 / 10.0)),
                catalog_text(ui, "cost", "工費"),
                row.build_cost.map_or_else(unknown, |v| v.to_string())
            );
            ui.draw_text(canvas, "hoi_16mbs", &details, Rect { x: x + 4.0, y: top + 21.0, w: 384.0, h: 18.0 }, TextAlign::Left, false);
            catalog_button(
                ui,
                canvas,
                &format!("catalog_build_{i}"),
                "Build",
                "建造",
                Rect { x: x + 4.0, y: top + 41.0, w: 92.0, h: 30.0 },
                row.build_error.is_none(),
            );
            catalog_button(
                ui,
                canvas,
                &format!("catalog_repair_{i}"),
                "Repair state",
                "修復本州",
                Rect { x: x + 102.0, y: top + 41.0, w: 148.0, h: 30.0 },
                row.repair_error.is_none(),
            );
            catalog_button(
                ui,
                canvas,
                &format!("catalog_info_{i}"),
                "Details",
                "詳情／原因",
                Rect { x: x + 256.0, y: top + 41.0, w: 128.0, h: 30.0 },
                true,
            );
        }
    }
    let bottom = y + 321.0;
    catalog_button(ui, canvas, "catalog_prev", "Previous", "上一頁", Rect { x: x + 4.0, y: bottom, w: 120.0, h: 30.0 }, page > 0);
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        &format!("{}/{}", page + 1, pages),
        Rect { x: x + 128.0, y: bottom + 6.0, w: 130.0, h: 22.0 },
        TextAlign::Centre,
        false,
    );
    catalog_button(ui, canvas, "catalog_next", "Next", "下一頁", Rect { x: x + 264.0, y: bottom, w: 120.0, h: 30.0 }, page + 1 < pages);
}
