use super::*;
use crate::sim::CountryId;
#[test]
fn player_air_reinforcement_is_owned_atomic_and_replays_after_full_reload() {
    let (mut w, unit, _, _) = crate::testkit::carrier_raid_world();
    let wing = unit.id;
    let mut runtime = Runtime::default();
    let make = |id: &str, rule: &str| -> ActionRequest {
        serde_json::from_value(
            json!({"command_id":id,"player_revision":0,"action":{"kind":"air_reinforcement","wing_id":wing,"rule":rule}}),
        )
        .unwrap()
    };
    w.session.human_country = Some(1);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(runtime.execute(&mut w, 1, &make("foreign-policy", "elite")).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    w.session.human_country = Some(0);
    let before = aoww_core::sim::world_day::checksum(&w);
    assert!(runtime.execute(&mut w, 0, &make("unknown-policy", "invented")).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
    let request = make("owned-policy", "specialized");
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    let after = aoww_core::sim::world_day::checksum(&w);
    assert_eq!(aoww_core::sim::air_reinforcement::air_reinforcement_rule(&w, wing), 3);
    assert_eq!(runtime.execute(&mut w, 0, &request).unwrap(), receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), after);
    let path = crate::testkit::TempSave::new("player-air-policy");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    let mut fresh = Runtime::default();
    assert_eq!(fresh.execute(&mut loaded, 0, &request).unwrap(), receipt);
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), after);
}
#[test]
fn player_air_reinforcement_projection_and_gui_preflight_are_owned_read_only() {
    let (mut w, unit, _, _) = crate::testkit::carrier_raid_world();
    aoww_core::sim::air_reinforcement::set_air_reinforcement(&mut w, CountryId(0), unit.id, 2).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let q = Query { topic: "air".into(), ..Default::default() };
    let own = query(&w, 0, 0, &q, None).unwrap();
    let row = own["items"].as_array().unwrap().iter().find(|r| r["kind"] == "wing" && r["id"] == unit.id).unwrap();
    assert_eq!(row["reinforcement_rule"], "elite");
    assert_eq!(row["reinforcement_choices"], json!(["reserve", "regular", "elite", "specialized"]));
    let other = query(&w, 1, 0, &q, None).unwrap();
    assert!(!other["items"].as_array().unwrap().iter().any(|r| r["kind"] == "wing" && r["id"] == unit.id));
    let gui = crate::query::client::AirBatchQueries::new(&crate::query::RULES, &w, 0, unit.id);
    assert_eq!(gui.view().unwrap().reinforcement_rule, 2);
    assert!(
        matches!(gui.reinforcement_command(0).unwrap(),Command::AirNavy(crate::sim::AirNavyCommand::SetAirReinforcement{owner: CountryId(0),wing_id,rule:0})if wing_id==unit.id)
    );
    assert!(crate::query::client::AirBatchQueries::new(&crate::query::RULES, &w, 1, unit.id).reinforcement_command(0).is_err());
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}
