use super::{
    BTreeMap, BTreeSet, BattleRules, Bin, CombatShip, CountryId, FleetId, ForceCounts, NavalAirHost, NavalEngagement, NavalForce,
    NavalLiveStatsIndex, NavalMission, NavalTransferError, ResolvedDesign, ShipId, ShipInstance, ShipRole, ShipRuntime, ShipStatus,
    SinkRequest, World, advance_naval_navigation_checked, advance_naval_refit_voyages, advance_naval_repair_returns,
    advance_naval_transfer_voyages, air_hour_runtime, apply_naval_organisation_damage, apply_naval_weather, begin_naval_chases,
    create_named_fleet_in_place, group_into_sides, named_counts, naval_country_modifiers_with_index, naval_order_zone, naval_recon_targets,
    naval_refit_transit_fleet, naval_repair_transit_zone, naval_retreat_hour, naval_search_access, naval_search_runtime,
    naval_search_submarine_visible, naval_ship_can_join_combat, naval_ship_escaped_battle, naval_ship_experience_gain,
    naval_weather_modifiers, naval_zone_is_night, prepare_naval_mission_experience, prune_naval_refit_voyages, prune_naval_repair_returns,
    prune_naval_transfer_voyages, reconcile_naval_mine_runtime, reconcile_naval_organization, record_sunk_ship_scores,
    settle_naval_ship_experience, settle_naval_supported_report, side_engagement_will, synchronize_naval_counts,
    transfer_named_ships_in_place,
};
use rayon::prelude::*;

pub fn process_named_naval_hours(
    w: &mut World,
    host: &dyn NavalAirHost,
    first_hour: u32,
    hours: u32,
    fuel_ratio: Option<&mut dyn FnMut(&World, u64) -> Option<u16>>,
) -> BTreeSet<u16> {
    process_named_naval_hours_checked(w, host, first_hour, hours, fuel_ratio).0
}

pub(super) fn process_named_naval_hours_checked<'f>(
    world: &mut World,
    host: &dyn NavalAirHost,
    first_hour: u32,
    hours: u32,
    mut fuel_ratio: Option<&mut (dyn FnMut(&World, u64) -> Option<u16> + 'f)>,
) -> (BTreeSet<u16>, bool) {
    if hours != 1 {
        let mut done = BTreeSet::new();
        let mut mutated = false;
        for offset in 0..hours {
            let (d, m) = process_named_naval_hour_checked(world, host, first_hour.saturating_add(offset), fuel_ratio.as_deref_mut());
            done.extend(d);
            mutated |= m;
        }
        return (done, mutated);
    }
    process_named_naval_hour_checked(world, host, first_hour, fuel_ratio)
}

#[derive(Default)]
struct NavalZones {
    zones: BTreeMap<u16, Vec<CombatShip>>,
    mixed: BTreeSet<u16>,
    had_any_zone_ship: bool,
}

fn hostile_pair(world: &World, owners: &[u16]) -> bool {
    let alive = |c: u16| world.alive.get(c as usize) == Some(&true);
    owners
        .iter()
        .enumerate()
        .any(|(i, &a)| alive(a) && owners.get(i + 1..).unwrap_or_default().iter().any(|&b| alive(b) && world.wars.at_war(a, b)))
}

