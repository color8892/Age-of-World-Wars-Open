//! Per-unit fuel requests, owner fuel states and the cached request build.
use super::activity::{division_fuel_activity_at_sea, division_fuel_activity_with_context};
use super::base_fuel::{division_base_fuel_hour_with_models, fleet_base_fuel_hour_with};
use super::buffers::supply_fuel_ratio;
use super::division;
use super::types::{naval_design_fuel_lock, unit_fuel_ensure_naval_designs, unit_fuel_ensure_world};
use super::{
    CachedDivisionFuel, CachedOwnerDivState, DIVISION_FUEL_CHUNK, FuelModelKey, FuelRepresentatives, Request, UnitFuelDayCache,
    build_cached_fleet_fuel, fleet_matches_cached, micro, populate_owner_tables_for_division, support_fuel_matches,
    world_named_designs_stamp,
};
use crate::LandHost;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_types::{CountryId, NONE};
use aoww_world::types::{Division, Fleet};
use aoww_world::{FULL, World};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The request pass and the later ratio pass share the exact same inputs.
/// Only the fuel *base* is reused. Reach, buffer contents and payments are live.
fn ratio_hit(
    cache: &UnitFuelDayCache,
    d: &Division,
    named: Option<&aoww_logistics::lots::AssignedEquipment>,
    deficit: Option<&aoww_logistics::lots::EquipmentDeficit>,
) -> Option<bool> {
    let base = cached_division_base(cache, d, named, deficit)?;
    // Positive anonymous bases below full strength require the full-strength probe.
    (named.is_some() || deficit.is_some() || base <= 0.0 || d.strength == FULL).then_some(base <= 0.0)
}

fn cached_division_base(
    cache: &UnitFuelDayCache,
    d: &Division,
    named: Option<&aoww_logistics::lots::AssignedEquipment>,
    deficit: Option<&aoww_logistics::lots::EquipmentDeficit>,
) -> Option<f64> {
    let cached = cache.div_bases.get(&d.id)?;
    let owner_epoch = cache.owner_states.get(d.owner.index())?.epoch;
    (cached.owner == d.owner
        && cached.template_id == d.template_id
        && cached.kind == d.kind as u8
        && cached.strength == d.strength
        && cached.owner_epoch == owner_epoch
        && cached.deficit.as_ref() == deficit
        && cached.named_lots.as_ref() == named.map(|a| &a.lots.0))
    .then_some(cached.base)
}

