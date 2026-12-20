//! Division-scoped native reinforcement modifiers frozen before the combat batch.
#[cfg(feature = "test-support")]
use super::World;
#[cfg(feature = "test-support")]
use crate::sim::CountryId;
#[cfg(feature = "test-support")]
use crate::sim::army_hq::add_deployed_hq_modifiers;
#[cfg(feature = "test-support")]
use crate::sim::army_hq::army_hq_modifier_scalings;
#[cfg(feature = "test-support")]
use crate::sim::intel_visibility::country_intel_modifier;
#[cfg(feature = "test-support")]
use crate::sim::naval_invasion::add_assigned_army_modifiers_scaled;
#[cfg(feature = "test-support")]
use std::collections::BTreeMap;

/// Country sources use the existing checked generic modifier evaluator;
/// assigned leaders and a real deployed HQ contribute once. Abilities have
/// their own paid/timed snapshot and are added by the actual reserve caller.
#[cfg(feature = "test-support")]
pub(super) fn land_reinforcement_modifiers(w: &World, hour: u64) -> Vec<(u32, Option<f32>)> {
    let national: Vec<_> =
        (0..aoww_types::cast::to_u16(w.st.n_countries)).map(|c| country_intel_modifier(w, CountryId(c), "land_reinforce_rate")).collect();
    let scaling = army_hq_modifier_scalings(w, hour).into_iter().map(|(id, basic, _)| (id, basic)).collect::<BTreeMap<_, _>>();
    let mut out = w
        .divisions
        .iter()
        .map(|d| {
            let value = national.get(d.owner.index()).copied().flatten().and_then(|country| {
                let mut local = crate::modifiers::CountryMods::default();
                if w.army_command.armies.iter().any(|a| a.owner == d.owner && a.id == d.army as u32 && a.divisions.contains(&d.id)) {
                    add_assigned_army_modifiers_scaled(
                        w,
                        &mut local,
                        d,
                        &["land_reinforce_rate"],
                        scaling.get(&d.id).copied().unwrap_or(1.0),
                    );
                }
                add_deployed_hq_modifiers(w, &mut local, d, &["land_reinforce_rate"], hour);
                let sum = country + local.land_reinforce_rate as f64;
                (sum.is_finite() && sum.abs() <= f32::MAX as f64).then_some(sum as f32)
            });
            (d.id, value)
        })
        .collect::<Vec<_>>();
    out.sort_by_key(|r| r.0);
    out
}
