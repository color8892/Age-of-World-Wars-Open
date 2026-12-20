//! Edits that one domain's rules make to another domain's state, kept on that state's own type.
//!
//! World split plan, steps 5 and 6. Some economy rules change diplomacy, war contributions, missile
//! stock or training queues, and some air rules change supply disruption, the land front, the
//! crews of air wings in exile, the weekly bombing and convoy tallies and the bombing share of war
//! score. Special projects are politics' own (step 7); the nuclear strike that wrecks a facility, the
//! AI's facility repair and the land rules that bind supportive scientists change them here. A nuclear
//! strike also takes wrecked wings off raid cargo, and resetting a missile owner prunes it from the
//! origins of the missiles that raids and passing lend-lease shipments carry. Air volunteers add to the
//! tension their sender has generated, and sea supply raises a port's hub supply. Land rules (step 4's
//! scattered writes) buy military spirits with air experience, put back the player's manual recruiting
//! flag after raising a railway gun, add script templates, drop the training and garrison manpower of a
//! deleted template, grandfather historical light tank designs and their production lines, and queue
//! border war events. These methods hold those writes beside the data, so a rule asks the state to change
//! instead of reaching into its fields. Each one writes at once and in the caller's order, exactly as the
//! code it replaced, so results do not change.
use crate::state::division_template::DivisionTemplate;
use crate::state::exile_air::ExileAirWing;
use crate::state::peace::WarContribution;
use crate::state::raids::{ActiveRaid, RaidHistory};
use crate::state::supportive_scientists::SupportScientist;
use crate::types::{AirMission, AirWing, AirWingType, Training};
use crate::world_domain_state::{
    ArmyCommandState, BuildingState, Commerce, ConflictState, DiplomacyState, EquipmentState, EventQueueState, OccupationState,
    PeopleState, ProductionState, ResourceState, SpecialProjectState, TrainingState, WarGoalState,
};
use crate::world_runtime_state::{
    AirState, CombatScratch, CountryRuntime, FactionState, LogisticsState, NavalState, Statecraft, StrategicWeaponsState, WarState,
};
use aoww_country::ai::{BuildingKind, Construction, Event, Project, WarRecord};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::shipments::{MissileOriginLot, MissileOriginPool, draw_lots, merge_lots};
use aoww_types::CountryId;
use std::collections::BTreeSet;

impl DiplomacyState {
    /// Turn the embargo from `from` on `to` on or off; false when it was already so.
    pub fn set_embargo(&mut self, from: u16, to: u16, on: bool) -> bool {
        toggle_sorted(&mut self.embargoes, (from, to), on)
    }

    /// Give `a` and `b` access to each other's market, once.
    pub fn open_market_access(&mut self, a: u16, b: u16) {
        toggle_sorted(&mut self.market_access, (a.min(b), a.max(b)), true);
    }
}

/// Put `key` into the sorted list or take it out; false when it was already so.
fn toggle_sorted(rows: &mut Vec<(u16, u16)>, key: (u16, u16), on: bool) -> bool {
    match (rows.binary_search(&key), on) {
        (Err(i), true) => rows.insert(i, key),
        (Ok(i), false) => {
            rows.remove(i);
        }
        _ => return false,
    }
    true
}

impl WarState {
    /// Add war score that `actor` earned against `enemy`.
    pub fn add_war_contribution(&mut self, actor: u16, enemy: u16, score: f64) {
        match self.war_contribution.iter_mut().find(|r| r.actor == actor && r.enemy == enemy) {
            Some(r) => r.score += score,
            None => self.war_contribution.push(WarContribution { actor, enemy, score }),
        }
    }

    /// Take `cut` from what `actor` earned against each of `enemies`, down to zero.
    pub fn cut_war_contribution(&mut self, actor: u16, enemies: &[u16], cut: f64) {
        for r in self.war_contribution.iter_mut().filter(|r| r.actor == actor && enemies.contains(&r.enemy)) {
            r.score = (r.score - cut).max(0.0);
        }
    }

