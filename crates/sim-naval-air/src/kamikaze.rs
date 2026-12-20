//! Naval suicide sorties consume actual physical planes after an actual target is attacked.
//! Shared daily air interception happens before this pass; internal carrier cycles resolve theirs separately.
use crate::NavalAirHost;
use crate::air_combat;
use crate::air_operations::air_mission_assessment;
use crate::air_training::award_air_mission_completion;
use crate::aircraft_designs::{aircraft_batch_payload, aircraft_batch_property, aircraft_batch_reaches};
use crate::aircraft_service::transfers::synchronize_aircraft_service;
use crate::aircraft_service::{SortieSource, aircraft_sortie_batches};
use crate::carrier_aircraft::reconcile_carrier_air_wings;
use crate::carrier_battle::apply_physical_air_losses;
use crate::naval_air_recon::naval_recon_targets;
use crate::port_strike::{settle_air_ship_damage, ship_air_damage_reduction, ship_strike_profile, ships_at_sea_in};
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::AirMission;
use std::collections::{BTreeMap, BTreeSet};

pub fn kamikaze_strikes(world: &mut World, host: &dyn NavalAirHost) {
    let mut wings = world.air.wings.iter().filter(|w| w.mission == AirMission::NavalKamikaze).copied().collect::<Vec<_>>();
    wings.sort_by_key(|w| w.id);
    if wings.is_empty() || synchronize_aircraft_service(world, host).is_err() {
        return;
    }
    // Preserve the actual finishing attacker. Combining every country's
    // damage into one ship total discards that identity before settlement.
    let mut outcomes = Vec::<(u16, u64, f32)>::new();
    let mut losses = BTreeMap::new();
    let mut completions = Vec::new();
    for wing in wings {
        let Some(zone) = wing.target_zone else {
            continue;
        };
        let assessment = air_mission_assessment(world, host, &wing);
        if assessment.blocked.is_some() || assessment.sorties == 0 {
            continue;
        }
        let Some(record) = world.air.wing_flights.iter().find(|r| r.wing == wing.id && r.last_day == Some(world.day)) else {
            continue;
        };
        if record.completion_day == Some(world.day) {
            continue;
        }
        let flights = assessment.sorties.min(record.sorties);
        let (ships, province) = ships_at_sea_in(world, host, CountryId(wing.owner), zone as usize);
        let Some(province) = province else {
            continue;
        };
        let mut targets = ships
            .into_iter()
            .filter_map(|(id, _)| {
                let ship = world.naval.runtime.ship(ShipId(id)).filter(|s| s.status == ShipStatus::Available && s.hp > 0.0)?;
                if ship.role == ShipRole::Submarine {
                    let fleet = world.naval.fleet_registry.fleets.iter().find(|f| world.naval.fleets.get(&f.id) == ship.fleet.as_ref())?;
                    let sea = fleet.target_zone?;
                    let hour = world.event_queue.script_military_hour.unwrap_or(world.day as u64 * 24);
                    if !naval_recon_targets(world, host, &BTreeSet::from([wing.owner]), sea, hour).contains(&ship.id) {
                        return None;
                    }
                }
                Some((id, ship_strike_profile(world, host, ship)))
            })
            .collect::<Vec<_>>();
        targets.sort_by_key(|t| t.0);
        let weight: f64 = targets.iter().map(|t| t.1.1).sum();
        if weight <= 0.0 {
            continue;
        }
        let fleet_aa: f64 = targets.iter().map(|t| t.1.0).sum();
        let src = SortieSource::new(world, host);
        let Ok(batches) =
            aircraft_sortie_batches(world, host, &world.air.air_service.aircraft_service, &src, &wing, flights, assessment.efficiency)
        else {
            continue;
        };
        let d = &world.st.defines;
        let mut completed = 0;
        for batch in batches {
            if !aircraft_batch_reaches(world, host, &wing, batch.model, province) {
                continue;
            }
            let attack = aircraft_batch_payload(world, host, &wing, batch.model, "naval_strike_attack")
                .max(d.carrier_battle.kamikaze_base_damage as f64);
            let targeting = aircraft_batch_payload(world, host, &wing, batch.model, "naval_strike_targetting")
                .max(d.carrier_battle.kamikaze_base_targeting as f64);
            let defence = aircraft_batch_property(world, host, &wing, batch.model, "air_defence").unwrap_or(0.0).max(0.1);
            let expected = batch.planes as f64
                * fleet_aa
                * d.ship_anti_air_to_amount as f64
                * d.ship_anti_air_chance as f64
                * d.carrier_battle.kamikaze_losses_mult as f64
                / (defence * d.air_plane_hp_per_defence as f64);
            let shot_down = aoww_types::cast::f64_to_u32(
                (expected
                    + air_combat::dither(
                        world.day ^ wing.id,
                        zone,
                        wing.owner,
                        u8::try_from(batch.model.unwrap_or(0) & 0xFF).unwrap_or(u8::MAX),
                    ))
                .floor()
                .clamp(0.0, batch.planes as f64),
            );
            let damage = batch.planes.saturating_sub(shot_down) as f64
                * (targeting / 10.0 * d.port_strike_targetting as f64).clamp(0.0, 1.0)
                * attack
                * d.port_strike_damage_to_str as f64
                * d.carrier_battle.kamikaze_damage_mult as f64
                * assessment.night_effect;
            for &(id, (aa, score)) in &targets {
                outcomes.push((
                    wing.owner,
                    id,
                    aoww_types::cast::f64_to_f32(damage * score / weight * (1.0 - ship_air_damage_reduction(world, aa, fleet_aa))),
                ));
            }
            // Once committed against a real target, all launched planes are lost:
            // intercepted by AA, striking it, or expended without a hit.
            *losses.entry((wing.owner, wing.id, batch.model)).or_default() += batch.planes;
            completed += batch.planes;
        }
        if completed > 0 {
            completions.push((wing.id, completed));
        }
    }
    // Award the completion while its pilots still exist; losses then remove
    // their experience through the usual physical pilot reconciliation.
    if losses.is_empty() {
        return;
    }
    let mut settled = world.clone();
    for &(wing, flown) in &completions {
        award_air_mission_completion(&mut settled, host, wing, flown as f64);
    }
    if !apply_physical_air_losses(&mut settled, host, &losses) {
        return;
    }
    if let Err(e) = settle_kamikaze_hull_outcomes(&mut settled, host, &outcomes) {
        host.log_diag(&format!("kamikaze hull outcomes refused: {e}"));
        return;
    }
    reconcile_carrier_air_wings(&mut settled, host);
    *world = settled;
}

pub fn settle_kamikaze_hull_outcomes(w: &mut World, host: &dyn NavalAirHost, outcomes: &[(u16, u64, f32)]) -> Result<(), String> {
    for &(actor, ship, damage) in outcomes {
        // Later waves still lose their committed planes after an earlier
        // wave sinks the target, but cannot sink or credit the hull twice.
        if w.naval.runtime.ship(ShipId(ship)).is_none_or(|s| s.status == ShipStatus::Sunk || s.hp <= 0.0) {
            continue;
        }
        settle_air_ship_damage(w, host, actor, ship, damage)?;
    }
    Ok(())
}
