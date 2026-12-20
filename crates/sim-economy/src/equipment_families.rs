//! Independent land equipment families, stockpile slots and production allocation.
#[cfg(any(test, feature = "test-support"))]
use super::equipment_slot;
use super::{BASIC_KINDS, DivisionTemplate, EquipmentType, KINDS, World, template_of};

/// A family with its own stockpile slot and equipment archetypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EquipmentFamily {
    AntiTank,
    AntiAir,
    RocketArtillery,
    Mechanized,
    ArmoredCar,
    ArmoredSupportVehicle,
    Helicopter,
    LandCruiser,
    Motorbike,
    SelfPropelledSuperHeavyArtillery,
    SuperHeavyArtillery,
    RailwayGun,
}

impl EquipmentFamily {
    pub const ALL: [EquipmentFamily; 12] = [
        Self::AntiTank,
        Self::AntiAir,
        Self::RocketArtillery,
        Self::Mechanized,
        Self::ArmoredCar,
        Self::ArmoredSupportVehicle,
        Self::Helicopter,
        Self::LandCruiser,
        Self::Motorbike,
        Self::SelfPropelledSuperHeavyArtillery,
        Self::SuperHeavyArtillery,
        Self::RailwayGun,
    ];

    /// The archetype names (`common/units/equipment`) the family consists of.
    pub fn archetypes(self) -> &'static [&'static str] {
        match self {
            EquipmentFamily::AntiTank => &["anti_tank_equipment"],
            EquipmentFamily::AntiAir => &["anti_air_equipment"],
            EquipmentFamily::RocketArtillery => &["rocket_artillery_equipment", "motorized_rocket_equipment"],
            EquipmentFamily::Mechanized => &["mechanized_equipment", "amphibious_mechanized_equipment"],
            EquipmentFamily::ArmoredCar => &["armored_car_equipment"],
            EquipmentFamily::ArmoredSupportVehicle => &["armored_support_vehicle"],
            EquipmentFamily::Helicopter => &["helicopter_equipment"],
            EquipmentFamily::LandCruiser => &["land_cruiser_chassis"],
            EquipmentFamily::Motorbike => &["motorbike_equipment"],
            EquipmentFamily::SelfPropelledSuperHeavyArtillery => &["self_propelled_super_heavy_artillery_equipment"],
            EquipmentFamily::SuperHeavyArtillery => &["super_heavy_artillery_equipment"],
            EquipmentFamily::RailwayGun => &["railway_gun_equipment", "super_heavy_railway_gun_equipment"],
        }
    }

    /// The independent stockpile slot for an archetype.
    #[cfg(any(test, feature = "test-support"))]
    pub fn slot_today(archetype: &str) -> Option<usize> {
        equipment_slot(archetype)
    }

    pub fn of(archetype: &str) -> Option<EquipmentFamily> {
        EquipmentFamily::ALL.into_iter().find(|f| f.archetypes().contains(&archetype))
    }
}

/// Pad the first nine current land-equipment slots for concise fixtures.
#[cfg(any(test, feature = "test-support"))]
pub fn kit_from_first_nine(values: [i64; 9]) -> [i64; KINDS] {
    let mut kit = [0; KINDS];
    kit[..9].copy_from_slice(&values);
    kit
}

/// Reserve factories for researched families actually required by the army.
/// Keep one infantry line where possible; preserve the factory budget exactly.
pub fn family_production_shares(w: &World, country: usize, mut shares: Vec<(EquipmentType, u32)>) -> Vec<(EquipmentType, u32)> {
    let mut need = [0i64; KINDS];
    let mut add = |t: &DivisionTemplate| {
        for (slot, amount) in t.equipment_costs_from(&w.st.unit_data).into_iter().enumerate() {
            if let Some(slot_need) = need.get_mut(slot) {
                *slot_need = slot_need.saturating_add(amount);
            }
        }
    };
    for d in w.divisions.iter().filter(|d| d.owner.index() == country) {
        if let Some(t) = template_of(&w.training_state.templates, d) {
            add(t);
        }
    }
    for training in w.training_state.training.get(country).into_iter().flatten() {
        if let Some(t) = w.training_state.templates.get(country).and_then(|ts| ts.get(training.template_id as usize)) {
            add(t);
        }
    }
    let Some(stock) = w.equipment.stockpiles.get(country) else { return shares };
    let Some(researched) = w.research.researched.get(country) else { return shares };
    let budget: u32 = shares.iter().map(|(_, n)| *n).sum();
    let mut candidates: Vec<_> = EquipmentType::LAND
        .into_iter()
        .skip(BASIC_KINDS)
        .filter(|kind| {
            if kind.requires_native_land_model() {
                return false;
            } // Existing AI shares have no immutable design binding.
            let Some(slot) = kind.kit_slot() else {
                return false;
            };
            let req = need.get(slot).copied().unwrap_or(0);
            req > 0
                && stock.get(slot).copied().unwrap_or(0) < req.saturating_mul(2)
                && w.st.tech.techs.iter().enumerate().any(|(i, tech)| {
                    researched.get(i).copied().unwrap_or(false) && tech.enables.iter().any(|id| w.st.equipment.kind_of(id) == Some(*kind))
                })
        })
        .collect();
    candidates.sort_by_key(|kind| {
        let slot = kind.kit_slot().unwrap_or(0);
        std::cmp::Reverse(need.get(slot).copied().unwrap_or(0).saturating_mul(2).saturating_sub(stock.get(slot).copied().unwrap_or(0)))
    });
    let mut available = (budget / 3).max(u32::from(budget > 1));
    for kind in candidates {
        if available == 0 {
            break;
        }
        let Some(donor) = shares
            .iter()
            .enumerate()
            .filter(|(_, (kind, count))| *count > u32::from(*kind == EquipmentType::InfantryWeapons))
            .max_by_key(|(i, (_, count))| (*count, std::cmp::Reverse(*i)))
            .map(|(i, _)| i)
        else {
            break;
        };
        if let Some(d) = shares.get_mut(donor) {
            d.1 -= 1;
        }
        shares.push((kind, 1));
        available -= 1;
    }
    shares
}

/// How many pieces of each family the template needs for a full-strength division.
pub fn family_needs(t: &DivisionTemplate, units: &aoww_data::units_data::UnitData) -> [i64; 11] {
    let mut needs = [0i64; 11];
    for (name, n) in t.sub_units() {
        let Some(u) = units.get(name).filter(|_| n > 0) else { continue };
        for (equipment, &amount) in &u.need {
            if let Some(family) = EquipmentFamily::of(equipment)
                && let Some(dst) = needs.get_mut(family as usize)
            {
                *dst += i64::from(n) * i64::from(amount);
            }
        }
    }
    needs
}
