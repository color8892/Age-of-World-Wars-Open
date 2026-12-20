#[cfg(test)]
mod physical_target_tests {
    use crate::naval_ship_catalog::ShipRole;
    use crate::naval_ship_runtime::ShipDraft;
    use crate::naval_ship_runtime::ShipRuntime;
    use crate::sim::CountryId;
    use crate::sim::VoyagePhase;
    use crate::sim::WarMode;
    use aoww_core::testkit::scenarios::docked_enemy_ships;
    use aoww_data::map::ProvKind;

    #[test]
    fn actual_port_strike_targets_reserve_repair_ship_only_after_physical_arrival() {
        let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
        w.naval.runtime = ShipRuntime::default();
        w.naval.fleets.clear();
        w.naval.fleet_registry.fleets.clear();
        let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
        let sea = w.st.map.defs.iter().position(|p| p.kind == ProvKind::Sea).unwrap() as u32;
        let ship = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 1,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: "physical_fixture_hull".into(),
                variant: None,
                name: "Real target".into(),
                fleet: None,
                home_port: Some(port),
                hp: 100.0,
                hp_max: 100.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap()
            .0;
        w.wars.declare(0, 1);
        let state = crate::sim::world_map_state::state_of_province(&w, port).unwrap();
        assert_eq!(docked_enemy_ships(&w, CountryId(0), state), vec![(ship, 100.0)]);
        w.naval.repair_returns.insert(
            ship,
            crate::sim::naval_repair_return::NavalRepairReturn {
                ship,
                owner: 1,
                origin: None,
                group: ship,
                started_hour: 0,
                whole_fleet: false,
                phase: VoyagePhase::Outbound,
                route: vec![sea, port],
                leg: 0,
                progress_mm: 0,
                waiting_hours: 0,
                observed_hp: 100.0,
            },
        );
        assert!(docked_enemy_ships(&w, CountryId(0), state).is_empty(), "home_port is not a dock during transit");
        let voyage = w.naval.repair_returns.get_mut(&ship).unwrap();
        voyage.phase = VoyagePhase::Docked;
        voyage.leg = 1;
        assert_eq!(docked_enemy_ships(&w, CountryId(0), state), vec![(ship, 100.0)]);
    }
}
