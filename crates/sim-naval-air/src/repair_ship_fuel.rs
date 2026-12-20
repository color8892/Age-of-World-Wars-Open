//! Physical fuel carried by independent named ships; no synthetic fleet identity.
use crate::NavalAirHost;
use crate::naval_construction::work_orders::naval_port_capacity;
use crate::naval_physical_ports::named_ship_physical_port;
use crate::naval_transfer_voyages::prune_naval_transfer_voyages;
use crate::world_view::{NavalFuelMut, NavalRead};
use aoww_logistics::fuel::UnitFuelBuffer;
use aoww_navy::naval_ship_catalog::ResolvedDesign;
use aoww_navy::naval_ship_runtime::{FleetId, ShipId, ShipInstance, ShipStatus};
use aoww_types::CountryId;
pub use aoww_world::state::repair_ship_fuel::NavalShipFuelBuffer;
use aoww_world::{Bin, World};
use std::collections::BTreeMap;

#[cfg(feature = "test-support")]
mod memo_tests {
    // Per thread: tests running in parallel must not see each other's counts.
    thread_local! {
        static COUNTS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
    }

    pub(super) fn count(evaluated: bool) {
        COUNTS.with(|slot| {
            let (lookups, evaluations) = slot.get();
            slot.set(if evaluated { (lookups, evaluations + 1) } else { (lookups + 1, evaluations) });
        });
    }

    pub(super) fn take_counts() -> (u64, u64) {
        COUNTS.with(|slot| slot.replace((0, 0)))
    }
}

/// Invocation-local only; discard before payment, combat, or callbacks.
pub struct NavalFuelRatioMemo {
    values: BTreeMap<u64, Option<u16>>,
    runtime_to_fleet: Option<std::collections::HashMap<u64, u32>>,
    stamp: Box<dyn std::any::Any>,
}
impl NavalFuelRatioMemo {
    #[cfg(feature = "test-support")]
    pub fn take_test_counts() -> (u64, u64) {
        memo_tests::take_counts()
    }
    pub fn new(host: &dyn NavalAirHost) -> Self {
        Self { values: BTreeMap::new(), runtime_to_fleet: None, stamp: host.new_naval_design_stamp_memo() }
    }
    pub fn ship(&mut self, w: &World, host: &dyn NavalAirHost, ship: u64) -> Option<u16> {
        let s = w.naval.runtime.ship(ShipId(ship))?;
        let base = host.naval_ship_base_fuel_hour_memo(w, s, self.stamp.as_mut());
        self.with_base(w, host, s, base)
    }

    /// The caller already resolved this exact vessel on the same snapshot.
    /// Only the service fit is shared. Equipment, owner and local reserves
    /// can differ even for two vessels of one design.
    pub fn ship_with_design(&mut self, w: &World, host: &dyn NavalAirHost, ship: &ShipInstance, design: &ResolvedDesign) -> Option<u16> {
        if !host.independent_modifier_reads() || host.cache_mode_bypassed() {
            return self.ship(w, host, ship.id.0);
        }
        let fuel =
            aoww_world::state::repair_ship_fuel::ship_fuel_with_modifiers(w, ship, f64::from(design.stats.fuel_consumption.max(0.0)));
        self.with_base(w, host, ship, fuel * f64::from(w.st.defines.supply_routing.navy_fuel_cost_mult))
    }

    fn with_base(&mut self, w: &World, host: &dyn NavalAirHost, ship: &ShipInstance, base: f64) -> Option<u16> {
        let Self { values, runtime_to_fleet, stamp } = self;
        naval_ship_fuel_ratio_with(w, ship, base, |runtime| {
            #[cfg(feature = "test-support")]
            memo_tests::count(false);
            if let Some(value) = values.get(&runtime.0) {
                return *value;
            }
            #[cfg(feature = "test-support")]
            memo_tests::count(true);
            let map = runtime_to_fleet.get_or_insert_with(|| {
                let mut m = std::collections::HashMap::with_capacity(w.naval.fleets.len());
                for (&id, &rt) in &w.naval.fleets {
                    m.entry(rt.0).or_insert(id);
                }
                m
            });
            let value = map.get(&runtime.0).map(|&id| host.fleet_fuel_ratio_memo(w, id, stamp.as_mut()));
            values.insert(runtime.0, value);
            value
        })
    }
}

