// cfg(test), included only with real-data-tests inside the existing native App test module.
// Nine exact tests are independent processes; Root initially selects GER/original only.
static FRESHICON_FKEYS_PARENT_LANE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn sync(app: &mut App) {
    let ticket = app.sim.barrier();
    let started = Instant::now();
    while app.sim.published.lock().unwrap().completed_ticket < ticket {
        assert!(started.elapsed() < Duration::from_secs(10), "runner publication timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
    app.sync_simulation();
}
struct CaseUsage(bool);
impl Drop for CaseUsage {
    fn drop(&mut self) {
        if self.0 {
            let _ = assets::usage_log::finish_case();
        }
    }
}
fn run_freshicon_fkeys_case(name: &'static str, country: &str, art: &str) {
    const MARKER: &str = "AOWW_FRESHICON_V219_FKEYS_CHILD";
    assert!(["GER", "ENG", "CHI"].contains(&country));
    assets::art::ArtMode::parse(art).expect("explicit supported art mode");
    if std::env::var(MARKER).as_deref() != Ok(name) {
        let _parent_lane = FRESHICON_FKEYS_PARENT_LANE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let base = std::env::var_os("AOWW_FRESHICON_OUTPUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("aoww-freshicon-v219"));
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(base).unwrap();
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let out = base.join(format!("{country}-{art}-fkeys-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&out).expect("fresh evidence directory");
        let game = std::fs::canonicalize(crate::testkit::game_dir().expect("explicit native data required")).unwrap();
        let art_root = std::env::var_os("AOWW_FRESHICON_ART_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("art"));
        let art_root = std::fs::canonicalize(art_root).expect("existing repository or explicit art root");
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--test-threads=1", "--nocapture"])
            .env(MARKER, name)
            .env("AOWW_FRESHICON_CASE_OUTPUT", &out)
            .env("AOWW_DATA_DIR", &game)
            .env("AOWW_FRESHICON_ART_DIR", &art_root)
            .env("AOWW_AUDIO_DRIVER", "dummy")
            .env_remove("AOWW_ASSET_LOG")
            .output()
            .expect("isolated offscreen child");
        std::fs::write(out.join("child.stdout.log"), &child.stdout).unwrap();
        std::fs::write(out.join("child.stderr.log"), &child.stderr).unwrap();
        let stdout = String::from_utf8_lossy(&child.stdout);
        let child_ok = child.status.success()
            && stdout.lines().any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;"));
        let cells = std::fs::read(out.join("cells.json")).ok().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        let membership_ok = cells.as_ref().is_some_and(|c| {
            c["state"] == "TEN_KEY_ROUTES_RECORDED_NOT_VISUAL_ACCEPTANCE"
                && c["country"] == country
                && c["art"] == art
                && c["test_name"] == name
                && c["overlay_regression"]["state"] == "ACTUAL_APP_SUPPLY_LEGEND_AND_NOTICE_LIFECYCLE_RECORDED"
                && c["overlay_regression"]["complete_header_equal"] == true
                && c["mount_validation"] == "NORMAL_DLC_MOUNT_FINGERPRINT_VALIDATED"
                && c["mounted_data_fingerprint"]["schema"] == 1
                && c["enabled_dlcs"].as_array().is_some_and(|rows| !rows.is_empty())
                && c["enabled_dlcs"] == c["mounted_data_fingerprint"]["enabled_dlcs"]
                && c["source_root"].as_str().is_some_and(|s| !s.is_empty())
                && c["mounted_root"].as_str().is_some_and(|s| !s.is_empty())
                && c["cells"].as_array().is_some_and(|rows| {
                    rows.len() == 10
                        && rows.iter().enumerate().all(|(i, r)| {
                            r["id"] == format!("{country}-{art}-map_f{}", i + 1)
                                && r["runtime"] == "ACTUAL_KEY_ROUTE_AND_OFFSCREEN_FRAME_RECORDED"
                                && r["complete_header_equal"] == true
                                && r["core_colour_render_equal"] == true
                        })
                })
        });
        let passed = child_ok && membership_ok;
        let receipt = serde_json::json!({"schema":2,"case":name,"country":country,"art":art,
            "game_root":game,"art_root":art_root,"child_status":child.status.to_string(),
            "child_actual_mount":cells.as_ref().map(|c|serde_json::json!({"raw_requested_root":c.get("raw_requested_root"),
                "source_root":c.get("source_root"),"mounted_root":c.get("mounted_root"),
                "mounted_data_fingerprint":c.get("mounted_data_fingerprint"),"enabled_dlcs":c.get("enabled_dlcs"),"mount_validation":c.get("mount_validation")})),
            "child_exact_one_passed":child_ok,"ten_exact_completed_cells":membership_ok,
            "state":if passed{"CHILD_COMPLETED_SOURCE_FIXTURE_NOT_VISUAL_ACCEPTANCE"}else{"FAILED"},
            "stdout_sha256":aoww_core::sha256_hex(&child.stdout),"stderr_sha256":aoww_core::sha256_hex(&child.stderr),
            "desktop":"HOLD","actual_audio":"NOT_OPENED","coverage_90":"NOT_CLAIMED"});
        std::fs::write(out.join("parent-receipt.json"), serde_json::to_vec_pretty(&receipt).unwrap()).unwrap();
        assert!(passed, "isolated F-key fixture failed; raw evidence at {} (status {})", out.display(), child.status);
        return;
    }
    fn key(app: &mut App, code: KeyCode) {
        assert!(!app.keys.contains(&code));
        app.input_key(code, ElementState::Pressed, None, false);
        assert!(app.keys.contains(&code), "actual pressed path records key");
        app.input_key(code, ElementState::Released, None, false);
        assert!(!app.keys.contains(&code), "actual release path clears key");
    }
    fn full(world: &World, path: &Path) -> Vec<u8> {
        crate::sim::save_state::save_to(world, path).expect("complete current Header writer");
        crate::save::read(path).unwrap()
    }
    fn manifest(path: &Path, value: &serde_json::Value) {
        std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
    }
    fn legend_text_pixels(ui: &mut Ui, size: (u32, u32)) -> serde_json::Value {
        let keys = [
            "ENGINE_SUPPLY_LEGEND_TITLE",
            "ENGINE_SUPPLY_LEGEND_OPEN",
            "ENGINE_SUPPLY_LEGEND_DISCONNECTED",
            "ENGINE_SUPPLY_LEGEND_BOMBED",
            "ENGINE_SUPPLY_LEGEND_CONVERTING",
            "ENGINE_SUPPLY_MOTORIZATION_HELP",
        ];
        let expected = keys.map(|key| ui.loc.text(key));
        let font = ui.font("hoi_16mbs").expect("native legend font");
        for text in &expected {
            assert!(
                text.chars().filter(|c| c.is_ascii_alphabetic() || (*c as u32) >= 0x2e80).all(|c| font.glyphs.contains_key(&(c as u32))),
                "native language font lacks legend glyphs: {text}"
            );
        }
        let prior = ui.labels.len();
        let mut actual = Image::new(size.0, size.1);
        supply::draw_rail_legend(ui, &mut actual);
        let labels = ui.labels[prior..].to_vec();
        assert_eq!(labels.len(), 6, "five localized legend labels plus retained help");
        for ((text, _), want) in labels.iter().zip(&expected) {
            assert_eq!(text, want);
        }
        let title = labels[0].1;
        let help = labels[5].1;
        let background =
            assets::ui::Rect { x: title.x - 10.0, y: title.y - 6.0, w: title.w + 20.0, h: help.y + help.h + 8.0 - (title.y - 6.0) };
        let mut blank = Image::new(size.0, size.1);
        ui.draw_surface_sprite(&mut blank, "GFX_mini_tooltip", 1, background);
        let mut changed = Vec::new();
        for (text, rect) in &labels {
            assert!(rect.x >= 0.0 && rect.y >= 0.0 && rect.x + rect.w <= size.0 as f32 && rect.y + rect.h <= size.1 as f32);
            let mut pixels = 0usize;
            for y in rect.y.floor() as u32..(rect.y + rect.h).ceil().min(size.1 as f32) as u32 {
                for x in rect.x.floor() as u32..(rect.x + rect.w).ceil().min(size.0 as f32) as u32 {
                    if actual.pixel(x, y) != blank.pixel(x, y) {
                        pixels += 1;
                    }
                }
            }
            assert!(pixels > 0, "legend text must paint real font pixels, not only labels metadata: {text}");
            changed.push(pixels);
        }
        for (index, color) in [[26, 20, 17, 255], [158, 31, 25, 255], [250, 123, 18, 255], [91, 153, 240, 255]].into_iter().enumerate() {
            let rect = labels[index + 1].1;
            let mut sample = false;
            for y in rect.y.floor() as u32..(rect.y + rect.h).ceil().min(size.1 as f32) as u32 {
                for x in 24..48 {
                    sample |= actual.pixel(x, y) == color;
                }
            }
            assert!(sample, "each original four railway samples remains visible");
        }
        ui.labels.truncate(prior);
        serde_json::json!({"language":ui.loc.language,"localized_labels":expected,"changed_glyph_pixels":changed,"colored_rows":4})
    }
    fn overlap(a: assets::ui::Rect, b: assets::ui::Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }
    let out = PathBuf::from(std::env::var_os("AOWW_FRESHICON_CASE_OUTPUT").expect("isolated child output"));
    assert!(out.is_absolute(), "evidence path must not depend on current working directory");
    let cells = [
        (KeyCode::F1, MapMode::Political),
        (KeyCode::F2, MapMode::Naval),
        (KeyCode::F3, MapMode::Air),
        (KeyCode::F4, MapMode::Supply),
        (KeyCode::F5, MapMode::Terrain),
        (KeyCode::F6, MapMode::Resistance),
        (KeyCode::F7, MapMode::Compliance),
        (KeyCode::F8, MapMode::Resources),
        (KeyCode::F9, MapMode::Infrastructure),
        (KeyCode::F10, MapMode::Factions),
    ];
    let report_path = out.join("cells.json");
    let mut report = serde_json::json!({"schema":2,"scope":"actual_App_RendererNone_input_not_desktop",
        "country":country,"art":art,"fallback_country":null,"visual_acceptance":"NOT_REVIEWED",
        "desktop":"HOLD","audio":"HOLD_NO_START_AUDIO","state":"PREPARING","save_version_scope":"current_reader","save_version":crate::save::version(),"test_name":name,
        "source_unit_sha256":aoww_core::sha256_hex(include_bytes!("freshicon_fkeys_tests.rs")),
        "compiled_gpu_mod_sha256":aoww_core::sha256_hex(include_bytes!("mod.rs")),
        "cells":(1..=10).map(|n|serde_json::json!({"id":format!("{country}-{art}-map_f{n}"),"runtime":"NOT_RUN"})).collect::<Vec<_>>()});
    manifest(&report_path, &report);
    let dir = crate::testkit::game_dir().expect("native data required");
    report["raw_requested_root"] = dir.to_string_lossy().into_owned().into();
    manifest(&report_path, &report);
    // Match entry::mount_game: every data, GUI, gfx and localisation loader
    // receives the same real resolved tree, never raw base UI plus merged data.
    let mounted = crate::data_mount::mount(&dir).expect("normal native DLC mount required");
    mounted.fingerprint.validate().expect("valid native data fingerprint required");
    assert_eq!(mounted.fingerprint.schema, 1, "synthetic/default fingerprint is not native evidence");
    let mut enabled = mounted.enabled.iter().cloned().collect::<Vec<_>>();
    enabled.sort();
    assert!(!enabled.is_empty(), "native fixture requires actually enabled DLCs");
    assert_eq!(enabled, mounted.fingerprint.enabled_dlcs, "mounted qualification and fingerprint must agree");
    report["source_root"] = mounted.source_root.to_string_lossy().into_owned().into();
    report["mounted_root"] = mounted.root.to_string_lossy().into_owned().into();
    report["mounted_data_fingerprint"] = serde_json::from_str::<serde_json::Value>(
        &aoww_core::data_mount::fingerprint::fingerprint_to_json_string(&mounted.fingerprint).expect("public fingerprint serializes"),
    )
    .expect("fingerprint JSON parses");
    report["enabled_dlcs"] = serde_json::json!(enabled);
    report["mount_validation"] = "NORMAL_DLC_MOUNT_FINGERPRINT_VALIDATED".into();
    manifest(&report_path, &report);
    let settings = out.join("settings.txt");
    Config { autosave_days: 0, corner_scrolling: false, ..Config::default() }.save(&settings).unwrap();
    let art_dir = std::fs::canonicalize(std::env::var_os("AOWW_FRESHICON_ART_DIR").expect("child explicit art root")).unwrap();
    let art_mode = assets::art::ArtMode::parse(art).unwrap();
    let mut app = offscreen_app_case(&mounted.root, &settings, country, art_mode, &art_dir);
    assert_eq!(app.game_dir, mounted.root, "all presentation loaders use mounted root");
    assert_eq!(app.data.data_fingerprint, mounted.fingerprint, "World/GameData and UI share the mount");
    assert_eq!(app.data.installed_dlcs, mounted.enabled, "data qualification matches actual enabled set");
    assert_eq!(app.ui.art_mode(), art_mode);
    assert!(!app.audio.started(), "no audio worker/device in offscreen fixture");
    assert!(app.window.is_none() && app.automation.is_none());
    let player = crate::query::presentation::country_catalog_id(&app.data, country).unwrap();
    assert_eq!(app.player, player);
    assert_eq!(app.front.country, country);
    // Actual session route establishes the current human country/manual focus
    // and positions the camera at its real capital. No app.mode assignment.
    app.start_game();
    sync(&mut app);
    assert_eq!(app.player, player);
    assert_eq!(app.world.session.human_country, Some(player));
    assert_eq!(app.sim.player.load(Ordering::Relaxed), player as u32);
    assert!(app.sim.paused.load(Ordering::Relaxed));
    assert_eq!(app.screen, frontend::Screen::Game);
    assert!(!app.ingame_menu && !app.help && !app.audio.open && app.settings.is_none() && app.save_dialog.is_none());
    assert!(app.snap.player_event.is_none() && app.snap.operative_event.is_none());
    let held = crate::query::presentation::held_provinces(&app.snap, player);
    let own_units = crate::query::presentation::owned_unit_ids(&app.snap, player);
    assert!(held > 0 && !own_units.is_empty(), "positive fixture requires actual selected-country territory and units");
    let navy_air = crate::query::presentation::navy_air_panel(&app.world, player);
    let occupation = crate::query::government::occupation_panel(&app.world, &app.snap, player);
    let supply_hubs = crate::query::app::supply_hub_positions(&app.world, &app.snap, player);
    let faction = crate::query::presentation::faction_panel(&crate::query::RULES, &app.world, &app.snap, &app.data, player);
    let fleet_ids = navy_air.fleets.iter().map(|r| (r.id, r.capitals, r.screens, r.submarines)).collect::<Vec<_>>();
    let wing_ids = navy_air.wings.iter().map(|r| (r.id, r.count)).collect::<Vec<_>>();
    let population = serde_json::json!({"query_player":player,"held_provinces":held,"owned_unit_ids":own_units,
        "own_fleets":navy_air.fleets.len(),"fleet_ids":fleet_ids,"own_wings":navy_air.wings.len(),"wing_ids_counts":wing_ids,"own_occupation_rows":occupation.entries.len(),
        "own_supply_hub_provinces":supply_hubs.iter().map(|r|r.0).collect::<Vec<_>>(),"own_faction_member_count":faction.as_ref().map(|r|r.members.len()),
        "source":"core query::presentation and query::government; no fallback country or injected queue"});
    let initial_path = out.join("initial.aoww");
    let initial = full(&app.world, &initial_path);
    let mut loaded = (*app.world).clone();
    crate::testkit::load_complete(&mut loaded, initial.clone()).expect("actual complete Header reader");
    assert!(full(&loaded, &out.join("initial-reader.aoww")) == initial, "complete Header roundtrip");
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&app.world));
    drop(loaded);
    report["initial_header_sha256"] = aoww_core::sha256_hex(&initial).into();
    report["initial_day"] = app.world.day.into();
    report["player_id"] = player.into();
    report["population"] = population;
    report["native_game_root"] = mounted.root.to_string_lossy().into_owned().into();
    report["art_root"] = art_dir.to_string_lossy().into_owned().into();
    report["art_definition_inputs"] = serde_json::json!(["icons.pdx", "icon-mappings.pdx", "sprite-metadata.tsv"].map(|f| {
        let p = art_dir.join(f);
        serde_json::json!({"path":p,"sha256":aoww_core::sha256_hex(&std::fs::read(&p).expect("actual art metadata"))})
    }));
    app.renderer.as_mut().unwrap().animation_time = Some(0.0);
    let (width, height) = app.config.size;
    app.input_cursor(winit::dpi::PhysicalPosition::new(width as f64 / 2.0, height as f64 / 2.0));
    for (index, (code, expected)) in cells.into_iter().enumerate() {
        report["state"] = "RUNNING".into();
        report["cells"][index]["runtime"] = "RUNNING".into();
        manifest(&report_path, &report);
        let prefix = format!("{country}-{art}-F{}", index + 1);
        let usage_path = out.join(format!("{prefix}.assets.tsv"));
        // Prime via a different real key so an ignored target press cannot pass
        // just because the App was already displaying the expected mode.
        let (prime, prime_mode) =
            if expected == MapMode::Political { (KeyCode::F2, MapMode::Naval) } else { (KeyCode::F1, MapMode::Political) };
        key(&mut app, prime);
        assert_eq!(app.mode, prime_mode);
        app.frame();
        assert!(!app.mode_changed);
        assets::usage_log::begin_case(&usage_path).expect("exclusive target-key asset scope");
        let mut usage = CaseUsage(true);
        let before_frame = app.rendered_frame;
        key(&mut app, code);
        assert_eq!(app.mode, expected);
        assert!(app.mode_changed);
        let colours = crate::query::app::province_colors(&crate::query::RULES, &app.world, &app.snap, player, expected);
        assert_eq!(colours.len(), crate::query::app::map_geometry(&app.world).num_provinces());
        let color_bytes = colours.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
        app.frame();
        assert!(app.rendered_frame > before_frame);
        assert!(!app.mode_changed);
        assert!(app.window.is_none() && app.sim.paused.load(Ordering::Relaxed));
        assert_eq!(app.player, player);
        assert_eq!(app.renderer.as_ref().unwrap().supply_mode, expected == MapMode::Supply);
        let button = MAPMODE_BUTTONS.iter().find(|(_, _, m)| *m == Some(expected)).unwrap().0;
        assert!(app.ui.hidden.contains(&format!("mapmode_button_{button}")));
        assert!(!app.ui.hidden.contains(&format!("mapmode_button_{button}_s")));
        let image = app.renderer.as_ref().unwrap().capture().expect("actual offscreen GPU capture");
        assert_eq!((image.width, image.height), app.config.size);
        // Compare the actual App frame with the same immutable renderer scene
        // after explicitly uploading the independent core query result. This
        // witnesses the displayed map-colour consumer, not only a query hash.
        let controller = crate::query::app::province_controllers(&app.world, &app.snap, &app.prov_state);
        let stripes = crate::query::app::stripe_colors(&app.world, &app.snap, expected);
        let r = app.renderer.as_mut().unwrap();
        r.update_provinces(&colours, &controller, &stripes, &app.flags);
        assert!(r.render(&app.camera, app.selected, app.hovered));
        let core_image = r.capture().expect("core-colour reference render");
        assert_eq!((core_image.width, core_image.height), (image.width, image.height));
        assert!(core_image.rgba == image.rgba, "actual App frame must already consume the expected core colours");
        drop(core_image);
        let png_path = out.join(format!("{prefix}.png"));
        let file = std::fs::OpenOptions::new().create_new(true).write(true).open(&png_path).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&image.rgba).unwrap();
        let png_bytes = std::fs::read(&png_path).unwrap();
        let decoded = assets::image::decode_png(&png_bytes).expect("capture PNG decodes");
        assert_eq!((decoded.width, decoded.height), (image.width, image.height));
        assert!(decoded.rgba == image.rgba, "PNG must preserve actual GPU readback pixels");
        drop(decoded);
        drop(image);
        assets::usage_log::finish_case().expect("same-thread case finishes without pending image IO");
        usage.0 = false;
        let log = std::fs::read_to_string(&usage_path).unwrap();
        assert!(log.lines().any(|line| line.starts_with("sprite\t")), "actual UI draws must request sprites");
        assert!(
            full(&app.world, &out.join(format!("{prefix}-world.aoww"))) == initial,
            "F-key input/render may not change any saved field"
        );
        let (empty, population_reason) = match expected {
            MapMode::Naval => (
                !navy_air.fleets.iter().any(|r| r.capitals > 0 || r.screens > 0 || r.submarines > 0),
                "actual own fleet rows with positive reported hull counts",
            ),
            MapMode::Air => (!navy_air.wings.iter().any(|r| r.count > 0), "actual own wing rows with positive aircraft counts"),
            MapMode::Supply => (supply_hubs.is_empty(), "actual own supply hub provinces"),
            MapMode::Resistance | MapMode::Compliance => (occupation.entries.is_empty(), "actual own occupation rows; no borrowed holder"),
            MapMode::Factions => {
                (faction.as_ref().is_none_or(|r| r.members.is_empty()), "actual selected-country faction membership; no fallback")
            }
            _ => (false, "native public geography/current-player territory; resource/infrastructure subrows not separately accepted"),
        };
        report["cells"][index] = serde_json::json!({"id":format!("{country}-{art}-map_f{}",index+1),"runtime":"ACTUAL_KEY_ROUTE_AND_OFFSCREEN_FRAME_RECORDED",
            "key":format!("{code:?}"),"expected_mode":expected.name(),"actual_mode":app.mode.name(),"player_id":player,"country":country,"art":art,
            "fallback_country":null,"population_state":if empty{"EMPTY_CURRENT_PLAYER_QUERY_NOT_CONTENT_ACCEPTANCE"}else{"CURRENT_PLAYER_QUERY_OBSERVED_NOT_FULL_CONTENT_ACCEPTANCE"},"population_reason":population_reason,
            "png":png_path,"png_sha256":aoww_core::sha256_hex(&std::fs::read(&png_path).unwrap()),
            "usage":usage_path,"usage_sha256":aoww_core::sha256_hex(log.as_bytes()),"core_colours_sha256":aoww_core::sha256_hex(&color_bytes),
            "pressed_then_released":true,"mode_changed_consumed":true,"rendered_frame":app.rendered_frame,
            "complete_header_equal":true,"core_colour_render_equal":true,"audio_worker_started":app.audio.started(),"actual_art":format!("{:?}",app.ui.art_mode()),"visual_acceptance":"NOT_REVIEWED","coverage_completion":"NOT_CLAIMED"});
        manifest(&report_path, &report);
    }
    report["overlay_regression"] = "RUNNING".into();
    manifest(&report_path, &report);
    // CPU controls use actual native fonts/localisation/art from the SAME mount.
    // They do not replace the App, alter its camera, or fabricate glyphs.
    let logical = app.ui_viewport().logical;
    let english_legend = legend_text_pixels(&mut app.ui, logical);
    let (mut chinese_ui, _) = new_ui(&app.game_dir, "simp_chinese");
    chinese_ui.configure_art(art_mode, &art_dir).expect("same art with native Chinese fonts");
    let chinese_legend = legend_text_pixels(&mut chinese_ui, logical);
    drop(chinese_ui);
    let help = app.ui.loc.text("ENGINE_SUPPLY_MOTORIZATION_HELP");
    let saved_scale = app.config.ui_scale;
    let saved_lock = app.config.singleplayer[2];
    // This sequence deliberately has NO prime/reset between F4/F5/F6/F7:
    // the normal per-cell priming cannot hide an incorrectly retained help.
    for (scale, locked) in [(1.0, false), (1.25, false), (1.0, true), (1.25, true)] {
        app.config.ui_scale = scale;
        app.config.singleplayer[2] = locked;
        for (code, mode) in [
            (KeyCode::F4, MapMode::Supply),
            (KeyCode::F5, MapMode::Terrain),
            (KeyCode::F6, MapMode::Resistance),
            (KeyCode::F7, MapMode::Compliance),
        ] {
            key(&mut app, code);
            assert_eq!(app.mode, mode);
            assert!(app.notice.is_none(), "changing map modes must not create a timed Supply notice");
            app.frame();
            assert!(app.hovered != 0 && !app.over_ui(), "actual current-country province remains map reachable");
            let description = app.describe(app.hovered);
            let province = app.ui.labels.iter().find(|(text, _)| *text == description).expect("actual province tooltip").1;
            if mode == MapMode::Supply {
                let legend = app.ui.labels.iter().find(|(text, _)| *text == help).expect("Supply guidance retained in actual legend").1;
                assert!(!overlap(legend, province), "Supply help and province tooltip have separate actual rectangles");
                let title = app.ui.labels.iter().find(|(text, _)| text == "Railway status").expect("actual legend title").1;
                let background = assets::ui::Rect {
                    x: title.x - 10.0,
                    y: title.y - 6.0,
                    w: title.w + 20.0,
                    h: legend.y + legend.h + 8.0 - (title.y - 6.0),
                };
                let toolbar = *app.ui.window_content_bounds.get("topbar").expect("actual native topbar layout");
                assert!(toolbar.y + toolbar.h > 62.0, "fixture must expose the original y62 overlap");
                assert!(background.y >= toolbar.y + toolbar.h + 6.0, "legend background must clear all actual toolbar buttons and labels");
                assert!(!overlap(background, toolbar), "actual legend background cannot occlude the native toolbar");
                let (button_name, button) = app
                    .ui
                    .hits
                    .iter()
                    .find(|hit| hit.name == "technology_button")
                    .map(|hit| (hit.name.clone(), hit.rect))
                    .expect("real native research toolbar control");
                assert!(!overlap(background, button));
                assert!(
                    button.x >= toolbar.x
                        && button.y >= toolbar.y
                        && button.x + button.w <= toolbar.x + toolbar.w
                        && button.y + button.h <= toolbar.y + toolbar.h
                );
                let old_background = assets::ui::Rect { x: 12.0, y: 62.0, w: 244.0, h: background.h };
                assert!(overlap(old_background, button), "chosen native control must actually intersect the old legend");
                // Hover within the old occlusion, near the control's lower edge.
                // Production is farther right and is not an occlusion witness.
                let left = button.x.max(old_background.x);
                let right = (button.x + button.w).min(old_background.x + old_background.w);
                let top = button.y.max(old_background.y);
                let bottom = (button.y + button.h).min(old_background.y + old_background.h);
                let point = Vec2::new((left + right) * 0.5, bottom - (bottom - top).min(2.0) * 0.5);
                assert!(button.contains(point.x, point.y) && old_background.contains(point.x, point.y));
                let saved_cursor = app.cursor;
                let viewport = app.ui_viewport();
                let physical = viewport.physical_rect([point.x, point.y, 0.0, 0.0]);
                app.input_cursor(winit::dpi::PhysicalPosition::new(physical[0] as f64, physical[1] as f64));
                app.frame();
                assert_eq!(app.ui.hovered.as_deref(), Some(button_name.as_str()));
                assert!(app.over_ui(), "Supply mode keeps the actual toolbar pointer route reachable");
                app.input_cursor(winit::dpi::PhysicalPosition::new(saved_cursor.x as f64, saved_cursor.y as f64));
                app.frame();
                assert!(!app.audio.started());
                for text in ["Railway status", "Open", "Disconnected", "Bombing damage", "Capture conversion"] {
                    assert!(app.ui.labels.iter().any(|(label, _)| label == text), "actual english App legend label: {text}");
                }
            } else {
                assert!(!app.ui.labels.iter().any(|(text, _)| *text == help), "Supply help is absent immediately after mode exit");
            }
        }
        // Explicit presentation fixture for a real action/error notice. Keep
        // the normal notice producer/timer; never clear it in set_mode.
        app.notice_loc("ENGINE_MIO_UNAVAILABLE", &[]);
        let message = app.ui.loc.text("ENGINE_MIO_UNAVAILABLE");
        let issued = app.notice.as_ref().unwrap().1;
        for code in [KeyCode::F4, KeyCode::F5] {
            key(&mut app, code);
            assert_eq!(app.notice.as_ref().map(|(text, at)| (text.as_str(), *at)), Some((message.as_str(), issued)));
            sync(&mut app);
            app.refresh_overlay(true);
            assert!(app.ui.labels.iter().any(|(text, _)| *text == message));
            let description = app.describe(app.hovered);
            assert!(!app.ui.labels.iter().any(|(text, _)| *text == description), "active notice has priority over province tooltip");
        }
        // Pin an already-expired UI timestamp, not a wait or forced repaint.
        // The existing frame expiry must invalidate its own cached overlay.
        app.notice.as_mut().unwrap().1 = Instant::now() - Duration::from_secs(3);
        app.overlay_dirty = false;
        app.qol_map_dirty = false;
        app.overlay_at = Instant::now();
        assert!(!app.mode_changed);
        app.frame();
        assert!(app.notice.is_none());
        assert!(!app.ui.labels.iter().any(|(text, _)| *text == message));
        let description = app.describe(app.hovered);
        assert!(app.ui.labels.iter().any(|(text, _)| *text == description), "province tooltip returns after actual notice expiry");
        assert!(!app.over_ui(), "province tooltip remains passive after recovery");
    }
    app.config.ui_scale = saved_scale;
    app.config.singleplayer[2] = saved_lock;
    key(&mut app, KeyCode::F10);
    app.frame();
    assert!(full(&app.world, &out.join("overlay-regression-world.aoww")) == initial, "overlay regression cannot change any saved field");
    report["overlay_regression"] = serde_json::json!({"state":"ACTUAL_APP_SUPPLY_LEGEND_AND_NOTICE_LIFECYCLE_RECORDED",
        "english":english_legend,"chinese":chinese_legend,"scales":[1.0,1.25],"locked":[false,true],
        "legend_clears_actual_toolbar_buttons_and_labels":true,"supply_toolbar_actual_pointer_hover":true,"supply_toolbar_old_occlusion_control":"technology_button",
        "sequential_keys_without_prime":["F4","F5","F6","F7"],"unrelated_notice_preserved":true,
        "notice_exclusive_with_province_tip":true,"expired_notice_restores_province_tip":true,"complete_header_equal":true});
    assert!(!app.audio.started());
    if let Some(stats) = app.ui.art_stats() {
        report["art_diagnostics"] = serde_json::json!({"requests":stats.requests,"cache_hits":stats.cache_hits,
            "unknown_dimensions":stats.unknown_dimensions.len(),"invalid_borders":stats.invalid_borders.len(),
            "failed_sources":stats.failed_sources.len(),"placeholders":stats.placeholders.len()});
    }
    report["state"] = "TEN_KEY_ROUTES_RECORDED_NOT_VISUAL_ACCEPTANCE".into();
    manifest(&report_path, &report);
}

// Daily runs keep GER x original; the other cells are the final-acceptance
// matrix (~40 s each: one isolated App child per cell, 2026-11-01 timing).
macro_rules! freshicon_fkeys_case {
    ($name:ident,$country:literal,$art:literal) => {
        #[test]
        fn $name() {
            run_freshicon_fkeys_case(concat!("gpu::ui_scale_app_integration_tests::", stringify!($name)), $country, $art);
        }
    };
    ($name:ident,$country:literal,$art:literal,slow) => {
        #[test]
        #[cfg_attr(
            not(feature = "slow-tests"),
            ignore = "freshicon acceptance matrix cell; run with --features real-data-tests,slow-tests"
        )]
        fn $name() {
            run_freshicon_fkeys_case(concat!("gpu::ui_scale_app_integration_tests::", stringify!($name)), $country, $art);
        }
    };
}
freshicon_fkeys_case!(freshicon_v219_ger_original_f1_f10_actual_keys_offscreen, "GER", "original");
freshicon_fkeys_case!(freshicon_v219_ger_pack_f1_f10_actual_keys_offscreen, "GER", "pack", slow);
freshicon_fkeys_case!(freshicon_v219_ger_placeholder_f1_f10_actual_keys_offscreen, "GER", "placeholder", slow);
freshicon_fkeys_case!(freshicon_v219_eng_original_f1_f10_actual_keys_offscreen, "ENG", "original", slow);
freshicon_fkeys_case!(freshicon_v219_eng_pack_f1_f10_actual_keys_offscreen, "ENG", "pack", slow);
freshicon_fkeys_case!(freshicon_v219_eng_placeholder_f1_f10_actual_keys_offscreen, "ENG", "placeholder", slow);
freshicon_fkeys_case!(freshicon_v219_chi_original_f1_f10_actual_keys_offscreen, "CHI", "original", slow);
freshicon_fkeys_case!(freshicon_v219_chi_pack_f1_f10_actual_keys_offscreen, "CHI", "pack", slow);
freshicon_fkeys_case!(freshicon_v219_chi_placeholder_f1_f10_actual_keys_offscreen, "CHI", "placeholder", slow);
