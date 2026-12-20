//! Saved player engagement choices and physical readiness/raider withdrawal.
//! These are engine rules; see docs/navy.md#naval-player-engagement.
use crate::{Bin, NavalAirHost};
use aoww_navy::naval_ship_catalog::ShipRole;
use aoww_navy::naval_ship_combat::CombatShip;
use aoww_navy::naval_ship_runtime::ShipId;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::types::{Fleet, NavalMission};
use std::collections::BTreeMap;
use std::fmt;

pub use aoww_navy::naval_engagement_policy::FleetEngagementPolicy;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavalEngagementError {
    Invalid(&'static str),
    Forbidden(&'static str),
    Conflict(&'static str),
}

impl fmt::Display for NavalEngagementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(m) | Self::Forbidden(m) | Self::Conflict(m) => f.write_str(m),
        }
    }
}

pub fn fleet_aggression_check(
    w: &World,
    _host: &dyn NavalAirHost,
    owner: CountryId,
    fleet: u32,
    level: u8,
) -> Result<(), NavalEngagementError> {
    if level > 4 {
        return Err(NavalEngagementError::Invalid("engagement level must be 0..4"));
    }
    if !w.alive.get(owner.index()).copied().unwrap_or(false)
        || !w.naval.fleet_registry.fleets.iter().any(|f| f.id == fleet && f.owner == owner)
        || !w.naval.fleets.contains_key(&fleet)
    {
        return Err(NavalEngagementError::Forbidden("engagement policy requires an owned named task force"));
    }
    if crate::naval_refit_voyages::refit_fleet_locked(w, fleet) {
        return Err(NavalEngagementError::Conflict("refit detachment remains reserved until physical return"));
    }
    Ok(())
}

/// An explicit saved choice overrides the AI mission defaults as well.
pub fn fleet_aggression(w: &World, fleet: u32) -> Option<u8> {
    let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet)?;
    Some(w.naval.fleet_aggression.get(&fleet).filter(|p| p.owner == f.owner).map_or(2, |p| p.level))
}

/// Patrol/strike task forces require every available member's hull AND
/// organisation to meet the threshold selected by its repair priority.
/// Existing participants retain the right to defend and withdraw.
pub fn fleet_combat_readiness(w: &World, host: &dyn NavalAirHost, fleet: u32) -> Result<(), String> {
    let f = w.naval.fleet_registry.fleets.iter().find(|f| f.id == fleet).ok_or("task force not found")?;
    if !matches!(f.mission, NavalMission::Patrol | NavalMission::StrikeForce) {
        return Ok(());
    }
    let runtime = w.naval.fleets.get(&fleet).ok_or("task force has no physical ships")?;
    let priority = w.naval.fleet_repair_policies.get(&fleet).filter(|p| p.owner == f.owner).map_or(0, |p| p.priority);
    let threshold = w.st.defines.naval_condition.join_repair.get(priority as usize).copied().unwrap_or(0.0);
    if threshold <= 0.0 {
        return Ok(());
    }
    if fleet_ships_below_readiness(w, host, runtime.0, threshold)? {
        return Err("task force is below its repair or organisation threshold for joining combat".into());
    }
    Ok(())
}

