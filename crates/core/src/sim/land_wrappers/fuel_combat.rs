#[cfg(feature = "test-support")]
#[path = "../combat_move_test_support.rs"]
pub(in crate::sim) mod combat_move_test_support;

pub mod unit_fuel {
    pub use aoww_sim_land::unit_fuel::UnitFuelDayCache;
    #[cfg(any(test, feature = "test-support"))]
    pub use aoww_sim_land::unit_fuel::{DIVISION_FUEL_CHUNK, DesignFuel, FuelModelKey, FuelRepresentatives};
    pub use aoww_sim_land::unit_fuel::{MICRO, NavalFuelActivity, UnitFuelBuffer, apportion, division, micro};

    pub mod activity {
        use crate::sim::World;
        use crate::sim::land_host::CORE_LAND_HOST;
        use aoww_world::types::{Division, Fleet};

        pub(crate) use aoww_sim_land::unit_fuel::activity::{
            naval_fuel_activity_references_valid, pay_naval_fuel_activity, state_naval_fuel_activity,
        };

        pub fn division_fuel_activity(w: &World, d: &Division) -> f64 {
            aoww_sim_land::unit_fuel::activity::division_fuel_activity(w, &CORE_LAND_HOST, d)
        }

        pub fn fleet_fuel_activity(w: &World, f: &Fleet) -> f64 {
            aoww_sim_land::unit_fuel::activity::fleet_fuel_activity(w, &CORE_LAND_HOST, f)
        }

        pub(crate) fn naval_fleet_in_combat_hour(w: &World, f: &Fleet, hour: u64) -> bool {
            aoww_sim_land::unit_fuel::activity::naval_fleet_in_combat_hour(w, &CORE_LAND_HOST, f, hour)
        }

        pub(crate) fn settle_naval_fuel_hour(w: &mut World, f: &Fleet, hour: u64, moved: bool) {
            aoww_sim_land::unit_fuel::activity::settle_naval_fuel_hour(w, &CORE_LAND_HOST, f, hour, moved);
        }

        pub(crate) fn settle_navigation_fuel(w: &mut World, hour: u64, moved: &std::collections::BTreeSet<u32>) {
            aoww_sim_land::unit_fuel::activity::settle_navigation_fuel(w, &CORE_LAND_HOST, hour, moved);
        }

        pub(crate) fn settle_naval_ship_fuel_event(w: &mut World, ships: &[u64], hour: u64, combat: bool) {
            aoww_sim_land::unit_fuel::activity::settle_naval_ship_fuel_event(w, &CORE_LAND_HOST, ships, hour, combat);
        }
    }

    pub mod base_fuel {
        use crate::sim::World;
        use crate::sim::land_host::CORE_LAND_HOST;
        use aoww_navy::naval_ship_runtime::ShipInstance;
        use aoww_world::types::{Division, Fleet};

        pub fn division_base_fuel_hour(w: &World, d: &Division) -> f64 {
            aoww_sim_land::unit_fuel::base_fuel::division_base_fuel_hour(w, &CORE_LAND_HOST, d)
        }

        pub fn fleet_base_fuel_hour(w: &World, f: &Fleet) -> f64 {
            aoww_sim_land::unit_fuel::base_fuel::fleet_base_fuel_hour(w, &CORE_LAND_HOST, f)
        }

        #[cfg(feature = "test-support")]
        pub fn division_base_fuel_hour_with_models<'a>(
            w: &'a World,
            d: &Division,
            models: &mut std::collections::HashMap<super::types::FuelModelKey<'a>, f64>,
            enabled_by_owner: &mut std::collections::BTreeMap<u16, std::collections::HashSet<&'a str>>,
            representatives: Option<&mut super::types::FuelRepresentatives<'a>>,
        ) -> f64 {
            aoww_sim_land::unit_fuel::base_fuel::division_base_fuel_hour_with_models(
                w,
                &CORE_LAND_HOST,
                d,
                models,
                enabled_by_owner,
                representatives,
            )
        }

