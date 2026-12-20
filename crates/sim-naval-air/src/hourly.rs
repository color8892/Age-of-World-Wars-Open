//! Hourly order within the naval and air domains. The caller owns the
//! clock, supply invalidation, and transitions to other domains.
//! Navigation precedes detection. Strike and carrier reconciliation must
//! see the results of the same hour's naval operations.
use crate::NavalAirHost;
use crate::air_hour_runtime::air_combat_hour;
use crate::air_hour_runtime::air_search_hour;
use crate::air_hour_runtime::air_strikes_hour;
use crate::air_navy::navy_ops::naval_operations_hour;
use crate::carrier_aircraft::reconcile_carrier_air_wings;
use crate::naval_condition::advance_naval_chases;
use crate::naval_condition::advance_naval_organisation;
use crate::naval_condition::finish_chase_combat_hour;
use crate::naval_mines::advance_naval_mines;
use crate::naval_navigation::advance_naval_navigation;
use crate::naval_refit_voyages::advance_naval_refit_voyages;
use crate::naval_repair_return::advance_naval_repair_returns;
use crate::naval_spotting::NavalSpottingHost;
use crate::naval_spotting::tick_naval_search;
use crate::naval_support::reconcile_naval_support_crews;
use crate::naval_transfer_voyages::advance_naval_transfer_voyages;
use crate::paradrop::advance_airborne_flights;
use crate::sea_refuel::advance_sea_refuel_navigation;
use aoww_world::World;

pub fn navigation(w: &mut World, host: &dyn NavalAirHost, clock: u64) {
    {
        let _detail = host.hot_profile_named("nav hour: support crews");
        reconcile_naval_support_crews(w, host);
    }
    {
        let _detail = host.hot_profile_named("nav hour: organisation");
        advance_naval_organisation(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("nav hour: navigation");
        advance_naval_navigation(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("nav hour: sea refuel navigation");
        advance_sea_refuel_navigation(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("nav hour: refit voyages");
        advance_naval_refit_voyages(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("nav hour: repair returns");
        advance_naval_repair_returns(w, host, aoww_types::cast::to_u32(clock.min(u32::MAX as u64)));
    }
    {
        let _detail = host.hot_profile_named("nav hour: transfer voyages");
        advance_naval_transfer_voyages(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("nav hour: chases");
        advance_naval_chases(w, host, clock);
    }
}

pub fn search_and_operations(w: &mut World, host: &dyn NavalAirHost, spotting: &mut dyn NavalSpottingHost, clock: u64) {
    {
        let _detail = host.hot_profile_named("hour naval air search");
        air_search_hour(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("hour naval airborne flights");
        advance_airborne_flights(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("hour naval mines");
        advance_naval_mines(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("hour naval chase combat");
        finish_chase_combat_hour(w, host, clock);
    }
    {
        let _detail = host.hot_profile_named("hour naval search");
        tick_naval_search(w, host, spotting, clock);
    }
    {
        let _detail = host.hot_profile_named("hour naval operations");
        naval_operations_hour(w, host, clock);
    }
}

pub fn air_and_carriers(w: &mut World, host: &dyn NavalAirHost, clock: u64) {
    air_combat_hour(w, host, clock);
    air_strikes_hour(w, host, clock);
    reconcile_carrier_air_wings(w, host);
}
