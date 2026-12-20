use super::*;

impl ShipRuntime {
    pub fn new() -> ShipRuntime {
        Self::default()
    }

    /// Discards one retired country without reusing global ship/fleet IDs.
    pub fn remove_country(&mut self, owner: u16) {
        self.ships.retain(|ship| ship.owner != owner);
        self.fleets.retain(|fleet| fleet.owner != owner);
    }

    pub fn ships(&self) -> impl Iterator<Item = &ShipInstance> {
        self.ships.values()
    }

    pub fn fleets(&self) -> impl Iterator<Item = &FleetRecord> {
        self.fleets.values()
    }

    pub fn ship(&self, id: ShipId) -> Option<&ShipInstance> {
        self.ships.get(&id.0)
    }

    /// Add experience to one real available ship without changing its identity
    /// or reducing experience already above a training cap. The World owns the
    /// elapsed-hour gate; this leaf layer validates only the physical mutation.
    pub fn gain_ship_experience(&mut self, id: ShipId, gain: f32, cap: f32) -> Result<f32, String> {
        if !gain.is_finite() || gain < 0.0 || !cap.is_finite() || !(0.0..=1.0).contains(&cap) {
            return Err("invalid ship experience gain or cap".into());
        }
        let ship = self.ships.get_mut(&id.0).ok_or("unknown ship")?;
        if ship.status != ShipStatus::Available {
            return Err("ship is not available for experience".into());
        }
        let before = ship.experience;
        if before < cap {
            ship.experience = aoww_types::cast::f64_to_f32((before as f64 + gain as f64).min(cap as f64));
        }
        Ok(ship.experience - before)
    }

    /// A national instant equipment reward keeps identity, orders and damage fraction.
    pub fn update_equipment_strength(&mut self, id: ShipId, max: f32) -> Result<(), String> {
        if !max.is_finite() || max <= 0.0 {
            return Err("invalid equipment maximum strength".into());
        }
        let ship = self.ships.get_mut(&id.0).ok_or("unknown ship")?;
        ship.hp = (ship.hp / ship.hp_max * max).clamp(0.0, max);
        ship.hp_max = max;
        Ok(())
    }

    pub fn rebase_fleet(&mut self, id: FleetId, port: u32) -> Result<(), String> {
        let fleet = self.fleets.get_mut(&id.0).ok_or("unknown fleet")?;
        fleet.base_prov = Some(port);
        for id in &fleet.members {
            self.ships.get_mut(id).ok_or("missing fleet member")?.home_port = Some(port);
        }
        Ok(())
    }
    pub fn fleet(&self, id: FleetId) -> Option<&FleetRecord> {
        self.fleets.get(&id.0)
    }

    /// The World navigation adapter sets the physical port only on arrival.
    /// Sailing reserve ships have no dock and cannot receive dockyard work.
    pub fn set_ship_port(&mut self, owner: u16, id: ShipId, port: Option<u32>) -> Result<(), String> {
        let ship = self.ships.get_mut(&id.0).ok_or("unknown ship")?;
        if ship.owner != owner || ship.status == ShipStatus::Sunk {
            return Err("ship unavailable or foreign".into());
        }
        if port.is_none() && ship.status == ShipStatus::Repairing {
            return Err("repairing ship cannot leave port".into());
        }
        ship.home_port = port;
        Ok(())
    }

    /// Mark an existing ship unavailable during a dockyard refit.
    pub fn set_dockyard_unavailable(&mut self, owner: u16, id: ShipId, unavailable: bool) -> Result<(), String> {
        let ship = self.ships.get_mut(&id.0).ok_or("unknown ship")?;
        if ship.owner != owner || ship.status == ShipStatus::Sunk {
            return Err("ship unavailable or foreign".into());
        }
        if unavailable && ship.home_port.is_none() {
            return Err("ship has no port".into());
        }
        ship.status = if unavailable { ShipStatus::Repairing } else { ShipStatus::Available };
        Ok(())
    }

    /// Complete a catalog-authorized directional hull conversion on the existing identity.
    pub fn finish_refit_with_catalog(
        &mut self,
        owner: u16,
        id: ShipId,
        design: &crate::naval_ship_catalog::ResolvedDesign,
        class: &str,
        catalog: &crate::naval_ship_catalog::ShipCatalog,
    ) -> Result<(), String> {
        let ship = self.ships.get(&id.0).ok_or("unknown ship")?;
        if !catalog.can_convert_hull(&ship.hull, &design.hull) {
            return Err("source hull is not permitted by the conversion target".into());
        }
        self.finish_validated_refit(owner, id, design, class)
    }

