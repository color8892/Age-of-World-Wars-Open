//! Naval invasion plans and the sea crossing (C4c).
//!
//! Original-game basis (`00_defines.lua`, `NNavy`): `NAVAL_INVASION_PREPARE_DAYS` (60),
//! `NAVAL_INVASION_PLAN_CAP` (1 plan at a time) and `BASE_NAVAL_INVASION_DIVISION_CAP` (4 divisions
//! per plan). Space in convoys comes from each equipment archetype's `lend_lease_cost` ("Space
//! taken in convoy") with `NProduction.EQUIPMENT_BASE_LEND_LEASE_WEIGHT` x
//! `EQUIPMENT_LEND_LEASE_WEIGHT_FACTOR` (0.01) convoys per point. Convoys sail at
//! `convoy_1`'s `naval_speed = 12` (knots).
//!
//! Approximations (see docs/navy.md#naval-invasion): a division needs
//! ceil(sum of need x `lend_lease_cost` x 0.01) convoys, from five representative archetypes
//! (infantry, support, artillery, medium tank chassis, motorized); the convoys are the country's
//! stock, reserved while sailing, excluded from trade capacity and exposed to raiding on the route; the landing happens when the
//! crossing time of the shortest physical sea route is over. Defended beaches enter hourly land
//! combat. Country/technology transport, plan caps, preparation and landing modifiers share the
//! read-only preflight. Exact original-game modifier composition remains an explicit approximation.
pub use aoww_world::state::naval_invasion::{SavedSeaRoute, SeaShipment};

use crate::NavalAirHost;
use crate::airborne_flight::division_in_airborne_transit;
use crate::sea_access::{convoy_route_open, invasion_sea_control};
use crate::sea_refuel::{sea_refuel_convoys_in_zone, sea_refuel_reserved_convoys, sink_sea_refuel_convoys};
use crate::world_view::{LandingMut, split_landing};
use aoww_data::defines::Defines;
use aoww_data::map::{MapData, ProvKind};
use aoww_data::modifiers::CountryMods;
use aoww_data::resources as res;
use aoww_logistics::lots::KINDS;
use aoww_logistics::shipments::SeaRoute;
use aoww_types::{CountryId, NavalInvasionError, RouteView};
use aoww_world::ledger::Asset;
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::types::{Division, NO_SLOT};
use aoww_world::{Bin, FULL, NO_HOP, NONE, Static, World, naval_base_level};
use std::collections::{BTreeMap, BTreeSet};

const ATTACK_MIN_ORG: i32 = FULL / 10;

struct NavalLaunch {
    legs: Vec<(u32, u32, SeaRoute)>,
    days: u32,
}

fn invasion_modifiers(country_mods: &[CountryMods], owner: CountryId) -> CountryMods {
    country_mods.get(owner.index()).copied().unwrap_or_default()
}

fn naval_preparation_with_modifiers(defines: &Defines, m: &CountryMods) -> (u64, u64) {
    aoww_navy::naval_invasion::naval_preparation_work_and_rate(defines.naval_invasion_prepare_days, m)
}

fn invasion_remaining_days(required: u64, completed: u64, rate: u64) -> u16 {
    aoww_navy::naval_invasion::invasion_remaining_days(required, completed, rate)
}

/// Convoys a division needs at sea: its weight (the sum of its units' `weight`, the wiki's
/// "the weight is equivalent with the amount of convoys"), × (1 + `transport_capacity`),
/// rounded up, at least one. Without unit data the older equipment estimate stands in.
fn convoys_for_template_with_capacity(st: &Static, template: &DivisionTemplate, capacity: f32) -> u32 {
    let weight = template.weight_from(&st.unit_data).unwrap_or_else(|| {
        let need = template.equipment_costs_from(&st.unit_data);
        let points: f64 = need
            .iter()
            .zip(CATEGORY_ARCHETYPES)
            .map(|(&n, a)| n as f64 * st.equipment.lend_lease.get(a).copied().unwrap_or(0.0) as f64)
            .sum();
        points * st.defines.convoys_per_lend_lease_point as f64
    });
    aoww_types::cast::f64_to_u32((weight * (1.0 + capacity as f64).max(0.0)).ceil()).max(1)
}

fn route_contains_zone(map: &MapData, prov_sea_zone: &[u16], route: &SeaRoute, zone: Option<u16>) -> bool {
    zone.is_none_or(|z| {
        route
            .provinces
            .iter()
            .any(|&p| map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea) && prov_sea_zone.get(p as usize) == Some(&z))
    })
}

pub use aoww_navy::naval_invasion::CONVOY_KM_PER_DAY;
pub use aoww_navy::naval_invasion::{Landing, LandingClock, NavalInvasion, Sailing};

/// Land cost slots: preserve the established nine archetypes, followed by the
/// seven native families in EquipmentType::LAND order.
const CATEGORY_ARCHETYPES: [&str; KINDS] = [
    "infantry_equipment",
    "support_equipment",
    "artillery_equipment",
    "medium_tank_chassis",
    "motorized_equipment",
    "anti_tank_equipment",
    "anti_air_equipment",
    "rocket_artillery_equipment",
    "mechanized_equipment",
    "armored_car_equipment",
    "armored_support_vehicle",
    "helicopter_equipment",
    "land_cruiser_chassis",
    "motorbike_equipment",
    "self_propelled_super_heavy_artillery_equipment",
    "super_heavy_artillery_equipment",
    "railway_gun_equipment",
];

/// Country effects and the assigned army general's live amphibious traits.
/// The existing trait catalog retains both starting and subsequently granted traits.
pub fn naval_landing_modifiers(w: &World, host: &dyn NavalAirHost, division: &Division) -> CountryMods {
    naval_landing_modifiers_checked(w, host, division).unwrap_or_else(|| {
        let mut frozen = naval_landing_base_modifiers(w, host, division);
        frozen.amphibious_invasion = -1.0;
        frozen
    })
}

pub fn naval_invasion_plan_cap(w: &World, owner: CountryId) -> u32 {
    aoww_navy::naval_invasion::naval_invasion_plan_cap(
        w.st.defines.naval_invasion_plan_cap,
        invasion_modifiers(&w.countries.country_mods, owner).naval_invasion_plan_cap,
    )
}

pub fn naval_invasion_division_cap(w: &World, owner: CountryId) -> u32 {
    aoww_navy::naval_invasion::naval_invasion_division_cap(
        w.st.defines.naval_invasion_division_cap,
        invasion_modifiers(&w.countries.country_mods, owner).naval_invasion_division_cap,
    )
}

