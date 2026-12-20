//! Border wars: a fight between two states without a declared war (`start_border_war`). The
//! divisions each owner keeps in its state fight it out; the balance of power moves until one
//! side reaches `NMilitary.BORDER_WAR_VICTORY`, a side stays without troops for
//! `BORDER_WAR_WIN_DAYS_AGAINST_EMPTY_OPPONENTS`, or a script ends it. See
//! docs/country.md#border-wars.
use crate::LandHost;
use crate::division_template::experience_multiplier;
use aoww_data::characters::{SKILL_MAX_PLANNING_PER_MILLE, SKILL_PLANNING_SPEED_PER_CENT, skill_attack_bonus, skill_defense_bonus};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_logistics::lots::BatchModel;
use aoww_save::Bin;
use aoww_script::Script;
pub use aoww_tactics::border_war::{BorderWarEnd, DAILY_SHIFT, DEFAULT_COMBAT_WIDTH, PLANNING_CARRY_POINT, SCALE};
use aoww_tactics::land_tactics_runtime::{
    BattleContext, BattleTacticModifiers, BattleTacticSnapshot, BattleTacticState, SideContext, TACTIC_SWAP_FREQUENCY_HOURS,
    TacticStateStore, Ternary, current_modifiers, resolve_round,
};
use aoww_tactics::template_terrain::LAND_TERRAINS;
use aoww_types::{CountryId, NONE, Pairs};
pub use aoww_world::state::border_war::{BorderInjuredUnit, BorderPlanningCarry, BorderWar, BorderWarSide};
use aoww_world::state::division_template::{DivProfile, DivisionTemplate};
use aoww_world::types::{Division, DivisionKind};
use aoww_world::{FULL, KINDS, NO_HOP, Static, World, template_of};
use std::collections::{BTreeMap, HashMap};

mod hour_and_state;
pub use hour_and_state::*;

#[derive(Default)]
struct BorderTacticFacts {
    units: std::collections::BTreeSet<String>,
    missing_template: bool,
    recon: f64,
    hardness: f64,
    artillery_ratio: f64,
    width: f64,
    reserves: bool,
}

/// The script publishes a count, not the closed engine's choice of provinces.
/// Prefer the nearest land graph distance to the opposing state; equal
/// distances use province ID. Non-neighbouring scripted states remain legal.
fn border_war_battlefield(st: &Static, n_provinces: usize, state: u32, opposing: u32, count: u32) -> Vec<u32> {
    let mut distance = vec![u32::MAX; n_provinces];
    let mut queue = std::collections::VecDeque::new();
    if let Some(st_opp) = st.states.get(opposing as usize) {
        for &p in &st_opp.provinces {
            if st.land.get(p as usize).copied().unwrap_or(false)
                && let Some(d_slot) = distance.get_mut(p as usize)
            {
                *d_slot = 0;
                queue.push_back(p);
            }
        }
    }
    while let Some(p) = queue.pop_front() {
        let next = distance.get(p as usize).copied().unwrap_or(u32::MAX).saturating_add(1);
        for &q in st.map.neighbors(p as usize) {
            if st.land.get(q as usize).copied().unwrap_or(false)
                && let Some(d_slot) = distance.get_mut(q as usize)
                && *d_slot == u32::MAX
            {
                *d_slot = next;
                queue.push_back(q);
            }
        }
    }
    let mut provinces: Vec<_> = st
        .states
        .get(state as usize)
        .into_iter()
        .flat_map(|s| s.provinces.iter().copied())
        .filter(|&p| st.land.get(p as usize).copied().unwrap_or(false))
        .collect();
    provinces.sort_by_key(|&p| (distance.get(p as usize).copied().unwrap_or(u32::MAX), p));
    provinces.truncate(count as usize);
    provinces.sort_unstable();
    provinces
}

/// The border war of these two states (either way round). Vanilla scripts sometimes name
/// one state twice (`attacker = X defender = X`): then the war that state is in.
fn border_war_index(border_wars: &[BorderWar], a: u32, d: u32) -> Option<usize> {
    border_wars.iter().position(|w| {
        (w.attacker.state, w.defender.state) == (a, d)
            || (w.attacker.state, w.defender.state) == (d, a)
            || (a == d && (w.attacker.state == a || w.defender.state == a))
    })
}

