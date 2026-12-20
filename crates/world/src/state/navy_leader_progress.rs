use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NavyLeaderProgress {
    pub character: u32,
    pub skill_delta: i16,
    /// Attack, defence, maneuvering, coordination; the last two use the
    /// native navy role's parsed planning_skill/logistics_skill storage.
    pub stat_delta: [i16; 4],
}

crate::serde_saveable!(NavyLeaderProgress);

impl NavyLeaderProgress {
    pub fn empty(&self) -> bool {
        self.skill_delta == 0 && self.stat_delta == [0; 4]
    }
}