/// Legacy national capacity supplements the capacity implied by the newer plan model.
/// The installed transport script calls this legacy field a temporary dependency.
pub fn naval_invasion_capacity(w: &World, owner: CountryId) -> u64 {
    aoww_navy::naval_invasion::naval_invasion_capacity(
        naval_invasion_plan_cap(w, owner),
        naval_invasion_division_cap(w, owner),
        invasion_modifiers(&w.countries.country_mods, owner).naval_invasion_capacity,
    )
}

pub fn naval_invasion_prepare_days(w: &World, owner: CountryId) -> u16 {
    let (required, rate) = naval_invasion_preparation(w, owner);
    invasion_remaining_days(required, 0, rate)
}

pub fn naval_invasion_prepare_days_for(w: &World, host: &dyn NavalAirHost, owner: CountryId, divisions: &[u32]) -> u16 {
    let (required, rate) = naval_plan_preparation(w, host, owner, divisions);
    invasion_remaining_days(required, 0, rate)
}
pub fn naval_invasion_prepare_days_at_target(w: &World, host: &dyn NavalAirHost, owner: CountryId, divisions: &[u32], target: u32) -> u16 {
    let (required, rate) = naval_plan_preparation_for_target(w, host, owner, divisions, Some(target));
    invasion_remaining_days(required, 0, rate)
}

pub fn naval_invasion_plan_days_left(w: &World, host: &dyn NavalAirHost, plan: &NavalInvasion) -> u16 {
    // A completed plan stays ready if an idea subsequently expires.
    if plan.days_left == 0 || plan.preparation_work == u64::MAX {
        return plan.days_left;
    }
    let (required, rate) = naval_plan_preparation_for_target(w, host, CountryId(plan.owner), &plan.divisions, Some(plan.target));
    invasion_remaining_days(required, plan.preparation_work, rate)
}

/// The owner's current transport-capacity modifier affects preview and launch identically.
pub fn naval_invasion_convoys_for_template(w: &World, owner: CountryId, template: &DivisionTemplate) -> u32 {
    convoys_for_template_with_capacity(&w.st, template, invasion_modifiers(&w.countries.country_mods, owner).transport_capacity)
}

/// Convoys of `owner` not reserved by divisions at sea.
pub fn free_convoys(w: &World, host: &dyn crate::NavalAirLogisticsHost, owner: CountryId) -> i64 {
    let reserved: i64 = w.logistics.transit.sailings.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum::<i64>()
        + crate::sea_supply::sea_supply_convoys(w, owner)
        + host.lend_lease_convoys_at_sea(w, owner)
        + host.raid_reserved_convoys(w, owner)
        + sea_refuel_reserved_convoys(w, owner);
    (w.pools.convoys.get(owner.index()).copied().unwrap_or(0) as i64 - reserved).max(0)
}

pub fn division_at_sea(w: &World, id: u32) -> bool {
    aoww_world::shared_reads::division_at_sea(&w.logistics.transit.sailings, id)
}

/// Plans a naval invasion: at most `NAVAL_INVASION_PLAN_CAP` plans per country and
/// `BASE_NAVAL_INVASION_DIVISION_CAP` divisions each; the target is a coastal land province held by
/// the owner or an enemy; every division belongs to the owner, stands on a coastal province (it boards
/// there) and is in no other plan or crossing. Returns the plan id.
pub fn naval_invasion_target_eligibility(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    target: u32,
) -> Result<(), NavalInvasionError> {
    let t = target as usize;
    if !w.st.is_land(t) || !w.st.map.defs.get(t).is_some_and(|d| d.coastal) {
        return Err(NavalInvasionError::TargetNotCoastalLand);
    }
    let Some(&c) = w.controller.get(t) else {
        return Err(NavalInvasionError::TargetNotCoastalLand);
    };
    // Engine rule: an ally's coast at peace with us also takes a sea
    // transfer of reinforcements (docs/ai.md#ai-allied-reinforcement).
    let allied = c != NONE && host.is_ally(w, owner, c) && !w.wars.at_war(owner.raw(), c.raw());
    if c != owner && !allied && !w.wars.at_war(owner.raw(), c.raw()) {
        return Err(NavalInvasionError::TargetNotOwnedOrEnemy);
    }
    Ok(())
}

pub fn naval_invasion_division_eligibility(w: &World, owner: CountryId, id: u32) -> Result<(), NavalInvasionError> {
    if division_in_airborne_transit(w, id) {
        return Err(NavalInvasionError::DivisionAssigned);
    }
    let Some(div) = w.divisions.iter().find(|x| x.id == id && x.owner == owner && x.strength > 0) else {
        return Err(NavalInvasionError::DivisionUnavailable);
    };
    if !w.st.map.defs.get(div.loc as usize).is_some_and(|p| p.coastal) {
        return Err(NavalInvasionError::DivisionNotCoastal);
    }
    if w.naval.invasions.iter().any(|p| p.divisions.contains(&id)) || w.logistics.transit.sailings.iter().any(|s| s.division == id) {
        return Err(NavalInvasionError::DivisionAssigned);
    }
    Ok(())
}

/// Shared creation preflight; normalizes the selection in the command's original order.
pub fn validate_naval_invasion_creation(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    target: u32,
    divisions: &[u32],
) -> Result<Vec<u32>, NavalInvasionError> {
    let mut ids = divisions.to_vec();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(NavalInvasionError::EmptySelection);
    }
    if aoww_types::cast::to_u32(ids.len()) > naval_invasion_division_cap(w, owner) {
        return Err(NavalInvasionError::DivisionCap);
    }
    if aoww_types::cast::to_u32(w.naval.invasions.iter().filter(|p| p.owner == owner).count()) >= naval_invasion_plan_cap(w, owner) {
        return Err(NavalInvasionError::PlanCap);
    }
    let assigned = w.naval.invasions.iter().filter(|p| p.owner == owner).map(|p| p.divisions.len() as u64).sum::<u64>()
        + w.logistics.transit.sailings.iter().filter(|s| s.owner == owner).count() as u64;
    if assigned.saturating_add(ids.len() as u64) > naval_invasion_capacity(w, owner) {
        return Err(NavalInvasionError::DivisionCap);
    }
    naval_invasion_target_eligibility(w, host, owner, target)?;
    for &id in &ids {
        naval_invasion_division_eligibility(w, owner, id)?;
    }
    Ok(ids)
}

