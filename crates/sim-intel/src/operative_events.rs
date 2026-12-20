//! Stable operative actors and the independent v164 operative event queue.
use crate::IntelHost;
use crate::cryptology::agency_modifier;
use crate::intel_networks::forget_network_operative;
use crate::intel_preparation::finish_intel_preparation;
use crate::operative_lifecycle::{
    OperativeDeath, accrue_operative_experience, operative_nationalities, operative_progress, operative_progress_mut, operative_traits,
};
use crate::operative_missions::clear_operative_mission;
use crate::operative_recruitment::{operative_name, remove_operative};
use aoww_operatives::operative_recruitment_pool::OperativeGender;
use aoww_operatives::operative_recruitment_runtime::OperativeId;
use aoww_save::{Bin, Saveable};
use aoww_script::{Script, parse};
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
use aoww_world::types::{Agency, Operative, RunningOperation};
use aoww_world::{World, is_ally, state_holder};

pub use aoww_intel::events::{
    OperativeActorDeath, OperativeActorId, OperativeActorRecord, OperativeCountryGeneration, OperativeEventEnvelope, OperativeEventState,
    OperativeHookFrame, OperativeSlotLock,
};

#[cfg(any(test, feature = "test-support"))]
pub fn operative_event_test_capture(host: &dyn IntelHost, w: &mut World, owner: CountryId, slot: u8, captor: u16) -> bool {
    ensure_operative_actor(w, owner, slot).is_some_and(|actor| capture_operative_actor(host, w, actor, captor))
}
#[cfg(any(test, feature = "test-support"))]
pub fn operative_event_test_settle(host: &dyn IntelHost, w: &mut World, hour: u64) {
    tick_operative_event_deadlines(host, w, hour);
}

pub fn choose_operative_event_option(host: &dyn IntelHost, w: &mut World, recipient: u16, dispatch_id: u64, option: usize) -> bool {
    let Some(index) = w.intel.operative_event_state.player_events.iter().position(|e| e.recipient == recipient) else {
        return false;
    };
    let Some(envelope) = w.intel.operative_event_state.player_events.get(index).filter(|e| e.choice_id == dispatch_id).cloned() else {
        return false;
    };
    if !execute_operative_event_option(host, w, envelope, option) {
        return false;
    }
    w.intel.operative_event_state.player_events.remove(index);
    true
}

pub fn operative_actor(w: &World, id: OperativeActorId) -> Option<&OperativeActorRecord> {
    w.intel.operative_event_state.actors.iter().find(|a| a.id == id)
}

pub fn operative_actor_position(w: &World, id: OperativeActorId) -> Option<(u16, u8)> {
    let actor = operative_actor(w, id)?;
    let slot = actor.slot?;
    w.people
        .agency
        .get(actor.owner as usize)?
        .as_ref()?
        .operatives
        .iter()
        .any(|o| o.slot == slot && o.identity == actor.identity)
        .then_some((actor.owner, slot))
}

pub fn ensure_operative_actor(w: &mut World, owner: CountryId, slot: u8) -> Option<OperativeActorId> {
    let operative = w.people.agency.get(owner.index())?.as_ref()?.operatives.iter().find(|o| o.slot == slot)?.clone();
    if let Some(actor) =
        w.intel.operative_event_state.actors.iter().find(|a| a.owner == owner && a.slot == Some(slot) && a.identity == operative.identity)
    {
        return Some(actor.id);
    }
    if w.intel.operative_event_state.next_actor_id == u64::MAX {
        return None;
    }
    let id = OperativeActorId(w.intel.operative_event_state.next_actor_id);
    w.intel.operative_event_state.next_actor_id += 1;
    let name = operative_name(w, owner, &operative).unwrap_or("").to_owned();
    let female = operative
        .identity
        .and_then(|id| w.intel.recruitment.get_delivered(owner.raw(), OperativeId(id)))
        .and_then(|i| i.spec.gender.as_ref())
        .map(|g| *g == OperativeGender::Female);
    let traits = operative_traits(w, owner, slot);
    let nationalities = operative_nationalities(w, owner, slot);
    w.intel.operative_event_state.actors.push(OperativeActorRecord {
        id,
        owner: owner.raw(),
        slot: Some(slot),
        identity: operative.identity,
        origin_owner: owner.raw(),
        origin_identity: operative.identity,
        name,
        female,
        traits,
        nationalities,
        ..Default::default()
    });
    w.intel.operative_event_state.catalog_ids = w.st.operative_events.catalog_ids.clone();
    Some(id)
}

