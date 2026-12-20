//! Simulation integration tests using public interfaces and Core test fixtures.

// Run the cold-reload comparison with the same allocator as the application.
#[cfg(windows)]
#[global_allocator]
static TEST_ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[path = "sim_contracts/agency_compliance.rs"]
mod agency_compliance;
#[cfg(feature = "real-data-tests")]
#[path = "sim_contracts/chaos_reload.rs"]
mod chaos_reload;
#[path = "sim_contracts/cipher_gate.rs"]
mod cipher_gate;
#[path = "sim_contracts/command_atomic.rs"]
mod command_atomic;
#[path = "sim_contracts/country_modifiers.rs"]
mod country_modifiers;
#[path = "sim_contracts/cryptology.rs"]
mod cryptology;
#[path = "sim_contracts/data_boundary_tests.rs"]
mod data_boundary_tests;
#[path = "sim_contracts/intelligence_coordination.rs"]
mod intelligence_coordination;
#[path = "sim_contracts/intelligence_coup.rs"]
mod intelligence_coup;
#[path = "sim_contracts/occupation_runtime.rs"]
mod occupation_runtime;
#[path = "sim_contracts/occupation_thresholds.rs"]
mod occupation_thresholds;
#[path = "sim_contracts/own_pack_tests.rs"]
mod own_pack_tests;
#[path = "sim_contracts/project_initialization.rs"]
mod project_initialization;
#[path = "sim_contracts/raid_routes.rs"]
mod raid_routes;
#[path = "sim_contracts/save_side_effects.rs"]
mod save_side_effects;
#[path = "sim_contracts/script_arrays.rs"]
mod script_arrays;
#[path = "sim_contracts/script_effects.rs"]
mod script_effects;
#[path = "sim_contracts/sea_route.rs"]
mod sea_route;
#[path = "sim_contracts/selectable_missions.rs"]
mod selectable_missions;
#[path = "sim_contracts/synthetic_day_golden.rs"]
mod synthetic_day_golden;
#[path = "sim_contracts/war_state.rs"]
mod war_state;

#[path = "sim_contracts/political_trait_order.rs"]
mod political_trait_order;

#[path = "sim_contracts/command_power.rs"]
mod command_power;
