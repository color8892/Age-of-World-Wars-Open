use super::*;
use crate::intelligence::{AgencyDef, IntelData, OperationDef, UpgradeDef};
use crate::query::government::idle_ready_slots;
use crate::sim::CountryId;
use crate::sim::{Agency, RunningOperation, World};
use crate::sim::{Command, WarMode};
use std::sync::Arc;

#[test]
#[ignore = "exports real-data saves for visual inspection"]
fn export_cipher_gui_fixtures() {
    let dir = std::path::PathBuf::from(std::env::var("AOWW_GUI_FIXTURES").expect("fixture output directory"));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut world, data) = crate::testkit::real_world(WarMode::None).unwrap();
    let owner = data.tag("GER").unwrap();
    let target = data.tag("POL").unwrap();
    world.people.agency[owner as usize] = Some(Agency { created: true, ..Default::default() });
    assert!(aoww_core::sim::non_aggression::sign_non_aggression(&mut world, owner, target));
    aoww_core::sim::save_state::save_to(&world, &dir.join("locked.aoww")).unwrap();
    let upgrade = world
        .st
        .intel_data
        .upgrades
        .iter()
        .position(|u| u.level_modifiers.iter().any(|m| m.get("crypto_department_enabled").is_some_and(|v| *v > 0.0)))
        .unwrap();
    world.people.agency[owner as usize].as_mut().unwrap().upgrades.push((upgrade as u16, 1));
    aoww_core::sim::cryptology::cipher_command(&mut world, CountryId(owner), target, "start").unwrap();
    aoww_core::sim::save_state::save_to(&world, &dir.join("working.aoww")).unwrap();
    let points = aoww_core::sim::cryptology::cipher_strength(&world, target) * 2;
    world.people.agency[owner as usize].as_mut().unwrap().ciphers[0].points = points;
    aoww_core::sim::save_state::save_to(&world, &dir.join("ready.aoww")).unwrap();
    aoww_core::sim::cryptology::cipher_command(&mut world, CountryId(owner), target, "activate").unwrap();
    aoww_core::sim::save_state::save_to(&world, &dir.join("active.aoww")).unwrap();
}

fn cipher_world() -> World {
    let map = Arc::new(crate::testkit::grid_map(6, 3, 0));
    let mut data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    let mut intel = IntelData::default();
    intel.upgrades.push(UpgradeDef {
        id: "upgrade_cryptology_department".into(),
        factories_per_day: 1,
        new_operative_slots: vec![0],
        level_modifiers: vec![HashMap::from([("crypto_department_enabled".into(), 1.0), ("decryption_power".into(), 25.0)])],
        ..Default::default()
    });
    data.intel_data = Arc::new(intel);
    let mut world = crate::sim::new_world(map, &data, WarMode::None, 1.0);
    world.people.agency[0] = Some(Agency { created: true, ..Default::default() });
    world
}

#[test]
fn cipher_gui_commands_validate_and_recheck_without_mutating_on_rejection() {
    use crate::sim::{CipherAction, CipherProgress};
    let mut world = cipher_world();
    let order = |action| Command::Intelligence(crate::sim::IntelligenceCommand::Cipher { owner: CountryId(0), target: 1, action });
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[order(CipherAction::Start)]);
    assert!(world.people.agency[0].as_ref().unwrap().ciphers.is_empty());
    world.people.agency[0].as_mut().unwrap().upgrades.push((0, 1));
    assert!(aoww_core::sim::cryptology::can_cipher_command(&world, CountryId(0), 1, "start").is_ok());
    let before = aoww_core::sim::world_day::checksum(&world);
    assert!(aoww_core::sim::cryptology::can_cipher_command(&world, CountryId(0), 0, "start").is_err());
    assert!(aoww_core::sim::cryptology::can_cipher_command(&world, CountryId(0), 1, "activate").is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&world), before);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[order(CipherAction::Start)]);
    assert!(world.people.agency[0].as_ref().unwrap().ciphers[0].working);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[order(CipherAction::Stop)]);
    assert!(!world.people.agency[0].as_ref().unwrap().ciphers[0].working);
    let points = aoww_core::sim::cryptology::cipher_strength(&world, 1) * 2;
    world.people.agency[0].as_mut().unwrap().ciphers[0] = CipherProgress { target: 1, points, ..Default::default() };
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[order(CipherAction::Activate)]);
    assert_eq!(world.people.agency[0].as_ref().unwrap().ciphers[0].active_days, world.st.defines.crypto_active_days);
    world.people.agency[0].as_mut().unwrap().upgrades.clear();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[order(CipherAction::Start)]);
    assert!(!world.people.agency[0].as_ref().unwrap().ciphers[0].working, "queued action rechecks the department");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn cipher_panel_only_exposes_available_buttons_at_1280() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (mut ui, windows) = crate::gpu::new_ui(&dir, "english");
    let mut world = cipher_world();
    let state = IntelligenceUi { crypto: true, target: Some(1), ..Default::default() };
    let mut canvas = Image::new(1280, 800);
    let mut render = |world: &World| {
        ui.clear_controls();
        draw(
            &mut ui,
            &mut canvas,
            &windows,
            &crate::query::government::intelligence_panel(
                &crate::query::RULES,
                world,
                &crate::query::take_snapshot(&crate::query::RULES, world),
                0,
                state.target,
            ),
            &state,
        );
        assert!(ui.hits.iter().all(|hit| hit.rect.y + hit.rect.h <= 800.0));
        ui.hits.iter().map(|h| h.name.clone()).collect::<Vec<_>>()
    };
    let locked = render(&world);
    assert!(locked.contains(&"intel_crypto_upgrade_0".into()));
    assert!(!locked.contains(&"intel_cipher_start".into()));
    world.people.agency[0].as_mut().unwrap().upgrades.push((0, 1));
    assert!(render(&world).contains(&"intel_cipher_start".into()));
    aoww_core::sim::cryptology::cipher_command(&mut world, CountryId(0), 1, "start").unwrap();
    let working = render(&world);
    assert!(working.contains(&"intel_cipher_stop".into()));
    assert!(!working.contains(&"intel_cipher_activate".into()));
    let points = aoww_core::sim::cryptology::cipher_strength(&world, 1) * 2;
    world.people.agency[0].as_mut().unwrap().ciphers[0].points = points;
    assert!(render(&world).contains(&"intel_cipher_activate".into()));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn named_candidates_can_be_hired_from_the_panel() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let Some((mut world, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let eng = data.tag("ENG").unwrap();
    world.people.agency[eng as usize] = Some(Agency { created: true, ..Default::default() });
    let pool: Vec<u64> = world.intel.recruitment.pool().list_candidates(eng).iter().map(|k| k.id.0).collect();
    assert!(pool.len() > 3, "Britain starts with more candidates than one page");
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, windows) = crate::gpu::new_ui(&dir, language);
        let mut render = |world: &World, name: &str| {
            let mut canvas = Image::new(width, height);
            ui.clear_controls();
            draw(
                &mut ui,
                &mut canvas,
                &windows,
                &crate::query::government::intelligence_panel(
                    &crate::query::RULES,
                    world,
                    &crate::query::take_snapshot(&crate::query::RULES, world),
                    eng,
                    None,
                ),
                &IntelligenceUi::default(),
            );
            if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
                let path = std::path::Path::new(&out).join(format!("intel-candidates-{name}-{language}.png"));
                let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), canvas.width, canvas.height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
            }
            assert!(ui.hits.iter().all(|hit| hit.rect.y + hit.rect.h <= height as f32), "{language}: every control on screen");
            ui.hits.iter().map(|h| h.name.clone()).collect::<Vec<_>>()
        };
        let open = render(&world, "open");
        for id in &pool[..3] {
            assert!(open.contains(&format!("intel_hire_{id}")), "{language}: candidate {id} can be hired");
        }
        assert!(!open.contains(&format!("intel_hire_{}", pool[3])), "three a page");
        assert!(open.contains(&"intel_candidates_next".to_owned()));
        let mut hired = world.clone();
        let Some(Action::Hire(id)) = click(&format!("intel_hire_{}", pool[0])) else { panic!("hire routes") };
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut hired,
            &[crate::sim::Command::Intelligence(crate::sim::IntelligenceCommand::RecruitCandidate {
                owner: CountryId(eng),
                candidate: id,
            })],
        );
        assert!(hired.intel.recruitment.get_in_flight(eng, crate::operative_recruitment_pool::CandidateId(id)).is_some());
        let busy = render(&hired, "recruiting");
        assert!(
            !busy.iter().any(|h| h.starts_with("intel_hire_") || h.starts_with("intel_recruit_")),
            "{language}: the only slot is taken"
        );
    }
}

