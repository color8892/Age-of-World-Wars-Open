use crate::script::flag_name;
use crate::script::script_array_owner;
use crate::script::script_array_value;
use crate::script::tag_index;
use crate::script::variables::world::check_script_variable;
use crate::script::variables::world::variable_target;
use crate::script::{ConditionResult, Op, Scope, ScriptValue, World, cmp, variables, yes};
use crate::sim::value_flags::flag_fields_hold;

/// `condition`'s arms for variables, flags and modifiers; the arms keep their original order.
/// An unmatched key/scope returns `Unhandled`; a handled unknown remains `Handled(None)`.
#[allow(unused_variables)]
pub(in crate::script) fn condition_variables_and_flags(
    w: &World,
    key: &str,
    lk: &str,
    op: Op,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> ConditionResult {
    let num = || v.as_f64();
    let block = || v.as_block();
    let tag = |s: &ScriptValue| s.as_str().and_then(|t| tag_index(w, t, root, scope));
    // `trigger = yes` asks for the condition, `= no` for its opposite.
    let wanted = |b: bool| Some(if yes(v) { b } else { !b });
    let known = Some::<bool>;
    match (lk, scope) {
        ("check_variable", _) => ConditionResult::handled(|| check_script_variable(w, block()?, root, scope)),
        ("has_variable", _) => ConditionResult::handled(|| {
            let var = v.as_str().or_else(|| block().and_then(|b| b.get_str("var")))?;
            if let Some(global) = variables::global_name(var.strip_prefix("var:").unwrap_or(var)) {
                return Some(w.script_vars.global_vars.contains_key(global));
            }
            let (c, name) = variable_target(w, var, root, scope)?;
            Some(w.script_vars.country_vars.get(c as usize).is_some_and(|vars| vars.contains_key(name)))
        }),
        ("is_in_array", _) => ConditionResult::handled(|| {
            let b = block()?;
            let (name, value) = if b.get("array").is_some() {
                (b.get_str("array")?, b.get_str("value")?)
            } else {
                let item = b.items.iter().find(|i| i.key.as_deref() != Some("tooltip"))?;
                (item.key.as_deref()?, item.value.as_str()?)
            };
            let value = script_array_value(w, value, root, scope)?;
            if let Some(list) = crate::script::mio_and_arrays::scoped_temp_array(w, name, root, scope) {
                return Some(list.contains(&value));
            }
            let (owner, name) = script_array_owner(w, name, root, scope)?;
            Some(owner.get(w, name).is_some_and(|list| list.contains(&value)))
        }),
        ("is_major", Scope::Country(c)) => ConditionResult::Handled(wanted(w.st.major.get(c as usize).copied().unwrap_or(false))),
        ("has_country_flag", Scope::Country(c)) => ConditionResult::handled(|| {
            let name = v.as_str().or_else(|| block().and_then(|b| b.get_str("flag")));
            let f = name.and_then(|f| flag_name(w, f, root, scope))?;
            if !w.script_vars.flags.get(c as usize).is_some_and(|flags| flags.contains(f.as_ref())) {
                return Some(false);
            }
            block().map_or(Some(true), |b| flag_fields_hold(w, b, crate::sim::value_flags::COUNTRY, c as u32, &f))
        }),
        ("has_global_flag", _) => ConditionResult::handled(|| {
            let name = v.as_str().or_else(|| block().and_then(|b| b.get_str("flag")))?;
            let flag = w.script_vars.global_flags.get(name).filter(|f| f.expires.is_none_or(|end| w.day < end));
            if let Some(b) = block() {
                for item in &b.items {
                    let Some(key) = item.key.as_deref() else { continue };
                    if key == "flag" {
                        continue;
                    }
                    let target = item.value.as_f64()?;
                    let Some(flag) = flag else { return Some(false) };
                    let actual = match key {
                        "days" => w.day.saturating_sub(flag.set_day) as f64,
                        "value" => flag.value,
                        _ => return None,
                    };
                    if !cmp(actual, item.op, target) {
                        return Some(false);
                    }
                }
            }
            Some(flag.is_some())
        }),
        _ => ConditionResult::Unhandled,
    }
}
