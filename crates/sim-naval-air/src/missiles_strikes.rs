//! Manual conventional missile volleys using real launcher ammunition and native missions.
use crate::missiles::{
    MissileFlight, missile_distance_from, missile_kind, missile_launch_distance, missile_launcher_accepts, missile_launcher_location,
    missile_model_valid, missile_raid_profile,
};
use crate::sam_defence::{sam_committed_hits, sam_intercept_volley};
use crate::world_view::{StrikeDamageMut, split_strike_damage};
use crate::{NavalAirHost, state_holder};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::{CountryId, NONE};
use aoww_world::state::raids::RaidTravel;
use aoww_world::{World, military_hour, state_of_province};
use std::collections::BTreeSet;
use std::fmt;

pub use aoww_world::state::missiles::{MissileResult, MissileStrike};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MissileStrikeError {
    Invalid(&'static str),
    Forbidden(String),
    NotFound(&'static str),
    Insufficient(&'static str),
}

impl fmt::Display for MissileStrikeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(m) | Self::NotFound(m) | Self::Insufficient(m) => f.write_str(m),
            Self::Forbidden(m) => f.write_str(m),
        }
    }
}

pub fn missile_production_start_error(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    equipment: &str,
    factories: u32,
) -> Option<MissileStrikeError> {
    if owner.index() >= w.st.n_countries || w.alive.get(owner.index()).copied() != Some(true) {
        return Some(MissileStrikeError::Invalid("invalid missile producer"));
    }
    if !w.st.equipment.kind_of(equipment).is_some_and(missile_kind) || !w.st.equipment.missile_one_use_only(equipment) {
        return Some(MissileStrikeError::Invalid("actual native one-use missile variant required"));
    }
    if !host.design_type_unlocked(w, owner, equipment) {
        return Some(MissileStrikeError::Forbidden("missile model technology not researched".into()));
    }
    if w.st.equipment.equipment_production_condition(equipment).is_some_and(|s| host.script_trigger(w, s, owner) != Some(true)) {
        return Some(MissileStrikeError::Forbidden("native missile production condition unmet".into()));
    }
    if factories == 0 || host.bounded_production_factories(w, owner, factories) < factories {
        return Some(MissileStrikeError::Insufficient("insufficient free military factories"));
    }
    if !w.st.equipment.resolve_design(equipment, None, &Default::default(), &Default::default()).is_ok_and(|p| {
        p.complete && ["air_range", "maximum_speed"].iter().all(|key| p.stats.get(*key).is_some_and(|v| v.is_finite() && *v > 0.0))
    }) {
        return Some(MissileStrikeError::Forbidden("actual missile model performance unavailable".into()));
    }
    None
}

pub fn start_missile_production(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    equipment: &str,
    factories: u32,
) -> Result<(u32, u32), MissileStrikeError> {
    if let Some(e) = missile_production_start_error(w, host, owner, equipment, factories) {
        return Err(e);
    }
    host.grant_and_start_missile_production(w, owner, equipment, factories).map_err(MissileStrikeError::Forbidden)
}

pub fn missile_conventional_mission(w: &World, host: &dyn NavalAirHost, design: u32) -> Option<u8> {
    let (kind, equipment, _, _, _) = host.equipment_design_missile_info(w, CountryId(0), design)?;
    let missions = w.st.equipment.missile_missions(&equipment);
    match kind {
        EquipmentType::GuidedMissile if missions.iter().any(|m| m == "strategic_bomber") => Some(0),
        EquipmentType::BallisticMissile if missions.iter().any(|m| m == "barrage_mission") => Some(1),
        _ => None,
    }
}

