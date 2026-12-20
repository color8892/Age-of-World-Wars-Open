//! Live rocket-site levels and strict v159 persistence. Sites never manufacture free missiles.
use crate::Bin;
use aoww_world::World;

pub fn state_missile_sites(w: &mut World, b: &mut Bin) {
    b.vec_len(&mut w.buildings.state_rocket_sites, w.st.states.len());
    let maximum = aoww_types::cast::to_u32(w.st.buildings.defs.get("rocket_site").map_or(3, |d| d.state_max).max(0));
    if w.buildings.state_rocket_sites.iter().any(|&n| n as u32 > maximum) {
        b.fail("invalid rocket-site level");
    }
}