    pub(super) fn finish_validated_refit(
        &mut self,
        owner: u16,
        id: ShipId,
        design: &crate::naval_ship_catalog::ResolvedDesign,
        class: &str,
    ) -> Result<(), String> {
        let ship = self.ships.get_mut(&id.0).ok_or("unknown ship")?;
        if ship.owner != owner || ship.status == ShipStatus::Sunk {
            return Err("refit requires a live owned ship".into());
        }
        let max = design.stats.max_strength;
        if !max.is_finite() || max <= 0.0 {
            return Err("invalid refit maximum strength".into());
        }
        ship.hp = (ship.hp / ship.hp_max * max).clamp(0.0, max);
        ship.hp_max = max;
        ship.hull = design.hull.clone();
        ship.variant = design.variant.clone();
        ship.role = match design.ship_kind.as_deref() {
            Some("capital_ship" | "carrier") => ShipRole::Capital,
            Some("screen_ship") => ShipRole::Screen,
            Some("submarine") => ShipRole::Submarine,
            _ => ship.role,
        };
        ship.class = class.to_owned();
        ship.status = ShipStatus::Available;
        Ok(())
    }

    // -- ownership changes -------------------------------------------------

    /// Transfers one captured physical ship into the new owner's reserve.
    /// Location and the legal capture condition belong to World. Identity,
    /// design source, damage, name and experience survive the transfer.
    pub fn capture_ship(&mut self, id: ShipId, to: u16) -> Result<(), String> {
        let ship = self.ships.get(&id.0).ok_or("unknown captured ship")?;
        if ship.status == ShipStatus::Sunk || ship.hp <= 0.0 || ship.owner == to {
            return Err("capture requires a live foreign ship".into());
        }
        let fleet = ship.fleet;
        if let Some(fleet) = fleet
            && let Some(record) = self.fleets.get_mut(&fleet.0)
        {
            record.members.remove(&id.0);
        }
        let ship = self.ships.get_mut(&id.0).ok_or("unknown captured ship")?;
        ship.owner = to;
        ship.fleet = None;
        ship.status = ShipStatus::Available;
        Ok(())
    }

    /// Hands one whole named fleet ??its record and every member ??to another
    /// country (a civil war's split): the ships keep their identities, names
    /// and HP, only the flag changes. Returns whether the fleet exists; sunk
    /// ships cannot be in a fleet, so nothing else can fail.
    pub fn transfer_fleet_ownership(&mut self, fleet: FleetId, to: u16) -> bool {
        let Some(f) = self.fleets.get_mut(&fleet.0) else { return false };
        f.owner = to;
        let members: Vec<u64> = f.members.iter().copied().collect();
        for id in members {
            if let Some(s) = self.ships.get_mut(&id) {
                s.owner = to;
            }
        }
        true
    }

    /// Hands every ship and fleet of `from` to `to` (a civil war's winner
    /// taking over the loser's navy whole). Sunk records move too ??they are
    /// the same fleet's history. Returns how many ships changed hands.
    pub fn transfer_country_navy(&mut self, from: u16, to: u16) -> u32 {
        if from == to {
            return 0;
        }
        let mut moved = 0;
        for f in self.fleets.values_mut().filter(|f| f.owner == from) {
            f.owner = to;
        }
        for s in self.ships.values_mut().filter(|s| s.owner == from) {
            s.owner = to;
            moved += 1;
        }
        moved
    }

