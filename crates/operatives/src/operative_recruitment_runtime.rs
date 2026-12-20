//! Operative recruitment runtime: candidate pool → in-flight recruitment → delivered identities.
//!
//! Turns [`OperativeRecruitmentPool`] into a testable recruitment flow on top of it:
//!
//! - `create_operative_leader` candidates enter by their `bypass_recruitment` value:
//!   `no` joins the pool, `yes` is delivered at once through the pool's immediate-recruit
//!   plan, `missing`/unknown are refused with their diagnostic instead of being guessed
//!   into `no` (the vanilla wiki makes `bypass_recruitment` the one mandatory argument,
//!   so a missing value is an undefined script, and the pre-existing engine behaviour
//!   for everything but `yes` is "nothing happens").
//! - A player recruit validates the agency, the free capacity and that the candidate
//!   belongs to the recruiting country's pool; the candidate then occupies its slot as
//!   an in-flight record until delivery, so duplicate clicks, cross-country ids, full
//!   capacity and stale candidates cannot lose a candidate or duplicate an operative.
//! - [`advance_country`](OperativeRecruitmentRuntime::advance_country) is the testable
//!   daily step: in-flight records count down the recruitment days taken from the
//!   caller's context (vanilla `NOperatives.AGENCY_OPERATIVE_RECRUITMENT_TIME`, already
//!   read into `Defines::operative_recruitment_days`) and each record is delivered
//!   exactly once into a [`DeliveredIdentity`] with a stable [`OperativeId`].
//! - Identities keep the candidate's name, portrait, traits and nationalities verbatim;
//!   same-named candidates are never merged. Operative ids and candidate ids each come
//!   from one monotonic generator, both carried across snapshot/restore.
//!
//! The module stays independent of `World`, `Agency`, the script engine and the binary
//! save format; the caller supplies [`RecruitmentContext`] from its agency state and
//! receives deliveries to sync into it. Integration points are specified in
//! `docs/country.md#operative-runtime`.

use crate::operative_recruitment_pool::{
    BypassRecruitment, CandidateId, CandidateInsertionError, CandidateValidationContext, ImmediateRecruitError, OperativeCandidateSpec,
    OperativeRecruitmentPool, PoolSnapshot, RecruitmentContext, RecruitmentError, RestoreError,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

// ---------------------------------------------------------------------------
// Delivered operative identity
// ---------------------------------------------------------------------------

/// Stable identity of a delivered operative. Zero is reserved; ids are assigned
/// once, when the record is delivered, and never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OperativeId(pub u64);

impl fmt::Display for OperativeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// One operative delivered to a country's agency, with the identity the agency
/// itself does not store: the original candidate's name, portrait, traits and
/// nationalities, verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveredIdentity {
    pub operative_id: OperativeId,
    /// The candidate it came from; zero for immediate (`bypass_recruitment = yes`)
    /// recruits, which never entered a pool.
    pub candidate_id: CandidateId,
    /// The country whose agency received the operative.
    pub country: u16,
    /// Complete candidate specification, including `raw_items`.
    pub spec: OperativeCandidateSpec,
    /// The operative slot it was delivered into.
    pub slot: u8,
}

// ---------------------------------------------------------------------------
// In-flight recruitment
// ---------------------------------------------------------------------------

/// A candidate taken from the pool and waiting out its recruitment days.
/// It occupies `slot` until delivered; the caller's agency does not see it yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecruitInProgress {
    pub candidate_id: CandidateId,
    pub country: u16,
    /// Complete candidate specification, kept verbatim until delivery.
    pub spec: OperativeCandidateSpec,
    pub slot: u8,
    /// Remaining daily advances until delivery; delivered once it reaches 0.
    pub days_left: u16,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Why a `create_operative_leader` candidate was not registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptRegistrationError {
    /// `bypass_recruitment` absent. Vanilla marks it the only mandatory argument
    /// of the effect ("should be set to no"), so the value is undefined there;
    /// the candidate is neither pooled nor recruited, and the caller logs this.
    BypassMissing,
    /// `bypass_recruitment` had a value the game does not define.
    BypassUnknown(String),
    /// `bypass_recruitment = yes` and the immediate-recruit plan refused
    /// (no agency, no free slot).
    ImmediatePlan(ImmediateRecruitError),
    /// `bypass_recruitment = no` and the pool refused the insertion.
    PoolInsert(CandidateInsertionError),
}