/// Available launch hulls use the same live reservation ledger as execution.
pub fn naval_invasion_free_convoys(w: &World, host: &dyn NavalAirHost, owner: CountryId) -> i64 {
    let trade_reserved: i64 = w.naval.sea_shipments.iter().filter(|s| s.owner == owner).map(|s| s.convoys as i64).sum();
    free_convoys(w, host, owner) - trade_reserved
}

pub fn naval_invasion_assess_launch(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    target: u32,
    divisions: &[u32],
    days_left: u16,
) -> (Option<NavalInvasionError>, Vec<RouteView>, Option<u32>) {
    let mut routes = Vec::new();
    let result = prepare_naval_invasion_launch(w, host, owner, target, divisions, days_left, &mut routes);
    match result {
        Ok(launch) => (None, routes, Some(launch.days)),
        Err(error) => (Some(error), routes, None),
    }
}

/// Convoys a division of `template` takes to cross the sea (at least 1).
pub fn convoys_for_template(w: &World, template: &DivisionTemplate) -> u32 {
    convoys_for_template_with_capacity(&w.st, template, 0.0)
}

pub fn create_naval_invasion(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    target: u32,
    divisions: &[u32],
) -> Result<u32, NavalInvasionError> {
    let ids = validate_naval_invasion_creation(w, host, owner, target, divisions)?;
    let id = w.naval.invasions.iter().map(|p| p.id + 1).max().unwrap_or(0);
    let (required, rate) = naval_plan_preparation_for_target(w, host, owner, &ids, Some(target));
    let days_left = invasion_remaining_days(required, 0, rate);
    w.naval.invasions.push(NavalInvasion { id, owner: owner.raw(), target, divisions: ids, days_left, preparation_work: 0 });
    Ok(id)
}

/// Launches a prepared plan using the same read-only preflight as the GUI.
pub fn execute_naval_invasion(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, plan: u32) -> Result<u32, NavalInvasionError> {
    let Some(pos) = w.naval.invasions.iter().position(|p| p.id == plan && p.owner == owner) else {
        return Err(NavalInvasionError::PlanNotFound);
    };
    let Some(p) = w.naval.invasions.get(pos) else {
        return Err(NavalInvasionError::PlanNotFound);
    };
    let target = p.target;
    let launch =
        prepare_naval_invasion_launch(w, host, owner, target, &p.divisions, naval_invasion_plan_days_left(w, host, p), &mut Vec::new())?;
    let days = launch.days;
    let arrive_day = w.day + days;
    w.naval.invasions.remove(pos);
    for (division, convoys, route) in launch.legs {
        w.logistics.transit.landings.retain(|l| l.division != division);
        w.naval.sailing_routes.insert(division, route);
        host.detach_from_plans(w, owner, &[division]);
        board_in(&mut split_landing(w), division);
        w.logistics.transit.sailings.push(Sailing { division, owner: owner.raw(), target, arrive_day, convoys });
    }
    w.logistics.transit.sailings.sort_by_key(|s| s.division);
    Ok(days)
}

/// A division that boards its convoys stops where it stands and drops its orders.
fn board_in(m: &mut LandingMut, division: u32) {
    if let Some(d) = m.divisions.iter_mut().find(|d| d.id == division) {
        d.next = NO_HOP;
        d.progress_m = 0;
        d.manual = true;
        d.order = NO_HOP;
        d.order_slot = NO_SLOT;
        d.front = aoww_types::CountryId(NONE);
        d.entrenchment = 0;
    }
}

pub fn naval_landing_modifiers_checked(w: &World, host: &dyn NavalAirHost, division: &Division) -> Option<CountryMods> {
    let state = w.st.state_for_province.get(division.loc as usize).copied().filter(|s| !s.is_none())?.index();
    naval_landing_modifiers_at_state(w, host, division, state)
}

fn naval_landing_modifiers_at_state(w: &World, host: &dyn NavalAirHost, division: &Division, state: usize) -> Option<CountryMods> {
    let mut mods = naval_landing_base_modifiers(w, host, division);
    for key in [
        "amphibious_invasion",
        "amphibious_invasion_defence",
        "naval_invasion_penalty",
        "invasion_preparation",
        "naval_invasion_prep_days",
        "naval_invasion_prep_speed",
        "naval_invasion_planning_bonus_speed",
    ] {
        let Some(value) = host.state_scope_modifier_value(w, division.owner, state, key) else {
            host.diag(&format!("naval landing {} paused: unresolved state {state} modifier {key}", division.id));
            return None;
        };
        mods.add(key, aoww_types::cast::f64_to_f32(value));
    }
    let network = host.intel_network_state_modifier_value(w, division.owner, state, "amphibious_invasion_defence")?;
    mods.amphibious_invasion_defence += aoww_types::cast::f64_to_f32(network);
    // Engine rule: unit movement scales only new landing work. The existing
    // integrated clock keeps work earned before a technology/source change.
    let movement = host.division_amphibious_movement(w, division);
    if movement != 0.0 {
        mods.amphibious_invasion = (1.0 + mods.amphibious_invasion).max(0.0) * (1.0 + movement).max(0.0) - 1.0;
    }
    Some(mods)
}

/// Additional target-state planning speed, without reapplying national
/// planning modifiers already frozen by the ordinary division upkeep.
pub fn naval_plan_target_planning_bonus(w: &World, host: &dyn NavalAirHost, division: &Division) -> Option<f64> {
    let mut plans = w.naval.invasions.iter().filter(|p| p.owner == division.owner && p.divisions.contains(&division.id));
    let Some(plan) = plans.next() else {
        return Some(0.0);
    };
    if plans.next().is_some() {
        host.diag(&format!("naval planning {} paused: ambiguous actual plan", division.id));
        return None;
    }
    let state = aoww_world::state_of_province(w, plan.target)?;
    let value = host.state_scope_modifier_value(w, division.owner, state, "naval_invasion_planning_bonus_speed");
    if value.is_none() {
        host.diag(&format!("naval planning {} paused: unresolved target state {state} modifier", division.id));
    }
    value
}