/// For the divisions `pending` (indices into `w.divisions`, none with a fuel buffer yet):
/// whether the zero-fuel rule of `land_division_fuel_ratios` holds.
pub fn unbuffered_divisions_zero_fuel(w: &World, host: &dyn LandHost, cache: &mut UnitFuelDayCache, pending: &[usize]) -> Vec<bool> {
    if pending.is_empty() {
        return Vec::new();
    }
    unit_fuel_ensure_world(cache, w);
    let n_countries = w.st.n_countries;
    let mut active_owners = vec![false; n_countries];
    for &i in pending {
        if let Some(d) = w.divisions.get(i)
            && let Some(slot) = active_owners.get_mut(d.owner.index())
        {
            *slot = true;
        }
    }
    refresh_owner_fuel_states(w, cache, &active_owners);
    let need_catalog_models = !w.st.unit_data.sub_units.is_empty() && !w.st.equipment.is_empty();
    let mut design_index: Option<HashMap<u32, &EquipmentDesign>> = None;
    // Probe immutable entries in parallel, then resolve misses in division
    // order. Owner epochs are fixed by refresh_owner_fuel_states above.
    let parallel = aoww_types::parallel::UNIT_FUEL_PENDING.open(pending.len()) && rayon::current_num_threads() > 1;
    let mut hits = vec![None; pending.len()];
    if parallel {
        use rayon::prelude::*;
        hits.par_iter_mut().with_min_len(256).zip(pending.par_iter()).for_each(|(hit, &i)| {
            let Some(d) = w.divisions.get(i) else { return };
            let named = w.equipment.named_inventory.divisions.get(&d.id);
            let deficit = w.equipment.equipment_deficits.get(&d.id);
            *hit = ratio_hit(cache, d, named, deficit);
        });
    }
    let mut enabled_cache: Vec<Option<HashSet<&str>>> = vec![None; n_countries];
    let mut seen_templates = HashSet::<(u16, u8)>::new();
    for (&i, hit) in pending.iter().zip(&mut hits) {
        if hit.is_some() {
            continue;
        }
        let Some(d) = w.divisions.get(i) else { continue };
        let named = w.equipment.named_inventory.divisions.get(&d.id);
        if !parallel {
            *hit = ratio_hit(cache, d, named, w.equipment.equipment_deficits.get(&d.id));
            if hit.is_some() {
                continue;
            }
        }
        if need_catalog_models {
            populate_owner_tables_for_division(
                w,
                host,
                d,
                named,
                &mut seen_templates,
                &mut enabled_cache,
                &mut design_index,
                &mut cache.owner_states,
            );
        }
    }
    let empty_designs = HashMap::new();
    let designs_ref = design_index.as_ref().unwrap_or(&empty_designs);
    let owner_states = &cache.owner_states;
    let memo = &mut cache.ratio_bases;
    let mut memo_base = |d: &Division| -> f64 {
        let key = (d.owner.raw(), d.template_id, d.kind as u8, d.strength);
        let epoch = owner_states.get(d.owner.index()).map_or(0, |s| s.epoch);
        if let Some(&(e, base)) = memo.get(&key)
            && e == epoch
        {
            return base;
        }
        let base = division_base_fuel_hour_shared_with_mods(w, host, d, owner_states, designs_ref);
        memo.insert(key, (epoch, base));
        base
    };
    pending
        .iter()
        .zip(hits)
        .map(|(&i, hit)| {
            if let Some(zero) = hit {
                return zero;
            }
            let Some(d) = w.divisions.get(i) else { return false };
            if w.equipment.named_inventory.divisions.contains_key(&d.id) || w.equipment.equipment_deficits.contains_key(&d.id) {
                division_base_fuel_hour_shared_with_mods(w, host, d, owner_states, designs_ref) <= 0.0
            } else {
                let mut probe = *d;
                probe.strength = FULL;
                memo_base(&probe) <= 0.0 || memo_base(d) <= 0.0
            }
        })
        .collect()
}

pub fn division_base_fuel_hour_shared_with_mods(
    w: &World,
    host: &dyn LandHost,
    d: &Division,
    owner_states: &[CachedOwnerDivState],
    designs: &HashMap<u32, &EquipmentDesign>,
) -> f64 {
    let fuel = division::division_base_fuel_hour_shared(w, host, d, owner_states, designs);
    match w.countries.country_mods.get(d.owner.index()) {
        Some(m) if m.army_fuel_consumption != 0.0 => fuel * (1.0 + f64::from(m.army_fuel_consumption)).max(0.0),
        _ => fuel,
    }
}

