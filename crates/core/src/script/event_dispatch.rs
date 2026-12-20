use super::{
    NONE, OnActionStateContext, Scope, ScopeTrail, Script, ScriptValue, World, event_sources, random_event_roll, variables, weighted_option,
};
use crate::script::conditions::condition;
use crate::script::event_sources::pop_event_source;
use crate::script::event_sources::queue_daily_script_event;
use crate::script::event_sources::record_event_source;
use crate::script::event_timing::fire_hourly_events;
use crate::script::event_timing::schedule_country_event;
use crate::sim::CountryId;
use crate::sim::world_decisions::fire_on_action_resolved;

struct PeriodicOnActionsCache {
    st: std::sync::Weak<crate::sim::Static>,
    has_daily: bool,
    has_weekly: bool,
    has_monthly: bool,
    has_any_daily_tag: bool,
    has_any_weekly_tag: bool,
    has_any_monthly_tag: bool,
    country_tags: Vec<[Option<String>; 3]>,
}

impl PeriodicOnActionsCache {
    fn build(st: &std::sync::Arc<crate::sim::Static>) -> Self {
        let actions = &st.on_actions.actions;
        let has_daily = actions.contains_key("on_daily");
        let has_weekly = actions.contains_key("on_weekly");
        let has_monthly = actions.contains_key("on_monthly");
        let mut has_any_daily_tag = false;
        let mut has_any_weekly_tag = false;
        let mut has_any_monthly_tag = false;
        let mut buf = String::new();
        let mut country_tags = Vec::with_capacity(st.n_countries);
        for tag in st.tags.iter().take(st.n_countries) {
            crate::script::event_dispatch::format_periodic_tag_action(&mut buf, "on_daily_", tag);
            let daily = actions.contains_key(&buf).then(|| {
                has_any_daily_tag = true;
                buf.clone()
            });
            crate::script::event_dispatch::format_periodic_tag_action(&mut buf, "on_weekly_", tag);
            let weekly = actions.contains_key(&buf).then(|| {
                has_any_weekly_tag = true;
                buf.clone()
            });
            crate::script::event_dispatch::format_periodic_tag_action(&mut buf, "on_monthly_", tag);
            let monthly = actions.contains_key(&buf).then(|| {
                has_any_monthly_tag = true;
                buf.clone()
            });
            country_tags.push([daily, weekly, monthly]);
        }
        Self {
            st: std::sync::Arc::downgrade(st),
            has_daily,
            has_weekly,
            has_monthly,
            has_any_daily_tag,
            has_any_weekly_tag,
            has_any_monthly_tag,
            country_tags,
        }
    }
}

struct RandomEventsCache {
    st: std::sync::Weak<crate::sim::Static>,
    untagged: Vec<u32>,
    by_country: Vec<Vec<u32>>,
}

impl RandomEventsCache {
    fn build(st: &std::sync::Arc<crate::sim::Static>) -> Self {
        let tag_to_country: std::collections::HashMap<&str, usize> = st.tags.iter().enumerate().map(|(c, tag)| (tag.as_str(), c)).collect();
        let mut untagged = Vec::new();
        let mut by_country = vec![Vec::new(); st.n_countries];
        for &e in &st.events.random {
            match st.events.events.get(e as usize).and_then(|ev| ev.random_tag.as_deref()) {
                Some(tag) => {
                    if let Some(&c) = tag_to_country.get(tag)
                        && let Some(bucket) = by_country.get_mut(c)
                    {
                        bucket.push(e);
                    }
                }
                None => untagged.push(e),
            }
        }
        Self { st: std::sync::Arc::downgrade(st), untagged, by_country }
    }
}

thread_local! {
    static PERIODIC_ON_ACTIONS_CACHE: std::cell::RefCell<Option<std::rc::Rc<PeriodicOnActionsCache>>> =
        const { std::cell::RefCell::new(None) };
    static RANDOM_EVENTS_CACHE: std::cell::RefCell<Option<std::rc::Rc<RandomEventsCache>>> =
        const { std::cell::RefCell::new(None) };
}

