use super::CoreNavalAirHost;
use crate::sim::{CountryId, World};
use aoww_sim_naval_air::NavalAirLogisticsHost;

impl NavalAirLogisticsHost for CoreNavalAirHost {
    fn fleet_detach_base_micro(&self, w: &World, fleet: &crate::sim::Fleet) -> u64 {
        crate::sim::unit_fuel::buffers::fleet_detach_base_micro(w, fleet)
    }

    fn reconcile_unit_fuel_buffers(&self, w: &mut World) {
        crate::sim::unit_fuel::buffers::reconcile_unit_fuel_buffers(w);
    }

    fn naval_base_provinces(&self, w: &World) -> Vec<u32> {
        crate::sim::logistics_runtime::naval_base_provinces(w)
    }

    fn fleet_fuel_distribution_snapshot(&self, w: &World, owner: CountryId) -> Vec<(u32, u64)> {
        crate::sim::unit_fuel::buffers::fleet_fuel_distribution_snapshot(w, owner)
    }

    fn redistribute_fleet_fuel(&self, w: &mut World, owner: CountryId, snapshot: &[(u32, u64)], target: Option<u32>) {
        crate::sim::unit_fuel::buffers::redistribute_fleet_fuel(w, owner, snapshot, target);
    }

    fn settle_naval_fuel_hour(&self, w: &mut World, fleet: &crate::sim::Fleet, hour: u64, moved: bool) {
        crate::sim::unit_fuel::activity::settle_naval_fuel_hour(w, fleet, hour, moved);
    }

    fn naval_combat_fleets(&self, w: &World, hour: u64) -> std::collections::BTreeSet<u32> {
        aoww_sim_land::unit_fuel::activity::naval_combat_fleets(w, crate::sim::land_rules(), hour)
    }

    fn naval_fleet_in_combat_hour(&self, w: &World, fleet: &crate::sim::Fleet, hour: u64) -> bool {
        crate::sim::unit_fuel::activity::naval_fleet_in_combat_hour(w, fleet, hour)
    }

    fn naval_navigation_settle_fuel(&self, w: &mut World, hour: u64, moved_fleets: &std::collections::BTreeSet<u32>) {
        crate::sim::naval_air_host_helpers::naval_navigation_settle_fuel(w, hour, moved_fleets);
    }

    /// A government in exile flies from its host. A country that is not in exile also flies from the airfields of an ally that
    /// is at war with one of its enemies (docs/air.md#air-allied-bases).
    fn flies_from_host(&self, w: &World, owner: CountryId, host_country: CountryId) -> bool {
        crate::sim::exile::flies_from_host(w, owner, host_country)
            || (owner != host_country
                && crate::sim::exile::exile_host(w, owner.raw()).is_none()
                && w.alive.get(host_country.index()) == Some(&true)
                && crate::sim::world_autonomy::is_ally(w, owner.raw(), host_country.raw())
                && w.wars.enemies(owner.raw()).any(|enemy| w.wars.at_war(host_country.raw(), enemy)))
    }

    fn supply_seeds(&self, w: &World) -> Vec<(u32, aoww_world::Flow)> {
        crate::sim::supply::seeds::supply_seeds(w)
    }

    fn refresh_airport_ground_supply(&self, w: &mut World) {
        crate::sim::supply::ground_refresh::refresh_airport_ground_supply(w);
    }

    fn covert_daily_fuel_request(&self, w: &World, wing: u32, normal: u64) -> u64 {
        crate::sim::intel_operation_effects::covert_daily_fuel_request(w, wing, normal)
    }

    fn carrier_raid_airborne_count(&self, w: &World, wing: u32) -> u32 {
        crate::sim::raid_origins::carrier_raid_airborne_count(w, wing)
    }

    fn fleet_base_fuel_hour(&self, w: &World, fleet: &crate::sim::Fleet) -> f64 {
        crate::sim::unit_fuel::base_fuel::fleet_base_fuel_hour(w, fleet)
    }

    fn supply_fuel_ratio(&self, w: &World, province: usize) -> f64 {
        crate::sim::unit_fuel::buffers::supply_fuel_ratio(w, province)
    }

    fn lend_lease_convoys_at_sea(&self, w: &World, owner: CountryId) -> i64 {
        crate::sim::lend_lease::lend_lease_convoys_at_sea(w, owner)
    }

    fn lend_lease_convoys_in_zone(&self, w: &World, owner: CountryId, zone: Option<u16>) -> i64 {
        crate::sim::lend_lease::lend_lease_convoys_in_zone(w, owner, zone)
    }