fn naval_landing_base_modifiers(w: &World, host: &dyn NavalAirHost, division: &Division) -> CountryMods {
    let mut mods = invasion_modifiers(&w.countries.country_mods, division.owner);
    add_assigned_army_modifiers(
        w,
        host,
        &mut mods,
        division,
        &[
            "amphibious_invasion",
            "amphibious_invasion_defence",
            "naval_invasion_penalty",
            "invasion_preparation",
            "naval_invasion_prep_speed",
        ],
    );
    host.add_active_army_ability_modifiers(
        w,
        &mut mods,
        division,
        &[
            "amphibious_invasion",
            "amphibious_invasion_defence",
            "naval_invasion_penalty",
            "invasion_preparation",
            "naval_invasion_prep_speed",
        ],
        host.army_ability_hour(w),
    );
    host.add_deployed_hq_modifiers(
        w,
        &mut mods,
        division,
        &[
            "amphibious_invasion",
            "amphibious_invasion_defence",
            "naval_invasion_penalty",
            "invasion_preparation",
            "naval_invasion_prep_speed",
        ],
        host.army_ability_hour(w),
    );
    mods
}

/// Only actual assigned, recruited and uncaptured army leaders contribute.
/// Marshal sharing follows the existing native trait-scope ratio.
pub fn add_assigned_army_modifiers(w: &World, host: &dyn NavalAirHost, mods: &mut CountryMods, division: &Division, keys: &[&str]) {
    add_assigned_army_modifiers_scaled(w, host, mods, division, keys, 1.0);
}

pub fn add_assigned_army_modifiers_scaled(
    w: &World,
    host: &dyn NavalAirHost,
    mods: &mut CountryMods,
    division: &Division,
    keys: &[&str],
    factor: f32,
) {
    if division.army == NONE {
        return;
    }
    let Some(army) = w.army_command.armies.iter().find(|a| a.owner == division.owner && a.id == division.army as u32) else {
        return;
    };
    if let Some(ch) = army.general {
        add_army_commander_modifiers(w, host, mods, division.owner, ch, false, keys, factor);
    }
    if let Some(ch) = w
        .army_command
        .army_groups
        .iter()
        .find(|group| group.owner == division.owner && group.armies.contains(&army.id))
        .and_then(|group| group.marshal)
        && Some(ch) != army.general
    {
        add_army_commander_modifiers(w, host, mods, division.owner, ch, true, keys, factor);
    }
}

fn add_army_commander_modifiers(
    w: &World,
    host: &dyn NavalAirHost,
    mods: &mut CountryMods,
    owner: CountryId,
    ch: u32,
    marshal: bool,
    keys: &[&str],
    factor: f32,
) {
    let Some(character) = w.people.character_data.characters.get(ch as usize) else { return };
    if !aoww_world::inspection::army_leader_available(w, owner, ch)
        || marshal && !character.leader.as_ref().is_some_and(|l| l.is_field_marshal())
    {
        return;
    }
    let traits: BTreeSet<_> = character
        .leader
        .as_ref()
        .into_iter()
        .flat_map(|l| l.traits.iter())
        .chain(w.people.traits_added.get(&character.id).into_iter().flatten())
        .filter(|name| host.unit_leader_has_trait(w, ch, name))
        .collect();
    for name in traits {
        if let Some(def) = w.st.border_war_traits.traits.get(name) {
            for &key in keys {
                let value = if marshal {
                    def.shared_modifiers.get(key).copied().unwrap_or(0.0) * w.st.defines.field_marshal_army_bonus_ratio as f64
                        + def.marshal_modifiers.get(key).copied().unwrap_or(0.0)
                } else {
                    def.modifiers.get(key).copied().unwrap_or(0.0)
                };
                mods.add(key, aoww_types::cast::f64_to_f32(value) * factor);
            }
        }
    }
}

fn naval_invasion_preparation(w: &World, owner: CountryId) -> (u64, u64) {
    let m = invasion_modifiers(&w.countries.country_mods, owner);
    naval_preparation_with_modifiers(&w.st.defines, &m)
}

pub fn naval_plan_preparation(w: &World, host: &dyn NavalAirHost, owner: CountryId, divisions: &[u32]) -> (u64, u64) {
    naval_plan_preparation_for_target(w, host, owner, divisions, None)
}

fn naval_plan_preparation_for_target(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    divisions: &[u32],
    target: Option<u32>,
) -> (u64, u64) {
    // This backend admits a selection across armies. Such a selection
    // waits for the slowest command; vanilla's mixed-command aggregation
    // still needs an in-game comparison (single-command traits are direct).
    let mut preparation = None;
    for id in divisions {
        let Some(d) = w.divisions.iter().find(|d| d.owner == owner && d.id == *id && d.strength > 0) else {
            continue;
        };
        let mods = if let Some(target) = target {
            let Some(mods) = aoww_world::state_of_province(w, target).and_then(|s| naval_landing_modifiers_at_state(w, host, d, s)) else {
                return (naval_invasion_preparation(w, owner).0.max(1), 0);
            };
            mods
        } else {
            naval_landing_base_modifiers(w, host, d)
        };
        let (required, rate) = naval_preparation_with_modifiers(&w.st.defines, &mods);
        preparation = Some(match preparation {
            None => (required, rate),
            Some((work, speed)) => (required.max(work), rate.min(speed)),
        });
    }
    preparation.unwrap_or_else(|| naval_invasion_preparation(w, owner))
}

/// Authoritative launch path, with reconstruction for legacy/test fixtures.
pub fn sailing_route(w: &World, sailing: &Sailing) -> Option<SeaRoute> {
    if let Some(route) = w.naval.sailing_routes.get(&sailing.division) {
        return Some(route.clone());
    }
    let source = w.divisions.iter().find(|d| d.id == sailing.division && d.owner == sailing.owner)?.loc;
    aoww_world::sea_paths::find(&w.st.map, &[source], &[sailing.target])
}

fn sailing_in_zone(w: &World, sailing: &Sailing, zone: Option<u16>) -> bool {
    sailing_route(w, sailing).is_some_and(|route| route_contains_zone(&w.st.map, &w.st.prov_sea_zone, &route, zone))
}