impl fmt::Display for ScriptRegistrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BypassMissing => {
                write!(f, "bypass_recruitment is missing; vanilla leaves such scripts undefined, refusing to guess it as no")
            }
            Self::BypassUnknown(v) => write!(f, "bypass_recruitment has unknown value '{}'", v),
            Self::ImmediatePlan(e) => write!(f, "immediate recruitment failed: {}", e),
            Self::PoolInsert(e) => write!(f, "pool insertion failed: {}", e),
        }
    }
}

impl std::error::Error for ScriptRegistrationError {}

/// What registering one `create_operative_leader` candidate did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistrationOutcome {
    /// Entered the country's recruitment pool and waits for a player recruit.
    Pooled { candidate_id: CandidateId },
    /// Delivered at once (`bypass_recruitment = yes`): the identity is recorded
    /// and the caller adds the ready operative to its agency under the same
    /// [`OperativeId`].
    Delivered(Box<DeliveredIdentity>),
}

/// Why a player recruit from the pool was refused. Every refusal leaves the
/// pool, the in-flight records and the delivered identities untouched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerRecruitError {
    /// The country's intelligence agency is not created.
    AgencyNotCreated,
    /// No such candidate in this country's pool: unknown id, already recruited
    /// (a repeated click) or a cross-country id.
    CandidateNotFound(CandidateId),
    /// Every slot is taken by agency operatives and in-flight recruits.
    NoAvailableSlot { capacity: u8, occupied_count: usize },
    /// The pool's take refused after the runtime checks; under the single-caller
    /// contract this is unreachable and reported instead of unwrapped.
    PoolTake(RecruitmentError),
}

impl fmt::Display for PlayerRecruitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AgencyNotCreated => {
                write!(f, "intelligence agency is unavailable (country inactive, agency not created, or upgrade in progress)")
            }
            Self::CandidateNotFound(id) => write!(f, "candidate {} is not a candidate of this country's pool", id),
            Self::NoAvailableSlot { capacity, occupied_count } => {
                write!(f, "no free operative slot (capacity: {}, occupied: {})", capacity, occupied_count)
            }
            Self::PoolTake(e) => write!(f, "pool take failed: {}", e),
        }
    }
}

impl std::error::Error for PlayerRecruitError {}

/// Why a runtime snapshot was refused. Nothing is restored on any error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeRestoreError {
    /// The candidate pool part of the snapshot was refused.
    Pool(RestoreError),
    /// Operative id zero is reserved.
    ReservedOperativeId,
    /// The same operative id appears twice among the delivered identities.
    DuplicateOperativeId(OperativeId),
    /// A delivered operative id is at or beyond the generator (`next_operative_id`).
    OperativeIdRollback { operative_id: OperativeId, next_id: u64 },
    /// `next_operative_id` overflowed or is `u64::MAX`.
    NextOperativeIdOverflow,
    /// An in-flight record claims candidate id zero, which is reserved for
    /// immediate recruits that never pass through the pool.
    ReservedInFlightCandidateId,
    /// The same candidate id appears twice among the in-flight records.
    DuplicateInFlightCandidate(CandidateId),
    /// Two in-flight records of one country occupy the same slot.
    DuplicateInFlightSlot { country: u16, slot: u8 },
    /// An in-flight candidate id is at or beyond the pool's generator.
    InFlightCandidateRollback { candidate_id: CandidateId, next_id: u64 },
    /// A delivered record's candidate id is at or beyond the pool's generator.
    DeliveredCandidateRollback { candidate_id: CandidateId, next_id: u64 },
    /// One candidate id is referenced by more than one of pool, in-flight and
    /// delivered records, or twice by the delivered records themselves
    /// (ignoring the zero reserved for immediate recruits).
    CandidateReferenceCollision(CandidateId),
    /// An entry's country disagrees with its record's country.
    CountryMismatch { entry_country: u16, record_country: u16 },
    /// A country is at or beyond the configured country limit.
    CountryOutOfRange { country: u16, limit: u16 },
}

