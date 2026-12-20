//! Calls and wall time of a few hot supply/fuel steps, summed over threads
//! (profiling only; never read by the simulation).
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
mod thread_cycles;
use thread_cycles::{CycleError, CycleStart};

type CycleFinish = fn(CycleStart) -> Result<u64, CycleError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThreadCycleErrorReason {
    Os,
    CounterReversed,
    ThreadChanged,
    Unsupported,
}
impl ThreadCycleErrorReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Os => "os",
            Self::CounterReversed => "counter_reversed",
            Self::ThreadChanged => "thread_changed",
            Self::Unsupported => "unsupported",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadCycleErrorCount {
    pub reason: ThreadCycleErrorReason,
    pub os_code: Option<u32>,
    pub calls: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadCycleScope {
    pub key: &'static str,
    pub valid_calls: u64,
    pub invalid_calls: u64,
    /// None means no successful pair; Some(0) is a successful zero delta.
    pub cycles: Option<u64>,
    pub errors: Vec<ThreadCycleErrorCount>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadCycleSnapshot {
    pub runtime: Vec<ThreadCycleScope>,
    pub named: Vec<ThreadCycleScope>,
}
#[derive(Default)]
struct CycleTotals {
    valid_calls: u64,
    invalid_calls: u64,
    cycles: u64,
    errors: std::collections::BTreeMap<(ThreadCycleErrorReason, Option<u32>), u64>,
}
impl CycleTotals {
    const fn new() -> Self {
        Self { valid_calls: 0, invalid_calls: 0, cycles: 0, errors: std::collections::BTreeMap::new() }
    }
    fn record(&mut self, result: Result<u64, CycleError>) {
        match result {
            Ok(cycles) => {
                self.valid_calls += 1;
                self.cycles += cycles;
            }
            Err(error) => {
                self.invalid_calls += 1;
                let key = match error {
                    CycleError::Os(code) => (ThreadCycleErrorReason::Os, Some(code)),
                    CycleError::CounterReversed => (ThreadCycleErrorReason::CounterReversed, None),
                    CycleError::ThreadChanged => (ThreadCycleErrorReason::ThreadChanged, None),
                    CycleError::Unsupported => (ThreadCycleErrorReason::Unsupported, None),
                };
                *self.errors.entry(key).or_default() += 1;
            }
        }
    }
    fn observed(&self) -> bool {
        self.valid_calls != 0 || self.invalid_calls != 0
    }
    fn snapshot(self, key: &'static str) -> ThreadCycleScope {
        ThreadCycleScope {
            key,
            valid_calls: self.valid_calls,
            invalid_calls: self.invalid_calls,
            cycles: (self.valid_calls > 0).then_some(self.cycles),
            errors: self.errors.into_iter().map(|((reason, os_code), calls)| ThreadCycleErrorCount { reason, os_code, calls }).collect(),
        }
    }
}
fn cycle_start(enabled: bool, start: impl FnOnce() -> CycleStart) -> Option<CycleStart> {
    enabled.then(start)
}
/// Configure before simulation; never change either profile flag during a sample.
pub fn thread_cpu_requested() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("AOWW_THREAD_CPU_PROFILE").as_deref() == Ok("1"))
}
pub fn thread_cpu_enabled() -> bool {
    runtime_enabled() && thread_cpu_requested()
}
pub const fn thread_cpu_supported() -> bool {
    cfg!(windows)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hot {
    /// `refresh_ground_supply_at`: rail capacity, nodes and both allocations.
    GroundSupply,
    /// `supply_seeds` for the fuel reach map.
    FuelSeeds,
    /// Spreading every fuel source into the reach map.
    FuelReach,
    /// The hourly fuel cache reusing its reach map (count only).
    FuelReachHit,
    /// `spread_flow` calls (count only).
    Spread,
    /// `prepare_unit_fuel_hour_with_reach`.
    UnitFuel,
    /// Building a supply distribution graph.
    Graph,
    /// One root's widest routes.
    Widest,
    /// One shared-budget allocation.
    Allocate,
    /// Railway capacity to hubs.
    RailCapacity,
    /// Widest searches made by allocation rounds (count only).
    RouteBuilt,
    /// Widest searches made by convoy export funding (count only).
    ExportRoute,
    /// Allocation rounds (count only).
    AllocRound,
    /// Allocation proposals (count only).
    Proposal,
    /// Allocation sections: setup, route building, proposals, settlement, invalidation.
    AllocSetup,
    AllocRoutes,
    AllocPropose,
    AllocSettle,
    AllocInvalidate,
    /// Unit fuel sections: buffer reconcile, division requests, fleet requests, repair ships.
    FuelReconcile,
    FuelDivisions,
    FuelFleets,
    FuelRepairShips,
    /// Hourly loop sections: naval steps, air steps, the land batch, deadlines and supply.
    HourNaval,
    HourAir,
    HourBatch,
    HourTail,
    /// Supply network cache hits and rebuilds (count only).
    NetSame,
    NetNew,
}

const N: usize = 29;
pub const HOT: [(Hot, &str); N] = [
    (Hot::GroundSupply, "ground supply"),
    (Hot::FuelSeeds, "fuel seeds"),
    (Hot::FuelReach, "fuel reach spread"),
    (Hot::FuelReachHit, "fuel reach reused"),
    (Hot::Spread, "spread_flow"),
    (Hot::UnitFuel, "unit fuel hour"),
    (Hot::Graph, "graph"),
    (Hot::Widest, "widest"),
    (Hot::Allocate, "allocate"),
    (Hot::RailCapacity, "rail capacity"),
    (Hot::RouteBuilt, "route built"),
    (Hot::ExportRoute, "export route"),
    (Hot::AllocRound, "alloc round"),
    (Hot::Proposal, "proposal"),
    (Hot::AllocSetup, "alloc setup"),
    (Hot::AllocRoutes, "alloc routes"),
    (Hot::AllocPropose, "alloc propose"),
    (Hot::AllocSettle, "alloc settle"),
    (Hot::AllocInvalidate, "alloc invalidate"),
    (Hot::FuelReconcile, "fuel reconcile"),
    (Hot::FuelDivisions, "fuel divisions"),
    (Hot::FuelFleets, "fuel fleets"),
    (Hot::FuelRepairShips, "fuel repair ships"),
    (Hot::HourNaval, "hour naval"),
    (Hot::HourAir, "hour air"),
    (Hot::HourBatch, "hour batch"),
    (Hot::HourTail, "hour tail"),
    (Hot::NetSame, "network reused"),
    (Hot::NetNew, "network built"),
];

static CALLS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static NANOS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];

