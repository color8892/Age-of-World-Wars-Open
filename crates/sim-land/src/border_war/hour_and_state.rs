use super::{
    BTreeMap, BatchModel, BattleTacticModifiers, BattleTacticSnapshot, BattleTacticState, Bin, BorderInjuredUnit, BorderPlanningCarry,
    BorderWar, BorderWarEnd, BorderWarSide, CountryId, DAILY_SHIFT, EquipmentType, FULL, HashMap, KINDS, LandHost, NO_HOP,
    PLANNING_CARRY_POINT, Pairs, SCALE, SKILL_MAX_PLANNING_PER_MILLE, SKILL_PLANNING_SPEED_PER_CENT, TACTIC_SWAP_FREQUENCY_HOURS,
    TacticStateStore, World, border_war_leader_valid, border_war_modifiers, border_war_power_in, border_war_skill_bonus_factor,
    border_war_tactic_modifiers, end_border_war,
};

fn border_war_forces_at(
    w: &World,
    host: &dyn LandHost,
    war: &BorderWar,
    hour: u64,
) -> (f64, f64, Vec<usize>, Vec<usize>, Option<BattleTacticState>, BattleTacticModifiers) {
    let (pa, fa) = border_war_power_in(w, host, &war.attacker, war.combat_width, true, &war.defender.battle_provinces, 1.0, &[]);
    let (pd, fd) = border_war_power_in(w, host, &war.defender, war.combat_width, false, &war.attacker.battle_provinces, 1.0, &fa);
    let mut tactics = war.tactics.clone();
    if fa.is_empty() || fd.is_empty() {
        return (pa, pd, fa, fd, tactics, Default::default());
    }
    let mods = border_war_tactic_modifiers(w, host, war, &fa, &fd, &mut tactics, hour);
    let width = aoww_types::cast::f64_to_u32(
        (f64::from(war.combat_width) * (1.0 + f64::from(mods.combat_width)).max(0.0)).round().clamp(1.0, f64::from(u32::MAX)),
    );
    let (pa, fa) =
        border_war_power_in(w, host, &war.attacker, width, true, &war.defender.battle_provinces, 1.0 + mods.attacker_damage as f64, &[]);
    let (pd, fd) =
        border_war_power_in(w, host, &war.defender, width, false, &war.attacker.battle_provinces, 1.0 + mods.defender_damage as f64, &fa);
    (pa, pd, fa, fd, tactics, mods)
}

/// Freeze these before tick_border_wars: ending the battle does not make
/// today's already-applied planning decay eligible for a second update.
pub fn border_war_participant_ids(w: &World, host: &dyn LandHost) -> std::collections::BTreeSet<u32> {
    let mut ids = std::collections::BTreeSet::new();
    for war in &w.war.conflicts.border_wars {
        if war.attacker.battle_provinces.is_empty()
            || w.state_owner.get(war.attacker.state as usize).map(|c| c.raw()) != Some(war.attacker.country)
            || w.state_owner.get(war.defender.state as usize).map(|c| c.raw()) != Some(war.defender.country)
            || !w.alive.get(war.attacker.country as usize).copied().unwrap_or(false)
            || !w.alive.get(war.defender.country as usize).copied().unwrap_or(false)
            || w.wars.at_war(war.attacker.country, war.defender.country)
        {
            continue;
        }
        let (_, _, fa, fd, _, _) = border_war_forces_at(w, host, war, host.military_hour(w));
        ids.extend(fa.into_iter().chain(fd).filter_map(|i| w.divisions.get(i).map(|d| d.id)));
    }
    ids
}

