//! Read-only rule adapters. Shared display data stays in aoww-query-model.
pub use aoww_query_model::{army, eval, inspection, map_colors, map_selection, selection, snapshot, view};

pub mod air_recovery;
pub mod airport_fuel;
pub mod army_abilities;
pub mod catalog;
pub mod catalog_construction;
pub mod decisions;
pub mod designers;
pub mod economy_ui;
pub mod government;
pub mod intel_counts;
pub mod intel_network;
pub mod map_alerts;
pub mod naval_designer;
pub mod naval_organization;
pub mod naval_policy;
pub mod operative_events;
pub mod operative_missions;
pub mod preflight;
pub mod production_licenses;
