//! Preflight checks that need only world state or a previously projected choice.
use crate::view::state_details::{OccupationOptions, StateLiveDetails};
use aoww_commands::Command;
use aoww_types::CountryId;
use aoww_world::World;

/// Explicit project extension; never chooses a priority on the player's behalf.
pub fn energy_priority_command(w: &World, owner: u16, mode: &str, ranks: Option<[u8; 3]>) -> Result<Command, String> {
    if owner as usize >= w.st.n_countries {
        return Err("invalid energy policy owner".into());
    }
    let priorities = match (mode, ranks) {
        ("common_coverage", None) => None,
        ("project_priority_v1", Some(r)) if r.iter().all(|&rank| rank <= 2) => Some(r),
        _ => {
            return Err(
                "select common_coverage without ranks or explicit project_priority_v1 with civilian/military/dockyard ranks 0..2".into()
            );
        }
    };
    Ok(Command::Operations(aoww_commands::OperationsCommand::SetEnergyPriorities { owner: CountryId(owner), priorities }))
}

pub fn cancel_raid_command(w: &World, owner: u16, id: u32) -> Result<Command, String> {
    if !w.war.conflicts.active_raids.iter().any(|r| r.id == id && r.actor == owner && r.launched.is_none()) {
        return Err("only an owned preparing raid can be cancelled".into());
    }
    Ok(Command::Operations(aoww_commands::OperationsCommand::CancelRaid { owner: CountryId(owner), id }))
}

pub fn cancel_special_project_command(w: &World, owner: u16, facility: u32) -> Result<Command, String> {
    if w.alive.get(owner as usize) != Some(&true) {
        return Err("invalid or inactive owner".into());
    }
    let f = w
        .strategic
        .special_projects
        .sp_facilities
        .iter()
        .find(|f| {
            f.province == facility && f.country == owner && w.controller.get(f.province as usize) == Some(&aoww_types::CountryId(owner))
        })
        .ok_or("not your facility")?;
    if f.project.is_none() {
        return Err("facility has no active project".into());
    }
    Ok(Command::Operations(aoww_commands::OperationsCommand::CancelSpecialProject { owner: CountryId(owner), facility }))
}

pub fn state_repair_command(view: &StateLiveDetails, owner: u16) -> Option<Command> {
    (view.state_controlled && view.repair_error.is_none())
        .then_some(Command::Economy(aoww_commands::EconomyCommand::QueueStateRepairs { owner: CountryId(owner), state: view.state }))
}

pub fn law_command(view: &OccupationOptions, owner: u16, index: u16) -> Option<Command> {
    view.laws.iter().any(|l| l.index == index && l.error.is_none()).then_some(Command::Country(
        aoww_commands::CountryCommand::SetOccupationLaw { owner: CountryId(owner), target: view.target, law: index },
    ))
}

pub fn garrison_command(view: &OccupationOptions, owner: u16, index: u8) -> Option<Command> {
    let choice = view.templates.iter().find(|t| t.index == index && t.error.is_none())?;
    Some(Command::Army(aoww_commands::ArmyCommand::SetGarrisonTemplate { owner: CountryId(owner), template: choice.index }))
}

/// Select the unchanged guarantee command and its notification state from live rules.
pub fn guarantee_command(w: &World, owner: u16, target: u16) -> Option<(Command, bool)> {
    let enabled = !w.diplomacy.guarantees.get(owner as usize).is_some_and(|g| g.contains(&target));
    (!enabled || w.politics.political_power.get(owner as usize).copied().unwrap_or(0) >= 2_500).then_some((
        Command::Diplomacy(aoww_commands::DiplomacyCommand::SetGuarantee { owner: CountryId(owner), target, enabled }),
        enabled,
    ))
}

pub fn diplomatic_response_command(w: &World, owner: u16, target: u16, accept: bool) -> Option<Command> {
    w.diplomacy.pending_diplomacy.iter().find(|r| r.to == owner && r.from == target).map(|request| {
        Command::Diplomacy(aoww_commands::DiplomacyCommand::RespondDiplomaticRequest {
            owner: CountryId(owner),
            from: target,
            kind: request.kind,
            accept,
        })
    })
}

#[cfg(test)]
#[path = "preflight_tests.rs"]
mod tests;
