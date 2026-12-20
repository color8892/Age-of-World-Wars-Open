//! Typed operative/operation frames for native La Resistance hooks and events.
//! Country atoms reuse the country interpreter; control flow and bindings stay in this frame.
use super::{BTreeMap, NONE, Scope, Script, ScriptValue, World, audit_unsupported};
use crate::script::country_script_number;
use crate::script::state_scope_trigger;
use crate::script::trigger_with_country_from;
use crate::sim::CountryId;
use crate::sim::operative_events::add_operative_actor_nationality;
use crate::sim::operative_events::add_operative_actor_trait;
use crate::sim::operative_events::capture_operative_actor_with_options;
use crate::sim::operative_events::disable_operative_actor;
use crate::sim::operative_events::enqueue_operative_event;
use crate::sim::operative_events::ensure_operative_actor;
use crate::sim::operative_events::kill_operative_actor;
use crate::sim::operative_events::operative_actor;
use crate::sim::operative_events::operative_actor_position;
use crate::sim::operative_events::set_operative_actor_flag;
use crate::sim::operative_events::turn_operative_actor;
use crate::sim::operative_events::{OperativeActorId, OperativeHookFrame};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum OperativeScriptScope {
    Operative(OperativeActorId),
    Operation,
    Country(u16),
    State(u32),
}
struct OperativeScriptContext {
    frame: OperativeHookFrame,
    scope: OperativeScriptScope,
    temp: BTreeMap<(OperativeScriptScope, String), f64>,
    roll_index: u32,
    negative_status_factor: f64,
}
impl OperativeScriptContext {
    fn new(frame: OperativeHookFrame) -> Self {
        let scope = frame.actor.map(OperativeScriptScope::Operative).unwrap_or(OperativeScriptScope::Operation);
        Self { frame, scope, temp: BTreeMap::new(), roll_index: 0, negative_status_factor: 1.0 }
    }
}

#[cfg(feature = "test-support")]
pub(crate) fn run_operative_script(w: &mut World, script: &Script, frame: OperativeHookFrame) {
    operative_effects(w, script, &mut OperativeScriptContext::new(frame));
}

pub(crate) fn run_operative_script_with_negative_status(w: &mut World, script: &Script, frame: OperativeHookFrame, factor: f64) {
    let mut ctx = OperativeScriptContext::new(frame);
    ctx.negative_status_factor = factor;
    operative_effects(w, script, &mut ctx);
}

/// Delay hours declared on an `operative_leader_event` reference: fixed
/// fields add up, random fields draw one roll each.
fn operative_event_delay(w: &World, body: &Script, ctx: &mut OperativeScriptContext) -> u64 {
    let mut delay = 0u64;
    for (key, scale) in [("hours", 1.0), ("days", 24.0), ("months", 720.0)] {
        if let Some(n) = body.get(key).and_then(|v| operative_number(w, v, ctx)) {
            delay = delay.saturating_add(aoww_types::cast::f64_to_u64(n.max(0.0) * scale));
        }
    }
    for (key, scale) in [("random_hours", 1.0), ("random_days", 24.0), ("random", 1.0)] {
        if let Some(n) = body.get(key).and_then(|v| operative_number(w, v, ctx)) {
            delay = delay.saturating_add(aoww_types::cast::f64_to_u64(operative_roll(w, ctx) * n.max(0.0) * scale));
        }
    }
    delay
}

/// An on_action `events` list entry: scalar ids carry no delay; a block form
/// keeps its declared delay instead of being dropped.
pub(crate) fn enqueue_operative_hook_event(w: &mut World, event: &crate::pdx::ScriptValue, frame: &OperativeHookFrame) -> bool {
    match event {
        crate::pdx::ScriptValue::Scalar(id) | crate::pdx::ScriptValue::OriginalScalar(id) => {
            enqueue_operative_event(w, id, frame.clone(), None, None, 0)
        }
        crate::pdx::ScriptValue::Block(body) => {
            let Some(id) = body.get_str("id") else { return false };
            let mut ctx = OperativeScriptContext::new(frame.clone());
            let delay = operative_event_delay(w, body, &mut ctx);
            enqueue_operative_event(w, id, frame.clone(), None, None, delay)
        }
    }
}

