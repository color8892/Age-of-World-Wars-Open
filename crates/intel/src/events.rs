//! Stable operative actors and the operative event queue records: actor
//! identities, hook frames, queued event envelopes, deaths, slot locks and
//! country generations, with their save encoding. Core runs the events and
//! checks the records against the loaded catalog and live countries.

use aoww_save::{Bin, Saveable};
use aoww_types::slice::Pairs;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct OperativeActorId(pub u64);
impl Saveable for OperativeActorId {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.0);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OperativeActorRecord {
    pub id: OperativeActorId,
    pub owner: u16,
    pub slot: Option<u8>,
    pub identity: Option<u64>,
    pub origin_owner: u16,
    pub origin_identity: Option<u64>,
    pub name: String,
    pub female: Option<bool>,
    pub traits: Vec<String>,
    pub nationalities: Vec<String>,
    pub flags: Vec<String>,
    pub hiding_until_hour: Option<u64>,
    pub harmed_until_hour: Option<u64>,
}

impl Saveable for OperativeActorRecord {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.id);
        b.item(&mut self.owner);
        b.item(&mut self.slot);
        b.item(&mut self.identity);
        b.item(&mut self.origin_owner);
        b.item(&mut self.origin_identity);
        b.item(&mut self.name);
        b.item(&mut self.female);
        b.vec(&mut self.traits);
        b.vec(&mut self.nationalities);
        b.vec(&mut self.flags);
        b.item(&mut self.hiding_until_hour);
        b.item(&mut self.harmed_until_hour);
    }
}

/// ROOT/FROM are hook bindings, independent from the current actor or operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OperativeHookFrame {
    pub actor: Option<OperativeActorId>,
    pub root: Option<u16>,
    pub from: Option<u16>,
    pub from_from_country: Option<u16>,
    pub from_from_state: Option<u32>,
    pub participants: Vec<OperativeActorId>,
    pub operation: Option<u16>,
    pub mission: String,
    pub dispatch_id: u64,
}
impl Saveable for OperativeHookFrame {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.actor);
        b.item(&mut self.root);
        b.item(&mut self.from);
        b.item(&mut self.from_from_country);
        b.item(&mut self.from_from_state);
        b.vec(&mut self.participants);
        b.item(&mut self.operation);
        b.item(&mut self.mission);
        b.item(&mut self.dispatch_id);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OperativeEventEnvelope {
    /// Public selection identity, independent from the hook's random seed.
    pub choice_id: u64,
    pub due_hour: u64,
    pub event: u32,
    pub recipient: u16,
    pub recipient_generation: u64,
    pub originator: u16,
    pub originator_generation: u64,
    pub root_generation: u64,
    pub from_generation: u64,
    pub from_from_generation: u64,
    pub frame: OperativeHookFrame,
    /// Presentation survives removal/transfer; effects address the stable actor id.
    pub snapshot: OperativeActorRecord,
}
impl Saveable for OperativeEventEnvelope {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.choice_id);
        b.item(&mut self.due_hour);
        b.item(&mut self.event);
        b.item(&mut self.recipient);
        b.item(&mut self.recipient_generation);
        b.item(&mut self.originator);
        b.item(&mut self.originator_generation);
        b.item(&mut self.root_generation);
        b.item(&mut self.from_generation);
        b.item(&mut self.from_from_generation);
        b.item(&mut self.frame);
        b.item(&mut self.snapshot);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OperativeActorDeath {
    pub actor: OperativeActorId,
    pub owner: u16,
    pub killer: Option<u16>,
    pub day: u32,
    pub cause: u8,
}
impl Saveable for OperativeActorDeath {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.actor);
        b.item(&mut self.owner);
        b.item(&mut self.killer);
        b.item(&mut self.day);
        b.item(&mut self.cause);
    }
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeSlotLock {
    pub owner: u16,
    pub slot: u8,
    pub until_hour: u64,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OperativeCountryGeneration {
    pub owner: u16,
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperativeEventState {
    pub next_actor_id: u64,
    pub next_dispatch_id: u64,
    pub next_choice_id: u64,
    pub actors: Vec<OperativeActorRecord>,
    pub pending: Vec<OperativeEventEnvelope>,
    pub player_events: Vec<OperativeEventEnvelope>,
    pub country_generations: Vec<OperativeCountryGeneration>,
    pub catalog_ids: Vec<String>,
    pub deaths: Vec<OperativeActorDeath>,
    pub slot_locks: Vec<OperativeSlotLock>,
    pub holding_agencies: Vec<u16>,
}
impl Default for OperativeEventState {
    fn default() -> Self {
        Self {
            next_actor_id: 1,
            next_dispatch_id: 1,
            next_choice_id: 1,
            actors: Vec::new(),
            pending: Vec::new(),
            player_events: Vec::new(),
            country_generations: Vec::new(),
            catalog_ids: Vec::new(),
            deaths: Vec::new(),
            slot_locks: Vec::new(),
            holding_agencies: Vec::new(),
        }
    }
}
impl Saveable for OperativeEventState {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.next_actor_id);
        b.item(&mut self.next_dispatch_id);
        b.vec(&mut self.actors);
        b.vec(&mut self.pending);
        b.vec(&mut self.player_events);
        b.vec(&mut self.country_generations);
        b.vec(&mut self.catalog_ids);
        b.vec(&mut self.deaths);
        b.vec(&mut self.slot_locks);
        b.vec(&mut self.holding_agencies);
        b.item(&mut self.next_choice_id);
    }
}