#[test]
fn all_exposed_intelligence_actions_have_explicit_routes() {
    assert!(matches!(click("creation_button"), Some(Action::Create)));
    assert!(matches!(click("cancel_creation_button"), Some(Action::CancelCreation)));
    assert!(matches!(click("cancel_upgrade"), Some(Action::CancelUpgrade)));
    assert!(matches!(click("intel_recruit_2"), Some(Action::Recruit(2))));
    assert!(matches!(click("intel_hire_12"), Some(Action::Hire(12))));
    assert!(matches!(click("intel_candidates_next"), Some(Action::CandidatesScroll(true))));
    assert!(matches!(click("intel_upgrade_slots"), Some(Action::UpgradeOperativeSlot)));
    assert!(matches!(click("intel_branch_training"), Some(Action::UpgradeOperativeSlot)));
    assert!(matches!(click("intel_network_assign"), Some(Action::AssignNetwork)));
    assert!(matches!(click("intel_target_41"), Some(Action::SelectTarget(41))));
    assert!(matches!(click("intel_prepare_7"), Some(Action::Prepare(7))));
    assert!(matches!(click("intel_cancel_7_41"), Some(Action::Cancel(7, 41))));
    assert!(click("unrelated_control").is_none());
}

#[test]
fn explicit_network_picker_routes_and_target_change_clear_old_anchor_selection() {
    assert!(matches!(click("intel_networks_tab"), Some(Action::Networks)));
    assert!(matches!(click("intel_anchor_button"), Some(Action::ToggleAnchors)));
    assert!(matches!(click("intel_anchor_12"), Some(Action::SelectAnchor(12))));
    assert!(matches!(click("intel_anchors_next"), Some(Action::AnchorsPage(true))));
    let mut state =
        IntelligenceUi { target: Some(1), network_anchor: Some(12), anchor_page: 3, choosing_anchor: true, ..Default::default() };
    state.select_target(2);
    assert_eq!(state.target, Some(2));
    assert_eq!(state.network_anchor, None);
    assert_eq!(state.anchor_page, 0);
    assert!(!state.choosing_anchor);
    assert!(click("intel_anchor_bad").is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary GUI assets")]
fn foreign_country_detail_keeps_hidden_names_private_and_pages_in_both_languages() {
    let dir = crate::testkit::game_dir().expect("native UI assets");
    let data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    let mut world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(6, 3, 0)), &data, WarMode::None, 1.0);
    for ideas in &mut world.politics.ideas {
        ideas.clear();
    }
    world.people.country_leaders.fill(None);
    world.politics.ideology.fill(crate::country_ai::Ideology::Neutrality);
    world.training_state.templates[1][0].name = "private-template-name".into();
    world.equipment.stockpiles[1][4] = 130;
    world.pools.fighters[1] = 42;
    let low = crate::query::government::intelligence_panel(
        &crate::query::RULES,
        &world,
        &crate::query::take_snapshot(&crate::query::RULES, &world),
        0,
        Some(1),
    );
    Arc::make_mut(&mut Arc::make_mut(&mut world.st).idea_data).ideas.insert(
        "open_ledger_gui".into(),
        crate::ideas_data::IdeaDef {
            modifiers: [
                ("civilian_intel_to_others".into(), 100.0),
                ("army_intel_to_others".into(), 100.0),
                ("navy_intel_to_others".into(), 100.0),
                ("airforce_intel_to_others".into(), 100.0),
            ]
            .into(),
            ..Default::default()
        },
    );
    world.politics.ideas[1].push("open_ledger_gui".into());
    let high = crate::query::government::intelligence_panel(
        &crate::query::RULES,
        &world,
        &crate::query::take_snapshot(&crate::query::RULES, &world),
        0,
        Some(1),
    );
    let before = crate::testkit::world_bytes(&world);
    let shots = std::env::var_os("AOWW_SHOT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/validation/round3-integration/shots"));
    std::fs::create_dir_all(&shots).unwrap();
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, windows) = crate::gpu::new_ui(&dir, language);
        let hidden = country_detail_rows(&low, &ui.loc).join(" ");
        assert!(hidden.contains("???"));
        assert!(!hidden.contains("private-template-name"));
        let visible = country_detail_rows(&high, &ui.loc).join(" ");
        assert!(visible.contains("private-template-name"));
        assert!(visible.contains("130") && visible.contains("42"));
        assert!(matches!(click("intel_counts_open"), Some(Action::InspectCountry)));
        for (scroll, next, page) in [(0, true, "first"), (usize::MAX, false, "last")] {
            ui.clear_controls();
            let mut canvas = Image::new(width, height);
            draw(
                &mut ui,
                &mut canvas,
                &windows,
                &high,
                &IntelligenceUi { target: Some(1), detail: Some(Detail::Country), detail_scroll: scroll, ..Default::default() },
            );
            assert_eq!(ui.control_states["intel_details_next"].1, next);
            assert!(ui.hits.iter().any(|h| h.name == "intel_details_close"));
            assert!(ui.control_states.values().all(|(r, _, _)| r.y + r.h <= height as f32));
            let file = std::fs::File::create(shots.join(format!("intel-country-{page}-{language}.png"))).unwrap();
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
        }
    }
    assert_eq!(crate::testkit::world_bytes(&world), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary GUI assets")]
fn foreign_research_detail_keeps_hidden_names_private_and_pages_in_both_languages() {
    let shot_dir = std::env::var_os("AOWW_SHOT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/validation/stage1-round3/shots"));
    std::fs::create_dir_all(&shot_dir).unwrap();
    let save_canvas = |canvas: &Image, name: &str| {
        let file = std::fs::File::create(shot_dir.join(name)).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), canvas.width, canvas.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
    };
    let dir = crate::testkit::game_dir().expect("native UI assets");
    let mut data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    let tech = &mut data.tech;
    tech.techs = (0..20)
        .map(|i| crate::tech::Technology { id: format!("intel_{i:02}"), folder: "industry_folder".into(), ..Default::default() })
        .collect();
    tech.id_to_index = tech.techs.iter().enumerate().map(|(i, t)| (t.id.clone(), i as u16)).collect();
    let mut world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(6, 3, 0)), &data, WarMode::None, 1.0);
    world.research.researched[1] = vec![true; 20];
    world.research.researched[1][19] = false;
    world.research.current_research[1] = vec![Some((19, 25, 100)), None, None, None];
    world.politics.ideas[1].clear();
    let low = crate::query::government::intelligence_panel(
        &crate::query::RULES,
        &world,
        &crate::query::take_snapshot(&crate::query::RULES, &world),
        0,
        Some(1),
    );
    let hidden = low.foreign_research.as_ref().expect("known synthetic technology categories");
    assert_eq!(hidden.completed_counts[0], None);
    assert_eq!(hidden.completed[0], None);
    assert_eq!(hidden.current[0], None);
    let before = crate::testkit::world_bytes(&world);
    for (language, translated) in [("english", "Localised research"), ("simp_chinese", "本地化研究")] {
        let (mut ui, windows) = crate::gpu::new_ui(&dir, language);
        ui.loc.entries.insert("intel_00".into(), translated.into());
        let low_rows = research_detail_rows(&low, &ui.loc, 0).join(" ");
        assert!(low_rows.contains(&ui.loc.text("ENGINE_INTEL_RESEARCH_UNKNOWN")));
        assert!(!low_rows.contains("intel_00") && !low_rows.contains(translated));
        let mut canvas = Image::new(if language == "english" { 1280 } else { 1920 }, if language == "english" { 800 } else { 1080 });
        draw(&mut ui, &mut canvas, &windows, &low, &IntelligenceUi { recon: true, target: Some(1), ..Default::default() });
        assert!(ui.hits.iter().any(|h| h.name == "intel_research_open"));
        assert!(matches!(click("intel_research_open"), Some(Action::InspectResearch(0))));
        assert!(matches!(click("intel_research_category_1"), Some(Action::InspectResearch(1))));
        assert!(click("intel_research_category_4").is_none());
    }
    assert_eq!(crate::testkit::world_bytes(&world), before);
    Arc::make_mut(&mut Arc::make_mut(&mut world.st).idea_data).ideas.insert(
        "open_research_gui".into(),
        crate::ideas_data::IdeaDef {
            modifiers: [("civilian_intel_to_others".into(), 80.0), ("army_intel_to_others".into(), 80.0)].into(),
            ..Default::default()
        },
    );
    world.politics.ideas[1].push("open_research_gui".into());
    let high = crate::query::government::intelligence_panel(
        &crate::query::RULES,
        &world,
        &crate::query::take_snapshot(&crate::query::RULES, &world),
        0,
        Some(1),
    );
    let before = crate::testkit::world_bytes(&world);
    for (language, translated, width, height) in [("english", "Localised research", 1280, 800), ("simp_chinese", "本地化研究", 1920, 1080)]
    {
        let (mut ui, windows) = crate::gpu::new_ui(&dir, language);
        ui.loc.entries.insert("intel_00".into(), translated.into());
        let rows = research_detail_rows(&high, &ui.loc, 0).join(" ");
        assert!(rows.contains(translated) && rows.contains("intel_19"));
        let empty = research_detail_rows(&high, &ui.loc, 1).join(" ");
        assert!(!empty.contains("intel_00") && !empty.contains(&ui.loc.text("ENGINE_INTEL_RESEARCH_UNKNOWN")));
        for (scroll, next, page) in [(0, true, "first"), (usize::MAX, false, "last")] {
            ui.clear_controls();
            let mut canvas = Image::new(width, height);
            draw(
                &mut ui,
                &mut canvas,
                &windows,
                &high,
                &IntelligenceUi { target: Some(1), detail: Some(Detail::Research(0)), detail_scroll: scroll, ..Default::default() },
            );
            assert_eq!(ui.control_states["intel_details_next"].1, next);
            assert!(ui.hits.iter().any(|h| h.name == "intel_research_category_1"));
            assert!(ui.control_states.values().all(|(r, _, _)| r.y + r.h <= height as f32));
            save_canvas(&canvas, &format!("intel-research-{page}-{language}.png"));
        }
        ui.clear_controls();
        let mut canvas = Image::new(width, height);
        draw(
            &mut ui,
            &mut canvas,
            &windows,
            &high,
            &IntelligenceUi { target: Some(1), detail: Some(Detail::Research(1)), ..Default::default() },
        );
        assert!(ui.hits.iter().any(|h| h.name == "intel_research_category_0"));
    }
    assert_eq!(crate::testkit::world_bytes(&world), before);
    Arc::make_mut(&mut Arc::make_mut(&mut world.st).tech).techs[0].folder = "unknown_mod_folder".into();
    let unknown = crate::query::government::intelligence_panel(
        &crate::query::RULES,
        &world,
        &crate::query::take_snapshot(&crate::query::RULES, &world),
        0,
        Some(1),
    );
    assert!(unknown.foreign_research.is_none());
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, windows) = crate::gpu::new_ui(&dir, language);
        assert_eq!(research_detail_rows(&unknown, &ui.loc, 0), vec![ui.loc.text("ENGINE_INTEL_RESEARCH_UNAVAILABLE")]);
        let mut canvas = Image::new(width, height);
        draw(
            &mut ui,
            &mut canvas,
            &windows,
            &unknown,
            &IntelligenceUi { target: Some(1), detail: Some(Detail::Research(0)), ..Default::default() },
        );
        assert!(ui.control_states.values().all(|(r, _, _)| r.y + r.h <= height as f32));
        save_canvas(&canvas, &format!("intel-research-unknown-{language}.png"));
    }
    let mut state = IntelligenceUi { target: Some(1), detail: Some(Detail::Research(0)), detail_scroll: 12, ..Default::default() };
    state.select_target(0);
    assert!(state.detail.is_none() && state.detail_scroll == 0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary GUI assets")]
fn separate_network_tab_keeps_anchor_assignment_visible_with_ten_operatives() {
    let dir = crate::testkit::game_dir().expect("native UI assets");
    let (mut ui, windows) = crate::gpu::new_ui(&dir, "simp_chinese");
    let mut data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    data.states[1].victory_points[0].1 = 15;
    let mut intel = IntelData::default();
    intel.upgrades.push(UpgradeDef { new_operative_slots: vec![9], ..Default::default() });
    data.intel_data = Arc::new(intel);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(6, 3, 0)), &data, WarMode::None, 1.0);
    w.people.agency[0] = Some(Agency {
        created: true,
        upgrades: vec![(0, 1)],
        operatives: (0..10).map(|slot| crate::sim::Operative { slot, ready: true, ..Default::default() }).collect(),
        ..Default::default()
    });
    let snap = crate::query::take_snapshot(&crate::query::RULES, &w);
    let view = crate::query::government::intelligence_panel(&crate::query::RULES, &w, &snap, 0, Some(1));
    let mut canvas = Image::new(1280, 800);
    ui.clear_controls();
    draw(
        &mut ui,
        &mut canvas,
        &windows,
        &view,
        &IntelligenceUi { networks: true, target: Some(1), network_anchor: Some(1), ..Default::default() },
    );
    assert!(ui.hits.iter().any(|h| h.name == "intel_network_assign"));
    assert!(ui.hits.iter().any(|h| h.name == "intel_anchor_button"));
    assert!(ui.hits.iter().all(|h| h.rect.y + h.rect.h <= 800.0), "network actions remain on screen regardless of agency roster length");
    let command = crate::query::government::intelligence_network_command(&w, 0, 1, 1).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    let network = crate::query::government::intelligence_network_view(&w, 0, 1).unwrap();
    assert_eq!(network.anchors.iter().find(|a| a.state == 1).unwrap().slots.len(), 10);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn active_operations_keep_a_cancel_hit_target() {
    let Some(dir) = crate::testkit::game_dir() else {
        return;
    };
    let (mut ui, windows) = crate::gpu::new_ui(&dir, "simp_chinese");
    let map = Arc::new(crate::testkit::grid_map(6, 3, 0));
    let mut data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    let mut intel = IntelData::default();
    intel.upgrades.push(UpgradeDef { id: "upgrade_training_centers".into(), new_operative_slots: vec![1], ..Default::default() });
    intel.operations.push(OperationDef {
        id: "operation_make_resistance_contacts".into(),
        days: 6,
        network_strength: 0,
        operatives: 1,
        ..Default::default()
    });
    data.intel_data = Arc::new(intel);
    let mut world = crate::sim::new_world(map, &data, WarMode::None, 1.0);
    world.people.agency[0] = Some(Agency {
        created: true,
        operatives: vec![crate::sim::Operative { slot: 0, ready: true, ..Default::default() }],
        networks: vec![(1, 100)],
        operations: vec![RunningOperation { def: 0, target: 1, days_left: 6, operatives: vec![0] }],
        ..Default::default()
    });
    let snap = crate::query::take_snapshot(&crate::query::RULES, &world);
    let mut canvas = Image::new(1600, 900);
    ui.clear_controls();
    draw(
        &mut ui,
        &mut canvas,
        &windows,
        &crate::query::government::intelligence_panel(&crate::query::RULES, &world, &snap, 0, Some(1)),
        &IntelligenceUi { target: Some(1), choosing_target: false, op_scroll: 0, ..Default::default() },
    );
    assert!(
        ui.hits.iter().any(|hit| hit.name == "intel_cancel_0_1"),
        "a running operation remains cancellable even while all agents are busy; remaining hits: {:?}",
        ui.hits.iter().map(|hit| (&hit.name, hit.rect)).collect::<Vec<_>>()
    );
    assert!(ui.hits.iter().any(|hit| hit.name == "intel_upgrade_slots"), "the slot upgrade has a click target");
    assert!(ui.hits.iter().any(|hit| hit.name == "close_button"));
    if let Ok(path) = std::env::var("AOWW_SHOT") {
        let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), canvas.width, canvas.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
    }
}

