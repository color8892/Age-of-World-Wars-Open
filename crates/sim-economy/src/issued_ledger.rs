//! Frozen equipment holdings for the day's land combat. The daily snapshot
//! survives losses and roster moves until a division is explicitly invalidated.
//! Only positions, never IDs, are used in the hourly worker buffers.
use super::{Division, DivisionKind, EquipmentType, KINDS, World, equipment_inventory};
use crate::equipment_inventory::named_equipment_kinds;
use crate::equipment_readiness::{division_equipment_missing_of, division_equipment_required};
use aoww_types::CountryId;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

pub type IssuedRow = (i32, [i64; KINDS]);
type Origin = (u16, u8, i64);
type Requirements = HashMap<(CountryId, u8, DivisionKind, i32), [i64; KINDS]>;

#[derive(Default)]
pub struct DailyIssues {
    // Most rosters never change during a day. Materialize the reverse map
    // only if the old positions are about to become invalid.
    by_id: HashMap<u32, IssuedRow>,
    origins: HashMap<u32, Vec<Origin>>,
    active_origins: Vec<(usize, Origin)>,
    order: Vec<u32>,
    rows: Arc<Vec<IssuedRow>>,
}

impl DailyIssues {
    fn remember_roster(&mut self) {
        self.by_id.extend(self.order.drain(..).zip(self.rows.iter().copied()));
    }

    /// Compare the live holdings immediately around an event. Combat losses
    /// before this boundary must not thaw the day's other frozen rows.
    pub fn watch_event(w: &World) -> impl FnOnce(&World, &mut Self) + use<> {
        let roster: HashMap<_, _> = w.divisions.iter().map(|d| (d.id, (d.owner, d.kind, d.template_id, d.strength))).collect();
        let deficits = w.equipment.equipment_deficits.clone();
        let named = w.equipment.named_inventory.divisions.clone();
        move |after, ledger| {
            let mut remaining = roster;
            for d in &after.divisions {
                let changed = remaining.remove(&d.id) != Some((d.owner, d.kind, d.template_id, d.strength))
                    || deficits.get(&d.id).map(|v| (v.strength, &v.missing))
                        != after.equipment.equipment_deficits.get(&d.id).map(|v| (v.strength, &v.missing))
                    || named.get(&d.id).map(|v| (v.strength, &v.lots))
                        != after.equipment.named_inventory.divisions.get(&d.id).map(|v| (v.strength, &v.lots));
                if changed {
                    ledger.invalidate(d.id);
                }
            }
            for id in remaining.into_keys() {
                ledger.invalidate(id);
            }
        }
    }

    pub fn invalidate(&mut self, id: u32) {
        if self.order.contains(&id) {
            self.remember_roster();
            self.active_origins.clear();
        }
        self.by_id.remove(&id);
        self.origins.remove(&id);
    }

    /// Keep original roster then lot order for all floating point additions.
    pub fn record_exposure(&self, hours: &[f64], exposure: &mut BTreeMap<(u16, u8), f64>) {
        for &(i, (sender, kind, count)) in &self.active_origins {
            if let Some(&factor) = hours.get(i) {
                *exposure.entry((sender, kind)).or_default() += count as f64 * factor;
            }
        }
    }
}

fn freeze(w: &World, d: &Division, needs: &mut Requirements, named_kinds: &OnceLock<BTreeMap<u32, usize>>) -> (IssuedRow, Vec<Origin>) {
    // Only the nominal requirement is shared. Template indices are local to
    // the country; fallback kinds and strength-dependent armor rounding matter.
    let required = needs.entry((d.owner, d.template_id, d.kind, d.strength)).or_insert_with(|| division_equipment_required(w, d));
    let missing = division_equipment_missing_of(w, d, required);
    let mut held = *required;
    for (value, deficit) in held.iter_mut().zip(missing) {
        *value -= deficit;
    }
    #[cfg(feature = "test-support")]
    assert_eq!(held, crate::equipment_readiness::division_equipment_held(w, d));
    let mut anonymous = held;
    let mut origins = Vec::new();
    if let Some(assignment) = w.equipment.named_inventory.divisions.get(&d.id) {
        let named_kinds = named_kinds.get_or_init(|| named_equipment_kinds(w));
        for (&model, &count) in &assignment.lots.0 {
            let Some(&slot) = named_kinds.get(&model) else {
                continue;
            };
            let Some(anon_slot) = anonymous.get_mut(slot) else {
                continue;
            };
            let count = count.max(0).min((*anon_slot).max(0));
            *anon_slot -= count;
            let mut left = count;
            for (&(_, sender), &pieces) in assignment.lots.1.range((model, 0)..=(model, u16::MAX)) {
                let n = pieces.max(0).min(left);
                if n > 0
                    && sender != d.owner
                    && let Some(&kind_ty) = EquipmentType::LAND.get(slot)
                {
                    origins.push((sender, kind_ty as u8, n));
                }
                left -= n;
            }
        }
        // Exact anonymous batches also leave the legacy pooled estimate.
        // Their frozen sender is credited once through the physical ledger.
        for (&key, &pieces) in &assignment.lots.2 {
            let equipment_inventory::BatchModel::Anonymous(slot) = key.model else {
                continue;
            };
            let slot = slot as usize;
            let Some(anon_slot) = anonymous.get_mut(slot) else {
                continue;
            };
            let count = pieces.max(0).min((*anon_slot).max(0));
            *anon_slot -= count;
            if let Some(sender) = key.origin.filter(|&sender| sender != d.owner)
                && count > 0
                && let Some(&kind_ty) = EquipmentType::LAND.get(slot)
            {
                origins.push((sender, kind_ty as u8, count));
            }
        }
    }
    ((d.strength, anonymous), origins)
}

pub fn land_issued_equipment(w: &World, ledger: &mut DailyIssues) -> Arc<Vec<IssuedRow>> {
    if ledger.rows.len() == w.divisions.len() && ledger.order.iter().copied().eq(w.divisions.iter().map(|d| d.id)) {
        return ledger.rows.clone();
    }
    ledger.remember_roster();
    ledger.active_origins.clear();
    let rows = Arc::make_mut(&mut ledger.rows);
    rows.clear();
    rows.reserve(w.divisions.len());
    ledger.order.reserve(w.divisions.len());
    let named_kinds = OnceLock::new();
    let read = |needs: &mut Requirements, d: &Division| match ledger.by_id.get(&d.id) {
        Some(&row) => (row, Vec::new()),
        None => freeze(w, d, needs, &named_kinds),
    };
    // Workers only see immutable holdings. Merge before recording any
    // per-position origin so neither worker count nor hash order affects it.
    let frozen: Vec<_> = if aoww_types::parallel::ISSUED_LEDGER_DIVISIONS.open(w.divisions.len()) && rayon::current_num_threads() > 1 {
        w.divisions.par_iter().with_min_len(512).map_init(Requirements::new, read).collect()
    } else {
        let mut needs = Requirements::new();
        w.divisions.iter().map(|d| read(&mut needs, d)).collect()
    };
    for (i, (d, (row, origins))) in w.divisions.iter().zip(frozen).enumerate() {
        rows.push(row);
        ledger.order.push(d.id);
        if !origins.is_empty() {
            ledger.origins.insert(d.id, origins);
        }
        if let Some(lots) = ledger.origins.get(&d.id) {
            ledger.active_origins.extend(lots.iter().map(|&origin| (i, origin)));
        }
    }
    ledger.rows.clone()
}
