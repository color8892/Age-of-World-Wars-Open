//! Lend-lease: a country sends equipment or fuel to a country at war, a set amount or a share of
//! its production daily, each delivery (`NProduction.LEND_LEASE_DELIVERY_TOTAL_DAYS`), or once; over land
//! at once, or in its convoys that sail the route and can be sunk. The `allow_lend_lease` game
//! rule decides who may send. See docs/country.md#lend-lease.
use super::equipment_inventory::EquipmentLots;
use super::{Bin, EquipmentType, KINDS, Static, World, equipment_inventory};
use crate::EconomyHost;
use crate::equipment_inventory::draw_equipment_named;
use crate::equipment_inventory::named_equipment_kinds;
use crate::lend_lease_aircraft::draw_cargo_aircraft;
use crate::lend_lease_aircraft::receive_cargo_aircraft;
use crate::lend_lease_experience::{Issued, note_in_batch, reconcile_in_batch};
use crate::lend_lease_missiles::missile_lend_lease_convoy_points;
use crate::lend_lease_missiles::missile_lend_lease_origins_valid;
use crate::market::note_market_cargo_lost;
use crate::market::purchase_landed;
use aoww_navy::naval_invasion::CONVOY_KM_PER_DAY;
use aoww_types::{CountryId, Pairs};

pub use aoww_logistics::lend_lease::{LEND_LEASE_FUEL, LendLease, LendLeaseLine};

pub use aoww_logistics::shipments::LendLeaseShipment;

pub use aoww_economy::lend_lease::LendLeaseError;

/// Whether an `EquipmentType` index can be lend-leased: the land equipment and the aircraft
/// (trains stay on their own railways). Fuel is `LEND_LEASE_FUEL`.
pub fn lend_lease_kind(kind: u8) -> Option<EquipmentType> {
    EquipmentType::from_u8(kind).filter(|k| k.stock_slot().is_some() || plane_index(*k).is_some() || k.is_missile())
}

fn valid_line(l: &LendLeaseLine) -> bool {
    aoww_logistics::lend_lease::valid_lend_lease_line(
        l,
        lend_lease_kind(l.kind).is_some(),
        EquipmentType::from_u8(l.kind).is_some_and(EquipmentType::is_missile),
    )
}

/// Apportion the aggregate survivors over actual named and anonymous batches.
/// Largest fractional remainders receive the rounding units; ties use stable model order.
fn surviving_model_lots(
    before: &[i64],
    after: &[i64],
    lots: &EquipmentLots,
    kinds: &std::collections::BTreeMap<u32, usize>,
    convoys: u32,
    sailed: u32,
    anonymous_slots: &[usize],
) -> EquipmentLots {
    let mut survivors = EquipmentLots {
        0: aoww_economy::lend_lease::surviving_named_lots(before, after, &lots.0, kinds, convoys, sailed),
        ..Default::default()
    };
    survivors.retain_origin_counts(lots);
    let mut remaining = lots.clone();
    for (slot, &physical_slot) in anonymous_slots.iter().enumerate() {
        let old_named: i64 = lots.0.iter().filter(|(id, _)| kinds.get(id) == Some(&slot)).map(|(_, n)| *n).sum();
        let new_named: i64 = survivors.0.iter().filter(|(id, _)| kinds.get(id) == Some(&slot)).map(|(_, n)| *n).sum();
        let old = (before.get(slot).copied().unwrap_or(0) - old_named).max(0);
        let new = (after.get(slot).copied().unwrap_or(0) - new_named).max(0).min(old);
        remaining.take_anonymous_properties(physical_slot, old - new, old);
    }
    survivors.2.extend(remaining.2.into_iter().filter(
        |(key, _)| matches!(key.model,equipment_inventory::BatchModel::Anonymous(slot)if anonymous_slots.contains(&(slot as usize))),
    ));
    survivors
}

pub use aoww_world::shared_reads::plane_index;

pub const PLANES: [EquipmentType; 5] =
    [EquipmentType::Fighter, EquipmentType::Cas, EquipmentType::Bomber, EquipmentType::Transport, EquipmentType::Scout];

/// The archetype whose `lend_lease_cost` (convoy space per unit of equipment) a kind uses: tanks the medium
/// chassis (as convoys for invasions do), fighters and close air support the small airframe,
/// bombers and transports the large one.
fn convoy_archetype(kind: EquipmentType) -> &'static str {
    aoww_logistics::lend_lease::convoy_archetype(kind)
}

/// What one delivery takes from the sender.
#[derive(Default)]
pub struct Cargo {
    pub market_model: u32,
    pub land: [i64; KINDS],
    pub models: equipment_inventory::EquipmentLots,
    pub planes: [i64; 5],
    pub aircraft_models: equipment_inventory::EquipmentLots,
    pub fuel: i64,
    pub missile_models: EquipmentLots,
}

impl Cargo {
    fn is_empty(&self) -> bool {
        self.land.iter().all(|&n| n <= 0) && self.planes.iter().all(|&n| n <= 0) && self.fuel <= 0 && self.missile_models.0.is_empty()
    }
}

fn lend_lease_index(lend_leases: &[LendLease], sender: CountryId, receiver: CountryId) -> Result<usize, usize> {
    lend_leases.binary_search_by_key(&(sender, receiver), |l| (CountryId(l.sender), CountryId(l.receiver)))
}

/// What one line asks for this delivery.
fn line_amount(produced: &[(u8, u64)], models: &[(u32, u64)], line: &mut LendLeaseLine) -> u64 {
    if line.percent {
        let made = if line.model == 0 {
            produced.iter().find(|p| p.0 == line.kind).map_or(0, |p| p.1)
        } else {
            models.iter().find(|p| p.0 == line.model).map_or(0, |p| p.1)
        };
        let units = u128::from(made) * u128::from(line.amount) + u128::from(line.remainder);
        if line.daily {
            line.remainder = aoww_types::cast::to_u16(units % 1000);
        }
        aoww_types::cast::to_u64((units / 1000).min(u128::from(u64::MAX)))
    } else {
        line.amount as u64
    }
}

fn accrue_lend_lease(lend_leases: &mut [LendLease], i: usize, daily: bool) {
    let Some(l) = lend_leases.get_mut(i) else {
        return;
    };
    let (produced, models) = if daily { (&l.daily_produced, &l.daily_produced_models) } else { (&l.produced, &l.produced_models) };
    for line in l.lines.iter_mut().filter(|x| x.daily == daily && (x.monthly || !x.once_accrued)) {
        line.pending = line.pending.saturating_add(line_amount(produced, models, line));
        if !line.monthly {
            line.once_accrued = true;
        }
    }
}

fn route_in_zone(st: &Static, route: &aoww_logistics::shipments::SeaRoute, z: u16) -> bool {
    route.provinces.iter().any(|&p| {
        st.map.defs.get(p as usize).is_some_and(|d| d.kind == aoww_data::map::ProvKind::Sea) && st.prov_sea_zone.get(p as usize) == Some(&z)
    })
}

/// `is_lend_leasing = TAG`: `sender` has a lend-lease running to `receiver`.
pub fn is_lend_leasing(w: &World, sender: CountryId, receiver: CountryId) -> bool {
    let sender = sender.raw();
    let receiver = receiver.raw();
    lend_lease_index(&w.commerce.lend_lease.lend_leases, CountryId(sender), CountryId(receiver)).is_ok()
}

