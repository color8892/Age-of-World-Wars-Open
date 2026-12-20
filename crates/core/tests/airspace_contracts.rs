//! Synthetic simulation regressions. Run with cargo airspace-contracts.
#[path = "airspace_contracts/aces_tests.rs"]
mod aces_tests;
#[path = "airspace_contracts/air_defense_tests.rs"]
mod air_defense_tests;
#[path = "airspace_contracts/air_flight_tests.rs"]
mod air_flight_tests;
#[path = "airspace_contracts/air_hour_runtime_tests.rs"]
mod air_hour_runtime_tests;
#[path = "airspace_contracts/air_operations_tests.rs"]
mod air_operations_tests;
#[path = "airspace_contracts/air_recon_tests.rs"]
mod air_recon_tests;
#[path = "airspace_contracts/aircraft_design_rules_tests.rs"]
mod aircraft_design_rules_tests;
#[path = "airspace_contracts/naval_air_recon_tests.rs"]
mod naval_air_recon_tests;
