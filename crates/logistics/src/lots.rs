//! Named land equipment lots: a subset of the aggregate kit-slot totals, never
//! extra stock. Lots carry design ids, sender origins and batch properties
//! (model, origin, frozen reliability delta); this module owns their save
//! encoding, validity checks and the take/split/retain arithmetic. Core owns
//! the aggregate stocks and decides when lots move.

use aoww_save::{Bin, Saveable};
use std::collections::BTreeMap;

/// Land kit slots are independent of stable production/save type IDs.
pub const KINDS: usize = 17;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EquipmentLots(pub BTreeMap<u32, i64>, pub BTreeMap<(u32, u16), i64>, pub BTreeMap<EquipmentBatchKey, i64>);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum BatchModel {
    Named(u32),
    Anonymous(u8),
    #[default]
    Unset,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct EquipmentBatchKey {
    pub model: BatchModel,
    pub origin: Option<u16>,
    /// Absolute production-only reliability increment in millionths, frozen on new pieces.
    pub reliability_delta_ppm: i32,
}
#[derive(Default)]
struct EquipmentPropertyLot {
    key: EquipmentBatchKey,
    count: i64,
}
impl Saveable for EquipmentPropertyLot {
    fn state(&mut self, b: &mut Bin) {
        let (mut tag, mut value) = match self.key.model {
            BatchModel::Named(id) => (0u8, id),
            BatchModel::Anonymous(slot) => (1, slot as u32),
            BatchModel::Unset => (255, 0),
        };
        b.num(&mut tag);
        b.num(&mut value);
        self.key.model = match (tag, value) {
            (0, id) if id != 0 => BatchModel::Named(id),
            (1, slot) if usize::try_from(slot).is_ok_and(|s| s < KINDS) => BatchModel::Anonymous(aoww_save::cast::to_u8(slot)),
            _ => {
                b.fail("invalid equipment batch model");
                BatchModel::Unset
            }
        };
        b.item(&mut self.key.origin);
        b.num(&mut self.key.reliability_delta_ppm);
        b.num(&mut self.count);
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Lot {
    id: u32,
    count: i64,
}
impl Saveable for Lot {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

impl Saveable for EquipmentLots {
    fn state(&mut self, b: &mut Bin) {
        let mut entries: Vec<Lot> = self.0.iter().map(|(&id, &count)| Lot { id, count }).collect();
        b.vec(&mut entries);
        if !b.writing() {
            let n = entries.len();
            self.0 = entries.into_iter().map(|e| (e.id, e.count)).collect();
            if self.0.len() != n {
                b.fail("duplicate equipment lot");
            }
        }
        #[cfg(feature = "layout-proofs")]
        let origins_start = b.schema_position();
        let mut origins: Vec<EquipmentOriginLot> =
            self.1.iter().map(|(&(model, sender), &count)| EquipmentOriginLot { model, sender, count }).collect();
        b.vec(&mut origins);
        if !b.writing() {
            let n = origins.len();
            self.1 = origins.into_iter().map(|p| ((p.model, p.sender), p.count)).collect();
            if self.1.len() != n {
                b.fail("duplicate equipment lot origin");
            }
        }
        if !b.writing() {
            self.2.clear();
        }
        if !self.origins_valid(None) {
            b.fail("invalid equipment lot origins");
        }
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(origins_start, "equipment lot origins");
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        let mut rows: Vec<EquipmentPropertyLot> = self.2.iter().map(|(&key, &count)| EquipmentPropertyLot { key, count }).collect();
        b.vec(&mut rows);
        if !b.writing() {
            let len = rows.len();
            self.2 = rows.into_iter().map(|r| (r.key, r.count)).collect();
            if self.2.len() != len {
                b.fail("duplicate equipment batch properties");
            }
        }
        if !self.batch_properties_valid(None) {
            b.fail("invalid equipment batch properties");
        }
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "equipment batch properties");
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct EquipmentOriginLot {
    model: u32,
    sender: u16,
    count: i64,
}
impl Saveable for EquipmentOriginLot {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}
impl EquipmentLots {
    pub fn merge(&mut self, other: Self) {
        for (id, count) in other.0 {
            *self.0.entry(id).or_default() += count;
        }
        for (key, count) in other.1 {
            *self.1.entry(key).or_default() += count;
        }
        for (key, count) in other.2 {
            *self.2.entry(key).or_default() += count;
        }
    }
    pub fn batch_properties_valid(&self, countries: Option<usize>) -> bool {
        let mut totals = BTreeMap::<(BatchModel, Option<u16>), i64>::new();
        for (&key, &count) in &self.2 {
            if count <= 0
                || (key.reliability_delta_ppm == 0 && !matches!(key.model, BatchModel::Anonymous(_))
                    || key.reliability_delta_ppm == 0 && key.origin.is_none())
                || key.reliability_delta_ppm < -1_000_000
                || matches!(key.model, BatchModel::Unset | BatchModel::Named(0))
                || matches!(key.model,BatchModel::Anonymous(slot)if slot as usize>=KINDS)
                || key.origin.is_some_and(|c| countries.is_some_and(|n| c as usize >= n))
            {
                return false;
            }
            let total = totals.entry((key.model, key.origin)).or_default();
            let Some(sum) = total.checked_add(count) else {
                return false;
            };
            *total = sum;
        }
        totals.into_iter().all(|((batch_model, origin), count)| {
            let BatchModel::Named(model) = batch_model else {
                return true;
            };
            let available = if let Some(sender) = origin {
                self.1.get(&(model, sender)).copied().unwrap_or(0)
            } else {
                self.count(model) - self.1.range((model, 0)..=(model, u16::MAX)).map(|(_, n)| *n).sum::<i64>()
            };
            count <= available
        })
    }
    pub fn origins_valid(&self, countries: Option<usize>) -> bool {
        let mut sums = BTreeMap::<u32, i64>::new();
        for (&(model, sender), &count) in &self.1 {
            if count <= 0 || countries.is_some_and(|n| sender as usize >= n) {
                return false;
            }
            let Some(total) = sums.get(&model).copied().unwrap_or(0).checked_add(count) else {
                return false;
            };
            if total > self.count(model) {
                return false;
            }
            sums.insert(model, total);
        }
        self.batch_properties_valid(countries)
    }
    /// Move a deterministic physical subset, retaining its original donor.
    pub fn take_origin_subset(&mut self, model: u32, count: i64, before: i64) -> BTreeMap<(u32, u16), i64> {
        self.take_model_subset(model, count, before).1
    }
    /// The caller updates aggregate/model totals after taking this correlated subset.
    pub fn take_model_subset(&mut self, model: u32, count: i64, before: i64) -> EquipmentLots {
        let known: i64 = self.1.range((model, 0)..=(model, u16::MAX)).map(|(_, n)| *n).sum();
        let domestic = (before - known).max(0);
        let mut left = (count - domestic).max(0);
        let mut moved = EquipmentLots::default();
        moved.0.insert(model, count);
        moved.2.extend(self.take_property_portion(BatchModel::Named(model), None, count.min(domestic), domestic));
        let origins = self.1.range((model, 0)..=(model, u16::MAX)).map(|(&key, &n)| (key, n)).collect::<Vec<_>>();
        for (key, n) in origins {
            let take = left.min(n);
            left -= take;
            if take > 0 {
                if let Some(slot) = self.1.get_mut(&key) {
                    *slot -= take;
                }
                moved.1.insert(key, take);
                moved.2.extend(self.take_property_portion(BatchModel::Named(model), Some(key.1), take, n));
            }
        }
        self.1.retain(|_, n| *n > 0);
        moved
    }
    fn take_property_portion(
        &mut self,
        model: BatchModel,
        origin: Option<u16>,
        taken: i64,
        total: i64,
    ) -> BTreeMap<EquipmentBatchKey, i64> {
        let rows =
            self.2.iter().filter(|(key, _)| key.model == model && key.origin == origin).map(|(&key, &n)| (key, n)).collect::<Vec<_>>();
        let known: i64 = rows.iter().map(|r| r.1).sum();
        let mut left = (taken - (total - known).max(0)).max(0);
        let mut moved = BTreeMap::new();
        for (key, n) in rows {
            let take = left.min(n);
            left -= take;
            if take > 0 {
                if let Some(slot) = self.2.get_mut(&key) {
                    *slot -= take;
                }
                moved.insert(key, take);
            }
        }
        self.2.retain(|_, n| *n > 0);
        moved
    }
    pub fn take_anonymous_properties(&mut self, slot: usize, taken: i64, total: i64) -> EquipmentLots {
        let model = BatchModel::Anonymous(aoww_save::cast::to_u8(slot));
        let rows = self.2.iter().filter(|(key, _)| key.model == model).map(|(&key, &n)| (key, n)).collect::<Vec<_>>();
        let known: i64 = rows.iter().map(|r| r.1).sum();
        let mut left = (taken - (total - known).max(0)).max(0);
        let mut out = EquipmentLots::default();
        for (key, n) in rows {
            let take = left.min(n);
            left -= take;
            if take > 0 {
                if let Some(slot) = self.2.get_mut(&key) {
                    *slot -= take;
                }
                out.2.insert(key, take);
            }
        }
        self.2.retain(|_, n| *n > 0);
        out
    }
    pub fn retain_anonymous_counts(
        &mut self,
        before: &EquipmentLots,
        kinds: &BTreeMap<u32, usize>,
        old: &[i64; KINDS],
        new: &[i64; KINDS],
    ) {
        let mut remaining = before.clone();
        for (slot, (&old_total, &new_total)) in old.iter().zip(new).enumerate() {
            let named_before: i64 = before.0.iter().filter(|(id, _)| kinds.get(id) == Some(&slot)).map(|(_, n)| *n).sum();
            let named_after: i64 = self.0.iter().filter(|(id, _)| kinds.get(id) == Some(&slot)).map(|(_, n)| *n).sum();
            let previous = (old_total - named_before).max(0);
            let kept = (new_total - named_after).max(0).min(previous);
            remaining.take_anonymous_properties(slot, previous - kept, previous);
        }
        self.2.retain(|key, _| !matches!(key.model, BatchModel::Anonymous(_)));
        self.2.extend(remaining.2.into_iter().filter(|(key, _)| matches!(key.model, BatchModel::Anonymous(_))));
    }
    pub fn retain_scalar_property_counts(&mut self, before: &EquipmentLots, old: i64, new: i64) {
        let previous = (old - before.0.values().sum::<i64>()).max(0);
        let kept = (new - self.0.values().sum::<i64>()).max(0).min(previous);
        let slots = before
            .2
            .keys()
            .filter_map(|key| if let BatchModel::Anonymous(slot) = key.model { Some(slot) } else { None })
            .collect::<std::collections::BTreeSet<_>>();
        let mut remaining = before.clone();
        for slot in slots {
            remaining.take_anonymous_properties(usize::from(slot), previous - kept, previous);
        }
        self.2.retain(|key, _| !matches!(key.model, BatchModel::Anonymous(_)));
        self.2.extend(remaining.2.into_iter().filter(|(key, _)| matches!(key.model, BatchModel::Anonymous(_))));
    }
    pub fn properties_valid_for_totals(&self, countries: usize, kinds: &BTreeMap<u32, usize>, totals: &[i64; KINDS]) -> bool {
        if !self.origins_valid(Some(countries)) {
            return false;
        }
        let mut used = [0i64; KINDS];
        let mut named = [0i64; KINDS];
        for (&id, &count) in &self.0 {
            let Some(&slot) = kinds.get(&id) else {
                return false;
            };
            let (Some(named_slot), Some(&total_slot)) = (named.get_mut(slot), totals.get(slot)) else {
                return false;
            };
            let Some(sum) = named_slot.checked_add(count) else {
                return false;
            };
            *named_slot = sum;
            if sum > total_slot {
                return false;
            }
        }
        for (&key, &count) in &self.2 {
            match key.model {
                BatchModel::Named(id) if kinds.contains_key(&id) => {}
                BatchModel::Anonymous(slot) => {
                    let Some(used_slot) = used.get_mut(usize::from(slot)) else {
                        return false;
                    };
                    let Some(sum) = used_slot.checked_add(count) else {
                        return false;
                    };
                    *used_slot = sum;
                }
                _ => return false,
            }
        }
        used.iter().zip(totals).zip(&named).all(|((&u, &t), &n)| u <= t.saturating_sub(n).max(0))
    }
    pub fn reliability_batches(&self, model: BatchModel, total: i64) -> Vec<(i32, i64)> {
        let mut counts = BTreeMap::<i32, i64>::new();
        for (key, count) in &self.2 {
            if key.model == model {
                *counts.entry(key.reliability_delta_ppm).or_default() += *count;
            }
        }
        let baseline = total - counts.values().sum::<i64>();
        if baseline > 0 {
            *counts.entry(0).or_default() += baseline;
        }
        counts.into_iter().collect()
    }
    pub fn discard_reliability_batch(&mut self, model: BatchModel, delta: i32, want: i64, total: i64) -> i64 {
        let mut left = want.max(0);
        if delta != 0 {
            let rows = self
                .2
                .iter()
                .filter(|(key, _)| key.model == model && key.reliability_delta_ppm == delta)
                .map(|(&key, &n)| (key, n))
                .collect::<Vec<_>>();
            for (key, n) in rows {
                let take = left.min(n);
                left -= take;
                if let Some(slot) = self.2.get_mut(&key) {
                    *slot -= take;
                }
                if let (BatchModel::Named(id), Some(sender)) = (model, key.origin)
                    && let Some(slot) = self.1.get_mut(&(id, sender))
                {
                    *slot -= take;
                }
            }
        } else if let BatchModel::Named(id) = model {
            let origins = self.1.range((id, 0)..=(id, u16::MAX)).map(|(&(model, sender), &n)| (Some(sender), model, n)).collect::<Vec<_>>();
            let known: i64 = origins.iter().map(|r| r.2).sum();
            let groups = std::iter::once((None, id, (total - known).max(0))).chain(origins);
            for (origin, id, n) in groups {
                let properties: i64 = self.2.iter().filter(|(key, _)| key.model == model && key.origin == origin).map(|(_, n)| *n).sum();
                let take = left.min((n - properties).max(0));
                left -= take;
                if let Some(sender) = origin
                    && let Some(slot) = self.1.get_mut(&(id, sender))
                {
                    *slot -= take;
                }
            }
        } else {
            let properties: i64 = self.2.iter().filter(|(key, _)| key.model == model).map(|(_, n)| *n).sum();
            left -= left.min((total - properties).max(0));
            let rows = self
                .2
                .iter()
                .filter(|(key, _)| key.model == model && key.reliability_delta_ppm == 0)
                .map(|(&key, &n)| (key, n))
                .collect::<Vec<_>>();
            for (key, n) in rows {
                let take = left.min(n);
                left -= take;
                if let Some(slot) = self.2.get_mut(&key) {
                    *slot -= take;
                }
            }
        }
        let lost = want.max(0) - left;
        if let BatchModel::Named(id) = model
            && let Some(n) = self.0.get_mut(&id)
        {
            *n -= lost;
        }
        self.0.retain(|_, n| *n > 0);
        self.1.retain(|_, n| *n > 0);
        self.2.retain(|_, n| *n > 0);
        lost
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty() && self.2.is_empty()
    }
    pub fn set_first_origin(&mut self, sender: u16) {
        for (&model, &count) in &self.0 {
            let known: i64 = self.1.range((model, 0)..=(model, u16::MAX)).map(|(_, n)| *n).sum();
            if count > known {
                *self.1.entry((model, sender)).or_default() += count - known;
            }
        }
        let before = std::mem::take(&mut self.2);
        for (mut key, count) in before {
            if key.origin.is_none() {
                key.origin = Some(sender);
            }
            *self.2.entry(key).or_default() += count;
        }
    }
    pub fn set_first_anonymous_origin(&mut self, slot: usize, total: i64, sender: u16) {
        let model = BatchModel::Anonymous(aoww_save::cast::to_u8(slot));
        let known: i64 = self.2.iter().filter(|(key, _)| key.model == model).map(|(_, n)| *n).sum();
        if total > known {
            *self.2.entry(EquipmentBatchKey { model, origin: Some(sender), reliability_delta_ppm: 0 }).or_default() += total - known;
        }
    }
    pub fn clear_origin_sender(&mut self, sender: u16) {
        self.1.retain(|&(_, origin), _| origin != sender);
        let before = std::mem::take(&mut self.2);
        for (mut key, count) in before {
            if key.origin == Some(sender) {
                key.origin = None;
            }
            if key.reliability_delta_ppm != 0 || key.origin.is_some() {
                *self.2.entry(key).or_default() += count;
            }
        }
    }
    pub fn retain_origin_counts(&mut self, before: &EquipmentLots) {
        self.1.clear();
        let mut remaining = before.clone();
        for (&model, &total) in &before.0 {
            remaining.take_origin_subset(model, total.saturating_sub(self.count(model)).max(0), total);
        }
        self.1 = remaining.1;
        // Named losses retain the exact same physical subset as origin losses.
        self.2.retain(|key, _| matches!(key.model, BatchModel::Anonymous(_)));
        self.2.extend(remaining.2.into_iter().filter(|(key, _)| matches!(key.model, BatchModel::Named(_))));
    }
    pub fn count(&self, id: u32) -> i64 {
        self.0.get(&id).copied().unwrap_or(0)
    }
}
#[derive(Clone, Debug, Default)]
pub struct AssignedEquipment {
    pub division: u32,
    pub strength: i32,
    pub lots: EquipmentLots,
}
impl Saveable for AssignedEquipment {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.division);
        b.num(&mut self.strength);
        b.item(&mut self.lots);
    }
}
#[derive(Clone, Debug, Default)]
pub struct NamedInventory {
    pub stock: Vec<EquipmentLots>,
    pub captured: Vec<EquipmentLots>,
    pub divisions: BTreeMap<u32, AssignedEquipment>,
    pub garrisons: Vec<EquipmentLots>,
}
impl NamedInventory {
    pub fn new(n: usize) -> Self {
        Self {
            stock: vec![EquipmentLots::default(); n],
            captured: vec![EquipmentLots::default(); n],
            divisions: BTreeMap::new(),
            garrisons: vec![EquipmentLots::default(); n],
        }
    }
}
impl Saveable for NamedInventory {
    fn state(&mut self, b: &mut Bin) {
        b.vec(&mut self.stock);
        b.vec(&mut self.captured);
        let mut assignments: Vec<_> = self.divisions.values().cloned().collect();
        b.vec(&mut assignments);
        if !b.writing() {
            let n = assignments.len();
            self.divisions = assignments.into_iter().map(|a| (a.division, a)).collect();
            if self.divisions.len() != n {
                b.fail("duplicate division equipment assignment");
            }
        }
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.vec_len(&mut self.garrisons, self.stock.len());
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "named garrison equipment");
    }
}

/// Consume anonymous stock first, then named lots in stable design-id order.
pub fn take_lots(lots: &mut EquipmentLots, kinds: &BTreeMap<u32, usize>, kind: usize, total: i64, taken: i64) -> EquipmentLots {
    let named: i64 = lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&kind)).map(|(_, n)| *n).sum();
    let mut left = (taken - (total - named).max(0)).max(0);
    let anonymous = (total - named).max(0);
    let mut result = lots.take_anonymous_properties(kind, taken.min(anonymous), anonymous);
    let models = lots.0.iter().map(|(&id, &count)| (id, count)).collect::<Vec<_>>();
    for (id, count) in models {
        if left == 0 {
            break;
        }
        if kinds.get(&id) != Some(&kind) {
            continue;
        }
        let take = left.min(count);
        let before = count;
        if let Some(slot) = lots.0.get_mut(&id) {
            *slot -= take;
        }
        left -= take;
        if take > 0 {
            result.merge(lots.take_model_subset(id, take, before));
        }
    }
    lots.0.retain(|_, count| *count > 0);
    lots.1.retain(|_, count| *count > 0);
    result
}