/// The lend-lease from `sender` to `receiver`, if any.
pub fn lend_lease(w: &World, sender: CountryId, receiver: CountryId) -> Option<&LendLease> {
    let sender = sender.raw();
    let receiver = receiver.raw();
    lend_lease_index(&w.commerce.lend_lease.lend_leases, CountryId(sender), CountryId(receiver))
        .ok()
        .and_then(|i| w.commerce.lend_lease.lend_leases.get(i))
}

/// Whether `sender` may lend-lease to `receiver`: two living countries not at war with each
/// other, the receiver at war, and the `allow_lend_lease` game rule: FREE always, LIMITED
/// (the default) from the world tension of the sender's `lend_lease_tension` (lowered by the
/// receiver's `lend_lease_tension_with_overlord` when the sender is its overlord; a sender at
/// war is not held, an engine reading), SAME_IDEOLOGY / SAME_FACTION only to those, BLOCKED
/// never.
pub fn can_lend_lease(w: &World, sender: CountryId, receiver: CountryId) -> Result<(), LendLeaseError> {
    let sender = sender.raw();
    let receiver = receiver.raw();
    let (s, r) = (sender as usize, receiver as usize);
    if sender == receiver
        || s >= w.st.n_countries
        || r >= w.st.n_countries
        || !w.alive.get(s).copied().unwrap_or(false)
        || !w.alive.get(r).copied().unwrap_or(false)
    {
        return Err(LendLeaseError::Invalid);
    }
    if w.wars.at_war(sender, receiver) {
        return Err(LendLeaseError::Enemy);
    }
    if !w.wars.any(receiver) {
        return Err(LendLeaseError::NotAtWar);
    }
    match game_rule(w, "allow_lend_lease").unwrap_or("LIMITED") {
        "FREE" => Ok(()),
        "BLOCKED" => Err(LendLeaseError::Blocked),
        "SAME_IDEOLOGY" if w.politics.ideology.get(s) != w.politics.ideology.get(r) => Err(LendLeaseError::Ideology),
        "SAME_IDEOLOGY" => Ok(()),
        "SAME_FACTION" if !aoww_world::same_faction(w, sender, receiver) => Err(LendLeaseError::Faction),
        "SAME_FACTION" => Ok(()),
        _ => {
            // The requesting country's `request_lease_tension` raises what the world tension must reach.
            let s_ten = w.countries.country_mods.get(s).map_or(0.0, |m| m.lend_lease_tension as f64);
            let r_ten = w.countries.country_mods.get(r).map_or(0.0, |m| m.request_lease_tension as f64);
            let mut limit = s_ten + r_ten;
            if w.diplomacy.subjects.overlord.get(r).copied().flatten() == Some(sender) {
                limit += autonomy_tier(w, receiver).map_or(0.0, |t| t.lend_lease_tension_with_overlord);
            }
            let limit = aoww_types::cast::f64_to_i32((limit * 1000.0).round());
            if !w.wars.any(sender) && w.statecraft.world_tension.tension < limit { Err(LendLeaseError::Tension) } else { Ok(()) }
        }
    }
}

/// Starts a lend-lease, or replaces the lines of the one running (its next delivery stays).
/// Lines of one kind, frequency and form merge.
pub fn check_lend_lease_offer(
    w: &World,
    host: &dyn EconomyHost,
    sender: CountryId,
    receiver: CountryId,
    lines: &[LendLeaseLine],
) -> Result<(), LendLeaseError> {
    let sender = sender.raw();
    let receiver = receiver.raw();
    start_lend_lease(&mut w.clone(), host, CountryId(sender), CountryId(receiver), lines)
}

pub fn start_lend_lease(
    w: &mut World,
    host: &dyn EconomyHost,
    sender: CountryId,
    receiver: CountryId,
    lines: &[LendLeaseLine],
) -> Result<(), LendLeaseError> {
    can_lend_lease(w, aoww_types::CountryId(sender.raw()), aoww_types::CountryId(receiver.raw()))?;
    let mut merged: Vec<LendLeaseLine> = Vec::new();
    for l in lines.iter().filter(|l| l.amount > 0) {
        if !valid_line(l)
            || l.pending != 0
            || l.once_accrued
            || !lend_lease_model_matches(w, host, l.kind, l.model)
            || EquipmentType::from_u8(l.kind).is_some_and(EquipmentType::is_missile)
                && !crate::lend_lease_missiles::missile_lend_lease_model_allowed(w, host, sender, receiver, l.model)
        {
            return Err(LendLeaseError::NoEquipment);
        }
        match merged
            .iter_mut()
            .find(|m| m.kind == l.kind && m.model == l.model && m.monthly == l.monthly && m.percent == l.percent && m.daily == l.daily)
        {
            Some(m) => m.amount = m.amount.saturating_add(l.amount).min(if l.percent { 1000 } else { u32::MAX }),
            None => merged.push(*l),
        }
    }
    if merged.is_empty() {
        return Err(LendLeaseError::NoEquipment);
    }
    merged.sort_by_key(|l| (l.kind, l.model, !l.monthly, l.daily, l.percent));
    match lend_lease_index(&w.commerce.lend_lease.lend_leases, sender, receiver) {
        Ok(i) => {
            if let Some(l) = w.commerce.lend_lease.lend_leases.get_mut(i) {
                l.lines = merged;
                l.produced_models.retain(|p| l.lines.iter().any(|x| !x.daily && x.percent && x.model == p.0));
                l.daily_produced_models.retain(|p| l.lines.iter().any(|x| x.daily && x.percent && x.model == p.0));
                l.daily_produced.retain(|p| l.lines.iter().any(|x| x.daily && x.percent && x.kind == p.0));
                if !l.lines.iter().any(|x| x.daily) {
                    l.last_daily_delivery = u32::MAX;
                }
            }
        }
        Err(i) => w.commerce.lend_lease.lend_leases.insert(
            i,
            LendLease {
                sender: sender.raw(),
                receiver: receiver.raw(),
                lines: merged,
                since: w.day,
                next_delivery: w.day,
                last_daily_delivery: u32::MAX,
                ..Default::default()
            },
        ),
    }
    Ok(())
}

/// Add a real missile line without deleting any previously accrued commitments.
pub fn add_missile_lend_lease_line(
    w: &mut World,
    host: &dyn EconomyHost,
    sender: CountryId,
    receiver: CountryId,
    model: u32,
    amount: u32,
    monthly: bool,
    percent: bool,
    daily: bool,
) -> Result<(), LendLeaseError> {
    can_lend_lease(w, sender, receiver)?;
    let kind = crate::equipment_inventory::equipment_design_any(w, model)
        .and_then(|d| d.kind)
        .filter(|k| k.is_missile())
        .ok_or(LendLeaseError::NoEquipment)? as u8;
    let line = LendLeaseLine { kind, model, amount, monthly, percent, daily, ..Default::default() };
    if !valid_line(&line)
        || !lend_lease_model_matches(w, host, kind, model)
        || !crate::lend_lease_missiles::missile_lend_lease_model_allowed(w, host, sender, receiver, model)
    {
        return Err(LendLeaseError::NoEquipment);
    }
    let Ok(i) = lend_lease_index(&w.commerce.lend_lease.lend_leases, sender, receiver) else {
        return start_lend_lease(w, host, sender, receiver, &[line]);
    };
    let key = |l: &LendLeaseLine| (l.kind, l.model, !l.monthly, l.daily, l.percent);
    let Some(ll) = w.commerce.lend_lease.lend_leases.get_mut(i) else {
        return Ok(());
    };
    match ll.lines.binary_search_by_key(&key(&line), key) {
        Ok(j) => {
            if let Some(l) = ll.lines.get_mut(j) {
                let add = if percent { amount.min(1000 - l.amount) } else { amount.min(u32::MAX - l.amount) };
                l.amount += add;
                if !monthly && l.once_accrued {
                    l.pending = l.pending.saturating_add(add as u64);
                }
            }
        }
        Err(j) => ll.lines.insert(j, line),
    }
    Ok(())
}

