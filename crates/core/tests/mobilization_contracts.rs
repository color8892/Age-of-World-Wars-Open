//! Synthetic simulation regressions. Run with cargo mobilization-contracts.
#[path = "mobilization_contracts/allocated_production_tests.rs"]
mod allocated_production_tests;
#[path = "mobilization_contracts/direct_state_modifiers_tests.rs"]
mod direct_state_modifiers_tests;
#[path = "mobilization_contracts/elections_tests.rs"]
mod elections_tests;
#[path = "mobilization_contracts/peace_tests.rs"]
mod peace_tests;
#[path = "mobilization_contracts/stock_variant_tests.rs"]
mod stock_variant_tests;
#[path = "mobilization_contracts/technology_levels_tests.rs"]
mod technology_levels_tests;
#[path = "mobilization_contracts/technology_revoke_save_tests.rs"]
mod technology_revoke_save_tests;
#[path = "mobilization_contracts/value_flags_tests.rs"]
mod value_flags_tests;

#[path = "mobilization_contracts/state_recruitment_tests.rs"]
mod state_recruitment_tests;
