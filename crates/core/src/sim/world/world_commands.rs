//! Command dispatch and country orders.
pub use super::cmd_country::check_conscription;
use super::{Command, CommandBatchOutcome, CommandError, ConscriptionLaw, CountryId, MANPOWER_PER_DIVISION, NONE, World, equipment_refit};
use crate::script::note_reward_failure;
use crate::sim::battle_plan::apply_battle_plan;
use crate::sim::cmd_air_navy::AirNavyBatchSync;
use crate::sim::cmd_air_navy::apply_air_navy;
use crate::sim::cmd_air_navy::apply_air_navy_in_batch;
use crate::sim::cmd_army::apply_army;
use crate::sim::cmd_country::apply_country;
use crate::sim::cmd_diplomacy::apply_diplomacy;
use crate::sim::cmd_economy::apply_economy;
use crate::sim::cmd_economy::try_apply_production_command;
use crate::sim::cmd_intelligence::apply_intelligence;
use crate::sim::equipment_inventory::named_equipment_kinds;
use crate::sim::exile_air::apply_exile_air;
use crate::sim::naval_invasion::apply_naval_invasion;
use crate::sim::operative_missions::apply_operative_mission;
use crate::sim::paradrop::apply_paradrop;
use crate::sim::peace::apply_peace;
use crate::sim::sea_refuel::apply_sea_refuel;
use crate::sim::state_recruitment::recruitment_source_signature;
use crate::sim::template_locks::template_locked;

// Historical rule-oracle fixtures intentionally exercise best-effort commands.
// Production consumers use the result-bearing dispatcher or batch API.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn apply(w: &mut World, cmd: &Command) {
    drop(apply_command(w, cmd));
}

/// Applies the player's commands and routes the ordered divisions at once,
/// so they start moving in the next hour rather than the next day.
pub fn apply_commands(w: &mut World, cmds: &[Command]) -> CommandBatchOutcome {
    let mut outcome = CommandBatchOutcome { attempted: cmds.len(), ..Default::default() };
    if let Err(error) = crate::ai_ready() {
        outcome.rejected = (0..cmds.len()).map(|i| (i, CommandError::Conflict(error))).collect();
        return outcome;
    }
    if cmds.is_empty() {
        return outcome;
    }
    let profiling = crate::sim::hot_profile::runtime_enabled();
    let t = profiling.then(|| crate::sim::hot_profile::named("apply_commands: signature before"));
    let recruitment_before = recruitment_source_signature(w);
    drop(t);
    let t = profiling.then(|| crate::sim::hot_profile::named("apply_commands: commands"));
    // What the batch's last air/naval reconciliations established (see `apply_air_navy_in_batch`).
    let mut air_navy = AirNavyBatchSync::default();
    for (index, c) in cmds.iter().enumerate() {
        let started = profiling.then(std::time::Instant::now);
        // `apply_command` routes an air/naval command straight to `apply_air_navy`; a command of
        // any other domain may write an input of either reconciliation.
        let result = match c {
            Command::AirNavy(command) => apply_air_navy_in_batch(w, command, &mut air_navy),
            _ => {
                air_navy = AirNavyBatchSync::default();
                apply_command(w, c)
            }
        };
        if let Err(error) = result {
            outcome.rejected.push((index, error));
        }
        if let Some(started) = started
            && started.elapsed() > std::time::Duration::from_millis(5)
        {
            let text = format!("{c:?}");
            eprintln!("slow command {:.1} ms: {}", started.elapsed().as_secs_f64() * 1e3, text.chars().take(110).collect::<String>());
        }
    }
    drop(t);
    let t = profiling.then(|| crate::sim::hot_profile::named("apply_commands: reconcile_after_commands"));
    reconcile_after_commands(w);
    drop(t);
    let t = profiling.then(|| crate::sim::hot_profile::named("apply_commands: signature after"));
    let changed = recruitment_source_signature(w) != recruitment_before;
    drop(t);
    if changed && let Err(reason) = crate::sim::state_recruitment::reconcile_state_recruitment(w) {
        note_reward_failure(w, CountryId(NONE), &reason);
    }
    outcome
}

