//! Atomic explicit aircraft deployment and physical wing reorganization.
use crate::NavalAirHost;
use crate::air_reinforcement::copy_air_reinforcement;
use crate::air_wing_names::set_air_wing_name;
use crate::air_wing_reorg_progress::split_air_reorganization_progress;
use crate::air_wing_sizes::{air_deploy_count_check, aircraft_wing_base, native_aircraft_unit_spec};
use aoww_data::units_data::AirWingBase;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::{AirWing, AirWingType};
use std::collections::BTreeSet;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AirReorgError {
    Invalid(&'static str),
    Forbidden(String),
    Conflict(&'static str),
    NotFound(&'static str),
}

impl fmt::Display for AirReorgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(m) | Self::Conflict(m) | Self::NotFound(m) => f.write_str(m),
            Self::Forbidden(m) => f.write_str(m),
        }
    }
}

fn batch_count(batches: &[(Option<u32>, u32)]) -> Result<u32, AirReorgError> {
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    for &(model, n) in batches {
        if n == 0 || !seen.insert(model) {
            return Err(AirReorgError::Invalid("aircraft batches must be positive and unique"));
        }
        total = total.checked_add(n as u64).ok_or(AirReorgError::Invalid("aircraft count overflow"))?;
    }
    u32::try_from(total).map_err(|_| AirReorgError::Invalid("aircraft count overflow"))
}

fn explicit_name(name: Option<&str>) -> Result<(), AirReorgError> {
    if name.is_some_and(|n| n.trim().is_empty()) {
        return Err(AirReorgError::Invalid("explicit wing name must not be blank"));
    }
    Ok(())
}

/// A read-only view materializes existing physical claims in a scratch ledger.
pub fn air_reserve_batches(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    kind: AirWingType,
) -> Result<Vec<(Option<u32>, u32)>, String> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err("unknown living aircraft owner".into());
    }
    let expected = match kind {
        AirWingType::Fighter => EquipmentType::Fighter,
        AirWingType::CAS => EquipmentType::Cas,
        AirWingType::StrategicBomber => EquipmentType::Bomber,
        AirWingType::Scout => EquipmentType::Scout,
        AirWingType::Transport => EquipmentType::Transport,
    };
    let role = crate::aircraft_service::service_role(kind).ok_or("unknown aircraft role")?;
    let src = crate::aircraft_service::ledger_source(w, host);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    crate::aircraft_service::transfers::prepare_aircraft_role(w, &mut ledger, owner.raw(), role, &src)?;
    let Some(stock) = ledger.country_stock(owner.raw()) else {
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    let anonymous = ledger.anonymous_stock(owner.raw(), role);
    if anonymous > 0 {
        rows.push((None, anonymous));
    }
    for (&id, &n) in &stock.named {
        if n > 0 && host.equipment_design_any(w, id).is_some_and(|d| d.kind == Some(expected)) {
            rows.push((Some(id), n));
        }
    }
    Ok(rows)
}

pub fn deploy_aircraft_batches(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    base_state: u16,
    kind: AirWingType,
    batches: &[(Option<u32>, u32)],
    name: Option<&str>,
) -> Result<u32, AirReorgError> {
    reorganization_owner(w, owner)?;
    explicit_name(name)?;
    let count = batch_count(batches)?;
    air_deploy_count_check(w, count).map_err(AirReorgError::Forbidden)?;
    if base_state as usize >= w.st.states.len() || !crate::air_navy::is_air_base_of(w, host, base_state as usize, owner) {
        return Err(AirReorgError::Forbidden("owned air base unavailable".into()));
    }
    let mut staged = w.clone();
    let wing = crate::air_navy::new_wing(&mut staged, host, owner, base_state, kind, count);
    let wing_id = wing.id;
    {
        let role =
            crate::aircraft_service::service_role(kind).ok_or_else(|| AirReorgError::Forbidden("unknown aircraft role".to_string()))?;
        let src = crate::aircraft_service::ledger_source(&staged, host);
        let mut ledger = staged.air.air_service.aircraft_service.clone();
        crate::aircraft_service::transfers::prepare_aircraft_role(&staged, &mut ledger, owner.raw(), role, &src)
            .map_err(AirReorgError::Forbidden)?;
        ledger.assign(&src, owner.raw(), wing_id, role, batches).map_err(|e| AirReorgError::Forbidden(e.to_string()))?;
        ledger.check_invariants(&src).map_err(AirReorgError::Forbidden)?;
        staged.air.air_service.aircraft_service = ledger;
    }
    air_reorganization_unit(&staged, host, batches, AirWingBase::Land, false)?;
    staged.air.wings.push(wing);
    if let Some(name) = name {
        set_air_wing_name(&mut staged, wing_id, name).map_err(AirReorgError::Forbidden)?;
    }
    crate::air_operations::refresh_air_wing_efficiency(&mut staged, host, wing_id);
    *w = staged;
    Ok(wing_id)
}