pub fn naval_ship_fuel_ratio(w: &World, host: &dyn NavalAirHost, ship: u64) -> Option<u16> {
    let s = w.naval.runtime.ship(ShipId(ship))?;
    naval_ship_fuel_ratio_with(w, s, host.naval_ship_base_fuel_hour(w, s), |runtime| naval_runtime_fleet_fuel_ratio(w, host, runtime))
}
fn ensure_ship_fuel(ledger: &mut Vec<NavalShipFuelBuffer>, owner: CountryId, ship: u64) -> usize {
    match ledger.binary_search_by_key(&(owner.raw(), ship), NavalShipFuelBuffer::key) {
        Ok(i) => i,
        Err(i) => {
            ledger.insert(i, NavalShipFuelBuffer { owner: owner.raw(), ship, ..Default::default() });
            i
        }
    }
}

/// Split only represented local oil, weighted by actual hull fuel demand.
/// The denominator is frozen before the successful runtime transfer.
pub fn detach_repair_ship_fuel(
    w: &mut World,
    host: &dyn crate::NavalAirLogisticsHost,
    owner: CountryId,
    origin: u32,
    ships: &[u64],
    before_base_micro: u64,
) {
    let mut weights: Vec<_> = ships
        .iter()
        .filter_map(|&id| {
            w.naval
                .runtime
                .ship(ShipId(id))
                .filter(|s| s.owner == owner && s.fleet.is_none() && s.status != ShipStatus::Sunk)
                .map(|s| (id, host.unit_fuel_micro(host.naval_ship_base_fuel_hour(w, s))))
        })
        .collect();
    weights.sort_unstable();
    weights.dedup_by_key(|r| r.0);
    let (m, r) = crate::world_view::split_fuel(w);
    let key = (1, owner, origin);
    let source = m.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, CountryId(b.owner), b.id)).ok();
    let old = source.and_then(|i| m.unit_fuel_buffers.get(i)).cloned().unwrap_or_default();
    let sum = weights.iter().map(|r| u128::from(r.1)).sum::<u128>();
    let amount = if before_base_micro == 0 {
        0
    } else {
        aoww_types::cast::to_u64(u128::from(old.stored_micro) * sum.min(u128::from(before_base_micro)) / u128::from(before_base_micro))
    };
    // Unlike refill requests, weights are hourly rates, not upper bounds
    // on carried oil. A full 96-hour tank must move in its entirety.
    let mut shares: Vec<_> =
        weights.iter().map(|r| aoww_types::cast::to_u64((u128::from(amount) * u128::from(r.1)).checked_div(sum).unwrap_or(0))).collect();
    let mut left = amount.saturating_sub(shares.iter().sum::<u64>());
    let mut order: Vec<_> = (0..weights.len()).collect();
    if sum > 0 {
        order.sort_by_key(|&i| {
            weights.get(i).map_or((std::cmp::Reverse(0), 0), |w| (std::cmp::Reverse(u128::from(amount) * u128::from(w.1) % sum), w.0))
        });
    }
    for i in order {
        if left > 0
            && let Some(slot) = shares.get_mut(i)
        {
            *slot += 1;
            left -= 1;
        }
    }
    for ((ship, base), share) in weights.into_iter().zip(shares) {
        let i = ensure_ship_fuel(m.repair_ship_fuel, owner, ship);
        let Some(b) = m.repair_ship_fuel.get(i) else {
            continue;
        };
        let actual = source
            .and_then(|j| m.unit_fuel_buffers.get(j))
            .map_or(0, |f| share.min(f.stored_micro).min(u64::MAX - f.transferred_out_micro))
            .min(u64::MAX - b.stored_micro)
            .min(u64::MAX - b.transferred_in_micro);
        if let Some(j) = source
            && let Some(f) = m.unit_fuel_buffers.get_mut(j)
        {
            f.stored_micro -= actual;
            f.transferred_out_micro += actual;
        }
        if let Some(b) = m.repair_ship_fuel.get_mut(i) {
            b.stored_micro += actual;
            b.transferred_in_micro += actual;
            b.capacity_micro =
                host.unit_fuel_micro(base as f64 / 1e6 * r.st.defines.supply_routing.unit_fuel_capacity_hours as f64).max(b.stored_micro);
            b.last_refill_hour = b.last_refill_hour.max(old.last_refill_hour);
            b.last_consume_hour = b.last_consume_hour.max(old.last_consume_hour);
        }
    }
    if let Some(i) = source {
        let remaining = before_base_micro.saturating_sub(aoww_types::cast::to_u64(sum.min(u128::from(u64::MAX))));
        let capacity = host.unit_fuel_micro(remaining as f64 / 1e6 * r.st.defines.supply_routing.unit_fuel_capacity_hours as f64);
        if let Some(b) = m.unit_fuel_buffers.get_mut(i) {
            b.capacity_micro = capacity.max(b.stored_micro);
        }
    }
}

