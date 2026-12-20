//! Player and AI commands: intelligence agency and operatives.
//! Routed here from `World::apply_command`.

use super::command_error::CommandError;
use super::command_error_intel::intel_refusal;
use super::{Agency, CountryId, IntelligenceCommand, Operative, RunningOperation, World};
use crate::sim::country_collaboration::country_collaboration_raw;
use crate::sim::intel_host::CORE_INTEL_HOST;
use crate::sim::intel_networks::assign_network_at;
use crate::sim::intel_networks::recall_intel_network;
use crate::sim::intel_operation_effects::accept_coordinated_selection;
use crate::sim::intel_operation_effects::cancel_coordinated_selection;
use crate::sim::intel_preparation::begin_intel_preparation;
use crate::sim::intel_preparation::finish_intel_preparation;
use crate::sim::intel_preparation::plan_intel_preparation;
use crate::sim::operative_events::begin_operative_holding_agency_creation;
use crate::sim::operative_events::choose_operative_event_option;
use crate::sim::operative_recruitment::recruit_candidate;
use crate::sim::operative_recruitment::remove_operative;
use aoww_sim_intel::agency;

pub fn can_recruit_operative(w: &World, owner: CountryId, slot: u8) -> Result<(), CommandError> {
    agency::can_recruit_operative(w, owner, slot).map_err(CommandError::from)
}

pub fn can_recruit_candidate(w: &World, owner: CountryId, candidate: u64) -> Result<(), CommandError> {
    let mut context = crate::sim::operative_recruitment::recruitment_context(w, owner.raw());
    context.occupied_slots.extend(w.intel.recruitment.in_flight_slots(owner.raw()));
    w.intel
        .recruitment
        .pool()
        .preview_recruit(owner.raw(), crate::operative_recruitment_pool::CandidateId(candidate), &context)
        .map(|_| ())
        .map_err(CommandError::from)
}

pub fn can_retire_operative(w: &World, owner: CountryId, slot: u8) -> Result<(), CommandError> {
    agency::can_retire_operative(w, owner, slot).map_err(CommandError::from)
}

/// Shared preflight used by JSON, GUI projections and the queued command handler.
pub fn can_prepare_operation(w: &World, owner: CountryId, operation: usize, target: u16, slots: &[u8]) -> Result<(), CommandError> {
    if w.st.intel_data.operations.get(operation).is_some_and(|d| d.id == "operation_coordinated_strike") {
        return Err(CommandError::Forbidden("coordinated strike requires an explicit strategic region and physical wing"));
    }
    checked_operation_preparation(w, owner, operation, target, slots).map(|_| ())
}

pub fn can_cancel_operation(w: &World, owner: CountryId, operation: usize, target: u16) -> Result<(), CommandError> {
    agency::can_cancel_operation(w, owner, operation, target).map_err(CommandError::from)
}

pub fn can_create_agency(w: &World, owner: CountryId) -> Result<(), CommandError> {
    agency::can_create_agency(w, owner, crate::sim::trade::free_civ_factories).map_err(CommandError::from)
}

pub fn can_upgrade_agency(w: &World, owner: CountryId, upgrade: usize) -> Result<(), CommandError> {
    agency::can_upgrade_agency(w, &CORE_INTEL_HOST, owner, upgrade, crate::sim::trade::free_civ_factories).map_err(CommandError::from)
}

