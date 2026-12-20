use super::transfers::{prepare_aircraft_role, receive_service_production, synchronize_aircraft_service};
use super::{
    aircraft_active_service_stats_for, aircraft_combat_group_role, aircraft_sortie_batches, commit_aircraft_service_with_crew,
    equipment_role, ledger_source, service_role, service_source,
};
use crate::aces::ace_bonus;
use crate::air_operations::AirOwnerContacts;
use crate::air_training::{air_wing_combat_night_effect, air_wing_experience_bonus, daily_night_effect};
use crate::air_war_score::record_air_kill_score;
use crate::aircraft_designs::aircraft_batch_mission_supported;
use crate::carrier_aircraft::{carrier_air_wing_ship, is_carrier_air_wing};
use crate::carrier_platforms::carrier_model_allowed_on;
use crate::{AirWingType, CountryId, EquipmentType, NavalAirHost, air_combat};
use aoww_air_combat::{AirStats, GroupRole};
use aoww_air_service::{AircraftServiceLedger, ServiceModelSource, ServiceRole, SortieBatch};
use aoww_world::World;
use aoww_world::ledger::Asset;
use std::collections::{BTreeMap, BTreeSet};

pub fn full_aircraft_batch_properties_valid(w: &World, host: &dyn NavalAirHost) -> bool {
    w.air.air_service.aircraft_service.batch_properties_valid()
        && w.air.air_service.aircraft_service.snapshot().properties.iter().all(|p| {
            (p.owner as usize) < w.st.n_countries
                && p.sender.is_none_or(|s| (s as usize) < w.st.n_countries)
                && p.model.is_none_or(|m| host.equipment_design_any(w, m).and_then(|d| d.kind).and_then(equipment_role) == Some(p.role))
        })
}

pub fn aircraft_origins_valid(w: &World, host: &dyn NavalAirHost) -> bool {
    w.air.air_service.aircraft_service.snapshot().origins.iter().all(|e| {
        (e.owner as usize) < w.st.n_countries
            && (e.sender as usize) < w.st.n_countries
            && e.count > 0
            && host.equipment_design_any(w, e.model).is_some()
    })
}

