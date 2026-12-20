use super::*;

#[test]
fn refused_move_keeps_target_even_if_division_list_truncates_the_notice() {
    use crate::sim::{ArmyCommand, Command, CommandError};
    let cmd = Command::Army(ArmyCommand::Move { owner: CountryId(0), divisions: vec![1; 200], target: 42 });
    let mut failures = Vec::new();
    record_command_result(
        CommandOrigin { ticket: 1, player: Some(0) },
        0,
        &cmd,
        Err(CommandError::io("refused")),
        &mut Vec::new(),
        &mut failures,
        true,
    );
    assert_eq!(failures.first().unwrap().rejection.as_ref().unwrap().province, Some(42));
}

/// A simulation-thread panic is published once, closes the input queue and
/// disconnects pending and later reply channels instead of hanging them.
#[test]
fn simulation_panic_is_published_and_closes_the_input_queue() {
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let runner = SimRunner::start(world, pool);
    let version = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).version;
    runner.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(Input::TestPanic);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(reason) = &p.failure {
            assert_eq!(reason, "injected runner panic");
            assert!(p.version > version, "the failure is published as a new version");
            break;
        }
        drop(p);
        assert!(Instant::now() < deadline, "the runner panic was not published");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(runner.paused.load(Ordering::Relaxed));
    let (_, rx) = runner.player_file(0, crate::player::FileRequest { player_revision: 0, path: std::path::PathBuf::new() }, false);
    assert!(matches!(rx.recv_timeout(Duration::from_secs(1)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)));
    runner.command(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(0), wing_id: u32::MAX }));
    runner.barrier();
    assert!(runner.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty(), "a stopped runner queues nothing");
}

/// At the uncapped speed some days are not published; pausing must still
/// leave the last simulated day published, and the copy must agree with
/// its own date.
#[test]
fn pausing_at_full_speed_publishes_the_last_day() {
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let runner = SimRunner::start(world, pool);
    runner.speed.store(5, Ordering::Relaxed);
    runner.paused.store(false, Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(10);
    while runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.day <= 10 {
        assert!(Instant::now() < deadline, "full-speed runner did not publish eleven days");
        std::thread::sleep(Duration::from_millis(5));
    }
    runner.paused.store(true, Ordering::Relaxed);
    wait_ticket(&runner, runner.barrier());
    let first = {
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (p.world.day, aoww_core::sim::world_day::date(&p.world), p.date, p.version)
    };
    assert!(first.0 > 10, "the sim ran at full speed: day {}", first.0);
    assert_eq!(first.1, first.2, "the published copy and date agree");
    std::thread::sleep(Duration::from_millis(200));
    let second = {
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (p.world.day, aoww_core::sim::world_day::date(&p.world), p.date, p.version)
    };
    assert_eq!(first, second, "nothing changes once paused and published");
    // A command that changes nothing still publishes the simulation's own
    // world: it must be the day the pause published.
    runner.command(crate::sim::Command::AirNavy(crate::sim::AirNavyCommand::DisbandAirWing { owner: CountryId(0), wing_id: u32::MAX }));
    wait_ticket(&runner, runner.barrier());
    let truth = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.day;
    assert_eq!(first.0, truth, "the paused publication is the last simulated day");
}
fn wait_ticket(runner: &SimRunner, ticket: u64) {
    let started = Instant::now();
    while runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).completed_ticket < ticket {
        assert!(started.elapsed() < Duration::from_secs(10), "ordered barrier timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn desktop_barriers_follow_steps_save_load_and_reset() {
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let mut restored = world.clone();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let runner = SimRunner::start(world, pool);
    let path = std::env::temp_dir().join(format!(
        "aoww-ordered-{}-{}.aoww",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    runner.advance_paused(3);
    runner.command(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame { path: path.display().to_string() }));
    wait_ticket(&runner, runner.barrier());
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(restored.day, 3, "save follows the requested simulation days");
    assert_eq!(
        aoww_core::sim::world_day::checksum(&runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world),
        aoww_core::sim::world_day::checksum(&restored)
    );
    runner.replace_world(Control::Reset);
    wait_ticket(&runner, runner.barrier());
    assert_eq!(runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.day, 0);
    runner.replace_world(Control::Load(path.clone()));
    wait_ticket(&runner, runner.barrier());
    assert_eq!(
        runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.day,
        3,
        "load is acknowledged before returning"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failed_load_is_acknowledged_without_changing_world() {
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let runner = SimRunner::start(world, pool);
    wait_ticket(&runner, runner.advance_paused(1));
    let before = aoww_core::sim::world_day::checksum(&runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world);
    runner.replace_world(Control::Load(std::env::temp_dir().join("aoww-nonexistent-automation-save")));
    wait_ticket(&runner, runner.barrier());
    let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(aoww_core::sim::world_day::checksum(&p.world), before);
    assert_eq!(p.world.day, 1);
    assert!(p.file_feedback.iter().any(|f| matches!(f, FileFeedback::LoadFailed(_))));
}

fn player_runner() -> SimRunner {
    let (mut world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(0) }),
            crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) }),
        ],
    );
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    runner.player.store(0, Ordering::Relaxed);
    runner
}
fn player_request(id: &str, revision: u64) -> crate::player::ActionRequest {
    crate::player::ActionRequest { command_id: id.into(), player_revision: revision, action: crate::player::Action::Advance { days: 1 } }
}

