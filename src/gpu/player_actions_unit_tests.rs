use super::super::app_session::dispatch_next_player_ui_action;
use super::*;
use crate::runner::SimRunner;
use crate::sim::CountryId;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn queue_runner() -> SimRunner {
    let mut world = crate::testkit::mio_management_world();
    let outcome = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(0) }),
            crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) }),
        ],
    );
    assert!(outcome.rejected.is_empty());
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    runner.player.store(0, Ordering::Relaxed);
    wait_for_ticket(&runner, runner.barrier());
    runner
}

fn wait_for_ticket(runner: &SimRunner, ticket: u64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let published = runner.published.lock().unwrap();
        assert!(published.failure.is_none(), "runner failed: {:?}", published.failure);
        if published.completed_ticket >= ticket {
            return;
        }
        drop(published);
        assert!(Instant::now() < deadline, "queued GUI action did not publish its ticket");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn generic_gui_queue_preserves_paid_receipt_without_publishing_a_generic_notice() {
    let runner = queue_runner();
    let revision = runner.published.lock().unwrap().player_revision;
    let mut actions = PlayerActions::default();
    actions.enqueue(Action::MioPolicy { organization: "player_mio".into(), policy: Some("first".into()) });
    let ticket = dispatch_next_player_ui_action(&runner, 0, &mut actions, revision).unwrap();
    wait_for_ticket(&runner, ticket);
    let published = runner.published.lock().unwrap();
    let receipt = actions.poll(published.player_revision).unwrap().unwrap();
    assert_eq!(receipt["accepted"], true);
    assert_eq!(receipt["player_revision"], published.player_revision);
    assert!(published.player_revision > revision);
    assert_eq!(published.world.politics.political_power[0], 4000, "one authoritative policy charge");
    assert_eq!(published.world.session.player_command_journal.receipts.len(), 1);
    let saved = published.world.session.player_command_journal.receipt(receipt["command_id"].as_str().unwrap()).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&saved.response).unwrap(), receipt);
    assert!(published.player_notices.is_empty(), "the local poll owns this notice");
    assert!(!actions.busy());
    drop(published);
    // Later frames/publications cannot reveal a delayed second notice.
    for _ in 0..2 {
        wait_for_ticket(&runner, runner.barrier());
        let published = runner.published.lock().unwrap();
        assert!(published.player_notices.is_empty());
        assert!(actions.poll(published.player_revision).is_none());
        assert_eq!(published.world.politics.political_power[0], 4000);
        assert_eq!(published.world.session.player_command_journal.receipts.len(), 1);
    }
}

#[test]
fn generic_gui_queue_returns_domain_and_role_refusals_without_mutation_or_generic_notice() {
    for owner in [0, 1] {
        let runner = queue_runner();
        let published = runner.published.lock().unwrap();
        let revision = published.player_revision;
        let before = crate::testkit::world_bytes(&published.world);
        let expected = if owner == 0 {
            crate::query::economy_ui::mio_policy_command(&crate::query::RULES, &published.world, 0, "missing_mio", Some("first"))
                .unwrap_err()
        } else {
            "player action requires the active, paused country".into()
        };
        drop(published);
        let mut actions = PlayerActions::default();
        actions.enqueue(Action::MioPolicy { organization: "missing_mio".into(), policy: Some("first".into()) });
        let ticket = dispatch_next_player_ui_action(&runner, owner, &mut actions, revision).unwrap();
        wait_for_ticket(&runner, ticket);
        let published = runner.published.lock().unwrap();
        assert_eq!(actions.poll(published.player_revision).unwrap().unwrap_err(), expected);
        assert_eq!(published.player_revision, revision);
        assert_eq!(crate::testkit::world_bytes(&published.world), before);
        assert!(published.world.session.player_command_journal.receipts.is_empty());
        assert!(published.player_notices.is_empty());
        assert_eq!(runner.player.load(Ordering::Relaxed), 0, "refusal cannot change the active player");
        assert!(!actions.busy(), "the queue consumes the authoritative refusal");
    }
}

#[test]
fn player_ui_queue_waits_for_published_revision_and_stops_after_refusal() {
    let mut state = PlayerActions::default();
    state.enqueue(Action::BattlePlanDelete { plan_id: 1 });
    state.enqueue(Action::BattlePlanDelete { plan_id: 2 });
    assert_eq!(state.next(7).unwrap().player_revision, 7);
    let (send, reply) = std::sync::mpsc::channel();
    state.pending = Some(reply);
    assert!(state.next(7).is_none());
    send.send(Ok(serde_json::json!({"player_revision":8}))).unwrap();
    assert!(state.poll(7).unwrap().is_ok());
    assert!(state.next(7).is_none());
    state.poll(8);
    assert_eq!(state.next(8).unwrap().player_revision, 8);
    let (send, reply) = std::sync::mpsc::channel();
    state.pending = Some(reply);
    state.enqueue(Action::BattlePlanDelete { plan_id: 3 });
    send.send(Err("stale plan".into())).unwrap();
    assert!(state.poll(8).unwrap().is_err());
    assert!(!state.busy());
    assert!(state.next(8).is_none());
}