/// Whole-division class traits use the template's existing class. Explicit
/// sub-unit modifiers use the share of matching line battalions; the exact
/// closed-engine aggregation of mixed templates remains unverified.
fn border_war_unit_factor(templates: &[Vec<DivisionTemplate>], d: &Division, mods: &BTreeMap<String, f64>, attack: bool) -> f64 {
    let category = match d.kind {
        DivisionKind::Armor => aoww_tactics::border_war::BorderUnitCategory::Armor,
        DivisionKind::Motorized => aoww_tactics::border_war::BorderUnitCategory::Motorized,
        _ => aoww_tactics::border_war::BorderUnitCategory::Infantry,
    };
    if let Some(template) = template_of(templates, d) {
        let units = template.sub_units();
        let count = template.battalion_counts().iter().map(|&n| n as u32).sum::<u32>().max(1);
        aoww_tactics::border_war::border_war_unit_factor(category, &units, template.artillery_battalions, count, mods, attack)
    } else {
        aoww_tactics::border_war::border_war_unit_factor(category, &[], 0, 1, mods, attack)
    }
}

/// Original `leader_score` conditions are evaluated with THIS = character
/// and the invoking country as ROOT. Highest positive score wins, then
/// stable catalog id; that deterministic choice is an engine estimate.
pub fn select_border_war_leader(
    w: &World,
    host: &dyn LandHost,
    country: CountryId,
    score: Option<&Script>,
    root: CountryId,
) -> Option<u32> {
    let mut best: Option<(f64, u32)> = None;
    for character in 0..aoww_types::cast::to_u32(w.people.character_data.characters.len()) {
        if !border_war_leader_valid(w, host, country, character)
            || w.war.conflicts.border_wars.iter().any(|w| w.attacker.leader == Some(character) || w.defender.leader == Some(character))
        {
            continue;
        }
        let mut value = match score.and_then(|s| s.get("base").or_else(|| s.get("factor"))) {
            Some(v) => match v.as_f64().filter(|n| n.is_finite()) {
                Some(n) => n,
                None => continue,
            },
            None => 1.0,
        };
        if let Some(score) = score {
            for modifier in score.items.iter().filter(|i| i.key.as_deref() == Some("modifier")).filter_map(|i| i.value.as_block()) {
                let conditions = Script {
                    items: modifier.items.iter().filter(|i| !matches!(i.key.as_deref(), Some("add" | "factor"))).cloned().collect(),
                };
                if host.character_scope_trigger(w, &conditions, root, character) != Some(true) {
                    continue;
                }
                // An explicit unknown/nonfinite numeric operand does not
                // silently acquire an identity value.
                let add = modifier.get("add").map(|v| v.as_f64().filter(|n| n.is_finite()));
                let factor = modifier.get("factor").map(|v| v.as_f64().filter(|n| n.is_finite()));
                if matches!(add, Some(None)) || matches!(factor, Some(None)) {
                    value = f64::NAN;
                    break;
                }
                if let Some(Some(add)) = add {
                    value += add;
                }
                if let Some(Some(factor)) = factor {
                    value *= factor;
                }
            }
        }
        if value.is_finite() && value > 0.0 && best.is_none_or(|b| value > b.0) {
            best = Some((value, character));
        }
    }
    best.map(|b| b.1)
}

/// `is_border_war` in the selected character's scope.
pub fn character_in_border_war(w: &World, host: &dyn LandHost, character: u32) -> bool {
    w.war.conflicts.border_wars.iter().any(|bw| {
        [&bw.attacker, &bw.defender]
            .into_iter()
            .any(|s| s.leader == Some(character) && border_war_leader_valid(w, host, CountryId(s.country), character))
    })
}

