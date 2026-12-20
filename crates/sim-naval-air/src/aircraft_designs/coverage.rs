//! Invariant range geometry and cache keys for repeated province queries.
use super::{
    AircraftBatchReach, air_base_location_static, air_range_px, coverage_fraction_with, legacy_reaches, with_aircraft_coverage_inputs,
};
use crate::{AirWing, AirWingType, NavalAirHost};
use aoww_data::map::{AirBaseLocation, ProvKind};
use aoww_world::{World, world_static::Static};

/// A full, single batch always contributes zero or one, regardless of wing size.
/// Legacy coverage also depends on the wing's state placement and role.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum ReachCacheKey {
    Single { reach: AircraftBatchReach, legacy: Option<(AirWingType, u16)> },
    Multi { count: u32, inputs: Vec<(AircraftBatchReach, u32)>, legacy: Option<(AirWingType, u16)> },
}

impl ReachCacheKey {
    pub(crate) fn new(wing: &AirWing, inputs: &[(AircraftBatchReach, u32)]) -> Self {
        let legacy = inputs.iter().any(|(r, _)| r.legacy_factor.is_some()).then_some((wing.wing_type, wing.base_state));
        match inputs {
            &[(reach, n)] if n == wing.count && n > 0 => Self::Single { reach, legacy },
            _ => Self::Multi { count: wing.count, inputs: inputs.to_vec(), legacy },
        }
    }
}

enum Geometry {
    Legacy(AirBaseLocation, f32),
    Physical { bx: f64, by: f64, limit2: f64 },
}

fn geometry(st: &Static, wing: &AirWing, input: AircraftBatchReach) -> Option<Geometry> {
    let (_, pos) = input.base?;
    if !input.allowed {
        return None;
    }
    if let Some(bits) = input.legacy_factor {
        let base = air_base_location_static(st, wing.base_state as usize)?;
        let range = air_range_px(st, wing.wing_type) * f32::from_bits(bits).max(0.0);
        return Some(Geometry::Legacy(base, range));
    }
    let range = f64::from_bits(input.range?);
    if !range.is_finite() || range < 0.0 {
        return None;
    }
    Some(Geometry::Physical {
        bx: f32::from_bits(pos[0]) as f64,
        by: f32::from_bits(pos[1]) as f64,
        limit2: (range * f64::from_bits(input.range_factor) * st.defines.naval_range_to_ingame_distance as f64).powi(2),
    })
}

/// Prepare a full single batch once. Keep the two precisions distinct and
/// preserve the order of every division and addition for mixed assignments.
pub fn coverage_scan<'a>(st: &'a Static, wing: &'a AirWing, inputs: &'a [(AircraftBatchReach, u32)]) -> impl Fn(usize) -> f64 + 'a {
    let single = match inputs {
        &[(input, n)] if n == wing.count && n > 0 => Some((input.sea_only, geometry(st, wing, input))),
        _ => None,
    };
    // A rejected full batch contributes the empty f64 sum (including
    // its sign bit). An empty wing still goes through the scalar path.
    let uncovered = std::iter::empty::<f64>().sum::<f64>().clamp(0.0, 1.0);
    let width = st.map.width.max(1) as f64;
    move |p| {
        let Some((sea_only, shape)) = &single else {
            return coverage_fraction_with(st, wing, inputs, p);
        };
        if *sea_only && st.map.defs.get(p).is_none_or(|d| d.kind != ProvKind::Sea) {
            return uncovered;
        }
        let reaches = match shape {
            Some(Geometry::Legacy(base, range)) => legacy_reaches(st, *base, *range, p),
            Some(Geometry::Physical { bx, by, limit2 }) => {
                let Some(&(x, y)) = st.map.centroid.get(p) else { return uncovered };
                let dx = (x as f64 - bx).abs();
                let dx = if dx < width { dx } else { dx.rem_euclid(width) };
                let dx = dx.min(width - dx);
                dx * dx + (y as f64 - by).powi(2) <= *limit2
            }
            None => false,
        };
        if reaches { 1.0 } else { uncovered }
    }
}

pub fn aircraft_wing_any_coverage(w: &World, host: &dyn NavalAirHost, wing: &AirWing, provinces: &[usize]) -> bool {
    with_aircraft_coverage_inputs(w, host, wing, |inputs| {
        let scan = coverage_scan(&w.st, wing, inputs);
        provinces.iter().any(|&p| scan(p) > 0.0)
    })
}

pub fn aircraft_wing_total_coverage(w: &World, host: &dyn NavalAirHost, wing: &AirWing, provinces: &[usize]) -> f64 {
    with_aircraft_coverage_inputs(w, host, wing, |inputs| provinces.iter().copied().map(coverage_scan(&w.st, wing, inputs)).sum())
}

pub fn aircraft_wing_range_bound_px2(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Option<f64> {
    with_aircraft_coverage_inputs(w, host, wing, |current_reach| {
        if current_reach.iter().any(|(r, _)| r.base.is_some())
            && current_reach.iter().all(|(r, _)| r.base.is_some() && r.legacy_factor.is_none())
        {
            let max_range_px = current_reach
                .iter()
                .filter(|(r, _)| r.allowed)
                .filter_map(|(r, _)| {
                    r.range.map(f64::from_bits).filter(|&v| v.is_finite() && v >= 0.0).map(|v| (v, f64::from_bits(r.range_factor)))
                })
                .map(|(v, f)| v * f * w.st.defines.naval_range_to_ingame_distance as f64)
                .fold(0.0_f64, f64::max);
            Some(max_range_px * max_range_px)
        } else {
            None
        }
    })
}
