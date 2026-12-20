//! Physical airborne batches stay in their wing's ledger, reserved until landing.
//! Legacy recovery deadlines stay unchanged. New v164 cycles use the user's 0/0/0/2/1h rule.
use crate::NavalAirHost;
use crate::aces::ace_accident_outcomes;
use crate::air_reinforcement::copy_air_reinforcement;
use crate::carrier_platforms::{carrier_manifest_model, mega_carrier_platform};
use crate::nuclear_strikes::military_hour;
use aoww_air_service::hour_records::CarrierSortie;
use aoww_data::map::MapData;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::{CountryId, NONE};
use aoww_world::state::air_training::AirWingFlight;
use aoww_world::state::carrier_aircraft::{CarrierAirWing, CarrierTargetBatch};
use aoww_world::types::{AirMission, AirWing};
use aoww_world::{Bin, World};
use std::collections::BTreeSet;

pub use aoww_world::state::carrier_recovery::CarrierRecovery;

fn recovery_distance(map: &MapData, from: u32, to: u32) -> Option<f64> {
    let &(ax, ay) = map.centroid.get(from as usize)?;
    let &(bx, by) = map.centroid.get(to as usize)?;
    let width = map.width.max(1) as f64;
    let dx = (ax as f64 - bx as f64).abs().rem_euclid(width);
    Some((dx.min(width - dx).powi(2) + (ay as f64 - by as f64).powi(2)).sqrt())
}

pub fn carrier_recovery(w: &World, wing: u32) -> Option<&CarrierRecovery> {
    w.naval.carrier_recoveries.iter().find(|r| r.wing == wing)
}

pub fn carrier_airborne_planes(w: &World, host: &dyn crate::NavalAirLogisticsHost, wing: u32) -> u32 {
    carrier_recovery(w, wing).map_or(0, |r| r.models.iter().map(|(_, n)| *n).sum()).max(host.carrier_raid_airborne_count(w, wing))
}

pub fn carrier_recovery_busy(w: &World, wing: u32) -> bool {
    carrier_recovery(w, wing).is_some() || w.air.hour_runtime.sorties.iter().any(|s| s.wing == wing)
}

pub fn record_carrier_recovery(w: &mut World, host: &dyn NavalAirHost, wing: u32, carrier: u64, hour: u64, models: Vec<(u32, u32)>) {
    record_carrier_recovery_due(w, host, wing, carrier, hour, hour.saturating_add(w.st.defines.carrier_battle.combat_delay as u64), models);
}

pub fn record_carrier_sortie_recovery(w: &mut World, host: &dyn NavalAirHost, wing: u32, carrier: u64, hour: u64, models: Vec<(u32, u32)>) {
    record_carrier_recovery_due(w, host, wing, carrier, hour, hour.saturating_add(2), models);
    let returning = carrier_recovery(w, wing).is_some_and(|r| r.launched_hour == hour);
    if let Some(s) = w.air.hour_runtime.sorties.iter_mut().find(|s| s.wing == wing && s.launched == hour) {
        s.phase = if returning { CarrierSortie::RETURNING } else { CarrierSortie::READYING };
        s.due = hour.saturating_add(if returning { 2 } else { 3 });
    }
}

pub fn begin_carrier_sortie(w: &mut World, wing: u32, owner: CountryId, carrier: u64, hour: u64) {
    if carrier_recovery_busy(w, wing) {
        return;
    }
    w.air.hour_runtime.sorties.push(CarrierSortie {
        wing,
        owner: owner.raw(),
        carrier,
        launched: hour,
        phase: CarrierSortie::TAKEOFF,
        due: hour,
        attacked: false,
    });
    w.air.hour_runtime.sorties.sort_by_key(|s| s.wing);
}

pub fn carrier_sorties_outbound(w: &mut World, hour: u64) {
    for s in &mut w.air.hour_runtime.sorties {
        if s.launched == hour && s.phase == CarrierSortie::TAKEOFF {
            s.phase = CarrierSortie::OUTBOUND;
        }
    }
}

pub fn carrier_sorties_attack(w: &mut World, hour: u64) {
    for s in &mut w.air.hour_runtime.sorties {
        if s.launched == hour && s.phase == CarrierSortie::OUTBOUND && !s.attacked {
            s.phase = CarrierSortie::ATTACK;
            s.attacked = true;
        }
    }
}

