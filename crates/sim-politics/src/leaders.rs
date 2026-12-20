//! Commanders and marshals learn in the field: units in combat feed their
//! leader experience, and a level up adds stat points
//! (`NMilitary.ARMY_LEADER_XP_GAIN_PER_UNIT_IN_COMBAT`,
//! `COMMANDER_LEVEL_UP_STAT_COUNT`, the `common/unit_leader` tables).

use super::{Arc, Bin, HashMap, HashSet, NONE, PoliticsHost, World, leader_extra};
use crate::world_view::{split_forces, split_province_modifiers};
use aoww_data::characters::{SKILL_MAX, XP_TO_LEVEL};
use aoww_types::CountryId;
use aoww_types::rng::{self, Stream};
use aoww_world::types::LeaderProgress;

/// Daily chance a commander in a battle is wounded, and for how many days it lasts.
pub const LEADER_WOUND_DAILY: f64 = 0.002;
pub const LEADER_WOUND_DAYS: u32 = 60;

/// Adds skill points to one stat (0 attack, 1 defence, 2 planning, 3
/// logistics) of a commander, up to the skill cap (`add_planning = 1`).
pub fn add_leader_skill(w: &mut World, character: u32, stat: usize, points: i32) {
    let Some(base) = w
        .people
        .character_data
        .characters
        .get(character as usize)
        .and_then(|c| c.leader.as_ref())
        .and_then(|l| [l.attack_skill, l.defense_skill, l.planning_skill, l.logistics_skill].get(stat).copied())
    else {
        return;
    };
    let i = match w.people.leader_progress.iter().position(|p| p.character == character) {
        Some(i) => i,
        None => {
            w.people.leader_progress.push(LeaderProgress { character, ..Default::default() });
            w.people.leader_progress.len() - 1
        }
    };
    let Some(extra) = w.people.leader_progress.get_mut(i).and_then(|p| p.extra.get_mut(stat)) else {
        return;
    };
    let total = (i32::from(base) + i32::from(*extra) + points).clamp(0, i32::from(SKILL_MAX));
    *extra = aoww_types::cast::to_u8((total - i32::from(base)).max(0));
}

/// Adds whole levels to a commander's overall skill (`add_skill_level`), up to the cap; a negative
/// amount takes back levels gained in play, never below the file's level.
pub fn add_leader_level(w: &mut World, character: u32, levels: i32) {
    let Some(base) = w.people.character_data.characters.get(character as usize).and_then(|c| c.leader.as_ref()).map(|l| l.skill) else {
        return;
    };
    let i = match w.people.leader_progress.iter().position(|p| p.character == character) {
        Some(i) => i,
        None => {
            w.people.leader_progress.push(LeaderProgress { character, ..Default::default() });
            w.people.leader_progress.len() - 1
        }
    };
    let Some(progress) = w.people.leader_progress.get_mut(i) else {
        return;
    };
    let total = (i32::from(base) + i32::from(progress.ups) + levels).clamp(i32::from(base), i32::from(SKILL_MAX));
    progress.ups = aoww_types::cast::to_u8(total - i32::from(base));
}

/// Adds `xp` (hundredths) to a leader and applies the level ups it pays for.
pub fn grant_leader_xp(w: &mut World, character: u32, owner: CountryId, xp: i32) {
    if xp <= 0 || w.people.character_data.characters.get(character as usize).and_then(|c| c.leader.as_ref()).is_none() {
        return;
    }
    let i = match w.people.leader_progress.iter().position(|p| p.character == character) {
        Some(i) => i,
        None => {
            w.people.leader_progress.push(LeaderProgress { character, ..Default::default() });
            w.people.leader_progress.len() - 1
        }
    };
    if let Some(p) = w.people.leader_progress.get_mut(i) {
        p.xp = p.xp.saturating_add(xp);
    }
    loop {
        let level = leader_level(w, character);
        if level >= SKILL_MAX {
            if let Some(p) = w.people.leader_progress.get_mut(i) {
                p.xp = 0;
            }
            return;
        }
        let Some(need) = XP_TO_LEVEL.get(level as usize).map(|&v| v * 100) else {
            return;
        };
        let Some(p) = w.people.leader_progress.get_mut(i) else {
            return;
        };
        if p.xp < need {
            return;
        }
        p.xp -= need;
        p.ups += 1;
        // Equal base weights (5, 5, 5, 5) for attack, defence, planning, logistics.
        for k in 0..w.st.defines.commander_level_up_stat_count as u32 {
            let roll =
                rng::unit(Stream::PoliticsLeaders, &[0, u64::from(w.day), u64::from(character), u64::from(k), u64::from(owner.raw())]);
            let stat = aoww_types::cast::f64_to_usize(roll * 4.0).min(3);
            let base = w
                .people
                .character_data
                .characters
                .get(character as usize)
                .and_then(|c| c.leader.as_ref())
                .and_then(|l| [l.attack_skill, l.defense_skill, l.planning_skill, l.logistics_skill].get(stat).copied())
                .unwrap_or(0);
            if let Some(extra) = w.people.leader_progress.get_mut(i).and_then(|p| p.extra.get_mut(stat))
                && base + *extra < SKILL_MAX
            {
                *extra += 1;
            }
        }
    }
}

