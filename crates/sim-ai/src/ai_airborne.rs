//! Bounded AI airborne operations through the normal template, training and flight paths.
//! Engine policy and its limits are documented in docs/ai.md#ai-airborne.

use crate::AiHost;
use crate::ai_naval::{ai_naval_operation_targets, player_managed};
use aoww_save::Bin;
use aoww_types::{CountryId, NONE};
use aoww_world::DivisionOwnerMethods;
pub use aoww_world::state::ai_airborne::{AiAirborneOperation, AiAirborneStaging};
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::types::{AirMission, AirWing, AirWingType, Division};
use aoww_world::{NO_HOP, World};
use std::collections::BTreeSet;

const AI_AIRBORNE_DAYS: u32 = 5;
const AI_AIRBORNE_MAX_DIVISIONS: usize = 2;

/// A target remains visible during staging/preparation so joint air tasking
/// can establish the superiority the real takeoff validator will require.
pub fn ai_airborne_operation_targets(w: &World, owner: CountryId) -> Vec<u32> {
    w.army_command.ai_airborne_operations.get(&owner.raw()).map_or_else(Vec::new, |op| vec![op.target])
}

/// Forget invalid ownership receipts without interpreting manual orders as
/// AI property. A human takeover inherits all existing orders untouched.
pub fn prune_ai_airborne(w: &mut World) {
    let operations = std::mem::take(&mut w.army_command.ai_airborne_operations);
    for (owner, mut op) in operations {
        if op.owner != owner || w.alive.get(owner as usize) != Some(&true) || player_managed(w, owner as usize) {
            continue;
        }
        let plan_id = op.plan;
        let target = op.target;
        let started_day = op.started_day;
        let flight_owned = |world: &World, division| {
            plan_id.is_some_and(|plan| {
                world.air.airborne_runtime.flights.iter().any(|f| f.owner == owner && f.division == division && f.plan == Some(plan))
                    || world.air.airborne_runtime.history.iter().any(|f| {
                        f.owner == owner && f.division == division && f.target == target && f.started_hour / 24 >= started_day as u64
                    })
            })
        };
        let mut removed = Vec::new();
        op.staged.retain(|lease| {
            let keep = w.divisions.iter().any(|d| {
                let arrived = d.order == NO_HOP && d.loc == lease.base && d.next == NO_HOP;
                let assigned = plan_id
                    .is_some_and(|plan| w.air.invasions.iter().any(|p| p.id == plan && p.owner == owner && p.divisions.contains(&d.id)));
                let retained_order = d.order == lease.base || arrived || (d.order == NO_HOP && (assigned || flight_owned(w, d.id)));
                d.id == lease.division && d.owner == owner && d.strength > 0 && d.army == NONE && d.manual && retained_order
            });
            if !keep {
                removed.push(lease.division);
            }
            keep
        });
        if let Some(plan) = op.plan {
            match w.air.remove_air_invasion_divisions(plan, owner, &removed) {
                Some(true) => {
                    w.air.drop_air_invasion(plan, owner);
                    if !op.staged.iter().any(|lease| flight_owned(w, lease.division)) {
                        continue;
                    }
                }
                Some(false) => {}
                None => {
                    if !op.staged.iter().any(|lease| flight_owned(w, lease.division)) {
                        continue;
                    }
                }
            }
        }
        w.army_command.ai_airborne_operations.insert(owner, op);
    }
}

pub fn ai_airborne_strategy(w: &mut World, host: &dyn AiHost) {
    let outlook = crate::national::assess(w, host);
    airborne_operations(w, host, &outlook)
}

