use super::*;
use crate::sim::CountryId;

use crate::testkit::game_dir;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn context_menu_labels_follow_the_action_buttons() {
    let Some(dir) = game_dir() else { return };
    for (language, expected) in [("english", "Build here"), ("simp_chinese", "在此建造")] {
        let (mut ui, windows) = new_ui(&dir, language);
        let mut canvas = Image::new(1600, 900);
        draw_context_entries(
            &mut ui,
            &mut canvas,
            &windows["right_click_entry"],
            Vec2::new(800.0, 300.0),
            &[("ctx_state", "ENGINE_CTX_STATE"), ("ctx_build", "ENGINE_CTX_BUILD"), ("ctx_center", "ENGINE_CTX_CENTER")],
        );
        assert_eq!(ui.text_overrides.get("ctx_build").map(String::as_str), Some(expected));
        let hit = ui.hits.iter().find(|h| h.name == "ctx_build").unwrap();
        assert!(hit.rect.w > 0.0 && hit.rect.h > 0.0);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn captured_state_gui_access_agrees_with_air_training_and_scorched_earth_commands() {
    use crate::sim::Command;
    let Some((mut world, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = crate::testkit::state_owners(&world).iter().position(|&owner| owner == pol).unwrap();
    let capital = crate::testkit::state_capital(&world, state) as usize;
    let edge = crate::testkit::state_provinces(&world, state).iter().copied().find(|&p| p as usize != capital).unwrap();
    world.controller[edge as usize] = aoww_types::CountryId(ger);
    assert!(!state_held_by(&world, state, ger), "one province does not hand over state operations");
    world.controller[capital] = aoww_types::CountryId(ger);
    world.buildings.state_air_base[state] = 1;
    assert!(state_held_by(&world, state, ger));
    assert!(!state_held_by(&world, state, pol), "the owner cannot operate a lost state");
    assert!(!state_owned_and_held_by(&world, state, ger), "occupation does not grant the right to scorch");
    assert!(!state_owned_and_held_by(&world, state, pol));

    let wing_id = world.air.wings.iter().find(|w| w.owner == ger).unwrap().id;
    world.training_state.training[ger as usize].clear();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            Command::AirNavy(crate::sim::AirNavyCommand::RebaseAirWing { owner: CountryId(ger), wing_id, new_base_state: state as u16 }),
            Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(ger), template: 0, count: 1 }),
            Command::Economy(crate::sim::EconomyCommand::SetTrainingLocation {
                owner: CountryId(ger),
                index: 0,
                count: 1,
                state: state as u32,
            }),
            Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(ger), state: state as u16 }),
            Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(pol), state: state as u16 }),
        ],
    );
    assert_eq!(world.air.wings.iter().find(|w| w.id == wing_id).unwrap().base_state, state as u16);
    assert_eq!(world.training_state.training[ger as usize][0].deploy_state, state as u32);
    assert!(!crate::testkit::state_scorched(&world, state));
    assert_eq!(crate::testkit::state_owner(&world, state), pol, "GUI orders must preserve legal ownership");

    if let Some(out) = std::env::var_os("AOWW_CONTROL_UI_QA") {
        let out = PathBuf::from(out);
        std::fs::create_dir_all(&out).unwrap();
        let mut fixture = world.clone();
        for p in crate::testkit::state_provinces(&fixture, state).to_vec() {
            fixture.controller[p as usize] = aoww_types::CountryId(ger);
        }
        // Exclude startup event modals from this state-operation fixture.
        fixture.event_queue.player_events[ger as usize].clear();
        aoww_core::sim::world_day::set_peace_conference(&mut fixture, true);
        aoww_core::sim::save_state::save_to(&fixture, &out.join("desktop-fixture.aoww")).unwrap();
        println!(
            "Fixture modals: events={}, peace={}",
            fixture.event_queue.player_events[ger as usize].len(),
            fixture.war.peace_pending.len()
        );
        let dir = game_dir().unwrap();
        let (mut ui, windows) = new_ui(&dir, "english");
        let snap = crate::query::take_snapshot_for(&crate::query::RULES, &fixture, Some(ger));
        let mut front = frontend::Frontend::new(&dir);
        let info = state_view(&ui, &snap, &fixture, data, &mut front, &dir, &HashMap::new(), ger, capital as u32).unwrap();
        state_ui::set_summary(&mut ui, &info);
        state_ui::prepare(&mut ui);
        let mut canvas = Image::new(1600, 900);
        ui.draw_element(&mut canvas, &windows[state_ui::PANEL], crate::assets::ui::Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 });
        state_ui::draw(&mut ui, &mut canvas, &windows, &info, 0);
        let hit = ui.hits.iter().find(|h| h.name == "scorched_earth_state_button").unwrap();
        let (x, y) = (hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0);
        assert_eq!(ui.hits.iter().rev().find(|h| h.rect.contains(x, y)).unwrap().name, "scorched_earth_state_button");
        assert!(ui.loc.text("ENGINE_SCORCHED_REQUIRES_OWNER_CONTROL").contains("ownership and control"));
        assert!(ui.loc.text("ENGINE_SCORCHED_ORDERED").starts_with("Scorched earth ordered"));

        println!(
            "Desktop control fixture: state_id={}, capital={}, owner=POL, holder=GER",
            crate::testkit::state_id(&fixture, state),
            capital
        );
        if let Some(path) = std::env::var_os("AOWW_DESKTOP_CONTROL_SAVE") {
            let mut observed = fixture.clone();
            aoww_core::sim::save_state::load_from(&mut observed, Path::new(&path)).unwrap();
            assert_eq!(observed.day, fixture.day);
            assert_eq!(
                crate::testkit::state_owners(&observed),
                crate::testkit::state_owners(&fixture),
                "GUI operations must preserve every legal owner"
            );
            assert_eq!(observed.controller, fixture.controller, "GUI operations must preserve province control");
            assert!(!crate::testkit::state_scorched(&observed, state), "occupation cannot grant scorched earth");
            if std::env::var("AOWW_DESKTOP_CONTROL_SCORCHED").is_ok_and(|v| v == "1") {
                let own = crate::testkit::state_scorched_orders(&observed)
                    .iter()
                    .enumerate()
                    .filter(|&(s, &v)| v && !crate::testkit::state_scorched(&fixture, s))
                    .map(|(s, _)| s)
                    .collect::<Vec<_>>();
                assert_eq!(own.len(), 1);
                assert!(state_owned_and_held_by(&observed, own[0], ger));
            } else {
                assert_eq!(crate::testkit::state_scorched_orders(&observed), crate::testkit::state_scorched_orders(&fixture));
            }
            println!(
                "Desktop control save verified: paused day={}, all owners/controllers unchanged, occupied state unscorched",
                observed.day
            );
        }
    }

    world.controller[capital] = aoww_types::CountryId(pol);
    assert!(!state_held_by(&world, state, ger));
    assert!(state_owned_and_held_by(&world, state, pol));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(pol), state: state as u16 })],
    );
    assert!(crate::testkit::state_scorched(&world, state));
    for invalid in [usize::MAX, crate::testkit::state_count(&world)] {
        assert!(!state_held_by(&world, invalid, ger));
        assert!(!state_owned_and_held_by(&world, invalid, ger));
    }
    assert!(!state_held_by(&world, state, NONE));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn hungarian_party_abbreviation_is_localised_once_in_country_selection() {
    let Some(dir) = game_dir() else {
        return;
    };
    let Some((world, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else {
        return;
    };
    for (language, expected) in [("english", "NEP"), ("simp_chinese", "国家统一党")] {
        let (mut ui, windows) = new_ui(&dir, language);
        let mut front = frontend::Frontend::new(&dir);
        front.country = "HUN".into();
        let mut canvas = Image::new(1920, 1080);
        frontend::draw(
            &mut ui,
            &mut canvas,
            &windows,
            &mut front,
            frontend::Screen::Countries,
            &dir,
            data,
            &crate::query::presentation::country_appearances(&world),
        );
        let key = ui.text_overrides.get("party").unwrap();
        assert_eq!(ui.loc.text(key), expected, "the text renderer must receive the original party key");
        if language == "english" {
            assert_eq!(ui.loc.text("NEP"), "Nepal");
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn cosmetic_identity_reaches_auxiliary_lists_without_changing_action_ids() {
    let Some(dir) = game_dir() else {
        return;
    };
    let Some((mut world, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else {
        return;
    };
    let hun = data.tag("HUN").unwrap();
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();
    crate::testkit::set_cosmetic_tag(&mut world, hun, Some("HUN_EMPIRE"));
    world.diplomacy.factions.leader[hun as usize] = Some(ger);
    world.diplomacy.factions.leader[ger as usize] = Some(ger);
    crate::testkit::declare_fixture_war(&mut world, ger, fra);
    let (mut ui, _) = new_ui(&dir, "simp_chinese");
    let mut front = frontend::Frontend::new(&dir);
    let expected = country_name(&ui.loc, &world, hun);
    assert_ne!(expected, ui.loc.resolve("HUN"));
    let atlas = units::build_atlas(&mut ui, &dir, &crate::query::presentation::country_appearances(&world), units::CounterColor::Country);
    let x = (hun as u32 % atlas.cols) * units::CELL.0 + 8;
    let y = (hun as u32 / atlas.cols) * units::CELL.1 + 8;
    let offset = ((y * atlas.image.width + x) * 4) as usize;
    assert_eq!(&atlas.image.rgba[offset..offset + 4], &[255; 4], "UI colour stays white while the map is grey");
    let mut snap = crate::query::take_snapshot_for(&crate::query::RULES, &world, Some(ger));
    snap.trade_offers[hun as usize][0] = 80;
    snap.res_units[0] = 8;
    let trades = trade_rows_for(&ui, &snap, &world, &mut front, &dir, ger, &Default::default());
    let seller = trades.iter().find(|row| row.seller == hun).unwrap();
    assert_eq!(seller.name, expected);
    assert!(seller.flag.is_some());
    let log = [crate::sim::TensionEntry { a: hun, b: fra, delta: 100, ..Default::default() }];
    let tensions = tension_rows_for(&ui, &world, &mut front, &dir, &log, &Default::default());
    assert_eq!(tensions[0].name, expected);
    let faction = faction_ui::build(
        &ui,
        crate::query::presentation::faction_panel(&crate::query::RULES, &world, &snap, data, ger).as_ref(),
        &mut front,
        &dir,
    )
    .unwrap();
    assert_eq!(faction.members.iter().find(|row| row.country == hun).unwrap().name, expected);
    let war =
        war_ui::build(&ui, crate::query::presentation::war_panel(&crate::query::RULES, &world, &snap, ger).as_ref(), &mut front, &dir)
            .unwrap();
    assert_eq!(war.own.iter().find(|row| row.country == hun).unwrap().name, expected);
    crate::testkit::set_cosmetic_tag(&mut world, hun, None);
    let trades = trade_rows_for(&ui, &snap, &world, &mut front, &dir, ger, &Default::default());
    assert_eq!(trades.iter().find(|row| row.seller == hun).unwrap().name, country_name(&ui.loc, &world, hun));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn command_bar_draws_every_order_with_its_original_icon() {
    let Some(dir) = game_dir() else { return };
    let (mut ui, _windows) = new_ui(&dir, "simp_chinese");
    let mut canvas = Image::new(1280, 720);
    for px in canvas.rgba.chunks_mut(4) {
        px.copy_from_slice(&[40, 60, 50, 255]);
    }
    ui.hovered = Some("cmdbar_drawspearhead".into());
    command_bar::draw(
        &mut ui,
        &mut canvas,
        "已选 12 个师 | 平均兵力 100% | 组织度 92% | 战线 0 · 行军 3 · 驻守 9 · AI 指挥 0",
        Some(command_bar::Cmd::Move),
    );
    for (_, sprite, id) in command_bar::BUTTONS {
        assert!(ui.hits.iter().any(|h| h.name == format!("cmdbar_{id}")), "{id} is clickable");
        assert!(ui.sprite_size(sprite).is_some(), "the game's sprite {sprite} exists");
    }
    assert!(ui.missing.iter().all(|m| !m.starts_with("sprite ")), "no missing sprites: {:?}", ui.missing);
    if let Ok(path) = std::env::var("AOWW_SHOT") {
        let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), canvas.width, canvas.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn save_dialog_draws_its_controls() {
    let Some(dir) = game_dir() else { return };
    let (mut ui, _windows) = new_ui(&dir, "simp_chinese");
    let mut canvas = Image::new(1280, 720);
    for px in canvas.rgba.chunks_mut(4) {
        px.copy_from_slice(&[40, 60, 50, 255]);
    }
    let mut dialog = save_ui::SaveDialog::new(save_ui::Mode::Save, "GER_1936-01-06");
    dialog.entries = (0..4)
        .map(|i| save_ui::Entry {
            path: format!("saves/存档{i}.aoww").into(),
            name: format!("存档{i}"),
            modified: Some(std::time::SystemTime::now()),
        })
        .collect();
    dialog.selected = Some(1);
    save_ui::draw(&mut ui, &mut canvas, &dialog);
    for name in ["savedlg_confirm", "savedlg_cancel", "savedlg_row_0", "savedlg_row_3"] {
        assert!(ui.hits.iter().any(|h| h.name == name), "{name} is drawn and clickable");
    }
    assert!(!ui.hits.iter().any(|h| h.name == "savedlg_row_4"), "only real entries get rows");
    if let Ok(path) = std::env::var("AOWW_SHOT") {
        let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), canvas.width, canvas.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
    }
}

#[test]
fn legacy_diplomacy_dismissals_cover_the_new_keys() {
    assert!(alert_key_matches("diplomacy_request_5", "diplomacy_request_5_0"));
    assert!(alert_key_matches("diplomacy_request_5_2", "diplomacy_request_5_2"));
    assert!(!alert_key_matches("diplomacy_request_5_2", "diplomacy_request_5_3"));
    assert!(!alert_key_matches("diplomacy_request_5", "diplomacy_request_55_0"));
    assert!(!alert_key_matches("war", "war_bad"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn main_menu_settings_keep_only_modal_click_targets() {
    let Some(dir) = game_dir() else { return };
    let (mut ui, windows) = new_ui(&dir, "simp_chinese");
    let mut canvas = Image::new(1600, 900);
    let screen = assets::ui::Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 };
    ui.draw_element(&mut canvas, windows.get("mainmenu_panel_bottom").expect("main menu"), screen);
    assert!(ui.hits.iter().any(|h| h.name == "single_player_button"));
    let settings = settings_ui::SettingsUi::open(&config::Config::default(), (1600, 900), vec![]);
    draw_modal_settings(&mut ui, &mut canvas, &windows, &settings, ui_scale::Viewport::new((1600, 900), 1.0));
    assert!(ui.hits.iter().any(|h| h.name == "settings_tab_2"));
    assert!(!ui.hits.iter().any(|h| h.name == "single_player_button" || h.name == "exit_button"));
    for physical in [(1600, 900), (1280, 720), (800, 600), (480, 320)] {
        let viewport = ui_scale::Viewport::settings(physical, 1.25);
        let mut scaled = Image::new(viewport.logical.0, viewport.logical.1);
        let config = config::Config { ui_scale: 1.25, ..config::Config::default() };
        let mut settings = settings_ui::SettingsUi::open(&config, physical, vec![]);
        settings.tab = 1;
        draw_modal_settings(&mut ui, &mut scaled, &windows, &settings, viewport);
        assert_eq!(ui.text_overrides["ui_scaling_value"], ui_scale::scale_label(viewport, 1.25));
        assert_eq!(ui.hits.iter().filter(|h| h.name == "ui_scale_reset").count(), 1);
        for id in ["BackButton", "decrease_ui_scaling_button", "increase_ui_scaling_button", "ui_scale_reset"] {
            let hit = ui.hits.iter().rev().find(|h| h.name == id).expect(id);
            let r = viewport.physical_rect([hit.rect.x, hit.rect.y, hit.rect.w, hit.rect.h]);
            assert!(
                r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= physical.0 as f32 && r[1] + r[3] <= physical.1 as f32,
                "{id} offscreen at {physical:?}"
            );
            let logical = viewport.logical_point(Vec2::new(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0));
            assert!(hit.rect.contains(logical.x, logical.y));
        }
        assert_eq!(viewport.present(&scaled).width, physical.0);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_tension_window_reasons_come_from_the_game_strings() {
    let Some(dir) = game_dir() else { return };
    let name = |c: u16| format!("C{c}");
    let entry = |cause, a, b| crate::sim::TensionEntry { day: 10, delta: 50, cause, a, b, label: String::new() };
    use crate::sim::TensionCause;

    let (english, _) = new_ui(&dir, "english");
    let war = tension_reason(&english, &entry(TensionCause::DeclareWar, 0, 1), &name);
    assert!(war.contains("C1"), "the target is named: {war}");
    assert!(war.to_lowercase().contains("declared war"), "the game's own wording: {war}");
    let goal = tension_reason(&english, &entry(TensionCause::Justify, 0, 1), &name);
    assert!(goal.to_lowercase().contains("war goal"), "{goal}");
    let annex = tension_reason(&english, &entry(TensionCause::Capitulation, 3, 1), &name);
    assert!(annex.contains("C3"), "the country that capitulated is named: {annex}");
    assert!(tension_reason(&english, &entry(TensionCause::Script, 0, crate::sim::NONE), &name).is_empty());

    // A script's own name for the change is shown as the game passes it (a
    // localisation key), and the same code reads differently per language.
    let named = crate::sim::TensionEntry { label: "THREAT_LIBERATED".into(), ..entry(TensionCause::Script, 0, crate::sim::NONE) };
    assert_eq!(tension_reason(&english, &named, &name), english.loc.resolve("THREAT_LIBERATED"));
    let (chinese, _) = new_ui(&dir, "simp_chinese");
    assert_ne!(tension_reason(&chinese, &entry(TensionCause::DeclareWar, 0, 1), &name), war, "the window follows the language pack");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_event_window_has_clickable_choices_and_restores_text() {
    let Some(dir) = game_dir() else { return };
    let data = crate::game_data::load(&dir).unwrap();
    let events = crate::events::load(&dir);
    let (mut ui, windows) = new_ui(&dir, "simp_chinese");
    let ger = data.tag("GER").unwrap();
    let event = *events.index.get("germany.4").unwrap();
    let defaults = Snapshot::default();
    let snap = Snapshot { player_event: Some((event, ger)), player_event_choices: vec![0], ..defaults };
    let mut canvas = Image::new(1920, 1080);
    ui.hits.push(crate::assets::ui::Hit {
        name: "background_button".into(),
        rect: crate::assets::ui::Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 },
    });
    event_ui::draw(&mut ui, &mut canvas, &windows, &snap, &events, &data, ger, 0);
    let hit = ui.hits.iter().find(|h| h.name == "event_option_0").expect("event option must be clickable");
    assert!(
        hit.rect.x >= 0.0 && hit.rect.y >= 0.0 && hit.rect.x + hit.rect.w <= 1920.0 && hit.rect.y + hit.rect.h <= 1080.0,
        "option outside screen: {:?}",
        hit.rect
    );
    assert!(!ui.hits.iter().any(|h| h.name == "background_button"));
    assert_eq!(event_ui::click(&hit.name), Some(0));
    assert!(!ui.text_overrides.contains_key("Title"));
    assert!(!ui.text_overrides.contains_key("Description"));
    assert!(!ui.text_overrides.contains_key("Name"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn topbar_buttons_have_clickable_areas_and_panels_close() {
    let Some(dir) = game_dir() else { return };
    let (mut ui, windows) = new_ui(&dir, "simp_chinese");
    // As the app does: the flag button's own sprite is missing in the game files,
    // so its size comes from the flag image.
    let data = crate::game_data::load(&dir).unwrap();
    set_player_flag(&mut ui, &dir, &data, data.tag("GER").unwrap());
    let screen = (1920u32, 1080u32);
    compose_overlay(&mut ui, &windows, None, &[], screen, Some([0.4, 0.2, 0.6, 0.4]), &[], None, None);
    let mm = minimap_rect(&ui).expect("minimap laid out and clickable");
    assert!(mm.w > 100.0 && mm.x + mm.w <= screen.0 as f32 && mm.y + mm.h <= screen.1 as f32 + 1.0, "minimap at {mm:?}");
    for name in ["player_flag", "technology_button", "production_button", "army_button", "pause_button_date"] {
        let hit = ui.hits.iter().find(|h| h.name == name).unwrap_or_else(|| panic!("{name} not laid out"));
        let r = hit.rect;
        assert!(r.w >= 8.0 && r.h >= 8.0, "{name} too small: {r:?}");
        assert!(r.x >= -8.0 && r.y >= -8.0 && r.x + r.w <= screen.0 as f32 + 8.0 && r.y + r.h <= 200.0, "{name} off the top bar: {r:?}");
        if let Some(panel) = panel_for(name) {
            assert!(windows.contains_key(panel), "{name} opens missing window {panel}");
        }
    }
    // Map-mode buttons sit in the lower right corner; the current mode's is the pressed variant.
    for name in ["mapmode_button_1_s", "mapmode_button_5", "mapmode_button_6"] {
        let hit = ui.hits.iter().find(|h| h.name == name).unwrap_or_else(|| panic!("{name} not laid out"));
        assert!(hit.rect.x > screen.0 as f32 - 200.0 && hit.rect.y > screen.1 as f32 - 400.0, "{name}: {:?}", hit.rect);
        assert!(mapmode_for(name).is_some());
    }
    assert!(!ui.hits.iter().any(|h| h.name == "mapmode_button_1"), "unpressed variant of the current mode drawn");
    assert_eq!(mapmode_for("button_radar"), Some(MapMode::Radar));
    set_mapmode_buttons(&mut ui, MapMode::Radar);
    assert!(!ui.hidden.contains("mapmode_button_radar_bg"));
    set_mapmode_buttons(&mut ui, MapMode::Political);
    assert!(ui.hidden.contains("mapmode_button_radar_bg"));
    // Alerts sit right of the button row and show their tooltip on hover.
    let list = [Alert {
        frame: 13,
        red: true,
        key: "war_bad".into(),
        tooltip: "战况不利：测试".into(),
        panel: diplomacy_ui::PANEL,
        dismissed: false,
    }];
    compose_overlay(&mut ui, &windows, None, &[], screen, None, &list, None, None);
    let alert = ui.hits.iter().find(|h| h.name == "alert_0").expect("alert laid out").rect;
    let last_button = ui.hits.iter().find(|h| h.name == "officer_corp_button").unwrap().rect;
    assert!(alert.x >= last_button.x + last_button.w - 1.0, "alert {alert:?} overlaps the buttons {last_button:?}");
    ui.hovered = Some("alert_0".into());
    let canvas = compose_overlay(&mut ui, &windows, None, &[], screen, None, &list, None, None);
    let below = canvas.pixel((alert.x + 5.0) as u32, (alert.y + alert.h + 10.0) as u32);
    assert!(below[3] > 200, "tooltip box not drawn under the hovered alert");
    ui.hovered = None;
    // A dismissed alert draws the same icon darkened.
    let mid = ((alert.x + alert.w / 2.0) as u32, (alert.y + alert.h / 2.0) as u32);
    let mut bright = |list: &[Alert]| {
        let c = compose_overlay(&mut ui, &windows, None, &[], screen, None, list, None, None);
        c.pixel(mid.0, mid.1).iter().take(3).map(|&v| v as u32).sum::<u32>()
    };
    let normal = bright(&list);
    let dimmed = [Alert { dismissed: true, ..list[0].clone() }];
    assert!(bright(&dimmed) * 2 < normal, "the dismissed alert should be much darker: {} vs {}", bright(&dimmed), normal);
    compose_overlay(&mut ui, &windows, Some("countrypoliticsview"), &[], screen, None, &[], None, None);
    let close = ui.hits.iter().find(|h| h.name == "close_button").expect("politics panel has a close button");
    assert!(close.rect.x < 700.0 && close.rect.y > 60.0, "close button placed oddly: {:?}", close.rect);
}