/// Changes a commander's role: 0 no unit leader role (`remove_unit_leader_role`), 1 corps
/// commander (`demote_leader`), 2 field marshal (`promote_leader`).
pub fn set_leader_role(w: &mut World, host: &dyn PoliticsHost, character: u32, role: u8) -> bool {
    let Some(current) = w.people.character_data.characters.get(character as usize).map(|c| match &c.leader {
        None => 0,
        Some(l) if l.is_field_marshal() => 2,
        Some(_) => 1,
    }) else {
        return false;
    };
    if current == 0 || current == role || role > 2 {
        return false;
    }
    apply_leader_role(w, character, role);
    match w.people.leader_roles.binary_search_by_key(&character, |r| r.0) {
        Ok(i) => {
            if let Some(r) = w.people.leader_roles.get_mut(i) {
                r.1 = role;
            }
        }
        Err(i) => w.people.leader_roles.insert(i, (character, role)),
    }
    if role < 2 {
        for g in split_forces(w).0.army_command.army_groups.iter_mut().filter(|g| g.marshal == Some(character)) {
            g.marshal = None;
        }
    }
    if role == 0 {
        w.people.timed_unit_leader_traits.retain(|r| r.character != character);
        crate::leader_sickness::reconcile_leader_sickness(w, host);
        host.release_captured_army_leader(w, character);
        for a in split_forces(w).0.army_command.armies.iter_mut().filter(|a| a.general == Some(character)) {
            a.general = None;
        }
    }
    true
}

/// `add_province_modifier` / `remove_province_modifier`: static modifier `id` on province `p`.
/// False for an unknown modifier or province, or no change.
pub fn change_province_modifier(w: &mut World, p: u32, id: &str, add: bool) -> bool {
    if p as usize >= w.controller.len() || !w.st.intel_data.static_modifiers.contains_key(id) {
        return false;
    }
    let key = (aoww_types::ProvinceId(p), id.to_owned());
    let modifiers = split_province_modifiers(w).0.modifiers;
    match (modifiers.binary_search(&key), add) {
        (Err(i), true) => modifiers.insert(i, key),
        (Ok(i), false) => {
            modifiers.remove(i);
        }
        _ => return false,
    }
    true
}

/// The commander's stats (attack, defence, planning, logistics), the character
/// file's plus what level ups added; `None` for a character who is no leader.
pub fn leader_stats(w: &World, character: u32) -> Option<[u8; 4]> {
    let l = w.people.character_data.characters.get(character as usize)?.leader.as_ref()?;
    let extra = leader_extra(&w.people.leader_progress, character);
    let [b0, b1, b2, b3] = [l.attack_skill, l.defense_skill, l.planning_skill, l.logistics_skill];
    let [e0, e1, e2, e3] = extra;
    Some([(b0 + e0).min(SKILL_MAX), (b1 + e1).min(SKILL_MAX), (b2 + e2).min(SKILL_MAX), (b3 + e3).min(SKILL_MAX)])
}

/// The commander's overall level: the file's plus the level ups.
pub fn leader_level(w: &World, character: u32) -> u8 {
    let base = w.people.character_data.characters.get(character as usize).and_then(|c| c.leader.as_ref()).map_or(0, |l| l.skill);
    (base + w.people.leader_progress.iter().find(|p| p.character == character).map_or(0, |p| p.ups)).min(SKILL_MAX)
}

