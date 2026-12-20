use crate::sim::CountryId;
// Included in late_video_frame_tests: native CPU App constructor, no GPU/audio device.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native CPU App assets required; centralized verification")]
fn actual_app_consumes_timed_and_queued_advance_errors_once_without_wakeup_barrier() {
    fn wait_ticket(app: &App, ticket: u64) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.sim.published.lock().unwrap().completed_ticket < ticket {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn full(world: &World, path: &Path) -> Vec<u8> {
        aoww_core::sim::save_state::save_to(world, path).expect("complete Header writer");
        crate::save::read(path).unwrap()
    }
    let dir = crate::testkit::game_dir().expect("native App assets mandatory, no silent skip");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let out = std::env::var_os("AOWW_NOTICES_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("aoww-notices"))
        .join(format!("actual-app-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let settings = out.join("settings.txt");
    Config { autosave_days: 0, ..Default::default() }.save(&settings).unwrap();
    let mut app = app_without_devices(&dir, &settings);
    app.screen = frontend::Screen::Game;
    let mut evidence = Vec::new();
    for timed in [true, false] {
        // Explicit synthetic unsupported-energy failure source, consumed by the
        // real timed SimRunner and the ordinary App sync path. No injected notice.
        let (mut world, _) = crate::testkit::coastal_world(crate::sim::WarMode::None);
        let state = (0..crate::testkit::state_count(&world)).find(|&s| aoww_core::sim::world_map_state::state_holder(&world, s) == 0).unwrap();
        crate::testkit::set_state_factories(&mut world, state, 1, 0, 0);
        let script = |text: &str| crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default());
        let modifier = "app_late_energy";
        let effect = script(&format!("{} = {{ add_dynamic_modifier = {modifier} }}", crate::testkit::state_id(&world, state)));
        let data = Arc::make_mut(&mut Arc::make_mut(&mut world.st).decision_data);
        let category = data.categories.len() as u16;
        data.categories.push(crate::decisions::Category { id: "app_energy_category".into(), ..Default::default() });
        data.decisions.push(crate::decisions::Decision {
            id: "app_energy_expiry".into(),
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
        let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(0) }), crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) })]);
        app.sim = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
        app.player = 0;
        app.sim.player.store(0, Ordering::Relaxed);
        app.seen_version = u64::MAX;
        wait_ticket(&app, app.sim.barrier());
        app.sync_simulation();
        app.mode_changed = false;
        app.notice = None;
        app.overlay_dirty = false;
        let (version, revision, day) = {
            let p = app.sim.published.lock().unwrap();
            assert!(p.player_notices.is_empty());
            (p.version, p.player_revision, p.world.day)
        };
        let before = full(&app.world, &out.join(format!("before-{timed}.aoww")));
        assert_eq!(app.seen_version, version);
        if timed {
            app.sim.paused.store(false, Ordering::Relaxed);
        } else {
            let ticket = app.sim.advance_paused(1);
            wait_ticket(&app, ticket);
        }
        // There is no barrier, dirty flag, mode toggle or further command here.
        let deadline = Instant::now() + Duration::from_secs(15);
        let raw = loop {
            let p = app.sim.published.lock().unwrap();
            if p.version > version
                && let Some((kind, error)) = p.player_notices.first()
            {
                assert_eq!(kind, "advance_error");
                assert!(error.contains(modifier));
                break error.clone();
            }
            drop(p);
            assert!(Instant::now() < deadline, "error must publish its own version");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(app.sim.paused.load(Ordering::Relaxed));
        assert!(!app.mode_changed && !app.overlay_dirty);
        app.sync_simulation();
        assert_eq!(app.notice.as_ref().map(|n| n.0.as_str()), Some(raw.as_str()));
        let once = app.notice.as_ref().unwrap().1;
        let publication = app.seen_version;
        assert!(app.sim.published.lock().unwrap().player_notices.is_empty());
        assert!(full(&app.world, &out.join(format!("after-{timed}.aoww"))) == before);
        {
            let p = app.sim.published.lock().unwrap();
            assert_eq!(p.player_revision, revision);
            assert_eq!(p.world.day, day);
            assert!(full(&p.world, &out.join(format!("published-{timed}.aoww"))) == before);
        }
        for _ in 0..3 {
            app.sync_simulation();
            assert_eq!(app.seen_version, publication);
            assert_eq!(app.notice.as_ref().unwrap().1, once);
        }
        app.notice = None;
        app.sync_simulation();
        assert!(app.notice.is_none(), "consumed failure cannot replay");
        evidence.push(serde_json::json!({"path":if timed{"ordinary_timed_loop"}else{"queued_advance"},"before_version":version,
            "error_version":publication,"raw_reason":raw,"day":day,"revision":revision,"full_header_sha256":aoww_core::sha256_hex(&before),
            "paused":app.sim.paused.load(Ordering::Relaxed),"header_unchanged":true,"displayed_exact_raw_once":true,"post_error_barrier":false}));
    }
    // A true notifying Runtime Advance succeeds and keeps its JSON description;
    // its `advance` kind must never be mistaken for the raw `advance_error` kind.
    let (mut world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(0) }), crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) })]);
    app.sim = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    app.sim.player.store(0, Ordering::Relaxed);
    app.seen_version = u64::MAX;
    wait_ticket(&app, app.sim.barrier());
    app.sync_simulation();
    app.notice = None;
    let revision = app.sim.published.lock().unwrap().player_revision;
    let request = crate::player::ActionRequest {
        command_id: "actual-app-success-notice".into(),
        player_revision: revision,
        action: crate::player::Action::Advance { days: 1 },
    };
    let (ticket, reply) = app.sim.player_action(0, request);
    let result = reply.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
    wait_ticket(&app, ticket);
    let message = result["message"].as_str().unwrap();
    let json: serde_json::Value = serde_json::from_str(message).unwrap();
    let description = crate::player::describe_action(&json, &app.ui.loc);
    assert!(!description.is_empty());
    let expected = app.ui.loc.template("ENGINE_PLAYER_ACTION", &[("ACTION", &description)]);
    app.sync_simulation();
    assert_eq!(app.notice.as_ref().map(|n| n.0.as_str()), Some(expected.as_str()));
    assert_eq!(app.world.day, 1);
    assert!(app.sim.published.lock().unwrap().player_notices.is_empty());
    app.notice = None;
    app.sync_simulation();
    assert!(app.notice.is_none());
    assert!(app.window.is_none() && app.renderer.is_none() && !app.audio.started());
    std::fs::write(out.join("evidence.json"),serde_json::to_vec_pretty(&serde_json::json!({
        "state":"ACTUAL_APP_CPU_NOTICE_ASSERTIONS_COMPLETED","source_fixture":"synthetic unsupported-energy modifier and real native CPU App loader",
        "natural_campaign":false,"save_version":crate::save::version(),"errors":evidence,"successful_runtime_advance_summary":expected,
        "success_day":app.world.day,"desktop":"HOLD","physical_audio":"NOT_OPENED","gpu":"NOT_OPENED"
    })).unwrap()).unwrap();
}
