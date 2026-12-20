//! Physical cargo records: sea routes, lend-lease and market shipments at
//! sea, overseas supply convoys, donated missile origin chains and train model
//! lots, with their save encoding and the pure lot arithmetic. Core plans the
//! routes, loads, sails, sinks and unloads the cargo.

use crate::lots::{BatchModel, EquipmentBatchKey, EquipmentLots, KINDS};
use aoww_save::{Bin, Saveable};

// ---- Sea routes.

/// A convoy route between two coastal provinces.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeaRoute {
    /// Coastal endpoints plus the intervening sea provinces, in travel order.
    pub provinces: Vec<u32>,
    pub distance_m: u64,
}

// ---- Donated missile origin chains.

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MissileOriginLot {
    pub chain: Vec<u16>,
    pub count: u32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MissileOriginPool {
    pub owner: u16,
    pub model: u32,
    pub lots: Vec<MissileOriginLot>,
}
pub fn lot_total(lots: &[MissileOriginLot]) -> u64 {
    lots.iter().map(|l| l.count as u64).sum()
}
pub fn merge_lots(lots: &mut Vec<MissileOriginLot>, added: Vec<MissileOriginLot>) {
    for lot in added {
        if lot.count == 0 {
            continue;
        }
        match lots.binary_search_by(|l| l.chain.cmp(&lot.chain)) {
            Ok(i) => {
                if let Some(existing) = lots.get_mut(i) {
                    existing.count = existing.count.saturating_add(lot.count);
                }
            }
            Err(i) => lots.insert(i, lot),
        }
    }
}
/// Domestic first, then lexicographic chain order: deterministic physical selection,
/// explicitly an engine allocation rule rather than a verified native donor tie-break.
pub fn draw_lots(lots: &mut Vec<MissileOriginLot>, held: u32, want: u32) -> Vec<MissileOriginLot> {
    let domestic = u64::from(held).saturating_sub(lot_total(lots));
    let mut left = u64::from(want).saturating_sub(domestic);
    let mut selected = Vec::new();
    for l in lots.iter_mut() {
        let n = aoww_save::cast::to_u32(left.min(u64::from(l.count)));
        if n > 0 {
            selected.push(MissileOriginLot { chain: l.chain.clone(), count: n });
            l.count -= n;
            left -= u64::from(n);
        }
    }
    lots.retain(|l| l.count > 0);
    selected
}
/// A recycled country index cannot keep identifying a historical donor. Remove that
/// ancestor, preserve the remaining real chain, and treat a chain reduced to its owner
/// as uncredited stock. No quantity changes and no new donor are invented.
pub fn remove_ancestor(lots: &mut Vec<MissileOriginLot>, country: u16) {
    let mut kept = Vec::new();
    for mut lot in std::mem::take(lots) {
        lot.chain.retain(|&c| c != country);
        lot.chain.dedup();
        if lot.chain.len() >= 2 {
            merge_lots(&mut kept, vec![lot]);
        }
    }
    *lots = kept;
}
pub fn lots_valid(lots: &[MissileOriginLot], owner: u16, held: u64, nc: usize) -> bool {
    lots.iter().zip(lots.iter().skip(1)).all(|(a, b)| a.chain < b.chain)
        && lot_total(lots) <= held
        && lots.iter().all(|l| {
            l.count > 0
                && l.chain.len() >= 2
                && l.chain.last() == Some(&owner)
                && l.chain.iter().all(|&c| usize::from(c) < nc)
                && l.chain.iter().zip(l.chain.iter().skip(1)).all(|(a, b)| a != b)
        })
}
/// Proportional integer survival within an actual model; fractional ties use chain order.
pub fn surviving_lots(lots: &[MissileOriginLot], kept: u32) -> Vec<MissileOriginLot> {
    let total = lot_total(lots);
    if kept == 0 || total == 0 {
        return Vec::new();
    }
    let mut rows: Vec<_> = lots
        .iter()
        .map(|l| {
            let v = u128::from(l.count) * u128::from(kept);
            (l.chain.clone(), aoww_save::cast::to_u32(v / u128::from(total)), v % u128::from(total))
        })
        .collect();
    let rounding = u64::from(kept) - rows.iter().map(|l| u64::from(l.1)).sum::<u64>();
    rows.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    for row in rows.iter_mut().take(aoww_save::cast::to_usize(rounding)) {
        row.1 += 1;
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.into_iter().filter(|l| l.1 > 0).map(|l| MissileOriginLot { chain: l.0, count: l.1 }).collect()
}

impl Saveable for MissileOriginLot {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for MissileOriginPool {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

// ---- Lend-lease and market cargo at sea.

/// A lend-lease delivery at sea in the sender's convoys (v131): the cargo left the sender when it
/// sailed and reaches the receiver on `arrives`, less the share of `sailed` convoys sunk on the
/// way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LendLeaseShipment {
    pub sender: u16,
    pub receiver: u16,
    /// Land equipment by slot, the named models among it, and aircraft (fighters, close air
    /// support, bombers, transports) and fuel.
    pub land: [i64; KINDS],
    pub models: EquipmentLots,
    pub planes: [i64; 5],
    /// Specific aircraft reserve batches, a subset of `planes`, carried physically (v139).
    pub aircraft_models: EquipmentLots,
    pub fuel: i64,
    pub convoys: u32,
    pub sailed: u32,
    pub arrives: u32,
    pub route: SeaRoute,
    /// A market purchase's contract id (v133), sailing in the buyer's convoys; 0 for lend-lease,
    /// in the sender's.
    pub contract: u32,
    pub market_tracking: bool,
    /// Exact physical LAND/AIR market cargo; survives cancellation of its contract.
    pub market_model: u32,
    /// Exact market cargo has completed the crossing and is waiting for storage.
    pub market_arrived: bool,
    /// Days represented by this lend-lease delivery's autonomy base (v134).
    pub autonomy_days: u32,
    /// Independent real missile equipment, never part of land or aircraft totals (v160).
    pub missile_models: EquipmentLots,
    pub missile_origins: Vec<MissileOriginPool>,
    /// Exact market cargo from (and into) captured land stock (v214).
    pub market_captured: bool,
    /// Exact market trains and their model lots (v214).
    pub trains: i64,
    pub train_models: EquipmentLots,
}

impl LendLeaseShipment {
    /// The country whose convoys carry it.
    pub fn convoy_owner(&self) -> u16 {
        if self.contract == 0 { self.sender } else { self.receiver }
    }
}

impl Saveable for LendLeaseShipment {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.sender);
        b.num(&mut self.receiver);
        b.kit(&mut self.land);
        self.models.state(b);
        let [p0, p1, p2, p3, p4] = &mut self.planes;
        for p in [p0, p1, p2, p3] {
            b.num(p);
        }
        b.num(&mut self.fuel);
        b.num(&mut self.convoys);
        b.num(&mut self.sailed);
        b.num(&mut self.arrives);
        b.vec(&mut self.route.provinces);
        b.num(&mut self.route.distance_m);
        b.num(&mut self.contract);
        b.num(&mut self.autonomy_days);
        self.aircraft_models.state(b);
        b.num(p4);
        b.item(&mut self.missile_models);
        b.vec(&mut self.missile_origins);
        #[cfg(feature = "layout-proofs")]
        let tracking_start = b.schema_position();
        b.boolean(&mut self.market_tracking);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(tracking_start, "market cargo tracking");
        b.num(&mut self.market_model);
        b.boolean(&mut self.market_arrived);
        b.boolean(&mut self.market_captured);
        b.num(&mut self.trains);
        self.train_models.state(b);
    }
}

// ---- Overseas supply convoys.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeaSupplyShipment {
    pub owner: u16,
    pub capacity100: u32,
    pub initial_convoys: u32,
    pub convoys: u32,
    pub route: SeaRoute,
}

