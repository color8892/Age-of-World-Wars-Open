use crate::query::client::{air_deploy_reserve, map_unit_command};
use aoww_commands::Command;
#[test]
fn player_ui_air_deploy_uses_physical_reserves_for_each_role() {
    use crate::view::client::MapUnitOrder;
    use aoww_world::types::AirWingType;
    let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    let state = w.st.states.iter().position(|s| s.provinces.iter().all(|&p| w.controller[p as usize] == 0)).unwrap();
    let prov = w.st.states[state].provinces[0] as usize;
    w.buildings.state_air_base[state] = 1;
    w.air.wings.clear();
    w.pools.fighters[0] = 3;
    w.pools.cas[0] = 5;
    w.pools.bombers[0] = 7;
    w.pools.transports[0] = 9;
    w.pools.scouts[0] = 11;
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &w);
    for (role, count) in [
        (AirWingType::Fighter, 3),
        (AirWingType::CAS, 5),
        (AirWingType::StrategicBomber, 7),
        (AirWingType::Transport, 9),
        (AirWingType::Scout, 11),
    ] {
        assert_eq!(air_deploy_reserve(&w, 0, role), count);
        assert!(
            matches!(map_unit_command(&aoww::query::RULES, &w,&snap,0,MapUnitOrder::AirDeploy(role),prov,state as u32,&[]),Ok(Some(Command::AirNavy(aoww_commands::AirNavyCommand::DeployAirWing{count:n,..}))) if n==count as u32)
        );
    }
    w.pools.scouts[0] = 0;
    assert!(
        map_unit_command(&aoww::query::RULES, &w, &snap, 0, MapUnitOrder::AirDeploy(AirWingType::Scout), prov, state as u32, &[])
            .ok()
            .is_some_and(|command| command.is_none())
    );
}

/// A map click accepts every airfield the rebase command accepts: an ally's too, once both are at war
/// with the same enemy.
#[test]
fn map_orders_base_wings_on_an_allied_airfield() {
    use crate::view::client::{MapUnitOrder, MapUnitOrderBlock};
    use aoww_types::CountryId;
    use aoww_world::types::AirWingType;
    let data = aoww_core::testkit::grid_data(30, 6, &["GER", "POL", "ENG"], 2, 2);
    let map = std::sync::Arc::new(aoww_core::testkit::grid_map(30, 6, 0));
    let mut w = aoww_core::sim::new_world(map, &data, aoww_core::sim::WarMode::None, 1.0);
    let held = |w: &aoww_core::sim::World, c: u16| {
        (0..w.st.states.len()).find(|&s| w.controller[w.st.states[s].capital as usize] == CountryId(c)).unwrap()
    };
    let (home, allied) = (held(&w, 0), held(&w, 1));
    w.buildings.state_air_base.fill(0);
    w.buildings.state_air_base[home] = 1;
    w.buildings.state_air_base[allied] = 1;
    w.air.wings.clear();
    w.pools.fighters[0] = 20;
    let deploy = aoww_commands::AirNavyCommand::DeployAirWing {
        owner: CountryId(0),
        base_state: home as u16,
        wing_type: AirWingType::Fighter,
        count: 10,
    };
    aoww_core::testkit::steps::apply_command(&mut w, &Command::AirNavy(deploy)).unwrap();
    let wing = w.air.wings[0].id;
    let click = |w: &aoww_core::sim::World, order| {
        let snap = crate::query::take_snapshot(&aoww::query::RULES, w);
        map_unit_command(&aoww::query::RULES, w, &snap, 0, order, w.st.states[allied].capital as usize, allied as u32, &[])
    };
    for order in [MapUnitOrder::AirRebase(wing), MapUnitOrder::AirDeploy(AirWingType::Fighter)] {
        assert!(matches!(click(&w, order), Err(MapUnitOrderBlock::NoAirBase)), "no common war yet");
    }
    assert_eq!(crate::query::client::player_air_base_counts(&aoww::query::RULES, &w, 0), (1, 0));
    w.diplomacy.factions.leader[0] = Some(0);
    w.diplomacy.factions.leader[1] = Some(0);
    w.wars.declare(0, 2);
    w.wars.declare(1, 2);
    assert_eq!(crate::query::client::player_air_base_counts(&aoww::query::RULES, &w, 0), (1, 1));
    assert!(matches!(click(&w, MapUnitOrder::AirDeploy(AirWingType::Fighter)), Ok(Some(_))));
    let rebase = click(&w, MapUnitOrder::AirRebase(wing)).ok().flatten().expect("the click gives the order");
    aoww_core::testkit::steps::apply_command(&mut w, &rebase).unwrap();
    assert_eq!(w.air.wings[0].base_state as usize, allied);
}
