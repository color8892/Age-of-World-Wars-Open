use super::{
    CountryId, EffectCtx, GLOBAL_VARS, Scope, Script, ScriptValue, World, audit_unsupported, global_name, native_country_operand,
    native_country_variable_updates, script_mio_ref, script_number, script_variable, store_temp, store_temp_mio, temp, variable_target,
};
pub(in crate::script) fn variable_updates(
    w: &World,
    key: &str,
    v: &ScriptValue,
    root: u16,
    scope: Scope,
) -> Option<Vec<(u16, String, Option<f64>)>> {
    let temporary = key.contains("temp_variable");
    let clear = key.starts_with("clear_");
    let round = key.starts_with("round_");
    let clamp = key.starts_with("clamp_");
    let b = v.as_block();
    let entries = aoww_script_ops::numeric::update_entries(v, clear || round)?;
    let single_update = entries.len() == 1;
    let mut out = Vec::new();
    for (name, value) in entries {
        let (c, name) = if temporary {
            // A temp operand can be used in state/character scopes too.
            (0, if name.contains('.') { variable_target(w, name, root, scope)?.1 } else { name.strip_prefix("var:").unwrap_or(name) })
        } else {
            match global_name(name.strip_prefix("var:").unwrap_or(name)) {
                Some(global) if !global.is_empty() => (GLOBAL_VARS, global),
                Some(_) => return None,
                None => variable_target(w, name, root, scope)?,
            }
        };
        let old = if temporary {
            temp(name).unwrap_or(0.0)
        } else {
            if c == GLOBAL_VARS {
                w.script_vars.global_vars.get(name).copied().unwrap_or(0.0)
            } else {
                w.script_vars.country_vars.get(c as usize).and_then(|v| v.get(name)).copied().unwrap_or(0.0)
            }
        };
        if clear {
            out.push((c, name.to_owned(), None));
            continue;
        }
        let new = if round {
            old.round()
        } else if clamp {
            let bounds = b?;
            let mut n = old;
            if let Some(v) = bounds.get("max") {
                n = n.min(script_number(w, v, root, scope)?);
            }
            if let Some(v) = bounds.get("min") {
                n = n.max(script_number(w, v, root, scope)?);
            }
            n
        } else {
            let native_rhs = if !temporary && c != GLOBAL_VARS && scope == Scope::Country(c) {
                native_country_operand(w, value?, CountryId(c))
            } else {
                None
            };
            let rhs = native_rhs.map(|raw| raw as f64 / 100_000.0).or_else(|| script_number(w, value?, root, scope))?;
            aoww_script_ops::numeric::arithmetic(key, old, rhs, || {
                single_update
                    && native_rhs == Some(0)
                    && crate::modifiers::VariableStore::is_custom_name(name)
                    && b.is_some_and(|block| block.get_str("var").is_some() || block.get(name).is_some())
                    && w.script_vars
                        .country_vars
                        .get(c as usize)
                        .and_then(|v| v.destination_raw(name))
                        .is_some_and(|raw| ![i64::MIN, i64::MIN + 1, i64::MAX].contains(&raw))
            })?
        };
        if !new.is_finite() {
            return None;
        }
        out.push((c, name.to_owned(), Some(new)));
    }
    Some(out)
}