pub fn detach_operative_actor(w: &mut World, owner: CountryId, slot: u8) {
    let traits = operative_traits(w, owner, slot);
    let nationalities = operative_nationalities(w, owner, slot);
    if let Some(actor) = w.intel.operative_event_state.actors.iter_mut().find(|a| a.owner == owner && a.slot == Some(slot)) {
        actor.traits = traits;
        actor.nationalities = nationalities;
        actor.slot = None;
        actor.hiding_until_hour = None;
        actor.harmed_until_hour = None;
    }
}

pub fn operative_hook_frame(
    w: &mut World,
    owner: CountryId,
    slot: u8,
    root: Option<u16>,
    from: Option<u16>,
    mission: &str,
) -> Option<OperativeHookFrame> {
    Some(OperativeHookFrame {
        actor: Some(ensure_operative_actor(w, owner, slot)?),
        root,
        from,
        mission: mission.into(),
        ..Default::default()
    })
}

pub fn set_operative_actor_flag(w: &mut World, actor: OperativeActorId, flag: &str) {
    if flag.is_empty() {
        return;
    }
    if let Some(record) = w.intel.operative_event_state.actors.iter_mut().find(|a| a.id == actor) {
        record.flags.push(flag.into());
        record.flags.sort();
        record.flags.dedup();
    }
}

pub fn add_operative_actor_trait(w: &mut World, actor: OperativeActorId, trait_id: &str) {
    if !w.st.intel_data.operative_traits.contains_key(trait_id) {
        return;
    }
    let Some((owner, slot)) = operative_actor_position(w, actor) else { return };
    let Some(progress) = operative_progress_mut(w, CountryId(owner), slot) else { return };
    progress.earned_traits.push(trait_id.into());
    progress.earned_traits.sort();
    progress.earned_traits.dedup();
}

pub fn add_operative_actor_nationality(w: &mut World, actor: OperativeActorId, country: CountryId) {
    let Some(tag) = w.st.tags.get(country.index()).cloned() else { return };
    let Some((owner, slot)) = operative_actor_position(w, actor) else { return };
    let Some(progress) = operative_progress_mut(w, CountryId(owner), slot) else { return };
    progress.added_nationalities.push(tag);
    progress.added_nationalities.sort();
    progress.added_nationalities.dedup();
}

