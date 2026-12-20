use crate::model::naval_organization::assemble;
pub use crate::model::naval_organization::{ParentFleetPanel, ParentFleetRow};
use aoww_world::World;

pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16) -> ParentFleetPanel {
    assemble(w, owner, &bindings.naval_organization)
}
