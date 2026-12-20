use super::{ModelSource, commit_aircraft_service_with_crew, equipment_role, ledger_source, role_index, service_role};
use crate::air_reinforcement::{air_reinforcement_accepts, air_reinforcement_rule, refresh_air_specialization};
use crate::air_wing_sizes::{aircraft_wing_base, native_aircraft_unit_spec};
use crate::carrier_aircraft::{carrier_air_wing_ship, update_carrier_composition};
use crate::carrier_platforms::carrier_model_allowed_on;
use crate::carrier_recovery::carrier_recovery_busy;
use crate::{AirWingType, CountryId, EquipmentType, NavalAirHost};
use aoww_air_service::{AircraftServiceLedger, ServiceModelSource, ServiceRole};
use aoww_data::units_data::AirWingBase;
use aoww_save::Bin;
use aoww_world::World;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssignAircraftError {
    Conflict(&'static str),
    Forbidden(&'static str),
    ForbiddenOwned(String),
    NotFound(&'static str),
    Invalid(&'static str),
}

pub fn assign_aircraft_models(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    wing: u32,
    batches: &[(Option<u32>, u32)],
) -> Result<(), AssignAircraftError> {
    if host.raid_wing_busy(w, wing) {
        return Err(AssignAircraftError::Conflict("wing assigned to raid"));
    }
    if carrier_recovery_busy(w, wing) {
        return Err(AssignAircraftError::Conflict("wing has airborne aircraft awaiting recovery"));
    }
    if let Some(ship) = carrier_air_wing_ship(w, wing)
        && batches.iter().any(|&(id, n)| n > 0 && id.is_none_or(|id| !carrier_model_allowed_on(w, host, ship, id)))
    {
        return Err(AssignAircraftError::Forbidden("carrier requires identified carrier-capable aircraft"));
    }
    let a = w.air.wings.iter().find(|a| a.owner == owner && a.id == wing).ok_or(AssignAircraftError::NotFound("unknown owned wing"))?;
    let r = service_role(a.wing_type).ok_or(AssignAircraftError::Invalid("unsupported aircraft model batch role"))?;
    if batches.iter().map(|x| x.1 as u64).sum::<u64>() != a.count as u64 {
        return Err(AssignAircraftError::Invalid("batch counts must equal the wing's physical plane count"));
    }
    let src = ledger_source(w, host);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    prepare_aircraft_role(w, &mut ledger, owner.raw(), r, &src).map_err(AssignAircraftError::ForbiddenOwned)?;
    ledger.replace_assignment(&src, owner.raw(), wing, r, batches).map_err(|e| AssignAircraftError::ForbiddenOwned(e.to_string()))?;
    let base = aircraft_wing_base(w, host, carrier_air_wing_ship(w, wing)).map_err(AssignAircraftError::ForbiddenOwned)?;
    let mut native = None;
    let mut anonymous = false;
    for &(model, count) in batches {
        if count == 0 {
            continue;
        }
        if let Some(model) = model {
            if let Some(spec) = native_aircraft_unit_spec(w, host, model, base).map_err(AssignAircraftError::ForbiddenOwned)? {
                if native.as_ref().is_some_and(|old| old != &spec) {
                    return Err(AssignAircraftError::Forbidden("mixed native air units"));
                }
                native = Some(spec);
            } else {
                anonymous = true;
            }
        } else {
            anonymous = true;
        }
    }
    if native.is_some() && anonymous {
        return Err(AssignAircraftError::Forbidden("anonymous aircraft have no verified native unit"));
    }
    if a.count > w.st.defines.air_wing_max_size {
        return Err(AssignAircraftError::Forbidden("wing exceeds global air wing maximum"));
    }
    if native.as_ref().is_some_and(|s| a.count > s.size) {
        return Err(AssignAircraftError::Forbidden("wing exceeds native air wing size"));
    }
    ledger.check_invariants(&src).map_err(AssignAircraftError::ForbiddenOwned)?;
    commit_aircraft_service_with_crew(w, host, ledger, true).map_err(AssignAircraftError::ForbiddenOwned)?;
    update_carrier_composition(w, host, wing);
    refresh_air_specialization(w, host, wing);
    Ok(())
}

/// Build a complete physical partition only for a role that is being used.
/// Old files stay anonymous until the player or production introduces a model.
pub fn prepare_aircraft_role(
    w: &World,
    ledger: &mut AircraftServiceLedger,
    c: u16,
    r: ServiceRole,
    src: &impl ServiceModelSource,
) -> Result<(), String> {
    prepare_aircraft_role_inner(
        ledger.role_wing_totals(c, r).collect(),
        ledger,
        c,
        r,
        src,
        |id| w.air.wings.iter().find(|a| a.id == id && a.owner == c).map(|a| a.count),
        w.air.wings.iter().filter(|a| a.owner == c && service_role(a.wing_type) == Some(r)).map(|a| (a.id, a.count)),
    )
}

/// Reconcile a sorted set of roles using one index over world and ledger wings.
/// Single-role commands skip index construction. IDs and role membership are
/// fixed while assignments and stocks change inside each role.
pub(super) fn prepare_aircraft_roles(
    w: &World,
    ledger: &mut AircraftServiceLedger,
    src: &impl ServiceModelSource,
    roles: BTreeSet<(u16, ServiceRole)>,
) -> Result<(), String> {
    if roles.len() <= 1 {
        if let Some(&(owner, role)) = roles.first() {
            prepare_aircraft_role(w, ledger, owner, role, src)?;
        }
        return Ok(());
    }
    let mut by_id = std::collections::HashMap::with_capacity(w.air.wings.len());
    let mut by_owner_role: std::collections::HashMap<(u16, ServiceRole), Vec<(u32, u32)>> = std::collections::HashMap::new();
    for a in &w.air.wings {
        by_id.entry((a.owner, a.id)).or_insert(a.count);
        if let Some(r) = service_role(a.wing_type) {
            by_owner_role.entry((a.owner, r)).or_default().push((a.id, a.count));
        }
    }
    // Each role only reconciles its own assignments. Preserve wing ID order
    // within each group and the sorted role order for deterministic draws.
    let mut assigned = BTreeMap::new();
    for a in ledger.wings() {
        assigned.entry((a.owner, a.role)).or_insert_with(Vec::new).push((a.wing, a.total()));
    }
    for (c, r) in roles {
        let role_wings = by_owner_role.get(&(c, r)).map(Vec::as_slice).unwrap_or(&[]);
        prepare_aircraft_role_inner(
            assigned.remove(&(c, r)).unwrap_or_default(),
            ledger,
            c,
            r,
            src,
            |id| by_id.get(&(c, id)).copied(),
            role_wings.iter().copied(),
        )?;
    }
    Ok(())
}

fn prepare_aircraft_role_inner(
    ledger_wings: Vec<(u32, u32)>,
    ledger: &mut AircraftServiceLedger,
    c: u16,
    r: ServiceRole,
    src: &impl ServiceModelSource,
    find_owned_wing: impl Fn(u32) -> Option<u32>,
    role_wings: impl Iterator<Item = (u32, u32)>,
) -> Result<(), String> {
    let mut assigned = 0_i64;
    for (wing, total) in ledger_wings {
        match find_owned_wing(wing) {
            None => {
                if let Some(w) = ledger.wing_assignment(wing) {
                    let mut batches = Vec::with_capacity(w.named.len() + usize::from(w.anonymous > 0));
                    if w.anonymous > 0 {
                        batches.push((None, w.anonymous));
                    }
                    for (&model, &count) in &w.named {
                        batches.push((Some(model), count));
                    }
                    for (model, count) in batches {
                        ledger.withdraw(c, wing, model, count).map_err(|e| e.to_string())?;
                    }
                }
            }
            Some(count) if total > count => {
                ledger.trim_wing(c, wing, count).map_err(|e| e.to_string())?;
            }
            Some(_) => {
                assigned += i64::from(total);
                continue;
            }
        }
        assigned += ledger.wing_assignment(wing).map_or(0, |a| i64::from(a.total()));
    }
    let have = assigned + ledger.role_stock_total(src, c, r).map_err(|(id, e)| format!("model {id}: {e}"))?;
    let total = src.role_total(c, r).ok_or("unknown aircraft total")?;
    if have > total {
        let mut excess = have - total;
        let mut snap = ledger.snapshot();
        for e in snap.stock.iter_mut().filter(|e| e.owner == c) {
            let same = match e.model {
                None => e.role == r,
                Some(id) => src.resolve_model(id).map_err(|e| e.to_string())?.is_some_and(|m| m.role == r),
            };
            if same {
                let n = (e.count as i64).min(excess);
                e.count -= aoww_types::cast::to_u32(n);
                excess -= n;
            }
        }
        snap.stock.retain(|e| e.count > 0);
        snap.reconcile_origin_losses();
        if excess > 0 {
            return Err("deployed aircraft exceed the country total".into());
        }
        *ledger = AircraftServiceLedger::restore(snap).map_err(|e| e.to_string())?;
    }
    if total > have {
        ledger.receive(src, c, r, None, u32::try_from(total - have).map_err(|_| "aircraft total overflow")?).map_err(|e| e.to_string())?;
    }
    for (wing_id, wing_count) in role_wings {
        let current = ledger.wing_assignment(wing_id).map_or(0, |w| w.total());
        if current < wing_count {
            let missing = wing_count - current;
            let mut draws = Vec::new();
            let mut remaining = missing;
            if current == 0 {
                let n = remaining.min(ledger.anonymous_stock(c, r));
                if n > 0 {
                    draws.push((None, n));
                    remaining -= n;
                }
            }
            if let Some(stock) = ledger.country_stock(c) {
                for (&id, &n) in &stock.named {
                    if src.resolve_model(id).map_err(|e| e.to_string())?.is_some_and(|m| m.role == r) {
                        let n = n.min(remaining);
                        if n > 0 {
                            draws.push((Some(id), n));
                            remaining -= n;
                        }
                    }
                }
            }
            if remaining > 0 {
                let n = remaining.min(ledger.anonymous_stock(c, r));
                if n > 0 && !draws.iter().any(|x| x.0.is_none()) {
                    draws.push((None, n));
                    remaining -= n;
                }
            }
            if remaining > 0 {
                return Err("not enough physical aircraft to fill wing".into());
            }
            ledger.assign(src, c, wing_id, r, &draws).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn receive_service_production(
    w: &mut World,
    host: &dyn NavalAirHost,
    c: u16,
    kind: EquipmentType,
    id: u32,
    count: u32,
) -> Result<(), String> {
    receive_service_production_batch(w, host, &[(c, kind, id, count)])
}

pub fn receive_service_production_batch(
    w: &mut World,
    host: &dyn NavalAirHost,
    deliveries: &[(u16, EquipmentType, u32, u32)],
) -> Result<(), String> {
    let rows: Vec<_> = deliveries.iter().filter(|r| r.2 != 0).map(|&(c, k, id, n)| (c, k, id, n, 0)).collect();
    receive_service_production_batch_with_properties(w, host, &rows)
}

pub fn receive_service_production_batch_with_properties(
    w: &mut World,
    host: &dyn NavalAirHost,
    deliveries: &[(u16, EquipmentType, u32, u32, i32)],
) -> Result<(), String> {
    if deliveries.is_empty() {
        return Ok(());
    }
    let src = ledger_source(w, host);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    let mut roles = BTreeSet::new();
    for &(c, kind, id, count, delta) in deliveries {
        let Some(r) = equipment_role(kind) else { continue };
        if count == 0 {
            continue;
        }
        let model = (id != 0).then_some(id);
        ledger.receive(&src, c, r, model, count).map_err(|e| e.to_string())?;
        ledger.note_stock_production_property(c, r, model, count, delta)?;
        roles.insert((c, r));
    }
    let reserves_only = ledger.clone();
    if let Err(e) = prepare_aircraft_roles(w, &mut ledger, &src, roles) {
        commit_aircraft_service_with_crew(w, host, reserves_only, false)?;
        return Err(e);
    }
    if let Err(e) = commit_aircraft_service_with_crew(w, host, ledger, true) {
        commit_aircraft_service_with_crew(w, host, reserves_only, false)?;
        return Err(e);
    }
    Ok(())
}

pub fn synchronize_aircraft_service(w: &mut World, host: &dyn NavalAirHost) -> Result<(), String> {
    synchronize_aircraft_service_report(w, host, false)?;
    Ok(())
}

pub fn synchronize_aircraft_service_reporting(w: &mut World, host: &dyn NavalAirHost) -> Result<bool, String> {
    synchronize_aircraft_service_report(w, host, true)
}

fn synchronize_aircraft_service_report(w: &mut World, host: &dyn NavalAirHost, report: bool) -> Result<bool, String> {
    let t = host.hot_profile_named("sync aircraft: inventory");
    let src = super::service_inventory(w);
    drop(t);
    synchronize_aircraft_service_report_with(w, host, &src, report)
}

pub fn synchronize_aircraft_service_with(w: &mut World, host: &dyn NavalAirHost, src: &ModelSource) -> Result<(), String> {
    synchronize_aircraft_service_report_with(w, host, src, false)?;
    Ok(())
}

fn synchronize_aircraft_service_report_with(
    w: &mut World,
    host: &dyn NavalAirHost,
    src: &ModelSource,
    report: bool,
) -> Result<bool, String> {
    let t = host.hot_profile_named("sync aircraft: prepared ledger");
    let ledger = prepared_aircraft_ledger(w, src)?;
    drop(t);
    let unchanged = report && ledger == w.air.air_service.aircraft_service;
    let t = host.hot_profile_named("sync aircraft: commit with crew");
    commit_aircraft_service_with_crew(w, host, ledger, true)?;
    drop(t);
    Ok(unchanged)
}

pub fn aircraft_service_synchronized(w: &World, _host: &dyn NavalAirHost) -> bool {
    prepared_aircraft_ledger(w, &super::service_inventory(w)).is_ok_and(|ledger| ledger == w.air.air_service.aircraft_service)
}

pub fn prepared_aircraft_ledger(w: &World, src: &ModelSource) -> Result<AircraftServiceLedger, String> {
    let mut snap = w.air.air_service.aircraft_service.snapshot();
    snap.stock.retain(|e| w.alive.get(e.owner as usize).copied().unwrap_or(false));
    snap.wings.retain(|e| w.alive.get(e.owner as usize).copied().unwrap_or(false));
    snap.reconcile_origin_losses();
    let mut roles = BTreeSet::new();
    for e in &snap.stock {
        let r = if let Some(id) = e.model {
            src.resolve_model(id).map_err(|e| e.to_string())?.ok_or("unknown aircraft model")?.role
        } else {
            e.role
        };
        roles.insert((e.owner, r));
    }
    for e in &snap.wings {
        roles.insert((e.owner, e.role));
    }
    let mut ledger = AircraftServiceLedger::restore(snap).map_err(|e| e.to_string())?;
    prepare_aircraft_roles(w, &mut ledger, src, roles)?;
    ledger.check_invariants(src)?;
    Ok(ledger)
}

/// Allocate against one physical stock partition before changing any wing.
/// An incompatible model cannot consume another wing's budget or force a
/// global refill rollback. Existing anonymous-only roles retain their adapter.
pub fn native_land_air_reinforcements(
    world: &World,
    host: &dyn NavalAirHost,
    blocked: &BTreeSet<u32>,
) -> Result<(AircraftServiceLedger, BTreeMap<u32, u32>), String> {
    let src = ledger_source(world, host);
    let mut ledger = prepared_aircraft_ledger(world, &src)?;
    let mut reserve: Vec<[i32; 5]> =
        crate::air_navy::reserves(world).into_iter().map(|r| [r.fighters, r.cas, r.bombers, r.scouts, r.transports]).collect();
    let mut growth = BTreeMap::new();
    for w in &world.air.wings {
        if blocked.contains(&w.id) {
            continue;
        }
        let role = service_role(w.wing_type).ok_or("unknown reinforcement role")?;
        let Some(pool) = reserve.get_mut(w.owner as usize).and_then(|r| {
            r.get_mut(match w.wing_type {
                AirWingType::Fighter => 0,
                AirWingType::CAS => 1,
                AirWingType::StrategicBomber => 2,
                AirWingType::Scout => 3,
                AirWingType::Transport => 4,
            })
        }) else {
            continue;
        };
        let Some(assignment) = ledger.wing_assignment(w.id).cloned() else {
            if air_reinforcement_rule(world, w.id) != 1 {
                continue;
            }
            let n = aoww_types::cast::to_u32(world.st.defines.wing_size.max(1))
                .min(world.st.defines.air_wing_max_size)
                .saturating_sub(w.count)
                .min(5)
                .min(aoww_types::cast::to_u32((*pool).max(0)));
            if n > 0 {
                growth.insert(w.id, n);
                *pool -= aoww_types::cast::to_i32(n);
            }
            continue;
        };
        let base = AirWingBase::Land;
        let mut native = None;
        let mut unknown = false;
        for (&id, &n) in &assignment.named {
            if n == 0 {
                continue;
            }
            match native_aircraft_unit_spec(world, host, id, base) {
                Ok(Some(spec)) => {
                    if native.as_ref().is_some_and(|old| old != &spec) {
                        unknown = true;
                    }
                    native = Some(spec);
                }
                Ok(None) => {
                    if !world.st.unit_data.air_wings.units.is_empty() {
                        unknown = true;
                    }
                }
                Err(_) => unknown = true,
            }
        }
        if unknown || (native.is_some() && assignment.anonymous > 0) {
            continue;
        }
        let limit = native
            .as_ref()
            .map_or_else(|| aoww_types::cast::to_u32(world.st.defines.wing_size.max(1)), |s| s.size)
            .min(world.st.defines.air_wing_max_size);
        let budget = limit.saturating_sub(w.count).min(5).min(aoww_types::cast::to_u32((*pool).max(0)));
        if budget == 0 {
            continue;
        }
        let stock = ledger.country_stock(w.owner).cloned().unwrap_or_default();
        let mut draws = Vec::new();
        let mut drawn = 0;
        let mut room = budget;
        for (&id, &count) in &stock.named {
            if count == 0 {
                continue;
            }
            if !air_reinforcement_accepts(world, w.id, CountryId(w.owner), Some(id)) {
                continue;
            }
            if !src.resolve_model(id).ok().flatten().is_some_and(|m| m.role == role) {
                continue;
            }
            let Ok(spec) = native_aircraft_unit_spec(world, host, id, base) else {
                continue;
            };
            if spec.is_none() && native.is_some() {
                continue;
            }
            if let Some(spec) = spec {
                if assignment.anonymous > 0 || native.as_ref().is_some_and(|old| old != &spec) {
                    continue;
                }
                let headroom = spec.size.saturating_sub(w.count.saturating_add(drawn));
                if headroom == 0 {
                    continue;
                }
                room = room.min(headroom);
                native = Some(spec);
            }
            let n = count.min(room);
            if n > 0 {
                draws.push((Some(id), n));
                drawn += n;
                room -= n;
            }
            if room == 0 {
                break;
            }
        }
        let n = if native.is_none() && air_reinforcement_accepts(world, w.id, CountryId(w.owner), None) {
            stock.anonymous.get(&role).copied().unwrap_or(0).min(room)
        } else {
            0
        };
        if n > 0 {
            draws.push((None, n));
            drawn += n;
        }
        if drawn > 0 {
            ledger.assign(&src, w.owner, w.id, role, &draws).map_err(|e| e.to_string())?;
            growth.insert(w.id, drawn);
            *pool -= aoww_types::cast::to_i32(drawn);
        }
    }
    ledger.check_invariants(&src)?;
    Ok((ledger, growth))
}

pub fn move_service_wings_to(w: &mut World, wings: &[u32], to: u16) -> [i64; 5] {
    let mut moved = [0i64; 5];
    if wings.is_empty() {
        return moved;
    }
    let mut snap = w.air.air_service.aircraft_service.snapshot();
    for e in &mut snap.wings {
        if e.owner != to && wings.contains(&e.wing) {
            if let Some(slot) = moved.get_mut(role_index(e.role)) {
                *slot += e.batches.iter().map(|&(_, count)| count as i64).sum::<i64>();
            }
            e.owner = to;
            for origin in &mut snap.origins {
                if origin.wing == Some(e.wing) {
                    origin.owner = to;
                }
            }
            for property in &mut snap.properties {
                if property.wing == Some(e.wing) {
                    property.owner = to;
                }
            }
        }
    }
    if let Ok(ledger) = AircraftServiceLedger::restore(snap) {
        w.air.air_service.aircraft_service = ledger;
    }
    moved
}

pub fn state_aircraft_service(world: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    let mut snap = if b.writing() { world.air.air_service.aircraft_service.snapshot() } else { Default::default() };
    b.vec(&mut snap.stock);
    b.vec(&mut snap.wings);
    b.vec(&mut snap.origins);
    b.vec(&mut snap.properties);
    if b.is_err() {
        return;
    }
    let checked = AircraftServiceLedger::restore(snap).map_err(|e| e.to_string()).and_then(|ledger| {
        ledger.check_invariants(&ledger_source(world, host))?;
        for assignment in ledger.wings() {
            let w = world
                .air
                .wings
                .iter()
                .find(|w| w.id == assignment.wing && w.owner == assignment.owner)
                .ok_or("saved aircraft wing is missing")?;
            if service_role(w.wing_type) != Some(assignment.role) || w.count != assignment.total() {
                return Err("saved aircraft wing count or role mismatch".into());
            }
        }
        Ok(ledger)
    });
    match checked {
        Ok(ledger) => {
            if !b.writing() {
                world.air.air_service.aircraft_service = ledger;
            }
        }
        Err(e) => b.fail(&format!("invalid aircraft service: {e}")),
    }
}