/// Allocate today's shipments once, before raids. Losses reduce this
/// ledger; idle hulls cannot refill it at every traversed sea zone.
pub fn refresh_sea_shipments(w: &mut World, host: &dyn NavalAirHost) {
    w.naval.sea_shipments.clear();
    for owner in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        // Manual and AI entries for one seller/resource share a single
        // shipment, so the same allocation ratio applies to both entries.
        let mut needs = std::collections::BTreeMap::<(u16, u8), f64>::new();
        for t in w
            .commerce
            .trade
            .trades
            .get(owner as usize)
            .into_iter()
            .flatten()
            .filter(|t| t.sea && t.factories > 0 && w.alive.get(t.seller as usize) == Some(&true) && !w.wars.at_war(owner, t.seller))
        {
            *needs.entry((t.seller, t.res)).or_default() += (host.deal_convoy_need(w, CountryId(owner), t) * t.factories as f32) as f64;
        }
        let mut candidates: Vec<_> = needs
            .into_iter()
            .filter_map(|((seller, res), need)| {
                let route = host.sea_trade_route(w, CountryId(owner), CountryId(seller))?;
                let need = aoww_types::cast::f64_to_u64(need.ceil()).min(u32::MAX as u64);
                (need > 0).then_some((seller, res, route, need))
            })
            .collect();
        let demand: u64 = candidates.iter().map(|x| x.3).sum();
        let available = aoww_types::cast::to_u64(free_convoys(w, host, CountryId(owner)).max(0)).min(demand);
        let mut allocated: Vec<_> = candidates
            .iter()
            .map(|x| if demand == 0 { 0 } else { aoww_types::cast::to_u64(available as u128 * x.3 as u128 / demand as u128) })
            .collect();
        let mut remaining = available - allocated.iter().sum::<u64>();
        let mut order: Vec<_> = (0..candidates.len()).collect();
        order.sort_by_key(|&i| {
            let cand = candidates.get(i);
            let share = cand.map_or(0, |c| if demand == 0 { 0 } else { available as u128 * c.3 as u128 % demand as u128 });
            (std::cmp::Reverse(share), cand.map_or(0, |c| c.0), cand.map_or(0, |c| c.1))
        });
        for i in order {
            if remaining > 0
                && let (Some(alloc), Some(cand)) = (allocated.get_mut(i), candidates.get(i))
                && *alloc < cand.3
            {
                *alloc += 1;
                remaining -= 1;
            }
        }
        debug_assert_eq!(remaining, 0);
        for ((seller, res, route, _), n) in candidates.drain(..).zip(allocated) {
            w.naval.sea_shipments.push(SeaShipment { owner, seller, res, convoys: aoww_types::cast::to_u32(n), route });
        }
    }
}

fn trade_convoys_in_zone(w: &World, host: &dyn crate::NavalAirLogisticsHost, owner: CountryId, zone: Option<u16>) -> i64 {
    sea_refuel_convoys_in_zone(w, owner, zone)
        + host.lend_lease_convoys_in_zone(w, owner, zone)
        + w.naval
            .sea_shipments
            .iter()
            .filter(|s| s.owner == owner && route_contains_zone(&w.st.map, &w.st.prov_sea_zone, &s.route, zone))
            .map(|s| s.convoys as i64)
            .sum::<i64>()
        + w.naval
            .sea_supply_shipments
            .iter()
            .filter(|s| s.owner == owner && route_contains_zone(&w.st.map, &w.st.prov_sea_zone, &s.route, zone))
            .map(|s| s.convoys as i64)
            .sum::<i64>()
}

/// Only deployed voyages and allocated trade shipments are raidable.
pub fn raidable_convoys(w: &World, host: &dyn NavalAirHost, owner: CountryId, zone: Option<u16>) -> i32 {
    let voyages: i64 =
        w.logistics.transit.sailings.iter().filter(|s| s.owner == owner && sailing_in_zone(w, s, zone)).map(|s| s.convoys as i64).sum();
    let raids: i64 = host.raid_convoys_in_zone(w, owner, zone).iter().map(|&(_, n)| n as i64).sum();
    let here = sea_refuel_convoys_in_zone(w, owner, zone);
    let legacy = voyages + raids + trade_convoys_in_zone(w, host, owner, zone) - here;
    let stock = w.pools.convoys.get(owner.index()).copied().unwrap_or(0).max(0) as i64;
    let legacy_stock = (stock - sea_refuel_reserved_convoys(w, owner)).max(0);
    aoww_types::cast::to_i32((legacy.min(legacy_stock) + here).min(stock))
}

/// Freeze deployed convoy roles before combat losses. Unallocated national
/// reserves are absent. If old/overcommitted allocations exceed physical
/// stock, both roles share the same actual pool rather than double-counting.
pub fn convoy_engagement_roles(w: &World, host: &dyn NavalAirHost, owner: CountryId, zone: Option<u16>) -> (u32, u32) {
    let trade = aoww_types::cast::to_u64(trade_convoys_in_zone(w, host, owner, zone).max(0));
    let transfer = w
        .logistics
        .transit
        .sailings
        .iter()
        .filter(|s| s.owner == owner && sailing_in_zone(w, s, zone))
        .map(|s| s.convoys as u64)
        .sum::<u64>()
        + host.raid_convoys_in_zone(w, owner, zone).iter().map(|&(_, n)| n as u64).sum::<u64>();
    let here = aoww_types::cast::to_u64(sea_refuel_convoys_in_zone(w, owner, zone).max(0));
    let old_trade = trade.saturating_sub(here);
    let old_total = old_trade.saturating_add(transfer);
    let pool = aoww_types::cast::to_u64(raidable_convoys(w, host, owner, zone).max(0));
    let old_pool = pool.saturating_sub(here);
    if pool == 0 {
        return (0, 0);
    }
    let funded_trade = if old_total == 0 { 0 } else { aoww_types::cast::to_u64(old_pool as u128 * old_trade as u128 / old_total as u128) };
    (aoww_types::cast::to_u32(funded_trade + here), aoww_types::cast::to_u32(old_pool - funded_trade))
}

