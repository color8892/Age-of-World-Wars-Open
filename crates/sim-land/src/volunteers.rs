//! Volunteer forces retain sender ownership while borrowing receiver belligerency.

use crate::{CommandError, LandHost};
use aoww_diplomacy::tension::TensionCause;
use aoww_save::Bin;
use aoww_types::{CountryId, cast};
pub use aoww_world::state::volunteers::VolunteerDeployment;
use aoww_world::types::Division;
use aoww_world::{NO_HOP, NONE, World, state_of_province, template_of};
use std::collections::BTreeSet;

pub fn has_volunteers(w: &World, sender: CountryId, receiver: CountryId) -> bool {
    w.army_command.volunteer_deployments.iter().any(|r| r.sender == sender && r.receiver == receiver)
}

pub fn volunteer_rows(w: &World, observer: u16) -> Vec<(u16, u16, u8, Option<u64>, Vec<u32>)> {
    w.army_command
        .volunteer_deployments
        .iter()
        .filter(|r| r.sender == observer || r.receiver == observer)
        .map(|r| (r.sender, r.receiver, r.phase, (r.phase != 1).then_some(r.due_hour), r.ids.clone()))
        .collect()
}

pub fn volunteer_limit(w: &World, sender: CountryId, receiver: CountryId) -> u32 {
    if sender.index() >= w.st.n_countries || receiver.index() >= w.st.n_countries {
        return 0;
    }
    let rules = &w.st.volunteer_rules;
    let army = w.divisions.iter().filter(|d| d.owner == sender && d.strength > 0).count()
        + w.army_command.volunteer_deployments.iter().filter(|r| r.sender == sender).map(|r| r.cargo.len()).sum::<usize>();
    let provinces = w
        .controller
        .iter()
        .enumerate()
        .filter(|&(p, _)| {
            w.st.is_land(p) && state_of_province(w, cast::to_u32(p)).is_some_and(|s| w.state_owner.get(s).copied() == Some(receiver))
        })
        .count();
    let m = w.countries.country_mods.get(sender.index());
    let factor = (1.0 + m.map_or(0.0, |m| m.send_volunteer_factor as f64)).max(0.0);
    let size_extra = m.map_or(0.0, |m| m.send_volunteer_size as f64);
    let base = (army as f64 * rules.army_per).min(provinces as f64 * rules.province_per);
    cast::to_u32(cast::f64_to_i64((base * factor + size_extra).floor()).max(0))
}