    /// Take `cut` from the first row of what `actor` earned against `enemy`, down to zero.
    pub fn cut_first_war_contribution(&mut self, actor: u16, enemy: u16, cut: f64) {
        if let Some(r) = self.war_contribution.iter_mut().find(|r| r.actor == actor && r.enemy == enemy) {
            r.score = (r.score - cut).max(0.0);
        }
    }

    /// Take the wings in `destroyed` off every raid's cargo, as a nuclear strike that wrecks them on
    /// the ground does.
    pub fn drop_raid_cargo_wings(&mut self, destroyed: &BTreeSet<u32>) {
        for raid in &mut self.conflicts.active_raids {
            raid.cargo.retain(|cargo| cargo.wing.is_none_or(|id| !destroyed.contains(&id)));
        }
    }

    /// Call `f` on the origin lots of each missile flight that a raid carries, in raid order.
    pub fn for_each_raid_missile_origins(&mut self, mut f: impl FnMut(&mut Vec<MissileOriginLot>)) {
        for r in &mut self.conflicts.active_raids {
            if let Some(flight) = &mut r.missile {
                f(&mut flight.origins);
            }
        }
    }
}

impl Commerce {
    /// Call `f` on the missile origin lots of each lend-lease shipment at sea that neither comes from
    /// nor goes to `country`, in shipment and pool order.
    pub fn for_each_passing_missile_origins(&mut self, country: CountryId, mut f: impl FnMut(&mut Vec<MissileOriginLot>)) {
        for shipment in &mut self.lend_lease.lend_lease_shipments {
            if shipment.sender == country || shipment.receiver == country {
                continue;
            }
            for pool in &mut shipment.missile_origins {
                f(&mut pool.lots);
            }
        }
    }
}

impl CountryRuntime {
    /// Add `millionths` of building hit points bombed in `enemy` this week, saturating.
    pub fn add_weekly_bombed(&mut self, enemy: usize, millionths: i64) {
        add_saturating(&mut self.weekly_bombed, enemy, millionths);
    }

    /// Add `convoys` convoys that `enemy` lost this week, saturating.
    pub fn add_weekly_convoys_lost(&mut self, enemy: usize, convoys: i64) {
        add_saturating(&mut self.weekly_convoys_lost, enemy, convoys);
    }

    /// Add `tension` to the world tension that country `c` has generated, saturating; a missing country is ignored.
    pub fn add_tension_generated(&mut self, c: usize, tension: i32) {
        if let Some(slot) = self.tension_generated.get_mut(c) {
            *slot = slot.saturating_add(tension);
        }
    }

    /// Take `cut(row)` off each row of the bombing share of war score, in row order, then drop the
    /// rows that fell to zero. Returns `(actor, enemy, cut)` for every row, in the same order.
    pub fn decay_bombing_war_score(&mut self, cut: impl FnMut(&WarContribution) -> f64) -> Vec<(u16, u16, f64)> {
        decay_rows(&mut self.bombing_war_score, cut)
    }
}

/// `tally[i] += n`, saturating; a missing index is ignored.
fn add_saturating(tally: &mut [i64], i: usize, n: i64) {
    if let Some(t) = tally.get_mut(i) {
        *t = t.saturating_add(n);
    }
}

fn decay_rows(rows: &mut Vec<WarContribution>, mut cut: impl FnMut(&WarContribution) -> f64) -> Vec<(u16, u16, f64)> {
    let mut cuts = Vec::with_capacity(rows.len());
    for r in rows.iter_mut() {
        let c = cut(r);
        r.score -= c;
        cuts.push((r.actor, r.enemy, c));
    }
    rows.retain(|r| r.score > 1e-9);
    cuts
}

impl StrategicWeaponsState {
    /// Take `n` of the `held` missiles of one model from its donated lots, foreign ones last.
    pub fn draw_missile_origins(&mut self, owner: CountryId, model: u32, held: u32, n: u32) -> Vec<MissileOriginLot> {
        let key = (owner, model);
        if let Ok(i) = self.missile_lend_lease_origins.binary_search_by_key(&key, |p| (CountryId(p.owner), p.model))
            && let Some(pool) = self.missile_lend_lease_origins.get_mut(i)
        {
            let selected = draw_lots(&mut pool.lots, held, n);
            if pool.lots.is_empty() {
                self.missile_lend_lease_origins.remove(i);
            }
            selected
        } else {
            Vec::new()
        }
    }