fn record_carrier_recovery_due(
    world: &mut World,
    host: &dyn NavalAirHost,
    wing: u32,
    carrier: u64,
    hour: u64,
    due: u64,
    models: Vec<(u32, u32)>,
) {
    let Some(w) = world.air.wings.iter().find(|w| w.id == wing).copied() else {
        return;
    };
    let Some(base) = crate::carrier_aircraft::carrier_location(world, host, carrier) else {
        return;
    };
    if carrier_recovery(world, wing).is_some()
        || world.air.hour_runtime.sorties.iter().any(|s| s.wing == wing && s.phase != CarrierSortie::ATTACK)
    {
        return;
    }
    let Some(ranges) = models
        .iter()
        .map(|&(id, _)| crate::aircraft_designs::aircraft_model_stat_for(world, host, CountryId(w.owner), id, w.mission, "air_range"))
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    let range_px = ranges.into_iter().fold(f64::INFINITY, f64::min)
        * (1.0 + world.countries.country_mods.get(w.owner as usize).map_or(0.0, |m| m.air_range_factor as f64)).max(0.0)
        * world.st.defines.naval_range_to_ingame_distance as f64;
    if models.is_empty() || !range_px.is_finite() || range_px < 0.0 {
        return;
    }
    world.naval.carrier_recoveries.push(CarrierRecovery {
        wing,
        owner: w.owner,
        carrier,
        province: base.province,
        launched_hour: hour,
        recover_hour: due,
        range_px,
        models,
    });
    world.naval.carrier_recoveries.sort_by_key(|r| r.wing);
}

pub fn recovery_destination(world: &World, host: &dyn NavalAirHost, r: &CarrierRecovery) -> Option<(Option<u64>, u16)> {
    let incoming: u64 = r.models.iter().map(|(_, n)| *n as u64).sum();
    let mut decks = world
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.owner == r.owner && s.status == ShipStatus::Available)
        .filter_map(|s| {
            // Every test below only rejects the ship, so the cheap location and range tests go first.
            let location = crate::carrier_aircraft::carrier_location(world, host, s.id.0)?;
            let distance = recovery_distance(&world.st.map, r.province, location.province)?;
            if distance > r.range_px {
                return None;
            }
            let needs_check = crate::carrier_aircraft::submarine_aircraft_platform(world, s.id.0)
                || s.id.0 != r.carrier && mega_carrier_platform(world, host, s.id.0)
                || r.models.iter().any(|&(m, _)| !crate::carrier_aircraft::carrier_model_capable(world, host, m));
            if needs_check && !crate::carrier_aircraft::carrier_return_batches_fit(world, host, s.id.0, &r.models) {
                return None;
            }
            let allocated = crate::carrier_aircraft::carrier_deck_planes(world, s.id.0)
                .saturating_sub(if crate::carrier_aircraft::carrier_air_wing_ship(world, r.wing) == Some(s.id.0) { incoming } else { 0 });
            (distance <= r.range_px
                && allocated.saturating_add(incoming) <= crate::carrier_aircraft::carrier_deck_capacity(world, host, s.id.0) as u64)
                .then_some((s.id.0 != r.carrier, distance, s.id.0))
        })
        .collect::<Vec<_>>();
    decks.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
    if let Some((_, _, ship)) = decks.first() {
        return Some((Some(*ship), 0));
    }
    let mut airports = (0..world.st.states.len())
        .filter(|&s| crate::air_navy::is_air_base_of(world, host, s, CountryId(r.owner)))
        .filter_map(|s| {
            let base = aoww_world::shared_reads::air_base_location_static(&world.st, s)?;
            if world
                .controller
                .get(base.province as usize)
                .is_none_or(|&holder| holder != r.owner && (holder == NONE || !host.flies_from_host(world, CountryId(r.owner), holder)))
            {
                return None;
            }
            let distance = recovery_distance(&world.st.map, r.province, base.province)?;
            let stationed: u64 = world
                .air
                .wings
                .iter()
                .filter(|w| w.base_state as usize == s && !crate::carrier_aircraft::is_carrier_air_wing(world, w.id))
                .filter(|w| w.id != r.wing)
                .map(|w| w.count as u64)
                .sum();
            (distance <= r.range_px
                && stationed.saturating_add(incoming) <= world.buildings.state_air_base.get(s).copied().unwrap_or(0) as u64 * 200)
                .then_some((distance, base.province, aoww_types::cast::to_u16(s)))
        })
        .collect::<Vec<_>>();
    airports.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    airports.first().map(|(_, _, state)| (None, *state))
}

