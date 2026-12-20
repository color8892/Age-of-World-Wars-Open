//! Interpreter for the game's trigger and effect scripts (the subset focus
//! trees use most), run against the simulated world.
//!
//! Triggers are three-valued: a condition the interpreter does not model is
//! unknown, and callers decide what unknown means (`available`: allowed, so
//! unknown conditions never lock the player out; `bypass`: not skipped).
//! Effects it does not know are skipped.

use crate::country_ai::Ideology;
use crate::pdx::{Op, Script, ScriptValue};
use crate::script::variables::world::script_number;
use crate::sim::CommandError;
use crate::sim::world_map_state::province_has_core;
use aoww_types::CountryId;
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

/// Helper dispatch must distinguish an unknown answer from an unrecognized key/scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConditionResult {
    Unhandled,
    Handled(Option<bool>),
}

impl ConditionResult {
    /// Keep an arm's `?` and early returns local to its three-valued answer.
    fn handled(evaluate: impl FnOnce() -> Option<bool>) -> Self {
        Self::Handled(evaluate())
    }
}

static SCRIPT_AUDIT: OnceLock<Mutex<BTreeMap<(String, String), u64>>> = OnceLock::new();
static SCRIPT_AUDIT_ENABLED: OnceLock<bool> = OnceLock::new();

fn audit_counts_only() -> bool {
    static COUNTS_ONLY: OnceLock<bool> = OnceLock::new();
    *COUNTS_ONLY.get_or_init(|| std::env::var("AOWW_SCRIPT_AUDIT").as_deref() == Ok("counts"))
}

/// A caller may reuse or distribute a modifier read only when there is
/// no temporary scope to update and auditing is known to be disabled.
/// Leave audit initialization and the first read to the interpreter.
pub(crate) fn independent_modifier_reads() -> bool {
    !crate::cache_mode::bypassed() && SCRIPT_AUDIT_ENABLED.get().copied() == Some(false) && variables::evaluation_frames_empty()
}

/// Read `AOWW_SCRIPT_AUDIT` once and fix the audit policy for the process.
fn audit_policy() -> bool {
    *SCRIPT_AUDIT_ENABLED.get_or_init(|| std::env::var_os("AOWW_SCRIPT_AUDIT").is_some())
}

/// Fix the audit policy at process start. Until it is known,
/// `independent_modifier_reads` stays false and every caller that would
/// distribute modifier reads runs serially; a world that never runs an
/// effect (an own pack's bench) otherwise never reaches those paths.
/// The policy is the same value the first effect would read, so results
/// do not change.
pub fn init_audit_policy() {
    audit_policy();
}

fn audit_count(kind: &str, key: &str) {
    if !audit_policy() {
        return;
    }
    let counts = SCRIPT_AUDIT.get_or_init(|| Mutex::new(BTreeMap::new()));
    if let Ok(mut counts) = counts.lock() {
        *counts.entry((kind.to_owned(), key.to_owned())).or_default() += 1;
    }
}

/// Whether `AOWW_SCRIPT_AUDIT_DETAIL` (comma-separated keys, with `AOWW_SCRIPT_AUDIT`) names `key`.
fn audit_detail_wanted(key: &str) -> bool {
    static KEYS: OnceLock<Vec<String>> = OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        std::env::var("AOWW_SCRIPT_AUDIT_DETAIL").map(|v| v.split(',').map(|k| k.trim().to_ascii_lowercase()).collect()).unwrap_or_default()
    });
    !keys.is_empty() && keys.iter().any(|k| k.eq_ignore_ascii_case(key))
}

fn audit_unknown_count(key: &str) -> u64 {
    SCRIPT_AUDIT
        .get()
        .and_then(|c| {
            c.lock().ok().map(|c| {
                ["unknown_effect", "rejected_effect"]
                    .iter()
                    .map(|kind| c.get(&(kind.to_string(), key.to_owned())).copied().unwrap_or(0))
                    .sum()
            })
        })
        .unwrap_or(0)
}