    /// Divides a country's navy with another owner (a civil war's split):
    /// whole fleets first, then reserve ships, in stable id order, until each
    /// role reaches a `ratio` share of what `from` holds. Ships keep their
    /// identities, names and HP. Returns how many ships moved. A whole fleet
    /// that would overshoot its role's share is left behind, so the named
    /// share can be slightly under the ratio ??the caller's aggregate split
    /// is what keeps the totals exact.
    pub fn split_country_navy(&mut self, from: u16, to: u16, ratio: f64) -> u32 {
        if from == to || !ratio.is_finite() || ratio <= 0.0 {
            return 0;
        }
        if ratio >= 1.0 {
            return self.transfer_country_navy(from, to);
        }
        fn index(role: ShipRole) -> usize {
            match role {
                ShipRole::Capital => 0,
                ShipRole::Screen => 1,
                ShipRole::Submarine => 2,
                ShipRole::Other => 3,
            }
        }
        let mut have = [0u32; 4];
        for s in self.ships.values().filter(|s| s.owner == from && s.status != ShipStatus::Sunk) {
            if let Some(n) = have.get_mut(index(s.role)) {
                *n += 1;
            }
        }
        let mut want = have.map(|n| aoww_types::cast::f64_to_u32((n as f64 * ratio).round()));
        let mut moved = 0u32;
        let fleet_ids: Vec<u64> = self.fleets.values().filter(|f| f.owner == from).map(|f| f.id.0).collect();
        for fid in fleet_ids {
            if want == [0; 4] {
                break;
            }
            let Some(f) = self.fleets.get(&fid) else { continue };
            let members: Vec<u64> = f.members.iter().copied().collect();
            let mut roles = [0u32; 4];
            let mut live = 0u32;
            for id in &members {
                if let Some(s) = self.ships.get(id)
                    && s.status != ShipStatus::Sunk
                {
                    if let Some(n) = roles.get_mut(index(s.role)) {
                        *n += 1;
                    }
                    live += 1;
                }
            }
            if live == 0 || roles.iter().zip(&want).any(|(role, wanted)| role > wanted) {
                continue;
            }
            if self.transfer_fleet_ownership(FleetId(fid), to) {
                for (wanted, role) in want.iter_mut().zip(roles) {
                    *wanted -= role;
                }
                moved += live;
            }
        }
        let mut reserves: Vec<u64> =
            self.ships.values().filter(|s| s.owner == from && s.fleet.is_none() && s.status != ShipStatus::Sunk).map(|s| s.id.0).collect();
        reserves.sort_unstable();
        for id in reserves {
            if want == [0; 4] {
                break;
            }
            let Some(ship) = self.ships.get_mut(&id) else { continue };
            let Some(wanted) = want.get_mut(index(ship.role)) else { continue };
            if *wanted == 0 {
                continue;
            }
            ship.owner = to;
            *wanted -= 1;
            moved += 1;
        }
        moved
    }

    /// Ships that can fight or sail (not sunk), in id order.
    pub fn active_ships(&self) -> impl Iterator<Item = &ShipInstance> {
        self.ships.values().filter(|s| s.status != ShipStatus::Sunk)
    }

    /// The not-sunk ships of one fleet in id order: what filtering
    /// [`ShipRuntime::active_ships`] by `fleet` yields, read from the members.
    pub fn fleet_active_ships(&self, id: FleetId) -> impl Iterator<Item = &ShipInstance> {
        self.fleets
            .get(&id.0)
            .into_iter()
            .flat_map(|f| f.members.iter())
            .filter_map(|m| self.ships.get(m))
            .filter(move |s| s.fleet == Some(id) && s.status != ShipStatus::Sunk)
    }

    // -- registration ------------------------------------------------------

    /// Registers one ship and hands out its stable id. Structural validity
    /// only: hp bounds, experience bounds, and an existing, same-owner fleet
    /// when the ship starts in one. A refused registration consumes no id.
    pub fn register(&mut self, ship: ShipDraft) -> Result<ShipId, RegisterError> {
        if !ship.hp_max.is_finite() || ship.hp_max <= 0.0 {
            return Err(RegisterError::InvalidHpMax(ship.hp_max));
        }
        if !ship.hp.is_finite() || !(0.0..=ship.hp_max).contains(&ship.hp) {
            return Err(RegisterError::InvalidHp { hp: ship.hp, hp_max: ship.hp_max });
        }
        if !ship.experience.is_finite() || !(0.0..=1.0).contains(&ship.experience) {
            return Err(RegisterError::InvalidExperience(ship.experience));
        }
        if let Some(fid) = ship.fleet {
            match self.fleets.get(&fid.0) {
                None => return Err(RegisterError::UnknownFleet(fid)),
                Some(f) if f.owner != ship.owner => return Err(RegisterError::ForeignFleet(fid)),
                Some(_) => {}
            }
        }
        let next = self.next_ship_id.checked_add(1).ok_or(RegisterError::IdExhausted)?;
        let id = ShipId(self.next_ship_id);
        self.next_ship_id = next;
        let instance = ShipInstance {
            id,
            owner: ship.owner,
            class: ship.class,
            role: ship.role,
            hull: ship.hull,
            variant: ship.variant,
            name: ship.name,
            fleet: ship.fleet,
            home_port: ship.home_port,
            hp: ship.hp,
            hp_max: ship.hp_max,
            status: ShipStatus::Available,
            experience: ship.experience,
            pride: ship.pride,
            sunk_day: None,
        };
        self.ships.insert(id.0, instance);
        if let Some(fid) = ship.fleet
            && let Some(fleet) = self.fleets.get_mut(&fid.0)
        {
            fleet.members.insert(id.0);
        }
        Ok(id)
    }

