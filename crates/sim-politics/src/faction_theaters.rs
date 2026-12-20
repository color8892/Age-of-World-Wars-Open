//! Explicit faction doctrine sharing and real appointed theater commanders.
use super::{BTreeMap, BTreeSet, Bin, CommandError, PoliticsHost, World, leader_extra};
use crate::world_view::split_forces;
use aoww_types::CountryId;

pub use aoww_world::state::faction_theaters::{FactionDoctrineSharing, FactionTheater};

pub fn set_faction_doctrine_sharing(w: &mut World, owner: CountryId, folder: &str, enabled: bool) -> Result<(), CommandError> {
    faction_theater_leader_check(w, owner)?;
    if !w.st.doctrine_data.nodes.values().any(|n| n.folder == folder) {
        return Err(CommandError::Forbidden("actual doctrine folder required".into()));
    }
    if let Some(row) = w.diplomacy.factions.doctrine_sharing.iter_mut().find(|r| r.leader == owner && r.folder == folder) {
        row.enabled = enabled;
        return Ok(());
    }
    if !enabled {
        return Ok(());
    }
    let cost = w.st.defines.faction_theaters.sharing_cost;
    let Some(init) = w.diplomacy.factions.initiative.get_mut(owner.index()) else {
        return Err(CommandError::Forbidden("insufficient faction initiative to unlock this doctrine folder".into()));
    };
    if *init < cost {
        return Err(CommandError::Forbidden("insufficient faction initiative to unlock this doctrine folder".into()));
    }
    *init -= cost;
    w.diplomacy.factions.doctrine_sharing.push(FactionDoctrineSharing { leader: owner.raw(), folder: folder.into(), enabled });
    w.diplomacy.factions.doctrine_sharing.sort_by(|a, b| (a.leader, &a.folder).cmp(&(b.leader, &b.folder)));
    Ok(())
}

pub fn faction_doctrine_sharing_enabled(w: &World, owner: CountryId, folder: &str) -> bool {
    w.alive.get(owner.index()) == Some(&true)
        && w.diplomacy.factions.leader.get(owner.index()).copied().flatten().is_some_and(|leader| {
            w.alive.get(leader as usize) == Some(&true)
                && w.diplomacy.factions.leader.get(leader as usize) == Some(&Some(leader))
                && w.diplomacy.factions.doctrine_sharing.iter().any(|r| r.leader == leader && r.folder == folder && r.enabled)
        })
}

pub fn set_faction_theater(
    w: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    theater: u32,
    commander: u32,
    members: &[u16],
    regions: &[u16],
) -> Result<(), CommandError> {
    let mut members = members.to_vec();
    members.sort_unstable();
    members.dedup();
    let mut regions = regions.to_vec();
    regions.sort_unstable();
    regions.dedup();
    faction_theater_assignment_check(w, host, owner, commander, &members, &regions)?;
    if w.diplomacy.factions.theaters.iter().any(|r| r.id != theater && r.commander == commander) {
        return Err(CommandError::Forbidden("commander already appointed to a faction theater".into()));
    }
    let old = if theater == 0 {
        None
    } else {
        Some(
            w.diplomacy
                .factions
                .theaters
                .iter()
                .position(|r| r.id == theater && r.leader == owner)
                .ok_or_else(|| CommandError::Invalid("owned faction theater missing".into()))?,
        )
    };
    let cost = match old {
        None => w.st.defines.faction_theaters.unlock_cost,
        Some(i)
            if w.diplomacy
                .factions
                .theaters
                .get(i)
                .is_some_and(|t| t.commander != commander && host.character_country(w, t.commander) != owner) =>
        {
            w.st.defines.faction_theaters.replace_cost
        }
        _ => 0.0,
    };
    if w.diplomacy.factions.initiative.get(owner.index()).is_none_or(|&v| v < cost) {
        return Err(CommandError::Forbidden("insufficient faction initiative for theater appointment".into()));
    }
    let id = if old.is_none() {
        w.army_command.next_faction_theater_id.checked_add(1).ok_or(CommandError::Invalid("faction theater IDs exhausted".into()))?;
        w.army_command.next_faction_theater_id
    } else {
        theater
    };
    if let Some(init) = w.diplomacy.factions.initiative.get_mut(owner.index()) {
        *init -= cost;
    }
    let row = FactionTheater { id, leader: owner.raw(), commander, members, regions };
    if let Some(slot) = old.and_then(|i| w.diplomacy.factions.theaters.get_mut(i)) {
        *slot = row;
    } else {
        w.diplomacy.factions.theaters.push(row);
        split_forces(w).0.army_command.next_faction_theater_id += 1;
    }
    w.diplomacy.factions.theaters.sort_by_key(|r| r.id);
    Ok(())
}