/// Daily: a lend-lease ends when a side is gone, the two are at war, the receiver is at peace
/// or the game rule no longer allows it; a due one delivers; shipments at sea arrive.
pub fn tick_lend_lease(w: &mut World, host: &dyn EconomyHost) {
    let mut issued = Issued::default();
    land_lend_lease_shipments(w, host, &mut issued);
    if w.commerce.lend_lease.lend_leases.is_empty() {
        return;
    }
    let ended: Vec<(u16, u16)> = w
        .commerce
        .lend_lease
        .lend_leases
        .iter()
        .filter(|l| {
            !matches!(
                can_lend_lease(w, aoww_types::CountryId(l.sender), aoww_types::CountryId(l.receiver)),
                Ok(()) | Err(LendLeaseError::Tension)
            )
        })
        .map(|l| (l.sender, l.receiver))
        .collect();
    for (s, r) in ended {
        cancel_lend_lease(w, CountryId(s), CountryId(r));
    }
    let mut i = 0;
    while i < w.commerce.lend_lease.lend_leases.len() {
        let next_delivery = w.commerce.lend_lease.lend_leases.get(i).map_or(u32::MAX, |l| l.next_delivery);
        if w.day >= next_delivery {
            accrue_lend_lease(&mut w.commerce.lend_lease.lend_leases, i, false);
            if let Some(l) = w.commerce.lend_lease.lend_leases.get_mut(i) {
                l.produced.clear();
                l.produced_models.clear();
                l.next_delivery = w.day.saturating_add(w.st.defines.lend_lease_delivery_days.max(1));
            }
        }
        if w.commerce.lend_lease.lend_leases.get(i).is_some_and(|l| l.lines.iter().any(|x| x.daily) && l.last_daily_delivery != w.day) {
            accrue_lend_lease(&mut w.commerce.lend_lease.lend_leases, i, true);
            if let Some(l) = w.commerce.lend_lease.lend_leases.get_mut(i) {
                l.daily_produced.clear();
                l.daily_produced_models.clear();
                l.last_daily_delivery = w.day;
            }
        }
        deliver_lend_lease(w, host, i, false, &mut issued);
        deliver_lend_lease(w, host, i, true, &mut issued);
        if let Some(l) = w.commerce.lend_lease.lend_leases.get_mut(i) {
            l.lines.retain(|x| x.monthly || !x.once_accrued || x.pending != 0);
            if l.lines.is_empty() {
                w.commerce.lend_lease.lend_leases.remove(i);
                continue;
            }
        }
        i += 1;
    }
}

pub use aoww_world::shared_reads::game_rule;

/// Convoys `kind` x `n` take: `lend_lease_cost` x `EQUIPMENT_LEND_LEASE_WEIGHT_FACTOR` each.
pub fn lend_lease_convoy_points(w: &World, kind: EquipmentType, n: i64) -> f64 {
    let cost = w.st.equipment.lend_lease.get(convoy_archetype(kind)).copied().unwrap_or(0.0) as f64;
    n as f64 * cost * w.st.defines.convoys_per_lend_lease_point as f64
}

/// Sets a game rule to one of its options (the default clears the override).
pub fn set_game_rule(w: &mut World, rule: &str, option: &str) -> bool {
    let Some(def) = w.st.game_rules.rule(rule) else { return false };
    if !def.options.iter().any(|o| o == option) {
        return false;
    }
    let default = def.default == option;
    w.session.game_rules.retain(|(r, _)| r != rule);
    if !default {
        let at = w.session.game_rules.binary_search_by(|(r, _)| r.as_str().cmp(rule)).unwrap_or_else(|i| i);
        w.session.game_rules.insert(at, (rule.to_owned(), option.to_owned()));
    }
    true
}

fn autonomy_tier(w: &World, c: u16) -> Option<&aoww_data::world_data::AutonomyStateDef> {
    let id = w.diplomacy.subjects.autonomy_state.get(c as usize)?;
    w.st.autonomy_states.iter().find(|t| &t.id == id)
}

fn lend_lease_model_matches(w: &World, host: &dyn crate::EconomyEquipmentHost, kind: u8, model: u32) -> bool {
    if EquipmentType::from_u8(kind).is_some_and(EquipmentType::is_missile) {
        return model > 0
            && aoww_world::shared_reads::missile_model_valid_of(&w.st, &w.equipment, model)
            && crate::equipment_inventory::equipment_design_any(w, model).is_some_and(|d| d.kind.is_some_and(|k| k as u8 == kind));
    }
    if model == 0 {
        return true;
    }
    let Some(d) = crate::equipment_inventory::equipment_design_any(w, model) else { return false };
    d.plan.complete
        && d.kind.is_some_and(|k| k as u8 == kind)
        && (d.kind.and_then(EquipmentType::stock_slot).is_some()
            || host.aircraft_inventory(w).resolve_model(model).is_ok_and(|m| m.is_some()))
}

pub fn lend_lease_state_valid(w: &World, host: &dyn EconomyHost) -> bool {
    let n = w.st.n_countries;
    let line_key = |l: &LendLeaseLine| (l.kind, l.model, !l.monthly, l.daily, l.percent);
    missile_lend_lease_origins_valid(w)
        && w.commerce.lend_lease.lend_leases.pairs().all(|[a, b]| (a.sender, a.receiver) < (b.sender, b.receiver))
        && w.commerce.lend_lease.lend_leases.iter().all(|l| {
            l.sender != l.receiver
                && (l.sender as usize) < n
                && (l.receiver as usize) < n
                && !l.lines.is_empty()
                && l.lines.pairs().all(|[a, b]| line_key(a) < line_key(b))
                && l.lines.iter().all(|x| {
                    valid_line(x) && lend_lease_model_matches(w, host, x.kind, x.model) && (x.monthly || x.pending == 0 || x.once_accrued)
                })
                && [&l.produced_models, &l.daily_produced_models].into_iter().all(|ps| {
                    ps.pairs().all(|[a, b]| a.0 < b.0)
                        && ps
                            .iter()
                            .all(|&(id, count)| id != 0 && count > 0 && crate::equipment_inventory::equipment_design_any(w, id).is_some())
                })
        })
        && w.commerce.lend_lease.lend_lease_shipments.iter().all(|s| {
            if s.sender == s.receiver
                || (s.sender as usize) >= n
                || (s.receiver as usize) >= n
                || s.convoys > s.sailed
                || s.fuel < 0
                || s.land.iter().chain(&s.planes).any(|&v| v < 0)
                || s.route.provinces.iter().any(|&p| p as usize >= w.st.map.defs.len())
            {
                return false;
            }
            let mut land = [0i64; KINDS];
            let mut air = [0i64; 5];
            for (&id, &count) in &s.models.0 {
                let Some(slot) =
                    crate::equipment_inventory::equipment_design_any(w, id).and_then(|d| d.kind).and_then(EquipmentType::stock_slot)
                else {
                    return false;
                };
                if count <= 0 {
                    return false;
                }
                let Some(land_slot) = land.get_mut(slot) else { return false };
                let Some(sum) = land_slot.checked_add(count) else { return false };
                *land_slot = sum;
            }
            for (&id, &count) in &s.aircraft_models.0 {
                let Some(kind) = crate::equipment_inventory::equipment_design_any(w, id).and_then(|d| d.kind) else { return false };
                let Some(p) = plane_index(kind).filter(|&p| p != 3 || (s.market_model == id && s.contract != 0 && s.market_tracking))
                else {
                    return false;
                };
                if count <= 0 || !lend_lease_model_matches(w, host, kind as u8, id) {
                    return false;
                }
                let Some(air_p) = air.get_mut(p) else { return false };
                let Some(sum) = air_p.checked_add(count) else { return false };
                *air_p = sum;
            }
            land.iter().zip(s.land.iter()).all(|(a, b)| a <= b)
                && air.iter().zip(s.planes.iter()).all(|(a, b)| a <= b)
                && super::lend_lease_missiles::missile_cargo_valid(w, s)
        })
}

