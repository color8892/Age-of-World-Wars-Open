//! Size gates of the simulation's parallel paths.
//!
//! A phase splits its work across Rayon workers only when its input is large
//! enough to pay for the hand-off. Every such size threshold is a [`Gate`] in
//! this file, so the cut-offs can be read and tuned in one place.
//!
//! The gates change speed, never results: every parallel path merges in a fixed
//! order and gives the same answer as its serial path. The synthetic test world
//! is far below most gates, so [`force`] (in tests) and `AOWW_FORCE_PARALLEL=1`
//! (in a run, read once at the first gate) open all of them. A forced run must
//! produce the same checksums as a normal one; any difference is a bug in a
//! parallel path. Forcing does not add workers: a phase that also requires more
//! than one thread still runs serially on a one-thread pool.
//!
//! Conditions that guard correctness rather than speed (independent modifier
//! reads, cache bypass, capture mode, "more than one item to split") stay at the
//! call sites and are never forced.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The smallest input for which one phase takes its parallel path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate(usize);

impl Gate {
    #[must_use]
    pub const fn new(min: usize) -> Self {
        Self(min)
    }

    /// The input size at which the gate opens on its own.
    #[must_use]
    pub const fn min(self) -> usize {
        self.0
    }

    /// Whether `len` items take the parallel path (always, while forced).
    #[must_use]
    pub fn open(self, len: usize) -> bool {
        len >= self.0 || forced()
    }

    /// Workers for `len` items when each worker needs `self.min()` of them,
    /// capped at `threads`. While forced, one item per worker is enough.
    #[must_use]
    pub fn workers(self, threads: usize, len: usize) -> usize {
        threads.min(if forced() { len } else { len / self.0.max(1) })
    }
}

static FORCED: AtomicUsize = AtomicUsize::new(0);

fn env_forced() -> bool {
    static ENV: OnceLock<bool> = OnceLock::new();
    *ENV.get_or_init(|| std::env::var("AOWW_FORCE_PARALLEL").as_deref() == Ok("1"))
}

/// Whether every gate is open regardless of input size.
#[must_use]
pub fn forced() -> bool {
    FORCED.load(Ordering::Relaxed) > 0 || env_forced()
}

/// Opens every gate until the guard is dropped. Guards nest; the gates close
/// when the last one is dropped. Set it before entering the worker pool.
#[must_use = "the gates close again when the guard is dropped"]
pub fn force() -> ForceGuard {
    FORCED.fetch_add(1, Ordering::Relaxed);
    ForceGuard { _private: () }
}

/// Keeps the gates forced open; see [`force`].
#[derive(Debug)]
pub struct ForceGuard {
    _private: (),
}

impl Drop for ForceGuard {
    fn drop(&mut self) {
        FORCED.fetch_sub(1, Ordering::Relaxed);
    }
}

// ---- Core: hourly preparation and settlement -------------------------------

/// Air crew and mine settlement run side by side: mine carries plus voyages...
pub const SETTLE_MINE_ROWS: Gate = Gate::new(32);
/// ...and air crews times air wings.
pub const SETTLE_CREW_WORK: Gate = Gate::new(4096);
/// AI border-distance searches that missed the cache.
pub const AI_BORDER_MISSES: Gate = Gate::new(4);
/// Owners with divisions to reinforce.
pub const RECRUIT_OWNERS: Gate = Gate::new(8);
/// States, for the hour's air superiority, penalty and fort reads.
pub const HOUR_PREP_STATES: Gate = Gate::new(192);
/// Divisions, for the hour's fuel and issued-equipment reads.
pub const HOUR_PREP_FUEL_DIVISIONS: Gate = Gate::new(4096);
/// Fleets and air wings, for CAS sources beside the naval shore snapshot.
pub const HOUR_PREP_SUPPORT_FLEETS: Gate = Gate::new(128);
pub const HOUR_PREP_SUPPORT_WINGS: Gate = Gate::new(128);
/// Divisions, for land modifiers beside logistics and support (with a front).
pub const HOUR_PREP_DIVISIONS: Gate = Gate::new(128);
/// Divisions, for reinforcement rates beside named combat overrides.
pub const AIR_SUPPORT_CACHE_DIVISIONS: Gate = Gate::new(256);
/// State rows of the query snapshot's resource totals.
pub const QUERY_STATE_RESOURCES: Gate = Gate::new(128);

