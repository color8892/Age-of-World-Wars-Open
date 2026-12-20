//! Per-ship naval runtime: stable ship identities, fleet membership, transfer
//! plans, sinking, port repair and a validated snapshot (see
//! docs/navy.md#ship-ledger).
//!
//! An intermediate layer independent of `World` (fleet ids encode through
//! the shared `aoww-save` codec): every entry point that would touch shared state goes through an
//! explicit adapter (`RepairEnvironment`, the tag?ountry-id mapping in
//! [`instantiate_naval_oob_with_resolver`]). Plans validate completely before mutating;
//! a failed plan changes nothing. Ships are registered from real OOB data;
//! snapshots contain only current physical ship and fleet records.

use crate::naval_ship_catalog::{NavalOob, ShipCatalog, load_naval_oob_file as catalog_load_naval_oob_file};
pub use crate::naval_ship_catalog::{ShipRole, Tristate};
use registry::Registry;
#[cfg(test)]
use std::collections::BTreeMap;
use std::collections::BTreeSet;

/// A ship's stable identity. Unique for the lifetime of the runtime, survives
/// snapshots, and never reused ??not even after the ship sinks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShipId(pub u64);

/// A fleet's stable identity, unique like [`ShipId`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FleetId(pub u64);

impl std::fmt::Display for ShipId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ship#{}", self.0)
    }
}

impl std::fmt::Display for FleetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "fleet#{}", self.0)
    }
}

/// One ship. Data identity (hull + named variant) is separate from the
/// display name; two ships may share a name, never an id.
#[derive(Debug, Clone)]
pub struct ShipInstance {
    pub id: ShipId,
    /// Engine country id of the holder (the design source is
    /// [`ShipInstance::variant`], which records the country that owns the
    /// named variant).
    pub owner: u16,
    /// Sub-unit class name (`battleship`, `destroyer`...), from the OOB
    /// `definition`.
    pub class: String,
    pub role: ShipRole,
    /// Hull definition the design resolves through.
    pub hull: String,
    /// `(design source country, version name)` when the ship was built to a
    /// named variant, `None` when it uses hull default modules.
    pub variant: Option<(String, String)>,
    /// Display name from the OOB; may repeat across ships.
    pub name: String,
    /// The fleet the ship is in; `None` = the owner's reserve pool. A ship is
    /// in at most one fleet.
    pub fleet: Option<FleetId>,
    /// Province of the port the ship docks at.
    pub home_port: Option<u32>,
    pub hp: f32,
    pub hp_max: f32,
    pub status: ShipStatus,
    /// 0.0??.0, initialised from OOB `start_experience_factor` and updated by
    /// elapsed training/mission/combat hours. Identity/refit keeps this value.
    pub experience: f32,
    pub pride: bool,
    /// The day the ship sank, when it is sunk.
    pub sunk_day: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShipStatus {
    /// Ready for orders.
    Available,
    /// Repairing in port; cannot sail or fight.
    Repairing,
    /// Sunk: kept as a record, excluded from every active set, never revived
    /// by this runtime.
    Sunk,
}

/// A fleet: a named group of ships owned by one country.
#[derive(Debug, Clone)]
pub struct FleetRecord {
    pub id: FleetId,
    pub owner: u16,
    pub name: String,
    /// Province of the fleet's base (port).
    pub base_prov: Option<u32>,
    /// Members, kept sorted for determinism. Mirrored by each ship's
    /// `fleet` back-reference; [`ShipRuntime::validate`] enforces both ways.
    pub members: BTreeSet<u64>,
}

/// Derived force counts by role.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ForceCounts {
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
    pub other: u32,
}

impl ForceCounts {
    fn add(&mut self, role: ShipRole) {
        match role {
            ShipRole::Capital => self.capitals += 1,
            ShipRole::Screen => self.screens += 1,
            ShipRole::Submarine => self.submarines += 1,
            ShipRole::Other => self.other += 1,
        }
    }

