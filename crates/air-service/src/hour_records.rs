//! Saved hourly aviation windows, carrier sorties, naval carries, and combat/XP receipts.

use aoww_save::{Bin, Saveable};

/// Active aviation search window tracked per owner and air zone.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AirSearchWindow {
    pub owner: u16,
    pub zone: u16,
    pub start: u64,
    pub due: u64,
    pub no_contact: f64,
    pub efficiency: f64,
}

/// Carrier deck sortie lifecycle record.
/// Zero-length Takeoff/Outbound/Attack complete synchronously at launch;
/// Returning occupies `[launch, launch + 2)` and Readying `[launch + 2, launch + 3)`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CarrierSortie {
    pub wing: u32,
    pub owner: u16,
    pub carrier: u64,
    pub launched: u64,
    pub phase: u8,
    pub due: u64,
    pub attacked: bool,
}

impl CarrierSortie {
    pub const TAKEOFF: u8 = 0;
    pub const OUTBOUND: u8 = 1;
    pub const ATTACK: u8 = 2;
    pub const RETURNING: u8 = 3;
    pub const READYING: u8 = 4;
}

/// Fractional 1/24 daily aggregate air-naval loss carry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavalHourCarry {
    pub zone: u16,
    pub attacker: u16,
    pub defender: u16,
    pub kind: u8,
    /// Twenty-fourths of the existing discrete daily aggregate losses.
    pub owed: [u64; 3],
}

impl Saveable for NavalHourCarry {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.zone);
        b.num(&mut self.attacker);
        b.num(&mut self.defender);
        b.num(&mut self.kind);
        for n in &mut self.owed {
            b.num(n);
        }
    }
}

/// Daily wing combat lease/carrier contribution receipt.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirCombatReceipt {
    pub wing: u32,
    pub owner: u16,
    pub day: u32,
    pub lease_planes: u32,
    pub carrier_combat_micro: u32,
    pub carrier_ground_micro: u32,
}

/// Country air mission experience accumulated in a day.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AirCountryXp {
    pub owner: u16,
    pub day: u32,
    pub micro: u64,
}

macro_rules! serde_saveable_records {
    ($($t:ty),+ $(,)?) => {
        $(impl Saveable for $t {
            fn state(&mut self, b: &mut Bin) { b.serde_inline(self) }
        })+
    };
}
serde_saveable_records!(AirCountryXp, AirCombatReceipt, AirSearchWindow, CarrierSortie);
