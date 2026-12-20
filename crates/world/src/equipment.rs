//! Thin adapter around `aoww_data::equipment`, preserving
//! `EquipmentType` ergonomics for `aoww-world` and `aoww-core`.

use crate::aircraft_data::AircraftData;
pub use aoww_data::equipment::{ConversionRules, DesignPlan, Stats};
use aoww_data::units_data::EquipmentSelectorMatcher;
use aoww_logistics::equipment_types::EquipmentType;
use std::ops::{Deref, DerefMut};
use std::path::Path;

/// Land and air equipment catalog wrapped with `EquipmentType`
/// and `AircraftData` conversions.
#[derive(Clone, Debug, Default)]
pub struct EquipmentData {
    pub data: aoww_data::equipment::EquipmentData,
    pub aircraft: AircraftData,
}

impl Deref for EquipmentData {
    type Target = aoww_data::equipment::EquipmentData;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

impl DerefMut for EquipmentData {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.data
    }
}

impl EquipmentData {
    /// Classify a model or archetype into `EquipmentType`.
    pub fn kind_of(&self, name: &str) -> Option<EquipmentType> {
        self.data.kind_of(name).map(to_core_kind)
    }

    /// Stable exact model IDs for qualification/pickers, including declared
    /// roles not independently listed in a technology's `enable_equipments`.
    pub fn design_types_for_kind(&self, kind: EquipmentType) -> Vec<String> {
        self.data.design_types_for_kind(to_data_kind(kind))
    }
}

macro_rules! equipment_kind_conv {
    ($($variant:ident),+ $(,)?) => {
        fn to_core_kind(kind: aoww_types::EquipmentKind) -> EquipmentType {
            match kind {
                $(aoww_types::EquipmentKind::$variant => EquipmentType::$variant,)+
            }
        }

        fn to_data_kind(kind: EquipmentType) -> aoww_types::EquipmentKind {
            match kind {
                $(EquipmentType::$variant => aoww_types::EquipmentKind::$variant,)+
            }
        }
    };
}

equipment_kind_conv!(
    InfantryWeapons,
    SupportEquipment,
    Artillery,
    Tanks,
    Motorized,
    Fighter,
    Cas,
    Train,
    Bomber,
    Transport,
    AntiTank,
    AntiAir,
    RocketArtillery,
    Mechanized,
    Scout,
    GuidedMissile,
    BallisticMissile,
    NuclearMissile,
    ArmoredCar,
    ArmoredSupportVehicle,
    Helicopter,
    LandCruiser,
    Motorbike,
    SelfPropelledSuperHeavyArtillery,
    SuperHeavyArtillery,
    SamMissile,
    RailwayGun,
);

impl EquipmentSelectorMatcher for EquipmentData {
    fn equipment_unit_selector_matches(&self, selector: &str, model: &str, types: &[String]) -> bool {
        self.data.equipment_unit_selector_matches(selector, model, types)
    }
}

/// Load equipment definitions and module catalogs from `dir`.
pub fn load(dir: &Path) -> Result<EquipmentData, String> {
    let mut data = aoww_data::equipment::load(dir)?;
    let aircraft = AircraftData(std::mem::take(&mut data.aircraft));
    Ok(EquipmentData { data, aircraft })
}