pub fn division_fuel_request<'a>(
    w: &'a World,
    host: &dyn LandHost,
    d: &Division,
    reachable: &[bool],
    at_sea: &BTreeSet<u32>,
    models: &mut HashMap<FuelModelKey<'a>, f64>,
    enabled: &mut BTreeMap<u16, HashSet<&'a str>>,
    representatives: &mut FuelRepresentatives<'a>,
    base_memo: &mut HashMap<(u16, u8, u8, i32), f64>,
) -> Option<Request> {
    if !(d.strength > 0 && w.alive.get(d.owner.index()).copied().unwrap_or(false) && !host.division_in_airborne_transit(w, d.id)) {
        return None;
    }
    let rules = &w.st.defines.supply_routing;
    let can_memo = !w.equipment.equipment_deficits.contains_key(&d.id) && !w.equipment.named_inventory.divisions.contains_key(&d.id);
    let base = if can_memo {
        let memo_key = (d.owner.raw(), d.template_id, d.kind as u8, d.strength);
        if let Some(&cached) = base_memo.get(&memo_key) {
            cached
        } else {
            let computed = division_base_fuel_hour_with_models(w, host, d, models, enabled, Some(representatives));
            base_memo.insert(memo_key, computed);
            computed
        }
    } else {
        division_base_fuel_hour_with_models(w, host, d, models, enabled, Some(representatives))
    };
    if base <= 0.0 {
        return None;
    }
    let holder = w.controller.get(d.loc as usize).copied().unwrap_or(CountryId(NONE));
    let sailing = at_sea.contains(&d.id);
    let route = !sailing
        && (holder == d.owner || holder != NONE && host.is_ally(w, holder, d.owner))
        && reachable.get(d.loc as usize).copied().unwrap_or(false);
    Some(Request {
        key: (0, d.owner.raw(), d.id),
        capacity: micro(
            base * rules.unit_fuel_capacity_hours as f64
                * (1.0 + w.countries.country_mods.get(d.owner.index()).map_or(0.0, |m| f64::from(m.army_fuel_capacity))).max(0.0),
        ),
        refill: if route { micro(base * rules.army_max_fuel_flow_mult as f64 * supply_fuel_ratio(w, d.loc as usize)) } else { 0 },
        consume: micro(base * division_fuel_activity_at_sea(w, host, d, sailing)),
    })
}

pub fn division_fuel_request_batch(
    w: &World,
    host: &dyn LandHost,
    divisions: &[Division],
    reachable: &[bool],
    at_sea: &BTreeSet<u32>,
) -> Vec<Request> {
    let mut models = HashMap::new();
    let mut enabled = BTreeMap::new();
    let mut representatives = FuelRepresentatives::new();
    let mut base_memo = HashMap::new();
    let mut requests = Vec::new();
    for d in divisions {
        if let Some(request) =
            division_fuel_request(w, host, d, reachable, at_sea, &mut models, &mut enabled, &mut representatives, &mut base_memo)
        {
            requests.push(request);
        }
    }
    requests
}

pub fn division_fuel_requests(w: &World, host: &dyn LandHost, reachable: &[bool], at_sea: &BTreeSet<u32>, parallel: bool) -> Vec<Request> {
    division_fuel_requests_cached(w, host, reachable, at_sea, parallel, &mut UnitFuelDayCache::default())
}

pub fn refresh_owner_fuel_states(w: &World, cache: &mut UnitFuelDayCache, active_owners: &[bool]) {
    let n_countries = w.st.n_countries;
    let stamp = world_named_designs_stamp(w);
    let mut licenses_by_owner = vec![Vec::<String>::new(); n_countries];
    for l in &w.commerce.equipment_market.licenses {
        if let Some(slot) = licenses_by_owner.get_mut(l.licensee as usize)
            && active_owners.get(l.licensee as usize).copied().unwrap_or(false)
        {
            slot.push(l.equipment.clone());
        }
    }
    let mut rewards_by_owner = vec![Vec::<(u64, String, Option<u64>)>::new(); n_countries];
    for r in &w.countries.equipment_rewards {
        if !r.retired
            && r.instant
            && let Some(slot) = rewards_by_owner.get_mut(r.country as usize)
            && active_owners.get(r.country as usize).copied().unwrap_or(false)
        {
            slot.push((r.id, r.selector.clone(), r.bonus.get("fuel_consumption").map(|v| v.to_bits())));
        }
    }
    for (c, &active) in active_owners.iter().enumerate() {
        if !active {
            continue;
        }
        let Some(state) = cache.owner_states.get_mut(c) else {
            continue;
        };
        let army_fuel_bits = w.countries.country_mods.get(c).map_or(0, |m| m.army_fuel_consumption.to_bits());
        let cur_researched = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
        let cur_templates = w.training_state.templates.get(c).map_or(&[][..], Vec::as_slice);
        let cur_support = w.countries.template_combat.get(c);
        let cur_licenses = licenses_by_owner.get(c).map_or(&[][..], Vec::as_slice);
        let cur_rewards = rewards_by_owner.get(c).map_or(&[][..], Vec::as_slice);
        let changed = !state.initialized
            || state.named_stamp != stamp
            || state.army_fuel_consumption_bits != army_fuel_bits
            || state.researched.as_slice() != cur_researched
            || state.licenses.as_slice() != cur_licenses
            || state.templates.as_slice() != cur_templates
            || !support_fuel_matches(&state.support_fuel_bits, cur_support)
            || state.rewards.as_slice() != cur_rewards;
        if changed {
            state.epoch += 1;
            state.initialized = true;
            state.named_stamp = stamp;
            state.army_fuel_consumption_bits = army_fuel_bits;
            state.researched.clear();
            state.researched.extend_from_slice(cur_researched);
            state.licenses = licenses_by_owner.get_mut(c).map(std::mem::take).unwrap_or_default();
            state.templates.clear();
            state.templates.extend_from_slice(cur_templates);
            state.support_fuel_bits.clear();
            if let Some(tc) = cur_support {
                state.support_fuel_bits.extend(tc.iter().map(|entry| entry.map(|x| x.support.fuel.to_bits())));
            }
            state.rewards = rewards_by_owner.get_mut(c).map(std::mem::take).unwrap_or_default();
            state.representatives.clear();
            state.anon_models.clear();
            state.named_models.clear();
        }
    }
}

