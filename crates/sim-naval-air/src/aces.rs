//! Air aces: pilots of note that fly with one of their country's air wings and improve it.
//! Scripts add them (`add_ace`); air combat makes new ones from wings that shoot planes down
//! and kills them in wings that lose planes (`NAir.ACE_*`). See docs/air.md#air-aces.
use crate::{Bin, NavalAirHost};
use aoww_air_combat::sortie_planes;
use aoww_types::CountryId;
use aoww_types::rng::Stream;
use aoww_world::World;
pub use aoww_world::state::aces::Ace;
use aoww_world::types::AirWingType;

/// The wing type an ace kind's plane types fly in: fighters (`fighter`, `heavy_fighter`,
/// `interceptor`), close support (`cas`, `tactical_bomber`, `naval_bomber`) or strategic bombers.
fn wing_type_of(types: &[String]) -> Option<AirWingType> {
    types.iter().find_map(|t| match t.as_str() {
        "fighter" | "heavy_fighter" | "interceptor" => Some(AirWingType::Fighter),
        "cas" | "tactical_bomber" | "naval_bomber" => Some(AirWingType::CAS),
        "strategic_bomber" => Some(AirWingType::StrategicBomber),
        _ => None,
    })
}

/// A fixed roll in 0..1 from the system's stream, the day and two keys: the same game makes the same aces.
pub fn roll(stream: Stream, day: u32, a: u64, b: u64) -> f64 {
    aoww_types::rng::unit(stream, &[u64::from(day), a, b])
}

/// A wing that flew in today's air combat: its zone, owner, type and planes before and after.
#[derive(Clone, Copy, Debug)]
pub struct Sortie {
    pub wing: u32,
    pub owner: u16,
    pub zone: u16,
    pub wing_type: AirWingType,
    pub flown: u32,
    pub before: u32,
}

/// What an ace adds to its wing's air combat numbers: attack, agility and speed factors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AceBonus {
    pub attack: f64,
    pub agility: f64,
    pub speed: f64,
}

impl Default for AceBonus {
    fn default() -> Self {
        AceBonus { attack: 1.0, agility: 1.0, speed: 1.0 }
    }
}

/// The ace flying with wing `wing`, if any.
pub fn ace_of_wing(w: &World, wing: u32) -> Option<&Ace> {
    (wing != 0).then(|| w.air.air_service.aces.iter().find(|a| a.wing == wing)).flatten()
}

/// The bonus wing `wing` (of `count` planes) gets from its ace: each of the ace kind's
/// `air_attack_factor`, `air_agility_factor` and `air_maximum_speed_factor` x
/// `ACE_WING_SIZE` / planes (at most `ACE_WING_SIZE_MAX_BONUS`) x (1 + the owner's
/// `ace_effectiveness_factor` and `air_ace_bonuses_factor`). Its other keys (ground attack,
/// bombing, range, naval targeting) have no air combat number to act on here.
pub fn ace_bonus(w: &World, wing: u32, count: u32) -> AceBonus {
    let Some(ace) = ace_of_wing(w, wing) else { return AceBonus::default() };
    let Some(kind) = w.st.aces.kind(&ace.kind) else { return AceBonus::default() };
    let d = &w.st.defines;
    let size = (d.ace_wing_size as f64 / count.max(1) as f64).min(d.ace_wing_size_max_bonus as f64);
    let scale = size * (1.0 + w.countries.country_mods.get(ace.owner as usize).map_or(0.0, |m| m.ace_effectiveness as f64)).max(0.0);
    let mut b = AceBonus::default();
    for (key, v) in &kind.effect {
        let f = match key.as_str() {
            "air_attack_factor" => &mut b.attack,
            "air_agility_factor" => &mut b.agility,
            "air_maximum_speed_factor" => &mut b.speed,
            _ => continue,
        };
        *f += *v as f64 * scale;
    }
    b
}

