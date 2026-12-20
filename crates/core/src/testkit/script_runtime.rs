//! Private operations exercised by the standalone script tests.
use super::{CommandError, CountryId, EffectCtx, IsolatedScopeFrame, Scope, Script, ScriptValue, World};

pub use super::peace_context::Context;
use crate::sim::raids::RaidContext;
use crate::sim::special_projects::SpCtx;

pub fn ai_option(world: &mut World, e: u32, c: u16, from: u16) -> Option<usize> {
    super::event_dispatch::ai_option(world, e, c, from)
}

pub fn bypass_focus(w: &mut World, owner: CountryId, index: u16) -> Result<(), CommandError> {
    super::bypass_focus(w, owner, index)
}

pub fn current_from_country(w: &World) -> u16 {
    super::scope::current_from_country(w)
}

pub fn current_raid_context(w: &World) -> Option<RaidContext> {
    super::raids::current_raid_context(w)
}

pub fn current_sp_context(w: &World) -> Option<SpCtx> {
    super::special_projects::current_sp_context(w)
}

pub fn fire_hourly_events(w: &mut World, hour: u64) {
    super::event_timing::fire_hourly_events(w, hour)
}

pub fn historical_focus_plan(w: &World, c: u16) -> Option<&[String]> {
    super::historical_focus_plan(w, c)
}

pub fn isolated_country_frame(w: &World) -> Option<Option<u16>> {
    super::scope::isolated_country_frame(w)
}

pub fn isolated_scope_frame(w: &World) -> Option<IsolatedScopeFrame> {
    super::scope::isolated_scope_frame(w)
}

pub fn clamp_country_variable_updates(w: &World, v: &ScriptValue, updates: &[(u16, String, Option<f64>)]) -> Vec<Option<Option<i64>>> {
    let ctx = EffectCtx {
        key: "clamp_variable",
        lk: "clamp_variable",
        v,
        root: 0,
        scope: Scope::Country(0),
        previous_state: None,
        nested_previous_state: None,
        num: None,
        country: 0,
    };
    super::variables::raw_variables::native_country_variable_updates(w, &ctx, updates)
}

pub fn next_script_event_deadline(w: &World, after: u64) -> Option<u64> {
    super::event_timing::next_script_event_deadline(w, after)
}

pub use super::occupation_thresholds::occupation_threshold_trigger;

pub fn peace_context(w: &World) -> Option<Context> {
    super::peace_context::peace_context(w)
}

pub fn previous_scope(w: &World, scope: Scope) -> Option<Scope> {
    super::scope::previous_scope(w, scope)
}

pub fn queue_daily_script_event(w: &mut World, event: u32, country: CountryId, from: u16) {
    super::event_sources::queue_daily_script_event(w, event, country, from)
}

pub fn record_event_source(w: &mut World, queue: u8, country: CountryId, index: usize, state: Option<usize>) {
    super::event_sources::record_event_source(w, queue, country, index, state)
}

pub fn record_unknown_effect(key: &str) {
    super::occupation_thresholds::record_unknown_effect(key)
}

pub fn release_country(w: &mut World, owner: CountryId, target: u16, puppet: bool) -> bool {
    super::territory::release_country(w, owner, target, puppet)
}

pub fn reset_script_event_sources(w: &mut World, country: CountryId) {
    super::event_sources::reset_script_event_sources(w, country)
}

pub fn schedule_country_event(w: &mut World, v: &ScriptValue, from: u16, country: CountryId) -> bool {
    super::event_timing::schedule_country_event(w, v, from, country)
}

pub fn script_array_value(w: &World, token: &str, root: u16, scope: Scope) -> Option<String> {
    super::mio_and_arrays::script_array_value(w, token, root, scope)
}

pub fn script_number(w: &World, value: &ScriptValue, root: u16, scope: Scope) -> Option<f64> {
    super::variables::world::script_number(w, value, root, scope)
}

pub fn state_arg_in(w: &World, v: &ScriptValue, root: u16, scope: Scope) -> Option<usize> {
    super::mio_and_arrays::state_arg_in(w, v, root, scope)
}

pub fn temp_array(name: &str) -> Option<Vec<String>> {
    super::variables::temp_array(name)
}

pub fn trigger_with_isolated_countries(w: &World, script: &Script, root: u16, from: Option<u16>) -> Option<bool> {
    super::scope::trigger_with_isolated_countries(w, script, root, from)
}

