use crate::sim::World;
use crate::sim::economy_host::CORE_ECONOMY_HOST;
pub use aoww_sim_economy::supply::GroundSupplyPlan;
use distribution::CoreProfiler;

pub(in crate::sim) mod distribution {
    use crate::sim::hot_profile::{self, Hot};
    use aoww_rules::supply::{SupplyEvent, SupplyProfiler};

    pub struct CoreProfiler;
    impl SupplyProfiler for CoreProfiler {
        type Guard = hot_profile::Timed;
        #[inline]
        fn start(event: SupplyEvent) -> Self::Guard {
            hot_profile::timed(slot(event))
        }
        #[inline]
        fn count(event: SupplyEvent) {
            hot_profile::count(slot(event))
        }
    }
    #[inline]
    fn slot(event: SupplyEvent) -> Hot {
        match event {
            SupplyEvent::Widest => Hot::Widest,
            SupplyEvent::Allocate => Hot::Allocate,
            SupplyEvent::AllocSetup => Hot::AllocSetup,
            SupplyEvent::AllocRoutes => Hot::AllocRoutes,
            SupplyEvent::AllocPropose => Hot::AllocPropose,
            SupplyEvent::AllocSettle => Hot::AllocSettle,
            SupplyEvent::AllocInvalidate => Hot::AllocInvalidate,
            SupplyEvent::AllocRound => Hot::AllocRound,
            SupplyEvent::RouteBuilt => Hot::RouteBuilt,
            SupplyEvent::Proposal => Hot::Proposal,
        }
    }
}

pub(in crate::sim) fn supply(w: &mut World) {
    aoww_sim_economy::supply::supply::<CoreProfiler>(w, &CORE_ECONOMY_HOST);
}

pub(crate) fn refresh_nuclear_supply(w: &mut World) {
    aoww_sim_economy::supply::refresh_nuclear_supply::<CoreProfiler>(w, &CORE_ECONOMY_HOST);
}

pub(in crate::sim) fn refresh_nuclear_supply_at(w: &mut World, hour: u64) {
    aoww_sim_economy::supply::refresh_nuclear_supply_at::<CoreProfiler>(w, &CORE_ECONOMY_HOST, hour);
}

pub mod railway {
    use super::distribution::CoreProfiler;
    use crate::sim::CountryId;
    use crate::sim::World;
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    pub use aoww_sim_economy::supply::railway::{railway_edge_damage, railway_edge_level, raise_railway_path, repair_railway_edge};

    pub fn railway_build_allowed(w: &World, builder: u16, province: u32, territory_owner: u16) -> bool {
        aoww_sim_economy::supply::railway::railway_build_allowed(w, &CORE_ECONOMY_HOST, builder, province, territory_owner)
    }

    pub fn railway_build_route(w: &World, builder: u16, start: u32, target: u32) -> Option<Vec<u32>> {
        aoww_sim_economy::supply::railway::railway_build_route(w, &CORE_ECONOMY_HOST, builder, start, target)
    }

    pub fn railway_queueable_levels(w: &World, builder: u16, a: u32, b: u32) -> u8 {
        aoww_sim_economy::supply::railway::railway_queueable_levels(w, &CORE_ECONOMY_HOST, builder, a, b)
    }

    pub(crate) fn tick_railway_conversion_cooldowns(w: &mut World) {
        aoww_sim_economy::supply::railway::tick_railway_conversion_cooldowns(w, &CORE_ECONOMY_HOST);
    }

    pub(crate) fn tick_supply_disruption(w: &mut World) {
        aoww_sim_economy::supply::railway::tick_supply_disruption::<CoreProfiler>(w, &CORE_ECONOMY_HOST);
    }

    pub(crate) fn set_hub_motorization(w: &mut World, owner: CountryId, province: u32, level: u8) {
        aoww_sim_economy::supply::railway::set_hub_motorization::<CoreProfiler>(w, &CORE_ECONOMY_HOST, owner, province, level);
    }

