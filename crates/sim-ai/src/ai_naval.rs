//! Bounded naval campaigns using physical ports, routes and the player's invasion lifecycle.
//! Rules and scoring are explicit engine policy; see docs/ai.md#ai-naval-invasion.

use crate::{AI_RULES_NAVAL, AiHost};
use aoww_data::map::ProvKind;
use aoww_navy::naval_invasion::NavalInvasion;
use aoww_save::Bin;
use aoww_types::{CountryId, NONE};
use aoww_world::DivisionOwnerMethods;
pub use aoww_world::state::ai_naval::AiNavalStaging;
use aoww_world::types::{AirMission, Division};
use aoww_world::{FULL, NO_HOP, World};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const AI_NAVAL_DAYS: u32 = 5;
const MIN_STRENGTH: i32 = 800;
const MIN_ORG: i32 = 700;
const MIN_FIELD_DIVISIONS: usize = 8;
pub const SOURCE_PORT_BUDGET: usize = 8;
pub const TARGET_BUDGET: usize = 32;

/// Nested round-robin windows visit every source/target batch pair for fixed
/// inputs. Each planning pass can run at most eight physical route searches.
pub fn planning_windows(ports: &[u32], targets: &[u32], round: u64) -> (Vec<u32>, Vec<u32>) {
    let port_batches = aoww_types::cast::to_u64(ports.len().div_ceil(SOURCE_PORT_BUDGET).max(1));
    let window = |values: &[u32], batch: u64, limit: usize| {
        let count = aoww_types::cast::to_u64(values.len().div_ceil(limit).max(1));
        let from = aoww_types::cast::to_usize(batch % count) * limit;
        values.get(from..values.len().min(from + limit)).unwrap_or_default().to_vec()
    };
    (window(ports, round, SOURCE_PORT_BUDGET), window(targets, round / port_batches, TARGET_BUDGET))
}

#[derive(Clone, Debug)]
pub struct Objective {
    pub target: u32,
    pub port: u32,
    pub score: i64,
    pub distance: u64,
    pub limit: usize,
}

/// An ally's province that `c` may land reinforcements on: allied, not at war.
fn ai_allied_landing(w: &World, host: &dyn AiHost, c: u16, target: u32) -> bool {
    w.controller
        .get(target as usize)
        .is_some_and(|&holder| holder != c && holder != NONE && host.is_ally(w, CountryId(c), holder) && !w.wars.at_war(c, holder.raw()))
}

pub fn player_managed(w: &World, c: usize) -> bool {
    w.session.human_country == Some(aoww_types::cast::to_u16(c))
        || w.training_state.recruit_manual.get(c).copied().unwrap_or(false)
        || w.production.build_manual.get(c).copied().unwrap_or(false)
        || w.production.production_manual.get(c).copied().unwrap_or(false)
        || w.focus.manual.get(c).copied().unwrap_or(false)
        || w.research.tech_manual.get(c).copied().unwrap_or(false)
}

pub fn prune_ai_naval_staging(w: &mut World) {
    let n = w.controller.len();
    w.naval.ai_naval_staging.retain(|r| {
        w.alive.get(r.owner as usize) == Some(&true)
            && (r.port as usize) < n
            && (r.target as usize) < n
            && w.divisions.iter().any(|d| d.id == r.division && d.owner == r.owner && d.strength > 0)
    });
    w.naval.ai_naval_staging.sort_by_key(|r| (r.owner, r.division));
    w.naval.ai_naval_staging.dedup_by_key(|r| (r.owner, r.division));
}

pub fn state_ai_naval_staging(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.naval.ai_naval_staging);
    if b.is_err() {
        return;
    }
    if w.naval
        .ai_naval_staging
        .iter()
        .zip(w.naval.ai_naval_staging.iter().skip(1))
        .any(|(a, b)| (a.owner, a.division) >= (b.owner, b.division))
        || w.naval.ai_naval_staging.iter().any(|r| {
            w.alive.get(r.owner as usize) != Some(&true)
                || !w.divisions.iter().any(|d| d.id == r.division && d.owner == r.owner && d.strength > 0)
                || !w.st.map.defs.get(r.port as usize).is_some_and(|p| p.coastal && p.kind == ProvKind::Land)
                || !w.st.map.defs.get(r.target as usize).is_some_and(|p| p.coastal && p.kind == ProvKind::Land)
        })
    {
        b.fail("invalid AI naval staging identity");
    }
}

