use super::*;

fn fixture() -> (World, Runtime) {
    let (mut world, _) = crate::testkit::coastal_world(crate::sim::WarMode::None);
    world.session.human_country = Some(0);
    let division = crate::sim::Division {
        id: 10,
        owner: aoww_types::CountryId(0),
        loc: 1,
        strength: 1000,
        org: 1000,
        army: crate::sim::NONE,
        front: aoww_types::CountryId(crate::sim::NONE),
        order: crate::sim::NO_HOP,
        ..Default::default()
    };
    world.divisions = vec![division];
    (world, Runtime::default())
}

fn request(runtime: &Runtime, id: &str, action: Action) -> ActionRequest {
    ActionRequest { command_id: id.into(), player_revision: runtime.revision, action }
}

#[test]
fn review_guard_production_refusals_do_not_commit_or_record_success() {
    let (mut w, mut runtime) = fixture();
    for (i, equipment) in ["guided_missile", "motorbike_equipment", "infantry_equipment"].into_iter().enumerate() {
        let before = crate::testkit::world_bytes(&w);
        let req = request(&runtime, &format!("refused-{i}"), Action::ProductionAdd { equipment: equipment.into(), factories: 0 });
        let error = runtime.execute(&mut w, 0, &req).unwrap_err();
        assert!(!error.contains("unknown production equipment type"), "{equipment} must reach core admission");
        assert_eq!(crate::testkit::world_bytes(&w), before);
        assert_eq!(runtime.revision, 0);
        assert!(w.session.player_command_journal.receipts.is_empty());
    }
    let req = request(&runtime, "valid", Action::ProductionAdd { equipment: "fighter".into(), factories: 0 });
    let count = w.production.production_lines[0].len();
    let id = w.production.next_line_id;
    let receipt = runtime.execute(&mut w, 0, &req).unwrap();
    assert_eq!(receipt["accepted"], true);
    assert_eq!(w.production.production_lines[0].len(), count + 1);
    assert!(w.production.production_lines[0].iter().any(|l| l.id == id));
    assert_eq!(runtime.revision, 1);
    assert_eq!(runtime.execute(&mut w, 0, &req).unwrap(), receipt);
    assert_eq!(w.production.production_lines[0].len(), count + 1);

    // Use a real, serializable native model and revoke its technology through
    // the normal script path; an invalid design reference cannot be a save fixture.
    let (base, mut data) = crate::testkit::coastal_world(crate::sim::WarMode::None);
    let root = std::env::temp_dir().join(format!("review-native-production-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let model_file = root.join("motorbike.txt");
    std::fs::write(&model_file, "equipments = { motorbike_equipment = { is_archetype = yes build_cost_ic = 1 } motorbike_equipment_1 = { archetype = motorbike_equipment year = 1936 } }").unwrap();
    data.equipment = crate::equipment::load(&root).unwrap();
    std::fs::remove_file(model_file).unwrap();
    std::fs::remove_dir(root).unwrap();
    let tech = data.tech.techs.len() as u16;
    data.tech.techs.push(crate::tech::Technology {
        id: "review_motorbike".into(),
        enables: vec!["motorbike_equipment_1".into()],
        ..Default::default()
    });
    data.tech.id_to_index.insert("review_motorbike".into(), tech);
    for history in &mut data.history {
        history.technologies.push("review_motorbike".into());
    }
    let mut w = crate::sim::new_world(base.st.map.clone(), &data, crate::sim::WarMode::None, 1.0);
    w.session.human_country = Some(0);
    let mut runtime = Runtime::default();
    let id = w.production.next_line_id;
    let req = request(&runtime, "native-add", Action::ProductionAdd { equipment: "motorbike_equipment".into(), factories: 0 });
    runtime.execute(&mut w, 0, &req).unwrap();
    let script = crate::pdx::Script::from_block(&crate::pdx::parse("set_technology = { review_motorbike = 0 }").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    assert!(!w.research.researched[0][tech as usize]);
    let before = crate::testkit::world_bytes(&w);
    let req = request(&runtime, "locked-set", Action::ProductionSet { line_id: id, factories: 0 });
    assert!(runtime.execute(&mut w, 0, &req).unwrap_err().contains("technology"));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert_eq!(runtime.revision, 1);
}

#[test]
fn review_guard_replay_window_rolls_over_and_survives_restart() {
    let (mut w, mut runtime) = fixture();
    let first = request(&runtime, "z-first", Action::ArmyCreate { name: "One army".into(), divisions: vec![10] });
    runtime.execute(&mut w, 0, &first).unwrap();
    let army_id = w.army_command.armies[0].id;
    let mut latest = first.clone();
    let mut receipt = Value::Null;
    for i in 0..crate::sim::PLAYER_COMMAND_LIMIT + 2 {
        latest = request(&runtime, &format!("a-{i:05}"), Action::ArmyRename { army_id, name: format!("Army {i}") });
        receipt = runtime.execute(&mut w, 0, &latest).unwrap();
    }
    assert_eq!(w.session.player_command_journal.receipts.len(), crate::sim::PLAYER_COMMAND_LIMIT);
    assert!(w.session.player_command_journal.receipt(&first.command_id).is_none(), "evict oldest revision, not lexicographically first ID");
    assert_eq!(w.session.player_command_journal.replay_floor, 3);
    assert!(runtime.cache.is_empty(), "successful receipts are stored only once");
    let path = crate::testkit::TempSave::new("review-window");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = fixture();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let mut runtime = Runtime::from_world(&loaded);
    let before = crate::testkit::world_bytes(&loaded);
    assert!(runtime.execute(&mut loaded, 0, &first).unwrap_err().contains("expired"));
    assert_eq!(runtime.execute(&mut loaded, 0, &latest).unwrap(), receipt);
    let mut changed = latest.clone();
    changed.action = Action::ArmyRename { army_id, name: "Different".into() };
    assert!(runtime.execute(&mut loaded, 0, &changed).unwrap_err().contains("different arguments"));
    assert_eq!(crate::testkit::world_bytes(&loaded), before);
    let next = request(&runtime, "after-restart", Action::ArmyRename { army_id, name: "Continued".into() });
    runtime.execute(&mut loaded, 0, &next).unwrap();
    assert_eq!(loaded.army_command.armies.len(), 1);
    assert_eq!(loaded.army_command.armies[0].name, "Continued");
}

#[test]
fn review_guard_failed_requests_cannot_exhaust_command_capacity() {
    let (mut w, mut runtime) = fixture();
    let before = crate::testkit::world_bytes(&w);
    for i in 0..crate::sim::PLAYER_COMMAND_LIMIT + 5 {
        let req = request(&runtime, &format!("invalid-{i}"), Action::ProductionAdd { equipment: "guided_missile".into(), factories: 0 });
        assert!(runtime.execute(&mut w, 0, &req).is_err());
    }
    assert_eq!(runtime.cache.len(), crate::sim::PLAYER_COMMAND_LIMIT);
    assert_eq!(crate::testkit::world_bytes(&w), before);
    let req = request(&runtime, "valid-after-errors", Action::ArmyCreate { name: "Still playable".into(), divisions: vec![10] });
    runtime.execute(&mut w, 0, &req).unwrap();
    assert_eq!(runtime.revision, 1);
    assert_eq!(w.army_command.armies.len(), 1);
}
