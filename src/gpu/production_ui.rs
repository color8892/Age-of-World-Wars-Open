//! The production panel (`countryproductionlineview.gui`) filled from the
//! simulation: the summary, one line entry per production line with its
//! factories and output, and the equipment picker for new lines.

use super::ui_helpers::{find_mut, keyed, layout_of};
use crate::assets::gui::{Element, Len, TextAlign};
use crate::assets::image::Image;
use crate::assets::ui::{Hit, Rect, Ui};
use crate::render::Snapshot;
use crate::sim::EquipmentType;
pub use crate::view::economy_ui::Choice;
use crate::view::economy_ui::{ProductionCategory, ProductionPanel};
use std::collections::HashMap;

/// The panel's window name.
pub const PANEL: &str = "countryproductionlineview";

/// Which equipment the picker lists (the panel's three category buttons).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Infantry,
    Armor,
    Air,
}

impl Category {
    pub fn for_equipment(t: EquipmentType) -> Category {
        match ProductionCategory::for_equipment(t) {
            ProductionCategory::Infantry => Self::Infantry,
            ProductionCategory::Armor => Self::Armor,
            ProductionCategory::Air => Self::Air,
        }
    }
    pub fn core(self) -> ProductionCategory {
        match self {
            Self::Infantry => ProductionCategory::Infantry,
            Self::Armor => ProductionCategory::Armor,
            Self::Air => ProductionCategory::Air,
        }
    }
    pub fn from_button(b: &str) -> Option<Category> {
        Some(match b {
            "infantry_button" => Category::Infantry,
            "tank_button" => Category::Armor,
            "aircraft_button" => Category::Air,
            _ => return None,
        })
    }

    /// The line list's category switches: the game's `show_equipment` is the
    /// equipment (infantry) category, `show_armor` and `show_air` the others.
    pub fn from_filter_button(b: &str) -> Option<Category> {
        Some(match b {
            "show_equipment" => Category::Infantry,
            "show_armor" => Category::Armor,
            "show_air" => Category::Air,
            _ => return None,
        })
    }

    /// The game's name for the category, for the notice a filter shows.
    pub fn label(self) -> &'static str {
        match self {
            Category::Infantry => "装备",
            Category::Armor => "装甲",
            Category::Air => "空军",
        }
    }

    fn equipment(self) -> &'static [EquipmentType] {
        self.core().equipment()
    }
}

/// The panel's own state: the open picker, the first line shown, and which
/// categories the line list is limited to (`None`: all of them).
#[derive(Default)]
pub struct ProductionUi {
    pub mio: Option<super::mio_ui::MioUi>,
    /// Shared equipment overview page; the logistics panel keeps its fuel summary visible.
    pub logistics_page: usize,
    pub tank: Option<super::tank_designer_ui::TankUi>,
    pub air: Option<super::air_designer_ui::AirUi>,
    pub naval: Option<super::naval_designer_ui::NavalUi>,
    pub picker: Option<Category>,
    pub scroll: usize,
    pub filter: Option<Category>,
    pub target_line: Option<u32>,
    pub picker_page: usize,
    pub conversion_open: bool,
    pub conversion_page: usize,
    pub conversion_busy: bool,
}

impl ProductionUi {
    pub fn open_picker(&mut self, category: Option<Category>, target_line: Option<u32>) {
        self.picker = category;
        self.target_line = target_line;
        self.picker_page = 0;
    }
    /// Whether the line list shows equipment of type `t`.
    pub fn shows(&self, t: EquipmentType) -> bool {
        self.filter.is_none_or(|c| c.equipment().contains(&t))
    }

    /// A click on a category switch: limit the list to it, or clear the limit
    /// when it is already the one in use.
    pub fn toggle_filter(&mut self, c: Category) {
        self.filter = if self.filter == Some(c) { None } else { Some(c) };
        self.scroll = 0;
    }
}

