//! Exact model/primary-role and actual platform determine native wing sizing.
use crate::NavalAirHost;
use crate::carrier_platforms::naval_design_is_mega;
use aoww_data::units_data::{AirWingBase, AirWingUnitSpec};
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_runtime::ShipId;
use aoww_world::World;
use aoww_world::types::AirWing;

pub fn native_aircraft_unit_spec(
    w: &World,
    host: &dyn NavalAirHost,
    model: u32,
    base: AirWingBase,
) -> Result<Option<AirWingUnitSpec>, String> {
    if w.st.unit_data.air_wings.units.is_empty() {
        return Ok(None);
    }
    let equipment =
        host.equipment_design_any(w, model).map(|d| d.plan.equipment.clone()).ok_or_else(|| "wing sizing model missing".to_owned())?;
    let types = if let Some(types) = crate::aircraft_designs::aircraft_design_profile(w, model).map(|p| p.types.clone()) {
        types
    } else {
        match crate::aircraft_designs::aircraft_catalog(w).and_then(|c| c.resolve_airframe(&equipment).ok()) {
            Some(frame) if frame.stats.contains_key("type_override") => return Ok(None),
            Some(frame) => frame.types,
            None => w.st.equipment.equipment_types(&equipment).into_iter().collect(),
        }
    };
    Ok(w.st.unit_data.air_wings.spec(&w.st.equipment, &equipment, &types, base)?.map(|mut s| {
        s.size = s.size.min(w.st.defines.air_wing_max_size);
        s
    }))
}
pub fn air_wing_native_spec(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Result<Option<AirWingUnitSpec>, String> {
    let base = aircraft_wing_base(w, host, crate::carrier_aircraft::carrier_air_wing_ship(w, wing.id))?;
    let mut known = None;
    let mut unknown = false;
    for (model, n) in crate::aircraft_designs::aircraft_wing_batches(w, wing) {
        if n == 0 {
            continue;
        }
        let Some(model) = model else {
            unknown = true;
            continue;
        };
        if let Some(spec) = native_aircraft_unit_spec(w, host, model, base)? {
            if known.as_ref().is_some_and(|old| old != &spec) {
                return Err("wing contains different native air units".into());
            }
            known = Some(spec);
        } else {
            unknown = true;
        }
    }
    Ok(if unknown { None } else { known })
}
pub fn air_deploy_count_check(w: &World, count: u32) -> Result<(), String> {
    if count == 0 || count > w.st.defines.air_wing_max_size {
        return Err(format!("air wing count must be 1..{}", w.st.defines.air_wing_max_size));
    }
    Ok(())
}

pub fn native_aircraft_wing_size(w: &World, host: &dyn NavalAirHost, model: u32, base: AirWingBase) -> Result<Option<u32>, String> {
    Ok(native_aircraft_unit_spec(w, host, model, base)?.map(|s| s.size))
}

pub fn aircraft_wing_base(w: &World, _host: &dyn NavalAirHost, ship: Option<u64>) -> Result<AirWingBase, String> {
    let Some(id) = ship else {
        return Ok(AirWingBase::Land);
    };
    let s = w.naval.runtime.ship(ShipId(id)).ok_or("wing platform missing")?;
    if s.role == ShipRole::Submarine {
        return Ok(AirWingBase::SubmarineCarrier);
    }
    let design = crate::naval_construction::designs::resolve_naval_service_design(w, s).map_err(|e| e.to_string())?;
    if naval_design_is_mega(w, &design)? { Ok(AirWingBase::MegaCarrier) } else { Ok(AirWingBase::Carrier) }
}

pub fn air_wing_native_capacity(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Result<Option<u32>, String> {
    Ok(air_wing_native_spec(w, host, wing)?.map(|s| s.size))
}

pub fn air_wing_capacity(w: &World, host: &dyn NavalAirHost, wing: &AirWing) -> Result<u32, String> {
    Ok(air_wing_native_capacity(w, host, wing)?
        .unwrap_or_else(|| aoww_types::cast::to_u32(w.st.defines.wing_size.max(1)))
        .min(w.st.defines.air_wing_max_size))
}
