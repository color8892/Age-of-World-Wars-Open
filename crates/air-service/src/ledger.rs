use super::*;

impl AircraftServiceLedger {
    pub fn new() -> Self {
        Self::default()
    }

    // -- readers ----------------------------------------------------------

    /// The wing's assignment, if any.
    pub fn wing_assignment(&self, wing: u32) -> Option<&WingAssignment> {
        self.wings.get(&wing)
    }

    /// The country's named stock of one model.
    pub fn named_stock(&self, owner: u16, model: u32) -> u32 {
        self.stock.get(&owner).and_then(|s| s.named.get(&model)).copied().unwrap_or(0)
    }

    /// Withdraw all original sources before receiving any targets. A -> B and
    /// B -> C on the same day cannot consume newly converted B aircraft.
    pub fn convert_reserve_models(&mut self, src: &impl ServiceModelSource, requests: &[(u16, u32, u32, u32)]) -> Result<(), String> {
        let mut next = self.clone();
        let mut deliveries = Vec::new();
        let mut properties = Vec::new();
        for &(owner, source, target, count) in requests {
            if count == 0 {
                continue;
            }
            if source == target || owner == u16::MAX {
                return Err("invalid aircraft conversion identity".into());
            }
            let old = src.resolve_model(source).map_err(|e| e.to_string())?.ok_or("aircraft conversion source is unresolved")?;
            let new = src.resolve_model(target).map_err(|e| e.to_string())?.ok_or("aircraft conversion target is unresolved")?;
            let before = next.named_stock(owner, source);
            if count > before {
                return Err("insufficient physical reserve aircraft for conversion".into());
            }
            let mut rows = next.take_stock_physical_batches(owner, old.role, Some(source), count, before)?;
            let stock = next.stock.get_mut(&owner).ok_or("aircraft conversion stock is absent")?;
            if count == before {
                stock.named.remove(&source);
            } else {
                stock.named.insert(source, before - count);
            }
            for row in &mut rows {
                row.model = Some(target);
                row.role = new.role;
            }
            properties.extend(rows);
            deliveries.push((owner, target, count));
        }
        for (owner, target, count) in deliveries {
            let sum = next.named_stock(owner, target).checked_add(count).ok_or("aircraft conversion stock overflow")?;
            next.stock.entry(owner).or_default().named.insert(target, sum);
        }
        next.receive_stock_physical_batches(&properties)?;
        Self::restore(next.snapshot()).map_err(|e| e.to_string())?;
        *self = next;
        Ok(())
    }

    /// The country's anonymous stock of one role.
    pub fn anonymous_stock(&self, owner: u16, role: ServiceRole) -> u32 {
        self.stock.get(&owner).and_then(|s| s.anonymous.get(&role)).copied().unwrap_or(0)
    }

    /// The country's whole stock record.
    pub fn country_stock(&self, owner: u16) -> Option<&CountryStock> {
        self.stock.get(&owner)
    }

    /// All wing assignments, wing id order.
    pub fn wings(&self) -> impl Iterator<Item = &WingAssignment> {
        self.wings.values()
    }