    /// Store a country's stock of one missile model after `n` of `held` left it.
    pub fn take_missile_stock(&mut self, owner: CountryId, model: u32, held: u32, n: u32) {
        if let Some(stock) = self.missile_stock.get_mut(owner.index()) {
            if held == n {
                stock.remove(&model);
            } else {
                stock.insert(model, held - n);
            }
        }
    }

    /// Record donated lots that arrived in a country's stock of one missile model.
    pub fn add_missile_origins(&mut self, owner: CountryId, model: u32, lots: Vec<MissileOriginLot>) {
        if lots.is_empty() {
            return;
        }
        let key = (owner, model);
        let i = match self.missile_lend_lease_origins.binary_search_by_key(&key, |p| (CountryId(p.owner), p.model)) {
            Ok(i) => i,
            Err(i) => {
                self.missile_lend_lease_origins.insert(i, MissileOriginPool { owner: owner.raw(), model, lots: Vec::new() });
                i
            }
        };
        if let Some(pool) = self.missile_lend_lease_origins.get_mut(i) {
            merge_lots(&mut pool.lots, lots);
        }
    }
}

impl TrainingState {
    /// The queue entries `run` of country `c`, for a rule that changes a whole training run.
    pub fn training_run_mut(&mut self, c: usize, run: std::ops::Range<usize>) -> Option<&mut [Training]> {
        self.training.get_mut(c).and_then(|q| q.get_mut(run))
    }

    /// Set whether the player recruits for country `c`; a missing country is ignored.
    pub fn set_recruit_manual(&mut self, c: usize, manual: bool) {
        if let Some(slot) = self.recruit_manual.get_mut(c) {
            *slot = manual;
        }
    }

    /// Add `template` to country `c`'s templates (a missing country gets none) and move the next
    /// template id on to `next_id`.
    pub fn add_template(&mut self, c: usize, template: DivisionTemplate, next_id: u32) {
        if let Some(list) = self.templates.get_mut(c) {
            list.push(template);
        }
        self.next_template_id = next_id;
    }

    /// Drop country `c`'s queued training of the template at `index`.
    pub fn drop_training_of_template(&mut self, c: usize, index: u8) {
        if let Some(q) = self.training.get_mut(c) {
            q.retain(|t| t.template_id != index);
        }
    }

    /// Put `n` copies of `entry` at the end of country `c`'s training queue.
    pub fn queue_training(&mut self, c: usize, entry: Training, n: usize) {
        if let Some(q) = self.training.get_mut(c) {
            q.extend(std::iter::repeat_n(entry, n));
        }
    }

    /// Put `entry` into country `c`'s training queue at `at`, as a run grows by one.
    pub fn insert_training(&mut self, c: usize, at: usize, entry: Training) {
        if let Some(q) = self.training.get_mut(c) {
            q.insert(at, entry);
        }
    }

    /// Replace country `c`'s whole training queue, as an equipment refit that redrew it does.
    pub fn replace_training_queue(&mut self, c: usize, queue: Vec<Training>) {
        if let Some(slot) = self.training.get_mut(c) {
            *slot = queue;
        }
    }

    /// Take `sender` out of the origins of the named equipment that every division in training holds.
    pub fn clear_training_origin_sender(&mut self, sender: u16) {
        for training in self.training.iter_mut().flatten() {
            training.named_equipment.clear_origin_sender(sender);
        }
    }

    /// Set the next template id to `next_template_id`, then add `template` to country `c`'s templates
    /// and return its index; None, with the id still set, when the country has no template list.
    pub fn push_template(&mut self, c: usize, template: DivisionTemplate, next_template_id: u32) -> Option<usize> {
        self.next_template_id = next_template_id;
        let ts = self.templates.get_mut(c)?;
        ts.push(template);
        Some(ts.len() - 1)
    }
}

impl ResourceState {
    /// Drop country `c`'s raise to its synthetic refineries; a missing country is ignored.
    pub fn clear_refinery_rubber_bonus(&mut self, c: usize) {
        if let Some(bonus) = self.refinery_rubber_bonus.get_mut(c) {
            *bonus = 0;
        }
    }
}

