use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IntelligenceCountrySettings {
    pub emblem: Option<String>,
    pub share_plans: bool,
    pub shared_with: Option<u16>,
    pub show_allied_plans: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SpymasterAppointment {
    pub leader: u16,
    pub country: Option<u16>,
    pub changed_day: u32,
    pub next_change_day: u32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IntelligenceCoordination {
    pub countries: Vec<IntelligenceCountrySettings>,
    pub appointments: Vec<SpymasterAppointment>,
}
crate::serde_saveable!(IntelligenceCoordination);