/// The first 10 rejected uses of each detailed key, on stderr.
fn audit_detail_print(key: &str, text: &str) {
    static SEEN: OnceLock<Mutex<BTreeMap<String, u32>>> = OnceLock::new();
    let Ok(mut seen) = SEEN.get_or_init(Default::default).lock() else { return };
    let n = seen.entry(key.to_owned()).or_default();
    *n += 1;
    if *n <= 10 {
        let text: String = text.chars().take(600).collect();
        diag!("audit detail {key}: {text}");
    }
}

fn audit_rejected_effect(key: &str) {
    // A recognized but rejected edit still invalidates an atomic occupation callback.
    occupation_thresholds::record_unknown_effect(key);
    audit_count("rejected_effect", key);
}

pub(crate) fn audit_unsupported(kind: &str, key: &str) {
    if kind == "effect" {
        occupation_thresholds::record_unknown_effect(key);
    }
    audit_count(if kind == "trigger" { "unknown_trigger" } else { "unknown_effect" }, key);
}

/// War-goal ids are case-sensitive. Only an absent `type` is a legacy
/// untyped grant/cancellation; malformed or duplicate fields must not turn
/// into permanent rights or cancel every type on the target.
fn wargoal_effect_args(v: &ScriptValue) -> Option<(&str, Option<&str>)> {
    let b = v.as_block()?;
    let mut targets = b.items.iter().filter(|i| i.key.as_deref() == Some("target"));
    let target = targets.next()?;
    if target.op != Op::Eq || targets.next().is_some() {
        return None;
    }
    let target = target.value.as_str().filter(|s| !s.trim().is_empty())?;
    let mut kinds = b.items.iter().filter(|i| i.key.as_deref() == Some("type"));
    let kind = match kinds.next() {
        None => None,
        Some(item) => {
            if item.op != Op::Eq || kinds.next().is_some() {
                return None;
            }
            Some(item.value.as_str().filter(|s| !s.trim().is_empty())?)
        }
    };
    Some((target, kind))
}

/// The effect has its own duration contract: omitted/zero `expire` is
/// permanent, independently of the named war-goal type's justification term.
fn wargoal_effect_duration(v: &ScriptValue) -> Option<u32> {
    let b = v.as_block()?;
    let mut durations = b.items.iter().filter(|i| i.key.as_deref() == Some("expire"));
    let Some(item) = durations.next() else { return Some(0) };
    if item.op != Op::Eq || durations.next().is_some() {
        return None;
    }
    item.value.as_str()?.parse::<u32>().ok()
}

/// Relevant rewards must report a rejected semantic operation even without audit mode.
pub(crate) fn report_reward_failure(key: &str) {
    static REPORTED: OnceLock<Mutex<std::collections::BTreeSet<String>>> = OnceLock::new();
    if let Ok(mut seen) = REPORTED.get_or_init(Default::default).lock()
        && seen.insert(key.to_owned())
    {
        diag!("script reward not applied: {key} (unsupported parameters, scope or simulation semantics)");
    }
    audit_unsupported("effect", key);
}

/// Bounded transient diagnostics, exposed by snapshots without changing game saves.
pub(crate) fn note_reward_failure(w: &mut World, country: CountryId, key: &str) {
    report_reward_failure(key);
    if w.event_queue.script_reward_failures.iter().any(|(c, k)| *c == country && k == key) {
        return;
    }
    if w.event_queue.script_reward_failures.len() >= 64 {
        w.event_queue.script_reward_failures.remove(0);
    }
    w.event_queue.script_reward_failures.push((country.raw(), key.to_owned()));
}

pub fn print_script_audit() {
    let Some(counts) = SCRIPT_AUDIT.get() else { return };
    let Ok(counts) = counts.lock() else { return };
    let mut ranked: Vec<_> = counts.iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    // `AOWW_SCRIPT_AUDIT_TOP=800` lists more than the default 50.
    let top = std::env::var("AOWW_SCRIPT_AUDIT_TOP").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(50);
    let mode =
        if audit_counts_only() { "counts only, changed_effect not measured" } else { "changed_effect means the world checksum changed" };
    eprintln!("\nScript calls by classification (top {top}; {mode}):");
    for ((kind, key), count) in ranked.into_iter().take(top) {
        eprintln!("  {count:>9} {kind:>7} {key}");
    }
}
use crate::sim::{ConscriptionLaw, NONE, OFFSITE_CIV, OFFSITE_MIL, World, offsite_column};