pub fn can_send_volunteers(
    w: &World,
    host: &dyn LandHost,
    sender: CountryId,
    receiver: CountryId,
    ids: &[u32],
) -> Result<(), CommandError> {
    if sender == receiver || w.alive.get(sender.index()) != Some(&true) || w.alive.get(receiver.index()) != Some(&true) {
        return Err(CommandError::invalid("volunteers require two living countries"));
    }
    if w.wars.any(sender.raw()) || !w.wars.any(receiver.raw()) {
        return Err(CommandError::forbidden("sender must be at peace and recipient must be at war"));
    }
    let rules = &w.st.volunteer_rules;
    let ideology = w.politics.ideology.get(sender.index()).copied().map_or(0, |id| id as usize);
    let allowed =
        host.country_rule(w, sender, "can_send_volunteers").unwrap_or_else(|| rules.ideology_allow.get(ideology).copied().unwrap_or(false));
    if !allowed
        || f64::from(w.statecraft.world_tension.tension) / 1000.0 < rules.ideology_tension.get(ideology).copied().unwrap_or(f64::INFINITY)
    {
        return Err(CommandError::forbidden("volunteers are blocked by ideology, tension or country rules"));
    }
    let armies = w
        .divisions
        .iter()
        .chain(w.army_command.volunteer_deployments.iter().flat_map(|r| r.cargo.iter()))
        .filter(|d| d.owner == sender && d.strength > 0)
        .count();
    let m = w.countries.country_mods.get(sender.index());
    let req_factor = (1.0 + m.map_or(0.0, |m| m.send_volunteer_divisions_required as f64)).max(0.1);
    let min_armies = cast::f64_to_usize((f64::from(rules.minimum_armies) * req_factor).round().max(0.0));
    if armies < min_armies {
        return Err(CommandError::insufficient("insufficient divisions to send volunteers"));
    }
    if ids.is_empty() || ids.windows(2).any(|w| matches!(w, [a, b] if a >= b)) {
        return Err(CommandError::invalid("volunteer ids must be nonempty, sorted and unique"));
    }
    if w.army_command.volunteer_deployments.iter().any(|r| r.sender == sender && r.receiver == receiver) {
        return Err(CommandError::conflict("volunteers are already deployed to this recipient"));
    }
    if ids.len() > volunteer_limit(w, sender, receiver) as usize {
        return Err(CommandError::forbidden("volunteer division limit exceeded"));
    }
    for &id in ids {
        let d = w
            .divisions
            .iter()
            .find(|d| d.id == id && d.owner == sender && d.strength > 0)
            .ok_or(CommandError::not_found("unknown or foreign volunteer division"))?;
        if host.division_at_sea(w, id)
            || host.division_in_airborne_transit(w, id)
            || template_of(&w.training_state.templates, d).is_some_and(|t| t.is_army_hq)
            || w.army_command.volunteer_deployments.iter().any(|r| r.ids.contains(&id))
        {
            return Err(CommandError::forbidden("division is unavailable for volunteer deployment"));
        }
    }
    Ok(())
}

pub fn active_volunteer_count(w: &World, sender: CountryId, receiver: CountryId) -> usize {
    w.army_command
        .volunteer_deployments
        .iter()
        .filter(|r| r.sender == sender && r.receiver == receiver && r.phase == 1)
        .map(|r| r.ids.iter().filter(|&&id| w.divisions.iter().any(|d| d.id == id && d.strength > 0)).count())
        .sum()
}

pub fn send_volunteers(
    w: &mut World,
    host: &dyn LandHost,
    sender: CountryId,
    receiver: CountryId,
    ids: &[u32],
) -> Result<(), CommandError> {
    can_send_volunteers(w, host, sender, receiver, ids)?;
    let due_hour = host
        .military_hour(w)
        .checked_add(w.st.volunteer_rules.transfer_days as u64 * 24)
        .filter(|h| *h <= u32::MAX as u64 * 24 + 23)
        .ok_or(CommandError::invalid("volunteer clock overflow"))?;
    let mut row = VolunteerDeployment { sender: sender.raw(), receiver: receiver.raw(), ids: ids.to_vec(), due_hour, ..Default::default() };
    w.divisions.retain(|d| {
        if ids.contains(&d.id) {
            row.home.push((d.id, d.loc));
            row.cargo.push(*d);
            false
        } else {
            true
        }
    });
    row.cargo.sort_by_key(|d| d.id);
    row.home.sort_unstable();
    w.army_command.volunteer_deployments.push(row);
    w.army_command.volunteer_deployments.sort_by_key(|r| (r.sender, r.receiver));
    let tension = cast::f64_to_i32((ids.len() as f64 * w.st.volunteer_rules.tension * 10.0).round());
    host.add_tension(w, tension, TensionCause::Script, sender, receiver);
    w.countries.add_tension_generated(sender.index(), tension);
    Ok(())
}

