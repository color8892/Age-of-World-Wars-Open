use crate::sim::{ConscriptionLaw, CountryId, WarMode, World};
use std::sync::Arc;
pub fn fixture() -> (World, usize) {
    let (mut w, _) = crate::testkit::world(WarMode::None);
    assert!(w.alive[0] && w.alive[1]);
    let state = (0..w.st.states.len()).find(|&i| crate::sim::world_map_state::state_holder(&w, i) == 0).unwrap();
    for s in &mut Arc::make_mut(&mut w.st).states {
        s.manpower = 0;
    }
    Arc::make_mut(&mut w.st).states[state].manpower = 1_000_000;
    crate::sim::world_map_state::set_state_core(&mut w, state, CountryId(0), false);
    crate::sim::world_map_state::set_state_core(&mut w, state, CountryId(1), false);
    w.state_grid.state_recruitment.fill(Default::default());
    w.pools.manpower.fill(0);
    w.countries.trickle_carry.fill(0);
    w.pools.conscription_law[0] = ConscriptionLaw::ServiceByRequirement;
    w.pools.conscription_law[1] = ConscriptionLaw::ServiceByRequirement;
    (w, state)
}
