//! Core integration for country modifier sources.
pub(crate) use aoww_data::modifiers::ordinary_constant_raw;
pub use aoww_data::modifiers::{CountryMods, FixedModifiers, LicenseEquipmentMods};
#[path = "variable_store.rs"]
mod variables;
pub use variables::VariableStore;

pub mod numeric {
    pub use aoww_data::modifiers::numeric::*;
}

pub use aoww_sim_personnel::country_modifiers::compute;