// ---- Economy and supply ----------------------------------------------------

/// Divisions, for hourly supply demand beside the ground refresh check.
pub const SUPPLY_HOURLY_DIVISIONS: Gate = Gate::new(1024);
/// Supply demand rows, for the land network beside the demand pass.
pub const GROUND_REFRESH_DEMAND: Gate = Gate::new(4096);
/// Sea supply shipments, for sea deliveries beside their cached dependencies.
pub const GROUND_REFRESH_SEA_SHIPMENTS: Gate = Gate::new(64);
/// Import roots per worker of the domestic route-capacity pass.
pub const DOMESTIC_ROOTS_PER_WORKER: Gate = Gate::new(96);
/// Active node sources, for memoised distribution nodes.
pub const DOMESTIC_MEMO_SOURCES: Gate = Gate::new(128);
/// Active node sources, for distribution nodes without a memo.
pub const DOMESTIC_NODE_SOURCES: Gate = Gate::new(16);
/// Divisions, for per-division supply requests.
pub const DOMESTIC_REQUEST_DIVISIONS: Gate = Gate::new(4096);
/// Supply route groups that missed the cache.
pub const ROUTE_UPDATE_MISSES: Gate = Gate::new(8);
/// Divisions per worker of the template combat rows.
pub const EQUIPMENT_COMBAT_DIVISIONS_PER_WORKER: Gate = Gate::new(96);
/// Divisions, for frozen issued-equipment requirements.
pub const ISSUED_LEDGER_DIVISIONS: Gate = Gate::new(4096);
/// Living countries, for daily production.
pub const PRODUCTION_COUNTRIES: Gate = Gate::new(16);
/// Fuel reach seeds.
pub const FUEL_REACH_SEEDS: Gate = Gate::new(16);

// ---- Intelligence ----------------------------------------------------------

/// Observer and target pairs, for the prepared intel search.
pub const INTEL_SEARCH_PAIRS: Gate = Gate::new(8);

// ---- Naval and air ---------------------------------------------------------

/// Fleets, for the hourly fleet composition refresh.
pub const FLEET_REFRESH: Gate = Gate::new(512);
/// Air wings, for mission footprints.
pub const AIR_FOOTPRINT_WINGS: Gate = Gate::new(128);
/// Air wings, for an air mission assessment batch.
pub const AIR_ASSESSMENT_WINGS: Gate = Gate::new(128);
/// Air wings, for airport fuel requests (they also resolve models and bases).
pub const AIRPORT_FUEL_WINGS: Gate = Gate::new(64);
/// Naval zones with candidate ships...
pub const NAVAL_ZONE_ZONES: Gate = Gate::new(4);
/// ...or candidate ships in all those zones.
pub const NAVAL_ZONE_SHIPS: Gate = Gate::new(96);
/// Fleets, for mission mastery beside mission experience and zones.
pub const NAVAL_MASTERY_FLEETS: Gate = Gate::new(32);
/// Fleets, for naval spotting target identification.
/// Serial at 80 fleets (own data, 20x forces), where waking the pool cost
/// more than it saved; the original data's 151 fleets stay parallel.
pub const SPOTTING_FLEETS: Gate = Gate::new(128);
/// Search targets for grouped naval search inputs...
pub const SEARCH_TARGETS: Gate = Gate::new(128);
/// ...or observer and target pairs over all targets (about two per target;
/// 160 pairs at 80 fleets stay serial, as for [`SPOTTING_FLEETS`]).
pub const SEARCH_OBSERVERS: Gate = Gate::new(256);
/// Sea supply shipments, for exporter funding.
pub const SEA_EXPORT_SHIPMENTS: Gate = Gate::new(64);
/// Ships, for repair candidates.
pub const REPAIR_SHIPS: Gate = Gate::new(512);
/// Active air wings, for aircraft service losses.
pub const AIRCRAFT_LOSS_WINGS: Gate = Gate::new(64);
/// Available ships, for naval wear exposure.
pub const NAVAL_WEAR_SHIPS: Gate = Gate::new(192);
/// Air wings, for training plans.
pub const AIR_TRAINING_WINGS: Gate = Gate::new(128);
/// Candidate ships, for the naval search stats cache.
pub const NAVAL_SEARCH_STATS_SHIPS: Gate = Gate::new(192);
/// Fleets, for naval route planning.
pub const NAVAL_ROUTE_FLEETS: Gate = Gate::new(64);
/// Air wings, for air combat contacts and wing projections.
pub const AIR_COMBAT_WINGS: Gate = Gate::new(128);
/// Zone and country fighter rows, for zone air superiority.
pub const AIR_SUPERIORITY_ZONES: Gate = Gate::new(16);
/// Chasing ships, for naval chase movement.
pub const NAVAL_CHASE_SHIPS: Gate = Gate::new(48);
/// Owners, for active radar stations.
pub const RADAR_OWNERS: Gate = Gate::new(16);
/// Zone and owner keys, for air detection.
pub const AIR_DETECTION_KEYS: Gate = Gate::new(16);