// No live index or fuel ratio survives the immutable pre-combat span.
fn assemble_naval_zones<'f>(
    world: &World,
    host: &dyn NavalAirHost,
    first_hour: u32,
    mut fuel_ratio: Option<&mut (dyn FnMut(&World, u64) -> Option<u16> + 'f)>,
) -> NavalZones {
    let mut zones = BTreeMap::<u16, Vec<CombatShip>>::new();
    let mut mixed = BTreeSet::new();
    let _assembly = host.hot_profile_named("nav ops named combat assembly");
    let mut active_fleets: std::collections::HashMap<u64, u16> = std::collections::HashMap::new();
    let mut zone_owners: std::collections::HashMap<u16, Vec<u16>> = std::collections::HashMap::new();
    let has_transits = !world.naval.repair_returns.is_empty() || !world.naval.transfer_voyages.is_empty();
    let prune = !has_transits && world.naval.refit_voyages.is_empty() && world.logistics.repair_ship_fuel.is_empty();
    for f in world.naval.fleet_registry.fleets.iter().filter(|f| f.mission != NavalMission::Hold || naval_refit_transit_fleet(world, f.id))
    {
        let Some(z) = naval_order_zone(world, f) else { continue };
        let Some(&id) = world.naval.fleets.get(&f.id) else {
            if f.capitals + f.screens + f.submarines > 0 {
                mixed.insert(z);
            }
            continue;
        };
        if f.mission_efficiency == 0 {
            continue;
        }
        active_fleets.insert(id.0, z);
        if prune {
            let owners = zone_owners.entry(z).or_default();
            if !owners.contains(&f.owner) {
                owners.push(f.owner);
            }
        }
    }
    // Only ordinary fleets have complete owner information before the
    // ship scan. Retain all rows when cleanup or independent voyages matter.
    if prune {
        zone_owners.retain(|z, owners| !mixed.contains(z) && hostile_pair(world, owners));
        active_fleets.retain(|_, z| zone_owners.contains_key(z));
    }
    let mut zone_ships: BTreeMap<u16, Vec<&ShipInstance>> = BTreeMap::new();
    if !active_fleets.is_empty() || has_transits {
        let chasing = crate::naval_condition::chase_members(world);
        let has_spent =
            world.naval.condition_runtime.spent_hour == Some(first_hour) && !world.naval.condition_runtime.spent_ships.is_empty();
        for ship in world.naval.runtime.active_ships() {
            if ship.status != ShipStatus::Available {
                continue;
            }
            let z = if let Some(fleet_id) = ship.fleet {
                let Some(&z) = active_fleets.get(&fleet_id.0) else {
                    continue;
                };
                z
            } else {
                if !has_transits {
                    continue;
                }
                let Some(z) = naval_repair_transit_zone(world, ship.id.0) else {
                    continue;
                };
                z
            };
            if (!chasing.is_empty() && chasing.contains(&ship.id.0))
                || (has_spent && world.naval.condition_runtime.spent_ships.binary_search(&ship.id.0).is_ok())
            {
                continue;
            }
            zone_ships.entry(z).or_default().push(ship);
        }
    }
    let had_any_zone_ship = !zone_ships.is_empty();
    let mut candidate_zones: Vec<(u16, Vec<&ShipInstance>)> = Vec::new();
    let mut scratch_owners: Vec<u16> = Vec::new();
    for (z, ships) in zone_ships {
        if mixed.contains(&z) {
            continue;
        }
        let Some((first_ship, rest_ships)) = ships.split_first() else {
            continue;
        };
        let first_owner = first_ship.owner;
        if rest_ships.iter().all(|s| s.owner == first_owner) {
            continue;
        }
        scratch_owners.clear();
        for &s in &ships {
            if !scratch_owners.contains(&s.owner) {
                scratch_owners.push(s.owner);
            }
        }
        if hostile_pair(world, &scratch_owners) {
            candidate_zones.push((z, ships));
        }
    }
    if !candidate_zones.is_empty() {
        let weather = naval_weather_modifiers(world);
        let workers = rayon::current_num_threads().min(8);
        let ships_total: usize = candidate_zones.iter().map(|(_, ships)| ships.len()).sum();
        if fuel_ratio.is_none()
            && workers > 1
            && (aoww_types::parallel::NAVAL_ZONE_ZONES.open(candidate_zones.len())
                || aoww_types::parallel::NAVAL_ZONE_SHIPS.open(ships_total))
            && host.independent_modifier_reads()
            && !host.cache_mode_bypassed()
        {
            let mut design_keys: Vec<(u16, &str, Option<(&str, &str)>, &ShipInstance)> = Vec::new();
            let mut seen_keys = std::collections::HashSet::new();
            for (_, ships) in &candidate_zones {
                for &ship in ships {
                    let key = (ship.owner, ship.hull.as_str(), ship.variant.as_ref().map(|v| (v.0.as_str(), v.1.as_str())));
                    if seen_keys.insert(key) {
                        design_keys.push((key.0, key.1, key.2, ship));
                    }
                }
            }
            let design_cache: std::collections::HashMap<(u16, &str, Option<(&str, &str)>), Result<std::sync::Arc<ResolvedDesign>, String>> =
                design_keys
                    .into_par_iter()
                    .with_min_len(8)
                    .map(|(owner, hull, variant, ship)| {
                        ((owner, hull, variant), crate::naval_construction::designs::shared_service_design(world, ship))
                    })
                    .collect();
            // A crowded zone can dominate the hour. Keep slices contiguous and
            // collect in zone/member order, including diagnostics on failed designs.
            let size = ships_total.div_ceil(workers * 2).max(24);
            let work: Vec<_> = candidate_zones.iter().flat_map(|(z, ships)| ships.chunks(size).map(move |batch| (*z, batch))).collect();
            let assembled: Vec<(u16, Vec<CombatShip>, Vec<String>)> = work
                .into_par_iter()
                .with_min_len(if ships_total >= 96 { 1 } else { 2 })
                .map_init(
                    || (NavalLiveStatsIndex::new(world), crate::repair_ship_fuel::NavalFuelRatioMemo::new(host)),
                    |(zone_live_index, fuel), (z, ships)| {
                        let engagement_started = world.naval.engagements.get(&z).map(|e| e.started_hour);
                        let mut zone_list = Vec::with_capacity(ships.len());
                        let mut errors = Vec::new();
                        for &ship in ships {
                            let design_key = (ship.owner, ship.hull.as_str(), ship.variant.as_ref().map(|v| (v.0.as_str(), v.1.as_str())));
                            match design_cache.get(&design_key) {
                                Some(Ok(design)) => {
                                    let mut s = CombatShip::from_shared_design(ship, &world.st.naval_catalog, design);
                                    if let Some(snapshot) = world.naval.equipment_snapshots.get(&s.id.0) {
                                        s.stats.apply_equipment_bonus(&snapshot.combined_bonus());
                                    }
                                    naval_country_modifiers_with_index(world, host, zone_live_index, ship, &mut s, |_| {
                                        fuel.ship_with_design(world, host, ship, design)
                                    });
                                    if let Some(&effects) = weather.get(z as usize) {
                                        apply_naval_weather(&mut s, effects);
                                    }
                                    if engagement_started.is_none_or(|started| !naval_ship_escaped_battle(world, s.id.0, z, started)) {
                                        zone_list.push(s);
                                    }
                                }
                                Some(Err(e)) => errors.push(e.clone()),
                                None => {}
                            }
                        }
                        (z, zone_list, errors)
                    },
                )
                .collect();
            for (z, zone_list, errors) in assembled {
                for e in errors {
                    host.diag(&format!("naval combat ship refused: {e}"));
                    mixed.insert(z);
                }
                if mixed.contains(&z) {
                    zones.remove(&z);
                } else if !zone_list.is_empty() {
                    if let Some(existing) = zones.get_mut(&z) {
                        existing.extend(zone_list);
                    } else {
                        zones.insert(z, zone_list);
                    }
                }
            }
        } else {
            let mut live_index = NavalLiveStatsIndex::new(world);
            let mut fuel = crate::repair_ship_fuel::NavalFuelRatioMemo::new(host);
            let mut design_cache: std::collections::HashMap<
                (u16, &str, Option<(&str, &str)>),
                Result<std::sync::Arc<ResolvedDesign>, String>,
            > = std::collections::HashMap::new();
            for (z, ships) in candidate_zones {
                let engagement_started = world.naval.engagements.get(&z).map(|e| e.started_hour);
                for ship in ships {
                    let design_key = (ship.owner, ship.hull.as_str(), ship.variant.as_ref().map(|v| (v.0.as_str(), v.1.as_str())));
                    let design_res = design_cache
                        .entry(design_key)
                        .or_insert_with(|| crate::naval_construction::designs::shared_service_design(world, ship));
                    match design_res {
                        Ok(design) => {
                            let mut s = CombatShip::from_shared_design(ship, &world.st.naval_catalog, design);
                            if let Some(snapshot) = world.naval.equipment_snapshots.get(&s.id.0) {
                                s.stats.apply_equipment_bonus(&snapshot.combined_bonus());
                            }
                            naval_country_modifiers_with_index(world, host, &mut live_index, ship, &mut s, |id| {
                                fuel_ratio.as_deref_mut().map_or_else(|| fuel.ship_with_design(world, host, ship, design), |f| f(world, id))
                            });
                            if let Some(&effects) = weather.get(z as usize) {
                                apply_naval_weather(&mut s, effects);
                            }
                            if engagement_started.is_none_or(|started| !naval_ship_escaped_battle(world, s.id.0, z, started)) {
                                zones.entry(z).or_default().push(s);
                            }
                        }
                        Err(e) => {
                            host.diag(&format!("naval combat ship refused: {e}"));
                            mixed.insert(z);
                        }
                    }
                }
            }
        }
    }

    NavalZones { zones, mixed, had_any_zone_ship }
}

