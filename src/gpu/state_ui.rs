//! The state view (`countrystateview.gui`): one state's owner, controller,
//! factories, resources, cores, claims and the clicked province. State ownership
//! and capital control stay distinct from each province's current controller.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui, draw_image};
use crate::sim::NONE;
use crate::view::economy_ui::StateDetails;
use crate::view::state_details::StateLiveDetails;
use std::collections::HashMap;
use std::rc::Rc;

/// The panel's window name.
pub const PANEL: &str = "countrystateview";
pub const BUILDING_PAGE_SIZE: usize = 6;

/// Frames of `GFX_buildings_strip` (`icon_frame` in common/buildings).
const CIV_FRAME: u32 = 1;
const MIL_FRAME: u32 = 2;
const DOCK_FRAME: u32 = 3;

/// Original widgets replaced by the live summary, or not yet supported.
const HIDDEN: &[&str] = &[
    "law_and_template_container",
    "claims",
    "state_claims",
    "province_info_window",
    "state_resources",
    "victory_points",
    "victory_points_bg",
    "resistance_container",
    "energy_consumption_bg",
    "energy_icon",
    "energy_text",
    "state_shared_slot_building_entries",
    "damage_bar",
    "building_status_overlay",
    "remove",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// One factory row in the buildings grid.
pub struct Building {
    /// Frame of `GFX_buildings_strip`.
    pub frame: u32,
    pub level: crate::intel_visibility::IntelCount,
}

/// One resource row: frame of `GFX_resources_strip` and the amount.
pub struct Resource {
    pub frame: u32,
    pub amount: i32,
}

pub struct Country {
    pub id: u16,
    pub name: String,
    pub flag: Option<Rc<Image>>,
}

/// Everything shown about one state.
pub struct StateInfo {
    pub live: StateLiveDetails,
    pub name: String,
    pub id: u32,
    pub province: u32,
    pub province_name: Option<String>,
    pub province_count: usize,
    pub terrain: String,
    pub province_vp: i32,
    /// The rightful owner: name and flag.
    pub owner: Option<Country>,
    pub capital_controller: String,
    /// The clicked province's controller, including when it owns the state.
    pub controller: Option<Country>,
    pub controllers: Vec<(u16, String, usize)>,
    pub cores: String,
    pub claims: String,
    pub manpower: Option<i64>,
    /// Victory points of the state's largest city.
    pub victory_points: i32,
    /// Compliance while occupied, in percent.
    pub compliance: Option<u16>,
    pub buildings: Vec<Building>,
    pub resources: Option<Vec<Resource>>,
}

/// The state containing province `p` (the sim's state index).
pub fn build(
    ui: &Ui,
    details: &StateDetails,
    live: &StateLiveDetails,
    country: &mut dyn FnMut(u16) -> Option<Country>,
    state_names: &HashMap<u32, String>,
) -> StateInfo {
    let p = details.province;
    let name =
        state_names.get(&details.id).cloned().unwrap_or_else(|| ui.loc.template("ENGINE_STATE_ID", &[("ID", &details.id.to_string())]));
    let country_name = |c: u16, country: &mut dyn FnMut(u16) -> Option<Country>| {
        country(c).map(|c| c.name).unwrap_or_else(|| ui.loc.text("ENGINE_STATE_NO_CONTROLLER"))
    };
    let owner = country(details.owner);
    let controller = country(details.province_controller);
    let controllers = details.controllers.iter().map(|&(c, n)| (c, country_name(c, country), n)).collect();
    let names = |ids: &[u16], country: &mut dyn FnMut(u16) -> Option<Country>| {
        if ids.is_empty() {
            ui.loc.text("ENGINE_STATE_NONE")
        } else {
            ids.iter().map(|&c| country_name(c, country)).collect::<Vec<_>>().join(" / ")
        }
    };
    let buildings = [CIV_FRAME, MIL_FRAME, DOCK_FRAME]
        .into_iter()
        .zip(details.factories.iter().cloned())
        .map(|(frame, level)| Building { frame, level })
        .collect();
    let resources = details
        .deposits
        .as_ref()
        .map(|rows| rows.iter().map(|&(i, amount)| Resource { frame: aoww_types::cast::to_u32(i) + 1, amount }).collect());
    let city_key = format!("VICTORY_POINTS_{p}");
    let city = ui.loc.resolve(&city_key);
    StateInfo {
        live: live.clone(),
        name,
        id: details.id,
        province: p,
        province_name: (city != city_key).then_some(city),
        province_count: details.province_count,
        terrain: ui.loc.resolve(&details.terrain),
        province_vp: details.province_vp,
        owner,
        capital_controller: country_name(details.capital_controller, country),
        controller,
        controllers,
        cores: names(&details.cores, country),
        claims: names(&details.claims, country),
        manpower: details.manpower,
        victory_points: details.victory_points,
        compliance: details.compliance,
        buildings,
        resources,
    }
}

/// The window's texts, set before it is drawn.
pub fn set_summary(ui: &mut Ui, s: &StateInfo) {
    ui.text_overrides.insert("state_name".into(), s.name.clone());
    ui.text_overrides.insert("owner".into(), s.owner.as_ref().map_or(String::new(), |c| c.name.clone()));
    ui.text_overrides.insert("manpower".into(), s.manpower.map_or_else(|| "???".into(), |n| format!("{}K", n / 1000)));
    ui.text_overrides.insert("victory_points".into(), if s.victory_points > 0 { s.victory_points.to_string() } else { String::new() });
    ui.text_overrides.insert("shared_slot_count".into(), String::new());
    ui.pos_offsets.insert("scorched_earth_state_button".into(), [-360.0, 0.0]);
    let same = s.controller.is_none() || s.owner.as_ref().map(|c| c.id) == s.controller.as_ref().map(|c| c.id);
    for name in ["controller_flag", "controller_flag_border"] {
        if same {
            ui.hidden.insert(name.into());
        } else {
            ui.hidden.remove(name);
        }
    }
}

/// The buildings grid and the controller flag (after the window is drawn).
pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, s: &StateInfo, page: usize) {
    let panel = layout_of(ui, "state_info_window");
    ui.clickable.remove("state_info_window");
    let grid = layout_of(ui, "state_building_entries");
    ui.clickable.remove("state_building_entries");
    if let (Some(at), Some(entry)) = (grid, windows.get("state_building_entry")) {
        for (i, b) in s.buildings.iter().enumerate() {
            let key = format!("b{i}");
            let mut e = keyed(entry, &key, &[HIDDEN]);
            if let Some(pic) = find_mut(&mut e, &format!("building_picture_{key}")) {
                pic.frame = b.frame;
            }
            ui.text_overrides.insert(format!("level_{key}"), b.level.to_string());
            ui.draw_element(canvas, &e, Rect { x: at.x + 60.0 * i as f32, y: at.y, w: 140.0, h: 70.0 });
        }
    }
    if let Some(country) = &s.owner
        && let Some(r) = layout_of(ui, "state_owners")
        && let Some(flag) = &country.flag
    {
        draw_image(canvas, flag, Rect { x: r.x, y: r.y + 3.0, w: 41.0, h: 26.0 });
        country_hit(ui, country.id, Rect { x: r.x, y: r.y + 3.0, w: 41.0, h: 26.0 });
    }
    if let Some(country) = &s.controller
        && let Some(r) = layout_of(ui, "controller_flag")
        && let Some(flag) = &country.flag
    {
        draw_image(canvas, flag, Rect { x: r.x + 2.0, y: r.y + 2.0, w: 41.0, h: 26.0 });
        country_hit(ui, country.id, Rect { x: r.x + 2.0, y: r.y + 2.0, w: 41.0, h: 26.0 });
    }
    let Some(at) = panel else { return };
    let x = at.x + 255.0;
    let width = (canvas.width as f32 - x - 15.0).min(470.0);
    let meta = ui.loc.template("ENGINE_STATE_META", &[("ID", &s.id.to_string()), ("COUNT", &s.province_count.to_string())]);
    ui.draw_text(canvas, "hoi_20b", &meta, Rect { x, y: at.y + 123.0, w: width, h: 24.0 }, TextAlign::Left, false);
    let owner_name = s.owner.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| ui.loc.text("ENGINE_STATE_NO_CONTROLLER"));
    let owner = ui.loc.template("ENGINE_STATE_OWNER", &[("COUNTRY", &owner_name)]);
    country_line(ui, canvas, &owner, s.owner.as_ref().map(|c| c.id), Rect { x, y: at.y + 153.0, w: width, h: 22.0 });
    let capital = ui.loc.template("ENGINE_STATE_CAPITAL_CONTROL", &[("COUNTRY", &s.capital_controller)]);
    line(ui, canvas, &capital, Rect { x, y: at.y + 179.0, w: width, h: 22.0 });
    line(
        ui,
        canvas,
        if s.controllers.len() > 1 { "ENGINE_STATE_SPLIT" } else { "ENGINE_STATE_CONTROL" },
        Rect { x, y: at.y + 207.0, w: width, h: 22.0 },
    );
    for (row, (country, name, count)) in s.controllers.iter().take(2).enumerate() {
        let text = ui.loc.template(
            "ENGINE_STATE_CONTROL_SHARE",
            &[("COUNTRY", name), ("COUNT", &count.to_string()), ("TOTAL", &s.province_count.to_string())],
        );
        country_line(
            ui,
            canvas,
            &text,
            (*country != NONE).then_some(*country),
            Rect { x: x + 12.0, y: at.y + 233.0 + row as f32 * 23.0, w: width - 12.0, h: 22.0 },
        );
    }
    if s.controllers.len() > 2 {
        let provinces: usize = s.controllers.iter().skip(2).map(|c| c.2).sum();
        let extra = ui.loc.template(
            "ENGINE_STATE_OTHER_CONTROL",
            &[("COUNTRIES", &(s.controllers.len() - 2).to_string()), ("COUNT", &provinces.to_string())],
        );
        line(ui, canvas, &extra, Rect { x: x + 12.0, y: at.y + 279.0, w: width - 12.0, h: 22.0 });
    }
    let mut province = ui.loc.template("ENGINE_STATE_PROVINCE", &[("ID", &s.province.to_string())]);
    if let Some(name) = &s.province_name {
        province.push_str(&format!(" · {name}"));
    }
    ui.draw_text(canvas, "hoi_20b", &province, Rect { x, y: at.y + 310.0, w: width, h: 24.0 }, TextAlign::Left, false);
    let controller_name = s.controller.as_ref().map(|c| c.name.clone()).unwrap_or_else(|| ui.loc.text("ENGINE_STATE_NO_CONTROLLER"));
    let controller = ui.loc.template("ENGINE_STATE_PROVINCE_CONTROL", &[("COUNTRY", &controller_name)]);
    country_line(ui, canvas, &controller, s.controller.as_ref().map(|c| c.id), Rect { x, y: at.y + 337.0, w: width, h: 22.0 });
    let terrain = ui.loc.template("ENGINE_STATE_PROVINCE_TERRAIN", &[("TERRAIN", &s.terrain), ("VP", &s.province_vp.to_string())]);
    line(ui, canvas, &terrain, Rect { x, y: at.y + 363.0, w: width, h: 22.0 });
    let cores = ui.loc.template("ENGINE_STATE_CORES", &[("COUNTRIES", &s.cores)]);
    line(ui, canvas, &cores, Rect { x, y: at.y + 392.0, w: width, h: 22.0 });
    let claims = ui.loc.template("ENGINE_STATE_CLAIMS", &[("COUNTRIES", &s.claims)]);
    line(ui, canvas, &claims, Rect { x, y: at.y + 418.0, w: width, h: 22.0 });
    line(
        ui,
        canvas,
        bilingual(ui, "州內工廠依地方情報；國家情報見國家面板", "Local factory intel; national intel in country panel"),
        Rect { x, y: at.y + 455.0, w: width, h: 22.0 },
    );
    if let Some(compliance) = s.compliance {
        let text = ui.loc.template("ENGINE_STATE_COMPLIANCE", &[("VALUE", &compliance.to_string())]);
        line(ui, canvas, &text, Rect { x: at.x + 22.0, y: at.y + 202.0, w: 185.0, h: 22.0 });
    }
    let max_vp = ui.loc.template("ENGINE_STATE_MAX_VP", &[("VALUE", &s.victory_points.to_string())]);
    line(ui, canvas, &max_vp, Rect { x: at.x + 22.0, y: at.y + 368.0, w: 185.0, h: 22.0 });
    line(ui, canvas, "ENGINE_STATE_DEPOSITS", Rect { x: at.x + 22.0, y: at.y + 240.0, w: 185.0, h: 22.0 });
    if let Some(resources) = &s.resources {
        if resources.is_empty() {
            line(ui, canvas, "ENGINE_STATE_NONE", Rect { x: at.x + 22.0, y: at.y + 268.0, w: 185.0, h: 22.0 });
        } else {
            for (i, resource) in resources.iter().enumerate() {
                let rx = at.x + 22.0 + (i % 2) as f32 * 98.0;
                let ry = at.y + 270.0 + (i / 2) as f32 * 30.0;
                ui.draw_sprite(canvas, "GFX_resources_strip", resource.frame, Rect { x: rx, y: ry, w: 30.0, h: 26.0 });
                line(ui, canvas, &resource.amount.to_string(), Rect { x: rx + 32.0, y: ry + 2.0, w: 58.0, h: 22.0 });
            }
        }
    } else {
        line(ui, canvas, "???", Rect { x: at.x + 22.0, y: at.y + 268.0, w: 185.0, h: 22.0 });
    }
    draw_live(ui, canvas, s, at, page);
}