pub fn remove_faction_theater(w: &mut World, owner: CountryId, theater: u32) -> Result<(), CommandError> {
    faction_theater_leader_check(w, owner)?;
    let i = w
        .diplomacy
        .factions
        .theaters
        .iter()
        .position(|r| r.id == theater && r.leader == owner)
        .ok_or_else(|| CommandError::Invalid("owned faction theater missing".into()))?;
    w.diplomacy.factions.theaters.remove(i);
    Ok(())
}

pub fn faction_theater_rows(w: &World, leader: u16) -> Vec<FactionTheater> {
    w.diplomacy.factions.theaters.iter().filter(|r| r.leader == leader).cloned().collect()
}

pub fn faction_theater_commander_choices(w: &World, host: &dyn PoliticsHost, owner: CountryId) -> Vec<(u32, String)> {
    if faction_theater_leader_check(w, owner).is_err() {
        return Vec::new();
    }
    w.people
        .character_data
        .characters
        .iter()
        .enumerate()
        .filter(|(id, ch)| {
            let country = host.character_country(w, aoww_types::cast::to_u32(*id));
            let role = ch.leader.as_ref().filter(|r| r.is_field_marshal()).or(ch.navy_leader.as_ref());
            w.alive.get(country as usize) == Some(&true)
                && w.diplomacy.factions.leader.get(country as usize) == Some(&Some(owner.raw()))
                && aoww_world::inspection::captured_army_leader(w, aoww_types::cast::to_u32(*id)).is_none()
                && role.is_some_and(|r| r.visible.as_ref().is_none_or(|s| host.script_trigger(w, s, CountryId(country)) == Some(true)))
        })
        .map(|(id, ch)| (aoww_types::cast::to_u32(id), ch.name.clone()))
        .collect()
}

pub fn faction_initiative_balance(w: &World, owner: CountryId) -> Option<f64> {
    w.diplomacy
        .factions
        .leader
        .get(owner.index())
        .copied()
        .flatten()
        .and_then(|leader| w.diplomacy.factions.initiative.get(leader as usize).copied())
}

pub fn add_faction_initiative(w: &mut World, owner: CountryId, amount: f64) -> Result<(), String> {
    let leader = w.diplomacy.factions.leader.get(owner.index()).copied().flatten().ok_or("country has no faction")?;
    let total = w.diplomacy.factions.initiative.iter().sum::<f64>();
    let value = w.diplomacy.factions.initiative.get_mut(leader as usize).ok_or("faction initiative owner missing")?;
    if !amount.is_finite() || !(total + amount).is_finite() || !(*value + amount).is_finite() || *value + amount < 0.0 {
        return Err("invalid faction initiative change".into());
    }
    *value += amount;
    Ok(())
}

