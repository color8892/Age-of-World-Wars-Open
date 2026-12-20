//! Delayed nuclear strikes, physical losses and persistent result records. Nuclear
//! unit bounds and delays are data-driven; building allocation remains a documented
//! interpretation awaiting comparison with the original executable.
use crate::bombing_budget::reconcile_bombing_damage;
use crate::nuclear::damage_reactor;
use crate::world_view::{StrikeDamageMut, split_strike_damage};
use crate::{NavalAirHost, state_holder};
use aoww_country::ai::BuildingKind;
use aoww_types::{CountryId, NONE};
use aoww_world::state::raids::RaidUnit;
use aoww_world::{World, state_of_province};
use std::collections::BTreeSet;

pub use aoww_world::state::nuclear_strikes::{NuclearBuildingDamage, NuclearResult, NuclearStrike};
pub use aoww_world::{military_hour, naval_base_level, supply_hub_level};

pub fn damage_nuclear_building(w: &mut World, host: &dyn NavalAirHost, state: usize, province: u32, kind: BuildingKind, requested: u32) {
    let Some(state_def) = w.st.states.get(state) else {
        return;
    };
    if !nuclear_damage_kind(kind) {
        return;
    }
    if nuclear_damage_is_provincial(kind) {
        if !state_def.provinces.contains(&province) {
            return;
        }
    } else if province != 0 {
        return;
    }
    let built = match kind {
        BuildingKind::NavalBase => naval_base_level(w, province) as u32,
        BuildingKind::SupplyHub => supply_hub_level(w, province) as u32,
        _ => 0,
    };
    let taken = take_nuclear_levels_in(&mut split_strike_damage(w), state, province, kind, requested, built);
    if kind == BuildingKind::Infrastructure {
        host.refresh_infra_at(w, province as usize);
    }
    if taken == 0 {
        return;
    }
    record_nuclear_damage_in(&mut split_strike_damage(w), state, province, kind, taken);
}

/// Take up to `requested` levels of one building kind out of a state, or out of a province for the
/// provincial kinds, and return how many went. `built` is the working naval base or supply hub level,
/// which lives in Static and stays there: only the damage record holds those levels back.
pub fn take_nuclear_levels_in(
    damage: &mut StrikeDamageMut,
    state: usize,
    province: u32,
    kind: BuildingKind,
    requested: u32,
    built: u32,
) -> u32 {
    match kind {
        BuildingKind::Dockyard => {
            let Some(slot) = damage.buildings.state_dock.get_mut(state) else { return 0 };
            let n = requested.min(aoww_types::cast::to_u32((*slot).max(0)));
            *slot -= aoww_types::cast::to_i32(n);
            n
        }
        BuildingKind::Refinery => {
            let Some(slot) = damage.buildings.state_refinery.get_mut(state) else { return 0 };
            let n = requested.min(aoww_types::cast::to_u32((*slot).max(0)));
            *slot -= aoww_types::cast::to_i32(n);
            n
        }
        BuildingKind::AirBase => {
            let Some(slot) = damage.buildings.state_air_base.get_mut(state) else { return 0 };
            let n = requested.min(*slot as u32);
            *slot -= aoww_types::cast::to_u8(n);
            n
        }
        BuildingKind::AntiAir => {
            let Some(slot) = damage.buildings.state_anti_air.get_mut(state) else { return 0 };
            let n = requested.min(*slot as u32);
            *slot -= aoww_types::cast::to_u8(n);
            n
        }
        BuildingKind::Radar => {
            let Some(slot) = damage.buildings.state_radar.get_mut(state) else { return 0 };
            let n = requested.min(*slot as u32);
            *slot -= aoww_types::cast::to_u8(n);
            n
        }
        BuildingKind::RocketSite => {
            let Some(slot) = damage.buildings.state_rocket_sites.get_mut(state) else { return 0 };
            let n = requested.min(*slot as u32);
            *slot -= aoww_types::cast::to_u8(n);
            n
        }
        BuildingKind::EnergyInfrastructure => {
            let Some(slot) = damage.buildings.state_energy_infrastructure.get_mut(state) else { return 0 };
            let n = requested.min(*slot as u32);
            *slot -= aoww_types::cast::to_u8(n);
            n
        }
        BuildingKind::IndustrialInfrastructure => {
            let Some(slot) = damage.buildings.state_industrial_infrastructure.get_mut(state) else { return 0 };
            let n = requested.min(*slot as u32);
            *slot -= aoww_types::cast::to_u8(n);
            n
        }
        BuildingKind::CoastalFort => {
            let Some(levels) = damage.buildings.coastal_forts.get_mut(province as usize) else {
                return 0;
            };
            let n = requested.min(*levels as u32);
            *levels -= aoww_types::cast::to_u8(n);
            n
        }
        BuildingKind::Infrastructure => {
            let p = province as usize;
            let n = requested.min(aoww_types::cast::to_u32(damage.buildings.infra_eff.get(p).copied().unwrap_or(0).max(0)));
            if let Some(dmg) = damage.buildings.infra_damage.get_mut(p) {
                *dmg = dmg.saturating_add(aoww_types::cast::to_u8(n));
            }
            n
        }
        BuildingKind::NavalBase | BuildingKind::SupplyHub => requested.min(built),
        _ => 0,
    }
}

