use crate::model::airport_fuel::assemble;
use crate::view::airport_fuel::AirportFuelPanel;
use aoww_world::World;

pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16) -> AirportFuelPanel {
    assemble(w, owner, &bindings.airport_fuel)
}
