//! Decisions, missions and on-action dispatch.
use super::decision_state;
use super::{HashMap, NONE, World, hot_profile};
use crate::script::effect_dispatch::run_effects_batch;
use crate::script::event_dispatch::fire_weighted_random_events_entries;
use crate::script::event_dispatch::state_event_from;
use crate::script::event_sources::queue_daily_script_event;
use crate::script::event_timing::schedule_country_event;
use crate::script::event_timing::schedule_state_event;
use crate::sim::CountryId;
use crate::sim::decision_lifecycle::execute_mission_completion;
use crate::sim::decision_lifecycle::mission_timeout;
use crate::sim::decision_lifecycle::start_decision_cooldown;

/// Decision `d`'s standing for `owner`: `None` if not shown, else
/// `decision_state::*` and the days left (active or cooling down).
pub fn decision_state(w: &World, owner: CountryId, d: u16) -> Option<(u8, u32)> {
    use decision_state::*;
    let st = &*w.st;
    let def = st.decision_data.decisions.get(d as usize)?;
    let cat = st.decision_data.categories.get(def.category as usize)?;
    let c = owner.index();
    // Strict: a condition the interpreter cannot decide does not hold, so
    // no decision is shown or offered on a guess.
    let holds =
        |s: &Option<crate::pdx::Script>| s.as_ref().is_none_or(|s| crate::script::conditions::trigger(w, s, owner.raw()) == Some(true));
    if let Some(&(_, end)) = w.statecraft.decisions.decisions_active.get(c).into_iter().flatten().find(|x| x.0 == d) {
        return Some((ACTIVE, if end == u32::MAX { u32::MAX } else { end.saturating_sub(w.day) }));
    }
    if !holds(&cat.allowed) || !holds(&cat.visible) || !holds(&def.allowed) {
        return None;
    }
    let taken = w.statecraft.decisions.decisions_taken.get(c).into_iter().flatten().rev().find(|x| x.0 == d).map(|x| x.1);
    if def.fire_only_once && taken.is_some() {
        return None;
    }
    if !holds(&def.visible) {
        return None;
    }
    if let Some(&(_, ready)) = w.statecraft.decisions.decision_cooldowns.get(c).into_iter().flatten().find(|x| x.0 == d)
        && w.day < ready
    {
        return Some((COOLDOWN, ready - w.day));
    }
    if !holds(&def.available) || !holds(&def.custom_cost_trigger) {
        return Some((UNAVAILABLE, 0));
    }
    let Some((cost, _, _)) = crate::sim::decision_lifecycle::decision_numbers(w, owner, d) else { return Some((UNAVAILABLE, 0)) };
    if i64::from(w.politics.political_power.get(c).copied().unwrap_or(0)) < i64::from(cost) * 100 {
        return Some((NO_POWER, 0));
    }
    Some((READY, 0))
}

pub fn activate_mission(w: &mut World, country: CountryId, mission_id: &str) {
    if let Some((idx, _)) = w.st.decision_data.missions.iter().enumerate().find(|(_, m)| m.id == mission_id)
        && !w
            .statecraft
            .missions
            .active_missions
            .get(country.index())
            .is_some_and(|v| v.iter().any(|am| am.mission_idx == aoww_types::cast::to_u16(idx)))
    {
        let Some(days) = mission_timeout(w, country, aoww_types::cast::to_u16(idx)) else { return };
        if let Some(v) = w.statecraft.missions.active_missions.get_mut(country.index()) {
            v.push(crate::save::ActiveMission { mission_idx: aoww_types::cast::to_u16(idx), days_left: days.max(1) });
        }
        if let Some(slot) = w.statecraft.missions.mission_ever_activated.get_mut(country.index()).and_then(|r| r.get_mut(idx)) {
            *slot = true;
        }
    }
}

pub fn fire_on_action(w: &mut World, name: &str, root: u16, from: u16) {
    fire_on_action_with_state(w, name, root, from, None);
}