pub fn model_status(error: &str) -> &'static str {
    if error.contains("technology") {
        "ENGINE_PROD_MODEL_LOCKED"
    } else if error == "design is obsolete" {
        "ENGINE_PROD_MODEL_OBSOLETE"
    } else if error == "design lacks required modules" {
        "ENGINE_PROD_MODEL_INCOMPLETE"
    } else {
        "ENGINE_PROD_MODEL_UNAVAILABLE"
    }
}

/// The game's name (localisation key) and icon for an equipment type.
pub fn equipment_art(t: EquipmentType) -> (&'static str, &'static str) {
    use EquipmentType::*;
    match t {
        InfantryWeapons => ("infantry_equipment", "GFX_archetype_infantry_equipment_medium"),
        SupportEquipment => ("support_equipment", "GFX_archetype_support_equipment_medium"),
        Artillery => ("artillery_equipment", "GFX_archetype_artillery_equipment_medium"),
        Tanks => ("light_tank_equipment", "GFX_archetype_light_tank_equipment_medium"),
        Motorized => ("motorized_equipment", "GFX_archetype_motorized_equipment_medium"),
        Fighter => ("fighter_equipment", "GFX_archetype_fighter_equipment_medium"),
        // The game has no archetype icon for close air support.
        Cas => ("CAS_equipment", "GFX_archetype_fighter_equipment_medium"),
        Train => ("train_equipment", "GFX_archetype_train_medium"),
        Bomber => ("strat_bomber_equipment", "GFX_archetype_strat_bomber_equipment_medium"),
        Transport => ("transport_plane_equipment", "GFX_archetype_strat_bomber_equipment_medium"),
        Scout => ("scout_plane_equipment", "GFX_plane_designer_scout_plane"),
        AntiTank => ("anti_tank_equipment", "GFX_archetype_anti_tank_equipment_medium"),
        AntiAir => ("anti_air_equipment", "GFX_archetype_anti_air_equipment_medium"),
        RocketArtillery => ("rocket_artillery_equipment", "GFX_archetype_rocket_artillery_equipment_medium"),
        Mechanized => ("mechanized_equipment", "GFX_archetype_amphibious_mechanized_medium"),
        ArmoredCar => ("armored_car_equipment", "GFX_archetype_armored_car_equipment_medium"),
        ArmoredSupportVehicle => ("armored_support_vehicle", "GFX_armored_support_vehicle_medium"),
        Helicopter => ("helicopter_equipment", "GFX_archetype_helicopter_equipment_medium"),
        LandCruiser => ("land_cruiser_chassis", "GFX_land_cruiser_chassis_medium"),
        // Technologies.gfx explicitly uses this model sprite: no generic motorbike icon exists.
        Motorbike => ("motorbike_equipment", "GFX_motorbike_equipment_1_medium"),
        SelfPropelledSuperHeavyArtillery => {
            ("self_propelled_super_heavy_artillery_equipment", "GFX_self_propelled_super_heavy_artillery_equipment_medium")
        }
        SuperHeavyArtillery => ("super_heavy_artillery_equipment", "GFX_super_heavy_artillery_equipment_medium"),
        RailwayGun => ("railway_gun_equipment", "GFX_railway_gun_medium"),
        GuidedMissile => ("guided_missile_equipment", "GFX_guided_missile_equipment_1_medium"),
        BallisticMissile => ("ballistic_missile_equipment", "GFX_ballistic_missile_equipment_1_medium"),
        NuclearMissile => ("nuclear_missile_equipment", "GFX_nuclear_missile_equipment_1_medium"),
        SamMissile => ("sam_missile_equipment", "GFX_sam_missile_equipment_medium"),
    }
}