#[test]
fn agency_operatives_and_resistance_contacts_play_through() {
    let map = Arc::new(crate::testkit::grid_map(6, 3, 0));
    let mut data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    data.states[1].victory_points[0].1 = 15;
    let mut intel = IntelData::default();
    intel.agencies.push(AgencyDef { names: vec!["Agency A".into()], default_tag: Some("AAA".into()), ..Default::default() });
    intel.default_by_tag.insert("AAA".into(), 0);
    intel.upgrades.push(UpgradeDef {
        id: "upgrade_training_centers".into(),
        factories_per_day: 10,
        new_operative_slots: vec![1],
        ..Default::default()
    });
    intel.operations = vec![OperationDef {
        id: "operation_make_resistance_contacts".into(),
        days: 2,
        network_strength: 40,
        operatives: 2,
        awarded_tokens: vec!["token_resistance_contacts".into()],
        ..Default::default()
    }];
    intel.token_defs.insert(
        "token_resistance_contacts".into(),
        crate::intelligence::OperationTokenDef {
            name: "token_resistance_contacts".into(),
            category: Some(crate::intel_visibility::IntelCategory::Army),
            intel_gain: 5.0,
            ..Default::default()
        },
    );
    intel.operation_index.insert("operation_make_resistance_contacts".into(), 0);
    data.intel_data = Arc::new(intel);
    let mut world = crate::sim::new_world(map.clone(), &data, WarMode::None, 1.0);

    let mut low_factory_data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 4);
    low_factory_data.intel_data = Arc::clone(&data.intel_data);
    let mut low_factory_world = crate::sim::new_world(map.clone(), &low_factory_data, WarMode::None, 1.0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut low_factory_world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::CreateAgency { owner: CountryId(0) })],
    );
    assert!(low_factory_world.people.agency[0].is_none(), "vanilla creation needs five free civilian factories");

    let civ = crate::testkit::economy_for_imports(&world)[0].1;
    let free_before = crate::testkit::free_civs(&world, 0, civ);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::CreateAgency { owner: CountryId(0) })],
    );
    assert_eq!(crate::testkit::free_civs(&world, 0, civ), free_before - 5, "agency creation reserves its five factories");
    assert_eq!(world.people.agency[0].as_ref().unwrap().def, 0, "creation selects the country's vanilla agency identity");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyCreation { owner: CountryId(0) })],
    );
    assert!(world.people.agency[0].is_none(), "cancelling creation removes the pending agency");
    assert_eq!(crate::testkit::free_civs(&world, 0, civ), free_before, "cancelling releases the reserved factories");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::CreateAgency { owner: CountryId(0) })],
    );
    for _ in 0..30 {
        aoww_core::sim::world_day::step_day(&mut world);
    }
    assert!(world.people.agency[0].as_ref().unwrap().created);
    assert_eq!(crate::testkit::free_civs(&world, 0, civ), free_before, "creation releases its factory reservation");

    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(0), upgrade: 0 })],
    );
    assert_eq!(crate::testkit::free_civs(&world, 0, civ), free_before - 10, "the source upgrade reserves ten factories");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::CancelAgencyUpgrade { owner: CountryId(0) })],
    );
    assert!(world.people.agency[0].as_ref().unwrap().building.is_none());
    assert_eq!(crate::testkit::free_civs(&world, 0, civ), free_before, "cancelled upgrades release their factories");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(0), upgrade: 0 })],
    );
    for _ in 0..30 {
        aoww_core::sim::world_day::step_day(&mut world);
    }
    assert_eq!(crate::testkit::free_civs(&world, 0, civ), free_before, "finishing the upgrade releases its factories");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            Command::Intelligence(crate::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(0), slot: 0 }),
            Command::Intelligence(crate::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(0), slot: 1 }),
            Command::Intelligence(crate::sim::IntelligenceCommand::RecruitOperative { owner: CountryId(0), slot: 2 }),
        ],
    );
    assert_eq!(world.people.agency[0].as_ref().unwrap().operatives.len(), 2, "only unlocked slots can be recruited");
    for _ in 0..30 {
        aoww_core::sim::world_day::step_day(&mut world);
    }

    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::AssignOperativesAt {
            owner: CountryId(0),
            target: 1,
            state: 1,
            operatives: vec![0, 0],
        })],
    );
    assert!(world.people.agency[0].as_ref().unwrap().operations.is_empty(), "duplicate slot assignments are rejected");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::AssignOperativesAt {
            owner: CountryId(0),
            target: 1,
            state: 1,
            operatives: vec![0, 1],
        })],
    );
    for _ in 0..67 {
        aoww_core::sim::world_day::step_day(&mut world);
    }
    assert!(
        (aoww_core::sim::intel_networks::intel_network_strength_in(&world, CountryId(0), 1, 1) - 40.2).abs() < 0.000_001,
        "native .4 operative gain with .5 same-anchor stacking"
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: 0,
            target: 1,
            operatives: vec![0, 1],
        })],
    );
    assert_eq!(world.people.agency[0].as_ref().unwrap().operations.len(), 1, "busy operatives cannot be double-assigned");
    assert_eq!(world.people.agency[0].as_ref().unwrap().operations[0].def, u16::MAX, "only the network posting remains active");

    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::RecallOperatives { owner: CountryId(0), target: 1 })],
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: 0,
            target: 1,
            operatives: vec![0, 1],
        })],
    );
    assert_eq!(world.people.agency[0].as_ref().unwrap().operations.len(), 1);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::CancelOperation { owner: CountryId(0), operation: 0, target: 1 })],
    );
    assert!(world.people.agency[0].as_ref().unwrap().operations.is_empty());
    assert_eq!(idle_ready_slots(&world, 0).len(), 2, "cancel releases both operatives");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
            owner: CountryId(0),
            operation: 0,
            target: 1,
            operatives: vec![0, 1],
        })],
    );
    for _ in 0..2 {
        aoww_core::sim::world_day::step_day(&mut world);
    }
    assert!(aoww_core::sim::intel_networks::has_operation_token(&world, CountryId(0), 1, "token_resistance_contacts"));
    assert!(world.people.agency[0].as_ref().unwrap().operations.is_empty(), "completed operations release their operatives");

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join(format!(
        "aoww-intelligence-{}-{}.sav",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let checksum = aoww_core::sim::world_day::checksum(&world);
    aoww_core::sim::save_state::save_to(&world, &path).unwrap();
    let mut loaded = crate::sim::new_world(map, &data, WarMode::None, 1.0);
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).ok();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), checksum, "anchored agency state survives a current save");
}

