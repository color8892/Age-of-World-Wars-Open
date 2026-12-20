//! Per-division fuel ratio table of the hourly land batch (split out of `hours_batch`).
use crate::LandHost;
use crate::unit_fuel::UnitFuelDayCache;
use aoww_world::World;

/// Immutable for a batch. Rows align with the current roster, including
/// gaps for dead divisions, so combat and movement can share one lookup.
pub fn land_division_fuel_ratios_cached(w: &World, host: &dyn LandHost, cache: &mut UnitFuelDayCache) -> Vec<Option<u16>> {
    cache.ratio_slots.resize(w.divisions.len(), usize::MAX);
    let fuel_end = w.logistics.unit_fuel_buffers.partition_point(|b| b.branch == 0);
    let fuel_buffers = w.logistics.unit_fuel_buffers.get(..fuel_end).unwrap_or(&w.logistics.unit_fuel_buffers);
    let threshold = f64::from(w.st.defines.supply_routing.fuel_penalty_start_ratio);
    let mut ratios: Vec<Option<u16>> = Vec::with_capacity(w.divisions.len());
    let mut pending = Vec::new();
    for (i, d) in w.divisions.iter().enumerate() {
        if d.strength <= 0 {
            ratios.push(None);
            continue;
        }
        let key = (d.owner.raw(), d.id);
        let hint = cache.ratio_slots.get(i).copied().unwrap_or(usize::MAX);
        let buffer = fuel_buffers.get(hint).filter(|b| (b.owner, b.id) == key).or_else(|| {
            let j = fuel_buffers.binary_search_by_key(&key, |b| (b.owner, b.id)).ok()?;
            if let Some(slot) = cache.ratio_slots.get_mut(i) {
                *slot = j;
            }
            fuel_buffers.get(j)
        });
        match buffer {
            Some(b) => {
                ratios.push(Some(if b.capacity_micro == 0 || threshold <= 0.0 {
                    1000
                } else {
                    aoww_types::cast::f64_to_u16(
                        (b.stored_micro as f64 / (b.capacity_micro as f64 * threshold) * 1000.0).round().clamp(0.0, 1000.0),
                    )
                }));
            }
            None => {
                ratios.push(None);
                pending.push(i);
            }
        }
    }
    let zero_fuel = crate::unit_fuel::requests::unbuffered_divisions_zero_fuel(w, host, cache, &pending);
    for (&i, zero) in pending.iter().zip(zero_fuel) {
        if let Some(slot) = ratios.get_mut(i) {
            *slot = Some(if zero { 1000 } else { 0 });
        }
    }
    ratios
}
