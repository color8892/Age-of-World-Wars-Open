use super::{AirOperationStrikeInputs, AirWing, AirWingType, BTreeMap, BTreeSet, NONE, World};
use crate::AirMissionAssessment;
use crate::NavalAirHost;
use crate::aces::{self, ace_bonus, ace_combat_outcomes_with_contacts, ace_sorties};
use crate::air_combat;
use crate::air_defense::{enemy_aa_superiority_reduction, state_aa_strike_losses, state_bombing_damage_multiplier};
use crate::air_hour_runtime::{
    air_combat_interval, air_hour_detection, air_hour_lease_delta, air_hour_now, air_hour_wing_combat_allowed, air_hour_zone_allowed,
};
use crate::air_operations::{
    air_mission_assessment_batch, air_mission_assessment_batch_at, air_owner_contacts_assessed, air_strike_reaches_state,
    air_strike_strength,
};
use crate::air_training::{
    air_wing_combat_night_effect, air_wing_experience_bonus, award_air_combat_wing_xp, award_air_ground_target, prepare_air_flights_day,
};
use crate::air_war_score::{record_air_kill_score, record_bombing_score};
use crate::air_wing_names::reconcile_air_wing_names;
use crate::aircraft_designs::{air_wing_superiority_power, anonymous_aircraft_stat};
use crate::aircraft_service::operations::model_air_combat_with_contacts;
use crate::aircraft_service::transfers::synchronize_aircraft_service;
use crate::aircraft_service::{
    SortieSource, aircraft_combat_group_role, aircraft_origin_flight, aircraft_sortie_batches, award_aircraft_origin_flight,
};
use crate::bombing_budget::{logistics_infrastructure_damage, strategic_bombing_outcome};
use crate::carrier_aircraft::reconcile_carrier_air_wings;
use aoww_air_combat::AirStats;
use aoww_data::defines::Defines;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_types::rng::Stream;
use aoww_world::DISRUPTION_SCALE;
use aoww_world::ledger::Asset;
use aoww_world::types::AirMission;