    /// All `(wing_id, total)` assignments of `(owner, role)` in ascending `wing_id` order.
    pub fn role_wing_totals(&self, owner: u16, role: ServiceRole) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.wings.values().filter(move |w| w.owner == owner && w.role == role).map(|w| (w.wing, w.total()))
    }

    /// The country's ledger planes of `role`: anonymous stock + every wing
    /// batch of the role + named stock the adapter resolves into the role.
    /// Fails with the offending model when any stocked model cannot be
    /// resolved (fail-closed: totals are not computed over guesses).
    pub fn role_ledger_total(&self, src: &impl ServiceModelSource, owner: u16, role: ServiceRole) -> Result<i64, UnreadableModel> {
        let assigned: i64 = self.role_wing_totals(owner, role).map(|(_, count)| i64::from(count)).sum();
        Ok(assigned + self.role_stock_total(src, owner, role)?)
    }

    /// Reserve aircraft only. Bulk reconciliation already knows assigned totals.
    pub fn role_stock_total(&self, src: &impl ServiceModelSource, owner: u16, role: ServiceRole) -> Result<i64, UnreadableModel> {
        let mut total = i64::from(self.anonymous_stock(owner, role));
        if let Some(stock) = self.stock.get(&owner) {
            for (&model, &count) in &stock.named {
                match src.resolve_model(model) {
                    Ok(Some(spec)) if spec.role == role => total += count as i64,
                    Ok(_) => {}
                    Err(issue) => return Err((model, issue)),
                }
            }
        }
        Ok(total)
    }

    // -- intake -----------------------------------------------------------

    /// Adds `count` planes of `model` (`None` = anonymous) to `owner`'s stock.
    /// The engine's aggregates must already hold the planes (`role_total`);
    /// the ledger only records them. Named models must resolve and match
    /// `role`; anonymous intake needs no model.
    pub fn receive(
        &mut self,
        src: &impl ServiceModelSource,
        owner: u16,
        role: ServiceRole,
        model: Option<u32>,
        count: u32,
    ) -> Result<(), ReceiveError> {
        if count == 0 {
            return Err(ReceiveError::CountZero);
        }
        if owner == u16::MAX {
            return Err(ReceiveError::ReservedOwner);
        }
        if let Some(model) = model {
            let spec = match src.resolve_model(model) {
                Ok(Some(spec)) => spec,
                Ok(None) => return Err(ReceiveError::UnknownModel(model)),
                Err(issue) => return Err(ReceiveError::UnresolvableModel { model, issue }),
            };
            if spec.role != role {
                return Err(ReceiveError::RoleMismatch { model, model_role: spec.role, requested: role });
            }
        }
        let total = src.role_total(owner, role).ok_or(ReceiveError::RoleTotalUnknown { owner, role })?;
        let ledger = self.role_ledger_total(src, owner, role).map_err(ReceiveError::LedgerUnreadable)?;
        let adding = count as i64;
        if ledger.checked_add(adding).is_none_or(|sum| sum > total) {
            return Err(ReceiveError::RoleTotalExceeded { owner, role, total, ledger, adding: count as u64 });
        }
        let have = match model {
            Some(model) => self.named_stock(owner, model),
            None => self.anonymous_stock(owner, role),
        };
        let Some(sum) = have.checked_add(count) else {
            return Err(ReceiveError::StockOverflow { model, count });
        };
        let stock = self.stock.entry(owner).or_default();
        match model {
            Some(model) => {
                stock.named.insert(model, sum);
            }
            None => {
                stock.anonymous.insert(role, sum);
            }
        }
        Ok(())
    }

    // -- assignment -------------------------------------------------------

    /// Assigns the requested batches from `owner`'s stock to `wing`, creating
    /// the assignment or extending the existing one. Whole-operation: every
    /// batch is validated (existence, role, stock, role total) before any
    /// change. A wing's role is fixed by its first assignment.
    pub fn assign(
        &mut self,
        src: &impl ServiceModelSource,
        owner: u16,
        wing: u32,
        role: ServiceRole,
        request: &[(Option<u32>, u32)],
    ) -> Result<(), AssignError> {
        self.validate_assign(src, owner, wing, role, request)?;
        for &(model, count) in request {
            let have = model.map_or_else(|| self.anonymous_stock(owner, role), |m| self.named_stock(owner, m));
            self.move_physical_batches(owner, role, None, Some(wing), model, count, have);
        }
        for &(model, count) in request {
            if let Some(stock) = validated(self.stock.get_mut(&owner)) {
                match model {
                    Some(model) => {
                        if let Some(held) = validated(stock.named.get_mut(&model)) {
                            *held -= count;
                        }
                    }
                    None => {
                        if let Some(held) = validated(stock.anonymous.get_mut(&role)) {
                            *held -= count;
                        }
                    }
                }
            }
            self.drop_empty_stock(owner, model, role);
        }
        let assignment =
            self.wings.entry(wing).or_insert_with(|| WingAssignment { wing, owner, role, named: BTreeMap::new(), anonymous: 0 });
        for &(model, count) in request {
            match model {
                Some(model) => *assignment.named.entry(model).or_default() += count,
                None => assignment.anonymous += count,
            }
        }
        Ok(())
    }

    /// Replace a composition by its net model differences. Unchanged physical
    /// batches stay assigned instead of competing with same-model reserves.
    pub fn replace_assignment(
        &mut self,
        src: &impl ServiceModelSource,
        owner: u16,
        wing: u32,
        role: ServiceRole,
        request: &[(Option<u32>, u32)],
    ) -> Result<(), String> {
        let old =
            self.wings.get(&wing).filter(|w| w.owner == owner && w.role == role).cloned().ok_or("unknown owned aircraft assignment")?;
        if request.iter().map(|r| r.1 as u64).sum::<u64>() != old.total() as u64 {
            return Err("replacement must preserve physical wing count".into());
        }
        self.check_invariants(src)?;
        let original =
            old.named.iter().map(|(&m, &n)| (Some(m), n)).chain((old.anonymous > 0).then_some((None, old.anonymous))).collect::<Vec<_>>();
        // Validate the complete request with all of this wing's pieces available.
        let mut probe = self.clone();
        for &(m, n) in &original {
            probe.withdraw(owner, wing, m, n).map_err(|e| e.to_string())?;
        }
        probe.assign(src, owner, wing, role, request).map_err(|e| e.to_string())?;
        let wanted = request.iter().copied().collect::<BTreeMap<_, _>>();
        let mut next = self.clone();
        for &(m, n) in &original {
            let extra = n.saturating_sub(wanted.get(&m).copied().unwrap_or(0));
            if extra > 0 {
                next.withdraw(owner, wing, m, extra).map_err(|e| e.to_string())?;
            }
        }
        let draws = request
            .iter()
            .filter_map(|&(m, n)| {
                let add = n.saturating_sub(old.batch_of(m).unwrap_or(0));
                (add > 0).then_some((m, add))
            })
            .collect::<Vec<_>>();
        if !draws.is_empty() {
            next.assign(src, owner, wing, role, &draws).map_err(|e| e.to_string())?;
        }
        next.check_invariants(src)?;
        Self::restore(next.snapshot()).map_err(|e| e.to_string())?;
        *self = next;
        Ok(())
    }

    pub(super) fn validate_assign(
        &self,
        src: &impl ServiceModelSource,
        owner: u16,
        wing: u32,
        role: ServiceRole,
        request: &[(Option<u32>, u32)],
    ) -> Result<(), AssignError> {
        if request.is_empty() {
            return Err(AssignError::EmptyRequest);
        }
        if request.iter().any(|&(_, count)| count == 0) {
            return Err(AssignError::CountZero);
        }
        if owner == u16::MAX {
            return Err(AssignError::ReservedOwner);
        }
        if let Some(existing) = self.wings.get(&wing) {
            if existing.owner != owner {
                return Err(AssignError::WingOwnerMismatch { wing, owner });
            }
            if existing.role != role {
                return Err(AssignError::WingRoleMismatch { wing, wing_role: existing.role, requested: role });
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for &(model, count) in request {
            if !seen.insert(model) {
                return Err(AssignError::DuplicateEntry { model });
            }
            if let Some(model) = model {
                let spec = match src.resolve_model(model) {
                    Ok(Some(spec)) => spec,
                    Ok(None) => return Err(AssignError::UnknownModel(model)),
                    Err(issue) => return Err(AssignError::UnresolvableModel { model, issue }),
                };
                if spec.role != role {
                    return Err(AssignError::RoleMismatch { model, model_role: spec.role, requested: role });
                }
            }
            let have = match model {
                Some(model) => self.named_stock(owner, model),
                None => self.anonymous_stock(owner, role),
            };
            if have < count {
                return Err(AssignError::InsufficientStock { model, have, want: count });
            }
        }
        // Assignment moves planes from stock to a wing: the ledger total is
        // unchanged (the subset rule is enforced at intake), but it must never
        // sit above the engine's authority.
        let total = src.role_total(owner, role).ok_or(AssignError::RoleTotalUnknown { owner, role })?;
        let ledger = self.role_ledger_total(src, owner, role).map_err(AssignError::LedgerUnreadable)?;
        if ledger > total {
            return Err(AssignError::RoleTotalExceeded { owner, role, total, ledger, adding: 0 });
        }
        Ok(())
    }

    /// Move physical batches directly to a new wing. Stock, donor identity and
    /// property rows never pass through a common reserve pool.
    pub fn split_assignment(
        &mut self,
        src: &impl ServiceModelSource,
        owner: u16,
        wing: u32,
        child: u32,
        request: &[(Option<u32>, u32)],
    ) -> Result<(), String> {
        self.check_invariants(src)?;
        let old = self.wings.get(&wing).filter(|w| w.owner == owner).ok_or("unknown owned source wing")?;
        if child == 0 || child == wing || self.wings.contains_key(&child) {
            return Err("split requires an unused child wing ID".into());
        }
        let mut seen = BTreeSet::new();
        let mut total = 0u64;
        for &(model, count) in request {
            if count == 0 || !seen.insert(model) || old.batch_of(model).unwrap_or(0) < count {
                return Err("invalid or insufficient physical split batch".into());
            }
            total += count as u64;
        }
        if total == 0 || total >= old.total() as u64 {
            return Err("split must leave physical planes in both wings".into());
        }
        let role = old.role;
        let mut next = self.clone();
        let mut new = WingAssignment { wing: child, owner, role, named: BTreeMap::new(), anonymous: 0 };
        for &(model, count) in request {
            let before = next.wings.get(&wing).and_then(|w| w.batch_of(model)).ok_or("split source batch vanished")?;
            next.move_physical_batches(owner, role, Some(wing), Some(child), model, count, before);
            let parent = next.wings.get_mut(&wing).ok_or("split source wing vanished")?;
            match model {
                Some(id) => {
                    *parent.named.get_mut(&id).ok_or("split source batch vanished")? -= count;
                    new.named.insert(id, count);
                }
                None => {
                    parent.anonymous -= count;
                    new.anonymous = count;
                }
            }
            next.drop_empty_batch(wing, model);
        }
        next.wings.insert(child, new);
        next.check_invariants(src)?;
        Self::restore(next.snapshot()).map_err(|e| e.to_string())?;
        *self = next;
        Ok(())
    }

    /// Returns `count` planes of one batch from `wing` back to `owner`'s
    /// stock. Role totals are unchanged (a move between stock and wing).
    pub fn withdraw(&mut self, owner: u16, wing: u32, model: Option<u32>, count: u32) -> Result<(), WithdrawError> {
        if count == 0 {
            return Err(WithdrawError::CountZero);
        }
        let role = match self.wings.get(&wing) {
            Some(w) if w.owner == owner => w.role,
            Some(_) => return Err(WithdrawError::WingOwnerMismatch { wing, owner }),
            None => return Err(WithdrawError::UnknownWing(wing)),
        };
        let have = match model {
            Some(model) => self.wings.get(&wing).and_then(|w| w.named.get(&model)).copied().unwrap_or(0),
            None => self.wings.get(&wing).map_or(0, |w| w.anonymous),
        };
        if have == 0 {
            return Err(WithdrawError::UnknownBatch { model });
        }
        if have < count {
            return Err(WithdrawError::InsufficientBatch { model, have, want: count });
        }
        self.move_physical_batches(owner, role, Some(wing), None, model, count, have);
        if let Some(assignment) = validated(self.wings.get_mut(&wing)) {
            match model {
                Some(model) => {
                    if let Some(held) = validated(assignment.named.get_mut(&model)) {
                        *held -= count;
                    }
                }
                None => assignment.anonymous -= count,
            }
        }
        let stock = self.stock.entry(owner).or_default();
        match model {
            Some(model) => *stock.named.entry(model).or_default() += count,
            None => *stock.anonymous.entry(role).or_default() += count,
        }
        self.drop_empty_batch(wing, model);
        Ok(())
    }

    // -- replenishment (preview + commit) ---------------------------------

    /// Computes (read-only) how the wing can be filled up to `up_to` from the
    /// stock that actually holds matching planes: named models by model id
    /// ascending, then the role's anonymous stock. Never moves anything; a
    /// later commit re-validates against the then-current stock. A stocked
    /// model the adapter cannot resolve refuses the preview with its
    /// diagnostic (fail-closed, no silent under-fill).
    #[cfg(test)]
    pub fn replenish_preview(
        &self,
        src: &impl ServiceModelSource,
        owner: u16,
        wing: u32,
        up_to: u32,
    ) -> Result<ReplenishPlan, AssignError> {
        let (role, current) = match self.wings.get(&wing) {
            Some(w) if w.owner == owner => (w.role, w.total()),
            Some(_) => return Err(AssignError::WingOwnerMismatch { wing, owner }),
            None => return Err(AssignError::UnknownWing(wing)),
        };
        let capacity = up_to.saturating_sub(current);
        let mut draws: Vec<(Option<u32>, u32)> = Vec::new();
        let mut added = 0u32;
        if capacity > 0 {
            // Every named stock model must resolve so the role filter is
            // honest; an unresolvable model is a diagnostic, not a skip.
            let named: Vec<(u32, u32)> =
                self.stock.get(&owner).map(|s| s.named.iter().map(|(&m, &c)| (m, c)).collect()).unwrap_or_default();
            for (model, have) in named {
                let spec = match src.resolve_model(model) {
                    Ok(Some(spec)) => spec,
                    Ok(None) => return Err(AssignError::UnknownModel(model)),
                    Err(issue) => return Err(AssignError::UnresolvableModel { model, issue }),
                };
                if spec.role != role || added >= capacity {
                    continue;
                }
                let take = have.min(capacity - added);
                if take > 0 {
                    draws.push((Some(model), take));
                    added += take;
                }
            }
            if added < capacity {
                let have = self.anonymous_stock(owner, role);
                let take = have.min(capacity - added);
                if take > 0 {
                    draws.push((None, take));
                    added += take;
                }
            }
        }
        Ok(ReplenishPlan { owner, wing, role, draws, added })
    }

    /// Applies a replenish plan, re-validating it completely against the
    /// current state: stock may have moved since the preview, in which case
    /// the commit is refused with the concrete reason and nothing changes.
    /// Returns the planes actually added (0 for an empty plan).
    #[cfg(test)]
    pub fn replenish_commit(&mut self, src: &impl ServiceModelSource, plan: &ReplenishPlan) -> Result<u32, AssignError> {
        if plan.added == 0 {
            return Ok(0);
        }
        self.validate_assign(src, plan.owner, plan.wing, plan.role, &plan.draws)?;
        for &(model, count) in &plan.draws {
            let have = model.map_or_else(|| self.anonymous_stock(plan.owner, plan.role), |m| self.named_stock(plan.owner, m));
            self.move_physical_batches(plan.owner, plan.role, None, Some(plan.wing), model, count, have);
        }
        for &(model, count) in &plan.draws {
            let stock = self.stock.get_mut(&plan.owner).expect("validate_assign saw the stock");
            match model {
                Some(model) => {
                    *stock.named.get_mut(&model).expect("validate_assign saw the stock") -= count;
                }
                None => {
                    *stock.anonymous.get_mut(&plan.role).expect("validate_assign saw the stock") -= count;
                }
            }
            self.drop_empty_stock(plan.owner, model, plan.role);
        }
        let assignment = self.wings.get_mut(&plan.wing).expect("validate_assign saw the wing");
        for &(model, count) in &plan.draws {
            match model {
                Some(model) => *assignment.named.entry(model).or_default() += count,
                None => assignment.anonymous += count,
            }
        }
        Ok(plan.added)
    }

    // -- losses -----------------------------------------------------------

    /// Applies combat losses to the batches that actually flew. Losses are
    /// destroyed: they do not return to stock and never touch unsorted,
    /// standby, other-zone, reserve or ally planes, because only the wing's
    /// own batches are addressed. A loss exceeding a batch's planes (a
    /// repeated submission, foreign planes, an aggregated double count) is
    /// refused whole.
    pub fn apply_losses(&mut self, owner: u16, wing: u32, losses: &[(Option<u32>, u32)]) -> Result<(), LossError> {
        if losses.is_empty() || losses.iter().any(|&(_, count)| count == 0) {
            return Err(LossError::CountZero);
        }
        match self.wings.get(&wing) {
            Some(w) if w.owner == owner => {}
            Some(_) => return Err(LossError::WingOwnerMismatch { wing, owner }),
            None => return Err(LossError::UnknownWing(wing)),
        }
        let mut seen = std::collections::BTreeSet::new();
        for &(model, count) in losses {
            if !seen.insert(model) {
                return Err(LossError::DuplicateEntry { model });
            }
            let have = match model {
                Some(model) => self.wings.get(&wing).and_then(|w| w.named.get(&model)).copied().unwrap_or(0),
                None => self.wings.get(&wing).map_or(0, |w| w.anonymous),
            };
            if have == 0 {
                return Err(LossError::UnknownBatch { model });
            }
            if have < count {
                return Err(LossError::InsufficientBatch { model, have, want: count });
            }
        }
        for &(model, count) in losses {
            let Some(assignment) = validated(self.wings.get(&wing)) else {
                continue;
            };
            let role = assignment.role;
            let have = assignment.batch_of(model).unwrap_or(0);
            let taken = self.take_physical_batches(owner, role, Some(wing), model, count, have);
            debug_assert!(taken.is_ok(), "validated aircraft physical losses");
            if let Some(assignment) = validated(self.wings.get_mut(&wing)) {
                match model {
                    Some(model) => {
                        if let Some(held) = validated(assignment.named.get_mut(&model)) {
                            *held -= count;
                        }
                    }
                    None => assignment.anonymous -= count,
                }
            }
        }
        self.drop_empty_batch(wing, None);
        for &(model, _) in losses {
            self.drop_empty_batch(wing, model);
        }
        Ok(())
    }

    // -- engine-driven shrinkage ------------------------------------------

    /// Brings the wing's assignment down to `to_count` planes after the
    /// engine shrank it without model knowledge (`reconcile_forces`,
    /// capitulation): the anonymous batch gives up planes first, then named
    /// batches by model id ascending. `to_count` 0 disbands the assignment.
    /// Trimming to the current or a higher count is a no-op.
    pub fn trim_wing(&mut self, owner: u16, wing: u32, to_count: u32) -> Result<(), TrimError> {
        let current = match self.wings.get(&wing) {
            Some(w) if w.owner == owner => w.total(),
            Some(_) => return Err(TrimError::WingOwnerMismatch { wing, owner }),
            None => return Err(TrimError::UnknownWing(wing)),
        };
        if to_count >= current {
            return Ok(());
        }
        let mut remove = current - to_count;
        let anon = remove.min(self.wings.get(&wing).map_or(0, |w| w.anonymous));
        if anon > 0 {
            let (role, held) = self.wings.get(&wing).map_or((Default::default(), 0), |w| (w.role, w.anonymous));
            let taken = self.take_physical_batches(owner, role, Some(wing), None, anon, held);
            debug_assert!(taken.is_ok(), "validated anonymous trim");
            if let Some(assignment) = validated(self.wings.get_mut(&wing)) {
                assignment.anonymous -= anon;
            }
            remove -= anon;
        }
        if remove > 0 {
            let models: Vec<u32> = self.wings.get(&wing).map(|w| w.named.keys().copied().collect()).unwrap_or_default();
            for model in models {
                if remove == 0 {
                    break;
                }
                let Some(listed) = validated(self.wings.get(&wing).and_then(|w| w.named.get(&model)).copied()) else {
                    continue;
                };
                let take = remove.min(listed);
                let role = self.wings.get(&wing).map_or_else(Default::default, |w| w.role);
                let taken = self.take_physical_batches(owner, role, Some(wing), Some(model), take, listed);
                debug_assert!(taken.is_ok(), "validated named trim");
                if let Some(assignment) = validated(self.wings.get_mut(&wing)) {
                    assignment.named.entry(model).and_modify(|count| *count -= take);
                }
                remove -= take;
            }
        }
        self.drop_empty_batch(wing, None);
        let models: Vec<u32> = self.wings.get(&wing).map(|w| w.named.keys().copied().collect()).unwrap_or_default();
        for model in models {
            self.drop_empty_batch(wing, Some(model));
        }
        self.reconcile_origin_losses();
        Ok(())
    }

    // -- sortie groups -----------------------------------------------------

    /// Splits the wing's sortie count across its batches: each batch flies
    /// `floor(count ? efficiency / 100)` planes and the deficit (at most one
    /// per batch) goes to the largest remainders, ties by model id ascending,
    /// anonymous last. Batches with zero apportioned planes are omitted.
    /// `sortie_total` must be exactly what the engine's `sortie_planes`
    /// produces for the wing's batch total at `efficiency`, so the caller and
    /// the ledger describe the same wing.
    pub fn wing_sortie_batches(
        &self,
        src: &impl ServiceModelSource,
        owner: u16,
        wing: u32,
        sortie_total: u32,
        efficiency: u8,
    ) -> Result<Vec<SortieBatch>, SortieError> {
        let assignment = match self.wings.get(&wing) {
            Some(w) if w.owner == owner => w,
            Some(_) => return Err(SortieError::WingOwnerMismatch { wing, owner }),
            None => return Err(SortieError::UnknownWing(wing)),
        };
        let role = assignment.role;
        let batches = std::iter::once((None, assignment.anonymous))
            .filter(|&(_, count)| count > 0)
            .chain(assignment.named.iter().map(|(&model, &count)| (Some(model), count)));
        let total: u64 = batches.clone().map(|(_, count)| u64::from(count)).sum();
        let expected = total * u64::from(efficiency) / 100;
        if u64::from(sortie_total) != expected {
            return Err(SortieError::InconsistentSortie { sortie: sortie_total, expected: u32::try_from(expected).unwrap_or(u32::MAX) });
        }
        let resolve = |model: Option<u32>, planes: u32| {
            let (stats, attack_stated) = match model {
                Some(model) => match src.resolve_model(model) {
                    Ok(Some(spec)) => (spec.stats, spec.attack_stated),
                    Ok(None) => return Err(SortieError::UnknownModel(model)),
                    Err(issue) => return Err(SortieError::UnresolvableModel { model, issue }),
                },
                None => {
                    let stats = src.anonymous_stats(owner, role).ok_or(SortieError::AnonymousStatsUnknown { owner, role })?;
                    (stats, true)
                }
            };
            Ok(SortieBatch { model, role, planes, stats, attack_stated })
        };
        let count = usize::from(assignment.anonymous > 0) + assignment.named.len();
        // Nothing to apportion for one batch, full strength or no flight.
        // Resolve only flying batches, in the same order as mixed sorties.
        if count > 0 && sortie_total == 0 {
            return Ok(Vec::new());
        }
        if count == 1 {
            return batches.map(|(model, _)| resolve(model, sortie_total)).collect();
        }
        if count > 0 && efficiency == 100 {
            return batches.map(|(model, planes)| resolve(model, planes)).collect();
        }
        let batches: Vec<_> = batches.collect();
        let quotas: Vec<u64> = batches.iter().map(|&(_, count)| u64::from(count) * u64::from(efficiency) / 100).collect();
        let remainders: Vec<u64> = batches.iter().map(|&(_, count)| u64::from(count) * u64::from(efficiency) % 100).collect();
        // With `sortie_total == expected` the deficit is at most batch
        // count - 1 (every batch carries a remainder below 100); the checked
        // subtraction only refuses a caller that bypasses `sortie_planes`.
        let Some(deficit) = u64::from(sortie_total).checked_sub(quotas.iter().sum::<u64>()) else {
            return Err(SortieError::InconsistentSortie { sortie: sortie_total, expected: u32::try_from(expected).unwrap_or(u32::MAX) });
        };
        if deficit >= batches.len() as u64 {
            return Err(SortieError::InconsistentSortie { sortie: sortie_total, expected: u32::try_from(expected).unwrap_or(u32::MAX) });
        }
        let mut order: Vec<(u64, (u8, u32), usize)> =
            remainders.iter().zip(&batches).enumerate().map(|(i, (&remainder, &batch))| (remainder, batch_key(batch), i)).collect();
        order.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut planes: Vec<u32> = quotas.iter().map(|&q| aoww_save::cast::to_u32(q)).collect();
        for &(_, _, i) in order.iter().take(aoww_save::cast::to_usize(deficit)) {
            if let Some(count) = planes.get_mut(i) {
                *count += 1;
            }
        }
        batches.into_iter().zip(planes).filter(|(_, n)| *n > 0).map(|((model, _), n)| resolve(model, n)).collect()
    }

    // -- invariants and persistence ----------------------------------------

    /// Checks every ledger invariant against the adapter: positive counts,
    /// one batch per model per wing, every named batch's model in the wing's
    /// role, and the subset rule against the engine's role totals. Used by
    /// tests and offered to the integration for debug assertions.
    pub fn check_invariants(&self, src: &impl ServiceModelSource) -> Result<(), String> {
        for (&owner, stock) in &self.stock {
            if owner == u16::MAX {
                return Err(RestoreError::ReservedOwner.to_string());
            }
            if stock.anonymous.values().any(|&count| count == 0) || stock.named.values().any(|&count| count == 0) {
                return Err(RestoreError::ZeroCount { owner, what: "stock" }.to_string());
            }
        }
        for assignment in self.wings.values() {
            if assignment.owner == u16::MAX {
                return Err(RestoreError::ReservedOwner.to_string());
            }
            if assignment.named.values().any(|&count| count == 0) {
                return Err(RestoreError::ZeroCount { owner: assignment.owner, what: "wing batch" }.to_string());
            }
        }
        let mut origin_sums = BTreeMap::<(u16, Option<u32>, u32), u64>::new();
        for (&(owner, wing, model, sender), &count) in &self.origins {
            if owner == u16::MAX || sender == u16::MAX || count == 0 {
                return Err(RestoreError::InvalidOrigins.to_string());
            }
            let have = wing.map_or_else(
                || self.stock.get(&owner).and_then(|s| s.named.get(&model)).copied().unwrap_or(0),
                |id| self.wings.get(&id).filter(|w| w.owner == owner).and_then(|w| w.named.get(&model)).copied().unwrap_or(0),
            );
            let sum = origin_sums.entry((owner, wing, model)).or_default();
            *sum += count as u64;
            if *sum > have as u64 {
                return Err(RestoreError::InvalidOrigins.to_string());
            }
        }
        if !self.properties.is_empty() {
            let mut marked = BTreeMap::<(u16, Option<u32>, Option<u32>, ServiceRole), u64>::new();
            let mut donors = BTreeMap::<(u16, Option<u32>, Option<u32>, ServiceRole, Option<u16>), u64>::new();
            for (&(owner, role, wing, model, sender, reliability_delta_ppm), &count) in &self.properties {
                let persisted = reliability_delta_ppm != 0 || (model.is_none() && sender.is_some());
                if owner == u16::MAX || sender == Some(u16::MAX) || count == 0 || !persisted {
                    return Err(RestoreError::InvalidProperties.to_string());
                }
                let have = if let Some(id) = wing {
                    self.wings.get(&id).filter(|w| w.owner == owner && w.role == role).and_then(|w| w.batch_of(model)).unwrap_or(0) as u64
                } else {
                    self.stock.get(&owner).map_or(0, |s| {
                        model.map_or_else(|| s.anonymous.get(&role).copied().unwrap_or(0), |m| s.named.get(&m).copied().unwrap_or(0))
                    }) as u64
                };
                let group_role = if model.is_some() { ServiceRole::Fighter } else { role };
                let all = marked.entry((owner, wing, model, group_role)).or_default();
                *all += count as u64;
                if *all > have {
                    return Err(RestoreError::InvalidProperties.to_string());
                }
                if let Some(model) = model {
                    let capacity = sender.map_or_else(
                        || have.saturating_sub(origin_sums.get(&(owner, wing, model)).copied().unwrap_or(0)),
                        |s| self.origins.get(&(owner, wing, model, s)).copied().unwrap_or(0) as u64,
                    );
                    let n = donors.entry((owner, wing, Some(model), group_role, sender)).or_default();
                    *n += count as u64;
                    if *n > capacity {
                        return Err(RestoreError::InvalidProperties.to_string());
                    }
                }
            }
        }
        for &(owner, role, _, model, _, _) in self.properties.keys() {
            if let Some(model) = model {
                let actual = src.resolve_model(model).map_err(|e| e.to_string())?.ok_or("unknown aircraft property model")?;
                if actual.role != role {
                    return Err(format!("country {owner} aircraft property role disagrees with actual model {model}"));
                }
            }
        }
        let mut owners = BTreeSet::new();
        let mut role_totals = BTreeMap::<(u16, ServiceRole), i64>::new();
        for (&owner, stock) in &self.stock {
            owners.insert(owner);
            for (&model, &count) in &stock.named {
                let spec = src
                    .resolve_model(model)
                    .map_err(|e| format!("country {owner} stocks unresolvable model {model}: {e}"))?
                    .ok_or_else(|| format!("country {owner} stocks unknown model {model}"))?;
                *role_totals.entry((owner, spec.role)).or_default() += count as i64;
            }
            for (&role, &count) in &stock.anonymous {
                *role_totals.entry((owner, role)).or_default() += count as i64;
            }
        }
        for assignment in self.wings.values() {
            if assignment.wing == 0 {
                return Err(format!("wing {} has a bad identity", assignment.wing));
            }
            let wing_total = assignment.total();
            if wing_total == 0 {
                return Err(format!("wing {} keeps an empty assignment", assignment.wing));
            }
            for &model in assignment.named.keys() {
                let spec = src
                    .resolve_model(model)
                    .map_err(|e| format!("wing {} flies unresolvable model {model}: {e}", assignment.wing))?
                    .ok_or_else(|| format!("wing {} flies unknown model {model}", assignment.wing))?;
                if spec.role != assignment.role {
                    return Err(format!("wing {} flies {} but model {model} is a {}", assignment.wing, assignment.role, spec.role));
                }
            }
            owners.insert(assignment.owner);
            *role_totals.entry((assignment.owner, assignment.role)).or_default() += wing_total as i64;
        }
        for owner in owners {
            for role in ServiceRole::ALL {
                let total = src.role_total(owner, role).ok_or_else(|| format!("country {owner} has no {} total", role))?;
                let ledger = role_totals.get(&(owner, role)).copied().unwrap_or(0);
                if ledger > total {
                    return Err(format!("country {owner} ledger holds {ledger} {} planes, more than the {total} reported", role));
                }
            }
        }
        Ok(())
    }

    // -- internals ----------------------------------------------------------

    /// Removes a stock entry that reached zero (empty entries must not be
    /// persisted or counted), and the whole stock record when it empties.
    pub(super) fn drop_empty_stock(&mut self, owner: u16, model: Option<u32>, role: ServiceRole) {
        let empty = {
            let Some(stock) = self.stock.get_mut(&owner) else { return };
            match model {
                Some(model) => {
                    if stock.named.get(&model) == Some(&0) {
                        stock.named.remove(&model);
                    }
                }
                None => {
                    if stock.anonymous.get(&role) == Some(&0) {
                        stock.anonymous.remove(&role);
                    }
                }
            }
            stock.named.is_empty() && stock.anonymous.is_empty()
        };
        if empty {
            self.stock.remove(&owner);
        }
    }

    /// Removes a batch entry that reached zero, and the wing assignment when
    /// nothing is left.
    pub(super) fn drop_empty_batch(&mut self, wing: u32, model: Option<u32>) {
        let Some(assignment) = self.wings.get_mut(&wing) else { return };
        if let Some(model) = model
            && assignment.named.get(&model) == Some(&0)
        {
            assignment.named.remove(&model);
        }
        if assignment.total() == 0 {
            self.wings.remove(&wing);
        }
    }
}

/// Sort key for apportionment ties: named batches by model id ascending,
/// anonymous last.
pub(super) fn batch_key(batch: (Option<u32>, u32)) -> (u8, u32) {
    match batch.0 {
        Some(model) => (0, model),
        None => (1, 0),
    }
}

/// A lookup that earlier validation guarantees; a miss is a logic error that
/// debug builds report and release builds skip instead of panicking.
fn validated<T>(found: Option<T>) -> Option<T> {
    debug_assert!(found.is_some(), "validated ledger entry is missing");
    found
}
