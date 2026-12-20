//! Actual fitted mega-carrier capability, distinct from ordinary CV airframes.
use crate::NavalAirHost;
use crate::air_wing_sizes::{aircraft_wing_base, native_aircraft_unit_spec};
use aoww_data::units_data::AirWingBase;
use aoww_navy::naval_ship_catalog::ResolvedDesign;
use aoww_world::World;
use std::collections::BTreeSet;

pub fn mega_carrier_platform(w: &World, host: &dyn NavalAirHost, ship: u64) -> bool {
    aircraft_wing_base(w, host, Some(ship)) == Ok(AirWingBase::MegaCarrier)
}

pub fn naval_design_is_mega(w: &World, design: &ResolvedDesign) -> Result<bool, String> {
    let mut mega = false;
    for name in design.modules.values().filter(|n| n.as_str() != "empty") {
        let mut at = Some(name.as_str());
        let mut seen = BTreeSet::new();
        while let Some(name) = at {
            if !seen.insert(name) {
                return Err("carrier module parent cycle".into());
            }
            let module = w.st.naval_catalog.modules.get(name).ok_or("carrier module missing")?;
            if let Some(flag) = &module.mega_carrier {
                match flag.as_str() {
                    "yes" => mega = true,
                    "no" => {}
                    _ => return Err("invalid native mega_carrier flag".into()),
                }
                break;
            }
            at = module.parent.as_deref();
        }
    }
    Ok(mega)
}

pub fn mega_aircraft_model(w: &World, host: &dyn NavalAirHost, model: u32) -> bool {
    native_aircraft_unit_spec(w, host, model, AirWingBase::MegaCarrier).is_ok_and(|s| s.is_some())
}

pub fn carrier_model_allowed_on(world: &World, host: &dyn NavalAirHost, ship: u64, model: u32) -> bool {
    if crate::carrier_aircraft::carrier_model_capable(world, host, model) {
        return true;
    }
    if !mega_carrier_platform(world, host, ship) || !mega_aircraft_model(world, host, model) {
        return false;
    }
    // A pending conversion cannot take aircraft its destination cannot hold.
    !world.naval.work.iter().filter(|w| w.ship == Some(ship) && w.status != "completed").any(|w| {
        world
            .st
            .tags
            .get(w.owner as usize)
            .and_then(|tag| crate::naval_construction::designs::resolve_naval_reference(world, tag, &w.hull, w.variant.as_deref()).ok())
            .filter(|d| d.ship_kind.as_deref() == Some("carrier"))
            .and_then(|d| naval_design_is_mega(world, &d).ok())
            != Some(true)
    })
}

pub fn carrier_manifest_model(w: &World, host: &dyn NavalAirHost, wing: u32, model: u32) -> bool {
    crate::carrier_aircraft::carrier_model_capable(w, host, model)
        || w.naval.carrier_air_wings.iter().any(|r| r.wing == wing && r.mega_carrier && mega_aircraft_model(w, host, model))
}

pub fn mega_carrier_refit_check(world: &World, host: &dyn NavalAirHost, ship: u64, target: &ResolvedDesign) -> Result<(), String> {
    if target.ship_kind.as_deref() == Some("carrier") && naval_design_is_mega(world, target)? {
        return Ok(());
    }
    if world.air.wings.iter().filter(|w| crate::carrier_aircraft::carrier_air_wing_ship(world, w.id) == Some(ship)).any(|w| {
        crate::aircraft_designs::aircraft_wing_batches(world, w)
            .iter()
            .any(|&(model, n)| n > 0 && model.is_some_and(|m| !crate::carrier_aircraft::carrier_model_capable(world, host, m)))
    }) {
        return Err("land ordinary aircraft before removing mega-carrier capability".into());
    }
    Ok(())
}
