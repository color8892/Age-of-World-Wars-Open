//! Air combat attributes of the aircraft the game files define.
//!
//! Parsing and projection live in [`aoww_data::aircraft_data`]; this module
//! adapts `AirWingType` and `aoww_air_combat::AirStats` for `aoww-world` and `aoww-core`.

use crate::types::AirWingType;
pub use aoww_air_combat::AirStats;
use aoww_data::aircraft_data::AircraftStats;
pub use aoww_data::aircraft_data::TechUnlockSource;
use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;

fn to_air_stats(stats: AircraftStats) -> AirStats {
    AirStats { attack: stats.attack, defence: stats.defence, agility: stats.agility, speed: stats.speed }
}

#[derive(Clone, Debug, Default)]
pub struct AircraftData(pub aoww_data::aircraft_data::AircraftData);

impl Deref for AircraftData {
    type Target = aoww_data::aircraft_data::AircraftData;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AircraftData {
    /// Reads the plane definitions of `dir` (`common/units/equipment`) and its `modules` folder.
    pub fn load(dir: &Path) -> AircraftData {
        Self(aoww_data::aircraft_data::AircraftData::load(dir))
    }

    /// The stats a country's wings of `role` fly, given its researched
    /// technologies; `NEUTRAL` when the data defines no model of the role.
    pub fn representative(&self, tech: &dyn TechUnlockSource, researched: &[bool], role: AirWingType) -> AirStats {
        to_air_stats(self.0.representative(tech, researched, role.into()))
    }

    /// Name and stats of the representative model.
    pub fn representative_model(&self, tech: &dyn TechUnlockSource, researched: &[bool], role: AirWingType) -> Option<(String, AirStats)> {
        self.0.representative_model(tech, researched, role.into()).map(|(name, stats)| (name, to_air_stats(stats)))
    }

    /// World hot path: retain a real immutable Arc lease, never a naked address key.
    pub fn representative_model_shared<T: TechUnlockSource + Send + Sync + 'static>(
        &self,
        tech: &Arc<T>,
        researched: &[bool],
        role: AirWingType,
    ) -> Option<(String, AirStats)> {
        self.0.representative_model_shared(tech, researched, role.into()).map(|(name, stats)| (name, to_air_stats(stats)))
    }

    pub fn representative_shared<T: TechUnlockSource + Send + Sync + 'static>(
        &self,
        tech: &Arc<T>,
        researched: &[bool],
        role: AirWingType,
    ) -> AirStats {
        to_air_stats(self.0.representative_shared(tech, researched, role.into()))
    }
}