thread_local! {
    static ON_ACTION_STATE: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
}

/// Invocation-local FROM.FROM for state-control hooks; nested hooks restore it.
pub struct OnActionStateContext(Option<(usize, usize)>);
impl OnActionStateContext {
    pub fn enter(world: &World, state: Option<usize>) -> Self {
        Self(ON_ACTION_STATE.with(|slot| slot.replace(state.map(|i| (world as *const World as usize, i)))))
    }
}
impl Drop for OnActionStateContext {
    fn drop(&mut self) {
        ON_ACTION_STATE.with(|slot| slot.set(self.0));
    }
}

/// Everything an effect handler needs about the effect being run.
#[derive(Clone, Copy)]
struct EffectCtx<'a> {
    key: &'a str,
    /// `key` lowercased; the handlers match on this.
    lk: &'a str,
    v: &'a ScriptValue,
    root: u16,
    scope: Scope,
    previous_state: Option<u32>,
    nested_previous_state: Option<u32>,
    num: Option<f64>,
    country: u16,
}

mod army_rewards;
pub(crate) mod captured_army_leaders;
mod catalog_buildings;
mod collaboration;
pub(crate) mod conditions_extra;
mod economic_rewards;
mod effects;
pub(crate) mod effects_extra;
mod equipment_rewards;
pub mod event_sources;
pub(crate) mod event_timing;
mod loops;
mod navy_leaders;
mod nuclear;
pub(crate) mod occupation_thresholds;
#[cfg(feature = "test-support")]
pub use occupation_thresholds::{OccupationScope, occupation_threshold_trigger};
pub(crate) mod operatives;
pub(crate) mod peace_context;
mod power_balance;
pub mod raids;
mod scorers;
pub mod special_projects;
pub(crate) mod targeted_invocation;

mod targeted_runtime;
mod technology;
mod template_effects;
pub(crate) mod variables;

mod mio_and_arrays;
mod scope;
pub use mio_and_arrays::mio_trigger;
pub(crate) use mio_and_arrays::*;
pub(crate) use scope::*;
pub use scope::{OperationCountries, current_from_from_state, current_from_state, trigger_with_operation_countries};

pub(crate) fn country_script_number(w: &World, value: &ScriptValue, country: CountryId) -> Option<f64> {
    script_number(w, value, country.raw(), Scope::Country(country.raw()))
}

/// A repeatable stand-in for a random roll: only the day and the country go
/// in, so the same game always makes the same choices — including after a
/// save is loaded, which an unsaved RNG would not.
/// The result is uniform in `0..2^31`.
fn stable_roll(day: u32, country: CountryId, salt: u32) -> i64 {
    let keys = [u64::from(day), u64::from(country.raw()), u64::from(salt)];
    aoww_types::cast::to_i64(aoww_types::rng::roll(aoww_types::rng::Stream::ScriptEffect, &keys) >> 33)
}

pub(crate) use aoww_script_ops::numeric::cmp;

/// `s` in lowercase, allocating only when it has capitals (script keys
/// are mostly lowercase already, and this runs for every trigger item).
use aoww_script_ops::flow::lower;

fn canonical_autonomy_id(id: &str) -> String {
    let id = id.trim().to_ascii_lowercase();
    if id.starts_with("autonomy_") { id } else { format!("autonomy_{id}") }
}

fn yes(v: &ScriptValue) -> bool {
    v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("yes"))
}

/// Days since 1936.1.1 of a `YYYY.M.D` date on the game's 365-day calendar.
pub(crate) fn date_day(s: &str) -> Option<i64> {
    let mut it = s.split('.').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next().flatten().unwrap_or(1), it.next().flatten().unwrap_or(1));
    const MONTH_START: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    Some((y - 1936) * 365 + MONTH_START.get(aoww_types::cast::to_usize(m.clamp(1, 12) - 1)).copied().unwrap_or(0) + d - 1)
}

fn continent_id(name: &str) -> Option<u16> {
    match name.to_ascii_lowercase().as_str() {
        "europe" => Some(1),
        "north_america" => Some(2),
        "south_america" => Some(3),
        "australia" | "oceania" => Some(4),
        "africa" => Some(5),
        "asia" => Some(6),
        "middle_east" => Some(7),
        _ => None,
    }
}