pub fn model_air_combat_with_contacts(
    world: &mut World,
    host: &dyn NavalAirHost,
    contacts: &AirOwnerContacts,
) -> (BTreeSet<u16>, BTreeSet<u16>) {
    let zones: BTreeSet<_> = world
        .air
        .wings
        .iter()
        .filter(|w| {
            world.air.air_service.aircraft_service.wing_assignment(w.id).is_some_and(|a| !a.named.is_empty())
                || w.wing_type == AirWingType::Scout
        })
        .filter_map(|w| w.target_zone)
        .collect();
    if zones.is_empty() {
        return (zones, Default::default());
    }
    if let Err(e) = synchronize_aircraft_service(world, host) {
        host.diag(&format!("aircraft service combat refused: {e}"));
        return (zones, Default::default());
    }
    let src = service_source(world, host);
    let mut changes: Vec<(u16, u32, Option<u32>, u32)> = Vec::new();
    let mut mission_completion = BTreeMap::<u32, (f64, f64)>::new();
    let mut batch_completion = BTreeMap::<(u32, Option<u32>), f64>::new();
    let mut intel_contacts = Vec::new();
    let mut air_kills: Vec<(u16, f64, Vec<(u16, f64)>)> = Vec::new();
    let mut accepted = BTreeSet::new();
    let mut combat_defines = (*world.st.defines).clone();
    if crate::air_hour_runtime::air_hour_now(world).is_none() {
        combat_defines.air_damage_scale *= aoww_types::cast::f64_to_f32(daily_night_effect(combat_defines.air_attack_night_factor, 0.5));
    }
    // The zone loop only reads the World; its changes are applied after the loop.
    let mut night_cache = None;
    for &z in &zones {
        if !crate::air_hour_runtime::air_hour_zone_allowed(world, z) {
            continue;
        }
        let mut groups: BTreeMap<u16, (Vec<air_combat::ModelGroup>, Vec<(u32, Option<u32>)>)> = BTreeMap::new();
        let mut valid = true;
        for w in world.air.wings.iter().filter(|w| w.target_zone == Some(z)) {
            if crate::carrier_battle::carrier_internal_reserved(world, host, w.id)
                || !crate::air_hour_runtime::air_hour_wing_combat_allowed(world, w.id)
            {
                continue;
            }
            let Some(role) = aircraft_combat_group_role(world, host, w) else {
                continue;
            };
            let count = air_combat::sortie_planes(w.count, w.mission_efficiency);
            if count == 0 {
                continue;
            }
            let batches = if world.air.air_service.aircraft_service.wing_assignment(w.id).is_some() {
                match aircraft_sortie_batches(world, host, &world.air.air_service.aircraft_service, &src, w, count, w.mission_efficiency) {
                    Ok(b) => b,
                    Err(e) => {
                        host.diag(&format!("wing {} sortie refused: {e}", w.id));
                        valid = false;
                        break;
                    }
                }
            } else {
                let Some(r) = service_role(w.wing_type) else {
                    continue;
                };
                let Some(stats) = src.anonymous_stats(w.owner, r) else {
                    valid = false;
                    break;
                };
                vec![SortieBatch { model: None, role: r, planes: count, stats, attack_stated: true }]
            };
            let ace = ace_bonus(world, w.id, w.count);
            let experience = air_wing_experience_bonus(world, host, w.id);
            let baseline_night = if crate::air_hour_runtime::air_hour_now(world).is_some() {
                1.0
            } else {
                daily_night_effect(world.st.defines.air_attack_night_factor, 0.5)
            };
            let night = air_wing_combat_night_effect(world, host, w, &mut night_cache) / baseline_night.max(f64::MIN_POSITIVE);
            let (gs, refs) = groups.entry(w.owner).or_default();
            for b in batches {
                if !aircraft_batch_mission_supported(world, host, w, b.model) {
                    continue;
                }
                let stats = if let Some(id) = b.model {
                    match aircraft_active_service_stats_for(world, host, CountryId(w.owner), id, w.mission) {
                        Ok(stats) => stats,
                        Err(e) => {
                            host.diag(&format!("active aircraft mission stats refused: {e}"));
                            valid = false;
                            break;
                        }
                    }
                } else {
                    b.stats
                };
                gs.push(air_combat::ModelGroup {
                    role,
                    planes: b.planes,
                    stats: AirStats {
                        attack: aoww_types::cast::f64_to_f32(
                            stats.attack as f64 * ace.attack * (1.0 + experience.attack as f64).max(0.0) * night,
                        ),
                        defence: stats.defence,
                        agility: aoww_types::cast::f64_to_f32(
                            stats.agility as f64 * ace.agility * (1.0 + experience.agility as f64).max(0.0),
                        ),
                        speed: aoww_types::cast::f64_to_f32(stats.speed as f64 * ace.speed),
                    },
                });
                refs.push((w.id, b.model));
            }
        }
        if !valid {
            continue;
        }
        let sides: Vec<_> = groups.iter().map(|(&owner, (g, _))| air_combat::SideGroups { owner, groups: g.clone() }).collect();
        if sides.iter().enumerate().any(|(i, a)| {
            sides.get(i + 1..).is_some_and(|rest| {
                rest.iter().any(|b| {
                    contacts.allows(z, a.owner, b.owner)
                        && (a
                            .groups
                            .iter()
                            .chain(&b.groups)
                            .any(|g| g.planes > 0 && matches!(g.role, GroupRole::AirSuperiority | GroupRole::Interception)))
                })
            })
        }) {
            accepted.insert(z);
        }
        let detection: BTreeMap<_, _> =
            sides.iter().map(|s| (s.owner, crate::air_hour_runtime::air_hour_detection(world, host, CountryId(s.owner), z))).collect();
        for observer in &sides {
            for target in &sides {
                if !contacts.allows(z, observer.owner, target.owner)
                    || !observer
                        .groups
                        .iter()
                        .chain(&target.groups)
                        .any(|g| g.planes > 0 && matches!(g.role, GroupRole::AirSuperiority | GroupRole::Interception))
                    || detection.get(&observer.owner).copied().unwrap_or(0.0) <= 0.0
                        && detection.get(&target.owner).copied().unwrap_or(0.0) <= 0.0
                {
                    continue;
                }
                let planes = target.groups.iter().fold(0u32, |n, g| n.saturating_add(g.planes));
                if planes > 0 {
                    intel_contacts.push((observer.owner, target.owner, planes));
                }
            }
        }
        let completion = air_combat::mission_disruption(
            &sides,
            &combat_defines,
            false,
            |a, b| contacts.allows(z, a, b),
            |a, b| host.is_ally(world, CountryId(a), CountryId(b)),
            |owner| detection.get(&owner).copied().unwrap_or(0.0),
        );
        let settled = if let Some(hour) = crate::air_hour_runtime::air_hour_now(world) {
            air_combat::settle_groups_one_with_completion(
                z,
                hour,
                &sides,
                |a, b| contacts.allows(z, a, b),
                &combat_defines,
                |owner| detection.get(&owner).copied().unwrap_or(0.0),
                &completion,
                |a, b| contacts.reach(z, CountryId(a), b),
            )
        } else {
            air_combat::settle_groups_with_completion(
                z,
                world.day,
                &sides,
                |a, b| contacts.allows(z, a, b),
                &combat_defines,
                |owner| detection.get(&owner).copied().unwrap_or(0.0),
                &completion,
                |a, b| contacts.reach(z, CountryId(a), b),
            )
        };
        for side in &sides {
            host.trace_air_combat_settlement(world, CountryId(side.owner), &|| {
                format!(
                    "path=models day={} hour={:?} zone={z} owner={} sides={sides:?} detection={detection:?} completion={completion:?} settled={settled:?} mapping={groups:?} damage_scale={} damage_stats_mult={} hp_per_defence={} multiplane_cap={} escort_factor={} final_damage_planes={} final_damage_scale={} final_damage_planes_factor={} hours_delay={}",
                    world.day,
                    crate::air_hour_runtime::air_hour_now(world),
                    side.owner,
                    combat_defines.air_damage_scale,
                    combat_defines.air_damage_stats_mult,
                    combat_defines.air_plane_hp_per_defence,
                    combat_defines.air_multiplane_cap,
                    combat_defines.air_escort_factor,
                    combat_defines.air_combat_final_damage_planes,
                    combat_defines.air_combat_final_damage_scale,
                    combat_defines.air_combat_final_damage_planes_factor,
                    combat_defines.air_hours_delay_after_combat,
                )
            });
        }
        let firepower: Vec<(u16, f64)> =
            sides.iter().map(|s| (s.owner, s.groups.iter().map(|g| g.planes as f64 * g.stats.attack as f64).sum())).collect();
        for loss in settled {
            let role_ic = |role: GroupRole| {
                (match role {
                    GroupRole::AirSuperiority | GroupRole::Interception => EquipmentType::Fighter,
                    GroupRole::CloseAirSupport => EquipmentType::Cas,
                    GroupRole::Bomber => EquipmentType::Bomber,
                })
                .ic_cost()
            };
            let Some((side_groups, side_refs)) = groups.get(&loss.owner) else {
                continue;
            };
            let ic = side_refs
                .iter()
                .zip(side_groups)
                .zip(&loss.losses)
                .map(|(((_, model), g), &n)| {
                    n as f64
                        * model.and_then(|id| host.equipment_design_any(world, id)).map_or(role_ic(g.role), |d| d.effective_ic_cost())
                            as f64
                })
                .sum::<f64>()
                / 100.0;
            air_kills.push((loss.owner, ic, firepower.iter().copied().filter(|&(c, _)| contacts.allows(z, c, loss.owner)).collect()));
            for (i, ((wing, model), n)) in side_refs.iter().copied().zip(loss.losses).enumerate() {
                if let Some(&factor) = completion.get(&(loss.owner, i)) {
                    let survived = side_groups.get(i).map_or(0, |g| g.planes.saturating_sub(n)) as f64;
                    batch_completion.insert((wing, model), factor);
                    let row = mission_completion.entry(wing).or_default();
                    row.0 += survived;
                    row.1 += survived * factor;
                }
                if n > 0 {
                    changes.push((loss.owner, wing, model, n));
                }
            }
        }
    }
    let mut ledger = world.air.air_service.aircraft_service.clone();
    let mut by_wing: BTreeMap<(u16, u32), Vec<(Option<u32>, u32)>> = BTreeMap::new();
    for &(c, w, m, n) in &changes {
        if ledger.wing_assignment(w).is_some() {
            by_wing.entry((c, w)).or_default().push((m, n));
        }
    }
    for ((c, w), losses) in by_wing {
        if let Err(e) = ledger.apply_losses(c, w, &losses) {
            host.diag(&format!("model combat loss refused: {e}"));
            return (zones, Default::default());
        }
    }
    if let Err(e) = commit_aircraft_service_with_crew(world, host, ledger, false) {
        host.diag(&format!("model combat crew loss refused: {e}"));
        return (zones, Default::default());
    }
    for (c, id, _, n) in changes {
        if let Some(w) = world.air.wings.iter_mut().find(|w| w.id == id && w.owner == c) {
            w.count -= n;
            let c_idx = usize::from(c);
            let total = world.pools.count_mut(Asset::from(w.wing_type), c_idx);
            if let Some(total) = total {
                *total -= aoww_types::cast::to_i32(n);
            }
            if w.wing_type == AirWingType::StrategicBomber {
                host.record_air_combat_bomber_loss(world, CountryId(c), n);
            }
        }
    }
    world.air.hour_runtime.batch_mission_completion.extend(batch_completion);
    for (wing, (planes, completed)) in mission_completion {
        if planes > 0.0 {
            world.air.hour_runtime.mission_completion.insert(wing, (completed / planes).clamp(0.0, 1.0));
        }
    }
    for (observer, target, planes) in intel_contacts {
        host.record_air_combat_intel(world, observer, target, planes);
    }
    for (victim, ic, shooters) in air_kills {
        record_air_kill_score(world, host, victim, ic, &shooters);
    }
    (zones, accepted)
}