fn periodic_on_actions_cache(st: &std::sync::Arc<crate::sim::Static>) -> std::rc::Rc<PeriodicOnActionsCache> {
    if crate::cache_mode::bypassed() {
        return std::rc::Rc::new(PeriodicOnActionsCache::build(st));
    }
    PERIODIC_ON_ACTIONS_CACHE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(cached) = slot.as_ref()
            && cached.st.strong_count() > 0
            && std::ptr::eq(cached.st.as_ptr(), std::sync::Arc::as_ptr(st))
        {
            return std::rc::Rc::clone(cached);
        }
        let built = std::rc::Rc::new(PeriodicOnActionsCache::build(st));
        *slot = Some(std::rc::Rc::clone(&built));
        built
    })
}

fn random_events_cache(st: &std::sync::Arc<crate::sim::Static>) -> std::rc::Rc<RandomEventsCache> {
    if crate::cache_mode::bypassed() {
        return std::rc::Rc::new(RandomEventsCache::build(st));
    }
    RANDOM_EVENTS_CACHE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(cached) = slot.as_ref()
            && cached.st.strong_count() > 0
            && std::ptr::eq(cached.st.as_ptr(), std::sync::Arc::as_ptr(st))
        {
            return std::rc::Rc::clone(cached);
        }
        let built = std::rc::Rc::new(RandomEventsCache::build(st));
        *slot = Some(std::rc::Rc::clone(&built));
        built
    })
}

/// The game's periodic pulses (wiki: On actions). `on_daily[_TAG]` runs
/// every day, `on_weekly[_TAG]` on the beginning of the day when the day
/// count divides by 7, `on_monthly[_TAG]` each month — the wiki gives no
/// monthly anchor, so the first day of the month is our documented
/// approximation. Each fires for every alive country in index order, with
/// ROOT and FROM set to that country.
fn format_periodic_tag_action(buf: &mut String, prefix: &str, tag: &str) {
    buf.clear();
    buf.push_str(prefix);
    for ch in tag.chars() {
        buf.push(ch.to_ascii_lowercase());
    }
}

/// An `ai_chance` / `ai_will_do` block: `base` or `factor`, then every
/// `modifier` whose conditions hold adds (`add`) or multiplies (`factor`).
/// Modifiers with conditions the interpreter cannot decide are left out.
pub fn weight(world: &World, s: &Script, c: u16) -> f64 {
    let mut w = s.get("base").or(s.get("factor")).and_then(|v| v.as_f64()).unwrap_or(1.0);
    for m in s.items.iter().filter(|i| i.key.as_deref() == Some("modifier")).filter_map(|i| i.value.as_block()) {
        let cond = Script { items: m.items.iter().filter(|x| !matches!(x.key.as_deref(), Some("add" | "factor"))).cloned().collect() };
        if crate::script::conditions::trigger(world, &cond, c) == Some(true) {
            if let Some(a) = m.get("add").and_then(|v| v.as_f64()) {
                w += a;
            }
            if let Some(f) = m.get("factor").and_then(|v| v.as_f64()) {
                w *= f;
            }
        }
    }
    w
}

/// Options visible for an event in its original FROM scope.
pub(crate) fn event_choices(w: &mut World, e: u32, c: u16, from: u16) -> Vec<u16> {
    let ev = w.st.events.clone();
    let Some(event) = ev.events.get(e as usize) else { return Vec::new() };
    let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
    (w.event_queue.script_from, w.event_queue.script_from_state) = event_from_binding(w, from);
    let choices = event
        .options
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            o.trigger
                .as_ref()
                .is_none_or(|t| crate::script::conditions::trigger(w, t, c) == Some(true))
                .then_some(aoww_types::cast::to_u16(i))
        })
        .collect();
    (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
    choices
}

/// The on_action `random_events = { weight = id ... }` form (wiki: On
/// actions): exactly one entry wins per firing, by weight, and the vanilla
/// `17000 = 0` idiom reserves a chance that nothing fires. The pick uses
pub(crate) fn fire_weighted_random_events_entries(world: &mut World, action: &str, entries: &[(u32, String)], root: u16, from: u16) {
    if entries.is_empty() {
        return;
    }
    let total: u64 = entries.iter().map(|(w, _)| *w as u64).sum();
    if total == 0 {
        return;
    }
    // Keyed by the on_action's name; four keys keep it apart from the three-key event rolls.
    let keys = [u64::from(world.day), aoww_types::rng::str_key(action), u64::from(root), 0];
    let roll = aoww_types::rng::below(aoww_types::rng::Stream::ScriptEvent, &keys, total);
    let mut acc = 0u64;
    for (weight, id) in entries {
        acc += *weight as u64;
        if roll < acc {
            if !id.is_empty() && id != "0" {
                let value = crate::pdx::ScriptValue::Scalar(id.clone());
                schedule_country_event(world, &value, from, CountryId(root));
            }
            return;
        }
    }
}