/// `add_ace = { name surname callsign type }`: an ace of kind `type` for `owner`, flying with
/// its largest wing of the kind's type that has none.
pub fn add_ace(w: &mut World, owner: CountryId, name: &str, surname: &str, callsign: &str, kind: &str) -> bool {
    if owner.index() >= w.st.n_countries || w.alive.get(owner.index()) != Some(&true) || w.st.aces.kind(kind).is_none() {
        return false;
    }
    let id = w.air.air_service.aces.iter().map(|a| a.id).max().unwrap_or(0) + 1;
    let wing = free_wing_for(w, owner, kind).unwrap_or(0);
    w.air.air_service.aces.push(Ace {
        id,
        owner: owner.raw(),
        name: name.to_owned(),
        surname: surname.to_owned(),
        callsign: callsign.to_owned(),
        kind: kind.to_owned(),
        wing,
    });
    true
}

/// `owner`'s largest wing of the type `kind` flies that has no ace (lowest id on a tie).
fn free_wing_for(world: &World, owner: CountryId, kind: &str) -> Option<u32> {
    let t = wing_type_of(&world.st.aces.kind(kind)?.types)?;
    world
        .air
        .wings
        .iter()
        .filter(|w| w.owner == owner && w.wing_type == t && w.count > 0 && ace_of_wing(world, w.id).is_none())
        .max_by_key(|w| (w.count, std::cmp::Reverse(w.id)))
        .map(|w| w.id)
}

/// Daily: aces of countries gone leave; an ace whose wing is gone or changed hands moves to
/// another free wing of its type, or waits without one.
pub fn tick_aces(world: &mut World) {
    if world.air.air_service.aces.is_empty() {
        return;
    }
    let alive = &world.alive;
    world.air.air_service.aces.retain(|a| alive.get(a.owner as usize) == Some(&true));
    for i in 0..world.air.air_service.aces.len() {
        let Some(ace) = world.air.air_service.aces.get(i) else { continue };
        let (owner, wing) = (ace.owner, ace.wing);
        let flying = wing != 0 && world.air.wings.iter().any(|w| w.id == wing && w.owner == owner && w.count > 0);
        if !flying {
            let kind = ace.kind.clone();
            if let Some(ace_mut) = world.air.air_service.aces.get_mut(i) {
                ace_mut.wing = 0;
            }
            let next_wing = free_wing_for(world, CountryId(owner), &kind).unwrap_or(0);
            if let Some(ace_mut) = world.air.air_service.aces.get_mut(i) {
                ace_mut.wing = next_wing;
            }
        }
    }
}

/// The wings flying in today's air combat, before it is settled.
pub fn ace_sorties(world: &World) -> Vec<Sortie> {
    world
        .air
        .wings
        .iter()
        .filter_map(|w| {
            let zone = w.target_zone?;
            let flown = sortie_planes(w.count, w.mission_efficiency);
            (flown > 0 && (w.combat_role().is_some() || w.is_raiding_bomber()) && w.wing_type != AirWingType::Transport).then_some(Sortie {
                wing: w.id,
                owner: w.owner,
                zone,
                wing_type: w.wing_type,
                flown,
                before: w.count,
            })
        })
        .collect()
}

/// Accidents never count as enemy kills or combat ace promotions.
pub fn ace_accident_outcomes(w: &mut World, host: &dyn NavalAirHost, losses: &[(u32, u32)]) {
    let d = w.st.defines.clone();
    let deaths: Vec<_> = losses
        .iter()
        .filter_map(|&(wing, lost)| {
            let ace = ace_of_wing(w, wing)?;
            if lost == 0 {
                return None;
            }
            // The loss-based ace death rule is shared with combat, with a separate draw.
            let per_plane = ((d.ace_death_chance_base as f64 + d.ace_death_chance_planes as f64 * lost as f64) / 100.0).clamp(0.0, 1.0);
            let chance = 1.0 - (1.0 - per_plane).powf(lost as f64);
            (roll(Stream::AirAces, w.day, ace.id as u64, 0xACC1DEAD) < chance).then_some((ace.id, ace.owner))
        })
        .collect();
    for (id, owner) in deaths {
        if !w.air.air_service.aces.iter().any(|a| a.id == id) {
            continue;
        }
        w.air.air_service.aces.retain(|a| a.id != id);
        // The engine has country scopes only, so FROM is the affected owner.
        host.fire_on_action(w, "on_ace_killed_on_accident", CountryId(owner), owner);
    }
}

