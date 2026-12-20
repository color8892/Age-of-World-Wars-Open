use crate::NavalAirHost;
use crate::air_hour_runtime::{air_hour_now, naval_hour_losses};
use crate::air_war_score::{record_air_sunk_ship_score, record_sunk_convoy_score};
use crate::naval_hold::prune_naval_hold_orders;
use crate::naval_navigation::naval_order_zone;
use crate::naval_organization::reconcile_naval_organization;
use crate::naval_refit_voyages::prune_naval_refit_voyages;
use crate::naval_repair_return::{naval_repair_transit_zone, prune_naval_repair_returns};
use crate::naval_search_runtime;
use crate::naval_transfer_voyages::prune_naval_transfer_voyages;
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus, SinkRequest};
use aoww_navy::naval_ships::NavalMissionKind;
use aoww_types::CountryId;
use aoww_world::ledger::Asset;
use aoww_world::types::{Fleet, NavalForce, NavalMission};
use aoww_world::{NONE, World};
use std::collections::BTreeSet;

/// The leaf crate's mission classes; missions that never project presence are `Inactive`.
pub fn naval_mission_kind(mission: NavalMission) -> NavalMissionKind {
    match mission {
        NavalMission::Patrol => NavalMissionKind::Patrol,
        NavalMission::StrikeForce => NavalMissionKind::StrikeForce,
        NavalMission::NavalInvasionSupport => NavalMissionKind::NavalInvasionSupport,
        NavalMission::ConvoyEscort => NavalMissionKind::ConvoyEscort,
        NavalMission::ConvoyRaiding => NavalMissionKind::ConvoyRaiding,
        NavalMission::Hold | NavalMission::Training | NavalMission::MineLaying | NavalMission::MineSweeping => NavalMissionKind::Inactive,
    }
}

/// One day of `subs` submarines raiding `convoys` escorted by `escorts`
/// warships: (convoys sunk, submarines lost). Escorts at least as numerous as
/// the raiders cut convoy losses to 30% and sink more submarines.
pub fn convoy_raid(subs: i32, convoys: i32, escorts: i32) -> (i32, i32) {
    if subs <= 0 || convoys <= 0 {
        return (0, 0);
    }
    let raw = (subs / 10 + 1).min(convoys);
    if escorts >= subs { ((raw * 3 / 10).max(1).min(convoys), (escorts / 15 + 1).min(subs)) } else { (raw, (escorts / 25).min(subs)) }
}

/// `aoww_navy::naval_ships::sea_balance_points` for one fleet sitting in sea zone `zone`.
pub fn fleet_sea_balance_points(w: &World, host: &dyn NavalAirHost, f: &Fleet, zone: u16) -> u64 {
    let c = f.owner;
    let controller = w.controller.get(f.base_prov as usize).copied().unwrap_or(aoww_types::CountryId(NONE));
    let air_zone = w.st.sea_zone_air_zone.get(zone as usize).copied().unwrap_or(0) as usize;
    aoww_navy::naval_ships::sea_balance_points(
        f.capitals,
        f.screens,
        f.submarines,
        w.pools.fuel.get(c as usize).copied().unwrap_or(0) > 0,
        controller == c || (controller != NONE && host.is_ally(w, CountryId(c), controller)),
        naval_mission_kind(f.mission),
        w.war.zones.air_superiority.get(air_zone).is_some_and(|v| v.is_some_and(|(dom, _)| dom == c)),
    )
}

/// Regional naval operations: fleet mission efficiency, sea zone naval supremacy,
/// convoy raiding & escort, and naval surface engagements.
pub fn step_navy(w: &mut World, host: &dyn NavalAirHost) {
    w.naval.battles.clear();
    host.prepare_navy_fuel_buffers(w, w.day as u64 * 24);
    update_naval_operations(w, host, false);
}

