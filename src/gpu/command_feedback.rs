//! Presentation of authoritative Runner refusals; eligibility stays in core.
use crate::assets::loc::Loc;
use crate::runner::CommandReceipt;
use std::collections::VecDeque;

/// Pending refusals share the existing short-lived notice display, in order.
#[derive(Default)]
pub(super) struct Notices {
    pending: VecDeque<CommandReceipt>,
    history: VecDeque<CommandReceipt>,
    cursor: usize,
}

impl Notices {
    pub(super) fn extend(&mut self, receipts: impl IntoIterator<Item = CommandReceipt>, player: u16) {
        for receipt in receipts.into_iter().filter(|r| r.rejection.is_some() && r.player.is_none_or(|owner| owner == player)) {
            self.history.push_front(receipt.clone());
            self.history.truncate(crate::runner::COMMAND_FEEDBACK_LIMIT);
            self.cursor = 0;
            self.pending.push_back(receipt);
        }
        while self.pending.len() > crate::runner::COMMAND_FEEDBACK_LIMIT {
            self.pending.pop_front();
        }
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.pending.clear();
        self.history.clear();
        self.cursor = 0;
    }

    pub(super) fn review(&mut self, loc: &Loc, player: u16) -> Option<(String, Option<u32>)> {
        for _ in 0..self.history.len() {
            let receipt = self.history.get(self.cursor)?;
            self.cursor = (self.cursor + 1) % self.history.len();
            if let Some(message) = failure_notice(loc, std::slice::from_ref(receipt), player) {
                let target = receipt.rejection.as_ref()?.province;
                let label = target.map(|id| format!(" @{}", id)).unwrap_or_default();
                return Some((format!("#{}.{}{} {}", receipt.ticket, receipt.index, label, message), target));
            }
        }
        None
    }

    pub(super) fn next(&mut self, loc: &Loc, player: u16) -> Option<String> {
        while let Some(receipt) = self.pending.pop_front() {
            if let Some(message) = failure_notice(loc, std::slice::from_ref(&receipt), player) {
                return Some(message);
            }
        }
        None
    }
}

pub(super) fn failure_notice(loc: &Loc, receipts: &[CommandReceipt], player: u16) -> Option<String> {
    receipts.iter().rev().find_map(|receipt| {
        if receipt.player.is_some_and(|owner| owner != player) {
            return None;
        }
        let rejection = receipt.rejection.as_ref()?;
        Some(loc.template("ENGINE_COMMAND_REFUSED", &[("COMMAND", &rejection.context), ("ERROR", &rejection.reason.to_string())]))
    })
}

#[cfg(test)]
#[path = "command_feedback_unit_tests.rs"]
mod tests;