/// Panel elements for systems the engine does not have (resources,
/// industrial organisations, naval repair, designers, filters).
const HIDDEN: &[&str] = &[
    "resource_strip_container",
    "naval_repair_button",
    "naval_button",
    "naval_factory_icon",
    "operational_naval_factories",
    "operational_naval_factories_value",
    "naval_factory_repair_icon",
    "operational_naval_factories_repair_value",
    "docyards_output_icon",
    "docyards_output_value",
    "factory_bombing_defence_icon",
    "factory_bombing_defence_value",
    "tutorial_glow",
    "tutorial_glow_2",
    "infantry_button_glow",
    "tank_button_glow",
    "aircraft_button_glow",
    "naval_button_glow",
    "show_capital_ships",
    "factories_used_capital_ships",
    "show_screen_ships",
    "factories_used_screen_ships",
    "show_other_ships",
    "factories_used_other_ships",
    "show_resources",
    "factories_used_resources",
    "show_outdated",
    "factories_used_outdated",
    "show_stockpiling",
    "factories_used_stockpiling",
    "show_reinforcing",
    "factories_used_reinforcing",
    "show_upgrading",
    "factories_used_upgrading",
    "show_refitting",
    "factories_used_refitting",
    // Line entries and the picker.
    "has_mio_background",
    "production_line_selected",
    "attach_manufacturer",
    "change_manufacturer",
    "outdated_equipment_overlay",
    "sub_tech",
    "carrier_fighter_icon",
    "resources_grid",
    "creator_flag",
    "equipment_designer",
    "equipment_designer_can_upgrade",
    "prod_line_glow",
    "btn_x10",
    "btn_x5",
    "general_name",
    "icon_overlay",
    "role_icon",
    "missions",
    "production_MIOs",
    "resources",
    "checkbox",
    "generic_text_bg_203",
    "outdated_units",
    "convert",
    "expand",
    "need_state_icon",
    "increase_priority",
    "decrease_priority",
];

pub fn hide_unsupported(ui: &mut Ui) {
    for name in HIDDEN {
        ui.hidden.insert((*name).into());
    }
}

/// Text in the summary before the panel is drawn.
pub fn set_summary(ui: &mut Ui, snap: &Snapshot, player: u16) {
    let summary = crate::query::economy_ui::production_summary(snap, player);
    let (used, mil, ic, cap) = (summary.used, summary.military, summary.output_ic, summary.efficiency_cap);
    let t = &mut ui.text_overrides;
    t.insert("operational_factories_value".into(), format!("{used}/{mil}"));
    t.insert("factories_used_equipment".into(), summary.category_factories[0].to_string());
    t.insert("factories_used_armor".into(), summary.category_factories[1].to_string());
    t.insert("factories_used_air".into(), summary.category_factories[2].to_string());
    t.insert("production_output_value".into(), format!("{ic:.1}"));
    t.insert("efficiency_cap_value".into(), format!("{}%", cap / 10));
    t.insert("efficiency_growth_value".into(), "1%".into());
    t.insert("production_efficiency_loss_value".into(), "0%".into());
    // Containers laid out for the lines and the picker (see `layout_of`).
    ui.clickable.insert("item_grid".into());
    ui.clickable.insert("equipments".into());
}

/// The production lines and, if open, the equipment picker (after the panel
/// has been drawn).
pub struct ProductionData<'a> {
    pub state: &'a ProductionUi,
    pub panel: &'a ProductionPanel,
}

