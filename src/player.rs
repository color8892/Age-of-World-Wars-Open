//! Player-only structured queries and validated actions, shared by GUI and headless stdio.
//! Successful command receipts and revisions survive checkpoints; refused actions never change World.
use crate::assets::loc::Loc;
use crate::sim::CountryId;
use crate::sim::{Command, ResearchEligibility, World};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[cfg(any(feature = "gui", test))]
mod action_text;
mod administration;
#[cfg(test)]
mod air_reinforcement_tests;
#[cfg(test)]
mod aircraft_conversion_tests;
mod army;
#[cfg(test)]
mod cipher_gate_player_tests;
#[cfg(test)]
mod command_tests;
mod diplomacy;
#[cfg(test)]
mod fleet_hold_tests;
mod intelligence;
mod market;
#[cfg(test)]
mod market_model_tests;
#[cfg(test)]
mod mio_management_tests;
mod navy;
#[cfg(test)]
mod occupation_diplomacy_tests;
mod operations;
mod operative_missions;
#[cfg(test)]
mod parent_fleet_player_tests;
mod parent_fleets;
mod recruitment;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod shore_tests;
mod statecraft;
mod strategy;
#[cfg(test)]
mod technology_levels_tests;

mod action;
mod plan;
mod query;
mod runtime;

pub use action::*;
pub(crate) use plan::plan;
use query::country;
pub use query::{observe, query, query_topics};
pub use runtime::{FileRequest, Runtime, advance_days_atomically, run};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod air_recovery_tests;

#[cfg(test)]
mod carrier_sortie_player_tests;

#[cfg(all(test, feature = "real-data-tests"))]
mod native_sea_refuel_journey_tests;

#[cfg(all(test, feature = "real-data-tests"))]
mod native_covert_strike_journey_tests;
