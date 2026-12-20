use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SamDefencePolicy {
    pub owner: u16,
    pub mapping: u8,
    pub target_types: Vec<u8>,
}

crate::serde_saveable!(SamDefencePolicy, SamInterceptionAttempt);

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SamInterceptionAttempt {
    pub family: u8,
    pub strike: u64,
    pub ordinal: u32,
    pub defender: u16,
    pub attacker: u16,
    pub target: u32,
    pub launcher: u32,
    pub model: u32,
    pub hour: u64,
    pub hit: bool,
    pub incoming_model: u32,
    pub incoming_amount: u32,
    pub source: u32,
    pub platform_state: Option<u32>,
    pub platform_ship: Option<u64>,
    pub platform_slot: u32,
    pub target_controller: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SamReservation {
    family: u8,
    strike: u64,
    ordinal: u32,
    defender: u16,
    attacker: u16,
    target: u32,
    launcher: u32,
    model: u32,
    incoming_model: u32,
    incoming_amount: u32,
    hour: u64,
    probability: f64,
    platform: super::missiles::MissileLauncher,
    source: u32,
    position: (f32, f32),
    target_controller: u16,
}
