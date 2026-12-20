use super::*;

#[test]
fn air_operations_feedback_reports_blocked_legacy_assignments_without_order_buttons() {
    let (mut world, _) = crate::testkit::world(crate::sim::WarMode::None);
    let mut wing = crate::testkit::new_fixture_wing(&mut world, 0, 0, AirWingType::Fighter, 100);
    wing.target_zone = Some(u16::MAX);
    world.air.wings = vec![wing];
    let loc = crate::assets::loc::Loc { language: "english".into(), entries: HashMap::new() };
    let rows = operation_rows(&crate::query::presentation::air_operation(&crate::query::RULES, &world, &wing), &loc);
    assert!(rows.iter().all(|(key, _)| key.is_empty()));
    assert!(rows.iter().any(|(_, text)| text.contains("Invalid target")));
    assert!(rows.iter().any(|(_, text)| text.contains("0 sorties")));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_navy_and_air_entries_expose_order_buttons() {
    assert!(air_missions(AirWingType::StrategicBomber).contains(&(5, AirMission::LogisticsStrike)));
    let Some(dir) = crate::testkit::game_dir() else { return };
    let Some((world, _)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let (mut ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    let navy = build(&crate::query::presentation::navy_air_panel(
        &world,
        world.naval.fleet_registry.fleets.first().expect("starting fleets").owner,
    ));
    let air = build(&crate::query::presentation::navy_air_panel(&world, world.air.wings.first().expect("starting air wings").owner));
    let mut canvas = Image::new(1600, 900);
    let screen = Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 };

    ui.clickable.insert("detailed_fleet_box".into());
    ui.draw_element(&mut canvas, windows.get(NAVY_PANEL).unwrap(), screen);
    draw_navy(&mut ui, &mut canvas, &windows, &navy);
    assert!(ui.hits.iter().any(|h| h.name == format!("fleet_select_{}", navy.fleets[0].id)));
    assert!(ui.hits.iter().any(|h| h.name == "fleet_new_menu"));

    ui.clear_controls();
    ui.clickable.insert("air_group_view_entries".into());
    ui.draw_element(&mut canvas, windows.get(AIR_PANEL).unwrap(), screen);
    draw_air(&mut ui, &mut canvas, &windows, &air);
    assert!(ui.hits.iter().any(|h| h.name == "air_pick_wing"));
    let first = air.air_group.as_ref().unwrap().1[0].id;
    assert!(ui.hits.iter().any(|h| h.name == format!("air_wing_{first}")));

    ui.clear_controls();
    ui.clickable.insert("air_group_view_entries".into());
    ui.draw_element(&mut canvas, windows.get(AIR_PANEL).unwrap(), screen);
    draw_air(&mut ui, &mut canvas, &windows, &NavyAir { fleets: Vec::new(), air_group: None });
    assert!(ui.hits.iter().any(|h| h.name == "air_pick_wing"), "a country with no wings still needs the create-wing button");
}
