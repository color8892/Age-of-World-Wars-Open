//! Applying queued commands to the world and recording what came of each.
use super::publish::record_step;
use super::{COMMAND_FEEDBACK_LIMIT, CommandOrigin, CommandReceipt, CommandRejection};
use crate::sim::CountryId;
use crate::sim::World;

pub(super) fn append_bounded<T>(queue: &mut Vec<T>, items: impl IntoIterator<Item = T>) {
    queue.extend(items);
    if queue.len() > COMMAND_FEEDBACK_LIMIT {
        queue.drain(..queue.len() - COMMAND_FEEDBACK_LIMIT);
    }
}

pub(super) fn record_command_result(
    origin: CommandOrigin,
    index: usize,
    command: &crate::sim::Command,
    result: Result<(), crate::sim::CommandError>,
    receipts: &mut Vec<CommandReceipt>,
    failures: &mut Vec<CommandReceipt>,
    notify: bool,
) {
    let rejection = result.err().map(|reason| {
        use crate::sim::{ArmyCommand, Command, EconomyCommand};
        let province = match command {
            Command::Army(ArmyCommand::Move { target, .. }) => Some(*target),
            Command::Economy(EconomyCommand::Build { province, .. } | EconomyCommand::QueueCatalogConstruction { province, .. })
                if *province != 0 =>
            {
                Some(*province)
            }
            _ => None,
        };
        CommandRejection { province, context: command.failure_context(), reason }
    });
    let receipt = CommandReceipt { ticket: origin.ticket, index, player: origin.player, rejection };
    if notify && let Some(rejection) = &receipt.rejection {
        eprintln!("command #{} batch[{}] refused: {}: {}", receipt.ticket, receipt.index, rejection.context, rejection.reason);
        append_bounded(failures, [receipt.clone()]);
    }
    append_bounded(receipts, [receipt]);
}

/// Preserve best-effort batch semantics and the existing single revision change.
/// Context strings are constructed only for failures; commands are never cloned.
pub(super) fn apply_gui_commands(
    world: &mut World,
    runtime: &mut crate::player::Runtime,
    commands: &mut Vec<crate::sim::Command>,
    origins: &mut Vec<CommandOrigin>,
    receipts: &mut Vec<CommandReceipt>,
    failures: &mut Vec<CommandReceipt>,
    recorder: &mut Option<crate::replay::Recorder>,
) -> u64 {
    if commands.is_empty() {
        return 0;
    }
    assert_eq!(commands.len(), origins.len());
    let queued = world.event_queue.events.len();
    let recorded = recorder.is_some().then(|| commands.clone());
    let outcome = aoww_core::sim::world_commands::apply_commands(world, commands);
    let indices: Vec<u32> = outcome.rejected.iter().map(|(at, _)| aoww_types::cast::to_u32(*at)).collect();
    let mut rejected = outcome.rejected.into_iter().peekable();
    let mut completed = 0;
    for (index, origin) in origins.drain(..).enumerate() {
        let result = match rejected.next_if(|(at, _)| *at == index) {
            Some((_, error)) => Err(error),
            None => Ok(()),
        };
        completed = completed.max(origin.ticket);
        if let Some(command) = commands.get(index) {
            record_command_result(origin, index, command, result, receipts, failures, true);
        }
    }
    runtime.changed(world);
    if let Some(recorded) = recorded {
        record_step(
            recorder,
            queued,
            || crate::replay::Input::Commands(recorded),
            crate::replay::Outcome::Rejected(indices),
            world,
            runtime,
        );
    }
    commands.clear();
    completed
}

pub(crate) fn reassert_player_control(world: &mut World, owner: u16) -> Result<(), String> {
    use crate::sim::{Command, CountryCommand};
    let commands = [
        Command::Country(CountryCommand::SetHumanCountry { owner: CountryId(owner) }),
        Command::Country(CountryCommand::ManualFocus { owner: CountryId(owner) }),
    ];
    let outcome = aoww_core::sim::world_commands::apply_commands_atomic(world, &commands);
    match outcome.rejected.into_iter().next() {
        Some((index, reason)) => {
            Err(format!("{}: {reason}", commands.get(index).map_or_else(|| "command".to_owned(), Command::failure_context)))
        }
        None => Ok(()),
    }
}