fn clear_operative_actor_assignments(host: &dyn IntelHost, w: &mut World, owner: CountryId, slot: u8) {
    clear_operative_mission(w, owner, slot);
    forget_network_operative(w, owner, slot);
    let cancelled = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .map(|a| {
            a.operations.iter().filter(|o| o.def != u16::MAX && o.operatives.contains(&slot)).map(|o| (o.def, o.target)).collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if let Some(agency) = w.people.agency.get_mut(owner.index()).and_then(Option::as_mut) {
        agency.operations.retain_mut(|op| {
            if op.def != u16::MAX {
                !op.operatives.contains(&slot)
            } else {
                op.operatives.retain(|s| *s != slot);
                !op.operatives.is_empty()
            }
        });
    }
    for (def, target) in cancelled {
        finish_intel_preparation(host, w, owner, def, target, false);
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn capture_operative_actor(host: &dyn IntelHost, w: &mut World, actor: OperativeActorId, captor: u16) -> bool {
    capture_operative_actor_with_options(host, w, actor, captor, false)
}

pub fn capture_operative_actor_with_options(
    host: &dyn IntelHost,
    w: &mut World,
    actor: OperativeActorId,
    captor: u16,
    ignore_death_chance: bool,
) -> bool {
    let Some((owner, slot)) = operative_actor_position(w, actor) else { return false };
    if owner == captor || w.alive.get(captor as usize) != Some(&true) {
        return false;
    }
    let Some(operative) =
        w.people.agency.get_mut(owner as usize).and_then(Option::as_mut).and_then(|a| a.operatives.iter_mut().find(|o| o.slot == slot))
    else {
        return false;
    };
    if operative.captured.is_some() {
        return false;
    }
    operative.captured = Some(captor);
    operative.ready = false;
    operative.days_left = w.st.defines.operative_capture_days;
    // User-selected ordering: decide death on this capture before the
    // captured hook. Mark both survivors and ignored rolls as checked.
    if let Some(progress) = operative_progress_mut(w, CountryId(owner), slot) {
        progress.capture_checked = Some(captor);
    }
    clear_operative_actor_assignments(host, w, CountryId(owner), slot);
    reward_capture_counterintelligence(host, w, captor, actor);
    let pills = agency_modifier(w, CountryId(owner), "operative_death_on_capture_chance").clamp(0.0, 1.0) as f64;
    if !ignore_death_chance
        && pills > 0.0
        && crate::operative_lifecycle::capture_suicide_roll(w.day, CountryId(owner), slot, captor) < pills
    {
        let identity = operative_actor(w, actor).and_then(|a| a.identity);
        w.intel.operative_lifecycle.deaths.push(OperativeDeath { owner, slot, identity, captor, day: w.day, cause: 1 });
        kill_operative_actor(host, w, actor, Some(captor), 1);
        return true;
    }
    dispatch_operative_on_action(
        host,
        w,
        "on_operative_captured",
        OperativeHookFrame { actor: Some(actor), root: Some(captor), from: Some(owner), ..Default::default() },
    );
    true
}

fn reward_capture_counterintelligence(host: &dyn IntelHost, w: &mut World, captor: u16, captured: OperativeActorId) {
    let rules = &w.st.intel_data.mission_rules;
    let gain = aoww_types::cast::f64_to_u64((rules.number("ON_CAPTURE_COUNTERINTELLIGENCE_OPERATIVE_XP_GAIN") * 1000.0).round());
    let own = rules.number("ON_CAPTURE_COUNTERINTELLIGENCE_OPERATIVE_WEIGHT_OWN_COUNTRY_FOR_XP");
    let foreign = rules.number("ON_CAPTURE_COUNTERINTELLIGENCE_OPERATIVE_WEIGHT_DIFFERENT_COUNTRY_FOR_XP");
    let mut candidates = w
        .intel
        .operative_mission_state
        .missions
        .iter()
        .filter(|p| p.target == captor && p.kind == 0)
        .filter(|p| {
            w.people.agency.get(p.owner as usize).and_then(Option::as_ref).is_some_and(|a| {
                a.operatives.iter().any(|o| o.slot == p.slot && o.identity == p.identity && o.ready && o.captured.is_none())
            })
        })
        .map(|p| (p.owner, p.slot, if p.owner == captor { own } else { foreign }))
        .collect::<Vec<_>>();
    candidates.sort_by_key(|p| (p.0, p.1));
    let total: f64 = candidates.iter().map(|p| p.2).sum();
    if total <= 0.0 {
        return;
    }
    let mut roll = rng::unit(Stream::Operatives, &[3, u64::from(w.day), captured.0, u64::from(captor)]) * total;
    for (owner, slot, weight) in candidates {
        if roll < weight {
            accrue_operative_experience(host, w, CountryId(owner), slot, captor, "counter_intelligence", None, gain);
            break;
        }
        roll -= weight;
    }
}

/// User-selected fixed wait: a death/turn starts a fresh recruitment cycle,
/// even when there are already candidates in the pool.
fn start_operative_slot_lock(w: &mut World, owner: CountryId, slot: u8) {
    let now = w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24);
    lock_operative_slot_until(w, owner, slot, now.saturating_add(w.st.defines.operative_recruitment_days as u64 * 24));
}

pub fn lock_operative_slot_until(w: &mut World, owner: CountryId, slot: u8, until_hour: u64) {
    w.intel.operative_event_state.slot_locks.retain(|r| r.owner != owner || r.slot != slot);
    w.intel.operative_event_state.slot_locks.push(OperativeSlotLock { owner: owner.raw(), slot, until_hour });
    w.intel.operative_event_state.slot_locks.sort_by_key(|r| (r.owner, r.slot));
}

pub fn operative_locked_slots(w: &World, owner: CountryId) -> Vec<u8> {
    let now = w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24);
    w.intel.operative_event_state.slot_locks.iter().filter(|r| r.owner == owner && r.until_hour > now).map(|r| r.slot).collect()
}

pub fn kill_operative_actor(host: &dyn IntelHost, w: &mut World, actor: OperativeActorId, killer: Option<u16>, cause: u8) -> bool {
    let Some((owner, slot)) = operative_actor_position(w, actor) else { return false };
    if killer.is_some_and(|c| c as usize >= w.st.n_countries) {
        return false;
    }
    start_operative_slot_lock(w, CountryId(owner), slot);
    w.intel.operative_event_state.deaths.push(OperativeActorDeath { actor, owner, killer, day: w.day, cause });
    dispatch_operative_on_action(
        host,
        w,
        "on_operative_death",
        OperativeHookFrame { actor: Some(actor), root: killer, from: Some(owner), ..Default::default() },
    );
    remove_operative(host, w, CountryId(owner), slot);
    true
}

pub fn turn_operative_actor(host: &dyn IntelHost, w: &mut World, actor: OperativeActorId, target: u16) -> bool {
    let Some((owner, slot)) = operative_actor_position(w, actor) else { return false };
    if owner == target || w.alive.get(target as usize) != Some(&true) {
        return false;
    }
    let occupied = w
        .people
        .agency
        .get(target as usize)
        .and_then(Option::as_ref)
        .map(|a| a.operatives.iter().map(|o| o.slot).collect::<std::collections::BTreeSet<_>>())
        .unwrap_or_default();
    let in_flight = w.intel.recruitment.in_flight_slots(target);
    let locked = operative_locked_slots(w, CountryId(target));
    // User-selected policy: allow an extra slot beyond ordinary recruitment capacity.
    let Some(target_slot) = (0..=u8::MAX).find(|s| !occupied.contains(s) && !in_flight.contains(s) && !locked.contains(s)) else {
        return false;
    };
    let Some(original) =
        w.people.agency.get(owner as usize).and_then(Option::as_ref).and_then(|a| a.operatives.iter().find(|o| o.slot == slot)).cloned()
    else {
        return false;
    };
    let identity = if let Some(id) = original.identity {
        let Some(delivered) = w.intel.recruitment.transfer_delivered_identity(owner, OperativeId(id), target, target_slot) else {
            return false;
        };
        Some(delivered.operative_id.0)
    } else {
        None
    };
    let progress = operative_progress(w, CountryId(owner), slot).cloned();
    start_operative_slot_lock(w, CountryId(owner), slot);
    w.intel.operative_event_state.deaths.push(OperativeActorDeath { actor, owner, killer: Some(target), day: w.day, cause: 3 });
    // The native on_action runs immediately, while FROM still names the old owner.
    dispatch_operative_on_action(
        host,
        w,
        "on_operative_death",
        OperativeHookFrame { actor: Some(actor), root: Some(target), from: Some(owner), ..Default::default() },
    );
    remove_operative(host, w, CountryId(owner), slot);
    let Some(slot_agency) = w.people.agency.get_mut(target as usize) else {
        return false;
    };
    if slot_agency.is_none() {
        w.intel.operative_event_state.holding_agencies.push(target);
        w.intel.operative_event_state.holding_agencies.sort_unstable();
        w.intel.operative_event_state.holding_agencies.dedup();
    }
    let agency = slot_agency.get_or_insert_with(Agency::default);
    agency.operatives.push(Operative { slot: target_slot, identity, ready: true, ..Default::default() });
    if let Some(mut progress) = progress {
        progress.owner = target;
        progress.slot = target_slot;
        progress.identity = identity;
        progress.capture_checked = None;
        w.intel.operative_lifecycle.progress.push(progress);
        w.intel.operative_lifecycle.progress.sort_by_key(|p| (p.owner, p.slot));
    }
    if let Some(record) = w.intel.operative_event_state.actors.iter_mut().find(|a| a.id == actor) {
        record.owner = target;
        record.slot = Some(target_slot);
        record.identity = identity;
        record.hiding_until_hour = None;
        record.harmed_until_hour = None;
    }
    true
}

pub fn disable_operative_actor(host: &dyn IntelHost, w: &mut World, actor: OperativeActorId, days: f64, harmed: bool) -> bool {
    let Some((owner, slot)) = operative_actor_position(w, actor) else { return false };
    if !days.is_finite() || days < 0.0 {
        return false;
    }
    let rules = &w.st.intel_data.mission_rules;
    let (minimum, maximum) = if harmed {
        (rules.number("OPERATIVE_MIN_DAYS_HARMED"), rules.number("OPERATIVE_MAX_DAYS_HARMED"))
    } else {
        (rules.number("OPERATIVE_MIN_DAYS_FORCED_INTO_HIDING"), rules.number("OPERATIVE_MAX_DAYS_FORCED_INTO_HIDING"))
    };
    let days = if maximum < 0.0 { days.max(minimum) } else { days.max(minimum).min(maximum.max(minimum)) };
    let until =
        w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24).saturating_add(aoww_types::cast::f64_to_u64((days * 24.0).ceil()));
    if let Some(record) = w.intel.operative_event_state.actors.iter_mut().find(|a| a.id == actor) {
        let deadline = if harmed { &mut record.harmed_until_hour } else { &mut record.hiding_until_hour };
        *deadline = Some(deadline.unwrap_or(0).max(until));
    }
    clear_operative_actor_assignments(host, w, CountryId(owner), slot);
    if let Some(operative) =
        w.people.agency.get_mut(owner as usize).and_then(Option::as_mut).and_then(|a| a.operatives.iter_mut().find(|o| o.slot == slot))
    {
        operative.ready = false;
    }
    true
}

pub fn operative_holding_agency(w: &World, owner: CountryId) -> bool {
    w.intel.operative_event_state.holding_agencies.contains(&owner.raw())
}

pub fn begin_operative_holding_agency_creation(w: &mut World, owner: CountryId) {
    w.intel.operative_event_state.holding_agencies.retain(|&c| c != owner);
}

pub fn operative_unavailable_slots(w: &World, owner: CountryId) -> Vec<u8> {
    let now = w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24);
    w.intel
        .operative_event_state
        .actors
        .iter()
        .filter(|a| a.owner == owner && (a.hiding_until_hour.is_some_and(|h| h > now) || a.harmed_until_hour.is_some_and(|h| h > now)))
        .filter_map(|a| a.slot)
        .collect()
}

