//! Read-only lookups that more than one domain crate needs.
//!
//! These moved here unchanged from the crate that first owned them, so a domain crate can read them
//! without a host call. The old paths re-export them.

use crate::state::targeted_runtime_state::TargetedRuntimeInstance;
use crate::types::{AirMission, AirWing, AirWingType, Reserves};
use crate::world_static::Static;
use crate::{EquipmentState, World};
use aoww_data::aircraft_catalog::AircraftCatalog;
use aoww_data::map::{AirBaseLocation, KM_PER_PIXEL};
use aoww_economy::equipment_designs::EquipmentDesign;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use std::collections::{BTreeMap, BTreeSet};

/// Plane slot (0..5) of an air equipment type in the lend-lease and pool columns.
pub fn plane_index(kind: EquipmentType) -> Option<usize> {
    match kind {
        EquipmentType::Fighter => Some(0),
        EquipmentType::Cas => Some(1),
        EquipmentType::Bomber => Some(2),
        EquipmentType::Transport => Some(3),
        EquipmentType::Scout => Some(4),
        _ => None,
    }
}

/// The chosen option of a game rule, or the rule's default.
pub fn game_rule<'a>(w: &'a World, rule: &str) -> Option<&'a str> {
    game_rule_of(&w.session.game_rules, &w.st, rule)
}

/// [`game_rule`] over the session's chosen options and the static data, for a rule that holds only those.
pub fn game_rule_of<'a>(chosen: &'a [(String, String)], st: &'a Static, rule: &str) -> Option<&'a str> {
    chosen.iter().find(|(r, _)| r == rule).map(|(_, o)| o.as_str()).or_else(|| st.game_rules.rule(rule).map(|r| r.default.as_str()))
}

/// Whether a wing type may fly a mission.
pub fn air_mission_allowed(wing_type: AirWingType, mission: AirMission) -> bool {
    match mission {
        AirMission::None => true,
        AirMission::Training => !matches!(wing_type, AirWingType::Transport | AirWingType::Scout),
        AirMission::Recon => wing_type == AirWingType::Scout,
        AirMission::NavalPatrol => wing_type == AirWingType::Scout,
        AirMission::NavalKamikaze => matches!(wing_type, AirWingType::Fighter | AirWingType::CAS),
        AirMission::AirSupply => wing_type == AirWingType::Transport,
        AirMission::NavalMineLaying | AirMission::NavalMineSweeping => matches!(wing_type, AirWingType::CAS | AirWingType::StrategicBomber),
        AirMission::AirSuperiority | AirMission::Interception => wing_type == AirWingType::Fighter,
        AirMission::CloseAirSupport | AirMission::PortStrike | AirMission::NavalStrike => wing_type == AirWingType::CAS,
        AirMission::StrategicBombing | AirMission::LogisticsStrike => wing_type == AirWingType::StrategicBomber,
    }
}

/// The air base position of a state.
pub fn air_base_location_static(st: &Static, base: usize) -> Option<AirBaseLocation> {
    let state = st.states.get(base)?;
    st.map.air_base_in_state(state.id, &state.provinces, state.capital)
}

/// Kilometres between two provinces, measured from the air base of each one's state when the province
/// is that base, else from its centroid; the map wraps east to west.
pub fn raid_distance(world: &World, source: u32, target: u32) -> f64 {
    let position = |province| {
        crate::state_of_province(world, province)
            .and_then(|s| air_base_location_static(&world.st, s))
            .filter(|b| b.province == province)
            .map_or_else(|| world.st.map.centroid.get(province as usize).copied().unwrap_or_default(), |b| b.position)
    };
    let (a, b) = (position(source), position(target));
    let dx = ((a.0 - b.0).abs() as f64).min((world.st.map.width as f64 - (a.0 - b.0).abs() as f64).abs());
    dx.hypot((a.1 - b.1) as f64) * KM_PER_PIXEL
}

pub fn aircraft_catalog(w: &World) -> Option<&AircraftCatalog> {
    w.st.aircraft_catalog.as_ref().as_ref()
}