#[cfg(test)]
pub fn repair_action(s: &StateInfo) -> Option<crate::player::Action> {
    (s.live.state_controlled && s.live.repair_error.is_none()).then_some(crate::player::Action::StateRepairs { state: s.live.id })
}

fn bilingual<'a>(ui: &Ui, chinese: &'a str, english: &'a str) -> &'a str {
    if ui.loc.language.contains("chinese") { chinese } else { english }
}

/// `value` in thousandths, shown to one decimal place (half rounds up).
fn level_text(value: u32) -> String {
    tenths_text((u64::from(value) + 50) / 100)
}

/// A count of tenths as `w` or `w.t`; a zero tenth is dropped.
fn tenths_text(tenths: u64) -> String {
    let (whole, tenth) = (tenths / 10, tenths % 10);
    if tenth == 0 { whole.to_string() } else { format!("{whole}.{tenth}") }
}

/// A separate card keeps the original owner/province metadata and all controls
/// reachable in the supported desktop viewport. Six rows per page show every kind.
fn draw_live(ui: &mut Ui, canvas: &mut Image, s: &StateInfo, at: Rect, page: usize) {
    let x = at.x + 755.0;
    let w = (canvas.width as f32 - x - 12.0).min(500.0);
    if w <= 0.0 {
        return;
    }
    let y = at.y + 81.0;
    // Reserve a separate band ABOVE the old weather/building/control coordinates.
    // Ownership is checked again at the presentation boundary; no foreign totals/errors.
    let recruitment = s.live.state_controlled && (s.live.recruitment.is_some() || s.live.recruitment_error.is_some());
    let top = if recruitment { (y - 72.0).max(0.0) } else { y };
    let background = Rect { x, y: top, w, h: 410.0 + y - top };
    super::division_designer_ui::fill(canvas, background, [29, 31, 30, 248]);
    ui.hits.push(Hit { name: "state_details_background".into(), rect: background });
    let x = x + 9.0;
    let w = w - 18.0;
    if recruitment {
        let band = Rect { x, y: top + 4.0, w, h: (y - top - 8.0).max(0.0) };
        if let Some(error) = &s.live.recruitment_error {
            let text = format!("{}: {error}", bilingual(ui, "州徵募資料不可用", "State recruitment unavailable"));
            // Same font wrapping as the rest of the UI, bounded to the band's three lines.
            ui.draw_text_page(canvas, "hoi_16mbs", &text, band, TextAlign::Left, true, 0, 3);
        } else if let Some(report) = &s.live.recruitment {
            for (row, text) in [
                format!("{}: {}", bilingual(ui, "目前徵募權利", "Recruitment entitlement"), recruitment_people(report.target_micro)),
                format!(
                    "{}: {}",
                    bilingual(ui, "已動員（含現役）", "Mobilized (incl. fielded)"),
                    recruitment_people(report.mobilized_micro)
                ),
                format!(
                    "{}: {}",
                    bilingual(ui, "本地非核心修正", "Local non-core modifier"),
                    recruitment_percent(report.local_non_core_millionths)
                ),
            ]
            .into_iter()
            .enumerate()
            {
                ui.draw_text_page(
                    canvas,
                    "hoi_16mbs",
                    &text,
                    Rect { x, y: band.y + row as f32 * 20.0, w, h: 20.0 },
                    TextAlign::Left,
                    false,
                    0,
                    1,
                );
            }
        }
    }
    let weather = s
        .live
        .weather
        .map(|weather| {
            use crate::sim::WeatherCondition::*;
            match weather {
                Clear => bilingual(ui, "晴朗", "Clear"),
                Mud => bilingual(ui, "泥泞", "Mud"),
                DeepSnow => bilingual(ui, "暴雪严寒", "Deep snow"),
                DesertHeat => bilingual(ui, "沙漠酷暑", "Desert heat"),
                MonsoonRain => bilingual(ui, "热带雨季", "Monsoon rain"),
            }
        })
        .unwrap_or("???");
    line(
        ui,
        canvas,
        &format!("{} #{}: {weather}", bilingual(ui, "當前省份天氣", "Current province weather"), s.live.province),
        Rect { x, y, w, h: 22.0 },
    );
    let Some(rows) = &s.live.buildings else {
        line(ui, canvas, bilingual(ui, "建築損傷：情報未知", "Building damage: unknown"), Rect { x, y: y + 30.0, w, h: 22.0 });
        return;
    };
    line(
        ui,
        canvas,
        bilingual(ui, "本國控制範圍內的物理建築", "Physical buildings under our control"),
        Rect { x, y: y + 24.0, w, h: 22.0 },
    );
    line(ui, canvas, bilingual(ui, "運轉 / 損壞 / 修復佇列", "Working / damaged / queued repairs"), Rect { x, y: y + 47.0, w, h: 22.0 });
    let pages = rows.len().div_ceil(BUILDING_PAGE_SIZE).max(1);
    let page = page.min(pages - 1);
    for (i, row) in rows.iter().skip(page * BUILDING_PAGE_SIZE).take(BUILDING_PAGE_SIZE).enumerate() {
        let label = format!(
            "{}  {} / {} / {}",
            ui.loc.resolve(row.kind.vanilla_id()),
            level_text(row.working_thousandths),
            level_text(row.damaged_thousandths),
            row.queued_repairs
        );
        ui.draw_text(canvas, "hoi_16mbs", &label, Rect { x, y: y + 70.0 + i as f32 * 22.0, w, h: 22.0 }, TextAlign::Left, false);
    }
    if rows.is_empty() {
        line(ui, canvas, bilingual(ui, "無建築", "No buildings"), Rect { x, y: y + 70.0, w, h: 22.0 });
    }
    let button = super::division_designer_ui::button;
    if page > 0 {
        button(ui, canvas, "state_buildings_prev".into(), "ENGINE_SAVEDLG_PREV", Rect { x, y: y + 205.0, w: 90.0, h: 24.0 });
    }
    if page + 1 < pages {
        button(ui, canvas, "state_buildings_next".into(), "ENGINE_SAVEDLG_NEXT", Rect { x: x + w - 90.0, y: y + 205.0, w: 90.0, h: 24.0 });
    }
    line(ui, canvas, &format!("{} / {pages}", page + 1), Rect { x: x + 100.0, y: y + 205.0, w: 100.0, h: 24.0 });
    if s.live.repair_error.is_none() {
        let label = bilingual(ui, "修復本州損傷", "Repair this state");
        button(ui, canvas, "state_repair".into(), label, Rect { x, y: y + 234.0, w, h: 28.0 });
    } else {
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &format!("{}: {}", bilingual(ui, "無法新增修復", "No new repairs"), s.live.repair_error.as_deref().unwrap_or("???")),
            Rect { x, y: y + 234.0, w, h: 30.0 },
            TextAlign::Left,
            true,
        );
    }
    if s.live.state_controlled && s.live.occupation.is_none() {
        let half = (w - 6.0) / 2.0;
        button(
            ui,
            canvas,
            "state_convert_to_mil".into(),
            bilingual(ui, "民轉軍 +1", "Civ -> Mil +1"),
            Rect { x, y: y + 268.0, w: half, h: 26.0 },
        );
        button(
            ui,
            canvas,
            "state_convert_to_civ".into(),
            bilingual(ui, "軍轉民 +1", "Mil -> Civ +1"),
            Rect { x: x + half + 6.0, y: y + 268.0, w: half, h: 26.0 },
        );
    }
    if let Some(occupation) = &s.live.occupation {
        line(
            ui,
            canvas,
            &format!(
                "{} {:.1}% / {:.1}%",
                bilingual(ui, "抵抗 / 目標", "Resistance / target"),
                occupation.resistance as f64 / 100.0,
                occupation.resistance_target as f64 / 100.0
            ),
            Rect { x, y: y + 271.0, w, h: 22.0 },
        );
        line(
            ui,
            canvas,
            &format!(
                "{} {:.1}% · {} {:.1}%",
                bilingual(ui, "順從", "Compliance"),
                occupation.compliance as f64 / 100.0,
                bilingual(ui, "駐軍覆蓋", "Garrison coverage"),
                occupation.garrison_coverage as f64 / 10.0
            ),
            Rect { x, y: y + 293.0, w, h: 22.0 },
        );
        let law = format!("{}: {}", bilingual(ui, "佔領法", "Occupation law"), ui.loc.resolve(&occupation.law_key));
        button(ui, canvas, format!("state_occupation_law_{}", occupation.country), &law, Rect { x, y: y + 321.0, w, h: 30.0 });
        let template = format!(
            "{}: {}",
            bilingual(ui, "全國駐軍編制", "Country garrison template"),
            occupation.template_name.as_deref().unwrap_or("???")
        );
        button(ui, canvas, "state_garrison_template".into(), &template, Rect { x, y: y + 357.0, w, h: 30.0 });
    }
}

