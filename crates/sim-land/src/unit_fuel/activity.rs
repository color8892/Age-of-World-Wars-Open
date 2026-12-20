//! Fuel activity rates and naval fuel settlement.
use super::base_fuel::{anonymous_fleet_fuel_counts, naval_ship_base_fuel_hour};
use super::types::naval_design_fuel_try_lock;
use super::{DesignFuel, FleetShips, MICRO, NavalFuelActivity, NavalFuelFleet, NavalFuelHourActivity, UnitFuelBuffer, micro};
use crate::LandHost;
use crate::world_view::{LandFuelMut, LandFuelRead, split_fuel};
use aoww_navy::naval_ship_runtime::{ShipId, ShipStatus};
use aoww_types::{CountryId, NONE};
use aoww_world::types::{Division, Fleet, NavalMission, VoyagePhase};
use aoww_world::{NO_HOP, RAIL_LAND, World};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub fn division_fuel_activity(w: &World, host: &dyn LandHost, d: &Division) -> f64 {
    division_fuel_activity_at_sea(w, host, d, host.division_at_sea(w, d.id))
}

pub fn fleet_fuel_activity(w: &World, host: &dyn LandHost, f: &Fleet) -> f64 {
    let hour = host.military_hour(w);
    naval_fuel_activity_rate(w, host, f, hour, fleet_has_fuel_movement(w, host, f), naval_fleet_in_combat_hour(w, host, f, hour))
}

pub fn naval_fleet_in_combat_hour(w: &World, host: &dyn LandHost, f: &Fleet, hour: u64) -> bool {
    let Some(&fleet) = w.naval.fleets.get(&f.id) else {
        return false;
    };
    let Some(zone) = host.naval_order_zone(w, f) else {
        return false;
    };
    w.naval.engagements.get(&zone).is_some_and(|e| {
        e.started_hour as u64 <= hour
            && e.last_hour.is_some_and(|last| (last as u64) <= hour && (last as u64).saturating_add(1) >= hour)
            && e.ships.iter().any(|row| {
                // The ship lookup first: it rejects other fleets' ships without the participant scan.
                w.naval
                    .runtime
                    .ship(ShipId(row.ship))
                    .is_some_and(|s| s.owner == f.owner && s.fleet == Some(fleet) && s.hp > 0.0 && s.status == ShipStatus::Available)
                    && e.participants.iter().flatten().any(|&id| id == row.ship)
            })
    })
}

type Participants = std::sync::Arc<BTreeSet<u64>>;

/// Scoped to one immutable position snapshot. A fleet needs a live member
/// in both the engagement rows and the participant list. Once admitted,
/// fuel accounting uses the full participant list, as in individual orders.
#[derive(Default)]
struct CombatIndex(BTreeMap<(u64, u16, u16), Participants>);

impl CombatIndex {
    fn new(w: &World, hour: u64) -> Self {
        let mut index = Self::default();
        for (&zone, e) in &w.naval.engagements {
            if u64::from(e.started_hour) > hour || !e.last_hour.is_some_and(|last| matches!(hour.checked_sub(u64::from(last)), Some(0 | 1)))
            {
                continue;
            }
            let ids = Participants::new(e.participants.iter().flatten().copied().collect());
            for row in &e.ships {
                if ids.contains(&row.ship)
                    && let Some(s) = w.naval.runtime.ship(ShipId(row.ship))
                    && s.hp > 0.0
                    && s.status == ShipStatus::Available
                    && let Some(fleet) = s.fleet
                {
                    index.0.entry((fleet.0, s.owner, zone)).or_insert_with(|| ids.clone());
                }
            }
        }
        index
    }

    fn participants(&self, w: &World, host: &dyn LandHost, f: &Fleet) -> Option<&Participants> {
        if self.0.is_empty() {
            return None;
        }
        let fleet = w.naval.fleets.get(&f.id)?;
        self.0.get(&(fleet.0, f.owner, host.naval_order_zone(w, f)?))
    }
}

pub fn naval_combat_fleets(w: &World, host: &dyn LandHost, hour: u64) -> BTreeSet<u32> {
    let index = CombatIndex::new(w, hour);
    if index.0.is_empty() {
        return BTreeSet::new();
    }
    w.naval.fleet_registry.fleets.iter().filter(|f| index.participants(w, host, f).is_some()).map(|f| f.id).collect()
}

