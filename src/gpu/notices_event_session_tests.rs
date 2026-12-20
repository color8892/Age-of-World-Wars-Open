// Actual CPU App + real runner queue consumers; explicit synthetic event AST.
fn event_notice_fixture(label: &str) -> (App, PathBuf) {
    let dir = crate::testkit::game_dir().expect("native CPU App assets mandatory");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let out = std::env::temp_dir().join(format!("aoww-event-notices-{label}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(out.join("events")).unwrap();
    std::fs::write(out.join("events/test.txt"), "country_event = { id = notice.test title = notice.test.title desc = notice.test.desc is_triggered_only = yes option = { name = notice.test.option add_to_variable = { notice_choice_count = 1 } } }").unwrap();
    let settings = out.join("settings.txt");
    Config { autosave_days: 0, ..Default::default() }.save(&settings).unwrap();
    let mut app = app_without_devices(&dir, &settings);
    let mut data = crate::testkit::grid_data(12, 2, &["GER", "POL"], 0, 0);
    data.events = crate::events::load(&out);
    let event = data.events.index_of("notice.test").unwrap();
    let mut world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 1)), &data, crate::sim::WarMode::None, 1.0);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(0) }), crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) })]);
    // Prepared pending modal fixture; the options/effects come from parsed AST.
    world.event_queue.player_events[0].push_back((event, 1));
    world.event_queue.player_events[1].push_back((event, 0));
    app.sim = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    app.data = data;
    app.player = 0;
    app.front.country = "GER".into();
    app.sim.player.store(0, Ordering::Relaxed);
    app.screen = frontend::Screen::Game;
    app.ingame_menu = false;
    app.seen_version = u64::MAX;
    app.event_choice_epoch = 0;
    app.event_news_context = None;
    app.ui.loc.entries.insert("notice.test.title".into(), "Synthetic event".into());
    app.ui.loc.entries.insert("notice.test.desc".into(), "Synthetic description".into());
    app.ui.loc.entries.insert("notice.test.option".into(), "Choose".into());
    event_notice_wait(&app, app.sim.barrier());
    app.sync_simulation();
    app.notice = None;
    app.news = None;
    assert_eq!(app.snap.player_event, Some((event, 1)));
    assert_eq!(app.snap.player_event_choices, vec![0]);
    (app, out)
}
fn event_notice_wait(app: &App, ticket: u64) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while app.sim.published.lock().unwrap().completed_ticket < ticket {
        assert!(Instant::now() < deadline, "real queued event outcome did not publish");
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn event_notice_context(app: &App) -> crate::runner::EventChoiceContext {
    let (event, from) = app.snap.player_event.unwrap();
    crate::runner::EventChoiceContext {
        owner: app.player,
        event,
        from,
        option: app.snap.player_event_choices[0],
        day: app.world.day,
        revision: crate::query::client::player_command_revision(&app.world),
    }
}
fn event_notice_full(world: &World, out: &Path, label: &str) -> Vec<u8> {
    let path = out.join(format!("{label}.aoww"));
    aoww_core::sim::save_state::save_to(world, &path).unwrap();
    crate::save::read(&path).unwrap()
}
fn event_notice_choose_once(app: &mut App, owner: u16) {
    let revision = crate::query::client::player_command_revision(&app.world);
    app.click("event_option_0");
    let ticket = app.event_news_context.expect("actual modal click captured its ticket").0;
    event_notice_wait(app, ticket);
    app.sync_simulation();
    assert!(app.event_news_context.is_none());
    assert!(app.snap.player_event.is_none());
    assert_eq!(app.world.script_vars.country_vars[owner as usize].get("notice_choice_count"), Some(&1.0));
    assert_eq!(crate::query::client::player_command_revision(&app.world), revision + 1, "one real choice advances Runtime exactly once");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native CPU App assets required")]
fn actual_app_event_refusals_show_stale_revision_and_unpaused_reason_once_without_mutation() {
    let (mut app, out) = event_notice_fixture("refusal");
    let stale = event_notice_context(&app);
    app.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) }));
    event_notice_wait(&app, app.sim.barrier());
    let before = {
        let p = app.sim.published.lock().unwrap();
        event_notice_full(&p.world, &out, "stale-before")
    };
    // Do not sync: click the actual displayed modal with its now-stale revision.
    app.click("event_option_0");
    let (ticket, context) = app.event_news_context.unwrap();
    assert_eq!(context, stale);
    event_notice_wait(&app, ticket);
    assert_eq!(
        app.sim.published.lock().unwrap().event_choice_failures.last().map(|x| x.2),
        Some(crate::runner::EventChoiceFailure::StaleRevision)
    );
    app.sync_simulation();
    assert_eq!(app.notice.as_ref().unwrap().0, "Event choice rejected: the displayed state changed; review the event again.");
    assert_eq!(event_notice_full(&app.world, &out, "stale-after"), before);
    assert!(app.event_news_context.is_none());
    let once = app.notice.as_ref().unwrap().1;
    app.sync_simulation();
    assert_eq!(app.notice.as_ref().unwrap().1, once);
    app.notice = None;
    app.sync_simulation();
    assert!(app.notice.is_none());
    let context = event_notice_context(&app);
    let before = event_notice_full(&app.world, &out, "running-before");
    // Test-only scheduling sets the real pause atomic immediately before the
    // real UiEventChoice in the same queue drain; no fabricated outcome.
    let ticket = app.sim.event_choice_interleaving_for_test(context, crate::runner::EventChoiceTestInterleaving::RunningAtDispatch);
    app.event_news_context = Some((ticket, context));
    event_notice_wait(&app, ticket);
    app.sync_simulation();
    assert_eq!(app.notice.as_ref().unwrap().0, "Event choice rejected: pause the game and try again.");
    assert_eq!(event_notice_full(&app.world, &out, "running-after"), before);
    assert!(app.event_news_context.is_none());
    assert_eq!(app.snap.player_event, Some((context.event, context.from)));
    // The rejected choice has released its gate; a fresh actual click succeeds.
    app.sim.paused.store(true, Ordering::Relaxed);
    event_notice_choose_once(&mut app, 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native CPU App assets required")]
fn actual_app_queued_event_then_reset_cancels_ticket_and_new_modal_remains_selectable() {
    let (mut app, out) = event_notice_fixture("reset");
    let context = event_notice_context(&app);
    let mut expected = (*app.world).clone();
    let mut runtime = crate::player::Runtime::from_world(&expected);
    runtime.loaded(&mut expected);
    // Under one real queue mutex, enqueue UiEventChoice then invoke the exact
    // production replacement transform. Runner cannot drain between them.
    let ticket = app.sim.event_choice_interleaving_for_test(context, crate::runner::EventChoiceTestInterleaving::ResetBeforeDrain);
    app.event_news_context = Some((ticket, context));
    event_notice_wait(&app, ticket);
    {
        let p = app.sim.published.lock().unwrap();
        assert_eq!(p.event_choice_failures.last().map(|x| x.2), Some(crate::runner::EventChoiceFailure::SessionReplaced));
        assert!(p.event_choice_receipts.is_empty());
    }
    app.sync_simulation();
    assert!(app.event_news_context.is_none());
    assert_eq!(app.event_choice_epoch, 1);
    assert_eq!(app.notice.as_ref().unwrap().0, "Event choice canceled: the game session was replaced.");
    assert_eq!(event_notice_full(&app.world, &out, "reset-world"), event_notice_full(&expected, &out, "reset-reference"));
    assert_eq!(app.snap.player_event, Some((context.event, context.from)));
    assert!(app.world.script_vars.country_vars[0].get("notice_choice_count").is_none());
    assert!(app.news.is_none(), "cancellation cannot manufacture a successful scoped news title");
    // No barrier/new ticket was used to release the canceled UI gate.
    event_notice_choose_once(&mut app, 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native CPU App assets required")]
fn actual_app_role_switch_discards_old_event_context_and_new_country_can_choose_once() {
    let (mut app, _out) = event_notice_fixture("role");
    let context = event_notice_context(&app);
    let ticket = app.sim.event_choice_interleaving_for_test(context, crate::runner::EventChoiceTestInterleaving::SwitchRoleBeforeDrain(1));
    app.event_news_context = Some((ticket, context));
    app.front.country = "POL".into();
    app.start_game();
    assert!(app.event_news_context.is_none(), "role reset cancels its old local gate immediately");
    // start_game queues SetHumanCountry and ManualFocus separately. Seeing the
    // new human_country alone can precede ManualFocus and its revision change.
    // Wait for all role initialization before capturing the modal to click.
    event_notice_wait(&app, app.sim.barrier());
    app.sync_simulation();
    assert_eq!(app.player, 1);
    assert_eq!(app.world.session.human_country, Some(1));
    assert!(app.notice.is_none(), "old-country refusal cannot become the new role's notice");
    assert!(app.world.script_vars.country_vars[0].get("notice_choice_count").is_none());
    assert_eq!(app.snap.player_event, Some((context.event, 0)));
    assert!(app.event_news_context.is_none());
    event_notice_choose_once(&mut app, 1);
    assert!(app.world.script_vars.country_vars[0].get("notice_choice_count").is_none());
}