// ---- Land --------------------------------------------------------------------

/// Countries, for CAS damage modifier reads.
pub const CAS_COUNTRIES: Gate = Gate::new(48);
/// Countries, for hourly intel modifier reads.
pub const LAND_INTEL_COUNTRIES: Gate = Gate::new(48);
/// Divisions, for hourly reinforcement rates.
pub const LAND_REINFORCE_DIVISIONS: Gate = Gate::new(4096);
/// Pending divisions, for unit fuel cache probes.
pub const UNIT_FUEL_PENDING: Gate = Gate::new(4096);
/// Divisions, for unit fuel request bases.
pub const UNIT_FUEL_DIVISIONS: Gate = Gate::new(4096);
/// Divisions, for chunked unit fuel evaluation and ratios: more than one chunk
/// (`DIVISION_FUEL_CHUNK` in `aoww-sim-land`, 256).
pub const UNIT_FUEL_CHUNKED_DIVISIONS: Gate = Gate::new(257);
/// Divisions and fleets, for fleet fuel beside division fuel...
pub const UNIT_FUEL_OVERLAP_DIVISIONS: Gate = Gate::new(512);
pub const UNIT_FUEL_OVERLAP_FLEETS: Gate = Gate::new(64);
/// ...or fleets alone.
pub const UNIT_FUEL_FLEETS: Gate = Gate::new(256);
/// Unit fuel requests, for request grouping.
pub const UNIT_FUEL_REQUESTS: Gate = Gate::new(4096);
/// Unit fuel requests, for refill plans by owner.
pub const UNIT_FUEL_REFILLS: Gate = Gate::new(4096);
/// Fleets, for fleet mission fuel ratios.
pub const FLEET_FUEL_RATIO_FLEETS: Gate = Gate::new(192);
/// Fleets, for fleet fuel activity plans.
pub const FLEET_FUEL_ACTIVITY_FLEETS: Gate = Gate::new(64);
/// Divisions, for land movement.
pub const MOVEMENT_DIVISIONS: Gate = Gate::new(256);
/// Divisions from which movement splits into four ranges per worker, so idle
/// workers can steal from large armies.
pub const MOVEMENT_FINE_DIVISIONS: Gate = Gate::new(4096);
/// Combat jobs and adjacent stack entries, for weighted combat batches...
pub const COMBAT_WEIGHTED_JOBS: Gate = Gate::new(32);
pub const COMBAT_WEIGHTED_STACKS: Gate = Gate::new(4096);
/// ...of which this many jobs also estimate their weights in parallel.
pub const COMBAT_ESTIMATE_JOBS: Gate = Gate::new(512);
/// Combat jobs, for evenly chunked combat.
pub const COMBAT_CHUNKED_JOBS: Gate = Gate::new(128);
/// Order field keys.
pub const ORDER_FIELDS: Gate = Gate::new(8);
/// Divisions, for roster totals, index and reserves (with a front).
pub const ROSTER_DIVISIONS: Gate = Gate::new(512);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gate_opens_at_its_size_or_while_forced() {
        let gate = Gate::new(16);
        assert!(!gate.open(15) || forced());
        assert!(gate.open(16));
        {
            let _outer = force();
            let _inner = force();
            assert!(gate.open(0));
            assert_eq!(gate.workers(8, 3), 3);
        }
        assert_eq!(Gate::new(96).workers(8, 96 * 3 + 5), 3);
    }
}