/// Commit a ship loss once. Integer proportional allocation in division-ID
/// order splits damage between voyages and matching trade shipments, never other routes.
pub fn sink_convoys(w: &mut World, host: &dyn NavalAirHost, owner: CountryId, requested: i32, zone: Option<u16>) -> i32 {
    let sunk = requested.max(0).min(raidable_convoys(w, host, owner, zone));
    if sunk == 0 {
        return 0;
    }
    let mut legs: Vec<(usize, u32, u32)> = w
        .logistics
        .transit
        .sailings
        .iter()
        .enumerate()
        .filter(|(_, s)| s.owner == owner && sailing_in_zone(w, s, zone))
        .map(|(i, s)| (i, s.division, s.convoys))
        .collect();
    legs.sort_by_key(|&(_, id, _)| id);
    let here = aoww_types::cast::to_u64(sea_refuel_convoys_in_zone(w, owner, zone).max(0));
    let free = aoww_types::cast::to_u64(trade_convoys_in_zone(w, host, owner, zone).max(0)).saturating_sub(here);
    let raids = host.raid_convoys_in_zone(w, owner, zone);
    let mut pool = free + legs.iter().map(|&(_, _, n)| n as u64).sum::<u64>() + raids.iter().map(|&(_, n)| n as u64).sum::<u64>();
    // Original legacy nominal claims retain their order and debt. Allocate
    // one actual loss between funded legacy stock and actual local refuel
    // boats first; the national debit below is still the only combat debit.
    let effective = aoww_types::cast::to_u64(raidable_convoys(w, host, owner, zone).max(0));
    let sunk_u64 = aoww_types::cast::to_u64(sunk);
    let refuel_loss = if effective == 0 { 0 } else { aoww_types::cast::to_u64(sunk_u64 as u128 * here as u128 / effective as u128) };
    let mut remaining = sunk_u64 - refuel_loss;
    let mut damaged = false;
    for (index, id, count) in legs {
        let loss =
            if pool == 0 { 0 } else { aoww_types::cast::to_u32((remaining as u128 * count as u128 / pool as u128).min(count as u128)) };
        pool -= count as u64;
        remaining -= loss as u64;
        if loss == 0 {
            continue;
        }
        damaged = true;
        if let Some(s) = w.logistics.transit.sailings.get_mut(index) {
            s.convoys -= loss;
        }
        lose_convoys_in(&mut split_landing(w), id, count, loss);
    }
    for shipment in w.naval.sea_shipments.iter_mut().filter(|s| s.owner == owner) {
        let matches = zone.is_none_or(|z| {
            shipment.route.provinces.iter().any(|&p| {
                w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea) && w.st.prov_sea_zone.get(p as usize) == Some(&z)
            })
        });
        if !matches {
            continue;
        }
        let count = shipment.convoys as u64;
        let loss =
            if pool == 0 { 0 } else { aoww_types::cast::to_u64((remaining as u128 * count as u128 / pool as u128).min(count as u128)) };
        shipment.convoys -= aoww_types::cast::to_u32(loss);
        pool -= count;
        remaining -= loss;
    }
    for shipment in w.naval.sea_supply_shipments.iter_mut().filter(|s| s.owner == owner) {
        let matches = zone.is_none_or(|z| {
            shipment.route.provinces.iter().any(|&p| {
                w.st.map.defs.get(p as usize).is_some_and(|d| d.kind == ProvKind::Sea) && w.st.prov_sea_zone.get(p as usize) == Some(&z)
            })
        });
        if !matches {
            continue;
        }
        let count = shipment.convoys as u64;
        let loss =
            if pool == 0 { 0 } else { aoww_types::cast::to_u64((remaining as u128 * count as u128 / pool as u128).min(count as u128)) };
        shipment.convoys -= aoww_types::cast::to_u32(loss);
        pool -= count;
        remaining -= loss;
    }
    host.sink_lend_lease_convoys(w, owner, zone, &mut pool, &mut remaining);
    let mut sunk_raids = Vec::new();
    for (id, count) in raids {
        let count = count as u64;
        let loss =
            if pool == 0 { 0 } else { aoww_types::cast::to_u64((remaining as u128 * count as u128 / pool as u128).min(count as u128)) };
        pool -= count;
        remaining -= loss;
        if loss > 0 && host.damage_raid_convoys(w, id, aoww_types::cast::to_u32(loss)) {
            sunk_raids.push(id);
        }
    }
    debug_assert_eq!(remaining, 0, "legacy loss allocation must settle exactly once");
    let mut refuel_pool = here;
    let mut refuel_remaining = refuel_loss;
    sink_sea_refuel_convoys(w, owner, zone, &mut refuel_pool, &mut refuel_remaining);
    debug_assert_eq!(refuel_remaining, 0, "physical fuel convoy loss must settle exactly once");
    w.pools.debit(Asset::Convoys, owner.index(), sunk);
    host.finish_sunk_raids(w, &sunk_raids);
    if damaged {
        host.reconcile_named_divisions(w);
        host.reconcile_equipment_deficits(w);
    }
    sunk
}

/// A division at sea loses the share of its strength and organisation that went down with `loss`
/// of its `count` convoys.
fn lose_convoys_in(m: &mut LandingMut, id: u32, count: u32, loss: u32) {
    if let Some(d) = m.divisions.iter_mut().find(|d| d.id == id) {
        d.strength = aoww_types::cast::to_i32(d.strength as i64 * (count - loss) as i64 / count as i64);
        d.org = aoww_types::cast::to_i32(d.org as i64 * (count - loss) as i64 / count as i64);
    }
}

/// Return to the original friendly coast, else the nearest friendly port.
/// Returns whether the division was lost (no friendly port to return to).
fn return_sailing(w: &mut World, host: &dyn NavalAirHost, sailing: &Sailing, index: usize) -> bool {
    w.logistics.transit.landings.retain(|l| l.division != sailing.division);
    let Some(from) = w.divisions.get(index).map(|d| d.loc as usize) else {
        return false;
    };
    let friendly = |p: usize| {
        w.controller.get(p).is_some_and(|&c| {
            c == CountryId(sailing.owner) || (!w.wars.at_war(sailing.owner, c.raw()) && host.is_ally(w, CountryId(sailing.owner), c))
        })
    };
    let destination = if w.st.map.defs.get(from).is_some_and(|p| p.coastal) && friendly(from) {
        Some(from)
    } else {
        let ports: Vec<_> = host
            .naval_base_provinces(w)
            .into_iter()
            .filter(|&p| {
                w.st.is_land(p as usize)
                    && w.st.map.defs.get(p as usize).is_some_and(|d| d.coastal)
                    && naval_base_level(w, p) > 0
                    && friendly(p as usize)
            })
            .collect();
        crate::sea_access::convoy_route(w, host, CountryId(sailing.owner), &[aoww_types::cast::to_u32(from)], &ports, true)
            .and_then(|route| route.provinces.last().copied())
            .map(|p| p as usize)
    };
    if !turn_back_in(&mut split_landing(w), index, destination) {
        return false;
    }
    destination.is_none()
}

/// A voyage that turns back puts its division ashore at `destination`, or loses it when there is
/// no port to return to. Returns whether the division was there.
fn turn_back_in(m: &mut LandingMut, index: usize, destination: Option<usize>) -> bool {
    let Some(d) = m.divisions.get_mut(index) else {
        return false;
    };
    if let Some(p) = destination {
        d.loc = aoww_types::cast::to_u32(p);
    } else {
        d.strength = 0;
        d.org = 0;
    }
    d.next = NO_HOP;
    d.order = NO_HOP;
    d.order_slot = NO_SLOT;
    d.front = aoww_types::CountryId(NONE);
    d.progress_m = 0;
    d.manual = true;
    true
}