/// `start_border_war`: refused when a state is missing, the two have one owner, or either
/// state is already in a border war.
pub fn start_border_war(w: &mut World, host: &dyn LandHost, mut war: BorderWar) -> bool {
    let n = aoww_types::cast::to_u32(w.st.states.len());
    let (a, d) = (war.attacker.state, war.defender.state);
    if a >= n || d >= n || a == d || state_has_border_war(w, a) || state_has_border_war(w, d) {
        return false;
    }
    war.attacker.country = w.state_owner.get(a as usize).map_or(NONE, |c| c.raw());
    war.defender.country = w.state_owner.get(d as usize).map_or(NONE, |c| c.raw());
    if war.attacker.country == war.defender.country || war.attacker.country == NONE || war.defender.country == NONE {
        return false;
    }
    if !w.alive.get(war.attacker.country as usize).copied().unwrap_or(false)
        || !w.alive.get(war.defender.country as usize).copied().unwrap_or(false)
        || war.attacker.num_provinces == 0
        || war.defender.num_provinces == 0
        || war.attacker.dig_in < 0
        || war.defender.dig_in < 0
        || war.attacker.terrain < 0
        || war.defender.terrain < 0
    {
        return false;
    }
    war.attacker.battle_provinces = border_war_battlefield(&w.st, w.controller.len(), a, d, war.attacker.num_provinces);
    war.defender.battle_provinces = border_war_battlefield(&w.st, w.controller.len(), d, a, war.defender.num_provinces);
    if war.attacker.battle_provinces.is_empty() || war.defender.battle_provinces.is_empty() {
        return false;
    }
    war.tactics = None;
    war.balance = 0;
    war.started = w.day;
    war.last_resolved_hour = Some(host.military_hour(w));
    war.org_damage_carry = [0; 2];
    war.strength_damage_carry = [0; 2];
    war.planning_carry.clear();
    war.attacker.empty_days = 0;
    war.defender.empty_days = 0;
    for side in [&mut war.attacker, &mut war.defender] {
        side.injured.clear();
        side.leader = side.leader.filter(|&leader| {
            border_war_leader_valid(w, host, CountryId(side.country), leader) && !character_in_border_war(w, host, leader)
        });
    }
    if war.combat_width == 0 {
        war.combat_width = DEFAULT_COMBAT_WIDTH;
    }
    w.war.conflicts.border_wars.push(war);
    true
}

/// `set_border_war_data`: the attacker's and defender's combat modifiers and the width.
pub fn set_border_war_data(
    w: &mut World,
    a: u32,
    d: u32,
    attacker_modifier: Option<i32>,
    defender_modifier: Option<i32>,
    width: Option<u32>,
) -> bool {
    let Some(i) = border_war_index(&w.war.conflicts.border_wars, a, d) else { return false };
    let Some(bw) = w.war.conflicts.border_wars.get_mut(i) else { return false };
    if let Some(m) = attacker_modifier {
        bw.attacker.modifier = m;
    }
    if let Some(m) = defender_modifier {
        bw.defender.modifier = m;
    }
    if let Some(x) = width.filter(|&x| x > 0) {
        bw.combat_width = x;
    }
    true
}

/// Ends a border war: the winner's `on_win` and the loser's `on_lose` events fire (each in
/// its country), and unless `change_state_after_war = no` the winner takes the loser's
/// state. A cancel fires both `on_cancel` events unless told not to.
pub fn end_border_war(world: &mut World, host: &dyn LandHost, a: u32, d: u32, end: BorderWarEnd) -> bool {
    let Some(i) = border_war_index(&world.war.conflicts.border_wars, a, d) else { return false };
    let w = world.war.conflicts.border_wars.remove(i);
    let fire = |world: &mut World, c: u16, from: u16, event: &str| {
        if !event.is_empty() && world.alive.get(c as usize) == Some(&true) {
            fire_event_now(world, event, c, from);
        }
    };
    match end {
        BorderWarEnd::Cancel { events } => {
            if events {
                fire(world, w.attacker.country, w.defender.country, &w.attacker.on_cancel);
                fire(world, w.defender.country, w.attacker.country, &w.defender.on_cancel);
            }
        }
        BorderWarEnd::AttackerWins | BorderWarEnd::DefenderWins => {
            let (win, lose) = if end == BorderWarEnd::AttackerWins { (&w.attacker, &w.defender) } else { (&w.defender, &w.attacker) };
            if w.change_state
                && world.state_owner.get(lose.state as usize).map(|c| c.raw()) == Some(lose.country)
                && world.alive.get(win.country as usize).copied().unwrap_or(false)
            {
                host.transfer_state(world, lose.state as usize, CountryId(win.country));
            }
            fire(world, win.country, lose.country, &win.on_win);
            fire(world, lose.country, win.country, &lose.on_lose);
        }
    }
    true
}

/// Daily: wars whose states changed hands or whose owners are gone or at war with each
/// other are cancelled (no events); the others fight a day, and end in victory once past
/// `minimum_duration_in_days` at `BORDER_WAR_VICTORY` balance, or when one side has kept no
/// troops there for `BORDER_WAR_WIN_DAYS_AGAINST_EMPTY_OPPONENTS` days. The side behind loses
/// organisation each day: `BORDER_WAR_ATTRITION_FACTOR` x the balance (and a tenth of that in
/// strength; engine estimate).
pub fn tick_border_wars(w: &mut World, host: &dyn LandHost) {
    let start = w.day as u64 * 24;
    for hour in start + 1..=start + 24 {
        tick_border_wars_hour(w, host, hour);
    }
}