pub fn ai_naval_operation_targets(w: &World, owner: CountryId) -> Vec<u32> {
    w.naval
        .invasions
        .iter()
        .filter(|p| p.owner == owner)
        .map(|p| p.target)
        .chain(w.naval.ai_naval_staging.iter().filter(|r| r.owner == owner).map(|r| r.target))
        .chain(w.logistics.transit.sailings.iter().filter(|s| s.owner == owner).map(|s| s.target))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn ai_naval_lease(w: &mut World, owner: CountryId, division: u32, port: u32, target: u32) {
    match w.naval.ai_naval_staging.binary_search_by_key(&(owner, division), |r| (CountryId(r.owner), r.division)) {
        Ok(i) => {
            if let Some(slot) = w.naval.ai_naval_staging.get_mut(i) {
                *slot = AiNavalStaging { owner: owner.raw(), division, port, target };
            }
        }
        Err(i) => w.naval.ai_naval_staging.insert(i, AiNavalStaging { owner: owner.raw(), division, port, target }),
    }
}

/// Clear only orders proved by a lease. A script/player changing the army,
/// manual flag or destination takes the division out of this AI's control.
fn reconcile_ai_naval_orders(w: &mut World, host: &dyn AiHost, funded: &BTreeSet<(u16, u32)>) {
    let rows = std::mem::take(&mut w.naval.ai_naval_staging);
    let claimed = w
        .naval
        .invasions
        .iter()
        .filter(|p| rows.iter().any(|r| r.owner == p.owner && r.target == p.target && p.divisions.contains(&r.division)))
        .map(|p| p.id)
        .collect::<BTreeSet<_>>();
    for r in rows {
        let Some(i) = w.divisions.iter().position(|d| d.id == r.division && d.owner == r.owner && d.strength > 0) else {
            continue;
        };
        if player_managed(w, r.owner as usize) {
            continue;
        }
        let Some(d) = w.divisions.get(i) else {
            continue;
        };
        if !d.manual || d.army != NONE {
            continue;
        }
        let sailing = w.logistics.transit.sailings.iter().any(|s| s.owner == r.owner && s.division == r.division);
        let plan = w.naval.invasions.iter().any(|p| p.owner == r.owner && p.target == r.target && p.divisions.contains(&r.division));
        let mine = d.order == r.port || d.order == NO_HOP;
        if !mine {
            continue;
        }
        let landed = !sailing
            && d.loc == r.target
            && (w.controller.get(r.target as usize) == Some(&CountryId(r.owner)) || ai_allied_landing(w, host, r.owner, r.target));
        let target_legal = naval_target_valid(w, host, r.owner, r.target, funded);
        let source_legal =
            w.controller.get(r.port as usize) == Some(&CountryId(r.owner)) && aoww_world::helpers::port_capacity100(w, r.port) > 0;
        let waiting = sailing
            || (!landed
                && target_legal
                && source_legal
                && w.wars.any(r.owner)
                && host.naval_invasion_free_convoys(w, CountryId(r.owner)) > 0
                && (plan || d.order == r.port));
        if waiting {
            w.naval.ai_naval_staging.push(r);
        } else {
            w.divisions.set_manual_order_at(i, false, NO_HOP);
        }
    }
    let abandoned = w
        .naval
        .invasions
        .iter()
        .filter(|p| {
            claimed.contains(&p.id)
                && !player_managed(w, p.owner as usize)
                && !p
                    .divisions
                    .iter()
                    .all(|id| w.naval.ai_naval_staging.iter().any(|r| r.owner == p.owner && r.division == *id && r.target == p.target))
        })
        .map(|p| (p.id, p.divisions.clone()))
        .collect::<Vec<_>>();
    for (plan, ids) in abandoned {
        w.naval.drop_naval_invasion(plan);
        release_staged(w, &ids);
    }
    prune_ai_naval_staging(w);
}

/// Daily reconciliation is separate from the bounded five-day planning pass.
pub fn ai_naval_invasions(w: &mut World, host: &dyn AiHost) {
    let outlook = crate::national::assess(w, host);
    naval_operations(w, host, &outlook)
}

pub(crate) fn naval_operations(w: &mut World, host: &dyn AiHost, outlook: &[crate::national::Outlook]) {
    // Shared live funding is a read-only projection. Build it at most once
    // for this entire AI pass, never once per port, country or leased unit.
    let needs_funding = (w.day.is_multiple_of(AI_NAVAL_DAYS)
        && (0..w.st.n_countries)
            .any(|c| w.alive.get(c) == Some(&true) && w.wars.any(aoww_types::cast::to_u16(c)) && !player_managed(w, c)))
        || w.naval
            .ai_naval_staging
            .iter()
            .any(|r| w.controller.get(r.target as usize) == Some(&CountryId(r.owner)) || ai_allied_landing(w, host, r.owner, r.target));
    let funded = if needs_funding {
        host.sea_supply_deliveries(w).into_iter().filter(|&(_, _, n)| n > 0).map(|(owner, port, _)| (owner, port)).collect()
    } else {
        BTreeSet::new()
    };
    reconcile_ai_naval_orders(w, host, &funded);
    if !w.day.is_multiple_of(AI_NAVAL_DAYS) {
        return;
    }
    let mut land_war_countries: Option<Vec<bool>> = None;
    let mut sorties: Option<WingSorties> = None;
    for c in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        if w.alive.get(c as usize) != Some(&true)
            || !w.wars.any(c)
            || player_managed(w, c as usize)
            || w.st.ai_legacy.get(c as usize).copied().unwrap_or(0) & AI_RULES_NAVAL != 0
        {
            continue;
        }
        let plans = w.naval.invasions.iter().filter(|p| p.owner == c).cloned().collect::<Vec<_>>();
        for plan in plans {
            // Existing script/player plans have no AI lease and remain theirs.
            if plan
                .divisions
                .iter()
                .all(|id| w.naval.ai_naval_staging.iter().any(|r| r.owner == c && r.division == *id && r.target == plan.target))
            {
                advance_naval_plan(w, host, c, plan, &funded);
            }
        }
        if !w.naval.invasions.iter().any(|p| p.owner == c)
            && !outlook.get(c as usize).is_some_and(|view| crate::national::pause_new_front(w, c as usize, *view))
        {
            let land_war = land_war_countries.get_or_insert_with(|| compute_land_war(w)).get(c as usize).copied().unwrap_or(false);
            start_naval_plan(w, host, c, &funded, land_war, &mut sorties);
        }
        release_idle_staged(w, host, c, &funded);
    }
}