pub(crate) fn fire_periodic_on_actions(w: &mut World) {
    let weekly = w.day.is_multiple_of(7);
    let monthly = crate::sim::world_day::date(w).2 == 1;
    let cache = periodic_on_actions_cache(&w.st);
    let any_daily = cache.has_daily || cache.has_any_daily_tag;
    let any_weekly = weekly && (cache.has_weekly || cache.has_any_weekly_tag);
    let any_monthly = monthly && (cache.has_monthly || cache.has_any_monthly_tag);
    if !any_daily && !any_weekly && !any_monthly {
        return;
    }
    let profiling = crate::sim::hot_profile::runtime_enabled();
    let _state_scope = OnActionStateContext::enter(w, None);
    let st = w.st.clone();
    let daily_def = cache.has_daily.then(|| st.on_actions.get_lower("on_daily")).flatten();
    let weekly_def = (weekly && cache.has_weekly).then(|| st.on_actions.get_lower("on_weekly")).flatten();
    let monthly_def = (monthly && cache.has_monthly).then(|| st.on_actions.get_lower("on_monthly")).flatten();
    for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if !w.alive.get(c as usize).copied().unwrap_or(false) {
            continue;
        }
        if let Some(def) = daily_def {
            fire_on_action_resolved(w, &st, "on_daily", def, c, c, profiling);
        }
        let country_tags = cache.country_tags.get(c as usize);
        if let Some(action) = country_tags.and_then(|t| t[0].as_deref())
            && let Some(def) = st.on_actions.get_lower(action)
        {
            fire_on_action_resolved(w, &st, action, def, c, c, profiling);
        }
        if weekly {
            if let Some(def) = weekly_def {
                fire_on_action_resolved(w, &st, "on_weekly", def, c, c, profiling);
            }
            if let Some(action) = country_tags.and_then(|t| t[1].as_deref())
                && let Some(def) = st.on_actions.get_lower(action)
            {
                fire_on_action_resolved(w, &st, action, def, c, c, profiling);
            }
        }
        if monthly {
            if let Some(def) = monthly_def {
                fire_on_action_resolved(w, &st, "on_monthly", def, c, c, profiling);
            }
            if let Some(action) = country_tags.and_then(|t| t[2].as_deref())
                && let Some(def) = st.on_actions.get_lower(action)
            {
                fire_on_action_resolved(w, &st, action, def, c, c, profiling);
            }
        }
    }
}

