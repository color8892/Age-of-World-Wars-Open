//! CAS AA casualties and persisted window receipts.

use crate::LandHost;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_save::Bin;
use aoww_types::rng::{self, Stream};
pub use aoww_world::state::land_anti_air::LandAaReceipt;
use aoww_world::types::AirWingType;
use aoww_world::{NONE, World};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug)]
pub struct CasAaExposure {
    pub owner: u16,
    pub wing: u32,
    pub model: Option<u32>,
    pub hour: u32,
    pub defender: u16,
    pub planes: f64,
    pub expected: f64,
}

type ExposureKey = (u16, u32, Option<u32>, u32);

pub fn exposure_totals(rows: &[CasAaExposure], countries: usize, hour: u64) -> Option<BTreeMap<ExposureKey, (f64, f64)>> {
    if rows.iter().any(|r| {
        r.owner as usize >= countries
            || (r.defender != NONE && r.defender as usize >= countries)
            || r.wing == 0
            || r.model == Some(0)
            || r.hour as u64 > hour
            || !r.planes.is_finite()
            || r.planes < 0.0
            || !r.expected.is_finite()
            || r.expected < 0.0
    }) {
        return None;
    }
    let mut sorted = rows.to_vec();
    sorted.sort_by(|a, b| {
        (a.owner, a.wing, a.model, a.hour)
            .cmp(&(b.owner, b.wing, b.model, b.hour))
            .then_with(|| a.planes.total_cmp(&b.planes))
            .then_with(|| a.expected.total_cmp(&b.expected))
            .then_with(|| a.defender.cmp(&b.defender))
    });
    let mut totals = BTreeMap::new();
    for r in sorted {
        let sum = totals.entry((r.owner, r.wing, r.model, r.hour)).or_insert((0.0, 0.0));
        sum.0 += r.planes;
        sum.1 += r.expected;
        if !sum.0.is_finite() || !sum.1.is_finite() {
            return None;
        }
    }
    Some(totals)
}

pub fn rounded_loss(key: ExposureKey, planes: f64, expected: f64, available: u32) -> u32 {
    let cap = aoww_types::cast::f64_to_u32(planes.ceil().clamp(0.0, f64::from(u32::MAX)));
    let expected = expected.min(f64::from(cap.min(available)));
    let whole = aoww_types::cast::f64_to_u32(expected.floor());
    let roll =
        rng::unit(Stream::LandAntiAir, &[u64::from(key.3), u64::from(key.0), u64::from(key.1), key.2.map_or(0, |m| u64::from(m) + 1)]);
    (whole + u32::from(roll < expected - whole as f64)).min(cap).min(available)
}

fn land_aa_model_valid(w: &World, host: &dyn LandHost, model: Option<u32>) -> bool {
    model.is_none_or(|id| {
        id != 0
            && host.equipment_design_any(w, id).is_some_and(|d| {
                matches!(
                    d.kind,
                    Some(
                        EquipmentType::Fighter
                            | EquipmentType::Cas
                            | EquipmentType::Bomber
                            | EquipmentType::Scout
                            | EquipmentType::Transport
                    )
                )
            })
    })
}

