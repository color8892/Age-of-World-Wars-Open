//! Decisions taken, active and cooling down, per country.

use aoww_save::Bin;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DecisionState {
    /// Per country: decisions taken, with the day (for `fire_only_once`
    /// and `days_re_enable`), and those active, with the day they end.
    pub decisions_taken: Vec<Vec<(u16, u32)>>,
    pub decisions_active: Vec<Vec<(u16, u32)>>,
    /// Actual end day plus re-enable delay, independent of the original timer.
    pub decision_cooldowns: Vec<Vec<(u16, u32)>>,
}

impl DecisionState {
    pub fn new(countries: usize) -> Self {
        Self {
            decisions_taken: vec![Vec::new(); countries],
            decisions_active: vec![Vec::new(); countries],
            decision_cooldowns: vec![Vec::new(); countries],
        }
    }

    /// Save format section: decisions taken, then active.
    pub fn state_taken(&mut self, b: &mut Bin, countries: usize) {
        b.vec_len(&mut self.decisions_taken, countries);
        b.vec_len(&mut self.decisions_active, countries);
    }

    /// Save format section: cooldowns. A read fails unless there is one list
    /// per country and each lists known decisions (`decision < decisions`) once.
    pub fn state_cooldowns(&mut self, b: &mut Bin, countries: usize, decisions: usize) {
        b.vec(&mut self.decision_cooldowns);
        if self.decision_cooldowns.len() != countries
            || self
                .decision_cooldowns
                .iter()
                .any(|list| list.iter().enumerate().any(|(i, &(d, _))| d as usize >= decisions || list.iter().take(i).any(|x| x.0 == d)))
        {
            b.fail("invalid decision cooldowns");
        }
    }
}

#[cfg(test)]
#[path = "decisions_unit_tests.rs"]
mod tests;