/// Remember that a nuclear strike took `taken` levels of a building, so repairs can put them back.
pub fn record_nuclear_damage_in(damage: &mut StrikeDamageMut, state: usize, province: u32, kind: BuildingKind, taken: u32) {
    if let Some(record) =
        damage.nuclear_building_damage.iter_mut().find(|d| d.state as usize == state && d.province == province && d.kind == kind)
    {
        record.levels = record.levels.saturating_add(aoww_types::cast::to_u16(taken));
    } else {
        damage.nuclear_building_damage.push(NuclearBuildingDamage {
            state: aoww_types::cast::to_u32(state),
            province,
            kind,
            levels: aoww_types::cast::to_u16(taken),
        });
    }
    damage.nuclear_building_damage.sort_by_key(|d| (d.state, d.province, d.kind as u8));
}

pub fn schedule_nuclear_strike(w: &mut World, actor: CountryId, target: u32, kind: u8, consume: bool) -> Result<u32, String> {
    let actor = actor.raw();
    if actor as usize >= w.st.n_countries
        || kind > 1
        || target as usize >= w.st.land.len()
        || !w.st.is_land(target as usize)
        || state_of_province(w, target).is_none()
    {
        return Err("invalid nuclear strike actor, type or target".into());
    }
    if consume && w.strategic.nuclear_stock.get(actor as usize).and_then(|s| s.get(kind as usize)).copied().unwrap_or(0) == 0 {
        return Err("no nuclear weapon available".into());
    }
    let id = w.strategic.next_nuclear_strike_id;
    let next = id.checked_add(1).ok_or("nuclear strike id exhausted")?;
    let launched_hour = military_hour(w);
    let due_hour = launched_hour.checked_add(w.st.defines.nuke_delay_hours as u64).ok_or("nuclear strike clock exhausted")?;
    w.strategic.nuclear_strikes.push(NuclearStrike { id, actor, target, kind, launched_hour, due_hour });
    w.strategic.nuclear_strikes.sort_by_key(|s| (s.due_hour, s.id));
    w.strategic.next_nuclear_strike_id = next;
    if consume && let Some(slot) = w.strategic.nuclear_stock.get_mut(actor as usize).and_then(|s| s.get_mut(kind as usize)) {
        *slot -= 1;
    }
    Ok(id)
}

fn nuclear_fraction(w: &World, strike: &NuclearStrike, identity: u32, channel: u32) -> f64 {
    let [minimum, maximum] = w.st.defines.nuclear_damage_range.get(strike.kind as usize).copied().unwrap_or([0.0, 0.0]);
    let roll = aoww_types::rng::unit(
        aoww_types::rng::Stream::NuclearStrike,
        &[strike.launched_hour / 24, u64::from(strike.id), u64::from(identity), u64::from(channel), u64::from(strike.actor)],
    );
    minimum + (maximum - minimum) * roll
}

/// Pre-impact support loss in the world's per-mille scale. The maximum and
/// VP threshold come from NCountry. Their multiplicative combination and
/// normalisation by the current five-level infrastructure scale remain a
/// documented interpretation, rather than an executable-parity claim.
pub fn nuclear_war_support_loss(w: &World, target: u32, kind: u8) -> i32 {
    if kind > 1 || target as usize >= w.st.land.len() {
        return 0;
    }
    let Some(state) = state_of_province(w, target) else {
        return 0;
    };
    let infrastructure = w.st.states.get(state).map_or(0.0, |s| {
        s.provinces.iter().map(|&p| w.buildings.infra_eff.get(p as usize).copied().unwrap_or(0).max(0) as f64).fold(0.0, f64::max)
    });
    let [maximum, vp_threshold] = w.st.defines.nuclear_war_support.get(kind as usize).copied().unwrap_or([0.0, 1.0]);
    aoww_types::cast::f64_to_i32(
        (maximum
            * (infrastructure / 5.0).clamp(0.0, 1.0)
            * (aoww_world::helpers::vp_of(w, target as usize) as f64 / vp_threshold).clamp(0.0, 1.0)
            * 1000.0)
            .round()
            .clamp(0.0, 1000.0),
    )
}

