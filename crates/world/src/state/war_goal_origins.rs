use aoww_save::{Bin, Saveable};

/// A supplied native state selection, frozen before declaration callbacks.
/// No entry means unspecified; a present empty list remains explicitly empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WarGoalSelection {
    pub kind: String,
    pub states: Vec<u32>,
}

impl Saveable for WarGoalSelection {
    fn state(&mut self, b: &mut Bin) {
        let mut staged = self.clone();
        b.string(&mut staged.kind);
        b.vec(&mut staged.states);
        if !b.is_err() && !staged.shape_valid() {
            b.fail("invalid war-goal state selection");
        }
        if !b.writing() && !b.is_err() {
            *self = staged;
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WarGoalOrigin {
    pub owner: u16,
    pub target: u16,
    pub kinds: Vec<String>,
    pub untyped: bool,
    pub selections: Vec<WarGoalSelection>,
}

impl Saveable for WarGoalOrigin {
    fn state(&mut self, b: &mut Bin) {
        if b.is_err() {
            return;
        }
        // Reading a truncated or malformed record must not partially replace
        // the caller's existing provenance.
        let mut staged = self.clone();
        b.num(&mut staged.owner);
        b.num(&mut staged.target);
        b.vec(&mut staged.kinds);
        b.boolean(&mut staged.untyped);
        b.vec(&mut staged.selections);
        if !b.is_err() && !staged.shape_valid() {
            b.fail("invalid war-goal origin record");
        }
        if !b.writing() && !b.is_err() {
            *self = staged;
        }
    }
}

impl WarGoalSelection {
    pub fn shape_valid(&self) -> bool {
        !self.kind.is_empty() && self.states.iter().all(|&id| id != 0) && self.states.windows(2).all(|pair| matches!(pair, [a, b] if a < b))
    }
}

impl WarGoalOrigin {
    pub fn shape_valid(&self) -> bool {
        self.owner != self.target
            && (!self.kinds.is_empty() || self.untyped)
            && self.kinds.iter().all(|kind| !kind.is_empty())
            && self.kinds.windows(2).all(|pair| matches!(pair, [a, b] if a < b))
            && self.selections.windows(2).all(|pair| matches!(pair, [a, b] if a.kind < b.kind))
            && self.selections.iter().all(|s| s.shape_valid() && self.kinds.contains(&s.kind))
    }
}