pub fn recall_volunteers(w: &mut World, host: &dyn LandHost, sender: CountryId, receiver: CountryId) -> Result<(), CommandError> {
    let due_hour = host
        .military_hour(w)
        .checked_add(w.st.volunteer_rules.transfer_days as u64 * 24)
        .filter(|h| *h <= u32::MAX as u64 * 24 + 23)
        .ok_or(CommandError::invalid("volunteer clock overflow"))?;
    let index = w
        .army_command
        .volunteer_deployments
        .iter()
        .position(|r| r.sender == sender && r.receiver == receiver)
        .ok_or(CommandError::not_found("no volunteers to recall"))?;
    if w.army_command.volunteer_deployments.get(index).is_some_and(|r| r.phase == 2) {
        return Ok(());
    }
    let Some(row) = w.army_command.volunteer_deployments.get_mut(index) else {
        return Err(CommandError::not_found("no volunteers to recall"));
    };
    let ids = row.ids.clone();
    if row.phase == 1 {
        w.divisions.retain(|d| {
            if ids.contains(&d.id) {
                if d.strength > 0 {
                    row.cargo.push(*d);
                }
                false
            } else {
                true
            }
        });
    }
    row.ids = row.cargo.iter().map(|d| d.id).collect();
    row.ids.sort_unstable();
    row.cargo.sort_by_key(|d| d.id);
    row.phase = 2;
    row.due_hour = due_hour;
    Ok(())
}

pub fn volunteer_belligerent(w: &World, d: &Division) -> u16 {
    w.army_command
        .volunteer_deployments
        .iter()
        .find(|r| r.phase == 1 && r.sender == d.owner && r.ids.binary_search(&d.id).is_ok())
        .map_or(d.owner.raw(), |r| r.receiver)
}

pub fn volunteer_opinion_milli(w: &World, receiver: CountryId, sender: CountryId) -> i64 {
    let count = w.divisions.iter().filter(|d| d.strength > 0 && d.owner == sender && volunteer_belligerent(w, d) == receiver).count();
    cast::f64_to_i64((count as f64 * w.st.volunteer_rules.opinion).min(w.st.volunteer_rules.opinion_cap).mul_add(1000.0, 0.0).round())
}

pub fn next_volunteer_deadline(w: &World, after: u64) -> Option<u64> {
    w.army_command.volunteer_deployments.iter().filter(|r| r.phase != 1 && r.due_hour > after).map(|r| r.due_hour).min()
}

pub fn has_due_volunteer(w: &World, hour: u64) -> bool {
    w.army_command.volunteer_deployments.iter().any(|r| r.phase != 1 && r.due_hour <= hour)
}

pub fn clear_volunteers_country(w: &mut World, host: &dyn LandHost, c: u16) {
    let rows = std::mem::take(&mut w.army_command.volunteer_deployments);
    let return_ratio = w.st.volunteer_rules.return_equipment;
    for mut row in rows {
        if row.sender != c && row.receiver != c {
            w.army_command.volunteer_deployments.push(row);
            continue;
        }
        if row.sender != c && w.alive.get(row.sender as usize) == Some(&true) {
            if row.phase == 1 {
                w.divisions.retain(|d| {
                    if row.ids.contains(&d.id) {
                        row.cargo.push(*d);
                        false
                    } else {
                        true
                    }
                });
            }
            for mut d in row.cargo {
                host.settle_volunteer_return_equipment(w, &d, return_ratio);
                if let Some(cap) = w.capital.get(row.sender as usize) {
                    d.loc = cap.raw();
                }
                d.next = NO_HOP;
                d.order = NO_HOP;
                d.front = CountryId(NONE);
                d.army = NONE;
                w.divisions.push(d);
            }
        }
    }
    host.reconcile_named_divisions(w);
    host.reconcile_equipment_deficits(w);
    host.reconcile_unit_fuel_buffers(w);
}