pub fn tick_nuclear_strikes(w: &mut World, host: &dyn NavalAirHost, hour: u64) -> Vec<u32> {
    let (due, later): (Vec<_>, Vec<_>) = w.strategic.nuclear_strikes.drain(..).partition(|s| s.due_hour <= hour);
    w.strategic.nuclear_strikes = later;
    let mut damaged = Vec::new();
    for strike in due {
        damaged.extend(detonate_nuclear_strike(w, host, strike, hour));
    }
    damaged.sort_unstable();
    damaged.dedup();
    damaged
}

fn detonate_nuclear_strike(world: &mut World, host: &dyn NavalAirHost, strike: NuclearStrike, hour: u64) -> Vec<u32> {
    let Some(state) = state_of_province(world, strike.target) else {
        return Vec::new();
    };
    let target = strike.target as usize;
    let victim = world.controller.get(target).copied().unwrap_or(CountryId::NONE);
    let provinces = world.st.states.get(state).map_or_else(Vec::new, |s| s.provinces.clone());
    let support_loss = nuclear_war_support_loss(world, strike.target, strike.kind);
    let actual_support = aoww_types::cast::to_u16(world.politics.cut_war_support(victim.index(), support_loss).max(0));
    let (strength_damage, damaged) = host.apply_nuclear_land_damage(world, &strike, &provinces, hour);
    let mut aircraft_lost = 0u32;
    if strike.kind == 1 || aoww_world::shared_reads::air_base_location_static(&world.st, state).map(|b| b.province) == Some(strike.target) {
        let airborne: BTreeSet<_> = world
            .war
            .conflicts
            .active_raids
            .iter()
            .filter(|r| r.launched.is_some())
            .flat_map(|r| {
                let primary = (r.unit.kind == RaidUnit::WING).then_some(r.unit.id);
                primary.into_iter().chain(r.cargo.iter().filter_map(|c| c.wing))
            })
            .collect();
        let wings: Vec<_> = world
            .air
            .wings
            .iter()
            .filter(|w| {
                w.base_state as usize == state
                    // Readiness blocks orders after landing, but those aircraft
                    // are physically grounded and remain vulnerable at the airport.
                    && !crate::carrier_aircraft::is_carrier_air_wing(world, w.id)
                    && crate::carrier_recovery::carrier_airborne_planes(world, host, w.id) == 0
                    && !airborne.contains(&w.id)
            })
            .map(|w| (w.owner, w.id, w.count))
            .collect();
        let destroyed: BTreeSet<_> = wings.iter().map(|&(_, id, _)| id).collect();
        // Destroy every grounded batch before cancelling its preparation.
        // Cancelling the primary wing must not release its still-unprocessed
        // cargo aircraft into reserves and let them escape the same explosion.
        for (actor, id, count) in wings {
            aircraft_lost = aircraft_lost.saturating_add(count);
            host.raid_damage_wing(world, CountryId(actor), id, count);
        }
        world.war.drop_raid_cargo_wings(&destroyed);
        let preparing: Vec<_> = world
            .war
            .conflicts
            .active_raids
            .iter()
            .filter(|r| r.launched.is_none() && r.unit.kind == RaidUnit::WING && destroyed.contains(&r.unit.id))
            .map(|r| (r.actor, r.id))
            .collect();
        for (actor, raid) in preparing {
            host.cancel_raid(world, CountryId(actor), raid);
        }
    }
    damage_nuclear_buildings(world, host, &strike, state);
    reconcile_bombing_damage(world, host);
    world.strategic.nuclear_history.push(NuclearResult {
        strike: strike.clone(),
        victim: victim.raw(),
        strength_damage,
        aircraft_lost,
        war_support_lost: actual_support,
    });
    host.fire_state_on_action(world, "on_nuke_drop", CountryId(strike.actor), state);
    // The next batch rebuilds occupancy while retaining this day's front
    // pressure, growth and damage carry. Resetting the front here would
    // restart unrelated battles when a bomb detonates elsewhere.
    host.refresh_infra(world);
    host.refresh_nuclear_supply_at(world, hour);
    damaged
}

