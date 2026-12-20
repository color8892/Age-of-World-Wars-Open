//! Integration coverage for ordinary command receipts on the simulation thread.
use super::*;
use crate::sim::CountryId;
use crate::sim::{Command, OperationsCommand, WarMode};

fn runner(world: World) -> SimRunner {
    SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap())
}

fn wait(runner: &SimRunner, ticket: u64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let p = runner.published.lock().unwrap();
        assert!(p.failure.is_none(), "runner failed: {:?}", p.failure);
        if p.completed_ticket >= ticket {
            return;
        }
        drop(p);
        assert!(Instant::now() < deadline, "runner did not publish ticket {ticket}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn visibility(enabled: bool) -> Command {
    Command::Operations(OperationsCommand::SetAlliedPlansVisible { owner: CountryId(0), enabled })
}

fn invalid_recruitment() -> Command {
    Command::Operations(OperationsCommand::RecruitScientist { owner: CountryId(0), specialization: u8::MAX })
}

// Holding the queue lock prevents the simulation thread from splitting the batch.
fn enqueue_batch(runner: &SimRunner, commands: Vec<Command>) -> Vec<u64> {
    let mut pending = runner.commands.lock().unwrap();
    let player = u16::try_from(runner.player.load(Ordering::Relaxed)).ok();
    commands
        .into_iter()
        .map(|command| {
            let ticket = runner.next_ticket.fetch_add(1, Ordering::Relaxed) + 1;
            pending.push(Input::Command(CommandOrigin { ticket, player }, command));
            ticket
        })
        .collect()
}

#[test]
fn mixed_batch_receipts_identify_rejection_and_later_success() {
    let (world, _) = crate::testkit::world(WarMode::None);
    let initial = aoww_core::sim::intelligence_coordination::allied_plans_visible(&world, CountryId(0));
    let runner = runner(world);
    runner.player.store(0, Ordering::Relaxed);
    let revision = runner.published.lock().unwrap().player_revision;
    let expected_context = invalid_recruitment().failure_context();
    let tickets = enqueue_batch(&runner, vec![visibility(!initial), invalid_recruitment(), visibility(initial)]);
    wait(&runner, runner.barrier());
    let p = runner.published.lock().unwrap();
    assert_eq!(p.command_receipts.len(), 3);
    for (index, receipt) in p.command_receipts.iter().enumerate() {
        assert_eq!((receipt.ticket, receipt.index, receipt.player), (tickets[index], index, Some(0)));
        assert_eq!(receipt.rejection.is_some(), index == 1);
    }
    let rejection = p.command_receipts[1].rejection.as_ref().unwrap();
    assert_eq!(rejection.context, expected_context);
    assert!(rejection.context.contains("owner: 0"));
    assert!(rejection.context.contains("specialization: 255"));
    let reason = rejection.reason.to_string();
    assert!(reason.contains("unknown specialization"), "{reason}");
    assert!(reason.contains("owner 0"), "{reason}");
    assert_eq!(p.command_failures, vec![p.command_receipts[1].clone()]);
    assert_eq!(
        aoww_core::sim::intelligence_coordination::allied_plans_visible(&p.world, CountryId(0)),
        initial,
        "command after rejection must run"
    );
    assert_eq!(p.player_revision, revision + 1);
}

#[test]
fn successful_traffic_does_not_evict_unconsumed_failure() {
    let (world, _) = crate::testkit::world(WarMode::None);
    let initial = aoww_core::sim::intelligence_coordination::allied_plans_visible(&world, CountryId(0));
    let runner = runner(world);
    runner.player.store(0, Ordering::Relaxed);
    let rejected = runner.command_with_ticket(invalid_recruitment());
    wait(&runner, runner.barrier());
    for i in 0..40 {
        runner.command_with_ticket(visibility(if i % 2 == 0 { !initial } else { initial }));
    }
    wait(&runner, runner.barrier());
    let p = runner.published.lock().unwrap();
    assert_eq!(p.command_receipts.len(), COMMAND_FEEDBACK_LIMIT);
    assert!(p.command_receipts.iter().all(|r| r.rejection.is_none()));
    assert_eq!(p.command_failures.len(), 1);
    assert_eq!(p.command_failures[0].ticket, rejected);
    assert!(p.command_failures[0].rejection.is_some());
}

#[test]
fn reset_and_load_clear_old_session_receipts() {
    let (world, _) = crate::testkit::world(WarMode::None);
    let path = crate::testkit::TempSave::new("runner-command-receipts");
    aoww_core::sim::save_state::save_to(&world, &path).unwrap();
    let runner = runner(world);
    runner.player.store(0, Ordering::Relaxed);
    for change in [Control::Reset, Control::Load(path.to_path_buf())] {
        let ticket = runner.command_with_ticket(invalid_recruitment());
        wait(&runner, runner.barrier());
        {
            let p = runner.published.lock().unwrap();
            assert!(p.command_receipts.iter().any(|r| r.ticket == ticket));
            assert!(p.command_failures.iter().any(|r| r.ticket == ticket));
        }
        runner.replace_world(change);
        wait(&runner, runner.barrier());
        let p = runner.published.lock().unwrap();
        assert!(p.command_receipts.is_empty());
        assert!(p.command_failures.is_empty());
    }
}
