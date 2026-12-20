use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ExileAirCrew {
    pub model: Option<u32>,
    pub planes: u32,
    pub manpower_per_plane: u32,
}

crate::serde_saveable!(ExileAirCrew, ExileAirWing);

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ExileAirWing {
    pub wing: u32,
    pub owner: u16,
    pub nationality: u16,
    pub nationality_retired: bool,
    pub nationality_tag: String,
    pub created_hour: u64,
    pub crew: Vec<ExileAirCrew>,
}