pub fn operative_mission_spotted_in_state(
    host: &dyn IntelHost,
    w: &mut World,
    owner: CountryId,
    slot: u8,
    target: u16,
    state: usize,
    mission: &str,
) {
    let capture_factor = w.countries.country_mods.get(target as usize).map_or(0.0, |m| m.enemy_operative_capture_chance_factor as f64)
        + w.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.own_operative_capture_chance_factor as f64);
    let factor = if state_holder(w, state) == target && owner != target && !is_ally(w, owner.raw(), target) {
        ((1.0 + host.geographic_state_modifier(w, state, "enemy_spy_negative_status_factor")) * (1.0 + capture_factor)).max(0.0)
    } else {
        1.0
    };
    if let Some(frame) = operative_hook_frame(w, owner, slot, Some(target), Some(owner.raw()), mission) {
        dispatch_operative_on_action_with_negative_status(host, w, "on_operative_on_mission_spotted", frame, factor);
    }
}

pub fn operative_operation_detected(
    host: &dyn IntelHost,
    w: &mut World,
    owner: CountryId,
    op: &RunningOperation,
    selection_state: Option<u32>,
) {
    let actors = op.operatives.iter().filter_map(|&s| ensure_operative_actor(w, owner, s)).collect::<Vec<_>>();
    for actor in actors {
        dispatch_operative_on_action(
            host,
            w,
            "on_operative_detected_during_operation",
            OperativeHookFrame {
                actor: Some(actor),
                root: Some(owner.raw()),
                from: Some(op.target),
                from_from_state: selection_state,
                operation: Some(op.def),
                ..Default::default()
            },
        );
    }
}