pub fn count(slot: Hot) {
    if let Some(cell) = CALLS.get(slot as usize) {
        cell.fetch_add(1, Relaxed);
    }
}

/// Times its scope into `slot`.
pub struct Timed(Hot, Instant);
pub fn timed(slot: Hot) -> Timed {
    count(slot);
    Timed(slot, Instant::now())
}
impl Drop for Timed {
    fn drop(&mut self) {
        if let Some(cell) = NANOS.get(self.0 as usize) {
            cell.fetch_add(u64::try_from(self.1.elapsed().as_nanos()).unwrap_or(u64::MAX), Relaxed);
        }
    }
}

#[derive(Default)]
struct NamedRow {
    calls: u64,
    nanos: u64,
    cycles: CycleTotals,
}
type NamedCounters = std::sync::Mutex<std::collections::BTreeMap<&'static str, NamedRow>>;
static NAMED: NamedCounters = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Existing wall scope, plus optional own-thread inclusive cycles. CycleStart
/// makes the guard !Send/!Sync, so its endpoints cannot belong to two threads.
#[allow(dead_code)]
pub struct Named<'a> {
    name: &'static str,
    started: Instant,
    cycles: Option<CycleStart>,
    finish_cycles: CycleFinish,
    counters: &'a NamedCounters,
}
impl<'a> Named<'a> {
    fn start(counters: &'a NamedCounters, name: &'static str, cycles: Option<CycleStart>, finish_cycles: CycleFinish) -> Self {
        Self { name, started: Instant::now(), cycles, finish_cycles, counters }
    }
}
#[allow(dead_code)]
pub fn named(name: &'static str) -> Named<'static> {
    Named::start(&NAMED, name, cycle_start(thread_cpu_enabled(), CycleStart::start), CycleStart::finish)
}
impl Drop for Named<'_> {
    fn drop(&mut self) {
        let ns = u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        // End both measurements before acquiring the existing wall mutex.
        // Parents still include child instrumentation: these are inclusive,
        // not exclusive clocks or a complete accounting of worker CPU.
        let cycles = self.cycles.take().map(self.finish_cycles);
        let mut map = self.counters.lock().unwrap_or_else(|e| e.into_inner());
        let row = map.entry(self.name).or_default();
        row.calls += 1;
        row.nanos += ns;
        if let Some(result) = cycles {
            row.cycles.record(result);
        }
    }
}
fn drain_named(counters: &NamedCounters) -> Vec<(&'static str, u64, Duration)> {
    let mut map = counters.lock().unwrap_or_else(|e| e.into_inner());
    let mut rows: Vec<_> = map
        .iter_mut()
        .filter(|(_, row)| row.calls != 0)
        .map(|(&name, row)| (name, std::mem::take(&mut row.calls), Duration::from_nanos(std::mem::take(&mut row.nanos))))
        .collect();
    map.retain(|_, row| row.cycles.observed());
    rows.sort_by_key(|a| std::cmp::Reverse(a.2));
    rows
}
/// Wall drain never clears cycles not yet drained by the completed sample.
pub fn take_named() -> Vec<(&'static str, u64, Duration)> {
    drain_named(&NAMED)
}
fn drain_named_cycles(counters: &NamedCounters) -> Vec<ThreadCycleScope> {
    let mut map = counters.lock().unwrap_or_else(|e| e.into_inner());
    let rows = map
        .iter_mut()
        .filter(|(_, row)| row.cycles.observed())
        .map(|(&name, row)| std::mem::take(&mut row.cycles).snapshot(name))
        .collect();
    map.retain(|_, row| row.calls != 0);
    rows
}

