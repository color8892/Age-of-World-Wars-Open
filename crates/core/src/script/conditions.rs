use super::{ConditionResult, CountryFrom, Op, Scope, ScopeTrail, Script, ScriptValue, World, audit_unsupported, lower, variables, yes};
use crate::script::captured_army_leaders::condition_captured_army_leaders;
use crate::script::condition_mio;
use crate::script::conditions::relations_vars::condition_country_relations;
use crate::script::conditions::relations_vars::condition_scope_changes_and_characters;
use crate::script::conditions::relations_vars::condition_variables_and_flags;
use crate::script::conditions::scopes_basics::condition_country_basics;
use crate::script::conditions::scopes_basics::condition_doctrine_cipher_and_logic;
use crate::script::conditions::scopes_basics::condition_iteration_scopes;
use crate::script::conditions::stats_military::condition_country_stats;
use crate::script::conditions::stats_military::condition_military_and_buildings;
use crate::script::conditions::stats_military::condition_state_scope;
use crate::script::conditions_extra::condition_extra;
use crate::script::is_tag;
use crate::script::isolated_country_frame;
use crate::script::peace_context::condition_peace_context;
use crate::script::power_balance::condition_power_balance;
use crate::script::raids::condition_raids;
use crate::script::resolve_isolated_scope;
use crate::script::scope_country;
use crate::script::script_mio_ref;
use crate::script::special_projects::condition_special_projects;
use crate::sim::CountryId;

pub(in crate::script) mod relations_vars;
pub(in crate::script) mod scopes_basics;
pub(crate) mod stats_military;
mod stats_military_buildings;

pub(super) use aoww_script_ops::flow::SkipKeys;

/// Whether `script` holds for country `root` (all entries must hold):`Some`,
/// or `None` when it depends on conditions the interpreter does not model.
pub fn trigger(w: &World, script: &Script, root: u16) -> Option<bool> {
    all(w, script, root, Scope::Country(root))
}

/// Three-valued AND: false if any is false, else unknown if any is unknown.
/// `IF` / `ELSE_IF` / `ELSE` chains: only the branch whose limit holds counts.
pub(super) fn all(w: &World, s: &Script, root: u16, scope: Scope) -> Option<bool> {
    all_items(w, &s.items, SkipKeys::None, root, scope)
}

/// Three-valued OR.
pub(super) fn any(w: &World, s: &Script, root: u16, scope: Scope) -> Option<bool> {
    let _evaluation = variables::Evaluation::enter(w)?;
    aoww_script_ops::flow::any(s.items.iter().map(|i| condition(w, i.key.as_deref().unwrap_or(""), i.op, &i.value, root, scope)))
}

/// Whether country `c` has completed the focus with script id `id`.
pub(crate) fn completed_focus(w: &World, c: u16, id: &str) -> bool {
    let Some(t) = w.focus.tree.get(c as usize).copied().flatten() else { return false };
    focus_index(w, t, id).is_some_and(|i| w.focus.done.get(c as usize).and_then(|d| d.get(i)).copied().unwrap_or(false))
}

/// A trigger judged in country `scope`'s scope with `root` as ROOT.
pub(crate) fn trigger_in_country(w: &World, script: &Script, root: u16, scope: u16) -> Option<bool> {
    crate::script::conditions::all(w, script, root, Scope::Country(scope))
}

/// Evaluate a `modifier` block's items directly as a tri-state AND while skipping `factor` and `add` keys.
pub(crate) fn trigger_modifier_items(w: &World, items: &[crate::pdx::ScriptItem], root: u16) -> Option<bool> {
    all_items(w, items, SkipKeys::FactorAndAdd, root, Scope::Country(root))
}

pub(super) fn all_items(w: &World, items: &[crate::pdx::ScriptItem], skip: SkipKeys, root: u16, scope: Scope) -> Option<bool> {
    let _evaluation = variables::Evaluation::enter(w)?;
    let _scope = ScopeTrail::enter(scope);
    aoww_script_ops::flow::all_items(
        items,
        skip,
        || isolated_country_frame(w).is_some(),
        &mut |key, lk, i| condition_with_lower(w, key, lk, i.op, &i.value, root, scope),
        &mut |items, skip| all_items(w, items, skip, root, scope),
    )
}

#[path = "conditions/dispatch.rs"]
mod dispatch;
pub(super) use dispatch::condition;
use dispatch::condition_with_lower;

pub(crate) fn focus_index(w: &World, t: usize, id: &str) -> Option<usize> {
    if crate::cache_mode::bypassed() {
        return w.st.focus.trees.get(t)?.focuses.iter().position(|f| f.id == id);
    }
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::{Arc, Weak};

    struct FocusIndexCache {
        st: Weak<crate::sim::Static>,
        trees: Vec<Option<HashMap<String, usize>>>,
    }

    thread_local! {
        static FOCUS_INDEX_CACHE: RefCell<FocusIndexCache> = const {
            RefCell::new(FocusIndexCache { st: Weak::new(), trees: Vec::new() })
        };
    }

    FOCUS_INDEX_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let st_ptr = Arc::as_ptr(&w.st);
        if cache.st.strong_count() == 0 || !std::ptr::eq(cache.st.as_ptr(), st_ptr) {
            cache.st = Arc::downgrade(&w.st);
            cache.trees.clear();
            cache.trees.resize_with(w.st.focus.trees.len(), || None);
        }
        let tree_slot = cache.trees.get_mut(t)?;
        let map = tree_slot.get_or_insert_with(|| {
            let focuses = w.st.focus.trees.get(t).map(|tree| tree.focuses.as_slice()).unwrap_or(&[]);
            let mut m = HashMap::with_capacity(focuses.len());
            for (i, f) in focuses.iter().enumerate() {
                m.entry(f.id.clone()).or_insert(i);
            }
            m
        });
        map.get(id).copied()
    })
}

#[cfg(feature = "test-support")]
pub fn test_state_conditions(w: &World, s: &Script, state: usize) -> Option<bool> {
    all(w, s, 0, Scope::State(state))
}