pub(crate) fn airborne_operations(w: &mut World, host: &dyn AiHost, outlook: &[crate::national::Outlook]) {
    prune_ai_airborne(w);
    for owner in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if player_managed(w, owner as usize) || w.alive.get(owner as usize) != Some(&true) {
            continue;
        }
        if w.day.is_multiple_of(AI_AIRBORNE_DAYS) {
            prepare_ai_airborne(w, host, CountryId(owner));
        }
        if let Some(mut op) = w.army_command.ai_airborne_operations.remove(&owner) {
            if advance_ai_airborne(w, host, &mut op) {
                w.army_command.ai_airborne_operations.insert(owner, op);
            }
            continue;
        }
        if !w.day.is_multiple_of(AI_AIRBORNE_DAYS)
            || outlook.get(owner as usize).is_some_and(|view| crate::national::pause_new_front(w, owner as usize, *view))
            || !w.wars.any(owner)
            || !aoww_world::helpers::paratroopers_researched(w, owner as usize)
            || w.st.defines.air_invasion_plan_cap == 0
            || w.st.defines.air_invasion_division_cap == 0
            || w.air.invasions.iter().any(|p| p.owner == owner)
            || w.air.airborne_runtime.flights.iter().any(|f| f.owner == owner)
        {
            continue;
        }
        let Some((target, base)) = ai_airborne_objective(w, host, CountryId(owner)) else {
            continue;
        };
        let mut op = AiAirborneOperation {
            owner,
            target,
            started_day: w.day,
            expires_day: w.day.saturating_add(w.st.defines.air_invasion_prepare_days.saturating_mul(2).saturating_add(7)),
            ..Default::default()
        };
        stage_ai_airborne(w, host, &mut op, base);
        if op.staged.is_empty() {
            if let Some(days) = recruit_ai_airborne(w, host, CountryId(owner), Some((base, target))) {
                op.expires_day = op.expires_day.saturating_add(days as u32);
            } else {
                continue;
            }
        }
        w.army_command.ai_airborne_operations.insert(owner, op);
    }
}

/// Engine rule (docs/ai.md#air-transport): in peace as in war, a country with the paratrooper
/// technology and transports for one operation (`paradrop_min_planes`) in wings or in store has
/// one paratrooper division raised ahead of time, so the first operation need not wait for
/// training. It does nothing once such a division exists or is in training.
fn prepare_ai_airborne(w: &mut World, host: &dyn AiHost, owner: CountryId) {
    let c = owner.index();
    let owner = owner.raw();
    if !aoww_world::helpers::paratroopers_researched(w, c) || w.army_command.ai_airborne_operations.contains_key(&owner) {
        return;
    }
    let transports = u64::try_from(w.pools.transports.get(c).copied().unwrap_or(0)).unwrap_or(0)
        + w.air.wings.iter().filter(|a| a.owner == owner && a.wing_type == AirWingType::Transport).map(|a| u64::from(a.count)).sum::<u64>();
    if transports < u64::from(w.st.defines.paradrop_min_planes.max(1)) {
        return;
    }
    let Some(templates) = w.training_state.templates.get(c) else { return };
    let paratrooper = |id: u32| templates.get(id as usize).is_some_and(|t| t.can_paradrop(&w.st.unit_data));
    if w.divisions.iter().any(|d| d.owner.index() == c && paratrooper(u32::from(d.template_id)))
        || w.training_state.training.get(c).is_some_and(|list| list.iter().any(|t| paratrooper(u32::from(t.template_id))))
    {
        return;
    }
    let _ = recruit_ai_airborne(w, host, CountryId(owner), None);
}

fn ai_airborne_base_wings(world: &World, host: &dyn aoww_ai_api::AiOperationsHost, owner: CountryId) -> Vec<AirWing> {
    let mut wings: Vec<_> = world
        .air
        .wings
        .iter()
        .filter(|w| {
            w.owner == owner
                && w.wing_type == AirWingType::Transport
                && w.count > 0
                && w.mission == AirMission::None
                && host.transport_base_available(world, w)
                && !host.airborne_transport_wing_reserved(world, w.id)
                && !world.logistics.transit.lifts.iter().any(|l| l.wing == w.id && l.until_day > world.day)
                && !host.raid_wing_busy(world, w.id)
        })
        .copied()
        .collect();
    wings.sort_by_key(|w| w.id);
    wings
}