/// The game's country event tick is staggered across countries. MTTH is
/// converted to a chance for one tick, with a stable roll per day/event.
pub(crate) fn roll_random_events(w: &mut World) {
    let interval = w.st.defines.event_process_offset.max(1);
    let countries: Vec<u16> = (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter(|&c| w.alive.get(c as usize).copied().unwrap_or(false) && w.day % interval == c as u32 % interval)
        .collect();
    if countries.is_empty() || w.st.events.random.is_empty() {
        return;
    }
    let events = w.st.events.clone();
    let cache = random_events_cache(&w.st);
    let mut pending_any = std::collections::HashSet::new();
    let mut pending_by_country = std::collections::HashSet::new();
    if !w.event_queue.pending_events.is_empty() {
        pending_any.reserve(w.event_queue.pending_events.len());
        pending_by_country.reserve(w.event_queue.pending_events.len());
        for &(_, pending, country, _) in &w.event_queue.pending_events {
            pending_any.insert(pending);
            pending_by_country.insert((pending, country));
        }
    }
    let mut hourly_any = std::collections::HashSet::new();
    let mut hourly_by_country = std::collections::HashSet::new();
    if !w.event_queue.pending_hourly_events.is_empty() {
        hourly_any.reserve(w.event_queue.pending_hourly_events.len());
        hourly_by_country.reserve(w.event_queue.pending_hourly_events.len());
        for &(_, pending, country, _) in &w.event_queue.pending_hourly_events {
            hourly_any.insert(pending);
            hourly_by_country.insert((pending, country));
        }
    }
    let world: &World = w;
    let defs: &crate::events::EventData = &events;
    let untagged = &cache.untagged;
    let by_country = &cache.by_country;
    let pending_any = &pending_any;
    let pending_by_country = &pending_by_country;
    let hourly_any = &hourly_any;
    let hourly_by_country = &hourly_by_country;
    let mut due: Vec<(u16, u32)> = countries
        .iter()
        .flat_map(|&c| {
            untagged
                .iter()
                .copied()
                .chain(by_country.get(c as usize).into_iter().flatten().copied())
                .filter(move |&e| {
                    let Some(def) = defs.events.get(e as usize) else {
                        return false;
                    };
                    let Some(trigger) = def.trigger.as_ref() else {
                        return false;
                    };
                    if def.fire_only_once && world.script_vars.flags.first().is_some_and(|f| f.contains(&def.once_marker)) {
                        return false;
                    }
                    if !pending_any.is_empty() && if def.news { pending_any.contains(&e) } else { pending_by_country.contains(&(e, c)) } {
                        return false;
                    }
                    if !hourly_any.is_empty()
                        && if def.news || def.fire_only_once { hourly_any.contains(&e) } else { hourly_by_country.contains(&(e, c)) }
                    {
                        return false;
                    }
                    if crate::script::conditions::trigger(world, trigger, c) != Some(true) {
                        return false;
                    }
                    let days = match &def.mtth {
                        Some(m) => match mtth_days(world, m, c) {
                            Some(d) => d,
                            None => return false,
                        },
                        None => 1.0,
                    };
                    let chance = if days <= 0.0 { 1.0 } else { -(-(interval as f64) / days).exp_m1() };
                    random_event_roll(world.day, e, CountryId(c)) < chance
                })
                .map(move |e| (c, e))
        })
        .collect();
    // Rayon may partition the work differently by thread count. Apply
    // effects in this stable order, and permit only one random news copy.
    due.sort_unstable();
    for (c, e) in due {
        if events.events.get(e as usize).is_some_and(|ev| ev.news)
            && w.event_queue.pending_events.iter().any(|&(_, pending, _, _)| pending == e)
        {
            continue;
        }
        queue_daily_script_event(w, e, CountryId(c), NONE);
    }
}

/// Evaluates the trigger conditions inside a `modifier = { ... }` block
/// in-place, skipping `factor` and `add` without cloning into a temporary `Script`.
pub(crate) fn eval_modifier_triggers(w: &World, modifier: &Script, root: u16) -> Option<bool> {
    if modifier.items.iter().any(|i| {
        i.key
            .as_deref()
            .is_some_and(|k| k.eq_ignore_ascii_case("if") || k.eq_ignore_ascii_case("else_if") || k.eq_ignore_ascii_case("else"))
    }) {
        let conditions =
            Script { items: modifier.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("factor" | "add"))).cloned().collect() };
        return crate::script::conditions::trigger(w, &conditions, root);
    }
    let _evaluation = variables::Evaluation::enter(w)?;
    let scope = Scope::Country(root);
    let _scope = ScopeTrail::enter(scope);
    let mut unknown = false;
    for i in &modifier.items {
        if matches!(i.key.as_deref(), Some("factor" | "add")) {
            continue;
        }
        let key = i.key.as_deref().unwrap_or("");
        match condition(w, key, i.op, &i.value, root, scope) {
            Some(false) => return Some(false),
            None => unknown = true,
            Some(true) => {}
        }
    }
    if unknown { None } else { Some(true) }
}