    /// Creates an empty fleet and hands out its id.
    pub fn create_fleet(&mut self, owner: u16, name: impl Into<String>, base_prov: Option<u32>) -> FleetId {
        let id = FleetId(self.next_fleet_id);
        self.next_fleet_id += 1;
        self.fleets.insert(id.0, FleetRecord { id, owner, name: name.into(), base_prov, members: BTreeSet::new() });
        id
    }

    /// The id the next [`ShipRuntime::register`] will hand out.
    pub fn next_ship_id(&self) -> u64 {
        self.next_ship_id
    }

    /// The id the next [`ShipRuntime::create_fleet`] will hand out.
    pub fn next_fleet_id(&self) -> u64 {
        self.next_fleet_id
    }

    /// The id the next [`ShipRuntime::create_fleet`] will hand out, for plans
    /// that name a new fleet ([`TransferStep::CreateFleet`]).
    pub fn peek_next_fleet_id(&self) -> FleetId {
        FleetId(self.next_fleet_id)
    }

    // -- derived aggregates ------------------------------------------------

    /// Active (not sunk) ships of one fleet, derived from the members.
    pub fn fleet_counts(&self, id: FleetId) -> Option<ForceCounts> {
        let f = self.fleets.get(&id.0)?;
        let mut c = ForceCounts::default();
        for &m in &f.members {
            if let Some(s) = self.ships.get(&m)
                && s.status != ShipStatus::Sunk
            {
                c.add(s.role);
            }
        }
        Some(c)
    }

    /// A country's active ships, derived from the instances.
    pub fn country_counts(&self, owner: u16) -> ForceCounts {
        let mut c = ForceCounts::default();
        for s in self.ships.values().filter(|s| s.owner == owner && s.status != ShipStatus::Sunk) {
            c.add(s.role);
        }
        c
    }

    /// A country's sunk ships, derived from the records.
    #[cfg(test)]
    pub fn sunk_counts(&self, owner: u16) -> ForceCounts {
        let mut c = ForceCounts::default();
        for s in self.ships.values().filter(|s| s.owner == owner && s.status == ShipStatus::Sunk) {
            c.add(s.role);
        }
        c
    }

    // -- validation --------------------------------------------------------

    /// Checks every structural invariant. Empty = valid.
    pub fn validate(&self) -> Vec<RuntimeViolation> {
        let mut out = Vec::new();
        for s in self.ships.values() {
            if !s.hp_max.is_finite() || s.hp_max <= 0.0 {
                out.push(RuntimeViolation::InvalidHpMax { ship: s.id, hp_max: s.hp_max });
                continue;
            }
            if !s.hp.is_finite() || !(0.0..=s.hp_max).contains(&s.hp) {
                out.push(RuntimeViolation::InvalidHp { ship: s.id, hp: s.hp, hp_max: s.hp_max });
            }
            if !s.experience.is_finite() || !(0.0..=1.0).contains(&s.experience) {
                out.push(RuntimeViolation::InvalidExperience { ship: s.id, experience: s.experience });
            }
            match (s.status, s.sunk_day) {
                (ShipStatus::Sunk, None) => out.push(RuntimeViolation::SunkWithoutDay { ship: s.id }),
                (ShipStatus::Sunk, _) => {
                    if let Some(fid) = s.fleet {
                        out.push(RuntimeViolation::SunkInFleet { ship: s.id, fleet: fid });
                    }
                }
                (_, Some(_)) => out.push(RuntimeViolation::SunkDayOnLiveShip { ship: s.id }),
                _ => {}
            }
            if s.status == ShipStatus::Repairing && s.home_port.is_none() {
                out.push(RuntimeViolation::RepairingWithoutPort { ship: s.id });
            }
            if let Some(fid) = s.fleet {
                let Some(f) = self.fleets.get(&fid.0) else {
                    out.push(RuntimeViolation::DanglingFleetRef { ship: s.id, fleet: fid });
                    continue;
                };
                if !f.members.contains(&s.id.0) {
                    out.push(RuntimeViolation::BackrefWithoutMembership { ship: s.id, fleet: fid });
                }
                if f.owner != s.owner {
                    out.push(RuntimeViolation::ForeignMember { fleet: fid, ship: s.id });
                }
                if s.status == ShipStatus::Sunk {
                    out.push(RuntimeViolation::SunkInFleet { ship: s.id, fleet: fid });
                }
            }
        }
        for f in self.fleets.values() {
            for &m in &f.members {
                let Some(s) = self.ships.get(&m) else {
                    out.push(RuntimeViolation::DanglingMember { fleet: f.id, ship: ShipId(m) });
                    continue;
                };
                if s.fleet != Some(f.id) {
                    out.push(RuntimeViolation::MemberWithoutBackref { fleet: f.id, ship: ShipId(m) });
                }
            }
        }
        if let Some(max_known) = self.ships.values().next_back().map(|row| row.id.0)
            && self.next_ship_id <= max_known
        {
            out.push(RuntimeViolation::StaleShipIdGenerator { next: self.next_ship_id, max_known });
        }
        if let Some(max_known) = self.fleets.values().next_back().map(|row| row.id.0)
            && self.next_fleet_id <= max_known
        {
            out.push(RuntimeViolation::StaleFleetIdGenerator { next: self.next_fleet_id, max_known });
        }
        out.dedup();
        out
    }

