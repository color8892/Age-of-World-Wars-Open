use super::{
    CountryFrom, EffectCtx, NONE, Scope, ScopeTrail, Script, ScriptValue, World, audit_count, audit_detail_print, audit_detail_wanted,
    audit_unknown_count, audit_unsupported, lower, variables,
};
use crate::pdx::Op;
use crate::script::army_rewards::effect_army_rewards;
use crate::script::collaboration::effect_collaboration;
use crate::script::economic_rewards::effect_economic_rewards;
use crate::script::effects::country_military::effect_aces_and_border_wars;
use crate::script::effects::country_military::effect_country;
use crate::script::effects::country_military::effect_ideas;
use crate::script::effects::country_military::effect_leader_role;
use crate::script::effects::country_military::effect_military;
use crate::script::effects::country_military::effect_province_modifier;
use crate::script::effects::country_military::effect_states;
use crate::script::effects::country_military::effect_tech_sharing;
use crate::script::effects::diplomacy::effect_civil_war;
use crate::script::effects::diplomacy::effect_diplomacy;
use crate::script::effects::diplomacy::effect_exile;
use crate::script::effects::diplomacy::effect_market;
use crate::script::effects::diplomacy::effect_production_license;
use crate::script::effects::diplomacy::effect_recall_attache;
use crate::script::effects::scopes_misc::effect_events;
use crate::script::effects::scopes_misc::effect_other;
use crate::script::effects::scopes_misc::effect_scopes;
use crate::script::effects::scopes_misc::effect_variables;
use crate::script::effects_extra::effect_extra;
use crate::script::equipment_rewards::effect_equipment_rewards;
use crate::script::note_reward_failure;
use crate::script::occupation_thresholds::effect_condition_limit;
use crate::script::occupation_thresholds::occupation_callback_active;
use crate::script::occupation_thresholds::occupation_effect_scope;
use crate::script::power_balance::effect_power_balance;
use crate::script::raids::script_unit;
use crate::script::scorers::effect_country_scorer;
use crate::script::template_effects::effect_templates;
use crate::script::variables::world::effect_direct_state_modifier;
use crate::script::variables::world::effect_numeric_variable;
use crate::script::variables::world::script_number;
use crate::sim::state_recruitment::recruitment_source_signature;
use aoww_types::CountryId;

use aoww_script_ops::flow::script_may_affect_recruitment;

/// Runs an effect script for country `root`.
pub fn run_effects(w: &mut World, script: &Script, root: u16) {
    run_effects_batch(w, std::slice::from_ref(script), root);
}

pub(super) fn effects(w: &mut World, s: &Script, root: u16, scope: Scope) {
    effects_with_previous(w, s, root, scope, None);
}

fn effects_with_previous_tracked<F: FnMut(&World)>(
    w: &mut World,
    s: &Script,
    root: u16,
    scope: Scope,
    previous_state: Option<u32>,
    capture_before: &mut F,
) -> bool {
    let Some(_evaluation) = variables::Evaluation::enter(w) else {
        audit_unsupported("effect", "script_recursion_limit");
        return false;
    };
    let _scope = ScopeTrail::enter(scope);
    // Result of the last `if` / `else_if` in this block, for `else_if` / `else`.
    let mut chain = aoww_script_ops::flow::EffectChain::default();
    let mut ran_effect = false;
    for item in &s.items {
        let Some(key) = item.key.as_deref() else { continue };
        let v = &item.value;
        let lk = lower(key);
        if occupation_callback_active(w) && (item.op != Op::Eq || matches!(&*lk, "if" | "else_if" | "else") && v.as_block().is_none()) {
            audit_unsupported("effect", key);
            return ran_effect;
        }
        match &*lk {
            "if" | "else_if" | "else" => {
                let Some(b) = v.as_block() else { continue };
                let run = match chain.select(&lk, || effect_condition_limit(w, b, root, scope)) {
                    Ok(run) => run,
                    Err(reason) => {
                        audit_unsupported("effect", reason);
                        return ran_effect;
                    }
                };
                if run {
                    ran_effect |= effects_with_previous_tracked(w, b, root, scope, previous_state, capture_before);
                }
            }
            _ => {
                chain = Default::default();
                if &*lk != "limit" {
                    ran_effect = true;
                    capture_before(w);
                }
                effect(w, key, v, root, scope, previous_state);
            }
        }
    }
    ran_effect
}

pub(super) fn effect(w: &mut World, key: &str, v: &ScriptValue, root: u16, scope: Scope, previous_state: Option<u32>) {
    // `AOWW_SCRIPT_AUDIT_DETAIL=key,key`: print the first rejected uses of those effects.
    let detail = audit_detail_wanted(key).then(|| audit_unknown_count(key));
    effect_inner(w, key, v, root, scope, previous_state);
    if let Some(before) = detail
        && audit_unknown_count(key) > before
    {
        audit_detail_print(key, &format!("{scope:?} root {}: {v:?}", root));
    }
}

