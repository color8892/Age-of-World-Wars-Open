use crate::sim::CountryId;
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn chinese_targeted_missions_remain_reachable_when_scrolling() {
    use crate::targeted_decision_candidates::TargetId;
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let chi = data.tag("CHI").unwrap();
    // YUN waits for a selectable command. SHX has already timed out:
    // is_good=true publishes state1; explicit days_remove=0 supplies timer0.
    for (tag, state, timer) in [("YUN", 0, 120), ("SHX", 1, 0)] {
        crate::testkit::seed_targeted_runtime(
            &mut w,
            chi,
            "CHI_political_power_struggle",
            "WTT_pay_for_support_from_warlord_PP",
            TargetId::Country(data.tag(tag).unwrap()),
            state,
            timer,
        );
    }
    let mut snap = crate::query::take_snapshot_for(&crate::query::RULES, &w, Some(chi));
    snap.targeted_active = aoww_core::sim::targeted_decisions::targeted_rows(&mut w, chi);
    assert!(
        snap.targeted_active.iter().any(|row| row.target == TargetId::Country(data.tag("SHX").unwrap())
            && !row.mission
            && row.completion.is_none()
            && row.days_left == Some(0)),
        "the timeout receipt remains visible without a pending completion action"
    );
    let list = rows(&snap, &w.st.decision_data);
    let scroll = list.iter().position(|r| *r == Row::Targeted(0)).unwrap().saturating_sub(1);
    let dir = crate::testkit::game_dir().unwrap();
    let windows = crate::assets::gui::load_all(&dir);
    for language in ["english", "simp_chinese"] {
        let mut ui = Ui::new(&dir, crate::assets::gfx::load(&dir), crate::assets::loc::Loc::load(&dir, language));
        hide_unsupported(&mut ui);
        let mut canvas = Image::new(1600, 900);
        prepare(&mut ui);
        ui.draw_element(&mut canvas, &windows[PANEL], Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 });
        draw(&mut ui, &mut canvas, &windows, &snap, &w.st.decision_data, &DecisionUi { scroll });
        assert!(ui.hits.iter().any(|h| h.name == "targeted_complete_0"));
        assert!(ui.hits.iter().any(|h| h.name == "targeted_complete_1"));
        let target = ui.loc.resolve("YUN");
        let title = ui.text_overrides.values().find(|v| v.ends_with(&format!("({target})"))).unwrap();
        assert!(!title.contains("GetName"), "mixed-case From must resolve: {title}");
        let retained = ui.loc.text("ENGINE_TARGETED_ACTIVE");
        assert!(ui.text_overrides.values().any(|v| v.contains(&retained)), "retained timeout status uses {language}");
    }
}
use super::*;
use crate::decisions::{Category, Decision, Mission};
use crate::sim::{Command, MissionCompletionError, WarMode};

#[test]
fn mission_only_categories_and_scroll_keep_distinct_decision_ids() {
    let mut data = DecisionData::default();
    data.categories = vec![Category { priority: 1, ..Default::default() }, Category { priority: 2, ..Default::default() }];
    data.decisions = vec![Decision { category: 0, ..Default::default() }];
    data.missions = vec![Mission { category: 1, selectable: true, ..Default::default() }; 20];
    let snap =
        Snapshot { decisions: vec![(0, READY, 0)], selectable_missions: (0..20).map(|m| (m, 90, Ok(()))).collect(), ..Default::default() };
    let list = rows(&snap, &data);
    assert_eq!(list[0], Row::Header(1));
    assert_eq!(list[1], Row::Mission(0, 90, Ok(())));
    assert!(list.contains(&Row::Item(0, READY, 0)));
    assert_eq!(max_scroll(&snap, &data), 23);
    assert_eq!(mission_action("mission_complete_0", &snap), Some(Ok(0)));
    assert_eq!(click("mission_complete_0"), None);
    assert_eq!(mission_action("decision_0", &snap), None);
    assert_eq!(mission_action("mission_complete_20", &snap), Some(Err(MissionCompletionError::NotActive)));
}