pub(crate) fn operative_script_trigger(w: &World, script: &Script, frame: &OperativeHookFrame) -> Option<bool> {
    operative_conditions(w, script, &OperativeScriptContext::new(frame.clone()), false)
}

fn operative_scope_country(w: &World, ctx: &OperativeScriptContext) -> Option<u16> {
    match ctx.scope {
        OperativeScriptScope::Country(c) => Some(c),
        OperativeScriptScope::Operative(id) => operative_actor(w, id).map(|a| a.owner),
        OperativeScriptScope::Operation => ctx.frame.root,
        OperativeScriptScope::State(id) => crate::script::state_by_id(w, id).and_then(|i| w.state_owner.get(i)).map(|c| c.raw()),
    }
}

fn operative_binding(w: &World, key: &str, ctx: &OperativeScriptContext) -> Option<OperativeScriptScope> {
    match key.to_ascii_uppercase().as_str() {
        "ROOT" => ctx.frame.root.map(OperativeScriptScope::Country),
        "FROM" => ctx.frame.from.map(OperativeScriptScope::Country),
        "FROMFROM" | "FROM.FROM" => ctx
            .frame
            .from_from_country
            .map(OperativeScriptScope::Country)
            .or_else(|| ctx.frame.from_from_state.map(OperativeScriptScope::State)),
        "THIS" => Some(ctx.scope),
        _ => w.st.tag_lookup.get(key).copied().map(OperativeScriptScope::Country),
    }
}

fn operative_country_arg(w: &World, value: &ScriptValue, ctx: &OperativeScriptContext) -> Option<u16> {
    match operative_binding(w, value.as_str()?, ctx)? {
        OperativeScriptScope::Country(c) => Some(c),
        _ => None,
    }
}

fn operative_number(w: &World, value: &ScriptValue, ctx: &OperativeScriptContext) -> Option<f64> {
    if let Some(raw) = value.as_str() {
        if let Some(key) = raw.strip_prefix("temp_var:") {
            return ctx.temp.get(&(ctx.scope, key.into())).copied();
        }
        if let Some(n) = raw.parse::<f64>().ok().filter(|n| n.is_finite()) {
            return Some(n);
        }
        if let Some(n) = ctx.temp.get(&(ctx.scope, raw.into())) {
            return Some(*n);
        }
    }
    country_script_number(w, &operative_bound_value(w, value, ctx), CountryId(operative_scope_country(w, ctx)?))
}

fn operative_bound_value(w: &World, value: &ScriptValue, ctx: &OperativeScriptContext) -> ScriptValue {
    match value {
        ScriptValue::Scalar(raw) | ScriptValue::OriginalScalar(raw) => {
            if let Some(OperativeScriptScope::Country(country)) = operative_binding(w, raw, ctx)
                && let Some(tag) = w.st.tags.get(country as usize)
            {
                return ScriptValue::Scalar(tag.clone());
            }
            value.clone()
        }
        ScriptValue::Block(block) => ScriptValue::Block(Script {
            items: block
                .items
                .iter()
                .map(|i| {
                    let mut item = i.clone();
                    item.value = operative_bound_value(w, &item.value, ctx);
                    item
                })
                .collect(),
        }),
    }
}

