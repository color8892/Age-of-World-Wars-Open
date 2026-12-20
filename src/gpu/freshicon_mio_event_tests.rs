// cfg(test), included with real-data-tests in ui_scale_app_integration_tests.
// Requires the unchanged shared sync/CaseUsage extraction from save-load stage.
fn run_freshicon_mio_event_case(name: &'static str, country: &str, art: &str) {
    const MARKER: &str = "AOWW_FRESHICON_V219_MIO_EVENT_CHILD";
    assert!(["GER", "ENG", "CHI"].contains(&country));
    if std::env::var(MARKER).as_deref() != Ok(name) {
        let _lane = FRESHICON_FKEYS_PARENT_LANE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let base = std::env::var_os("AOWW_FRESHICON_OUTPUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("aoww-freshicon-v219"));
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(base).unwrap();
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let out = base.join(format!("{country}-{art}-mio-event-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&out).expect("fresh case, never overwrite evidence");
        let game = std::fs::canonicalize(crate::testkit::game_dir().expect("native data mandatory")).unwrap();
        let art_root = std::fs::canonicalize(
            std::env::var_os("AOWW_FRESHICON_ART_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("art")),
        )
        .unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--test-threads=1", "--nocapture"])
            .env(MARKER, name)
            .env("AOWW_FRESHICON_CASE_OUTPUT", &out)
            .env("AOWW_DATA_DIR", &game)
            .env("AOWW_FRESHICON_ART_DIR", &art_root)
            .env("AOWW_REQUIRE_DATA", "1")
            .env("AOWW_AUDIO_DRIVER", "dummy")
            .env_remove("AOWW_ASSET_LOG")
            .output()
            .unwrap();
        std::fs::write(out.join("child.stdout.log"), &child.stdout).unwrap();
        std::fs::write(out.join("child.stderr.log"), &child.stderr).unwrap();
        let child_ok = child.status.success()
            && String::from_utf8_lossy(&child.stdout)
                .lines()
                .any(|l| l.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;"));
        let report = std::fs::read(out.join("cells.json")).ok().and_then(|r| serde_json::from_slice::<serde_json::Value>(&r).ok());
        let complete = report.as_ref().is_some_and(|r| {
            r["state"] == "TWO_MIO_EVENT_CELLS_COMPLETED_NOT_VISUAL_ACCEPTANCE"
                && r["test_name"] == name
                && r["country"] == country
                && r["art"] == art
                && r["complete_header_equal"] == true
                && r["continuation_one_eight_equal"] == true
                && r["mount"]["fingerprint"]["schema"] == 1
                && r["mount"]["enabled_dlcs"].as_array().is_some_and(|v| v.len() == 39)
                && r["mount"]["enabled_dlcs"] == r["mount"]["fingerprint"]["enabled_dlcs"]
                && r["player"]["country"] == country
                && r["player"]["fallback_country"].is_null()
                && r["cells"].as_array().is_some_and(|rows| {
                    rows.len() == 2
                        && rows.iter().zip(["mio", "event"]).all(|(row, kind)| {
                            row["id"] == format!("{country}-{art}-{kind}")
                                && row["runtime"] == "ACTUAL_APP_INPUT_FRAME_RECORDED"
                                && row["player_id"] == r["player"]["id"]
                                && row["human_country"] == r["player"]["id"]
                                && row["actual_art"] == format!("{:?}", assets::art::ArtMode::parse(art).unwrap())
                        })
                })
        });
        let receipt = serde_json::json!({"state":if child_ok&&complete{"CHILD_COMPLETED_SOURCE_FIXTURE_NOT_VISUAL_ACCEPTANCE"}else{"FAILED"},
            "test_name":name,"country":country,"art":art,"child_status":child.status.to_string(),"child_exact_one_passed":child_ok,"two_exact_cells":complete,
            "stdout_sha256":aoww_core::sha256_hex(&child.stdout),"stderr_sha256":aoww_core::sha256_hex(&child.stderr),"desktop":"HOLD","physical_audio":"NOT_OPENED","coverage_297":"NOT_CLAIMED"});
        std::fs::write(out.join("parent-receipt.json"), serde_json::to_vec_pretty(&receipt).unwrap()).unwrap();
        assert!(child_ok && complete, "mio/event child failed; evidence {}", out.display());
        return;
    }
    fn full(w: &World, path: &Path) -> Vec<u8> {
        crate::sim::save_state::save_to(w, path).expect("complete native Header");
        crate::save::read(path).unwrap()
    }
    fn save_report(path: &Path, r: &serde_json::Value) {
        std::fs::write(path, serde_json::to_vec_pretty(r).unwrap()).unwrap();
    }
    fn capture(app: &mut App, out: &Path, prefix: &str) -> serde_json::Value {
        let previous = app.rendered_frame;
        app.overlay_dirty = true;
        app.frame();
        assert!(app.rendered_frame > previous);
        assert!(app.window.is_none() && app.automation.is_none() && !app.audio.started());
        let image = app.renderer.as_mut().unwrap().capture().unwrap();
        let path = out.join(format!("{prefix}.png"));
        let file = std::fs::OpenOptions::new().create_new(true).write(true).open(&path).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&image.rgba).unwrap();
        let raw = std::fs::read(&path).unwrap();
        let decoded = assets::image::decode_png(&raw).unwrap();
        assert_eq!((decoded.width, decoded.height), (image.width, image.height));
        assert!(decoded.rgba == image.rgba);
        serde_json::json!({"id":prefix,"png":path,"png_sha256":aoww_core::sha256_hex(&raw),"rendered_frame":app.rendered_frame,
            "player_id":app.player,"human_country":app.world.session.human_country,"actual_art":format!("{:?}",app.ui.art_mode()),
            "labels":app.ui.labels.iter().map(|(s,_)|s.clone()).collect::<Vec<_>>(),
            "controls":app.ui.hits.iter().map(|h|serde_json::json!({"name":h.name,"rect":[h.rect.x,h.rect.y,h.rect.w,h.rect.h]})).collect::<Vec<_>>(),
            "runtime":"ACTUAL_APP_INPUT_FRAME_RECORDED","visual_acceptance":"NOT_REVIEWED"})
    }
    fn seek(app: &mut App, id: &str, next: &str, limit: usize) {
        for _ in 0..=limit {
            if app.ui.hits.iter().any(|h| h.name == id) {
                return;
            }
            click_physical_control(app, next);
            app.frame();
        }
        panic!("native choice {id} not reached via actual {next}");
    }
    let out = std::fs::canonicalize(std::env::var_os("AOWW_FRESHICON_CASE_OUTPUT").unwrap()).unwrap();
    let report_path = out.join("cells.json");
    let mut report = serde_json::json!({"schema":1,"state":"PREPARING","test_name":name,"country":country,"art":art,"cells":[{"id":format!("{country}-{art}-mio"),"runtime":"NOT_RUN"},{"id":format!("{country}-{art}-event"),"runtime":"NOT_RUN"}],"save_version":crate::save::version(),
        "desktop":"HOLD","physical_audio":"NOT_OPENED","source_unit_sha256":aoww_core::sha256_hex(include_bytes!("freshicon_mio_event_tests.rs")),"coverage_297":"NOT_CLAIMED"});
    save_report(&report_path, &report);
    let raw_root = crate::testkit::game_dir().expect("native data mandatory");
    let mounted = crate::data_mount::mount(&raw_root).unwrap();
    mounted.fingerprint.validate().unwrap();
    assert_eq!(mounted.fingerprint.schema, 1);
    let mut enabled = mounted.enabled.iter().cloned().collect::<Vec<_>>();
    enabled.sort();
    assert_eq!(enabled.len(), 39);
    assert_eq!(enabled, mounted.fingerprint.enabled_dlcs);
    let art_mode = assets::art::ArtMode::parse(art).unwrap();
    let art_dir = std::fs::canonicalize(std::env::var_os("AOWW_FRESHICON_ART_DIR").unwrap()).unwrap();
    let settings = out.join("settings.txt");
    Config { autosave_days: 0, corner_scrolling: false, ..Config::default() }.save(&settings).unwrap();
    let mut app = offscreen_app_case(&mounted.root, &settings, country, art_mode, &art_dir);
    assert!(app.window.is_none() && app.automation.is_none() && !app.audio.started());
    app.renderer.as_mut().unwrap().animation_time = Some(0.0);
    app.start_game();
    sync(&mut app);
    app.frame();
    let player = crate::query::presentation::country_catalog_id(&app.data, country).unwrap();
    assert_eq!(app.player, player);
    assert_eq!(app.front.country, country);
    assert_eq!(app.world.session.human_country, Some(player));
    assert_eq!(app.sim.player.load(Ordering::Relaxed), u32::from(player));
    assert!(app.sim.paused.load(Ordering::Relaxed));
    assert_eq!(app.game_dir, mounted.root);
    assert_eq!(app.data.data_fingerprint, mounted.fingerprint);
    assert_eq!(app.data.installed_dlcs, mounted.enabled);
    assert_eq!(app.ui.art_mode(), art_mode);
    assert!(crate::query::presentation::held_provinces(&app.snap, player) > 0);
    assert!(app.snap.player_event.is_none() && app.snap.operative_event.is_none(), "never clear a mandatory modal to fit this fixture");
    report["mount"] = serde_json::json!({"raw_requested_root":raw_root,"source_root":mounted.source_root,"mounted_root":mounted.root,"fingerprint":serde_json::from_str::<serde_json::Value>(&aoww_core::data_mount::fingerprint::fingerprint_to_json_string(&mounted.fingerprint).expect("public fingerprint serializes")).expect("fingerprint JSON parses"),"enabled_dlcs":enabled});
    report["player"] = serde_json::json!({"country":country,"id":player,"fallback_country":null,"held_provinces":crate::query::presentation::held_provinces(&app.snap,player)});
    let initial = full(&app.world, &out.join("initial.aoww"));
    let rows = crate::query::economy_ui::mio_organizations(&crate::query::RULES, &app.world, player);
    report["native_mio_rows"] = serde_json::to_value(&rows).unwrap();
    save_report(&report_path, &report);
    assert!(
        rows.iter().any(|r| r.summary.enabled),
        "requested country needs a native enabled organization; empty is NOT positive coverage"
    );
    let usage_path = out.join("mio.assets.tsv");
    assets::usage_log::begin_case(&usage_path).unwrap();
    let mut usage = CaseUsage(true);
    click_physical_control(&mut app, "production_button");
    app.frame();
    assert_eq!(app.panel.as_deref(), Some(production_ui::PANEL));
    // Use a real currently visible line: no fabricated model, factory or line ID.
    let line_ids =
        app.ui.hits.iter().filter_map(|h| h.name.strip_prefix("prod_mio_line_").and_then(|v| v.parse::<u32>().ok())).collect::<Vec<_>>();
    report["visible_line_ids"] = serde_json::json!(line_ids);
    save_report(&report_path, &report);
    let choices = line_ids.into_iter().find_map(|line| {
        let panel = crate::query::economy_ui::mio_line_panel(&crate::query::RULES, &app.world, player, None, Some(line));
        panel
            .assignments
            .into_iter()
            .find(|r| r.organization.is_some() && r.blocked.is_none() && !r.selected)
            .map(|r| (line, r.organization.unwrap()))
    });
    assert!(
        choices.is_some(),
        "no eligible nonselected domestic manufacturer on a visible real line; requires separately reviewed lawful line setup, never borrow a country"
    );
    let (line, organization) = choices.unwrap();
    click_physical_control(&mut app, "mio_open");
    app.frame();
    let org_control = format!("mio_org_{organization}");
    seek(&mut app, &org_control, "mio_org_next", rows.len());
    click_physical_control(&mut app, &org_control);
    app.frame();
    assert_eq!(app.prod.mio.as_ref().unwrap().selected.as_deref(), Some(organization.as_str()));
    let selected = crate::query::economy_ui::mio_panel(&crate::query::RULES, &app.world, player, Some(&organization));
    let org = selected.organizations.iter().find(|r| r.summary.token == organization).unwrap();
    assert!(org.summary.enabled);
    assert!(app.ui.labels.iter().any(|(t, _)| t.contains(&app.ui.loc.resolve(&org.name))), "native selected organization text must render");
    if let Some(detail) = app.ui.hits.iter().find(|h| h.name.starts_with("mio_detail_trait_")).map(|h| h.name.clone()) {
        click_physical_control(&mut app, &detail);
        app.frame();
        assert!(app.prod.mio.as_ref().unwrap().detail.is_some());
        click_physical_control(&mut app, "mio_detail_back");
        app.frame();
    } else {
        panic!("selected real native organization needs a visible trait detail; do not count an empty panel");
    }
    click_physical_control(&mut app, "mio_policies");
    app.frame();
    report["native_policy_admission"] = serde_json::to_value(&selected.policies).unwrap();
    for policy in selected.policies.iter().filter(|p| p.blocked.is_some()) {
        let id = format!("mio_policy_{}", policy.token.as_deref().unwrap_or("none"));
        assert!(!app.ui.hits.iter().any(|h| h.name == id));
    }
    assert!(full(&app.world, &out.join("management-readonly.aoww")) == initial, "open/select/details/query are presentation-only");
    click_physical_control(&mut app, "mio_close");
    app.frame();
    click_physical_control(&mut app, &format!("prod_mio_line_{line}"));
    app.frame();
    assert_eq!(app.prod.mio.as_ref().unwrap().assignment_line, Some(line));
    let id = format!("mio_assign_{organization}");
    let panel = crate::query::economy_ui::mio_line_panel(&crate::query::RULES, &app.world, player, None, Some(line));
    seek(&mut app, &id, "mio_assignment_next", panel.assignments.len());
    let mut reference_state = mio_ui::MioUi { assignment_line: Some(line), ..Default::default() };
    let request = mio_ui::click(&mut reference_state, &panel, &id).unwrap().expect("same published preflight returns an actual action");
    let mut expected = (*app.world).clone();
    let mut runtime = crate::player::Runtime::from_world(&expected);
    let pp_before = app.world.politics.political_power[player as usize];
    let receipt = runtime.execute(&mut expected, player, &request).unwrap();
    report["cells"][0] = capture(&mut app, &out, &format!("{country}-{art}-mio"));
    click_physical_control(&mut app, &id);
    sync(&mut app);
    app.frame();
    assert!(app.prod.mio.as_ref().unwrap().pending.is_none());
    assert_eq!(app.notice.as_ref().map(|v| v.0.as_str()), Some(app.ui.loc.text("ENGINE_MIO_DONE").as_str()));
    // Receipt and publication may arrive in different frames: a later generic
    // summary for this local request must not overwrite its dedicated result.
    sync(&mut app);
    app.frame();
    sync(&mut app);
    app.frame();
    assert_eq!(app.notice.as_ref().map(|v| v.0.as_str()), Some(app.ui.loc.text("ENGINE_MIO_DONE").as_str()));
    assert!(app.sim.published.lock().unwrap().player_notices.is_empty());
    assert!(full(&app.world, &out.join("actual-mio.aoww")) == full(&expected, &out.join("reference-mio.aoww")));
    assert_eq!(crate::sim::world_day::checksum(&app.world), crate::sim::world_day::checksum(&expected));
    let saved_receipt =
        app.world.session.player_command_journal.receipt(&request.command_id).expect("real GUI request entered saved journal");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&saved_receipt.response).unwrap(), receipt);
    let assigned = crate::query::economy_ui::mio_line_panel(&crate::query::RULES, &app.world, player, None, Some(line));
    assert!(assigned.assignments.iter().any(|r| r.organization.as_deref() == Some(organization.as_str()) && r.selected));
    let before_reject = full(&app.world, &out.join("before-reject.aoww"));
    assert!(!app.ui.hits.iter().any(|h| h.name == id));
    let rejection = app.pointer_click(&id).expect_err("selected manufacturer cannot be paid/applied again through disabled actual control");
    sync(&mut app);
    app.frame();
    assert!(full(&app.world, &out.join("after-reject.aoww")) == before_reject);
    report["mio_action"] = serde_json::json!({"line":line,"organization":organization,"request":request,"receipt":receipt,"direct_assignment_pp_cost":0,
        "pp_before":pp_before,"pp_after":app.world.politics.political_power[player as usize],"callbacks_included_in_full_reference":true,"repeat_rejection":rejection,"policy_size_gate_not_bypassed":true});
    assets::usage_log::finish_case().unwrap();
    usage.0 = false;
    let raw = std::fs::read(&usage_path).unwrap();
    assert!(String::from_utf8_lossy(&raw).lines().any(|l| l.starts_with("sprite\t")));
    report["cells"][0]["usage"] = serde_json::json!({"path":usage_path,"sha256":aoww_core::sha256_hex(&raw)});
    save_report(&report_path, &report);
    drop(expected);
    drop(runtime);
    drop(initial);
    click_physical_control(&mut app, "mio_close");
    app.frame();
    // Explicit, reviewed mid-session fixture, NOT a natural focus/diplomacy journey
    // or a GUI save/load witness. No queue, EventDef or country flags are edited.
    let mut seed = (*app.world).clone();
    assert!(seed.event_queue.player_events[player as usize].is_empty());
    let event = app.data.events.index_of("generic.1").expect("native triggered-only EventDef");
    let def = &app.data.events.events[event as usize];
    assert!(def.triggered_only && !def.hidden && !def.title.is_empty() && !def.desc.is_empty() && def.picture.is_some());
    let from = (0..app.data.countries.len())
        .map(|v| v as u16)
        .find(|&other| {
            other != player
                && seed.alive[other as usize]
                && seed.politics.ideology[other as usize] == seed.politics.ideology[player as usize]
        })
        .expect("live native same-government FROM");
    let script_source = format!("{country}={{country_event={{id=generic.1 hours=0}}}}");
    let (block, warnings) = crate::pdx::parse(&script_source);
    assert!(warnings.is_empty());
    crate::script::effect_dispatch::run_effects(&mut seed, &crate::pdx::Script::from_block(&block, &Default::default()), from);
    rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| crate::sim::world_day::step_day(&mut seed));
    assert_eq!(
        seed.event_queue.player_events[player as usize].front().copied(),
        Some((event, from)),
        "another native modal is a failed premise; never clear it"
    );
    let fixture = out.join("native-event-midfixture.aoww");
    let fixture_bytes = full(&seed, &fixture);
    let mut loaded = seed.clone();
    crate::testkit::load_complete(&mut loaded, fixture_bytes.clone()).expect("actual Header reader before installation");
    assert!(full(&loaded, &out.join("midfixture-reader.aoww")) == fixture_bytes);
    drop(seed);
    drop(fixture_bytes);
    let previous_revision = crate::query::client::player_command_revision(&app.world);
    app.sim.replace_world(crate::runner::Control::Load(fixture.clone()));
    sync(&mut app);
    app.frame();
    assert_eq!(app.test_file_result.as_ref(), Some(&Ok(fixture.to_string_lossy().into_owned())));
    let _ = crate::sim::world_commands::apply_commands(
        &mut loaded,
        &[
            crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: crate::sim::CountryId(player) }),
            crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: crate::sim::CountryId(player) }),
        ],
    );
    let mut load_runtime = crate::player::Runtime::from_world(&loaded);
    load_runtime.revision = previous_revision;
    load_runtime.loaded(&mut loaded);
    assert!(full(&app.world, &out.join("installed-event.aoww")) == full(&loaded, &out.join("reference-installed-event.aoww")));
    assert_eq!(app.player, player);
    assert_eq!(app.front.country, country);
    assert_eq!(app.world.session.human_country, Some(player));
    assert_eq!(app.sim.player.load(Ordering::Relaxed), u32::from(player));
    assert_eq!(app.ui.art_mode(), art_mode);
    assert_eq!(app.data.data_fingerprint, mounted.fingerprint);
    assert_eq!(app.data.installed_dlcs, mounted.enabled);
    assert_eq!(app.game_dir, mounted.root);
    assert_eq!(app.test_settings_path.as_ref(), Some(&settings));
    assert!(!app.ingame_menu && app.settings.is_none() && app.save_dialog.is_none());
    assert_eq!(app.screen, frontend::Screen::Game);
    assert!(app.sim.paused.load(Ordering::Relaxed));
    assert_eq!(app.snap.player_event, Some((event, from)));
    assert!(app.snap.operative_event.is_none());
    let legal = crate::script::event_sources::player_event_choices(&mut loaded, event, crate::sim::CountryId(player), from);
    assert!(!legal.is_empty());
    assert_eq!(app.snap.player_event_choices, legal);
    drop(loaded);
    // Real native pending modal: failed preflights must preserve the entire
    // Header and queues, and produce no falsely attributable event receipt.
    let valid_context = crate::runner::EventChoiceContext {
        owner: player,
        event,
        from,
        option: legal[0],
        day: app.world.day,
        revision: crate::query::client::player_command_revision(&app.world),
    };
    let rejected_before = full(&app.world, &out.join("event-preflight-before.aoww"));
    for (index, context) in [
        crate::runner::EventChoiceContext { owner: u16::MAX, ..valid_context },
        crate::runner::EventChoiceContext { event: u32::MAX, ..valid_context },
        crate::runner::EventChoiceContext { from: u16::MAX, ..valid_context },
        crate::runner::EventChoiceContext { option: u16::MAX, ..valid_context },
        crate::runner::EventChoiceContext { day: valid_context.day + 1, ..valid_context },
        crate::runner::EventChoiceContext { revision: valid_context.revision + 1, ..valid_context },
    ]
    .into_iter()
    .enumerate()
    {
        let ticket = app.sim.choose_displayed_event(context);
        sync(&mut app);
        assert!(app.sim.published.lock().unwrap().completed_ticket >= ticket);
        assert!(app.sim.published.lock().unwrap().event_choice_receipts.is_empty());
        assert!(full(&app.world, &out.join(format!("event-preflight-reject-{index}.aoww"))) == rejected_before);
        assert_eq!(app.snap.player_event, Some((event, from)));
        assert_eq!(app.snap.player_event_choices, legal);
    }
    app.frame();
    let usage_path = out.join("event.assets.tsv");
    assets::usage_log::begin_case(&usage_path).unwrap();
    let mut usage = CaseUsage(true);
    let pages = event_ui::page_count(&mut app.ui, &app.windows, &app.snap, &app.data.events, &app.data, player);
    if pages > 1 {
        app.input_scroll(winit::event::MouseScrollDelta::LineDelta(0.0, -1.0));
        app.frame();
        assert_eq!(app.event_scroll, 1);
        app.input_scroll(winit::event::MouseScrollDelta::LineDelta(0.0, 1.0));
        app.frame();
        assert_eq!(app.event_scroll, 0);
    }
    let option = app
        .ui
        .hits
        .iter()
        .filter_map(|h| event_ui::click(&h.name))
        .find(|v| legal.contains(v))
        .expect("actual visible native legal option");
    report["cells"][1] = capture(&mut app, &out, &format!("{country}-{art}-event"));
    // Independent pre-choice native generic.1 oracle: real FROM label + raw template.
    // Do not call the production news formatter to calculate the expectation.
    assert_eq!(app.ui.loc.language, "l_english", "actual native App was configured in English");
    let raw_title = app.ui.loc.resolve(&app.data.events.events[event as usize].title);
    assert!(raw_title.contains("[From.GetName]"), "native fixture premise changed");
    let from_name = app.ui.loc.resolve(&app.data.countries[from as usize].tag);
    let expected_title = raw_title.replace("[From.GetName]", &from_name);
    assert!(!expected_title.contains(['[', ']']));
    assert!(app.ui.labels.iter().any(|(label, _)| label == &expected_title), "pre-choice actual modal painted independent scoped title");
    let expected_news = format!("Event “{expected_title}”");
    let mut reference = (*app.world).clone();
    let _ = crate::sim::world_commands::apply_commands(
        &mut reference,
        &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: crate::sim::CountryId(player), option })],
    );
    let mut reference_runtime = crate::player::Runtime::from_world(&app.world);
    reference_runtime.changed(&mut reference);
    let queue_before = app.world.event_queue.player_events[player as usize].len();
    click_physical_control(&mut app, &format!("event_option_{option}"));
    sync(&mut app);
    app.frame();
    assert_eq!(app.world.event_queue.player_events[player as usize].len() + 1, queue_before);
    assert!(app.snap.player_event.is_none(), "subsequent native modal is not silently cleared");
    assert!(full(&app.world, &out.join("actual-event-choice.aoww")) == full(&reference, &out.join("reference-event-choice.aoww")));
    assert_eq!(crate::sim::world_day::checksum(&app.world), crate::sim::world_day::checksum(&reference));
    assets::usage_log::finish_case().unwrap();
    usage.0 = false;
    let raw = std::fs::read(&usage_path).unwrap();
    assert!(String::from_utf8_lossy(&raw).lines().any(|l| l.starts_with("sprite\t")));
    report["cells"][1]["usage"] = serde_json::json!({"path":usage_path,"sha256":aoww_core::sha256_hex(&raw)});
    report["event_fixture"] = serde_json::json!({"native_event":"generic.1","from_country_id":from,"from_original_tag":app.data.countries[from as usize].tag,
        "producer":"run_effects country_event hours0 then normal step_day; full Header via Control::Load as explicit fixture ONLY","natural_focus_diplomacy_journey":false,
        "legal_options":legal,"chosen_option":option,"pages":pages,"actual_scroll_tested":pages>1,"queue_before":queue_before,"queue_after":app.world.event_queue.player_events[player as usize].len()});
    // Publication clones the pre-transport World, then moves world.events to UI news.
    // A separate ordered barrier observes that drain; mandatory player_events are never edited.
    let delivered = std::mem::take(&mut reference.event_queue.events);
    assert_eq!(delivered.len(), 1, "only this choice's exact notification may be transported");
    assert!(matches!(&delivered[0],crate::country_ai::Event::EventAnswered{country:c,event:e,option:o,day:d}
        if *c==player&&*e==event&&*o==option&&*d==reference.day));
    assert!(app.event_news_context.is_none(), "completed local provenance is consumed once");
    assert_eq!(app.news.as_ref().map(|(text, _)| text.as_str()), Some(expected_news.as_str()), "actual UI consumed this notification");
    let version_before_transport_barrier = app.sim.published.lock().unwrap().version;
    sync(&mut app);
    app.frame();
    assert!(app.sim.published.lock().unwrap().version > version_before_transport_barrier);
    assert!(app.sim.paused.load(Ordering::Relaxed));
    assert!(app.world.event_queue.events.is_empty());
    assert!(
        full(&app.world, &out.join("post-notification-barrier.aoww"))
            == full(&reference, &out.join("reference-post-notification-barrier.aoww")),
        "barrier transports exactly the witnessed notification, with no other saved-state change"
    );
    assert_eq!(crate::sim::world_day::checksum(&app.world), crate::sim::world_day::checksum(&reference));
    report["event_notification_transport"] = serde_json::json!({"kind":"EventAnswered","country":player,"event":event,"option":option,
        "day":reference.day,"count":delivered.len(),"language":app.ui.loc.language,"raw_title":raw_title,"from_name":from_name,"prechoice_modal_title":expected_title,"news":expected_news,"post_barrier_full_header_equal":true});
    drop(reference);
    drop(reference_runtime);
    // Retain an actual reader + one/eight continuation witness after both actions.
    let raw = full(&app.world, &out.join("journey-end.aoww"));
    let mut one = (*app.world).clone();
    crate::testkit::load_complete(&mut one, raw.clone()).unwrap();
    assert!(full(&one, &out.join("journey-end-reader.aoww")) == raw);
    let mut eight = one.clone();
    for (w, n) in [(&mut one, 1), (&mut eight, 8)] {
        let progress = rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()
            .unwrap()
            .install(|| crate::player::advance_days_atomically(w, Some(player), 1, &|_, _| false))
            .unwrap();
        assert_eq!(progress.advanced, 1);
        crate::player::Runtime::from_world(w).changed(w);
    }
    let ticket = app.sim.advance_paused(1);
    sync(&mut app);
    app.frame();
    assert!(app.sim.published.lock().unwrap().completed_ticket >= ticket);
    assert!(full(&one, &out.join("continued-one.aoww")) == full(&eight, &out.join("continued-eight.aoww")));
    assert!(full(&app.world, &out.join("continued-runner.aoww")) == full(&one, &out.join("continued-reference.aoww")));
    assert_eq!(crate::sim::world_day::checksum(&app.world), crate::sim::world_day::checksum(&eight));
    assert!(app.window.is_none() && app.automation.is_none() && !app.audio.started());
    assert_eq!(app.player, player);
    assert_eq!(app.ui.art_mode(), art_mode);
    report["complete_header_equal"] = true.into();
    report["continuation_one_eight_equal"] = true.into();
    report["state"] = "TWO_MIO_EVENT_CELLS_COMPLETED_NOT_VISUAL_ACCEPTANCE".into();
    save_report(&report_path, &report);
}
// Daily runs keep GER x original; the other cells are the final-acceptance
// matrix (~40 s each: one isolated App child per cell, 2026-11-01 timing).
macro_rules! freshicon_mio_event_case {
    ($name:ident,$country:literal,$art:literal) => {
        #[test]
        fn $name() {
            run_freshicon_mio_event_case(concat!("gpu::ui_scale_app_integration_tests::", stringify!($name)), $country, $art);
        }
    };
    ($name:ident,$country:literal,$art:literal,slow) => {
        #[test]
        #[cfg_attr(
            not(feature = "slow-tests"),
            ignore = "freshicon acceptance matrix cell; run with --features real-data-tests,slow-tests"
        )]
        fn $name() {
            run_freshicon_mio_event_case(concat!("gpu::ui_scale_app_integration_tests::", stringify!($name)), $country, $art);
        }
    };
}
freshicon_mio_event_case!(freshicon_v219_ger_original_mio_event_actual_player_offscreen, "GER", "original");
freshicon_mio_event_case!(freshicon_v219_ger_pack_mio_event_actual_player_offscreen, "GER", "pack", slow);
freshicon_mio_event_case!(freshicon_v219_ger_placeholder_mio_event_actual_player_offscreen, "GER", "placeholder", slow);
freshicon_mio_event_case!(freshicon_v219_eng_original_mio_event_actual_player_offscreen, "ENG", "original", slow);
freshicon_mio_event_case!(freshicon_v219_eng_pack_mio_event_actual_player_offscreen, "ENG", "pack", slow);
freshicon_mio_event_case!(freshicon_v219_eng_placeholder_mio_event_actual_player_offscreen, "ENG", "placeholder", slow);
freshicon_mio_event_case!(freshicon_v219_chi_original_mio_event_actual_player_offscreen, "CHI", "original", slow);
freshicon_mio_event_case!(freshicon_v219_chi_pack_mio_event_actual_player_offscreen, "CHI", "pack", slow);
freshicon_mio_event_case!(freshicon_v219_chi_placeholder_mio_event_actual_player_offscreen, "CHI", "placeholder", slow);