pub fn draw(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, data: ProductionData<'_>) {
    let ProductionData { state, panel } = data;
    let grid = layout_of(ui, "item_grid");
    if let Some(grid) = grid {
        let status = match &panel.energy_policy {
            Ok(value) => format!(
                "Energy: {} | coverage {}",
                value.get("mode").and_then(|v| v.as_str()).unwrap_or("unresolved"),
                value.get("class_coverage").unwrap_or(&serde_json::Value::Null)
            ),
            Err(error) => format!("Energy unresolved: {error}"),
        };
        // The strip above the line list, top to bottom: designers, manufacturers, then the energy
        // priority (a status line and its seven choices, three a row). Columns are a third of the grid.
        let col = (grid.w - 16.0) / 3.0;
        let at = |i: usize, y: f32, h: f32| Rect { x: grid.x + (i % 3) as f32 * (col + 8.0), y: grid.y - y, w: col, h };
        button(ui, canvas, "tank_designer_open", "ENGINE_TANK_OPEN", at(0, 150.0, 28.0));
        if panel.air_designer_available {
            button(ui, canvas, "air_designer_open", "ENGINE_AIR_OPEN", at(1, 150.0, 28.0));
        }
        button(ui, canvas, "naval_designer_open", "ENGINE_NAVAL_OPEN", at(2, 150.0, 28.0));
        button(ui, canvas, "mio_open", "ENGINE_MIO_TITLE", at(0, 116.0, 24.0));
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &status,
            Rect { x: grid.x + col + 8.0, y: grid.y - 115.0, w: grid.w - col - 8.0, h: 22.0 },
            TextAlign::Left,
            false,
        );
        button(ui, canvas, "energy_common", "Common coverage", at(0, 86.0, 22.0));
        for (i, (key, label)) in [
            ("012", "Civ / Mil / Dock"),
            ("021", "Civ / Dock / Mil"),
            ("102", "Mil / Civ / Dock"),
            ("201", "Mil / Dock / Civ"),
            ("120", "Dock / Civ / Mil"),
            ("210", "Dock / Mil / Civ"),
        ]
        .iter()
        .enumerate()
        {
            let slot = i + 1;
            button(ui, canvas, &format!("energy_project_{key}"), label, at(slot, 86.0 - (slot / 3) as f32 * 26.0, 22.0));
        }
    }
    let picker_at = layout_of(ui, "equipments");
    ui.clickable.remove("item_grid");
    ui.clickable.remove("equipments");
    if let (Some(grid), Some(entry), Some(factory)) =
        (grid, windows.get("production_military_line_entry"), windows.get("production_military_factory_item"))
    {
        let lines = &panel.lines;
        // The category switches limit which lines are listed; the line's own
        // index still shows as its priority.
        let shown: Vec<_> = lines.iter().filter(|l| state.shows(l.equipment_type)).collect();
        for (n, &line) in shown.iter().enumerate().skip(state.scroll) {
            let y = grid.y + 111.0 * (n - state.scroll) as f32;
            if y + 111.0 > grid.y + grid.h {
                break;
            }
            let key = line.id.to_string();
            let mut e = keyed(entry, &key, &[HIDDEN]);
            let (name, icon) = equipment_art(line.equipment_type);
            if let Some(ic) = find_mut(&mut e, &format!("equipment_icon_{key}")) {
                ic.sprite = Some(icon.into());
            }
            // Efficiency: the bar's width shows the line's efficiency.
            if let Some(bar) = find_mut(&mut e, &format!("efficiency_progressbar_{key}")) {
                bar.size.0 = Len::Px(130.0 * line.efficiency as f32 / 1000.0);
            }
            ui.text_overrides
                .insert(format!("name_{key}"), line.model_name.as_ref().map_or_else(|| ui.loc.resolve(name), |n| ui.loc.resolve(n)));
            ui.text_overrides.insert(format!("priority_{key}"), line.priority.to_string());
            ui.text_overrides
                .insert(format!("speed_{key}"), ui.loc.template("ENGINE_PROD_DAILY", &[("COUNT", &format!("{:.1}", line.daily_output))]));
            let inventory = line.train_need.map_or_else(|| line.stock.to_string(), |need| format!("{} / {:.0}", line.stock, need));
            ui.text_overrides.insert(format!("total_need_{key}"), inventory);
            ui.clickable.insert(format!("factories_grid_{key}"));
            let r = Rect { x: grid.x, y, w: grid.w, h: 111.0 };
            ui.draw_element(canvas, &e, r);
            button(
                ui,
                canvas,
                &format!("prod_mio_line_{}", line.id),
                if ui.loc.language.contains("english") { "Manufacturer" } else { "製造商" },
                Rect { x: r.x + 236.0, y: y + 82.0, w: 212.0, h: 24.0 },
            );
            if line.convertible {
                let label = line.conversion_source.as_ref().map_or_else(
                    || ui.loc.text("ENGINE_CONVERSION_OPEN"),
                    |name| format!("{}: {}", ui.loc.text("ENGINE_CONVERSION_OPEN"), ui.loc.resolve(name)),
                );
                button(
                    ui,
                    canvas,
                    &format!("prod_conversion_open_{}", line.id),
                    &label,
                    Rect { x: r.x + 8.0, y: y + 82.0, w: 220.0, h: 24.0 },
                );
            }
            ui.draw_text(
                canvas,
                "hoi_16mbs",
                "ENGINE_PROD_CHANGE_MODEL",
                Rect { x: r.x + 8.0, y: y + 30.0, w: 190.0, h: 20.0 },
                TextAlign::Left,
                false,
            );
            // Factory icons in the line's factory area, five a row, three rows.
            if let Some(area) = ui.hits.iter().find(|h| h.name == format!("factories_grid_{key}")).map(|h| h.rect) {
                for f in 0..line.factories.min(15) {
                    let (fx, fy) = ((f % 5) as f32 * 29.0, (f / 5) as f32 * 23.0);
                    ui.draw_element(canvas, factory, Rect { x: area.x + fx, y: area.y + fy, w: 29.0, h: 23.0 });
                }
                if line.factories > 15 {
                    ui.draw_text(
                        canvas,
                        "hoi_16mbs",
                        &format!("{}", line.factories),
                        Rect { x: area.x + 120.0, y: area.y + 70.0, w: 40.0, h: 18.0 },
                        crate::assets::gui::TextAlign::Left,
                        false,
                    );
                }
            }
        }
    }
    if state.conversion_open {
        draw_conversion(ui, canvas, panel, state);
        return;
    }
    let (Some(_), Some(window)) = (state.picker, windows.get("production_equipment_window_military")) else { return };
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    ui.clickable.insert("equipments".into());
    let mut window = window.clone();
    window.children.retain(|c| matches!(c.name.as_str(), "Background" | "equipments"));
    ui.draw_element(canvas, &window, full);
    ui.clickable.remove("equipments");
    let Some(at) = layout_of(ui, "equipments").or(picker_at) else { return };
    draw_picker(ui, canvas, at, panel, state);
}

