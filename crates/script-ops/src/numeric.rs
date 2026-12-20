//! Numeric script blocks use world-specific callbacks only for operand lookup.
use aoww_script::{Op, Script, ScriptValue};

pub fn cmp(actual: f64, op: Op, v: f64) -> bool {
    match op {
        Op::Gt => actual > v,
        Op::Lt => actual < v,
        Op::Ge => actual >= v,
        Op::Le => actual <= v,
        Op::EqEq => (actual - v).abs() < 1e-9,
        Op::Ne => (actual - v).abs() >= 1e-9,
        // `x = 5` means "at least 5" in the game's comparisons.
        Op::Eq | Op::None => actual >= v,
    }
}

/// Validate explicit and shorthand comparisons before resolving their operands.
pub fn check_variable(b: &Script, current: &dyn Fn(&str) -> Option<f64>, number: &dyn Fn(&ScriptValue) -> Option<f64>) -> Option<bool> {
    let mut compare_items = b.items.iter().filter(|i| i.key.as_deref() == Some("compare"));
    let comparison = match compare_items.next() {
        Some(item) => {
            if compare_items.next().is_some() || !matches!(item.op, Op::Eq | Op::None) {
                return None;
            }
            Some(item.value.as_str()?)
        }
        None => None,
    };
    if b.get("var").is_some() {
        if b.items.iter().any(|i| !matches!(i.key.as_deref(), Some("var" | "value" | "compare" | "tooltip")))
            || b.items.iter().filter(|i| i.key.as_deref() == Some("var")).count() != 1
            || b.items.iter().filter(|i| i.key.as_deref() == Some("value")).count() != 1
        {
            return None;
        }
        if b.items.iter().any(|i| matches!(i.key.as_deref(), Some("var" | "value")) && !matches!(i.op, Op::Eq | Op::None)) {
            return None;
        }
        let name = b.get_str("var")?;
        compare_script_variable(current(name)?, number(b.get("value")?)?, Some(comparison.unwrap_or("equals")), Op::Eq)
    } else {
        let operand_count = b.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("compare" | "tooltip"))).count();
        if operand_count == 0 || (comparison.is_some() && operand_count != 1) {
            return None;
        }
        let mut unknown = false;
        for item in b.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("compare" | "tooltip"))) {
            if comparison.is_some() && !matches!(item.op, Op::Eq | Op::None) {
                return None;
            }
            match compare_script_variable(current(item.key.as_deref()?)?, number(&item.value)?, comparison, item.op) {
                Some(false) => return Some(false),
                Some(true) => {}
                None => unknown = true,
            }
        }
        if unknown { None } else { Some(true) }
    }
}

/// Both native check_variable forms share explicit comparison semantics.
/// Without an explicit comparison the shorthand retains its existing operator rule.
fn compare_script_variable(actual: f64, expected: f64, comparison: Option<&str>, op: Op) -> Option<bool> {
    if !actual.is_finite() || !expected.is_finite() {
        return None;
    }
    Some(match comparison {
        Some("greater_than") => actual > expected,
        Some("greater_than_or_equals") => actual >= expected,
        Some("less_than") => actual < expected,
        Some("less_than_or_equals") => actual <= expected,
        Some("equals") => (actual - expected).abs() < 1e-6,
        Some("not_equals") => (actual - expected).abs() >= 1e-6,
        Some(_) => return None,
        None => cmp(actual, op, expected),
    })
}

/// Apply operations in source order, stopping before later lookups on failure.
pub fn expression(b: &Script, operand: &dyn Fn(&ScriptValue) -> Option<f64>) -> Option<f64> {
    let operand = |v: &ScriptValue| operand(v).filter(|x| x.is_finite());
    let mut acc = 0.0;
    for item in &b.items {
        let key = item.key.as_deref()?;
        match key {
            "value" => acc = operand(&item.value)?,
            "add" => acc += operand(&item.value)?,
            "subtract" => acc -= operand(&item.value)?,
            "multiply" => acc *= operand(&item.value)?,
            "divide" => {
                let divisor = operand(&item.value)?;
                if divisor == 0.0 {
                    return None;
                }
                acc /= divisor;
            }
            "min" => acc = acc.min(operand(&item.value)?),
            "max" => acc = acc.max(operand(&item.value)?),
            "round" | "floor" | "ceil" | "abs" if item.value.as_str().is_some_and(|s| s.eq_ignore_ascii_case("yes")) => {
                acc = match key {
                    "round" => acc.round(),
                    "floor" => acc.floor(),
                    "ceil" => acc.ceil(),
                    _ => acc.abs(),
                };
            }
            "clamp" => {
                let bounds = item.value.as_block()?;
                if bounds.items.is_empty() {
                    return None;
                }
                let (mut min, mut max) = (None, None);
                for bound in &bounds.items {
                    match (bound.op, bound.key.as_deref()) {
                        (Op::Eq, Some("min")) if min.is_none() => min = Some(&bound.value),
                        (Op::Eq, Some("max")) if max.is_none() => max = Some(&bound.value),
                        _ => return None,
                    }
                }
                if let Some(v) = max {
                    acc = acc.min(operand(v)?);
                }
                if let Some(v) = min {
                    acc = acc.max(operand(v)?);
                }
            }
            _ => return None,
        }
        if !acc.is_finite() {
            return None;
        }
    }
    Some(acc)
}

/// Keep source order for batch updates. Clear and round take only a destination.
pub fn update_entries(v: &ScriptValue, destination_only: bool) -> Option<Vec<(&str, Option<&ScriptValue>)>> {
    let b = v.as_block();
    let entries: Vec<_> = if destination_only {
        vec![(v.as_str().or_else(|| b?.get_str("var"))?, None)]
    } else if let Some(name) = b?.get_str("var") {
        vec![(name, b.and_then(|b| b.get("value")))]
    } else {
        b?.items
            .iter()
            .filter(|i| i.key.as_deref() != Some("tooltip"))
            .map(|i| Some((i.key.as_deref()?, Some(&i.value))))
            .collect::<Option<_>>()?
    };
    if entries.is_empty() {
        return None;
    }
    Some(entries)
}

/// Core supplies the exceptional zero-division rule only for proven native operands.
pub fn arithmetic(key: &str, old: f64, rhs: f64, native_zero: impl FnOnce() -> bool) -> Option<f64> {
    let result = match key.split("_temp").next().unwrap_or(key) {
        "set" | "set_variable" => rhs,
        "add_to" | "add_to_variable" => old + rhs,
        "subtract_from" | "subtract_from_variable" => old - rhs,
        "multiply" | "multiply_variable" => old * rhs,
        "divide" | "divide_variable" if rhs != 0.0 => old / rhs,
        "divide_variable" if native_zero() => 0.0,
        _ => return None,
    };
    result.is_finite().then_some(result)
}
