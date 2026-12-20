use aoww_world::World;

use crate::model::catalog_construction::assemble;
pub use crate::model::catalog_construction::{Choice, Panel, Project};

pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16, province: Option<u32>, include_choices: bool) -> Panel {
    assemble(w, owner, province, include_choices, &bindings.catalog_construction)
}