pub fn land_recovery(
    world: &mut World,
    host: &dyn NavalAirHost,
    r: &CarrierRecovery,
    ship: Option<u64>,
    base: u16,
    hour: u64,
) -> Result<u32, String> {
    let Some(original) = world.air.wings.iter().find(|w| w.id == r.wing).copied() else {
        return Err("returning wing missing".into());
    };
    // The recovery records the actual carrier origin even if its hull was
    // sunk/captured and reconciliation has cleared the current binding.
    let previous_embargo = world.naval.carrier_air_wings.iter().find(|b| b.wing == r.wing).map_or(0, |b| b.reinforce_after);
    let origin_mega = world.naval.carrier_air_wings.iter().any(|b| b.wing == r.wing && b.mega_carrier);
    let mega_carrier = ship.map_or(origin_mega, |ship| mega_carrier_platform(world, host, ship));
    let embargo =
        if ship.is_none() { hour.saturating_add(world.st.defines.carrier_transfer_reinforce_hours as u64) } else { previous_embargo };
    let returning: u32 = r.models.iter().map(|(_, n)| *n).sum();
    let split = returning < original.count && crate::carrier_aircraft::carrier_air_wing_ship(world, r.wing) != ship;
    let id = if split {
        world.air.air_service.next_wing_id.checked_add(1).ok_or("wing identity exhausted")?;
        world.air.air_service.next_wing_id
    } else {
        r.wing
    };
    if split {
        let batches = r.models.iter().map(|&(m, n)| (Some(m), n)).collect::<Vec<_>>();
        // Returning aircraft retain their physical donor and reliability;
        // routing through stock could substitute another batch of this model.
        {
            let src = crate::aircraft_service::ledger_source(world, host);
            let mut ledger = world.air.air_service.aircraft_service.clone();
            ledger.split_assignment(&src, r.owner, r.wing, id, &batches)?;
            world.air.air_service.aircraft_service = ledger;
        }
        // Settle actual pilot losses before splitting their mean XP; a
        // change in unit identity must not erase casualty adjustments.
        crate::air_training::reconcile_air_wing_pilots(world, host);
        world.air.air_service.next_wing_id += 1;
        let Some(source) = world.air.wings.iter_mut().find(|w| w.id == r.wing) else {
            return Err("carrier air wing missing during return".into());
        };
        source.count -= returning;
        if let Some(binding) = world.naval.carrier_air_wings.iter_mut().find(|b| b.wing == r.wing) {
            for &(model, count) in &r.models {
                if let Some(target) = binding.models.iter_mut().find(|m| m.model == model) {
                    target.count = target.count.saturating_sub(count);
                }
            }
            binding.models.retain(|m| m.count > 0);
        }
        world.air.wings.push(AirWing { id, count: returning, mission: AirMission::None, ..original });
        copy_air_reinforcement(world, r.wing, id);
        if let Some(mut xp) = world.air.wing_experience.iter().find(|x| x.wing == r.wing).cloned() {
            xp.wing = id;
            world.air.wing_experience.push(xp);
        }
        if let Some(record) = world.air.wing_flights.iter_mut().find(|x| x.wing == r.wing) {
            record.pilot_count = original.count - returning;
            let carry = record.xp_carry;
            world.air.wing_flights.push(AirWingFlight {
                wing: id,
                owner: r.owner,
                xp_carry: carry,
                pilot_count: returning,
                ..Default::default()
            });
            world.air.wing_flights.sort_by_key(|x| x.wing);
        }
    }
    let Some(w) = world.air.wings.iter_mut().find(|w| w.id == id) else {
        return Err("carrier air wing missing after split".into());
    };
    if ship.is_none() {
        w.base_state = base;
        w.days_in_zone = 0;
        w.mission = AirMission::None;
    }
    if let Some(binding) = world.naval.carrier_air_wings.iter_mut().find(|b| b.wing == id) {
        binding.ship = ship;
        binding.reinforce_after = embargo;
        binding.mega_carrier = mega_carrier;
    } else {
        world.naval.carrier_air_wings.push(CarrierAirWing {
            wing: id,
            ship,
            reinforce_after: embargo,
            mega_carrier,
            models: r.models.iter().map(|&(model, count)| CarrierTargetBatch { model, count }).collect(),
        });
    }
    world.naval.carrier_air_wings.sort_by_key(|b| b.wing);
    if ship
        .is_some_and(|ship| crate::carrier_aircraft::submarine_aircraft_platform(world, ship) || mega_carrier_platform(world, host, ship))
    {
        crate::carrier_aircraft::update_carrier_composition(world, host, id);
    }
    crate::air_training::reconcile_air_wing_pilots(world, host);
    Ok(id)
}

