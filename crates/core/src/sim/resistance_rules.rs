//! Resistance admission from the native state trigger and explicit force rules.
use super::{NONE, World};
use crate::script::trigger_with_isolated_state_countries;

thread_local! {
    // A user trigger can ask for occupation modifiers, which in turn evaluates
    // resistance. Keep that cycle Unknown instead of resetting interpreter
    // recursion limits at every independent invocation.
    static RESISTANCE_EVALUATIONS: std::cell::RefCell<Vec<(usize, usize, u16, u16)>> = const { std::cell::RefCell::new(Vec::new()) };
}
struct Evaluation;
impl Evaluation {
    fn enter(world: &World, state: usize, occupier: u16, occupied: u16) -> Option<Self> {
        RESISTANCE_EVALUATIONS.with_borrow_mut(|frames| {
            let key = (world as *const World as usize, state, occupier, occupied);
            if frames.len() >= 64 || frames.contains(&key) {
                return None;
            }
            frames.push(key);
            Some(Self)
        })
    }
}
impl Drop for Evaluation {
    fn drop(&mut self) {
        RESISTANCE_EVALUATIONS.with_borrow_mut(|frames| {
            frames.pop();
        });
    }
}

/// State ROOT; FROM is the occupier and FROMFROM the selected resisting country.
/// Matching enables take priority over all disables.
/// Unknown script inputs remain Unknown, including recursive eligibility.
pub(crate) fn resistance_eligibility(w: &World, state: usize, occupier: u16) -> Option<bool> {
    w.st.states.get(state)?;
    resistance_eligibility_for(w, state, occupier, crate::sim::value_flags::resisting_country(w, state))
}

/// Evaluate a candidate without selecting or changing the stored resisting
/// country. Native candidate selection supplies FROMFROM explicitly; using
/// the stored identity here would evaluate a different country's admission.
pub(crate) fn resistance_eligibility_for(w: &World, state: usize, occupier: u16, occupied: u16) -> Option<bool> {
    let definition = w.st.states.get(state)?;
    if occupier as usize >= w.st.n_countries {
        return Some(false);
    }
    if occupied as usize >= w.st.n_countries {
        return Some(false);
    }
    let _evaluation = Evaluation::enter(w, state, occupier, occupied)?;
    // World country IDs already identify physical slots. Native tag-handle
    // alias normalization (+340) is separate from original-tag ancestry;
    // a civil-war child must not match its parent's force rule implicitly.
    let matches_country = |rule: u16, country: u16| rule == NONE || rule == country;
    let matching = |rule: &crate::sim::value_flags::ResistanceRule| {
        rule.state as usize == state && matches_country(rule.occupier, occupier) && matches_country(rule.occupied, occupied)
    };
    if w.occupation.resistance_rules.iter().filter(|rule| rule.enable).any(matching) {
        return Some(true);
    }
    if w.occupation.resistance_rules.iter().filter(|rule| !rule.enable).any(matching) {
        return Some(false);
    }
    let Some(trigger) = w.st.decision_data.resistance_trigger_for_state(definition.id) else {
        // The native database's missing default/override yields no trigger;
        // it is not an implicit non-core allow rule.
        return Some(false);
    };
    trigger_with_isolated_state_countries(w, trigger, state, occupier, occupied)
}

pub(crate) fn resistance_inputs_checked(w: &World) -> Result<(), String> {
    for state in 0..w.st.states.len() {
        let holder = crate::sim::world_map_state::state_holder(w, state);
        let prior = w.occupation.state_compliance_owner.get(state).copied().unwrap_or(NONE);
        for owner in [holder, if prior != holder { prior } else { NONE }].into_iter().filter(|&owner| owner != NONE) {
            if resistance_eligibility(w, state, owner).is_none() {
                return Err(format!(
                    "unresolved resistance eligibility: state={}, occupier={}",
                    w.st.states.get(state).map_or(0, |s| s.id),
                    w.st.tags.get(owner as usize).map_or("", String::as_str)
                ));
            }
        }
    }
    Ok(())
}
