//! Serialized GUI player requests, with revision barriers and authoritative receipts.
use crate::player::{Action, ActionRequest};
use serde_json::Value;
use std::{
    collections::VecDeque,
    sync::mpsc::{Receiver, TryRecvError},
};

#[derive(Default)]
pub struct PlayerActions {
    queue: VecDeque<Action>,
    pub pending: Option<Receiver<Result<Value, String>>>,
    wait_revision: Option<u64>,
}
impl PlayerActions {
    pub fn enqueue(&mut self, action: Action) {
        self.queue.push_back(action);
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || !self.queue.is_empty() || self.wait_revision.is_some()
    }
    pub fn poll(&mut self, revision: u64) -> Option<Result<Value, String>> {
        if self.wait_revision.is_some_and(|expected| revision >= expected) {
            self.wait_revision = None;
        }
        let result = match self.pending.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("player command runner disconnected".into()),
        };
        self.pending = None;
        match &result {
            Ok(receipt) => self.wait_revision = receipt["player_revision"].as_u64().filter(|expected| *expected > revision),
            Err(_) => self.queue.clear(),
        }
        Some(result)
    }
    pub fn next(&mut self, revision: u64) -> Option<ActionRequest> {
        if self.pending.is_some() || self.wait_revision.is_some() {
            return None;
        }
        let action = self.queue.pop_front()?;
        let hash = action_hash(&action);
        Some(ActionRequest { command_id: format!("gui-player-{revision}-{hash:016x}"), player_revision: revision, action })
    }
}
/// FNV-1a hash of the action's JSON, used to build deterministic GUI command IDs.
/// Serialization of a player action does not fail; the empty-input hash is only a
/// panic-free fallback.
pub(super) fn action_hash(action: &Action) -> u64 {
    serde_json::to_vec(action)
        .unwrap_or_default()
        .iter()
        .fold(0xcbf29ce484222325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}
#[cfg(test)]
#[path = "player_actions_unit_tests.rs"]
mod tests;