/// Only enemy ports, victory points and an adjacent ground bridgehead are
/// objectives. At least one usable airport must physically lift the minimum
/// force; actual weather, crowding, fuel and route superiority are rechecked
/// by execute_air_invasion, never bypassed by this strategic shortlist.
fn ai_airborne_objective(world: &World, host: &dyn AiHost, owner: CountryId) -> Option<(u32, u32)> {
    let wings = ai_airborne_base_wings(world, host, owner);
    if wings.is_empty() {
        return None;
    }
    let naval: BTreeSet<_> = ai_naval_operation_targets(world, owner).into_iter().collect();
    let mut best: Option<(i64, u32, u32)> = None;
    for target in 0..world.controller.len() {
        if !world.st.is_land(target) || !world.controller.get(target).is_some_and(|&ctrl| world.wars.at_war(owner.raw(), ctrl.raw())) {
            continue;
        }
        let adjacent = world.st.map.neighbors(target).iter().any(|&p| world.controller.get(p as usize).copied() == Some(owner));
        let port = world.st.naval_bases.get(target).copied().unwrap_or(0) > 0;
        let vp = aoww_world::helpers::vp_of(world, target).max(0);
        if !adjacent && !port && vp == 0 {
            continue;
        }
        let defenders = world
            .divisions
            .iter()
            .filter(|d| d.loc == aoww_types::cast::to_u32(target) && d.strength > 0 && world.wars.at_war(owner.raw(), d.owner.raw()))
            .count();
        // A two-division raid does not knowingly attack a larger garrison.
        if defenders > AI_AIRBORNE_MAX_DIVISIONS {
            continue;
        }
        for wing in &wings {
            let location = host.air_base_location(world, wing.base_state as usize)?;
            let base = location.province;
            if world.controller.get(base as usize) != Some(&owner) || world.supply.get(base as usize).copied().unwrap_or(0) <= 0 {
                continue;
            }
            let planes: u64 = wings
                .iter()
                .filter(|w| w.base_state == wing.base_state)
                .map(|w| host.transport_planes_in_range(world, w, target) as u64)
                .sum();
            if planes < world.st.defines.paradrop_min_planes.max(1) as u64 {
                continue;
            }
            let Some(distance) = host.paradrop_km(world, wing.base_state, target) else {
                continue;
            };
            let near_naval =
                naval.contains(&aoww_types::cast::to_u32(target)) || world.st.map.neighbors(target).iter().any(|p| naval.contains(p));
            let score = vp.min(50) as i64 * 100 + i64::from(port) * 800 + i64::from(adjacent) * 250 + i64::from(near_naval) * 600
                - aoww_types::cast::to_i64(defenders) * 500
                - aoww_types::cast::f64_to_i64(distance.max(0.0));
            let candidate = (score, aoww_types::cast::to_u32(target), base);
            if best.is_none_or(|old| score > old.0 || (score == old.0 && (candidate.1, candidate.2) < (old.1, old.2))) {
                best = Some(candidate);
            }
        }
    }
    best.map(|(_, target, base)| (target, base))
}

fn ai_airborne_available_division(w: &World, host: &dyn aoww_ai_api::AiOperationsHost, owner: CountryId, d: &Division) -> bool {
    d.owner == owner
        && d.strength >= 800
        && d.org >= 700
        && d.army == NONE
        && !d.manual
        && !host.division_at_sea(w, d.id)
        && !host.division_in_airborne_transit(w, d.id)
        && !w.army_command.battle_plans.iter().any(|p| p.divisions.contains(&d.id))
        && !w.naval.invasions.iter().any(|p| p.divisions.contains(&d.id))
        && !w.air.invasions.iter().any(|p| p.divisions.contains(&d.id))
        && !w.logistics.transit.paradrops.iter().any(|p| p.division == d.id)
        && !host.raid_division_busy(w, d.id)
        && w.training_state
            .templates
            .get(owner.index())
            .and_then(|ts| ts.get(d.template_id as usize))
            .is_some_and(|t| t.can_paradrop(&w.st.unit_data))
}

