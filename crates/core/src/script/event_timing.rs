//! Script event delays and the v165 absolute-hour delivery queue.
use super::{NONE, Scope, Script, ScriptValue, World, audit_count, event_sources, report_reward_failure, variables};
use crate::script::event_dispatch::deliver_script_events;
use crate::script::event_dispatch::event_from_valid;
use crate::script::event_dispatch::state_event_from;
use crate::script::event_sources::pop_event_source;
use crate::script::event_sources::record_event_source;
use crate::script::variables::world::script_number;
use crate::sim::CountryId;

fn sample(seed: u64, channel: u64, bound: u64) -> u64 {
    if bound == 0 {
        return 0;
    }
    aoww_types::rng::below(aoww_types::rng::Stream::EventDelay, &[seed, channel], bound)
}

/// Schedule an event whose FROM is a country (or NONE): the entry point the
/// simulation uses, so `Scope` stays private to this module.
pub(crate) fn schedule_country_event(w: &mut World, v: &ScriptValue, from: u16, country: CountryId) -> bool {
    schedule_script_event(w, v, from, Scope::Country(country.raw()), country)
}

/// Schedule a `state_event`: FROM is the state, packed by `state_event_from`.
pub(crate) fn schedule_state_event(w: &mut World, v: &ScriptValue, state: usize, country: CountryId) -> bool {
    match state_event_from(w, state) {
        Some(from) => schedule_script_event(w, v, from, Scope::State(state), country),
        None => false,
    }
}

pub(super) fn schedule_script_event(w: &mut World, v: &ScriptValue, root: u16, scope: Scope, country: CountryId) -> bool {
    // root is FROM: a country, NONE, or a state packed by `state_event_from`.
    if country.index() >= w.st.n_countries || !event_from_valid(w, root) {
        return false;
    }
    let empty = Script::default();
    let (id, block) = match v {
        ScriptValue::Scalar(id) | ScriptValue::OriginalScalar(id) => (id.as_str(), &empty),
        ScriptValue::Block(b) => {
            // `trigger_for` only selects a state event's recipient; it is not a delay.
            if b.items.iter().any(|i| {
                !matches!(
                    i.key.as_deref(),
                    Some("id" | "hours" | "days" | "months" | "random_hours" | "random_days" | "random" | "tooltip" | "trigger_for")
                )
            }) {
                return false;
            }
            let Some(id) = b.get_str("id") else {
                return false;
            };
            (id, b)
        }
    };
    // 原版 id 比對不分大小寫（docs/data.md#data-audit-tools-事件引用歸因）。
    let Some(event) = w.st.events.index_of(id) else {
        return false;
    };
    let number = |key: &str| -> Option<f64> {
        match block.get(key) {
            None => Some(0.0),
            Some(value) => script_number(w, value, root, scope).filter(|v| v.is_finite() && *v >= 0.0),
        }
    };
    let Some(hours) = number("hours") else {
        return false;
    };
    let Some(days) = number("days") else {
        return false;
    };
    let Some(months) = number("months") else {
        return false;
    };
    let Some(random_days) = number("random_days") else {
        return false;
    };
    // The legacy random field is an alias, not an additional independent delay.
    if block.get("random").is_some() && block.get("random_hours").is_some() {
        return false;
    }
    let Some(random_hours) = number(if block.get("random").is_some() { "random" } else { "random_hours" }) else {
        return false;
    };
    let fixed = hours + days * 24.0 + months * 720.0;
    let rd = random_days * 24.0;
    let now = w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24);
    let maximum_hour = u32::MAX as u64 * 24 + 23;
    let limit = maximum_hour.saturating_sub(now) as f64;
    if !fixed.is_finite() || !rd.is_finite() || fixed > limit || rd > limit || random_hours > limit || limit < 0.0 {
        return false;
    }
    let randomised = rd >= 1.0 || random_hours >= 1.0;
    let sequence = if randomised {
        let Some(next) = w.event_queue.event_schedule_sequence.checked_add(1) else {
            return false;
        };
        next
    } else {
        w.event_queue.event_schedule_sequence
    };
    let seed = sequence ^ ((w.day as u64) << 32) ^ ((country.raw() as u64) << 16) ^ event as u64 ^ ((root as u64) << 48);
    let delay = fixed
        + sample(seed, 1, aoww_types::cast::f64_to_u64(random_hours.floor())) as f64
        + sample(seed, 2, aoww_types::cast::f64_to_u64(rd.floor())) as f64;
    if delay > limit {
        return false;
    }
    // The hourly simulator has integer boundaries. Fractional hours round
    // upward so an event never arrives before its declared delay.
    let Some(due) = now.checked_add(aoww_types::cast::f64_to_u64(delay.ceil())).filter(|&h| h <= maximum_hour) else {
        return false;
    };
    // Insert after equal deadlines, keeping both delivery and source order stable.
    let at = w.event_queue.pending_hourly_events.partition_point(|p| p.0 <= due);
    for source in &mut w.event_queue.event_sources {
        if source.queue == event_sources::HOURLY && source.index as usize >= at {
            source.index += 1;
        }
    }
    record_event_source(w, event_sources::HOURLY, CountryId(NONE), at, crate::script::current_from_from_state(w));
    w.event_queue.pending_hourly_events.insert(at, (due, event, country.raw(), root));
    w.event_queue.event_schedule_sequence = sequence;
    true
}

