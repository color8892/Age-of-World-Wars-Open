//! Player and AI commands: war, justification, guarantees, factions, requests, subjects and exiles.
//! Routed here from `World::apply_command`.

use super::command_error::CommandError;
use super::{Command, CountryId, DiplomacyCommand, World};
use crate::country_ai::diplomacy_war::call_ally;
use crate::country_ai::diplomacy_war::leave_faction;
use crate::country_ai::diplomacy_war::player_declare;
use crate::country_ai::diplomacy_war::player_justify;
use crate::country_ai::diplomacy_war::set_guarantee;
use crate::diplomacy::respond_diplomatic_request;
use crate::diplomacy::send_diplomatic_request;
use crate::sim::faction_membership::kick_faction;
use crate::sim::lend_lease::cancel_lend_lease;
use crate::sim::licenses::try_cancel_license;
use crate::sim::world_commands::apply_statecraft_reporting;

pub(super) fn apply_diplomacy(w: &mut World, cmd: &DiplomacyCommand) -> Result<(), CommandError> {
    match cmd {
        DiplomacyCommand::Justify { owner, target } => player_justify(w, CountryId((*owner).raw()), *target),
        DiplomacyCommand::CancelJustify { owner } => {
            if let Some(slot) = w.statecraft.war_goals.justifying.get_mut(owner.index()) {
                *slot = None;
            }
        }
        DiplomacyCommand::DeclareWar { owner, target } => player_declare(w, CountryId((*owner).raw()), *target),
        DiplomacyCommand::SetGuarantee { owner, target, enabled } => set_guarantee(w, CountryId((*owner).raw()), *target, *enabled),
        DiplomacyCommand::LeaveFaction { owner } => {
            // Player commands retain the wartime restriction; native
            // scripted faction changes use the unconditional effect path.
            if !w.wars.any((*owner).raw()) {
                leave_faction(w, CountryId((*owner).raw()));
            } else {
                return Err(CommandError::Forbidden("cannot leave a faction during war"));
            }
        }
        DiplomacyCommand::CallAlly { owner, ally: CountryId(ally), enemy: CountryId(enemy) } => {
            call_ally(w, CountryId((*owner).raw()), *ally, *enemy)
        }
        DiplomacyCommand::KickFaction { owner, target } => {
            kick_faction(w, (*owner).raw(), *target)?;
        }
        DiplomacyCommand::SendDiplomaticRequest { owner, target, kind } => send_diplomatic_request(w, (*owner).raw(), *target, *kind),
        DiplomacyCommand::RespondDiplomaticRequest { owner, from, kind, accept } => {
            respond_diplomatic_request(w, (*owner).raw(), *from, *kind, *accept)
        }
        DiplomacyCommand::LendLease { owner, target, lines } => {
            crate::sim::lend_lease::start_lend_lease(w, CountryId((*owner).raw()), CountryId(*target), lines)?;
        }
        DiplomacyCommand::CancelLendLease { owner, target } => {
            cancel_lend_lease(w, CountryId((*owner).raw()), CountryId(*target));
        }
        DiplomacyCommand::RequestLicenseAccess { owner, seller: CountryId(seller) } => {
            crate::sim::licenses::license_versions::request_license_access(
                w,
                aoww_types::CountryId((*owner).raw()),
                aoww_types::CountryId(*seller),
            )?;
        }
        DiplomacyCommand::ReplyLicenseAccess { owner, request, accept } => {
            crate::sim::licenses::license_versions::reply_license_access(w, aoww_types::CountryId((*owner).raw()), *request, *accept)?;
        }
        DiplomacyCommand::RevokeLicenseAccess { owner, buyer } => {
            crate::sim::licenses::license_versions::revoke_license_access(
                w,
                aoww_types::CountryId((*owner).raw()),
                aoww_types::CountryId(*buyer),
            )?;
        }
        DiplomacyCommand::RequestProductionLicense { owner, seller: CountryId(seller), source, cost_factor } => {
            crate::sim::licenses::license_versions::request_named_production_license(
                w,
                *owner,
                CountryId(*seller),
                source.clone(),
                *cost_factor,
            )?;
        }
        DiplomacyCommand::ReplyProductionLicense { owner, request, accept } => {
            crate::sim::license_imports::reply_named_production_license(w, *owner, *request, *accept)?;
        }
        DiplomacyCommand::CancelNamedProductionLicense { owner, license } => {
            crate::sim::licenses::license_versions::cancel_named_production_license(w, aoww_types::CountryId((*owner).raw()), *license)?;
        }
        DiplomacyCommand::CancelProductionLicense { owner, licensor, licensee, equipment } => {
            try_cancel_license(w, *owner, *licensor, *licensee, equipment)?;
        }
        DiplomacyCommand::BreakNonAggression { .. }
        | DiplomacyCommand::ReleaseCountry { .. }
        | DiplomacyCommand::ChangeSubjectAutonomy { .. }
        | DiplomacyCommand::ReinstateExile { .. }
        | DiplomacyCommand::EquipExile { .. }
        | DiplomacyCommand::RecallAttache { .. }
        | DiplomacyCommand::Embargo { .. }
        | DiplomacyCommand::ImproveRelations { .. } => {
            apply_statecraft_reporting(w, &Command::Diplomacy(cmd.clone()))?;
        }
    }
    Ok(())
}