fn stage_ai_airborne(world: &mut World, host: &dyn AiHost, op: &mut AiAirborneOperation, base: u32) {
    let mut reachable = BTreeSet::from([base]);
    let mut queue = std::collections::VecDeque::from([base]);
    while let Some(province) = queue.pop_front() {
        for &next in world.st.map.neighbors(province as usize) {
            if world.st.is_land(next as usize)
                && world.controller.get(next as usize).copied() == Some(aoww_types::CountryId(op.owner))
                && reachable.insert(next)
            {
                queue.push_back(next);
            }
        }
    }
    let capacity: u64 = ai_airborne_base_wings(world, host, CountryId(op.owner))
        .iter()
        .filter(|w| host.air_base_location(world, w.base_state as usize).is_some_and(|p| p.province == base))
        .map(|w| host.transport_planes_in_range(world, w, op.target as usize) as u64)
        .sum();
    let mut candidates: Vec<_> = world
        .divisions
        .iter()
        .filter(|d| ai_airborne_available_division(world, host, CountryId(op.owner), d))
        .filter(|d| {
            reachable.contains(&d.loc)
                && world.training_state.templates.get(op.owner as usize).and_then(|ts| ts.get(d.template_id as usize)).is_some_and(|t| {
                    host.paradrop_planes_needed_for(world, d, t).max(world.st.defines.paradrop_min_planes) as u64 <= capacity
                })
        })
        .map(|d| (host.naval_km(world, d.loc as usize, base as usize), d.id))
        .collect();
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let ids: Vec<_> = candidates
        .iter()
        .take(AI_AIRBORNE_MAX_DIVISIONS.min(world.st.defines.air_invasion_division_cap as usize))
        .map(|&(_, id)| id)
        .collect();
    for division in world.divisions.set_manual_order_where(|d| ids.contains(&d.id), true, base) {
        op.staged.push(AiAirborneStaging { division, base });
    }
    op.staged.sort_by_key(|s| s.division);
}

