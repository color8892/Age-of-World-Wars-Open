//! Coordinate advisor changes with script ownership, modifier refresh and saves.
use super::{Bin, World};
pub(crate) use aoww_sim_politics::advisor_traits::{
    advisor_trait_book_valid, advisor_trait_changes, appoint_advisor_trait_role, held_advisor_role, initialize_advisor_trait_roles,
    ordered_advisor_traits, reconcile_advisor_appointments,
};

pub(super) fn change_advisor_trait(w: &mut World, character: u32, slot: &str, name: &str, add: bool) -> bool {
    if !aoww_sim_politics::advisor_traits::update_role_traits(w, character, slot, name, add) {
        return false;
    }
    let country = crate::script::character_country(w, character);
    if (country as usize) < w.st.n_countries {
        crate::sim::world_country::refresh_country_mods_of(w, country);
    }
    true
}

pub(super) fn state_advisor_trait_roles(w: &mut World, b: &mut Bin) {
    #[cfg(any(test, feature = "test-support"))]
    let start = b.schema_position();
    b.vec(&mut w.people.advisor_role_traits);
    #[cfg(any(test, feature = "test-support"))]
    b.record_schema_extension(start, "ordered advisor role traits");
    if b.writing() && !advisor_trait_book_valid(w) {
        b.fail("invalid advisor role trait state");
    }
}