fn compute_land_war(w: &World) -> Vec<bool> {
    let n = w.st.n_countries;
    let mut land_war = vec![false; n];
    for p in 0..w.controller.len() {
        if !w.st.is_land(p) {
            continue;
        }
        let Some(&c) = w.controller.get(p) else {
            continue;
        };
        if c.index() >= n || land_war.get(c.index()).copied().unwrap_or(true) || !w.wars.any(c.raw()) {
            continue;
        }
        for &q in w.st.map.neighbors(p) {
            let q = q as usize;
            if w.st.is_land(q) {
                let Some(&e) = w.controller.get(q) else {
                    continue;
                };
                if e != c && e.index() < n && w.wars.at_war(c.raw(), e.raw()) {
                    if let Some(slot) = land_war.get_mut(c.index()) {
                        *slot = true;
                    }
                    break;
                }
            }
        }
    }
    land_war
}

pub fn land_contact(w: &World, c: u16, e: u16) -> bool {
    w.controller.iter().enumerate().any(|(p, &ctrl)| {
        ctrl == c
            && w.st.is_land(p)
            && w.st
                .map
                .neighbors(p)
                .iter()
                .any(|&q| w.controller.get(q as usize).copied() == Some(CountryId(e)) && w.st.is_land(q as usize))
    })
}

fn naval_target_valid(w: &World, host: &dyn AiHost, c: u16, target: u32, funded: &BTreeSet<(u16, u32)>) -> bool {
    let t = target as usize;
    if !w.st.map.defs.get(t).is_some_and(|p| p.coastal && p.kind == ProvKind::Land) {
        return false;
    }
    let Some(&holder) = w.controller.get(t) else {
        return false;
    };
    if holder != c && !ai_allied_landing(w, host, c, target) {
        return w.wars.at_war(c, holder.raw());
    }
    // A reinforcing wave must still have a war, a real receiving port and
    // current funded shipping. Legal ownership alone does not identify the
    // enemy: a liberated ally's province can be part of this beachhead too.
    w.wars.any(c)
        && aoww_world::helpers::port_capacity100(w, target) > 0
        && w.logistics.supply_ratio.get(t).copied().unwrap_or(0) >= aoww_types::cast::to_u16(MIN_STRENGTH)
        && funded.contains(&(c, target))
}

fn release_staged(w: &mut World, ids: &[u32]) {
    let owned = w.naval.ai_naval_staging.iter().filter(|r| ids.contains(&r.division)).map(|r| r.division).collect::<BTreeSet<_>>();
    let sailing = w.logistics.transit.sailings.iter().map(|s| s.division).collect::<BTreeSet<_>>();
    let staging = &w.naval.ai_naval_staging;
    w.divisions.set_manual_order_where(
        |d| {
            owned.contains(&d.id)
                && !sailing.contains(&d.id)
                && d.manual
                && d.army == NONE
                && (d.order == NO_HOP || staging.iter().any(|r| r.division == d.id && r.port == d.order))
        },
        false,
        NO_HOP,
    );
    w.naval.ai_naval_staging.retain(|r| !ids.contains(&r.division) || sailing.contains(&r.division));
}