#[test]
fn timed_days_reuse_the_live_world_and_match_staged_days() {
    let (mut live, _) = crate::testkit::world(crate::sim::WarMode::None);
    let mut staged = live.clone();
    let address = std::ptr::from_ref(&live);
    for _ in 0..3 {
        let progress = crate::player::Runtime::advance_timed_day(
            &mut live,
            Some(0),
            &|current, _| {
                assert!(std::ptr::eq(current, address), "a published day must run on the private world");
                false
            },
            Some(|| -> World { panic!("successful day requested a rollback copy") }),
        )
        .unwrap();
        let expected = crate::player::advance_days_atomically(&mut staged, Some(0), 1, &|_, _| false).unwrap();
        assert_eq!(progress.advanced, 1);
        assert_eq!(progress.stop_reason, expected.stop_reason);
        assert_eq!(crate::testkit::world_bytes(&live), crate::testkit::world_bytes(&staged));
    }
}

#[test]
fn rollback_keeps_startup_news_but_never_redelivers_published_news() {
    let (mut world, _) = crate::testkit::world(crate::sim::WarMode::None);
    world.event_queue.events = vec![crate::country_ai::Event::War { attacker: 0, defender: 1, day: 0 }];
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    assert_eq!(restore_published(&runner.published, 1).event_queue.events.len(), 1);
    wait_ticket(&runner, runner.barrier());
    let previous = {
        let mut p = runner.published.lock().unwrap();
        assert_eq!(std::mem::take(&mut p.events).len(), 1);
        Arc::clone(&p.world)
    };
    assert!(restore_published(&runner.published, 0).event_queue.events.is_empty());
    wait_ticket(&runner, runner.advance_paused(1));
    assert_eq!(previous.day, 0);
    assert_eq!(previous.event_queue.events.len(), 1, "held reader keeps the original publication");
    let p = runner.published.lock().unwrap();
    assert_eq!(p.world.day, 1);
    assert_eq!(p.date, aoww_core::sim::world_day::date(&p.world));
    assert_eq!(p.player_revision, p.world.session.player_command_journal.revision);
}

