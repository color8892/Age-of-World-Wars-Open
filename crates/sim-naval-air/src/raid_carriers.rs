//! Named ship and carrier wing checks for raids from intelligence.
//!
//! Moved unchanged from `aoww-sim-intel`'s raid origins, so a raid asks naval-air once per ship or
//! wing instead of several host calls.

use crate::NavalAirHost;
use crate::aircraft_designs::aircraft_wing_batches;
use crate::carrier_aircraft::{carrier_deck_capacity, carrier_location};
use crate::carrier_battle::carrier_internal_reserved;
use crate::carrier_platforms::carrier_model_allowed_on;
use crate::carrier_recovery::carrier_recovery_busy;
use crate::naval_construction::designs::shared_service_design_with_host;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_types::command_error::CommandError;
use aoww_world::World;

/// The province a raid starts from when it sails from an owned named carrier or submarine whose
/// class is in `starting_types`.
pub fn raid_ship_origin(w: &World, host: &dyn NavalAirHost, owner: CountryId, starting_types: &[String], ship: u64) -> Result<u32, String> {
    let s = w
        .naval
        .runtime
        .ship(ShipId(ship))
        .filter(|s| s.owner == owner && s.status == ShipStatus::Available && s.hp > 0.0)
        .ok_or("owned available named ship not found")?;
    let kind = shared_service_design_with_host(w, Some(host), s)
        .map_err(CommandError::from)?
        .ship_kind
        .clone()
        .ok_or_else(|| String::from("ship class unavailable"))?;
    if !["carrier", "submarine"].contains(&kind.as_str()) || !starting_types.iter().any(|t| t == &kind) {
        return Err("ship class is not an allowed raid origin".into());
    }
    if kind == "carrier" && carrier_deck_capacity(w, host, ship) == 0 {
        return Err("carrier deck unavailable".into());
    }
    let location = carrier_location(w, host, ship).ok_or("ship location unavailable")?;
    if w.st.is_land(location.province as usize) && w.controller.get(location.province as usize) != Some(&owner) {
        return Err("ship origin port is no longer controlled".into());
    }
    Ok(location.province)
}

/// Whether `owner`'s carrier wing can fly a raid from `ship`: it is embarked there, not awaiting
/// recovery or held for a carrier battle, has aircraft, and every model aboard may use that deck.
pub fn carrier_raid_wing_ready(world: &World, host: &dyn NavalAirHost, owner: CountryId, wing: u32, ship: u64) -> bool {
    !carrier_recovery_busy(world, wing)
        && !carrier_internal_reserved(world, host, wing)
        && aoww_world::shared_reads::carrier_air_wing_ship(world, wing) == Some(ship)
        && world.air.wings.iter().find(|w| w.id == wing && w.owner == owner.raw() && w.count > 0).is_some_and(|w| {
            aircraft_wing_batches(world, w)
                .iter()
                .all(|&(id, n)| n == 0 || id.is_some_and(|id| carrier_model_allowed_on(world, host, ship, id)))
        })
}