#[cfg(test)]
mod flow_tests {
    use super::super::*;
    use crate::sim::{Agency, WarMode};
    use std::sync::Arc;
    fn assert_detail_body_glyphs(ui: &mut Ui, language: &str) {
        // Missing fonts formerly returned before labels or glyphs were drawn;
        // checking only controls allowed an entirely empty details page to pass.
        let rows = ui.labels.iter().filter(|(_, r)| r.h == 40.0).map(|(text, r)| (text.clone(), r.w)).collect::<Vec<_>>();
        assert!(!rows.is_empty(), "{language}: details must contain rendered body labels");
        for (text, width) in rows {
            let mut probe = Image::new(width.ceil() as u32, 40);
            body_text(ui, &mut probe, &text, Rect { x: 0.0, y: 0.0, w: width, h: 40.0 });
            assert!(
                probe.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 4,
                "{language}: body text has no visible glyphs: {text}"
            );
        }
    }
    #[test]
    fn intelligence_flow_gui_actions_route_retirement_details_and_paging() {
        assert!(matches!(click("intel_retire_9"), Some(Action::Retire(9))));
        assert!(matches!(click("intel_inspect_operative_9"), Some(Action::InspectOperative(9))));
        assert!(matches!(click("intel_inspect_candidate_123"), Some(Action::InspectCandidate(123))));
        assert!(matches!(click("intel_inspect_operation_17"), Some(Action::InspectOperation(17))));
        assert!(matches!(click("intel_operatives_next"), Some(Action::OperativesScroll(true))));
        assert!(matches!(click("intel_details_close"), Some(Action::CloseDetails)));
        assert!(matches!(click("intel_details_next"), Some(Action::DetailsScroll(true))));
        assert!(click("intel_retire_invalid").is_none());
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary GUI assets")]
    fn intelligence_flow_gui_ten_operatives_have_accessible_retirement_and_complete_trait_details() {
        let dir = crate::testkit::game_dir().expect("native GUI assets");
        let mut data = crate::testkit::grid_data(12, 3, &["AAA", "BBB"], 0, 20);
        let mut intel = crate::intelligence::IntelData::default();
        intel.upgrades.push(crate::intelligence::UpgradeDef {
            id: "upgrade_training_centers".into(),
            new_operative_slots: vec![9],
            ..Default::default()
        });
        let mut effects = std::collections::BTreeMap::new();
        effects.insert("operation_infiltrate_risk".into(), -0.25);
        effects.insert("operation_infiltrate_outcome".into(), 0.25);
        for i in 0..22 {
            effects.insert(format!("unsupported_effect_{i}"), i as f32 / 100.0);
        }
        intel.operative_traits.insert(
            "flow_trait".into(),
            crate::intelligence::OperativeTraitDef {
                modifiers: effects,
                unsupported: (0..22).map(|i| format!("unsupported_effect_{i}")).collect(),
                ..Default::default()
            },
        );
        data.intel_data = Arc::new(intel);
        let mut world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
        world.people.agency[0] = Some(Agency { created: true, upgrades: vec![(0, 1)], ..Default::default() });
        for i in 0..10 {
            let text = format!(
                "create_operative_leader = {{ name = \"Operative {i}\" traits = {{ flow_trait unknown_trait }} nationalities = {{ AAA BBB }} bypass_recruitment = yes }}"
            );
            aoww_core::script::effect_dispatch::run_effects(
                &mut world,
                &crate::pdx::Script::from_block(&crate::pdx::parse(&text).0, &Default::default()),
                0,
            );
        }
        let captive = world.people.agency[0].as_mut().unwrap().operatives.iter_mut().find(|o| o.slot == 9).unwrap();
        captive.ready = false;
        captive.captured = Some(1);
        captive.days_left = 10;
        let before = crate::testkit::world_bytes(&world);
        let view = crate::query::government::intelligence_panel(
            &crate::query::RULES,
            &world,
            &crate::query::take_snapshot(&crate::query::RULES, &world),
            0,
            Some(1),
        );
        for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
            let (mut ui, windows) = crate::gpu::new_ui(&dir, language);
            for (name, state) in [
                ("roster", IntelligenceUi { operative_scroll: 9, ..Default::default() }),
                ("traits", IntelligenceUi { detail: Some(Detail::Operative(9)), ..Default::default() }),
                ("traits-last", IntelligenceUi { detail: Some(Detail::Operative(9)), detail_scroll: 999, ..Default::default() }),
            ] {
                let mut canvas = Image::new(width, height);
                ui.clear_controls();
                draw(&mut ui, &mut canvas, &windows, &view, &state);
                assert!(
                    ui.control_states.values().all(|(r, _, _)| r.y + r.h <= height as f32),
                    "{language} {name}: no controls below the viewport"
                );
                if name == "roster" {
                    assert!(ui.hits.iter().any(|h| h.name == "intel_inspect_operative_9"));
                    assert!(!ui.hits.iter().any(|h| h.name == "intel_retire_9"));
                    assert!(!ui.control_states["intel_retire_9"].1);
                    assert!(ui.hits.iter().any(|h| h.name == "intel_retire_8"));
                } else {
                    assert!(ui.hits.iter().any(|h| h.name == "intel_details_close"));
                    assert!(ui.hits.iter().any(|h| h.name == if name == "traits" { "intel_details_next" } else { "intel_details_prev" }));
                    assert_detail_body_glyphs(&mut ui, language);
                }
                if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
                    let path = std::path::Path::new(&out).join(format!("intelligence-flow-{name}-{language}.png"));
                    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), width, height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
                }
            }
        }
        assert_eq!(crate::testkit::world_bytes(&world), before, "all GUI rendering is read-only");
    }

    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary GUI assets")]
    fn intelligence_flow_gui_operation_cost_details_show_payment_pause_refund_and_remain_read_only() {
        let dir = crate::testkit::game_dir().expect("native GUI assets");
        let mut data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
        let mut intel = crate::intelligence::IntelData::default();
        let mut def =
            crate::intelligence::OperationDef { id: "operation_infiltrate_civilian".into(), operatives: 1, days: 30, ..Default::default() };
        def.costs.equipment.equipment.insert("infantry_equipment".into(), 100);
        def.costs.equipment.factories.push(crate::intelligence::operation_costs::FactoryCost { amount: 2, days: 15 });
        intel.operations.push(def);
        data.intel_data = Arc::new(intel);
        let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(6, 3, 0)), &data, WarMode::None, 1.0);
        w.people.agency[0] = Some(Agency {
            created: true,
            operatives: vec![crate::sim::Operative { slot: 0, ready: true, ..Default::default() }],
            ..Default::default()
        });
        w.equipment.stockpiles[0][0] = 20;
        for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
            let (mut ui, windows) = crate::gpu::new_ui(&dir, language);
            for (name, pending) in [("preview", false), ("pending", true)] {
                let mut world = w.clone();
                if pending {
                    let _ = aoww_core::sim::world_commands::apply_commands(
                        &mut world,
                        &[crate::sim::Command::Intelligence(crate::sim::IntelligenceCommand::PrepareOperation {
                            owner: crate::sim::CountryId(0),
                            operation: 0,
                            target: 1,
                            operatives: vec![0],
                        })],
                    );
                }
                let before = crate::testkit::world_bytes(&world);
                let view = crate::query::government::intelligence_panel(
                    &crate::query::RULES,
                    &world,
                    &crate::query::take_snapshot(&crate::query::RULES, &world),
                    0,
                    Some(1),
                );
                let mut canvas = Image::new(width, height);
                ui.clear_controls();
                draw(
                    &mut ui,
                    &mut canvas,
                    &windows,
                    &view,
                    &IntelligenceUi { target: Some(1), detail: Some(Detail::Operation(0)), ..Default::default() },
                );
                assert!(ui.control_states.values().all(|(r, _, _)| r.y + r.h <= height as f32));
                assert!(ui.hits.iter().any(|h| h.name == if pending { "intel_cancel_0_1" } else { "intel_prepare_0" }));
                assert_eq!(view.operations[0].preparation.as_ref().unwrap().equipment[0].1, 100);
                assert_eq!(view.operations[0].preparation.as_ref().unwrap().equipment[0].2, if pending { 20 } else { 0 });
                assert_detail_body_glyphs(&mut ui, language);
                assert_eq!(crate::testkit::world_bytes(&world), before);
                if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
                    let path = std::path::Path::new(&out).join(format!("intelligence-cost-{name}-{language}.png"));
                    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), width, height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
                }
            }
        }
    }
}