#[test]
fn runner_midday_energy_error_rejects_paused_and_timed_advance_atomically() {
    for timed in [false, true] {
        let (mut world, _) = crate::testkit::coastal_world(crate::sim::WarMode::None);
        let state =
            (0..crate::testkit::state_count(&world)).find(|&s| aoww_core::sim::world_map_state::state_holder(&world, s) == 0).unwrap();
        crate::testkit::set_state_factories(&mut world, state, 1, 0, 0);
        let script = |text: &str| crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default());
        let modifier = "runner_late_energy";
        let effect = script(&format!("{} = {{ add_dynamic_modifier = {modifier} }}", crate::testkit::state_id(&world, state)));
        let data = Arc::make_mut(&mut Arc::make_mut(&mut world.st).decision_data);
        let category = data.categories.len() as u16;
        data.categories.push(crate::decisions::Category { id: "runner_energy_category".into(), ..Default::default() });
        data.decisions.push(crate::decisions::Decision {
            id: "runner_energy_expiry".into(),
            category,
            remove_effect: Some(effect),
            ..Default::default()
        });
        let decision = world.st.decision_data.decisions.len() as u16 - 1;
        world.statecraft.decisions.decisions_active[0].push((decision, world.day));
        Arc::make_mut(&mut Arc::make_mut(&mut world.st).intel_data)
            .visibility
            .dynamic_modifiers
            .insert(modifier.into(), script("enable = { always = yes } local_factory_energy_consumption = missing_energy"));
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut world,
            &[
                crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(0) }),
                crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) }),
            ],
        );
        if timed {
            // An uncapped day can start from a newer state than any reader
            // has seen. The staging fallback must preserve that exact state.
            let before = crate::testkit::world_bytes(&world);
            let result = crate::player::Runtime::advance_timed_day(&mut world, Some(0), &|_, _| false, None::<fn() -> World>);
            assert!(result.is_err_and(|error| error.contains(modifier)));
            assert_eq!(crate::testkit::world_bytes(&world), before);
        }
        let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
        runner.player.store(0, Ordering::Relaxed);
        wait_ticket(&runner, runner.barrier());
        let (before, revision, version) = {
            let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (crate::testkit::world_bytes(&p.world), p.player_revision, p.version)
        };
        if timed {
            runner.paused.store(false, Ordering::Relaxed);
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if runner
                    .published
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .player_notices
                    .iter()
                    .any(|(_, e)| e.contains(modifier))
                {
                    break;
                }
                assert!(Instant::now() < deadline, "timed Advance must pause and publish the input error");
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(runner.paused.load(Ordering::Relaxed));
            assert!(
                runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).version > version,
                "timed error publishes its own wakeup"
            );
        } else {
            wait_ticket(&runner, runner.advance_paused(1));
        }
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(p.player_notices.iter().any(|(_, e)| e.contains(modifier)));
        assert_eq!(crate::testkit::world_bytes(&p.world), before, "timed={timed}");
        assert_eq!(p.player_revision, revision);
        assert_eq!(p.world.day, 0);
    }
}

#[test]
fn player_revision_ignores_queries_but_serializes_competing_mutations() {
    let runner = player_runner();
    wait_ticket(&runner, runner.barrier());
    let revision = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).player_revision;
    wait_ticket(&runner, runner.barrier());
    assert_eq!(runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).player_revision, revision);
    let (first, reply1) = runner.player_action(0, player_request("first", revision));
    let (second, reply2) = runner.player_action(0, player_request("second", revision));
    assert!(reply1.recv_timeout(Duration::from_secs(10)).unwrap().is_ok());
    assert!(reply2.recv_timeout(Duration::from_secs(10)).unwrap().unwrap_err().contains("stale"));
    wait_ticket(&runner, first.max(second));
    let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(p.world.day, 1);
    assert_eq!(p.player_revision, revision + 1);
}
#[test]
fn queued_gui_command_invalidates_a_previous_player_observation() {
    let runner = player_runner();
    wait_ticket(&runner, runner.barrier());
    let revision = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).player_revision;
    runner.command(crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) }));
    let (ticket, reply) = runner.player_action(0, player_request("old", revision));
    assert!(reply.recv_timeout(Duration::from_secs(10)).unwrap().unwrap_err().contains("stale"));
    wait_ticket(&runner, ticket);
    assert_eq!(runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.day, 0);
}
#[test]
fn player_checkpoint_load_is_transactional_and_reasserts_selected_country() {
    let runner = player_runner();
    wait_ticket(&runner, runner.barrier());
    let path = std::env::temp_dir().join(format!("aoww-player-save-{}.aoww", std::process::id()));
    let revision = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).player_revision;
    let (_, reply) = runner.player_file(0, crate::player::FileRequest { path: path.clone(), player_revision: revision }, false);
    reply.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    let (ticket, reply) = runner.player_action(0, player_request("advance", revision));
    reply.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    wait_ticket(&runner, ticket);
    let revision = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).player_revision;
    let (ticket, reply) = runner.player_file(0, crate::player::FileRequest { path: path.clone(), player_revision: revision }, true);
    reply.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    wait_ticket(&runner, ticket);
    let (revision, checksum) = {
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(p.world.day, 0);
        assert_eq!(p.world.session.human_country, Some(0));
        (p.player_revision, aoww_core::sim::world_day::checksum(&p.world))
    };
    std::fs::write(&path, b"broken").unwrap();
    let (ticket, reply) = runner.player_file(0, crate::player::FileRequest { path: path.clone(), player_revision: revision }, true);
    assert!(reply.recv_timeout(Duration::from_secs(10)).unwrap().is_err());
    wait_ticket(&runner, ticket);
    let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(aoww_core::sim::world_day::checksum(&p.world), checksum);
    assert_eq!(p.player_revision, revision);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn legacy_gui_load_keeps_the_selected_player_for_semantic_actions() {
    let runner = player_runner();
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    assert_eq!(world.session.human_country, None);
    let path = crate::testkit::TempSave::new("player-legacy");
    aoww_core::sim::save_state::save_to(&world, &path).unwrap();
    runner.replace_world(Control::Load(path.to_path_buf()));
    wait_ticket(&runner, runner.barrier());
    let revision = {
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(p.world.session.human_country, Some(0));
        p.player_revision
    };
    let (ticket, reply) = runner.player_action(0, player_request("after-legacy-load", revision));
    assert!(reply.recv_timeout(Duration::from_secs(10)).unwrap().is_ok());
    wait_ticket(&runner, ticket);
    assert_eq!(runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.day, 1);
}