fn fill(canvas: &mut Image, rect: Rect, color: [u8; 4]) {
    for y in
        aoww_types::cast::f32_to_u32(rect.y.max(0.0))..aoww_types::cast::f32_to_u32((rect.y + rect.h).max(0.0).min(canvas.height as f32))
    {
        for x in
            aoww_types::cast::f32_to_u32(rect.x.max(0.0))..aoww_types::cast::f32_to_u32((rect.x + rect.w).max(0.0).min(canvas.width as f32))
        {
            let i = ((y * canvas.width + x) * 4) as usize;
            if let Some(dst) = canvas.rgba.get_mut(i..i + 4) {
                dst.copy_from_slice(&color);
            }
        }
    }
}

fn button(ui: &mut Ui, canvas: &mut Image, name: &str, text: &str, rect: Rect) {
    fill(canvas, rect, if ui.hovered.as_deref() == Some(name) { [83, 73, 52, 255] } else { [48, 43, 34, 255] });
    ui.draw_text(canvas, "hoi_18mbs", text, rect, TextAlign::Centre, false);
    ui.hits.push(Hit { name: name.into(), rect });
}

fn draw_conversion(ui: &mut Ui, canvas: &mut Image, panel: &ProductionPanel, state: &ProductionUi) {
    let area = Rect { x: 40.0, y: 100.0, w: (canvas.width as f32 - 80.0).min(650.0), h: (canvas.height as f32 - 120.0).max(180.0) };
    ui.hits.clear();
    ui.hits.push(Hit { name: "prod_conversion_area".into(), rect: area });
    fill(canvas, area, [27, 29, 28, 255]);
    ui.draw_text(canvas, "hoi_18mbs", "ENGINE_CONVERSION_TITLE", Rect { h: 26.0, ..area }, TextAlign::Centre, false);
    let hint = ui.loc.text("ENGINE_CONVERSION_HINT");
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        &hint,
        Rect { x: area.x + 12.0, y: area.y + 30.0, w: area.w - 24.0, h: 45.0 },
        TextAlign::Left,
        false,
    );
    let size = aoww_types::cast::f32_to_usize(((area.h - 160.0) / 70.0).floor().max(1.0));
    let pages = panel.conversion_options.len().div_ceil(size).max(1);
    let page = state.conversion_page.min(pages - 1);
    for (i, row) in panel.conversion_options.iter().skip(page * size).take(size).enumerate() {
        let y = area.y + 78.0 + i as f32 * 70.0;
        let label = format!(
            "{}{} · {}: {} + {} · IC {:.1}",
            if row.selected { "✓ " } else { "" },
            ui.loc.resolve(&row.name),
            ui.loc.text("ENGINE_CONVERSION_STOCK"),
            row.stock,
            row.captured,
            row.ic_cost as f64 / 100.0
        );
        let id = format!("prod_conversion_select_{}", row.source);
        let r = Rect { x: area.x + 12.0, y, w: area.w - 24.0, h: 30.0 };
        let enabled = !state.conversion_busy;
        button(ui, canvas, &id, &label, r);
        ui.control_states.insert(id.clone(), (r, enabled, label));
        if !enabled {
            ui.hits.retain(|h| h.name != id);
        }
        let resources = row
            .resources
            .iter()
            .enumerate()
            .filter(|(_, value)| **value > 0.0)
            .map(|(resource, value)| {
                format!("{} {value:.1}", ui.loc.resolve(crate::sim::res::NAMES.get(resource).copied().unwrap_or_default()))
            })
            .collect::<Vec<_>>()
            .join(" · ");
        ui.draw_text(canvas, "hoi_16mbs", &resources, Rect { x: r.x, y: y + 34.0, h: 25.0, ..r }, TextAlign::Left, false);
    }
    if panel.conversion_options.is_empty() {
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            "ENGINE_CONVERSION_EMPTY",
            Rect { x: area.x + 12.0, y: area.y + 80.0, w: area.w - 24.0, h: 35.0 },
            TextAlign::Left,
            false,
        );
    }
    let y = area.y + area.h - 63.0;
    if !state.conversion_busy {
        button(ui, canvas, "prod_conversion_none", "ENGINE_CONVERSION_NONE", Rect { x: area.x + 12.0, y, w: area.w - 24.0, h: 27.0 });
    }
    if page > 0 {
        button(ui, canvas, "prod_conversion_prev", "ENGINE_SAVEDLG_PREV", Rect { x: area.x + 12.0, y: y + 31.0, w: 90.0, h: 26.0 });
    }
    if page + 1 < pages {
        button(ui, canvas, "prod_conversion_next", "ENGINE_SAVEDLG_NEXT", Rect { x: area.x + 112.0, y: y + 31.0, w: 90.0, h: 26.0 });
    }
    button(ui, canvas, "prod_conversion_close", "ENGINE_CLOSE", Rect { x: area.x + area.w - 112.0, y: y + 31.0, w: 100.0, h: 26.0 });
}

