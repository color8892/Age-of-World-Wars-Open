//! Conserved physical mine fields in millionths (v165).
//! Pure field/carry/voyage allocation and validation live in `aoww_navy::naval_mines`.
use crate::NavalAirHost;
use crate::air_navy::navy_ops::update_naval_operations;
use crate::air_operations::air_mission_assessment_at;
use crate::aircraft_designs::{aircraft_batch_reaches, aircraft_model_stat_for};
use crate::aircraft_service::{SortieSource, aircraft_sortie_batches};
use crate::carrier_aircraft::reconcile_carrier_air_wings;
use crate::naval_navigation::naval_order_zone;
use aoww_data::map::ProvKind;
use aoww_navy::naval_condition::ShipCondition;
pub use aoww_navy::naval_mines::{MINE_MICRO, MineVoyage, NavalMineRuntime, mine_allocate, mine_daily_micro, mine_roll};
use aoww_navy::naval_ship_combat::CombatShip;
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::{CountryId, NONE};
use aoww_world::World;
use aoww_world::types::{AirMission, NavalMission};
use std::collections::{BTreeMap, BTreeSet};

/// Called only by actual positive navigation work, never by a mission tag
/// or a province snapshot which misses movement within a long edge.
pub fn record_naval_mine_movement(w: &mut World, ship: u64, owner: CountryId, hour: u64, from: u32, to: u32) {
    let zones = [from, to].map(|p| {
        if w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea) {
            w.st.prov_sea_zone.get(p as usize).copied().unwrap_or(NONE)
        } else {
            NONE
        }
    });
    w.naval.mine_runtime.record_voyage(ship, owner.raw(), hour, &zones);
}

pub fn validate_naval_mine_runtime(world: &World) -> bool {
    let r = &world.naval.mine_runtime;
    r.validate(
        world.st.n_countries,
        world.st.num_sea_zones,
        mine_daily_micro(world.st.defines.naval_mines.capacity),
        world.day as u64 * 24 + 24,
    ) && r.carries.iter().all(|c| match c.kind {
        0 => world.naval.runtime.ship(ShipId(c.actor)).is_some_and(|s| s.owner == c.owner && s.status != ShipStatus::Sunk && s.hp > 0.0),
        1 => world.air.wings.iter().any(|w| w.id as u64 == c.actor && w.owner == c.owner),
        2 => r.fields.iter().any(|f| f.owner == c.owner && f.zone as u64 == c.actor),
        _ => false,
    }) && r
        .voyages
        .iter()
        .all(|v| world.naval.runtime.ship(ShipId(v.ship)).is_some_and(|s| s.owner == v.owner && s.status != ShipStatus::Sunk && s.hp > 0.0))
}

/// An actor may sink or change ownership after the mine phase. Remove its
/// stale carry immediately while retaining future movement receipts of
/// still-valid real actors; the next hour is not a save-repair boundary.
pub fn reconcile_naval_mine_runtime(world: &mut World) {
    settle_mine_receipts(aoww_world::split_air_naval_settlement(world).1);
}

pub fn settle_mine_receipts(view: aoww_world::MineSettlement<'_>) {
    let aoww_world::MineSettlement { wings: roster, ships, alive, mines: mine } = view;
    if mine.carries.is_empty() && mine.voyages.is_empty() {
        return;
    }
    // ShipRuntime is already keyed by stable id. Do not rebuild a map
    // of every ship in the world just to check a few live receipts.
    let live = |id, owner| ships.ship(ShipId(id)).is_some_and(|s| s.status != ShipStatus::Sunk && s.hp > 0.0 && s.owner == owner);
    let mut wings = None;
    mine.carries.retain(|c| {
        alive.get(c.owner as usize) == Some(&true)
            && match c.kind {
                0 => live(c.actor, c.owner),
                1 => {
                    wings
                        .get_or_insert_with(|| {
                            roster.iter().filter(|w| w.count > 0).map(|w| (u64::from(w.id), w.owner)).collect::<BTreeMap<_, _>>()
                        })
                        .get(&c.actor)
                        == Some(&c.owner)
                }
                2 => mine.fields.binary_search_by_key(&(c.actor, c.owner), |f| (u64::from(f.zone), f.owner)).is_ok(),
                _ => false,
            }
    });
    mine.voyages.retain(|v| live(v.ship, v.owner));
}

