//! Real named hull origins; a sea-zone anchor follows the existing fleet runtime.

use crate::IntelHost;
use crate::raids::setup::{
    create_raid_in_context, raid_air_equipment_type, raid_create_context_error, raid_unit_matches, raid_wing_requirement,
};
use crate::raids::{RaidContext, RaidUnit};
use aoww_data::raids::RaidType;
use aoww_types::{CountryId, NONE};
use aoww_world::World;

pub fn raid_ship_origin(w: &World, host: &dyn IntelHost, owner: CountryId, raid_type: u16, ship: u64) -> Result<u32, String> {
    let def = w.st.raids.types.get(raid_type as usize).ok_or("unknown raid type")?;
    host.raid_ship_origin(w, owner, &def.starting_types, ship)
}

pub fn ship_raid_create_error(
    w: &World,
    host: &dyn IntelHost,
    actor: u16,
    raid_type: u16,
    target: u32,
    ship: u64,
    unit: RaidUnit,
    risk: u8,
) -> Option<String> {
    let source = match raid_ship_origin(w, host, CountryId(actor), raid_type, ship) {
        Ok(p) => p,
        Err(e) => return Some(e),
    };
    let Some(def) = w.st.raids.types.get(raid_type as usize) else {
        return Some("unknown raid type".into());
    };
    if def.arrow == "ballistic" && unit.kind != RaidUnit::MISSILE_LAUNCHER {
        return Some("actual submarine missile launcher required".into());
    }
    if def.equipment_needed().keys().any(|id| raid_air_equipment_type(id).is_some()) {
        return Some("carrier cargo aircraft require an actual embarked source, not land reserves".into());
    }
    raid_create_context_error(
        w,
        host,
        raid_type,
        RaidContext {
            id: None,
            actor,
            victim: w.controller.get(target as usize).copied().unwrap_or(CountryId(NONE)).raw(),
            target,
            source,
            unit,
            target_leader: None,
            target_capture: None,
            origin_ship: Some(ship),
        },
        risk,
    )
}

pub fn create_ship_raid(
    w: &mut World,
    host: &dyn IntelHost,
    actor: u16,
    raid_type: u16,
    target: u32,
    ship: u64,
    unit: RaidUnit,
    risk: u8,
) -> Result<u32, String> {
    if let Some(e) = ship_raid_create_error(w, host, actor, raid_type, target, ship, unit, risk) {
        return Err(e);
    }
    let source = raid_ship_origin(w, host, CountryId(actor), raid_type, ship)?;
    create_raid_in_context(
        w,
        host,
        raid_type,
        RaidContext {
            id: None,
            actor,
            victim: w.controller.get(target as usize).copied().unwrap_or(CountryId(NONE)).raw(),
            target,
            source,
            unit,
            target_leader: None,
            target_capture: None,
            origin_ship: Some(ship),
        },
        risk,
    )
}

pub fn raid_ship_busy(w: &World, ship: u64) -> bool {
    w.war.conflicts.active_raids.iter().any(|r| r.origin_ship == Some(ship))
}

pub fn carrier_raid_airborne_count(world: &World, wing: u32) -> u32 {
    if world
        .war
        .conflicts
        .active_raids
        .iter()
        .any(|r| r.origin_ship.is_some() && r.unit == (RaidUnit { kind: RaidUnit::WING, id: wing }) && r.launched.is_some())
    {
        world.air.wings.iter().find(|w| w.id == wing).map_or(0, |w| w.count)
    } else {
        0
    }
}

pub fn raid_origin_unit_matches(
    world: &World,
    host: &dyn IntelHost,
    actor: u16,
    def: &RaidType,
    source: u32,
    unit: RaidUnit,
    ship: Option<u64>,
) -> bool {
    let Some(ship) = ship else { return raid_unit_matches(world, host, actor, def, source, unit) };
    if unit.kind == RaidUnit::MISSILE_LAUNCHER {
        return host.missile_raid_unit_matches(world, CountryId(actor), def, source, unit, Some(ship));
    }
    def.arrow == "air"
        && def.starting_types.iter().any(|s| s == "carrier")
        && unit.kind == RaidUnit::WING
        && host.carrier_raid_wing_ready(world, CountryId(actor), unit.id, ship)
        && world
            .air
            .wings
            .iter()
            .find(|w| w.id == unit.id && w.owner == actor && w.count > 0)
            .is_some_and(|w| def.unit_requirements.iter().any(|r| raid_wing_requirement(world, actor, w, r)))
}