/// Cancels a lend-lease; what was delivered or is at sea still arrives.
pub fn cancel_lend_lease(w: &mut World, sender: CountryId, receiver: CountryId) -> bool {
    let (mut econ, _) = crate::world_view::split(w);
    cancel_lend_lease_in(&mut econ, sender, receiver)
}

pub fn cancel_lend_lease_in(econ: &mut crate::world_view::EconomyMut<'_>, sender: CountryId, receiver: CountryId) -> bool {
    let Ok(i) = lend_lease_index(&econ.commerce.lend_lease.lend_leases, sender, receiver) else { return false };
    econ.commerce.lend_lease.lend_leases.remove(i);
    true
}

/// After production: what each sender with production-share lines made of those kinds.
pub fn note_lend_lease_production(w: &mut World, made: &[(u16, u8, i64)]) {
    let (mut econ, _) = crate::world_view::split(w);
    note_lend_lease_production_in(&mut econ, made)
}

pub fn note_lend_lease_production_in(econ: &mut crate::world_view::EconomyMut<'_>, made: &[(u16, u8, i64)]) {
    for l in &mut econ.commerce.lend_lease.lend_leases {
        for &(_, kind, n) in made.iter().filter(|m| m.0 == l.sender && m.2 > 0) {
            if !l.lines.iter().any(|x| x.percent && x.kind == kind) {
                continue;
            }
            for daily in [false, true] {
                if !l.lines.iter().any(|x| x.percent && x.kind == kind && x.daily == daily) {
                    continue;
                }
                let produced = if daily { &mut l.daily_produced } else { &mut l.produced };
                match produced.binary_search_by_key(&kind, |p| p.0) {
                    Ok(j) => {
                        if let Some(slot) = produced.get_mut(j) {
                            slot.1 = slot.1.saturating_add(aoww_types::cast::to_u64(n));
                        }
                    }
                    Err(j) => produced.insert(j, (kind, aoww_types::cast::to_u64(n))),
                }
            }
        }
    }
}

pub fn note_lend_lease_model_production(w: &mut World, made: &[(u16, u8, u32, i64)]) {
    let (mut econ, _) = crate::world_view::split(w);
    note_lend_lease_model_production_in(&mut econ, made)
}

pub fn note_lend_lease_model_production_in(econ: &mut crate::world_view::EconomyMut<'_>, made: &[(u16, u8, u32, i64)]) {
    note_lend_lease_production_in(econ, &made.iter().map(|&(c, k, _, n)| (c, k, n)).collect::<Vec<_>>());
    for l in &mut econ.commerce.lend_lease.lend_leases {
        for &(_, kind, model, n) in made.iter().filter(|m| m.0 == l.sender && m.2 != 0 && m.3 > 0) {
            for daily in [false, true] {
                if !l.lines.iter().any(|x| x.percent && x.kind == kind && x.model == model && x.daily == daily) {
                    continue;
                }
                let counts = if daily { &mut l.daily_produced_models } else { &mut l.produced_models };
                match counts.binary_search_by_key(&model, |p| p.0) {
                    Ok(j) => {
                        if let Some(slot) = counts.get_mut(j) {
                            slot.1 = slot.1.saturating_add(aoww_types::cast::to_u64(n));
                        }
                    }
                    Err(j) => counts.insert(j, (model, aoww_types::cast::to_u64(n))),
                }
            }
        }
    }
}

/// Whether any lend-lease takes a share of its sender's production (production tracks it).
pub fn lend_lease_tracks_production(w: &World) -> bool {
    w.commerce.lend_lease.lend_leases.iter().any(|l| l.lines.iter().any(|x| x.percent))
}

/// Convoys of `owner` not taken by divisions at sea, sea supply, lend-lease at sea or its own
/// sea trade today.
pub fn convoys_for_lend_lease(w: &World, host: &dyn EconomyHost, owner: CountryId) -> f64 {
    let trade: f32 = w.commerce.trade.trades.get(owner.index()).map_or(0.0, |ts| {
        ts.iter()
            .filter(|t| t.sea)
            .map(|t| crate::trade::deal_convoy_need(w, host, aoww_types::CountryId(owner.raw()), t) * t.factories as f32)
            .sum()
    });
    (host.free_convoys(w, owner) as f64 - trade as f64).max(0.0)
}

/// Convoys of `owner` sailing with lend-lease or market deliveries.
pub fn lend_lease_convoys_at_sea(w: &World, owner: CountryId) -> i64 {
    w.commerce.lend_lease.lend_lease_shipments.iter().filter(|s| s.convoy_owner() == owner).map(|s| s.convoys as i64).sum()
}

