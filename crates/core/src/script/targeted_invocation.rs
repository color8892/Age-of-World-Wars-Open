//! Fresh native targeted frames: owner ROOT/PREV, owner or typed target FROM.
//! Frame binding alone does not reset thread-local temporaries or role state.
use super::{IsolatedCountries, Scope, Script, World};
use crate::sim::CountryId;
use crate::targeted_decision_runtime::TargetScope;

fn bind_targeted_invocation(w: &World, owner: CountryId, target: Option<TargetScope>) -> Option<IsolatedCountries> {
    if owner.index() >= w.st.n_countries {
        return None;
    }
    let root = Scope::Country(owner.raw());
    let target = match target {
        None => root,
        Some(TargetScope::Country(country)) if (country as usize) < w.st.n_countries => Scope::Country(country),
        Some(TargetScope::State(state)) if state < w.st.states.len() => Scope::State(state),
        _ => return None,
    };
    let guard = IsolatedCountries::targeted(w, root, target);
    Some(guard)
}

pub(crate) fn targeted_invocation_trigger(w: &World, script: &Script, owner: CountryId, target: Option<TargetScope>) -> Option<bool> {
    let _scope = bind_targeted_invocation(w, owner, target)?;
    crate::script::conditions::trigger(w, script, owner.raw())
}

pub(crate) fn with_targeted_invocation<R>(
    w: &mut World,
    owner: CountryId,
    target: Option<TargetScope>,
    run: impl FnOnce(&mut World) -> R,
) -> Result<R, String> {
    let _scope = bind_targeted_invocation(w, owner, target).ok_or("invalid targeted invocation identity")?;
    Ok(run(w))
}
