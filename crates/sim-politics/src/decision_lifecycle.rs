//! Runtime decision numbers and actual completion-based cooldowns (save v107).
use super::{Bin, NONE, PoliticsHost, World};
use crate::targeted_decision_candidates::TargetId;
use crate::targeted_economy::{for_each_targeted_block, targeted_block_target};
use crate::targeted_runtime_state::selected_targeted_instances;
use crate::world_view::{split_country_books, split_event_queue};
use aoww_data::modifiers::CountryMods;
use aoww_data::world_data::PARTIES;
use aoww_script::{Script, ScriptValue};
use aoww_types::CountryId;
use std::collections::HashMap;

pub fn decision_numbers(w: &World, host: &dyn PoliticsHost, owner: CountryId, d: u16) -> Option<(i32, u32, u32)> {
    let def = w.st.decision_data.decisions.get(d as usize)?;
    let cost = decision_number(w, host, owner, &def.cost_variable, def.cost as f64)?.max(0.0);
    if cost > (i32::MAX / 100) as f64 {
        return None;
    }
    let remove = decision_number(w, host, owner, &def.remove_days_variable, def.days_remove as f64)?;
    let days = if remove == -1.0 { u32::MAX } else { aoww_types::cast::f64_to_u32(remove.max(0.0)) };
    let cooldown =
        aoww_types::cast::f64_to_u32(decision_number(w, host, owner, &def.reenable_days_variable, def.days_re_enable as f64)?.max(0.0));
    Some((aoww_types::cast::f64_to_i32(cost), days, cooldown))
}

/// Checks whether `owner` is eligible to manually complete `mission`.
/// Pure read-only query: does not modify state, political power, active missions, or triggers.
pub fn mission_completion_eligibility(
    w: &World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    mission: u16,
) -> Result<(), MissionCompletionError> {
    let c = owner.index();
    if c >= w.st.n_countries || w.alive.get(c) != Some(&true) {
        return Err(MissionCompletionError::InvalidCountry);
    }
    let Some(def) = w.st.decision_data.missions.get(mission as usize) else {
        return Err(MissionCompletionError::InvalidMission);
    };
    let Some(am) = w.statecraft.missions.active_missions.get(c).and_then(|list| list.iter().find(|am| am.mission_idx == mission)) else {
        return Err(MissionCompletionError::NotActive);
    };
    if !def.selectable {
        return Err(MissionCompletionError::NotSelectable);
    }
    if am.days_left == 0 {
        return Err(MissionCompletionError::Expired);
    }
    let cancel = def.cancel_trigger.as_ref().is_some_and(|s| host.script_trigger(w, s, owner) == Some(true))
        || (def.cancel_if_not_visible && def.visible.as_ref().is_some_and(|s| host.script_trigger(w, s, owner) == Some(false)));
    if cancel {
        return Err(MissionCompletionError::Cancelled);
    }
    if let Some(av) = &def.available {
        match host.script_trigger(w, av, owner) {
            Some(true) => {}
            Some(false) => return Err(MissionCompletionError::Unavailable),
            None => return Err(MissionCompletionError::Unknown),
        }
    }
    Ok(())
}

/// Pair-specific modifiers from ordinary timers and selected targeted states.
#[cfg(any(test, feature = "test-support"))]
pub fn active_targeted_combat_modifiers(w: &World, host: &dyn PoliticsHost, actor: u16, enemy: u16) -> (f32, f32, f32) {
    match try_active_targeted_combat_modifiers(w, host, actor, enemy) {
        Ok(value) => value,
        Err(error) => {
            host.report_reward_failure(&format!("targeted_runtime_combat: {error}"));
            (0.0, 0.0, 0.0)
        }
    }
}

/// Check retained targeted runtime admission. Other source-number policies
/// remain those of the existing combat projection, not a raw numeric proof.
pub fn try_active_targeted_combat_modifiers(w: &World, host: &dyn PoliticsHost, actor: u16, enemy: u16) -> Result<(f32, f32, f32), String> {
    let selected = selected_targeted_instances(w, CountryId(actor))?;
    let mut sum = host.operation_tokens_targeted_combat(w, CountryId(actor), enemy)?;
    let Some(active) = w.statecraft.decisions.decisions_active.get(actor as usize) else { return Ok(sum) };
    let mut add = |block: &Script, from: Option<u16>, constants: Option<&HashMap<String, String>>| -> bool {
        let target = match block.get_str("tag") {
            Some("ROOT" | "THIS") => Some(actor),
            Some("FROM") => from,
            Some(tag) => w.st.tag_lookup.get(tag).copied(),
            None => None,
        };
        if target != Some(enemy) {
            return false;
        }
        for item in &block.items {
            let Some(key) = item.key.as_deref() else { continue };
            let slot = match key {
                "attack_bonus_against" => &mut sum.0,
                "defense_bonus_against" => &mut sum.1,
                "breakthrough_bonus_against" => &mut sum.2,
                _ => continue,
            };
            if let Some(value) =
                targeted_modifier_number(w, host, &item.value, CountryId(actor), constants).filter(|v| v.abs() <= f32::MAX as f64)
            {
                *slot += aoww_types::cast::f64_to_f32(value);
            }
        }
        true
    };
    for &(id, end) in active {
        if end <= w.day {
            continue;
        }
        if let Some(def) = w.st.decision_data.decisions.get(id as usize) {
            for source in &def.targeted_modifiers {
                if add(&source.block, None, Some(&source.constants)) {
                    break;
                }
            }
        }
    }
    for active in selected {
        let from = match active.target {
            TargetId::Country(c) => Some(c),
            _ => None,
        };
        if let Some(def) = w.st.targeted_decisions.find_record(&active.category_id, &active.decision_id) {
            for item in def.raw_body.items.iter().filter(|i| i.key.as_deref() == Some("targeted_modifier")) {
                if let Some(block) = item.value.as_block()
                    && add(block, from, None)
                {
                    break;
                }
            }
        }
    }
    Ok(sum)
}