pub fn update_naval_operations(w: &mut World, host: &dyn NavalAirHost, resolve_combat: bool) {
    let nz = w.st.num_sea_zones;
    let nc = w.st.n_countries;
    if nz == 0 {
        return;
    }

    // 1. Mission efficiency per fleet. Efficiency never feeds design fuel use.
    let mission_fuel_profile = host.hot_profile_named("nav ops update mission fuel");
    let fleets = &w.naval.fleet_registry.fleets;
    let ratios = host.fleet_mission_fuel_ratios(w, fleets);
    debug_assert_eq!(ratios.len(), fleets.len());
    let efficiencies: Vec<_> = fleets
        .iter()
        .zip(ratios)
        .map(|(f, ratio_milli)| {
            let has_ships = f.capitals > 0 || f.screens > 0 || f.submarines > 0;
            if !has_ships {
                return 0;
            }
            debug_assert_eq!(ratio_milli, host.fleet_ref_fuel_ratio(w, f));
            let base_prov = f.base_prov;
            let owner = f.owner;
            let base_ctrl = w.controller.get(base_prov as usize).copied().unwrap_or(aoww_types::CountryId(NONE));
            let port_ok = (base_ctrl == owner || (base_ctrl != NONE && host.is_ally(w, CountryId(owner), base_ctrl)))
                && aoww_world::helpers::built_naval_base_level(w, base_prov) > 0;
            aoww_navy::naval_ships::fleet_mission_efficiency(has_ships, ratio_milli, port_ok)
        })
        .collect();
    for (f, eff) in w.naval.fleet_registry.fleets.iter_mut().zip(efficiencies) {
        f.mission_efficiency = eff;
    }

    drop(mission_fuel_profile);
    // 2. Sea Zone Naval Presence, Raiders, Escorts, and Naval Supremacy (rule in aoww-navy).
    let fleets: Vec<_> = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.mission_efficiency != 0 && f.mission != NavalMission::Hold)
        .filter_map(|f| {
            let zone = naval_order_zone(w, f)? as usize;
            Some(aoww_navy::naval_ships::FleetPresenceInput {
                zone,
                owner: f.owner as usize,
                mission_efficiency: f.mission_efficiency,
                capitals: f.capitals,
                screens: f.screens,
                submarines: f.submarines,
                mission: naval_mission_kind(f.mission),
            })
        })
        .collect();
    let mut out = aoww_navy::naval_ships::ZoneNavalPresence {
        presence: std::mem::take(&mut w.war.zones.naval_presence),
        raiders: std::mem::take(&mut w.war.zones.raiders),
        escorts: std::mem::take(&mut w.war.zones.escorts),
        supremacy: std::mem::take(&mut w.war.zones.naval_supremacy),
    };
    aoww_navy::naval_ships::compute_zone_naval_presence_into(
        &mut out,
        nz,
        nc,
        &fleets,
        &w.war.zones.air_superiority,
        &w.st.sea_zone_air_zone,
        NONE,
    );
    w.war.zones.naval_presence = out.presence;
    w.war.zones.raiders = out.raiders;
    w.war.zones.escorts = out.escorts;
    w.war.zones.naval_supremacy = out.supremacy;
    if resolve_combat {
        resolve_naval_operations_combat(w, host);
    }
}