/// Air combat adapter: the military-hour driver supplies completed windows;
/// explicit legacy callers without an hour retain the old aggregate helper. In each air zone, the
/// sortie planes of countries at war with each other shoot at one another
/// (`air_combat::settle`), and the losses come off the country totals and
/// the wings that flew. Planes in the reserve, on standby (no mission or no
/// target) or over other zones do not fight. The efficiency that scaled the
/// day's mission effects in `step_air` is the same one used here
/// (`sortie_planes`), and it already contains the fuel multiplier.
pub fn air_combat(world: &mut World, host: &dyn NavalAirHost) {
    world.air.hour_runtime.mission_completion.clear();
    world.air.hour_runtime.batch_mission_completion.clear();
    let profile = host.hot_profile_named("air combat: flights and assessments");
    prepare_air_flights_day(world, host);
    let assessments = air_mission_assessment_batch(world, host);
    for (wing, assessment) in world.air.wings.iter_mut().zip(&assessments) {
        wing.mission_efficiency = assessment.efficiency;
    }
    drop(profile);
    let parallel = aoww_types::parallel::AIR_COMBAT_WINGS.open(world.air.wings.len())
        && rayon::current_num_threads() > 1
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed();
    let contacts = |w: &World| {
        let _profile = host.hot_profile_named("air combat: contacts");
        air_owner_contacts_assessed(w, host, &assessments)
    };
    let mastery = |world: &World| {
        let _profile = host.hot_profile_named("air combat: mastery prep");
        host.prepare_active_air_unit_mastery(
            world,
            if air_hour_now(world).is_some() {
                aoww_types::cast::to_u32(air_combat_interval(world, AirMission::AirSuperiority).min(u32::MAX as u64))
            } else {
                24
            },
            &assessments.iter().map(|a| a.blocked.is_none().then_some((a.sorties, a.efficiency))).collect::<Vec<_>>(),
        )
    };
    // No origin rows means reconciliation is a no-op. Otherwise preserve
    // the original boundary between contacts and mastery.
    let (contacts, mastery) = if parallel && world.commerce.lend_lease.lend_lease_origins.is_empty() {
        rayon::join(|| contacts(world), || mastery(world))
    } else {
        let rows = contacts(world);
        host.reconcile_lend_lease_origins(world);
        (rows, mastery(world))
    };
    let profile = host.hot_profile_named("air combat: sorties and lease");
    // Wings that fly today, for the aces made and lost in the fighting.
    let sorties = ace_sorties(world)
        .into_iter()
        .filter(|s| air_hour_zone_allowed(world, s.zone) && air_hour_wing_combat_allowed(world, s.wing))
        .collect::<Vec<_>>();
    // Save exposure before losses destroy wings; credit each accepted wing
    // once after both anonymous/model paths, using the pre-battle donor share.
    let mut lease_sorties: Vec<_> = world
        .air
        .wings
        .iter()
        .enumerate()
        .filter_map(|(idx, w)| {
            let zone = w.target_zone?;
            if !air_hour_zone_allowed(world, zone) || !air_hour_wing_combat_allowed(world, w.id) {
                return None;
            }
            let role = aircraft_combat_group_role(world, host, w)?;
            let kind = match w.wing_type {
                AirWingType::Fighter => EquipmentType::Fighter,
                AirWingType::CAS => EquipmentType::Cas,
                AirWingType::StrategicBomber => EquipmentType::Bomber,
                AirWingType::Scout => EquipmentType::Scout,
                AirWingType::Transport => return None,
            };
            let a = *assessments.get(idx)?;
            let flown = air_combat::sortie_planes(w.count, w.mission_efficiency);
            (world.alive.get(w.owner as usize) == Some(&true) && a.blocked.is_none() && flown > 0).then_some((
                w.id,
                w.owner,
                zone,
                kind,
                flown,
                matches!(role, air_combat::GroupRole::AirSuperiority | air_combat::GroupRole::Interception),
                idx,
            ))
        })
        .collect();
    lease_sorties.sort_by_key(|s| s.0);
    let mut zone_participants: BTreeMap<u16, BTreeMap<u16, (bool, bool)>> = BTreeMap::new();
    for &(_, owner, zone, _, _, fighter, _) in &lease_sorties {
        let flags = zone_participants.entry(zone).or_default().entry(owner).or_default();
        if fighter {
            flags.0 = true;
        } else {
            flags.1 = true;
        }
    }
    let lease_credit: Vec<_> = lease_sorties
        .iter()
        .filter(|&&(_, owner, zone, _, _, fighter, _)| {
            zone_participants.get(&zone).is_some_and(|owners| {
                owners.iter().any(|(&enemy, &(enemy_has_fighter, _))| contacts.allows(zone, owner, enemy) && (fighter || enemy_has_fighter))
            })
        })
        .map(|&(id, owner, zone, kind, flown, fighter, _)| (id, owner, zone, kind, flown, fighter))
        .collect();
    let source = SortieSource::new(world, host);
    let lease_origins: BTreeMap<_, _> = lease_credit
        .iter()
        .filter_map(|&(id, _, _, _, flown, _)| {
            let i = lease_sorties.binary_search_by_key(&id, |s| s.0).ok()?;
            let wing = lease_sorties.get(i).and_then(|row| world.air.wings.get(row.6))?;
            let batches = if world.air.air_service.aircraft_service.wing_assignment(id).is_some() {
                aircraft_sortie_batches(world, host, &world.air.air_service.aircraft_service, &source, wing, flown, wing.mission_efficiency)
                    .ok()?
                    .into_iter()
                    .map(|b| (b.model, b.planes))
                    .collect::<Vec<_>>()
            } else {
                vec![(None, flown)]
            };
            Some((id, aircraft_origin_flight(world, id, &batches)))
        })
        .collect();
    drop(profile);
    let profile = host.hot_profile_named("air combat: model path");
    let (model_zones, mut accepted_zones) = model_air_combat_with_contacts(world, host, &contacts);
    drop(profile);
    let profile = host.hot_profile_named("air combat: anonymous forces");
    // Daily combat integrates twelve daylight and twelve dark hours.
    let combat_defines: std::borrow::Cow<'_, Defines> = if air_hour_now(world).is_none() {
        let mut d = (*world.st.defines).clone();
        d.air_damage_scale *= aoww_types::cast::f64_to_f32(crate::air_training::daily_night_effect(d.air_attack_night_factor, 0.5));
        std::borrow::Cow::Owned(d)
    } else {
        std::borrow::Cow::Borrowed(&*world.st.defines)
    };
    let nz = world.st.num_air_zones;
    // Every zone's participants, by zone then owner. Model stats are looked up
    // only for zones where a fight can happen.
    let mut forces: std::collections::BTreeMap<(u16, u16), air_combat::Force> = Default::default();
    // Per zone and owner, each role's planes x their wings' ace bonus (attack, agility, speed).
    let mut aces: std::collections::BTreeMap<(u16, u16, usize), (f64, [f64; 3], bool)> = Default::default();
    // The model path above may change the roster. Take a fresh snapshot
    // now, evaluate bonuses independently, then add in original wing order.
    let reserved = crate::carrier_battle::carrier_reservations(world);
    let evaluate = |night_cache: &mut Option<crate::air_operations::AirMissionBatchCache>, w: &AirWing| {
        let z = w.target_zone.filter(|&z| (z as usize) < nz)?;
        if !air_hour_zone_allowed(world, z) || !air_hour_wing_combat_allowed(world, w.id) || reserved(w.id) {
            return None;
        }
        if model_zones.contains(&z) {
            return None;
        }
        let planes = air_combat::sortie_planes(w.count, w.mission_efficiency);
        let eligible = w.combat_role().is_some() || w.is_raiding_bomber();
        if planes == 0 || !eligible {
            return None;
        }
        let b = ace_bonus(world, w.id, w.count);
        let experience = air_wing_experience_bonus(world, host, w.id);
        let baseline_night = if air_hour_now(world).is_some() {
            1.0
        } else {
            crate::air_training::daily_night_effect(world.st.defines.air_attack_night_factor, 0.5)
        };
        let night = air_wing_combat_night_effect(world, host, w, night_cache) / baseline_night.max(f64::MIN_POSITIVE);
        Some((z, planes, b, experience, night))
    };
    let mut night_cache = None;
    let projected = (parallel && aoww_types::parallel::AIR_COMBAT_WINGS.open(world.air.wings.len())).then(|| {
        use rayon::prelude::*;
        world.air.wings.par_iter().with_min_len(32).map_init(|| None, evaluate).collect::<Vec<_>>()
    });
    for (i, w) in world.air.wings.iter().enumerate() {
        let row = match &projected {
            Some(rows) => rows.get(i).copied().flatten(),
            None => evaluate(&mut night_cache, w),
        };
        let Some((z, planes, b, experience, night)) = row else { continue };
        let neutral = [AirStats::NEUTRAL; 3];
        let f = forces.entry((z, w.owner)).or_insert(air_combat::Force {
            owner: w.owner,
            fighters_as: 0,
            fighters_int: 0,
            cas: 0,
            bombers: 0,
            stats: neutral,
        });
        match (w.wing_type, w.mission) {
            (AirWingType::Fighter, AirMission::AirSuperiority) => f.fighters_as += planes,
            (AirWingType::Fighter, AirMission::Interception) => f.fighters_int += planes,
            (AirWingType::CAS, _) => f.cas += planes,
            _ => f.bombers += planes,
        }
        let role = match w.wing_type {
            AirWingType::Fighter => 0,
            AirWingType::CAS => 1,
            _ => 2,
        };
        let e = aces.entry((z, w.owner, role)).or_default();
        e.0 += planes as f64;
        e.2 = true;
        for (k, v) in
            [b.attack * (1.0 + experience.attack as f64).max(0.0) * night, b.agility * (1.0 + experience.agility as f64).max(0.0), b.speed]
                .into_iter()
                .enumerate()
        {
            if let Some(slot) = e.1.get_mut(k) {
                *slot += planes as f64 * v;
            }
        }
    }
    drop(reserved);
    drop(profile);
    let _profile = host.hot_profile_named("air combat: settlement and rest");
    let here: Vec<((u16, u16), air_combat::Force)> = forces.into_iter().collect();
    let mut model_stats: std::collections::BTreeMap<u16, [AirStats; 3]> = Default::default();
    let mut losses: Vec<(u16, air_combat::Losses)> = Vec::new();
    let mut completion_by_role = BTreeMap::<(u16, u16, u8), f64>::new();
    let mut intel_contacts = Vec::new();
    let mut air_kills: Vec<(u16, f64, Vec<(u16, f64)>)> = Vec::new();
    let mut home_zones: Option<std::collections::HashSet<(u16, u16)>> = None;
    for zone in here.chunk_by(|x, y| x.0.0 == y.0.0) {
        let Some(first_zone) = zone.first() else { continue };
        let z = first_zone.0.0;
        let at_war = |a: u16, b: u16| contacts.allows(z, a, b);
        let mut sides: Vec<air_combat::Force> = zone.iter().map(|x| x.1).collect();
        // A fight needs two enemies here, one of them with fighters.
        let fight = sides.iter().enumerate().any(|(i, x)| {
            sides.get(i + 1..).into_iter().flatten().any(|y| at_war(x.owner, y.owner) && (x.fighters() > 0 || y.fighters() > 0))
        });
        if !fight {
            continue;
        }
        let home_zones = home_zones.get_or_insert_with(|| {
            let mut set = std::collections::HashSet::with_capacity(world.st.states.len());
            for (s, st_def) in world.st.states.iter().enumerate() {
                if let Some(&zone) = world.st.prov_air_zone.get(st_def.capital as usize) {
                    set.insert((zone, crate::state_holder(world, s)));
                }
            }
            set
        });
        accepted_zones.insert(z);
        for side in &mut sides {
            side.stats = *model_stats.entry(side.owner).or_insert_with(|| {
                let researched = world.research.researched.get(side.owner as usize).map_or(&[][..], |r| r.as_slice());
                [AirWingType::Fighter, AirWingType::CAS, AirWingType::StrategicBomber].map(|role| {
                    let mut stats = world.st.equipment.aircraft.representative_shared(&world.st.tech, researched, role);
                    stats.attack = aoww_types::cast::f64_to_f32(anonymous_aircraft_stat(
                        world,
                        host,
                        CountryId(side.owner),
                        role,
                        "air_attack",
                        stats.attack as f64,
                    ));
                    stats.defence = aoww_types::cast::f64_to_f32(anonymous_aircraft_stat(
                        world,
                        host,
                        CountryId(side.owner),
                        role,
                        "air_defence",
                        stats.defence as f64,
                    ));
                    stats.agility = aoww_types::cast::f64_to_f32(anonymous_aircraft_stat(
                        world,
                        host,
                        CountryId(side.owner),
                        role,
                        "air_agility",
                        stats.agility as f64,
                    ));
                    stats.speed = aoww_types::cast::f64_to_f32(anonymous_aircraft_stat(
                        world,
                        host,
                        CountryId(side.owner),
                        role,
                        "maximum_speed",
                        stats.speed as f64,
                    ));
                    stats
                })
            });
            // Country modifiers on the dogfight: the defence of its planes (more over its own states) and
            // the attack of its fighters.
            let air_mods = world.countries.country_mods.get(side.owner as usize).copied().unwrap_or_default();
            let home = home_zones.contains(&(z, side.owner));
            for (role, stats) in side.stats.iter_mut().enumerate() {
                let defence = air_mods.air_defence_factor + if home { air_mods.air_home_defence_factor } else { 0.0 };
                stats.defence *= (1.0 + defence).max(0.0);
                if role == 0 {
                    stats.attack *= (1.0 + air_mods.air_escort_efficiency).max(0.0);
                }
            }
            // Aces lift their wings' share of the side's numbers.
            for (role, stats) in side.stats.iter_mut().enumerate() {
                // Weight the flying wings' ace, pilot XP and night bonuses.
                if let Some(&(planes, sum, _)) = aces.get(&(z, side.owner, role)).filter(|(p, _, ace)| *p > 0.0 && *ace) {
                    stats.attack = aoww_types::cast::f64_to_f32(stats.attack as f64 * sum[0] / planes);
                    stats.agility = aoww_types::cast::f64_to_f32(stats.agility as f64 * sum[1] / planes);
                    stats.speed = aoww_types::cast::f64_to_f32(stats.speed as f64 * sum[2] / planes);
                }
            }
        }
        let detection: std::collections::BTreeMap<_, _> =
            sides.iter().map(|s| (s.owner, air_hour_detection(world, host, CountryId(s.owner), z))).collect();
        for observer in &sides {
            for target in &sides {
                if !at_war(observer.owner, target.owner)
                    || (observer.fighters() == 0 && target.fighters() == 0)
                    || detection.get(&observer.owner).copied().unwrap_or(0.0) <= 0.0
                        && detection.get(&target.owner).copied().unwrap_or(0.0) <= 0.0
                {
                    continue;
                }
                let planes =
                    target.fighters_as.saturating_add(target.fighters_int).saturating_add(target.cas).saturating_add(target.bombers);
                if planes > 0 {
                    intel_contacts.push((observer.owner, target.owner, planes));
                }
            }
        }
        let groups = sides
            .iter()
            .map(|s| air_combat::SideGroups {
                owner: s.owner,
                groups: vec![
                    air_combat::ModelGroup { role: air_combat::GroupRole::AirSuperiority, planes: s.fighters_as, stats: s.stats[0] },
                    air_combat::ModelGroup { role: air_combat::GroupRole::Interception, planes: s.fighters_int, stats: s.stats[0] },
                    air_combat::ModelGroup { role: air_combat::GroupRole::CloseAirSupport, planes: s.cas, stats: s.stats[1] },
                    air_combat::ModelGroup { role: air_combat::GroupRole::Bomber, planes: s.bombers, stats: s.stats[2] },
                ],
            })
            .collect::<Vec<_>>();
        let completion = air_combat::mission_disruption(
            &groups,
            &combat_defines,
            false,
            at_war,
            |a, b| host.is_ally(world, CountryId(a), CountryId(b)),
            |owner| detection.get(&owner).copied().unwrap_or(0.0),
        );
        for (&(owner, index), &factor) in &completion {
            completion_by_role
                .insert((z, owner, if index == 2 { AirWingType::CAS as u8 } else { AirWingType::StrategicBomber as u8 }), factor);
        }
        let settled = if let Some(hour) = air_hour_now(world) {
            air_combat::settle_one_with_completion(
                z,
                hour,
                &sides,
                at_war,
                &combat_defines,
                |owner| detection.get(&owner).copied().unwrap_or(0.0),
                &completion,
                |a, b| contacts.reach(z, CountryId(a), b),
            )
        } else {
            air_combat::settle_with_completion(
                z,
                world.day,
                &sides,
                at_war,
                &combat_defines,
                |owner| detection.get(&owner).copied().unwrap_or(0.0),
                &completion,
                |a, b| contacts.reach(z, CountryId(a), b),
            )
        };
        for side in &sides {
            host.trace_air_combat_settlement(world, CountryId(side.owner), &|| {
                format!(
                    "path=anonymous day={} hour={:?} zone={z} owner={} sides={sides:?} detection={detection:?} completion={completion:?} settled={settled:?} damage_scale={} damage_stats_mult={} hp_per_defence={} multiplane_cap={} escort_factor={} final_damage_planes={} final_damage_scale={} final_damage_planes_factor={} hours_delay={}",
                    world.day,
                    air_hour_now(world),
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
        let firepower: Vec<(u16, f64)> = sides
            .iter()
            .map(|s| {
                (
                    s.owner,
                    s.fighters() as f64 * s.stats[0].attack as f64
                        + s.cas as f64 * s.stats[1].attack as f64
                        + s.bombers as f64 * s.stats[2].attack as f64,
                )
            })
            .collect();
        for l in settled {
            let ic = (l.fighters as i64 * EquipmentType::Fighter.ic_cost()
                + l.cas as i64 * EquipmentType::Cas.ic_cost()
                + l.bombers as i64 * EquipmentType::Bomber.ic_cost()) as f64
                / 100.0;
            air_kills.push((l.owner, ic, firepower.iter().copied().filter(|&(c, _)| at_war(c, l.owner)).collect::<Vec<_>>()));
            losses.push((z, l));
        }
    }
    for (victim, ic, shooters) in air_kills {
        record_air_kill_score(world, host, victim, ic, &shooters);
    }
    let eligible_ids: BTreeSet<_> = lease_sorties.iter().map(|row| row.0).collect();
    for (z, l) in losses {
        let c = l.owner as usize;
        world.pools.debit_floored(Asset::Fighters, c, aoww_types::cast::to_i32(l.fighters));
        world.pools.debit_floored(Asset::Cas, c, aoww_types::cast::to_i32(l.cas));
        #[cfg(feature = "test-support")]
        let bomber_before = world.pools.bombers.get(c).copied().unwrap_or(0);
        world.pools.debit_floored(Asset::Bombers, c, aoww_types::cast::to_i32(l.bombers));
        #[cfg(feature = "test-support")]
        {
            aoww_air_combat::loss_witness::record_bomber_loss(
                world as *const World as usize,
                l.owner,
                aoww_types::cast::to_u32(bomber_before.saturating_sub(world.pools.bombers.get(c).copied().unwrap_or(0)).max(0)),
            );
        }
        for (kind, n) in [(AirWingType::Fighter, l.fighters), (AirWingType::CAS, l.cas), (AirWingType::StrategicBomber, l.bombers)] {
            let fighting = |w: &&mut AirWing| {
                eligible_ids.contains(&w.id)
                    && w.owner == l.owner
                    && w.target_zone == Some(z)
                    && (if kind == AirWingType::StrategicBomber { w.is_raiding_bomber() } else { w.combat_role() == Some(kind) })
            };
            air_combat::take_sortie_planes(world.air.wings.iter_mut().filter(fighting), n);
        }
    }
    world.air.wings.retain(|w| w.count > 0);
    reconcile_air_wing_names(world);
    let completion = world
        .air
        .wings
        .iter()
        .filter(|w| eligible_ids.contains(&w.id))
        .filter_map(|w| completion_by_role.get(&(w.target_zone?, w.owner, w.wing_type as u8)).map(|&factor| (w.id, factor)))
        .collect::<Vec<_>>();
    world.air.hour_runtime.mission_completion.extend(completion);
    for (observer, target, planes) in intel_contacts {
        host.record_air_combat_intel(world, observer, target, planes);
    }
    reconcile_carrier_air_wings(world, host);
    if let Err(e) = synchronize_aircraft_service(world, host) {
        host.diag(&format!("aircraft reconciliation refused: {e}"));
    }
    let wing_xp: Vec<_> = lease_credit.iter().map(|&(id, owner, zone, _, flown, _)| (id, owner, zone, flown)).collect();
    award_air_combat_wing_xp(world, host, &wing_xp, &accepted_zones);
    for (wing, owner, zone, kind, planes, _) in lease_credit {
        if accepted_zones.contains(&zone) {
            let delta = air_hour_lease_delta(world, wing, CountryId(owner), planes);
            if let Some(budget) = lease_origins.get(&wing) {
                award_aircraft_origin_flight(world, host, CountryId(owner), kind, delta, planes, budget);
            }
        }
    }
    host.reconcile_lend_lease_origins(world);
    ace_combat_outcomes_with_contacts(world, host, &sorties, &|z, a, b| contacts.allows(z, a, b));
    host.settle_air_unit_mastery(world, mastery, &contacts, &accepted_zones);
}

pub fn step_air(w: &mut World, host: &dyn NavalAirHost) {
    prepare_air_flights_day(w, host);
    refresh_air_operation_presence(w, host);
}

/// Regional air operations: air base capacity & overcrowding, mission efficiency,
/// zone air superiority calculation, CAS ground attack presence, and strategic bombing.
/// What is left of the damage strategic bombers do to a state of `owner`, after its
/// `air_strategic_bomber_defence_factor` (never below zero).
pub fn bomber_defence_scale(w: &World, owner: CountryId) -> f64 {
    aoww_air_service::wing_policy::bomber_defence_scale(
        w.countries.country_mods.get(owner.index()).map_or(0.0, |m| m.air_strategic_bomber_defence),
    )
}

/// Whether `owner` holds a state in air zone `zone` (its home region for `air_home_defence_factor`).
pub fn air_zone_is_home(w: &World, _host: &dyn NavalAirHost, zone: u16, owner: CountryId) -> bool {
    w.st.states
        .iter()
        .enumerate()
        .any(|(s, st_def)| crate::state_holder(w, s) == owner && w.st.prov_air_zone.get(st_def.capital as usize).copied() == Some(zone))
}

pub fn refresh_air_operation_presence(w: &mut World, host: &dyn NavalAirHost) {
    let _ = assess_and_commit_air_operation_presence(w, host);
}

/// Search-phase assessments remain valid while only mission_efficiency and
/// derived zone presence change. Never retain them across combat or orders.
pub fn refresh_air_operation_presence_with_assessments(w: &mut World, host: &dyn NavalAirHost, assessments: &[AirMissionAssessment]) {
    let _ = commit_air_operation_presence(w, host, assessments);
}

pub fn refresh_air_presence_and_resolve_strikes(w: &mut World, host: &dyn NavalAirHost) {
    let inputs = assess_and_commit_air_operation_presence(w, host);
    resolve_air_operation_strikes(w, host, inputs);
}

pub fn assess_and_commit_air_operation_presence(w: &mut World, host: &dyn NavalAirHost) -> AirOperationStrikeInputs {
    // Assess before mutating recovery progress: sorties, mission effects
    // and combat must all use the same day's coverage/weather/readiness.
    let assessments = match air_hour_now(w) {
        Some(h) => air_mission_assessment_batch_at(w, host, h),
        None => air_mission_assessment_batch(w, host),
    };
    commit_air_operation_presence(w, host, &assessments)
}

pub fn commit_air_operation_presence(
    world: &mut World,
    host: &dyn NavalAirHost,
    assessments: &[AirMissionAssessment],
) -> AirOperationStrikeInputs {
    assert_eq!(assessments.len(), world.air.wings.len());
    let nz = world.st.num_air_zones;
    let nc = world.st.n_countries;
    let ns = world.st.states.len();
    // Native airframes carry their superiority power in the stat (small
    // fighters 1, quad engines 0) and the wiki's type table confirms the
    // stat is the power itself, never `1 + stat`. Airframes without the
    // value keep the fighter baseline 1.0; the type table is not in the data.
    let superiority: BTreeMap<_, _> = world
        .air
        .wings
        .iter()
        .zip(assessments)
        .filter(|(w, a)| {
            w.wing_type == AirWingType::Fighter
                && a.blocked.is_none()
                && matches!(w.mission, AirMission::AirSuperiority | AirMission::Interception)
                && w.target_zone.is_some_and(|tz| (tz as usize) < nz)
        })
        .map(|(w, _)| (w.id, air_wing_superiority_power(world, host, w)))
        .collect();
    let strike_filter = &world.air.hour_runtime.strike_filter;

    // 2. Mission efficiency and zone presence collection
    // Few wings fly, so the fighters, bombers and logistics strikes are summed sparsely by
    // (zone, country); the CAS and bomber tables the battles read are reused, cleared.
    let mut zone_fighters: std::collections::BTreeMap<(usize, usize), i32> = std::collections::BTreeMap::new();
    let mut zone_bombers_flying: std::collections::BTreeMap<(usize, usize), i32> = std::collections::BTreeMap::new();
    let mut zone_logistics_strikes: std::collections::BTreeMap<(usize, usize), i32> = std::collections::BTreeMap::new();
    let mut zone_port_strikes: std::collections::BTreeMap<(usize, usize), i32> = std::collections::BTreeMap::new();
    let mut zone_naval_strikes: std::collections::BTreeMap<(usize, usize), i32> = std::collections::BTreeMap::new();
    let mut zone_cas_presence = std::mem::take(&mut world.war.zones.cas);
    let mut zone_bombers_presence = std::mem::take(&mut world.war.zones.bombers);
    for table in [&mut zone_cas_presence, &mut zone_bombers_presence] {
        table.resize(nz, Vec::new());
        for row in table.iter_mut() {
            row.clear();
            row.resize(nc, 0);
        }
    }

    for (w, assessment) in world.air.wings.iter_mut().zip(assessments) {
        let eff = assessment.efficiency;
        w.mission_efficiency = eff;
        if assessment.blocked.is_some() {
            continue;
        }
        // Only a wing flying a mission over a region accrues days there;
        // on standby (no mission or no target) its progress is kept.
        let strike_allowed = strike_filter.as_ref().is_none_or(|ids| ids.contains(&w.id));

        if let Some(tz) = w.target_zone {
            let z = tz as usize;
            if z < nz {
                let effective_count = aoww_types::cast::to_i32(air_combat::sortie_planes(w.count, eff));
                match (w.wing_type, w.mission) {
                    (AirWingType::Fighter, AirMission::AirSuperiority) => {
                        *zone_fighters.entry((z, w.owner as usize)).or_default() += aoww_types::cast::f64_to_i32(
                            (effective_count as f64 * superiority.get(&w.id).copied().unwrap_or(1.0)).round().clamp(0.0, i32::MAX as f64),
                        );
                    }
                    (AirWingType::Fighter, AirMission::Interception) => {
                        *zone_fighters.entry((z, w.owner as usize)).or_default() += aoww_types::cast::f64_to_i32(
                            ((effective_count / 2) as f64 * superiority.get(&w.id).copied().unwrap_or(1.0))
                                .round()
                                .clamp(0.0, i32::MAX as f64),
                        );
                    }
                    (_, AirMission::CloseAirSupport) => {
                        if let Some(cell) = zone_cas_presence.get_mut(z).and_then(|r| r.get_mut(w.owner as usize)) {
                            *cell += effective_count;
                        }
                    }
                    (_, AirMission::StrategicBombing) => {
                        if let Some(cell) = zone_bombers_presence.get_mut(z).and_then(|r| r.get_mut(w.owner as usize)) {
                            *cell += effective_count;
                        }
                        if strike_allowed {
                            *zone_bombers_flying.entry((z, w.owner as usize)).or_default() += effective_count;
                        }
                    }
                    (_, AirMission::LogisticsStrike) if strike_allowed => {
                        *zone_logistics_strikes.entry((z, w.owner as usize)).or_default() += effective_count;
                    }
                    (_, AirMission::PortStrike) if strike_allowed => {
                        *zone_port_strikes.entry((z, w.owner as usize)).or_default() += effective_count;
                    }
                    (_, AirMission::NavalStrike) if strike_allowed => {
                        *zone_naval_strikes.entry((z, w.owner as usize)).or_default() += effective_count;
                    }
                    _ => {}
                }
            }
        }
    }

    // 3. Zone Air Superiority
    if rayon::current_num_threads() > 1 && aoww_types::parallel::AIR_SUPERIORITY_ZONES.open(zone_fighters.len()) {
        use rayon::iter::{IntoParallelRefIterator, ParallelIterator};
        let keys: Vec<(usize, usize)> = zone_fighters.keys().copied().collect();
        let reductions: Vec<i32> = keys
            .par_iter()
            .map(|&(z, c)| enemy_aa_superiority_reduction(world, CountryId(aoww_types::cast::to_u16(c)), aoww_types::cast::to_u16(z)))
            .collect();
        for ((_, planes), red) in zone_fighters.iter_mut().zip(reductions) {
            *planes = planes.saturating_sub(red).max(0);
        }
    } else {
        for (&(z, c), planes) in &mut zone_fighters {
            *planes = planes
                .saturating_sub(enemy_aa_superiority_reduction(world, CountryId(aoww_types::cast::to_u16(c)), aoww_types::cast::to_u16(z)))
                .max(0);
        }
    }
    world.war.zones.air_superiority.resize(nz, None);
    if zone_fighters.is_empty() {
        world.war.zones.air_superiority.fill(None);
    } else {
        for z in 0..nz {
            let mut best_c = NONE;
            let mut best_f = 0i32;
            let mut second_f = 0i32;
            // Countries in order; those with no fighters here change nothing.
            for (&(_, c), &f) in zone_fighters.range((z, 0)..(z + 1, 0)) {
                if f > best_f {
                    second_f = best_f;
                    best_f = f;
                    best_c = aoww_types::cast::to_u16(c);
                } else if f > second_f {
                    second_f = f;
                }
            }
            if let Some(slot) = world.war.zones.air_superiority.get_mut(z) {
                if best_f >= 50 && (best_f * 10 > second_f * 15 || second_f == 0) {
                    let ratio = aoww_types::cast::to_u16(((best_f * 100) / (best_f + second_f).max(1)).max(0));
                    *slot = Some((best_c, ratio));
                } else {
                    *slot = None;
                }
            }
        }
    }

    // 4. Update zone CAS and bombers
    world.war.zones.cas = zone_cas_presence;
    world.war.zones.bombers = zone_bombers_presence;
    AirOperationStrikeInputs {
        zones: nz,
        states: ns,
        bombers: zone_bombers_flying,
        logistics: zone_logistics_strikes,
        ports: zone_port_strikes,
        naval: zone_naval_strikes,
    }
}

pub fn resolve_air_operation_strikes(w: &mut World, host: &dyn NavalAirHost, inputs: AirOperationStrikeInputs) {
    let AirOperationStrikeInputs {
        zones: nz,
        states: ns,
        bombers: zone_bombers_flying,
        logistics: zone_logistics_strikes,
        ports: zone_port_strikes,
        naval: zone_naval_strikes,
    } = inputs;

    if zone_bombers_flying.is_empty() && zone_port_strikes.is_empty() && zone_logistics_strikes.is_empty() {
        for (&(z, c), &attackers) in &zone_naval_strikes {
            crate::port_strike::naval_strike(w, host, z, CountryId(aoww_types::cast::to_u16(c)), attackers);
        }
        crate::kamikaze::kamikaze_strikes(w, host);
        return;
    }

    // The states of each air zone, in state order (the bombing and the logistics strikes below pick
    // among a zone's enemy states).
    let mut zone_states: Vec<Vec<usize>> = vec![Vec::new(); nz];
    for s_idx in 0..ns {
        if let Some(&z) = w.st.state_air_zone.get(s_idx)
            && let Some(bucket) = zone_states.get_mut(z as usize)
        {
            bucket.push(s_idx);
        }
    }

    // 5. Strategic Bombing, by zone and then country
    let mut enemy_states = Vec::new();
    for (&(z, c), &bombers) in &zone_bombers_flying {
        {
            if bombers > 0 {
                enemy_states.clear();
                for &s_idx in zone_states.get(z).into_iter().flatten() {
                    let owner = crate::state_holder(w, s_idx);
                    if owner != NONE
                        && w.wars.at_war(aoww_types::cast::to_u16(c), owner)
                        && air_strike_reaches_state(
                            w,
                            host,
                            CountryId(aoww_types::cast::to_u16(c)),
                            aoww_types::cast::to_u16(z),
                            AirMission::StrategicBombing,
                            s_idx,
                        )
                    {
                        enemy_states.push(s_idx);
                    }
                }
                if let Some(&target_idx) = enemy_states.get((w.day as usize + z) % enemy_states.len().max(1)) {
                    state_aa_strike_losses(
                        w,
                        host,
                        CountryId(aoww_types::cast::to_u16(c)),
                        aoww_types::cast::to_u16(z),
                        AirMission::StrategicBombing,
                        target_idx,
                    );
                    let strat_factor =
                        (1.0 + w.countries.country_mods.get(c).map_or(0.0, |m| m.air_strategic_bomber_bombing_factor as f64)).max(0.0);
                    let bombing = air_strike_strength(
                        w,
                        host,
                        CountryId(aoww_types::cast::to_u16(c)),
                        aoww_types::cast::to_u16(z),
                        AirMission::StrategicBombing,
                        target_idx,
                    ) * state_bombing_damage_multiplier(w, target_idx)
                        * strat_factor
                        * bomber_defence_scale(w, CountryId(crate::state_holder(w, target_idx)));
                    if bombing > 0.0
                        && let Some(cap) = w.st.states.get(target_idx).map(|s| s.capital as usize)
                    {
                        award_air_ground_target(
                            w,
                            host,
                            CountryId(aoww_types::cast::to_u16(c)),
                            AirMission::StrategicBombing,
                            cap,
                            f64::INFINITY,
                            None,
                        );
                    }
                    let window = if air_hour_now(w).is_some() { air_combat_interval(w, AirMission::StrategicBombing) as f64 } else { 24.0 };
                    let outcome = strategic_bombing_outcome(w, host, target_idx, bombing, window);
                    record_bombing_score(w, host, aoww_types::cast::to_u16(c), crate::state_holder(w, target_idx), outcome.actual_damage);
                }
            }
        }
    }

    // Logistics strikes select one enemy state and, when it has one, one
    // controlled supply hub in that state. Reachable physical batches use
    // their current logistics payload after state-AA losses. Direct
    // disruption is independent of train losses; train damage is reduced
    // by the node's existing disruption. Fractional losses carry by owner.
    for (&(z, c), &attackers) in &zone_port_strikes {
        if let Some(states) = zone_states.get(z) {
            crate::port_strike::port_strike(w, host, z, CountryId(aoww_types::cast::to_u16(c)), attackers, states);
        }
    }
    for (&(z, c), &attackers) in &zone_naval_strikes {
        crate::port_strike::naval_strike(w, host, z, CountryId(aoww_types::cast::to_u16(c)), attackers);
    }
    crate::kamikaze::kamikaze_strikes(w, host);
    let mut truck_supply_changed = false;
    let mut nodes = Vec::new();
    for (&(z, c), &attackers) in &zone_logistics_strikes {
        {
            if attackers <= 0 {
                continue;
            }
            enemy_states.clear();
            enemy_states.extend(zone_states.get(z).into_iter().flatten().copied().filter(|&s| {
                crate::state_holder(w, s) != NONE
                    && w.wars.at_war(aoww_types::cast::to_u16(c), crate::state_holder(w, s))
                    && air_strike_reaches_state(
                        w,
                        host,
                        CountryId(aoww_types::cast::to_u16(c)),
                        aoww_types::cast::to_u16(z),
                        AirMission::LogisticsStrike,
                        s,
                    )
            }));
            let Some(&target) = enemy_states.get((w.day as usize + z) % enemy_states.len().max(1)) else {
                continue;
            };
            state_aa_strike_losses(
                w,
                host,
                CountryId(aoww_types::cast::to_u16(c)),
                aoww_types::cast::to_u16(z),
                AirMission::LogisticsStrike,
                target,
            );
            let attack = air_strike_strength(
                w,
                host,
                CountryId(aoww_types::cast::to_u16(c)),
                aoww_types::cast::to_u16(z),
                AirMission::LogisticsStrike,
                target,
            );
            if attack <= 0.0 {
                continue;
            }
            if let Some(cap) = w.st.states.get(target).map(|s| s.capital as usize) {
                award_air_ground_target(
                    w,
                    host,
                    CountryId(aoww_types::cast::to_u16(c)),
                    AirMission::LogisticsStrike,
                    cap,
                    f64::INFINITY,
                    None,
                );
            }
            let victim = crate::state_holder(w, target) as usize;
            nodes.clear();
            nodes.extend(w.st.states.get(target).into_iter().flat_map(|s| s.provinces.iter()).map(|&p| p as usize).filter(|&p| {
                aoww_world::helpers::supply_hub_level(w, aoww_types::cast::to_u32(p)) > 0
                    && w.controller.get(p).copied() == Some(aoww_types::CountryId(aoww_types::cast::to_u16(victim)))
            }));
            let node = nodes.get((w.day as usize + z) % nodes.len().max(1)).copied();
            let disruption = node.and_then(|p| w.logistics.supply_disruption.get(p).copied()).unwrap_or(0);
            let held = node.map_or(0, |p| host.live_hub_trucks_at(w, aoww_types::cast::to_u32(p)));
            let random_roll = if let Some(p) = node
                && held > 0
            {
                let salt = air_hour_now(w).unwrap_or(w.day as u64 * 24) ^ ((p as u64) << 17) ^ ((c as u64) << 33);
                aces::roll(Stream::AirMission, w.day, salt, 0x715_0C5)
            } else {
                0.0
            };
            let train_damage_factor = logistics_train_disruption_factor(disruption, &w.st.defines);
            let outcome = aoww_air_combat::settle_logistics_strike(&aoww_air_combat::LogisticsStrikeInputs {
                attack,
                direct_disruption_factor: w.st.defines.air_logistics_direct_disruption_damage_factor,
                disruption_scale: DISRUPTION_SCALE,
                has_node: node.is_some(),
                held_trucks: held as i64,
                truck_max: w.st.defines.bombing.truck_max,
                truck_damage: w.st.defines.bombing.truck_damage,
                truck_infra_spill: w.st.defines.bombing.truck_infra_spill,
                no_truck_disruption: w.st.defines.bombing.no_truck_disruption,
                random_roll,
                train_damage_factor,
                air_logistics_train_damage_factor: w.st.defines.air_logistics_train_damage_factor,
            });
            if let Some(p) = node {
                w.logistics.add_supply_disruption(p, outcome.direct_disruption);
                if outcome.truck_losses > 0 {
                    truck_supply_changed |=
                        host.loss_hub_trucks(w, aoww_types::cast::to_u32(p), aoww_types::cast::to_u32(outcome.truck_losses.max(0))) > 0;
                }
                if outcome.infra_spill > 0.0 {
                    logistics_infrastructure_damage(w, host, target, aoww_types::cast::to_u32(p), outcome.infra_spill);
                }
                if outcome.extra_disruption > 0 {
                    w.logistics.add_supply_disruption(p, outcome.extra_disruption);
                }
            }
            let added = outcome.train_damage_added;
            host.spill_logistics_railway_damage(w, target, CountryId(aoww_types::cast::to_u16(victim)), w.day, z, added);
            let losses = w.logistics.carry_train_loss(victim, added);
            let losses = aoww_types::cast::to_i64(losses.min(i64::MAX as u64));
            host.take_train_stock(w, CountryId(aoww_types::cast::to_u16(victim)), losses);
        }
    }
    if truck_supply_changed {
        host.refresh_nuclear_supply(w);
    }
}

/// The vanilla direct-disruption rule lowers train damage twice: by a linear
/// floor curve and by the smoothing/mitigation curve. Disruption is stored in
/// hundredths to keep the saved simulation state deterministic.
pub fn logistics_train_disruption_factor(disruption: u32, defines: &Defines) -> f32 {
    let disruption = disruption as f32 / DISRUPTION_SCALE as f32;
    let max_considered = defines.air_logistics_max_disruption_damage_to_consider.max(0.0);
    let linear = if max_considered > 0.0 {
        let ratio = (disruption / max_considered).clamp(0.0, 1.0);
        1.0 + (defines.air_logistics_disruption_min_damage_factor.clamp(0.0, 1.0) - 1.0) * ratio
    } else {
        1.0
    };
    let smoothing = defines.air_logistics_train_damage_disruption_smoothing.max(0.0);
    let denominator = smoothing + disruption * defines.air_logistics_train_damage_disruption_mitigation.max(0.0);
    let smooth = if denominator > 0.0 { smoothing / denominator } else { 1.0 };
    (linear * smooth).clamp(0.0, 1.0)
}
