//! Bind the live script evaluator to the hourly land projections.
use super::{HashMap, World, army_hq};
use crate::sim::land_host::CORE_LAND_HOST;
use aoww_sim_land::hourly_modifiers;
pub(super) use hourly_modifiers::LandReinforceStatic;

pub(super) fn land_cas_damage_reduction(w: &mut World, hq: &army_hq::DeployedHqIndex) -> Vec<(u32, Option<f64>)> {
    hourly_modifiers::land_cas_damage_reduction(w, &CORE_LAND_HOST, hq)
}

pub(super) fn land_reinforce_static_parts(w: &World) -> LandReinforceStatic {
    hourly_modifiers::land_reinforce_static_parts(w, &CORE_LAND_HOST)
}

pub(super) fn land_reinforce_rate_table_from_static(
    w: &World,
    static_parts: &LandReinforceStatic,
    hq: &army_hq::DeployedHqIndex,
    distances: &HashMap<u32, u32>,
) -> Vec<(u32, Option<f32>)> {
    hourly_modifiers::land_reinforce_rate_table_from_static(w, &CORE_LAND_HOST, static_parts, hq, distances)
}