/// Daily: every division of an army in a battle earns its commander (and
/// its army group's marshal) experience for the day's 24 combat hours.
pub fn tick_leader_experience(w: &mut World, host: &dyn PoliticsHost) {
    let battles = host.battles(w);
    if battles.is_empty() {
        return;
    }
    let engaged: HashSet<u32> = battles.into_iter().flat_map(|(province, from)| [province, from]).collect();
    let day_gain = aoww_types::cast::f64_to_u16((f64::from(w.st.defines.unit_experience_per_combat_hour) * 24.0 * 10_000.0).round());
    let (forces, read) = split_forces(w);
    for d in forces.divisions.iter_mut().filter(|d| d.strength > 0 && engaged.contains(&d.loc)) {
        let factor = read.country_mods.get(d.owner.index()).map_or(0.0, |m| f64::from(m.experience_gain_army_unit));
        let gain = aoww_types::cast::f64_to_u16((f64::from(day_gain) * (1.0 + factor).max(0.0)).round().min(10_000.0));
        d.exp = d.exp.saturating_add(gain).min(10_000);
    }
    host.tick_unit_medals(w, &engaged);
    let per_unit = w.st.defines.leader_xp_per_unit_in_combat as f64 * w.st.defines.leader_experience_scale as f64 * 24.0;
    if w.army_command.armies.is_empty() {
        return;
    }
    let mut fighting: HashMap<u32, u32> = HashMap::new();
    for d in w.divisions.iter().filter(|d| d.strength > 0 && d.army != NONE && engaged.contains(&d.loc)) {
        *fighting.entry(d.army as u32).or_default() += 1;
    }
    let mut gains: Vec<(u32, u16, i32)> = Vec::new();
    for a in &w.army_command.armies {
        let Some(&n) = fighting.get(&a.id) else { continue };
        let xp = aoww_types::cast::f64_to_i32((f64::from(n) * per_unit * 100.0).round());
        if let Some(g) = a.general {
            gains.push((g, a.owner, xp));
        }
        if let Some(m) = w.army_command.army_groups.iter().find(|g| g.armies.contains(&a.id)).and_then(|g| g.marshal) {
            gains.push((m, a.owner, xp));
        }
    }
    let now = u64::from(w.day) * 24;
    for &(character, owner, _) in &gains {
        let factor = f64::from(w.countries.country_mods.get(owner as usize).map_or(0.0, |m| m.wounded_chance_factor));
        let chance = LEADER_WOUND_DAILY * (1.0 + factor).max(0.0);
        if chance > 0.0 && rng::unit(Stream::PoliticsLeaders, &[1, u64::from(w.day), u64::from(character), u64::from(owner)]) < chance {
            host.add_timed_unit_leader_trait(w, character, "wounded", LEADER_WOUND_DAYS, now);
        }
    }
    for (character, owner, xp) in gains {
        grant_leader_xp(w, character, CountryId(owner), xp);
    }
}

fn apply_leader_role(w: &mut World, character: u32, role: u8) {
    let data = Arc::make_mut(&mut w.people.character_data);
    let Some(c) = data.characters.get_mut(character as usize) else { return };
    match (role, c.leader.as_mut()) {
        (0, _) => c.leader = None,
        (1, Some(l)) => l.rank = "corps_commander".into(),
        (2, Some(l)) => l.rank = "field_marshal".into(),
        _ => {}
    }
}

/// Commanders' roles changed in play. Read after the characters are rebuilt.
pub fn state_leader_roles(world: &mut World, b: &mut Bin) {
    b.vec(&mut world.people.leader_roles);
    if b.writing() || b.is_err() {
        return;
    }
    let n = world.people.character_data.characters.len();
    if world.people.leader_roles.windows(2).any(|w| matches!(w, [a, b] if a.0 >= b.0))
        || world.people.leader_roles.iter().any(|&(c, r)| c as usize >= n || r > 2)
    {
        b.fail("invalid commander roles");
        return;
    }
    for (c, r) in world.people.leader_roles.clone() {
        apply_leader_role(world, c, r);
    }
}

/// Each province with modifiers giving `key`, with their sum, sorted by province.
pub fn province_modifier_values(w: &World, key: &str) -> Vec<(u32, f32)> {
    let mut out: Vec<(u32, f32)> = Vec::new();
    for (p, id) in &w.state_grid.province_modifiers {
        let v: f32 = w.st.intel_data.static_modifiers.get(id).into_iter().flatten().filter(|(k, _)| k == key).map(|(_, v)| *v).sum();
        if v == 0.0 {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.0 == p.raw() => last.1 += v,
            _ => out.push((p.raw(), v)),
        }
    }
    out
}

/// Province modifiers.
pub fn state_province_modifiers(world: &mut World, b: &mut Bin) {
    let (view, read) = split_province_modifiers(world);
    b.vec(view.modifiers);
    if !b.writing() && !b.is_err() {
        let n = read.controller.len();
        if aoww_types::slice::Pairs::pairs(view.modifiers.as_slice()).any(|w| w[0] >= w[1])
            || view.modifiers.iter().any(|(p, id)| p.index() >= n || id.is_empty())
        {
            b.fail("invalid province modifiers");
        }
    }
}