/// Convoy raiding and legacy fleet combat from the current `zones.raiders`/`zones.escorts`.
/// Those matrices are the only source of raider zones, so a caller that kept them
/// (no ship or fleet changed since `update_naval_operations`) may skip recomputing them.
pub fn resolve_naval_operations_combat(w: &mut World, host: &dyn NavalAirHost) {
    let nz = w.st.num_sea_zones;
    let nc = w.st.n_countries;
    if nz == 0 {
        return;
    }
    let pairs = warring_pairs(w);
    // 4. Convoy raiding by fleets, per sea zone: the raiders in a zone hit
    // the convoys, and only the target's escorts *in that same zone* blunt
    // the raid and sink submarines. Spread over zones, an escort fleet now
    // defends the waters it actually sits in instead of everywhere.
    let mut raider_zones: Vec<Vec<u16>> = vec![Vec::new(); nc];
    if !pairs.is_empty() {
        for (z, row) in w.war.zones.raiders.iter().enumerate().take(nz) {
            for (owner, &n) in row.iter().enumerate().take(nc) {
                if n > 0
                    && let Some(slot) = raider_zones.get_mut(owner)
                {
                    slot.push(aoww_types::cast::to_u16(z));
                }
            }
        }
    }
    let mut subs_by_owner_zone: std::collections::HashMap<(u16, u16), Vec<ShipId>> = std::collections::HashMap::new();
    if !pairs.is_empty() && raider_zones.iter().any(|zones| !zones.is_empty()) {
        for (owner, zone, id) in crate::naval_air_recon::submarine_search_zones(w, host) {
            subs_by_owner_zone.entry((owner, zone)).or_default().push(id);
        }
    }
    for (a, b) in pairs {
        for (raider, target) in [(a, b), (b, a)] {
            if w.pools.convoys.get(target).copied().unwrap_or(0) <= 0 {
                continue;
            }
            let Some(z_list) = raider_zones.get(raider) else {
                continue;
            };
            for &z_u16 in z_list {
                let z = z_u16 as usize;
                let raiders = w.war.zones.raiders.get(z).and_then(|row| row.get(raider)).copied().unwrap_or(0);
                let escorts = w.war.zones.escorts.get(z).and_then(|row| row.get(target)).copied().unwrap_or(0);
                let pool = crate::naval_invasion::raidable_convoys(w, host, CountryId(aoww_types::cast::to_u16(target)), Some(z_u16));
                // `convoy_raiding_efficiency_factor` / `convoy_escort_efficiency` scale each side.
                let (raiders, escorts) = aoww_navy::naval_ships::scaled_raiders_and_escorts(
                    raiders,
                    escorts,
                    w.countries.country_mods.get(raider).map_or(0.0, |m| m.convoy_raiding_efficiency_factor),
                    w.countries.country_mods.get(target).map_or(0.0, |m| m.convoy_escort_efficiency),
                );
                let hour = air_hour_now(w).unwrap_or(w.day as u64 * 24);
                if raiders > 0 && pool > 0 {
                    crate::naval_assessment::record_naval_convoy_observation(
                        w,
                        host,
                        aoww_types::cast::to_u16(raider),
                        aoww_types::cast::to_u16(target),
                        z_u16,
                        hour,
                    );
                    let (trade, transfer) =
                        crate::naval_invasion::convoy_engagement_roles(w, host, CountryId(aoww_types::cast::to_u16(target)), Some(z_u16));
                    host.record_naval_combat_intel(
                        w,
                        aoww_types::cast::to_u16(raider),
                        aoww_types::cast::to_u16(target),
                        0,
                        0,
                        0,
                        0,
                        0,
                        trade,
                        transfer,
                    );
                }
                let (mut sunk, mut subs_lost) = convoy_raid(raiders, pool, escorts);
                let visible_subs: Vec<ShipId> = if subs_lost > 0 {
                    subs_by_owner_zone
                        .get(&(aoww_types::cast::to_u16(raider), z_u16))
                        .map(|ids| {
                            ids.iter()
                                .copied()
                                .filter(|&id| {
                                    w.naval.runtime.ship(id).is_some_and(|s| s.status != ShipStatus::Sunk)
                                        && crate::naval_spotting::naval_search_ship_allowed(
                                            w,
                                            host,
                                            aoww_types::cast::to_u16(target),
                                            id.0,
                                            hour,
                                            naval_search_runtime::SearchAccess::NewNavalBattle,
                                        )
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let observed = visible_subs.len();
                subs_lost = subs_lost.min(aoww_types::cast::to_i32(observed.min(i32::MAX as usize)));
                if air_hour_now(w).is_some() {
                    let allocated = naval_hour_losses(
                        w,
                        z_u16,
                        CountryId(aoww_types::cast::to_u16(raider)),
                        CountryId(aoww_types::cast::to_u16(target)),
                        1,
                        [aoww_types::cast::to_u32(sunk.max(0)), aoww_types::cast::to_u32(subs_lost.max(0)), 0],
                    );
                    sunk = aoww_types::cast::to_i32(allocated[0].min(i32::MAX as u32));
                    subs_lost = aoww_types::cast::to_i32(allocated[1].min(i32::MAX as u32));
                }
                let sunk_now = crate::naval_invasion::sink_convoys(w, host, CountryId(aoww_types::cast::to_u16(target)), sunk, Some(z_u16));
                record_sunk_convoy_score(w, host, aoww_types::cast::to_u16(raider), aoww_types::cast::to_u16(target), sunk_now);
                // Anonymous counts never substitute for an independently
                // observed boat, including the escort defence of convoys.
                sink_visible_submarine_ids(
                    w,
                    host,
                    CountryId(aoww_types::cast::to_u16(raider)),
                    aoww_types::cast::to_u16(target),
                    &visible_subs,
                    aoww_types::cast::to_u32(subs_lost.max(0)),
                );
            }
        }
    }

    // Legacy/mixed forces use saved 1/24 carries in the military-hour driver.
    // The helper without an hour remains available to explicit legacy tests.
    legacy_fleet_combat(w, host, &crate::naval_ships::named_naval_zones(w));
}

/// Surface engagements between enemy fleets sent to the same sea zone.
pub fn fleet_combat(w: &mut World, host: &dyn NavalAirHost) {
    let named_zones = crate::naval_ships::named_naval_combat(w, host, None);
    legacy_fleet_combat(w, host, &named_zones);
}

pub fn naval_operations_hour(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    if w.air.hour_runtime.last_navy_hour.is_some_and(|last| last >= hour) {
        return;
    }
    if !w.naval.condition_runtime.last_hour.is_some_and(|last| last >= hour) {
        let detail = host.hot_profile_named("nav ops crews");
        crate::naval_support::reconcile_naval_support_crews(w, host);
        drop(detail);
        let detail = host.hot_profile_named("nav ops organisation");
        crate::naval_condition::advance_naval_organisation(w, host, hour);
        drop(detail);
    }
    if !w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .any(|f| f.mission == NavalMission::Training || f.target_zone.is_some() && f.mission != NavalMission::Hold)
        && w.naval.repair_returns.is_empty()
        && w.naval.refit_voyages.is_empty()
        && w.naval.transfer_voyages.is_empty()
    {
        return;
    }
    if w.air.hour_runtime.last_navy_hour.is_some_and(|last| last >= hour) {
        return;
    }
    w.air.hour_runtime.hour = Some(hour);
    let detail = host.hot_profile_named("nav ops update before combat");
    update_naval_operations(w, host, false);
    drop(detail);
    let detail = host.hot_profile_named("nav ops named combat");
    let (_, mutated) =
        crate::naval_ships::named_naval_combat_hour_checked(w, host, aoww_types::cast::to_u32(hour.min(u32::MAX as u64)), None);
    drop(detail);
    let detail = host.hot_profile_named("nav ops update after combat");
    if mutated {
        update_naval_operations(w, host, true);
    } else {
        // Nothing changed since the update above, so its zone matrices still hold.
        resolve_naval_operations_combat(w, host);
    }
    drop(detail);
    let detail = host.hot_profile_named("nav ops carries retain");
    w.air.hour_runtime.naval_carries.retain(|r| {
        w.alive.get(r.attacker as usize) == Some(&true)
            && w.alive.get(r.defender as usize) == Some(&true)
            && w.wars.at_war(r.attacker, r.defender)
    });
    drop(detail);
    w.air.hour_runtime.last_navy_hour = Some(hour);
    let detail = host.hot_profile_named("nav ops search reconcile");
    crate::naval_spotting::reconcile_naval_search(w, host);
    drop(detail);
}

pub fn legacy_fleet_combat(w: &mut World, host: &dyn NavalAirHost, named_zones: &BTreeSet<u16>) {
    let pairs = warring_pairs(w);
    let mut zones: Vec<u16> =
        w.naval.fleet_registry.fleets.iter().filter(|f| f.mission != NavalMission::Hold).filter_map(|f| f.target_zone).collect();
    zones.sort_unstable();
    zones.dedup();
    let mut zone_forces: std::collections::HashMap<(u16, u16), NavalForce> = std::collections::HashMap::new();
    if !pairs.is_empty() && zones.iter().any(|z| !named_zones.contains(z)) {
        for f in &w.naval.fleet_registry.fleets {
            if f.mission != NavalMission::Hold
                && let Some(z) = naval_order_zone(w, f)
            {
                let entry = zone_forces.entry((f.owner, z)).or_default();
                entry.capitals += f.capitals;
                entry.screens += f.screens;
                entry.submarines += f.submarines;
            }
        }
        for ship in w.naval.runtime.active_ships() {
            if let Some(z) = naval_repair_transit_zone(w, ship.id.0) {
                let entry = zone_forces.entry((ship.owner, z)).or_default();
                match ship.role {
                    ShipRole::Capital => entry.capitals += 1,
                    ShipRole::Screen => entry.screens += 1,
                    ShipRole::Submarine => entry.submarines += 1,
                    _ => {}
                }
            }
        }
    }
    let mut any_legacy_combat = false;
    for z in zones {
        if named_zones.contains(&z) {
            continue;
        }
        for &(a, b) in &pairs {
            let fa = zone_forces.get(&(aoww_types::cast::to_u16(a), z)).copied().unwrap_or_default();
            let fb = zone_forces.get(&(aoww_types::cast::to_u16(b), z)).copied().unwrap_or_default();
            if fa.is_empty() || fb.is_empty() {
                continue;
            }
            let hour = air_hour_now(w).unwrap_or(w.day as u64 * 24);
            if !crate::naval_spotting::naval_search_owner_allowed(
                w,
                host,
                aoww_types::cast::to_u16(a),
                aoww_types::cast::to_u16(b),
                z,
                hour,
                naval_search_runtime::SearchAccess::NewNavalBattle,
            ) && !crate::naval_spotting::naval_search_owner_allowed(
                w,
                host,
                aoww_types::cast::to_u16(b),
                aoww_types::cast::to_u16(a),
                z,
                hour,
                naval_search_runtime::SearchAccess::NewNavalBattle,
            ) {
                continue;
            }
            any_legacy_combat = true;
            let hd = aoww_types::cast::to_u32(w.st.defines.naval_hit_divisor.max(1));
            let (mut la, mut lb) = (fa.losses_against(fb, hd), fb.losses_against(fa, hd));
            // Aggregate hull counts cannot identify submarines. Only a
            // real, independently observed boat may receive this loss.
            let visible_subs = |owner: u16, observer: u16| {
                aoww_types::cast::to_u32(
                    w.naval
                        .runtime
                        .active_ships()
                        .filter(|s| s.owner == owner && s.role == ShipRole::Submarine)
                        .filter(|s| {
                            crate::naval_spotting::naval_search_identity(w, host, naval_search_runtime::SearchTarget::Submarine(s.id.0))
                                .is_some_and(|i| i.zone == z)
                        })
                        .filter(|s| {
                            crate::naval_spotting::naval_search_ship_allowed(
                                w,
                                host,
                                observer,
                                s.id.0,
                                hour,
                                naval_search_runtime::SearchAccess::NewNavalBattle,
                            )
                        })
                        .count(),
                )
            };
            la.submarines = la.submarines.min(visible_subs(aoww_types::cast::to_u16(a), aoww_types::cast::to_u16(b)));
            lb.submarines = lb.submarines.min(visible_subs(aoww_types::cast::to_u16(b), aoww_types::cast::to_u16(a)));
            if air_hour_now(w).is_some() {
                let a_loss = naval_hour_losses(
                    w,
                    z,
                    CountryId(aoww_types::cast::to_u16(b)),
                    CountryId(aoww_types::cast::to_u16(a)),
                    0,
                    [la.capitals, la.screens, la.submarines],
                );
                let b_loss = naval_hour_losses(
                    w,
                    z,
                    CountryId(aoww_types::cast::to_u16(a)),
                    CountryId(aoww_types::cast::to_u16(b)),
                    0,
                    [lb.capitals, lb.screens, lb.submarines],
                );
                la = NavalForce { capitals: a_loss[0], screens: a_loss[1], submarines: a_loss[2] };
                lb = NavalForce { capitals: b_loss[0], screens: b_loss[1], submarines: b_loss[2] };
            }
            sink_search_visible_submarines(
                w,
                host,
                CountryId(aoww_types::cast::to_u16(a)),
                aoww_types::cast::to_u16(b),
                z,
                hour,
                la.submarines,
            );
            sink_search_visible_submarines(
                w,
                host,
                CountryId(aoww_types::cast::to_u16(b)),
                aoww_types::cast::to_u16(a),
                z,
                hour,
                lb.submarines,
            );
            la.submarines = 0;
            lb.submarines = 0;
            sink(w, host, CountryId(aoww_types::cast::to_u16(a)), z, la);
            sink(w, host, CountryId(aoww_types::cast::to_u16(b)), z, lb);
            zone_forces.insert((aoww_types::cast::to_u16(a), z), zone_force(w, host, CountryId(aoww_types::cast::to_u16(a)), z));
            zone_forces.insert((aoww_types::cast::to_u16(b), z), zone_force(w, host, CountryId(aoww_types::cast::to_u16(b)), z));
        }
    }
    if any_legacy_combat || w.naval.fleet_registry.fleets.iter().any(|f| f.capitals == 0 && f.screens == 0 && f.submarines == 0) {
        w.naval.fleet_registry.fleets.retain(|f| {
            f.capitals > 0
                || f.screens > 0
                || f.submarines > 0
                || (w.alive.get(f.owner as usize) == Some(&true)
                    && w.naval.fleets.get(&f.id).is_some_and(|&runtime| {
                        w.naval.runtime.fleet(runtime).is_some_and(|record| {
                            record.owner == f.owner
                                && record.members.iter().any(|&id| {
                                    w.naval.runtime.ship(ShipId(id)).is_some_and(|ship| {
                                        ship.owner == f.owner
                                            && ship.fleet == Some(runtime)
                                            && ship.status != ShipStatus::Sunk
                                            && ship.hp > 0.0
                                    })
                                })
                        })
                    }))
                || w.naval.repair_returns.values().any(|r| r.origin == Some(f.id))
                || w.naval.refit_voyages.values().any(|r| r.origin == Some(f.id))
                || w.naval.transfer_voyages.values().any(|v| v.target == Some(f.id))
        });
        w.naval.fleets.retain(|id, _| w.naval.fleet_registry.fleets.iter().any(|f| f.id == *id));
        prune_naval_hold_orders(w);
        prune_naval_repair_returns(w);
        prune_naval_refit_voyages(w);
        prune_naval_transfer_voyages(w);
        // Repairs share the production phase's country dockyard budget.
        reconcile_naval_organization(w);
    }
}

pub fn sink_search_visible_submarines(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    observer: u16,
    zone: u16,
    hour: u64,
    amount: u32,
) {
    if amount == 0
        || w.alive.get(owner.index()) != Some(&true)
        || w.alive.get(observer as usize) != Some(&true)
        || !w.wars.at_war(owner.raw(), observer)
    {
        return;
    }
    let visible_subs: Vec<_> = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| s.owner == owner && s.role == ShipRole::Submarine)
        .filter(|s| {
            crate::naval_spotting::naval_search_identity(w, host, naval_search_runtime::SearchTarget::Submarine(s.id.0))
                .is_some_and(|i| i.zone == zone)
        })
        .filter(|s| {
            crate::naval_spotting::naval_search_ship_allowed(
                w,
                host,
                observer,
                s.id.0,
                hour,
                naval_search_runtime::SearchAccess::NewNavalBattle,
            )
        })
        .take(amount as usize)
        .map(|s| s.id)
        .collect();
    sink_visible_submarine_ids(w, host, owner, observer, &visible_subs, amount);
}

pub fn sink_visible_submarine_ids(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    observer: u16,
    visible_subs: &[ShipId],
    amount: u32,
) {
    if amount == 0
        || visible_subs.is_empty()
        || w.alive.get(owner.index()) != Some(&true)
        || w.alive.get(observer as usize) != Some(&true)
        || !w.wars.at_war(owner.raw(), observer)
    {
        return;
    }
    let requests: Vec<_> = visible_subs.iter().take(amount as usize).map(|&ship| SinkRequest { ship, by: Some(observer) }).collect();
    if requests.is_empty() {
        return;
    }
    let values: Vec<_> = requests.iter().filter_map(|r| crate::port_strike::air_ship_score_snapshot(w, r.ship.0)).collect();
    let before = crate::naval_ships::named_counts(w);
    if let Err(e) = w.naval.runtime.mark_sunk(&requests, w.day) {
        host.diag(&format!("observed submarine losses refused: {e:?}"));
        return;
    }
    for value in values {
        // mark_sunk preserves the last observed hull HP; its committed
        // status transition, not zero HP, is the casualty authority.
        if w.naval.runtime.ship(value.id).is_some_and(|s| s.status == ShipStatus::Sunk) {
            record_air_sunk_ship_score(w, host, observer, &value);
        }
    }
    crate::naval_ships::synchronize_naval_counts(w, host, &before);
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
    crate::naval_mines::reconcile_naval_mine_runtime(w);
}

/// `owner`'s ships at sea in zone `z` (fleets not holding in port).
pub fn zone_force(w: &World, _host: &dyn NavalAirHost, owner: CountryId, z: u16) -> NavalForce {
    let mut force = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.owner == owner && naval_order_zone(w, f) == Some(z) && f.mission != NavalMission::Hold)
        .fold(NavalForce::default(), |t, f| NavalForce {
            capitals: t.capitals + f.capitals,
            screens: t.screens + f.screens,
            submarines: t.submarines + f.submarines,
        });
    for ship in w.naval.runtime.active_ships().filter(|s| s.owner == owner && naval_repair_transit_zone(w, s.id.0) == Some(z)) {
        match ship.role {
            ShipRole::Capital => force.capitals += 1,
            ShipRole::Screen => force.screens += 1,
            ShipRole::Submarine => force.submarines += 1,
            _ => {}
        }
    }
    force
}

/// Removes `lost` from `owner`'s fleets at sea in zone `z`, and from its totals.
pub fn sink(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, z: u16, lost: NavalForce) {
    let present: BTreeSet<_> = w.naval.fleet_registry.fleets.iter().filter(|f| naval_order_zone(w, f) == Some(z)).map(|f| f.id).collect();
    let mut named_losses = Vec::new();
    let mut rem = lost;
    for f in
        w.naval.fleet_registry.fleets.iter_mut().filter(|f| f.owner == owner && present.contains(&f.id) && f.mission != NavalMission::Hold)
    {
        let before = NavalForce { capitals: f.capitals, screens: f.screens, submarines: f.submarines };
        for (have, left) in
            [(&mut f.capitals, &mut rem.capitals), (&mut f.screens, &mut rem.screens), (&mut f.submarines, &mut rem.submarines)]
        {
            let take = (*left).min(*have);
            *have -= take;
            *left -= take;
        }
        if let Some(&id) = w.naval.fleets.get(&f.id) {
            named_losses.push((
                id,
                NavalForce {
                    capitals: before.capitals - f.capitals,
                    screens: before.screens - f.screens,
                    submarines: before.submarines - f.submarines,
                },
            ));
        }
    }
    for (id, lost) in named_losses {
        crate::naval_ships::sink_named_fleet_ships(w, id, lost);
    }
    let mut requests = Vec::new();
    for ship in w.naval.runtime.active_ships().filter(|s| s.owner == owner && naval_repair_transit_zone(w, s.id.0) == Some(z)) {
        let remaining = match ship.role {
            ShipRole::Capital => &mut rem.capitals,
            ShipRole::Screen => &mut rem.screens,
            ShipRole::Submarine => &mut rem.submarines,
            _ => continue,
        };
        if *remaining > 0 {
            *remaining -= 1;
            requests.push(SinkRequest { ship: ship.id, by: None });
        }
    }
    if !requests.is_empty() {
        let _ = w.naval.runtime.mark_sunk(&requests, w.day);
    }
    let o = owner.index();
    w.pools.debit_floored(Asset::Ships, o, aoww_types::cast::to_i32(lost.capitals + lost.screens));
    w.pools.debit_floored(Asset::Submarines, o, aoww_types::cast::to_i32(lost.submarines));
    prune_naval_repair_returns(w);
    prune_naval_refit_voyages(w);
    prune_naval_transfer_voyages(w);
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(w, host);
    crate::naval_mines::reconcile_naval_mine_runtime(w);
}

/// Reserves have neither a mission nor a sea location. Only assigned
/// fleets raid in step_navy; idle hulls cannot attack worldwide.
pub fn naval_raiding(_w: &mut World) {}

/// Pairs `(a, b)`, `a < b`, of living countries at war with each other.
pub fn warring_pairs(w: &World) -> Vec<(usize, usize)> {
    let nc = w.st.n_countries;
    (0..nc)
        .filter(|&a| w.alive.get(a) == Some(&true) && w.wars.any(aoww_types::cast::to_u16(a)))
        .flat_map(|a| ((a + 1)..nc).map(move |b| (a, b)))
        .filter(|&(a, b)| w.alive.get(b) == Some(&true) && w.wars.at_war(aoww_types::cast::to_u16(a), aoww_types::cast::to_u16(b)))
        .collect()
}
