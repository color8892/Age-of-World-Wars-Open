//! Supply the live intelligence rules and aircraft service lookup.
use crate::view::government::CountryIntelCounts;
use aoww_world::World;

pub(super) use crate::model::intel_counts::deployed_divisions;
pub fn counts(bindings: &crate::Bindings, w: &World, observer: u16, target: u16) -> CountryIntelCounts {
    crate::model::intel_counts::counts(
        bindings.intel,
        |w, id| aoww_sim_naval_air::aircraft_designs::aircraft_wing_manpower(w, bindings.naval_air, id).ok(),
        w,
        observer,
        target,
    )
}
pub fn navy_categories(bindings: &crate::Bindings, w: &World, observer: u16, target: u16) -> Option<Vec<String>> {
    crate::model::intel_counts::navy_categories(bindings.intel, w, observer, target)
}
pub fn raid_warning(bindings: &crate::Bindings, w: &World, observer: u16, actor: u16) -> bool {
    crate::model::intel_counts::raid_warning(bindings.intel, w, observer, actor)
}