#[test]
fn popup_policy_request_receipt_survives_reset_and_does_not_advance_world() {
    fn temporary_fixtures() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("aoww-popup-policy-fixtures-{}", std::process::id()))
    }
    fn full(world: &World, label: &str) -> Vec<u8> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::var_os("AOWW_POPUP_POLICY_OUTPUT").map(std::path::PathBuf::from).unwrap_or_else(temporary_fixtures);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{label}-{}-{n}.aoww", std::process::id()));
        aoww_core::sim::save_state::save_to(world, &path).expect("complete current Header writer");
        crate::save::read(&path).unwrap()
    }
    fn same(actual: &World, expected: &World, label: &str) {
        assert_eq!(
            aoww_core::sim::world_day::checksum(actual),
            aoww_core::sim::world_day::checksum(expected),
            "{label}: complete state checksum"
        );
        assert!(
            crate::testkit::world_bytes(actual) == crate::testkit::world_bytes(expected),
            "{label}: complete persistent payload differs"
        );
        assert!(
            full(actual, &format!("{label}-actual")) == full(expected, &format!("{label}-expected")),
            "{label}: complete Header/state differs; raw files retained"
        );
    }
    fn reload(world: &World, label: &str) -> World {
        let bytes = full(world, label);
        let mut loaded = world.clone();
        crate::testkit::load_complete(&mut loaded, bytes.clone()).expect("actual complete Header reader");
        assert!(full(&loaded, &format!("{label}-loaded")) == bytes, "{label}: reader roundtrip bytes");
        assert_eq!(
            aoww_core::sim::world_day::checksum(&loaded),
            aoww_core::sim::world_day::checksum(world),
            "{label}: reader roundtrip checksum"
        );
        loaded
    }
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let initial_day = world.day;
    let initial_revision = world.session.player_command_journal.revision;
    let initial_floor = world.session.player_command_journal.replay_floor;
    let initial_receipts = serde_json::to_value(&world.session.player_command_journal.receipts).unwrap();
    assert_eq!(initial_revision, 0);
    assert_eq!(initial_floor, 0);
    assert!(world.session.player_command_journal.receipts.is_empty());
    let _initial_loaded = reload(&world, "initial");
    // Reset invalidates stale player observations even while paused. This is
    // the sole expected World change; PopupPause receipts belong to Published.
    let mut expected = world.clone();
    expected.session.player_command_journal.revision = initial_revision.checked_add(1).unwrap();
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    let ticket = runner.set_popup_pause(true);
    runner.replace_world(Control::Reset);
    wait_ticket(&runner, runner.barrier());
    assert_eq!(runner.popup_pause_receipt(), (ticket, true));
    assert!(runner.paused.load(Ordering::Relaxed));
    let reset_world = {
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(p.player_revision, initial_revision + 1);
        assert_eq!(p.world.session.player_command_journal.revision, initial_revision + 1);
        assert_eq!(p.world.session.player_command_journal.replay_floor, initial_floor);
        assert_eq!(serde_json::to_value(&p.world.session.player_command_journal.receipts).unwrap(), initial_receipts);
        assert_eq!(p.world.day, initial_day);
        (*p.world).clone()
    };
    same(&reset_world, &expected, "reset-only-exact-revision-change");
    let loaded = reload(&reset_world, "reset");
    let off = runner.set_popup_pause(false);
    wait_ticket(&runner, off);
    assert_eq!(runner.popup_pause_receipt(), (off, false));
    assert!(runner.paused.load(Ordering::Relaxed));
    same(&runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world, &expected, "popup-off-no-world-change");
    // The complete saved state must continue identically through the same
    // production runner, without borrowing its popup receipt or reset path.
    let control = SimRunner::start(loaded, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    wait_ticket(&runner, runner.advance_paused(1));
    wait_ticket(&control, control.advance_paused(1));
    let actual = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.clone();
    let continued = control.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.clone();
    assert_eq!(actual.day, initial_day + 1);
    assert_eq!(continued.day, initial_day + 1);
    assert_eq!(actual.session.player_command_journal.revision, initial_revision + 2);
    assert_eq!(actual.session.player_command_journal.replay_floor, initial_floor);
    assert_eq!(serde_json::to_value(&actual.session.player_command_journal.receipts).unwrap(), initial_receipts);
    same(&actual, &continued, "saved-continuation");
    let _continued_loaded = reload(&actual, "continued");
    assert_eq!(runner.popup_pause_receipt(), (off, false));
    if std::env::var_os("AOWW_POPUP_POLICY_OUTPUT").is_none() {
        std::fs::remove_dir_all(temporary_fixtures()).unwrap();
    }
}

