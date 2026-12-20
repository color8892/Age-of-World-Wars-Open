use aoww_save::{Bin, Saveable};

/// Share of its planes a country may have on loan at once.
pub const AIR_VOLUNTEER_SHARE: f64 = 0.2;

/// Wings a country may have on loan at once before `air_volunteer_cap` adds to it.
pub const AIR_VOLUNTEER_BASE_WINGS: f32 = 1.0;

/// One lent wing: its id, the lender and the borrower.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct AirVolunteer {
    pub wing: u32,
    pub sender: u16,
    pub receiver: u16,
}

crate::serde_saveable!(AirVolunteer);
