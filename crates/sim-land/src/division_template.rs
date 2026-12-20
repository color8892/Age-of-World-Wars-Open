use aoww_data::history_oob::OobTemplate;
use aoww_data::units_data::UnitData;
use aoww_logistics::equipment_types::{EquipmentType, TankClass};
use aoww_world::World;
use aoww_world::types::DivisionKind;
use std::collections::HashMap;

pub use aoww_tactics::template_terrain::{LAND_TERRAINS, SpecialTerrain};
pub use aoww_world::state::division_template::{DivProfile, DivisionTemplate, TemplateCombat};
pub use aoww_world::template_combat_with_mods;

/// Green is one step below Trained; subsequent levels each add the define's combat factor.
pub fn experience_multiplier(exp: u16, levels: &[f32; 4], factor: f32) -> f32 {
    let level = aoww_types::cast::to_i32(levels.iter().filter(|&&t| exp as f32 >= t * 10_000.0).count());
    (1.0 + (level - 1) as f32 * factor).max(0.0)
}

pub fn template_combat(
    t: &DivisionTemplate,
    base: &aoww_data::equipment::Stats,
    units: &UnitData,
    equipment: impl Fn(&str) -> aoww_data::equipment::Stats,
) -> Option<TemplateCombat> {
    let empty_mods = HashMap::new();
    template_combat_with_mods(t, base, units, equipment, &empty_mods)
}

pub fn production_shares(full_range: bool, mil: u32) -> Vec<(EquipmentType, u32)> {
    production_shares_for(full_range, mil, [false; 3])
}

pub fn production_shares_for(full_range: bool, mil: u32, short: [bool; 3]) -> Vec<(EquipmentType, u32)> {
    aoww_economy::production::production_shares_for(full_range, mil, short)
}

pub use aoww_world::state::division_template::DEFAULT_TEMPLATES;

pub fn template_from_oob(t: &OobTemplate, id: u32) -> DivisionTemplate {
    let mut d = DivisionTemplate { id, name: t.name.clone(), ..Default::default() };
    let armor: Vec<_> = t
        .battalions
        .iter()
        .filter(|(name, n)| **n > 0 && (TankClass::from_unit(name).is_some() || name.contains("armor") || name.contains("tank")))
        .map(|(name, _)| name.as_str())
        .collect();
    if let [name] = armor.as_slice()
        && let Some(class) = TankClass::from_unit(name)
    {
        d.tank_class = class;
    }
    for (name, &n) in &t.battalions {
        let slot = if TankClass::from_unit(name).is_some() || name.contains("armor") || name.contains("tank") {
            &mut d.tank_battalions
        } else if name.starts_with("motorized") || name.starts_with("mechanized") {
            &mut d.motorized_battalions
        } else if name.starts_with("cavalry") || name.starts_with("camelry") {
            &mut d.cavalry_battalions
        } else if name.contains("artillery") || name.contains("anti_tank") || name.contains("anti_air") {
            &mut d.artillery_battalions
        } else {
            &mut d.infantry_battalions
        };
        *slot = slot.saturating_add(n);
    }
    for name in t.support.keys() {
        if DivisionTemplate::extra_support_names().any(|n| n == name) {
            let _ = d.set_extra_support_named(name, true);
        } else if name.contains("artillery") {
            d.support_artillery = true;
        } else if name.contains("engineer") {
            d.engineer = true;
        } else if name.contains("recon") {
            d.recon = true;
        }
    }
    d.kind = if d.tank_battalions > 0 {
        DivisionKind::Armor
    } else if d.motorized_battalions > d.infantry_battalions {
        DivisionKind::Motorized
    } else if d.cavalry_battalions > d.infantry_battalions {
        DivisionKind::Cavalry
    } else {
        DivisionKind::Infantry
    };
    d.is_army_hq = t.is_army_hq;
    d
}

pub fn template_from_oob_with_units(t: &OobTemplate, id: u32, units: &UnitData) -> DivisionTemplate {
    let mut d = template_from_oob(t, id);
    let has_extra = t.battalions.iter().any(|(name, &n)| {
        n > 0
            && DivisionTemplate::LINE_NAMES
                .get(DivisionTemplate::FIRST_EXTRA_CODE as usize..)
                .is_some_and(|extra| extra.contains(&name.as_str()))
    });
    let placed = t.cells.len() == t.battalions.values().map(|&n| n as usize).sum::<usize>();
    if has_extra && placed && !units.sub_units.is_empty() {
        let cells: Vec<(usize, usize, &str)> = t.cells.iter().map(|(x, y, name)| (*x as usize, *y as usize, name.as_str())).collect();
        let mut draft = d.clone();
        if draft.replace_layout_cells(&cells, units).is_ok() {
            d = draft;
        }
    }
    d
}

pub fn equipment_slot_of(name: &str) -> Option<usize> {
    equipment_slot(name)
}

pub fn equipment_slot(name: &str) -> Option<usize> {
    let kind = match name {
        "infantry_equipment" => EquipmentType::InfantryWeapons,
        "support_equipment" => EquipmentType::SupportEquipment,
        "armored_car_equipment" => EquipmentType::ArmoredCar,
        "armored_support_vehicle" => EquipmentType::ArmoredSupportVehicle,
        "helicopter_equipment" => EquipmentType::Helicopter,
        "land_cruiser_chassis" => EquipmentType::LandCruiser,
        "motorbike_equipment" => EquipmentType::Motorbike,
        "self_propelled_super_heavy_artillery_equipment" => EquipmentType::SelfPropelledSuperHeavyArtillery,
        "super_heavy_artillery_equipment" => EquipmentType::SuperHeavyArtillery,
        "railway_gun_equipment" | "super_heavy_railway_gun_equipment" => EquipmentType::RailwayGun,
        n if n.starts_with("anti_tank") => EquipmentType::AntiTank,
        n if n.starts_with("anti_air") => EquipmentType::AntiAir,
        n if n.starts_with("rocket_artillery") || n.starts_with("motorized_rocket") => EquipmentType::RocketArtillery,
        n if n.starts_with("mechanized") || n.starts_with("amphibious_mechanized") => EquipmentType::Mechanized,
        n if n.starts_with("artillery") => EquipmentType::Artillery,
        n if tank_equipment_archetype(n) => EquipmentType::Tanks,
        n if n.starts_with("motorized") => EquipmentType::Motorized,
        _ => return None,
    };
    kind.kit_slot()
}

pub fn tank_equipment_archetype(name: &str) -> bool {
    ["light_tank", "medium_tank", "heavy_tank", "modern_tank", "super_heavy_tank", "amphibious_tank"].iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "_chassis"
                    | "_equipment"
                    | "_artillery_chassis"
                    | "_artillery_equipment"
                    | "_destroyer_chassis"
                    | "_destroyer_equipment"
                    | "_aa_chassis"
                    | "_aa_equipment"
                    | "_amphibious_chassis"
                    | "_flame_chassis"
            )
        })
    })
}

pub fn country_training_days(w: &World, country: usize, template: &DivisionTemplate) -> u16 {
    let base = template.training_days(&w.st.unit_data);
    let Some(mods) = w.countries.country_mods.get(country) else { return base };
    let special = if template.special_forces_split(&w.st.unit_data).0 > 0 { f64::from(mods.special_forces_training_time) } else { 0.0 };
    let factor = (1.0 + f64::from(mods.training_time_factor) + f64::from(mods.training_time_army_factor) + special).max(0.1);
    aoww_types::cast::f64_to_u16((f64::from(base) * factor).round().clamp(1.0, 1000.0))
}