#[test]
fn mission_rejection_reasons_have_both_localisations() {
    use MissionCompletionError::*;
    for language in ["l_english", "l_simp_chinese"] {
        let loc = crate::assets::loc::Loc { language: language.into(), entries: Default::default() };
        for reason in [InvalidCountry, InvalidMission, NotActive, NotSelectable, Cancelled, Expired, Unavailable, Unknown] {
            let snap = Snapshot { selectable_missions: vec![(0, 5, Err(reason))], ..Default::default() };
            assert_eq!(mission_action("mission_complete_0", &snap), Some(Err(reason)));
            assert!(!mission_reason(&loc, reason).contains("ENGINE_"));
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn active_targeted_decisions_are_listed_and_a_mission_button_routes_its_completion() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let game_dir = crate::testkit::game_dir().unwrap();
    let (aus, cro) = (data.tag("AUS").unwrap(), data.tag("CRO").unwrap());
    let (category, decision) = ("AUS_subjugating_the_lands_of_old_category", "AUS_hand_bosnia_to_our_cro_puppet");
    crate::testkit::seed_targeted_runtime(
        &mut w,
        aus,
        category,
        decision,
        crate::targeted_decision_candidates::TargetId::Country(cro),
        1,
        5,
    );
    let mut snap = crate::query::take_snapshot_for(&crate::query::RULES, &w, Some(aus));
    snap.targeted_active = aoww_core::sim::targeted_decisions::targeted_rows(&mut w, aus);
    assert_eq!(snap.targeted_active.len(), 1);
    assert_eq!((snap.targeted_active[0].days_left, snap.targeted_active[0].target_key.as_str()), (Some(5), "CRO"));
    snap.decisions.clear();
    let list = rows(&snap, &w.st.decision_data);
    assert!(list.contains(&Row::Targeted(0)), "its category is on the panel: {list:?}");

    let windows = crate::assets::gui::load_all(&game_dir);
    for (language, width, height) in [("english", 1280, 720), ("simp_chinese", 1920, 1080)] {
        let loc = crate::assets::loc::Loc::load(&game_dir, language);
        let mut ui = Ui::new(&game_dir, crate::assets::gfx::load(&game_dir), loc);
        hide_unsupported(&mut ui);
        let mut canvas = Image::new(width, height);
        for px in canvas.rgba.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[30, 30, 30, 255]);
        }
        prepare(&mut ui);
        ui.draw_element(&mut canvas, &windows[PANEL], Rect { x: 0.0, y: 0.0, w: width as f32, h: height as f32 });
        draw(&mut ui, &mut canvas, &windows, &snap, &w.st.decision_data, &DecisionUi::default());
        let name = ui
            .text_overrides
            .values()
            .find(|v| v.ends_with(&format!("({})", ui.loc.resolve("CRO"))))
            .unwrap_or_else(|| panic!("{language}: no targeted row: {:?}", ui.text_overrides));
        assert!(!name.contains("GetName"), "{language}: the target's tokens are filled in: {name}");
        assert!(ui.text_overrides.values().any(|v| !v.contains("ENGINE_") && v.contains('5')), "{language}: the days left show");
        if let Some(out) = std::env::var_os("AOWW_SHOT_DIR") {
            let file = std::fs::File::create(std::path::Path::new(&out).join(format!("targeted-{language}.png"))).unwrap();
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
        }
    }

    // A selectable mission's button: its snapshot completion check decides the click.
    use crate::render::TargetedRow;
    use crate::sim::TargetedMissionError;
    let row = |completion| TargetedRow {
        category: "c".into(),
        decision: "m".into(),
        target: crate::targeted_decision_candidates::TargetId::State(3),
        target_key: "STATE_3".into(),
        days_left: Some(9),
        mission: true,
        completion,
    };
    let snap = Snapshot {
        targeted_active: vec![row(Some(Ok(()))), row(Some(Err(TargetedMissionError::Cancelled))), row(None)],
        ..Default::default()
    };
    assert_eq!(
        targeted_action("targeted_complete_0", &snap),
        Some(Ok(("c".into(), "m".into(), crate::targeted_decision_candidates::TargetId::State(3))))
    );
    assert_eq!(targeted_action("targeted_complete_1", &snap), Some(Err(TargetedMissionError::Cancelled)));
    assert_eq!(targeted_action("targeted_complete_2", &snap), Some(Err(TargetedMissionError::NotSelectable)));
    assert_eq!(targeted_action("targeted_complete_9", &snap), None);
    assert_eq!(targeted_action("decision_3", &snap), None);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_mission_snapshot_draw_click_complete_and_stale_click_agree() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let game_dir = crate::testkit::game_dir().unwrap();
    let ast = data.tag("AST").unwrap();
    let jap = data.tag("JAP").unwrap();
    let cabinet = w.st.decision_data.missions.iter().position(|m| m.id == "AST_summon_the_cabinet_mission").unwrap() as u16;
    let war = w.st.decision_data.missions.iter().position(|m| m.id == "AST_japanese_war_mission").unwrap() as u16;
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(ast), "AST_summon_the_cabinet_mission");
    aoww_core::sim::world_decisions::activate_mission(&mut w, CountryId(ast), "AST_japanese_war_mission");
    crate::testkit::declare_fixture_war(&mut w, ast, jap);
    let before = aoww_core::sim::world_day::checksum(&w);
    let mut snap = crate::query::take_snapshot_for(&crate::query::RULES, &w, Some(ast));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "snapshot eligibility is read-only");
    assert!(snap.selectable_missions.contains(&(cabinet, 180, Ok(()))));
    assert!(snap.selectable_missions.contains(&(war, 180, Err(MissionCompletionError::Cancelled))));
    assert!(crate::query::take_snapshot_for(&crate::query::RULES, &w, Some(jap)).selectable_missions.iter().all(|x| x.0 != cabinet));
    assert!(crate::query::take_snapshot_for(&crate::query::RULES, &w, None).selectable_missions.is_empty());
    if let Some(out) = std::env::var_os("AOWW_MISSION_UI_QA") {
        let out = std::path::PathBuf::from(out);
        std::fs::create_dir_all(&out).unwrap();
        let mut fixture = w.clone();
        aoww_core::sim::world_day::set_peace_conference(&mut fixture, true); // `play` uses this same setting.
        aoww_core::sim::save_state::save_to(&fixture, &out.join("desktop-fixture.aoww")).unwrap();
    }
    // Isolate the two real missions for reproducible visual QA, using real assets.
    snap.decisions.clear();
    let windows = crate::assets::gui::load_all(&game_dir);
    for (language, width, height) in [("english", 1280, 720), ("simp_chinese", 1920, 1080)] {
        let loc = crate::assets::loc::Loc::load(&game_dir, language);
        let mut ui = Ui::new(&game_dir, crate::assets::gfx::load(&game_dir), loc);
        hide_unsupported(&mut ui);
        let mut canvas = Image::new(width, height);
        for px in canvas.rgba.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[30, 30, 30, 255]);
        }
        prepare(&mut ui);
        ui.draw_element(&mut canvas, &windows[PANEL], Rect { x: 0.0, y: 0.0, w: width as f32, h: height as f32 });
        draw(&mut ui, &mut canvas, &windows, &snap, &data.decision_data, &DecisionUi::default());
        let button = format!("mission_complete_{cabinet}");
        let hit = ui.hits.iter().find(|h| h.name == button).expect("ready mission has a real button hit target");
        assert!(hit.rect.x >= 0.0 && hit.rect.x + hit.rect.w <= width as f32);
        assert!(hit.rect.y >= 0.0 && hit.rect.y + hit.rect.h <= height as f32);
        assert!(ui.hits.iter().any(|h| h.name == format!("mission_complete_{war}")), "disabled button still explains why");
        assert_eq!(ui.frame_overrides.get(&button), Some(&2));
        assert_eq!(ui.frame_overrides.get(&format!("mission_complete_{war}")), Some(&1));
        assert!(ui.text_overrides.values().any(|s| s.contains(&mission_reason(&ui.loc, MissionCompletionError::Cancelled))));
        if let Some(out) = std::env::var_os("AOWW_MISSION_UI_QA") {
            let out = std::path::PathBuf::from(out);
            std::fs::create_dir_all(&out).unwrap();
            let file = std::fs::File::create(out.join(format!("mission-{language}-{width}.png"))).unwrap();
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
        }
        // Completing items may shrink the list while a previous scroll is retained.
        ui.clear_controls();
        prepare(&mut ui);
        ui.draw_element(&mut canvas, &windows[PANEL], Rect { x: 0.0, y: 0.0, w: width as f32, h: height as f32 });
        draw(&mut ui, &mut canvas, &windows, &snap, &data.decision_data, &DecisionUi { scroll: usize::MAX });
        assert!(ui.hits.iter().any(|h| h.name.starts_with("mission_complete_")), "stale scroll must not leave an empty panel");
    }
    let button = format!("mission_complete_{cabinet}");
    let mission = mission_action(&button, &snap).unwrap().unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(ast), mission })],
    );
    assert!(w.script_vars.flags[ast as usize].contains("AST_summon_the_cabinet_flag"));
    let fresh = crate::query::take_snapshot_for(&crate::query::RULES, &w, Some(ast));
    assert_eq!(mission_action(&button, &fresh), Some(Err(MissionCompletionError::NotActive)));
    let after = aoww_core::sim::world_day::checksum(&w);
    // A queued second click from the old snapshot is rejected by the simulation.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(ast), mission })],
    );
    assert_eq!(aoww_core::sim::world_day::checksum(&w), after);
    // Optional audit of a save produced by real desktop clicks, never by this test.
    if let Some(path) = std::env::var_os("AOWW_DESKTOP_MISSION_SAVE") {
        let mut observed = w.clone();
        aoww_core::sim::save_state::load_from(&mut observed, std::path::Path::new(&path)).unwrap();
        let completed = std::env::var("AOWW_DESKTOP_MISSION_COMPLETED").is_ok_and(|s| s == "1");
        assert_eq!(observed.script_vars.flags[ast as usize].contains("AST_summon_the_cabinet_flag"), completed);
        assert_eq!(observed.statecraft.missions.active_missions[ast as usize].iter().any(|am| am.mission_idx == cabinet), !completed);
        assert!(observed.statecraft.missions.active_missions[ast as usize].iter().any(|am| am.mission_idx == war));
        assert_eq!(
            aoww_core::sim::decision_lifecycle::mission_completion_eligibility(&observed, CountryId(ast), war),
            Err(MissionCompletionError::Cancelled)
        );
        let event = w.st.events.index["AST_canberra_air_disaster_events.1"];
        let completions = observed.event_queue.pending_events.iter().filter(|&&(_, e, c, _)| e == event && c == ast).count();
        assert_eq!(completions, usize::from(completed), "the completion event must be queued exactly once");
        assert_eq!(observed.day, w.day, "desktop inspection must keep the simulation paused");
        assert_eq!(observed.politics.political_power[ast as usize], w.politics.political_power[ast as usize]);
        println!(
            "Desktop save verified: completed={completed}, day={}, cabinet_active={}, cancelled_war_active=true, cabinet_flag={completed}, political_power={}",
            observed.day, !completed, observed.politics.political_power[ast as usize]
        );
    }
}
