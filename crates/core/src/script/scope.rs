use crate::pdx::Script;
use crate::script::effects_extra::event_target_scope;
use crate::script::peace_context::peace_context;
use crate::script::peace_context::resolve_peace_scope;
use crate::script::raids::current_raid_context;
use crate::script::raids::script_unit;
use crate::script::special_projects::current_sp_context;
use crate::script::variables::world::variable_country_ref;
use aoww_types::CountryId;

use crate::script::{NONE, ON_ACTION_STATE, World, captured_army_leaders, conditions, navy_leaders, variables};

#[cfg(any(test, feature = "test-support"))]
pub use aoww_script_ops::scope::IsolatedScopeFrame;
pub(crate) use aoww_script_ops::scope::{
    SavedTrail as CountryOnActionScope, isolated_scope_frame, previous_scope, previous_scope_n, resolve_isolated_scope,
};
pub use aoww_script_ops::scope::{Scope, ScopeTrail};
pub type IsolatedCountries = aoww_script_ops::scope::IsolatedCountries<World>;

thread_local! {
    /// A read-only trigger may bind country FROM without changing World state.
    /// The World address keeps unrelated evaluations on this thread independent.
    pub(crate) static COUNTRY_FROM: std::cell::Cell<Option<(usize, u16)>> = const { std::cell::Cell::new(None) };
    /// Operation display scripts have only country ROOT/FROM, independently of
    /// a surrounding state decision or hook. Restrict masking to this World.
    pub(crate) static OPERATION_COUNTRIES: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

pub struct OperationCountries(Option<usize>);
impl OperationCountries {
    pub fn enter(world: &World) -> Self {
        Self(OPERATION_COUNTRIES.with(|context| context.replace(Some(world as *const World as usize))))
    }
}
impl Drop for OperationCountries {
    fn drop(&mut self) {
        OPERATION_COUNTRIES.with(|context| context.set(self.0));
    }
}

pub struct CountryFrom(Option<(usize, u16)>);

impl CountryFrom {
    pub fn enter(world: &World, country: CountryId) -> Self {
        Self(COUNTRY_FROM.with(|from| from.replace(Some((world as *const World as usize, country.raw())))))
    }
}

impl Drop for CountryFrom {
    fn drop(&mut self) {
        COUNTRY_FROM.with(|from| from.set(self.0));
    }
}

/// Native operation visibility binds country ROOT and FROM exclusively.
/// RAII masks inherited state bindings without cloning or mutating World.
pub fn trigger_with_operation_countries(w: &World, script: &Script, root: u16, from: u16) -> Option<bool> {
    let _countries = OperationCountries::enter(w);
    let _from = CountryFrom::enter(w, CountryId(from));
    conditions::trigger(w, script, root)
}

/// Evaluate with country FROM overridden; a bound state FROM keeps priority.
pub(crate) fn trigger_with_country_from(w: &World, script: &Script, root: u16, from: u16) -> Option<bool> {
    let _from = CountryFrom::enter(w, CountryId(from));
    crate::script::conditions::trigger(w, script, root)
}

/// Evaluate a country-only invocation with exactly the declared ROOT/FROM.
/// Occupation-law visibility has no FROM; availability binds the occupied country.
/// Parent event contexts, scope history and temporary operands do not cross this boundary.
pub(crate) fn trigger_with_isolated_countries(w: &World, script: &Script, root: u16, from: Option<u16>) -> Option<bool> {
    if root as usize >= w.st.n_countries || from.is_some_and(|c| c as usize >= w.st.n_countries) {
        return None;
    }
    let _countries = IsolatedCountries::enter_scopes(w, Some(Scope::Country(root)), from, None);
    let _variables = variables::IsolatedEvaluation::enter();
    let _roles = navy_leaders::IsolatedRoles::enter();
    let _defeat = captured_army_leaders::IsolatedDefeat::enter();
    crate::script::conditions::trigger(w, script, root)
}

/// Native resistance eligibility: STATE ROOT, occupier FROM, occupied FROMFROM.
pub(crate) fn trigger_with_isolated_state_countries(w: &World, script: &Script, state: usize, from: u16, from_from: u16) -> Option<bool> {
    if state >= w.st.states.len() || from as usize >= w.st.n_countries || from_from as usize >= w.st.n_countries {
        return None;
    }
    let _countries = IsolatedCountries::enter_scopes(w, Some(Scope::State(state)), Some(from), Some(from_from));
    let _variables = variables::IsolatedEvaluation::enter();
    let _roles = navy_leaders::IsolatedRoles::enter();
    let _defeat = captured_army_leaders::IsolatedDefeat::enter();
    // `from` is the explicit actor for legacy internals, never the frame's ROOT.
    crate::script::conditions::all(w, script, from, Scope::State(state))
}

/// Outer Option distinguishes an isolated invocation with no FROM from no invocation.
pub(crate) fn isolated_country_frame(w: &World) -> Option<Option<u16>> {
    isolated_scope_frame(w).map(|frame| match frame.from {
        Some(Scope::Country(country)) => Some(country),
        _ => None,
    })
}

pub(crate) fn current_from_country(w: &World) -> u16 {
    if let Some(from) = isolated_country_frame(w) {
        return from.unwrap_or(NONE);
    }
    if let Some(context) = peace_context(w) {
        return context.recipient;
    }
    COUNTRY_FROM.with(|from| {
        from.get().filter(|&(world, _)| world == w as *const World as usize).map_or(w.event_queue.script_from, |(_, country)| country)
    })
}

/// The state `FROM` names, while a state-targeted decision's scripts run.
pub fn current_from_state(w: &World) -> Option<usize> {
    if let Some(frame) = isolated_scope_frame(w) {
        return match frame.from {
            Some(Scope::State(state)) if state < w.st.states.len() => Some(state),
            _ => None,
        };
    }
    if peace_context(w).is_some() {
        return None;
    }
    if OPERATION_COUNTRIES.with(|context| context.get() == Some(w as *const World as usize)) {
        return None;
    }
    if current_sp_context(w).is_some() || current_raid_context(w).is_some() {
        return None;
    }
    (w.event_queue.script_from_state < w.st.states.len()).then_some(w.event_queue.script_from_state)
}

pub fn current_from_from_state(w: &World) -> Option<usize> {
    if let Some(frame) = isolated_scope_frame(w) {
        return match frame.from_from {
            Some(Scope::State(state)) if state < w.st.states.len() => Some(state),
            _ => None,
        };
    }
    if peace_context(w).is_some() {
        return None;
    }
    if OPERATION_COUNTRIES.with(|context| context.get() == Some(w as *const World as usize)) {
        return None;
    }
    ON_ACTION_STATE
        .with(|slot| slot.get())
        .filter(|&(world, i)| world == w as *const World as usize && i < w.st.states.len())
        .map(|(_, i)| i)
}

/// The country a scope stands for: itself, a state's owner, a character's country.
pub(crate) fn scope_country(w: &World, scope: Scope) -> Option<u16> {
    match scope {
        Scope::Country(c) => Some(c),
        Scope::State(i) => w.state_owner.get(i).map(|o| o.raw()).filter(|&o| o != NONE),
        Scope::Character(ch) => Some(crate::script::character_country(w, ch)).filter(|&o| o != NONE),
        Scope::Mio(m) => Some(crate::sim::mio::mio_country(w, m)).filter(|&o| o != NONE),
        Scope::Unit(id) => script_unit(w, id).map(|d| d.owner.raw()),
    }
}

/// `PREV`: the scope that was current before the one `scope` was entered from.
#[path = "scope/tags.rs"]
mod tags;
pub(crate) use tags::{is_tag, tag_index};
