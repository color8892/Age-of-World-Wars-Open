//! The currently modelled subset of OOB-style script rewards.
use super::{EffectCtx, Scope, Script, ScriptValue, World, audit_unsupported};
use crate::history_oob::OobTemplate;
use crate::script::tag_index;
use crate::sim::CountryId;
use crate::sim::DivisionTemplate;
use crate::sim::scripted_army::grant_script_divisions;
use crate::sim::scripted_army::grant_script_template;
use crate::sim::scripted_army::script_deployment_allowed;

fn integer(value: &ScriptValue, max: u32) -> Option<u32> {
    let number = value.as_f64()?;
    (number.is_finite() && number >= 0.0 && number.fract() == 0.0 && number <= f64::from(max)).then(|| aoww_types::cast::f64_to_u32(number))
}

fn factor(block: &Script, key: &str, default: f32) -> Option<f32> {
    let Some(value) = block.get(key) else {
        return Some(default);
    };
    let value = value.as_f64()?;
    (value.is_finite() && (0.0..=1.0).contains(&value)).then(|| aoww_types::cast::f64_to_f32(value))
}

// The outer quoted division string retains its escapes in the PDX parser.
fn unquote_nested(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut result = String::with_capacity(text.len());
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(next) = chars.next_if(|&next| next == '"' || next == '\\')
        {
            result.push(next);
        } else {
            result.push(ch);
        }
    }
    result
}

pub(super) fn effect_army_rewards(w: &mut World, ctx: &EffectCtx) {
    let result = match ctx.lk {
        "division_template" => script_template(w, ctx),
        "create_unit" => script_create_unit(w, ctx),
        _ => None,
    };
    if result.is_none() {
        audit_unsupported("effect", ctx.key);
    }
}

fn script_template(w: &mut World, ctx: &EffectCtx) -> Option<()> {
    let Scope::Country(owner) = ctx.scope else {
        return None;
    };
    let block = ctx.v.as_block()?;
    let name = block.get_str("name").or_else(|| block.get_str("localization_key")).filter(|name| !name.is_empty())?;
    let mut source = OobTemplate { name: name.to_owned(), is_army_hq: block.get_str("is_army_hq") == Some("yes"), ..Default::default() };
    for (key, support) in [("regiments", false), ("support", true)] {
        if let Some(value) = block.get(key) {
            let units = value.as_block()?;
            for item in &units.items {
                let unit = item.key.as_deref()?;
                item.value.as_block()?;
                // Do not turn typoed/unknown battalions into infantry.
                if w.st.unit_data.get(unit).is_none()
                    && !matches!(
                        unit,
                        "infantry" | "cavalry" | "motorized" | "light_armor" | "artillery_brigade" | "artillery" | "engineer" | "recon"
                    )
                {
                    return None;
                }
                // Script rewards may explicitly grant initially inactive
                // native battalions (Italy's camelry is one such reward).
                // Template role and equipment validation still apply below.
                if support && !matches!(unit, "artillery" | "engineer" | "recon") && !w.st.unit_data.get(unit).is_some_and(|u| u.is_support)
                {
                    return None;
                }
                let slots = if support { &mut source.support } else { &mut source.battalions };
                let count = slots.entry(unit.to_owned()).or_default();
                *count = count.checked_add(1)?;
                if !support {
                    let cell = item.value.as_block()?;
                    if let (Some(x), Some(y)) = (cell.get("x"), cell.get("y")) {
                        source.cells.push((
                            aoww_types::cast::to_u8(integer(x, 4)?),
                            aoww_types::cast::to_u8(integer(y, 4)?),
                            unit.to_owned(),
                        ));
                    }
                }
            }
        }
    }
    if source.battalions.is_empty() {
        return None;
    }
    // Aggregate fields are u8 even when different unit names share a slot.
    let battalions: usize = source.battalions.values().map(|&n| n as usize).sum();
    if battalions > 255 {
        return None;
    }
    let priority = match block.get("priority") {
        Some(v) => aoww_types::cast::to_u8(integer(v, 2)?),
        None => DivisionTemplate::PRIORITY_NORMAL,
    };
    grant_script_template(w, CountryId(owner), &source, priority).ok()
}

fn script_create_unit(w: &mut World, ctx: &EffectCtx) -> Option<()> {
    let block = ctx.v.as_block()?;
    let owner = block.get_str("owner").and_then(|name| tag_index(w, name, ctx.root, ctx.scope))?;
    if !w.alive.get(owner as usize).copied().unwrap_or(false) {
        return None;
    }
    if block.get_str("allow_spawning_on_enemy_provs").is_some_and(|v| v != "no") || block.get("country_score").is_some() {
        return None;
    }
    let text = unquote_nested(block.get_str("division")?);
    let (parsed, warnings) = crate::pdx::parse(&text);
    if !warnings.is_empty() {
        return None;
    }
    let division = Script::from_block(&parsed, &Default::default());
    let template = division.get_str("division_template")?;
    if !w.training_state.templates.get(usize::from(owner))?.iter().any(|t| t.name == template) {
        // A missing template cannot safely be replaced by a similarly named one.
        if super::audit_detail_wanted(ctx.key) {
            super::audit_detail_print("create_unit.grant", "missing template");
        }
        super::audit_rejected_effect(ctx.key);
        return Some(());
    }
    let equipment = factor(&division, "start_equipment_factor", 1.0)?;
    let experience = factor(&division, "start_experience_factor", 0.0)?;
    let count = match block.get("count") {
        Some(v) => integer(v, 10_000)?,
        None => 1,
    };
    let explicit = block.get("prioritize_location").or_else(|| division.get("location")).or_else(|| division.get("province"));
    let suitable = |p: u32| script_deployment_allowed(w, CountryId(owner), p);
    let location = if let Some(value) = explicit {
        let p = integer(value, u32::MAX)?;
        if !suitable(p) {
            if super::audit_detail_wanted(ctx.key) {
                super::audit_detail_print(
                    "create_unit.location",
                    &format!("owner={owner} province={p} controller={:?}", w.controller.get(p as usize)),
                );
            }
            return None;
        }
        p
    } else if let Scope::State(state) = ctx.scope {
        w.st.states.get(state)?.provinces.iter().copied().filter(|&p| suitable(p)).min()?
    } else {
        let capital = w.capital.get(owner as usize).map_or(u32::MAX, |p| p.raw());
        if suitable(capital) { capital } else { (0..w.controller.len()).map(|p| aoww_types::cast::to_u32(p)).find(|&p| suitable(p))? }
    };
    grant_script_divisions(w, CountryId(owner), template, location, count, equipment, experience)
        .inspect_err(|reason| {
            if super::audit_detail_wanted(ctx.key) {
                super::audit_detail_print("create_unit.grant", reason);
            }
        })
        .ok()
}