/// The border war between these two states (either way round), if any.
pub fn border_war_between(world: &World, a: u32, b: u32) -> Option<&BorderWar> {
    world
        .war
        .conflicts
        .border_wars
        .iter()
        .find(|w| (w.attacker.state, w.defender.state) == (a, b) || (w.attacker.state, w.defender.state) == (b, a))
}

/// `has_border_war` of a state.
pub fn state_has_border_war(world: &World, s: u32) -> bool {
    world.war.conflicts.border_wars.iter().any(|w| w.attacker.state == s || w.defender.state == s)
}

/// `has_border_war` of a country.
pub fn country_has_border_war(world: &World, c: u16) -> bool {
    world.war.conflicts.border_wars.iter().any(|w| w.attacker.country == c || w.defender.country == c)
}

/// `has_border_war_with` from a country: one against `target`'s country; from a state: one
/// of the state against `target`'s.
pub fn has_border_war_with(world: &World, c: u16, target: u16) -> bool {
    world
        .war
        .conflicts
        .border_wars
        .iter()
        .any(|w| (w.attacker.country, w.defender.country) == (c, target) || (w.attacker.country, w.defender.country) == (target, c))
}

/// Recruited land generals are eligible; an ordinary army, army group or
/// another border war reserves its own commander. Selection does not
/// overwrite the player's existing army assignments.
fn border_war_leader_valid(w: &World, host: &dyn LandHost, country: CountryId, character: u32) -> bool {
    host.army_leader_available(w, country, character)
        && w.people.character_data.characters.get(character as usize).is_some_and(|c| {
            c.leader.as_ref().is_some_and(|l| l.rank == "corps_commander")
                && w.people.characters.get(country.index()).is_some_and(|r| r.contains(&c.id))
        })
        && !w.army_command.armies.iter().any(|a| a.general == Some(character))
        && !w.army_command.army_groups.iter().any(|g| g.marshal == Some(character))
}

/// Queues event `id` for country `c` the next day, with `from` as FROM (as `country_event`
/// does from a script run by `from`).
pub fn fire_event_now(w: &mut World, id: &str, c: u16, from: u16) {
    if let Some(event) = w.st.events.index_of(id) {
        let day = w.day + 1;
        w.event_queue.queue_event(day, event, c, from);
    }
}

pub fn border_war_traits(w: &World, host: &dyn LandHost, side: &BorderWarSide) -> Vec<String> {
    let Some(ch) = side.leader.filter(|&ch| border_war_leader_valid(w, host, CountryId(side.country), ch)) else {
        return Vec::new();
    };
    host.unit_leader_active_trait_names(w, ch).into_iter().map(str::to_owned).collect()
}

fn border_war_modifiers(w: &World, host: &dyn LandHost, side: &BorderWarSide) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    for name in border_war_traits(w, host, side) {
        if let Some(trait_def) = w.st.border_war_traits.traits.get(&name) {
            for (key, value) in &trait_def.modifiers {
                *out.entry(key.clone()).or_default() += value;
            }
        }
    }
    out
}

/// Status traits alter skill bonuses, without removing a recruited leader's
/// assignment or inventing a replacement commander.
fn border_war_skill_bonus_factor(w: &World, host: &dyn LandHost, side: &BorderWarSide) -> f64 {
    (1.0 + border_war_traits(w, host, side)
        .iter()
        .filter_map(|name| w.st.border_war_traits.traits.get(name))
        .map(|t| t.personal_modifiers.get("skill_bonus_factor").copied().unwrap_or(0.0))
        .sum::<f64>())
    .max(0.0)
}

fn border_war_participates(w: &World, host: &dyn LandHost, side: &BorderWarSide, d: &Division) -> bool {
    d.owner == side.country
        && d.strength > 0
        && d.org > 0
        && side.injured.binary_search_by_key(&d.id, |r| r.division).is_err()
        && w.army_command.front_line.binary_search(&d.id).is_err()
        && !host.division_at_sea(w, d.id)
        && host.state_of_province(w, d.loc) == Some(side.state as usize)
        && (side.battle_provinces.is_empty()
            || (side.battle_provinces.binary_search(&d.loc).is_ok() && w.controller.get(d.loc as usize) == Some(&CountryId(side.country))))
}