pub fn carrier_air_wing_ship(w: &World, wing: u32) -> Option<u64> {
    // Bindings are kept sorted on every insertion and validated on load.
    // A landed wing may still have a row with no ship during its cooldown.
    let rows = &w.naval.carrier_air_wings;
    let i = rows.binary_search_by_key(&wing, |r| r.wing).ok()?;
    rows.get(i)?.ship
}

pub fn is_carrier_air_wing(w: &World, wing: u32) -> bool {
    carrier_air_wing_ship(w, wing).is_some()
}

pub fn missile_site_location(w: &World, state: usize) -> Option<AirBaseLocation> {
    let s = w.st.states.get(state)?;
    w.st.map.rocket_site_in_state(s.id, &s.provinces, s.capital)
}

pub fn missile_site_level(w: &World, state: usize) -> u32 {
    w.buildings.state_rocket_sites.get(state).copied().unwrap_or(0) as u32
}

pub fn missile_distance_from(w: &World, position: (f32, f32), target: u32) -> Option<f64> {
    let b = *w.st.map.centroid.get(target as usize)?;
    let width = w.st.map.width.max(1) as f64;
    let dx = (position.0 as f64 - b.0 as f64).abs().rem_euclid(width);
    let distance = dx.min(width - dx).hypot(position.1 as f64 - b.1 as f64) * KM_PER_PIXEL;
    (distance.is_finite() && distance >= 0.0).then_some(distance)
}

pub fn sea_refuel_reserved_convoys(w: &World, owner: CountryId) -> i64 {
    w.naval.sea_refuel_runtime.voyages.iter().filter(|v| v.owner == owner && v.active()).map(|v| v.convoys as i64).sum()
}

pub fn equipment_design_any(w: &World, id: u32) -> Option<&EquipmentDesign> {
    equipment_design_any_of(&w.equipment, id)
}

/// [`equipment_design_any`] over the equipment state alone, for a rule that holds only that.
pub fn equipment_design_any_of(equipment: &EquipmentState, id: u32) -> Option<&EquipmentDesign> {
    equipment.equipment_designs.iter().flatten().find(|d| d.id == id)
}

pub fn named_equipment_kinds(w: &World) -> BTreeMap<u32, usize> {
    named_equipment_kinds_of(&w.equipment)
}

/// [`named_equipment_kinds`] over the equipment state alone, for a rule that holds only that.
pub fn named_equipment_kinds_of(equipment: &EquipmentState) -> BTreeMap<u32, usize> {
    equipment.equipment_designs.iter().flatten().filter_map(|d| Some((d.id, d.kind?.stock_slot()?))).collect()
}

pub fn in_civil_war(world: &World, c: u16) -> bool {
    world.war.conflicts.civil_wars.iter().any(|w| w.parent == c || w.revolter == c)
        || world.war.conflicts.civil_war_targets.iter().any(|&(a, b)| a == c || b == c)
}

pub fn occupation_law_for(w: &World, occupier: u16, original: u16) -> u16 {
    w.occupation
        .occupation_policies
        .iter()
        .find(|p| p.0 == occupier && p.1 == original)
        .map(|p| aoww_types::cast::to_u16(p.2))
        .or_else(|| w.occupation.default_occupation_law.get(occupier as usize).copied())
        .unwrap_or(w.st.occupation_laws.default)
}

