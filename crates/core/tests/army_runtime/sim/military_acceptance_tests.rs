//! Desktop fixtures exercise normal player commands, never replace the click handler.
use super::AirWingType;
use super::Command;
use super::CountryId;
use super::EquipmentType;
use super::NavalMission;
use super::WarMode;
use super::World;
use aoww_core::testkit::steps::assign_aircraft_models;
use aoww_core::testkit::steps::change_named_aircraft_stock;
use aoww_core::testkit::steps::service_source;
fn models() -> (World, u16, u32, u32) {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).expect("real data required");
    let c = data.tag("GER").unwrap();
    w.research.researched[c as usize].fill(true);
    w.air.experience[c as usize] = 10_000;
    w.focus.manual.fill(true);
    let modules = std::collections::BTreeMap::from([("fixed_main_weapon_slot".into(), "light_mg_2x".into())]);
    let (id, _) = crate::sim::aircraft_designs::create_aircraft_design(
        &mut w,
        CountryId(c),
        "small_plane_airframe_1",
        "Acceptance fighter",
        &modules,
    )
    .unwrap();
    let wing = w.air.wings.iter().find(|a| a.owner == c && a.wing_type == AirWingType::Fighter).unwrap().id;
    let count = w.air.wings.iter().find(|a| a.id == wing).unwrap().count;
    change_named_aircraft_stock(&mut w, CountryId(c), id, EquipmentType::Fighter, count as i64).unwrap();
    aoww_core::testkit::scenarios::apply(&mut w, &Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(c) }));
    (w, c, id, wing)
}
#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn military_all_three_world_paths_continue_identically_on_one_and_eight_threads() {
    let (mut one, c, id, wing) = models();
    let hoisted = [(Some(id), one.air.wings.iter().find(|a| a.id == wing).unwrap().count)];
    assign_aircraft_models(&mut one, CountryId(c), wing, &hoisted).unwrap();
    let eng = one.st.tags.iter().position(|t| t == "ENG").unwrap() as u16;
    one.wars.declare(c, eng);
    for f in &mut one.naval.fleet_registry.fleets {
        if f.owner == c || f.owner == eng {
            f.mission = NavalMission::Patrol;
            f.target_zone = Some(0);
            f.mission_efficiency = 100;
        }
    }
    // Existing Italian/Ethiopian forces give the land adapter a simultaneous real front.
    let ita = one.st.tags.iter().position(|t| t == "ITA").unwrap() as u16;
    let eth = one.st.tags.iter().position(|t| t == "ETH").unwrap() as u16;
    one.wars.declare(ita, eth);
    aoww_core::testkit::steps::rebuild_front(&mut one);
    let mut eight = one.clone();
    for (n, w) in [(1, &mut one), (8, &mut eight)] {
        rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap().install(|| {
            for _ in 0..10 {
                crate::sim::world_day::step_day(w);
            }
        });
    }
    assert_eq!(crate::sim::world_day::checksum(&one), crate::sim::world_day::checksum(&eight));
    one.air.air_service.aircraft_service.check_invariants(&service_source(&one)).unwrap();
    assert!(one.naval.runtime.validate().is_empty());
    assert!(one.combat.tactics.land_tactics.iter().any(Option::is_some));
}
#[test]
#[ignore = "exports real data fixtures for native GPU click acceptance"]
fn military_export_desktop_fixtures() {
    let dir = std::path::PathBuf::from(std::env::var("AOWW_MILITARY_ACCEPT_DIR").expect("fixture output directory"));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut w, c, model, wing) = models();
    crate::sim::save_state::save_to(&w, &dir.join("aircraft-fixture.aoww")).unwrap();
    let fleet = w.naval.fleet_registry.fleets.iter().find(|f| f.owner == c && f.capitals + f.screens > 5).unwrap().clone();
    let fid = w.naval.fleets[&fleet.id];
    let ship = w.naval.runtime.fleet(fid).unwrap().members.iter().next().copied().unwrap();
    let hp = w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(ship)).unwrap().hp;
    w.naval.runtime.apply_combat_outcomes(&[(crate::naval_ship_runtime::ShipId(ship), hp / 2.0)], 0).unwrap();
    crate::sim::save_state::save_to(&w, &dir.join("naval-fixture.aoww")).unwrap();
    let (mut land, data) = crate::testkit::real_world(WarMode::Historical).unwrap();
    let ita = data.tag("ITA").unwrap();
    land.focus.manual.fill(true);
    crate::sim::world_day::step_day(&mut land);
    aoww_core::testkit::scenarios::apply(
        &mut land,
        &Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(ita) }),
    );
    assert!(land.combat.tactics.land_tactics.iter().flatten().any(|s| s.attacker_country == ita || s.defender_country == ita));
    crate::sim::save_state::save_to(&land, &dir.join("land-fixture.aoww")).unwrap();
    std::fs::write(
        dir.join("military-fixture.json"),
        serde_json::to_vec_pretty(&serde_json::json!({"model":model,"wing":wing,"fleet":fleet.id,"ship":ship})).unwrap(),
    )
    .unwrap();
}