    // -- sinking -----------------------------------------------------------

    /// Marks ships sunk. All-or-nothing: an unknown ship, an already-sunk ship
    /// (sinking happens exactly once) or a duplicate request refuses the whole
    /// batch and changes nothing. Sunk ships leave their fleet and every
    /// active set; the record stays. Returns `(ship, killer country)` pairs in
    /// request order.
    pub fn mark_sunk(&mut self, requests: &[SinkRequest], day: u32) -> Result<Vec<(ShipId, Option<u16>)>, SinkError> {
        let mut seen = BTreeSet::new();
        for r in requests {
            if !seen.insert(r.ship) {
                return Err(SinkError::DuplicateRequest(r.ship));
            }
            let Some(s) = self.ships.get(&r.ship.0) else { return Err(SinkError::UnknownShip(r.ship)) };
            if s.status == ShipStatus::Sunk {
                return Err(SinkError::AlreadySunk(r.ship));
            }
        }
        let mut sunk = Vec::new();
        for r in requests {
            let Some(s) = self.ships.get_mut(&r.ship.0) else { unreachable!("validated above") };
            if let Some(fid) = s.fleet.take()
                && let Some(f) = self.fleets.get_mut(&fid.0)
            {
                f.members.remove(&r.ship.0);
            }
            s.status = ShipStatus::Sunk;
            s.sunk_day = Some(day);
            sunk.push((r.ship, r.by));
        }
        Ok(sunk)
    }

    // -- transfer plans ----------------------------------------------------

    /// Validates a transfer plan without touching state. The plan is walked
    /// step by step (a `CreateFleet` makes its id usable for later steps);
    /// unknown ships and fleets, foreign ownership, sunk ships, no-op moves
    /// and ships moved twice are all refused.
    pub fn validate_transfer(&self, plan: &TransferPlan) -> Result<(), Vec<TransferError>> {
        let mut errors = Vec::new();
        let mut next_fleet = self.next_fleet_id;
        let mut created: BTreeSet<u64> = BTreeSet::new();
        // Ships the plan itself moves, to catch duplicates within the plan.
        let mut moved: BTreeSet<u64> = BTreeSet::new();
        for step in &plan.steps {
            match step {
                TransferStep::CreateFleet { fleet, .. } => {
                    if fleet.0 != next_fleet {
                        errors.push(TransferError::StaleFleetId(*fleet));
                    }
                    next_fleet += 1;
                    created.insert(fleet.0);
                }
                TransferStep::ToFleet { ship, fleet } => {
                    if let Some(e) = self.check_move(plan.owner, *ship, &moved) {
                        errors.push(e);
                        continue;
                    }
                    if let Some(s) = self.ships.get(&ship.0)
                        && s.fleet == Some(*fleet)
                    {
                        errors.push(TransferError::DuplicateShip(*ship));
                        continue;
                    }
                    if let Some(f) = self.fleets.get(&fleet.0) {
                        if f.owner != plan.owner {
                            errors.push(TransferError::ForeignFleet(*fleet));
                        }
                    } else if !created.contains(&fleet.0) {
                        errors.push(TransferError::UnknownFleet(*fleet));
                        continue;
                    }
                    moved.insert(ship.0);
                }
                TransferStep::ToReserve { ship } => {
                    if let Some(e) = self.check_move(plan.owner, *ship, &moved) {
                        errors.push(e);
                        continue;
                    }
                    if let Some(s) = self.ships.get(&ship.0)
                        && s.fleet.is_none()
                    {
                        errors.push(TransferError::DuplicateShip(*ship));
                        continue;
                    }
                    moved.insert(ship.0);
                }
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors) }
    }