pub fn operative_operation_completed(
    host: &dyn IntelHost,
    w: &mut World,
    owner: CountryId,
    op: &RunningOperation,
    selection_state: Option<u32>,
) {
    let participants = op.operatives.iter().filter_map(|&s| ensure_operative_actor(w, owner, s)).collect();
    // The existing native rescue outcome already frees the operatives. Its flag
    // is also required by the original on_action, rather than a second reward roll.
    if w.st.intel_data.operations.get(op.def as usize).is_some_and(|d| d.id == "operation_rescue_operative") {
        let (root, _) = parse("set_country_flag = just_freed_operative_flag");
        host.run_effects(w, &Script::from_block(&root, &std::collections::HashMap::new()), owner);
    }
    dispatch_operative_on_action(
        host,
        w,
        "on_operation_completed",
        OperativeHookFrame {
            root: Some(owner.raw()),
            from: Some(op.target),
            from_from_state: selection_state,
            operation: Some(op.def),
            participants,
            ..Default::default()
        },
    );
}

pub fn dispatch_operative_on_action(host: &dyn IntelHost, w: &mut World, name: &str, frame: OperativeHookFrame) {
    dispatch_operative_on_action_with_negative_status(host, w, name, frame, 1.0);
}

fn dispatch_operative_on_action_with_negative_status(
    host: &dyn IntelHost,
    w: &mut World,
    name: &str,
    mut frame: OperativeHookFrame,
    factor: f64,
) {
    if w.intel.operative_event_state.next_dispatch_id == u64::MAX {
        return;
    }
    frame.dispatch_id = w.intel.operative_event_state.next_dispatch_id;
    w.intel.operative_event_state.next_dispatch_id += 1;
    w.intel.operative_event_state.catalog_ids = w.st.operative_events.catalog_ids.clone();
    let Some(action) = w.st.on_actions.get(name).cloned() else { return };
    for effects in action.effects {
        host.run_operative_script_with_negative_status(w, &effects, frame.clone(), factor);
    }
    for event in &action.events {
        host.enqueue_operative_hook_event(w, event, &frame);
    }
}