pub fn naval_fuel_activity_rate(w: &World, host: &dyn LandHost, f: &Fleet, _hour: u64, moved: bool, fighting: bool) -> f64 {
    naval_fuel_activity_rate_parts(w, host, f.id, CountryId(f.owner), f.mission, f.target_zone.is_some(), moved, fighting)
}

/// A preflight transfers oil only. Navigation pays after measuring real
/// movement, before docking or merging can change the paying identity.
pub fn settle_naval_fuel_hour(w: &mut World, host: &dyn LandHost, f: &Fleet, hour: u64, moved: bool) {
    let ships = super::base_fuel::fleet_ships(w);
    let handle = w.naval.naval_design_fuel.handle();
    match naval_design_fuel_try_lock(&handle, w, host) {
        Some(mut state) => settle_naval_fuel_hour_with(w, host, f, hour, moved, &ships, state.designs()),
        None => settle_naval_fuel_hour_with(w, host, f, hour, moved, &ships, &mut DesignFuel::default()),
    }
}

/// `scratch_paying` is a reusable buffer; its contents on entry are ignored.
pub fn settle_naval_fuel_hour_parts_with(
    w: &mut World,
    host: &dyn LandHost,
    f: NavalFuelFleet,
    hour: u64,
    activity: NavalFuelHourActivity,
    ships: &FleetShips,
    designs: &mut DesignFuel,
    scratch_paying: &mut Vec<(u64, f64)>,
) {
    let members = w.naval.fleets.get(&f.id).and_then(|runtime| ships.get(&(runtime.0, f.owner))).map_or(&[][..], Vec::as_slice);
    let ids = activity
        .order_zone
        .filter(|_| activity.fighting)
        .and_then(|z| w.naval.engagements.get(&z))
        .map(|e| Participants::new(e.participants.iter().flatten().copied().collect()))
        .filter(|ids| !ids.is_empty());
    let planned = plan_fleet(w, host, f, activity.moved, ids, members.iter().copied(), designs, None, std::mem::take(scratch_paying));
    pay_fleet(w, host, hour, &planned);
    *scratch_paying = planned.ships;
}

struct FleetPlan {
    fleet: NavalFuelFleet,
    ships: Vec<(u64, f64)>,
    anonymous: f64,
    moved: bool,
    combat_ids: Option<Participants>,
    rate_idle: f64,
    rate_moved: f64,
    rate_combat: f64,
    rate_moved_combat: f64,
}

fn plan_fleet(
    w: &World,
    host: &dyn LandHost,
    f: NavalFuelFleet,
    moved: bool,
    combat_ids: Option<Participants>,
    members: impl Iterator<Item = (u64, usize, bool)>,
    designs: &mut DesignFuel,
    shared: Option<&DesignFuel>,
    mut ships: Vec<(u64, f64)>,
) -> FleetPlan {
    let has_tz = f.target_zone.is_some();
    let rate_idle = naval_fuel_activity_rate_parts(w, host, f.id, CountryId(f.owner), f.mission, has_tz, false, false);
    let rate_moved =
        if moved { naval_fuel_activity_rate_parts(w, host, f.id, CountryId(f.owner), f.mission, has_tz, true, false) } else { rate_idle };
    let rate_combat = if combat_ids.is_some() {
        naval_fuel_activity_rate_parts(w, host, f.id, CountryId(f.owner), f.mission, has_tz, false, true)
    } else {
        rate_idle
    };
    let rate_moved_combat = if moved && combat_ids.is_some() {
        naval_fuel_activity_rate_parts(w, host, f.id, CountryId(f.owner), f.mission, has_tz, true, true)
    } else if moved {
        rate_moved
    } else {
        rate_combat
    };
    let mult = w.st.defines.supply_routing.navy_fuel_cost_mult as f64;
    let mut counts = [0u32; 3];
    ships.clear();
    for (id, class, available) in members {
        if let Some(slot) = counts.get_mut(class) {
            *slot += 1;
        }
        if available && let Some(ship) = w.naval.runtime.ship(ShipId(id)) {
            ships.push((id, super::base_fuel::naval_ship_raw_fuel_hour_cached(w, host, ship, designs, shared) * mult));
        }
    }
    let anonymous = anonymous_fleet_fuel_counts(w, f.capitals, f.screens, f.submarines, counts);
    FleetPlan { fleet: f, ships, anonymous, moved, combat_ids, rate_idle, rate_moved, rate_combat, rate_moved_combat }
}

