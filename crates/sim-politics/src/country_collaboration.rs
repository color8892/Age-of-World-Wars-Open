//! Directed country collaboration, independent of agency existence.
//! Explicit raw rows (including zero) override the old agency display table.
use super::{Bin, NONE, World};
use aoww_types::CountryId;
#[cfg(any(test, feature = "test-support"))]
use std::collections::BTreeMap;

pub use aoww_world::state::country_collaboration::CountryCollaboration;

pub fn set_country_collaboration_raw(w: &mut World, builder: u16, target: u16, raw: i64) -> Result<bool, String> {
    // Validate even shadowed legacy records; an override must not hide a
    // malformed old save. All checks precede any mutation.
    country_collaboration_raw(w, builder, target)?;
    if !collaboration_mutation_allowed(w, builder, target) {
        return Ok(false);
    }
    Ok(install_country_collaboration(w, builder, target, raw.clamp(0, 100_000)))
}

pub fn add_country_collaboration_raw(w: &mut World, builder: u16, target: u16, delta: i64) -> Result<bool, String> {
    let current = country_collaboration_raw(w, builder, target)?;
    if !collaboration_mutation_allowed(w, builder, target) {
        return Ok(false);
    }
    let raw = current.checked_add(delta).ok_or("country collaboration addition overflow")?;
    Ok(install_country_collaboration(w, builder, target, raw.clamp(0, 100_000)))
}

pub fn country_collaboration_raw(w: &World, builder: u16, target: u16) -> Result<i64, String> {
    if !collaboration_country_valid(w, CountryId(builder)) || !collaboration_country_valid(w, CountryId(target)) {
        return Err("invalid country collaboration country".into());
    }
    validate_country_collaboration(w)?;
    if let Ok(at) = w.occupation.country_collaboration.binary_search_by_key(&(builder, target), |r| (r.builder, r.target)) {
        return Ok(w.occupation.country_collaboration.get(at).map_or(0, |r| r.raw));
    }
    Ok(w.people
        .agency
        .get(builder as usize)
        .and_then(Option::as_ref)
        .and_then(|agency| agency.collaboration.iter().find(|&&(country, _)| country == target))
        .map_or(0, |&(_, value)| i64::from(value) * 100))
}

#[cfg(any(test, feature = "test-support"))]
pub fn country_collaboration_rows(w: &World, builder: u16) -> Result<Vec<(u16, i64)>, String> {
    if !collaboration_country_valid(w, CountryId(builder)) {
        return Err("invalid collaboration builder".into());
    }
    validate_country_collaboration(w)?;
    let mut rows = BTreeMap::new();
    if let Some(agency) = &w.people.agency[builder as usize] {
        for &(target, value) in &agency.collaboration {
            rows.insert(target, i64::from(value) * 100);
        }
    }
    for row in w.occupation.country_collaboration.iter().filter(|row| row.builder == builder) {
        rows.insert(row.target, row.raw);
    }
    Ok(rows.into_iter().collect())
}

fn collaboration_country_valid(w: &World, country: CountryId) -> bool {
    country != NONE && (country.index()) < w.st.n_countries
}

fn validate_collaboration_rows(world: &World, rows: &[CountryCollaboration]) -> Result<(), String> {
    if rows.windows(2).any(|w| matches!(w, [a, b] if (a.builder, a.target) >= (b.builder, b.target))) {
        return Err("country collaboration keys must be sorted and unique".into());
    }
    if rows.iter().any(|row| {
        !collaboration_country_valid(world, CountryId(row.builder))
            || !collaboration_country_valid(world, CountryId(row.target))
            || !(0..=100_000).contains(&row.raw)
    }) {
        return Err("invalid country collaboration identity or raw amount".into());
    }
    Ok(())
}

fn validate_legacy_collaboration(w: &World) -> Result<(), String> {
    if w.people.agency.len() != w.st.n_countries {
        return Err("invalid collaboration agency dimension".into());
    }
    for agency in w.people.agency.iter().flatten() {
        let mut seen = std::collections::BTreeSet::new();
        for &(target, value) in &agency.collaboration {
            if !collaboration_country_valid(w, CountryId(target)) || value > 1000 || !seen.insert(target) {
                return Err("invalid or duplicate legacy agency collaboration".into());
            }
        }
    }
    Ok(())
}

pub fn validate_country_collaboration(w: &World) -> Result<(), String> {
    validate_collaboration_rows(w, &w.occupation.country_collaboration)?;
    validate_legacy_collaboration(w)
}

fn collaboration_mutation_allowed(w: &World, builder: u16, target: u16) -> bool {
    w.st.installed_dlcs.contains("La Resistance")
        && w.state_owner.contains(&CountryId(builder))
        && w.state_owner.contains(&CountryId(target))
}

fn install_country_collaboration(w: &mut World, builder: u16, target: u16, raw: i64) -> bool {
    match w.occupation.country_collaboration.binary_search_by_key(&(builder, target), |r| (r.builder, r.target)) {
        Ok(at) => {
            let Some(row) = w.occupation.country_collaboration.get_mut(at) else {
                return false;
            };
            if row.raw == raw {
                return false;
            }
            row.raw = raw;
        }
        Err(at) => w.occupation.country_collaboration.insert(at, CountryCollaboration { builder, target, raw }),
    }
    true
}

/// Clear both directions and their fallback, so deleting a raw zero cannot
/// reveal stale legacy collaboration on a reused numeric country slot.
pub fn clear_country_collaboration(w: &mut World, country: CountryId) {
    w.occupation.country_collaboration.retain(|row| row.builder != country && row.target != country);
    w.people.clear_agency_collaboration_with(country);
}

pub fn state_country_collaboration(w: &mut World, b: &mut Bin) {
    if b.is_err() {
        return;
    }
    if let Err(error) = validate_legacy_collaboration(w) {
        b.fail(&error);
        return;
    }
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    if b.writing() {
        if let Err(error) = validate_collaboration_rows(w, &w.occupation.country_collaboration) {
            b.fail(&error);
            return;
        }
        b.vec(&mut w.occupation.country_collaboration);
    } else {
        let mut rows = Vec::new();
        b.vec(&mut rows);
        if b.is_err() {
            return;
        }
        if let Err(error) = validate_collaboration_rows(w, &rows) {
            b.fail(&error);
            return;
        }
        w.occupation.country_collaboration = rows;
    }
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "country collaboration raw");
}