pub fn tick_volunteers(w: &mut World, host: &dyn LandHost, hour: u64) {
    let recalls = w
        .army_command
        .volunteer_deployments
        .iter()
        .filter(|r| r.phase != 2 && (w.wars.any(r.sender) || !w.wars.any(r.receiver) || w.alive.get(r.receiver as usize) != Some(&true)))
        .map(|r| (r.sender, r.receiver))
        .collect::<Vec<_>>();
    for (sender, receiver) in recalls {
        let _ = recall_volunteers(w, host, CountryId(sender), CountryId(receiver));
    }
    let mut rows = std::mem::take(&mut w.army_command.volunteer_deployments);
    let return_ratio = w.st.volunteer_rules.return_equipment;
    for row in &mut rows {
        if row.phase == 1 || row.due_hour > hour {
            continue;
        }
        let destination = if row.phase == 0 { row.receiver } else { row.sender };
        if w.alive.get(destination as usize) != Some(&true) {
            if row.phase == 0 && w.alive.get(row.sender as usize) == Some(&true) {
                row.phase = 2;
                row.due_hour = hour.saturating_add(w.st.volunteer_rules.transfer_days as u64 * 24);
                continue;
            }
            row.ids.clear();
            row.cargo.clear();
            continue;
        }
        for mut d in row.cargo.drain(..) {
            if row.phase == 2 {
                host.settle_volunteer_return_equipment(w, &d, return_ratio);
            }
            if let Some(cap) = w.capital.get(destination as usize) {
                d.loc = cap.raw();
            }
            d.next = NO_HOP;
            d.order = NO_HOP;
            d.front = CountryId(NONE);
            d.army = NONE;
            w.divisions.push(d);
        }
        if row.phase == 0 {
            row.phase = 1;
        } else {
            row.ids.clear();
        }
    }
    rows.retain(|r| !r.ids.is_empty());
    w.army_command.volunteer_deployments = rows;
}

pub fn state_volunteers(world: &mut World, b: &mut Bin) {
    b.vec(&mut world.army_command.volunteer_deployments);
    let mut ids = BTreeSet::new();
    if world.army_command.volunteer_deployments.windows(2).any(|w| matches!(w, [a, b] if (a.sender, a.receiver) >= (b.sender, b.receiver)))
        || world.army_command.volunteer_deployments.iter().any(|r| {
            r.sender == r.receiver
                || r.sender as usize >= world.st.n_countries
                || r.receiver as usize >= world.st.n_countries
                || r.phase > 2
                || r.due_hour > u32::MAX as u64 * 24 + 23
                || r.ids.is_empty()
                || r.ids.windows(2).any(|w| matches!(w, [a, b] if a >= b))
                || r.ids.iter().any(|&id| !ids.insert(id))
                || r.cargo
                    .iter()
                    .any(|d| d.owner != r.sender || d.strength <= 0 || !r.ids.contains(&d.id) || d.loc as usize >= world.controller.len())
                || r.cargo.windows(2).any(|w| matches!(w, [a, b] if a.id >= b.id))
                || (r.phase == 1 && !r.cargo.is_empty())
                || (r.phase != 1 && r.cargo.len() != r.ids.len())
                || r.home.windows(2).any(|w| matches!(w, [a, b] if a.0 >= b.0))
                || r.home.iter().any(|&(_, p)| p as usize >= world.controller.len())
        })
    {
        b.fail("invalid volunteer deployment state");
    }
}

pub fn volunteers_valid(w: &World) -> bool {
    let mut travel = BTreeSet::new();
    w.army_command.volunteer_deployments.iter().all(|r| {
        if r.home.iter().any(|&(id, _)| !r.ids.contains(&id)) && r.phase == 0 {
            return false;
        }
        if r.phase == 1 {
            r.ids.iter().all(|id| w.divisions.iter().find(|d| d.id == *id).is_none_or(|d| d.owner == r.sender))
        } else {
            r.ids.len() == r.cargo.len()
                && r.cargo.iter().all(|d| {
                    travel.insert(d.id)
                        && !w.divisions.iter().any(|live| live.id == d.id)
                        && template_of(&w.training_state.templates, d).is_some()
                        && r.home.iter().any(|&(id, _)| id == d.id)
                })
        }
    })
}
