use crate::types::AirMission;
use aoww_air_service::hour_records::{AirCombatReceipt, AirCountryXp, AirSearchWindow, CarrierSortie, NavalHourCarry};
use aoww_data::defines;
use aoww_navy::{naval_ship_combat, naval_ship_runtime};
use aoww_save::{Bin, Saveable};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default)]
pub struct AirHourRuntime {
    pub last_search_hour: Option<u64>,
    pub last_combat_hour: Option<u64>,
    pub last_strike_hour: Option<u64>,
    pub last_navy_hour: Option<u64>,
    pub windows: Vec<AirSearchWindow>,
    pub wings: Vec<AirWingClock>,
    pub sorties: Vec<CarrierSortie>,
    pub naval_carries: Vec<NavalHourCarry>,
    pub combat_receipts: Vec<AirCombatReceipt>,
    /// Actual country mission XP accepted this day; training and passive gains
    /// use independent budgets. Country identity never follows a wing transfer.
    pub daily_country_xp: Vec<AirCountryXp>,
    // Inputs exist only between the serial search/navy/air phases of one hour.
    pub hour: Option<u64>,
    pub strike_filter: Option<BTreeSet<u32>>,
    /// Transient selected foreign target during one covert mission consumer.
    pub covert_target: Option<u16>,
    pub combat_zones: BTreeSet<u16>,
    pub detection: BTreeMap<(u16, u16), f64>,
    pub carrier_attacks: Vec<PendingCarrierAir>,
    /// Same-window mission completion; inventory losses remain authoritative
    /// in the physical service ledger. No externally saveable partial phase.
    pub mission_completion: BTreeMap<u32, f64>,
    /// Results of the same accepted combat window, before a wing-wide summary
    /// discards the correlation between a physical model and its payload.
    pub batch_mission_completion: BTreeMap<(u32, Option<u32>), f64>,
    #[cfg(feature = "layout-proofs")]
    pub support_probe: Option<(u16, u32)>,
    #[cfg(feature = "layout-proofs")]
    pub support_samples: Vec<(u64, (f32, f32))>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirWingClock {
    pub wing: u32,
    pub owner: u16,
    pub zone: Option<u16>,
    pub mission: AirMission,
    pub region_hours: u64,
    pub next_strike: u64,
    pub combat_ready: u64,
    pub active: bool,
}

#[derive(Clone)]
pub struct PendingCarrierAir {
    pub zone: u16,
    pub hour: u64,
    pub start: u64,
    pub sides: [Vec<naval_ship_combat::CombatShip>; 2],
    pub detected: [BTreeSet<naval_ship_runtime::ShipId>; 2],
    pub positioning: [defines::PositioningEffects; 2],
}

crate::serde_saveable!(AirWingClock);

impl AirHourRuntime {
    pub fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.last_search_hour);
        b.item(&mut self.last_combat_hour);
        b.item(&mut self.last_strike_hour);
        b.item(&mut self.last_navy_hour);
        b.vec(&mut self.windows);
        b.vec(&mut self.wings);
        b.vec(&mut self.sorties);
        b.vec(&mut self.naval_carries);
        b.vec(&mut self.combat_receipts);
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.vec(&mut self.daily_country_xp);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "daily air country field experience");
    }
}

impl Saveable for AirHourRuntime {
    fn state(&mut self, b: &mut Bin) {
        b.item(&mut self.last_search_hour);
        b.item(&mut self.last_combat_hour);
        b.item(&mut self.last_strike_hour);
        b.item(&mut self.last_navy_hour);
        b.vec(&mut self.windows);
        b.vec(&mut self.wings);
        b.vec(&mut self.sorties);
        b.vec(&mut self.naval_carries);
        b.vec(&mut self.combat_receipts);
        #[cfg(feature = "layout-proofs")]
        let start = b.schema_position();
        b.vec(&mut self.daily_country_xp);
        #[cfg(feature = "layout-proofs")]
        b.record_schema_extension(start, "daily air country field experience");
    }
}