pub fn enqueue_operative_event(
    w: &mut World,
    id: &str,
    frame: OperativeHookFrame,
    recipient: Option<u16>,
    originator: Option<u16>,
    delay_hours: u64,
) -> bool {
    let Some(event) = w.st.operative_events.index.get(id).copied() else { return false };
    let Some(mut snapshot) = frame.actor.and_then(|a| operative_actor(w, a)).cloned() else { return false };
    if w.intel.operative_event_state.next_choice_id == u64::MAX {
        return false;
    }
    if let Some((owner, slot)) = operative_actor_position(w, snapshot.id) {
        snapshot.traits = operative_traits(w, CountryId(owner), slot);
        snapshot.nationalities = operative_nationalities(w, CountryId(owner), slot);
    }
    let recipient = recipient.unwrap_or(snapshot.owner);
    let originator = originator.unwrap_or(snapshot.owner);
    if recipient as usize >= w.st.n_countries || originator as usize >= w.st.n_countries {
        return false;
    }
    let generation = operative_country_generation(w, CountryId(recipient));
    let originator_generation = operative_country_generation(w, CountryId(originator));
    let root_generation = frame.root.map_or(0, |c| operative_country_generation(w, CountryId(c)));
    let from_generation = frame.from.map_or(0, |c| operative_country_generation(w, CountryId(c)));
    let from_from_generation = frame.from_from_country.map_or(0, |c| operative_country_generation(w, CountryId(c)));
    let due_hour = w.event_queue.script_military_hour.unwrap_or(w.day as u64 * 24).saturating_add(delay_hours);
    let choice_id = w.intel.operative_event_state.next_choice_id;
    w.intel.operative_event_state.next_choice_id += 1;
    w.intel.operative_event_state.pending.push(OperativeEventEnvelope {
        choice_id,
        due_hour,
        event,
        recipient,
        recipient_generation: generation,
        originator,
        originator_generation,
        root_generation,
        from_generation,
        from_from_generation,
        frame,
        snapshot,
    });
    w.intel.operative_event_state.pending.sort_by_key(|e| (e.due_hour, e.frame.dispatch_id, e.event));
    true
}