/// Supply demand hook: selected corps logistics affect actual local demand,
/// not a synthetic reduction of the division's recorded supply shortage.
pub fn border_war_supply_factor(w: &World, host: &dyn LandHost, division: u32) -> f64 {
    if w.war.conflicts.border_wars.is_empty() {
        return 1.0;
    }
    let Some(d) = w.divisions.iter().find(|d| d.id == division) else { return 1.0 };
    for war in &w.war.conflicts.border_wars {
        for side in [&war.attacker, &war.defender] {
            if side.battle_provinces.is_empty() || !border_war_participates(w, host, side, d) {
                continue;
            }
            let skill = side
                .leader
                .filter(|&ch| border_war_leader_valid(w, host, CountryId(side.country), ch))
                .and_then(|ch| host.leader_stats(w, ch))
                .map_or(0, |s| s[3]);
            let mods = border_war_modifiers(w, host, side);
            // common/unit_leader/00_logistics_skills.txt: corps -0.025/skill.
            return (1.0 - 0.025 * skill as f64 * border_war_skill_bonus_factor(w, host, side)
                + mods.get("supply_consumption_factor").copied().unwrap_or(0.0))
            .max(0.0);
        }
    }
    1.0
}

pub fn border_war_dig_in_modifiers(w: &World, host: &dyn LandHost, division: u32) -> (f64, f64, f64) {
    if w.war.conflicts.border_wars.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let Some(d) = w.divisions.iter().find(|d| d.id == division) else { return (0.0, 0.0, 0.0) };
    for war in &w.war.conflicts.border_wars {
        for side in [&war.attacker, &war.defender] {
            if side.battle_provinces.is_empty() || !border_war_participates(w, host, side, d) {
                continue;
            }
            let mods = border_war_modifiers(w, host, side);
            let get = |key: &str| mods.get(key).copied().unwrap_or(0.0);
            return (get("max_dig_in"), get("max_dig_in_factor"), get("dig_in_speed_factor"));
        }
    }
    (0.0, 0.0, 0.0)
}

/// The legacy wrapper is retained for old-format battles and focused queries.
pub fn border_war_power(w: &World, host: &dyn LandHost, side: &BorderWarSide, width: u32) -> (f64, Vec<usize>) {
    border_war_power_in(w, host, side, width, true, &[], 1.0, &[])
}