pub(crate) fn has_due_script_event(w: &World, hour: u64) -> bool {
    w.event_queue.pending_hourly_events.first().is_some_and(|e| e.0 <= hour)
}

pub(crate) fn next_script_event_deadline(w: &World, after: u64) -> Option<u64> {
    w.event_queue.pending_hourly_events.iter().find(|e| e.0 > after).map(|e| e.0)
}

pub(crate) fn fire_hourly_events(w: &mut World, hour: u64) {
    let Some(_evaluation) = variables::Evaluation::enter(w) else {
        audit_count("event_recursion_limit", "country_event");
        return;
    };
    let previous = w.event_queue.script_military_hour;
    w.event_queue.script_military_hour = Some(hour);
    while has_due_script_event(w, hour) {
        if !variables::take_loop_iteration() {
            // A zero-delay cycle cannot trap the hourly simulator. Reject
            // the remaining immediate chain, with an explicit diagnostic;
            // future deadlines remain intact.
            let count = w.event_queue.pending_hourly_events.partition_point(|e| e.0 <= hour);
            for _ in 0..count {
                pop_event_source(w, event_sources::HOURLY, CountryId(NONE), 0);
            }
            w.event_queue.pending_hourly_events.drain(..count);
            report_reward_failure("country_event: hourly delivery iteration limit");
            break;
        }
        let (h, e, c, from) = w.event_queue.pending_hourly_events.remove(0);
        let state = pop_event_source(w, event_sources::HOURLY, CountryId(NONE), 0);
        deliver_script_events(w, vec![(aoww_types::cast::to_u32(h / 24), e, c, from, state)]);
    }
    w.event_queue.script_military_hour = previous;
}

pub(crate) fn state_hourly_events(world: &mut World, b: &mut crate::save::Bin) {
    b.vec(&mut world.event_queue.pending_hourly_events);
    let maximum_hour = u32::MAX as u64 * 24 + 23;
    if world.event_queue.pending_hourly_events.windows(2).any(|w| matches!(w, [a, b] if a.0 > b.0))
        || world.event_queue.pending_hourly_events.iter().any(|&(h, e, c, from)| {
            h > maximum_hour
                || e as usize >= world.st.events.events.len()
                || c as usize >= world.st.n_countries
                || (from != NONE && from as usize >= world.st.n_countries && crate::sim::event_from_state(from).is_none())
        })
    {
        b.fail("invalid hourly script event state");
    }
}