pub fn tick_carrier_recoveries(world: &mut World, host: &dyn NavalAirHost, hour: u64) {
    // Reconcile reservations with losses in other domains before landing.
    for r in &mut world.naval.carrier_recoveries {
        for (model, count) in &mut r.models {
            *count = (*count)
                .min(world.air.air_service.aircraft_service.wing_assignment(r.wing).and_then(|a| a.batch_of(Some(*model))).unwrap_or(0));
        }
        r.models.retain(|(_, count)| *count > 0);
    }
    world.naval.carrier_recoveries.retain(|r| !r.models.is_empty() && world.air.wings.iter().any(|w| w.id == r.wing && w.owner == r.owner));
    let due = world.naval.carrier_recoveries.iter().filter(|r| r.recover_hour <= hour).cloned().collect::<Vec<_>>();
    for r in due {
        let mut landed = None;
        if let Some((ship, base)) = recovery_destination(world, host, &r) {
            match land_recovery(world, host, &r, ship, base, hour) {
                Ok(id) => landed = Some(id),
                Err(_) => continue,
            }
        } else {
            let losses: std::collections::BTreeMap<(u16, u32, u32), u32> =
                r.models.iter().map(|&(m, n)| ((r.owner, r.wing, m), n)).collect();
            if !crate::carrier_battle::apply_carrier_cycle_losses(world, host, &losses) {
                continue;
            }
            ace_accident_outcomes(world, host, &[(r.wing, r.models.iter().map(|(_, n)| *n).sum())]);
        }
        world.naval.carrier_recoveries.retain(|x| x.wing != r.wing);
        if let Some(s) = world.air.hour_runtime.sorties.iter_mut().find(|s| s.wing == r.wing)
            && let Some(id) = landed
        {
            s.wing = id;
            s.phase = CarrierSortie::READYING;
            s.due = s.launched.saturating_add(3);
        }
    }
}

pub fn tick_carrier_sortie_phases(world: &mut World, hour: u64) {
    let live: BTreeSet<_> = world.air.wings.iter().map(|w| w.id).collect();
    let returning: BTreeSet<_> = world.naval.carrier_recoveries.iter().map(|r| r.wing).collect();
    world
        .air
        .hour_runtime
        .sorties
        .retain(|s| live.contains(&s.wing) && if s.phase == CarrierSortie::RETURNING { returning.contains(&s.wing) } else { hour < s.due });
    world.air.hour_runtime.sorties.sort_by_key(|s| s.wing);
}

pub fn takeoff_raid_wing(world: &World, host: &dyn NavalAirHost, owner: CountryId, wing: u32, origin: Option<u64>) -> Result<(), String> {
    let w = world.air.wings.iter().find(|w| w.id == wing && w.owner == owner).ok_or("raid wing not found")?;
    if carrier_recovery_busy(world, wing) {
        return Err("raid wing still airborne in naval combat".into());
    }
    if let Some(ship) = origin
        && (crate::carrier_aircraft::carrier_air_wing_ship(world, wing) != Some(ship)
            || !crate::carrier_aircraft::aircraft_base_available(world, host, w))
    {
        return Err("raid aircraft are not on the selected live carrier".into());
    }
    Ok(())
}

pub fn land_raid_wing(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    wing: u32,
    province: u32,
    ship: Option<u64>,
) -> Result<(), String> {
    let origin_ship = crate::carrier_aircraft::carrier_air_wing_ship(w, wing);
    land_raid_wing_from(w, host, owner, wing, province, ship, origin_ship)
}

