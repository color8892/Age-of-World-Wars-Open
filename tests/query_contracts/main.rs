//! Exercise the read-only client against real command dispatch, script hosts
//! and world fixtures without a development dependency from Query to Core.
use aoww::query;
use aoww_query::{map_colors, view};

mod air_tests;
mod app_next_available_medal_tests;
mod app_tests;
mod client_air_deploy_completion_tests;
#[cfg(feature = "real-data-tests")]
mod designers_hq_tests;
mod division_support_retention_tests;
mod economy_tests;
mod economy_ui_native_production_tests;
mod government_tests;
#[cfg(feature = "real-data-tests")]
mod icon_desktop_fixtures;
mod inline_tests;
mod intel_counts_tests;
mod intel_tests;
mod land_and_sim_tests;
mod lend_lease_ui_unit_tests;
mod logistics_ship_fuel_tests;
mod market_ui_unit_tests;
mod mio_management_tests;
mod nato_kind_tests;
mod naval_tests;
mod occupation_identity_tests;
mod operation_visibility_tests;
mod paradrop_tests;
mod politics_and_script_tests;
mod radar_map_tests;
mod state_details_tests;
