//! National focus progress per country.

use aoww_save::Bin;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FocusState {
    /// Per country: index of its focus tree, if it has one.
    pub tree: Vec<Option<usize>>,
    /// Per country: a tree set by script, overriding the data's choice.
    pub tree_override: Vec<Option<String>>,
    /// Per country: the focus being worked on and days done on it.
    pub current: Vec<Option<(u16, u32)>>,
    /// Per country: which focuses of its tree are completed.
    pub done: Vec<Vec<bool>>,
    /// Per country: whether the player picks (else the AI does).
    pub manual: Vec<bool>,
}

impl FocusState {
    /// Save format section: the focus in progress, completed focuses and the
    /// manual flag, in that order.
    pub fn state_progress(&mut self, b: &mut Bin, countries: usize) {
        b.vec_len(&mut self.current, countries);
        b.vec_len(&mut self.done, countries);
        b.vec_len(&mut self.manual, countries);
    }

    /// Save format section: script-set tree overrides.
    pub fn state_override(&mut self, b: &mut Bin, countries: usize) {
        b.vec_len(&mut self.tree_override, countries);
    }
}

#[cfg(test)]
#[path = "focus_unit_tests.rs"]
mod tests;