fn border_war_update_planning(
    w: &mut World,
    host: &dyn LandHost,
    side: &BorderWarSide,
    fighting: &[usize],
    combat: bool,
    carry: &mut Vec<BorderPlanningCarry>,
) {
    if side.battle_provinces.is_empty() {
        return;
    }
    let mods = border_war_modifiers(w, host, side);
    let skill = side
        .leader
        .filter(|&ch| border_war_leader_valid(w, host, CountryId(side.country), ch))
        .and_then(|ch| host.leader_stats(w, ch))
        .map_or(0, |s| s[2]) as i32;
    let skill = skill as f64 * border_war_skill_bonus_factor(w, host, side);
    let country = w.countries.country_mods.get(side.country as usize).copied().unwrap_or_default();
    let df = &w.st.defines;
    let cap = aoww_types::cast::f64_to_i32(
        ((f64::from(df.planning_max + country.max_planning) + mods.get("max_planning").copied().unwrap_or(0.0)) * 1000.0).round(),
    )
    .saturating_add(aoww_types::cast::f64_to_i32((skill * f64::from(SKILL_MAX_PLANNING_PER_MILLE)).round()));
    let cap = aoww_types::cast::f64_to_i32(
        (f64::from(cap)
            * (1.0 + f64::from(country.max_planning_factor) + mods.get("max_planning_factor").copied().unwrap_or(0.0)).max(0.0))
        .round(),
    )
    .clamp(0, i32::from(i16::MAX));
    let speed = (1.0
        + skill * SKILL_PLANNING_SPEED_PER_CENT as f64 / 100.0
        + country.planning_speed as f64
        + mods.get("planning_speed").copied().unwrap_or(0.0))
    .max(0.0);
    let updates: Vec<_> = fighting
        .iter()
        .filter_map(|&i| {
            let d = w.divisions.get(i)?;
            let stationary = d.next == NO_HOP && d.progress_m == 0;
            let daily = if !combat && stationary {
                let initiative = host.division_combat(w, d).map_or(0.0, |c| c.initiative) as f64;
                df.planning_gain as f64 * 1000.0 * speed * (1.0 + initiative).max(0.0)
            } else {
                -df.planning_decay as f64 * 1000.0
            };
            let index = carry.binary_search_by_key(&d.id, |r| r.division).ok();
            let previous = index.and_then(|idx| carry.get(idx)).map_or(0, |r| r.micro) as i64;
            let accumulated =
                previous + aoww_types::cast::f64_to_i64((daily * 1_000_000.0).round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)));
            let whole = accumulated / PLANNING_CARRY_POINT;
            let unbounded = d.planning as i64 + whole;
            let bounded = unbounded.clamp(0, cap as i64);
            let remainder = if unbounded != bounded || bounded == 0 && daily < 0.0 || bounded == cap as i64 && daily > 0.0 {
                0
            } else {
                (accumulated % PLANNING_CARRY_POINT) as i32
            };
            if let Some(index) = index {
                if remainder == 0 {
                    carry.remove(index);
                } else if let Some(slot) = carry.get_mut(index) {
                    slot.micro = remainder;
                }
            } else if remainder != 0 {
                let index = carry.partition_point(|r| r.division < d.id);
                carry.insert(index, BorderPlanningCarry { division: d.id, micro: remainder });
            }
            Some((i, aoww_types::cast::to_i16(bounded)))
        })
        .collect();
    for (i, planning) in updates {
        if let Some(d) = w.divisions.get_mut(i) {
            d.planning = planning;
        }
    }
}

pub fn reconcile_border_hour_units(w: &mut World, host: &dyn LandHost) {
    if w.war.conflicts.border_wars.is_empty() {
        return;
    }
    let live: HashMap<u32, u16> = host.equipment_live_division_ids_and_owners(w).into_iter().collect();
    for war in &mut w.war.conflicts.border_wars {
        war.planning_carry.retain(|r| live.get(&r.division).is_some_and(|&c| c == war.attacker.country || c == war.defender.country));
        for side in [&mut war.attacker, &mut war.defender] {
            side.injured.retain(|r| live.get(&r.division) == Some(&side.country));
        }
    }
}

/// Called only after complete restoration, including travelling volunteer cargo.
pub fn border_hour_state_valid(w: &World, host: &dyn LandHost) -> bool {
    if w.war.conflicts.border_wars.is_empty() {
        return true;
    }
    let live: HashMap<u32, u16> = host.equipment_live_division_ids_and_owners(w).into_iter().collect();
    w.war.conflicts.border_wars.iter().all(|war| {
        war.org_damage_carry.iter().chain(&war.strength_damage_carry).all(|&n| n < 1_000_000)
            && war.last_resolved_hour.is_none_or(|h| h >= war.started as u64 * 24 && h <= (w.day as u64 + 1) * 24)
            && war.planning_carry.windows(2).all(|w| matches!(w, [a, b] if a.division < b.division))
            && war.planning_carry.iter().all(|r| {
                r.micro != 0
                    && i64::from(r.micro.unsigned_abs()) < PLANNING_CARRY_POINT
                    && live.get(&r.division).is_some_and(|&c| c == war.attacker.country || c == war.defender.country)
            })
            && [&war.attacker, &war.defender].iter().all(|side| {
                side.injured.windows(2).all(|w| matches!(w, [a, b] if a.division < b.division))
                    && side.injured.iter().all(|r| {
                        live.get(&r.division) == Some(&side.country)
                            && war.last_resolved_hour.is_some_and(|h| r.withdrawn_hour <= h && r.withdrawn_hour >= war.started as u64 * 24)
                    })
            })
    })
}