/// The actual raid origin survives loss of its deck; do not infer it from
/// the current binding after hull reconciliation has cleared that binding.
pub fn land_raid_wing_from(
    world: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    wing: u32,
    province: u32,
    ship: Option<u64>,
    origin_ship: Option<u64>,
) -> Result<(), String> {
    let from_carrier = origin_ship.is_some() || crate::carrier_aircraft::carrier_air_wing_ship(world, wing).is_some();
    let w = world.air.wings.iter().find(|w| w.id == wing && w.owner == owner).ok_or("returning raid wing not found")?;
    if let Some(ship) = ship {
        if crate::carrier_aircraft::submarine_aircraft_platform(world, ship)
            || mega_carrier_platform(world, host, ship)
            || crate::aircraft_designs::aircraft_wing_batches(world, w)
                .iter()
                .any(|&(m, n)| n > 0 && m.is_some_and(|m| !crate::carrier_aircraft::carrier_model_capable(world, host, m)))
        {
            let batches = crate::aircraft_designs::aircraft_wing_batches(world, w)
                .into_iter()
                .map(|(model, n)| model.map(|model| (model, n)))
                .collect::<Option<Vec<_>>>()
                .ok_or("return carrier requires identified aircraft")?;
            if !crate::carrier_aircraft::carrier_return_batches_fit(world, host, ship, &batches) {
                return Err("return aircraft do not fit the carrier platform".into());
            }
        }
        let location = crate::carrier_aircraft::carrier_location(world, host, ship).ok_or("return carrier unavailable")?;
        if location.province != province || world.naval.runtime.ship(ShipId(ship)).is_none_or(|s| s.owner != owner) {
            return Err("return carrier owner or position changed".into());
        }
        let used = crate::carrier_aircraft::carrier_deck_planes(world, ship)
            .saturating_sub(if crate::carrier_aircraft::carrier_air_wing_ship(world, wing) == Some(ship) { w.count as u64 } else { 0 });
        if used + w.count as u64 > crate::carrier_aircraft::carrier_deck_capacity(world, host, ship) as u64 {
            return Err("return carrier deck is full".into());
        }
        let hour = military_hour(world);
        let mega_carrier = mega_carrier_platform(world, host, ship);
        let binding = world.naval.carrier_air_wings.iter_mut().find(|r| r.wing == wing).ok_or("raid carrier binding missing")?;
        binding.ship = Some(ship);
        binding.mega_carrier = mega_carrier;
        if !from_carrier {
            binding.reinforce_after = hour.saturating_add(world.st.defines.carrier_transfer_reinforce_hours as u64);
        }
    } else {
        let base = (0..world.st.states.len())
            .find(|&s| {
                crate::air_navy::is_air_base_of(world, host, s, owner)
                    && aoww_world::shared_reads::air_base_location_static(&world.st, s).is_some_and(|b| b.province == province)
            })
            .ok_or("return airport unavailable")?;
        if world
            .controller
            .get(province as usize)
            .is_none_or(|&holder| holder != owner && (holder == NONE || !host.flies_from_host(world, owner, holder)))
        {
            return Err("return airport province is not controlled by an allowed host".into());
        }
        let stationed: u64 = world
            .air
            .wings
            .iter()
            .filter(|other| {
                other.id != wing && other.base_state as usize == base && !crate::carrier_aircraft::is_carrier_air_wing(world, other.id)
            })
            .map(|other| other.count as u64)
            .sum();
        if stationed.saturating_add(w.count as u64) > world.buildings.state_air_base.get(base).copied().unwrap_or(0) as u64 * 200 {
            return Err("return airport is full".into());
        }
        if from_carrier {
            let hour = military_hour(world);
            let binding = world.naval.carrier_air_wings.iter_mut().find(|r| r.wing == wing).ok_or("raid carrier binding missing")?;
            binding.ship = None;
            binding.reinforce_after = hour.saturating_add(world.st.defines.carrier_transfer_reinforce_hours as u64);
        }
        let Some(w) = world.air.wings.iter_mut().find(|w| w.id == wing) else {
            return Err("returning air wing vanished".into());
        };
        w.base_state = aoww_types::cast::to_u16(base);
        w.days_in_zone = 0;
    }
    if ship
        .is_some_and(|ship| crate::carrier_aircraft::submarine_aircraft_platform(world, ship) || mega_carrier_platform(world, host, ship))
    {
        crate::carrier_aircraft::update_carrier_composition(world, host, wing);
    }
    Ok(())
}

pub fn state_carrier_recoveries(world: &mut World, host: &dyn NavalAirHost, b: &mut Bin) {
    b.vec(&mut world.naval.carrier_recoveries);
    if b.is_err() {
        return;
    }
    let invalid = world.naval.carrier_recoveries.windows(2).any(|r| matches!(r, [a, b] if a.wing >= b.wing))
        || world.naval.carrier_recoveries.iter().any(|r| {
            let Some(w) = world.air.wings.iter().find(|w| w.id == r.wing && w.owner == r.owner) else {
                return true;
            };
            r.recover_hour <= r.launched_hour
                || r.launched_hour > world.day as u64 * 24 + 23
                || !r.range_px.is_finite()
                || r.range_px < 0.0
                || world.st.map.defs.get(r.province as usize).is_none()
                || world.naval.runtime.ship(ShipId(r.carrier)).is_none()
                || r.models.is_empty()
                || r.models.windows(2).any(|m| matches!(m, [a, b] if a.0 >= b.0))
                || r.models.iter().any(|&(m, n)| {
                    n == 0
                        || !carrier_manifest_model(world, host, r.wing, m)
                        || world
                            .air
                            .air_service
                            .aircraft_service
                            .wing_assignment(w.id)
                            .and_then(|a| a.batch_of(Some(m)))
                            .is_none_or(|held| held < n)
                })
                || r.models.iter().map(|(_, n)| *n as u64).sum::<u64>() > w.count as u64
        });
    if invalid {
        b.fail("invalid airborne carrier recovery identity or physical batches");
    }
}
