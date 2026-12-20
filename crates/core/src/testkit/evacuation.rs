use crate::sim::{CountryId, NONE, World};
/// Turns `tag` into a free dynamic country exactly as the real game starts
/// them: dead, owning nothing, `dynamic_original` NONE. The synthetic grid
/// gives every tag a band of states, so the fixture hands them back first.
pub fn evacuate_into(w: &mut World, tag: u16, to: u16) {
    for p in 0..w.controller.len() {
        if w.controller[p] == tag {
            w.controller[p] = aoww_types::CountryId(to);
        }
    }
    for i in 0..w.st.states.len() {
        if w.state_owner[i] == tag {
            w.state_owner[i] = aoww_types::CountryId(to);
        }
        if w.occupation.state_compliance_owner[i] == tag {
            w.occupation.state_compliance_owner[i] = to;
        }
        // The state's core follows its owner: the real dynamic tags never hold
        // cores, and a state without one would not count as the parent's.
        if crate::sim::world_map_state::state_has_core(w, CountryId(tag), i) {
            crate::sim::world_map_state::set_state_core(w, i, CountryId(tag), false);
            crate::sim::world_map_state::set_state_core(w, i, CountryId(to), true);
        }
    }
    w.divisions.retain(|d| d.owner != tag);
    w.army_command.armies.retain(|a| a.owner != tag);
    w.alive[tag as usize] = false;
    w.capital[tag as usize] = aoww_types::ProvinceId(u32::MAX);
    w.countries.dynamic_original[tag as usize] = NONE;
}
pub fn dynamic_world() -> (World, crate::game_data::GameData) {
    let data = crate::testkit::grid_data(12, 6, &["GER", "POL", "D01", "D02"], 2, 2);
    let world = crate::sim::new_world(std::sync::Arc::new(crate::testkit::grid_map(12, 6, 0)), &data, crate::sim::WarMode::None, 1.0);
    (world, data)
}