impl OccupationState {
    /// Empty country `c`'s garrison manpower; a missing country is ignored.
    pub fn clear_garrison_manpower(&mut self, c: usize) {
        if let Some(gm) = self.garrison_manpower.get_mut(c) {
            *gm = 0;
        }
    }
}

impl EventQueueState {
    /// Queue `event` to fire for country `c` on `day`, with `from` as FROM.
    pub fn queue_event(&mut self, day: u32, event: u32, c: u16, from: u16) {
        self.pending_events.push((day, event, c, from));
    }
}

impl AirState {
    /// Take `xp` air experience from country `c`; a missing country is ignored.
    pub fn spend_air_experience(&mut self, c: usize, xp: i32) {
        if let Some(slot) = self.experience.get_mut(c) {
            *slot -= xp;
        }
    }
}

impl EquipmentState {
    /// Let country `c`'s designs from index `from` on whose id is in `ids` be used without their technology.
    pub fn allow_designs_without_tech(&mut self, c: usize, from: usize, ids: &[u32]) {
        if let Some(designs) = self.equipment_designs.get_mut(c).and_then(|d| d.get_mut(from..)) {
            for d in designs {
                if ids.contains(&d.id) {
                    d.allow_without_tech = true;
                }
            }
        }
    }
}

impl ProductionState {
    /// Put the named tank `model` on each of country `c`'s tank lines that has no model yet, and start their
    /// next item over, since category IC does not fit a named model's cost.
    pub fn assign_unset_tank_lines(&mut self, c: usize, model: u32) {
        if let Some(lines) = self.production_lines.get_mut(c) {
            for line in lines {
                if line.equipment_type == EquipmentType::Tanks && line.design_id == 0 {
                    line.design_id = model;
                    line.progress = 0;
                }
            }
        }
    }

    /// Take country `c`'s construction queue out to work on it; empty when the country has none.
    pub fn take_build_queue(&mut self, c: usize) -> Vec<Project> {
        self.build_queue.get_mut(c).map(std::mem::take).unwrap_or_default()
    }

    /// Replace country `c`'s construction queue with `queue`.
    pub fn set_build_queue(&mut self, c: usize, queue: Vec<Project>) {
        if let Some(slot) = self.build_queue.get_mut(c) {
            *slot = queue;
        }
    }

    /// Add `project` at the end of country `c`'s construction queue; false when the country has no queue.
    pub fn push_build_project(&mut self, c: usize, project: Project) -> bool {
        let Some(queue) = self.build_queue.get_mut(c) else {
            return false;
        };
        queue.push(project);
        true
    }

    /// Put `projects` in front of country `c`'s construction queue, keeping both in order.
    pub fn prepend_build_projects(&mut self, c: usize, mut projects: Vec<Project>) {
        if let Some(queue) = self.build_queue.get_mut(c) {
            projects.append(queue);
            *queue = projects;
        }
    }

    /// Mark whether the player builds for country `c`, so the AI picks no projects.
    pub fn set_build_manual(&mut self, c: usize, on: bool) {
        if let Some(slot) = self.build_manual.get_mut(c) {
            *slot = on;
        }
    }
}

impl BuildingState {
    /// Rebuild one sabotaged infrastructure level of `province`.
    pub fn repair_infra_damage(&mut self, province: usize) {
        if let Some(d) = self.infra_damage.get_mut(province) {
            *d -= 1;
        }
    }

    /// Add one infrastructure level built during the game to `province`.
    pub fn raise_infra_bonus(&mut self, province: usize) {
        if let Some(b) = self.infra_bonus.get_mut(province) {
            *b += 1;
        }
    }

    /// Repair one damaged military (`military`) or civilian factory of state `s` back into a live one.
    pub fn repair_factory(&mut self, s: usize, military: bool) {
        let (damage, live) =
            if military { (&mut self.state_mil_damage, &mut self.state_mil) } else { (&mut self.state_civ_damage, &mut self.state_civ) };
        if let Some(d) = damage.get_mut(s) {
            *d -= 1;
        }
        if let Some(b) = live.get_mut(s) {
            *b += 1;
        }
    }

