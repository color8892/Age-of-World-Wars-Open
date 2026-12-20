// Source-only staged test: real App pointer route, actual player action and receipt.
#[test]
fn military_spirit_native_offscreen_pointer_and_receipt() {
    const NAME: &str = "gpu::ui_scale_app_integration_tests::military_spirit_native_offscreen_pointer_and_receipt";
    const MARKER: &str = "AOWW_SPIRIT_OFFSCREEN_CHILD";
    if std::env::var(MARKER).as_deref() != Ok("1") {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--test-threads=1", "--nocapture"])
            .env(MARKER, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success(), "{}\n{}", stdout, String::from_utf8_lossy(&child.stderr));
        assert!(stdout.lines().any(|s| s.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;")));
        return;
    }
    let dir = crate::testkit::game_dir().expect("native game data required");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("aoww-spirit-app-{}-{nonce}.txt", std::process::id()));
    Config { autosave_days: 0, ..Default::default() }.save(&path).unwrap();
    let settings = SettingsFile(path);
    let mut app = offscreen_app(&dir, &settings.0);
    let c = app.player as usize;
    let mut prepared = (*app.world).clone();
    let _ = crate::sim::world_commands::apply_commands(&mut prepared, &[crate::sim::Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: crate::sim::CountryId(app.player), doctrine: "new_base_strike".into() })]);
    assert!(prepared.research.doctrines.grand_doctrines[c].iter().any(|id| id == "new_base_strike"), "formal doctrine command succeeded");
    let folder = &prepared.st.doctrine_data.nodes["new_base_strike"].folder;
    assert_eq!(
        prepared.research.doctrines.grand_doctrines[c]
            .iter()
            .filter(|id| prepared.st.doctrine_data.nodes.get(*id).is_some_and(|node| &node.folder == folder))
            .count(),
        1
    );
    prepared.experience.navy_experience[c] = 50000;
    app.world = Arc::new(prepared.clone());
    app.sim = SimRunner::start(prepared, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    app.start_game();
    // A new runner restarts its publication version; force its first snapshot
    // even if it happens to equal the previous runner's seen_version.
    app.mode_changed = true;
    let ticket = app.sim.barrier();
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.sim.published.lock().unwrap().completed_ticket < ticket {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    app.sync_simulation();
    {
        let published = app.sim.published.lock().unwrap();
        assert_eq!(published.completed_ticket, ticket, "prepared runner barrier must publish");
        assert_eq!(app.seen_version, published.version, "new runner snapshot version consumed");
        assert!(Arc::ptr_eq(&app.world, &published.world), "App must use the actual published World");
        assert_eq!(
            crate::query::client::player_command_revision(&app.world),
            published.player_revision,
            "GUI request revision must equal the runner's published revision"
        );
        assert!(app.world.research.doctrines.grand_doctrines[c].iter().any(|id| id == "new_base_strike"));
        assert_eq!(app.world.experience.navy_experience[c], 50000);
    }
    app.panel = Some(officer_ui::PANEL.into());
    app.overlay_dirty = true;
    app.frame();
    click_physical_control(&mut app, "military_spirit_slot_5");
    app.frame();
    let choices = aoww_core::sim::military_spirits::military_spirit_options(&app.world, CountryId(app.player))
        .into_iter()
        .filter(|r| r.category == "naval_command_spirit")
        .collect::<Vec<_>>();
    let index = choices.iter().position(|r| r.id == "night_fighting_spirit" && r.reason.is_none()).expect("available native night spirit");
    for _ in 0..index / 4 {
        click_physical_control(&mut app, "military_spirit_next");
        app.frame();
    }
    let before = app.world.experience.navy_experience[c];
    let cost = aoww_core::sim::military_spirits::military_spirit_check(&app.world, CountryId(app.player), "night_fighting_spirit").unwrap();
    let revision = crate::query::client::player_command_revision(&app.world);
    let action = crate::player::Action::MilitarySpiritSet { idea: "night_fighting_spirit".into() };
    let hash = serde_json::to_vec(&action).unwrap().iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3));
    let id = format!("gui-player-{revision}-{hash:016x}");
    click_physical_control(&mut app, "military_spirit_pick_night_fighting_spirit");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        app.sync_simulation();
        app.pump_player_ui_actions();
        if !app.player_ui_actions.busy() && app.world.politics.ideas[c].iter().any(|id| id == "night_fighting_spirit") {
            break;
        }
        if Instant::now() >= deadline {
            let published = app.sim.published.lock().unwrap();
            panic!(
                "player receipt not published: notice={:?}; busy={}; pending={}; app_seen={}; published_version={}; app_revision={}; published_revision={}; ticket={}; selected={}; app_xp={}; published_xp={}",
                app.notice.as_ref().map(|(text, _)| text),
                app.player_ui_actions.busy(),
                app.player_ui_actions.pending.is_some(),
                app.seen_version,
                published.version,
                crate::query::client::player_command_revision(&app.world),
                published.player_revision,
                published.completed_ticket,
                app.world.politics.ideas[c].iter().any(|id| id == "night_fighting_spirit"),
                app.world.experience.navy_experience[c],
                published.world.experience.navy_experience[c]
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let recorded = app.world.session.player_command_journal.receipt(&id).expect("actual GUI action receipt must be in published journal");
    let receipt: serde_json::Value = serde_json::from_str(&recorded.response).expect("valid saved player receipt");
    assert_eq!(receipt["accepted"], true);
    assert_eq!(receipt["command_id"], id);
    assert_eq!(receipt["action"]["kind"], "military_spirit_set");
    assert_eq!(receipt["action"]["idea"], "night_fighting_spirit");
    assert_eq!(app.world.experience.navy_experience[c], before - cost);
    assert_eq!(app.world.countries.country_mods[c].night_spotting_chance, 0.1);
    assert!(app.window.is_none());
}

#[test]
fn native_military_spirit_runtime_json_receipt_and_replay() {
    let (mut world, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("native game required");
    let owner = data.tag("GER").expect("GER");
    let c = owner as usize;
    let _ = crate::sim::world_commands::apply_commands(&mut world, &[
        crate::sim::Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: crate::sim::CountryId(owner), doctrine: "new_base_strike".into() }),
        crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: crate::sim::CountryId(owner)}),
    ]);
    assert!(world.research.doctrines.grand_doctrines[c].iter().any(|id| id == "new_base_strike"));
    world.experience.navy_experience[c] = 50000;
    let cost = aoww_core::sim::military_spirits::military_spirit_check(&world, CountryId(owner), "night_fighting_spirit")
        .expect("native spirit eligible");
    let before = world.experience.navy_experience[c];
    let mut runtime = crate::player::Runtime::default();
    let request: crate::player::ActionRequest =
        serde_json::from_value(serde_json::json!({"command_id":"naval-spirit-replay","player_revision":runtime.revision,
        "action":{"kind":"military_spirit_set","idea":"night_fighting_spirit"}}))
        .unwrap();
    let receipt = runtime.execute(&mut world, owner, &request).expect("actual player receipt");
    assert_eq!(world.experience.navy_experience[c], before - cost);
    assert!(world.politics.ideas[c].iter().any(|id| id == "night_fighting_spirit"));
    assert_eq!(receipt["accepted"], true);
    assert_eq!(receipt["command_id"], "naval-spirit-replay");
    let path = crate::testkit::TempSave::new("spirit-receipt");
    crate::sim::save_state::save_to(&world, &path).expect("complete Header");
    let bytes = crate::save::read(&path).unwrap();
    let mut loaded = world.clone();
    crate::testkit::load_complete(&mut loaded, bytes).expect("validated actual reader");
    let before_replay = crate::testkit::world_bytes(&loaded);
    let mut reopened = crate::player::Runtime::from_world(&loaded);
    assert_eq!(reopened.execute(&mut loaded, owner, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&loaded), before_replay);
    assert_eq!(loaded.experience.navy_experience[c], before - cost);
}