fn advance_naval_plan(w: &mut World, host: &dyn AiHost, c: u16, plan: NavalInvasion, funded: &BTreeSet<(u16, u32)>) {
    let ready = naval_target_valid(w, host, c, plan.target, funded)
        && !plan.divisions.is_empty()
        && plan.divisions.iter().all(|&id| {
            w.divisions.iter().any(|d| {
                d.id == id
                    && d.owner == c
                    && d.strength >= MIN_STRENGTH / 2
                    && d.manual
                    && d.army == NONE
                    && w.controller.get(d.loc as usize) == Some(&CountryId(c))
                    && aoww_world::helpers::port_capacity100(w, d.loc) > 0
                    && w.naval.ai_naval_staging.iter().any(|r| r.owner == c && r.division == id && r.port == d.loc)
            })
        });
    if !ready {
        w.naval.drop_naval_invasion(plan.id);
        release_staged(w, &plan.divisions);
        return;
    }
    if host.naval_invasion_plan_days_left(w, &plan) == 0 {
        // Escort/strike forces must really reach the route. A prepared
        // campaign waits for that physical control instead of losing all work.
        if host.naval_invasion_assess_launch_no_sea_control(w, CountryId(c), plan.target, &plan.divisions) {
            return;
        }
        if host.execute_naval_invasion(w, CountryId(c), plan.id).is_err() {
            w.naval.drop_naval_invasion(plan.id);
            release_staged(w, &plan.divisions);
        }
    }
}

pub fn ai_naval_land_component(w: &World, c: u16, start: u32) -> Vec<bool> {
    let mut seen = vec![false; w.controller.len()];
    let mut queue = VecDeque::new();
    if w.controller.get(start as usize) == Some(&CountryId(c)) && w.st.is_land(start as usize) {
        if let Some(slot) = seen.get_mut(start as usize) {
            *slot = true;
        }
        queue.push_back(start);
    }
    while let Some(p) = queue.pop_front() {
        for &q in w.st.map.neighbors(p as usize) {
            let qu = q as usize;
            if seen.get(qu) == Some(&false) && w.controller.get(qu).copied() == Some(CountryId(c)) && w.st.is_land(qu) {
                if let Some(slot) = seen.get_mut(qu) {
                    *slot = true;
                }
                queue.push_back(q);
            }
        }
    }
    seen
}

pub fn ai_naval_division_free(w: &World, host: &dyn aoww_ai_api::AiOperationsHost, c: u16, d: &Division, home: &[bool]) -> bool {
    let lease = w.naval.ai_naval_staging.iter().any(|r| r.owner == c && r.division == d.id);
    d.owner == c
        && d.strength >= MIN_STRENGTH
        && d.org >= MIN_ORG
        && d.army == NONE
        && home.get(d.loc as usize) == Some(&true)
        && (!d.manual || lease)
        && (d.next == NO_HOP || lease)
        && !host.division_in_airborne_transit(w, d.id)
        && !w.naval.invasions.iter().any(|p| p.divisions.contains(&d.id))
        && !w.logistics.transit.sailings.iter().any(|s| s.division == d.id)
        && !w.logistics.transit.landings.iter().any(|l| l.division == d.id)
        && !w.air.invasions.iter().any(|p| p.divisions.contains(&d.id))
        && !w.logistics.transit.paradrops.iter().any(|p| p.division == d.id)
        && !w.army_command.battle_plans.iter().any(|p| p.divisions.contains(&d.id))
}

pub fn ai_naval_objective_with_funding(
    world: &World,
    host: &dyn AiHost,
    c: u16,
    home: &[bool],
    cap: usize,
    funded: &BTreeSet<(u16, u32)>,
) -> Option<Objective> {
    ai_naval_objective_shared(world, host, c, home, cap, funded, &mut None)
}

/// Sorties of every air-superiority or close-support wing with a target zone, by wing id. A naval
/// planning pass changes no air state, so one table serves every country of the pass.
type WingSorties = std::collections::HashMap<u32, u32>;

