//! Aircraft service runtime: named aircraft models on actual wings.
//!
//! Closes the gap between the aircraft designer and the air combat it feeds:
//! a named model (`EquipmentDesign`, stable design id) that entered a country's
//! stock through production or a script reward can be *assigned* to specific
//! wings, fly as its own sortie group with its own recorded attributes
//! (`air_attack` / `air_defence` / `air_agility` / `maximum_speed`), take losses
//! on the batch that actually flew, and be replenished from the stock that
//! actually holds it. Planes with no known model (legacy aggregate production,
//! old saves) are kept as explicit *anonymous* batches ??never given an
//! invented model id.
//!
//! The ledger is a **subset of the engine's existing aggregates**, never extra
//! stock: for every country and role,
//! `ledger stock + 峉 wing batches ??role_total(owner, role)`, where
//! `role_total` is the caller's authority (`World::fighters`/`cas`/`bombers`/`scouts`/`transports`
//! as reported by the adapter). No operation mints, splits or duplicates a
//! plane: intake grows stock, assignment moves stock to a wing, losses destroy
//! batch planes without returning them to stock, and every mutating operation
//! validates completely before changing anything (a refusal leaves the whole
//! ledger untouched).
//!
//! The module is independent of `World`, the script engine and the binary save
//! format, like `operative_recruitment_runtime` before it. Everything the
//! engine knows is supplied through the [`ServiceModelSource`] adapter (to be
//! implemented over `World` at integration time, see
//! `docs/air.md#aircraft-ledger`); tests use fixture adapters.
//! Design source country and holding country are kept apart: the model's
//! `creator` comes from the adapter, while every ledger entry records its
//! holder (`owner`) explicitly.
//!
//! Rules and documented approximations (vanilla keeps no per-wing model
//! bookkeeping to copy):
//! - **Sortie apportionment.** A wing's sortie count
//!   (`sortie_planes(count, efficiency)`, computed by the caller) is split
//!   across its model batches by largest remainder: each batch gets
//!   `floor(count ? efficiency / 100)` and the deficit (at most batch count ??1)
//!   goes one each to the batches with the largest remainders, ties by model
//!   id ascending, anonymous last. Batch sortie counts therefore sum exactly
//!   to the wing's sortie count, deterministically, in integer arithmetic.
//! - **Escort draw order.** When a side's air-superiority fighters escort its
//!   strike planes, the escort requirement is drawn from the
//!   air-superiority *groups in caller order* until filled (the generalized
//!   settlement in `sim::air_combat::settle_groups`); one group per role
//!   reproduces the previous behaviour exactly.
//! - **Trim rule.** When the engine shrinks a wing without model knowledge
//!   (`reconcile_forces`, capitulation), the caller trims the assignment to
//!   the wing's new count; the ledger removes planes from the anonymous batch
//!   first, then named batches by model id ascending. This is an engine
//!   approximation, not a game rule.
//!
//! Persistence: [`AircraftServiceLedger::snapshot`] / [`restore`] carry the
//! whole ledger and are validated completely before anything is built
//! (counts positive, ids unique, no reserved owner, no duplicate batch or
//! stock key); a damaged snapshot is refused as a whole.
// Service mutations carry the full owner/model/slot identity, matching the Core call sites.
#![allow(clippy::too_many_arguments)]

pub mod hour_records;
mod save;
pub mod wing_policy;
use std::collections::{BTreeMap, BTreeSet};

mod errors;
mod ledger;
mod ledger_properties;
mod snapshot;
pub use errors::*;
pub use snapshot::*;

/// The service ledger for all countries: stock per country and wing
/// assignments by stable wing id. Batches never exceed what the engine
/// reports (see the module header).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AircraftServiceLedger {
    stock: BTreeMap<u16, CountryStock>,
    wings: BTreeMap<u32, WingAssignment>,
    origins: BTreeMap<(u16, Option<u32>, u32, u16), u32>,
    properties: BTreeMap<PropertyKey, u32>,
}

/// One batch of a wing's sortie, as built for the generalized settlement:
/// planes of one model (or anonymous) with their own attributes. `planes` is
/// the *effective* (efficiency-scaled) count, the same number
/// `sim::air_combat::sortie_planes` produces for the wing as a whole.
#[derive(Clone, Debug, PartialEq)]
pub struct SortieBatch {
    /// `None` = the wing's anonymous batch.
    pub model: Option<u32>,
    pub role: ServiceRole,
    pub planes: u32,
    pub stats: ServiceStats,
    /// Whether the model's configuration states `air_attack` (a legal 0.0 is
    /// still stated). Anonymous batches copy the adapter's answer for the
    /// representative model.
    pub attack_stated: bool,
}

/// A validated replenishment plan: the exact draws to commit. Produced by
/// [`AircraftServiceLedger::replenish_preview`]; committed with
/// [`AircraftServiceLedger::replenish_commit`], which re-validates everything
/// so a stale plan (stock moved after the preview) is refused with the
/// concrete reason instead of going negative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplenishPlan {
    pub owner: u16,
    pub wing: u32,
    pub role: ServiceRole,
    /// `(None, count)` = anonymous draw, then named draws by model id.
    pub draws: Vec<(Option<u32>, u32)>,
    pub added: u32,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod property_tests;