/// Stability 0..1000 including modifiers from ideas.
pub fn stability_eff(w: &World, c: u16) -> i32 {
    let m = w.countries.country_mods.get(c as usize);
    let mod_stab = m.map_or(0.0, |m| m.stability);
    let ruling = w.politics.ideology.get(c as usize).copied().map_or(0, |i| i as usize);
    let pop = w.politics.popularity.get(c as usize).and_then(|p| p.get(ruling)).copied().unwrap_or(0.0);
    let pop_factor = m.map_or(0.0, |m| m.party_popularity_stability_factor as f64);
    let pop_bonus = aoww_types::cast::f64_to_i32((pop * 150.0 * pop_factor).round());
    let war_stab = if w.wars.any(c) {
        let is_defender = w.war.war_coalitions.is_defender(c) || w.wars.isolated_defenders().iter().any(|&(d, _)| d == c);
        m.map_or(0.0, |m| {
            m.war_stability_factor + if is_defender { m.defensive_war_stability_factor } else { m.offensive_war_stability_factor }
        })
    } else {
        0.0
    };
    let base_stab = w.politics.stability.get(c as usize).copied().unwrap_or(0);
    (base_stab + aoww_types::cast::f32_to_i32(mod_stab * 1000.0) + pop_bonus + aoww_types::cast::f32_to_i32((war_stab * 1000.0).round()))
        .clamp(0, 1000)
}

pub fn selected_targeted_instances(w: &World, owner: CountryId) -> Result<impl Iterator<Item = &TargetedRuntimeInstance>, String> {
    let rows = w.statecraft.targeted.runtime.get(owner.index()).ok_or("invalid targeted runtime owner")?;
    if let Some(row) = rows.iter().find(|row| row.unresolved.is_some() || row.timer.is_none()) {
        return Err(row.unresolved.clone().unwrap_or_else(|| "unresolved retained targeted timer".into()));
    }
    Ok(rows.iter().filter(|row| row.state == TargetedRuntimeInstance::ACTIVE))
}

/// Physical aircraft batches of a wing: named models with counts, then the anonymous rest.
pub fn aircraft_wing_batches(w: &World, wing: &AirWing) -> Vec<(Option<u32>, u32)> {
    w.air
        .air_service
        .aircraft_service
        .wing_assignment(wing.id)
        .map(|a| {
            let mut batches: Vec<_> = a.named.iter().map(|(&id, &count)| (Some(id), count)).collect();
            if a.anonymous > 0 {
                batches.push((None, a.anonymous));
            }
            batches
        })
        .unwrap_or_else(|| vec![(None, wing.count)])
}

/// Hits already committed by SAM interceptions against one strike.
pub fn sam_committed_hits(w: &World, family: u8, strike: u64) -> u32 {
    aoww_types::cast::to_u32(
        w.strategic
            .sam_interception_attempts
            .iter()
            .filter(|a| a.family == family && a.strike == strike && a.hit)
            .count()
            .min(u32::MAX as usize),
    )
}

/// Intel levels an observer holds on a target from air reconnaissance, after decay.
pub fn air_recon_intel_levels(w: &World, observer: u16, target: u16) -> [f64; 4] {
    let Some(record) =
        w.air.recon_intel.binary_search_by_key(&(observer, target), |r| (r.observer, r.target)).ok().and_then(|i| w.air.recon_intel.get(i))
    else {
        return [0.0; 4];
    };
    let rules = w.st.defines.air_recon;
    std::array::from_fn(|i| {
        let pool = record.pool_micro.get(i).copied().unwrap_or(0);
        let max_val = rules.maximums.get(i).copied().unwrap_or(0.0);
        let abs_max = rules.absolute_maximums.get(i).copied().unwrap_or(0.0);
        let p = recon_decay(w, pool, w.day.saturating_sub(record.last_day)) as f64 / RECON_MICRO as f64;
        (100.0 * rules.log_factor * (1.0 + p / rules.divisor).ln()).min(max_val).min(abs_max)
    })
}

/// Air reconnaissance pool after `days` of decay.
pub fn recon_decay(w: &World, pool: u64, days: u32) -> u64 {
    let r = w.st.defines.air_recon;
    // Repeated x <- max(x * multiplier - flat, 0), evaluated in one step.
    let factor = r.mult_decay.powf(days as f64);
    let flat = if r.mult_decay == 1.0 { r.flat_decay * days as f64 } else { r.flat_decay * (1.0 - factor) / (1.0 - r.mult_decay) };
    aoww_types::cast::f64_to_u64(((pool as f64 / RECON_MICRO as f64 * factor - flat).max(0.0) * RECON_MICRO as f64).round())
}