/// True when an event reference declares a delay of its own, so it belongs on
/// the hourly queue instead of the historical same-day queue.
pub(super) fn has_event_delay(v: &crate::pdx::ScriptValue) -> bool {
    let crate::pdx::ScriptValue::Block(b) = v else { return false };
    ["hours", "days", "months", "random_hours", "random_days", "random"].iter().any(|k| b.get(k).is_some())
}

pub(crate) fn init_missions(w: &mut World) {
    refresh_mission_activation(w);
}

/// Takes a decision if it can be taken now: pays its cost, runs its
/// effect and, if it lasts, keeps it active until `days_remove` is over.
pub(crate) fn take_decision(w: &mut World, owner: CountryId, d: u16) {
    if crate::sim::world_decisions::decision_state(w, owner, d).map(|s| s.0) != Some(decision_state::READY) {
        return;
    }
    let st = w.st.clone();
    let Some(def) = st.decision_data.decisions.get(d as usize) else { return };
    let c = owner.index();
    let Some((cost, days, cooldown)) = crate::sim::decision_lifecycle::decision_numbers(w, owner, d) else { return };
    if let Some(pp) = w.politics.political_power.get_mut(c) {
        *pp -= cost * 100;
    }
    if let Some(taken) = w.statecraft.decisions.decisions_taken.get_mut(c) {
        taken.retain(|x| x.0 != d);
        taken.push((d, w.day));
    }
    if let Some(cds) = w.statecraft.decisions.decision_cooldowns.get_mut(c) {
        cds.retain(|x| x.0 != d);
        if days == 0 && cooldown > 0 {
            cds.push((d, w.day.saturating_add(cooldown)));
        }
    }
    if days > 0
        && let Some(active) = w.statecraft.decisions.decisions_active.get_mut(c)
    {
        active.push((d, w.day.saturating_add(days)));
    }
    if let Some(e) = &def.complete_effect {
        crate::script::effect_dispatch::run_effects(w, e, owner.raw());
    }
    crate::sim::world_country::refresh_country_mods_of(w, owner.raw());
}

/// Cancellation wins over removal, including on the timer's last day.
/// Unknown conditions cannot cancel a timer. Detach before callbacks so
/// an effect can reactivate the same decision without losing its new timer.
pub(crate) fn expire_decisions(w: &mut World) {
    let st = w.st.clone();
    for c in 0..st.n_countries {
        if let Some(cds) = w.statecraft.decisions.decision_cooldowns.get_mut(c) {
            cds.retain(|x| x.1 > w.day);
        }
        let Some(active) = w.statecraft.decisions.decisions_active.get(c).filter(|v| !v.is_empty()).cloned() else {
            continue;
        };
        for (d, end) in active {
            if !w.statecraft.decisions.decisions_active.get(c).is_some_and(|v| v.contains(&(d, end))) {
                continue;
            }
            let Some(def) = st.decision_data.decisions.get(d as usize) else { continue };
            let holds = |s: &Option<crate::pdx::Script>| {
                s.as_ref().is_some_and(|s| crate::script::conditions::trigger(w, s, aoww_types::cast::to_u16(c)) == Some(true))
            };
            let cancel = holds(&def.cancel_trigger)
                || (def.cancel_if_not_visible
                    && def
                        .visible
                        .as_ref()
                        .is_some_and(|s| crate::script::conditions::trigger(w, s, aoww_types::cast::to_u16(c)) == Some(false)));
            let remove = !cancel && (end <= w.day || holds(&def.remove_trigger));
            if !cancel && !remove {
                continue;
            }
            if let Some(v) = w.statecraft.decisions.decisions_active.get_mut(c) {
                v.retain(|x| *x != (d, end));
            }
            start_decision_cooldown(w, aoww_types::cast::to_u16(c), d);
            if let Some(e) = if cancel { &def.cancel_effect } else { &def.remove_effect } {
                crate::script::effect_dispatch::run_effects(w, e, aoww_types::cast::to_u16(c));
            }
            crate::sim::world_country::refresh_country_mods_of(w, aoww_types::cast::to_u16(c));
        }
    }
}