fn fleet_ships_below_readiness(w: &World, host: &dyn NavalAirHost, runtime: u64, threshold: f32) -> Result<bool, &'static str> {
    let mut support_cache = None;
    for ship in w.naval.runtime.active_ships().filter(|s| {
        s.fleet == Some(aoww_navy::naval_ship_runtime::FleetId(runtime)) && s.status == aoww_navy::naval_ship_runtime::ShipStatus::Available
    }) {
        let support = support_cache.get_or_insert_with(|| crate::naval_support::NavalSupportBatchCache::new(w));
        let (org, max) = crate::naval_condition::naval_ship_organisation_with(w, host, ship.id.0, support)
            .ok_or("task force organisation is unresolved")?;
        if ship.hp_max <= 0.0 || max <= 0.0 || ship.hp / ship.hp_max < threshold || org / max < threshold {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn set_fleet_aggression(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    fleet: u32,
    level: u8,
) -> Result<(), NavalEngagementError> {
    fleet_aggression_check(w, host, owner, fleet, level)?;
    w.naval.fleet_aggression.insert(fleet, FleetEngagementPolicy { fleet, owner: owner.raw(), level });
    Ok(())
}

pub fn naval_ship_fleet(w: &World, ship: ShipId) -> Option<&Fleet> {
    let runtime = w.naval.runtime.ship(ship)?.fleet?;
    let id = w.naval.fleets.iter().find_map(|(&id, &rt)| (rt == runtime).then_some(id))?;
    w.naval.fleet_registry.fleets.iter().find(|f| f.id == id)
}

pub fn naval_ship_aggression_level(w: &World, ship: ShipId, weaker: bool) -> usize {
    let Some(fleet) = naval_ship_fleet(w, ship) else {
        return 2;
    };
    if let Some(policy) = w.naval.fleet_aggression.get(&fleet.id).filter(|p| p.owner == fleet.owner) {
        return policy.level as usize;
    }
    if Some(fleet.owner) == w.session.human_country {
        return 2;
    }
    let i = match fleet.mission {
        NavalMission::Hold => 0,
        NavalMission::Patrol => 1,
        NavalMission::StrikeForce => 2,
        NavalMission::ConvoyRaiding => 3,
        NavalMission::ConvoyEscort => 4,
        NavalMission::MineLaying => 5,
        NavalMission::MineSweeping => 6,
        NavalMission::Training => 7,
        NavalMission::NavalInvasionSupport => 9,
    };
    let rules = &w.st.defines.naval_aggression;
    let level = if weaker { rules.weaker.get(i).copied().unwrap_or(0) } else { rules.stronger.get(i).copied().unwrap_or(0) };
    aoww_navy::naval_engagement_policy::normalize_ai_aggression_level(level.into(), weaker)
}

/// `ready` memoises task-force readiness over one unchanged World (one zone's
/// eligibility pass); readiness depends only on World and the task force.
pub fn naval_ship_can_join_combat(w: &World, host: &dyn NavalAirHost, ship: ShipId, ready: &mut BTreeMap<u32, bool>) -> bool {
    naval_ship_fleet(w, ship).is_none_or(|f| *ready.entry(f.id).or_insert_with(|| fleet_combat_readiness(w, host, f.id).is_ok()))
}

pub fn naval_submarine_escape_trigger_at(
    w: &World,
    host: &dyn NavalAirHost,
    ship: ShipId,
    own: &[CombatShip],
    zone: u16,
    hour: u64,
) -> bool {
    if !naval_ship_fleet(w, ship).is_some_and(|f| f.mission == NavalMission::ConvoyRaiding) {
        return false;
    }
    let submarines = own.iter().filter(|s| s.hp > 0.0 && s.role == ShipRole::Submarine).count();
    let assessment = crate::naval_assessment::naval_engagement_assessment(w, host, own, zone, hour);
    let (hunters, weaker) = (assessment.known_hunters, assessment.enemy.is_none_or(|enemy| assessment.own < enemy));
    if submarines == 0 || hunters == 0 {
        return false;
    }
    let Some(&ratio) = w.st.defines.naval_condition.sub_escape_ratios.get(naval_ship_aggression_level(w, ship, weaker)) else {
        return false;
    };
    hunters as f64 * ratio as f64 >= submarines as f64
}

pub fn state_naval_engagement_policies(w: &mut World, b: &mut Bin) {
    let mut rows = w.naval.fleet_aggression.values().cloned().collect::<Vec<_>>();
    b.vec(&mut rows);
    if b.is_err() {
        return;
    }
    if rows.windows(2).any(|p| matches!(p, [a, b] if a.fleet >= b.fleet))
        || rows.iter().any(|p| {
            p.level > 4
                || !w.naval.fleet_registry.fleets.iter().any(|f| f.id == p.fleet && f.owner == p.owner)
                || !w.naval.fleets.contains_key(&p.fleet)
                || !w.alive.get(p.owner as usize).copied().unwrap_or(false)
        })
    {
        b.fail("invalid fleet engagement policy");
        return;
    }
    if !b.writing() {
        w.naval.fleet_aggression = rows.into_iter().map(|p| (p.fleet, p)).collect();
    }
}