fn damage_nuclear_buildings(w: &mut World, host: &dyn NavalAirHost, strike: &NuclearStrike, state: usize) {
    let state_fraction = nuclear_fraction(w, strike, aoww_types::cast::to_u32(state), 3);
    for (kind, levels) in
        [(0, w.buildings.state_mil.get(state).copied().unwrap_or(0)), (1, w.buildings.state_civ.get(state).copied().unwrap_or(0))]
    {
        host.damage_state_building(w, state, kind, aoww_types::cast::f64_to_u32((levels.max(0) as f64 * state_fraction * 100.0).round()));
    }
    for kind in [
        BuildingKind::Dockyard,
        BuildingKind::AirBase,
        BuildingKind::Refinery,
        BuildingKind::AntiAir,
        BuildingKind::Radar,
        BuildingKind::RocketSite,
        BuildingKind::EnergyInfrastructure,
        BuildingKind::IndustrialInfrastructure,
    ] {
        let airport_hit =
            strike.kind == 1 || aoww_world::shared_reads::air_base_location_static(&w.st, state).map(|b| b.province) == Some(strike.target);
        let levels = if kind == BuildingKind::AirBase {
            if airport_hit { w.buildings.state_air_base.get(state).copied().unwrap_or(0) as u32 } else { 0 }
        } else {
            host.raid_building_level(w, strike.target, kind.vanilla_id())
        };
        let damage = if kind == BuildingKind::AirBase && airport_hit {
            levels
        } else {
            aoww_types::cast::f64_to_u32((levels as f64 * state_fraction).ceil())
        };
        damage_nuclear_building(w, host, state, 0, kind, damage);
    }
    for kind in BuildingKind::REACTORS {
        let levels =
            w.strategic.nuclear_reactors.iter().find(|r| r.state as usize == state && r.building() == kind).map_or(0, |r| r.working());
        damage_reactor(w, state, kind, levels as f64 * state_fraction);
    }
    let provinces = w.st.states.get(state).map_or_else(Vec::new, |s| s.provinces.clone());
    for province in provinces {
        let infra = aoww_types::cast::to_u32(w.buildings.infra_eff.get(province as usize).copied().unwrap_or(0).max(0));
        damage_nuclear_building(
            w,
            host,
            state,
            province,
            BuildingKind::Infrastructure,
            aoww_types::cast::f64_to_u32((infra as f64 * state_fraction).ceil()),
        );
        if province != strike.target && strike.kind == 0 {
            continue;
        }
        let p = province as usize;
        for (kind, levels) in
            [(BuildingKind::NavalBase, naval_base_level(w, province)), (BuildingKind::SupplyHub, supply_hub_level(w, province))]
        {
            damage_nuclear_building(w, host, state, province, kind, aoww_types::cast::f64_to_u32((levels as f64 * state_fraction).ceil()));
        }
        raze_land_forts_in(&mut split_strike_damage(w), p);
        let coastal = w.buildings.coastal_forts.get(p).copied().unwrap_or(0) as u32;
        damage_nuclear_building(w, host, state, province, BuildingKind::CoastalFort, coastal);
        let neighbours = w.st.map.neighbors(p).to_vec();
        for neighbour in neighbours {
            while host.railway_edge_level(w, province, neighbour) > 0 {
                if !host.damage_railway_edge(w, province, neighbour) {
                    break;
                }
            }
        }
        w.strategic.special_projects.wreck_facilities_at(province);
    }
}

/// Take every land fort level in a province out and carry them as damage, as a nuclear strike does.
pub fn raze_land_forts_in(damage: &mut StrikeDamageMut, p: usize) {
    if let (Some(dmg), Some(forts)) = (damage.buildings.land_fort_damage.get_mut(p), damage.buildings.land_forts.get_mut(p)) {
        *dmg = dmg.saturating_add(*forts);
        *forts = 0;
    }
}

pub fn nuclear_damage_kind(kind: BuildingKind) -> bool {
    matches!(
        kind,
        BuildingKind::Dockyard
            | BuildingKind::AirBase
            | BuildingKind::Refinery
            | BuildingKind::AntiAir
            | BuildingKind::Radar
            | BuildingKind::CoastalFort
            | BuildingKind::Infrastructure
            | BuildingKind::NavalBase
            | BuildingKind::SupplyHub
            | BuildingKind::RocketSite
            | BuildingKind::EnergyInfrastructure
            | BuildingKind::IndustrialInfrastructure
    )
}

