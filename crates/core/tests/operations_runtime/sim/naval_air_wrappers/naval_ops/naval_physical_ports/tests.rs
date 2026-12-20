#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests {
    use crate::map::ProvKind;
    use crate::naval_ship_catalog::ShipRole;
    use crate::naval_ship_runtime::ShipDraft;
    use crate::naval_ship_runtime::ShipRuntime;
    use crate::sim::CountryId;
    use crate::sim::VoyagePhase;
    use crate::sim::WarMode;
    use crate::sim::World;
    use std::sync::Arc;

    fn fixture() -> (World, u64, u32, u32, u32) {
        let (mut w, _) = crate::testkit::coastal_world(WarMode::None);
        w.naval.fleet_registry.fleets.clear();
        w.naval.fleets.clear();
        w.naval.runtime = ShipRuntime::default();
        w.naval.navigation_runtime.fleets.clear();
        w.pools.ships.fill(0);
        w.pools.submarines.fill(0);
        let port = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 0).unwrap();
        let other = *w.st.naval_base_provinces.iter().find(|&&p| w.controller[p as usize] == 1).unwrap();
        let sea = w.st.map.defs.iter().position(|p| p.kind == ProvKind::Sea).unwrap() as u32;
        // coastal_world lists candidate coastal ports but builds no naval bases.
        let st = Arc::make_mut(&mut w.st);
        st.naval_bases[port as usize] = 1;
        st.naval_bases[other as usize] = 1;
        let ship = w
            .naval
            .runtime
            .register(ShipDraft {
                owner: 0,
                class: "destroyer".into(),
                role: ShipRole::Screen,
                hull: "physical_fixture_hull".into(),
                variant: None,
                name: "Physical location".into(),
                fleet: None,
                home_port: Some(port),
                hp: 100.0,
                hp_max: 100.0,
                experience: 0.0,
                pride: false,
            })
            .unwrap()
            .0;
        w.pools.ships[0] = 1;
        (w, ship, port, other, sea)
    }

    #[test]
    fn named_physical_port_uses_navigation_even_when_hold_or_repairing_claims_home() {
        let (mut w, ship, port, other, sea) = fixture();
        let engine = crate::sim::naval_ships::create_named_fleet(&mut w, CountryId(0), port, &[ship]).unwrap();
        let runtime = w.naval.fleets[&engine];
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(port), "initial Hold base");
        w.naval.navigation_runtime.fleets = vec![aoww_sim_naval_air::naval_navigation::FleetNavigation {
            fleet: runtime.0,
            owner: 0,
            last_hour: 1,
            route: vec![port, sea],
            leg: 0,
            progress_mm: 1,
            destination_zone: None,
        }];
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None, "partly departed port leg");
        w.naval.runtime.set_dockyard_unavailable(0, crate::naval_ship_runtime::ShipId(ship), true).unwrap();
        let row = &mut w.naval.navigation_runtime.fleets[0];
        row.leg = 1;
        row.progress_mm = 0;
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None, "known sea beats repairing/home");
        w.naval.navigation_runtime.fleets[0].route = vec![other];
        w.naval.navigation_runtime.fleets[0].leg = 0;
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(other), "actual dock is not home");
        assert_eq!(w.naval.runtime.ship(crate::naval_ship_runtime::ShipId(ship)).unwrap().home_port, Some(port));
    }

    #[test]
    fn named_physical_port_keeps_reserve_repair_transit_and_invalid_home_out_of_ports() {
        let (mut w, ship, port, other, sea) = fixture();
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(port));
        w.naval.repair_returns.insert(
            ship,
            crate::sim::naval_repair_return::NavalRepairReturn {
                ship,
                owner: 0,
                origin: None,
                group: ship,
                started_hour: 0,
                whole_fleet: false,
                phase: VoyagePhase::Outbound,
                route: vec![sea, other],
                leg: 0,
                progress_mm: 0,
                waiting_hours: 0,
                observed_hp: 100.0,
            },
        );
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
        let r = w.naval.repair_returns.get_mut(&ship).unwrap();
        r.phase = VoyagePhase::Returning;
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None);
        let r = w.naval.repair_returns.get_mut(&ship).unwrap();
        r.phase = VoyagePhase::Docked;
        r.leg = 1;
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), Some(other));
        w.naval.repair_returns.clear();
        w.naval.runtime.set_ship_port(0, crate::naval_ship_runtime::ShipId(ship), Some(sea)).unwrap();
        assert_eq!(crate::sim::naval_physical_ports::named_ship_physical_port(&w, ship), None, "reserve sea home is not a dock");
    }
}