/// Mean days until firing, including script modifiers whose conditions are
/// known true. Unknown conditions do not modify the mean.
pub(super) fn mtth_days(w: &World, script: &Script, c: u16) -> Option<f64> {
    if ["days", "months", "years"].iter().all(|key| script.get(key).is_none()) {
        return None;
    }
    let number = |key: &str| script.get(key).and_then(ScriptValue::as_f64).unwrap_or(0.0);
    let mut days = number("days") + number("months") * 30.0 + number("years") * 365.0;
    if !days.is_finite() || days < 0.0 {
        return None;
    }
    for modifier in script.items.iter().filter(|i| i.key.as_deref() == Some("modifier")).filter_map(|i| i.value.as_block()) {
        if eval_modifier_triggers(w, modifier, c) == Some(true) {
            if let Some(factor) = modifier.get("factor").and_then(ScriptValue::as_f64) {
                days *= factor;
            }
            if let Some(add) = modifier.get("add").and_then(ScriptValue::as_f64) {
                days += add;
            }
        }
    }
    (days.is_finite() && days >= 0.0).then_some(days)
}

/// Daily: fires the events that are due, in the order they were sent.
/// The AI answers at once; the player's wait for `CountryCommand::EventChoice`.
pub(crate) fn fire_events(w: &mut World) {
    let day = w.day;
    let pending = std::mem::take(&mut w.event_queue.pending_events);
    let sources: Vec<_> = (0..pending.len()).map(|_| pop_event_source(w, event_sources::DAILY, CountryId(NONE), 0)).collect();
    let mut due = Vec::new();
    for ((d, e, c, from), state) in pending.into_iter().zip(sources) {
        if d <= day {
            due.push((d, e, c, from, state));
        } else {
            record_event_source(w, event_sources::DAILY, CountryId(NONE), w.event_queue.pending_events.len(), state);
            w.event_queue.pending_events.push((d, e, c, from));
        }
    }
    deliver_script_events(w, due);
    fire_hourly_events(w, w.day as u64 * 24);
}

