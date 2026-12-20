//! Hourly division/task-force fuel stores; national transfers share the aviation fractional ledger.
use aoww_world::types::{Fleet, NavalMission};

#[derive(Clone, Copy)]
pub struct NavalFuelFleet {
    pub id: u32,
    pub owner: u16,
    pub mission: NavalMission,
    pub target_zone: Option<u16>,
    pub capitals: u32,
    pub screens: u32,
    pub submarines: u32,
}

impl From<&Fleet> for NavalFuelFleet {
    fn from(f: &Fleet) -> Self {
        Self {
            id: f.id,
            owner: f.owner,
            mission: f.mission,
            target_zone: f.target_zone,
            capitals: f.capitals,
            screens: f.screens,
            submarines: f.submarines,
        }
    }
}

/// What a fleet did this hour, as decided by its caller after sailing.
#[derive(Clone, Copy)]
pub struct NavalFuelHourActivity {
    pub moved: bool,
    pub fighting: bool,
    /// The order zone used to find this hour's engagement; only read while fighting.
    pub order_zone: Option<u16>,
}

pub mod division;

pub use aoww_logistics::fuel::{MICRO, NavalFuelActivity, UnitFuelBuffer, apportion, micro};

pub mod activity;
pub mod base_fuel;
pub mod buffers;
pub mod prepare;
pub mod ratios;
pub mod requests;
pub mod types;

pub use self::activity::{division_fuel_activity, fleet_fuel_activity};
pub use self::base_fuel::{division_base_fuel_hour, fleet_base_fuel_hour};
pub use self::buffers::fleet_physical_fuel_port;
pub use self::ratios::{division_fuel_ratio, fleet_fuel_ratio};
pub use self::types::*;