/// A division that reaches an open beach goes ashore there. Returns its template, or `None` when
/// the division was not there.
fn land_in(m: &mut LandingMut, index: usize, target: u32) -> Option<u8> {
    let d = m.divisions.get_mut(index)?;
    d.loc = target;
    d.next = NO_HOP;
    d.progress_m = 0;
    d.manual = true;
    d.order = NO_HOP;
    d.order_slot = NO_SLOT;
    d.front = aoww_types::CountryId(NONE);
    d.entrenchment = 0;
    Some(d.template_id)
}

/// A division still crossing, or fighting for the beach in the hourly battles, keeps no land
/// orders. Returns whether the division was there.
fn stay_at_sea_in(m: &mut LandingMut, index: usize) -> bool {
    let Some(d) = m.divisions.get_mut(index) else {
        return false;
    };
    d.next = NO_HOP;
    d.progress_m = 0;
    d.manual = true;
    d.order = NO_HOP;
    true
}

pub fn naval_km(w: &World, from: usize, to: usize) -> f32 {
    let map = &w.st.map;
    let (Some(&(x0, y0)), Some(&(x1, y1))) = (map.centroid.get(from), map.centroid.get(to)) else {
        return 0.0;
    };
    let dx = (x1 - x0).abs();
    let dx = dx.min(map.width as f32 - dx);
    (dx * dx + (y1 - y0) * (y1 - y0)).sqrt() / w.st.defines.naval_range_to_ingame_distance
}

/// Read-only launch validation. Error order and skipped missing/dead/template-less divisions
/// match execution. A source route is searched once for all divisions boarding there.
fn prepare_naval_invasion_launch(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    target: u32,
    divisions: &[u32],
    days_left: u16,
    routes: &mut Vec<RouteView>,
) -> Result<NavalLaunch, NavalInvasionError> {
    if days_left > 0 {
        return Err(NavalInvasionError::Preparing);
    }
    let mut legs = Vec::new();
    let mut total = 0u64;
    let mut longest = 0.0f32;
    let mut source_routes = std::collections::BTreeMap::new();
    for &id in divisions {
        if division_in_airborne_transit(w, id) {
            return Err(NavalInvasionError::DivisionAssigned);
        }
        let Some(div) = w.divisions.iter().find(|x| x.id == id && x.owner == owner && x.strength > 0) else { continue };
        let Some(template) = w.training_state.templates.get(owner.index()).and_then(|t| t.get(div.template_id as usize)) else {
            continue;
        };
        let source_controller = w.controller.get(div.loc as usize).copied().unwrap_or(aoww_types::CountryId(NONE));
        if source_controller != owner && (w.wars.at_war(owner.raw(), source_controller.raw()) || !host.is_ally(w, owner, source_controller))
        {
            return Err(NavalInvasionError::SourceNotFriendly);
        }
        let target_controller = w.controller.get(target as usize).copied().unwrap_or(aoww_types::CountryId(NONE));
        if target_controller != owner && !host.is_ally(w, owner, target_controller) && !w.wars.at_war(owner.raw(), target_controller.raw())
        {
            return Err(NavalInvasionError::TargetNoLongerLegal);
        }
        let convoys = naval_invasion_convoys_for_template(w, owner, template);
        total += convoys as u64;
        let route = if let Some(route) = source_routes.get(&div.loc) {
            SeaRoute::clone(route)
        } else {
            let route = crate::sea_access::convoy_route(w, host, owner, &[div.loc], &[target], true);
            let control = route.as_ref().map(|r| invasion_sea_control(w, host, owner, r));
            routes.push(RouteView { source: div.loc, target, distance_m: route.as_ref().map(|r| r.distance_m), sea_control: control });
            let route = route.ok_or(NavalInvasionError::NoRoute)?;
            if control != Some(true) {
                return Err(NavalInvasionError::NoSeaControl);
            }
            source_routes.insert(div.loc, route.clone());
            route
        };
        longest = longest.max(route.distance_m as f32 / 1000.0);
        legs.push((id, convoys, route));
    }
    if legs.is_empty() {
        return Err(NavalInvasionError::NoLaunchableDivisions);
    }
    if naval_invasion_free_convoys(w, host, owner) < aoww_types::cast::to_i64(total) {
        return Err(NavalInvasionError::InsufficientConvoys);
    }
    let days = aoww_types::cast::f32_to_u32((longest / CONVOY_KM_PER_DAY).ceil()).max(1);
    Ok(NavalLaunch { legs, days })
}