pub fn border_war_power_in(
    world: &World,
    host: &dyn LandHost,
    side: &BorderWarSide,
    width: u32,
    attacking: bool,
    enemy_provinces: &[u32],
    tactic_damage: f64,
    enemy_fighting: &[usize],
) -> (f64, Vec<usize>) {
    let stats = side
        .leader
        .filter(|&leader| border_war_leader_valid(world, host, CountryId(side.country), leader))
        .and_then(|leader| host.leader_stats(world, leader));
    let skill_factor = border_war_skill_bonus_factor(world, host, side);
    let attack_skill = stats.map_or(0.0, |s| skill_attack_bonus(s[0]) as f64 / 1000.0 * skill_factor);
    let defense = stats.map_or(1.0, |s| 1.0 + skill_defense_bonus(s[1]) as f64 / 1000.0 * skill_factor);
    let detailed = !side.battle_provinces.is_empty();
    let mods = if detailed { border_war_modifiers(world, host, side) } else { Default::default() };
    let get = |key: &str| mods.get(key).copied().unwrap_or(0.0);
    let names = if detailed { border_war_traits(world, host, side) } else { Vec::new() };
    let mut units: Vec<(f64, f32, usize)> = world
        .divisions
        .iter()
        .enumerate()
        .filter(|(_, d)| border_war_participates(world, host, side, d))
        .map(|(i, d)| {
            let combat = host.division_combat(world, d);
            let p = combat.as_ref().map_or_else(|| DivProfile::fallback(d.kind), |c| c.profile);
            let mut attack = 1.0 + attack_skill;
            let mut defense = defense;
            if detailed {
                attack += d.planning.max(0) as f64 / 1000.0 + get("attack") + get("army_attack_factor");
                defense += get("defence") + get("army_defence_factor");
                let province = if attacking {
                    let (x, y) = world.st.map.centroid.get(d.loc as usize).copied().unwrap_or((0.0, 0.0));
                    enemy_provinces
                        .iter()
                        .copied()
                        .min_by(|&a, &b| {
                            let dist = |p: u32| {
                                let (px, py) = world.st.map.centroid.get(p as usize).copied().unwrap_or((0.0, 0.0));
                                (px - x).powi(2) + (py - y).powi(2)
                            };
                            dist(a).total_cmp(&dist(b)).then(a.cmp(&b))
                        })
                        .unwrap_or(d.loc)
                } else {
                    d.loc
                } as usize;
                let terrain = world.st.prov_terrain.get(province).copied().unwrap_or(0) as usize;
                let mut terrain_attack =
                    if attacking { 100.0 / world.st.terrain_defense.get(province).copied().unwrap_or(1).max(1) as f64 - 1.0 } else { 0.0 };
                let mut terrain_defense = 0.0;
                if let Some(c) = combat.as_ref()
                    && terrain < LAND_TERRAINS.len()
                {
                    terrain_attack += c.terrain_attack.get(terrain).copied().unwrap_or(0) as f64 / 100.0;
                    terrain_defense += c.terrain_defense.get(terrain).copied().unwrap_or(0) as f64 / 100.0;
                }
                let prov_terrain_name = world.st.map.defs.get(province).map(|def| def.terrain.as_str()).unwrap_or("");
                for name in &names {
                    if let Some(t) = world.st.border_war_traits.traits.get(name).and_then(|t| t.terrain.get(prov_terrain_name)) {
                        terrain_attack += t.attack;
                        terrain_defense += t.defense;
                    }
                }
                if terrain_attack < 0.0 {
                    terrain_attack *= (1.0 - get("terrain_penalty_reduction")).clamp(0.0, 1.0);
                }
                let terrain_factor = side.terrain as f64 / 1000.0;
                // Engine rule: special situations use the selected physical
                // border battlefield and its existing terrain_factor scope.
                let fort = world.buildings.land_forts.get(province).copied().unwrap_or(0) as f64;
                if attacking {
                    if let Some(class) = world.st.defines.river_class(world.st.map.river_index(d.loc, aoww_types::cast::to_u32(province))) {
                        let river_atk = world.st.defines.river_attack.get(class).copied().unwrap_or(0.0) as f64;
                        attack *=
                            (1.0 + terrain_factor * (river_atk + combat.as_ref().map_or(0.0, |c| c.special.river_attack as f64))).max(0.0);
                    }
                    if fort > 0.0 {
                        let penalty = (fort * world.st.defines.land_fort_attack_penalty as f64)
                            .min(world.st.defines.land_fort_max_penalty as f64)
                            / 100.0;
                        attack *= (1.0 - terrain_factor * penalty).max(0.0);
                        attack *= (1.0 + terrain_factor * combat.as_ref().map_or(0.0, |c| c.special.fort_attack as f64)).max(0.0);
                    }
                } else if let Some(c) = combat.as_ref() {
                    // Only the opposing side's actual frontage-selected units,
                    // already filtered by border_war_participates, can create
                    // a river battle. Injured/reserve/third-country units do not.
                    if enemy_fighting.iter().filter_map(|&i| world.divisions.get(i)).any(|enemy| {
                        world.st.defines.river_class(world.st.map.river_index(enemy.loc, aoww_types::cast::to_u32(province))).is_some()
                    }) {
                        defense *= (1.0 + terrain_factor * c.special.river_defense as f64).max(0.0);
                    }
                    if fort > 0.0 {
                        defense *= (1.0 + terrain_factor * c.special.fort_defense as f64).max(0.0);
                    }
                }
                attack *= (1.0 + terrain_factor * terrain_attack).max(0.0);
                defense *= (1.0 + terrain_factor * terrain_defense).max(0.0);
                // A factor of zero removes the modifier, retaining neutral base power.
                if !attacking {
                    defense *= (1.0 + side.dig_in as f64 / 1000.0 * d.entrenchment as f64 / 100.0).max(0.0);
                }
                let lack = d.supply_lack.min(1000) as f64 / 1000.0 * (1.0 + get("out_of_supply_factor")).max(0.0);
                let df = &world.st.defines;
                let country = world.countries.country_mods.get(d.owner.index()).copied().unwrap_or_default();
                let tech_soft = world.research.tech_soft_attack.get(d.owner.index()).copied().unwrap_or(0.0) as f64;
                let tech_def = world.research.tech_defense.get(d.owner.index()).copied().unwrap_or(0.0) as f64;
                attack *= (1.0 + tech_soft + country.army_attack as f64).max(0.0);
                defense *= (1.0 + tech_def + country.army_defence as f64).max(0.0);
                let (supply_attack, supply_defense) = if attacking {
                    (df.combat_supply_lack_attacker_attack, df.combat_supply_lack_attacker_defend)
                } else {
                    (df.combat_supply_lack_defender_attack, df.combat_supply_lack_defender_defend)
                };
                attack *= (1.0 + supply_attack as f64 * lack).max(0.0)
                    * border_war_unit_factor(&world.training_state.templates, d, &mods, true)
                    * tactic_damage.max(0.0);
                defense *= (1.0 + supply_defense as f64 * lack).max(0.0)
                    * border_war_unit_factor(&world.training_state.templates, d, &mods, false);
                let experience = experience_multiplier(d.exp, &df.unit_exp_levels, df.experience_combat_factor) as f64;
                attack *= experience;
                defense *= experience;
            }
            let power = ((p.soft_attack + p.hard_attack + p.breakthrough) as f64 * attack.max(0.0) + p.defense as f64 * defense.max(0.0))
                * d.strength as f64
                / FULL as f64
                * (0.5 + 0.5 * (d.org.clamp(0, FULL) as f64 / FULL as f64));
            (power, p.width.max(1.0), i)
        })
        .collect();
    units.sort_by(|a, b| {
        let id_a = world.divisions.get(a.2).map_or(0, |d| d.id);
        let id_b = world.divisions.get(b.2).map_or(0, |d| d.id);
        b.0.total_cmp(&a.0).then(id_a.cmp(&id_b))
    });
    let (mut used, mut total, mut fighting) = (0.0f32, 0.0f64, Vec::new());
    for (power, w, i) in units {
        if (!detailed && used + w > width as f32 && !fighting.is_empty()) || (detailed && used >= width as f32) {
            break;
        }
        used += w;
        total += power;
        fighting.push(i);
    }
    if detailed && used > width as f32 && width > 0 {
        let df = &world.st.defines;
        let over = ((used - width as f32) / width as f32 * df.over_width_penalty).min(df.over_width_penalty_max);
        total *= (1.0 - over as f64).max(0.0);
    }
    (total * (1.0 + side.modifier as f64 / 1000.0).max(0.0), fighting)
}