impl fmt::Display for RuntimeRestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pool(e) => write!(f, "pool snapshot refused: {}", e),
            Self::ReservedOperativeId => write!(f, "operative id zero is reserved"),
            Self::DuplicateOperativeId(id) => write!(f, "duplicate operative id {} in snapshot", id),
            Self::OperativeIdRollback { operative_id, next_id } => {
                write!(f, "operative {} >= next_operative_id {}, generator rolled back", operative_id, next_id)
            }
            Self::NextOperativeIdOverflow => write!(f, "next_operative_id overflowed"),
            Self::ReservedInFlightCandidateId => {
                write!(f, "in-flight record claims reserved candidate id zero")
            }
            Self::DuplicateInFlightCandidate(id) => write!(f, "duplicate in-flight candidate id {} in snapshot", id),
            Self::DuplicateInFlightSlot { country, slot } => {
                write!(f, "two in-flight recruits of country {} occupy slot {} in snapshot", country, slot)
            }
            Self::InFlightCandidateRollback { candidate_id, next_id } => {
                write!(f, "in-flight candidate {} >= next_candidate_id {}, generator rolled back", candidate_id, next_id)
            }
            Self::DeliveredCandidateRollback { candidate_id, next_id } => {
                write!(f, "delivered candidate {} >= next_candidate_id {}, generator rolled back", candidate_id, next_id)
            }
            Self::CandidateReferenceCollision(id) => {
                write!(f, "candidate {} referenced by more than one of pool, in-flight and delivered", id)
            }
            Self::CountryMismatch { entry_country, record_country } => {
                write!(f, "country mismatch: entry={} record={}", entry_country, record_country)
            }
            Self::CountryOutOfRange { country, limit } => write!(f, "country {} exceeds limit {}", country, limit),
        }
    }
}

impl std::error::Error for RuntimeRestoreError {}

// ---------------------------------------------------------------------------
// Snapshot
// ---------------------------------------------------------------------------

/// One in-flight record as saved, with its country.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InFlightEntry {
    pub country: u16,
    pub record: RecruitInProgress,
}

/// One delivered identity as saved, with its country.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveredEntry {
    pub country: u16,
    pub identity: DeliveredIdentity,
}

/// Complete, ordered runtime state for persistence and round-trip testing:
/// the candidate pool, both id generators, the in-flight records and every
/// delivered identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeSnapshot {
    pub pool: PoolSnapshot,
    pub next_operative_id: u64,
    /// Ordered by country, then candidate id.
    pub in_flight: Vec<InFlightEntry>,
    /// Ordered by country, then operative id.
    pub delivered: Vec<DeliveredEntry>,
}

// ---------------------------------------------------------------------------
// Runtime
// ---------------------------------------------------------------------------

/// The recruitment flow for all countries: pool, in-flight records and
/// delivered identities, with the two monotonically increasing id generators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperativeRecruitmentRuntime {
    pool: OperativeRecruitmentPool,
    /// Country → candidate id → in-flight record.
    in_flight: BTreeMap<u16, BTreeMap<CandidateId, RecruitInProgress>>,
    /// Country → operative id → delivered identity.
    delivered: BTreeMap<u16, BTreeMap<OperativeId, DeliveredIdentity>>,
    next_operative_id: u64,
}

impl Default for OperativeRecruitmentRuntime {
    fn default() -> Self {
        Self { pool: OperativeRecruitmentPool::new(), in_flight: BTreeMap::new(), delivered: BTreeMap::new(), next_operative_id: 1 }
    }
}