/// Manually completes a selectable mission for `owner` if eligible.
pub fn complete_selectable_mission(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    mission: u16,
) -> Result<(), MissionCompletionError> {
    mission_completion_eligibility(w, host, owner, mission)?;
    let c = owner.index();
    let pos = w
        .statecraft
        .missions
        .active_missions
        .get(c)
        .and_then(|list| list.iter().position(|am| am.mission_idx == mission))
        .ok_or(MissionCompletionError::NotActive)?;
    execute_mission_completion(w, host, owner, mission, pos);
    Ok(())
}

/// Expire ordinary decision modifiers after crossing the exclusive day
/// boundary, before the next day's production. Removal callbacks keep their
/// established daily phase; only countries with a just-expired timer refresh.
pub fn refresh_decision_modifiers_at_day_boundary(w: &mut World, host: &dyn PoliticsHost) {
    for c in 0..w.st.n_countries {
        let expired = w.statecraft.decisions.decisions_active.get(c).is_some_and(|list| list.iter().any(|(_, end)| *end == w.day));
        if expired {
            host.refresh_country_mods_of(w, aoww_types::cast::to_u16(c));
        }
    }
}

pub fn targeted_modifier_number(
    w: &World,
    host: &dyn PoliticsHost,
    value: &ScriptValue,
    owner: CountryId,
    constants: Option<&HashMap<String, String>>,
) -> Option<f64> {
    if let Some(raw) = value.as_str().and_then(|token| constants.and_then(|table| table.get(token))) {
        return raw.parse::<f64>().ok().filter(|value| value.is_finite());
    }
    host.country_script_number(w, value, owner).filter(|value| value.is_finite())
}

fn validate_targeted_decision_modifier(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    from: Option<u16>,
    block: &Script,
    constants: Option<&HashMap<String, String>>,
) {
    let target = match block.get_str("tag") {
        Some("ROOT" | "THIS") => Some(owner.raw()),
        Some("FROM") => from,
        Some(tag) => w.st.tag_lookup.get(tag).copied(),
        None => None,
    };
    if target.is_none() {
        host.note_reward_failure(w, owner, "decision_targeted_modifier_target");
    }
    for item in &block.items {
        let Some(key) = item.key.as_deref() else { continue };
        if key == "tag" {
            continue;
        }
        if !matches!(
            key,
            "attack_bonus_against"
                | "defense_bonus_against"
                | "breakthrough_bonus_against"
                | "targeted_legitimacy_daily"
                | "cic_to_target_factor"
                | "mic_to_target_factor"
                | "extra_trade_to_target_factor"
                | "trade_cost_for_target_factor"
        ) || targeted_modifier_number(w, host, &item.value, owner, constants).is_none_or(|v| v.abs() > f32::MAX as f64)
        {
            host.note_reward_failure(w, owner, key);
        }
    }
}

/// The `targeted_legitimacy_daily` that the ideas, active ordinary decisions and selected targeted states of
/// other countries aim at the government in exile `exile` (points a day, summed over the sources).
pub fn targeted_legitimacy_daily(w: &World, host: &dyn PoliticsHost, exile: u16) -> f64 {
    let mut total = 0.0;
    for actor in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if actor == exile {
            continue;
        }
        for_each_targeted_block(w, actor, |from, block, constants| {
            if targeted_block_target(w, block, actor, from) != Some(exile) {
                return;
            }
            for item in &block.items {
                if item.key.as_deref() == Some("targeted_legitimacy_daily")
                    && let Some(v) = targeted_modifier_number(w, host, &item.value, CountryId(actor), constants)
                {
                    total += v;
                }
            }
        });
    }
    total
}

