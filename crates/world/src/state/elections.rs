use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ElectionState {
    pub allowed: bool,
    pub frequency_months: u32,
    // Keep the raw pre-campaign date: changing only the cadence must not lose it.
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub next_day: u32,
}

impl Default for ElectionState {
    fn default() -> Self {
        Self { allowed: false, frequency_months: 0, year: 0, month: 0, day: 0, next_day: u32::MAX }
    }
}

crate::serde_saveable!(ElectionState);

impl ElectionState {
    pub fn date(&self) -> Option<(u32, u32, u32)> {
        (self.year != 0).then_some((self.year, self.month, self.day))
    }
    pub fn set_date(&mut self, date: (u32, u32, u32)) {
        (self.year, self.month, self.day) = date;
    }
}