/// After a real merge, move the ship's carried oil into the destination.
/// Ending in reserve retains the tank; it does not refund the national pool.
pub fn join_repair_ship_fuel(w: &mut World, host: &dyn crate::NavalAirLogisticsHost, ship: u64, fleet: Option<u32>) {
    let Some(fleet) = fleet else {
        return;
    };
    let Some(s) = w.naval.runtime.ship(ShipId(ship)) else {
        return;
    };
    let owner = s.owner;
    let Some(&runtime) = w.naval.fleets.get(&fleet) else {
        return;
    };
    if s.fleet != Some(runtime) {
        return;
    }
    let Ok(i) = w.logistics.repair_ship_fuel.binary_search_by_key(&(owner, ship), NavalShipFuelBuffer::key) else {
        return;
    };
    let Some(old) = w.logistics.repair_ship_fuel.get(i).cloned() else {
        return;
    };
    // The fleet's tank reads only its ships and their designs, never the fuel ledgers, so it is
    // sized before they change.
    let capacity =
        w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet && f.owner == owner).map_or(0, |f| {
            host.unit_fuel_micro(host.fleet_base_fuel_hour(w, f) * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64)
        });
    let (m, _) = crate::world_view::split_fuel(w);
    let key = (1, owner, fleet);
    let j = match m.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, b.owner, b.id)) {
        Ok(j) => j,
        Err(j) => {
            m.unit_fuel_buffers.insert(j, UnitFuelBuffer { branch: 1, owner, id: fleet, ..Default::default() });
            j
        }
    };
    let Some(target) = m.unit_fuel_buffers.get(j) else {
        return;
    };
    let actual = old
        .stored_micro
        .min(u64::MAX - old.transferred_out_micro)
        .min(u64::MAX - target.stored_micro)
        .min(u64::MAX - target.transferred_in_micro);
    if let Some(b) = m.repair_ship_fuel.get_mut(i) {
        b.stored_micro -= actual;
        b.transferred_out_micro += actual;
    }
    if let Some(b) = m.unit_fuel_buffers.get_mut(j) {
        b.stored_micro += actual;
        b.transferred_in_micro += actual;
        b.capacity_micro = capacity.max(b.stored_micro);
        b.last_refill_hour = b.last_refill_hour.max(old.last_refill_hour);
        b.last_consume_hour = b.last_consume_hour.max(old.last_consume_hour);
    }
}

fn naval_runtime_fleet_fuel_ratio(w: &World, host: &dyn crate::NavalAirLogisticsHost, runtime: FleetId) -> Option<u16> {
    w.naval.fleets.iter().find(|(_, id)| **id == runtime).map(|(&id, _)| host.fleet_fuel_ratio(w, id))
}

fn naval_ship_fuel_ratio_with(
    w: &World,
    s: &ShipInstance,
    base_fuel: f64,
    fleet_ratio: impl FnOnce(FleetId) -> Option<u16>,
) -> Option<u16> {
    if base_fuel <= 0.0 {
        return Some(1000);
    }
    if let Some(runtime) = s.fleet {
        return fleet_ratio(runtime);
    }
    let i = w.logistics.repair_ship_fuel.binary_search_by_key(&(s.owner, s.id.0), NavalShipFuelBuffer::key).ok()?;
    let b = w.logistics.repair_ship_fuel.get(i)?;
    let threshold = w.st.defines.supply_routing.fuel_penalty_start_ratio as f64;
    Some(if b.capacity_micro == 0 || threshold <= 0.0 {
        1000
    } else {
        aoww_types::cast::f64_to_u16((b.stored_micro as f64 / (b.capacity_micro as f64 * threshold) * 1000.0).round().clamp(0.0, 1000.0))
    })
}

