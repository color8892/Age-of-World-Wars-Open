pub mod operative_events {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use aoww_save::Bin;
    use aoww_types::CountryId;
    use aoww_world::World;
    use aoww_world::types::RunningOperation;

    pub use aoww_sim_intel::operative_events::{
        OperativeActorId, OperativeActorRecord, OperativeEventEnvelope, OperativeEventState, OperativeHookFrame, OperativeSlotLock,
        add_operative_actor_nationality, add_operative_actor_trait, begin_operative_holding_agency_creation, detach_operative_actor,
        enqueue_operative_event, ensure_operative_actor, has_due_operative_event, lock_operative_slot_until, next_operative_event_deadline,
        operative_actor, operative_actor_position, operative_holding_agency, operative_hook_frame, operative_locked_slots,
        operative_unavailable_slots, reset_operative_events, set_operative_actor_flag,
    };

    #[cfg(any(test, feature = "test-support"))]
    pub fn operative_event_test_capture(w: &mut World, owner: CountryId, slot: u8, captor: u16) -> bool {
        aoww_sim_intel::operative_events::operative_event_test_capture(&CORE_INTEL_HOST, w, owner, slot, captor)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn operative_event_test_settle(w: &mut World, hour: u64) {
        aoww_sim_intel::operative_events::operative_event_test_settle(&CORE_INTEL_HOST, w, hour);
    }

    pub(crate) fn choose_operative_event_option(w: &mut World, recipient: u16, dispatch_id: u64, option: usize) -> bool {
        aoww_sim_intel::operative_events::choose_operative_event_option(&CORE_INTEL_HOST, w, recipient, dispatch_id, option)
    }

    pub(crate) fn capture_operative_actor_with_options(
        w: &mut World,
        actor: OperativeActorId,
        captor: u16,
        ignore_death_chance: bool,
    ) -> bool {
        aoww_sim_intel::operative_events::capture_operative_actor_with_options(&CORE_INTEL_HOST, w, actor, captor, ignore_death_chance)
    }

    pub(crate) fn kill_operative_actor(w: &mut World, actor: OperativeActorId, killer: Option<u16>, cause: u8) -> bool {
        aoww_sim_intel::operative_events::kill_operative_actor(&CORE_INTEL_HOST, w, actor, killer, cause)
    }

    pub(crate) fn turn_operative_actor(w: &mut World, actor: OperativeActorId, target: u16) -> bool {
        aoww_sim_intel::operative_events::turn_operative_actor(&CORE_INTEL_HOST, w, actor, target)
    }

    pub(crate) fn disable_operative_actor(w: &mut World, actor: OperativeActorId, days: f64, harmed: bool) -> bool {
        aoww_sim_intel::operative_events::disable_operative_actor(&CORE_INTEL_HOST, w, actor, days, harmed)
    }

    pub(crate) fn operative_operation_detected(w: &mut World, owner: CountryId, op: &RunningOperation, selection_state: Option<u32>) {
        aoww_sim_intel::operative_events::operative_operation_detected(&CORE_INTEL_HOST, w, owner, op, selection_state);
    }

    pub(crate) fn operative_operation_completed(w: &mut World, owner: CountryId, op: &RunningOperation, selection_state: Option<u32>) {
        aoww_sim_intel::operative_events::operative_operation_completed(&CORE_INTEL_HOST, w, owner, op, selection_state);
    }

    pub(crate) fn tick_operative_event_deadlines(w: &mut World, hour: u64) {
        aoww_sim_intel::operative_events::tick_operative_event_deadlines(&CORE_INTEL_HOST, w, hour);
    }

    pub(crate) fn state_operative_events(w: &mut World, b: &mut Bin) {
        aoww_sim_intel::operative_events::state_operative_events(w, b);
    }

    pub fn sim_player_operative_event(w: &World, owner: CountryId) -> Option<aoww_types::OperativeEventView> {
        aoww_sim_intel::operative_events::sim_player_operative_event(&CORE_INTEL_HOST, w, owner)
    }
}

pub mod operative_lifecycle {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use aoww_types::CountryId;
    use aoww_world::World;
    use aoww_world::types::RunningOperation;

    pub use aoww_sim_intel::operative_lifecycle::{
        CandidateId, GeneratedCandidate, OperativeDeath, OperativeId, OperativeLifecycle, OperativeProgress, generated_operative_candidate,
        operative_lifecycle_valid, operative_nationalities, operative_progress, operative_progress_mut, operative_traits,
        remove_operative_progress, reset_operative_lifecycle, state_operative_lifecycle,
    };

    pub(crate) fn tick_operative_captivity(w: &mut World, owner: CountryId) {
        aoww_sim_intel::operative_lifecycle::tick_operative_captivity(&CORE_INTEL_HOST, w, owner);
    }

    pub(crate) fn tick_operative_candidates(w: &mut World, owner: CountryId) {
        aoww_sim_intel::operative_lifecycle::tick_operative_candidates(&CORE_INTEL_HOST, w, owner);
    }

    pub(crate) fn tick_operative_mission_experience(w: &mut World, owner: CountryId) {
        aoww_sim_intel::operative_lifecycle::tick_operative_mission_experience(&CORE_INTEL_HOST, w, owner);
    }

    pub(crate) fn complete_operative_experience(w: &mut World, owner: CountryId, op: &RunningOperation) {
        aoww_sim_intel::operative_lifecycle::complete_operative_experience(&CORE_INTEL_HOST, w, owner, op);
    }
}

pub mod operative_missions {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use crate::sim::{CommandError, OperativeMissionCommand};
    use aoww_types::CountryId;
    use aoww_world::World;

    pub use aoww_intel::missions::BilateralMissionInfluence;
    pub use aoww_sim_intel::operative_missions::{
        OperativeMissionKind, OperativeMissionPost, OperativeMissionState, clear_operative_mission, clear_operative_mission_country, micro,
        operative_assigned_mission, operative_diplomatic_pressure, operative_faction_pressure_accepts, operative_mission_busy,
        operative_subnetwork, operative_trade_influence, state_operative_missions,
    };

    pub fn can_assign_operative_mission(
        w: &World,
        owner: CountryId,
        slot: u8,
        mission: u8,
        target: u16,
        state: Option<u16>,
    ) -> Result<(), CommandError> {
        aoww_sim_intel::operative_missions::can_assign_operative_mission(w, owner, slot, mission, target, state).map_err(CommandError::from)
    }

    pub fn operative_agency_defense(w: &World, target: u16) -> f64 {
        aoww_sim_intel::operative_missions::operative_agency_defense(&CORE_INTEL_HOST, w, target)
    }

    pub fn operative_mission_detection_chance(w: &World, owner: CountryId, slot: u8, target: u16, state: u16, mission: Option<u8>) -> f64 {
        aoww_sim_intel::operative_missions::operative_mission_detection_chance(&CORE_INTEL_HOST, w, owner, slot, target, state, mission)
    }

    pub fn operative_mission_daily_effect(
        w: &World,
        owner: CountryId,
        slot: u8,
        mission: u8,
        target: u16,
        state: Option<u16>,
    ) -> (f64, f64) {
        aoww_sim_intel::operative_missions::operative_mission_daily_effect(&CORE_INTEL_HOST, w, owner, slot, mission, target, state)
    }

    pub(crate) fn operative_faction_tension_allowed(w: &World, recruiter: u16, joining: u16) -> bool {
        aoww_sim_intel::operative_missions::operative_faction_tension_allowed(&CORE_INTEL_HOST, w, recruiter, joining)
    }

    pub(crate) fn assign_operative_mission(
        w: &mut World,
        owner: CountryId,
        slot: u8,
        mission: u8,
        target: u16,
        state: Option<u16>,
    ) -> Result<(), CommandError> {
        aoww_sim_intel::operative_missions::assign_operative_mission(w, owner, slot, mission, target, state).map_err(CommandError::from)
    }

    pub(crate) fn apply_operative_mission(w: &mut World, cmd: &OperativeMissionCommand) -> Result<(), CommandError> {
        match cmd {
            OperativeMissionCommand::AssignOperativeMission { owner, slot, mission, target, state } => {
                assign_operative_mission(w, *owner, *slot, *mission, *target, *state)
            }
            OperativeMissionCommand::RecallOperativeMission { owner, slot } => {
                clear_operative_mission(w, *owner, *slot);
                Ok(())
            }
        }
    }

    pub(crate) fn tick_operative_missions(w: &mut World) {
        aoww_sim_intel::operative_missions::tick_operative_missions(&CORE_INTEL_HOST, w);
    }
}

pub mod operative_recruitment {
    use crate::sim::intel_host::CORE_INTEL_HOST;
    use aoww_types::CountryId;
    use aoww_world::World;

    pub use aoww_sim_intel::operative_recruitment::{
        OperativeIdentityStatus, create_operative_leader, deliver_recruits, operative_identity_status, operative_modifier, operative_name,
        operative_operation_chances, operative_operation_reward_factor, operative_skill_level, operative_skill_modifier,
        operative_slot_capacity, recruit_candidate, recruitment_context, state_operative_recruitment,
    };

    pub(crate) fn add_history_operatives(w: &mut World, pooled_only: bool) {
        aoww_sim_intel::operative_recruitment::add_history_operatives(&CORE_INTEL_HOST, w, pooled_only);
    }

    pub(crate) fn remove_operative(w: &mut World, country: CountryId, slot: u8) -> bool {
        aoww_sim_intel::operative_recruitment::remove_operative(&CORE_INTEL_HOST, w, country, slot)
    }
}