    /// Repair one damaged land fort level of `province` back into a live one.
    pub fn repair_land_fort(&mut self, province: usize) {
        if let Some(d) = self.land_fort_damage.get_mut(province) {
            *d -= 1;
        }
        if let Some(f) = self.land_forts.get_mut(province) {
            *f += 1;
        }
    }

    /// Turn one factory of state `s` into the other kind: a civilian one into a military one when
    /// `to_military`, otherwise the other way round.
    pub fn convert_factory(&mut self, s: usize, to_military: bool) {
        let (from, to) = if to_military { (&mut self.state_civ, &mut self.state_mil) } else { (&mut self.state_mil, &mut self.state_civ) };
        if let Some(f) = from.get_mut(s) {
            *f -= 1;
        }
        if let Some(t) = to.get_mut(s) {
            *t += 1;
        }
    }

    /// Add one finished level of a state building `kind` to state `s`. Air bases stop at 10; kinds that are
    /// not kept per state (forts, infrastructure, railways, reactors, facilities, ports) change nothing.
    pub fn add_state_building(&mut self, s: usize, kind: BuildingKind) {
        match kind {
            BuildingKind::EnergyInfrastructure => add_level(&mut self.state_energy_infrastructure, s),
            BuildingKind::IndustrialInfrastructure => add_level(&mut self.state_industrial_infrastructure, s),
            BuildingKind::RocketSite => add_level(&mut self.state_rocket_sites, s),
            BuildingKind::AntiAir => add_level(&mut self.state_anti_air, s),
            BuildingKind::Radar => add_level(&mut self.state_radar, s),
            BuildingKind::CivilFactory => add_count(&mut self.state_civ, s),
            BuildingKind::MilitaryFactory => add_count(&mut self.state_mil, s),
            BuildingKind::Dockyard => add_count(&mut self.state_dock, s),
            BuildingKind::AirBase => {
                if let Some(v) = self.state_air_base.get_mut(s) {
                    *v = (*v + 1).min(10);
                }
            }
            BuildingKind::Refinery => add_count(&mut self.state_refinery, s),
            _ => {}
        }
    }

    /// Add one coastal (`coastal`) or land fort level to `province`.
    pub fn add_fort_level(&mut self, province: usize, coastal: bool) {
        let forts = if coastal { &mut self.coastal_forts } else { &mut self.land_forts };
        if let Some(f) = forts.get_mut(province) {
            *f += 1;
        }
    }
}

fn add_level(levels: &mut [u8], i: usize) {
    if let Some(v) = levels.get_mut(i) {
        *v += 1;
    }
}

fn add_count(counts: &mut [i32], i: usize) {
    if let Some(v) = counts.get_mut(i) {
        *v += 1;
    }
}

impl LogisticsState {
    /// Raise the supply disruption of a province by `amount`, saturating.
    pub fn add_supply_disruption(&mut self, province: usize, amount: u32) {
        if let Some(d) = self.supply_disruption.get_mut(province) {
            *d = d.saturating_add(amount);
        }
    }

    /// Add `added` millionths of a train lost by `victim` to its carry; the whole trains lost.
    pub fn carry_train_loss(&mut self, victim: usize, added: u64) -> u64 {
        let accumulated = self.train_loss_carry.get(victim).copied().unwrap_or(0).saturating_add(added);
        if let Some(carry) = self.train_loss_carry.get_mut(victim) {
            *carry = accumulated % 1_000_000;
        }
        accumulated / 1_000_000
    }

    /// Supply a province from the sea: raise its hub supply to at least `supply` and mark it as reached
    /// by a naval route. A missing province is ignored.
    pub fn supply_by_sea(&mut self, province: usize, supply: f32) {
        if let Some(hs) = self.hub_supply.get_mut(province) {
            *hs = hs.max(supply);
        }
        if let Some(rc) = self.rail_connected.get_mut(province) {
            *rc = crate::RAIL_NAVAL;
        }
    }
}