pub fn launch_missiles(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    launcher: u32,
    target: u32,
    amount: u32,
) -> Result<u32, MissileStrikeError> {
    let (travel, mission, payload_micro) = missile_launch_assessment(w, host, owner, launcher, target, amount)?;
    let launched_hour = military_hour(w);
    let due_hour = launched_hour.checked_add(travel.hours as u64).ok_or(MissileStrikeError::Invalid("missile flight clock exhausted"))?;
    let id = w.strategic.next_missile_strike_id;
    let next = id.checked_add(1).ok_or(MissileStrikeError::Invalid("missile strike id exhausted"))?;
    let i = w
        .strategic
        .missile_launchers
        .iter()
        .position(|l| l.id == launcher && l.owner == owner)
        .ok_or(MissileStrikeError::NotFound("missile launcher not found"))?;
    let position =
        missile_launcher_location(w, host, launcher).ok_or_else(|| MissileStrikeError::Forbidden("missile origin unavailable".into()))?;
    let design = w.strategic.missile_launchers.get(i).ok_or(MissileStrikeError::NotFound("missile launcher not found"))?.model;
    let equipment = host
        .equipment_design_any(w, design)
        .map(|d| d.plan.equipment.clone())
        .ok_or_else(|| MissileStrikeError::Forbidden("missile launcher design unavailable".into()))?;
    let mut flight =
        MissileFlight { design, equipment, amount, origin_x: position.position.0, origin_y: position.position.1, ..Default::default() };
    let l = w.strategic.missile_launchers.get_mut(i).ok_or(MissileStrikeError::NotFound("missile launcher not found"))?;
    flight.origins = host.draw_launcher_origins(l, amount);
    l.count -= amount;
    if l.count == 0 {
        l.model = 0;
    }
    w.strategic.missile_strikes.push(MissileStrike {
        id,
        owner: owner.raw(),
        target,
        source: position.province,
        launcher,
        launched_hour,
        due_hour,
        flight,
        travel,
        mission,
        payload_micro,
    });
    w.strategic.missile_strikes.sort_by_key(|s| (s.due_hour, s.id));
    w.strategic.next_missile_strike_id = next;
    Ok(id)
}

pub fn missile_launch_assessment(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    launcher: u32,
    target: u32,
    amount: u32,
) -> Result<(RaidTravel, u8, u64), MissileStrikeError> {
    let Some(&victim) = w.controller.get(target as usize) else {
        return Err(MissileStrikeError::Forbidden("conventional missile target must be enemy-controlled land".into()));
    };
    if owner.index() >= w.st.n_countries
        || w.alive.get(owner.index()).copied() != Some(true)
        || !w.st.is_land(target as usize)
        || victim == NONE
        || !w.wars.at_war(owner.raw(), victim.raw())
    {
        return Err(MissileStrikeError::Forbidden("conventional missile target must be enemy-controlled land".into()));
    }
    let l = w
        .strategic
        .missile_launchers
        .iter()
        .find(|l| l.id == launcher && l.owner == owner && l.count > 0)
        .ok_or_else(|| MissileStrikeError::Forbidden("loaded owned missile launcher unavailable".into()))?;
    if amount == 0 || amount > l.count || host.raid_launcher_busy(w, launcher) {
        return Err(MissileStrikeError::Insufficient("missile launcher busy or insufficient actual loaded ammunition"));
    }
    // Native ship modules restrict their allowed ammunition families. A
    // same-slot refit can change that restriction before reconciliation;
    // assessment must reject the old load without destroying or refunding it.
    if !missile_launcher_accepts(w, host, l, l.model) {
        return Err(MissileStrikeError::Forbidden("loaded missile incompatible with current launcher module".into()));
    }
    let mission = missile_conventional_mission(w, host, l.model).ok_or_else(|| {
        MissileStrikeError::Forbidden("model lacks native conventional missile mission; nuclear models require a nuclear raid".into())
    })?;
    let (speed, range) = missile_raid_profile(w, host, owner, launcher).map_err(MissileStrikeError::Forbidden)?;
    let distance = missile_launch_distance(w, host, launcher, target)
        .ok_or_else(|| MissileStrikeError::Forbidden("missile launcher location unavailable".into()))?;
    if distance > range {
        return Err(MissileStrikeError::Forbidden("target beyond actual missile range".into()));
    }
    let hours = (distance / speed).ceil().max(1.0);
    if !hours.is_finite() || hours > u32::MAX as f64 {
        return Err(MissileStrikeError::Invalid("invalid missile flight time"));
    }
    let payload = host
        .equipment_design_any(w, l.model)
        .and_then(|d| host.equipment_model_stat(w, owner, d, "air_bombing"))
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| MissileStrikeError::Forbidden("actual missile bombing payload unavailable".into()))?
        * amount as f64
        * 1_000_000.0;
    if !payload.is_finite() || payload < 1.0 || payload >= u64::MAX as f64 {
        return Err(MissileStrikeError::Invalid("invalid missile payload"));
    }
    Ok((
        RaidTravel { distance_km: distance, range_km: Some(range), speed_kmh: speed, hours: aoww_types::cast::f64_to_u32(hours) },
        mission,
        aoww_types::cast::f64_to_u64(payload.round()),
    ))
}

