use super::{
    BTreeMap, BTreeSet, DlcSet, NavalEquipmentSnapshot, NavalHistoricalDesign, NavalNameReservation, ResolvedDesign, World,
    naval_format_ship_name, naval_name_format_number,
};
use crate::naval_construction::designs::player_naval_design;
use crate::naval_construction::work_orders::{naval_design_class, resolve_naval_work_design};
use crate::{NavalAirHost, NavalCommandError};
use aoww_navy::naval_ship_catalog::ShipNameGroup;
use aoww_types::CountryId;
use aoww_world::{Bin, date_of};

pub fn active_naval_name_group<'a>(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    design: &ResolvedDesign,
    theme: &'a ShipNameGroup,
) -> Option<&'a ShipNameGroup> {
    let mut matches =
        std::iter::once(theme).chain(theme.alternatives.iter()).filter(|group| naval_name_group_matches(w, host, owner, design, group));
    let chosen = matches.next()?;
    if matches.next().is_some() { None } else { Some(chosen) }
}

pub fn preview_naval_ship_name(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    hull: &str,
    variant: Option<&str>,
) -> Result<String, String> {
    let design = resolve_naval_work_design(w, host, owner, hull, variant).map_err(|e| e.to_string())?;
    automatic_naval_name(w, host, owner, &design).map(|reservation| reservation.name).map_err(|error| error.to_string())
}

pub fn frozen_naval_design_snapshot(
    w: &World,
    _host: &dyn NavalAirHost,
    source: u16,
    hull: &str,
    variant: Option<&str>,
) -> Result<(ResolvedDesign, NavalEquipmentSnapshot), String> {
    let tag = w.st.tags.get(source as usize).ok_or("unknown naval design source")?;
    let design = crate::naval_construction::designs::resolve_naval_reference(w, tag, hull, variant).map_err(|e| e.to_string())?;
    let snapshot = variant
        .and_then(|name| {
            player_naval_design(w, CountryId(source), hull, name)
                .map(|d| &d.snapshot)
                .or_else(|| historical_naval_design(w, source, hull, name).map(|d| &d.snapshot))
        })
        .cloned()
        .unwrap_or_default();
    Ok((design, snapshot))
}

pub fn state_naval_names(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.naval.name_reservations);
    if b.is_err() {
        return;
    }
    let mut identities = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut linked_ordinals = BTreeSet::new();
    for record in &w.naval.name_reservations {
        if record.owner as usize >= w.st.n_countries
            || record.number == 0
            || record.name.trim().is_empty()
            || !w.st.naval_catalog.name_groups.contains_key(&record.group)
            || !identities.insert((record.owner, &record.group, record.number))
            || !names.insert((record.owner, &record.name))
        {
            b.fail("invalid automatic naval name reservation");
            return;
        }
        let linked = naval_linked_name_groups(w, &record.group);
        let component = linked.first().cloned().unwrap_or_default();
        if !linked_ordinals.insert((record.owner, component, record.number)) {
            b.fail("duplicate linked naval name ordinal");
            return;
        }
    }
    if w.naval.name_reservations.windows(2).any(|p| matches!(p, [a, b] if (a.owner, &a.group, a.number) >= (b.owner, &b.group, b.number))) {
        b.fail("unordered automatic naval name reservations");
    }
}

pub fn naval_name_group_matches(
    w: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    design: &ResolvedDesign,
    group: &ShipNameGroup,
) -> bool {
    let Some(tag) = w.st.tags.get(owner.index()) else {
        return false;
    };
    let archetype = w.st.naval_catalog.archetype_of(&design.hull);
    let class = naval_design_class(w, design);
    (group.countries.is_empty() || group.countries.contains(tag))
        && (group.ship_types.is_empty()
            || group.ship_types.iter().any(|kind| kind == &design.hull || kind == &class || Some(kind.as_str()) == archetype))
        && group.can_use.as_ref().is_none_or(|trigger| host.script_trigger(w, trigger, owner) == Some(true))
}

pub(super) fn naval_linked_name_groups(w: &World, id: &str) -> BTreeSet<String> {
    let mut linked = BTreeSet::from([id.to_owned()]);
    loop {
        let previous = linked.len();
        for (key, theme) in &w.st.naval_catalog.name_groups {
            for group in std::iter::once(theme).chain(theme.alternatives.iter()) {
                if linked.contains(key) || group.linked.iter().any(|other| linked.contains(other)) {
                    linked.insert(key.clone());
                    linked.extend(group.linked.iter().cloned());
                }
            }
        }
        if linked.len() == previous {
            return linked;
        }
    }
}

