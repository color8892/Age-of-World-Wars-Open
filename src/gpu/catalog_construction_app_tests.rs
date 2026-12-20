// Actual native CPU UI assets + normal App button routing and SimRunner.
// Geography/initial dam stock are explicit bounded fixtures, not a campaign.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native CPU App and building sources required")]
fn actual_app_catalog_construction_build_stale_cancel_and_fixed_repair_use_core_admission() {
    fn wait(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.player_ui_actions.busy() {
            app.sync_simulation();
            assert!(Instant::now() < deadline, "real player action did not complete");
            std::thread::sleep(Duration::from_millis(2));
        }
        app.sync_simulation();
    }
    fn barrier(app: &mut App) {
        let ticket = app.sim.barrier();
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.sim.published.lock().unwrap().completed_ticket < ticket {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        app.sync_simulation();
    }
    fn draw(app: &mut App, index: usize, path: &Path) {
        let panel = crate::query::catalog_construction::panel(
            &crate::query::RULES,
            &app.world,
            app.player,
            app.construction.catalog_province,
            true,
        );
        app.construction.catalog_revision = Some(panel.revision);
        app.construction.catalog_page = index / construction_ui::CATALOG_PAGE_SIZE;
        let mut image = Image::new(640, 480);
        app.ui.clear_controls();
        construction_ui::draw_catalog(
            &mut app.ui,
            &mut image,
            assets::ui::Rect { x: 20.0, y: 80.0, w: 400.0, h: 360.0 },
            &app.construction,
            &panel,
        );
        for hit in &app.ui.hits {
            assert!(
                hit.rect.x >= 0.0 && hit.rect.y >= 0.0 && hit.rect.x + hit.rect.w <= 640.0 && hit.rect.y + hit.rect.h <= 480.0,
                "small-viewport hit bounds: {}",
                hit.name
            );
        }
        let file = std::fs::File::create(path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), image.width, image.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&image.rgba).unwrap();
    }
    let dir = crate::testkit::game_dir().expect("native sources required, no skip");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let out = std::env::temp_dir().join(format!("aoww-catalog-ui-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let settings = out.join("settings.txt");
    Config { autosave_days: 0, ..Default::default() }.save(&settings).unwrap();
    let mut app = app_without_devices(&dir, &settings);
    let mut data = crate::testkit::grid_data(12, 6, &["GER", "POL"], 0, 3);
    data.buildings = app.data.buildings.clone();
    data.terrain = app.data.terrain.clone();
    data.defines = app.data.defines.clone();
    data.installed_dlcs = app.data.installed_dlcs.clone();
    assert!(!data.buildings.defs["fuel_silo"].hide_if_missing_tech, "native source needs no invented technology grant");
    let state = 0;
    let province = data.states[state].provinces[1];
    let state_id = data.states[state].id;
    data.states[state].catalog_buildings.push((province, "dam".into(), 1, None));
    let mut world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, crate::sim::WarMode::None, 1.0);
    world.production.build_manual.fill(true);
    world.training_state.recruit_manual.fill(true);
    world.production.production_manual.fill(true);
    world.research.tech_manual.fill(true);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            crate::sim::Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(0) }),
            crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) }),
        ],
    );
    let body = format!("{state_id}={{damage_building={{type=dam province={province} damage=.5}}}}");
    aoww_core::script::effect_dispatch::run_effects(
        &mut world,
        &crate::pdx::Script::from_block(&crate::pdx::parse(&body).0, &Default::default()),
        0,
    );
    app.sim = SimRunner::start(world, rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap());
    app.data = data;
    app.player = 0;
    app.sim.player.store(0, Ordering::Relaxed);
    app.screen = frontend::Screen::Game;
    app.panel = Some(construction_ui::PANEL.into());
    app.seen_version = u64::MAX;
    barrier(&mut app);
    app.click("catalog_open");
    assert!(app.construction.catalog_open);
    // The map location is the prepared fixture; all eligibility/price/stock
    // below comes from the exact production query and preflight.
    app.construction.catalog_province = Some(province);
    let panel = crate::query::catalog_construction::panel(&crate::query::RULES, &app.world, 0, Some(province), true);
    let silo = panel.choices.iter().position(|r| r.id == "fuel_silo").unwrap();
    let dam = panel.choices.iter().position(|r| r.id == "dam").unwrap();
    assert!(panel.choices[silo].build_error.is_none());
    assert!(panel.choices[dam].build_error.is_some());
    assert!(panel.choices[dam].repair_error.is_none());
    assert_eq!(panel.choices[dam].levels, Some(1));
    assert_eq!(panel.choices[dam].damage_milli, Some(500));
    assert!(!panel.choices.iter().any(|r| r.id.ends_with("_spawn")));
    let foreign = crate::query::catalog_construction::panel(&crate::query::RULES, &app.world, 1, Some(province), true);
    assert!(foreign.choices.is_empty() && foreign.projects.is_empty() && foreign.location_error.is_some());
    // Explicit partial-controller fixture: the capital/holder stays ours, but
    // this provincial dam does not. No lost-stock or repair-price disclosure.
    let mut partial = (*app.world).clone();
    partial.controller[province as usize] = aoww_types::CountryId(1);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&partial, state), 0);
    let hidden = crate::query::catalog_construction::panel(&crate::query::RULES, &partial, 0, Some(province), true);
    let hidden = hidden.choices.iter().find(|r| r.id == "dam").unwrap();
    assert_eq!((hidden.levels, hidden.damage_milli, hidden.repair_cost), (None, None, None));
    assert!(hidden.repair_error.is_some());
    draw(&mut app, silo, &out.join("build-english.png"));
    assert!(app.ui.hits.iter().any(|h| h.name == format!("catalog_build_{silo}")));
    app.click(&format!("catalog_build_{silo}"));
    wait(&mut app);
    let panel = crate::query::catalog_construction::panel(&crate::query::RULES, &app.world, 0, Some(province), true);
    assert_eq!(panel.projects.len(), 1);
    assert_eq!(panel.projects[0].id, "fuel_silo");
    app.construction.catalog_queue = true;
    draw(&mut app, 0, &out.join("queued-english.png"));
    app.sim.command(crate::sim::Command::Country(crate::sim::CountryCommand::ManualFocus { owner: CountryId(0) }));
    barrier(&mut app);
    aoww_core::sim::save_state::save_to(&app.world, &out.join("stale-before.aoww")).unwrap();
    let before = crate::save::read(&out.join("stale-before.aoww")).unwrap();
    app.click("catalog_cancel_0");
    assert!(!app.player_ui_actions.busy());
    assert!(app.notice.as_ref().unwrap().0.contains("Construction changed"));
    aoww_core::sim::save_state::save_to(&app.world, &out.join("stale-after.aoww")).unwrap();
    assert_eq!(crate::save::read(&out.join("stale-after.aoww")).unwrap(), before);
    draw(&mut app, 0, &out.join("reviewed-queue.png"));
    app.click("catalog_cancel_0");
    wait(&mut app);
    assert!(crate::query::catalog_construction::panel(&crate::query::RULES, &app.world, 0, Some(province), true).projects.is_empty());
    app.construction.catalog_queue = false;
    // Settings intentionally apply language on restart. Recreate the CPU UI
    // through the same startup loader; changing only loc.language retains both
    // English entries and the font-name-keyed English bitmap-font cache.
    let (ui, windows) = new_ui(&dir, "simp_chinese");
    app.ui = ui;
    app.windows = windows;
    assert_eq!(app.ui.loc.language, "l_simp_chinese");
    {
        let font = app.ui.font("hoi_16mbs").expect("native Chinese catalog CPU font");
        // These are the actual catalog captions plus ASCII leading letters and
        // digits used by this panel, not substituted or generated glyphs.
        for ch in "常规建筑特殊工程队列修復本州建造详情原因上一页损坏工费DF0123456789/".chars() {
            let glyph = font.glyphs.get(&(ch as u32)).unwrap_or_else(|| panic!("native Chinese font missing catalog glyph {ch}"));
            assert!(glyph.advance > 0 && glyph.w > 0 && glyph.h > 0, "empty catalog glyph {ch}");
            let page = font.pages.get(glyph.page as usize).expect("real decoded native font page");
            assert!(glyph.x as u32 + glyph.w as u32 <= page.width && glyph.y as u32 + glyph.h as u32 <= page.height);
            assert!(
                (glyph.y as u32..glyph.y as u32 + glyph.h as u32)
                    .any(|y| (glyph.x as u32..glyph.x as u32 + glyph.w as u32)
                        .any(|x| page.rgba[((y * page.width + x) * 4 + 3) as usize] > 0)),
                "native atlas has no ink for {ch}"
            );
        }
    }
    draw(&mut app, dam, &out.join("repair-chinese.png"));
    assert_eq!(app.ui.control_states[&format!("catalog_repair_{dam}")].2, "修復本州");
    assert!(!app.ui.hits.iter().any(|h| h.name == format!("catalog_build_{dam}")));
    assert!(app.ui.hits.iter().any(|h| h.name == format!("catalog_repair_{dam}")));
    app.click(&format!("catalog_repair_{dam}"));
    wait(&mut app);
    let repairs = crate::query::catalog_construction::panel(&crate::query::RULES, &app.world, 0, Some(province), true).projects;
    assert_eq!(repairs.len(), 1);
    assert!(repairs[0].repair);
    assert_eq!(repairs[0].id, "dam");
    aoww_core::sim::save_state::save_to(&app.world, &out.join("repair-queued.aoww")).unwrap();
    let original = crate::save::read(&out.join("repair-queued.aoww")).unwrap();
    let mut loaded = (*app.world).clone();
    crate::testkit::load_complete(&mut loaded, original.clone()).unwrap();
    aoww_core::sim::save_state::save_to(&loaded, &out.join("repair-reader.aoww")).unwrap();
    assert_eq!(crate::save::read(&out.join("repair-reader.aoww")).unwrap(), original);
    assert!(app.window.is_none() && app.renderer.is_none() && !app.audio.started());
    std::fs::write(out.join("evidence.json"),serde_json::to_vec_pretty(&serde_json::json!({"state":"ACTUAL_CPU_UI_APP_RUNNER_ASSERTIONS_COMPLETED","source":"native building flags/costs; explicit small geography and initial dam fixture","save_version":crate::save::version(),"desktop":"HOLD","physical_audio":"NOT_OPENED","gpu":"NOT_OPENED","screens":["build-english.png","queued-english.png","reviewed-queue.png","repair-chinese.png"],"runtime_before_this_test":"NOT_RUN"})).unwrap()).unwrap();
}