    /// One ship's pre-move state: unknown, foreign, sunk, or already moved by
    /// this plan.
    pub(super) fn check_move(&self, owner: u16, ship: ShipId, moved: &BTreeSet<u64>) -> Option<TransferError> {
        if moved.contains(&ship.0) {
            return Some(TransferError::DuplicateShip(ship));
        }
        let Some(s) = self.ships.get(&ship.0) else { return Some(TransferError::UnknownShip(ship)) };
        if s.owner != owner {
            return Some(TransferError::ForeignShip(ship));
        }
        if s.status == ShipStatus::Sunk {
            return Some(TransferError::SunkShip(ship));
        }
        None
    }

    /// Validates, then applies, a transfer plan atomically. On any validation
    /// error the runtime is unchanged.
    pub fn apply_transfer(&mut self, plan: &TransferPlan) -> Result<TransferSummary, Vec<TransferError>> {
        self.validate_transfer(plan)?;
        let mut created = 0u32;
        let mut moved = 0u32;
        for step in &plan.steps {
            match step {
                TransferStep::CreateFleet { fleet, name, base } => {
                    self.fleets.insert(
                        fleet.0,
                        FleetRecord { id: *fleet, owner: plan.owner, name: name.clone(), base_prov: *base, members: BTreeSet::new() },
                    );
                    self.next_fleet_id = self.next_fleet_id.max(fleet.0 + 1);
                    created += 1;
                }
                TransferStep::ToFleet { ship, fleet } => {
                    self.detach(ship.0);
                    if let Some(s) = self.ships.get_mut(&ship.0) {
                        s.fleet = Some(*fleet);
                    }
                    if let Some(f) = self.fleets.get_mut(&fleet.0) {
                        f.members.insert(ship.0);
                    }
                    moved += 1;
                }
                TransferStep::ToReserve { ship } => {
                    self.detach(ship.0);
                    moved += 1;
                }
            }
        }
        Ok(TransferSummary { fleets_created: created, ships_moved: moved })
    }

    pub(super) fn detach(&mut self, ship: u64) {
        if let Some(s) = self.ships.get_mut(&ship)
            && let Some(old) = s.fleet.take()
            && let Some(f) = self.fleets.get_mut(&old.0)
        {
            f.members.remove(&ship);
        }
    }

    // -- repair ------------------------------------------------------------

    /// Plans one day of port repair for the ships the caller nominated (it
    /// knows which ships are in port; this runtime does not model sailing).
    /// Capability comes from the adapter, port validity from the adapter ??an
    /// `Unknown` port never passes. Deterministic: candidates are served in
    /// ship-id order, so allocation does not depend on input order.
    #[cfg(test)]
    pub fn plan_repair(&self, owner: u16, day: u32, candidates: &[ShipId], env: &dyn RepairEnvironment, rules: &RepairRules) -> RepairPlan {
        let mut plan = RepairPlan { owner, day, assignments: Vec::new(), skipped: Vec::new() };
        let mut capability = env.capability(owner).max(0.0);
        let mut seen = BTreeSet::new();
        let mut ordered: Vec<ShipId> = candidates.to_vec();
        ordered.sort();
        for ship in ordered {
            if !seen.insert(ship) {
                plan.skipped.push((ship, RepairSkip::DuplicateRequest));
                continue;
            }
            let Some(s) = self.ships.get(&ship.0) else {
                plan.skipped.push((ship, RepairSkip::UnknownShip));
                continue;
            };
            if s.owner != owner {
                plan.skipped.push((ship, RepairSkip::ForeignShip));
                continue;
            }
            if s.status == ShipStatus::Sunk {
                plan.skipped.push((ship, RepairSkip::Sunk));
                continue;
            }
            if s.hp >= s.hp_max - f32::EPSILON {
                plan.skipped.push((ship, RepairSkip::Undamaged));
                continue;
            }
            let Some(port) = s.home_port else {
                plan.skipped.push((ship, RepairSkip::NoPort));
                continue;
            };
            match env.port_state(owner, port) {
                Tristate::True => {}
                Tristate::False => {
                    plan.skipped.push((ship, RepairSkip::PortUnavailable));
                    continue;
                }
                Tristate::Unknown => {
                    // Unknown eligibility never passes (fail closed).
                    plan.skipped.push((ship, RepairSkip::PortUnknown));
                    continue;
                }
            }
            if capability < rules.capability_per_ship - f32::EPSILON {
                if capability <= f32::EPSILON {
                    plan.skipped.push((ship, RepairSkip::NoCapability));
                    continue;
                }
                // A fractional unit repairs a proportional share of the day's
                // work; the pool is then empty and the rest of the queue is
                // refused.
                let share = capability / rules.capability_per_ship.max(f32::EPSILON);
                let amount = (rules.daily_repair_frac * s.hp_max * share).min(s.hp_max - s.hp);
                plan.assignments.push(RepairAssignment { ship, hp_repaired: amount, capability_used: capability });
                capability = 0.0;
                continue;
            }
            capability -= rules.capability_per_ship;
            let amount = (rules.daily_repair_frac * s.hp_max).min(s.hp_max - s.hp);
            plan.assignments.push(RepairAssignment { ship, hp_repaired: amount, capability_used: rules.capability_per_ship });
        }
        plan
    }