/// A mixed assignment may use each model's reserve plus this wing's current
/// batch; aircraft held by other wings never appear as available.
pub fn aircraft_model_batch_choices(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    wing: u32,
) -> Result<Vec<(Option<u32>, String, u32, u32)>, String> {
    let a = w.air.wings.iter().find(|a| a.owner == owner && a.id == wing).ok_or("unknown owned wing")?;
    let role = service_role(a.wing_type).ok_or("unsupported aircraft model batch role")?;
    let src = ledger_source(w, host);
    let mut ledger = w.air.air_service.aircraft_service.clone();
    prepare_aircraft_role(w, &mut ledger, owner.raw(), role, &src)?;
    let current = ledger.wing_assignment(wing).ok_or("wing has no aircraft")?;
    let mut rows = Vec::new();
    if !is_carrier_air_wing(w, wing) {
        let have = ledger.anonymous_stock(owner.raw(), role).saturating_add(current.anonymous);
        if have > 0 {
            rows.push((None, "ENGINE_AIR_BATCH_ANONYMOUS".into(), have, current.anonymous));
        }
    }
    for d in w.equipment.equipment_designs.iter().flatten() {
        if carrier_air_wing_ship(w, wing).is_some_and(|ship| !carrier_model_allowed_on(w, host, ship, d.id)) {
            continue;
        }
        if !src.resolve_model(d.id).is_ok_and(|m| m.is_some_and(|m| m.role == role)) {
            continue;
        }
        let held = current.batch_of(Some(d.id)).unwrap_or(0);
        let have = ledger.named_stock(owner.raw(), d.id).saturating_add(held);
        if have > 0 {
            rows.push((Some(d.id), d.name.clone(), have, held));
        }
    }
    rows.sort_by_key(|r| r.0);
    Ok(rows)
}