        pub(crate) fn naval_ship_base_fuel_hour(w: &World, ship: &ShipInstance) -> f64 {
            aoww_sim_land::unit_fuel::base_fuel::naval_ship_base_fuel_hour(w, &CORE_LAND_HOST, ship)
        }

        pub(crate) fn naval_ship_base_fuel_hour_memo(
            w: &World,
            ship: &ShipInstance,
            stamp: &mut super::types::NavalDesignStampMemo,
        ) -> f64 {
            aoww_sim_land::unit_fuel::base_fuel::naval_ship_base_fuel_hour_memo(w, &CORE_LAND_HOST, ship, stamp)
        }
    }

    pub mod buffers {
        use crate::sim::land_host::CORE_LAND_HOST;
        use crate::sim::{CountryId, World};
        use aoww_world::types::Fleet;

        pub(crate) use aoww_sim_land::unit_fuel::buffers::supply_fuel_ratio;

        pub(crate) fn reconcile_unit_fuel_buffers(w: &mut World) {
            aoww_sim_land::unit_fuel::buffers::reconcile_unit_fuel_buffers(w, &CORE_LAND_HOST);
        }

        pub(crate) fn fleet_fuel_distribution_snapshot(w: &World, owner: CountryId) -> Vec<(u32, u64)> {
            aoww_sim_land::unit_fuel::buffers::fleet_fuel_distribution_snapshot(w, &CORE_LAND_HOST, owner)
        }

        pub(crate) fn fleet_detach_base_micro(w: &World, f: &Fleet) -> u64 {
            aoww_sim_land::unit_fuel::buffers::fleet_detach_base_micro(w, &CORE_LAND_HOST, f)
        }

        pub(crate) fn redistribute_fleet_fuel(w: &mut World, owner: CountryId, before: &[(u32, u64)], to: Option<u32>) {
            aoww_sim_land::unit_fuel::buffers::redistribute_fleet_fuel(w, &CORE_LAND_HOST, owner, before, to);
        }

        pub(crate) fn return_unit_fuel_share(w: &mut World, key: (u8, u16, u32), numerator: u64, denominator: u64) {
            aoww_sim_land::unit_fuel::buffers::return_unit_fuel_share(w, &CORE_LAND_HOST, key, numerator, denominator);
        }

        pub fn fleet_physical_fuel_port(w: &World, f: &Fleet) -> Option<u32> {
            aoww_sim_land::unit_fuel::buffers::fleet_physical_fuel_port(w, &CORE_LAND_HOST, f)
        }
    }

    pub(crate) mod prepare {
        use crate::sim::World;
        use crate::sim::land_host::CORE_LAND_HOST;

        pub fn prepare_unit_fuel_hour_with_reach_cached(w: &mut World, hour: u64, reach: &[bool], cache: &mut super::UnitFuelDayCache) {
            aoww_sim_land::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach_cached(w, &CORE_LAND_HOST, hour, reach, cache);
        }

        #[cfg(any(test, feature = "test-support"))]
        pub(crate) fn prepare_unit_fuel_hour_with_reach(w: &mut World, hour: u64, reach: &[bool]) {
            aoww_sim_land::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach(w, &CORE_LAND_HOST, hour, reach);
        }

        #[cfg(feature = "test-support")]
        pub fn prepare_unit_fuel_hour_with_reach_mode(w: &mut World, hour: u64, reach: &[bool], parallel: bool) {
            aoww_sim_land::unit_fuel::prepare::prepare_unit_fuel_hour_with_reach_mode(w, &CORE_LAND_HOST, hour, reach, parallel);
        }

        pub(crate) fn prepare_navy_fuel_buffers(w: &mut World, hour: u64) {
            aoww_sim_land::unit_fuel::prepare::prepare_navy_fuel_buffers(w, &CORE_LAND_HOST, hour);
        }

        pub(crate) fn unit_fuel_hour_required(w: &World) -> bool {
            aoww_sim_land::unit_fuel::prepare::unit_fuel_hour_required(w, &CORE_LAND_HOST)
        }
    }

    pub mod ratios {
        use crate::sim::World;
        use crate::sim::land_host::CORE_LAND_HOST;
        #[cfg(any(test, feature = "test-support"))]
        use aoww_world::types::Division;
        use aoww_world::types::Fleet;

        pub fn division_fuel_ratio(w: &World, id: u32) -> u16 {
            aoww_sim_land::unit_fuel::ratios::division_fuel_ratio(w, &CORE_LAND_HOST, id)
        }

        pub(crate) fn division_fuel_ratios(w: &World) -> Vec<(u32, u16)> {
            aoww_sim_land::unit_fuel::ratios::division_fuel_ratios(w, &CORE_LAND_HOST)
        }

        pub fn fleet_fuel_ratio(w: &World, id: u32) -> u16 {
            aoww_sim_land::unit_fuel::ratios::fleet_fuel_ratio(w, &CORE_LAND_HOST, id)
        }

        pub(crate) fn fleet_fuel_ratio_memo(w: &World, id: u32, stamp: &mut super::types::NavalDesignStampMemo) -> u16 {
            aoww_sim_land::unit_fuel::ratios::fleet_fuel_ratio_memo(w, &CORE_LAND_HOST, id, stamp)
        }

        pub(crate) fn fleet_ref_fuel_ratio_with(w: &World, f: &Fleet, designs: &mut super::types::DesignFuel) -> u16 {
            aoww_sim_land::unit_fuel::ratios::fleet_ref_fuel_ratio_with(w, &CORE_LAND_HOST, f, designs)
        }

        pub(crate) fn state_unit_fuel(w: &mut World, b: &mut aoww_save::Bin) {
            aoww_sim_land::unit_fuel::ratios::state_unit_fuel(w, &CORE_LAND_HOST, b);
        }

        pub(crate) fn unit_fuel_valid(w: &World) -> bool {
            aoww_sim_land::unit_fuel::ratios::unit_fuel_valid(w, &CORE_LAND_HOST)
        }

        #[cfg(any(test, feature = "test-support"))]
        pub fn division_fuel_ratio_batch(w: &World, rows: &[Division]) -> Vec<(u32, u16)> {
            aoww_sim_land::unit_fuel::ratios::division_fuel_ratio_batch(w, &CORE_LAND_HOST, rows)
        }
    }

    #[cfg(feature = "test-support")]
    pub(crate) mod requests {
        use crate::sim::World;
        use crate::sim::land_host::CORE_LAND_HOST;

        pub(crate) fn division_fuel_request_batch(
            w: &World,
            divisions: &[aoww_world::types::Division],
            reachable: &[bool],
            at_sea: &std::collections::BTreeSet<u32>,
        ) -> Vec<super::types::Request> {
            aoww_sim_land::unit_fuel::requests::division_fuel_request_batch(w, &CORE_LAND_HOST, divisions, reachable, at_sea)
        }

        #[cfg(feature = "test-support")]
        pub fn division_fuel_requests(
            w: &World,
            reachable: &[bool],
            at_sea: &std::collections::BTreeSet<u32>,
            parallel: bool,
        ) -> Vec<super::types::Request> {
            aoww_sim_land::unit_fuel::requests::division_fuel_requests(w, &CORE_LAND_HOST, reachable, at_sea, parallel)
        }

        #[cfg(feature = "test-support")]
        pub fn unit_fuel_requests_mode(w: &World, navy_only: bool, reachable: &[bool], parallel: bool) -> Vec<super::types::Request> {
            aoww_sim_land::unit_fuel::requests::unit_fuel_requests_mode(w, &CORE_LAND_HOST, navy_only, reachable, parallel)
        }
    }

    pub(in crate::sim) mod types {
        use crate::sim::World;
        use crate::sim::land_host::CORE_LAND_HOST;
        pub(in crate::sim) use aoww_sim_land::unit_fuel::types::{DesignFuel, NavalDesignStampMemo};
        #[cfg(feature = "test-support")]
        pub(in crate::sim) use aoww_sim_land::unit_fuel::types::{FuelModelKey, FuelRepresentatives, Request};

        pub(in crate::sim) fn naval_design_fuel_with<R>(world: &World, f: impl FnOnce(&mut DesignFuel) -> R) -> R {
            aoww_sim_land::unit_fuel::types::naval_design_fuel_with(world, &CORE_LAND_HOST, f)
        }
    }

    pub use self::activity::{division_fuel_activity, fleet_fuel_activity};
    pub use self::base_fuel::{division_base_fuel_hour, fleet_base_fuel_hour};
    pub use self::buffers::fleet_physical_fuel_port;
    pub use self::ratios::{division_fuel_ratio, fleet_fuel_ratio};
}

