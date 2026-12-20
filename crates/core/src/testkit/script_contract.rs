//! Access only the scope snapshots and guards needed by integration tests.
pub use super::scope::Scope;
use super::{CountryId, Op, Script, ScriptValue, World, variables};
use crate::targeted_decision_runtime::TargetScope;
pub fn scope_trail() -> Vec<Scope> {
    aoww_script_ops::scope::trail_snapshot()
}
pub fn enter_scopes(w: &World, root: Option<Scope>, from: Option<u16>, from_from: Option<u16>) -> impl Drop + use<> {
    super::IsolatedCountries::enter_scopes(w, root, from, from_from)
}
pub fn enter_previous(scope: Scope) -> impl Drop {
    super::ScopeTrail::enter(scope)
}
pub fn isolated_root(w: &World) -> Option<Option<Scope>> {
    super::isolated_scope_frame(w).map(|s| s.root)
}
pub fn temp(name: &str) -> Option<f64> {
    variables::temp(name)
}
pub fn store_temp(name: &str, value: Option<f64>) {
    variables::store_temp(name, value)
}
pub fn targeted_invocation_trigger(w: &World, script: &Script, owner: CountryId, target: Option<TargetScope>) -> Option<bool> {
    super::targeted_invocation::targeted_invocation_trigger(w, script, owner, target)
}
pub fn with_targeted_invocation<R>(
    w: &mut World,
    owner: CountryId,
    target: Option<TargetScope>,
    run: impl FnOnce(&mut World) -> R,
) -> Result<R, String> {
    super::targeted_invocation::with_targeted_invocation(w, owner, target, run)
}
pub fn effects(w: &mut World, s: &Script, root: u16, scope: Scope) {
    super::effect_dispatch::effects(w, s, root, scope)
}
pub fn effect(w: &mut World, key: &str, v: &ScriptValue, root: u16, scope: Scope, previous_state: Option<u32>) {
    super::effect_dispatch::effect(w, key, v, root, scope, previous_state)
}
pub fn condition(w: &World, key: &str, op: Op, v: &ScriptValue, root: u16, scope: Scope) -> Option<bool> {
    super::conditions::condition(w, key, op, v, root, scope)
}
pub fn weighted_option(options: &[(usize, f64)], roll: f64) -> Option<usize> {
    super::weighted_option(options, roll)
}
pub fn focus_bypassed(w: &World, c: u16, f: &crate::focus::Focus) -> bool {
    super::focus_bypassed(w, c, f)
}
pub fn mtth_days(w: &World, s: &Script, c: u16) -> Option<f64> {
    super::event_dispatch::mtth_days(w, s, c)
}
pub fn trigger_with_country_from(w: &World, s: &Script, root: u16, from: u16) -> Option<bool> {
    super::trigger_with_country_from(w, s, root, from)
}
pub fn is_tag(w: &World, key: &str) -> bool {
    super::is_tag(w, key)
}
pub fn tag_index(w: &World, s: &str, root: u16, scope: Scope) -> Option<u16> {
    super::tag_index(w, s, root, scope)
}

pub fn roll_random_events(w: &mut World) {
    super::event_dispatch::roll_random_events(w)
}
