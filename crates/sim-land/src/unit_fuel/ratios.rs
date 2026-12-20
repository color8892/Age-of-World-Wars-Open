//! Fuel ratios and fuel state validation.
use super::base_fuel::{division_base_fuel_hour, division_base_fuel_hour_with_representatives, fleet_consumption};
use super::buffers::live_unit_owners;
use super::requests::division_base_fuel_hour_shared_with_mods;
use super::types::{naval_design_fuel_with, naval_design_fuel_with_memo};
use super::{
    CachedOwnerDivState, DIVISION_FUEL_CHUNK, DesignFuel, FuelRepresentatives, NavalDesignStampMemo, populate_owner_tables_for_division,
};
use crate::LandHost;
use crate::world_view::split_fuel;
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_save::Bin;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::{Division, Fleet};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn division_fuel_ratio(w: &World, host: &dyn LandHost, id: u32) -> u16 {
    let Some(d) = w.divisions.iter().find(|d| d.id == id) else {
        return 0;
    };
    if division_base_fuel_hour(w, host, d) <= 0.0 {
        return 1000;
    }
    unit_fuel_ratio(w, 0, d.owner, id)
}

pub fn division_fuel_ratios(w: &World, host: &dyn LandHost) -> Vec<(u32, u16)> {
    let need_catalog_models = !w.st.unit_data.sub_units.is_empty() && !w.st.equipment.is_empty();
    let mut owner_states = Vec::new();
    let mut design_index = None;
    if need_catalog_models {
        let n_countries = w.st.n_countries;
        let mut enabled_cache: Vec<Option<HashSet<&str>>> = vec![None; n_countries];
        let mut seen_templates = HashSet::new();
        for d in w.divisions.iter().filter(|d| d.strength > 0) {
            let key = (0, d.owner.raw(), d.id);
            if w.logistics.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, b.owner, b.id)).is_ok() {
                continue;
            }
            if owner_states.is_empty() {
                owner_states.resize_with(n_countries, CachedOwnerDivState::default);
            }
            let div_named_inv = w.equipment.named_inventory.divisions.get(&d.id);
            populate_owner_tables_for_division(
                w,
                host,
                d,
                div_named_inv,
                &mut seen_templates,
                &mut enabled_cache,
                &mut design_index,
                &mut owner_states,
            );
        }
    }
    let empty_designs = HashMap::new();
    let designs_ref = design_index.as_ref().unwrap_or(&empty_designs);
    let mut out: Vec<_> = if rayon::current_num_threads() == 1 || !aoww_types::parallel::UNIT_FUEL_CHUNKED_DIVISIONS.open(w.divisions.len())
    {
        division_fuel_ratio_batch_shared(w, host, &w.divisions, &owner_states, designs_ref)
    } else {
        use rayon::prelude::*;
        let chunks: Vec<Vec<(u32, u16)>> = w
            .divisions
            .par_chunks(DIVISION_FUEL_CHUNK)
            .map(|rows| division_fuel_ratio_batch_shared(w, host, rows, &owner_states, designs_ref))
            .collect();
        chunks.into_iter().flatten().collect()
    };
    out.sort_unstable();
    out
}

pub fn fleet_fuel_ratio(w: &World, host: &dyn LandHost, id: u32) -> u16 {
    naval_design_fuel_with(w, host, |designs| fleet_fuel_ratio_with(w, host, id, designs))
}

/// `fleet_fuel_ratio`, reading the design stamp through the pass's `stamp`.
pub fn fleet_fuel_ratio_memo(w: &World, host: &dyn LandHost, id: u32, stamp: &mut NavalDesignStampMemo) -> u16 {
    let Some(fleet) = stamp.fleet(w, id) else { return 0 };
    naval_design_fuel_with_memo(w, host, stamp, |designs| fleet_ref_fuel_ratio_with(w, host, fleet, designs))
}

pub fn fleet_fuel_ratio_with(w: &World, host: &dyn LandHost, id: u32, designs: &mut DesignFuel) -> u16 {
    let Some(f) = w.naval.fleet_registry.fleets.iter().find(|f| f.id == id) else {
        return 0;
    };
    fleet_ref_fuel_ratio_with(w, host, f, designs)
}

pub fn fleet_ref_fuel_ratio_with(w: &World, host: &dyn LandHost, f: &Fleet, designs: &mut DesignFuel) -> u16 {
    fleet_ratio(w, host, f, designs, None)
}

fn fleet_ratio(w: &World, host: &dyn LandHost, f: &Fleet, designs: &mut DesignFuel, shared: Option<&DesignFuel>) -> u16 {
    let ratio = unit_fuel_ratio(w, 1, CountryId(f.owner), f.id);
    if ratio == 1000 {
        return 1000;
    }
    if fleet_consumption(w, host, f, designs, shared, true) <= 0.0 {
        return 1000;
    }
    ratio
}