pub fn settle_repair_ship_fuel_hour(w: &mut World, host: &dyn crate::NavalAirLogisticsHost, ship: u64, hour: u64, moved: bool) {
    let Some(s) = w.naval.runtime.ship(ShipId(ship)).filter(|s| s.fleet.is_none() && s.hp > 0.0 && s.status != ShipStatus::Sunk) else {
        return;
    };
    let (owner, base) = (s.owner, host.naval_ship_base_fuel_hour(w, s));
    let rate = if moved {
        w.st.defines.supply_routing.navy_hold_mission_movement_cost
    } else {
        w.st.defines.supply_routing.navy_on_base_fuel_cost
    };
    host.pay_naval_fuel_activity(w, 1, CountryId(owner), ship, None, hour, base, rate as f64);
}

pub fn reconcile_repair_ship_fuel(w: &mut World, host: &dyn NavalAirHost) {
    prune_naval_transfer_voyages(w);
    let (mut m, r) = crate::world_view::split_fuel(w);
    let joined = reconcile_owners_in(&mut m, &r);
    for (ship, fleet) in joined {
        join_repair_ship_fuel(w, host, ship, Some(fleet));
    }
    let (mut m, r) = crate::world_view::split_fuel(w);
    lose_stranded_fuel_in(&mut m, &r);
}

/// Move carried oil to a ship's new owner, and list the ships that now sail in a fleet.
fn reconcile_owners_in(m: &mut NavalFuelMut, r: &NavalRead) -> Vec<(u64, u32)> {
    let changed: Vec<_> = m
        .repair_ship_fuel
        .iter()
        .filter_map(|b| {
            r.naval
                .runtime
                .ship(ShipId(b.ship))
                .filter(|s| s.status != ShipStatus::Sunk && r.alive.get(s.owner as usize) == Some(&true) && s.owner != b.owner)
                .map(|s| (b.owner, s.owner, b.ship))
        })
        .collect();
    for (old, owner, ship) in changed {
        let Ok(old_index) = m.repair_ship_fuel.binary_search_by_key(&(old, ship), NavalShipFuelBuffer::key) else {
            continue;
        };
        let Some(previous) = m.repair_ship_fuel.get(old_index).cloned() else {
            continue;
        };
        // Historical rows remain with the payer; only carried oil changes owner.
        if previous.stored_micro == 0 {
            continue;
        }
        let j = ensure_ship_fuel(m.repair_ship_fuel, CountryId(owner), ship);
        let Ok(i) = m.repair_ship_fuel.binary_search_by_key(&(old, ship), NavalShipFuelBuffer::key) else {
            continue;
        };
        let Some(b) = m.repair_ship_fuel.get(j) else {
            continue;
        };
        let amount = previous
            .stored_micro
            .min(u64::MAX - previous.transferred_out_micro)
            .min(u64::MAX - b.stored_micro)
            .min(u64::MAX - b.transferred_in_micro);
        if let Some(b) = m.repair_ship_fuel.get_mut(i) {
            b.stored_micro -= amount;
            b.transferred_out_micro += amount;
        }
        if let Some(b) = m.repair_ship_fuel.get_mut(j) {
            b.stored_micro += amount;
            b.transferred_in_micro += amount;
            b.capacity_micro = b.capacity_micro.max(previous.capacity_micro).max(b.stored_micro);
            b.last_refill_hour = b.last_refill_hour.max(previous.last_refill_hour);
            b.last_consume_hour = b.last_consume_hour.max(previous.last_consume_hour);
        }
    }
    m.repair_ship_fuel
        .iter()
        .filter(|b| b.stored_micro > 0)
        .filter_map(|b| {
            let s = r.naval.runtime.ship(ShipId(b.ship)).filter(|s| s.owner == b.owner && s.status != ShipStatus::Sunk)?;
            let runtime = s.fleet?;
            r.naval.fleets.iter().find(|(_, id)| **id == runtime).map(|(&id, _)| (s.id.0, id))
        })
        .collect()
}

/// Oil aboard a ship that sank, changed hands to a dead country or no longer exists is lost.
fn lose_stranded_fuel_in(m: &mut NavalFuelMut, r: &NavalRead) {
    for b in m.repair_ship_fuel.iter_mut() {
        let valid = r
            .naval
            .runtime
            .ship(ShipId(b.ship))
            .is_some_and(|s| s.owner == b.owner && s.status != ShipStatus::Sunk && r.alive.get(s.owner as usize) == Some(&true));
        if !valid {
            b.lost_micro += b.stored_micro;
            b.stored_micro = 0;
        }
    }
}

