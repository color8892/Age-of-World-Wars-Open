//! Balance of power triggers and effects (`has_power_balance`, `power_balance_value`,
//! `set_power_balance`, `add_power_balance_value`, ...), as the game's own documentation gives
//! them. The simulation is in `sim/power_balance.rs`.
use super::{EffectCtx, Op, Scope, ScriptValue, World, audit_unsupported, cmp, yes};
use crate::script::scope_country;
use crate::script::variables::world::script_number;
use crate::sim::power_balance::add_power_balance_value;
use crate::sim::power_balance::power_balance_daily_change;
use crate::sim::power_balance::power_balance_of;
use crate::sim::power_balance::remove_power_balance;
use crate::sim::power_balance::set_power_balance;
use crate::sim::power_balance::set_power_balance_modifier;

/// A balance of power trigger; None when `lk` is not one.
pub(super) fn condition_power_balance(w: &World, lk: &str, op: Op, v: &ScriptValue, root: u16, scope: Scope) -> Option<Option<bool>> {
    if !matches!(
        lk,
        "has_power_balance"
            | "has_any_power_balance"
            | "is_power_balance_in_range"
            | "is_power_balance_side_active"
            | "power_balance_value"
            | "power_balance_daily_change"
            | "power_balance_weekly_change"
            | "has_power_balance_modifier"
    ) {
        return None;
    }
    let Some(c) = scope_country(w, scope) else { return Some(None) };
    let b = v.as_block();
    let id = b.and_then(|b| b.get_str("id"));
    // `value > 0.5` inside the block: the comparison and its operator.
    let compare = |actual: f64| -> Option<bool> {
        let item = b?.items.iter().find(|i| i.key.as_deref() == Some("value"))?;
        let target = script_number(w, &item.value, root, scope)?;
        Some(cmp(actual, item.op, target))
    };
    Some(match lk {
        "has_any_power_balance" => {
            let has = power_balance_of(w, c, None).is_some();
            Some(if yes(v) { has } else { !has })
        }
        "has_power_balance" => match (id, v.as_str()) {
            (Some(id), _) => Some(power_balance_of(w, c, Some(id)).is_some()),
            (None, Some(_)) => Some(if yes(v) { power_balance_of(w, c, None).is_some() } else { power_balance_of(w, c, None).is_none() }),
            _ => None,
        },
        "is_power_balance_in_range" => {
            let (id, range) = (id?, b?.get_str("range")?);
            match power_balance_of(w, c, Some(id)) {
                Some((_, def, value)) => def.range(range).map(|r| def.ranges.get(r as usize).is_some_and(|rng| rng.contains(value))),
                None => Some(false),
            }
        }
        "is_power_balance_side_active" => {
            let (id, side) = (id?, b?.get_str("side")?);
            match power_balance_of(w, c, Some(id)) {
                Some((pb, def, _)) => def.side(side).map(|s| pb.range.and_then(|r| def.ranges.get(r as usize)?.side) == Some(s)),
                None => Some(false),
            }
        }
        "power_balance_value" => match power_balance_of(w, c, Some(id?)) {
            Some((_, _, value)) => compare(value),
            None => Some(false),
        },
        "power_balance_daily_change" | "power_balance_weekly_change" => {
            let per_day = power_balance_daily_change(w, c);
            let actual = if lk == "power_balance_daily_change" { per_day } else { per_day * 7.0 };
            match (id, b) {
                (Some(id), _) if power_balance_of(w, c, Some(id)).is_none() => Some(false),
                (_, Some(_)) => compare(actual),
                _ => script_number(w, v, root, scope).map(|t| cmp(actual, op, t)),
            }
        }
        _ => {
            // has_power_balance_modifier
            let modifier = b?.get_str("modifier")?;
            Some(power_balance_of(w, c, Some(id?)).is_some_and(|(pb, _, _)| pb.modifiers.iter().any(|m| m == modifier)))
        }
    })
}

/// `set_power_balance`, `add_power_balance_value` (and the engine's older
/// `set_power_balance_value`), `remove_power_balance`, `add_` / `remove_power_balance_modifier`
/// and `set_power_balance_gfx` (a picture only; the engine has no balance of power window).
pub(super) fn effect_power_balance(world: &mut World, ctx: &EffectCtx) {
    let EffectCtx { key, lk, v, root, scope, country, .. } = *ctx;
    let Some(b) = v.as_block() else {
        audit_unsupported("effect", key);
        return;
    };
    let c = scope_country(world, scope).unwrap_or(country);
    let id = b.get_str("id");
    let number =
        |w: &World, k: &str| b.items.iter().find(|i| i.key.as_deref() == Some(k)).and_then(|i| script_number(w, &i.value, root, scope));
    let done = match lk {
        "set_power_balance" => match id {
            Some(id) => {
                let value = number(world, "set_value");
                set_power_balance(world, c, id, b.get_str("left_side"), b.get_str("right_side"), value)
            }
            None => false,
        },
        "add_power_balance_value" => match (id, number(world, "value")) {
            (Some(id), Some(d)) => add_power_balance_value(world, c, id, d),
            (None, Some(d)) => match power_balance_of(world, c, None).map(|(_, def, _)| def.id.clone()) {
                Some(id) => add_power_balance_value(world, c, &id, d),
                None => false,
            },
            _ => false,
        },
        "set_power_balance_value" => {
            match (power_balance_of(world, c, None).map(|(_, def, v)| (def.id.clone(), v)), number(world, "value")) {
                (Some((id, cur)), Some(v)) => add_power_balance_value(world, c, &id, v - cur),
                _ => false,
            }
        }
        "remove_power_balance" => id.is_some_and(|id| remove_power_balance(world, c, id)),
        "add_power_balance_modifier" | "remove_power_balance_modifier" => match (id, b.get_str("modifier")) {
            (Some(id), Some(m)) => set_power_balance_modifier(world, c, id, m, lk == "add_power_balance_modifier"),
            _ => false,
        },
        // The side pictures belong to a window the engine does not draw.
        _ => true,
    };
    // Changes that do not apply (a balance the country does not have) are what the game
    // does too; only unreadable definitions are recorded.
    if !done && id.is_some_and(|id| world.st.bop.def(id).is_none()) {
        audit_unsupported("effect", key);
    }
}
