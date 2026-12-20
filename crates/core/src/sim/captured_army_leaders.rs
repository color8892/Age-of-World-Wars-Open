//! Captivity keeps a real recruited army leader's identity and a stable capture epoch.
use super::{Bin, World};
use crate::sim::CountryId;
pub use aoww_world::state::captured_army_leaders::CapturedArmyLeader;

pub use aoww_world::inspection::{army_leader_available, captured_army_leader};

pub(crate) fn capture_army_leader(w: &mut World, character: u32, captor: u16, province: Option<u32>) -> Result<u64, String> {
    let owner = crate::script::character_country(w, character);
    if !army_leader_available(w, CountryId(owner), character) {
        return Err("army leader is unavailable or already captured".into());
    }
    if captor == owner || w.alive.get(captor as usize) != Some(&true) {
        return Err("invalid capturing country".into());
    }
    let province = province.or_else(|| army_prison_province(w, captor)).ok_or("captor has no prison province")?;
    if w.controller.get(province as usize) != Some(&aoww_types::CountryId(captor)) || !w.st.is_land(province as usize) {
        return Err("prison must be a land province controlled by the captor".into());
    }
    let id = w.people.next_army_capture_id;
    let next = id.checked_add(1).filter(|_| id > 0).ok_or("army capture id exhausted")?;
    let Err(i) = w.people.captured_army_leaders.binary_search_by_key(&character, |c| c.character) else {
        return Err("army leader is already captured".into());
    };
    w.people.captured_army_leaders.insert(i, CapturedArmyLeader { id, character, owner, captor, province, captured_day: w.day });
    w.people.next_army_capture_id = next;
    for army in w.army_command.armies.iter_mut().filter(|a| a.general == Some(character)) {
        army.general = None;
    }
    for group in w.army_command.army_groups.iter_mut().filter(|g| g.marshal == Some(character)) {
        group.marshal = None;
    }
    for war in &mut w.war.conflicts.border_wars {
        if war.attacker.leader == Some(character) {
            war.attacker.leader = None;
        }
        if war.defender.leader == Some(character) {
            war.defender.leader = None;
        }
    }
    Ok(id)
}

pub(crate) fn release_captured_army_leader(w: &mut World, character: u32) -> bool {
    let Ok(i) = w.people.captured_army_leaders.binary_search_by_key(&character, |c| c.character) else { return false };
    w.people.captured_army_leaders.remove(i);
    // Releasing an identity does not resurrect a removed role or restore a command.
    true
}

fn army_prison_province(w: &World, captor: u16) -> Option<u32> {
    // The original define prefers a prison worth at least PREFERRED_PRISON_VP.
    // Highest VP, then lowest province id is our deterministic tie break;
    // the native prison selection and relocation algorithm is undocumented.
    w.controller
        .iter()
        .enumerate()
        .filter(|&(p, &owner)| w.st.is_land(p) && owner == captor)
        .map(|(p, _)| p)
        .max_by_key(|&p| {
            (
                crate::sim::value_flags::vp_of(w, p) >= aoww_types::cast::to_i32(w.st.defines.prison_preferred_vp),
                crate::sim::value_flags::vp_of(w, p),
                std::cmp::Reverse(p),
            )
        })
        .map(|p| aoww_types::cast::to_u32(p))
}

pub(crate) fn release_captured_army_leaders_from(w: &mut World, captor: u16, owner: CountryId, province: Option<u32>) -> usize {
    let before = w.people.captured_army_leaders.len();
    w.people.captured_army_leaders.retain(|c| !(c.captor == captor && c.owner == owner && province.is_none_or(|p| c.province == p)));
    before - w.people.captured_army_leaders.len()
}

pub(super) fn reset_captured_army_leaders_of(w: &mut World, country: CountryId) {
    w.people.captured_army_leaders.retain(|c| c.owner != country && c.captor != country);
}

pub(crate) fn reconcile_captured_army_leaders(w: &mut World) {
    let mut captures = std::mem::take(&mut w.people.captured_army_leaders);
    captures.retain_mut(|c| {
        if w.alive.get(c.owner as usize) != Some(&true)
            || crate::script::character_country(w, c.character) != c.owner
            || w.people.character_data.characters.get(c.character as usize).is_none_or(|ch| ch.leader.is_none())
        {
            return false;
        }
        if w.alive.get(c.captor as usize) != Some(&true) {
            return false;
        }
        if w.controller.get(c.province as usize) != Some(&aoww_types::CountryId(c.captor)) || !w.st.is_land(c.province as usize) {
            let Some(prison) = army_prison_province(w, c.captor) else { return false };
            // Province-loss relocation is an engine estimate. Keep the capture
            // epoch and invalidate any raid aimed at its previous location.
            c.province = prison;
        }
        true
    });
    w.people.captured_army_leaders = captures;
}

fn captured_army_leaders_valid(world: &World) -> bool {
    let mut ids = std::collections::BTreeSet::new();
    world.people.next_army_capture_id > 0
        && world.people.captured_army_leaders.windows(2).all(|w| matches!(w, [a, b] if a.character < b.character))
        && world.people.captured_army_leaders.iter().all(|c| {
            c.id > 0
                && c.id < world.people.next_army_capture_id
                && ids.insert(c.id)
                && c.owner != c.captor
                && world.alive.get(c.owner as usize) == Some(&true)
                && world.alive.get(c.captor as usize) == Some(&true)
                && crate::script::character_country(world, c.character) == c.owner
                && world.people.character_data.characters.get(c.character as usize).is_some_and(|ch| ch.leader.is_some())
                && c.captured_day <= world.day
                && world.controller.get(c.province as usize) == Some(&aoww_types::CountryId(c.captor))
                && world.st.is_land(c.province as usize)
                && !world.army_command.armies.iter().any(|a| a.general == Some(c.character))
                && !world.army_command.army_groups.iter().any(|g| g.marshal == Some(c.character))
                && !world
                    .war
                    .conflicts
                    .border_wars
                    .iter()
                    .any(|w| w.attacker.leader == Some(c.character) || w.defender.leader == Some(c.character))
        })
}

pub(super) fn state_captured_army_leaders(w: &mut World, b: &mut Bin) {
    b.num(&mut w.people.next_army_capture_id);
    b.vec(&mut w.people.captured_army_leaders);
    if !b.is_err() && !captured_army_leaders_valid(w) {
        b.fail("invalid captured army leader identity or prison");
    }
}

#[cfg(any(test, feature = "test-support"))]
#[path = "captured_army_leaders_test_fixture.rs"]
pub mod fixture;
