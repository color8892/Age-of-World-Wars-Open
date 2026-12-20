//! Agency eligibility and daily progress. Operations run only after an active day.
use crate::operative_events::{operative_holding_agency, operative_locked_slots, operative_unavailable_slots};
use crate::operative_recruitment::{clean_operative_assignments, deliver_recruits, operative_slot_capacity};
use crate::{IntelCommandError as CommandError, IntelHost};
use aoww_types::CountryId;
use aoww_world::World;

pub fn can_recruit_operative(w: &World, owner: CountryId, slot: u8) -> Result<(), CommandError> {
    let a = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .filter(|a| a.created && w.alive.get(owner.index()) == Some(&true))
        .ok_or(CommandError::forbidden("completed agency required"))?;
    if a.building.is_some() {
        return Err(CommandError::forbidden("recruitment pauses during agency upgrades"));
    }
    if slot as usize >= operative_slot_capacity(w, owner.raw()) {
        return Err(CommandError::forbidden("operative slot is not unlocked"));
    }
    if operative_locked_slots(w, owner).contains(&slot) {
        return Err(CommandError::forbidden("operative slot is temporarily locked"));
    }
    if a.operatives.iter().any(|o| o.slot == slot) || w.intel.recruitment.in_flight_slots(owner.raw()).contains(&slot) {
        return Err(CommandError::conflict("operative slot is occupied"));
    }
    Ok(())
}

pub fn can_retire_operative(w: &World, owner: CountryId, slot: u8) -> Result<(), CommandError> {
    let a = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .filter(|a| a.created && w.alive.get(owner.index()) == Some(&true))
        .ok_or(CommandError::forbidden("completed agency required"))?;
    let o = a.operatives.iter().find(|o| o.slot == slot).ok_or(CommandError::invalid("unknown live operative slot"))?;
    if o.captured.is_some() {
        return Err(CommandError::forbidden("captured operatives cannot be retired"));
    }
    Ok(())
}

pub fn can_cancel_operation(w: &World, owner: CountryId, operation: usize, target: u16) -> Result<(), CommandError> {
    if operation >= u16::MAX as usize || w.alive.get(owner.index()) != Some(&true) {
        return Err(CommandError::invalid("unknown operation or inactive country"));
    }
    let a = w.people.agency.get(owner.index()).and_then(Option::as_ref).ok_or(CommandError::forbidden("agency required"))?;
    if !a.operations.iter().any(|op| op.def == aoww_types::cast::to_u16(operation) && op.target == target) {
        return Err(CommandError::forbidden("operation is not preparing"));
    }
    Ok(())
}

pub fn can_create_agency(w: &World, owner: CountryId, free_civ_factories: fn(&World, u16) -> i64) -> Result<(), CommandError> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(CommandError::forbidden("country is not active"));
    }
    if !w.people.agency.get(owner.index()).is_some_and(Option::is_none) && !operative_holding_agency(w, owner) {
        return Err(CommandError::conflict("agency already exists or is being created"));
    }
    if free_civ_factories(w, owner.raw()) < w.st.defines.agency_creation_factories as i64 {
        return Err(CommandError::insufficient("free civilian factories"));
    }
    Ok(())
}

pub fn can_upgrade_agency(
    w: &World,
    host: &dyn IntelHost,
    owner: CountryId,
    upgrade: usize,
    free_civ_factories: fn(&World, u16) -> i64,
) -> Result<(), CommandError> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(CommandError::forbidden("country is not active"));
    }
    let def =
        w.st.intel_data
            .upgrades
            .get(upgrade)
            .filter(|_| upgrade <= u16::MAX as usize)
            .ok_or(CommandError::invalid("unknown agency upgrade"))?;
    let agency = w
        .people
        .agency
        .get(owner.index())
        .and_then(Option::as_ref)
        .filter(|a| a.created)
        .ok_or(CommandError::forbidden("completed agency required"))?;
    if agency.building.is_some() {
        return Err(CommandError::conflict("an agency upgrade is already being built"));
    }
    if def.new_operative_slots.is_empty()
        || agency
            .upgrades
            .iter()
            .find(|(u, _)| *u as usize == upgrade)
            .is_some_and(|(_, level)| *level as usize >= def.new_operative_slots.len())
    {
        return Err(CommandError::conflict("agency upgrade is already at its maximum level"));
    }
    if free_civ_factories(w, owner.raw()) < def.factories_per_day.max(0) as i64 {
        return Err(CommandError::insufficient("free civilian factories"));
    }
    if def.available.as_ref().is_some_and(|s| host.script_trigger(w, s, owner) != Some(true)) {
        return Err(CommandError::forbidden("agency upgrade requirements are not met"));
    }
    Ok(())
}

/// Snapshot costs before any country advances its daily events.
pub fn upgrade_durations(w: &World) -> Vec<u16> {
    let upgrade_days = w.st.defines.agency_upgrade_days;
    // Each agency builds an upgrade in `agency_upgrade_days` scaled by its own `agency_upgrade_time`.
    (0..w.people.agency.len())
        .map(|c| {
            let factor = f64::from(crate::cryptology::agency_modifier(w, CountryId(aoww_types::cast::to_u16(c)), "agency_upgrade_time"));
            aoww_types::cast::f64_to_u16((f64::from(upgrade_days) * (1.0 + factor).max(0.1)).round().clamp(1.0, f64::from(u16::MAX)))
        })
        .collect()
}

/// Returns whether this country may now run missions and operations.
/// Creation and upgrades consume the whole day, including their last tick.
pub fn advance_agency(host: &dyn IntelHost, w: &mut World, c: usize, creation_days: u16, upgrade_days: u16) -> bool {
    let owner = CountryId(aoww_types::cast::to_u16(c));
    let Some(created) = w.people.agency.get(c).and_then(Option::as_ref).map(|a| a.created) else {
        return false;
    };
    if !created {
        let holding = operative_holding_agency(w, owner);
        if holding {
            return false;
        }
        if let Some(a) = w.people.agency.get_mut(c).and_then(Option::as_mut) {
            a.creation_days += 1;
            if a.creation_days >= creation_days {
                a.created = true;
            }
        }
        return false;
    }
    if let Some(a) = w.people.agency.get_mut(c).and_then(Option::as_mut)
        && a.building.is_some()
    {
        if let Some((up, days)) = a.building.as_mut() {
            *days += 1;
            if *days >= upgrade_days {
                match a.upgrades.iter_mut().find(|(u, _)| u == up) {
                    Some((_, lv)) => *lv += 1,
                    None => a.upgrades.push((*up, 1)),
                }
                a.building = None;
            }
        }
        clean_operative_assignments(host, w, owner);
        return false;
    }
    let unavailable = operative_unavailable_slots(w, owner);
    let Some(a) = w.people.agency.get_mut(c).and_then(Option::as_mut) else {
        return false;
    };
    for o in a.operatives.iter_mut() {
        if !o.ready && o.captured.is_none() && !unavailable.contains(&o.slot) {
            o.days_left = o.days_left.saturating_sub(1);
            o.ready = o.days_left == 0;
        }
    }
    // Named recruits train alongside, and like them wait while an upgrade is built.
    if w.intel.recruitment.in_flight_count(owner.raw()) > 0 {
        deliver_recruits(w, owner);
    }
    clean_operative_assignments(host, w, owner);
    true
}