pub(in crate::script) fn effect_numeric_variable(w: &mut World, ctx: &EffectCtx) {
    if let Some(set) = ctx.lk.strip_suffix("_to_random") {
        // `set_variable_to_random = { var = x min = -0.1 max = 0.25 integer = yes }`: a value
        // from a repeatable roll of the day, the country and the variable's name.
        let parsed = ctx.v.as_block().and_then(|b| {
            let name = b.get_str("var")?;
            let bound = |k: &str, default: f64| b.get(k).map_or(Some(default), |x| script_number(w, x, ctx.root, ctx.scope));
            Some((name.to_owned(), bound("min", 0.0)?, bound("max", 1.0)?, b.get_str("integer") == Some("yes")))
        });
        let Some((name, min, max, integer)) = parsed.filter(|(_, min, max, _)| min <= max) else {
            audit_unsupported("effect", ctx.key);
            return;
        };
        let salt = name.bytes().fold(0x7E5u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
        let unit = crate::script::stable_roll(w.day, CountryId(ctx.country), salt) as f64 / (1u64 << 31) as f64;
        let value = if integer {
            (min.ceil() + (unit * (max.floor() - min.ceil() + 1.0)).floor()).min(max.floor())
        } else {
            min + unit * (max - min)
        };
        let synthetic = ScriptValue::Block(crate::pdx::Script {
            items: vec![crate::pdx::ScriptItem { key: Some(name), op: crate::pdx::Op::Eq, value: ScriptValue::Scalar(value.to_string()) }],
        });
        let inner = EffectCtx { lk: set, v: &synthetic, ..*ctx };
        return effect_numeric_variable(w, &inner);
    }
    let Some(updates) = variable_updates(w, ctx.lk, ctx.v, ctx.root, ctx.scope) else {
        crate::script::audit_rejected_effect(ctx.key);
        return;
    };
    let native_updates = native_country_variable_updates(w, ctx, &updates);
    let refs: Vec<_> = if matches!(ctx.lk, "set_variable" | "set_temp_variable") {
        ctx.v
            .as_block()
            .map(|b| {
                let values: Vec<_> = if let Some(name) = b.get_str("var") {
                    vec![(name, b.get("value"))]
                } else {
                    b.items.iter().filter_map(|i| Some((i.key.as_deref()?, Some(&i.value)))).collect()
                };
                values
                    .into_iter()
                    .filter_map(|(name, value)| {
                        let m = script_mio_ref(w, value?.as_str()?, ctx.root, ctx.scope)?;
                        let raw = name.strip_prefix("var:").unwrap_or(name);
                        let (c, name) = if ctx.lk == "set_temp_variable" {
                            (GLOBAL_VARS, raw)
                        } else if let Some(global) = global_name(raw) {
                            (GLOBAL_VARS, global)
                        } else {
                            variable_target(w, raw, ctx.root, ctx.scope)?
                        };
                        Some((c, name.to_owned(), m))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    for ((c, name, value), native) in updates.into_iter().zip(native_updates) {
        if ctx.lk.contains("temp_variable") {
            store_temp(&name, value);
            if let Some((_, _, mio)) = refs.iter().find(|(_, variable, _)| variable == &name) {
                store_temp_mio(&name, *mio);
            }
        } else {
            for i in &mut w.production.mio.mios {
                i.variable_refs.retain(|r| (r.country, r.name.as_str()) != (c, name.as_str()));
            }
            if let Some((_, _, m)) = refs.iter().find(|(owner, variable, _)| (*owner, variable.as_str()) == (c, name.as_str()))
                && let Some(mio) = w.production.mio.mios.get_mut(*m as usize)
            {
                let list = &mut mio.variable_refs;
                list.push(crate::sim::mio::MioVariableReference { country: c, name: name.clone() });
                list.sort();
            }
            if c == GLOBAL_VARS {
                match value {
                    Some(value) => {
                        w.script_vars.global_vars.insert(name, value);
                    }
                    None => {
                        w.script_vars.global_vars.remove(&name);
                    }
                }
            } else if let Some(vars) = w.script_vars.country_vars.get_mut(c as usize) {
                match native {
                    Some(Some(raw)) => vars.set_proven(name, raw),
                    Some(None) => vars.clear_proven(&name),
                    None => match value {
                        Some(value) => {
                            vars.insert(name, value);
                        }
                        None => {
                            vars.remove(&name);
                        }
                    },
                }
            }
        }
    }
}

pub(in crate::script) fn condition_temp_variable(w: &World, key: &str, value: &ScriptValue, root: u16, scope: Scope) -> Option<bool> {
    let updates = variable_updates(w, key, value, root, scope)?;
    for (_, name, value) in updates {
        store_temp(&name, value);
    }
    Some(true)
}

pub(in crate::script) fn check_script_variable(w: &World, b: &Script, root: u16, scope: Scope) -> Option<bool> {
    let current = |name: &str| {
        script_variable(w, name, root, scope)
            .or_else(|| variable_target(w, name, root, scope).map(|_| 0.0))
            .or_else(|| global_name(name.strip_prefix("var:").unwrap_or(name)).map(|_| 0.0))
    };
    aoww_script_ops::numeric::check_variable(b, &current, &|v| script_number(w, v, root, scope))
}
