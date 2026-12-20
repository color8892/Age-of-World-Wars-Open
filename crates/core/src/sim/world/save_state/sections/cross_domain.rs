//! Save sections whose fields belong to another domain than the rule that checks them.
//!
//! The raids, the returned casualties and the supportive scientists are checked by sim-intel and
//! sim-land, but the fields they restore are owned by sim-politics, sim-naval-air and Core. Core
//! reads and writes those fields here, in the same order as before, and asks the domain only
//! whether the restored values fit together. A load therefore changes other domains' fields in
//! Core alone, as the resets and rebuilds in `load_rebuild` do.

use super::{Bin, World};
use crate::sim::raids::execution::raids_valid;
use crate::sim::support_companies::trickleback_valid;
use crate::sim::supportive_scientists::supportive_scientists_valid;

/// Save format section: the raids under way and done, the raid-unit experience and the nuclear stock.
pub(crate) fn state_raids(w: &mut World, b: &mut Bin) {
    // Index-based runtime references must never silently point to another type after a data update.
    let mut catalog: Vec<String> = w.st.raids.types.iter().map(|r| r.id.clone()).collect();
    b.vec(&mut catalog);
    if catalog.iter().map(String::as_str).ne(w.st.raids.types.iter().map(|r| r.id.as_str())) {
        b.fail("raid catalog identity or order mismatch");
        return;
    }
    b.num(&mut w.war.conflicts.next_raid_id);
    b.vec(&mut w.war.conflicts.active_raids);
    b.vec(&mut w.war.conflicts.raid_history);
    b.vec(&mut w.air.wing_experience);
    let mut nuclear_countries = aoww_types::cast::to_u32(w.strategic.nuclear_stock.len());
    b.num(&mut nuclear_countries);
    if nuclear_countries as usize != w.st.n_countries {
        b.fail("nuclear stock country count mismatch");
        return;
    }
    for stock in &mut w.strategic.nuclear_stock {
        for amount in stock {
            b.num(amount);
        }
    }
    if !b.is_err() && !raids_valid(w) {
        b.fail("invalid raid state or catalog references");
    }
}

/// Save format section: the fraction of a returned soldier each country carries to the next battle.
pub(crate) fn state_trickleback(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.countries.trickle_carry);
    if !trickleback_valid(w) {
        b.fail("invalid returned casualties");
    }
}

/// Save format section: the scientists lent to another country's special project.
pub(crate) fn state_supportive_scientists(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.strategic.special_projects.sp_support);
    if !b.is_err() && !supportive_scientists_valid(w) {
        b.fail("invalid supportive scientist bindings");
    }
}
