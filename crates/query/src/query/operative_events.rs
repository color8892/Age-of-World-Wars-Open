pub use crate::model::operative_events::has_pending;
use crate::view::operative_events::OperativeEventView;
use aoww_world::World;
pub fn player_operative_event(bindings: &crate::Bindings, w: &World, owner: u16) -> Option<OperativeEventView> {
    crate::model::operative_events::player_operative_event(bindings.intel, w, owner)
}