/// After air combat: in each zone where planes fell, a wing without an ace that shot some
/// down may make one (chance in percent: `ACE_EARN_CHANCE_BASE` + `_PLANES_MULT` x its share
/// of the enemy's losses, x 1 + `air_ace_generation_chance_factor`), of a kind for its type
/// picked by the kinds' `chance` weights and named from `common/names`; an ace in a wing that
/// lost planes may die (each plane lost: `ACE_DEATH_CHANCE_BASE` + `_PLANES_MULT` x planes
/// lost, percent), killed by an enemy ace when one flew there (`ACE_DEATH_BY_OTHER_ACE_
/// CHANCE`). The game's `on_ace_*` on-actions fire for the countries (FROM: the other side's
/// country; the engine has no ace scope).
pub fn ace_combat_outcomes(w: &mut World, host: &dyn NavalAirHost, sorties: &[Sortie]) {
    ace_combat_outcomes_checked(w, host, sorties, None);
}

pub fn ace_combat_outcomes_with_contacts(
    w: &mut World,
    host: &dyn NavalAirHost,
    sorties: &[Sortie],
    allows: &dyn Fn(u16, u16, u16) -> bool,
) {
    ace_combat_outcomes_checked(w, host, sorties, Some(allows));
}

fn ace_combat_outcomes_checked(
    world: &mut World,
    host: &dyn NavalAirHost,
    sorties: &[Sortie],
    allows: Option<&dyn Fn(u16, u16, u16) -> bool>,
) {
    if sorties.is_empty() {
        return;
    }
    let lost_of = |w: &World, s: &Sortie| s.before.saturating_sub(w.air.wings.iter().find(|x| x.id == s.wing).map_or(0, |x| x.count));
    let lost: Vec<u32> = sorties.iter().map(|s| lost_of(world, s)).collect();
    let mut zones: Vec<u16> = sorties.iter().map(|s| s.zone).collect();
    zones.sort_unstable();
    zones.dedup();
    let d = world.st.defines.clone();
    let mut promoted: Vec<(u16, AirWingType, u32)> = Vec::new();
    let mut deaths: Vec<(u32, u16, Option<u16>, bool)> = Vec::new();
    for z in zones {
        let here: Vec<usize> = sorties.iter().enumerate().filter(|(_, s)| s.zone == z).map(|(i, _)| i).collect();
        if here.iter().all(|&i| lost.get(i).copied().unwrap_or(0) == 0) {
            continue;
        }
        let at_war = |a: u16, b: u16| world.wars.at_war(a, b) && allows.is_none_or(|f| f(z, a, b));
        for &i in &here {
            let Some(s) = sorties.get(i) else { continue };
            let enemy_lost: u32 = here
                .iter()
                .filter(|&&j| sorties.get(j).is_some_and(|e| at_war(s.owner, e.owner)))
                .map(|&j| lost.get(j).copied().unwrap_or(0))
                .sum();
            let side_flown: u32 = here.iter().filter_map(|&j| sorties.get(j)).filter(|e| e.owner == s.owner).map(|e| e.flown).sum();
            let enemy_ace = here
                .iter()
                .filter_map(|&j| sorties.get(j))
                .find(|e| at_war(s.owner, e.owner) && ace_of_wing(world, e.wing).is_some())
                .map(|e| e.owner);
            let lost_i = lost.get(i).copied().unwrap_or(0);
            if let Some(ace) = ace_of_wing(world, s.wing) {
                if lost_i > 0 {
                    let per_plane =
                        ((d.ace_death_chance_base as f64 + d.ace_death_chance_planes as f64 * lost_i as f64) / 100.0).clamp(0.0, 1.0);
                    let p = 1.0 - (1.0 - per_plane).powi(aoww_types::cast::to_i32(lost_i));
                    if roll(Stream::AirAces, world.day, ace.id as u64, 0xDEAD) < p {
                        let by_ace =
                            enemy_ace.is_some() && roll(Stream::AirAces, world.day, ace.id as u64, 0xACE) < d.ace_death_by_other_ace as f64;
                        let enemy = here.iter().filter_map(|&j| sorties.get(j)).map(|e| e.owner).find(|&o| at_war(s.owner, o));
                        deaths.push((ace.id, s.owner, enemy_ace.or(enemy), by_ace));
                    }
                }
            } else if enemy_lost > 0 && side_flown > 0 {
                let kills = enemy_lost as f64 * s.flown as f64 / side_flown as f64;
                let chance = (d.ace_earn_chance_base as f64 + d.ace_earn_chance_planes as f64 * kills) / 100.0
                    * (1.0 + world.countries.country_mods.get(s.owner as usize).map_or(0.0, |m| m.ace_generation as f64)).max(0.0);
                if roll(Stream::AirAces, world.day, s.wing as u64, 0xA11) < chance {
                    promoted.push((s.owner, s.wing_type, s.wing));
                }
            }
        }
    }
    let dead_countries: std::collections::HashSet<u16> = deaths.iter().map(|&(_, o, _, _)| o).collect();
    for (id, owner, enemy, by_ace) in deaths {
        world.air.air_service.aces.retain(|a| a.id != id);
        let from = enemy.unwrap_or(owner);
        if by_ace {
            host.fire_on_action(world, "on_ace_killed_by_ace", CountryId(owner), from);
            host.fire_on_action(world, "on_ace_killed_other_ace", CountryId(from), owner);
            // wiki: on_aces_killed_each_other fires when two aces kill each
            // other in an air duel (FROM = ace, PREV = the other; PREV is
            // not carried, the event is delivered with ROOT = this ace's
            // country and FROM = the enemy's). Same-day deaths on both
            // sides stand in for the duel, once per country pair.
            if let Some(e) = enemy
                && e != owner
                && owner < e
                && dead_countries.contains(&e)
            {
                host.fire_on_action(world, "on_aces_killed_each_other", CountryId(owner), e);
            }
        } else {
            host.fire_on_action(world, "on_ace_killed", CountryId(owner), from);
            if let Some(e) = enemy {
                host.fire_on_action(world, "on_non_ace_killed_other_ace", CountryId(e), owner);
            }
        }
    }
    for (owner, wing_type, wing) in promoted {
        if ace_of_wing(world, wing).is_some() {
            continue;
        }
        let Some(kind) = pick_ace_kind(world, wing_type, wing) else { continue };
        let (name, surname) = ace_name(world, CountryId(owner));
        let id = world.air.air_service.aces.iter().map(|a| a.id).max().unwrap_or(0) + 1;
        world.air.air_service.aces.push(Ace { id, owner, name, surname, callsign: String::new(), kind, wing });
        host.fire_on_action(world, "on_ace_promoted", CountryId(owner), owner);
    }
}

