//! Connect the politics calendar to Core event dispatch and save validation.
use super::politics_host::CORE_POLITICS_HOST;
use super::{Bin, World};
use crate::sim::CountryId;
use aoww_sim_politics::elections::election_valid;
pub(crate) use aoww_sim_politics::elections::{initialize_elections, set_election_politics};

pub(crate) fn hold_country_election(w: &mut World, country: CountryId) {
    aoww_sim_politics::elections::hold_country_election(w, &CORE_POLITICS_HOST, country);
}
pub(crate) fn tick_elections(w: &mut World) {
    aoww_sim_politics::elections::tick_elections(w, &CORE_POLITICS_HOST);
}

pub(crate) fn state_elections(w: &mut World, b: &mut Bin) {
    if b.writing() && w.countries.elections.len() != w.st.n_countries {
        b.fail("invalid election state length");
        return;
    }
    b.vec_len(&mut w.countries.elections, w.st.n_countries);
    if w.countries.elections.iter().any(|s| !election_valid(s)) {
        b.fail("invalid election settings or deadline");
    }
}
