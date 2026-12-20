#[cfg(test)]
mod hourly_demand_tests {
    use crate::sim::CountryId;
    use crate::sim::DivisionKind;
    use crate::sim::FULL;
    use crate::sim::WarMode;
    use aoww_core::testkit::scenarios::refresh_supply_demand;
    use aoww_core::testkit::steps::refresh_hourly_supply_demand;
    use std::sync::Arc;
    #[test]
    fn actual_hourly_unit_move_rebuilds_demand_without_launching_another_air_drop() {
        let data = crate::testkit::grid_data(24, 6, &["GER", "FRA", "ENG", "USA"], 2, 2);
        let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
        let from = w.capital[0];
        let to = (0..w.controller.len()).find(|&p| p as u32 != from && w.controller[p] == 0 && w.st.is_land(p)).unwrap() as u32;
        let mut division = aoww_core::testkit::equipment::new_division(&mut w, CountryId(0), from.raw(), DivisionKind::Infantry, 0);
        division.strength = FULL;
        w.divisions = vec![division];
        refresh_supply_demand(&mut w);
        assert!(w.logistics.supply_demand[from.index()] > 0);
        let drops = w.air.supply_drops.clone();
        let fuel = w.pools.fuel.clone();
        w.divisions[0].loc = to;
        let hour = crate::sim::nuclear_strikes::military_hour(&w);
        refresh_hourly_supply_demand(&mut w, hour);
        assert_eq!(w.logistics.supply_demand[from.index()], 0);
        assert!(w.logistics.supply_demand[to as usize] > 0);
        assert_eq!(w.air.supply_drops, drops);
        assert_eq!(w.pools.fuel, fuel, "refresh consumes no second air sortie");
        let settled = crate::sim::world_day::checksum(&w);
        let hour = crate::sim::nuclear_strikes::military_hour(&w);
        refresh_hourly_supply_demand(&mut w, hour);
        assert_eq!(crate::sim::world_day::checksum(&w), settled);
        w.divisions[0].strength = 0;
        let hour = crate::sim::nuclear_strikes::military_hour(&w);
        refresh_hourly_supply_demand(&mut w, hour);
        assert!(w.logistics.supply_demand.iter().all(|&d| d == 0));
    }
}