/// Create a one-battalion legal template only if none exists. The same
/// command checks native availability and pays the normal design XP.
/// Recruitment enters the real training queue; it cannot deploy instantly.
/// Raises one paratrooper division. With a `(base, target)` the division must fit the transports
/// that reach the target from that base and is sent to that base's state; without, in peace, any
/// legal paratrooper template will do.
fn recruit_ai_airborne(world: &mut World, host: &dyn AiHost, owner: CountryId, objective: Option<(u32, u32)>) -> Option<u16> {
    let c = owner.index();
    let capacity: Option<u64> = objective.map(|(base, target)| {
        ai_airborne_base_wings(world, host, owner)
            .iter()
            .filter(|w| host.air_base_location(world, w.base_state as usize).is_some_and(|p| p.province == base))
            .map(|w| host.transport_planes_in_range(world, w, target as usize) as u64)
            .sum()
    });
    let fits = |planes: u32| capacity.is_none_or(|cap| u64::from(planes) <= cap);
    let training_list = world.training_state.training.get(c)?;
    let templates = world.training_state.templates.get(c)?;
    if training_list.iter().any(|t| {
        templates
            .get(t.template_id as usize)
            .is_some_and(|t| t.can_paradrop(&world.st.unit_data) && fits(host.paradrop_planes_required(world, t)))
    }) {
        return training_list.iter().map(|t| t.days_left).max();
    }
    let existing = templates.iter().position(|t| t.can_paradrop(&world.st.unit_data) && fits(host.paradrop_planes_required(world, t)));
    let draft = if let Some(index) = existing {
        templates.get(index)?.clone()
    } else {
        let mut draft = DivisionTemplate { name: "AI Airborne".into(), ..Default::default() };
        draft.set_layout_cells(&[(0, 0, "paratrooper")], &world.st.unit_data).ok()?;
        draft
    };
    if !draft.can_paradrop(&world.st.unit_data) || !fits(host.paradrop_planes_required(world, &draft)) {
        return None;
    }
    let mp = draft.manpower_cost_from(&world.st.unit_data);
    let pool = if host.exile_host(world, owner).is_some() {
        world.people.exile.veteran_manpower.get(c).copied().unwrap_or(0)
    } else {
        world.pools.manpower.get(c).copied().unwrap_or(0)
    };
    let index = existing.unwrap_or(templates.len());
    if mp <= 0
        || pool < mp
        || training_list.len() >= 100
        || !host.airborne_equipment_available(world, owner, existing.map(aoww_types::cast::to_u8), &draft)
    {
        return None;
    }
    let (sf, other) = draft.special_forces_split(&world.st.unit_data);
    if !host.special_forces_change_allowed(world, owner, sf as i64, other as i64) {
        return None;
    }
    if existing.is_none() {
        let previous = world.training_state.templates.get(c).map_or(0, Vec::len);
        host.create_division_template(world, owner, draft).ok()?;
        if world.training_state.templates.get(c).map_or(0, Vec::len) != previous + 1 {
            return None;
        }
    }
    let t = world.training_state.templates.get(c).and_then(|ts| ts.get(index))?;
    let start = world.training_state.training.get(c).map_or(0, Vec::len);
    let days = host.country_training_days(world, owner, t);
    let manual = world.training_state.recruit_manual.get(c).copied().unwrap_or(false);
    let recruited = host.recruit_division(world, owner, aoww_types::cast::to_u8(index), 1);
    world.training_state.set_recruit_manual(c, manual);
    recruited.ok()?;
    if world.training_state.training.get(c).map_or(0, Vec::len) != start + 1 {
        return None;
    }
    if let Some((base, _)) = objective
        && let Some(state) = aoww_world::helpers::state_of_province(world, base)
        && let Some([item]) = world.training_state.training_run_mut(c, start..start + 1)
    {
        item.deploy_state = aoww_types::cast::to_u32(state);
    }
    Some(days)
}

fn release_ai_airborne(w: &mut World, host: &dyn aoww_ai_api::AiOperationsHost, op: &AiAirborneOperation) {
    if let Some(plan) = op.plan {
        w.air.drop_air_invasion(plan, op.owner);
    }
    for lease in &op.staged {
        if host.division_in_airborne_transit(w, lease.division) {
            continue;
        }
        w.divisions.set_manual_order_of_first(
            |d| d.id == lease.division && d.owner == op.owner && d.army == NONE && d.manual && (d.order == lease.base || d.order == NO_HOP),
            false,
            NO_HOP,
        );
    }
}