pub fn nuclear_damage_is_provincial(kind: BuildingKind) -> bool {
    matches!(kind, BuildingKind::CoastalFort | BuildingKind::Infrastructure | BuildingKind::NavalBase | BuildingKind::SupplyHub)
}

pub fn repair_nuclear_building(
    w: &mut World,
    host: &dyn NavalAirHost,
    country: CountryId,
    state: u32,
    province: u32,
    kind: BuildingKind,
) -> bool {
    let s = state as usize;
    let Some(state_def) = w.st.states.get(s) else {
        return false;
    };
    if if nuclear_damage_is_provincial(kind) {
        !state_def.provinces.contains(&province) || w.controller.get(province as usize) != Some(&country)
    } else {
        state_holder(w, s) != country
    } {
        return false;
    }
    let Some(i) = w.strategic.nuclear_building_damage.iter().position(|d| d.state == state && d.province == province && d.kind == kind)
    else {
        return false;
    };
    if !restore_nuclear_level_in(&mut split_strike_damage(w), state, province, kind) {
        return false;
    }
    if kind == BuildingKind::Infrastructure {
        host.refresh_infra_at(w, province as usize);
    }
    consume_nuclear_damage_at_in(&mut split_strike_damage(w), i);
    if matches!(kind, BuildingKind::NavalBase | BuildingKind::SupplyHub) {
        host.refresh_nuclear_supply(w);
    }
    true
}

/// Put one level of a building that a nuclear strike took back. The naval base and supply hub keep
/// their levels in Static, so only their damage record changes. Returns false for a kind that nuclear
/// strikes never damage.
pub fn restore_nuclear_level_in(damage: &mut StrikeDamageMut, state: u32, province: u32, kind: BuildingKind) -> bool {
    let s = state as usize;
    match kind {
        BuildingKind::Dockyard => {
            if let Some(slot) = damage.buildings.state_dock.get_mut(s) {
                *slot += 1;
            }
        }
        BuildingKind::Refinery => {
            if let Some(slot) = damage.buildings.state_refinery.get_mut(s) {
                *slot += 1;
            }
        }
        BuildingKind::AirBase => {
            if let Some(slot) = damage.buildings.state_air_base.get_mut(s) {
                *slot += 1;
            }
        }
        BuildingKind::AntiAir => {
            if let Some(slot) = damage.buildings.state_anti_air.get_mut(s) {
                *slot += 1;
            }
        }
        BuildingKind::Radar => {
            if let Some(slot) = damage.buildings.state_radar.get_mut(s) {
                *slot += 1;
            }
        }
        BuildingKind::CoastalFort => {
            if let Some(slot) = damage.buildings.coastal_forts.get_mut(province as usize) {
                *slot += 1;
            }
        }
        BuildingKind::RocketSite => {
            if let Some(slot) = damage.buildings.state_rocket_sites.get_mut(s) {
                *slot += 1;
            }
        }
        BuildingKind::EnergyInfrastructure => {
            if let Some(slot) = damage.buildings.state_energy_infrastructure.get_mut(s) {
                *slot += 1;
            }
        }
        BuildingKind::IndustrialInfrastructure => {
            if let Some(slot) = damage.buildings.state_industrial_infrastructure.get_mut(s) {
                *slot += 1;
            }
        }
        BuildingKind::Infrastructure => {
            let p = province as usize;
            if let Some(slot) = damage.buildings.infra_damage.get_mut(p) {
                *slot = slot.saturating_sub(1);
            }
        }
        // These buildings keep their physical starting levels in Static;
        // consuming the damage record restores one working level.
        BuildingKind::NavalBase | BuildingKind::SupplyHub => {}
        _ => return false,
    }
    true
}

/// Count one level of the `i`th nuclear damage record as repaired, and drop the record at zero.
pub fn consume_nuclear_damage_at_in(damage: &mut StrikeDamageMut, i: usize) {
    if let Some(dmg) = damage.nuclear_building_damage.get_mut(i) {
        dmg.levels -= 1;
        if dmg.levels == 0 {
            damage.nuclear_building_damage.remove(i);
        }
    }
}

pub fn consume_nuclear_damage_level(w: &mut World, state: u32, province: u32, kind: BuildingKind) {
    if let Some(i) = w.strategic.nuclear_building_damage.iter().position(|d| d.state == state && d.province == province && d.kind == kind)
        && let Some(dmg) = w.strategic.nuclear_building_damage.get_mut(i)
    {
        dmg.levels -= 1;
        if dmg.levels == 0 {
            w.strategic.nuclear_building_damage.remove(i);
        }
    }
}