impl CombatScratch {
    /// Put a province on this hour's land front, once, while the front has room.
    pub fn add_front_province(&mut self, province: u32) {
        if let Some(in_front) = self.in_front.get_mut(province as usize)
            && !*in_front
            && let Some(slot) = self.front.get_mut(self.front_len)
        {
            *in_front = true;
            *slot = province;
            self.front_len += 1;
        }
    }
}

impl PeopleState {
    /// Set the crews of air wings in exile and the exile veteran manpower together, as an aircraft
    /// service change commits them or as a refused change puts them back.
    pub fn set_exile_air_crews(&mut self, air_wings: Vec<ExileAirWing>, veteran_manpower: Vec<i64>) {
        self.exile.air_wings = air_wings;
        self.exile.veteran_manpower = veteran_manpower;
    }

    /// Drop every agency collaboration of `country`: its own agency's whole list, and its rows in every
    /// other agency's list, in country order. The agencies are intel's own, though they sit in `people`.
    pub fn clear_agency_collaboration_with(&mut self, country: CountryId) {
        for (builder, agency) in self.agency.iter_mut().enumerate() {
            if let Some(agency) = agency {
                if builder == country.index() {
                    agency.collaboration.clear();
                } else {
                    agency.collaboration.retain(|&(target, _)| target != country);
                }
            }
        }
    }
}

impl SpecialProjectState {
    /// A nuclear strike on a province wrecks every special-project facility there.
    pub fn wreck_facilities_at(&mut self, province: u32) {
        for facility in &mut self.sp_facilities {
            if facility.province == province {
                facility.damage = 1000;
            }
        }
    }

    /// Repair the first damaged facility of a specialization in a province; whether one was found.
    pub fn repair_damaged_facility(&mut self, province: u32, specialization: Option<u8>) -> bool {
        if let Some(f) =
            self.sp_facilities.iter_mut().find(|f| f.province == province && Some(f.specialization) == specialization && f.damage > 0)
        {
            f.damage = 0;
            f.repair_speed_modifier = 0;
            true
        } else {
            false
        }
    }

    /// Bind a supportive scientist, replacing the scientist's earlier binding (sorted by scientist).
    pub fn bind_support_scientist(&mut self, entry: SupportScientist) {
        match self.sp_support.binary_search_by_key(&entry.scientist, |s| s.scientist) {
            Err(index) => self.sp_support.insert(index, entry),
            Ok(index) => {
                if let Some(slot) = self.sp_support.get_mut(index) {
                    *slot = entry;
                }
            }
        }
    }

    /// Drop a scientist's supportive binding.
    pub fn unbind_support_scientist(&mut self, scientist: u32) {
        self.sp_support.retain(|s| s.scientist != scientist);
    }

    /// Keep only these supportive bindings (the ones still active, in their order).
    pub fn keep_support_bindings(&mut self, retained: Vec<SupportScientist>) {
        self.sp_support = retained;
    }
}

#[cfg(test)]
#[path = "owner_methods_tests.rs"]
mod tests;

impl ConflictState {
    /// The active raid at `i`, for the raid rules to change in place.
    pub fn raid_mut(&mut self, i: usize) -> Option<&mut ActiveRaid> {
        self.active_raids.get_mut(i)
    }

    /// The active raid with id `id`, for the raid rules to change in place.
    pub fn raid_by_id_mut(&mut self, id: u32) -> Option<&mut ActiveRaid> {
        self.active_raids.iter_mut().find(|r| r.id == id)
    }

    /// Take the active raid at `i` off the list; panics when `i` is out of range, like `Vec::remove`.
    pub fn take_raid(&mut self, i: usize) -> ActiveRaid {
        self.active_raids.remove(i)
    }

    /// Put a raid taken with [`Self::take_raid`] back at `i`.
    pub fn put_raid_back(&mut self, i: usize, raid: ActiveRaid) {
        self.active_raids.insert(i, raid);
    }

    /// Record a finished raid in the raid history.
    pub fn record_raid(&mut self, history: RaidHistory) {
        self.raid_history.push(history);
    }

    /// Drop every raid in the history that `country` made or suffered.
    pub fn forget_raid_history_of(&mut self, country: CountryId) {
        self.raid_history.retain(|r| r.actor != country && r.victim != country);
    }
}

