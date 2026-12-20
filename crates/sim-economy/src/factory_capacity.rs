//! Factory ownership, production line limits and off-map capacity.
#[cfg(test)]
#[path = "factory_capacity_tests.rs"]
mod tests;

use crate::EconomyHost;
use aoww_types::{CountryId, cast};
use aoww_world::types::ProductionLine;
use aoww_world::{Bin, OFFSITE_MIL, World, offsite_column, state_holder};

/// Nominal counts govern assignments and handovers. Effective capacity is
/// the available fraction of those factories after territorial disruption.
/// Today's energy coverage only affects output, never the orders for inputs.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Industry {
    pub count: u32,
    pub effective: f64,
    pub weighted_ic: f64,
    pub lost_ic: f64,
}

impl Industry {
    pub fn assignment_scale(self, lines: &[ProductionLine]) -> f64 {
        let assigned: f64 = lines.iter().map(|l| f64::from(l.factories)).sum();
        if assigned > self.effective.max(0.0) { self.effective.max(0.0) / assigned } else { 1.0 }
    }

    fn portion(self, count: u32) -> Self {
        let share = |amount: f64| amount * f64::from(count) / f64::from(self.count);
        Self { count, effective: share(self.effective), weighted_ic: share(self.weighted_ic), lost_ic: share(self.lost_ic) }
    }
}

pub(crate) fn industry(w: &World, host: &dyn crate::EconomyProductionHost, energy: Option<&[[f32; 3]]>) -> Vec<Industry> {
    let powered_ic = w.st.defines.mil_ic_per_factory_day() as f64;
    let hosted = host.gie_host_factories(w);
    let mut countries = vec![Industry::default(); w.st.n_countries];
    let rates =
        energy.map(|supply| supply.iter().map(|r| (w.st.defines.mil_ic_per_factory_at_energy(r[1]), f64::from(r[1]))).collect::<Vec<_>>());
    let mut add = |c: usize, count: u32, effective: f64| {
        let Some(pool) = countries.get_mut(c) else { return };
        pool.count = pool.count.saturating_add(count);
        pool.effective += effective;
        if let Some(rates) = &rates {
            let (rate, coverage) = rates.get(c).copied().unwrap_or_default();
            pool.weighted_ic += effective * rate * coverage;
            pool.lost_ic += effective * (powered_ic - rate);
        }
    };
    for c in 0..w.st.n_countries {
        let offsite = w.buildings.offsite_buildings.get(c).map_or(0, |off| off[OFFSITE_MIL]);
        let exile = hosted.get(c).map_or(0, |h| h.0);
        let count = cast::to_u32((i64::from(offsite) + i64::from(exile)).max(0));
        add(c, count, f64::from(count));
    }
    for (s, &military) in w.buildings.state_mil.iter().enumerate() {
        let efficiency = w.state_grid.state_eff.get(s).copied().unwrap_or(0);
        let count = cast::to_u32(military.max(0));
        add(state_holder(w, s) as usize, count, f64::from(count) * f64::from(efficiency) / f64::from(aoww_world::FULL));
    }
    distribute(&mut countries, host.factory_handovers(w));
    countries
}

pub fn military_factory_counts(w: &World, host: &dyn EconomyHost) -> Vec<u32> {
    industry(w, host, None).iter().map(|pool| pool.count).collect()
}

fn distribute(countries: &mut [Industry], handovers: Vec<(u16, u16, f64, f64)>) {
    if handovers.is_empty() {
        return;
    }
    // A subject always hands over its own original pool, never a transfer received today.
    let before = countries.to_vec();
    for (subject, master, _, share) in handovers {
        let Some(&source) = before.get(subject as usize) else { continue };
        let count = cast::f64_to_u32(f64::from(source.count) * share.clamp(0.0, 1.0));
        if count == 0 || subject == master || master as usize >= countries.len() {
            continue;
        }
        let moved = if count == source.count { source } else { source.portion(count) };
        if let Some(s) = countries.get_mut(subject as usize) {
            s.count = s.count.saturating_sub(count);
            s.effective -= moved.effective;
            s.weighted_ic -= moved.weighted_ic;
            s.lost_ic -= moved.lost_ic;
        }
        if let Some(m) = countries.get_mut(master as usize) {
            m.count = m.count.saturating_add(count);
            m.effective += moved.effective;
            m.weighted_ic += moved.weighted_ic;
            m.lost_ic += moved.lost_ic;
        }
    }
}

