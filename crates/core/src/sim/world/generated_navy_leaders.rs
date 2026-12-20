//! Explicit native create_navy_leader payloads. Omitted native name/stat
//! generation remains unknown; no random defaults are substituted.
use super::{BTreeSet, Bin, World};
use crate::sim::CountryId;
use aoww_sim_naval_air::navy_leader_recruit::generated_navy_shape_valid;
pub(crate) use aoww_sim_naval_air::navy_leader_recruit::{generated_navy_leaders_valid, push_generated_navy_character};
pub use aoww_world::state::generated_navy_leaders::GeneratedNavyLeader;

/// The internal identifier is an opaque engine token, not a native ID or
/// native RNG sequence. The supplied identity/skills are never inferred.
pub(crate) fn create_explicit_navy_leader(w: &mut World, country: CountryId, b: &crate::pdx::Script) -> Result<u32, String> {
    if w.alive.get(country.index()) != Some(&true) || w.people.characters.get(country.index()).is_none() {
        return Err("navy leader country is unavailable".into());
    }
    if !generated_navy_leaders_valid(w) {
        return Err("existing generated navy identities are invalid".into());
    }
    let allowed =
        ["name", "GFX", "portrait_path", "skill", "traits", "attack_skill", "defense_skill", "maneuvering_skill", "coordination_skill"];
    let mut keys = BTreeSet::new();
    if b.items.iter().any(|i| i.key.as_deref().is_none_or(|k| !allowed.contains(&k) || !keys.insert(k) || i.op != crate::pdx::Op::Eq)) {
        return Err("unsupported or duplicate navy leader field".into());
    }
    let name = b.get_str("name").filter(|s| !s.trim().is_empty()).ok_or("native generated navy leader name is unspecified")?.to_owned();
    let number = |key| -> Result<u8, String> {
        // Match the existing native Character loader's 0..10 base domain,
        // preserving supplied values. Runtime skill caps remain separate.
        let n = b
            .get(key)
            .and_then(|v| v.as_f64())
            .filter(|n| n.is_finite() && n.fract() == 0.0 && (0.0..=10.0).contains(n))
            .ok_or_else(|| format!("explicit navy leader {key} is missing or invalid"))?;
        Ok(aoww_types::cast::f64_to_u8(n))
    };
    let skill = number("skill")?;
    let stats = [number("attack_skill")?, number("defense_skill")?, number("maneuvering_skill")?, number("coordination_skill")?];
    let traits = b.get("traits").and_then(|v| v.as_block()).ok_or("explicit navy leader traits block is required")?;
    let mut names = BTreeSet::new();
    let traits = traits
        .items
        .iter()
        .map(|i| {
            let t = i.value.as_str().filter(|s| !s.is_empty()).ok_or("invalid navy leader trait")?;
            if i.key.is_some() || !names.insert(t) {
                return Err("invalid or duplicate navy leader trait");
            }
            Ok(t.to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if b.get("GFX").is_some() && b.get("portrait_path").is_some() {
        return Err("ambiguous navy portrait fields".into());
    }
    let portrait = match b.get("GFX").or_else(|| b.get("portrait_path")) {
        Some(v) => Some(v.as_str().filter(|s| !s.is_empty()).ok_or("invalid navy portrait")?.to_owned()),
        None => None, // No native default portrait is invented.
    };
    let index = u32::try_from(w.people.character_data.characters.len()).map_err(|_| "character index capacity exceeded")?;
    let mut id = format!("__aoww_navy_{index}");
    while w.people.character_data.by_id.contains_key(&id) {
        id.push('_');
    }
    let record = GeneratedNavyLeader { id: id.clone(), name, origin: country.raw(), portrait, skill, stats, traits };
    let ch = push_generated_navy_character(w, &record);
    w.naval.generated_navy_leaders.push(record);
    if let Some(chars) = w.people.characters.get_mut(country.index()) {
        chars.insert(id);
    }
    Ok(ch)
}

/// Before the global dynamic character order: descriptors must exist when
/// that order rebuilds stable indices shared by armies/scientists/admirals.
pub(super) fn state_generated_navy_leaders(w: &mut World, b: &mut Bin) {
    let mut rows = if b.writing() { w.naval.generated_navy_leaders.clone() } else { Vec::new() };
    #[cfg(any(test, feature = "test-support"))]
    let start = b.schema_position();
    b.vec(&mut rows);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(start, "generated navy leader descriptors");
    if b.is_err() {
        return;
    }
    if !generated_navy_shape_valid(w, &rows) {
        b.fail("invalid generated navy leader descriptors");
        return;
    }
    if !b.writing() {
        w.naval.generated_navy_leaders = rows;
    }
}