impl AirState {
    /// Add a wing that a raid assembled as cargo.
    pub fn add_raid_cargo_wing(&mut self, wing: AirWing) {
        self.wings.push(wing);
    }

    /// Remove the wing with id `id`.
    pub fn remove_wing(&mut self, id: u32) {
        self.wings.retain(|w| w.id != id);
    }

    /// Take up to `losses` planes off `owner`'s wing `id`; the planes lost and the wing's type, or
    /// `None` when the wing is not there.
    pub fn lose_wing_planes(&mut self, id: u32, owner: u16, losses: u32) -> Option<(u32, AirWingType)> {
        let i = self.wings.iter().position(|w| w.id == id && w.owner == owner)?;
        let wing = self.wings.get_mut(i)?;
        let loss = losses.min(wing.count);
        wing.count -= loss;
        Some((loss, wing.wing_type))
    }

    /// Give `owner`'s wing `id` back the mission it flew before a raid took it.
    pub fn restore_wing_mission(&mut self, id: u32, owner: u16, mission: AirMission) {
        if let Some(wing) = self.wings.iter_mut().find(|w| w.id == id && w.owner == owner) {
            wing.mission = mission;
        }
    }

    /// Take the divisions in `removed` out of `owner`'s airborne plan `plan`: whether the plan is left
    /// with no division, or `None` when the plan is not there.
    pub fn remove_air_invasion_divisions(&mut self, plan: u32, owner: u16, removed: &[u32]) -> Option<bool> {
        let p = self.invasions.iter_mut().find(|p| p.id == plan && p.owner == owner)?;
        p.divisions.retain(|id| !removed.contains(id));
        Some(p.divisions.is_empty())
    }

    /// Drop `owner`'s airborne plan `plan`.
    pub fn drop_air_invasion(&mut self, plan: u32, owner: u16) {
        self.invasions.retain(|p| !(p.id == plan && p.owner == owner));
    }
}

impl NavalState {
    /// Drop the naval invasion plan `plan`.
    pub fn drop_naval_invasion(&mut self, plan: u32) {
        self.invasions.retain(|p| p.id != plan);
    }
}

impl StrategicWeaponsState {
    /// Add `n` bombs back to country `c`'s stock of one kind, saturating; a missing country is ignored.
    pub fn return_nuclear_stock(&mut self, c: usize, thermonuclear: bool, n: u32) {
        if let Some(stock) = self.nuclear_stock.get_mut(c).and_then(|s| s.get_mut(usize::from(thermonuclear))) {
            *stock = stock.saturating_add(n);
        }
    }

    /// Take `n` bombs of one kind from country `c`'s stock for a raid; a missing country is ignored.
    pub fn draw_nuclear_stock(&mut self, c: usize, thermonuclear: bool, n: u32) {
        if let Some(stock) = self.nuclear_stock.get_mut(c).and_then(|s| s.get_mut(usize::from(thermonuclear))) {
            *stock -= n;
        }
    }

    /// Reset `country`'s bombs: empty its stock and production, and drop the strikes it launched or
    /// that land in provinces it controls, and the history it made or suffered.
    pub fn reset_nuclear_of(&mut self, country: CountryId, controller: &[CountryId]) {
        if let Some(stock) = self.nuclear_stock.get_mut(country.index()) {
            *stock = [0; 2];
        }
        if let Some(prod) = self.nuclear_production.get_mut(country.index()) {
            *prod = Default::default();
        }
        self.nuclear_strikes.retain(|s| s.actor != country && controller.get(s.target as usize) != Some(&country));
        self.nuclear_history.retain(|r| r.strike.actor != country && r.victim != country);
    }
}

impl ArmyCommandState {
    /// Take division `id` out of every army.
    pub fn drop_division_from_armies(&mut self, id: u32) {
        for army in &mut self.armies {
            army.divisions.retain(|&d| d != id);
        }
    }

    /// Put division `id` back into `owner`'s army `army`; false when there is no such army.
    pub fn return_division_to_army(&mut self, army: u32, owner: u16, id: u32) -> bool {
        match self.armies.iter_mut().find(|a| a.id == army && a.owner == owner) {
            Some(a) => {
                a.divisions.push(id);
                true
            }
            None => false,
        }
    }
}

