//! Source-proven numeric custom-variable effects in their owning country.
//! General expression blocks, global/temp/foreign scopes and computed scalars
//! retain the existing float result but invalidate native raw provenance.
use super::{GLOBAL_VARS, World, temp};
use crate::pdx::ScriptValue;
use crate::script::{EffectCtx, Scope};
use crate::sim::CountryId;

pub(in crate::script) fn native_country_operand(w: &World, value: &ScriptValue, country: CountryId) -> Option<i64> {
    let token = value.original_scalar()?;
    if let Some(raw) = crate::modifiers::ordinary_constant_raw(token) {
        return Some(raw);
    }
    if temp(token).is_some() {
        return None;
    }
    w.script_vars.country_vars.get(country.index())?.known_raw(token)
}

pub(in crate::script) fn native_country_variable_updates(
    w: &World,
    ctx: &EffectCtx,
    updates: &[(u16, String, Option<f64>)],
) -> Vec<Option<Option<i64>>> {
    updates
        .iter()
        .map(|(country, name, _)| {
            if updates.len() != 1
                || ctx.lk.contains("temp")
                || *country == GLOBAL_VARS
                || ctx.scope != Scope::Country(*country)
                || !crate::modifiers::VariableStore::is_custom_name(name)
            {
                return None;
            }
            let store = w.script_vars.country_vars.get(*country as usize)?;
            let block = ctx.v.as_block();
            let operand = || {
                let b = block?;
                let rhs = if b.get_str("var").is_some() { b.get("value")? } else { b.get(name)? };
                native_country_operand(w, rhs, CountryId(*country))
            };
            let value = match ctx.lk {
                "clear_variable" => return Some(None),
                "set_variable" => operand()?,
                "add_to_variable" => store.destination_raw(name)?.checked_add(operand()?)?,
                "subtract_from_variable" => store.destination_raw(name)?.checked_sub(operand()?)?,
                "multiply_variable" => store.destination_raw(name)?.checked_mul(operand()?)? / 100_000,
                "divide_variable" => {
                    let old = store.destination_raw(name)?;
                    if [i64::MIN, i64::MIN + 1, i64::MAX].contains(&old) {
                        return None;
                    }
                    let divisor = operand()?;
                    if divisor == 0 { 0 } else { old.checked_mul(100_000)?.checked_div(divisor)? }
                }
                "round_variable" => {
                    let old = store.destination_raw(name)?;
                    old.checked_add(if old < 0 { -50_000 } else { 50_000 })?.checked_div(100_000)?.checked_mul(100_000)?
                }
                "clamp_variable" => {
                    let mut old = store.destination_raw(name)?;
                    let b = block?;
                    let upper = match b.get("max") {
                        Some(value) => Some(native_country_operand(w, value, CountryId(*country))?),
                        None => None,
                    };
                    let lower = match b.get("min") {
                        Some(value) => Some(native_country_operand(w, value, CountryId(*country))?),
                        None => None,
                    };
                    if upper.is_none() && lower.is_none() || lower.zip(upper).is_some_and(|(lo, hi)| lo > hi) {
                        return None;
                    }
                    if let Some(bound) = upper {
                        old = old.min(bound);
                    }
                    if let Some(bound) = lower {
                        old = old.max(bound);
                    }
                    old
                }
                _ => return None,
            };
            Some(Some(value))
        })
        .collect()
}
