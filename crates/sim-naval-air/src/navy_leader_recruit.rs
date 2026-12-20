//! Recruiting a navy leader (engine rule): a new admiral for political power. Its levels are the base ones plus the
//! country's `navy_leader_start_*` modifiers, its price `NAVY_LEADER_RECRUIT_PP` times
//! `1 + navy_leader_cost_factor + military_leader_cost_factor`.

use crate::navy_role_removals::navy_role_removed;
use crate::world_view::{NavyLeaderMut, split_leaders};
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::generated_navy_leaders::GeneratedNavyLeader;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecruitNavyLeaderError {
    InvalidOwner(CountryId),
    Insufficient(&'static str),
    Invalid(&'static str),
}

/// Political power (hundredths) to recruit a navy leader, and the level it starts with.
pub const NAVY_LEADER_RECRUIT_PP: i32 = 2_000;
pub const NAVY_LEADER_BASE_LEVEL: u8 = 1;

pub fn navy_leader_cost(w: &World, owner: CountryId) -> i32 {
    let m = w.countries.country_mods.get(owner.index()).copied().unwrap_or_default();
    let factor = f64::from(m.navy_leader_cost_factor) + f64::from(m.military_leader_cost);
    aoww_types::cast::f64_to_i32((f64::from(NAVY_LEADER_RECRUIT_PP) * (1.0 + factor).max(0.0)).round())
}

/// Makes a navy leader for `owner`, named from the names of its tag, and returns its character index.
pub fn recruit_navy_leader(w: &mut World, owner: CountryId) -> Result<u32, RecruitNavyLeaderError> {
    let c = owner.index();
    if w.alive.get(c) != Some(&true) || w.people.characters.get(c).is_none() {
        return Err(RecruitNavyLeaderError::InvalidOwner(owner));
    }
    let cost = navy_leader_cost(w, owner);
    if w.politics.political_power.get(c).copied().unwrap_or(0) < cost {
        return Err(RecruitNavyLeaderError::Insufficient("political power"));
    }
    let m = w.countries.country_mods.get(c).copied().unwrap_or_default();
    let levels = |x: f32| aoww_types::cast::f32_to_u8(x.round().clamp(0.0, 10.0));
    let skill = (NAVY_LEADER_BASE_LEVEL + levels(m.navy_leader_start_level)).min(10);
    let stat = |extra: f32| (skill + levels(extra)).min(10);
    let stats = [
        stat(m.navy_leader_start_attack_level),
        stat(m.navy_leader_start_defense_level),
        stat(m.navy_leader_start_maneuvering_level),
        skill,
    ];
    let tag = w.st.tags.get(c).cloned().unwrap_or_default();
    let n = w.naval.generated_navy_leaders.iter().filter(|l| l.origin == owner).count();
    let name = match w.people.character_data.names.get(&tag) {
        Some((first, last)) => {
            let mut names = aoww_types::rng::StreamRng::new(aoww_types::rng::Stream::NavyLeaderName, &[u64::from(owner.raw()), n as u64]);
            let first_i = names.index(first.len());
            let last_i = names.index(last.len());
            match (first.get(first_i), last.get(last_i)) {
                (Some(f), Some(l)) => format!("{f} {l}"),
                _ => format!("{tag} admiral {}", n + 1),
            }
        }
        None => format!("{tag} admiral {}", n + 1),
    };
    let index =
        u32::try_from(w.people.character_data.characters.len()).map_err(|_| RecruitNavyLeaderError::Invalid("character capacity"))?;
    let mut id = format!("__aoww_navy_{index}");
    while w.people.character_data.by_id.contains_key(&id) {
        id.push('_');
    }
    let record = GeneratedNavyLeader { id: id.clone(), name, origin: owner.raw(), portrait: None, skill, stats, traits: Vec::new() };
    let (mut m, _) = split_leaders(w);
    let ch = push_generated_navy_character_in(&mut m, &record);
    m.naval.generated_navy_leaders.push(record);
    if let Some(chars) = m.people.characters.get_mut(c) {
        chars.insert(id);
    }
    if let Some(pp) = m.political_power.get_mut(c) {
        *pp -= cost;
    }
    Ok(ch)
}

/// Adds the character of a generated admiral after every existing character and returns its index.
pub fn push_generated_navy_character(w: &mut World, record: &GeneratedNavyLeader) -> u32 {
    push_generated_navy_character_in(&mut split_leaders(w).0, record)
}

fn push_generated_navy_character_in(m: &mut NavyLeaderMut, record: &GeneratedNavyLeader) -> u32 {
    let data = Arc::make_mut(&mut m.people.character_data);
    let index = aoww_types::cast::to_u32(data.characters.len());
    data.by_id.insert(record.id.clone(), index);
    data.characters.push(record.character());
    if m.people.character_flags.len() < data.characters.len() {
        m.people.character_flags.resize(data.characters.len(), Default::default());
    }
    index
}

/// Saved generated admirals: named, unique, not a game-file character, with an origin country and
/// skills of 0 to 10.
pub fn generated_navy_shape_valid(w: &World, records: &[GeneratedNavyLeader]) -> bool {
    let mut ids = BTreeSet::new();
    records.iter().all(|r| {
        !r.id.is_empty()
            && ids.insert(&r.id)
            && !w.st.character_data.by_id.contains_key(&r.id)
            && !r.name.trim().is_empty()
            && (r.origin as usize) < w.st.n_countries
            && r.skill <= 10
            && r.stats.iter().all(|&v| v <= 10)
            && r.portrait.as_ref().is_none_or(|s| !s.is_empty())
            && r.traits.iter().all(|t| !t.is_empty())
            && r.traits.iter().collect::<BTreeSet<_>>().len() == r.traits.len()
    })
}

/// The generated admirals match their characters, in order, after the game files' characters.
pub fn generated_navy_leaders_valid(w: &World) -> bool {
    if w.naval.generated_navy_leaders.iter().any(|r| w.people.generated_leaders.iter().any(|a| a.id == r.id)) {
        return false;
    }
    if !generated_navy_shape_valid(w, &w.naval.generated_navy_leaders) {
        return false;
    }
    let mut last = None;
    w.naval.generated_navy_leaders.iter().all(|r| {
        let Some(&ch) = w.people.character_data.by_id.get(&r.id) else {
            return false;
        };
        if (ch as usize) < w.st.character_data.characters.len() || last.is_some_and(|v| v >= ch) {
            return false;
        }
        last = Some(ch);
        w.people.character_data.characters.get(ch as usize).is_some_and(|c| {
            c.id == r.id
                && c.name == r.name
                && c.portrait == r.portrait
                && ((c.navy_leader.is_none() && navy_role_removed(w, ch))
                    || c.navy_leader.as_ref().is_some_and(|n| {
                        n.rank == "navy_leader"
                            && n.skill == r.skill
                            && [n.attack_skill, n.defense_skill, n.planning_skill, n.logistics_skill] == r.stats
                            && n.traits == r.traits
                    }))
        })
    })
}