fn process_named_naval_hour_checked<'f>(
    world: &mut World,
    host: &dyn NavalAirHost,
    first_hour: u32,
    fuel_ratio: Option<&mut (dyn FnMut(&World, u64) -> Option<u16> + 'f)>,
) -> (BTreeSet<u16>, bool) {
    let fuel_prepared = world.logistics.unit_fuel_last_hour.is_none_or(|old| old < first_hour as u64);
    host.prepare_navy_fuel_buffers(world, first_hour as u64);
    let nav_changed = advance_naval_navigation_checked(world, host, first_hour as u64);
    let voyages_existed =
        !world.naval.refit_voyages.is_empty() || !world.naval.repair_returns.is_empty() || !world.naval.transfer_voyages.is_empty();
    // These run even with nothing in flight: each one also settles port captures, prunes stale
    // policies, or (the transfer advance) re-synchronises the fleet counts and the search contacts.
    advance_naval_refit_voyages(world, host, first_hour as u64);
    advance_naval_repair_returns(world, host, first_hour);
    advance_naval_transfer_voyages(world, host, first_hour as u64);
    let mastery_new = world.naval.mastery_last_hour.is_none_or(|last| last < first_hour);
    // A superset of the fleets prepare_naval_unit_mastery can credit: it gates on
    // the data-driven mission factor, not on a mission kind assumed to be zero.
    let has_mastery_fleet = mastery_new
        && world.naval.fleet_registry.fleets.iter().any(|f| {
            f.mission_efficiency > 0
                && f.target_zone.is_some()
                && host.naval_mission_mastery_factor(world, f.mission) > 0.0
                && world.naval.fleets.contains_key(&f.id)
        });
    // These read the same pre-combat state. Keep the host's opaque mastery
    // result on this thread and settle the ordered gains after all battles.
    let snapshot = &*world;
    let mastery = || {
        let _profile = host.hot_profile_named("nav ops mission mastery prep");
        if has_mastery_fleet { host.prepare_active_naval_mission_mastery(snapshot, 1) } else { None }
    };
    let experience = || {
        let _profile = host.hot_profile_named("nav ops mission xp prep");
        if mastery_new { prepare_naval_mission_experience(snapshot, host) } else { Vec::new() }
    };
    let (mission_mastery, mission_experience, NavalZones { zones, mixed, had_any_zone_ship }) = if has_mastery_fleet
        && aoww_types::parallel::NAVAL_MASTERY_FLEETS.open(snapshot.naval.fleet_registry.fleets.len())
        && rayon::current_num_threads() > 1
        && fuel_ratio.is_none()
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed()
    {
        let mut gains = Vec::new();
        let mut assembled = NavalZones::default();
        let (prepared, join) = rayon::in_place_scope(|scope| {
            scope.spawn(|_| gains = experience());
            scope.spawn(|_| assembled = assemble_naval_zones(snapshot, host, first_hour, None));
            (mastery(), host.hot_profile_named("nav ops join assembly"))
        });
        drop(join);
        (prepared, gains, assembled)
    } else {
        (mastery(), experience(), assemble_naval_zones(snapshot, host, first_hour, fuel_ratio))
    };
    let mut mastery_prepared = mission_mastery.is_some();
    let mut combat_experience = BTreeSet::new();
    let mut combat_mastery_zones = BTreeSet::new();
    if zones.is_empty() {
        let had_engagements = !world.naval.engagements.is_empty();
        world.naval.engagements.clear();
        if let Some(mission_mastery) = mission_mastery {
            host.settle_prepared_branch_unit_mastery(world, mission_mastery, None, &BTreeSet::new());
        }
        settle_naval_ship_experience(world, &mission_experience, &combat_experience);
        if mastery_prepared || !mission_experience.is_empty() {
            world.naval.mastery_last_hour = Some(first_hour);
        }
        if had_any_zone_ship {
            prune_naval_repair_returns(world);
            prune_naval_transfer_voyages(world);
            prune_naval_refit_voyages(world);
            crate::repair_ship_fuel::reconcile_repair_ship_fuel(world, host);
        }
        return (BTreeSet::new(), fuel_prepared || nav_changed || voyages_existed || had_engagements);
    }
    world.naval.engagements.retain(|zone, _| zones.contains_key(zone) && !mixed.contains(zone));
    let mut before: Option<Vec<ForceCounts>> = None;
    let mut done = BTreeSet::new();
    for (z, mut ships) in zones {
        if mixed.contains(&z) {
            continue;
        }
        ships.sort_by_key(|s| (s.owner, s.id));
        let sides_vec = group_into_sides(ships, |a, b| {
            world.alive.get(a as usize).copied().unwrap_or(false)
                && world.alive.get(b as usize).copied().unwrap_or(false)
                && world.wars.at_war(a, b)
        });
        let Ok(mut sides) = <[Vec<_>; 2]>::try_from(sides_vec) else {
            world.naval.engagements.remove(&z);
            continue;
        };
        let owners = sides.each_ref().map(|side| side.iter().map(|s| s.owner).collect::<BTreeSet<_>>());
        if !owners[0].iter().all(|&a| owners[1].iter().all(|&b| world.wars.at_war(a, b))) {
            world.naval.engagements.remove(&z);
            continue;
        }
        // Coalition order is not a battle identity. A newly arriving ally
        // with a lower country index can become the greedy grouping seed
        // of the old second side. Keep the existing side-owned weapon and
        // positioning clocks only when its living membership proves that
        // the current coalitions are exactly the reverse orientation.
        if world
            .naval
            .engagements
            .get(&z)
            .is_some_and(|e| !e.continues([&sides[0], &sides[1]], first_hour) && e.continues([&sides[1], &sides[0]], first_hour))
        {
            sides.reverse();
        }
        // Task-force readiness depends only on World, which nothing mutates
        // between here and the initiation check below: memoise it per fleet.
        let mut join_ready = std::collections::BTreeMap::new();
        // Readiness blocks new reinforcements, not ships already defending
        // in this engagement. A fresh enemy contact may still attack a
        // damaged task force; readiness only prevents it initiating.
        if let Some(existing) = world.naval.engagements.get(&z).filter(|e| e.continues([&sides[0], &sides[1]], first_hour)) {
            for side in &mut sides {
                side.retain(|ship| {
                    existing.participants.iter().any(|p| p.contains(&ship.id.0))
                        || naval_ship_can_join_combat(world, host, ship.id, &mut join_ready)
                });
            }
            if sides.iter().any(Vec::is_empty) {
                world.naval.engagements.remove(&z);
                continue;
            }
        }
        // A new battle needs a side that both finds the enemy and is
        // willing to fight it (docs/navy.md#naval-engagement).
        if !world.naval.engagements.get(&z).is_some_and(|e| e.continues([&sides[0], &sides[1]], first_hour)) {
            let [ready0, ready1] = [0, 1].map(|side| {
                let s = if side == 0 { &sides[0] } else { &sides[1] };
                s.iter()
                    .filter(|ship| {
                        naval_ship_can_join_combat(world, host, ship.id, &mut join_ready)
                            && !world.naval.refit_voyages.contains_key(&ship.id.0)
                    })
                    .cloned()
                    .collect::<Vec<_>>()
            });
            let mut fleet_allowed_cache: std::collections::HashMap<(u16, FleetId), bool> = std::collections::HashMap::new();
            let search_rules = naval_search_runtime::search_rules_from_defines(&world.st.defines);
            let mut can_initiate = |ready_side: &[CombatShip], other_side: &[CombatShip]| {
                // Ineligible allies cannot lend strength or aggression to
                // the initiating force, but every enemy may defend itself.
                if !side_engagement_will(world, host, ready_side, z, first_hour as u64).0 {
                    return false;
                }
                let mut observer_owners: Vec<u16> = ready_side.iter().map(|observer| observer.owner).collect();
                observer_owners.sort_unstable();
                observer_owners.dedup();
                observer_owners.into_iter().any(|owner| {
                    other_side.iter().any(|target| {
                        let Some(ship_inst) = world.naval.runtime.ship(target.id) else {
                            return false;
                        };
                        let access_ok = match ship_inst.fleet {
                            Some(fleet_id) => *fleet_allowed_cache.entry((owner, fleet_id)).or_insert_with(|| {
                                let Some((&reg_id, _)) = world.naval.fleets.iter().find(|(_, id)| **id == fleet_id) else {
                                    return false;
                                };
                                naval_search_access(
                                    world,
                                    host,
                                    owner,
                                    naval_search_runtime::SearchTarget::SurfaceFleet(reg_id),
                                    first_hour as u64,
                                    naval_search_runtime::SearchAccess::NewNavalBattle,
                                    &search_rules,
                                )
                            }),
                            None => {
                                let search_target = if ship_inst.role == ShipRole::Submarine {
                                    naval_search_runtime::SearchTarget::Submarine(target.id.0)
                                } else {
                                    naval_search_runtime::SearchTarget::SurfaceShip(target.id.0)
                                };
                                naval_search_access(
                                    world,
                                    host,
                                    owner,
                                    search_target,
                                    first_hour as u64,
                                    naval_search_runtime::SearchAccess::NewNavalBattle,
                                    &search_rules,
                                )
                            }
                        };
                        access_ok
                            && (ship_inst.role != ShipRole::Submarine
                                || naval_search_submarine_visible(world, host, owner, target.id.0, first_hour as u64, &search_rules))
                    })
                })
            };
            let init0 = can_initiate(&ready0, &sides[1]);
            let init1 = can_initiate(&ready1, &sides[0]);
            if !init0 && !init1 {
                continue;
            }
            // A ready task force cannot pull unready allies into its
            // attack. An opposing initiator can still attack them.
            if !init1 {
                sides[0] = ready0;
            }
            if !init0 {
                sides[1] = ready1;
            }
        }
        if before.is_none() {
            before = Some(named_counts(world));
        }
        let mut engagement = world
            .naval
            .engagements
            .remove(&z)
            .filter(|e| e.continues([&sides[0], &sides[1]], first_hour))
            .unwrap_or_else(|| NavalEngagement::new(z, first_hour, [&sides[0], &sides[1]]));
        for offset in 0..1u32 {
            if sides.iter().any(|side| side.iter().all(|s| s.hp <= 0.0)) {
                break;
            }
            let prepared = if mastery_new {
                let exposure: Vec<_> = sides.iter().flatten().filter(|ship| ship.hp > 0.0).map(|ship| (ship.id.0, 1, true)).collect();
                host.prepare_naval_unit_mastery(world, &exposure, false)
            } else {
                None
            };
            mastery_prepared |= prepared.is_some();
            let hour = first_hour.saturating_add(offset);
            let engagement_step_profile = host.hot_profile_named("nav ops recon engagement step");
            let observations = [&sides[0], &sides[1]]
                .map(|side| naval_recon_targets(world, host, &side.iter().map(|s| s.owner).collect(), z, hour as u64));
            let Some(mut report) = engagement.step_with_observations(
                hour,
                [&sides[0], &sides[1]],
                &world.st.defines,
                &BattleRules { night: naval_zone_is_night(world, z, hour), ..BattleRules::from_defines(&world.st.defines) },
                1,
                [&observations[0], &observations[1]],
            ) else {
                continue;
            };
            drop(engagement_step_profile);
            let engagement_settlement_profile = host.hot_profile_named("nav ops engagement settlement");
            let fuel_ships = sides.iter().flatten().filter(|s| s.hp > 0.0).map(|s| s.id.0).collect::<Vec<_>>();
            host.settle_naval_ship_fuel_event(world, &fuel_ships, hour as u64, true);
            // Freeze the gun phase's effects before its losses change the sides.
            let positioning = engagement.positioning([&sides[0], &sides[1]], &world.st.defines);
            let experience: Vec<_> = if mastery_new {
                sides
                    .iter()
                    .flatten()
                    .filter_map(|s| {
                        let ship = world.naval.runtime.ship(s.id).filter(|ship| ship.status == ShipStatus::Available && ship.hp > 0.0)?;
                        let rules = world.st.defines.navy_ship_experience;
                        let base =
                            rules.combat_hour as f64 * if s.is_carrier { rules.combat_carrier } else { rules.combat_non_carrier } as f64;
                        Some(naval_ship_experience_gain(
                            world.st.defines.navy_ship_experience,
                            &world.countries.country_mods,
                            ship,
                            base,
                            1.0,
                        ))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let intel_detected = engagement.detected_submarines(hour, [&sides[0], &sides[1]], [&observations[0], &observations[1]]);
            let intel_contacts =
                aoww_navy::naval_ships::collect_combat_intel_contacts([&sides[0], &sides[1]], [&intel_detected[0], &intel_detected[1]]);
            match settle_naval_supported_report(world, host, &mut report, hour as u64) {
                Ok(recovered) => {
                    let organisation: Vec<_> =
                        report.sides.iter().flat_map(|side| side.ships.iter().map(|ship| (ship.id.0, ship.damage_taken))).collect();
                    apply_naval_organisation_damage(world, host, &organisation, hour as u64, false);
                    for (observer, target, [subs, screens, capitals]) in intel_contacts {
                        host.record_naval_combat_intel(world, observer, target, subs, screens, capitals, 0, 0, 0, 0);
                    }
                    settle_naval_ship_experience(world, &experience, &BTreeSet::new());
                    combat_experience.extend(experience.iter().map(|g| g.ship));
                    combat_mastery_zones.insert(z);
                    record_sunk_ship_scores(world, host, &report, [&sides[0][..], &sides[1][..]]);
                    if let Some(prepared) = prepared {
                        host.settle_prepared_branch_unit_mastery(world, prepared, Some(&BTreeSet::from([z])), &BTreeSet::new());
                    }
                    for (side, outcome) in sides.iter_mut().zip(&report.sides) {
                        if side.len() == outcome.ships.len() && side.iter().zip(&outcome.ships).all(|(s, r)| s.id == r.id) {
                            for (ship, after) in side.iter_mut().zip(&outcome.ships) {
                                ship.hp = after.hp_after;
                            }
                        } else {
                            // Reports may omit a participant or use a different order.
                            let mut hp = std::collections::HashMap::with_capacity(outcome.ships.len());
                            for after in &outcome.ships {
                                hp.entry(after.id.0).or_insert(after.hp_after);
                            }
                            for ship in side {
                                if let Some(&after) = hp.get(&ship.id.0) {
                                    ship.hp = after;
                                }
                            }
                        }
                    }
                    world.naval.battles.push(report);
                    let detected = engagement.detected_submarines(hour, [&sides[0], &sides[1]], [&observations[0], &observations[1]]);
                    let carriers: BTreeSet<_> = sides.iter().flatten().filter(|s| s.is_carrier).map(|s| s.id.0).collect();
                    if !carriers.is_empty()
                        && world.air.wings.iter().any(|w| {
                            w.count > 0
                                && crate::carrier_aircraft::carrier_air_wing_ship(world, w.id).is_some_and(|id| carriers.contains(&id))
                        })
                    {
                        world.air.hour_runtime.carrier_attacks.push(air_hour_runtime::PendingCarrierAir {
                            zone: z,
                            hour: hour as u64,
                            start: engagement.started_hour as u64,
                            sides: [sides[0].clone(), sides[1].clone()],
                            detected: detected.clone(),
                            positioning,
                        });
                    }
                    for side in &mut sides {
                        side.retain(|ship| !recovered.contains(&ship.id));
                    }
                    let escaped = naval_retreat_hour(world, host, hour, z, engagement.started_hour, &sides, [&detected[0], &detected[1]]);
                    if !escaped.is_empty() {
                        let departing = begin_naval_chases(world, host, hour, &escaped, &sides, &mut engagement);
                        for side in &mut sides {
                            side.retain(|ship| !departing.contains(&ship.id));
                        }
                    }
                }
                Err(e) => {
                    host.diag(&format!("naval combat outcomes refused: {e:?}"));
                    break;
                }
            }
            drop(engagement_settlement_profile);
        }
        done.insert(z);
        if sides.iter().all(|side| side.iter().any(|s| s.hp > 0.0)) {
            world.naval.engagements.insert(z, engagement);
        }
    }
    if let Some(mission_mastery) = mission_mastery {
        host.settle_prepared_branch_unit_mastery(world, mission_mastery, None, &combat_mastery_zones);
    }
    settle_naval_ship_experience(world, &mission_experience, &combat_experience);
    if mastery_prepared || !mission_experience.is_empty() || !combat_experience.is_empty() {
        world.naval.mastery_last_hour = Some(first_hour);
    }
    if let Some(before) = before {
        synchronize_naval_counts(world, host, &before);
    }
    prune_naval_repair_returns(world);
    prune_naval_transfer_voyages(world);
    prune_naval_refit_voyages(world);
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(world, host);
    (done, true)
}

/// Actual start/last hours, submarine clocks and fractional weapon work.
pub fn state_naval_engagements(w: &mut World, b: &mut Bin) {
    let mut saved: Vec<NavalEngagement> = if b.writing() { w.naval.engagements.values().cloned().collect() } else { Vec::new() };
    b.vec(&mut saved);
    if b.is_err() {
        return;
    }
    let max_joining_work = w.st.defines.naval_position.joining_work(u32::MAX, 0, 0);
    let mut checked = BTreeMap::new();
    for state in saved {
        let valid = aoww_navy::naval_ships::validate_naval_engagement(&state, w.st.num_sea_zones, max_joining_work, |id| {
            w.naval.runtime.ship(ShipId(id)).is_some()
        });
        if !valid || checked.insert(state.zone, state).is_some() {
            b.fail("invalid or duplicate hourly naval engagement");
            return;
        }
    }
    if !b.writing() {
        w.naval.engagements = checked;
    }
}

/// Convert old aggregate damage to stable ship identities once, before the aggregate decrements.
pub fn sink_named_fleet_ships(w: &mut World, id: FleetId, lost: NavalForce) {
    let mut limits = [lost.capitals, lost.screens, lost.submarines];
    let mut requests = Vec::new();
    for s in w.naval.runtime.active_ships().filter(|s| s.fleet == Some(id)) {
        let i = match s.role {
            ShipRole::Capital => 0,
            ShipRole::Screen => 1,
            ShipRole::Submarine => 2,
            _ => continue,
        };
        if let Some(limit) = limits.get_mut(i)
            && *limit > 0
        {
            *limit -= 1;
            requests.push(SinkRequest { ship: s.id, by: None });
        }
    }
    if !requests.is_empty() {
        let _ = w.naval.runtime.mark_sunk(&requests, w.day);
    }
}

pub fn state_naval_ships(w: &mut World, _host: &dyn NavalAirHost, b: &mut Bin) {
    let mut bytes = if b.writing() { w.naval.runtime.snapshot().bytes } else { Vec::new() };
    b.vec(&mut bytes);
    let mut mappings: Vec<(u32, FleetId)> = if b.writing() { w.naval.fleets.iter().map(|(&k, &v)| (k, v)).collect() } else { Vec::new() };
    b.vec(&mut mappings);
    if !b.writing() && !b.is_err() {
        let n = mappings.len();
        w.naval.fleets = mappings.into_iter().collect();
        if w.naval.fleets.len() != n {
            b.fail("duplicate named fleet mapping");
        }
    }
    if b.is_err() {
        return;
    }
    let checked = ShipRuntime::restore(&bytes).map_err(|e| format!("{e:?}")).and_then(|rt| {
        if rt.ships().any(|s| {
            s.owner as usize >= w.st.n_countries
                || s.home_port.is_some_and(|p| p as usize >= w.controller.len())
                || s.sunk_day.is_some_and(|day| day > w.day)
        }) {
            return Err("invalid ship owner or port".into());
        }
        for s in rt.ships() {
            crate::naval_construction::designs::resolve_naval_service_design(w, s).map_err(|e| e.to_string())?;
        }
        let mut ids = BTreeSet::new();
        for (engine, id) in &w.naval.fleets {
            let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == *engine).ok_or("named engine fleet missing")?;
            let r = rt.fleet(*id).ok_or("named fleet missing")?;
            if r.owner != f.owner || r.base_prov != Some(f.base_prov) || !ids.insert(*id) {
                return Err("named fleet owner or mapping mismatch".into());
            }
            let n = rt.fleet_counts(*id).ok_or("named fleet counts missing")?;
            if (n.capitals, n.screens, n.submarines) != (f.capitals, f.screens, f.submarines) {
                return Err("named fleet count mismatch".into());
            }
        }
        for c in 0..w.st.n_countries {
            let n = rt.country_counts(aoww_types::cast::to_u16(c));
            if n.capitals + n.screens > aoww_types::cast::to_u32(w.pools.ships.get(c).copied().unwrap_or(0).max(0))
                || n.submarines > aoww_types::cast::to_u32(w.pools.submarines.get(c).copied().unwrap_or(0).max(0))
            {
                return Err("named ships exceed aggregate totals".into());
            }
        }
        Ok(rt)
    });
    match checked {
        Ok(rt) => {
            if !b.writing() {
                w.naval.runtime = rt;
                w.naval.battles.clear();
            }
        }
        Err(e) => b.fail(&format!("invalid named ships: {e}")),
    }
}

pub fn transfer_named_ships(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    ships: &[u64],
    target: Option<u32>,
) -> Result<(), NavalTransferError> {
    let mut staged = w.clone();
    transfer_named_ships_in_place(&mut staged, host, owner, ships, target)?;
    *w = staged;
    Ok(())
}

pub fn create_named_fleet(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    base: u32,
    ships: &[u64],
) -> Result<u32, NavalTransferError> {
    let mut staged = w.clone();
    let id = create_named_fleet_in_place(&mut staged, host, owner, base, ships)?;
    *w = staged;
    Ok(id)
}

/// Hands the named ships of one engine fleet to `to` (a civil war's
/// split): the named fleet record and its members change flag together,
/// keeping their identities, names and HP, and the aggregate counters
/// follow the named delta. The engine `Fleet.owner` is the caller's
/// business; both must change before the next validation.
pub fn move_named_fleet_to(w: &mut World, host: &dyn NavalAirHost, engine: u32, to: u16) {
    let Some(&id) = w.naval.fleets.get(&engine) else { return };
    let before = named_counts(w);
    if w.naval.runtime.transfer_fleet_ownership(id, to) {
        synchronize_naval_counts(w, host, &before);
        if let Some(policy) = w.naval.fleet_repair_policies.get_mut(&engine) {
            policy.owner = to;
        }
        prune_naval_repair_returns(w);
        prune_naval_transfer_voyages(w);
        crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
    }
}

/// Hands every named ship and fleet of `from` to `to` (a civil war's
/// winner inheriting the loser's navy): the aggregate counters follow the
/// named delta, so a later `synchronize_naval_counts` does not move them
/// twice.
pub fn move_named_navy_to(w: &mut World, host: &dyn NavalAirHost, from: u16, to: u16) {
    let before = named_counts(w);
    if w.naval.runtime.transfer_country_navy(from, to) > 0 {
        synchronize_naval_counts(w, host, &before);
        for policy in w.naval.fleet_repair_policies.values_mut().filter(|p| p.owner == from) {
            policy.owner = to;
        }
        prune_naval_repair_returns(w);
        prune_naval_transfer_voyages(w);
        crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
        // A title transfer invalidates old-owner physical mine actors now,
        // before a save or another command can observe the transaction.
        reconcile_naval_mine_runtime(w);
    }
}

/// Divides a country's named navy with another (a civil war's split): a
/// proportional share per role, whole fleets first, then reserve ships in
/// stable id order; the aggregate counters follow the named delta and the
/// engine fleet mirror follows the named fleets. Returns how many ships
/// changed hands. The anonymous part of the totals is the caller's.
pub fn split_named_navy_to(w: &mut World, host: &dyn NavalAirHost, from: u16, to: u16, ratio: f64) -> u32 {
    let before = named_counts(w);
    let moved = w.naval.runtime.split_country_navy(from, to, ratio);
    if moved == 0 {
        return 0;
    }
    synchronize_naval_counts(w, host, &before);
    let owners: Vec<(u32, u16)> =
        w.naval.fleets.iter().filter_map(|(engine, id)| w.naval.runtime.fleet(*id).map(|f| (*engine, f.owner))).collect();
    for (engine, owner) in owners {
        if let Some(f) = w.naval.fleet_registry.fleets.iter_mut().find(|f| f.id == engine) {
            f.owner = owner;
        }
        if let Some(policy) = w.naval.fleet_repair_policies.get_mut(&engine) {
            policy.owner = owner;
        }
    }
    prune_naval_repair_returns(w);
    prune_naval_transfer_voyages(w);
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
    reconcile_naval_organization(w);
    reconcile_naval_mine_runtime(w);
    moved
}

pub fn reconcile_naval_runtime(w: &mut World, host: &dyn NavalAirHost) {
    let mut requests = Vec::new();
    let counts = named_counts(w);
    let mut excess: Vec<_> = counts
        .iter()
        .enumerate()
        .map(|(c, n)| {
            [
                (n.capitals + n.screens).saturating_sub(aoww_types::cast::to_u32(w.pools.ships.get(c).copied().unwrap_or(0).max(0))),
                n.submarines.saturating_sub(aoww_types::cast::to_u32(w.pools.submarines.get(c).copied().unwrap_or(0).max(0))),
            ]
        })
        .collect();
    for s in w.naval.runtime.active_ships() {
        let c = s.owner as usize;
        let alive = w.alive.get(c).copied().unwrap_or(false);
        let i = match s.role {
            ShipRole::Capital | ShipRole::Screen => 0,
            ShipRole::Submarine => 1,
            ShipRole::Other => {
                if !alive {
                    requests.push(SinkRequest { ship: s.id, by: None });
                }
                continue;
            }
        };
        let over = excess.get_mut(c).and_then(|row| row.get_mut(i));
        if !alive || over.as_deref().copied().unwrap_or(0) > 0 {
            if let Some(slot) = over {
                *slot = slot.saturating_sub(1);
            }
            requests.push(SinkRequest { ship: s.id, by: None });
        }
    }
    if !requests.is_empty() {
        let _ = w.naval.runtime.mark_sunk(&requests, w.day);
    }
    let counts = named_counts(w);
    synchronize_naval_counts(w, host, &counts);
    w.naval.fleets.retain(|engine, _| w.naval.fleet_registry.fleets.iter().any(|f| f.id == *engine));
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
    reconcile_naval_organization(w);
}