pub fn split_air_wing_batches(
    world: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    source: u32,
    batches: &[(Option<u32>, u32)],
    name: Option<&str>,
) -> Result<u32, AirReorgError> {
    reorganization_owner(world, owner)?;
    explicit_name(name)?;
    let original = *world
        .air
        .wings
        .iter()
        .find(|w| w.owner == owner && w.id == source)
        .ok_or(AirReorgError::NotFound("owned source wing not found"))?;
    let count = batch_count(batches)?;
    if count == 0 || count >= original.count {
        return Err(AirReorgError::Invalid("split must leave planes in both wings"));
    }
    if host.raid_wing_busy(world, source)
        || crate::carrier_recovery::carrier_recovery_busy(world, source)
        || world.air.airborne_runtime.flights.iter().any(|f| f.wings.iter().any(|w| w.wing == source && w.phase != 3))
    {
        return Err(AirReorgError::Conflict("wing has reserved or airborne aircraft"));
    }
    let mut staged = world.clone();
    let id = crate::air_navy::new_wing(&mut staged, host, owner, original.base_state, original.wing_type, count).id;
    {
        let role = crate::aircraft_service::service_role(original.wing_type)
            .ok_or_else(|| AirReorgError::Forbidden("unknown aircraft role".to_string()))?;
        let src = crate::aircraft_service::ledger_source(&staged, host);
        let mut ledger = staged.air.air_service.aircraft_service.clone();
        crate::aircraft_service::transfers::prepare_aircraft_role(&staged, &mut ledger, owner.raw(), role, &src)
            .map_err(AirReorgError::Forbidden)?;
        ledger.split_assignment(&src, owner.raw(), source, id, batches).map_err(AirReorgError::Forbidden)?;
        staged.air.air_service.aircraft_service = ledger;
    }
    let base = aircraft_wing_base(&staged, host, crate::carrier_aircraft::carrier_air_wing_ship(&staged, source))
        .map_err(AirReorgError::Forbidden)?;
    air_reorganization_unit(&staged, host, batches, base, true)?;
    let xp = crate::air_training::air_wing_xp(&staged, host, source);
    let Some(wing) = staged.air.wings.iter_mut().find(|w| w.id == source) else {
        return Err(AirReorgError::NotFound("missing source air wing"));
    };
    wing.count -= count;
    staged.air.wings.push(AirWing { id, count, ..original });
    copy_air_reinforcement(&mut staged, source, id);
    if let Some(mut record) = staged.naval.carrier_air_wings.iter().find(|r| r.wing == source).cloned() {
        record.wing = id;
        staged.naval.carrier_air_wings.push(record);
        staged.naval.carrier_air_wings.sort_by_key(|r| r.wing);
        crate::carrier_aircraft::update_carrier_composition(&mut staged, host, source);
        crate::carrier_aircraft::update_carrier_composition(&mut staged, host, id);
    }
    if let Some(at) = staged.people.exile.air_wings.iter().position(|r| r.wing == source)
        && let Some(old) = staged.people.exile.air_wings.get_mut(at)
    {
        let mut child = old.clone();
        child.wing = id;
        child.crew.clear();
        for &(model, n) in batches {
            let crew = old
                .crew
                .iter_mut()
                .find(|c| c.model == model && c.planes >= n)
                .ok_or_else(|| AirReorgError::Forbidden("split has no matching physical exile crew".into()))?;
            let mut moved = crew.clone();
            moved.planes = n;
            crew.planes -= n;
            child.crew.push(moved);
        }
        child.crew.sort_by_key(|r| r.model);
        old.crew.retain(|c| c.planes > 0);
        staged.people.exile.air_wings.push(child);
        staged.people.exile.air_wings.sort_by_key(|r| r.wing);
    }
    split_air_reorganization_progress(&mut staged, host, source, id, count, original.count, xp);
    if let Some(name) = name {
        set_air_wing_name(&mut staged, id, name).map_err(AirReorgError::Forbidden)?;
    }
    if !host.exile_air_valid(&staged) {
        return Err(AirReorgError::Forbidden("split failed physical crew validation".into()));
    }
    crate::air_operations::refresh_air_wing_efficiency(&mut staged, host, source);
    crate::air_operations::refresh_air_wing_efficiency(&mut staged, host, id);
    *world = staged;
    Ok(id)
}

fn reorganization_owner(w: &World, owner: CountryId) -> Result<(), AirReorgError> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(AirReorgError::Forbidden("operation requires a living country".into()));
    }
    if w.air.air_service.next_wing_id == 0 || w.air.air_service.next_wing_id == u32::MAX {
        return Err(AirReorgError::Invalid("air wing id exhausted"));
    }
    Ok(())
}

fn air_reorganization_unit(
    w: &World,
    host: &dyn NavalAirHost,
    batches: &[(Option<u32>, u32)],
    base: AirWingBase,
    allow_unknown: bool,
) -> Result<(), AirReorgError> {
    let count = batch_count(batches)?;
    air_deploy_count_check(w, count).map_err(AirReorgError::Forbidden)?;
    let mut known = None;
    let mut unknown = false;
    for &(model, _) in batches {
        match model {
            Some(id) => match native_aircraft_unit_spec(w, host, id, base).map_err(AirReorgError::Forbidden)? {
                Some(spec) => {
                    if known.as_ref().is_some_and(|s| s != &spec) {
                        return Err(AirReorgError::Forbidden("mixed native air units".into()));
                    }
                    known = Some(spec);
                }
                None => {
                    if !allow_unknown {
                        return Err(AirReorgError::Forbidden("model has no verified native air unit".into()));
                    }
                    unknown = true;
                }
            },
            None => unknown = true,
        }
    }
    if known.is_some() && unknown {
        return Err(AirReorgError::Invalid("known and unknown air units cannot be mixed"));
    }
    let capacity = known.map_or_else(|| aoww_types::cast::to_u32(w.st.defines.wing_size.max(1)), |s| s.size);
    if count > capacity {
        return Err(AirReorgError::Invalid("requested aircraft exceed the unit capacity"));
    }
    Ok(())
}