pub fn faction_theater_commanders(w: &World, host: &dyn PoliticsHost, faction: u16) -> Vec<u32> {
    w.diplomacy
        .factions
        .theaters
        .iter()
        .filter(|r| {
            r.leader == faction
                && faction_theater_assignment_check(w, host, CountryId(r.leader), r.commander, &r.members, &r.regions).is_ok()
        })
        .map(|r| r.commander)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Actual strategic region, faction membership and one valid appointment.
/// No appointment contributes zero; overlapping appointments remain unresolved.
pub fn faction_theater_unit_mastery_recipient(w: &World, host: &dyn PoliticsHost, owner: CountryId, province: u32) -> Option<(u16, f64)> {
    if w.alive.get(owner.index()) != Some(&true) {
        return None;
    }
    let zone = *w.st.prov_air_zone.get(province as usize)?;
    let Some(&region) = w.st.region_ids.get(zone as usize) else {
        return Some((owner.raw(), 0.0));
    };
    let Some(faction) = w.diplomacy.factions.leader.get(owner.index()).copied().flatten() else {
        return Some((owner.raw(), 0.0));
    };
    let mut matching = w.diplomacy.factions.theaters.iter().filter(|r| {
        r.leader == faction
            && r.members.binary_search(&owner.raw()).is_ok()
            && r.regions.binary_search(&region).is_ok()
            && faction_theater_assignment_check(w, host, CountryId(r.leader), r.commander, &r.members, &r.regions).is_ok()
    });
    let Some(row) = matching.next() else {
        return Some((owner.raw(), 0.0));
    };
    if matching.next().is_some() {
        return None;
    }
    let (_, [attack, defense, _, _]) = faction_theater_commander_values(w, host, row.commander)?;
    let skill = u32::from(attack) + u32::from(defense);
    let fraction = skill as f64 * w.st.defines.mastery_hq_per_skill;
    (fraction.is_finite() && fraction >= 0.0).then_some((host.character_country(w, row.commander), fraction))
}

#[cfg(any(test, feature = "test-support"))]
pub fn faction_theater_unit_mastery_bonus(w: &World, host: &dyn PoliticsHost, owner: CountryId, province: u32) -> Option<f64> {
    faction_theater_unit_mastery_recipient(w, host, owner, province).map(|(_, fraction)| fraction)
}

/// Keep actual offices separate: the historical field-marshal preference
/// remains; an admiral consumes only its independently saved navy deltas.
fn faction_theater_commander_values(w: &World, host: &dyn PoliticsHost, commander: u32) -> Option<(u8, [u8; 4])> {
    let character = w.people.character_data.characters.get(commander as usize)?;
    if let Some(role) = character.leader.as_ref().filter(|l| l.is_field_marshal()) {
        let extra = leader_extra(&w.people.leader_progress, commander);
        let skill = role.skill.saturating_add(w.people.leader_progress.iter().find(|p| p.character == commander).map_or(0, |p| p.ups));
        Some((
            skill,
            [
                role.attack_skill.saturating_add(extra[0]),
                role.defense_skill.saturating_add(extra[1]),
                role.planning_skill.saturating_add(extra[2]),
                role.logistics_skill.saturating_add(extra[3]),
            ],
        ))
    } else {
        Some((host.navy_leader_level(w, commander)?, host.navy_leader_stats(w, commander)?))
    }
}

fn faction_theater_leader_check(w: &World, owner: CountryId) -> Result<(), CommandError> {
    if w.alive.get(owner.index()) != Some(&true) || w.diplomacy.factions.leader.get(owner.index()) != Some(&Some(owner.raw())) {
        return Err(CommandError::Forbidden("current living faction leader required".into()));
    }
    if !w.st.installed_dlcs.contains("Thunder at Our Gates") {
        return Err(CommandError::Forbidden("faction theaters and sharing are not enabled in this data set".into()));
    }
    Ok(())
}

fn faction_theater_assignment_check(
    w: &World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    commander: u32,
    members: &[u16],
    regions: &[u16],
) -> Result<(), CommandError> {
    faction_theater_leader_check(w, owner)?;
    let country = host.character_country(w, commander);
    let character = w
        .people
        .character_data
        .characters
        .get(commander as usize)
        .ok_or(CommandError::Invalid("actual theater character missing".into()))?;
    let leader = character
        .leader
        .as_ref()
        .filter(|l| l.is_field_marshal())
        .or(character.navy_leader.as_ref())
        .ok_or(CommandError::Invalid("actual field marshal or admiral office missing".into()))?;
    if w.alive.get(country as usize) != Some(&true)
        || aoww_world::inspection::captured_army_leader(w, commander).is_some()
        || w.diplomacy.factions.leader.get(country as usize) != Some(&Some(owner.raw()))
    {
        return Err(CommandError::Forbidden("living recruited faction field marshal or admiral required".into()));
    }
    if leader.visible.as_ref().is_some_and(|s| host.script_trigger(w, s, CountryId(country)) != Some(true)) {
        return Err(CommandError::Invalid("theater commander visibility condition unmet or unresolved".into()));
    }
    let rules = &w.st.defines.faction_theaters;
    let skill = faction_theater_commander_values(w, host, commander)
        .ok_or(CommandError::Invalid("actual commander skill missing".into()))?
        .0 as u32;
    if members.is_empty()
        || regions.is_empty()
        || members.len() as u64 > rules.country_base as u64 + rules.country_skill as u64 * skill as u64
        || regions.len() as u64 > rules.region_base as u64 + rules.region_skill as u64 * skill as u64
    {
        return Err(CommandError::Forbidden("theater membership or region limit exceeded".into()));
    }
    if members
        .iter()
        .any(|&c| w.alive.get(c as usize) != Some(&true) || w.diplomacy.factions.leader.get(c as usize) != Some(&Some(owner.raw())))
        || regions.iter().any(|r| !w.st.region_ids.contains(r))
    {
        return Err(CommandError::Forbidden("theater requires current faction members and actual strategic region IDs".into()));
    }
    Ok(())
}

pub fn migrate_faction_theaters(w: &mut World, old: u16, successor: u16) {
    if old == successor {
        return;
    }
    let mut policies = BTreeMap::new();
    for row in &w.diplomacy.factions.doctrine_sharing {
        let leader = if row.leader == old { successor } else { row.leader };
        policies.entry((leader, row.folder.clone())).and_modify(|enabled: &mut bool| *enabled |= row.enabled).or_insert(row.enabled);
    }
    w.diplomacy.factions.doctrine_sharing =
        policies.into_iter().map(|((leader, folder), enabled)| FactionDoctrineSharing { leader, folder, enabled }).collect();
    for row in &mut w.diplomacy.factions.theaters {
        if row.leader == old {
            row.leader = successor;
        }
    }
    // The nonnegative aggregate is finite by add/state validation.
    let old_init = w.diplomacy.factions.initiative.get(old as usize).copied().unwrap_or(0.0);
    if let Some(succ_init) = w.diplomacy.factions.initiative.get_mut(successor as usize) {
        *succ_init += old_init;
    }
    if let Some(slot) = w.diplomacy.factions.initiative.get_mut(old as usize) {
        *slot = 0.0;
    }
}

pub fn reconcile_faction_theaters(w: &mut World, host: &dyn PoliticsHost) {
    w.diplomacy.factions.doctrine_sharing.retain(|r| {
        w.alive.get(r.leader as usize) == Some(&true) && w.diplomacy.factions.leader.get(r.leader as usize) == Some(&Some(r.leader))
    });
    for row in &mut w.diplomacy.factions.theaters {
        row.members
            .retain(|&c| w.alive.get(c as usize) == Some(&true) && w.diplomacy.factions.leader.get(c as usize) == Some(&Some(row.leader)));
    }
    let valid = w
        .diplomacy
        .factions
        .theaters
        .iter()
        .filter(|row| {
            let country = host.character_country(w, row.commander);
            w.alive.get(row.leader as usize) == Some(&true)
                && w.diplomacy.factions.leader.get(row.leader as usize) == Some(&Some(row.leader))
                && !row.members.is_empty()
                && w.diplomacy.factions.leader.get(country as usize) == Some(&Some(row.leader))
                && w.people
                    .character_data
                    .characters
                    .get(row.commander as usize)
                    .is_some_and(|c| c.leader.as_ref().is_some_and(|l| l.is_field_marshal()) || c.navy_leader.is_some())
        })
        .map(|r| r.id)
        .collect::<BTreeSet<_>>();
    w.diplomacy.factions.theaters.retain(|r| valid.contains(&r.id));
}

pub fn clear_faction_theaters_country(w: &mut World, host: &dyn PoliticsHost, c: u16) {
    w.diplomacy.factions.doctrine_sharing.retain(|r| r.leader != c);
    let commanders: BTreeSet<_> =
        w.diplomacy.factions.theaters.iter().filter(|r| host.character_country(w, r.commander) == c).map(|r| r.commander).collect();
    w.diplomacy.factions.theaters.retain(|r| r.leader != c && !commanders.contains(&r.commander));
    for r in &mut w.diplomacy.factions.theaters {
        r.members.retain(|&member| member != c);
    }
    w.diplomacy.factions.theaters.retain(|r| !r.members.is_empty());
    if let Some(v) = w.diplomacy.factions.initiative.get_mut(c as usize) {
        *v = 0.0;
    }
}

fn faction_theater_record_valid(world: &World, host: &dyn PoliticsHost, r: &FactionTheater, capacity: bool) -> bool {
    let Some(character) = world.people.character_data.characters.get(r.commander as usize) else {
        return false;
    };
    if !character.leader.as_ref().is_some_and(|l| l.is_field_marshal()) && character.navy_leader.is_none() {
        return false;
    }
    let Some((skill, _)) = faction_theater_commander_values(world, host, r.commander) else {
        return false;
    };
    let skill = skill as u64;
    let rules = &world.st.defines.faction_theaters;
    r.id > 0
        && r.id < world.army_command.next_faction_theater_id
        && (r.leader as usize) < world.st.n_countries
        && !r.members.is_empty()
        && !r.regions.is_empty()
        && (!capacity
            || (r.members.len() as u64 <= rules.country_base as u64 + rules.country_skill as u64 * skill
                && r.regions.len() as u64 <= rules.region_base as u64 + rules.region_skill as u64 * skill))
        && r.members.windows(2).all(|w| matches!(w, [a, b] if a < b))
        && r.members.iter().all(|&c| (c as usize) < world.st.n_countries)
        && r.regions.windows(2).all(|w| matches!(w, [a, b] if a < b))
        && r.regions.iter().all(|id| world.st.region_ids.contains(id))
}

pub fn faction_theaters_valid(w: &World, host: &dyn PoliticsHost) -> bool {
    faction_theaters_valid_with_capacity(w, host, true)
}

fn faction_theaters_valid_with_capacity(world: &World, host: &dyn PoliticsHost, capacity: bool) -> bool {
    world.diplomacy.factions.initiative.len() == world.st.n_countries
        && world.diplomacy.factions.initiative.iter().all(|v| v.is_finite() && *v >= 0.0)
        && world.diplomacy.factions.initiative.iter().sum::<f64>().is_finite()
        && world.army_command.next_faction_theater_id > 0
        && world
            .diplomacy
            .factions
            .doctrine_sharing
            .windows(2)
            .all(|w| matches!(w, [a, b] if (a.leader, &a.folder) < (b.leader, &b.folder)))
        && world
            .diplomacy
            .factions
            .doctrine_sharing
            .iter()
            .all(|r| (r.leader as usize) < world.st.n_countries && world.st.doctrine_data.nodes.values().any(|n| n.folder == r.folder))
        && world.diplomacy.factions.theaters.windows(2).all(|w| matches!(w, [a, b] if a.id < b.id))
        && world.diplomacy.factions.theaters.iter().all(|r| faction_theater_record_valid(world, host, r, capacity))
        && world.diplomacy.factions.theaters.iter().map(|r| r.commander).collect::<BTreeSet<_>>().len()
            == world.diplomacy.factions.theaters.len()
}

pub fn state_faction_theaters(w: &mut World, host: &dyn PoliticsHost, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec(&mut w.diplomacy.factions.doctrine_sharing);
    b.vec(&mut w.diplomacy.factions.theaters);
    b.item(&mut split_forces(w).0.army_command.next_faction_theater_id);
    b.vec(&mut w.diplomacy.factions.initiative);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "faction theater appointments and doctrine sharing");
    // Navy skill deltas are appended later in the complete stream.
    // Structure is checked here; capacities are checked after all roles load.
    if !b.is_err() && !faction_theaters_valid_with_capacity(w, host, b.writing()) {
        b.fail("invalid faction theater or doctrine sharing state");
    }
}
