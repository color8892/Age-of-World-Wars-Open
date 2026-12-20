use crate::view::production_licenses::ProductionLicensesPanel;
use aoww_world::World;

use crate::model::production_licenses::assemble;

pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16, selected: Option<&str>) -> ProductionLicensesPanel {
    assemble(w, owner, selected, &bindings.production_licenses)
}
