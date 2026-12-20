#[cfg(feature = "test-support")]
use super::super::AirWingType;
#[cfg(feature = "test-support")]
use super::super::air_operations;
use super::super::{Fleet, World};
#[cfg(feature = "test-support")]
use crate::sim::air_operations::air_zone_coverage;
use crate::sim::naval_support::resolve_naval_support_fit;

/// Whether some province of sea zone `zone` lies within the fleet's range
/// of its home port (the map wraps sideways).
pub fn sea_zone_in_range(w: &World, fleet: &Fleet, zone: u16) -> bool {
    sea_zone_reached(w, fleet, zone, &mut None)
}

/// [`sea_zone_in_range`] for a caller testing several zones of one fleet: `range`
/// keeps its [`naval_range_px`] while the `World` is unchanged.
pub(crate) fn sea_zone_reached(w: &World, fleet: &Fleet, zone: u16, range: &mut Option<f32>) -> bool {
    sea_zone_reached_in(w, fleet, w.st.prov_sea_zone.provinces(zone), range)
}

/// `sea_zone_reached` for a caller that already holds the provinces of the zone.
pub(crate) fn sea_zone_reached_in(w: &World, fleet: &Fleet, zone_provinces: &[usize], range: &mut Option<f32>) -> bool {
    sea_zone_reached_among(w, fleet, zone_provinces.iter().copied(), range)
}

fn sea_zone_reached_among(w: &World, fleet: &Fleet, provinces: impl Iterator<Item = usize>, range: &mut Option<f32>) -> bool {
    let map = &w.st.map;
    let Some(&(bx, by)) = map.centroid.get(fleet.base_prov as usize) else { return true };
    let range = *range.get_or_insert_with(|| naval_range_px(w, fleet));
    let width = map.width as f32;
    let mut provinces = provinces;
    provinces.any(|p| {
        let Some(&(x, y)) = map.centroid.get(p) else {
            return false;
        };
        let dx = (x - bx).abs();
        let dx = dx.min(width - dx);
        (dx * dx + (y - by) * (y - by)).sqrt() <= range
    })
}

/// How far a wing type flies from its base, in map pixels: the 1936
/// airframe ranges (`fighter_equipment_1` 700 km; the four-engine bomber's
/// first variant 1000 km, and the small-plane figure for CAS) scaled with
/// the game's kilometre-to-pixel factor `NAVAL_RANGE_TO_INGAME_DISTANCE`.
#[cfg(feature = "test-support")]
pub fn air_range_px(w: &World, wing_type: AirWingType) -> f32 {
    air_operations::range_px(&w.st, wing_type)
}

/// Whether some province of air region `zone` lies within the range of a
/// wing of `wing_type` based in `base_state` (the map wraps sideways).
#[cfg(feature = "test-support")]
pub(crate) fn air_zone_in_range(w: &World, wing_type: AirWingType, base_state: u16, zone: u16) -> bool {
    air_zone_coverage(w, wing_type, base_state, zone) > 0.0
}

/// How far a task force sails from its home port, in map pixels: the
/// shortest range among its ship classes (`NAVY_USE_HOME_BASE_FOR_RANGE`),
/// each the 1922 hull's `naval_range` (the design a fleet starts with),
/// scaled by `NAVAL_RANGE_TO_INGAME_DISTANCE`. Engine modules and refits
/// that would lengthen it are not modelled.
pub(crate) fn naval_range_px(w: &World, fleet: &Fleet) -> f32 {
    let mut units = f32::MAX;
    if fleet.capitals > 0 {
        units = units.min(NAVAL_RANGE_CAPITAL);
    }
    if fleet.screens > 0 {
        units = units.min(NAVAL_RANGE_SCREEN);
    }
    if fleet.submarines > 0 {
        units = units.min(NAVAL_RANGE_SUBMARINE);
    }
    if units == f32::MAX {
        units = NAVAL_RANGE_SCREEN;
    }
    if let Some(&runtime) = w.naval.fleets.get(&fleet.id) {
        let mut support_range = f32::MAX;
        let mut bonus: Option<f32> = None;
        let mut support_cache = None;
        for s in w
            .naval
            .runtime
            .fleet_active_ships(runtime)
            .filter(|s| s.owner == fleet.owner && s.status == crate::naval_ship_runtime::ShipStatus::Available)
        {
            if w.st.naval_catalog.classes.get(&s.class).is_some_and(|c| c.categories.iter().any(|v| v == "support_ship")) {
                if let Ok(design) = resolve_naval_support_fit(w, s) {
                    support_range = support_range.min(design.stats.naval_range);
                }
            } else {
                // One support cache for the task force: World is not mutated here.
                let value = aoww_types::cast::f64_to_f32(
                    support_cache
                        .get_or_insert_with(|| crate::sim::naval_support::NavalSupportBatchCache::new(w))
                        .ship_id_effects_after(w, s.id.0, None)
                        .range,
                );
                bonus = Some(bonus.map_or(value, |old| old.min(value)));
            }
        }
        // Preserve the established anonymous/ordinary named baseline. Only
        // an actual support effect changes it; new support hulls also bring
        // their own native physical sailing-range ceiling.
        if let Some(bonus) = bonus.filter(|v| *v != 0.0) {
            units *= (1.0 + bonus).max(0.0);
        }
        if support_range.is_finite() {
            units = units.min(support_range);
        }
    }
    units * w.st.defines.naval_range_to_ingame_distance
}

/// `naval_range` of the 1922 hulls in `common/units/equipment/ship_hull_*.txt`:
/// heavy (capital ships), light (destroyers, the screens) and submarine.
pub const NAVAL_RANGE_CAPITAL: f32 = 3000.0;
pub const NAVAL_RANGE_SCREEN: f32 = 2000.0;
pub const NAVAL_RANGE_SUBMARINE: f32 = 2000.0;