fn operative_conditions(w: &World, script: &Script, ctx: &OperativeScriptContext, any: bool) -> Option<bool> {
    let mut unknown = false;
    for item in &script.items {
        let Some(key) = item.key.as_deref() else { continue };
        let block = item.value.as_block();
        let result = match key.to_ascii_lowercase().as_str() {
            "always" => match item.value.as_str() {
                Some(v) if v.eq_ignore_ascii_case("yes") => Some(true),
                Some(v) if v.eq_ignore_ascii_case("no") => Some(false),
                _ => None,
            },
            "and" | "limit" => block.and_then(|s| operative_conditions(w, s, ctx, false)),
            "or" => block.and_then(|s| operative_conditions(w, s, ctx, true)),
            "not" => block.and_then(|s| operative_conditions(w, s, ctx, false)).map(|v| !v),
            "has_trait" => match ctx.scope {
                OperativeScriptScope::Operative(id) => operative_actor(w, id).map(|actor| {
                    let traits = operative_actor_position(w, id)
                        .map(|(owner, slot)| crate::sim::operative_lifecycle::operative_traits(w, CountryId(owner), slot))
                        .unwrap_or_else(|| actor.traits.clone());
                    item.value.as_str().is_some_and(|t| traits.iter().any(|x| x == t))
                }),
                _ => None,
            },
            "has_unit_leader_flag" => match ctx.scope {
                OperativeScriptScope::Operative(id) => {
                    operative_actor(w, id).map(|actor| item.value.as_str().is_some_and(|f| actor.flags.iter().any(|x| x == f)))
                }
                _ => None,
            },
            "has_nationality" => match ctx.scope {
                OperativeScriptScope::Operative(id) => operative_actor(w, id).and_then(|actor| {
                    let country = operative_country_arg(w, &item.value, ctx)?;
                    let tag = w.st.tags.get(country as usize)?;
                    let nations = operative_actor_position(w, id)
                        .map(|(owner, slot)| crate::sim::operative_lifecycle::operative_nationalities(w, CountryId(owner), slot))
                        .unwrap_or_else(|| actor.nationalities.clone());
                    Some(nations.contains(tag))
                }),
                _ => None,
            },
            "operative_leader_mission" => Some(item.value.as_str() == Some(ctx.frame.mission.as_str())),
            "country_exists" => Some(operative_country_arg(w, &item.value, ctx).is_some_and(|c| w.alive.get(c as usize) == Some(&true))),
            _ if let (Some(nested_block), Some(scope)) = (block, operative_binding(w, key, ctx)) => {
                let mut nested = OperativeScriptContext::new(ctx.frame.clone());
                nested.scope = scope;
                nested.temp = ctx.temp.clone();
                nested.negative_status_factor = ctx.negative_status_factor;
                operative_conditions(w, nested_block, &nested, false)
            }
            _ => match ctx.scope {
                OperativeScriptScope::Country(country) => {
                    let mut item = item.clone();
                    item.value = operative_bound_value(w, &item.value, ctx);
                    let atom = Script { items: vec![item] };
                    trigger_with_country_from(w, &atom, country, ctx.frame.from.unwrap_or(NONE))
                }
                OperativeScriptScope::State(id) => crate::script::state_by_id(w, id)
                    .and_then(|state| state_scope_trigger(w, &Script { items: vec![item.clone()] }, ctx.frame.root.unwrap_or(NONE), state)),
                _ => None,
            },
        };
        match result {
            Some(value) if value == any => return Some(any),
            None => unknown = true,
            _ => {}
        }
    }
    if unknown { None } else { Some(!any) }
}

fn operative_roll(w: &World, ctx: &mut OperativeScriptContext) -> f64 {
    let actor = match ctx.scope {
        OperativeScriptScope::Operative(id) => id.0,
        _ => 0,
    };
    let country = ctx.frame.root.or(ctx.frame.from).unwrap_or(0);
    let keys = [u64::from(w.day), ctx.frame.dispatch_id, actor, u64::from(ctx.roll_index), u64::from(country)];
    ctx.roll_index = ctx.roll_index.wrapping_add(1);
    aoww_types::rng::unit(aoww_types::rng::Stream::ScriptOperative, &keys)
}