pub fn aircraft_model_choices(w: &World, host: &dyn NavalAirHost, owner: CountryId, wing: u32) -> Vec<(u32, String, u32)> {
    let Some(wing_row) = w.air.wings.iter().find(|wing_row| wing_row.owner == owner && wing_row.id == wing) else {
        return Vec::new();
    };
    let Some(r) = service_role(wing_row.wing_type) else {
        return Vec::new();
    };
    let src = ledger_source(w, host);
    w.equipment
        .equipment_designs
        .iter()
        .flatten()
        .filter_map(|d| {
            if carrier_air_wing_ship(w, wing).is_some_and(|ship| !carrier_model_allowed_on(w, host, ship, d.id)) {
                return None;
            }
            if !src.resolve_model(d.id).is_ok_and(|m| m.is_some_and(|m| m.role == r)) {
                return None;
            }
            let have = w.air.air_service.aircraft_service.named_stock(owner.raw(), d.id)
                + w.air.air_service.aircraft_service.wing_assignment(wing).and_then(|w| w.batch_of(Some(d.id))).unwrap_or(0);
            (have >= wing_row.count).then(|| (d.id, d.name.clone(), have))
        })
        .collect()
}

pub fn change_named_aircraft_stock(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    id: u32,
    kind: EquipmentType,
    amount: i64,
) -> Result<(), String> {
    let Some(role) = equipment_role(kind) else {
        return Err("unsupported named stock role".into());
    };
    let mut next = w.clone();
    let c = owner.index();
    if c >= next.st.n_countries {
        return Err("invalid aircraft stock owner".into());
    }
    let src = ledger_source(&next, host);
    src.resolve_model(id).map_err(|e| e.to_string())?.ok_or("unknown aircraft model")?;
    if amount >= 0 {
        let total = match role {
            ServiceRole::Fighter => next.pools.fighters.get_mut(c),
            ServiceRole::Cas => next.pools.cas.get_mut(c),
            ServiceRole::Bomber => next.pools.bombers.get_mut(c),
            ServiceRole::Scout => next.pools.scouts.get_mut(c),
            ServiceRole::Transport => next.pools.transports.get_mut(c),
        }
        .ok_or("invalid aircraft stock owner")?;
        let n = aoww_types::cast::to_u32(amount.min(i64::from(i32::MAX) - i64::from(*total)));
        *total += aoww_types::cast::to_i32(n);
        receive_service_production(&mut next, host, owner.raw(), kind, id, n)?;
    } else {
        let n = aoww_types::cast::to_u32(
            amount.saturating_abs().min(i64::from(next.air.air_service.aircraft_service.named_stock(owner.raw(), id))),
        );
        let mut snap = next.air.air_service.aircraft_service.snapshot();
        for e in &mut snap.stock {
            if e.owner == owner && e.model == Some(id) {
                e.count -= n;
            }
        }
        snap.stock.retain(|e| e.count > 0);
        snap.reconcile_origin_losses();
        next.air.air_service.aircraft_service = AircraftServiceLedger::restore(snap).map_err(|e| e.to_string())?;
        let total = match role {
            ServiceRole::Fighter => next.pools.fighters.get_mut(c),
            ServiceRole::Cas => next.pools.cas.get_mut(c),
            ServiceRole::Bomber => next.pools.bombers.get_mut(c),
            ServiceRole::Scout => next.pools.scouts.get_mut(c),
            ServiceRole::Transport => next.pools.transports.get_mut(c),
        }
        .ok_or("invalid aircraft stock owner")?;
        *total -= aoww_types::cast::to_i32(n);
    }
    next.air.air_service.aircraft_service.check_invariants(&ledger_source(&next, host))?;
    *w = next;
    Ok(())
}