pub use aoww_world::inspection::state_by_id;

/// Whether the focus's `available` trigger holds (no trigger: yes).
pub fn focus_allowed(w: &World, c: u16, f: &crate::focus::Focus) -> bool {
    (f.available_if_capitulated
        || (!w.war.peace_capitulated.get(c as usize).copied().unwrap_or(false) && crate::sim::exile::exile_host(w, c).is_none()))
        && f.available.as_ref().is_none_or(|s| conditions::trigger(w, s, c) == Some(true))
}

pub fn can_bypass_focus(w: &World, owner: CountryId, index: u16) -> Result<(), String> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err("living focus owner required".into());
    }
    let tree = w.focus.tree.get(owner.index()).copied().flatten().and_then(|t| w.st.focus.trees.get(t)).ok_or("focus tree missing")?;
    let f = tree.focuses.get(index as usize).ok_or("focus index missing")?;
    if w.focus.done.get(owner.index()).is_none_or(|done| !crate::focus::available(&tree.focuses, done, None, index))
        || !focus_bypassed(w, owner.raw(), f)
    {
        return Err("focus bypass condition or structural prerequisites unmet or unresolved".into());
    }
    Ok(())
}

/// Whether the focus's `bypass` trigger holds (it is then skipped).
pub(crate) fn focus_bypassed(w: &World, c: u16, f: &crate::focus::Focus) -> bool {
    f.bypass.as_ref().is_some_and(|s| !s.items.is_empty() && crate::script::conditions::trigger(w, s, c) == Some(true))
        || (f.bypass_if_unavailable && f.available.as_ref().is_some_and(|s| crate::script::conditions::trigger(w, s, c) == Some(false)))
}

pub(crate) fn bypass_focus(w: &mut World, owner: CountryId, index: u16) -> Result<(), CommandError> {
    crate::script::can_bypass_focus(w, owner, index).map_err(|reason| match reason.as_str() {
        "focus tree missing" | "focus index missing" => CommandError::not_found(reason),
        _ => CommandError::forbidden(reason),
    })?;
    let Some(tree_id) = w.focus.tree.get(owner.index()).copied().flatten() else {
        return Err(CommandError::Invalid("focus tree missing"));
    };
    let effect = w.st.focus.trees.get(tree_id).and_then(|t| t.focuses.get(index as usize)).and_then(|f| f.bypass_effect.clone());
    if let Some(slot) = w.focus.done.get_mut(owner.index()).and_then(|done| done.get_mut(index as usize)) {
        *slot = true;
    }
    if let Some(cur) = w.focus.current.get_mut(owner.index())
        && cur.is_some_and(|(f, _)| f == index)
    {
        *cur = None;
    }
    if let Some(effect) = effect {
        crate::script::effect_dispatch::run_effects(w, &effect, owner.raw());
    }
    Ok(())
}