fn ai_naval_objective_shared(
    world: &World,
    host: &dyn AiHost,
    c: u16,
    home: &[bool],
    cap: usize,
    funded: &BTreeSet<(u16, u32)>,
    sorties: &mut Option<WingSorties>,
) -> Option<Objective> {
    let mut ports = host
        .naval_base_provinces(world)
        .into_iter()
        .filter(|&p| {
            world.controller.get(p as usize).copied() == Some(CountryId(c))
                && home.get(p as usize).copied().unwrap_or(false)
                && aoww_world::helpers::port_capacity100(world, p) > 0
                && world.logistics.supply_ratio.get(p as usize).copied().unwrap_or(0) >= aoww_types::cast::to_u16(MIN_STRENGTH)
        })
        .collect::<Vec<_>>();
    if ports.is_empty() {
        return None;
    }
    let at_sea = world.logistics.transit.sailings.iter().map(|s| s.division).collect::<BTreeSet<_>>();
    let mut defending = vec![(0i64, 0i64); world.controller.len()];
    let mut ready_at = BTreeMap::<u32, usize>::new();
    for d in world.divisions.iter().filter(|d| d.strength > 0 && !at_sea.contains(&d.id)) {
        if world.wars.at_war(c, d.owner.raw())
            && let Some(slot) = defending.get_mut(d.loc as usize)
        {
            slot.0 += 1;
            slot.1 += d.strength as i64;
        }
        if d.owner == c && !d.manual && d.army == NONE && d.strength >= MIN_STRENGTH && d.org >= MIN_ORG && d.next == NO_HOP {
            *ready_at.entry(d.loc).or_default() += 1;
        }
    }
    let cap_idx = world.capital.get(c as usize).map_or(0, |cap| cap.index());
    ports.sort_by(|a, b| {
        ready_at
            .get(b)
            .copied()
            .unwrap_or(0)
            .cmp(&ready_at.get(a).copied().unwrap_or(0))
            .then_with(|| host.naval_km(world, cap_idx, *a as usize).total_cmp(&host.naval_km(world, cap_idx, *b as usize)))
            .then(a.cmp(b))
    });
    let mut targets = Vec::new();
    let mut limits = BTreeMap::new();
    // Allied waves are considered on every other planning pass, so at most
    // once per 2 x AI_NAVAL_DAYS (10) days, never more than once a week.
    let allied_wave = (world.day / AI_NAVAL_DAYS).is_multiple_of(2);
    for p in 0..world.controller.len() {
        if !world.st.is_land(p) || !world.st.map.defs.get(p).is_some_and(|d| d.coastal) {
            continue;
        }
        let Some(&holder) = world.controller.get(p) else {
            continue;
        };
        if world.wars.at_war(c, holder.raw()) {
            // Seize a port, or a neighbouring beach from which a port can be taken.
            let useful = aoww_world::helpers::port_capacity100(world, aoww_types::cast::to_u32(p)) > 0
                || world.st.map.neighbors(p).iter().any(|&q| {
                    world.st.is_land(q as usize)
                        && world.controller.get(q as usize).is_some_and(|&ctrl| world.wars.at_war(c, ctrl.raw()))
                        && aoww_world::helpers::port_capacity100(world, q) > 0
                });
            let frontline = world
                .st
                .map
                .neighbors(p)
                .iter()
                .any(|&q| world.st.is_land(q as usize) && world.controller.get(q as usize).copied() == Some(CountryId(c)));
            if !useful || frontline {
                continue;
            }
            let defenders = defending.get(p).map_or(0, |d| d.1);
            if defenders > aoww_types::cast::to_i64(cap) * FULL as i64 * 2 {
                continue;
            }
            limits.insert(aoww_types::cast::to_u32(p), cap);
            targets.push(aoww_types::cast::to_u32(p));
        } else if holder == c
            && !home.get(p).copied().unwrap_or(false)
            && funded.contains(&(c, aoww_types::cast::to_u32(p)))
            && world.logistics.supply_ratio.get(p).copied().unwrap_or(0) >= aoww_types::cast::to_u16(MIN_STRENGTH)
        {
            if aoww_world::helpers::port_capacity100(world, aoww_types::cast::to_u32(p)) == 0 {
                continue;
            }
            let component = ai_naval_land_component(world, c, aoww_types::cast::to_u32(p));
            let has_front = component.iter().enumerate().any(|(q, &inside)| {
                inside
                    && world.st.map.neighbors(q).iter().any(|&r| {
                        world.st.is_land(r as usize)
                            && world.controller.get(r as usize).is_some_and(|&ctrl| world.wars.at_war(c, ctrl.raw()))
                    })
            });
            if !has_front {
                continue;
            }
            let held = world
                .divisions
                .iter()
                .filter(|d| d.owner == c && d.strength > 0 && component.get(d.loc as usize).copied().unwrap_or(false))
                .count()
                + world
                    .logistics
                    .transit
                    .sailings
                    .iter()
                    .filter(|s| s.owner == c && component.get(s.target as usize).copied().unwrap_or(false))
                    .count();
            let room = (host.naval_invasion_division_cap(world, CountryId(c)) as usize).saturating_mul(2).saturating_sub(held);
            if room > 0 {
                limits.insert(aoww_types::cast::to_u32(p), cap.min(room));
                targets.push(aoww_types::cast::to_u32(p));
            }
        } else if allied_wave
            && ai_allied_landing(world, host, c, aoww_types::cast::to_u32(p))
            && funded.contains(&(c, aoww_types::cast::to_u32(p)))
            && aoww_world::helpers::port_capacity100(world, aoww_types::cast::to_u32(p)) > 0
            && world.logistics.supply_ratio.get(p).copied().unwrap_or(0) >= aoww_types::cast::to_u16(MIN_STRENGTH)
        {
            // Engine rule (docs/ai.md#ai-allied-reinforcement): our troops
            // already fight in this ally's territory and our convoys supply
            // them through this port. Send the theatre's shortfall, at most
            // one transport load per wave.
            let shortfall = ai_allied_theatre_shortfall(world, host, c, holder, aoww_types::cast::to_u32(p), &at_sea);
            if shortfall > 0 {
                limits.insert(aoww_types::cast::to_u32(p), cap.min(shortfall));
                targets.push(aoww_types::cast::to_u32(p));
            }
        }
    }
    if targets.is_empty() {
        return None;
    }
    let mut air = BTreeMap::<u16, i64>::new();
    for w in world.air.wings.iter().filter(|w| {
        (w.owner == c || host.is_ally(world, CountryId(c), CountryId(w.owner)))
            && matches!(w.mission, AirMission::AirSuperiority | AirMission::CloseAirSupport)
    }) {
        if let Some(z) = w.target_zone {
            let table = sorties.get_or_insert_with(|| {
                host.sorties_where(world, |w| {
                    matches!(w.mission, AirMission::AirSuperiority | AirMission::CloseAirSupport) && w.target_zone.is_some()
                })
                .into_iter()
                .collect()
            });
            let n = table.get(&w.id).copied().unwrap_or_else(|| host.air_mission_assessment_sorties(world, w));
            debug_assert_eq!(n, host.air_mission_assessment_sorties(world, w));
            *air.entry(z).or_default() += n as i64;
        }
    }
    let mut best: Option<Objective> = None;
    let pinned = world
        .naval
        .ai_naval_staging
        .iter()
        .filter(|r| r.owner == c && !world.logistics.transit.sailings.iter().any(|s| s.division == r.division))
        .map(|r| (r.port, r.target))
        .collect::<BTreeSet<_>>();
    // Prioritize useful ports/VPs, then rotate bounded windows instead of
    // exhaustively running a Dijkstra for every national port every pass.
    let priority = |p: u32| {
        (if world.controller.get(p as usize).copied() == Some(CountryId(c)) { 100_000 } else { 0 })
            + aoww_world::helpers::built_naval_base_level(world, p) as i64 * 500
            + aoww_world::helpers::vp_of(world, p as usize).clamp(0, 50) as i64 * 50
            + world.st.prov_air_zone.get(p as usize).and_then(|z| air.get(z)).copied().unwrap_or(0).min(1000)
            - defending.get(p as usize).map_or(0, |d| d.0) * 2500
    };
    targets.sort_by(|a, b| priority(*b).cmp(&priority(*a)).then(a.cmp(b)));
    let (ports, targets) = if pinned.is_empty() {
        planning_windows(&ports, &targets, (world.day / AI_NAVAL_DAYS) as u64)
    } else {
        // An accepted staging destination is stable and takes priority
        // over rotation; normal production creates one such pair at a time.
        ports.retain(|p| pinned.iter().any(|(source, _)| source == p));
        targets.retain(|p| pinned.iter().any(|(_, target)| target == p));
        planning_windows(&ports, &targets, 0)
    };
    let mut control = host.invasion_control_batch(world, CountryId(c));
    for port in ports {
        let routes = host.find_each_sea_routes(world, CountryId(c), &[port], &targets);
        for (&target, route) in targets.iter().zip(routes) {
            if !pinned.is_empty() && !pinned.contains(&(port, target)) {
                continue;
            }
            let Some(route) = route else {
                continue;
            };
            if route
                .provinces
                .iter()
                .skip(1)
                .take(route.provinces.len().saturating_sub(2))
                .any(|&p| world.st.prov_sea_zone.get(p as usize).is_none_or(|&z| z as usize >= world.st.num_sea_zones))
            {
                continue;
            }
            let reinforcement =
                world.controller.get(target as usize).copied() == Some(CountryId(c)) || ai_allied_landing(world, host, c, target);
            let enemies = defending.get(target as usize).map_or(0, |d| d.0);
            let projection = world.st.prov_air_zone.get(target as usize).and_then(|z| air.get(z)).copied().unwrap_or(0).min(1000);
            let score = (if reinforcement { 100_000 } else { 0 })
                + aoww_world::helpers::built_naval_base_level(world, target) as i64 * 500
                + aoww_world::helpers::vp_of(world, target as usize).clamp(0, 50) as i64 * 50
                + projection
                + (if control(&route) { 1000 } else { 0 })
                - enemies * 2500
                - aoww_types::cast::to_i64((route.distance_m / 1000).min(i64::MAX as u64));
            let candidate = Objective { target, port, score, distance: route.distance_m, limit: limits.get(&target).copied().unwrap_or(0) };
            if best.as_ref().is_none_or(|b| {
                (
                    candidate.score,
                    std::cmp::Reverse(candidate.distance),
                    std::cmp::Reverse(candidate.target),
                    std::cmp::Reverse(candidate.port),
                ) > (b.score, std::cmp::Reverse(b.distance), std::cmp::Reverse(b.target), std::cmp::Reverse(b.port))
            }) {
                best = Some(candidate);
            }
        }
    }
    best
}