/// A payment run belongs to one fleet. The fleet buffer remains at the
/// same index until the next fleet. Activity rows are shared by every
/// fleet and can be inserted mid-run, so their hint is always verified.
struct FleetPayment {
    id: u32,
    buffer: Option<usize>,
    next_activity: usize,
}

impl FleetPayment {
    fn checked(w: &World, owner: CountryId, id: u32, hour: u64) -> Option<Self> {
        let buffer = w.logistics.unit_fuel_buffers.binary_search_by_key(&(1, owner.raw(), id), |b| (b.branch, b.owner, b.id)).ok();
        if let Some(b) = buffer.and_then(|i| w.logistics.unit_fuel_buffers.get(i))
            && (b.last_consume_hour.is_some_and(|old| old > hour) || b.last_refill_hour.is_some_and(|old| old > hour))
        {
            return None;
        }
        Some(Self { id, buffer, next_activity: 0 })
    }
}

fn pay_fleet(w: &mut World, host: &dyn LandHost, hour: u64, plan: &FleetPlan) {
    let FleetPlan { fleet: f, moved, ref combat_ids, rate_idle, rate_moved, rate_combat, rate_moved_combat, anonymous, .. } = *plan;
    if w.alive.get(f.owner as usize) != Some(&true) || w.logistics.unit_fuel_last_hour.is_some_and(|old| old > hour) {
        return;
    }
    let Some(mut payment) = FleetPayment::checked(w, CountryId(f.owner), f.id, hour) else { return };
    for &(ship, base) in &plan.ships {
        let sailed = moved && !host.naval_ship_in_chase(w, ship);
        let rate = match (sailed, combat_ids.as_ref().is_some_and(|ids| ids.contains(&ship))) {
            (false, false) => rate_idle,
            (true, false) => rate_moved,
            (false, true) => rate_combat,
            (true, true) => rate_moved_combat,
        };
        pay_naval_fuel_activity_checked(w, 1, CountryId(f.owner), ship, Some(&mut payment), hour, base, rate);
    }
    if anonymous > 0.0 {
        pay_naval_fuel_activity_checked(w, 0, CountryId(f.owner), f.id as u64, Some(&mut payment), hour, anonymous, rate_idle);
    }
}

/// Orders, fleet membership, readiness and designs are fixed by the navigation
/// pass. Plan on that immutable view, then settle in registry and ship ID order.
/// A debit may insert a buffer or raise an earlier charge from the same hour.
pub fn settle_navigation_fuel(w: &mut World, host: &dyn LandHost, hour: u64, moved: &BTreeSet<u32>) {
    use rayon::prelude::*;
    if w.logistics.unit_fuel_last_hour.is_some_and(|previous| previous > hour) {
        return;
    }
    let fleets = &w.naval.fleet_registry.fleets;
    // Movement can change the actual zone. Rebuild before planning payments.
    let combat = CombatIndex::new(w, hour);
    let build = |f: &Fleet, designs: &mut DesignFuel, shared: Option<&DesignFuel>| {
        if w.alive.get(f.owner as usize) != Some(&true) || w.naval.refit_voyages.values().any(|v| v.fleet == f.id) {
            return None;
        }
        let ids = combat.participants(w, host, f).cloned();
        let members = w
            .naval
            .fleets
            .get(&f.id)
            .into_iter()
            .flat_map(|&id| w.naval.runtime.fleet_active_ships(id))
            .filter(|ship| ship.owner == f.owner)
            .map(|ship| (ship.id.0, super::types::ship_role_class(ship), ship.hp > 0.0 && ship.status == ShipStatus::Available));
        let size = w.naval.fleets.get(&f.id).and_then(|&id| w.naval.runtime.fleet(id)).map_or(0, |r| r.members.len());
        Some(plan_fleet(w, host, f.into(), moved.contains(&f.id), ids, members, designs, shared, Vec::with_capacity(size)))
    };
    let workers = rayon::current_num_threads().min(8);
    let plans: Vec<_> = if workers > 1
        && aoww_types::parallel::FLEET_FUEL_ACTIVITY_FLEETS.open(fleets.len())
        && host.independent_modifier_reads()
        && !host.cache_mode_bypassed()
    {
        // Detach only the derived table. No design lock is held across Rayon.
        // Restore under a fresh stamp check, preserving concurrent inserts.
        let mut shared = super::types::naval_design_fuel_with(w, host, std::mem::take);
        let chunk = fleets.len().div_ceil(workers).max(16);
        let parts: Vec<_> = fleets
            .par_chunks(chunk)
            .map(|rows| {
                let mut cold = DesignFuel::default();
                let plans: Vec<_> = rows.iter().filter_map(|f| build(f, &mut cold, Some(&shared))).collect();
                (plans, cold)
            })
            .collect();
        let mut plans = Vec::with_capacity(fleets.len());
        for (batch, cold) in parts {
            plans.extend(batch);
            shared.0.extend(cold.0);
        }
        super::types::naval_design_fuel_with(w, host, |designs| {
            shared.0.extend(std::mem::take(&mut designs.0));
            *designs = shared;
        });
        plans
    } else {
        super::types::naval_design_fuel_with(w, host, |designs| fleets.iter().filter_map(|f| build(f, designs, None)).collect())
    };
    for plan in &plans {
        pay_fleet(w, host, hour, plan);
    }
}