/// One persistent engagement, one authoritative resolution per hour.
/// The daily balance/attrition estimator is explicitly a project rule.
pub fn tick_border_wars_hour(world: &mut World, host: &dyn LandHost, hour: u64) {
    if world.war.conflicts.border_wars.is_empty() {
        return;
    }
    // Freeze the country equipment shares before this fight changes strength/holdings.
    host.reconcile_lend_lease_origins(world);
    let d = &world.st.defines;
    let (victory, attrition, empty_win) = (d.border_war_victory as f64, d.border_war_attrition as f64, d.border_war_empty_days);
    let mut ends: Vec<(u32, u32, BorderWarEnd)> = Vec::new();
    let mut learning = Vec::new();
    let mut lend_lease_exposure = BTreeMap::<u16, [f64; KINDS]>::new();
    let mut named_exposure = BTreeMap::<(u16, u8), f64>::new();
    let named_kinds = host.named_equipment_kinds(world);
    let live_owners: HashMap<u32, u16> = host.equipment_live_division_ids_and_owners(world).into_iter().collect();
    let recovered: std::collections::HashSet<u32> = world.divisions.iter().filter(|d| d.strength > 0 && d.org > 0).map(|d| d.id).collect();
    let rejoin_hours = world.st.defines.border_war_rejoin_hours;
    for i in 0..world.war.conflicts.border_wars.len() {
        if world.war.conflicts.border_wars.get(i).is_some_and(|w| w.last_resolved_hour.is_some_and(|last| last >= hour)) {
            continue;
        }
        if let Some(war) = world.war.conflicts.border_wars.get_mut(i) {
            for side in [&mut war.attacker, &mut war.defender] {
                side.injured.retain(|r| {
                    live_owners.get(&r.division) == Some(&side.country)
                        && !(u64::try_from(rejoin_hours).ok().is_some_and(|rh| hour.saturating_sub(r.withdrawn_hour) >= rh)
                            && recovered.contains(&r.division))
                });
            }
        }
        let (invalid_atk, invalid_def) = match world.war.conflicts.border_wars.get(i) {
            Some(war) => (
                war.attacker.leader.is_some_and(|leader| !border_war_leader_valid(world, host, CountryId(war.attacker.country), leader)),
                war.defender.leader.is_some_and(|leader| !border_war_leader_valid(world, host, CountryId(war.defender.country), leader)),
            ),
            None => continue,
        };
        if let Some(war) = world.war.conflicts.border_wars.get_mut(i) {
            if invalid_atk {
                war.attacker.leader = None;
            }
            if invalid_def {
                war.defender.leader = None;
            }
        }
        let Some(w) = world.war.conflicts.border_wars.get(i).cloned() else {
            continue;
        };
        let (a, b) = (w.attacker.country, w.defender.country);
        if world.state_owner.get(w.attacker.state as usize).map(|c| c.raw()) != Some(a)
            || world.state_owner.get(w.defender.state as usize).map(|c| c.raw()) != Some(b)
            || !world.alive.get(a as usize).copied().unwrap_or(false)
            || !world.alive.get(b as usize).copied().unwrap_or(false)
            || world.wars.at_war(a, b)
        {
            ends.push((w.attacker.state, w.defender.state, BorderWarEnd::Cancel { events: false }));
            continue;
        }
        let (pa, pd, fa, fd, tactics, tactic_mods) = border_war_forces_at(world, host, &w, hour);
        let (has_attacker, has_defender) = (!fa.is_empty(), !fd.is_empty());
        let mut planning_carry = if let Some(war) = world.war.conflicts.border_wars.get_mut(i) {
            war.tactics = tactics;
            war.last_resolved_hour = Some(hour);
            std::mem::take(&mut war.planning_carry)
        } else {
            Vec::new()
        };
        planning_carry.retain(|r| live_owners.get(&r.division).is_some_and(|&owner| owner == a || owner == b));
        border_war_update_planning(world, host, &w.attacker, &fa, has_attacker && has_defender, &mut planning_carry);
        border_war_update_planning(world, host, &w.defender, &fd, has_attacker && has_defender, &mut planning_carry);
        if let Some(war) = world.war.conflicts.border_wars.get_mut(i) {
            war.planning_carry = planning_carry;
        }
        if has_attacker && has_defender {
            learning.push((w.attacker.country, w.attacker.leader, fa.clone()));
            learning.push((w.defender.country, w.defender.leader, fd.clone()));
            // This hourly abstract fight uses issued pieces before
            // its attrition. Ordinary front-line units were excluded by border_war_power.
            for (country, fighting) in [(a, &fa), (b, &fd)] {
                let row = lend_lease_exposure.entry(country).or_insert([0.0; KINDS]);
                for &di in fighting {
                    let Some(d) = world.divisions.get(di) else { continue };
                    let mut held = host.division_equipment_held(world, d);
                    if let Some(issued) = world.equipment.named_inventory.divisions.get(&d.id) {
                        let mut named = [0i64; KINDS];
                        for (&model, &count) in &issued.lots.0 {
                            if let Some(&kind) = named_kinds.get(&model)
                                && let Some(n_slot) = named.get_mut(kind)
                            {
                                *n_slot = n_slot.saturating_add(count);
                            }
                        }
                        for (&(model, sender), &count) in &issued.lots.1 {
                            if let Some(&kind) = named_kinds.get(&model) {
                                let named_k = named.get(kind).copied().unwrap_or(0);
                                let held_k = held.get(kind).copied().unwrap_or(0);
                                let factor = if named_k > 0 { (held_k.max(0) as f64 / named_k as f64).min(1.0) } else { 0.0 };
                                if sender != d.owner
                                    && let Some(&eq_t) = EquipmentType::LAND.get(kind)
                                {
                                    *named_exposure.entry((sender, eq_t as u8)).or_default() += count as f64 * factor;
                                }
                            }
                        }
                        for (h, &n) in held.iter_mut().zip(named.iter()) {
                            *h = h.saturating_sub(n).max(0);
                        }
                        let mut tracked = [0i64; KINDS];
                        for (key, &count) in &issued.lots.2 {
                            if let BatchModel::Anonymous(slot) = key.model
                                && let Some(t_slot) = tracked.get_mut(slot as usize)
                            {
                                *t_slot = t_slot.saturating_add(count);
                            }
                        }
                        for (key, &count) in &issued.lots.2 {
                            if let (BatchModel::Anonymous(slot), Some(sender)) = (key.model, key.origin) {
                                let k = slot as usize;
                                let tracked_k = tracked.get(k).copied().unwrap_or(0);
                                let held_k = held.get(k).copied().unwrap_or(0);
                                let factor = if tracked_k > 0 { (held_k as f64 / tracked_k as f64).min(1.0) } else { 0.0 };
                                if sender != d.owner
                                    && let Some(&eq_t) = EquipmentType::LAND.get(k)
                                {
                                    *named_exposure.entry((sender, eq_t as u8)).or_default() += count as f64 * factor;
                                }
                            }
                        }
                        for (h, &t) in held.iter_mut().zip(tracked.iter()) {
                            *h = h.saturating_sub(t).max(0);
                        }
                    }
                    for (value, held) in row.iter_mut().zip(held) {
                        *value += held.max(0) as f64;
                    }
                }
            }
        }
        let Some(w) = world.war.conflicts.border_wars.get_mut(i) else { continue };
        w.attacker.empty_days = if has_attacker {
            0
        } else if hour.is_multiple_of(24) {
            w.attacker.empty_days.saturating_add(1)
        } else {
            w.attacker.empty_days
        };
        w.defender.empty_days = if has_defender {
            0
        } else if hour.is_multiple_of(24) {
            w.defender.empty_days.saturating_add(1)
        } else {
            w.defender.empty_days
        };
        // The balance moves only while both sides have troops there (a side alone wins by
        // `BORDER_WAR_WIN_DAYS_AGAINST_EMPTY_OPPONENTS`).
        if has_attacker && has_defender && pa + pd > 0.0 {
            w.balance = aoww_types::cast::f64_to_i32(
                (f64::from(w.balance) + DAILY_SHIFT / 24.0 * SCALE * (pa - pd) / (pa + pd)).round().clamp(-SCALE, SCALE),
            );
        }
        let balance = w.balance as f64 / SCALE;
        let lasted = hour.saturating_sub(w.started as u64 * 24) >= w.min_days as u64 * 24;
        let end = if w.defender.empty_days >= empty_win && has_attacker {
            Some(BorderWarEnd::AttackerWins)
        } else if w.attacker.empty_days >= empty_win && has_defender {
            Some(BorderWarEnd::DefenderWins)
        } else if lasted && balance >= victory {
            Some(BorderWarEnd::AttackerWins)
        } else if lasted && -balance >= victory {
            Some(BorderWarEnd::DefenderWins)
        } else {
            None
        };
        if let Some(end) = end {
            ends.push((w.attacker.state, w.defender.state, end));
        }
        // Attrition on the side behind.
        let behind = if balance > 0.0 {
            fd
        } else if balance < 0.0 {
            fa
        } else {
            Vec::new()
        };
        let org_factor =
            if balance > 0.0 { 1.0 + tactic_mods.attacker_org_damage as f64 } else { 1.0 + tactic_mods.defender_org_damage as f64 };
        let side = usize::from(balance > 0.0);
        let incoming_org_micro = aoww_types::cast::f64_to_u64(
            (attrition * balance.abs() * f64::from(FULL) * org_factor.max(0.0) / 24.0 * 1_000_000.0)
                .round()
                .clamp(0.0, f64::from(u32::MAX)),
        );
        let org_micro = incoming_org_micro + u64::from(w.org_damage_carry.get(side).copied().unwrap_or(0));
        let org_loss = aoww_types::cast::to_i32((org_micro / 1_000_000).min(i32::MAX as u64));
        if let Some(slot) = w.org_damage_carry.get_mut(side) {
            *slot = aoww_types::cast::to_u32(org_micro % 1_000_000);
        }
        let strength_micro = incoming_org_micro / 10 + u64::from(w.strength_damage_carry.get(side).copied().unwrap_or(0));
        let strength_loss = aoww_types::cast::to_i32((strength_micro / 1_000_000).min(i32::MAX as u64));
        if let Some(slot) = w.strength_damage_carry.get_mut(side) {
            *slot = aoww_types::cast::to_u32(strength_micro % 1_000_000);
        }
        for di in behind {
            let Some(div) = world.divisions.get_mut(di) else { continue };
            div.org = (div.org - org_loss).max(0);
            div.strength = (div.strength - strength_loss).max(1);
            if div.org == 0 {
                let injured = if side == 0 { &mut w.attacker.injured } else { &mut w.defender.injured };
                if let Err(index) = injured.binary_search_by_key(&div.id, |r| r.division) {
                    injured.insert(index, BorderInjuredUnit { division: div.id, withdrawn_hour: hour });
                }
            }
        }
    }
    let unit_xp =
        aoww_types::cast::f64_to_u16((f64::from(world.st.defines.unit_experience_per_combat_hour) * 10_000.0).round().clamp(0.0, 10_000.0));
    let per_unit = world.st.defines.leader_xp_per_unit_in_combat as f64 * world.st.defines.leader_experience_scale as f64 * 100.0;
    let mut mastery = Vec::new();
    for (country, leader, fighting) in learning {
        if let Some(leader) = leader {
            host.grant_leader_xp(
                world,
                leader,
                CountryId(country),
                aoww_types::cast::f64_to_i32((fighting.len() as f64 * per_unit).round().clamp(0.0, f64::from(i32::MAX))),
            );
        }
        for i in fighting {
            if let Some(d) = world.divisions.get_mut(i) {
                d.exp = d.exp.saturating_add(unit_xp).min(10_000);
                mastery.push((d.id, 1));
            }
        }
    }
    host.award_lend_lease_land_combat(world, &lend_lease_exposure.into_iter().collect::<Vec<_>>());
    host.award_named_lend_lease_land_combat(
        world,
        &named_exposure.into_iter().map(|((sender, kind), n)| (sender, kind, n)).collect::<Vec<_>>(),
    );
    crate::unit_doctrine_mastery::gain_land_unit_mastery(world, host, &mastery, false);
    for (a, d, end) in ends {
        end_border_war(world, host, a, d, end);
    }
}