pub fn automatic_naval_name(
    world: &World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    design: &ResolvedDesign,
) -> Result<NavalNameReservation, NavalCommandError> {
    let groups = &world.st.naval_catalog.name_groups;
    let id = if let Some(id) = design.name_group.as_deref() {
        let group = groups.get(id).ok_or_else(|| NavalCommandError::invalid("unknown naval name group"))?;
        if active_naval_name_group(world, host, owner, design, group).is_none() {
            return Err(NavalCommandError::forbidden("naval name group unavailable or ambiguous for this owner or hull"));
        }
        id
    } else {
        groups
            .iter()
            .find(|(_, group)| active_naval_name_group(world, host, owner, design, group).is_some())
            .map(|(key, _)| key.as_str())
            .ok_or_else(|| NavalCommandError::forbidden("no available naval name group; provide a ship name"))?
    };
    let group = active_naval_name_group(world, host, owner, design, &groups[id])
        .ok_or_else(|| NavalCommandError::forbidden("naval name group unavailable or ambiguous"))?;
    let linked = naval_linked_name_groups(world, id);
    let mut used: BTreeSet<String> = world.naval.runtime.ships().filter(|ship| ship.owner == owner).map(|ship| ship.name.clone()).collect();
    used.extend(world.naval.work.iter().filter(|w| w.owner == owner).map(|w| w.name.clone()));
    used.extend(world.naval.name_reservations.iter().filter(|r| r.owner == owner).map(|r| r.name.clone()));
    let mut occupied: BTreeSet<u32> =
        world.naval.name_reservations.iter().filter(|r| r.owner == owner && linked.contains(&r.group)).map(|r| r.number).collect();
    for key in &linked {
        let Some(theme) = groups.get(key) else {
            continue;
        };
        for peer in std::iter::once(theme).chain(theme.alternatives.iter()) {
            for (&number, choices) in &peer.ordered {
                if choices.iter().any(|name| naval_format_ship_name(&peer.prefix, name, number).is_ok_and(|name| used.contains(&name))) {
                    occupied.insert(number);
                }
            }
            for (i, name) in peer.unique.iter().enumerate() {
                let number = u32::try_from(i)
                    .ok()
                    .and_then(|n| n.checked_add(1))
                    .ok_or_else(|| NavalCommandError::forbidden("naval name sequence overflow"))?;
                if naval_format_ship_name(&peer.prefix, name, number).is_ok_and(|name| used.contains(&name)) {
                    occupied.insert(number);
                }
            }
            for name in &used {
                if let Some(number) = naval_name_format_number(&peer.prefix, &peer.fallback, name) {
                    occupied.insert(number);
                }
            }
        }
    }
    // Every skipped ordinal is backed by an occupied ordinal or a used
    // name. The finite bound also refuses non-unique malformed fallbacks.
    let bound =
        occupied.len().saturating_add(used.len()).saturating_add(group.unique.len()).saturating_add(group.ordered.len()).saturating_add(1);
    for raw in 1..=bound {
        let number = u32::try_from(raw).map_err(|_| "naval name sequence overflow").map_err(NavalCommandError::invalid)?;
        if occupied.contains(&number) {
            continue;
        }
        let choices: Vec<&str> = if let Some(names) = group.ordered.get(&number) {
            names.iter().map(String::as_str).collect()
        } else if let Some(name) = group.unique.get(number as usize - 1) {
            vec![name.as_str()]
        } else {
            vec![group.fallback.as_str()]
        };
        for choice in choices {
            if choice.is_empty() {
                continue;
            }
            let name = naval_format_ship_name(&group.prefix, choice, number).map_err(NavalCommandError::invalid)?;
            if !used.contains(&name) {
                return Ok(NavalNameReservation { owner: owner.raw(), group: id.into(), number, name });
            }
        }
    }
    Err(NavalCommandError::forbidden("naval name group has no unused name or numbered fallback"))
}

pub fn state_naval_history(w: &mut World, b: &mut Bin) {
    b.item(&mut w.naval.history_start_day);
    b.vec_len(&mut w.naval.historical_designs, w.st.n_countries);
    if b.is_err() {
        return;
    }
    if w.naval.history_start_day.is_some_and(|day| day > w.day)
        || w.naval.history_start_day.is_none() && w.naval.historical_designs.iter().any(|v| !v.is_empty())
    {
        b.fail("invalid historical naval start day");
        return;
    }
    for designs in &w.naval.historical_designs {
        let mut versions = BTreeMap::new();
        if designs.windows(2).any(|pair| matches!(pair, [a, b] if a.execution_index >= b.execution_index)) {
            b.fail("unordered naval history execution");
            return;
        }
        for record in designs {
            let previous = versions.insert(&record.hull, record.version).unwrap_or(0);
            if record.version == 0
                || record.execution_index == 0
                || record.version <= previous
                || record.pending && record.snapshot.has_equipment_bonus()
                || record.snapshot.design_org.is_some_and(|org| org as usize >= w.st.mio.organizations.len())
                || w.st.naval_catalog.compose_design(&record.hull, &record.modules, &record.upgrades, false).is_err()
            {
                b.fail("invalid frozen historical naval design");
                return;
            }
        }
    }
    if w.naval
        .historical_designs
        .iter()
        .zip(&w.naval.designs)
        .any(|(history, player)| player.iter().any(|p| history.iter().any(|d| p.hull == d.hull && p.name == d.name)))
    {
        b.fail("player and historical naval identities collide");
    }
}

