//! Country intelligence offices, agency emblems and explicitly shared plan visibility.
//! Rules beyond native numeric parameters are engine rules; see docs/country.md.
use aoww_save::Bin;
use aoww_world::{World, same_faction, state_holder};
const OFFSITE_CIV: usize = 0;
const OFFSITE_MIL: usize = 1;
use crate::IntelCommandError;
use aoww_types::CountryId;
pub use aoww_world::state::intelligence_coordination::{IntelligenceCoordination, IntelligenceCountrySettings, SpymasterAppointment};
use std::collections::BTreeSet;
pub fn faction_spymaster(w: &World, member: u16) -> Option<u16> {
    let leader = w.diplomacy.factions.leader.get(member as usize).copied().flatten()?;
    let country = w.intel.coordination.appointments.iter().find(|r| r.leader == leader)?.country?;
    eligible_spymaster(w, leader, CountryId(country)).then_some(country)
}
pub fn spymaster_cooldown_left(w: &World, member: u16) -> u32 {
    w.diplomacy
        .factions
        .leader
        .get(member as usize)
        .copied()
        .flatten()
        .and_then(|leader| w.intel.coordination.appointments.iter().find(|r| r.leader == leader))
        .map_or(0, |r| r.next_change_day.saturating_sub(w.day))
}
pub fn spymaster_cost(w: &World) -> Option<(i32, f64)> {
    let rules = w.st.defines.spymaster.as_ref()?;
    Some(if w.st.installed_dlcs.contains("Thunder at Our Gates") { (0, rules.initiative_cost) } else { (rules.pp_cost, 0.0) })
}
pub fn can_set_spymaster(w: &World, owner: CountryId, country: CountryId) -> Result<(), IntelCommandError> {
    coordination_country_check(w, owner)?;
    let rules = w.st.defines.spymaster.as_ref().ok_or(IntelCommandError::forbidden("native spymaster parameters unavailable"))?;
    if w.diplomacy.factions.leader.get(owner.index()) != Some(&Some(owner.raw())) {
        return Err(IntelCommandError::forbidden("only the current faction leader can appoint a spymaster"));
    }
    if !eligible_spymaster(w, owner.raw(), country) {
        return Err(IntelCommandError::forbidden("candidate needs a completed agency in this living, non-hostile faction"));
    }
    let upgrades = w
        .people
        .agency
        .get(country.index())
        .and_then(Option::as_ref)
        .ok_or(IntelCommandError::forbidden("candidate agency unavailable"))?
        .upgrades
        .iter()
        .map(|(_, n)| *n as u32)
        .sum::<u32>();
    if upgrades < rules.min_upgrades {
        return Err(IntelCommandError::forbidden(format!("candidate requires {} completed agency upgrade levels", rules.min_upgrades)));
    }
    if faction_spymaster(w, owner.raw()) == Some(country.raw()) {
        return Err(IntelCommandError::conflict("country is already spymaster"));
    }
    if spymaster_cooldown_left(w, owner.raw()) > 0 {
        return Err(IntelCommandError::forbidden(format!(
            "spymaster appointment cooldown: {} days",
            spymaster_cooldown_left(w, owner.raw())
        )));
    }
    let (pp, initiative) = spymaster_cost(w).ok_or(IntelCommandError::forbidden("native spymaster parameters unavailable"))?;
    if pp > 0 && w.politics.political_power.get(owner.index()).copied().unwrap_or(0) < pp {
        return Err(IntelCommandError::insufficient("insufficient political power for spymaster appointment"));
    }
    if initiative > 0.0 && w.diplomacy.factions.initiative.get(owner.index()).copied().unwrap_or(0.0) < initiative {
        return Err(IntelCommandError::insufficient("insufficient faction initiative for spymaster appointment"));
    }
    w.day.checked_add(rules.cooldown_days).ok_or(IntelCommandError::invalid("spymaster cooldown date exhausted"))?;
    Ok(())
}
pub fn set_spymaster(w: &mut World, owner: CountryId, country: CountryId) -> Result<(), IntelCommandError> {
    can_set_spymaster(w, owner, country)?;
    let cooldown_days =
        w.st.defines.spymaster.as_ref().ok_or(IntelCommandError::forbidden("native spymaster parameters unavailable"))?.cooldown_days;
    let until = w.day + cooldown_days;
    let (pp, initiative) = spymaster_cost(w).ok_or(IntelCommandError::forbidden("native spymaster parameters unavailable"))?;
    if let Some(slot) = w.politics.political_power.get_mut(owner.index()) {
        *slot -= pp;
    }
    if let Some(slot) = w.diplomacy.factions.initiative.get_mut(owner.index()) {
        *slot -= initiative;
    }
    let row = SpymasterAppointment { leader: owner.raw(), country: Some(country.raw()), changed_day: w.day, next_change_day: until };
    if let Some(old) = w.intel.coordination.appointments.iter_mut().find(|r| r.leader == owner) {
        *old = row;
    } else {
        w.intel.coordination.appointments.push(row);
        w.intel.coordination.appointments.sort_by_key(|r| r.leader);
    }
    Ok(())
}
/// Ordered native weight bands applied to actual held civ+mil/offsite factories;
/// floor only after summing all other eligible members, never create operatives.
pub fn spymaster_extra_slots(w: &World, country: CountryId) -> usize {
    if faction_spymaster(w, country.raw()) != Some(country.raw()) {
        return 0;
    }
    let Some(rules) = w.st.defines.spymaster.as_ref() else {
        return 0;
    };
    let Some(leader) = w.diplomacy.factions.leader.get(country.index()).copied().flatten() else {
        return 0;
    };
    let mut factories = w
        .buildings
        .offsite_buildings
        .iter()
        .map(|v| {
            aoww_types::cast::to_u64(v.get(OFFSITE_CIV).copied().unwrap_or(0).max(0))
                + aoww_types::cast::to_u64(v.get(OFFSITE_MIL).copied().unwrap_or(0).max(0))
        })
        .collect::<Vec<_>>();
    for s in 0..w.st.states.len() {
        if let Some(n) = factories.get_mut(state_holder(w, s) as usize) {
            *n = n.saturating_add(
                aoww_types::cast::to_u64(w.buildings.state_civ.get(s).copied().unwrap_or(0).max(0))
                    + aoww_types::cast::to_u64(w.buildings.state_mil.get(s).copied().unwrap_or(0).max(0)),
            );
        }
    }
    let mut slots = 0.0;
    for (c, n) in factories.into_iter().enumerate() {
        let c = aoww_types::cast::to_u16(c);
        if c == country
            || w.alive.get(c as usize) != Some(&true)
            || w.diplomacy.factions.leader.get(c as usize) != Some(&Some(leader))
            || w.wars.at_war(country.raw(), c)
        {
            continue;
        }
        slots += rules.member_slots.iter().rev().find(|(_, threshold)| n >= *threshold as u64).map_or(0.0, |r| r.0);
    }
    aoww_types::cast::f64_to_usize(slots.floor().min(w.st.intel_data.lifecycle_rules.max_recruited as f64))
}
pub fn agency_emblems(w: &World) -> Vec<String> {
    w.st.intel_data
        .agencies
        .iter()
        .filter(|d| !d.picture.is_empty())
        .map(|d| d.picture.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
pub fn agency_emblem(w: &World, owner: CountryId) -> Option<&str> {
    w.intel.coordination.countries.get(owner.index())?.emblem.as_deref()
}
pub fn can_set_agency_emblem(w: &World, owner: CountryId, picture: &str) -> Result<(), IntelCommandError> {
    coordination_country_check(w, owner)?;
    if !w.people.agency.get(owner.index()).and_then(Option::as_ref).is_some_and(|a| a.created) {
        return Err(IntelCommandError::forbidden("completed agency required to edit its emblem"));
    }
    if !agency_emblems(w).iter().any(|s| s == picture) {
        return Err(IntelCommandError::forbidden("emblem is not in the loaded agency logo catalog"));
    }
    Ok(())
}
pub fn plans_shared(w: &World, owner: CountryId) -> bool {
    w.intel.coordination.countries.get(owner.index()).is_some_and(|r| {
        r.share_plans && r.shared_with.is_some() && r.shared_with == w.diplomacy.factions.leader.get(owner.index()).copied().flatten()
    })
}
pub fn allied_plans_visible(w: &World, owner: CountryId) -> bool {
    w.intel.coordination.countries.get(owner.index()).is_some_and(|r| r.show_allied_plans)
}
pub fn can_set_plan_sharing(w: &World, owner: CountryId, enabled: bool) -> Result<(), IntelCommandError> {
    coordination_country_check(w, owner)?;
    if enabled && w.diplomacy.factions.leader.get(owner.index()).copied().flatten().is_none() {
        return Err(IntelCommandError::forbidden("join a faction before sharing battle plans"));
    }
    Ok(())
}
pub fn set_plan_sharing(w: &mut World, owner: CountryId, enabled: bool) -> Result<(), IntelCommandError> {
    can_set_plan_sharing(w, owner, enabled)?;
    let shared_with = if enabled { w.diplomacy.factions.leader.get(owner.index()).copied().flatten() } else { None };
    if let Some(country) = w.intel.coordination.countries.get_mut(owner.index()) {
        country.share_plans = enabled;
        country.shared_with = shared_with;
    }
    Ok(())
}
pub fn can_set_allied_plans_visible(w: &World, owner: CountryId, _enabled: bool) -> Result<(), IntelCommandError> {
    coordination_country_check(w, owner)
}
pub fn set_allied_plans_visible(w: &mut World, owner: CountryId, enabled: bool) -> Result<(), IntelCommandError> {
    can_set_allied_plans_visible(w, owner, enabled)?;
    if let Some(country) = w.intel.coordination.countries.get_mut(owner.index()) {
        country.show_allied_plans = enabled;
    }
    Ok(())
}
pub fn can_observe_shared_plan(w: &World, observer: u16, owner: CountryId) -> bool {
    observer != owner
        && w.alive.get(observer as usize) == Some(&true)
        && w.alive.get(owner.index()) == Some(&true)
        && allied_plans_visible(w, CountryId(observer))
        && plans_shared(w, owner)
        && same_faction(w, observer, owner.raw())
        && !w.wars.at_war(observer, owner.raw())
}

pub fn set_agency_emblem(w: &mut World, owner: CountryId, picture: &str) -> Result<(), IntelCommandError> {
    can_set_agency_emblem(w, owner, picture)?;
    if let Some(country) = w.intel.coordination.countries.get_mut(owner.index()) {
        country.emblem = Some(picture.into());
    }
    Ok(())
}

fn coordination_country_check(w: &World, owner: CountryId) -> Result<(), IntelCommandError> {
    if w.alive.get(owner.index()) != Some(&true) {
        return Err(IntelCommandError::forbidden("country is not active"));
    }
    Ok(())
}

fn eligible_spymaster(w: &World, leader: u16, country: CountryId) -> bool {
    w.alive.get(leader as usize) == Some(&true)
        && w.alive.get(country.index()) == Some(&true)
        && w.diplomacy.factions.leader.get(leader as usize) == Some(&Some(leader))
        && w.diplomacy.factions.leader.get(country.index()) == Some(&Some(leader))
        && !w.wars.at_war(leader, country.raw())
        && w.people.agency.get(country.index()).and_then(Option::as_ref).is_some_and(|a| a.created)
}

/// Engine AI policy: an AI-owned current faction member consents to share
/// its existing plans. Player countries retain their explicit setting.
pub fn tick_ai_plan_sharing(w: &mut World) {
    for c in 0..w.st.n_countries {
        let owner = aoww_types::cast::to_u16(c);
        if w.session.human_country == Some(owner) || w.focus.manual.get(c) == Some(&true) || w.alive.get(c) != Some(&true) {
            continue;
        }
        let share =
            w.diplomacy.factions.leader.get(c).copied().flatten().is_some() && w.army_command.battle_plans.iter().any(|p| p.owner == owner);
        if plans_shared(w, CountryId(owner)) != share {
            let _ = set_plan_sharing(w, CountryId(owner), share);
        }
    }
}

/// A live departure consumes only that country's old faction consent and
/// its real office. Store the vacancy immediately, retaining its paid
/// appointment/cooldown tombstone even if it rejoins in this effect batch.
pub fn revoke_intelligence_faction_departure(w: &mut World, country: CountryId) {
    if let Some(settings) = w.intel.coordination.countries.get_mut(country.index()) {
        settings.share_plans = false;
        settings.shared_with = None;
    }
    for row in &mut w.intel.coordination.appointments {
        if row.country == Some(country.raw()) {
            row.country = None;
        }
    }
}

pub fn reconcile_intelligence_coordination(w: &mut World) {
    for (c, settings) in w.intel.coordination.countries.iter_mut().enumerate() {
        if settings.shared_with.is_some() && settings.shared_with != w.diplomacy.factions.leader.get(c).copied().flatten() {
            settings.share_plans = false;
            settings.shared_with = None;
        }
    }
    let leaders = w
        .intel
        .coordination
        .appointments
        .iter()
        .filter(|r| {
            w.alive.get(r.leader as usize) == Some(&true) && w.diplomacy.factions.leader.get(r.leader as usize) == Some(&Some(r.leader))
        })
        .map(|r| r.leader)
        .collect::<BTreeSet<_>>();
    let valid = w
        .intel
        .coordination
        .appointments
        .iter()
        .filter_map(|r| r.country.filter(|&c| eligible_spymaster(w, r.leader, CountryId(c))).map(|c| (r.leader, c)))
        .collect::<BTreeSet<_>>();
    for row in &mut w.intel.coordination.appointments {
        if !leaders.contains(&row.leader) || row.country.is_some_and(|c| !valid.contains(&(row.leader, c))) {
            row.country = None;
        }
    }
    // An absent faction may be re-created in the same command/effect or
    // later; retain an unexpired cooldown, never its old occupant.
    w.intel.coordination.appointments.retain(|r| leaders.contains(&r.leader) || r.next_change_day > w.day);
}

pub fn clear_intelligence_coordination_country(w: &mut World, country: CountryId) {
    revoke_intelligence_faction_departure(w, country);
    if let Some(settings) = w.intel.coordination.countries.get_mut(country.index()) {
        *settings = Default::default();
    }
    for row in &mut w.intel.coordination.appointments {
        if row.leader == country || row.country == Some(country.raw()) {
            row.country = None;
        }
    }
}

/// A dynamic tag is a new identity when reused, unlike a faction rejoin.
pub fn forget_intelligence_coordination_country(w: &mut World, country: CountryId) {
    clear_intelligence_coordination_country(w, country);
    w.intel.coordination.appointments.retain(|r| r.leader != country);
}

pub fn migrate_intelligence_coordination(w: &mut World, old: u16, successor: u16) {
    for settings in &mut w.intel.coordination.countries {
        if settings.shared_with == Some(old) {
            settings.shared_with = Some(successor);
        }
    }
    // Preserve cooldown across faction leadership changes. Membership gating
    // immediately suspends invalid offices; reconciliation drops only the occupant.
    let old_row = w.intel.coordination.appointments.iter().find(|r| r.leader == old).cloned();
    w.intel.coordination.appointments.retain(|r| r.leader != old);
    if let Some(mut row) = old_row {
        row.leader = successor;
        if let Some(current) = w.intel.coordination.appointments.iter_mut().find(|r| r.leader == successor) {
            current.next_change_day = current.next_change_day.max(row.next_change_day);
        } else {
            w.intel.coordination.appointments.push(row);
        }
        w.intel.coordination.appointments.sort_by_key(|r| r.leader);
    }
}

pub fn intelligence_coordination_valid(world: &World) -> bool {
    let state = &world.intel.coordination;
    state.countries.len() == world.st.n_countries
        && state.countries.iter().all(|r| {
            r.share_plans == r.shared_with.is_some()
                && r.shared_with.is_none_or(|c| (c as usize) < world.st.n_countries)
                && r.emblem.as_ref().is_none_or(|e| world.st.intel_data.agencies.iter().any(|d| &d.picture == e && !e.is_empty()))
        })
        && !state.appointments.windows(2).any(|w| w.first().zip(w.get(1)).is_some_and(|(a, b)| a.leader >= b.leader))
        && state.appointments.iter().all(|r| {
            (r.leader as usize) < world.st.n_countries
                && r.country.is_none_or(|c| (c as usize) < world.st.n_countries)
                && r.changed_day <= world.day
                && r.next_change_day >= r.changed_day
        })
}

pub fn state_intelligence_coordination(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.item(&mut w.intel.coordination);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "intelligence office, agency emblem and shared plans");
    if !b.is_err() && !intelligence_coordination_valid(w) {
        b.fail("invalid intelligence coordination state");
    }
}