pub fn next_missile_arrival(w: &World, hour: u64) -> Option<u64> {
    w.strategic.missile_strikes.iter().map(|s| s.due_hour).filter(|&due| due > hour).min()
}

pub fn has_due_missile(w: &World, hour: u64) -> bool {
    w.strategic.missile_strikes.iter().any(|s| s.due_hour <= hour)
}

pub fn tick_missile_strikes(w: &mut World, host: &dyn NavalAirHost, hour: u64) {
    let mut due = Vec::new();
    w.strategic.missile_strikes.retain(|s| {
        if s.due_hour <= hour {
            due.push(s.clone());
            false
        } else {
            true
        }
    });
    due.sort_by_key(|s| (s.due_hour, s.id));
    for strike in due {
        if w.strategic.missile_history.iter().any(|r| r.strike.id == strike.id) {
            continue;
        }
        let intercepted = match sam_intercept_volley(
            w,
            host,
            0,
            strike.id as u64,
            CountryId(strike.owner),
            strike.target,
            strike.flight.design,
            strike.flight.amount,
            hour,
        ) {
            Ok(hits) => hits,
            Err(error) => {
                host.diag(&format!("SAM launch check refused: {error}"));
                sam_committed_hits(w, 0, strike.id as u64)
            }
        };
        let victim = w.controller.get(strike.target as usize).copied().unwrap_or(CountryId(NONE));
        let state = state_of_province(w, strike.target);
        let mut result = MissileResult { strike: strike.clone(), victim: victim.raw(), ..Default::default() };
        if victim != NONE
            && w.wars.at_war(strike.owner, victim.raw())
            && let Some(state) = state
        {
            // Reuse the established strategic-bombing thresholds. Applying
            // them once per manual volley (including barrage) is explicitly
            // an engine interpretation, not an original frequency/formula.
            let payload = strike.payload_micro as f64 / 1_000_000.0
                * crate::air_defense::state_bombing_damage_multiplier(w, state)
                * strike.flight.amount.saturating_sub(intercepted) as f64
                / strike.flight.amount as f64;
            result.effective_payload_micro = aoww_types::cast::f64_to_u64((payload * 1_000_000.0).round()).min(strike.payload_micro);
            let held_by_victim = state_holder(w, state) == victim;
            strike_missile_buildings_in(&mut split_strike_damage(w), strike.target as usize, state, held_by_victim, payload, &mut result);
            if payload >= 50.0 {
                let target = strike.target as usize;
                let start = w.logistics.railway_start.get(target).copied().unwrap_or(0) as usize;
                let end = w.logistics.railway_start.get(target + 1).copied().unwrap_or(0) as usize;
                let segment = (start..end).find_map(|i| {
                    let b = w.logistics.railway_adj.get(i).copied()?;
                    (w.logistics.railway_levels.get(i).copied().unwrap_or(0) > 0 && w.controller.get(b as usize).copied() == Some(victim))
                        .then_some(b)
                });
                if let Some(b) = segment
                    && host.damage_railway_edge(w, strike.target, b)
                {
                    result.railway_levels = 1;
                }
            }
        }
        w.strategic.missile_history.push(result);
    }
}