pub fn pay_naval_fuel_activity(w: &mut World, kind: u8, owner: CountryId, id: u64, fleet: Option<u32>, hour: u64, base: f64, rate: f64) {
    if kind > 1 || base <= 0.0 || !base.is_finite() || w.alive.get(owner.index()) != Some(&true) {
        return;
    }
    if w.logistics.unit_fuel_last_hour.is_some_and(|old| old > hour) {
        return;
    }
    let mut payment = match fleet {
        Some(fleet) => {
            let Some(valid) = FleetPayment::checked(w, owner, fleet, hour) else { return };
            Some(valid)
        }
        None => None,
    };
    pay_naval_fuel_activity_checked(w, kind, owner, id, payment.as_mut(), hour, base, rate);
}

/// Called on positive chase sweeps and accepted gun steps before losses or
/// retreat can remove the hull from its original physical fuel store.
pub fn settle_naval_ship_fuel_event(w: &mut World, host: &dyn LandHost, ships: &[u64], hour: u64, combat: bool) {
    // Every quote is read before the first payment, so each (owner, runtime fleet) finds
    // its registry fleet and activity rate once.
    let quotes: Vec<_> = {
        let mut parents: BTreeMap<(u16, u64), Option<(u32, f64)>> = BTreeMap::new();
        ships
            .iter()
            .filter_map(|&id| {
                let s = w.naval.runtime.ship(ShipId(id)).filter(|s| s.hp > 0.0 && s.status == ShipStatus::Available)?;
                let (fleet, rate) = if let Some(runtime) = s.fleet {
                    let found = *parents.entry((s.owner, runtime.0)).or_insert_with(|| {
                        let f = w
                            .naval
                            .fleet_registry
                            .fleets
                            .iter()
                            .find(|f| f.owner == s.owner && w.naval.fleets.get(&f.id) == Some(&runtime))?;
                        Some((f.id, naval_fuel_activity_rate(w, host, f, hour, true, combat)))
                    });
                    let (fleet, rate) = found?;
                    (Some(fleet), rate)
                } else if combat {
                    (None, w.st.defines.supply_routing.navy_combat_fuel_cost as f64)
                } else {
                    (None, w.st.defines.supply_routing.navy_hold_mission_movement_cost as f64)
                };
                Some((s.owner, id, fleet, naval_ship_base_fuel_hour(w, host, s), rate))
            })
            .collect()
    };
    for (owner, id, fleet, base, rate) in quotes {
        pay_naval_fuel_activity(w, 1, CountryId(owner), id, fleet, hour, base, rate);
    }
}

pub fn state_naval_fuel_activity(w: &mut World, b: &mut aoww_save::Bin) {
    b.vec(split_fuel(w).0.fuel_activity);
    let now = w.day as u64 * 24 + 24;
    if !w.naval.fuel_activity.windows(2).all(|r| matches!(r, [a, b] if a.key() < b.key()))
        || w.naval.fuel_activity.iter().any(|r| {
            r.kind > 1
                || r.owner as usize >= w.st.n_countries
                || r.hour >= now
                || r.kind != 1 && r.id > u32::MAX as u64
                || r.base_micro == 0 && r.requested_micro != 0
        })
    {
        b.fail("invalid naval hourly fuel activity");
    }
}

