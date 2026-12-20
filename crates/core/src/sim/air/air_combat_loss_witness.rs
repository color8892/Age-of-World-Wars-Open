//! Scoped observations of actual bomber combat debits, compiled only in tests.

use crate::sim::CountryId;

/// Formatting stays lazy and outside TLS; this observes computed settlement,
/// not whether its proposed rounded losses were subsequently committed.
pub(in crate::sim) fn trace_settlement(world_key: usize, owner: CountryId, make: impl FnOnce() -> String) {
    aoww_air_combat::loss_witness::trace_settlement(world_key, owner.raw(), make);
}

/// Called only after an accepted bomber combat debit, never a proposed loss.
pub(in crate::sim) fn record_bomber_loss(world_key: usize, owner: CountryId, removed: u32) {
    aoww_air_combat::loss_witness::record_bomber_loss(world_key, owner.raw(), removed);
}