/// The border wars.
pub fn state_border_wars(world: &mut World, host: &dyn LandHost, b: &mut Bin) {
    b.vec(&mut world.war.conflicts.border_wars);
    if !b.writing() && !b.is_err() {
        let (n, nc) = (aoww_types::cast::to_u32(world.st.states.len()), world.st.n_countries);
        if world.war.conflicts.border_wars.iter().any(|w| {
            w.attacker.state >= n
                || w.defender.state >= n
                || w.attacker.state == w.defender.state
                || w.attacker.country as usize >= nc
                || w.defender.country as usize >= nc
                || w.balance.unsigned_abs() > aoww_types::cast::f64_to_u32(SCALE)
                || w.org_damage_carry.iter().chain(&w.strength_damage_carry).any(|&n| n >= 1_000_000)
                || w.last_resolved_hour.is_some_and(|h| h < w.started as u64 * 24 || h > (world.day as u64 + 1) * 24)
        }) {
            b.fail("invalid border war");
        }
    }
    if b.is_err() {
        return;
    }
    let mut states = std::collections::BTreeSet::new();
    let invalid = world.war.conflicts.border_wars.iter().any(|w| {
        let (a, d) = (&w.attacker, &w.defender);
        if a.state as usize >= world.st.states.len()
            || d.state as usize >= world.st.states.len()
            || a.state == d.state
            || a.country as usize >= world.st.n_countries
            || d.country as usize >= world.st.n_countries
            || a.country == d.country
            || w.balance.unsigned_abs() > aoww_types::cast::f64_to_u32(SCALE)
            || w.started > world.day
            || w.combat_width == 0
            || !states.insert(a.state)
            || !states.insert(d.state)
            || a.battle_provinces.is_empty() != d.battle_provinces.is_empty()
        {
            return true;
        }
        for side in [a, d] {
            if side.battle_provinces.is_empty() {
                continue;
            }
            let land = world
                .st
                .states
                .get(side.state as usize)
                .map_or(0, |s| s.provinces.iter().filter(|&&p| world.st.land.get(p as usize).copied().unwrap_or(false)).count());
            if side.num_provinces == 0
                || side.dig_in < 0
                || side.terrain < 0
                || side.battle_provinces.len() != (side.num_provinces as usize).min(land)
                || side.battle_provinces.pairs().any(|p| p[0] >= p[1])
                || side
                    .battle_provinces
                    .iter()
                    .any(|&p| world.st.land.get(p as usize) != Some(&true) || host.state_of_province(world, p) != Some(side.state as usize))
            {
                return true;
            }
        }
        if let Some(tactics) = &w.tactics {
            let Some(&prov0) = d.battle_provinces.first() else { return true };
            if a.battle_provinces.is_empty()
                || tactics.attacker_country != a.country
                || tactics.defender_country != d.country
                || tactics.rounds == 0
                || tactics.rounds as u64 > (world.day.saturating_sub(w.started) as u64 + 1) * 2
                || tactics.last_pick_hour < w.started as u64 * 24
                || tactics.last_pick_hour > world.day as u64 * 24 + 23
                || tactics.next_reselect_hour != tactics.last_pick_hour.saturating_add(TACTIC_SWAP_FREQUENCY_HOURS)
                || TacticStateStore::restore(vec![BattleTacticSnapshot { province: prov0, state: tactics.clone() }], &world.st.land_tactics)
                    .is_err()
            {
                return true;
            }
        }
        false
    });
    if invalid {
        b.fail("invalid border war battlefield or tactics");
    }
    let mut used = std::collections::BTreeSet::new();
    if !b.is_err()
        && world.war.conflicts.border_wars.iter().flat_map(|w| [&w.attacker, &w.defender]).any(|s| {
            s.leader.is_some_and(|leader| !border_war_leader_valid(world, host, CountryId(s.country), leader) || !used.insert(leader))
        })
    {
        b.fail("invalid border war commander");
    }
}
