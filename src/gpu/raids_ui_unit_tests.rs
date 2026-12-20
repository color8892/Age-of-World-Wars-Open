use super::*;

#[test]
fn missile_production_receipt_requires_a_new_actual_line_instead_of_an_existing_matching_model() {
    use crate::view::raids::MissileProductionLineView;
    let mut ui = RaidsUi::default();
    ui.panel.missile_production.push(MissileProductionLineView {
        id: 7,
        design: 3,
        equipment: "guided_missile_equipment_1".into(),
        factories: 1,
    });
    ui.pending = Some(Pending::MissileProduction { equipment: "guided_missile_equipment_1".into(), factories: 1, before: vec![7] });
    ui.observe_pending(false);
    assert!(ui.feedback.contains("not applied"));
    ui.panel.missile_production.push(MissileProductionLineView {
        id: 8,
        design: 3,
        equipment: "guided_missile_equipment_1".into(),
        factories: 1,
    });
    ui.pending = Some(Pending::MissileProduction { equipment: "guided_missile_equipment_1".into(), factories: 1, before: vec![7] });
    ui.observe_pending(false);
    assert_eq!(ui.feedback, "Order applied");
    assert!(ui.tab == Tab::Missiles);
}
#[test]
fn missile_target_selection_works_without_a_native_raid_and_old_damage_cannot_acknowledge_a_new_launch() {
    use crate::view::raids::{MissileFlightView, MissileLauncherView};
    let mut ui = RaidsUi::default();
    ui.panel.missile_targets.push(12);
    ui.panel.missile_launchers.push(MissileLauncherView {
        id: 4,
        state: Some(2),
        ship: None,
        slot: 0,
        province: Some(1),
        name: "rocket site 2".into(),
        design: Some(3),
        equipment: Some("ballistic_missile_equipment_1".into()),
        count: 1,
        capacity: 10,
        available: true,
        busy: false,
        conventional: true,
        sam_enabled: false,
    });
    assert!(click("raid_missile_target_9", &mut ui).is_none());
    assert!(ui.target.is_none());
    click("raid_missile_target_12", &mut ui);
    assert_eq!(ui.target, Some(12));
    assert!(ui.raid_type.is_none());
    assert!(matches!(click("raid_missile_launch_4", &mut ui), Some(Action::MissileLaunch { launcher: 4, target: 12, amount: 1 })));
    let mut old = MissileFlightView {
        id: 6,
        launcher: 4,
        target: 12,
        design: 3,
        equipment: "ballistic_missile_equipment_1".into(),
        amount: 1,
        mission: "barrage_mission".into(),
        launched_hour: 0,
        due_hour: 1,
        remaining_hours: 0,
        payload: 550.0,
        effective_payload: Some(550.0),
        damage: Some([0, 1, 0, 0]),
    };
    ui.panel.missile_results.push(old.clone());
    ui.pending = Some(Pending::MissileLaunch { launcher: 4, target: 12, amount: 1, before: vec![6] });
    ui.observe_pending(false);
    assert!(ui.feedback.contains("not applied"));
    old.id = 7;
    old.damage = None;
    old.effective_payload = None;
    ui.panel.missile_flights.push(old);
    ui.pending = Some(Pending::MissileLaunch { launcher: 4, target: 12, amount: 1, before: vec![6] });
    ui.observe_pending(false);
    assert_eq!(ui.feedback, "Order applied");
}

#[test]
fn ship_raid_selection_and_receipt_require_the_selected_named_hull() {
    let (mut w, unit, target, ship) = crate::testkit::carrier_raid_world();
    let mut ui = RaidsUi {
        target: Some(target),
        raid_type: Some("carrier_raid".into()),
        candidates: crate::query::raids::ship_candidates(&crate::query::RULES, &w, 0, "carrier_raid", target).unwrap(),
        ..Default::default()
    };
    click("raid_unit_0", &mut ui);
    assert_eq!(ui.source_ship, Some(ship));
    assert_eq!(ui.unit.as_ref().unwrap().1, unit.id);
    assert!(matches!(click("raid_create", &mut ui), Some(Action::Create)));
    let cmd =
        crate::query::raids::create_ship_command(&crate::query::RULES, &w, 0, "carrier_raid", target, ship, "wing", unit.id, 0).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[cmd]);
    ui.panel = crate::query::raids::panel(&crate::query::RULES, &w, 0);
    ui.pending = Some(Pending::CreateShip { target, ship: ship + 1, kind: "wing".into(), unit: unit.id });
    ui.observe_pending(false);
    assert!(ui.feedback.contains("not applied"));
    ui.pending = Some(Pending::CreateShip { target, ship, kind: "wing".into(), unit: unit.id });
    ui.observe_pending(false);
    assert_eq!(ui.feedback, "Order applied");
    assert_eq!(ui.source_ship, None);
}

#[test]
fn rescue_gui_selects_a_named_capture_and_refuses_prison_only_and_stale_clicks() {
    let (w, _, _, prison, a, b) = crate::testkit::captured_army_leader_test_world();
    let mut ui = RaidsUi {
        raid_type: Some("rescue".into()),
        tab: Tab::Targets,
        leader_targets: crate::query::raids::captured_leader_targets(&crate::query::RULES, &w, 0, "rescue").unwrap(),
        ..Default::default()
    };
    assert_eq!(ui.count(), 2);
    ui.targets.push(prison); // Even a stale province list cannot choose one of two people.
    assert!(!ui.choose_target(prison));
    assert!(ui.selected_leader.is_none());
    ui.targets.clear();
    click("raid_map", &mut ui);
    assert!(!ui.picking_map);
    click(&format!("raid_leader_target_1_{a}"), &mut ui);
    assert!(ui.selected_leader.is_none());
    click(&format!("raid_leader_target_1_{b}"), &mut ui);
    assert_eq!(ui.selected_leader, Some((1, b)));
    assert_eq!(ui.target, Some(prison));
    assert!(ui.tab == Tab::Units);
}

#[test]
fn rescue_gui_receipt_checks_character_capture_and_unit() {
    let (mut w, unit, source, target, a, b) = crate::testkit::captured_army_leader_test_world();
    let command =
        crate::query::raids::create_captured_leader_command(&crate::query::RULES, &w, 0, "rescue", 0, a, source, "division", unit.id, 0)
            .unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    let mut ui = RaidsUi {
        panel: crate::query::raids::panel(&crate::query::RULES, &w, 0),
        pending: Some(Pending::CreateLeader { target, leader: 1, capture_id: b, kind: "division".into(), unit: unit.id }),
        ..Default::default()
    };
    ui.observe_pending(false);
    assert!(ui.feedback.contains("not applied"));
    ui.pending = Some(Pending::CreateLeader { target, leader: 0, capture_id: a, kind: "division".into(), unit: unit.id });
    ui.observe_pending(false);
    assert_eq!(ui.feedback, "Order applied");
    assert!(ui.tab == Tab::Active);
}