pub(crate) fn deliver_script_events(w: &mut World, due: Vec<(u32, u32, u16, u16, Option<usize>)>) {
    for (_, e, c, from, state) in due {
        let _state_scope = OnActionStateContext::enter(w, state);
        if !w.alive.get(c as usize).copied().unwrap_or(false) {
            continue;
        }
        let ev = w.st.events.clone();
        let Some(def) = ev.events.get(e as usize) else {
            continue;
        };
        let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
        (w.event_queue.script_from, w.event_queue.script_from_state) = event_from_binding(w, from);
        // Script-fired events recheck their trigger at delivery, including
        // the original FROM. A rejected event must not consume its once flag.
        let eligible = def.trigger.as_ref().is_none_or(|s| crate::script::conditions::trigger(w, s, c) == Some(true));
        (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
        if !eligible {
            continue;
        }
        if def.fire_only_once {
            // The native once flag belongs to the event, across recipients.
            // A country-local marker would allow the same once-only event
            // to run once in every country.
            if let Some(flags) = w.script_vars.flags.first_mut() {
                if flags.contains(&def.once_marker) {
                    continue;
                }
                flags.insert(def.once_marker.clone());
            }
        }
        let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
        (w.event_queue.script_from, w.event_queue.script_from_state) = event_from_binding(w, from);
        if let Some(imm) = &def.immediate {
            crate::script::effect_dispatch::run_effects(w, imm, c);
        }
        (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
        if w.focus.manual.get(c as usize).copied().unwrap_or(false)
            && !def.hidden
            && !crate::script::event_dispatch::event_choices(w, e, c, from).is_empty()
        {
            let idx = w.event_queue.player_events.get(c as usize).map_or(0, std::collections::VecDeque::len);
            record_event_source(w, event_sources::PLAYER, CountryId(c), idx, state);
            if let Some(queue) = w.event_queue.player_events.get_mut(c as usize) {
                queue.push_back((e, from));
            }
        } else {
            if let Some(option) = ai_option(w, e, c, from) {
                choose_option(w, e, c, from, option);
            }
        }
    }
}

/// Pick among the shown options using their script weights. The roll is
/// derived from event identity and day, so saves and thread counts agree.
pub(super) fn ai_option(world: &mut World, e: u32, c: u16, from: u16) -> Option<usize> {
    let ev = world.st.events.clone();
    let event = ev.events.get(e as usize)?;
    let previous = (world.event_queue.script_from, world.event_queue.script_from_state);
    (world.event_queue.script_from, world.event_queue.script_from_state) = event_from_binding(world, from);
    let mut options = Vec::new();
    for (i, o) in event.options.iter().enumerate() {
        if o.trigger.as_ref().is_some_and(|t| crate::script::conditions::trigger(world, t, c) != Some(true)) {
            continue;
        }
        let w = o.ai_chance.as_ref().map_or(1.0, |a| crate::script::event_dispatch::weight(world, a, c));
        options.push((i, if w.is_finite() { w.max(0.0) } else { 0.0 }));
    }
    (world.event_queue.script_from, world.event_queue.script_from_state) = previous;
    let keys = [u64::from(world.day), u64::from(c), u64::from(e), u64::from(from)];
    let roll = aoww_types::rng::unit(aoww_types::rng::Stream::EventAiOption, &keys);
    weighted_option(&options, roll)
}

/// Runs option `option` of event `e` for country `c`.
pub(crate) fn choose_option(w: &mut World, e: u32, c: u16, from: u16, option: usize) {
    let ev = w.st.events.clone();
    let Some(event) = ev.events.get(e as usize) else { return };
    let Some(o) = event.options.get(option) else { return };
    let previous = (w.event_queue.script_from, w.event_queue.script_from_state);
    (w.event_queue.script_from, w.event_queue.script_from_state) = event_from_binding(w, from);
    crate::script::effect_dispatch::run_effects(w, &o.effects, c);
    if let Some(after) = &event.after {
        crate::script::effect_dispatch::run_effects(w, after, c);
    }
    (w.event_queue.script_from, w.event_queue.script_from_state) = previous;
    w.event_queue.events.push(crate::country_ai::Event::EventAnswered {
        country: c,
        event: e,
        option: aoww_types::cast::to_u16(option),
        day: w.day,
    });
}

/// Event FROM uses the upper bit for a state scope; NONE keeps its meaning
/// and country identities are unchanged. State identity is
/// preserved while queued, shown to a player, and answered after a save/load.
pub(crate) fn state_event_from(w: &World, state: usize) -> Option<u16> {
    (state < w.st.states.len() && state < 0x7fff).then_some(0x8000 | aoww_types::cast::to_u16(state))
}

pub(crate) fn event_from_binding(w: &World, from: u16) -> (u16, usize) {
    match crate::sim::event_from_state(from) {
        Some(state) if state < w.st.states.len() => (NONE, state),
        _ => (from, usize::MAX),
    }
}

pub(crate) fn event_from_valid(w: &World, from: u16) -> bool {
    from == NONE
        || match crate::sim::event_from_state(from) {
            Some(state) => state < w.st.states.len(),
            None => (from as usize) < w.st.n_countries,
        }
}

#[cfg(feature = "test-support")]
pub struct PeriodicOnActionsCacheSnapshot {
    pub has_daily: bool,
    pub has_weekly: bool,
    pub has_monthly: bool,
    pub has_any_daily_tag: bool,
    pub has_any_weekly_tag: bool,
    pub has_any_monthly_tag: bool,
    pub country_tags: Vec<[Option<String>; 3]>,
}
#[cfg(feature = "test-support")]
pub fn periodic_on_actions_cache_snapshot(st: &std::sync::Arc<crate::sim::Static>) -> PeriodicOnActionsCacheSnapshot {
    let cache = periodic_on_actions_cache(st);
    PeriodicOnActionsCacheSnapshot {
        has_daily: cache.has_daily,
        has_weekly: cache.has_weekly,
        has_monthly: cache.has_monthly,
        has_any_daily_tag: cache.has_any_daily_tag,
        has_any_weekly_tag: cache.has_any_weekly_tag,
        has_any_monthly_tag: cache.has_any_monthly_tag,
        country_tags: cache.country_tags.clone(),
    }
}

#[cfg(feature = "test-support")]
pub struct RandomEventsCacheSnapshot {
    pub untagged: Vec<u32>,
    pub by_country: Vec<Vec<u32>>,
}
#[cfg(feature = "test-support")]
pub fn random_events_cache_snapshot(st: &std::sync::Arc<crate::sim::Static>) -> RandomEventsCacheSnapshot {
    let cache = random_events_cache(st);
    RandomEventsCacheSnapshot { untagged: cache.untagged.clone(), by_country: cache.by_country.clone() }
}