impl Saveable for SeaSupplyShipment {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.num(&mut self.capacity100);
        b.num(&mut self.initial_convoys);
        b.num(&mut self.convoys);
        b.vec(&mut self.route.provinces);
        b.num(&mut self.route.distance_m);
    }
}

// ---- Train model lots.

// The same byte layout as EquipmentLots, with stricter canonical row checks.
#[derive(Default)]
pub struct TrainLots(pub EquipmentLots);
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TrainCount {
    id: u32,
    n: i64,
}
impl Saveable for TrainCount {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TrainOrigin {
    id: u32,
    owner: u16,
    n: i64,
}
impl Saveable for TrainOrigin {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
#[derive(Default)]
struct TrainProperty {
    id: u32,
    origin: Option<u16>,
    delta: i32,
    n: i64,
}
impl Saveable for TrainProperty {
    fn state(&mut self, b: &mut Bin) {
        let mut tag = 0u8;
        b.num(&mut tag);
        b.num(&mut self.id);
        b.item(&mut self.origin);
        b.num(&mut self.delta);
        b.num(&mut self.n);
        if tag != 0 || self.id == 0 {
            b.fail("train properties require named train models");
        }
    }
}
impl Saveable for TrainLots {
    fn state(&mut self, b: &mut Bin) {
        let mut counts: Vec<_> = self.0.0.iter().map(|(&id, &n)| TrainCount { id, n }).collect();
        let mut origins: Vec<_> = self.0.1.iter().map(|(&(id, owner), &n)| TrainOrigin { id, owner, n }).collect();
        let mut properties: Vec<_> = self
            .0
            .2
            .iter()
            .filter_map(|(&key, &n)| {
                if let BatchModel::Named(id) = key.model {
                    Some(TrainProperty { id, origin: key.origin, delta: key.reliability_delta_ppm, n })
                } else {
                    None
                }
            })
            .collect();
        b.vec(&mut counts);
        b.vec(&mut origins);
        b.vec(&mut properties);
        if counts.iter().zip(counts.iter().skip(1)).any(|(a, b)| a.id >= b.id)
            || origins.iter().zip(origins.iter().skip(1)).any(|(a, b)| (a.id, a.owner) >= (b.id, b.owner))
            || properties.iter().zip(properties.iter().skip(1)).any(|(a, b)| (a.id, a.origin, a.delta) >= (b.id, b.origin, b.delta))
        {
            b.fail("noncanonical train lot rows");
            return;
        }
        if !b.writing() && !b.is_err() {
            self.0 = EquipmentLots(
                counts.into_iter().map(|r| (r.id, r.n)).collect(),
                origins.into_iter().map(|r| ((r.id, r.owner), r.n)).collect(),
                properties
                    .into_iter()
                    .map(|r| (EquipmentBatchKey { model: BatchModel::Named(r.id), origin: r.origin, reliability_delta_ppm: r.delta }, r.n))
                    .collect(),
            );
        }
    }
}

#[cfg(test)]
#[path = "shipments_unit_tests.rs"]
mod tests;
