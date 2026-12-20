use aoww_country::special_projects::ProjectFlag;
use aoww_save::{Bin, Saveable};

/// One country's progress on one project. Kept sorted by (country, project).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectState {
    pub country: u16,
    pub project: u16,
    /// Prototype progress, thousandths of a percent (100 % completes it).
    pub progress: i64,
    pub completed: bool,
    pub iterations: u16,
    /// The breakthrough cost has been paid.
    pub paid: bool,
    /// Facilities with this project captured so far (diminishing returns).
    pub captures: u8,
    /// Rewards that fire only once and have fired.
    pub fired: Vec<u16>,
    pub flags: Vec<ProjectFlag>,
    /// The already selected output, retained when its atomic equipment grant fails.
    pub pending_output: Option<(u16, u16)>,
}

impl Saveable for ProjectState {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.country);
        b.num(&mut self.project);
        b.num(&mut self.progress);
        b.item(&mut self.completed);
        b.num(&mut self.iterations);
        b.item(&mut self.paid);
        b.num(&mut self.captures);
        b.vec(&mut self.fired);
        b.vec(&mut self.flags);
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.item(&mut self.pending_output);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "pending special project output");
    }
}

/// What project scripts run against: the project, its country, and when researched in a
/// facility, the facility, its state and the scientist (`var:scientist`, `var:facility_state`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpCtx {
    pub country: u16,
    pub project: u16,
    pub facility: Option<u32>,
    pub scientist: Option<u32>,
    pub state: Option<usize>,
}