fn shares_border(w: &World, c1: u16, c2: u16) -> bool {
    for (i, &owner) in w.state_owner.iter().enumerate() {
        let Some(state) = w.st.states.get(i) else { continue };
        let cap = state.capital as usize;
        if owner != c1 && w.controller.get(cap).is_none_or(|&c| c != c1) {
            continue;
        }
        for &p in &state.provinces {
            if !w.st.is_land(p as usize) {
                continue;
            }
            for &q in w.st.map.neighbors(p as usize) {
                if w.st.is_land(q as usize)
                    && let Some(&ctrl) = w.controller.get(q as usize)
                    && (ctrl == c2 || (province_has_core(w, CountryId(c2), q as usize) && ctrl == NONE))
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Precomputes `shares_border(c1, c2)` for every `c2 < n_countries` in a single scan.
fn border_countries(w: &World, c1: u16) -> Vec<bool> {
    let n = w.st.n_countries;
    let mut borders = vec![false; n];
    for (i, &owner) in w.state_owner.iter().enumerate() {
        let Some(state) = w.st.states.get(i) else { continue };
        let cap = state.capital as usize;
        if owner != c1 && w.controller.get(cap).is_none_or(|&c| c != c1) {
            continue;
        }
        for &p in &state.provinces {
            if !w.st.is_land(p as usize) {
                continue;
            }
            for &q in w.st.map.neighbors(p as usize) {
                let q_idx = q as usize;
                if !w.st.is_land(q_idx) {
                    continue;
                }
                let Some(&ctrl) = w.controller.get(q_idx) else { continue };
                if ctrl == NONE {
                    if let Some(state) = crate::sim::world_map_state::state_of_province(w, q)
                        && let Some(cores) = w.state_grid.state_cores.get(state)
                    {
                        for &c2 in cores {
                            if let Some(slot) = borders.get_mut(c2 as usize) {
                                *slot = true;
                            }
                        }
                    }
                } else if let Some(slot) = borders.get_mut(ctrl.index()) {
                    *slot = true;
                }
            }
        }
    }
    borders
}

/// Existing native historical priorities apply only while all live gates hold.
pub(crate) fn historical_focus_plan(w: &World, c: u16) -> Option<&[String]> {
    let tag = w.st.tags.get(c as usize)?;
    if let Some(plans) = w.st.focus.historical_plan_definitions.get(tag) {
        plans
            .iter()
            .find(|p| {
                p.allowed.as_ref().is_none_or(|s| crate::script::conditions::trigger(w, s, c) == Some(true))
                    && p.enable.as_ref().is_none_or(|s| crate::script::conditions::trigger(w, s, c) == Some(true))
                    && p.abort.as_ref().is_none_or(|s| crate::script::conditions::trigger(w, s, c) == Some(false))
            })
            .map(|p| p.focuses.as_slice())
    } else {
        w.st.focus.historical_plans.get(tag).map(Vec::as_slice)
    }
}

fn weighted_option(options: &[(usize, f64)], roll: f64) -> Option<usize> {
    let total: f64 = options.iter().map(|&(_, w)| w).sum();
    if total <= 0.0 {
        return options.first().map(|&(i, _)| i);
    }

    let mut target = roll * total;
    let mut last = None;
    for &(i, weight) in options {
        if weight <= 0.0 {
            continue;
        }
        last = Some(i);
        if target < weight {
            return Some(i);
        }
        target -= weight;
    }
    last
}

/// The roll in `[0, 1)` for script event `event` firing for `country` on `day`
/// (mean-time-to-happen and `random` triggers).
pub(crate) fn random_event_roll(day: u32, event: u32, country: CountryId) -> f64 {
    aoww_types::rng::unit(aoww_types::rng::Stream::ScriptEvent, &[u64::from(day), u64::from(event), u64::from(country.raw())])
}

pub mod conditions;
pub mod effect_dispatch;
pub mod event_dispatch;
pub mod territory;

#[cfg(feature = "test-support")]
pub mod contract {
    pub use super::contract_hooks::*;
    use super::{CountryId, EffectCtx, Script, ScriptValue, World, collaboration, conditions, variables};
    pub fn evaluation(w: &World) -> Option<impl Drop + use<>> {
        variables::Evaluation::enter(w)
    }
    pub fn country_tag_index(w: &World, s: &str, root: u16, country: CountryId) -> Option<u16> {
        tag_index(w, s, root, Scope::Country(country.raw()))
    }
    pub fn trigger_in_country(w: &World, script: &Script, root: u16, country: CountryId) -> Option<bool> {
        conditions::trigger_in_country(w, script, root, country.raw())
    }
    pub fn state_recruitment_modifier(w: &World, holder: CountryId, state: usize) -> Option<f64> {
        variables::world::state_recruitment_modifier(w, holder, state)
    }
    pub enum CollaborationScope {
        Country(u16),
        State(usize),
    }
    pub fn apply_collaboration(w: &mut World, key: &str, v: &ScriptValue, root: u16, scope: CollaborationScope) {
        let scope = match scope {
            CollaborationScope::Country(c) => Scope::Country(c),
            CollaborationScope::State(s) => Scope::State(s),
        };
        collaboration::effect_collaboration(
            w,
            &EffectCtx { key, lk: key, v, root, scope, previous_state: None, nested_previous_state: None, num: None, country: root },
        );
    }
}

#[cfg(feature = "test-support")]
#[path = "testkit/script_contract.rs"]
mod contract_hooks;

#[cfg(feature = "test-support")]
#[path = "testkit/script_runtime.rs"]
pub mod test_runtime;