/// One delivery: each line takes what the sender has (planes not flying in a wing, fuel in
/// store). Over land it arrives at once. Otherwise it sails along the receiver-to-sender
/// convoy route in the sender's free convoys (Σ units x `lend_lease_cost` x 0.01; fuel takes
/// no space, an engine estimate), at `convoy_1` speed; too few convoys scale every equipment
/// line down alike, and without a route nothing goes.
fn deliver_lend_lease(w: &mut World, host: &dyn EconomyHost, i: usize, daily: bool, issued: &mut Issued) {
    let Some(ll) = w.commerce.lend_lease.lend_leases.get(i) else {
        return;
    };
    if !ll.lines.iter().any(|l| l.daily == daily && l.pending > 0) {
        return;
    }
    let (s, r) = (ll.sender, ll.receiver);
    let spare = aoww_world::shared_reads::reserves(w).get(s as usize).copied().unwrap_or_default();
    let mut planes_free = [spare.fighters, spare.cas, spare.bombers, spare.transports, spare.scouts].map(|n| n.max(0) as i64);
    let mut land_free = w.equipment.stockpiles.get(s as usize).copied().unwrap_or([0; KINDS]);
    let mut fuel_free = w.pools.fuel.get(s as usize).copied().unwrap_or(0).max(0);
    let mut missile_free = w.strategic.missile_stock.get(s as usize).cloned().unwrap_or_default();
    let mut model_free = w.equipment.named_inventory.stock.get(s as usize).map(|st| st.0.clone()).unwrap_or_default();
    for e in w.air.air_service.aircraft_service.snapshot().stock.into_iter().filter(|e| e.owner == s) {
        if let Some(model) = e.model {
            model_free.insert(model, e.count as i64);
        }
    }
    // Reserve explicit models first. Category lines use only the remaining physical budget.
    let lines = w.commerce.lend_lease.lend_leases.get(i).map(|l| l.lines.clone()).unwrap_or_default();
    let mut order: Vec<_> =
        lines.iter().enumerate().filter(|(_, l)| l.daily == daily && l.pending > 0).map(|(j, l)| (l.model == 0, j)).collect();
    order.sort_unstable();
    let mut planned = Vec::new();
    for (_, j) in order {
        let Some(&line) = lines.get(j) else { continue };
        let want = aoww_types::cast::to_i64(line.pending.min(i64::MAX as u64));
        if line.kind == LEND_LEASE_FUEL {
            let n = want.min(fuel_free);
            fuel_free -= n;
            planned.push((j, n));
            continue;
        }
        let Some(kind) = lend_lease_kind(line.kind) else { continue };
        if kind.is_missile() {
            if !crate::lend_lease_missiles::missile_lend_lease_model_allowed(w, host, CountryId(s), CountryId(r), line.model) {
                continue;
            }
            let have = missile_free.entry(line.model).or_default();
            let n = want.min(i64::from(*have));
            *have -= aoww_types::cast::to_u32(n);
            planned.push((j, n));
            continue;
        }
        let have = match (kind.stock_slot(), plane_index(kind)) {
            (Some(slot), _) => land_free.get_mut(slot),
            (None, Some(p)) => planes_free.get_mut(p),
            _ => None,
        };
        let Some(have) = have else { continue };
        let mut n = want.min((*have).max(0));
        if line.model != 0 {
            let model = model_free.entry(line.model).or_default();
            n = n.min((*model).max(0));
            *model -= n;
        }
        *have -= n;
        planned.push((j, n));
    }
    let make_cargo = |efficiency: f64| {
        let mut cargo = Cargo::default();
        for &(j, n) in &planned {
            let Some(&line) = lines.get(j) else { continue };
            let n = if line.kind == LEND_LEASE_FUEL || efficiency == 1.0 {
                n
            } else {
                aoww_types::cast::f64_to_i64((n as f64 * efficiency).floor()).min(n)
            };
            if n <= 0 {
                continue;
            }
            if line.kind == LEND_LEASE_FUEL {
                cargo.fuel += n;
                continue;
            }
            let Some(kind) = lend_lease_kind(line.kind) else {
                continue;
            };
            if kind.is_missile() {
                *cargo.missile_models.0.entry(line.model).or_default() += n;
                continue;
            }
            if let Some(slot) = kind.stock_slot() {
                if let Some(slot_mut) = cargo.land.get_mut(slot) {
                    *slot_mut += n;
                }
                if line.model != 0 {
                    *cargo.models.0.entry(line.model).or_default() += n;
                }
            } else if let Some(p) = plane_index(kind) {
                if let Some(p_mut) = cargo.planes.get_mut(p) {
                    *p_mut += n;
                }
                if line.model != 0 {
                    *cargo.aircraft_models.0.entry(line.model).or_default() += n;
                }
            }
        }
        cargo
    };
    let cargo = make_cargo(1.0);
    if cargo.is_empty() {
        return;
    }
    let (cargo, sea, efficiency) = if crate::trade::land_connected(w, s, r) {
        (cargo, None, 1.0)
    } else {
        let Some(route) = crate::trade::sea_trade_route(w, host, CountryId(r), CountryId(s)) else { return };
        let Some(missile_need) = cargo
            .missile_models
            .0
            .iter()
            .try_fold(0.0, |sum, (&id, &count)| missile_lend_lease_convoy_points(w, id, count).map(|p| sum + p))
        else {
            return;
        };
        let need = (EquipmentType::LAND.iter().zip(cargo.land.iter()).map(|(&kind, &n)| lend_lease_convoy_points(w, kind, n)).sum::<f64>()
            + PLANES.iter().zip(cargo.planes.iter()).map(|(&kind, &n)| lend_lease_convoy_points(w, kind, n)).sum::<f64>()
            + missile_need)
            .ceil();
        let have = convoys_for_lend_lease(w, host, CountryId(s)).floor();
        let efficiency = if need > 0.0 { (have / need).clamp(0.0, 1.0) } else { 1.0 };
        (make_cargo(efficiency), Some((route, aoww_types::cast::f64_to_u32(need.min(have)))), efficiency)
    };
    if cargo.is_empty() {
        return;
    }
    // Dispatch, rather than a failed attempt or the mere passage of time, fulfils a commitment.
    if let Some(ll) = w.commerce.lend_lease.lend_leases.get_mut(i) {
        for (j, n) in planned {
            if let Some(line) = ll.lines.get_mut(j) {
                let n = if line.kind == LEND_LEASE_FUEL || efficiency == 1.0 {
                    n
                } else {
                    aoww_types::cast::f64_to_i64((n as f64 * efficiency).floor()).min(n)
                };
                line.pending -= aoww_types::cast::to_u64(n.max(0));
            }
        }
    }
    ship_in_batch(w, host, s, r, cargo, sea, 0, if daily { 1 } else { w.st.defines.lend_lease_delivery_days }, issued);
}

/// Takes the cargo from the sender: over land straight to the receiver, at sea into a
/// shipment that lands after the crossing.
pub fn ship_cargo(
    w: &mut World,
    host: &dyn EconomyHost,
    s: u16,
    r: u16,
    cargo: Cargo,
    sea: Option<(aoww_logistics::shipments::SeaRoute, u32)>,
    contract: u32,
) {
    ship_cargo_with_period(w, host, s, r, cargo, sea, contract, w.st.defines.lend_lease_delivery_days);
}

pub fn ship_cargo_with_period(
    w: &mut World,
    host: &dyn EconomyHost,
    s: u16,
    r: u16,
    cargo: Cargo,
    sea: Option<(aoww_logistics::shipments::SeaRoute, u32)>,
    contract: u32,
    autonomy_days: u32,
) {
    ship_in_batch(w, host, s, r, cargo, sea, contract, autonomy_days, &mut Issued::default());
}