impl DiplomacyState {
    /// Add `target` to the countries `c` guarantees, keeping the list sorted; a missing country is ignored.
    pub fn add_guarantee(&mut self, c: usize, target: u16) {
        if let Some(list) = self.guarantees.get_mut(c) {
            list.push(target);
            list.sort_unstable();
        }
    }

    /// Withdraw `c`'s guarantee of `target`.
    pub fn remove_guarantee(&mut self, c: usize, target: u16) {
        if let Some(list) = self.guarantees.get_mut(c) {
            list.retain(|&t| t != target);
        }
    }

    /// Drop the truces that have run out by `day`.
    pub fn expire_truces(&mut self, day: u32) {
        self.truces.retain(|t| t.2 > day);
    }
}

impl FactionState {
    /// Forget the day country `c` joined its faction.
    pub fn clear_joined_day(&mut self, c: usize) {
        if let Some(slot) = self.joined_day.get_mut(c) {
            *slot = None;
        }
    }

    /// Drop the rules of the faction country `c` leads.
    pub fn clear_faction_rules(&mut self, c: usize) {
        if let Some(rules) = self.rules.get_mut(c) {
            rules.clear();
        }
    }
}

impl WarGoalState {
    /// Set or clear the war goal country `c` is justifying, as (target, day it is ready).
    pub fn set_justifying(&mut self, c: usize, justifying: Option<(u16, u32)>) {
        if let Some(slot) = self.justifying.get_mut(c) {
            *slot = justifying;
        }
    }
}

impl Statecraft {
    /// The periodic decay of world tension by one step.
    pub fn ease_world_tension(&mut self) {
        self.world_tension.tension -= 1;
    }
}

impl WarState {
    /// Add a war to the war log.
    pub fn log_war(&mut self, record: WarRecord) {
        self.war_log.push(record);
    }

    /// Keep the war log entries `keep` accepts.
    pub fn retain_war_log(&mut self, keep: impl FnMut(&WarRecord) -> bool) {
        self.war_log.retain(keep);
    }

    /// Forget the war goal origins between countries `a` and `b`, in either direction.
    pub fn forget_goal_origins_between(&mut self, a: u16, b: u16) {
        self.war_goal_origins.retain(|r| !((r.owner == a && r.target == b) || (r.owner == b && r.target == a)));
    }
}

impl EventQueueState {
    /// Add an entry to the event log.
    pub fn log_event(&mut self, event: Event) {
        self.events.push(event);
    }
}

impl CountryRuntime {
    /// Replace country `c`'s construction state; a missing country is ignored.
    pub fn set_construction(&mut self, c: usize, construction: Construction) {
        if let Some(slot) = self.construction.get_mut(c) {
            *slot = construction;
        }
    }

    /// Note that country `c` declared war on `day`.
    pub fn set_last_war(&mut self, c: usize, day: u32) {
        if let Some(con) = self.construction.get_mut(c) {
            con.last_war = Some(day);
        }
    }

    /// Take country `c`'s single construction target, with the progress already put into it.
    pub fn take_construction_target(&mut self, c: usize) -> Option<((u32, BuildingKind), i64)> {
        let con = self.construction.get_mut(c)?;
        let target = con.target.take()?;
        Some((target, con.progress))
    }

    /// Reset the progress of country `c`'s single construction target.
    pub fn clear_construction_progress(&mut self, c: usize) {
        if let Some(con) = self.construction.get_mut(c) {
            con.progress = 0;
        }
    }
}

impl OccupationState {
    /// Raise state `s`'s compliance to at least `compliance`.
    pub fn raise_state_compliance(&mut self, s: usize, compliance: u16) {
        if let Some(slot) = self.state_compliance.get_mut(s) {
            *slot = (*slot).max(compliance);
        }
    }

    /// Set the country state `s`'s compliance belongs to.
    pub fn set_state_compliance_owner(&mut self, s: usize, owner: u16) {
        if let Some(slot) = self.state_compliance_owner.get_mut(s) {
            *slot = owner;
        }
    }
}