impl OperativeRecruitmentRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// The candidate pool, for listing and previewing candidates.
    pub fn pool(&self) -> &OperativeRecruitmentPool {
        &self.pool
    }

    /// The candidate pool, for caller-side insertion outside the script
    /// registration route. Bypass rules are enforced by the pool itself.
    pub fn pool_mut(&mut self) -> &mut OperativeRecruitmentPool {
        &mut self.pool
    }

    /// Next operative id that will be assigned at delivery.
    pub fn next_operative_id(&self) -> OperativeId {
        OperativeId(self.next_operative_id)
    }

    /// Registers one parsed `create_operative_leader` candidate for `country`
    /// (the script scope country, not the candidate's nationalities).
    ///
    /// `no` joins the pool; `yes` is delivered at once through the pool's
    /// immediate-recruit plan and recorded in the delivered ledger; `missing`
    /// and unknown values are refused with [`ScriptRegistrationError`] and
    /// change nothing. `vctx` is forwarded to the pool (country limits, trait
    /// diagnostics); `agency_ctx` backs the immediate plan for `yes`.
    pub fn register_script_candidate(
        &mut self,
        country: u16,
        spec: OperativeCandidateSpec,
        vctx: Option<&CandidateValidationContext>,
        agency_ctx: &RecruitmentContext,
    ) -> Result<RegistrationOutcome, ScriptRegistrationError> {
        match &spec.bypass_recruitment {
            BypassRecruitment::Yes => {
                let mut effective_ctx = agency_ctx.clone();
                effective_ctx.occupied_slots.extend(self.in_flight_slots(country));
                let plan = OperativeRecruitmentPool::plan_immediate_recruit(&spec, country, &effective_ctx)
                    .map_err(ScriptRegistrationError::ImmediatePlan)?;
                let identity = self.deliver(plan.spec, country, CandidateId(0), plan.slot);
                Ok(RegistrationOutcome::Delivered(Box::new(identity)))
            }
            BypassRecruitment::No => {
                let id = self.pool.insert_candidate(country, spec, vctx).map_err(ScriptRegistrationError::PoolInsert)?;
                Ok(RegistrationOutcome::Pooled { candidate_id: id })
            }
            BypassRecruitment::Missing => Err(ScriptRegistrationError::BypassMissing),
            BypassRecruitment::Unknown(v) => Err(ScriptRegistrationError::BypassUnknown(v.clone())),
        }
    }

    /// Recruits `candidate_id` from `country`'s pool for the player.
    ///
    /// Validates the agency, that the candidate belongs to this country's pool,
    /// and that a slot is free once the caller's occupied slots and this
    /// runtime's in-flight slots are both counted. On success the candidate
    /// leaves the pool and occupies its slot as an in-flight record with
    /// `days_left = ctx.recruitment_days`; every refusal changes nothing.
    pub fn begin_player_recruit(
        &mut self,
        country: u16,
        candidate_id: CandidateId,
        ctx: &RecruitmentContext,
    ) -> Result<RecruitInProgress, PlayerRecruitError> {
        if !ctx.agency_created {
            return Err(PlayerRecruitError::AgencyNotCreated);
        }
        // The pool validates agency, candidate and slot again over the merged
        // occupancy, so caller slots and in-flight slots cannot both be beaten.
        let mut occupied = ctx.occupied_slots.clone();
        occupied.extend(self.in_flight_slots(country));
        let merged = RecruitmentContext {
            agency_created: true,
            slot_capacity: ctx.slot_capacity,
            occupied_slots: occupied,
            recruitment_days: ctx.recruitment_days,
        };
        let plan = self.pool.take_for_recruit(country, candidate_id, &merged).map_err(|e| match e {
            RecruitmentError::AgencyNotCreated => PlayerRecruitError::AgencyNotCreated,
            RecruitmentError::CandidateNotFound(id) => PlayerRecruitError::CandidateNotFound(id),
            RecruitmentError::NoAvailableSlot { capacity, occupied_count } => {
                PlayerRecruitError::NoAvailableSlot { capacity, occupied_count }
            }
        })?;
        debug_assert_eq!(plan.candidate_id, candidate_id);
        let record = RecruitInProgress { candidate_id, country, spec: plan.spec, slot: plan.slot, days_left: plan.days_left };
        self.in_flight.entry(country).or_default().insert(candidate_id, record.clone());
        Ok(record)
    }

    /// Slots occupied by this country's in-flight recruits. The caller folds
    /// these into its agency occupancy for previews and for any recruit path
    /// that bypasses the runtime.
    pub fn in_flight_slots(&self, country: u16) -> BTreeSet<u8> {
        self.in_flight.get(&country).map(|m| m.values().map(|r| r.slot).collect()).unwrap_or_default()
    }

    /// The country's in-flight records, in candidate-id order.
    pub fn in_flight_records(&self, country: u16) -> Vec<&RecruitInProgress> {
        self.in_flight.get(&country).map(|m| m.values().collect()).unwrap_or_default()
    }

    /// The country's in-flight record for one candidate, if recruiting.
    pub fn get_in_flight(&self, country: u16, candidate_id: CandidateId) -> Option<&RecruitInProgress> {
        self.in_flight.get(&country).and_then(|m| m.get(&candidate_id))
    }

    pub fn in_flight_count(&self, country: u16) -> usize {
        self.in_flight.get(&country).map_or(0, |m| m.len())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn total_in_flight(&self) -> usize {
        self.in_flight.values().map(|m| m.len()).sum()
    }

    /// One daily advance for `country`: every in-flight record counts one day
    /// down, and records reaching zero are delivered exactly once, in
    /// candidate-id order. The caller syncs the returned deliveries into its
    /// agency; calling this again the same day is caller error, but cannot
    /// double-deliver a record.
    pub fn advance_country(&mut self, country: u16) -> Vec<DeliveredIdentity> {
        if let Some(records) = self.in_flight.get_mut(&country) {
            for record in records.values_mut() {
                record.days_left = record.days_left.saturating_sub(1);
            }
        }
        self.deliver_ready_country(country)
    }

    /// Deliver already ready candidates without advancing another recruit's clock.
    pub fn deliver_ready_country(&mut self, country: u16) -> Vec<DeliveredIdentity> {
        let mut ready = Vec::new();
        {
            let Some(records) = self.in_flight.get_mut(&country) else {
                return Vec::new();
            };
            let mut finished = Vec::new();
            for (id, record) in records.iter_mut() {
                if record.days_left == 0 {
                    finished.push(*id);
                }
            }
            for id in finished {
                // The id was just collected from the same map.
                if let Some(record) = records.remove(&id) {
                    ready.push(record);
                }
            }
        }
        if self.in_flight.get(&country).is_some_and(|m| m.is_empty()) {
            self.in_flight.remove(&country);
        }
        ready.into_iter().map(|record| self.deliver(record.spec, country, record.candidate_id, record.slot)).collect()
    }

    /// Records one delivery: assigns the operative id, keeps the identity.
    /// The single place operative ids are handed out.
    fn deliver(&mut self, spec: OperativeCandidateSpec, country: u16, candidate_id: CandidateId, slot: u8) -> DeliveredIdentity {
        debug_assert!(self.next_operative_id < u64::MAX, "operative id generator overflowed");
        let operative_id = OperativeId(self.next_operative_id);
        self.next_operative_id += 1;
        let identity = DeliveredIdentity { operative_id, candidate_id, country, spec, slot };
        self.delivered.entry(country).or_default().insert(operative_id, identity.clone());
        identity
    }

    /// A turned identity keeps its original archive. The receiving archive is a new
    /// delivery, not a second reference to the consumed recruitment candidate.
    pub fn transfer_delivered_identity(&mut self, source: u16, id: OperativeId, target: u16, slot: u8) -> Option<DeliveredIdentity> {
        if source == target || self.next_operative_id == u64::MAX {
            return None;
        }
        let spec = self.get_delivered(source, id)?.spec.clone();
        Some(self.deliver(spec, target, CandidateId(0), slot))
    }

    /// The country's delivered identities, in operative-id order.
    pub fn delivered_identities(&self, country: u16) -> Vec<&DeliveredIdentity> {
        self.delivered.get(&country).map(|m| m.values().collect()).unwrap_or_default()
    }

    /// One delivered identity by operative id, for identity lookups from the
    /// agency side.
    pub fn get_delivered(&self, country: u16, operative_id: OperativeId) -> Option<&DeliveredIdentity> {
        self.delivered.get(&country).and_then(|m| m.get(&operative_id))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn delivered_count(&self, country: u16) -> usize {
        self.delivered.get(&country).map_or(0, |m| m.len())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn total_delivered(&self) -> usize {
        self.delivered.values().map(|m| m.len()).sum()
    }

    /// Complete, ordered snapshot of pool, generators, in-flight and delivered.
    pub fn snapshot(&self) -> RuntimeSnapshot {
        let in_flight = self
            .in_flight
            .iter()
            .flat_map(|(&country, records)| records.values().map(move |record| InFlightEntry { country, record: record.clone() }))
            .collect();
        let delivered = self
            .delivered
            .iter()
            .flat_map(|(&country, identities)| {
                identities.values().map(move |identity| DeliveredEntry { country, identity: identity.clone() })
            })
            .collect();
        RuntimeSnapshot { pool: self.pool.snapshot(), next_operative_id: self.next_operative_id, in_flight, delivered }
    }

    /// Restores runtime state from a snapshot, validating every reference
    /// before anything is built: pool invariants (delegated), operative id
    /// uniqueness and generator consistency, in-flight and delivered candidate
    /// references, and that no candidate id is referenced twice across pool,
    /// in-flight and delivered. Any error refuses the whole restore.
    pub fn restore(snapshot: RuntimeSnapshot, max_countries: Option<u16>) -> Result<Self, RuntimeRestoreError> {
        if snapshot.next_operative_id == 0 {
            return Err(RuntimeRestoreError::ReservedOperativeId);
        }
        if snapshot.next_operative_id == u64::MAX {
            return Err(RuntimeRestoreError::NextOperativeIdOverflow);
        }
        // Every candidate id the restored pool will hold, for the reference
        // uniqueness checks below; candidate ids are globally unique, so the
        // country of a pool entry does not scope the check.
        let pool_ids: BTreeSet<CandidateId> = snapshot.pool.entries.iter().map(|e| e.candidate.id).collect();
        let pool = OperativeRecruitmentPool::restore(snapshot.pool, max_countries).map_err(RuntimeRestoreError::Pool)?;

        let check_country = |country: u16, record_country: u16| -> Result<(), RuntimeRestoreError> {
            if country != record_country {
                return Err(RuntimeRestoreError::CountryMismatch { entry_country: country, record_country });
            }
            if let Some(limit) = max_countries
                && country >= limit
            {
                return Err(RuntimeRestoreError::CountryOutOfRange { country, limit });
            }
            Ok(())
        };

        let mut in_flight_ids = BTreeSet::new();
        let mut in_flight_slots = BTreeSet::new();
        for entry in &snapshot.in_flight {
            check_country(entry.country, entry.record.country)?;
            let cid = entry.record.candidate_id;
            if cid.0 == 0 {
                return Err(RuntimeRestoreError::ReservedInFlightCandidateId);
            }
            if !in_flight_ids.insert(cid) {
                return Err(RuntimeRestoreError::DuplicateInFlightCandidate(cid));
            }
            // `begin_player_recruit` never puts two recruits in one slot.
            if !in_flight_slots.insert((entry.country, entry.record.slot)) {
                return Err(RuntimeRestoreError::DuplicateInFlightSlot { country: entry.country, slot: entry.record.slot });
            }
            if cid.0 >= pool.next_candidate_id().0 {
                return Err(RuntimeRestoreError::InFlightCandidateRollback { candidate_id: cid, next_id: pool.next_candidate_id().0 });
            }
        }

        let mut delivered_candidate_ids = BTreeSet::new();
        let mut seen_operative_ids = BTreeSet::new();
        for entry in &snapshot.delivered {
            check_country(entry.country, entry.identity.country)?;
            let oid = entry.identity.operative_id;
            if oid.0 == 0 {
                return Err(RuntimeRestoreError::ReservedOperativeId);
            }
            if !seen_operative_ids.insert(oid) {
                return Err(RuntimeRestoreError::DuplicateOperativeId(oid));
            }
            if oid.0 >= snapshot.next_operative_id {
                return Err(RuntimeRestoreError::OperativeIdRollback { operative_id: oid, next_id: snapshot.next_operative_id });
            }
            let cid = entry.identity.candidate_id;
            if cid.0 != 0 {
                if cid.0 >= pool.next_candidate_id().0 {
                    return Err(RuntimeRestoreError::DeliveredCandidateRollback { candidate_id: cid, next_id: pool.next_candidate_id().0 });
                }
                if !delivered_candidate_ids.insert(cid) {
                    return Err(RuntimeRestoreError::CandidateReferenceCollision(cid));
                }
            }
        }

        // A candidate id lives in exactly one of pool, in-flight, delivered.
        for entry in &snapshot.in_flight {
            let id = entry.record.candidate_id;
            if pool_ids.contains(&id) || delivered_candidate_ids.contains(&id) {
                return Err(RuntimeRestoreError::CandidateReferenceCollision(id));
            }
        }
        for entry in &snapshot.delivered {
            let id = entry.identity.candidate_id;
            if id.0 != 0 && pool_ids.contains(&id) {
                return Err(RuntimeRestoreError::CandidateReferenceCollision(id));
            }
        }

        Ok(Self {
            pool,
            in_flight: snapshot.in_flight.into_iter().fold(BTreeMap::new(), |mut acc, entry| {
                acc.entry(entry.country).or_default().insert(entry.record.candidate_id, entry.record);
                acc
            }),
            delivered: snapshot.delivered.into_iter().fold(BTreeMap::new(), |mut acc, entry| {
                acc.entry(entry.country).or_default().insert(entry.identity.operative_id, entry.identity);
                acc
            }),
            next_operative_id: snapshot.next_operative_id,
        })
    }
}

#[cfg(test)]
#[path = "operative_recruitment_runtime_tests.rs"]
mod tests;