const RECON_MICRO: u64 = 1_000_000;

pub fn advisor_trait_definition_known(w: &World, name: &str) -> bool {
    w.st.leader_acceptance.contains_key(name)
        || w.st.leader_traits.contains_key(name)
        || w.st.leader_trait_targeted_modifiers.contains_key(name)
}

/// A token alone is sufficient only when it resolves one concrete role.
/// Player appointments retain their actual role ordinal across save/load.
pub fn held_advisor_role(w: &World, owner: CountryId, token: &str) -> Result<Option<(u32, u32)>, String> {
    if !w.politics.ideas.get(owner.index()).is_some_and(|ideas| ideas.iter().any(|id| id == token)) {
        return Ok(None);
    }
    active_idea_advisor_role(w, owner, token)
}

/// The caller is iterating this country's ideas. Checking membership for
/// every token again would make each modifier query quadratic in idea count.
pub fn active_idea_advisor_role(w: &World, owner: CountryId, token: &str) -> Result<Option<(u32, u32)>, String> {
    let candidates = w.people.character_data.advisor_candidates(token);
    let mut appointed = None;
    for &(ch, role) in candidates.iter() {
        let Some(ch_def) = w.people.character_data.characters.get(ch as usize) else {
            continue;
        };
        let key = (ch_def.id.as_str(), role);
        if w.people
            .advisor_role_traits
            .binary_search_by(|row| row.key().cmp(&key))
            .ok()
            .is_some_and(|at| w.people.advisor_role_traits.get(at).is_some_and(|r| r.appointed_owner == Some(owner.raw())))
            && appointed.replace((ch, role)).is_some()
        {
            return Err(format!("ambiguous advisor appointment: {owner}/{token}"));
        }
    }
    if appointed.is_some() {
        return Ok(appointed);
    }
    if candidates.is_empty() {
        return Ok(None);
    }
    // Native activation resolves a role only inside the owner's recruited
    // character manager. A foreign definition sharing a token is not a
    // second active candidate. Multiple owned roles still need a receipt.
    let mut owned = candidates.iter().copied().filter(|&(ch, _)| {
        w.people
            .characters
            .get(owner.index())
            .zip(w.people.character_data.characters.get(ch as usize))
            .is_some_and(|(set, ch_def)| set.contains(&ch_def.id))
    });
    match (owned.next(), owned.next()) {
        (Some(role), None) => Ok(Some(role)),
        _ => Err(format!("advisor token lacks a concrete appointment: {owner}/{token}")),
    }
}

pub fn ordered_advisor_traits<'a>(w: &'a World, character: &str, role: u32) -> Result<&'a [String], String> {
    let key = (character, role);
    let at = w
        .people
        .advisor_role_traits
        .binary_search_by(|row| row.key().cmp(&key))
        .map_err(|_| format!("missing advisor role trait state: {character}/{role}"))?;
    let row = w.people.advisor_role_traits.get(at).ok_or_else(|| format!("missing advisor role trait state: {character}/{role}"))?;
    for name in &row.traits {
        if !advisor_trait_definition_known(w, name) {
            return Err(format!("unresolved advisor trait source: {character}/{role}/{name}"));
        }
    }
    Ok(&row.traits)
}