    pub fn total(&self) -> u32 {
        self.capitals + self.screens + self.submarines + self.other
    }
}

// ---------------------------------------------------------------------------
// Runtime state
// ---------------------------------------------------------------------------

/// All per-ship state of the world.
#[derive(Debug, Default, Clone)]
pub struct ShipRuntime {
    ships: Registry<ShipInstance>,
    fleets: Registry<FleetRecord>,
    next_ship_id: u64,
    next_fleet_id: u64,
}

/// Structural violations a runtime must never contain. [`ShipRuntime::validate`]
/// checks all of them; [`ShipRuntime::restore`] refuses any snapshot with one.
#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeViolation {
    /// `hp` outside `0.0..=hp_max` or not finite.
    InvalidHp { ship: ShipId, hp: f32, hp_max: f32 },
    /// `hp_max` not finite or not positive.
    InvalidHpMax { ship: ShipId, hp_max: f32 },
    /// Experience outside 0.0??.0 or not finite.
    InvalidExperience { ship: ShipId, experience: f32 },
    /// A sunk ship must record the day it sank.
    SunkWithoutDay { ship: ShipId },
    /// A live ship must not carry a sinking day.
    SunkDayOnLiveShip { ship: ShipId },
    /// A ship marked `Repairing` must have a home port (repair happens in port).
    RepairingWithoutPort { ship: ShipId },
    /// The ship's `fleet` points at a fleet that does not exist.
    DanglingFleetRef { ship: ShipId, fleet: FleetId },
    /// The fleet lists a ship that does not exist.
    DanglingMember { fleet: FleetId, ship: ShipId },
    /// The fleet lists a ship whose back-reference is not this fleet.
    MemberWithoutBackref { fleet: FleetId, ship: ShipId },
    /// The ship's back-reference names a fleet that does not list it.
    BackrefWithoutMembership { ship: ShipId, fleet: FleetId },
    /// The fleet lists a ship of another country.
    ForeignMember { fleet: FleetId, ship: ShipId },
    /// A sunk ship is still a fleet member.
    SunkInFleet { ship: ShipId, fleet: FleetId },
    /// `next_ship_id` would hand out an id that already exists.
    StaleShipIdGenerator { next: u64, max_known: u64 },
    /// `next_fleet_id` would hand out an id that already exists.
    StaleFleetIdGenerator { next: u64, max_known: u64 },
}

/// The data a caller supplies to register one ship.
#[derive(Debug, Clone)]
pub struct ShipDraft {
    pub owner: u16,
    pub class: String,
    pub role: ShipRole,
    pub hull: String,
    pub variant: Option<(String, String)>,
    pub name: String,
    /// `Some(fleet)` puts the ship in that fleet, `None` in the reserve pool.
    pub fleet: Option<FleetId>,
    pub home_port: Option<u32>,
    pub hp: f32,
    pub hp_max: f32,
    pub experience: f32,
    pub pride: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RegisterError {
    IdExhausted,
    InvalidHp { hp: f32, hp_max: f32 },
    InvalidHpMax(f32),
    InvalidExperience(f32),
    UnknownFleet(FleetId),
    ForeignFleet(FleetId),
}

impl std::fmt::Display for RegisterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RegisterError::IdExhausted => write!(f, "ship identity space exhausted"),
            RegisterError::InvalidHp { hp, hp_max } => write!(f, "invalid hp {hp}/{hp_max}"),
            RegisterError::InvalidHpMax(v) => write!(f, "invalid hp max {v}"),
            RegisterError::InvalidExperience(v) => write!(f, "invalid experience {v}"),
            RegisterError::UnknownFleet(f0) => write!(f, "unknown fleet {f0}"),
            RegisterError::ForeignFleet(f0) => write!(f, "fleet {f0} belongs to another country"),
        }
    }
}