#[cfg(test)]
mod coordinated_gui_tests {
    use super::super::*;
    use crate::sim::CountryId;
    fn coordinated_prepare_command(
        w: &crate::sim::World,
        snap: &crate::view::Snapshot,
        owner: u16,
        state: &IntelligenceUi,
        operation: usize,
    ) -> Result<crate::sim::Command, String> {
        let (target, region, wing, mission) = coordinated_prepare_selection(state)?;
        crate::query::government::intelligence_coordinated_strike_command(
            &crate::query::RULES,
            w,
            snap,
            owner,
            target,
            operation,
            region,
            wing,
            mission,
        )
    }
    #[test]
    fn coordinated_gui_explicit_region_mission_wing_dispatch_and_stale_source_rejection() {
        let (mut world, operation, wing, _, region) = crate::testkit::intel_operation_physical_fixture();
        let snapshot = crate::query::take_snapshot(&crate::query::RULES, &world);
        let view = crate::query::government::intelligence_panel(&crate::query::RULES, &world, &snapshot, 1, Some(0));
        let mut state = IntelligenceUi { target: Some(0), detail: Some(Detail::Operation(operation)), ..Default::default() };
        assert!(coordinated_prepare_command(&world, &snapshot, 1, &state, operation).is_err());
        state.cycle_covert(&view, &click("intel_covert_region").unwrap());
        assert_eq!(state.covert_region, Some(region));
        assert!(state.covert_wing.is_none());
        state.cycle_covert(&view, &click("intel_covert_wing").unwrap());
        assert_eq!(state.covert_wing, Some(wing));
        assert_eq!(state.covert_mission, 0);
        let command = coordinated_prepare_command(&world, &snapshot, 1, &state, operation).unwrap();
        assert!(
            matches!(command,crate::sim::Command::Intelligence(crate::sim::IntelligenceCommand::PrepareCoordinatedStrike{strategic_region,wing:selected,mission:crate::sim::AirMission::PortStrike,..})if strategic_region==region&&selected==wing)
        );
        let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[command]);
        assert_eq!(aoww_core::sim::intel_operation_effects::coordinated_strike_results(&world, CountryId(1)).len(), 1);
        crate::testkit::assert_world_unchanged!(
            world,
            assert!(coordinated_prepare_command(&world, &snapshot, 1, &state, operation).is_err())
        );
        state.cycle_covert(&view, &Action::CovertMission);
        assert_eq!(state.covert_mission, 1);
        assert!(state.covert_wing.is_none());
        assert!(coordinated_prepare_command(&world, &snapshot, 1, &state, operation).is_err());
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "requires native fonts and panel assets")]
    fn coordinated_gui_controls_results_and_errors_render_read_only_in_both_languages() {
        let dir = crate::testkit::game_dir().expect("native GUI assets REQUIRED");
        let (world, operation, wing, _, region) = crate::testkit::intel_operation_physical_fixture();
        let snapshot = crate::query::take_snapshot(&crate::query::RULES, &world);
        let view = crate::query::government::intelligence_panel(&crate::query::RULES, &world, &snapshot, 1, Some(0));
        let bytes = crate::testkit::world_bytes(&world);
        let mut settled = world.clone();
        let selected = IntelligenceUi { target: Some(0), covert_region: Some(region), covert_wing: Some(wing), ..Default::default() };
        let cmd = coordinated_prepare_command(&settled, &snapshot, 1, &selected, operation).unwrap();
        let _ = aoww_core::sim::world_commands::apply_commands(&mut settled, &[cmd]);
        aoww_core::sim::world_day::step_day(&mut settled);
        aoww_core::sim::world_day::step_day(&mut settled);
        let status_view = crate::query::government::intelligence_panel(
            &crate::query::RULES,
            &settled,
            &crate::query::take_snapshot(&crate::query::RULES, &settled),
            1,
            Some(0),
        );
        assert!(!status_view.coordinated_strike.as_ref().unwrap().results.is_empty());
        let settled_bytes = crate::testkit::world_bytes(&settled);
        for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
            let (mut ui, windows) = crate::gpu::new_ui(&dir, language);
            for selected in [false, true] {
                let state = IntelligenceUi {
                    target: Some(0),
                    detail: Some(Detail::Operation(operation)),
                    covert_region: selected.then_some(region),
                    covert_wing: selected.then_some(wing),
                    covert_error: (!selected).then(|| "ENGINE_COVERT_PICK_REGION".into()),
                    ..Default::default()
                };
                let mut canvas = Image::new(width, height);
                ui.clear_controls();
                draw(&mut ui, &mut canvas, &windows, &view, &state);
                for name in ["intel_covert_region", "intel_covert_mission", "intel_covert_wing"] {
                    assert!(ui.control_states.contains_key(name));
                }
                assert_eq!(ui.control_states[&format!("intel_covert_prepare_{operation}")].1, selected);
                assert!(ui.control_states.values().all(|(rect, _, _)| rect.y + rect.h <= height as f32));
                assert!(ui.labels.iter().any(|(text, _)| text.contains(if language == "english" { "region" } else { "區域" })));
                assert!(canvas.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 100);
                assert_eq!(crate::testkit::world_bytes(&world), bytes);
                if let Ok(path) = std::env::var("AOWW_SHOT_DIR") {
                    let path = std::path::Path::new(&path).join(format!("intel-coordinated-{language}-{selected}.png"));
                    let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), width, height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
                }
            }
            let mut canvas = Image::new(width, height);
            ui.clear_controls();
            draw(
                &mut ui,
                &mut canvas,
                &windows,
                &status_view,
                &IntelligenceUi { target: Some(0), detail: Some(Detail::Operation(operation)), ..Default::default() },
            );
            assert!(ui.labels.iter().any(|(text, _)| text.contains(if language == "english" { "extra fuel" } else { "額外燃油" })));
            assert_eq!(crate::testkit::world_bytes(&settled), settled_bytes);
        }
    }
}