fn ship_in_batch(
    w: &mut World,
    host: &dyn EconomyHost,
    s: u16,
    r: u16,
    cargo: Cargo,
    sea: Option<(aoww_logistics::shipments::SeaRoute, u32)>,
    contract: u32,
    autonomy_days: u32,
    issued: &mut Issued,
) {
    let mut shipment = LendLeaseShipment {
        sender: s,
        receiver: r,
        contract,
        market_tracking: contract != 0,
        market_model: cargo.market_model,
        autonomy_days,
        ..Default::default()
    };
    for slot in 0..KINDS {
        let cargo_slot = cargo.land.get(slot).copied().unwrap_or(0);
        if cargo_slot <= 0 {
            continue;
        }
        let mut selected = 0i64;
        for (&id, &count) in &cargo.models.0 {
            if crate::equipment_inventory::equipment_design_any(w, id).and_then(|d| d.kind).and_then(EquipmentType::stock_slot)
                != Some(slot)
            {
                continue;
            }
            let inv_count = w.equipment.named_inventory.stock.get(s as usize).map_or(0, |st| st.count(id));
            let stock_ss = w.equipment.stockpiles.get(s as usize).and_then(|r| r.get(slot).copied()).unwrap_or(0);
            let n = count.max(0).min(inv_count).min((cargo_slot - selected).max(0)).min(stock_ss.max(0));
            if n == 0 {
                continue;
            }
            if let Some(inv_s) = w.equipment.named_inventory.stock.get_mut(s as usize) {
                let before = inv_s.count(id);
                let subset = inv_s.take_model_subset(id, n, before);
                shipment.models.merge(subset);
                if let Some(have) = inv_s.0.get_mut(&id) {
                    *have -= n;
                }
            }
            if let Some(stock_mut) = w.equipment.stockpiles.get_mut(s as usize).and_then(|r| r.get_mut(slot)) {
                *stock_mut -= n;
            }
            selected += n;
        }
        if let Some(inv_s) = w.equipment.named_inventory.stock.get_mut(s as usize) {
            inv_s.0.retain(|_, n| *n > 0);
        }
        let (taken, lots) = draw_equipment_named(w, s as usize, slot, cargo_slot - selected, false);
        if let Some(ship_slot) = shipment.land.get_mut(slot) {
            *ship_slot = selected + taken;
        }
        shipment.models.merge(lots);
    }
    for (p, &cargo_p) in cargo.planes.iter().enumerate() {
        let (n, lots) = draw_cargo_aircraft(w, CountryId(s), p, cargo_p, &cargo.aircraft_models);
        if let Some(ship_p) = shipment.planes.get_mut(p) {
            *ship_p = n;
        }
        shipment.aircraft_models.merge(lots);
    }
    let fuel_s = w.pools.fuel.get(s as usize).copied().unwrap_or(0).max(0);
    let fuel = cargo.fuel.min(fuel_s);
    if let Some(fuel_mut) = w.pools.fuel.get_mut(s as usize) {
        *fuel_mut -= fuel;
    }
    shipment.fuel = fuel;
    (shipment.missile_models, shipment.missile_origins) =
        super::lend_lease_missiles::draw_cargo_missiles(w, super::CountryId(s), super::CountryId(r), &cargo.missile_models);
    dispatch_in_batch(w, host, shipment, sea, issued);
}

/// Lands a drawn shipment at once, or sets it sailing along `sea`.
pub fn dispatch_shipment(
    w: &mut World,
    host: &dyn EconomyHost,
    shipment: LendLeaseShipment,
    sea: Option<(aoww_logistics::shipments::SeaRoute, u32)>,
) {
    dispatch_in_batch(w, host, shipment, sea, &mut Issued::default());
}

fn dispatch_in_batch(
    w: &mut World,
    host: &dyn EconomyHost,
    mut shipment: LendLeaseShipment,
    sea: Option<(aoww_logistics::shipments::SeaRoute, u32)>,
    issued: &mut Issued,
) {
    match sea {
        None => land_shipment(w, host, shipment, issued),
        Some((route, convoys)) => {
            let days = aoww_types::cast::f32_to_u32((route.distance_m as f32 / 1000.0 / CONVOY_KM_PER_DAY).ceil()).max(1);
            shipment.arrives = w.day.saturating_add(days);
            shipment.convoys = convoys;
            shipment.sailed = convoys;
            shipment.route = route;
            w.commerce.lend_lease.lend_lease_shipments.push(shipment);
        }
    }
}

/// Shipments whose crossing is over land; a receiver gone or at war with the sender loses
/// the cargo (an engine simplification).
fn land_lend_lease_shipments(w: &mut World, host: &dyn EconomyHost, issued: &mut Issued) {
    if w.commerce.lend_lease.lend_lease_shipments.is_empty() {
        return;
    }
    let day = w.day;
    let (due, sailing): (Vec<_>, Vec<_>) =
        std::mem::take(&mut w.commerce.lend_lease.lend_lease_shipments).into_iter().partition(|s| s.arrives <= day);
    w.commerce.lend_lease.lend_lease_shipments = sailing;
    for mut s in due {
        if !w.alive.get(s.receiver as usize).copied().unwrap_or(false) || w.wars.at_war(s.sender, s.receiver) {
            continue;
        }
        // Cargo goes down with the sunk convoys.
        if !s.market_arrived && s.sailed > 0 && s.convoys < s.sailed {
            let keep = |n: i64| aoww_types::cast::to_i64(i128::from(n) * i128::from(s.convoys) / i128::from(s.sailed));
            let before_land = s.land;
            let before_planes = s.planes;
            let before_trains = s.trains;
            for n in s.land.iter_mut().chain(s.planes.iter_mut()) {
                *n = keep(*n);
            }
            s.trains = keep(s.trains);
            if s.contract != 0 && s.market_tracking {
                let lost = before_land
                    .iter()
                    .chain(before_planes.iter())
                    .chain(std::iter::once(&before_trains))
                    .zip(s.land.iter().chain(s.planes.iter()).chain(std::iter::once(&s.trains)))
                    .fold(0u64, |sum, (&before, &after)| sum.saturating_add(aoww_types::cast::to_u64(before.saturating_sub(after).max(0))));
                note_market_cargo_lost(w, s.contract, lost);
            }
            // Exact market trains are one model: the survivors keep their share of its lots.
            if before_trains > 0 {
                let model = s.market_model;
                s.train_models =
                    if s.trains > 0 { s.train_models.take_model_subset(model, s.trains, before_trains) } else { EquipmentLots::default() };
            }
            s.fuel = keep(s.fuel);
            let kinds = named_equipment_kinds(w);
            s.models = surviving_model_lots(&before_land, &s.land, &s.models, &kinds, s.convoys, s.sailed, &(0..KINDS).collect::<Vec<_>>());
            let aircraft_kinds = s
                .aircraft_models
                .0
                .keys()
                .filter_map(|&id| {
                    crate::equipment_inventory::equipment_design_any(w, id)
                        .and_then(|d| d.kind)
                        .and_then(plane_index)
                        .map(|slot| (id, slot))
                })
                .collect();
            s.aircraft_models = surviving_model_lots(
                &before_planes,
                &s.planes,
                &s.aircraft_models,
                &aircraft_kinds,
                s.convoys,
                s.sailed,
                &PLANES.map(|kind| kind as usize),
            );
            let kinds = super::lend_lease_missiles::missile_cargo_kinds(w, &s.missile_models);
            let mut before = [0i64; 4];
            for (&id, &count) in &s.missile_models.0 {
                if let Some(&slot) = kinds.get(&id)
                    && let Some(b) = before.get_mut(slot)
                {
                    *b += count;
                }
            }
            let after = before.map(keep);
            s.missile_models = surviving_model_lots(&before, &after, &s.missile_models, &kinds, s.convoys, s.sailed, &[]);
            s.missile_origins = super::lend_lease_missiles::surviving_missile_origins(&s.missile_origins, &s.missile_models);
            if s.contract != 0 && s.market_tracking {
                let left: i64 = s.missile_models.0.values().sum();
                let lost = before.iter().sum::<i64>().saturating_sub(left).max(0);
                note_market_cargo_lost(w, s.contract, aoww_types::cast::to_u64(lost));
            }
        }
        land_shipment(w, host, s, issued);
    }
}