/// Daily: preparation counts down; divisions at sea stay put and land when the crossing is over
/// (onto a province with no enemy division and still held by the owner or an enemy; otherwise they
/// turn back where they stand); dead divisions drop out.
pub fn tick_naval_invasions(w: &mut World, host: &dyn NavalAirHost) {
    let (hour, defines) = (w.day * 24, std::sync::Arc::clone(&w.st.defines));
    let divisions = &w.divisions;
    let landing_mods: BTreeMap<_, _> = divisions.iter().map(|d| (d.id, naval_landing_modifiers(w, host, d))).collect();
    let sailings = &w.logistics.transit.sailings;
    w.logistics.transit.landings.retain(|l| {
        divisions.iter().find(|d| d.id == l.division && d.strength > 0).is_some_and(|d| {
            sailings.iter().any(|s| s.division == d.id)
                || landing_mods.get(&d.id).is_some_and(|m| l.progress_with_country(hour, &defines, m) < 1.0)
        })
    });
    if w.naval.invasions.is_empty() && w.logistics.transit.sailings.is_empty() {
        return;
    }
    let preparation: Vec<_> = w
        .naval
        .invasions
        .iter()
        .map(|p| naval_plan_preparation_for_target(w, host, CountryId(p.owner), &p.divisions, Some(p.target)))
        .collect();
    let divisions = &w.divisions;
    for (p, (required, rate)) in w.naval.invasions.iter_mut().zip(preparation) {
        if p.days_left > 0 {
            p.preparation_work = p.preparation_work.saturating_add(rate).min(required);
            p.days_left = invasion_remaining_days(required, p.preparation_work, rate);
        }
        p.divisions.retain(|&id| divisions.iter().any(|d| d.id == id && d.owner == p.owner && d.strength > 0));
    }
    w.naval.invasions.retain(|p| !p.divisions.is_empty());
    let day = w.day;
    let sailings = std::mem::take(&mut w.logistics.transit.sailings);
    let sailing_ids: std::collections::HashSet<_> = sailings.iter().map(|s| s.division).collect();
    // Divisions with no port to return to are removed outright, so that the enemy
    // holding their old port cannot "capture" the equipment of a lost voyage.
    let mut lost = Vec::new();
    for s in sailings {
        let Some(i) = w.divisions.iter().position(|d| d.id == s.division && d.owner == s.owner && d.strength > 0) else { continue };
        if !sailing_route(w, &s).is_some_and(|route| convoy_route_open(w, host, CountryId(s.owner), &route, true)) {
            if return_sailing(w, host, &s, i) {
                lost.push(s.division);
            }
            continue;
        }
        let t = s.target as usize;
        let Some(&c) = w.controller.get(t) else {
            if return_sailing(w, host, &s, i) {
                lost.push(s.division);
            }
            continue;
        };
        let friendly = c == CountryId(s.owner) || (!w.wars.at_war(s.owner, c.raw()) && host.is_ally(w, CountryId(s.owner), c));
        let arrived = day >= s.arrive_day;
        let defended = w
            .divisions
            .iter()
            .any(|e| e.loc == s.target && e.strength > 0 && !sailing_ids.contains(&e.id) && w.wars.at_war(s.owner, e.owner.raw()));
        // A friendly target free of the enemy takes the division whatever its organisation:
        // the beach is already ours (e.g. it just won it in the hourly fight).
        let open = arrived && friendly && !defended && s.convoys > 0;
        // A friendly target still held by an enemy division cannot be fought for
        // (nobody attacks their own province): the voyage turns back.
        let stuck = arrived && friendly && defended;
        if !open
            && (s.convoys == 0
                || w.divisions.get(i).is_none_or(|d| d.org < ATTACK_MIN_ORG)
                || !w.st.is_land(t)
                || (!friendly && !w.wars.at_war(s.owner, c.raw()))
                || stuck)
        {
            if return_sailing(w, host, &s, i) {
                lost.push(s.division);
            }
            continue;
        }
        if open {
            let Some(template_id) = land_in(&mut split_landing(w), i, s.target) else {
                continue;
            };
            let marines = w
                .training_state
                .templates
                .get(s.owner as usize)
                .and_then(|t| t.get(template_id as usize))
                .is_some_and(|t| t.marines_only(&w.st.unit_data));
            if !w.logistics.transit.landings.iter().any(|l| l.division == s.division) {
                w.logistics.transit.landings.push(Landing::new(s.division, s.arrive_day * 24, marines));
            }
        } else if stay_at_sea_in(&mut split_landing(w), i) {
            w.logistics.transit.sailings.push(s);
        }
    }
    if !lost.is_empty() {
        split_landing(w).divisions.retain(|d| !lost.contains(&d.id));
        host.reconcile_equipment_deficits(w);
        host.reconcile_named_divisions(w);
    }
    w.naval.sailing_routes.retain(|id, _| w.logistics.transit.sailings.iter().any(|s| s.division == *id));
    w.logistics.transit.landings.sort_by_key(|l| l.division);
}

/// The actual launch paths of active voyages and the sea shipments.
pub fn state_sea_routes(w: &mut World, b: &mut Bin) {
    let mut entries: Vec<SavedSeaRoute> = if b.writing() {
        w.logistics
            .transit
            .sailings
            .iter()
            .filter_map(|s| sailing_route(w, s).map(|route| SavedSeaRoute { division: s.division, route }))
            .collect()
    } else {
        Vec::new()
    };
    entries.sort_by_key(|e| e.division);
    b.vec(&mut entries);
    if b.is_err() {
        return;
    }
    let mut routes = std::collections::BTreeMap::new();
    for entry in entries {
        let Some(s) = w.logistics.transit.sailings.iter().find(|s| s.division == entry.division) else {
            b.fail("orphan sea route");
            return;
        };
        if !aoww_world::sea_paths::valid(&w.st.map, &entry.route)
            || entry.route.provinces.last() != Some(&s.target)
            || !w.divisions.iter().any(|d| d.id == s.division && d.owner == s.owner && entry.route.provinces.first() == Some(&d.loc))
            || routes.insert(entry.division, entry.route).is_some()
        {
            b.fail("invalid or duplicate sea route");
            return;
        }
    }
    if routes.len() != w.logistics.transit.sailings.len() {
        b.fail("missing or duplicate voyage route");
        return;
    }
    if !b.writing() {
        w.naval.sailing_routes = routes;
    }
    b.vec(&mut w.naval.sea_shipments);
    if b.is_err() {
        return;
    }
    let mut keys = std::collections::BTreeSet::new();
    let mut reserved = vec![0u64; w.st.n_countries];
    for s in &w.logistics.transit.sailings {
        if let Some(n) = reserved.get_mut(s.owner as usize) {
            *n += s.convoys as u64;
        } else {
            b.fail("invalid voyage owner");
            return;
        }
    }
    for s in &w.naval.sea_shipments {
        if s.owner as usize >= w.st.n_countries
            || s.seller as usize >= w.st.n_countries
            || s.owner == s.seller
            || s.res as usize >= res::N
            || !keys.insert((s.owner, s.seller, s.res))
            || !aoww_world::sea_paths::valid(&w.st.map, &s.route)
        {
            b.fail("invalid or duplicate sea shipment");
            return;
        }
        if let Some(slot) = reserved.get_mut(s.owner as usize) {
            *slot += s.convoys as u64;
        }
    }
    if reserved.iter().zip(&w.pools.convoys).any(|(&n, &stock)| n > aoww_types::cast::to_u64(stock.max(0))) {
        b.fail("sea reservations exceed convoy stock");
    }
}

pub fn state_naval_invasions(world: &mut World, b: &mut Bin) {
    b.vec(&mut world.naval.invasions);
    b.vec(&mut world.logistics.transit.sailings);
    if world.naval.invasions.iter().any(|p| p.preparation_work == u64::MAX) {
        b.fail("invalid naval invasion preparation work");
    }
    b.vec(&mut world.logistics.transit.landings);
    if world.logistics.transit.landings.windows(2).any(|w| matches!(w, [a, b] if a.division >= b.division))
        || world.logistics.transit.landings.iter().any(|l| {
            let c = l.clock;
            c.last_hour < l.land_hour
                || c.last_hour > world.day.saturating_add(1).saturating_mul(24)
                || c.work > Landing::required_work(&world.st.defines)
                || !world.divisions.iter().any(|d| d.id == l.division)
        })
    {
        b.fail("invalid naval landing clock or identity");
    }
}