/// Paged editor uses Core eligibility and loaded logos, without copied art.
#[cfg(test)]
mod coordination_ui_tests {
    use super::super::*;
    #[test]
    fn coordination_buttons_decode_selection_and_mutation_intents() {
        assert!(matches!(click("agency_logo"), Some(Action::Coordination)));
        assert!(matches!(click("spymaster_button"), Some(Action::Coordination)));
        assert!(matches!(click("intel_emblem_select_1"), Some(Action::Emblem(1))));
        assert!(matches!(click("intel_spymaster_select_1"), Some(Action::Spymaster(1))));
        assert!(matches!(click("intel_share_plans"), Some(Action::SharePlans)));
        assert!(matches!(click("intel_show_allied_plans"), Some(Action::ShowAlliedPlans)));
    }
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "native GUI fonts required")]
    fn actual_coordination_projection_and_paged_controls_are_visible_in_both_languages() {
        let root = crate::testkit::game_dir().expect("native fonts REQUIRED");
        let mut world = crate::testkit::intelligence_coordination_world();
        for language in ["english", "simp_chinese"] {
            let (mut ui, windows) = crate::gpu::new_ui(&root, language);
            let state = IntelligenceUi { coordination: true, ..Default::default() };
            let mut canvas = Image::new(1280, 900);
            let before = crate::testkit::world_bytes(&world);
            let view = crate::query::government::intelligence_panel(
                &crate::query::RULES,
                &world,
                &crate::query::take_snapshot(&crate::query::RULES, &world),
                0,
                None,
            );
            draw(&mut ui, &mut canvas, &windows, &view, &state);
            for key in [
                "intel_spymaster_select_0",
                "intel_spymaster_select_1",
                "intel_emblem_select_0",
                "intel_emblem_select_1",
                "intel_share_plans",
                "intel_show_allied_plans",
            ] {
                assert!(ui.hits.iter().any(|h| h.name == key), "missing real editor control {key}");
            }
            assert_eq!(crate::testkit::world_bytes(&world), before);
            let command = crate::query::government::intelligence_coordination_command(
                &world,
                0,
                crate::sim::Command::Operations(crate::sim::OperationsCommand::SetSpymaster {
                    owner: crate::sim::CountryId(0),
                    country: 1,
                }),
            )
            .unwrap();
            let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[command]);
            assert_eq!(crate::query::government::intelligence_coordination(&world, 0).spymaster, Some(1));
            assert!(
                crate::query::government::intelligence_coordination_command(
                    &world,
                    0,
                    crate::sim::Command::Operations(crate::sim::OperationsCommand::SetSpymaster {
                        owner: crate::sim::CountryId(0),
                        country: 0
                    })
                )
                .unwrap_err()
                .contains("cooldown")
            );
            // Restore fresh authoritative state for the next language's available candidates.
            world = crate::testkit::intelligence_coordination_world();
        }
    }
}