fn operative_effects(w: &mut World, script: &Script, ctx: &mut OperativeScriptContext) {
    let mut branch_taken = None;
    for item in &script.items {
        let Some(key) = item.key.as_deref() else { continue };
        let lower = key.to_ascii_lowercase();
        let block = item.value.as_block();
        match lower.as_str() {
            "limit" | "modifier" | "log" | "tooltip" => {}
            "if" | "else_if" | "else" => {
                let Some(body) = block else { continue };
                let condition =
                    body.get("limit").and_then(ScriptValue::as_block).is_none_or(|s| operative_conditions(w, s, ctx, false) == Some(true));
                let run = match lower.as_str() {
                    "if" => condition,
                    "else_if" => !branch_taken.unwrap_or(true) && condition,
                    _ => !branch_taken.unwrap_or(true),
                };
                branch_taken = Some(branch_taken.unwrap_or(false) || run);
                if lower == "if" {
                    branch_taken = Some(run);
                }
                if run {
                    operative_effects(w, body, ctx);
                }
            }
            "hidden_effect" => {
                if let Some(body) = block {
                    operative_effects(w, body, ctx);
                }
            }
            "set_temp_variable" | "add_to_temp_variable" => {
                let Some(body) = block else { continue };
                let Some(name) = body.get_str("var") else { continue };
                let Some(number) = body.get("value").and_then(|v| operative_number(w, v, ctx)) else { continue };
                let target = ctx.temp.entry((ctx.scope, name.into())).or_default();
                if lower == "set_temp_variable" {
                    *target = number;
                } else {
                    *target += number;
                }
            }
            "random_list" => {
                let Some(body) = block else { continue };
                let mut weighted = Vec::new();
                for branch in &body.items {
                    let (Some(weight), Some(effects)) = (branch.key.as_deref(), branch.value.as_block()) else { continue };
                    let Some(mut weight) = operative_number(w, &ScriptValue::Scalar(weight.into()), ctx) else { continue };
                    for modifier in effects.items.iter().filter(|i| i.key.as_deref() == Some("modifier")).filter_map(|i| i.value.as_block())
                    {
                        let condition = Script {
                            items: modifier.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("factor" | "add"))).cloned().collect(),
                        };
                        if operative_conditions(w, &condition, ctx, false) == Some(true) {
                            if let Some(n) = modifier.get("factor").and_then(|v| operative_number(w, v, ctx)) {
                                weight *= n;
                            }
                            if let Some(n) = modifier.get("add").and_then(|v| operative_number(w, v, ctx)) {
                                weight += n;
                            }
                        }
                    }
                    // Engine rule: scale native post-detection capture/death/harm
                    // branch weights, preserving source base probabilities and safe hiding.
                    // This factor is supplied ONLY for the real spotted on_action evaluation.
                    if effects
                        .items
                        .iter()
                        .any(|i| matches!(i.key.as_deref(), Some("capture_operative" | "kill_operative" | "harm_operative_leader")))
                    {
                        weight *= ctx.negative_status_factor;
                    }
                    if weight.is_finite() && weight > 0.0 {
                        weighted.push((weight, effects));
                    }
                }
                let total: f64 = weighted.iter().map(|r| r.0).sum();
                if total > 0.0 {
                    let mut roll = operative_roll(w, ctx) * total;
                    for (weight, effects) in weighted {
                        if roll < weight {
                            operative_effects(w, effects, ctx);
                            break;
                        }
                        roll -= weight;
                    }
                }
            }
            "every_operative" => {
                let Some(body) = block else { continue };
                let actors = match ctx.scope {
                    OperativeScriptScope::Operation => ctx.frame.participants.clone(),
                    OperativeScriptScope::Country(owner) => {
                        let slots = w
                            .people
                            .agency
                            .get(owner as usize)
                            .and_then(Option::as_ref)
                            .map(|a| a.operatives.iter().map(|o| o.slot).collect::<Vec<_>>())
                            .unwrap_or_default();
                        slots.into_iter().filter_map(|slot| ensure_operative_actor(w, CountryId(owner), slot)).collect()
                    }
                    _ => Vec::new(),
                };
                let old = ctx.scope;
                for actor in actors {
                    ctx.scope = OperativeScriptScope::Operative(actor);
                    if body
                        .get("limit")
                        .and_then(ScriptValue::as_block)
                        .is_none_or(|s| operative_conditions(w, s, ctx, false) == Some(true))
                    {
                        operative_effects(w, body, ctx);
                    }
                }
                ctx.scope = old;
            }
            "capture_operative" | "kill_operative" | "turn_operative" | "force_operative_leader_into_hiding" | "harm_operative_leader" => {
                let OperativeScriptScope::Operative(actor) = ctx.scope else {
                    audit_unsupported("effect", key);
                    continue;
                };
                match lower.as_str() {
                    "capture_operative" => {
                        if let Some(country) = block.and_then(|b| b.get("captured_by")).and_then(|v| operative_country_arg(w, v, ctx)) {
                            let ignore = block
                                .and_then(|b| b.get("ignore_death_chance"))
                                .and_then(ScriptValue::as_str)
                                .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
                            capture_operative_actor_with_options(w, actor, country, ignore);
                        }
                    }
                    "kill_operative" => {
                        let country = block.and_then(|b| b.get("killed_by")).and_then(|v| operative_country_arg(w, v, ctx));
                        kill_operative_actor(w, actor, country, 2);
                    }
                    "turn_operative" => {
                        if let Some(country) = block.and_then(|b| b.get("turned_by")).and_then(|v| operative_country_arg(w, v, ctx)) {
                            turn_operative_actor(w, actor, country);
                        }
                    }
                    _ => {
                        if let Some(days) = operative_number(w, &item.value, ctx) {
                            disable_operative_actor(w, actor, days, lower == "harm_operative_leader");
                        }
                    }
                }
            }
            "set_unit_leader_flag" | "add_unit_leader_trait" | "add_nationality" => {
                let OperativeScriptScope::Operative(actor) = ctx.scope else {
                    audit_unsupported("effect", key);
                    continue;
                };
                if lower == "add_nationality" {
                    if let Some(country) = operative_country_arg(w, &item.value, ctx) {
                        add_operative_actor_nationality(w, actor, CountryId(country));
                    }
                } else if let Some(value) = item.value.as_str() {
                    if lower == "set_unit_leader_flag" {
                        set_operative_actor_flag(w, actor, value);
                    } else {
                        add_operative_actor_trait(w, actor, value);
                    }
                }
            }
            "operative_leader_event" => {
                let Some(body) = block else { continue };
                let Some(id) = body.get_str("id") else { continue };
                let mut frame = ctx.frame.clone();
                if let OperativeScriptScope::Operative(actor) = ctx.scope {
                    frame.actor = Some(actor);
                }
                for (field, target) in
                    [("set_from", &mut frame.from), ("set_from_from", &mut frame.from_from_country), ("set_root", &mut frame.root)]
                {
                    if let Some(value) = body.get(field) {
                        *target = operative_country_arg(w, value, ctx);
                    }
                }
                let recipient = body.get("recipient").and_then(|v| operative_country_arg(w, v, ctx));
                let originator = body.get("originator").and_then(|v| operative_country_arg(w, v, ctx));
                let delay = operative_event_delay(w, body, ctx);
                enqueue_operative_event(w, id, frame, recipient, originator, delay);
            }
            _ if let (Some(nested_block), Some(scope)) = (block, operative_binding(w, key, ctx)) => {
                let old = ctx.scope;
                ctx.scope = scope;
                operative_effects(w, nested_block, ctx);
                ctx.scope = old;
            }
            _ => {
                // Do not collapse operative THIS into a country. Only actual country
                // blocks and global effects may enter the existing country atom handler.
                let country = match ctx.scope {
                    OperativeScriptScope::Country(c) => Some(c),
                    _ if lower == "set_global_flag" => ctx.frame.from.or(ctx.frame.root),
                    _ => None,
                };
                if let Some(country) = country {
                    let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
                    (w.event_queue.script_from, w.event_queue.script_from_state) = (ctx.frame.from.unwrap_or(NONE), usize::MAX);
                    crate::script::effect_dispatch::effect(
                        w,
                        key,
                        &operative_bound_value(w, &item.value, ctx),
                        country,
                        Scope::Country(country),
                        None,
                    );
                    (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
                } else {
                    audit_unsupported("effect", key);
                }
            }
        }
        if !matches!(lower.as_str(), "if" | "else_if" | "else") {
            branch_taken = None;
        }
    }
}