/// Derived from ordinary timers and selected targeted states; never add
/// permanent modifiers.
pub fn add_active_decision_modifiers(w: &mut World, host: &dyn PoliticsHost, owner: CountryId) {
    let c = owner.index();
    let mut blocks = Vec::new();
    let mut targeted_blocks = Vec::new();
    for &(d, end) in w.statecraft.decisions.decisions_active.get(c).into_iter().flatten() {
        if end <= w.day {
            continue;
        }
        if let Some(def) = w.st.decision_data.decisions.get(d as usize) {
            if let Some(block) = &def.modifier {
                blocks.push((block.clone(), def.ideology_acceptance.clone()));
            }
            targeted_blocks
                .extend(def.targeted_modifiers.iter().map(|source| (None, source.block.clone(), Some(source.constants.clone()))));
        }
    }
    let selected = match selected_targeted_instances(w, owner).map(|rows| rows.cloned().collect::<Vec<_>>()) {
        Ok(rows) => rows,
        Err(error) => {
            host.note_reward_failure(w, owner, &format!("targeted_runtime_country_modifiers: {error}"));
            Vec::new()
        }
    };
    for active in selected {
        if let Some(def) = w.st.targeted_decisions.find_record(&active.category_id, &active.decision_id) {
            if let Some(block) = def.raw_body.get("modifier").and_then(|v| v.as_block()) {
                blocks.push((block.clone(), def.ideology_acceptance.clone()));
            }
            let from = match active.target {
                TargetId::Country(c) => Some(c),
                _ => None,
            };
            for item in def.raw_body.items.iter().filter(|i| i.key.as_deref() == Some("targeted_modifier")) {
                if let Some(block) = item.value.as_block() {
                    targeted_blocks.push((from, block.clone(), None));
                }
            }
        }
    }
    for (from, block, constants) in targeted_blocks {
        validate_targeted_decision_modifier(w, host, owner, from, &block, constants.as_ref());
    }
    for (block, raw) in blocks {
        for item in &block.items {
            let Some(key) = item.key.as_deref() else { continue };
            if PARTIES.iter().any(|group| key == format!("{group}_acceptance")) {
                if raw.as_ref().and_then(|source| source.get(key)).flatten().is_none() {
                    host.note_reward_failure(w, owner, key);
                }
                continue;
            }
            let Some(value) = host.country_script_number(w, &item.value, owner).filter(|v| v.is_finite() && v.abs() <= f32::MAX as f64)
            else {
                host.note_reward_failure(w, owner, key);
                continue;
            };
            if !CountryMods::supports(key) && !w.st.doctrine_data.supports_mastery_gain_modifier(key) {
                host.note_reward_failure(w, owner, key);
                continue;
            }
            if let Some(mods) = split_country_books(w).0.countries.country_mods.get_mut(c) {
                mods.add(key, aoww_types::cast::f64_to_f32(value));
            }
        }
    }
}

fn decision_number(w: &World, host: &dyn PoliticsHost, owner: CountryId, variable: &Option<String>, fallback: f64) -> Option<f64> {
    variable
        .as_ref()
        .map_or(Some(fallback), |name| host.country_script_number(w, &ScriptValue::Scalar(name.clone()), owner))
        .filter(|v| v.is_finite())
}

pub fn start_decision_cooldown(w: &mut World, host: &dyn PoliticsHost, c: u16, d: u16) {
    let i = c as usize;
    if let Some(cooldowns) = w.statecraft.decisions.decision_cooldowns.get_mut(i) {
        cooldowns.retain(|x| x.0 != d);
    }
    if let Some((_, _, days)) = decision_numbers(w, host, CountryId(c), d)
        && days > 0
        && let Some(cooldowns) = w.statecraft.decisions.decision_cooldowns.get_mut(i)
    {
        cooldowns.push((d, w.day.saturating_add(days)));
    }
}

pub fn mission_timeout(w: &World, host: &dyn PoliticsHost, owner: CountryId, m: u16) -> Option<u32> {
    let def = w.st.decision_data.missions.get(m as usize)?;
    Some(aoww_types::cast::f64_to_u32(decision_number(w, host, owner, &def.timeout_variable, def.days_mission_timeout as f64)?.max(0.0)))
}

pub fn state_decision_cooldowns(w: &mut World, b: &mut Bin) {
    w.statecraft.decisions.state_cooldowns(b, w.st.n_countries, w.st.decision_data.decisions.len());
}

/// Internal execution helper: removes the active mission first,
/// preserves and restores `script_from` context, and runs `complete_effect`.
pub fn execute_mission_completion(w: &mut World, host: &dyn PoliticsHost, owner: CountryId, mission: u16, pos: usize) {
    let c = owner.index();
    let Some(missions) = w.statecraft.missions.active_missions.get_mut(c) else {
        return;
    };
    if missions.get(pos).is_some_and(|am| am.mission_idx == mission) {
        missions.remove(pos);
    } else if let Some(idx) = missions.iter().position(|am| am.mission_idx == mission) {
        missions.remove(idx);
    } else {
        return;
    }
    let effect = w.st.decision_data.missions.get(mission as usize).and_then(|m| m.complete_effect.clone());
    if let Some(e) = effect {
        let prev_from = w.event_queue.script_from;
        split_event_queue(w).0.event_queue.script_from = NONE;
        host.run_effects(w, &e, owner);
        split_event_queue(w).0.event_queue.script_from = prev_from;
    }
}

pub use aoww_types::outcomes::MissionCompletionError;