pub(crate) mod unit_fuel_ratios {
    use crate::sim::World;
    use crate::sim::land_host::CORE_LAND_HOST;

    pub fn land_division_fuel_ratios_cached(w: &World, cache: &mut super::unit_fuel::UnitFuelDayCache) -> Vec<Option<u16>> {
        aoww_sim_land::unit_fuel_ratios::land_division_fuel_ratios_cached(w, &CORE_LAND_HOST, cache)
    }
}

pub(crate) mod combat {
    #[cfg(feature = "test-support")]
    pub(in crate::sim) use aoww_sim_land::combat::CombatOut;
    pub(in crate::sim) use aoww_sim_land::combat::{
        AbilityMarch, BattleView, CombatExtras, ControllerPenalty, FRONTAGE, LandAirSuperiorityModifiers, LandCombatIntelReceipt,
        NavalShorePenalty, ReserveView, View, is_front, supply_need_with_province_modifier,
    };

    pub(in crate::sim) mod cas {
        pub(in crate::sim) use super::LandAirSuperiorityModifiers;
        use crate::sim::land_host::CORE_LAND_HOST;

        pub(in crate::sim) use aoww_sim_land::combat::cas::{CasAllocation, CasDamage, CasRequest, CasSource};

        pub(in crate::sim) fn cas_window_sources(world: &crate::sim::World, front: &[u32], absolute_hour: u32) -> Vec<CasSource> {
            aoww_sim_land::combat::cas::cas_window_sources(world, &CORE_LAND_HOST, front, absolute_hour)
        }