pub fn picker_page_size(height: u32, top: f32) -> usize {
    aoww_types::cast::f32_to_usize(((height as f32 - top - 56.0) / 78.0).floor().max(1.0))
}

fn draw_picker(ui: &mut Ui, canvas: &mut Image, at: Rect, panel: &ProductionPanel, state: &ProductionUi) {
    if state.picker.is_none() {
        return;
    }
    let area = Rect { x: at.x, y: at.y - 85.0, w: at.w.min(495.0), h: canvas.height as f32 - at.y + 85.0 };
    ui.hits.retain(|hit| !area.contains(hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0));
    ui.hits.push(Hit { name: "prod_picker_area".into(), rect: area });
    fill(canvas, area, [27, 29, 28, 247]);
    let left = at.x + 12.0;
    let width = (area.w - 35.0).max(300.0);
    let title = state.target_line.map_or_else(
        || ui.loc.text("ENGINE_PROD_ADD_MODEL").to_owned(),
        |id| ui.loc.template("ENGINE_PROD_RETOOL_TITLE", &[("ID", &id.to_string())]),
    );
    ui.draw_text(canvas, "hoi_20b", &title, Rect { x: left, y: at.y - 72.0, w: width, h: 25.0 }, TextAlign::Left, false);
    ui.draw_text(
        canvas,
        "hoi_16mbs",
        if state.target_line.is_some() { "ENGINE_PROD_RETOOL_HELP" } else { "ENGINE_PROD_ADD_HELP" },
        Rect { x: left, y: at.y - 40.0, w: width, h: 36.0 },
        TextAlign::Left,
        true,
    );
    let options = &panel.picker;
    let capacity = picker_page_size(canvas.height, at.y);
    let pages = options.len().div_ceil(capacity).max(1);
    let page = state.picker_page.min(pages - 1);
    for (row, option) in options.iter().skip(page * capacity).take(capacity).enumerate() {
        let rect = Rect { x: left, y: at.y + row as f32 * 78.0, w: width, h: 72.0 };
        let (name, description, hit) = match option.choice {
            Choice::Default(kind) => (
                ui.loc.resolve(equipment_art(kind).0),
                ui.loc.text("ENGINE_PROD_DEFAULT_MODEL").to_owned(),
                format!("choose_eq{}", kind as u8),
            ),
            Choice::Model(id) => {
                let Some(d) = option.model.as_ref() else { continue };
                (
                    ui.loc.resolve(&d.name),
                    format!("#{} · v{} · {}", d.id, d.version, ui.loc.resolve(&d.equipment)),
                    format!("choose_model_{id}"),
                )
            }
        };
        let status = ui.loc.text(option.error.as_ref().map_or("ENGINE_PROD_MODEL_READY", |e| model_status(e))).to_owned();
        let (cost, selected, enabled) = (option.cost, option.selected, option.error.is_none());
        fill(
            canvas,
            rect,
            if !enabled {
                [34, 35, 34, 255]
            } else if selected {
                [69, 63, 43, 255]
            } else if ui.hovered.as_deref() == Some(&hit) {
                [76, 69, 52, 255]
            } else {
                [48, 43, 34, 255]
            },
        );
        ui.draw_text(
            canvas,
            "hoi_18mbs",
            &name,
            Rect { x: left + 10.0, y: rect.y + 5.0, w: width - 20.0, h: 23.0 },
            TextAlign::Left,
            false,
        );
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &description,
            Rect { x: left + 10.0, y: rect.y + 29.0, w: width - 20.0, h: 18.0 },
            TextAlign::Left,
            false,
        );
        let status = if selected { ui.loc.template("ENGINE_PROD_CURRENT_STATUS", &[("STATUS", &status)]) } else { status };
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &status,
            Rect { x: left + 10.0, y: rect.y + 51.0, w: width - 145.0, h: 18.0 },
            TextAlign::Left,
            false,
        );
        ui.draw_text(
            canvas,
            "hoi_16mbs",
            &format!("IC {:.1}", cost as f32 / 100.0),
            Rect { x: left + width - 140.0, y: rect.y + 51.0, w: 130.0, h: 18.0 },
            TextAlign::Right,
            false,
        );
        if enabled {
            ui.hits.push(Hit { name: hit, rect });
        }
    }
    let y = canvas.height as f32 - 38.0;
    if page > 0 {
        button(ui, canvas, "prod_picker_prev", "ENGINE_SAVEDLG_PREV", Rect { x: left, y, w: 105.0, h: 28.0 });
    }
    if page + 1 < pages {
        button(ui, canvas, "prod_picker_next", "ENGINE_SAVEDLG_NEXT", Rect { x: left + width - 105.0, y, w: 105.0, h: 28.0 });
    }
    button(
        ui,
        canvas,
        "prod_picker_cancel",
        &ui.loc.template("ENGINE_PROD_CANCEL_PAGE", &[("PAGE", &(page + 1).to_string()), ("PAGES", &pages.to_string())]),
        Rect { x: left + 112.0, y, w: width - 224.0, h: 28.0 },
    );
}