pub fn trigger_with_isolated_state_countries(w: &World, script: &Script, state: usize, from: u16, from_from: u16) -> Option<bool> {
    super::scope::trigger_with_isolated_state_countries(w, script, state, from, from_from)
}

pub fn variable_updates(w: &World, key: &str, v: &ScriptValue, root: u16, scope: Scope) -> Option<Vec<(u16, String, Option<f64>)>> {
    super::variables::world::variable_updates(w, key, v, root, scope)
}

pub use super::occupation_thresholds::{EffectCapture, OccupationScope, WorldThresholdHooks};
pub use super::peace_context::Invocation;
pub use super::scope::{CountryFrom, IsolatedCountries, ScopeTrail};
pub const PLAYER: u8 = super::event_sources::PLAYER;
pub mod variables {
    pub use super::super::contract::{store_temp, temp};
    pub use super::super::variables::{Evaluation, IsolatedEvaluation};
    pub use super::temp_array;
}

pub fn bind_occupation(scope: OccupationScope, w: &World) -> Option<IsolatedCountries> {
    scope.bind(w).map(|(guard, _, _)| guard)
}

pub fn focus_index(w: &World, t: usize, id: &str) -> Option<usize> {
    super::conditions::focus_index(w, t, id)
}
pub fn surrender_progress_value(w: &World, c: u16) -> f64 {
    super::conditions::stats_military::surrender_progress_value(w, c)
}
pub fn scorer_targets(w: &World, block: &Script, root: u16, owner: CountryId) -> Option<std::collections::BTreeSet<u16>> {
    super::scorers::scorer_targets(w, block, root, owner)
}

pub use super::variables::with_borrowed_frames;
pub fn evaluation_frames_empty() -> bool {
    super::variables::evaluation_frames_empty()
}
pub fn independent_modifier_reads() -> bool {
    super::independent_modifier_reads()
}
pub fn audit_enabled() -> Option<&'static bool> {
    super::SCRIPT_AUDIT_ENABLED.get()
}
pub fn audit_count(kind: &str, key: &str) {
    super::audit_count(kind, key)
}
pub fn audit_counts() -> Option<std::collections::BTreeMap<(String, String), u64>> {
    super::SCRIPT_AUDIT.get().map(|counts| counts.lock().unwrap().clone())
}
pub fn all(w: &World, s: &Script, root: u16, scope: Scope) -> Option<bool> {
    super::conditions::all(w, s, root, scope)
}
pub fn any(w: &World, s: &Script, root: u16, scope: Scope) -> Option<bool> {
    super::conditions::any(w, s, root, scope)
}
#[derive(Debug, PartialEq, Eq)]
pub enum ConditionResult {
    Unhandled,
    Handled(Option<bool>),
}
macro_rules! dispatch_probe {
    ($path:path, $name:ident) => {
        pub fn $name(w: &World, key: &str, lk: &str, op: super::Op, v: &ScriptValue, root: u16, scope: Scope) -> ConditionResult {
            match $path(w, key, lk, op, v, root, scope) {
                super::ConditionResult::Unhandled => ConditionResult::Unhandled,
                super::ConditionResult::Handled(value) => ConditionResult::Handled(value),
            }
        }
    };
}
dispatch_probe!(super::conditions::relations_vars::condition_country_relations, condition_country_relations);
dispatch_probe!(super::conditions::relations_vars::condition_scope_changes_and_characters, condition_scope_changes_and_characters);
dispatch_probe!(super::conditions::relations_vars::condition_variables_and_flags, condition_variables_and_flags);
dispatch_probe!(super::conditions::scopes_basics::condition_country_basics, condition_country_basics);
dispatch_probe!(super::conditions::scopes_basics::condition_doctrine_cipher_and_logic, condition_doctrine_cipher_and_logic);
dispatch_probe!(super::conditions::scopes_basics::condition_iteration_scopes, condition_iteration_scopes);
dispatch_probe!(super::conditions::stats_military::condition_country_stats, condition_country_stats);
dispatch_probe!(super::conditions::stats_military::condition_military_and_buildings, condition_military_and_buildings);
dispatch_probe!(super::conditions::stats_military::condition_state_scope, condition_state_scope);
dispatch_probe!(super::conditions_extra::condition_extra, condition_extra);
