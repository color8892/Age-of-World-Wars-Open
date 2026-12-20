use crate::view::army::ArmyPanelView;
use aoww_world::World;

use crate::model::army::assemble;

pub fn army_panel(bindings: &crate::Bindings, w: &World, player: u16) -> ArmyPanelView {
    assemble(w, player, &bindings.army)
}
