use super::*;

/// One country's unassigned stock: named models plus explicit anonymous
/// amounts per role.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CountryStock {
    /// Stable model id ??planes.
    pub named: BTreeMap<u32, u32>,
    /// Anonymous planes per role (old saves, legacy aggregate production).
    pub anonymous: BTreeMap<ServiceRole, u32>,
}

/// One wing's assignment: which batches (model, count) of which role fly in
/// it. A wing holds at most one batch per model plus at most one anonymous
/// batch, so batch identity is (wing, model) and no separate batch id exists.
#[derive(Clone, Debug, PartialEq)]
pub struct WingAssignment {
    pub wing: u32,
    pub owner: u16,
    pub role: ServiceRole,
    /// Stable model id ??planes, model id order.
    pub named: BTreeMap<u32, u32>,
    /// Anonymous planes (model unknown by construction).
    pub anonymous: u32,
}

impl WingAssignment {
    /// All planes assigned to the wing.
    pub fn total(&self) -> u32 {
        self.named.values().copied().fold(self.anonymous, u32::saturating_add)
    }

    /// The wing's batch count for `model` (anonymous when `None`).
    pub fn batch_of(&self, model: Option<u32>) -> Option<u32> {
        Some(match model {
            Some(model) => *self.named.get(&model)?,
            None => self.anonymous,
        })
    }
}

/// One stock entry as saved. `role` is the role of the *anonymous* stock
/// (`model: None`); named entries carry no role of their own (the adapter
/// resolves it from the model) and the field is ignored for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockEntry {
    pub owner: u16,
    pub role: ServiceRole,
    /// `None` = anonymous stock of `role`.
    pub model: Option<u32>,
    pub count: u32,
}

/// One wing assignment as saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WingEntry {
    pub wing: u32,
    pub owner: u16,
    pub role: ServiceRole,
    /// `(None, anonymous)` first (when positive), then `(Some(model), count)`
    /// by model id.
    pub batches: Vec<(Option<u32>, u32)>,
}

/// Complete, ordered ledger state for persistence and round-trip testing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServiceSnapshot {
    /// Sorted by owner, anonymous entries first per role, then model id.
    pub stock: Vec<StockEntry>,
    /// Sorted by wing id.
    pub wings: Vec<WingEntry>,
    pub origins: Vec<ServiceOriginEntry>,
    pub properties: Vec<ServicePropertyEntry>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ServiceOriginEntry {
    pub owner: u16,
    pub wing: Option<u32>,
    pub model: u32,
    pub sender: u16,
    pub count: u32,
}
/// Sparse property state on real planes, correlated with their provenance.
/// Anonymous known donors require a row even with delta zero, because they
/// cannot live in the named-model origins ledger. Missing rows mean delta
/// zero and unknown anonymous donor, never a retroactive production reward.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServicePropertyEntry {
    pub owner: u16,
    pub role: ServiceRole,
    pub wing: Option<u32>,
    pub model: Option<u32>,
    pub sender: Option<u16>,
    pub reliability_delta_ppm: i32,
    pub count: u32,
}
pub(super) type PropertyKey = (u16, ServiceRole, Option<u32>, Option<u32>, Option<u16>, i32);
impl ServicePropertyEntry {
    pub(super) fn key(&self) -> PropertyKey {
        (self.owner, self.role, self.wing, self.model, self.sender, self.reliability_delta_ppm)
    }
    pub(super) fn persisted(&self) -> bool {
        self.reliability_delta_ppm != 0 || (self.model.is_none() && self.sender.is_some())
    }
}
impl ServiceSnapshot {
    pub fn take_origins(&mut self, owner: u16, wing: Option<u32>, model: u32, count: u32, before: u32) -> Vec<(u16, u32)> {
        let known: u32 = self.origins.iter().filter(|e| e.owner == owner && e.wing == wing && e.model == model).map(|e| e.count).sum();
        let mut left = count.saturating_sub(before.saturating_sub(known));
        let mut result = Vec::new();
        for e in self.origins.iter_mut().filter(|e| e.owner == owner && e.wing == wing && e.model == model) {
            let take = left.min(e.count);
            left -= take;
            e.count -= take;
            if take > 0 {
                result.push((e.sender, take));
            }
        }
        self.origins.retain(|e| e.count > 0);
        result
    }
    pub fn reconcile_origin_losses(&mut self) {
        let groups: BTreeSet<_> = self.origins.iter().map(|e| (e.owner, e.wing, e.model)).collect();
        for (owner, wing, model) in groups {
            let have = wing.map_or_else(
                || self.stock.iter().find(|e| e.owner == owner && e.model == Some(model)).map_or(0, |e| e.count),
                |id| {
                    self.wings
                        .iter()
                        .find(|e| e.wing == id && e.owner == owner)
                        .and_then(|e| e.batches.iter().find(|b| b.0 == Some(model)))
                        .map_or(0, |b| b.1)
                },
            );
            let known: u32 = self.origins.iter().filter(|e| e.owner == owner && e.wing == wing && e.model == model).map(|e| e.count).sum();
            self.take_origins(owner, wing, model, known.saturating_sub(have), known);
        }
        self.reconcile_property_losses();
    }
    pub(super) fn property_capacity(&self, e: &ServicePropertyEntry) -> u64 {
        let have = if let Some(wing) = e.wing {
            self.wings
                .iter()
                .find(|w| w.wing == wing && w.owner == e.owner && w.role == e.role)
                .and_then(|w| w.batches.iter().find(|b| b.0 == e.model))
                .map_or(0, |b| b.1 as u64)
        } else {
            self.stock
                .iter()
                .find(|s| s.owner == e.owner && s.model == e.model && (e.model.is_some() || s.role == e.role))
                .map_or(0, |s| s.count as u64)
        };
        if let Some(model) = e.model {
            match e.sender {
                Some(sender) => self
                    .origins
                    .iter()
                    .filter(|o| o.owner == e.owner && o.wing == e.wing && o.model == model && o.sender == sender)
                    .map(|o| o.count as u64)
                    .sum(),
                None => have.saturating_sub(
                    self.origins
                        .iter()
                        .filter(|o| o.owner == e.owner && o.wing == e.wing && o.model == model)
                        .map(|o| o.count as u64)
                        .sum(),
                ),
            }
        } else {
            have
        }
    }
    /// Only explicit physical shrink callers use this reconciliation. Restore
    /// never invokes it: malformed/overcounted input is rejected unchanged.
    pub(super) fn reconcile_property_losses(&mut self) {
        let mut kept = BTreeMap::<(u16, ServiceRole, Option<u32>, Option<u32>, Option<u16>), u64>::new();
        let mut anonymous = BTreeMap::<(u16, ServiceRole, Option<u32>), u64>::new();
        let mut properties = std::mem::take(&mut self.properties);
        properties.sort_by_key(ServicePropertyEntry::key);
        for e in &mut properties {
            let cap = self.property_capacity(e);
            let n = kept.entry((e.owner, e.role, e.wing, e.model, e.sender)).or_default();
            let mut take = (e.count as u64).min(cap.saturating_sub(*n));
            if e.model.is_none() {
                let all = anonymous.entry((e.owner, e.role, e.wing)).or_default();
                take = take.min(cap.saturating_sub(*all));
                *all += take;
            }
            e.count = aoww_save::cast::to_u32(take);
            *n += take;
        }
        properties.retain(|e| e.count > 0);
        self.properties = properties;
    }
}