impl Saveable for OperativeSlotLock {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for OperativeCountryGeneration {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

/// Latest representable absolute hour: simulation days are `u32`, so no
/// event or status deadline can lie beyond the last hour of the final day.
pub const MAX_HOUR: u64 = u32::MAX as u64 * 24 + 23;

/// Checks a loaded deadline hour.
pub fn deadline_valid(hour: u64) -> bool {
    hour <= MAX_HOUR
}

impl OperativeEventState {
    /// Identity, ordering and range checks on the loaded records. Core passes
    /// the checks that read the world: whether a slotted actor still has a
    /// live operative, whether a nationality tag is known, whether a holding
    /// agency is still under construction, and the per-envelope checks against
    /// the catalog and live countries.
    pub fn is_valid(
        &self,
        countries: usize,
        day: u32,
        mut actor_positioned: impl FnMut(OperativeActorId) -> bool,
        mut nationality_known: impl FnMut(&str) -> bool,
        mut holding_agency_valid: impl FnMut(u16) -> bool,
        mut envelope_valid: impl FnMut(&OperativeEventEnvelope) -> bool,
    ) -> bool {
        if self.next_actor_id == 0 || self.next_dispatch_id == 0 || self.next_choice_id == 0 {
            return false;
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut positions = std::collections::BTreeSet::new();
        for actor in &self.actors {
            if actor.id.0 == 0
                || actor.id.0 >= self.next_actor_id
                || !ids.insert(actor.id)
                || actor.owner as usize >= countries
                || actor.origin_owner as usize >= countries
            {
                return false;
            }
            if let Some(slot) = actor.slot
                && (!positions.insert((actor.owner, slot)) || !actor_positioned(actor.id))
            {
                return false;
            }
            let ordered = |v: &[String]| v.iter().all(|s| !s.is_empty()) && v.pairs().all(|w| w[0] < w[1]);
            if !ordered(&actor.traits)
                || !ordered(&actor.nationalities)
                || !ordered(&actor.flags)
                || actor.nationalities.iter().any(|n| !nationality_known(n))
                || [actor.hiding_until_hour, actor.harmed_until_hour].into_iter().flatten().any(|h| !deadline_valid(h))
            {
                return false;
            }
        }
        if !self.country_generations.pairs().all(|w| w[0].owner < w[1].owner)
            || self.country_generations.iter().any(|r| r.owner as usize >= countries || r.generation == 0)
            || !self.slot_locks.pairs().all(|w| (w[0].owner, w[0].slot) < (w[1].owner, w[1].slot))
            || self.slot_locks.iter().any(|r| r.owner as usize >= countries || !deadline_valid(r.until_hour))
            || !self.holding_agencies.pairs().all(|w| w[0] < w[1])
            || self.holding_agencies.iter().any(|&c| !holding_agency_valid(c))
            || self.deaths.iter().any(|d| {
                !ids.contains(&d.actor)
                    || d.owner as usize >= countries
                    || d.day > day
                    || d.cause > 3
                    || d.killer.is_some_and(|c| c as usize >= countries)
            })
        {
            return false;
        }
        let choices = self.pending.iter().chain(&self.player_events).map(|e| e.choice_id).collect::<std::collections::BTreeSet<_>>();
        if choices.len() != self.pending.len() + self.player_events.len() {
            return false;
        }
        let mut valid = |e: &OperativeEventEnvelope| {
            e.choice_id > 0
                && e.choice_id < self.next_choice_id
                && deadline_valid(e.due_hour)
                && [e.snapshot.hiding_until_hour, e.snapshot.harmed_until_hour].into_iter().flatten().all(deadline_valid)
                && (e.recipient as usize) < countries
                && (e.originator as usize) < countries
                && e.frame.actor == Some(e.snapshot.id)
                && ids.contains(&e.snapshot.id)
                && (e.snapshot.owner as usize) < countries
                && (e.snapshot.origin_owner as usize) < countries
                && e.frame.dispatch_id > 0
                && e.frame.dispatch_id < self.next_dispatch_id
                && e.frame.participants.iter().all(|id| ids.contains(id))
                && [e.frame.root, e.frame.from, e.frame.from_from_country].into_iter().flatten().all(|c| (c as usize) < countries)
                && envelope_valid(e)
        };
        self.pending.iter().all(&mut valid) && self.player_events.iter().all(&mut valid)
    }
}

#[cfg(test)]
#[path = "events_unit_tests.rs"]
mod tests;