fn border_tactic_facts(w: &World, host: &dyn LandHost, side: &BorderWarSide, fighting: &[usize]) -> BorderTacticFacts {
    let mut facts = BorderTacticFacts::default();
    let mut battalions = 0u32;
    let mut artillery = 0u32;
    let country = host.country_sub_unit_modifiers(w, CountryId(side.country));
    for &i in fighting {
        let Some(d) = w.divisions.get(i) else { continue };
        let p = host.division_combat(w, d).map_or_else(|| DivProfile::fallback(d.kind), |c| c.profile);
        facts.hardness += p.hardness as f64;
        facts.width += p.width as f64;
        if let Some(template) = template_of(&w.training_state.templates, d) {
            battalions += template.battalion_counts().iter().map(|&n| n as u32).sum::<u32>();
            artillery += template.artillery_battalions as u32;
            for (name, count) in template.sub_units() {
                if count == 0 {
                    continue;
                }
                facts.units.insert(name.to_owned());
                if let Some(unit) = w.st.unit_data.get(name) {
                    let extra = country.get(name).map_or(0.0, |m| m.recon)
                        + unit.categories.iter().map(|cat| country.get(cat).map_or(0.0, |m| m.recon)).sum::<f32>();
                    facts.recon = facts.recon.max((unit.recon + extra) as f64);
                }
            }
        } else {
            facts.missing_template = true;
        }
    }
    facts.hardness /= fighting.len().max(1) as f64;
    facts.artillery_ratio = artillery as f64 / battalions.max(1) as f64;
    facts.reserves = w.divisions.iter().enumerate().any(|(i, d)| border_war_participates(w, host, side, d) && !fighting.contains(&i));
    let mods = border_war_modifiers(w, host, side);
    let entrenched = fighting.iter().filter_map(|&i| w.divisions.get(i)).all(|d| d.entrenchment > 0);
    let recon = mods.get("recon_factor").copied().unwrap_or(0.0)
        + if entrenched { mods.get("recon_factor_while_entrenched").copied().unwrap_or(0.0) } else { 0.0 };
    facts.recon *= (1.0 + recon).max(0.0);
    facts
}

