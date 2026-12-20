//! World storage and checked adapters for occupation runtime inputs.
//! Daily transitions are wired separately: loading unknown history never runs
//! callbacks or guesses the active side of a hysteresis band.
use super::{Bin, CountryId, World};
use aoww_data::occupation_laws::ResistanceComplianceKind as Kind;
use aoww_world::occupation_runtime::ActivePair;

/// Read both core threshold kinds from their persisted membership. This
/// never evaluates a gate, derives membership from today's average or runs
/// callbacks. None is unresolved history, not an inactive modifier.
pub fn core_occupation_active(w: &World, occupier: u16, occupied: u16, id: &str) -> Option<bool> {
    let definition = w.st.occupation_laws.resistance_compliance.get(id)?;
    if !matches!(definition.kind, Some(Kind::CoreResistance | Kind::CoreCompliance)) {
        return Some(false);
    }
    if definition.is_dynamic {
        return None;
    }
    if occupier as usize >= w.st.n_countries || occupied as usize >= w.st.n_countries {
        return None;
    }
    let groups = w.occupation.occupation_runtime.groups.as_ref()?;
    let occupied = crate::civil_war::original_tag_of(w, occupied);
    let Some(group) = groups.iter().find(|g| g.countries.occupier == occupier && g.countries.occupied == occupied) else {
        return Some(false);
    };
    let active = group.active.as_ref()?;
    let list = if definition.kind == Some(Kind::CoreResistance) { &active.resistance } else { &active.compliance };
    Some(list.entries().iter().any(|entry| entry.id == id))
}

/// Existing ordinary-trigger approximation, retained during staged migration
/// only. This is NOT a checked active-membership service and loses margin
/// history. Threshold callback frames must use core_occupation_active.
pub fn legacy_core_occupation_projection(
    w: &World,
    host: &dyn crate::PoliticsOccupationHost,
    occupier: u16,
    occupied: u16,
    id: &str,
) -> Option<bool> {
    let threshold = *w.st.occupation_laws.core_compliance.get(id)?;
    let (mut sum, mut n) = (0u64, 0u64);
    for state in 0..w.st.states.len() {
        if w.occupation.state_compliance_owner.get(state).copied() != Some(occupier)
            || aoww_world::inspection::resisting_country(w, state) != occupied
        {
            continue;
        }
        if host.resistance_eligibility(w, state, CountryId(occupier))? {
            sum += w.occupation.state_compliance.get(state).copied().unwrap_or(0) as u64;
            n += 1;
        }
    }
    Some(n > 0 && sum as f64 / n as f64 >= threshold as f64 * 100.0)
}

/// Stored identity only: None means unrepresented history. In particular,
/// never turn the old original-owner projection into a checked answer.
pub fn occupation_selected_country(w: &World, state: usize) -> Option<u16> {
    w.occupation.occupation_runtime.states.get(state)?.selected
}

/// Fresh predicate for an installed identity, independent of its stored
/// eligibility cache and with no query side effects.
pub fn occupation_selected_eligibility(w: &World, host: &dyn crate::PoliticsOccupationHost, state: usize, occupier: u16) -> Option<bool> {
    host.resistance_eligibility_for(w, state, CountryId(occupier), occupation_selected_country(w, state)?)
}

pub fn state_occupation_runtime(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.item(&mut w.occupation.occupation_runtime);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "occupation runtime");
    if let Err(error) = validate_occupation_runtime(w) {
        b.fail(&format!("invalid occupation runtime: {error}"));
    }
}

pub fn validate_occupation_runtime(w: &World) -> Result<(), String> {
    w.occupation.occupation_runtime.validate(w.st.states.len(), w.st.n_countries, Some(&w.state_grid.state_cores))?;
    let check = |pair: &ActivePair, resistance: Kind, compliance: Kind| -> Result<(), String> {
        for (list, kind) in [(&pair.resistance, resistance), (&pair.compliance, compliance)] {
            for entry in list.entries() {
                let definition =
                    w.st.occupation_laws
                        .resistance_compliance
                        .get(&entry.id)
                        .ok_or_else(|| format!("unknown occupation membership: {}", entry.id))?;
                if definition.kind.as_ref() != Some(&kind) || definition.threshold_raw != Some(entry.threshold_raw) || definition.is_dynamic
                {
                    return Err(format!("occupation membership catalog mismatch: {}", entry.id));
                }
            }
        }
        Ok(())
    };
    for row in &w.occupation.occupation_runtime.states {
        if let Some(context) = &row.thresholds {
            check(&context.active, Kind::StateResistance, Kind::StateCompliance)?;
        }
    }
    if let Some(groups) = &w.occupation.occupation_runtime.groups {
        for group in groups {
            if let Some(active) = &group.active {
                check(active, Kind::CoreResistance, Kind::CoreCompliance)?;
            }
        }
    }
    Ok(())
}

/// Numeric slot reuse must not inherit references to the retired country.
/// Unrelated group membership and active histories are preserved.
pub fn clear_occupation_runtime_country(w: &mut World, country: CountryId) {
    for row in &mut w.occupation.occupation_runtime.states {
        if row.selected == Some(country.raw()) {
            row.selected = None;
            row.eligibility = None;
        }
        if row
            .thresholds
            .as_ref()
            .and_then(|t| t.countries.as_ref())
            .is_some_and(|p| p.occupier == country.raw() || p.occupied == country.raw())
        {
            row.thresholds = None;
        }
    }
    if let Some(groups) = &mut w.occupation.occupation_runtime.groups {
        groups.retain(|g| g.countries.occupier != country.raw() && g.countries.occupied != country.raw());
    }
}
