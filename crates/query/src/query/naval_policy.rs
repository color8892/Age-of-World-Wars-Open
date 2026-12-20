use crate::model::naval_policy::assemble;
use crate::view::economy_ui::NavalPolicyPanel;
use aoww_world::World;

pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16) -> NavalPolicyPanel {
    assemble(w, owner, &bindings.naval_policy)
}
