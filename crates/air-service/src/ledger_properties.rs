use super::*;

impl AircraftServiceLedger {
    pub fn batch_properties_valid(&self) -> bool {
        Self::restore(self.snapshot()).is_ok()
    }
    #[cfg(test)]
    pub fn clear_batch_properties(&mut self) {
        self.properties.clear();
    }
    fn property_range(owner: u16, role: ServiceRole, wing: Option<u32>, model: Option<u32>) -> std::ops::RangeInclusive<PropertyKey> {
        (owner, role, wing, model, None, i32::MIN)..=(owner, role, wing, model, Some(u16::MAX), i32::MAX)
    }

    /// Implicit unmarked aircraft always have zero delta. Accident forecasts
    /// need the full split only if the selected model has a nonzero row.
    pub fn has_wing_reliability_delta(&self, wing: u32, model: Option<u32>) -> bool {
        if self.properties.is_empty() {
            return false;
        }
        let Some(w) = self.wings.get(&wing) else { return false };
        self.properties.range(Self::property_range(w.owner, w.role, Some(wing), model)).any(|(&(_, _, _, _, _, delta), _)| delta != 0)
    }

    pub(super) fn physical_batches(
        &self,
        owner: u16,
        role: ServiceRole,
        wing: Option<u32>,
        model: Option<u32>,
        before: u32,
    ) -> Result<Vec<ServicePropertyEntry>, String> {
        let marked: Vec<_> = self
            .properties
            .range(Self::property_range(owner, role, wing, model))
            .map(|(&(_, _, _, _, sender, reliability_delta_ppm), &count)| ServicePropertyEntry {
                owner,
                role,
                wing,
                model,
                sender,
                reliability_delta_ppm,
                count,
            })
            .collect();
        let mut provenance = BTreeMap::<Option<u16>, u64>::new();
        if let Some(model) = model {
            for (&(_, _, _, sender), &count) in self.origins.range((owner, wing, model, 0)..=(owner, wing, model, u16::MAX)) {
                provenance.insert(Some(sender), u64::from(count));
            }
            let known: u64 = provenance.values().sum();
            if known > before as u64 {
                return Err("aircraft origins exceed physical batch".into());
            }
            provenance.insert(None, before as u64 - known);
        } else {
            // An anonymous batch has no named-model origin ledger. Only its
            // actually marked production/cargo rows supply known provenance.
            for e in &marked {
                if e.sender.is_some() {
                    *provenance.entry(e.sender).or_default() += e.count as u64;
                }
            }
            let known: u64 = provenance.values().sum();
            if known > before as u64 {
                return Err("anonymous property origins exceed physical batch".into());
            }
            provenance.insert(None, before as u64 - known);
        }
        let mut result = Vec::new();
        for (sender, total) in provenance {
            let rows: Vec<_> = marked.iter().filter(|e| e.sender == sender).collect();
            let known: u64 = rows.iter().map(|e| e.count as u64).sum();
            if known > total {
                return Err("aircraft property donor mismatch".into());
            }
            if total > known {
                result.push(ServicePropertyEntry {
                    owner,
                    role,
                    wing,
                    model,
                    sender,
                    reliability_delta_ppm: 0,
                    count: aoww_save::cast::to_u32(total - known),
                });
            }
            result.extend(rows.into_iter().cloned());
        }
        Ok(result)
    }
    pub fn wing_physical_batches(&self, wing: u32) -> Vec<ServicePropertyEntry> {
        let Some(w) = self.wings.get(&wing) else {
            return Vec::new();
        };
        std::iter::once((None, w.anonymous))
            .filter(|b| b.1 > 0)
            .chain(w.named.iter().map(|(&m, &n)| (Some(m), n)))
            .flat_map(|(m, n)| {
                let rows = self.physical_batches(w.owner, w.role, Some(wing), m, n);
                debug_assert!(rows.is_ok(), "validated physical property ledger");
                rows.unwrap_or_default()
            })
            .collect()
    }
    pub fn wing_reliability_batches(&self, wing: u32) -> Vec<(Option<u32>, i32, u32)> {
        let mut counts = BTreeMap::<(Option<u32>, i32), u32>::new();
        for e in self.wing_physical_batches(wing) {
            *counts.entry((e.model, e.reliability_delta_ppm)).or_default() += e.count;
        }
        counts.into_iter().map(|((m, d), n)| (m, d, n)).collect()
    }
    /// Split an already accepted actual model sortie budget among its physical
    /// reliability/provenance rows by stable integer largest remainder.
    pub fn wing_sortie_property_batches(&self, wing: u32, model: Option<u32>, planes: u32) -> Result<Vec<ServicePropertyEntry>, String> {
        let w = self.wings.get(&wing).ok_or("unknown property sortie wing")?;
        let have = w.batch_of(model).unwrap_or(0);
        if planes > have {
            return Err("property sorties exceed actual batch".into());
        }
        if planes == 0 {
            return Ok(Vec::new());
        }
        let mut rows = self.physical_batches(w.owner, w.role, Some(wing), model, have)?;
        let mut assigned = 0u32;
        let mut remainders = Vec::new();
        for (i, e) in rows.iter_mut().enumerate() {
            let product = u64::from(e.count) * u64::from(planes);
            e.count = aoww_save::cast::to_u32(product / u64::from(have));
            assigned += e.count;
            remainders.push((product % u64::from(have), e.key(), i));
        }
        remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        for &(_, _, i) in remainders.iter().take((planes - assigned) as usize) {
            if let Some(row) = rows.get_mut(i) {
                row.count += 1;
            }
        }
        rows.retain(|e| e.count > 0);
        Ok(rows)
    }
    /// Submit casualties on the exact accepted property/provenance subbatch.
    /// This destroys physical planes too; callers must not also apply the same
    /// count through the model-only loss API. Refusal is fully atomic.
    pub fn apply_physical_property_losses(&mut self, rows: &[ServicePropertyEntry]) -> Result<(), String> {
        let mut next = self.clone();
        let mut requested = BTreeMap::<PropertyKey, u32>::new();
        let mut capacities = BTreeMap::<PropertyKey, u32>::new();
        let wings: BTreeSet<_> = rows.iter().filter_map(|e| e.wing).collect();
        for wing in wings {
            for e in next.wing_physical_batches(wing) {
                capacities.insert(e.key(), e.count);
            }
        }
        for e in rows {
            if e.count == 0
                || e.wing.is_none()
                || requested.insert(e.key(), e.count).is_some()
                || e.count > capacities.get(&e.key()).copied().unwrap_or(0)
            {
                return Err("invalid actual aircraft property casualty".into());
            }
        }
        for e in rows {
            if e.persisted() {
                *next.properties.get_mut(&e.key()).ok_or("validated property casualty missing")? -= e.count;
            }
            if let (Some(model), Some(sender)) = (e.model, e.sender) {
                *next.origins.get_mut(&(e.owner, e.wing, model, sender)).ok_or("validated donor casualty missing")? -= e.count;
            }
            let w = e.wing.and_then(|wing| next.wings.get_mut(&wing)).ok_or("validated actual casualty wing missing")?;
            match e.model {
                Some(model) => *w.named.get_mut(&model).ok_or("validated actual casualty model missing")? -= e.count,
                None => w.anonymous -= e.count,
            }
        }
        next.properties.retain(|_, n| *n > 0);
        next.origins.retain(|_, n| *n > 0);
        let wings: BTreeSet<_> = rows.iter().filter_map(|e| e.wing).collect();
        for wing in wings {
            next.drop_empty_batch(wing, None);
            for model in rows.iter().filter(|e| e.wing == Some(wing)).filter_map(|e| e.model) {
                next.drop_empty_batch(wing, Some(model));
            }
        }
        Self::restore(next.snapshot()).map_err(|e| e.to_string())?;
        *self = next;
        Ok(())
    }
    pub(super) fn take_physical_batches(
        &mut self,
        owner: u16,
        role: ServiceRole,
        wing: Option<u32>,
        model: Option<u32>,
        count: u32,
        before: u32,
    ) -> Result<Vec<ServicePropertyEntry>, String> {
        if count > before {
            return Err("aircraft physical property draw exceeds batch".into());
        }
        let full = self.physical_batches(owner, role, wing, model, before)?;
        let mut left = count;
        let mut result = Vec::new();
        for mut e in full {
            let take = left.min(e.count);
            left -= take;
            if take == 0 {
                continue;
            }
            if e.persisted() {
                let key = e.key();
                let n = self.properties.get_mut(&key).ok_or("aircraft physical property row missing")?;
                *n -= take;
            }
            if let (Some(model), Some(sender)) = (model, e.sender) {
                let n = self.origins.get_mut(&(owner, wing, model, sender)).ok_or("aircraft physical donor row missing")?;
                *n -= take;
            }
            e.count = take;
            result.push(e);
        }
        self.properties.retain(|_, n| *n > 0);
        self.origins.retain(|_, n| *n > 0);
        Ok(result)
    }
    pub fn take_stock_physical_batches(
        &mut self,
        owner: u16,
        role: ServiceRole,
        model: Option<u32>,
        count: u32,
        before: u32,
    ) -> Result<Vec<ServicePropertyEntry>, String> {
        self.take_physical_batches(owner, role, None, model, count, before)
    }
    /// Register already-received physical planes. Donor identity and frozen
    /// property are committed together, without independently sampling either.
    pub fn receive_stock_physical_batches(&mut self, rows: &[ServicePropertyEntry]) -> Result<(), String> {
        let mut next = self.clone();
        for row in rows {
            if row.owner == u16::MAX || row.sender == Some(u16::MAX) || row.wing.is_some() || row.count == 0 {
                return Err("invalid aircraft property intake identity".into());
            }
            if let (Some(model), Some(sender)) = (row.model, row.sender) {
                next.note_stock_origin(row.owner, model, sender, row.count)?;
            }
            if row.persisted() {
                let n = next.properties.entry(row.key()).or_default();
                *n = n.checked_add(row.count).ok_or("aircraft property intake overflow")?;
            }
        }
        Self::restore(next.snapshot()).map_err(|e| e.to_string())?;
        *self = next;
        Ok(())
    }
    /// Mark only actual newly produced domestic output, after its successful
    /// physical receive. Old unmarked reserves keep delta zero.
    pub fn note_stock_production_property(
        &mut self,
        owner: u16,
        role: ServiceRole,
        model: Option<u32>,
        count: u32,
        reliability_delta_ppm: i32,
    ) -> Result<(), String> {
        if count == 0 || reliability_delta_ppm == 0 {
            return Ok(());
        }
        self.receive_stock_physical_batches(&[ServicePropertyEntry {
            owner,
            role,
            wing: None,
            model,
            sender: None,
            reliability_delta_ppm,
            count,
        }])
    }
    pub(super) fn move_physical_batches(
        &mut self,
        owner: u16,
        role: ServiceRole,
        from: Option<u32>,
        to: Option<u32>,
        model: Option<u32>,
        count: u32,
        before: u32,
    ) {
        let taken = self.take_physical_batches(owner, role, from, model, count, before);
        debug_assert!(taken.is_ok(), "validated aircraft physical move");
        for mut e in taken.unwrap_or_default() {
            e.wing = to;
            if e.persisted() {
                *self.properties.entry(e.key()).or_default() += e.count;
            }
            if let (Some(model), Some(sender)) = (e.model, e.sender) {
                *self.origins.entry((owner, to, model, sender)).or_default() += e.count;
            }
        }
    }
    pub fn wing_origins(&self, wing: u32) -> Vec<(u32, u16, u32)> {
        self.origins
            .iter()
            .filter_map(|(&(owner, location, model, sender), &count)| {
                let _ = owner;
                (location == Some(wing)).then_some((model, sender, count))
            })
            .collect()
    }
    pub fn note_stock_origin(&mut self, owner: u16, model: u32, sender: u16, count: u32) -> Result<(), String> {
        if count == 0 {
            return Ok(());
        }
        if sender == u16::MAX {
            return Err("reserved aircraft origin sender".into());
        }
        let known: u64 = self.origins.range((owner, None, model, 0)..=(owner, None, model, u16::MAX)).map(|(_, n)| *n as u64).sum();
        if known + count as u64 > self.named_stock(owner, model) as u64 {
            return Err("aircraft origin exceeds physical stock".into());
        }
        let n = self.origins.entry((owner, None, model, sender)).or_default();
        *n = n.checked_add(count).ok_or("aircraft origin overflow")?;
        Ok(())
    }
    pub(super) fn take_origins(&mut self, owner: u16, wing: Option<u32>, model: u32, count: u32, before: u32) -> Vec<(u16, u32)> {
        let known: u32 = self.origins.range((owner, wing, model, 0)..=(owner, wing, model, u16::MAX)).map(|(_, n)| *n).sum();
        let mut left = count.saturating_sub(before.saturating_sub(known));
        let mut moved = Vec::new();
        for (&(_, _, _, sender), n) in self.origins.range_mut((owner, wing, model, 0)..=(owner, wing, model, u16::MAX)) {
            let take = left.min(*n);
            left -= take;
            *n -= take;
            if take > 0 {
                moved.push((sender, take));
            }
        }
        self.origins.retain(|_, n| *n > 0);
        moved
    }
    pub fn clear_origin_sender(&mut self, sender: u16) {
        self.origins.retain(|(_, _, _, s), _| *s != sender);
        let rows: Vec<_> =
            self.properties.iter().filter_map(|(&(o, r, w, m, s, d), &n)| (s == Some(sender)).then_some((o, r, w, m, d, n))).collect();
        self.properties.retain(|(_, _, _, _, s, _), _| *s != Some(sender));
        for (o, r, w, m, d, n) in rows {
            if d != 0 {
                *self.properties.entry((o, r, w, m, None, d)).or_default() += n;
            }
        }
    }
    pub fn reconcile_origin_losses(&mut self) {
        let groups: BTreeSet<_> = self.origins.keys().map(|&(owner, wing, model, _)| (owner, wing, model)).collect();
        for (owner, wing, model) in groups {
            let have = wing.map_or_else(
                || self.named_stock(owner, model),
                |id| self.wings.get(&id).filter(|w| w.owner == owner).and_then(|w| w.named.get(&model)).copied().unwrap_or(0),
            );
            let known: u32 = self.origins.range((owner, wing, model, 0)..=(owner, wing, model, u16::MAX)).map(|(_, n)| *n).sum();
            self.take_origins(owner, wing, model, known.saturating_sub(have), known);
        }
        let mut snap = self.snapshot();
        snap.reconcile_property_losses();
        self.properties = snap.properties.into_iter().map(|e| (e.key(), e.count)).collect();
    }
}