impl AircraftServiceLedger {
    /// Complete, ordered snapshot of stock and wing assignments.
    pub fn snapshot(&self) -> ServiceSnapshot {
        let mut stock: Vec<StockEntry> = Vec::new();
        for (&owner, s) in &self.stock {
            for (&role, &count) in &s.anonymous {
                stock.push(StockEntry { owner, role, model: None, count });
            }
            for (&model, &count) in &s.named {
                stock.push(StockEntry { owner, role: ServiceRole::Fighter, model: Some(model), count });
            }
        }
        stock.sort_by(|a, b| a.owner.cmp(&b.owner).then_with(|| a.model.cmp(&b.model)));
        let wings = self
            .wings
            .values()
            .map(|w| WingEntry {
                wing: w.wing,
                owner: w.owner,
                role: w.role,
                batches: std::iter::once((None, w.anonymous))
                    .filter(|&(_, count)| count > 0)
                    .chain(w.named.iter().map(|(&model, &count)| (Some(model), count)))
                    .collect(),
            })
            .collect();
        let origins = self
            .origins
            .iter()
            .map(|(&(owner, wing, model, sender), &count)| ServiceOriginEntry { owner, wing, model, sender, count })
            .collect();
        let properties = self
            .properties
            .iter()
            .map(|(&(owner, role, wing, model, sender, reliability_delta_ppm), &count)| ServicePropertyEntry {
                owner,
                role,
                wing,
                model,
                sender,
                reliability_delta_ppm,
                count,
            })
            .collect();
        ServiceSnapshot { stock, wings, origins, properties }
    }

