//! Saved receipts for successful player commands, so restarting cannot apply them twice.
use super::{BTreeSet, Bin, World};

pub use aoww_world::state::player_journal::{PlayerCommandJournal, PlayerCommandReceipt};

pub const PLAYER_COMMAND_LIMIT: usize = 2000;

fn journal_valid(journal: &PlayerCommandJournal, countries: usize) -> bool {
    journal.revision < u64::MAX
        && journal.replay_floor <= journal.revision
        && (journal.replay_floor == 0 || !journal.receipts.is_empty())
        && journal.receipts.len() <= PLAYER_COMMAND_LIMIT
        && journal.receipts.windows(2).all(|r| matches!(r, [a, b] if a.id < b.id))
        && journal.receipts.iter().map(|r| r.revision).collect::<BTreeSet<_>>().len() == journal.receipts.len()
        && journal.receipts.iter().all(|r| {
            if r.id.is_empty() || r.id.len() > 128 || !r.id.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c)) {
                return false;
            }
            let Ok(fingerprint) = serde_json::from_str::<serde_json::Value>(&r.fingerprint) else {
                return false;
            };
            let Some(pair) = fingerprint.as_array().filter(|p| p.len() == 2) else {
                return false;
            };
            let Some(owner) = pair.first().and_then(|v| v.as_u64()).filter(|&c| c < countries as u64) else {
                return false;
            };
            let Some(request) = pair.get(1) else {
                return false;
            };
            let Ok(response) = serde_json::from_str::<serde_json::Value>(&r.response) else {
                return false;
            };
            let Some(before) = request.get("player_revision").and_then(|v| v.as_u64()) else {
                return false;
            };
            let Some(after) = response.get("player_revision").and_then(|v| v.as_u64()) else {
                return false;
            };
            let _ = owner;
            request.get("command_id").and_then(|v| v.as_str()) == Some(&r.id)
                && request.get("action").is_some_and(|v| v.is_object())
                && response.get("accepted").and_then(|v| v.as_bool()) == Some(true)
                && response.get("command_id").and_then(|v| v.as_str()) == Some(&r.id)
                && response.get("action") == request.get("action")
                && before.checked_add(1) == Some(after)
                && after == r.revision
                && after > journal.replay_floor
                && after <= journal.revision
                && response.get("day").and_then(|v| v.as_u64()).is_some()
        })
}

pub fn state_player_journal(w: &mut World, b: &mut Bin) {
    let (j, st) = crate::world_view::split_player_journal(w);
    b.num(&mut j.journal.revision);
    b.num(&mut j.journal.replay_floor);
    b.vec(&mut j.journal.receipts);
    if !b.is_err() && !journal_valid(j.journal, st.n_countries) {
        b.fail("invalid saved player command journal");
    }
}