/// The theatre is the ally's land reachable from `port`. Its shortfall is
/// the enemy divisions bordering it less the friendly divisions inside it
/// (ours, the ally's and other allies'), counting our waves already at sea.
pub fn ai_allied_theatre_shortfall(w: &World, host: &dyn AiHost, c: u16, holder: CountryId, port: u32, at_sea: &BTreeSet<u32>) -> usize {
    let theatre = ai_naval_land_component(w, holder.raw(), port);
    let mut border = vec![false; w.controller.len()];
    for (p, _) in theatre.iter().enumerate().filter(|&(_, &inside)| inside) {
        for &q in w.st.map.neighbors(p) {
            let q = q as usize;
            if w.st.is_land(q)
                && w.controller.get(q).is_some_and(|&ctrl| w.wars.at_war(c, ctrl.raw()))
                && let Some(slot) = border.get_mut(q)
            {
                *slot = true;
            }
        }
    }
    let (mut enemy, mut friendly) = (0usize, 0usize);
    let mut own_presence = false;
    for d in w.divisions.iter().filter(|d| d.strength > 0 && !at_sea.contains(&d.id)) {
        let at = d.loc as usize;
        if border.get(at).copied().unwrap_or(false) && w.wars.at_war(c, d.owner.raw()) {
            enemy += 1;
        }
        if theatre.get(at).copied().unwrap_or(false) && (d.owner == c || host.is_ally(w, CountryId(c), d.owner)) {
            friendly += 1;
            own_presence |= d.owner == c;
        }
    }
    friendly +=
        w.logistics.transit.sailings.iter().filter(|s| s.owner == c && theatre.get(s.target as usize).copied().unwrap_or(false)).count();
    if !own_presence {
        return 0;
    }
    enemy.saturating_sub(friendly)
}