fn advance_ai_airborne(world: &mut World, host: &dyn AiHost, op: &mut AiAirborneOperation) -> bool {
    let owner = op.owner;
    let in_flight = op.staged.iter().any(|s| host.division_in_airborne_transit(world, s.division));
    let active_plan = op.plan.and_then(|id| world.air.invasions.iter().find(|p| p.id == id && p.owner == owner).cloned());
    if op.plan.is_some() && active_plan.is_none() {
        if in_flight {
            return true;
        }
        release_ai_airborne(world, host, op);
        return false;
    }
    let valid_target = world.controller.get(op.target as usize).is_some_and(|&holder| world.wars.at_war(owner, holder.raw()));
    if !valid_target || world.day > op.expires_day {
        if in_flight {
            return true;
        }
        release_ai_airborne(world, host, op);
        return false;
    }
    if op.staged.is_empty() {
        let Some((_, base)) = ai_airborne_objective(world, host, CountryId(owner)) else {
            return true;
        };
        stage_ai_airborne(world, host, op, base);
        if op.staged.is_empty() {
            return true;
        }
    }
    if op.staged.iter().any(|s| world.controller.get(s.base as usize) != Some(&aoww_types::CountryId(owner))) {
        release_ai_airborne(world, host, op);
        return false;
    }
    let ready: Vec<_> = op
        .staged
        .iter()
        .filter_map(|s| {
            world
                .divisions
                .iter()
                .find(|d| {
                    d.id == s.division && d.owner == owner && d.strength >= 800 && d.org >= 700 && d.loc == s.base && d.next == NO_HOP
                })
                .map(|d| d.id)
        })
        .collect();
    if ready.is_empty() {
        return true;
    }
    if op.plan.is_none() {
        let id = match host.create_air_invasion(world, CountryId(owner), op.target, &ready) {
            Ok(id) => {
                op.plan = Some(id);
                id
            }
            Err(_) => {
                release_ai_airborne(world, host, op);
                return false;
            }
        };
        let Some(base) = op.staged.iter().find(|s| ready.contains(&s.division)).map(|s| s.base) else {
            release_ai_airborne(world, host, op);
            return false;
        };
        let wings = ai_airborne_base_wings(world, host, CountryId(owner))
            .iter()
            .filter(|w| host.air_base_location(world, w.base_state as usize).is_some_and(|p| p.province == base))
            .map(|w| w.id)
            .collect::<Vec<_>>();
        if host.designate_airborne_transports(world, CountryId(owner), id, &wings).is_err() {
            release_ai_airborne(world, host, op);
            return false;
        }
    }
    let Some(id) = op.plan else {
        return true;
    };
    if world.air.invasions.iter().find(|p| p.id == id && p.owner == owner).is_some_and(|p| host.air_invasion_plan_days_left(world, p) == 0)
    {
        let _ = host.execute_air_invasion(world, CountryId(owner), id);
    }
    true
}

pub fn state_ai_airborne(w: &mut World, host: &dyn aoww_ai_api::AiOperationsHost, b: &mut Bin) {
    if b.writing() && w.army_command.ai_airborne_operations.iter().any(|(&owner, op)| owner != op.owner) {
        b.fail("invalid AI airborne operation key");
        return;
    }
    let mut rows: Vec<_> = w.army_command.ai_airborne_operations.values().cloned().collect();
    b.vec(&mut rows);
    if b.is_err() {
        return;
    }
    let mut divisions = BTreeSet::new();
    if rows.iter().zip(rows.iter().skip(1)).any(|(a, b)| a.owner >= b.owner)
        || rows.iter().any(|op| {
            op.owner as usize >= w.st.n_countries
                || op.target as usize >= w.controller.len()
                || !w.st.is_land(op.target as usize)
                || op.started_day > w.day
                || op.expires_day < op.started_day
                || op.staged.iter().zip(op.staged.iter().skip(1)).any(|(a, b)| a.division >= b.division)
                || op.staged.iter().any(|s| {
                    !divisions.insert(s.division)
                        || s.base as usize >= w.controller.len()
                        || !w.st.is_land(s.base as usize)
                        || !w.st.states.iter().enumerate().any(|(i, _)| host.air_base_location(w, i).is_some_and(|p| p.province == s.base))
                        || !w.divisions.iter().any(|d| d.id == s.division && d.owner == op.owner && d.strength > 0)
                })
                || op.plan.is_some_and(|id| {
                    !w.air.invasions.iter().any(|p| p.id == id && p.owner == op.owner && p.target == op.target)
                        && !w.air.airborne_runtime.flights.iter().any(|f| f.owner == op.owner && f.plan == Some(id))
                        && !w.air.airborne_runtime.history.iter().any(|f| {
                            f.owner == op.owner
                                && f.target == op.target
                                && op.staged.iter().any(|s| s.division == f.division)
                                && f.started_hour / 24 >= op.started_day as u64
                        })
                })
        })
    {
        b.fail("invalid AI airborne operation");
        return;
    }
    if !b.writing() {
        w.army_command.ai_airborne_operations = rows.into_iter().map(|op| (op.owner, op)).collect();
    }
}