/// (calls, time) per slot since the last take, in `HOT` order.
pub fn take_hot() -> [(u64, Duration); N] {
    std::array::from_fn(|i| {
        CALLS.get(i).zip(NANOS.get(i)).map_or((0, Duration::ZERO), |(c, n)| (c.swap(0, Relaxed), Duration::from_nanos(n.swap(0, Relaxed))))
    })
}

/// Optional coarse runtime localization. These serial scopes are deliberately
/// separate from the existing always-on supply/fuel counters and named mutex.
#[derive(Clone, Copy)]
pub enum RuntimeKey {
    TailDeadlines,
    TailSupply,
    TailNextBatch,
    NavalNavigation,
    NavalSearchOperations,
    CountryAI,
    CountryFocusResearch,
    CountryCallbacks,
}
const RUNTIME_N: usize = 8;
pub const RUNTIME_KEYS: [(RuntimeKey, &str); RUNTIME_N] = [
    (RuntimeKey::TailDeadlines, "tail_deadlines"),
    (RuntimeKey::TailSupply, "tail_supply"),
    (RuntimeKey::TailNextBatch, "tail_next_batch"),
    (RuntimeKey::NavalNavigation, "naval_navigation"),
    (RuntimeKey::NavalSearchOperations, "naval_search_operations"),
    (RuntimeKey::CountryAI, "country_ai"),
    (RuntimeKey::CountryFocusResearch, "country_focus_research"),
    (RuntimeKey::CountryCallbacks, "country_callbacks"),
];

/// Configure before the first simulation call. A process never changes mode
/// midway through a sample; even "0" leaves the extra clocks disabled.
pub fn runtime_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("AOWW_RUNTIME_PROFILE").as_deref() == Ok("1"))
}

struct RuntimeCounters {
    calls: [AtomicU64; RUNTIME_N],
    nanos: [AtomicU64; RUNTIME_N],
}
impl RuntimeCounters {
    const fn new() -> Self {
        Self { calls: [const { AtomicU64::new(0) }; RUNTIME_N], nanos: [const { AtomicU64::new(0) }; RUNTIME_N] }
    }
    fn take(&self) -> [(u64, u64); RUNTIME_N] {
        std::array::from_fn(|i| self.calls.get(i).zip(self.nanos.get(i)).map_or((0, 0), |(c, n)| (c.swap(0, Relaxed), n.swap(0, Relaxed))))
    }
    fn record(&self, key: RuntimeKey, ns: u64) {
        if let Some(c) = self.calls.get(key as usize) {
            c.fetch_add(1, Relaxed);
        }
        if let Some(n) = self.nanos.get(key as usize) {
            n.fetch_add(ns, Relaxed);
        }
    }
}
static RUNTIME: RuntimeCounters = RuntimeCounters::new();