#[test]
fn popup_policy_queued_advance_and_timed_run_pause_before_notification_can_be_skipped() {
    for advance in [true, false] {
        let (mut world, _) = crate::testkit::world(crate::sim::WarMode::None);
        world.event_queue.events.push(crate::country_ai::Event::War { attacker: 0, defender: 1, day: 0 });
        let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
        runner.player.store(0, Ordering::Relaxed);
        runner.speed.store(5, Ordering::Relaxed);
        let mut queue = runner.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        queue.push(Input::PopupPause(1, true));
        if advance {
            queue.push(Input::Advance(2, 8));
        } else {
            runner.paused.store(false, Ordering::Relaxed);
            queue.push(Input::Barrier(2));
        }
        drop(queue);
        wait_ticket(&runner, 2);
        assert_eq!(runner.popup_pause_receipt(), (1, true));
        assert!(runner.paused.load(Ordering::Relaxed));
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(p.world.day, 0);
        assert!(!p.events.is_empty());
    }
    let own = crate::country_ai::Event::Tech { country: 0, tech: 0, day: 0 };
    let foreign = crate::country_ai::Event::Tech { country: 1, tech: 0, day: 0 };
    assert!(popup_notification_visible(&own, 0));
    assert!(!popup_notification_visible(&foreign, 0));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native event catalog required; centralized validation")]
fn disabling_popup_pause_never_bypasses_pending_event_pause() {
    let (mut world, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("AOWW_REQUIRE_DATA: native events required");
    let player = data.tag("GER").unwrap();
    let event = world.st.events.index["germany.4"];
    world.event_queue.player_events[player as usize].push_back((event, player));
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    runner.player.store(player as u32, Ordering::Relaxed);
    let off = runner.set_popup_pause(false);
    wait_ticket(&runner, off);
    wait_ticket(&runner, runner.advance_paused(8));
    let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(p.world.day, 0);
    assert!(!p.world.event_queue.player_events[player as usize].is_empty());
    assert!(runner.paused.load(Ordering::Relaxed));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native first-day focus/news required; centralized validation")]
fn player_advance_stops_on_first_real_news_and_exact_retry_keeps_atomic_receipt() {
    let (native, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("native focus data required");
    let native_owner = data.tag("GER").unwrap();
    let tree = native.focus.tree[native_owner as usize].unwrap();
    // Keep the actual focus/day/news consumer while isolating unrelated
    // historical popup scripts from this deterministic first-day fixture.
    let (mut world, data) = crate::testkit::world(crate::sim::WarMode::None);
    let owner = data.tag("GER").unwrap();
    Arc::make_mut(&mut world.st).focus = native.st.focus.clone();
    world.focus.tree[owner as usize] = Some(tree);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) }),
            crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(owner) }),
        ],
    );
    let focus = &mut Arc::make_mut(&mut Arc::make_mut(&mut world.st).focus).trees[tree].focuses[0];
    focus.days = 1;
    focus.prerequisites.clear();
    focus.exclusive.clear();
    focus.available = None;
    focus.cancel = None;
    focus.bypass = None;
    focus.automatic_bypass = false;
    focus.reward = None;
    focus.effects.clear();
    focus.unsupported.clear();
    world.focus.manual.fill(true);
    world.focus.current[owner as usize] = Some((0, 0));
    world.focus.done[owner as usize] = vec![false; world.st.focus.trees[tree].focuses.len()];
    world.event_queue.events.clear();
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    runner.player.store(owner as u32, Ordering::Relaxed);
    let policy = runner.set_popup_pause(true);
    let revision = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).player_revision;
    let request = crate::player::ActionRequest {
        command_id: "r2-first-news".into(),
        player_revision: revision,
        action: crate::player::Action::Advance { days: 7 },
    };
    let (ticket, reply) = runner.player_action(owner, request.clone());
    let response = reply.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    wait_ticket(&runner, ticket);
    assert_eq!(runner.popup_pause_receipt(), (policy, true));
    assert_eq!(response["advanced"], 1);
    assert_eq!(response["stop_reason"], "notification");
    assert!(runner.paused.load(Ordering::Relaxed));
    {
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(p.world.day, 1);
        assert!(p.events.iter().any(|event| matches!(event,crate::country_ai::Event::Focus{country,..} if *country==owner)));
    }
    let off = runner.set_popup_pause(false);
    wait_ticket(&runner, off);
    let (retry, reply) = runner.player_action(owner, request);
    assert_eq!(reply.recv_timeout(Duration::from_secs(30)).unwrap().unwrap(), response);
    wait_ticket(&runner, retry);
    assert_eq!(runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner).world.day, 1);
}