/// One ship to sink and (optionally) the country that killed it, for the record.
#[derive(Debug, Clone, Copy)]
pub struct SinkRequest {
    pub ship: ShipId,
    pub by: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkError {
    UnknownShip(ShipId),
    AlreadySunk(ShipId),
    DuplicateRequest(ShipId),
}

/// Errors of [`ShipRuntime::apply_combat_outcomes`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CombatApplyError {
    UnknownShip(ShipId),
    AlreadySunk(ShipId),
    DuplicateShip(ShipId),
    /// A ship gaining HP, or a negative/non-finite HP, is not a battle result.
    ImpossibleHp {
        ship: ShipId,
        hp: f32,
        hp_max: f32,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CombatApplied {
    pub damaged: u32,
    pub sunk: u32,
}

// ---------------------------------------------------------------------------
// Transfer plans
// ---------------------------------------------------------------------------

/// One step of a fleet composition / split / transfer plan.
#[derive(Debug, Clone, PartialEq)]
pub enum TransferStep {
    /// Creates the named empty fleet (a split target). The id must be the one
    /// [`ShipRuntime::peek_next_fleet_id`] handed out when the plan was built.
    CreateFleet {
        fleet: FleetId,
        name: String,
        base: Option<u32>,
    },
    ToFleet {
        ship: ShipId,
        fleet: FleetId,
    },
    ToReserve {
        ship: ShipId,
    },
}

#[derive(Debug, Clone)]
pub struct TransferPlan {
    /// The country issuing the plan; every moved ship and target fleet must
    /// belong to it (foreign ships and fleets are refused).
    pub owner: u16,
    pub steps: Vec<TransferStep>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferError {
    UnknownShip(ShipId),
    UnknownFleet(FleetId),
    /// A ship another country holds may not be transferred by this plan.
    ForeignShip(ShipId),
    ForeignFleet(FleetId),
    /// Sunk ships stay sunk; they cannot be moved.
    SunkShip(ShipId),
    /// The plan moves one ship twice.
    DuplicateShip(ShipId),
    /// A `CreateFleet` step names an id the runtime will not hand out.
    StaleFleetId(FleetId),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferSummary {
    pub fleets_created: u32,
    pub ships_moved: u32,
}

// ---------------------------------------------------------------------------
// Repair
// ---------------------------------------------------------------------------

/// What the caller (later: the `World`) supplies about repair capacity. The
/// runtime never invents dockyard or naval-base numbers.
pub trait RepairEnvironment {
    /// Total repair capability units `owner` can spend today (e.g. naval-base
    /// levels available for repairs, possibly weighted with dockyards).
    fn capability(&self, owner: u16) -> f32;
    /// Whether `province` is a port `owner` (or an ally) controls and that can
    /// repair; `Unknown` must not be reported as `True`.
    fn port_state(&self, owner: u16, province: u32) -> Tristate;
}

/// Named repair-rule parameters. Sources and approximations:
/// - `capability_per_ship`: engine rule, each naval-base level repairs one ship
///   at a time.
/// - `daily_repair_frac`: `NAVALBASE_REPAIR_MULT = 0.05` ??5% of the ship's
///   max strength per day in a capable port. Approximation: vanilla also adds
///   dockyard-driven repair (`BASE_FACTORY_REPAIR`); that contribution is the
///   caller's capability figure, not a second formula here.
#[derive(Debug, Clone, Copy)]
pub struct RepairRules {
    pub capability_per_ship: f32,
    pub daily_repair_frac: f32,
}

impl Default for RepairRules {
    fn default() -> Self {
        RepairRules { capability_per_ship: 1.0, daily_repair_frac: 0.05 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepairSkip {
    UnknownShip,
    ForeignShip,
    /// Sunk ships are never repaired.
    Sunk,
    Undamaged,
    /// The ship has no home port to repair in.
    NoPort,
    /// The adapter reports the port as not usable.
    PortUnavailable,
    /// The adapter could not tell; repair is refused (fail closed).
    PortUnknown,
    NoCapability,
    DuplicateRequest,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepairAssignment {
    pub ship: ShipId,
    pub hp_repaired: f32,
    pub capability_used: f32,
}

#[derive(Debug, Clone)]
pub struct RepairPlan {
    pub owner: u16,
    pub day: u32,
    pub assignments: Vec<RepairAssignment>,
    pub skipped: Vec<(ShipId, RepairSkip)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RepairApplyError {
    UnknownShip(ShipId),
    ForeignShip(ShipId),
    SunkShip(ShipId),
    /// A repair larger than the ship's max HP (a stale or forged plan).
    ImpossibleRepair {
        ship: ShipId,
        hp_repaired: f32,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RepairSummary {
    pub ships_repaired: u32,
    pub fully_repaired: u32,
    pub hp_restored: f32,
}

// ---------------------------------------------------------------------------
// OOB ingestion report
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct OobSkip {
    pub ship: String,
    pub reason: String,
}

/// Everything [`ShipRuntime::instantiate_naval_oob_with_resolver`] did, including every ship
/// it refused: the diagnostic record for the OOB load.
#[derive(Debug, Clone, Default)]
pub struct OobReport {
    pub fleets: Vec<(FleetId, String)>,
    /// Exact OOB parent grouping of newly created physical task-force IDs.
    /// Names need not be unique and never act as identity keys.
    pub parent_fleets: Vec<(String, Vec<FleetId>)>,
    pub registered: Vec<ShipId>,
    pub skipped: Vec<OobSkip>,
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// Snapshot (module-local binary format, embedded by the current world save)
// ---------------------------------------------------------------------------

/// Module-local snapshot format version. Independent of `save::VERSION`.
/// Format 2 stores only current physical ship and fleet records.
pub const SNAPSHOT_FORMAT: u32 = 2;

#[derive(Debug, Clone, PartialEq)]
pub enum RestoreError {
    BadMagic,
    UnsupportedFormat(u32),
    /// The byte stream ended in the middle of a record.
    Truncated {
        field: &'static str,
    },
    /// Extra bytes after the last record.
    TrailingBytes(usize),
    DuplicateShip(ShipId),
    DuplicateFleet(FleetId),
    /// The snapshot failed its structural validation (see the payload).
    Invalid(RuntimeViolation),
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RestoreError::BadMagic => write!(f, "not a ship runtime snapshot"),
            RestoreError::UnsupportedFormat(v) => write!(f, "unsupported snapshot format {v}"),
            RestoreError::Truncated { field } => write!(f, "snapshot truncated in {field}"),
            RestoreError::TrailingBytes(n) => write!(f, "{n} trailing bytes after snapshot"),
            RestoreError::DuplicateShip(s) => write!(f, "duplicate ship {s}"),
            RestoreError::DuplicateFleet(f0) => write!(f, "duplicate fleet {f0}"),
            RestoreError::Invalid(v) => write!(f, "invalid snapshot: {v}"),
        }
    }
}

impl std::fmt::Display for SinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SinkError::UnknownShip(s) => write!(f, "unknown ship {s}"),
            SinkError::AlreadySunk(s) => write!(f, "ship {s} is already sunk"),
            SinkError::DuplicateRequest(s) => write!(f, "duplicate request for {s}"),
        }
    }
}

impl std::fmt::Display for TransferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransferError::UnknownShip(s) => write!(f, "unknown ship {s}"),
            TransferError::UnknownFleet(f0) => write!(f, "unknown fleet {f0}"),
            TransferError::ForeignShip(s) => write!(f, "ship {s} belongs to another country"),
            TransferError::ForeignFleet(f0) => write!(f, "fleet {f0} belongs to another country"),
            TransferError::SunkShip(s) => write!(f, "ship {s} is sunk"),
            TransferError::DuplicateShip(s) => write!(f, "ship {s} appears twice in the plan"),
            TransferError::StaleFleetId(f0) => write!(f, "fleet id {f0} is not the next free id"),
        }
    }
}

impl std::fmt::Display for RepairSkip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            RepairSkip::UnknownShip => "unknown ship",
            RepairSkip::ForeignShip => "ship belongs to another country",
            RepairSkip::Sunk => "ship is sunk",
            RepairSkip::Undamaged => "ship is undamaged",
            RepairSkip::NoPort => "ship has no port",
            RepairSkip::PortUnavailable => "port is not usable",
            RepairSkip::PortUnknown => "port eligibility unknown",
            RepairSkip::NoCapability => "no repair capability left",
            RepairSkip::DuplicateRequest => "ship nominated twice",
        };
        f.write_str(text)
    }
}

impl std::fmt::Display for RepairApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RepairApplyError::UnknownShip(s) => write!(f, "unknown ship {s}"),
            RepairApplyError::ForeignShip(s) => write!(f, "ship {s} belongs to another country"),
            RepairApplyError::SunkShip(s) => write!(f, "ship {s} is sunk"),
            RepairApplyError::ImpossibleRepair { ship, hp_repaired } => {
                write!(f, "repair of {hp_repaired} hp exceeds what {ship} can take")
            }
        }
    }
}

