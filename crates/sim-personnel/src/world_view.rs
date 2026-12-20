//! Borrowed views of the World for the personnel rules (World split plan, step 1).
//!
//! A personnel rule takes the state it changes as a [`PersonnelMut`] and the state it reads
//! as a [`PersonnelRead`], so the compiler holds it to those fields. [`split`] and
//! [`split_modifiers`] are the only places in this crate that borrow another domain's `World`
//! fields mutably, and the architecture check counts each such borrow.
//!
//! The naming every domain follows:
//! - `<Domain>Mut` and `<Domain>Read` hold the borrowed fields; `split` makes both at once.
//! - A rule that only needs the views is `<rule>_in(&mut <Domain>Mut, &<Domain>Read, ..)`.
//! - `<rule>(w: &mut World, ..)` stays as a short adapter for callers that still hold the
//!   whole World. It goes away once those callers hold the views themselves.
//!
//! The fields are not moved: `World`, its saves and the order of every write stay as they were.
use aoww_country::research::ResearchState;
use aoww_data::modifiers::CountryMods;
use aoww_types::CountryId;
use aoww_world::{
    DiplomacyState, Static, TrainingState, World,
    state::{division_template::TemplateCombat, state_recruitment::StateRecruitment},
    types::Division,
};

/// The national manpower reserve, held in three places that personnel rules change together.
pub struct ManpowerLedger<'a> {
    /// `pools.manpower`: whole men ready to deploy (the economy's pool ledger).
    pub manpower: &'a mut [i64],
    /// `countries.trickle_carry`: millionths of a man left over after the whole men (Core).
    pub trickle_carry: &'a mut [i64],
    /// `people.exile.veteran_manpower`: an exile's veteran reserve (politics).
    pub veteran_manpower: &'a mut [i64],
}

impl ManpowerLedger<'_> {
    /// The reserve, whole men and millionths, in millionths of a man.
    pub(crate) fn micro(&self, c: usize) -> i128 {
        i128::from(self.manpower.get(c).copied().unwrap_or(0).max(0)) * crate::regional::MICRO
            + i128::from(self.trickle_carry.get(c).copied().unwrap_or(0))
    }

    /// Store a reserve given in millionths of a man.
    pub(crate) fn set_micro(&mut self, c: usize, reserve: i128) {
        if let Some(slot) = self.manpower.get_mut(c) {
            *slot = aoww_types::cast::to_i64(reserve / crate::regional::MICRO);
        }
        if let Some(slot) = self.trickle_carry.get_mut(c) {
            *slot = aoww_types::cast::to_i64(reserve % crate::regional::MICRO);
        }
    }

    /// The pool a recruit draws from: the veteran reserve or the ordinary one.
    pub(crate) fn available(&self, c: usize, veteran: bool) -> i64 {
        let pool = if veteran { &*self.veteran_manpower } else { &*self.manpower };
        pool.get(c).copied().unwrap_or(0)
    }

    /// Take `men` from that pool; a missing country changes nothing.
    pub(crate) fn take(&mut self, c: usize, veteran: bool, men: i64) {
        let pool = if veteran { &mut *self.veteran_manpower } else { &mut *self.manpower };
        if let Some(slot) = pool.get_mut(c) {
            *slot -= men;
        }
    }
}

/// What personnel rules change.
pub struct PersonnelMut<'a> {
    /// `training_state`: the training queues and division templates (personnel's own).
    pub training: &'a mut TrainingState,
    pub manpower: ManpowerLedger<'a>,
    /// `state_grid.state_recruitment`: each state's regional mobilization book (Core).
    pub recruitment: &'a mut Vec<StateRecruitment>,
    /// `army_command.next_div_id`: the next division id (land).
    pub next_div_id: &'a mut u32,
}

/// What personnel rules read.
#[derive(Clone, Copy)]
pub struct PersonnelRead<'a> {
    pub st: &'a Static,
    pub day: u32,
    pub controller: &'a [CountryId],
    pub divisions: &'a [Division],
    /// `countries.country_mods`.
    pub country_mods: &'a [CountryMods],
    /// `countries.template_combat`.
    pub template_combat: &'a [Vec<Option<TemplateCombat>>],
    pub diplomacy: &'a DiplomacyState,
    /// `state_grid.state_population_growth`.
    pub state_population_growth: &'a [i64],
}

/// Borrow the personnel views out of the World. The two never overlap.
pub fn split(w: &mut World) -> (PersonnelMut<'_>, PersonnelRead<'_>) {
    (
        PersonnelMut {
            training: &mut w.training_state,
            manpower: ManpowerLedger {
                manpower: w.pools.manpower_column_mut(),
                trickle_carry: &mut w.countries.trickle_carry,
                veteran_manpower: &mut w.people.exile.veteran_manpower,
            },
            recruitment: &mut w.state_grid.state_recruitment,
            next_div_id: &mut w.army_command.next_div_id,
        },
        PersonnelRead {
            st: &w.st,
            day: w.day,
            controller: &w.controller,
            divisions: &w.divisions,
            country_mods: &w.countries.country_mods,
            template_combat: &w.countries.template_combat,
            diplomacy: &w.diplomacy,
            state_population_growth: &w.state_grid.state_population_growth,
        },
    )
}

/// What the base country modifiers are built from, beside the modifiers they rebuild.
#[derive(Clone, Copy)]
pub struct ModifierInputs<'a> {
    pub st: &'a Static,
    pub research: &'a ResearchState,
    /// `politics.ideas`.
    pub ideas: &'a [Vec<String>],
}

/// Borrow `countries.country_mods` and what rebuilding it reads.
pub fn split_modifiers(w: &mut World) -> (&mut [CountryMods], ModifierInputs<'_>) {
    (&mut w.countries.country_mods, ModifierInputs { st: &w.st, research: &w.research, ideas: &w.politics.ideas })
}

#[cfg(test)]
#[path = "world_view_tests.rs"]
mod tests;
