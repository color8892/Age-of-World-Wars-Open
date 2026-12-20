//! Test-only oracle for the hourly supply-refresh skip in `World::hours`.
//!
//! The scheduler skips `refresh_hourly_supply_demand` when it already ran at this clock and
//! no naval, airborne, air or deadline work happened since. This oracle runs the skipped
//! refresh on a clone and asserts it would not have changed any supply output.
use super::World;
use crate::sim::supply::hourly::refresh_hourly_supply_demand;

/// Real-data worlds are large; cloning one every skipped hour would dominate those tests.
/// Synthetic fixtures stay far below this, so every fixture hour is still checked.
const MAX_ORACLE_PROVINCES: usize = 4096;

pub(super) fn assert_refresh_is_noop(w: &World, clock: u64) {
    if w.controller.len() > MAX_ORACLE_PROVINCES {
        return;
    }
    let mut probe = w.clone();
    refresh_hourly_supply_demand(&mut probe, clock);
    assert!(probe.logistics.supply_demand == w.logistics.supply_demand, "skipped supply refresh would change demand at hour {clock}");
    assert!(probe.supply == w.supply, "skipped supply refresh would change supply at hour {clock}");
    assert!(probe.logistics.supply_ratio == w.logistics.supply_ratio, "skipped supply refresh would change supply ratio at hour {clock}");
    assert!(probe.logistics.hub_supply == w.logistics.hub_supply, "skipped supply refresh would change hub supply at hour {clock}");
    assert!(
        probe.logistics.rail_connected == w.logistics.rail_connected,
        "skipped supply refresh would change rail connectivity at hour {clock}"
    );
    assert!(probe.naval.sea_supply_funded == w.naval.sea_supply_funded, "skipped supply refresh would change sea funding at hour {clock}");
    assert!(
        probe.logistics.hub_truck_allocations == w.logistics.hub_truck_allocations,
        "skipped supply refresh would change hub trucks at hour {clock}"
    );
    assert!(
        probe.logistics.truck_wear.work == w.logistics.truck_wear.work,
        "skipped supply refresh would change truck wear work at hour {clock}"
    );
    assert!(
        probe.logistics.truck_wear.last_hour == w.logistics.truck_wear.last_hour,
        "skipped supply refresh would move the truck wear clock at hour {clock}"
    );
    assert!(
        probe.logistics.truck_wear.source_error == w.logistics.truck_wear.source_error,
        "skipped supply refresh would change the truck wear error at hour {clock}"
    );
}