pub fn initialize_naval_history(w: &mut World, host: &dyn NavalAirHost) {
    if w.st.naval_catalog.histories.is_empty() {
        return;
    }
    w.naval.history_start_day = Some(w.day);
    w.naval.historical_designs = vec![Vec::new(); w.st.n_countries];
    let dlc = DlcSet(w.st.installed_dlcs.iter().cloned().collect());
    for c in 0..w.st.n_countries {
        let Some(tag) = w.st.tags.get(c).cloned() else {
            continue;
        };
        for historical in w.st.naval_catalog.historical_variants(&tag, &dlc, date_of(w.day)) {
            let Ok(design) = w.st.naval_catalog.compose_design(&historical.hull, &historical.modules, &historical.upgrades, false) else {
                host.diag(&format!("{tag} naval history {}: invalid known fit", historical.name));
                continue;
            };
            let pending = !historical.allow_without_tech
                && !historical_naval_type_unlocked(w, host, CountryId(aoww_types::cast::to_u16(c)), &historical.hull);
            let snapshot = if pending {
                NavalEquipmentSnapshot::default()
            } else {
                historical_naval_mio_snapshot(
                    w,
                    host,
                    CountryId(aoww_types::cast::to_u16(c)),
                    &historical.name,
                    historical.design_team.as_deref(),
                    &design,
                )
            };
            if let Some(slot) = w.naval.historical_designs.get_mut(c) {
                slot.push(NavalHistoricalDesign {
                    version: historical.version,
                    execution_index: historical.execution_index,
                    hull: historical.hull,
                    name: historical.name,
                    name_group: historical.name_group,
                    modules: design.modules,
                    upgrades: design.upgrades,
                    obsolete: historical.obsolete,
                    retired: false,
                    design_team: historical.design_team,
                    snapshot,
                    pending,
                });
            }
        }
    }
}

pub fn historical_naval_type_unlocked(w: &World, host: &dyn NavalAirHost, owner: CountryId, hull: &str) -> bool {
    host.design_type_unlocked(w, owner, hull)
        || w.st.equipment.is_empty() && !w.st.tech.techs.iter().any(|t| t.enables.iter().any(|e| e == hull))
}

pub fn historical_naval_mio_snapshot(
    w: &mut World,
    host: &dyn NavalAirHost,
    owner: CountryId,
    name: &str,
    token: Option<&str>,
    design: &ResolvedDesign,
) -> NavalEquipmentSnapshot {
    let mut snapshot = NavalEquipmentSnapshot::default();
    if let Some(token) = token {
        if let Some(m) = host.resolve_history_mio(w, owner, token) {
            if host.mio_country(w, m) == owner {
                snapshot.design_org = w.production.mio.mios.get(m as usize).map(|mio| mio.org);
                snapshot.equipment_bonus = host.mio_model_equipment_bonus(
                    w,
                    m,
                    &design.hull,
                    &crate::naval_construction::work_orders::naval_mio_categories(w, design),
                );
            } else {
                let tag = w.st.tags.get(owner.index()).map_or("", String::as_str);
                host.diag(&format!("{tag} naval history {name}: foreign design team {token}"));
            }
        } else {
            let tag = w.st.tags.get(owner.index()).map_or("", String::as_str);
            host.diag(&format!("{tag} naval history {name}: unavailable design team {token}"));
        }
    }
    snapshot.rewards = host.equipment_reward_snapshot(
        w,
        owner,
        &design.hull,
        &crate::naval_construction::work_orders::naval_mio_categories(w, design),
        None,
        false,
    );
    snapshot
}

/// Called by both natural research completion and scripted technology grants.
/// Source order, parent fits and version identities were retained at start.
pub fn activate_pending_naval_history(w: &mut World, host: &dyn NavalAirHost, owner: CountryId) {
    let c = owner.index();
    if w.alive.get(c) != Some(&true) {
        return;
    }
    let Some(records) = w.naval.historical_designs.get(c) else {
        return;
    };
    let ready: Vec<_> = records
        .iter()
        .enumerate()
        .filter(|(_, r)| r.pending && !r.retired && historical_naval_type_unlocked(w, host, owner, &r.hull))
        .map(|(i, r)| (i, r.clone()))
        .collect();
    for (i, record) in ready {
        let Ok(design) = w.st.naval_catalog.compose_design(&record.hull, &record.modules, &record.upgrades, false) else {
            continue;
        };
        let snapshot = historical_naval_mio_snapshot(w, host, owner, &record.name, record.design_team.as_deref(), &design);
        if let Some(record_mut) = w.naval.historical_designs.get_mut(c).and_then(|v| v.get_mut(i)) {
            record_mut.snapshot = snapshot;
            record_mut.pending = false;
        }
    }
}

pub fn historical_naval_design<'a>(w: &'a World, source: u16, hull: &str, name: &str) -> Option<&'a NavalHistoricalDesign> {
    let designs = w.naval.historical_designs.get(source as usize)?;
    designs.iter().rev().find(|d| !d.pending && d.hull == hull && d.name == name).or_else(|| {
        designs
            .iter()
            .rev()
            .find(|d| !d.pending && d.name == name && w.st.naval_catalog.archetype_of(&d.hull) == w.st.naval_catalog.archetype_of(hull))
    })
}
