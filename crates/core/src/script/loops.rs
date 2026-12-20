//! Condition-controlled effects with an evaluation-wide iteration budget.
use super::{EffectCtx, Script, World, audit_count, audit_unsupported, variables};
use crate::script::effect_dispatch::effects_with_previous;
use crate::script::variables::world::script_number;

pub(super) fn effect_for_loop(w: &mut World, ctx: &EffectCtx) {
    let Some(b) = ctx.v.as_block() else {
        audit_unsupported("effect", ctx.key);
        return;
    };
    let number = |key: &str, default| b.get(key).map_or(Some(default), |v| script_number(w, v, ctx.root, ctx.scope));
    let (Some(mut current), Some(end), Some(add)) = (number("start", 0.0), number("end", 0.0), number("add", 1.0)) else {
        audit_unsupported("effect", ctx.key);
        return;
    };
    let compare = b.get_str("compare").unwrap_or("less_than");
    let check = |v: f64| match compare {
        "less_than" => Some(v < end),
        "less_than_or_equals" => Some(v <= end),
        "greater_than" => Some(v > end),
        "greater_than_or_equals" => Some(v >= end),
        "equals" => Some((v - end).abs() < 1e-6),
        "not_equals" => Some((v - end).abs() >= 1e-6),
        _ => None,
    };
    let name = b.get_str("value").unwrap_or("v").strip_prefix("var:").unwrap_or(b.get_str("value").unwrap_or("v"));
    let stop = b.get_str("break").unwrap_or("break").strip_prefix("var:").unwrap_or(b.get_str("break").unwrap_or("break"));
    if name.is_empty()
        || stop.is_empty()
        || name.contains('.')
        || stop.contains('.')
        || name == stop
        || check(current).is_none()
        || b.get("value").is_some_and(|v| v.as_str().is_none())
        || b.get("break").is_some_and(|v| v.as_str().is_none())
        || b.get("compare").is_some_and(|v| v.as_str().is_none())
    {
        audit_unsupported("effect", ctx.key);
        return;
    }
    let body = Script {
        items: b
            .items
            .iter()
            .filter(|i| !i.key.as_deref().is_some_and(|k| matches!(k, "start" | "end" | "add" | "compare" | "value" | "break")))
            .cloned()
            .collect(),
    };
    variables::store_temp(stop, Some(0.0));
    while check(current) == Some(true) && variables::temp(stop).is_none_or(|v| v == 0.0) {
        if !variables::take_loop_iteration() {
            audit_count("loop_iteration_limit", ctx.key);
            break;
        }
        variables::store_temp(name, Some(current));
        effects_with_previous(w, &body, ctx.root, ctx.scope, ctx.previous_state);
        current += add;
        if !current.is_finite() {
            audit_count("invalid_loop_increment", ctx.key);
            break;
        }
    }
}

pub(super) fn effect_while_loop(w: &mut World, ctx: &EffectCtx) {
    let Some(block) = ctx.v.as_block() else {
        audit_unsupported("effect", ctx.key);
        return;
    };
    let control = |key: &str| block.items.iter().find(|i| i.key.as_deref().is_some_and(|k| k.eq_ignore_ascii_case(key)));
    let Some(limit) = control("limit").and_then(|i| i.value.as_block()) else {
        audit_unsupported("effect", ctx.key);
        return;
    };
    let break_name = match control("break") {
        Some(i) => match i.value.as_str() {
            Some(name) if !name.is_empty() && !name.contains('.') => name.strip_prefix("var:").unwrap_or(name),
            _ => {
                audit_unsupported("effect", ctx.key);
                return;
            }
        },
        None => "break",
    };
    let body = Script {
        items: block
            .items
            .iter()
            .filter(|i| !i.key.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("limit") || k.eq_ignore_ascii_case("break")))
            .cloned()
            .collect(),
    };
    // Each invocation starts with a clear break flag. Nested loops should
    // use distinct names when their body controls an outer loop's flag.
    variables::store_temp(break_name, Some(0.0));
    loop {
        if variables::temp(break_name).is_some_and(|v| v != 0.0) {
            break;
        }
        match crate::script::conditions::all(w, limit, ctx.root, ctx.scope) {
            Some(true) => {}
            Some(false) => break,
            None => {
                audit_count("unknown_loop_condition", ctx.key);
                break;
            }
        }
        if !variables::take_loop_iteration() {
            audit_count("loop_iteration_limit", ctx.key);
            break;
        }
        effects_with_previous(w, &body, ctx.root, ctx.scope, ctx.previous_state);
    }
}