pub fn naval_fuel_activity_references_valid(w: &World) -> bool {
    w.naval.fuel_activity.iter().all(|r| {
        if r.kind == 1 {
            w.naval.runtime.ship(ShipId(r.id)).is_some()
                && (w
                    .logistics
                    .unit_fuel_buffers
                    .iter()
                    .any(|b| b.branch == 1 && b.owner == r.owner && b.last_consume_hour.is_some_and(|h| h >= r.hour))
                    || w.logistics
                        .repair_ship_fuel
                        .iter()
                        .any(|b| b.owner == r.owner && b.ship == r.id && b.last_consume_hour.is_some_and(|h| h >= r.hour)))
        } else {
            r.kind == 0
                && w.logistics
                    .unit_fuel_buffers
                    .iter()
                    .any(|b| b.branch == 1 && b.owner == r.owner && b.id as u64 == r.id && b.last_consume_hour.is_some_and(|h| h >= r.hour))
        }
    })
}

pub fn division_fuel_activity_at_sea(w: &World, host: &dyn LandHost, d: &Division, at_sea: bool) -> f64 {
    division_fuel_activity_with_context(w, d, at_sea, host.division_in_airborne_transit(w, d.id), None)
}

pub fn division_fuel_activity_with_context(
    w: &World,
    d: &Division,
    at_sea: bool,
    in_airborne_transit: bool,
    exercising_armies: Option<&HashSet<(u16, u16)>>,
) -> f64 {
    let rules = &w.st.defines.supply_routing;
    let moving = d.next != NO_HOP || d.progress_m > 0 || d.order != NO_HOP && d.order != d.loc;
    let fighting = w.army_command.front_line.binary_search(&d.id).is_ok()
        || w.combat.pressure.get(d.loc as usize).copied().unwrap_or(0) > 0
        || moving && w.controller.get(d.next as usize).is_some_and(|&owner| owner != NONE && w.wars.at_war(d.owner.raw(), owner.raw()));
    let training = match exercising_armies {
        Some(set) => !set.is_empty() && set.contains(&(d.owner.raw(), d.army)),
        None => w.army_command.armies.iter().any(|a| a.owner == d.owner && aoww_types::cast::to_u16(a.id) == d.army && a.exercising),
    };
    let strategic = !in_airborne_transit
        && !at_sea
        && moving
        && !fighting
        && w.logistics.rail_connected.get(d.loc as usize) == Some(&RAIL_LAND)
        && w.logistics.rail_connected.get(d.next as usize) == Some(&RAIL_LAND)
        && w.combat.incoming.get(d.loc as usize).copied().unwrap_or(0) == 0
        && !w
            .st
            .map
            .neighbors(d.loc as usize)
            .iter()
            .any(|&p| w.controller.get(p as usize).is_some_and(|&c| w.wars.at_war(d.owner.raw(), c.raw())));
    aoww_logistics::fuel::division_fuel_activity_rate(
        aoww_logistics::fuel::DivisionFuelActivityInput { in_airborne_transit, at_sea, moving, fighting, training, strategic },
        aoww_logistics::fuel::DivisionFuelActivityMultipliers {
            naval_transfer: rules.army_naval_transfer_fuel_mult,
            strategic_deployment: rules.army_strategic_deployment_fuel_mult,
            combat: rules.army_combat_fuel_mult,
            movement: rules.army_movement_fuel_mult,
            training: rules.army_training_fuel_mult,
            idle: rules.army_idle_fuel_mult,
        },
    )
}

/// Mirror navigation's movable participants and remaining physical edge.
pub fn fleet_has_fuel_movement(w: &World, host: &dyn LandHost, f: &Fleet) -> bool {
    if w.naval.hold_orders.get(&f.id).is_some_and(|o| o.stay || o.port.is_none()) {
        return false;
    }
    if w.naval.refit_voyages.values().any(|v| v.fleet == f.id && v.phase == VoyagePhase::Docked) {
        return false;
    }
    let Some(&fleet) = w.naval.fleets.get(&f.id) else {
        return false;
    };
    let Some(row) = w.naval.navigation_runtime.fleets.iter().find(|r| r.fleet == fleet.0 && r.owner == f.owner) else {
        return false;
    };
    let Some(&from) = row.route.get(row.leg as usize) else {
        return false;
    };
    if w.naval.refit_voyages.values().any(|v| v.fleet == f.id) {
        if !host.naval_refit_movement_intent(w, f.id) {
            return false;
        }
    } else {
        let Some(&to) = row.route.get(row.leg as usize + 1) else {
            return false;
        };
        let Some(offset) = w.st.map.neighbors(from as usize).iter().position(|&p| p == to) else {
            return false;
        };
        if !host.sea_edge_allowed(w, CountryId(f.owner), from, to, true) {
            return false;
        }
        let Some(start) = w.st.map.adj_start.get(from as usize).copied() else {
            return false;
        };
        let Some(&adj_len) = w.st.map.adj_len_m.get(start as usize + offset) else {
            return false;
        };
        let length = adj_len.max(1) as u64 * 1000;
        if row.progress_mm >= length {
            return false;
        }
    }
    w.naval
        .runtime
        .active_ships()
        .filter(|s| {
            s.owner == f.owner
                && s.fleet == Some(fleet)
                && s.status == ShipStatus::Available
                && s.hp > 0.0
                && !host.naval_ship_in_chase(w, s.id.0)
        })
        .map(|s| host.naval_effective_ship_speed(w, s.id.0, from))
        .reduce(f64::min)
        .is_some_and(|speed| speed > 0.0)
}

