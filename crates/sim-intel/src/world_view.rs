//! Borrowed views of the World for the intel rules (World split plan, step 3).
//!
//! An intel rule that only touches agencies and air bookkeeping takes what it changes as an
//! [`IntelMut`] and what it reads as an [`IntelRead`], so the compiler holds it to those
//! fields. [`split`] is the only place in this crate that borrows those other domains' `World`
//! fields mutably, and the architecture check counts each such borrow.
//!
//! The naming follows `aoww_sim_personnel::world_view`: `<Domain>Mut`, `<Domain>Read` and a
//! `split` function; a rule on the views is `<rule>_in`. The fields are not moved: `World`, its
//! saves and the order of every write stay as they were.
use aoww_world::types::Agency;
use aoww_world::{AirState, IntelState, Wars, World};

/// What the view-based intel rules change.
pub struct IntelMut<'a> {
    /// `intel`: intel's own state.
    pub intel: &'a mut IntelState,
    /// `people.agency`: each country's agency, operatives and operations (intel's own, though it sits in `people`).
    pub agency: &'a mut Vec<Option<Agency>>,
    /// `air`: wing experience and flight bookkeeping (naval-air).
    pub air: &'a mut AirState,
}

/// What the view-based intel rules read.
#[derive(Clone, Copy)]
pub struct IntelRead<'a> {
    pub alive: &'a [bool],
    pub wars: &'a Wars,
}

/// Lend the intel views of `w` at once.
pub fn split(w: &mut World) -> (IntelMut<'_>, IntelRead<'_>) {
    (IntelMut { intel: &mut w.intel, agency: &mut w.people.agency, air: &mut w.air }, IntelRead { alive: &w.alive, wars: &w.wars })
}