/// All-or-nothing variant of [`apply_commands`]: the batch runs on a copy and the copy
/// replaces `w` only when every command was accepted. A rejection leaves `w` exactly as it
/// was, including anything the rejected command or the commands before it would have changed.
/// Costs one `World` clone per call, so it is meant for player batches, not per-hour AI traffic.
pub fn apply_commands_atomic(w: &mut World, cmds: &[Command]) -> CommandBatchOutcome {
    let mut trial = w.clone();
    let outcome = crate::sim::world_commands::apply_commands(&mut trial, cmds);
    if outcome.rejected.is_empty() {
        *w = trial;
    }
    outcome
}

/// Applies a command planned for the player, reporting the domain refusal.
/// Domain validators and the existing staged handlers retain their atomicity
/// rules; this does not turn legacy best-effort commands into transactions.
pub fn try_apply_command(w: &mut World, command: &Command) -> Result<(), CommandError> {
    crate::ai_ready().map_err(CommandError::Conflict)?;
    match command {
        Command::Economy(crate::sim::EconomyCommand::AddProductionLine { .. })
        | Command::Economy(crate::sim::EconomyCommand::SetProductionLine { .. }) => try_apply_production_command(w, command),
        Command::Economy(crate::sim::EconomyCommand::SetHubMotorization { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::CreateAgency { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::UpgradeAgency { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::Cipher { .. })
        | Command::Country(crate::sim::CountryCommand::SetAdvisor { .. }) => try_apply_administration_command(w, command),
        Command::Operations(crate::sim::OperationsCommand::SetSpymaster { .. })
        | Command::Operations(crate::sim::OperationsCommand::SetAgencyEmblem { .. })
        | Command::Operations(crate::sim::OperationsCommand::SetPlanSharing { .. })
        | Command::Operations(crate::sim::OperationsCommand::SetAlliedPlansVisible { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::RecruitOperative { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::RecruitCandidate { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::RetireOperative { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::OperativeEventChoice { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::PrepareCoordinatedStrike { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::CancelOperation { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyCreation { .. })
        | Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyUpgrade { .. }) => try_apply_intelligence_command(w, command),
        Command::Diplomacy(crate::sim::DiplomacyCommand::BreakNonAggression { .. })
        | Command::Diplomacy(crate::sim::DiplomacyCommand::ImproveRelations { .. })
        | Command::Diplomacy(crate::sim::DiplomacyCommand::Embargo { .. })
        | Command::Diplomacy(crate::sim::DiplomacyCommand::RecallAttache { .. })
        | Command::Diplomacy(crate::sim::DiplomacyCommand::ReleaseCountry { .. })
        | Command::Diplomacy(crate::sim::DiplomacyCommand::ChangeSubjectAutonomy { .. })
        | Command::Diplomacy(crate::sim::DiplomacyCommand::ReinstateExile { .. })
        | Command::Diplomacy(crate::sim::DiplomacyCommand::EquipExile { .. })
        | Command::Economy(crate::sim::EconomyCommand::SetMarketOffer { .. })
        | Command::Economy(crate::sim::EconomyCommand::SetMarketModelOffer { .. })
        | Command::Economy(crate::sim::EconomyCommand::BuyFromMarket { .. })
        | Command::Economy(crate::sim::EconomyCommand::BuyModelFromMarket { .. })
        | Command::Economy(crate::sim::EconomyCommand::CancelPurchase { .. })
        | Command::NavalInvasion(crate::sim::NavalInvasionCommand::CreateNavalInvasion { .. })
        | Command::NavalInvasion(crate::sim::NavalInvasionCommand::ExecuteNavalInvasion { .. })
        | Command::NavalInvasion(crate::sim::NavalInvasionCommand::CancelNavalInvasion { .. })
        | Command::Paradrop(crate::sim::ParadropCommand::CreateAirInvasion { .. })
        | Command::Paradrop(crate::sim::ParadropCommand::ExecuteAirInvasion { .. })
        | Command::Paradrop(crate::sim::ParadropCommand::CancelAirInvasion { .. })
        | Command::Paradrop(crate::sim::ParadropCommand::SetAirInvasionTransports { .. })
        | Command::Paradrop(crate::sim::ParadropCommand::Paradrop { .. })
        | Command::Country(crate::sim::CountryCommand::ScorchedEarth { .. })
        | Command::Operations(crate::sim::OperationsCommand::SetMilitarySpirit { .. })
        | Command::Country(crate::sim::CountryCommand::SetLaw { .. })
        | Command::Country(crate::sim::CountryCommand::TakeDecision { .. })
        | Command::Country(crate::sim::CountryCommand::CompleteMission { .. })
        | Command::Country(crate::sim::CountryCommand::TakeTargetedDecision { .. })
        | Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { .. })
        | Command::Country(crate::sim::CountryCommand::SetSubDoctrine { .. })
        | Command::Economy(crate::sim::EconomyCommand::AssignMio { .. })
        | Command::Country(crate::sim::CountryCommand::SetOccupationLaw { .. }) => try_apply_statecraft_command(w, command),
        _ => apply_checked_and_reconcile_atomic(w, command),
    }
}

/// Enact a conscription law, adjusting recruitable manpower based on controlled population.
pub(crate) fn set_conscription_law(w: &mut World, country: CountryId, new_law: ConscriptionLaw) -> bool {
    if country.index() >= w.st.n_countries {
        return false;
    }
    let Some(old_law) = w.pools.conscription_law.get(country.index()).copied() else {
        return false;
    };
    if old_law == new_law {
        return true;
    }
    if let Some(slot) = w.pools.conscription_law.get_mut(country.index()) {
        *slot = new_law;
    }
    if let Err(reason) = crate::sim::state_recruitment::reconcile_state_recruitment(w) {
        if let Some(slot) = w.pools.conscription_law.get_mut(country.index()) {
            *slot = old_law;
        }
        note_reward_failure(w, country, &reason);
        return false;
    }
    true
}

pub(super) fn cancel_training_at(w: &mut World, country: usize, index: usize) {
    let Some(t) = w.training_state.training.get(country).and_then(|q| q.get(index)).cloned() else { return };
    let Some(mut stock) = w.equipment.stockpiles.get(country).copied() else { return };
    let Some(mut captured) = w.equipment.captured.get(country).copied() else { return };
    let Some(mut named) = w.equipment.named_inventory.stock.get(country).cloned() else { return };
    let Some(mut foreign) = w.equipment.named_inventory.captured.get(country).cloned() else { return };
    let Some(designs) = w.equipment.equipment_designs.get(country) else { return };
    let mut lots = t.named_equipment.clone();
    if equipment_refit::refund(
        &mut stock,
        &mut captured,
        &mut named,
        &mut foreign,
        &named_equipment_kinds(w),
        designs,
        &mut lots,
        &t.equipment,
        &t.equipment,
    )
    .is_err()
    {
        return;
    }
    let mp = if t.started {
        w.training_state
            .templates
            .get(country)
            .and_then(|ts| ts.get(t.template_id as usize))
            .map_or(MANPOWER_PER_DIVISION, |template| template.manpower_cost_from(&w.st.unit_data))
    } else {
        0
    };
    // A colonial division gives back what the subject paid to the subject.
    let to_subject = t.colonial_from.map_or(0, |_| t.subject_manpower.min(mp));
    let Some(owner_pool) =
        (if t.veteran_manpower { w.people.exile.veteran_manpower.get(country).copied() } else { w.pools.manpower.get(country).copied() })
    else {
        return;
    };
    let Some(manpower) = owner_pool.checked_add(mp - to_subject) else { return };
    let subject_refund = if let Some(subject) = t.colonial_from.filter(|_| to_subject > 0) {
        let Some(current) = w.pools.manpower.get(subject as usize) else { return };
        let Some(refunded) = current.checked_add(to_subject) else { return };
        Some((subject as usize, refunded))
    } else {
        None
    };
    if let Some(slot) = w.equipment.stockpiles.get_mut(country) {
        *slot = stock;
    }
    if let Some(slot) = w.equipment.captured.get_mut(country) {
        *slot = captured;
    }
    if let Some(slot) = w.equipment.named_inventory.stock.get_mut(country) {
        *slot = named;
    }
    if let Some(slot) = w.equipment.named_inventory.captured.get_mut(country) {
        *slot = foreign;
    }
    if let Some((subject, refunded)) = subject_refund
        && let Some(slot) = w.pools.manpower.get_mut(subject)
    {
        *slot = refunded;
    }
    if t.veteran_manpower {
        if let Some(slot) = w.people.exile.veteran_manpower.get_mut(country) {
            *slot = manpower;
        }
    } else if let Some(slot) = w.pools.manpower.get_mut(country) {
        *slot = manpower;
    }
    if let Some(q) = w.training_state.training.get_mut(country) {
        q.remove(index);
    }
}

/// Applies a player command (see `Command`), routed by domain to `sim/cmd_*.rs`.
/// The match has no wildcard, so a new command must be routed here.
pub(super) fn apply_command(w: &mut World, cmd: &Command) -> Result<(), CommandError> {
    // Templates a script locked refuse the player's edits and deletion.
    if let Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index, .. })
    | Command::Army(crate::sim::ArmyCommand::DeleteTemplate { owner: CountryId(owner), index }) = cmd
        && template_locked(w, CountryId(*owner), *index)
    {
        return Err(CommandError::Conflict("template is locked"));
    }
    match cmd {
        Command::SeaRefuel(command) => apply_sea_refuel(w, command)?,
        Command::Country(command) => apply_country(w, command)?,
        Command::Economy(command) => apply_economy(w, command)?,
        Command::Army(command) => apply_army(w, command)?,
        Command::NavalInvasion(command) => apply_naval_invasion(w, command)?,
        Command::AirNavy(command) => apply_air_navy(w, command)?,
        Command::Paradrop(command) => apply_paradrop(w, command)?,
        Command::BattlePlan(command) => apply_battle_plan(w, command)?,
        Command::Peace(command) => apply_peace(w, command)?,
        Command::ExileAir(command) => apply_exile_air(w, command)?,
        Command::Diplomacy(command) => apply_diplomacy(w, command)?,
        Command::Intelligence(command) => apply_intelligence(w, command)?,
        Command::OperativeMission(command) => apply_operative_mission(w, command)?,
        Command::Operations(command) => apply_operations(w, command)?,
    }
    Ok(())
}

// Applies one operations command (intelligence, special projects, raids, missiles, army HQ, theaters, volunteers).

#[path = "world_commands/operations.rs"]
mod operations;
#[path = "world_commands/statecraft.rs"]
mod statecraft;
use operations::apply_operations;
pub use operations::division_accepts_order;
pub(crate) use operations::{for_divisions, order_divisions};
pub(crate) use statecraft::*;

/// that failed half way cannot leave a partial change behind. A World clone is about 3 ms
/// (`aoww bench --fork`), small next to a human-rate command.
fn apply_checked_and_reconcile_atomic(w: &mut World, command: &Command) -> Result<(), CommandError> {
    let backup = w.clone();
    let result = apply_checked_and_reconcile(w, command);
    if result.is_err() {
        *w = backup;
    }
    result
}

pub(super) fn apply_checked_and_reconcile(w: &mut World, command: &Command) -> Result<(), CommandError> {
    let recruitment_before = recruitment_source_signature(w);
    apply_command(w, command)?;
    reconcile_after_commands(w);
    if recruitment_source_signature(w) != recruitment_before
        && let Err(reason) = crate::sim::state_recruitment::reconcile_state_recruitment(w)
    {
        note_reward_failure(w, CountryId(NONE), &reason);
    }
    Ok(())
}