pub(super) fn checked_operation_preparation(
    w: &World,
    owner: CountryId,
    operation: usize,
    target: u16,
    slots: &[u8],
) -> Result<super::intel_preparation::OperationPreparation, CommandError> {
    if owner == target || w.alive.get(owner.index()) != Some(&true) || w.alive.get(target as usize) != Some(&true) {
        return Err(CommandError::Forbidden("operation requires an active foreign target"));
    }
    let def =
        w.st.intel_data
            .operations
            .get(operation)
            .filter(|_| operation < u16::MAX as usize)
            .ok_or(CommandError::Invalid("unknown operation"))?;
    if !crate::intelligence::supported(&def.id) {
        return Err(CommandError::Forbidden("operation is not supported"));
    }
    let a = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .filter(|a| a.created)
        .ok_or(CommandError::Forbidden("completed agency required"))?;
    if slots.is_empty()
        || slots.len() != def.operatives as usize
        || slots.iter().enumerate().any(|(i, s)| slots.get(..i).is_some_and(|prev| prev.contains(s)))
    {
        return Err(CommandError::Invalid("select the required number of unique operative slots"));
    }
    if a.operations.iter().any(|op| op.def == aoww_types::cast::to_u16(operation) && op.target == target) {
        return Err(CommandError::Conflict("operation is already preparing"));
    }
    if slots.iter().any(|s| {
        !a.operatives.iter().any(|o| o.slot == *s && o.ready && o.captured.is_none())
            || a.operations.iter().any(|op| op.operatives.contains(s))
            || crate::sim::operative_missions::operative_mission_busy(w, owner, *s)
    }) {
        return Err(CommandError::Conflict("operative is not ready or is already assigned"));
    }
    if crate::sim::intel_networks::network_operation_strength(w, owner, target) < def.network_strength {
        return Err(CommandError::insufficient("insufficient network strength"));
    }
    if let Some(t) = def.required_tokens.iter().find(|t| !crate::sim::intel_networks::has_operation_token(w, owner, target, t)) {
        return Err(CommandError::forbidden(format!("required operation token: {t}")));
    }
    if let Some(t) = def.forbidden_tokens.iter().find(|t| crate::sim::intel_networks::has_operation_token(w, owner, target, t)) {
        return Err(CommandError::conflict(format!("operation token already held: {t}")));
    }
    if crate::intelligence::needs_resistance(&def.id) && crate::sim::world_intelligence::resisting_state(w, target).is_none() {
        return Err(CommandError::Forbidden("target has no resisting state"));
    }
    if def.id == "operation_coordinated_strike"
        && (!crate::sim::wargoals::has_usable_wargoal(w, owner, target)
            || crate::country_ai::diplomacy_war::diplo_status(w, owner, target) & crate::sim::diplo::CAN_DECLARE == 0)
    {
        return Err(CommandError::Forbidden("coordinated strike requires a war goal and permission to declare war"));
    }
    if def.id == "operation_collaboration_government"
        && country_collaboration_raw(w, owner.raw(), target).map_err(CommandError::invalid)? >= 100_000
    {
        return Err(CommandError::Conflict("collaboration is already complete"));
    }
    if def.id == "operation_capture_cipher" && crate::sim::cryptology::cipher_fully_decrypted(w, owner, target) {
        return Err(CommandError::Conflict("cipher is already broken"));
    }
    if def.id == "operation_rescue_operative" && !a.operatives.iter().any(|o| o.captured == Some(target)) {
        return Err(CommandError::Forbidden("no operative held by this target"));
    }
    plan_intel_preparation(w, owner, aoww_types::cast::to_u16(operation), target, slots).map_err(intel_refusal)
}