pub fn division_fuel_requests_cached(
    world: &World,
    host: &dyn LandHost,
    reachable: &[bool],
    at_sea: &BTreeSet<u32>,
    parallel: bool,
    cache: &mut UnitFuelDayCache,
) -> Vec<Request> {
    unit_fuel_ensure_world(cache, world);
    let airborne_divs: HashSet<u32> = if world.air.airborne_runtime.flights.is_empty() {
        HashSet::new()
    } else {
        world
            .air
            .airborne_runtime
            .flights
            .iter()
            .filter(|f| !f.arrived && f.wings.iter().any(|w| w.phase != 3))
            .map(|f| f.division)
            .collect()
    };
    let exercising_armies: HashSet<(u16, u16)> =
        world.army_command.armies.iter().filter(|a| a.exercising).map(|a| (a.owner, aoww_types::cast::to_u16(a.id))).collect();

    let n_countries = world.st.n_countries;
    let mut active_owners = vec![false; n_countries];
    let mut any_active = false;
    for d in &world.divisions {
        if d.strength > 0
            && world.alive.get(d.owner.index()).copied().unwrap_or(false)
            && !airborne_divs.contains(&d.id)
            && let Some(slot) = active_owners.get_mut(d.owner.index())
        {
            *slot = true;
            any_active = true;
        }
    }
    if !any_active {
        return Vec::new();
    }

    refresh_owner_fuel_states(world, cache, &active_owners);

    let need_catalog_models = !world.st.unit_data.sub_units.is_empty() && !world.st.equipment.is_empty();
    let mut design_index: Option<HashMap<u32, &EquipmentDesign>> = None;
    let mut enabled_cache: Vec<Option<HashSet<&str>>> = vec![None; n_countries];
    let mut seen_templates = HashSet::<(u16, u8)>::new();
    let mut hit_bases = vec![None; world.divisions.len()];

    // Query the immutable snapshot in parallel. Only misses touch lazy
    // owner tables and they are resolved below in original roster order.
    let probe = |d: &Division| {
        if d.strength <= 0 || !world.alive.get(d.owner.index()).copied().unwrap_or(false) || airborne_divs.contains(&d.id) {
            return Some(0.0);
        }
        cached_division_base(cache, d, world.equipment.named_inventory.divisions.get(&d.id), world.equipment.equipment_deficits.get(&d.id))
    };
    if parallel && aoww_types::parallel::UNIT_FUEL_DIVISIONS.open(world.divisions.len()) && rayon::current_num_threads() > 1 {
        use rayon::prelude::*;
        world.divisions.par_iter().zip(hit_bases.par_iter_mut()).with_min_len(256).for_each(|(d, hit)| *hit = probe(d));
    } else {
        for (d, hit) in world.divisions.iter().zip(&mut hit_bases) {
            *hit = probe(d);
        }
    }

    if need_catalog_models {
        for (d, hit) in world.divisions.iter().zip(&hit_bases) {
            if hit.is_some() {
                continue;
            }
            let div_named_inv = world.equipment.named_inventory.divisions.get(&d.id);
            populate_owner_tables_for_division(
                world,
                host,
                d,
                div_named_inv,
                &mut seen_templates,
                &mut enabled_cache,
                &mut design_index,
                &mut cache.owner_states,
            );
        }
    }
    let empty_designs = HashMap::new();
    let designs_ref = design_index.as_ref().unwrap_or(&empty_designs);
    let owner_states = &cache.owner_states;
    let rules = &world.st.defines.supply_routing;

    let eval_chunk_into = |rows: &[Division],
                           hits: &[Option<f64>],
                           base_memo: &mut HashMap<(u16, u8, u8, i32), f64>,
                           requests: &mut Vec<Request>,
                           new_entries: &mut Vec<(u32, CachedDivisionFuel)>| {
        for (d, &hit) in rows.iter().zip(hits) {
            let base = if let Some(b) = hit {
                b
            } else {
                let div_named_inv = world.equipment.named_inventory.divisions.get(&d.id);
                let deficit = world.equipment.equipment_deficits.get(&d.id);
                let can_memo = deficit.is_none() && div_named_inv.is_none();
                let computed = if can_memo {
                    let memo_key = (d.owner.raw(), d.template_id, d.kind as u8, d.strength);
                    if let Some(&cached) = base_memo.get(&memo_key) {
                        cached
                    } else {
                        let val = division_base_fuel_hour_shared_with_mods(world, host, d, owner_states, designs_ref);
                        base_memo.insert(memo_key, val);
                        val
                    }
                } else {
                    division_base_fuel_hour_shared_with_mods(world, host, d, owner_states, designs_ref)
                };
                new_entries.push((
                    d.id,
                    CachedDivisionFuel {
                        owner: d.owner.raw(),
                        template_id: d.template_id,
                        kind: d.kind as u8,
                        strength: d.strength,
                        owner_epoch: owner_states.get(d.owner.index()).map_or(0, |s| s.epoch),
                        named_lots: div_named_inv.map(|a| a.lots.0.clone()),
                        deficit: deficit.cloned(),
                        base: computed,
                    },
                ));
                computed
            };
            if base <= 0.0 {
                continue;
            }
            let holder = world.controller.get(d.loc as usize).copied().unwrap_or(CountryId(NONE));
            let sailing = at_sea.contains(&d.id);
            let route = !sailing
                && (holder == d.owner || holder != NONE && host.is_ally(world, holder, d.owner))
                && reachable.get(d.loc as usize).copied().unwrap_or(false);
            requests.push(Request {
                key: (0, d.owner.raw(), d.id),
                capacity: micro(
                    base * rules.unit_fuel_capacity_hours as f64
                        * (1.0 + world.countries.country_mods.get(d.owner.index()).map_or(0.0, |m| f64::from(m.army_fuel_capacity)))
                            .max(0.0),
                ),
                refill: if route {
                    micro(base * rules.army_max_fuel_flow_mult as f64 * supply_fuel_ratio(world, d.loc as usize))
                } else {
                    0
                },
                consume: micro(base * division_fuel_activity_with_context(world, d, sailing, false, Some(&exercising_armies))),
            });
        }
    };

    let (requests, new_entries) =
        if !parallel || rayon::current_num_threads() == 1 || !aoww_types::parallel::UNIT_FUEL_CHUNKED_DIVISIONS.open(world.divisions.len())
        {
            let mut base_memo = HashMap::new();
            let mut requests = Vec::new();
            let mut new_entries = Vec::new();
            eval_chunk_into(&world.divisions, &hit_bases, &mut base_memo, &mut requests, &mut new_entries);
            (requests, new_entries)
        } else {
            use rayon::prelude::*;
            let (_, all_req, all_new) = world
                .divisions
                .par_chunks(DIVISION_FUEL_CHUNK)
                .zip(hit_bases.par_chunks(DIVISION_FUEL_CHUNK))
                .fold(
                    || (HashMap::new(), Vec::new(), Vec::new()),
                    |(mut base_memo, mut reqs, mut news), (rows, hits)| {
                        eval_chunk_into(rows, hits, &mut base_memo, &mut reqs, &mut news);
                        (base_memo, reqs, news)
                    },
                )
                .reduce(
                    || (HashMap::new(), Vec::new(), Vec::new()),
                    |(memo_a, mut req_a, mut new_a), (_, req_b, new_b)| {
                        req_a.extend(req_b);
                        new_a.extend(new_b);
                        (memo_a, req_a, new_a)
                    },
                );
            (all_req, all_new)
        };
    for (id, entry) in new_entries {
        cache.div_bases.insert(id, entry);
    }
    if cache.div_bases.len() > world.divisions.len().saturating_mul(2).saturating_add(64) {
        let live: HashSet<u32> = world.divisions.iter().map(|d| d.id).collect();
        cache.div_bases.retain(|id, _| live.contains(id));
    }
    requests
}