fn operative_country_generation(w: &World, owner: CountryId) -> u64 {
    w.intel.operative_event_state.country_generations.iter().find(|r| r.owner == owner).map_or(0, |r| r.generation)
}

pub fn reset_operative_events(w: &mut World, owner: CountryId) {
    let generation = operative_country_generation(w, owner).saturating_add(1);
    w.intel.operative_event_state.country_generations.retain(|r| r.owner != owner);
    w.intel.operative_event_state.country_generations.push(OperativeCountryGeneration { owner: owner.raw(), generation });
    w.intel.operative_event_state.country_generations.sort_by_key(|r| r.owner);
    w.intel.operative_event_state.slot_locks.retain(|r| r.owner != owner);
    w.intel.operative_event_state.holding_agencies.retain(|&c| c != owner);
    let belongs = |e: &OperativeEventEnvelope| {
        e.recipient == owner
            || e.originator == owner
            || e.frame.root == Some(owner.raw())
            || e.frame.from == Some(owner.raw())
            || e.frame.from_from_country == Some(owner.raw())
    };
    w.intel.operative_event_state.pending.retain(|e| !belongs(e));
    w.intel.operative_event_state.player_events.retain(|e| !belongs(e));
    w.intel.operative_event_state.catalog_ids = w.st.operative_events.catalog_ids.clone();
    for actor in &mut w.intel.operative_event_state.actors {
        if actor.owner == owner {
            actor.slot = None;
        }
    }
}

pub fn has_due_operative_event(w: &World, hour: u64) -> bool {
    w.intel.operative_event_state.pending.iter().any(|e| e.due_hour <= hour)
}

pub fn next_operative_event_deadline(w: &World, after: u64) -> Option<u64> {
    w.intel
        .operative_event_state
        .pending
        .iter()
        .map(|e| e.due_hour)
        .chain(w.intel.operative_event_state.actors.iter().flat_map(|a| [a.hiding_until_hour, a.harmed_until_hour].into_iter().flatten()))
        .chain(w.intel.operative_event_state.slot_locks.iter().map(|r| r.until_hour))
        .filter(|&h| h > after)
        .min()
}

pub fn tick_operative_event_deadlines(host: &dyn IntelHost, w: &mut World, hour: u64) {
    w.intel.operative_event_state.slot_locks.retain(|r| r.until_hour > hour);
    for actor in &mut w.intel.operative_event_state.actors {
        if actor.hiding_until_hour.is_some_and(|h| h <= hour) {
            actor.hiding_until_hour = None;
        }
        if actor.harmed_until_hour.is_some_and(|h| h <= hour) {
            actor.harmed_until_hour = None;
        }
        if actor.slot.is_some()
            && actor.hiding_until_hour.is_none()
            && actor.harmed_until_hour.is_none()
            && let Some(o) = w
                .people
                .agency
                .get_mut(actor.owner as usize)
                .and_then(Option::as_mut)
                .and_then(|a| a.operatives.iter_mut().find(|o| Some(o.slot) == actor.slot && o.identity == actor.identity))
            && o.captured.is_none()
            && o.days_left == 0
        {
            o.ready = true;
        }
    }
    let mut due = Vec::new();
    w.intel.operative_event_state.pending.retain(|e| {
        if e.due_hour <= hour {
            due.push(e.clone());
            false
        } else {
            true
        }
    });
    for envelope in due {
        if w.alive.get(envelope.recipient as usize) != Some(&true)
            || envelope.recipient_generation != operative_country_generation(w, CountryId(envelope.recipient))
        {
            continue;
        }
        let Some(event) = w.st.operative_events.events.get(envelope.event as usize).cloned() else { continue };
        if let Some(immediate) = event.immediate {
            host.run_operative_script_with_negative_status(w, &immediate, envelope.frame.clone(), 1.0);
        }
        if w.session.human_country == Some(envelope.recipient) && !event.hidden {
            w.intel.operative_event_state.player_events.push(envelope);
        } else {
            // A conditional first option may be unavailable. Match ordinary
            // event eligibility instead of silently dropping later choices.
            let option = event
                .options
                .iter()
                .position(|o| o.trigger.as_ref().is_none_or(|s| host.operative_script_trigger(w, s, &envelope.frame) == Some(true)));
            if let Some(option) = option {
                execute_operative_event_option(host, w, envelope, option);
            } else if let Some(after) = event.after {
                host.run_operative_script_with_negative_status(w, &after, envelope.frame, 1.0);
            }
        }
    }
}