/// Hands a shipment to its receiver, with the war score and autonomy it earns.
fn land_shipment(w: &mut World, host: &dyn EconomyHost, s: LendLeaseShipment, issued: &mut Issued) {
    if s.market_model != 0 || s.market_captured {
        super::market_models::receive_exact_market_shipment(w, host, s);
        return;
    }
    reconcile_in_batch(w, issued);
    let (from, to) = (s.sender, s.receiver);
    let r = to as usize;
    let mut ic = 0f64;
    let mut sent: Vec<(u8, u64)> = Vec::new();
    let mut land_accepted = [0i64; KINDS];
    for (slot, (&s_land, &eq_type)) in s.land.iter().zip(EquipmentType::LAND.iter()).enumerate() {
        let stock_rs = w.equipment.stockpiles.get(r).and_then(|row| row.get(slot).copied()).unwrap_or(0);
        let n = s_land.max(0).min(i64::MAX - stock_rs);
        if n <= 0 {
            continue;
        }
        if let Some(stock_mut) = w.equipment.stockpiles.get_mut(r).and_then(|row| row.get_mut(slot)) {
            *stock_mut += n;
        }
        if let Some(acc) = land_accepted.get_mut(slot) {
            *acc = n;
        }
        // New family totals have no actual model identity. Preserve cargo but do not
        // invent IC credit for anonymous pieces or feed an unavailable-cost sentinel.
        if !eq_type.requires_native_land_model() {
            ic += n as f64 * eq_type.ic_cost() as f64;
        }
        sent.push((eq_type as u8, aoww_types::cast::to_u64(n)));
    }
    for (&id, &n) in &s.models.0 {
        let Some(slot) = crate::equipment_inventory::equipment_design_any(w, id).and_then(|d| d.kind).and_then(EquipmentType::stock_slot)
        else {
            continue;
        };
        let Some(acc) = land_accepted.get_mut(slot) else { continue };
        let accepted = n.max(0).min(*acc);
        if accepted > 0 {
            let mut source = s.models.clone();
            let mut moved = source.take_model_subset(id, accepted, n);
            if s.contract == 0 {
                moved.set_first_origin(from);
            }
            if let Some(inv_r) = w.equipment.named_inventory.stock.get_mut(r) {
                inv_r.merge(moved);
            }
        }
        if let Some(design) = crate::equipment_inventory::equipment_design_any(w, id)
            && let Some(&eq_type) = EquipmentType::LAND.get(slot)
        {
            let base = if eq_type.requires_native_land_model() { 0.0 } else { eq_type.ic_cost() as f64 };
            ic += accepted as f64 * (design.effective_ic_cost() as f64 - base);
        }
        *acc -= accepted;
    }
    let kinds = named_equipment_kinds(w);
    let mut source = s.models.clone();
    for (slot, (&s_land, &acc)) in s.land.iter().zip(land_accepted.iter()).enumerate() {
        let named: i64 = s.models.0.iter().filter(|(id, _)| kinds.get(id) == Some(&slot)).map(|(_, n)| *n).sum();
        let before = (s_land - named).max(0);
        let accepted = acc.max(0).min(before);
        let mut subset = source.take_anonymous_properties(slot, accepted, before);
        if s.contract == 0 {
            subset.set_first_origin(from);
            subset.set_first_anonymous_origin(slot, accepted, from);
        }
        if let Some(inv_r) = w.equipment.named_inventory.stock.get_mut(r) {
            inv_r.merge(subset);
        }
    }
    let mut incoming_aircraft = s.aircraft_models.clone();
    if s.contract == 0 {
        incoming_aircraft.set_first_origin(from);
        for (kind, &s_plane) in PLANES.iter().zip(s.planes.iter()) {
            let named: i64 = s
                .aircraft_models
                .0
                .iter()
                .filter(|(id, _)| crate::equipment_inventory::equipment_design_any(w, **id).and_then(|d| d.kind) == Some(*kind))
                .map(|(_, n)| *n)
                .sum();
            incoming_aircraft.set_first_anonymous_origin(*kind as usize, (s_plane - named).max(0), from);
        }
    }
    let (planes, aircraft_models) = receive_cargo_aircraft(w, host, CountryId(to), &s.planes, &incoming_aircraft);
    for (&kind, &n) in PLANES.iter().zip(planes.iter()) {
        if n > 0 {
            ic += n as f64 * kind.ic_cost() as f64;
            sent.push((kind as u8, aoww_types::cast::to_u64(n)));
        }
    }
    for (&id, &count) in &aircraft_models.0 {
        if let Some(design) = crate::equipment_inventory::equipment_design_any(w, id)
            && let Some(kind) = design.kind
        {
            ic += count as f64 * (design.effective_ic_cost() as f64 - kind.ic_cost() as f64);
        }
    }
    let (missiles, missile_ic) =
        super::lend_lease_missiles::receive_cargo_missiles(w, host, super::CountryId(to), &s.missile_models, &s.missile_origins);
    sent.extend(missiles);
    ic += missile_ic;
    let fuel_r = w.pools.fuel.get(r).copied().unwrap_or(0);
    let fuel = s.fuel.max(0).min(crate::production::fuel_capacity(w, r).saturating_sub(fuel_r).max(0));
    if fuel > 0 {
        if let Some(fuel_mut) = w.pools.fuel.get_mut(r) {
            *fuel_mut += fuel;
        }
        sent.push((LEND_LEASE_FUEL, aoww_types::cast::to_u64(fuel)));
    }
    sent.sort_by_key(|x| x.0);
    if s.contract != 0 {
        purchase_landed(w, s.contract, sent.iter().map(|x| x.1).sum());
        return;
    }
    let mut anonymous_sent = sent.clone();
    for (kind, count) in &mut anonymous_sent {
        if let Some(slot) = EquipmentType::from_u8(*kind).and_then(EquipmentType::stock_slot) {
            *count = aoww_types::cast::to_u64(land_accepted.get(slot).copied().unwrap_or(0).max(0));
        } else if let Some(slot) = EquipmentType::from_u8(*kind).and_then(plane_index) {
            let named: i64 = aircraft_models
                .0
                .iter()
                .filter(|(id, _)| {
                    crate::equipment_inventory::equipment_design_any(w, **id).and_then(|d| d.kind).and_then(plane_index) == Some(slot)
                })
                .map(|(_, n)| *n)
                .sum();
            *count = aoww_types::cast::to_u64((planes.get(slot).copied().unwrap_or(0) - named).max(0));
        }
    }
    note_in_batch(w, CountryId(from), CountryId(to), &anonymous_sent, issued);
    if let Ok(i) = lend_lease_index(&w.commerce.lend_lease.lend_leases, CountryId(from), CountryId(to))
        && let Some(l) = w.commerce.lend_lease.lend_leases.get_mut(i)
    {
        for (k, n) in sent {
            match l.delivered.binary_search_by_key(&k, |d| d.0) {
                Ok(j) => {
                    if let Some(slot) = l.delivered.get_mut(j) {
                        slot.1 = slot.1.saturating_add(n);
                    }
                }
                Err(j) => l.delivered.insert(j, (k, n)),
            }
        }
    }
    lend_lease_war_score(w, CountryId(from), CountryId(to), ic / 100.0, fuel as f64);
    host.remember_leased_ic(w, CountryId(from), CountryId(to), ic / 100.0);
    lend_lease_autonomy(w, host, CountryId(from), CountryId(to), ic / 100.0, s.autonomy_days);
}