pub fn naval_fuel_activity_rate_parts(
    w: &World,
    host: &dyn LandHost,
    fleet_id: u32,
    owner: CountryId,
    mission: NavalMission,
    has_target_zone: bool,
    moved: bool,
    fighting: bool,
) -> f64 {
    let rules = &w.st.defines.supply_routing;
    let refit_transit =
        w.naval.refit_voyages.values().any(|v| v.fleet == fleet_id && matches!(v.phase, VoyagePhase::Outbound | VoyagePhase::Returning));
    let mission_kind = match mission {
        NavalMission::Hold => aoww_logistics::fuel::NavalFuelMissionKind::Hold,
        NavalMission::Patrol => aoww_logistics::fuel::NavalFuelMissionKind::Patrol,
        NavalMission::StrikeForce => aoww_logistics::fuel::NavalFuelMissionKind::StrikeForce,
        NavalMission::ConvoyRaiding => aoww_logistics::fuel::NavalFuelMissionKind::ConvoyRaiding,
        NavalMission::ConvoyEscort => aoww_logistics::fuel::NavalFuelMissionKind::ConvoyEscort,
        NavalMission::MineLaying => aoww_logistics::fuel::NavalFuelMissionKind::MineLaying,
        NavalMission::MineSweeping => aoww_logistics::fuel::NavalFuelMissionKind::MineSweeping,
        NavalMission::Training => aoww_logistics::fuel::NavalFuelMissionKind::Training,
        NavalMission::NavalInvasionSupport => aoww_logistics::fuel::NavalFuelMissionKind::NavalInvasionSupport,
    };
    let on_friendly_port_idle = mission == NavalMission::NavalInvasionSupport
        && !moved
        && w.naval.fleets.get(&fleet_id).is_some_and(|runtime| {
            w.naval
                .navigation_runtime
                .fleets
                .binary_search_by_key(&runtime.0, |r| r.fleet)
                .ok()
                .and_then(|i| w.naval.navigation_runtime.fleets.get(i))
                .is_some_and(|r| r.progress_mm == 0 && r.province().is_some_and(|p| host.is_port_of(w, p as usize, owner)))
        });
    aoww_logistics::fuel::naval_fuel_activity_rate(
        aoww_logistics::fuel::NavalFuelActivityInput {
            mission: mission_kind,
            moved,
            fighting,
            refit_transit,
            on_friendly_port_idle,
            has_target_zone,
        },
        &aoww_logistics::fuel::NavalFuelActivityRates {
            combat_cost: rules.navy_combat_fuel_cost,
            hold_movement_cost: rules.navy_hold_mission_movement_cost,
            on_base_cost: rules.navy_on_base_fuel_cost,
            strike_force_on_base_mult: rules.navy_strike_force_on_base_fuel_cost,
            mission_costs: rules.navy_mission_fuel_costs,
        },
    )
}

/// `ships` and `designs` must describe the current runtime; paying fuel never changes either.
pub fn settle_naval_fuel_hour_with(
    w: &mut World,
    host: &dyn LandHost,
    f: &Fleet,
    hour: u64,
    moved: bool,
    ships: &FleetShips,
    designs: &mut DesignFuel,
) {
    let fighting = naval_fleet_in_combat_hour(w, host, f, hour);
    let order_zone = if fighting { host.naval_order_zone(w, f) } else { None };
    let activity = NavalFuelHourActivity { moved, fighting, order_zone };
    settle_naval_fuel_hour_parts_with(w, host, NavalFuelFleet::from(f), hour, activity, ships, designs, &mut Vec::new());
}