fn start_naval_plan(
    w: &mut World,
    host: &dyn AiHost,
    c: u16,
    funded: &BTreeSet<(u16, u32)>,
    land_war: bool,
    sorties: &mut Option<WingSorties>,
) {
    let cap_prov = w.capital.get(c as usize).map_or(0, |p| p.raw());
    let home = ai_naval_land_component(w, c, cap_prov);
    let field = w.divisions.iter().filter(|d| d.owner == c && d.strength > 0 && home.get(d.loc as usize).copied().unwrap_or(false)).count();
    let reserve = if land_war { field.saturating_mul(3) / 4 } else { field / 2 };
    let cap = (host.naval_invasion_division_cap(w, CountryId(c)) as usize).min(field.saturating_sub(reserve.max(4)));
    let assigned = w.naval.invasions.iter().filter(|p| p.owner == c).map(|p| p.divisions.len() as u64).sum::<u64>()
        + w.logistics.transit.sailings.iter().filter(|s| s.owner == c).count() as u64;
    let cap =
        cap.min(aoww_types::cast::to_usize(host.naval_invasion_capacity(w, CountryId(c)).saturating_sub(assigned).min(usize::MAX as u64)));
    if cap == 0 || field < MIN_FIELD_DIVISIONS || host.naval_invasion_free_convoys(w, CountryId(c)) <= 0 {
        release_ai_naval_waiters(w, c);
        return;
    }
    let Some(objective) = ai_naval_objective_shared(w, host, c, &home, cap, funded, sorties) else {
        release_ai_naval_waiters(w, c);
        return;
    };
    let free = w.divisions.iter().filter(|d| ai_naval_division_free(w, host, c, d, &home)).map(|d| d.id).collect::<BTreeSet<_>>();
    let mut ready = w
        .divisions
        .iter()
        .filter(|d| free.contains(&d.id) && d.loc == objective.port && d.next == NO_HOP)
        .map(|d| d.id)
        .collect::<Vec<_>>();
    ready.sort_unstable();
    if ready.len() < objective.limit.min(2) {
        stage_divisions(w, host, c, &objective, objective.limit, &free);
        return;
    }
    let mut ids = Vec::new();
    let mut hulls = 0i64;
    for id in ready.into_iter().take(objective.limit) {
        let Some(d) = w.divisions.iter().find(|d| d.id == id) else {
            continue;
        };
        let Some(t) = w.training_state.templates.get(c as usize).and_then(|v| v.get(d.template_id as usize)) else {
            continue;
        };
        let needed = host.naval_invasion_convoys_for_template(w, CountryId(c), t) as i64;
        if hulls + needed > host.naval_invasion_free_convoys(w, CountryId(c)) {
            continue;
        }
        hulls += needed;
        ids.push(id);
    }
    if ids.is_empty() || host.create_naval_invasion(w, CountryId(c), objective.target, &ids).is_err() {
        return;
    }
    for &id in &ids {
        ai_naval_lease(w, CountryId(c), id, objective.port, objective.target);
    }
    w.divisions.set_manual_order_where(|d| ids.contains(&d.id), true, NO_HOP);
}