    pub(crate) fn damage_railway_edge(w: &mut World, a: u32, b: u32) -> bool {
        aoww_sim_economy::supply::railway::damage_railway_edge::<CoreProfiler>(w, &CORE_ECONOMY_HOST, a, b)
    }

    pub(crate) fn spill_logistics_railway_damage(
        w: &mut World,
        target: usize,
        victim: CountryId,
        day: u32,
        zone: usize,
        train_damage_micro: u64,
    ) {
        aoww_sim_economy::supply::railway::spill_logistics_railway_damage::<CoreProfiler>(
            w,
            &CORE_ECONOMY_HOST,
            target,
            victim,
            day,
            zone,
            train_damage_micro,
        );
    }

    pub(crate) fn repairable_railway_segments(w: &World, owner: CountryId) -> Vec<(u32, u32, u32, u8)> {
        aoww_sim_economy::supply::railway::repairable_railway_segments(w, &CORE_ECONOMY_HOST, owner)
    }
}

pub(crate) mod seeds {
    use super::distribution::CoreProfiler;
    use crate::sim::Flow;
    use crate::sim::World;
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    #[cfg(feature = "test-support")]
    pub(in crate::sim) fn connect_railways(w: &mut World) {
        rail_capacity_to_hubs(w);
    }

    pub(crate) fn rail_capacity_to_hubs(w: &mut World) {
        aoww_sim_economy::supply::seeds::rail_capacity_to_hubs(w, &CORE_ECONOMY_HOST);
    }

    pub fn supply_seeds(w: &World) -> Vec<(u32, Flow)> {
        aoww_sim_economy::supply::seeds::supply_seeds::<CoreProfiler>(w, &CORE_ECONOMY_HOST)
    }

    pub(crate) fn rail_capacity_land(w: &mut World) {
        aoww_sim_economy::supply::seeds::rail_capacity_land(w, &CORE_ECONOMY_HOST);
    }
}

pub(crate) mod domestic_plan {
    use super::GroundSupplyPlan;
    use super::distribution::CoreProfiler;
    use crate::sim::World;
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    #[allow(unused_imports)]
    pub use aoww_sim_economy::supply::domestic_plan::capital_supply_capacities100;

    pub fn domestic_supply_plan(w: &World) -> GroundSupplyPlan {
        aoww_sim_economy::supply::domestic_plan::domestic_supply_plan::<CoreProfiler>(w, &CORE_ECONOMY_HOST)
    }

    pub fn current_domestic_supply_plan(w: &World) -> GroundSupplyPlan {
        aoww_sim_economy::supply::domestic_plan::current_domestic_supply_plan::<CoreProfiler>(w, &CORE_ECONOMY_HOST)
    }

    pub(in crate::sim) fn refresh_supply_demand(w: &mut World) {
        aoww_sim_economy::supply::domestic_plan::refresh_supply_demand(w, &CORE_ECONOMY_HOST);
    }
}

pub(crate) mod ground_refresh {
    use super::distribution::CoreProfiler;
    use crate::sim::World;
    use crate::sim::economy_host::CORE_ECONOMY_HOST;

    pub(in crate::sim) fn try_refresh_ground_supply_at(w: &mut World, hour: u64) -> Result<(), String> {
        aoww_sim_economy::supply::ground_refresh::try_refresh_ground_supply_at::<CoreProfiler>(w, &CORE_ECONOMY_HOST, hour)
    }

    pub(crate) fn refresh_airport_ground_supply(w: &mut World) {
        aoww_sim_economy::supply::ground_refresh::refresh_airport_ground_supply::<CoreProfiler>(w, &CORE_ECONOMY_HOST);
    }
}

pub(crate) mod hourly {
    use super::distribution::CoreProfiler;
    use crate::sim::World;
    use crate::sim::economy_host::CORE_ECONOMY_HOST;
    pub(crate) fn refresh_hourly_supply_demand(w: &mut World, hour: u64) {
        aoww_sim_economy::supply::hourly::refresh_hourly_supply_demand::<CoreProfiler>(w, &CORE_ECONOMY_HOST, hour);
    }
}