/// Requests join the same owner apportionment as ordinary unit stores.
/// Actual port position, access, route and local supply are all required.
pub fn repair_ship_fuel_requests(w: &mut World, host: &dyn NavalAirHost, reachable: &[bool]) -> Vec<(usize, u64)> {
    reconcile_repair_ship_fuel(w, host);
    // Tank size and refill read the ship, its port and the local supply, never the fuel ledgers,
    // so they are found before the ledgers change.
    let ships: Vec<_> = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.fleet.is_none() && w.alive.get(s.owner as usize) == Some(&true))
        .map(|s| (s.owner, s.id.0, host.naval_ship_base_fuel_hour(w, s)))
        .filter(|r| r.2 > 0.0)
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(owner, ship, base)| {
            let port = named_ship_physical_port(w, ship)
                .filter(|&p| naval_port_capacity(w, host, CountryId(owner), p) > 0 && reachable.get(p as usize) == Some(&true));
            let capacity = host.unit_fuel_micro(base * w.st.defines.supply_routing.unit_fuel_capacity_hours as f64);
            let refill = port.map_or(0, |p| {
                host.unit_fuel_micro(
                    base * w.st.defines.supply_routing.navy_max_fuel_flow_mult as f64 * host.supply_fuel_ratio(w, p as usize),
                )
            });
            (owner, ship, capacity, refill)
        })
        .collect();
    let (m, _) = crate::world_view::split_fuel(w);
    // Insert every row before returning indices; BTree runtime identity order
    // differs from our owner/ShipId ledger order.
    for &(owner, ship, _, _) in &ships {
        ensure_ship_fuel(m.repair_ship_fuel, CountryId(owner), ship);
    }
    let mut out = Vec::new();
    for (owner, ship, capacity, refill) in ships {
        let Ok(i) = m.repair_ship_fuel.binary_search_by_key(&(owner, ship), NavalShipFuelBuffer::key) else {
            continue;
        };
        if let Some(b) = m.repair_ship_fuel.get_mut(i) {
            b.capacity_micro = capacity.max(b.stored_micro);
            out.push((i, capacity.saturating_sub(b.stored_micro).min(refill).min(u64::MAX - b.transferred_micro)));
        }
    }
    out.sort_by_key(|&(i, _)| m.repair_ship_fuel.get(i).map(NavalShipFuelBuffer::key));
    out
}

fn repair_ship_fuel_values_valid(w: &World) -> bool {
    let now = w.day as u64 * 24 + 24;
    w.logistics.repair_ship_fuel.windows(2).all(|r| matches!(r, [a, b] if a.key() < b.key()))
        && w.logistics.repair_ship_fuel.iter().all(|r| {
            (r.owner as usize) < w.st.n_countries
                && r.stored_micro <= r.capacity_micro
                && r.last_refill_hour.is_none_or(|h| h < now)
                && r.last_consume_hour.is_none_or(|h| h < now)
                && (r.transferred_micro == 0 || r.last_refill_hour.is_some())
                && r.stored_micro as u128
                    + r.consumed_micro as u128
                    + r.lost_micro as u128
                    + r.transferred_out_micro as u128
                    + r.returned_micro as u128
                    == r.transferred_micro as u128 + r.transferred_in_micro as u128
        })
}

pub fn repair_ship_fuel_valid(w: &World) -> bool {
    repair_ship_fuel_values_valid(w)
        && w.logistics.repair_ship_fuel.iter().all(|b| {
            b.ship < w.naval.runtime.next_ship_id()
                && (b.stored_micro == 0
                    || w.naval.runtime.ship(ShipId(b.ship)).is_some_and(|s| {
                        s.owner == b.owner
                            && s.fleet.is_none()
                            && s.status != ShipStatus::Sunk
                            && w.alive.get(s.owner as usize) == Some(&true)
                    }))
        })
}

pub fn state_repair_ship_fuel(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.logistics.repair_ship_fuel);
    if !b.is_err() && !repair_ship_fuel_values_valid(w) {
        b.fail("invalid independent ship fuel ledger");
    }
}
