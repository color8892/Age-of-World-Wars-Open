use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SicknessEpisode {
    pub character: u32,
    pub started_hour: u64,
    pub recovered_hour: u64,
    pub immune_until: u64,
}

crate::serde_saveable!(SicknessEpisode);

#[derive(Clone, Debug, Default)]
pub struct LeaderSicknessState {
    pub last_day: Option<u32>,
    pub episodes: Vec<SicknessEpisode>,
}