#[test]
fn local_ui_player_action_suppresses_only_its_generic_notice_and_preserves_paid_receipts() {
    let mut seed = crate::testkit::mio_management_world();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut seed,
        &[
            crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(0) }),
            crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) }),
        ],
    );
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let out = std::env::temp_dir().join(format!("aoww-mio-notice-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&out).expect("fresh synthetic Header evidence");
    fn header(w: &World, path: &std::path::Path) -> Vec<u8> {
        aoww_core::sim::save_state::save_to(w, path).unwrap();
        crate::save::read(path).unwrap()
    }
    let request = crate::player::ActionRequest {
        command_id: "mio-origin-paid".into(),
        player_revision: seed.session.player_command_journal.revision,
        action: crate::player::Action::MioPolicy { organization: "player_mio".into(), policy: Some("first".into()) },
    };
    let mut expected = seed.clone();
    let mut runtime = crate::player::Runtime::from_world(&expected);
    let expected_receipt = runtime.execute(&mut expected, 0, &request).unwrap();
    assert_eq!(seed.politics.political_power[0], 5000);
    assert_eq!(expected.politics.political_power[0], 4000);
    let expected_header = header(&expected, &out.join("expected.aoww"));
    let mut observed = Vec::new();
    for local in [true, false] {
        let runner = SimRunner::start(seed.clone(), rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
        runner.player.store(0, Ordering::Relaxed);
        wait_ticket(&runner, runner.barrier());
        let (ticket, reply) = if local { runner.player_ui_action(0, request.clone()) } else { runner.player_action(0, request.clone()) };
        let receipt = reply.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        assert_eq!(receipt, expected_receipt);
        wait_ticket(&runner, ticket);
        let (actual, version) = {
            let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(p.player_notices.len(), usize::from(!local));
            if !local {
                let (kind, message) = &p.player_notices[0];
                assert_eq!(kind, "mio_policy");
                let action: serde_json::Value = serde_json::from_str(message).unwrap();
                let loc = crate::assets::loc::Loc { language: "english".into(), entries: Default::default() };
                assert!(!crate::player::describe_action(&action, &loc).trim().is_empty());
            }
            ((*p.world).clone(), p.version)
        };
        assert_eq!(actual.politics.political_power[0], 4000);
        let actual_header = header(&actual, &out.join(format!("actual-{local}.aoww")));
        assert!(actual_header == expected_header);
        let mut readback = seed.clone();
        crate::testkit::load_complete(&mut readback, actual_header.clone()).unwrap();
        assert!(header(&readback, &out.join(format!("reader-{local}.aoww"))) == actual_header);
        // Two later publications must never reveal a delayed local summary.
        let mut observed_version = version;
        for _ in 0..2 {
            wait_ticket(&runner, runner.barrier());
            let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            assert!(p.version > observed_version);
            observed_version = p.version;
            assert_eq!(p.player_notices.len(), usize::from(!local));
            assert_eq!(crate::testkit::world_bytes(&p.world), crate::testkit::world_bytes(&actual));
        }
        // Retry through the OTHER origin: one saved receipt, one charge.
        let (retry, reply) = if local { runner.player_action(0, request.clone()) } else { runner.player_ui_action(0, request.clone()) };
        assert_eq!(reply.recv_timeout(Duration::from_secs(10)).unwrap().unwrap(), receipt);
        wait_ticket(&runner, retry);
        {
            let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(p.world.politics.political_power[0], 4000);
            assert_eq!(p.world.session.player_command_journal.receipts.len(), 1);
            assert_eq!(p.player_notices.len(), usize::from(!local));
            assert_eq!(crate::testkit::world_bytes(&p.world), crate::testkit::world_bytes(&actual));
        }
        let failed = crate::player::ActionRequest {
            command_id: "mio-origin-failed".into(),
            player_revision: actual.session.player_command_journal.revision,
            action: crate::player::Action::MioPolicy { organization: "player_mio".into(), policy: Some("missing".into()) },
        };
        let (ticket, reply) = if local { runner.player_ui_action(0, failed) } else { runner.player_action(0, failed) };
        assert!(reply.recv_timeout(Duration::from_secs(10)).unwrap().is_err(), "origin must not drop error replies");
        wait_ticket(&runner, ticket);
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(p.player_notices.len(), usize::from(!local));
        assert_eq!(crate::testkit::world_bytes(&p.world), crate::testkit::world_bytes(&actual));
        observed.push(receipt);
    }
    assert_eq!(observed[0], observed[1]);
    std::fs::remove_dir_all(&out).unwrap();
}

#[cfg(windows)]
#[test]
fn desktop_autosave_recovers_from_locked_primary_and_backup() {
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;
    const CHILD: &str = "AOWW_ISOLATED_ROTATION_TEST";
    let Some(root) = std::env::var_os(CHILD) else {
        let root = std::env::temp_dir().join(format!(
            "aoww-rotation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .current_dir(&root)
            .env(CHILD, &root)
            .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
            .output()
            .unwrap();
        assert!(output.status.success() && root.join("passed").is_file(), "{output:?}");
        std::fs::remove_dir_all(root).unwrap();
        return;
    };
    let root = Path::new(&root);
    assert!(root.starts_with(std::env::temp_dir()));
    assert_eq!(root.canonicalize().unwrap(), std::env::current_dir().unwrap().canonicalize().unwrap());
    assert!(std::fs::read_dir(root).unwrap().next().is_none());
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let mut restored = world.clone();
    let runner = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    let primary = Path::new("autosave.aoww");
    let backup = Path::new("autosave.previous.aoww");
    let save = || {
        runner.command(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame { path: "autosave.aoww".into() }));
        wait_ticket(&runner, runner.barrier());
    };
    let lock = |p: &Path| std::fs::OpenOptions::new().read(true).share_mode(1).open(p).unwrap();
    save();
    wait_ticket(&runner, runner.advance_paused(1));
    save();
    let day0 = std::fs::read(backup).unwrap();
    let day1 = std::fs::read(primary).unwrap();
    assert_ne!(day0, day1);
    wait_ticket(&runner, runner.advance_paused(1));
    let guard = lock(primary);
    save();
    drop(guard);
    assert!(runner.published.lock().unwrap().file_feedback.iter().any(|f| matches!(f, FileFeedback::SaveFailed(_))));
    assert_eq!(std::fs::read(primary).unwrap(), day1);
    assert_eq!(std::fs::read(backup).unwrap(), day0);
    let guard = lock(backup);
    save();
    drop(guard);
    assert!(runner.published.lock().unwrap().file_feedback.iter().any(|f| matches!(f, FileFeedback::BackupWarning(_))));
    assert_eq!(std::fs::read(backup).unwrap(), day0);
    aoww_core::sim::save_state::load_from(&mut restored, primary).unwrap();
    assert_eq!(restored.day, 2);
    wait_ticket(&runner, runner.advance_paused(1));
    save();
    for (file, day) in [(backup, 2), (primary, 3)] {
        runner.replace_world(Control::Load(file.to_owned()));
        wait_ticket(&runner, runner.barrier());
        assert_eq!(runner.published.lock().unwrap().world.day, day);
    }
    // Restart with a different worker count. A truncated primary must
    // neither replace the active world nor prevent loading the older slot.
    drop(runner);
    let (fresh, _) = crate::testkit::world(crate::sim::WarMode::None);
    let restarted = SimRunner::start(fresh, rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap());
    let checksum = || aoww_core::sim::world_day::checksum(&restarted.published.lock().unwrap().world);
    let initial = checksum();
    let mut direct = restored.clone();
    aoww_core::sim::save_state::load_from(&mut direct, primary).unwrap();
    let day3 = std::fs::read(primary).unwrap();
    std::fs::write(primary, &day3[..day3.len() / 2]).unwrap();
    restarted.replace_world(Control::Load(primary.to_owned()));
    wait_ticket(&restarted, restarted.barrier());
    assert_eq!(checksum(), initial);
    assert!(restarted.published.lock().unwrap().file_feedback.iter().any(|f| matches!(f, FileFeedback::LoadFailed(_))));
    restarted.replace_world(Control::Load(backup.to_owned()));
    wait_ticket(&restarted, restarted.barrier());
    assert_eq!(restarted.published.lock().unwrap().world.day, 2);
    // A successful desktop load invalidates outstanding player requests.
    // Expect exactly one extra revision relative to the uninterrupted run.
    for expected in [&mut restored, &mut direct] {
        let journal = &mut expected.session.player_command_journal;
        journal.set_revision(journal.revision + 1);
    }
    assert_eq!(checksum(), aoww_core::sim::world_day::checksum(&restored));
    wait_ticket(&restarted, restarted.advance_paused(1));
    restarted.command(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame { path: "recovered.aoww".into() }));
    wait_ticket(&restarted, restarted.barrier());
    aoww_core::sim::save_state::save_to(&direct, Path::new("expected.aoww")).unwrap();
    assert!(std::fs::read("recovered.aoww").unwrap() == std::fs::read("expected.aoww").unwrap());
    std::fs::write("passed", b"ok").unwrap();
}

#[test]
fn a_save_is_written_off_the_simulation_thread_from_the_world_it_was_asked_on() {
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let path = crate::testkit::TempSave::new("runner-writer");
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let runner = SimRunner::start(world, pool);
    wait_ticket(&runner, runner.advance_paused(1));
    let expected = {
        let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        aoww_core::sim::save_state::save_file_bytes(&p.world).unwrap()
    };
    let save =
        runner.command_with_ticket(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame { path: path.display().to_string() }));
    // Days run after the request must not reach the file, and the save's ticket completes
    // only once the file is there.
    runner.advance_paused(2);
    wait_ticket(&runner, save);
    assert_eq!(std::fs::read(&*path).unwrap(), expected);
    wait_ticket(&runner, runner.barrier());
    let p = runner.published.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(p.world.day, 3);
    assert!(p.file_feedback.iter().any(|f| matches!(f, FileFeedback::Saved(_))));
}

#[test]
fn quitting_finishes_the_saves_already_asked_for() {
    let (world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let mut restored = world.clone();
    let path = crate::testkit::TempSave::new("runner-writer-quit");
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let runner = SimRunner::start(world, pool);
    runner.command(crate::sim::Command::Country(crate::sim::CountryCommand::SaveGame { path: path.display().to_string() }));
    // The queue is drained once the runner takes the save; then stop at once.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !runner.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty() {
        assert!(Instant::now() < deadline, "the runner did not take the save");
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(runner);
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
}
