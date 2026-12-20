//! Pure supply capacity calculations decoupled from `World`.

/// Defines parameters governing capital supply capacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapitalSupplyDefines {
    pub base: f32,
    pub civilian_factories: f32,
    pub military_factories: f32,
    pub dockyards: f32,
}

/// Computes one country's capital supply capacity in hundredths.
pub fn capital_supply_capacity100(
    is_active: bool,
    owner: u16,
    state_holders: &[u16],
    state_civ: &[i32],
    state_mil: &[i32],
    state_dock: &[i32],
    defs: CapitalSupplyDefines,
) -> u32 {
    if !is_active {
        return 0;
    }
    let mut total = f64::from(defs.base);
    for (((&holder, &civ), &mil), &dock) in state_holders.iter().zip(state_civ).zip(state_mil).zip(state_dock) {
        if holder != owner {
            continue;
        }
        total += f64::from(civ.max(0)) * f64::from(defs.civilian_factories)
            + f64::from(mil.max(0)) * f64::from(defs.military_factories)
            + f64::from(dock.max(0)) * f64::from(defs.dockyards);
    }
    aoww_save::cast::f64_to_u32((total.max(0.0) * 100.0).round().min(f64::from(u32::MAX)))
}

/// Computes every country's capital supply capacity in hundredths, preserving
/// per-country state addition order and rounding.
pub fn capital_supply_capacities100(
    active: &[bool],
    state_holders: &[u16],
    state_civ: &[i32],
    state_mil: &[i32],
    state_dock: &[i32],
    defs: CapitalSupplyDefines,
) -> Vec<u32> {
    if !active.iter().any(|&live| live) {
        return vec![0; active.len()];
    }
    let mut totals = vec![f64::from(defs.base); active.len()];
    for (((&holder, &civ), &mil), &dock) in state_holders.iter().zip(state_civ).zip(state_mil).zip(state_dock) {
        let owner = usize::from(holder);
        if active.get(owner) != Some(&true) {
            continue;
        }
        if let Some(total) = totals.get_mut(owner) {
            *total += f64::from(civ.max(0)) * f64::from(defs.civilian_factories)
                + f64::from(mil.max(0)) * f64::from(defs.military_factories)
                + f64::from(dock.max(0)) * f64::from(defs.dockyards);
        }
    }
    totals
        .into_iter()
        .zip(active)
        .map(|(total, &live)| if live { aoww_save::cast::f64_to_u32((total.max(0.0) * 100.0).round().min(f64::from(u32::MAX))) } else { 0 })
        .collect()
}

/// Applies one day of supply disruption recovery across all nodes.
pub fn recover_supply_disruption(disruptions: &mut [u32], daily_recovery: f32, disruption_scale: u32) {
    let recovery =
        aoww_save::cast::f64_to_u32(f64::from((daily_recovery.max(0.0) * (disruption_scale as f32)).round().clamp(0.0, u32::MAX as f32)));
    if recovery == 0 {
        return;
    }
    for disruption in disruptions {
        *disruption = disruption.saturating_sub(recovery);
    }
}

#[cfg(test)]
#[path = "supply_unit_tests.rs"]
mod tests;
