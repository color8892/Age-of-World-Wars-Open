//! Directed static relation modifiers. ROOT owns the relation and FROM is its target (for
//! example ROM -> GER in ROM_license_german_equipment). Engine rule
//! (docs/country.md#relation-publication-rule): relations are read live, so a change made by a
//! script is visible to the next reader the same day; there is no cache or publication step.
use crate::{Bin, PoliticsHost, World};
use aoww_data::modifiers::numeric::{self, Context, Lookup, Registry, Rows, Source};
use aoww_types::CountryId;
use std::collections::HashMap;

thread_local! {
    static RELATION_EVALUATIONS: std::cell::RefCell<std::collections::BTreeSet<(usize,u16,u16,String)>>
        = const { std::cell::RefCell::new(std::collections::BTreeSet::new()) };
}
struct RelationEvaluation((usize, u16, u16, String));
impl RelationEvaluation {
    fn enter(w: &World, owner: CountryId, target: u16, id: &str) -> Option<Self> {
        let key = (w as *const World as usize, owner.raw(), target, id.to_owned());
        RELATION_EVALUATIONS.with(|active| active.borrow_mut().insert(key.clone())).then(|| Self(key))
    }
}
impl Drop for RelationEvaluation {
    fn drop(&mut self) {
        RELATION_EVALUATIONS.with(|active| {
            active.borrow_mut().remove(&self.0);
        });
    }
}

/// No matching active field is zero; an unresolved condition or malformed
/// number stays unknown. Never turn an unknown positive relation into an
/// automatic diplomatic acceptance.
pub fn relation_license_modifier(w: &World, host: &dyn PoliticsHost, owner: CountryId, target: u16, key: &str) -> Option<f64> {
    relation_license_modifier_raw(w, host, owner, CountryId(target), key).map(|raw| raw as f64 / numeric::SCALE as f64)
}

/// The same sum as an exact script number (1/100,000 units), for integer consumers such as
/// licence acceptance (docs/equipment.md#licence-acceptance-rule).
pub fn relation_license_modifier_raw(w: &World, host: &dyn PoliticsHost, owner: CountryId, target: CountryId, key: &str) -> Option<i64> {
    let target = target.raw();
    if owner == target || owner.index() >= w.st.n_countries || target as usize >= w.st.n_countries {
        return None;
    }
    if !w.alive.get(owner.index()).copied().unwrap_or(false) || !w.alive.get(target as usize).copied().unwrap_or(false) {
        return Some(0);
    }
    let registry = Registry::default();
    let Lookup::Registered(wanted) = registry.lookup(key) else {
        return None;
    };
    let mut total = Rows::default();
    for (_, _, id) in w.diplomacy.relation_modifiers.iter().filter(|(a, b, _)| *a == owner && *b == target) {
        let definition = w.st.intel_data.static_modifier_scripts.get(id)?;
        if !has_relation_modifier(w, host, owner, target, id)? {
            continue;
        }
        let empty = HashMap::new();
        let constants = w.st.intel_data.static_modifier_constants.get(id).unwrap_or(&empty);
        let source = Source::parse(definition, constants, &registry, Context::StaticRelation).ok()?;
        total.merge_scaled(&source, numeric::SCALE).ok()?;
    }
    // Sources are summed in the stored (owner, target, id) order; the integer sum does not depend on it.
    Some(total.raw(wanted.id).unwrap_or(0))
}

pub fn has_relation_modifier(w: &World, host: &dyn PoliticsHost, owner: CountryId, target: u16, id: &str) -> Option<bool> {
    if owner == target || owner.index() >= w.st.n_countries || target as usize >= w.st.n_countries {
        return None;
    }
    let definition = w.st.intel_data.static_modifier_scripts.get(id)?;
    if w.diplomacy.relation_modifiers.binary_search(&(owner.raw(), target, id.to_owned())).is_err()
        || !w.alive.get(owner.index()).copied().unwrap_or(false)
        || !w.alive.get(target as usize).copied().unwrap_or(false)
    {
        return Some(false);
    }
    let _evaluation = RelationEvaluation::enter(w, owner, target, id)?;
    if definition.items.iter().filter(|i| i.key.as_deref() == Some("valid_relation_trigger")).count() > 1 {
        return None;
    }
    if let Some(condition) = definition.get("valid_relation_trigger") {
        host.trigger_with_operation_countries(w, condition.as_block()?, owner, target)
    } else {
        Some(true)
    }
}

/// Stable relation identity: repeated script execution does not stack the same
/// (owner, target, id). A relation whose `valid_relation_trigger` is false stays stored and
/// contributes nothing while the condition is false.
pub fn change_relation_modifier(w: &mut World, owner: CountryId, target: u16, id: &str, remove: bool) -> bool {
    if owner == target
        || owner.index() >= w.st.n_countries
        || target as usize >= w.st.n_countries
        || (!remove && (!w.alive.get(owner.index()).copied().unwrap_or(false) || !w.alive.get(target as usize).copied().unwrap_or(false)))
        || !w.st.intel_data.static_modifier_scripts.contains_key(id)
    {
        return false;
    }
    let row = (owner.raw(), target, id.to_owned());
    match w.diplomacy.relation_modifiers.binary_search(&row) {
        Ok(i) => {
            if remove {
                w.diplomacy.relation_modifiers.remove(i);
            }
            true
        }
        Err(i) => {
            if !remove {
                w.diplomacy.relation_modifiers.insert(i, row);
            }
            true
        }
    }
}

pub fn state_relation_modifiers(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.diplomacy.relation_modifiers);
    if w.diplomacy.relation_modifiers.windows(2).any(|p| matches!(p, [a, b] if a >= b))
        || w.diplomacy.relation_modifiers.iter().any(|(a, c, id)| {
            a == c
                || *a as usize >= w.st.n_countries
                || *c as usize >= w.st.n_countries
                || id.is_empty()
                || !w.st.intel_data.static_modifier_scripts.contains_key(id)
        })
    {
        b.fail("invalid static relation modifiers");
    }
}
