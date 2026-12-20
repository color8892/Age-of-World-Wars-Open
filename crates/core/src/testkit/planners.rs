use crate::sim::World;

use crate::sim::ai_host::CORE_AI_HOST;

pub use aoww_sim_ai::ai_joint_operations::{SeaPriority, ai_joint_air_base_load};

pub fn ai_form_air_wings(w: &mut World) {
    aoww_sim_ai::ai_air::ai_form_air_wings(w, &CORE_AI_HOST);
}

pub fn ai_air_supply(w: &mut World) {
    aoww_sim_ai::ai_air::ai_air_supply(w, &CORE_AI_HOST);
}

pub fn ai_peace_training(w: &mut World) {
    aoww_sim_ai::ai_air::ai_peace_training(w, &CORE_AI_HOST);
}

pub fn ai_joint_operations(w: &mut World) {
    aoww_sim_ai::ai_joint_operations::ai_joint_operations(w, &CORE_AI_HOST);
}

pub fn ai_joint_sea_priorities(w: &World, owner: crate::sim::CountryId) -> std::collections::BTreeMap<u16, SeaPriority> {
    aoww_sim_ai::ai_joint_operations::ai_joint_sea_priorities(w, &CORE_AI_HOST, owner)
}

pub fn ai_joint_partners(w: &World, owner: crate::sim::CountryId) -> Vec<u16> {
    aoww_sim_ai::ai_joint_operations::ai_joint_partners(w, &CORE_AI_HOST, owner)
}

pub fn ai_joint_fleet_route(w: &World, fleet: &crate::sim::Fleet, zone: u16) -> bool {
    aoww_sim_ai::ai_joint_operations::ai_joint_fleet_route(w, &CORE_AI_HOST, fleet, zone)
}

pub fn ai_joint_fleet_available(w: &World, fleet: &crate::sim::Fleet) -> bool {
    aoww_sim_ai::ai_joint_operations::ai_joint_fleet_available(w, &CORE_AI_HOST, fleet)
}

pub fn ai_joint_naval_orders(
    w: &World,
    owner: crate::sim::CountryId,
    priorities: &std::collections::BTreeMap<u16, SeaPriority>,
) -> Vec<crate::sim::Command> {
    aoww_sim_ai::ai_joint_operations::ai_joint_naval_orders(w, &CORE_AI_HOST, owner, priorities)
        .into_iter()
        .filter_map(|o| {
            Some(match o {
                aoww_sim_ai::AiJointOrder::SetFleetMission { owner, fleet_id, mission, target_zone } => {
                    crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission { owner, fleet_id, mission, target_zone })
                }
                aoww_sim_ai::AiJointOrder::RebaseAirWing { owner, wing_id, new_base_state } => {
                    crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing { owner, wing_id, new_base_state })
                }
                aoww_sim_ai::AiJointOrder::SetAirMission { owner, wing_id, mission, target_zone } => {
                    crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission { owner, wing_id, mission, target_zone })
                }
                aoww_sim_ai::AiJointOrder::DeployAirWing { owner, base_state, wing_type, count } => {
                    crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing { owner, base_state, wing_type, count })
                }
                aoww_sim_ai::AiJointOrder::ExerciseDivisions { .. }
                | aoww_sim_ai::AiJointOrder::ReleaseDivisions { .. }
                | aoww_sim_ai::AiJointOrder::StopExercise { .. } => return None,
            })
        })
        .collect()
}

pub fn ai_joint_air_priorities(
    w: &World,
    owner: crate::sim::CountryId,
    sea: &std::collections::BTreeMap<u16, SeaPriority>,
) -> std::collections::BTreeMap<u16, u64> {
    aoww_sim_ai::ai_joint_operations::ai_joint_air_priorities(w, &CORE_AI_HOST, owner, sea)
}

pub fn ai_joint_air_corridor(
    w: &World,
    owner: crate::sim::CountryId,
) -> std::collections::BTreeMap<u16, std::collections::BTreeSet<usize>> {
    aoww_sim_ai::ai_joint_operations::ai_joint_air_corridor(w, &CORE_AI_HOST, owner)
}

pub fn ai_joint_air_orders(
    w: &World,
    owner: crate::sim::CountryId,
    priorities: &std::collections::BTreeMap<u16, u64>,
    base_load: &mut std::collections::BTreeMap<u16, u64>,
) -> Vec<crate::sim::Command> {
    aoww_sim_ai::ai_joint_operations::ai_joint_air_orders(w, &CORE_AI_HOST, owner, priorities, base_load)
        .into_iter()
        .filter_map(|o| {
            Some(match o {
                aoww_sim_ai::AiJointOrder::SetFleetMission { owner, fleet_id, mission, target_zone } => {
                    crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetFleetMission { owner, fleet_id, mission, target_zone })
                }
                aoww_sim_ai::AiJointOrder::RebaseAirWing { owner, wing_id, new_base_state } => {
                    crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing { owner, wing_id, new_base_state })
                }
                aoww_sim_ai::AiJointOrder::SetAirMission { owner, wing_id, mission, target_zone } => {
                    crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::SetAirMission { owner, wing_id, mission, target_zone })
                }
                aoww_sim_ai::AiJointOrder::DeployAirWing { owner, base_state, wing_type, count } => {
                    crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::DeployAirWing { owner, base_state, wing_type, count })
                }
                aoww_sim_ai::AiJointOrder::ExerciseDivisions { .. }
                | aoww_sim_ai::AiJointOrder::ReleaseDivisions { .. }
                | aoww_sim_ai::AiJointOrder::StopExercise { .. } => return None,
            })
        })
        .collect()
}

pub fn ai_joint_airport_available(w: &World, wing: &crate::sim::AirWing) -> bool {
    aoww_sim_ai::ai_joint_operations::ai_joint_airport_available(w, &CORE_AI_HOST, wing)
}

pub use crate::ai_runtime::{prune_ai_airborne, state_ai_naval_staging};
pub use aoww_sim_ai::ai_airborne::{AiAirborneOperation, ai_airborne_operation_targets};
pub use aoww_sim_ai::ai_naval::{
    SOURCE_PORT_BUDGET, TARGET_BUDGET, ai_naval_land_component, ai_naval_operation_targets, land_contact, planning_windows,
};
pub fn ai_naval_invasions(w: &mut World) {
    aoww_sim_ai::ai_naval::ai_naval_invasions(w, &CORE_AI_HOST)
}
pub fn ai_airborne_strategy(w: &mut World) {
    aoww_sim_ai::ai_airborne::ai_airborne_strategy(w, &CORE_AI_HOST)
}
pub fn ai_naval_objective(w: &World, c: u16, home: &[bool], cap: usize) -> Option<aoww_sim_ai::ai_naval::Objective> {
    aoww_sim_ai::ai_naval::ai_naval_objective(w, &CORE_AI_HOST, c, home, cap)
}
pub fn state_ai_airborne(w: &mut World, b: &mut crate::save::Bin) {
    super::ai_airborne::state_ai_airborne(w, b)
}
pub fn train_queued_divisions(w: &mut World, st: &aoww_world::Static, spare: &mut [i32]) {
    super::world_recruitment::train_queued_divisions(w, st, spare)
}
