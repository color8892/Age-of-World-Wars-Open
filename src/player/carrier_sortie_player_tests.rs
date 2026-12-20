use super::*;
use crate::sim::AirWingType;
use serde_json::json;
use std::sync::Arc;
#[test]
fn player_mega_air_base_reports_actual_platform_without_foreign_rows() {
    let (mut w, _, _, ship) = crate::testkit::mega_carrier_world();
    w.session.human_country = Some(0);
    let before = aoww_core::sim::world_day::checksum(&w);
    let q = Query { topic: "air".into(), ..Default::default() };
    let own = query(&w, 0, 0, &q, None).unwrap();
    let row = own["items"].as_array().unwrap().iter().find(|r| r["kind"] == "carrier_base" && r["ship"] == json!(ship)).unwrap();
    assert_eq!(row["mega_carrier"], true);
    assert_eq!(row["naval_combat_air"], true);
    assert_eq!(row["deck_capacity"], 30);
    assert_eq!(row["deck_planes"], 10);
    let other = query(&w, 1, 0, &q, None).unwrap();
    assert!(!other["items"].as_array().unwrap().iter().any(|r| r["ship"] == json!(ship)));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
fn player_submarine_air_base_reports_regional_only_and_rejects_naval_stance() {
    let (mut w, _, _, ship) = crate::testkit::submarine_carrier_world();
    w.session.human_country = Some(0);
    let before = aoww_core::sim::world_day::checksum(&w);
    let q = Query { topic: "air".into(), ..Default::default() };
    let own = query(&w, 0, 0, &q, None).unwrap();
    let row = own["items"].as_array().unwrap().iter().find(|r| r["kind"] == "carrier_base" && r["ship"] == json!(ship)).unwrap();
    assert_eq!(row["deck_capacity"], 3);
    assert_eq!(row["deck_planes"], 2);
    assert_eq!(row["naval_combat_air"], false);
    assert_eq!(row["stance_choices"], json!([]));
    let other = query(&w, 1, 0, &q, None).unwrap();
    assert!(!other["items"].as_array().unwrap().iter().any(|r| r["ship"] == json!(ship)));
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    assert!(crate::query::presentation::carrier_stance_command(&crate::query::RULES, &w, 0, ship, 4).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
#[test]
fn player_carrier_sortie_json_separates_owned_sources_and_no_foreign_carrier_rows() {
    let (mut w, _, _, ship) = crate::testkit::carrier_raid_world();
    w.session.human_country = Some(0);
    let port = w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(ship)).unwrap().home_port.unwrap();
    let tf = aoww_core::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
    let p = aoww_core::sim::naval_organization::create_parent_fleet(&mut w, CountryId(0), "Sortie carrier", &[tf]).unwrap();
    let id = w.people.character_data.characters.len() as u32;
    let data = Arc::make_mut(&mut w.people.character_data);
    data.navy_traits.extend_script("leader_traits = { flight_deck_manager = { type = navy modifier = { sortie_efficiency = 0.1 } } fighter_director = { type = navy modifier = { fighter_sortie_efficiency = 0.2 } } }");
    data.by_id.insert("SORTIE_JSON".into(), id);
    data.characters.push(crate::characters::Character {
        id: "SORTIE_JSON".into(),
        navy_leader: Some(crate::characters::Leader {
            rank: "navy_leader".into(),
            traits: vec!["flight_deck_manager".into(), "fighter_director".into()],
            ..Default::default()
        }),
        ..Default::default()
    });
    w.people.characters[0].insert("SORTIE_JSON".into());
    aoww_core::sim::naval_organization::set_parent_fleet_admiral(&mut w, CountryId(0), p, Some(id)).unwrap();
    w.countries.country_mods[0].carrier_sortie_efficiency = 0.1;
    w.countries.country_mods[0].carrier_fighter_sortie_efficiency = 0.2;
    let q = Query { topic: "air".into(), ..Default::default() };
    let own = query(&w, 0, 0, &q, None).unwrap();
    let row = own["items"].as_array().unwrap().iter().find(|r| r["kind"] == "carrier_base" && r["ship"] == json!(ship)).unwrap();
    let source = &row["sortie_sources"];
    assert!((source["general"]["country_general"].as_f64().unwrap() - 0.1).abs() < 1e-6);
    assert_eq!(source["general"]["country_fighter"], 0.0);
    assert_eq!(source["general"]["admiral_fighter"], 0.0);
    assert!((source["fighter"]["admiral_fighter"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    assert!((source["fighter"]["country_fighter"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    let expected = aoww_core::sim::carrier_sortie_modifiers::carrier_sortie_modifiers(&w, CountryId(0), ship, AirWingType::Fighter)
        .unwrap()
        .efficiency();
    assert!((source["fighter"]["before_mission_limits"].as_f64().unwrap() - expected).abs() < 1e-6);
    let other = query(&w, 1, 0, &q, None).unwrap();
    assert!(!other["items"].as_array().unwrap().iter().any(|r| r["kind"] == "carrier_base" && r["ship"] == json!(ship)));
}