/// What one missile volley that got through does to the buildings at its target: a land fort level
/// at 50 or more effective payload, then a military factory at 40 or a civilian factory at 20 when the
/// victim holds the state. The levels go to `result`.
pub fn strike_missile_buildings_in(
    damage: &mut StrikeDamageMut,
    target: usize,
    state: usize,
    held_by_victim: bool,
    payload: f64,
    result: &mut MissileResult,
) {
    if payload >= 50.0
        && let (Some(fort), Some(dmg)) = (damage.buildings.land_forts.get_mut(target), damage.buildings.land_fort_damage.get_mut(target))
        && *fort > 0
    {
        *fort -= 1;
        *dmg = dmg.saturating_add(1);
        result.fort_levels = 1;
    }
    if held_by_victim {
        if payload >= 40.0
            && let (Some(mil), Some(dmg)) = (damage.buildings.state_mil.get_mut(state), damage.buildings.state_mil_damage.get_mut(state))
            && *mil > 0
        {
            *mil -= 1;
            *dmg += 1;
            result.military_levels = 1;
        } else if payload >= 20.0
            && let (Some(civ), Some(dmg)) = (damage.buildings.state_civ.get_mut(state), damage.buildings.state_civ_damage.get_mut(state))
            && *civ > 0
        {
            *civ -= 1;
            *dmg += 1;
            result.civilian_levels = 1;
        }
    }
}

fn missile_strike_valid(w: &World, host: &dyn NavalAirHost, s: &MissileStrike) -> bool {
    s.id > 0
        && s.id < w.strategic.next_missile_strike_id
        && (s.owner as usize) < w.st.n_countries
        && (s.target as usize) < w.controller.len()
        && (s.source as usize) < w.controller.len()
        && s.launcher > 0
        && s.launcher < w.strategic.next_missile_launcher_id
        && s.flight.amount > 0
        && s.flight.amount <= w.st.defines.missile_launcher_capacity
        && missile_model_valid(w, host, s.flight.design)
        && host.equipment_design_any(w, s.flight.design).is_some_and(|d| d.plan.equipment == s.flight.equipment)
        && missile_conventional_mission(w, host, s.flight.design) == Some(s.mission)
        && s.payload_micro > 0
        && host.missile_lots_valid(&s.flight.origins, CountryId(s.owner), s.flight.amount as u64, w.st.n_countries)
        && s.flight.origin_x.is_finite()
        && s.flight.origin_y.is_finite()
        && s.flight.origin_x >= 0.0
        && s.flight.origin_x < w.st.map.width as f32
        && s.flight.origin_y >= 0.0
        && s.flight.origin_y <= w.st.map.height as f32
        && s.travel.distance_km.is_finite()
        && s.travel.distance_km >= 0.0
        && s.travel.range_km.is_some_and(|r| r.is_finite() && r >= s.travel.distance_km)
        && s.travel.speed_kmh.is_finite()
        && s.travel.speed_kmh > 0.0
        && s.travel.hours > 0
        && s.travel.hours as f64 == (s.travel.distance_km / s.travel.speed_kmh).ceil().max(1.0)
        && s.launched_hour.checked_add(s.travel.hours as u64) == Some(s.due_hour)
        && s.launched_hour <= w.day as u64 * 24
        && missile_distance_from(w, (s.flight.origin_x, s.flight.origin_y), s.target)
            .is_some_and(|d| (d - s.travel.distance_km).abs() < 0.000001)
}

pub fn missile_strikes_valid(w: &World, host: &dyn NavalAirHost) -> bool {
    let mut ids = BTreeSet::new();
    w.strategic.next_missile_strike_id > 0
        && w.strategic.missile_strikes.windows(2).all(|s| matches!(s, [a, b] if (a.due_hour, a.id) < (b.due_hour, b.id)))
        && w.strategic.missile_strikes.iter().all(|s| ids.insert(s.id) && missile_strike_valid(w, host, s))
        && w.strategic.missile_history.iter().all(|r| {
            ids.insert(r.strike.id)
                && missile_strike_valid(w, host, &r.strike)
                && (r.victim == NONE || (r.victim as usize) < w.st.n_countries)
                && r.strike.due_hour <= w.day as u64 * 24
                && r.effective_payload_micro <= r.strike.payload_micro
                && r.fort_levels <= 1
                && r.military_levels <= 1
                && r.civilian_levels <= 1
                && r.military_levels.checked_add(r.civilian_levels).is_some_and(|n| n <= 1)
                && r.railway_levels <= 1
        })
}