pub(super) fn apply_intelligence(w: &mut World, cmd: &IntelligenceCommand) -> Result<(), CommandError> {
    match cmd {
        IntelligenceCommand::Cipher { owner, target, action } => {
            crate::sim::cryptology::cipher_command(w, *owner, *target, action.as_str())?;
        }
        IntelligenceCommand::CreateAgency { owner } => {
            let c = owner.index();
            crate::sim::cmd_intelligence::can_create_agency(w, *owner)?;
            let tag = w.st.tags.get(c).map(String::as_str).unwrap_or("");
            let def = aoww_types::cast::to_u16(
                w.st.intel_data
                    .default_by_tag
                    .get(tag)
                    .copied()
                    .or_else(|| w.st.intel_data.agencies.iter().position(|a| a.default_tag.is_none()))
                    .unwrap_or(0)
                    .min(u16::MAX as usize),
            );
            let operatives = w.people.agency.get(c).and_then(Option::as_ref).map(|a| a.operatives.clone()).unwrap_or_default();
            begin_operative_holding_agency_creation(w, *owner);
            if let Some(slot) = w.people.agency.get_mut(c) {
                *slot = Some(Agency { def, operatives, ..Agency::default() });
            }
        }
        IntelligenceCommand::CancelAgencyCreation { owner } => {
            if let Some(slot) = w.people.agency.get_mut(owner.index())
                && let Some(agency) = slot.as_mut()
                && !agency.created
            {
                if !agency.operatives.is_empty() {
                    agency.creation_days = 0;
                    w.intel.operative_event_state.holding_agencies.push(owner.raw());
                    w.intel.operative_event_state.holding_agencies.sort_unstable();
                    w.intel.operative_event_state.holding_agencies.dedup();
                } else {
                    *slot = None;
                }
            }
        }
        IntelligenceCommand::CancelAgencyUpgrade { owner } => {
            let Some(agency) = w.people.agency.get_mut(owner.index()).and_then(|x| x.as_mut()) else {
                return Err(CommandError::NotFound("agency"));
            };
            if agency.building.is_none() {
                return Err(CommandError::NotFound("agency upgrade"));
            }
            agency.building = None;
        }
        IntelligenceCommand::UpgradeAgency { owner, upgrade } => {
            crate::sim::cmd_intelligence::can_upgrade_agency(w, *owner, *upgrade)?;
            let Some(a) = w.people.agency.get_mut(owner.index()).and_then(|x| x.as_mut()) else {
                return Err(CommandError::NotFound("agency"));
            };
            a.building = Some((aoww_types::cast::to_u16(*upgrade), 0));
        }
        IntelligenceCommand::RecruitOperative { owner, slot } => {
            crate::sim::cmd_intelligence::can_recruit_operative(w, *owner, *slot)?;
            let Some(a) = w.people.agency.get_mut(owner.index()).and_then(Option::as_mut) else {
                return Err(CommandError::NotFound("agency"));
            };
            a.operatives.push(Operative {
                slot: *slot,
                days_left: w.st.defines.operative_recruitment_days,
                ready: false,
                captured: None,
                identity: None,
            });
        }
        IntelligenceCommand::RecruitCandidate { owner, candidate } => {
            crate::sim::cmd_intelligence::can_recruit_candidate(w, *owner, *candidate)?;
            recruit_candidate(w, *owner, *candidate).map_err(CommandError::from)?;
        }
        IntelligenceCommand::OperativeEventChoice { owner, dispatch_id, option } => {
            choose_operative_event_option(w, owner.raw(), *dispatch_id, *option as usize);
        }
        IntelligenceCommand::RetireOperative { owner, slot } => {
            crate::sim::cmd_intelligence::can_retire_operative(w, *owner, *slot)?;
            remove_operative(w, *owner, *slot);
        }
        IntelligenceCommand::AssignOperatives { .. } => {
            // No anchor in this legacy API: never infer whole-country coverage.
            return Err(CommandError::Forbidden("operative assignment requires an explicit state anchor"));
        }
        IntelligenceCommand::AssignOperativesAt { owner, target, state, operatives } => {
            assign_network_at(w, *owner, *target, *state, operatives)?;
        }
        IntelligenceCommand::PrepareCoordinatedStrike { owner, operation, target, operatives, strategic_region, wing, mission } => {
            crate::sim::intel_operation_effects::can_prepare_coordinated_strike(
                w,
                *owner,
                *operation,
                *target,
                operatives,
                *strategic_region,
                *wing,
                *mission,
            )?;
            let bill = checked_operation_preparation(w, *owner, *operation, *target, operatives)?;
            begin_intel_preparation(w, bill);
            let days = w.st.intel_data.operations.get(*operation).ok_or(CommandError::NotFound("operation"))?.days;
            let agency = w.people.agency.get_mut(owner.index()).and_then(Option::as_mut).ok_or(CommandError::NotFound("agency"))?;
            agency.operations.push(RunningOperation {
                def: aoww_types::cast::to_u16(*operation),
                target: *target,
                days_left: days,
                operatives: operatives.clone(),
            });
            accept_coordinated_selection(w, *owner, aoww_types::cast::to_u16(*operation), *target, *strategic_region, *wing, *mission);
        }
        IntelligenceCommand::PrepareOperation { owner, operation, target, operatives } => {
            crate::sim::cmd_intelligence::can_prepare_operation(w, *owner, *operation, *target, operatives)?;
            let bill = checked_operation_preparation(w, *owner, *operation, *target, operatives)?;
            begin_intel_preparation(w, bill);
            let def = w.st.intel_data.operations.get(*operation).ok_or(CommandError::NotFound("operation"))?;
            let Some(a) = w.people.agency.get_mut(owner.index()).and_then(Option::as_mut) else {
                return Err(CommandError::NotFound("agency"));
            };
            a.operations.push(RunningOperation {
                def: aoww_types::cast::to_u16(*operation),
                target: *target,
                days_left: def.days,
                operatives: operatives.clone(),
            });
        }
        IntelligenceCommand::CancelOperation { owner, operation, target } => {
            crate::sim::cmd_intelligence::can_cancel_operation(w, *owner, *operation, *target)?;
            cancel_coordinated_selection(w, *owner, aoww_types::cast::to_u16(*operation), *target);
            finish_intel_preparation(w, *owner, aoww_types::cast::to_u16(*operation), *target, false);
            if let Some(a) = w.people.agency.get_mut(owner.index()).and_then(|x| x.as_mut()) {
                a.operations.retain(|op| !(op.def == aoww_types::cast::to_u16(*operation) && op.target == *target));
            }
        }
        IntelligenceCommand::RecallOperatives { owner, target } => {
            if let Some(a) = w.people.agency.get_mut(owner.index()).and_then(|x| x.as_mut()) {
                a.operations.retain(|op| op.def != u16::MAX || op.target != *target);
            }
            recall_intel_network(w, *owner, *target);
        }
    }
    Ok(())
}