pub fn settle_land_aa_losses(world: &mut World, host: &dyn LandHost, rows: &[CasAaExposure]) -> bool {
    let Some(totals) = exposure_totals(rows, world.st.n_countries, host.military_hour(world)) else {
        return false;
    };
    if !land_aa_receipts_valid(world, host) {
        return false;
    }
    let mut pending: Vec<_> = totals
        .into_iter()
        .filter(|(key, _)| {
            world
                .combat
                .land_aa_receipts
                .binary_search_by_key(&(key.0, key.1, key.2), LandAaReceipt::actor)
                .ok()
                .and_then(|i| world.combat.land_aa_receipts.get(i))
                .is_none_or(|r| r.hour < key.3)
        })
        .collect();
    pending.sort_by_key(|(key, _)| (key.3, key.0, key.1, key.2));
    if pending.is_empty() {
        return true;
    }
    let mut ledger = world.air.air_service.aircraft_service.clone();
    if host.check_aircraft_service_invariants(world, &ledger).is_err() {
        return false;
    }
    let mut roles = BTreeSet::new();
    for &((owner, wing, model, _), _) in &pending {
        let Some(actual) = world.air.wings.iter().find(|w| w.owner == owner && w.id == wing) else {
            return false;
        };
        if !land_aa_model_valid(world, host, model) {
            return false;
        }
        let Some(role) = host.service_role(actual.wing_type) else {
            return false;
        };
        roles.insert((owner, role));
    }
    for (owner, role) in roles {
        if host.prepare_aircraft_role(world, &mut ledger, aoww_types::CountryId(owner), role).is_err() {
            return false;
        }
    }
    if host.check_aircraft_service_invariants(world, &ledger).is_err() {
        return false;
    }
    for &((owner, wing, model, _), (planes, _)) in &pending {
        let Some(batch) = ledger.wing_assignment(wing).filter(|w| w.owner == owner).and_then(|w| w.batch_of(model)) else {
            return false;
        };
        if planes > 0.0 && batch == 0 {
            return false;
        }
    }
    let mut attribution = BTreeMap::<ExposureKey, BTreeMap<u16, f64>>::new();
    let mut ordered = rows.to_vec();
    ordered.sort_by(|a, b| {
        (a.owner, a.wing, a.model, a.hour, a.defender)
            .cmp(&(b.owner, b.wing, b.model, b.hour, b.defender))
            .then_with(|| a.expected.total_cmp(&b.expected))
    });
    for row in ordered {
        if row.defender != NONE && row.expected > 0.0 && world.wars.at_war(row.defender, row.owner) {
            *attribution.entry((row.owner, row.wing, row.model, row.hour)).or_default().entry(row.defender).or_default() += row.expected;
        }
    }
    let mut credits = Vec::new();
    let mut receipts = Vec::new();
    let mut by_wing = BTreeMap::<(u16, u32), Vec<(Option<u32>, u32)>>::new();
    for (key, (planes, expected)) in pending {
        let available = ledger.wing_assignment(key.1).filter(|w| w.owner == key.0).and_then(|w| w.batch_of(key.2)).unwrap_or(0);
        let lost = rounded_loss(key, planes, expected, available);
        if lost > 0 {
            if ledger.apply_losses(key.0, key.1, &[(key.2, lost)]).is_err() {
                return false;
            }
            by_wing.entry((key.0, key.1)).or_default().push((key.2, lost));
            let Some(kind) = world.air.wings.iter().find(|w| w.owner == key.0 && w.id == key.1).map(|w| match w.wing_type {
                AirWingType::Fighter => EquipmentType::Fighter,
                AirWingType::CAS => EquipmentType::Cas,
                AirWingType::StrategicBomber => EquipmentType::Bomber,
                AirWingType::Scout => EquipmentType::Scout,
                AirWingType::Transport => EquipmentType::Transport,
            }) else {
                return false;
            };
            let unit =
                key.2.and_then(|id| host.equipment_design_any(world, id)).map_or(kind.ic_cost(), |d| d.effective_ic_cost()) as f64 / 100.0;
            if let Some(weights) = attribution.get(&key) {
                let assigned = weights.values().sum::<f64>();
                let ic = lost as f64 * unit * (assigned / expected.max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
                credits.push((key.0, ic, weights.iter().map(|(&c, &weight)| (c, weight)).collect::<Vec<_>>()));
            }
        }
        receipts.push(LandAaReceipt { owner: key.0, wing: key.1, model: key.2, hour: key.3, lost });
    }
    if !by_wing.is_empty() {
        if host.commit_aircraft_service_with_crew(world, ledger, false).is_err() {
            return false;
        }
        if !host.finish_physical_air_losses(world, by_wing) {
            return false;
        }
    }
    let mut latest: BTreeMap<_, _> = world.combat.land_aa_receipts.iter().cloned().map(|r| (r.actor(), r)).collect();
    for r in receipts {
        latest.insert(r.actor(), r);
    }
    world.combat.land_aa_receipts = latest.into_values().collect();
    for (victim, ic, shooters) in credits {
        host.record_air_kill_score(world, victim, ic, &shooters);
    }
    true
}

pub fn land_aa_receipts_valid(w: &World, host: &dyn LandHost) -> bool {
    w.combat.land_aa_receipts.windows(2).all(|pair| matches!(pair, [a, b] if a.actor() < b.actor()))
        && w.combat.land_aa_receipts.iter().all(|r| {
            (r.owner as usize) < w.st.n_countries
                && r.wing != 0
                && land_aa_model_valid(w, host, r.model)
                && u64::from(r.hour) <= u64::from(w.day) * 24 + 24
        })
}

pub fn state_land_aa_receipts(w: &mut World, host: &dyn LandHost, b: &mut Bin) {
    b.vec(&mut w.combat.land_aa_receipts);
    if !b.is_err() && !land_aa_receipts_valid(w, host) {
        b.fail("invalid CAS AA window receipts");
    }
}