    fn sink_lend_lease_convoys(&self, w: &mut World, owner: CountryId, zone: Option<u16>, pool: &mut u64, remaining: &mut u64) {
        crate::sim::lend_lease::sink_lend_lease_convoys(w, owner, zone, pool, remaining);
    }

    fn raid_reserved_convoys(&self, w: &World, owner: CountryId) -> i64 {
        crate::sim::raids::setup::raid_reserved_convoys(w, owner)
    }

    fn raid_convoys_in_zone(&self, w: &World, owner: CountryId, zone: Option<u16>) -> Vec<(u32, u32)> {
        crate::sim::raids::setup::raid_convoys_in_zone(w, owner, zone)
    }

    fn damage_raid_convoys(&self, w: &mut World, id: u32, loss: u32) -> bool {
        crate::sim::raids::setup::damage_raid_convoys(w, id, loss)
    }

    fn finish_sunk_raids(&self, w: &mut World, sunk: &[u32]) {
        crate::sim::raids::setup::finish_sunk_raids(w, sunk);
    }

    fn energy_naval_coverages(&self, w: &World) -> Vec<f32> {
        crate::sim::energy::energy_reports_checked(w).unwrap_or_default().into_iter().map(|r| r.class_coverage[2]).collect()
    }

    fn land_connected_cached(&self, w: &World, a: CountryId, b: u16) -> bool {
        crate::sim::trade::land_connected_cached(w, a.raw(), b)
    }

    fn sea_trade_ports(&self, w: &World, owner: CountryId) -> Vec<u32> {
        crate::sim::trade::sea_trade_ports(w, owner)
    }

    fn refresh_supply_demand(&self, w: &mut World) {
        crate::sim::supply::domestic_plan::refresh_supply_demand(w);
    }

    fn rail_capacity_land(&self, w: &mut World) {
        crate::sim::supply::seeds::rail_capacity_land(w);
    }

    fn domestic_supply_plan(&self, w: &World) -> aoww_sim_naval_air::sea_supply::SupplyPlanSnapshot {
        crate::sim::supply::domestic_plan::domestic_supply_plan(w)
    }

    fn current_domestic_supply_plan(&self, w: &World) -> aoww_sim_naval_air::sea_supply::SupplyPlanSnapshot {
        crate::sim::supply::domestic_plan::current_domestic_supply_plan(w)
    }

    fn naval_ship_base_fuel_hour(&self, w: &World, ship: &crate::naval_ship_runtime::ShipInstance) -> f64 {
        crate::sim::unit_fuel::base_fuel::naval_ship_base_fuel_hour(w, ship)
    }

    fn naval_ship_base_fuel_hour_memo(
        &self,
        w: &World,
        ship: &crate::naval_ship_runtime::ShipInstance,
        stamp: &mut dyn std::any::Any,
    ) -> f64 {
        if let Some(stamp) = stamp.downcast_mut::<crate::sim::unit_fuel::types::NavalDesignStampMemo>() {
            crate::sim::unit_fuel::base_fuel::naval_ship_base_fuel_hour_memo(w, ship, stamp)
        } else {
            crate::sim::unit_fuel::base_fuel::naval_ship_base_fuel_hour(w, ship)
        }
    }

    fn fleet_fuel_ratio(&self, w: &World, fleet: u32) -> u16 {
        crate::sim::unit_fuel::ratios::fleet_fuel_ratio(w, fleet)
    }

    fn fleet_fuel_ratio_memo(&self, w: &World, fleet: u32, stamp: &mut dyn std::any::Any) -> u16 {
        if let Some(stamp) = stamp.downcast_mut::<crate::sim::unit_fuel::types::NavalDesignStampMemo>() {
            crate::sim::unit_fuel::ratios::fleet_fuel_ratio_memo(w, fleet, stamp)
        } else {
            crate::sim::unit_fuel::ratios::fleet_fuel_ratio(w, fleet)
        }
    }

    fn pay_naval_fuel_activity(
        &self,
        w: &mut World,
        kind: u8,
        owner: CountryId,
        ship: u64,
        fleet: Option<u32>,
        hour: u64,
        base: f64,
        rate: f64,
    ) {
        crate::sim::unit_fuel::activity::pay_naval_fuel_activity(w, kind, owner, ship, fleet, hour, base, rate);
    }

    fn unit_fuel_micro(&self, value: f64) -> u64 {
        crate::sim::unit_fuel::micro(value)
    }
}