    /// Restores a snapshot, validating it completely before anything is
    /// built: positive counts, reserved owners, duplicate keys or batches.
    /// A damaged snapshot is refused as a whole.
    pub fn restore(snapshot: ServiceSnapshot) -> Result<Self, RestoreError> {
        let mut stock: BTreeMap<u16, CountryStock> = BTreeMap::new();
        for entry in &snapshot.stock {
            if entry.owner == u16::MAX {
                return Err(RestoreError::ReservedOwner);
            }
            if entry.count == 0 {
                return Err(RestoreError::ZeroCount { owner: entry.owner, what: "stock" });
            }
            let s = stock.entry(entry.owner).or_default();
            match entry.model {
                Some(model) => {
                    if s.named.insert(model, entry.count).is_some() {
                        return Err(RestoreError::DuplicateStock { owner: entry.owner, model });
                    }
                }
                None => {
                    if s.anonymous.insert(entry.role, entry.count).is_some() {
                        return Err(RestoreError::DuplicateAnonymousStock { owner: entry.owner, role: entry.role });
                    }
                }
            }
        }
        let mut wings: BTreeMap<u32, WingAssignment> = BTreeMap::new();
        for entry in &snapshot.wings {
            if entry.owner == u16::MAX {
                return Err(RestoreError::ReservedOwner);
            }
            if wings.contains_key(&entry.wing) {
                return Err(RestoreError::DuplicateWing(entry.wing));
            }
            let mut assignment =
                WingAssignment { wing: entry.wing, owner: entry.owner, role: entry.role, named: BTreeMap::new(), anonymous: 0 };
            let mut seen_anonymous = false;
            for &(model, count) in &entry.batches {
                if count == 0 {
                    return Err(RestoreError::ZeroCount { owner: entry.owner, what: "wing batch" });
                }
                match model {
                    Some(model) => {
                        if assignment.named.insert(model, count).is_some() {
                            return Err(RestoreError::DuplicateBatch { wing: entry.wing, model: Some(model) });
                        }
                    }
                    None => {
                        if seen_anonymous {
                            return Err(RestoreError::DuplicateBatch { wing: entry.wing, model: None });
                        }
                        seen_anonymous = true;
                        assignment.anonymous = count;
                    }
                }
            }
            wings.insert(entry.wing, assignment);
        }
        let mut origins = BTreeMap::new();
        let mut sums = BTreeMap::<(u16, Option<u32>, u32), u64>::new();
        for row in snapshot.origins {
            if row.owner == u16::MAX
                || row.sender == u16::MAX
                || row.count == 0
                || origins.insert((row.owner, row.wing, row.model, row.sender), row.count).is_some()
            {
                return Err(RestoreError::InvalidOrigins);
            }
            let have = row.wing.map_or_else(
                || stock.get(&row.owner).and_then(|s| s.named.get(&row.model)).copied().unwrap_or(0),
                |id| wings.get(&id).filter(|w| w.owner == row.owner).and_then(|w| w.named.get(&row.model)).copied().unwrap_or(0),
            );
            let sum = sums.entry((row.owner, row.wing, row.model)).or_default();
            *sum += row.count as u64;
            if *sum > have as u64 {
                return Err(RestoreError::InvalidOrigins);
            }
        }
        let mut properties = BTreeMap::new();
        let mut marked = BTreeMap::<(u16, Option<u32>, Option<u32>, ServiceRole), u64>::new();
        let mut donors = BTreeMap::<(u16, Option<u32>, Option<u32>, ServiceRole, Option<u16>), u64>::new();
        for row in &snapshot.properties {
            if row.owner == u16::MAX
                || row.sender == Some(u16::MAX)
                || row.count == 0
                || !row.persisted()
                || properties.insert(row.key(), row.count).is_some()
            {
                return Err(RestoreError::InvalidProperties);
            }
            let have = if let Some(id) = row.wing {
                wings.get(&id).filter(|w| w.owner == row.owner && w.role == row.role).and_then(|w| w.batch_of(row.model)).unwrap_or(0)
                    as u64
            } else {
                stock.get(&row.owner).map_or(0, |s| {
                    row.model.map_or_else(|| s.anonymous.get(&row.role).copied().unwrap_or(0), |m| s.named.get(&m).copied().unwrap_or(0))
                }) as u64
            };
            let group_role = if row.model.is_some() { ServiceRole::Fighter } else { row.role };
            let all = marked.entry((row.owner, row.wing, row.model, group_role)).or_default();
            *all += row.count as u64;
            if *all > have {
                return Err(RestoreError::InvalidProperties);
            }
            if let Some(model) = row.model {
                let capacity = row.sender.map_or_else(
                    || {
                        have.saturating_sub(
                            origins
                                .iter()
                                .filter(|((o, w, m, _), _)| *o == row.owner && *w == row.wing && *m == model)
                                .map(|(_, n)| *n as u64)
                                .sum(),
                        )
                    },
                    |s| origins.get(&(row.owner, row.wing, model, s)).copied().unwrap_or(0) as u64,
                );
                let n = donors.entry((row.owner, row.wing, row.model, group_role, row.sender)).or_default();
                *n += row.count as u64;
                if *n > capacity {
                    return Err(RestoreError::InvalidProperties);
                }
            }
        }
        Ok(Self { stock, wings, origins, properties })
    }
}
