//! Giving unit medals to divisions (engine rule).

use crate::{CommandError, LandHost};
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
use aoww_world::World;
use std::collections::HashSet;

pub const MEDALS_PER_DIVISION: usize = 3;

pub fn unit_medal_cost(w: &World, owner: CountryId, medal: usize) -> i32 {
    let base = w.st.unit_medals.medals.get(medal).map_or(0, |m| m.cost);
    let factor = w.countries.country_mods.get(owner.index()).map_or(0.0, |m| f64::from(m.grant_medal_cost_factor));
    aoww_types::cast::f64_to_i32((f64::from(base) * 100.0 * (1.0 + factor).max(0.0)).round())
}

pub fn unit_medal_available(w: &World, owner: CountryId, medal: usize) -> bool {
    let Some(m) = w.st.unit_medals.medals.get(medal) else { return false };
    m.tags.is_empty() || w.st.tags.get(owner.index()).is_some_and(|t| m.tags.contains(t))
}

fn division_medal_count(w: &World, division: u32) -> usize {
    w.people.unit_medals_awarded.iter().filter(|&&(d, _)| d == division).count()
}

fn insert_unit_medal(w: &mut World, division: u32, medal: u8) {
    if let Err(i) = w.people.unit_medals_awarded.binary_search(&(division, medal)) {
        w.people.unit_medals_awarded.insert(i, (division, medal));
    }
}

pub fn award_unit_medal(w: &mut World, host: &dyn LandHost, owner: CountryId, division: u32, medal: usize) -> Result<(), CommandError> {
    let c = owner.index();
    let Some(d) = w.divisions.iter().find(|d| d.id == division && d.owner == owner && d.strength > 0) else {
        return Err(CommandError::not_found("division of the country"));
    };
    let army = d.army;
    if medal >= w.st.unit_medals.medals.len() || !unit_medal_available(w, owner, medal) {
        return Err(CommandError::invalid("medal is not available to this country"));
    }
    if w.people.unit_medals_awarded.contains(&(division, aoww_types::cast::to_u8(medal))) {
        return Err(CommandError::invalid("the division already has this medal"));
    }
    if division_medal_count(w, division) >= MEDALS_PER_DIVISION {
        return Err(CommandError::invalid("the division wears as many medals as it can"));
    }
    let cost = unit_medal_cost(w, owner, medal);
    let Some(&cp) = w.experience.command_power.get(c) else {
        return Err(CommandError::invalid("country command power unavailable"));
    };
    if cp < cost {
        return Err(CommandError::insufficient("command power"));
    }
    w.experience.spend_command_power(c, cost);
    insert_unit_medal(w, division, aoww_types::cast::to_u8(medal));
    let xp = w.st.unit_medals.medals.get(medal).map_or(0, |m| m.officer_xp);
    if xp > 0
        && let Some(general) = w.army_command.armies.iter().find(|a| a.id == u32::from(army) && a.owner == owner).and_then(|a| a.general)
    {
        host.grant_leader_xp(w, general, owner, xp);
    }
    Ok(())
}

pub fn tick_unit_medals(w: &mut World, engaged: &HashSet<u32>) {
    if w.st.unit_medals.medals.is_empty() {
        return;
    }
    let alive: HashSet<u32> = w.divisions.iter().filter(|d| d.strength > 0).map(|d| d.id).collect();
    w.people.unit_medals_awarded.retain(|&(d, _)| alive.contains(&d));
    let mut grants: Vec<(u32, u8)> = Vec::new();
    for d in w.divisions.iter().filter(|d| d.strength > 0 && engaged.contains(&d.loc)) {
        let chance = f64::from(w.countries.country_mods.get(d.owner.index()).map_or(0.0, |m| m.automatic_grant_medal_chance));
        if chance <= 0.0 || division_medal_count(w, d.id) >= MEDALS_PER_DIVISION {
            continue;
        }
        if rng::unit(Stream::UnitMedals, &[u64::from(w.day), u64::from(d.id)]) >= chance {
            continue;
        }
        let held: Vec<u8> = w.people.unit_medals_awarded.iter().filter(|&&(id, _)| id == d.id).map(|&(_, m)| m).collect();
        if let Some(m) = (0..w.st.unit_medals.medals.len())
            .find(|&m| unit_medal_available(w, d.owner, m) && u8::try_from(m).ok().is_some_and(|m_u8| !held.contains(&m_u8)))
        {
            grants.push((d.id, aoww_types::cast::to_u8(m)));
        }
    }
    for (division, medal) in grants {
        insert_unit_medal(w, division, medal);
    }
}
