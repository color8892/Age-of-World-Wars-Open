//! Actual-base airport fuel stores and conservative national transfers (save v158).
//! A 24-hour mission scheduling buffer is an engine interpretation, not the
//! native army/unit FUEL_CAPACITY_DEFAULT_HOURS=96 rule.
use crate::NavalAirHost;
use crate::world_view::{AirportFuelMut, split_airport_fuel};
use aoww_logistics::fuel::{AirportFuelBuffer, debit_national, national_available};
use aoww_types::{CountryId, NONE, StateId};
use aoww_world::types::{AirMission, AirWing, AirWingType};
use aoww_world::{Bin, Flow, FlowReach, World, spread_flow};

const MICRO: u64 = 1_000_000;

fn apportion(total: u64, needs: &[u64]) -> Vec<u64> {
    if let [need] = needs {
        return vec![total.min(*need)];
    }
    let sum = needs.iter().fold(0u128, |s, &n| s + u128::from(n));
    if sum == 0 {
        return vec![0; needs.len()];
    }
    if u128::from(total) >= sum {
        return needs.to_vec();
    }
    let total = u128::from(total);
    let mut result: Vec<_> = needs.iter().map(|&n| aoww_types::cast::to_u64(total * u128::from(n) / sum)).collect();
    let mut left = total - result.iter().map(|&n| u128::from(n)).sum::<u128>();
    let mut order: Vec<_> = (0..needs.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(needs.get(i).map_or(0, |&n| total * u128::from(n) % sum)), i));
    for i in order {
        if left == 0 {
            break;
        }
        if let (Some(res), Some(&need)) = (result.get_mut(i), needs.get(i))
            && *res < need
        {
            *res += 1;
            left -= 1;
        }
    }
    result
}

pub fn micro(value: f64) -> u64 {
    aoww_types::cast::f64_to_u64((value.max(0.0) * MICRO as f64).round())
}