/// `WAR_SCORE_LEND_LEASE_GIVEN_IC_FACTOR` per IC and `_GIVEN_FUEL_FACTOR` per 100 fuel to the
/// sender against the enemies it shares with the receiver (split); the `_RECEIVED_` factors
/// off the receiver's score (not below zero).
fn lend_lease_war_score(w: &mut World, sender: CountryId, receiver: CountryId, ic: f64, fuel: f64) {
    let rules = &w.st.peace_rules;
    let given =
        ic * rules.value("WAR_SCORE_LEND_LEASE_GIVEN_IC_FACTOR") + fuel / 100.0 * rules.value("WAR_SCORE_LEND_LEASE_GIVEN_FUEL_FACTOR");
    let taken = ic * rules.value("WAR_SCORE_LEND_LEASE_RECEIVED_IC_FACTOR")
        + fuel / 100.0 * rules.value("WAR_SCORE_LEND_LEASE_RECEIVED_FUEL_FACTOR");
    let shared: Vec<u16> = w.wars.enemies(receiver.raw()).filter(|&e| w.wars.at_war(sender.raw(), e)).collect();
    for &e in &shared {
        add_war_score(w, sender.raw(), e, given / shared.len() as f64);
    }
    let enemies: Vec<u16> = w.wars.enemies(receiver.raw()).collect();
    if enemies.is_empty() {
        return;
    }
    let cut = taken / enemies.len() as f64;
    w.war.cut_war_contribution(receiver.raw(), &enemies, cut);
}

fn add_war_score(w: &mut World, actor: u16, enemy: u16, score: f64) {
    if score.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !w.wars.at_war(actor, enemy) {
        return;
    }
    w.war.add_war_contribution(actor, enemy, score);
}

/// A subject lend-leasing to its overlord gains autonomy (`NDiplomacy.LL_TO_OVERLORD_AUTONOMY_
/// DAILY_BASE` a day of the delivery period + `_FACTOR` per IC delivered); an overlord
/// lend-leasing to its subject takes it (`LL_TO_PUPPET_…`). The game's "of at least the same
/// technology" condition is not checked (engine estimate).
fn lend_lease_autonomy(w: &mut World, host: &dyn EconomyHost, sender: CountryId, receiver: CountryId, ic: f64, days: u32) {
    let d = &w.st.defines;
    let days = days as f64;
    if w.diplomacy.subjects.overlord.get(sender.index()).copied().flatten() == Some(receiver.raw()) {
        let score = d.ll_to_overlord_autonomy_base as f64 * days + d.ll_to_overlord_autonomy_factor as f64 * ic;
        // The subject's `autonomy_gain_ll_to_overlord` adds points, and its `_factor` scales the whole.
        let m = w.countries.country_mods.get(sender.index()).copied().unwrap_or_default();
        let score = (score + f64::from(m.autonomy_gain_ll_to_overlord)) * (1.0 + f64::from(m.autonomy_gain_ll_to_overlord_factor)).max(0.0);
        host.add_autonomy_score(w, sender, score);
    } else if w.diplomacy.subjects.overlord.get(receiver.index()).copied().flatten() == Some(sender.raw()) {
        let score = d.ll_to_puppet_autonomy_base as f64 * days + d.ll_to_puppet_autonomy_factor as f64 * ic;
        // The subject's `autonomy_gain_ll_to_subject_factor` scales it.
        let m = w.countries.country_mods.get(receiver.index()).copied().unwrap_or_default();
        let score = score * (1.0 + f64::from(m.autonomy_gain_ll_to_subject_factor)).max(0.0);
        host.add_autonomy_score(w, receiver, score);
    }
}

/// The lend-lease shipments of `owner` whose route crosses `zone` (all with `None`).
pub fn lend_lease_convoys_in_zone(w: &World, owner: CountryId, zone: Option<u16>) -> i64 {
    w.commerce
        .lend_lease
        .lend_lease_shipments
        .iter()
        .filter(|s| s.convoy_owner() == owner && zone.is_none_or(|z| route_in_zone(&w.st, &s.route, z)))
        .map(|s| s.convoys as i64)
        .sum()
}

/// Raiders sink `loss` of `owner`'s lend-lease convoys in `zone`, spread over its shipments
/// there in proportion (integer allocation in list order), from the raid's shared `pool`.
pub fn sink_lend_lease_convoys(w: &mut World, owner: CountryId, zone: Option<u16>, pool: &mut u64, remaining: &mut u64) {
    let (mut econ, read) = crate::world_view::split(w);
    sink_lend_lease_convoys_in(&mut econ, &read, owner, zone, pool, remaining)
}

pub fn sink_lend_lease_convoys_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    zone: Option<u16>,
    pool: &mut u64,
    remaining: &mut u64,
) {
    for i in 0..econ.commerce.lend_lease.lend_lease_shipments.len() {
        let Some(s) = econ.commerce.lend_lease.lend_lease_shipments.get(i) else {
            continue;
        };
        if s.convoy_owner() != owner || !zone.is_none_or(|z| route_in_zone(read.st, &s.route, z)) {
            continue;
        }
        let count = u64::from(s.convoys);
        let loss = if *pool == 0 { 0 } else { aoww_types::cast::to_u64(u128::from(*remaining) * u128::from(count) / u128::from(*pool)) }
            .min(count);
        if let Some(ship) = econ.commerce.lend_lease.lend_lease_shipments.get_mut(i) {
            ship.convoys -= aoww_types::cast::to_u32(loss);
        }
        *pool -= count;
        *remaining -= loss;
    }
}

/// The lend-leases, sorted by (sender, receiver), the shipments at sea and
/// the game rules set apart from their defaults.
pub fn state_lend_leases(w: &mut World, host: &dyn EconomyHost, b: &mut Bin) {
    b.vec(&mut w.commerce.lend_lease.lend_leases);
    if !b.writing() && !b.is_err() {
        let n = w.st.n_countries;
        let bad = w.commerce.lend_lease.lend_leases.pairs().any(|[a, b]| (a.sender, a.receiver) >= (b.sender, b.receiver))
            || w.commerce.lend_lease.lend_leases.iter().any(|l| {
                l.sender == l.receiver
                    || l.sender as usize >= n
                    || l.receiver as usize >= n
                    || l.lines.is_empty()
                    || l.lines.iter().any(|x| !valid_line(x))
                    || l.delivered.pairs().any(|[a, b]| a.0 >= b.0)
                    || l.produced.pairs().any(|[a, b]| a.0 >= b.0)
                    || l.daily_produced.pairs().any(|[a, b]| a.0 >= b.0)
            });
        if bad {
            b.fail("invalid lend-lease");
        }
    }
    b.vec(&mut w.commerce.lend_lease.lend_lease_shipments);
    b.vec(&mut w.session.game_rules);
    if !b.writing() && !b.is_err() {
        let n = w.st.n_countries;
        let bad_ship = w.commerce.lend_lease.lend_lease_shipments.iter().any(|s| {
            s.sender == s.receiver
                || s.sender as usize >= n
                || s.receiver as usize >= n
                || s.convoys > s.sailed
                || !super::market_models::exact_market_shipment_payload_valid(w, host, s)
                || s.route.provinces.iter().any(|&p| p as usize >= w.st.map.defs.len())
        });
        let bad_rule = w.session.game_rules.pairs().any(|[a, b]| a.0 >= b.0)
            || w.session.game_rules.iter().any(|(r, o)| w.st.game_rules.rule(r).is_none_or(|d| d.default == *o || !d.options.contains(o)));
        if bad_ship || bad_rule {
            b.fail("invalid lend-lease shipment or game rule");
        }
    }
}