fn stage_divisions(
    w: &mut World,
    host: &dyn aoww_ai_api::AiOperationsHost,
    c: u16,
    objective: &Objective,
    cap: usize,
    free: &BTreeSet<u32>,
) {
    let reach = ai_naval_land_component(w, c, objective.port);
    let marching =
        w.naval.ai_naval_staging.iter().filter(|r| r.owner == c && r.port == objective.port && r.target == objective.target).count();
    let mut near = w
        .divisions
        .iter()
        .filter(|d| {
            free.contains(&d.id)
                && reach.get(d.loc as usize).copied().unwrap_or(false)
                && !w.naval.ai_naval_staging.iter().any(|r| r.division == d.id)
        })
        .map(|d| (host.naval_km(w, d.loc as usize, objective.port as usize), d.id))
        .collect::<Vec<_>>();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let ids = near.into_iter().take(cap.saturating_sub(marching)).map(|(_, id)| id).collect::<Vec<_>>();
    for &id in &ids {
        ai_naval_lease(w, CountryId(c), id, objective.port, objective.target);
    }
    host.detach_from_plans(w, CountryId(c), &ids);
    w.divisions.set_manual_order_where(|d| ids.contains(&d.id), true, objective.port);
}

fn release_idle_staged(w: &mut World, host: &dyn AiHost, c: u16, funded: &BTreeSet<(u16, u32)>) {
    let busy = w
        .naval
        .invasions
        .iter()
        .flat_map(|p| p.divisions.iter().copied())
        .chain(w.logistics.transit.sailings.iter().map(|s| s.division))
        .collect::<BTreeSet<_>>();
    let stale = w
        .naval
        .ai_naval_staging
        .iter()
        .filter(|r| {
            r.owner == c
                && !busy.contains(&r.division)
                && (!naval_target_valid(w, host, c, r.target, funded) || host.naval_invasion_free_convoys(w, CountryId(c)) <= 0)
        })
        .map(|r| r.division)
        .collect::<Vec<_>>();
    release_staged(w, &stale);
}

fn release_ai_naval_waiters(w: &mut World, c: u16) {
    let ids = w
        .naval
        .ai_naval_staging
        .iter()
        .filter(|r| {
            r.owner == c
                && !w.logistics.transit.sailings.iter().any(|s| s.division == r.division)
                && !w.naval.invasions.iter().any(|p| p.divisions.contains(&r.division))
        })
        .map(|r| r.division)
        .collect::<Vec<_>>();
    release_staged(w, &ids);
}

pub fn land_contact_for_test(w: &World, c: u16, e: u16) -> bool {
    e != c && w.alive.get(e as usize).copied().unwrap_or(false) && land_contact(w, c, e)
}

pub fn ai_naval_fixture_port(w: &World, host: &dyn AiHost, c: u16) -> Option<u32> {
    let cap_prov = w.capital.get(c as usize).copied().unwrap_or(aoww_types::ProvinceId(u32::MAX)).raw();
    let home = ai_naval_land_component(w, c, cap_prov);
    ai_naval_objective(w, host, c, &home, host.naval_invasion_division_cap(w, CountryId(c)) as usize).map(|o| o.port)
}

pub fn ai_naval_objective(w: &World, host: &dyn AiHost, c: u16, home: &[bool], cap: usize) -> Option<Objective> {
    let funded = host.sea_supply_deliveries(w).into_iter().filter(|&(_, _, n)| n > 0).map(|(owner, port, _)| (owner, port)).collect();
    ai_naval_objective_with_funding(w, host, c, home, cap, &funded)
}