struct RuntimeCycleCounters {
    rows: [std::sync::Mutex<CycleTotals>; RUNTIME_N],
}
impl RuntimeCycleCounters {
    const fn new() -> Self {
        Self { rows: [const { std::sync::Mutex::new(CycleTotals::new()) }; RUNTIME_N] }
    }
    fn record(&self, key: RuntimeKey, result: Result<u64, CycleError>) {
        if let Some(row) = self.rows.get(key as usize) {
            row.lock().unwrap_or_else(|e| e.into_inner()).record(result);
        }
    }
    fn take(&self) -> Vec<ThreadCycleScope> {
        RUNTIME_KEYS
            .iter()
            .enumerate()
            .filter_map(|(i, &(_, key))| {
                self.rows.get(i).map(|row| std::mem::take(&mut *row.lock().unwrap_or_else(|e| e.into_inner())).snapshot(key))
            })
            .collect()
    }
}
static RUNTIME_CYCLES: RuntimeCycleCounters = RuntimeCycleCounters::new();

pub struct RuntimeTimed<'a> {
    counters: &'a RuntimeCounters,
    started: Option<(RuntimeKey, Instant)>,
    cycles: Option<CycleStart>,
    finish_cycles: CycleFinish,
    cycle_counters: &'a RuntimeCycleCounters,
}
impl<'a> RuntimeTimed<'a> {
    fn start(counters: &'a RuntimeCounters, key: RuntimeKey, enabled: bool) -> Self {
        Self {
            counters,
            started: enabled.then(|| (key, Instant::now())),
            cycles: None,
            finish_cycles: CycleStart::finish,
            cycle_counters: &RUNTIME_CYCLES,
        }
    }
    fn with_cycles(mut self, counters: &'a RuntimeCycleCounters, cycles: Option<CycleStart>, finish: CycleFinish) -> Self {
        self.cycle_counters = counters;
        self.cycles = if self.started.is_some() { cycles } else { None };
        self.finish_cycles = finish;
        self
    }
}
impl Drop for RuntimeTimed<'_> {
    fn drop(&mut self) {
        // Query before either wall/cycle aggregation. No global mutex is held
        // while querying Windows or executing the profiled code.
        let cycles = self.cycles.take().map(self.finish_cycles);
        if let Some((key, started)) = self.started {
            self.counters.record(key, u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX));
            if let Some(result) = cycles {
                self.cycle_counters.record(key, result);
            }
        }
    }
}
pub fn runtime_timed(key: RuntimeKey) -> RuntimeTimed<'static> {
    let enabled = runtime_enabled();
    let cycles = cycle_start(enabled && thread_cpu_enabled(), CycleStart::start);
    RuntimeTimed::start(&RUNTIME, key, enabled).with_cycles(&RUNTIME_CYCLES, cycles, CycleStart::finish)
}

/// Own-thread inclusive cycles only. Drain after all sample work has joined.
/// Runtime rows retain all eight keys; named rows include observed scopes only.
/// This drain does not clear wall clocks; wall drains do not clear these rows.
pub fn take_thread_cycles() -> ThreadCycleSnapshot {
    ThreadCycleSnapshot { runtime: RUNTIME_CYCLES.take(), named: drain_named_cycles(&NAMED) }
}

/// Raw calls/nanoseconds for one completed sample. Drain only after all work
/// has joined; this pair of relaxed counters is not a concurrent snapshot.
pub fn take_runtime() -> [(u64, u64); RUNTIME_N] {
    RUNTIME.take()
}

#[cfg(test)]
#[path = "hot_profile_runtime_tests.rs"]
mod runtime_tests;

#[cfg(test)]
#[path = "hot_profile_thread_cycle_tests.rs"]
mod thread_cycle_tests;
