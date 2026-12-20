//! Owner-only provenance for the regional readiness recovery input.
use aoww_world::World;

#[derive(Clone, Debug, serde::Serialize)]
pub struct AirRecovery {
    pub aircraft_type: Option<&'static str>,
    pub daily_gain: Option<f32>,
    pub type_known: bool,
}

pub fn wing(w: &World, owner: u16, id: u32) -> Option<AirRecovery> {
    w.air.wings.iter().find(|a| a.id == id && a.owner == owner)?;
    let known = aoww_sim_naval_air::air_navy::air_wing_region_recovery_gain(w, id);
    Some(AirRecovery { aircraft_type: known.map(|v| v.0), daily_gain: known.map(|v| v.1), type_known: known.is_some() })
}
