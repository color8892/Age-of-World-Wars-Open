//! Occupation-law predicates use the country scopes declared by the source data.
use super::{CommandError, CountryId, PoliticsHost, World};
use aoww_script::Op;

/// `visible` has occupier ROOT and no occupied-country FROM.
pub fn occupation_law_visible(w: &World, host: &dyn PoliticsHost, owner: CountryId, law: u16) -> Option<bool> {
    if owner.index() >= w.st.n_countries || law as usize >= w.st.occupation_laws.laws.len() {
        return Some(false);
    }
    occupation_law_condition(w, host, law, "visible", owner, None)
}

/// Shared admission for player, CLI, projections and the final command application.
/// The source explicitly binds `available` to occupier ROOT and occupied FROM.
pub fn occupation_law_check(
    w: &World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    target: Option<u16>,
    law: u16,
) -> Result<(), CommandError> {
    if owner.index() >= w.st.n_countries {
        return Err(CommandError::Invalid("invalid occupying country".into()));
    }
    if law as usize >= w.st.occupation_laws.laws.len() {
        return Err(CommandError::Invalid("invalid occupation law".into()));
    }
    if target.is_some_and(|country| country == owner.raw() || country as usize >= w.st.n_countries) {
        return Err(CommandError::Invalid("invalid occupied country".into()));
    }
    match occupation_law_visible(w, host, owner, law) {
        Some(true) => {}
        Some(false) => return Err(CommandError::Forbidden("occupation law is not visible for this country".into())),
        None => return Err(CommandError::Invalid("occupation law visibility cannot be determined".into())),
    }
    match occupation_law_condition(w, host, law, "available", owner, target) {
        Some(true) => Ok(()),
        Some(false) => Err(CommandError::Forbidden("occupation law is not currently available".into())),
        None => Err(CommandError::Invalid("occupation law availability cannot be determined".into())),
    }
}

fn occupation_law_condition(
    w: &World,
    host: &dyn crate::PoliticsOccupationHost,
    law: u16,
    key: &str,
    owner: CountryId,
    target: Option<u16>,
) -> Option<bool> {
    let definition = &w.st.occupation_laws.laws.get(law as usize)?.script;
    let mut fields = definition.items.iter().filter(|item| item.key.as_deref() == Some(key));
    let Some(field) = fields.next() else {
        return Some(true);
    };
    // A malformed or repeated predicate is unresolved, not an absent gate.
    if field.op != Op::Eq || fields.next().is_some() {
        return None;
    }
    host.trigger_with_isolated_countries(w, field.value.as_block()?, owner, target)
}