#[cfg(test)]
mod departed_allied_overlay_tests {
    use super::super::*;
    use crate::sim::CountryId;
    #[test]
    #[cfg_attr(not(feature = "real-data-tests"), ignore = "native fonts required")]
    fn old_snapshot_panel_and_live_renderer_query_do_not_resurrect_script_revoked_plans() {
        let root = crate::testkit::game_dir().expect("native fonts REQUIRED");
        let mut world = crate::testkit::intelligence_coordination_world();
        aoww_core::sim::intelligence_coordination::set_spymaster(&mut world, CountryId(0), CountryId(1)).unwrap();
        aoww_core::sim::intelligence_coordination::set_plan_sharing(&mut world, CountryId(1), true).unwrap();
        aoww_core::sim::intelligence_coordination::set_allied_plans_visible(&mut world, CountryId(0), true).unwrap();
        let old_snapshot = crate::query::take_snapshot(&crate::query::RULES, &world);
        assert!(crate::query::app::visible_battle_plan_lines(&world, 0).iter().any(|(c, _)| *c == 1));
        crate::testkit::intelligence_coordination_same_script_rejoin(&mut world, 1);
        let panel = crate::query::government::intelligence_panel(&crate::query::RULES, &world, &old_snapshot, 0, None);
        assert_eq!(panel.coordination.shared_plan_count, 0);
        assert_eq!(panel.coordination.spymaster, None);
        for language in ["english", "simp_chinese"] {
            let (mut ui, windows) = crate::gpu::new_ui(&root, language);
            let mut image = Image::new(1280, 900);
            let state = IntelligenceUi { coordination: true, ..Default::default() };
            draw(&mut ui, &mut image, &windows, &panel, &state);
            assert!(
                crate::query::app::visible_battle_plan_lines(&world, 0).iter().all(|(c, _)| *c == 0),
                "actual renderer query must exclude revoked allies despite stale snapshot"
            );
            assert!(ui.control_states.contains_key("intel_show_allied_plans"));
        }
    }
}