/// Mission readiness uses exactly the scalar ratio for nonempty fleets.
/// Take one design table for the pass. Each worker reads the shared hits,
/// records only its own misses and returns in fleet registry order.
pub fn fleet_mission_fuel_ratios(w: &World, host: &dyn LandHost, fleets: &[Fleet]) -> Vec<u16> {
    use rayon::prelude::*;
    let quote = |f: &Fleet, designs: &mut DesignFuel, shared: Option<&DesignFuel>| {
        if f.capitals == 0 && f.screens == 0 && f.submarines == 0 { 0 } else { fleet_ratio(w, host, f, designs, shared) }
    };
    let threads = rayon::current_num_threads().min(8);
    naval_design_fuel_with(w, host, |designs| {
        if !aoww_types::parallel::FLEET_FUEL_RATIO_FLEETS.open(fleets.len())
            || threads == 1
            || !host.independent_modifier_reads()
            || host.cache_mode_bypassed()
        {
            return fleets.iter().map(|f| quote(f, designs, None)).collect();
        }
        let shared = &*designs;
        let batches: Vec<_> = fleets
            .par_chunks(fleets.len().div_ceil(threads * 2).max(32))
            .map(|batch| {
                let mut fresh = DesignFuel::default();
                let values: Vec<_> = batch.iter().map(|f| quote(f, &mut fresh, Some(shared))).collect();
                (values, fresh)
            })
            .collect();
        let mut ratios = Vec::with_capacity(fleets.len());
        for (values, fresh) in batches {
            ratios.extend(values);
            designs.0.extend(fresh.0);
        }
        ratios
    })
}

pub fn state_unit_fuel(w: &mut World, host: &dyn LandHost, b: &mut Bin) {
    let (fuel, _) = split_fuel(w);
    b.vec(fuel.unit_fuel_buffers);
    b.item(fuel.unit_fuel_last_hour);
    if b.is_err() {
        return;
    }
    if !unit_fuel_values_valid(w) {
        b.fail("invalid unit fuel buffer or non-conserving ledger");
        return;
    }
    if b.writing() && !unit_fuel_valid(w, host) {
        b.fail("invalid unit fuel entity reference");
    }
}

pub fn unit_fuel_valid(w: &World, host: &dyn LandHost) -> bool {
    if !unit_fuel_values_valid(w) {
        return false;
    }
    let (divisions, fleets) = live_unit_owners(w, host);
    w.logistics.unit_fuel_buffers.iter().all(|r| {
        r.stored_micro == 0 || if r.branch == 0 { divisions.get(&r.id) == Some(&r.owner) } else { fleets.get(&r.id) == Some(&r.owner) }
    })
}

pub fn unit_fuel_ratio(w: &World, branch: u8, owner: CountryId, id: u32) -> u16 {
    let key = (branch, owner, id);
    let Some(b) = w
        .logistics
        .unit_fuel_buffers
        .binary_search_by_key(&key, |b| (b.branch, CountryId(b.owner), b.id))
        .ok()
        .and_then(|i| w.logistics.unit_fuel_buffers.get(i))
    else {
        return 0;
    };
    let threshold = f64::from(w.st.defines.supply_routing.fuel_penalty_start_ratio);
    if b.capacity_micro == 0 || threshold <= 0.0 {
        return 1000;
    }
    aoww_types::cast::f64_to_u16((b.stored_micro as f64 / (b.capacity_micro as f64 * threshold) * 1000.0).round().clamp(0.0, 1000.0))
}

pub fn division_fuel_ratio_batch(w: &World, host: &dyn LandHost, rows: &[Division]) -> Vec<(u32, u16)> {
    let mut models = HashMap::new();
    let mut enabled = BTreeMap::new();
    let mut representatives = FuelRepresentatives::new();
    rows.iter()
        .filter(|d| d.strength > 0)
        .map(|d| {
            let key = (0, d.owner, d.id);
            let known = w.logistics.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, CountryId(b.owner), b.id)).is_ok();
            (
                d.id,
                if known {
                    unit_fuel_ratio(w, 0, d.owner, d.id)
                } else if division_base_fuel_hour_with_representatives(w, host, d, &mut models, &mut enabled, Some(&mut representatives))
                    > 0.0
                {
                    0
                } else {
                    1000
                },
            )
        })
        .collect()
}

pub fn division_fuel_ratio_batch_shared(
    w: &World,
    host: &dyn LandHost,
    rows: &[Division],
    owner_states: &[CachedOwnerDivState],
    designs: &HashMap<u32, &EquipmentDesign>,
) -> Vec<(u32, u16)> {
    rows.iter()
        .filter(|d| d.strength > 0)
        .map(|d| {
            let key = (0, d.owner.raw(), d.id);
            let known = w.logistics.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, b.owner, b.id)).is_ok();
            (
                d.id,
                if known {
                    unit_fuel_ratio(w, 0, d.owner, d.id)
                } else if division_base_fuel_hour_shared_with_mods(w, host, d, owner_states, designs) > 0.0 {
                    0
                } else {
                    1000
                },
            )
        })
        .collect()
}

pub fn unit_fuel_values_valid(w: &World) -> bool {
    let mut previous = None;
    let now = w.day as u64 * 24 + 24;
    if w.logistics.unit_fuel_last_hour.is_some_and(|h| h >= now) {
        return false;
    }
    for r in &w.logistics.unit_fuel_buffers {
        let key = (r.branch, r.owner, r.id);
        if previous.is_some_and(|old| old >= key)
            || r.branch > 1
            || r.owner as usize >= w.st.n_countries
            || r.stored_micro > r.capacity_micro
            || r.last_refill_hour.is_some_and(|h| h >= now)
            || r.last_consume_hour.is_some_and(|h| h >= now)
            || r.last_refill_hour.is_none() && r.transferred_micro != 0
            || r.stored_micro as u128
                + r.consumed_micro as u128
                + r.lost_micro as u128
                + r.transferred_out_micro as u128
                + r.returned_micro as u128
                != r.transferred_micro as u128 + r.transferred_in_micro as u128
        {
            return false;
        }
        previous = Some(key);
    }
    true
}
