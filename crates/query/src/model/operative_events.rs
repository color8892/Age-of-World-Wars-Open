//! Read-only projection of the independent operative event queue.
use crate::view::operative_events::OperativeEventView;
use aoww_types::CountryId;
use aoww_world::World;
pub fn has_pending(w: &World, owner: u16) -> bool {
    w.intel.operative_event_state.player_events.iter().any(|e| e.recipient == owner)
}
pub fn player_operative_event(host: &dyn aoww_sim_intel::IntelHost, w: &World, owner: u16) -> Option<OperativeEventView> {
    aoww_sim_intel::operative_events::sim_player_operative_event(host, w, CountryId(owner))
}