/// A kind for a new ace of `wing_type`, by the kinds' `chance` weights.
fn pick_ace_kind(w: &World, wing_type: AirWingType, wing: u32) -> Option<String> {
    let kinds: Vec<_> = w.st.aces.kinds.iter().filter(|k| wing_type_of(&k.types) == Some(wing_type) && k.chance > 0.0).collect();
    let total: f64 = kinds.iter().map(|k| k.chance as f64).sum();
    let mut r = roll(Stream::AirAces, w.day, wing as u64, 0xC0DE) * total;
    for k in &kinds {
        r -= k.chance as f64;
        if r < 0.0 {
            return Some(k.tag.clone());
        }
    }
    kinds.last().map(|k| k.tag.clone())
}

/// A first name and surname from the country's `common/names`, or numbered without them.
fn ace_name(w: &World, owner: CountryId) -> (String, String) {
    let tag = w.st.tags.get(owner.index()).cloned().unwrap_or_default();
    let n = w.air.air_service.aces.iter().filter(|a| a.owner == owner).count() as u64;
    match w.people.character_data.names.get(&tag).filter(|(f, l)| !f.is_empty() && !l.is_empty()) {
        Some((first, last)) => {
            let h = aoww_types::cast::f64_to_usize(roll(Stream::AirAces, w.day, owner.raw() as u64, n) * (1u64 << 52) as f64);
            (first.get(h % first.len()).cloned().unwrap_or_default(), last.get((h / first.len()) % last.len()).cloned().unwrap_or_default())
        }
        None => (tag, format!("{}", n + 1)),
    }
}

/// The aces.
pub fn state_aces(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.air.air_service.aces);
    if !b.writing() && !b.is_err() {
        let n = w.st.n_countries;
        let mut ids: Vec<u32> = w.air.air_service.aces.iter().map(|a| a.id).collect();
        ids.sort_unstable();
        if w.air.air_service.aces.iter().any(|a| a.id == 0 || a.owner as usize >= n)
            || ids.windows(2).any(|p| matches!(p, [a, b] if a == b))
        {
            b.fail("invalid air ace");
        }
    }
}