/// A damaged or overallocated economy can still reduce an existing allocation.
pub fn bounded_production_factories(w: &World, host: &dyn EconomyHost, owner: CountryId, line_id: Option<u32>, requested: u32) -> u32 {
    let c = owner.index();
    let Some(lines) = w.production.production_lines.get(c) else { return 0 };
    let capacity = military_factory_counts(w, host).get(c).copied().unwrap_or(0);
    limit_assignment(lines, capacity, line_id, requested)
}

fn limit_assignment(lines: &[ProductionLine], capacity: u32, line_id: Option<u32>, requested: u32) -> u32 {
    let current = lines.iter().find(|l| Some(l.id) == line_id).map_or(0, |l| l.factories);
    let used_elsewhere = lines.iter().filter(|l| Some(l.id) != line_id).fold(0u64, |sum, l| sum + l.factories as u64);
    let free = cast::to_u32(u64::from(capacity).saturating_sub(used_elsewhere));
    requested.min(free.max(current))
}

/// The efficiency (per mille) a new or re-modelled production line starts at: 10%, scaled by the
/// country's `production_factory_start_efficiency_factor`.
pub fn production_start_efficiency(w: &World, country: usize) -> u16 {
    let factor = w.countries.country_mods.get(country).map_or(0.0, |m| f64::from(m.production_start_efficiency));
    cast::f64_to_u16((100.0 * (1.0 + factor)).round().clamp(0.0, 1000.0))
}

/// What a line keeps of its `efficiency` when it moves to another model of the same equipment:
/// the country's `line_change_production_efficiency_factor` share of it (none without the modifier).
pub fn production_line_change_efficiency(w: &World, country: usize, efficiency: u16) -> u16 {
    let share = w.countries.country_mods.get(country).map_or(0.0, |m| f64::from(m.line_change_efficiency)).clamp(0.0, 1.0);
    cast::f64_to_u16((f64::from(efficiency) * share).round())
}

pub fn add_offsite_building(w: &mut World, owner: CountryId, kind: &str, level: f64) -> bool {
    let (mut econ, _) = crate::world_view::split(w);
    add_offsite_building_in(&mut econ, owner, kind, level)
}

pub fn add_offsite_building_in(econ: &mut crate::world_view::EconomyMut<'_>, owner: CountryId, kind: &str, level: f64) -> bool {
    let Some(i) = offsite_column(kind) else {
        return false;
    };
    if !level.is_finite() || level.fract() != 0.0 || level.abs() > i32::MAX as f64 {
        return false;
    }
    let Some(count) = econ.buildings.offsite_buildings.get_mut(owner.index()).and_then(|v| v.get_mut(i)) else {
        return false;
    };
    *count = count.saturating_add(cast::f64_to_i32(level)).clamp(0, 1_000_000);
    true
}

pub fn state_offsite_buildings(w: &mut World, b: &mut Bin) {
    let (mut econ, read) = crate::world_view::split(w);
    state_offsite_buildings_in(&mut econ, &read, b)
}

pub fn state_offsite_buildings_in(econ: &mut crate::world_view::EconomyMut<'_>, read: &crate::world_view::EconomyRead<'_>, b: &mut Bin) {
    b.vec(&mut econ.buildings.offsite_buildings);
    if econ.buildings.offsite_buildings.len() != read.st.n_countries
        || econ.buildings.offsite_buildings.iter().flatten().any(|&v| !(0..=1_000_000).contains(&v))
    {
        b.fail("invalid offsite buildings");
    }
}

/// Hundredths of IC a military factory yields a day: the vanilla `POWERED_FACTORY_SPEED_MIL` (4.5).
/// Kept for the GUI only; the simulation reads `Defines::mil_ic_per_factory_day`, which follows the
/// loaded files.
pub const EQUIPMENT_PER_FACTORY_DAY: i64 = 450;