/// What a click in the panel means for the simulation, if anything.
pub enum Action {
    MioAssignOpen(u32),
    ConversionOpen(u32),
    ConversionClose,
    ConversionPage(i32),
    ConversionSource(Option<u32>),
    EnergyPriorities(Option<[u8; 3]>),
    Ignore,
    Picker(Option<Category>),
    Add(EquipmentType),
    Model(u32),
    Retool(u32),
    Page(i32),
    Remove(u32),
    /// Change a line's factories by this much.
    Factories(u32, i32),
    /// Limit the line list to this category, or clear the limit.
    Filter(Category),
}

/// A click on `button`; `right` for the right mouse button, `shift` held.
pub fn click(button: &str, right: bool, shift: bool, state: &ProductionUi) -> Option<Action> {
    if let Some(id) = button.strip_prefix("prod_mio_line_").and_then(|id| id.parse().ok()) {
        return Some(Action::MioAssignOpen(id));
    }
    if state.conversion_open {
        return match button {
            "prod_conversion_close" => Some(Action::ConversionClose),
            "prod_conversion_prev" => Some(Action::ConversionPage(-1)),
            "prod_conversion_next" => Some(Action::ConversionPage(1)),
            "prod_conversion_none" => Some(Action::ConversionSource(None)),
            _ => button
                .strip_prefix("prod_conversion_select_")
                .and_then(|id| id.parse().ok())
                .map(|id| Action::ConversionSource(Some(id)))
                .or(Some(Action::Ignore)),
        };
    }
    if let Some(id) = button.strip_prefix("prod_conversion_open_").and_then(|id| id.parse().ok()) {
        return Some(Action::ConversionOpen(id));
    }
    if button == "energy_common" {
        return Some(Action::EnergyPriorities(None));
    }
    if let Some(key) = button.strip_prefix("energy_project_") {
        let ranks = match key {
            "012" => [0, 1, 2],
            "021" => [0, 2, 1],
            "102" => [1, 0, 2],
            "201" => [2, 0, 1],
            "120" => [1, 2, 0],
            "210" => [2, 1, 0],
            _ => return None,
        };
        return Some(Action::EnergyPriorities(Some(ranks)));
    }
    if let Some(c) = Category::from_button(button) {
        return Some(Action::Picker(if state.picker == Some(c) { None } else { Some(c) }));
    }
    if let Some(c) = Category::from_filter_button(button) {
        return Some(Action::Filter(c));
    }
    if button == "close" && state.picker.is_some() {
        return Some(Action::Picker(None));
    }
    match button {
        "prod_picker_area" => return Some(Action::Ignore),
        "prod_picker_cancel" => return Some(Action::Picker(None)),
        "prod_picker_prev" => return Some(Action::Page(-1)),
        "prod_picker_next" => return Some(Action::Page(1)),
        _ => {}
    }
    if let Some(k) = button.strip_prefix("choose_model_") {
        return k.parse().ok().map(Action::Model);
    }
    if let Some(k) = button.strip_prefix("equipment_button_") {
        return k.parse().ok().map(Action::Retool);
    }
    if let Some(k) = button.strip_prefix("choose_eq") {
        let t = k.parse::<u8>().ok().and_then(EquipmentType::from_u8)?;
        return Some(Action::Add(t));
    }
    if let Some(k) = button.strip_prefix("close_production_line_") {
        return k.parse().ok().map(Action::Remove);
    }
    for (prefix, delta) in [
        ("factories_add_1x_", 1i32),
        ("factories_add_5x_", 5),
        ("factories_add_10x_", 10),
        ("factories_sub_1x_", -1),
        ("factories_sub_5x_", -5),
        ("factories_sub_10x_", -10),
    ] {
        if let Some(k) = button.strip_prefix(prefix) {
            let delta = if right { -delta.abs() } else { delta };
            return k.parse().ok().map(|id| Action::Factories(id, delta));
        }
    }
    if let Some(k) = button.strip_prefix("factories_grid_") {
        let step = if shift { 10 } else { 1 };
        return k.parse().ok().map(|id| Action::Factories(id, if right { -step } else { step }));
    }
    None
}

#[cfg(test)]
#[path = "production_ui_unit_tests.rs"]
mod tests;