/// Split a named subset after the corresponding aggregate stock has moved.
/// The aggregate totals bound both sides; integer remainders go by design ID.
pub fn split_named_lots(
    source: &mut EquipmentLots,
    destination: &mut EquipmentLots,
    kinds: &BTreeMap<u32, usize>,
    share: f64,
    source_totals: &[i64; KINDS],
    destination_totals: &[i64; KINDS],
    actual_moved: &[i64; KINDS],
) {
    for (kind, ((&source_total, &destination_total), &moved_total)) in
        source_totals.iter().zip(destination_totals).zip(actual_moved).enumerate()
    {
        let models: Vec<_> = source.0.iter().filter(|(id, _)| kinds.get(id) == Some(&kind)).map(|(&id, &count)| (id, count)).collect();
        let named: i64 = models.iter().map(|&(_, count)| count).sum();
        let already: i64 = destination.0.iter().filter(|(id, _)| kinds.get(id) == Some(&kind)).map(|(_, &count)| count).sum();
        let minimum = named.saturating_sub(source_total.max(0));
        let maximum = named.min(destination_total.saturating_sub(already).max(0)).min(moved_total.max(0));
        let moved = aoww_save::cast::f64_to_i64((named as f64 * share.clamp(0.0, 1.0)).round()).clamp(minimum, maximum);
        let mut allocation: Vec<_> = models
            .iter()
            .filter(|_| named > 0)
            .map(|&(id, count)| {
                let product = i128::from(count) * i128::from(moved);
                (id, aoww_save::cast::to_i64(product / i128::from(named)), product % i128::from(named))
            })
            .collect();
        let mut remainder = moved - allocation.iter().map(|&(_, count, _)| count).sum::<i64>();
        let mut order: Vec<_> = allocation.iter().enumerate().map(|(i, &(id, _, rem))| (std::cmp::Reverse(rem), id, i)).collect();
        order.sort_by_key(|&(rem, id, _)| (rem, id));
        for (_, _, i) in order {
            if remainder == 0 {
                break;
            }
            if let Some(entry) = allocation.get_mut(i) {
                entry.1 += 1;
                remainder -= 1;
            }
        }
        for (id, count, _) in allocation {
            if count == 0 {
                continue;
            }
            let before = source.count(id);
            let subset = source.take_model_subset(id, count, before);
            if let Some(slot) = source.0.get_mut(&id) {
                *slot -= count;
            }
            destination.merge(subset);
        }
        let anonymous_before = (source_total.saturating_add(moved_total) - named).max(0);
        let anonymous_moved = moved_total.saturating_sub(moved).max(0).min(anonymous_before);
        destination.merge(source.take_anonymous_properties(kind, anonymous_moved, anonymous_before));
    }
    source.0.retain(|_, count| *count > 0);
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
/// Equipment missing from a division, separate from its personnel strength.
pub struct EquipmentDeficit {
    pub division: u32,
    pub strength: i32,
    pub missing: [i64; KINDS],
}

impl Saveable for EquipmentDeficit {
    fn state(&mut self, b: &mut Bin) {
        b.serde_inline(self)
    }
}

#[cfg(test)]
#[path = "lots_unit_tests.rs"]
mod tests;
