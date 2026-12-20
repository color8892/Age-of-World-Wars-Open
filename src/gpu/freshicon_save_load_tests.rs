// cfg(test), real-data App module; two save/load cells per independent child.
fn run_freshicon_save_load_case(name: &'static str, country: &str, art: &str) {
    const MARKER: &str = "AOWW_FRESHICON_V219_SAVE_LOAD_CHILD";
    assert!(["GER", "ENG", "CHI"].contains(&country));
    let art_mode = assets::art::ArtMode::parse(art).expect("explicit art mode");
    if std::env::var(MARKER).as_deref() != Ok(name) {
        // Same parent lane as all nine F-key cases. The exact-name child bypass
        // precedes this lock; children cannot wait on their own blocked parent.
        let _lane = FRESHICON_FKEYS_PARENT_LANE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let base = std::env::var_os("AOWW_FRESHICON_OUTPUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("aoww-freshicon-v219"));
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(base).unwrap();
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let out = base.join(format!("{country}-{art}-save-load-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&out).expect("new unique case evidence directory");
        let game = std::fs::canonicalize(crate::testkit::game_dir().expect("native data required")).unwrap();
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
            .env("AOWW_AUDIO_DRIVER", "dummy")
            .env("AOWW_REQUIRE_DATA", "1")
            .env_remove("AOWW_ASSET_LOG")
            .output()
            .expect("isolated save/load child");
        std::fs::write(out.join("child.stdout.log"), &child.stdout).unwrap();
        std::fs::write(out.join("child.stderr.log"), &child.stderr).unwrap();
        let child_ok = child.status.success()
            && String::from_utf8_lossy(&child.stdout)
                .lines()
                .any(|l| l.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;"));
        let cells = std::fs::read(out.join("cells.json")).ok().and_then(|v| serde_json::from_slice::<serde_json::Value>(&v).ok());
        let membership = cells.as_ref().is_some_and(|r| {
            r["state"] == "TWO_SAVE_LOAD_CELLS_COMPLETED_NOT_VISUAL_ACCEPTANCE"
                && r["test_name"] == name
                && r["country"] == country
                && r["art"] == art
                && r["mount_validation"] == "NORMAL_DLC_MOUNT_FINGERPRINT_VALIDATED"
                && r["enabled_dlcs"].as_array().is_some_and(|v| v.len() == 39)
                && r["save_feedback"] == "Saved"
                && r["load_feedback"] == "Loaded"
                && r["complete_header_equal"] == true
                && r["continuation_one_eight_equal"] == true
                && r["cells"].as_array().is_some_and(|v| {
                    v.len() == 2
                        && v.iter().zip(["save", "load"]).all(|(c, kind)| {
                            c["id"] == format!("{country}-{art}-{kind}") && c["runtime"] == "ACTUAL_APP_POINTER_TEXT_FRAME_RECORDED"
                        })
                })
        });
        let receipt = serde_json::json!({"state":if child_ok&&membership{"CHILD_COMPLETED_SOURCE_FIXTURE_NOT_VISUAL_ACCEPTANCE"}else{"FAILED"},
            "case":name,"country":country,"art":art,"child_status":child.status.to_string(),"child_exact_one_passed":child_ok,
            "two_exact_cells":membership,"stdout_sha256":aoww_core::sha256_hex(&child.stdout),"stderr_sha256":aoww_core::sha256_hex(&child.stderr),
            "desktop":"HOLD","actual_audio":"NOT_OPENED","matrix_297":"NOT_CLAIMED"});
        std::fs::write(out.join("parent-receipt.json"), serde_json::to_vec_pretty(&receipt).unwrap()).unwrap();
        assert!(child_ok && membership, "save/load child failed; complete evidence at {}", out.display());
        return;
    }
    fn key(app: &mut App, code: KeyCode) {
        assert!(!app.keys.contains(&code));
        app.input_key(code, ElementState::Pressed, None, false);
        app.input_key(code, ElementState::Released, None, false);
        assert!(!app.keys.contains(&code));
    }
    fn write_report(path: &Path, r: &serde_json::Value) {
        std::fs::write(path, serde_json::to_vec_pretty(r).unwrap()).unwrap();
    }
    fn full(world: &World, path: &Path) -> Vec<u8> {
        crate::sim::save_state::save_to(world, path).expect("independent full Header reference writer");
        crate::save::read(path).unwrap()
    }
    fn capture(app: &mut App, out: &Path, prefix: &str) -> serde_json::Value {
        let previous = app.rendered_frame;
        app.overlay_dirty = true;
        app.frame();
        assert!(app.rendered_frame > previous);
        assert!(app.window.is_none() && app.automation.is_none() && !app.audio.started());
        let controls =
            app.ui.hits.iter().map(|h| serde_json::json!({"name":h.name,"rect":[h.rect.x,h.rect.y,h.rect.w,h.rect.h]})).collect::<Vec<_>>();
        let image = app.renderer.as_mut().unwrap().capture().expect("actual App renderer readback");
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
            "player_id":app.player,"human_country":app.world.session.human_country,"actual_art":format!("{:?}",app.ui.art_mode()),"controls":controls,"labels":app.ui.labels.iter().map(|(t,_)|t.clone()).collect::<Vec<_>>(),
            "runtime":"ACTUAL_APP_POINTER_TEXT_FRAME_RECORDED","visual_acceptance":"NOT_REVIEWED"})
    }
    let out = std::fs::canonicalize(std::env::var_os("AOWW_FRESHICON_CASE_OUTPUT").expect("child explicit evidence path")).unwrap();
    let report_path = out.join("cells.json");
    let mut report = serde_json::json!({"schema":1,"state":"PREPARING","test_name":name,"country":country,"art":art,
        "scope":"actual_App_RendererNone_input_not_desktop","save_version":crate::save::version(),"cells":[{"id":format!("{country}-{art}-save"),"runtime":"NOT_RUN"},{"id":format!("{country}-{art}-load"),"runtime":"NOT_RUN"}],"visual_acceptance":"NOT_REVIEWED",
        "source_unit_sha256":aoww_core::sha256_hex(include_bytes!("freshicon_save_load_tests.rs")),"compiled_gpu_mod_sha256":aoww_core::sha256_hex(include_bytes!("mod.rs")),"desktop":"HOLD","audio":"HOLD_NO_START_AUDIO"});
    write_report(&report_path, &report);
    let dir = crate::testkit::game_dir().expect("real native data mandatory; never skip");
    let mounted = crate::data_mount::mount(&dir).expect("normal production DLC mount");
    mounted.fingerprint.validate().unwrap();
    assert_eq!(mounted.fingerprint.schema, 1);
    let mut enabled = mounted.enabled.iter().cloned().collect::<Vec<_>>();
    enabled.sort();
    assert_eq!(enabled.len(), 39, "current native all-DLC qualification; do not substitute a smaller mount");
    assert_eq!(enabled, mounted.fingerprint.enabled_dlcs);
    report["enabled_dlcs"] = serde_json::json!(enabled);
    report["mounted_data_fingerprint"] = serde_json::from_str::<serde_json::Value>(&aoww_core::data_mount::fingerprint::fingerprint_to_json_string(&mounted.fingerprint).expect("public fingerprint serializes")).expect("fingerprint JSON parses");
    report["source_root"] = mounted.source_root.to_string_lossy().into_owned().into();
    report["mounted_root"] = mounted.root.to_string_lossy().into_owned().into();
    report["mount_validation"] = "NORMAL_DLC_MOUNT_FINGERPRINT_VALIDATED".into();
    write_report(&report_path, &report);
    let settings = out.join("settings.txt");
    Config { autosave_days: 0, corner_scrolling: false, ..Config::default() }.save(&settings).unwrap();
    let art_dir = std::fs::canonicalize(std::env::var_os("AOWW_FRESHICON_ART_DIR").unwrap()).unwrap();
    let mut app = offscreen_app_case(&mounted.root, &settings, country, art_mode, &art_dir); // The one existing initializer.
    let saves = out.join("player-saves");
    assert!(!saves.exists());
    app.test_save_root = Some(saves.clone());
    assert_eq!(app.game_dir, mounted.root);
    assert_eq!(app.data.data_fingerprint, mounted.fingerprint);
    assert_eq!(app.data.installed_dlcs, mounted.enabled);
    assert_eq!(app.ui.art_mode(), art_mode);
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
    assert!(app.window.is_none() && app.automation.is_none() && !app.audio.started());
    assert!(app.snap.player_event.is_none() && app.snap.operative_event.is_none());
    assert!(crate::query::presentation::held_provinces(&app.snap, player) > 0);
    let saved_world = (*app.world).clone();
    let initial = full(&saved_world, &out.join("reference-initial.aoww"));
    let base_revision = crate::query::client::player_command_revision(&app.world);
    let save_usage = out.join("save.assets.tsv");
    assets::usage_log::begin_case(&save_usage).unwrap();
    let mut usage = CaseUsage(true);
    key(&mut app, KeyCode::Escape);
    app.frame();
    assert!(app.ingame_menu);
    click_physical_control(&mut app, "menu_save_button");
    app.frame();
    assert!(!app.ingame_menu);
    assert_eq!(app.save_dialog.as_ref().unwrap().mode, save_ui::Mode::Save);
    assert!(app.save_dialog.as_ref().unwrap().entries.is_empty(), "isolated hook must not scan actual saves/cwd");
    while !app.save_dialog.as_ref().unwrap().name.is_empty() {
        key(&mut app, KeyCode::Backspace);
    }
    let save_name = format!("{country}_{art}_v219_journey");
    app.input_text(&save_name).expect("normal editable text input route");
    app.frame();
    assert_eq!(app.save_dialog.as_ref().unwrap().name, save_name);
    let path = saves.join(format!("{save_name}.aoww"));
    assert_eq!(app.save_dialog.as_ref().unwrap().target(), Some(path.clone()));
    assert!(!path.exists());
    assert!(app.ui.labels.iter().any(|(label, _)| label.contains(&save_name)), "typed name must actually draw");
    report["cells"][0] = capture(&mut app, &out, &format!("{country}-{art}-save"));
    assets::usage_log::finish_case().unwrap();
    usage.0 = false;
    let log = std::fs::read_to_string(&save_usage).unwrap();
    assert!(log.lines().any(|l| l.starts_with("sprite\t")));
    report["cells"][0]["usage"] = serde_json::json!({"path":save_usage,"sha256":aoww_core::sha256_hex(log.as_bytes())});
    write_report(&report_path, &report);
    app.test_file_result = None;
    click_physical_control(&mut app, "savedlg_confirm");
    sync(&mut app);
    app.frame();
    assert!(app.save_dialog.is_none());
    assert_eq!(app.test_file_result.as_ref(), Some(&Ok(path.to_string_lossy().into_owned())));
    let save_ticket = app.sim.published.lock().unwrap().completed_ticket;
    let save_notice = app.ui.loc.template("ENGINE_SAVE_OK", &[("PATH", &path.to_string_lossy())]);
    assert_eq!(
        app.notice.as_ref().map(|v| v.0.as_str()),
        Some(save_notice.as_str()),
        "actual Saved variant must reach the App notice consumer"
    );
    report["save_notice"] = save_notice.into();
    let saved = crate::save::read(&path).expect("actual UI/runner save file, not the reference path");
    assert!(saved == initial, "GUI save must equal entire current Header reference");
    assert_eq!(&saved[..5], b"AOWWS");
    assert_eq!(u32::from_le_bytes(saved[5..9].try_into().unwrap()), crate::save::version());
    let mut check = saved_world.clone();
    crate::testkit::load_complete(&mut check, saved.clone()).expect("complete current Header reader");
    assert!(full(&check, &out.join("reference-reader.aoww")) == saved);
    report["save_feedback"] = "Saved".into();
    report["save_path"] = path.to_string_lossy().into_owned().into();
    report["saved_file_sha256"] = aoww_core::sha256_hex(&saved).into();
    assert_eq!(
        crate::query::client::player_command_revision(&app.world),
        base_revision,
        "file save does not fabricate a gameplay command revision"
    );
    // Real runner advance creates a distinguishable later world before loading.
    let mutate_ticket = app.sim.advance_paused(1);
    sync(&mut app);
    app.frame();
    assert!(app.sim.published.lock().unwrap().completed_ticket >= mutate_ticket);
    assert_eq!(app.world.day, saved_world.day + 1);
    assert!(
        app.snap.player_event.is_none() && app.snap.operative_event.is_none(),
        "this native journey needs an unblocked menu after its single real day; never dismiss an event privately"
    );
    let previous_revision = crate::query::client::player_command_revision(&app.world);
    assert!(previous_revision > base_revision);
    let load_usage = out.join("load.assets.tsv");
    assets::usage_log::begin_case(&load_usage).unwrap();
    let mut usage = CaseUsage(true);
    key(&mut app, KeyCode::Escape);
    app.frame();
    assert!(app.ingame_menu);
    click_physical_control(&mut app, "menu_load_button");
    app.frame();
    let dialog = app.save_dialog.as_ref().unwrap();
    assert_eq!(dialog.mode, save_ui::Mode::Load);
    assert_eq!(dialog.entries.len(), 1);
    assert_eq!(dialog.entries[0].path, path);
    assert_eq!(dialog.entries[0].name, save_name);
    assert_eq!(dialog.selected, None);
    click_physical_control(&mut app, "savedlg_row_0");
    app.frame();
    assert_eq!(app.save_dialog.as_ref().unwrap().selected, Some(0));
    report["cells"][1] = capture(&mut app, &out, &format!("{country}-{art}-load"));
    assets::usage_log::finish_case().unwrap();
    usage.0 = false;
    let log = std::fs::read_to_string(&load_usage).unwrap();
    assert!(log.lines().any(|l| l.starts_with("sprite\t")));
    report["cells"][1]["usage"] = serde_json::json!({"path":load_usage,"sha256":aoww_core::sha256_hex(log.as_bytes())});
    write_report(&report_path, &report);
    let ui_revision = app.control_tree.revision;
    let load_version = app.seen_version;
    app.test_file_result = None;
    click_physical_control(&mut app, "savedlg_confirm");
    sync(&mut app);
    app.frame();
    assert_eq!(app.test_file_result.as_ref(), Some(&Ok(path.to_string_lossy().into_owned())));
    assert!(app.save_dialog.is_none() && !app.ingame_menu);
    let load_ticket = app.sim.published.lock().unwrap().completed_ticket;
    assert!(load_ticket > save_ticket);
    let load_notice = app.ui.loc.template("ENGINE_LOAD_OK", &[("PATH", &path.to_string_lossy())]);
    assert_eq!(
        app.notice.as_ref().map(|v| v.0.as_str()),
        Some(load_notice.as_str()),
        "actual Loaded variant must reach the App notice consumer"
    );
    report["load_notice"] = load_notice.into();
    assert_eq!(app.world.day, saved_world.day);
    assert!(app.seen_version > load_version);
    assert!(app.control_tree.revision > ui_revision);
    assert_eq!(app.player, player);
    assert_eq!(app.front.country, country);
    assert_eq!(app.world.session.human_country, Some(player));
    assert_eq!(app.sim.player.load(Ordering::Relaxed), u32::from(player));
    assert!(app.selection.is_empty());
    assert!(!app.player_ui_actions.busy());
    assert!(app.window.is_none() && app.automation.is_none() && !app.audio.started());
    assert_eq!(app.ui.art_mode(), art_mode);
    // Model only the existing documented load-session reconciliation for an
    // independent full-byte comparator; do NOT replace the App or runner World.
    let mut expected = check;
    let _ = crate::sim::world_commands::apply_commands(&mut expected, &[crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: crate::sim::CountryId(player) }), crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: crate::sim::CountryId(player) })]);
    let mut runtime = crate::player::Runtime::from_world(&expected);
    runtime.revision = previous_revision;
    runtime.loaded(&mut expected);
    let current_revision = crate::query::client::player_command_revision(&app.world);
    assert!(current_revision > previous_revision);
    assert_eq!(current_revision, runtime.revision);
    assert_eq!(app.sim.published.lock().unwrap().player_revision, current_revision);
    let actual = full(&app.world, &out.join("actual-after-gui-load.aoww"));
    let expected_bytes = full(&expected, &out.join("reference-after-load.aoww"));
    assert!(actual == expected_bytes, "actual GUI load differs from complete Header plus real session revision reconciliation");
    assert_eq!(crate::sim::world_day::checksum(&app.world), crate::sim::world_day::checksum(&expected));
    report["load_feedback"] = "Loaded".into();
    report["complete_header_equal"] = true.into();
    let mut eight = expected.clone();
    let one_pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight_pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    for (world, pool) in [(&mut expected, &one_pool), (&mut eight, &eight_pool)] {
        let progress = pool.install(|| crate::player::advance_days_atomically(world, Some(player), 1, &|_, _| false)).unwrap();
        assert_eq!(progress.advanced, 1);
        let mut runtime = crate::player::Runtime::from_world(world);
        runtime.changed(world);
    }
    let continue_ticket = app.sim.advance_paused(1);
    sync(&mut app);
    app.frame();
    assert!(app.sim.published.lock().unwrap().completed_ticket >= continue_ticket);
    let left = full(&expected, &out.join("reference-continued-one.aoww"));
    let right = full(&eight, &out.join("reference-continued-eight.aoww"));
    let actual = full(&app.world, &out.join("actual-continued.aoww"));
    assert!(left == right && left == actual, "entire Header continuation after GUI load must match1/8 and runner");
    assert_eq!(crate::sim::world_day::checksum(&app.world), crate::sim::world_day::checksum(&eight));
    assert!(crate::save::read(&path).unwrap() == saved, "continuation cannot overwrite the named save");
    assert!(app.window.is_none() && app.automation.is_none() && !app.audio.started());
    assert_eq!(std::fs::read_dir(&saves).unwrap().count(), 1);
    assert_eq!(app.test_save_root.as_ref(), Some(&saves));
    assert_eq!(app.test_settings_path.as_ref(), Some(&settings));
    report["continuation_one_eight_equal"] = true.into();
    report["player_id"] = player.into();
    report["revision_before_load"] = previous_revision.into();
    report["revision_after_load"] = current_revision.into();
    report["actual_tickets"] = serde_json::json!({"save_barrier":save_ticket,"mutation_advance":mutate_ticket,"load_barrier":load_ticket,"continuation_advance":continue_ticket});
    report["state"] = "TWO_SAVE_LOAD_CELLS_COMPLETED_NOT_VISUAL_ACCEPTANCE".into();
    write_report(&report_path, &report);
}
// Daily runs keep GER x original; the other cells are the final-acceptance
// matrix (~40 s each: one isolated App child per cell, 2026-11-01 timing).
macro_rules! freshicon_save_load_case {
    ($name:ident,$country:literal,$art:literal) => {
        #[test]
        fn $name() {
            run_freshicon_save_load_case(concat!("gpu::ui_scale_app_integration_tests::", stringify!($name)), $country, $art);
        }
    };
    ($name:ident,$country:literal,$art:literal,slow) => {
        #[test]
        #[cfg_attr(not(feature = "slow-tests"), ignore = "freshicon acceptance matrix cell; run with --features real-data-tests,slow-tests")]
        fn $name() {
            run_freshicon_save_load_case(concat!("gpu::ui_scale_app_integration_tests::", stringify!($name)), $country, $art);
        }
    };
}
freshicon_save_load_case!(freshicon_v219_ger_original_save_load_actual_player_offscreen, "GER", "original");
freshicon_save_load_case!(freshicon_v219_ger_pack_save_load_actual_player_offscreen, "GER", "pack", slow);
freshicon_save_load_case!(freshicon_v219_ger_placeholder_save_load_actual_player_offscreen, "GER", "placeholder", slow);
freshicon_save_load_case!(freshicon_v219_eng_original_save_load_actual_player_offscreen, "ENG", "original", slow);
freshicon_save_load_case!(freshicon_v219_eng_pack_save_load_actual_player_offscreen, "ENG", "pack", slow);
freshicon_save_load_case!(freshicon_v219_eng_placeholder_save_load_actual_player_offscreen, "ENG", "placeholder", slow);
freshicon_save_load_case!(freshicon_v219_chi_original_save_load_actual_player_offscreen, "CHI", "original", slow);
freshicon_save_load_case!(freshicon_v219_chi_pack_save_load_actual_player_offscreen, "CHI", "pack", slow);
freshicon_save_load_case!(freshicon_v219_chi_placeholder_save_load_actual_player_offscreen, "CHI", "placeholder", slow);
