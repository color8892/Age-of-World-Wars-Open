use aoww_save::{Bin, Saveable};

pub const PLAYER_COMMAND_LIMIT: usize = 2000;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PlayerCommandReceipt {
    /// Revision committed by this command; also determines eviction order.
    pub revision: u64,
    pub id: String,
    pub fingerprint: String,
    pub response: String,
}

crate::serde_saveable!(PlayerCommandReceipt);

#[derive(Clone, Debug, Default)]
pub struct PlayerCommandJournal {
    pub revision: u64,
    /// Requests older than this revision have expired, even after restarting.
    pub replay_floor: u64,
    /// Sorted by command ID, independent of request arrival or hash-map order.
    pub receipts: Vec<PlayerCommandReceipt>,
}

impl PlayerCommandJournal {
    pub fn record(&mut self, receipt: PlayerCommandReceipt) -> Result<(), String> {
        if self.receipt(&receipt.id).is_some() {
            return Err("player command already recorded".into());
        }
        if receipt.revision != self.revision
            || receipt.revision <= self.replay_floor
            || self.receipts.iter().any(|r| r.revision >= receipt.revision)
        {
            return Err("player command receipt revision is not new".into());
        }
        if self.receipts.binary_search_by(|r| r.id.cmp(&receipt.id)).is_ok() {
            return Err("duplicate player command receipt".into());
        }
        if self.receipts.len() >= PLAYER_COMMAND_LIMIT
            && let Some((oldest, _)) = self.receipts.iter().enumerate().min_by_key(|(_, r)| r.revision)
        {
            self.replay_floor = self.receipts.remove(oldest).revision;
        }
        if let Err(index) = self.receipts.binary_search_by(|r| r.id.cmp(&receipt.id)) {
            self.receipts.insert(index, receipt);
        }
        Ok(())
    }
}

impl PlayerCommandJournal {
    pub fn receipt(&self, id: &str) -> Option<&PlayerCommandReceipt> {
        self.receipts.binary_search_by(|r| r.id.as_str().cmp(id)).ok().and_then(|i| self.receipts.get(i))
    }
}

impl PlayerCommandJournal {
    pub fn set_revision(&mut self, revision: u64) {
        self.revision = revision;
    }
}