    /// Applies a repair plan produced by [`ShipRuntime::plan_repair`]. The plan
    /// is re-validated against the current state (nothing may have sunk or
    /// vanished in between); on any violation nothing is applied.
    pub fn apply_repair(&mut self, plan: &RepairPlan) -> Result<RepairSummary, Vec<RepairApplyError>> {
        let mut errors = Vec::new();
        for a in &plan.assignments {
            let Some(s) = self.ships.get(&a.ship.0) else {
                errors.push(RepairApplyError::UnknownShip(a.ship));
                continue;
            };
            if s.owner != plan.owner {
                errors.push(RepairApplyError::ForeignShip(a.ship));
                continue;
            }
            if s.status == ShipStatus::Sunk {
                errors.push(RepairApplyError::SunkShip(a.ship));
                continue;
            }
            if !a.hp_repaired.is_finite() || a.hp_repaired < 0.0 || a.hp_repaired > s.hp_max {
                errors.push(RepairApplyError::ImpossibleRepair { ship: a.ship, hp_repaired: a.hp_repaired });
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut total = 0.0f32;
        let mut completed = 0u32;
        for a in &plan.assignments {
            let Some(s) = self.ships.get_mut(&a.ship.0) else { continue };
            s.hp = (s.hp + a.hp_repaired).min(s.hp_max);
            total += a.hp_repaired;
            if s.hp >= s.hp_max - f32::EPSILON {
                s.hp = s.hp_max;
                s.status = ShipStatus::Available;
                completed += 1;
            } else {
                s.status = ShipStatus::Repairing;
            }
        }
        Ok(RepairSummary {
            ships_repaired: aoww_types::cast::to_u32(plan.assignments.len()),
            fully_repaired: completed,
            hp_restored: total,
        })
    }

    // -- combat outcome ingestion -------------------------------------------

    /// Applies one engagement's outcomes: every ship's HP after the battle.
    /// Damage only (a ship never gains HP here), HP clamped at 0, and a ship
    /// reaching 0 is marked sunk on `day` with its fleet membership removed.
    /// All-or-nothing: unknown ships, sunk ships, or an HP *rise* refuse the
    /// whole batch and change nothing.
    pub fn apply_combat_outcomes(&mut self, outcomes: &[(ShipId, f32)], day: u32) -> Result<CombatApplied, CombatApplyError> {
        let mut seen = BTreeSet::new();
        for (id, hp) in outcomes {
            if !seen.insert(id.0) {
                return Err(CombatApplyError::DuplicateShip(*id));
            }
            let Some(s) = self.ships.get(&id.0) else { return Err(CombatApplyError::UnknownShip(*id)) };
            if s.status == ShipStatus::Sunk {
                return Err(CombatApplyError::AlreadySunk(*id));
            }
            if !hp.is_finite() || *hp < 0.0 || *hp > s.hp + f32::EPSILON {
                return Err(CombatApplyError::ImpossibleHp { ship: *id, hp: *hp, hp_max: s.hp });
            }
        }
        let mut damaged = 0u32;
        let mut to_sink = Vec::new();
        for (id, hp) in outcomes {
            let Some(s) = self.ships.get_mut(&id.0) else { continue };
            let new_hp = (*hp).max(0.0).min(s.hp_max);
            if new_hp < s.hp - f32::EPSILON {
                damaged += 1;
            }
            s.hp = new_hp;
            if new_hp <= f32::EPSILON {
                to_sink.push(SinkRequest { ship: *id, by: None });
            }
        }
        if !to_sink.is_empty() {
            let sunk_ids = self.mark_sunk(&to_sink, day).map_err(|e| match e {
                SinkError::UnknownShip(s) => CombatApplyError::UnknownShip(s),
                SinkError::AlreadySunk(s) => CombatApplyError::AlreadySunk(s),
                SinkError::DuplicateRequest(s) => CombatApplyError::DuplicateShip(s),
            })?;
            Ok(CombatApplied { damaged, sunk: aoww_types::cast::to_u32(sunk_ids.len()) })
        } else {
            Ok(CombatApplied { damaged, sunk: 0 })
        }
    }

    // -- OOB ingestion -----------------------------------------------------

    /// The World supplies its executed immutable historical fit and snapshot;
    /// standalone callers keep the original catalog resolver above.
    pub fn instantiate_naval_oob_with_resolver(
        &mut self,
        catalog: &ShipCatalog,
        owner_tag: &str,
        owner_id: u16,
        oob: &NavalOob,
        resolve: &impl Fn(&str, &str, Option<&str>) -> Result<crate::naval_ship_catalog::ResolvedDesign, String>,
    ) -> OobReport {
        let mut report = OobReport::default();
        for fleet in &oob.fleets {
            let mut taskforces = Vec::new();
            for tf in &fleet.task_forces {
                let fid = self.create_fleet(
                    owner_id,
                    if tf.name.is_empty() { fleet.name.clone() } else { tf.name.clone() },
                    tf.location.or(fleet.naval_base),
                );
                report.fleets.push((fid, tf.name.clone()));
                taskforces.push(fid);
                let port = tf.location.or(fleet.naval_base);
                for ship in &tf.ships {
                    self.instantiate_oob_ship(catalog, owner_tag, owner_id, ship, fid, port, resolve, &mut report);
                }
            }
            report.parent_fleets.push((fleet.name.clone(), taskforces));
        }
        report
    }

    pub(super) fn instantiate_oob_ship(
        &mut self,
        catalog: &ShipCatalog,
        owner_tag: &str,
        owner_id: u16,
        ship: &crate::naval_ship_catalog::OobShip,
        fleet: FleetId,
        port: Option<u32>,
        resolve: &impl Fn(&str, &str, Option<&str>) -> Result<crate::naval_ship_catalog::ResolvedDesign, String>,
        report: &mut OobReport,
    ) {
        let Some(eq) = ship.equipment.iter().find(|e| e.amount >= 1) else {
            report.skipped.push(OobSkip { ship: ship.name.clone(), reason: "no equipment reference".into() });
            return;
        };
        if eq.amount != 1 {
            report.skipped.push(OobSkip { ship: ship.name.clone(), reason: format!("unsupported equipment amount {}", eq.amount) });
            return;
        }
        let design_owner = eq.design_owner.as_deref().unwrap_or(owner_tag);
        let design = match resolve(design_owner, &eq.hull, eq.version_name.as_deref()) {
            Ok(d) => d,
            Err(reason) => {
                report.skipped.push(OobSkip { ship: ship.name.clone(), reason });
                return;
            }
        };
        let Some(role) = catalog.role_of(Some(&ship.definition), Some(&eq.hull)) else {
            report.skipped.push(OobSkip { ship: ship.name.clone(), reason: format!("unknown class `{}` and hull kind", ship.definition) });
            return;
        };
        if let Some(vname) = &design.dangling_variant {
            report.warnings.push(format!(
                "`{}`: legacy variant `{vname}` is undefined in the data; registered with the base fit of `{}`",
                ship.name, eq.hull
            ));
        }
        for issue in catalog.validate_fit(&eq.hull, &design.modules, &design.upgrades) {
            report.warnings.push(format!("`{}`: historical fit retained despite submission rule: {issue}", ship.name));
        }
        if !catalog.classes.contains_key(&ship.definition) {
            report.warnings.push(format!("`{}`: class `{}` not in the class catalog; role from hull kind", ship.name, ship.definition));
        }
        let hp_max = design.stats.max_strength;
        let id = self.register(ShipDraft {
            owner: owner_id,
            class: ship.definition.clone(),
            role,
            hull: eq.hull.clone(),
            variant: design.variant.clone(),
            name: ship.name.clone(),
            fleet: Some(fleet),
            home_port: port,
            hp: hp_max,
            hp_max,
            experience: ship.start_experience_factor.unwrap_or(0.0),
            pride: ship.pride_of_the_fleet,
        });
        match id {
            Ok(id) => report.registered.push(id),
            Err(e) => report.skipped.push(OobSkip { ship: ship.name.clone(), reason: format!("registration refused: {e}") }),
        }
    }

    // -- snapshot ----------------------------------------------------------

    pub fn snapshot(&self) -> ShipRuntimeSnapshot {
        snapshot::encode(self)
    }

    /// Restores a snapshot. Every structural invariant is checked first; a
    /// damaged snapshot is refused whole, never partially loaded.
    pub fn restore(bytes: &[u8]) -> Result<ShipRuntime, RestoreError> {
        snapshot::decode(bytes)
    }
}
