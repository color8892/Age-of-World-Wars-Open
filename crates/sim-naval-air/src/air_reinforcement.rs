//! Native four reinforcement filters. Allocation order remains the documented adapter.
use crate::{Bin, NavalAirHost};
pub use aoww_air_service::wing_policy::{AIR_REINFORCEMENT_RULES, AirReinforcement};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::AirWingType;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirReinforcementError {
    Invalid(&'static str),
    NotFound(&'static str),
    Forbidden(&'static str),
}

/// Foreign physical snapshots do not prove the receiver's obsolete/current status.
pub fn air_model_obsolete_for(world: &World, owner: CountryId, model: u32) -> Option<bool> {
    world.equipment.equipment_designs.get(owner.index())?.iter().find(|d| d.id == model && !d.retired).map(|d| d.obsolete)
}

pub fn air_reinforcement_rule(w: &World, wing: u32) -> u8 {
    w.air.reinforcement.iter().find(|r| r.wing == wing).map_or(1, |r| r.rule)
}
pub fn air_reinforcement_rule_name(w: &World, wing: u32) -> &'static str {
    AIR_REINFORCEMENT_RULES.get(air_reinforcement_rule(w, wing) as usize).map_or("", |r| r.0)
}
pub fn set_air_reinforcement(
    w: &mut World,
    _host: &dyn NavalAirHost,
    owner: CountryId,
    wing: u32,
    rule: u8,
) -> Result<(), AirReinforcementError> {
    if rule > 3 {
        return Err(AirReinforcementError::Invalid("unknown air reinforcement rule"));
    }
    let a =
        w.air.wings.iter().find(|a| a.id == wing && a.owner == owner).ok_or(AirReinforcementError::NotFound("owned air wing not found"))?;
    if air_reinforcement_rule(w, wing) == rule {
        return Ok(());
    }
    let mut models = if rule == 3 {
        crate::aircraft_designs::aircraft_wing_batches(w, a).into_iter().filter(|b| b.1 > 0).map(|b| b.0).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    models.sort();
    models.dedup();
    if rule == 3 && models.is_empty() {
        return Err(AirReinforcementError::Forbidden("specialized wing has no physical model selection"));
    }
    w.air.reinforcement.retain(|r| r.wing != wing);
    if rule != 1 {
        w.air.reinforcement.push(AirReinforcement { wing, rule, models });
        w.air.reinforcement.sort_by_key(|r| r.wing);
    }
    Ok(())
}

pub fn air_reinforcement_accepts(w: &World, wing: u32, owner: CountryId, model: Option<u32>) -> bool {
    match air_reinforcement_rule(w, wing) {
        0 => model.and_then(|m| air_model_obsolete_for(w, owner, m)) == Some(true),
        1 => true,
        2 => model.and_then(|m| air_model_obsolete_for(w, owner, m)) == Some(false),
        3 => w.air.reinforcement.iter().find(|r| r.wing == wing).is_some_and(|r| r.models.binary_search(&model).is_ok()),
        _ => false,
    }
}

/// An explicit composition edit replaces the specialized selection; combat does not.
pub fn refresh_air_specialization(world: &mut World, _host: &dyn NavalAirHost, wing: u32) {
    if air_reinforcement_rule(world, wing) != 3 {
        return;
    }
    let Some(w) = world.air.wings.iter().find(|w| w.id == wing) else {
        return;
    };
    let mut models =
        crate::aircraft_designs::aircraft_wing_batches(world, w).into_iter().filter(|b| b.1 > 0).map(|b| b.0).collect::<Vec<_>>();
    models.sort();
    models.dedup();
    if let Some(r) = world.air.reinforcement.iter_mut().find(|r| r.wing == wing) {
        r.models = models;
    }
}

pub fn copy_air_reinforcement(w: &mut World, source: u32, child: u32) {
    if let Some(mut r) = w.air.reinforcement.iter().find(|r| r.wing == source).cloned() {
        r.wing = child;
        w.air.reinforcement.push(r);
        w.air.reinforcement.sort_by_key(|r| r.wing);
    }
}

pub fn state_air_reinforcement(world: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    let mut rows = world.air.reinforcement.clone();
    b.vec(&mut rows);
    if b.is_err() {
        return;
    }
    let valid = !rows.windows(2).any(|r| matches!(r, [a, b] if a.wing >= b.wing))
        && rows.iter().all(|r| {
            let Some(w) = world.air.wings.iter().find(|w| w.id == r.wing) else {
                return false;
            };
            r.wing != 0
                && [0, 2, 3].contains(&r.rule)
                && if r.rule == 3 {
                    !r.models.is_empty()
                        && !r.models.windows(2).any(|m| matches!(m, [a, b] if a >= b))
                        && r.models.iter().all(|m| {
                            m.is_none_or(|id| {
                                host.equipment_design_any(world, id).and_then(|d| d.kind).is_some_and(|kind| {
                                    kind == match w.wing_type {
                                        AirWingType::Fighter => EquipmentType::Fighter,
                                        AirWingType::CAS => EquipmentType::Cas,
                                        AirWingType::StrategicBomber => EquipmentType::Bomber,
                                        AirWingType::Scout => EquipmentType::Scout,
                                        AirWingType::Transport => EquipmentType::Transport,
                                    }
                                })
                            })
                        })
                } else {
                    r.models.is_empty()
                }
        });
    if !valid {
        b.fail("invalid air reinforcement rules, references or order");
        return;
    }
    if !b.writing() {
        world.air.reinforcement = rows;
    }
}