pub fn unit_fuel_requests(w: &World, host: &dyn LandHost, navy_only: bool, reachable: &[bool]) -> Vec<Request> {
    unit_fuel_requests_mode(w, host, navy_only, reachable, true)
}

pub fn unit_fuel_requests_mode(w: &World, host: &dyn LandHost, navy_only: bool, reachable: &[bool], parallel: bool) -> Vec<Request> {
    unit_fuel_requests_with_ports_mode(
        w,
        host,
        navy_only,
        reachable,
        parallel,
        |f| host.fleet_task_force_physical_port(w, f),
        None,
        &mut UnitFuelDayCache::default(),
    )
}

pub fn unit_fuel_requests_with_ports(
    w: &World,
    host: &dyn LandHost,
    navy_only: bool,
    reachable: &[bool],
    physical_port: impl Fn(&Fleet) -> Option<u32> + Sync,
) -> Vec<Request> {
    unit_fuel_requests_with_ports_mode(w, host, navy_only, reachable, true, physical_port, None, &mut UnitFuelDayCache::default())
}

pub fn unit_fuel_requests_with_ports_mode(
    w: &World,
    host: &dyn LandHost,
    navy_only: bool,
    reachable: &[bool],
    parallel: bool,
    physical_port: impl Fn(&Fleet) -> Option<u32> + Sync,
    skip_fleet_refilled_at_or_after: Option<u64>,
    cache: &mut UnitFuelDayCache,
) -> Vec<Request> {
    unit_fuel_ensure_naval_designs(cache, w);
    let rules = &w.st.defines.supply_routing;
    let at_sea: BTreeSet<_> = if navy_only { BTreeSet::new() } else { w.logistics.transit.sailings.iter().map(|s| s.division).collect() };
    let divisions = |cache: &mut UnitFuelDayCache| {
        let _hot = host.hot_profile_unit_fuel("FuelDivisions");
        if navy_only { Vec::new() } else { division_fuel_requests_cached(w, host, reachable, &at_sea, parallel, cache) }
    };
    let fleets = &w.naval.fleet_registry.fleets;
    let project = |f: &Fleet, base: f64| {
        if base <= 0.0 {
            return None;
        }
        let port = physical_port(f);
        let refill = match port.map(|p| p as usize) {
            Some(p)
                if host.naval_port_capacity(w, CountryId(f.owner), aoww_types::cast::to_u32(p)) > 0
                    && reachable.get(p).copied().unwrap_or(false) =>
            {
                micro(base * rules.navy_max_fuel_flow_mult as f64 * supply_fuel_ratio(w, p))
            }
            _ => 0,
        };
        Some(Request { key: (1, f.owner, f.id), capacity: micro(base * rules.unit_fuel_capacity_hours as f64), refill, consume: 0 })
    };
    enum Probe {
        Skip,
        Hit(Request),
        Miss,
    }
    // Probe the immutable day cache and read live port positions on workers.
    // Keep design misses in registry order, without holding a lock across Rayon.
    let probe = |f: &Fleet, bases: &HashMap<u32, super::types::CachedFleetFuel>| {
        if w.alive.get(f.owner as usize) != Some(&true) {
            return Probe::Skip;
        }
        if skip_fleet_refilled_at_or_after.is_some_and(|hour| {
            w.logistics
                .unit_fuel_buffers
                .binary_search_by_key(&(1, f.owner, f.id), |b| (b.branch, b.owner, b.id))
                .ok()
                .is_some_and(|i| w.logistics.unit_fuel_buffers.get(i).and_then(|b| b.last_refill_hour).is_some_and(|old| old >= hour))
        }) {
            return Probe::Skip;
        }
        match bases.get(&f.id) {
            Some(row) if fleet_matches_cached(w, f, row) => project(f, row.base).map_or(Probe::Skip, Probe::Hit),
            _ => Probe::Miss,
        }
    };
    // Validate both cache generations before splitting the fleet table
    // from the division memo. Only read hits here. Design resolution can
    // lock the shared design table and must stay outside the worker join.
    let overlap = !navy_only
        && aoww_types::parallel::UNIT_FUEL_OVERLAP_DIVISIONS.open(w.divisions.len())
        && aoww_types::parallel::UNIT_FUEL_OVERLAP_FLEETS.open(fleets.len());
    let parallel_fleets = parallel
        && (overlap || aoww_types::parallel::UNIT_FUEL_FLEETS.open(fleets.len()))
        && (2..=8).contains(&rayon::current_num_threads())
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed();
    let fleet_rows = |bases: &HashMap<u32, super::types::CachedFleetFuel>| {
        use rayon::prelude::*;
        let _hot = host.hot_profile_unit_fuel("FuelFleets");
        fleets.par_iter().with_min_len(32).map(|f| probe(f, bases)).collect::<Vec<_>>()
    };
    let (mut requests, rows) = if parallel_fleets && overlap && !cache.fleet_bases.is_empty() {
        let bases = std::mem::take(&mut cache.fleet_bases);
        let (land, sea) = rayon::join(|| divisions(cache), || fleet_rows(&bases));
        cache.fleet_bases = bases;
        (land, Some(sea))
    } else {
        let land = divisions(cache);
        let sea = (parallel_fleets && aoww_types::parallel::UNIT_FUEL_FLEETS.open(fleets.len())).then(|| fleet_rows(&cache.fleet_bases));
        (land, sea)
    };
    let _fleets_hot = host.hot_profile_unit_fuel("FuelFleets");
    let design_handle = w.naval.naval_design_fuel.handle();
    let mut design_fuel = None;
    let mut append = |f: &Fleet, result, cache: &mut UnitFuelDayCache| match result {
        Probe::Skip => {}
        Probe::Hit(row) => requests.push(row),
        Probe::Miss => {
            let designs = design_fuel.get_or_insert_with(|| naval_design_fuel_lock(&design_handle, w, host));
            let base = fleet_base_fuel_hour_with(w, host, f, designs.designs());
            cache.fleet_bases.insert(f.id, build_cached_fleet_fuel(w, f, base));
            requests.extend(project(f, base));
        }
    };
    if let Some(rows) = rows {
        for (f, row) in fleets.iter().zip(rows) {
            append(f, row, cache);
        }
    } else {
        for f in fleets {
            let row = probe(f, &cache.fleet_bases);
            append(f, row, cache);
        }
    }
    drop(design_fuel);
    if parallel && aoww_types::parallel::UNIT_FUEL_REQUESTS.open(requests.len()) && rayon::current_num_threads() > 1 {
        use rayon::prelude::*;
        requests.par_sort_by_key(|r| r.key);
    } else {
        requests.sort_by_key(|r| r.key);
    }
    requests
}