pub fn state_nuclear_strikes(w: &mut World, b: &mut crate::Bin) {
    if !b.writing() {
        w.event_queue.script_military_hour = None;
    }
    b.num(&mut w.strategic.next_nuclear_strike_id);
    b.vec(&mut w.strategic.nuclear_strikes);
    b.vec(&mut w.strategic.nuclear_history);
    b.vec(&mut w.strategic.nuclear_building_damage);
    if !b.is_err() && !nuclear_strikes_valid(w) {
        b.fail("invalid nuclear strike, history or building damage");
    }
}

fn nuclear_strikes_valid(w: &World) -> bool {
    let hour = w.day as u64 * 24;
    let valid = |s: &NuclearStrike| {
        s.id > 0
            && s.id < w.strategic.next_nuclear_strike_id
            && (s.actor as usize) < w.st.n_countries
            && s.kind <= 1
            && (s.target as usize) < w.st.land.len()
            && w.st.is_land(s.target as usize)
            && state_of_province(w, s.target).is_some()
            && s.launched_hour <= s.due_hour
            && s.launched_hour <= hour
    };
    let mut ids = BTreeSet::new();
    w.strategic.next_nuclear_strike_id > 0
        && w.strategic.nuclear_strikes.windows(2).all(|pair| matches!(pair, [a, b] if (a.due_hour, a.id) < (b.due_hour, b.id)))
        && w.strategic.nuclear_strikes.iter().all(|s| valid(s) && s.due_hour >= hour && ids.insert(s.id))
        && w.strategic.nuclear_history.iter().all(|r| {
            valid(&r.strike)
                && r.strike.due_hour <= hour
                && ids.insert(r.strike.id)
                && (r.victim == NONE || (r.victim as usize) < w.st.n_countries)
                && r.strength_damage >= 0
                && r.war_support_lost <= 1000
        })
        && w.strategic.nuclear_building_damage.iter().enumerate().all(|(i, d)| {
            let Some(state) = w.st.states.get(d.state as usize) else {
                return false;
            };
            nuclear_damage_kind(d.kind)
                && d.levels > 0
                && d.levels <= 255
                && if nuclear_damage_is_provincial(d.kind) { state.provinces.contains(&d.province) } else { d.province == 0 }
                && (i == 0
                    || w.strategic
                        .nuclear_building_damage
                        .get(i - 1)
                        .is_some_and(|prev| (prev.state, prev.province, prev.kind as u8) < (d.state, d.province, d.kind as u8)))
                && match d.kind {
                    BuildingKind::AirBase => w.buildings.state_air_base.get(d.state as usize).copied().unwrap_or(0) as u16 + d.levels <= 10,
                    BuildingKind::AntiAir => w.buildings.state_anti_air.get(d.state as usize).copied().unwrap_or(0) as u16 + d.levels <= 15,
                    BuildingKind::Radar => w.buildings.state_radar.get(d.state as usize).copied().unwrap_or(0) as u16 + d.levels <= 15,
                    BuildingKind::RocketSite => {
                        w.buildings.state_rocket_sites.get(d.state as usize).copied().unwrap_or(0) as u32 + d.levels as u32
                            <= aoww_types::cast::to_u32(w.st.buildings.defs.get("rocket_site").map_or(3, |d| d.state_max).max(0))
                    }
                    BuildingKind::EnergyInfrastructure => {
                        w.buildings.state_energy_infrastructure.get(d.state as usize).copied().unwrap_or(0) as u32 + d.levels as u32 <= 1
                    }
                    BuildingKind::IndustrialInfrastructure => {
                        w.buildings.state_industrial_infrastructure.get(d.state as usize).copied().unwrap_or(0) as u32 + d.levels as u32
                            <= 1
                    }
                    BuildingKind::CoastalFort => {
                        w.buildings.coastal_forts.get(d.province as usize).copied().unwrap_or(0) as u16 + d.levels <= 10
                    }
                    BuildingKind::Infrastructure => {
                        d.levels <= w.buildings.infra_damage.get(d.province as usize).copied().unwrap_or(0) as u16
                    }
                    BuildingKind::NavalBase => d.levels <= aoww_world::helpers::built_naval_base_level(w, d.province) as u16,
                    BuildingKind::SupplyHub => d.levels <= aoww_world::helpers::built_supply_hub_level(w, d.province) as u16,
                    _ => true,
                }
        })
}