pub(super) fn refresh_mission_activation(w: &mut World) {
    use std::sync::atomic::{AtomicU8, Ordering};

    let st = w.st.clone();
    let missions = &st.decision_data.missions;
    let nc_usize = st.n_countries;
    if nc_usize == 0 || missions.is_empty() || !missions.iter().any(|m| m.activation.is_some()) {
        return;
    }
    let facts = st.decision_data.mission_facts();
    // The (mission, country) pairs judged today, in the order the
    // activations are applied.
    let mut work: Vec<(u16, u16)> = Vec::with_capacity(missions.len());
    let nc = aoww_types::cast::to_u16(nc_usize);
    // Countries by tag; only built if tags are not 1-to-1 with countries.
    let unique_tags = st.tag_lookup.len() == nc_usize;
    let mut by_tag: Option<HashMap<&str, Vec<u16>>> = None;
    // Untargeted missions can have expensive world-wide conditions.
    // Spread those checks across a week; tagged missions remain daily.
    let weekly_first = ((7 - w.day % 7) % 7) as u16;
    let ever_activated = &w.statecraft.missions.mission_ever_activated;
    let should_check = |m: &crate::decisions::Mission, m_idx: usize, c: u16| -> bool {
        !(m.fire_only_once && ever_activated.get(c as usize).and_then(|row| row.get(m_idx)).copied().unwrap_or(false))
    };
    for (m_idx, m) in missions.iter().enumerate() {
        let Some(fact) = facts.get(m_idx) else { continue };
        if m.activation.is_none() || fact.always_false {
            continue;
        }
        let tags_slice: Option<&[String]> = fact.allowed_tags.as_deref().or_else(|| fact.direct_tag.as_ref().map(std::slice::from_ref));
        match tags_slice {
            Some(tags) if unique_tags => {
                for tag in tags {
                    if let Some(&c) = st.tag_lookup.get(tag.as_str())
                        && should_check(m, m_idx, c)
                    {
                        work.push((aoww_types::cast::to_u16(m_idx), c));
                    }
                }
            }
            Some(tags) => {
                let map = by_tag.get_or_insert_with(|| {
                    let mut m: HashMap<&str, Vec<u16>> = HashMap::with_capacity(nc_usize);
                    for c in 0..nc {
                        if let Some(tag) = st.tags.get(c as usize) {
                            m.entry(tag.as_str()).or_default().push(c);
                        }
                    }
                    m
                });
                for tag in tags {
                    if let Some(cs) = map.get(tag.as_str()) {
                        for &c in cs {
                            if should_check(m, m_idx, c) {
                                work.push((aoww_types::cast::to_u16(m_idx), c));
                            }
                        }
                    }
                }
            }
            None if w.day == 0 => {
                work.extend((0..nc).filter(|&c| should_check(m, m_idx, c)).map(|c| (aoww_types::cast::to_u16(m_idx), c)));
            }
            None => {
                work.extend(
                    (weekly_first..nc).step_by(7).filter(|&c| should_check(m, m_idx, c)).map(|c| (aoww_types::cast::to_u16(m_idx), c)),
                );
            }
        }
    }
    if work.is_empty() {
        return;
    }
    let categories = &st.decision_data.categories;
    let judge = |world: &World, m_idx: u16, c: u16| {
        let Some(m) = missions.get(m_idx as usize) else { return false };
        let Some(category) = categories.get(m.category as usize) else { return false };
        let holds =
            |s: &Option<crate::pdx::Script>| s.as_ref().is_none_or(|s| crate::script::conditions::trigger(world, s, c) == Some(true));
        holds(&category.allowed)
            && holds(&category.visible)
            && holds(&m.allowed)
            && holds(&m.visible)
            && m.activation.as_ref().is_some_and(|act| crate::script::conditions::trigger(world, act, c) == Some(true))
    };
    // Conditions are pure functions of the world, so the ones that do not
    // read the active missions can all be judged up front, in parallel;
    // the others (which the applied activations of earlier missions can
    // change) are judged in turn below, as before.
    thread_local! {
        static CAT_CACHE_SCRATCH: std::cell::RefCell<Vec<AtomicU8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let needed = categories.len() * nc_usize;
    let world: &World = w;
    let compute_ahead = |cat_cache: &[AtomicU8]| -> Vec<Option<bool>> {
        work.iter()
            .map(|&(m_idx, c)| {
                facts.get(m_idx as usize).is_some_and(|f| !f.reads_active).then(|| {
                    let Some(m) = missions.get(m_idx as usize) else { return false };
                    let holds = |s: &Option<crate::pdx::Script>| {
                        s.as_ref().is_none_or(|s| crate::script::conditions::trigger(world, s, c) == Some(true))
                    };
                    let Some(slot) = cat_cache.get(m.category as usize * nc_usize + c as usize) else { return false };
                    let cat_ok = match slot.load(Ordering::Relaxed) {
                        1 => false,
                        2 => true,
                        _ => {
                            let Some(category) = categories.get(m.category as usize) else { return false };
                            let ok = holds(&category.allowed) && holds(&category.visible);
                            slot.store(1 + u8::from(ok), Ordering::Relaxed);
                            ok
                        }
                    };
                    cat_ok
                        && holds(&m.allowed)
                        && holds(&m.visible)
                        && m.activation.as_ref().is_some_and(|act| crate::script::conditions::trigger(world, act, c) == Some(true))
                })
            })
            .collect()
    };
    let ahead: Vec<Option<bool>> = CAT_CACHE_SCRATCH.with(|cell| {
        if let Ok(mut scratch) = cell.try_borrow_mut() {
            if scratch.len() < needed {
                scratch.resize_with(needed, || AtomicU8::new(0));
            }
            for slot in scratch.iter_mut().take(needed) {
                *slot.get_mut() = 0;
            }
            compute_ahead(scratch.get(..needed).unwrap_or(&[]))
        } else {
            let fallback: Vec<AtomicU8> = (0..needed).map(|_| AtomicU8::new(0)).collect();
            compute_ahead(&fallback)
        }
    });
    for (&(m_idx, c), ahead) in work.iter().zip(ahead) {
        let Some(m) = missions.get(m_idx as usize) else { continue };
        let active = match ahead {
            Some(a) => a,
            None => judge(w, m_idx, c),
        };
        let (ci, mi) = (c as usize, m_idx as usize);
        let seen = w.statecraft.missions.mission_activation_seen.get(ci).and_then(|r| r.get(mi)).copied().unwrap_or(false);
        let ever = w.statecraft.missions.mission_ever_activated.get(ci).and_then(|r| r.get(mi)).copied().unwrap_or(false);
        let already_active = w.statecraft.missions.active_missions.get(ci).is_some_and(|v| v.iter().any(|am| am.mission_idx == m_idx));
        if active && !seen && (!m.fire_only_once || !ever) && !already_active {
            let Some(days) = mission_timeout(w, CountryId(c), m_idx) else { continue };
            if let Some(v) = w.statecraft.missions.active_missions.get_mut(ci) {
                v.push(crate::save::ActiveMission { mission_idx: m_idx, days_left: days });
            }
            if let Some(slot) = w.statecraft.missions.mission_ever_activated.get_mut(ci).and_then(|r| r.get_mut(mi)) {
                *slot = true;
            }
        }
        if let Some(slot) = w.statecraft.missions.mission_activation_seen.get_mut(ci).and_then(|r| r.get_mut(mi)) {
            *slot = active;
        }
    }
}

pub(crate) fn fire_on_action_with_state(w: &mut World, name: &str, root: u16, from: u16, state: Option<usize>) {
    let profiling = hot_profile::runtime_enabled();
    let enter = profiling.then(|| hot_profile::named("on_action enter state context"));
    let _state_scope = crate::script::OnActionStateContext::enter(w, state);
    drop(enter);
    let st = w.st.clone();
    let Some(action) = st.on_actions.get(name) else {
        return;
    };
    fire_on_action_resolved(w, &st, name, action, root, from, profiling);
}

pub(crate) fn fire_on_action_resolved(
    w: &mut World,
    st: &crate::sim::Static,
    name: &str,
    action: &crate::on_actions::OnActionDef,
    root: u16,
    from: u16,
    profiling: bool,
) {
    let _present = profiling.then(|| hot_profile::named("on_action present (clone+run)"));
    let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
    (w.event_queue.script_from, w.event_queue.script_from_state) = (from, usize::MAX);
    let run = profiling.then(|| {
        hot_profile::named(match name {
            "on_daily" => "on_action effects: on_daily",
            "on_weekly" => "on_action effects: on_weekly",
            "on_monthly" => "on_action effects: on_monthly",
            n if n.starts_with("on_daily_") => "on_action effects: on_daily_<tag>",
            n if n.starts_with("on_weekly_") => "on_action effects: on_weekly_<tag>",
            n if n.starts_with("on_monthly_") => "on_action effects: on_monthly_<tag>",
            _ => "on_action effects: other",
        })
    });
    run_effects_batch(w, &action.effects, root);
    drop(run);
    for value in &action.events {
        if crate::sim::world_decisions::has_event_delay(value) {
            // Declared delays go through the hourly queue; the day queue below
            // keeps the historical zero-delay timing untouched.
            schedule_country_event(w, value, from, CountryId(root));
            continue;
        }
        let ev_id = match value {
            crate::pdx::ScriptValue::Scalar(s) | crate::pdx::ScriptValue::OriginalScalar(s) => Some(s.as_str()),
            // A zero-delay block delivers the same day, like the scalar ids.
            crate::pdx::ScriptValue::Block(b) => b.get_str("id"),
        };
        let Some(ev_id) = ev_id else { continue };
        // 原版 id 比對不分大小寫（docs/data.md#data-audit-tools-事件引用歸因）。
        if let Some(e) = st.events.index_of(ev_id)
            && let Some(def) = st.events.events.get(e as usize)
        {
            let owner = if def.news && from == NONE { 0 } else { root as usize };
            if def.fire_only_once && w.script_vars.flags.get(owner).is_some_and(|flags| flags.contains(&def.once_marker)) {
                continue;
            }
            queue_daily_script_event(w, e, CountryId(root), from);
        }
    }
    // A `unit_leader_event` is written in a character scope; an on_action has no
    // leader, so it is delivered to the action's country (documented limit).
    for value in &action.leader_events {
        schedule_country_event(w, value, root, CountryId(root));
    }
    if !action.random_events.is_empty() {
        let weighted = profiling.then(|| hot_profile::named("on_action weighted random events"));
        fire_weighted_random_events_entries(w, name, &action.random_events, root, from);
        drop(weighted);
    }
    (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
}

/// Nuclear callbacks use the struck STATE as FROM, rather than its country.
pub(crate) fn fire_state_on_action(w: &mut World, name: &str, root: u16, state: usize) {
    let _state_scope = crate::script::OnActionStateContext::enter(w, None);
    if root as usize >= w.st.n_countries || state >= w.st.states.len() {
        return;
    }
    let st = w.st.clone();
    let Some(action) = st.on_actions.get(name) else {
        return;
    };
    let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
    (w.event_queue.script_from, w.event_queue.script_from_state) = (NONE, state);
    for effect in &action.effects {
        crate::script::effect_dispatch::run_effects(w, effect, root);
    }
    for value in &action.events {
        if crate::sim::world_decisions::has_event_delay(value) {
            schedule_state_event(w, value, state, CountryId(root));
            continue;
        }
        let id = match value {
            crate::pdx::ScriptValue::Scalar(s) | crate::pdx::ScriptValue::OriginalScalar(s) => Some(s.as_str()),
            // A zero-delay block delivers the same day, like the scalar ids.
            crate::pdx::ScriptValue::Block(b) => b.get_str("id"),
        };
        let Some(id) = id else { continue };
        if let Some(event) = st.events.index_of(id)
            && let Some(from) = state_event_from(w, state)
        {
            queue_daily_script_event(w, event, CountryId(root), from);
        }
    }
    for value in &action.state_events {
        let recipient = state_event_recipient(w, value, state);
        schedule_state_event(w, value, state, CountryId(recipient));
    }
    (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
}

/// The country a `state_event` reference is delivered to. Vanilla only writes
/// `trigger_for = controller`; `owner` selects the state's owner instead, and
/// anything else falls back to the controller like the original does.
pub(crate) fn state_event_recipient(w: &World, v: &crate::pdx::ScriptValue, state: usize) -> u16 {
    if state >= w.st.states.len() {
        return NONE;
    }
    match v.as_block().and_then(|b| b.get_str("trigger_for")) {
        Some("owner") => w.state_owner.get(state).map_or(NONE, |c| c.raw()),
        _ => crate::sim::world_map_state::state_holder(w, state),
    }
}

pub(crate) fn tick_missions(w: &mut World) {
    refresh_mission_activation(w);
    let st = w.st.clone();
    if st.decision_data.missions.is_empty() {
        return;
    }
    let mut active_scratch: Vec<u16> = Vec::new();
    for c in 0..st.n_countries {
        let Some(active_list) = w.statecraft.missions.active_missions.get(c).filter(|v| !v.is_empty()) else {
            continue;
        };
        active_scratch.clear();
        active_scratch.extend(active_list.iter().map(|m| m.mission_idx));
        for &mission_idx in &active_scratch {
            let Some(pos) = w.statecraft.missions.active_missions.get(c).and_then(|v| v.iter().position(|m| m.mission_idx == mission_idx))
            else {
                continue;
            };
            let Some(def) = st.decision_data.missions.get(mission_idx as usize) else { continue };
            let cancel = def
                .cancel_trigger
                .as_ref()
                .is_some_and(|s| crate::script::conditions::trigger(w, s, aoww_types::cast::to_u16(c)) == Some(true))
                || (def.cancel_if_not_visible
                    && def
                        .visible
                        .as_ref()
                        .is_some_and(|s| crate::script::conditions::trigger(w, s, aoww_types::cast::to_u16(c)) == Some(false)));
            let complete = !cancel
                && !def.selectable
                && def
                    .available
                    .as_ref()
                    .is_none_or(|s| crate::script::conditions::trigger(w, s, aoww_types::cast::to_u16(c)) == Some(true));
            let Some(left) = w.statecraft.missions.active_missions.get(c).and_then(|v| v.get(pos)).map(|m| m.days_left.saturating_sub(1))
            else {
                continue;
            };
            if !cancel && !complete && left > 0 {
                if let Some(m) = w.statecraft.missions.active_missions.get_mut(c).and_then(|v| v.get_mut(pos)) {
                    m.days_left = left;
                }
                continue;
            }
            if complete {
                execute_mission_completion(w, CountryId(aoww_types::cast::to_u16(c)), mission_idx, pos);
            } else {
                if let Some(v) = w.statecraft.missions.active_missions.get_mut(c) {
                    v.remove(pos);
                }
                let effect = if cancel { &def.cancel_effect } else { &def.timeout_effect };
                if let Some(e) = effect {
                    let prev_from = w.event_queue.script_from;
                    w.event_queue.script_from = NONE;
                    crate::script::effect_dispatch::run_effects(w, e, aoww_types::cast::to_u16(c));
                    w.event_queue.script_from = prev_from;
                }
            }
        }
    }
}
