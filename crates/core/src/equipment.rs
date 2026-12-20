//! Thin core adapter around `aoww_data::equipment`, preserving
//! `EquipmentType` ergonomics and `aoww-core` unit/tank-role tests.

pub use aoww_data::equipment::{ConversionRules, DesignPlan, Stats};
pub use aoww_world::equipment::{EquipmentData, load};