/// Differences only for adapters whose generated advisor idea already
/// contains base modifiers. The authoritative current sequence is the book.
pub fn advisor_trait_changes(w: &World, character: &str, role: u32) -> Result<Vec<(String, i64)>, String> {
    let current = ordered_advisor_traits(w, character, role)?;
    let ch = *w.people.character_data.by_id.get(character).ok_or("missing advisor character")?;
    let role =
        w.people.character_data.characters.get(ch as usize).and_then(|c| c.advisors.get(role as usize)).ok_or("missing advisor role")?;
    // The generated idea may use a DIFFERENT role sharing the same token.
    // Subtract the actual generated base, then project the selected role.
    let generated = w.st.idea_data.ideas.get(&role.token).and_then(|idea| idea.generated_advisor.as_ref());
    let base = if let Some((id, index)) = generated {
        let ch = *w.people.character_data.by_id.get(id).ok_or("missing generated advisor source")?;
        w.people
            .character_data
            .characters
            .get(ch as usize)
            .and_then(|c| c.advisors.get(*index as usize))
            .ok_or("missing generated advisor source role")?
            .traits
            .as_slice()
    } else {
        &[]
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for name in base {
        if !current.contains(name) || !seen.insert(name) {
            out.push((name.clone(), -1));
        }
    }
    for name in current {
        if !base.contains(name) {
            out.push((name.clone(), 1));
        }
    }
    Ok(out)
}

/// The modifiers the traits added to, and removed from, the advisors a country holds, as
/// (key, value) pairs for `refresh_country_mods_of`.
pub fn advisor_trait_modifiers(w: &World, c: usize) -> Vec<(String, f32)> {
    let mut out = Vec::new();
    let Some(ideas) = w.politics.ideas.get(c) else {
        return out;
    };
    for token in ideas {
        let Ok(Some((ch, role))) = active_idea_advisor_role(w, CountryId(aoww_types::cast::to_u16(c)), token) else {
            continue;
        };
        let Some(character) = w.people.character_data.characters.get(ch as usize) else { continue };
        let Ok(changes) = advisor_trait_changes(w, &character.id, role) else { continue };
        for (name, sign) in changes {
            for (k, v) in w.st.leader_traits.get(&name).into_iter().flatten() {
                out.push((k.clone(), v * sign as f32));
            }
        }
    }
    out
}

pub fn active_doctrine_rewards(w: &World, owner: CountryId) -> Vec<&aoww_data::doctrines::DoctrineReward> {
    let mut out = Vec::new();
    for p in w.research.doctrines.doctrine_progress.get(owner.index()).into_iter().flatten() {
        let data = &w.st.doctrine_data;
        if !w.research.doctrines.grand_doctrines.get(owner.index()).is_some_and(|g| g.contains(&p.grand)) {
            continue;
        }
        if let Some(sub) = data.nodes.get(&p.sub) {
            out.extend(sub.rewards.iter().take(p.unlocked as usize));
        }
        if p.milestone
            && let Some(grand) = data.nodes.get(&p.grand)
            && let Some(i) = grand.tracks.iter().position(|t| t == &p.track)
            && let Some(reward) = grand.milestones.get(i)
        {
            out.push(reward);
        }
    }
    out
}

/// The `attache_sent` static modifier for a country with attachés abroad.
pub fn attache_modifiers(w: &World, c: usize) -> Vec<(String, f32)> {
    if w.people.attaches.iter().any(|&(s, _)| s as usize == c) { w.st.intel_data.attache_sent_modifiers.clone() } else { Vec::new() }
}

/// Modifiers the active balance gives its country: its direct blocks and those of the active
/// side (see `BopDef::active_direct`), the active range's, and the non-balance keys of its
/// static modifiers (the balance keys are read by `power_balance_daily_change`).
pub fn power_balance_country_modifiers(w: &World, c: usize) -> Vec<(String, f64)> {
    let Some(Some(pb)) = w.countries.power_balance_state.get(c) else { return Vec::new() };
    let Some(def) = w.st.bop.defs.get(pb.def as usize) else { return Vec::new() };
    let mut out: Vec<(String, f64)> = def.active_direct(pb.range).flat_map(|(_, b)| b.values.iter().cloned()).collect();
    out.extend(pb.range.and_then(|r| def.ranges.get(r as usize)).into_iter().flat_map(|r| r.modifiers.iter().cloned()));
    for id in &pb.modifiers {
        for (key, v) in w.st.bop.static_modifiers.get(id).into_iter().flatten() {
            if !key.starts_with("power_balance_") {
                out.push((key.clone(), *v));
            }
        }
    }
    out
}

/// Per country: aircraft and ships in no wing or fleet.
pub fn reserves(w: &World) -> Vec<Reserves> {
    force_balance(w)
        .into_iter()
        .map(|r| Reserves {
            fighters: r.fighters.max(0),
            cas: r.cas.max(0),
            bombers: r.bombers.max(0),
            transports: r.transports.max(0),
            scouts: r.scouts.max(0),
            ships: r.ships.max(0),
            submarines: r.submarines.max(0),
        })
        .collect()
}

/// Per country: what it owns minus what its wings and fleets hold
/// (negative where they hold more, until `reconcile_forces`).
pub fn force_balance(world: &World) -> Vec<Reserves> {
    let mut out: Vec<Reserves> = (0..world.st.n_countries)
        .map(|c| Reserves {
            fighters: world.pools.fighters.get(c).copied().unwrap_or(0),
            cas: world.pools.cas.get(c).copied().unwrap_or(0),
            bombers: world.pools.bombers.get(c).copied().unwrap_or(0),
            transports: world.pools.transports.get(c).copied().unwrap_or(0),
            scouts: world.pools.scouts.get(c).copied().unwrap_or(0),
            ships: world.pools.ships.get(c).copied().unwrap_or(0),
            submarines: world.pools.submarines.get(c).copied().unwrap_or(0),
        })
        .collect();
    for w in &world.air.wings {
        let Some(r) = out.get_mut(w.owner as usize) else { continue };
        match w.wing_type {
            AirWingType::Fighter => r.fighters -= aoww_types::cast::to_i32(w.count),
            AirWingType::CAS => r.cas -= aoww_types::cast::to_i32(w.count),
            AirWingType::StrategicBomber => r.bombers -= aoww_types::cast::to_i32(w.count),
            AirWingType::Transport => r.transports -= aoww_types::cast::to_i32(w.count),
            AirWingType::Scout => r.scouts -= aoww_types::cast::to_i32(w.count),
        }
    }
    for f in &world.naval.fleet_registry.fleets {
        let Some(r) = out.get_mut(f.owner as usize) else { continue };
        r.ships -= aoww_types::cast::to_i32(f.capitals + f.screens);
        r.submarines -= aoww_types::cast::to_i32(f.submarines);
    }
    out
}

/// Whether a navy-only admiral's untyped trait changes and timers are its own: true only when the
/// original definition had no army office. Removing an army role today does not turn its old
/// character-key ledger into an admiral's history.
pub fn navy_legacy_trait_identity(w: &World, ch: u32) -> bool {
    let Some(c) = w.people.character_data.characters.get(ch as usize) else {
        return false;
    };
    c.leader.is_none()
        && c.navy_leader.is_some()
        && (w.naval.generated_navy_leaders.iter().any(|r| r.id == c.id)
            || w.st
                .character_data
                .characters
                .get(ch as usize)
                .is_some_and(|base| base.id == c.id && base.leader.is_none() && base.navy_leader.is_some()))
}

/// The largest deadline of a timed unit-leader trait that the save validates, shared with the
/// country-leader clocks: 4294967295 days after hour 23.
pub const MAX_TIMED_TRAIT_DUE_HOUR: u64 = u32::MAX as u64 * 24 + 23;

/// Only a live unit-leader role can carry a timed trait.
pub fn timed_trait_carrier(w: &World, character: u32) -> bool {
    w.people.character_data.characters.get(character as usize).is_some_and(|c| c.leader.is_some())
        || navy_legacy_trait_identity(w, character)
}

/// Whether `character` holds the timed unit-leader trait `name` at `hour`.
pub fn timed_unit_leader_trait_active(w: &World, character: u32, name: &str, hour: u64) -> bool {
    w.people.timed_unit_leader_traits.iter().any(|r| r.character == character && r.name == name && r.due_hour > hour)
}

/// The timed unit-leader traits are sorted, named, within the saved range and held by a live role.
pub fn timed_unit_leader_traits_valid(world: &World) -> bool {
    world.people.timed_unit_leader_traits.windows(2).all(|w| matches!(w, [a, b] if (a.character, &a.name) < (b.character, &b.name)))
        && world
            .people
            .timed_unit_leader_traits
            .iter()
            .all(|r| !r.name.is_empty() && r.due_hour <= MAX_TIMED_TRAIT_DUE_HOUR && timed_trait_carrier(world, r.character))
}

/// Whether a division is aboard a naval crossing (`logistics.transit.sailings`).
pub fn division_at_sea(sailings: &[aoww_navy::naval_invasion::Sailing], id: u32) -> bool {
    sailings.iter().any(|s| s.division == id)
}

/// Whether a division is still flying in an airborne drop (`air.airborne_runtime.flights`).
pub fn division_in_airborne_transit(flights: &[crate::state::airborne_flight::AirborneFlight], id: u32) -> bool {
    flights.iter().any(|f| f.division == id && !f.arrived && f.wings.iter().any(|w| w.phase != 3))
}

/// Whether a raid holds a unit (`war.conflicts.active_raids`); a wing also counts while it carries raid cargo.
pub fn raid_unit_busy(raids: &[crate::state::raids::ActiveRaid], unit: crate::state::raids::RaidUnit) -> bool {
    raids
        .iter()
        .any(|r| r.unit == unit || unit.kind == crate::state::raids::RaidUnit::WING && r.cargo.iter().any(|c| c.wing == Some(unit.id)))
}

/// The aircraft profile of an equipment design (`air.air_service.aircraft_design_profiles`, sorted by design).
pub fn aircraft_design_profile(
    profiles: &[aoww_economy::equipment_designs::AircraftDesignProfile],
    id: u32,
) -> Option<&aoww_economy::equipment_designs::AircraftDesignProfile> {
    profiles.binary_search_by_key(&id, |p| p.design).ok().and_then(|i| profiles.get(i))
}

/// Missiles of one design a country holds (`strategic.missile_stock`).
pub fn missile_stock_count(stock: &[BTreeMap<u32, u32>], owner: CountryId, design: u32) -> u32 {
    stock.get(owner.index()).and_then(|s| s.get(&design)).copied().unwrap_or(0)
}

/// Armor archetype of every tank design (`equipment.equipment_designs`).
pub fn armor_models(st: &Static, designs: &[Vec<EquipmentDesign>]) -> BTreeMap<u32, String> {
    designs
        .iter()
        .flatten()
        .filter(|d| d.kind == Some(EquipmentType::Tanks))
        .filter_map(|d| st.equipment.archetype_of(&d.plan.equipment).map(|a| (d.id, a.to_owned())))
        .collect()
}

/// Length in metres of the map edge between two neighbouring provinces, or 0.
pub fn edge_length(st: &Static, from: u32, to: u32) -> i32 {
    let from = from as usize;
    match st.map.neighbors(from).binary_search(&to) {
        Ok(i) => st
            .map
            .adj_start
            .get(from)
            .and_then(|&start| st.map.adj_len_m.get(start as usize + i))
            .map_or(0, |&len| aoww_types::cast::to_i32(len)),
        Err(_) => 0,
    }
}

/// Equipment kinds that are missiles.
pub fn missile_kind(kind: EquipmentType) -> bool {
    matches!(
        kind,
        EquipmentType::GuidedMissile | EquipmentType::BallisticMissile | EquipmentType::NuclearMissile | EquipmentType::SamMissile
    )
}

/// Whether a design is a complete one-use missile with a range and a speed (`equipment.equipment_designs`).
pub fn missile_model_valid_of(st: &Static, equipment: &EquipmentState, id: u32) -> bool {
    equipment_design_any_of(equipment, id).is_some_and(|d| {
        d.kind.is_some_and(|kind| {
            d.plan.complete
                && missile_kind(kind)
                && st.equipment.missile_one_use_only(&d.plan.equipment)
                && ["air_range", "maximum_speed"].iter().all(|key| d.plan.stats.get(*key).is_some_and(|v| v.is_finite() && *v > 0.0))
        })
    })
}