fn execute_operative_event_option(host: &dyn IntelHost, w: &mut World, envelope: OperativeEventEnvelope, option: usize) -> bool {
    let Some(event) = w.st.operative_events.events.get(envelope.event as usize).cloned() else { return false };
    let Some(option) = event.options.get(option) else { return false };
    if option.trigger.as_ref().is_some_and(|s| host.operative_script_trigger(w, s, &envelope.frame) != Some(true)) {
        return false;
    }
    host.run_operative_script_with_negative_status(w, &option.effects, envelope.frame.clone(), 1.0);
    if let Some(after) = event.after {
        host.run_operative_script_with_negative_status(w, &after, envelope.frame, 1.0);
    }
    true
}

pub fn state_operative_events(w: &mut World, b: &mut Bin) {
    w.intel.operative_event_state.state(b);
    if !b.is_err() && !operative_events_valid(w) {
        b.fail("invalid operative actor/event state");
    }
}

pub fn operative_events_valid(w: &World) -> bool {
    let state = &w.intel.operative_event_state;
    if *state != OperativeEventState::default() && state.catalog_ids != w.st.operative_events.catalog_ids {
        return false;
    }
    state.is_valid(
        w.st.n_countries,
        w.day,
        |id| operative_actor_position(w, id).is_some(),
        |n| w.st.tag_lookup.contains_key(n),
        |c| w.people.agency.get(c as usize).and_then(Option::as_ref).is_some_and(|a| !a.created && a.creation_days == 0),
        |e| {
            (e.event as usize) < w.st.operative_events.events.len()
                && e.recipient_generation == operative_country_generation(w, CountryId(e.recipient))
                && e.originator_generation == operative_country_generation(w, CountryId(e.originator))
                && e.root_generation == e.frame.root.map_or(0, |c| operative_country_generation(w, CountryId(c)))
                && e.from_generation == e.frame.from.map_or(0, |c| operative_country_generation(w, CountryId(c)))
                && e.from_from_generation == e.frame.from_from_country.map_or(0, |c| operative_country_generation(w, CountryId(c)))
                && e.frame.operation.is_none_or(|id| (id as usize) < w.st.intel_data.operations.len())
                && e.frame.from_from_state.is_none_or(|id| aoww_world::inspection::state_by_id(w, id).is_some())
        },
    )
}

pub fn sim_player_operative_event(host: &dyn IntelHost, w: &World, owner: CountryId) -> Option<aoww_types::OperativeEventView> {
    let envelope = w.intel.operative_event_state.player_events.iter().find(|e| e.recipient == owner)?;
    let event = w.st.operative_events.events.get(envelope.event as usize)?;
    let choices = event
        .options
        .iter()
        .enumerate()
        .filter(|(_, option)| option.trigger.as_ref().is_none_or(|s| host.operative_script_trigger(w, s, &envelope.frame) == Some(true)))
        .filter_map(|(i, option)| Some(aoww_types::OperativeEventChoiceView { index: u16::try_from(i).ok()?, name: option.name.clone() }))
        .collect();
    Some(aoww_types::OperativeEventView {
        dispatch_id: envelope.choice_id,
        actor_id: envelope.snapshot.id.0,
        event_id: event.id.clone(),
        title: event.title.clone(),
        desc: event.desc.clone(),
        picture: event.picture.clone(),
        actor_name: envelope.snapshot.name.clone(),
        actor_gender: envelope.snapshot.female,
        recipient: envelope.recipient,
        originator: envelope.originator,
        root: envelope.frame.root,
        from: envelope.frame.from,
        from_from_country: envelope.frame.from_from_country,
        from_from_state: envelope.frame.from_from_state,
        from_agency: envelope
            .frame
            .from
            .and_then(|c| w.people.agency.get(c as usize)?.as_ref())
            .and_then(|a| w.st.intel_data.agencies.get(a.def as usize))
            .and_then(|a| a.names.first())
            .cloned(),
        choices,
    })
}