fn pay_naval_fuel_activity_checked(
    w: &mut World,
    kind: u8,
    owner: CountryId,
    id: u64,
    fleet: Option<&mut FleetPayment>,
    hour: u64,
    base: f64,
    rate: f64,
) {
    let (mut fuel, read) = split_fuel(w);
    pay_naval_fuel_activity_checked_in(&mut fuel, read, kind, owner, id, fleet, hour, base, rate);
}

/// [`pay_naval_fuel_activity_checked`] on the fuel view.
fn pay_naval_fuel_activity_checked_in(
    fuel: &mut LandFuelMut,
    read: LandFuelRead,
    kind: u8,
    owner: CountryId,
    id: u64,
    fleet: Option<&mut FleetPayment>,
    hour: u64,
    base: f64,
    rate: f64,
) {
    if kind > 1 || base <= 0.0 || !base.is_finite() {
        return;
    }
    let ship_index = if fleet.is_none() {
        let Ok(i) = fuel.repair_ship_fuel.binary_search_by_key(&(owner, id), |b| (CountryId(b.owner), b.ship)) else {
            return;
        };
        let Some(b) = fuel.repair_ship_fuel.get(i) else {
            return;
        };
        if b.last_consume_hour.is_some_and(|old| old > hour) || b.last_refill_hour.is_some_and(|old| old > hour) {
            return;
        }
        Some(i)
    } else {
        None
    };
    let key = (kind, owner.raw(), id);
    // Most consecutive fleet members are neighbours in this ordered
    // ledger. Transfers, losses, anonymous rows and new ships can break
    // that run, so only skip the search for a matching complete key.
    let hint = fleet.as_ref().map(|p| p.next_activity);
    let i = if let Some(i) = hint
        && fuel.fuel_activity.get(i).is_some_and(|r| r.key() == key)
    {
        i
    } else {
        match fuel.fuel_activity.binary_search_by_key(&key, NavalFuelActivity::key) {
            Ok(i) => i,
            Err(i) => {
                fuel.fuel_activity
                    .insert(i, NavalFuelActivity { kind, owner: owner.raw(), id, hour, base_micro: micro(base), requested_micro: 0 });
                i
            }
        }
    };
    let Some(r) = fuel.fuel_activity.get_mut(i) else {
        return;
    };
    if r.hour > hour {
        return;
    }
    if r.hour < hour {
        *r = NavalFuelActivity { kind, owner: owner.raw(), id, hour, base_micro: micro(base), requested_micro: 0 };
    }
    let target = micro(r.base_micro as f64 / MICRO as f64 * rate).max(r.requested_micro);
    let delta = target - r.requested_micro;
    r.requested_micro = target;
    if let Some(index) = ship_index {
        let Some(b) = fuel.repair_ship_fuel.get_mut(index) else {
            return;
        };
        let actual = delta.min(b.stored_micro).min(u64::MAX - b.consumed_micro);
        b.stored_micro -= actual;
        b.consumed_micro += actual;
        b.last_consume_hour = Some(b.last_consume_hour.map_or(hour, |old| old.max(hour)));
        return;
    }
    let Some(payment) = fleet else {
        return;
    };
    payment.next_activity = i + 1;
    let fleet = payment.id;
    let index = match payment.buffer {
        Some(i) => i,
        None => {
            let key = (1, owner, fleet);
            let i = match fuel.unit_fuel_buffers.binary_search_by_key(&key, |b| (b.branch, CountryId(b.owner), b.id)) {
                Ok(i) => i,
                Err(i) => {
                    fuel.unit_fuel_buffers.insert(
                        i,
                        UnitFuelBuffer {
                            branch: 1,
                            owner: owner.raw(),
                            id: fleet,
                            capacity_micro: micro(base * read.st.defines.supply_routing.unit_fuel_capacity_hours as f64),
                            ..Default::default()
                        },
                    );
                    i
                }
            };
            payment.buffer = Some(i);
            i
        }
    };
    let Some(b) = fuel.unit_fuel_buffers.get_mut(index) else {
        return;
    };
    let actual = delta.min(b.stored_micro).min(u64::MAX - b.consumed_micro);
    b.stored_micro -= actual;
    b.consumed_micro += actual;
    b.last_consume_hour = Some(b.last_consume_hour.map_or(hour, |old| old.max(hour)));
}