/// Approved independent daily mine production is divided across 24 hours.
/// Native defines supply magnitudes, not the project hourly schedule or
/// its once-per-sailing-vessel density-scaled maximum 5% contact policy.
pub fn advance_naval_mines(world: &mut World, host: &dyn NavalAirHost, hour: u64) {
    if world.naval.mine_runtime.last_hour.is_some_and(|h| h >= hour) {
        return;
    }
    let has_mine_fleets =
        world.naval.fleet_registry.fleets.iter().any(|f| matches!(f.mission, NavalMission::MineLaying | NavalMission::MineSweeping));
    let has_mine_wings = world.air.wings.iter().any(|w| matches!(w.mission, AirMission::NavalMineLaying | AirMission::NavalMineSweeping));
    if !has_mine_fleets
        && !has_mine_wings
        && world.naval.mine_runtime.fields.is_empty()
        && !world.naval.mine_runtime.voyages.iter().any(|v| v.hour == hour)
    {
        if !world.naval.mine_runtime.carries.is_empty() {
            world.naval.mine_runtime.carries.retain(|c| {
                world.alive.get(c.owner as usize) == Some(&true)
                    && match c.kind {
                        0 => world
                            .naval
                            .runtime
                            .ship(ShipId(c.actor))
                            .is_some_and(|s| s.owner == c.owner && s.status != ShipStatus::Sunk && s.hp > 0.0),
                        1 => world.air.wings.iter().any(|w| w.id as u64 == c.actor && w.owner == c.owner && w.count > 0),
                        _ => false,
                    }
            });
        }
        if !world.naval.mine_runtime.voyages.is_empty() {
            world.naval.mine_runtime.voyages.retain(|v| v.hour > hour);
        }
        if world.naval.mine_runtime != NavalMineRuntime::default() {
            world.naval.mine_runtime.last_hour = Some(hour);
        }
        return;
    }
    // Mine work uses this hour's already-paid fleet fuel buffer and the
    // existing mission evaluator; no stale previous-hour full efficiency.
    update_naval_operations(world, host, false);
    world.naval.mine_runtime.fields.retain(|f| world.alive.get(f.owner as usize) == Some(&true));
    world.naval.mine_runtime.carries.retain(|c| {
        world.alive.get(c.owner as usize) == Some(&true)
            && match c.kind {
                0 => world
                    .naval
                    .runtime
                    .ship(ShipId(c.actor))
                    .is_some_and(|s| s.owner == c.owner && s.status != ShipStatus::Sunk && s.hp > 0.0),
                1 => world.air.wings.iter().any(|w| w.id as u64 == c.actor && w.owner == c.owner && w.count > 0),
                2 => world.naval.mine_runtime.fields.iter().any(|f| f.owner == c.owner && f.zone as u64 == c.actor),
                _ => false,
            }
    });
    let rules = world.st.defines.naval_mines.clone();
    let capacity = mine_daily_micro(rules.capacity);
    // Only inspect requested rows. Both loops read the same matrix, but
    // a later hour can have a different set of relations.
    let mut rows = Vec::new();
    let mut at_war_any = |owner: u16| {
        let n = world.st.n_countries;
        if usize::from(owner) >= n {
            return false;
        }
        if rows.is_empty() {
            rows.resize(n, None);
        }
        rows.get_mut(usize::from(owner))
            .is_some_and(|row| *row.get_or_insert_with(|| (0..n).any(|other| world.wars.at_war(owner, aoww_types::cast::to_u16(other)))))
    };
    // Input production is frozen in real actor order. One actor has one
    // action budget, with no duplicate use for each hostile source field.
    let mut production = BTreeMap::<(u8, u64, u16, u8), BTreeMap<u16, f64>>::new();
    if has_mine_fleets {
        let mut weather = None;
        let mut design_cache: std::collections::HashMap<(u16, &str, Option<(&str, &str)>), Option<_>> = std::collections::HashMap::new();
        for fleet in &world.naval.fleet_registry.fleets {
            let action = match fleet.mission {
                NavalMission::MineLaying => 0,
                NavalMission::MineSweeping => 1,
                _ => continue,
            };
            if fleet.mission_efficiency == 0
                || world.alive.get(fleet.owner as usize) != Some(&true)
                || action == 0 && !at_war_any(fleet.owner)
            {
                continue;
            }
            let Some(zone) = naval_order_zone(world, fleet).filter(|z| Some(*z) == fleet.target_zone) else {
                continue;
            };
            let Some(&id) = world.naval.fleets.get(&fleet.id) else {
                continue;
            };
            let Some(fleet_record) = world.naval.runtime.fleet(id) else {
                continue;
            };
            for &ship_id in &fleet_record.members {
                let Some(ship) = world.naval.runtime.ship(ShipId(ship_id)) else {
                    continue;
                };
                if ship.fleet != Some(id)
                    || ship.owner != fleet.owner
                    || ship.status != ShipStatus::Available
                    || ship.hp <= 0.0
                    || host.raid_ship_busy(world, ship.id.0)
                    || crate::naval_condition::naval_ship_in_chase(world, ship.id.0)
                {
                    continue;
                }
                let design_key = (ship.owner, ship.hull.as_str(), ship.variant.as_ref().map(|v| (v.0.as_str(), v.1.as_str())));
                let Some(design) = design_cache
                    .entry(design_key)
                    .or_insert_with(|| crate::naval_construction::designs::shared_service_design(world, ship).ok())
                    .as_deref()
                else {
                    continue;
                };
                let mut combat = CombatShip::from_shared_design(ship, &world.st.naval_catalog, design);
                if let Some(snapshot) = world.naval.equipment_snapshots.get(&ship.id.0) {
                    combat.stats.apply_equipment_bonus(&snapshot.combined_bonus());
                }
                crate::naval_ships::naval_country_modifiers(world, host, &mut combat);
                let weather = weather.get_or_insert_with(|| crate::naval_ships::naval_weather_modifiers(world));
                if let Some(&effects) = weather.get(zone as usize) {
                    crate::naval_ships::apply_naval_weather(&mut combat, effects);
                }
                let stat = if action == 0 { combat.stats.mines_planting } else { combat.stats.mines_sweeping };
                // Native NAVAL_DOMINANCE_MINES_*_BONUS: the fleet's owner holding
                // naval dominance in the target region works 20% faster. Air
                // mine wings keep their own NAir rates without the naval bonus.
                let dominance = if action == 0 { rules.dominance_planting } else { rules.dominance_sweeping };
                let dominance =
                    if world.war.zones.naval_supremacy.get(zone as usize).copied().flatten().is_some_and(|(c, _)| c == ship.owner) {
                        dominance.max(0.0)
                    } else {
                        0.0
                    };
                let fleet_factor = if action == 0 {
                    1.0 + world.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.mines_planting_by_fleets_factor as f64)
                } else {
                    1.0 + world.countries.country_mods.get(ship.owner as usize).map_or(0.0, |m| m.mines_sweeping_by_fleets_factor as f64)
                };
                let rate = stat.max(0.0) as f64
                    * if action == 0 { rules.laying } else { rules.sweeping }
                    * (1.0 + dominance)
                    * (fleet.mission_efficiency as f64 / 100.0).clamp(0.0, 1.0)
                    * fleet_factor.max(0.0);
                if rate.is_finite() && rate > 0.0 {
                    production.entry((0, ship.id.0, ship.owner, action)).or_default().insert(zone, rate);
                }
            }
        }
    }
    if has_mine_wings {
        let mut wings: Vec<_> =
            world.air.wings.iter().filter(|w| matches!(w.mission, AirMission::NavalMineLaying | AirMission::NavalMineSweeping)).collect();
        wings.sort_by_key(|w| w.id);
        let mut src = None;
        for wing in wings {
            let action = match wing.mission {
                AirMission::NavalMineLaying => 0,
                AirMission::NavalMineSweeping => 1,
                _ => continue,
            };
            if world.alive.get(wing.owner as usize) != Some(&true) || action == 0 && !at_war_any(wing.owner) {
                continue;
            }
            let src: &_ = src.get_or_insert_with(|| SortieSource::new(world, host));
            let assessment = air_mission_assessment_at(world, host, wing, hour);
            if assessment.blocked.is_some() {
                continue;
            }
            let Some(flight) = world
                .air
                .wing_flights
                .iter()
                .find(|f| f.wing == wing.id && f.owner == wing.owner && f.last_day == Some(world.day) && f.mission == wing.mission)
            else {
                continue;
            };
            let Ok(batches) = aircraft_sortie_batches(
                world,
                host,
                &world.air.air_service.aircraft_service,
                src,
                wing,
                assessment.sorties.min(flight.sorties),
                assessment.efficiency,
            ) else {
                continue;
            };
            let sea: Vec<_> = world
                .st
                .prov_sea_zone
                .iter()
                .enumerate()
                .filter(|(p, z)| {
                    **z != NONE
                        && world.st.map.defs.get(*p).is_some_and(|d| d.kind == ProvKind::Sea)
                        && world.st.sea_zone_air_zone.get(**z as usize).copied() == wing.target_zone
                })
                .collect();
            let total: f64 = sea.iter().map(|(p, _)| world.st.map.pixel_count.get(*p).copied().unwrap_or(1).max(1) as f64).sum();
            if total <= 0.0 {
                continue;
            }
            for batch in batches {
                let Some(model) = batch.model else {
                    continue;
                }; // No invented anonymous mine module.
                let stat = aircraft_model_stat_for(
                    world,
                    host,
                    CountryId(wing.owner),
                    model,
                    wing.mission,
                    if action == 0 { "mines_planting" } else { "mines_sweeping" },
                )
                .unwrap_or(0.0);
                if !stat.is_finite() || stat <= 0.0 || batch.planes == 0 {
                    continue;
                }
                let air_factor = if action == 0 {
                    1.0 + world.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.mines_planting_by_air_factor as f64)
                } else {
                    1.0 + world.countries.country_mods.get(wing.owner as usize).map_or(0.0, |m| m.mines_sweeping_by_air_factor as f64)
                };
                let rate = batch.planes as f64
                    * stat
                    * if action == 0 { rules.air_laying } else { rules.air_sweeping }
                    * assessment.night_effect
                    * air_factor.max(0.0);
                let areas = production.entry((1, wing.id as u64, wing.owner, action)).or_default();
                for &(p, &zone) in &sea {
                    if aircraft_batch_reaches(world, host, wing, Some(model), p) {
                        *areas.entry(zone).or_default() +=
                            rate * world.st.map.pixel_count.get(p).copied().unwrap_or(1).max(1) as f64 / total;
                    }
                }
            }
        }
    }
    // Fixed order: natural decay (reserved), physical sweeping, physical
    // sailing contacts, then laying. The native .25 decay constant alone
    // does not specify flat mine units versus a field fraction; the source
    // adapter retains it without enabling an unapproved interpretation.
    world.naval.mine_runtime.fields.retain(|f| f.mines > 0);
    for (&(kind, actor, owner, action), areas) in production.iter().filter(|(k, _)| k.3 == 1) {
        let amount = world.naval.mine_runtime.hourly_budget(kind, actor, owner, action, mine_daily_micro(areas.values().sum()));
        for (zone, n) in mine_allocate(amount, areas) {
            world.naval.mine_runtime.sweep(owner, zone, n, |a, b| world.wars.at_war(a, b));
        }
    }
    let voyages = std::mem::take(&mut world.naval.mine_runtime.voyages);
    for v in voyages.iter().filter(|v| v.hour == hour) {
        if world.naval.mine_runtime.fields.is_empty() {
            break;
        }
        let Some(ship) =
            world.naval.runtime.ship(ShipId(v.ship)).filter(|s| s.owner == v.owner && s.status == ShipStatus::Available && s.hp > 0.0)
        else {
            continue;
        };
        let mut zones = BTreeMap::<u16, u64>::new();
        for f in
            world.naval.mine_runtime.fields.iter().filter(|f| v.zones.binary_search(&f.zone).is_ok() && world.wars.at_war(v.owner, f.owner))
        {
            let n = zones.entry(f.zone).or_default();
            *n = n.saturating_add(f.mines);
        }
        let Some((&zone, &mines)) = zones.iter().max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0))) else {
            continue;
        };
        let reduction = world.countries.country_mods.get(v.owner as usize).map_or(0.0, |m| m.naval_mines_effect_reduction as f64);
        // The country with the most mines in the zone is the one that laid them.
        let layer = world
            .naval
            .mine_runtime
            .fields
            .iter()
            .filter(|f| f.zone == zone && world.wars.at_war(v.owner, f.owner))
            .max_by(|a, b| a.mines.cmp(&b.mines).then_with(|| b.owner.cmp(&a.owner)))
            .map(|f| f.owner);
        let layer_mods = layer.and_then(|o| world.countries.country_mods.get(o as usize)).copied().unwrap_or_default();
        let chance = 0.05
            * (mines as f64 / capacity.max(1) as f64).min(1.0)
            * (1.0 - reduction).clamp(0.0, 1.0)
            * (1.0 + f64::from(layer_mods.naval_mine_hit_chance)).max(0.0);
        if !mine_roll(v.ship, hour, 0x6d696e65, chance) {
            continue;
        }
        // The explosion consumes one physical mine shared with the field
        // remainder. A sub-unit residual never creates a whole new mine.
        let consumed = world.naval.mine_runtime.sweep(v.owner, zone, MINE_MICRO, |a, b| world.wars.at_war(a, b));
        if consumed == 0 {
            continue;
        }
        let critical = mine_roll(v.ship, hour, 0x63726974, rules.critical_chance);
        let hp = aoww_types::cast::f64_to_f32(
            (rules.hp_damage
                * if critical { rules.critical_damage } else { 1.0 }
                * (1.0 + f64::from(layer_mods.naval_mines_damage_factor)).max(0.0))
            .min(ship.hp as f64),
        );
        let before = crate::naval_ships::named_counts(world);
        if world.naval.runtime.apply_combat_outcomes(&[(ship.id, (ship.hp - hp).max(0.0))], world.day).is_ok() {
            if let Some((org, _)) = crate::naval_condition::naval_base_organisation(world, v.ship) {
                let scale = crate::naval_support::naval_support_org_scale(world, host, v.ship);
                let rows = &mut world.naval.condition_runtime.ships;
                let i = match rows.binary_search_by_key(&v.ship, |r| r.ship) {
                    Ok(i) => i,
                    Err(i) => {
                        rows.insert(i, ShipCondition { ship: v.ship, organisation: org, changed_hour: hour, ..Default::default() });
                        i
                    }
                };
                if let Some(slot) = rows.get_mut(i) {
                    slot.organisation = (org - hp * aoww_types::cast::f64_to_f32(rules.org_damage) / scale).max(0.0);
                    slot.changed_hour = hour;
                }
                world.naval.condition_runtime.last_hour = Some(hour);
            }
            crate::naval_ships::synchronize_naval_counts(world, host, &before);
            reconcile_carrier_air_wings(world, host);
            crate::naval_condition::prune_naval_condition(world, host);
        }
    }
    world.naval.mine_runtime.voyages = voyages.into_iter().filter(|v| v.hour > hour).collect();
    crate::repair_ship_fuel::reconcile_repair_ship_fuel(world, host);
    for (&(kind, actor, owner, action), areas) in production.iter().filter(|(k, _)| k.3 == 0) {
        // Contact can sink a producer in this same hour. No posthumous
        // module work, and no fractional credit for its missed action.
        if kind == 0
            && !world.naval.runtime.ship(ShipId(actor)).is_some_and(|s| s.owner == owner && s.status == ShipStatus::Available && s.hp > 0.0)
        {
            continue;
        }
        let amount = world.naval.mine_runtime.hourly_budget(kind, actor, owner, action, mine_daily_micro(areas.values().sum()));
        for (zone, n) in mine_allocate(amount, areas) {
            world.naval.mine_runtime.plant(owner, zone, n, capacity);
        }
    }
    let live_fields: BTreeSet<_> = world.naval.mine_runtime.fields.iter().map(|f| (f.owner, f.zone as u64)).collect();
    world.naval.mine_runtime.carries.retain(|c| match c.kind {
        0 => world.naval.runtime.ship(ShipId(c.actor)).is_some_and(|s| s.owner == c.owner && s.status != ShipStatus::Sunk && s.hp > 0.0),
        2 => live_fields.contains(&(c.owner, c.actor)),
        _ => true,
    });
    if world.naval.mine_runtime != NavalMineRuntime::default() || !production.is_empty() {
        world.naval.mine_runtime.last_hour = Some(hour);
    }
}