/// Live division facts are refreshed every hour. The persistent tactic
/// clock only selects a new tactic at the native reselection deadline.
fn border_war_tactic_modifiers(
    w: &World,
    host: &dyn LandHost,
    war: &BorderWar,
    fa: &[usize],
    fd: &[usize],
    state: &mut Option<BattleTacticState>,
    hour: u64,
) -> BattleTacticModifiers {
    if war.attacker.battle_provinces.is_empty() || w.st.land_tactics.tactics.is_empty() {
        return Default::default();
    }
    let a = border_tactic_facts(w, host, &war.attacker, fa);
    let d = border_tactic_facts(w, host, &war.defender, fd);
    let at = border_war_traits(w, host, &war.attacker);
    let dt = border_war_traits(w, host, &war.defender);
    let at: Vec<_> = at.iter().map(String::as_str).collect();
    let dt: Vec<_> = dt.iter().map(String::as_str).collect();
    let au = crate::land_tactics::unlocked_tactics(w, war.attacker.country);
    let du = crate::land_tactics::unlocked_tactics(w, war.defender.country);
    let unlock_a = |name: &str| if au.contains(name) { Ternary::True } else { Ternary::False };
    let unlock_d = |name: &str| if du.contains(name) { Ternary::True } else { Ternary::False };
    let units_a = |name: &str| {
        if a.units.contains(name) {
            Ternary::True
        } else if a.missing_template {
            Ternary::Unknown("missing border division template".into())
        } else {
            Ternary::False
        }
    };
    let units_d = |name: &str| {
        if d.units.contains(name) {
            Ternary::True
        } else if d.missing_template {
            Ternary::Unknown("missing border division template".into())
        } else {
            Ternary::False
        }
    };
    let unknown = |name: &str| Ternary::Unknown(format!("border combat modifier {name} is not modelled"));
    let Some(&province) = war.defender.battle_provinces.first() else {
        return Default::default();
    };
    let mut state_value = state.take().unwrap_or_else(|| BattleTacticState {
        attacker_country: war.attacker.country,
        defender_country: war.defender.country,
        ..Default::default()
    });
    let mut average = BattleTacticModifiers::default();
    for hour in hour..hour.saturating_add(1) {
        let ctx = BattleContext {
            battle_key: province,
            hour,
            phase: state_value.phase.clone(),
            terrain: w.st.map.defs.get(province as usize).map_or("", |def| def.terrain.as_str()),
            province_vp: host.vp_of(w, province as usize) as f64,
            has_combat_modifier: &unknown,
            attacker: SideContext {
                country: war.attacker.country,
                tag: w.st.tags.get(war.attacker.country as usize).map_or("", String::as_str),
                is_attacker: true,
                commander_skill: war
                    .attacker
                    .leader
                    .filter(|&ch| border_war_leader_valid(w, host, CountryId(war.attacker.country), ch))
                    .map_or(0.0, |ch| host.leader_level(w, ch) as f64),
                commander_traits: &at,
                recon_advantage: a.recon > d.recon,
                hardness: a.hardness,
                artillery_ratio: a.artillery_ratio,
                has_reserves: a.reserves,
                frontage_full: a.width >= war.combat_width as f64,
                has_tactic: &unlock_a,
                has_unit_type: &units_a,
                preferred_tactic: None,
                preferred_tactic_factor: 0.0,
            },
            defender: SideContext {
                country: war.defender.country,
                tag: w.st.tags.get(war.defender.country as usize).map_or("", String::as_str),
                is_attacker: false,
                commander_skill: war
                    .defender
                    .leader
                    .filter(|&ch| border_war_leader_valid(w, host, CountryId(war.defender.country), ch))
                    .map_or(0.0, |ch| host.leader_level(w, ch) as f64),
                commander_traits: &dt,
                recon_advantage: d.recon > a.recon,
                hardness: d.hardness,
                artillery_ratio: d.artillery_ratio,
                has_reserves: d.reserves,
                frontage_full: d.width >= war.combat_width as f64,
                has_tactic: &unlock_d,
                has_unit_type: &units_d,
                preferred_tactic: None,
                preferred_tactic_factor: 0.0,
            },
        };
        // The shared runtime retries immediately when a side has no pick.
        // Border summary selection still follows the persisted 12-hour
        // schedule, including locked/Unknown-only candidate pools.
        let mods = if state_value.rounds == 0 || ctx.hour >= state_value.next_reselect_hour {
            resolve_round(&w.st.land_tactics, &mut state_value, &ctx).modifiers
        } else {
            current_modifiers(&w.st.land_tactics, &state_value).0
        };
        average.attacker_damage += mods.attacker_damage;
        average.defender_damage += mods.defender_damage;
        average.combat_width += mods.combat_width;
        average.attacker_org_damage += mods.attacker_org_damage;
        average.defender_org_damage += mods.defender_org_damage;
    }
    *state = Some(state_value);
    average
}