/// People held in millionths, shown to one decimal place (half rounds up).
fn recruitment_people(micro: u64) -> String {
    tenths_text(aoww_types::cast::to_u64((u128::from(micro) + 50_000) / 100_000))
}
/// Millionths of a whole, shown as a percent to one decimal place (half rounds away from zero).
fn recruitment_percent(millionths: i64) -> String {
    let tenths = (u128::from(millionths.unsigned_abs()) + 500) / 1_000;
    let sign = if millionths < 0 && tenths != 0 { "-" } else { "+" };
    format!("{sign}{}%", tenths_text(aoww_types::cast::to_u64(tenths)))
}

fn line(ui: &mut Ui, canvas: &mut Image, text: &str, rect: Rect) {
    ui.draw_text(canvas, "hoi_18mbs", text, rect, TextAlign::Left, false);
}

fn country_hit(ui: &mut Ui, id: u16, rect: Rect) {
    ui.hits.push(Hit { name: format!("state_country_{id}"), rect });
}

fn country_line(ui: &mut Ui, canvas: &mut Image, text: &str, id: Option<u16>, rect: Rect) {
    if let Some(id) = id {
        let name = format!("state_country_{id}");
        if ui.hovered.as_deref() == Some(&name) {
            super::ui_helpers::fill_rect(canvas, rect, [60, 62, 53, 255]);
        }
        country_hit(ui, id, rect);
    }
    line(ui, canvas, text, rect);
}

pub fn prepare(ui: &mut Ui) {
    ui.clickable.insert("state_info_window".into());
    ui.clickable.insert("state_building_entries".into());
    ui.clickable.insert("controller_flag".into());
    ui.clickable.insert("state_owners".into());
}

#[cfg(test)]
#[path = "state_ui_unit_tests.rs"]
mod tests;
