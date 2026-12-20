//! Carry existing aggregate paid-flight receipts through an explicit wing split.
use crate::NavalAirHost;
use aoww_air_service::wing_policy::proportional_share as share;
use aoww_world::World;
use aoww_world::types::AirWingType;

pub fn split_air_reorganization_progress(
    world: &mut World,
    _host: &dyn NavalAirHost,
    source: u32,
    child: u32,
    count: u32,
    total: u32,
    xp: f64,
) {
    if let Some(at) = world.air.wing_flights.iter().position(|r| r.wing == source)
        && let Some(old) = world.air.wing_flights.get_mut(at)
    {
        let mut moved = old.clone();
        moved.wing = child;
        let sorties = old.sorties;
        moved.flight_count = aoww_types::cast::to_u32(share(old.flight_count as u64, count, total));
        old.flight_count -= moved.flight_count;
        moved.sorties = aoww_types::cast::to_u32(share(sorties as u64, count, total));
        old.sorties -= moved.sorties;
        moved.fuel_used = aoww_types::cast::to_i64(share(aoww_types::cast::to_u64(old.fuel_used.max(0)), count, total));
        old.fuel_used -= moved.fuel_used;
        moved.completion_sorties_micro = if sorties > 0 { share(old.completion_sorties_micro, moved.sorties, sorties) } else { 0 };
        old.completion_sorties_micro -= moved.completion_sorties_micro;
        moved.naval_sorties_micro = if sorties > 0 { share(old.naval_sorties_micro, moved.sorties, sorties) } else { 0 };
        old.naval_sorties_micro -= moved.naval_sorties_micro;
        if old.completion_sorties_micro == 0 {
            old.completion_day = None;
        }
        if moved.completion_sorties_micro == 0 {
            moved.completion_day = None;
        }
        world.air.wing_flights.push(moved);
        world.air.wing_flights.sort_by_key(|r| r.wing);
    }
    // These are mean pilot XP and per-pilot high-water fractions, not newly
    // earned XP. Already paid country XP and fuel balances remain unchanged.
    if world.air.wings.iter().any(|w| w.id == source && w.wing_type == AirWingType::Transport) {
        world.air.wing_experience.retain(|r| r.wing != child);
        if let Some(mut row) = world.air.wing_experience.iter().find(|r| r.wing == source).cloned() {
            row.wing = child;
            world.air.wing_experience.push(row);
            world.air.wing_experience.sort_by_key(|r| r.wing);
        }
    } else {
        crate::air_training::store_air_wing_xp(world, source, xp);
        world.air.wing_experience.retain(|r| r.wing != child);
        crate::air_training::store_air_wing_xp(world, child, xp);
    }
    if let Some(mut clock) = world.air.hour_runtime.wings.iter().find(|r| r.wing == source).cloned() {
        clock.wing = child;
        world.air.hour_runtime.wings.push(clock);
        world.air.hour_runtime.wings.sort_by_key(|r| r.wing);
    }
    if let Some(at) = world.air.hour_runtime.combat_receipts.iter().position(|r| r.wing == source)
        && let Some(old) = world.air.hour_runtime.combat_receipts.get_mut(at)
    {
        let mut moved = old.clone();
        moved.wing = child;
        moved.lease_planes = aoww_types::cast::to_u32(share(moved.lease_planes as u64, count, total));
        old.lease_planes -= moved.lease_planes;
        world.air.hour_runtime.combat_receipts.push(moved);
        world.air.hour_runtime.combat_receipts.retain(|r| r.lease_planes > 0 || r.carrier_combat_micro > 0 || r.carrier_ground_micro > 0);
        world.air.hour_runtime.combat_receipts.sort_by_key(|r| r.wing);
    }
    if let Some(completion) = world.air.hour_runtime.mission_completion.get(&source).copied() {
        world.air.hour_runtime.mission_completion.insert(child, completion);
    }
    let batches: Vec<_> = world
        .air
        .hour_runtime
        .batch_mission_completion
        .iter()
        .filter(|((wing, _), _)| *wing == source)
        .map(|((_, model), &factor)| (*model, factor))
        .collect();
    for (model, factor) in batches {
        if world.air.air_service.aircraft_service.wing_assignment(child).and_then(|a| a.batch_of(model)).is_some_and(|n| n > 0) {
            world.air.hour_runtime.batch_mission_completion.insert((child, model), factor);
        }
    }
    if let Some(filter) = world.air.hour_runtime.strike_filter.as_mut()
        && filter.contains(&source)
    {
        filter.insert(child);
    }
}