/// All carrier wings compete for the national pool. Land wings at one
/// actual province compete for that airport's store, including allied bases.
pub fn air_fuel_budget_key(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> (u16, Option<u32>) {
    (
        wing.owner,
        if air_fuel_uses_national_pool(w, host, wing) {
            None
        } else {
            crate::carrier_aircraft::aircraft_base_location(w, host, wing).map(|b| b.province)
        },
    )
}

pub fn airport_fuel_base_valid(w: &World, host: &dyn NavalAirHost, owner: CountryId, province: u32) -> bool {
    let p = province as usize;
    if owner.index() >= w.st.n_countries || p >= w.controller.len() || w.st.land.get(p).copied() != Some(true) {
        return false;
    }
    let Some(state) = w.st.state_for_province.get(p).copied().filter(|s| !s.is_none()).map(StateId::index) else {
        return false;
    };
    let Some(&holder) = w.controller.get(p) else {
        return false;
    };
    (holder == owner || holder != NONE && host.flies_from_host(w, owner, holder))
        && crate::air_navy::is_air_base_of(w, host, state, owner)
        && aoww_world::shared_reads::air_base_location_static(&w.st, state).is_some_and(|b| b.province == province)
}

pub fn airport_planned_fuel_micro(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> u64 {
    let a = crate::air_operations::air_mission_base_assessment(w, host, wing);
    if a.blocked.is_some() {
        return 0;
    }
    crate::air_training::air_mission_fuel(w, host, wing, a.sorties).map_or(0, micro)
}

pub fn airport_fuel_reach(w: &World, host: &dyn crate::NavalAirLogisticsHost) -> Vec<bool> {
    let seeds = host.supply_seeds(w);
    airport_fuel_reach_from(w, &seeds)
}

fn air_fuel_uses_national_pool(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> bool {
    crate::carrier_aircraft::carrier_air_wing_ship(w, wing.id).is_some()
        || crate::carrier_recovery::carrier_airborne_planes(w, host, wing.id) > 0
}

/// The reach map is a function of these seeds, `supply_drop` and `controller` only.
pub fn airport_fuel_reach_from(w: &World, seeds: &[(u32, Flow)]) -> Vec<bool> {
    let mut reachable = vec![false; w.controller.len()];
    let mut reach = FlowReach::default();
    for &(source, seed) in seeds {
        spread_flow(&w.st, &w.buildings.supply_drop, &w.controller, source, seed, &mut reach);
        for &(p, flow) in reach.iter() {
            if flow.value() > 0
                && let Some(slot) = reachable.get_mut(p as usize)
            {
                *slot = true;
            }
        }
    }
    reachable
}

pub fn air_fuel_available_micro(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> u64 {
    if crate::carrier_recovery::carrier_airborne_planes(w, host, wing.id) == 0
        && !crate::carrier_aircraft::aircraft_base_available(w, host, wing)
    {
        return 0;
    }
    if air_fuel_uses_national_pool(w, host, wing) {
        let owner_idx = usize::from(wing.owner);
        return national_available(
            w.pools.fuel.get(owner_idx).copied().unwrap_or(0),
            w.air.fuel_carry.get(owner_idx).copied().unwrap_or(0),
        );
    }
    let Some(base) = crate::carrier_aircraft::aircraft_base_location(w, host, wing) else {
        return 0;
    };
    if !airport_fuel_base_valid(w, host, CountryId(wing.owner), base.province) {
        return 0;
    }
    w.logistics
        .airport_fuel_buffers
        .binary_search_by_key(&(wing.owner, base.province), |r| (r.owner, r.province))
        .ok()
        .and_then(|i| w.logistics.airport_fuel_buffers.get(i))
        .map_or(0, |r| r.stored_micro)
}

pub fn consume_air_fuel_micro(w: &mut World, host: &dyn NavalAirHost, wing: &AirWing, wanted: u64) -> u64 {
    if crate::carrier_recovery::carrier_airborne_planes(w, host, wing.id) == 0
        && !crate::carrier_aircraft::aircraft_base_available(w, host, wing)
    {
        return 0;
    }
    if air_fuel_uses_national_pool(w, host, wing) {
        let owner_idx = usize::from(wing.owner);
        let (Some(fuel), Some(carry)) = (w.pools.fuel_mut(owner_idx), w.air.fuel_carry.get_mut(owner_idx)) else {
            return 0;
        };
        return debit_national(fuel, carry, wanted);
    }
    let Some(base) = crate::carrier_aircraft::aircraft_base_location(w, host, wing) else {
        return 0;
    };
    if !airport_fuel_base_valid(w, host, CountryId(wing.owner), base.province) {
        return 0;
    }
    let Ok(i) = w.logistics.airport_fuel_buffers.binary_search_by_key(&(wing.owner, base.province), |r| (r.owner, r.province)) else {
        return 0;
    };
    split_airport_fuel(w).0.consume(i, wanted)
}

impl AirportFuelMut<'_> {
    /// Burn up to `wanted` of row `i`'s stored fuel; the amount burned.
    pub fn consume(&mut self, i: usize, wanted: u64) -> u64 {
        let Some(r) = self.airport_fuel_buffers.get_mut(i) else {
            return 0;
        };
        let actual = wanted.min(r.stored_micro).min(u64::MAX - r.consumed_micro);
        r.stored_micro -= actual;
        r.consumed_micro += actual;
        actual
    }

    /// Row `i`'s stored fuel is lost with its airport.
    pub fn lose_stored(&mut self, i: usize) {
        if let Some(r) = self.airport_fuel_buffers.get_mut(i) {
            r.lost_micro = r.lost_micro.saturating_add(r.stored_micro);
            r.stored_micro = 0;
        }
    }

    /// The row of `owner`'s airport at `province`, added empty in sorted place if missing.
    pub fn row(&mut self, owner: CountryId, province: u32) -> usize {
        let owner = owner.raw();
        match self.airport_fuel_buffers.binary_search_by_key(&(owner, province), |r| (r.owner, r.province)) {
            Ok(i) => i,
            Err(i) => {
                self.airport_fuel_buffers.insert(i, AirportFuelBuffer { owner, province, ..Default::default() });
                i
            }
        }
    }

    /// Size row `i` for today's request. An inactive mission cannot retroactively discard stored fuel.
    pub fn set_capacity(&mut self, i: usize, wanted: u64) {
        if let Some(r) = self.airport_fuel_buffers.get_mut(i) {
            r.capacity_micro = wanted.max(r.stored_micro);
        }
    }

    /// Store `actual` fuel moved from the national pool into row `i` on `day`.
    pub fn refill(&mut self, i: usize, actual: u64, day: u32) {
        if let Some(r) = self.airport_fuel_buffers.get_mut(i) {
            r.stored_micro += actual;
            r.transferred_micro += actual;
            r.last_refill_day = Some(day);
        }
    }
}

/// Captured/destroyed airports lose stored fuel. Historical ledgers remain
/// for conservation and save validation; there is no national refund.
pub fn reconcile_airport_fuel_buffers(w: &mut World, host: &dyn NavalAirHost) {
    // Whether a base is valid does not read the fuel stores, so every loss is found first.
    let lost: Vec<usize> = (0..w.logistics.airport_fuel_buffers.len())
        .filter(|&i| {
            w.logistics
                .airport_fuel_buffers
                .get(i)
                .is_some_and(|r| r.stored_micro > 0 && !airport_fuel_base_valid(w, host, CountryId(r.owner), r.province))
        })
        .collect();
    let (mut stores, _) = split_airport_fuel(w);
    for i in lost {
        stores.lose_stored(i);
    }
}

/// Refill once per airport/day before flight budgets. Daily scheduling is
/// explicit: native maximum fuel flow scales the next 24h request by current
/// supply, and an actual capital/import route must reach the airport.
pub fn prepare_airport_fuel_buffers(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    prepare_airport_fuel_buffers_with_reach(w, host, hour, |w| airport_fuel_reach(w, host));
}

/// Plan from one unchanged world. The carrier reservation, base assessment,
/// eligible models, fuel and covert request all belong to the same wing.
/// Indexed chunks retain wing order. The caller combines the nonnegative
/// micro-units by budget key before any airport or national store is debited.
fn airport_fuel_requests(world: &World, host: &dyn NavalAirHost) -> Vec<((u16, Option<u32>), u64)> {
    #[derive(Clone, Copy)]
    enum Request {
        Ready((u16, Option<u32>), u64),
        Reserved(usize),
    }
    let plans = crate::air_operations::per_wing_with_cache(world, host, aoww_types::parallel::AIRPORT_FUEL_WINGS, |i, wing, cache| {
        if wing.wing_type == AirWingType::Transport {
            return None;
        }
        if crate::carrier_battle::reserved_in(world, wing.id, cache.reservations.as_deref()) {
            return Some(Request::Reserved(i));
        }
        if wing.mission == AirMission::None {
            return None;
        }
        let assessment = crate::air_operations::air_mission_base_assessment_cached(world, host, wing, cache);
        if assessment.blocked.is_some() {
            return None;
        }
        let fuel = crate::air_training::assessed_fuel(world, host, wing, &assessment, Some(cache))?;
        let key = air_fuel_budget_key(world, host, wing);
        if key.1.is_some_and(|p| {
            let valid = || airport_fuel_base_valid(world, host, CountryId(wing.owner), p);
            if !host.independent_modifier_reads() || host.cache_mode_bypassed() {
                return !valid();
            }
            !*cache.airport_valid.entry((wing.owner, p)).or_insert_with(valid)
        }) {
            return None;
        }
        let base = micro(fuel);
        Some(Request::Ready(key, base.saturating_add(host.covert_daily_fuel_request(world, wing.id, base))))
    });
    // A reserved wing has no airport store. Its share only affects an owner's
    // apportionment if at least one real airport can still be refilled today.
    let mut active = vec![false; world.st.n_countries];
    let mut requests = Vec::with_capacity(plans.len());
    for &plan in plans.iter().flatten() {
        if let Request::Ready(key, amount) = plan {
            requests.push((key, amount));
            if let (owner, Some(province)) = key
                && let Some(slot) = active.get_mut(owner as usize)
                && !*slot
            {
                let buffers = &world.logistics.airport_fuel_buffers;
                *slot = buffers
                    .binary_search_by_key(&(owner, province), |b| (b.owner, b.province))
                    .ok()
                    .and_then(|i| buffers.get(i))
                    .is_none_or(|b| b.last_refill_day != Some(world.day));
            }
        }
    }
    for plan in plans.into_iter().flatten() {
        if let Request::Reserved(i) = plan
            && let Some(wing) = world.air.wings.get(i)
            && active.get(wing.owner as usize) == Some(&true)
            && let Some(fuel) = crate::carrier_battle::reserved_daily_fuel_request(world, host, wing)
        {
            requests.push(((wing.owner, None), micro(fuel)));
        }
    }
    requests
}

/// `reach` is called at most once, on the first airport that still needs fuel today.
/// It always computes the real reach; there is no alternate routing formula.
pub fn prepare_airport_fuel_buffers_with_reach(
    world: &mut World,
    host: &dyn NavalAirHost,
    _hour: u64,
    mut reach: impl FnMut(&World) -> Vec<bool>,
) {
    reconcile_airport_fuel_buffers(world, host);
    // No sorties are launched here. This refresh supplies today's actual
    // rail/port state before step_air, which precedes the daily supply phase.
    let ground = host.hot_profile_named("airport ground refresh");
    host.refresh_airport_ground_supply(world);
    drop(ground);
    let mut reachable: Option<Vec<bool>> = None;
    let wings = host.hot_profile_named("airport fuel requests");
    let mut requests = airport_fuel_requests(world, host);
    drop(wings);
    requests.sort_unstable_by_key(|r| r.0);
    requests.dedup_by(|b, a| {
        if a.0 == b.0 {
            a.1 = a.1.saturating_add(b.1);
            true
        } else {
            false
        }
    });
    let (mut stores, _) = split_airport_fuel(world);
    for &((owner, province), wanted) in &requests {
        let Some(province) = province else {
            continue;
        };
        let i = stores.row(CountryId(owner), province);
        stores.set_capacity(i, wanted);
    }
    if !requests.is_empty() {
        let mut eligible = Vec::new();
        let mut needs = Vec::new();
        for group in requests.chunk_by(|a, b| a.0.0 == b.0.0) {
            let Some(&((owner, _), _)) = group.first() else {
                continue;
            };
            eligible.clear();
            needs.clear();
            let mut any_airport_unsettled = false;
            for &((_, province), wanted) in group {
                if let Some(p) = province {
                    let Ok(idx) = world.logistics.airport_fuel_buffers.binary_search_by_key(&(owner, p), |r| (r.owner, r.province)) else {
                        eligible.push(None);
                        needs.push(0);
                        continue;
                    };
                    let Some(r) = world.logistics.airport_fuel_buffers.get(idx) else {
                        eligible.push(None);
                        needs.push(0);
                        continue;
                    };
                    let need = if r.last_refill_day == Some(world.day) {
                        0
                    } else {
                        any_airport_unsettled = true;
                        if !reachable.get_or_insert_with(|| reach(world)).get(p as usize).copied().unwrap_or(false) {
                            0
                        } else {
                            let supply = f64::from(world.logistics.supply_ratio.get(p as usize).copied().unwrap_or(0)) / 1000.0;
                            let flow = (f64::from(world.st.defines.supply_routing.air_max_fuel_flow_mult) * supply).max(0.0);
                            let shortfall = wanted.saturating_sub(r.stored_micro);
                            shortfall.min(aoww_types::cast::f64_to_u64((wanted as f64 * flow).round())).min(u64::MAX - r.transferred_micro)
                        }
                    };
                    eligible.push(Some(idx));
                    needs.push(need);
                } else {
                    eligible.push(None);
                    needs.push(wanted);
                }
            }
            let owner_idx = usize::from(owner);
            let (Some(fuel), Some(carry)) = (world.pools.fuel_mut(owner_idx), world.air.fuel_carry.get_mut(owner_idx)) else {
                continue;
            };
            // The national debits do not read the airport stores, so they are paid first and stored after.
            let mut refills = Vec::new();
            if any_airport_unsettled {
                let shares = apportion(national_available(*fuel, *carry), &needs);
                for (opt_idx, share) in eligible.iter().zip(shares) {
                    let Some(idx) = *opt_idx else {
                        continue;
                    };
                    refills.push((idx, debit_national(fuel, carry, share)));
                }
            } else if *carry >= aoww_types::cast::to_u32(MICRO) {
                debit_national(fuel, carry, 0);
            }
            let (mut stores, read) = split_airport_fuel(world);
            for (idx, actual) in refills {
                stores.refill(idx, actual, read.day);
            }
        }
    }
}

pub fn state_airport_fuel(w: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.vec(split_airport_fuel(w).0.airport_fuel_buffers);
    if b.is_err() {
        return;
    }
    let mut previous = None;
    for r in &w.logistics.airport_fuel_buffers {
        let key = (r.owner, r.province);
        if previous.is_some_and(|old| old >= key)
            || usize::from(r.owner) >= w.st.n_countries
            || r.province as usize >= w.controller.len()
            || !w.st.land.get(r.province as usize).copied().unwrap_or(false)
            || !w
                .st
                .state_for_province
                .get(r.province as usize)
                .copied()
                .filter(|s| !s.is_none())
                .and_then(|s| aoww_world::shared_reads::air_base_location_static(&w.st, s.index()))
                .is_some_and(|b| b.province == r.province)
            || r.stored_micro > r.capacity_micro
            || r.last_refill_day.is_some_and(|d| d > w.day)
            || r.last_refill_day.is_none() && r.transferred_micro != 0
            || r.stored_micro.checked_add(r.consumed_micro).and_then(|n| n.checked_add(r.lost_micro)) != Some(r.transferred_micro)
            || r.stored_micro > 0 && !airport_fuel_base_valid(w, host, CountryId(r.owner), r.province)
        {
            b.fail("invalid airport fuel buffer or non-conserving ledger");
            return;
        }
        previous = Some(key);
    }
}
