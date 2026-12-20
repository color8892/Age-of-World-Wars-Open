//! Sparse second-FROM state identities attached to queue positions, including duplicates.
use super::{NONE, OnActionStateContext, World};
use crate::sim::CountryId;
pub(crate) const DAILY: u8 = 0;
pub(crate) const HOURLY: u8 = 1;
pub(crate) const PLAYER: u8 = 2;

pub(crate) use aoww_world::state::event_sources::EventSource;
pub fn player_event_choices(w: &mut World, event: u32, country: CountryId, from: u16) -> Vec<u16> {
    let state = w
        .event_queue
        .player_events
        .get(country.index())
        .and_then(|q| q.front())
        .filter(|&&entry| entry == (event, from))
        .and_then(|_| player_event_source(w, country));
    let _scope = OnActionStateContext::enter(w, state);
    crate::script::event_dispatch::event_choices(w, event, country.raw(), from)
}

pub(crate) fn record_event_source(w: &mut World, queue: u8, country: CountryId, index: usize, state: Option<usize>) {
    let Some(state) = state else { return };
    let entry =
        EventSource { queue, country: country.raw(), index: aoww_types::cast::to_u32(index), state: aoww_types::cast::to_u32(state) };
    let at = w.event_queue.event_sources.partition_point(|e| e.key() < entry.key());
    w.event_queue.event_sources.insert(at, entry);
}

pub(crate) fn pop_event_source(w: &mut World, queue: u8, country: CountryId, index: usize) -> Option<usize> {
    let mut state = None;
    w.event_queue.event_sources.retain_mut(|e| {
        if e.queue != queue || e.country != country {
            return true;
        }
        if e.index as usize == index {
            state = Some(e.state as usize);
            return false;
        }
        if e.index as usize > index {
            e.index -= 1;
        }
        true
    });
    state
}

pub(crate) fn queue_daily_script_event(w: &mut World, event: u32, country: CountryId, from: u16) {
    record_event_source(w, DAILY, CountryId(NONE), w.event_queue.pending_events.len(), crate::script::current_from_from_state(w));
    w.event_queue.pending_events.push((w.day, event, country.raw(), from));
}

pub(crate) fn player_event_source(w: &World, country: CountryId) -> Option<usize> {
    w.event_queue.event_sources.iter().find(|e| e.key() == (PLAYER, country.raw(), 0)).map(|e| e.state as usize)
}

/// Called before country reset removes or clears queue entries.
pub(crate) fn reset_script_event_sources(w: &mut World, country: CountryId) {
    let hourly: Vec<_> = w
        .event_queue
        .pending_hourly_events
        .iter()
        .enumerate()
        .filter_map(|(i, &(_, _, c, from))| (c == country || from == country).then_some(i))
        .collect();
    for i in hourly.into_iter().rev() {
        pop_event_source(w, HOURLY, CountryId(NONE), i);
    }
    let daily: Vec<_> = w
        .event_queue
        .pending_events
        .iter()
        .enumerate()
        .filter_map(|(i, &(_, _, c, from))| (c == country || from == country).then_some(i))
        .collect();
    for i in daily.into_iter().rev() {
        pop_event_source(w, DAILY, CountryId(NONE), i);
    }
    for c in 0..w.st.n_countries {
        let Some(events) = w.event_queue.player_events.get(c) else {
            continue;
        };
        let removed: Vec<_> =
            events.iter().enumerate().filter_map(|(i, &(_, from))| (c == country.index() || from == country).then_some(i)).collect();
        for i in removed.into_iter().rev() {
            pop_event_source(w, PLAYER, CountryId(aoww_types::cast::to_u16(c)), i);
        }
    }
}

pub(crate) fn state_event_sources(w: &mut World, b: &mut crate::save::Bin) {
    b.vec(&mut w.event_queue.event_sources);
    let valid = w.event_queue.event_sources.windows(2).all(|p| matches!(p, [a, b] if a.key() < b.key()))
        && w.event_queue.event_sources.iter().all(|e| {
            let len = match (e.queue, e.country) {
                (DAILY, NONE) => w.event_queue.pending_events.len(),
                (HOURLY, NONE) => w.event_queue.pending_hourly_events.len(),
                (PLAYER, c) if (c as usize) < w.st.n_countries => {
                    w.event_queue.player_events.get(c as usize).map_or(0, std::collections::VecDeque::len)
                }
                _ => return false,
            };
            (e.index as usize) < len && (e.state as usize) < w.st.states.len()
        });
    if !valid {
        b.fail("invalid event second FROM queue context");
    }
}