pub struct ShipRuntimeSnapshot {
    pub bytes: Vec<u8>,
}

impl ShipRuntimeSnapshot {
    /// The validated runtime this snapshot encodes.
    pub fn restore(&self) -> Result<ShipRuntime, RestoreError> {
        ShipRuntime::restore(&self.bytes)
    }
}

/// Convenience wrapper so callers can read OOB files without importing the
/// catalog module themselves.
pub fn load_naval_oob_file(path: &std::path::Path) -> std::io::Result<crate::naval_ship_catalog::NavalOobFile> {
    catalog_load_naval_oob_file(path)
}

impl std::fmt::Display for RuntimeViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RuntimeViolation::InvalidHp { ship, hp, hp_max } => write!(f, "{ship}: hp {hp} outside 0..={hp_max}"),
            RuntimeViolation::InvalidHpMax { ship, hp_max } => write!(f, "{ship}: hp max {hp_max}"),
            RuntimeViolation::InvalidExperience { ship, experience } => write!(f, "{ship}: experience {experience}"),
            RuntimeViolation::SunkWithoutDay { ship } => write!(f, "{ship}: sunk without a day"),
            RuntimeViolation::SunkDayOnLiveShip { ship } => write!(f, "{ship}: live with a sinking day"),
            RuntimeViolation::RepairingWithoutPort { ship } => write!(f, "{ship}: repairing without a port"),
            RuntimeViolation::DanglingFleetRef { ship, fleet } => write!(f, "{ship}: fleet {fleet} does not exist"),
            RuntimeViolation::DanglingMember { fleet, ship } => write!(f, "{fleet}: member {ship} does not exist"),
            RuntimeViolation::MemberWithoutBackref { fleet, ship } => write!(f, "{fleet}: member {ship} points elsewhere"),
            RuntimeViolation::BackrefWithoutMembership { ship, fleet } => write!(f, "{ship}: points at {fleet}, not listed there"),
            RuntimeViolation::ForeignMember { fleet, ship } => write!(f, "{fleet}: foreign member {ship}"),
            RuntimeViolation::SunkInFleet { ship, fleet } => write!(f, "{ship}: sunk but in fleet {fleet}"),
            RuntimeViolation::StaleShipIdGenerator { next, max_known } => {
                write!(f, "ship id generator behind (next {next}, max {max_known})")
            }
            RuntimeViolation::StaleFleetIdGenerator { next, max_known } => {
                write!(f, "fleet id generator behind (next {next}, max {max_known})")
            }
        }
    }
}

mod ops;
mod registry;
mod snapshot;

#[cfg(test)]
mod tests;