pub(crate) fn run_effects_batch(world: &mut World, scripts: &[Script], root: u16) {
    if scripts.is_empty() {
        return;
    }
    let profiling = crate::sim::hot_profile::runtime_enabled();
    let mut cached_before = None;
    for script in scripts {
        if !script_may_affect_recruitment(script) {
            let body = profiling.then(|| crate::sim::hot_profile::named("run_effects: effects body"));
            effects_with_previous_tracked(world, script, root, Scope::Country(root), None, &mut |_| {});
            drop(body);
            continue;
        }
        let mut recruitment_before = cached_before.take();
        let body = profiling.then(|| crate::sim::hot_profile::named("run_effects: effects body"));
        let mut capture = |w: &World| {
            if recruitment_before.is_none() {
                let before = profiling.then(|| crate::sim::hot_profile::named("run_effects: signature before"));
                recruitment_before = Some(recruitment_source_signature(w));
                drop(before);
            }
        };
        let ran_effect =
            crate::script::effect_dispatch::effects_with_previous_tracked(world, script, root, Scope::Country(root), None, &mut capture);
        drop(body);
        if !ran_effect {
            cached_before = recruitment_before;
            continue;
        }
        let Some(recruitment_before) = recruitment_before else {
            continue;
        };
        let after = profiling.then(|| crate::sim::hot_profile::named("run_effects: signature after"));
        let recruitment_after = recruitment_source_signature(world);
        let changed = recruitment_after != recruitment_before;
        drop(after);
        if changed {
            if let Err(reason) = crate::sim::state_recruitment::reconcile_state_recruitment(world) {
                note_reward_failure(world, CountryId(root), &reason);
            }
        } else {
            cached_before = Some(recruitment_after);
        }
    }
}

/// Applies vanilla's instant `build_railway` script effect to the live
/// railway graph. Existing edges gain the requested number of levels;
/// newly connected adjacent land provinces start at that level.
pub(super) fn build_railway(w: &mut World, block: &Script) {
    let field = |name: &str| {
        block.items.iter().find(|item| item.key.as_deref().is_some_and(|key| key.eq_ignore_ascii_case(name))).map(|item| &item.value)
    };
    let Some(path_block) = field("path").and_then(ScriptValue::as_block) else { return };
    let path: Option<Vec<u32>> = path_block
        .values()
        .map(|value| {
            let number = value.as_f64()?;
            (number.is_finite() && number >= 0.0 && number <= u32::MAX as f64 && number.fract() == 0.0)
                .then(|| aoww_types::cast::f64_to_u32(number))
        })
        .collect();
    let Some(path) = path else { return };
    if path.len() < 2 {
        return;
    }

    let requested = field("level").and_then(ScriptValue::as_f64).unwrap_or(1.0);
    if !requested.is_finite() || requested <= 0.0 || requested.fract() != 0.0 {
        return;
    }
    let max_level = w.st.defines.max_railway_level;
    let increment = aoww_types::cast::f64_to_u8(requested.min(max_level as f64));
    if increment == 0 {
        return;
    }

    crate::sim::supply::railway::raise_railway_path(w, &path, increment);
}

pub(super) fn effects_with_previous(w: &mut World, s: &Script, root: u16, scope: Scope, previous_state: Option<u32>) {
    crate::script::effect_dispatch::effects_with_previous_tracked(w, s, root, scope, previous_state, &mut |_| {});
}

pub(super) fn effect_inner(w: &mut World, key: &str, v: &ScriptValue, root: u16, scope: Scope, previous_state: Option<u32>) {
    if occupation_effect_scope(w, key, v, root, scope, previous_state) {
        return;
    }
    let _mio_from =
        if let Scope::Mio(m) = scope { Some(CountryFrom::enter(w, CountryId(crate::sim::mio::mio_country(w, m)))) } else { None };
    let before = if super::audit_policy() {
        audit_count("effect_invoked", key);
        (!super::audit_counts_only()).then(|| crate::sim::world_day::checksum(w))
    } else {
        None
    };
    let nested_previous_state = match scope {
        Scope::State(i) => w.st.states.get(i).map(|s| s.id),
        _ => previous_state,
    };
    let num = script_number(w, v, root, scope);
    // `add_planning = N` gives a commander planning skill points.
    if let (Scope::Character(ch), "add_planning") = (scope, key) {
        if let Some(n) = num {
            crate::sim::leaders::add_leader_skill(w, ch, 2, aoww_types::cast::f64_to_i32(n));
        }
        return;
    }
    let country = match scope {
        Scope::Country(c) => c,
        Scope::State(i) => w.state_owner.get(i).map_or(super::NONE, |id| id.raw()),
        Scope::Character(ch) => crate::script::character_country(w, ch),
        Scope::Mio(m) => crate::sim::mio::mio_country(w, m),
        Scope::Unit(id) => script_unit(w, id).map_or(NONE, |d| d.owner.raw()),
    };
    if try_early_intel_and_diplomacy_effect(w, key, v, root, scope, CountryId(country), before)
        || try_early_building_and_doctrine_effect(w, key, v, root, scope, CountryId(country), before)
    {
        return;
    }
    // Effect keys appear in either case in the vanilla data (`IF`,
    // `ADD_IDEAS`); the arms below are lowercase. Names that keep their
    // case — country tags, characters, `var:` — are matched on `key`.
    let lk = lower(key);
    let ctx = EffectCtx { key, lk: &lk, v, root, scope, previous_state, nested_previous_state, num, country };
    if try_domain_effect(w, &ctx, before) || try_scope_and_mio_effect(w, key, &lk, v, root, scope, previous_state, CountryId(country)) {
        return;
    }
    dispatch_named_effect(w, &ctx);
    if let Some(before) = before
        && crate::sim::world_day::checksum(w) != before
    {
        audit_count("changed_effect", key);
    }
}

mod helpers;
use helpers::*;

#[path = "effect_dispatch/named.rs"]
mod named;
use named::dispatch_named_effect;
