//! Hourly expiry removes one political role, retaining the living character.
use super::{BTreeSet, Bin, PoliticsHost, World};
use aoww_types::CountryId;

pub use aoww_world::state::leader_role_expiry::LeaderRoleExpiry;

pub fn init_leader_role_expiries(w: &mut World, host: &dyn PoliticsHost) {
    w.people.leader_role_expiries.clear();
    for owner in 0..w.st.n_countries {
        let Some(roster) = w.people.leader_roster.get(owner) else {
            continue;
        };
        let owner_tag = w.st.tags.get(owner);
        for role in roster {
            let key = (role.leader.character.clone(), role.ideology.clone());
            let due = w.st.leader_expiry_data.roles.get(&key).copied().or_else(|| {
                w.st.leader_expiry_data
                    .history
                    .iter()
                    .find(|(tag, name, ideology, _)| owner_tag.is_some_and(|t| tag == t) && name == &key.0 && ideology == &key.1)
                    .map(|r| r.3)
            });
            if let Some(due_hour) = due {
                w.people.leader_role_expiries.push(LeaderRoleExpiry {
                    owner: aoww_types::cast::to_u16(owner),
                    character: key.0,
                    ideology: key.1,
                    due_hour,
                });
            }
        }
    }
    normalize_leader_role_expiries(w);
    tick_leader_role_expiries(w, host, w.day as u64 * 24);
}

/// Sorted, one row per (owner, character, ideology) and only live roster roles,
/// as `leader_role_expiries_valid` requires: a roster may list one role twice.
pub fn normalize_leader_role_expiries(w: &mut World) {
    w.people.leader_role_expiries.sort_by(|a, b| (a.owner, &a.character, &a.ideology).cmp(&(b.owner, &b.character, &b.ideology)));
    w.people.leader_role_expiries.dedup_by(|a, b| (a.owner, &a.character, &a.ideology) == (b.owner, &b.character, &b.ideology));
    reconcile_leader_role_expiries(w);
}

pub fn set_leader_role_expiry(w: &mut World, owner: CountryId, character: &str, ideology: &str, due: Option<u64>) {
    w.people.leader_role_expiries.retain(|r| !(r.owner == owner && r.character == character && r.ideology == ideology));
    if let Some(due_hour) = due {
        w.people.leader_role_expiries.push(LeaderRoleExpiry {
            owner: owner.raw(),
            character: character.into(),
            ideology: ideology.into(),
            due_hour,
        });
    }
    w.people.leader_role_expiries.sort_by(|a, b| (a.owner, &a.character, &a.ideology).cmp(&(b.owner, &b.character, &b.ideology)));
}

pub fn source_leader_role_expiry(w: &World, owner: CountryId, character: &str, ideology: &str) -> Option<u64> {
    w.st.leader_expiry_data.roles.get(&(character.into(), ideology.into())).copied().or_else(|| {
        w.st.leader_expiry_data
            .history
            .iter()
            .find(|r| w.st.tags.get(owner.index()) == Some(&r.0) && r.1 == character && r.2 == ideology)
            .map(|r| r.3)
    })
}

pub fn reconcile_leader_role_expiries(w: &mut World) {
    w.people.leader_role_expiries.retain(|r| {
        w.people
            .leader_roster
            .get(r.owner as usize)
            .is_some_and(|roles| roles.iter().any(|role| role.leader.character == r.character && role.ideology == r.ideology))
    });
}

pub fn next_leader_role_expiry(w: &World, after: u64) -> Option<u64> {
    w.people.leader_role_expiries.iter().filter(|r| r.due_hour > after).map(|r| r.due_hour).min()
}

pub fn has_due_leader_role_expiry(w: &World, hour: u64) -> bool {
    w.people.leader_role_expiries.iter().any(|r| r.due_hour <= hour)
}

pub fn tick_leader_role_expiries(w: &mut World, host: &dyn PoliticsHost, hour: u64) {
    let mut owners = BTreeSet::new();
    for row in &w.people.leader_role_expiries {
        if row.due_hour > hour {
            continue;
        }
        if let Some(roles) = w.people.leader_roster.get_mut(row.owner as usize) {
            roles.retain(|r| r.leader.character != row.character || r.ideology != row.ideology);
            owners.insert(row.owner);
        }
    }
    w.people.leader_role_expiries.retain(|r| {
        r.due_hour > hour
            && w.people
                .leader_roster
                .get(r.owner as usize)
                .is_some_and(|roles| roles.iter().any(|role| role.leader.character == r.character && role.ideology == r.ideology))
    });
    for owner in owners {
        crate::leader_traits::sync_leader(w, host, owner);
    }
}

pub fn clear_leader_role_expiries_country(w: &mut World, c: u16) {
    w.people.leader_role_expiries.retain(|r| r.owner != c);
}

pub fn leader_role_expiries_valid(world: &World) -> bool {
    !world
        .people
        .leader_role_expiries
        .windows(2)
        .any(|w| matches!(w, [a, b] if (a.owner, &a.character, &a.ideology) >= (b.owner, &b.character, &b.ideology)))
        && world.people.leader_role_expiries.iter().all(|r| {
            r.due_hour <= u32::MAX as u64 * 24 + 23
                && !r.character.is_empty()
                && !r.ideology.is_empty()
                && world
                    .people
                    .leader_roster
                    .get(r.owner as usize)
                    .is_some_and(|roles| roles.iter().any(|role| role.leader.character == r.character && role.ideology == r.ideology))
        })
}

pub fn state_leader_role_expiries(w: &mut World, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec(&mut w.people.leader_role_expiries);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "country leader role expiry clocks");
    if !b.is_err() && !leader_role_expiries_valid(w) {
        b.fail("invalid country leader role expiry clocks");
    }
}
