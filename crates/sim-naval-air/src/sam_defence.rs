//! Explicit project SAM interception; unresolved native mappings never launch.
use crate::{Bin, NavalAirHost};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::missiles::MissileLauncher;
pub use aoww_world::state::sam_defence::{SamDefencePolicy, SamInterceptionAttempt};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SamDefenceError {
    Invalid(String),
    Forbidden(&'static str),
    NotFound(&'static str),
}

impl fmt::Display for SamDefenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(msg) => f.write_str(msg),
            Self::Forbidden(msg) | Self::NotFound(msg) => f.write_str(msg),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SamReservation {
    family: u8,
    strike: u64,
    ordinal: u32,
    defender: u16,
    attacker: u16,
    target: u32,
    launcher: u32,
    model: u32,
    incoming_model: u32,
    incoming_amount: u32,
    hour: u64,
    probability: f64,
    platform: MissileLauncher,
    source: u32,
    position: (f32, f32),
    target_controller: u16,
}

pub fn probability(mapping: u8, aa_factor: f64) -> Result<f64, String> {
    if mapping != 1 {
        return Err("native SAM probability mapping is unresolved; choose the explicit project AA-factor mode".into());
    }
    if !aa_factor.is_finite() || !(0.0..=1.0).contains(&aa_factor) {
        return Err("SAM AA factor must use finite 0..1 units; values are not clamped".into());
    }
    Ok(aa_factor)
}

fn target_kind(kind: u8) -> bool {
    matches!(
        EquipmentType::from_u8(kind),
        Some(EquipmentType::GuidedMissile | EquipmentType::BallisticMissile | EquipmentType::NuclearMissile)
    )
}

pub fn set_sam_defence_policy(w: &mut World, owner: CountryId, mapping: u8, targets: &[u8]) -> Result<(), SamDefenceError> {
    if w.alive.get(owner.index()) != Some(&true) || mapping > 1 || targets.iter().any(|&k| !target_kind(k)) {
        return Err(SamDefenceError::Invalid("invalid SAM policy owner, mapping or explicit target type".into()));
    }
    let mut targets = targets.to_vec();
    targets.sort_unstable();
    targets.dedup();
    w.strategic.sam_defence_policies.retain(|p| p.owner != owner);
    if mapping != 0 {
        w.strategic.sam_defence_policies.push(SamDefencePolicy { owner: owner.raw(), mapping, target_types: targets });
        w.strategic.sam_defence_policies.sort_by_key(|p| p.owner);
    }
    Ok(())
}

fn sam_model_info(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    model: u32,
) -> Option<(EquipmentType, String, Option<f64>, Option<f64>)> {
    let d = host.equipment_design_any(w, model)?;
    let kind = d.kind?;
    let range = host.equipment_model_stat(w, owner, d, "air_range");
    let aa = host.equipment_model_stat(w, owner, d, "air_attack");
    Some((kind, d.plan.equipment.clone(), range, aa))
}

pub fn sam_defence_launcher_check(w: &World, host: &dyn NavalAirHost, owner: CountryId, launcher: u32) -> Result<(), SamDefenceError> {
    let l = w
        .strategic
        .missile_launchers
        .iter()
        .find(|l| l.owner == owner && l.id == launcher)
        .ok_or(SamDefenceError::NotFound("owned SAM launcher missing"))?;
    let (kind, equipment, range, aa) = sam_model_info(w, host, owner, l.model)
        .filter(|(k, _, _, _)| *k == EquipmentType::SamMissile)
        .ok_or(SamDefenceError::NotFound("launcher has no actual SAM model"))?;
    let _ = kind;
    if l.count == 0
        || !crate::missiles::missile_launcher_accepts(w, host, l, l.model)
        || crate::missiles::missile_launcher_location(w, host, launcher).is_none()
        || !w.st.equipment.missile_missions(&equipment).iter().any(|m| m == "sam_mission")
        || host.raid_launcher_busy(w, launcher)
    {
        return Err(SamDefenceError::Invalid("SAM platform is unavailable or empty".into()));
    }
    range.filter(|v| v.is_finite() && *v > 0.0).ok_or(SamDefenceError::Forbidden("actual SAM range unavailable"))?;
    probability(1, aa.ok_or(SamDefenceError::Forbidden("SAM AA factor unavailable"))?).map_err(SamDefenceError::Invalid)?;
    Ok(())
}

pub fn set_sam_defence_launcher(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    launcher: u32,
    enabled: bool,
) -> Result<(), SamDefenceError> {
    if enabled {
        sam_defence_launcher_check(w, host, owner, launcher)?;
    } else if !w.strategic.missile_launchers.iter().any(|l| l.id == launcher && l.owner == owner) {
        return Err(SamDefenceError::NotFound("owned SAM launcher missing"));
    }
    w.strategic.sam_defence_launchers.retain(|&id| id != launcher);
    if enabled {
        w.strategic.sam_defence_launchers.push(launcher);
        w.strategic.sam_defence_launchers.sort_unstable();
    }
    Ok(())
}

pub fn sam_interception_reservation(
    w: &World,
    host: &dyn NavalAirHost,
    family: u8,
    strike: u64,
    ordinal: u32,
    attacker: CountryId,
    target: u32,
    incoming_model: u32,
    incoming_amount: u32,
    hour: u64,
) -> Result<Option<SamReservation>, String> {
    let kind = host.equipment_design_any(w, incoming_model).and_then(|d| d.kind).ok_or("incoming missile model unavailable")?;
    if family > 1
        || strike == 0
        || incoming_amount == 0
        || incoming_amount > w.st.defines.missile_launcher_capacity
        || ordinal >= incoming_amount
        || !target_kind(kind as u8)
        || w.alive.get(attacker.index()) != Some(&true)
    {
        return Err("invalid incoming missile identity".into());
    }
    let victim = *w.controller.get(target as usize).ok_or("incoming missile target missing")?;
    if w.strategic.sam_interception_attempts.iter().any(|a| (a.family, a.strike, a.ordinal) == (family, strike, ordinal)) {
        return Ok(None);
    }
    for &launcher in &w.strategic.sam_defence_launchers {
        let Some(l) = w.strategic.missile_launchers.iter().find(|l| l.id == launcher) else {
            continue;
        };
        if !w.wars.at_war(l.owner, attacker.raw()) || (l.owner != victim && !host.is_ally(w, CountryId(l.owner), victim)) {
            continue;
        }
        let Some(policy) = w
            .strategic
            .sam_defence_policies
            .iter()
            .find(|p| p.owner == l.owner && p.mapping == 1 && p.target_types.contains(&(kind as u8)))
        else {
            continue;
        };
        if sam_defence_launcher_check(w, host, CountryId(l.owner), launcher).is_err() {
            continue;
        }
        let (_, _, range, aa) = sam_model_info(w, host, CountryId(l.owner), l.model).ok_or("SAM model missing")?;
        let range = range.ok_or("SAM range unresolved")?;
        let Some(distance) = crate::missiles::missile_launch_distance(w, host, launcher, target) else {
            continue;
        };
        if distance > range {
            continue;
        }
        let aa = aa.ok_or("SAM AA factor unavailable")?;
        let probability = probability(policy.mapping, aa)?;
        let location = crate::missiles::missile_launcher_location(w, host, launcher).ok_or("SAM location unavailable")?;
        return Ok(Some(SamReservation {
            family,
            strike,
            ordinal,
            defender: l.owner,
            attacker: attacker.raw(),
            target,
            launcher,
            model: l.model,
            incoming_model,
            incoming_amount,
            hour,
            probability,
            platform: l.clone(),
            source: location.province,
            position: location.position,
            target_controller: victim.raw(),
        }));
    }
    Ok(None)
}

pub fn commit_sam_interception(w: &mut World, host: &dyn NavalAirHost, reservation: SamReservation) -> Result<bool, String> {
    // Recheck the immutable reservation immediately before the single mutation.
    let current = sam_interception_reservation(
        w,
        host,
        reservation.family,
        reservation.strike,
        reservation.ordinal,
        CountryId(reservation.attacker),
        reservation.target,
        reservation.incoming_model,
        reservation.incoming_amount,
        reservation.hour,
    )?;
    if current.as_ref() != Some(&reservation) {
        return Err("SAM target or ammunition reservation changed; no launch committed".into());
    }
    let i = w
        .strategic
        .missile_launchers
        .iter()
        .position(|l| l.id == reservation.launcher && l.model == reservation.model && l.count > 0)
        .ok_or("reserved SAM ammunition missing")?;
    let draw = aoww_types::rng::below(
        aoww_types::rng::Stream::SamIntercept,
        &[reservation.family as u64, reservation.strike, reservation.ordinal as u64, reservation.launcher as u64],
        1_000_000,
    );
    let hit = reservation.probability == 1.0 || (reservation.probability > 0.0 && (draw as f64) < reservation.probability * 1_000_000.0);
    let launcher = w.strategic.missile_launchers.get_mut(i).ok_or("reserved SAM ammunition missing")?;
    let _ = host.draw_launcher_origins(launcher, 1);
    launcher.count -= 1;
    if launcher.count == 0 {
        launcher.model = 0;
    }
    w.strategic.sam_interception_attempts.push(SamInterceptionAttempt {
        family: reservation.family,
        strike: reservation.strike,
        ordinal: reservation.ordinal,
        defender: reservation.defender,
        attacker: reservation.attacker,
        target: reservation.target,
        launcher: reservation.launcher,
        model: reservation.model,
        hour: reservation.hour,
        hit,
        incoming_model: reservation.incoming_model,
        incoming_amount: reservation.incoming_amount,
        source: reservation.source,
        platform_state: reservation.platform.state,
        platform_ship: reservation.platform.ship,
        platform_slot: reservation.platform.slot,
        target_controller: reservation.target_controller,
    });
    w.strategic.sam_interception_attempts.sort_by_key(|a| (a.family, a.strike, a.ordinal));
    Ok(hit)
}

pub fn sam_intercept_volley(
    w: &mut World,
    host: &dyn NavalAirHost,
    family: u8,
    strike: u64,
    attacker: CountryId,
    target: u32,
    model: u32,
    amount: u32,
    hour: u64,
) -> Result<u32, String> {
    let mut hits = 0;
    for ordinal in 0..amount {
        if let Some(previous) =
            w.strategic.sam_interception_attempts.iter().find(|a| (a.family, a.strike, a.ordinal) == (family, strike, ordinal))
        {
            if previous.attacker != attacker
                || previous.target != target
                || previous.incoming_model != model
                || previous.incoming_amount != amount
            {
                return Err("committed interception identity belongs to a different incoming missile".into());
            }
            hits += u32::from(previous.hit);
            continue;
        }
        if let Some(reservation) = sam_interception_reservation(w, host, family, strike, ordinal, attacker, target, model, amount, hour)? {
            hits += u32::from(commit_sam_interception(w, host, reservation)?);
        }
    }
    Ok(hits)
}

pub use aoww_world::shared_reads::sam_committed_hits;

pub fn clear_sam_defence_country(w: &mut World, owner: CountryId) {
    w.strategic.sam_defence_policies.retain(|p| p.owner != owner);
    w.strategic.sam_defence_launchers.retain(|id| w.strategic.missile_launchers.iter().any(|l| l.id == *id && l.owner != owner));
    // Keep committed target identities through country recycling: no re-roll.
}

pub fn sam_defence_valid(world: &World, host: &dyn NavalAirHost) -> bool {
    world.strategic.sam_defence_launchers.windows(2).all(|w| matches!(w, [a, b] if a < b))
        && world.strategic.sam_defence_launchers.iter().all(|id| world.strategic.missile_launchers.iter().any(|l| l.id == *id))
        && world.strategic.sam_defence_policies.windows(2).all(|w| matches!(w, [a, b] if a.owner < b.owner))
        && world.strategic.sam_defence_policies.iter().all(|p| {
            (p.owner as usize) < world.st.n_countries
                && p.mapping == 1
                && p.target_types.windows(2).all(|w| matches!(w, [a, b] if a < b))
                && p.target_types.iter().all(|&k| target_kind(k))
        })
        && world
            .strategic
            .sam_interception_attempts
            .windows(2)
            .all(|w| matches!(w, [a, b] if (a.family, a.strike, a.ordinal) < (b.family, b.strike, b.ordinal)))
        && world.strategic.sam_interception_attempts.iter().all(|a| {
            a.family <= 1
                && a.strike > 0
                && a.strike
                    < (if a.family == 0 { world.strategic.next_missile_strike_id as u64 } else { world.war.conflicts.next_raid_id as u64 })
                && (a.defender as usize) < world.st.n_countries
                && (a.attacker as usize) < world.st.n_countries
                && a.defender != a.attacker
                && (a.target as usize) < world.controller.len()
                && a.launcher > 0
                && a.launcher < world.strategic.next_missile_launcher_id
                && a.hour <= world.day as u64 * 24 + 24
                && a.incoming_amount > 0
                && a.incoming_amount <= world.st.defines.missile_launcher_capacity
                && a.ordinal < a.incoming_amount
                && (a.source as usize) < world.controller.len()
                && (a.target_controller as usize) < world.st.n_countries
                && (a.platform_state.is_some() != a.platform_ship.is_some())
                && a.platform_state.is_none_or(|s| world.st.states.get(s as usize).is_some_and(|st| st.provinces.contains(&a.source)))
                && a.platform_ship.is_none_or(|s| s > 0)
                && host.equipment_design_any(world, a.model).and_then(|d| d.kind).is_some_and(|k| k == EquipmentType::SamMissile)
                && host.equipment_design_any(world, a.incoming_model).and_then(|d| d.kind).is_some_and(|kind| target_kind(kind as u8))
                && (a.family != 0
                    || world
                        .strategic
                        .missile_strikes
                        .iter()
                        .chain(world.strategic.missile_history.iter().map(|r| &r.strike))
                        .find(|s| s.id as u64 == a.strike)
                        .is_none_or(|s| {
                            s.owner == a.attacker
                                && s.target == a.target
                                && s.flight.design == a.incoming_model
                                && s.flight.amount == a.incoming_amount
                                && a.hour >= s.launched_hour
                        }))
                && (a.family != 1
                    || world.war.conflicts.active_raids.iter().find(|r| r.id as u64 == a.strike).is_none_or(|r| {
                        r.actor == a.attacker
                            && r.target == a.target
                            && r.missile.as_ref().is_some_and(|f| f.design == a.incoming_model && f.amount == a.incoming_amount)
                    }))
                && (a.family != 1
                    || world
                        .war
                        .conflicts
                        .raid_history
                        .iter()
                        .find(|r| r.id as u64 == a.strike)
                        .is_none_or(|r| r.actor == a.attacker && r.target == a.target && r.hour == a.hour))
        })
}

pub fn validate_sam_defence(w: &World, host: &dyn NavalAirHost, b: &mut Bin) {
    if !b.is_err() && !sam_defence_valid(w, host) {
        b.fail("invalid SAM policy, launcher or interception identity");
    }
}