        pub(in crate::sim) fn land_air_superiority_modifiers(w: &crate::sim::World) -> Vec<LandAirSuperiorityModifiers> {
            aoww_sim_land::combat::cas::land_air_superiority_modifiers(w, &CORE_LAND_HOST)
        }
    }
    pub(in crate::sim) use cas::*;

    pub(in crate::sim) mod battle {
        pub(in crate::sim) use aoww_sim_land::combat::battle::MoveInputs;
        #[cfg(feature = "test-support")]
        pub(in crate::sim) use aoww_sim_land::combat::battle::{MoveUnit, move_division};

        pub(in crate::sim) fn settle_combat_fort_damage(w: &mut crate::sim::World, siege: &std::collections::BTreeMap<u32, (u32, f32)>) {
            aoww_sim_land::combat::battle::settle_combat_fort_damage(w, siege);
        }
    }
    pub(in crate::sim) use battle::*;

    pub(in crate::sim) mod side {
        #[cfg(feature = "test-support")]
        use crate::sim::land_host::CORE_LAND_HOST;
        pub(in crate::sim) use aoww_sim_land::combat::side::{fan_hop, spill_hop};

        #[cfg(feature = "test-support")]
        pub fn battle_one(v: &super::View, bt: &super::BattleView, p: usize, pressure: i32) -> super::CombatOut {
            aoww_sim_land::combat::side::battle_one(v, bt, &CORE_LAND_HOST, p, pressure)
        }

        #[cfg(feature = "test-support")]
        pub fn battle_one_with_sea(
            v: &super::View,
            bt: &super::BattleView,
            p: usize,
            pressure: i32,
            arrivals: &[(usize, u32)],
            at_sea: &[bool],
        ) -> super::CombatOut {
            aoww_sim_land::combat::side::battle_one_with_sea(v, bt, &CORE_LAND_HOST, p, pressure, arrivals, at_sea)
        }
    }
    pub(in crate::sim) use side::*;

    #[cfg(feature = "test-support")]
    pub(in crate::sim) use super::combat_move_test_support as move_test_support;
}
